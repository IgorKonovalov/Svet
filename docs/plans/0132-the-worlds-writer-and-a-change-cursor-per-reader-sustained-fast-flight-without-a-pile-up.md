# 0132: The world's writer and a change cursor per reader: sustained fast flight without a pile-up

> **Status:** in-progress (approved by the owner, 2026-12-03). Phases 1 to 8 done; the close review is next.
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
- **Done when** (exact bars as counts; noisy quantities as tip over base in the same batch;
  no absolute line: the lines the base misses too are the engine's, in `docs/backlog.md`,
  "The streamed mirror uploads a fraction of what a fast flight lands"):
  - Exact, every tip run: `unread` 0 after each sync's pull (so under resident + in flight +
    the `Gone` cap), no pull over `pull_max`, `scans` flat from the first `flight:` line to
    the last, `pending` never above the window's chunk count. **Held.**
  - The feed's pull: `mirror sync: pull` under 0.5 ms at the p99 (ADR-0106's claim).
    **Held** (0.25 to 0.29 ms on the glides).
  - The moved passes, glides only (a standing run's are under the clock's floor): `select
    chunks` self plus `pull changes` total at the p99 no higher than the base's `select
    chunks` p99. **Held** (0.19 to 0.50 of the base's).
  - `pending`, last 60 s maximum, tip over base at most 1.10. **Held** (0.89, 1.07, 1.01,
    1.00). The rise on the RTX is the streamer catching up into a mirror that uploads a
    fraction of what lands, base and tip alike.
  - Frames from 10 s on (the count, so the mean frame time), tip over base at least 0.98,
    and the teleport's landing after the jump, tip over base at most 1.05: **re-read by
    Phase 7b** in alternating pairs (read here once each under unequal load: 0.96 on the RTX
    at `--glide 300`, 1.10 on the RENOIR's landing; every other run within the bar).
  - The `--feed-max` sweep was read: no setting moves a bar, `pull_max` stays 2048 and the
    caps 4096. A2 (the quiet re-read) is dropped: Phase 7b's same-batch pairs answer it.

### Phase 7b: the pending set by place; the re-key goes
- **Owner skill:** dev
- **What:** The plan's own regression, by the code reading (readings log, "Phase 7: the
  architect's reading"): the sliced passes run inside the sync's 6 ms budget, and at `--glide
  300` the re-key never ends, so every sync pays a full slice (0.65 ms) and uploads about a
  tenth fewer chunks than the base's median sync. The fix removes the re-key instead of
  slicing it: the waiting chunks are held by place, not by distance. `WindowQueue` keeps a
  map from a 4-chunk cell (each axis `>> 2`) to a 64-bit mask of its waiting chunks, and a
  count; queueing sets a bit, unqueueing clears it, a focus change costs nothing. `select`
  walks them nearest first without a stored order: a min-heap of the non-empty cells keyed by
  the least squared distance from the focus to the cell's box, and a min-heap of `(distance,
  coord)` candidates from the opened cells; it opens cells while the nearest unopened bound
  is not above the nearest candidate, then pops. That is the order a fully re-keyed set
  gives, which the tip's `pending` then `rekey` walk does not. The walk stops where selection
  stops. By arithmetic at most 14 x 14 x 14 = 2 744 cells a sync, one bound and one push
  each (a guess: under 0.06 ms against 0.65).
- **Removes:** `WindowQueue::{pending, rekey, pending_d2, pending_focus}`, `enqueue_keyed`,
  the `rekey` pass with its `mirror sync: rekey` scope and names row, `SyncStats::rekey_left`
  with its report field and the trace's `rekey left` column and doc row.
- **Files touched:** `crates/svet-render/src/gpu_world/{window,feed,mod}.rs`,
  `apps/flythrough/src/{report.rs,profiler/names.rs,run/flight_trace.rs}`,
  `apps/flythrough/tests/path.rs`, `docs/flythrough.md`, `docs/plans/logs/0132.md`.
- **Done when:**
  - A CPU test: for a seeded set of waiting chunks (negative coordinates among them) and
    several foci in turn, with chunks queued and unqueued between, the walk yields exactly
    the set sorted by `(distance2, coord)`.
  - The gpu tier's `gpu_mirror_*` and `gpu_level_mirror` binaries pass unchanged; the
    profile holds no `mirror sync: rekey`; Phase 7's exact bars hold on every run below.
  - Runs under the perf lock, base and tip alternating (base, tip, base, tip), loaded or
    not: `--glide 300 --exit-after 120` on each machine, and on the RENOIR the teleport with
    `--jump-at 60,3200,0,0 --exit-after 150`. Twelve runs, about half an hour. Read as the mean of
    the tips over the mean of the bases:
    the `sync:` lines' `select` p50 at most 1.5 (today 3.2 RENOIR, 2.9 RTX); their `chunks`
    a sync p50 at least 0.97 (today 0.90, 0.91); frames from 10 s on at least 0.98; the
    landing after the jump at most 1.05. Where the two bases differ from each other by more
    than the bar's margin, the reading is written as unresolved, not as a miss.
  - A miss goes to the architect with the runs' `sync:` lines; no variant.

### Phase 7c: the frames' gap placed (amended 2026-12-04, architect reading)
- **Owner skill:** dev
- **What:** One measurement, no code change. Phase 7b's frames miss is a body gap (tip 1.056
  of the base's frame interval, six pairs of six) plus machine stalls; the dumps put the gap
  in the shell's GPU wait, not in the sync (readings log, "the architect's reading of the
  frames miss"). A whole-run Tracy capture of both arms says which.
- **Hypotheses, ranked:** (1) the GPU finishes the tip's frame later (`svet-app/src/shell.rs:433`
  waits for it outside every scope), from what Phases 2 to 5 changed in the mirror or from the
  GPU's own clock state, not from 7b's diff; (2) a CPU cost outside the dump's last 240
  frames; (3) noise inside the bases' 6 % spread.
- **Files touched:** `docs/plans/logs/0132.md`; outputs under `live/p7c/`.
- **Done when:**
  - Outside the lock: both trees built `--release --features profiler-tracy` (the tip at
    `2f5884be`; the base `live/base-p1` plus `live/p7-base.patch`).
  - One exclusive perf-lock hold, four runs, tip, base, tip, base (about 15 min): `--headless
    --adapter RTX --source outdoor --lamp off --glide 300 --exit-after 120 --flight-trace
    --hud` (`--hud` runs the pass timer every frame), each under `tracy-capture -o
    live/p7c/<arm><k>.tracy -a 127.0.0.1 -f` started first and waited on by PID, with
    `nvidia-smi --query-gpu=utilization.gpu,clocks.gr,pstate,power.draw --format=csv -l 1`
    logged beside it.
  - The log holds, per run, over the events from 10 s after the first world frame
    (`tracy-csvexport -u`, and `-g` for the GPU spans): the body's mean frame interval (the
    `mark: frame` lines, intervals up to 100 ms) and the stalls' sum; the `frame` zone's mean;
    the wait (interval less `frame`); each `gpu:<pass>` mean; the five zones with the largest
    tip-less-base time a frame; the GPU clock's and utilisation's mean.
- **The rule after it** (the body ratio is read on intervals up to 100 ms; a stalled run is
  named, not averaged in):
  - The wait holds two thirds or more of the gap in both pairs and the GPU clock is level:
    the `gpu:` passes that grew name the cause. It is not 7b's; the architect reads what the
    mirror holds on each arm, and the frames bar goes to the owner (Owner questions).
  - The wait holds it and the GPU clock differs by arm: the machine's; unresolved, 7b stands.
  - The `frame` zone holds it: the zones named get one fix phase from the architect.
  - No gap under the capture (body ratio at most 1.02): unresolved; 7b stands.
  - Phase 7's `unread` 0 is read on seconds with no frame over 1 s in them or in the 2 s
    before; a second after such a frame shows one `pull_max` pull and a remainder by design.

### Phase 8: the owner's window
- **Owner skill:** human
- **What:** On Linux, in a window, the owner flies the outdoor hills fast with the keys'
  boost and then `--glide 300`, a few minutes each, base binary then tip, with `--flight-trace`
  printing in the terminal. The verdict: does loading lag recur while flying fast, and does the
  land arrive near first. A "no" or a regression routes to an architect amendment.
- **Files touched:** none (the orchestrator records the verdict in the readings log, after
  grepping the live log's `== owner note` lines).
- **Done when:** the owner's verdict is recorded with the runs' `flight summary:` lines.
- **Verdict (owner, 2026-12-05; tip only, `--profile high`, RTX, two runs of about 30 s):**
  the land arrives near first: yes. Loading lag recurs: yes (keys), and at `--glide 300`
  "after some time its not loading fast enough". The feed's bars held in the window
  (`unread` 0, `pending` at most 450, `scans` flat, largest pull 618 of 2 048), so this
  plan's mechanism passes and the owner's requirement is not met: what lags is the
  streamer's generation, which this plan does not touch (the readings log, "Phase 8: the
  window and the architect's reading"). No amendment phase: the plan closes on its bars, and
  the lag goes to `docs/backlog.md`, "Fast flight outruns generation", for a plan of its own.
- **When:** after Phase 7b (recommended): the window judges loading lag in fast flight, and
  the tip before 7b uploads about a tenth fewer chunks a sync than the base it is compared
  with. The session is ready (`live/session0132.sh`); it takes 7b's binary.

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
4. **The frames bar (2026-12-04, after Phase 7b).** Frames from 10 s on with a 2 % margin
   reads CPU frame, GPU wait and machine stalls as one number, under bases that differ by
   6 %. (a) Read it as the body's frame interval (intervals up to 100 ms), tip over base at
   most 1.05, stalls listed beside it, and decide a GPU-side gap on Phase 7c's capture; (b)
   keep 0.98 on the frame count and re-run until a quiet batch. **Recommended (a):** today's
   body reads 1.056 on both batches, so the effect is real and stays visible; (b) cannot
   resolve under the lanes' load. **Owner, 2026-12-04: (a).**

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
| 3: the mirror on its cursor | dev | done; readings in [logs/0132.md](logs/0132.md); `apply_events` still drops the evicted chunks (`gpu_mirror_tiers` asserts it before a sync); the mirror's reader in a new `gpu_world/feed.rs`; `pull changes` self p99 1.29 ms (cave) and 1.43 ms (glide 300), loaded | `85493243` |
| 4: the writer and the residency handle | dev | done; readings in [logs/0132.md](logs/0132.md); before it `3ec8b771` (hygiene), `dd9ed096` (A1), `25ce1782` (B4); `Server::resimulate` takes a `WorldWriter`; the handle is `svet_world::Residency` beside `stream::Residency`; A2 not taken | `b25459c7` |
| 5: the old writers close; the testbed through the server | dev | done; readings in [logs/0132.md](logs/0132.md); the autopilot's dig waits a tick for its result (a `Carve(seq)` leg); `WorldRig` takes `impl Into<Arc<World>>`; `Client::owned_writer` (test-support); `gpu_level_mirror` fails from Phase 3 on (Notes); A2 not taken | `65696c40` |
| 6: the DST's two-cursor shadow | dev | done; readings in [logs/0132.md](logs/0132.md); before it `d70d03b6` (`gpu_level_mirror`, option 2); the storm, its shrink and its `.dst` text in a new `svet-dst/src/storm.rs`; the mutant's switch `World::plant_skip_gone` (test-support) in `svet-world` (Notes) | `ace4c15a` |
| 7: the sustained-flight soak bar | dev | done with bars missed (Notes); readings in [logs/0132.md](logs/0132.md), all loaded; the trace gains `in flight`, `rekey left`, the from-10 s count and `largest pull`; base rebuilt with the count; A3's variant read and reverted; no constant moved; A2 not taken | `ba2a7ef4` |
| 7b: the pending set by place; the re-key goes | dev | done, frames unresolved (Notes); readings in [logs/0132.md](logs/0132.md), loaded; `PendingSet` and `PendingWalk` in `window.rs`; the entering list re-sorts by its focus (`focus_moved` goes) | `2f5884be` |
| 7c: the frames' gap placed | dev | done; readings in [logs/0132.md](logs/0132.md), loaded; body tip over base 1.0014 under the capture (no gap: the rule's unresolved branch, 7b stands; within question 4's 1.05), stalls on both arms | `e6443786` |
| 8: the owner's window | human | done 2026-12-05; verdict in Phase 8: near first yes, loading lag recurs (generation, not the feed); readings in [logs/0132.md](logs/0132.md) | recorded by the architect |
| review fix: the reading rigs go | dev | done; `--feed-max` and `--jump-at` deleted with their parse tests and doc rows; `mirror_sync_row` takes the budget alone, the `--path` refusal goes, the landing reads from the first world frame only; `GpuWorldConfig::pull_max` stays (API, default 2048) | committed with this row |

### Notes

- Phase 1, the tree's names against the plan's: the flag rows live in a new
  `apps/flythrough/src/cli/flight.rs`, chained into the Diagnostics section from
  `cli/loading.rs` (`cli/flags.rs` sits at the 1200-line cap), not in `cli/flags.rs`;
  `run/mod.rs`'s `Run` gains `flight`, so its two constructors (`apps/flythrough/src/app.rs`,
  `apps/flythrough/src/test_support.rs`) set `flight: None`. The `resident` and `queued` columns
  read `Streamer::stats()` (no walk), so `World` gains only `scans()`. The counter is an
  `AtomicU64` on `ChunkStore`.
- Phase 1's reading: `scans` 3, not 2 (the third by reading `Server::new`'s `CoarseGrid::build`);
  no in-view landing in the headless glide (bake thread off headless).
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
- Phase 4, against the plan's text: `Server::resimulate` takes a `WorldWriter`, not a `World`
  (its callers read the re-simulated world afterwards through `WorldWriter::world`, and
  `svet-net`'s and the fly-through's tests assert its hash); `svet_dst::fault_steps::replayed_below`
  returns `Arc<World>`; `ClientWorld::Owned` holds a `WorldWriter` (was `Box<World>`), and
  `Client::owned` drops the residency handle it mints.
- Phase 4, names: the residency handle is `svet_world::Residency` (the crate root), and
  `svet_world::stream::Residency` (the radii, `StreamConfig::residency`) keeps its name; the
  stream module imports the handle as `ResidencyHandle`, and the tests that import the radii
  name the handle `svet_world::Residency`.
- Phase 4, the tree's names against the plan's: `WorldHost` holds `&mut WorldWriter` and is no
  longer `Copy`; its queries moved into a `pub(crate)` `WorldView` (`world_host.rs`) that the
  server's tick host reads through. `svet-dst`'s `Runner::world` is a method over a private
  writer (was a public `World` field), so `svet-dst/src/lib.rs` changes; `sim_steps.rs` and
  `fault_steps.rs` change for their replays. The fly-through's `Stream` holds the residency
  handle (`Stream::poll`); `start_run` takes the streamer's parts and builds the `Stream` after
  `into_writer`, so `app.rs`, `run/{frame,loading,mod,switch}.rs`, `run/loading/pre_roll.rs`,
  `replay.rs` and `test_support.rs` change. Files outside the phase's list changed only for the
  new signatures: `svet-script-wasm`'s `tests/{determinism,equality}.rs` and `benches/boundary.rs`
  (`WorldHost::new`, `Op::apply`, `Server::new`), `svet-net`'s `benches/tick.rs`, the tests of
  `svet-world`, `svet-net`, `svet-render` (`gpu_mirror_{image,schedule,tiers,two_views}`) and
  the fly-through that poll a streamer, build a server or apply an `Op`, and
  `docs/consumer-guide.md` (the `solo_server` quote, by `check-guide-examples --write`).
- Phase 4: the `&self` edit entry points on `World` are still called outside tests by
  `apps/flythrough/src/run/pilot.rs` (the autopilot's carve), `svet-net`'s `test_logic::slab_world`
  (feature `test-support`) and examples and benches (`svet-app` `minimal_window`, `svet-world`
  `edit_and_query` and its benches, `svet-net` `benches/tick.rs`, the fly-through's `bake`,
  `hero` and `settle`); Phase 5 moves them.
- Phase 5, the tree against the plan's text: the runtime digs (`fly.rs`) and `edits.rs`' box went
  through the server before this phase; the errors in those files were their tests. The
  autopilot's carve is submitted in `Leg::Settle` and its result comes back a tick later by seq
  (a new `Leg::Carve(seq)` in `autopilot.rs`, taken from the client's events in
  `run/edit.rs`' `tick_server`), so it now also reaches `Run::edited` (the streamer's
  `note_edits` included). `--save` needs `--level` and `--autopilot` refuses it, so the
  autopilot prints `autopilot: op seq N in the server's op log: true|false` for the done-when;
  `cli/mod.rs`' doc line on the autopilot's carve changed with it.
- Phase 5, files outside the phase's list, changed for the new signatures: `svet-world`'s
  `writer.rs` gains the bench forms (`apply_counting_spans`, `apply_capturing` under
  `bench-internals`, `apply_staged` under `edit-stages`) and the contracts' doc text moved there
  from `World`'s now-private methods; `svet-net`'s `Client::owned_writer` (feature
  `test-support`, `#[doc(hidden)]`) for `tests/owned.rs`' deliberate divergence;
  `svet_render::test_support::WorldRig::{new, with_config, on}` take `impl Into<Arc<World>>` and
  its `world` field is an `Arc<World>`; the fly-through's `test_support::bare_run` takes a
  `WorldWriter`; `README.md` and `svet-world`'s crate doc (both doctests) edit through the writer;
  `svet-assets`' `scene.rs` doc names `WorldWriter::stamp`.
- Phase 5, test worlds generated instead of edited where a `World` must be handed over by value:
  `svet_net::test_logic::slab_world`, `svet-net`'s `tests/kinds.rs` `sliver_world` and the
  fly-through's `structure_tests::rock_box_generated` (the limit test narrows `edit_axis_max`
  under the carve's extent) write the same voxels from a `FnSource` of disjoint boxes.
- Phase 5: the guide's quoted `edit_and_query` example writes its raycast on one call (its
  `unwrap` in the assert) to stay under `check-guide-examples`' 60 consumer lines.
- Phase 5, one test's order: `edits.rs`' `a_ledge_on_a_shell_sliver_is_wedged_and_reported_again_only_once_changed`
  wrote its second lump on the world past the server after three ticks; with no writer left
  outside the server it is written by the writer before `native_net` takes it. Its assertions
  are unchanged: the first dig's support query still does not reach the lump.
- Phase 5: the `compile_fail` doctest names `E0624` (a private method); it passes with and without `test-support`.
- Phase 5, a finding from Phase 3, not fixed here: `flythrough::gpu_level_mirror
  syncs_past_one_belt_chunk_build_the_same_mirror` (a 16 MiB-budgeted sync's mirror read back
  byte for byte against one unbudgeted sync's) fails `buffer 0 differs` from `85493243` on and
  passes at `68336a57`; no gpu run of Phases 3 and 4 named that binary. Whether the budgeted
  cursor sync loses or stales a brick, or only places slots in another order (the test reads
  the pool by slot), is for the architect; the gate fails on it until then. Read by position
  (log, finding 1): the same bricks, another slot order (a budgeted sync ranks only its first
  `pull_max` pull). 2026-12-04, orchestrator: option 2, the test's budgeted mirror pulls past
  the level's chunks; its byte-for-byte assertion stays.
- Phase 6, files outside the phase's list: the mutant's switch is `svet-world`'s
  `World::plant_skip_gone` (feature `test-support`; `store.rs`, `store/feed.rs`): while on,
  `ChangeFeed::gone` returns, so every removal (an eviction at either tier, a dropped demotion)
  keeps its entry. `svet-dst/Cargo.toml` gains a `svet-world` dev-dependency with the feature;
  the library never calls it (`storm::run` takes a `setup` the test plants it through).
  `lib.rs` gains `pub mod storm`.
- Phase 6, the tree against the plan's text: the storm (generation, runner, shrink, `.dst`
  text) is a new `svet-dst/src/storm.rs`; `scenario.rs` and `disk.rs` are unchanged (the
  scenarios and the disk streamer own the writer and the residency since Phase 5).
  `stream_steps.rs` only makes `draw_move` and `draw_edit` `pub(crate)`. The storm shrinks with
  its own `ddmin` and writes its own text (`storm seed`, `world noise seed`, the streamed
  steps' grammar, `paused ` before a step the second reader skips), not `shrink.rs` and
  `scenario_text.rs`, whose `Scenario` holds no streamed step; its failure names a check
  (`pull`, `unread`, `shadow`), not a `report::Invariant`.
- Phase 6, choices the plan leaves open: a caught-up reader is compared with the world only
  at a step it pulled with nothing in flight (`StreamStats::in_flight` 0): a demoting chunk has
  left the store while its entry reads `Full`, and the reader keeps its copy meanwhile. Pulls
  of 16 entries, caps `gone` 8 and `ring` 16, residency `r_full` 1 and `r_lod` 2. The first
  reader, pulling every step, also reads `removals_lost` (5 times on the gate seed): a settle's
  changes outrun 16 entries a step. The mutant test runs a 24-step storm (the gate's 48) so its
  shrink stays under the soak line.
- Phase 7: `flight_trace.rs` and `docs/flythrough.md` change (B5 and C's readings); the base is
  Phase 1's tree plus the from-10 s count; all readings loaded. Bars missed (readings log), base
  beside each: frames on every glide (base too; RENOIR tip over base at 33.3 ms); RTX `pending`
  rising (base too; no `--feed-max` fixes it); teleport landing past the lines (base too; RENOIR
  tip 3.5 s later); C's teleport passes. A3's variant read and reverted. No constant changed.
- Phase 4, A1: `rekey_left` read at the sync's end (gone in 7b); `held check` entered only while
  a check runs; `gpu_world/readings.rs` unchanged (`SyncStats` is in `gpu_world/mod.rs`).
- Phase 7b: rtx-g300's frames 0.947 (bar 0.98, bases 4.0 % apart), unresolved by its rule; read again in 7c.

### Close triggers

## Followups

- ADR-0106 accepted at the close.
- The owner's requirement (fast loading without lag in a fast flight) stays open past this
  plan: `docs/backlog.md`, "Fast flight outruns generation" (Phase 8's verdict).

## Amended 2026-12-04 (architect): after Phases 1 to 3

From the dev's notes on Phases 1 to 3, the readings log's Phase 1 to 3 sections and a reading
of `crates/svet-render/src/gpu_world/{feed,window,mod}.rs` and `crates/svet-world/src/store/feed.rs`
at `85493243`. No GPU run backs this amendment (the machine was loaded); the arithmetic below
is from the code and the logged readings. ADR-0106's decision stands; nothing here needs an
owner pick. Phase 4 starts as written, with step A1 added. Where this section and a phase's
text above disagree, this section wins.

### A. `mirror sync: pull changes` (notes 8 and 9)

**What the scope holds, by the code.** `pull_changes` runs four things under the one scope:
(1) the pulls (`World::changes`, then `take_change` per `Full`/`Lod` entry and `drop_chunk` per
`Gone`); (2) the re-key, `rekey(slice)`: up to `pull_max` pops from `window.rekey`, each a
`BTreeSet` insert into `pending` and a `HashMap` insert into `pending_d2`; (3) the entering
lookups, `enter`: up to `pull_max` chunks, each two hash probes on the mirror and, for a chunk
not held, `store().contains` and `World::lod` (two read locks, an `Arc` clone); (4) the held-set
check, which runs only after `removals_lost` and never fired in the glide (the mirror pulls
every frame). The `BTreeSet::append` of a focus change (`reconcile_window`) is in `select
chunks`' self time, not here.

**The arithmetic.** At `--glide 300` the focus chunk changes 4.69 times a second; at the run's
about 45 frames a second that is one change every 9.6 syncs. Each change moves the whole
pending set (about 25 000 chunks, Phase 1 and 3's `pending`) into `rekey`, and re-keying it at
2 048 a sync takes 12.3 syncs. **So at `--glide 300` the re-key never completes: every sync
re-keys a full slice of 2 048.** At a guessed 0.3 to 0.4 us for the two set operations and the
map insert on sets of 25 000, that is 0.6 to 0.8 ms a sync, which matches the glide's p50 of
0.71 ms. The pull itself moves 8 086 to 12 368 entries a second (Phase 3's `pulled`), about 180
to 270 a sync, a few tens of microseconds by the same guess. The cave flies slowly: its p50 of
0.004 ms is a sync with no focus change, and its p99 of 1.29 ms fits a focus change's slices
(re-key plus an entering slab; the window side is 2 x (24 + hysteresis) + 1, so a slab is about
2 500 chunks, 2 048 looked up the first sync). **Dominant cost, by reading: the re-key (p50),
with the entering lookups at the moves (p99); the feed's own pull is small.** A profile still
has to confirm it (step A1).

**What the 0.5 ms bar meant.** The Budgets' bar was a guess for the pull alone (408 entries a
frame). The re-key and the entering lookups were in the base too, done whole inside `select
chunks` at each focus change: Phase 1's base read `select chunks` p99 5.98 ms; the loaded tip
reads `select chunks` 1.14 plus `pull changes` 1.43 ms. The slices moved that cost and spread
it; they did not add it. The bar is restated in Phase 7.

**What Phase 4 onward does:**

- **A1 (dev, with Phase 4, its own commit `perf(render): ...`):** nested profiler scopes inside
  `mirror sync: pull changes`: `mirror sync: pull` (the pulls and their entries), `mirror sync:
  rekey`, `mirror sync: enter`, `mirror sync: held check`, each with its row in
  `apps/flythrough/src/profiler/names.rs`. `SyncStats` gains `rekey_left` (the chunks in
  `window.rekey` after the sync), carried in the report's sync fields. No behaviour change;
  the gpu tier's `gpu_mirror_*` binaries pass unchanged. Files: `crates/svet-render/src/gpu_world/{feed,mod,readings}.rs`,
  `apps/flythrough/src/{report.rs,profiler/names.rs}`, `apps/flythrough/tests/path.rs` (its
  expected `sync:` line).
- **A2 (dev, the first quiet-gate pass before Phase 7; Phase 7's first runs if none passes
  sooner):** the quiet re-read owed by Phase 3: the cave bench, base `live/bin/flythrough-p1`
  against the A1 tip, and a 60 s `--glide 300 --flight-trace` with the A1 tip against Phase 1's
  base dump, by `profile-top.mjs --against`, RTX, quiet. Written to the readings log with the
  four sub-scopes' self p50 and p99 and `rekey_left` by second. Phase 3's cave wall pair
  (20.13 against 24.44 ms) is void and is not cited again.
- **A3, the stop rule.** (a) If the quiet `mirror sync: pull` p99 is over 0.5 ms, the feed's
  pull misses ADR-0106's claim: route to the architect, no variant. (b) If Phase 7's restated bar and
  the frame bar hold, nothing changes. (c) If either misses and `rekey` is the largest
  sub-scope, try **one** variant: key the pending set to the focus snapped to a 4-chunk grid,
  so a re-key starts a quarter as often and completes at `--glide 300` (25 000 / (4 x 9.6), about
  650 a sync, under the slice). Keep or revert it on the `rekey` sub-scope, the frame and the
  teleport's in-view landing (no later than before the variant). If it misses too, route to the
  architect. **Not tried:** a smaller per-sync slice on its own. It lowers the cost per sync
  but leaves the re-key further behind (at 512, 49 syncs a pass against 9.6 between changes),
  so selection walks more stale keys. Phase 7's `--feed-max` sweep reads it anyway, because
  `pull_max` sets the slices too. `pull_max` stays one knob for the pull and the slices.

### B. The other notes

1. **`scans` (Phase 1, note 1):** the third walk is `svet_net::Server::new`'s `CoarseGrid::build`,
   one walk at setup, by reading. Phase 3's tip reads 1 on every line. Phase 7's "scans 0" is
   restated: **`scans` flat over every tip run**, its value at the first `flight:` line equal
   to its value at the last (1 today). A rise at the jump, or anywhere after the first line,
   is a miss.
2. **The in-view landing (Phase 1, note 2):** it reads at the first frame whose live queue step
   stops draining after one that drained. In a glide new chunks keep entering view, so "none
   read" is expected there and is not a miss. The teleport runs take **no `--glide`**: the
   camera stands at the `--eye` start, then at the jump target, so the queue can drain. If a
   teleport run prints `in view landed: none read`, rerun it once with `--bake-thread on`; if it
   still reads none, route to the architect.
3. **The per-second p99 (Phase 1, note 3):** under 100 frames a second the nearest-rank p99 of a
   second is its max. Phase 7's frame bar reads **the whole run**: the frames over the section 2
   line (16.6 ms RTX, 33.3 ms RENOIR) at most 1 % of the run's frames after its first 10 s
   (the first load), counted from the per-frame wall times the trace already keeps. Where the
   base already misses, the tip's count is no higher than the base's. The per-second line
   (its max) is the lag-recurrence reading: the seconds over the line in the last 60 s are no
   more than in the second minute.
4. **Index memory (Phase 2, note 4):** accepted. 7.34 MiB at the outdoor default read (133 B an
   entry, the hash map just past a doubling), about 8.3 MiB with both caps full, against
   section 3's 4 GB of RAM (0.2 %). The Budgets' 90 B and 5.3 MiB were a guess; the close
   writes the reading. Merge `Slot::resident_gen` into `whole_after` (both mean "a cursor
   older than this reads the chunk whole"; `resident` sets it to the slot's generation, a
   trim takes the max). The slot drops from 32 to 24 B, about 0.9 MiB at 114 688 slots. Its
   own `refactor(world)` commit in Phase 4, `tests/feed.rs` unchanged.
5. **Demotions in flight (Phase 2, note 5):** confirmed. The bound is **unread <= resident +
   demotions in flight + the `Gone` cap**, and resident + cap once the streamer is idle. The
   streamer counts no demotions apart, so the invariants use `StreamStats::in_flight` (loads and
   demotions queued or running), an upper bound: Phase 6's invariant asserts `unread <=
   resident_full + resident_lod + in_flight + gone cap` after every step, and `unread <=
   resident + cap` after a step that ends in `wait_idle`. Phase 7's `unread` bar reads the same
   sum, and the `flight:` line gains an `in flight N` column for it (`apps/flythrough/src/run/flight_trace.rs`,
   Phase 7).
6. **`World::with_feed_caps` public (Phase 2, note 6):** accepted: a builder beside
   `with_limits`, which Phase 7's readings may set. Phase 5's guide text names it in one line.
7. **`apply_events` still drops evictions (Phase 3, note 7):** accepted. The `Gone` entries
   still reach every reader (the second view in `gpu_mirror_two_views` takes no events), so the
   feed stays complete; the early drop frees a fast flight's slots a sync sooner, and the
   `Gone` entry is then a no-op. ADR-0106's "stops dropping evictions" does not hold. The
   close accepts the ADR with an `## Outcome` that says so; the decision is unchanged.
8. Section A.
9. Section A, A2.
10. **The unbudgeted sync drains the feed (Phase 3, note 10):** accepted. It is the oracle's
    "one unbudgeted sync"; budgeted syncs pull once a sync.
11. **CHANGELOG and a test name (Phase 3, note 11):** Phase 5's CHANGELOG entry lists Phase 3's
    removals too (`ChunkStore::{mark_dirty, take_dirty, dirty_len}`, `Chunk::{is_dirty,
    any_dirty, dirty_slots, clear_dirty}`) beside the writer's break. Phase 5 renames
    `gpu_mirror_schedule`'s `a_brick_written_without_mark_dirty_fails_naming_it` to
    `a_brick_written_outside_the_feed_fails_naming_it` (`crates/svet-render/tests/gpu_mirror_schedule.rs`
    joins Phase 5's files).
    Separately, `node scripts/check-comment-hygiene.mjs` fails at `85493243` on
    `crates/svet-render/src/gpu_world/feed.rs:303` ("no longer" in a test's doc comment); Phase 4's
    first commit restates it as a property ("ends with nothing held that the world does not hold").

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the
readings log. The dated section above predates this rule; its A3 and its Phase 7 bars are
replaced by Phases 7 and 7b as written.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-04 | architect | 7, 7b, 8 | Phase 7's bars restated as same-batch ratios against the base, the lines the base misses too moved to the backlog; Phase 7b added (the pending set by place, the re-key removed); Phase 8 after 7b. |
| 2026-12-04 | architect | 7c | Phase 7c added after 7b missed its frames bar: one Tracy capture of both arms places the gap (GPU wait or CPU zone) before any fix; the frames bar and `unread` 0 get their reading rules; no existing phase text changed. |
| 2026-12-05 | architect | 8 | The window ran tip only at `--profile high`, two runs of about 30 s; the verdict is recorded in the phase: the feed's bars held, loading lag recurs from generation, routed to the backlog with no fix phase here. |
