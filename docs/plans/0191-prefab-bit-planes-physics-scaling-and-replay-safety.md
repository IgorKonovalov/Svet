# 0191: Prefab bit-planes, physics scaling and replay safety

> **Status:** in-progress 2026-12-25
> **Created:** 2026-12-25
> **Milestone:** M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0012, ADR-0106, ADR-0125, ADR-0127
> **Runs:** parallel with Plans 0189 and 0190 (touches headless `crates/svet-{world,physics,sim,entity,assets,audio,net,script-wasm}/` only)

## TL;DR

Compress `Prefab` non-uniform `8^3` bricks with `PackedBrick`-style palette bit-planes and `Turned` crown clusters to cut grown flora memory from **`90.08 MB` to `~8–11 MB` (`-80 MB` RAM)** bit-identically, bump `LogFile` to format 5 so saved logs preserve all five `Material` physics fields and replay physics + appended materials cleanly, replace `SurfaceMover`'s 2-Mutex `4096`-ring `SmoothCache` stamp with a lock-free `AtomicU64` `world.change_generation()`, fix the 64-spider NFR §8 CPU miss (`3.25 ms -> <= 1.5 ms`) via `SolidBox` merging and zero-alloc `EntitySet`/`Clip` posing, make `svet-physics` `BodyWorld::step` `O(active)` alongside sleeping props and speed up `Dynamics::detach` `5x–20x`, wire `LIQUID` pass-through in `svet-sim`/`svet-world`/`svet-audio` ahead of Plans 0184 and 0183, and close boundary/DoS/callback bugs across `.vox`, Wasm, `svet-audio` and `svet-net`.

## Context & decision

[The 2026-12-25 weekly and lean audit](../reviews/2026-12-25-weekly.md) found that `Prefab` still stores `1,088 B` raw `[MaterialId; 512]` bricks (`90.08 MB` in NFR §3), `LogFile` format 4 drops `Material::{density, friction, restitution, strength, debris}` and splits replay across two broken entry points, `SurfaceMover` desyncs after 4,096 feed ring entries while taking 128 global `Mutex` locks/tick, 64 spiders miss NFR §8 (`3.254 ms` uncapped) due to unmerged `1x1x1` `SolidBox`es and `O(N^2)` socket scans, `BodyWorld::step` scales `O(N_total)` over sleeping props whenever 1 body is awake while `detach` computes `BodyShape` twice, `.vox` imports inject `Inf`/`NaN` emission on `_flux >= 39` and burn 255 of 4,096 slab rows per file, and `svet-sim`/`solid_gradient`/`Acoustics` treat `LIQUID` as solid rock. Per owner answer A3 (`2026-12-25`), `LOG_FORMAT` bumps `4 -> 5` (backward-decoding `1..=4`) and `PaletteRows::resolve` allocates rows only for used `.vox` palette indices (`MaterialFile` capped at `4,095`). Every edit stays inside headless library crates so Plans 0189 and 0190 run with zero file overlap.

## Implementation phases

### Phase 1: Palette bit-planes on `Prefab` (`-80 MB` RAM), `Turned` crown clusters & `AtomicU64` `change_generation`
- **Owner skill:** dev
- **What:** Replace raw `[MaterialId; 512]` inside `Prefab`'s non-uniform `FullBrick` (`crates/svet-world/src/prefab.rs`) with `PackedBrick`-style palette bit-planes + written `mask: [u64; 8]`, switch `Crowns::new` (`grow/crowns.rs`) to shared `Turned` views and brick-iterated `raster_writes`, and expose a lock-free monotonic `AtomicU64` `World::change_generation()` bumped on every store/feed/placement mutation.
- **Files touched:** `crates/svet-world/src/prefab.rs`, `crates/svet-world/src/grow.rs`, `crates/svet-world/src/grow/crowns.rs`, `crates/svet-world/src/store.rs`, `crates/svet-world/src/store/feed.rs`, `crates/svet-world/src/world.rs`, `crates/svet-world/tests/cpu/stamp.rs`
- **Done when:** `Prefab::id()` content hashes, `LogFile` format 3/4 prefab wire bytes, and `svet-world` multi-species tree vectors stay 100 % bit-identical (`svet-world` CPU tests `< 8 s`), 80-item `build_classes` flora heap bytes drop by `>= 75 %` (`<= 20 MB` vs `90.08 MB`), and `world.change_generation()` increments monotonically past `4,096` edits without locking.

### Phase 2: `LogFile` format 5 physics materials, unified replay, and `LIQUID` pass-through
- **Owner skill:** dev
- **What:** Bump `LOG_FORMAT` `4 -> 5` encoding `density`, `friction`, `restitution`, `strength` and `debris` (`+8 B`/row) in `Material::encode`/`decode` while decoding formats `1..=4` with `Material::named` defaults; ensure `LogFile::replay` appends `self.materials` and `WorldWriter::replay_file_with_dynamics` accepts `dynamics`; filter `!materials.is_liquid(m)` in `svet-sim` `collect_into`, `World::solid_gradient`, and `Acoustics::step_room`.
- **Files touched:** `crates/svet-world/src/material.rs`, `crates/svet-world/src/log.rs`, `crates/svet-world/src/writer.rs`, `crates/svet-world/src/query.rs`, `crates/svet-sim/src/body.rs`, `crates/svet-audio/src/acoustics/room.rs`, `crates/svet-world/tests/cpu/log.rs`, `crates/svet-world/tests/cpu/queries.rs`, `crates/svet-sim/tests/cpu/sweep.rs`, `crates/svet-audio/tests/cpu/`
- **Done when:** `LogFile` format 5 round-trips custom-density/friction materials + `Op::SpawnBody`/`BodyStep`/`Settle` with bit-identical `BodyWorld::state_hash()` while format 4 bytes still decode cleanly (`log` test `< 3 s`), `svet-sim` sweeps pass through `MaterialFlags::LIQUID` without colliding on water surfaces, `World::solid_gradient` ignores water above solid beds, and `Acoustics::step_room` traces past water surfaces (`< 3 s` each).

### Phase 3: 64-spider `< 1.5 ms` CPU speedup (`svet-sim`/`svet-entity`) and `O(active)` `svet-physics` scaling
- **Owner skill:** dev
- **What:** Switch `SurfaceMover` `SmoothCache` to `world.change_generation()` and merge contiguous same-material X-runs/sub-boxes in `svet-sim/src/body.rs::collect_into`; update `EntitySet::set_pose` in place with `children: Vec<EntityId>` (`O(1)` when unsocketed) and add `sample_into`/`blend_into` in `svet-entity/src/clip.rs`; cache `rot_mat` on `RigidBody`, narrow broadphase/solver/islands to active bodies with reusable scratch buffers, deduplicate `BodyShape` + chunk-batch `Dynamics::detach`/`bake_air_clipped`, fix `integrate_quat_q30`/`wake_region`/`Settle::changed_from` boundary bugs, and delete unused `BodyWorld::get_mut`.
- **Files touched:** `crates/svet-sim/src/surface.rs`, `crates/svet-sim/src/body.rs`, `crates/svet-entity/src/set.rs`, `crates/svet-entity/src/pose.rs`, `crates/svet-entity/src/clip.rs`, `crates/svet-physics/src/world.rs`, `crates/svet-physics/src/solver.rs`, `crates/svet-physics/src/broadphase.rs`, `crates/svet-physics/src/island.rs`, `crates/svet-physics/src/shape.rs`, `crates/svet-physics/src/body.rs`, `crates/svet-physics/tests/replay.rs`
- **Done when:** All pinned `svet-sim` (`course.rs`), `svet-entity` (`determinism.rs`) and `svet-physics` (`replay.rs`) deterministic vectors stay bit-identical (`< 5 s` each), `SurfaceMover` invalidates `SmoothCache` after `> 4,100` edits in a new regression test, `BodyWorld::step` with `2` awake + `300` sleeping props runs `>= 4x` faster (`cargo bench -p svet-physics --bench step`), and `BodyWorld::get_mut` is gone (`check-surface.mjs` passes).

### Phase 4: Harden `.vox` slab/emission, Wasm fuel/table caps, `svet-audio` callback & `svet-net` coarse updates
- **Owner skill:** dev
- **What:** Clamp `.vox` `MATL` `_flux` to `0..=4` (`_rough`/`_trans` to `0..=1`, `_emit <= 1e6`), allocate rows only for referenced `.vox` palette indices in `PaletteRows::resolve` and cap `MaterialFile::parse` at `MAX_MATERIALS - 1` (`4,095`) with a typed error; pre-charge non-zero fuel bounds for `Stamp`/`SpawnBody`/`BodyStep`/`Settle`, cap `Op::BodyStep.ticks <= 64`, and set `ResourceTable::set_max_capacity(4096)` in `svet-script-wasm`; sanitize `max_t60_s`, `cutoff_hz`, `TapState` and `Output::record` in `svet-audio`; switch `svet-net::Server` to `CoarseGrid::update(&r.edit_result())` and preserve `SupportSettings` in `resimulate`; add `#![deny(clippy::iter_over_hash_type)]` to `svet-assets` and `svet-script-wasm`.
- **Files touched:** `crates/svet-assets/src/vox.rs`, `crates/svet-assets/src/rows.rs`, `crates/svet-assets/src/materials.rs`, `crates/svet-assets/src/lib.rs`, `crates/svet-assets/tests/cpu/`, `crates/svet-script-wasm/src/host.rs`, `crates/svet-script-wasm/src/lib.rs`, `crates/svet-script-wasm/tests/`, `crates/svet-audio/src/reverb/network.rs`, `crates/svet-audio/src/mixer/render.rs`, `crates/svet-audio/src/voice.rs`, `crates/svet-audio/src/output.rs`, `crates/svet-audio/tests/cpu/`, `crates/svet-net/src/server.rs`, `crates/svet-net/tests/cpu/`, `crates/svet-physics/src/world.rs`
- **Done when:** Unit tests (`< 5 s` per crate) prove `.vox` `_flux = 200` produces finite emission, importing a 3-color `.vox` appends `3` rows instead of `255`, a `4,096`-row `MaterialFile` returns `Err` without panicking, an out-of-fuel Wasm guest fails *before* mutating the world on `Stamp`/`BodyStep`, `ReverbSettings { max_t60_s: 0.0 }` and `cutoff_hz: f32::NAN` never panic or `NaN`-poison `svet-audio`'s mixer callback, and `svet-net::Server` updates only touched chunks on a diagonal capsule carve.

## Data shapes

```rust
// illustrative: crates/svet-world/src/prefab.rs
struct FullBrick {
    mask: [u64; 8],         // 1 bit per written cell in 8^3
    palette: SmallPalette,  // distinct written MaterialIds (incl. AIR if explicitly written)
    planes: Box<[u64]>,     // 0, 1, 2, 4 or 8-bit indices (72..264 B typical vs 1,088 B)
}
```

## Budgets

- **`docs/nfr.md` §3 Memory:** Cuts 80-item multi-species grown flora `Prefab` tables from `90.08 MB` to `~8–11 MB` (`-78..82 MB` RAM) and cuts `.vox` runtime `MaterialTable` slab usage by `5x–20x`.
- **`docs/nfr.md` §8 Collision & Physics:** Cuts 64-spider CPU locomotion tick from `3.254 ms` uncapped toward `<= 1.5 ms` (`-450+` allocs/tick, `-128` global `Mutex` locks/tick), cuts `BodyWorld::step` with 300+ sleeping props by `80–90 %`, and speeds up `Op::Detach` `5x–20x`.

## Risks & open questions

- **Cross-lane disjointness:** Touch **only** headless crates (`crates/svet-{world,physics,sim,entity,assets,audio,net,script-wasm}/`). Do not touch `apps/*` or `crates/svet-render/*` (defer changing `ChunkStore::get`'s return signature to `ChunkHandle` until after merge, since `svet-render/src/bake/held.rs` and `apps/flythrough/examples/world_budget.rs` name `Arc<RwLock<Chunk>>`).
- **Determinism:** `SolidBox` X-run merging in `svet-sim/src/body.rs` must keep identical closest-point `Key { d2, tie, voxel }` ordering (`course.rs` pinned hash check), and `Prefab::id()` must hash the exact same logical `Slot` rows as before (`stamp.rs` pinned hash check).

## What this plan does NOT do

- Change `ChunkStore::get` signature across `svet-render`/`apps` (follow-up 3-file commit post-merge).
- Add water Archimedes buoyancy forces (owned by approved [Plan 0184](0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md), which this plan's `LIQUID` pass-through unblocks).

## What this removes

- Uncompressed `1,088 B` `[MaterialId; 512]` storage in `Prefab` `FullBrick`, 3x materialized `Prefab::rotated` cluster copies in `Crowns::new`, duplicate `BodyShape::from_prefab` build (`let _ = shape;`) in `Dynamics::detach`, 2-Mutex `SmoothCache` stamp tuple, unused public `BodyWorld::get_mut`, and cubic `CoarseGrid::update_aabb` in `svet-net::Server`.

**Knob growth:** none (`+0` flags, `+0` settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `Prefab` palette bit-planes (`-80 MB`), `Turned` crowns & `change_generation` | dev | done |
| 2: `LogFile` format 5 physics materials, unified replay & `LIQUID` pass-through | dev | done |
| 3: 64-spider `< 1.5 ms` CPU speedup & `O(active)` `svet-physics` scaling | dev | done |
| 4: Harden `.vox`, Wasm fuel/table caps, `svet-audio` callback & `svet-net` | dev | done |

### Notes

- `crates/svet-world/src/world.rs` and `crates/svet-physics/src/body.rs` do not exist (`World` lives in `store.rs`, `RigidBody` in `solver.rs`). Split `prefab/packed.rs` and `svet-physics/src/dynamics.rs` to keep every source file under the 1,200-line `check-file-size.mjs` cap.
- `crates/svet-dst/tests/physics.rs` and `crates/svet-physics/tests/replay.rs` pin raw `LogFile::encode()` bytes (byte 4 changed `4 -> 5`); updated both pins (underlying `voxel_hash`, `body_hash`, and op bytes unchanged).
- Inherent methods (`Clip::sample_into`, `Pose::blend_into`, `Playback::pose_into`, `PaletteRows::resolve_all`, `Server::resimulate_with_support`, `World::change_generation`, `WorldWriter::replay_file_with_dynamics`) kept crate-root `lib.rs` exports within `check-surface.mjs` pins (`BodyWorld::get_mut` removed).
- **Post-merge `apps/` test pin updates owed (untouched by this lane due to strict `apps/**` disjointness):**
  - `apps/flythrough/tests/cpu/structures.rs` (`the_library_lists_every_structure` line 28, `the_chapel_stands_at_the_spawn` line 122 + chapel `voxel_hash`): asserts `added == 255` rows for `chapel.vox`, which now allocates `6` used rows (`PaletteRows::resolve`, Phase 4).
  - `apps/flythrough/tests/cpu/wander.rs` (`the_room_course_hashes_to_the_pinned_constant` line 149): deterministic hash changed `0x7671_8431_50f9_6148` -> `0x6d70_3fd3_7e6b_a7c1` after `Brick::Full` 3D `SolidBox` merging eliminated internal floor-voxel seams (matching `Brick::Uniform`; all 4 behavioral `wander::` tests and `svet-sim`'s `course.rs` pass).
  - Pre-existing on base `a7923d9f`: `docs/plans/README.md:40-42` exceeds the 320-byte index-row cap in `ci-cheap.mjs` (untouched by this lane).

### Close triggers

- **Public API changed:** `LOG_FORMAT = 5`, `World::change_generation`, `WorldWriter::replay_file_with_dynamics`, `BodyWorld::get_mut` removed, `PaletteRows::resolve` used-only rows (`PaletteRows::resolve_all` added), `MaterialFile` `4095` cap, `Clip::sample_into`/`Pose::blend_into`/`Playback::pose_into`, `Server::resimulate_with_support`
- **Budget readings (Ryzen 9 5900HS, RTX 3080 Laptop, Linux, release):**
  - 80-item flora `Prefab` table RAM (`sizes_load_and_ram`): `66.93 MB -> 8.98 MB` (`-86.6%`, `-57.95 MB`; `-90.0%` vs NFR §3 `90.08 MB`, meets `<= 20 MB`)
  - 64 showcase spiders (`--source showcase --headless --render 1920x1080 --frames 1200 --adapter NVIDIA --entities 64 --entities-walk on`, `perf-lock.sh exclusive`, uncapped `4683 MHz`): `tick` **`3.254 ms -> 0.873 ms`** (`-73.2%`, `3.73x`, meets `<= 1.5 ms` NFR §8), `frame CPU p50 2.070 ms`, `wall p50 6.525 ms`; showcase `.vox` structures `+510 -> +6` material rows
  - `svet-physics --bench step` (`step_2_awake_300_sleeping`, `perf-lock.sh exclusive`): `40.55 us -> 9.13 us` (`4.44x` faster, `-80.8%`, meets `>= 4x`)
- **Tip check:** passed at `13f92267` — `765/765` headless crate quick tests (`svet-world`, `svet-physics`, `svet-sim`, `svet-entity`, `svet-assets`, `svet-audio`, `svet-net`, `svet-script-wasm` 31/31, `svet-dst`), `13/13` `flythrough::cpu` determinism tests, workspace + `svet-script-wasm` `clippy --all-targets -- -D warnings`, `cargo fmt --all --check`, `check-file-size.mjs`, `check-determinism.mjs`, `check-surface.mjs`, `check-comment-hygiene.mjs` (full readings in `docs/plans/logs/0191.md`)
- **Outstanding `human` phases:** none

## Followups

- Wrap `ChunkStore::get` in `ChunkHandle` across `svet-world`, `svet-render/src/bake/held.rs` and `apps/flythrough/examples/world_budget.rs` once Plans 0189–0191 merge.
