# 0202: Toroidal heightfield far skirt to twenty kilometres

> **Status:** done 2026-12-28 (4..20 km 2.5D toroidal heightfield far skirt in 3.13 MiB / 0.046 ms RTX, L5 seam blend, ocean/lake macro surfaces and rain-ridge cloud gating)
> **Created:** 2026-12-26
> **Milestone:** M5 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0142 (proposed), ADR-0026, ADR-0028, ADR-0029, ADR-0030, ADR-0031, ADR-0095, ADR-0136
> **Runs:** World / Render lane after Plan 0201 (and closed Plans 0187 and 0036); ahead of Plan 0203

## TL;DR

Build Tier 2 of the multi-kilometre horizon ([ADR-0142](../../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md)) behind [Plan 0201](0201-five-level-far-clipmap-and-mesh-pool-eviction.md)'s `L5` clipmap out to `20 km` (`+0` CLI flags, `+0` `RenderSettings` rows, `< 4 MiB` VRAM, `< 0.30 ms` GPU pass on RTX 3080 Laptop): add an optional pure integer `WorldSource::macro_surface` query (`None` default so caves and bounded rooms pay `0 B` and `0.00 ms`); stream four nested camera-centered toroidal `320^2` `Rg32Uint` height-and-material rings (`~16`, `32`, `64` and `128 m` steps spanning `2..20.5 km`) incrementally on camera movement; and composite a planetary-curved WGSL skirt behind `L5` with macro normals, 6-tap heightfield sun self-shadowing, `E_sky` skylight, Beer-Lambert deep water, `0..32 km` `sky_aerial` transmittance/inscatter, and [Plan 0187](0187-volumetric-clouds-cirrus-and-beer-shadow-map.md)'s `512^2` Beer Shadow Map hook.

## Context & decision

After [Plan 0201](0201-five-level-far-clipmap-and-mesh-pool-eviction.md) reaches `4.096 km` at `10 cm` (`2.048 km` at `5 cm`), outer `4..20 km` mountain ranges ([Plan 0203](0203-nepal-himalayas-public-domain-dem-world.md)) and wide river/ocean basins still terminate at `L5`'s `far_limit` where voxel overhangs subtend `< 1 px`. Per [ADR-0142](../../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), we hand off `far_limit..20 km` to a lazy 4-ring toroidal 2.5D heightfield skirt fed by `WorldSource::macro_surface` and shaded through `svet-render`'s existing `0..32 km` `sky_aerial` volume, Beer-Lambert water model and `cloud_bsm` hook.

## Architecture diagram

```mermaid
flowchart LR
  subgraph svet_world["svet-world (deterministic CPU)"]
    WS["WorldSource::macro_surface\n(None indoors; O(1) column outdoors)"]
  end
  subgraph svet_runtime["svet-runtime"]
    STEP["FarSkirtStep\n(toroidal slab scroll on camera move)"]
  end
  subgraph svet_render["svet-render"]
    TEX[("skirt_rings: 4 x 320^2 Rg32Uint\n3.13 MiB (< 4 MiB, 0 B when None)")]
    PASS["far_skirt.wgsl\n(curved rings + 6-tap sun shadow\n+ Beer-Lambert water + BSM hook)"]
    AER["sky_aerial.wgsl\n(0..32 km transmittance & shafts)"]
    COMP["composite.wgsl\n(L5 -> 20 km overlap blend)"]
    TEX --> PASS
    TEX --> AER
    AER --> COMP
    PASS --> COMP
  end
  WS --> STEP --> TEX
```

## Implementation phases

### Phase 1: Walking skeleton — `WorldSource::macro_surface` and incremental toroidal `FarSkirt` rings
- **Owner skill:** dev
- **What:** Add optional integer `WorldSource::macro_surface` (`None` default for bounded/indoor worlds, forwarded through `StampedSource`/`PlantedSource`/`DecoratedSource`), implement it on `MountainSource`, `RuinsSource`, `NotreDameSource` and `flythrough::outdoor`, and stream four camera-centered toroidal `320^2` `Rg32Uint` rings (`3.13 MiB`, `2..20.5 km`) incrementally on camera steps.
- **Files touched:** `crates/svet-world/src/{lib,source/mod,source/stamped,plant,decorate/mod}.rs`, `crates/svet-runtime/src/far.rs`, `crates/svet-render/src/gpu_world/{mod,far/skirt}.rs`, `apps/terrain/src/mountains.rs`, `apps/ruins/src/lib.rs`, `apps/notre-dame/src/{lib,island}.rs`, `apps/flythrough/src/outdoor.rs`, `crates/svet-world/tests/cpu/clip.rs`, `scripts/check-surface.mjs`
- **Done when:** Headless CPU tests (`< 2 s`, `check-determinism.mjs` clean) verify `UniformSource`/`Cave` return `None` (`0 B` GPU ring allocation), `MountainSource` and `NotreDameSource` return deterministic `MacroSurface` elevations and `LIQUID` water columns matching `coarse_chunk` within half an `L5` cell, and scrolling the camera by one ring cell updates only the entering `1 x 320` toroidal strip (`<= 640` column queries/step, bit-identical to a fresh full-ring build).

### Phase 2: Curved WGSL heightfield skirt pass, `0..32 km` `sky_aerial` and BSM hook
- **Owner skill:** dev
- **What:** Add `far_skirt.wgsl` compositing planetary-curved heightfield rings behind `L5` across `[far_limit - overlap, 20 km]` with central-difference macro normals, 6-tap heightfield sun self-shadow, `E_sky` irradiance, Beer-Lambert deep water, `0..32 km` `sky_aerial` transmittance/inscatter, and `Plan 0187` `cloud_bsm` transmittance when active.
- **Files touched:** `crates/svet-render/src/device.rs`, `crates/svet-render/src/frame/{clouds,encode_binds,far_field,far_skirt,encode,output_binds,pass_specs,pipelines,targets,timer}.rs`, `crates/svet-render/src/shaders/{clouds_common,cloud_march,cloud_reconstruct,far_skirt,sky_aerial,composite}.wgsl`, `crates/svet-render/tests/gpu_far_skirt.rs`
- **Done when:** In `gpu_far_skirt` (`< 8 s` on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe), a `12 km` distant ridge in `MacroSurface` renders past `far_limit` with finite (`0` `NaN`/`Inf`) pixels, planetary curvature drop `-d^2 / (2 R_earth)` matching `sky.bottom_radius`, self-shadow darkening on the anti-sun slope (`lit / shadowed > 1.8`), Beer-Lambert deep-water absorption + Fresnel sky reflection where `liquid.is_some()`, and monotone `sky_aerial` haze convergence toward horizon sky radiance from `4 km` to `20 km`.

### Phase 3: Seamless `L5 -> skirt` join, lavapipe continuity tests and RTX `< 0.30 ms` reading
- **Owner skill:** dev
- **What:** Align the `256 m` `L5`-to-skirt overlap blend, extend `MountainSource` macro relief to `20 km`, verify `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe `gpu_far_skirt` continuity and zero-cost `None` indoor tests (`<= 10 s`), and record RTX 3080 ABBA `PassTimer` (`< 0.30 ms`) and VRAM (`< 4 MiB`) readings.
- **Files touched:** `crates/svet-render/src/shaders/{far_skirt,composite}.wgsl`, `crates/svet-render/tests/gpu_far_skirt.rs`, `apps/terrain/src/mountains.rs`, `apps/flythrough/tests/golden/`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,03-memory}.md`, `docs/plans/logs/0202.md`
- **Done when:** `gpu_far_skirt` (`< 9 s` lavapipe) proves `cave` and `showcase` allocate `0 B` of skirt textures and record `0` skirt dispatches, while land and `LIQUID` water horizons straddling `far_limit` (`4.096 km` at `10 cm`, `2.048 km` at `5 cm`) produce `0` sky-gap pixels and `<= 0.025` linear luma step across the `L5 -> skirt` join; on `RTX 3080 Laptop` 1080p (`perf-lock.sh exclusive`), 2-pair ABBA `PassTimer` reads `gpu:far_skirt < 0.30 ms` (`Floor` and `Rich` frame `<= 16.6 ms`) and `skirt` VRAM `< 4.0 MiB`; `ci-cheap.mjs` (`22/22`) exits `0` and `rehearse-window.mjs` writes `live/session1.sh`.

### Phase 4: Owner Linux review window across `20 km` mountain and Paris horizons
- **Owner skill:** human
- **What:** Fly `live/session1.sh` on Linux across `--source mountains` (`lake`, `ridge`), `--source ruins` (`overlook`) and `--source notre-dame` (`towers`, `skyline`) on `Floor` and `Rich` to confirm seamless `L5 -> 20 km` skirt handoff, curved horizon haze, macro water, and zero scroll pops.
- **Files touched:** `docs/plans/logs/0202.md`
- **Done when:** The owner confirms seamless `L5 -> Tier 2` visual continuity across terrain and water, natural `4..20 km` aerial perspective and sun shadows, and pop-free toroidal scrolling in `docs/plans/logs/0202.md`.

## Data shapes

```rust
// illustrative: crates/svet-world/src/source/mod.rs (pure integer, zero float)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacroSurface {
    pub solid_z: i32,                      // top solid voxel z (inclusive)
    pub material: MaterialId,              // exposed solid MaterialId (!= AIR)
    pub liquid: Option<(i32, MaterialId)>, // optional (liquid_top_z, liquid_mat) above solid_z
}

pub trait WorldSource {
    // ...
    fn macro_surface(&self, _xy: [i32; 2], _cell_voxels: i32) -> Option<MacroSurface> {
        None
    }
}

// illustrative: crates/svet-render/src/gpu_world/far/skirt.rs
// 4 nested toroidal 320 x 320 Rg32Uint layers (~16 m, 32 m, 64 m, 128 m steps -> +-20.48 km):
//   texel.x = bitcast<u32>(solid_z_voxels: i32)
//   texel.y = (solid_mat & 0xFFFu) | ((liq_mat & 0xFFFu) << 12u) | (liq_depth_code << 24u)
// Total texture footprint: 4 * 320 * 320 * 8 B = 3,276,800 B (3.125 MiB < 4.0 MiB; 0 B when None).
```

## Budgets

- **`docs/nfr.md` §3 Memory (`< 4.0 MiB` active VRAM in Misc `<= 1.5 GB`; `+0 B` when `macro_surface` is `None`):**
  - `4 x 320 x 320` `Rg32Uint` toroidal array (`3.125 MiB`) + `< 64 KiB` skirt uniform/ring metadata = **`~3.19 MiB < 4.0 MiB`** (`0 B` on `cave`, `level`, `showcase`, `room`).
- **`docs/nfr.md` §2 Frame (`gpu:far_skirt < 0.30 ms` at 1080p on RTX 3080 Laptop; `Floor` & `Rich <= 16.6 ms`):**
  - Evaluates only on primary/far-raster sky-miss and `256 m` outer-overlap pixels behind `L5` (early-skipping all pixels occluded by near geometry or `L1..L5` inside `far_limit - overlap`), verified via 2-pair ABBA `PassTimer` timestamps on `mountains` and `ruins`.
- **`docs/nfr.md` §5 Streaming (`< 0.10 ms` CPU per toroidal scroll step):**
  - Camera has to move `>= 16 m` (`32 m`, `64 m`, `128 m` on outer rings) to dirty a 1-texel toroidal strip (`320` `O(1)` integer `macro_surface` samples), amortizing to `~0.00 ms` p50 on steady frames.

## Risks & open questions

- **Seam mismatch between discrete `L5` voxel steps (`3.2 m` / `1.6 m`) and smooth heightfield interpolation:** Within the `256 m` overlap `[far_limit - overlap, far_limit]`, `far_skirt.wgsl` blends skirt depth/radiance behind `L5` only past `far_limit - overlap` and matches `L5`'s `sun_term` + `E_sky` + `sky_aerial` formulation so no brightness band appears at `4.1 km` (`gpu_far_skirt` asserts `<= 0.025` luma step).
- **Bindings, `FRAME_PASSES`, `Plan 0187` cloud depth clipping and `Plan 0036` `FallMap`:** Keep `@group(0)` `world_layout` untouched (`25` entries across slots `0..=4, 7..=26`): bind `skirt_rings` (`4 x 320^2 Rg32Uint`) and `FarSkirtUniform` in `far_skirt`'s own `@group(2)` alongside `@group(1)` `Group::CloudsBsm` (`cloud_bsm` sun transmittance, zero duplicate shadow maps), and bind `far_skirt`'s lazy `Rgba16Float` output (`1 x 1` sentinel when `None`) in `composite` `@group(2)` (`output_binds.rs`), raising `SAMPLED_TEXTURES_NEEDED` in `device.rs` from `24` to `25` (or `26` if skirt depth is separate) and `FRAME_PASSES` from `36` to `37` (`<= 64` `PassTimer` bitmask). Slot `"far skirt"` after `"sky aerial"` and before `"cloud march"` so `cloud_march.wgsl` / `cloud_reconstruct.wgsl` (`cloud_quarter_hit_range_m`) and `composite.wgsl` (`composite_cumulus_over_scene`) depth-clip clouds against `min(hit_pos.w, skirt_t_vox)` (without setting `HIT_FOUND` in `hit_info`), letting `4..20 km` peaks occlude valley clouds behind them while foreground clouds composite over lower slopes. `Plan 0036`'s `204.8 m` `FallMap` (`fall_map.wgsl`) stays strictly inside `L0..L1` (`<< far_limit`, zero Tier 2 trace changes), while `far_skirt.wgsl` reads `@group(0)` `weather` (`snow_cover`, `wetness`) for `L5 -> skirt` parity.
- **Large coordinate precision (`20 km` = `200,000` voxels at `10 cm`, `400,000` at `5 cm`):** Well within `WorldLimits::DEFAULT.coord_max` (`+-4,194,304` voxels) and `i32` (`+-2.14e9`); WGSL skirt intersection and projection run in camera-relative float offsets `p - origin` so `f32` precision stays sub-centimetre out to `20 km`.

## What this plan does NOT do

- **3D caves, arches or voxel edits past `far_limit` (`4.1 km` / `2.05 km`):** Tier 2 is strictly a 2.5D solid + liquid macro horizon ([ADR-0142](../../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md)); 3D edits and overhangs live in near chunks + Tier 1 (`L1..L5`).
- **Real-world DEM loading or Himalayan glacier/moraine recipes:** Built in [Plan 0203](0203-nepal-himalayas-public-domain-dem-world.md) on top of `macro_surface` and Tier 2.

## What this removes

- Retires `ADR-0116`'s flat `far_limit` horizon cutoff on outdoor worlds that implement `macro_surface` (keeping `HIT_HAZE` only for genuinely unstreamed `ABSENT` inner clip chunks during fast teleports).

**Knob growth:** none (`+0` flythrough CLI flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields; activates automatically when `far_field` is on and `WorldSource::macro_surface` returns `Some`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-28 | architect | 1, 2, 4 | Pre-lane drift sync at `v0.102.0`: fixed `decorate/mod.rs`, `check-surface.mjs` and `notre-dame` `towers`/`skyline` shot names, pinned `@group(2)` skirt bindings + `SAMPLED_TEXTURES_NEEDED` (`24 -> 25/26` in `device.rs`) + `FRAME_PASSES` (`36 -> 37`), and specified pre-`cloud_march` skirt depth clipping and `FallMap` scope. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `WorldSource::macro_surface` and incremental toroidal `FarSkirt` rings | dev | done |
| 2: Curved WGSL heightfield skirt pass, `0..32 km` `sky_aerial` and BSM hook | dev | done |
| 3: Seamless `L5 -> skirt` join, lavapipe continuity tests and RTX `< 0.30 ms` reading | dev | done |
| 4: Owner Linux review window across `20 km` mountain and Paris horizons | human | done (2026-12-28 window approved; 20 km atoll ocean skirt, L5 blend & rain-ridge cloud gating landed) |

### Notes

- **Phase 1 deviations:** Touched unlisted files inside named crates to wire `World::macro_surface` (`crates/svet-world/src/{store,stream/mod}.rs`), canyon `macro_column` and `Bounded<S>` forwarding (`apps/ruins/src/{canyon,vegetation}.rs`), `flythrough` wrapper forwarding + `FarSkirtStep` wiring (`apps/flythrough/src/{app,mountains,outdoor/vines,structures/mod,trees,run/{mod,far},test_support/{settings,streamed,unit}}.rs`), and `GpuWorld` public-method ratchet (`crates/svet-render/tests/cpu/surface.rs`, `57 -> 59` for `sync_far_skirt` and `far_skirt_bytes`). Stored `surface_z = max(solid_z, liq_z)` in `texel.x` (exact water plane at any depth, zero shoreline height trench) with exact 1..192-voxel liquid depth + quadratic tail to 4,161 voxels in `texel.y[24..32]`.

- **Phase 2 deviations:** Touched unlisted files inside named crates (`crates/svet-render/src/{layout_tests,gpu_world/far/skirt,frame/{compose,mod,readings,upscale}}.rs`) plus profiler pass-name tables (`crates/svet-runtime/src/profiler/mod.rs`, `apps/flythrough/src/profiler/names.rs`) so `"far skirt"` (`FRAME_PASSES` `36 -> 37`), `FarSkirtUniform` layout verification, `composite_hdr_layout` (`upscale.rs`), and `svet_render::debug::far_skirt_*` readings stay synchronized; `far_skirt.wgsl` packs pre-exposed `rgb` + `t_km` (`0.0` miss sentinel) in `Rgba16Float` (`SAMPLED_TEXTURES_NEEDED` `24 -> 25`, `0 B` lazy allocation when `None`).

- **Phase 3 deviations:** Split `MountainShot` / `MOUNTAIN_SHOT_NAMES` into `apps/terrain/src/mountains/shots.rs` (`1191/1200` lines, `check-file-size.mjs` clean, zero API change) and moved `macro_surface` CPU tests into `apps/terrain/tests/cpu/mountains.rs`. No `apps/flythrough/tests/golden/` updates were needed (`mountains_golden`, `outdoor_forest_afternoon_golden`, `ruins_lake_golden`, `gpu_clouds_golden`, and `gpu_far_field` all passed unchanged).

- **Mode 4 review fixes:** Replaced `far_skirt.wgsl` upper-sky early-skip with exact 3D slant `d.z * t_start > dz_top` + steep-peak regression, reused `SkirtRings::scratch` across X-axis scrolls, added `World::macro_surface_sampler` to drop the `RwLock` read guard before evaluation and snapshot once per `sync_far_skirt`, exercised `epoch >= 1` -> `None` in indoor tests, removed stale `#[allow(dead_code)]` and unused `hit_ring`, and split `gpu_far_skirt` into 10 tests (`5.19–8.47 s` solo on lavapipe).

### Close triggers

- **Public API changed:** `svet_world::{MacroSurface, WorldSource::macro_surface}`, `svet_runtime::far::FarSkirtStep`, `svet_render::GpuWorld::{sync_far_skirt, far_skirt_bytes}`, internal `svet-render` `FarSkirt` resources and `"far skirt"` pass
- **Budget readings:** RTX 3080 Laptop 1080p 2-pair ABBA (`live/p3-abba/`, `perf-lock.sh exclusive`, uncapped, 1740 MHz P0, load `5.20–18.72`, loaded: indicative): `gpu:far skirt` **`0.046–0.047 ms < 0.30 ms`** on `mountains lake` & `ruins lake` Floor/Rich (`ruins` Floor `11.126–11.144 ms <= 16.6`, Rich `12.997–13.046 ms <= 16.6`, `mountains` Floor pair 2 `16.516 ms <= 16.6`, `cave` **`0.000 ms`** / **`+0 B`**); `skirt_rings` **`3.125 MiB < 4.0 MiB`** (`+3.955 MiB` lazy `960x540` output target in `frame targets`, `0 B` indoors); updated `docs/nfr.md` (`5309/5500`) and `docs/nfr/{02-frame-budget,03-memory}.md`
- **Tip check:** `scripts/lane.sh tip` exit 0 (`7/7` sole gate tests on lavapipe + `22/22` `ci-cheap.mjs` in `10.0 s`; `live/phase3-tip.log`)
- **Outstanding `human` phases:** Phase 4 (`live/session1.sh`, rehearsed headless in `live/rehearsal1/index.md` with `0` loud lines)

## Followups

- [Plan 0203](0203-nepal-himalayas-public-domain-dem-world.md) exercises the full `10 cm` -> `4.1 km` Tier 1 -> `20 km` Tier 2 stack on a `1:1` US Public-Domain NASADEM slice of the Nepal Himalayas.
