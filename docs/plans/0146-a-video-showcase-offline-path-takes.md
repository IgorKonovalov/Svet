# 0146: A video showcase: offline path takes

> **Status:** draft 2026-12-16
> **Created:** 2026-12-16
> **Milestone:** M7: Tooling in [`docs/roadmap.md`](../roadmap.md)
> **Related ADRs:** ADR-0120 (proposed, this plan's); ADR-0054, ADR-0089
> **Runs:** after Plan 0145 (stable light while the world loads) merges; the takes are rendered
> on its light. Tools lane; Phases 3 and 5 take the GPU lock.
> **Readings** go in `docs/plans/logs/0146.md`.

## TL;DR

A showcase video of 60 to 90 s, cut from four to six camera paths rendered offline. One new
flag, `--take DIR`, turns the fly-through's headless path run into a take: frame `n` is the
path at `n / 60` s, every frame waits until its streaming and light have settled (ADR-0120),
and every frame is written as a PNG that `scripts/record-clip.sh --input` encodes to MP4. The
same command gives the same take. The shots are new keyframed paths beside the benchmark ones,
listed as `take` entries in `docs/images/shots.json`; the clips live outside the repo, in
`~/Work/svet-showcase/`. The first thing seen: a two-second take of the ruins as a 60 fps MP4,
and the same take again with the same residency on every frame. No depth of field or motion
blur (the backlog's entry stays there).

## Owner questions

Recommended option first in each; the draft is written to the recommendations.

1. **The first cut's shots** (each a new path through an existing scene).
   - a. Five shots, about 72 s: the ruins' canyon down to the lake (18 s); the ruins'
     overlook, a slow rise to the far field's horizon (12 s); the woods' grove edge under a
     low fixed sun (15 s); the hills' fortress, the processional way up to the church's west
     front and into the nave (15 s); the showcase hall's crystal clusters in their seven hues
     (12 s). **Recommended.**
   - b. The five of (a) and a sixth, a dig in the cave with the headlamp (8 s), about 80 s.
   - c. Three longer shots (the ruins, the fortress, the crystals), about 60 s.
2. **What a frame shows.**
   - a. Every frame settled (ADR-0120): repeatable, the converged look, slow to render; a
     dig's light lands in its own frame. **Recommended.**
   - b. The live pacing: each shot screen-recorded from a window with
     `scripts/record-screen.sh`, as a player sees it; one try per take, not repeatable, no
     new flag.
3. **The render size.**
   - a. Rendered at 3840 x 2160 under `--profile rich` (FSR 2 at 2, internal 1920 x 1080),
     scaled to 1920 x 1080 by the encode: supersampled, the most stable image.
     **Recommended.**
   - b. Rendered at 1920 x 1080 under `--profile rich`, as the window draws it.
   - c. Delivered at 3840 x 2160.
4. **The woods' sun.**
   - a. Fixed and low (`--sun 15,215`), the shot's light still. **Recommended.**
   - b. A sweep from 07:00 to 10:00 over the shot (`--day-cycle`, a short `--day-length`):
     the key light re-bakes every frame, wall time unknown until Phase 1's reading.

## Context & problem

- **What exists.** A headless `--path NAME` run steps the path, the server tick, the exposure
  and the lights by 1/60 s a frame (`run/tour.rs`, `run/frame.rs`, `run/edit.rs`) with the
  bake thread off (lockstep). `--still-at F,..` writes listed frames as PNGs named
  `<scene>-<F>.png`. `--settled-start` and `--settle-far` settle before frame 0 by state.
  `--pre-roll-stepped` ends the pre-roll by chunks. `scripts/record-clip.sh --input DIR`
  encodes `frame-%05d.png` to H.264 MP4 (yuv420p, faststart, `--crf`, `--width`, `--fps`);
  `scripts/record-screen.sh` records a window. `scripts/shoot-images.mjs` derives renders from
  `docs/images/shots.json` and holds the GPU lock per batch. Paths are Rust key tables in
  `apps/flythrough/src/path.rs` (centripetal Catmull-Rom eye, monotone cubic yaw and pitch,
  cut keys), one benchmark path per scene, each checked to fly in air by `tests/path.rs`.
- **What is missing.** (1) A frame's work is paced by the machine: the streamer's workers,
  the sync's `--sync-ms` budget and the bake's millisecond slices decide what lands on which
  frame, so two headless path runs differ (ADR-0120's context; the backlog's "Renders on the
  RTX that differ run to run"). (2) No way to write every frame without listing each number,
  and the names do not match `record-clip.sh`'s. (3) The path time is summed from 1/60 s steps
  in `f32`, so frame `n`'s time drifts and the frame count of a path is not exact. (4) No
  shot paths: the benchmark paths are laid for frame-time readings, not for a picture.
- **The consumer** needs nothing here; this is the engine's own showcase (`project-context.md`
  is not touched). No `docs/nfr.md` figure moves.

## Decision

`--take DIR` (headless, needs `--path`, bench mode) implies `--settled-start`, `--settle-far`
under the far field, and `--pre-roll-stepped`; frame `n` samples the path at exactly `n / 60` s,
`n` from 0 to `60 x duration` inclusive; before drawing frame `n` the run moves the camera to
that pose and runs the settle's loop until its end state; it writes `DIR/frame-<n:05>.png`
and a `take` object in `run.json`. Shots are new `CameraPath` tables in a second list,
`TAKES`, which `--path` also names, and `take` entries in `docs/images/shots.json` that
`scripts/shoot-images.mjs --takes` renders and encodes. We rejected a separate render app
(the streamed frame lives in `Run`), a live pacing made deterministic by work counts (it
reschedules the live frame for an offline render) and screen recordings as the default (not
repeatable); ADR-0120 has the long form.

```mermaid
flowchart LR
    subgraph flythrough
        P[TAKES path] --> S[frame n: pose at n/60 s]
        S --> T[settle loop until residency full, queue idle]
        T --> D[draw, write frame-n.png]
        D --> S
    end
    subgraph scripts
        M[shots.json take entry] --> R[shoot-images.mjs --takes]
        R --> F[flythrough --headless --take]
        R --> E[record-clip.sh --input, MP4]
    end
    E --> O["~/Work/svet-showcase/DATE/ID.mp4"]
```

## Implementation phases

### Phase 1: the take, walking skeleton
- **Owner skill:** dev
- **What:** `--take DIR` as the Decision says, with its refusals (no `--headless`, no
  `--path`, `--path-mode tour`, `--still-at`, a window); `--frames N` cuts a take short.
  `run.json` gains `take`: `frames`, `wall_s`, `settle_steps` per frame, `residency` (a hash
  of the resident chunk and clip-chunk set per frame). A temporary two-second `TAKES` entry
  through the ruins proves it; Phase 2 replaces it.
- **Files touched:** `apps/flythrough/src/cli/still.rs`, `apps/flythrough/src/cli/flags.rs`,
  `apps/flythrough/src/run/tour.rs`, `apps/flythrough/src/run/settle.rs`,
  `apps/flythrough/src/run/still.rs`, `apps/flythrough/src/path.rs`,
  `apps/flythrough/src/report.rs`, `apps/flythrough/src/cli/tests/still.rs`,
  `apps/flythrough/tests/gpu_path.rs`, `docs/flythrough.md`, `scripts/budgets.json`,
  `docs/plans/logs/0146.md`.
- **Done when:**
  - CPU (gate, under 1 s): each refusal above names the flag it needs; `--take` sets
    `--settled-start` and `--pre-roll-stepped`; the sampled time of frame 600 is exactly
    `10.0` and an 8.0 s path takes 481 frames (`0..=480`).
  - GPU, `gpu_path` (lavapipe, estimated 10 s, a guess: soak-marked if the first run reads
    over the soak line): `--take` on the showcase path with `--frames 6 --render 160x90`
    writes exactly `frame-00000.png` to `frame-00005.png`, `run.json`'s `take.frames` is 6
    and every `settle_steps` entry is at least 3 (`IDLE_STEPS`).
  - Reading on the RTX (exact bar): the two-second ruins take run twice at 1920 x 1080
    gives 121 PNGs each and equal `take.residency` arrays; `record-clip.sh --input DIR
    --format mp4 --fps 60` gives an MP4 that `ffprobe` counts 121 frames. Logged as
    readings: the wall time per frame, the two takes' per-frame cell share (`shoot-images`'
    measure), and one second of the woods under `--day-cycle --day-length 120` (question 4).

### Phase 2: the shot paths and the take entries
- **Owner skill:** dev
- **What:** the picked shots (question 1) as `TAKES` tables, keys read from `--eye` stills,
  holds as repeated keys, the scene's flags plus the shot's (`--sun`, `--lamp`); each a `take`
  entry in `docs/images/shots.json` (flags, size, `--profile`, crf); `shoot-images.mjs
  --takes [--only ID]` renders under one lock hold a take, encodes to the clips folder and
  removes the frames once the MP4 is written (`--keep` keeps them). `--check` and the default run
  skip takes.
- **Files touched:** `apps/flythrough/src/path.rs` (or `path/takes.rs`),
  `apps/flythrough/tests/path.rs`, `docs/images/shots.json`, `scripts/shoot-images.mjs`,
  `scripts/shoot-images.test.mjs`, `docs/development.md`.
- **Done when:** `every_take_flies_in_air` (CPU, gate, under 5 s) checks every `TAKES` key and
  quarter-second sample against its scene at `PATH_SEED`, as the benchmark paths' tests do;
  `every_scene_has_one_path` still counts `PATHS` alone; `shoot-images.test.mjs` asserts a
  take entry's derived commands (the fly-through's `--take` line and `record-clip.sh`'s
  `--input ... --format mp4 --fps 60 --width 1920 --crf 16`) and that `--check` skips it.
  The cheap preview is documented, not built: a shot flown as `--path ID --path-mode tour`
  in a window, or its take at `--profile portable --render 640x360`.

### Phase 3: the first cut, rendered
- **Owner skill:** dev
- **What:** every picked take rendered on the RTX under the GPU lock (one take per hold), at
  question 3's size, encoded at 60 fps, crf 16, preset slow, 1920 x 1080; the takes joined
  in the shot list's order by ffmpeg's concat demuxer with no re-encode into `cut.mp4`.
- **Files touched:** `docs/plans/logs/0146.md` (the clips are outside the repo).
- **Done when:** `~/Work/svet-showcase/<date>/` holds one MP4 per take and `cut.mp4`, each
  frame count equal to its `run.json`'s `take.frames`, the cut's duration their sum within
  one frame; the log's table per take: frames, wall time, settle steps p50 and max, PNG bytes
  at peak, the MP4's bytes and mean bitrate. A take that fails its settle (`settle: failed`)
  is named with its frame, not retried silently.

### Phase 4: the owner's verdict on the takes
- **Owner skill:** human
- **What:** the owner watches `cut.mp4` and each take in `mpv`, full screen. For a shot to
  re-time, one fly-through window per world source (ruins, outdoor, showcase) flies its
  path as a tour, the shots' names and their `T` key in the window's text.
- **Files touched:** `docs/plans/logs/0146.md`.
- **Done when:** the log carries a verdict per take (keep, re-time with the keys or poses the
  owner names, drop) and the cut's order.

### Phase 5: the retakes and the cut
- **Owner skill:** dev
- **What:** the re-timed shots' keys changed, their takes and the cut rendered again as in
  Phase 3; dropped shots' tables and entries removed.
- **Files touched:** `apps/flythrough/src/path.rs`, `docs/images/shots.json`,
  `docs/plans/logs/0146.md`.
- **Done when:** the air test passes over the changed keys; the new MP4s and `cut.mp4` meet
  Phase 3's counts; the log names the final cut's file, duration and bytes.

## Data shapes

```rust
// illustrative: run.json schema 3 gains
pub struct TakeLine {
    pub frames: u32,
    pub wall_s: f64,
    pub settle_steps: Vec<u32>, // per frame
    pub residency: Vec<String>, // per frame, u64 hex of the sorted resident set
}
```

A `take` entry in `shots.json`: `kind: "take"`, `source: "flythrough"`, `flags` (with `--path`
and the size), `crf`, `width`, `note`; its file `~/Work/svet-showcase/<date>/<id>.mp4`.

## Budgets

No `docs/nfr.md` figure moves: `--take` is off by default and touches no live frame path. The
flythrough flags cap rises by one (the knob-growth line). Disk, outside the repo: frames at
3840 x 2160 are about 10 MB a PNG (a guess), about 9 GB for a 15 s take, removed after its
encode; Phase 3 reads the peak. The clips are tens of MB each (a guess, read in Phase 3).

## Risks & open questions

- **Light settling time.** Every frame waits for its light; a moving sun re-bakes the key
  light every frame. Phase 1 reads the wall time per frame; question 4's sweep waits on it.
- **Streaming hitches.** A take cannot show one (it waits), but a far-field pool that fills
  stalls a settle: `--settle-far` then settles the rest and says `far unsettled`; the take
  logs it per frame and Phase 3 names it.
- **Determinism of a take.** Exact on the residency; the pixels carry the GPU's own
  run-to-run noise (the backlog's clip example departs in about a hundred pixels), read as the
  cell share, never a bar. The settle's wall-time stall bound (`SETTLE_STALL`, 30 s) can fail
  a slow frame under load: run takes alone under the lock.
- **VRAM at 3840 x 2160** on the 8 GB RTX: if the frame does not fit beside the far field,
  question 3 falls back to (b).
- **What a viewer sees** is the converged look, not the live pacing; the cut's caption says
  "rendered offline from the real-time renderer" (ADR-0120's negative).

## What this plan does NOT do

- Depth of field and motion blur: the backlog's "Depth of field and motion blur, as a photo
  and trailer mode".
- The endless crystal cave (the backlog's entry): the crystals shot uses the showcase hall.
- Titles, music, transitions or the engine's audio: the cut is a concat; an editor adds them.
- A path file format or a keyframe editor: keys stay Rust tables (M7, the editor's rounds).
- Windows takes, or a take under `--tester`.

## What this removes

Nothing leaves: the take is a new output and replaces no mechanism. `--still-at` keeps the
README's stills and loops; the `clip` example keeps a rig's clip in a bounded world, which a
take does not draw; `record-screen.sh` keeps the live recordings question 2(b) would use.
Phase 1's temporary ruins entry leaves in Phase 2.

**Knob growth:** +1 flythrough flag (`--take`); no settings row, `Lighting` or `AutoExposure`
field.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state | commit |
|---|---|---|---|
| 1: the take, walking skeleton | dev | not started | |
| 2: the shot paths and the take entries | dev | not started | |
| 3: the first cut, rendered | dev | not started | |
| 4: the owner's verdict on the takes | human | not started | |
| 5: the retakes and the cut | dev | not started | |

### Notes

### Close triggers

## Followups
