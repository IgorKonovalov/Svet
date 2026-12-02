# Frame profilers in engines: Unreal, Godot and the Rust options

How two production engines show a frame's cost to a person, which Rust tools could do the same
for us, and what that means for Plan 0091's profiler. Collected 2026-12-01 after the owner's
window verdict on Plan 0091 Phase 7's HUD ticker and frozen frame: "this profiler doesn't tell
me absolutely anything... right now it's not human readable and no one would use it". The owner
pointed at three pictures: an in-game stats overlay (thread totals at a glance, a 240-frame
graph with a pause button, a timers table per thread with Calls, Inclusive ms and %, counters
below), a flame timeline of nested scopes per thread with frame numbers, and Unreal's Output
Log with its console line.

Versions and licences were read from crates.io's API and GitHub's releases API on 2026-12-01.
Items marked **(unverified)** come from memory or a single third-party page.

## Unreal

**On-screen stats.** All are console commands, typed in the game's or editor's console
(the owner's third picture).
<https://dev.epicgames.com/documentation/en-us/unreal-engine/stat-commands-in-unreal-engine>

- `stat unit`: Frame, Game (game thread), Draw (render thread), GPU, RHIT and DynRes, in ms.
  The docs teach one inference: if Frame is close to Game, the game thread is the limit; if
  close to Draw, the render thread; GPU says how long the card took. Colours: green under
  `t.TargetFrameTimeThreshold` (default 33.9 ms), yellow up to
  `t.UnacceptableFrameTimeThreshold` (default 50 ms), red above
  (<https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/Engine/FEnginePerformanceTargets>;
  defaults from engine source as quoted in search results, **(unverified)** on the page itself).
- `stat unitgraph`: the same four numbers as lines over time, so a spike is seen and its thread
  named by colour. `stat raw` turns the smoothing off.
- `stat fps`: one FPS number. `stat game`: the gameplay ticks' times.
- `stat gpu`: the GPU time per render category for the frame. `stat scenerendering`: general
  rendering counters (draw calls, primitives) and pass times, "a starting point" for render cost.
- `ProfileGPU` (Ctrl+Shift+, in the editor): captures one frame's GPU passes as a tree, down to
  draw calls, shown in the GPU Visualizer window or as text in the Output Log
  (<https://docs.unrealengine.com/4.27/TestingAndOptimization/PerformanceAndProfiling/GPU>; the
  5.6 change to Graphics and Compute categories is from <https://zenn.dev/kta552/articles/ue-profile-2-0-how-to-use>,
  **(unverified)** officially).
- `stat <Group>` shows any declared group as a table of its stats (call count, inclusive and
  exclusive average and max) **(columns unverified)**.

**How stats are declared** (<https://dev.epicgames.com/documentation/en-us/unreal-engine/unreal-engine-stats-system-overview>).
A group is `DECLARE_STATS_GROUP(Desc, GroupId, Cat)` (`_VERBOSE`: off by default). A timer is
`DECLARE_CYCLE_STAT(Name, StatId, GroupId)` and is used as `SCOPE_CYCLE_COUNTER(StatId)` at the
top of a block; `QUICK_SCOPE_CYCLE_COUNTER` is a throwaway one in group "Quick". Counters sit in
the same groups: `DECLARE_DWORD_COUNTER_STAT` (cleared each frame), `DECLARE_DWORD_ACCUMULATOR_STAT`
(persistent), `DECLARE_MEMORY_STAT` (shown in memory units), set by `INC_DWORD_STAT`,
`SET_DWORD_STAT` and the like. The point: **a timer and the counters that explain it share a
group and a screen**, and every stat has a human description string.

**Unreal Insights, the separate app**
(<https://dev.epicgames.com/documentation/en-us/unreal-engine/unreal-insights-in-unreal-engine>).
The game is launched with `-trace=cpu,frame,bookmark` (channels) and optionally
`-tracehost=<ip>`; or tracing starts from the console with `Trace.Start` / `Trace.Send <host>`
(<https://dev.epicgames.com/documentation/en-us/unreal-engine/unreal-insights-reference-in-unreal-engine-5>).
A background Unreal Trace Server (no UI) listens on port 1981, records every stream to a
`.utrace` file and lists it; the Insights window's Session Browser shows the session as **LIVE**
and opens it while it is still being written ("Auto Open Live Trace" opens it at once). So the
profiler is live and recorded at the same time: nothing is lost when the user looks late.

**Timing Insights** (<https://dev.epicgames.com/documentation/en-us/unreal-engine/using-the-timers-and-counters-tabs-in-unreal-insights-for-unreal-engine>,
<https://dev.epicgames.com/documentation/unreal-engine/using-the-timing-panel-in-unreal-insights-for-unreal-engine>):
- **Frames panel**: one bar per frame, height = frame time; hover gives index and ms. Click a
  bar to select that frame's time range; Shift-click a second for a range.
- **Timing view**: tracks per CPU thread and the GPU, nested scope blocks (the owner's second
  picture), zoomable; the selected range is highlighted.
- **Timers panel**: every timer in the selection, columns Count, Incl, Excl (totals), plus
  I.Max / I.Avg / I.Med / I.Min per frame in the frame-aggregation modes; sort by any column;
  group flat, by name or by type; double-click to plot a timer over time.
- **Counters panel**: the stat counters, "(1/frame)" ones show the last value per game frame;
  any counter can be added as a graph track beside the timings. **Callers / Callees**: the
  hierarchy of a picked timer, with inclusive and exclusive time.

**A first-time user's path.** Run `stat unit` to learn which thread is over; `stat unitgraph`
to see whether it is steady or spiky. For a spike: launch with `-trace=default`, open Insights,
click the tall bar in the Frames panel, read the widest block on the slow thread in the Timing
view, then sort Timers by Excl to name the function that owns the time. For GPU: `ProfileGPU`.

## Godot

The editor's **Debugger** bottom panel (<https://docs.godotengine.org/en/stable/tutorials/scripting/debug/debugger_panel.html>):

- **Profiler** (<https://docs.godotengine.org/en/stable/tutorials/scripting/debug/the_profiler.html>):
  Start/Stop (and Autostart) record while the game runs. Right: a frame-time graph; clicking it
  pauses on a frame and a counter steps frame by frame. Left: a list of functions and engine
  categories (Frame Time, Physics Time, Physics 2D, Audio, the script functions) with
  checkboxes that toggle their lines in the graph. Measure: ms, average, Frame % (of frame
  time), Physics %. **Inclusive vs Self**: inclusive counts the callees, so a parent can look
  slow because of its children; Self names the function that is actually slow.
- **Visual Profiler**: rendering only, a CPU tree and a GPU tree per frame side by side, in ms
  or as a percentage of a target frame time (`debugger/profiler_target_fps`). A frame graph on
  top; click a frame to read its trees.
- **Monitors**: graphs of FPS, process time, memory, object and node counts, draw calls,
  physics pairs, recorded even while the tab is closed. A game adds its own with
  `Performance.add_custom_monitor("Category/Name", callable)`; the debugger calls the callable
  for the value (<https://docs.godotengine.org/en/stable/classes/class_performance.html>).
- **Video RAM**: every GPU resource with path, type, format and size, a total on top.

**The game is a separate process.** The editor runs the project as its own OS process, which
connects back to the editor's debugger server: `--remote-debug <uri>`, for example
`tcp://127.0.0.1:6007` (<https://docs.godotengine.org/en/stable/tutorials/editor/command_line_tutorial.html>;
6007 as the editor's default `network/debug/remote_port` is from forum posts, **(unverified)**
on an official page). The profiler, monitors and VRAM views all stream over that socket, so
the game's window carries no profiler UI and a crash of the game leaves the data in the editor.

## The Rust options

The fly-through today (branch `plan-0091`): `profiling =1.0.18` with `profile-with-puffin`,
`puffin =0.20.0`, both behind the app's `profiler` feature (`apps/flythrough/Cargo.toml`);
`wgpu =30.0.1`. The collector, ring, Chrome trace, text tree, GPU lanes, budget table and
allocation counter are in `apps/flythrough/src/profiler/`.

| Crate / tool | Version (date) | Licence | Fits us? |
|---|---|---|---|
| `puffin` | 0.20.0 (2026-03-18) | MIT OR Apache-2.0 | in use |
| `puffin_http` | 0.17.0 (2026-03-18) | MIT OR Apache-2.0 | needs `puffin ^0.20.0` with features `packing`, `lz4`, `serialization` (adds bincode, lz4_flex, serde, crossbeam-channel) |
| `puffin_viewer` | 0.23.0 (2026-03-18) | MIT OR Apache-2.0 | needs `puffin ^0.20.0`, `puffin_http ^0.17.0`, `puffin_egui ^0.30.0`, `eframe ^0.33.3` |
| `puffin_egui` | 0.30.0 (2026-03-18) | MIT OR Apache-2.0 | `egui ^0.33.3`; no egui in our tree |
| `tracy-client` | 0.19.1 (2026-11-27); 0.18.5 | MIT/Apache-2.0 | `profiling 1.0.18` pins `^0.18` |
| `tracy-client-sys` | 0.31.0 (2026-11-27) | (MIT OR Apache-2.0) AND BSD-3-Clause | builds Tracy's C++ client |
| `wgpu-profiler` | 0.28.0 (2026-07-31) | MIT OR Apache-2.0 | `wgpu ^30`, optional `tracy-client ^0.18`, optional `puffin ^0.20` |
| `optick` | 1.3.4 (2020-08-05) | MIT | unmaintained six years |
| `superluminal-perf` | 0.4.0 (2025-05-07) | MIT OR Apache-2.0 | markers for a commercial app |

**puffin_viewer + puffin_http.** Yes: `puffin_http 0.17.0` is the server for `puffin 0.20`
and `puffin_viewer 0.23.0` reads it (all three released together, 2026-03-18; deps from
<https://crates.io/api/v1/crates/puffin_http/0.17.0/dependencies>). Use: the app starts
`puffin_http::Server::new("127.0.0.1:8585")`; the user runs `puffin_viewer --url
127.0.0.1:8585` (<https://github.com/EmbarkStudios/puffin>, viewer README). 0.17 keeps scopes
in the server while no client is connected (its CHANGELOG, PR#255). Install pinned:
`cargo install puffin_viewer --version =0.23.0 --locked` (a crates.io build, pinned by version
and lockfile; on Linux gtk3 headers are needed for its file dialogs). The viewer is egui:
a frame-history bar graph (click a frame or the slowest ones), a flamegraph per thread, and a
stats table (count, size, total and self time per scope) **(UI details from memory)**. It has
**no counters and no GPU concept**; a GPU lane can be sent as a user thread through
`GlobalProfiler::register_user_scopes` / `report_user_scopes`
(<https://docs.rs/puffin/0.20.0/puffin/struct.GlobalProfiler.html>), which is how
`wgpu-profiler`'s puffin feature does it **(the latter unverified)**.

**Tracy.** The strongest live viewer: a frame graph on top (click a frame to zoom to it), a
timeline of nested zones per thread with frame numbers, GPU zones on their own clock, plots
(counters) beside the timeline, "Find zone" with a histogram of a scope's times, and a
Statistics window sorted by total or self time (Tracy manual, `tracy.pdf` on each release:
<https://github.com/wolfpld/tracy/releases>). The protocol must match: the version table in
<https://github.com/nagisa/rust_tracy_client> (README) maps Tracy v0.14.0 to
`tracy-client-sys 0.29.0` / `tracy-client 0.18.5`, v0.14.1 to 0.30.0 / 0.19.0, v0.15.0 to
0.31.0 / 0.19.1. **`profiling 1.0.18` pins `tracy-client ^0.18`, which allows
`tracy-client-sys <0.30`, so through the facade the newest GUI we can match is Tracy v0.14.0**;
pin `tracy-client-sys =0.29.0` in the lockfile to hold it there. The GUI: GitHub releases ship
`windows-0.14.0.zip` and, since v0.14.0, `linux-0.14.0.zip` (holds
`tracy-profiler-x86_64.AppImage`, `tracy-capture`, `tracy-csvexport` and
**`tracy-import-chrome`**), each with a SHA-256 digest in the release API (linux:
`acaf3f3d5971eb5846879d28ff1b8f31d1359b6e820f6314656a84c86066892b`, checked by download;
windows: `2b4b013b52a6473ff699c6e018566ad70e3098a14967c384d014c2c24dcf8167`). That is a pinned,
checksummed tarball, which the owner's rule allows; no PPA is needed. Costs: `tracy-client-sys`
compiles C++ in the app's build under the feature (the reason ADR-0077 deferred it), and GPU
zones need our timestamps fed through `tracy_client::GpuContext::upload_gpu_timestamp`
(<https://docs.rs/tracy-client/0.18.5/tracy_client/struct.GpuContext.html>) or `wgpu-profiler`.
Counters are `tracy_client::plot!`. Whether the AppImage runs on this Wayland desktop without
extra libraries is **(unverified)**.

**Optick** (<https://crates.io/crates/optick>): last Rust release 2020, Windows-only GUI; not a
candidate. **Superluminal** (<https://superluminal.eu>): a commercial sampling profiler,
Windows first; `superluminal-perf` only adds markers. A sampling view for a hot loop with no
scope, not a frame-structure view; `perf` + Hotspot covers that on Linux **(platform support
unverified)**.

**In-app egui panel.** `puffin_egui 0.30` draws the viewer's panels inside an egui app. We
have no egui; adding `egui`, `egui-wgpu` and `egui-winit` to the fly-through for a debug panel
is a large dependency for one window, and it would draw into the frame it measures.

## What makes a profiler human-readable

Distilled from the above, each with where it comes from:

1. **At a glance first.** Four numbers, frame / main thread / bake thread / GPU, in ms,
   green-yellow-red against the budget line (`stat unit`; the owner's first picture). The
   first question is always "which thread is over", and it must be answerable in one look.
2. **A frame graph you can click.** Bars per frame with a budget line; pause, click the tall
   one, and every other view shows that frame (Insights' Frames panel, Godot's graph, Tracy,
   puffin_viewer). A spike that cannot be clicked is a spike nobody reads.
3. **A table sorted by inclusive time, with self time beside it**, grouped by thread, top N and
   "N other entries" folded, calls per frame, and a bar per row (the first picture; Insights'
   Timers; Godot's Inclusive/Self).
4. **Plain-word names.** Every stat in Unreal carries a description; Godot's rows are function
   names. Ours today are `work`, `list`, `gone`, `books`, `forget`, `size` (from
   `profiling::scope!` in `crates/svet-render/src/bake/queue/step.rs` and friends): a reader
   needs the parent's name to guess what they are. A shown name should read alone:
   "bake queue: forget evicted cells".
5. **Counters beside the timings.** Chunks streamed, bricks uploaded, bytes through the belt,
   bake queue depth, cells baked, allocations, VRAM (Unreal's counter stats in the same group;
   Godot's Monitors; Tracy plots). A time spike explains itself when the counter beside it
   jumps in the same frame.
6. **Live, and kept.** Visible while playing and recorded at the same time (Insights' LIVE
   session; Godot streaming to the editor; Tracy). A dump read after exit is for agents.
7. **Not in the frame it measures**, when it can be avoided: Insights and Godot's debugger are
   other processes; the in-game overlay is the small at-a-glance part.

## Options for this engine

What every option keeps: the `profiling` scopes in `svet-render` and the app, the budget table
(`profiler/budget.rs`), the allocation counter, the GPU lanes from `PassTimer`, the Chrome
trace and text tree (the agents' path, ADR-0077), `scopes_top` in `run.json`.

**A. An external live viewer beside the fly-through.** A `--profiler` flag (under the
feature) starts the server and prints the viewer command, or the tester launcher opens the
viewer beside the run.
- *A1, Tracy v0.14.0.* Adds the `profile-with-tracy` facade feature, `tracy-client 0.18.5` and
  `tracy-client-sys =0.29.0` (C++ build, BSD-3 notice for the tester's licence file), and a
  pinned, checksummed GUI download per OS. Gains the best timeline, frame graph, find-zone
  histograms, plots for counters, GPU zones on the GPU clock. Costs: C++ in the feature build,
  the GUI held at v0.14.0 until `profiling` moves to `tracy-client 0.19`; the facade takes one
  backend at a time ("Only one may be active at a time", `profiling/src/lib.rs` at
  <https://github.com/aclysma/profiling>), so the HUD's frozen frame and the Chrome dump
  (which read puffin) need either puffin kept beside Tracy (two collectors on separate
  features, or the GPU lane and dump written from our own records) or a choice. Already
  dumped traces open in Tracy through `tracy-import-chrome`, today, with no code.
- *A2, puffin_viewer 0.23.0.* Adds `puffin_http 0.17.0` and puffin's `packing` features
  (bincode, lz4_flex, serde, crossbeam-channel; all pure Rust) to the feature build; the
  viewer is a `cargo install --locked` pin. Gains a live frame graph, flamegraph and scope
  table on the collector we already have, nothing to rewrite. Costs: no counters, no budget
  line, the GPU lane only as a fake thread, a plainer UI than Tracy.

**B. An in-window stat overlay in the style of the first picture**, drawn by the existing
text grid (ADR-0009, `crates/svet-render/src/hud.rs`). Rows: the four at-a-glance numbers
coloured by `budget.rs`'s lines; the HUD's 240-frame ring as a bar graph with the budget line
and pause; a table per thread of the top scopes by inclusive ms with self ms, calls and a bar,
"N other entries" folded; a counters block (chunks, uploads, bake queue depth, allocations,
VRAM). Adds no dependency and works in the tester's build for the numbers that exist without
the feature (frame, GPU passes, budget overruns); the scope table needs the feature. Costs:
bars and graph built from text cells (or a small rect pass in `svet-render`), our own
layout and input work, and a scope-name pass so rows read alone. It answers "which thread,
which scope" but not "what happened inside a 40 ms frame across threads".

**C. Both: B for at a glance, A for the drill-down.** The overlay is the `stat unit` of the
engine; the external viewer is its Insights, opened when the overlay shows a spike.

**Recommendation: C, in this order.** First B's at-a-glance row, frame graph and counters
block with renamed scopes, because the owner looks at the window and that is where "which
thread is over, and what jumped with it" must be readable. Then A2 (puffin_http +
puffin_viewer) as the live drill-down, because it rides the collector, GPU lane and frozen
frame we already have, adds only pure-Rust crates under the feature, and is pinnable with
`cargo install --locked`. Keep Tracy as the stronger viewer one step later: today the
`tracy-import-chrome` tool in the checksummed Linux zip can open our existing Chrome dumps
for a look at what Tracy would give, at no code cost, and the switch to a live Tracy lane is
worth an ADR amendment only if puffin_viewer's view fails the owner's window check.
