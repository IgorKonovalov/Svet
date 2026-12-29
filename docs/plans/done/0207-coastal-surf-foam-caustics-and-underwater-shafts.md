# 0207: Coastal surf foam, caustics and underwater shafts

> **Status:** done 2026-12-29 (shipped Water 1.5 stateless coastal surf foam, gentle-slope beach swash, seabed caustics, submerged sun shafts and Snell's-window motion fix within +0 B VRAM and Floor <= 14.97 ms <= 16.6 ms; retired WaterReflection::Off)
> **Created:** 2026-12-28
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0146 (accepted), ADR-0029, ADR-0030, ADR-0055, ADR-0076, ADR-0090, ADR-0135, ADR-0136
> **Runs:** Look lane, after closed Plans 0034 (Water 1), 0036 (Weather 1), 0183 (Atoll), 0184 (Buoyancy & shallow waves) and 0187 (Clouds 1)

## TL;DR

Build Water 1.5 ([ADR-0146](../../adrs/0146-stateless-inline-ocean-surf-foam-beach-swash-caustics-and-underwater-shafts.md)): cure `--source beach` grazing-foreshortened (`1 / |d.z|`) ocean wave Nyquist moiré, infinite-crest washboard stripes, `--source mountains` `-90 deg` nadir `switch_t[0]` circles, missing `cloud_bsm` cloud shadows on water, and submerged Snell's-window FSR 2 pan smear; add stateless `water_bathy`-driven sea-stack/reef wraparound surf foam, storm whitecaps, gentle-slope (`< 25 deg`, `<= 0.30 m`) wet-sand beach swash, analytic wave-Jacobian seabed caustics (`1`-layer `Floor`, `2`-layer chromatic `Rich`) and submerged-only `4`/`6`-tap wave-focused volumetric sun shafts (`+0 B` VRAM, `+0` passes, `+0` texture-limit raises); expose `water_foam` and `water_caustics` (`0.0..=2.0`, `Live`) in a `Water` `Tab`/Inspector group; and retire expired `WaterReflection::Off`.

## Context & decision

Live coastal and alpine runs (`--source beach`, `--source mountains --shot lake`, `--source ruins --shot lake`) exposed grazing horizon wave moiré, parallel plane-wave washboard lines, a nadir near-to-`L1` brightness step, unshadowed water glints under volumetric clouds, and flat foamless shorelines and underwater columns. Per [ADR-0146](../../adrs/0146-stateless-inline-ocean-surf-foam-beach-swash-caustics-and-underwater-shafts.md), we modularize `liquid_waves.wgsl` and `liquid_optics.wgsl`, apply `liquid.wgsl`'s existing `@group(2) @binding(14)` `cloud_bsm_in` across surface sun glint and underwater terms while binding `water_bathy_tex` and `water_wave_tex` inside `liquid.wgsl` (`22 <= 25` sampled textures), composite gentle-slope dry-shore swash through existing `liquid_add`/`liquid_mul` targets (`+0` `composite` bindings), and fix virtual-depth Snell's-window motion vectors in `fsr2/input.wgsl`.

## Implementation phases

### Phase 1: Walking skeleton — grazing Nyquist filter, finite-crest chop, `cloud_bsm` water shadows, nadir blend and `WaterReflection::Off` removal
- **Owner skill:** dev
- **What:** Extract `liquid_waves.wgsl` and `liquid_optics.wgsl` (`hit.wgsl` and `liquid.wgsl` `< 1,000` lines), divide wave Nyquist footprints by `max(abs(d.z), 0.06)`, break infinite Gerstner crests with 2D swell-envelope modulation, apply `liquid`'s `@group(2) @binding(14)` `cloud_bsm_in` across surface sun glint and scatter, blend near-to-`L1` nadir bed shading across `far_turns`, and delete expired `WaterReflection::Off`.
- **Files touched:** `crates/svet-render/src/{settings.rs,test_support.rs}`, `crates/svet-render/src/settings/{picks,tests}.rs`, `crates/svet-render/src/frame/{compose,encode_binds,liquid,mod,pass_specs,pipelines,state}.rs`, `crates/svet-render/src/frame/settings/sky_light.rs`, `crates/svet-render/src/shaders/{hit,liquid,liquid_waves,liquid_optics}.wgsl`, `crates/svet-render/tests/{gpu_liquid,gpu_liquid/continuity,gpu_liquid_coastal,gpu_shader_portability}.rs`, `apps/flythrough/src/settings_file/fields.rs`, `docs/backlog.md`
- **Done when:** `WaterReflection::Off` is removed everywhere (`scripts/check-surface.mjs`, `check-file-size.mjs` and `gpu_shader_portability` exit `0`, `SAMPLED_TEXTURES_NEEDED == 25`); in `gpu_liquid_coastal` (`< 9 s` lavapipe; RTX per-phase), a `4 deg` grazing view over `3 m` waves attenuates sub-pixel wave slope `> 8x` vs `45 deg`, cross-crest slope variance along a `120 m` crest line exceeds `std / mean > 0.12` (deterministic at fixed `time_s`), an overhead `cloud_bsm` shadow (`T = 0.20`) dims open-water sun in-scatter and glint `> 3x`, and a `-90 deg` nadir camera straddling `switch_t[0]` over a `4 m` lake holds `<= 0.025` linear luma step across the near/`L1` boundary.

### Phase 2: `water_foam`, storm whitecaps, `water_bathy` sea-stack wraparound surf foam and gentle-slope beach swash
- **Owner skill:** dev
- **What:** Add `RenderSettings::water_foam: f32` (`0.0..=2.0`, default `1.0`, `ApplyClass::Live`) and `--water-foam`, bind `water_bathy_tex`, `water_wave_tex` and `LiquidUniform` in `liquid` (`22 <= 25` sampled textures, `+0 B` VRAM), and shade storm whitecaps, shallow/sea-stack wraparound Voronoi surf foam + aerated turquoise scatter, and gentle-slope (`< 25 deg`, `<= 0.30 m`) wet-sand swash.
- **Files touched:** `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/{fields,picks,tests}.rs`, `crates/svet-render/src/frame/{apply,encode_binds,liquid,mod,pass_specs,pipelines,settings,state}.rs`, `crates/svet-render/src/shaders/{liquid,liquid_optics}.wgsl`, `crates/svet-render/tests/gpu_liquid_coastal.rs`, `apps/flythrough/src/{cli/mod,cli/outdoor,cli/settings,hud/modes,run/profile,settings_file/fields}.rs`, `apps/flythrough/src/cli/tests/outdoor.rs`, `apps/flythrough/tests/gpu_settings_rows.rs`
- **Done when:** CPU tests (`< 1 s`) verify `RenderSettings::FIELDS` / `SETTERS` / `settings.toml` round-trip and clamping for `water_foam`; in `gpu_liquid_coastal` (`< 9 s` lavapipe; RTX per-phase), `water_foam = 0.0` matches Phase 1 bit-for-bit (`+0 B` dry-world VRAM), `water_foam = 1.0` adds lacy wraparound surf foam within `1.2 m` of an emergent stone sea stack (`luma > 1.35x` deep open water) and storm crest whitecaps at `wind = 16 m/s` (`> 2.5x` crest luma lift vs `3 m/s`), and a `12 deg` sand slope `0.15 m` above `z_surf_m` shows wave-phased swash foam + receding wet darkening while an adjacent `90 deg` vertical stone pier (`n.z == 0`) changes `0` pixels.

### Phase 3: `water_caustics`, wave-Jacobian seabed caustics, submerged sun shafts, Snell motion fix and `Group::Water` Inspector
- **Owner skill:** dev
- **What:** Add `RenderSettings::water_caustics: f32` (`0.0..=2.0`, default `1.0`, `Live`), `--water-caustics` and the `Group::Water` `Tab`/Inspector menu; shade sun/BSM-gated wave-Jacobian seabed caustics (`1`-layer `Floor`, `2`-layer chromatic `Rich`) and `4`/`6`-tap submerged wave-slope sun shafts (`0.00 ms` above water); and reproject non-TIR Snell's-window pixels by virtual hit depth in `fsr2/input.wgsl`.
- **Files touched:** `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/{fields,picks,tests}.rs`, `crates/svet-render/src/frame/{apply,liquid,mod,settings,state}.rs`, `crates/svet-render/src/shaders/{liquid,liquid_optics,fsr2/input}.wgsl`, `crates/svet-render/tests/gpu_liquid_coastal.rs`, `apps/flythrough/src/{cli/mod,cli/outdoor,cli/settings,hud/menu/mod,hud/modes,inspect/scene,run/profile,settings_file/fields,toggles}.rs`, `apps/flythrough/src/hud/modes/water.rs`, `apps/flythrough/tests/gpu_settings_rows.rs`, `apps/editor/tests/cpu/panel.rs`, `docs/flythrough.md`
- **Done when:** CPU + `apps/editor/tests/cpu/panel.rs` tests (`< 2 s`) verify `Group::Water` (`water_reflection`, `water_foam`, `water_caustics`) live slider/cycle mutations via `tree`; in `gpu_liquid_coastal` (`< 9 s` lavapipe; RTX per-phase), `water_caustics = 0.0` changes `0` pixels vs Phase 2, `water_caustics = 1.0` on a sunlit `1.5 m` sand bed produces spatial caustic modulation (`p95 / p50 > 1.25`, `Rich` RGB dispersion `|R - B| > 0.015` on caustic flanks) that collapses to `1.00 +- 0.01` under solid or `cloud_bsm` shadow, a submerged camera pitched `+20 deg` toward the sun renders wave-modulated diagonal shaft contrast (`max - min > 0.04` linear luma, `0` `NaN`/`Inf`), and a submerged horizontal camera translation looking through Snell's window at a `40 m` cliff writes motion vectors within `0.5 px` of virtual refracted parallax.

### Phase 4: Owner Linux look window across `beach`, `mountains` lake and `ruins` underwater dive
- **Owner skill:** human
- **What:** Rehearse a multi-scene sheet (`scripts/rehearse-window.mjs`) and run one live Linux window across `--source beach` (`shore`, `lagoon`, `overlook`, storm wind & underwater reef dive), `--source mountains --shot lake` (`-90 deg` nadir & moving cloud shadows) and `--source ruins --shot lake` cycling `Floor`/`Rich` and `Group::Water` sliders.
- **Files touched:** `docs/plans/logs/0207.md`
- **Done when:** The owner confirms zero grazing horizon moiré or washboard stripes on `beach`, seamless `-90 deg` nadir `switch_t[0]` water on `mountains lake`, natural cloud shadows across open water and sun glint, crisp sea-stack wraparound surf foam and gentle-slope wet-sand swash (`0` vertical-wall climb), shallow lagoon caustics, submerged wave-focused sunbeams, and smear-free underwater Snell's-window camera pans in `docs/plans/logs/0207.md`.

### Phase 5: Tuning, accept `ADR-0146`, lavapipe goldens and RTX 3080 NFR §2/§3 readings
- **Owner skill:** dev
- **What:** Apply Phase 4 visual tuning, accept `ADR-0146`, bless lavapipe water goldens (`gpu_liquid`, `gpu_liquid_coastal`, `gpu_atoll`, `gpu_atoll_golden`, `gpu_ruins`, `gpu_weather_golden`) under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, and record 2-pair RTX 3080 ABBA (`Floor`, `Rich` 1080p) timings and VRAM in `docs/nfr.md` and `docs/nfr/{02-frame-budget,03-memory}.md`.
- **Files touched:** `docs/adrs/0146-stateless-inline-ocean-surf-foam-beach-swash-caustics-and-underwater-shafts.md`, `docs/adrs/README.md`, `crates/svet-render/tests/{gpu_liquid,gpu_liquid_coastal}.rs`, `apps/flythrough/tests/{gpu_atoll,gpu_atoll_golden,gpu_ruins,gpu_weather_golden}.rs`, `apps/flythrough/tests/golden/`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,03-memory}.md`, `docs/backlog.md`, `docs/backlog/look-and-light.md`, `docs/plans/logs/0207.md`
- **Done when:** Every gate test runs `<= 10 s` on lavapipe and all goldens pass at `0.0000 %` while dry-world goldens (`cave`, `castle`, `outdoor`) stay byte-identical; workspace gate and `ci-cheap.mjs` exit `0`; and 2-pair RTX 3080 ABBA (`beach shore` & `ruins lake` 1080p under `perf-lock.sh exclusive`) holds `Floor` `march GPU <= 16.6 ms` above-water and submerged, logs `Floor`/`Rich` pass deltas in `docs/nfr*`, and verifies `+0 B` VRAM growth (`+0 B` dry).

## Data shapes

```rust
// illustrative: crates/svet-render/src/settings.rs & frame/settings/sky_light.rs
pub enum WaterReflection { Sky, #[default] CoarseTrace, FullTrace } // `Off` retired

// Added to `pub struct RenderSettings` (both `ApplyClass::Live`, clamped to `0.0..=2.0`, default `1.0`
// across all profiles; profile tiering controls 1-layer vs 2-layer chromatic caustics and 4 vs 6 shaft taps):
pub water_foam: f32,     // CLI: `--water-foam <0..2>`, settings.toml: `water_foam`
pub water_caustics: f32, // CLI: `--water-caustics <0..2>`, settings.toml: `water_caustics`
```

## Budgets

- **`docs/nfr.md` §3 Memory (`<= 1.5 GB` Misc VRAM, `+0 B` `svet-world` RAM/VRAM):**
  - **`+0 B`** new GPU textures or storage buffers on both wet and dry worlds (reuses `Plan 0034` `liquid_add`/`liquid_mul`, `Plan 0184` `water_bathy_tex`/`water_wave_tex`, and `Plan 0187` `cloud_bsm`; `SAMPLED_TEXTURES_NEEDED == 25` and `STORAGE_BUFFERS_NEEDED == 13` unchanged).
- **`docs/nfr.md` §2 GPU Frame (2-pair ABBA `PassTimer` readings on RTX 3080 Laptop `Floor`/`Rich` 1080p under `ADR-0136`):**
  - Estimated above-water `beach shore` & `ruins lake` `Floor` (`gpu:hit` + `gpu:liquid` net delta): `~0.00 to +0.15 ms` (`Floor` `march GPU <= 16.6 ms`; `0.00 ms` on dry worlds; submerged shaft loop sits inside `if (lrec.submerged)` so above-water pixels execute `0` shaft taps; broader `Rich` headroom optimization follows in the post-roster performance audit in `docs/backlog/tooling-and-process.md`).
  - Estimated submerged `beach lagoon` & `ruins lake` (`4`-tap `Floor`, `6`-tap `Rich` wave shafts): `gpu:liquid` `+0.15–0.35 ms` (`Floor <= 16.6 ms`).

## Risks & open questions

- **Stepped `10 cm` voxel beach stair-stepping on dry-shore swash:** Voxel beaches descend in `10 cm` horizontal terraces separated by vertical `10 cm` risers (`n.z == 0`). Gating dry-shore swash strictly on `rec.n.z >= 0.906` (`< 25 deg`) and `0.0 <= z_hit - z_surf_m <= 0.30 m` (3 terrace steps at `10 cm`) lights horizontal sand treads with advancing/receding foam sheets while leaving vertical stone piers, sea-stack cliffs and steep banks completely clean; Phase 2 pins vertical-wall `0`-pixel invariance and Phase 4 tunes the `0.30 m` band by eye.
- **FSR 2 rest stability on high-contrast caustics and lacy Voronoi foam (`ADR-0076`):** Like Gerstner waves, both caustics and Voronoi foam cells filter smoothly to their mean intensity as pixel footprint exceeds feature wavelength (`smoothstep(2 * footprint_m, 4 * footprint_m, cell_m)`), ensuring zero sub-pixel shimmer at rest when `time_s` is frozen and clean FSR 2 accumulation when animated.
- **Shader & settings file-size gate (`check-file-size.mjs <= 1,200` lines):** `liquid.wgsl` (`1,196` lines), `hit.wgsl` (`1,186` lines), `settings_file/fields.rs` (`1,163` lines) and `settings.rs` (`1,127` lines) sit near the `1,200`-line cap today; Phase 1 extracts shared wave/bathymetry/caustic modules (`liquid_waves.wgsl`, `liquid_optics.wgsl`) in `compose.rs` first so every shader file stays `< 1,000` lines, and `settings_file/fields.rs` splits a submodule if needed to stay `<= 1,200` lines.
- **Recommended fast-path culling & VGPR hygiene (non-blocking guidance ahead of the post-roster perf pass):** (a) on dry pixels (`!lrec.present`), early-out uniformly when `water_foam == 0.0 || wave_active == 0` (or camera altitude sits far above the bathy ring) and bound-check `hit_pos_in` XY (`< 38.1 m` from bathy center) before reading `hit_info_in` or `water_bathy_tex`; (b) evaluate `3x3` Voronoi surf foam only inside shallow `water_bathy_tex` (`depth_H_m < 2.5 m`, using a cheap crest-steepness whitecap term on deep ocean) and fade caustics to `1.0` when `kv_surf <= 0.0`, `depth > 10 m` or `t_s > 64 m`; and (c) resolve `liquid_trace_world_hit` before stateless foam/caustic math so ray-march registers do not stack with optics temporaries.

## What this plan does NOT do

- **Sloped river flow vectors, waterfalls and multi-tick cellular fluids:** Advecting waves along river drainage vectors, vertical waterfall risers and chunk-scale cellular spreading/levelling remain in Water 2 (`docs/backlog/look-and-light.md`) and Physics 6 ([ADR-0094](../../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)).
- **3D displaced breaking-wave voxel geometry or airborne spray particles:** Water surfaces remain flat `LIQUID` faces ([ADR-0029](../../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)); airborne waterfall/surf spray droplets share the client GPU VFX particle kernel (`docs/backlog/look-and-light.md`).
- **Underwater hydrophone audio low-pass or surf ambience:** Tracked in `Diegetic spatial audio` (`docs/backlog/next-up.md`).

## What this removes

- Retires the expired `WaterReflection::Off` (`WATER_REFL_OFF`) enum variant and shader branch across `crates/svet-render` (`docs/backlog.md` expiry `2026-12-28`; `--water-reflection off` CLI choice already left in Plan 0189).
- Replaces `hit.wgsl`'s un-foreshortened infinite-crest plane-wave loop.

**Knob growth:** `+2` flythrough CLI flags (`--water-foam`, `--water-caustics`), `+2` render settings rows (`RenderSettings::water_foam`, `RenderSettings::water_caustics`, `Live`), `+0` `Lighting` fields, `+0` `AutoExposure` fields. Approval authorizes lifting `scripts/budgets.json` (`flythrough flags` `162 -> 164`, `render settings rows` `71 -> 73`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-29 | architect | 1, 2, 3, 5 | Pre-lane drift refresh against `main` (`2e28b648c`): use existing `@group(2) @binding(14)` `cloud_bsm_in` in `P_LIQUID` (`SAMPLED_TEXTURES_NEEDED == 25`, keeping shared `Group::Clouds` intact), keep `Frame::set_water_{foam,caustics}` `pub(crate)` via `Frame::apply_settings` (dropping non-existent `scripts/surface/svet-render.txt`), fix golden test binary names (`gpu_atoll_golden`, `gpu_ruins`), update `1,196`/`1,186`/`1,163` line-cap notes, and drop hardcoded `ci-cheap.mjs` step count. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — grazing Nyquist filter, finite-crest chop, `cloud_bsm` water shadows, nadir blend and `WaterReflection::Off` removal | dev | done (see `docs/plans/logs/0207.md`; rig update in `continuity.rs` uses `ior = 1.0` in place of retired `WaterReflection::Off`, plus `cli/tests/outdoor.rs` 3-arm cycle) |
| 2: `water_foam`, storm whitecaps, `water_bathy` sea-stack wraparound surf foam and gentle-slope beach swash | dev | done (see `docs/plans/logs/0207.md`; split `apps/flythrough/src/settings_file/helpers.rs` out of `fields.rs` to keep `fields.rs` at 733 lines) |
| 3: `water_caustics`, wave-Jacobian seabed caustics, submerged sun shafts, Snell motion fix and `Group::Water` Inspector | dev | done (see `docs/plans/logs/0207.md`; split `panel_water.rs` and `gpu_liquid_coastal/caustics.rs` to stay within test file-size caps) |
| 4: Owner Linux look window across `beach`, `mountains` lake and `ruins` underwater dive | human | done (approved `beach`, `mountains`, caustics & submerged sunbeams; Phase 5 disables default shore surf/swash foam on non-open-sea inland water bodies) |
| 5: Tuning, accept `ADR-0146`, lavapipe goldens and RTX 3080 NFR §2/§3 readings | dev | done (see `docs/plans/logs/0207.md`; open-sea-only `water_foam` default in `flythrough`, `sky_on()` cave-pool guard, `water_wave.wgsl` `-1.0/-2.0` solid-vs-unloaded bathy tag, physical `sigma_s` + `above_column` submerged shafts) |

### Notes

- Phase 1: `overcast_cloud_bsm_stays_seamless_across_switch_t0` in `crates/svet-render/tests/gpu_liquid/continuity.rs` switched from retired `WaterReflection::Off` to `WaterReflection::Sky` with `ior = 1.0` (`F = 0`) on its test lake material so the test keeps its exact oblique camera and `0.015` continuity bar without `cloud_sky_in` cumulus-edge variance; `apps/flythrough/src/cli/tests/outdoor.rs` updated its menu cycle assertion for 3-variant `WaterReflection` (`coarse -> full -> sky -> coarse`).
- Phase 2: split pure parsing/formatting/metric helpers into `apps/flythrough/src/settings_file/helpers.rs` (`442` lines) so `apps/flythrough/src/settings_file/fields.rs` drops from `1,163` to `733` lines (`check-file-size.mjs` headroom for Plan 0207 Phase 3 and stacked Plan 0127).
- Phase 3: put `Group::Water` Inspector test in `apps/editor/tests/cpu/panel_water.rs` (`#[path]` module in `panel.rs`, keeping `panel.rs` at `1,991 <= 2,000` lines) and Phase 3 GPU tests in `crates/svet-render/tests/gpu_liquid_coastal/caustics.rs`; updated `every_editor_inspector_entry_is_wired_or_disabled` for `15` Inspector tabs and tightened `liquid_surface_foam`'s open-water `shallow` ramp to `0.05..=0.35 m` while gating caustics/shafts on `wave_scale > 0` so mirror-flat `gpu_liquid` ponds and `L1..L5` Seine continuity stay exact.
- Phase 5: implemented Phase 4's open-sea-only shore surf/swash foam directive in `apps/flythrough` (`RunMode::default_water_foam()` = `1.0` on `RunMode::Beach`, `0.0` elsewhere unless overridden by `--water-foam`, `settings.toml` or `Layer::Window`, surviving profile cycles and updating on live source switches, plus `GfxPlan` propagation and `Modes::water_foam_default` HUD suppression); fixed three edge bugs found during golden inspection (`sky_on()` guard on surface foam/swash for sealed cave pools, `column_top_if_loaded` solid `-1.0` vs mirror-boundary `-2.0` bathy classification in `water_wave.wgsl`, and physical `sigma_s` + `above_column` occlusion in `liquid_submerged_shafts`); accepted `ADR-0146`, blessed 4 water goldens (`atoll_shore`, `atoll_reef`, `atoll_overlook`, `water_waves_splash`), and recorded 34-cell RTX 3080 1080p ABBA readings (`Floor <= 14.97 ms <= 16.6 ms`, `+0 B` wet & dry VRAM).

### Close triggers

- **Public API changed:** `svet_render::RenderSettings::{water_foam, water_caustics}`, `svet_render::settings::WaterReflection::Off` removed (`pub(crate)` `Frame::set_water_{foam,caustics}` applied via `Frame::apply_settings`; `scripts/check-surface.mjs` and `FRAME_PUB_FNS` unchanged)
- **Budget readings:** `docs/nfr.md` §2 (`gpu:hit` + `gpu:liquid` above-water and submerged 2-pair RTX 3080 ABBA on `beach shore` & `ruins lake` Floor/Rich 1080p) and §3 (`+0 B` VRAM delta verified)
- **Tip check:** `scripts/lane.sh tip` exit 0 at `05148cffb` (`7/7` sole gate tests on lavapipe + `24/24` `ci-cheap.mjs`; `1,156/1,156` CPU `quick` + `0` clippy warnings across 7 crates)
- **Outstanding `human` phases:** none

## Followups
