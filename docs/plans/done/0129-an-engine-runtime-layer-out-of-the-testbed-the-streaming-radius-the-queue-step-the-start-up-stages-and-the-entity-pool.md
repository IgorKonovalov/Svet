# 0129: An engine runtime layer out of the testbed: the streaming radius, the queue's step, the start-up stages and the entity pool in `svet-runtime`

> **Status:** done (2026-12-05). Close review clean: the policy moved into `svet-runtime` with the radius fault fixed; the streaming scopes unmoved (loaded), the quiet start-up pair owed.
> **Created:** 2026-12-03, from the backlog's "An engine runtime layer out of the testbed"
> (`docs/reviews/2026-12-02-codebase-health.md` section 2; owner, 2026-12-02: a plan of its own),
> with "The mirror pressure's record term misleads", Plan 0044's leftover on `RadiusRule` as an
> engine type, and the fixed-step tick of "Work off the render thread".
> **Milestone:** cross-cutting (the first consumer's hand-off; `docs/roadmap.md`, "The first
> consumer's needs, mapped").
> **Related ADRs:** [ADR-0107](../../adrs/0107-the-engines-run-time-policy-lives-in-a-svet-runtime-crate-of-parts-the-game-calls-from-its-own-loop.md)
> (accepted at the close, with an Outcome), ADR-0106 (the world's write capability and change feed, drafted in
> parallel; this plan builds on it), [ADR-0059](../../adrs/0059-loading-runs-as-time-sliced-steps-on-the-apps-frame-loop-behind-an-engine-loading-frame.md)
> (start-up as steps), [ADR-0013](../../adrs/0013-mirror-reserves-its-vram-budget-up-front.md) (the
> mirror's pressure), [ADR-0089](../../adrs/0089-the-streamed-mirrors-sync-takes-a-6-ms-budget-a-frame-on-top-of-the-workers-slot-image.md)
> (the sync budget), ADR-0104 (the priority footprint, Plan 0124).
> **Runs:** where the owner placed it (2026-12-02, 2026-12-03): after Plan 0124, before Plan
> 0033's render half, and after ADR-0106 is accepted. Drafted on pre-0125 code (main
> `77d4f7f4`); names follow Plan 0125's post-merge forms (`svet_render::bake::*`, American
> identifiers, `world.voxel_size()`), and the streamer's handle follows ADR-0106 as accepted;
> `dev` notes any name either left elsewhere.

## TL;DR

The policy the fly-through runs every frame (how far to stream for the mirror's pressure, how
much of the light queue to step and when the view counts as drained, the start-up's stages and
their progress, how a full entity pool recovers) moves into a new crate, `svet-runtime`, as
parts a game calls from its own loop (ADR-0107). The fly-through becomes the first caller and
keeps its flags, printed lines and HUD; every headless hash and golden stays bit-identical. The
move fixes one fault on the way: the radius rule walks the streamed radius to its floor on
lavapipe because it reacts to a pressure term a smaller radius cannot lower. The first thing
seen: a unit test in `svet-runtime` where a mirror at 0.909 record pressure and 0.3 pool
pressure keeps its radius, and `cargo run -p svet-runtime --example streamed` stepping a
streamed world headless with the runtime's parts only.

## Context & problem

- **The code** (line counts on `77d4f7f4`): `apps/flythrough/src/streaming.rs` 531,
  `run/queue.rs` 1 016 (with `run/queue/lines.rs` 231 and `dig_lines.rs` 121, which are the
  testbed's prints), `run/loading.rs` 890 and `run/loading/pre_roll.rs` 311,
  `entities/pool.rs` 314. Plan 0125 moved `svet-render`'s root to the consumer's names; it did
  not move policy out of the app.
- **The fault** (backlog, Plan 0109's Ruling 8): `GpuWorld::pressure` is the larger of the pool
  term and the record term. On lavapipe the mirror reserves 63 550 records and the outdoor
  defaults hold 57 777 (0.909); `RadiusRule` drops `r_full` a chunk after 30 frames over 0.9, the
  record term does not fall (a demoted chunk keeps its record), and the radius walks from 16 to
  6 in 300 frames. The HUD paints a bounded level's full reservation as pressure for the same
  reason.
- **The tick:** the fly-through ticks the server once a rendered frame, so a consumer who copies
  the loop gets a tick rate that follows the frame rate.
- **The guide** (`docs/consumer-guide.md`) shows a loop with none of this policy; a consumer
  reading it gets a world that never lowers its radius and a start-up with no stages.

## Decision

ADR-0107: a `svet-runtime` crate over `svet-world` and `svet-render`, parts not a loop. Each
part keeps the fly-through's behaviour byte for byte except the one fault fixed in Phase 1,
which is disclosed. What stays in the app: flags, printed lines, HUD rows, the scenes, the
keys, the reports. Rejected (in the ADR): modules in `svet-render`, an `Engine` object that owns
the loop, and leaving the policy documented in the app.

## Architecture diagram

```mermaid
flowchart LR
    subgraph game[the game or apps/flythrough]
      loop[its own frame loop]
    end
    subgraph runtime[svet-runtime]
      st[streaming: RadiusRule, Deferrals]
      li[light: QueueStep, Drain]
      su[startup: Stages, Progress]
      en[entities: PoolRecovery]
      tk[tick: FixedStep]
    end
    subgraph world[svet-world]
      streamer[streamer handle]
    end
    subgraph render[svet-render]
      mirror[GpuWorld]
      frame[Frame, live queue, PreRoll]
    end
    loop --> st & li & su & en & tk
    st --> streamer
    st -.reads.-> mirror
    li --> frame
    su --> frame
    en --> frame
```

## Implementation phases

### Phase 1: the crate and the streaming radius (walking skeleton)
- **Owner skill:** dev
- **What:** `crates/svet-runtime` (workspace member, exact pins, `cargo deny` clean) with
  `streaming::{RadiusRule, Deferrals, PressureTerms}` moved from `apps/flythrough/src/streaming.rs`;
  the fly-through calls them. The fix: the rule lowers `r_full` only for the pool term (the one
  a smaller radius lowers) or when the record term is over its threshold and the reservation
  does not cover the window at the smaller radius; the HUD's pressure row shows the two terms
  apart on a bounded level.
- **Files touched:** new `crates/svet-runtime/{Cargo.toml,src/lib.rs,src/streaming.rs}`,
  `Cargo.toml` (members, `[workspace.dependencies]`), `apps/flythrough/Cargo.toml`,
  `apps/flythrough/src/streaming.rs`, `apps/flythrough/src/hud/*` (the row),
  `scripts/check-surface.mjs` (the new crate's pins), `scripts/check-determinism.mjs` (the
  crate is not deterministic: listed as such), `CLAUDE.md`'s map (the new crate).
- **Done when:**
  - `a_record_term_a_smaller_radius_cannot_lower_keeps_the_radius` (CPU, under 1 s): terms
    (pool 0.3, record 0.909) for 300 frames leave `r_full` where it started; terms (pool 0.95,
    record 0.5) for 30 frames lower it by one, as today.
  - The headless outdoor on lavapipe for 300 frames after full residency keeps `r_full` at its
    start (`gpu_streaming` in `apps/flythrough/tests/`, a reading if it runs over 10 s; then a
    soak mark and the CPU test is the gate's claim).
  - `apps/flythrough/tests/determinism.rs`'s vectors and every flythrough golden unchanged.

### Phase 2: the live queue's step and drain
- **Owner skill:** dev
- **What:** `light::{QueueStep, Drain}`: the per-frame step (`Run::step_bake_queue`'s decision:
  how much to step, the pre-roll's sample and time limits, the drain's begin and end), returned
  as a `StepOutcome` the app prints from. The prints (`print_queue_line`, `print_slice_line`,
  `bake_lists_line`, the dig lines) stay in `apps/flythrough/src/run/queue/`.
- **Files touched:** new `crates/svet-runtime/src/light.rs`, `apps/flythrough/src/run/queue.rs`,
  `apps/flythrough/src/run/queue/*.rs`.
- **Done when:** a CPU test drives `QueueStep` with a scripted sequence of `QueueStats` and
  asserts the drain's begin and end frames against the fly-through's current rule (the frames
  pinned from today's code before the move); the `queue fed:` and `drain` lines of a headless
  cave run are byte-identical before and after (a log diff in the readings log).

### Phase 3: the start-up stages
- **Owner skill:** dev
- **What:** `startup::{Stages, Stage, Progress}`: the stage order, their weights, the pre-roll's
  limits (`PRE_ROLL_CAP_MS`, the coarse box) and the progress the loading frame shows; the
  pipeline build on a worker stays a part (`startup::Build`) the game may skip. The scene title,
  the flags and the banner stay in the app.
- **Files touched:** new `crates/svet-runtime/src/startup.rs`, `apps/flythrough/src/run/loading.rs`,
  `apps/flythrough/src/run/loading/pre_roll.rs`.
- **Done when:** a CPU test steps `Stages` through a scripted level and a scripted streamed
  start and asserts the stage sequence and the progress at each step; `gpu_loading`'s tests pass
  unchanged (about 8 s each on lavapipe).

### Phase 4: the entity pool's recovery
- **Owner skill:** dev
- **What:** `entities::{ModelPool, sync_models}` from `entities/pool.rs` (the free, retry and
  reset path of a full or fragmented pool) over `svet-render`'s pool, with no `internals` path
  in the trait (Plan 0125's surface rule).
- **Files touched:** new `crates/svet-runtime/src/entities.rs`, `apps/flythrough/src/entities/pool.rs`.
- **Done when:** the pool's existing CPU tests move with it and pass; `gpu_entities` passes
  unchanged.

### Phase 5: a fixed-step tick, the example and the guide
- **Owner skill:** dev
- **What:** `tick::FixedStep` (an accumulator of frame time that yields whole ticks at a set
  rate, capped per frame); the fly-through ticks its server through it at 60 Hz (a disclosed
  behaviour change: the tick no longer follows the frame rate). A compiled example,
  `crates/svet-runtime/examples/streamed.rs`, steps a streamed world headless with the
  runtime's parts only; `docs/consumer-guide.md` gains "The runtime's parts" with that loop.
- **Files touched:** new `crates/svet-runtime/src/tick.rs`, `crates/svet-runtime/examples/streamed.rs`,
  `apps/flythrough/src/run/mod.rs`, `docs/consumer-guide.md`, `scripts/check-guide-examples.mjs`
  (if the guide quotes the example), `CHANGELOG.md`.
- **Done when:** `FixedStep` at 60 Hz fed frames of 7, 16 and 40 ms yields 0 or 1, 1, and 2 or
  3 ticks with the remainder carried (a CPU test of a pinned 100-frame sequence: 100 frames of
  16 600 us give 99 ticks at a period of 16 666 us, the remainder carried exactly);
  `gpu_runtime_example` runs the example on lavapipe and asserts the camera's chunk is resident
  and lit at its end (under 10 s or a soak mark with a CPU twin); the replay and DST vectors
  unchanged (the server's ticks are its own; only the fly-through's driving changes).

## Data shapes

```rust
// illustrative
pub struct PressureTerms { pub pool: f32, pub record: f32 }
pub struct RadiusRule { /* thresholds, streaks, floor */ }
impl RadiusRule {
    pub fn step(&mut self, terms: PressureTerms, r_full: i32) -> RadiusChange; // Keep, Lower, Raise
}
pub struct FixedStep { rate_hz: u32, carry_us: u64, max_ticks: u32 }
impl FixedStep { pub fn advance(&mut self, frame_us: u64) -> u32 }
```

## Budgets

No figure moves by design: the streaming CPU line (`docs/nfr.md` section 2, 1.0 ms p50, over on
record) and the start-up line (section 7, 3 s) are read before and after on the RTX, quiet, from
the profiler dump's `streaming` and `loading` scopes, and must not rise by more than their
run-to-run spread. The lavapipe radius fix changes what headless lavapipe runs render after
300 frames (more chunks resident), which no golden reads today (checked in Phase 1).

## Risks & open questions

- **ADR-0106 decides the streamer's handle.** If it keeps `&self` writers, `RadiusRule` drives
  the streamer as today; if it brings a `WorldWriter`, the runtime holds it. Phase 1 waits for
  its acceptance.
- **Bit-identical behaviour across a move this wide:** each phase's log diff of a headless run
  is the check; any changed line is a finding, not a tolerance.
- **The fixed step changes the testbed's feel at low frame rates** (two or three ticks a frame
  at 25 fps); the cap per frame bounds a spiral.
- **Surface growth:** every public item of the new crate is pinned by `check-surface.mjs` from
  Phase 1.

## What this plan does NOT do

- A job system or a shared worker pattern (the backlog's "Work off the render thread": not
  before a second dedicated thread).
- The tick, the logic and the movers on a thread of their own.
- The bake thread's feed or the queue's order (the backlog's perf entries).
- The seeded world generators in `apps/` (cave, outdoor, trees, castle): content, the
  consumer's.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-05 | orchestrator (owner's merge-on-recommended rule) | 2 | Note 7, option (a): the `queue fed:` and drain lines of the outdoor and cave runs match in form and order before and after, not byte for byte; their counts follow wall time, and two runs of the unchanged binary differ more than before against after. Owner may change. |

## Implementation log

> Written by `dev`. Readings and resume notes go to [`docs/plans/logs/0129.md`](../logs/0129.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: the crate and the streaming radius | dev | done; deviations in Notes 1-4 | bb2a3a49 |
| 2: the live queue's step and drain | dev | done; deviations in Notes 5-7 | 0b1f0865 |
| 3: the start-up stages | dev | done; deviations in Notes 8-9 | 3a43ffae |
| 4: the entity pool's recovery | dev | done; deviations in Notes 10-11 | 59e797ba |
| 5: a fixed-step tick, the example, the guide | dev | done; deviations in Notes 12-13 | committed with this row |

### Notes

1. Phase 1, the rule's record clause as built: a frame counts toward the fall on the record
   term when it is over 0.9, the reservation holds fewer records than the current radius's
   ball (`chunks_in_ball(max(r_lod, r_full) + h)`), and the ball a chunk smaller is smaller.
   The plan's "does not cover the window at the smaller radius" is read as "a smaller radius
   lowers the records the reservation lacks". `RadiusRule::new` takes the `stream::Residency`
   (not the radius alone) and `PressureTerms` carries `reserved_records`.
2. Phase 1, outside `Files touched`: the callers of the moved names (`run/frame.rs`,
   `run/pilot.rs`, `run/hud_feed.rs`, `run/dump_black.rs`, `run/queue.rs`,
   `run/loading/pre_roll.rs`, `setup.rs`, `scene.rs`'s `PRESSURE_LOW` now a re-export, two
   test literals in `run/tests.rs` and `run/hud_live_tests.rs`), `scripts/budgets.json` (the
   new crate's budget, which `check-budgets.mjs` requires) and the new soak test
   `apps/flythrough/tests/gpu_streaming.rs`.
3. Phase 1, the HUD's pressure row shows the two terms on both rows (streamed and bounded):
   `mirror pressure P (units U, records R) of B B[, r_full r of max]`.
4. Phase 1, `CLAUDE.md`'s map is not in the worktree (the harness repo under `.claude/`): the
   map's `svet-runtime` row is owed there.
5. Phase 2, the part's shape: `light::QueueStep` holds the interval and the drain;
   `begin(now_ms, drain_s)` returns `StepBegin` (the interval, whether the drain began) and
   `end(stats, now_ms)` returns `StepOutcome` (the drain's end); `light::queue_view` builds the
   step's `QueueView` (a streamed world's resident set, hold and radii), which the pre-roll's
   step uses too (`run/loading/pre_roll.rs`, outside `Files touched`). The drain's begin
   and the interval read one clock reading where the fly-through read two in a row. The
   constants `PRE_ROLL_SAMPLES`, `COARSE_PRE_ROLL_MS`, `PRE_ROLL_DRAIN_MS` and `drain_idle`
   move with it and the fly-through re-exports them (`run/settle.rs`, `run/loading.rs` read
   them). `run/frame.rs` and `run/hud_feed.rs` read the drain through `QueueStep`.
6. Phase 2, the CPU test's frames are pinned by hand from the fly-through's rule
   (`Run::drain_begin`, `Run::drain_check` at bb2a3a49), not by running that code; the log
   diff of the headless run follows in the readings log.
7. Phase 2, done-when not met as written: the `queue fed:` and `drain` lines of a headless run
   are not byte-identical before and after. Their counts follow wall time (the drain ends at
   its seconds; on a loaded lavapipe each run bakes a different amount), so two runs of one
   binary differ too; the lines and their forms match (readings log, Phase 2).
8. Phase 3, the part's shape: `startup::Stage` is the weighted stage (name, weight),
   `startup::Stages` wraps `svet_render::loading::LoadProgress` with `set_coarse` (the coarse
   pass's count), `startup::Progress` is the stage and fraction, `near_chunks` and `NEAR_D2`
   (the start's near residency) and `pre_roll_limits(stepped, coarse)` with `PRE_ROLL_CAP_MS`
   move in; `startup::Build<T>` is the worker (spawn, units, finished, join) and the
   fly-through keeps its wall-clock wait and stage time around it. The fly-through's `Stage`
   enum (the stepping state with its payloads) and the settle's unweighted name stay in the
   app. `streaming.rs` loses `NEAR_D2`; `cli/tests/outdoor.rs` reads `Stages::list`.
9. Phase 3 commit also widens Phase 1's soak test from 1200 to 2400 frames (readings log).
10. Phase 4, the part's shape: `entities::{ModelPool, MirrorPool, ModelSet, sync_models,
    upload_or_free_stale, fragmented, Synced}`. `sync_models` is generic over the game's
    `ModelSet` (its passes, its stale models, its handles forgotten on a reset) and returns
    `Synced` (reset, the refusal that stood, the pool's bytes); the fly-through implements
    `ModelSet` for `Walkers` and keeps its banner words and the refused entry's removal. The
    pool's existing CPU tests stay in the fly-through (`entities/placed.rs`, `tests/viewer.rs`:
    they read `Walkers`) and run through the runtime's path; the runtime gets its own tests
    with a refusing pool and a scripted set. The test-only `ModelPool` impl on `internals::
    VolumePool` becomes a test newtype, `Bookkeeping` (the trait is now foreign to the app).
    `svet-runtime` gains `svet-entity` as a dependency.
11. Phase 4 follow-up: the module is `svet_runtime::entity_pool`, not `entities`:
    `check-surface.mjs` refuses a root name shared with `svet_render::entities`.
    `scripts/test-changed.test.mjs`'s svet-sim dependents list gains `svet-runtime`.
12. Phase 5, the guide does not quote `examples/streamed.rs`: it holds 82 lines of consumer
    code against `check-guide-examples.mjs`'s cap of 60 for a quote (and the script's test holds
    every quote to its `EXAMPLES` list). "The runtime's parts" names the file and walks its
    frame in prose; the test runs it. Owner's pick: (a) leave it so (recommended: no gate
    moves), or (b) a cap of 85 for this example and the quote. Taken at the close (2026-12-05):
    (a), on the recommendation; the owner may change it. The example uses `streaming`,
    `light` and `tick`; `startup::Stages` and `entity_pool` are in the section's prose. The
    example's 93 lines take the crate's code-lines count to 633, so `budgets.json`'s cap for
    `svet-runtime` reads 633 (dated, owner to confirm).
13. Phase 5, outside `Files touched`: the call site is `run/frame.rs` (`prepare_frame`) and
    the tick loop `run/edit.rs` (`Run::tick`), with the `FixedStep` on `Run` (`run/mod.rs`,
    `app.rs`, `test_support.rs`); the test `crates/svet-runtime/tests/gpu_runtime_example.rs`
    and the crate's dev-dependency on `svet-render`'s `test-support`. The example sets the
    mirror's light radius to 1 and polls the device each frame (readings log, Phase 5).

### Close triggers

Close review 2026-12-05 (fresh session) on the merge with main `213c640a`: gate tier, CI's
clippy line and `ci-cheap.mjs` in the readings log, "Close review". Net code +451 lines
(`apps/flythrough` -182, `svet-runtime` +633 with the 93-line example), tests +515, no flag,
settings row or WGSL line added. The 540 cap owner-confirmed; 633 owner to confirm.

## Followups

- ADR-0107 accepted with an Outcome.
- `docs/backlog.md`, "Plan 0129's leftovers": the quiet RTX start-up pair, `MirrorPool::queue`.
- Unpicked arms for the next close here: none added.
