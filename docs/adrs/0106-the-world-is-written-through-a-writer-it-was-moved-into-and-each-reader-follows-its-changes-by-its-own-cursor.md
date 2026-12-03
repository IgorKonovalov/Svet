# ADR-0106: The world is written through a writer it was moved into, and each reader follows its changes by its own cursor

> **Status:** proposed
> **Date:** 2026-12-03
> **Related plan(s):** none yet. The plan follows [Plan 0125](../plans/0125-the-api-surface-a-consumer-root-per-crate-the-scale-from-the-mirror.md)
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
`Residency`, minted with the writer. Every write appends to a bounded change log in the world,
and each reader keeps its own `ChangeCursor` into it; a reader that falls off the log's end is
told so and resynchronises from the resident set.**

- **One writer per world, by move.** `World::into_writer(self) -> (WorldWriter, Residency)`
  consumes the world and puts it in an `Arc`. Neither handle is `Clone`. `WorldWriter::world()`
  hands out `&Arc<World>` for readers. No path from `&World` or `Arc<World>` makes a writer, so
  uniqueness costs no runtime flag.
- **The writer holds every edit entry point**, on `&mut self`: `apply`, `stamp`,
  `drop_region`, `remove_region`, `pile_rubble` and their `_decoded` and `_through` forms,
  `replay`. `Op::apply` takes `&mut WorldWriter`. On `World` they become `pub(crate)`. `&mut self`
  puts "one writer at a time" in the type, which is already the op log's order (ADR-0007): a
  server applies at its tick, in `seq` order. Interior mutability under ADR-0002's per-chunk
  locks stays: readers on other threads keep reading while the writer writes, and nothing
  takes a world-wide lock.
- **`Residency` belongs to the streamer.** `Streamer::poll` and `wait_idle` take
  `&mut Residency` in place of `&World`. `Residency` has no public writer of its own: the store's
  `insert`, `remove` and `write_lock`, and the LOD and clip inserts, stay `pub(crate)`, and Plan
  0125's `test-support` feature keeps re-opening them for tests that build worlds by hand. A
  bounded world (`World::generate`) drops its `Residency`.
- **The change log.** The world keeps a ring of entries `(generation: u64, chunk: ChunkCoord,
  kind)`, where `kind` is `Edited { bricks: [u64; 8] }` (the slots the write changed), `Inserted`,
  `Removed`, `LodInserted` or `LodRemoved`. A write appends after it has released the chunk's
  lock, as the dirty set is marked today, so a reader that sees an entry and then reads the
  chunk sees the change. Each resident chunk also keeps the generation of its last change (one
  `u64`). Clip chunks stay out: the far field learns of them from `StreamEvents`, its one reader.
- **The reader's side.** `World::changes(&self, cursor: &mut ChangeCursor) -> Changes` returns
  the entries past the cursor and moves it, or `Changes::Lagged` when the ring has overwritten
  entries the cursor had not read. A lagged reader re-reads the resident set
  (`store().coords()`, `lod_coords()`) and the per-chunk generations to find what moved, and
  takes a fresh cursor. `ChangeCursor::new(&world)` starts at the log's head; a reader created
  after the world loaded starts lagged, which is its first full read.
- **The single-reader state goes.** `ChunkStore::{mark_dirty, take_dirty, dirty_len}` and the
  chunk's brick dirty mask (`Chunk::{is_dirty, any_dirty, dirty_slots, clear_dirty}`) are
  removed. The brick mask was a second single-reader drain the review did not name: the mirror
  clears it under the chunk's write lock (`gpu_world/window.rs`), so a second mirror lost the
  slots as well as the chunks. `Chunk::is_edited` stays; the spill reads it.

```mermaid
flowchart LR
  subgraph svet-world
    W[WorldWriter] -->|ops| WD[(World: chunks + change log)]
    R[Residency] -->|inserts, evictions| WD
  end
  subgraph svet-net
    S[Server] --> W
    C[Client shared] -.->|Arc read| WD
  end
  ST[Streamer] --> R
  subgraph svet-render
    M1[GpuWorld A cursor] -.->|changes| WD
    M2[GpuWorld B cursor] -.->|changes| WD
    BK[bake thread] -.->|chunk reads| WD
  end
```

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

The threads that read the world concurrently decide what is possible. The bake thread
(ADR-0083) and its listing pool hold an `Arc<World>` and read chunks under their read locks;
they learn what changed from the mirror's change list in the render thread's message, not from
the world. The streamer's workers hold chunk `Arc`s; the audio probes read through `&World`.
A design that needs an exclusive borrow of the world to write would put a world-wide lock in
front of all of them, which is what ADR-0002 rejected.

Determinism and the frame bound the choice. `svet-world` stays headless and deterministic: the
generation counter is a mechanism, read by no edit result and no hash, so `voxel_hash`, the
cross-platform vectors and the replay hashes do not move. The frame must not pay for the
change: today a write inserts into one `HashSet` under a mutex per changed chunk; the change log
appends one entry per changed chunk under one mutex, the same order of work.

## Consequences

### Positive

- **The type says who writes.** `Arc<World>` is safe to hand to a client, a tool, a logic host
  or a thread. The shared client reads the server's world and can no longer write it; the
  server's log is the record of every edit, as ADR-0007 assumed.
- **Any number of mirrors and tools follow the world**, each at its own pace, and a reader that
  falls behind is told instead of silently missing changes. Plan 0125's one-mirror rule goes.
- **The mirror reads chunks under read locks.** With the brick mask in the log entry, `sync` no
  longer takes a chunk's write lock to clear it, so an edit stops waiting behind an upload's copy
  (ADR-0002's "readers can wait behind an edit" now runs one way only). Unmeasured: the plan
  reads it.
- **The DST gets an invariant it lacks**: a shadow copy of the world maintained only from the
  change log, read by two cursors at different cadences (one made to lag), equals the world
  after every step. Any write path that forgets to append fails it, which the dirty set's
  `mark_dirty` contract never had a check for beyond `gpu_mirror_schedule.rs`'s oracle.

### Negative

- **A wide signature change.** Every test, example and app that edits a world takes a writer:
  about 260 call sites in about 90 files by a grep on `main` 77d4f7f4 (a grep, not a compiler
  count). `Server::new` and `Server::with_prefabs` take a `WorldWriter`, `Client::owned` builds
  one, `Streamer::poll` takes `&mut Residency`. Consumers on 0.x versions break once; Plan 0125's
  rule on breaks (a CHANGELOG entry and the guide) covers it.
- **Memory.** The ring at a proposed 4096 entries of about 96 bytes (8 generation, 12 coordinate,
  1 kind, 64 brick mask, padding) is about 384 KiB per world. Each chunk gains an 8-byte
  generation and loses its 64-byte brick mask; the store's dirty `HashSet` goes. A guess, by
  arithmetic, not a reading.
- **Time.** An append per changed chunk under an uncontended mutex is guessed at well under a
  microsecond, against the `HashSet` insert it replaces, so `nfr.md` section 4's edit budget
  (100 carves of 1 m in 2 ms) should not move; a reader's `changes` copies its entries, O(changes)
  and not O(resident chunks). Both are guesses the plan reads (the edit bench, and the
  `mirror sync: select chunks` scope in a `--profiler-dump` before and after).
- **Lag is a full pass.** A reader that misses more than the ring holds between reads (a
  stalled tool, a mirror made after a load of thousands of chunks) pays a scan of the resident
  set. The per-chunk generation keeps it to the chunks that changed, but the scan itself is
  O(resident). The startup load is the likely case; the mirror already does a full reconcile
  there.
- **The testbed's direct edits move.** The autopilot's carve and the fly-through's test digs on
  the shared world go through the server (logged) or through a writer in tests. That changes
  what the testbed's op log holds (owner question 4).
- **Two handles to wire.** A consumer composes a writer for its server and a residency for its
  streamer. The runtime-layer plan is where that wiring lives once, so it lands on this ADR's
  types rather than today's.

## Consequences by system

- **`svet-net`.** `Server` owns the `WorldWriter`; `Server::world()` returns the `Arc<World>`.
  `Client::shared(Arc<World>, ...)` is unchanged in signature and becomes read-only in fact.
  `Client::owned(World, ...)` makes its own writer, since it applies every announced op itself.
  `WorldHost` holds `&mut WorldWriter` and `Host::apply` stays the logic's only write path.
  `Server::resimulate` takes a `World` and makes the writer.
- **The bake thread (ADR-0083).** Unchanged in shape: it holds `Arc<World>` read-only, and its
  knowledge of change stays the mirror's change list in the frame's message, on purpose, since
  it bakes what the mirror holds. It could take its own cursor later; nothing here asks it to.
- **The GPU mirror.** `GpuWorld` keeps a `ChangeCursor`. `sync` reads `world.changes(&mut
  cursor)` in place of `take_dirty`, unions the entries' brick masks per chunk for its upload
  list, and on `Lagged` runs its reconcile over the resident set. It takes chunk read locks
  only.
- **The streamer.** `poll(&mut Residency)`. Its inserts, evictions, demotions and the pending
  stamps it writes on insert (ADR-0066) append to the log through the crate-internal store.
  `note_edits` keeps reading through `&World`.
- **`svet-dst`.** Scenarios own a `WorldWriter`; the disk scenario's streamer owns the
  `Residency`. The shadow-copy invariant above joins `invariants.rs`, with a step that lets one
  cursor lag past the ring.
- **`svet-audio`, `svet-sim`, `svet-entity`.** Read through `&World`; no change. Entities
  already enter the world as stamp ops (ADR-0069).
- **The runtime-layer plan.** It owns the composition: build or load the world, `into_writer`,
  the writer to the server, the residency to the streamer, `Arc<World>` and a cursor to each
  reader. It is drafted against these types.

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
history and must resync anyway. The log pays once per write and moves the work to the reader.

### Alternative E (change feed): per-chunk generations only, no log

Each chunk carries a generation and each reader scans the resident set comparing against what
it saw. Cheap to write and simple, but every read is O(resident chunks) where the log's is
O(changes), removals are invisible without the reader keeping its own copy of the set to diff,
and the brick-level detail is lost (the mirror would re-upload a whole chunk for a one-brick
edit). It survives as the lag path.

### Alternative F (change feed): the writers' return values, fanned out by the loop

`EditResult::touched` and `StreamEvents` already report changes as values. The loop's owner
could forward them to every reader. It keeps the guide's "notifications are return values",
but the writes happen in several places (the logic's ops inside the server tick, the streamer's
pending stamps, collapse), each consumer would rewrite the fan-out, and a reader made late still
needs a resync. The log is the same values, kept once, in the world.

## Owner questions

1. **The writer's receiver.** (a) **Recommended:** `&mut self`, so one writer at a time is in
   the type and matches the op log's single order. (b) `&self` on the non-`Clone` writer, so a
   writer behind an `Arc` can be shared by threads that edit in parallel (no caller does today).
2. **The streamer's handle.** (a) **Recommended:** a separate `Residency`, so the server owns
   edits and the streamer owns residency without either lending the other its handle. (b) One
   writer, and `poll` borrows it from whoever owns it (the server, by `Server::writer_mut`),
   which re-opens out-of-log writes to anyone who holds the server.
3. **The ring and lag.** (a) **Recommended:** a bounded ring (4096 entries proposed, set by the
   plan's reading of the most changes between two syncs while streaming) with `Lagged` and a
   resync. (b) An unbounded log compacted by the slowest cursor, which never lags but lets one
   forgotten cursor grow the world's memory without bound.
4. **The testbed's direct edits.** (a) **Recommended:** the autopilot's carve and the
   fly-through's runtime digs go through `Server::submit` and are logged, so a session's log is
   the whole record. (b) The testbed keeps a writer of its own beside the server's, for its tests
   only, behind `test-support`.
5. **The brick dirty mask.** (a) **Recommended:** retired in the same plan, its bits carried in
   the log entry, so the mirror reads under read locks and a second mirror loses no slots.
   (b) Kept, and the chunk-level feed only: smaller change, but R4 stays half fixed (a second
   mirror sees the chunk and misses the slots the first one cleared).

## Implementation sketch (for the plan that follows Plan 0125)

Not a plan: the shape a plan would take, in the order a walking skeleton allows.

1. **The log and the cursor, beside the dirty set.** `svet_world::layout` gains the ring, the
   per-chunk generation and `World::changes`; every place that marks the dirty set also
   appends. Walking skeleton: a CPU test in which two cursors read the same carve, one of them
   after a second carve, and both name the carved chunks and slots; and one in which a cursor
   that misses more than the ring holds reads `Lagged`.
2. **The mirror on its cursor.** `GpuWorld::sync` reads its cursor; the brick mask comes from
   the entries; the chunk write lock in `window.rs` becomes a read lock. `take_dirty`,
   `mark_dirty` and the chunk's brick mask go. A GPU test (named `gpu_mirror_two_views.rs` or
   folded into `gpu_mirror_schedule.rs`) syncs two `GpuWorld`s on one world across an edit and
   asserts both mirrors' records equal the world's bricks. Profiler readings of the mirror's
   select scope before and after.
3. **The writer.** `World::into_writer`, `WorldWriter`, `Residency`; the edit entry points move;
   `Op::apply` and `replay` take the writer. A `compile_fail` doctest shows `world.apply(..)` on
   an `Arc<World>` does not compile.
4. **`svet-net` and the streamer.** `Server` owns the writer, `Client::owned` makes one,
   `WorldHost` holds it; `Streamer::poll(&mut Residency)`. The `solo_server` example's op log and
   the replay hashes unchanged.
5. **`svet-dst`.** The shadow-copy invariant with a lagging cursor; the DST seeds' hashes
   unchanged.
6. **The testbed and the guide.** The autopilot's carve through the server (per question 4);
   the guide's "Who writes the world" rewritten from Plan 0125's prose to these types;
   CHANGELOG.

Budgets the plan states: `nfr.md` section 4 (edit cost, the edit bench before and after), the
frame (the `mirror sync: select chunks` scope), memory (the ring and per-chunk fields, by
arithmetic and by the census). Determinism: `svet-world`'s cross-platform vectors, the replay
hashes and the DST seeds bit-identical.
