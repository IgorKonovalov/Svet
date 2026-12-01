# ADR-0092: The profiler's views are a stat overlay in the window and puffin_viewer beside it, live over puffin_http

> **Status:** superseded by ADR-0099 (2026-12-01, at Plan 0091's close; never accepted: puffin_viewer showed no data at the owner's Phase 12 window, and his Phase 12b pick kept Alternative A, Tracy)
> **Date:** 2026-12-01
> **Related plan(s):** [Plan 0091](../plans/done/0091-the-frame-profiler-scopes-across-threads-a-gpu-lane-a-dump-for-agents-and-a-hud-ticker.md)
> (the 2026-12-01 amendment, Phases 9 to 13); builds on ADR-0077, which it does not change.

## Context

Plan 0091 built the collection side of a frame profiler: scopes across the engine's threads
through the `profiling` facade into puffin 0.20 (ADR-0077), a GPU lane from the frame timer,
budget scopes, allocation counts. Its views were a 240-bar ticker in the HUD, a frozen frame
listing each thread's top scopes by self time, a text tree over 240 frames, and a Chrome trace
for Perfetto. At Phase 8's window (2026-12-01) the owner could not place either known stutter
with any of them: "this profiler doesn't tell me absolutely anything ... right now its not
human readable and noone would use it". The cave's trace was 276 MB, nearly all wgpu's own
scopes. Read by hand, the same data does place the cave's cost: `sync` is more than half the
main thread's frame, inside it `alloc`'s belt copies and `light_place`. So the problem is the
views, not the collection.

Both engines the owner pointed at split the job in two
([the reading](../references/frame-profilers-in-engines.md)). In the game there is an
at-a-glance overlay: Unreal's `stat unit` and `stat unitgraph`, and the owner's first picture,
show thread totals coloured against a target, a frame graph, and a table of named timers with
counters beside them. Beside the game there is a separate live viewer that records as it
shows: Unreal Insights over its trace server, and Godot's editor profiler over the remote
debugger. A person finds a spike by clicking a tall frame and sorting a table by inclusive
time.

## Decision

The profiler gets two views, and both read Plan 0091's existing scopes.

**The stat overlay** is drawn in the fly-through with the engine's text overlay, in the layout
of the owner's first picture:
- An at-a-glance row: frame, main, bake and GPU in ms, coloured against the one budget table
  (`profiler/budget.rs`).
- The 240-frame graph with the budget line. Pause and the keyboard pick choose the frame the
  table shows.
- A timers table per thread: the scope hierarchy indented, with calls, inclusive ms, inclusive
  % of the parent, self ms and a bar. The top entries are shown under each parent, the rest
  folded into "N other entries".
- A counters block: chunks streamed, bricks and bytes uploaded, the bake queue's depth, the
  light list, allocations.

**The live viewer** is `puffin_viewer` 0.23.0, a separate window connected to a `puffin_http`
0.17.0 server. The fly-through starts that server under its `profiler` feature with
`--profiler-serve`. The GPU lane appears there as its own thread.

Every scope gets a name that reads alone, with a one-line description in one table. The
Chrome dump stays an opt-in for agents, without wgpu's internal scopes unless asked.

## Consequences

### Positive
- A person sees which thread is over its line without leaving the game, and drills into a
  flame timeline in a second window, live, the way the two reference engines work.
- No new collector: the scopes, GPU lane, budget table and allocation counts of Plan 0091
  Phases 1 to 7 all stay. The ticker becomes the overlay's frame graph.
- puffin_http and puffin_viewer are pure Rust, MIT OR Apache-2.0, released with puffin 0.20.
  The viewer installs pinned (`cargo install puffin_viewer --version =0.23.0 --locked`).

### Negative
- puffin_viewer has no counters, so counters live only in the overlay and the dump. The GPU
  lane is a stand-in thread, not a real GPU track.
- It is a plainer viewer than Tracy: no statistics view, and no comparison between captures.
- A TCP server in a debug feature means one more port and one more crate tree under
  `profiler` (lz4 among them). The feature-off build must stay unchanged, and Phase 11 tests
  that.
- The overlay without a mouse pick: the cursor is locked in flight and `svet_app::Input`
  reports no position, so the pick stays on the keyboard.

## Alternatives considered

### Alternative A: Tracy's GUI as the live viewer, now
It is the richest viewer, with statistics, a frame graph, counters (plots) and GPU zones.
Through the `profiling` facade (1.0.18, `tracy-client ^0.18`) the newest GUI we can match is
v0.14.0, one release behind upstream. It adds a C++ client build, and the facade takes one
backend at a time, so it would replace puffin rather than sit beside it. It stays the next
step if puffin_viewer fails the owner's window (Plan 0091 Phase 12). Its `tracy-import-chrome`
can open today's dumps with no code, as a trial.

### Alternative B: the overlay alone
It is the cheapest, with no dependency. But a frame's nested scopes over time, the second
picture the owner showed, do not fit a text grid. The owner asked for a separate app.

### Alternative C: the viewer alone, the HUD ticker removed
It means one view to keep. But every look question in this repo is judged in the window, and
"which thread is over" should not need a second window. Both reference engines keep an
in-game stat line.

### Alternative D: `puffin_egui` inside the fly-through
It would give a flame view in the same window. It adds egui and its renderer to an app that
draws with its own overlay, and the frame view competes with the scene for the screen.
