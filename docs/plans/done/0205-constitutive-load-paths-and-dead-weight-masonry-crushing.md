# 0205: Constitutive load paths and dead-weight masonry crushing

> **Status:** done 2026-12-28 (constitutive compressive/tensile/hardness rows, tributary pier-crush & arch equilibrium DAG, spire buckling, >=70% collapse mass retention and parapet/island snap)
> **Created:** 2026-12-27
> **Milestone:** M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0144 (accepted), ADR-0139, ADR-0138 (accepted), ADR-0137, ADR-0127, ADR-0065
> **Runs:** Headless CPU Physics lane after Plans 0195 and 0197 (closed) and Plan 0196

## TL;DR

Upgrade structural collapse and rigid-body destruction across `svet-world`, `svet-assets` and `svet-physics` to first-principles constitutive mechanics ([ADR-0144](../../adrs/0144-constitutive-material-mechanics-directed-load-paths-and-dead-weight-crushing.md)): split scalar `Material::strength` and unused float `hardness` into integer `hardness`, `compressive_strength` and `tensile_strength` (`LOG_FORMAT = 7`, calibrated `.rig` material tables, retiring `is_wood_name`), solve an edit-seeded directed tributary load-path DAG (`compute_load_graph`: *"which structure part supports what"*) so overloaded stone piers crush under redirected dead weight and unbraced blast-edge slivers collapse while oak trusses hold, combine contact restitution by series hardness compliance clamped to zero at compressive yield (`0` bouncing boulders), and add mid-topple falling-chimney flexural buckling plus contact-patch and bridging dead-weight comminution so falling `30 m` stone spires break mid-air and crush into small `Debris` boulders and [Plan 0196](0196-gpu-micro-rubble-litter-and-contact-events.md)'s `64K` GPU micro-rubble talus while felled trees topple whole (`+0` wire op kinds, `+0` knobs).

## Context & decision

Under [Plans 0195](0195-off-grid-prop-carving-fracture-and-paging.md)–[0197](0197-structural-cantilever-shear-and-cascading-world-crush.md), a single scalar `Material::strength` made stone twice as strong in bending as oak, boolean `is_vertically_grounded` columns left overloaded single piers and thin blast-edge slivers standing without knowing what dead weight they carried, and detached `30 m` castle spires leaned down intact as bouncing rigid monoliths. Per [ADR-0144](../../adrs/0144-constitutive-material-mechanics-directed-load-paths-and-dead-weight-crushing.md), we separate `compressive_strength`, `tensile_strength` and `hardness`, route conserved tributary dead weight top-down through `45..60 deg` thrust and cantilever paths in `O(local_subgraph)`, and comminute buckling/impacting/overburdened brittle masonry into small `Debris` + conserved `RubbleBurst`s (draft guesses: `MAX_BUCKLES_PER_TICK = 4`, `MIN_BUCKLE_SPAN = 24` voxels, `MAX_COMMINUTED_AXIS = 64` voxels on crushed masonry).

```mermaid
flowchart LR
  subgraph world["svet-world (material.rs, stress/load_graph.rs)"]
    MAT["Material (LOG_FORMAT = 7)\ndensity, hardness, sigma_c, sigma_t, e"]
    DAG["Directed tributary load DAG\nw(u) -> tributary_w, thrust_xy, moment"]
    FAIL["Pier crush (sigma_c) | Arch thrust &\ncantilever/sliver snap (sigma_t)"]
  end
  subgraph phys["svet-physics (solver, crush, buckle, fracture)"]
    REST["Series-hardness restitution\n+ yield-clamped e = 0 + H gouge"]
    BUCK["Mid-topple shaft buckling (sigma_t)\n+ bridging/overburden crush"]
    COMM["Contact-patch comminution -> small\nDebris + Plan 0196 64K RubbleBurst"]
  end
  MAT --> DAG --> FAIL --> BUCK
  MAT --> REST --> COMM
  BUCK --> COMM
```

## Implementation phases

### Phase 1: Walking skeleton — constitutive `Material` rows (`LOG_FORMAT = 7`, `.rig`), tributary pier-crush and keystone arch equilibrium
- **Owner skill:** dev
- **What:** Replace scalar `Material::strength` and float `hardness` with integer `hardness`, `compressive_strength` and `tensile_strength` (`LOG_FORMAT = 7`, `.rig` tables), delete `is_wood_name`, and build a localized tributary load-path and opposing-arch thrust solver (`stress/load_graph.rs`) catching pier/keystone-neck crushing, 4-hinge keystone/abutment bridge collapse and blast-edge sliver failure.
- **Files touched:** `crates/svet-world/src/{lib,material,log,stress}.rs`, `crates/svet-world/src/stress/{load_graph,hinge}.rs`, `crates/svet-world/tests/cpu/{log,edits,stress,load_graph}.rs`, `crates/svet-assets/src/materials.rs`, `crates/svet-assets/tests/cpu/materials.rs`, `crates/svet-physics/src/{shape,crush}.rs`, `apps/flythrough/src/scene.rs`, `apps/{castle,flythrough,notre-dame,ruins,atoll}/assets/materials.txt`, `apps/flythrough/tests/cpu/anatomy.rs`, `scripts/check-surface.mjs`
- **Done when:** `check-determinism.mjs`, `check-surface.mjs` and `check-file-size.mjs` (`< 1,200` lines) exit `0`, and `is_wood_name` is gone from `crates/`; `.rig` parse/canonical round-trips and `LogFile` formats `4..=7` backward-decode tests (`< 1 s`) pin `hardness`, `compressive_strength` and `tensile_strength`; and in `crates/svet-world/tests/cpu/load_graph.rs` (`< 2 s`), (1) an intact 4-pier ashlar belfry (`density = 2450, sigma_c = 2600, sigma_t = 190`) conserves tributary dead weight across its 4 piers to the single unit (`sum(anchor_loads) == total_weight`) with `0` failures alongside untouched `apps/castle` and `apps/notre-dame` vaults/buttresses, (2) carving out 3 of the 4 piers redirects `> 90 %` of belfry `tributary_weight` onto the lone ashlar pier and emits a compressive pier-crush `ShearFailure` (`wood_prop == false`), whereas an identical lone wrought-iron pier (`sigma_c = 6500`) holds (`0` failures), (3) a `32 m` (`320`-voxel) shallow stone arch bridge (`rise = 64` voxels, slope `< 45 deg` across the central `160` voxels) stands with `0` failures when intact or when a `20`-voxel parapet hole is carved above the deck, yet thinning the crown keystone by `80 %` crushes the remaining keystone neck under concentrated horizontal thrust `|H| > sigma_c * area` and severing either the keystone or one bank's springer abutment drops counter-thrust to `0` and collapses both half-spans (`0` floating half-bridges), (4) mining a cavern roof to near-limit (`utilization_permille` in `750..999`, `0` failures yet) and stamping a vertical timber shoring post beneath the crown reroutes tributary load into the post and drops roof `utilization_permille` by `>= 40 %` (while chopping out that shoring post + one more pillar notch crosses `>= 1000` into cave-in), and (5) a `24`-voxel horizontal oak cantilever (`density = 720, sigma_t = 1800`) holds while an identical limestone cantilever or an unbraced `24`-voxel-tall, `3 x 3`-voxel blast-edge stone sliver snaps cleanly (`0` standing needles).

### Phase 2: Series-compliance inelastic restitution and `hardness`-gated contact indentation
- **Owner skill:** dev
- **What:** Replace `max(a, b)` contact restitution in `svet-physics` with series hardness-compliance restitution clamped to zero at compressive yield, and gate world and body impact indentation in `crush.rs` by striker-vs-target `hardness` so stone thuds dead into earth while hard strikers gouge softer masonry.
- **Files touched:** `crates/svet-physics/src/{shape,manifold,solver,crush}.rs`, `crates/svet-physics/tests/{constitutive,crush}.rs`
- **Done when:** `check-determinism.mjs` and `check-file-size.mjs` (`manifold.rs < 1,200` lines) exit `0`; in `crates/svet-physics/tests/constitutive.rs` (`< 2 s`), (1) dropping an ashlar block (`hardness = 600, restitution = 8`) from `5 m` onto packed earth (`hardness = 45, restitution = 0`) or yielding masonry produces `0` upward rebound (`post-impact lin_vel.z <= 0`, sleeping within `12` ticks), whereas a soft elastic sphere (`hardness = 40, restitution = 210`) dropped onto the same ashlar floor rebounds to `>= 55 %` drop height and a small oak prop (`hardness = 210, restitution = 24`) clatters once (`< 10 %` height) before sleeping, and (2) an iron/basalt striker (`hardness >= 950`) dropped `10 m` onto limestone/wood (`hardness <= 550`) carves an impact crater while an equal-mass soft earth clod (`hardness = 45`) dropped `10 m` onto `hardness = 600` ashlar carves `0` ashlar voxels.

### Phase 3: Mid-topple self-weight chimney buckling and progressive dead-weight comminution
- **Owner skill:** dev
- **What:** Add `crates/svet-physics/src/buckle.rs` for mid-topple transverse self-weight flexural buckling and bridging-overburden crushing on awake slender bodies, and upgrade `fracture.rs` to contact-patch compressive comminution plus Brazilian tensile splitting into small `Debris` chunks and conserved `10 cm` `RubbleBurst`s.
- **Files touched:** `crates/svet-physics/src/{lib,buckle,fracture,world}.rs`, `crates/svet-physics/tests/{buckle,fracture}.rs`, `crates/svet-script-wasm/tests/cpu/equality.rs`, `crates/svet-dst/src/{world_steps/physics.rs,invariants.rs}`, `crates/svet-dst/tests/physics.rs`
- **Done when:** `check-determinism.mjs` and `check-file-size.mjs` exit `0`; in `crates/svet-physics/tests/buckle.rs` (`< 3 s`), a severed `30 m` (`300`-voxel-tall, `24 x 24` ashlar+rubble-core) stone spire (`density = 2450, sigma_c = 2600, sigma_t = 190`) tipping from vertical buckles mid-fall before `45 deg` tilt into `>= 3` cascading drums and comminutes on ground/wall impact and bridging self-weight so **zero** resting `Debris` body exceeds `64` voxels along any axis, `0` intact leaning spire monoliths survive, and `100 %` of per-material voxels are conserved across `(surviving_debris + crushed_world + rubble_bursts)`, whereas a felled `30 m` oak/conifer tree (`density = 680, sigma_c = 1300, sigma_t = 1750`) topples to rest across a `6 m` trench as **one intact `BodyKind::Prop` log** (`0` buckles); and native vs Wasm `equality.rs` plus `8` seeded `svet-dst` scenarios pass with `0` `Desync` or voxel-loss errors.

### Phase 4: Owner Linux window on arch-bridge keystones, spire buckling, pier crushing and rubble talus
- **Owner skill:** human
- **What:** Run `flythrough` on Linux across `--source ruins`, `--source outdoor --castle` and `--source outdoor --woods sizes` to judge stone arch-bridge keystone vs parapet edits, tributary pier crushing, mid-air spire buckling, dead-weight rubble comminution, and intact timber log felling.
- **Files touched:** `docs/plans/logs/0205.md`
- **Done when:** Watching a wide stone arch bridge in `--source ruins`, Session 4 Run 6's castle west-spire breach, 3-of-4 belfry pier undercuts, courtyard boulder drops (with [Plan 0196](0196-gpu-micro-rubble-litter-and-contact-events.md) micro-rubble active) and `30 m` forest tree felling on Linux, the owner confirms in `docs/plans/logs/0205.md`: (1) carving a bridge parapet leaves the bridge intact while cutting/thinning the crown keystone or one abutment collapses the entire span, (2) no thin unbraced stone slivers remain standing beside breaches and overloaded single piers crush under superstructure weight, (3) falling stone spires buckle mid-air and crush dead without bouncing into small boulders + `5/10 cm` rubble piles (`0` leaning `30 m` stone tubes), and (4) felled trees still topple whole as coherent logs.

### Phase 5: Threshold tuning, `ADR-0144` acceptance, replay pins and NFR §4, §6 and §8 readings
- **Owner skill:** dev
- **What:** Merge `Plan 0196` and apply Phase 4 polish (retain `70–80 %` of collapsed spire/tower mass across substantial `Debris` masonry blocks + settled `Op::Settle` / `Op::Fill` world talus mounds alongside `Plan 0196` GPU chips so fallen towers never vanish on impact, and snap thin upper breach lips), accept `ADR-0144`, pin replay vectors, and record Ryzen 9 5900HS `collapse`/`step` benchmarks.
- **Files touched:** `crates/svet-world/src/stress/`, `crates/svet-world/tests/`, `crates/svet-world/benches/collapse.rs`, `crates/svet-physics/src/{buckle,fracture,crush,world}.rs`, `crates/svet-physics/{benches/step.rs,tests/}`, `crates/svet-script-wasm/tests/cpu/equality.rs`, `crates/svet-dst/tests/physics.rs`, `apps/flythrough/src/{edits.rs,rubble.rs,entities/bodies.rs,run/edit.rs}`, `docs/adrs/0144-constitutive-material-mechanics-directed-load-paths-and-dead-weight-crushing.md`, `docs/adrs/README.md`, `docs/nfr.md`, `docs/nfr/{04-edits,08-collision-and-coarse-grids}.md`, `docs/plans/logs/0205.md`
- **Done when:** Workspace gate, `cargo test -p svet-script-wasm` and `ci-cheap.mjs` (`23/23`) exit `0`; `cargo bench -p svet-world --bench collapse` under exclusive perf lock on Ryzen 9 5900HS runs `compute_load_graph + find_overstressed` in `< 1.0 ms` (`find_unsupported + find_overstressed < 1.50 ms`); and `cargo bench -p svet-physics --bench step` holds `64` active colliding bodies `<= 1.50 ms` median and `128` sleeping bodies `< 10 us`.

## Data shapes

```rust
// illustrative: crates/svet-world/src/material.rs (LOG_FORMAT = 7; 100% integer mechanics)
pub struct Material {
    // ... visual & acoustic fields ...
    pub density: u16,              // kg/m^3 mass per voxel (default 1000)
    pub hardness: u16,             // surface indentation resistance (default 200; replaces unused f32)
    pub friction: u8,              // Coulomb mu in 1/256 (default 128)
    pub restitution: u8,           // elastic bounce in 1/256 below yield (default 12; stone 4..10, earth 0..2)
    pub compressive_strength: u16, // 10 kPa bearing & impact crush capacity (default 1000; stone ~2600)
    pub tensile_strength: u16,     // 10 kPa bending, arch & buckle capacity (default 250; stone ~190, oak ~1800)
    pub debris: MaterialId,
    pub liquid: Option<LiquidOptics>,
}

// illustrative: crates/svet-world/src/stress/load_graph.rs ("which structure part supports what")
pub struct LoadCell {
    pub cell: CellCoord,
    pub self_weight: u64,          // sum(voxel_density) in this brick
    pub tributary_weight: u64,     // total conserved superstructure weight routed through this cell
    pub lateral_thrust: [i64; 2],  // net horizontal thrust vector from supported arches/corbels
    pub bending_moment: u64,       // accumulated cantilever / eccentric flexural moment
    pub lever: u32,                // 0 in compressive column/arch cone, >= 1 in tensile overhang
    pub utilization_permille: u16, // peak stress / capacity in 1/1000 (750..999 = groaning warning, >=1000 = fail)
    pub supporters: [Option<(CellCoord, u32)>; 4], // top supporting cells & load share (1/1024)
}
pub struct LoadGraph {
    pub cells: Vec<LoadCell>,      // sorted ascending by CellCoord
    pub anchor_loads: Vec<(CellCoord, u64)>, // exact conserved load delivered to each foundation anchor
}
```

## Budgets

- **`docs/nfr.md` §4 Collapse (`find_unsupported < 1.0 ms`):** `compute_load_graph` and `find_overstressed` operate strictly over the edit-seeded `<= 4,096`-cell local subgraph (`O(V)` integer `0-1` BFS + `1` topological pass, decoding voxel masks only at pinched pier/hinge necks), targeting **`< 1.0 ms`** standalone and **`< 1.50 ms`** combined with `find_unsupported` on Ryzen 9 5900HS (`cargo bench -p svet-world --bench collapse`).
- **`docs/nfr.md` §8 Physics (`64` active bodies `<= 1.50 ms`, `128` sleeping `< 20 us`):** Series-hardness restitution and yield clamping add `~4` integer ops per contact point; shaft buckling checks only awake bodies with `major_span >= 24` (`O(1)` per slender body using cached `BodyShape` section properties), and per-tick buckling + comminution remain bounded (`<= 4` events/tick), holding `64`-body step `<= 1.50 ms` and sleeping cost unchanged (`~2.5 ns` / `128` dry).
- **`docs/nfr.md` §3 Memory & §4 Wire:** `LOG_FORMAT = 7` changes appended material row fixed size by `+2 B` (`76 -> 78 B`, splitting `strength: u16` into `compressive_strength + tensile_strength` while replacing V4's unused `4 B` float `hardness` semantics with `hardness: u16` in the physics tail); `+0 B` GPU VRAM beyond [Plan 0196](0196-gpu-micro-rubble-litter-and-contact-events.md)'s existing lazy `64K` micro-rubble ring.

## Risks & open questions

- **Untouched cathedral vaults and flying buttresses (`apps/castle`, `apps/notre-dame`) vs pier crush calibration:** If `compressive_strength` scaling were too tight, high Gothic piers carrying tall clerestories could false-trigger on minor nearby edits. Phase 1 tests untouched and single-bay-carved `apps/castle` and `apps/notre-dame` chunks explicitly, calibrating `crush_scale` so intact 4-pier bays hold `>= 3.5x` compressive safety margin and only fail once `>= 65–75 %` of supporting pier area is destroyed.
- **Mountain massif edits hitting `max_region = 4096`:** Carving into a broad cliff base must not treat a truncated `4,096`-cell flood as an isolated tower resting on one neck; any subgraph reaching `max_region` or unedited massif flanks (`horizontal footprint >= 16` grounded cells) terminates into rigid massif anchors (`0` false cliff-mountain collapses).
- **Entity-slot pressure during multi-drum spire comminution:** Comminuting a `40,000`-voxel spire directly into hundreds of `20`-voxel `RigidBody` instances would crowd `MAX_ENTITIES = 512` and `MAX_SLEEPING_DEBRIS = 128`. Comminution converts pulverized contact-zone volume directly into `10 cm` `RubbleBurst`s ([Plan 0196](0196-gpu-micro-rubble-litter-and-contact-events.md)'s `64K` GPU ring) while capping child `BodyKind::Debris` spall boulders to `2..=4` per fracture event (`<= 4` events/tick).
- **File-size caps (`manifold.rs` `1,122`, `support.rs` `1,077`, `log.rs` `1,069` lines):** Keep load-graph routing in `crates/svet-world/src/stress/load_graph.rs` and mid-topple buckling + overburden comminution in `crates/svet-physics/src/buckle.rs` so every file stays comfortably `< 1,050` lines.

## What this plan does NOT do

- **Spontaneous background stress sweeps on unedited procedural chunks:** Load-path evaluation remains strictly edit- and impact-seeded so fantasy worldgen overhangs stand until disturbed.
- **Continuous anisotropic 3D fiber-orientation tensors per voxel:** Timber vs masonry anisotropy is captured via per-material `compressive_strength` vs `tensile_strength` plus `BodyShape`'s principal shaft axis, without storing per-voxel orientation quaternions in `svet-world` bricks.
- **Physics Slices 4–6 (`svet-sim` character coupling + CCD projectiles, joints/ragdolls, `ADR-0094` cellular fluids):** Tracked in `docs/backlog/world-and-streaming.md`.

## What this removes

- Retires single-scalar `Material::strength: u16`, unused float `Material::hardness: f32`, the English substring heuristic `is_wood_name(&str)` in `crates/svet-world/src/stress.rs`, `combine_restitution = a.max(b)` in `crates/svet-physics/src/manifold.rs`, and `is_vertically_grounded`'s blind infinite-capacity assumption on pinched vertical piers.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-28 | architect | 1 | Pre-lane drift sync at `v0.102.0`: marked `ADR-0137`/`ADR-0139` accepted (`Plans 0195`/`0197` closed), fixed `stress.rs` + `stress/{load_graph,hinge}.rs` module layout, and added compile-coupled `Material::strength` callers (`svet-physics/src/{shape,crush}.rs`, `flythrough/src/scene.rs`) alongside all five `apps/*/assets/materials.txt` tables. |
| 2026-12-28 | architect | 4, 5 | Morning window (`wave3-morning1` Run 5) polish scope in Phase 5: merge `Plan 0196` so `RubbleBurst`s render live, tune `buckle.rs`/`fracture.rs` + world talus settling so collapsed spires/towers retain `70–80 %` visible rubble/boulder volume on impact (`0` vanished towers), and snap thin upper breach cross-lips. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — constitutive `Material` rows (`LOG_FORMAT = 7`, `.rig`), tributary pier-crush and keystone arch equilibrium | dev | done (2026-12-28) |
| 2: Series-compliance inelastic restitution and `hardness`-gated contact indentation | dev | done (2026-12-28) |
| 3: Mid-topple self-weight chimney buckling and progressive dead-weight comminution | dev | done (2026-12-28) |
| 4: Owner Linux window on arch-bridge keystones, spire buckling, pier crushing and rubble talus | human | done (morning window 2026-12-28; Run 5 polish routed to Phase 5) |
| 5: Threshold tuning, `ADR-0144` acceptance, replay pins and NFR §4, §6 and §8 readings | dev | done (2026-12-28) |

### Notes

- Phases 1–3 complete (`LOG_FORMAT = 7`, `compute_load_graph`, series-compliance restitution + yield clamping + `hardness`-gated indentation, mid-topple flexural chimney buckling + progressive Brazilian/contact-patch comminution). Stopped at `human` Phase 4 for owner Linux window checks; Phase 5 will record final post-Phase-4 replay pins, `ADR-0144` acceptance, and Ryzen 9 5900HS NFR §4/§8 benchmarks.
- Pre-Phase-4 Mode 4 review fixes landed: extracted `crates/svet-world/src/stress/arch.rs` with per-station X/Y/Z-face continuity so sub-brick vertical keystone/springer cuts drop arch counter-thrust to `[0, 0]` and collapse both half-spans (including Test 3c's 2-voxel crush seam cascade and 4-voxel straddling/interior cuts), symmetrized dynamic-body Hertzian yield area in `solver.rs` (re-pinning the 2 affected replay hashes), calibrated `rock`/`rubble`/`grass`/`soil` and `castle floor *` material tables, cleared stale `Material::strength` / `LogFile::decode` doc comments, routed unspawned buckle/fracture pieces into conserved `crumbs`, widened arch-sign/offset arithmetic, and added a `hardness_word > u16::MAX` wire-decode test.
- Phase 5 completed after merging `main` (`4e9de10c0`) and `plan-0196` (`4a1c27ad8`): tuned `fracture.rs` (`SOFT_DEBRIS_BODY_CAP = 84`, `> 512`-voxel / `<= 64`-span boulder preservation) + `flythrough/src/rubble.rs` (`60 %` settled `StampPolicy::IntoAir` world talus mounds + `40 %` `10 cm` GPU chips) so collapsed towers/spires retain `>= 70 %` visible 3D stone mass (`100 %` conserved, `0` resting bodies `> 64` voxels), added `crates/svet-world/src/stress/lip.rs` snapping thin hanging upper breach cross-lips (`0` false positives on `apps/castle` and `apps/notre-dame`), visually verified deep pit + castle spire buckling/collapse on RTX 3080 (`live/p5-stills/`), rebuilt Wasm guests and re-pinned `replay.rs` / `svet-dst::physics` / `rubble_scene.png`, accepted `ADR-0144`, and recorded Ryzen 9 5900HS exclusive benchmarks.

### Close triggers

- **Public API changed:** `svet_world::{Material, LOG_FORMAT}` (`hardness: u16`, `compressive_strength: u16`, `tensile_strength: u16`, retiring `strength`), `svet_world::{LoadCell, LoadGraph, compute_load_graph}`
- **Budget readings:** `docs/nfr.md` §4 (`find_unsupported` `399.38 µs`, `compute_load_graph` `323.13 µs`, `find_overstressed` `569.46 µs < 1.0 ms`, combined `968.84 µs < 1.50 ms`), §6 (`LogFile` `4..=7`, `replay.rs` `0x10f5_a496_5fb5_5b35`, `svet-dst::physics` `0x9235_a9eb_86ba_eff7`, `svet-script-wasm` `33/33` `0` desyncs), §8 (`step_64_active_colliding` `1.4904 ms <= 1.50 ms`, `step_128_sleeping` `11.751 ns < 10 µs` on Ryzen 9 5900HS)
- **Tip check:** `scripts/lane.sh tip` + `node scripts/ci-cheap.mjs` (`23/23`) + `cargo test -p svet-script-wasm` (`33/33`)
- **Outstanding `human` phases:** none (Phase 4 completed morning window 2026-12-28)

## Followups

- Optional structural load-path overlay in `svet-editor` visualizing `LoadCell::tributary_weight` and compressive vs tensile paths, plus Physics Slices 4–6 in [`docs/backlog/world-and-streaming.md`](../../backlog/world-and-streaming.md).
