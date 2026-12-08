# ADR-0106: The world is written through a writer it was moved into, and each reader follows its changes by its own cursor

> **Status:** accepted (2026-12-05, at Plan 0132's close)
> **Date:** 2026-12-03
> **Related plan(s):** [Plan 0132](../plans/done/0132-the-worlds-writer-and-a-change-cursor-per-reader-sustained-fast-flight-without-a-pile-up.md)
> (drafted 2026-12-03, awaiting the owner's approval; this ADR is accepted at its close). The plan follows [Plan 0125](../plans/done/0125-the-api-surface-a-consumer-root-per-crate-the-scale-from-the-mirror.md)
> (whose Phase 9 is the interim) and comes before the runtime-layer plan (`docs/backlog.md`,
> "An engine runtime layer out of the testbed"). Refines [ADR-0002](0002-brick-map-layout-and-per-chunk-locked-access.md)
> (the access model) and [ADR-0007](0007-server-op-log-byte-channel-shared-and-owned-clients.md)
> (the shared client). Source: `docs/reviews/2026-12-03-api-surface-review.md`, findings R3 and
> R4, owner's answer Q6 (a).

Names are Plan 0125's post-merge ones: American spelling, `svet_world::layout::ChunkStore`, the
`test-support` feature, `svet_world::stream::*`. Where 0125 has not landed yet, the tree still
has the old ones.

## Decision

**Writing a `World` takes a `WorldWriter`, a handle the `World` is moved into. `&World` and
`Arc<World>` read and never write. The streamer writes residency through a second handle,
`Residency`, minted with the writer. Readers follow the world through a change index that
holds one entry per chunk, at the generation of its latest change, so pending work is
coalesced per chunk and bounded by what is resident, however fast the world changes. Each
reader keeps its own `ChangeCursor`, pulls at most a fixed number of entries a frame, and
orders its own work nearest first; no reader ever rescans the world. A small ring of edits
alone carries the brick-level detail, and a reader it has outrun re-reads whole chunks instead
of rescanning.** (Amended 2026-12-03 by the owner's answers; the change feed replaces the
draft's bounded ring with `Lagged` and a resync. See the note at the end.)

- **One writer per world, by move.** `World::into_writer(self) -> (WorldWriter, Residency)`
  consumes the world and puts it in an `Arc`. Neither handle is `Clone`. `WorldWriter::world()`
  hands out `&Arc<World>` for readers. No path from `&World` or `Arc<World>` makes a writer, so
  uniqueness costs no runtime flag.
- **The writer holds every edit entry point**, on `&mut self` (owner, Q1 (a)): `apply`,
  `stamp`, `drop_region`, `remove_region`, `pile_rubble` and their `_decoded` and `_through`
  forms, `replay`. `Op::apply` takes `&mut WorldWriter`. On `World` they become `pub(crate)`.
  `&mut self` puts "one writer at a time" in the type, which is already the op log's order
  (ADR-0007): a server applies at its tick, in `seq` order. Interior mutability under ADR-0002's
  per-chunk locks stays: readers on other threads keep reading while the writer writes, and
  nothing takes a world-wide lock.
- **`Residency` belongs to the streamer** (owner, Q2 (a)). `Streamer::poll` and `wait_idle`
  take `&mut Residency` in place of `&World`. `Residency` has no public writer of its own: the
  store's `insert`, `remove` and `write_lock`, and the LOD and clip inserts, stay `pub(crate)`,
  and Plan 0125's `test-support` feature keeps re-opening them for tests that build worlds by
  hand. A bounded world (`World::generate`) drops its `Residency`.

### The change feed: five rules

The owner's requirement (2026-12-03): fast loading without lag that recurs while they fly fast
and the engine is handed more than it can process. The feed is designed so that sustained
overproduction degrades into a longer queue of far chunks, never into a spike.

1. **Pending work is bounded regardless of speed, because it is coalesced per chunk.** The
   world keeps a **change index**: a world-wide `generation: u64` counter, and for every
   resident chunk (full or LOD) one entry `(generation, chunk, state)` with `state` one of
   `Full`, `Lod` or `Gone`, ordered by generation. Every write (an edit, an insert, a
   removal, a demotion, a promotion, the pending stamps written on insert under ADR-0066) takes
   the next generation and **moves** the chunk's one entry to it; it never adds a second. A
   reader needs each chunk's latest state, not its history, and the chunk itself is read at
   the reader's own time. So the entries a reader has not read number at most the resident
   chunks plus the kept `Gone` entries, whatever the flight speed. A chunk loaded and removed
   before a reader saw it leaves one `Gone` entry, which the reader drops on a lookup (it
   holds nothing there), or nothing once that entry is trimmed. Each resident chunk also
   carries the generation of its last residency change (`resident_gen`: insert, promotion,
   demotion), so a reader can tell "edited" from "replaced".
2. **Residency stays out of the edit ring.** The **edit ring** holds edits only: `(generation,
   chunk, bricks: [u64; 8])` per chunk an op changed, appended by the writer's entry points
   and collapse. Its rate is the op rate, not the streamer's. Inserts, removals and tier
   changes go only to the change index, coalesced, and cannot overflow anything. The ring is
   the brick-level fast path: for a chunk whose entry moved past the cursor while its
   `resident_gen` did not, and whose span is still in the ring, the reader gets the union of
   the edited bricks; otherwise (the ring overwrote that span, or the chunk was replaced) it
   gets "whole chunk", which costs one chunk upload, the same as a streamed insert. Ring
   overflow is therefore never a lag state, only a coarser upload.
3. **No catch-up spike.** `World::changes(&self, cursor: &mut ChangeCursor, max: usize) ->
   Changes` returns at most `max` entries past the cursor in generation order (each with its
   state, and the brick union or "whole chunk") and moves the cursor past them; `more` says
   entries remain. A reader's frame work is its pull (`max` entries, each a hash lookup and a
   pending-set insert) plus its own work budget (for the mirror, ADR-0089's 6 ms). The reader
   keys its pending set by chunk (coalescing again) and orders it by its own priority, nearest
   first; work for a chunk now out of its range is dropped, not done. A reader made late, or
   one that stalled, starts or resumes from its cursor and pulls the index's backlog over
   several frames at `max` a frame; generation order is already close to the streamer's load
   order (ADR-0003's nearest first, ADR-0104's footprint first), so the nearest chunks arrive
   in the first pulls. **No reader calls `store().coords()` or `lod_coords()`**; they stay for
   tests and the census. Any pass over a reader's own state that could exceed `max` (the
   pending set's re-key on a far jump, the chunks entering its window on a jump, the held-set
   check in rule 4) runs as a resumable slice of at most `max` a frame, nearest first.
4. **No unbounded memory and no per-reader write cost.** A write moves one index entry
   (`O(log resident)` under the index's mutex) and, for an edit, appends one ring entry;
   neither depends on how many readers exist, so Alternative D's rejection holds. `Gone`
   entries are kept up to a cap (proposed 4096, set by the plan's reading) and trimmed oldest
   first; the index records the newest trimmed generation. A cursor older than that gets
   `removals_lost`: it may still hold chunks the world removed. It then checks its held set
   against the world in slices of `max` a frame, farthest first (removals happen at the
   edge), and meanwhile draws at worst a far chunk the streamer has already evicted. No
   cursor holds anything back, so a forgotten cursor costs the world nothing (Q3 (b)'s
   rejection holds).
5. **Determinism untouched.** The generation counter, the index and the ring are a
   mechanism: no edit result, no `voxel_hash`, no replay hash and no DST hash reads them, so
   the cross-platform vectors do not move. The writer assigns generations in its write order,
   which ADR-0007's single order and the streamer's caller-thread `poll` already fix.
   Readers' pacing (`max`, budgets, cursors) is reader state, never world state.

- **The single-reader state goes** (owner, Q5 (a)). `ChunkStore::{mark_dirty, take_dirty,
  dirty_len}` and the chunk's brick dirty mask (`Chunk::{is_dirty, any_dirty, dirty_slots,
  clear_dirty}`) are removed. The brick mask was a second single-reader drain the review did not
  name: the mirror clears it under the chunk's write lock (`gpu_world/window.rs`), so a second
  mirror lost the slots as well as the chunks. `Chunk::is_edited` stays; the spill reads it.
  `StreamEvents::evicted` stops being how the mirror learns a removal (`GpuWorld::apply_events`
  keeps the workers' prepared images only); the index's `Gone` entries carry it to every
  reader. Clip chunks stay out of the index: the far field learns of them from `StreamEvents`,
  its one reader.

```mermaid
flowchart LR
  subgraph svet-world
    W[WorldWriter] -->|ops| WD[(World: chunks)]
    R[Residency] -->|inserts, evictions| WD
    W -->|edits| ER[edit ring: bricks]
    W -->|move entry| CI[change index: one entry a chunk]
    R -->|move entry| CI
  end
  subgraph svet-net
    S[Server] --> W
  end
  ST[Streamer] --> R
  subgraph svet-render
    M1[GpuWorld cursor + pending by d2] -.->|pull max a frame| CI
    M2[second view cursor] -.->|pull| CI
    M1 -.->|bricks| ER
    BK[bake thread] -.->|chunk reads| WD
  end
```

### Sustained fast flight, step by step

1. **Producer.** Each `poll` inserts the finished chunks at the ball's leading face (nearest
   and footprint first) and evicts at most `EVICT_PER_POLL` at its trailing face. Each moves one
   index entry. The streamer's own queue is the place overproduction shows first, as today.
2. **Pull.** Each sync the mirror pulls at most `max` entries: `Full` and `Lod` go into its
   pending set at their distance from the focus (an existing entry for the chunk is replaced,
   not duplicated); `Gone` drops the chunk's record if it holds one, and its pending entry; an
   entry outside the window is ignored, since the window's entry slice finds it if it comes
   into range.
3. **Upload.** The sync uploads nearest first under ADR-0089's 6 ms; what does not fit stays
   pending and is re-keyed as the focus moves.
4. **Overproduction.** When the streamer lands chunks faster than the mirror uploads them, the
   pending set grows toward the window's chunk count and stops there: it cannot hold a chunk
   twice or a chunk outside the window. The near chunks keep going first, so the deficit is
   in the far chunks; a chunk evicted before its upload becomes `Gone` and leaves the pending
   set unuploaded. The frame pays `max` lookups and the 6 ms, every frame, at any speed.
5. **A stalled reader** (a tool, a second view not drawn for a while) finds at most resident
   plus the `Gone` cap entries waiting, pulls them over frames, and runs the sliced held-set
   check if `removals_lost`.
6. **Edits in flight** go through the ring; a reader that keeps up gets brick unions, one that
   fell behind re-uploads the edited chunks whole, through the same pending set.
7. **A teleport** (a first load, or a far jump) is steps 1 to 4 with the old ball turning into
   `Gone` entries at `EVICT_PER_POLL` a poll and the new one arriving nearest first, while the
   mirror's window move drops its leaving chunks and finds the entering ones in slices.

## Context

ADR-0002 put each chunk behind its own `RwLock` so that the generator, the uploader, the audio
probes and the edits share the store without a world-wide lock. The price is that every
writer works on `&self`, so the type system cannot tell a reader from a writer. The review's R3
found the consequence: `World::apply(&self)` lets anyone holding `&World` carve it, and the
shared client of ADR-0007 hands out the server's `Arc<World>` (`Client::world`,
`Client::shared_world`), so a logic or tool holding the client can change the authoritative
world without a log entry or an announcement. The testbed does exactly that today: the
autopilot's carve (`apps/flythrough/src/run/pilot.rs`) applies to the `Arc<World>` the server
shares, outside the op log.

R4 is the other half. `ChunkStore::take_dirty` empties one set held by the world, and
`GpuWorld::sync` drains it every sync; the chunk's brick mask is cleared the same way. A second
mirror (a minimap, a split screen, an editor's preview), or a tool that drains the set, misses
edits, and nothing reports the miss. Plan 0125 Phase 9 hides the store's writers behind
`test-support` and documents one `GpuWorld` per `World`. That is an interim: `apply` still
writes through `&World`, and the one-mirror rule is prose.

Today's dirty set has one property worth keeping: it is a `HashSet`, so it coalesces per chunk
and cannot outgrow residency. The draft of this ADR traded that away for a ring that also
carried inserts and removals, where a first load or a teleport (Plan 0124 read a full-tier ball
of 2 897 chunks; the LOD tier adds more) overflows 4096 entries, and sustained fast flight
would lag the mirror again and again, each lag a whole rescan in one frame while loading is
already the bottleneck (the owner's "waiting for land"; Plan 0124's near wait). The amended
feed keeps the coalescing and gives every reader its own cursor into it.

The threads that read the world concurrently decide what is possible. The bake thread
(ADR-0083) and its listing pool hold an `Arc<World>` and read chunks under their read locks;
they learn what changed from the mirror's change list in the render thread's message, not from
the world. The streamer's workers hold chunk `Arc`s; the audio probes read through `&World`.
A design that needs an exclusive borrow of the world to write would put a world-wide lock in
front of all of them, which is what ADR-0002 rejected.

Determinism and the frame bound the choice. `svet-world` stays headless and deterministic: the
generation counter is a mechanism, read by no edit result and no hash, so `voxel_hash`, the
cross-platform vectors and the replay hashes do not move. The frame must not pay for the
change: today a write inserts into one `HashSet` under a mutex per changed chunk; the index
moves one `BTreeMap` entry under one mutex per changed chunk, the same order of work.

## Consequences

### Positive

- **The type says who writes.** `Arc<World>` is safe to hand to a client, a tool, a logic host
  or a thread. The shared client reads the server's world and can no longer write it; the
  server's log is the record of every edit, as ADR-0007 assumed.
- **Any number of mirrors and tools follow the world**, each at its own pace, with no lag state
  and no rescan: a reader that falls behind has at most resident-plus-cap entries to pull and
  pulls them at a bounded rate. Plan 0125's one-mirror rule goes.
- **Sustained overproduction is a longer far queue, not a spike.** The mirror's backlog is
  capped by its window, the frame by `max` and ADR-0089's budget, and work for chunks the
  streamer already dropped is never done.
- **The mirror reads chunks under read locks.** With the brick detail in the ring, `sync` no
  longer takes a chunk's write lock to clear a mask, so an edit stops waiting behind an
  upload's copy (ADR-0002's "readers can wait behind an edit" now runs one way only).
  Unmeasured: the plan reads it.
- **The DST gets an invariant it lacks**: a shadow copy of the world maintained only from the
  feed, read by two cursors at different cadences (one paused through a streaming storm), equals
  the world once each has caught up, and no step's pull exceeds `max`. Any write path that
  forgets to move its entry fails it, which the dirty set's `mark_dirty` contract never had a
  check for beyond `gpu_mirror_schedule.rs`'s oracle.

### Negative

- **A wide signature change.** Every test, example and app that edits a world takes a writer:
  about 260 call sites in about 90 files by a grep on `main` 77d4f7f4 (a grep, not a compiler
  count). `Server::new` and `Server::with_prefabs` take a `WorldWriter`, `Client::owned` builds
  one, `Streamer::poll` takes `&mut Residency`. Consumers on 0.x versions break once; Plan 0125's
  rule on breaks (a CHANGELOG entry and the guide) covers it.
- **Memory.** The index: about 90 bytes per resident chunk, full or LOD, and per kept `Gone`
  entry (a `BTreeMap<u64, ChunkCoord>` node share plus the per-chunk `generation`,
  `resident_gen` and state): about 255 KiB for Plan 0124's 2 897 full chunks, linear in the LOD
  tier, plus about 360 KiB for a full `Gone` cap of 4096. The edit ring at a proposed 4096
  entries of about 96 bytes is about 384 KiB. Each chunk loses its 64-byte brick mask; the
  store's dirty `HashSet` goes. A reader's pending set is bounded by its window (the mirror
  already keeps one). All guesses by arithmetic, not readings; the census reads them.
- **Time.** A write's index move (`O(log resident)`) plus, for an edit, a ring append, under
  uncontended mutexes, is guessed at under a microsecond per changed chunk, against the
  `HashSet` insert it replaces, so `nfr.md` section 4's edit budget (100 carves of 1 m in 2 ms)
  should not move. A pull copies at most `max` entries while holding the index's mutex, which
  a writer can wait behind; `max` is proposed at 2048 (tens of microseconds, a guess). Both are
  guesses the plan reads (the edit bench, and the mirror's sync scopes in a `--profiler-dump`
  before and after).
- **A reader that misses removals may draw a removed chunk for a while.** After `removals_lost`
  the held-set check runs in slices, so for a few frames a mirror can hold a far chunk the
  streamer evicted. It is at the edge of the LOD ball by construction (eviction is at
  `r_lod + h`), and a chunk it holds that the world re-inserted arrives as a new entry anyway.
- **A chunk edited often while far is uploaded whole once the ring passes it.** The ring is
  sized for a reader that keeps up; a slow reader trades bricks for chunks, bounded by the
  pending set.
- **The testbed's direct edits move** (owner, Q4 (a)). The autopilot's carve and the
  fly-through's runtime digs go through `Server::submit` and are logged, so a session's op log
  is the whole record.
- **Two handles to wire.** A consumer composes a writer for its server and a residency for its
  streamer. The runtime-layer plan is where that wiring lives once, so it lands on this ADR's
  types rather than today's.

## Consequences by system

- **`svet-net`.** `Server` owns the `WorldWriter`; `Server::world()` returns the `Arc<World>`.
  `Client::shared(Arc<World>, ...)` is unchanged in signature and becomes read-only in fact; a
  shared client's mirror takes its own cursor on the server's world. `Client::owned(World, ...)`
  makes its own writer, since it applies every announced op itself, and its world's index is
  its own. `WorldHost` holds `&mut WorldWriter` and `Host::apply` stays the logic's only write
  path. `Server::resimulate` takes a `World` and makes the writer.
- **The bake thread (ADR-0083).** Unchanged in shape: it holds `Arc<World>` read-only, and its
  knowledge of change stays the mirror's change list in the frame's message, on purpose, since
  it bakes what the mirror holds. The mirror's backlog bound is therefore the bake's too. It
  could take its own cursor later; nothing here asks it to.
- **The GPU mirror.** `GpuWorld` keeps a `ChangeCursor` and a pull limit. `sync` pulls
  `world.changes(&mut cursor, max)` in place of `take_dirty` and `apply_events`'s evictions,
  feeds its existing pending set (keyed by chunk, ordered by `d2`), uploads under ADR-0089's
  budget, and takes chunk read locks only. `reconcile_window`'s first-sync `coords()` and
  `lod_coords()` scan goes (a new mirror's cursor starts at generation 0, so its first pulls
  are the resident set, nearest-ish first); the window's entering chunks on a far jump and the
  pending re-key are sliced (rule 3). `SyncStats::pending_chunks` is the backlog the soak bar
  reads, beside a new count of unread index entries.
- **The streamer.** `poll(&mut Residency)`. Its inserts, evictions, demotions, promotions and
  the pending stamps it writes on insert (ADR-0066) move the chunks' index entries through the
  crate-internal store; none of them touch the edit ring. `note_edits` keeps reading through
  `&World`. `StreamEvents` keeps the prepared images and the clip changes.
- **Plan 0124's streaming.** They fit end to end without overlap: the streamer decides which
  chunks become resident and in what order (ADR-0003, ADR-0104's footprint first, Plan 0124's
  near wait); the index reports what landed, coalesced; the mirror decides upload order and
  pays its budget (ADR-0089). Footprint-first loading makes the index's generation order
  near-first, which is what makes a late reader's first pulls the useful ones. If the
  mirror's own key should take the footprint rank too, that is a mirror change for Plan 0124
  or after, not this ADR.
- **`svet-dst`.** Scenarios own a `WorldWriter`; the disk scenario's streamer owns the
  `Residency`. The invariant joins `invariants.rs`: a shadow copy kept from the feed by two
  cursors, one pulling every step and one paused for many steps while the focus moves fast
  enough to load and evict faster than either pulls (a streaming storm, past the `Gone` cap so
  `removals_lost` fires), then catching up at `max` a step. After every step: no pull returned
  more than `max`; the unread entries never exceed resident plus the cap; each shadow, once
  caught up, equals the world.
- **`svet-audio`, `svet-sim`, `svet-entity`.** Read through `&World`; no change. Entities
  already enter the world as stamp ops (ADR-0069).
- **The runtime-layer plan.** It owns the composition: build or load the world, `into_writer`,
  the writer to the server, the residency to the streamer, `Arc<World>` and a cursor to each
  reader, and each reader's `max`. It is drafted against these types.

## Alternatives considered

### Alternative A: `apply(&mut self)` on `World` itself, the streamer behind a separate handle

Writes need `&mut World`; readers share `&World`. It is the plainest Rust, but the world is
shared across threads as `Arc<World>` (the server and its shared client, the bake thread and its
listing pool, the frame), and `&mut` out of an `Arc` needs either a world-wide `RwLock<World>`,
which puts every reader behind every edit and undoes ADR-0002, or a single owner thread with
readers on snapshots, which is ADR-0002's rejected copy-on-write alternative. The writer handle
keeps `&mut self` on the writer and the locks inside, which is the part of this option that is
worth having.

### Alternative B: today's `&self` writers, documented, behind a sealed writer trait

Keep `apply(&self)`, move the writers into a trait only `svet-world` can implement, and say in
the guide who may call it. A sealed trait stops new implementations, not callers: anyone who
imports it with `&World` in hand still writes. It is the interim's guarantee (prose) with more
ceremony, and R3's shared-client hole stays open.

### Alternative C: a capability token passed to `&self` writers (`apply(&self, &WriteToken, op)`)

The world stays shared and writes ask for a token. It works if tokens are unique, but then
nothing ties a token to its world: a token from world A writes world B unless the token carries
the world's identity and every write checks it at runtime. The writer that owns the `Arc<World>`
is the same capability with the tie made by construction.

### Alternative D (change feed): per-reader dirty sets

Each reader registers and gets its own set of chunks and brick masks; every write inserts into
every registered set. No lag case and memory bounded by residency, but the write cost grows
with the readers, registration needs lifetime handling (a dropped reader's set must be
unregistered, `Weak` or an explicit unsubscribe), and a reader registered after a load has no
history and must resync anyway. The index coalesces the same way once, for every reader.

### Alternative E (change feed): per-chunk generations only, no index

Each chunk carries a generation and each reader scans the resident set comparing against what
it saw. Cheap to write and simple, but every read is O(resident chunks) where the index's is
O(changed chunks), removals are invisible without the reader keeping its own copy of the set to
diff, and the brick-level detail is lost. Its per-chunk generation survives inside the index.

### Alternative F (change feed): the writers' return values, fanned out by the loop

`EditResult::touched` and `StreamEvents` already report changes as values. The loop's owner
could forward them to every reader. It keeps the guide's "notifications are return values",
but the writes happen in several places (the logic's ops inside the server tick, the streamer's
pending stamps, collapse), each consumer would rewrite the fan-out, and a reader made late still
needs a resync. The index is the same values, kept once, in the world.

### Alternative G (change feed): one bounded ring of every change, `Lagged`, and a full resync (the draft)

The draft's design: inserts, removals, tier changes and edits in one ring of 4096, and a
reader that falls off its end told `Lagged` and rescanning the resident set. Rejected by the
owner's requirement: residency churn scales with flight speed, a first load or a far jump
alone overflows the ring, and every overflow is an O(resident) rescan in one frame, recurring
exactly while loading is the bottleneck. The ring also keeps a chunk's history where a reader
needs its latest state.

### Alternative H (change feed): an edits-only ring, residency found by polling the window

Edits in a ring; each reader learns residency by walking its own window each frame and
comparing per-chunk generations with what it holds. No overflow, but discovery costs
O(window) a frame at rest, or, sliced to a budget, a near chunk waits up to window/slice frames
to be noticed, which is the near wait Plan 0124 is cutting. The index finds the same chunks in
O(changed) and in load order. Its edits-only ring is kept.

### Alternative I (change feed): an unbounded log compacted by the slowest cursor (Q3 (b))

Never lags, but one forgotten cursor grows the world's memory without bound, and a slow cursor
under fast flight replays the full history of chunks it will never use. Rejected as in the
draft; the index's coalescing gives the "never lags" half without the history.

### Alternative J (reader side alone): a distance-bucketed or interval-tree pending set over a lossy feed

Keep any feed and put the priority and coalescing only on the reader (buckets by distance, an
interval tree of dirty regions). The reader half is right and the mirror already has it
(`window.pending` by `d2`), but on its own it inherits the feed's overflow: a reader cannot
coalesce entries it was never given. Adopted as the reader half of rule 3, not as the feed.

## Owner questions

Answered 2026-12-03 (owner): Q1 (a), Q2 (a), Q4 (a), Q5 (a), written into the Decision and
Consequences above. Q3 was reopened with a requirement and is answered by the change feed's
five rules. **The owner accepts the reworked change feed's direction (2026-12-03, the backlog
review's answers):** its plan is drafted after Plan 0125 merges, and this ADR stays proposed
until that plan lands.

1. **The writer's receiver.** **Answered (a):** `&mut self`, so one writer at a time is in
   the type and matches the op log's single order. Not taken: (b) `&self` on the non-`Clone`
   writer, for parallel editing threads (no caller does today).
2. **The streamer's handle.** **Answered (a):** a separate `Residency`, so the server owns
   edits and the streamer owns residency without either lending the other its handle. Not
   taken: (b) one writer borrowed by `poll` through `Server::writer_mut`, which re-opens
   out-of-log writes to anyone who holds the server.
3. **The ring and lag.** **Reopened (owner):** "if we want a fast loading without lag that
   would [happen] over and over again (I move fast, engine is adding more than can process and
   amount is piled up)". The draft's (a), a bounded ring with `Lagged` and a resync, fails it
   (Alternative G); (b), an unbounded log, stays rejected (Alternative I). Answered by the
   coalescing change index and the edits-only ring (the five rules).
4. **The testbed's direct edits.** **Answered (a):** the autopilot's carve and the
   fly-through's runtime digs go through `Server::submit` and are logged. Not taken: (b) a
   testbed writer beside the server's, behind `test-support`.
5. **The brick dirty mask.** **Answered (a):** retired in the same plan, its bits carried by the
   edit ring, so the mirror reads under read locks and a second mirror loses no slots. Not
   taken: (b) kept, with R4 half fixed.

## Implementation sketch (for the plan that follows Plan 0125)

Not a plan: the shape a plan would take, in the order a walking skeleton allows.

1. **The index, the ring and the cursor, beside the dirty set.** `svet_world::layout` gains
   the change index, the edit ring, the per-chunk `generation` and `resident_gen`, and
   `World::changes(cursor, max)`; every place that marks the dirty set or inserts, removes or
   demotes also moves the entry, and every edit appends to the ring. Walking skeleton: CPU
   tests in which two cursors read the same carve, one after a second carve, and both name
   the carved chunks and bricks; a chunk inserted and removed between two pulls costs one
   `Gone` entry and no `Full`; a cursor behind the ring gets "whole chunk", not an error; a
   pull never returns more than `max`; the unread count never exceeds resident plus the cap.
2. **The mirror on its cursor.** `GpuWorld::sync` pulls; the brick detail comes from the ring;
   the chunk write lock in `window.rs` becomes a read lock; `apply_events` stops dropping
   evictions; the first-sync scan, the jump's entering chunks and the re-key are sliced.
   `take_dirty`, `mark_dirty` and the chunk's brick mask go. A GPU test (named
   `gpu_mirror_two_views.rs` or folded into `gpu_mirror_schedule.rs`) syncs two `GpuWorld`s on
   one world across an edit and a streamed load, one of them every other sync, and asserts both
   mirrors' records equal the world's bricks once caught up. Profiler readings of the mirror's
   `select chunks` scope and the new pull scope before and after.
3. **The writer.** `World::into_writer`, `WorldWriter`, `Residency`; the edit entry points move;
   `Op::apply` and `replay` take the writer. A `compile_fail` doctest shows `world.apply(..)` on
   an `Arc<World>` does not compile.
4. **`svet-net` and the streamer.** `Server` owns the writer, `Client::owned` makes one,
   `WorldHost` holds it; `Streamer::poll(&mut Residency)`. The `solo_server` example's op log and
   the replay hashes unchanged.
5. **`svet-dst`.** The two-cursor shadow invariant under a streaming storm (above); the DST
   seeds' hashes unchanged.
6. **The testbed and the guide.** The autopilot's carve through the server (Q4 (a)); the
   guide's "Who writes the world" rewritten from Plan 0125's prose to these types; CHANGELOG.
7. **The sustained-flight soak bar** (a reading phase, run at the plan's tip under the quiet
   gate, base and tip on the same machine and day). On the RTX 3080 Laptop and the RADV
   RENOIR iGPU, `flythrough --headless --source outdoor` (the hills; a cave arm too if the plan
   finds the outdoor one does not saturate the streamer) flying a straight heading for **300 s**
   at **`--glide 120`** (12 m/s, the keys' boosted speed, about 1.9 chunks a second) and again
   at **`--glide 300`** (30 m/s, faster than the streamer lands chunks on either machine, so
   the overproduction case), with `--profiler-dump`. Bars, each read per second over the run:
   - the frame's wall p99 within `docs/nfr.md` section 2's line (16.6 ms RTX, 33.3 ms
     RENOIR); where the base already misses it, the tip's p99 no worse than the base's and the
     feed's own scopes (the pull, the sliced passes) under 0.5 ms at the p99;
   - the mirror's backlog (`pending_chunks`) and the cursor's unread entries plateau: the
     last 60 s's maximum within 10 % of the second minute's, and never above the window's
     chunk count and resident plus the cap respectively;
   - zero frames with a whole-world scan: a `test-support` counter of `coords()` and
     `lod_coords()` calls from reader paths reads 0, and no frame's pull exceeds `max`;
   - the teleport case with the same bars: a first load at an `--eye` start, then a scripted
     focus jump of at least twice the LOD radius at 120 s (the plan adds the jump to a camera
     path if no flag does it); in view landed after each within section 2's lines (10 s RTX,
     30 s RENOIR) and no later than the base.
   Beside it: the edit bench before and after (section 4), and the mirror sync's scopes
   (`select chunks`, `allocate slots`, the new pull) before and after on the tester's cave
   bench.

Budgets the plan states: `nfr.md` section 4 (edit cost, the edit bench before and after), the
frame (the mirror sync scopes and the soak bar), memory (the index, the ring and the per-chunk
fields, by arithmetic and by the census). Every figure above is a guess until the plan reads
it, and `max`, the `Gone` cap and the ring's size are set by those readings. Determinism:
`svet-world`'s cross-platform vectors, the replay hashes and the DST seeds bit-identical.

## Amended 2026-12-03 (owner)

The owner answered Q1 (a), Q2 (a), Q4 (a) and Q5 (a), and reopened Q3: loading must not lag
again and again under fast flight when the engine is handed more than it can process. The
draft's change feed (one bounded ring of every change, `Lagged`, a full resync) failed that, and
is now Alternative G. The Decision's feed is rewritten as five rules: a change index coalesced
per chunk, an edits-only ring for brick detail, a bounded pull a frame with the reader's own
nearest-first pending set and sliced passes, a `Gone` cap with a sliced held-set check, and
determinism untouched. Alternatives H, I and J are added, the Consequences, the systems list
(with Plan 0124's streaming) and the DST invariant are rewritten for a lagging reader under a
streaming storm, and the sketch gains the sustained-flight soak bar. The ADR stays proposed
until its plan lands.

## Outcome (2026-12-05, Plan 0132's close)

Accepted. The decision held: one `WorldWriter` and one `Residency` per world by move, the edit
entry points `pub(crate)` on `World`, a change index coalesced per chunk with an edits-only
ring, a cursor per reader, and the mirror on its own cursor with no world walk (`World::scans()`
flat on every run). Plan 0132's soak and window: `unread` 0 after each pull, no pull over
`pull_max` 2048, `pending` at most 450 in the owner's fast flight. Where the tree differs from
the text above:

- **`GpuWorld::apply_events` still drops the chunks its events evicted.** It frees a fast
  flight's slots a sync sooner; the `Gone` entries still reach every reader (a mirror passed no
  events drops them at its next pull), so the feed stays complete and the second drop is a
  no-op.
- **The index costs 133 B an entry, 7.34 MiB at the outdoor default** (57 777 resident chunks,
  read by the census at Plan 0132 Phase 2), not the 255 KiB above, which counted the full ball
  only. About 8.3 MiB with both caps full: 0.2 % of section 3's 4 GB of RAM. The caps stay 4 096
  each and `pull_max` 2048; no reading moved them.
- **One write path past the writer remains.** `ChunkStore::get` hands an `&World` holder an
  `Arc<RwLock<Chunk>>`, and the public `Chunk::set_brick` under its write lock changes voxels
  that no cursor reports. "`&World` and `Arc<World>` read and never write" holds for the edit
  entry points and the store's writers, not for a chunk taken by `get`. Closing it is
  `docs/backlog.md`, "A read-only chunk handle"; `set_brick` stays public for `WorldSource`
  fills.
- **The owner's requirement is not met by this decision alone.** The feed does not pile up, and
  the loading lag at 30 m/s is the streamer's generation throughput (Plan 0135, ADR-0111).
