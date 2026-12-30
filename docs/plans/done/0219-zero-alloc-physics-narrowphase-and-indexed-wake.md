# 0219: Zero-alloc physics narrowphase and indexed wake

> **Status:** done 2026-12-30 (shipped zero-alloc `PhysicsScratch` narrowphase & constitutive buffers, inline 1-box fast paths, `0` non-test `.unwrap()`/`.expect()` in `svet-physics`, `sleep_x`-indexed incremental island wake at `34.84 µs` / `512` sleeping props, and `-26.95%` `64`-body colliding step `1.494 -> 1.091 ms` at `250.4 KiB < 256 KiB` scratch on Ryzen 9 5900HS)
> **Created:** 2026-12-30
> **Milestone:** M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0127, ADR-0135, ADR-0137, ADR-0139, ADR-0144
> **Runs:** beside GPU track (headless CPU-only crate)

## TL;DR

We eliminate all steady-state per-tick heap `Vec` and `BTreeMap` allocations across `svet-physics` narrowphase (`manifold.rs`), island wake (`world.rs`, `island.rs`) and constitutive mechanics (`crush.rs`, `fracture.rs`, `buckle.rs`) by moving working buffers into reusable `PhysicsScratch` storage with an inline zero-alloc 1-box fast path, remove all 5 non-test `.unwrap()` calls in `svet-physics`, replace `wake_connected_aabbs`'s `O(W * N_total)` linear body scans with `sleep_x` / `sleep_prefix_max_x` X-interval queries and incremental woken-pair manifold generation, and prove `0` steady-state heap allocations plus a `64`-body active colliding step well below `1.500 ms` (`docs/nfr.md` §8), first observable in deterministic narrowphase/wake unit tests, a counting-allocator test and `cargo bench -p svet-physics --bench step`.

## Context & decision

Following [Plans 0172](0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)–[0205](0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md) ([ADR-0127](../../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md), [ADR-0144](../../adrs/0144-constitutive-material-mechanics-directed-load-paths-and-dead-weight-crushing.md)), `docs/nfr.md` §8's `64`-body active colliding step climbed from `1.245 ms` to `1.490 ms` (`10 µs` below the `1.500 ms` ceiling). Static audit ([`2026-12-30-v0104-deep-audit.md`](../../reviews/2026-12-30-v0104-deep-audit.md) §1.2 #2, §2.2) pinpointed the cause:
1. `generate_world_manifolds` and `generate_body_body_manifolds` (`manifold.rs:194, 325, 1001–1166`) allocate fresh `obbs`, `raw: Vec<RawWorldBox>`, per-brick `local_boxes` and nested `groups` / `Vec<ContactPoint>` on every active body and pair every tick, even for 1-box `Debris` chips.
2. `wake_and_regenerate_body_manifolds` (`world.rs:816–845`) allocates `was_sleeping: Vec<bool>` over all bodies, runs `wake_connected_aabbs` (`island.rs:53–77`) via `O(W * N_total)` brute-force `0..bodies.len()` scans ignoring `sleep_x` / `sleep_prefix_max_x`, and discards/rebuilds every `bp_pairs` manifold when a single body wakes; active contact ticks also allocate temporary `BTreeMap`s and `Vec`s in `crush.rs`, `fracture.rs` and `buckle.rs`.
3. `solver.rs:355` and `manifold.rs:831,841,862,884` hold 5 of the workspace's 6 non-test library `.unwrap()` calls, and `manifold.rs` sits at `1,190 / 1,200` lines.

We consolidate all per-tick working buffers into `PhysicsScratch` on `BodyWorld` (using flat sorted `(BodyId, ..)` slices instead of per-tick `BTreeMap` node allocations so iteration order stays strictly deterministic), short-circuit 1-box shapes on the stack, query `sleep_x` / `sleep_prefix_max_x` during transitive wake BFS while appending manifolds only for newly woken pairs, and split world-box extraction out of `manifold.rs`. Rejected: arena/bumpalo dependency (`cargo deny` dependency cost when typed reusable `Vec`s in `PhysicsScratch` achieve `0` allocations in pure safe Rust); approximate float broadphase trees (violates cross-OS fixed-point determinism).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Zero-alloc `PhysicsScratch` narrowphase, 1-box fast path, and `.unwrap()` removal
- **Owner skill:** dev
- **What:** Move narrowphase `Vec` allocations (`obbs`, `raw`, `local_boxes`, contact groups and points) into reusable `PhysicsScratch` buffers on `BodyWorld`, add an inline zero-alloc single-box fast path for 1-box `Debris` and `Prop` shapes, split `manifold.rs` below `1,200` lines, and eliminate all 5 non-test `.unwrap()` sites in `solver.rs` and `manifold.rs`.
- **Files touched:** `crates/svet-physics/src/manifold.rs`, `crates/svet-physics/src/manifold/world_boxes.rs`, `crates/svet-physics/src/solver.rs`, `crates/svet-physics/src/world.rs`, `crates/svet-physics/tests/solver.rs`, `crates/svet-physics/tests/stacking.rs`.
- **Done when:** `crates/svet-physics/src/` contains `0` non-test `.unwrap()` or `.expect()` calls, every source file in `crates/svet-physics/src/` is `< 950` lines, and a narrowphase equivalence test in `crates/svet-physics/tests/stacking.rs` stepping mixed multi-box compound `Prop`s and 1-box `Debris` produces bit-identical `Manifold` contact points, penetrations and warm-started impulses while keeping `PhysicsScratch` vector capacities constant (`0` growth) after tick 1.

### Phase 2: Reusable constitutive scratch (`crush`, `fracture`, `buckle`) and `sleep_x`-indexed incremental wake
- **Owner skill:** dev
- **What:** Move per-tick `Vec` and `BTreeMap` allocations in `world.rs`, `crush.rs`, `fracture.rs` and `buckle.rs` into `PhysicsScratch`, replace `wake_connected_aabbs` `O(W * N_total)` full-body scans with `sleep_x` / `sleep_prefix_max_x` X-interval queries, and build body-body manifolds incrementally for newly woken pairs.
- **Files touched:** `crates/svet-physics/src/world.rs`, `crates/svet-physics/src/island.rs`, `crates/svet-physics/src/broadphase.rs`, `crates/svet-physics/src/crush.rs`, `crates/svet-physics/src/fracture.rs`, `crates/svet-physics/src/buckle.rs`, `crates/svet-physics/tests/constitutive.rs`, `crates/svet-physics/tests/crush.rs`, `crates/svet-physics/tests/replay.rs`.
- **Done when:** (a) Waking a 4-body stack inside a `BodyWorld` containing `512` non-overlapping sleeping props inspects `< 32` sleeping X-interval candidates (vs `2,064` full-scan checks) and wakes the exact same transitive island; (b) incremental woken-pair manifold generation yields the exact same sorted `manifolds` slice (to the `Fixed3` unit and `BodyId` order) as a full `bp_pairs` rebuild; (c) `constitutive`, `crush`, `fracture`, `buckle` and `replay` suites pass with bit-identical world/body hashes.

### Phase 3: Counting-allocator zero-heap proof and exclusive `64`-body step `docs/nfr.md` §8 verification
- **Owner skill:** dev
- **What:** Add a counting-allocator integration test asserting `0` heap allocations across steady active multi-body colliding `BodyWorld::step` ticks, verify bit-identical replay hashes across the `svet-physics` determinism suite, and record exclusive ABBA `64`-body colliding step timings well below `1.500 ms` in `docs/nfr.md` §8.
- **Files touched:** `crates/svet-physics/tests/zero_alloc.rs`, `crates/svet-physics/benches/step.rs`, `docs/nfr.md`, `docs/nfr/08-collision-and-coarse-grids.md`, `docs/plans/logs/0219.md`.
- **Done when:** `crates/svet-physics/tests/zero_alloc.rs` (using a `try_with`-safe TLS `#[global_allocator]` counter) asserts `alloc_count == 0` and `alloc_bytes == 0` across `60` consecutive active colliding `BodyWorld::step` ticks of a mixed 32-compound + 32-single-box pile after 2 warm-up ticks, cross-seed determinism hashes match pre-plan baselines to the bit, and under `perf-lock.sh exclusive` on Ryzen 9 5900HS (`cargo bench -p svet-physics --bench step`) the `64`-body active colliding step p50 drops by `>= 15%` vs `1.490 ms` (`<= 1.250 ms`, restoring `>= 0.25 ms` margin below `docs/nfr.md` §8's `1.500 ms` budget).

## Data shapes

```rust
// illustrative: crates/svet-physics/src/world.rs
#[derive(Clone, Debug, Default)]
pub(crate) struct PhysicsScratch {
    pub(crate) narrow: NarrowphaseScratch, // obbs_a, obbs_b, raw_world, local_boxes, flat group_pts
    pub(crate) constitutive: ConstitutiveScratch, // crush, fracture & buckle flat sorted buffers
    pub(crate) wake_queue: VecDeque<usize>,
    pub(crate) woke_mask: Vec<u64>,        // bitset replacing per-tick `was_sleeping: Vec<bool>`
    pub(crate) solver: SolverScratch,
    pub(crate) island: IslandScratch,
}
```

## Budgets

- **Rigid-body step CPU (`docs/nfr.md` §8, AMD Ryzen 9 5900HS):** `64` active colliding bodies p50 (`1.490 ms` at `v0.104.0`, budget `<= 1.500 ms`) drops by `>= 15%` (`expected 0.95–1.20 ms` quiet exclusive), while `1` sleeping body + `512` sleeping props stays `< 0.05 ms` even during localized wake events. Measured via interleaved ABBA `cargo bench -p svet-physics --bench step` runs under `perf-lock.sh exclusive`.
- **Steady-state heap churn (`docs/nfr.md` §§3, 8):** `0` heap allocations per steady colliding `BodyWorld::step` tick (`PhysicsScratch` retains bounded high-water capacity `< 256 KiB` on a 64-body scene).

## Risks & open questions

- **Determinism when replacing `BTreeMap` with flat scratch `Vec`s:** `crush.rs`, `fracture.rs` and `buckle.rs` used `BTreeMap<BodyId, ...>` so outcomes iterate in ascending `BodyId` order. Sorting flat scratch `Vec<(BodyId, ...)>` by `(body_id, sub_key)` before merging preserves the exact same total order and fixed-point accumulation sequence with `0` heap node allocations; pin pre/post FNV-1a replay hashes in Phase 2 to prove bit-identity.
- **`sleep_x` freshness during multi-hop `wake_connected_aabbs`:** Ensure `rebuild_sleep_index` runs whenever `sleep_dirty` is set *before* `wake_connected_aabbs` queries `sleep_x` / `sleep_prefix_max_x`, and mark woken entries via `bodies[j].sleeping == false` in-place during the BFS (`sleep_dirty = true` afterward so `sleep_x` compacts once post-wake).
- **TLS teardown safety in `zero_alloc.rs`:** Use `thread_local! { ... }` accessed strictly via `.try_with(...)` inside `GlobalAlloc::{alloc, dealloc, realloc}` (matching `svet-runtime` and avoiding the `svet-audio` TLS-teardown trap noted in audit §2.2).

## What this plan does NOT do

- Does not add a 2-level brick-DDA dynamic-body raycast or off-render-thread `Server::tick` for `300+`-body mega-demolitions (tracked in `docs/backlog/performance-and-frame.md`).
- Does not cache `collect_world_boxes` across frames per `(ChunkCoord, slot, gen)` or alter `SolverSettings`, contact physics or constitutive fracture thresholds.
- Does not touch `ChunkStore::get` (`ChunkHandle` is drafted separately in [`Plan 0216`](../0216-read-only-chunk-handle-and-streaming-clip-retention.md)).

## What this removes

- Removes all steady-state per-tick `Vec` and `BTreeMap` heap allocations in `manifold.rs`, `world.rs`, `crush.rs`, `fracture.rs` and `buckle.rs`, brute-force `0..bodies.len()` scans in `wake_connected_aabbs`, full `bp_pairs` manifold regeneration on partial island wakes, and all 5 non-test `.unwrap()` calls in `crates/svet-physics/src/`.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Zero-alloc `PhysicsScratch` narrowphase, 1-box fast path, and `.unwrap()` removal | dev | done |
| 2: Reusable constitutive scratch (`crush`, `fracture`, `buckle`) and `sleep_x`-indexed incremental wake | dev | done |
| 3: Counting-allocator zero-heap proof and exclusive `64`-body step `docs/nfr.md` §8 verification | dev | done |

### Notes

- Phase 1: Also split crate-internal `hydro/waves.rs`, `solver/body.rs` and `world/scratch.rs`,
  and converted `paging::encode_props_spill` `.expect()` sites to `Result<Vec<u8>, SpillError>`
  (+ `world.rs:664` `.expect()`) so every source file under `crates/svet-physics/src/` sits
  `< 950` lines (`max = 948`) and `crates/svet-physics/src/` holds `0` non-test `.unwrap()` or
  `.expect()` calls.
- Phase 3: Also updated crate-internal `world.rs` (`sort_unstable_by_key` on unique manifold keys
  to eliminate a `71 KiB` stdlib mergesort allocation per tick, hoisted `world.store()`,
  `#[inline(never)]` on cold fracture/wake/LRU helpers), `world/scratch.rs`, `solver.rs` &
  `solver/body.rs` (compact `72 B` `PreparedManifold` / `128 B` `PreparedPoint` keeping
  `PhysicsScratch` at `250.4 KiB < 256 KiB`, plus bit-identical branchless `shr_round_fast` and
  64-bit `point_vel_hi_i32` / `dot_axis_q30`), `manifold.rs` & `manifold/world_boxes.rs` (`O(N)`
  volume-conserving uniform-slab merge), `fracture.rs` (`1..=4`-point centroid shift/64-bit
  divide avoiding `__udivti3`), `crush.rs` and `scripts/test-changed.test.mjs` (`zero_alloc`
  target row); ABBA `step_64_active_colliding` dropped `1.494 ms -> 1.091 ms` (`-26.95%`).

### Close triggers

- **Public API changed:** none (`PhysicsScratch` is crate-private on `svet_physics::BodyWorld`; `#[doc(hidden)]` test/diagnostic hooks only)
- **Budget readings:** `docs/nfr.md` §8 (`64` active colliding rigid-body step ABBA p50 `1.494 ms -> 1.091 ms`, `-26.95%` on AMD Ryzen 9 5900HS under `perf-lock.sh exclusive`, `1 wake + 512 sleeping` `34.84 µs`, plus `0`-alloc steady-step verification at `250.4 KiB < 256 KiB` scratch) in `docs/plans/logs/0219.md`
- **Tip check:** passed — `scripts/lane.sh tip` exit 0 at `14e3f748b`
- **Outstanding `human` phases:** none

## Followups
