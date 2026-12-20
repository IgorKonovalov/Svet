# ADR-0123: Per-part leaf culling lifts MAX_PARTS to 32 and sockets pose child entities

> **Status:** accepted, 2026-12-20
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0163](../plans/done/0163-rigs-over-16-parts-and-entity-sockets.md)

## Context

Under ADR-0050, an entity model holds at most `MAX_PARTS = 16` rigid parts (`crates/svet-entity/src/model.rs:13`), while the GPU mirror pool supports up to `64` live entities and `512` total part instances (`9` instance-slot bits in `hit_info`). Every pixel ray entering an entity's root world AABB loops linearly over all parts of that entity in `entity.wgsl` (`entity_hit`), transforming the ray into each part's local grid without an intermediate per-part world-AABB skip.

An external evaluator's character and vehicle rigs (`GitHub issue #1`) require `24` independent parts now and up to `32` later, plus reusable equipment, clothing and vehicle sub-assemblies attached to animated parts with consistent transforms, ray picking and shadows. Simply doubling `MAX_PARTS` to `32` without culling doubles worst-case per-pixel ray-part tests inside every entity's root AABB, while merging attached equipment into the parent's part array would exhaust even a 32-part cap and force runtime model rebuilding whenever equipment changes.

## Decision

We scale complex and modular rigs through two orthogonal mechanisms within the existing `64`-entity, `512`-instance mirror budget:

- **Per-part world-AABB skip and `MAX_PARTS = 32`:** Each uploaded part instance (and CPU `ComposedPose` frame) carries its tight quantized world AABB (packed alongside `PartXform` with zero extra pool allocations). Both `svet_entity::EntitySet::raycast` and `entity.wgsl` test the ray against each part's world AABB before transforming into the part's local voxel grid, allowing `MAX_PARTS` to rise from `16` to `32` (widening hidden-part bitmasks from `u16` to `u32`) without regressing per-pixel trace cost on 14-part spiders or 24–32-part rigs.
- **Entity-to-part sockets across `EntitySet`:** Attached equipment or sub-models remain independent `EntityId`s in `EntitySet` (drawing from the existing `64`-entity and `512`-part budgets, with their own `.rig` clips and variants) linked by an optional `Socket { parent: EntityId, part: u8, local: PartPose }` resolved deterministically in fixed point (`1/256` voxel + `Q14` quaternion) in topological parent-first order during `EntitySet` pose composition.

## Consequences

### Positive
- Supports 24–32-part articulated characters and vehicles and modular equipment/clothing attachments with zero model re-uploads on equip/unequip, exact deterministic CPU `EntitySet::raycast` picking on socketed children, and consistent GPU shadows (`ADR-0117`).
- Per-part world-AABB rejection skips non-intersecting limbs before full matrix transformation and 3D grid DDA, keeping `gpu:hit` and `gpu:light` entity trace cost flat or faster on existing 14-part spider rigs.
- Preserves the `512`-instance `hit_info` packing (`9` bits) and `64`-entity cap with zero extra VRAM buffers.

### Negative
- `ComposedPose` and variant hidden masks widen from `16` to `32` entries (`u16` -> `u32`), slightly increasing stack size of a single `Pose` / `ComposedPose` on the CPU.
- Socket chains must be acyclic and depth-bounded (`<= 4`, checked on `set_socket` with `PoseError::SocketCycle`) and consume one of the `64` active entity slots per attached sub-model.

## Alternatives considered

### Alternative A: Bake socketed sub-models into one flattened `Model` at attach time
Merge parent and child `.rig` parts into a synthesized `Model` with `MAX_PARTS = 64`. Rejected because every equip/unequip would allocate and upload volumes in `EntityMirror`, cross the 32-part per-entity trace bound, and couple independent parent and child animation clip timelines.

### Alternative B: Build a GPU BVH over every entity's parts every frame
Construct an internal multi-level tree per entity on CPU or GPU each tick. Rejected because for `16..=32` rigid parts a flat loop with a tight world-AABB slab test per part uses sequential cache lines with zero tree-build or stack-traversal overhead.

## Outcome

- **2026-12-20 (Plan 0163 close):** Accepted. `EntityMirror` kept `INSTANCE_WORDS = 32` (`8,458,240 B`, `+0 B` VRAM) by packing each part's `size` into word `28` and its leaf-relative `u16` quantized world AABB into words `29..32`. `ComposedPose` stores `Vec<PartFrame>` rather than a fixed-size array, and variant hidden-part bitmasks (`u32`) wait for Plan 0085.
