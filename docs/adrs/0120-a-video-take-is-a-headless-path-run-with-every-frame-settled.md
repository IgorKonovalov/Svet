# ADR-0120: A video take is a headless path run with every frame settled

> **Status:** accepted 2026-12-16 (Plan 0146 approved)
> **Date:** 2026-12-16
> **Related plan(s):** [Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md)

## Context

The owner wants a video showcase: a camera path rendered at a fixed 60 frames a second of path
time, whatever the wall time, and the same take twice from the same command. The fly-through's
headless run already steps the path, the server tick, the exposure and the lights by exactly
1/60 s a frame, and runs the live light queue in lockstep (the bake thread is off headless).

What is not fixed is the work a frame gets: the streamer's workers generate on their own
threads, the mirror's sync stops at a wall-time budget (`--sync-ms`, ADR-0089), the bake's
slices are sized in milliseconds, and the pre-roll's box counts wall time unless
`--pre-roll-stepped`. A headless path run is therefore paced by the machine: which chunk lands
on which frame, and how far the light has converged, differ run to run and machine to machine.
`--settled-start` already removes that before frame 0 by ending on a state (full residency, an
idle queue on three steps in a row), never on a time.

## Decision

A take is the fly-through's headless `--path` run under one flag, `--take DIR`: it implies
`--settled-start` (with `--settle-far` where the far field is on) and `--pre-roll-stepped`,
samples the path at `n / 60` s from the integer frame `n`, and before drawing each frame runs
the settle's loop at that frame's pose until the same state ends it (residency full, the
queue idle). Every frame is written as `DIR/frame-NNNNN.png`, which `scripts/record-clip.sh
--input` encodes. A take shows the light and the world as they stand once the engine has
caught up, never a frame where they have not.

## Consequences

### Positive
- A take is a function of the path, the flags and the seed: the same command gives the same
  residency on every frame, on any machine, at any load; only the GPU's own run-to-run noise
  is left in the pixels.
- No new frame loop: the settle, the path player and the PNG writer exist; the take joins
  them. The live frame and its budgets are untouched.
- The image is the engine's converged look at 60 fps, with no streaming hole or light still
  landing, which is what a showcase shows.

### Negative
- A take does not show the live engine's pacing: a dig's light lands in the frame it is dug,
  and a fast flight never outruns the streamer. A shot that must show the live pacing is a
  screen recording of a window (`scripts/record-screen.sh`), not a take, and is not repeatable.
- Wall time per frame is unbounded and unknown: every frame waits for its streaming and its
  light. A moving sun re-bakes the key light every frame.
- One more fly-through flag.

## Alternatives considered

### Alternative A: a separate render app or example

A `render` binary or an example like `clip`, driving the streamed world frame by frame. It
lost because the streamed frame (the streamer, the far field, the mirror's sync, the light
queue, the settle) lives in the fly-through's `Run`; the `clip` example has no streaming, and a
second app would copy that glue or wait for it to move into `svet-runtime` (the sequence's
"far step and the settle into `svet-runtime`" plan), which is not scheduled before the video.

### Alternative B: a live-paced take made deterministic by work counts

Replace every wall-time budget (the sync's milliseconds, the bake slice's, the workers'
free running) with a count of work per frame, so a take shows the live pacing and still
repeats. It lost because it changes the live frame's scheduling in four places to serve an
offline render, moves every golden that reads a streamed frame, and still could not match a
player's machine, whose pacing is its own.
