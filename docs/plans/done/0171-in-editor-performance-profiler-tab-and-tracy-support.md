# 0171: In-editor performance profiler tab and Tracy support

> **Status:** done, 2026-12-21
> **Created:** 2026-12-19
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0126, ADR-0124, ADR-0077, ADR-0099, ADR-0115
> **Runs:** Tools lane, after Plan 0169 (uses Plan 0164's `gpu:egui` pass timer)

## TL;DR

Add a Godot/Unity-grade **`Profiler` dock tab** directly inside `svet-editor` and wire `--features profiler-tracy` on `svet-editor` as well: feed a typed in-process `InspectApp::profiler_snapshot` seam from `PuffinCollector` and `PassTimer` (including `gpu:egui`), draw a 240-frame stacked CPU/GPU bar chart (`16.6 ms` and `33.3 ms` budget lines) with click-spike selection and `> 16.7 ms` auto-freeze, inspect any frozen or live frame via a pan/zoom thread/GPU mini-timeline (`Main`, `svet bake`, `gpu`, `gpu bake`), GPU pass bars, and a sortable hierarchical scope table (`Total ms`, `Self ms`, `Calls`, `Allocs`), and export `trace.json` + `tree.txt` in one click ([ADR-0126](../../adrs/0126-svet-editor-hosts-an-in-process-frame-profiler-tab-beside-profiler-tracy.md)).

## Context & decision

`svet_runtime::profiler` and `flythrough::profiler` already record 240 frames of multi-threaded CPU scopes, GPU pass timestamps, heap allocations and counters, yet `svet-editor` exposes none of them visually and `apps/editor/Cargo.toml` lacks `profiler-tracy`. Per [ADR-0126](../../adrs/0126-svet-editor-hosts-an-in-process-frame-profiler-tab-beside-profiler-tracy.md), `svet-editor` hosts an in-process `Profiler` dock tab over a typed `InspectApp::profiler_snapshot` seam (zero ASCII protocol serialization, zero cost when closed) alongside `profiler-tracy` feature parity.

## Implementation phases

### Phase 1: `profiler-tracy` feature parity and typed `InspectApp::profiler_snapshot` seam
- **Owner skill:** dev
- **What:** Wire `profiler-tracy` in `apps/editor/Cargo.toml` (mutually exclusive with `profiler`), promote game-agnostic `ProfilerFrame` / `ProfilerSnapshot` / `GpuPassSample` types into `svet_runtime::profiler`, and implement `InspectApp::profiler_snapshot` and `profiler_control` (freeze, arm `> 16.7 ms`, resume, export dump, including `gpu:egui` ms) on `Flythrough` without touching the ASCII line protocol.
- **Files touched:** `apps/editor/Cargo.toml`, `apps/editor/src/main.rs`, `apps/editor/src/app.rs`, `crates/svet-runtime/src/profiler/mod.rs`, `apps/flythrough/src/profiler/mod.rs`, `apps/flythrough/src/app.rs`, `apps/editor/tests/cpu/panel.rs`
- **Done when:** `cargo check -p svet-editor --features profiler` and `cargo check -p svet-editor --no-default-features` exit 0 (and `--features profiler-tracy` compiles on the dev box); in `apps/editor/tests/cpu/panel.rs` (`< 2 s`), `profiler_snapshot` is not called when the `Profiler` tab is closed and disarmed, and returns exact GPU pass durations, `allocs/frame` and folded engine scopes when active or frozen.

### Phase 2: Stacked 240-frame graph, click-to-freeze and GPU pass breakdown bars
- **Owner skill:** dev
- **What:** Add the `Profiler` tab to `svet-editor`'s bottom dock (and click-through from the top-right FPS/GPU viewport pill): render the 240-frame stacked bar chart (CPU vs GPU or per-pass stacked mode) with `16.6 ms` and `33.3 ms` budget lines, click-bar freeze, `Arm > 16.7 ms` auto-freeze, `Left`/`Right` frame stepping, and per-pass horizontal GPU budget bars (including `gpu:egui`).
- **Files touched:** `apps/editor/src/ui/bottom.rs`, `apps/editor/src/ui/profiler.rs`, `apps/editor/src/chrome.rs`, `apps/editor/tests/cpu/panel.rs`
- **Done when:** In `apps/editor/tests/cpu/panel.rs` (`< 2 s`), feeding a synthetic 240-frame ring with a `28.4 ms` spike at frame 180 and arming `> 16.7 ms` (or clicking bar 180) freezes collection on frame 180, renders all GPU pass bars plus `gpu:egui` in order, and works gracefully in builds without `--features profiler` (showing GPU pass bars + frame clocks and a `--features profiler` hint for CPU scopes).

### Phase 3: Selected-frame thread/GPU mini-timeline, sortable scope tree and trace export
- **Owner skill:** dev
- **What:** Add the selected-frame split drill-down to `apps/editor/src/ui/profiler.rs`: a pan/zoom horizontal mini-timeline across `Main`, `svet bake`, `gpu` and `gpu bake` tracks on the left, a collapsible/sortable scope hierarchy table (`Scope`, `Total ms`, `Self ms`, `% Frame`, `Calls`, `Allocs`) on the right, and an `Export trace.json` button writing `trace.json` + `tree.txt`.
- **Files touched:** `apps/editor/src/ui/profiler.rs`, `apps/editor/tests/cpu/panel.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/profiling.md`, `docs/flythrough.md`, `docs/nfr.md`, `docs/plans/logs/0171.md`
- **Done when:** In `apps/editor/tests/cpu/panel.rs` (`< 2 s`), sorting the scope tree by `Self ms` ranks the hottest scope first, clicking a timeline span highlights its row in the scope table, and clicking `Export trace.json` writes valid Chrome Trace JSON + `tree.txt`; RTX 3080 ABBA verifies `svet-editor --features profiler` adds `0` overhead with the `Profiler` tab closed and `< +0.3 ms` CPU p50 with the tab open (`docs/nfr.md` §2).

### Phase 4: Owner window on in-editor `Profiler` tab and Tracy parity
- **Owner skill:** human
- **What:** Run `svet-editor --features profiler --source ruins` on Linux, open the `Profiler` tab from the viewport FPS pill, trigger a dig or flight spike with `Arm > 16.7 ms`, zoom the mini-timeline, sort the scope tree, and export a trace.
- **Files touched:** `docs/plans/logs/0171.md`
- **Done when:** The owner inspects a live frame spike end-to-end inside `svet-editor` without external tools and approves the `Profiler` dock layout.

## Data shapes

```rust
// illustrative: crates/svet-runtime/src/profiler/mod.rs
pub struct ProfilerFrame {
    pub index: u64,
    pub wall_ms: f32,
    pub main_ms: f32,
    pub bake_ms: Option<f32>,
    pub gpu_passes: Vec<(&'static str, f32)>, // includes ("egui", egui_gpu_ms)
    pub allocs: Option<Allocs>,
    pub scopes: Vec<PuffinScope>,
}
```

## Budgets

- **`docs/nfr.md` §2 Frame profiler & `svet-editor` overhead:** `+0.0 ms` and `+0` `allocs/frame` when the `Profiler` tab is closed and disarmed; `< +0.3 ms` main-thread CPU p50 when open and live at 1080p on RTX 3080 Laptop, measured by 2-pair interleaved ABBA (`ruins`, Floor `1920x1080`).

## Risks & open questions

- **`profiler.rs` file size cap (`< 1,200` lines):** Split into `apps/editor/src/ui/profiler/{mod,graph,timeline,table}.rs` from the start so each view component stays under ~250 lines.
- **Self-profiling feedback loop:** Wrap `Profiler` tab UI layout in `profiling::scope!("editor: profiler ui")` so when live (unfrozen), its own `0.1..0.3 ms` draw cost is transparently attributed rather than hidden in `frame` self-time.

## What this plan does NOT do

- Does not embed C++ call-stack sampling or OS kernel scheduling tracks inside `egui` (those remain external Tracy's job via `svet-editor --features profiler-tracy`, [ADR-0099](../../adrs/0099-the-profilers-deep-view-is-tracy-behind-an-app-feature-and-the-window-keeps-a-stat-row-a-2-s-strip-and-a-freeze-key.md)).

## What this removes

- Removes the `profiler` feature blind spot in `svet-editor` (where `--features profiler` collected puffin frames in RAM that no editor UI could view and `profiler-tracy` could not be compiled on `svet-editor`).

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `profiler-tracy` feature parity and typed `InspectApp::profiler_snapshot` seam | dev | done |
| 2: Stacked 240-frame graph, click-to-freeze and GPU pass breakdown bars | dev | done |
| 3: Selected-frame thread/GPU mini-timeline, sortable scope tree and trace export | dev | done |
| 4: Owner window on in-editor `Profiler` tab and Tracy parity | human | done |

### Notes

- Phase 1 same-crate deviations: also edited `crates/svet-runtime/src/lib.rs` and `crates/svet-runtime/src/profiler/alloc.rs` (unconditional `pub mod profiler` and `Allocs` so non-`profiler` builds share the typed seam), `scripts/check-surface.mjs` (`--write-pins` for `svet-runtime: +profiler`), `apps/flythrough/src/profiler/alloc.rs` (re-exporting `svet_runtime::profiler::alloc::Allocs` unconditionally), `apps/flythrough/src/run/{frame,hud_state,keys}.rs` (pre-allocated 240-frame `ClockRing` + `Run::profiler_snapshot` / `profiler_control` hooks), split `InspectApp`/`ViewportEvent` out of `apps/editor/src/app.rs` into `apps/editor/src/inspect_app.rs` (wired in `apps/editor/src/lib.rs`) to stay under the 1200-line file cap, and placed Plan 0171 CPU tests in `apps/editor/tests/cpu/profiler.rs` (registered in `apps/editor/tests/cpu.rs`) because `panel.rs` is already at 1963/2000 lines. Added `profiling.workspace = true` (already in `[workspace.dependencies]`, zero new external crates) to `apps/editor/Cargo.toml`.
- Phase 2 same-crate deviations: split `apps/editor/src/ui/profiler.rs` into `apps/editor/src/ui/profiler/{mod,graph}.rs` per Plan 0171 Risks & open questions (ready for `timeline.rs` and `table.rs` in Phase 3); also updated `apps/editor/src/ui/mod.rs` and `apps/editor/src/app.rs` to bind `Editor` polling/controls directly to `Model::profiler`, and added Phase 2 CPU tests in `apps/editor/tests/cpu/profiler.rs`.
- Phase 3 same-crate deviations: implemented split drill-down in `apps/editor/src/ui/profiler/{timeline,table,mod,graph}.rs` per Risks & open questions; extracted `apps/flythrough/src/profiler/snapshot.rs` (keeping `apps/flythrough/src/profiler/mod.rs` under 1,200 lines) and added single-pass `Collector::snapshot_profiler` (called by `apps/flythrough/src/run/keys.rs`) so live polling folds only the newest frame while frozen snapshots load all 240 frames; updated `apps/editor/src/app.rs` for full-ring refresh on `Freeze` and 15 Hz live unarmed polling (`should_poll_live`), added `SVET_EDITOR_PROFILER` env var in `apps/editor/src/main.rs` for headless ABBA and rehearsal (`+0` CLI knobs), and placed Phase 3 CPU tests in `apps/editor/tests/cpu/profiler.rs` (`panel.rs` is near the 2,000-line cap).

### Close triggers

- **Public API changed:** `svet_runtime::profiler::{ProfilerFrame, ProfilerSnapshot}`, `svet_editor::app::InspectApp::{profiler_snapshot, profiler_control}`, `svet-editor` feature `profiler-tracy`
- **Budget readings:** `docs/nfr.md` §2 RTX 3080 Laptop ABBA (`ruins` Floor 1080p, `live/p3-abba`, loaded: indicative): closed & disarmed `0` poll/UI calls (`+0.0 ms`, `+0` `allocs/frame`), open & live `+0.291 ms` mean CPU p50 (`< +0.3 ms`), GPU `-0.068 ms`
- **Tip check:** Close gate green on `54c402e5` (`2282/2282` workspace gate, `3/3` wasm component, `7/7` sole changed, `81/81` `profiler` quick, `2/2` `gpu_editor` soak) + 3 small close-review fixes landed at `3376b0ed` (`22/22` `ci-cheap`, `clippy`, `fmt`, all editor feature builds green)
- **Outstanding `human` phases:** none (Phase 4 reviewed 2026-12-21; UX upgrades + idle-spike/session-accumulation fixes landed at `911a3a47`, owner approved moving to close)

## Followups
