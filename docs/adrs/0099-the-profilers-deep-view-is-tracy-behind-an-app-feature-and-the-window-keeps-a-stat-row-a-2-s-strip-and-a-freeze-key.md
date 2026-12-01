# ADR-0099: The profiler's deep view is Tracy behind an app feature; the window keeps a stat row, a 2 s strip and a freeze key

> **Status:** accepted 2026-12-01 (the owner's Phase 12b pick, "tracy can stay"; recorded at Plan 0091's close)
> **Date:** 2026-12-01
> **Related plan(s):** [Plan 0091](../plans/done/0091-the-frame-profiler-scopes-across-threads-a-gpu-lane-a-dump-for-agents-and-a-hud-ticker.md)
> (Phases 12a, 12b and the rewritten 13). Supersedes ADR-0092. Builds on ADR-0077, which it
> does not change: the `profiling` facade and puffin behind `profiler` stay.

## Context

ADR-0092 gave the frame profiler two views over Plan 0091's scopes: a stat overlay in the
fly-through (a glance row, a 240-frame graph, a timers table, counters) and `puffin_viewer`
beside it over `puffin_http`. At the owner's Phase 12 window, `puffin_viewer` stayed blank ("No
profiling data") for the whole session, and the overlay's table redrew every frame. The owner
asked for a frame graph to stop on, the tallest frame opened, zoom, and a setting changed in the
running fly-through with the profile's step readable around it, with no reload.

ADR-0092's Alternative A, Tracy, was tried as Phase 12a (`profiler-tracy`, `profiling`'s Tracy
backend, `tracy-client =0.18.5` and `tracy-client-sys =0.29.0`, the viewer v0.14.0 built from a
pinned source tarball) and taken to the owner's window in Phase 12b on the streamed cave. The
owner: "i think that it placed the stutter", "i can zoom, read the step around the message
without reload", "tracy can stay".

## Decision

The person's deep view is Tracy's viewer, fed by the fly-through's `profiler-tracy` feature:
every existing `profiling` scope, the `gpu` and `gpu bake` lanes as Tracy GPU contexts, a `frame
ms` plot, and a timeline message per settings change, key or menu line, and budget overrun.
Sampling, context switches and system tracing are off unless `--profiler-tracy-sampling` asks
for them; every thread the engine and the app spawn is named. The viewer is installed at its
pinned version by `scripts/install-tracy.sh` (Linux: the tagged source by sha256; Windows: the
official release archive by sha256), called from `scripts/setup-dev.sh`; `docs/profiling.md`
is the guide. `puffin_http`, `--profiler-serve`, `--profiler-viewer` and puffin_viewer's install
script are removed. The `profiler` feature (puffin) stays for the agent's dump (`trace.json`,
`tree.txt`, `scopes_top`) and the in-window view. The window keeps only what engines keep
always on: one row of frame, main, bake and GPU ms coloured against the budget table, over a
frame-time strip of the last 2 s with the frame's line; `F3` arms a freeze on the next frame
over the line, and `Left`/`Right` pick a bar. The tables, trees and counters leave the screen
for Tracy. The two features exclude each other.

## Consequences

### Positive
- The owner placed the stutter, zoomed and read a setting's step live, which neither the
  overlay's table nor Perfetto on the dump did at Phase 8 or 12.
- Tracy's statistics, find-zone and capture comparison come with no code of ours.
- The window's overlay is small enough to leave on, and the in-window freeze works without a
  second window.
- The agent's path (the puffin dump and `scripts/profile-top.mjs`) is unchanged.

### Negative
- Tracy's C++ client compiles under the feature and its viewer is a C++ build of about 12
  minutes with 13 pinned packages; CI builds neither (clippy with the feature runs on the dev
  box only), so the Tracy path can rot between profiling sessions.
- The viewer is pinned to v0.14.0 by `profiling` 1.0.18's `tracy-client ^0.18` range, one
  release behind upstream; moving it waits on the facade.
- `tracy-client`'s default features (sampling, system tracing, the crash handler, broadcast)
  are on through the facade and are only switched off at run time; the lockfile gains the
  client's `cfg(loom)` dev tree (locked, not compiled).
- Two collectors behind two exclusive features: a person and an agent profile with different
  builds, and a run cannot give both the dump and the live view.
- The GPU lanes are placed at the hand-over on the CPU's clock, one to three frames after the
  frame that drew them; their lengths are exact, their alignment is not.

## Alternatives considered

### Alternative A: puffin_viewer over puffin_http (ADR-0092)
Pure Rust and already built in Phase 11. It lost at the owner's window: it showed no data in
the session, has no statistics or capture comparison, and no counters or setting marks.

### Alternative B: Tracy as the reference only, our own view in the inspector app
The owner's own fallback ("we can use it as example but later reimplement"), a profiler tab of
Plan 0118's inspector (ADR-0093) on its connection. It lost for now because Tracy did the job
in the trial without a reload, and our own view would re-build its frame graph, zoom and marks
before it could answer a single stall. It stays open if Tracy's build or version pin binds.

### Alternative C: the overlay's full page (ADR-0092's tables and counters) kept in the window
It keeps everything in one window. It lost because a per-frame table redraws faster than it can
be read and the owner read the stall in Tracy, not in the table; the window keeps the row and
the strip that tell which frame to open.
