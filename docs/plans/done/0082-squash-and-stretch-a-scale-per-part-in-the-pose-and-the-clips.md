# 0082: Non-uniform per-axis entity part scale

> **Status:** done 2026-12-25 (per-axis PartPose::s fixed-point scale, DisplayPose affine columns, .rig scale keys and slime.rig shipped; +0 B EntityMirror, +0 knobs)
> **Created:** 2026-11-16
> **Milestone:** M6 in `docs/roadmap.md`
> **Related ADRs:** ADR-0064 (accepted), ADR-0050, ADR-0051, ADR-0078, ADR-0117, ADR-0123, ADR-0127
> **Runs:** Entities track, ahead of Plan 0192 (`svet_entity::bake`)

## TL;DR

Add deterministic fixed-point non-uniform scale `PartPose::s: [u16; 3]` (`SCALE_ONE = 256`, `64..=1024` = `0.25x..=4.0x`) per entity part ([ADR-0064](../../adrs/0064-a-parts-scale-is-per-axis-in-its-own-frame-and-moves-its-childrens-pivots-not-their-shapes.md)), scaling each part's voxel volume about its pivot (`Part.coarse` included), its children's pivot offsets, `ComposedPose::part_aabb_of`, and `Socket` attachment offsets without shearing child shapes or growing `128 B` GPU instances, and ship `slime.rig` (`bounce` and `idle` squash-and-stretch clips, `+0` knobs).

## Context & decision

Rigid-part rigs read stiff on soft creatures like slimes, chests or breathing monsters. Per [ADR-0064](../../adrs/0064-a-parts-scale-is-per-axis-in-its-own-frame-and-moves-its-childrens-pivots-not-their-shapes.md), a part's scale acts in its own frame before rotation and translates child/socket pivots without inheriting into child volumes, keeping every part's transform a rotation times a diagonal (`Part.coarse * s / (256 * detail)`), preserving exact integer slab raycasts and `INSTANCE_WORDS = 32` (`EntityMirror` pool bytes unchanged).

## Implementation phases

### Phase 1: Fixed-point `PartPose::s`, `Part.coarse` AABBs, sockets and CPU raycast (`svet-entity`)
- **Owner skill:** dev
- **What:** Add `PartPose::s: [u16; 3]` (`SCALE_ONE = 256`, `64..=1024`) and linear `Key::s` interpolation in `svet-entity`, scaling child pivot offsets, `ComposedPose::part_aabb_of` (with `Part.coarse`), `EntitySet` socket attachment offsets, and exact `raycast.rs` slab crossings.
- **Files touched:** `crates/svet-entity/src/{lib,pose,clip,set,raycast}.rs`, `crates/svet-entity/tests/cpu/{raycast,clip,determinism}.rs`
- **Done when:** `crates/svet-entity/tests/cpu/` (`< 2 s`) verifies `SCALE_ONE` leaves existing `determinism.rs` raycast and clip vectors bit-identical, proves exact scaled hit distances/normals on fine (`detail = 2`) and coarse (`coarse = 2`) parts, verifies child pivot and `Socket` offset scaling without child volume shear, asserts conservative `part_aabb_of` containment across rotated `[64, 1024]` scales, and pins two new scaled determinism vectors without `i128` overflow at domain corners.

### Phase 2: GPU `DisplayPose` affine columns, normals and sun shadows (`svet-render`)
- **Owner skill:** dev
- **What:** Fold `PartPose::s` and `Part.coarse` into `DisplayPose` affine columns in `svet-render` (`INSTANCE_WORDS = 32` and `EntityMirror::bytes()` unchanged), normalize transformed face normals in `entity.wgsl`, and scale `entity_shadow_scale` so squashed parts cast acne-free sun shadows.
- **Files touched:** `crates/svet-render/src/entities/{display,instances}.rs`, `crates/svet-render/src/shaders/entity.wgsl`, `crates/svet-render/tests/gpu_entities.rs`
- **Done when:** `crates/svet-render/tests/gpu_entities.rs` (`< 8 s` on lavapipe) asserts zero pixel diff at `SCALE_ONE`, `0` solid-hit mismatches over an `8 x 8` interior grid against `EntitySet::raycast` on tilted non-uniformly scaled parts, unit world normals (`|len - 1| < 1e-3`), acne-free `EntitySunShadow::{Hard, Soft}` (including frame `0` after `Frame::reset_history`), and `INSTANCE_MOVED` marking when only `s` changes.

### Phase 3: `.rig` `key ... scale` grammar and `slime.rig` (`svet-assets`, `apps/flythrough`)
- **Owner skill:** dev
- **What:** Parse `scale x y z` and uniform `scale u` on `.rig` `key` lines in `crates/svet-assets/src/rig/`, author `apps/flythrough/assets/entities/slime/` (`bounce` and `idle` clips), and update `docs/entities.md`.
- **Files touched:** `crates/svet-assets/src/rig/{mod,parse,build}.rs`, `crates/svet-assets/tests/cpu/rig.rs`, `apps/flythrough/assets/entities/slime/`, `apps/flythrough/tests/cpu/entities.rs`, `apps/flythrough/tests/gpu_entities.rs`, `apps/flythrough/tests/golden/`, `docs/entities.md`, `docs/plans/logs/0082.md`
- **Done when:** `crates/svet-assets/tests/cpu/rig.rs` (`< 2 s`) round-trips uniform and 3-axis `scale` keys and rejects non-`1/256` or out-of-range values with `line` diagnostics; `slime.rig` builds cleanly in `tests/cpu/entities.rs`; `slime_bounce_golden` passes on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe (`< 5 s`); and RTX 3080 1080p 64-slime `gpu:hit` / `gpu:light` readings are logged in `docs/plans/logs/0082.md` (`+0` knobs).

### Phase 4: Owner Linux window on `slime` bounce, eye pivots and sun shadows
- **Owner skill:** human
- **What:** Inspect `slime.rig` (`bounce` and `idle`) in `--source showcase --shot hall` and `--source outdoor` on Linux across `Floor` and `Rich`, judging squash-and-stretch volume feel, linear key interpolation, eye pivot inheritance, and entity sun shadows.
- **Files touched:** `docs/plans/logs/0082.md`
- **Done when:** The owner approves the squash-and-stretch motion, [ADR-0064](../../adrs/0064-a-parts-scale-is-per-axis-in-its-own-frame-and-moves-its-childrens-pivots-not-their-shapes.md) pivot-only child inheritance, and shadow cleanliness in `docs/plans/logs/0082.md` (accepting `ADR-0064` at close).

## Data shapes

```rust
// illustrative: crates/svet-entity/src/pose.rs
pub const SCALE_ONE: u16 = 256; // 64..=1024 (0.25x ..= 4.0x)
pub struct PartPose { pub t: [i32; 3], pub q: Quat, pub s: [u16; 3] }
```

## Budgets

- **`docs/nfr.md` §2 Frame & §8 CPU:** Three integer multiplies per part in `Pose::compose` (`< 0.01 ms` for 64 entities) and unchanged `gpu:hit` / `gpu:light` DDA loop (`INSTANCE_WORDS = 32`), measured on RTX 3080 Laptop (`Floor`, `Rich` 1080p).
- **`docs/nfr.md` §3 Memory & §6 Determinism:** `+0 B` `EntityMirror` reservation (`33,849,344 B`); existing `SCALE_ONE` vectors unchanged plus two new cross-platform scaled vectors.

## Risks & open questions

- **Self-shadow acne on thin squashed `detail = 4` parts:** Scaling `entity_shadow_scale` by `min(s) / 256.0` prevents shadow-origin offsets from punching through `1/16`-voxel slabs (verified in Phase 2).
- **Part-AABB culling clipping stretched limbs:** Scaling `ComposedPose::part_aabb_of` half-extents by `(s[i] * coarse)` ceiling keeps `EntitySet` and GPU quantized part AABBs (`words 29..=31`) conservative.

## What this plan does NOT do

- Translucent/refractive soft-body entities, shear inheritance, or scaling `svet-sim` cylinder colliders.

## What this removes

- Nothing removed: extends `PartPose` and `.rig` `key` lines in place with bit-identical `SCALE_ONE` defaults.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-25 | owner | all | Redrafted for `Part.coarse`, `0163` per-part AABBs & sockets, `0172` `33.8 MB` sparse `EntityMirror`, split `rig/` modules, `ADR-0136` RTX-only bars, and `+0` knobs (Q2). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Fixed-point `PartPose::s`, `Part.coarse` AABBs, sockets & CPU raycast | dev | done |
| 2: GPU `DisplayPose` affine columns, normals & sun shadows | dev | done |
| 3: `.rig` `key ... scale` grammar & `slime.rig` | dev | done |
| 4: Owner Linux window on `slime` bounce & shadows | human | done |

### Notes

- **Phase 4 owner Linux window (`2026-12-25`, live session 1 Run 7):** Owner inspected `slime.rig` (`bounce` and `idle`) across `Floor` and `Rich` in `--source showcase --shot hall` and `--source outdoor` and approved the squash-and-stretch motion, ADR-0064 pivot-only child eye inheritance, and entity sun shadows (`"slime is fine i guess"`).

- **Pre-close audit polish & post-gaming GPU verification:** Folded in all 5 pre-close audit items (`Mover::parts_after` stride-clip fallback for wandering slimes, tightened `gpu_entities` `SCALE_ONE` / `coarse = 2` child / directional normal / `+Z` top-face shadow checks, 3-axis child orthogonality check in `raycast.rs`, `Model::reach` doc note, and `5e-4` GPU AABB quantize pad), ran Phase 2 `gpu_entities` on both RTX (`30/30`) and lavapipe (`5/5`), blessed and verified `slime_bounce_golden` on lavapipe (`0.0000 %` diff, `30/30` `flythrough::gpu_entities` passing), and logged RTX 3080 Laptop 1080p 64-slime `--profiler-dump` timings (`Floor` `gpu:hit 1.176 ms` / `gpu:light 0.075 ms` / `march GPU 3.406 ms`; `Rich` `gpu:hit 1.249 ms` / `gpu:light 0.082 ms` / `march GPU 3.725 ms`) in `docs/plans/logs/0082.md`.
- **Same-crate deviations logged (Step 3.2):**
  - Updated `scripts/check-surface.mjs` pins for the plan's new `svet_entity::{SCALE_ONE, SCALE_MIN, SCALE_MAX}` root exports.
  - `EntitySunShadow` in `svet-render` has `{Off, Hard}` (`Soft` was retired before Plan 0082), so Phase 2's GPU shadow test covers `EntitySunShadow::Hard` (frame 0 after `Frame::reset_history()`) and `EntitySunShadow::Off`.
  - Adding `slime/` as the 3rd committed library entry in `apps/flythrough/assets/entities/` (`jade`, `crystal`, `walker`, `shell`) shifted committed-library counts/belt slots in existing `apps/flythrough` library/picker/structure/wander CPU tests (`tests/cpu/{library,picker,wander}.rs`, `src/run/{picker_tests,picker_belt_tests,structure_tests,structure_belt_tests,structure_limit_tests}.rs`), updated to cover the 3-entry library cleanly.
  - Lavapipe wall times on Mesa 26.2.5 / LLVM 23.1.3 exceed the plan's historical `< 8 s` / `< 5 s` wall estimates for full-`Frame` shader tests (`slime_bounce_golden` `11.53 s` solo vs `walker_walk_golden` `9.45 s`; `squashed_detail4_part_casts_acne_free_sun_shadow_from_frame_zero` `50.86 s` alongside `tile_entity_culler` `49.78 s` under `shared` contention; RTX times are `0.30 s` and `1.67 s`).

### Close triggers

- **Public API changed:** `svet_entity::{SCALE_ONE, SCALE_MIN, SCALE_MAX, PartPose::s, Key::s, PoseError::ScaleOutOfRange, ClipError::ScaleOutOfRange}`, `.rig` `key ... scale`
- **Budget readings:** RTX 3080 Laptop 1080p 64-slime `Floor` `gpu:hit 1.176 ms` / `gpu:light 0.075 ms` / `march GPU 3.406 ms`, `Rich` `gpu:hit 1.249 ms` / `gpu:light 0.082 ms` / `march GPU 3.725 ms` (`exclusive` lock, `1740 MHz`); `EntityMirror::bytes() = 33,849,344 B` (`+0 B`)
- **Tip check:** `scripts/lane.sh tip` exit 0 (`7/7` sole lavapipe tests + `22/22` `ci-cheap.mjs`)
- **Outstanding `human` phases:** none (Phase 4 approved 2026-12-25, live session 1 Run 7)

## Followups
