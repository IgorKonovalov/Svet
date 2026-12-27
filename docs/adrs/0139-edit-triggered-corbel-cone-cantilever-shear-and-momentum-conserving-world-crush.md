# ADR-0139: Structural failure uses an edit-triggered 45-degree corbel-cone cantilever shear check and momentum-conserving world crushing

> **Status:** proposed
> **Date:** 2026-12-25
> **Related plan(s):** [Plan 0197](../plans/0197-structural-cantilever-shear-and-cascading-world-crush.md), [Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md), [Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md), [Plan 0196](../plans/0196-gpu-micro-rubble-litter-and-contact-events.md). **Extends:** [ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md), [ADR-0008](0008-collapse-as-capped-support-flood-and-rigid-vertical-drop.md), [ADR-0016](0016-a-falling-region-crushes-the-sub-threshold-voxels-in-its-path.md).

## Context

[ADR-0008](0008-collapse-as-capped-support-flood-and-rigid-vertical-drop.md) (`find_unsupported`) detects collapse strictly via boolean 6-connectivity on the `0.8 m` `CoarseGrid` (with a bit-parallel voxel-disconnection fallback in `SupportSettings::find_unsupported_or_disconnected_with_stats`). Two prominent physical failure modes in voxel destruction cannot happen under pure connectivity and infinite-strength terrain contacts:

- **Sideways-connected cantilevers and partial felling hinges:** Blowing out the base pier of a stone tower that remains linked sideways to a cliff castle by an elevated bridge leaves the entire tower floating in mid-air because a 6-connected path still reaches bedrock across the bridge. Similarly, chopping a felling wedge two-thirds through a tree trunk leaves a thin wood hinge that holds a `25 m` crown upright indefinitely. Yet naive global or vertical-only load checks treat legitimate masonry arches, Gothic rib vaults, flying buttresses and canyon sea-arches as unsupported overhangs and collapse generated worlds spontaneously at spawn.
- **Falling rigid bodies stopped cold by thin static roofs (`inv_mass = 0`):** In [ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md) Slice 1, static `svet-world` colliders have `inv_mass = 0` and unbounded strength, so a `500`-ton toppling stone tower comes to a complete halt upon touching a `2`-voxel wooden market roof or a lower footbridge instead of smashing through it and triggering secondary collapse.

## Decision

We add two deterministic integer structural-failure mechanisms across `svet-world`, `svet-physics` and `svet-net` without adding new wire op kinds or background global sweeps:

1. **Edit-triggered `45 deg`-corbel-cone cantilever shear, fringe-cell sweep and toppling hinge impulse (`svet_world::{support,stress}`, `DigLogic`):** Structural stress runs **only** when seeded by edited `CellCoord`s (never as an unedited world-load pass), bounded to `SupportSettings::max_region` cells. From grounded anchors (`INDESTRUCTIBLE`, extent boundaries, unknown chunks, or vertically grounded foundations), a multi-source integer shortest-lever-arm pass expands upward and within a `45 deg` compressive corbel/arch cone (`dz == +1` with `|dx| + |dy| <= 1`) at **zero** tensile lever arm, so two-pier arches, rib vaults and flying buttresses carry compressive load without bending penalty. Cells outside any `45 deg` compressive cone accumulate horizontal cantilever lever arm `L_h` and route subtree dead weight `W = sum(solid * density)` and bending moment `M = sum(W * L_h)` back across bottleneck necks (evaluating exact voxel cross-sections `sum(voxels * strength)` on partial bricks `0 < solid < 512` for tree felling hinges). Both `find_unsupported` and `find_overstressed` keep `solid_min = 64` for load-bearing support paths, **then sweep into `cells` every 6-connected non-empty fringe cell (`1 <= solid < solid_min`) that lacks its own path to a supported load-bearing cell**, so outer leaf twigs, bark edges and thin spire pinnacles detach whole with the body instead of floating behind as Swiss-cheese crumbs. When `W` or `M` exceeds a neck's shear/bending capacity (or a trunk/spire base is fully severed), `Logic` applies any `Op::Edit(seam)` followed by `Op::Detach` (partitioning oversized crowns/spires into bounded rigid chunks rather than falling back to vertical drop) with a deterministic lateral hinge/eccentricity toppling `ang_vel` so felled trees and towers keep their rigid form and fall over sideways.
2. **Momentum-conserving `RigidBody`-into-world impact crushing (`svet-physics` `Dynamics::body_step`):** When an awake `RigidBody`'s world-contact `normal_impulse` (`body_a == None`) exceeds the struck static voxel's `Material::strength` scaled by contact area (`!INDESTRUCTIBLE`, capped at `MAX_CRUSHES_PER_TICK = 4`), `Dynamics::body_step` carves a ragged impact crater in `WorldWriter`, refunds the excess post-fracture impulse `(J_stop - J_break)` back onto the falling body's linear/angular velocity so heavy towers plow through weak roofs while losing realistic momentum, emits `RubbleBurst`s for crushed voxels ([ADR-0138](0138-post-upscale-instanced-wgsl-micro-rubble-over-a-sleeping-lru-ring-and-mirror-bitmasks.md)), and populates `crushed`, `touched` and `aabb` on `BodyStepResult` (`OpResult::edit_result()`) so `Server::coarse` updates automatically and `Logic` runs `collapse` on `step.aabb` for cascading secondary demolition.

## Consequences

### Positive
- Delivers sideways-bridge abutment snapping, tipping voxel-clean tree felling notches (zero lifted `0.8 m` ground bricks), and multi-tier falling-tower town/bridge obliteration (`100 %` `i64`/`i128` deterministic across native and Wasm) with `+0` new wire op kinds.
- Restricting evaluation to edit-seeded neighbourhoods and exempting `45 deg` compressive corbel cones guarantees `0` spontaneous collapses on untouched Gothic vaults (`apps/castle`, `apps/notre-dame`), canyon arches (`apps/ruins`) and sea stacks (`apps/atoll`), within `< 1.0 ms` CPU per edit.
- Reporting world-crush edits through `BodyStepResult::edit_result()` keeps `CoarseGrid`, `WalkableMap`, `Streamer::note_edits`, `BakeQueue` light invalidation and `OwnedClient` desync checks consistent with zero special-case lines in `crates/svet-net/src/server.rs`.

### Negative
- **Approximate truss/arch statics:** A `45 deg` compressive corbel cone is an integer geometric envelope, not a continuous 3D finite-element thrust-line solver; very flat low-rise masonry arches shallower than `45 deg` rely on residual tensile `Material::strength` across their span.
- **Extended `BodyStepResult` wire payload when crushes occur:** Adds `1` flag/count byte (`+0..3 B` on ordinary non-crushing ticks) plus `(crushed, touched, aabb)` lists on ticks where a falling body crushes static world bricks.

## Alternatives considered

### Alternative A: Global iterative 3D finite-element / mass-spring equilibrium solver over resident chunks
Solve continuous compressive/tensile force balance across every resident brick on background or server ticks. Rejected because global stiffness iterations either drift in floating point, exceed `docs/nfr.md` §4/§8's `< 1.5 ms` tick budget on large castles, and routinely collapse authored arches, overhangs and tree crowns at chunk load before any player edit occurs.

### Alternative B: Vertical-column-only support without a `45 deg` compressive corbel cone
Treat every cell without a solid cell directly beneath it (`dz == -1`) as a pure tensile cantilever. Rejected because Gothic rib vaults, flying buttresses, arched doorways, natural canyon bridges and wide broadleaf boughs accumulate artificial cantilever moments and snap under trivial nearby edits.

### Alternative C: Infinite-strength static terrain (`inv_mass = 0`) with damage handled solely by game-script raycasts
Keep `BodyWorld` world contacts unbreakable and let game logic poll body velocities to issue manual `Op::Edit` spheres. Rejected because by the time `Op::BodyStep` returns to `Logic`, the `inv_mass = 0` solver has already brought the falling tower's downward velocity to zero (or bounced it upward), destroying the physical plow-through trajectory and energy transfer.
