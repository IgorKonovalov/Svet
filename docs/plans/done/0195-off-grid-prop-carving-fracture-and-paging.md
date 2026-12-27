# 0195: Off-grid prop carving, fracture and paging

> **Status:** done 2026-12-27 (wire kind 13 body carving, WIT raycast-body, seeded fracture & .vxp prop paging met all budgets)
> **Created:** 2026-12-25
> **Milestone:** M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0137 (accepted), ADR-0127, ADR-0003, ADR-0007, ADR-0010
> **Runs:** Headless CPU Physics lane after Plans 0172 and 0191, parallel to GPU Look plans and modularised beside Plan 0184

## TL;DR

Build Physics Slice 2a across `svet-world`, `svet-physics`, `svet-net` and `svet-script-wasm` ([ADR-0137](../../adrs/0137-off-grid-body-carving-wit-body-raycast-seeded-fracture-and-sidecar-prop-paging.md)): carve off-grid `RigidBody` instances in local space via wire op `13` (`Op::CarveBody`) and a WIT `Host::raycast_body` query so native and Wasm digging chops fallen logs and masonry `Prop`s cleanly into child bodies, fracture over-stressed bodies on high-impulse collisions using `Material::strength` while routing `<= 4`-voxel crumbs and seam chips into non-authoritative `RubbleBurst` and `ContactEvent` sinks (`+0` wire bytes), and page sleeping `Prop`s to `.vxp` sidecar spill files whenever host chunks leave `Tier::Full` (`+0` knobs).

## Context & decision

After [Plan 0172](0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) and [Plan 0191](0191-prefab-bit-planes-physics-scaling-and-replay-safety.md), off-grid `Prop`s and `Debris` collide and sleep at `O(active)` cost, yet player digging rays pass right through them, high-speed masonry drops bounce intact regardless of `Material::strength`, and chunk eviction or `Full -> LodOnly` demotion neither pages sleeping `Prop`s on unedited terrain nor settles evicted `Debris`. Per [ADR-0137](../../adrs/0137-off-grid-body-carving-wit-body-raycast-seeded-fracture-and-sidecar-prop-paging.md), we add `Op::CarveBody` (wire kind `13`), `Host::raycast_body` (`logic.wit`), deterministic seeded impact-plane fracture routing `<= 4`-voxel slivers to `RubbleBurst`s, and `SpillIo`-backed `.vxp` sidecar paging on `Tier::Full` transitions.

```mermaid
flowchart LR
  subgraph logic["flythrough-logic (native / Wasm)"]
    RAY["host.raycast vs host.raycast_body"]
    OP["Op::CarveBody (kind 13)\n& Op::BodyStep (kind 9)"]
  end
  subgraph physics["svet-physics (i64/i128 deterministic)"]
    CARVE["carve.rs: inverse pose carve,\n6-connected split, >4 vox children"]
    FRAC["fracture.rs: impulse > strength*area\nstaggered plane split"]
    PAGE["paging.rs: Tier::Full leave/enter\n.vxp SpillIo sidecar + Debris Settle"]
    SINK["RubbleBurst + ContactEvent sinks\n(<=4 vox crumbs & seam, +0 wire B)"]
  end
  RAY --> OP
  OP --> CARVE
  OP --> FRAC
  CARVE --> SINK
  FRAC --> SINK
```

## Implementation phases

### Phase 1: Walking skeleton — wire kind `13` `Op::CarveBody`, 6-connected body splitting and crumb routing
- **Owner skill:** dev
- **What:** Add `Op::CarveBody { body_id, shape, ragged_seed }` (wire kind `13`, `CarveBodyResult`) in `svet-world`, implement inverse-pose local voxel carving, 6-connected component splitting (`> 4` voxels -> child bodies inheriting `v + w x r`; `1..=4` voxels -> `RubbleBurst` sink) in `crates/svet-physics/src/carve.rs`, and add `svet-script-wasm` `WorkRates` fuel arms.
- **Files touched:** `crates/svet-world/src/{dynamics,log,wire}.rs`, `crates/svet-world/tests/cpu/log.rs`, `crates/svet-physics/src/{lib,carve,dynamics,world}.rs`, `crates/svet-physics/tests/carve.rs`, `crates/svet-script-wasm/src/host.rs`, `scripts/surface/{svet-world,svet-physics}.txt`
- **Done when:** `check-determinism.mjs`, `check-surface.mjs` and `check-file-size.mjs` (`< 1,200` lines) exit `0`; wire round-trip tests (`< 1 s`) pin `Op::CarveBody` and `CarveBodyResult` bytes and reject unknown `BodyId` with `EditError::UnknownBody`; in `crates/svet-physics/tests/carve.rs` (`< 2 s`), carving the middle out of a `30 x 6 x 6` rotated (`35 deg` `Q30`) wooden `Prop` beam removes the exact world-space capsule voxels, preserves `INDESTRUCTIBLE` voxels, splits the two `> 4`-voxel ends into waking `Prop` bodies whose summed `(removed + child_a + child_b + burst_crumbs)` per-material counts equal the original beam `100 %`, routes a `3`-voxel corner chip strictly into `drain_rubble_bursts` (`+0` bodies spawned), and sets `sleep_dirty = true` while waking resting riders.

### Phase 2: Seeded impact-plane fracture (`Material::strength`) and `ContactEvent` telemetry
- **Owner skill:** dev
- **What:** Add deterministic impact fracture in `crates/svet-physics/src/fracture.rs` (`BodyWorld::step` splits brittle bodies along a seeded staggered-tooth plane through the contact point when peak `normal_impulse` exceeds `Material::strength` scaled by contact cross-section, capped per tick) and emit non-authoritative `ContactEvent` impact/slide records (`drain_contact_events`).
- **Files touched:** `crates/svet-physics/src/{lib,fracture,world}.rs`, `crates/svet-physics/tests/fracture.rs`, `scripts/surface/svet-physics.txt`
- **Done when:** In `crates/svet-physics/tests/fracture.rs` (`< 3 s`), dropping a brittle `12^3` masonry block (`strength = 250`, ashlar shell over rubble core) from `8 m` onto bedrock fractures on impact into `2..=4` waking `Debris` bodies plus seam/crumb `RubbleBurst`s conserving `100 %` of original per-material voxels, whereas an identical drop of tough oak (`strength = 2_400`) or a gentle `0.5 m` masonry drop stays intact (`0` fractures); per-tick fracture cap prevents same-tick runaway recursion; `drain_contact_events` reports impact/slide impulses outside `state_hash()`; and two `OwnedClient` replays produce bit-identical `state_hash()`.

### Phase 3: `.vxp` sidecar prop paging on `Tier::Full` leave/enter, WIT `raycast-body` and `flythrough` digging
- **Owner skill:** dev
- **What:** Implement `crates/svet-physics/src/paging.rs` (`.vxp` `SpillIo` paging for sleeping `Prop`s and `pending_settle` evacuation for `Debris` when host chunks leave `Tier::Full`, restoring on `entered_full`), add `BodyWorld::raycast` + `Host::raycast_body` (`logic.wit` + `scripts/build-guests.sh`), wire unified world-vs-prop digging in `flythrough`, and extend `svet-dst`.
- **Files touched:** `crates/svet-physics/src/{lib,paging,raycast,world}.rs`, `crates/svet-physics/tests/paging.rs`, `crates/svet-net/src/{logic,server,world_host}.rs`, `crates/svet-script-wasm/{wit/logic.wit,src/host.rs}`, `apps/flythrough/logic/src/lib.rs`, `apps/flythrough/src/{edits,entities/bodies,run/}.rs`, `crates/svet-dst/src/{world_steps,invariants}.rs`, `crates/svet-dst/tests/physics.rs`, `scripts/surface/{svet-physics,svet-net}.txt`
- **Done when:** `crates/svet-net/src/server.rs` stays `< 1,200` lines (`check-file-size.mjs` clean); in `crates/svet-physics/tests/paging.rs` (`< 2 s`), a sleeping `Prop` on an **unedited** chunk pages out to `props_{x}_{y}_{z}.vxp` on both full eviction and `Full -> LodOnly` demotion (`0` bodies in `BodyWorld`, `PropProxy` cleared), survives RAM drop, and restores with bit-identical `Fixed3` + `Q30` pose and carved `Prefab` on chunk reload while sleeping `Debris` settles cleanly beforehand; native vs Wasm `equality.rs` (`cargo test -p svet-script-wasm`) passes unified world-vs-body raycast + `Op::CarveBody` parity; and `crates/svet-dst/tests/physics.rs` (`< 4 s`) passes `8` seeded carve/fracture/step scenarios with `0` `Desync` or voxel-loss errors.

### Phase 4: Owner Linux window chopping off-grid logs, fracturing castle masonry and testing prop paging
- **Owner skill:** human
- **What:** Run `flythrough` on Linux across `--source outdoor --castle` and `--source ruins`, detach and chop off-grid tree logs and masonry blocks in half (exposing interior layers when paired with Plan 0194), hurl/drop masonry off castle towers to judge impact fracture, and fly `200 m` away and back to verify paged `Prop`s persist.
- **Files touched:** `docs/plans/logs/0195.md`
- **Done when:** The owner confirms aiming and carving off-grid `Prop`s feels seamless alongside terrain digging, chopped logs/beams split cleanly at the cut, dropped masonry blocks shatter convincingly on hard impacts without lag spikes while tough wood/low drops hold together, and sleeping `Prop`s remain intact after flying out of residency and returning in `docs/plans/logs/0195.md`.

### Phase 5: Tuning, replay vector pins and NFR §4, §6 and §8 readings
- **Owner skill:** dev
- **What:** Apply Phase 4 `strength`/fracture-threshold tuning, accept `ADR-0137`, pin cross-platform replay vectors in `crates/svet-physics/tests/replay.rs` and `crates/svet-dst/tests/physics.rs`, and record Ryzen 9 5900HS `step`, `carve_body` and `fracture` CPU benchmarks in `docs/nfr.md` and `docs/nfr/{04-edits,08-collision-and-coarse-grids}.md`.
- **Files touched:** `docs/adrs/0137-off-grid-body-carving-wit-body-raycast-seeded-fracture-and-sidecar-prop-paging.md`, `docs/adrs/README.md`, `crates/svet-physics/{benches/step.rs,tests/replay.rs}`, `crates/svet-dst/tests/physics.rs`, `docs/nfr.md`, `docs/nfr/{04-edits,08-collision-and-coarse-grids}.md`, `docs/plans/logs/0195.md`
- **Done when:** Workspace gate, `cargo test -p svet-script-wasm` and `ci-cheap.mjs` (`22/22`) exit `0`; `cargo bench -p svet-physics --bench step` under exclusive perf lock on Ryzen 9 5900HS holds `64` active colliding bodies `<= 1.50 ms` median (`+0 %` non-fracturing regression), single `16^3` `carve_body` split `< 150 us`, and single `16^3` impact fracture `< 250 us`.

## Data shapes

```rust
// illustrative: crates/svet-world/src/log.rs (wire op kind 13; trait Dynamics in log.rs)
Op::CarveBody {
    body_id: u32,
    shape: Shape,
    ragged_seed: u32, // 0 = smooth shape, >0 = deterministic staggered boundary teeth
}
pub struct CarveBodyResult {
    pub body_id: u32,
    pub removed: Vec<(MaterialId, u32)>,
    pub spawned: Vec<u32>,               // child BodyIds (>4 solid voxels; empty if unsplit/destroyed)
    pub survived: bool,                  // false if target shrunk to <=4 voxels (routed to rubble)
    pub world_aabb: ([i32; 3], [i32; 3]),
}

// illustrative: crates/svet-physics/src/{fracture,carve}.rs (client-only sinks, +0 wire bytes)
pub struct RubbleBurst {
    pub pos: Fixed3,          // world spawn center (1/256 voxel)
    pub base_vel: Fixed3,     // inherited v + w x r + outward ejecta impulse
    pub radius_fixed: i32,    // spawn spread radius
    pub full_voxel: bool,     // false = 5 cm tool-carve chips, true = 10 cm fracture bricks
    pub seed: u32,
    pub counts: Vec<(MaterialId, u32)>, // exact conserved voxel/chip counts per material
}
pub struct ContactEvent {
    pub pos: Fixed3,
    pub normal_impulse: i64,
    pub tangent_speed: i32,
    pub mat_a: MaterialId,
    pub mat_b: MaterialId,
    pub fractured: bool,
}
```

## Budgets

- **`docs/nfr.md` §8 Collision/physics (`64` active bodies `<= 1.5 ms`, `128` sleeping `< 20 us`):** Fracture check scans only active manifolds from the current tick (`O(contacts_solved)` integer multiply/compare) and triggers at most `MAX_FRACTURES_PER_TICK = 4`, keeping non-fracturing `64`-body step within `1.25–1.50 ms` and sleeping bodies at `< 10 us` on Ryzen 9 5900HS.
- **`docs/nfr.md` §4 Edits & Wasm boundary:** `Op::CarveBody` wire encoding `<= 56 B`; single `16^3` body carve + component BFS `< 150 us` CPU; `Host::raycast_body` over `128` sleeping `Prop`s `< 15 us` via `BodyWorld` AABB broadphase.
- **`docs/nfr.md` §3 Memory:** Paged `.vxp` sidecars reuse bit-plane `Prefab` encoding ([Plan 0191](0191-prefab-bit-planes-physics-scaling-and-replay-safety.md)) and cap in-RAM paged props before spilling through `SpillIo`.

## Risks & open questions

- **`crates/svet-net/src/server.rs` (`1,189/1,200` lines) and `crates/svet-physics/src/manifold.rs` (`1,123/1,200` lines):** Do not add lines to `manifold.rs`, and extract `Server` host/paging helpers into `crates/svet-net/src/world_host.rs` (or a `server/` submodule) in Phase 3 so every file stays comfortably below `1,200` lines.
- **Clean merge with open [Plan 0184](0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md):** Keep carving, fracture, raycast and paging in dedicated `carve.rs`, `fracture.rs`, `raycast.rs` and `paging.rs` modules with 1-line delegation hooks in `world.rs` / `dynamics.rs` so `0184`'s `hydro.rs` merges without conflict.
- **Same-tick fracture cascade:** A heavy slab landing on multiple corners could exceed threshold across child fragments repeatedly; stamp newly fractured child bodies with a `4`-tick fracture cooldown and cap total fractures to `4` per `BodyWorld::step`.

## What this plan does NOT do

- **Sub-voxel (`5 cm` / `2.5 cm` `detail: 2 | 4`) authoring on off-grid `Prop`s:** Tracked separately in `docs/backlog/world-and-streaming.md` until `.vox` prop assets author multi-grain physical props.
- **Static world overhang tensile/shear load collapse (bridges/cantilevers failing under gravity or falling-debris overload):** Remains Physics Slice 3 in `docs/backlog/world-and-streaming.md`.
- **GPU rendering of `RubbleBurst` chips or `svet-audio` foley synthesis from `ContactEvent`:** `0195` populates and tests the deterministic-source `RubbleBurst` and `ContactEvent` buffers; [Plan 0196](../0196-gpu-micro-rubble-litter-and-contact-events.md) renders the GPU micro-rubble piles.

## What this removes

- Removes the world-only blind spot in `flythrough-logic` digging (where tool rays passed straight through off-grid `RigidBody` props without hitting or carving them).

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-27 | architect | 1 | Bumped `Op::CarveBody` from wire kind `12` to `13` after Plan 0194 claimed kind `12` for `OP_EDIT_RAGGED`. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — wire kind `13` `Op::CarveBody`, 6-connected body splitting and crumb routing | dev | done (surface pins in `scripts/check-surface.mjs`; `wire/body.rs` extracted) |
| 2: Seeded impact-plane fracture (`Material::strength`) and `ContactEvent` telemetry | dev | done (`fracture_strength` & `cross_section_voxels` cached `pub(crate)` in `shape`/`solver`) |
| 3: `.vxp` sidecar prop paging on `Tier::Full` leave/enter, WIT `raycast-body` and `flythrough` digging | dev | done (`server/tick_host.rs` & `world_steps/physics.rs` extracted; `structure_tests.rs` prop drop moved off `y=8` dig line) |
| 4: Owner Linux window chopping off-grid logs, fracturing castle masonry and testing prop paging | human | done (2026-12-27, `live/session3.sh` Runs 8 & 9; off-grid prop carving, impact fracture & paging approved; initial tree-felling detach & split-brick anchor rework tracked in Plan 0197 Phase 5) |
| 5: Tuning, replay vector pins and NFR §4, §6 and §8 readings | dev | done (hot-path tuning in `svet-world/src/prefab{,/packed}.rs` & `svet-physics/src/{shape,carve,fracture}.rs`, 100 % bit-identical hashes) |

### Notes

- Surface pins live in `scripts/check-surface.mjs` (`--write-pins`); updated for `svet-world::CarveBodyResult` and `svet-physics::{BodyHit, ContactEvent, PagedProps, RubbleBurst}` (`BodyHit` defined in `svet_world::log` and re-exported at `svet_physics` root to keep root surfaces disjoint).
- Extracted `crates/svet-world/src/wire/body.rs` (`wire.rs` = `939` lines), `crates/svet-net/src/server/tick_host.rs` (`server.rs` = `1,053` lines) and `crates/svet-dst/src/world_steps/physics.rs` (`world_steps.rs` = `1,115` lines); added `0` lines to `manifold.rs` and `hydro.rs`.
- `apps/flythrough/src/run/structure_tests.rs`: moved `DropProp` origin from `[12, 12, 16]` to `[12, 48, 16]` (away from the test's `y = 8` floor dig line) now that unified `raycast_body` hits off-grid crates instead of passing through them; all assertions unchanged.
- Phase 5 hot-path tuning (`svet-world/src/{hash,prefab,prefab/packed}.rs`, `svet-physics/src/{shape,carve,fracture}.rs`, no public API changes, 100 % bit-identical hashes): cut `carve_body_16_split` `280.20 -> 146.87 us` (`< 150 us`) and `fracture_16_impact` `337.58 -> 194.58 us` (`< 250 us`) on Ryzen 9 5900HS; `raycast_body_128_sleeping = 2.35 us` (`< 15 us`), `step_64_active_colliding = 1.344 ms` (`<= 1.50 ms`).

### Close triggers

- **Public API changed:** `svet_world::{Op::CarveBody, OpResult::CarveBody, CarveBodyResult, Dynamics::carve_body}`, `svet_physics::{BodyHit, ContactEvent, RubbleBurst, PagedProps}` + `BodyWorld::{raycast, drain_rubble_bursts, drain_contact_events, page_out_chunk, page_in_chunk}`, `svet_net::Host::raycast_body` (`logic.wit`)
- **Budget readings:** `docs/nfr.md` §4 (`Op::CarveBody` wire `42 B <= 56 B`, `carve_body_16_split = 146.87 us < 150 us`, `raycast_body_128_sleeping = 2.35 us < 15 us`), §6 (`replay.rs` `0x119f_97e6_9ccc_43c8`, `svet-dst` `0x2045_3547_d755_304e`, native vs Wasm `32/32`), §8 (`step_64_active_colliding = 1.344 ms <= 1.50 ms`, `fracture_16_impact = 194.58 us < 250 us` on Ryzen 9 5900HS)
- **Tip check:** `scripts/lane.sh tip` exit `0` at `4432261d6` (`7/7` lavapipe sole gate tests + `22/22` `ci-cheap.mjs`; `scripts/lane.sh phase` `2106/2106` quick + clippy + doctests; `cargo test -p svet-script-wasm` `32/32`)
- **Outstanding `human` phases:** none (Phase 4 approved 2026-12-27)

## Followups

- [Plan 0196](../0196-gpu-micro-rubble-litter-and-contact-events.md) drains `RubbleBurst` into the `64K` GPU micro-rubble ring, and `svet-audio` can drain `ContactEvent` for material-pair impact/scrape foley (`docs/backlog/world-and-streaming.md`).
