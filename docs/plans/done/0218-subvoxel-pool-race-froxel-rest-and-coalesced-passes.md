# 0218: Subvoxel pool race, froxel rest and coalesced passes

> **Status:** done 2026-12-31 (lock-free CAS sub-voxel pool pop/cursor bounds + `0..=6144` clamp and eviction pre-clear, `Frame::new` `VolumetricQuality::Off` default + 8-slot edit-box froxel decay + `still > 7.5` frozen rest strata, 2-timestamp `PassTimer` whole-frame `ComputePass` coalescing + idle `svet-editor` timer gating cutting `meadow` `frame encode` CPU `-35.3%`, and walk-free non-walking passes, 1-module `LIGHT_MODULES`, `BindCache::KEEP = 64` + `trailing_zeros()` `SunTerms`, bounded `dig_held`/`Stream` rings, and scale-matched underwater horizon taps; `+0` knobs, `+0 B` VRAM)
> **Created:** 2026-12-30
> **Milestone:** M4 / M7 / M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0013, ADR-0029, ADR-0055, ADR-0076, ADR-0126, ADR-0129, ADR-0133, ADR-0136, ADR-0142
> **Runs:** after Plans 0174 and 0110

## TL;DR

We eliminate the concurrent push/pop race and permanent slot leak on `sv_buf.free_stack` in `subvoxel_fill.wgsl`, restore rest and dig-frame stability on 3D froxels by defaulting bare `Frame::new` to `VolumetricQuality::Off` (keeping `Medium` in `RenderSettings::default()` and discrete profiles), decaying froxel history locally inside edit boxes and freezing `still > 7.5` IGN strata jitter (clearing soak #4 and #7), coalesce default `svet-editor` and `flythrough` `ComputePass`es via a 2-timestamp whole-frame `PassTimer` mode, and strip `42`-VGPR `WALK_WGSL` from non-walking passes alongside shared `LIGHT_MODULES`, cached `far_sun` / `BindCache` views, bounded `dig_held` / `Stream` rings and hoisted underwater horizon taps, first observable in `gpu_subvoxel` churn conservation tests, `gpu_outdoor::flicker` + `gpu_wobble` soak runs, and `Frame` compute-pass counts.

## Context & decision

The [`2026-12-30` `v0.104.0` deep audit](../../reviews/2026-12-30-v0104-deep-audit.md) (§1.1–§1.2, §3.1, §5) surfaced four coupled frame-path bugs and lossless bottlenecks (`docs/nfr.md` §§2, 3, 7):
1. **Sub-voxel pool allocator race ([ADR-0129](../../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)):** Within one `subvoxel_fill` compute dispatch, empty workgroups push freed slots via `atomicAdd(&sv_buf.free_top, 1)` while non-empty workgroups pop via `atomicSub(&sv_buf.free_top, 1)`, causing torn read-before-write duplicate slot ownership and permanent slot leaks whenever empty-stack pops drive `free_top < 0` (`subvoxel_clamp` also omits the upper `SUBVOXEL_FREE_STACK_LEN` bound).
2. **Froxel rest drift & full-frustum dig wipes ([ADR-0076](../../adrs/0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md), [ADR-0133](../../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md)):** `MediaState::new` defaults bare `Frame::new` to `VolumetricQuality::Medium` (`media.rs:146`), `media.rs:416` (`&& !edits_landed`) wipes the entire 3D froxel volume on any single-brick carve (breaking `gpu_outdoor::flicker`), and `froxel.wgsl:712,1172` blends `has_anim_env` drift evaluated with per-frame 8-stratum IGN depth jitter after `still > 7.5` (replacing `67.6%` of resting froxels and breaking `gpu_wobble`).
3. **Per-pass `ComputePass` splitting ([ADR-0126](../../adrs/0126-svet-editor-hosts-an-in-process-frame-profiler-tab-beside-profiler-tracy.md)):** Passing `Some(timer)` on every frame outside `--tester` forces `Frame::record_passes_timed` (~35 individual `ComputePass`es) even in `svet-editor` with Timing HUD and `Profiler` closed, and in standalone `flythrough` with `F3` off where the glance banner only reads 1 whole-frame `gpu` ms total.
4. **Module/bind/ring drag:** Non-walking passes (`P_WATER_WAVE`, `P_FALL_MAP_CLOSE`, `P_FALL_MAP_SCATTER`, `P_PROBE_BLEND`) concatenate `WALK_WGSL` + `MIRROR_WGSL` (`42`-VGPR `var<private> walk`), `LIGHT_MODULES` parses 8 duplicate `ShaderModule`s, `far_sun` and `BindCache::KEEP = 2` churn views/bind groups, `History::dig_held` and `Stream` `Vec<f64>`s grow unboundedly, and underwater `shade.wgsl:705-727` evaluates trig + `144` column loads per pixel.

We separate sub-voxel slot reclaim from pop across dispatches (pushing only in `subvoxel_clear` / a post-fill reclaim list and popping only in `subvoxel_fill`), adopt owner ruling §5.3 #2 (`VolumetricQuality::Off` on bare `Frame::new`, `Medium` on `RenderSettings::default()`) with edit-box-scoped froxel decay and frozen `still > 7.5` strata, add a `whole_frame` 2-timestamp mode on `PassTimer` around `record_passes_untimed`, and apply the lossless module/bind/ring/underwater cuts. Rejected: GPU spinlocks around `free_stack` in `subvoxel_fill` (deadlocks warp lockstep execution on Vulkan/DX12/Metal); allocating a second `PassTimer` for glance mode (loses `ReadbackRing` continuity when toggling `F3`).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Two-phase sub-voxel pool slot reclaim and `free_top` bounds clamp
- **Owner skill:** dev
- **What:** Separate `subvoxel_fill.wgsl` slot release from slot allocation so `sv_buf.free_stack` never races `atomicAdd` pushes against `atomicSub` pops in one dispatch or drops freed slots when `free_top < 0`, clamp `free_top` to `0..=i32(SUBVOXEL_FREE_STACK_LEN)` in `subvoxel_clamp`, and guard `slot < max_slots` in `subvoxel_walk.wgsl`.
- **Files touched:** `crates/svet-render/src/shaders/subvoxel_fill.wgsl`, `crates/svet-render/src/shaders/subvoxel_walk.wgsl`, `crates/svet-render/src/subvoxel/gpu.rs`, `crates/svet-render/src/subvoxel/mod.rs`, `crates/svet-render/src/frame/pass_specs.rs`, `crates/svet-render/src/frame/encode.rs`, `crates/svet-render/tests/gpu_subvoxel.rs`.
- **Done when:** In `crates/svet-render/tests/gpu_subvoxel.rs` (on RTX via `lane.sh phase gpu_subvoxel` and lavapipe): (a) a 64-frame concurrent churn test that simultaneously clears half a populated ring's host bricks to air while planting new grass/foliage bricks in the other half holds exact slot conservation `live_slots + u32(free_top) == alloc_cursor` on every frame with `0` duplicate non-empty `dir` slot indices and `overflow_count == 0`; (b) seeding `free_top = -17` or `i32(SUBVOXEL_FREE_STACK_LEN) + 9` and running `subvoxel_clamp` clamps `free_top` to `0` and `i32(SUBVOXEL_FREE_STACK_LEN)` to the unit.

### Phase 2: Neutral `Frame::new` volumetrics default, local edit-box froxel decay, and frozen rest strata
- **Owner skill:** dev
- **What:** Default bare `Frame::new` to `VolumetricQuality::Off` while keeping `Medium` in `RenderSettings::default()` and discrete profiles, replace `media.rs` full-frustum edit wipes with local edit-box history decay in `froxel.wgsl`, and freeze `froxel.wgsl` IGN shadow-strata jitter once `still > 7.5`.
- **Files touched:** `crates/svet-render/src/frame/media.rs`, `crates/svet-render/src/frame/encode.rs`, `crates/svet-render/src/frame/mod.rs`, `crates/svet-render/src/frame/readings.rs`, `crates/svet-render/src/layout_tests.rs`, `crates/svet-render/src/settings.rs`, `crates/svet-render/src/shaders/froxel.wgsl`, `crates/svet-render/src/shaders/froxel_common.wgsl`, `crates/svet-render/src/shaders/froxel_integrate.wgsl`, `crates/svet-render/tests/gpu_media.rs`, `crates/svet-render/tests/gpu_aerial.rs`, `apps/flythrough/tests/gpu_aerial.rs`, `apps/flythrough/tests/gpu_far_field/clip.rs`, `apps/flythrough/tests/gpu_outdoor_golden.rs`.
- **Done when:** (a) Bare `Frame::new` with `set_sky(Some(...))` allocates `0 B` froxel targets and records `0` froxel dispatches until `apply_settings` or `set_volumetrics` enables `Low`/`Medium`/`High`, while `RenderSettings::default()` and `Profile::{Floor, Rich}` enable `Medium`/`High` unchanged; (b) carving an `r = 1 m` hole under `VolumetricQuality::Medium` (`aerial = true`) updates froxels intersecting the edit AABB while preserving `>= 95%` unchanged `scatter_hist` texels outside the edit ray cone; (c) under `VolumetricQuality::Medium` (`aerial = true`) in `crates/svet-render/tests/gpu_media.rs`, resting outdoor froxels (`still > 7.5`) hold `100.0%` bit-identical `scatter_hist` across subsequent frames (`>= 98%` overall when indoor wisps are active), and both active-froxel soak suites (`flythrough::gpu_outdoor_golden` `media_dawn_golden` and `flythrough::gpu_aerial` `sunset_walls_canyon_rotation_valley_fog_and_indoor_wisps`) pass via `scripts/lane.sh soak-one`.

### Phase 3: Coalesced default `ComputePass`es via 2-timestamp `PassTimer` mode and idle editor timer gating
- **Owner skill:** dev
- **What:** Add a 2-timestamp whole-frame timing mode on `PassTimer` for the `flythrough` glance banner when `F3` stats HUD is closed, and pass `None` in `svet-editor` when Timing HUD and `Profiler` capture are closed (plus untimed headless runs), so default frames run `record_passes_untimed`'s coalesced `ComputePass`es.
- **Files touched:** `crates/svet-render/src/frame/timer.rs`, `crates/svet-render/src/frame/encode.rs`, `crates/svet-render/src/frame/readings.rs`, `apps/flythrough/src/run/frame.rs`, `crates/svet-render/tests/gpu_frame.rs`, `apps/editor/tests/cpu/profiler.rs`.
- **Done when:** `gpu_frame` verifies that a default outdoor `Frame::encode` records `<= 6` coalesced `ComputePass`es (via `compute_passes` reading) in both untimed (`None`) and whole-frame 2-timestamp `PassTimer` mode (vs `>= 25` in per-pass mode) while resolving a finite positive total frame `ms` in slot `0`; and `svet-editor` with Timing HUD and `Profiler` capture closed runs untimed (`<= 6` compute passes), switching cleanly to per-pass breakdown on the first frame Timing HUD or `Profiler` capture opens.

### Phase 4: Pipeline module slimming, shared `LIGHT_MODULES`, bind/ring bounds, and underwater horizon taps
- **Owner skill:** dev
- **What:** Strip `WALK_WGSL` and `MIRROR_WGSL` from non-walking passes, share one `ShaderModule` across `LIGHT_MODULES` variants, cache `far_sun` bind groups with `trailing_zeros()` dirty-word scans, lift `BindCache::KEEP` to `64`, bound `History::dig_held` and `Stream` telemetry rings, and hoist unit octants plus mip-sampled `level_columns` in underwater `shade.wgsl`.
- **Files touched:** `crates/svet-render/src/frame/pass_specs.rs`, `crates/svet-render/src/frame/pipelines.rs`, `crates/svet-render/src/frame/far_sun.rs`, `crates/svet-render/src/gpu_world/sun_term.rs`, `crates/svet-render/src/gpu_util.rs`, `crates/svet-render/src/frame/state.rs`, `crates/svet-render/src/frame/encode.rs`, `crates/svet-render/src/shaders/shade.wgsl`, `apps/flythrough/src/streaming.rs`, `crates/svet-render/tests/gpu_frame.rs`, `crates/svet-render/tests/gpu_liquid_coastal.rs`, `docs/plans/logs/0218.md`.
- **Done when:** (a) `P_WATER_WAVE`, `P_FALL_MAP_CLOSE`, `P_FALL_MAP_SCATTER` and `P_PROBE_BLEND` build and pass `gpu_water_waves`, `gpu_weather` and `gpu_frame` without `WALK_WGSL`, and `LIGHT_MODULES` creates `1` shared `wgpu::ShaderModule` across its specialization variants (`>= 7` fewer module parses); (b) `MAX_EDITS + 8` staggered carves within `17` frames keep `History::dig_held.len() <= MAX_EDITS` retaining the `MAX_EDITS` newest boxes, and `Stream` telemetry rings stay `<= RUN_SERIES_FRAMES` after `100,000` frames; (c) intermittent passes (`sky`, `subvoxel`, `fall_map`) incur `0` `BindCache` recreations across `16`-frame idle gaps, underwater `gpu_liquid_coastal` holds `SSIM >= 0.999`, and an RTX 3080 ABBA `--profiler-dump` on `beach --shot reef` and `ruins --shot meadow` records coalesced pass and underwater `light` timings in `docs/plans/logs/0218.md`.

## Data shapes

```rust
// illustrative: crates/svet-render/src/frame/timer.rs
impl PassTimer {
    /// Toggles whole-frame 2-timestamp mode (query 0 at first pass start, query 1 at final pass
    /// end around coalesced `record_passes_untimed`) vs per-pass timestamp pairs.
    pub fn set_whole_frame(&self, whole_frame: bool) { .. }
    pub fn whole_frame(&self) -> bool { .. }
}
```

```rust
// illustrative: crates/svet-render/src/frame/state.rs
pub(super) struct HeldEdit {
    pub(super) aabb: [[i32; 3]; 2],
    pub(super) frames_left: u8,
}
// Fixed `MAX_EDITS` ring keeping newest boxes and expiring `frames_left == 0` per encode.
```

## Budgets

- **Frame GPU & CPU (`docs/nfr.md` §2, RTX 3080 Laptop + Ryzen 9 5900HS):** Coalescing ~35 individual `ComputePass`es into `<= 6` passes on default `flythrough` and idle-profiler `svet-editor` runs cuts `wgpu` pass-boundary validation/barrier overhead; hoisting octant vectors and mip-sampling `level_columns` for `d_r >= 512` cuts submerged `beach --shot reef` `gpu:light` (`1.14 / 2.16 ms` Floor/Rich base). Measured via interleaved ABBA `--profiler-dump` pairs under `perf-lock.sh exclusive`.
- **Pipeline compile & lavapipe startup (`docs/nfr.md` §7):** Sharing one `wgpu::ShaderModule` across `LIGHT_MODULES`, stripping `WALK_WGSL` (`45.7 KB`) + `MIRROR_WGSL` (`18 KB`) from 4 non-walking passes, and defaulting bare `Frame::new` to `VolumetricQuality::Off` avoids 3 froxel pipeline compiles + `128x72x64` dispatches across legacy `gpu_*` tests.
- **VRAM & host RAM (`docs/nfr.md` §3):** `+0 B` steady VRAM (reclaim scratch inside `<= 26.00 MiB` sub-voxel cap; `History::dig_held` capped to `MAX_EDITS`; `Stream` series bounded to `RUN_SERIES_FRAMES`).

## Risks & open questions

- **Merge coordination with [`Plan 0174`](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) and [`Plan 0110`](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md):** Both touch `subvoxel_fill.wgsl`, `froxel.wgsl`, `shade.wgsl` and `frame/pipelines.rs`. `0218` runs strictly after `0174` and `0110` merge to `main`, rebasing its `subvoxel_fill` reclaim separation and `LIGHT_MODULES` sharing onto their final shader layout.
- **2-timestamp bracket around encoder copies and post-FSR 2 render passes:** `record_passes_untimed` splits compute passes around `copy_tone_input` and post-FSR 2 render draws (`rubble draw`, `thermal`, `lightning`, `precip`). Stamp `beginning_of_pass_write_index: Some(0)` on the very first recorded pass of the frame and `end_of_pass_write_index: Some(1)` on the very last recorded pass (`exposure` or final render pass) so `ms[0]` measures true whole-frame GPU work without resolving unwritten queries (`VUID-vkCmdCopyQueryPoolResults-None-08752`).
- **Near-cap files (`frame/encode.rs` `1,198` lines, `shaders/froxel.wgsl` `1,190` lines):** Keep `encode.rs` and `froxel.wgsl` well below `1,200` lines by placing `record_passes_*` in `frame/record.rs` and shared froxel helpers in `froxel_common.wgsl` (coordinating with the P1 file-split chore).

## What this plan does NOT do

- Does not change `RenderSettings::default().volumetrics` (`VolumetricQuality::Medium`) or any named `Profile` preset.
- Does not amortize open-air `[24 m, 96 m]` far-slice froxel sun shadows across frames (parked in `docs/backlog/performance-and-frame.md`).
- Does not consolidate `gpu_*` integration test binaries onto shared `Frame`s (handled by [`Plan 0221`](../0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md)).

## What this removes

- Removes concurrent in-dispatch `free_stack` pushes from `subvoxel_fill.wgsl`, full-frustum `!edits_landed` froxel history resets from `frame/media.rs`, `WALK_WGSL`/`MIRROR_WGSL` concatenation from `P_WATER_WAVE`, `P_FALL_MAP_CLOSE`, `P_FALL_MAP_SCATTER` and `P_PROBE_BLEND`, duplicate `LIGHT_MODULES` `ShaderModule` parses, and unbounded `Vec` growth in `History::dig_held` and `flythrough::streaming::Stream`.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-30 | orchestrator | 2 | Taken on recommendation (lane rule 14): `flicker.rs` (soak #4) and `gpu_wobble.rs` (soak #7) leave `SkyState::aerial == false` (`froxel_active() == false`) and miss due to post-`0188`/`0194`/`0199`/`0200` `Spawn::Forest` boulder/undergrowth/ragged-carve scene drift rather than froxels; scoped Phase 2 Done-when (c) to proving `100.0%` outdoor froxel rest-freeze (`still > 7.5`) under `aerial = true` in `gpu_media.rs` + both active-froxel soak suites (`media_dawn_golden`, `gpu_aerial`), routing non-froxel `Spawn::Forest` soak #4 & #7 to Plan 0221 Phase 2's soak clear. |

## Implementation log

Readings log: [`docs/plans/logs/0218.md`](logs/0218.md)

| phase | owner | state |
|---|---|---|
| 1: Two-phase sub-voxel pool slot reclaim and `free_top` bounds clamp | dev | done (lock-free CAS pop/cursor bounds in `subvoxel_fill.wgsl`, `0..=SUBVOXEL_FREE_STACK_LEN` clamp in `subvoxel_clamp`, chunk-eviction ring pre-clear in `subvoxel/ring.rs`, and 64-frame churn conservation + clamp bounds test in `gpu_subvoxel.rs`; `subvoxel_walk.wgsl` `slot < max_slots` guard already landed in `c056b56e4`) |
| 2: Neutral `Frame::new` volumetrics default, local edit-box froxel decay, and frozen rest strata | dev | done (bare `Frame::new` defaulted to `VolumetricQuality::Off`, 8-slot local edit-box froxel decay in `media.rs` / `froxel.wgsl`, frozen `still > 7.5` IGN strata + outdoor rest shadow-march skip, 4 bare-frame aerial test helpers updated to enable `Medium`, and `gpu_media` + `media_dawn_golden` / `gpu_aerial` soak checks green) |
| 3: Coalesced default `ComputePass`es via 2-timestamp `PassTimer` mode and idle editor timer gating | dev | done (`PassTimer::set_whole_frame` / `whole_frame` / `copy_was_whole_frame` 2-timestamp bracket across `far_field.rs` and `record.rs`, `Run::timer_mode` + `InspectApp::set_want_pass_timings` idle `svet-editor` / headless gating, verified in `gpu_frame` and `svet-editor` `profiler` CPU tests) |
| 4: Pipeline module slimming, shared `LIGHT_MODULES`, bind/ring bounds, and underwater horizon taps | dev | done (walk-free `P_WATER_WAVE` / `P_FALL_MAP_CLOSE` / `P_FALL_MAP_SCATTER` / `P_PROBE_BLEND` via split `water_bathy.wgsl`, `fall_map_trace.wgsl`, `probe_trace.wgsl`, shared 1-module `LIGHT_MODULES`, `BindCache::KEEP = 64` + `far_sun` `io_at` + `trailing_zeros()` `SunTerms`, `MAX_EDITS` `History::dig_held` + `RUN_SERIES_FRAMES` `Stream` rings, hoisted underwater octants + mip-sampled `level_columns`, and RTX 3080 ABBA batch logged in `docs/plans/logs/0218.md`) |

### Notes

- **Phase 1 (`crates/svet-render`):** `Plan 0174` (`f49e30fba`) and `c056b56e4` had already landed pop-only `svf_write_empty` and `subvoxel_walk.wgsl`'s `slot < max_slots` bound; Phase 1 closed the remaining empty-stack `atomicSub` negative `free_top` drift and `alloc_cursor` overflow via lock-free CAS in `subvoxel_fill.wgsl`, added the upper `i32(SUBVOXEL_FREE_STACK_LEN)` clamp in `subvoxel_clamp`, added `svf_is_slot` `< max_slots` validation, and added chunk-eviction ring clearing in `subvoxel/ring.rs` (touching `subvoxel/ring.rs`, `frame/subvoxel.rs`, `frame/encode_binds.rs`, and `lib.rs` `internals` inside `svet-render` for white-box pool audit/clamp dispatch).
- **Phase 2 (`crates/svet-render`, `apps/flythrough`):** Defaulting bare `Frame::new` to `VolumetricQuality::Off` required setting `s.volumetrics = Medium/Off` in the 4 bare-frame aerial/mist test helpers (`svet-render/tests/gpu_aerial.rs`, `flythrough/tests/{gpu_aerial.rs, gpu_far_field/clip.rs, gpu_outdoor_golden.rs}`, also shrinking `svet-render::gpu_aerial` `floor`/`sealed` worlds to `64 MiB` `small(MirrorWindow::Fixed)`). Verified `SkyState::aerial == false` (`froxel_active() == false`) in `flicker.rs` and `gpu_wobble.rs`; amended Done-when (c) to prove `100.0%` outdoor froxel rest-freeze + `>= 98%` wisp-active rest-freeze in `gpu_media.rs` plus active-froxel soak tests `media_dawn_golden` and `gpu_aerial`.
- **Phase 3 (`crates/svet-render`, `apps/flythrough`, `apps/editor`):** Wired whole-frame 2-timestamp bracketing through `frame/record.rs` (where `record_passes_untimed` was extracted in `c056b56e4`) and `frame/far_field.rs`, registered `set_whole_frame` in `settings/profiles.rs` (`RenderSettings::NOT_SETTINGS`), tagged in-flight `ReadbackRing` copies via `PassTimer::copy_was_whole_frame` in `flythrough/src/run/hud_feed.rs`, wired `InspectApp::set_want_pass_timings` across `editor/src/{inspect_app.rs, app.rs}` and `flythrough/src/{app.rs, setup.rs, run/hud_state.rs, run/profiler_ctl.rs}`, and nudged `composite_precomputed_open_cam_and_flag_any_marks` camera pose from integer edge `(32.0, 32.0, 18.0)` to voxel centre `(32.5, 32.5, 18.0)` so GPU SFU `cos(pi/2)` does not straddle the `x < 32` overhang edge now that bare `Frame::new` runs `VolumetricQuality::Off`.
- **Phase 4 (`crates/svet-render`, `apps/flythrough`):** Extracted walking entry points into `shaders/{water_bathy,fall_map_trace,probe_trace}.wgsl` (registered in `frame/compose.rs` so `water_wave.wgsl`, `fall_map.wgsl`, and `probe_update.wgsl` compile without `WALK_WGSL` or `MIRROR_WGSL` while satisfying global WGSL helper uniqueness), added `column_top_if_loaded_mip` in `shaders/mirror.wgsl`, exposed `debug::{dig_held_boxes, shader_modules_created}` and `internals::{pass_links_walk_and_mirror, build_all_light_variants}` across `frame/readings.rs` and `lib.rs`, split new `gpu_frame` tests into `tests/gpu_frame/phase4.rs` to keep `tests/gpu_frame.rs` `< 2,000` lines, updated `VecDeque` ring readers in `flythrough/src/run/{frame,frame_prepare,loading,loading/pre_roll,mod,pilot}.rs`, and ran the RTX 3080 ABBA batch across `beach --shot reef`, `ruins --shot lake`, `outdoor --spawn meadow` (since `meadow` is an `outdoor` `--spawn`), and `ruins --path ruins` coalesced 2-timestamp `--report`.

### Close triggers

- **Public API changed:** `Frame::new` starts at `VolumetricQuality::Off` (unchanged `Medium` when `RenderSettings::default()` or discrete profiles are applied); `PassTimer::set_whole_frame` / `whole_frame` / `copy_was_whole_frame` and `InspectApp::set_want_pass_timings` added
- **Budget readings:** `docs/nfr.md` §§2, 3, 7 (RTX 3080 Laptop ABBA coalesced `ComputePass` + submerged `beach --shot reef`, `ruins --shot lake`, `outdoor --spawn meadow`, and `ruins --path ruins` timings; sub-voxel pool `<= 26.00 MiB`; `+0 B` steady VRAM) in `docs/plans/logs/0218.md`
- **Tip check:** exit 0 at `b59c0dde6`
- **Outstanding `human` phases:** none

## Followups
