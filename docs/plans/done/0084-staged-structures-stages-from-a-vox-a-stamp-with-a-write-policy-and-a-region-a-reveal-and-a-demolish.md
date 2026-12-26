# 0084: Staged structures, StampPolicy, region, reveal and demolish

> **Status:** done 2026-12-26 (staged structures, StampPolicy wire kind 11, .vox LAYR stages, top-down demolish)
> **Created:** 2026-11-16
> **Milestone:** M7 and M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0067, ADR-0007, ADR-0008, ADR-0014, ADR-0066, ADR-0127
> **Runs:** World / Stamping track, ahead of Plan 0192 (`svet_entity::bake` reuses `StampPolicy::IntoAir`)

## TL;DR

Make staged buildings part of the authoritative voxel map ([ADR-0067](../../adrs/0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md)): add `StampPolicy::{Overwrite, IntoAir, Erase}`, an optional rotated-frame sub-box `region` and `EditResult::skipped` on `Op::Stamp` using **wire kind `11`** (`OP_STAMP_POLICY`, keeping default `Overwrite` + `None` on wire kind `2` and avoiding [Plan 0172](0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)'s physics kinds `7..=10`), extract ordered stages from `.vox` `LAYR` layers, provide pure `svet_world::reveal` and `demolish` slab planners, and wire staged builds, `foundation on|off` terrain fill and `demolish` collapse in `apps/flythrough` (`+0` knobs).

## Context & decision

A structure built or destroyed over time needs digging, collision, baked light and collapse, which belong to `svet-world` rather than rigid entities. Per [ADR-0067](../../adrs/0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md), `Op::Stamp` gains `policy` and `region` on wire kind `11`, `svet-assets` turns MagicaVoxel layers into ordered stages, and we fold three open stamping cleanups (`foundation on|off` `IntoAir` terrain fill, pre-lock `StampedSource` placement blitting + finite-extent culling, and duplicate-`PrefabId` rejection in `register_prefab`).

## Implementation phases

### Phase 1: `StampPolicy`, `region`, `EditResult::skipped`, wire kind `11` and `StampedSource` fixes (`svet-world`)
- **Owner skill:** dev
- **What:** Add `StampPolicy::{Overwrite, IntoAir, Erase}`, `region: Option<VoxelBox>` on `Op::Stamp` (wire kind `11`, keeping `Overwrite` + `None` on kind `2`), `EditResult::skipped` (splitting `edit.rs` below `1,150` lines), duplicate-`PrefabId` rejection, and pre-lock `StampedSource` blitting.
- **Files touched:** `crates/svet-world/src/{stamp,edit,log,wire}.rs`, `crates/svet-world/src/source/stamped.rs`, `crates/svet-world/tests/cpu/{stamp,log,stream}.rs`, `crates/svet-world/benches/stamp.rs`, `crates/svet-net/tests/cpu/`
- **Done when:** `crates/svet-world/src/edit.rs` is `< 1,150` lines (`check-file-size.mjs` passes); `tests/cpu/{stamp,log,stream}.rs` (`< 3 s`) prove `IntoAir` preserves non-air and counts `skipped`, `Erase` clears only matching prefab voxels, rotated `region` writes exact slab slices, wire kind `2` stays 34-byte identical while wire kind `11` round-trips `policy + region`, `register_prefab` refuses colliding IDs with different content, and `StampedSource` blits before `store.write_lock()` and drops placements outside finite `World::extent`.

### Phase 2: `.vox` `LAYR` stages and pure `reveal` / `demolish` planners (`svet-assets`, `svet-world`)
- **Owner skill:** dev
- **What:** Extract ordered `.vox` construction stages from `LAYR` layers (or `stage <n>` groups) in `crates/svet-assets/src/scene.rs`, and add pure `svet_world::reveal` and `demolish` slab planners in `crates/svet-world/src/stamp.rs`.
- **Files touched:** `crates/svet-assets/src/scene.rs`, `crates/svet-assets/tests/cpu/scene.rs`, `crates/svet-world/src/stamp.rs`, `crates/svet-world/tests/cpu/stamp.rs`
- **Done when:** `crates/svet-assets/tests/cpu/scene.rs` (`< 1 s`) orders visible `LAYR` layers into `Stage`s (skipping hidden layers, falling back to `stage <n>` groups or a single stage); `tests/cpu/stamp.rs` (`< 2 s`) proves `reveal(..., slab: 1, Axis::Z, IntoAir)` matches a single whole-stage `IntoAir` stamp to a pinned cross-platform world hash and `demolish` restores pre-build world hashes while preserving player-placed rock columns.

### Phase 3: Staged structures, `foundation`, `reveal` and `demolish` (`apps/flythrough`)
- **Owner skill:** dev
- **What:** Author multi-layer stages on `apps/flythrough/assets/structures/` (`chapel.voxtext`), wire `build in stages`, `next stage`, `reveal`, `demolish` and `foundation on|off` (`IntoAir` terrain fill, `+0` CLI flags) in `apps/flythrough/src/structures/`, and add replay/collapse tests.
- **Files touched:** `apps/flythrough/assets/structures/`, `apps/flythrough/src/structures/`, `apps/flythrough/src/hud/menu/`, `apps/flythrough/tests/cpu/{structures,toggles,replay}.rs`, `apps/flythrough/tests/gpu_structures.rs`, `docs/flythrough.md`, `docs/plans/logs/0084.md`
- **Done when:** `tests/cpu/{structures,replay}.rs` (`< 3 s`) prove a multi-tick staged build with an intermediate wall carve preserves the carved hole through later `IntoAir` stages and replays to an identical world hash, `foundation on` fills air beneath overhang footprints down to terrain without overwriting rock, `demolish` triggers `find_unsupported` collapse/detach, and `gpu_structures` (`< 8 s` on lavapipe) passes (`+0` knobs).

### Phase 4: Owner Linux window on hillside placement, `reveal` and `demolish`
- **Owner skill:** human
- **What:** Place staged structures on `--source outdoor` hillsides with `IntoAir` and `foundation on`, carve walls mid-reveal, trigger `demolish`, and verify clean support collapse and baked-light updates on Linux.
- **Files touched:** `docs/plans/logs/0084.md`
- **Done when:** The owner confirms slab-by-slab `reveal` pacing, hillside `foundation` grounding, `IntoAir` damage preservation and `demolish` collapse in `docs/plans/logs/0084.md` (accepting `ADR-0067` and filing `stamp` bench readings in `docs/nfr.md` §4 at close).

## Data shapes

```rust
// illustrative: crates/svet-world/src/stamp.rs & wire.rs (OP_STAMP_POLICY = 11)
pub enum StampPolicy { Overwrite, IntoAir, Erase }
// Op::Stamp { prefab, origin, rot, policy, region: Option<([i32; 3], [i32; 3])> }
```

## Budgets

- **`docs/nfr.md` §4 Edits & §5 Streaming:** `prefab64_mixed_into_air` measured via `cargo bench -p svet-world --bench stamp` on Ryzen 9 5900HS (target within `15 %` of `prefab64_mixed`); wire kind `2` stays `34 B` (`59 B` for kind `11`); pre-lock `StampedSource` blitting shortens `store.write_lock()` hold time.
- **`docs/nfr.md` §6 Determinism:** Cross-platform world hash pinned for `reveal` and `demolish`.

## Risks & open questions

- **`edit.rs` `1,200`-line file cap:** Currently `1,173` lines; Phase 1 extracts result/stamp helpers before adding `EditResult::skipped`.
- **Wire opcode disjointness:** `OP_SPAWN_BODY..=OP_SETTLE` occupy `7..=10`; Phase 1 uses `OP_STAMP_POLICY = 11`.

## What this plan does NOT do

- Engine-side construction timers (tick scheduling stays in game logic) or `IntoAirOrOwn` repair policies unless Phase 4 requests one.

## What this removes

- Removes `StampedSource` blitting inside `store.write_lock()` during `commit_residency` and out-of-extent placement retention.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-25 | owner | all | Redrafted to 4 phases with wire kind `11` (avoiding `0172` kinds `7..=10`), `edit.rs` split, `foundation` `IntoAir` fill, pre-lock `StampedSource` blitting, and `+0` knobs ahead of Plan 0192 (Q2). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `StampPolicy`, `region`, wire kind `11` & `StampedSource` fixes | dev | done (`prefab64_mixed_into_air` `4.93 ms` vs `5.74 ms`, `-14.1%`) |
| 2: `.vox` `LAYR` stages & pure `reveal`/`demolish` planners | dev | done |
| 3: Staged structures, `foundation`, `reveal` & `demolish` in `flythrough` | dev | done (`gpu_structures` 1/1 PASS `14.65s` debug lavapipe; `gpu_hud_golden` 7/7 PASS after blessing `structures.png`) |
| 4: Owner Linux window on hillside `reveal` & `demolish` | human | done (approved 2026-12-26: `"run 4 - good"`) |

### Notes

- Phase 1: extracted `crates/svet-world/src/edit_rows.rs` (`OpRows`/`Slab`) so `edit.rs` sits at `1,032` lines (`< 1,150`); added `Prefab::with_id_for_test` behind `bench-internals`/`test-support` (plus `svet-world/test-support` dev-dep in `crates/svet-net/Cargo.toml`) to test colliding-ID rejection across `PrefabRegistry`, `Server` and `Client`; updated workspace `Op::Stamp` / `EditResult` callers across `svet-net`, `svet-dst`, `svet-script-wasm` and `apps/flythrough`; `cargo bench -p svet-world --bench stamp` (`prefab64_mixed_into_air`) compiled and queued until post-gaming lock release.
- Phase 2: exposed `pub mod stamp` (`svet_world::stamp::Axis` avoids root collision with `svet_app::Axis`) with root re-exports `svet_world::{StampPolicy, reveal, demolish}`, plus `svet_assets::{Stage, VoxScene::stages, VoxScene::stage_placed_at}`; updated `scripts/check-surface.mjs` pins (`svet-world` +4, `svet-assets` +1) and two `VoxScene` struct literals in `apps/flythrough/src/run/`.
- Phase 3: authored 3 visible `LAYR` stages (`nave`, `transepts`, `tower`) plus hidden `scaffold` on `chapel.vox` (re-blessed from `chapel.voxtext` via `SVET_BLESS_CHAPEL=1`, keeping pinned voxel hash `0x62cc_2a8f_36d6_eaaf`); added `apps/flythrough/src/structures/staged.rs` (`foundation_op`, `StagedStructure`, `collapse_after_erase`) and menu-only `build in stages`, `foundation`, `next stage`, `reveal` and `demolish` controls (`+0` CLI flags / knobs); `gpu_structures` compile-checked (`cargo check --test gpu_structures`) and queued with `cargo bench -p svet-world --bench stamp` for post-gaming lock release.
- Pre-close audit fixes: isolated direct `Run` `net.server.submit` seqs (`direct_seqs`) from `DigLogic`'s `pair_op` indices, unioned per-tick `Erase` cells into one `find_unsupported` query (`collapse_after_erases`), drained direct `BodyStepResult::pending_settle` into `Op::Settle`, restricted `foundation_op` to base-footprint columns (`col_z == min_base_z`), strengthened `replay.rs` to assert non-empty detached `BodyWorld` replay, cleared `staged_queue` on `demolish` with viewport banners, partitioned unlayered placements into `"other"` in `VoxScene::load`, and updated `wire.rs` docs.
- Post-gaming verification (`99323bbc`): `gpu_structures::chapel_golden` 1/1 PASS on lavapipe (`14.653s` `exclusive` load `12.15 -> 13.10`, debug build over 64 frames — noted above the `8 s` estimate with `chapel.png` unchanged); `apps/flythrough/tests/golden/structures.png` re-blessed on lavapipe and full `gpu_hud_golden` 7/7 PASS (`33.310s`, `0` byte diff, `shared` load `61.85 -> 40.78`); `stamp` bench (`exclusive`, Ryzen 9 5900HS, load `13.45 -> 12.15`): `prefab64_mixed` `5.7432 ms` vs `prefab64_mixed_into_air` `4.9335 ms` (`-14.1%`, within `+15%` target).
- Phase 4 Run 6 fix pass: fixed `StagedStructure::demolish_ops` to dismantle all built stages and foundation in one unified strictly top-down (`z_max -> z_min`, foundation last) pass with adaptive `eff_slab` (`<= 90` ticks), capped `Op::Detach` at `MAX_DETACH_CELLS = 48` (oversized undercut regions fall back to `Op::Remove` in both `collapse_after_erases` and `DigLogic::collapse`), filtered non-air `Erase` AABBs in `Run::finish_unmatched_events`, and aligned `edits::tests::p_stamps_the_vault_at_the_aim_point` with Phase 1 finite-extent culling; debug `200`-cell `Op::Remove` fallback measured `2.04 ms` and `128x128x160` cathedral 80-tick demolish `max_tick = 0.60 ms` (`17.43 ms` total), with `1,054/1,054` `quick` CPU tests, lavapipe `gpu_structures` + `gpu_hud_golden` (`8/8`), and `22/22` `ci-cheap.mjs` green.

### Close triggers

- **Public API changed:** `svet_world::{StampPolicy, EditResult::skipped, reveal, demolish, wire::OP_STAMP_POLICY}` (`11`), `Op::Stamp { policy, region }`, `svet_assets::VoxScene::stages`
- **Budget readings:** `svet-world --bench stamp` (`exclusive`, Ryzen 9 5900HS, load `13.45 -> 12.15`): `prefab64_mixed` `5.7432 ms` (`[5.4618, 6.0610]`), `prefab64_mixed_into_air` `4.9335 ms` (`[4.9110, 4.9599]`, `-14.1%`); wire kind `2` (`34 B`) & `11` (`59 B`)
- **Tip check:** exit 0 at `6b1e2ff1` (merged `main` `b9825113`; lavapipe `gate` `2476/2476` passed, `170` skipped in `1394.8 s`, `gpu_structures::chapel_golden` `8.90 s`; `test-changed --profile gate --sole --since main` `7/7` passed in `51.0 s`; `gpu_structures` soak `0` ignored; workspace + `svet-world` doctests, workspace + `wasm32-wasip2` guest clippy, `cargo fmt --check`, `cargo deny check`, `22/22` `ci-cheap.mjs` passed)
- **Outstanding `human` phases:** none (Phase 4 approved 2026-12-26)

## Followups

- [Plan 0192](../0192-posed-entity-baked-and-stamped-into-world.md): bake posed multi-part entities onto the world grid and stamp them via `StampPolicy::IntoAir`.
