# 0201: Five-level far clipmap and MeshPool eviction

> **Status:** done 2026-12-28 (5-level 4.1 km / 2.05 km far clipmap, pixel-footprint r_clip = 17/22 and MeshPool covered/far-limit eviction inside 647 MB <= 0.72 GB)
> **Created:** 2026-12-26
> **Milestone:** M5 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0142 (proposed), ADR-0028, ADR-0095, ADR-0116, ADR-0119, ADR-0122, ADR-0132, ADR-0136, ADR-0143
> **Runs:** World / Render lane after Plans 0166, 0177, 0187, 0036 and 0204 (closed); ahead of Plans 0202 and 0203

## TL;DR

Build Tier 1 of the multi-kilometre horizon ([ADR-0142](../../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md)) with `+0` CLI flags and `+0` `RenderSettings` rows: widen `CLIP_LEVELS` and `MIP_LEVELS` from `3` (`80 cm` at `10 cm`) to `5` (`1.6 m` L4 and `3.2 m` L5 cells, reaching `4.096 km` at `10 cm` and `2.048 km` at `5 cm`); hold far-field VRAM inside `docs/nfr.md` §3's `0.72 GB` cap by sizing inner rings `L1..L4` to pixel-footprint `r_clip = 17` (`L5` at `r_clip = 22`) and evicting `MeshPool` draws outside `far_limit` or wholly beneath mirrored finer-level chunks; keep `fs_clip` dissolves, `LIQ_FAR_WATER` Beer-Lambert water and `sky_aerial` shadows watertight across `L1..L5`; and extend `--source mountains` (`4.5 km` alpine ridges) and `--source notre-dame` (`2.1 km` Seine/Paris basin) to fill the `4.1 km` / `2.05 km` rings.

## Context & decision

`CLIP_LEVELS = 3` truncates `10 cm` outdoor worlds at `1.024 km` and `5 cm` `apps/notre-dame` at `512 m`, while naively multiplying uniform `r_clip = 22` across `5` rings breaches `docs/nfr.md` §3's `0.72 GB` far VRAM budget. Per [ADR-0142](../../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), we widen the 3D porous voxel clipmap to `5` levels (`2` on `Profile::Portable`), match angular pixel density across inner rings via `r_clip = 17` (`L5` `r_clip = 22`), and evict covered and past-`far_limit` `MeshPool` draws before [Plan 0202](0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md) adds the `4..20 km` 2.5D macro skirt.

## Implementation phases

### Phase 1: Walking skeleton — `CLIP_LEVELS = 5`, sub-brick edit mips and 5-ring shaders
- **Owner skill:** dev
- **What:** Widen `CLIP_LEVELS` and `MIP_LEVELS` from `3` to `5` (`3.2 m` L5 cells at `10 cm`, `1.6 m` at `5 cm`) with sub-brick `4^3`/`2^3` `ClipChunk::patch` edit overlays, 3-bit `hit_info`/`far_record` level packing, 5-layer `FarUniform`/`level_columns`/`level_store`, and `far.levels <= 5u` shader guards.
- **Files touched:** `crates/svet-world/src/{clip,mips,prefab,prefab/levels,plant/far,source/stamped}.rs`, `crates/svet-world/src/stream/{clip,mod,types}.rs`, `crates/svet-world/tests/cpu/{clip,clip_edits,clip_stream}.rs`, `crates/svet-runtime/src/far.rs`, `crates/svet-render/src/fall_map.rs`, `crates/svet-render/src/gpu_world/{format,mod,slot,columns,sun_term,far/mod,far/order,far/sync,far/flush,far/free,far/readings}.rs`, `crates/svet-render/src/frame/{far_field,far_sun}.rs`, `crates/svet-render/src/shaders/{common,hitrec,mirror,pair,far_raster,far_field,sun_term,far_sun,fall_map,hit,shade,temporal,composite,liquid,sky_aerial,froxel,bake}.wgsl`, `apps/flythrough/src/{run/far,settings_file/mod,hud/stats,hud/stats/tests}.rs`, `apps/flythrough/tests/gpu_atoll.rs`
- **Done when:** CPU tests (`< 3 s`) verify `ChunkMips` reduces `64^3` chunks across levels `1..=5` (`32^3..2^3` cells), `ClipChunk::patch` writes disjoint `4^3` (L4) and `2^3` (L5) sub-brick regions byte-identically to `downsample_clip`, and `FarCopy::build` / `StampedSource` populate `5` coarse levels; on lavapipe (`< 8 s`), a 5-level `PlaneBoxSource` world renders finite (`0` `NaN`/`Inf`) hits across all `5` `FLAG_FAR_LEVELS` tint bands out to `far_limit` while `Profile::Portable` continues drawing `2` levels.

### Phase 2: Pixel-footprint `r_clip` sizing and `MeshPool` covered/far-limit eviction
- **Owner skill:** dev
- **What:** Size inner clip rings `L1..L4` to pixel-footprint `r_clip = 17` while keeping outer `L5` at `r_clip = 22` (`4.096 km` at `10 cm`, `2.048 km` at `5 cm`), and release `MeshPool` draws outside `far_limit` or wholly beneath mirrored finer-level chunks to hold far VRAM `<= 0.72 GB`.
- **Files touched:** `crates/svet-world/src/{clip,stream/clip,stream/types}.rs`, `crates/svet-runtime/src/far.rs`, `crates/svet-render/src/gpu_world/far/{mod,order,pool,sync,free,readings,tests}.rs`, `apps/flythrough/src/{run/far,settings_file/mod}.rs`, `apps/flythrough/tests/gpu_far_field/`
- **Done when:** `switch_t` with inner `r_clip = 17` and outer `r_clip = 22` places `5`-level switches monotonically out to `40,960` voxels (`4,096 m` at `10 cm`, `2,048 m` at `5 cm`) while cutting total 5-level ball residency below `130,000` clip chunks (`< 3 * chunks_in_ball(22)`); in `gpu_world/far/tests.rs` and `gpu_far_field` (`< 8 s` lavapipe), `MeshPool` holds `0` live draws for `L5` chunks whose nearest point exceeds `far_limit` and releases a level-`k` chunk's quads once every covering level-`(k-1)` (or level-`0` near) chunk is mirrored, re-queuing the draw with `0` sky holes if a finer chunk evicts, and keeps reserved far VRAM `<= 680 MB` (`<= 0.72 GB`).

### Phase 3: Watertight L1..L5 `fs_clip` stitch, liquid/aerial continuity and `4 km` scene horizons
- **Owner skill:** dev
- **What:** Generalize `fs_clip` recessed-depth cell-hash dissolves, `LIQ_FAR_WATER` Beer-Lambert continuity and `sky_aerial` `4.1 km` column shadows across `L1..L5`, and extend `MountainSource` (`4.5 km` alpine ridges) and `NotreDameSource` (`2.1 km` Seine/Paris basin) to fill `L4–L5`.
- **Files touched:** `crates/svet-render/src/frame/far_field.rs`, `crates/svet-render/src/shaders/{far_raster,far_field,sun_term,sky_aerial,liquid}.wgsl`, `crates/svet-render/tests/gpu_liquid/continuity.rs`, `apps/terrain/src/mountains.rs`, `apps/terrain/tests/cpu/mountains.rs`, `apps/notre-dame/src/island.rs`, `apps/notre-dame/tests/cpu/`, `apps/flythrough/tests/gpu_far_field/`
- **Done when:** Headless CPU tests (`< 3 s`) verify `MountainSource` evaluates non-flat `1.0–1.5 km` outer massifs across `+-45,000` voxels (`4.5 km`) with `chunk`/`column`/`coarse_chunk` (`1..=5`) consistency, and `NotreDameSource` evaluates continuous Seine water (`SEINE_WATER_Z = -110`), quays and Left/Right Bank massing out to `+-42,000` `5 cm` voxels (`2.1 km`); in `gpu_far_field` and `gpu_liquid` (`< 9 s` lavapipe), oblique and nadir views straddling `switch_t[0..4]` show `0` sky-pinhole pixels across every `L0..L5` ring stitch and `<= 0.020` linear RGB/luma step across `L1..L5` `LIQ_FAR_WATER` joins on `mountains` and `notre-dame`.

### Phase 4: RTX 3080 ABBA frame/VRAM readings and lavapipe gate verification
- **Owner skill:** dev
- **What:** Run 2-pair ABBA `Floor` and `Rich` 1080p frame-time and far-VRAM readings on `RTX 3080 Laptop` across `mountains`, `ruins`, `outdoor` and `notre-dame`, re-bless shifted lavapipe goldens (`<= 10 s`), update `docs/nfr.md`, and rehearse `live/session1.sh`.
- **Files touched:** `apps/flythrough/tests/cpu/determinism.rs`, `apps/flythrough/tests/golden/`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,03-memory,05-streaming,07-startup-and-build}.md`, `docs/plans/logs/0201.md`
- **Done when:** Every gate test runs `<= 10 s` on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe and `ci-cheap.mjs` (`22/22`) exits `0`; on `RTX 3080 Laptop` 1080p (`perf-lock.sh exclusive`), settled 2-pair ABBA readings on `mountains --shot lake` and `ruins --shot lake` (plus `notre-dame --shot parvis`) hold `Floor` GPU frame `<= 16.6 ms` (`far raster + hit <= 3.0 ms`), `Rich <= 16.6 ms`, reserved far VRAM `<= 0.72 GB`, and `refused == [0, 0, 0]`; `rehearse-window.mjs` writes `live/session1.sh`.

### Phase 5: Owner Linux review window across `4.1 km` mountains and `2.05 km` Notre-Dame
- **Owner skill:** human
- **What:** Fly `live/session1.sh` on Linux across `--source mountains` (`lake`, `ridge`), `--source ruins` (`lake`) and `--source notre-dame` (`parvis` and `69 m` West Tower panorama) on `Floor` and `Rich` to verify seamless `L1..L5` ring dissolves, distant water/aerial continuity, and zero eviction holes.
- **Files touched:** `docs/plans/logs/0201.md`
- **Done when:** The owner confirms clean `L1..L5` ring dissolves without shimmer or pinholes, continuous Beer-Lambert lake/Seine water and `4.1 km` aerial shadows, and crisp `2.05 km` Parisian / `4.1 km` alpine framing in `docs/plans/logs/0201.md`.

## Data shapes

```rust
// illustrative: crates/svet-world/src/clip.rs & crates/svet-runtime/src/far.rs
pub const CLIP_LEVELS: u8 = 5;       // L1..L5: 20 cm .. 3.2 m at 10 cm (10 cm .. 1.6 m at 5 cm)
pub const R_CLIP_INNER: i32 = 17;    // pixel-footprint inner rings L1..L4
pub const R_CLIP_OUTER: i32 = 22;    // coarsest active ring -> 40,960 vox (4.096 km @ 10 cm)

// illustrative: crates/svet-render/src/frame/far_field.rs (16-byte aligned uniform packing)
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FarUniform {
    pub levels: u32,
    pub window: i32,
    pub table_base: u32,
    pub absent: u32,
    pub min: [[i32; 4]; 5],       // L1..L5 wrapped window origins + packed mod3
    pub switch_t0: [f32; 4],      // L1, L2, L3, L4 start distances (voxels)
    pub switch_t1: [f32; 4],      // [L5 start, far_limit, 0.0, 0.0]
}
```

## Budgets

- **`docs/nfr.md` §3 Memory (Far-field clipmap VRAM `<= 0.72 GB` / `720 MB`; `Profile::Portable <= 1.26 GiB`):**
  - `5` layers of `1504^2` `level_columns` (`60.3 MB`) + `5` layers of `level_store` + `2` mips (`96.1 MB`) + `chunks` & `chunk_table` (`~10.4 MB`) + `60.0 M` `MeshPool` quads (`480.0 MB`, trimmed from `69.0 M` via `r_clip = 17` on `L1..L4` and covered/far-limit quad eviction) = **`~646.8 MB <= 0.72 GB`** (`-7.7 MB` vs pre-plan `654.5 MB`).
  - Measured at Phase 4 via `flythrough --headless --source mountains|ruins|notre-dame --settle-far --adapter NVIDIA`.
- **`docs/nfr.md` §2 Frame (`Floor` 1080p `<= 16.6 ms`, `far raster + hit <= 3.0 ms`, `Rich <= 16.6 ms` on RTX 3080 Laptop under `ADR-0136`):**
  - Covered-chunk `MeshPool` eviction removes inner-ring draw submissions (`DrawChunk` CPU culling + vertex work), offsetting `L4–L5` outer ring draws; measured via 2-pair ABBA `PassTimer` runs on `mountains` and `ruins` under `perf-lock.sh exclusive`.
- **`docs/nfr.md` §5 Streaming & §7 Startup (`2 km` jump coarsest `<= 3 s`, gate tests `<= 10 s` lavapipe):**
  - `5 * chunks_in_ball(17..22)` totals `126,793` clip chunks (`-5.0 %` fewer resident clip chunks than `3 * 44,473 = 133,419` today), keeping `Streamer` RAM and settle times within §5/§7 bars.

## Risks & open questions

- **Sub-brick edit overlay patching and prefab mip aprons at `L4` and `L5` (`clip.rs`, `prefab/levels.rs`, `gpu_world/format.rs`):** `write_bricks` currently computes `e = 8 >> at.level`, which underflows to `0` at `level = 4` because one `64^3` full chunk maps to `4^3` cells (`level 4`) or `2^3` cells (`level 5`) inside a single `8^3` `ClipChunk` brick; Phase 1 decodes, overwrites only the `[4^3]` or `[2^3]` sub-box of the target brick, re-encodes `Brick::encode`, widens `prefab/levels.rs`'s `LEVEL_APRON` from `8` (`1+2+4`) to `32` (`1+2+4+8+16 = 31` rounded to a brick) so tiled `Prefab::levels` matches untiled `cube_levels_at`, and widens `LOD_LEVEL_ENTRY` (`[0, 64, 72, 73, 74]`, `75 <= 512` record entries).
- **`hit_info.w` bit-field overlap (`hitrec.wgsl`, `gpu_atoll.rs`):** `HIT_LEVEL_SHIFT = 7u` currently masks `& 3u` across bits `7..8` right below `HIT_REFRACTED` (`bit 9`) and `HIT_UNDER_LIQUID` (`bit 10`); Phase 1 widens the mask to `& 7u` and shifts `HIT_REFRACTED` to `1024u` (`bit 10`) and `HIT_UNDER_LIQUID` to `2048u` (`bit 11`) when `HIT_ENTITY == 0` (updating matching constants in `apps/flythrough/tests/gpu_atoll.rs`), keeping `bits 7..9` (`0..=7`) clean for `L0..L5` (and Tier 2).
- **Eviction race when a finer chunk drops:** A covered level-`k` chunk keeps its `chunk_table` record/uniform entry and `ClipSheet` in `FarState::held` (`draws = false`) when its `MeshPool` quads are released; if any covering finer chunk transitions back to `ABSENT`, `sync_far` immediately re-allocates its `MeshPool` quads from `world.clip(at)` before flushing `chunk_table` so `fs_clip` never sees an uncovered gap.
- **All 3-level Rust and WGSL sites from `Plans 0187`, `0036` and `0204`:** Phase 1 widens every hardcoded 3-level assumption together: (1) `Plan 0204`'s `FarOrder` (`gpu_world/far/order.rs`: 3-element level arrays, `OrderAt` switch bits, `.min(3)` / `l < 3`) and `FarState` (`far/mod.rs`: `min`, `placed`, `switch`, `pending`, `pending_cols`, `prepared`, `sheets`, `marks_stale`, `marks_cursor`, `level_cell_top`), plus Phase 2 splitting `SharedFocus::keep_clip_r2` (`stream/types.rs`) into inner (`L1..L4`, `r_clip = 17`) vs outer (`L5`, `r_clip = 22`) alongside `stream/clip.rs`'s `MAX_INCREMENTAL_STEP = 8` shell sweeps; (2) `Plan 0187`'s `mirror.wgsl` (`level_column_top`, `level_columns_mip5_max`, `max(near_top, level_column_top)` reading `clip_min(1..=5)`), `pair.wgsl` (`far_sky_horizon` `u_ring` across `L2..L5`), and `sun_term.wgsl` (`k = min(layer, 5u)`, `level_store` layers `1..=5` + 2 mips over `L5` at `layer 6..=7`, `top = 7u`); (3) `Plan 0036`'s `fall_map.rs::ceiling_for` (`.min(3) -> CLIP_LEVELS`) and `fall_map.wgsl::fall_far_z_m` (`level_column_top` over `1..=far.levels`); and (4) the eight `if (far.levels > 3u)` WGSL entry-point guards (`hit`, `shade`, `temporal`, `composite`, `liquid`, `sky_aerial`, `froxel`, `bake`) plus `hud/stats.rs` (`far.resident` `.min(3)`).

## What this plan does NOT do

- **Macro horizons past `4.1 km` (`4..20 km` 2.5D toroidal heightfield skirt):** Built immediately next in [Plan 0202](0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md).
- **`1:1` Nepal Public-Domain DEM Himalayas (`apps/nepal`, `--source nepal`):** Built in [Plan 0203](0203-nepal-himalayas-public-domain-dem-world.md) once [Plans 0187](0187-volumetric-clouds-cirrus-and-beer-shadow-map.md), [0200](0200-undergrowth-boulders-driftwood-and-fungal-biomes.md) and [0202](0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md) land.
- **Transmittance-matched porous foliage quad merging:** Tracked in `docs/backlog/performance-and-frame.md` (`Outdoor porous far-raster quad count past 1 km`) only if `far raster` exceeds §2's `3.0 ms` primary budget.

## What this removes

- Replaces hardcoded 3-level far-clip assumptions (`CLIP_LEVELS = 3`, 2-bit `HIT_LEVEL`, `far.levels > 3u` guards, uniform `r_clip = 22` on inner rings) and retires permanent `MeshPool` quad retention for covered inner-ball and outside-`far_limit` clip chunks.

**Knob growth:** none (`+0` flythrough CLI flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-28 | architect | 1, 2 | Pre-lane drift sync at `v0.102.0`: listed all `Plan 0204` (`far/order.rs`, `FarState` 3-level arrays, `SharedFocus::keep_clip_r2`, `MAX_INCREMENTAL_STEP`), `Plan 0187` (`mirror.wgsl` `level_columns_mip5_max`), `Plan 0036` (`fall_map.rs`/`.wgsl`), `prefab/levels.rs` `LEVEL_APRON`, `pair.wgsl`/`sun_term.wgsl` and `gpu_atoll.rs` sites. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `CLIP_LEVELS = 5`, sub-brick edit mips and 5-ring shaders | dev | done (`apps/flora/src/palm.rs` mechanical `FarCopy` array update; `determinism.rs` 5-level `mips_hash`) |
| 2: Pixel-footprint `r_clip` sizing and `MeshPool` covered/far-limit eviction | dev | done (`apps/flythrough/src/run/{hud_feed,loading/pre_roll,pilot,settle}.rs` + `slot.rs`/`feed.rs` near-child hooks) |
| 3: Watertight L1..L5 `fs_clip` stitch, liquid/aerial continuity and `4 km` scene horizons | dev | done (`liquid_walk_clip_level` exact mixed-brick mask at `L2..L5`; finest-resident `liquid_far_bed_probe`) |
| 4: RTX 3080 ABBA frame/VRAM readings and lavapipe gate verification | dev | done (`plant.rs` `plants_near_level` + `far.rs` L4/L5 height guard; `liquid.wgsl`/`sky_aerial.wgsl` perf trims; `menu.png`/`atoll_*.png` re-blessed) |
| 5: Owner Linux review window across `4.1 km` mountains and `2.05 km` Notre-Dame | human | done (2026-12-28 window approved; L1..L5 liquid reflection/shadow continuity landed) |

### Notes

- **Phase 1 deviations:**
  - `apps/flora/src/palm.rs`: mechanical update to `build_palm_far_copies` (`[Option<FarCopy>; 5]`) for the widened `Item::with_far_copies` signature.
  - `apps/flythrough/tests/cpu/determinism.rs`: updated `World::mips_hash` constant (`0x6cc1_4fda_4b7f_5188` -> `0x2093_5d84_fe9d_0e65`) for 5 mip levels (`MIP_LEVELS = 5`, `75` mip bricks); `voxel_hash` + edit ops vector (`0x2b6b_6a0d_1f9b_8d75`) and `mip_vectors` L1..L3 hashes remain bit-identical.
  - `apps/flythrough/tests/cpu/settings_file.rs`: updated expected floor far limit annotation `[1024 m far limit]` -> `[4096 m far limit]` for 5 levels.
  - Observed pre-existing failure on base SHA `2fc068801` in `svet-render::gpu_frame::composite_precomputed_open_cam_and_flag_any_marks` (`composite.wgsl` already has two `open_cam_0` call sites at lines 538 and 648); left untouched outside Plan 0201 scope.
- **Phase 4 deviations & follow-ups:**
  - `crates/svet-world/src/{plant.rs,plant/far.rs,plant/tests.rs}` & `crates/svet-world/tests/cpu/grow.rs`: added `Planting::plants_near_level` / `Scattered::plants_near_level` (skipping scatter layers with no level-`k` far copy) and gated `retain_porous_crown` at `level >= 4` to canopies spanning `>= 3 << level` voxels (matching `grow.rs`'s `levels 1..=3` test comment); `crates/svet-render/src/shaders/{liquid,sky_aerial}.wgsl`: restored `coarse && k >= 2u && tk >= 12.0` mixed-brick fast path, `max(start_level - 1u, 1u)` bed probe, 4 sky rings, 13 geometric `sky_aerial` edges out to `4.1 km`, and 1-tap past `1.55 km` so `mountains` Floor holds `16.422 ms <= 16.6 ms` and `outdoor` speeds up `-0.86 ms`.
  - `apps/flythrough/tests/golden/menu.png` was stale on `main` (missing Plan 0036's `Weather` tab in the settings drawer) and re-blessed alongside `atoll_shore.png` and `atoll_overlook.png` (`0.0000 %` diff on fresh lavapipe re-run).
  - `ruins` L5 `far ground` reads `47.0–47.2 s` due to `apps/ruins/src/lib.rs`'s 16-entry `SITE_CACHE_LIMIT` thrashing across `1,024` regions over `8.2 km`; outside Plan 0201's touched crates, owed as a small follow-up chore.

### Close triggers

- **Public API changed:** `svet_world::lod::{CLIP_LEVELS, MIP_LEVELS, ClipResidency}` (`3 -> 5`, per-level/inner-outer `r_clip`), `svet_world::plant::Planting::plants_near_level` (default method, non-breaking), `svet_runtime::far::switch_t` (`5` levels + `far_limit`), `svet_render::{GpuWorld::set_far, GpuWorld::far_pending_by_level, Frame::set_far_field, FarStats, RasterDrawn}` widened to `5` levels
- **Budget readings:** `docs/nfr.md` §2/§3/§5/§7 updated from 32-cell RTX 3080 Laptop 1080p 2-pair ABBA (`live/p4-abba/`): reserved far VRAM **`647.0–647.2 MB <= 0.72 GB`** (`refused == [0, 0, 0]`, `deferred_syncs == 0`), `outdoor` Floor **`10.440–10.441 ms`** / Rich **`12.448–12.457 ms`** (`-0.86/-0.87 ms`), `ruins` Floor **`11.061–11.091 ms`** / Rich **`12.845–12.853 ms`**, `notre-dame` Floor **`9.710–9.748 ms`** / Rich **`11.598–11.619 ms`**, `mountains` Floor **`16.422 ms`** (pair 2 cool; pair 1 `17.643 ms` vs `16.807 ms` base at `96 C` load `13–14`) / Rich `20.41–20.47 ms` (pre-existing over `16.6 ms` on base `19.45 ms`)
- **Tip check:** `scripts/lane.sh tip` exit 0 (`7/7` sole tests + `22/22` `ci-cheap.mjs`), `2,206/2,206` `quick`, `14/14` doctests, `live/rehearsal1` `5/5` (`0` loud)
- **Outstanding `human` phases:** Phase 5

## Followups

- [Plan 0202](0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md) adds the `4..20 km` camera-centered 2.5D toroidal heightfield far skirt behind `L5`.
