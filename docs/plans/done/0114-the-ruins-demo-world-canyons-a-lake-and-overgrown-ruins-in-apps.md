# 0114: The ruins demo world: canyons, a lake and overgrown ruins, a generic scene in `apps/` where the target look is judged

> **Status:** done (2026-12-08). Close review clean: the canyon, its lakes, the ruins, their
> far path, the overgrowth and the vegetation streamed as `--source ruins` and the tester's
> fifth scene; Phase 4's 2.5x bar a reading by the owner's amendment; the frame readings owed.
> Owner question 5 of the 2026-11-28 batch (where the demo lives) is answered in ADR-0090's
> owner answers: `apps/ruins`.
> **Fable second pass 2026-12-01 (architect):** the draft of 2026-11-28 (Opus) reviewed against
> main `d2900926` and the `plan-0033` branch; this file is the result. Changed: the
> fly-through flag is `--source`, not `--scene`; the ruins are site functions on a region
> lattice, not an ADR-0066 placement list (a list cannot cover an unbounded world, ADR-0091's
> own finding); the authoring preview (the backlog's entry of 2026-11-29) is taken into Phase
> 1; what Phases 1 and 2 need from Plan 0033 (nothing); Phase 4's share bar is an oracle;
> Phase 5 follows Plan 0116's line; the generation arithmetic.
> **Created:** 2026-11-28
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), the target look
> **Related ADRs:** [ADR-0090](../../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md),
> [ADR-0028](../../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)
> (the source's coarse path for the far field),
> [ADR-0091](../../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)
> (the scatter the vegetation rides),
> [ADR-0072](../../adrs/0072-designer-authoring-is-a-layered-text-stack-text-files-a-separate-compiler-an-optional-editor.md)
> (authoring as text; the preview is its reading side)
> **Source:** the owner, 2026-11-28: "for what game provides, I think we can include small demo
> here in this repo, so it would be able to showcase engine capabilities, and we keep all in
> one place. just something generic but beautiful"; the target look
> (`docs/references/local/wbk-voxel-2026/`); [the terrain and vegetation reading](../../references/procedural-terrain-and-vegetation.md)
> ("Regions on a jittered lattice", the pattern the sites use); the backlog's "Authoring
> previews" (owner, 2026-11-29), taken here.
> **Starts after:** **Phases 1 and 2 need nothing from Plan 0033 and may start now** on the
> world lane: they implement `WorldSource::chunk`, which is on main; the `plan-0033` branch
> adds `coarse_chunk` with a default (`ClipFill::Unsupported`), so the crate compiles against
> either tree. **Phase 3 needs Plan 0033's world half on main** (brief 1a's `coarse_chunk`,
> `ClipCoord`, `ClipFill`, `MipRule`; brief 2a's census bar as the pattern), which sits
> unmerged on `plan-0033` behind the parked Plan 0081 (its render half's "after 0081
> merges"). The owner's call (question 1 below): merge that world half into main on its own,
> or wait. Each later phase names the plan it waits for. It is the scene every target-look
> window flies.
>
> **Amended 2026-12-03 (Plan 0125 names):** `Neighbourhood` is `decorate::Neighborhood`.

## TL;DR

A new library crate `apps/ruins` (crate `ruins`) holds the "game's side" of the target look
with no gameplay: a seeded canyon terrain with terraced cliffs and a lake, procedural ruins
(blocks, towers and walls with window grids, recesses and arches, partly collapsed) on the
canyon floors and ledges, the overgrowth rules for Plan 0113's pass (moss on tops, spills
over lips, stains under ledges), the vegetation layers for Plan 0116's scatter and the vines
for Plan 0113's anchors (Plan 0115's shapes), named camera shots and a tester path. Every
value is a pure integer function of the seed and the voxel coordinate; non-local things (the
lake's level, a ruin's footprint) are decided per site on a 256 m region lattice from a hash
of the seed and the site, so the world is unbounded without any list. The fly-through opens
it as `--source ruins` and the tester as its fifth scene. Nothing under `crates/` names it.
The first thing seen is the canyon on paper: a height image and a slice at the lake's level
from the preview example, then the canyon and its lake in the fly-through from a named shot.

## Context & problem

- The target look needs a scene that has its shapes: cliffs, ledges, water, built forms. The
  testbed's scenes (cave, showcase hall, castle, outdoor hills) have none of canyons, lake and
  ruins together, and every look plan from 0112 on needs one place to be judged.
- The rules of overgrowth and the content are the consumer's (CLAUDE.md: the engine knows no
  gameplay). The owner wants them in this repo, generic and beautiful.
- Terrain today is tuned by flying it. A headless picture of a source (height, slope, a slice)
  shortens every iteration of this plan's shapes and serves the castle rebuild later.
- Touches `docs/nfr.md` sections 3 and 5 (a denser world: mixed bricks, generation time) and
  section 2 through every look plan read in it.

## Decision

The demo is a library crate under `apps/`, depended on by the fly-through and the tester,
every value a pure integer function of the seed and the voxel coordinate (as the showcase
is), with direct `halo` and `coarse_halo` support for Plan 0113 and a `coarse_chunk` for Plan
0033. **Sites, not lists:** the lake and each ruin are sites on a 256 m (2560-voxel) region
lattice; a site's parameters (kind, footprint, height, collapse seed) are `hash3(seed, site)`,
and a chunk recomputes the sites whose influence box reaches it (at most the 3 x 3 regions
around its own), then evaluates each site's integer rules per voxel (a block is a box test, a
window grid a modulus, an arch a circle test, the collapse a hashed threshold). No prefab is
built and no placement list exists, so the world is unbounded and pull-safe. `StampedSource`
(ADR-0066) is kept for hand-made `.vox` ruins a consumer may add; this plan places none. We
rejected (question 5, answered) **a module inside the fly-through** beside `showcase` (fewest
moving parts, but the testbed grows again and a later standalone demo or the web demo could
not reuse the world without the testbed), and **a standalone demo binary now** (its own loop
and UI before the look settles; it stays a followup on top of the crate). We rejected **ruins
as prefabs stamped by `StampedSource`** (a 30 m block is 300 voxels an axis; a list of
placements is bounded, and a per-site prefab cache would need a lock across generation,
against the threading rules).

## Implementation phases

### Phase 1: The canyon on paper, then the lake in the fly-through (walking skeleton)
- **Owner skill:** dev
- **What:** the crate; a canyon source (a heightfield of `ValueNoise` octaves, terraced into
  cliffs by a quantised height with a riser of at least 3 m, carved by a winding channel
  where a low-frequency noise crosses zero), a lake at each lake site's level filled with the
  testbed's water row (translucent; Plan 0034's liquid row replaces it when it lands), rows
  for stone, sand, moss, stain, foliage and water in a material table file; the **preview
  example** `cargo run -p ruins --example preview -- --seed N --region X,Y,W,H --out DIR`,
  which writes three PNGs with the workspace's `png`: height (grey by z), slope (grey by the
  height difference to the `+x` and `+y` neighbours) and a material slice at a given `z`
  (one colour per row from the table file); `--source ruins` in the fly-through with three
  named shots, and `--shot` widened from the showcase to any source that has shots (today it
  refuses outside the showcase, `cli/parse.rs`); the direct `halo`.
- **Files touched:** new `apps/ruins/` (`Cargo.toml`, `src/lib.rs`, `src/canyon.rs`,
  `src/preview.rs`, `examples/preview.rs`, `assets/materials.txt` in the grammar of
  `apps/flythrough/assets/materials.txt`, `tests/canyon.rs`), the workspace `Cargo.toml`
  (members and default-members), `apps/flythrough/src/scene.rs`,
  `apps/flythrough/src/cli/parse.rs`, `apps/flythrough/src/cli/mod.rs`, `docs/flythrough.md`,
  `docs/development.md`.
- **Done when:**
  1. `the_canyon_is_the_same_in_any_order` (CPU, about 2 s): 4 x 4 x 2 chunks generated
     ascending, descending and on 4 threads give equal per-chunk `voxel_hash`es, and a fixed
     vector of 8 chunk hashes at seed 1 matches on both CI arms (as
     `apps/flythrough/tests/determinism.rs`'s `outdoor_vector` does for the hills).
  2. `the_lake_fills_to_its_level` (CPU, under 1 s): at seed 1, in the column at the first
     lake site's centre, every voxel from the bed up to the site's level is water and the one
     above is air; and no water voxel exists anywhere in a 4 x 4 x 2 chunk extent above that
     level (the lake is flat).
  3. `a_terrace_riser_is_at_least_the_minimum` (CPU, under 1 s): over 256 x 256 columns at
     seed 1, every pair of 4-neighbour columns differs in height by 0 or by at least the
     riser constant (30 voxels), never in between: the terracing is exact.
  4. `the_preview_draws_the_source` (CPU, under 2 s): the height PNG's pixel at the lake
     centre equals the lake level's grey and the slice PNG's pixel there is the water row's
     colour; the slope PNG is 0 on the lake and the riser's value at a cliff.
  5. The fly-through opens `--source ruins --shot lake` and shows `ruins` in the banner.

### Phase 2: The ruins
- **Owner skill:** dev
- **What:** ruin sites (blocks of 4 to 30 m, towers, wall runs; facades with window grids,
  recesses, ledges and arches; a collapse mask that removes a seeded share from the top), each
  evaluated per voxel from the site's hashed parameters, placed on canyon floors and ledges,
  never where the water at the footprint is deeper than `MAX_WADE` (10 voxels); the terrain
  under a footprint is flattened to the site's base by the same rule.
- **Files touched:** `apps/ruins/src/ruins.rs`, `apps/ruins/src/sites.rs`,
  `apps/ruins/src/lib.rs`, `apps/ruins/tests/ruins.rs`.
- **Done when:**
  1. `no_ruin_voxel_floats` (CPU, about 3 s): over a 4 x 4 x 4 chunk extent at seed 1 holding
     at least two ruin sites, `svet_world::support::find_unsupported` anchored at the ground
     returns zero ruin voxels.
  2. `no_ruin_stands_in_deep_water` (CPU, under 1 s): every ruin voxel's column has water
     depth at most `MAX_WADE` at the site's base.
  3. The order test and the vector of Phase 1 hold with the ruins (the vector re-pinned once,
     disclosed in the log).
  4. A reading: generation time per chunk and mixed-brick share against Phase 1's.

### Phase 3: The far path (after Plan 0033's world half is on main)
- **Owner skill:** dev
- **What:** `coarse_chunk` and `coarse_halo` for the canyon and the ruins: a column-height
  bound answers `Uniform(air)` above the highest surface and `Uniform(stone)` well below the
  lowest, else cells by the centre-sampled rule, the water surface's cells water, and a ruin
  site's cells from the site's rules at the cell's centre (Plan 0033 Phase 2's pattern for
  the hills).
- **Files touched:** `apps/ruins/src/canyon.rs`, `apps/ruins/src/ruins.rs`,
  `apps/ruins/tests/far_field.rs` (new).
- **Done when:** `coarse_cells_sit_within_a_cell_of_the_downsample` (CPU, about 5 s over a
  4 x 4 x 2 region of level-1 clip chunks, 256 full chunks generated), the bar of Plan 0033
  Phase 2 pointed at this source: every cell where the coarse path and the `Half` downsample
  differ lies within one cell of a solid-air change of the downsample, at the lake, a cliff
  and a ruin; the test prints the share of exposed cells whose material differs.
  *Amended 2026-12-01 (owner, option 1):* cells whose test column lies in a structure's
  flattened margin (`FLAT_MARGIN`) are exempt from the level-1 bar, as Plan 0033's bar exempts
  the caverns. The 2-voxel trench between a higher terrace and a ruin wall is a sub-cell
  feature no centre-sampled rule can match (225 of 10,837 differing cells, all in it). The test
  counts and prints the exempt cells, and every other cell still meets the bar. Phase 7's
  window looks at the trench up close: feature or artifact.

### Phase 4: The overgrowth rules (after Plan 0113 Phase 3 merges)
- **Owner skill:** dev
- **What:** pass 1: stone and sand with sky above become moss where a `ValueNoise` over 8 m
  cells is above a threshold; air over a mossed lip becomes a 1 to 3 voxel spill. Pass 2:
  stone faces under moss within a seeded 3 to 10 voxels become stain. Anchors for small
  foliage tufts on moss (Plan 0115's `blob` at radii up to 3). The coarse answer comes with
  Plan 0113 Phase 4 for free; this phase implements `coarse_halo` directly.
- **Files touched:** new `apps/ruins/src/overgrowth.rs`, `apps/ruins/tests/overgrowth.rs`.
- **Done when:** `decorate::order_check` on the decorated source over 4 x 4 x 2 chunks is
  `Ok`; `the_moss_follows_the_field` (CPU, about 2 s): over the open stone tops of that
  extent at seed 1, the set of mossed tops equals the set of tops whose field sample is above
  the threshold (an oracle over the same field, exact, not a nominal share); readings of
  generation time and mirror bytes with the pass on and off (Plan 0113 Phase 5's).
  *Amended 2026-12-01 (orchestrator, from Plan 0113's close review):* two more bars.
  (a) `the_rules_answer_every_far_level` (CPU): the decorated source's `coarse_chunk` runs at
  every level the far field uses, over the same extent, without a panic; a rule reads offsets
  only within `Neighborhood::cells(REACH)`, since the reach shrinks to one cell at level 4
  and up and a raw read past it panics on a stream worker. (b) `RuinsSource` implements
  `halo` and `coarse_halo` directly (the default generates 27 chunks a chunk); the pass-on
  generation time per chunk is at most 2.5x pass-off, read on the canyon.

### Phase 5: The vegetation (after Plan 0115 Phase 2 and Plan 0116 Phase 1)
- **Owner skill:** dev
- **What:** the free-standing forms through Plan 0116's scatter: a `PlantSurface` over the
  canyon's floors and mossed ledges with layers for clumps (Plan 0115's `blob` prefabs) and
  flower patches (its `sprinkle` prefabs); the attached forms through Plan 0113's anchors:
  short vines (Plan 0115's `strand`, up to the reach) under lips and arches.
- **Files touched:** `apps/ruins/src/overgrowth.rs`, `apps/ruins/src/vegetation.rs`,
  `apps/ruins/tests/vegetation.rs`.
- **Done when:** the order test holds; `every_vine_hangs_from_a_lip` (CPU, about 2 s): every
  strand's top voxel is adjacent to a voxel where `lip` holds, zero exceptions;
  `no_clump_or_patch_floats`: every placed prefab's lowest voxels rest on stone, sand or moss
  (Plan 0116's ground rule), zero exceptions; a reading of the counts per layer over the
  extent.

### Phase 6: The tester scene and the shots
- **Owner skill:** dev
- **What:** the tester's fifth scene (`Scene::Ruins` in `apps/flythrough/src/path.rs`'s
  enum, which the tester's menu cycles) with a computed camera path (canyon flight, lake, a
  facade close-up); five named shots; a README image row in `docs/images/shots.json` if the
  owner picks it in Phase 7.
- **Files touched:** `apps/flythrough/src/path.rs`, `apps/tester/src/menu.rs`,
  `apps/tester/tests/run.rs`, `apps/ruins/src/lib.rs` (shots).
- **Done when:** `each_choice_gives_its_exact_flag_list` and
  `the_flythrough_accepts_every_choice` (`apps/tester/tests/run.rs`, existing) cover the
  `ruins` scene, and the scene's path runs headless in the tester's benchmark mode.

### Phase 7: The owner's window
- **Owner skill:** human
- **What:** the owner flies the ruins at Floor and at Rich and judges the content (scale,
  density of ruins and overgrowth, colours); the look features are each plan's own windows.
- **Done when:** the picks (seeds, densities, the material colours) are in the readings log.
- *Amended 2026-12-01 (owner):* Phase 4's bar (b) ratio is replaced by a recorded reading:
  overgrown generation 18.5x plain a chunk (25 ms against 1.35 ms; the rules' reach makes a
  23-voxel halo margin, 5.08x the chunk's voxels) and 307 s to idle against 22 s, at load. The
  rules stay as designed until the owner sees them. This window adds one question: does the
  world fill in fast enough around the camera with the overgrowth on? If the look holds and
  the fill is slow, Phase 8 shortens the stain (3 to 6) and the tufts (margin about 17) and
  re-reads; the decoration pass's own speed is a backlog item.

### Phase 8: The picks as defaults and vectors
- **Owner skill:** dev
- **What:** the picks as the crate's defaults; the fixed vectors re-blessed; a golden of the
  `lake` shot at Floor on lavapipe (SSIM floor 0.98).
- **Files touched:** `apps/ruins/src/*`, `apps/flythrough/tests/gpu_ruins.rs` (new).
- **Done when:** the vectors pass on both CI arms; the golden passes (`gpu_ruins`, 21.8 s on
  lavapipe, loaded: over the 10 s line, so `#[ignore = "sole: ..."]`, the demo's only image
  test).

## Budgets

| `nfr.md` figure | projection (a guess) | how the close measures it |
|---|---|---|
| Section 5, generation per chunk | the cave reads 1.03e8 to 1.25e8 voxels/s/thread, 2.1 to 2.5 ms a 64³ chunk; the canyon about the hills' (a heightfield: one noise column per 64 voxels of a brick column); ruins and overgrowth up to 3x it, about 7 ms | Phases 2 and 4 readings, RTX host |
| Section 3, mirror and RAM | the densest scene we have; read, not projected | Phase 4 reading |
| Section 2, frame, per profile | the scene each look plan reads; its own frame read at Floor (RTX, RENOIR at Portable) and Rich (RTX) | Phase 8 |

## Risks & open questions

- **Generation time** on the stream workers may be the scene's limit before the frame is; the
  readings in Phases 2 and 4 come first, and the sites' per-voxel rules are kept to box,
  modulus and circle tests so a chunk under a ruin stays cheap.
- **Beauty is a judgement:** Phase 7 can send content back; the phases keep seeds and
  densities as constants for that, and the preview is where a new shape is read first.
- **Owner question 1: Plan 0033's world half.** Phase 3 needs brief 1a's trait on main.
  Options: (a) merge `plan-0033`'s world briefs (1a, 2a to 2c, 3, 5) into main on their own,
  ahead of the render half, once their lane's log says they are green (**recommended**: the
  world half is headless and judged by CPU bars, and Plans 0113 Phase 4 and 0116 Phase 5 wait
  on the same trait); (b) wait for 0033's render half, which waits on Plan 0081's successor.
- **Owner question 2: the authoring preview** is taken into Phase 1 here (**recommended**: the
  `png` dependency exists, the terrain is tuned by it from the first phase, and the castle
  rebuild reuses `preview.rs` by calling it from a fly-through example). The alternative is
  to leave it in the backlog and tune by flying.

## What this plan does NOT do

- No gameplay, no entities with behaviour, no audio design.
- No standalone demo binary (a followup on the crate) and no web demo (a separate app, owner
  2026-10-21).
- No engine mechanism: every mechanism it uses is another plan's.
- No erosion filter and no gradient noise (the reading's gaps 2 and 3): the canyon uses
  `ValueNoise`; a terrain plan after the window if the cliffs read as lattice.
- No node graph for the terrain rules (the backlog's entry of 2026-11-29).

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the
readings log. The dated amendments inside Phases 3, 4 and 7 predate this rule.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-08 | orchestrator, on the recommendation | 8 | The lake golden stays one `sole` test at 21.8 s (its 1,800 chunks' generation is 8.2 s of it), not about 6 s in the gate. |
| 2026-12-08 | orchestrator, on the recommendation | close | `cargo deny`'s RUSTSEC-2026-0649 (`serde_json` 1.0.154, `Cargo.lock` as on main) is main's own chore, not this plan's. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to `docs/plans/logs/0114.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the canyon on paper, then the lake | dev | done; deviations in Notes; readings in [the log](../logs/0114.md) | 16b696bb |
| 2: the ruins | dev | done; deviations in Notes; readings in [the log](../logs/0114.md) | 09bb2bb7 |
| 3: the far path | dev | done; deviations in Notes; readings in [the log](../logs/0114.md) | 888f5a68 (wip), bad143ec |
| 4: the overgrowth rules | dev | done but for the 2.5x generation bar (unmet, Notes); readings in [the log](../logs/0114.md); the owed residency read 2026-12-08 | 5608f56b (wip), 98e4ea6b, 97202f27 (residency) |
| 5: the vegetation | dev | done; deviations in Notes; readings in [the log](../logs/0114.md) | ff959317 |
| 6: the tester scene and the shots | dev | done; deviations in Notes; readings in [the log](../logs/0114.md) | 3e71b51d (wip), 654f7352 |
| 7: the owner's window | human | done (2026-12-08, window 0114): the picks as they are; the ruins tour path slowed 1.5x on the owner's note; readings in [the log](../logs/0114.md) | dce2eb60 |
| 8: the picks as defaults and vectors | dev | done; deviations in Notes; readings in [the log](../logs/0114.md) | 816029e7 |

### Notes

- Phase 1: the plan's Plan-0033 names are the tree's (`WorldSource::coarse_chunk`, `ClipCoord`,
  `ClipFill`, `MipRule` on main since ca8842d0); Phase 1 uses none of them.
- Phase 1: the direct `halo` is not implemented: `WorldSource::halo` does not exist yet (Plan
  0113 adds it, after this plan's Phases 1 and 2). Owed when 0113 lands.
- Phase 1: files outside `Files touched`, needed for `--source ruins`: `apps/flythrough/Cargo.toml`
  (the `ruins` dependency), `src/setup.rs` (the world, the camera, the table), `src/materials.rs`
  (no material watch under the ruins), `src/cli/flags.rs` (`--shot` resolved after the source),
  `src/cli/outdoor.rs` (`SOURCES`, the `--source` row), `src/cli/tests.rs`, `src/run/loading.rs`,
  `src/run/still.rs`, `src/run/switch.rs` (the switch test's list). `Cargo.lock` gains the crate.
- Phase 1: the lake sites live in `canyon.rs` (a lake's disc and berm stay inside its own
  256 m region, so a column reads its own region's site only); `sites.rs` waits for Phase 2.
- Phase 1: the ruins' rows come from `apps/ruins/assets/materials.txt`, appended after the
  cave's four rows in the fly-through and found by name (`ruins::Rows::from_table`); the
  fly-through's material reload is off under the ruins. Water is the crate's own translucent
  row: the testbed has no water row.
- Phase 1: the preview takes `--z` (default: the first lake's level) beside the plan's flags.
- Phase 1: `scripts/test-changed.mjs` selects the whole workspace on a root `Cargo.toml`
  change; the quick tier ran as `-p ruins -p flythrough -p svet-tester` instead.
- Phase 1: `scripts/check-determinism.mjs` reports one finding at the base, not this lane's:
  `crates/svet-world/src/clip.rs:314` (an unmarked `thread::scope`).
- Phase 2: a region's ruin site is a cluster of up to 8 structures around a jittered centre;
  each structure's flattened rectangle stays inside its own region, so a column consults its
  own region's site alone (not the 3 x 3 regions around it).
- Phase 2: "at least two ruin sites" in a 4 x 4 x 4 chunk extent is read as two structures:
  the 256 m lattice puts at most one site in 25.6 m. `no_ruin_voxel_floats` takes the first
  4 x 4 chunk window (rings 0 to 4) holding two whole structures and cutting none, anchors the
  bottom cell layer, and adds a voxel-level flood over each held structure beside the
  brick-level `find_unsupported`.
- Phase 2: the Phase 1 vector held unchanged (none of its 8 chunks meets a structure), so it
  was not re-pinned; `the_ruins_vector_holds` (`tests/ruins.rs`) pins 8 chunks that meet a
  structure.
- Phase 2: files outside `Files touched`: `src/preview.rs` (draws the ruins: height is the
  top non-air voxel, the slice includes the ruins' stone). `RuinsSource` gains a `ruins` flag
  (on in `new`; off gives the bare canyon, used by the generation reading).
- Phase 2: the ruins are the `stone` row; no ruin row was added to `assets/materials.txt`.
- Phase 3: `coarse_chunk` and `coarse_halo` live in `src/lib.rs` (outside `Files touched`:
  `RuinsSource`'s trait impl is there); `canyon.rs` gains `Column::coarse`, `ruins.rs`
  `MAX_HEIGHT`. A second test, `the_coarse_halo_is_the_coarse_path`, checks the direct
  halo against the trait default.
- Phase 3: as first written, the bar failed at level 1 on 225 cells, all in a structure's
  flattened margin (888f5a68, wip); the owner's exemption (3ee1a04c) is in the test, which
  counts and prints the exempt cells.
- Phase 4: **unmet:** amendment (b)'s bar, pass-on generation at most 2.5x pass-off per chunk
  on the canyon: read 18.5x (24.6 to 26.6 against 1.3 to 1.4 ms, loaded); residency to idle
  306.6 against 21.7 s.
- Phase 4: Plan 0115's `blob` is not in this tree; the anchors place the crate's own tufts
  (`overgrowth::tufts`: half ellipsoids of radius 1 to 3 in the foliage row).
- Phase 4: the field's cell is 64 voxels (6.4 m), the power of two nearest the plan's 8 m
  (`ValueNoise` cells are powers of two). The tufts sit with their footprint's minimum
  corner over the anchoring top, unrotated.
- Phase 4: files outside `Files touched`: `apps/ruins/src/lib.rs` (`RuinsSource::halo`, the
  `overgrowth` module and its re-exports, `far_columns_at`), the workspace `Cargo.toml`
  (`[profile.dev.package.ruins] opt-level = 2`: the decoration pass is monomorphised in the
  crate naming the rules, about 0.25 s a decorated chunk unoptimized).
- Phase 4: `coarse_halo` was already direct (Phase 3); this phase adds no coarse code. Added
  tests beside the plan's: `the_direct_halo_is_the_default` and the order test's witness
  counts.

- Phase 4: the owed residency (Plan 0121's leftover) is `decor_cost residency --scene canyon
  [--overgrown]` (97202f27); `apps/flythrough/examples/decor_cost.rs` is outside `Files touched`.
- Phase 5: the vines are pass 2's anchors (`Stain::anchors`, in `overgrowth.rs`), the strands
  `VINE_MIN` 3 to `VINE_MAX` 10 (pass 2's reach) long, one hanging point in 8. A vine hangs
  from a rock or moss lip across a side face (the face's top one, the hills' rule) or from a
  rock or moss ceiling over its top (an arch, a lintel, an overhang).
  `every_vine_hangs_from_a_lip` reads `lip` toward the top across the four sides and from
  above; the strands come from the rule's own `anchors` over pass 1's output, and each one's
  voxels are checked in the world.
- Phase 5: one prefab table serves both passes, so the strands (up to 7 x 7 x 10) grow pass 1's
  anchor reach too. The inner box goes from 78 x 78 x 84 to 84 x 84 x 91 voxels (1.26x), and
  pass 2's input from 66 x 66 x 74 to 77 x 77 x 84. `the_overgrowth_is_the_same_in_any_order`
  pins both boxes, so those assertions move to the new ones. `Stain` is no longer `Copy`.
- Phase 5: the free-standing growth is `vegetation.rs` (`vegetated`, `Vegetated`): a
  `PlantedSource` over `RuinsSource` under the overgrowth, so moss, tufts and vines read the
  plants as solid. Two layers: clumps (3 `blob`s, foliage) and flower patches (2 `sprinkle`s).
  The patches use a new `flower` row, appended to `assets/materials.txt` and `ROW_NAMES`
  (outside `Files touched`; earlier rows keep their ids). A candidate stands where the moss
  field grows on a dry top. It sits on the highest top under its layer's footprint. Footprints
  over water, or with tops that differ by more than `MAX_SEAT` (6), plant nothing. Clumps take
  a 2-layer footing; patches rest. Plan 0115's hills items are not reused (different rows).
- Phase 5: `RuinsSource` answers `WorldSource::column` directly (`lib.rs`), for the fill under
  plants; `the_direct_column_is_the_chunk` checks it. `no_clump_or_patch_floats` judges the
  plants inside the extent: each one's fill columns, down through its own material, to
  stone, a bed's rock row, sand or moss.
- Phase 5: the surface keeps its last region's site in a `thread_local` (as `canyon.rs` keeps
  its basin). A site is a pure function of the region, so this only saves rebuilding it.
- Phase 5: the fly-through still streams the bare `RuinsSource`, as Phases 1 to 4 left it.
- Phase 6: owner question "overgrowth in the fly-through", taken on the recommendation
  (orchestrator, 2026-12-08): `--source ruins` always streams the full demo world
  (`ruins::vegetated`: planted, then overgrown); no new flag (the fly-through's flag cap is
  full).
- Phase 6: under `--path`, the ruins' spawn is the path's first key (`setup.rs`, outside
  `Files touched`).
- Phase 6: the two new shots are `facade` and `cliff` (placements in the readings log).
- Phase 6: files outside `Files touched`: `apps/flythrough/src/cli/parse.rs`, `flags.rs` and
  `mod.rs` (`--shot`'s and `--path`'s names), `docs/flythrough.md`, `dist/README-TESTER.txt`,
  `tests/path.rs` (`the_ruins_path_flies_in_air`), `tests/gpu_path.rs` (a soak-marked report
  run), `apps/ruins/tests/vegetation.rs` (`every_shot_stands_in_air`). `apps/tester/src/menu.rs`
  needed no change: it cycles `Scene::ALL`.
- Phase 7: the picks are as they were (seed 1, densities and colours unchanged): "fine" on
  every run judged; run 6 (`cliff`) skipped, no verdict.
- Phase 7: on "pace can be slower", every key time of the `RUINS` path is 1.5x (74 to 111 s).
  The 60 to 75 s length test is back to the outdoor path alone. Owner question "no length
  bar for the ruins path", taken on the recommendation (orchestrator, 2026-12-08): none.
- Phase 7: "flying outruns" (run 8) is a backlog line, "Fast flight outruns generation".
- Phase 8: the picks needed no code change; the Phase 1 and 2 vectors were not re-pinned.
  Added: `the_demo_vector_holds` (`apps/ruins/tests/vegetation.rs`), 8 chunk hashes of the
  vegetated demo at the picks.
- Phase 8: `ruins_lake_golden` reads 21.8 s on lavapipe (loaded), not the plan's "about 6 s":
  over the 10 s line, so `sole`-marked. Its world is a fixed 1,800-chunk extent of
  `ruins::vegetated` (no far field) under the fly-through's Floor settings and sky; the
  outdoor auto exposure made instant.
- Phase 8: the vectors are read on Linux only. The Budgets row "Section 2, frame, per
  profile" is not taken in the lane (lane rule 7: the tip batch).

### Close triggers

- **What shipped:** feature. **Public API changed:** nothing under `crates/`; the new crate
  `ruins` (`apps/ruins`), the fly-through's `--source ruins`, the ruins' `--shot` and `--path`
  names, `Scene::Ruins`.
- **Budget readings:** section 5 generation (Phases 2 and 4) and section 3 residency (Phase 4)
  in the readings log, RTX host, loaded; Phase 4's 2.5x bar unmet (18.5x). Section 2 frame
  per profile: not read in the lane.
- **Gate at the tip (816029e7 and this commit, Linux, loaded):** `cargo build` 0;
  `cargo nextest run --workspace --profile quick` 1580 passed, 54 skipped, 136.4 s; the gpu
  tier (`test-changed --profile gpu --since main` selects `--workspace`) in four parts under
  the perf lock, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`: 86 + 70 + 50 + 180 = 386 passed, 0
  failed; its sole tests 6 passed (`ruins_lake_golden` 31.5 s); doctests 0 failed;
  workspace clippy (CI's line) 0; fmt 0; `node scripts/ci-cheap.mjs` 20/20 (18/20 before the
  log was cut to the plan-size cap); `cargo deny check` 1: advisories, RUSTSEC-2026-0649
  (`serde_json` 1.0.154), `Cargo.lock` as on main `e219cbe1`.
- **Outstanding `human` phases:** none.

## Followups

- A standalone demo binary on top of the crate, once the look settles.
- The preview as a fly-through example over the castle (`castle.rs`), for the castle rebuild.
- Under `--source ruins` the fly-through applies `outdoor_styles` (the hills' leaf row ids, 8
  to 25) to the ruins' table, where those ids are other rows. Inert at the default
  `--leaf-shadow voxel`; `brick` or `absorb` would style the wrong rows.
