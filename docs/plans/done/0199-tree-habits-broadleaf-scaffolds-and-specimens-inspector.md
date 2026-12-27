# 0199: Tree habits, broadleaf scaffolds and Specimens inspector

> **Status:** done 2026-12-27 (all 5 phases + Mode 4 close gate passed; +0 knobs, 1.06 s build, 20.52 MB 4-world RAM, 2.276 ms outdoor far+hit, 0.040 ms egui GPU)
> **Created:** 2026-12-26
> **Milestone:** M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0141 (accepted), ADR-0091, ADR-0101, ADR-0115, ADR-0136
> **Runs:** Headless World / Tools lane after Plans 0188, 0166, 0183 and 0194 merge (Phase 2 after or rebased onto Plan 0198); orthogonal to GPU sub-voxel Plans 0127 and 0174

## TL;DR

Review, refresh and diversify procedural trees, palms and reef corals across all outdoor scenes (`+0` CLI flags, `+0` `RenderSettings` rows, `+0.00 ms` shader cost) while adding an interactive **`Specimens` studio tab** in `svet-editor`. Add plant-agnostic multi-leader broadleaf scaffolds (`grow::scaffold`), horizontal foliage plates (`Tips::Plates`), buttress-aligned dorsal-ridged surface roots (`Drape`) and a `FarCopy` level-3 crown-retention floor in `svet-world`; consolidate reusable integer recipes and seven ecological `Habit` transforms (`Natural`, `Sapling`, `Ancient`, `Windswept`, `DeadSnag`, `StormBroken`, `Uprooted` windthrow with root plate) into a new `apps/flora` crate with `--source specimens` (`--shot trees|conifers|palms|stage`); wire data-driven `specimen` inspect verbs (`list`, `load`, `set`, `reset`) so `svet-editor` loads any preset onto a 3D stage and live-scrubs its growth knobs (`< 30 ms` CPU regrow); and refresh trees, palms and multi-plate table corals across `outdoor`, `mountains`, `ruins` and `beach`.

## Context & decision

Once [Plans 0188](0188-whorled-conifer-grammar-and-trunk-collars.md), [0166](0166-mountains-with-kilometre-relief.md), [0183](0183-tropical-atoll-coral-lagoon-and-open-ocean.md) and [0194](0194-interior-material-anatomy-in-trees-and-masonry.md) land, conifers and interior wood rings are sharp, but broadleaves still rely on single-leader ellipsoid colonisation and round root tubes, every tree stands in one prime-adult habit without saplings, snags or windthrow, thin `1–2`-voxel palm fronds risk vanishing at clip level 3, and tuning a tree requires recompiling Rust and hunting across a `1 km` forest. We adopt the shared `apps/flora` recipe crate, integer `Habit` transforms ([`treegen-native-survey-2026-12.md`](../../references/treegen-native-survey-2026-12.md)) and protocol-driven `Specimens` editor inspector recorded in [ADR-0141](../../adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md).

## Implementation phases

### Phase 1: Walking skeleton — `svet-world` scaffolds/roots/L3-floor, `apps/flora` `Habit`s and `--source specimens`
- **Owner skill:** dev
- **What:** Add generic multi-leader `grow::scaffold`, flat `Tips::Plates`, dorsal-ridged `Drape` roots and `FarCopy` L3 crown retention in `svet-world`, create `apps/flora` (`default-members`, `check-determinism.mjs`) with integer `Habit` transforms (`Natural`, `Sapling`, `Ancient`, `Windswept`, `DeadSnag`, `StormBroken`, `Uprooted`) and `SpecimensSource`, and wire `flythrough --source specimens` (`--shot trees|conifers|palms|stage`).
- **Files touched:** `Cargo.toml`, `crates/svet-world/src/grow.rs`, `crates/svet-world/src/grow/{scaffold,crowns,detail,tests}.rs`, `crates/svet-world/src/plant/{drape,far,tests}.rs`, `apps/flora/Cargo.toml`, `apps/flora/src/{lib,habit,broadleaf,conifer,palm,coral,specimens}.rs`, `apps/flora/tests/cpu.rs`, `apps/flythrough/Cargo.toml`, `apps/flythrough/src/{cli/run_mode.rs,specimens.rs,setup.rs}`, `scripts/check-determinism.mjs`
- **Done when:** Headless CPU tests (`< 3 s`, `check-determinism.mjs` clean) verify: `grow::scaffold` builds multi-leader broadleaf skeletons with open air windows (`>= 2` voxels) between `Tips::Plates` shelves and salted organ isolation (varying plate/detail settings leaves `Skeleton::hash` unchanged); dorsal `Drape` roots taper vertically by `1 - (d/L)^2`, fork mid-run on major roots, and leave `0` air voxels beneath any root column on sloped terrain; `FarCopy` L3 crown retention keeps `>= 1` solid crown cell on thin `1`-voxel horizontal palm/plate prefabs where raw `MipRule::Porous` drops to `0`; all `7` `Habit` transforms produce distinct deterministic `Prefab::id`s from one species row (`DeadSnag` and `StormBroken` lop outer limbs exposing `Plan 0194` heartwood/sapwood ends; `Uprooted` tilts the trunk, attaches a radial root-plate disc and clamps lower limbs `>= z_ground`); and `flythrough --headless --source specimens --shot trees` renders a labeled plinth grid with `0` `NaN`/`Inf` pixels on lavapipe (`< 8 s`).

### Phase 2: Protocol-driven `Specimens` live inspector tab in `svet-editor`
- **Owner skill:** dev
- **What:** Add game-agnostic `specimen` verbs (`list`, `load`, `set`, `reset`) to `svet_runtime::inspect`, wire single-specimen live regrow and `WorldWriter` restamping on `SpecimensSource` in `apps/flythrough`, and add a data-driven `Tab::Specimens` dock tab with searchable catalog, parameter sliders, habit/seed controls and brick/RAM/ms readouts in `svet-editor`.
- **Files touched:** `crates/svet-runtime/src/inspect/session.rs`, `apps/flythrough/src/inspect/{session,verbs,tests}.rs`, `apps/flythrough/src/specimens.rs`, `apps/editor/src/ui/{mod,bottom,specimens}.rs`, `apps/editor/src/line.rs`, `apps/editor/tests/cpu.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/flythrough.md`
- **Done when:** `svet-runtime` and `flythrough` protocol tests (`< 2 s`) verify `specimen\tlist` enumerates every registered catalog preset, `specimen\tload\t<id>` frames the `stage` plinth and emits typed `knob` (`seed`, `habit`, `height`, `radius`, `crown_start`, `leaders_or_whorls`, `lean`, `droop`, `flare`, `collar_flare`, `scar_density`) and `stat` (`voxels`, `bricks`, `bytes`, `build_us`) rows, `specimen\tset\t<key>\t<val>` regrows and restamps the stage plinth via `WorldWriter` in `<= 30 ms` CPU on Ryzen 9 5900HS release (leaving `0` leftover voxels from the prior bounding box and preserving concentric wood rings on carve), and `specimen\treset` restores the exact preset `Prefab::id`; in `apps/editor/tests/cpu.rs` (`< 3 s`), `the_editors_source_names_no_entry` passes with `0` hardcoded species or knob literals, scrubbing a knob or switching `habit` emits `specimen\tset` lines and refreshes stats, and `gpu_editor` (`< 8 s` lavapipe) renders `Tab::Specimens` with finite pixels.

### Phase 3: Refresh trees, habits, palms and corals across `outdoor`, `mountains`, `ruins` and `beach`
- **Owner skill:** dev
- **What:** Migrate `flythrough::outdoor` (`ROWS` and `TREES`), `terrain::MountainSource` timberlines, `ruins` pinyons/junipers, and `atoll` palms/corals onto `apps/flora` with multi-leader broadleaves, flat foliage plates, dorsal buttress roots, ecological `Habit` mixes (`Sapling`, `Ancient`, `Windswept`, `DeadSnag`, `StormBroken`, `Uprooted`), dry hanging palm skirts and multi-plate table corals.
- **Files touched:** `apps/flora/src/{broadleaf,conifer,palm,coral}.rs`, `apps/flythrough/src/trees/{species,grown,biomes,woods}.rs`, `apps/terrain/src/`, `apps/ruins/src/vegetation/plants.rs`, `apps/atoll/src/{flora,corals}.rs`, `apps/flythrough/tests/cpu/planted.rs`, `apps/ruins/tests/cpu/vegetation.rs`, `apps/atoll/tests/cpu.rs`
- **Done when:** Headless CPU tests (`< 4 s`) across `flora`, `flythrough`, `terrain`, `ruins` and `atoll` verify: `outdoor` plants mixed ecological `Habit`s (`Sapling`, `Mature`, `Ancient`, `DeadSnag`, `StormBroken` and resting `Uprooted` windthrow sharing palettes via `Item::with_remaps` and 24-way `Turned` rotations), broadleaves use multi-leader scaffolds and horizontal plate clusters with dorsal-ridged roots, `MountainSource` upper timberline biases toward `Windswept` and `DeadSnag` conifers, `ruins` canyon rims mix `Windswept`/`Ancient` pinyons and snags, `atoll` palms carry `3..=5` dry brown skirt fronds beneath the green crown with `>= 1` solid L3 `FarCopy` crown cell, and `atoll` table corals stack `2..=3` offset scalloped plates with golden-angle branchlets; parallel release table build stays `<= 1.2 s` (`<= 1.5 s` cap) within `<= 28 MB` bit-plane `Prefab` + `FarCopy` RAM (`<= 40 MB` track cap).

### Phase 4: Owner Linux review window in `svet-editor` `Specimens` tab and refreshed worlds
- **Owner skill:** human
- **What:** Run `svet-editor --source specimens` on Linux to inspect every tree, conifer, palm and coral preset and live-scrub `habit`, `seed`, `height`, `spread`, `droop`, `flare` and `collar` knobs in `Tab::Specimens`, then fly `--source outdoor`, `mountains`, `ruins` and `beach`.
- **Files touched:** `docs/plans/logs/0199.md`
- **Done when:** The owner approves `Tab::Specimens` inspection and knob-tuning ergonomics, locks any tuned preset values, and confirms multi-leader broadleaves, dorsal buttress roots, saplings/ancients/snags/windthrow, windswept timberlines, dry palm skirts and multi-plate corals read naturally close-up and out to `1 km` in `docs/plans/logs/0199.md`.

### Phase 5: Studio/palm rework, belt visibility toggle, determinism/golden refresh and NFR §2/§3/§7 readings
- **Owner skill:** dev
- **What:** Emit `StudioFloor::coarse_chunk` plinths and eliminate overhang drape curtains, default `--source specimens` to an isolated single-specimen stage with Specimen + Lifecycle/7-stage dropdowns, build analytical `L1..L3` coconut-palm `FarCopy` prefabs, add a live show/hide creative belt toggle (`flythrough` + `svet-editor`, hidden on `specimens`), re-bless vectors/goldens, and record NFR readings.
- **Files touched:** `apps/flora/src/`, `apps/flythrough/src/`, `apps/editor/src/`, `apps/flythrough/tests/`, `apps/editor/tests/`, `apps/ruins/tests/cpu/`, `apps/atoll/tests/`, `docs/flythrough.md`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,03-memory,07-startup-and-build}.md`, `docs/backlog.md`, `docs/plans/logs/0199.md`
- **Done when:** Headless CPU/lavapipe tests verify: `StudioFloor::coarse_chunk` includes plinth slabs (`z = 1..=3`), `0` overhanging foliage/limb columns extrude curtain walls to `z = 0` across all specimens and all 7 `Habit`s, `--source specimens` defaults to the isolated single-specimen stage with `show belt = false` (and live belt toggle works in both `flythrough` and `svet-editor` while `Tab::Specimens` dropdown switches specimen, lifecycle stage, 7-stage comparison row and full showcase grid cleanly), and `atoll` coconut palm `L1..L3` `FarCopy` mips keep a continuous trunk + cohesive multi-cell crown umbrella; every gate test runs `<= 10 s` on lavapipe and all determinism vectors and goldens pass at `0.0000 %`; workspace `gate` and `ci-cheap.mjs` (`22/22`) exit `0`; Ryzen 9 5900HS release flora build stays `<= 1.5 s`, total bit-plane `Prefab` + `FarCopy` RAM stays `<= 30 MB` (`<= 40 MB` track cap), RTX 3080 `Floor` 1080p `far raster + hit` stays `<= 3.0 ms`, and `svet-editor` with `Tab::Specimens` closed/open meets `docs/nfr.md` §2 (`< +0.3 ms` GPU).

## Data shapes

```rust
// illustrative: crates/svet-world/src/grow/scaffold.rs (pure integer / fixed-point)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScaffoldSettings {
    pub root: [i32; 3],
    pub height: u32,            // total crown height (voxels)
    pub radius: u32,            // max horizontal crown reach (voxels)
    pub split_from_q8: u8,      // height fraction where primary bole divides into leaders
    pub leaders: u8,            // secondary ascending leaders (2..=5)
    pub boughs_per_leader: u8,  // alternating lateral boughs per leader
    pub fork_depth: u8,         // sub-fork orders (1..=3)
    pub lift_q8: i16,           // upward branch bias (1/256)
    pub plate_flat_q8: u8,      // 0 = billowing dome, 255 = level beech-like shelves
    pub lean: [i32; 2],         // XY crown drift (voxels)
    pub lop_mask_q8: u8,        // 0 = intact, >0 = deterministic snapped limb stubs
    pub storm_dir_q8: Option<u8>, // directional windward limb lopping & lean
    pub trunk_cap: i64,
    pub pipe_tip: i64,
}

// illustrative: apps/flora/src/habit.rs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Habit {
    #[default]
    Natural,
    Sapling,     // 0.63x height, 0.38x bole, steeper lift, fewer forks
    Ancient,     // 1.43x bole, 1.36x crook, heavy dorsal root flare, wider crown windows
    Windswept,   // strong directional lean, asymmetric leeward crown, bare windward stubs
    DeadSnag,    // 0 leaves, bleached bark, ~50% lopped outer limbs with open wood ends
    StormBroken, // windward lean, 0.62x foliage, directional snapped upper boughs
    Uprooted,    // ~75 deg toppled trunk + 17-spoke root-plate disc + ground-clamped limbs
}
```

## Budgets

- **`docs/nfr.md` §7 Startup (`< 1.5 s` content table build):** Multi-leader `grow::scaffold` replaces 1,500-point spatial-hash colonisation on large oaks/broadleaves with direct fixed-point leader/bough evaluation, keeping parallel 4-thread release build of all tree, habit, palm and coral tables `<= 1.2 s` (`<= 1.5 s` gate) and single-specimen `Tab::Specimens` regrow `<= 30 ms` on Ryzen 9 5900HS.
- **`docs/nfr.md` §3 Memory (`<= 40 MB` bit-plane `Prefab` + `FarCopy` tables across Plans 0199–0200):** Sharing leaf/bark palettes via `Item::with_remaps` and 24-way `Turned` orientations caps `Plan 0199`'s expanded multi-habit tree/palm/coral library at `<= 28–30 MB` RAM (`Plan 0188` baseline `15.69 MB`), leaving `>= 10 MB` inside the `40 MB` track budget for [Plan 0200](../0200-undergrowth-boulders-driftwood-and-fungal-biomes.md).
- **`docs/nfr.md` §2 Frame (`far raster + hit <= 3.0 ms` RTX `Floor` 1080p; `svet-editor` `< +0.3 ms` GPU):** `+0` shader changes; open sub-crown air windows in `grow::scaffold` and `Tips::Plates` bound porous far-copy quads, and `Tab::Specimens` performs zero work when closed and restamps only on user slider edits.
- **`docs/nfr.md` §6 Determinism:** 100% integer/fixed-point arithmetic (`check-determinism.mjs` covers `apps/flora/`), salted per-organ streams, and pinned Linux/Windows/macOS hashes.

## Risks & open questions

- **Clean single-specimen restamping in `SpecimensSource`:** Shrinking `height` or `spread` in `Tab::Specimens` must erase voxels written by the previous larger specimen; `SpecimensSource` tracks the stage plinth's active world AABB and clears it to `AIR` (above the plinth top `z`) in the same `WorldWriter` batch before stamping the regrown `Prefab` + `Drape`.
- **Serialization with `Plan 0198` on `svet-runtime::inspect` and `apps/editor`:** `Plan 0198` Phase 4 adds `belt` verbs and `ui/belt.rs` while Phase 2 here adds `specimen` verbs and `ui/specimens.rs`; running Phase 2 after `Plan 0198` merges (or rebasing onto it) avoids merge friction in `bottom.rs` and `session.rs`.
- **Uprooted windthrow footprint on steep slopes:** `Habit::Uprooted` items are marked `.resting()` like `grow_log` and anchored near the root-plate fulcrum with bounded length so slope placement never cantilevers into mid-air; steep slopes (`slope > limit`) reject `Uprooted` in `PlantSurface` density callbacks.

## What this plan does NOT do

- **Four-tier `10 cm` undergrowth (ferns, tussocks, bushes, cushions), planted boulders/scree, shoreline driftwood, woodland fungi and the `20–40 m` giant-mushroom biome:** Built immediately next on top of `apps/flora` and `Tab::Specimens` in [Plan 0200](../0200-undergrowth-boulders-driftwood-and-fungal-biomes.md).
- **Near-camera GPU sub-voxel grass, `5 cm`/`2.5 cm` leaf fringes, hanging vines and wind sway:** Owned by [Plan 0127](../0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) and [Plan 0174](../0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) ([ADR-0129](../../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)).
- **Voxel tree-felling physics hinges when chopping trunks:** Owned by [Plan 0197](0197-structural-cantilever-shear-and-cascading-world-crush.md) ([ADR-0139](../../adrs/0139-edit-triggered-corbel-cone-cantilever-shear-and-momentum-conserving-world-crush.md)).

## What this removes

- Retires duplicated trigonometry (`COS16`, `dir16`), `footing_item` and ad-hoc single-habit tree/root builders across `apps/flythrough/src/trees/{species,grown}.rs`, `apps/ruins/src/vegetation/plants.rs` and `apps/atoll/src/{flora,corals}.rs` in favour of `apps/flora`, and retires `Form::Lobed` space-colonised oak/broadleaf scaffolds where `grow::scaffold` replaces them.

**Knob growth:** none (`+0` flythrough CLI flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields; reuses `--source specimens` and `--shot`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-27 | owner | 4, 5 | Session 3 window (`live/session3.sh` Runs 3, 5, 6, 7): `mountains` and `ruins` approved; added Phase 5 fixes for `StudioFloor::coarse_chunk` plinths, plinth overhang curtain elimination, isolated single-specimen dropdown + 7-habit lifecycle row in `Tab::Specimens`, direct analytical `L1..L3` far coconut-palm prefabs, and a live show/hide creative belt toggle (`flythrough` + `svet-editor`, hidden by default on `--source specimens`, `+0` knobs). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `svet-world` scaffolds/roots/L3-floor, `apps/flora` `Habit`s & `--source specimens` | dev | done (2026-12-27; added `DrapeProfile` to `Drape` across `svet-world` and `flythrough` `grown_set` cache; wired `RunMode::Specimens` across `flythrough` CLI/materials/loading/still) |
| 2: Protocol-driven `Specimens` live inspector tab in `svet-editor` | dev | done (2026-12-27; added `specimen` verb & `specimen`/`knob`/`stat` replies to `svet-runtime::inspect`, live `WorldWriter` restamping in `flythrough::specimens`, protocol-driven `Tab::Specimens` in `svet-editor` with 0 hardcoded species/knob literals; placed CPU tests in new `apps/editor/tests/cpu/specimens.rs` to stay under `panel.rs`'s 2,000-line cap) |
| 3: Refresh trees, habits, palms & corals across `outdoor`, `mountains`, `ruins` & `beach` | dev | done (2026-12-27; migrated `flythrough::trees`, `flythrough::mountains` + `terrain::mountains::planting`, `ruins::vegetation::plants`, and `atoll::{flora,corals}` onto `apps/flora`; added `WoodDetail::open_tip_ends` for standing snags and quadratic bole taper in `grow::scaffold`; added `dry-frond` row to `atoll` materials; lifted two camera-path keys in `flythrough::path` over refreshed crowns; parallel release `outdoor` build 1.12 s, 4-world RAM 20.56 MB) |
| 4: Owner Linux review window in `svet-editor` `Specimens` tab and refreshed worlds | human | done (2026-12-27, `live/session3.sh` Runs 3, 5, 6 & 7; `mountains`/`ruins` approved; `Specimens` isolated dropdown/lifecycle view, plinth fixes, far palm mips & belt toggle folded into Phase 5) |
| 5: Studio/palm rework, belt visibility toggle, determinism/golden refresh & NFR §2/§3/§7 readings | dev | done (2026-12-27; added `Item::with_fill_materials` in `svet-world` for basal-only drape, split `apps/flora/src/specimens/{catalog,studio}.rs`, added `StudioFloor::coarse_chunk` plinths & isolated default stage + `specimen\tlayout`, analytical `L1..L3` palm `FarCopy`, live `H` / `View -> Creative belt` toggle hidden on `specimens`; refreshed 5 goldens & NFR §2/§3/§7 readings) |

### Notes

- Phase 1: Added `DrapeProfile` to `svet_world::plant::Drape` and preserved it in `flythrough` `grown_set` cache; wired `RunMode::Specimens` across `flythrough` CLI/materials/loading/still.
- Phase 2: Placed `svet-editor` `Tab::Specimens` CPU tests in `apps/editor/tests/cpu/specimens.rs` to keep `panel.rs` under the 2,000-line cap; added `grow_*_near` helpers in `apps/flora` for `<= 30 ms` live restamping (`12.4–17.5 ms`).
- Phase 3: Added `WoodDetail::open_tip_ends` and quadratic bole taper in `svet-world::grow`, `dry-frond` material row in `apps/atoll`, and `apps/terrain/src/mountains/planting.rs`; lifted two `flythrough::path` keys (`OUTDOOR_KEYS` 11.0 s, `WOODS_KEYS` 34.0 s) over refreshed crowns.
- Phase 5: Added `Item::with_fill_materials` in `svet-world::plant` to guarantee zero foliage/limb overhang curtains across all 19 presets x 7 `Habit`s; split `apps/flora/src/specimens.rs` into `specimens/{catalog,studio}.rs`; noted 8 flora-refreshed stale README shots from `shoot-images.mjs --check` in `docs/backlog.md`.

### Close triggers

- **Public API changed:** `svet_world::grow::{scaffold, ScaffoldSettings, PlateClusters, Tips::Plates}`, `svet_world::plant::{DrapeProfile, FarCopy}` L3 crown retention & `Item::with_fill_materials`, `svet_runtime::inspect::Host` `specimen` verbs (`list|load|set|reset|layout`), new workspace app crate `apps/flora`, `flythrough::toggles::SHOW_BELT` (`H` key), `svet_editor::ui::bottom::Tab::Specimens` & `View -> Creative belt`
- **Budget readings:** `docs/nfr.md` §7 (`build_classes` median `1.06 s <= 1.5 s`, single-specimen regrow `12.4–17.5 ms <= 30 ms`), §3 (4-world bit-plane `Prefab` + `FarCopy` RAM `20.52 MB <= 30 MB` / `<= 40 MB` track cap), §2 (RTX 3080 `Floor` 1080p `outdoor` `far raster + hit` `2.276 ms <= 3.0 ms`, `gpu frame` `10.840 ms`, `svet-editor` `Tab::Specimens` closed/open `egui GPU` `0.040 ms < +0.3 ms`)
- **Tip check:** exit 0 at `eee09f737` (`97/97` lavapipe gate on `flora`/`atoll`/`svet-editor`, `7/7` sole lavapipe gate via `test-changed.mjs`, `cargo deny check` ok, `22/22` `ci-cheap.mjs`; `live/close-gate-0199.log`)
- **Outstanding `human` phases:** none (Phase 4 done 2026-12-27; Phase 5 rework verified headlessly, ready for close review)

## Followups

- [Plan 0200](../0200-undergrowth-boulders-driftwood-and-fungal-biomes.md) extends `apps/flora` and `Tab::Specimens` with 4-tier `10 cm` undergrowth, `StoneField` boulders/scree, shoreline driftwood, woodland fungi and the sixth `Regions` giant-mushroom biome.
