# 0122: Tree models with real variety: size classes from shrub to giant, species with seeded ranges and their own colours, and a first region map

> **Status:** done 2026-12-03, v0.91.0 (approved 2026-12-02, owner: "go 0122"). Close review (re-run after the fix pass): clean; four size classes to 35-60 m giants, five species, regions the owner judged distinct; `--woods first` stays the default, `sizes` and `biomes` are settings whose far memory, near census and 3 s start-up line are owed before either becomes a default; the switched outdoor start reads 5 loading frames again (the vines off by default, Plan 0121), so the Notes' failing `gpu_loading` line is history (backlog, "Plan 0122's leftovers")
> **Guesses (each one the owner can overturn at the go):**
> - **Size classes:** shrub 1 to 2 m, small 5 to 9 m (Plan 0116's rows as built), tall 12 to
>   25 m, giant 35 to 55 m broadleaf and up to 60 m conifer. Giants grow only in giant groves.
> - **Species:** two tall (a lobed broadleaf, a tiered conifer), one columnar pale-barked tall,
>   and two giants (a broadleaf and a conifer). Variants per species are 6 for tall and 4 for
>   giant, each giant stored in one turn.
> - **Regions:** a 2048-voxel (204.8 m) lattice, a warp of 256 voxels, and a dithered border of
>   192 voxels. The kinds are mixed wood, conifer stand, giant grove, glade and scrub.
> - **Ground:** each region kind swaps the hills' top row (owner question 3).
> - **Extent:** under `--woods biomes` the woods cover the whole hills, not only Plan 0116's
>   307 m tree box (owner question 4).
> - **`--woods first`** stays byte-identical to Plan 0116's grown planting, so 0116's pins and
>   its Phase 8 stand untouched.
> - **The lane** is stacked on `plan-0116` at 07ef8cba.
> **Created:** 2026-12-02
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), the target look's world lane
> **Related ADRs:** [ADR-0101](../../adrs/0101-regions-are-seeded-sites-on-a-warped-jittered-lattice-and-what-a-region-plants-is-the-consumers-mix.md)
> (proposed with this plan: the region map and the mix hook),
> [ADR-0091](../../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)
> (the scatter, the items, the far copies this extends),
> [ADR-0028](../../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)
> (the clip levels a giant must survive),
> [ADR-0090](../../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (rule 1: a generation pass has no profile)
> **Source:** the owner's verdict at Plan 0116's Phase 7 near window, 2026-12-02: "this is the
> right direction. trees looks interesting, but we need to work on models, make some of them
> taller, some really huge, give more variety. maybe this could be a good start for bioms.
> maybe follow up plan needed for trees models". From the backlog, this plan also takes
> Archreon's "three shades per tree crown" ("The atmosphere and the palette do most of the
> work").
> **Starts after:** Plan 0116's Phase 7 near answer (07ef8cba). It extends 0116's grower,
> scatter and rows, so the lane branches from `plan-0116`. **Phases 1 to 6 are headless or
> near-only and need none of Plan 0033's render half.** Judging giants at the far switches
> waits for 0033's render half, as 0116's far half does. Plan 0116's Phase 8 pins
> `--woods first`, and this plan's Phase 8 pins `--woods biomes`. Either can run first.
> **Exploration (lane rules 2b):** Phases 4 and 6 are exploration, and the owner's window in
> Phase 7 is their gate. Every phase lands its CPU tests of data, determinism and API.

## TL;DR

The hills grow trees in **four size classes**, each its own scatter layer with its own spacing:
shrubs, Plan 0116's small trees, tall trees of 12 to 25 m, and **giants of 35 to 60 m** (350 to
600 voxels). Five new species have seeded parameter ranges per variant: height, crown radii,
lobes, lean and a bend toward light or down. Each species has its own palette of three leaf
rows, chosen per leaf mass, and a plant may swap rows by its hash.

The grower gains what the big trees need:
- crowns built from lobes and turned profiles;
- points kept only in the crown's outer shell;
- a tropism;
- a cap on the trunk's radius;
- whole small crowns grown at the tips of a giant's scaffold;
- a rasteriser and a far-copy build whose memory follows the bricks written, not the box (a
  giant's box is 79 M voxels).

In the world:
- a giant's foot is filled down to the ground, and no trunk floats (a test counts the
  exceptions and asserts 0);
- a turned item is a view of one stored prefab, not four copies.

`svet-world` gains `regions` (ADR-0101): seeded sites on a warped jittered lattice, the nearest
two and the distance to their border. The scatter gains a `mix` hook. The fly-through maps
regions to five kinds (mixed wood, conifer stand, giant grove, glade, scrub), each with its own
densities, species mix and ground row. `--woods first|sizes|biomes` switches between Plan 0116's
woods, the classes everywhere, and the regions. **The first thing seen** is a giant standing
over Plan 0116's forest from the forest spawn under `--woods sizes`, and a CPU test that the
giant is one piece of the height its row asks for.

## Context & problem

- **The models are one size.** Plan 0116's rows (`apps/flythrough/src/trees/grown.rs` on
  `plan-0116`) top out at 64 to 78 voxels (6.4 to 7.8 m): a broadleaf ellipsoid at z 56 of
  radii (22, 22, 16), a conifer cone of 64, bare at z 50. Each species has 4 to 8 variants from
  one parameter row, so variety comes from the seed alone. The owner wants some taller, some
  really huge, and more variety.
- **The grower does not scale.** Plan 0116 Phase 2 measured colonisation at 600 points
  inside a crown of radii 20 to 22. At that point density, a giant crown of radii
  (150, 150, 120) holds about 210 000 points: 4/3 π × 150 × 150 × 120 = 11.3 M voxels³ at one
  point per 54. It also takes about six times the rounds. Scaled up like that, a variant costs
  about 2 000x Plan 0116's 17.6 ms. The crown also fills with leaf through its volume, where a
  real big crown is leaf masses on an outer shell over bare limbs.
- **The build's memory follows the box.** `rasterise` allocates a dense
  `Vec<Option<MaterialId>>` over the skeleton's box at 4 B a voxel. `Prefab::level` builds a
  dense cube of the box's largest edge at 2 B a voxel, once per level. For a giant of 380 × 380
  × 550 voxels, `rasterise` holds 318 MB. The far build holds a 560³ cube, 351 MB, three times
  in turn. On four build threads that is up to about 2.7 GB of transient peak under a 6 GiB scope.
- **The stored tables are four times the reading.** Plan 0116's 2.38 MB counts each item's
  base prefab. `Item::new` also stores the three other z turns as copies, and the far copies
  per turn. So the stored tables are about 4x that (arithmetic; Phase 1 reads it). For giants
  this is the difference between about 125 MB and about 500 MB (Budgets).
- **A thick trunk floats on a slope.** An item stands on its anchor's column. With a trunk of
  radius 25 on a 1-in-2 slope, the ground falls 12 voxels across the trunk, so the downhill
  side hangs over air. Plan 0116's `rest` fills under every column of an item, which suits a
  log, not a tree with branches.
- **Variety is the same everywhere.** A layer picks its item by hash with fixed weights. Density
  can vary by column (`PlantSurface::sample`), but the mix cannot. Nothing makes a place.
- Touches `docs/nfr.md` section 3 (tables, mixed bricks near and far), section 5 (generation
  near and coarse) and section 7 (the grower at load, time to first frame).

## Decision

- **A size class is a scatter layer.** The layers are giants (0), tall (1), small (2, Plan
  0116's tree layer), shrubs (3) and logs (4). Each later layer has a cross radius to the earlier
  ones, so a giant clears the trees about its trunk. A layer's reach is its largest item's. If
  giants shared the tree layer, every tree chunk would pay a giant's reach, so they do not.
  `--woods first` is Plan 0116's three layers exactly.
- **The grower gains:**
  - **envelopes:** `Revolved`, a solid of revolution with an integer radius table along its
    height, for tiers, columns, umbrellas and teardrops; `Union`, for lobed crowns; and
    `Shell`, an envelope minus a scaled copy of itself, so points sit in the outer shell;
  - **`GrowParams::tropism`**, a fixed-point vector added to each step's pull sum before the
    integer normalisation;
  - **`Skeleton::cap_root(r)`**, which scales every radius by `r / root` (floor one voxel) after
    the pipe model, so a giant with hundreds of tips keeps a believable trunk;
  - **`Tips::Crowns`**: at every scaffold tip, a small crown grown once per species (a set of
    cluster variants), stamped with its root on the tip. The scaffold tip's radius is the
    cluster's root radius, so the pipe model runs through the joint.
  A giant is a scaffold of about 1 500 points with a step of 6 voxels, carrying a few hundred
  clusters of shrub size, at about the cost of one Plan 0116 tree plus the clusters' stamps.
  **`rasterise` writes into a brick-sparse builder** and **the far build runs tile by tile**,
  so a build's peak follows the bricks written (a giant's is about 12 MB, not 670 MB). The
  bytes are equal to the dense paths.
- **In the world.** **`Item::footing(depth)`**: the columns of the item's lowest `depth`
  voxels above its anchor are filled down to the ground, read from the inner source's voxels
  with Plan 0116's `ColumnReader` within `REST_DEPTH`. A giant grows a root flare on the
  downhill side, and nothing of its foot hangs. **Turns are views:** `Item` stores one prefab
  and one far copy per level. The masked write and the coarse write read them through the z
  turn (a brick-index map and a voxel permutation inside the brick), with bytes equal to the
  copies. **A plant may carry a row remap**: `Item::remaps`, a short list of `(from, to)`
  material pairs. The pick hash chooses one, and it applies near and far.
- **Regions (ADR-0101).** `svet_world::regions::Regions { seed, cell_log2, jitter, warp }`:
  `sample(xy) -> RegionSample { site, next, edge }`, integer throughout, from 25 site hashes
  and two `ValueNoise` samples. `RegionSample::blend(band, h)` dithers the border.
  `PlantSurface::mix(layer, xy) -> u8` picks one of `Layer::mixes`. Mix 0 is the items' own
  weights, so every pinned planting is unchanged.
- **In `apps/`.** The species rows with their seeded ranges, the palettes, the five region
  kinds (densities and mixes per layer, a ground row), the region surface, `--woods`, and two
  named spawns. Nothing under `crates/` names a species, a kind or a biome.

We rejected:
- **Growing every plant at chunk time** for per-instance variety. A giant spans up to 490
  chunks, and a per-plant cache would need a lock across generation, which ADR-0100 and Plan
  0114 refuse.
- **Uniform scaling of Plan 0116's rows.** Cost grows with volume, and a 6x crown fills solid.
- **Giants in the tree layer.** Reach.
- **Storing four turns of a giant.** Memory.

The region map's alternatives are ADR-0101's.

## Architecture diagram

```mermaid
flowchart LR
    subgraph consumer[apps/flythrough]
        SPEC[species rows\nranges, palettes]
        KINDS[region kinds\ndensity, mix, ground row]
        SURF[surface:\nsample, mix, turn]
    end
    subgraph world[svet-world]
        GROW[grow: Revolved, Union, Shell,\ntropism, cap_root, Tips::Crowns,\nsparse rasterise] --> ITEMS[items: one prefab,\nfar copies, footing, remaps]
        REG[regions: sites,\nnearest two, edge] --> SURF
        SC[scatter: five layers,\nmix hook] --> PL[PlantedSource:\nturn views, footing]
        ITEMS --> PL
    end
    SPEC --> GROW
    KINDS --> SURF
    SURF --> SC
```

## Implementation phases

### Phase 1: A tall tree and a giant on the hills, built within bounded memory (walking skeleton)
- **Owner skill:** dev
- **What:**
  - **First,** `the_first_woods_are_plan_0116s` is pinned at the stack base, before any code
    changes.
  - **The build:** `rasterise` writes into a brick-sparse builder, and `Prefab::levels` builds
    tile by tile over 64-voxel tiles with the apron its rule reads, all three levels from one
    pass.
  - **The woods:** `--woods first|sizes` (`first` by default) and the five layers under `sizes`.
  - **The rows:** one tall broadleaf row and one giant broadleaf row on the existing grower,
    with parameters scaled from Plan 0116's broadleaf (`GrowParams::scaled(s)`: step,
    influence, kill and tip radii times `s` in fixed point). They are crude on purpose, and
    Phase 4 replaces them.
  - **The mode in the window:** `--woods` shows its mode in the banner or the mode row,
    whichever keeps the outdoor banner within its 9-row cap.
- **Files touched:** `crates/svet-world/src/grow.rs` (and a new `grow/sparse.rs` if `grow.rs`
  nears its cap), `crates/svet-world/src/prefab.rs`, their tests,
  `apps/flythrough/src/trees.rs`, new `apps/flythrough/src/trees/woods.rs` (the layers per
  mode), `apps/flythrough/src/trees/grown.rs`, the flag table, `docs/flythrough.md`,
  `apps/flythrough/tests/planted.rs`, `docs/plans/logs/0122.md`.
- **Done when:**
  1. `the_first_woods_are_plan_0116s` (CPU, under 2 s): under `--woods first`, every chunk of
     the 4 × 4 × 2 block over the forest spawn hashes to the value pinned at 07ef8cba, and
     Plan 0116's `scatter_vector`, `growth_is_pure` and `forest_vector` pass unchanged.
  2. `sparse_rasterise_is_the_dense_one` (CPU, under 3 s): for the 26 grown items of Plan
     0116's rows at seed 1, the sparse builder's prefab ids equal the dense path's.
     `tiled_far_copies_are_the_cube_ones`: their far copies at levels 1 to 3 equal the cube
     build's.
  3. `a_giant_is_one_piece` (CPU, under 5 s; a guess, read): for 2 seeds, the giant row's
     prefab is one 6-connected piece, its base voxel is wood, and its top written voxel lies
     350 to 550 voxels above its anchor. `a_tall_tree_is_one_piece`: the same for 4 seeds at
     120 to 250.
  4. `the_classes_keep_their_spacing` (CPU, under 2 s): over a 4096² square at full density, no
     two survivors of one layer are closer than its radius, and no tall, small or shrub
     survivor lies within its cross radius of a giant.
  5. The order test (`planting_is_the_same_in_any_chunk_order`) holds under `--woods sizes` on
     a 4 × 4 × 2 block holding a giant's trunk (CPU, about 3 s).
  6. The fly-through opens `--source outdoor --trees forest --tree-form grown --woods sizes
     --spawn forest` headless. Its still shows a giant over the small trees, and the mode word
     reads `sizes`.
  7. Readings: build time per class (median of 4 seeds, 1 thread), each build's peak RSS
     delta, a giant against a small tree, and the tables' stored bytes (base, turns and far
     copies counted apart) for `first` and `sizes`.

### Phase 2: The grower's new shapes
- **Owner skill:** dev
- **What:** `Revolved`, `Union` and `Shell` envelopes; `GrowParams::tropism`;
  `Skeleton::cap_root`; `Tips::Crowns` (cluster variants grown once, stamped root-on-tip, the
  scaffold tip's radius set to the cluster's root radius before `radii`). Everything is in
  fixed point, and a contains test is an integer comparison.
- **Files touched:** `crates/svet-world/src/grow.rs`, new `crates/svet-world/src/grow/envelopes.rs`
  and `grow/crowns.rs`, `grow/tests.rs`.
- **Done when:**
  1. `a_revolved_envelope_is_its_profile` (CPU, under 1 s): over every voxel centre of its box,
     `contains` equals a brute-force test against the radius table interpolated in integers.
     `a_union_is_any_of_its_parts` and `a_shell_is_the_envelope_less_its_core` hold likewise.
  2. `tropism_bends_growth` (CPU, under 2 s): for 16 seeds in one envelope, the mean z of
     the steps' unit vectors with tropism `(0, 0, -t)` is below the mean with `(0, 0, 0)`, and
     the mean with `(0, 0, +t)` is above it.
  3. `capped_radii_keep_their_ratios` (CPU, under 1 s): after `cap_root(r)`, the root's radius
     is `r`, and every node's radius is its pipe radius times `r / root`, floored, at least one
     voxel.
  4. `crowns_sit_on_their_tips` (CPU, under 3 s): for 2 seeds of a scaffold with crown tips,
     every cluster's root voxel is a scaffold tip's voxel, every scaffold tip's radius equals
     its cluster's root radius, and the prefab is one 6-connected piece.
  5. `growth_is_pure` gains one pinned id per new envelope, one for tropism and one for crown
     tips. They are asserted on both CI arms.
  6. A reading: build time and stored bytes per mode (median of 4 seeds, 1 thread), and a
     scaffold with crown tips at giant size.

### Phase 3: Giants in the world: the footing, turns as views, the far levels
- **Owner skill:** dev
- **What:** `Item::footing(depth)` in `PlantedSource`'s near write and at level 1, where the
  drape is laid on the coarse column; turns as views in the near and coarse writes, with
  `Item` storing one prefab and one far copy per level; the giant layer's exclusions widened by
  its trunk radius (the mouth, the path, the spawns).
- **Files touched:** `crates/svet-world/src/plant.rs`, `plant/drape.rs`, `plant/far.rs`,
  their tests, `apps/flythrough/src/trees.rs`.
- **Done when:**
  1. `trunks_never_float` (CPU, about 3 s): on `drapes_never_float`'s six grounds, under 16
     seeds of a footing item with a trunk of radius 25, for every column of the item's lowest
     `depth` voxels, every voxel from the column's ground up to the item's lowest voxel there is
     item or inner solid. **Zero exceptions:** the test counts the violations and asserts 0.
     The same holds over the hills for every giant of the 4096² square about the forest spawn.
  2. `a_turn_is_a_view_of_its_prefab` (CPU, under 5 s): for every item under `--woods sizes`
     (giants for 2 variants) and each of the four z turns, the chunks a plant meets are equal
     through the view and through the turned copy, near and at clip levels 1 to 3.
  3. `far_copies_match_the_downsample` holds at its 1 % share per level (Plan 0116's answered
     bar) over a block holding a giant, at levels 1 and 3.
  4. `a_giant_survives_the_far_levels` (CPU, under 3 s): at each level `n`, the copy's top
     cell lies within one cell of the prefab's top `>> n`, and the trunk's cells are
     continuous from the base cell to the crown's lowest cell.
  5. Readings: stored table bytes before and after the views; chunk generation over 64 chunks
     in a giant's box against the bare hills; coarse generation per clip chunk at each level
     with and without giants (RTX host CPU, median).

### Phase 4: The species and their variety (exploration)
- **Owner skill:** dev
- **What:**
  - **The rows,** in a new `apps/flythrough/src/trees/species.rs:`
    - tall broadleaf: a `Union` of 2 to 4 ellipsoid lobes in a `Shell`;
    - tall conifer: a `Revolved` profile with 4 to 7 tiers and an upward tropism;
    - columnar tall: a narrow `Revolved` with a pale bark row;
    - giant broadleaf: a lobed `Shell` scaffold with crown tips, a root drape of radius up to
      120 and a footing;
    - giant conifer: a clear trunk to about 60 % of its height, a narrow tiered crown, a
      red-brown bark row and a footing.
  - **Ranges:** each row is drawn per variant from seeded ranges: height, crown radii, lobe
    count and offsets, a lean of 0 to 8 degrees (the crown's centre offset; the trunk grows to
    it), and tropism.
  - **Colour:** each species has a palette of three leaf rows and a bark row in the material
    table, with Plan 0112's speckle and drift per row. A leaf mass picks one of its palette's
    rows by its node's hash. Plan 0116's small rows gain a remap list, so a small tree may wear
    another species' palette.
  - **Remaps in `svet-world`:** `Item::remaps` and the pick hash's choice, near and far.
  - **Where they plant:** under `--woods sizes`, every class grows everywhere at the Phase 1
    densities.
- **Files touched:** `apps/flythrough/src/trees/species.rs` (new), `trees/grown.rs`,
  `trees/woods.rs`, the outdoor material rows (`apps/flythrough/src/outdoor.rs` or its
  materials file), `crates/svet-world/src/plant.rs` (the remap) and its tests,
  `docs/plans/logs/0122.md`.
- **Done when:**
  1. `a_remap_changes_only_its_rows` (CPU, under 1 s): a plant stamped with remap `k` equals the
     unremapped stamp at every voxel, except voxels of a `from` row, which hold its `to` row.
     The far copies behave the same.
  2. The order test holds under `--woods sizes` with every species. `trunks_never_float` holds
     with every footing row.
  3. Readings: build time of all variants on 1 and 4 threads; stored table bytes against the
     Budgets' 192 MB cap; chunk generation (median of 64 chunks) for `first` and `sizes`;
     stills of each species from 20 m and 60 m under `live/p4/`.

### Phase 5: Regions and the mix: the first biomes
- **Owner skill:** dev
- **What:**
  - **`svet-world`:** `regions.rs` (ADR-0101): `Regions`, `RegionSample`, `blend` (the bisector's root by
    `grow::isqrt`). `PlantSurface::mix` and `Layer::mixes`.
  - **`apps/`:** `trees/biomes.rs`: the five kinds as rows (densities per layer, a mix per
    layer, a ground row), picked per site by weight from the site's hash. The surface's
    `sample` and `mix` read the dithered region of the column.
  - **`--woods biomes`:** planting over the whole hills (Plan 0116's box no longer bounds it),
    with the mouth, path and spawn exclusions kept. The hills' top row is swapped per kind
    (owner question 3).
  - **Two named spawns:** `--spawn grove` (the giant grove's site nearest the forest spawn at
    the seed) and `--spawn edge` (the nearest border between a grove and a glade).
  - **An example,** `examples/regions_map.rs`, writes a PNG of the kinds over 4 × 4 km for the
    window.
- **Files touched:** new `crates/svet-world/src/regions.rs` (and `regions/tests.rs`),
  `crates/svet-world/src/scatter.rs`, `plant.rs`, `lib.rs`; new `apps/flythrough/src/trees/biomes.rs`,
  `trees/woods.rs`, `apps/flythrough/src/outdoor.rs` (the top row by kind), the spawn and flag
  tables, `docs/flythrough.md`, `apps/flythrough/examples/regions_map.rs`.
- **Done when:**
  1. `the_nearest_sites_are_the_brute_force` (CPU, under 1 s): for 4 096 hashed columns at cell
     2048 with jitter at its maximum and the warp on, the nearest and second-nearest sites equal
     a brute force over the 9 × 9 cells around the column, and `edge` equals the brute force's
     integer bisector distance.
  2. `regions_vector` (CPU, under 1 s): a fixed seed with the warp on. A hash of `(site cell,
     next cell, edge)` over 256 × 256 columns at a stride of 64 voxels is pinned on both CI
     arms.
  3. `the_band_dithers_and_the_core_does_not` (CPU, under 1 s): with band 192, every column
     with `edge >= 192` blends to its nearest site. Among the columns of a 4096² square with
     `edge < 32`, the second site's share lies in 0.40 to 0.52. The expected share is
     `(192 - 16) / 384` = 0.458 for an edge spread evenly over 0 to 31.
  4. `a_mix_changes_the_pick_not_the_spacing` (CPU, under 1 s): a layer with two mixes and a
     `mix` hook that splits the plane at x = 0 has the same survivors as the one-mix layer.
     Its plants at x < 0 come only from mix 0's non-zero weights, and at x >= 0 only from mix
     1's.
  5. The order test holds under `--woods biomes` over a 4 × 4 × 2 block across a region
     border. `the_first_woods_are_plan_0116s` and `scatter_vector` still pass.
  6. The fly-through opens `--woods biomes --spawn grove` and `--spawn edge` headless, with the
     mode word shown. `regions_map` writes its PNG.

### Phase 6: Readings for the window (exploration)
- **Owner skill:** dev
- **What:** readings only, on the RTX host and taken under the exclusive perf lock. The load
  is recorded.
  - **Generation:** chunk generation (median of 64 surface chunks) in a giant grove, a
    conifer stand, a glade and across a border, against the bare hills. Coarse generation per
    clip chunk at each level in the same places.
  - **Memory:** `world_budget --source outdoor --far 3,22` under `first` and `biomes`: `Full`
    bricks per level, the far mirror and CPU bytes. The near census at the default residency,
    and the process peak.
  - **Start-up:** load time and time to first frame on the forest spawn and on `grove`.
  - **The frame:** the hit pass's time on a slow pan at `grove` against `forest` (Plan 0116
    Phase 6's rig).
  - **The window's material:** stills and pans at `grove`, `edge` and the forest spawn for each
    `--woods` mode, and the `regions_map` PNG.
  - **Not taken here:** the far switches with giants. They wait for Plan 0033's render half,
    and the log says so.
- **Files touched:** `docs/plans/logs/0122.md`, the readings' `mod reading`.
- **Done when:** the readings log holds each table with machine, load and commit, and the
  Budgets rows read against their projections.

### Phase 7: The owner's window
- **Owner skill:** human
- **What:** the owner flies `--woods first`, `sizes` and `biomes` from `forest`, `grove` and
  `edge`, on Linux. He picks the size ranges per class, the species rows he keeps, the giants'
  rarity, the region size, warp and band, the kinds' densities, mixes and ground rows, and the
  palettes. If Plan 0033's render half has merged, he also judges the giants at the far
  switches; if not, that half waits as Plan 0116's does.
- **Done when:** the picks are in the readings log.

### Phase 8: The picks as defaults and tests
- **Owner skill:** dev
- **What:** the picked rows and region parameters as defaults, and `--woods biomes` as the
  default if picked (`first` and `sizes` stay settings: they cost nothing when off).
  `the_outdoor_path_flies_in_air` must hold under the new default. Where a crown meets the
  computed path, the lever is the path's clearance per layer by reach, never an edit to the
  path or the scene. Fixed cross-platform vectors, a golden, and the readings into `docs/nfr/`.
- **Files touched:** `crates/svet-world/tests/plant_vectors.rs`, `crates/svet-world/src/regions/tests.rs`,
  `apps/flythrough/tests/gpu_outdoor_golden.rs`, `apps/flythrough/src/trees/*`, `docs/nfr/03-memory.md`,
  `docs/nfr/05-streaming.md`, `docs/nfr.md` sections 3, 5 and 7.
- **Done when:**
  1. `biomes_vector` (CPU, under 5 s, both CI arms): seed 1, the picked rows, the per-chunk
     hashes over 2 × 2 × 1 chunks at `grove` and at `edge`, and one giant variant's prefab id.
  2. The golden `planted_biomes.png` in `gpu_outdoor_golden` (lavapipe, SSIM floor 0.98) from
     the `grove` spawn, under 10 s on lavapipe. Over that, it is born `#[ignore = "soak"]` and
     the log says so.
  3. The nfr readings name machine and commit.

## Data shapes

```rust
// illustrative
pub struct Revolved { pub base: [i32; 3], pub height: u32, pub radii: Vec<u16> /* even steps up */ }
pub struct Union(pub Vec<Box<dyn Envelope>>);
pub struct Shell<E> { pub outer: E, pub core: u16 /* the core's scale, of 256 */ }
pub struct GrowParams { /* Plan 0116's fields */ pub tropism: [i64; 3] /* fixed point */ }
pub enum Tips { None, Blobs(TipBlobs), Crowns(Arc<[Grown]>) }
impl Item { pub fn footing(self, depth: u8) -> Self; pub fn with_remaps(self, r: Vec<Vec<(MaterialId, MaterialId)>>) -> Self; }
pub struct Layer { /* Plan 0116's */ pub mixes: Vec<Vec<u16>> /* empty: the items' weights */ }
pub trait PlantSurface { /* Plan 0116's */ fn mix(&self, layer: u8, xy: [i32; 2]) -> u8 { 0 } }
pub struct Regions { pub seed: u64, pub cell_log2: u8, pub jitter: u16, pub warp: Option<(u32, i32)> }
pub struct Site { pub cell: [i32; 2], pub at: [i32; 2], pub hash: u64 }
pub struct RegionSample { pub site: Site, pub next: Site, pub edge: i32 }
```

**The classes, worked** (10 cm voxels, 64-voxel chunks; a level-`n` clip cell is `2^n` voxels,
and a clip chunk is 64 cells; the radii and cells are guesses Phase 7 picks):

| class | height (voxels) | crown radius | trunk radius | layer cell / radius | reach | chunks a plant meets (x, y, z) | cells tall at L1 / L2 / L3 |
|---|---|---|---|---|---|---|---|
| shrub | 10 to 20 | 6 to 10 | 1 | 16 / 10 | about 12 | 1 to 2, 1 to 2, 1 | under 3 at L3: gone |
| small (0116) | 50 to 90 | 14 to 24 | 2 to 4 | 32 / 30 | 48 (roots) | 2, 2, 2 | 45 / 23 / 11 |
| tall | 120 to 250 | 30 to 70 | 4 to 8 | 64 / 90 | about 90 | 3 to 4, 3 to 4, 3 to 5 | 125 / 63 / 31 |
| giant | 350 to 600 | 80 to 160 | 12 to 30 | 256 / 450 | about 200 | 6 to 7, 6 to 7, 6 to 10 | 300 / 150 / 75 |

- **A giant's box.** 380 × 380 × 550 voxels: a crown of radius 150 with a lean of up to 40.
  That is 48 × 48 × 69 brick slots (159 000, a 0.64 MB index at 4 B) and at most
  7 × 7 × 10 = 490 chunks. Its trunk, 24 to 60 voxels across, is 3 to 7 cells wide at level 3,
  so it survives every level. A tall tree's trunk, 8 to 16 voxels, is 1 to 2 cells at level 3.
  A small tree's is gone there, as in Plan 0116.
- **The scatter per chunk.** For each layer, the cells sampled are about
  `(ceil((64 + 2 (reach + radius)) / cell) + 1)^2`:
  - giants (64 + 1 300) / 256: at most 49;
  - tall (64 + 360) / 64: at most 64;
  - small (64 + 156) / 32: at most 64;
  - shrubs (64 + 44) / 16: at most 64;
  - logs (64 + 160) / 64: at most 25.

  That is about 270 samples. At 25 site hashes each under `biomes`, it is about 6 700 hashes a
  chunk, tens of microseconds against Plan 0116's 6.2 ms grown chunk.
- **A giant's bytes** (a guess, read in Phases 1 to 4). There are 250 to 400 clusters of about
  25 mixed bricks each after overlap, and the scaffold and trunk add about 1 500. At about 1 KB a
  mixed brick (512 voxels at 2 B), that is 5 to 12 MB per variant.

## Budgets

| `nfr.md` figure | projection (a guess unless worked) | how the close measures it |
|---|---|---|
| Section 3, RAM, the item tables | worked from the guesses: Plan 0116's rows 2.4 MB base; tall 3 species x 6 variants x about 1.5 MB = 27 MB; giants 2 x 4 x about 8 MB = 64 MB; far copies about a third more: **about 125 MB stored with turns as views, about 500 MB with four stored turns**. A cap of 192 MB; over it, giants drop to 2 variants per species | Phases 1, 3, 4: stored bytes counted apart (base, turns, far) |
| Section 3, transient build peak | worked: dense `rasterise` 318 MB and the far cube 351 MB per giant per thread, up to about 2.7 GB on 4 threads; sparse, about the written bricks, about 12 MB per giant | Phase 1: peak RSS per build |
| Section 3, RAM and mirror, near | worked from Plan 0116's census (grown +37 600 `Full` bricks per 16 x 16 chunks): a tall stand about 1.6x that per area (a guess); a grove's near disc (radius 102 m) holds about 5 giants at radius 450, about 40 000 mixed bricks | Phase 6 census at the default residency |
| Section 3, far field VRAM | worked: whole hills planted on 60 % of the land, Plan 0116 Phase 5's added bricks per surface clip chunk (108, 85, 48 at L1 to L3) over about 1 520 columns x 1.5 surface clip chunks per level, at brief 2b's 241 B per `Full` brick (0.161 GB over 667 973): **about +0.08 GB**, against Plan 0033's 0.5 GB forest line | Phase 6, `world_budget --far 3,22` under `first` and `biomes` |
| Section 5, a chunk's generation | grown forest 1.60x bare (Plan 0116); a giant grove's chunk at most 2x bare (a guess); regions add tens of microseconds | Phases 3, 4, 6: 64 chunks, median |
| Section 5, coarse generation | Plan 0116's grown level 1 reads 31.2 ms against 2.39 bare (13x, the level-1 drapes). With the whole hills planted, every surface level-1 clip chunk pays it: about 2 300 x 31 ms, **about 71 s of worker time to fill level 1** (arithmetic) | Phase 6; the lever is in Risks |
| Section 7, start-up | Plan 0116's set takes 72 ms on 4 threads. Giants guessed at 0.3 to 1 s a variant on one thread, the whole set 1 to 2.5 s on 4, against the 3 s first-frame line (the forest met it at 1 246 ms) | Phases 1, 4 (load), 6 (time to first frame) |
| Section 2, frame | none on any profile (ADR-0090 rule 1); the hit pass over giant crowns is read | Phase 6, RTX |

## Risks & open questions

- **Determinism.** The places where float would creep in are tropism's normalisation, the
  revolved radius interpolation, the bisector distance, the warp and the scaled parameters.
  Each is integer or fixed point with `isqrt`, and ties go to the lower index. The vectors
  (Phases 2, 5 and 8) guard them on both CI arms. `check-determinism.mjs` runs at every phase.
- **Memory while building.** The sparse builder and the tiled far build come first, in Phase 1,
  because a giant built on the dense paths can take the 6 GiB scope down on four threads.
- **Start-up time.** If the giants push the first frame past 3 s, the levers are fewer giant
  variants, or a consumer-side cache of grown items keyed by the rows' hash (not in this plan).
  A world without its giants until they are built is never one of them: that breaks pull-safety.
- **The level-1 coarse cost under whole-hills planting** (Budgets). If Phase 6 reads it
  holding the far field's fill back, the lever is an amendment: drapes at level 1 only for
  tall and giant items, whose roots are at least a cell wide. Plan 0116's rule otherwise
  stands.
- **Vines on giant limbs.** Plan 0115's vines wrap the forest (`vined(forest)`), so a limb may
  read as a lip. The stills show it, and the window says whether that is wanted. The rule's
  material filter is Plan 0115's to change.
- **A giant over the tester's path.** Phase 8 holds `the_outdoor_path_flies_in_air`. The lever
  is a clearance per layer by reach.
- **Roots over relief.** A giant's root drape of radius 120 still ends where the ground leaves
  Plan 0116's 32-voxel window. On steep hills, large roots end short. A window per drape is a
  possible amendment if the window shows it.
- **Thin limbs far.** At level 3 a scaffold limb under 4 voxels thick is dropped, and its
  clusters float. Plan 0116's 1 % share bar accepts sub-cell loss. The window judges whether a
  far giant reads as one tree.

## What this plan does NOT do

- No terrain shape per region (heights, cliffs, erosion, rivers): the backlog's terrain
  entries and Plan 0114's canyon.
- No climate fields. ADR-0101 leaves them to the consumer, read at a site.
- No grass or tall grass per region: Plan 0081's successor.
- No growth over time, seasons or wind sway.
- No per-plant scale: variety is variants, turns and remaps.
- No cards for far giants: Plan 0116's Phase 6b trial covers every item.
- No `.vox` giants and no consumer cache of grown items.
- No `Regions` under Plan 0114's ruin sites (that plan may adopt it later), and no region kind
  in `crates/`.
- No change to Plan 0116's rows or defaults: `--woods first` is them.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to [`docs/plans/logs/0122.md`](../logs/0122.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: a tall tree and a giant, bounded build memory | dev | done; deviation: the far levels reduce one tiled pass each (logs/0122.md); readings queued under the lock | 29feee82 |
| 2: the grower's new shapes | dev | done; Phase 1's readings and headless run in its log section | e64d86b2 |
| 3: giants in the world | dev | done; bar 4's trunk read as connected cells (logs/0122.md) | 837212d8 |
| 4: the species and their variety | dev | done; remap blit in `stamp.rs`, species stills moved to Phase 6 (logs/0122.md) | 73677f10 |
| 5: regions and the mix | dev | done; `Regions::cell` in voxels, the edge spawn's search widened, headless runs in Phase 6 (logs/0122.md) | 895b7b22 |
| 6: readings for the window | dev | done, partly: far memory, census, pan and RADV not taken (logs/0122.md); two tests soak-marked | 7f6319be |
| 7: the owner's window | human | done 2026-12-02: the kinds not distinct; notes verbatim in logs/0122.md | |
| 8a: regions that read as different places | dev | stopped: the cover and height bars miss at every density, `the_kinds_read_apart` landed as a reading (logs/0122.md) | f4f8fd94 |
| 8b: the owner's re-look at the kinds | human | done 2026-12-02: distinct (d73b7cbe) | |
| 8: the picks as defaults and tests | dev | done in two commits around the merge of main (7a19ed3c); deviations: `biomes_vector` in `apps/flythrough/tests/determinism.rs`, `--woods first` stays the default, the golden blessed after the merge and soak-marked (logs/0122.md) | de859df8, 68f04e13 |
| close review fix pass: the start's cost resolved upstream (Plan 0121, --vines off) | dev | done: the merge of main at v0.90.0, the planted halo on the shaped box; the switch reads 5 (vines on 125) (logs/0122.md) | 5c321b89 |

### Notes

- `biomes_vector` lives in `apps/flythrough/tests/determinism.rs` beside `forest_vector`, not in
  `crates/svet-world/tests/plant_vectors.rs`: the kinds' rows are in `apps/`, which `svet-world`
  cannot reach (de859df8).
- `--woods biomes` is not the default: neither window picked it, so `first` stays the default and
  `the_outdoor_path_flies_in_air` needed no clearance lever (de859df8).
- `the_kinds_read_apart`'s 1.3x stand-over-mixed height bar is replaced by the 0.75x guard, per
  8b's answer; the test runs in the gate at 6.47 s quiet (de859df8).
- `planted_biomes.png` reads 14.4 s on lavapipe, so it is born `#[ignore = "soak"]` (68f04e13); it
  was blessed after the merge of main, so bloom (on by default since Plan 0119) is in it.
- The scatter's `sample` and `mix` still look the region up per column; only the top row reads it
  per block (de859df8).
- Not taken, as Phase 6 left them: the far-field memory and the near census under `biomes`
  (`world_budget` has no `--woods` arm), the slow pan's hit pass, the RADV iGPU, the far switches
  with giants (Plan 0033's render half). The grown items' build under `sizes` and `biomes` (3.4 to
  4.6 s on 4 threads) misses §7's 3 s line on its own, loaded.
- `gpu_loading::a_source_switch_shows_the_loading_frames_before_the_new_world` fails at the tip
  near its 1 000-frame backstop (963 to 1 072 alone, loaded), as at Phase 6's tip; not re-read
  against main.
- The timing readings of Phase 8 are loaded: the quiet gate timed out at 900 s with other lanes
  building.

### Close triggers

- Tip: 68f04e13 (Phase 8 at de859df8, the merge of main 3e81fe47 at 7a19ed3c, the lock at
  cb37841a, the golden at 68f04e13). Machine: Ryzen 9 5900HS with the RTX 3080 Laptop; GPU tests
  on lavapipe.
- `cargo nextest run --workspace --profile quick`: exit 0, 1420 run, 1420 passed, 51 skipped
  (merged tree, loaded).
- `node scripts/test-changed.mjs --profile gpu --since main` (exclusive perf lock): exit 100,
  364 run, 363 passed, 1 failed (`gpu_loading::a_source_switch_shows_the_loading_frames_before_the_new_world`,
  1 024 frames over 1 000), 243 skipped, 1 206.7 s, loaded. `--profile gate --sole --since main`:
  exit 0, 2 run, 2 passed.
- `cargo clippy --workspace --all-targets -- -D warnings` 0; `cargo fmt --all --check` 0;
  `cargo deny check` 0; `check-doc-links`, `check-comment-hygiene`, `check-index-rows`,
  `check-test-tiers`, `check-file-size`, `check-test-clocks`, `check-determinism` (0 floats),
  `check-plan-size` 0.
- `biomes_vector` pinned before the per-block lookup and unchanged after it; `regions_vector`,
  `scatter_vector`, `the_first_woods_are_plan_0116s` pass.
- Near chunk generation, biomes over bare (one thread, exclusive perf lock, loaded 11.8):
  grove 1.44x, conifer stand 1.18x, glade 1.13x, edge 1.83x (per column before: 1.81x, 1.51x,
  1.68x, 1.89x); the amendment's target under 2x.
- `the_kinds_read_apart`: 6.47 s (8 threads, exclusive perf lock, load 1.66, CPU 46 C);
  its figures equal 8a's.
- `planted_biomes.png`: 14.4 s on lavapipe (load 4.9), SSIM 1.0000 at the bless; soak.
- Stored grown tables: 3 110 444 B (`first`), 53 890 872 B (`sizes`, `biomes`) against the
  192 MB cap (Phase 4, 73677f10, loaded).

## Followups

## Owner questions (2026-12-02, drafted without the interview)

**Answered 2026-12-02 (owner): every recommendation.**
1. Giants are 35 to 55 m (conifers up to 60 m), in groves only.
2. The region map has distinct regions with a dithered border (ADR-0101).
3. The ground changes per region in this plan.
4. Under `biomes` trees grow over the whole hills, and each plant gets its own colour swap.

The guesses in the Status block that these settle are no longer guesses.

1. **How big, and how rare, are the giants?** (a) 35 to 55 m broadleaf and up to 60 m conifer,
   only in giant groves, about one per 45 m inside a grove; (b) 25 to 35 m, a few in every
   wood; (c) up to 80 m, landmark trees seen from a kilometre. **Recommended: (a).** It is the
   owner's "really huge", it costs memory only where groves are, and (c) doubles the box's
   height (the arithmetic scales by the cube of the height).
2. **What shape is the region map?** (a) distinct regions around seeded sites with a dithered
   border (ADR-0101); (b) smooth climate gradients from two noise fields and a table.
   **Recommended: (a).** Places with an identity read as biomes, and a consumer can still bias
   a site's kind by its own climate noise read at the site's centre.
3. **Does a region change its ground in this plan?** (a) yes, the hills' top row per kind:
   needle litter under conifers, grass in glades, moss in giant groves; (b) trees only, ground
   later. **Recommended: (a).** It is one row swap in `apps/`, and a biome reads from its ground
   as much as from its trees.
4. **Where do the woods grow under `biomes`?** (a) over the whole hills, with glades as the
   gaps (about +0.08 GB of far mirror, arithmetic); (b) inside Plan 0116's 307 m tree box only.
   **Recommended: (a).** Regions of about 200 m cannot show inside a 307 m box. Phase 6 reads
   the far and coarse cost before the window.
5. **Colour variety: per variant only, or per plant too?** (a) per plant: a row remap chosen by
   the plant's hash, so two plants of one variant can wear different palettes; (b) per
   variant only. **Recommended: (a).** It multiplies the look's variety at no memory cost, and
   it gives Archreon's "three shades per crown" a second axis.

### Amended 2026-12-02 (owner: "check what Minecraft uses and let's do the same"): regions at Minecraft's size

Minecraft publishes no exact biome size. Since 1.18, Mojang says it "doubled the size of most
biomes on average" (snapshot 21w40a). Players put a default biome at about 16 to 24 chunks
across, which is 256 to 384 blocks; a block is 1 m, so that is 256 to 384 m. Sizes are uneven by
kind. That is a community estimate, not a figure from Mojang. This plan takes the middle of that
range, in metres, since the eye judges a region by how far it walks.

- **The lattice is 3072 voxels (307.2 m)**, up from 2048 (204.8 m). The warp is 384 voxels
  (38.4 m), up from 256, and the dithered border is 288 voxels (28.8 m), up from 192. All three
  scale together by 1.5.
- **Every done-when that names 2048, 256 or 192** reads 3072, 384 or 288. Phase 5's dev
  recomputes the derived figures with the same arithmetic: the nearest-site bound, the
  core-versus-band shares and the region count over the hills. The readings log shows the
  figures.
- **The extent:** at 307 m a region is as wide as Plan 0116's whole forest box. Phase 5's
  `--woods biomes` must therefore cover a stretch of the hills that holds at least 3 x 3
  regions, about 0.9 km square, and the PNG of the region map covers that stretch. If the
  outdoor source's streamed extent or the generation time can't afford that, the lane stops
  with the reading and options. It does not shrink the regions back.
- **Unevenly sized regions** (Minecraft's snow biomes run larger than its deserts) are not in
  this plan. A size weight per region kind goes to the backlog's "Biomes beyond the planting".

### Amended 2026-12-02 (owner's standing rule: the recommended option): the region looked up per block

The Phase 6 readings found the per-column region lookup for every column's top voxel the main
generation cost under `--woods biomes` (1.1 to 1.5 ms a chunk; it about doubles every coarse
level; most of the glade's excess). Phase 8 takes the cut: the region is looked up once per
8 x 8 column block when the block lies wholly inside one region by a margin of the warp's and
band's reach, and per column only in blocks near a border. Done when: `regions_vector` and the
decorated hashes are unchanged (the cut is exact), and the grove's and glade's near ratios read
again against bare (target under 2x, the plan's guess; a miss is disclosed, not a stop).

### Phase 7 answered 2026-12-02 (owner)

The owner flew the seven arms of the readings log's Phase 7 table on Linux, 18:29 to 18:45
(`live/session2.sh`, his typed notes in `live/session2.log` as `== owner note` lines). His
notes, verbatim, and what each settles:

| run | the question | the owner's note | the pick |
|---|---|---|---|
| 1, `first` at `forest` | anything to compare against later? | "nope" | none: the reference only |
| 2, `sizes` at `forest` | tall ones tall enough? giants rare enough or too rare? species to drop? | "yep" | **the defaults kept**: the size classes as built, every species kept, the giants' rarity (groves only) as built. "Yep" to a three-part question is read as yes to keeping all three. In chat after the window: "when it loads, it's stunning" |
| 3, the giant from 50 m | height, crown, roots, bark, one piece? | "good, one piece" | the giant rows kept as built |
| 4, `biomes` at `grove` | giants' density, ground colour, too dark under the crowns? | "good" | the grove's giant density, its moss ground and its shade kept |
| 5, `biomes` at `edge` | border width right? kinds distinct? | "not distinct, difficult to say where is one biome where is another" | **the kinds are not distinct enough**. The width drew no complaint |
| 6, `biomes` from high | region size? kinds distinct? palettes? | "size is fine, distinctiveness is not enough imho" | **the region size kept**: cell 3072, warp 384, band 288. The kinds are not distinct enough |
| 7, the grove's spot without regions | does run 4 look better? | "no big difference" | the regions add no identity yet |

After the window the owner added: "I really like the distinction between forest region and
just plain hills. it was a nice scene". That is the contrast he saw at the forest spawn under
`first` and `sizes`: Plan 0116's 307 m wood standing on open, bare, grassy hills. **That
contrast is the model for "distinct"** in the amendment below.

The PICKS line was left empty. The picks are therefore the rows above: the size classes, the
species and the giants' rarity as built; the region lattice, warp and band as built; and the
kinds' densities, mixes, ground rows and palettes **not** picked, because they do not read as
different places. The amendment below makes them distinct, and the owner looks again before
Phase 8 pins anything. Black trunks while the light bakes and the slow, coarse load seen
mid-window go to a separate architect reading, not to this plan.

### Amended 2026-12-02 (owner): regions that read as different places

**Why the kinds look alike today** (read from `apps/flythrough/src/trees/biomes.rs`,
`grown.rs`, `outdoor.rs` and `assets/materials.txt` at 895b7b22):
- **The ground barely changes.** Mixed wood and glade both take `GRASS` (albedo 0.18, 0.32,
  0.10). The grove's `MOSS` (0.12, 0.27, 0.08) is within 0.06 of grass on every channel and
  nearly equal to `LEAF` (0.12, 0.26, 0.08). Only `NEEDLES` (0.27, 0.18, 0.10) and `DRY_GRASS`
  (0.36, 0.34, 0.16) differ. The edge spawn's pair, grove and glade, is moss against grass.
- **The leaves are one dark green.** All 18 leaf rows lie in r 0.05 to 0.24, g 0.14 to 0.34.
  `remap_small` gives every small leaved tree three remaps to the three tall palettes, so
  three in four small trees (`(pick >> 40) % 4` non-zero) wear a palette chosen
  regardless of the kind or the tree's family. A small conifer in a conifer stand may wear the
  columnar tree's yellow-green.
- **The understory is the same everywhere.** Plan 0116's small trees grow in every wooded
  kind (densities 24 000 to 65 535), and shrubs in every kind (12 000 to 65 535). The glade
  keeps 20 000 of shrub density, 61 % of the mixed wood's 32 768. At eye height its 1 to 2 m
  shrubs read as a wood.
- **The species mix is shared.** The conifer stand still plants columnar tall trees (weight
  1 of 5) and bare small trees (1 of 4). The grove plants tall broadleaves and conifers at
  16 000 and small trees at 24 000 under its giants, so it reads as `sizes` everywhere (run 7).
- The densities alone are not the gap. The glade's tall trees are already 1 500 / 20 000 =
  7.5 % of the mixed wood's, and its small trees 3 000 / 65 535 = 4.6 %.

**The model is forest against plain hills** (the owner's note after the window). The scene he
liked is a wood standing on open, bare, grassy hills with a hard edge. So one kind, the glade,
becomes **open ground that reads as the plain hills**: grass, a scattered tree or two, and
nothing at eye height. It is common enough that forest regions stand against open ground on an
ordinary walk. The forest kinds are then told apart by dominant species, density and ground.

**The levers, biggest visual contrast first:**
1. **Open ground, common.** The glade's ground is the plain hills' `GRASS`, and its trees are
   few enough to count. Its site weight rises so that about a third of regions are open (the
   arithmetic is below).
2. **A dominant species per forest kind, exclusive where the kind's name says so.** The
   conifer stand plants only conifers. The grove plants giants over a sparse understory. The
   scrub plants shrubs and bare trees. The mixed wood keeps today's mix as the reference.
3. **The grove's understory opens,** so its giants' trunks show and it no longer reads as
   `sizes` everywhere (run 7).
4. **Ground rows per kind, picked per column.** `KindRow::ground` becomes a short list of
   `(row, weight of 64)`, picked by a hash of the column under its own salt (not the
   blend's). Two new rows are appended at 33 and 34: `FLOWER_YELLOW` (albedo 0.80, 0.72,
   0.30) and `FLOWER_VIOLET` (0.70, 0.62, 0.78), one column in 64 each in the glade. The scrub
   takes `SOIL` patches. The conifer stand keeps `NEEDLES`, and the grove keeps `MOSS`, which
   the owner called good.
5. **Palettes by family.** `remap_small`'s remaps follow the tree's family: a small broadleaf
   may wear the tall broadleaf's or the columnar tree's palette, and a small conifer the tall
   conifer's or the giant conifer's. That holds under `sizes` and `biomes` alike. `first`
   carries no remaps and is unchanged. No giant or tall palette changes (runs 2 to 4 were
   "good").
6. **The band stays 288**, and the lattice 3072 and the warp 384 (run 6). If 8b finds the
   edge still blurred by the dither, the band is a lever the owner may name there.

**The kinds after the amendment** (site weight of 16; densities of 65 535 per layer: giants,
tall, small, shrubs, logs; the species weights in the rows' order; `*` marks a value changed
from 895b7b22):

| kind | site weight | densities | giants (broad, conifer) | tall (broad, conifer, columnar) | small (broad, conifer, bare) | ground rows (of 64) |
|---|---|---|---|---|---|---|
| mixed wood | `*`4 | 0, 20 000, 65 535, 32 768, 8 192 | 0, 0 | 3, 1, 1 | 3, 2, 1 | `GRASS` 64 |
| conifer stand | `*`3 | 0, 65 535, `*`40 000, `*`4 096, 8 192 | 0, 0 | `*`0, 1, 0 | `*`0, 1, 0 | `NEEDLES` 64 |
| giant grove | 2 | 65 535, `*`4 000, `*`8 000, `*`12 000, 16 384 | 1, 1 | 2, 1, 0 | `*`3, 1, 0 | `MOSS` 64 |
| glade (open) | `*`5 | 0, `*`0, `*`300, `*`1 000, `*`256 | 0, 0 | (none planted) | 2, 0, 1 | `GRASS` `*`62, `FLOWER_YELLOW` 1, `FLOWER_VIOLET` 1 |
| scrub | 2 | 0, 0, `*`4 000, 65 535, 2 048 | 0, 0 | 1, 0, 0 | `*`0, 0, 1 | `DRY_GRASS` `*`48, `SOIL` 16 |

- **How often open ground is met.** The site shares are mixed wood 4/16 = 25 %, conifer stand
  18.75 %, grove 12.5 % (unchanged, so the giants stay as rare as the owner picked), **glade
  5/16 = 31.25 %** (from 3/16 = 18.75 %) and scrub 12.5 %. The forest kinds together are 9/16
  = 56.25 %. The regions are close to a Voronoi tessellation of cell `a` = 307.2 m. A straight
  walk crosses about `(4 / π) L / a` borders: the Poisson-Voronoi figure, `2 sqrt(λ)` of edge
  per unit area times `2 / π` for a random line. That is 1.27 borders per 307 m and 4.14 per
  km. Two neighbouring sites draw their kinds independently, so a border separates forest
  from open with probability `2 × 0.3125 × 0.5625` = 0.352 (today `2 × 0.1875 × 0.6875` =
  0.258). That gives:
  - **per 307 m walk:** 1.27 × 0.352 = 0.45 forest-to-open borders; the chance of at least one
    is `1 - e^-0.45` = 36 % (today 0.33 and 28 %);
  - **per km:** 4.14 × 0.352 = 1.46 borders; at least one 77 % of the time (today 1.07 and
    66 %).

  Two glades side by side merge into wider open ground, as the plain hills are.
- **A scattered tree or two,** worked as a guess: a layer has one candidate per cell, kept
  with probability `density / 65 535`, and the spacing barely bites at these densities.
  - **Small trees:** one candidate per 3.2 m × 3.2 m cell at 300 / 65 535 = 0.46 %, so one tree
    per about 2 240 m², about one every 47 m. A 307 m region holds about 42 of them, and the
    51.2 m core square below about 1.2.
  - **Shrubs:** one candidate per 1.6 m cell at 1 000 / 65 535 = 1.5 %, so one per about
    168 m².
  - **Glade against the mixed wood:** small 300 / 65 535 = 0.46 %; shrubs 1 000 / 32 768 =
    3.1 %; logs 256 / 8 192 = 3.1 %; tall none. At 5 to 10 % of the forest's densities the
    glade would still read as a thin wood. The owner's plain-hills note asks for open ground.
- **The grove's understory:** tall 4 000 / 16 000 = a quarter of today's, small 8 000 /
  24 000 = a third, shrubs 12 000 / 32 768 = 37 %.
- **The ground means** (linear albedo, weighted by the 64ths):
  - **glade:** 62/64 × (0.18, 0.32, 0.10) + 1/64 × (0.80, 0.72, 0.30) + 1/64 × (0.70, 0.62,
    0.78) = **(0.198, 0.331, 0.114)**, 0.025 from the plain hills' grass;
  - **scrub:** 48/64 × (0.36, 0.34, 0.16) + 16/64 × (0.30, 0.22, 0.15) =
    **(0.345, 0.310, 0.158)**.

  A flower is one voxel. From 60 m on a 960-pixel frame with a 60-degree field of view, a
  pixel spans about 60 × 2 tan 30° / 960 = 7 cm, so a 10 cm flower is a pixel's speckle.

**What a kind should look like from above.** This is a guess, worked as the mean of the top
voxel's albedo over a kind's core: canopy share × leaf mean + the rest × ground mean. The leaf
means come from the rows: small (0.127, 0.260, 0.087), tall conifer (0.060, 0.163, 0.093),
giants (0.103, 0.210, 0.082). The scrub's shrubs are on the small rows, and its bare trees on
bark (0.25, 0.17, 0.11).

| kind | canopy share guessed | top mean (r, g, b) |
|---|---|---|
| mixed wood | 70 % small-row leaves, 30 % grass | (0.138, 0.264, 0.090) |
| conifer stand | 80 % conifer leaves, 20 % needles | (0.102, 0.166, 0.094) |
| giant grove | 85 % giant leaves, 15 % moss | (0.106, 0.219, 0.082) |
| glade (open) | 1 % leaves, 1 % shrubs, 98 % grass and flowers | (0.197, 0.330, 0.113) |
| scrub | 45 % shrubs, 5 % bare, 50 % dry ground | (0.242, 0.281, 0.123) |

- **Forest against open,** by Euclidean distance on the three channels: mixed wood to glade
  0.091, grove to glade 0.147, conifer stand to glade 0.190. The open ground is the plain
  hills' colour, and the forest kinds stand against it by canopy as much as by colour.
- **The nearest pairs** are conifer stand to grove, 0.055 (0.004, 0.053, 0.012), mixed wood
  to grove, 0.056 (0.032, 0.045, 0.008), and glade to scrub, 0.067. Every other pair is over
  0.09. The grove is close to the other woods in colour because its leaves are greens of the
  same value. Its identity from above is height, which the height bar reads.

#### Phase 8a: Regions that read as different places (exploration)
- **Owner skill:** dev
- **What:**
  - **First,** the owner's Phase 7 notes go into the readings log verbatim (Phase 7's
    done-when), with this amendment named as the routing.
  - **Then a "before" reading** at 895b7b22's rows: the done-when's three measures over each
    kind's core, so the log shows today's gap.
  - **Then the levers above,** in `apps/` only. Nothing under `crates/` names a kind or a row.
    The table of kinds is applied. `KindRow::ground` becomes the weighted list picked by a
    column hash under its own salt. `OutdoorSource::top` and the coarse top cell read the list
    at the column they already read. `FLOWER_YELLOW` and `FLOWER_VIOLET` are added to the
    material file, `OUTDOOR_ROWS`, the outdoor colour preset (fine) and `svet-assets`' file
    test, as Phase 5 did. `remap_small` remaps by family.
  - **The new site weights redraw every site's kind,** so the grove and edge spawns move. Both
    are found again by their searches, and the log names their new columns and distances from
    the forest spawn. `--spawn edge` keeps its pair, grove and glade, which is now forest
    against open ground.
  - **`biomes::core_column(map, kind, from)`,** generalised from `grove_column`: the core of
    the nearest site of `kind`. The stills use it.
  - **Tuning** stays inside these levers: densities, species weights, ground weights and the
    two flower rows' albedo, and the site weights within the open share's bar. A bar that
    still misses after them is a stop with the readings.
    The bars are not edited.
- **Files touched:** `apps/flythrough/src/trees/biomes.rs`, `trees/grown.rs` (the family
  remaps), `apps/flythrough/src/outdoor.rs`, `apps/flythrough/assets/materials.txt`,
  `apps/flythrough/src/materials.rs`, `apps/flythrough/src/scene.rs`, the reading tests that
  name the outdoor rows (`cli/tests.rs`, `tests/toggles.rs`, `svet-assets`' file test),
  `apps/flythrough/tests/planted.rs`, `docs/plans/logs/0122.md`.
- **Done when:**
  1. **`the_kinds_read_apart`** (CPU; under 10 s, or born `#[ignore = "soak"]` with the time
     in the log). For each kind, the core square of 512 × 512 columns centred on
     `core_column(kind, forest spawn)` is read from above. Each column's top solid voxel is
     taken from the near chunks or from the level-1 clip chunks; the dev picks one and names
     it in the log. Each column is then counted:
     - **canopy:** the top voxel is a plant voxel 30 or more voxels (3 m) above the ground;
     - **low:** a plant voxel under 30 voxels above the ground;
     - **ground:** neither.
     The column also yields its top row's albedo from the material table, and the canopy's
     height above the ground.
     - **Cover** (shares of the square's columns; a guess, read):

       | kind | canopy | low |
       |---|---|---|
       | mixed wood | 55 to 90 % | any |
       | conifer stand | 60 to 95 % | any |
       | giant grove | 70 to 98 % | any |
       | glade (open) | at most 3 % | at most 5 % |
       | scrub | at most 10 % | 30 to 70 % |

     - **Open reads as the plain hills:** the glade's mean top albedo lies within **0.04** of
       `GRASS` (0.18, 0.32, 0.10) (worked guess 0.025). Each forest kind's (mixed wood,
       conifer stand, grove) lies at least **0.07** from the glade's (worked 0.091, 0.190,
       0.147).
     - **Colour:** for every pair of kinds, the mean top albedo (r, g, b) differs by at least
       **0.04** in Euclidean distance. The worked guess's nearest pair is 0.055.
     - **Open is common:** over `regions_map`'s 4 km square at seed 1, the glade's share of the
       columns lies in **25 to 35 %**. Its site share is 31.25 %. Over about 170 sites one
       standard deviation is `sqrt(0.3125 × 0.6875 / 170)` = 3.6 points; Phase 5's map read the
       glade 5.6 points under its 18.75 % weight. The lever is the site weight.
     - **Height:** the giant grove's mean canopy height is at least **2x** the conifer
       stand's. Giants of 35 to 55 m against tall trees of 12 to 25 m give a midpoint ratio of
       45 / 18.5 = 2.4. The conifer stand's mean is at least **1.3x** the mixed wood's.
  2. **A still per kind from 60 m up** (headless, release, `--source outdoor --trees forest
     --tree-form grown --woods biomes --lamp off --render 960x540 --frames 300 --still-at
     299`). The eye is 600 voxels above the ground at each kind's `core_column`, pitched 45
     degrees down, so no sky is in the frame. Five stills go to `live/p8a/<kind>.png`, and a
     sheet of the five goes to the log. **The mean sRGB of each still differs from every
     other's by at least 8 levels** (Euclidean over the three 8-bit channels; a guess).
     Each pair's figure is in the log beside its CPU distance.
  3. The order test holds under `--woods biomes` across a border with the new ground lists.
     `the_first_woods_are_plan_0116s`, `regions_vector` and `scatter_vector` are unchanged.
     The quick tier of the changed crates, clippy, fmt and the doc gates pass.
  4. **The per-block lookup stays exact.** The ground pick is a function of the column's kind
     and the column's own hash, so Phase 8's region lookup per 8 x 8 block (the amendment
     above) changes no voxel. The ground pick takes no other input that would break that.
  5. The window's material for 8b: the edge spawn and a high pose. The high pose is 60 m up,
     over a point within 300 m of at least three kinds' cores, read from `regions_map` at the
     seed. The log names it as an `--eye`.

#### Phase 8b: The owner's re-look at the kinds
- **Owner skill:** human
- **What:** three short windowed runs on Linux, `--woods biomes --lamp off`, from 8a's binary.
  1. `--spawn edge`: does the grove stand against open ground the way Plan 0116's wood stood
     on the plain hills? Can the owner tell where one ends and the other begins?
  2. 8a's high pose: are forest and open ground told apart at a glance from 60 m up, and the
     forest kinds from each other? Are the glade's flowers, the scrub's soil patches and the
     needle ground right?
  3. `--spawn grove`: is the open understory still the grove he called good in run 4?
- **Done when:** the owner's notes are in the readings log, with one of three outcomes:
  - **distinct:** Phase 8 pins 8a's rows;
  - **closer:** a named lever and its value (a density, a weight or a row's albedo), applied
    by `dev` as an 8a fix pass and looked at once more;
  - **not distinct:** routed back to the architect.

**Phase 8 now starts after 8b** and pins 8a's rows as the kinds' defaults with the region
lattice of 3072, 384 and 288. Its region lookup per 8 x 8 block (the amendment above) stands
unchanged. `biomes_vector` reads the ground lists and the family remaps.

### Phase 8b answered 2026-12-02 (owner): distinct

`live/session3.sh` at f4f8fd94, lamp off. The owner's notes: the edge "good", the high view
"yes" (the kinds read as different patches), the grove "yes better"; in chat: "distinct enough
... other than that all good". The verdict is **distinct**, so Phase 8a's table stands as built.

- **The canopy bars of `the_kinds_read_apart` become readings** (the architect's option (c) of
  the 8a stop): Phase 8 rewrites the three canopy floors, the mixed-against-glade and
  mixed-against-grove colour margins and the conifer height ratio to the measured values of
  f4f8fd94 less a margin of 20 % of each, as guards against a regression, not as targets; the
  passing bars stay as written. The reading moves from `reading` into the gate once it reads
  under 10 s quiet, else it is soak-marked.
- **Phase 8 also owes:** the per-block region lookup (d88ba4e7), the three floats
  `check-determinism` names in `crates/svet-world/src/regions/tests.rs` (lines 101 and 105),
  the defaults and vectors, and the tip check.
- **The owner's other finding** (run 2, the high pose): "it is so painfully long to wait for
  land to arrive"; still in `live/session3-findings/5.png` (HUD: 17077 full + 7260 lod chunks,
  the far distance empty). Not this plan's: the streamer's pace goes to Plan 0124 (its near
  wait and footprint), the far distance to Plan 0033's render half.
