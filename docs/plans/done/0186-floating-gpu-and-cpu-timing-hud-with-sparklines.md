# 0186: Floating GPU and CPU timing HUD with sparklines

> **Status:** done 2026-12-25 (floating GPU/CPU sparkline Timing HUD, F11 persistence, draggable cards and tabular readouts shipped; +0.0 ms hidden, +0.136 ms UI self / +0.006 ms gpu:egui expanded, +0 knobs)
> **Created:** 2026-12-22
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0126, ADR-0124, ADR-0115, ADR-0099
> **Runs:** Tools lane, after Plan 0171 and Plan 0189 (`apps/editor/src/app.rs` split & `flight-trace` gating)

## TL;DR

Add an opt-in, always-live floating **Timing HUD** over `svet-editor`'s 3D viewport (off by default, toggled from `View -> Timing HUD` or the top-right FPS pill, visible in `F11` fullscreen when enabled while keeping `F11` pure when hidden, zero cost when hidden): two translucent draggable corner cards (`GPU time` bottom-left, `CPU time` bottom-right) displaying `Stage | ms | History` with collapsible `>` stage groups and per-stage color-coded filled sparklines over the last `120` drawn frames, fed by zero-allocation `CpuStages` and `FRAME_PASSES` + `"egui"` samples in **every build** (no `--features profiler` required), while respecting `svet-editor`'s `1 Hz` idle throttle when settled and closing the fixed-width right-aligned timing readout backlog item across `svet-editor` and `flythrough`'s `fps_meter.rs` (`+0` knobs).

## Context & decision

[Plan 0171](0171-in-editor-performance-profiler-tab-and-tracy-support.md) ([ADR-0126](../../adrs/0126-svet-editor-hosts-an-in-process-frame-profiler-tab-beside-profiler-tracy.md)) shipped `svet-editor`'s bottom-dock `Profiler` tab for deep recorded-session inspection and spike scrubbing, yet watching where GPU and CPU frame time moves live while flying or tweaking settings requires opening the dock and clicking `Record`. Meanwhile, `step_world` in `apps/flythrough/src/run/frame.rs` already computes per-frame streaming CPU stage timings (`[update_ms, poll_ms, apply_ms, sync_ms]`) in every build (`slow_frames.rs` itself moved behind non-default feature `flight-trace` in [Plan 0189](0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md)), and `FRAME_PASSES` + `egui_timer` already time every GPU pass; in addition, `fps_meter.rs` and `svet-editor`'s timing readouts still jitter horizontally across digit boundaries (`9 -> 10`, `99 -> 100`).

We extend `svet_runtime::profiler` with a fixed-size `CpuStages` struct and single-frame `TimingSample` pulled via `InspectApp::latest_timing` only while the Timing HUD is visible (never allocating or cloning the 240-frame puffin ring), paint collapsible `GPU time` and `CPU time` corner cards with `120`-frame filled area sparklines inside `svet-editor`'s viewport overlay, and pad/right-align numeric timing columns in both `svet-editor` and `flythrough`'s `fps_meter.rs`. Rejected alternatives: (a) sourcing CPU stages from puffin scopes only (would require `--features profiler` and pay ring-fold overhead every frame); (b) bypassing `1 Hz` idle throttle while the HUD is open (would burn GPU/CPU at 60 fps on a settled static scene); (c) duplicating a bitmap sparkline HUD in bare `flythrough` (unnecessary beside `F2` `perf` and `svet-editor`'s `egui` viewport).

## Implementation phases

### Phase 1: Walking skeleton — `CpuStages`, `InspectApp::latest_timing` and fixed-width readouts
- **Owner skill:** dev
- **What:** Add `CpuStages` and `TimingSample` to `svet_runtime::profiler`, populate an unconditional zero-alloc `CpuStages` field on `Run`/`HudRun` every frame across `stream_step` and `frame.rs` (independent of `#[cfg(feature = "flight-trace")]` `slow_frames`) into `ClockSample`, add `InspectApp::latest_timing` (single newest frame + `"egui"` ms, never polled while HUD is hidden), and apply fixed-width right-aligned tabular formatting to `fps_meter.rs`, `svet-editor`'s timing pill and `Profiler` table columns.
- **Files touched:** `crates/svet-runtime/src/profiler/mod.rs`, `apps/flythrough/src/profiler/snapshot.rs`, `apps/flythrough/src/run/{frame,hud_state,keys}.rs`, `apps/flythrough/src/app.rs`, `apps/flythrough/src/hud/fps_meter.rs`, `apps/editor/src/{inspect_app,chrome}.rs`, `apps/editor/src/ui/profiler/table.rs`, `apps/editor/tests/cpu/timing_hud.rs`, `apps/editor/tests/cpu.rs`
- **Done when:** CPU unit tests (`< 2 s`) verify `CpuStages` populates every stage (`waiting_ms = (wall_ms - main_ms).max(0.0)`) with `0` heap allocations per `ClockRing::push`, `InspectApp::latest_timing` returns exact `CpuStages` and `FRAME_PASSES` + `"egui"` ms in default builds without `--features profiler` or `flight-trace` and receives `0` calls while the HUD is hidden, and `Meter::write` plus `glance_words` emit fixed-width right-aligned strings across `0..999` fps and `0.1..999.9` ms.

### Phase 2: Floating collapsible `GPU time` and `CPU time` sparkline HUD in `svet-editor`
- **Owner skill:** dev
- **What:** Build `apps/editor/src/ui/timing_hud.rs` with a bounded `120`-frame ring fed only while enabled (off by default, respecting `1 Hz` idle throttle when settled), rendering translucent bottom-left `GPU time` and bottom-right `CPU time` cards (`Stage | ms | History`) with collapsible `>` stage groups, color-coded filled area sparklines, `View -> Timing HUD` and top-right FPS pill toggles, and `pill_rects` hit protection.
- **Files touched:** `apps/editor/src/ui/{mod,timing_hud}.rs`, `apps/editor/src/{chrome,app,app_viewport}.rs` (kept `< 1,200` lines), `apps/editor/tests/cpu/timing_hud.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/profiling.md`, `docs/flythrough.md`
- **Done when:** In `apps/editor/tests/cpu/timing_hud.rs` (`< 2 s`), enabling `Timing HUD` accumulates up to `120` synthetic `TimingSample`s, renders both corner cards with exact group sums matching `FRAME_PASSES` + `"egui"` (`Sky & Atmosphere`, `March & Far`, `Lighting & GI`, `FSR 2`, `Post & UI`, `Bake GPU`) and `CpuStages` (`Stream & Sync`, `Bake Queue`, `Prepare`, `Encode`, `Submit & Readback`, `Waiting`), expanding `>` reveals child rows, clicking either card never triggers viewport focus grab, `is_idle_throttled()` stays `true` when settled with the HUD visible, and disabling drops `latest_timing` calls to `0`; `apps/editor/tests/gpu_editor.rs` (`< 8 s` on lavapipe) renders a frame with `Timing HUD` on with zero validation errors and finite pixels.

### Phase 3: Owner Linux window on the floating Timing HUD and tabular readouts
- **Owner skill:** human
- **What:** Run `svet-editor --source ruins` on Linux, toggle `View -> Timing HUD` and the top-right FPS pill, expand and collapse `GPU time` and `CPU time` stage groups at rest and in flight, and judge corner legibility, sparkline scaling, overlap safety with the placement bar and gizmo, and zero horizontal digit jitter.
- **Files touched:** `docs/plans/logs/0186.md`
- **Done when:** The owner approves card placement, stage grouping, sparkline readability/color coding, and fixed-width tabular stability in `docs/plans/logs/0186.md`.

### Phase 4: Tuning, RTX ABBA overhead reading and NFR §2 update
- **Owner skill:** dev
- **What:** Apply Phase 3 visual polish, measure 2-pair interleaved RTX 3080 Laptop ABBA (`ruins` Floor `1920x1080`, `Timing HUD` off vs visible-and-expanded via `Editor::set_timing_hud_visible` in a dedicated test harness, zero leftover `SVET_*` env vars), file NFR §2 readings in `docs/nfr.md` and `docs/nfr/02-frame-budget.md`, and verify workspace gate and `ci-cheap.mjs`.
- **Files touched:** `apps/editor/src/ui/timing_hud.rs`, `apps/editor/tests/cpu/timing_hud.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0186.md`
- **Done when:** Workspace gate and `ci-cheap.mjs` exit `0`, RTX 3080 ABBA verifies `+0.0 ms` / `0` polls when hidden and `< +0.20 ms` main-thread CPU p50 (`< +0.10 ms` `gpu:egui`) when both cards are visible and expanded, and all readings are filed with machine and commit.

## Data shapes

```rust
// illustrative: crates/svet-runtime/src/profiler/mod.rs
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuStages {
    pub update_ms: f32,
    pub poll_ms: f32,
    pub events_ms: f32,
    pub sync_ms: f32,
    pub bake_queue_ms: f32,
    pub prepare_ms: f32,
    pub encode_ms: f32,
    pub submit_ms: f32,
    pub after_ms: f32,
    pub waiting_ms: f32, // (wall_ms - main_ms).max(0.0): acquire + present + pacing sleep
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimingSample {
    pub index: u64,
    pub wall_ms: f32,
    pub main_ms: f32,
    pub bake_ms: Option<f32>,
    pub cpu: CpuStages,
    pub gpu_passes: Vec<GpuPassSample>, // FRAME_PASSES + optional "egui"
    pub bake_gpu_ms: Option<f32>,
}
```

GPU card collapsible stage groups (summed from `gpu_passes` by resilient prefix/name rules so upcoming M10 passes sum into `Frame` without manual updates, matching `FRAME_PASSES` + `"egui"`):
- `Frame` (sum of timed passes, grey)
- `Sky & Atmosphere` (`sky *`, `cloud *`, `froxel *`, `fall map`, `precip`, `lightning`)
- `March & Far` (`far raster`, `hit`, `water wave`, `subvoxel *`, `liquid`)
- `Lighting & GI` (`light`, `temporal`, `atrous`, `probes`, `gather`, `composite`)
- `FSR 2` (`fsr2 *`)
- `Post & UI` (`bloom *`, `exposure`, `egui`, plus any unmatched pass under `Other`)
- `Bake GPU` (`bake_gpu_ms`, shown when non-zero)

CPU card collapsible stage groups (from `CpuStages` + `bake_ms`):
- `Frame` (`main_ms`, active render-thread CPU)
- `Stream & Sync` (`update_ms`, `poll_ms`, `events_ms`, `sync_ms`)
- `Bake Queue` (`bake_queue_ms`, plus background `bake_ms` sub-row when active)
- `Prepare` (`prepare_ms`)
- `Encode` (`encode_ms`)
- `Submit & Readback` (`submit_ms`, `after_ms`)
- `Waiting` (`waiting_ms`, dimmed grey)

## Budgets

- **`docs/nfr.md` §2 Frame profiler & `svet-editor` overhead:** `+0.0 ms` and `0` `InspectApp::latest_timing` calls when `Timing HUD` is hidden (default); `< +0.20 ms` main-thread CPU p50 and `< +0.10 ms` `gpu:egui` when visible with both cards expanded at `1920x1080` on RTX 3080 Laptop, measured by 2-pair interleaved ABBA (`ruins` Floor).
- **Memory:** Fixed `120`-frame `VecDeque<TimingSample>` inside `TimingHudUi` (`< 64 KiB` RAM; `+0 B` VRAM).

## Risks & open questions

- **Viewport clutter when placement bar is active:** When placing a structure/entity/light (`placement_bar_rect`), lift or inset the bottom-left / bottom-right cards above the centered contextual placement bar if viewport width is narrow so controls never overlap.
- **Hardware without `TIMESTAMP_QUERY`:** When `gpu_passes` is empty (software adapter or unsupported device), the `GPU time` card shows `GPU timestamps unavailable` cleanly instead of empty zero sparklines while `CPU time` still renders all live stages.
- **Unassigned future `FRAME_PASSES` entries:** Any future pass name added to `FRAME_PASSES` that does not match an explicit group lands automatically in an `Other` GPU group so the card's `Frame` total always equals the sum of its visible groups.

## What this plan does NOT do

- Does not add a bitmap sparkline overlay to bare `flythrough` (bare `flythrough` keeps its zero-dependency bitmap `F2` `perf` page and `fps_meter.rs`).
- Does not replace `svet-editor`'s bottom-dock `Profiler` tab ([Plan 0171](0171-in-editor-performance-profiler-tab-and-tracy-support.md)) or external Tracy (`--features profiler-tracy`); the Timing HUD is a lightweight live glance, and clicking `Profiler` still opens full recording/scrubbing/export.

## What this removes

- Removes horizontal digit-width jitter in `apps/flythrough/src/hud/fps_meter.rs` and `svet-editor`'s timing pill / `Profiler` table columns (closing the `Fixed-width right-aligned HUD and editor timing readouts` backlog item).

**Knob growth:** `+0` flythrough CLI flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `CpuStages`, `InspectApp::latest_timing` and fixed-width readouts | dev | done (deviation: touched `apps/flythrough/src/run/frame_prepare.rs` for bounded `sync_ms` and `bake_queue_ms`) |
| 2: Floating collapsible `GPU time` and `CPU time` sparkline HUD in `svet-editor` | dev | done (deviation: `GpuPassGroup` classifier in `svet_runtime::profiler`; `app_viewport.rs` needed no edit) |
| 3: Owner Linux window on the floating Timing HUD and tabular readouts | human | done (approved Run 1 live session 1 with F11 persistence + draggable cards polish) |
| 4: Tuning, RTX ABBA overhead reading and NFR §2 update | dev | done (deviation: split sparkline mesh helpers into `apps/editor/src/ui/timing_hud_mesh.rs` for file-size cap) |

### Notes

- **Phase 1 deviation (same crate `flythrough`):** also touched `apps/flythrough/src/run/frame_prepare.rs` so bounded-level `sync_ms` and `bake_queue_ms` populate `RunTimes::cpu_stages` unconditionally in every build.
- **Phase 2 deviation (named crate `svet-runtime`):** placed `GpuPassGroup` + `GpuPassGroup::of_pass` under `svet_runtime::profiler` (`+0` root exports; `check-surface.mjs` 0 findings) so `apps/editor/src/ui/timing_hud.rs` contains zero pass-name literals matching `flythrough` inspect entry labels (`source::the_editors_source_names_no_entry`). `apps/editor/src/app_viewport.rs` needed no edit because `Chrome::pill_rects` already enforces viewport hit protection via `pointer_in_viewport_ui`.
- **Phase 4 deviation (same crate `svet-editor`):** kept `timing_hud.rs` under 1,200 lines (`1,110` lines) by splitting pure mesh/geometry helpers into `apps/editor/src/ui/timing_hud_mesh.rs` (`195` lines); added `F11` persistence when enabled and draggable cards with resize clamping and double-click corner reset per Phase 3 owner feedback.

### Close triggers

- **Public API changed:** `svet_runtime::profiler::{CpuStages, GpuPassGroup, TimingSample}`, `svet_editor::app::InspectApp::latest_timing`
- **Budget readings:** `docs/nfr.md` §2 + `docs/nfr/02-frame-budget.md` RTX 3080 Laptop 2-pair ABBA (`ruins --shot lake` `Floor` `1920x1080`, `exclusive` lock, load `5.91–10.57`, loaded: indicative): hidden `+0.000 ms` / `0` polls; both cards expanded `poll` `0.005 ms` p50, `ui` self `0.136 ms` p50 (`+0.085 ms` tessellate, `0.000 ms` path tessellation), `gpu:egui` `+0.006 ms` (`< +0.10 ms` met)
- **Tip check:** `svet-editor::cpu` `57/57`, lavapipe `gpu_editor` `5/5`, `ci-cheap.mjs` `22/22` exit 0
- **Outstanding `human` phases:** none

## Followups
