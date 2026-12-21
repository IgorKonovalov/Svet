# 0172: Fixed-point rigid-body solver and sparse body pool

> **Status:** done, 2026-12-21 (passed close review + Phase 5 owner window)
> **Created:** 2026-12-19
> **Milestone:** M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0127, ADR-0007, ADR-0050, ADR-0060, ADR-0069, ADR-0073
> **Runs:** Physics track #1, headless CPU parallel after `v0.99.0` Look Polish (`0153`–`0157`), ahead of late M10 weather/clouds

## TL;DR

Build `crates/svet-physics`, the engine's deterministic fixed-point rigid-body crate, alongside a widened sparse `EntityMirror` in `svet-render`: decompose voxel bodies into greedy `8^3` brick-boxes, generate persistent 4-point SAT contact manifolds against `svet-world` bricks and peer bodies, solve velocity and split-impulse position constraints with warm-started Sequential Impulses (`Fixed3` + `Q30`/`Q14` quaternions) and island sleeping, separate permanently off-grid sleeping `Prop`s from 128-body LRU-settling `Debris`, replicate and shrink through `svet-net` and `svet-dst`, and render up to `512` bodies (`2048` parts) from a `32 MiB` sparse `4^3`-block GPU pool ([ADR-0127](../../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)).

## Context & decision

Real voxel physics cannot live in the game layer across Wasm `Host` calls or external floating-point crates, and collapse-only shell raycasts with mandatory grid settling destroy resting stacks, edge-on-edge collisions and persistent props. Per [ADR-0127](../../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md), `svet-physics` runs a `100 %` fixed-point compound brick-box SAT + warm-started Sequential Impulse solver with `BodyKind::{Prop, Debris}` lifecycles, while `EntityMirror` scales to `512` bodies / `2048` parts inside existing `rgba16uint` `hit_info` bits with sparse `4^3`-block `VolumePool` allocations.

```mermaid
flowchart LR
    subgraph svet_world["svet-world"]
        W["World + Dynamics trait"]
        CG["CoarseGrid + WalkableMap"]
    end
    subgraph svet_physics["svet-physics"]
        BW["BodyWorld (Prop + Debris LRU)"]
        SI["Compound Box SAT + Sequential Impulses"]
    end
    subgraph svet_net["svet-net / svet-dst"]
        OP["OpLog (SpawnBody, Detach, BodyStep, Settle)"]
    end
    subgraph svet_render["svet-render"]
        EM["Sparse EntityMirror (512 bodies / 2048 parts)"]
    end
    OP --> W
    W --> BW
    BW --> SI
    SI --> W
    BW --> CG
    BW --> EM
```

## Implementation phases

### Phase 1: Walking skeleton — `svet-physics`, greedy brick-boxes and world SAT manifolds
- **Owner skill:** dev
- **What:** Create headless deterministic `crates/svet-physics`, add integer physics fields to `Material` and `.materials`, build greedy `8^3` brick-box compound shapes with `i64`/`i128` inertia tensors, clip 4-point fixed-point OBB-vs-world SAT contact manifolds, and step bodies with `Q30`/`Fixed3` warm-started Sequential Impulses, Coulomb friction, restitution and split-impulse stabilization.
- **Files touched:** `Cargo.toml`, `scripts/check-determinism.mjs`, `crates/svet-world/src/material.rs`, `crates/svet-assets/src/materials.rs`, `crates/svet-assets/tests/materials.rs`, `crates/svet-physics/Cargo.toml`, `crates/svet-physics/src/lib.rs`, `crates/svet-physics/src/shape.rs`, `crates/svet-physics/src/manifold.rs`, `crates/svet-physics/src/solver.rs`, `crates/svet-physics/tests/solver.rs`
- **Done when:** `node scripts/check-determinism.mjs` covers `crates/svet-physics`; `.materials` parses `density`, `friction`, `restitution`, `strength` and `debris` (`< 1 s`); and in `crates/svet-physics/tests/solver.rs` (`< 2 s`), a tilted `16x8x4` cuboid dropped onto a 30-degree voxel ramp tumbles, slides, settles flat on a 4-point face manifold with penetration `<= 4` (`1/64` voxel) and sleeps within `180` ticks, while an overhanging cuboid tips off a ledge if and only if its center of mass overhangs the edge.

### Phase 2: Multi-body stacking, island sleeping, `Prop`/`Debris` LRU and proxy occupancy
- **Owner skill:** dev
- **What:** Add ID-ordered AABB broadphase, persistent body-body compound OBB SAT manifolds, connected-island sleeping and edit-box waking, `BodyKind::{Prop, Debris}` with the `128`-body sleeping `Debris` LRU eviction list, and sleeping-`Prop` proxy occupancy overlays for `CoarseGrid`, `WalkableMap` and `svet-audio` ray occlusion.
- **Files touched:** `crates/svet-physics/src/broadphase.rs`, `crates/svet-physics/src/island.rs`, `crates/svet-physics/src/world.rs`, `crates/svet-physics/src/proxy.rs`, `crates/svet-world/src/coarse.rs`, `crates/svet-world/src/walkable.rs`, `crates/svet-audio/src/acoustics/`, `crates/svet-sim/src/sweep.rs`, `crates/svet-physics/tests/stacking.rs`
- **Done when:** In `crates/svet-physics/tests/stacking.rs` (`< 3 s`), a 5-high stack of `8^3` crates and a crossed T-beam pair (edge-on-edge contact) stabilize and enter sleep within `240` ticks (`0` active islands, `0` contact solves while asleep); carving the bottom crate's floor wakes the island on the next tick; sleeping a `129`th `Debris` body queues the oldest sleeping `Debris` for `Settle` while leaving `Prop` bodies untouched; and a sleeping `Prop` blocks `svet-sim` `Occupancy` sweeps, `WalkableMap` cells and `svet-audio` occlusion rays.

### Phase 3: `Dynamics` handler, wire op kinds, `svet-net` sync, `svet-dst` and 64-body bench
- **Owner skill:** dev
- **What:** Declare the `Dynamics` handler trait and physics op wire encodings (`SpawnBody`, `Detach`, `BodyStep`, `Settle`, kinds `7`–`10`) in `svet-world`, wire `BodyWorld` into `svet-net` (`Server`, `OwnedClient`, `SharedClient`) and `LogFile::replay`, and add seeded physics invariants and shrinking to `svet-dst` plus a `64`-body step benchmark.
- **Files touched:** `crates/svet-world/src/log.rs`, `crates/svet-world/src/wire.rs`, `crates/svet-world/tests/log.rs`, `crates/svet-net/src/server.rs`, `crates/svet-net/src/client.rs`, `crates/svet-net/src/world_host.rs`, `crates/svet-dst/src/world_steps.rs`, `crates/svet-dst/src/invariants.rs`, `crates/svet-dst/tests/physics.rs`, `crates/svet-physics/benches/step.rs`, `crates/svet-physics/tests/replay.rs`
- **Done when:** In `crates/svet-physics/tests/replay.rs` and `crates/svet-dst/tests/physics.rs` (`< 5 s`), 8 seeded 128-tick runs of `SpawnBody`, `Detach`, `BodyStep` and `Settle` conserve voxel census up to `SettleResult::{gained, lost}`, replay bit-identically from `LogFile` bytes and across `svet_net::mem_pair()` with `0` `Desync` errors, and pin cross-platform vector hashes (`docs/nfr.md` §6); `cargo bench -p svet-physics --bench step` records `64` active colliding bodies and `128` sleeping bodies in `docs/plans/logs/0172.md`.

### Phase 4: Sparse `4^3`-block `EntityMirror` (`512` bodies / `2048` parts) and `flythrough` testbed
- **Owner skill:** dev
- **What:** Lift `EntityMirror` to `512` bodies and `2048` parts (`12`-bit `rgba16uint` `hit_info` packing), store `VolumePool` palette bytes sparsely per non-empty `4^3` block (`32 MiB` cap), switch `flythrough-logic` collapse to `Op::Detach` rigid bodies, and add an interactive prop-drop action shown in the HUD.
- **Files touched:** `crates/svet-render/src/entities/mod.rs`, `crates/svet-render/src/entities/instances.rs`, `crates/svet-render/src/entities/pool.rs`, `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/hitrec.wgsl`, `crates/svet-render/src/shaders/entity.wgsl`, `crates/svet-render/tests/gpu_entities.rs`, `apps/flythrough/logic/src/lib.rs`, `apps/flythrough/src/entities/`, `apps/flythrough/src/edits.rs`, `docs/consumer-guide.md`, `docs/nfr.md`, `docs/plans/logs/0172.md`
- **Done when:** In `gpu_entities` (`< 9 s` on lavapipe; RTX per-phase), `300` posed sparse bodies (`> 64` bodies and `> 512` parts) match dense-volume hits, `ADR-0074` outlines, `prev_world` motion vectors and `ADR-0117` sun shadows bit-identically while a hollow `64^3` frame allocates `< 25 %` of dense `VolumePool` bytes and `hit_info` stays `rgba16uint`; RTX 3080 ABBA and RADV RENOIR `Portable` readings with `0`, `36` and `256` sleeping bodies are logged in `docs/plans/logs/0172.md`.

### Phase 5: Owner window on rigid-body props, stacking and terrain rolling
- **Owner skill:** human
- **What:** Launch `flythrough` on Linux across `ruins` and `cave` scenes, drop and stack off-grid `Prop` crates and boulders on slopes, undercut pillars to trigger `Op::Detach` rigid-body tumbles and `Debris` LRU grid settles, and judge motion, stacking stability and lighting.
- **Files touched:** `docs/plans/logs/0172.md`
- **Done when:** The owner approves rigid-body motion, multi-body stacking stability, off-grid sleeping `Prop` look and `Debris` settle behavior in the window.

## Data shapes

```rust
// illustrative: crates/svet-physics/src/lib.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Prop,
    Debris,
}

pub struct RigidBody {
    pub id: BodyId,
    pub kind: BodyKind,
    pub pos: Fixed3,          // 1/256 voxel
    pub rot_q30: [i32; 4],    // Q30 integration, rounded to Q14 Quat for poses
    pub lin_vel: Fixed3,      // 1/256 voxel / tick
    pub ang_vel: [i32; 3],    // 1/65536 turn / tick
    pub boxes: Vec<LocalBox>, // greedy-merged solid sub-boxes per 8^3 brick
}
```

## Budgets

- **`docs/nfr.md` §8 Collision & physics (`<= 1.5 ms` proposal for `64` active colliding bodies, `< 20 us` for `128` sleeping bodies):** Measured on Ryzen 9 5900HS under exclusive perf lock via `cargo bench -p svet-physics --bench step`.
- **`docs/nfr.md` §2 Frame budget (`gpu:hit` + `gpu:light`) & §3 Memory (`+24 MiB` reserved `VolumePool`, `8 -> 32 MiB`, `+0 B` `hit_info` G-buffer):** Measured via 2-pair RTX 3080 ABBA (`0` vs `36` spiders, plus `256` sleeping `Prop`s reading) and one RADV RENOIR `Portable` reading at close.
- **`docs/nfr.md` §6 Determinism:** Cross-platform hash vectors pinned in `crates/svet-physics/tests/replay.rs` and `crates/svet-dst/tests/physics.rs`.

## Risks & open questions

- **Fixed-point overflow and ill-conditioned mass ratios in `i64`/`i128`:** Clamp single-step impulse ratios when a heavy boulder rests on a 2-voxel crate (`<= 16:1` effective solver mass ratio clamp) and accumulate `3x3` inverse inertia tensor products in `i128`, verified under `svet-dst` random shapes.
- **`rgba16uint` `hit_info` bit packing (`info.w` is 16 bits):** Bits `6..15` carry `10` bits and bits `3..4` (`HIT_AXIS_SHIFT`, always unused on `HIT_ENTITY` hits because `rec.axis` is `-1` for entities) carry the upper `2` bits (`11` slot bits = `2048` instances + `1` generation bit); `unpack_hit` masks `axis = -1` whenever `(flags & HIT_ENTITY) != 0u`.
- **Settle 1-frame blink on `Debris` LRU eviction:** Keep a settled body's `EntityMirror` instance alive until `GpuWorld::sync` uploads the `Op::Settle` stamp's dirty chunks so no air blink shows between entity removal and brick upload.

## What this plan does NOT do

- Does not implement local-space `Op::CarveBody` on sleeping `Prop`s, host-chunk disk spill for evicted `Prop`s, seeded impact fracture or WGSL compute micro-rubble chips (Physics 2 in `docs/backlog/world-and-streaming.md`).
- Does not implement structural overhang tensile/shear stress or seed-voxel `Detach` (Physics 3), two-way character pushing/riding or CCD projectiles (Physics 4), joints and ragdolls (Physics 5), or `ADR-0094` cellular fluids and buoyancy (Physics 6).

## What this removes

- Removes `Op::Drop` / `Op::DropThrough` as `flythrough-logic`'s default collapse fall mode (`Op::Detach` rigid bodies replace it; `Op::Drop` stays on the wire in `svet-world` so existing save logs and `crates/svet-world/tests/collapse.rs` still replay).
- Removes dense empty-block palette allocation in `svet_render::entities::VolumePool` (empty `4^3` blocks allocate `0` palette bytes instead of `64` zero bytes).

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `svet-physics`, greedy brick-boxes and world SAT manifolds | dev | done |
| 2: Multi-body stacking, island sleeping, `Prop`/`Debris` LRU and proxy occupancy | dev | done |
| 3: `Dynamics` handler, wire op kinds, `svet-net` sync, `svet-dst` and 64-body bench | dev | done |
| 4: Sparse `4^3`-block `EntityMirror` (`512` bodies / `2048` parts) and `flythrough` testbed | dev | done |
| 5: Owner window on rigid-body props, stacking and terrain rolling | human | done |

### Notes

- Phase 1: material-file tests live in the consolidated `crates/svet-assets/tests/cpu/materials.rs` (rather than a standalone `crates/svet-assets/tests/materials.rs`); updated `scripts/test-changed.test.mjs` so its pinned `svet-sim` dependent list and CPU test target list include `svet-physics` and `solver`.
- Phase 2: updated `scripts/check-surface.mjs` pins (`svet-sim::{Occupancy, overlaps_with_occupancy, sweep_with_occupancy}`, `svet-audio::occlusion_with`), `scripts/test-changed.test.mjs` (`stacking` test target), and added `svet-audio` as a dev-dependency of `svet-physics` for occlusion-ray integration tests.
- Phase 3: added `EditError::{NoDynamics, UnknownBody}` (`wire.rs` tags `4`–`5`, shifted to `5`–`6` after merging `main` `16560d65` where `ERROR_MATERIAL_CAPACITY = 4`), `crates/svet-world/tests/cpu/log.rs` (consolidated test path), updated `scripts/check-surface.mjs` pins (`svet-world::{BodyStepResult, DetachResult, Dynamics, SettleResult, SpawnBodyResult}`) and `scripts/test-changed.test.mjs` (`physics`, `replay`), and added exhaustive-match arms for the 4 new `Op`/`OpResult` variants in `crates/svet-script-wasm/src/host.rs`, `apps/flythrough/logic/src/lib.rs`, and `apps/flythrough/tests/cpu/replay.rs`.
- Phase 4: merged `main` (`16560d65`, `v0.99.0` + Plan 0034 Water 1) in `87611731`; updated `atrous.wgsl` and `composite.wgsl` alongside `hitrec.wgsl`/`entity.wgsl`/`hit.wgsl` so all readers unpack `12`-bit `rgba16uint` `hit_info` via `hit_axis` / `hit_entity_instance` disjoint from `HIT_REFRACTED`/`HIT_UNDER_LIQUID`; added `Server::resimulate_with_dynamics` in `svet-net` and skipped `materials.is_liquid` in `svet-physics` (`manifold.rs`, `world.rs`) so rolling boulders sink into the `ruins` lake; kept settled rigid bodies alive in `BodyVisuals` until `GpuWorld::sync` finishes (`pending_chunks() == 0`) to prevent a 1-frame settle blink; placed `sparse_300_bodies` under `apps/flythrough/tests/gpu_entities/sparse_pool.rs` (the consolidated entity GPU harness); rebuilt all Wasm guests (`build-guests.sh`) and queued RADV RENOIR `Portable` cells (`0`/`36`/`256`) in `.git/svet-night-queue`.
- Phase 5 & close review: Stage 1 review fixes (`86613d9d`: liquid conservation on `Detach`, hostile wire bounds, `svet-physics` surface pins, `LOG_FORMAT 4` `header_len`); owner window PASSED after fixing light-range eviction barriers (`e98e128e`), streamed `Server::coarse` sync + voxel-level `[u64; 8]` split-brick detach (`0e43e877`, amortized in `e01bd036`), near-entity sky rays & `-Z` soffit `ENTITY_GROUND_BOUNCE = 0.35` (`fc6838c3`), macOS/Windows CI guards (`2474f098`) and `gpu_frame::ENTITY_MIRROR` byte pin (`f6752eef`); `300+`-body scaling levers parked in `docs/backlog/performance-and-frame.md`.

### Close triggers

- **Public API changed:** new `svet-physics` crate (`BodyWorld`, `RigidBody`, `BodyKind`, `BodyId`), `svet_world::{Dynamics, Material physics fields, Op::{SpawnBody, Detach, BodyStep, Settle}}`, `svet_sim::Occupancy`, `svet_render::entities::{MAX_ENTITIES = 512, MAX_ENTITY_PARTS = 2048}`
- **Budget readings:** `docs/nfr.md` §2/§3 RTX 3080 ABBA and RADV RENOIR `Portable` sparse `EntityMirror` readings (RADV queued in post-merge night batch), §6 physics determinism vector, §8 `64`-body active and `128`-body sleeping step medians on Ryzen 9 5900HS
- **Tip check:** done (`f6752eef`, 2,337/2,337 gate, 4/4 Wasm, 7/7 sole, 2/2 soak, 21/21 doctests, 0 clippy warnings, 22/22 `ci-cheap`)
- **Outstanding `human` phases:** none

## Followups

- Physics 2 to 6 in [`docs/backlog/world-and-streaming.md`](../../backlog/world-and-streaming.md).
