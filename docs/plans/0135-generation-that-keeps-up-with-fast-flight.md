# 0135: Generation that keeps up with fast flight

> **Status:** in-progress
> **Created:** 2026-12-05
> **Milestone:** cross-cutting (streaming); found on M10's outdoor hills
> **Related ADRs:** ADR-0111 (proposed), ADR-0003, ADR-0104, ADR-0089
> **Runs:** after Plan 0132 merges, on its own lane beside Plan 0129; it does not move Plan 0033
> **Source:** the owner's window of 2026-12-05 (Plan 0132 Phase 8; "go recommended", no interview)
> **Readings** go in `docs/plans/logs/0135.md`.

## TL;DR

At 30 m/s over the outdoor hills the land stops arriving fast enough: the streamer's queue waits
on its workers, the full ball settles short and the LOD shell never loads. Nothing between the
world and the screen is at fault (the change feed and the mirror keep up). This plan measures
first (workers 4, 8 and 12, no code change), then cuts where the reading points: the cost of a
generation or the wait in front of it, and the second generation a chunk pays when it is
promoted (ADR-0111). It ends on the owner's window at 30 m/s. **It promises the full ball
(about 100 m) at 30 m/s; the shell beyond it fills as the supply allows**, because the shell's
cheap path belongs to Plan 0033 (owner question 1).

**Guard for Plan 0033 (2026-12-05).** This plan is placed beside Plan 0129, not before Plan
0033. Brief 0 still starts when Plan 0132 merges and the later render briefs still follow Plan
0129; no date of 0033 moves. On the perf lock this plan's readings yield to brief 0's runs.

## Context & problem

The window and the code reading are in `docs/plans/logs/0132.md`, "Phase 8: the window and the
architect's reading" (RTX 3080 Laptop box, `--profile high`, loaded). In short:

- **The queue waits.** `queued` 34 145 to 42 781 at `--glide 300`, `in flight` within about 270
  of it, against a window of 17 077 full and 40 700 LOD chunks. Resident: 10 639 to 17 594
  full, 4 186 to 7 985 LOD.
- **Demand, by arithmetic:** up to 3 770 full loads and 8 480 LOD loads a second, about 12 250
  generations. **Supply, read:** about 2 700 full loads a second from 8 workers with the frame
  running, about 3 700 in the pre-roll.
- **By the code** (`crates/svet-world/src/stream/`): every full load sorts before every LOD
  load (`residency.rs`, `Key`); an LOD-only load is a whole generation, mipped and dropped
  (`workers.rs`, `load_lod`), and the chunk is generated again at promotion (`load_full`).
- **Unread:** whether the workers are CPU-bound or wait on each other. The 8 workers share 16
  logical CPUs with 6 listers, the render thread and the bake thread
  (`svet-render` `threads.rs`, `ThreadPlan`).

It serves the consumer's streaming requirement (`project-context.md`) and `docs/nfr.md` section
5, which states a line at 10 m/s only. Budgets are below.

## Decision

Measure, then cut the supply side where the reading puts the cost, then remove the second
generation, and leave the shell's shape alone.

- **Phase 2 has two written arms and runs one.** Generation cost (the workers are busy) or the
  wait (they are not). A reading that fits neither stops for the architect.
- **Phase 3 keeps the chunk an LOD load generated** for its promotion, under a byte cap
  (ADR-0111, which names the rejected alternatives).
- **Rejected for this plan:** the shell from `coarse_chunk` (the larger win, but a second road
  to Plan 0033's clip level 1 before the owner's window on brief 0 decides the shell's future); a `WorldSource`
  hook for LOD-only loads (a trait change that still generates twice); a smaller default
  radius (it cuts demand by giving up the view; the default is the owner's and stays).

### What this plan must not pre-empt (Plan 0033, brief 0; owner answer 10: both arms to a window)

Brief 0 measures the marched clipmap against the raster arm; its rules were set aside and the
owner decides between the two arms at a window (answer 10, 2026-12-05, on branch `plan-0033`).
Either pick may replace the LOD shell with clip level 1. Until that pick and the one rewrite
that follows it, this plan:

1. Builds no shell from the coarse path and changes no `WorldSource` method.
2. Leaves `ChunkMips`, `World::lod`, the mirror's LOD records and the default radii as they
   are: brief 0's "far field off" base is today's shell.
3. Leaves the clip tier's place in the queue (`Queue::clip`, taken after every load) and
   `ClipResidency`. **Handed to 0033's rewrite as a note, not fixed here:** by the code, clip
   jobs wait behind every load, so a fast flight would starve the clip levels as it starves
   the shell.
4. Edits no file of brief 0 (`svet-render`'s mirror and shaders, `gpu_far_field.rs`).

Everything here survives either pick: the supply cut helps any tier, and if the shell goes,
the keep goes with `load_lod` in one removal.

## Architecture diagram

```mermaid
flowchart LR
    subgraph world [svet-world stream/]
        U[update: wanted set] --> Q[queue: full, then LOD, then clip]
        Q --> W[workers]
        W -->|LOD load: generate, mip| K[keep, byte cap]
        K -->|promotion takes it| F[full chunk]
        W -->|full load, no keep entry| S[source.chunk]
        S --> F
    end
    F --> P[poll: events]
    P --> M[svet-render mirror]
```

## Implementation phases

Paths are main's at `d5925442`; `dev` re-reads them on the tree with Plan 0132 merged, and the
tree wins. Every timed run is under the exclusive perf lock and the orchestrator's
`quiet-gate.sh`, stamped with the load; a loaded run is marked loaded.

### Phase 1: the flight read by worker count
- **Owner skill:** dev
- **What:** No code change, no bar. The glide at 4, 8 and 12 workers with the threads' CPU
  beside it, and one slower glide, so the next phases cut a cost a reading has named.
- **Runs:** release, headless: `flythrough --headless --adapter RTX --profile high --source
  outdoor --lamp off --bake-thread on --glide 300 --exit-after 60 --flight-trace --report
  <dir>` with `--workers 4`, `8` and `12`, each with `pidstat -t -p <pid> 1` logged beside it;
  and `--glide 100` at `--workers 8`. One run a cell.
- **Read per arm, from 10 s on:** full loads landed a second (the `streaming: residency
  latency` line's chunk count over the run's seconds); `resident ... full ... lod` and
  `queued` at 30 and 60 s; the CPU share of each worker thread, of the listers and of the bake
  thread; `generated_chunks` a second where the trace prints it.
- **The rule (it picks, `dev` does not):**
  - **G, generation cost:** loads a second rise at least 1.5x from 4 to 8 workers and the
    workers read over 90 % CPU. Then one `--profiler-dump` run of the 8-worker arm
    (`--features profiler`), ranked by `scripts/profile-top.mjs` under `source: hills chunk`,
    names the function. Phase 2 runs arm G.
  - **W, the wait:** loads a second rise under 1.2x from 4 to 8, or the workers read under
    70 % CPU. Phase 2 runs arm W.
  - **Neither:** stop for the architect with the table.
  - **Phase 3 runs** if at `--glide 100` the generations a second exceed the full loads landed
    by 20 % or more (LOD loads run, so promotions generate twice). If they do not, Phase 3
    waits for Phase 2's reading, which asks the same question again.
- **Files touched:** `docs/plans/logs/0135.md`.
- **Done when:** the log holds the table for the four cells with the load of each run, the
  rule's outcome in one line, and under G the ranked scopes.

### Phase 2: the cut the reading names
- **Owner skill:** dev
- **What:** One arm, by Phase 1's rule. Both keep every voxel, event and order as they are.
- **Arm G (generation cost).** Cut the function the profile named, in the source that owns it
  (the testbed's hills: `apps/flythrough/src/outdoor.rs`). A candidate by the code, unread: a
  chunk computes its 4 096 column heights whether or not the surface crosses it, and each
  chunk of a vertical stack computes the same columns again. Then read the thread split: if
  the listers sat under 50 % CPU while the workers saturated, read `--workers 10` and `12`
  with the frame's per-second p99 beside them (owner question 3).
- **Arm W (the wait).** Name the lock first (an off-CPU `perf record` of the 8-worker arm, or
  timed scopes in a scratch build under `live/`, not committed). Candidates by the code,
  unread: `shift_queue` re-sorting the queue under its mutex at each focus step; the
  `persisted` mutex every load takes. Fix inside `stream/`. A fix that moves the refocus onto
  the workers is a threading change and stops for the architect (the backlog's "Plan 0117's
  followups").
- **Files touched:** arm G: `apps/flythrough/src/outdoor.rs` (and `outdoor/` beside it),
  `crates/svet-render/src/threads.rs` only if question 3's reading moves the default. Arm W:
  `crates/svet-world/src/stream/{mod,residency,workers}.rs`,
  `crates/svet-world/tests/stream.rs`. Both: `docs/plans/logs/0135.md`.
- **Done when:**
  - Exact: the world is unchanged. Arm G: the outdoor source's existing chunk-equality and
    hash tests pass untouched, and a new CPU test asserts the cut path equals the uncut
    reference on the chunks of one full vertical stack through the surface (under 5 s). Arm W:
    the stream oracle (`set_incremental_oracle`) reports no mismatch over the existing
    `tests/stream.rs` flights, and the order test's expected sequence is unedited.
  - Noisy: full loads landed a second at `--glide 300`, `--workers 8`, tip over base in three
    alternating pairs, is at least 1.25, with a margin no tighter than the base runs' spread.
    Under 1.25 the cut is reverted and the reading logged; no second attempt without the
    architect.
  - The Phase 3 question is read again on the tip (generations against full loads landed).
  - No GPU test is added; the gpu check runs no binary for this phase.

### Phase 3: one generation a chunk (the keep)
- **Owner skill:** dev
- **What:** Runs only if Phase 1 or Phase 2 asked for it; otherwise it is skipped, logged, and
  ADR-0111 is withdrawn at the close. An LOD load keeps the chunk it generated; a promotion
  takes it; a byte cap bounds it.
- **Files touched:** `crates/svet-world/src/stream/{mod,workers,residency}.rs`,
  `crates/svet-world/tests/stream.rs`, `apps/flythrough/src/run/flight_trace.rs` (the trace
  line gains the keep's chunks and bytes; no flag), `docs/flythrough.md`.
- **Done when** (CPU tests, each under 2 s; counts are lattice counts, checked by `dev` on the
  base before the change, and a mismatch there is a stop):
  - With `r_full` 2, `r_lod` 4, a counting source, the keep on, one focus and `wait_idle`
    after the first update and after each of 8 one-chunk steps along +x:
    `generated_chunks` is **649** (257 chunks in the ball of radius 4, plus 8 x 49 entering
    it). With `keep_cap_bytes` 0 it is **753** (649 plus 8 x 13 promotions), today's count.
  - The world's hash after that flight is equal with the keep on and off, and each step's
    set of events is equal.
  - With a cap sized for fewer chunks than the ring holds, the keep's bytes never exceed the
    cap after any poll, and the entries that left are the farthest from the focus.
  - The keep holds no chunk that is not LOD-only resident (after a flight out and back), and
    no chunk with a persisted copy.
  - Read, not a bar: the keep's bytes at full outdoor residency under the default cap, and
    the process peak beside it, on the dev box.

### Phase 4: the flight's bars, the readings for `nfr`, the removals
- **Owner skill:** dev
- **What:** The tip against the base in the window's shape, the trace of what is still short,
  and whatever no default uses removed.
- **Files touched:** `docs/plans/logs/0135.md`; the files of any arm that leaves.
- **Done when:**
  - Noisy, three alternating pairs (base: main at this plan's base, built to `live/`), the
    Phase 1 command at `--workers` unset: full loads landed a second tip over base at least
    the ratio Phase 2 read, less the base's spread; `resident full` at 30 s and at 60 s on the
    tip at least the base's in every pair; frames over 16.6 ms from 10 s on, tip over base, at
    most 1.05.
  - Read, no bar: `resident full` and `lod` against the ball (17 077 and 40 700) at 30 and
    60 s; `queued`; the mirror's `pending` max. If `pending` on the tip passes twice the
    base's, the backlog's "The streamed mirror uploads a fraction" stays with these numbers;
    if not, it leaves.
  - The same at `--glide 100`: the section 5 reading (a chunk entering the radius resident
    within 500 ms at the p95) is read on the tip and handed to the architect.
  - Nothing this plan added is unused by a default: a reverted cut's code and any scratch
    scope are gone, and `node scripts/check-budgets.mjs` is read (a raise is the close's).
  - The gate tier passes at the tip.

### Phase 5: the owner's window at 30 m/s
- **Owner skill:** human
- **What:** The dev box, `--adapter RTX --profile high --source outdoor --lamp off
  --flight-trace`, the tip only (no base arm: the change is not a judgment call). Run 1 by
  keys with Shift held; run 2 `--glide 300`. **At least 90 s each**, so the trace's
  second-minute fields are read.
- **Files touched:** `docs/plans/logs/0135.md` (the owner's notes and the summary lines).
- **Done when:** the owner answers: does the land keep arriving after the first half minute
  at 30 m/s; does it still arrive near first; is the edge where the shell is missing
  acceptable until Plan 0033's far field. A "no" on the first is a miss on the plan, routed
  to the architect with the trace.

## Data shapes

```rust
// illustrative
pub struct StreamConfig {
    pub residency: Residency,
    pub workers: usize,
    pub persist: PersistConfig,
    /// The most bytes of generated chunks kept for promotion; 0 keeps none.
    pub keep_cap_bytes: u64, // 512 MiB by default (a proposal)
}
// StreamStats gains kept_chunks, kept_bytes and promoted_from_keep.
```

## Budgets

- **`docs/nfr.md` section 5 (streaming).** The 10 m/s line is re-read at Phase 4 and must
  hold. No line exists for 30 m/s; the readings are recorded and the close proposes one
  (owner question 4). Machine: the dev box (RTX 3080 Laptop, 16 logical CPUs), which is not
  the baseline; the baseline CPU is unread and the plan says so at the close.
- **Section 3 (RAM, 4 GB).** The keep adds up to its cap, 512 MiB (a proposal). The whole
  ring kept is about 1.0 GB by a guess of 26 KB a chunk. Phase 3 reads the bytes.
- **Section 2 (frame).** More chunks landing a second mean more uploads inside ADR-0089's
  6 ms sync. Phase 4's frames ratio is the guard.
- **`scripts/budgets.json`: every count sits at its cap today**, so any growth needs the
  close's dated raise. Estimates (guesses): `svet-world` +150 code lines with Phase 3, +40
  more under arm W; `apps/flythrough` +30 for the trace line, about +40 under arm G; flags 0,
  settings rows 0, WGSL 0, `svet-render` 0 (a moved default is no line).

## Risks & open questions

- **The reading may name a cost outside both arms** (memory bandwidth, the allocator, the
  frame's threads pre-empting the workers). Then Phase 1 stops and the architect amends
  Phase 2 in place.
- **Determinism.** Neither arm nor the keep may change a voxel or the order of events; the
  exact bars above defend it. The keep is a store of pure results, never read by an edit.
- **Threading.** Arm W touches the queue's lock; the oracle and the existing shutdown test
  are its net. No lock is held across a generation, as today.
- **Memory.** The keep's 26 KB a chunk is a guess; if the read bytes show the cap holds under
  a quarter of the ring, the architect re-reads question 2 with the number.
- **The supply may still fall short of the full ball at 30 m/s.** Then the order under
  shortage is the next lever (the order's centre leading the focus along its motion, against a
  share of takes for the shell). It changes ADR-0003's order, so it is an amendment with its
  own ADR, not built here unless Phase 4's readings ask (owner question 5).
- **Plan 0129** moves the testbed's `StreamConfig` construction; whichever merges second
  takes the one-field conflict.

## What this plan does NOT do

- The shell from the coarse path, or any change to what the shell is: Plan 0033's rewrite
  after brief 0.
- The clip tier's starvation behind loads: a note to Plan 0033's rewrite.
- The mirror's upload throughput on the default profile and the RENOIR ("The streamed mirror
  uploads a fraction"): read in Phase 4, fixed by a later plan if the reading keeps it.
- A decoration hook for LOD-only loads: it stays in the backlog with the vines' default.
- A smaller or adaptive streaming radius; a baseline-CPU reading (no such machine here).

## What this removes

- The second generation of a promoted chunk (`load_lod`'s generate-and-drop), in Phase 3.
- Under arm W, the path the fix replaces leaves in the same phase.
- A cut reverted at its bar leaves no code; Phase 4 checks it.
- From `docs/backlog.md`, when Plan 0132 merges its copy: "Fast flight outruns generation"
  and "Plan 0117's followups" (its throughput item; the worker-side refocus stays as arm W's
  stop). "LOD-only chunks pay the whole decoration pass" and "A LOD chunk is a full
  generation, mipped" stay, re-pointed at Plan 0033's rewrite.
- **No mechanism leaves at the draft, and the reason is the order of work:** the reading has
  not yet said which one is replaced. The net is growth (Budgets); the close reads it with
  `scripts/loc.mjs` and justifies it or sends it back.

## Owner questions

Each has a recommended answer, taken under the standing rule unless the owner says otherwise.

1. **What 0135 promises at 30 m/s.** (a) The full ball holds; the shell fills as the supply
   allows, and its cheap path waits for Plan 0033 after brief 0. (b) The shell too, now, from
   the coarse path, which may be thrown away if brief 0 replaces the shell. **Recommended (a).**
2. **The keep's RAM.** (a) A 512 MiB cap, read in Phase 3. (b) The whole ring, about 1.0 GB
   (a guess). (c) No keep. **Recommended (a).**
3. **The thread split's default**, if the listers idle while the workers saturate. (a) Move
   the default toward the workers when the frame's per-second p99 holds within 1.05. (b)
   Record it and leave the default. **Recommended (a).**
4. **A section 5 line for 30 m/s.** (a) None now; the close proposes one from the readings.
   (b) Set one before the work. **Recommended (a):** a line set before a reading is a guess.
5. **If the full ball is still short after Phase 4** (only then). (a) Near first stays strict,
   and the order's centre leads the focus along its motion. (b) A fixed share of takes goes to
   the shell. **Recommended (a):** the owner confirmed near first in the window.

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the
readings log.

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions.
> Readings, attempts and resume notes go to `docs/plans/logs/0135.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the flight read by worker count | dev | done; the rule read neither, Phase 2 stops for the architect ([readings](logs/0135.md)) | committed with this row |
| 2: the cut the reading names | dev | not started | |
| 3: one generation a chunk (the keep) | dev | not started | |
| 4: the flight's bars, the readings, the removals | dev | not started | |
| 5: the owner's window at 30 m/s | human | not started | |

### Notes

_(Deviations, done-whens not satisfiable as stated, followups noticed. One line each.)_

### Close triggers

_(Facts for the architect.)_

- **What shipped:**
- **Public API changed:**
- **Budget readings:**
- **Gate at the tip:**
- **Outstanding `human` phases:**

## Followups

- Plan 0033's rewrite: the clip tier waits behind every load (see "must not pre-empt", 3).
