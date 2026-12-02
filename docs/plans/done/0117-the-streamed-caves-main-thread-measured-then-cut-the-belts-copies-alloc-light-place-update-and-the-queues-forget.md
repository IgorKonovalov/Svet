# 0117: The streamed cave's main thread, measured then cut: the belt's copies coalesced, `alloc`, `light_place`, `update`'s spikes, and the queue's forget and census

> **Status:** done (closed 2026-12-02, v0.88.0; approved 2026-12-01). Verdict: every phase is done
> or stopped at its reading as the amendments allow; 3, 5b, 6b, 6a's prune, 6c and 7a kept by
> quiet pairs, Phase 2 reverted, 4b ships unread (its oracle test bounds it by the farthest-first
> loop; the pairs are the backlog's), the cave's 16.6 and 33.3 lines missed and disclosed.
> **Created:** 2026-12-01
> **Amended:** 2026-12-02 (architect; the owner reviews in the morning), from Phases 1 to 3's
> readings: the section "Amendment from Phases 1 to 3's readings" at the end overrides the
> phases and common rules above where they differ. Amended again 2026-12-02 (owner + architect),
> from Phases 3 to 7's quiet readings: the sections "Answered 2026-12-02 (owner)" and "Amendment
> from the quiet readings" at the end override everything above them where they differ.
> **Milestone:** cross-cutting: the Floor frame line and the streaming lines of `docs/nfr.md`
> section 2 (M10's streamed scenes are where they are missed); the instrument is M7's profiler
> (Plan 0091)
> **Related ADRs:** [ADR-0022](../../adrs/0022-mirror-uploads-through-a-staging-belt-and-copy-commands.md)
> (the staging belt, whose copies Phase 2 coalesces; its Outcome gains a dated entry at the
> close), [ADR-0083](../../adrs/0083-the-live-bake-queue-runs-on-a-bake-thread-the-render-thread-applies-its-write-lists-and-issues-its-submits.md)
> (the bake thread, whose render-side share Phase 6 cuts),
> [ADR-0077](../../adrs/0077-frame-profiling-through-the-profiling-facade-with-puffin-behind-an-app-feature.md)
> (the profiler this plan reads through). **One ADR is owed, not written:** if Phase 2 picks a
> persistent mapped ring of our own over `wgpu`'s `StagingBelt`, that reverses ADR-0022's
> Alternative C and takes a new ADR (its number from `docs/adrs/README.md` at that phase's
> start); if it keeps the belt and batches its allocations, the choice is inside ADR-0022's
> decision and a comment is enough. No other phase has a rejected alternative worth a record.

## TL;DR

The streamed cave at `--glide 300` spends about 19 ms of main-thread CPU a frame on the RTX
3080 Laptop while its GPU takes 10, so the frame is CPU-bound and over the Floor line of
16.6 ms (`docs/nfr.md` section 2). Plan 0091's Phase 8 dump (2026-12-01) puts 10.8 ms of it in
`GpuWorld::sync`, 3.7 in the render thread's `queue step`, 1.1 (mean; 11.5 p99) in the
streamer's `update` and 1.6 in `poll`; the bake thread beside it takes a 53 ms `forget` and a
17 ms `census` once in a while, which the owner saw as a stutter every 21 s. This plan measures
first (Phase 1: quiet headless dumps, three runs on each of the cave and the outdoor scene,
every target's share in one table) and then cuts, one target a phase, each against a numeric
bar: the belt's about 2 400 tiny copies a frame coalesced; `alloc`'s 3.3 ms of self time
attributed and halved; `light_place`'s wanted set kept in order across syncs; `update`'s spikes
off the render thread; the render thread's share of the queue step and the bake thread's two
spikes bounded; and, if the earlier phases land inside their holds, the outdoor bake step's
`books` snapshot made incremental, since the bake thread's throughput is the settle's lever
and the owner's rule is no waiting for light (2026-11-20). The first thing the reader sees is
Phase 1's table in `docs/plans/logs/0117.md`; the close reads the cave's main-thread frame
mean at or under 16.6 ms, with no frame over 33.3 ms in 240 quiet frames.

**Guesses, since the owner asked for the draft without an interview:** the belt's cost is per
call, not per byte; `light_place`'s cost is the wanted set's collection and sort at every sync
(the backlog's reading of 58 % and 40 %); `update`'s spikes are the workers' queue lock or
`shift_queue` under it; the 21 s forget is `Sealed::prune` crossing its `2 x mirrored + 8192`
threshold; the render thread's `queue step` self is the lists' apply, the per-frame bind group
and the notes; and the 16.6 ms line is reachable on the CPU side because the GPU's 10 ms leaves
room. Each is a guess until Phase 1 reads it, and a phase whose guess fails stops at its reading.

## Context & problem

**The reading.** Plan 0091 Phase 8's window, 2026-12-01, RTX 3080 Laptop, Linux, a release build
with `--features profiler`, the HUD shown, 240 frames a dump, not quiet but nothing else
building; the dumps are the plan's `live/p8-cave/tree.txt` (`--source cave --glide 300`) and
`live/p8-outdoor/tree.txt`, copied into this plan's readings log as its first section. The
cave's main thread, per frame (totals over 240 frames divided by the frame count):

| Scope | Per frame | What it is |
|---|---|---|
| `frame` | mean 19.2 ms, max 38.7; self 1.16 (p50 0.41, p99 3.2) | the whole frame on the main thread |
| `sync` | 10.8 ms | `GpuWorld::sync`, the mirror's upload |
| `sync / light_place` | self 3.60, with its belt copies 3.9 (p50 3.3, p99 6.9); 2 calls a frame | `flush_dropped_lights` and `place_lights` |
| `sync / alloc` | self 3.30 (p50 3.56, p99 4.07); total 4.96 | `GpuWorld::upload`: the selected chunks' bricks packed and staged |
| `sync / alloc / belt copy` | 1.43 ms from about 1 870 copies a frame (0.76 us a copy) | `Belt::write`: one belt slice and one copy command a staged run |
| `sync / select` | self 0.79 plus `size` 0.24 at 65 calls a frame | the window's reconciliation and the chunks' need |
| `sync / copy` | 0.92 | the records', table's and lights' flushes, the column tiles, `belt.finish` |
| `queue step` | 3.66 (self 2.64 p50 2.71; `setup` 0.97) | the render thread's share of the bake step with the thread on (ADR-0083) |
| `update` | mean 1.10; p50 0.001, p99 11.5, max 14.4 | `Streamer::update`: the refocus under the workers' queue lock |
| `poll` | mean 1.63; p50 1.28, p99 4.8 | `Streamer::poll`: the arrivals applied, the sweep's evictions |
| `submit`, `encode` | 0.63, 0.28 | the frame's submit and encode |

The belt's copies over every stage: 584 177 in 240 frames, about 2 430 a frame, 1.93 ms a
frame. The cave's GPU total is about 10 ms, `gpu:hit` p50 3.8 and p99 13.5 ms. The bake
thread: `forget` max 53 ms (self, outside its named stages), `census` max 17 ms (5 calls in 240
frames), `fades` the largest steady stage at 1.29 ms p50. The outdoor run, for contrast: the
main thread's frame about 5 ms mean, `sync` 1.1, `light_place` about 0; the bake step averages
about 11 ms (max 34), with `books` p50 2.8 and p99 6.9 the largest part, then `collect`,
`submit` and `checks`.

**The stutter.** Plan 0091's amendment of 2026-12-01 (its "Phase 8's stutters") traced run
(a)'s stutter to the queue step's `forget`, every 21 s (31.4, 52.6, 74.4, 95.7, 117.4 s; 110 ms
at 31.4 s), with `forget`'s self at 62.9 ms of a 71.3 ms step. The `forget` scope wraps
`relist_zeroed`, `Sealed::prune` (which runs only once the verdict map passes `2 x mirrored +
8192` entries, then retains over every verdict and the workers' shell map under its lock) and
the no-changes `retain` over the queue's sets.

**The lines.** `docs/nfr.md` section 2 holds the Floor frame at 16.6 ms, split into stages; the
main thread's whole CPU has no line of its own, so this plan reads it against the frame line:
a CPU-bound frame is over the line when its main thread is. The streaming line (streaming,
upload, light extraction) is 1.0 ms and has been a recorded miss since Plan 0002; `sync` at
10.8 ms misses it by an order of magnitude, and this plan does not claim to meet it. The
`queue step` budget scope's provisional 1.0 ms line (Plan 0091 Phase 5) is overrun on every
frame (0091's Phase 5 reading); Plan 0091's Phase 13 states or replaces that line from its
own reading, so this plan reads the scope against Phase 1's figure, not the line.

**The arithmetic.** 19.2 minus 16.6 is 2.6 ms at the mean. The bars below sum to about 7 ms of
cuts (1.4 belt, 1.65 `alloc`, 2.3 `light_place`, 2.1 `queue step`, 0.8 `update` at the mean),
so the line is reached if half of them land; a cut of 4 ms is the plan's own target, which
leaves 1.4 ms for the HUD and the profiler's overhead (Plan 0091 Phase 13 reads it) and for a
frame that is not quiet. The frame's max (38.7 ms, and 110 ms at the stutter) is the second
bar: no frame over 33.3 ms (two frame lines) in 240 quiet frames, and the 21 s stutter under
it.

**What came before.** Plan 0074 cut `light_note`; Plan 0096 cut the light placement's eviction
scan and left the wanted set's collection and sort (the backlog's "Plan 0096's leftovers",
first item); Plan 0107 built the slot image on the workers and read `alloc` unmoved (the
backlog's "The sync's `alloc` stage"); Plan 0111 cut the stagger in flight and left `alloc`
p99 at 4.88 ms against its 3.0 line, Phase 6g (the queue lock) and 6h's cut half (the backlog's
"Plan 0111's leftovers"). Its Phases 6e and 6h set the shape this plan keeps: **count first,
coalesce when the count says so.** None of those plans had the profiler; each read one stage
clock. This is the first plan that reads every thread's scopes at once.

## Decision

Measure first, then cut one scope a phase with a bar and a stop rule. Phase 1 is a measuring
spike with no fix: quiet headless dumps of the cave at `--glide 300` and the outdoor scene,
three runs each, ranked by `node scripts/profile-top.mjs`, one table of every target's share,
and the order the fix phases run in. Phases 2 to 7 each take one target and are kept only if
they meet their bar against Phase 1's reading; a phase that misses its bar is reverted and its
reading kept. Phase 8 reads the whole against the lines. We rejected a single "rewrite the
sync" phase because `alloc`'s self time has no attribution yet and a rewrite would guess; we
rejected moving `sync` to a thread because the belt's writes are `wgpu` calls the render thread
owns (ADR-0083's rule: a worker hands back bytes, never a GPU write), and the slot image already
moved the packing (Plan 0107) without moving `alloc`; and we rejected taking the GPU's `hit`
p99 (13.5 ms in the cave) here because it is a shader cost and Plan 0110's.

## Architecture diagram

```mermaid
flowchart LR
    subgraph main["main thread, one frame"]
        U[update: refocus] --> P[poll: arrivals, evictions]
        P --> S[sync]
        S --> Q[queue step: setup, apply lists, submits]
        Q --> E[encode, submit, present]
    end
    subgraph sync["sync's stages"]
        SEL[select, size] --> AL[alloc: pack, stage runs]
        AL --> LP[light_place: wanted set, ranges]
        LP --> CP[copy: flush runs, tiles]
    end
    AL -. "~1 870 belt copies a frame (Phase 2)" .-> BELT[StagingBelt]
    LP -. "collect + sort every sync (Phase 4)" .-> BELT
    subgraph bake["svet bake thread"]
        ST[bake step: forget, census, fades, books]
    end
    Q <-. "message / outbox (ADR-0083)" .-> ST
    U -. "queue lock (Phase 5)" .-> W[stream workers]
```

## Implementation phases

Each phase ships as its own commit. `dev` implements all phases in one session with no review
between phases. The architect reviews once at the end, in a fresh session.

Every phase carries exactly one `**Owner skill:**`: `dev` or `human`.

**Common rules.** Every reading in this plan is a quiet headless run (nothing else building,
the 1-minute load printed in the log) of the release fly-through with `--features profiler`
and `--profiler-dump DIR`, on the RTX 3080 Laptop (the host CPU is what is read; the adapter is
named anyway, and the clocksource), ranked with `node scripts/profile-top.mjs DIR [--against
BASE]`. "The cave" is `--source cave --glide 300`; "the outdoor" is the tester's outdoor scene
as Plan 0091 Phase 8 ran it (its `live/p8-outdoor` command, copied into the log). A dump holds
the run's last 240 frames, so a run that must contain the 21 s stutter sets `--frames` so that
its last 240 frames cover the second occurrence (about 53 s of wall; the `slow frame:` lines
of Plan 0111 cross-check which frames those were). Scope names are the profiler's as they stand
(`sync`, `alloc`, `belt copy`, `light_place`, `select`, `size`, `copy`, `queue step`, `setup`,
`update`, `poll`; on the bake thread `bake step`, `forget`, `census`, `fades`, `books`); if Plan
0091's Phase 9 (the names) has merged when a phase runs, the phase uses its names and the log's
first section maps the old to the new once. A fix phase's bar is read against **Phase 1's**
figure for the same scope, not against the Phase 8 window's, which had the HUD on and was not
quiet. **Stop rules are honoured:** a phase that misses its bar in both runs reverts its
mechanism, keeps its count or scope, and records the reading; the plan does not grow a second
attempt without the architect. A hold projected past 20 minutes is not started (owner,
2026-11-25). No Windows run; the RENOIR is not read, since no phase changes GPU work and the
host CPU is the same machine.

### Phase 1: The measuring spike: every target's share, quiet, on both scenes
- **Owner skill:** dev
- **What:** No fix. Three quiet dumps of the cave and three of the outdoor, 240 frames each,
  plus one longer cave run whose dump covers a forget stutter. Before the runs, three
  **sub-scopes only** (no behaviour change), so the table can attribute `alloc`'s self time:
  inside `GpuWorld::upload` the store lock's wait (`stages.locked`), `need` (the `size` lap
  already has one) and `upload_record`; inside `upload_record`, `pack` (the brick's words) and
  `stage` (the run's append); inside `place_lights`, `wanted` (the collection and sort) and
  `walk` (the write walk). And one count: `SyncStats` gains `belt_copies` (the belt's
  `allocate` calls a sync) beside `writes`, printed on Plan 0111's `slow frame:` line and in
  `run.json`'s sync block, so the belt's call count is a number a test can read, not a dump's
  row. Then the table, in `docs/plans/logs/0117.md`: for each of the six targets (the belt's
  copies; `alloc` self and its new children; `light_place`; `update`; the render thread's
  `queue step` and `setup`, and the bake thread's `forget` and `census` maxes; the outdoor's
  `books`) the per-frame self p50, p99 and max, and the share of the main thread's frame mean,
  with the three runs' spread; the main thread's frame mean and max; the GPU total; the bake
  thread's step mean. The table ends with **the order the fix phases run in**, by share of the
  cave's main-thread frame, and names any target whose share is under 0.3 ms a frame, which is
  dropped from the plan with its reading (the architect is told at the close, not asked
  during). It also records whether the render thread waited on the bake thread in any frame
  (the `bake wait` scope and `ThreadLink::waited`), since that decides whether Phase 6's bake
  thread half reaches the frame.
- **Files touched:** `crates/svet-render/src/gpu_world/window.rs`, `gpu_world/slot.rs`,
  `gpu_world/lights.rs`, `gpu_world/stage.rs` (the count), `gpu_world/mod.rs` (the stat; the
  file is at 1142 of 1200 lines, so any growth past a field goes to a sibling module),
  `apps/flythrough/src/run/slow_frames.rs`, `apps/flythrough/src/profiler/report.rs`,
  `docs/flythrough.md`, `docs/plans/logs/0117.md`.
- **Done when:** the table is in the log with machine, commit, clocksource, load and the
  commands; the sub-scopes' self totals under `alloc` sum to `alloc`'s self within 10 %
  (nothing large is left unnamed; a remainder over 10 % gets one more scope before the table
  is final); a CPU test on a recording `Belt` (the writer trait the mirror's tests already use)
  reads `belt_copies` equal to the number of `allocate` calls over a sync of a 3-chunk world
  (under 1 s on lavapipe, `svet-render`'s `gpu_mirror_alloc` binary, in the gate); the
  feature-off build's `cargo tree -e normal` is unchanged (the facade's scopes expand to
  nothing). The stutter run's dump has at least one frame over 60 ms on the main thread with
  the bake thread's `forget` or `census` over 20 ms in the same second, or the log says the
  stutter did not reproduce quiet, which ends Phase 6's bake-thread half at its reading.

### Phase 2: The belt's tiny copies coalesced: one staging allocation a flush group
- **Owner skill:** dev
- **What:** Plan 0111's "count now, coalesce later", now. Phase 1's `belt_copies` says how
  many. The mechanism, by preference: **(a)** keep `wgpu::util::StagingBelt` (ADR-0022) and
  gather every run a sync stages into one CPU `Vec<u8>` kept across syncs, with a list of
  `(shard, dst_offset, src_offset, len)`; at each flush point (`flush_stage` per bin,
  `flush_records`, `flush_table`, the lights' writes) the belt allocates **once** for the
  group's bytes, copies them with one `copy_from_slice`, and records one
  `copy_buffer_to_buffer` per run from the slice's sub-offsets; the slice's `BufferViewMut`
  drops once a group (ADR-0022's Outcome read that drop as 20.5 % of `sync`). The copy
  commands stay one a run, because each run has its own destination. **(b)**, only if (a)
  misses the bar and the count shows the runs themselves are the cost (thousands of runs of one
  brick): the allocator hands a chunk's bricks of one bin consecutive units within the sync
  (a per-sync cursor ahead of the free list), so a run spans a chunk's bricks of that bin and
  the copy commands fall with it. (b) changes `PoolAlloc`'s placement, which
  `gpu_mirror_alloc` pins by its credit model (`alloc.rs`), so (b) is an architect amendment,
  not a dev call. **(c)**, the persistent mapped ring of our own (ADR-0022's Alternative C),
  is named here as the rejected alternative; it is not built unless (a) and (b) both miss,
  and then it takes the ADR named in the header first.
- **Files touched:** `crates/svet-render/src/gpu_world/stage.rs`, `gpu_world/lights.rs` (the
  lights' writes join the groups), `crates/svet-render/tests/gpu_mirror_image.rs` (bytes
  identical), `crates/svet-render/tests/gpu_mirror_alloc.rs` (the count), `docs/plans/logs/0117.md`.
- **Done when:** A CPU test on the recording belt: a sync that stages 300 one-brick runs across
  4 bins, 20 records and 3 table runs allocates **at most one belt slice per flush group** (at
  most `BIN_COUNT + 3` a sync, against 323 before) and records one copy per run, and every
  destination's bytes equal the per-run belt's (the oracle: the belt as it is today, kept in
  the test behind the writer trait), under 1 s on lavapipe, in the gate. `gpu_mirror_image`'s
  existing byte-identity tests pass unchanged (the mirror read back equals a fresh upload),
  each under 5 s on lavapipe (the binary's current readings are the reference), in the gate;
  `svet-dst`'s mirror oracle scenario passes. The quiet cave, two runs alternated against
  Phase 1's tip: `belt copy`'s self total per frame under 0.5 ms (1.93 at the window), `sync`
  p50 lower by at least 1.0 ms, `belt_copies` under 50 a frame (about 2 430), `alloc` p99 not
  higher than Phase 1's by more than 0.3 ms.
- **Expected cut (a guess):** 1.4 ms of the main thread's frame mean on the cave.
- **Stop rule:** (a) lands under 50 copies a frame but `belt copy`'s self total falls by less
  than 0.5 ms: the cost is per byte, not per call (ADR-0022's Outcome said as much of the
  mapped write); stop at the reading, keep (a) only if `sync` p50 still fell by 0.5 ms, else
  revert it and keep the count.
- **Beside the lanes:** yes; `stage.rs` and `lights.rs` are no open plan's.

### Phase 3: `alloc`'s self time attributed, then its largest child halved
- **Owner skill:** dev
- **What:** Phase 1's sub-scopes name where `alloc`'s 3.3 ms goes: the store lock's wait (a
  worker holding a chunk's write lock during the sync), `need` (`upload_set` allocates a
  `Vec<bool>` per record, twice: in `need` and again in `upload_record`), `pack`
  (`pack_brick` per brick when no slot image is usable, or the image's words copied), `stage`
  (the run's `extend_from_slice`), the emitter scan (`mats.emits` over every brick of a record
  with no image), `note_lights` and the rescan set, the records' entries, and the per-record
  `HashMap` and `BTreeSet` traffic (`recs.mirrored`, `window.pending`, `field.*`). This phase
  takes **the largest child named in Phase 1's table** and cuts it, with the obvious fixes
  first: the `upload_set` computed once and reused (a `Vec<bool>` kept across syncs), the
  emitter scan skipped where the image or the kept record already answers it, a lock wait
  moved out of the sync by taking the chunk's read lock only for the copy. Nothing here
  changes which bytes reach the mirror.
- **Files touched:** `crates/svet-render/src/gpu_world/slot.rs`, `gpu_world/window.rs`,
  `gpu_world/mod.rs` (at its cap: a new helper goes to a sibling), their tests,
  `docs/plans/logs/0117.md`.
- **Done when:** A CPU test on the changed function states its claim with an exact value: for
  the `upload_set` reuse, a record of 512 bricks with 7 dirty and no band yields a set of
  exactly those 7 and allocates no new `Vec` across 100 calls (the counting allocator of Plan
  0091 Phase 6 under the feature, or a capacity check on the kept `Vec`); for a lock change,
  `gpu_mirror_schedule`'s tests pass unchanged. `gpu_mirror_image` and `gpu_mirror_alloc` pass
  unchanged (bytes and placement identical), each under 5 s on lavapipe, in the gate. The quiet
  cave, two runs alternated against Phase 2's tip: `alloc` self p50 at most half of Phase 1's
  (about 1.65 ms if Phase 1 reads the window's 3.3), its p99 under 3.0 ms (the line `docs/nfr.md`
  section 2 holds; 4.88 at Plan 0111's close), `sync` p50 lower by at least 1.0 ms.
- **Expected cut (a guess):** 1.5 to 1.7 ms of the main thread's frame mean on the cave.
- **Stop rule:** Phase 1's table shows no child over 30 % of `alloc`'s self (the cost is
  spread over a hundred small things): stop at the reading, and the backlog's "The sync's
  `alloc` stage" gains the table as its attribution.
- **Beside the lanes:** yes.

### Phase 4: `light_place`'s wanted set kept in order across syncs
- **Owner skill:** dev
- **What:** `place_lights` (`gpu_world/lights.rs`) collects every chunk inside the radius
  whose range is unplaced or dirty into a `Vec<Wanted>` and sorts it by `(d2, coord)` at every
  sync where anything is stale, a focus moved or a chunk waits; in a glide that is every sync.
  The lever the backlog names (Plan 0096's leftovers, first item; Plan 0107's Phase 6 text,
  not run): keep the wanted set as an ordered set keyed by `(d2, coord)` across syncs, insert a
  chunk when it becomes wanted (a dirty mark, an arrival, a release, a refusal), remove it when
  it is placed clean or leaves the radius, and rebuild it only when the focus chunk or the
  held radius moves (every `d2` changes then). `flush_dropped_lights` (the other call a frame)
  is read in the same table and cut here only if it is over 0.3 ms.
- **Files touched:** `crates/svet-render/src/gpu_world/lights.rs` (at 910 of 1200 lines; the
  ordered set may go to a sibling `lights/wanted.rs`), `gpu_world/lights/tests.rs`,
  `apps/flythrough/tests/gpu_lights.rs`, `docs/plans/logs/0117.md`.
- **Done when:** A CPU test over a seeded sequence of 2 000 sync inputs (arrivals, dirty
  marks, releases, 20 focus moves) on a device-less `LightMirror`: the ordered set's order at
  every sync equals a fresh collect-and-sort's (the oracle kept in the test), and the sort count
  equals the focus-move count (20), under 1 s on lavapipe, in the gate. `gpu_lights`' existing
  tests pass unchanged (the light buffer's samples and ranges are identical to the frame), each
  under 5 s on lavapipe, in the gate. The quiet cave, two runs alternated against Phase 3's
  tip: `light_place` self p50 under 1.0 ms and p99 under 2.0 ms (3.3 and 6.9 at the window;
  the backlog's own bar was "under 2 ms in a glide that evicts"), `sync` p50 lower by at least
  1.5 ms.
- **Expected cut (a guess):** 2.0 to 2.5 ms of the main thread's frame mean on the cave;
  nothing on the outdoor, whose `light_place` reads about 0.
- **Stop rule:** Phase 1's `wanted` sub-scope reads under 50 % of `light_place`'s self (the
  cost is the walk's writes or `flush_dropped_lights`): take the named one instead if it has an
  obvious cut, else stop at the reading.
- **Beside the lanes:** yes.

### Phase 5: `update`'s spikes off the render thread
- **Owner skill:** dev
- **What:** `Streamer::update` (`crates/svet-world/src/stream/mod.rs`) takes the workers'
  queue lock and, on a focus step, shifts the job list (`shift_queue`) or rebuilds it on a jump
  (`rebuild_jobs`), then refocuses the far field's clip under the same lock. Its p50 is 1 us
  and its p99 11.5 ms: a spike when the focus crosses a chunk, which is either the shift's own
  work or a wait behind a worker holding the lock. Phase 1's dump tells which (a spike with a
  worker's `generate` scope overlapping it is the wait). Plan 0111's Phase 6g, not run, is the
  mechanism for both: `update` hands the new focus to a slot the workers read
  (`Mutex<Option<Refocus>>` beside the queue, held for a store only) and the next worker to
  take the queue lock applies the shift or rebuild before it pops; the render thread never
  takes `shared.queue`. The far field's clip refocus moves with it. **Determinism:** the
  eviction set and the job order are unchanged, only the frame a shift is applied in, which
  already depends on the workers' timing; `svet-world` reads no clock and spawns no thread for
  this (the workers exist); `scripts/check-determinism.mjs` passes.
- **Files touched:** `crates/svet-world/src/stream/mod.rs`, `stream/residency.rs`,
  `stream/workers.rs`, `stream/clip.rs` (the refocus call site), their tests,
  `crates/svet-dst` (the streamed scenario's invariants unchanged), `docs/plans/logs/0117.md`.
- **Done when:** A CPU test: a focus step while a test thread holds the queue lock returns from
  `update` (a hang is the failure, under nextest's timeout; no clock is read), and the queue
  holds the shifted keys once the lock is released and a worker ran; the `stream-oracle` sweep
  test and `svet-dst`'s streamed spill scenario pass unchanged, each under 2 s on lavapipe, in
  the gate. The quiet cave, two runs alternated against Phase 4's tip: `update` p99 under 2.0
  ms and max under 5 ms (11.5 and 14.4 at the window), `poll` p50 and p99 not higher than
  Phase 1's by more than 0.3 ms (the shift's work moved, not doubled), `full residency after`
  within 10 % of Phase 1's.
- **Expected cut (a guess):** 0.8 ms of the main thread's frame mean on the cave, and the
  `update`-led spikes gone.
- **Stop rule:** `update`'s spikes are the shift's own work (no worker overlaps them) and under
  2 ms once Phase 1's quiet run reads them: stop at the reading, since the bar is met without a
  mechanism.
- **Beside the lanes:** yes; Plan 0033's world half has merged, and the look track's render
  half touches no `stream/` file.

### Phase 6: The queue step on the render thread, and the bake thread's forget and census
- **Owner skill:** dev
- **What:** Two halves, each with its bar. **The render thread's share (3.66 ms a frame):**
  `setup` (0.97 ms) builds the step's message: `hold_lights`, the parameters, a **bind group
  created every frame** (`queue_world_bind`; a resource re-created per frame is a finding by
  the best practices), the mirror's notes for the shadow (the backlog's "The mirror's notes
  for the bake's shadow: a whole read on the render thread"), the inbox and the lists' report;
  the step's self (2.64 ms) is `render_frame`: the outbox taken, the write lists applied
  through `PoolApplier` (one `queue.write_buffer` a write), the submits issued, the message
  sent under the inbox lock. This half caches the bind group while the mirror's buffers are
  the same (rebuilt on a shard or records resize, which the mirror already signals), and takes
  the largest of the rest that Phase 1's dump names. **The bake thread's spikes:** `forget`'s
  53 ms is `Sealed::prune` (a retain over every verdict and the workers' shell map under its
  lock, once the map passes `2 x mirrored + 8192`) or `relist_zeroed`; `census`'s 17 ms is
  `cand_of` over the whole pool plus `view_census`, `refresh_waiting` and
  `view_reach_census`. The prune is sliced: at most `PRUNE_PER_STEP` verdicts walked a step
  (a constant the dev sets from Phase 1's verdict count; 4 096 is the guess), the walk kept
  across steps, so no step pays the whole map; the census is capped the same way or run on a
  stride, whichever Phase 1's rows say costs less, with the drain's set (ADR-0080 rule 3)
  still refreshed every census. **Whether a bake-thread spike reaches the frame** is Phase
  1's `waited` reading: if the render thread never waited and the inbox never grew past two
  messages during a spike, the spikes cost the bake thread's throughput, not the frame, and
  the bar is only the thread's.
- **Files touched:** `crates/svet-render/src/frame/baked.rs`, `frame/bake_thread.rs`,
  `bake/queue/sealed.rs`, `bake/queue/open.rs`, `bake/queue/step.rs`, their tests,
  `apps/flythrough/tests/gpu_queue.rs`, `docs/plans/logs/0117.md`.
- **Done when:** CPU tests: a sliced prune over 20 000 verdicts with 5 000 mirrored walks at
  most `PRUNE_PER_STEP` a step and, after `ceil(20 000 / PRUNE_PER_STEP)` steps, holds the
  same map as the one-shot prune (the oracle kept in the test); a bind group cache rebuilds
  exactly once across 100 frames with one resize in them (a counting device wrapper, or the
  `wgpu_call` tally the step already keeps); each under 1 s on lavapipe, in the gate.
  `gpu_queue`'s gate-tier tests pass unchanged (the store bit-identical to lockstep), under 10 s
  each on lavapipe. The quiet cave, two runs alternated against Phase 5's tip: the render
  thread's `queue step` total p50 under 1.5 ms (3.66), its `setup` under 0.3 ms (0.97); the
  stutter run (Phase 1's shape): the bake thread's `forget` max under 10 ms (53) and `census`
  max under 5 ms (17), the main thread's max under 33.3 ms, and the `slow frame:` lines name no
  queue-led frame over 33.3 ms; the in-view settle (`in view landed`, Plan 0099's line) within
  10 % of Phase 1's.
- **Expected cut (a guess):** 2.0 ms of the main thread's frame mean on the cave, and the 21 s
  stutter under two frame lines.
- **Stop rule:** the render half's bind group cache and the named largest cut leave `queue
  step` over 2.5 ms p50: stop at the reading; the architect decides whether the lists' apply
  is the next plan (it is ADR-0083's shape, a plan's change, not a phase's). The bake half:
  Phase 1 read no spike quiet: skip, the reading stands.
- **Beside the lanes:** yes; no open plan edits `bake/queue/` or `frame/baked.rs`.

### Phase 7: The outdoor's `books` made incremental, the settle's lever (mandatory, measured first)
- **Owner skill:** dev
- **What:** Mandatory (owner, 2026-12-01), but measured first: Phase 1's quiet outdoor
  reading names `books`' share of the bake step and whether the in-view landed time tracks the
  step's mean; if `books` reads under 1.0 ms p50 there, the phase records that and does no fix. `Books::of` (`bake/queue/books.rs`) runs after every bake step and **clones
  `store.blocks` whole** and builds five sets from the queue, 2.8 ms p50 and 6.9 p99 of an
  11 ms outdoor step: the thread's second-largest cost, and every ms of the bake step is
  settle time (the forest's in-view landed at 17.9 and 19.0 s against 10 on the RTX, Plan
  0099's miss; the owner's rule is no waiting for light, 2026-11-20). The snapshot becomes
  incremental: the blocks map shared through a persistent structure or an `Arc` with a change
  list applied by the reader, and the sets rebuilt from the step's own changes rather than from
  the whole queue; the render thread reads the same answers.
- **Files touched:** `crates/svet-render/src/bake/queue/books.rs`, `bake/link.rs`, their tests,
  `docs/plans/logs/0117.md`.
- **Done when:** A CPU test: over a seeded sequence of 1 000 steps of block inserts, removes and
  class changes, the incremental books equal `Books::of`'s full build after every step (the
  oracle kept), under 2 s on lavapipe, in the gate. The quiet outdoor, two runs alternated
  against Phase 6's tip: `books` p50 under 1.0 ms (2.8), the bake step mean lower by at least
  1.5 ms, and the in-view landed time (`in view landed`, the forest at 15:00) not higher than
  Phase 1's; if it falls, the figure goes to `docs/nfr/02-frame-budget.md`'s settle table.
- **Expected cut (a guess):** 1.8 ms of the bake step's mean, about 15 % more steps a second;
  the forest's in-view landed from about 18 s toward 15. Nothing on the main thread.
- **Stop rule:** `books` under 1.0 ms but the in-view landed time unchanged within noise: keep
  the cut (it is throughput) and record that the settle is bound elsewhere (the order, ADR-0048,
  as Plan 0099 read).
- **Beside the lanes:** yes.

### Phase 8: The readings against the lines, the tip's gate, the docs
- **Owner skill:** dev
- **What:** The whole against the lines: three quiet dumps of the cave and three of the
  outdoor at the tip, ranked `--against` Phase 1's, the same table as Phase 1 with a column
  per phase kept; the stutter run again. `docs/nfr.md` section 2 gains the readings (the main
  thread's frame mean and max on the cave against the 16.6 and 33.3 lines; `sync`, `alloc`
  p99 against 3.0, `light_place`, `update`, the render thread's `queue step` against the line
  Plan 0091 Phase 13 states; the bake thread's maxes), the rows in `docs/nfr/02-frame-budget.md`;
  ADR-0022's Outcome gains its dated entry for Phase 2; the backlog entries this plan took are
  closed with the figure ("The sync's `alloc` stage", "Plan 0096's leftovers" item 1, "Plan
  0111's leftovers" 6g and `alloc`, "The mirror's notes for the bake's shadow" if Phase 6 took
  it). The gate tier at the tip (`cargo nextest run --profile gate`), clippy, fmt, deny,
  `check-determinism.mjs`.
- **Files touched:** `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/backlog.md`,
  `docs/adrs/0022-*.md` (Outcome only), `docs/plans/logs/0117.md`.
- **Done when:** the cave's main-thread `frame` mean at or under 16.6 ms and its max under
  33.3 ms over 240 quiet frames in at least two of three runs (the third within 1 ms of the
  line), or the miss is disclosed with the scope that holds it; the sum of the kept phases'
  cuts against Phase 1's table is at least 4.0 ms of the cave's frame mean; the outdoor's
  main-thread frame mean not higher than Phase 1's by more than 0.3 ms (nothing regressed the
  cheap scene); the gate green at the tip with every named test in it; the four doc gates exit
  0.

## Data shapes

```rust
// illustrative
/// The runs a sync stages, gathered for one belt allocation a flush group (Phase 2a).
pub(super) struct RunGroup {
    bytes: Vec<u8>,                       // kept across syncs; grows once
    runs: Vec<(Dst, u64, u64, u64)>,      // destination, dst offset, src offset, len
}

/// The light placement's wanted set, ordered across syncs (Phase 4).
pub(super) struct WantedSet {
    by_dist: BTreeSet<(i64, [i32; 3])>,   // (d2 to the focus, coord)
    walked: Option<(ChunkCoord, i64)>,    // the focus and radius it was built for
}

/// The refocus a worker applies before it pops (Phase 5).
pub(super) type Pending = Mutex<Option<Refocus>>;
```

`SyncStats` gains `belt_copies: u64` (Phase 1). No GPU buffer, binding or shader changes: the
mirror's bytes are identical before and after every phase, which `gpu_mirror_image` and
`svet-dst`'s mirror oracle assert.

## Budgets

`docs/nfr.md` section 2, the Floor profile:

| Figure | Line | Phase 8 window (2026-12-01, HUD on, not quiet) | This plan's bar | How the close measures it |
|---|---|---|---|---|
| The cave's main-thread frame, mean | 16.6 ms (the frame line, read on the CPU side) | 19.2 ms | at or under 16.6 in 2 of 3 quiet runs | `--profiler-dump`, `--source cave --glide 300`, headless, release, RTX 3080 Laptop host, three runs |
| The cave's main-thread frame, max in 240 quiet frames | 33.3 ms (two lines) | 38.7; 110 at the 21 s stutter | under 33.3, the stutter run included | the same, plus the stutter run |
| `sync` (the streaming line) | 1.0 ms | 10.8 | a recorded miss, lower by at least 4 ms | the same dumps |
| `alloc` p99 | 3.0 ms | 4.07 (4.88 at Plan 0111's close, 2560 x 1440) | under 3.0 | the same dumps |
| `light_place` self p50 / p99 | none (the backlog's "under 2 ms in a glide that evicts") | 3.3 / 6.9 | under 1.0 / 2.0 | the same dumps |
| `update` p99 / max | none | 11.5 / 14.4 | under 2.0 / 5.0 | the same dumps |
| The render thread's `queue step` p50 | provisional 1.0 ms (Plan 0091 Phase 13 states it) | 3.66 | under 1.5 | the same dumps |
| The bake thread's `forget` / `census` max | none | 53 / 17 | under 10 / 5 | the stutter run |
| The outdoor's `books` p50 (Phase 7) | none | 2.8 | under 1.0 | `--profiler-dump` on the outdoor, three runs |
| In view landed, the forest (Phase 7) | RTX at most 10 s | 17.9 and 19.0 s (Plan 0099) | not higher; a fall recorded | Plan 0099's protocol, `docs/nfr/02-frame-budget.md` |

Memory: the run groups' `Vec<u8>` is at most a sync's staged bytes (2 MiB of units plus a
frame's records; ADR-0022's chunk is 4 MiB), kept across syncs; the ordered wanted set is one
entry per wanted chunk, which the `Vec` already held. Nothing grows with the world. Section 7's
soak line (10 s on lavapipe) bounds every test named; none is born soak.

## Risks & open questions

- **The window's numbers are not the quiet numbers.** Phase 8's dump had the HUD on and other
  processes alive; Phase 1 re-reads everything quiet and headless, and every bar is against
  Phase 1. If the quiet cave already reads under 16.6 ms, the plan's frame bar is met at Phase
  1 and the phases keep their scope bars only, which the architect re-reads before the fix
  phases start (one amendment, not a renegotiation).
- **ADR-0022's Outcome warned that the mapped write is not free.** If Phase 2a's one allocation
  a group leaves the per-byte cost, the 1.4 ms is per byte and the lever is bytes (Plan 0107's
  slot image, a setting) or the memory type, not calls; the stop rule keeps the count.
- **Phase 2b touches the allocator's placement**, which `gpu_mirror_alloc` pins by a credit
  model; it is an architect amendment, never a dev call.
- **Threading.** Phase 5 hands a refocus to the workers: the slot is held for a store, no lock
  is held across a generation, and the eviction set and order are unchanged (the oracle sweep
  test asserts it). Phase 6 slices a prune under the seal lock, which the workers also take:
  the slice bounds the hold. Phase 7 shares the blocks map across the thread boundary:
  ordered data, applied at the render thread's one point (ADR-0083's rule).
- **Determinism.** `svet-world` is touched only by Phase 5: no clock, no new thread, integer
  coordinates; `check-determinism.mjs` and `svet-dst`'s streamed scenario are the gates.
- **GPU.** No shader, binding or buffer change; `gpu_mirror_image` and the mirror oracle hold
  the bytes identical. The cave's `gpu:hit` p99 of 13.5 ms is a GPU stutter this plan reads in
  Phase 1's table and leaves to Plan 0110 and the backlog.
- **The 21 s stutter may not reproduce quiet**, since Plan 0111 found the quiet cave printed no
  slow frame. Phase 1's stutter run decides; the window's reading (110 ms) stands either way.
- **Owner question 1, answered 2026-12-01:** Phase 7 stays in this plan and is mandatory,
  measured first ("keep phase 7 as mandatory, but under question - measure first").

## What this plan does NOT do

- **No shader or GPU-side change.** The hit pass's p99 (13.5 ms in the cave), the light pass,
  FSR 2 and the a-trous are Plan 0110's (shader math) or the backlog's; this plan reads them in
  Phase 1's table and stops there.
- **No move of `sync` to a thread**, and no change to ADR-0083's split (the lists' apply stays
  on the render thread); a plan of its own if Phase 6's stop rule fires.
- **No rewrite of the landing fade** (the backlog's "The landing fade rewrites every fading
  block each step for 16 frames"): the bake thread's largest steady stage on the cave (`fades`
  1.29 ms p50), but a shader fade is an ADR of its own.
- **No strip flush for the column map** (Plan 0111's 6h cut half): `columns.rs` is Plan 0033's
  render half's.
- **No change to the streaming line's 1.0 ms**, which stays a recorded miss; the close states
  the reading.
- **No Windows run, no RENOIR reading:** the host CPU is one machine, and no GPU work changes.
- **No `poll` phase:** its 1.3 ms p50 is read in Phase 1 and left for the backlog unless Phase
  5 moves it, since its work (arrivals applied under the store lock, the sweep) is Plan 0111
  6f's shape, already landed.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions:
> no pass list, no self-assessment. Deviations and unmet done-whens are **always** disclosed.
> Keep it shorter than `## Implementation phases`. Readings, gate counts, attempts, sweeps and
> resume notes go to the plan's readings log, [`logs/0117.md`](../logs/0117.md) (started from
> `templates/readings-log.md`), and this section links it once it exists.

Readings: [`logs/0117.md`](../logs/0117.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: the measuring spike | dev | done; readings loaded (load 21 to 31), the quiet table owed; the stutter not identified under load; scopes added beyond the plan's list (see log) | 4c0b2875 |
| 2: the belt's copies coalesced | dev | stopped at the reading; (b) declined by the 2026-12-02 amendment; (a) built, reverted on loaded pairs; the count stays | 35cd6002 |
| 3: `alloc` attributed, its largest child halved | dev | done; `note columns` cut (the slot image's column sheet, code in 49b65dca), kept by three quiet pairs against the amended bars; the count `chunks`, `time_deferred_chunks` and `pending_chunks` added; Phase 1's quiet table in the log | a094dfa2 |
| 4: `light_place`'s wanted set in order | dev | 4a done: counts and sub-scopes, three quiet cave runs read churn and fragmentation both; the mechanism waits for the architect's amendment | 6e24eb8e |
| 5: `update`'s spikes off the render thread | dev | counts only: `Streamer::last_update`, the spike lines; three quiet cave runs read every spike a step whose time tracks the chunks evaluated (r 0.984), the clip's jobs 0 | b8dbad3c |
| 6: the queue step's render share, the forget and census | dev | 6a render half done (145e771f): the step fully named (`light notes` all of `setup`, the frame's early submit 1.5 ms of the step's self); 6b kept by three quiet pairs (e0a514ac): the notes' column reads answered from the flushed tiles (`setup` p50 1.09 to 0.39 ms); the bake half: sub-scopes (175e9cee), the prune sliced and kept (its largest walk 6.99 ms against 78.7), the census stopped at its reading (`view census` max 14.6 ms; owner question) | committed with this row |
| 7: `books` incremental (measured first) | dev | stopped at the reading: `books` p50 about 1.4 ms, its fix due; the step-mean bar (1.5 ms) is over `books`' whole 1.1 ms a frame (owner question) | 175e9cee (scopes) |
| 4b: the victim that makes the fit | dev | wip, no call: the quiet batch's runs (this boot) evict and refuse nothing on either arm, so bars (2) and (3) read a cost that does not occur; `light_demand` added; re-read in a run that evicts (log, "The quiet batch, read") | 43e0c34f |
| 5b: the shift's evaluation made cheaper | dev | kept by three quiet pairs: the slope of `update` over `eval` 0.43 to 0.57 to about 0 us a chunk, `stream: request chunks` max 6.1 to 7.4 to 2.3 to 2.4 ms, -0.23 ms a frame (median) | 9d4e8e43 (code); committed with this row |
| 6c: `view census` made cheaper, same counts | dev | kept by three quiet pairs: `view census` max 0.94 to 1.02 to 0.23 to 0.35 ms (-67 % median), counters equal by the oracle, `wait` 0; this boot's census never spikes, so the stutter runs (loaded) read 0.73 / 0.15 ms and (c) stands on the earlier 21.25 ms | 16dfcfd4 (code); committed with this row |
| 7a: `books` cut where the reading put it | dev | kept by three quiet outdoor pairs: `books` p50 a call 1.34 to 1.40 to 0.48 to 0.49 ms, the bake step -0.83 to -1.18 ms a frame, the landing within 1.4 %; `gpu_queue` 15 passed quiet | ed3097f6 (code); committed with this row |
| 8: the readings against the lines | dev | readings taken in this boot's regime (log); rule 7b voids 5b pair 1, 6c pair 2 and 8a pair 2 (the hot CPU), the calls stand on the rest; the cave's 16.6 and 33.3 lines owed: a thermal-gated rerun of 8b (orchestrator); the outdoor's rise is Phase 1's binary's too; 5 ms against 6 unreadable here (owner question); nfr rows proposed in the log; the tip's gate follows | fd90d03d, committed with this row |

### Notes

- Phase 1: the scope names follow Plan 0091 Phase 9's table (`apps/flythrough/src/profiler/names.rs`, a file outside the phase's list, gains a row per new scope); the log's Phase 1 section maps the plan's names to the tree's.
- Phase 1: `run.json`'s sync block is `apps/flythrough/src/report.rs`' `SYNC_FIELDS`, not `profiler/report.rs`.
- Phase 1: scopes beyond the plan's list (`take image`, `fit chunk`, `drop image`, `note columns`, `upload set`, `write bricks`, `record entries`), added after the first reading left 67 % of `allocate slots`' total unnamed.
- Phase 1: there is no writer trait over the belt; the `belt_copies` test is a lavapipe test in `gpu_mirror_alloc` against `writes`, counted at the call sites.
- Phase 1: every run was taken at a 1-minute load of 21 to 31 (three lanes building); the plan's quiet table is owed.
- Phase 2: (a) missed `sync` p50 lower by 1.0 ms in both loaded A/B runs and was reverted; the commit carries the reading only.
- Phase 3: `SYNC_FIELDS` also gains `pending_chunks`, beyond the amendment's two; the quiet A/B's base is `live/bin/flythrough-p1c` (Phase 1's tip plus the count), not `flythrough-p1`; the cut's code is in `columns.rs`, `image.rs` and `image/tests.rs`, outside the phase's list; `report.rs`' tests moved to `report/tests.rs` (the file was at its cap); `tests/path.rs`' pinned sync line gained the count's part.
- Phase 4a: `WriteWalk::refuse` takes the refused chunk's thinned count; the reading's binary also carries Phases 5 and 6a's counts and scopes (one binary, three runs, for the three readings); `write lights`' 1.0 ms test is read on its cost before the sub-scopes (its self now 0.18 to 0.24).
- Phase 5: `run/frame.rs` (outside the phase's list) files the counts with the frame; the reading reuses Phase 4a's three runs.
- Phase 6a: scopes in `bake/link.rs` and `run/queue.rs`, outside the phase's list; `residency` and `listing census` read 0.00 and removed; `gpu_queue`'s two slowest tests read 10.8 and 11.0 s against the 10 s Phase 6 names for its gate tests.
- Phase 6b: the amendment's named cut (the notes from the change lists) was already the code; the cut taken is the notes' column reads from the flushed tiles, in `gpu_world/columns.rs` (outside the phase's list; Plan 0033's file), with `ColumnMap`'s CPU state split to `ColumnSheets`; `profiler/names.rs` gains the rows of 6a's bake half and Phase 7's reading scopes in the same commit.
- Phase 6b: `gpu_queue`'s `a_dig_is_never_withdrawn` read 10.9 s, a third test over the 10 s line.
- Phase 6a bake half: `bake/seal.rs` and `bake/seal/tests.rs` (outside the phase's list) gain `Shells::keys` and `Shells::remove` and lose `Shells::prune`; `PRUNE_PER_STEP` is the plan's guess, 4 096 (Phase 1 read no verdict count); the walk's times come from a live-only build, not the dump (no walk fell in the dump's frames).
- Phase 6a bake half: the census bar (`census` max under 5 ms) is not met; no cut made (owner question).
- Phase 7: no cut made; the bake step's 1.5 ms bar is over `books`' whole cost quiet.
- Phase 4b: `light_demand` counts the walk's wanted chunks left unplaced at its end (a written chunk is in the live samples already).
- Phases 4b to 7a: built and tested on a loaded machine (three lanes); every keep-or-revert waits for `live/quiet-batch.sh`; the gpu binaries ran from `cargo nextest archive` files, loaded.
- Phase 6c: `bake/faces.rs` (`PreparedMasks::dirs`), `queue/tiers.rs` (`count_at`) and three test constructors, outside the phase's list; the cut named by a loaded attribution run (`need samples` 88 % of `view census`).
- Phase 7a: `bake/store.rs`, `queue/mod.rs`, `queue/step.rs`, `queue/sealed.rs`, `queue/reach.rs` and `split_tests/start.rs`, outside the phase's list; `Books::bytes` counts every sealed verdict, not only the sealed ones.
- Phase 1: the quiet table is taken (Phase 3's base arms plus `live/p1q/`); the frame stutter did not reproduce quiet (no main-thread frame over 60 ms; the bake thread's `forget unheld` reached 51.5 ms with the render thread never waiting).
- Quiet batch (2026-12-02): every run of this boot sits in another regime than the boot before's (a pre-roll about four times longer, the workers' image cap full, 3 chunks a sync packed on the main thread); both arms of every pair are in it (log, "The quiet batch, read").
- Phase 4b: neither kept nor reverted: no run of either arm evicted or refused, so its bars read a cost that does not occur; the phase stays wip.
- Phase 6c: the stutter runs were taken loaded after the batch (load 5 to 66); the in-view settle is not printed by these runs and was not read.
- Phase 7a: `books` runs once a frame in this boot (0.76 to 0.78 in Phase 7's runs).
- Phase 8: `docs/nfr.md` and `docs/nfr/02-frame-budget.md` are not edited; their rows are proposed in the log for the close review (the orchestrator's brief), since this boot's readings are a second regime. "Plan 0111's leftovers" 6g was not taken by this plan and stays open; the backlog gains the image cap's cliff. The outdoor split's two runs were taken loaded (load 38 to 66).
- Phase 8: the frame means of the batch's runs are bimodal with the CPU's temperature (Tctl 94 C under load; the orchestrator's finding); per lane rule 7b the calls are judged on each phase's own scopes, and 8b's rerun is the orchestrator's, gated by `quiet-gate.sh`.

### Close triggers

_(Facts for the architect. No recommendations, and no suggested version bump.)_

- **What shipped:** feature / fix-only / docs-chore-only
- **Public API changed:** types, traits, functions, shader interfaces, config (list them, or none)
- **Budget readings:** each `nfr.md` figure touched, with its measured value, machine and commit
- **Gate at the tip:** the commands run (build, nextest, doctests, clippy, fmt, deny), exit codes, test counts
- **Outstanding `human` phases:** which, or none

## Followups

- The streaming line (1.0 ms) against a `sync` that reads about 7 ms after this plan if every
  bar lands: the next sync plan's question is bytes (the slot image as the default, Plan 0107's
  setting) or the line.
- `poll`'s 1.3 ms p50 on the cave, read in Phase 1.
- The landing fade as a shader fade (the backlog's entry), the bake thread's largest steady
  producer.
- **Added by the 2026-12-02 amendment** (backlog entries owed on main, since this lane's commit
  stages the plan only): the stream refocus applied on the workers (Phase 5's mechanism as
  first written; a threading change in `svet-world`, an ADR and a plan of its own); Phase
  2(a)'s run groups as a throughput item (the source kept under the lane's
  `live/p2-reverted/`; about 0.4 ms a frame inside the budget, frame-neutral by the loaded
  pair); the light buffer's churn mechanism if Phase 4a attributes it and this plan does not
  take it.

## Amendment from Phases 1 to 3's readings

**Amended 2026-12-02 (architect; the owner reviews in the morning).** A code reading of the
mirror's sync, the pool allocator, the light placement, the streamer's refocus and the queue
step's setup, against `docs/plans/logs/0117.md`'s Phase 1 to 4 sections. It decides only what
the readings decide; the product calls are the owner questions at its end. **Related ADR
added:** [ADR-0089](../../adrs/0089-the-streamed-mirrors-sync-takes-a-6-ms-budget-a-frame-on-top-of-the-workers-slot-image.md)
(the sync's 6 ms time budget), which this plan did not name and which explains Phases 2 and 3.

### What the readings decide: the sync's time budget pins the stages before it

The fly-through's streamed mirror syncs under `--sync-ms 6` (ADR-0089; `cli/parse.rs`'s
`SYNC_MS`, restored after the pre-roll by `restore_sync_budget`). `GpuWorld::sync_into` runs
`select chunks`, then `allocate slots` (the upload loop), and reads the budget there only
(`window.rs`, `time_spent` after each chunk sized and each chunk written); `place lights` and
the final `belt copies` (the bins' last runs, the records, the table, the column tiles) run
after it, unbudgeted. While chunks are pending, which a glide keeps true, `select chunks` plus
`allocate slots` spend the budget and stop. Phase 1's figures say so: per frame, 1.17 + 4.93 =
6.10 ms (cave-1), 1.43 + 4.93 = 6.36 (cave-2), 1.14 + 5.13 = 6.27 (cave-3), at one sync a frame
(239 syncs in 240 frames): the 6 ms budget plus the chunk that crosses it.

So a cut inside those two scopes buys **more chunks a sync, not a lower `sync` p50 or frame
mean**, and that is what Phases 2 and 3 read:
- **Phase 2 (a):** the belt's self fell 1.18 to 0.28 ms a frame, but the part of it inside the
  budget (the bricks' runs, 0.55 ms a frame under `stage slot` in cave-1) went to more chunks,
  and the group drain at the sync's end, after the budget, added 0.65 ms (`mirror sync: belt
  copies` 0.90 / 0.92 to 1.58 / 1.55), while `place lights`' own writes, also after the budget,
  fell by 0.3 to 0.6 (3.49 to 3.17, 3.58 to 2.95). Net: the sync about flat, as read.
- **Phase 3:** `note columns` fell 1.61 to 0.25 ms a frame, `allocate slots` total 5.11 to
  4.26, `write bricks` self rose 1.20 to 1.36 (more bricks written), the sync p50 flat.

This is an attribution from scopes and code, read loaded. **It is confirmed by a count before
any keep-or-revert reads on it** (Phase 3's first step below): if the quiet cave's
`time_deferred_chunks` p50 is 0 and its `pending_chunks` p50 is 0 (the budget does not bind),
this section's reading is void, the lane stops and the architect is told.

**The consequences.** A phase that cuts inside `select chunks` or `allocate slots` is read by
**the in-budget cost a chunk** (those two scopes' totals a frame over the chunks written a
frame) and the chunks a sync, never by the `sync` p50, which it cannot move while chunks are
pending. A phase that cuts after the budget (`place lights`, the final `belt copies`, the queue
step, `update`, `poll`) is read by the sync p50 and the frame mean as written. The frame's
lever over the in-budget cost is the budget itself, an ADR-0089 setting: owner question 1.

### The common rules, amended: keep-or-revert reads quiet runs only, three pairs

- **Quiet** means: the 1-minute load under 2.0 at each run's start and end (16 logical CPUs;
  Phase 1's runs read 21 to 31, Phase 2's 6 to 10, Phase 3's 13 to 17), no other lane's cargo,
  test or GPU process alive, the exclusive perf lock held, the load printed in the log.
- **Three pairs, alternated** (base, fix, base, fix, base, fix), the same two binaries, the
  command of Phase 1 (`--source cave --glide 300 --bake-thread on --frames 600`, the default
  `--sync-ms`). A bar is met when it holds in at least 2 of the 3 pairs **and** on the median of
  the three per-pair differences. Why three: the loaded base arms of one A/B differ by 118 us of
  `sync` p50 (Phase 2, 9 558 and 9 676) and the fix arms by 260 us (9 963 and 9 703); two pairs
  cannot tell a 0.3 ms change from that spread, and three give a median.
- **Loaded readings attribute, never decide.** They stay in the log as which scope moved. A
  phase whose code is ready while the machine is loaded commits as `wip` with its loaded pair
  and waits for a quiet window; it is not reverted on a loaded reading. Phase 2 (a) was reverted
  on loaded pairs; it is not reopened (below), because the budget reading explains its flat sync
  without the noise.
- The "two runs alternated" of every phase above reads "three quiet pairs" under this rule.

### Phase 2, amended: it closes at its reading; (b) is not built

**(b) declined, by arithmetic.** The pool allocator already gives a chunk's bricks long runs:
`drop_record` pushes a freed chunk's slots highest first so the chunk reusing them pops them
ascending (`mod.rs`), a fresh page's slots are handed out from a cursor (`alloc.rs`,
`take_page`), and `stage` extends a bin's run while units are consecutive (`stage.rs`). Phase
1's cave-1: 7 237 `stage slot` calls a frame over about 550 brick runs (0.55 ms of belt writes
under `stage slot` at Phase 1's 1.0 us a write, 1.18 ms over 1 169) is about 13 slots a run;
about 110 chunks a frame (`note columns`' calls) is about 5 runs a chunk across 13 bins, so a
chunk's runs are already about one per bin it uses. What (b) could still remove is the join
between chunks, at most those 0.55 ms, all inside the budget: at most 0.55 / 6.1 = 9 % more
chunks a sync, and 0 ms of the frame mean. Against that it changes `PoolAlloc`'s placement,
the `Fit` replay `gpu_mirror_alloc` pins, and the pool's high-water mark (a per-sync cursor
ahead of the free list takes pages while free slots wait). Not built.

**(a) stays reverted.** Net of the drain, it moved about 0.4 ms a frame inside the budget
(about 7 % more chunks a sync) and was frame-neutral by the loaded pair; it is a throughput
item for a later plan (Followups), not this plan's frame.

- **Done when:** the Implementation log's Phase 2 row reads "stopped at the reading; (b)
  declined by the 2026-12-02 amendment"; no code. `belt_copies` stays.

### Phase 3, amended: the count first, then the in-budget bar, read quiet

- **First, the count (no behaviour change):** `SYNC_FIELDS` (`apps/flythrough/src/report.rs`)
  gains `chunks` (`SyncStats::chunks`, records written a sync) and `time_deferred_chunks`, so
  the per-second `sync:` line and `run.json` carry them; `SYNC_N` follows. A CPU test in the
  report's tests: a series of syncs with `chunks` 3, 5, 7 reads p50 5. This count decides
  whether the section above stands.
- **Then the gpu binaries owed** by the resume notes (`gpu_mirror_image`, `_alloc`,
  `_schedule`, `_budget`, `_tiers`, the debug build asserting the image's sheet against the
  inline one), under the lock when it is free.
- **The bars, quiet, three pairs, `live/bin/flythrough-p1` against the cut:** (1) the in-budget
  cost a chunk lower by at least 15 %. Arithmetic: cave-1's 6.10 ms over about 110 chunks is
  55 us a chunk; the loaded cut of 1.36 ms is 12.4 us a chunk, 22 %; less `write bricks`' rise
  (0.16 ms, 1.5 us a chunk), 20 %; the bar leaves 5 points for the quiet read. (2) `note
  columns` under 0.5 ms a frame (1.54 at Phase 1). (3) Chunks a sync p50 not lower than base
  (expected higher, about 1 / 0.8 - 1 = 25 %, while the budget binds: a reading, not a bar).
  (4) `full residency after` not later than base by more than 10 %. (5) The `sync` p50 and the
  main-thread frame mean not higher than base by more than 0.3 ms.
- **Withdrawn:** `alloc` self p50 at most half of Phase 1's (Phase 1's sub-scopes left
  `allocate slots`' self at 0.19 to 0.23 ms a frame, not the 3.3 the bar was written against);
  `alloc` p99 under 3.0 ms (while chunks are pending `allocate slots` fills the budget less
  `select chunks`, about 4.9 ms a frame; Phase 8 reads the line, below); `sync` p50 lower by
  1.0 ms (in-budget, above).
- **Stop rule:** (1) misses: revert the cut, keep the count, record the reading.

### Phase 4, amended: the stop rule fired; a measuring step on the churn, no fix

The rule fired: `wanted lights` is 34 to 36 % of `place lights`' self, under 50 %. The ordered
wanted set is not built. The lane's counters (per sync, p50: 309 chunks written, 309 evicted,
471 refused, 1 370 to 1 580 free ranges after) make churn a candidate, and the code gives it a
possible cycle: `Ranges::place` evicts the farthest placed chunk beyond the writer's `d2` until a
first fit holds, the evicted chunk joins `wait` and is wanted again at the next walk, and after
a refusal `write_walk` still places farther chunks that fit a free range or the headroom, which
a nearer chunk may evict at the next sync. **No reading attributes it yet**: the counters do not
say whether a written chunk is a re-placement after an eviction, a dirty rewrite or a first
placement, nor whether a refusal is fragmentation (free samples enough, no run long enough) or
capacity (no free samples). `write lights` is after the budget, so a cut there is frame time.

**Phase 4a (dev): counts and sub-scopes, no behaviour change.**
- `SyncStats` gains, in `SYNC_FIELDS`: `light_replaced` (chunks written this sync that were
  evicted in the last `CHURN_SYNCS` = 8 syncs), `light_rewritten` (written chunks that held a
  range and were dirty), `light_first` (the other written chunks), the three summing to
  `light_chunks_written`; `light_free_samples` (free samples below the high-water mark) and
  `light_longest_free` (the longest free run) at the sync's end; `light_refused_free`
  (refusals while `light_free_samples` was at least the refused chunk's thinned count). The
  bookkeeping is device-less (in `Ranges` or beside it under `gpu_world/lights/`), fed by
  `write_chunk_lights`; its map of eviction syncs keeps only the last 8 syncs (about 309 x 8 =
  2 500 entries at the cave's p50).
- Sub-scopes under `mirror sync: write lights`, each with a row in `profiler/names.rs`:
  `release light range` (the release and the zeroing), `place light range` (the first fit, the
  victims, their ranges zeroed), `gather lights` (the samples collected, the power, the thinning).
- **Files touched:** `crates/svet-render/src/gpu_world/lights.rs` (at 917 of 1200 lines; the
  bookkeeping may go to `lights/churn.rs`), `gpu_world/lights/tests.rs`, `gpu_world/mod.rs`
  (the stats; at 1170 of 1200 lines, so the fields' docs stay one line each or the struct's
  growth goes to a sibling), `apps/flythrough/src/report.rs`, `apps/flythrough/src/profiler/names.rs`,
  `docs/flythrough.md`, `docs/plans/logs/0117.md`.
- **Done when:** a CPU test drives the bookkeeping device-lessly: a buffer of 100 samples;
  chunk A (60 samples, `d2` 9) placed at sync 1; chunk B (60, `d2` 4) placed at sync 2 evicts A;
  B released at sync 3 and A written at sync 3 counts `light_replaced` 1 with `CHURN_SYNCS` 8,
  and 0 when A is written at sync 11 instead; and over a seeded sequence of 2 000 sync inputs
  (arrivals, dirty marks, releases, 20 focus moves) at every sync first + rewritten + replaced
  equals the chunks written and `light_free_samples` equals the sum of `free_ranges()`'
  lengths (the oracle); under 1 s, in the gate. Then three quiet cave runs (a reading, no A/B):
  the split of the chunks written, the evicted, the refused and `light_refused_free`, the free
  samples against the longest run, and the three sub-scopes' self p50 and p99 against `write
  lights`' self, in the log.
- **What the reading then decides (set now, so the next amendment is not a renegotiation):**
  **churn** is the lever when `light_replaced` p50 is at least half of `light_chunks_written`
  p50 and `write lights` self is at least 1.0 ms a frame; **fragmentation** when
  `light_refused_free` is at least half of the refusals; **capacity** when most refusals find
  fewer free samples than they need. Churn or fragmentation: the architect amends Phase 4 with
  a mechanism and its bar (the candidates, none chosen: an eviction hysteresis that spares a
  chunk placed in the last N syncs; no placement after the walk's first refusal of a chunk the
  next walk would evict; a compaction of the free ranges). Capacity: owner question 4. None:
  Phase 4 ends at the reading, and the backlog's "Plan 0096's leftovers" item 1 gains it.

### Phase 5, amended: attribution only, from counts; the worker-side shift is a followup

- **The mechanism as written is a design change, not this plan's.** `shift_jobs` writes
  `ResidencyPlan`'s `in_flight` and `wanted_since` (`stream/residency.rs`), and `poll` writes
  both on every arrival and requeue (`stream/mod.rs`). Applying the shift on a worker shares
  that state across threads: either a lock that `poll` takes every frame (the contention moves,
  it does not leave) or the plan's state split between the render thread and the workers. That
  is `svet-world`'s threading model, with rejected alternatives to record: an ADR and a plan of
  its own, after a reading names the cost. It goes to the Followups and a backlog entry.
- **Can a profiling scope go into `svet-world`?** By the determinism rule, yes: an optional
  `profiling` dependency behind a non-default feature (the `edit-stages` precedent), turned on
  only by the fly-through's `profiler` feature, records time and never feeds a result back;
  `cargo tree -e normal -p svet-world` stays empty with it off. But ADR-0077's Decision puts
  the scopes "nowhere in `svet-world`, whose work the callers scope from outside", and it would
  be the crate's first dependency. Taking it reverses an accepted ADR, which takes a superseding
  ADR, not this amendment: owner question 2. This plan reads `update` without it.
- **Phase 5 (dev), counts only, no clock in `svet-world`:** `Streamer` keeps an `UpdateCounts`
  of its last `update` (the refocus kind: same, step or jump; the jobs drained; the chunks
  evaluated, `shift_jobs`' `eval` set; the jobs after; the clip jobs queued by its refocus),
  read through an accessor. The fly-through prints it beside `update`'s wall time on the `slow
  frame:` line and, for every frame whose `stream: request chunks` is over 2 ms, in a per-run
  table in the log. **Files touched:** `crates/svet-world/src/stream/mod.rs`,
  `stream/residency.rs`, `stream/clip.rs`, their tests, `apps/flythrough/src/run/slow_frames.rs`,
  `docs/plans/logs/0117.md`.
- **Done when:** a CPU test: a one-step move of a seeded plan reads `eval` equal to the jobs
  drained plus the three shells' lengths that `shell()` returns in the test (the union, where
  they overlap), and a jump reads kind jump with `eval` 0; `scripts/check-determinism.mjs`
  passes; the `stream-oracle` sweep test and `svet-dst`'s streamed spill scenario pass
  unchanged, each under 2 s, in the gate. Three quiet cave runs: the table of `update`'s spikes
  against the counts.
- **What the reading then decides:** spikes that track `eval` with the clip's jobs flat name the
  shift; spikes that track the clip's jobs name the refocus of the far field; neither, and the
  next step is a caller-supplied lap record or owner question 2's scopes. A render-thread cut
  inside the named one is an architect amendment after the reading. The `update` bars (p99
  under 2.0, max under 5.0) are not claimed by this plan unless that amendment comes.

### Phase 6, amended: the render half and the bake half start with sub-scopes

- **The bind group half is done:** `queue_world_bind` (`frame/baked.rs`) already makes the bind
  group again only when one of its eleven buffers changes. Its cache test and its bar leave the
  phase.
- **Phase 6a (dev), the render half's sub-scopes:** inside `light queue: setup` (1.24 / 1.23 /
  1.57 ms a frame at Phase 1): `hold lights` (the window's reach and `hold_lights`), `bake
  params`, `world bind` (the cache's key), `light notes` (`take_changes`, `take_light_changes`
  and `bake::notes`: the backlog's "The mirror's notes for the bake's shadow"), `frame message`
  (the sky, the key, the inbox's arrivals, the lists' report). Then, if no named child of the
  step's self (1.62 to 2.39 ms a frame) is over half of it, the same for `thread_frame`'s parts
  (`frame/bake_thread.rs`: the outbox taken, the lists applied, the submits, the message sent).
  A row each in `profiler/names.rs`. Three quiet cave runs, the table in the log.
- **Phase 6b (dev), one cut, only where 6a names it:** the largest child, if it is at least 40 %
  of `setup`'s p50 (about 0.5 ms of 1.24) and a cut exists that changes nothing the bake reads;
  for `light notes` that cut is the notes built from the mirror's change lists instead of a
  whole read. Its CPU test states an exact claim (for the notes: over a seeded sequence of
  mirror changes, the incremental notes equal `bake::notes`' full build at every frame, the
  oracle kept, under 1 s, in the gate); `gpu_queue`'s gate tests unchanged. Bars, quiet, three
  pairs: `light queue: setup` p50 lower by at least half the named child's p50, and the `light
  queue: step` total p50 lower by at least as much, nothing else higher by more than 0.3 ms.
  No child over 40 %: stop at 6a's reading.
- **Withdrawn:** `setup` under 0.3 ms and the step's total p50 under 1.5 ms. Arithmetic: the
  step's self alone is 1.62 to 2.39 ms a frame, so `setup` at 0 leaves the step over 1.5.
- **The bake half, from Phase 1's readings:** the render thread never waited on the bake thread
  (`wait 0.000/0.000/0.000` in every run), so the bake spikes cost the thread's throughput, not
  the frame, and its bars are the thread's (`forget unheld` max under 10 ms, `census` max under
  5 ms, the in-view settle within 10 %). Loaded: `census` max 23.0 / 22.8 / 29.6 ms in the
  600-frame runs, `forget unheld` max 1.9 to 2.8 there and 29.8 in the 3000-frame run's last
  240. Neither scope is split, so sub-scopes come first: under `light queue: census` (`cand_of`
  over the pool, `view_census`, `refresh_waiting`, `view_reach_census`) and under `light queue:
  forget unheld` (`relist_zeroed`, `Sealed::prune`, the queue's `retain`). The prune is sliced
  (the sliced-prune test as written) only if the quiet stutter run reads `forget unheld` over
  10 ms with `Sealed::prune` its largest child; the census is capped or strided only on the
  child its sub-scopes name.

### Phase 8, amended: the frame arithmetic under the budget

- **Withdrawn:** "the sum of the kept phases' cuts is at least 4.0 ms of the cave's frame
  mean". In-budget cuts (Phases 2 and 3) give 0 ms of the frame mean while chunks are pending;
  they are read as the in-budget cost a chunk, the chunks a sync and `full residency after`
  against Phase 1. The frame mean moves by the stages after the budget: at Phase 1's cave-1
  (loaded), `place lights` 3.59, `light queue: step` 2.91, `poll` 1.42, the final `belt
  copies` 0.94, `frame submit` 0.74, `update` 0.56 ms a frame. Cave-1's frame mean was 17.57
  (loaded), so the 16.6 line wants about 1.0 ms from those, or from the budget (owner question
  1). The 16.6 and 33.3 done-whens stay, with their disclosure clause.
- **`alloc` p99 against 3.0 ms:** read beside the chunks a sync and the budget's state. Whether
  the 3.0 line (Plan 0111) means anything while ADR-0089's 6 ms budget binds is the close
  review's question, not a bar here.

### Owner questions (for the morning)

1. **The sync budget as the frame's lever.** ADR-0089 set `--sync-ms 6` at about 65 us a chunk.
   If Phase 3's cut keeps quiet, the same chunks a sync fit in about 6.10 - 1.36 = 4.7 ms (cave-1,
   loaded figures; a guess until quiet), so a 5 ms default would give the frame about 1 ms back
   at the same residency. That is ADR-0089's trade (residency against the frame) and yours.
   Should Phase 8 read `--sync-ms 5` against 6 (a reading only, no default changed), or leave
   the budget alone? The architect leans to the reading.
2. **Profiler scopes in `svet-world`** (an optional `profiling` dependency off by default,
   reversing ADR-0077's "nowhere in `svet-world`"). The architect leans to no for now: Phase 5's
   counts may be enough.
3. **Quiet windows.** Every keep-or-revert above needs three quiet pairs (six runs of 600
   frames plus builds) with the other lanes paused. One quiet session that reads every waiting
   phase in turn (3, 4a, 5, 6a), or a pause per phase? The architect leans to one session.
4. **Only if Phase 4a reads capacity:** the light buffer's size (`light_samples`) or the light
   radius is a setting and a VRAM figure, not a mechanism.

## Answered 2026-12-02 (owner)

The owner's answers to the questions above and to the two the readings log raised (Phase 6a's
census, Phase 7's bar), 2026-12-02: "go recommended".

1. **The sync budget:** Phase 8 reads `--sync-ms 5` against 6, as a reading only; no default
   changes in this plan.
2. **Profiler scopes in `svet-world`:** no. ADR-0077 stands; `svet-world` is read through its
   counts and, where a split is needed, a bench.
3. **Quiet windows:** one quiet session per batch of readings: the phases whose code is ready
   wait and read their pairs in turn in one session, not a pause per phase.
4. **The census bar** (`census` max 21.1 ms against 5 ms; `view census` 14.75 ms): (a) make
   `view census` cheaper without changing what it counts: first a finer attribution, then exact
   speedups (the reach-bound test, the per-candidate sample count). If (a) cannot reach 5 ms,
   fall back to (c): accept the spike, since the render thread never waits on the bake thread,
   and record it as a reading.
5. **Phase 7's bar:** (a) re-derived from the quiet reading: `books` p50 under 1.0 ms a call,
   and the bake step's mean lower by at least the measured `books` cut less the noise. The
   first try copies the sets and blocks cheaply and keeps `lesser` incrementally; not a full
   incremental `Books`.

Owner question 4 of the first amendment (capacity) is moot: Phase 4a read no capacity case.

## Amendment from the quiet readings

**Amended 2026-12-02 (architect).** From `docs/plans/logs/0117.md`'s quiet sections (Phases 3,
4a, 5, 6a, 6b, 6a's bake half and 7) and a code reading of `gpu_world/lights.rs`,
`gpu_world/fit.rs`, `gpu_world/lights/churn.rs`, `stream/residency.rs`, `stream/mod.rs` and
`bake/queue/open.rs`. It decides Phase 4's mechanism, takes a render-thread cut for Phase 5,
writes the census and Phase 7 bars the owner set, and adds two readings to Phase 8. **Drift:**
the readings log has no resume notes section; the next agent starts from the Implementation
log's rows and this section.

**The batch.** Phases 4b, 5b, 6c and 7a are written, tested and committed (`wip` where a quiet
pair is owed) while the machine is loaded; then one quiet session (owner answer 3) reads, in
turn, 4b's pairs, 5b's, 6c's, 7a's, then Phase 8's runs. Each phase's base arm is the binary of
the tip just before it, built once; the three-pair rule of the first amendment holds (a bar
holds in at least 2 of 3 pairs and on the median of the three per-pair differences). The
session is projected before it starts: about 9 minutes of wall a 600-frame pair (Phase 3's
batch), so 4 phases of 3 pairs is about 1 h 50 min plus Phase 8's runs. That is over the
20-minute hold (owner, 2026-11-25) for one hold, so each phase's three pairs are one hold of
about 27 minutes, the lock released between phases; a phase projected past 30 minutes stops
and the architect is told.

### Phase 4b: the victim that makes the fit (dev)

**What 4a read.** Both classes fired: re-placed chunks are 64 / 68 / 67 % of those written
(p50), and every refusal had about 8 000 free samples in about 1 000 ranges, the longest 26 to
28. **The code says why both fire at once.** `Ranges::place` (`gpu_world/lights.rs`) evicts
by distance only: while no free run holds `n`, it releases the farthest placed chunk beyond the
writer's `d2`, and a released range helps only if, merged with the free ranges beside it
(`free_range`), it reaches `n`. In a buffer whose holes average about 8 samples, most victims
are not beside a hole long enough, so one placement releases several far chunks; the ones that
did not make the fit leave their ranges free, are wanted again at the next sync (inside the held
radius, not dirty, `wait`) and fit back into their own old ranges without an eviction. That is
the churn: `light_replaced` is the far chunks evicted for nothing and rewritten. Fragmentation
is its cause, churn its cost. The capacity left in the holes is small: about 8 000 of the
1 048 576 samples (`DEFAULT_LIGHT_SAMPLES`), 0.8 %.

**The mechanism: choose the victim by the run it frees.** When no free run and no headroom
holds `n`, `place` first scans the placed chunks from the farthest (`by_distance`'s back) while
their `d2` exceeds the writer's, at most `FIT_SCAN` = 64 of them (a constant; the guess is the
dev's to read), and takes **the first whose release frees a run of at least `n`**: its own
length, plus the free range ending at its start (`FreeRanges::before`), plus the free range
starting at its end (`FreeRanges::get`), plus the headroom `samples - high` when the merged run
reaches `high`. It releases that one chunk, and the first fit then lands in the freed run (it is
the only run that changed). With no such chunk in the scan, `place` falls back to today's loop.
The nearest-first rule holds: every victim lies strictly farther than the writer. On the same
buffer state, a placement succeeds exactly when today's would (evicting every farther chunk is
the final state of both), and releases one victim where today's releases one or more.

**Rejected.** **Compaction:** a moved chunk is a gather and a belt write from its CPU lists
(WebGPU forbids a copy within one buffer, so no GPU slide), which is the cost per chunk the
churn already pays, and it recovers 0.8 % of the buffer; it also moves ranges the bake reads
each sync. **A size-class allocator:** the buffer holds chunks of about 50 samples (1 048 576
over the about 20 800 placed chunks that `light_victim_steps`' p99 implies when the index is
rebuilt; an estimate), and rounding to classes wastes a quarter of a class on average, a
capacity loss many times the 0.8 % in holes. **An eviction hysteresis** (sparing a chunk placed
in the last N syncs): it would refuse a nearer chunk to keep a farther one, inverting the
nearest-first rule the frame's and the bake's lights depend on, and leaves the cause in place.
**A delayed release** (holding an evicted chunk's range for a sync): the range is free because
the writer needed space; holding it only delays the same re-placement.

**The count.** `SyncStats` gains `light_demand` (the live samples plus the thinned counts of the
walk's wanted chunks, at the walk's end; one field, its doc one line: `gpu_world/mod.rs` is at
1181 of 1200 lines), in `SYNC_FIELDS`. A reading for the close: whether the refusals left are
capacity once the churn is gone. No bar reads it.

- **Files touched:** `crates/svet-render/src/gpu_world/lights.rs` (`Ranges::place` and the
  scan; at 965 of 1200 lines), `gpu_world/lights/tests.rs`, `gpu_world/mod.rs` (the field),
  `apps/flythrough/src/report.rs`, `docs/flythrough.md`, `docs/plans/logs/0117.md`.
- **Done when:** CPU tests, each under 1 s, in the gate. (1) By hand: a buffer whose farthest
  placed chunk holds 10 samples between two placed ranges, and whose second farthest holds 40
  samples beside a free run of 30; a writer of 60 nearer than both: today's loop releases both
  (the 10 frees no run of 60; the 40 merged with the 30 frees 70), the new `place` releases only
  the 40 and the 10 stays placed, the writer at the freed run's start. (2) Seeded: 2 000
  placements and releases on a 4 096-sample `Ranges`, lengths 1 to 64, random `d2`; before each
  placement a clone runs today's loop (kept in the test as the oracle): the same success, at
  most as many victims as the oracle's, every victim's `d2` above the writer's; after each step
  no two placed ranges overlap and the free samples plus the live samples plus the headroom
  equal 4 096. `gpu_lights`' tests that pin an eviction's victim are updated only where (1)'s
  rule changes it, each named in the log; the rest pass unchanged.
- **Bars, three quiet pairs** (base: the tip before 4b; `--source cave --glide 300 --bake-thread
  on --frames 600`): (1) `light_replaced` p50 at most half the base's (124 to 138 at 4a). (2)
  `mirror sync: write lights` total a frame lower by at least 0.5 ms. Arithmetic: at 4a it was
  2.25 / 2.14 / 1.88 ms over 364 / 346 / 316 `place light range` calls a frame, 6.2 / 6.2 /
  6.0 us a write; halving the replaced writes (64 to 68 % of those written) removes 32 to 34 %
  of the writes, 0.64 to 0.72 ms a frame, and the bar leaves the rest for the scan and the
  noise. (3) `mirror sync: place lights` total a frame lower by at least 0.5 ms. (4)
  `light_refused` p50 not higher than the base's by more than 10 %; `full residency after`
  within 10 %; the main-thread frame mean not higher than the base's by more than 0.3 ms.
- **Stop rule:** (2) misses: revert the mechanism, keep `light_demand`, record the reading; the
  backlog's "Plan 0096's leftovers" item 1 gains it.

### Phase 5b: the shift's per-chunk evaluation made cheaper, same queue (dev)

**Taken, inside `svet-world`, on the render thread.** The reading: `update`'s spikes are the
shift's own work, 0.97 ms plus 0.303 us an evaluated chunk (r 0.984), up to 26 524 chunks and
9.06 ms; most of `eval` is the drained queue (up to 23 137 jobs), every one re-evaluated through
a union `HashSet`, an `in_flight` remove and re-insert, `wanted_tier`, `needs_job`'s three
lookups, then a sort (`shift_jobs`, `stream/residency.rs`). A queued job's need cannot change on
a step except through its tier (it is still not resident at its tier, still in flight, still
not failed), so most of that work recomputes what it already knows. The cut: a drained job
whose tier holds is re-keyed in place (its new `d2`; no `in_flight` traffic, no set insert); a
job whose tier changes or leaves is evaluated as today; the shells' chunks are deduplicated
against the queue by `in_flight` (a queued chunk is in it) instead of a union set; the sort
stays unless the bench below names it. **The queue after each step is the rebuild's**, which the
`stream-oracle` sweep test asserts at every update; `eval` keeps its definition (the union's
size), so its test is unchanged. No thread, no clock, integer keys; `check-determinism.mjs`.

**Rejected: spreading the shift over frames with a cursor.** The queue between the step and the
cursor's end would differ from the rebuild, so the oracle's per-update equality becomes an
eventual one, and a second step during a spread needs a merge rule: that is the queue's design,
which belongs with the worker-side refocus (Followups). The per-chunk cut keeps every update's
queue exact.

- **Attribution first, without a clock in `svet-world`:** a bench `crates/svet-world/benches/
  stream_shift.rs` (benches may read the clock; the `edits` bench's precedent) over a seeded
  plan with a queue of 23 000 jobs and a unit step, timing the drain, the shells, the
  evaluation and the sort apart through `bench-internals`; its split goes in the log before the
  cut.
- **Files touched:** `crates/svet-world/src/stream/residency.rs`, its tests,
  `crates/svet-world/benches/stream_shift.rs`, `crates/svet-world/Cargo.toml` (the bench entry),
  `docs/plans/logs/0117.md`.
- **Done when:** `the_incremental_queue_and_sweep_equal_the_full_rebuild_over_a_walk` and
  `a_step_counts_the_chunks_it_evaluates` pass unchanged (under 2 s each, in the gate);
  `svet-dst`'s streamed scenarios pass; `check-determinism.mjs` exits 0. **Bars, three quiet
  pairs:** (1) the least-squares slope of `update` ms over `eval`, fitted over each fix run's
  `update spike:` lines, at most 0.15 us a chunk (0.303 at Phase 5). (2) `stream: request
  chunks` max under 5.5 ms in each fix run. Arithmetic: 0.97 + 0.15 x 26 524 / 1 000 = 4.95 ms
  at the largest `eval` read; the bar leaves 0.55 for the intercept's noise. (3) Its total a
  frame lower by at least 0.2 ms. Arithmetic: 0.63 to 0.68 ms a frame at the base, about 85 %
  of a spike in the slope term at the spikes' typical `eval` (0.303 x 20 000 = 6.06 of 7.03
  ms), so halving the slope cuts about 0.27 ms. (4) `full residency after` within 10 %; the
  frame mean not higher by more than 0.3 ms.
- **Stop rule:** the bench names the sort as over half the step's time, or (1) reads above 0.2
  us: revert, keep the bench and the reading; the `update` bars stay unclaimed.

### Phase 6c: the census's `view census` made cheaper, same counts (dev)

**The owner's (a), with its fallback.** **First, the attribution:** sub-scopes inside
`view_census` (`bake/queue/open.rs`), a row each in `profiler/names.rs`: the classification loop,
`need_samples` (the per-candidate sample count), `is_reach_bound` (the reach-bound test over
`reach_offsets`), and the medians (the `lens` sort and the `entered` ages). **Then the exact
speedups** on the children they name, the two the owner listed first: the reach-bound test
(`is_reach_bound` has an inner bound that answers false without the walk; an outer one,
`|o| - extent > r_full` with the offsets non-empty, answers true without it, the walk kept for
the band between), and the per-candidate sample count (`need_samples` in `bake/queue/mod.rs`:
a `prepared` lookup, `want` and `count_for` per waiting candidate) made cheaper on the part the
attribution names. Nothing that `view_census` writes may change.

**The arithmetic the fallback rests on.** The stutter run read `census` max 21.25 ms with
`view census` 14.75, `view reach census` 3.21, `census pool` 2.75 and `refresh waiting` 0.84
(maxes; they need not fall in one call). The three other children's maxes sum to 6.80 ms, over
5 ms on their own, so no cut of `view census` alone brings `census` under 5 ms. **The bar (a)
is read on is `view census` max under 5 ms**; the `census` total is then (c): accepted and
recorded, since the render thread's `wait` read 0.000 in every quiet run.

- **Files touched:** `crates/svet-render/src/bake/queue/open.rs`, `bake/queue/mod.rs`, their tests,
  `apps/flythrough/src/profiler/names.rs`, `docs/plans/logs/0117.md`.
- **Done when:** a CPU test over a seeded queue of 5 000 candidates and 40 eye moves: every
  counter `view_census` writes (`view_waiting`, `in_view`, `weight_census`, the medians, the
  `entered` ages, `reach_bound`, `cone_only`) equals the old function's, kept in the test as the
  oracle, at every move; under 1 s, in the gate. `gpu_queue`'s gate tests pass unchanged.
  **Readings, three quiet pairs plus one stutter run (`--frames 3000`) per arm:** (a) holds if
  `view census` max is under 5 ms in every fix run and the stutter run; else the speedups are
  kept only if `view census` max falls by at least 20 % on the median with the counters
  identical, and reverted otherwise. Either way the log records `census` max against its 5 ms
  line as fallback (c), with the render thread's `wait` in the same runs; a `wait` over 0 in any
  run voids (c) and the architect is told. Nothing else on the bake step higher by more than
  0.3 ms a frame; the in-view settle within 10 %.

### Phase 7a: `books` cut where the quiet reading put it (dev)

**The reading** (three quiet outdoor runs): `books` p50 about 1.38 to 1.41 ms a call, 0.76 to
0.78 calls a frame, 1.07 to 1.10 ms a frame; of it the sets (faceless, sealed, blocked) 0.48 to
0.49 a frame (p50 0.62 a call), `lesser` 0.37 to 0.38 (0.46), the blocks' clone 0.15 (0.17 to
0.18), the rest under 0.07. **The first try (owner answer 5):** the sets and the blocks shared
by a cheap copy (an `Arc` swapped when the source changed, or a copy of only what changed since
the last `Books`) instead of a whole clone a step, and `lesser` kept incrementally from the
step's block changes. Not a full incremental `Books`.

- **Files touched:** `crates/svet-render/src/bake/queue/books.rs`, `bake/link.rs`, their tests,
  `docs/plans/logs/0117.md`.
- **Done when:** the CPU test as Phase 7 wrote it (1 000 seeded steps of block inserts, removes
  and class changes, the books equal `Books::of`'s full build after every step, the oracle kept,
  under 2 s, in the gate). **Bars, three quiet outdoor pairs** (`--source outdoor --bake-thread
  on --frames 600`): (1) `books` p50 a call under 1.0 ms (the children's p50s summed, as the
  log reads it). Arithmetic: from 1.38 to 1.41, a cut of at least 0.38 to 0.41 ms a call; an
  incremental `lesser` alone (0.46) is about that, so the sets' copy must give part of it. (2)
  The bake step's mean a frame lower by at least the pair's measured `books` cut a frame less
  0.15 ms. The noise: the quiet outdoor step totals read 9.20 / 9.35 / 9.35 (Phase 1) and 9.30 /
  9.44 / 9.31 (Phase 7), spreads of 0.15 and 0.14 ms. At the bar's edge: 0.38 x 0.76 = 0.29 ms
  a frame of `books` cut, so the step at least 0.14 ms lower. (3) In view landed (the outdoor's
  `in view landed`) not later than the base's by more than 5 % on the median; a fall goes to
  `docs/nfr/02-frame-budget.md`'s settle table.
- **Withdrawn:** "the bake step mean lower by at least 1.5 ms" (over `books`' whole cost).
- **Stop rule:** (1) misses: revert, record; the full incremental `Books` is a followup, not
  this plan.

### Phase 8, amended again: two readings added

- **`--sync-ms 5` against 6** (owner answer 1), a reading only: on the tip binary, three quiet
  cave runs at each, alternated; the frame mean (tree), frame CPU p50 and p99, `sync` p50,
  `chunks` p50, `time_deferred_chunks` p50, `pending_chunks` p50 and `full residency after`, in
  one table. The arithmetic to read it against: Phase 3's cut wrote 140.1 to 141.9 chunks a
  frame at 6 ms (41.7 to 42.7 us a chunk in budget), so 5 ms projects about 5 / 6 of that,
  116.8 to 118.3, still above Phase 1's 107.2 to 109.0 at 6 ms; the frame should gain about 1
  ms. ADR-0089's default is not changed; the close review carries the reading to the owner.
- **Residency, noise or regression:** three quiet cave runs of the tip binary and three of
  Phase 1's base (`live/bin/flythrough-p1c`), alternated, `full residency after` each. The
  readings so far: Phase 1's base 47.3 to 48.3 s (Phase 3's base arms), the stutter runs 47.5
  and 47.7, Phase 6b's fix 46.4 to 47.7, and Phase 6b's base (`flythrough-p6c`) 38.5 to 38.8
  in its pairs but 46.8 in Phase 6a's run. **A regression** is the tip's median later than the
  base's by more than 10 % (Phase 3's bar) with every tip run later than every base run; else
  it is recorded as noise, with the 38.5 to 38.8 s triple named as the outlier to explain. A
  regression is disclosed at the close with the phases' binaries that bracket it; no fix in
  this plan.
- Both readings join Phase 8's quiet session (owner answer 3), after the phases' pairs.

### Amended 2026-12-02 (owner): the 5 ms budget, and the boot's regime

- **The 5 ms sync budget:** (b), 6 ms stays the default (owner's standing rule: the recommended
  option). Phase 8a's reading is unreadable in this boot (3 chunks a sync at either budget), so
  the question returns only if a boot with the earlier pre-roll (about 12 s) reads 8a again.
- **The regime:** the boot before 2026-12-02 07:31 ran `nvidia-powerd` (Dynamic Boost; started
  by hand 2026-11-30, the unit is disabled), this boot does not. Every batch run since the reboot
  reads the long pre-roll and the main-thread packing, Phase 1's own binary included. The
  orchestrator's thermal-gated rerun of 8b (p1c against the tip) is taken in the same regime as
  the earlier readings when the owner restarts the service, else in this one with the regime
  named. The close review reads the calls against that rerun.
