# 0116: Planted content: a spaced scatter of any prefab, grown trees with roots and fallen logs, and their far copies

> **Status:** done (2026-12-17)
> **Drafting:** on Opus 2026-11-28; the Fable second pass of 2026-12-01 rewrote it in place (the
> owner's roots, review notes and impostor question honoured; the ground read, the far rule
> for the classic trees and the dependencies changed; the arithmetic redone).
> **Created:** 2026-11-28
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), the target look
> **Related ADRs:** [ADR-0091](../../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)
> (accepted with this plan),
> [ADR-0028](../../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)
> (the source's coarse path the far copies answer),
> [ADR-0066](../../adrs/0066-a-large-prefab-is-stored-as-bricks-and-its-stamp-is-a-placement-the-world-finishes-as-chunks-arrive.md)
> (prefabs as bricks; the stamp's write path),
> [ADR-0090](../../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (rule 1: a generation pass has no profile)
> **Source:** the owner, 2026-11-28, answering
> [the terrain and vegetation reading](../../references/procedural-terrain-and-vegetation.md)
> (gaps 1, 4 and 5): trees by space colonisation as their own plan after Plan 0115; the far
> field shows vegetation; the grower generic in the engine; forms broadleaf, conifer, shrub and
> bare **plus roots and fallen logs**; far trees as shrunk copies; "consumers should be able to
> provide trees themselves"; **roots follow the ground 100 %** (08c5608e). The backlog's "Trees
> by space colonisation" and "Sunlit tree crowns sparkle in motion".
> **Starts after:** Plan 0115's Phase 1 (its blob builder, which Phase 2's tips call) and Plan
> 0033's world half (`ClipCoord`, `MipRule`, `WorldSource::coarse_chunk`, and `trees.rs`).
> Phase 3b reuses Plan 0124 Phase 1's `parts::reading::giant_parts`.
> **Exploration (lane rules 2b):** Phases 4 and 6 are exploration, judged at Phase 7 (the near
> window of 2026-12-02 and window 0142b of 2026-12-14). Every phase lands its CPU tests of
> data, determinism and API.

## TL;DR

`svet-world` gains a **scatter** (candidates on a lattice, a hashed priority, a radius per
layer and a cross radius between layers, a density the consumer supplies; pull-safe and
integer), **`PlantedSource`**, a source wrapper that stamps any prefab the scatter (or the
consumer's own `Planting`) puts down across chunk edges in any order, lays each item's
**drape** (a skeleton laid on the ground read from the inner source's voxels: roots, in the
fly-through) and answers the far field with each item's far prefabs (its own mips, or
supplied), and a **grower**: space colonisation in fixed point inside an envelope, the pipe
model's radii, Plan 0115's blobs at the tips, rasterised to a prefab. The grower is one
supplier: a `.vox` tree gets the same spacing, drape and far copies. The hills grow broadleaf,
conifer, shrub and bare trees with surface roots and fallen logs under `--tree-form
classic|grown`. **No root floats: a test counts the exceptions and asserts 0.** The first thing
seen is a CPU test: the same survivors in any chunk order, none closer than the radius.

## Context & problem

- **Where:** `apps/flythrough/src/trees.rs` keeps a tree per `TREE_CELL` (48 voxels) by a
  hash. Trees clump and gap at random, nothing keeps shrubs off trunks or logs out of crowns,
  and the placement is written inside the outdoor source, so every consumer rewrites it.
- **What:** the classic crown is a sphere whose voxels are kept by a hash (`LEAF_FILL` 64, a
  quarter), a sparse volume that sparkles under jitter and FSR 2 (the backlog). The target
  look's crowns are layered masses with gaps between them.
- **How far:** Plan 0033's briefs 2a and 2c answer the classic trees with the canopy envelope
  as solid leaf (owner, 2026-11-17) and a sampled arm, inside the outdoor source; its "What
  this plan does NOT do" leaves stamped prefabs absent from the clip levels. Nothing answers a
  consumer's own trees, which the owner wants consumers to provide.
- Touches `docs/nfr.md` section 5 (a chunk's generation, near and coarse), section 3 (denser
  crowns: mixed bricks in RAM and in the mirror, near and far) and section 7 (the grower at
  load).

## Decision

ADR-0091. In brief:

- **Scatter.** One candidate per lattice cell per layer, jittered by `hash3(seed ^ layer salt,
  [cx, cy, 0])`. The consumer's `PlantSurface::sample(layer, xy) -> Option<(z, density u16)>`
  gives each candidate its ground z and its density (slope, sky, moisture, a painted mask: the
  consumer's call; it must be a pure function of `xy`), and the candidate passes when a second
  hash is under the density. A passing candidate survives when no passing candidate of its
  layer within `radius` has a higher priority (ties to the lower `(cy, cx)`), and no survivor
  of an earlier layer lies within the cross radius. The rule is not recursive, so the bound is
  fixed: the cells within `radius`, and for the cross rule the earlier layers' cells within
  the cross radius, each with its own radius. A chunk evaluates each candidate cell once
  (memoised for the call) and compares priorities in integers.
- **`Planting` and `PlantedSource<S, P: Planting>`.** `Planting::plants_near(xy_min, xy_max,
  out)` lists the plants (item, position, one of the four z turns of `Rot`; `Rot` is a proper
  rotation, so a mirrored variant is another item) whose footprint meets a column box. The
  scatter implements it with per-layer item tables (`Arc<Prefab>`, anchor, weight, picked by
  hash), and a consumer may implement it directly. `PlantedSource::chunk` writes the plants'
  voxels into each chunk over the inner source through the stamp's masked write.
- **The drape follows the ground exactly** (owner: "100 %"). An item may carry a drape: a
  flat skeleton (nodes with a parent and a thickness) that `PlantedSource` lays per plant on
  the ground at generation time, from the inner source's **voxels**, never from the consumer's
  `sample` z. The ground of a column is its top voxel that `PlantSurface::is_ground` accepts
  (default: not air, so water is refused), searched within `DRAPE_WINDOW` (32) voxels above
  and below the plant's base. The read is `WorldSource::column(xy, z_lo, z_hi, out)`, a new
  optional method: a per-voxel source answers it directly (64 evaluations), and the default
  generates the chunks the column crosses, memoised within one `chunk` call (correct, slow;
  the doc says so). A drape node of thickness `t` at column `c` fills from `g(c) - sink` up
  to `g(c) + t`; where the next column along its path has lower ground (a step, a cliff) it
  also fills down to that ground, so it hugs the face. A node whose ground leaves the window,
  or whose ancestor's did, is not written: a drape ends where the ground leaves the window.
  The columns read are the skeleton's own (a few hundred), not the footprint's box, and a
  drape is a function of the seed and the inner source only, so it stays pull-safe. Logs rest
  on the same read: the column under a log is filled to the ground.
- **Far copies.** Each item has far prefabs at levels 1 to 3: **built** at registration from
  the prefab under the residency's `MipRule`, or **supplied** by the consumer (the classic
  tree's canopy envelope as solid leaf is a supplied far prefab, built in `trees.rs` from its
  `in_canopy`; so Plan 0033's two far-tree arms become supplied against built, and the
  engine has one far path). `PlantedSource::coarse_chunk` writes each plant's far prefab at
  its position snapped to the level's cell, over the inner coarse answer. The drape is laid
  at level 1 only, on the inner source's coarse column: at levels 2 and 3 a drape is thinner
  than a cell and the mip rule drops it, as it drops any sub-cell feature.
- **Grower.** `grow::colonize(seed, &dyn Envelope, GrowSettings) -> Skeleton`, in 1/256-voxel fixed
  point (`fixed.rs`'s unit). Attraction points are hashed inside the envelope. Each round,
  every point pulls its nearest node within the influence radius, found through a uniform
  grid with ties to the lower node index; a node grows one step along the normalised sum of
  its pulls, using an integer root (`svet-sim`'s `isqrt` is the model; `svet-world` gets its
  own). Points within the kill radius go. Then `Skeleton::radii(pipe)` (a parent's area is
  the sum of its children's) and `rasterize(&Skeleton, wood, Option<TipBlobs>) -> Prefab`,
  with tips from Plan 0115's `prefab::blob`. The envelopes are `Ellipsoid`, `Cone`, `Disc`
  (flat, for a drape grown from the base node, kept as a skeleton) and `Capsule`; `Envelope`
  is a public trait. A log is a skeleton grown in a `Capsule` along x with no tip blobs.
- **In `apps/`.** Broadleaf, conifer, shrub and bare are parameter rows in `trees.rs`;
  broadleaf and bare carry a root drape. Logs are a layer whose density is 0 where no z turn
  has ground along the log's axis varying by at most 2 voxels (`PlantSurface::turn` picks the
  first flat turn). Plan 0115's free-standing clumps and flower patches are items in this
  plan's layers once both land; growth attached to a shape (moss, vines under a lip) stays
  Plan 0113's.

We rejected (ADR-0091, Alternatives A to E): ADR-0066's list, Plan 0113 anchors, a
canopy-density far field, roots inside the prefab or on the consumer's z, and L-systems as the
engine's grower. Impostors for far trees (ADR-0091 Alternative F, Phase 6b) were retired
untried on window 0142b's verdict (owner, 2026-12-15 Q4(a)): porous far copies (`MipRule::Porous`,
Plan 0142) under the far raster (ADR-0095) answered the far crowns.

## Architecture diagram

```mermaid
flowchart LR
    subgraph consumer[the consumer: apps/flythrough, later apps/ruins]
        SP[species rows\nenvelope + params]
        PS[PlantSurface\nground z, density, is_ground]
        OWN[own prefabs\n.vox, own builder, far prefabs]
        T[inner WorldSource\nchunk, column, coarse_chunk]
    end
    subgraph world[svet-world]
        G[grow: colonize,\npipe radii, rasterize] --> TAB[item tables\nprefab, drape, far 1..3]
        SC[Scatter: layers,\nradius, cross radius] --> PL[PlantedSource]
        TAB --> PL
        PL --> C[chunk: inner + plants + drapes]
        PL --> CC[coarse_chunk: inner + far prefabs]
    end
    SP --> G
    OWN --> TAB
    PS --> SC
    T --> PL
```

## Implementation phases

### Phase 1: The scatter and `PlantedSource`, the classic trees spaced (walking skeleton)
- **Owner skill:** dev
- **What:** `scatter.rs` (layers, radius, cross radius, `PlantSurface`, survival rule),
  `Planting`, and `PlantedSource::chunk` over item tables. The outdoor source moves its classic
  trees onto one scatter layer (16 variants, four z turns), keeping `--trees none|sparse|forest`
  with `forest` within 20 % of the old `tree_box` count, and re-blesses Plan 0033's
  position-pinned forest tests.
- **Files touched:** new `crates/svet-world/src/scatter.rs`, `crates/svet-world/src/plant.rs`
  (and their `tests.rs`), `crates/svet-world/src/lib.rs`, `apps/flythrough/src/trees.rs`,
  `apps/flythrough/src/outdoor.rs`, the fly-through's source tests.
- **Done when:**
  1. `survivors_are_spaced` (CPU, under 1 s): over a 1024 × 1024-voxel square at full
     density, radius 60 and cell 32, no two survivors of the layer are closer than 60
     voxels, and every passing candidate that did not survive has a passing candidate of
     higher priority within 60 (the rule, checked against a brute-force pass over all
     candidates).
  2. `the_cross_radius_keeps_layers_apart` (CPU, under 1 s): with a tree layer and a shrub
     layer at cross radius 20, no shrub survivor lies within 20 voxels of a tree survivor.
  3. `planting_is_the_same_in_any_chunk_order` (CPU, about 2 s): the hills with classic
     trees at `forest` over 4 × 4 × 2 chunks, built ascending, descending and on 4 threads,
     give equal `voxel_hash` per chunk, and each chunk equals a brute-force stamp of every
     survivor into one array.
  4. `scatter_vector` (CPU, under 1 s): a fixed seed, two layers and a fixed `PlantSurface`
     give a pinned hash of the survivor list over 1024², asserted on both CI arms.
  5. Density 0 everywhere gives the inner source's bytes exactly.
  6. The fly-through opens `--source outdoor --trees forest` with the spaced classic trees;
     under the 9-row banner cap the banner keeps `trees NAME` (`grown NAME` under grown) and
     stdout names `by scatter`.

### Phase 2: The grower
- **Owner skill:** dev
- **What:** `grow.rs`: `Envelope` and its four shapes, `colonize`, `Skeleton::radii`,
  `rasterize` with tip blobs, and the drape skeleton (a `Disc` colonisation from the base
  node, kept as a skeleton; Phase 3 lays it). The integer root in `svet-world`.
- **Files touched:** new `crates/svet-world/src/grow.rs` (and `grow/tests.rs`),
  `crates/svet-world/src/lib.rs`; `prefab.rs` only if `rasterize` needs a builder helper.
- **Done when:**
  1. `a_grown_tree_is_one_piece` (CPU, under 2 s): for 32 seeds of an ellipsoid crown, the
     rasterised prefab (wood and tip blobs) is 6-connected and touches its base voxel.
  2. `every_tip_carries_a_mass` (CPU, under 1 s): every skeleton leaf node lies inside a tip
     blob, and every blob voxel inside the blob shrunk by 2 voxels is solid (Plan 0115's
     density by construction).
  3. `pipe_radii_hold` (CPU, under 1 s): at every branching node, the squared radius in
     fixed point is within one unit of the sum of its children's squared radii, before the
     floor of one voxel.
  4. `growth_is_pure` (CPU, under 1 s): equal seeds and params give equal prefab ids; a fixed
     vector of ids (one per envelope, plus a drape skeleton's hash) is asserted on both CI
     arms.
  5. `growth_ends` (CPU): `colonize` stops by the round cap or when no point is in reach, and
     a run that hits the cap is reported in the skeleton, not looped.
  6. A reading: build time per variant (median of 16 seeds per envelope, the RTX host, one
     thread) and prefab bytes.

### Phase 3: The drape laid on the ground
- **Owner skill:** dev
- **What:** `WorldSource::column` with its default and `FnSource`'s direct answer; the drape
  in `PlantedSource` (the ground read, `is_ground`, the face fill, the window's end along the
  path) and the fill under logs.
- **Files touched:** `crates/svet-world/src/source.rs`, `crates/svet-world/src/plant.rs` (or
  `plant/drape.rs`), their tests.
- **Done when:**
  1. `drapes_never_float` (CPU, about 3 s): on six test grounds (flat, slopes of 1 in 2 and 2
     in 1, a 10-voxel step, a dome of radius 40, and value-noise hills) under 64 seeds each,
     for every drape voxel at `(x, y, z)`, every voxel of its column from the ground `g(x, y)`
     up to `z` is drape or inner solid, and `z <= g(x, y) + t_max`. **Zero exceptions**: the
     test counts the violations and asserts 0.
  2. `a_drape_hugs_a_cliff` (CPU, under 1 s): a drape crossing the 10-voxel step stays
     6-connected from the upper ground to the lower ground, and every voxel it adds on the
     face has the face (inner solid) as a neighbour.
  3. `a_drape_stops_at_the_window` (CPU, under 1 s): over a pit deeper than `DRAPE_WINDOW`, no
     drape voxel lies over the pit, and no node beyond the pit's edge is written.
  4. `a_drape_refuses_water` (CPU, under 1 s): with `is_ground` refusing a water row, a drape
     reaching a lake ends at the shore and no drape voxel lies on or in the water.
  5. `logs_never_float` (CPU, under 1 s): over the six grounds, every log voxel's column
     holds no air between the log's lowest voxel and the ground.
  6. `planting_is_the_same_in_any_chunk_order` holds with drapes, on a source with a direct
     `column` and on one using the default, to equal hashes.
  7. A reading: chunk generation time with drapes against without, on both `column` paths
     (median of 64 chunks, RTX host).

### Phase 3b: The drape laid only where it can reach the chunk
- **Owner skill:** dev
- **What:** `drape::Cut` (the fill's z band and per-node subtree xy boxes, built at
  `Item::with_drape`) and `drape::lay_in` in `plant_into` and level-1 `plant_far_into`: skip a
  drape outside its z band and prune any subtree whose turned xy box misses the chunk or halo,
  keeping every chunk bit-identical.
- **Files touched:** `crates/svet-world/src/plant.rs`, `crates/svet-world/src/plant/drape.rs`,
  `crates/svet-world/src/plant/drape/tests.rs`, `apps/flythrough/tests/planted/parts.rs`,
  `docs/plans/logs/0116.md`.
- **Done when:**
  1. **Exact, CPU, under 2 s:** `a_pruned_lay_equals_the_whole` runs on Phase 3's six grounds
     under 64 seeds each, with a drape spanning 3 × 3 chunks at all four z turns. For every
     chunk and 8-voxel halo box meeting the plant, `lay_in` equals the reference full `lay`
     clipped to that box, voxel for voxel (0 mismatches).
  2. **Exact, CPU:** `planting_is_the_same_with_drapes`, `drapes_never_float`,
     `far_drapes_never_float` and the order test hold unchanged.
  3. **Noisy, interleaved ratio pair (lane rule 7):** in `parts::reading::roots_lay` at seed 1
     on the dev box under the exclusive perf lock (whole `lay` against culled `lay_in`,
     alternated per pass, median of 3, plant queries timed apart), `whole / culled` is at least
     10x on both the giant broadleaf v0 column (768 chunks; measured 43.0x) and the grove core
     8 × 8 column (768 chunks; measured 29.6x), with 0 chunks differing.
     `parts::reading::giant_parts`, `grove_far_drapes` and `reading::far_cost` are logged as
     readings.

### Phase 4: The forms on the hills, consumer trees beside them (exploration)
- **Owner skill:** dev
- **What:** Species rows (broadleaf, conifer, shrub, bare; root drapes on broadleaf and bare)
  and logs across three hill layers with cross radii, grown at load on the fly-through's
  workers. Adds `--tree-form classic|grown` (`grown NAME` in the banner) and a `.vox` fixture
  tree (`apps/flythrough/assets/plants/fir.vox`) through `svet-assets` into the same table.
- **Logs' ground rule:** logs test flatness along the log's own axis via `PlantSurface::turn`
  (the 32 columns along its turn vary by at most 2 voxels; `logs_never_float` fills across the
  axis), and seed 1's log count over the forest box is logged as a reading. The vines'
  decoration cost reading goes to Plan 0121.
- **Files touched:** `crates/svet-world/src/plant.rs`, `crates/svet-world/src/scatter.rs`,
  `apps/flythrough/src/trees.rs`, `apps/flythrough/src/trees/grown.rs`,
  `apps/flythrough/src/outdoor.rs`, the fly-through's flag table and `docs/flythrough.md`, the
  fixture, its tests, `docs/plans/logs/0116.md`.
- **Done when:**
  1. `a_vox_tree_plants_like_a_grown_one` (CPU, under 2 s): the fixture loads to a prefab,
     joins a layer's table, and `planting_is_the_same_in_any_chunk_order` holds with it.
  2. The order test holds for `grown` with all three layers and asserts every log lies flat
     along its turn; `drapes_never_float` holds on the hills with every root-bearing row.
  3. Readings: load time of all variants on 1 and 4 threads, chunk generation time (median of
     64 chunks) for classic and grown, `Full` bricks, and logs per forest box at seed 1, all on
     the RTX host.

### Phase 5: Far copies
- **Owner skill:** dev
- **What:** Far copies per item at levels 1 to 3 (built under `MipRule` at registration on an
  anchor-centred lattice, or supplied), `PlantedSource::coarse_chunk` and `coarse_halo` over
  the inner coarse answer, and a halved drape at level 1 on the inner level-1 column. Classic
  trees supply their canopy envelope; `ForestSource`'s bespoke coarse path leaves.
- **Note on porous copies:** Plan 0142 later moved every tree's far copy in the fly-through to
  `MipRule::Porous`, removing the classic trees' supplied envelope (`FarCanopy`, `envelope()`)
  and restating `far_copies_match_the_downsample` in the porous copies' own frame.
- **Files touched:** `crates/svet-world/src/plant.rs`, `crates/svet-world/src/plant/far.rs`,
  their tests, `crates/svet-world/src/mips.rs`, `crates/svet-world/src/prefab.rs`,
  `apps/flythrough/src/trees.rs`, `apps/flythrough/src/outdoor.rs`,
  `apps/flythrough/tests/far_field_source.rs`.
- **Done when:**
  1. `far_copies_match_the_downsample` (CPU, about 5 s): for the hills with grown trees over
     2 × 2 level-1 clip chunks and one level-3 clip chunk, every cell of `coarse_chunk`
     outside the plants' boxes widened by one cell equals the `MipRule` downsample of the
     full-detail chunks, and at each level at most 1 % of the downsample's wood or leaf cells
     lack a wood or leaf cell of `coarse_chunk` within one cell, count printed per level
     (classic holds 0 misses in `classic_far_copies_match_the_downsample`).
  2. `a_consumer_prefab_has_far_copies` (CPU, under 1 s): the `.vox` fixture's built far
     prefabs appear in a level-2 clip chunk at the snapped position; a supplied far prefab is
     written as given.
  3. `far_drapes_never_float` (CPU, about 4 s): `drapes_never_float`'s property at level 1
     against the coarse ground, zero exceptions; at levels 2 and 3 no drape cell is written.
  4. Readings: coarse generation per clip chunk at each level, with and without plants, the
     forest's `Full` bricks per surface clip chunk at each level against Budgets, and Plan
     0033 brief 2b's census retaken at the scatter's positions.

### Phase 6: Stillness and cost against the classic trees (exploration; RADV and far-switch halves retired)
- **Owner skill:** dev
- **What:** Exploration reading on the RTX only: pixels changing per frame at rest and on a
  slow pan over the hills' forest, `classic` against `grown`, near, plus the hit pass's time
  (`planted::reading::planted_pan`). The RADV half (lane rule 8) and the far-switch half
  (covered by Plans 0033 and 0142) are retired.
- **Files touched:** `apps/flythrough/tests/gpu_wobble.rs`,
  `apps/flythrough/tests/gpu_wobble/planted.rs`, `docs/plans/logs/0116.md`.
- **Done when:** the readings log holds the RTX near stillness and hit-pass table for both
  forms.

### Phase 6b: Far trees as cards (retired 2026-12-15, not built)
- **Owner skill:** dev
- **What:** Retired unbuilt on the owner's answer Q4(a) of 2026-12-15
  (`docs/reviews/2026-12-15-open-plans.md`). The card trial targeted the old compute far march,
  superseded by ADR-0095's far raster, and window 0142b approved porous far copies on the grown
  woods; ADR-0091's Alternative F closes as not tried.
- **Files touched:** none.
- **Done when:** retired; nothing to build.

### Phase 7: The owner's window
- **Owner skill:** human
- **What:** The owner judges the spaced and grown woods near (`classic` against `grown` on the
  hills) and far (grown woods across the clip levels under porous copies on the far raster),
  deciding the default tree form, the species, root and log rules, and whether far copies
  suffice without cards.
- **Files touched:** none.
- **Verdicts recorded:**
  - **Near half (2026-12-02, `live/session1.log`, binary `36f7c5cd`):** four runs (classic
    dense, grown dense, grown sparse, grown at sunset). Verdict: "this is the right direction.
    Trees look interesting, but we need to work on models: make some of them taller, some
    really huge, give more variety. Maybe this could be a good start for biomes." `grown` is
    picked to become the default form; the species, root-drape and log-flatness rules stand
    with no objection; size classes to giants and regions landed in closed Plan 0122.
  - **Far half (2026-12-14, window 0142b in `docs/plans/logs/0142.md`, `live/session0142b.sh`,
    binary `37175e25`):** two runs from the vista (`--woods sizes` and `--woods biomes`) under
    porous far copies (`MipRule::Porous`) on the far raster. Verdict: "distant crowns look like
    trees", note "distant crowns as trees?: yep", and "Overall I think that we have a success -
    I can't see that trees on far land is not real at all." (The dark-while-loading transient
    seen there is Plan 0145.)
- **Done when:** both near and far verdicts are recorded (complete).

### Phase 8: The picks as defaults and tests (moved to "One forest", 2026-12-15)
- **Owner skill:** dev
- **What:** Moved out of Plan 0116 into the follow-up "One forest" plan (Sequence item 3, owner
  answer Q4(a) of 2026-12-15 in `docs/reviews/2026-12-15-open-plans.md`): picking between the
  grown woods modes, making `grown` the default, removing `classic` and the unpicked modes, and
  pinning the default woods vector and golden.
- **Files touched:** none in this plan.
- **Done when:** moved to "One forest"; nothing to build in Plan 0116.

## Data shapes

```rust
// illustrative
pub trait PlantSurface: Sync {
    /// Ground z and density (0..=65535) for `layer` at column `xy`, or None: no candidate.
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)>;
    /// Whether a drape or a log may rest on `m` (default: not air).
    fn is_ground(&self, m: MaterialId) -> bool { m != AIR }
}
pub struct Layer { pub cell_log2: u8, pub radius: u16, pub cross: Vec<(u8, u16)>, pub items: Vec<Item> }
pub struct Item { pub prefab: Arc<Prefab>, pub anchor: [i32; 3], pub weight: u16,
                  pub drape: Option<Skeleton>, pub far: [Option<Arc<Prefab>>; 3] /* built unless supplied */ }
pub struct Plant { pub item: u32, pub at: VoxelCoord, pub rot: Rot }
pub trait Planting: Sync { fn plants_near(&self, xy_min: [i32; 2], xy_max: [i32; 2], out: &mut Vec<Plant>); }
pub trait Envelope: Sync { fn bounds(&self) -> ([i32; 3], [i32; 3]); fn contains(&self, p: Fixed3) -> bool; }
// on WorldSource, optional: fn column(&self, xy: [i32; 2], z: Range<i32>, out: &mut [MaterialId])
```

**The scatter's neighbourhood, worked.** A chunk is 64 voxels across. With the largest item's
footprint radius `F` (a root drape up to 48 voxels, wider than a crown of up to 40) and a
layer radius of 60, the candidates a chunk needs are those within `F + radius` = 108 voxels of
its xy box: with a 32-voxel cell that is about 9 × 9 = 81 cells, each sampled once. Each of
the roughly 5 × 5 cells within `F` then compares priorities with its 5 × 5 neighbours: about
625 integer compares and no further samples. A level-3 clip chunk covers 512 voxels, so about
23 × 23 = 529 samples and 19 × 19 × 25 compares, plus the cross layers' cells. The consumer's
`sample` is the only non-trivial call, which is why it is a callback the consumer can cache.

## Budgets

| `nfr.md` figure | projection (a guess unless worked) | how the close measures it |
|---|---|---|
| Section 5, a chunk's generation | grown planting within 1.5x the inner source on the hills; a chunk with drapes adds a few hundred 64-voxel columns on a direct `column`, culled by `drape::Cut` to chunks the drape can reach | Phase 3 and 4 readings (64 chunks, median, RTX host); Phase 3b's interleaved `roots_lay` whole/culled ratio |
| Section 5, coarse generation | read, per level; the far prefabs are a few bricks each at level 3 (about 10 × 10 × 13 cells), a stamp, not a sample | Phase 5 reading |
| Section 3, RAM and mirror, near | a grown tree's box (about 80 × 80 × 100 voxels, 1300 bricks, the crown dense) holds about 2x the `Full` bricks of a classic one (58 × 58 × 70, 576 bricks); at a comparable count the forest's mixed bricks rise up to 2x, read | Phase 4 reading |
| Section 3, far field VRAM | worked: a level-1 clip chunk (128² voxels) meets 3 to 5 trees of 100 to 120 `Full` bricks each, bounded by the canopy slab (about 5 to 6 bricks tall, 320 to 384 bricks) against Plan 0033's 270 for the classic canopy: about 1.3x at each level, so +0.2 to 0.33 GB over the bare levels, 0.33 to 0.54 GB in all **at Plan 0033's 0.5 GB forest line** (later superseded by Plan 0142's 0.65 GB porous-pool budget) | Phase 5's bricks per clip chunk and brief 2b's retaken census |
| Section 3, RAM, the tables | 64 variants × about 220 far bricks × about 600 B, under 10 MB | Phase 4 reading |
| Section 7, start-up | the grower at load: under 1 s for all variants on 4 threads (a guess) | Phase 4 reading; over it, fewer variants per form |
| Section 2, frame | none on any profile (ADR-0090 rule 1); the march over denser crowns is read near on the RTX | Phase 6 reading (Phase 6b retired, 0 B VRAM and 0 ms frame) |

## Risks & open questions

- **Determinism:** colonisation is iterative, and the nearest-node search and the step's
  normalisation are where float would creep in. Everything is integer, ties go to the lower
  index, and the vectors on both CI arms (Phases 1 and 2 here; the default woods vector moves
  with Phase 8 to "One forest") are the guard. `PlantSurface` is consumer code; the order test
  catches only the engine's order dependence.
- **The default `column` is slow:** it generates every chunk a drape's columns cross (up to
  3 × 3 × 2 around the plant), memoised per call. The demo's sources answer `column`
  directly; Phase 3 reads both paths. The lever is a direct `column`, never a looser rule.
- **Ground changed after generation** (a dig under a root) leaves a root over air. That is an
  edit, and ADR-0008's support and collapse apply as to any voxel.
- **Far copies jump at the switch** by up to half a cell (40 cm at level 3). Plan 0033's
  dithered band is what hides it; read in Plan 0033's brief 7 and Plan 0142.
- **Crowns still shimmer at the silhouette** if the tip blobs are small against the pixel at
  the switch distance. The blob size is the lever, and Phase 6 measures it near before the
  window.
- **Plan 0115's blob builder** is a dependency; if 0115 changes it at its window, Phase 2's
  tips follow. **Plan 0033's world half** merges into main before this lane starts (owner,
  2026-12-01). Phase 1 re-places the classic forest under 0033's census and
  position tests; both are noted in 0033's log at Phase 5.

## What this plan does NOT do

- No smooth gradient noise and no erosion filter (the reading's gaps 2 and 3): Plan 0123 for
  Plan 0114's canyon.
- No plant names in `crates/`: the engine has envelopes, skeletons, drapes, layers and items.
- No growth over time, no wind sway of trunks or branches (Plan 0081's and Plan 0036's wind
  stays on the detail layer), no felling physics (a cut tree is a dug voxel; ADR-0008's
  collapse applies).
- No stacked-ledge candidates beyond one surface per layer.
- No cards or impostors: Phase 6b's far-tree card trial was retired untried (owner, 2026-12-15
  Q4(a)); markers, decals and debris stay in the backlog's "lit world-space sprites" entry.
- No rich form of its own: Plan 0115's `Leaf` elements apply to the tip blobs' rows.
- No Plan 0114 wiring: its Phase 5 takes the scatter for the ruins when both have merged.
- Making `grown` the default tree form, retiring `TreeForm::Classic` and the unpicked woods
  modes, and pinning the default woods vector and golden (formerly Phase 8): moved to the
  follow-up "One forest" plan (Sequence item 3, owner 2026-12-15 Q4(a)).

## What this removes

- **Phase 1 (`6e4cfba7`):** the per-48-voxel-cell hash tree placement (`TREE_CELL`, keep
  24 / 240 of 256) in `apps/flythrough/src/trees.rs` and `outdoor.rs`, replaced by `Scatter`
  and `PlantedSource`.
- **Phase 4 amendment (`cdda0e3a`):** `LOG_SPAN` and the 1-voxel footprint flatness rule in
  `apps/flythrough/src/trees.rs`, replaced by `ForestSurface::log_lies_flat` along the log's
  own axis via `PlantSurface::turn`.
- **Phase 5 (`2cffbb32`, `d64d6712`):** `ForestSource`'s bespoke coarse path and types in
  `apps/flythrough/src/trees.rs` (`FarTrees`, `CoarseStep`, `coarse_chunk_marked`,
  `sample_trees`, `stamp`, `Placement::{voxel, envelope_at, meets}`), the four bar-2 tests of
  the removed exact and sampled arms in `apps/flythrough/tests/far_field_source.rs`
  (`tree_cells_equal_the_downsample` and its wide form,
  `the_default_forest_answers_the_sampled_arm`, `sampled_tree_cells_are_the_point_sample`), and
  `--far-trees` with its per-step split in `apps/flythrough/examples/world_budget/far.rs`.
  (Plan 0142 later removed `FarCanopy` and `trees::envelope` when porous far copies became the
  only rule.)
- **Moved to the follow-up "One forest" plan (owner, 2026-12-15 Q4(a), `docs/backlog.md`):**
  removing `TreeForm::Classic`, `--tree-form` and the unpicked `--woods` modes once a window
  picks between `sizes` and `biomes` and makes `grown` the default. `TreeForm::Classic` stays
  until that window so existing default outdoor goldens and the grown arms stay comparable.

**Knob growth:** `+1` flythrough flag (`--tree-form` in Phase 4, merged to `main` 2026-12-02
before the 2026-12-04 `scripts/budgets.json` baseline, so already inside `base`), `0` render
settings rows (Phase 6b retired unbuilt), `0` `Lighting` fields, `0` `AutoExposure` fields.
Branch `plan-0116` (Phase 3b) adds no knob (`+0` net), and raises no cap in
`scripts/budgets.json`.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-02 | orchestrator | 1, 4 | Phase 1 done-when 6 keeps `trees NAME` (`grown NAME` for grown) in the banner under the 9-row cap with `by scatter` on stdout; logs test flatness along their own axis within 2 voxels via `PlantSurface::turn`; the vines' decoration cost reading goes to Plan 0121. |
| 2026-12-02 | owner | 5 | Phase 5 done-when 1's second clause allows at most 1 % of the downsample's wood or leaf cells per level to lack a `coarse_chunk` wood or leaf cell within one cell, count printed per level. |
| 2026-12-03 | architect (Plan 0125) | 2 | Renamed `colonise` / `rasterise` / `GrowParams` to `grow::colonize`, `grow::rasterize` and `GrowSettings` under the American-identifier gate. |
| 2026-12-04 | architect, approved by owner (Q1 option 1) | 3b | Added Phase 3b (`drape::Cut` z-band skip and per-subtree xy prune in `lay_in`, bit-identical chunks) after Plan 0124 Phase 1 read a giant's roots at 92 % of its generation cost. |
| 2026-12-17 | architect, taken on the owner's answer of 2026-12-15 (`2026-12-15-open-plans.md` Q4(a)) | 3b, 6, 6b, 7, 8 | Restated Phase 3b's bar as the interleaved `roots_lay` whole/culled ratio (>= 10x, 0 chunks differing; measured 43.0x and 29.6x); recorded Phase 7's far verdict from window 0142b; retired Phase 6's RADV/far-switch halves and Phase 6b (ADR-0091 Alternative F not tried); moved Phase 8 to the follow-up "One forest" plan and added `What this removes` and the knob-growth line so Plan 0116 closes on Phases 1 to 6 and 3b. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to [`docs/plans/logs/0116.md`](../logs/0116.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: the scatter and `PlantedSource` | dev | done; deviations: `Planting` gains `items()`; forest cell 32 and radius 30 (count 3831 against 3775); the banner keeps `trees sparse` (the placement word wraps it to 10 rows of 9), stdout names `by scatter`; the outdoor path's 41.4 s key moves to clear a re-placed tree | 6e4cfba7 |
| 2: the grower | dev | done; deviations: `rasterize` returns `Grown { prefab, root }`; a step within half a step of a grown node is dropped and `GrowEnd::Stalled` ends such a run | 87bb562f |
| 3: the drape laid on the ground | dev | done; deviations: `WorldSource::direct_column` beside `column`, the memo in `plant::ColumnReader`; the fill under a resting item searches 64 voxels under it, not the drape's window | 42f20d8e |
| 3b: the drape laid only where it can reach the chunk | dev | done (option A; B and C not taken); deviations: subtree boxes not grown by a column (a walk stays in its ends' box); the far band is the halved drape's own; the test grounds run one per thread (0.61 s); readings loaded (gates timed out): roots lay 14.4 / 42.2 ms against 62 / 76, new `roots_lay` beside `giant_parts`; re-read after main e219cbe1 as an interleaved pair (load 34 to 58): whole / culled 43.0 giant, 29.6 grove, 0 chunks differing; the absolute bar at the tip batch | dd868251 |
| 4: the forms on the hills, consumer trees | dev | done (exploration); deviations: species in `trees/grown.rs`; the banner names the form as `grown NAME`; the logs' 1-voxel flatness rule plants almost no log on the hills (owner question); mirror bytes not read | committed with this row |
| 5: far copies | dev | done; deviations: bar 1's second clause a 1 % share per level (owner, 2026-12-02; grown 8 of 41 073 at L1, 5 of 751 at L3; classic 0); copies reduced on an anchor-centred lattice per level; 0033's census retaken in its log | committed with this row |
| 6: stillness and cost | dev | near half read on the RTX (loaded; the spawns' views differ, see the log); the RADV half and the far switch wait on Plan 0033's render half | committed with this row |
| 6b: far trees as cards | dev | retired, not built (owner, 2026-12-15 Q4(a): window 0142b approved porous far copies under ADR-0095's far raster; ADR-0091 Alternative F closed not tried) | |
| 7: the owner's window | human | done: near half 2026-12-02 (`live/session1.log`, binary 36f7c5cd: `grown` picked for default, species/roots/logs rules stand; variety/giants taken by Plan 0122); far half 2026-12-14 in window 0142b (`docs/plans/logs/0142.md`, binary 37175e25: grown woods under porous copies approved, "distant crowns look like trees", "I can't see that trees on far land is not real at all") | 36f7c5cd, 37175e25 |
| 8: the picks as defaults and tests | dev | not built here; moved to the follow-up "One forest" plan (owner, 2026-12-15 Q4(a), Sequence item 3) | |

### Notes

- The 2026-12-17 amendment restated Phase 3b's keep bar as the interleaved `roots_lay`
  whole/culled ratio already recorded in `docs/plans/logs/0116.md` (43.0x giant, 29.6x grove,
  0 chunks differing) and retired Phase 6's RADV and far-switch halves, leaving the committed
  dev rows 1 to 6 intact.

### Close triggers

- **Public API changed:** Phases 1 to 5 (already on `main`): `svet_world::{scatter, plant, grow}`,
  `WorldSource::{column, direct_column}`, `Prefab::levels`, `mips::cube_levels`, and
  `flythrough --tree-form classic|grown`. Phase 3b (branch `plan-0116`):
  `svet_world::plant::drape::{Cut, lay_in}` (re-exported as `svet_world::plant::Cut`);
  `Item::with_drape` builds near and level-1 cuts at registration.
- **Budget readings:** RTX 3080 Laptop (ROG GA503QS, Ryzen 9 5900HS, loaded: indicative;
  details in [`logs/0116.md`](../logs/0116.md)):
  - Phase 3b interleaved `roots_lay` whole/culled ratio (`46073dc5`, seed 1, median of 3):
    giant broadleaf v0 column 43.0x (902.1 to 21.0 ms), grove core 8x8 column 29.6x (1661.8 to
    56.1 ms), 0 chunks differing (bar >= 10x).
  - Phase 2/4 build & near chunk gen: 26 variants load 283.1 ms (1 thread) / 71.7 ms (4
    threads), 2.38 MB prefabs; 64 surface chunks bare 3.885 ms, classic 4.072 ms (1.05x), grown
    6.210 ms (1.60x); `Full` bricks (16x16x3) bare 64 967, classic 104 271, grown 102 564.
  - Phase 5 far copies (1 thread): L1/L2/L3 non-uniform bricks/chunk bare 110/93/56, classic
    249/237/144, grown 218/178/104 (under Budgets' 320 to 384 estimate; far VRAM superseded by
    Plan 0142's 0.72 GB porous-pool budget).
  - Phase 6 near stillness & hit pass (RTX, 1920x1080, FSR 2 1.5x): hit ms median classic 9.95,
    grown 9.09; still % over 4 far classic 0.63 %, grown 1.71 %.
- **Net `loc.mjs` (branch `plan-0116` at `a68c51bd` against merge-base `2251e50d`, Phase 3b):**
  functional (Rust + WGSL) `+275` (`crates/svet-world` `+275`, of which `plant.rs` + `drape.rs`
  `+165` raw lines and `plant/drape/tests.rs` `+182` raw lines), Rust test `+181`
  (`apps/flythrough/tests/planted/parts.rs`), comment `+67`.
- **Tip check:** exit 0 at `a68c51bd` (`cargo nextest run --workspace --profile quick` 1720
  passed / 64 skipped; 29 `plant`/`drape`/`far_field_source` tests passed; `cargo test
  --workspace --doc` 20 passed / 2 ignored; `cargo clippy --workspace --all-targets -- -D
  warnings` clean; `cargo fmt --all --check` clean; `cargo deny check` clean;
  `node scripts/ci-cheap.mjs` 20/20; details in [`logs/0116.md`](../logs/0116.md)).
- **Outstanding `human` phases:** none (Phase 7 near and far verdicts recorded).

### Close review (2026-12-17)

- **Verdict:** Clean; closed on Phases 1 to 6 and 3b (`03185b78`, merge-base `2251e50d`), with
  zero blocking or major findings. `drape::Cut` and `drape::lay_in` are integer-only,
  deterministic and bit-identical to `lay` across near chunks/halos and level-1 far chunks;
  `a_pruned_lay_equals_the_whole` (1.65 s), `drapes_never_float` (1.36 s),
  `far_drapes_never_float` (7.78 s) and `roots_lay` (43.0x giant, 29.6x grove, 0 differing)
  defend every Phase 3b claim. ADR-0091 accepted with an Outcome (Alternative F closed not
  tried); Phase 8 moved to the follow-up "One forest" plan.
- **Independent close gate (lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, exclusive perf lock):**
  - Workspace gate: 2113 run, 2113 passed (6 slow), 322 skipped in 1671.8 s.
  - Sole gate (`--since 2251e50d`): 7 run, 7 passed (1 slow), 1614 skipped in 91.7 s.
  - Area soak (`planted` and `far_field_source`): 3 run, 3 passed, 40 skipped in 101.7 s.
  - Doctests 20 passed / 2 ignored; clippy 0 warnings; fmt clean; deny clean; `ci-cheap.mjs`
    20/20; `check-budgets.mjs` 4/4 within caps (`+0` knobs on `plan-0116`).

## Followups

- **One forest** (`docs/backlog.md`, Sequence item 3): owner window between `--woods sizes` and
  `--woods biomes`, `grown` made the default, `TreeForm::Classic`, `--tree-form` and the
  unpicked woods modes removed, and the default woods vector and golden pinned (formerly
  Phase 8).
- Direct ground query (`WorldSource::ground`) or a level-1 coarse ground memo if level-1
  far-drape generation cost (`grove_far_drapes` in `docs/plans/logs/0116.md`) ever matters on
  streaming profiles.
