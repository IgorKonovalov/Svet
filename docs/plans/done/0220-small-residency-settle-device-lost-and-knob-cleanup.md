# 0220: Small-residency settle, device-lost and knob cleanup

> **Status:** done 2026-12-31 (`r_full`-clamped pre-roll/settle + active-ring `BakeQueue` pool sync clearing soak #6 & #9 in `< 15 s`, `DeviceHealth`/`DeviceFault` + `ValidationEpisode` + thread-safe fallible GPU readback recovery across `svet-render` & `svet-app`, 4 retired `LightHooks` arms + `ENABLE_LIGHT_HOOKS` release constant-folding (`-100` WGSL lines), `-1` `RenderSettings` row (`mark_colors`, cap `72`), `-11` `flythrough` flags (cap `153`), `svet-script-wasm` `guests/bench` decoupling, and `docs/backlog.md <= 3,000` word gate)
> **Created:** 2026-12-30
> **Milestone:** M4 / M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0055, ADR-0059, ADR-0080, ADR-0109, ADR-0143
> **Runs:** after Plans 0174 and 0110

## TL;DR

We fix small-residency `--settled-start` hangs and active-ring `BakeQueue` pool drift (clearing soak #6 `gpu_still` and soak #9 `gpu_path::ruins`, and retiring `Small residencies`), wire `wgpu` `on_uncaptured_error` and `set_device_lost_callback` alongside fallible readback/staging-belt recovery across `svet-render` and `svet-app` (retiring `GPU device-lost`), and prune knob and crate-boundary drag per owner rulings §5.3 #1 and #4 — deleting 4 expired `LightHooks` A/B fields and `test-support`-gating the remaining 12, moving `mark_colors` out of `RenderSettings` (`-1` row), pruning dead `Args` fields plus `8..12` single-test `flythrough` flags (lowering `scripts/budgets.json` caps), decoupling `svet-script-wasm` from `flythrough-logic`, and mechanizing `docs/backlog.md <= 3,000` words in `scripts/check-nfr-words.mjs`.

## Context & decision

Three resilience and lean-drag gaps surfaced in [`2026-12-30-v0104-deep-audit.md`](../../reviews/2026-12-30-v0104-deep-audit.md) (§2.2, §2.4, §3.1, §4.2, §5):
1. **Small-residency stall & active-ring `BakeQueue` assert ([ADR-0059](../../adrs/0059-loading-runs-as-time-sliced-steps-on-the-apps-frame-loop-behind-an-engine-loading-frame.md), [ADR-0080](../../adrs/0080-the-live-queue-bakes-what-the-image-reads-a-record-by-rule-a-tier-by-size-on-screen-and-a-drain-slice.md), [ADR-0143](../../adrs/0143-bounded-streaming-sync-evicting-image-pool-and-active-ring-bake-store.md)):** Under `--residency 2,2 --settled-start` (soak #6 `gpu_still`), `pre_roll.rs:124` waits for `125` `(-2..=2)^3` chunks instead of clamping to the `33`-chunk `r_full = 2` sphere (`120 s` cap), center `[0,0,0]` (`Band::Near`, `ReachMode::Full`) permanently reach-blocks (`reach_extent(2) = 3.46 > 2`) keeping `st.drain_waiting >= 1` so `border_blocked_quiet` stalls `30 s`, and `settle.rs:311` prints `25` settled Mid/Far `st.coarse` chunks as `"to refine"`. Separately, [Plan 0204](0204-bounded-streaming-sync-eviction-and-bake-slots.md) active-ring `store.blocks` eviction drops distant blocks still in `gpu.full_chunks()` without notifying `BakeQueue`, tripping `bake/queue/mod.rs:893` `debug_assert_eq!(self.pool, whole)` on `--path ruins` (soak #9).
2. **`wgpu` device-lost & live readback panics:** Neither `svet-render` nor `svet-app` registers `device.on_uncaptured_error` or `set_device_lost_callback`, `CurrentSurfaceTexture::Validation` spins silently, and live frame/bake paths (`exposure.rs`, `readback_ring.rs`, `bake/issue.rs`, `gpu_world/stage.rs`, `hud.rs`, `readback.rs`) `.unwrap()`/`.expect()` buffer maps and `device.poll`.
3. **Zero knob headroom & unbudgeted hooks ([ADR-0055](../../adrs/0055-render-settings-are-one-struct-with-an-apply-class-per-field-and-profiles-are-named-values.md)):** `scripts/budgets.json` has `0` free slots after `0174` (`163/164` flags, `72/73` settings), while unbudgeted `pub struct LightHooks` branches 16 booleans in production WGSL (4 expired A/B arms), `RenderSettings::mark_colors` is unread by `svet-render`, `svet-script-wasm` dev-depends upward on `flythrough-logic`, and `docs/backlog.md`'s `3,000`-word cap is unenforced.

We fix small-residency clamping + `BakeQueue` eviction notifications at the seam, register atomic device-health callbacks + fallible readback paths, and land the owner-approved §5.3 #1 and #4 surface cuts while lowering `scripts/budgets.json` ceilings so pruned drag cannot silently regrow. Rejected: keeping `LightHooks` public in release builds under a new budget row (leaves 16 dead uniform branches in every production `light`/`temporal`/`bake` invocation); panic-catching `wgpu` default handlers with `catch_unwind` (undefined across driver callback boundaries and misses async device loss).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Small-residency pre-roll/settle convergence and active-ring `BakeQueue` pool sync
- **Owner skill:** dev
- **What:** Clamp `pre_roll` near-wait chunks and `Bands::Near` `ReachMode` to `r_full`, let `border_blocked_quiet` settle when `st.jobs == 0` and remaining `pool` entries are border-reach-blocked, report pending refinements instead of `st.coarse`, and notify `BakeQueue` when active-ring `store.blocks` eviction drops distant resident chunks.
- **Files touched:** `apps/flythrough/src/run/loading/pre_roll.rs`, `apps/flythrough/src/run/settle.rs`, `crates/svet-render/src/bake/queue/mod.rs`, `crates/svet-render/src/bake/queue/reach.rs`, `crates/svet-render/src/bake/queue/tiers.rs`, `crates/svet-render/src/bake/store.rs`, `crates/svet-render/src/frame/bake_thread.rs`, `apps/flythrough/tests/gpu_still.rs`, `apps/flythrough/tests/gpu_path.rs`.
- **Done when:** On lavapipe (via `scripts/lane.sh soak-one` and unit/GPU assertions): (a) soak #6 (`flythrough::gpu_still::settled_start_waits_for_full_residency_and_an_idle_queue`, `--residency 2,2 --settled-start`) and a `--residency 3,4 --settled-start` check both converge in `< 15 s` without hitting the `120 s` pre-roll cap or `30 s` settle stall and print `0 to refine` once target tiers settle; (b) soak #9 (`flythrough::gpu_path::the_ruins_path_run_writes_its_report`) finishes `--path ruins` with debug assertions enabled (`0` `self.pool != whole` failures) and writes a valid `run.json`.

### Phase 2: `wgpu` device-lost / uncaptured-error callbacks and fallible GPU readback recovery
- **Owner skill:** dev
- **What:** Wire `device.on_uncaptured_error` and `set_device_lost_callback` in `svet-render` and `svet-app` behind a typed latched device-health state, log `CurrentSurfaceTexture::Validation` without silent spin, and replace panicking live buffer-map and `device.poll` `.unwrap()`/`.expect()` calls across exposure, readback, HUD, staging belt and bake issue with fallible recovery.
- **Files touched:** `crates/svet-render/src/device.rs`, `crates/svet-render/src/lib.rs`, `crates/svet-render/src/exposure.rs`, `crates/svet-render/src/frame/readback_ring.rs`, `crates/svet-render/src/bake/issue.rs`, `crates/svet-render/src/gpu_world/stage.rs`, `crates/svet-render/src/hud.rs`, `crates/svet-render/src/readback.rs`, `crates/svet-app/src/shell.rs`, `crates/svet-render/tests/gpu_frame.rs`, `scripts/check-surface.mjs`.
- **Done when:** Live frame, exposure, `ReadbackRing`, HUD, `gpu_world/stage.rs` and `bake/issue.rs` paths carry `0` `.unwrap()` or `.expect()` calls on `map_async`, `get_mapped_range`, channel `recv` or `device.poll`; `gpu_frame` verifies that a simulated `device.destroy()` or uncaptured validation error latches `DeviceHealth` / `DeviceLostReason` without panicking and causes subsequent readbacks to degrade cleanly to `None`/`Err`; and `CurrentSurfaceTexture::Validation` logs once per episode before exiting or recovering cleanly.

### Phase 3: `LightHooks` and `mark_colors` cuts, CLI flag pruning, Wasm guest decoupling, and `backlog.md` word gate
- **Owner skill:** dev
- **What:** Delete 4 expired `LightHooks` arms and gate the remaining 12 behind `test-support`, move `mark_colors` out of `RenderSettings`, prune dead `Args` fields and `8..12` single-test `flythrough` flags (lowering `scripts/budgets.json` caps and keeping `cli/mod.rs` `< 900` lines), decouple `svet-script-wasm` from `flythrough-logic`, and gate `docs/backlog.md <= 3,000` words.
- **Files touched:** `crates/svet-render/src/frame/settings/hooks.rs`, `crates/svet-render/src/settings.rs`, `crates/svet-render/src/frame/mod.rs`, `crates/svet-render/src/shaders/`, `apps/flythrough/src/cli/`, `apps/flythrough/src/entities/pool.rs`, `apps/editor/src/`, `crates/svet-script-wasm/Cargo.toml`, `crates/svet-script-wasm/benches/boundary.rs`, `crates/svet-script-wasm/guests/`, `scripts/budgets.json`, `scripts/check-nfr-words.mjs`, `scripts/check-surface.mjs`, `docs/plans/logs/0220.md`.
- **Done when:** (a) `node scripts/check-budgets.mjs` exits `0` with `scripts/budgets.json` `render settings rows` `base`/`cap` lowered by `1` (`mark_colors` removed from `RenderSettings`) and `flythrough flags` `base`/`cap` lowered by `>= 8`, and `apps/flythrough/src/cli/mod.rs` is `< 900` lines; (b) `svet-render` compiled without `test-support` exports no `LightHooks` and carries `0` `LIGHTING_HOOK_*` uniform branches in WGSL while `test-support` white-box tests pass; (c) `crates/svet-script-wasm/Cargo.toml` has `0` `apps/*` dependencies and its `boundary` bench builds against its standalone guest fixture; (d) `node scripts/check-nfr-words.mjs --self-test` passes enforcing both `docs/nfr.md <= 5,500` and `docs/backlog.md <= 3,000`.

## Data shapes

```rust
// illustrative: crates/svet-render/src/device.rs
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceFault {
    Lost { reason: String },
    UncapturedError { message: String },
}

/// Shared lock-free latch wired to `on_uncaptured_error` and `set_device_lost_callback`.
pub struct DeviceHealth { .. }
impl DeviceHealth {
    pub fn register(device: &wgpu::Device) -> Arc<Self> { .. }
    pub fn fault(&self) -> Option<DeviceFault> { .. }
}
```

## Budgets

- **Startup & small-residency settle (`docs/nfr.md` §7):** `--residency 2,2 --settled-start` wall time on lavapipe drops from `150 s` timeout failure (`120 s` pre-roll cap + `30 s` settle stall) to `< 15 s` settled convergence.
- **Knob budgets (`scripts/budgets.json`):** `-1` `RenderSettings` row (`mark_colors` moved to app layer) and `-8..12` `flythrough` CLI flags, locked in by lowering `base` and `cap` in `scripts/budgets.json`; `-16` uniform branches removed from default release WGSL shaders (`LightHooks` pruned + `test-support`-gated).
- **Doc caps (`scripts/check-nfr-words.mjs`):** `docs/backlog.md` mechanically gated at `<= 3,000` words alongside `docs/nfr.md <= 5,500` words.

## Risks & open questions

- **Eliminating WGSL `LIGHTING_HOOK_*` branches without duplicating shader files:** `pipelines.rs` / `pass_specs.rs` can inject a tiny `const ENABLE_LIGHT_HOOKS: bool = false;` header (`true` under `#[cfg(feature = "test-support")]`) so Naga constant-folds all 12 remaining `LightHooks` checks out of default release pipelines from one WGSL source while keeping white-box `test-support` tests intact; delete the 4 expired arms (`column_prior`, `pool`, `seed_stale_f`, `sky_end_is_sky`) unconditionally from both Rust and WGSL.
- **Test- helper blocking readbacks (`readback::read_rgba8`, `read_buffer`):** Public test/tool helpers in `readback.rs` keep their panic-free signature by returning zeros or propagating through a new `try_read_*` core when `DeviceHealth::fault()` is latched, while fixing the unguarded `4`-byte slice `.unwrap()` at `readback.rs:123`.
- **Single-test CLI flags referenced by `apps/flythrough/tests/`:** Update any integration test invoking consolidated/env-or-`svet-inspect`-routed test hooks in the same Phase 3 commit so zero gate or soak tests regress.

## What this plan does NOT do

- Does not automatically recreate a lost `wgpu::Device` and hot-reupload a multi-gigabyte `GpuWorld` in-place mid-frame (consumers and `svet-app` receive a clean typed `DeviceFault` so they can save world state and exit or reinitialize cleanly without aborting).
- Does not touch `RenderSettings::foliage_detail` or `--foliage-detail` owned by [`Plan 0174`](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md).

## What this removes

- Removes `LightHooks::{column_prior, pool, seed_stale_f, sky_end_is_sky}` completely and removes `LightHooks` / `set_light_hooks` + 16 WGSL hook branches from non-`test-support` builds; removes `RenderSettings::mark_colors`, dead `LoadingArgs::pipeline_threads` and `Args::light_hooks`, `8..12` single-test `flythrough` CLI flags, `svet-script-wasm`'s `flythrough-logic` dev-dependency, and panicking `.unwrap()`/`.expect()`s across live GPU readback paths.

**Knob growth:** negative (`-8..12` `flythrough` flags, `-1` `RenderSettings` row, `+0` `Lighting` fields, `+0` `AutoExposure` fields; `scripts/budgets.json` caps lowered in Phase 3).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

Readings log: [`docs/plans/logs/0220.md`](logs/0220.md).

| phase | owner | state |
|---|---|---|
| 1: Small-residency pre-roll/settle convergence and active-ring `BakeQueue` pool sync | dev | done (same-crate `bake/queue/{books,open,reads,sealed,split_tests,step}.rs` touched; `bake_thread.rs` and `gpu_path.rs` needed no edits) |
| 2: `wgpu` device-lost / uncaptured-error callbacks and fallible GPU readback recovery | dev | done (same-crate `shell_health.rs`, `shell_tests.rs`, `tests/gpu_frame/device_health.rs` extracted for file-size caps) |
| 3: `LightHooks` and `mark_colors` cuts, CLI flag pruning, Wasm guest decoupling, and `backlog.md` word gate | dev | done (same-crate callers/tests updated; `apps/editor/src/` and `scripts/check-surface.mjs` needed no Phase 3 edits) |

### Notes

- **Phase 1 same-crate scope notes:** `Sealed::prune_capped` (`crates/svet-render/src/bake/queue/{sealed,step}.rs`) and `QueueRead::{to_refine, pool_border_blocked}` (`crates/svet-render/src/bake/queue/{books,open,reads,split_tests}.rs`) were updated inside `svet-render` alongside `bake/queue/{mod,reach,tiers}.rs` and `bake/store.rs`; `frame/bake_thread.rs` and `apps/flythrough/tests/gpu_path.rs` needed no edits (`Books` implements `QueueRead` for the threaded queue, and existing `gpu_path::the_ruins_path_run_writes_its_report` already exercises `--path ruins` + `run.json` under debug assertions).
- **Phase 2 same-crate scope notes:** Extracted `ShellDeviceHealth` and `ValidationEpisode` into `crates/svet-app/src/shell_health.rs` (tested in `crates/svet-app/src/shell_tests.rs`) and `crates/svet-render/tests/gpu_frame/device_health.rs` to stay within `check-file-size.mjs`'s `1,200`-line source and `2,000`-line test caps.
- **Phase 3 same-crate scope notes:** Updated same-crate `svet-render`, `flythrough`, and `svet-script-wasm` callers and tests for `LightHooks` gating, `mark_colors` removal, 11 pruned `flythrough` flags (`--quit-at-loading-frame` replaced by `SVET_QUIT_AT_LOADING_FRAME` in `gpu_shutdown.rs`), and relocated `flythrough-logic` parity tests from `crates/svet-script-wasm/tests/cpu/equality.rs` to `apps/flythrough/tests/component.rs`; tightened Phase 1's `clamped_near` check in `crates/svet-render/src/bake/queue/reach.rs` to `reach_crosses(ChunkCoord(eye), eye, lr, r)`; `apps/editor/src/` and `scripts/check-surface.mjs` needed no edits (`LightHooks` was in `svet_render::settings`, not crate root, and `svet-editor` did not read `RenderSettings::mark_colors`).
- **Close-review fix pass:** Synchronized `readback::try_map_and_copy` (`sync_channel(1)`) and `ReadbackRing::read` against `wgpu-core`'s per-thread `UserClosures` callback drain across threads sharing a `wgpu::Device` (with a 4-thread regression test in `tests/gpu_frame/device_health.rs`), deleted unread `mark_colors` from `GfxPlan` / `GfxPlanSnapshot` / `ExtraSettings`, filtered intermediate `r_full = 6..=8` reach-crossing outer chunks in `pre_roll_near_chunks` under `ReachMode::Full`, and dropped stale `--quit-at-loading-frame` from `docs/flythrough.md`.

### Close triggers

- **Public API changed:** `svet_render::{DeviceFault, DeviceHealth}` and `svet_render::debug::{try_read_buffer, try_read_rgba8}` added; `RenderSettings::mark_colors` moved to app layer; `LightHooks` and `LightStoreMut::set_light_hooks` gated behind `feature = "test-support"` (with 4 expired fields removed)
- **Budget readings:** `scripts/budgets.json` lowered (`render settings rows` `60/72`, `-1` row; `flythrough flags` `142/153`, `-11` flags); `--residency 2,2 --settled-start` (`14.855 s` release wall, `152 ms` settle) and `--residency 3,4 --near 2 --settled-start` (`14,980 ms` frame-0 wall, `146 ms` settle) lavapipe readings in `docs/plans/logs/0220.md`
- **Tip check:** exit 0 at `b724b3bae`
- **Outstanding `human` phases:** none

## Followups
