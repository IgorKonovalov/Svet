# ADR-0069: A posed entity enters the world as a baked prefab, clipped to air on the server, through the stamp op

> **Status:** accepted
> **Date:** 2026-12-26
> **Related plan(s):** [Plan 0192](../plans/done/0192-posed-entity-baked-and-stamped-into-world.md) (split from [Plan 0085](../plans/done/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md)); pairs with [ADR-0067](0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md) ([Plan 0084](../plans/done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)) and complements [ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md) (`Op::Settle` for single-volume rigid bodies)

## Context

The owner wants a dead entity to become part of the map (2026-11-16): diggable, collidable, lit
by the baked light, costing no entity slot and no entity trace, which ties in with the wish that
destructible structures are part of the map. An entity is a tree of rigid parts in arbitrary
Q14 rotations at a model voxel of 1, 1/2 or 1/4 of a world voxel (ADR-0050); the world is a
brick map on one grid whose only volume edit is `World::stamp` of a `Prefab` at a whole-voxel
origin in one of the 24 axis rotations (Plan 0008). So the entity has to be **resampled** onto
the world grid first, and that resampling runs on the server, where the hit test runs, so it
must be integer arithmetic that gives the same prefab on Linux and Windows.

Three facts shape how the result reaches the world. Every edit is an op in the log (ADR-0007):
a stamp op names its prefab by 64-bit content id, the server resolves the id in a registry the
application filled, and a save carries the content of every prefab the log names (ADR-0014). A
kind-2 stamp writes every masked voxel of its prefab whatever is there (`stamp.rs`), while
[ADR-0067](0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md)
adds `StampPolicy::IntoAir` on wire kind `11` ([Plan 0084](../plans/done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md))
so a logged stamp can write only cells that are air at apply time. And a rig-built part volume
writes air across its whole box when stamped (its empty cells are written `AIR`, not skipped),
so the resampled prefab must carry a mask of its own.

## Decision

`svet-entity` gains a pure, deterministic **bake** (`svet_entity::bake_pose`): given a model, a composed pose (respecting `Part.coarse` and [ADR-0064](0064-a-parts-scale-is-per-axis-in-its-own-frame-and-moves-its-childrens-pivots-not-their-shapes.md) per-part scale) and a [ADR-0068](0068-an-entitys-variants-are-recipes-in-its-model-a-volume-per-part-and-a-palette-per-variant-picked-per-instance.md) variant it
returns a `Prefab` on the world grid and its origin, with a mask set only where the posed
model is solid, built by integer sampling of each drawn part's chosen volume at the sub-centres
of every world voxel in the part's world box (one sample at detail 1, eight at 2, sixty-four
at 4; `Coverage::Half` default).
Overlapping parts resolve by part order, materials pass through the variant's remap, and a
hidden part bakes nothing. Instead of adding a second server-side air-clipping helper, the consumer registers the baked prefab (its content id), submits `Op::Stamp` at the bake's origin with `Rot::IDENTITY` and [ADR-0067](0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md)'s **`StampPolicy::IntoAir`** (wire kind `11`, [Plan 0084](../plans/done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)) so a corpse or opened chest lies on the floor instead of overwriting rock, and removes the entity in the same tick. (Single-volume rigid debris bodies use [ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)'s `Op::Settle`; `svet_entity::bake_pose` covers multi-part articulated `.rig` poses.)

## Consequences

### Positive
- Everything downstream exists: the op log, the save's prefab table, the chunk dirtying, the
  live bake of the light store, the coarse grid and the collision all see a stamp. A charred,
  emissive corpse lights its corner through the baked light at no list-light cost.
- The bake is a pure function of model, pose and variant, so it joins the fixed vectors
  (`docs/nfr.md` section 6) and a replayed log reproduces the corpse bit for bit.
- Stamping with `StampPolicy::IntoAir` (wire kind `11`, [ADR-0067](0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md) / [Plan 0084](../plans/done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)) keeps the world's authority over its rock without a separate server-side prefab-clipping pass: the op writes only cells that are air when applied (`EditResult::skipped` counts preserved solid cells), and deterministic log replay reaches the identical world state at apply time and writes the same cells.
- Any variant can be stamped, so a game can leave only a part behind (every other part hidden).

### Negative
- **Saves grow by a prefab per stamped entity.** Unlike an asset stamped many times, every
  corpse is its own content: the posed spider's box is tens of thousands of voxels, so each is
  tens of kilobytes in the save's prefab table (Plan 0192 reads the figure; see Outcome). A level with many corpses carries
  megabytes; the save's prefab table was built for a few assets.
- **A remote client must hold the prefab before the op arrives** (ADR-0014): until M9 ships
  prefab content over the channel, a stamped entity is a desync for an owned client that did
  not bake it. The shared client of solo play is unaffected.
- **The bake is a one-off cost on the server tick** (Plan 0192 reads it on the dev box; see Outcome). A consumer with many deaths in one tick spreads them.
- The resampled corpse is a stepped copy of the model: a tilted leg becomes a staircase, and a
  feature thinner than a world voxel survives or vanishes by the solid rule.
- The stamp's chunks reach the GPU through the mirror's sync, one frame or more after the
  entity leaves the authoritative set; holding the frozen render pose until those chunks sync avoids a handoff blink (Plan 0192 verifies it; see Outcome).

## Alternatives considered

### Alternative A: a new op kind carrying the model id, the pose and the variant
The server and every client re-bake at apply time; the op is about 450 B whatever the model's
size, and the save carries no corpse content. It lost for now because it needs a model registry
beside the prefab registry, a model table in the save header (parts, pivots, details, their
prefabs), a new wire kind in `svet-world`, `svet-net` and the host, and a bake on every peer. The
bake's determinism keeps this door open; the save-growth reading says when to walk through it
(M9, with the content channel).

### Alternative B: clip the baked `Prefab`'s mask against `&World` before a kind-2 `Overwrite` stamp
A server-side `Baked::clip_to_air(&World)` pass that clears mask bits wherever the world is non-air and logs an ordinary kind-2 `Overwrite` stamp. Considered before [ADR-0067](0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md) ([Plan 0084](../plans/done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)) introduced `StampPolicy::IntoAir` on wire kind `11`, it lost (owner answer 9a, 2026-12-15) because it duplicates `IntoAir`'s brick-row air check in a second helper, requires a pre-stamp world read outside the op apply path, and mints a distinct site-clipped `Prefab` content id whenever identical poses land on different terrain.

### Alternative C: stamp the bake as it is, overwriting rock
No clipping. The simplest. It lost because a corpse whose legs replace floor voxels changes the
floor's material under it, which a dig then removes as "shell", and because a stamp into a wall
would carve the wall's shape out of the corpse's box only where the mask is set, leaving the
corpse embedded.

### Alternative D: keep the dead entity as an entity
No bake, no op. It lost because the owner's ask is a corpse that is part of the map: diggable,
collidable, baked-lit, and free of the trace that every primary and shadow ray pays per entity
(Plan 0062 Phase 5's readings).

## Outcome

Accepted `2026-12-26` at [Plan 0192](../plans/done/0192-posed-entity-baked-and-stamped-into-world.md)'s close (`be2e9ad3`; owner Linux window approved `"5 - all good"`):

- **Public surface & pinned determinism:** Exported at crate root as `svet_entity::{bake_pose, Baked, Coverage, EntityBakeError}` so `check-surface.mjs` `SHARED_ALLOWED` stays empty against `svet_render::{bake, BakeError}`. Cross-platform integer vectors (`Coverage::Half` `0xede2_b5e7_79a2_01d5`, `Coverage::Any` `0xdb6b_03c0_dcc3_646e`) are pinned in `crates/svet-entity/tests/cpu/determinism.rs`, and `LogFile` round-trip replay reproduces the world hash bit-for-bit via wire kind `11` (`StampPolicy::IntoAir`).
- **Bake + `IntoAir` stamp cost (`docs/nfr.md` §4):** On Ryzen 9 5900HS (`--release`, exclusive perf lock, `be2e9ad3`), resampling and stamping a 14-part posed `dead` spider (`death` end tick `36`, `Coverage::Half`, `[53, 47, 34]`, `3,798` solid voxels across `155` uniform + `55` packed bricks; `2,927` written into air, `871` rock cells skipped) measures **`bake_pose` `p50 = 1.988 ms`** (`p95 = 2.053 ms`) + **`IntoAir` `stamp` `p50 = 0.120 ms`** (`p95 = 0.127 ms`) = **`2.110 ms` combined p50** (`p95 = 2.244 ms`, well under the `< 5.0 ms` target).
- **RAM & wire/save footprint (`docs/nfr.md` §3 & §4):** [Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) palette bit-planes compress the baked spider `Prefab` to **`9,096 B` (`8.88 KiB`) in RAM** (`Prefab::bytes()`), while `Prefab::encoded_len()` measures **`60,062 B` (`58.65 KiB`) wire/save** (`+0 B` VRAM and `0.00 ms` entity-ray cost once retired).
- **Zero-blink sync handoff:** Holding the stamped entity's frozen `svet_render::DisplayPose` and `variant` until `GpuWorld::sync` finishes uploading all touched chunks (`!mirror.is_pending(c)`, gated on `unread_changes == 0` across sliced streamed change feeds) eliminates 1-frame vanish, double-draw and sub-ULP matrix drift (`0` blink frames in `gpu_bake_rule::spider_corpse_golden` and in the Linux window).
