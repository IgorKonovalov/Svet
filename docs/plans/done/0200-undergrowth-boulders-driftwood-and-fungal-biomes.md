# 0200: Undergrowth, boulders, driftwood and fungal biomes

> **Status:** done 2026-12-27 (approved; 0 stopping findings; 745/745 lavapipe gate + 7/7 sole, cargo deny & NFR budgets met)
> **Created:** 2026-12-26
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0141, ADR-0091, ADR-0097, ADR-0101, ADR-0136
> **Runs:** Headless World / CPU lane right after Plan 0199; orthogonal to GPU sub-voxel Plans 0127 and 0174

## TL;DR

Complete the procedural natural-forms refresh on top of [Plan 0199](0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md)'s `apps/flora` catalog and `svet-editor` `Specimens` inspector (`+0` CLI flags, `+0` `RenderSettings` rows, `+0.00 ms` shader cost): add plant-agnostic integer cube-projected `StoneField` and revolved/wavy `Vessel` and `Frond` builders in `svet-world`; bake four distinct `10 cm` undergrowth archetypes (multi-stem woody bushes, pinnate woodland ferns, clumping sedge/tussock plumes, wind-clipped alpine/coastal cushions), erratic/stratified boulders, talus scree, bleached shoreline driftwood, and woodland + landmark fungi (gilled toadstools, trunk/cliff shelf brackets, bowed binary coral clubs, wavy-rimmed cups, and `20–40 m` night-spotted giant mushrooms) into `apps/flora`; zone undergrowth, boulders and shoreline driftwood across `outdoor`, `mountains`, `ruins` and `beach`; and ship a rare sixth `Regions` biome (`FungalGrove`) in `--source outdoor --woods biomes`.

## Context & decision

Even after [Plan 0199](0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md) refreshes trees, palms and corals, `outdoor`'s understory still consists of a single generic ellipsoid `SHRUB` plus `Plan 0115`'s `clump`/`patch` placeholders with zero planted boulders or fungi, mountain and beach shorelines lack cobble/boulder and bleached driftwood belts, and `docs/backlog/next-up.md`'s ripe `Giant mushrooms` fungal region remains unbuilt. We extend `svet-world` with generic integer `StoneField`, `Vessel` and `Frond` volume builders ([`treegen-native-survey-2026-12.md`](../../references/treegen-native-survey-2026-12.md) §4) and build all consumer recipes and biome mixes in `apps/flora` and the four scene crates under [ADR-0141](../../adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md).

## Implementation phases

### Phase 1: Walking skeleton — `svet-world` `StoneField`/`Vessel` shapes, `apps/flora` undergrowth/rocks/fungi and `Specimens`
- **Owner skill:** dev
- **What:** Add integer cube-projected warped `StoneField` and revolved/wavy `Vessel` and `Frond` builders in `svet-world`, build 4-tier `10 cm` undergrowth (woody bushes, fronded ferns, sedge/tussock plumes, cushions), erratic/stratified boulders, scree, driftwood and fungi (toadstools, brackets, coral clubs, cups, `20–40 m` giant mushrooms) in `apps/flora`, and register them in `Specimens`.
- **Files touched:** `crates/svet-world/src/shape.rs`, `crates/svet-world/src/shape/{stone,vessel,frond}.rs`, `crates/svet-world/tests/cpu/shapes.rs`, `apps/flora/src/{lib,undergrowth,rocks,driftwood,fungi,specimens}.rs`, `apps/flora/tests/cpu.rs`, `apps/flythrough/src/specimens.rs`
- **Done when:** Headless CPU tests (`< 3 s`, `check-determinism.mjs` and `check-file-size.mjs` clean) verify: `StoneField` builds watertight 6-connected erratic boulders, horizontal-bedding outcrops and damped-bedding (`0.22x`) scree clusters resting flush at `z = 0`; undergrowth builders produce multi-stem bushes, arched pinnate fern rosettes, parabolic `q = sqrt(i / N)` tussock mounds with central seed plumes and low cushions; fungal builders produce gilled toadstools (distinct cap, gill-underside and stalk `MaterialId`s), shelf brackets, recursive bowed coral clubs, wavy-rimmed cups, and `200..=400`-voxel (`20–40 m`) giant mushrooms with night-emissive spot voxels and non-empty L1..L3 `FarCopy` mips; and `svet-editor` `Tab::Specimens` (`--shot undergrowth|rocks|fungi`) lists, loads and live-tunes every new preset with `0` edits in `apps/editor`.

### Phase 2: Moisture-zoned undergrowth, boulders, scree and shoreline driftwood across four worlds
- **Owner skill:** dev
- **What:** Replace `outdoor`'s single ellipsoid `SHRUB` and `vines::items` `clump`/`patch` with moisture- and region-zoned 4-tier undergrowth, mossy boulders and woodland fungi, and plant alpine cushions/scree/shoreline driftwood in `MountainSource`, canyon boulders/driftwood/fern pockets in `ruins`, and coastal boulders/driftwood on `atoll` motus.
- **Files touched:** `apps/flythrough/src/outdoor.rs`, `apps/flythrough/src/outdoor/vines.rs`, `apps/flythrough/src/trees/{grown,biomes,woods}.rs`, `apps/terrain/src/`, `apps/ruins/src/vegetation/{mod,plants}.rs`, `apps/atoll/src/{lib,flora}.rs`, `apps/flythrough/tests/cpu/planted.rs`, `apps/ruins/tests/cpu/vegetation.rs`, `apps/atoll/tests/cpu.rs`
- **Done when:** Headless CPU tests (`< 4 s`) verify: `outdoor` retires `vines::items` `clump`/`patch` and single `SHRUB`, zoning ferns, woodland fungi and moss-capped boulders (`normal.z > 0` top-face moss) into shaded/damp stands and tussock plumes/woody bushes into open clearings with cross-layer trunk/boulder exclusion; shoreline boulders and resting bleached driftwood logs plant strictly inside littoral/shore elevation bands (`MountainSource` glacial lake shore, `ruins` lake/wash banks, `atoll` dry beach berm above `SEA_LEVEL_Z`) with `0` floating voxels; and combined release `apps/flora` tables across all families build in `<= 1.5 s` within `<= 40 MB` bit-plane `Prefab` + `FarCopy` RAM.

### Phase 3: Sixth `Regions` giant-mushroom biome and spore-dusted floor
- **Owner skill:** dev
- **What:** Add a rare sixth `Regions` kind (`FungalGrove`) to `flythrough::outdoor` (`--woods biomes`, `ADR-0101`) planting `20–40 m` gilled giant mushrooms with night-emissive spots, mid-tier glowing toadstool/coral/cup clusters, bracket-dressed snags and logs, and spore-dusted ground with near-to-far clip colour parity.
- **Files touched:** `apps/flythrough/assets/materials.txt`, `apps/flythrough/src/{materials,outdoor}.rs`, `apps/flythrough/src/trees/biomes.rs`, `apps/flythrough/tests/cpu/planted.rs`, `apps/flythrough/tests/gpu_outdoor_fungal.rs`
- **Done when:** Headless CPU and lavapipe tests (`< 9 s` on `SVET_REQUIRE_SOFTWARE_ADAPTER=1`) verify: `Regions` assigns `FungalGrove` deterministically to rare sites (`5..=12 %` of sites across a `16 x 16`-site scan on `seed = 1`) with dithered `RegionSample::blend` borders, planting giant mushrooms (`height >= 200` voxels) with distinct cap, gill and stalk materials plus emissive cap/gill spots; in `gpu_outdoor_fungal`, a settled `FungalGrove` shot at `--time 00:00` bakes emissive mushroom light into `svet-render`'s store with mean non-sky pixel luminance `> 2.0x` a zero-emission control grove on the same geometry, and `coarse_chunk` ground + `FarCopy` caps match near-to-far biome colour without bare-grass seams.

### Phase 4: Owner Linux review window across `Specimens`, `FungalGrove` day/night and four worlds
- **Owner skill:** human
- **What:** Inspect and live-tune undergrowth, boulder, scree, driftwood and fungal presets in `svet-editor --source specimens` (`Tab::Specimens`), then fly `--source outdoor --woods biomes` (day and `00:00` night in a giant-mushroom grove), `--source mountains`, `--source ruins` and `--source beach`.
- **Files touched:** `docs/plans/logs/0200.md`
- **Done when:** The owner approves `10 cm` undergrowth stratification, boulder/scree/shoreline driftwood placement, small woodland fungi and day/night `20–40 m` `FungalGrove` look and proportions in `docs/plans/logs/0200.md`.

### Phase 5: Vvardenfell `FungalGrove` tuning, determinism/golden refresh, backlog retirement and NFR readings
- **Owner skill:** dev
- **What:** Merge `plan-0199` Phase 5, retune `FungalGrove` to Morrowind Vvardenfell spacing, crooked buttressed stalks, earthy umber/ochre/olive-slate caps and restrained underside gill glow (`~2.2–2.8x` night ambient, zero blown-out white floor carpet), re-bless vectors and lavapipe goldens, retire closed fungal/shoreline/undergrowth backlog entries, and record NFR §2/§3/§5/§7 readings.
- **Files touched:** `apps/flora/src/`, `apps/flythrough/assets/materials.txt`, `apps/flythrough/src/{materials.rs,trees/biomes.rs}`, `apps/flythrough/tests/{cpu/determinism.rs,gpu_outdoor_fungal.rs,golden/}`, `apps/ruins/tests/cpu/`, `apps/atoll/tests/`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,03-memory,05-streaming,07-startup-and-build}.md`, `docs/backlog.md`, `docs/backlog/{next-up,world-and-streaming}.md`, `docs/plans/logs/0200.md`
- **Done when:** `FungalGrove` spaces monumental crooked/S-curved `25–45 m` giant mushrooms with gnarled root buttresses and side shelf-caps widely across open mossy/rocky clearings (`<= 0.45x` prior giant-mushroom & glowing-floor-cluster density), uses earthy Vvardenfell umber/ochre/olive-slate cap palettes instead of neon violet, and keeps `00:00` night luminance restrained (`2.05..=3.0x` zero-emission control in `gpu_outdoor_fungal`, down from `4.94x`); every gate test runs `<= 10 s` on lavapipe and all goldens and determinism vectors pass at `0.0000 %`; workspace `gate` and `ci-cheap.mjs` (`22/22`) exit `0`; Ryzen 9 5900HS release `apps/flora` build stays `<= 1.5 s` within `<= 40 MB` RAM, `--woods biomes` near-chunk gen stays `<= 2.0x` bare hills, and RTX 3080 1080p `Floor`/`Rich` meet `docs/nfr.md` §2.

## Data shapes

```rust
// illustrative: crates/svet-world/src/shape/stone.rs (pure integer / fixed-point)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoneSpec {
    pub seed: u64,
    pub radii: [u32; 3],       // half-extents in voxels before settling min_z to 0
    pub cuts: u8,              // planar fracture facets (0 = smooth rounded cobble, 4..=8 = angular erratic)
    pub strata_period: u8,     // horizontal bedding spacing in voxels (0 = massive, damped on scree)
    pub strata_ledge_q8: u8,   // bedding lip relief (1/256)
    pub primary: MaterialId,
    pub band: Option<MaterialId>, // secondary stratum / clast material
}

// illustrative: apps/flora/src/fungi.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FungusForm {
    GilledCap,    // stalk + convex/dimpled cap + underside radial/layered gill material + optional spots
    ShelfCluster, // overlapping semicircular brackets for dead snags, logs and damp cliff faces
    CoralClub,    // recursive bowed binary antler branches from one basal holdfast
    GobletCup,    // short foot flaring into a 3/5-harmonic wavy-rimmed bowl
}
```

## Budgets

- **`docs/nfr.md` §7 Startup (`<= 1.5 s` full content library build):** Small undergrowth, boulder and woodland-fungus prefabs (`8^3..24^3` boxes) build in `< 1 ms` each and `20–40 m` giant mushrooms evaluate closed-form `Revolved` / `Vessel` profiles without spatial-hash colonisation, keeping the combined `Plan 0199 + 0200` parallel 4-thread release build `<= 1.5 s` on Ryzen 9 5900HS.
- **`docs/nfr.md` §3 Memory (`<= 40 MB` combined bit-plane `Prefab` + `FarCopy` RAM; `<= 4096` `MaterialTable` rows):** Adds `~6–8` fungal/mycelial/bleached-wood material rows (`< 0.2 %` of `4096` slab) and keeps combined `0199 + 0200` `Prefab` + `FarCopy` tables `<= 40 MB` RAM via `Item::with_remaps` and 24-way `Turned` sharing.
- **`docs/nfr.md` §5 Streaming (`<= 2.0x` bare hills near-chunk generation):** Boulders, undergrowth, driftwood and fungi ride `PlantedSource`'s existing cell lattice and `Item` footing/resting caches without extra `DecoratedSource` halo expansion.
- **`docs/nfr.md` §2 Frame (`far raster + hit <= 3.0 ms` Floor, `<= 16.6 ms` Floor/Rich RTX 3080 1080p):** Solid boulders and thick mushroom caps produce compact `MipRule::Half` / `Porous` coarse mips; emissive mushroom spots reuse `svet-render`'s background `BakeThread` store (`ADR-0046`, `ADR-0083`) at `0` dynamic analytic-light shadow-ray cost.

## Risks & open questions

- **Tilted scree strata reading as wood grain (`treegen-native` rock trap):** Full parallel strata bands on small rotated talus blocks read visually as sawn timber; `StoneSpec` damps secondary strata banding on scree blocks (`<= 25 %` band weight) while keeping full horizontal bedding on in-place outcrops.
- **Emissive giant-mushroom bake load on arrival:** Dense emissive voxels across a `40 m` cap could inflate emitter-chunk sample counts (`ADR-0025`); keep emissive spots sparse (`<= 3–5 %` of cap/gill surface voxels, solid bioluminescent clusters rather than 1-voxel salt-and-pepper noise) so `BakeQueue` drain time and distant stillness hold cleanly.
- **Sub-voxel meadow interaction with `Plans 0127` & `0174`:** `10 cm` undergrowth (`ferns`, `tussocks`, `bushes`, `cushions`) occupies `PlantedSource` scatter cells (`>= 40–150 cm` tall), naturally complementing `Plan 0127`'s short `5 cm`/`2.5 cm` GPU meadow turf blades between clumps without overlapping responsibilities.

## What this plan does NOT do

- **Cosmetic GPU sub-voxel grass blades, tiny `2.5–5 cm` wildflowers and wind shear:** Owned by [Plan 0127](../0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) and [Plan 0174](../0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md).
- **Rigid-body floating driftwood advection on waves:** Planted shoreline driftwood is static world geometry; dynamic floating `Prop` logs ride [Plan 0184](0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md)'s Archimedes buoyancy when detached or spawned as `svet-physics` bodies.
- **Hot-reloaded external text biome recipe files:** Tracked separately under `Two-stage world source helper and declarative biome/ecotone recipes` in `docs/backlog/world-and-streaming.md`.

## What this removes

- Retires `apps/flythrough/src/outdoor/vines.rs`'s placeholder `clump` and `patch` items (`growth_items`) and `apps/flythrough/src/trees/grown.rs`'s single generic ellipsoid `SHRUB` in favour of `apps/flora`'s 4-tier undergrowth, boulder and woodland-fungus tables.

**Knob growth:** none (`+0` flythrough CLI flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-27 | owner | 3, 4, 5 | Session 3 window (`live/session3.sh` Runs 4, 5, 6 & 7): undergrowth, boulders and shoreline driftwood approved across `mountains`, `ruins` and `beach`; retune `FungalGrove` in Phase 5 to Morrowind Vvardenfell proportions (widely spaced crooked buttressed `25–45 m` giant mushrooms, earthy umber/ochre/olive-slate caps, and restrained `2.05..=3.0x` underside gill glow; underground megacavern showcase parked in `docs/backlog/world-and-streaming.md`). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `StoneField`/`Vessel` shapes, `apps/flora` undergrowth/rocks/fungi & `Specimens` | dev | done (split `flora/src/specimens/{catalog,studio}.rs` for 1,200-line cap; updated `outdoor::flora_palette` and `check-surface.mjs`) |
| 2: Moisture-zoned undergrowth, boulders, scree & shoreline driftwood across four worlds | dev | done (`outdoor` release build 1.11 s, 4-world RAM 20.62 / 40 MB; added `planted_fungal.rs` & used `mountains/planting.rs` for file-size caps) |
| 3: Sixth `Regions` giant-mushroom biome and spore-dusted floor | dev | done (`gpu_outdoor_fungal` 5.42 s lavapipe, 4.94x 00:00 luma; `outdoor` release 1.36 s, 4-world RAM 21.73 / 40 MB) |
| 4: Owner Linux review window across `Specimens`, `FungalGrove` day/night and four worlds | human | done (2026-12-27, `live/session3.sh` Runs 3–7; undergrowth/boulders/driftwood approved; Vvardenfell `FungalGrove` density/palette/glow retune folded into Phase 5) |
| 5: Vvardenfell `FungalGrove` tuning, determinism/golden refresh, backlog retirement & NFR readings | dev | done (merged `plan-0199`; `FungalGrove` `<= 0.37x` giant / `0.25x` glow-floor density, crooked buttressed caps, earthy palette, `2.33x` `00:00` night luma; `1.40 s` build, `21.89 MB` RAM, `1.12–1.64x` gen, 12 goldens re-blessed) |

### Notes

- Merged `plan-0199` (`aa62a9df9`) cleanly at `cb5490890` and added basal-only `with_footing` / `with_fill_materials` filters across `rocks.rs`, `driftwood.rs`, `undergrowth.rs` and `fungi.rs` so all `35` combined `0199 + 0200` catalog presets pass `0` foliage/overhang-curtain extrusion across all `7` `Habit`s.
- Updated `apps/flythrough/src/scene.rs::push_fungal_materials` in lockstep with `apps/flythrough/assets/materials.txt` for the earthy Vvardenfell palette and restrained `fungus glow` emission (`[1.22, 1.95, 1.30]`), and tightened `build_giant_mushroom` analytic XY bounds + `dress_with_brackets` near-only shelf build so `build_classes(1, 4, true)` stays `1,400.20 ms <= 1.5 s`.
- `mountains lake 12:00` `Rich` reads `17.916 ms` (`+1.32 ms` above `16.6 ms`) due to post-Plan-0166 temporal 3D froxels (`2.736 ms`, Plan 0180) and `FullTrace` liquid (`3.012 ms`, Plans 0034/0184), not Plan 0200 (`gpu:far raster = 1.684 ms` flat); all `Floor` scenes and all other `Rich` scenes meet `<= 16.6 ms`.
- Session 4 Run 3 (`a20f3b461`) halved lower `FungalGrove` snag/undergrowth/log densities (`[24000, 11000, 5500, 14000, 7000]`) while keeping giant umbrellas intact; `283f2eaad` synced `main` (`1f45186ea`, adding `43e718cdb` SHAs across `docs/nfr*`), and `f83f917c3` landed all Mode 4 Small fixes (`.with_footing(4)` on `grow_bracket_log` & `ruins` boulders/driftwood, stale doc/constant cleanups).

### Close triggers

- **Public API changed:** `svet_world::shape::{StoneSpec, stone_boulder, VesselSpec, vessel, FrondSpec, frond}`, `apps/flora::{undergrowth, rocks, driftwood, fungi}`, `flythrough::trees::biomes` `FungalGrove` region kind
- **Budget readings:** `docs/nfr.md` §7 (`1,400.20 ms <= 1.5 s` release `108`-item `outdoor` build), §3 (`21.89 MB <= 40 MB` combined 4-world `Prefab` + `FarCopy` RAM), §5 (`1.12–1.64x <= 2.0x` `--woods biomes` near-chunk gen vs bare hills; `fungal_core 1.64x`), §2 (RTX 3080 1080p `Floor` `far+hit`: `2.133 ms` outdoor `08:00`, `2.083 ms` ruins `lake`; `march GPU`: `Floor` `9.741–14.413 ms <= 16.6`, `Rich` `11.425–14.983 ms <= 16.6` across outdoor/FungalGrove/ruins/beach, `mountains lake Rich 17.916 ms` attributed to Plan 0180/0184 passes)
- **Tip check:** lavapipe close gate exit `0` at `f83f917c3` (`745/745` `flora`/`ruins`/`atoll`/`flythrough` `cpu` + `gpu_outdoor_fungal`, `7/7` `test-changed --sole --since main`, `cargo deny check` ok, `22/22` `ci-cheap.mjs`)
- **Outstanding `human` phases:** none

## Followups
