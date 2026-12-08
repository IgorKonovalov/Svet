# 0135: Generation that keeps up with fast flight

> **Status:** done (2026-12-06). Close review clean; a partial win: generations a second doubled and 12 m/s holds, the 30 m/s shell to the backlog with Plan 0033's far field.
> **Created:** 2026-12-05
> **Milestone:** cross-cutting (streaming); found on M10's outdoor hills
> **Related ADRs:** ADR-0111 (accepted), ADR-0003, ADR-0104, ADR-0089
> **Runs:** after Plan 0132 merges, on its own lane beside Plan 0129; it does not move Plan 0033
> **Source:** the owner's window of 2026-12-05 (Plan 0132 Phase 8; "go recommended", no interview)
> **Readings** go in `docs/plans/logs/0135.md`.

## TL;DR

At 30 m/s over the outdoor hills the land stops arriving fast enough: the streamer's queue waits
on its workers, the full ball settles short and the LOD shell never loads. Nothing between the
world and the screen is at fault (the change feed and the mirror keep up). This plan measures
first (workers 4, 8 and 12, no code change), then cuts where the reading points. **The reading
(2026-12-06) says the cost of a generation:** the workers are busy 99 % and 96 % of that is the
hills source. Phase 2 names the costly part with four scopes and cuts it; Phase 3 removes the
second generation a chunk pays when it is promoted (ADR-0111). It ends on the owner's window at 30 m/s. **It promises the full ball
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
- **Read in Phase 1:** the workers are CPU-bound (99 %), in the source. The 8 workers share
  16 logical CPUs with 6 listers, the render thread and the bake thread (`svet-render`
  `threads.rs`, `ThreadPlan`).

It serves the consumer's streaming requirement (`project-context.md`) and `docs/nfr.md` section
5, which states a line at 10 m/s only. Budgets are below.

## Decision

Measure, then cut the supply side where the reading puts the cost, then remove the second
generation, and leave the shell's shape alone.

- **Phase 2 cuts the cost of a generation** (arm G; the wait, arm W, was not built: the
  workers read 99 % CPU). The supply is read as generations, not as full loads landed: from 8
  workers on the full ball holds, so the loads landed are what the flight asks for.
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
  - **G, generation cost:** generations a second rise at least 1.5x from 4 to 8 workers and
    the workers read over 90 % CPU. (Full loads landed stand in for them only while the full
    ball is short in both cells; once it holds they read the demand.) Then one
    `--profiler-dump` run of the 8-worker arm (`--features profiler`), ranked by
    `scripts/profile-top.mjs` under `source: hills chunk`, names the function, or shows that
    no scope does (then Phase 2's scopes name it). Phase 2 runs arm G.
  - **W, the wait:** generations a second rise under 1.2x from 4 to 8, or the workers read
    under 70 % CPU. Phase 2 stops for the architect, who writes the arm.
  - **Neither:** stop for the architect with the table.
  - **Phase 3 runs** if at `--glide 100` the generations a second exceed the full loads landed
    by 20 % or more (LOD loads run, so promotions generate twice). If they do not, Phase 3
    waits for Phase 2's reading, which asks the same question again.
- **Files touched:** `docs/plans/logs/0135.md`.
- **Done when:** the log holds the table for the four cells with the load of each run, the
  rule's outcome in one line, and under G the ranked scopes.

### Phase 2: the cut the reading names
- **Owner skill:** dev
- **What:** Arm G, by Phase 1's reading. Four scopes inside the hills' `chunk` name where a
  generation's 2.4 ms goes; the rule below picks the cuts; each cut keeps every voxel. One
  fix comes first (step 2): the chunk must equal the voxel function before a cut is held to it.
- **Step 1, the scopes (one commit, no behaviour change; it is the base of this phase's
  pairs).** In `OutdoorSource::chunk`, per chunk and never per brick or voxel:
  `hills: column heights` around the 4 096 heights, and the brick loop under one of three
  names by the chunk's class, from the heights' minimum and maximum: `hills: sky bricks` (the
  chunk's lowest voxel over every column), `hills: deep bricks` (its highest voxel under every
  column's cave line), `hills: surface bricks` (the rest). Each gets its row in
  `profiler/names.rs`. Then one `--profiler-dump` run of Phase 1's `--glide 300 --workers 8`
  command; the log holds each scope's share of `source: hills chunk`, its calls and its ms a
  call, the eight workers summed (`tree.txt`: total ms over calls).
- **Step 2, the rock band's fix (one `fix` commit, before any cut; it changes the world).**
  Away from the carve `brick_voxels` returns ROCK for a brick whose top voxel is over the
  *lowest* column's cave line; a higher column's cavern is lost there (247 voxels in chunk
  `[64, -64, 9]`). `OutdoorSource::material` is the definition, so the chunk moves to it: the
  branch tests `b[2] >= max_h - CAVE_DEPTH`, as the near-carve branch does, and the test-only
  reference `brick_voxels_grown_box` takes the same line. The same commit lands the stack
  test below and re-pins what the fix moves: the `outdoor`, `forest` and `biomes` vectors and
  `FIRST_WOODS`, and nothing else. This commit is the base of every pair in this phase and in
  Phase 4, and one dump on it re-reads step 1's table (the band's bricks now go voxel by
  voxel, so the shares may move); step 3's rule reads that table.
- **Step 3, the cuts. The rule picks:** every scope holding 20 % or more of
  `source: hills chunk` gets its cut below, largest first, one commit each. The cuts are
  candidates by the code; the deep one is read (step 1's inner scopes):
  - **heights:** `height` builds its three octaves and samples them for every column; read
    each octave's lattice corners once a chunk (`ValueNoise::cell_of` and `corners`, as the
    cave's brick does) and interpolate with the same integer arithmetic.
  - **sky:** a chunk whose lowest voxel is over `BASE_Z + MAX_RISE` is air before any height
    is read (the test `coarse_scan` already makes); one over every column it did read is air
    without the brick loop.
  - **surface:** a brick `near_carve` puts clear of the carve still tests the tunnel's axis
    and the chamber for each voxel (`material_with`); lift those tests out of its voxel loop,
    and write a column's voxels from its height as runs.
  - **deep (read: 82.5 %, of which 62.4 points are the second read):** a mixed deep brick is
    built by `CaveSource::brick` and then read again voxel by voxel through
    `CaveSource::material`. Take the built brick's voxels instead, AIR to AIR and the rest to
    ROCK. `outdoor.rs` only; `CaveSource` is not edited. What is left in the scope after it
    (the cave's own brick, 17.3 %) is the shared cave's and gets no cut here.
- **Files touched:** `apps/flythrough/src/outdoor.rs`, `apps/flythrough/src/profiler/names.rs`
  (and the doc that lists the scopes, if one does), `docs/plans/logs/0135.md`.
- **Done when:**
  - Exact, the fix: a new CPU test (`live/p2-exact-test.patch`) asserts `chunk` equals
    `OutdoorSource::material` voxel by voxel on two vertical stacks (one through `MOUTH`'s
    column, one clear of the carve), each from a chunk over `BASE_Z + MAX_RISE` down to one
    whose every voxel is under the cave line, with and without a region map (under 10 s; 6.5 s
    read loaded). It fails on step 1's commit and passes on the fix. It also asserts that its
    stacks hold a deep brick the cave leaves mixed and a brick of the fixed band with a cavern
    voxel, so neither the cut nor the fix passes unseen.
  - Exact, the re-pins: a scratch probe (not committed) compares every chunk of the four
    re-pinned extents before and after the fix; the log holds the count of voxels that differ
    and that each was ROCK, is AIR, and lies under its own column's cave line. Any other
    difference is a stop. `the_carve_test_changes_no_chunk` passes with its reference fixed.
  - Exact, the goldens: none may move. A cavern is sealed at least `CAVE_DEPTH` under its own
    column, so no outdoor view reaches one. `test-changed.mjs --profile gpu` runs on the fix
    commit, under the perf lock; a golden or GPU bar that moves is a stop for the architect,
    never a re-bless.
  - Exact, the cuts: from the fix commit on the world is unchanged. Every chunk-equality,
    hash and stack test passes untouched on each cut's commit.
  - Noisy, per cut: in three alternating pairs of dump runs (the cut's commit over its
    parent), the cut's own scope reads at most 0.80 of its ms a call, with a margin no tighter
    than the parent runs' spread. A cut that misses is reverted and its reading logged; no
    second attempt at it without the architect.
  - Noisy, the phase: tip over the fix commit in three alternating pairs,
    `source: hills chunk` at most 0.80 of its ms a call (a generation at least 1.25x cheaper),
    the workers still over 90 % CPU, or, when they read under it, the queue drained (`queued`
    at 60 s under 1 % of the fix commit's), since then they idle for lack of work, not on a
    wait (amended 2026-12-06). Over 0.80 with every picked cut tried: the kept cuts stay,
    and the phase stops for the architect with the table.
  - Read, no bar: by step 1's shares the deep cut should leave its scope near 0.25 and the
    chunk near 0.40 (guesses: the second read gone, the copy free). A chunk ratio over 0.60
    is logged as a surprise with the inner scopes read again; it is not a stop.
  - The thread split is not read again: Phase 1's `--workers 12` cell answered owner
    question 3.
  - No GPU test is added; the gpu tier runs once, on the fix commit (above).

### Phase 3: one generation a chunk (the keep)
- **Owner skill:** dev
- **What:** It runs: Phase 1 asked for it (at `--glide 100` the generations read 3.48 times
  the full loads landed). An LOD load keeps the chunk it generated; a promotion takes it; a
  byte cap bounds it.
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
  - Noisy, three alternating pairs (base: Phase 2's fix commit, built to `live/`), the
    Phase 1 command at `--workers` unset, as dump runs: `source: hills chunk` ms a call, tip
    over base, at most the ratio Phase 2 read plus the base's spread; `resident full` at 30 s
    and at 60 s on the tip at least the base's less the base's spread (both hold the ball, so
    the bar is that it still holds); frames over 16.6 ms from 10 s on, tip over base, at most
    1.05. Full loads landed carry no bar: the flight caps them.
  - Read, no bar: `resident full` and `lod` against the ball (17 077 and 40 700) at 30 and
    60 s; `queued`; generations a second (the dump's `source: hills chunk` calls) and the
    promotions taken from the keep; the mirror's `pending` max. If `pending` on the tip passes twice the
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
- **Verdict (2026-12-06, owner):** run 1 (keys, Shift, about 12 m/s: the shell's speed is 3 m/s
  times 4, not 30) yes, "a bit better"; run 2 (`--glide 300`) smooth, but **no**: the land does
  not keep up at 30 m/s (still `owner-stills/plan-0135/run2-glide300-void-ahead.png`; at 41 s
  `queued` 23 458, in flight 23 551, LOD resident 18 032 of the 40 700 ball, in view landed
  16.8 s after the first world frame). **The owner closes the plan as a partial win** (twice the
  generations, 12 m/s holds, smooth): the miss is recorded, not fixed here, and the 30 m/s
  keep-up goes to `docs/backlog.md` for an architect reading from this trace. Run 2 ended at
  41 s, under the 90 s asked; the owner's eye is the verdict.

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
  close's dated raise. Estimates (guesses): `svet-world` +150 code lines with Phase 3;
  `apps/flythrough` +30 for the trace line, about +80 for Phase 2 (the scopes, their rows,
  the cuts and the stack test); flags 0,
  settings rows 0, WGSL 0, `svet-render` 0 (a moved default is no line).

## Risks & open questions

- **Every Phase 1 cell ended hot** (Tctl 94 to 95 C, 2.7 to 3.1 GHz), so 12 workers on 8
  cores bought 1.14x. The supply on this box is the cost of a generation, not the thread
  count; every timed bar here is a ratio in alternating pairs for that reason.
- **The costly part was the hills' second read of the cave's brick**, not the cave. After the
  cut the cave's own brick is what a deep chunk costs; cutting that is another plan's, because
  the cave source is shared.
- **The fix changes the outdoor world** (caverns the rock band hid, all underground). A saved
  outdoor world keeps its old chunks; nothing ships one. Plan 0116's lane pins `FIRST_WOODS`
  too: whichever merges second takes the re-pin.
- **Determinism.** Neither the cuts nor the keep may change a voxel or the order of events;
  the exact bars above defend it (the fix changes voxels once, by its own bar). The keep is a store of pure results, never read by an edit.
- **Threading.** Phase 2 touches no lock (the source is pure); the keep is taken under the
  streamer's own. No lock is held across a generation, as today.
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
- Arm W (the wait), from this plan: unbuilt, and the reading ruled it out. Its two candidates
  by the code (`shift_queue`'s re-sort, the `persisted` mutex) stay unread.
- The thread-split reading of Phase 2 (`--workers 10` and `12` again): Phase 1 read it.
- In Phase 2, the per-column and per-voxel work each cut replaces, in the same commit; with
  the deep cut, the deep branch's per-voxel read of the cave.
- The rock band's early-out on the lowest column's line, in the chunk and in the test-only
  reference (Phase 2, step 2).
- A cut reverted at its bar leaves no code; Phase 4 checks it.
- From `docs/backlog.md`, when Plan 0132 merges its copy: "Fast flight outruns generation"
  and "Plan 0117's followups" (its throughput item; the worker-side refocus stays there). "LOD-only chunks pay the whole decoration pass" and "A LOD chunk is a full
  generation, mipped" stay, re-pointed at Plan 0033's rewrite.
- The net is growth (Budgets); the close reads it with `scripts/loc.mjs` and justifies it or
  sends it back.

## Owner questions

Each has a recommended answer, taken under the standing rule unless the owner says otherwise.

1. **What 0135 promises at 30 m/s.** (a) The full ball holds; the shell fills as the supply
   allows, and its cheap path waits for Plan 0033 after brief 0. (b) The shell too, now, from
   the coarse path, which may be thrown away if brief 0 replaces the shell. **Recommended (a).**
2. **The keep's RAM.** (a) A 512 MiB cap, read in Phase 3. (b) The whole ring, about 1.0 GB
   (a guess). (c) No keep. **Recommended (a).**
3. **The thread split's default.** Read in Phase 1: 12 workers against 8 gave 1.14x the
   generations, no more full loads landed, and more frames over 33.3 ms (272 against 231).
   (a) Leave the default at half the logical CPUs. (b) Move it toward the workers anyway.
   **Recommended (a)**; (a)'s condition in the draft (the frame holding within 1.05) failed.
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
| 2026-12-06 | architect; taken on the recommendation (orchestrator, owner's merge-on-recommended rule), owner may change | 1, 2, 4 | Phase 1 read 1.47x full loads at 99 % CPU, neither arm: the rule now counts generations (1.81x), Phase 2 is arm G as four scopes then the cuts they pick, arm W leaves, and the bars read ms a generation, not loads landed. |
| 2026-12-06 | architect; taken on the recommendation (orchestrator, owner's merge-on-recommended rule), owner may change | 2, 4 | Phase 2 stopped on two counts. The deep cut is the dev's candidate (take the cave brick's voxels), at the standing bars. The rock band's early-out is fixed in this plan as its own commit before the cut, with the vectors and the woods re-pinned and no golden allowed to move; that commit is the base of the pairs. |
| 2026-12-06 | architect; taken on the recommendation (orchestrator, owner's merge-on-recommended rule), owner may change | 2, 4 | Phase 2's CPU clause read 81-84 % with the queue drained (32 572 to 151 at 60 s): the clause also passes when the queue drains, as above. Phase 4 reads the flight's frame p99, which rose 29.7 to 34.4 ms as the LOD shell now loads (mirror changes a step about 220 to 550), against its bars as written. |
| 2026-12-06 | owner | 5 | Run 2 at 30 m/s missed (the land falls behind; smooth); the owner closes 0135 as a partial win and the 30 m/s keep-up goes to the backlog for an architect reading of the run's trace. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions.
> Readings, attempts and resume notes go to `docs/plans/logs/0135.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the flight read by worker count | dev | done; the rule read neither, Phase 2 stops for the architect ([readings](../logs/0135.md)) | df0c14c7 |
| 2: the cut the reading names | dev | done: fix (probe: every differing voxel ROCK to AIR under its own cave line; gpu tier unmoved); deep cut 0.239; chunk 0.332; workers 81-84 % with `queued` 32 572 to 151 at 60 s, the CPU clause met as amended 2026-12-06 ([readings](../logs/0135.md)) | 69268488, 3cff4f59, 5a85e3e1 |
| 3: one generation a chunk (the keep) | dev | done: flight 649 generations on, 753 off; keep 40 700 chunks 454 MiB at full outdoor residency, peak RSS 2.57 GB (base 1.70 GB); gpu tier queued behind the owner's window; deviations: the cap is a `Streamer` setter, `svet-world` over its code-line cap (+113) ([readings](../logs/0135.md)) | 3660be52 |
| 4: the flight's bars, the readings, the removals | dev | done: hills chunk tip over base 0.284, 0.328, 0.321 (line 0.381); full ball held; frames over 16.6 ms 1.008 to 1.027 as a share; over 33.3 ms 1.5 to 1.8x (mirror sync 3.96 to 7.28 ms a frame); `--glide 100` p95 89 ms; nothing removed; gate tier 1 948 passed ([readings](../logs/0135.md)) | committed with this row |
| 5: the owner's window at 30 m/s | human | done: run 1 (Shift, about 12 m/s) yes, "a bit better"; run 2 (`--glide 300`) smooth, the land does not keep up (41 s: queued 23 458, LOD 18 032 of 40 700); the edge acceptable; partial win, the keep-up to the backlog ([readings](../logs/0135.md)) | committed with this row |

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
