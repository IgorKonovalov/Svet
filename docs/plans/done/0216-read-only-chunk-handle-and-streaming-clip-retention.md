# 0216: Read-only chunk handle and streaming clip retention

> **Status:** done 2026-12-30 (`ChunkHandle` read-only `ChunkStore::get` with `compile_fail` write guard, post-lock batched monotonic `ChangeFeed` ring + worker-freed evictions cutting `r_full = 32` `96 m/s` `take arrivals + pull` p50 `-54.7%` to `12.41 ms`, and post-upload `ClipChunk::Uploaded` compaction cutting `notre-dame` `World::clips` heap `-94.2%` to `12.33 MiB` and flight `VmHWM` `-0.98 GB`)
> **Created:** 2026-12-30
> **Milestone:** M2 / M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0002, ADR-0028, ADR-0106, ADR-0142, ADR-0143, ADR-0152

## TL;DR

We close the last write backdoor past `WorldWriter` by returning a read-only `ChunkHandle` from `ChunkStore::get` (`compile_fail`-enforced per [ADR-0152](../../adrs/0152-read-only-chunk-handles-batched-change-feed-and-ephemeral-clip-cells.md)), eliminate `96 m/s` `r_full = 32` `stream: take arrivals` (`15.7 ms`) and `mirror sync: pull` (`12.1 ms`) lock contention by moving `ChangeFeed` off nested `BTreeMap`/`BTreeSet` mutations inside `chunks.write()` onto a post-lock batched monotonic `(u64, ChunkCoord)` ring with zero-alloc `pull_into`, and drop clean `ClipChunk::Cells(Box<Chunk>)` payloads from CPU RAM once `GpuWorld` uploads their `ClipMesh` and heights, first observable in a `compile_fail` doctest, `svet-world` feed/clip unit tests and `96 m/s` `--glide` profiler dumps.

## Context & decision

Plan 0132 (`ADR-0106`) routed every world mutation through `WorldWriter`, leaving `ChunkStore::get -> Option<Arc<RwLock<Chunk>>>` exposed on `&World`, while Plan 0204 (`ADR-0143`, `docs/nfr.md` §§2, 3, 5) measured two remaining `r_full = 32` CPU bottlenecks: `3,200` nested `Mutex<Feed>` acquisitions + B-tree node allocations per `1,600`-arrival `96 m/s` frame (`take arrivals` `15.7 ms`, `mirror sync: pull` `12.1 ms`) and `126,389` permanently retained CPU `ClipChunk`s pushing `notre-dame --settled-start` `VmHWM` to `10.74 GB`.

Per [ADR-0152](../../adrs/0152-read-only-chunk-handles-batched-change-feed-and-ephemeral-clip-cells.md), `ChunkStore::get` returns an opaque `ChunkHandle` (`read()` + `ptr_eq()`, `pub(crate)` write inside `svet-world`, `#[cfg(feature = "test-support")] write_untracked` for planted mirror-audit tests), `ChangeFeed` uses a contiguous monotonic `VecDeque<(u64, ChunkCoord)>` updated in one post-`chunks.write()` batch, and `World::clips` compacts clean `ClipChunk::Cells` into zero-heap uploaded stubs once `GpuWorld` finishes uploading them (regenerating from `WorldSource::generate_clip` only if a subsequent runtime edit touches that coordinate).

### Recommended choices taken (for owner morning review)
- **Owned `ChunkHandle` over borrowed `RwLockReadGuard`:** `ChunkStore::get` returns `Option<ChunkHandle>` (`Clone`, wrapping `Arc<RwLock<Chunk>>` privately) rather than holding `chunks.read()` across the caller, so `svet-render/src/bake/held.rs` caches chunk handles across frames with zero lock-order or lifetime changes.
- **Opt-in GPU release handshake for `World::clips`:** `GpuWorld::sync` calls `world.release_clean_clips(&uploaded)` after both `FarState` mesh upload and `LevelColumnCache` height sampling consume a `ClipCoord`, while headless CPU-only `World` tests without a `GpuWorld` keep `world.clip(at)` intact unless explicitly released.
- **Knobs:** `+0` flags and `+0` `RenderSettings` rows.

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Read-only `ChunkHandle` on `ChunkStore::get` and `compile_fail` write guard
- **Owner skill:** dev
- **What:** Wrap `ChunkStore::get` in a read-only `ChunkHandle` exposing `read()` and `ptr_eq()` (`pub(crate)` write for `WorldWriter`, `#[cfg(feature = "test-support")] write_untracked` for `gpu_mirror_schedule`), migrate `svet-render/src/bake/held.rs`, `world_budget` and `svet-world` callers, and add a `compile_fail` doctest forbidding `&World` chunk writes.
- **Files touched:** `crates/svet-world/src/store.rs`, `crates/svet-world/src/lib.rs`, `crates/svet-world/src/writer.rs`, `crates/svet-world/src/stream/mod.rs`, `crates/svet-render/src/bake/held.rs`, `crates/svet-render/tests/gpu_mirror_schedule.rs`, `apps/flythrough/examples/world_budget.rs`, `scripts/check-surface.mjs`.
- **Done when:** `cargo test --doc -p svet-world` passes a `compile_fail` doctest proving `world.store().get(c).unwrap().write()` fails to compile without `test-support`, `gpu_mirror_schedule::a_brick_written_outside_the_feed_fails_naming_it` still catches an out-of-band write via `write_untracked`, and `scripts/check-surface.mjs` passes with `ChunkHandle` recorded on `svet-world`.

### Phase 2: Monotonic ring `ChangeFeed` and post-lock residency batching
- **Owner skill:** dev
- **What:** Replace `ChangeFeed`'s per-chunk `BTreeMap`/`BTreeSet` updates inside `chunks.write()` with a contiguous monotonic `(u64, ChunkCoord)` `VecDeque` ring, batch `resident_batch`/`gone_batch` once *after* releasing `chunks.write()`, and reuse caller scratch in `pull_into` to eliminate `96 m/s` `take arrivals` / `mirror sync: pull` lock contention.
- **Files touched:** `crates/svet-world/src/store.rs`, `crates/svet-world/src/store/feed.rs`, `crates/svet-world/src/stream/mod.rs`, `crates/svet-world/src/stream/commit.rs`, `crates/svet-render/src/gpu_world/feed.rs`, `crates/svet-world/tests/cpu/feed.rs`.
- **Done when:** `crates/svet-world/tests/cpu/feed.rs` proves exact cursor equivalence (fresh, incremental, coalesced multi-brick edits, `FullRescan` overflow at `max_tracked_chunks`, and concurrent reader/writer threads) against a reference model to the unit, `stream/mod.rs` drops below `1,170` lines (`<= 1,200` cap), and a `1,600`-chunk batch commit benchmark acquires `Mutex<Feed>` at most `2` times (`<= 2` vs `3,200` before) with `0` per-pull `HashMap` allocations after warm-up.

### Phase 3: Post-upload clean `ClipChunk::Cells` release and on-edit clip regeneration
- **Owner skill:** dev
- **What:** Compact clean `ClipChunk::Cells(Box<Chunk>)` entries in `World::clips` once `GpuWorld` uploads their `ClipMesh` and column heights, retaining `Uniform` stubs and overlay-dirty coordinates while teaching `Streamer::patch_clips` to regenerate coarse cells from `WorldSource::generate_clip` on the first runtime edit touching an uploaded clean clip.
- **Files touched:** `crates/svet-world/src/clip.rs`, `crates/svet-world/src/lib.rs`, `crates/svet-world/src/stream/clip.rs`, `crates/svet-world/src/stream/mod.rs`, `crates/svet-render/src/gpu_world/far/sync.rs`, `crates/svet-world/tests/cpu/clip.rs`, `crates/svet-render/tests/gpu_far_field.rs`.
- **Done when:** In `crates/svet-world/tests/cpu/clip.rs` and `gpu_far_field` on lavapipe: (a) once a settled clip ring is uploaded and released, live `ClipChunk::Cells(Box<Chunk>)` count for unedited coordinates drops to `0` (`>= 85%` reduction in `World::clips` heap bytes on a mixed terrain fixture); (b) carving or stamping in a near chunk whose covering `L1..L5` clips were already compacted regenerates and patches every affected `ClipMesh` bit-identically (`0` voxel or quad diff vs an uncompacted control); (c) `FarState::scroll` eviction and re-entry re-streams and re-uploads evicted coordinates cleanly (`0` sky holes).

### Phase 4: `96 m/s` `r_full = 32` throughput and `notre-dame` RAM tip verification
- **Owner skill:** dev
- **What:** Run exclusive ABBA `96 m/s` `--glide` (`r_full = 32`) streaming benchmarks and `notre-dame --settled-start` `VmHWM` / `ClipChunk` census readings on RTX 3080 Laptop + Ryzen 9 5900HS, asserting deterministic world/clip hashes and updating `docs/nfr.md` §§2, 3 and 5.
- **Files touched:** `apps/flythrough/examples/world_budget.rs`, `crates/svet-world/src/store.rs`, `crates/svet-world/src/store/feed.rs`, `crates/svet-world/src/stream/clip.rs`, `crates/svet-world/src/stream/commit.rs`, `crates/svet-world/src/stream/mod.rs`, `crates/svet-world/src/stream/residency.rs`, `crates/svet-world/src/stream/residency_tests.rs`, `crates/svet-world/src/stream/types.rs`, `crates/svet-world/src/stream/workers.rs`, `crates/svet-render/src/gpu_world/feed.rs`, `crates/svet-render/src/gpu_world/mod.rs`, `crates/svet-render/src/gpu_world/pending.rs`, `crates/svet-render/src/gpu_world/window.rs`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/nfr/05-streaming.md`, `docs/plans/logs/0216.md`.
- **Done when:** Under `perf-lock.sh exclusive` on RTX 3080 Laptop + Ryzen 9 5900HS: (a) interleaved ABBA `96 m/s` `--glide` (`r_full = 32`) cuts combined `stream: take arrivals` + `mirror sync: pull` p50 by `>= 50%` vs same-session base control; (b) settled 5-level `notre-dame` (`r_full = 32`) drops resident `World::clips` / `ClipChunk::Cells` heap RAM by `>= 85%` while holding static settled `VmHWM <= 4.0 GB`, `0` refused quads and bit-identical rendered frame hash across base and tip, and `96 m/s` `notre-dame --glide 1920` streaming reduces total process `VmHWM` by `>= 0.50 GB` vs same-session base control.

## Data shapes

```rust
// illustrative: crates/svet-world/src/store.rs
#[derive(Clone)]
pub struct ChunkHandle(Arc<RwLock<Chunk>>);

impl ChunkHandle {
    pub fn read(&self) -> RwLockReadGuard<'_, Chunk> { .. }
    pub fn ptr_eq(&self, other: &Self) -> bool { Arc::ptr_eq(&self.0, &other.0) }
    pub(crate) fn write(&self) -> RwLockWriteGuard<'_, Chunk> { .. }
    #[cfg(feature = "test-support")]
    pub fn write_untracked(&self) -> RwLockWriteGuard<'_, Chunk> { .. }
}
```

```rust
// illustrative: crates/svet-world/src/clip.rs
pub enum ClipChunk {
    Uniform(MaterialId),
    /// Released after GpuWorld uploads ClipMesh + column heights on an unedited ClipCoord.
    Uploaded { non_empty: bool },
    Cells(Box<Chunk>),
}
```

## Budgets

- **Streaming CPU (`docs/nfr.md` §§2, 5, Ryzen 9 5900HS + RTX 3080 Laptop):** under `96 m/s` `r_full = 32` `--glide`, `stream: take arrivals` (`15.7 ms` base) + `mirror sync: pull` (`12.1 ms` base) combined p50 drops by `>= 50%` (`expected < 6.0 ms` combined under continuous `1,600`-arrival stress; interactive `--path outdoor|ruins` and `beach` `update + poll + sync` p50 remain `<= 1.0 ms`). Measured via `--profiler-dump` ABBA pairs under `perf-lock.sh exclusive`.
- **World RAM (`docs/nfr.md` §3):** steady-state `World::clips` heap retention across `126,389` 5-level clip slots drops by `>= 85%` once uploaded (`ClipChunk::Uploaded` is `0 B` heap vs `Box<Chunk>`), cutting `notre-dame --settled-start` `VmHWM` (`10.74 GB` base, of which `~5.01 GB` is NVIDIA Vulkan host-backed buffers) by `>= 0.50 GB` (`CPU World + BakeQueue` stays well under §3's `4.0 GB` budget).
- **Change-feed RAM (`docs/nfr.md` §3):** replacing `BTreeMap<u64, ChunkCoord>` + `BTreeSet<u64>` nodes with a contiguous `VecDeque<(u64, ChunkCoord)>` cuts `ChangeFeed` index RAM below the `7.34 MiB` (`68336a57`) reading.

## Risks & open questions

- **Race between worker edit patch and `release_clean_clips`:** If a user carves a near chunk on frame `N` while `GpuWorld` releases `at` from frame `N - 1`'s upload list, an ordering bug could drop freshly patched `Cells`. Guard `release_clean_clips(coord, uploaded_gen)` with a per-`ClipCoord` monotonic stamp (or check `!overlays_touch(coord)`) so any clip touched by an `EditOverlay` or newer generation is never compacted to `Uploaded`.
- **Monotonic `VecDeque` compaction under single-chunk edit spam:** Repeatedly editing the same chunk `100,000` times without evicting resident chunks could grow `VecDeque<(u64, ChunkCoord)>` past `max_tracked_chunks` distinct chunks while `latest_by_coord.len()` stays small. Compact stale duplicate `(gen < latest_by_coord[&coord])` entries in-place whenever `ring.len() > 2 * max_tracked_chunks`, bounding memory to `O(max_tracked_chunks)` while keeping `oldest_kept` exact.
- **Near-cap `crates/svet-world/src/stream/mod.rs` (`1,193` lines):** Extract batched residency commit / clip-compaction helpers into `crates/svet-world/src/stream/commit.rs` (or `stream/clip.rs`) so `stream/mod.rs` shrinks cleanly under `1,200` lines.

## What this plan does NOT do

- Does not change `wgpu` / NVIDIA Vulkan driver host-visible staging/pool buffer allocation behavior (`~5.01 GB` driver mapping on `8 GB` RTX 3080 Laptop).
- Does not shard `ChunkStore::chunks` into multiple `RwLock<HashMap>`s (rejected in [ADR-0152](../../adrs/0152-read-only-chunk-handles-batched-change-feed-and-ephemeral-clip-cells.md) Alternative B to preserve single-lock multi-chunk edit atomicity).
- Does not alter `MeshPool` VRAM (`<= 0.72 GB`) or 5-level far-field visual rendering.

## What this removes

- Removes `BTreeMap<u64, ChunkCoord>` and `BTreeSet<u64>` from `crates/svet-world/src/store/feed.rs` and removes nested per-chunk `Mutex<Feed>` locks inside `StoreWriteGuard::{insert, remove}`.
- Removes public `Arc<RwLock<Chunk>>` exposure from `ChunkStore::get`.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-30 | orchestrator | 4 | Taken on recommendation (lane rule 14): at static `notre-dame` `parvis` spawn (`c056b56e4`), `92.7%` of `126,389` clips are `0 B` `ClipChunk::Uniform` (`100%` of static `ClipChunk::Cells` is `0.209 GB` and static `VmHWM` is already `3.51 GB <= 4.0 GB` prior to post-upload peak); kept `>= 85%` `World::clips` / `ClipChunk::Cells` heap RAM cut (`-94.18%` / `-100.00%`), `<= 4.0 GB` static `VmHWM`, `0` refused quads and bit-identical rendered frame hash on static settled `notre-dame`, and scoped the `>= 0.50 GB` process `VmHWM` cut to `96 m/s` `notre-dame --glide 1920` streaming (`-0.98 to -1.08 GB` measured). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Read-only `ChunkHandle` on `ChunkStore::get` and `compile_fail` write guard | dev | done (migrated remaining workspace `ChunkStore::get` callers in `svet-sim`, `svet-physics`, `svet-dst`, `notre-dame`, `svet-render` and `flythrough`) |
| 2: Monotonic ring `ChangeFeed` and post-lock residency batching | dev | done (extracted `store/handle.rs`, wired `CountingAlloc` in `tests/cpu.rs`, updated `stream/residency_tests.rs`, added `World::changes_into` + `World::put_lod`) |
| 3: Post-upload clean `ClipChunk::Cells` release and on-edit clip regeneration | dev | done (extracted `gpu_world/far/draws.rs`, moved `World` clip store to `clip.rs`, updated exhaustive `ClipChunk` matches and `gpu_runtime_example.rs`, placed GPU test in `apps/flythrough/tests/gpu_far_field/five_levels.rs`) |
| 4: `96 m/s` `r_full = 32` throughput and `notre-dame` RAM tip verification | dev | done (eliminated `96 m/s` `r_full = 32` `HeldCheck` / `sweep_all` / render-thread `free()` storms; verified `-54.65%` combined `take arrivals + pull` p50, `-94.18%` `World::clips` heap RAM, `-0.98..-1.08 GB` flight `VmHWM`, and updated `docs/nfr*`) |

### Notes

- **Phase 1 caller migration:** Changing `ChunkStore::get` from `Option<Arc<RwLock<Chunk>>>` to `Option<ChunkHandle>` required migrating all remaining workspace callers of `ChunkStore::get` across `svet-world`, `svet-render`, `flythrough`, `svet-sim`, `svet-physics`, `svet-dst` and `notre-dame` tests (plus adding read-only `ChunkHandle::strong_count` for `svet-world/tests/cpu/stream.rs` and building `svet-sim/tests/cpu/sweep.rs`'s `f1_expanded` fixture through `WorldSource::chunk` instead of an out-of-band `.write()`).
- **Phase 2 modularization & zero-alloc scratch:** Extracted `ChunkHandle` and `StoreWriteGuard` into `crates/svet-world/src/store/handle.rs` to keep `store.rs` under `900` lines, installed a thread-local `CountingAlloc` in `crates/svet-world/tests/cpu.rs` to assert `0` heap allocations on warmed `World::changes_into` pulls, and updated `crates/svet-world/src/stream/residency_tests.rs` for the `lod_feed_ops` signature on `Streamer::commit_residency`.
- **Phase 3 `ClipChunk::Uploaded` workspace matches & test path:** `gpu_far_field` lives at `apps/flythrough/tests/gpu_far_field.rs` (`gpu_far_field/five_levels.rs`) rather than `crates/svet-render/tests/gpu_far_field.rs`; extracted draw suppression/restoration out of `crates/svet-render/src/gpu_world/far/sync.rs` into `far/draws.rs` (`< 910` lines), moved `World` clip storage helpers into `crates/svet-world/src/clip.rs`, added `ClipCensus::uploaded`, and updated exhaustive `ClipChunk` match arms across `svet-render`, `svet-runtime/tests/gpu_runtime_example.rs`, `flythrough`, `nepal` and `notre-dame`.
- **Phase 4 Rule 7b `96 m/s` `r_full = 32` follow-through:** Profiler dumps on `notre-dame --glide 1920` exposed `DEFAULT_PULL_MAX = 2,048` overflowing `FeedCaps::gone = 4,096` into per-frame `142,500`-chunk `HeldCheck::start` sorts and `70,000`-entry `Feed::unread` walks (`12.21 ms`), `167,000` `WHOLE` entries in `WindowQueue::bricks` + per-chunk `note_change` mutex locks, and `ResidencyPlan::sweep_all` deferred-backlog `SipHash` re-sorting + synchronous render-thread `Chunk` `free()`s (`12.13 ms`). Raised `FeedCaps::DEFAULT.gone` / `EVICT_MAX_PER_POLL` to `8,192` and `DEFAULT_PULL_MAX` to `16,384`, coalesced active `HeldCheck` slices, added `24 B` `(u64, ChunkCoord, ChunkState)` zero-lookup `pull_into` + `O(log N)` `unread`, made `WindowQueue::bricks` partial-only, switched `Streamer` / `GpuWorld` coord maps to `ChunkBuildHasher` with zero-`HashSet` sorted-merge `sweep_all` and batched `drop_lods_batch`, and moved sole-owner unedited `Chunk` deallocation to worker-drained `Queue::trash`.

### Close triggers

- **Public API changed:** `svet_world::ChunkHandle` added; `svet_world::ChunkStore::get` returns `Option<ChunkHandle>`; `svet_world::FeedCaps::DEFAULT.gone` raised `4096 -> 8192`; `svet_render::GpuWorldConfig::DEFAULT_PULL_MAX` raised `2048 -> 16384`; `svet_world::World::{changes_into, put_lod, set_coarse_clip_source, with_coarse_clip_source, can_regenerate_clips, clip_with_generation, materialize_clip, release_clean_clips, clip_cells_count, clips_heap_bytes}` added; `svet_world::ClipChunk::{Uploaded, heap_bytes}` & `svet_world::ClipCensus::uploaded` added
- **Budget readings:** `docs/nfr.md` §§2, 3, 5 (`96 m/s` `r_full = 32` `--glide 1920` `take arrivals + pull` ABBA `27.355 -> 12.407 ms`, `-54.65%`, `pull` `11.740 -> 0.785 ms`, `-93.3%`, flight `VmHWM` `7.70 -> 6.73 GB`, `-0.98 GB`; `notre-dame` `World::clips` heap `211.63 -> 12.33 MiB`, `-94.18%`, `0` clean `Cells`, static settled `VmHWM` `3.51 GB <= 4.0 GB`; `ChangeFeed` `5.98 MiB`) on RTX 3080 Laptop + Ryzen 9 5900HS
- **Tip check:** tip check exit 0 at `1a4516c8c`
- **Outstanding `human` phases:** none

## Followups
