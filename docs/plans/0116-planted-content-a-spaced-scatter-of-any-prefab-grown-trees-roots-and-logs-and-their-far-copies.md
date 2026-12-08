# 0116: Planted content: a spaced scatter of any prefab, grown trees with roots and fallen logs, and their far copies

> **Status:** in-progress (approved 2026-12-01, the owner, after the Fable second pass)
> **Drafting:** on Opus 2026-11-28; the Fable second pass of 2026-12-01 rewrote it in place (the
> owner's roots, review notes and impostor question honoured; the ground read, the far rule
> for the classic trees and the dependencies changed; the arithmetic redone).
> **Created:** 2026-11-28
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md), the target look
> **Related ADRs:** [ADR-0091](../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)
> (proposed with this plan),
> [ADR-0028](../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)
> (the source's coarse path the far copies answer),
> [ADR-0066](../adrs/0066-a-large-prefab-is-stored-as-bricks-and-its-stamp-is-a-placement-the-world-finishes-as-chunks-arrive.md)
> (prefabs as bricks; the stamp's write path),
> [ADR-0090](../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (rule 1: a generation pass has no profile)
> **Source:** the owner, 2026-11-28, answering
> [the terrain and vegetation reading](../references/procedural-terrain-and-vegetation.md)
> (gaps 1, 4 and 5): trees by space colonisation as their own plan after Plan 0115; the far
> field shows vegetation; the grower generic in the engine; forms broadleaf, conifer, shrub and
> bare **plus roots and fallen logs**; far trees as shrunk copies; "consumers should be able to
> provide trees themselves"; **roots follow the ground 100 %** (08c5608e). The backlog's "Trees
> by space colonisation" and "Sunlit tree crowns sparkle in motion".
> **Starts after:** Plan 0115's Phase 1 (its blob builder, which Phase 2's tips call). **The lane
> starts from main once Plan 0033's world half has merged there** (owner, 2026-12-01), whose
> commits are all world side: Phase 5 uses brief
> 1a's `ClipCoord`, `MipRule` and `WorldSource::coarse_chunk`, and Phase 1 rewrites the
> `trees.rs` that briefs 2a and 2c changed (a rewrite on main would conflict at 0033's merge).
> Nothing is cut loose from 0033. Phases 1 to 5 are headless and need none of 0033's render
> half; only Phase 6's far-switch reading, Phase 6b's cards and Phase 7's judgement of the far trees wait for
> 0033's briefs 1b, 4a and 4b (behind Plan 0081). This plan takes nothing from Plan 0113; the
> world lane keeps it after 0113 only so two lanes do not rewrite `outdoor.rs` at once.
> **Exploration (lane rules 2b):** Phases 4 and 6 are exploration; the owner's window in
> Phase 7 is their gate. Every phase lands its CPU tests of data, determinism and API.
>
> **Amended 2026-12-03 (Plan 0125 names):** `rasterise` is `grow::rasterize`; the grower's `Params` is `GrowSettings`.
> **Amended 2026-12-04 (architect):** the roots' generation cost (Plan 0124 Phase 1: 92 % of a giant's); Phase 3b and owner question 1, after Phase 8.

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
  broadleaf and bare carry a root drape. Logs are a layer whose density is 0 where the
  consumer's ground under the footprint varies by more than one voxel. Plan 0115's
  free-standing clumps and flower patches are items in this plan's layers once both land;
  growth attached to a shape (moss, vines under a lip) stays Plan 0113's.

We rejected (ADR-0091, Alternatives A to E): ADR-0066's list, Plan 0113 anchors, a
canopy-density far field, roots inside the prefab or on the consumer's z, and L-systems as the
engine's grower. Impostors for far trees (Alternative F) are not rejected: the owner asked for
them as a trial setting beside the mips (2026-12-01), Phase 6b, and the window picks.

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
        G[grow: colonise,\npipe radii, rasterize] --> TAB[item tables\nprefab, drape, far 1..3]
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
- **What:** `scatter.rs` (layers, radius, cross radius, `PlantSurface`, the survival rule),
  `Planting`, `PlantedSource::chunk` over item tables; the outdoor source moves its classic
  trees onto it (one layer, the same 16 variants, the four z turns), keeping `--trees
  none|sparse|forest` as densities. The `forest` layer's radius is set so the tree count over
  `tree_box` is within 20 % of today's (a count in the log, not a guess: one tree per 48² cells
  at 94 % today, and a radius `r` packs at most about one per `0.9 r²`). Plan 0033's forest
  tests that pin positions are re-blessed, noted in the log.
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
  6. The fly-through opens `--source outdoor --trees forest` with the spaced classic trees; the
     banner names the placement (`scatter`).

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

### Phase 4: The forms on the hills, consumer trees beside them (exploration)
- **Owner skill:** dev
- **What:** the species rows (broadleaf, conifer, shrub, bare; a root drape on broadleaf and
  bare), the log layer, three layers on the hills (trees, shrubs, logs) with cross radii,
  the variants built at load on the fly-through's existing load workers (the engine starts no
  thread); `--tree-form classic|grown` (the classic trees stay as a setting, owner 2026-11-12)
  shown in the banner; **a consumer tree from `.vox`**: a fixture `.vox` tree made for this
  repo under `apps/flythrough/assets/plants/`, through `svet-assets` into the same table.
- **Files touched:** `apps/flythrough/src/trees.rs`, `apps/flythrough/src/outdoor.rs`, the
  fly-through's flag table and `docs/flythrough.md`, the fixture, its tests,
  `docs/plans/logs/0116.md`.
- **Done when:**
  1. `a_vox_tree_plants_like_a_grown_one` (CPU, under 2 s): the fixture loads to a prefab,
     joins a layer's table, and `planting_is_the_same_in_any_chunk_order` holds with it.
  2. The order test holds for `grown` with all three layers; `drapes_never_float` holds on the
     hills with every root-bearing row.
  3. Readings: load time of all variants on 1 and 4 threads, chunk generation time (median of
     64 chunks) for classic and grown, mixed bricks and mirror bytes at the default residency,
     all on the RTX host.

### Amended 2026-12-02 (orchestrator, from Phase 1 and 4's readings; the owner reviews at Phase 7): the banner, and the logs' ground rule

- **The banner (Phase 1 done-when 6): accepted as built.** Under the classic form the banner
  keeps `trees NAME`, and stdout says `by scatter`. The grown form shows `grown NAME`. Adding
  `scatter` to the banner would wrap the outdoor banner past its 9-row cap, and the placement
  is not a toggle under test.
- **The logs' ground rule changes.** "Density 0 where the ground under the footprint varies by
  more than one voxel" leaves 3 of 2304 64-voxel cells on the hills, and no log at seed 1, so
  the window would have nothing to judge.
  - Logs now test flatness **along the log's own axis**: the ground under the log's axis line
    varies by at most 2 voxels.
  - The column fill under the log (Phase 3, `logs_never_float`) closes the gap across the axis.
  - Phase 5's agent sets this rule and reads the logs per forest box at seed 1. The count goes
    in the readings log. It is a reading, not a bar.
  - At Phase 7 the owner judges how dense the logs are, and whether they sit on slopes.
  - `logs_never_float` holds unchanged.
- **The decoration cost reading** goes to Plan 0121, untuned in this plan: vines over bare hills
  read 41x bare (162 ms against 3.9 ms, median of 64 surface chunks, loaded).

### Phase 5: Far copies
- **Owner skill:** dev
- **What:** far prefabs per item (built under the residency's `MipRule` at registration, or
  supplied); `PlantedSource::coarse_chunk` over the inner coarse answer; the drape at level 1
  on the inner source's coarse column; the outdoor source answers both forms through it, the
  classic form supplying its envelope prefabs (Plan 0033's `ForestSource::coarse_chunk` goes;
  its bars 1 to 3 on the coarse path stand, and brief 2b's census is retaken at the new
  positions, noted in 0033's log).
- **Files touched:** `crates/svet-world/src/plant.rs`, its tests, `prefab.rs` (a prefab mip
  under `MipRule`), `apps/flythrough/src/trees.rs`, `apps/flythrough/src/outdoor.rs`.
- **Done when:**
  1. `far_copies_match_the_downsample` (CPU, about 5 s): for the hills with grown trees over
     2 × 2 level-1 clip chunks and one level-3 clip chunk, every cell of `coarse_chunk`
     outside the plants' boxes widened by one cell equals the `MipRule` downsample of the
     full-detail chunks, and every wood or leaf cell of the downsample has a wood or leaf cell
     of `coarse_chunk` within one cell (the snap).
  2. `a_consumer_prefab_has_far_copies` (CPU, under 1 s): the `.vox` fixture's built far
     prefabs appear in a level-2 clip chunk at the snapped position; a supplied far prefab is
     written as given.
  3. `far_drapes_never_float` (CPU, about 2 s): `drapes_never_float`'s property at level 1
     against the coarse ground, zero exceptions; at levels 2 and 3 no drape cell is written.
  4. Readings: coarse generation per clip chunk at each level, with and without plants, and
     the forest's `Full` bricks per surface clip chunk at each level against the arithmetic in
     Budgets.

### Answered 2026-12-02 (owner, "the recommended option"): Phase 5 done-when 1's second clause is a share

Done-when 1's second clause now reads: at each level, at most 1 % of the downsample's wood
or leaf cells may lack a wood or leaf cell of `coarse_chunk` within one cell. The test prints
the count per level. The lane's reading is 8 of 41 012 at level 1 (0.02 %) and 5 of 751 at
level 3 (0.7 %). The misses are thin branches and tip blobs, which the half rule keeps or
drops depending on where the grid cuts them. The first clause holds unchanged. Per-alignment
copies and a conservative copy are not taken; the owner can ask for them at Phase 7 if the far
trees read thin.

### Phase 6: Stillness and cost against the classic trees (exploration)
- **Owner skill:** dev
- **What:** readings only: pixels changing per frame on a slow pan over the hills' forest,
  classic against grown, on Plan 0115 Phase 3's rig, near; the hit pass's time on both
  adapters. The reading across the first far-level switch runs only once Plan 0033's briefs
  1b, 4a and 4b have merged; otherwise it is owed to 0033's brief 7, and the log says so.
- **Files touched:** `docs/plans/logs/0116.md`, the reading's `mod reading`.
- **Done when:** the readings log holds the table for both adapters, by form.

### Phase 6b: Far trees as cards, a trial setting beside the mips (exploration)
- **Owner skill:** dev
- **What:** the owner's trial arm (2026-12-01). At load, each item's far prefab is captured
  into cards: a few views around the vertical axis (four, a guess the phase reads), albedo,
  normal and a coverage mask at about 64 x 64 texels, in one texture array in `svet-render`.
  Beyond a switch distance, a far tree is drawn as an upright card traced in the compute march
  into the hit buffer: a ray-quad test per candidate from a per-clip-chunk list of the trees'
  anchors, the mask's alpha cutoff, depth-tested against the far march. It stays compute-only
  (ADR-0001) and never branches on the backend. A render setting `far trees: mips | cards`, off
  (`mips`) by default, shows its mode in the window; the switch distance is a number in the
  menu. A card casts no far shadow and is in no column map: the arm shades the card with the
  column map's key at its anchor, and the log discloses that the card's own shadow is missing.
  Read on the same slow pan as Phase 6, mips against cards: pixels changing per frame beyond
  the switch, the hit pass's time on both adapters, and the array's VRAM (worked: 64 variants x
  4 views x 3 layers x 64 x 64 x 4 B is about 12.6 MB, read). It runs once Plan 0033's render
  half has merged, because cards replace the far copies that half draws; until then the phase
  waits and the log says so.
- **Files touched:** `crates/svet-render/src/` (the card capture, the array, the card hit in the
  far march's WGSL), `crates/svet-render`'s render settings, the fly-through's menu entry,
  `docs/plans/logs/0116.md`.
- **Done when:** a CPU test holds the per-clip-chunk anchor list equal under any pull order; in
  the window the setting toggles both ways with its mode shown; the readings log holds the
  mips-against-cards table on both adapters. If cards win the window, a new ADR supersedes
  ADR-0091's Alternative F; if they lose, the setting stays off while it costs nothing when
  off (owner rule, 2026-11-12), and goes otherwise.

### Phase 7: The owner's window
- **Owner skill:** human
- **What:** the owner flies the hills (and Plan 0114's ruins if merged) with `classic` and
  `grown`. He picks the default form and the per-species rows (crown size, tip blob size,
  roots, log density), and, if 0033's render half is in, judges the far trees at the switches
  and picks mips or cards (Phase 6b).
- **Done when:** the picks are in the readings log.

### Answered 2026-12-02 (owner, Phase 7's near window)

The owner flew all four runs (`live/session1.log`, binary 36f7c5cd): classic dense, grown
dense, grown sparse and grown at sunset. Verdict: "this is the right direction. Trees look
interesting, but we need to work on models: make some of them taller, some really huge, give
more variety. Maybe this could be a good start for biomes."

- **The default form is `grown`.** Phase 8 sets it once the far half is judged.
- **The species rows stay as built in this plan.** Taller trees, giant trees and more variety
  go to a follow-up plan on tree models, which also starts biomes (the backlog's entry of
  2026-12-02). This plan does not tune its rows toward that.
- **No objection was raised** to log density, logs on slopes, roots, or shimmer near shrubs.
  The rules as built stand.
- **Phase 7's far half** (the far trees, mips or cards) still waits on Plan 0033's render half.

### Phase 8: The picks as defaults and tests
- **Owner skill:** dev
- **What:** the picked rows as defaults; a fixed cross-platform vector (seed, layers, the
  species rows, expected per-chunk hashes over 2 × 2 × 1 chunks) on both CI arms; the golden
  `planted_hills.png` in `gpu_outdoor_golden` on lavapipe (SSIM floor 0.98); the readings into
  `docs/nfr/`.
- **Files touched:** `crates/svet-world/tests/plant_vectors.rs`,
  `apps/flythrough/tests/gpu_outdoor_golden.rs`, `docs/nfr/03-memory.md`, `docs/nfr.md`
  sections 5 and 7.
- **Done when:** the vector passes on Linux and Windows CI (under 3 s); the golden passes
  (under 10 s on lavapipe); the nfr readings name machine and commit.

### Amended 2026-12-04 (architect): the roots' generation cost

**Recommendation: a new Phase 3b. Each chunk lays only the part of a drape that can reach it:
a z band and a per-subtree xy prune. The chunks stay bit-identical, and nothing about the look
changes.** A direct ground read and a per-plant memo follow only if the bar misses. The owner
asked for options ("tree roots: amend with architect, give options"); question 1 below picks.

**The reading.** Plan 0124 Phase 1 (`docs/plans/logs/0124.md`, the per-part table; the dev box,
main `abf015ff`, runs 2 and 3) measured the roots of the giant broadleaf's variant 0 (roots
radius 80 to 120, `species.rs`'s giant broadleaf row). The roots cost 617.5 / 622.0 ms of the
tree's 669.0 / 677.4 ms over bare ground, or 92 %. They make 5 % of its bricks listing a face.
Over the grove's 8 x 8 core they cost 759.0 / 791.2 ms of 1 491.7 / 1 509.4, or 51 / 52 %.

**The cause in the code.**
- `PlantedSource::plant_into` (`crates/svet-world/src/plant.rs`, the drape branch of its plant
  loop) calls `drape::lay` for every plant whose xy box meets the chunk. That box is the prefab
  grown to the drape's reach (`xy_box`).
- `lay` walks every node and every column between nodes. For each one, `ground_of` reads the
  65 voxels of the window through the source's direct `column`, which is one `height` and 65
  `material_at` calls in `OutdoorSource`. The sink then keeps only the voxels inside the chunk.
- There is no z test. A chunk 500 voxels over the ground lays the whole drape and writes
  nothing. The far path has the test: `plant_far_into` checks `cz ± (DRAPE_WINDOW +
  max_thickness)`. The footing's `drape::fill` skips columns outside the bounds before any read.
- There is no xy prune either. Each of the 16 to 25 chunks a giant's box meets in a layer lays
  all of its strands.
- The reading shows this directly. The column has 12 chunk layers (z 7 to 18), and the roots
  cost 617.5 ms over the column against 51.2 ms over the surface layer alone: 617.5 / 51.2 =
  12.06. The grove gives 759.0 / 64.0 = 11.9. Every layer pays the same, whether or not the
  roots are in it.
- Phase 3's `drape_cost` reading timed only z-0 chunks, so it could not see this.
- `halo` goes through the same `plant_into`, so a decoration pass over a planted source pays
  the same cost. The drape is built once per variant at load (`species.rs`'s `grow`), so
  nothing is regrown. The cost is the repeated laying.

**Options.** The savings are estimates, worked from the reading. The xy chunk count and the
giant's root-node thickness are guesses, labelled where they are used.

- **A (recommended): lay only what can reach the chunk.**
  - *What changes.* `plant_into` skips a plant's drape when the chunk's z range misses the
    band `base - DRAPE_WINDOW - sink ..= base + DRAPE_WINDOW + max_thickness`, the same test
    the far path already makes. At registration, `Item::with_drape` also stores each drape
    node's subtree xy box: the columns of its edges and of every edge under it, grown by one
    column for the face fill. `lay` takes the sink's xy box and skips any child whose
    turned subtree box misses it. It still reads the ancestor path that decides whether a node
    is laid. `plant_far_into`'s level-1 drape gets the same prune.
  - *Expected saving (estimate).* The band is about 66 + 2 + t voxels. The giant's root-node
    thickness t is a guess of 15 to 25 voxels (the pipe over a tip of 2 to 3 voxels), so the
    band spans 2 or 3 of the column's 12 layers. The z band alone saves 9 or 10 layers of
    51.2 ms: 460 to 515 ms of the 617.5. The prune cuts each remaining layer from 16 to 25
    full lays to about 1 or 2 lays of 2 to 3 ms each. That leaves about 4 to 18 ms for the
    roots on the giant's column, against 617.5 today. For the grove, about 10 to 40 ms
    against 759 today.
  - *What it costs.* The look does not change: every chunk's voxels are bit-identical, because
    a skipped strand writes no voxel inside the chunk. Determinism holds: integer boxes, no
    clock, pure in the plant and the inner source. Memory is one xy box (16 B) per drape node
    per variant, a few KB per giant variant. The code change is about 60 lines in
    `plant.rs` and `plant/drape.rs`.
  - *Risk.* `Laid::fill` merges ranges per column (minimum lo, maximum hi). The prune keeps
    every strand that touches a column inside the chunk, so each kept column merges the same
    strands.
- **B: a direct ground answer.**
  - *What changes.* `WorldSource` gets an optional `ground(xy, z, is_ground) -> Option<i32>`.
    Its default is today's 65-voxel read. `OutdoorSource` answers it from its `height` and one
    or two `material_at` calls, instead of 65 `material_at` calls.
  - *Expected saving (unread).* It cuts the per-column cost of whatever lays remain, by up to
    the share `material_at` holds in it. No reading splits `height` from `material_at`.
  - *What it costs.* It adds a trait method to the consumer's API (ADR-0105's surface), with an
    equality test against the default. The look does not change.
  - *When.* Only if A misses the bar.
- **C: a per-plant memo of the laid drape across chunk calls.**
  - *What changes.* `PlantedSource` holds a bounded, locked map from plant to `Arc<Laid>`.
  - *Expected saving (estimate).* About one lay per plant per residency, roughly 2 to 3 ms for a
    giant.
  - *What it costs.* It puts shared mutable state in a pure source, which 8 workers contend on.
    The eviction makes the cost depend on pull order, though the voxels do not. It also adds
    about 50 KB per resident giant (a guess: 1 to 3 thousand columns at 16 B), bounded.
  - *When.* A gets most of this saving without shared state, so C is a fallback after B.
- **D: cheaper roots (the look changes).** Fewer attraction points (120 to 60), or a smaller
  giant radius (80 to 120 down to 50 to 80). The walked columns drop roughly in proportion, so
  this saves about half of whatever remains (an estimate). The cost is the look: the owner did
  not object to the roots at the Phase 7 window, and Plan 0122 set the giant's radius. This is
  the owner's call, and is offered only if A, B and C miss the bar.
- **Not offered: roots only in the near tiers.** The far tiers already work this way: levels 2
  and 3 drop the drape, and level 1 lays a halved one. A near chunk's voxels are a pure
  function of its coordinate (ADR-0091, pull-safe), so dropping roots by camera distance would
  make the same chunk differ depending on the camera.
- **Not offered: roots precomputed at prefab build.** ADR-0091's Alternative D rejected roots
  inside the prefab, because a rigid root floats on any slope. The ground is read per plant.
  The part of this that can move to build time is A's subtree boxes.

### Phase 3b: The drape laid only where it can reach the chunk
- **Owner skill:** dev
- **Runs:** now, ahead of 6b, 7's far half and 8. It is headless and waits on nothing from
  Plan 0033. Its timing reading reuses Plan 0124 Phase 1's `parts::reading::giant_parts`
  (`apps/flythrough/tests/planted/parts.rs`, `613b8cc3` on `plan-0124`). The lane stacks on
  `plan-0124`, or starts from main once 0124 merges.
- **What:** option A in `plant_into` and `plant_far_into` at level 1. B, then C, follow only
  through the stop rule.
- **Files touched:** `crates/svet-world/src/plant.rs`, `crates/svet-world/src/plant/drape.rs`,
  their tests, `docs/plans/logs/0116.md`. Also `crates/svet-world/src/source.rs` and
  `apps/flythrough/src/outdoor.rs` if B is taken.
- **Done when:**
  1. `a_pruned_lay_equals_the_whole` (CPU, under 2 s). The test runs on Phase 3's six grounds
     under 64 seeds each, with a drape of 3 by 3 chunks at all four z turns. For every chunk
     and every halo box that meets the plant, the pruned writes equal the full `lay`'s writes
     clipped to that box, voxel for voxel. A test-only full `lay` stays as the reference. The
     test counts mismatches and asserts 0.
  2. `planting_is_the_same_with_drapes`, `drapes_never_float`, `far_drapes_never_float` and the
     order test hold unchanged.
  3. The reading, which is also the bar: `giant_parts` at seed 1 on the dev box, under the perf
     lock and the quiet gate. The roots' left-out column ms must be at most 62 ms on the giant
     broadleaf (a tenth of 617.5) and at most 76 ms on the grove core (a tenth of 759). The
     surface layer's figure and the control row are printed beside them. The level-1 coarse
     generation is read with and without drapes, as in Phase 5.
- **Stop rule:**
  - If done-when 3 misses after A, the lane takes B and reads again, then C and reads again.
  - If it still misses after C, it stops and returns to the architect with the three readings.
    D is an owner question and is never taken by the lane.
  - If done-when 1 shows any mismatch that a fix cannot clear inside the phase, A is reverted
    and the lane comes back.

**Owner question 1 (2026-12-04): how to bring down the roots' generation cost**
1. **(recommended) Phase 3b as written.** The lay is culled to what can reach the chunk: a z
   band and a per-subtree xy prune. Chunks stay bit-identical. About 600 ms of the giant's
   617.5 ms is expected to go (an estimate). B, then C, only if the bar misses.
2. The per-plant memo (C) first. One lay per plant per residency, at the price of shared
   state in the source.
3. Cheaper roots (D): fewer or shorter strands on the giants. About half the cost goes, and
   the roots' look changes.
4. A direct ground read (B) only. It cuts the cost per column but leaves the 12 times
   repetition in place.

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
| Section 5, a chunk's generation | grown planting within 1.5x the inner source on the hills; a chunk with drapes adds a few hundred 64-voxel columns on a direct `column` (under 0.1 of the chunk's voxels) | Phase 3 and 4 readings, 64 chunks, median, RTX host |
| Section 5, coarse generation | read, per level; the far prefabs are a few bricks each at level 3 (about 10 × 10 × 13 cells), a stamp, not a sample | Phase 5 reading |
| Section 3, RAM and mirror, near | a grown tree's box (about 80 × 80 × 100 voxels, 1300 bricks, the crown dense) holds about 2x the `Full` bricks of a classic one (58 × 58 × 70, 576 bricks); at a comparable count the forest's mixed bricks rise up to 2x, read | Phase 4 reading |
| Section 3, far field VRAM | worked: a level-1 clip chunk (128² voxels) meets 3 to 5 trees of 100 to 120 `Full` bricks each, bounded by the canopy slab (about 5 to 6 bricks tall, 320 to 384 bricks) against Plan 0033's 270 for the classic canopy: about 1.3x at each level, so +0.2 to 0.33 GB over the bare levels, 0.33 to 0.54 GB in all **at Plan 0033's 0.5 GB forest line**; the forest layer's radius is the lever | Phase 5's bricks per clip chunk; Plan 0033 brief 8's forest runs once its render half lands |
| Section 3, RAM, the tables | 64 variants × about 220 far bricks × about 600 B, under 10 MB | Phase 4 reading |
| Section 7, start-up | the grower at load: under 1 s for all variants on 4 threads (a guess) | Phase 4 reading; over it, fewer variants per form |
| Section 2, frame | none on any profile (ADR-0090 rule 1); the march over denser crowns is read | Phase 6 reading |
| Section 3, VRAM, the card array (Phase 6b, off by default) | worked: about 12.6 MB at 64 variants, four views, three layers, 64 x 64 texels; allocated only when the setting is on | Phase 6b reading |
| Section 2, frame, cards on | the card hits against the far march over the same trees, read on both adapters | Phase 6b reading |

## Risks & open questions

- **Determinism:** colonisation is iterative, and the nearest-node search and the step's
  normalisation are where float would creep in. Everything is integer, ties go to the lower
  index, and the vectors on both CI arms (Phases 1, 2 and 8) are the guard. `PlantSurface` is
  consumer code; the order test catches only the engine's order dependence.
- **The default `column` is slow:** it generates every chunk a drape's columns cross (up to
  3 × 3 × 2 around the plant), memoised per call. The demo's sources answer `column`
  directly; Phase 3 reads both paths. The lever is a direct `column`, never a looser rule.
- **Ground changed after generation** (a dig under a root) leaves a root over air. That is an
  edit, and ADR-0008's support and collapse apply as to any voxel.
- **Far copies jump at the switch** by up to half a cell (40 cm at level 3). Plan 0033's
  dithered band is what hides it; read in Phase 6 or 0033's brief 7, whichever runs first.
- **Crowns still shimmer at the silhouette** if the tip blobs are small against the pixel at
  the switch distance. The blob size is the lever, and Phase 6 measures it before the window.
- **Plan 0115's blob builder** is a dependency; if 0115 changes it at its window, Phase 2's
  tips follow. **Plan 0033's world half** merges into main before this lane starts (owner,
  2026-12-01). Phase 1 re-places the classic forest under 0033's census and
  position tests; both are noted in 0033's log at the phase.

## What this plan does NOT do

- No smooth gradient noise and no erosion filter (the reading's gaps 2 and 3): a terrain plan
  for Plan 0114's canyon.
- No plant names in `crates/`: the engine has envelopes, skeletons, drapes, layers and items.
- No growth over time, no wind sway of trunks or branches (Plan 0081's and Plan 0036's wind
  stays on the detail layer), no felling physics (a cut tree is a dug voxel; ADR-0008's
  collapse applies).
- No stacked-ledge candidates beyond one surface per layer.
- No cards for anything but far trees: Phase 6b's cards are a trial setting for this plan's far
  copies; markers, decals and debris stay in the backlog's "lit world-space sprites" entry.
- No rich form of its own: Plan 0115's `Leaf` elements apply to the tip blobs' rows.
- No Plan 0114 wiring: its Phase 5 takes the scatter for the ruins when both have merged.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to [`docs/plans/logs/0116.md`](logs/0116.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: the scatter and `PlantedSource` | dev | done; deviations: `Planting` gains `items()`; forest cell 32 and radius 30 (count 3831 against 3775); the banner keeps `trees sparse` (the placement word wraps it to 10 rows of 9), stdout names `by scatter`; the outdoor path's 41.4 s key moves to clear a re-placed tree | 6e4cfba7 |
| 2: the grower | dev | done; deviations: `rasterize` returns `Grown { prefab, root }`; a step within half a step of a grown node is dropped and `GrowEnd::Stalled` ends such a run | 87bb562f |
| 3: the drape laid on the ground | dev | done; deviations: `WorldSource::direct_column` beside `column`, the memo in `plant::ColumnReader`; the fill under a resting item searches 64 voxels under it, not the drape's window | 42f20d8e |
| 3b: the drape laid only where it can reach the chunk | dev | done (option A; B and C not taken); deviations: subtree boxes not grown by a column (a walk stays in its ends' box); the far band is the halved drape's own; the test grounds run one per thread (0.61 s); readings loaded (gates timed out): roots lay 14.4 / 42.2 ms against 62 / 76, new `roots_lay` beside `giant_parts`; re-read after main e219cbe1 as an interleaved pair (load 34 to 58): whole / culled 43.0 giant, 29.6 grove, 0 chunks differing; the absolute bar at the tip batch | dd868251 |
| 4: the forms on the hills, consumer trees | dev | done (exploration); deviations: species in `trees/grown.rs`; the banner names the form as `grown NAME`; the logs' 1-voxel flatness rule plants almost no log on the hills (owner question); mirror bytes not read | committed with this row |
| 5: far copies | dev | done; deviations: bar 1's second clause a 1 % share per level (owner, 2026-12-02; grown 8 of 41 073 at L1, 5 of 751 at L3; classic 0); copies reduced on an anchor-centred lattice per level; 0033's census retaken in its log | committed with this row |
| 6: stillness and cost | dev | near half read on the RTX (loaded; the spawns' views differ, see the log); the RADV half and the far switch wait on Plan 0033's render half | committed with this row |
| 7: the owner's window | human | not started | |
| 8: the picks as defaults and tests | dev | not started | |

### Notes

### Close triggers

## Followups

## Amended 2026-12-04 (owner)

Owner question 1 (the roots' generation cost): **option 1, Phase 3b as written** (the lay culled
to what can reach the chunk; chunks bit-identical; the bar a tenth of today's; on a miss B, then
C, then the architect). Phase 3b runs now in a lane stacked on `plan-0124` (it reuses that
lane's `giant_parts` harness) and merges into main after Plan 0124.
