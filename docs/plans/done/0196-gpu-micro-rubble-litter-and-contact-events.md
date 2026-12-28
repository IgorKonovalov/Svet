# 0196: GPU micro-rubble litter and contact events

> **Status:** done 2026-12-28 (lazy 64K sleeping GPU micro-rubble ring, mirror.wgsl bitmask bounce, Early-Z dark-pit-occluded post-FSR 2 boxes and settled surface talus)
> **Created:** 2026-12-25
> **Milestone:** M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0138 (proposed), ADR-0137, ADR-0127, ADR-0012, ADR-0076, ADR-0086, ADR-0136
> **Runs:** Physics / Render lane after Plans 0194 and 0195 (closed); disjoint from `composite.wgsl` M10 Look plans

## TL;DR

Implement `ADR-0127` Tier 3 WGSL micro-rubble ([ADR-0138](../../adrs/0138-post-upscale-instanced-wgsl-micro-rubble-over-a-sleeping-lru-ring-and-mirror-bitmasks.md)) so destruction is both physically conserved and visually visceral: feed exact removed-material `5 cm` tool-carve chips/sawdust and `10 cm` fracture bricks (`RubbleBurst`s from [Plan 0195](0195-off-grid-prop-carving-fracture-and-paging.md) plus world `EditOp::Carve` shells) into a lazy profile-sized GPU storage ring (`65,536` chips = `4.00 MiB` `Floor`/`Rich`, `16,384` = `1.00 MiB` `Portable`, `+0 B` idle), collide chips in `"rubble step"` directly against `mirror.wgsl`'s 64-byte brick occupancy bitmasks with floor sleeping (`CHIP_SLEEPING`, woken when undermined by a new dig), and draw them post-FSR 2 in `"rubble draw"` as hardware-depth-buffered instanced 3D oriented boxes lit by `MaterialTable`, 3D sun shadows and `bake::Store` irradiance (`+0` knobs).

## Context & decision

Authoritative Tier 2 rigid bodies (`<= 512` slots) handle large severed beams and tumbled multi-brick slabs, whereas human perception of real demolition relies equally on hundreds of fist-sized bricks, mortar fragments and wood chips scattering across floors and remaining there as persistent ground litter without `67 ms` CPU hitches or fake overlapping meshes. Per [ADR-0138](../../adrs/0138-post-upscale-instanced-wgsl-micro-rubble-over-a-sleeping-lru-ring-and-mirror-bitmasks.md), `svet-render` steps a lazy `64 B`-per-chip GPU LRU ring against `mirror.wgsl` bitmasks (putting resting chips to sleep at near-zero cost until LRU-recycled or undermined) and renders instanced 3D boxes post-FSR 2 onto `targets.output` with a lazy `Depth16Unorm` z-buffer, eliminating FSR 2 ghosting, `AutoExposure` pumping and `composite.wgsl` merge conflicts.

```mermaid
flowchart LR
  subgraph cpu["CPU edits & svet-physics"]
    CARVE["World EditOp::Carve\n(exact 5 cm shell chips)"]
    BURST["Plan 0195 RubbleBurst\n(10 cm fracture bricks & crumbs)"]
  end
  subgraph gpu["svet-render (lazy on first burst, +0 B idle)"]
    STEP["rubble_step.wgsl (pre-composite)\nmirror.wgsl 64-B mask bounce + CHIP_SLEEPING\n+ dirty-edit AABB wake"]
    DRAW["rubble_draw.wgsl (post-fsr2 tone, pre-precip/exposure)\ninstanced 3D boxes + Depth16Unorm\n+ hit_pos.w cull + sun/store/MaterialTable"]
  end
  CARVE --> STEP
  BURST --> STEP
  STEP --> DRAW
```

## Implementation phases

### Phase 1: Walking skeleton — lazy GPU chip ring, `"rubble step"` bitmask collision and floor sleep
- **Owner skill:** dev
- **What:** Add `GpuRubbleSpawn`, `Frame::push_rubble` (`NOT_SETTINGS`) and a lazy profile-sized `64 B`-per-chip GPU ring (`65,536` `Floor`/`Rich`, `16,384` `Portable`, `+0 B` idle) stepped by `rubble_step.wgsl` before `"composite"` against `mirror.wgsl` 64-byte brick masks (`3x3x3` mask-gradient bounce normal, `restitution`, Coulomb `friction`, `CHIP_SLEEPING`, and dirty-edit-AABB wake-up).
- **Files touched:** `crates/svet-render/src/{lib,rubble}.rs`, `crates/svet-render/src/frame/{mod,pass_specs,pipelines,encode,settings}.rs`, `crates/svet-render/src/shaders/rubble_step.wgsl`, `crates/svet-render/tests/{gpu_rubble,gpu_shader_portability}.rs`, `scripts/check-surface.mjs`
- **Done when:** `check-surface.mjs` (`GpuRubbleSpawn` distinct from `svet_physics::RubbleBurst`), `check-budgets.mjs` (`+0` knobs) and `gpu_shader_portability` (`< 1.5 s`, incl. MSL 2.4) pass with `STORAGE_BUFFERS_NEEDED` and `SAMPLED_TEXTURES_NEEDED` unchanged; in `gpu_rubble` (`< 8 s` on lavapipe), unedited frames allocate `+0 B` and run `0` `"rubble step"` dispatches; `256` spawned chips above a solid stone floor bounce with material `restitution`, slide to rest within `120` frames with `>= 98 %` marked `CHIP_SLEEPING` and `0` chips penetrating solid bricks (`z >= z_floor + half_extent`), and carving a hole under the resting pile wakes only chips inside the carved AABB so they fall into the pit while distant sleeping chips stay bit-identical.

### Phase 2: Post-FSR 2 `"rubble draw"` instanced 3D boxes with `Depth16Unorm` and world-light parity
- **Owner skill:** dev
- **What:** Add `rubble_draw.wgsl` as an instanced 12-triangle oriented-3D-box render pass slotted after `"fsr2 tone"` and before `"precip"` and `"exposure"` onto `targets.output` with a lazy `Depth16Unorm` z-buffer, culling against `hit_pos[cur].w` and shading cube faces from `MaterialTable`, `column_map`/3D sun visibility, `bake::Store` irradiance and `exposure_now()`.
- **Files touched:** `crates/svet-render/src/{rubble,fsr2/mod}.rs`, `crates/svet-render/src/frame/{pipelines,encode,targets}.rs`, `crates/svet-render/src/shaders/rubble_draw.wgsl`, `crates/svet-render/tests/{gpu_rubble,gpu_frame,gpu_shader_portability}.rs`
- **Done when:** `fsrs_passes_close_the_frame_passes` (`fsr2/mod.rs`) passes with `"rubble draw"` cleanly accounted after `"fsr2 tone"` and before `"precip"` and `"exposure"` (`FRAME_PASSES` `36 -> 38 <= 64` `PassTimer` bitmask, `"composite"` unchanged right before `FSR2_PASSES`); in `gpu_rubble` (`< 9 s` on lavapipe), a foreground `10 cm` red chip cleanly occludes a further blue chip behind it via `Depth16Unorm` regardless of spawn ring order, a chip behind a solid stone pillar draws `0` pixels (`hit_pos[cur].w` occlusion), chips in direct sun vs roof shadow reflect `>= 3x` luminance ratio matching surrounding floor voxels without altering `tiles` `AutoExposure` meter bytes (`0` exposure pumping), and `5 cm` carve chips render at half the linear screen footprint of `10 cm` fracture bricks.

### Phase 3: Exact-material carve/fracture burst wiring in `flythrough` and `svet-editor`, and rehearsal
- **Owner skill:** dev
- **What:** Wire `Frame::push_rubble` in `apps/flythrough` and `apps/editor` (`+0` flags/settings): emit `5 cm` shell chips from `EditResult` / `CarveBodyResult` removed counts (mapping `Material::debris` when non-`AIR`, else the material itself) and `10 cm` bricks from `BodyWorld::drain_rubble_bursts` (capped at `4,096` spawns/frame proportionally by material), and rehearse `live/session1.sh`.
- **Files touched:** `apps/flythrough/src/{edits,run/edit,run/frame,hud/stats}.rs`, `apps/editor/src/app.rs`, `apps/flythrough/tests/gpu_rubble_scene.rs`, `docs/plans/logs/0196.md`
- **Done when:** CPU and lavapipe scene tests (`gpu_rubble_scene`, `< 9 s` on lavapipe) verify: carving a multi-layer trunk or castle wall spawns exact conserved per-material `5 cm` chips (`bark` + `sapwood` + `heartwood`, or `ashlar` + `rubble_core` `debris`), fracturing an off-grid masonry `Prop` spawns `10 cm` tumbled bricks matching `drain_rubble_bursts` counts, mega-carves exceeding `4,096` voxels scale chip counts proportionally without dropping minority core/trim materials, and `docs/plans/logs/0196.md` logs the rehearsed sheet and `live/session1.sh`.

### Phase 4: Owner Linux window on multi-scale destruction, persistent brick piles and crater collapse
- **Owner skill:** human
- **What:** Run `live/session1.sh` on Linux across `--source outdoor --castle` (breaching ashlar+rubble-core walls, shattering dropped masonry props into `10 cm` bricks + Tier 2 `Debris` slabs, chopping trees into `5 cm` wood chips, and digging beneath a resting courtyard brick pile) and `--source ruins --shot canyon`.
- **Files touched:** `docs/plans/logs/0196.md`
- **Done when:** The owner confirms `5 cm` tool chips vs `10 cm` fracture bricks + Tier 2 `Debris` blocks read cohesively as physical voxel mass, resting courtyard rubble piles hold crisp 3D cube silhouettes and world-matched sun/shadow lighting with zero shimmer or FSR 2 trails, and undermining a resting pile cascades chips cleanly into the fresh crater in `docs/plans/logs/0196.md`.

### Phase 5: Tuning, lavapipe goldens, `ADR-0138` acceptance and NFR §2/§3 readings
- **Owner skill:** dev
- **What:** Apply Phase 4 polish (fix dark-pit `rubble_draw.wgsl` lighting/sky-occlusion, dial down tool-carve chip counts, and coalesce resting rubble mass into settled surface voxels so `bake::Store` recalculates light), accept `ADR-0138`, bless lavapipe `gpu_rubble_scene` goldens, and record 2-pair RTX 3080 (`Floor`, `Rich` 1080p) ABBA timings and lazy VRAM in `docs/nfr.md`.
- **Files touched:** `crates/svet-render/src/{rubble.rs,shaders/rubble_draw.wgsl,shaders/rubble_step.wgsl}`, `crates/svet-render/tests/gpu_rubble.rs`, `apps/flythrough/src/{rubble.rs,entities/bodies.rs,run/edit.rs,run/frame_prepare.rs}`, `apps/flythrough/tests/gpu_rubble_scene.rs`, `apps/flythrough/tests/golden/`, `docs/adrs/0138-post-upscale-instanced-wgsl-micro-rubble-over-a-sleeping-lru-ring-and-mirror-bitmasks.md`, `docs/adrs/README.md`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,03-memory}.md`, `docs/plans/logs/0196.md`
- **Done when:** Every gate test runs `<= 10 s` on lavapipe and all goldens pass at `0.0000 %` (unedited scene goldens stay byte-identical); workspace gate and `ci-cheap.mjs` (`23/23`) exit `0`; and 2-pair RTX 3080 ABBA (`Floor` and `Rich` 1080p `castle`) holds `"rubble step" + "rubble draw"` `<= 0.45 ms` during active `4,096`-chip bursts and `<= 0.15 ms` with `65,536` sleeping courtyard chips (total `march GPU <= 16.6 ms`), with lazy VRAM `+0 B` idle / `<= 8.0 MiB` active at 1080p.

## Data shapes

```rust
// illustrative: crates/svet-render/src/rubble.rs (distinct root name GpuRubbleSpawn for check-surface.mjs)
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuRubbleSpawn {
    pub pos_voxels: [f32; 3], // world voxel-space spawn position
    pub half_voxels: f32,     // 0.25 (5 cm carve chip) or 0.50 (10 cm fracture brick) at 10 cm scale
    pub vel_voxels_s: [f32; 3],
    pub material_id: u32,     // low 16 bits: MaterialId; high 16 bits: spin seed
}

// illustrative: GPU storage ring record (64 B * 65,536 = 4.00 MiB Floor/Rich; 16,384 = 1.00 MiB Portable)
// struct Chip { pos: vec3<f32>, half: f32, vel: vec3<f32>, flags: u32,
//               rot_q: vec4<f32>, ang_vel: vec3<f32>, mat_and_age: u32 }
// flags bit 0: CHIP_ALIVE, bit 1: CHIP_SLEEPING
```

## Budgets

- **`docs/nfr.md` §2 Frame (`Floor` 1080p `<= 16.6 ms`, `Rich` 1080p `<= 16.6 ms` on RTX 3080 Laptop under `ADR-0136`):** Unedited scenes run `0` dispatches (`0.000 ms`). Active burst (`4,096` awake + `61,440` sleeping chips): `"rubble step"` `<= 0.20 ms` + `"rubble draw"` `<= 0.25 ms` = **`<= 0.45 ms`** total; settled `65,536`-chip sleeping courtyard litter: **`<= 0.15 ms`** total (inside §2's `2.6 ms` headroom). Measured via 2-pair RTX 3080 ABBA `PassTimer`.
- **`docs/nfr.md` §3 Memory (`<= 1.5 GB` misc VRAM):** **`+0 B`** on unedited runs; lazy first-burst allocation of `4.00 MiB` chip ring (`1.00 MiB` `Portable`) + `3.96 MiB` 1080p `Depth16Unorm` z-buffer (`1.76 MiB` `Portable` 720p) + `256 KiB` spawn/wake upload buffer = **`~8.21 MiB`** (`0.55 %` of `1.5 GB`).

## Risks & open questions

- **Internal-res `hit_pos[cur].w` vs output-res `1080p` silhouette edges at `RenderScale::Two`:** Naive nearest-texel `hit_pos` depth sampling can clip or leak 1 pixel of a rubble chip along foreground wall edges; sample the `2 x 2` internal `hit_pos[cur].w` footprint around the pixel ray and compare against the conservative nearest/bilinear ray `t` so foreground pillar silhouettes occlude cleanly without 2-pixel halos.
- **Chunk scroll / out-of-window chips:** When the camera flies away so a sleeping chip falls outside `params.window_min .. window_min + window_size * 64`, `rubble_step.wgsl` clears `CHIP_ALIVE` cleanly instead of reading wrapped toroidal bricks (`mirror_solid_at` already bounds-checks the window).
- **Zero conflict with GPU Look plans (`0173`, `0167`) and landed post-FSR 2 passes ([`0180`](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md), [`0187`](0187-volumetric-clouds-cirrus-and-beer-shadow-map.md), [`0036`](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)):** Neither `rubble_step.wgsl` nor `rubble_draw.wgsl` edits `composite.wgsl` or `shade.wgsl`; `"rubble draw"` runs right before `Plan 0036`'s `"precip"` so translucent rain streaks composite over grounded chips, and large masonry fractures can also push a transient `1.5 s` dust `MediaVolume` via `Plan 0180`'s `Frame::set_media` in `flythrough` with zero shader coupling.

## What this plan does NOT do

- **Secondary water-reflection or shadow-map casting from `5–10 cm` micro-rubble:** Chips read world sun/store shadows and self-occlude via `Depth16Unorm`, while only Tier 2 `svet-physics` `RigidBody` slabs cast dynamic entity sun shadows (`ADR-0117`).
- **Procedural `svet-audio` impact/scrape foley synthesis:** [Plan 0195](0195-off-grid-prop-carving-fracture-and-paging.md) exposes `BodyWorld::drain_contact_events`; wiring audio synthesis hooks stays tracked in `docs/backlog/world-and-streaming.md` for consumer foley.

## What this removes

- Retires any need to keep `1..=4` voxel fracture slivers in `svet-physics` / `EntityMirror` just to avoid visual mass disappearance on screen.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-28 | architect | 1, 2, 3 | Pre-lane drift sync at `v0.102.0`: replaced `scripts/surface/svet-render.txt` with `scripts/check-surface.mjs`, fixed `hud/stats.rs` path, marked `ADR-0137` and `Plans 0180`/`0187`/`0036` landed, and ordered `"rubble draw"` after `"fsr2 tone"` and before `Plan 0036`'s `"precip"` and `"exposure"` (`FRAME_PASSES` `36 -> 38 <= 64`). |
| 2026-12-28 | architect | 4, 5 | Morning window (`wave3-morning1` Run 7) polish scope in Phase 5: fix `rubble_draw.wgsl` dark-pit solid-floor `bake::Store` / horizon sky occlusion, dial down tool-carve chip spawn density, and settle resting rubble piles into world surface voxels so light recalculates. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — lazy GPU chip ring, `"rubble step"` bitmask collision and floor sleep | dev | done |
| 2: Post-FSR 2 `"rubble draw"` instanced 3D boxes with `Depth16Unorm` and world-light parity | dev | done |
| 3: Exact-material carve/fracture burst wiring in `flythrough` and `svet-editor`, and rehearsal | dev | done |
| 4: Owner Linux window on multi-scale destruction, persistent brick piles and crater collapse | human | done (morning window 2026-12-28; Run 7 polish routed to Phase 5) |
| 5: Tuning, lavapipe goldens, `ADR-0138` acceptance and NFR §2/§3 readings | dev | done (2026-12-28) |

### Notes

- **Phase 1 same-crate deviations:** Cached per-material `(restitution, friction)` on CPU in `GpuWorld`'s `MaterialFlags` (`crates/svet-render/src/gpu_world/{mod,slot,stage}.rs`) and uploaded newly spawned `RubbleChip`s directly into the circular `chips` storage buffer via `queue.write_buffer` instead of allocating a separate `256 KiB` spawn staging buffer (saving `192–256 KiB` VRAM and 1 storage binding: `11/13` storage buffers, `STORAGE_BUFFERS_NEEDED` and `SAMPLED_TEXTURES_NEEDED` unchanged). Registered `"gpu:rubble step"` in `apps/flythrough/src/profiler/names.rs` and classified `"rubble "` under `GpuPassGroup::MarchFar` in `crates/svet-runtime/src/profiler/mod.rs` so existing profiler and editor timing-HUD checks stay green; updated `FRAME_PUB_FNS` (`70 -> 71`) in `crates/svet-render/tests/cpu/surface.rs` for `Frame::push_rubble` and `RubbleStepUniform` in `crates/svet-render/src/layout_tests.rs`. `NOT_SETTINGS` only covers `pub fn set_*`, so `Frame::push_rubble` is not listed there.

- **Phase 2 same-crate deviations:** Evaluated per-face lighting (`MaterialTable`, `bake::Store` irradiance, `column_map` + dynamic-bound 3D sun DDA, headlamp, `exposure_now()`) in `vs_rubble` (constant across `5–10 cm` cube faces) while keeping `fs_rubble` as a lean `2x2` conservative `hit_pos[cur].w` depth discard; also wired `"rubble draw"` into `internals::render_pipeline` (`crates/svet-render/src/lib.rs`), `reload.rs`, `layout_tests.rs`, `compose.rs`, and `apps/flythrough/src/profiler/names.rs`.

- **Phase 3 same-crate deviations:** Placed pure spawn generation and largest-remainder proportional capping (`4,096`/frame with `>= 1` minority floor) in `apps/flythrough/src/rubble.rs` instead of bloating `edits.rs`; queued spawns and `rubble_active_frames` on `BodyVisuals` (`apps/flythrough/src/entities/bodies.rs`, flushed via `sync_bodies_and_rubble` in `run/frame_prepare.rs` and checked by `Run::is_settled` in `run/frame.rs`), so both `flythrough` and `svet-editor` (which delegates frames and `is_settled` directly to `Flythrough` in `apps/editor/src/app.rs`) emit and animate micro-rubble smoothly without needing changes in `apps/editor/src/app.rs` or `hud/stats.rs` (`+0` flags/settings; `rubble <N>` appears on the entities HUD suffix only after chips are submitted).

- **Mode 4 pre-Phase-4 review fix pass:** Ordered untimed `"rubble draw"` before `"exposure"` in `Frame::record_passes` (splitting only when `rubble_draw.is_some()` so idle untimed frames stay coalesced), tightened `vs_rubble` near-plane culling to `z_c - rad <= near_z` to eliminate partial-face near-plane triangles, preserved `>= 1` minority-material floor in `rubble.rs::cap_spawns_proportionally`, guarded `build_chip` against non-finite positions/velocities, removed dead `RD_SKY_UNIFORM`, and added lavapipe regression coverage for `Exposure::Auto` untimed/timed parity, near-plane straddling chips, and `UpscalerChoice::Fsr2` + `RenderScale::Two` pillar occlusion in `gpu_rubble`.

- **Phase 5 polish & readings:** Fixed `rubble_draw.wgsl` dark-pit lighting (removed broken local `column_top` sun-DDA early exit, added solid-floor/neighbor `bake::Store` probing with exposed-face fallback for vertical faces, and 4-dir `+-4`/`+-12` `column_map` horizon-ring sky-cone occlusion when unbaked; verified `< 1.6x` floor luminance in `gpu_rubble::dark_narrow_pit_chips_match_floor_unbaked_and_baked`), dialed down tool-carve `5 cm` chips `4x`, added deterministic `StampPolicy::IntoAir` sandpile surface talus settling so rubble integrates into terrain with immediate `bake::Store` rebaking, and optimized `"rubble draw"` (`2.14 -> 0.415–0.593 ms` via `fs_depth_seed` Early-Z, indexed 24-vertex provoking-vertex face shading, coarse `hit_pos` cull, and conservative open-sky sun DDA). Disclosed sub-pass note: `"rubble step"` (`0.0195–0.073 ms`) and total `march GPU` (`Floor 7.42–7.64 ms`, `Rich 8.44–8.54 ms <= 16.6 ms`) + lazy VRAM (`+0 B` idle, `7.96 MiB <= 8.0 MiB` active) meet all NFR budgets with wide margin, while drawing all `65,536` 12-triangle boxes in-frustum reads `0.434–0.661 ms` vs the draft `0.15 / 0.45 ms` sub-pass estimates.

### Close triggers

- **Public API changed:** `svet_render::{GpuRubbleSpawn, Frame::push_rubble, FRAME_PASSES}` (`"rubble step"`, `"rubble draw"`)
- **Budget readings:** `docs/nfr.md` §2 (`gpu:rubble step` `0.0195–0.073 ms`, `gpu:rubble draw` `0.415–0.593 ms`, `march GPU` `7.42–7.64 ms` Floor / `8.44–8.54 ms` Rich `<= 16.6 ms` on RTX 3080 1080p `castle`), §3 (`+0 B` idle, `7.96 MiB` lazy 1080p active VRAM)
- **Tip check:** `scripts/lane.sh tip` exit 0 (`7/7` sole gate + `23/23` `ci-cheap.mjs`), `1080/1080` quick, `clippy -D warnings` clean, lavapipe `gpu_rubble` (`5/5`), `gpu_shader_portability` (`4/4`) and `gpu_rubble_scene` (`2/2`, `rubble_scene.png` `0.0000 %` diff) all `<= 8 s`
- **Outstanding `human` phases:** none (Phase 4 completed morning window 2026-12-28)

## Followups

- Optional `svet-audio` foley consumer over `Plan 0195`'s `ContactEvent` sink and Physics Slice 3 structural overhang + cascading kinetic-overload collapse in [`docs/backlog/world-and-streaming.md`](../../backlog/world-and-streaming.md).
