# 0127: Sub-voxel meadow grass, wildflowers, wind and bending

> **Status:** done 2026-12-29 (2.5 cm 32 m toroidal grass, wildflowers, wind and entity push within <= 26 MiB; 2,910/2,910 lavapipe gate)
> **Created:** 2026-12-03
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0129, ADR-0013, ADR-0076, ADR-0090, ADR-0101, ADR-0136
> **Runs:** after Look Polish (`0153`–`0157`) and Plan 0158, stacking Phase 1 off `plan-0207` after `0207` Phase 3 lands, ahead of Plan 0174

## TL;DR

Build `svet-render`'s cosmetic near-camera sub-voxel vegetation ring ([ADR-0129](../../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)) for meadow grass and wildflowers with zero `svet-world` memory, collision or network cost: Phase 1 spikes `5 cm` (`2x`, `16^3`/brick) against `2.5 cm` (`4x`, `32^3`/brick) sub-bricks inside a `64^3`-brick toroidal GPU directory with smooth distance taper over `[R - 2 m, R]`, the owner picks the grain and radius in Phase 2, and Phases 3–6 add patch variety, five-hue wildflowers, directional gust wind (`settings::Wind`) with FSR 2 motion vectors, and entity push-bending trails. The first thing seen is `flythrough --source outdoor --spawn meadow --grass 5cm` and `--grass 2.5cm` toggled live in the window.

## Context & decision

Plan 0081's face-local drawn blades clipped at every step edge, while `10 cm` world-voxel columns read blocky at arm's length and require a passable collision class across `svet-world` and `svet-sim`. Per [ADR-0129](../../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md) (owner interview, 2026-12-19), we drop the `10 cm` world-blade arm, populate a fixed-reservation sparse sub-brick bitmask pool lazily on the GPU around the camera, march occupied bricks inline in `hit.wgsl` with local ray wind/entity shear, and leave 3D canopy fringes and hanging vines to follow-on [Plan 0174](../0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md).

## Implementation phases

### Phase 1: Toroidal sub-voxel ring spike — `5 cm` (`2x`) vs `2.5 cm` (`4x`) meadow
- **Owner skill:** dev
- **What:** Build the `64^3`-brick toroidal directory, fixed-budget sub-brick pool, lazy GPU fill/dig-clear pass, `[R - 2 m, R]` height taper and inline bitmask DDA in `svet-render` behind `--grass off|5cm|2.5cm` at `--spawn meadow`, logging RTX 3080 timings, VRAM and stillness tables in `docs/plans/logs/0127.md`.
- **Files touched:** `crates/svet-render/src/subvoxel/`, `crates/svet-render/src/shaders/subvoxel_fill.wgsl`, `crates/svet-render/src/shaders/subvoxel_walk.wgsl`, `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/{fields,picks,tests}.rs`, `crates/svet-render/src/frame/{apply,compose,encode_binds,marcher,pass_specs,state}.rs`, `apps/flythrough/src/{outdoor.rs,trees/biomes.rs,toggles.rs}`, `apps/flythrough/src/{cli/,hud/modes.rs,hud/modes/,run/profile.rs,settings_file/,toggles/}`, `apps/flythrough/tests/gpu_settings_rows.rs`, `docs/plans/logs/0127.md`
- **Done when:** CPU reference tests (`< 1 s`) pin brick-coordinate invariance across camera moves and edit-box slot clearing; `--grass off|5cm|2.5cm` displays its active arm in the HUD banner (`settings.rs`, `frame/encode.rs`, `settings_file/fields.rs`, `outdoor.rs`, `hud/modes.rs` and `cli/mod.rs` all kept `<= 1,200` lines via submodules); and `docs/plans/logs/0127.md` records quiet RTX 3080 (`Floor`/`Rich` 1080p) `gpu:hit` timings, pool live/reserved bytes, 120-frame FSR 2 rest-change shares and 2 m / 10 m / 20 m stills (exploration: no pre-window pick bar).

### Phase 2: Owner window — `5 cm` vs `2.5 cm` grain and ring radius
- **Owner skill:** human
- **What:** Fly `--spawn meadow` on hills and `--source ruins` on Linux toggling `--grass 5cm` and `--grass 2.5cm` live alongside the Phase 1 readings sheet, picking the sub-voxel grain, default ring radius `R`, and `Profile::Portable` data-preset value.
- **Files touched:** `docs/plans/logs/0127.md`
- **Done when:** The owner's grain, radius and profile picks are recorded in `docs/plans/logs/0127.md`.

### Phase 3: Lock `2.5 cm` grain, `32 m` sparse tuft ring, host-face shadow seam fix and wildflowers
- **Owner skill:** dev
- **What:** Delete `5 cm` (`Grass::Off | On` at `2.5 cm`), widen toroidal directory to `128x128x32` (`R = 32 m`, `[26, 32 m]` taper, `<= 26 MiB` skipping empty-brick slots), grow sparser taller (`25–55 cm`) clumped tufts + `5`-hue wildflowers, and anchor `bake::Store` `+Z` lighting and base `colored_albedo` to the host `GRASS` voxel.
- **Files touched:** `crates/svet-render/src/subvoxel/`, `crates/svet-render/src/shaders/{subvoxel_fill,subvoxel_walk,hit,light,composite}.wgsl`, `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/{fields,picks,tests}.rs`, `apps/flythrough/src/{outdoor.rs,trees/biomes.rs,toggles.rs}`, `apps/flythrough/src/{cli/,hud/modes.rs,hud/modes/,settings_file/}`, `apps/ruins/src/{vegetation.rs,vegetation/}`, `docs/plans/logs/0127.md`
- **Done when:** Only `2.5 cm` (`Grass::Off | On`, `Portable = Off`, `Floor..Rich = On`) remains; CPU tests (`< 1 s`) pin `128x128x32` wrapping, empty-brick slot skip (`overflow == 0` at `R = 32 m` within `<= 26 MiB`), and deterministic patch/wildflower hashes; `the_rich_profile_differs_from_floor_only_in_its_listed_fields` passes; and `docs/plans/logs/0127.md` logs RTX readings and tree-shadow seam stills showing shadowed grass matching shadowed `10 cm` `GRASS` across `R` (exploration).

### Phase 4: Directional gust wind, FSR 2 motion vectors and entity push-bending
- **Owner skill:** dev
- **What:** Add stateless `settings::Wind { direction_deg, strength, gust_scale_m, gust_speed }` (`0` at `strength = 0`), previous-frame wind hit offset for FSR 2 reprojection, and a decaying camera-centered entity push texture so walking creatures bend grass aside along their trail.
- **Files touched:** `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/`, `crates/svet-render/src/frame/apply.rs`, `crates/svet-render/src/subvoxel/push.rs`, `crates/svet-render/src/shaders/subvoxel_walk.wgsl`, `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/fsr2/input.wgsl`, `apps/flythrough/src/{cli/,hud/modes.rs,hud/modes/,settings_file/,toggles.rs}`, `apps/flythrough/tests/gpu_settings_rows.rs`, `docs/plans/logs/0127.md`
- **Done when:** CPU unit tests (`< 1 s`) assert exact zero shear everywhere at `strength = 0` and push-away lean + decay recovery when an entity crosses a cell; wind mode shows in the menu/HUD; and `docs/plans/logs/0127.md` logs motion/stillness and `gpu:hit` readings at strengths `0, 3, 8` and with walking spiders (exploration).

### Phase 5: Owner window — wind gusts, wildflower mix and entity trails
- **Owner skill:** human
- **What:** Fly meadow, forest glades and `ruins` with walking entities across `Floor` and `Rich` on Linux, picking default wind strength/gusts, wildflower density and entity trail recovery speed.
- **Files touched:** `docs/plans/logs/0127.md`
- **Done when:** The owner approves the live meadow look and locks default wind, variety and trail parameters in `docs/plans/logs/0127.md`.

### Phase 6: Lavapipe goldens, stillness & dig-clear gates, and NFR §2/§3 readings
- **Owner skill:** dev
- **What:** Apply Phase 5 defaults, accept `ADR-0129` (marking `ADR-0063` superseded), bless `meadow.png` (`wind = 0`) and `meadow_flowers_rich.png` on lavapipe, add `gpu_subvoxel_grass` stillness and dig-clear tests, and file NFR §2/§3 readings and `flythrough.md` flags.
- **Files touched:** `crates/svet-render/tests/gpu_subvoxel_grass.rs`, `apps/flythrough/tests/gpu_outdoor_golden.rs`, `apps/flythrough/tests/golden/`, `docs/adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md`, `docs/adrs/0063-surface-detail-is-a-procedural-shell-marched-at-the-hit-described-per-material-on-the-render-side.md`, `docs/adrs/README.md`, `docs/flythrough.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/plans/logs/0127.md`
- **Done when:** In `gpu_subvoxel_grass` (`< 8 s` on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe), `wind = 0` with `FSR 2` off produces `0` changed pixels across 16 frames and carving a grass floor brick removes all sub-voxels above it on the dig frame; `meadow.png` and `meadow_flowers_rich.png` pass on lavapipe; NFR §2/§3 readings on RTX 3080 Laptop are filed; and `gate` + `ci-cheap.mjs` exit 0.

## Data shapes

```rust
// illustrative: crates/svet-render/src/settings/
pub enum Grass { Off, On } // Off | Cm5 | Cm2_5 during Phase 1-2 spike; Off | On from Phase 3
pub struct Wind {
    pub direction_deg: f32,
    pub strength: f32,     // 0.0 = bit-still (ADR-0076 rule 1)
    pub gust_scale_m: f32,
    pub gust_speed: f32,
}
```

## Budgets

- **`docs/nfr.md` §2 Primary rays (`<= 3.0 ms` Floor `hit + far raster`) & Rich forms (`<= 6.0 ms` Rich):** Measured via quiet RTX 3080 ABBA (`Floor` & `Rich` 1080p under `ADR-0136`) on `meadow`, `outdoor` forest and `ruins`.
- **`docs/nfr.md` §3 Memory (`<= 1.5 GB` misc VRAM, `+0 B` world RAM/VRAM):** Fixed up-front reservation `<= 26 MiB` (`2 MiB` `128x128x32` toroidal directory + `<= 23 MiB` sub-brick pool + `64 KiB` entity-push texture), never reallocating in the frame (`ADR-0013`).
- **`docs/nfr.md` §5 Streaming & §6 Determinism:** `0.00 ms` chunk generation impact and `0` world hash changes (`svet-world` untouched).

## Risks & open questions

- **`4x` (`2.5 cm`) pool density and grazing march cost:** At `4x`, a `32^3` sub-brick holds `8x` the cells of `2x` (`16^3`); `4^3` macro-occupancy masks skip empty upper air in one `u64` read, and Phase 1 measures both grains directly on RTX 3080 (`Floor` & `Rich`) before Phase 2 picks.
- **Distance-ring seam at `R`:** Tapering blade height smoothly to `0` across `[R - 2 m, R]` while matching blade base hues to the underlying `hit_albedo` colour layer avoids a hard ring boundary (`ADR-0076` rule 3).

## What this plan does NOT do

- Does not add 3D tree-crown leaf fringes, hanging vines/moss strands or canopy wind sway (follow-on [Plan 0174](../0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md)).
- Does not make individual grass blades physical, burnable or harvestable per blade (`ADR-0094` cellular fire operates on `10 cm` host bricks).

## What this removes

- Drops `Plan 0127`'s earlier `10 cm` world-column arm (avoiding a `PASSABLE` collision class in `svet-world` and `svet-sim`), supersedes proposed `ADR-0063` (Plan 0081's dropped drawn shell), and deletes the unpicked Phase 1 grain arm in Phase 3.

**Knob growth:** `+2` flags (`--grass`, `--wind`), `+5` render settings rows (`grass`, `wind.direction_deg`, `wind.strength`, `wind.gust_scale_m`, `wind.gust_speed`), `+0` `Lighting` fields, `+0` `AutoExposure` fields (already reserved in `scripts/budgets.json`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-19 | architect | all | Drop `10 cm` world-blade arm per owner interview; commit to `ADR-0129` toroidal GPU sub-brick ring (`5 cm` vs `2.5 cm` spike) and split 3D foliage/vines into Plan 0174. |
| 2026-12-29 | architect | 1, 3, 4, 6 | Pre-lane drift refresh against `main` (`2e28b648c`, stacking off `plan-0207` Phase 3): name exact `frame/{apply,marcher,encode_binds}`, `fsr2/input.wgsl`, `settings_file/`, `gpu_settings_rows.rs` and `ruins/src/vegetation*` paths, guard `<= 1,200`-line files (`settings_file/fields.rs`, `frame/encode.rs`, `settings.rs`, `outdoor.rs`, `hud/modes.rs`, `cli/mod.rs`), and drop hardcoded `ci-cheap.mjs` step count. |
| 2026-12-29 | architect | 2, 3 | Owner Phase 2 window picked `2.5 cm` (`4x`), requested wider `R = 32 m` (`128x128x32` directory inside `<= 26 MiB` via empty-brick slot skip), sparser taller (`25–55 cm`) clumped tufts, and seamless sunlit + tree-shadowed color matching to `10 cm` `GRASS` by anchoring `bake::Store` `+Z` face lighting and base `colored_albedo` to the host floor voxel. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Toroidal sub-voxel ring spike — `5 cm` (`2x`) vs `2.5 cm` (`4x`) meadow | dev | done |
| 2: Owner window — `5 cm` vs `2.5 cm` grain and ring radius | human | done (picked `2.5 cm`; requested `R = 32 m`, sparser taller tufts, and host-face shadow/albedo match) |
| 3: Lock `2.5 cm` grain, `32 m` sparse tuft ring, host-face shadow seam fix and wildflowers | dev | done |
| 4: Directional gust wind, FSR 2 motion vectors and entity push-bending | dev | done |
| 5: Owner window — wind gusts, wildflower mix and entity trails | human | done (approved `"1 meadow is amazing, pass"`, `"2 pass"` at defaults `Wind { strength: 3.0, gust_scale_m: 14.0, gust_speed: 3.5 }`, `PUSH_RECOVERY_S = 2.2 s`) |
| 6: Lavapipe goldens, stillness & dig-clear gates, and NFR §2/§3 readings | dev | done |

### Notes

- **Phase 1 deviations & findings:** Packed `2.5 cm` (`4x`) slots as `1`-bit `32^3` occupancy + `64`-word `2`-bit column variant map + `12`-word header (`4,400 B`/slot -> `5,719` slots in `24 MiB`) rather than raw `2`-bit `32^3` (`3,054` slots) so `3,912` occupied bricks on hilly `R = 20 m` meadows run with `overflow = 0` inside `<= 26 MiB` (`25.23 MiB` reserved). Changed `hit.wgsl` binding 9 (`glass_sky_e`) from `ReadStorage` to `Uniform` so adding unified `subvoxel_data` keeps `hit.wgsl` at `13` storage buffers (`device.rs` limits unchanged). Noted `+0.88 ms` `gpu:atrous` cost on sub-voxel hits (`hit_axis = -1`) for Phase 3 baked-face fast-path cleanup.
- **Phase 3 deviations & findings:** Sized the `2.5 cm` slot pool to `23.625 MiB` (`5,630` slots) inside `25.78 MiB` (`25.84 MiB <= 26 MiB` with Phase 4 push texture) and moved `32^3` occupancy generation into workgroup shared memory before slot allocation so `R = 32 m` meadows run at `overflow = 0` (`5,199 / 5,630` peak on `--spawn meadow`, `1,942` on `ruins`). Added `subvoxel_host_voxel` in `mirror.wgsl` and set `HIT_AXIS = 2` + host-terrain `gradient27_normal` blend in `hit.wgsl`, eliminating the tree-shadow seam and reclaiming 100% of Phase 1's `+0.88 ms` `gpu:atrous` cost (`1.155 -> 0.267 ms`).
- **Phase 4 deviations & findings:** Fed `EntityPushField` automatically from `EntityMirror::drawn_entity_boxes` (`128 x 128` `Rg16Float` `64 KiB` texture at `0.5 m`/cell = `64 m` span, total reservation `25.84 MiB <= 26 MiB`) with zero new consumer API. Kept `Frame::set_wind` crate-private (`FRAME_PUB_FNS = 75` unchanged) and named the Look menu toggle `grass wind` to avoid colliding with `Group::Weather`'s `wind` slider.
- **Phase 6 deviations & findings:** Clamped `RingTracker::step` `FullRebuild` dispatch bounds to the resident full chunks' brick AABB (`+1` brick in `+z` for top-face blades) so bounded scenes and early streaming frames skip empty unmirrored space, bringing `gpu_subvoxel_grass` to `6.85 s < 8 s` on lavapipe. Synced `plan-0207`'s `main` merge (`407b9b7f8`) before verifying `34/34` lavapipe goldens cleanly with zero unrelated re-blesses.

### Close triggers

- **Public API changed:** `svet_render::settings::{Grass, Wind}` fields on `RenderSettings`, `Frame::set_grass_materials`, `svet_render::debug::{set_grass_ring_radius_m, subvoxel_reserved_bytes, subvoxel_stats}`
- **Budget readings:** `docs/nfr.md` §2 (`gpu:hit` `+0.771 / +0.772 ms` meadow, `+0.488 / +0.497 ms` ruins, Floor `12.66–13.27 ms` / Rich `14.89–15.55 ms <= 16.6 ms` on RTX 3080 Laptop) and §3 (`25.84 MiB <= 26 MiB` fixed reservation, `overflow = 0`, `+0 B` `cave`/`Off`/`Portable`)
- **Tip check:** `scripts/lane.sh tip` exit 0 at `3396abb02` (`7/7` sole gate tests on lavapipe + `24/24` `ci-cheap.mjs`)
- **Outstanding `human` phases:** none

## Followups

- [Plan 0174](../0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md): 3D sub-voxel canopy leaf fringes, hanging vines/moss and tree-crown wind sway over the same `ADR-0129` pool and `Wind` field.
