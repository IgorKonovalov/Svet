# Backlog: Tooling, tests and process

CI, cross-platform debugging, `svet-dst`, profiler and debug-view entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0073`, `0090`, `0146`, `0157`, `0158`, `0164`, `0165`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Residual CLI topic split and app-dependency edges (2026-12-02, updated 2026-12-19)

Plan 0152 decoupled `svet-editor` from `flythrough` and renamed/split `svet-render` frame internals. Left from `2026-12-02-codebase-health.md` §2: splitting `apps/flythrough/src/cli/{mod,flags}.rs` cleanly by topic, removing `svet-script-wasm`'s dev-dependency on app crate `flythrough-logic` (using a minimal guest fixture), and narrowing `svet-tester` so it does not link the entire `flythrough` rlib just for scene metadata.
**Pick up:** next idle chore or CLI refactor after [Plan 0158](../plans/0158-settings-split-and-expired-arm-removal.md) finishes deleting flags ([Plan 0168](../plans/done/0168-dead-rigs-walker-and-doc-gate-cleanup.md) closed 2026-12-19).

## `llvmpipe` on CI is built from the pinned Mesa 26.2.6 tarball (2026-11-08)

`.github/actions/lavapipe` builds Mesa `26.2.6` by `sha256` to avoid Ubuntu runner Mesa `26.0.x` SIGSEGVs without unpinnable PPAs.
**Pick up:** remove the tarball build once GitHub's pinned runner image ships Mesa `>= 26.2.6` natively.

## Run-to-run RTX pixel variance and wall-paced headless pre-roll (2026-11-26)

Hardware GPU runs depart by ~100 pixels across sessions, and boxed wall-time pre-rolls vary slightly under heavy CPU load unless `--pre-roll-stepped` (or `--take`, [Plan 0146](../plans/0146-a-video-showcase-offline-path-takes.md)) is passed.
**Pick up:** only if an RTX check or non-`--take` still loop becomes flaky.

## Windows draws 2–3x darker than Linux on the laptop display (2026-11-15)

`chore-surface-format` verified `Bgra8Unorm` and exact sRGB encode on both OSes, pointing at Windows HDR-on-SDR display brightness or AMD Vari-Bright on the iGPU panel.
**Pick up:** compare raw PNG pixel bytes from identical poses on Windows and Linux at the owner's next Windows boot.

## The menu with a gamepad, in a window (2026-11-16)

Headless unit tests cover `gilrs` pad routing (`Plan 0080`, `ADR-0019`); one live Linux window sanity check with a physical controller (`Start`, `South`, D-pad repeat, `East`, `Select`) remains unrun.
**Pick up:** next window session with a gamepad plugged in.

## The `F9` steps view drops the window to ~14 fps (2026-11-21)

Enabling the `COUNT_STEPS` (`F9`) debug view on RTX dropped frame rate to ~14 fps (`logs/0098.md`), triggering Wayland compositor unresponsiveness warnings.
**Pick up:** profile `Marcher`'s `COUNT_STEPS` atomic/counter overhead when working on M7 debug views.

## Forest dig at depth checked on RTX alone (2026-11-27)

Full-res streamed forest dig-at-depth (`Plan 0105`) was too heavy for debug lavapipe (`25.5 min`), leaving synthetic shaft/hole tests on CI lavapipe and full forest depth digs as manual RTX checks.
**Pick up:** check whether post-0147 `PipelineCache` + quarter-res (`160x90`) lets a compact forest depth-dig test run inside `soak` (`< 60 s`) after [Plan 0165](../plans/0165-fresh-hole-dig-landing-and-bake-parity.md).

## `svet-dst`'s storm shrink fails under heavy parallel load (Plan 0129 close, 2026-12-05)

`storm::a_feed_that_skips_the_eviction_is_caught_and_shrunk_to_a_file` passed 3/3 standalone but failed 2/3 times under load 16–19 (`pull` vs `shadow` mismatch on shrunk replay), implying a thread-timing read inside the storm scenario's step driver.
**Pick up:** before the next `svet-dst` or `svet-net` M9 plan.

## Per-job reserve-to-retire profiler spans (2026-11-19)

Record `job_id`, `reserve_frame` and `retire_frame` spans across streaming and bake workers in `svet_runtime::profiler` (plus a late-retired jobs/s HUD counter) to separate queue wait time from worker execution time.
**Pick up:** when diagnosing streaming or bake tail latency.

## World-space debug lines, boxes and voxel highlights (2026-11-19)

A post-composite depth-tested line-segment pass in `svet-render` fed an app-owned segment list each frame to visualize chunk AABBs, cylinder sweeps, `CoarseGrid` / `WalkableMap` cells, light reaches and bake jobs (`M7` debug views).
**Pick up:** first M7 spatial debug-view plan.

## Typed protocol command line in the bare `flythrough` window (2026-12-02, 2026-12-12)

`svet-editor` already provides the `svet-inspect` console (`Plan 0138`); bare `flythrough` kept its `Tab` overlay palette (`window 0138a`) without `winit` `KeyEvent::text` argument entry (`set time 21:00`).
**Pick up:** if the owner wants slash/protocol typing inside bare `flythrough` without opening `svet-editor`.
