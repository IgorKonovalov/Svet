# 0192: Posed entity baked and stamped into world

> **Status:** in-progress
> **Created:** 2026-12-25
> **Milestone:** M6 and M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0069 (proposed), ADR-0014, ADR-0064, ADR-0067, ADR-0068, ADR-0127
> **Runs:** Entities / Stamping track, after Plans 0082, 0084 and 0085

## TL;DR

Resample any posed, scaled ([Plan 0082](done/0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md)) and variant-applied ([Plan 0085](done/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md)) multi-part `svet-entity` model onto the authoritative world grid in deterministic integer arithmetic (`svet_entity::bake_pose`, [ADR-0069](../adrs/0069-a-posed-entity-enters-the-world-as-a-baked-prefab-clipped-to-air-through-the-stamp-op.md)), and stamp the resulting `Prefab` into `svet-world` through `Op::Stamp` with [Plan 0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)'s `StampPolicy::IntoAir` (wire kind `11`) so a fallen creature or opened articulated prop becomes diggable, collidable, baked-lit world voxels with zero ongoing entity-trace cost and **`+0` knobs**.

## Context & decision

Split from [Plan 0085](done/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) on `2026-12-25` (owner decision Q2). While [Plan 0172](done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)'s `Op::Settle` ([ADR-0127](../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)) settles single-volume rigid debris bodies, multi-part articulated rigs (a 14-part spider corpse in its `death` pose, a scaled slime, or an opened hinged chest) need sub-voxel/coarse part composition and variant remaps resampled into one masked `Prefab`. Reusing [Plan 0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)'s `StampPolicy::IntoAir` eliminates a separate `Baked::clip_to_air` helper (owner answer 9a, `2026-12-15`).

## Implementation phases

### Phase 1: Deterministic integer `svet_entity::bake_pose` (`svet-entity`)
- **Owner skill:** dev
- **What:** Implement deterministic integer `svet_entity::bake_pose(model, pose, variant, rule) -> Result<Baked, EntityBakeError>` in `crates/svet-entity/src/bake.rs`, resampling posed parts (`Part.coarse`, `PartPose::s`, `Variant` swaps/remaps/hidden, `<= 256^3` extent guard) onto a masked world `Prefab`.
- **Files touched:** `crates/svet-entity/src/{lib,bake}.rs`, `crates/svet-entity/tests/cpu/{bake,determinism}.rs`, `scripts/check-surface.mjs`
- **Done when:** `crates/svet-entity/tests/cpu/{bake,determinism}.rs` (`< 3 s`, `check-determinism.mjs` and `check-surface.mjs` clean) verify an axis-aligned `detail = 1` cube bakes to an identical `Prefab::id()`, `detail = 2` and `Part.coarse = 2` parts plus `PartPose::s` scales resample within `2 %` of an `f64` reference, hidden parts are omitted, remaps and ascending-part-index overlaps hold, `> 256` axis extents return `EntityBakeError::TooLarge`, and a tilted multi-part variant bake matches a pinned cross-platform `Prefab::id()` vector.

### Phase 2: `IntoAir` world-stamp handoff, sync-gated despawn and replay (`apps/flythrough`)
- **Owner skill:** dev
- **What:** Wire `entity: into the world` via menu and `svet-inspect` (`+0` CLI flags), registering the baked `Prefab`, stamping it with `Plan 0084`'s `StampPolicy::IntoAir` (wire kind `11`), and removing the entity on chunk sync without a 1-frame blink.
- **Files touched:** `apps/flythrough/src/{edits.rs,entities/,inspect/verbs.rs,toggles/,hud/}`, `apps/flythrough/tests/cpu/replay.rs`, `apps/flythrough/tests/gpu_bake_rule.rs`, `apps/flythrough/tests/golden/`, `docs/entities.md`, `docs/flythrough.md`, `docs/plans/logs/0192.md`
- **Done when:** `tests/cpu/replay.rs` (`< 2 s`) verifies baking a posed `dead` spider onto a solid floor stamps only air cells (`EditResult::skipped > 0`, rock untouched) and replays from `LogFile` to an identical world hash; `gpu_bake_rule` (`< 8 s` on lavapipe) verifies zero 1-frame vanish or double-draw across the entity-to-mirror sync handoff, world-hit distance parity (`!HIT_ENTITY`), subsequent sphere-carve diggability, and `spider_corpse_golden`; and release spider bake + stamp times and encoded `Prefab` bytes are logged in `docs/plans/logs/0192.md`.

### Phase 3: Owner Linux window on `death` -> world stamp, digging and baked light
- **Owner skill:** human
- **What:** Trigger `spider` `death` hold -> world stamp in `--source showcase` and `--source outdoor --castle` on Linux, dig and walk over the baked voxels, and confirm zero handoff blink.
- **Files touched:** `docs/plans/logs/0192.md`
- **Done when:** The owner confirms seamless entity-to-voxel handoff, natural stepped limb thickness (`Coverage::Half`), baked light settling, and live carving/walking over the stamped corpse in `docs/plans/logs/0192.md` (accepting `ADR-0069` and recording bake/stamp ms in `docs/nfr.md` §4 at close).

## Data shapes

```rust
// illustrative: crates/svet-entity/src/bake.rs
pub enum Coverage { Half, Any }
pub struct Baked { pub prefab: Prefab, pub origin: VoxelCoord }
pub fn bake_pose(model: &Model, pose: &Pose, variant: u8, rule: Coverage) -> Result<Baked, EntityBakeError>;
```

## Budgets

- **`docs/nfr.md` §4 Edits & §3 Save size:** One-off server bake + `World::stamp` (`IntoAir`) target `< 5 ms` per posed 14-part spider on Ryzen 9 5900HS (compressed via [Plan 0191](done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) palette bit-planes in RAM); `+0 B` VRAM and `0.00 ms` entity-ray cost once stamped.
- **`docs/nfr.md` §6 Determinism:** Pinned cross-platform `Prefab::id()` and `LogFile` replay hash.

## Risks & open questions

- **1-frame handoff blink before `GpuWorld::sync` uploads dirty chunks:** Phase 2 holds the entity instance alive until `GpuWorld::sync` commits the stamp's touched chunks (or hides it on the exact sync frame), verified frame-by-frame in `gpu_bake_rule`.

## What this plan does NOT do

- Reverse world-to-entity extraction or M9 network streaming of runtime-baked `Prefab` blobs to unshared remote `OwnedClient`s.

## What this removes

- Nothing removed (new `crates/svet-entity/src/bake.rs` module reusing `Plan 0084` `StampPolicy::IntoAir` with zero duplicate clipping helpers).

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-25 | orchestrator (taken on the recommendation) | 1 | Named root exports `svet_entity::{bake_pose, Baked, EntityBakeError, Coverage}` so `check-surface.mjs` `SHARED_ALLOWED` stays empty against `svet_render::{bake, BakeError}` |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Deterministic integer `svet_entity::bake_pose` (`svet-entity`) | dev | done (same-crate deviation: touched `crates/svet-entity/tests/cpu.rs` to wire `mod bake;`) |
| 2: `IntoAir` world-stamp handoff, sync-gated despawn & replay | dev | not started |
| 3: Owner Linux window on `death` -> world stamp & digging | human | not started |

### Notes

### Close triggers

- **Public API changed:** `svet_entity::{bake_pose, Baked, EntityBakeError, Coverage}`
- **Budget readings:** Ryzen 9 5900HS release 14-part spider `bake` + `IntoAir` `stamp` ms and encoded `Prefab` bytes (`docs/nfr.md` §4)
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 3

## Followups
