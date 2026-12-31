# 0226: Consumer lifecycle, enclosed profiles and API ergonomics

> **Status:** done 2026-12-31 (O(1) world-swap micro-rubble reset + `Frame::clear_rubble`, zero-knob `RenderSettings::without_sky` & `enclosed` + sky-less `SKY_AERIAL`/froxel guards, `GpuWorldConfig::device_request` + `GpuWorld::sync_and_submit` & unsubmitted-sync debug guard, `[i32; 3]` coord conversions + `Frame::invalidate_edit`, `Output::clock`, FSR 2 scale-preserving `Frame::resize_output`, `Pacing::cap` and refreshed examples/guide; `+0` knobs, `+0` root symbols, `+0 B` steady VRAM)
> **Created:** 2026-12-31
> **Milestone:** M1 / M2 / M4 / M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0001, ADR-0006, ADR-0055, ADR-0057, ADR-0088, ADR-0105, ADR-0138, ADR-0145
> **Runs:** after Plan 0220

## TL;DR

We close six library-consumer lifecycle and API ergonomics gaps across `svet-world`, `svet-render`, `svet-audio`, `svet-app` and `svet-runtime` with zero new knobs or crate-root symbols: `Frame` resets active GPU micro-rubble automatically across `GpuWorld` swaps without reallocating its `4.00 MiB` buffer and exposes `Frame::clear_rubble`; `RenderSettings::without_sky` and `RenderSettings::enclosed` disable sky-dependent surface passes while `Frame` skips sky-aerial flags and idle froxel entity-pipeline compiles whenever `sky` is `None`; `GpuWorldConfig::device_request` pairs mirror limits with `SHADER_F16` while `GpuWorld::sync_and_submit` and a debug-only unsubmitted-sync assert guard `LightStoreMut::bake_queue_step`; `svet_audio::Output::clock` exposes the running `Mixer`'s `BlockClock`; `VoxelCoord` and `ChunkCoord` convert bidirectionally with `[i32; 3]` alongside `impl Into<VoxelCoord>` on `GpuWorld::set_focus` and `Frame::invalidate` plus `Frame::invalidate_edit`; and `Frame::resize_output` and `svet_app::Pacing::cap` eliminate FSR 2 scale-loss and pacing boilerplate, first observable in `gpu_rubble`, `gpu_frame`, `gpu_queue`, `one_frame` and `minimal_window`.

## Context & decision

External library consumers composing `svet` crates directly (`ADR-0001`, `ADR-0145`) hit six lifecycle and API seams (`docs/nfr.md` §§2, 3, 7):
1. **Micro-rubble bleed across `GpuWorld` swaps (`ADR-0138`):** `History::note_world(world.id())` and `WaterWaveState` automatically reset when `Frame` switches to a new `GpuWorld`, whereas `RubbleState` ignores `world.id()` and has no public clear method, leaving stale chips from the previous world visible unless the consumer recreates `Frame` (and recompiles pipelines).
2. **Surface passes on enclosed sky-less profiles (`ADR-0055`, `ADR-0057`):** Every `RenderSettings::profile(p)` preset enables `aerial: true`, `grass` (`On` off `Portable`), `foliage_detail` (`Vines` / `RichVines` on `Floor`/`High`/`Rich`) and `build.far_draw: true` — including `examples/one_frame.rs`'s closed sky-less room — while `SkyState::prepare` still raises `SKY_AERIAL` in `SkyUniform` and `Frame::prepare_entities` compiles froxel variants when `aerial` is `true` even with `sky == None`.
3. **Windowed vs headless `SHADER_F16` request & bake sync-submit order (`ADR-0088`, `ADR-0105`):** `headless_device` requests `adapter.features() & wgpu::Features::SHADER_F16` beside `GpuWorldConfig::limits`, whereas `App::device_request` docs and `examples/minimal_window.rs` show `(wgpu::Features::empty(), limits)` (causing custom `wgpu` loops to miss `f16` shaders), and calling `LightStoreMut::bake_queue_step` before submitting `GpuWorld::sync`'s `CommandEncoder` silently dispatches bake jobs ahead of staged mirror copies.
4. **Consumed `Mixer` clock, coordinate friction & resize scale loss (`ADR-0006`):** `Output::open(mixer)` moves `Mixer` onto the `cpal` thread without exposing `BlockClock` for `Acoustics::new`; `VoxelCoord` lacks `From<VoxelCoord> for [i32; 3]` while `GpuWorld::set_focus` and `Frame::invalidate` disagree on `VoxelCoord` vs `[i32; 3]`; `Frame` lacks a scale-preserving `resize_output` helper (making `set_sizes(size, size)` silently drop `RenderScale::Two`); and `Pacing::Cap { hz }` lacks a concise `const fn cap(hz)` constructor.

We fix all six seams in place on existing root types after [`Plan 0220`](0220-small-residency-settle-device-lost-and-knob-cleanup.md) merges (`device.rs` and `settings.rs`), keeping `Knob growth: +0` and `+0` new `gpu_*` test binaries.
- Rejected: clearing `RubbleState` inside `Frame::reset_history()` (`Frame::set_sizes` and `ApplyClass::Settle` call `reset_history()`, which would make active floor rubble vanish on window resize or upscaler toggles).
- Rejected: adding an `enclosed: bool` row to `RenderSettings` or a CLI flag (spends `scripts/budgets.json` knob budget on a pure value helper over four existing fields).
- Rejected: making `svet_net::Host` methods generic over `impl Into<VoxelCoord>` (`Host` must remain `dyn Host` object-safe and free of generics for `Box<dyn Logic>` and WebAssembly component imports, `ADR-0010`).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: World-swap micro-rubble reset, `Frame::clear_rubble`, and enclosed `RenderSettings` helpers
- **Owner skill:** dev
- **What:** Reset active GPU micro-rubble chips automatically when `GpuWorld` changes without reallocating the `4 MiB` ring, expose `Frame::clear_rubble`, add zero-knob `RenderSettings::without_sky` and `RenderSettings::enclosed` helpers disabling sky-dependent surface passes, and guard `Frame` sky-aerial paths when `sky` is `None`.
- **Files touched:** `crates/svet-render/src/rubble.rs`, `crates/svet-render/src/frame/mod.rs`, `crates/svet-render/src/frame/sky.rs`, `crates/svet-render/src/settings/profiles.rs`, `crates/svet-render/src/settings/tests.rs`, `crates/svet-render/tests/gpu_rubble.rs`, `crates/svet-render/tests/gpu_frame.rs`.
- **Done when:** (a) In `crates/svet-render/tests/gpu_rubble.rs`, spawning `32` chips on `world_a` (`read_rubble_chips().len() == 32`, `rubble_bytes() >= 4 << 20`) and encoding a fresh `world_b` on the same `Frame` clears old chips (`0` leftover `world_a` chips and `rubble_step_dispatches() == 0` when idle, while retaining any new spawns queued for `world_b` before that encode) with `rubble_bytes()` unchanged (`0` buffer reallocations), and `frame.clear_rubble()` likewise clears live and pending chips in `O(1)` on the same `GpuWorld` while keeping `Frame::set_sizes` / `reset_history()` non-destructive to active rubble; (b) in `crates/svet-render/src/settings/tests.rs` and `crates/svet-render/tests/gpu_frame.rs`, for every `p` in `Profile::ALL`, `RenderSettings::enclosed(p)` equals `RenderSettings::profile(p).without_sky()` with `aerial == false`, `grass == Grass::Off`, `foliage_detail == FoliageDetail::Off` and `build.far_draw == false` (all other fields including `volumetrics` unchanged), and a `Frame` with `sky == None` and `aerial == true` leaves `SKY_AERIAL` clear in `SkyUniform`, allocates `0 B` of sky LUTs or idle froxel targets, and skips idle froxel compilation in `Frame::prepare_entities()`.

### Phase 2: Unified `GpuWorldConfig::device_request`, `sync_and_submit`, and bake sync-submit guard
- **Owner skill:** dev
- **What:** Add `GpuWorldConfig::device_request` (and pure `device_request_within`) pairing mirror limits with `SHADER_F16`, route `headless_device` and `svet-app` docs/examples through it, add `GpuWorld::sync_and_submit`, and debug-assert inside `LightStoreMut::bake_queue_step` (and `bake_until`) that no `GpuWorld::sync` encoder with staged writes remains unsubmitted.
- **Files touched:** `crates/svet-render/src/device.rs`, `crates/svet-render/src/gpu_world/mod.rs`, `crates/svet-render/src/frame/baked.rs`, `crates/svet-app/src/shell.rs`, `crates/svet-app/examples/minimal_window.rs`, `crates/svet-render/tests/cpu/one_frame.rs`, `crates/svet-render/tests/gpu_queue.rs`.
- **Done when:** (a) In `crates/svet-render/src/device.rs` and `crates/svet-render/tests/cpu/one_frame.rs`, `GpuWorldConfig::device_request_within` requests `wgpu::Features::SHADER_F16` when offered (`wgpu::Features::empty()` when absent) paired with `limits_within`, and `headless_device` + `examples/minimal_window.rs` call `device_request(&adapter)`; (b) in `crates/svet-render/tests/gpu_queue.rs`, `mirror.sync_and_submit(&world)` mirrors pending chunks onto the mirror's stored device/queue in one call, and under `#[cfg(debug_assertions)]` calling `frame.light_mut().bake_queue_step(&mut mirror, &world, &view)` while a non-empty `mirror.sync(&world, &mut enc)` encoder has not yet been passed to `queue.submit` panics (`#[should_panic(expected = "unsubmitted")]`) naming `queue.submit` / `sync_and_submit`, whereas submitting `enc` beforehand (without requiring an explicit caller `device.poll`) passes cleanly with `0` false positives across `gpu_queue` and `gpu_minimal_window`.

### Phase 3: Coordinate conversions, `Frame::invalidate_edit`, `Output::clock`, `Frame::resize_output`, `Pacing::cap`, and guide
- **Owner skill:** dev
- **What:** Implement `From<VoxelCoord>` and `From<ChunkCoord>` for `[i32; 3]`, accept `impl Into<VoxelCoord>` on `GpuWorld::set_focus` and `Frame::invalidate` plus `Frame::invalidate_edit`, expose `Output::clock`, `Frame::resize_output` and `Pacing::cap`, and refresh `one_frame`, `minimal_window` and `docs/consumer-guide.md`.
- **Files touched:** `crates/svet-world/src/coords.rs`, `crates/svet-render/src/lib.rs`, `crates/svet-render/src/gpu_world/mod.rs`, `crates/svet-render/src/frame/mod.rs`, `crates/svet-runtime/src/edit.rs`, `crates/svet-audio/src/output.rs`, `crates/svet-app/src/pacing.rs`, `crates/svet-app/src/shell.rs`, `crates/svet-app/examples/minimal_window.rs`, `crates/svet-render/examples/one_frame.rs`, `apps/flythrough/src/run/mod.rs`, `crates/svet-world/tests/cpu/queries.rs`, `crates/svet-render/tests/gpu_frame.rs`, `crates/svet-app/tests/cpu/shell.rs`, `docs/consumer-guide.md`.
- **Done when:** (a) `[i32; 3]::from(VoxelCoord([4, -5, 6])) == [4, -5, 6]` and `[i32; 3]::from(ChunkCoord([-1, 2, 0])) == [-1, 2, 0]`; `gpu.set_focus([32, 32, 16])` and `gpu.set_focus(VoxelCoord([32, 32, 16]))` both focus chunk `[0, 0, 0]`; `frame.invalidate([1, 2, 3], [4, 5, 6])`, `frame.invalidate(lo, hi)` (`VoxelCoord`), and `frame.invalidate_edit(&edit)` record identical invalidation boxes (with `edit.aabb == None` a no-op, used by `svet_runtime::edit::note_edit`) while `&mut dyn svet_net::Host` stays object-safe; (b) `Output::clock(&self) -> BlockClock` shares the `Mixer`'s `Arc<AtomicU64>` block counter for `Acoustics::new`, `const CAP: Pacing = Pacing::cap(60);` equals `Pacing::Cap { hz: 60 }`, and `frame.resize_output([1920, 1080])` under `Profile::Floor` (`UpscalerChoice::Fsr2`, `RenderScale::Two`) sets `output_size() == [1920, 1080]`, `internal_size() == [960, 540]` and `frame.settings().scale == RenderScale::Two` (with an identical-size repeat call preserving history and `history_restarts()`); (c) `examples/one_frame.rs` uses `RenderSettings::enclosed(Profile::Floor)` and `mirror.sync_and_submit(&world)?` while keeping `gpu_one_frame`'s lavapipe `IMAGE_HASH` bit-identical and `< 60` consumer lines, `examples/minimal_window.rs` handles `App::resized` via `frame.resize_output(gpu.size)`, and `node scripts/check-guide-examples.mjs` + `node scripts/ci-cheap.mjs` exit `0`.

## Data shapes

```rust
// illustrative: crates/svet-render/src/settings/profiles.rs & crates/svet-render/src/device.rs
impl RenderSettings {
    pub fn without_sky(mut self) -> Self {
        self.aerial = false;
        self.grass = Grass::Off;
        self.foliage_detail = FoliageDetail::Off;
        self.build.far_draw = false;
        self
    }
    pub fn enclosed(p: Profile) -> Self {
        Self::profile(p).without_sky()
    }
}

impl GpuWorldConfig {
    pub fn device_request(
        &self,
        adapter: &wgpu::Adapter,
    ) -> Result<(wgpu::Features, wgpu::Limits), LimitsError> {
        self.device_request_within(adapter.features(), &adapter.limits())
    }
}
```

```rust
// illustrative: crates/svet-render/src/frame/mod.rs, svet-audio/src/output.rs, svet-app/src/pacing.rs
impl Frame {
    pub fn clear_rubble(&mut self) { .. }
    pub fn invalidate(&mut self, min: impl Into<VoxelCoord>, max: impl Into<VoxelCoord>) { .. }
    pub fn invalidate_edit(&mut self, edit: &svet_world::EditResult) { .. }
    pub fn resize_output(&mut self, output: [u32; 2]) { .. }
}
impl Output {
    pub fn clock(&self) -> BlockClock { self.clock.clone() }
}
impl Pacing {
    pub const fn cap(hz: u32) -> Self { Self::Cap { hz } }
}
```

## Budgets

- **Knob budgets (`scripts/budgets.json`):** **`Knob growth: +0`** (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields) and `+0` crate-root symbols in `scripts/check-surface.mjs`. Verified by `node scripts/check-budgets.mjs` and `node scripts/check-surface.mjs`.
- **VRAM & host RAM (`docs/nfr.md` §3):** `+0 B` steady VRAM and host RAM. `RubbleState` world-ID resets and `Frame::clear_rubble` zero `cursor` and `populated` in `O(1)` while retaining the lazy `4.00 MiB` (`1.00 MiB` `Portable`) GPU buffer; the sync-submit tracking token is gated under `#[cfg(debug_assertions)]` (`0 B` in release).
- **Frame GPU/CPU & gate wall time (`docs/nfr.md` §§2, 7):** `+0.00 ms` release frame cost (`RenderSettings::enclosed` and `sky == None` guards skip sky-aerial / vegetation work and idle froxel pipeline compiles on sky-less scenes); `+0` new `gpu_*` test binaries (assertions fold into `gpu_rubble`, `gpu_frame`, `gpu_queue`, and existing CPU suites, each `< 10.0 s` on lavapipe).

## Risks & open questions

- **Synchronous `Queue::submit` vs `on_submitted_work_done` in `wgpu 30.0.1`:** `CommandEncoder::on_submitted_work_done` registers its callback on the queue during `Queue::submit`, but the closure executes only when the device is polled after GPU completion — while callers such as `flythrough` and `gpu_sun` legitimately invoke `bake_queue_step` right after `queue.submit([enc.finish()])` without an intervening `device.poll`. Under `#[cfg(debug_assertions)]`, record an `Arc<AtomicBool>` via `enc.on_submitted_work_done` only when `GpuWorld::sync` staged GPU writes (`st.writes > 0`); in `bake_queue_step` / `bake_until`, if an unsignaled token exists, run one `device.poll(wgpu::PollType::wait_indefinitely())` (skipping the assert if `poll` returns `Err` under [`Plan 0220`](0220-small-residency-settle-device-lost-and-knob-cleanup.md) device-fault tests) and `debug_assert!` that the token signaled — catching unsubmitted encoders deterministically with zero false positives and zero release overhead.
- **Rust integer-literal inference on `impl Into<VoxelCoord>`:** Keep `From` implementations into `VoxelCoord` limited to `[i32; 3]` (do not add `[i64; 3]` or `[u32; 3]`), so existing literal calls such as `frame.invalidate([40, 0, 0], [63, 63, 63])` infer `[i32; 3]` with zero type-annotation breakage.
- **`RenderSettings::SETTERS` / `NOT_SETTINGS` source-scan gate (`settings/tests.rs`):** `every_setter_is_a_setting_or_an_input` scans `crates/svet-render/src/` for `pub fn set_*`. Naming the new methods `clear_rubble`, `without_sky`, `enclosed`, `device_request`, `device_request_within`, `sync_and_submit`, `invalidate_edit` and `resize_output` avoids adding non-setting `set_*` rows.

## What this plan does NOT do

- Does not add generic parameters to `svet_net::Host` (preserving `dyn Host` object safety and WIT component parity, `ADR-0010`).
- Does not change `svet_render::Camera::position` (`glam::Vec3`) or `svet_audio::Listener::position` (`[f32; 3]`, keeping `glam` out of `svet-audio`'s dependency graph).
- Does not add new `RenderSettings` struct fields, CLI flags, or standalone `gpu_*` test binaries.

## What this removes

- Removes manual `(wgpu::Features::empty(), limits)` / `SHADER_F16` feature-mask duplication across `headless_device` and `examples/minimal_window.rs`, active outdoor surface passes (`aerial`, `grass`, `foliage_detail`, `build.far_draw`) on `examples/one_frame.rs`'s closed room, `.0` coordinate unpacking in `svet_runtime::edit::note_edit`, and manual `scale.internal(output)` resize math in `apps/flythrough/src/run/mod.rs`.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields; `scripts/budgets.json` untouched).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

Readings log: [`docs/plans/logs/0226.md`](logs/0226.md).

| phase | owner | state |
|---|---|---|
| 1: World-swap micro-rubble reset, `Frame::clear_rubble`, and enclosed `RenderSettings` helpers | dev | done (`FRAME_PUB_FNS` `76 -> 77` in `surface.rs`; `gpu_frame/lifecycle.rs` submodule) |
| 2: Unified `GpuWorldConfig::device_request`, `sync_and_submit`, and bake sync-submit guard | dev | done (`GPU_WORLD_PUB_FNS` `59 -> 60` in `surface.rs`; `SyncStats` / `sync_and_submit` in `gpu_world/stage.rs`) |
| 3: Coordinate conversions, `Frame::invalidate_edit`, `Output::clock`, `Frame::resize_output`, `Pacing::cap`, and guide | dev | done (`FRAME_PUB_FNS` `77 -> 79` in `surface.rs`; tests in `gpu_frame/lifecycle.rs`) |

### Notes

- **Phase 1 same-crate test files:** Bumped `FRAME_PUB_FNS` `76 -> 77` in `crates/svet-render/tests/cpu/surface.rs` for the approved `Frame::clear_rubble` method, and mounted `crates/svet-render/tests/gpu_frame/lifecycle.rs` inside `gpu_frame.rs` (`+0` `gpu_*` test binaries) so `crates/svet-render/tests/gpu_frame.rs` stays under `check-file-size.mjs`'s 2,000-line test file cap.
- **Phase 2 same-crate module & surface pin:** Placed `GpuWorld::sync_and_submit`, `assert_syncs_submitted` and `SyncStats` in `crates/svet-render/src/gpu_world/stage.rs` (already re-exported by `gpu_world/mod.rs`) so `gpu_world/mod.rs` stays under `check-file-size.mjs`'s 1,200-line source cap, and bumped `GPU_WORLD_PUB_FNS` `59 -> 60` in `crates/svet-render/tests/cpu/surface.rs` for `GpuWorld::sync_and_submit`.
- **Phase 3 same-crate surface pin:** Bumped `FRAME_PUB_FNS` `77 -> 79` in `crates/svet-render/tests/cpu/surface.rs` for `Frame::invalidate_edit` and `Frame::resize_output` (`Frame::invalidate` and `GpuWorld::set_focus` generalized in place, `+0`), and placed the `gpu_frame` test in `crates/svet-render/tests/gpu_frame/lifecycle.rs`.

### Close triggers

- **Public API changed:** `Frame::{clear_rubble, invalidate, invalidate_edit, resize_output}`, `RenderSettings::{without_sky, enclosed}`, `GpuWorldConfig::{device_request, device_request_within}`, `GpuWorld::{set_focus, sync_and_submit}`, `svet_audio::Output::clock`, `svet_app::Pacing::cap`, `From<VoxelCoord> for [i32; 3]`, `From<ChunkCoord> for [i32; 3]`
- **Budget readings:** `+0` knobs (`scripts/check-budgets.mjs`), `+0` root symbols (`scripts/check-surface.mjs`), `+0 B` steady VRAM (`gpu_rubble` world-swap buffer reuse), `< 10 s` lavapipe test checks (`gpu_one_frame` `7.74 s` matching `0x1d1d_b90d_bc5a_9a8c` in `51` consumer lines)
- **Tip check:** exit 0 at `40e4e04fe`
- **Outstanding `human` phases:** none

## Followups
