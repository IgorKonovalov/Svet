# ADR-0126: svet-editor hosts an in-process frame profiler tab over PuffinCollector and PassTimer beside profiler-tracy

> **Status:** accepted, 2026-12-21
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md). Refines [ADR-0077](0077-frame-profiling-through-the-profiling-facade-with-puffin-behind-an-app-feature.md), [ADR-0099](0099-the-profilers-deep-view-is-tracy-behind-an-app-feature-and-the-window-keeps-a-stat-row-a-2-s-strip-and-a-freeze-key.md) and [ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md).

## Context

Under ADR-0099 (Plan 0091), deep interactive profiling was delegated to external C++ Tracy (`--features profiler-tracy`) after `puffin_viewer` over HTTP failed in the trial window and per-frame text tables proved unreadable on `flythrough`'s bitmap HUD. ADR-0099 explicitly left Alternative B ("our own view in the inspector app") open if an application UI later warranted it.

With `svet-editor` running `egui` panels in one process around `InspectApp` (ADR-0115, Plan 0152), both `svet_runtime::profiler::PuffinCollector` and GPU `PassTimer`s (including `gpu:egui` from Plan 0164) already live in memory, yet `svet-editor` exposes only flat ASCII rows in its `Readings` tab and `apps/editor/Cargo.toml` does not even wire the `profiler-tracy` feature. Investigating frame spikes while editing scenes, stamping `.vox` structures or tuning lighting sliders currently requires quitting and rebuilding with external Tracy.

## Decision

We add a built-in **`Profiler` dock tab** in `svet-editor` fed through a typed in-process `InspectApp::profiler_snapshot` seam, while also wiring `profiler-tracy` on `svet-editor` and keeping ADR-0099 unchanged for bare `flythrough`:

- **Typed zero-serialization seam:** `svet_runtime::profiler` defines lightweight `ProfilerSnapshot` / `FrameSample` data shapes (per-frame CPU/bake/GPU totals, named GPU pass durations including `gpu:egui`, thread scope spans, `allocs/frame` and counters) returned by `InspectApp::profiler_snapshot`. When the `Profiler` tab is closed and spike auto-freeze is disarmed, `svet-editor` performs zero per-frame scope unpacking or UI layout for it.
- **Interactive spike inspection in the dock:** The `Profiler` tab draws a 240-frame stacked CPU/GPU bar chart (`16.6 ms` and `33.3 ms` budget lines) where clicking any bar—or arming an automatic `> 16.7 ms` threshold freeze—pauses collection on that exact frame and populates (1) a pan/zoom horizontal mini-timeline across `Main`, `svet bake`, `gpu` and `gpu bake` lanes, (2) GPU pass breakdown bars, (3) a sortable hierarchical scope table (`Total ms`, `Self ms`, `%`, `Calls`, `Allocs`), and (4) a one-click `trace.json` + `tree.txt` export button.
- **Dual feature parity with `flythrough`:** `apps/editor/Cargo.toml` adds `profiler-tracy` (mutually exclusive with `profiler`), forwarding to `flythrough?/profiler-tracy` so multi-minute call-stack sampling and capture comparisons in Tracy v0.14.0 work on `svet-editor` as well.

## Consequences

### Positive
- Developers can spot a hitch in `svet-editor`, click the tall bar (or auto-freeze on `> 16.7 ms`), inspect the exact offending CPU scope, GPU pass (including `gpu:egui`) and allocation count in-window, tweak a setting live, and export `trace.json` for an agent without restarting.
- Typed `InspectApp::profiler_snapshot` avoids formatting thousands of scopes over the tab-separated ASCII protocol, keeping profiler UI overhead out of `allocs/frame` when closed and bounded (`< 0.3 ms` CPU) when open.
- External Tracy remains available on `svet-editor --features profiler-tracy` for OS-level thread scheduling and demangled call-stack sampling.

### Negative
- Like `flythrough`, `profiler` (puffin, powering the in-editor scope tree and mini-timeline) and `profiler-tracy` remain mutually exclusive Cargo features on `profiling` 1.0.18; in builds without `profiler`, the `Profiler` tab still displays live GPU `PassTimer` bars and frame/main/bake timings from `PassTimer`/clocks, while CPU scope trees display a "build with `--features profiler`" hint.
- Adds ~400–600 lines of `egui` chart/timeline/table drawing code under `apps/editor/src/ui/profiler.rs`.

## Alternatives considered

### Alternative A: External Tracy only, no `Profiler` tab in `svet-editor`
Only add `profiler-tracy` to `apps/editor/Cargo.toml` and leave profiling out of the `egui` dock. Rejected because everyday scene/lighting/import iteration in `svet-editor` benefits directly from instant in-window spike click-to-inspect and GPU pass bars without running a second C++ viewer process.

### Alternative B: Serialize profiler scopes over the `svet-inspect` ASCII line protocol
Add a `profile_frames` text verb to `Session::handle` and parse scope rows in `apps/editor`. Rejected because serializing and parsing thousands of scopes per frame into heap `String`s pollutes both main-thread CPU time and the `Counting` allocator's `allocs/frame` reading.

## Outcome

Accepted at Plan 0171's close (2026-12-21). Shipped as planned with Phase 4 owner-window refinements: the `Profiler` tab starts **idle by default** (`0` snapshot polls when closed or open-and-idle) behind explicit `Record` / `Stop` and `Arm > 16.7 ms` controls (bypassing the `1 Hz` idle throttle while capturing and skipping click/wake transition frames), accumulates up to `3,600` session frames (`480` frames with full CPU scopes) with horizontal pan/zoom/scrubber and `<<` / `>>` jumps, flags abnormal wall/alloc spikes automatically (`Prev Spike` / `Next Spike`), adds a draggable Timeline/Scope Table splitter, DevTools/Perfetto timeline navigation (`Ctrl+Wheel`/`W,S`, `Shift+Wheel`/`A,D`, ruler-drag zoom, double-click fit, `0`/`Home` reset), and `file:line` source locations + `[cp]` copy actions. Split into `apps/editor/src/ui/profiler/{mod,graph,timeline,table}.rs` (~3,550 lines vs the initial 400–600 estimate); RTX 3080 Laptop ABBA (`74595597`, `ruins` Floor 1080p, loaded indicative) measured `+0.0 ms` / `0` polls closed and **`+0.291 ms`** mean CPU p50 open and live (`< +0.3 ms` budget).
