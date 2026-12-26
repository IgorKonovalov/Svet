# 0192: Posed entity baked and stamped into world

> **Status:** done 2026-12-26 (posed entity bake_pose and sync-gated IntoAir world stamp landed)
> **Created:** 2026-12-25
> **Milestone:** M6 and M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0069, ADR-0014, ADR-0064, ADR-0067, ADR-0068, ADR-0127
> **Runs:** Entities / Stamping track, after Plans 0082, 0084 and 0085

## TL;DR

Resample any posed, scaled ([Plan 0082](0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md)) and variant-applied ([Plan 0085](0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md)) multi-part `svet-entity` model onto the authoritative world grid in deterministic integer arithmetic (`svet_entity::bake_pose`, [ADR-0069](../../adrs/0069-a-posed-entity-enters-the-world-as-a-baked-prefab-clipped-to-air-through-the-stamp-op.md)), and stamp the resulting `Prefab` into `svet-world` through `Op::Stamp` with [Plan 0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)'s `StampPolicy::IntoAir` (wire kind `11`) so a fallen creature or opened articulated prop becomes diggable, collidable, baked-lit world voxels with zero ongoing entity-trace cost and **`+0` knobs**.

## Context & decision

Split from [Plan 0085](0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) on `2026-12-25` (owner decision Q2). While [Plan 0172](0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)'s `Op::Settle` ([ADR-0127](../../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)) settles single-volume rigid debris bodies, multi-part articulated rigs (a 14-part spider corpse in its `death` pose, a scaled slime, or an opened hinged chest) need sub-voxel/coarse part composition and variant remaps resampled into one masked `Prefab`. Reusing [Plan 0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)'s `StampPolicy::IntoAir` eliminates a separate `Baked::clip_to_air` helper (owner answer 9a, `2026-12-15`).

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

- **`docs/nfr.md` §4 Edits & §3 Save size:** One-off server bake + `World::stamp` (`IntoAir`) target `< 5 ms` per posed 14-part spider on Ryzen 9 5900HS (compressed via [Plan 0191](0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) palette bit-planes in RAM); `+0 B` VRAM and `0.00 ms` entity-ray cost once stamped.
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
| 2: `IntoAir` world-stamp handoff, sync-gated despawn & replay | dev | done (same-crate deviations: touched `apps/flythrough/src/run/{keys,edit,frame_prepare,frame}.rs` for `Run` action/sync dispatch and extracted `entities/placed/tests.rs` + `toggles/actions.rs` under the 1,200-line file-size cap) |
| 3: Owner Linux window on `death` -> world stamp & digging | human | done (approved 2026-12-26: `"5 - all good"`) |

### Notes

- **Menu label vs `svet-inspect` alias (Phase 2):** `hud::menu::typed(KeyCode)` maps single unmodified keys (`'a'..='z'`, `'0'..='9'`, `' '`, `'-'`, enforced by `menu::every_menu_only_entry_is_reached_by_its_words`), so the `Group::Entities` menu label is `"entity into the world"` while `apps/flythrough/src/inspect/verbs.rs::entry_at` accepts `"entity: into the world"` as an alias resolving to the same entry.
- **Frozen `DisplayPose` across sync hold (Phase 2):** `StampingEntity` freezes the placed entity's exact `svet_render::DisplayPose` alongside its authoritative `Pose` and `variant`, preventing sub-ULP `between_into` vs `of_into` matrix drift (and spurious `entities_moved()` history resets) on deferred-sync hold frames.
- **Mode 4 review fix pass (Small #1–#3):** Guarded `retire_synced_stamps` on `self.hud.sync.0.unread_changes > 0` for sliced streamed change feeds (with unit test in `entities/stamp.rs`), added a negative-origin `Backing::Sparse` `Ok(Baked)` round-trip test in `svet-entity/tests/cpu/bake.rs`, and cited the `mod reading` reproduction command in `docs/plans/logs/0192.md`.

### Close triggers

- **Public API changed:** `svet_entity::{bake_pose, Baked, EntityBakeError, Coverage}`
- **Budget readings:** Ryzen 9 5900HS `--release` 14-part posed `dead` spider (`death` end tick `36`, `Coverage::Half`, `exclusive` lock): `bake_pose` `p50 = 1.988 ms` (`p95 = 2.053 ms`) + `IntoAir` `stamp` `p50 = 0.120 ms` (`p95 = 0.127 ms`) = **`2.110 ms` total p50** (`< 5.0 ms` target, `docs/nfr.md` §4); `3,798` solid voxels (`[53, 47, 34]`), **`9,096 B` RAM** (`Prefab::bytes()`), **`60,062 B` encoded wire/save** (`Prefab::encoded_len()`, `docs/nfr.md` §3)
- **Tip check:** tip check exit 0 at `be2e9ad3` (`6df2dc3f` pre-review; full lavapipe close gate `2486/2486` + `7/7` sole + `2/2` `gpu_bake_rule` soak + `22/22` `ci-cheap` after merging `main` `bdf26a52`)
- **Outstanding `human` phases:** none (Phase 3 approved 2026-12-26)

## Followups
