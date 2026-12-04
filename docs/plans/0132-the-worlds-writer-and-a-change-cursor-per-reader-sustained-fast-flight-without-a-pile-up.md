# 0132: The world's writer and a change cursor per reader: sustained fast flight without a pile-up

> **Status:** in-progress (approved by the owner, 2026-12-03: Q1 (a) Phases 1 to 4 beside 0124, Q2 (a) the window kept, Q3 (a) 4096 each, set by Phase 7's readings).
> **Created:** 2026-12-03, from ADR-0106 (proposed; the owner accepted the reworked change
> feed's direction on 2026-12-03 and asked for sustained fast flight: "if we want a fast
> loading without lag ... I move fast, engine is adding more than can process and amount is
> piled up"). Drafted on main `3560f27a` (v0.93.0, Plan 0125's names).
> **Milestone:** cross-cutting (the first consumer's hand-off; `docs/roadmap.md`, "The first
> consumer's needs, mapped"), with M10's streaming in flight.
> **Related ADRs:** [ADR-0106](../adrs/0106-the-world-is-written-through-a-writer-it-was-moved-into-and-each-reader-follows-its-changes-by-its-own-cursor.md)
> (proposed; accepted at this plan's close), ADR-0002 (per-chunk locks, refined), ADR-0007 (the
> shared client, refined), ADR-0089 (the mirror's 6 ms sync budget, kept), ADR-0003 and
> ADR-0104 (the streamer's order, untouched), ADR-0083 (the bake thread, untouched), ADR-0105.
> **Runs:** after 0126, 0128 and 0130 (the owner's order). No logical dependency on Plan 0124
> either way: 0124 decides what becomes resident and when, this plan how readers learn of it.
> They share `crates/svet-world/src/stream/mod.rs`, `crates/svet-world/tests/stream.rs` and
> `apps/flythrough/src/{setup,streaming}.rs`. Proposed (owner question 1): Phases 1 to 4 beside
> 0124's lane; Phase 5, the wide signature move, after 0124 merges into main and this branch
> merges main. **Plan 0129 needs this plan**: its Phase 1 waits for ADR-0106's acceptance, which
> is this plan's close. Plan 0131 shares no file with it.
> **Before Plan 0033's render half: yes, and not by a new choice.** The owner placed Plan 0129
> (the runtime layer) before 0033's render half, and 0129 is drafted on this ADR's types, so
> this plan sits there too. 0033 does not need it (clip chunks stay out of the change index;
> the far field keeps learning of them from `StreamEvents`), and it does not need 0033. Under
> question 1 (a) 0033's render half moves by the length of this plan's Phases 5 to 8 after
> 0124 merges (an estimate from the lanes' measured pace of 20 to 55 min a dev phase: about
> four dev phases, Phase 7's hour of quiet GPU and one owner window, so about one day); under
> (b) or (c) by the whole plan, about a day and a half.

## TL;DR

Every write to a `World` goes through a `WorldWriter` the world was moved into, and the
streamer writes residency through a `Residency` handle minted beside it; `&World` and
`Arc<World>` read only. Readers stop draining the world's one dirty set: the world keeps a
**change index** with one entry per resident chunk at the generation of its latest change
(`Full`, `Lod` or `Gone`), plus an edits-only ring of brick masks, and each reader pulls at
most `max` entries a frame through its own `ChangeCursor` into its own nearest-first pending
set. However fast the camera flies, a reader's backlog is bounded by what is resident, the
frame pays `max` lookups plus ADR-0089's 6 ms, and nothing rescans the world. The first thing
seen: Phase 1's `flight:` line, once a second in a headless `--glide 300` run, printing the
frame's p99, the mirror's pending chunks and the world scans on today's feed, then, from
Phase 2, a second reader's unread entries beside them. The plan closes on a 300 s soak at
`--glide 120` and `--glide 300` on the RTX 3080 Laptop and the RADV RENOIR, base against
tip, and one owner window of fast flight.

## Context & problem

- **R3, who writes** (`docs/reviews/2026-12-03-api-surface-review.md`): `World::apply(&self)`
  (`crates/svet-world/src/edit.rs`), `stamp`, `drop_region`, `remove_region`, `pile_rubble`
  and their `_decoded` and `_through` forms take `&self`, so anything holding `&World` or the
  server's `Arc<World>` (`Server::world`, `Client::shared_world`) can carve the authoritative
  world outside the op log. The testbed does: `run/pilot.rs` (the autopilot's carve), `fly.rs`
  (the runtime digs) and `edits.rs` apply directly.
- **R4, one reader**: `ChunkStore::take_dirty` (`store.rs`) empties one set, drained by
  `GpuWorld::sync` (`gpu_world/mod.rs`); the chunk's brick mask is cleared under the chunk's
  write lock (`gpu_world/window.rs`, `ch.clear_dirty()`). A second mirror or a tool misses edits.
  Plan 0125 Phase 9 is the interim: the store's writers behind `test-support`, the dirty set
  `#[doc(hidden)]`, "one `GpuWorld` per `World`" as prose in the guide.
- **The rescans**: a mirror's first sync walks `store().coords()` and `lod_coords()`
  (`reconcile_window`), and a window move walks every entering coordinate
  (`box_difference(new, old)`), which on a far jump is the whole window. Evictions reach the
  mirror only through `StreamEvents::evicted` in `apply_events`.
- **The owner's requirement** (2026-12-03): under sustained fast flight, when the streamer
  lands more than the mirror uploads, the frame must not lag again and again. Today's dirty set
  coalesces per chunk and survives that; ADR-0106's draft ring did not (Alternative G), and the
  amended feed keeps the coalescing for any number of readers.
- **Figures touched:** `docs/nfr.md` section 2 (the frame's wall p99, 16.6 ms RTX and 33.3 ms
  RENOIR; the streaming line; in view landed), section 3 (RAM: the index, the ring), section 4
  (edit cost: 100 carves of 1 m in 2.0 ms, met at 0.99 to 1.00 ms) and section 6 (determinism).

## Decision

ADR-0106 as amended, built in the order its sketch allows: measure first, then the feed beside
the dirty set, then the mirror on its cursor (the dirty set and the brick mask go), then the
writer and the residency handle, then the wide move of every caller, then the DST invariant,
then the soak bar and the owner's window. Not re-litigated (each rejected in the ADR):
`apply(&mut self)` on `World` (A: a world-wide lock or snapshots), a sealed writer trait (B:
stops implementers, not callers), a capability token (C: no tie to its world), per-reader
dirty sets (D: write cost grows with readers), per-chunk generations alone (E: O(resident) a
read), the writers' return values fanned out by the loop (F: every consumer rewrites it), one
bounded ring with `Lagged` and a rescan (G: overflows on every first load and far jump), an
edits-only ring with residency polled per window (H: O(window) a frame or a slow near
discovery), an unbounded log compacted by the slowest cursor (I: unbounded memory), and a
reader-side priority alone over a lossy feed (J: adopted as the reader half only).

## Architecture diagram

```mermaid
flowchart LR
  subgraph svet-world
    W[WorldWriter] -->|ops| WD[(World: chunks)]
    R[Residency] -->|insert, evict, tier| WD
    W -->|edit: bricks| ER[edit ring]
    W -->|move entry| CI[change index]
    R -->|move entry| CI
  end
  SV[svet-net Server] --> W
  ST[Streamer::poll] --> R
  subgraph svet-render
    M[GpuWorld: cursor, pending by d2] -.->|pull max| CI
    M -.->|brick union| ER
  end
  FT[fly-through reading cursor] -.->|pull max| CI
```

## Implementation phases

Every timed reading runs quiet under the orchestrator's `quiet-gate.sh`, base and tip on the
same machine and day, with `--profiler-dump`, and names its scopes in the dump's tree. The lamp
is off in every reading (`--lamp off`). Readings go to `docs/plans/logs/0132.md`.

### Phase 1: the flight's readings on today's feed (walking skeleton of the measurement)
- **Owner skill:** dev
- **What:** The fly-through's harness for the soak bar, on today's mechanism, so the base is a
  binary of this commit. `--flight-trace` prints once a second
  `flight: t S s, frame p99 X ms max Y ms, pending P, unread U, pulled N, scans K, resident F full L lod, queued Q`
  (`unread` and `pulled` read `-` until Phase 2; `queued` is the streamer's queued jobs, the
  saturation reading); at exit a `flight summary:` line with the second minute's and the last
  60 s's maxima of `pending` and `unread`, the per-second p99's maximum and the frames over
  the section 2 line. `--exit-after S` ends a run by wall time (`--frames` cannot fix 300 s
  across machines). `--jump-at S,DX,DY,DZ` moves the focus and the camera by a voxel offset at
  `S` s, once, and re-arms the "in view landed" reading at the jump. `World::scans()`: a
  counter of `ChunkStore::coords()` and `World::lod_coords()` calls, read by the line.
- **Files touched:** `crates/svet-world/src/store.rs` (the counter), `apps/flythrough/src/cli/{flags,parse,mod}.rs`,
  `apps/flythrough/src/run/{frame,mod}.rs`, a new `apps/flythrough/src/run/flight_trace.rs`,
  `docs/flythrough.md`, `docs/plans/logs/0132.md`.
- **Done when:**
  - CPU (`flight_trace.rs` tests, under 1 s): a scripted series of 180 one-second samples whose
    `pending` rises to 900 by second 60 and holds 880 to 920 to the end gives a summary with
    the second minute's max 920 and the last 60 s's max 920 (within 10 %), and a series still
    rising by 50 a second reports the last 60 s's max over 110 % of the second minute's.
  - CPU: `--jump-at` refuses `--path` and a negative `S`; `--exit-after` refuses 0.
  - CPU (`svet-world`): `World::scans()` counts one per `coords()` and `lod_coords()` call and
    nothing for `contains` or `get`.
  - Reading: one headless RTX run, `--source outdoor --glide 300 --exit-after 60
    --flight-trace`, prints 60 lines; whether `queued` rises over the minute (the streamer
    saturated) is written down. If it does not, Phase 7 adds the cave arm (`--source cave`).
    The `scans` column's count is written down (expected 2: the first sync's).

### Phase 2: the change index, the edit ring and the cursor, beside the dirty set
- **Owner skill:** dev
- **What:** `svet_world::layout` gains the change index (a world-wide `generation: u64`, one
  entry per resident chunk, full or LOD, `(generation, chunk, Full|Lod|Gone)`, moved on every
  write, never duplicated), the per-chunk `generation` and `resident_gen`, the `Gone` cap with
  the newest trimmed generation, the edits-only ring of `(generation, chunk, [u64; 8])`, and
  `World::changes(&self, &mut ChangeCursor, max) -> Changes` with `more` and `removals_lost`.
  Every place that marks the dirty set, inserts, removes, demotes or promotes a chunk, or
  writes ADR-0066's pending stamps on insert, also moves the entry; every edit entry point and
  collapse appends to the ring. `World::feed_stats()` reports entries, `Gone` entries, ring
  entries and bytes. The dirty set still feeds the mirror. The fly-through holds a reading
  cursor of its own, pulls it each frame at the mirror's `max`, and fills `unread` and
  `pulled` in the `flight:` line: a second reader, observable.
- **Files touched:** new `crates/svet-world/src/store/feed.rs` (the index, the ring, the
  cursor), `crates/svet-world/src/{store,chunk,edit,stamp,lib}.rs`,
  `crates/svet-world/src/collapse/{drop,remove,pile}.rs`, `crates/svet-world/src/stream/residency.rs`,
  a new `crates/svet-world/tests/feed.rs`, `apps/flythrough/src/run/flight_trace.rs`,
  `apps/flythrough/examples/world_budget.rs` (the census prints `feed_stats`).
- **Done when** (CPU, `tests/feed.rs`, each under 1 s):
  - Two cursors on one world read a carve; one pulls after a second carve too. Both name
    exactly the carve's `EditResult::touched` chunks, and each chunk's brick union equals the
    bricks whose voxels differ between a copy taken before and the world after.
  - A chunk inserted and removed between two pulls yields one `Gone` entry and no `Full`; a
    chunk edited ten times between two pulls yields one entry.
  - With a ring of 4 entries, a cursor that 6 edits passed gets "whole chunk" for the chunks
    the overwritten span named, never an error, and brick unions for the rest.
  - A new cursor on 5 000 resident chunks at `max` 2048 reaches the head in 3 pulls (2048,
    2048, 904), `more` false after the third; no pull ever returns more than `max`.
  - Over a seeded run of inserts, edits and removals past a `Gone` cap of 64, the unread count
    never exceeds resident plus 64, and a cursor older than the newest trimmed generation gets
    `removals_lost`.
  - `voxel_hash`, the cross-platform vectors (`tests/` fixed vectors), the replay hashes and
    the edit results are unchanged: the feed is read by none of them.
  - Reading: the census's `feed_stats` bytes at `world_budget --stream 16,24` against the
    arithmetic in Budgets.

### Phase 3: the mirror on its cursor; the dirty set and the brick mask go
- **Owner skill:** dev
- **What:** `GpuWorld` keeps a `ChangeCursor` and `GpuWorldConfig::pull_max` (default 2048;
  `--feed-max N` in the fly-through, named in the banner's mirror row when not the default).
  `sync` pulls in place of `take_dirty`: `Full` and `Lod` enter the pending set at their `d2`
  (replacing, not duplicating), `Gone` drops the record and the pending entry, the brick union
  comes from the ring. The upload takes chunk read locks only (`clear_dirty` goes).
  `apply_events` keeps the prepared images and stops dropping evictions. The first sync's
  `coords()` and `lod_coords()` walk goes (a new cursor starts at generation 0). The pending
  re-key on a focus change, the entering chunks of a window move and the held-set check after
  `removals_lost` run as resumable slices of at most `pull_max` a sync, nearest first (the
  held-set check farthest first). `ChunkStore::{mark_dirty, take_dirty, dirty_len}` and
  `Chunk::{is_dirty, any_dirty, dirty_slots, clear_dirty}` are removed; `Chunk::is_edited`
  stays. `SyncStats` gains `unread_changes`; the `flight:` line reads the mirror's own.
  A profiler scope `mirror sync: pull changes`.
- **Files touched:** `crates/svet-render/src/gpu_world/{mod,window,readings}.rs`,
  `crates/svet-world/src/{store,chunk}.rs`, the tests that call the removed names, a new
  `crates/svet-render/tests/gpu_mirror_two_views.rs`, `apps/flythrough/src/{report.rs,run/flight_trace.rs}`,
  `apps/flythrough/src/cli/flags.rs`, `docs/flythrough.md`.
- **Done when:**
  - `gpu_mirror_two_views` (lavapipe, a guess of 3 to 6 s; over 10 s it is born
    `#[ignore = "soak"]` with a CPU twin in `tests/feed.rs`): two `GpuWorld`s on one streamed
    world across a carve and a focus move that loads and evicts, one synced every frame and
    one every other frame, each, once its pulls report no `more` and its pending set is empty,
    holds per chunk of its window the table entry, record bits and slot words that a fresh
    mirror after one unbudgeted sync holds (`gpu_mirror_schedule.rs`'s comparison).
  - `gpu_mirror_schedule`, `gpu_mirror_tiers`, `gpu_mirror_budget` and `gpu_mirror_image`
    pass unchanged.
  - A CPU test: after a `Gone` cap overflow the held-set check visits at most `pull_max`
    chunks a sync and ends with no record for a chunk the world no longer holds.
  - `World::scans()` reads the same before and after 600 frames of a headless outdoor glide
    (the mirror makes no call).
  - Readings: the edit bench (`cargo bench -p svet-world --bench edits`) at Phase 1's commit
    and here, within section 4's 2.0 ms, any rise over 10 % disclosed with a profile; the
    tester's cave bench, `mirror sync: select chunks`, `allocate slots` and `pull changes`
    self p50 and p99 by `profile-top.mjs --against` Phase 1's dump, RTX, quiet.

### Phase 4: the writer and the residency handle
- **Owner skill:** dev
- **What:** `World::into_writer(self) -> (WorldWriter, Residency)`; neither is `Clone`;
  `WorldWriter::world() -> &Arc<World>`. The writer holds every edit entry point on
  `&mut self` (`apply`, `stamp`, `drop_region`, `remove_region`, `pile_rubble`, their
  `_decoded` and `_through` forms, `replay`); `Op::apply` takes `&mut WorldWriter`.
  `Streamer::poll` and `wait_idle` take `&mut Residency`. `svet-net`: `Server::new` and
  `with_prefabs` take a `WorldWriter`, `Server::world()` returns the `Arc<World>`,
  `Client::owned` makes its own writer, `WorldHost` holds `&mut WorldWriter`,
  `Server::resimulate` takes a `World`. Every production caller (svet-net, svet-dst's steps,
  the apps' non-test code, the examples) moves. The old `&self` entry points on `World` stay
  public for one phase, so the tests move in Phase 5.
- **Files touched:** new `crates/svet-world/src/writer.rs`, `crates/svet-world/src/{lib,store,edit,stamp,log}.rs`,
  `crates/svet-world/src/collapse/*.rs`, `crates/svet-world/src/stream/mod.rs`,
  `crates/svet-net/src/{server,client,world_host}.rs`, `crates/svet-net/examples/solo_server.rs`,
  `crates/svet-dst/src/{scenario,world_steps,stream_steps,disk,net_steps}.rs`,
  `apps/flythrough/src/{setup,streaming}.rs`, `apps/ruins`, `apps/flythrough/examples/*`.
- **Done when:**
  - `solo_server`'s op log bytes and its replay hash are unchanged; `svet-net`'s tests pass
    with a shared client reading the server's world; the DST seeds' hashes are unchanged.
  - A CPU test: a `Client::owned` applies an announced op through its own writer and its
    world's index names the carved chunks.
  - `cargo build --workspace --all-targets` clean; the streamer's tests pass with
    `&mut Residency`.

### Phase 5: the old writers close; the testbed edits through the server
- **Owner skill:** dev
- **What:** The `&self` edit entry points on `World` go `pub(crate)`; every test and example
  (about 260 call sites in about 90 files, the ADR's grep) takes a writer. The autopilot's
  carve (`run/pilot.rs`), the runtime digs (`fly.rs`) and `edits.rs`' box go through
  `Server::submit` and are logged (Q4 (a)). The guide's "Who writes the world" is rewritten
  from Plan 0125's prose to these types, and the one-mirror rule goes. CHANGELOG (a break in
  0.x, Plan 0125's rule).
- **Files touched:** `crates/svet-world/src/*` (visibility), the workspace's `tests/`,
  `examples/` and `benches/` that edit a world, `apps/flythrough/src/{fly,edits}.rs`,
  `apps/flythrough/src/run/pilot.rs`, `docs/consumer-guide.md`, `scripts/check-guide-examples.mjs`
  (if a quoted example changes), `CHANGELOG.md`.
- **Done when:**
  - A `compile_fail` doctest in `svet-world` (run by `cargo test --doc -p svet-world`, as
    Plan 0125's is): `world.apply(&op)` on an `Arc<World>` does not compile, with or without
    `test-support`.
  - A headless `--autopilot --seed 1` run's op log holds the carve, and its `return: ... hash
    match` line holds; a dig in a headless `--dig-at` run appears in the server's `ops()`.
  - The cross-platform vectors, the replay hashes and `apps/flythrough/tests/determinism.rs`
    are unchanged.

### Phase 6: the DST's two-cursor shadow under a streaming storm
- **Owner skill:** dev
- **What:** Scenarios own a `WorldWriter`; the disk scenario's streamer owns the `Residency`.
  A new invariant in `invariants.rs`: a shadow copy of the world kept only from the feed by
  two cursors, one pulling every step, one paused while the focus moves fast enough to load
  and evict past the `Gone` cap (so `removals_lost` fires), then catching up at `max` a step.
  After every step: no pull returned more than `max`; unread entries never exceed resident
  plus the cap; each shadow, once caught up, equals the world.
- **Files touched:** `crates/svet-dst/src/{invariants,scenario,stream_steps,disk}.rs`, a
  new scenario under the crate's seeds, `crates/svet-dst/tests/*`.
- **Done when:**
  - A gate seed of the storm scenario passes in under 10 s (CPU; the long sweep is the soak
    tier's), and a mutant that skips the index move on eviction is caught and shrunk to a
    `.dst` file (a test that applies the mutant behind a test-only switch).
  - The existing DST seeds' hashes are unchanged.

### Phase 7: the sustained-flight soak bar
- **Owner skill:** dev
- **What:** The readings that set `pull_max`, the `Gone` cap and the ring's size. On the RTX
  3080 Laptop and the RADV RENOIR (`--adapter`, Portable), headless, `--source outdoor` (and
  the cave if Phase 1 found the outdoor not saturating), base (Phase 1's binary) and tip:
  300 s straight at `--glide 120` (12 m/s, 1.875 chunks a second) and at `--glide 300`
  (30 m/s, 4.69 chunks a second), and a teleport run: a first load at an `--eye` start, then
  `--jump-at 120,3200,0,0` (50 chunks, past twice `r_lod` 24), `--exit-after 300`. Twelve
  runs of 5 minutes (about one hour of quiet GPU), each under the 20-minute line.
- **Files touched:** `docs/plans/logs/0132.md`; `crates/svet-world/src/store/feed.rs` and
  `crates/svet-render/src/gpu_world/mod.rs` only if a reading moves a constant.
- **Done when** (bars, read per second over each run):
  - The frame's wall p99 within 16.6 ms (RTX) and 33.3 ms (RENOIR); where the base already
    misses it, the tip's no worse than the base's and `mirror sync: pull changes` plus the
    sliced passes under 0.5 ms at the p99.
  - `pending` and `unread` plateau: the last 60 s's maximum within 10 % of the second
    minute's, never above the window's chunk count and resident plus the cap respectively.
  - `scans` 0 over every tip run, and no pull over `pull_max`.
  - The teleport: in view landed after the first world frame and after the jump within
    section 2's lines (10 s RTX, 30 s RENOIR) and no later than the base.
  - If a bar misses, a sweep of `--feed-max` 512, 2048 and 8192 at `--glide 300` on the
    missing machine is read before any constant changes; a miss that no setting fixes goes to
    the architect, not into a tolerance.

### Phase 8: the owner's window
- **Owner skill:** human
- **What:** On Linux, in a window, the owner flies the outdoor hills fast with the keys'
  boost and then `--glide 300`, a few minutes each, base binary then tip, with `--flight-trace`
  printing in the terminal. The verdict: does loading lag recur while flying fast, and does the
  land arrive near first. A "no" or a regression routes to an architect amendment.
- **Files touched:** none (the orchestrator records the verdict in the readings log, after
  grepping the live log's `== owner note` lines).
- **Done when:** the owner's verdict is recorded with the runs' `flight summary:` lines.

## Data shapes

```rust
// illustrative
pub enum ChunkState { Full, Lod, Gone }
pub struct ChangeCursor { generation: u64 }            // reader state, never world state
pub enum Bricks { Union([u64; 8]), WholeChunk }
pub struct Change { pub chunk: ChunkCoord, pub state: ChunkState, pub bricks: Bricks }
pub struct Changes { pub entries: Vec<Change>, pub more: bool, pub removals_lost: bool }
impl World { pub fn changes(&self, c: &mut ChangeCursor, max: usize) -> Changes; }
impl World { pub fn into_writer(self) -> (WorldWriter, Residency); }
impl WorldWriter { pub fn world(&self) -> &Arc<World>; pub fn apply(&mut self, op: &EditOp) -> Result<EditResult, EditError>; }
```

## Budgets

- **Frame (section 2).** The feed must not cost the frame: a pull copies at most `pull_max`
  entries under the index's mutex. Arithmetic at the outdoor defaults (`r_full` 16, `r_lod` 24,
  a chunk 64 voxels): a straight glide sweeps the LOD ball's cross-section, about 1 810 chunks
  times the speed in chunks a second, and the full ball's, about 804. At `--glide 300` that is
  at most about 8 480 LOD inserts, 3 770 promotions, 3 770 demotions and 8 480 evictions a
  second, about 24 500 index moves, or 408 a frame at 60 fps and 817 at 30: under `pull_max`
  2048, so a reader that pulls every frame keeps pace with the feed and the backlog is the
  upload budget's alone. These are upper bounds (the streamer lands fewer); `pull changes`
  under 0.5 ms at the p99 is the bar, a guess until Phase 3 and 7 read it.
- **A late reader.** At full outdoor residency (17 077 full and 40 700 LOD chunks, 57 777,
  `docs/nfr/03-memory.md`), a new cursor reaches the head in 29 pulls at 2048 (28 of 2048 and
  one of 433).
- **Memory (section 3, RAM 4 GB).** Guesses by arithmetic, read by Phase 2's census: the index
  at about 90 B an entry, (57 777 + 4 096) x 90 B, about 5.3 MiB at the outdoor default (the
  ADR's 255 KiB counts the 2 897 full chunks of Plan 0124's ball only); the ring, 4 096 x
  96 B, 384 KiB; the brick masks freed, 17 077 x 64 B, about 1.0 MiB. Net about +4.6 MiB.
  `MirrorBudget::for_world`'s walk stays: it sizes a bounded world once at setup, a census.
- **Edits (section 4).** One index move and one ring append per changed chunk against the
  `HashSet` insert they replace: the edit bench stays under 2.0 ms (met today at 0.99 to
  1.00 ms); Phase 3 reads it.
- **Determinism (section 6).** The cross-platform vectors, the replay hashes and the DST seeds
  bit-identical (Phases 2, 4, 5, 6).

## Risks & open questions

- **Threading.** A pull holds the index's mutex while a writer may wait; `pull_max` bounds
  it. The streamer's `poll` and the server's tick run on the caller's thread, so the writer's
  generation order is fixed by ADR-0007's op order and `poll`'s order; the stream workers
  never write the index.
- **A wide signature break** in 0.x: Phase 5 is mechanical but touches tests everywhere; it
  runs when no other lane edits `crates/` tests (question 1).
- **The `Gone` cap at fast flight.** At `--glide 300` evictions can reach about 8 480 a second,
  so a reader paused for more than about half a second passes the cap of 4 096 and runs the
  sliced held-set check. The mirror pulls every frame and never does; a second view not drawn
  for a while does (question 3).
- **Drift from the ADR:** none in names; the ADR's memory figure counts the full tier only
  (Budgets).

## Owner questions

1. **Where it runs against Plan 0124.** (a) Phases 1 to 4 beside 0124's lane, Phases 5 to 8
   after 0124 merges and this branch merges main; (b) after 0124, serial; (c) before 0124.
   **Recommended (a):** no dependency either way, the shared files are few and the wide move
   waits for the merge, and 0129 waits on both anyway, so 0033's render half moves least.
2. **The window phase.** (a) Keep Phase 8, one short Linux window of fast flight, base then
   tip; (b) close on the soak readings alone. **Recommended (a):** the requirement is the
   owner's feel of fast flight, and on-screen results decide.
3. **The `Gone` cap and the ring.** (a) 4 096 each, as the ADR proposes, set by Phase 7's
   readings; (b) a `Gone` cap of 65 536 (about 5.6 MiB) so a reader paused up to about 7.7 s
   at `--glide 300` never runs the held-set check. **Recommended (a):** the only reader that
   pauses today is a test's; a larger cap is a constant change if a second view needs it.

## What this plan does NOT do

- The runtime layer's composition of writer, residency and cursors (Plan 0129).
- The streamer's order or the near wait (Plan 0124, ADR-0104), or the far field's clip
  chunks (Plan 0033; they stay out of the index).
- A cursor for the bake thread: it keeps the mirror's change list (ADR-0083).
- Parallel editing threads (`&self` on the writer, the ADR's Q1 (b)).
- The mirror's key taking the footprint rank (the ADR leaves it to Plan 0124 or after).

## Implementation log

> Written by `dev`: one row per phase, then the close block. Readings, attempts and resume
> notes go to `docs/plans/logs/0132.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the flight's readings on today's feed | dev | done; readings in [logs/0132.md](logs/0132.md); `scans` read 3, not the expected 2; flag rows in a new `cli/flight.rs`; `app.rs` and `test_support.rs` gain `flight: None` | `26e2e2c9` |
| 2: the change index, the edit ring, the cursor | dev | done; readings in [logs/0132.md](logs/0132.md); census 7.34 MiB at 133 B an entry (guessed 90 B); a demotion's store removal leaves the entry `Full` until its mips or its eviction | `68336a57` |
| 3: the mirror on its cursor | dev | done; readings in [logs/0132.md](logs/0132.md); `apply_events` still drops the evicted chunks (`gpu_mirror_tiers` asserts it before a sync); the mirror's reader in a new `gpu_world/feed.rs`; `pull changes` self p99 1.29 ms (cave) and 1.43 ms (glide 300), loaded | committed with this row |
| 4: the writer and the residency handle | dev | not started | |
| 5: the old writers close; the testbed through the server | dev | not started | |
| 6: the DST's two-cursor shadow | dev | not started | |
| 7: the sustained-flight soak bar | dev | not started | |
| 8: the owner's window | human | not started | |

### Notes

- Phase 1, the tree's names against the plan's: the flag rows live in a new
  `apps/flythrough/src/cli/flight.rs`, chained into the Diagnostics section from
  `cli/loading.rs` (`cli/flags.rs` sits at the 1200-line cap), not in `cli/flags.rs`;
  `run/mod.rs`'s `Run` gains `flight`, so its two constructors (`apps/flythrough/src/app.rs`,
  `apps/flythrough/src/test_support.rs`) set `flight: None`. The `resident` and `queued` columns
  read `Streamer::stats()` (no walk), so `World` gains only `scans()`. The counter is an
  `AtomicU64` on `ChunkStore`.
- Phase 1's reading: `scans` read 3 where the plan expected 2; the third is unattributed by a
  run (by reading, `svet_net::Server::new`'s `CoarseGrid::build`). The in-view landing read none
  in the headless glide (bake thread off headless).
- Phase 3, against the plan's text: `GpuWorld::apply_events` keeps dropping the chunks its
  events evicted (the What says it stops). `gpu_mirror_tiers`' streamed-residency test, which
  the done-when keeps unchanged, asserts the live bytes fall and the slots free at
  `apply_events`, before any sync. The feed's `Gone` entries drop the same chunks at the next
  sync for a caller that passes no events (`gpu_mirror_two_views`' second view takes none).
- Phase 3, the tree's names against the plan's: the mirror's reader, its sliced passes and
  `apply_events`/`drop_chunk`/`drop_record` (moved out of `gpu_world/mod.rs`, which sits at the
  1200-line cap) are in a new `crates/svet-render/src/gpu_world/feed.rs`; the changed-brick mask
  rides `slot.rs`'s `Bricks::Chunk`, so `slot.rs`, `image.rs` (a comment), `image/tests.rs` and
  `settings/tests.rs` (the new `pull_max` field) change too. `--feed-max` is a row of
  `cli/flight.rs` (`FlightArgs::feed_max`; `cli/flags.rs` at the cap), named through
  `hud::mirror_sync_row`, so `hud/modes.rs`, `cli/tests.rs` and the three banner lines of
  `setup.rs` change. `profiler/names.rs` gains the new scope's row (its test requires one).
  `tests/path.rs`' expected `sync:` line gains the two new fields. The two fly-through tests
  that called `ChunkStore::mark_dirty` after a store insert drop the call. The svet-render test
  support's oracle comparison moved to `tests/support/oracle.rs` (`compare_mirrors`), shared
  by `gpu_mirror_schedule` and the new test; `gpu_mirror_schedule`'s test
  `a_brick_written_without_mark_dirty_fails_naming_it` keeps its name.
- Phase 3, choices the plan leaves open: a sync with neither a byte nor a time budget reads
  the feed to its end and runs each sliced pass to its end (the done-when's oracle is "a fresh
  mirror after one unbudgeted sync"); a pull's `Gone` entries drop in coordinate order (the
  freed slots' order then does not follow the workers' timing; `gpu_mirror_image` compares two
  worlds streamed apart); `queued_bricks` and `feed_backlog` are `svet_render::debug` readings,
  not `GpuWorld` methods (`tests/surface.rs` pins `GpuWorld`'s pub fns).

### Close triggers

## Followups

- ADR-0106 accepted at the close.
