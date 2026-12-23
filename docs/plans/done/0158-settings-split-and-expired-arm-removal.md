# 0158: Settings split and expired-arm removal

> **Status:** done, 2026-12-23 (closed clean after review fix `210ce380`)
> **Created:** 2026-12-19
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0055, ADR-0057, ADR-0058
> **Runs:** Tools lane right after 2026-12-22 (Plan 0156 already merged), ahead of Plan 0073

## TL;DR

Remove `EntityLight::Own` and every remaining unpicked render arm expiring after `2026-12-22` (`HistoryKill::Gradient` + `gradient.wgsl` + `"gradient"` in `FRAME_PASSES`, `SkyNormal::Face`, `ShadowWalk::Full`, `StoreRead::Face`, `LightWeights::Normal`, `YoungFilter::Edges`, and seven single-value `lighting.*` rows), unify `Lighting::default()` on `Profile::Floor`'s shipped values, and split four non-consumer test/dead rows (`build.entity_pool_bytes`, `lod.forced_level`, `probe_axis`, `metering`) out of `RenderSettings::FIELDS` so `scripts/budgets.json` drops by `18` settings rows, `14` `Lighting` fields and `8` flags ahead of [Plan 0073](../0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md).

## Context & decision

Today `scripts/budgets.json` sits at `170 / 175` `flythrough` flags (`base: 167`), `80 / 88` `RenderSettings::FIELDS` rows (`base: 79`) and `26 / 26` `Lighting` fields (`base: 26`), `Lighting::default()` and `flythrough::default_lighting()` (`apps/flythrough/src/look.rs`) maintain two defaults, and `RenderSettings` still mixes consumer quality fields with single-experiment `2026-12-22` arms (sun-term arms already left in [Plan 0156](0156-unified-3d-sun-walk-and-static-normals.md)) plus four test-only or unread rows (`build.entity_pool_bytes`, `lod.forced_level`, `probe_axis`, `metering`). Folding the kept `Floor` arms (`EntityLight::World`, `SkyNormal::Smoothed`, `ShadowWalk::Coarse`, `StoreRead::Normal`, `LightWeights::Face`, `YoungFilter::Luma`, `HistoryKill::Edits`, and `light_history_far = true`) and moving remaining test hooks into `svet_render::debug` / `RenderSettings::NOT_SETTINGS` ensures Plan 0073's `settings.toml` serialises only durable consumer settings while keeping `EntitySunShadow::Off` as the permanent slow-adapter switch and leaving `WaterReflection::Off` untouched until its `2026-12-28` expiry.

- **Rejected:** serialising expired exploration knobs and test-only hooks into `settings.toml` in Plan 0073 first (every later removal would emit config warnings on user machines).
- **Rejected:** removing `EntitySunShadow::Off`, `Profile::Performance`, or `WaterReflection::Off` (the first two are explicitly kept by owner rulings on `2026-12-13` and `2026-12-15`; `WaterReflection::Off` from [Plan 0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md) expires `2026-12-28`).

## Implementation phases

### Phase 1: Remove `EntityLight::Own` and expired `sky_light` / `frame` arms
- **Owner skill:** dev
- **What:** Delete `EntityLight::Own`, `SkyNormal::Face`, `ShadowWalk::Full`, `StoreRead::Face`, `LightWeights::Normal`, `YoungFilter::Edges`, and `HistoryKill::Gradient` (retiring all seven single-variant enums/fields, `P_GRADIENT`, `"gradient"` from `FRAME_PASSES`, `gradient.wgsl`, `Targets::strata`, and `--shadow-walk`, `--store-read`, `--history`, `--entity-light`, `--sky-normal`), update `check-surface.mjs` pins, and re-bless `mode_banner.png` and `hud.png`.
- **Files touched:** `crates/svet-render/src/lib.rs`, `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/fields.rs`, `crates/svet-render/src/frame/{mod,settings,baked,compose,encode,encode_binds,output_binds,pass_specs,targets}.rs`, `crates/svet-render/src/frame/settings/sky_light.rs`, `crates/svet-render/src/shaders/{gradient,common,hitrec,light,sky_light,pair,store_read,temporal,atrous}.wgsl`, `crates/svet-render/tests/{gpu_frame,gpu_mirror_alloc,gpu_sun}.rs`, `apps/flythrough/src/{cli,hud,profiler,run,toggles.rs}`, `apps/flythrough/examples/`, `apps/flythrough/tests/`, `apps/flythrough/tests/golden/{mode_banner,hud}.png`, `scripts/check-surface.mjs`
- **Done when:** `gradient.wgsl`, `P_GRADIENT`, `"gradient"` (`FRAME_PASSES` `27 -> 26`, `gpu:gradient` removed from `apps/flythrough/src/profiler/names.rs`) and `Targets::strata` are deleted; `StoreRead::Normal` and `LightWeights::Face` (`Floor`'s shipped ADR-0049 picks) are folded on unconditionally; `node scripts/check-surface.mjs` passes with root `EntityLight` removed (`72 -> 71`); `gpu_frame`, `gpu_sun` and `gpu_hud_golden` pass on lavapipe (`< 8 s` each, with `apps/flythrough/tests/golden/mode_banner.png` and `hud.png` re-blessed and zero scene goldens changed); and all five removed CLI flags are rejected by `flythrough` argument tests (`< 1 s`).

### Phase 2: Fold `lighting.*` debug rows, split test hooks out of `RenderSettings` and unify `Lighting::default`
- **Owner skill:** dev
- **What:** Fold the seven single-value `lighting.*` rows (`light_history_far = true`, `sky_rays = 1`, `sky_history = 64`, `key_history = 256`, `candidates = 8`, `sky_bounce = 0.0`, `column_wait = false`) into constants (adding `LightHooks::sky_rays_off` for term-isolation tests), split `build.entity_pool_bytes`, `lod.forced_level`, `probe_axis` and `metering` out of `RenderSettings::FIELDS`, unify `Lighting::default()` with `Profile::Floor` (deleting `flythrough::default_lighting()`), and lower `scripts/budgets.json`.
- **Files touched:** `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/{fields,tests}.rs`, `crates/svet-render/src/frame/{mod,apply,baked,encode,encode_binds,probe_channel,readings,settings,sky,state}.rs`, `crates/svet-render/src/frame/settings/{hooks,tests}.rs`, `crates/svet-render/src/shaders/{common,pair,shade,sky_atmosphere,sky_light,store_read,temporal}.wgsl`, `crates/svet-render/src/test_support.rs`, `crates/svet-render/tests/`, `apps/flythrough/src/{lib,look,inert,toggles}.rs`, `apps/flythrough/src/{cli,hud,run,test_support}/`, `apps/flythrough/examples/`, `apps/flythrough/tests/`, `apps/flythrough/tests/golden/{mode_banner,hud}.png`, `docs/flythrough.md`, `scripts/budgets.json`
- **Done when:** `Lighting::default()` equals `RenderSettings::profile(Profile::Floor).lighting` (`settings::tests`, `< 1 s`) while a bare `Frame::new` keeps its neutral non-profile start (`lamp_bounce: false`, `Exposure::Manual(1.0)`) until `apply_settings`; `flythrough::default_lighting()`, `--light-history-far`, `--sky-bounce`, `--column-wait`, and `INERT_WHEN`'s `"metering"` row are gone (`--metering` still sets `AutoExposure::metering`); `EntitySunShadow::Off`, `WaterReflection::Off` and `Profile::Performance` remain intact; `scripts/budgets.json` lowers to `flythrough flags` `base: 159, cap: 167` (live `162`), `render settings rows` `base: 61, cap: 70` (live `62`) and `Lighting fields` `base: 12, cap: 12` (live `12`), preserving all open approved headroom (`0127`, `0174`, `0180`, `0036`); and `node scripts/ci-cheap.mjs`, `gpu_golden`, `gpu_outdoor_golden` and `gpu_editor` (`< 9 s` each on lavapipe) exit 0 with zero scene golden diffs.

## Data shapes

```rust
// illustrative: unified consumer RenderSettings with one Lighting::default()
assert_eq!(Lighting::default(), RenderSettings::profile(Profile::Floor).lighting);
```

## Budgets

- **`docs/nfr.md` §3 Memory & §7 Startup:** Deleting the `HistoryKill::Gradient` `Targets::strata` texture (`ceil(W/3) x ceil(H/3)` `Rgba16Float`) and `P_GRADIENT` saves one internal screen target and one compute pipeline definition (`FRAME_PASSES` `27 -> 26`, `+0` ms frame cost, `0` scene golden changes outside HUD text in `mode_banner.png` and `hud.png`).

## Risks & open questions

- **Bare `Frame::new` vs `Lighting::default()` in white-box tests:** `Lighting::default()` adopts `Floor`'s `Exposure::Auto(AutoExposure::default())` and `lamp_bounce: true`, while `FrameState::new` keeps a bare `Frame::new`'s neutral un-profiled start (`Exposure::Manual(1.0)`, `lamp_bounce: false`, matching `aerial: false` and `bloom_levels: 0`) so bare `Frame::new` tests (`gpu_frame`, `gpu_golden` shard parity, `gpu_hud_golden` march copy) stay untouched; white-box tests that construct `Lighting { ..Lighting::default() }` (or formerly `..flythrough::default_lighting()`) for single-frame manual-exposure checks pin `Exposure::Manual(1.0)` and `lamp_bounce: false` explicitly, and unbaked sun/glass isolation tests (`sky_rays: 0`) use `LightHooks::sky_rays_off`.
- **`temporal.wgsl` group-2 binding shift:** Removing `@binding(10) strata_in` shifts consecutive `Group::Own` bindings `11..19` to `10..18` in `temporal.wgsl`, `pass_specs.rs` and `encode_binds.rs`.

## What this plan does NOT do

- Does not add TOML config loading or `--config` (that is Plan 0073, directly unblocked by this plan).
- Does not retire `WaterReflection::Off` (expires `2026-12-28`, Plan 0034), `EntitySunShadow::Off` (permanent), `NormalMode::Gradient27`, `ViewMode`, or `ToneMap::Identity` ([Plan 0167](../0167-endless-crystal-cave-and-hue-keeping-tone-map.md) owns the tone-map trial).
- Does not change any default profile's or scene golden's rendered pixels (`gpu_golden`, `gpu_outdoor_golden`, `gpu_castle_golden` and `gpu_night_golden` stay byte-identical).

## What this removes

- Removes `EntityLight::Own`, `SkyNormal::Face`, `ShadowWalk::Full`, `StoreRead::Face`, `LightWeights::Normal`, `YoungFilter::Edges`, `HistoryKill::Gradient` (and all seven single-variant enums/fields), `gradient.wgsl`, `P_GRADIENT`, `"gradient"` from `FRAME_PASSES` (`gpu:gradient` in `profiler/names.rs`), `Targets::strata`, `light_history_far`, `sky_rays`, `sky_history`, `key_history`, `candidates`, `sky_bounce`, `column_wait`, `build.entity_pool_bytes`, `lod.forced_level` and `probe_axis` (moved to `svet_render::debug` / `NOT_SETTINGS`), top-level `RenderSettings::metering` (`INERT_WHEN`), eight CLI flags (`--shadow-walk`, `--store-read`, `--history`, `--entity-light`, `--sky-normal`, `--light-history-far`, `--sky-bounce`, `--column-wait`), and `flythrough::default_lighting()` (`apps/flythrough/src/look.rs`).

**Knob growth:** `-8` flags (`170 -> 162`), `-18` render settings rows (`80 -> 62`), `-14` `Lighting` fields (`26 -> 12`), `+0` `AutoExposure` fields (`scripts/budgets.json` `base` and `cap` lowered by `-8`, `-18`, `-14`, `0`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-23 | architect (drift check) | all | Pre-lane drift check against `88a2bed6`: dropped `Penumbra`/`KeyFar`/`FarSunStep` already retired by Plan 0156; corrected inverted `StoreRead::Face` and `LightWeights::Normal` removals (`Normal` and `Face` are `Floor`'s shipped ADR-0049 picks); fixed paths (`apps/flythrough/src/look.rs`, `apps/flythrough/tests/golden/{mode_banner,hud}.png`), `FRAME_PASSES` (`27 -> 26`), `check-surface.mjs` `EntityLight` pin, bare `Frame::new` vs `Lighting::default()` and `LightHooks::sky_rays_off` test invariants, the four split `RenderSettings` rows (`build.entity_pool_bytes`, `lod.forced_level`, `probe_axis`, `metering`), and exact post-`0146`/`0034`/`0037`/`0159` `scripts/budgets.json` counts and headroom (`0127`, `0174`, `0180`, `0036`). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Remove `EntityLight::Own` and expired `sky_light` / `frame` arms | dev | done |
| 2: Fold `lighting.*` debug rows, split test hooks out of `RenderSettings` and unify `Lighting::default` | dev | done |

### Notes

- **Phase 1 deviations / rig details:**
  - `crates/svet-render/src/shaders/bake.wgsl` (not listed in Phase 1 `Files touched`, inside named crate `svet-render`): `bake_params` sets `params.lighting = 0`, so offline bake emissive rays always used the full walk; switched `bake.wgsl` line 216 to `shadowed_walk(o, to / dist, dist - 1e-3, false)` while folding `ShadowWalk::Coarse` on unconditionally in live `shadowed()` / `shadowed_styled()` / `sky_light.wgsl` / `bake_sky()`.
  - `crates/svet-render/src/shaders/store_read.wgsl`: added a lossless 1-entry per-pixel `store_table` cache and dropped the dead 5th `store_cell` fallback in `store_brick_value` (`own` is always among the 4 `store_tap` corners with weight `>= 1/256`) so folding `StoreRead::Normal` on unconditionally keeps `temporal_lossless_cuts_match_baseline_and_drop_store_reads` under `12` reads/px with bit-identical lavapipe output hashes.
  - `scripts/check-budgets.test.mjs`: lowered the non-zero counter sanity floor for `Lighting fields` from `>= 20` to `>= 10` (`26 -> 19` in Phase 1, `12` in Phase 2).
  - `crates/svet-render/src/layout_tests.rs`, `crates/svet-render/src/frame/settings/tests.rs`, `crates/svet-render/src/frame/state.rs`, `apps/flythrough/src/look.rs`, `apps/flythrough/src/test_support/`, `docs/flythrough.md`: updated for retired arms/flags/`GRADIENT_STRATUM`; `frame_bytes_hold_the_store_and_no_emissive_history` expected baseline updated `190_667_304 -> 189_847_464` (`-819_840 B` from deleting `Targets::strata`).
- **Phase 2 deviations / rig details:**
  - `crates/svet-render/src/shaders/mirror.wgsl` (`sky_ray_drawn`), `crates/svet-render/src/sky.rs`, `crates/svet-render/src/bake/queue/{message,mod,split_tests,blocked_tests}.rs`, `crates/svet-render/src/layout_tests.rs`, `apps/flythrough/src/daylight.rs` (not listed in Phase 2 `Files touched`, inside named crates `svet-render` / `flythrough`): `mirror.wgsl::sky_ray_drawn()` now gates on `LIGHTING_HOOK_SKY_RAYS_OFF` so no-ray-drawn `gpu_no_record` tests keep exercising the `SOURCE_LEVEL2` + `COVER_CAP` fallback; `BakeQueue::column_wait` remains settable via `set_bake_queue` for the provisional-bake parity test while removed from `StepSettings` and `Lighting`; `sky_cell_mean_rgb` removed from `store_read.wgsl` after retiring `sky_bounce`.
  - `crates/svet-render/tests/gpu_frame.rs` (`temporal_lossless_cuts_match_baseline_and_drop_store_reads`): retiring `lighting.sky_bounce = 0.25 -> 0.0` shifted the `accum` lavapipe hash (`0xd3684a52024ede34 -> 0x91de69b5a8dad470`, frame 0 == frame 1) while `direct`, `pair`, and `moments` stayed bit-identical and reads dropped to `6.94 reads/px` (`sky_reads = 0`).
  - `apps/flythrough/tests/gpu_aerial.rs`, `apps/flythrough/tests/gpu_entities/{sparse_pool,cull_and_sockets}.rs`: reset `frame_index(0)` alongside `reset_history()` for deterministic pair comparisons under unconditional far light history; `cull_and_sockets::capture_snapshot` reads 1-frame `direct_acc` after `reset_history()` so 1e-5 hierarchical matrix rounding does not trigger subnormal (`1.07e-6`) temporal bilinear bleed on frame 2.
  - `apps/flythrough/tests/golden/{hud,mode_banner}.png`: re-blessed on lavapipe for unified `Lighting::default()` (`lamp bounce on`, `exposure auto eye`); zero scene goldens changed.
- **Close-review fix pass:**
  - `apps/flythrough/tests/golden/look_gradient27.png`: re-blessed on lavapipe (`LookRig::on` uses bare `Frame::new` + `filter: true` + `NormalMode::Gradient27`, switching from retired `LightWeights::Normal` to `LightWeights::Face`; `the_default_look_leaves_the_goldens_byte_for_byte` and `f >= 0.01` vs `headlamp.png` pass).
  - `crates/svet-render/tests/gpu_reload.rs` (`far_raster_reloads_and_keeps_old_on_error`): pinned `lamp_bounce: false` and `LightHooks { sky_rays_off: true, .. }` so `svet-render::gpu_reload` passes `5/5` on lavapipe.
  - Cleaned unread `Cell::sky_bounce` (`apps/flythrough/src/test_support/terms.rs`), stale `LIGHTING_STORE_BY_NORMAL`/`LIGHTING_FACE_WEIGHTS` comment (`common.wgsl`), stale fallback clause (`store_read.wgsl`), and stale `candidates 0` wording (`gpu_emissive_stillness.rs`).

### Close triggers

- **Public API changed:** `svet_render::settings` (`Lighting` expired fields/enums removed `26 -> 12`, `RenderSettings::FIELDS` `80 -> 62`, `Lighting::default()` unified with `Profile::Floor`), `svet_render::debug::{set_forced_level, set_probe_axis}` added, `LightHooks::sky_rays_off` added, root `EntityLight` removed (`72 -> 71`, `check-surface.mjs` pins updated), `flythrough::default_lighting()` removed.
- **Budget readings:** `scripts/check-budgets.mjs` (`flythrough flags 162/167`, `render settings rows 62/70`, `Lighting fields 12/12`, `AutoExposure fields 11/11`), `scripts/loc.mjs` and `git diff --shortstat 5fd569cf..210ce380` (`146 files changed, 1112 insertions(+), 2795 deletions(-)`, `-1,683` net lines), and lavapipe `Frame::frame_bytes` (`-819,840 B` at 1280x720) logged in `docs/plans/logs/0158.md` (ASUS ROG Zephyrus G15 GA503QS).
- **Close review & gate:** Fresh-session review on `41cffbce` caught 2 lavapipe gate failures (`flythrough::gpu_look::smoothed_normal_goldens` and `svet-render::gpu_reload::far_raster_reloads_and_keeps_old_on_error`) plus 4 small cleanups; all 6 landed cleanly in `210ce380` (`flythrough::gpu_look` `9/9` + `svet-render::gpu_reload` `5/5` on lavapipe, `7/7` gate `--sole` tests, workspace doctests, `clippy`, `fmt`, `cargo deny`, and `ci-cheap.mjs` `22/22` all green). Full counts in `docs/plans/logs/0158.md`.
- **Outstanding `human` phases:** none

## Followups
