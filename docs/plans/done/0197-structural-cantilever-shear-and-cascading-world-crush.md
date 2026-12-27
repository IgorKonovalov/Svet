# 0197: Structural cantilever shear and cascading world crush

> **Status:** done 2026-12-27 (clean after Mode 4 review; 45-deg corbel cantilever shear, voxel-hinge felling, momentum-conserving world crush and 720-axis sparse detachment landed with 0 knobs)
> **Created:** 2026-12-25
> **Milestone:** M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0139 (accepted), ADR-0137 (accepted), ADR-0138 (proposed), ADR-0127, ADR-0008
> **Runs:** Headless CPU Physics lane after Plans 0194 and 0195 (pairs visually with Plan 0196 GPU micro-rubble)

## TL;DR

Build Physics Slice 3 across `svet-world`, `svet-physics`, `svet-net` and `svet-script-wasm` ([ADR-0139](../../adrs/0139-edit-triggered-corbel-cone-cantilever-shear-and-momentum-conserving-world-crush.md)): add an edit-triggered `45 deg`-corbel-cone integer cantilever-shear and partial-brick voxel-hinge solver (`svet_world::stress`) so blowing out a bridge-linked tower's base snaps the overloaded bridge abutment and chopping a felling wedge two-thirds through a tree trunk snaps only the thin wood hinge (leaving the stump and `0.8 m` floor bricks intact while sparing untouched Gothic vaults and arches), and add momentum-conserving `RigidBody`-into-world impact crushing in `Dynamics::body_step` so heavy falling towers plow through weaker static roofs and lower bridges into cascading secondary collapses (`+0` new wire op kinds, `+0` knobs).

## Context & decision

Boolean 6-connectivity (`find_unsupported`) leaves a `1,000`-ton stone tower floating horizontally from a narrow bridge once its base pier is destroyed and lets a `3`-voxel wood sliver hold up a `25 m` tree, while `inv_mass = 0` terrain contacts stop a falling `500`-ton tower dead on a `2`-voxel wooden roof. Per [ADR-0139](../../adrs/0139-edit-triggered-corbel-cone-cantilever-shear-and-momentum-conserving-world-crush.md), `svet_world::stress` evaluates `45 deg`-arch-safe cantilever moments around edited cells (yielding `ShearFailure { seam, cells }` executed via existing `Op::Edit` + `Op::Detach`), and `Dynamics::body_step` crushes overloaded static world bricks while refunding post-fracture momentum and reporting `BodyStepResult::edit_result()` for automatic `CoarseGrid` updates and cascading `collapse` checks (draft guesses: `45 deg` corbel cone, `MAX_SHEARS_PER_QUERY = 4`, `MAX_CRUSHES_PER_TICK = 4`).

```mermaid
flowchart LR
  subgraph world["svet-world (stress.rs)"]
    CONE["Edit-seeded 45-deg corbel DAG\nlever L_h = 0 in arch cone"]
    NECK["Subtree W & moment M vs\nneck/voxel-hinge strength"]
  end
  subgraph logic["Logic (native / Wasm)"]
    SEAM["Op::Edit(ragged seam)\n-> Op::Detach(cells)"]
    CASCADE["step.aabb -> collapse()\nsecondary detachment"]
  end
  subgraph phys["svet-physics (crush.rs)"]
    CRUSH["World normal_impulse > strength*area\ncarve crater + refund (J_stop - J_break)\n+ RubbleBurst + BodyStepResult::edit_result()"]
  end
  CONE --> NECK
  NECK --> SEAM
  SEAM --> CRUSH
  CRUSH --> CASCADE
  CASCADE --> CONE
```

## Implementation phases

### Phase 1: Walking skeleton — `45 deg`-corbel-cone cantilever shear and voxel-hinge felling in `svet-world`
- **Owner skill:** dev
- **What:** Add `crates/svet-world/src/stress.rs` (`StressSettings`, `ShearFailure`, `find_overstressed_with_stats`) for edit-seeded `45 deg` corbel-cone lever routing, bottleneck shear/moment checks and partial-brick voxel-hinge failure, and sweep attached `< 64`-voxel non-empty fringe bricks lacking a supported path into detached outputs (`0` Swiss-cheese remnants).
- **Files touched:** `crates/svet-world/src/{lib,stress,support}.rs`, `crates/svet-world/tests/cpu.rs`, `crates/svet-world/tests/cpu/stress.rs`, `crates/svet-world/benches/collapse.rs`, `scripts/surface/svet-world.txt`
- **Done when:** `check-determinism.mjs`, `check-surface.mjs` and `check-file-size.mjs` (`support.rs` & `stress.rs` `< 1,200` lines) exit `0`; in `crates/svet-world/tests/cpu/stress.rs` (`< 2 s`), (1) a two-pier stone bridge + right-hand tower (`40` voxels tall) connected sideways to a left cliff castle stands intact (`0` failures) on nearby non-structural edits, but carving out the right tower's base pier produces a `ShearFailure` whose `seam` snaps the left bridge abutment and whose `cells` detach the bridge + tower once `seam` applies; (2) a two-pier `45 deg` Gothic arch/vault (`24`-voxel span) and an untouched `apps/castle` church chunk report `0` false shear failures; and (3) carving a `2/3`-diameter felling wedge at `z = 4..6` in a `6`-voxel-radius `30 m` tree trunk with sparse `< 64`-voxel outer foliage/twig bricks snaps only the `z = 5` wood hinge, includes `100 %` of attached `< 64`-voxel canopy/spire fringe bricks (`0` floating voxels left above `z = 6`), and leaves the rooted stump `z = 0..4` and ground bricks `100 %` untouched after `seam + Detach`.

### Phase 2: Momentum-conserving `RigidBody`-into-world impact crushing in `svet-physics`
- **Owner skill:** dev
- **What:** Add `crates/svet-physics/src/crush.rs` inside `Dynamics::body_step`: when a body-vs-world contact's `normal_impulse` exceeds static voxel `Material::strength` * contact area (`!INDESTRUCTIBLE`, `<= 4` crushes/tick), carve a ragged impact crater in `WorldWriter`, refund `(J_stop - J_break)` velocity onto the body, emit `RubbleBurst`s, and populate `BodyStepResult::edit_result()`.
- **Files touched:** `crates/svet-world/src/{log,wire}.rs`, `crates/svet-world/tests/cpu/log.rs`, `crates/svet-physics/src/{lib,crush,dynamics,world}.rs`, `crates/svet-physics/tests/crush.rs`, `crates/svet-script-wasm/src/host.rs`
- **Done when:** `check-determinism.mjs` and `check-file-size.mjs` exit `0`; non-crushing `BodyStepResult` wire round-trips stay compact (`+1 B` zero count) while crushing `BodyStepResult` round-trips `(crushed, touched, aabb)` and returns them from `OpResult::edit_result()`; in `crates/svet-physics/tests/crush.rs` (`< 3 s`), a heavy `16^3` stone tower block (`density = 2_600`, `strength = 1_800`) dropped `10 m` onto a `2`-voxel wooden roof (`strength = 220`) or weak `4`-voxel lower bridge (`strength = 350`) smashes straight through the roof/bridge while retaining `>= 55 %` of its pre-impact downward speed and conserving `100 %` of removed roof voxels in `BodyStepResult::crushed` (`== drain_rubble_bursts` counts), whereas dropping onto `INDESTRUCTIBLE` bedrock or thick `strength = 2_600` foundation stone crushes `0` voxels.

### Phase 3: `Host::overstressed` (`logic.wit`), cascading `DigLogic` demolition and `svet-dst` invariants
- **Owner skill:** dev
- **What:** Expose `Host::overstressed` across `svet-net` and `svet-script-wasm` (`logic.wit`), wire `seam + Detach`, lateral toppling hinge `ang_vel`, oversized-crown/spire rigid sub-body partitioning (avoiding instant vertical drop) and `step.aabb -> collapse` cascading demolition in `apps/flythrough/logic`, and extend `svet-dst`.
- **Files touched:** `crates/svet-net/src/{logic,server,world_host}.rs`, `crates/svet-script-wasm/{wit/logic.wit,src/host.rs}`, `apps/flythrough/logic/src/lib.rs`, `apps/flythrough/src/{edits.rs,structures/staged.rs}`, `crates/svet-dst/src/{world_steps,invariants}.rs`, `crates/svet-dst/tests/physics.rs`, `scripts/surface/svet-net.txt`
- **Done when:** `crates/svet-net/src/server.rs` stays `< 1,200` lines (`TickHost::apply_seq` updates `self.coarse` automatically via `BodyStepResult::edit_result()`); native vs Wasm `equality.rs` (`cargo test -p svet-script-wasm`) passes bit-identical two-tier bridge/roof cascade and tree-felling scenarios (an upper stone block detached by pier shear falls onto a lower wooden span, crushes its middle, and triggers secondary `Op::Detach` of the lower span's broken halves!); and `crates/svet-dst/tests/physics.rs` (`< 5 s`) passes `8` seeded shear + crush + replay runs with `0` `Desync` errors and `CoarseGrid::build(&world) == *server.coarse()`.

### Phase 4: Owner Linux window on tree felling, bridge-tower shear and cascading roof obliteration
- **Owner skill:** human
- **What:** Run `flythrough` on Linux across `--source outdoor --woods sizes` (chopping felling wedges into giant/tall trees so trunks snap at the hinge and topple off-grid), `--source outdoor --castle` (undercutting gatehouse/buttress piers and dropping upper towers onto lower roofs/courtyards), and `--source ruins` (collapsing multi-story ruin arches onto lower floors).
- **Files touched:** `docs/plans/logs/0197.md`
- **Done when:** The owner confirms untouched castle vaults, flying buttresses and canyon arches stand `100 %` stable until undercut, notched or severed trees and Gothic spires detach whole with `0` floating Swiss-cheese leaf/filigree remnants and topple sideways with natural rigid-body angular momentum instead of dropping straight down momentarily, cantilevered masonry spans shear and tip instead of floating, and heavy falling towers smash through weaker roofs below into multi-scale rubble in `docs/plans/logs/0197.md`.

### Phase 5: Whole-wood single-body felling, split-brick floating-remnant fix, `ADR-0139` acceptance and NFR readings
- **Owner skill:** dev
- **What:** Merge `plan-0195` Phase 5, raise sparse single-body detach limits so trees and church spires topple as one intact rigid body pivoting from the stump hinge, retain all unanchored components in `retain_isolated_component_if_split` plus post-detach `unsupported` sweep (`0` floating boughs/piers/half-trunks), accept `ADR-0139`, pin replay hashes, and record Ryzen 9 5900HS `collapse`/`step` benchmarks in `docs/nfr*`.
- **Files touched:** `crates/svet-physics/src/{dynamics,world}.rs`, `crates/svet-physics/{benches/step.rs,tests/}`, `crates/svet-script-wasm/src/host.rs`, `apps/flythrough/logic/src/lib.rs`, `crates/svet-dst/tests/physics.rs`, `docs/adrs/0139-edit-triggered-corbel-cone-cantilever-shear-and-momentum-conserving-world-crush.md`, `docs/adrs/README.md`, `docs/nfr.md`, `docs/nfr/{04-edits,08-collision-and-coarse-grids}.md`, `docs/plans/logs/0197.md`
- **Done when:** In `svet-physics`, `flythrough-logic` and `svet-script-wasm` tests (`<= 3 s`), (1) chopping a felling notch in a `25–40 m` (`250–400`-voxel) multi-bough tree detaches the entire crown + trunk above the stump as **one single `BodyKind::Prop` rigid body** pivoting about its stump fulcrum (`lin_vel = omega x (com - hinge)`) with `0` standing half-trunk remnants and `0` floating boughs/leaves above the stump, (2) severing a hollow multi-pier Gothic belfry spire detaches `100 %` of unanchored piers/filigree (`retain_isolated_component_if_split` keeps all unanchored components, never discarding non-`best` piers, and post-detach `unsupported` sweep leaves `0` floating voxels), and (3) multi-part partitions never treat co-detaching sibling cells as external world anchors; workspace gate, `cargo test -p svet-script-wasm` and `ci-cheap.mjs` (`22/22`) exit `0`; `cargo bench -p svet-world --bench collapse` runs `find_overstressed` in `< 1.0 ms` (`find_unsupported + find_overstressed < 1.5 ms`); and non-crushing `64`-body `step` stays `<= 1.50 ms` median.

## Data shapes

```rust
// illustrative: crates/svet-world/src/stress.rs (100 % integer, deterministic)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StressSettings {
    pub support: SupportSettings, // solid_min = 64, max_region = 4096, boundary_anchors
    pub shear_scale: u32,         // calibrated dead-weight vs (voxels * strength) factor
    pub bend_scale: u32,          // calibrated cantilever moment vs (depth * voxels * strength)
    pub max_shears: u8,           // cap per query (default 4)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShearFailure {
    pub seam: EditOp,             // 1..=2-voxel ragged fracture cut across over-stressed neck/hinge
    pub cells: Vec<CellCoord>,    // cantilevered region detached once seam severs 6-connectivity
    pub wood_prop: bool,          // true when dominant material is timber/wood (-> BodyKind::Prop log)
}

// illustrative: crates/svet-world/src/log.rs (extended BodyStepResult; +1 zero byte when no crush)
pub struct BodyStepResult {
    pub active_bodies: u32,
    pub active_islands: u32,
    pub contacts_solved: u32,
    pub state_hash: u64,
    pub pending_settle: Vec<u32>,
    pub crushed: Vec<(MaterialId, u32)>,          // static world voxels smashed by heavy impacts
    pub touched: Vec<ChunkCoord>,                 // fed into OpResult::edit_result() -> CoarseGrid
    pub aabb: Option<(VoxelCoord, VoxelCoord)>,   // triggers secondary collapse() in Logic
}
```

## Budgets

- **`docs/nfr.md` §4 Collapse (`find_unsupported < 1.0 ms`):** `find_overstressed` runs only over the edit-seeded `<= 4,096`-cell coarse neighbourhood (`337–395 us` today for `find_unsupported`) and inspects voxel masks only on partial edit-adjacent hinge bricks (`<= 27` bricks), targeting `< 1.0 ms` standalone and `< 1.5 ms` combined on Ryzen 9 5900HS (`cargo bench -p svet-world --bench collapse`).
- **`docs/nfr.md` §8 Physics (`64` active bodies `<= 1.50 ms`):** World-crush checks inspect only `body_a == None` manifolds whose `normal_impulse` exceeds a fast coarse pre-filter (`> min_strength * FIXED_ONE`), adding `~0 us` on ordinary resting/bouncing ticks and capping world carves to `MAX_CRUSHES_PER_TICK = 4` during tower collapses.
- **`docs/nfr.md` §6 Determinism:** Integer BFS topological accumulation (`CellCoord` ascending tie-breaks, zero `HashMap` iteration order) and `i128` momentum-refund math pinned across native and Wasm in `svet-dst`.

## Risks & open questions

- **Generated arches, flying buttresses and wide tree boughs self-shearing on minor edits:** Phase 1 tests `apps/castle` church rib vaults + flying buttresses, `apps/ruins` canyon arches, and `apps/flythrough` giant broadleaf boughs explicitly before Phase 3 enables `overstressed` in `DigLogic`, calibrating `shear_scale` and `bend_scale` so intact spans carry `>= 3x` safety margin until a primary pier or trunk cross-section is >50 % severed.
- **Runaway multi-story crush cascades in a single tick:** Capping `MAX_CRUSHES_PER_TICK = 4` and `MAX_SHEARS_PER_QUERY = 4` spreads a 40 m tower's plow-through naturally across consecutive 60 Hz ticks (matching real gravity fall speed `~0.15–0.30 m/tick`!) instead of spiking a single frame.
- **File-size caps (`support.rs` `1,068` lines, `server.rs` `1,189` lines):** Keep all cantilever DAG and hinge math in `crates/svet-world/src/stress.rs` and world-crush math in `crates/svet-physics/src/crush.rs`; `BodyStepResult::edit_result()` updates `Server::coarse` with `0` extra lines in `server.rs`.

## What this plan does NOT do

- **Background/spontaneous collapse on unedited generated chunks:** Stress is strictly edit- and impact-driven; world generators remain free to author dramatic fantasy overhangs until carved or struck.
- **Two-way `svet-sim` character pushing/riding, swept CCD projectiles, joints/ragdolls or cellular fluids:** Tracked as Physics Slices 4–6 in `docs/backlog/world-and-streaming.md`.

## What this removes

- Retires the artificial infinite-strength `inv_mass = 0` wall behaviour on destructible static bricks struck by high-momentum `RigidBody` collapses, and eliminates floating sideways-cantilevered towers and un-fellable notched trees.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-26 | owner | 1, 3, 4 | Sweep attached `< 64`-voxel non-empty fringe bricks (`leaves`, `bark`, `spire` filigree) into detached regions (`0` floating Swiss-cheese remnants), add deterministic lateral toppling hinge `ang_vel`, and partition oversized trees/spires into rigid sub-bodies instead of instant vertical drop. |
| 2026-12-27 | orchestrator | 1, 3 | Taken on recommendation: apply `< 64`-voxel fringe sweep in `SupportSettings::find_unsupported_or_disconnected_with_stats` (plus `staged::collapse_after_erases`) and `find_overstressed_with_stats`, keeping `ADR-0016` `find_unsupported` + `drop_region_through` sliver hashes intact. |
| 2026-12-27 | owner | 3, 4, 5 | Session 3 window (`live/session3.sh` Runs 8 & 9): church nave roof-crush cascade approved; required whole-tree single-body rigid wood toppling around the stump fulcrum (raising sparse body axis/cell caps so trees are not sliced into falling stone blocks) and fixing `retain_isolated_component_if_split` + post-detach `unsupported` sweep so `0` half-trunks, boughs or hollow spire piers remain floating. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `45 deg`-corbel-cone cantilever shear and voxel-hinge felling in `svet-world` | dev | done (2026-12-27) |
| 2: Momentum-conserving `RigidBody`-into-world impact crushing in `svet-physics` | dev | done (2026-12-27) |
| 3: `Host::overstressed` (`logic.wit`), cascading `DigLogic` demolition and `svet-dst` invariants | dev | done (2026-12-27) |
| 4: Owner Linux window on tree felling, bridge-tower shear and cascading roof obliteration | human | done (2026-12-27, `live/session3.sh` Runs 8 & 9; roof-crush crater approved; whole-wood single-body tree toppling & zero-floating-remnant fixes moved to Phase 5) |
| 5: Whole-wood single-body felling, split-brick floating-remnant fix, `ADR-0139` acceptance and NFR readings | dev | done (2026-12-27) |

### Notes

- **Phase 5 & Mode 4 deviations (same-crate / file-size / cap hygiene, loosening no bar/API/ADR):**
  - Raised `SupportSettings::DEFAULT.max_region` (`4096 -> 8192`), `MAX_DETACH_AXIS` (`128 -> 1024`) and `MAX_DETACH_VOXELS` (`65_536 -> 1_048_576`) in `crates/svet-world/src/support.rs`, matching `svet-physics`'s sparse `MAX_BODY_AXIS = 720` / `MAX_BODY_BRICKS = 3072` / `MAX_BODY_SOLID_VOXELS = 1_572_864` caps and `apps/flythrough/logic`'s `MAX_DETACH_CELLS = 3072` / `MAX_PART_CELL_SPAN = 90` / `MAX_PARTITION_BODIES = 4`, so `15–60 m` giant trees and Gothic spires topple whole while `Op::Remove` fallbacks chunk to `<= WorldLimits::DEFAULT.region_cells_max` (`4096`).
  - Replaced `Prefab::from_fn` with `SparseBricks` in `crates/svet-physics/src/carve.rs` and cached OBB world AABBs in `crates/svet-physics/src/manifold.rs` per the Phase 5 sparse-allocation audit.
  - Extracted hinge-last partition helpers to `apps/flythrough/logic/src/partition.rs` to keep `apps/flythrough/logic/src/lib.rs` under the `1,200`-line file-size cap (`1,092` lines), and kept staged-structure `Erase` demolition's `MAX_DETACH_CELLS = 48` constant local to `apps/flythrough/src/structures/staged.rs`.

### Close triggers

- **Public API changed:** `svet_world::{StressSettings, ShearFailure, find_overstressed, find_overstressed_with_stats, BodyStepResult}` (`crushed`, `touched`, `aabb`), `svet_net::Host::overstressed` (`logic.wit`)
- **Budget readings:** Ryzen 9 5900HS (`1b1690a79`, `perf-lock.sh exclusive`, uncapped `4245 -> 3518 MHz`, `92 -> 85 C`, load `3.06 -> 2.44` loaded: indicative): `collapse` `find_overstressed` **`477.23 µs`** (`< 1.0 ms`), `find_unsupported + find_overstressed` **`858.84 µs`** (`< 1.50 ms`); `step` `step_64_active_colliding` **`1.3330 ms`** (`<= 1.50 ms`), `step_world_crush_16` **`46.850 µs`**; §6 pins `0xd148_2e33_ff55_1ac6` (`svet-physics::replay`) & `0x0a21_238b_b6dc_81f1` (`svet-dst::physics`)
- **Tip check:** Mode 4 close gate exit `0` at `c44c1f95c` (`5/5` `svet-dst::physics`, `33/33` `svet-script-wasm`, `7/7` sole lavapipe gate via `test-changed.mjs --profile gate --sole --since main`, `cargo deny check`, `22/22` `ci-cheap.mjs`; `+0` lines in `svet-render`/WGSL on top of `main`'s `2606/2606` workspace gate)
- **Outstanding `human` phases:** none

## Followups

- Physics Slices 4–6 (`svet-sim` character coupling + CCD projectiles, joints/ragdolls, and `ADR-0094` cellular fluids) in [`docs/backlog/world-and-streaming.md`](../../backlog/world-and-streaming.md).
