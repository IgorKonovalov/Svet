# 0085: Entity variants, holding clips and pool cleanup

> **Status:** done 2026-12-25 (u32 hidden/swap/remap variants, Playback::ended, word-28 GPU variant palettes, MirrorPool::queue cleanup and spider variants/death clip shipped; +0 B EntityMirror, +0 knobs)
> **Created:** 2026-11-16
> **Milestone:** M6 in `docs/roadmap.md`
> **Related ADRs:** ADR-0068 (accepted), ADR-0050, ADR-0051, ADR-0060, ADR-0123, ADR-0125, ADR-0127
> **Runs:** Entities track, after Plan 0082 and ahead of Plan 0192 (`svet_entity::bake`)

## TL;DR

Give one `EntityId` multiple authored visual/raycast states ([ADR-0068](../../adrs/0068-an-entitys-variants-are-recipes-in-its-model-a-volume-per-part-and-a-palette-per-variant-picked-per-instance.md)): `.rig` `variant` recipes (`hide` across `MAX_PARTS = 32`, `swap` to alternate `.vox` volumes, and `(from, to)` material `remap`), `Playback::ended` on one-shot holding clips, sparse `EntityMirror` variant palettes addressed through the free upper byte (`bits 24..32`) of GPU instance **word `28`** (`128 B` instance size and `33.8 MB` pool budget preserved), removal of dead `MirrorPool::queue` in `svet-runtime`, and `damaged`/`dead` variants plus a `death` clip on `spider.rig` (`+0` knobs; world baking split to [Plan 0192](../0192-posed-entity-baked-and-stamped-into-world.md)).

## Context & decision

An entity changing state (healthy -> damaged -> dead, or closed -> open chest) needs hidden limbs, swapped broken-part volumes and charred/dull material remaps without changing part counts or reallocating instance slots, while keeping CPU `EntitySet::raycast` and GPU `entity.wgsl` identical. Because [Plan 0170](0170-live-vox-import-and-3d-ghost-placement.md) took word `26` bit `1` (`INSTANCE_GHOST`) and [Plan 0163](0163-rigs-over-16-parts-and-entity-sockets.md) took `MAX_PARTS = 32` plus words `29..=31` (quantized part AABBs), we widen `Variant::hidden` to `u32`, append variant `256`-word palettes after each volume's base palette, and pack `variant_slot` (`bits 24..28`) plus `INSTANCE_HIDDEN` (`bit 31`) in the unused upper byte of **word `28`** (`+0` CLI flags per owner decision Q2, `2026-12-25`).

## Implementation phases

### Phase 1: `Variant` (`u32` hidden mask), `Playback::ended` and `.rig` `variant` grammar (`svet-entity`, `svet-assets`)
- **Owner skill:** dev
- **What:** Add `Alternate` and `Variant` (`hidden: u32` across `MAX_PARTS = 32`, `MAX_ALTERNATES = 16`, `MAX_VARIANTS = 16`, sorted material remaps) plus `Playback::ended` in `svet-entity`, and parse `variant` (`hide`, `swap`, `remap`) blocks in `crates/svet-assets/src/rig/`.
- **Files touched:** `crates/svet-entity/src/{lib,model,set,raycast,clip}.rs`, `crates/svet-entity/tests/cpu/{raycast,clip,determinism}.rs`, `crates/svet-assets/src/rig/{mod,parse,build}.rs`, `crates/svet-assets/tests/cpu/rig.rs`, `docs/entities.md`
- **Done when:** `crates/svet-entity/tests/cpu/` and `crates/svet-assets/tests/cpu/rig.rs` (`< 3 s`) prove base variant `0` leaves `Model::id()` and committed `determinism.rs` vectors bit-identical, verify hidden parts (`0..32`), alternate volume swaps and material remaps in `EntitySet::raycast` with a pinned cross-platform variant vector, verify `Playback::ended` holds true at/after a one-shot clip's end and false on looped clips, and round-trip `.rig` `variant` blocks with line-accurate error diagnostics.

### Phase 2: Sparse `EntityMirror` variant palettes, word-`28` packing and `MirrorPool::queue` cleanup (`svet-render`, `svet-runtime`)
- **Owner skill:** dev
- **What:** Append variant `256`-word palettes to sparse `EntityMirror` volume records, pack `variant_slot` (`bits 24..28`) and `INSTANCE_HIDDEN` (`bit 31`) in instance word `28`, drop unused `MirrorPool::queue` in `svet-runtime`, and assert frame-0 post-reset entity sun shadows.
- **Files touched:** `crates/svet-render/src/entities/{mod,instances,pool}.rs`, `crates/svet-render/src/shaders/{common,entity}.wgsl`, `crates/svet-render/tests/gpu_entities.rs`, `crates/svet-runtime/src/entity_pool.rs`, `apps/flythrough/src/`
- **Done when:** `MirrorPool::queue` is removed (`check-surface.mjs` updated cleanly); `EntityMirror::bytes()` stays unchanged; and `crates/svet-render/tests/gpu_entities.rs` (`< 9 s` on lavapipe) verifies hidden parts vanish from primary and shadow rays, swapped volumes and remapped albedos/emissions match `EntitySet::raycast` across an `8 x 8` grid, variant switches set `INSTANCE_MOVED` for one frame, `free_model` reclaims all alternate/palette words, and entity sun shadows hold on frame `0` after `Frame::reset_history`.

### Phase 3: `spider.rig` `damaged`/`dead` variants, `death` clip and Inspector controls (`apps/flythrough`, `apps/editor`)
- **Owner skill:** dev
- **What:** Author `leg_broken`, `damaged` and `dead` variants plus a 36-tick one-shot `death` clip on `spider.rig`, and expose live variant cycling in the `flythrough` menu, `svet-inspect` protocol and `svet-editor` Inspector (`+0` CLI flags).
- **Files touched:** `apps/flythrough/assets/entities/spider/`, `apps/flythrough/src/{entities/,inspect/,toggles/,hud/}`, `apps/editor/src/ui/`, `apps/flythrough/tests/cpu/entities.rs`, `apps/flythrough/tests/gpu_entity_variants.rs`, `apps/flythrough/tests/golden/`, `docs/entities.md`, `docs/flythrough.md`, `docs/plans/logs/0085.md`
- **Done when:** `tests/cpu/entities.rs` (`< 2 s`) verifies `spider.rig` `damaged`, `dead` and `death` (`Playback::ended(36) == true`); `gpu_entity_variants` (`< 8 s` on lavapipe) passes `spider_damaged_golden`; RTX 3080 1080p 64-spider `base` vs `damaged` timings are logged in `docs/plans/logs/0085.md`; and `check-budgets.mjs` (`+0` knobs) + `ci-cheap.mjs` (`22/22`) exit `0`.

### Phase 4: Owner Linux window on `spider` variants and `death` hold
- **Owner skill:** human
- **What:** Place `spider.rig` in `svet-editor` / `flythrough --source showcase --shot hall` on Linux, cycle `base`, `damaged` and `dead` variants, play `death` to its held pose, and verify 16 walking `damaged` spiders.
- **Files touched:** `docs/plans/logs/0085.md`
- **Done when:** The owner approves the `damaged` stump/charred-shell look, `dead` dull-eye remap, and `death` holding clip in `docs/plans/logs/0085.md` (accepting `ADR-0068` at close).

## Data shapes

```rust
// illustrative: crates/svet-entity/src/model.rs & instances.rs
pub struct Variant {
    pub hidden: u32,                          // bit i: part i (0..32) hidden
    pub volume: [u8; MAX_PARTS],              // 0 = part's own, k = alternates[k - 1]
    pub remap: Vec<(MaterialId, MaterialId)>, // sorted by from
}
// Instance word 28: bits 0..24 = vol.size (x | y<<8 | z<<16), bits 24..28 = variant_slot, bit 31 = INSTANCE_HIDDEN
```

## Budgets

- **`docs/nfr.md` §2 Frame & §3 Memory:** `+0 B` `EntityMirror` reservation (`INSTANCE_WORDS = 32` preserved); `~12–32 KiB` pool usage per remapping model; RTX 3080 1080p 64-spider `damaged` `gpu:hit` at or below `base` (hidden leg skipped).
- **`docs/nfr.md` §6 Determinism:** Base variant `0` hashes unchanged; new cross-platform variant raycast vector pinned.

## Risks & open questions

- **Instance word bit disjointness:** Word `26` (`INSTANCE_MOVED | INSTANCE_GHOST`) and words `29..=31` (quantized part AABBs) stay untouched; `entity.wgsl` already masks word `28` size axes with `& 0xffu`.

## What this plan does NOT do

- Bake posed entities into world voxels (split into [Plan 0192](../0192-posed-entity-baked-and-stamped-into-world.md)) or per-instance voxel carving.

## What this removes

- Removes unused `MirrorPool::queue` field and constructor argument in `crates/svet-runtime/src/entity_pool.rs`.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-25 | owner | all | Split world-stamp bake into Plan 0192; widened `hidden` to `u32` (`MAX_PARTS = 32`), moved GPU variant/hidden bits to word `28` (`bits 24..32`), folded `MirrorPool::queue` removal, and set `+0` knobs (Q2). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `Variant` (`u32` hidden), `Playback::ended` & `.rig` grammar | dev | done (same-crate deviation: touched `svet-entity/src/pose.rs` for `PoseError::UnknownVariant` and variant-sized `part_aabb_of`, plus `scripts/check-surface.mjs` pins) |
| 2: Sparse `EntityMirror` variant palettes, word-`28` packing & `MirrorPool` cleanup | dev | done (same-crate deviation: touched `frame/compose.rs`, `settings.rs` for `set_variants` input & prelude constants, `tests/cpu/entity_{pool,instances}.rs`, and fixed `squashed_detail4_part_casts_acne_free_sun_shadow_from_frame_zero` lamp/sun setup in `gpu_entities.rs`) |
| 3: `spider.rig` `damaged`/`dead`/`death` & Inspector controls | dev | done (`svet-editor` Inspector picks up `variant` dynamically from `svet-inspect` `tree` choices with zero `apps/editor/src/` edits; updated `library::pool_bytes` for alternate volumes and appended variant palettes) |
| 4: Owner Linux window on `spider` variants & `death` hold | human | done (`2026-12-25`, live session 1 Run 7) |

### Notes

- `spider.rig` pool bytes: `101,144 B` base -> `130,424 B` with `damaged` + `dead` + `leg_broken` (`+29,280 B` / `+28.6 KiB`, within `12–32 KiB` budget); `EntityMirror::bytes()` unchanged at `33,849,344 B`.
- `gpu_entity_variants` (`spider_damaged_golden`) passes on lavapipe at `0.0000 %` diff in `6.089 s` (`< 8 s`).
- Pre-close polish (Small #1–#3): culled `ENTITY_HIDDEN` parts in `hit.wgsl`'s `8x8` tile culler, collected `variant` `remap` rows in `rig_material_names` (with unit test), and updated `spider` summary comments; re-verified `fmt`, `clippy`, `971/971` quick CPU, `38/38` lavapipe `gpu_entities` + `gpu_entity_variants`, and `22/22` `ci-cheap.mjs`.

### Close triggers

- **Public API changed:** `svet_entity::{Alternate, Variant, MAX_ALTERNATES, MAX_VARIANTS, Model::with_variants, EntitySet::set_variant, Playback::ended}`, `svet_runtime::MirrorPool::new` (`queue` arg dropped)
- **Budget readings:** RTX 3080 1080p 64-spider ABBA `gpu:hit` p50 `damaged 1.533 ms` vs `base 1.574 ms` (`-0.041 ms` / `-2.6 %`, `march GPU 4.254 vs 4.303 ms`, `gpu:light 0.075 vs 0.075 ms`, `perf-lock.sh exclusive`, loaded indicative, 2026-12-25); `spider` pool variant overhead `+29,280 B` (`+28.6 KiB`); `EntityMirror::bytes()` `+0 B` (`33,849,344 B`)
- **Tip check:** `scripts/lane.sh tip` exit `0` at `153f2d7d` (`7/7` sole tests in reach + `22/22` `ci-cheap.mjs`); close gate `2,408/2,408` `gate` + `7/7` `--sole` + `1/1` area soak passed on lavapipe after deriving `gpu_hud_golden` library count (`ec88822b`)
- **Outstanding `human` phases:** none (Phase 4 approved `2026-12-25`, live session 1 Run 7)

## Followups

- [Plan 0192](../0192-posed-entity-baked-and-stamped-into-world.md): resample a posed multi-part entity onto the world grid and stamp via `StampPolicy::IntoAir`.
