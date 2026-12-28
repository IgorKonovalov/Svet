# ADR-0137: Off-grid body carving uses wire op 13 and a WIT body raycast, routes crumbs to Tier 3 rubble and pages sleeping props in sidecar spill files

> **Status:** accepted 2026-12-27 (Plan 0195; Tier 3 GPU rendering in Plan 0196)
> **Date:** 2026-12-25
> **Related plan(s):** [Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md), [Plan 0196](../plans/done/0196-gpu-micro-rubble-litter-and-contact-events.md). **Extends:** [ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md), [ADR-0003](0003-sphere-residency-with-lod-ring-and-edit-persistence.md), [ADR-0007](0007-server-op-log-byte-channel-shared-and-owned-clients.md), [ADR-0010](0010-game-logic-as-a-component-behind-a-logic-trait.md).

## Context

[ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md) ([Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)) shipped fixed-point `svet-physics` rigid bodies with `BodyKind::Prop` (permanent off-grid objects) and `BodyKind::Debris` (128-body LRU coalesced via `Op::Settle`), but left four operational seams open for Physics Slice 2:

- **Aiming and carving off-grid bodies across Wasm `Logic`:** `Host::raycast` (`logic.wit`) queries `svet-world` bricks only, so player digging passes straight through fallen logs, crates and detached masonry `Prop`s, and Wasm game logic cannot tell whether a tool ray struck world terrain or a `BodyId`.
- **Crumb explosion vs `EntityMirror` slot limits:** Carving or impact-fracturing a `Prop` produces disconnected voxel islands. Spawning every 1–4 voxel corner chip as an authoritative `RigidBody` rapidly exhausts the `512`-body `EntityMirror` cap and wastes SAT broadphase/solver budget on sub-gameplay crumbs, whereas deleting crumbs silently violates material conservation.
- **Chunk leave on unedited terrain and `Full -> LodOnly` demotion:** `svet-world` does not depend on `svet-physics`, drops unedited terrain chunks on eviction without writing `.vxs` spill files, and removes `World::store` bricks on both full eviction and `Full -> LodOnly` demotion (`Streamer::full_residency_delta`). Any body left live in `BodyWorld` over a demoted or evicted chunk loses its collision floor, while embedding prop bytes inside `.vxs` would invert crate dependencies and miss unedited host chunks.

## Decision

We extend `svet-world`, `svet-physics`, `svet-net` and `svet-script-wasm` with four deterministic mechanisms:

1. **Targeted body carving (`Op::CarveBody`, wire kind `13`) and WIT body raycast:** `Op::CarveBody { body_id, shape, ragged_seed }` transforms a world-space `Shape` through the target body's inverse `Fixed3` + `Q30` pose into local body voxels, removes non-`INDESTRUCTIBLE` voxels (applying deterministic staggered boundary teeth when `ragged_seed != 0`), reports exact per-material `removed` counts, and splits disconnected 6-connected components into child bodies inheriting `v + w x r`. `Host` and `logic.wit` gain `raycast_body(origin, dir, max_dist)` returning the closest `BodyHit { body_id, t_fixed, local_voxel, normal, material }` so native and Wasm `Logic` compare world vs body hit distance cleanly.
2. **Crumb routing (`<= 4` solid voxels) and seeded impact-plane fracture:** During both `Op::CarveBody` component splitting and `Op::BodyStep` impact fracture (triggered when peak manifold `normal_impulse` exceeds `Material::strength` scaled by contact cross-section, bounded by a per-tick fracture cap), components with `> 4` solid voxels remain or spawn authoritative `RigidBody` instances, while components of `1..=4` voxels and fracture-seam voxels emit deterministic `RubbleBurst` records into a non-authoritative per-tick sink (`+0` wire bytes) for Tier 3 GPU micro-rubble ([ADR-0138](0138-post-upscale-instanced-wgsl-micro-rubble-over-a-sleeping-lru-ring-and-mirror-bitmasks.md)) alongside `ContactEvent` telemetry.
3. **Host-chunk sidecar paging (`.vxp`) on `Tier::Full` transitions:** Whenever a `ChunkCoord` leaves `Tier::Full` (`evicted` or `demoted`), sleeping `Debris` hosted in that chunk queues immediate `Op::Settle` before brick removal, while sleeping `Prop`s page out of `BodyWorld` into a `svet-physics` paged-prop table backed by `svet_world::persist::SpillIo` (`props_{x}_{y}_{z}.vxp`, `MAGIC = b"VXEPROP\0"`, `world_key` + FNV-1a trailer, written regardless of `chunk.is_edited()`) and page back into `BodyWorld` when the chunk re-enters `Tier::Full`.

## Consequences

### Positive
- Both native Rust and `wasmtime` guests aim, inspect and chop off-grid logs, doors, boulders and masonry blocks with exact per-material `EditResult`-parity counts and cross-OS replay hashes.
- Routing `<= 4`-voxel crumbs and fracture-seam chips to `RubbleBurst` preserves `100 %` visual voxel mass on screen while reserving all `512` `EntityMirror` slots for substantial multi-voxel bodies.
- Sidecar `.vxp` paging keeps `svet-world` free of `svet-physics` types, works on unedited procedural chunks, and prevents bodies from falling through `Full -> LodOnly` demoted floors.

### Negative
- Adds one WIT host import (`raycast-body`, requiring guest `.wasm` rebuild via `scripts/build-guests.sh`), wire op kind `13`, and exhaustive fuel-accounting arms in `svet-script-wasm`.
- Local-space carving on large `64^3` compound `Prop`s rebuilds greedy per-brick `LocalBox` lists and `Tensor3` inertia on touched bricks (`~40–120 us` CPU per carved body).

## Alternatives considered

### Alternative A: World-AABB `Op::CarveBodies { shape }` without `BodyId` or WIT `raycast-body`
Broadcast every world `EditShape` to all overlapping bodies inside its AABB so `logic.wit` stays unchanged. Rejected because game logic cannot aim a tool ray that stops on an off-grid shield, door or log in mid-air, cannot query what `BodyId` or material the player is pointing at, and accidentally carves bystander props behind the intended hit.

### Alternative B: Spawn 1–4 voxel slivers as authoritative `BodyKind::Debris` rigid bodies
Keep every single-voxel fracture splinter in `BodyWorld` until the `128`-body sleeping LRU bakes it via `Op::Settle`. Rejected because a single masonry breach easily sheds dozens of 1–2 voxel chips, causing immediate `EntityMirror` churn, solver narrowphase spikes and premature `Op::Settle` welding of larger foreground boulders.

### Alternative C: Embed sleeping `Prop` records inside `svet-world`'s `.vxs` chunk spill files
Extend `SPILL_VERSION` in `crates/svet-world/src/persist.rs` with an opaque byte blob for `svet-physics`. Rejected because `Streamer::persist` skips unedited procedural chunks (`!chunk.is_edited()`), forcing full `64^3` terrain brick spills just to save one resting crate, and blurs ownership between `svet-world` brick storage and `svet-physics` body state.

## Outcome

Accepted 2026-12-27 at [Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md) Phase 5 (Tier 3 GPU micro-rubble rendering in [Plan 0196](../plans/done/0196-gpu-micro-rubble-litter-and-contact-events.md)):

- `BodyHit` is defined in `svet_world::log` and re-exported at `svet_physics::BodyHit` so `svet-net` and `svet-script-wasm` share the type without introducing a `svet-world -> svet-physics` dependency or root-name collision (`scripts/check-surface.mjs`).
- `BodyShape` and `RigidBody` cache `pub(crate)` `fracture_strength` and `cross_section_voxels` for `O(1)` per-manifold stress evaluation; single-pass exact integer parallel-axis `BodyShape` construction, 1-voxel `AIR`-apron dense BFS, and direct FNV-1a row hashing in `Prefab::id()` hold Ryzen 9 5900HS exclusive-lock medians at `carve_body_16_split = 146.87 us` (`< 150 us`), `fracture_16_impact = 194.58 us` (`< 250 us`), `raycast_body_128_sleeping = 2.35 us` (`< 15 us`), and `step_64_active_colliding = 1.344 ms` (`<= 1.50 ms`).
