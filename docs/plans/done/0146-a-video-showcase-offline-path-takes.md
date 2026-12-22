# 0146: A video showcase: offline path takes

> **Status:** done, 2026-12-22
> **Created:** 2026-12-16
> **Milestone:** M7: Tooling in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0120 (accepted, this plan's); ADR-0054, ADR-0089
> **Runs:** after Plan 0145, Water 1 (`0034`), Night Sky 1 (`0037`) and Physics 1 (`0172`) on
> `main`; tools/showcase lane (`v0.100.0`). Phase 4 `ruins` takes run right after Plan 0185
> (canyon greenery) lands; Phases 4 and 6 take the GPU lock.
> **Readings** go in `docs/plans/logs/0146.md`.

## TL;DR

A narrated showcase of the engine's main features, about 312 s (~5 min): ten segments, each
a shot, its duration, what is on screen, the spoken lines and a caption, drafted in
[`docs/showcase-script.md`](../../showcase-script.md) from the tree's readings for the owner to
edit and speak. Scenery segments are takes: one new flag, `--take DIR`, renders a camera path
offline at 60 fps of path time with every frame's streaming and light settled (ADR-0120), the
same take from the same command, encoded by `scripts/record-clip.sh --input`. Segments that
need the live pacing or the HUD's rows (a dig's counts, the frame time, a replay's hash) are
window recordings with `scripts/record-screen.sh`, which gains `--audio` to keep the
device's output for the audio segment. Clips live in
`~/Work/svet-showcase/`. The first thing seen: a two-second ruins take as a 60 fps MP4, and the
same take again with the same residency on every frame. No depth of field or motion blur.

## Owner answers

The owner's answers, 2026-12-16; the plan and the script are written to them.

1. **The segments:** the owner's answer, 2026-12-16: the eight of the script's draft (the
   world, based on nature, light, edits as operations, determinism, entities, performance
   with the stat row and one Tracy still, the close on the castle) plus the editor's cameo
   (10 s, recorded; ready as Plan 0138 shipped it) and audio (20 s, a recording with the
   device's output kept), about 225 s; expanded ~38 % to 312 s (editor 20 s, audio 24 s,
   fuller scenery and mechanism beats) at Phase 3 review, 2026-12-22. Collision, the logic
   component, server and client, `.voxtext`, the goldens and the workflow are at most a line
   or a caption.
2. **Takes against recordings:** the owner's answer, 2026-12-16: mixed. Scenery as takes
   (ADR-0120); the dig, determinism, performance, loading, editor and audio segments as
   recordings.
3. **The render size:** the owner's answer, 2026-12-16: takes at 3840 x 2160 under
   `--profile rich` (FSR 2 at 2, internal 1920 x 1080), scaled to 1920 x 1080 by the encode;
   recordings at the window's 1920 x 1080.
4. **The woods' sun:** the owner's answer, 2026-12-16: fixed and low, `--sun 15,215`.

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
  cut keys), one benchmark path per scene, each checked to fly in air by `tests/cpu/path.rs`.
- **What is missing.** (1) A frame's work is paced by the machine: the streamer's workers,
  the sync's `--sync-ms` budget and the bake's millisecond slices decide what lands on which
  frame, so two headless path runs differ (ADR-0120's context; the backlog's "Renders on the
  RTX that differ run to run"). (2) No way to write every frame without listing each number,
  and the names do not match `record-clip.sh`'s. (3) The path time is summed from 1/60 s steps
  in `f32`, so frame `n`'s time drifts and the frame count of a path is not exact. (4) No
  shot paths: the benchmark paths are laid for frame-time readings, not for a picture.
  (5) No script: the figures a narration would speak sit across `docs/nfr.md`, the ADRs and
  the tests, each with its machine and commit, and some are stale or never read.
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
reschedules the live frame for an offline render) and screen recordings for every shot (not
repeatable); ADR-0120 has the long form. A segment that needs the HUD's rows or the live
pacing is a `record-screen.sh` recording. The script is a docs file the architect drafts and
the owner edits; every spoken figure cites a reading or is re-read before it is spoken.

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
- **What:** `--take DIR` with its refusals (`--headless`, `--path`, `--path-mode tour`, `--still-at`, `--still`, `--tester`, window), `--frames N`, `run.json` schema-3 `take` fields (`frames`, `wall_s`, `settle_steps`, `residency`), and seeding `AutoExposure` before `frame-00000.png` so settled headless frame 0 is never white.
- **Files touched:** `crates/svet-render/src/exposure.rs`,
  `crates/svet-render/src/frame/mod.rs`, `apps/flythrough/src/cli/mod.rs`,
  `apps/flythrough/src/cli/still.rs`, `apps/flythrough/src/cli/parse.rs`,
  `apps/flythrough/src/run/mod.rs`, `apps/flythrough/src/run/loading.rs`,
  `apps/flythrough/src/run/frame.rs`, `apps/flythrough/src/run/tour.rs`,
  `apps/flythrough/src/run/settle.rs`, `apps/flythrough/src/run/still.rs`,
  `apps/flythrough/src/path.rs`, `apps/flythrough/src/report.rs` (at `1,022 / 1,200` lines,
  `SCHEMA = 3`; split `apps/flythrough/src/report/take.rs` if needed, tests in
  `apps/flythrough/src/report/tests.rs`), `apps/flythrough/src/cli/tests/still.rs`,
  `apps/flythrough/tests/gpu_path.rs`, `docs/flythrough.md`, `docs/plans/logs/0146.md`.
- **Done when:**
  - CPU (gate, under 1 s): each refusal above names the flag it needs; `--take` sets
    `--settled-start`, `--settle-far` (when far field is on) and `--pre-roll-stepped`; the
    sampled time of frame 600 is exactly `10.0` and an 8.0 s path takes 481 frames (`0..=480`).
  - GPU, `gpu_path` (lavapipe, estimated 10 s, a guess: soak-marked if the first run reads
    over the soak line): `--take` on the showcase path with `--frames 6 --render 160x90`
    writes exactly `frame-00000.png` to `frame-00005.png`, `frame-00000.png` has adapted non-white mean luminance (`< 220 / 255`, matching `frame-00005.png` within `10 %`), `run.json`'s `take.frames` is 6
    and every `settle_steps` entry is at least 3 (`IDLE_STEPS`).
  - Reading on the RTX (exact bar): the two-second ruins take run twice at 1920 x 1080
    gives 121 PNGs each and equal `take.residency` arrays; `record-clip.sh --input DIR
    --format mp4 --fps 60` gives an MP4 that `ffprobe` counts 121 frames. Logged as
    readings: the wall time per frame, the two takes' per-frame cell share (`shoot-images`'
    measure), and the wall time of one second of the woods at `--sun 15,215`.

### Phase 2: the shot paths and the take entries
- **Owner skill:** dev
- **What:** Split `path.rs` (`819` lines) into `path/{mod,takes}.rs` with `TAKES` shot tables for the `v0.100.0` showcase (rippled `LIQUID` lake, grown woods at `--sun 15,215`, sunset stained-glass nave, starry night lake, crystals, ground-level hills spiders, `1 km` far-field castle), `take` entries in `shots.json` (`shoot-images.mjs --takes [--only ID]`, skipped by `check-images.mjs` and `--check`), and `record-screen.sh --audio`.
- **Files touched:** `apps/flythrough/src/path/mod.rs`, `apps/flythrough/src/path/takes.rs`,
  `apps/flythrough/tests/cpu/path.rs`, `docs/images/shots.json`,
  `scripts/check-images.mjs`, `scripts/shoot-images.mjs`,
  `scripts/shoot-images.test.mjs`, `scripts/record-screen.sh`, `scripts/record-clip.sh`,
  `docs/development.md`.
- **Done when:** `every_take_flies_in_air` (`apps/flythrough/tests/cpu/path.rs`, CPU gate,
  under 5 s) checks every `TAKES` key and quarter-second sample (`ruins-canyon`,
  `ruins-overlook`, `woods-edge`, `castle-nave`, `ruins-night`, `showcase-crystals`,
  `entities-hills`, `castle-close`) against its scene at `PATH_SEED` (`Outdoor`, `Woods` and
  `CastleSun` takes keep `--trees sparse` per `cli::parse::check_path`, while `--sun`,
  `--time`, `--moon-phase`, `--entities`, `--entities-walk` and `--model` vary freely);
  `every_scene_has_one_path` still counts `PATHS` (`7` scenes) alone;
  `check-images.mjs --self-test` passes while skipping `kind: "take"` entries;
  `shoot-images.test.mjs` asserts a take entry's derived commands (the fly-through's `--take`
  line and `record-clip.sh`'s `--input ... --format mp4 --fps 60 --width 1920 --crf 16`) and
  that default shoots, `--candidates` and `--check` skip it.
  `record-screen.sh --audio --dry-run` prints the recorder's `-a default_output` and an
  encode with `-c:a aac` (without `--audio`, `-an` as today).
  The cheap preview is documented, not built: a shot flown as `--path ID --path-mode tour`
  in a window, or its take at `--profile portable --render 640x360`.

### Phase 3: the owner's edit of the script
- **Owner skill:** human
- **What:** the owner edits `docs/showcase-script.md` (the architect's draft, committed with
  this plan): the segments kept, the spoken lines in his words, the captions. Each figure he
  keeps stays cited; a figure marked `owed` is read in Phase 4 before it is spoken.
- **Files touched:** `docs/showcase-script.md`.
- **Done when:** the script's table lists the final segments with their sources (take,
  recording, clip), and every spoken figure cites a reading or a Phase 4 row.

### Phase 4: the takes, recordings and owed figures
- **Owner skill:** dev
- **What:** Re-time `TAKES` key durations to Phase 3's 312 s script (shooting `ruins` takes
  right after Plan 0185 lands), render the takes on the RTX (3840 x 2160 `--profile rich`,
  encoded 1920 x 1080, 60 fps, crf 16), capture `.rig` clips (`record-clip.sh --fps 60`) and
  live window recordings (`record-screen.sh`), and read all `owed` figures.
- **Files touched:** `apps/flythrough/src/path/takes.rs`, `docs/images/shots.json`,
  `docs/plans/logs/0146.md`, `docs/showcase-script.md` (the owed figures only); the clips are
  outside the repo.
- **Done when:** `~/Work/svet-showcase/<date>/` holds one file per segment source, each take's
  frame count equal to its `run.json`'s `take.frames`, the audio recording with one AAC
  stream (`ffprobe`); no `owed` left in the script; the
  log's table per take: frames, wall time, settle steps p50 and max, PNG bytes at peak, the
  MP4's bytes and mean bitrate. A take that fails its settle is named with its frame.

### Phase 5: the owner's verdict
- **Owner skill:** human
- **What:** the owner watches each clip in `mpv` against the script, full screen. For a take
  to re-time, one fly-through window per world source flies its path as a tour, the shots'
  names and their `T` key in the window's text.
- **Files touched:** `docs/plans/logs/0146.md`.
- **Done when:** the log carries a verdict per clip (keep, re-time with the keys or poses the
  owner names, re-record, drop).

### Phase 6: the retakes
- **Owner skill:** dev
- **What:** the re-timed shots' keys changed and their takes rendered again, the re-records
  taken again, as in Phase 4; dropped shots' tables and entries removed.
- **Files touched:** `apps/flythrough/src/path/takes.rs`, `docs/images/shots.json`,
  `docs/plans/logs/0146.md`.
- **Done when:** the air test passes over the changed keys; the new clips meet Phase 4's
  counts; the log lists the final clips by segment with their durations. The owner records
  the narration and assembles the video in his own editor, outside this plan.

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
flythrough flags count rises by one (`169 -> 170`, within the `175` cap already holding Plan
0146's `+1` reservation in `scripts/budgets.json`; no cap edit). Disk, outside the repo:
frames at 3840 x 2160 are about 10 MB a PNG (a guess), about 17 GB for the 28 s opening take,
removed after its encode; Phase 4 reads the peak. The clips are tens of MB each (a guess, read
in Phase 4).

## Risks & open questions

- **Light settling time.** Every frame waits for its light; a moving sun re-bakes the key
  light every frame, so no take moves the sun (answer 4). Phase 1 reads the wall time per frame.
- **Streaming hitches.** A take cannot show one (it waits), but a far-field pool that fills
  stalls a settle: `--settle-far` then settles the rest and says `far unsettled`; the take
  logs it per frame and Phase 4 names it.
- **Determinism of a take.** Exact on the residency; the pixels carry the GPU's own
  run-to-run noise (the backlog's clip example departs in about a hundred pixels), read as the
  cell share, never a bar. The settle's wall-time stall bound (`SETTLE_STALL`, 30 s) can fail
  a slow frame under load: run takes alone under the lock.
- **VRAM at 3840 x 2160** on the 8 GB RTX: if the frame does not fit beside the far field,
  the takes fall back to 1920 x 1080 under `--profile rich`, an amendment.
- **What a viewer sees** in a take is the converged look, not the live pacing; the script's
  narration says so where it matters, and the live segments are recordings (ADR-0120).
- **A figure goes stale** between the script and the recording: Phase 4 re-reads every
  spoken figure at the recording's commit.

## What this plan does NOT do

- Depth of field and motion blur: the backlog's "Depth of field and motion blur, as a photo
  and trailer mode".
- The endless crystal cave (the backlog's entry): the crystals shot uses the showcase hall.
- The assembly, the voice, titles, music and transitions: the owner's video editor. Captions
  are written in the script, not burned in by a script. Audio beyond the audio segment's
  recording.
- A path file format or a keyframe editor: keys stay Rust tables (M7, the editor's rounds).
- Windows takes, or a take under `--tester`.

## What this removes

Nothing leaves: the take is a new output and replaces no mechanism. `--still-at` keeps the
README's stills and loops; the `clip` example keeps a rig's clip in a bounded world, which a
take does not draw; `record-screen.sh` makes the live segments' recordings.
Phase 1's temporary ruins entry leaves in Phase 2.

**Knob growth:** +1 flythrough flag (`--take`); `record-screen.sh --audio` is a script
option, which no cap counts; no settings row, `Lighting` or `AutoExposure`
field.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-19 | architect | 1–2 | Fold white frame-0 headless exposure seed before `frame-00000.png` and clean ground entity staging for the showcase entities segment (owner backlog sweep). |
| 2026-12-22 | architect | 1–2, 6 | Pre-lane drift refresh against post-`0037`/`0172` `main` (`5f1b604d`): drop `scripts/budgets.json` from Phase 1 (`169 -> 170/175`), direct `path/{mod,takes}.rs` split (`819/1,200` lines) and `report/take.rs` headroom (`1,022/1,200`, `SCHEMA = 3`), update `tests/cpu/path.rs` and `check-images.mjs` take skip, and refresh `docs/showcase-script.md` for `v0.100.0` visuals and `docs/nfr.md` standings. |
| 2026-12-22 | owner + architect | 3–4 | Expanded script ~38 % from ~225 s to 312 s and matched take durations; sequenced Phase 4 ruins takes right after Plan 0185 canyon greenery lands. |
| 2026-12-22 | owner | 4–6 | Dual 1080p60 + native 4K60 outputs for all takes and `.rig` clip; headless `seg3/4/5` clips (`headless-seg3-stream-load.mp4`, `headless-seg4-edits-physics.mp4`, `headless-seg5-side-by-side.mp4`) rendered into `~/Work/svet-showcase/2026-12-22/`; interactive real-time HUD, editor and audio captures (`seg7a/7b`, `seg8`, `seg9`) deferred to the owner's own OBS/editing pass alongside narration (`record-live-segments.sh` archived alongside clips; zero `owed` placeholders left in `docs/showcase-script.md`). |

## Implementation log

| phase | owner | state | commit |
|---|---|---|---|
| 1: the take, walking skeleton | dev | done | 4c8e9bec |
| 2: the shot paths and the take entries | dev | done | 89adac45 |
| 3: the owner's edit of the script | human | done | adfa0074 |
| 4: the takes, recordings and owed figures | dev | done | 325a84eb |
| 5: the owner's verdict | human | done | |
| 6: the retakes | dev | done | 4206ab3e |

### Notes

- Phase 4a deviations (same-crate fixes & owner updates, logged in `docs/plans/logs/0146.md`):
  - Fixed `apps/flythrough/src/run/settle.rs` step-1 `ShaderFades` retirement and `QUEUE_RECHECK` border-blocker settle guard when a 4K take crosses chunk boundaries.
  - Added `--walk` (straight-walk `Mover`), `--time`, and `--source ruins|castle` to `apps/flythrough/examples/clip.rs` (with `examples/shared/still.rs` and `examples/hero.rs` exhaustiveness; `+0` knob budget) per owner's request for a surface-walking `walker.rig` clip on a strictly level (`dz == 0`) floor (`castle` paved cypress avenue, `12:30` dappled sun).
  - Encoded both `1920x1080` (`<id>.mp4`) and native `3840x2160` (`<id>-4k.mp4`) 60 fps CRF 16 MP4s per owner's update; adjusted `RUINS_OVERLOOK` key 0 (clear Plan 0185 foreground pinyon), `ENTITIES_HILLS`, and `take-ruins-night` (`--time 00:00 --moon-phase 180`).
- Phase 6 retake & headless bonus clips (`docs/plans/logs/0146.md`):
  - Reshot `take-entities-hills` (`1080p60` + `4K60`, `841` frames) on a `Woods::Biomes` wildflower-glade convex hillcrest (`--entities 1`) with deterministic CPU clipping guard `entities_hills_spider_walks_unclipped` (`apps/flythrough/tests/cpu/path.rs`: `veg_clip = 0`, `body_clip = 0`, `max_leg_vz <= 12`).
  - Rendered headless `headless-seg3-stream-load.mp4`, `headless-seg4-edits-physics.mp4` (`Op::Detach` 416 + 101 voxel compound `Debris` bodies, `seg4-edits-physics.log` `0x8cb2701c9bf4adf2`), and `headless-seg5{a-replay-1,b-replay-2,-side-by-side}.mp4` (byte-identical logs and double `--replay` hash match); archived `record-live-segments.sh` to `~/Work/svet-showcase/2026-12-22/`.

### Close triggers

- Public API changed: none (`--take` is a flythrough CLI flag; `svet-render` untouched).
- Knob growth: `+1` flythrough flag (`--take`, `169 -> 170 / 175`); `+0` settings/lighting/exposure fields.
- Budget readings (Ryzen 9 5900HS + RTX 3080 Laptop Vulkan 615.78.08): `every_take_flies_in_air` `< 5 s`; Phase 1 repeatability `121/121` frames identical residency and `0.000000` cell share; all 9 `3840x2160` `Rich` takes settled (`0` far unsettled, peak raw PNG `10.76 GiB` on `take-woods-edge`, peak RSS `2867 MiB`); `seg4-edits-physics.log` double `--replay` bit-identical (`0x8cb2701c9bf4adf2`).
- Outstanding human phases: none (all 6 phases done; interactive `seg7/8/9` captures and narration/assembly are the owner's editing pass).
- Tip check: close gate verified across `2,377/2,377` workspace gate tests (`03ccbeb6` scoped `enter_pre_roll` look preset to stepped/settled runs so `svet-editor::gpu_editor::streamed_ruins_editor_settles_and_throttles_idle_redraws` passes), `6/6` `--sole`, `3/3` `gpu_path` soak, `21` doctests, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `cargo deny check`, and `node scripts/ci-cheap.mjs` (`22/22`).

## Followups
