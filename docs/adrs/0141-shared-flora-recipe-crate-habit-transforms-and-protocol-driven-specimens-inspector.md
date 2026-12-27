# ADR-0141: Procedural flora and rock recipes live in `apps/flora` with habit transforms and a protocol-driven `Specimens` inspector

> **Status:** accepted 2026-12-27
> **Date:** 2026-12-26
> **Related plan(s):** [Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md), [Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md); extends [ADR-0091](0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md), [ADR-0101](0101-regions-are-seeded-sites-on-a-warped-jittered-lattice-and-what-a-region-plants-is-the-consumers-mix.md), [ADR-0102](0102-the-engines-terrain-primitives-are-integer-gradient-noise-with-derivatives-and-a-fixed-point-curve.md) and [ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md)

## Context

`crates/svet-world` already owns plant-agnostic space colonisation (`grow::colonize`), whorled and
crooked conifer builders ([Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md)),
concentric wood anatomy (`WoodDetail`, [Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md)),
pull-safe `PlantedSource` ([ADR-0091](0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md))
and warped Voronoi `Regions` ([ADR-0101](0101-regions-are-seeded-sites-on-a-warped-jittered-lattice-and-what-a-region-plants-is-the-consumers-mix.md)).
However, actual plant and rock recipes are fragmented across `apps/flythrough/src/trees/`,
`apps/ruins/src/vegetation/`, `apps/atoll/src/{flora,corals}.rs`
([Plan 0183](../plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md)) and `apps/terrain`
([Plan 0166](../plans/done/0166-mountains-with-kilometre-relief.md)).

Four limitations show up across those scenes:
1. **Uniform life stage and blobby broadleaves:** Every grown tree represents a healthy prime adult,
   broadleaves rely on isotropic ellipsoid colonisation + round `Drape` tubes without multi-leader
   scaffolds, horizontal leaf plates or dorsal root ridges, and `outdoor` plants a single generic
   ellipsoid `SHRUB` with zero boulders, driftwood or fungi.
2. **Thin-crown loss at clip level 3:** `MipRule::Porous` ([ADR-0114](0114-a-pixel-shades-from-prefiltered-surface-cells-at-its-footprint.md))
   preserves leaf-to-air porosity in thick crowns, but `1..=2`-voxel horizontal palm fronds and
   flat plates can stochastically downsample to zero solid cells by level 3 (`80 cm`).
3. **Startup and RAM caps:** Expanding variety across four scenes and a sixth fungal biome must fit
   inside `docs/nfr.md` §7 (`<= 1.5 s` parallel table build) and `<= 40 MB` bit-plane `Prefab` RAM
   with `+0` CLI flags or `RenderSettings` rows.
4. **Slow blind iteration:** Reviewing or tuning a procedural tree requires recompiling Rust and
   flying across a `1 km` streamed world to hunt for variants, while `svet-editor` ([ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md))
   enforces strict data-driven decoupling (`the_editors_source_names_no_entry` forbids naming any
   fly-through entry or species string inside `apps/editor`).

## Decision

We keep `crates/svet-world` strictly plant- and biome-agnostic — adding only generic deterministic
fixed-point geometric and mip mechanisms (multi-leader `grow::scaffold` with salted per-organ
streams, flat `Tips::Plates`, dorsal-ridged `Drape` root cross-sections, a non-empty L2/L3 crown
retention floor on `FarCopy`, and integer cube-projected `StoneField` and `Vessel` shape builders) —
and consolidate all reusable species, `Habit` (`Natural`, `Sapling`, `Ancient`, `Windswept`,
`DeadSnag`, `StormBroken`, `Uprooted`), undergrowth, fungus, coral, driftwood and boulder recipes
plus a plinth-grid `SpecimensSource` (`--source specimens`) in a `default-members` `apps/flora`
crate beside `apps/terrain` ([ADR-0102](0102-the-engines-terrain-primitives-are-integer-gradient-noise-with-derivatives-and-a-fixed-point-curve.md)).
Variety scales within `<= 40 MB` RAM and `<= 1.5 s` startup by deriving ecological states through
pure integer `Habit` recipe-to-recipe transforms, `Item::with_remaps` palette sharing and 24-way
`Turned` rotations before allocating extra `Prefab` builds. Live inspection and parameter tuning run
over game-agnostic `specimen` verbs (`list`, `load`, `set`, `reset`) in `svet_runtime::inspect`,
driving a data-driven `Tab::Specimens` dock tab in `svet-editor` that regrows and restamps the
selected specimen through `WorldWriter` without naming any species or knob in `apps/editor`.

## Consequences

### Positive
- **Clean engine/consumer boundary:** `crates/svet-world` names no oak, palm, fern, mushroom or
  boulder, while `flythrough`, `terrain`, `ruins` and `atoll` share one tested integer recipe
  catalog (`apps/flora`) without duplicating trigonometry, footing or habit logic.
- **High ecological variety per megabyte:** One species row produces saplings, ancient gnarled
  trees, windswept timberline forms, barkless dead snags, storm-snapped trunks (exposing
  [Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md)'s wood rings) and
  uprooted windthrow logs with root plates, sharing palettes and rotations inside `<= 40 MB` RAM.
- **First-class human and agent tuning:** Humans scrub live tree, rock and fungus knobs in
  `svet-editor`'s `Specimens` tab (`< 30 ms` CPU regrow + live GI/sun view) and compare entire
  families side-by-side in `--source specimens`, while agents drive the exact same `specimen`
  protocol lines over `--inspect` or headless stills with `+0` CLI flags.

### Negative
- **One more workspace app crate:** `apps/flora` joins `default-members` and
  `check-determinism.mjs` (zero external crate dependencies beyond `svet-world`).
- **Four more inspect protocol sub-verbs:** `svet_runtime::inspect` and `flythrough`'s inspect
  host maintain `specimen` (`list`, `load`, `set`, `reset`) and single-plinth `WorldWriter`
  restamping.
- **Wider golden churn on refresh:** Upgrading broadleaves, roots, habits, undergrowth and boulders
  shifts world hashes and outdoor/mountain/ruins/beach lavapipe goldens once per slice, requiring
  disciplined lavapipe re-blessing at close.

## Alternatives considered

### Alternative A: Wrap `treegen-native` via C FFI and voxelize its triangle meshes
Rejected. `treegen-native` requires a C++23 toolchain, evaluates geometry in `double` (`exact::sin`)
outside `check-determinism.mjs`, models foliage as UV alpha-cutout cards that alias at `10 cm`
voxel resolution, and outputs hollow surface shells that cannot carry concentric bark, sapwood and
heartwood `MaterialId` interiors for [Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md)
carving or [Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md) fracture.

### Alternative B: Put species rows, `Habit` rules, fungi and rock recipes inside `crates/svet-world`
Rejected. Embedding botanical species, fungal biomes and geological palettes in `crates/svet-world`
violates the engine/consumer split established by [ADR-0091](0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md),
[ADR-0101](0101-regions-are-seeded-sites-on-a-warped-jittered-lattice-and-what-a-region-plants-is-the-consumers-mix.md)
and [ADR-0102](0102-the-engines-terrain-primitives-are-integer-gradient-noise-with-derivatives-and-a-fixed-point-curve.md),
forcing game-specific art choices into core headless storage.

### Alternative C: Keep recipes app-local and hardcode a tree-editor panel in `apps/editor`
Rejected. Keeping recipes app-local duplicates `Habit`, boulder, driftwood and fern builders across
`flythrough`, `terrain`, `ruins` and `atoll` while pushing `apps/flythrough/src/trees/` against
file-size caps; hardcoding species names or knob schemas inside `apps/editor` breaks
[ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md) part 4 and
`apps/editor/tests/cpu/source.rs`.

## Outcome

Accepted at [Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md)'s close
(2026-12-27, `eee09f737`): `crates/svet-world` gained plant-agnostic `grow::scaffold`, `Tips::Plates`,
dorsal-ridged `Drape::dorsal_roots`, basal `Item::with_fill_materials`, and `FarCopy`'s L2/L3 porous
crown-retention floor; `apps/flora` joined `default-members` and `check-determinism.mjs` (`0` floats,
`0` `HashMap`, `0` wall clock) hosting 19 catalog presets, 7 ecological `Habit` transforms, analytical
`L1..L3` far coconut palms, multi-plate corals and `SpecimensSource`; and `svet_runtime::inspect`
`specimen` verbs (`list|load|set|reset|layout`) drive `svet-editor`'s protocol-driven `Tab::Specimens`
(`0` hardcoded species, category, knob, or host entry literals, `+0` CLI flags or `RenderSettings` rows).
Measured on ROG Zephyrus G15 GA503QS (`bc7c5a8d3` / `ce8ddd90f`): 4-thread release `outdoor` build
`1.06 s <= 1.5 s`, 4-world bit-plane `Prefab` + `FarCopy` RAM `20.52 MB <= 30 MB` (`<= 40 MB` track cap),
single-specimen live stage regrow `12.4–17.5 ms <= 30 ms`, RTX 3080 `Floor` 1080p `outdoor` `far + hit`
`2.276 ms <= 3.0 ms`, and `svet-editor` `Tab::Specimens` `egui` GPU `0.040 ms < +0.3 ms` closed and open.
`StoneField`, `Vessel` and `Frond` pure-integer builders (`svet_world::shape`), 4-tier `10 cm`
undergrowth (`WoodyBush`, `WoodlandFern`, `SedgeTussock`, `AlpineCushion`), erratic/stratified/mossy
boulders, `0.22x` damped-bedding talus scree, resting shoreline driftwood across `outdoor`,
`mountains`, `ruins` and `beach`, woodland fungi, 16 additional `Specimens` catalog presets (`35`
total, `0` `apps/editor` edits), and the rare sixth `Regions` Vvardenfell `FungalGrove` biome
(`25–40 m` crooked buttressed giant mushrooms with restrained `2.33x` `00:00` night glow) shipped at
[Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md)'s close (2026-12-27,
`f83f917c3`; `108`-item `outdoor` release build `1.40 s <= 1.5 s`, combined 4-world RAM `21.89 MB <= 40 MB`,
`--woods biomes` near-chunk gen `1.12–1.64x <= 2.0x`, RTX 3080 `Floor` `far + hit` `2.133 ms` outdoor /
`2.083 ms` ruins, `+0` knobs and `+0.00 ms` shader cost).
