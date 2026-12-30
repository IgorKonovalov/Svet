# ADR-0152: ChunkStore hands out read-only chunk handles, batches monotonic change-feed pulls and drops clean clip cells after upload

> **Status:** accepted
> **Date:** 2026-12-30
> **Related plan(s):** [Plan 0216](../plans/done/0216-read-only-chunk-handle-and-streaming-clip-retention.md)

## Context

`ADR-0106` moved every world mutation onto `WorldWriter` so every reader (`GpuWorld`, `BakeQueue`, `Acoustics`, spatial caches) follows voxel and residency edits through its own `ChangeCursor`. One backdoor remained: `ChunkStore::get` returns `Option<Arc<RwLock<Chunk>>>` on `&World`, letting any holder call `.write()` and `Chunk::set_brick` outside `WorldWriter` without bumping `ChangeFeed` (`gpu_mirror_schedule`'s planted out-of-band test proves the mirror goes stale silently until checked).

At the same time, Plan 0204's `96 m/s` `r_full = 32` turbo-flight and `notre-dame` memory audit (`docs/nfr.md` §§2, 3, 5) isolated two remaining CPU streaming bottlenecks behind the same `ChunkStore` and `World::clips` boundary. First, during continuous `96 m/s` `--glide` (`~1,600` arriving chunks/frame), `StoreWriteGuard::insert` and `remove` acquire `Mutex<Feed>` individually per chunk *while holding* `chunks.write()`, inserting and pruning `BTreeMap<u64, ChunkCoord>` + `BTreeSet<u64>` nodes `3,200` times per frame (`stream: take arrivals` `15.7 ms`) while `GpuWorld::sync` contends on the same `Mutex<Feed>` and allocates a fresh `HashMap` in `Feed::pull` (`mirror sync: pull` `12.1 ms`). Second, `World::clips` retains all `126,389` `Arc<ClipChunk>` entries across the 5-level clipmap (`ADR-0142`), keeping `ClipChunk::Cells(Box<Chunk>)` payloads resident in CPU RAM forever even after stream workers have built `ClipMesh` quads and `GpuWorld` has uploaded them (`notre-dame --settled-start` `VmHWM` `10.74 GB`), although CPU `ClipChunk` cells are only needed again if a near-tier edit overlay patches `at` or `FarState::scroll` evicts and later reloads the clip.

## Decision

> `ChunkStore::get` returns a read-only `ChunkHandle` wrapper whose public API exposes only `read(&self) -> RwLockReadGuard<'_, Chunk>` and `ptr_eq` (keeping `pub(crate)` write access for `WorldWriter` and `#[cfg(feature = "test-support")] write_untracked` for fault-injection tests); `ChangeFeed` replaces per-chunk `BTreeMap`/`BTreeSet` mutations inside `chunks.write()` with batched post-write commits into a monotonic contiguous generation ring (`VecDeque<(u64, ChunkCoord)>` + reusable caller scratch in `pull_into`); and `World::clips` drops clean `ClipChunk::Cells(Box<Chunk>)` payloads to compact uploaded/uniform stubs once `GpuWorld` confirms upload (or when a worker finishes `ClipMesh` on an unedited coordinate), regenerating or retaining `Cells` only for coordinates overlapped by persisted `EditOverlay` entries.

## Consequences

### Positive
- `&World` callers can no longer mutate a `Chunk` behind `WorldWriter`'s back at compile time (enforced by a `compile_fail` doctest), closing the last `ADR-0106` invariant hole while letting `bake/held.rs` and spatial queries cache `ChunkHandle` across frames without lifetime infections.
- Releasing `chunks.write()` before acquiring `Mutex<Feed>` once per residency batch and replacing `BTreeMap`/`BTreeSet` node churn with a contiguous monotonic generation ring eliminates nested lock contention and per-chunk heap allocations on `1,600`-arrival frames.
- Releasing clean `ClipChunk::Cells(Box<Chunk>)` after upload cuts steady-state CPU `ClipChunk` RAM on 5-level `r_full = 32` worlds (`notre-dame`, `nepal`, `mountains`) by `> 80%` (`hundreds of MiB` to `> 1 GiB`) without touching `MeshPool` VRAM (`<= 0.72 GB`) or far-field visual output.

### Negative
- If a runtime edit (`WorldWriter` carve/stamp) touches a far `ClipCoord` whose clean `ClipChunk::Cells` was already dropped, `Streamer::patch_clips` must re-evaluate `WorldSource::generate_clip(at)` once on a worker (or synchronously for the touched `1..8` coarse clip cells) before folding the edit overlay in, adding sub-millisecond work on the first edit in a previously unedited chunk.
- `GpuWorld::sync` (or `Streamer`) must notify `World::release_uploaded_clips` once a `ClipCoord`'s mesh/column consumers have consumed its initial `ClipChunk`, adding an explicit lifecycle handshake between `GpuWorld` and `World` (kept optional so headless non-GPU `World` users keep or drop clips by policy).
- Monotonic ring compaction in `ChangeFeed` still deduplicates repeated edits to the same `ChunkCoord` when `entries.len()` exceeds `2 * max_tracked_chunks`, costing one linear pass during heavy single-chunk edit bursts instead of eager B-tree removal on every brick write.

## Alternatives considered

### Alternative A: Leave `Arc<RwLock<Chunk>>` on `ChunkStore::get` and rely on review discipline
Keeping the existing return type avoids touching `svet-render` and examples. Rejected because `Chunk::set_brick` and `Chunk::clear` must remain `pub` for `WorldSource::generate` implementations, which makes accidental `.write()` on a `ChunkStore::get` result a silent data-corruption hazard (`ADR-0106`) that the Rust type system can forbid at zero runtime cost.

### Alternative B: Shard `ChunkStore` into 32 independent `RwLock<HashMap>` buckets
Splitting `ChunkStore::chunks` across coordinate-hashed shards reduces lock collisions during worker arrivals. Rejected as the primary fix because multi-chunk `WorldWriter` edits (sphere carves, stamps, structural collapse) require a single consistent read/write view and deterministic lock ordering across chunk boundaries, whereas profiling showed `stream: take arrivals` and `mirror sync: pull` were serialized primarily by `3,200` nested `Mutex<Feed>` acquisitions + `BTreeMap` allocations inside `chunks.write()`.

### Alternative C: Retain all `126,389` `ClipChunk::Cells(Box<Chunk>)` payloads in CPU RAM permanently
Keeping every generated coarse `Chunk` in `World::clips` makes `patch_clips` and `world.clip(at)` trivial `HashMap` lookups. Rejected because 5-level clipmaps (`ADR-0142`) hold `126,389` slots where non-uniform `ClipChunk::Cells(Box<Chunk>)` payloads stay dead weight on the CPU for the rest of the session once `ClipMesh` and `LevelColumnCache` have uploaded their quads and heights.

## Outcome

- **2026-12-30 ([Plan 0216](../plans/done/0216-read-only-chunk-handle-and-streaming-clip-retention.md), `9390e43fc`):** Implemented with three concrete refinements from Phase 4 profiling: (1) `ChangeFeed`'s ring stores `VecDeque<(u64, ChunkCoord, ChunkState)>` (`24 B`/entry, `5.98 MiB` at `57,777` entries vs `7.34 MiB` `BTreeMap` baseline) so `pull_into` reads inline state without secondary `HashMap` lookups; (2) `World::release_clean_clips` compacts clean `Cells` to zero-heap `ClipChunk::Uploaded { non_empty }` singletons only after both `FarState` mesh/record upload and `LevelColumnCache` flush complete (with `World::materialize_clip` restoring evicted draws on demand), cutting `notre-dame` `World::clips` heap `211.63 -> 12.33 MiB` (`-94.18%`, `0` clean `Cells`); and (3) `FeedCaps::DEFAULT.gone = 8,192`, `EVICT_MAX_PER_POLL = 8,192`, `DEFAULT_PULL_MAX = 16,384` and worker-drained `Queue::trash` eliminated continuous `FullRescan` overflow and main-thread `Chunk::drop` bursts at `r_full = 32` `96 m/s`, cutting `notre-dame --glide 1920` combined `take arrivals + pull` p50 `-54.65%` (`27.355 -> 12.407 ms`, `pull` `-93.3%` to `0.785 ms`) and flight `VmHWM` `-0.98 GB` (`7.70 -> 6.73 GB`).
