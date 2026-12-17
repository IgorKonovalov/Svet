# 0120: The castle rebuilt under the sun: a Gothic church lit from above through self-lit glass, inside a crusader fortress, stamped on the outdoor hills

> **Status:** done 2026-12-09 (close review: the castle as built on the hills and in the cave, every
> named bar held; minors and the owner-deferred README pictures in the backlog)
> **Created:** 2026-12-01
> **Milestone:** M7: Tooling in [`docs/roadmap.md`](../../roadmap.md) (the testbed's scenes; Plan
> 0042 built the first castle there), judged on M10's look track
> **Related ADRs:** [ADR-0066](../../adrs/0066-a-large-prefab-is-stored-as-bricks-and-its-stamp-is-a-placement-the-world-finishes-as-chunks-arrive.md)
> (prefabs as bricks, a stamp at generation time through `StampedSource`),
> [ADR-0065](../../adrs/0065-materials-are-data-a-table-file-in-the-rig-grammar-and-every-vox-palette-entry-becomes-a-row.md)
> (every palette entry a material row, the table a text file),
> [ADR-0067](../../adrs/0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md)
> (stages from a `.vox`'s layers, Plan 0084),
> [ADR-0090](../../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> rule 1 (a profile never changes the world: the castle is the same voxels under every
> profile). No new ADR: the one engine-side alternative (coloured light through glass) is not
> taken, and the content choices below are the owner's brief.
> **Source:** the backlog's "The castle: a Gothic church lit from above, and a crusader
> fortress" (owner, 2026-11-29) and its orchestrator recommendations; the owner's "castle 2,
> maybe its better under sunlight" (the backlog's "The README's images after the unattended
> close"); the backlog's "Plan 0090 owes a stamp scene (a freshly placed castle under the sky)".
> **Starts after:** Plan 0114's Phases 1 and 2 (done on `plan-0114`) merge into main, on the
> world lane; it needs none of their code, but `apps/ruins` set the shape this plan's crate
> follows and its preview is reused. It shares `apps/flythrough/src/setup.rs`, `cli/*` and
> `scene.rs` with Plan 0114's later phases, so the two lanes serialise on those files (0114
> Phases 3 to 5 are headless and touch `apps/ruins` mostly). It does not wait for Plan 0119
> (bloom): the windows run with bloom if 0119 has merged.
> **Interview skipped** (the owner asked for the plan). The guesses, in one line: the castle
> stands on the hills first (the ruins world as a landmark is owner question 1), the cave's
> castle stays as it is, the fortress's footprint is 120 x 120 m around the church, and the
> stained glass is self-lit (an emissive row) because coloured transmission is engine work the
> backlog keeps.

## TL;DR

The castle generator leaves the fly-through for a library crate `apps/castle` (no gameplay;
the testbed depends on it as it does on `apps/ruins`), grows from 8 palette slots to about 22
rows in its own material file, and is rebuilt to the owner's brief: a Gothic church (a
three-storey nave with aisles, a transept under a lantern tower, an apse with an ambulatory,
lierne vaults, flying buttresses) lit from above through self-lit stained glass in several
hues, a gold-ground mosaic in the apse and a Cosmatesque floor, inside a crusader fortress
(concentric walls on a talus, round towers with machicolations, a bent entrance ramp, ablaq
bands, flat roof terraces, a great hall with a loggia, cisterns, palms and mashrabiya). It
stands **on the outdoor hills under the sun**: `--castle` and `--vox` are honoured on
`--source outdoor` through the same `StampedSource` seam the cave uses, over a plinth that
meets the hill. Every voxel stays a pure integer function of its coordinate, so the `.vox`,
the prefabs and the world are bit-identical on every thread count and both CI arms. The first
thing seen: `--source outdoor --castle --time 12:00 --castle-shot nave`, the nave under its
vault with the noon sun through the lantern, and in a test the castle's gate threshold
standing on stone at the hill's height with air above it. The cave's `--castle` gets the new
church inside today's fortress; the crusader fortress is the hills' only (the hall is too
small for it).

## Context & problem

- The castle (`apps/flythrough/src/castle.rs`, 993 lines, 8 slots, one blue glass) is stamped
  in a cave hall, so no daylight reaches it, and the owner's note on the README's `castle`
  image was "castle 2, maybe its better under sunlight". `--vox` is ignored on `--source
  outdoor` (`setup::outdoor_world` streams the bare hills), so nothing hand-made can stand
  under the sun today.
- The owner's brief (the backlog, 2026-11-29): the church "lighted up with a lot of lights
  that are coming from the top, with beautiful mosaics and stained glass", in the Gothic
  manner; "for the rest of castle just use all imagination and inspiration from crusades
  castle on middle east".
- `castle.rs` is at 993 of 1200 lines and the brief triples its parts; the file must split
  anyway, and a crate beside `apps/ruins` lets the ruins demo place the castle later without
  depending on the testbed.
- The stamp-under-the-sky class of flicker (Plan 0083's session 83b: a castle placed from the
  belt on the hills at noon, "castle flickers badly", queue depth 10 751) has no scene in the
  pop counter's table; Plan 0090 owes an architect amendment for one. This plan makes that
  scene a flag set.
- Touches `docs/nfr.md` section 3 (the castle's prefab bytes, 45 MB today), section 5 (the
  stamp's cost per generated chunk), section 7 (the castle's build at start-up: the first frame
  reads 1087 to 2638 ms with the castle today; the test-build cost of the tests that build it,
  21.6 to 26.4 s each; `castle_vector` at 17.9 to 18.7 s in the gate) and section 2 (the
  frame on the castle scene per profile, a reading).

## Decision

**Where it stands: the hills, now; the ruins world later, by the owner's call.** The castle
is stamped over `OutdoorSource` by the generic `StampedSource<S>` (ADR-0066), at a site near
`--spawn outside` whose floor is the hill's height at the gate, over a `ClearedSource` box
(air above the floor, `structures::source`'s mechanism) and a stone plinth the `.vox` writes
below the floor; the cave's `--castle` stays as it is. The hills are on main, have the
tester's path, the sun at `--time`, and no file in common with Plan 0114's open phases; the
ruins world's Phases 3 to 8 are in flight and its window (Phase 7) judges content density, so
a landmark there is that window's call (owner question 1), through the same crate, which
exists for that reason. We rejected **the ruins world only** (it waits on 0114's far path and
window, and the sun question is answerable now), **a hall under an open sky in the cave
source** (a hole in the cave's roof is a new source and still no horizon), and **moving
the cave's castle outdoors** (the cave bench, its goldens and the tester's `castle` scene keep
their history).

**The content.** The generator stays a list of parts, each a box and an integer rule, the last
claim winning, built per tile on any thread count (`castle_vox_where` keeps building a view's
tiles only). **The parts list and the box are per site**: the church's parts, at the same
local coordinates, are in both; the cave adds today's fortress in today's 600 x 600 footprint
(the hall is 800 x 800 x 480), the hills add the crusader fortress in a box grown to hold it
(1200 x 1200 x 700 voxels, `w` from -100; tiles of at most 256 an axis follow). Each part carries a **stage** (plinth, walls, towers,
roofs, glass and fittings) and the writer puts each tile's voxels of a stage in a model on a
layer named for it, so Plan 0084's reveal builds the castle stage by stage with no change
there. The stained glass is **self-lit**: rows with `emission` in six hues (medallions,
borders and rose tracery as modulus and circle rules), `translucent` too if the composite
lights a translucent emitter, else opaque (Phase 4 checks and discloses). Coloured sunlight
through the glass onto the floor is engine work with an ADR of its own; the backlog keeps it.
We rejected **palms and trees as scattered prefabs** (Plan 0116's scatter is for the world's
content; the ward's palms are parts, a trunk and a crown rule, so the castle is one `.vox`)
and **a `.vox` authored by hand** (the owner's brief is a generator's, and a hand file cannot
be re-pinned by a test).

## Architecture diagram

```mermaid
flowchart LR
    subgraph apps/castle
        P[parts: box + integer rule + stage] --> T[tiles -> .vox models on stage layers]
        T --> M[palette -> rows of assets/materials.txt]
    end
    subgraph apps/flythrough
        O[OutdoorSource] --> C[ClearedSource: air above the floor]
        C --> S[StampedSource: the castle's prefabs]
        S --> W[Streamer / World]
        T -->|castle_prefabs| S
    end
    subgraph svet-world
        W
    end
```

## Implementation phases

Each phase ships as its own commit. `dev` implements all phases in one session with no review
between phases. The architect reviews once at the end, in a fresh session. Phases 3 to 6 are
**exploration** for the look (readings and stills, no image tests); their CPU tests of
structure and determinism stay with them. Phase 8 writes the goldens against the picks.

### Phase 1: The castle on the hills (walking skeleton)
- **Owner skill:** dev
- **What:** today's castle under the sun. `setup::outdoor_world` wraps `OutdoorSource` as
  the cave's path does: `--castle` stamps `castle_prefabs` over a `ClearedSource` box (the
  castle's box above the floor plus `CLEAR_MARGIN`) at a site whose `ORIGIN` z is
  `hills.height` at the gate's column (the site's x, y a constant near `Spawn::Outside`);
  `--vox` goes through `vox_source` the same way (it is generic over the base already). The
  castle's dungeon tiles gain a **plinth** part: `STONE` everywhere in the footprint below the
  floor that no other part claims, so the castle sits on rock where the hill falls away and
  the dungeon stays carved. `--castle-shot` poses follow the site. `castle_source` takes the
  base source as a type parameter.
- **Files touched:** `apps/flythrough/src/setup.rs` (`outdoor_world`, `castle_source`),
  `apps/flythrough/src/castle.rs` (the plinth part, `ORIGIN` as a function of the site),
  `apps/flythrough/src/cli/parse.rs` and `cli/tests.rs` (`--castle` with `--source outdoor`),
  `apps/flythrough/src/scene.rs`, `apps/flythrough/tests/determinism.rs`,
  `apps/flythrough/tests/castle.rs` (or where `the_castle_stands_in_the_hall_with_its_gate_facing_the_spawn` lives),
  `docs/flythrough.md`, `docs/plans/logs/0120.md`.
- **Done when:**
  1. `the_castle_stands_on_the_hill` (CPU, about 4 s: only the tiles meeting the gate's and
     the nave's chunks are built, `castle_vox_where`): with `--source outdoor --castle` at
     seed 1, the voxel under the gate's threshold is the castle's stone row and the voxel
     above it air; the nave's centre column is air from the floor up to the vault's underside
     (the rule's height there); a column 32 voxels outside the cleared box equals the plain
     hills' column voxel for voxel; and at every column of the footprint
     `hills.height(x, y) >= floor - 100`, so the plinth meets the ground (if not, the site
     constant moves and the log says where).
  2. `castle_outdoor_vector` (`determinism.rs`, CPU, under 10 s: eight chunks meeting the
     gate's tiles): the per-chunk `voxel_hash`es at seed 1 match a pinned vector on both CI
     arms and are equal built on 1 and on 4 threads. `castle_vector` (the cave) holds
     unchanged except for the plinth's dungeon tiles, re-pinned once and disclosed.
  3. `castle_refuses_the_level_the_vault_and_the_room` (`cli/tests.rs`) gains: `--castle
     --source outdoor` parses, and `--vox chapel.vox --source outdoor` parses and the start-up
     line prints the placements (CPU, under 1 s).
  4. A reading in the log: `--source outdoor --castle --time 12:00 --castle-shot nave
     --still-at 300` and `--castle-shot gate`, headless 1920 x 1080 on the RTX, with the first
     frame's ms, the HUD's queue depth at frames 60, 300 and 600 and the frame at which `in
     view` lands (the stamp-under-the-sky class the pop counter owes a scene for); and the same
     stamp done at run time through `--vox castle.vox --vox-op` from `--castle-out`'s file.

### Phase 2: The crate `apps/castle`, the palette, the stages
- **Owner skill:** dev
- **What:** `castle.rs` moves to a library crate `apps/castle` (crate `castle`: `src/lib.rs`,
  `tiles.rs`, `parts.rs`, `palette.rs`, `shots.rs`, `church.rs`, `fortress.rs`; the
  fly-through and the tester depend on it); the palette becomes `assets/materials.txt` in the
  `.rig` grammar with about 22 rows (honey limestone, basalt, ablaq dark, trim, wood, iron,
  six glass hues, gold, mosaic blue and red, floor white, green and red, torch, candle, palm
  trunk and frond, cistern water), appended after the testbed's rows and found by name as
  `ruins::Rows::from_table` does; `castle::material(i)` maps any index; each part carries a
  `Stage`, the writer emits one model per non-empty tile and stage on a layer named for the
  stage; `--castle-out` keeps writing the file; `apps/flythrough/examples/castle_preview.rs`
  draws the castle's height, slope and a slice at the floor through `ruins::preview` over the
  outdoor stamped source (Plan 0114's followup; dropped with a note if `preview` is not
  generic over the source). The parts are unchanged in this phase.
- **Files touched:** new `apps/castle/` (`Cargo.toml`, `src/*`, `assets/materials.txt`,
  `tests/palette.rs`), the workspace `Cargo.toml` (members and default-members),
  `apps/flythrough/Cargo.toml`, `apps/flythrough/src/castle.rs` (removed), `setup.rs`,
  `materials.rs`, `cli/*`, `apps/tester/Cargo.toml`, new
  `apps/flythrough/examples/castle_preview.rs`, `docs/development.md`.
- **Done when:**
  1. `every_index_maps_to_a_row_and_every_row_is_used` (`apps/castle/tests/palette.rs`, CPU,
     under 1 s): every palette index a part can return maps to a row of the file, and every
     row's name is returned by some part (the file lists no dead row; checked over the parts'
     declared index sets, not by building the castle).
  2. `the_stages_partition_the_castle` (CPU, about 6 s over the church's tiles): the sum of
     `index_counts` over the stage layers equals `index_counts` of the whole, and no voxel is
     in two stages.
  3. `castle_vector` and `castle_outdoor_vector` hold unchanged across the move commit (the
     move is byte-identical); the castle's goldens are not re-blessed in this phase.
  4. `svet_assets` reads the written file's layers back by name (an existing scene test
     extended: the layer names are the stage names, in stage order).

### Phase 3: The church (exploration)
- **Owner skill:** dev
- **What:** the Gothic structure as parts: a three-storey nave wall (arcade, triforium,
  clerestory), side aisles under lean-to roofs, a transept with a lantern tower over the
  crossing (an oculus open to the sky), an apse with an ambulatory, clustered piers, lierne
  vaults with bosses over the nave and the aisles, flying buttresses from the aisle walls to
  the clerestory with pinnacles; the box grows (`BOX_HI`, `tiles()`); the church's shots
  (`nave`, `crossing`, `apse`, `aisle`, `exterior`).
- **Files touched:** `apps/castle/src/church.rs`, `parts.rs`, `tiles.rs`, `shots.rs`,
  `apps/castle/tests/church.rs`, `docs/plans/logs/0120.md`.
- **Done when:**
  1. `the_nave_is_clear_to_its_vault` (CPU, about 5 s over the church's tiles): at every
     column of the nave's floor polygon the voxels from the floor to one under the vault
     rule's height are air, and the vault's voxel is a stone or trim row.
  2. `the_elevation_has_three_storeys` (CPU, about 3 s): on the nave wall's plane, the arcade
     band is more than half open (air cells over the band's area), the triforium band between
     a quarter and a half, the clerestory band more than a third, and the three courses between
     the bands are solid; the exact shares are in the test from the rules' constants.
  3. `no_church_voxel_floats` (CPU, `#[ignore = "soak"]`, about 40 s: the whole church
     built): `svet_world::support::find_unsupported` anchored at the plinth returns zero
     church voxels (the flying buttresses, pinnacles and bosses are connected).
  4. `castle_vector` and `castle_outdoor_vector` re-pinned once, disclosed; the test-build
     time of every test that builds the whole castle is in the log.
  5. Readings: the `.vox` bytes, `prefab_bytes` and `dense_prefab_bytes`, the release build of
     the castle on the RTX host at the default workers (against Phase 1's reading of today's),
     and the stills from the five shots at noon.

### Phase 4: Light from above: the stained glass, the lantern, the candles (exploration)
- **Owner skill:** dev
- **What:** the clerestory, apse and rose windows filled by glass rules in six hues (a
  medallion as a circle test, borders by modulus on the window's frame, the rose by angle and
  radius in integers), the glass rows with `emission`; the oculus and the lantern's windows
  open or clear; a few candle emitters at the floor (today's torches move to the fortress);
  whether a `translucent` row with `emission` is lit by the composite is checked first on a
  one-pane rig still, and the rows are opaque emitters if not (disclosed).
- **Files touched:** `apps/castle/src/church.rs`, `assets/materials.txt`,
  `apps/castle/tests/church.rs`, `docs/plans/logs/0120.md`.
- **Done when:**
  1. `every_window_cell_is_glass_or_tracery` (CPU, about 3 s): every cell of every window
     opening (the rules' boxes) is a glass row, trim, or air only in the oculus and the
     lantern.
  2. `the_glass_rows_emit_in_six_hues` (CPU, under 1 s): the six glass rows have `emission`
     above zero and pairwise distinct chromaticities (the hue, by the largest channel's index
     and the ratio of the other two, in integers of 1/256).
  3. Readings: stills from inside the nave at `--time 08:00`, `12:00` and `18:30`, the
     HUD's exposure and queue lines, the frames to `in view` after the start on the RTX, and
     the glass's luminance in the still against Plan 0119's knee if that plan has merged.

### Phase 5: The mosaic and the floor (exploration)
- **Owner skill:** dev
- **What:** a gold-ground mosaic in the apse's conch and walls (gold with a low roughness,
  figures as blue and red fields by seeded integer rules, a tessera grid by modulus), a
  Cosmatesque floor over the nave and the crossing (a quincunx of discs by circle tests,
  guilloche bands as concentric rings, diagonal bands by modulus, in white, green and red).
- **Files touched:** `apps/castle/src/church.rs`, `apps/castle/tests/church.rs`.
- **Done when:** `the_floor_is_one_course_and_patterned` (CPU, about 3 s): the nave's floor
  is exactly one voxel thick over the plinth at every column, every floor voxel is one of the
  three floor rows, and each of the three covers at least 10 % of the floor; `the_apse_is_gold`
  (CPU, under 2 s): over the conch's cells the gold row is the majority; the stills of the
  `apse` and `nave` shots at noon in the log.

### Phase 6: The fortress, on the hills only (exploration)
- **Owner skill:** dev
- **What:** concentric curtain walls on a talus glacis around the church's ward, round towers
  with machicolations and arrow slits, a bent entrance ramp from the hill to the gate (two
  turns, a slope the character controller climbs), ablaq bands of basalt in the limestone,
  flat roof terraces with parapets, a great hall with a loggia, a cistern court, stables, a
  windmill on the wall, palms (a trunk and a crown rule) and mashrabiya screens (a lattice by
  modulus) in the ward; the torches at the gate and the hall; the fortress's shots (`ward`,
  `ramp`, `wall`, `loggia`).
- **Sites:** the `Site` names its parts list and its box. The hills' list is the church and
  the parts above, in the 1200 x 1200 box, its site constant re-scanned for that footprint.
  The cave's list is the church and today's fortress parts, unchanged by this phase, in
  today's 600 x 600 footprint. The church's parts and local coordinates are the same in both.
  The four fortress shots are refused on `--source cave` with an error that names the hills.
- **Files touched:** `apps/castle/src/fortress.rs`, `lib.rs` (the site's list and box),
  `parts.rs`, `tiles.rs`, `shots.rs`, `apps/castle/tests/fortress.rs`,
  `apps/flythrough/tests/castle.rs`, `tests/determinism.rs`, `src/cli/*`, `docs/flythrough.md`.
- **Done when** (bars 1 to 3 on the hills' list):
  1. `the_ramp_is_walked_to_the_ward` (CPU, about 6 s): `svet_sim`'s character controller,
     stepped along the ramp's axis from its foot on the hill to the gate's threshold, reaches
     the ward with every step's rise at most its step height and never falls (the ramp's slope
     rule bounds the riser at one voxel per two along the run).
  2. `the_walls_are_concentric_and_closed` (CPU, about 4 s): every inner-wall voxel's column
     lies inside the outer wall's footprint polygon, and a flood of air cells at the ward's
     floor height inside the outer wall does not reach the box's edge except through the gate
     (one opening).
  3. `no_fortress_voxel_floats` (CPU, `#[ignore = "soak"]`, about 90 s: the hills' whole
     castle): `find_unsupported` anchored at the plinth returns zero castle voxels
     (machicolations and the loggia's overhangs are corbelled to the wall).
  4. `the_cave_castle_fits_the_hall` (`apps/flythrough/tests/castle.rs`, CPU, under 1 s, from
     the constants): the cave site's box lies inside the hall's (`HallSource`) on every axis,
     and no part of the cave's list comes from `fortress.rs`.
  5. `castle_vector` (the cave) holds unchanged across this phase's commit;
     `castle_outdoor_vector` is re-pinned once; `the_castle_stands_on_the_hill` holds over the
     1200 footprint (the site constant moves if not, and the log says where).
  6. `--castle-shot ward --source cave` is an error naming `--source outdoor`, and parses
     with it (`cli/tests.rs`, CPU, under 1 s).
  7. The build and bytes readings of Phase 3 taken again, per site.

### Phase 7: The owner's window
- **Owner skill:** human
- **What:** on Linux, the owner flies `--source outdoor --castle` at `--time 08:00`, `12:00`
  and `18:30`, at Floor and at Rich, with Plan 0119's bloom if merged: the nave looking up,
  the crossing under the lantern, the apse, the aisles, the exterior with the buttresses, the
  ward, the ramp and the walls; and judges the shapes, the glass's hues and brightness, the
  mosaic and floor, the fortress's palette and the castle's settle after the start (the stamp
  under the sky). No camera is held; the orchestrator prepares the runs.
- **Done when:** the picks (rows' colours and emission, shapes to cut or add, the tester and
  README questions below) are in the readings log.

### Phase 8: The picks, the goldens, the tester, the README shot
- **Owner skill:** dev
- **What:** the castle as the window saw it: **no lighting pick**, no row and no part changes
  (owner, 2026-12-08; the window's light findings are engine work, in the backlog). The
  castle's goldens re-blessed (the cave's, which the church changed) and two under the sun; a
  fifth tester scene `castle-sun` (owner question 3: the approach, the gate, the ward); the
  README's `castle` entry re-shot under the sun and fortress entries from a candidates sheet
  the owner picks from (owner question 4; `node scripts/shoot-images.mjs`); the backlog
  entries marked done; the vectors' final pin.
- **Files touched:** `apps/castle/src/*`, `apps/flythrough/tests/gpu_castle_golden.rs` and
  its goldens, `apps/flythrough/src/path.rs`, `apps/tester/src/menu.rs`,
  `apps/tester/tests/run.rs`, `docs/images/shots.json`, `docs/images/castle.webp`, `README.md`
  (the caption), `docs/nfr.md`, `docs/nfr/*.md` (the readings), `docs/backlog.md`.
- **Done when:**
  1. `castle_sun_nave_golden` and `castle_sun_ward_golden` (`gpu_castle_golden`,
     `#[ignore = "soak"]` as `castle_gate_golden` is: each builds the castle, about 30 s cold
     on lavapipe): each differs from its blessed golden by the file's existing bar; the
     cave's goldens re-blessed and listed in the log.
  2. `castle_vector` and `castle_outdoor_vector` pass on both CI arms at the tip; each is
     under 10 s by building only its tiles.
  3. `each_choice_gives_its_exact_flag_list` and `the_flythrough_accepts_every_choice`
     (`apps/tester/tests/run.rs`) cover `castle-sun` beside `castle`.
  4. `node scripts/check-images.mjs` exits 0 with the re-shot entry and the picked ones.
  5. `apps/castle/assets/materials.txt` is unchanged from the window's tree (`git diff`).

## Data shapes

```rust
// illustrative: apps/castle
pub enum Stage { Plinth, Walls, Towers, Roofs, Glass, Fittings }
pub struct Part { lo: [i32; 3], hi: [i32; 3], stage: Stage, rule: Box<dyn Fn(i32, i32, i32) -> Option<u8> + Send + Sync> }
pub enum Fortress { Hall, Crusader }              // the site's parts list beside the church: today's (the cave), Phase 6's (the hills)
pub struct Site { pub origin: [i32; 3], pub fortress: Fortress }  // the world voxel at castle-local (0, 0, 0); z the hill's height at the gate
pub fn castle_source<S: WorldSource>(base: S, site: Site, placements: Vec<(Arc<Prefab>, VoxelCoord, Rot)>) -> StampedSource<ClearedSource<S>>;
```

The hills' box: 1200 x 1200 in `u`, `v` around the church (its low corner is the dev's, the
church's coordinates being the cave's), `w` in `-100..600` (120 x 120 x 70 m); 5 x 5 x 3 = 75
tiles of at most 256 an axis. The cave's box: `u`, `v` in `0..600`, `w` to Phase 3's top. The `.vox` holds one model per non-empty tile and stage. The palette
rows live in `apps/castle/assets/materials.txt`; the fly-through appends them after its own
and the ruins' rows, as Plan 0114 Phase 1 did.

## Budgets

| `nfr.md` figure | today | projection (a guess) | how the close measures it |
|---|---|---|---|
| Section 3, the castle's prefab bytes in RAM | 45 MB (Plan 0083's close) | 100 to 200 MB: 5.6 times the voxel volume, but the ward's air and the plinth's stone are uniform bricks at one word each; a bar of 200 MB on the hills' list (the cave's is read beside it) | Phases 3 and 6, `prefab_bytes` |
| Section 3, the mirror on the castle scene | the tester's castle bench | read at Floor on the RTX and Portable on the RENOIR | Phase 8 |
| Section 5, generation per chunk with the stamp | the cave's castle, not read | the stamp's blit per chunk is bounded by the placements a chunk meets; read | Phase 1 and Phase 6 readings on the RTX host |
| Section 7, the castle's build at start-up (first frame 1087 to 2638 ms with the castle today) | | up to 5.6 times today's release build; a bar of 2 times, else the parts' per-column filter is tightened before Phase 7 | Phases 1, 3 and 6, release on the RTX host |
| Section 7, the gate's 19 min line | `castle_vector` 17.9 to 18.7 s in the gate | each vector test under 10 s by building its tiles only; every whole-castle test a soak mark (three new, about 40 to 90 s each) | the gate at the tip, `test-times.mjs` |
| Section 2, the frame on the castle scene | castle bench p50 4.2 ms on the RTX (Plan 0068) | unchanged class: more faces and six emitter rows, the same voxel size; a reading, Floor and Rich on the RTX, Portable on the RENOIR | Phase 8 |

The emitters are material rows baked by the live queue, not list lights, so `MAX_LIGHTS` (16)
is not touched; the bake's settle on a stamp under the sky is the reading of Phase 1 bar 4.

## Risks & open questions

- **The build cost.** The hills' 1200 x 1200 x 700 voxels is 5.6 times today's volume; the per-tile part
  filter (`tile_model`'s "parts whose box covers each column") keeps empty sky and the ward's
  open ground cheap only if no part's box spans the whole site, so the plinth and the ward's
  ground are split per tile. Phase 1 reads today's build first; a 2x bar holds Phases 3 and 6.
- **A translucent emitter** may not be lit by the composite (`layer` and `transmit_in` carry
  the pane's reflected light and transmittance; emission is read at the hit's record). Phase 4
  checks on a rig; opaque emissive glass is the fallback, and coloured light through glass is
  out of scope.
- **The settle under the sky.** A castle stamped at generation time bakes with the first
  chunks; the owner saw a run-time stamp flicker (83b) before Plan 0086's fix. Phase 1 bar 4
  reads both and gives Plan 0090's owed amendment its flags: `--source outdoor --castle` for
  the generation-time class and `--vox castle.vox --vox-op` for the run-time class.
- **Lane overlap with Plan 0114.** Both edit `setup.rs`, `cli/*` and `scene.rs`; this lane
  starts after 0114's Phases 1 and 2 merge and rebases on each later 0114 merge.
- **Answered (the owner):** 1 (a), 2 (a), 4 (a) on 2026-12-01; **3 (a)** and 4 widened on
  2026-12-08 (Notes): a fifth tester scene `castle-sun`, the `castle` scene and its bench's
  history kept; the README gains fortress pictures.
- **Answered 2026-12-08 (the owner), after the window:** "architecture is great, the only
  problems are lighting", and "i don't think we should address castle by settings, we should
  fix root problem instead and merge as is". The plan closes on the castle as built.
- **Answered 2026-12-08 (the owner), on question 2:** (a) stands, per site. The hall (800 x
  800 x 480) cannot hold the 1200 x 1200 fortress, so the cave's castle is the new church
  inside today's fortress and the crusader fortress is the hills' only (Phase 6).
- **Owner question 1: the ruins world.** (a) **Recommended:** the castle on the hills in this
  plan; a landmark in the ruins world is a phase of the demo's content plan after Plan 0114's
  window (Phase 7), placed through `castle::castle_source` over `RuinsSource` at a fixed site.
  (b) A Phase 9 here that places it now, waiting on 0114 Phase 6's merge.
- **Owner question 2: the cave's castle.** (a) **Recommended:** `--castle` on `--source
  cave` stays and gets the new parts (its goldens re-blessed); since 2026-12-08, the church
  only. (b) The cave's castle is
  removed and `--castle` implies `--source outdoor`.
- **Owner question 3: the tester's scene.** (a) **Recommended:** a fifth scene `castle-sun`
  (`--source outdoor --castle --time 12:00`) beside `castle`, so the castle bench keeps its
  history (Plan 0114's ruins scene becomes the sixth). (b) The `castle` scene moves outdoors.
- **Owner question 4: the README's `castle` image.** (a) **Recommended:** re-shot under the
  sun from the nave (his note). (b) Kept as it is; a second row for the sun.

## What this plan does NOT do

- No gameplay, no entities, no audio in the castle; nothing under `crates/` changes. If Phase
  4 finds the composite needs a change for a translucent emitter, the lane stops and the
  architect amends (ADR-0076's rules apply to any composite term).
- No coloured light through the glass onto the floor, and no fix or mask for the window's
  light findings (the glass's glow at dusk, the haze's glow through walls, the blotchy dawn
  interior, the window smear): engine work, the backlog's "Root light fixes after the castle's
  window".
- No staged reveal, demolish or write policy: Plan 0084's; this plan only writes the layers it
  reads.
- No far copy of the castle: beyond residency the hills draw nothing today; when Plan 0033's
  render half lands, the castle's far copy rides Plan 0116's far copies of prefabs (ADR-0091).
- No crusader fortress in the cave and no larger hall: the cave keeps today's fortress.
- No placement in the ruins world (owner question 1) and no `.vox` authored by hand.
- No change to Plan 0090's scene table (its amendment is the architect's, owed; this plan
  gives it the flags).
- No Windows run (owner, 2026-11-15).

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the
readings log.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-08 | owner | 6 (and the Decision, Data shapes, Phase 8's What) | The parts list and the box are per site: the cave keeps the church inside today's 600 x 600 fortress, only the hills get the crusader fortress; Phase 6's bars read the hills' list and gain the cave's fit, its unchanged vector and the shots' refusal. |
| 2026-12-08 | owner | 8 (and the answered questions, the not-done list, Followups) | No lighting pick: the rows and parts stay as the window saw them and the light findings go to the backlog as engine work; Phase 8 names the `castle-sun` scene and the README's candidates sheet from the owner's answers 3 and 4. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions:
> no pass list, no self-assessment. Deviations and unmet done-whens are **always** disclosed.
> Keep it shorter than `## Implementation phases`. Readings, gate counts, attempts, sweeps and
> resume notes go to the plan's readings log, [`docs/plans/logs/0120.md`](../logs/0120.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: the castle on the hills | dev | done; deviations in Notes | `0c240f5d` |
| 2: the crate, the palette, the stages | dev | done; deviations in Notes | `94f1725b` (the move), then `1e046475` |
| 3: the church | dev | done; deviations in Notes | `48659700` |
| 4: light from above | dev | done; deviations in Notes | `80a94d8e` |
| 5: the mosaic and the floor | dev | done; deviations in Notes | `bb1a76b9` |
| 6: the fortress, on the hills only | dev | done; deviations in Notes | committed with this row |
| creative pass (owner instruction 2026-12-08) | dev | done; deviations in Notes | `c1b97a4d`, `09c59a6c`, then committed with this row |
| 7: the owner's window | human | done 2026-12-08; deviations in Notes | readings log |
| 8: the picks, the goldens, the tester, the README shot | dev | done; done-when 4 deferred by the owner (2026-12-08); deviations in Notes | `da022b10` (merge), `e0df90b6`, `fc320308`, `28e060a3`, `9fed787c`, `9650478f`, `581f6155`, `84aff1f9` (merge), then committed with this row |

### Notes

- Phase 1: the plinth is its own palette index, `castle::PLINTH` (9): castle stone where the site writes it (`Site::hills`, and the belt's `structures::castle_map`), skipped in the cave's hall, whose rock plinth lies under its floor already. The cave's world is unchanged: `castle_vector`'s voxel hash holds, its `.vox` hash re-pinned (`0x35a8_89ee_81c4_17e9` to `0x7c43_8b8b_83fb_f6c9`), the cave's goldens and `scene.rs`' mirror budget pins untouched.
- Phase 1: the site's `ORIGIN` z is the hill's height at the gate's column plus one (the first layer of air, as `w = 0` is in the hall), not the height itself.
- Phase 1: under `--source outdoor --castle` the castle's rows follow the hills' (`materials::selection`: the outdoor rows, then the castle's), since `castle::material`'s fixed ids 5 to 11 are the hills' grass to leaf rows; the maps take the stone row's id from the table (`castle::stone_row`, `castle_prefabs_on(file, site, stone)`).
- Phase 1: files outside the phase's list, all in `apps/flythrough`: `src/materials.rs` (the selection), `src/structures/library.rs` (`castle_map`'s plinth), `src/run/keys.rs` and `src/run/tests.rs` (`castle_camera(args, shot)`), `src/run/switch.rs` (`a_source_that_refuses_the_flags_is_passed_over` restated: a castle run's switch now passes over the level and the showcase to the hills, the castle kept, and back to the cave), `src/cli/outdoor.rs` and `src/cli/flags.rs` (the refusal and help text).
- Phase 1: `the_castle_loads_through_the_scene` reads 25 placements, not 21: the plinth lists voxels in the four dungeon tiles that listed none.
- Phase 1: the site is `castle::HILL_SITE` = (-360, 160), north of the tunnel, picked by a scan of the hill's range under the footprint (readings log).
- Phase 1: `--path` is refused with `--castle` on the hills (the castle's path is laid in the hall).
- Phase 1: the hills' `gate` shot stands in the cleared box's margin, 5.3 m before the gatehouse (`castle::Site::hills`), not out on the hill: from local (-115, 300) the queue opened no job in 601 frames (the mirror's pending chunks rose to 21 903; readings log), and 2 m over the highest ground on that line it stood in a tree's canopy.
- Phase 1 followup (for Plan 0090's stamp scene): `--source outdoor --castle --castle-shot gate` with the eye at world (-475, 460, 576) (`--eye -475,460,576,0,0` with `--castle`) reproduces a first frame after a short pre-roll (337 chunks) whose queue then waits on a growing mirror backlog; the same pose without the castle settles by frame 240.
- Phase 1 followup: the castle on the hills, like `--vox` there, is a `StampedSource<ClearedSource<_>>` outermost, which answers `chunk` only: the hills lose their coarse path (`coarse_chunk`) and direct halo under `--castle` and `--vox`.
- Phase 1 followup: the castle's `.vox` lists the plinth per voxel (36 M voxels over the 9 dungeon tiles); the file is 188 538 741 B (readings log).
- Phase 2: two commits: the move (`94f1725b`, both vectors unchanged, the `.vox` hash included), then the palette file and the stages.
- Phase 2: `flythrough::castle` is the crate re-exported (`pub use castle`). The hall's source and the cleared stamp name the testbed's `HallSource` and `ClearedSource`, so they stay in the fly-through as `hall_castle_source` and `castle_stamped` (`scene.rs`); the castle has its own `CLEAR_MARGIN` (10) and `HALL_GATE_EYE` ((32, 32, 32), pinned to `cave::UNBOUNDED_SPAWN` by `the_hall_gate_is_the_cave_spawn`). The tile builders spawn through `std` with `profiling::register_thread!`, not `svet_render::threads`.
- Phase 2: `apps/castle/assets/materials.txt` holds the 7 rows the unchanged parts write, not about 22: done-when 1 allows no dead row. The rest arrive with their parts.
- Phase 2: the castle's rows are joined by name to the fly-through's loaded file (`materials::with_castle_rows`, at load and reload), not appended after the composed table: the ids, `--crisp` on the castle's rows and the ore kinds' order hold. The castle's rows no longer hot-reload (its file is built in, not watched). `a_field_change_reloads_and_a_shape_change_waits` edits the beacon ore's emission and the shell's `indestructible` flag in place of the castle torch's and glass's; `svet-assets`' `a_table_file_round_trips` reads the glass row from the castle's file.
- Phase 2: `castle::material_from` maps every index: the plinth to the stone row, an index with no row (`row_of`) to air (it was `stone + i - 1` for any `i`).
- Phase 2: each stage model is cropped to its voxels' box. The castle's scene box is 600 x 600 x 488 (was 600 x 600 x 500, the tiles'): `the_ghost_is_a_coarse_copy_in_its_frame` re-pinned ([60, 60, 49] and `aim_corner([600, 600, 488])`). `castle_vector`'s `.vox` hash re-pinned (`0x7c43_8b8b_83fb_f6c9` to `0x4b19_cef1_3722_abbe`), its voxel hash unchanged; `the_castle_loads_through_the_scene` reads 58 placements (was 25). `the_whole_castle_holds_its_parts`' branch `models.len() == 27` (never taken: 25 tiles were kept) became: every model within 256 an axis.
- Phase 2: `the_stages_partition_the_castle` is in `apps/castle/tests/palette.rs` beside done-when 1's test, against `castle_vox_tiles_where` (the unstaged tiles). Each part declares its non-zero indices (`Part::new(stage, indices, ..)`); `index_at` debug-asserts them.
- Phase 2: `church::keep` split its west tower and spire into `west_tower()` (clippy's 150-line cap after the stage arguments), the parts' order unchanged.
- Phase 2: no `castle_preview` example: `ruins::preview::draw` takes a `&RuinsSource`, not any source. `apps/tester/Cargo.toml` is untouched: the tester names no castle item.
- Phase 2: files outside the list: `scripts/check-determinism.mjs` (its generation files), `apps/flythrough/assets/materials.txt`, `src/lib.rs`, `src/scene.rs`, `src/structures/library.rs` (a doc line), `src/run/structure_tests.rs`, `examples/castle_gen.rs`, `tests/castle.rs`, `tests/determinism.rs`, `tests/gpu_castle_golden.rs`, `tests/path.rs`, `tests/materials.rs`, `crates/svet-assets/tests/materials.rs`, and the workspace's `[profile.dev.package.castle] opt-level = 2`.
- Phase 2 followup: `CLAUDE.md`'s layout names no `apps/castle`. (The `code lines` row this note asked for is moot: main's `scripts/budgets.json` at `e219cbe1` holds no code-lines rows.)
- Merge of main `e219cbe1` (after Phase 2): `setup.rs`' `StreamStart::pack` is main's `(Packing, Footprint)` pair (`args.footprint()`, the streamer's priority); `docs/development.md` keeps the castle's row beside main's `ruins` and `terrain` rows; `docs/flythrough.md` takes main's `--source` text with `--castle` no longer refused on the hills. Main did not move `castle_gate.png`; main re-shot the README's `castle.webp` (`858101c0`, still the cave's castle), so Phase 8's re-shot replaces that one.
- Phase 3: the church is one rule over its box (`church::church`, `Part::staged`: a part's rule now gives each voxel's stage, so walls, glass, roofs and the lantern are one rule). Its layout keeps today's fortress: west front at `u` 142, the ambulatory's outer wall to 518 inside the curtain wall at 520; the keep and its west tower are gone.
- Phase 3: no flying buttresses on the apse (radial), only on the nave's three inner bay boundaries; the pinnacles stand on their piers.
- Phase 3: `no_church_voxel_floats` is a voxel flood over the church's box from the solid voxels under the floor, not `svet_world::support::find_unsupported` (coarse cells over a `World`), and runs in the quick tier at about 5 s, not as a soak test. It skips the stair house's box: the fortress's stair-house roof meets its wall only at an edge (a Phase 6 followup for the hills' list).
- Phase 3: `the_elevation_has_three_storeys` is named `the_elevation_has_three_stories` (`check-spelling.mjs`).
- Phase 3: new shots `crossing`, `apse`, `aisle`, `exterior` (beside `gate`, `nave`, `window`, `dungeon`); `nave` and `window` moved to the new church.
- Phase 3: files outside the list: `apps/castle/src/lib.rs` (the box, `NAVE_CENTER` (230, 300), the church's constants), `apps/flythrough/src/cli/flags.rs` and `cli/mod.rs` (the shot list), `docs/flythrough.md`, `apps/flythrough/src/path.rs` (the castle path's nave and window legs moved to the new church: it met the apse and the transept), `src/run/tests.rs` (the shot cycle), `src/run/structure_tests.rs` (the ghost's box [60, 60, 54], `aim_corner([600, 600, 540])`), `tests/castle.rs` (the box's 550, the probes, 67 placements), `tests/determinism.rs` (`castle_vector`'s extent to `z` 7 and its re-pin), `examples/castle_gen.rs` (the same extent).
- Phase 3: its build and stills readings were taken after its commit and land in the readings log with Phase 4's commit.
- Phase 4: the glass rows are opaque emitters, decided by reading `hit.wgsl` (the translucent walk adds no emission), not by a one-pane rig still. The lantern's lights are open, not glazed; the oculus is open.
- Phase 4: the six hues are six rows, `castle glass` (blue, kept by name) and `castle glass red`, `amber`, `green`, `violet`, `azure`, plus `castle candle`, at palette indices 10 to 15 (8 and 9 stay the dungeon's air and the plinth); `castle::ROW_INDICES` gives each row's index. The fly-through's castle table is now read from the castle's file (`scene::with_castle_rows`), not built in code beside it.
- Phase 4: the stained glass is one rule for every lancet (`church::stained`: a red border, medallions in the six hues inside amber rings, a blue and red diamond ground); the roses by sixteenths of a turn. The medallions' hues repeat bay to bay (no per-window seed).
- Phase 4: the aisle torches became candle stands (iron shafts with a 2 x 2 x 3 candle); an altar with five candles stands in the apse.
- Phase 4: `every_window_cell_is_glass_or_tracery` reads `castle::window_cells`, the openings listed from their shapes, a new public function of the castle crate (with `castle::Pane`).
- Phase 4: files outside the list: `apps/castle/src/palette.rs`, `lib.rs`; `apps/flythrough/src/materials.rs` (`CASTLE_ROWS`' length), `scene.rs`, `structures/library.rs` (`castle_map` by `ROW_INDICES`); `tests/castle.rs` (65 placements, the rose probe red), `tests/determinism.rs`, `tests/materials.rs` (the running table's 21 rows); `crates/svet-assets/tests/materials.rs` (the castle glass row read back opaque and emitting).
- Phase 5: six rows at palette indices 16 to 21, `castle gold`, `castle mosaic blue` and `red`, `castle floor white`, `green` and `red`; the fly-through's running table reads 27 rows (`tests/materials.rs`).
- Phase 5: the floor is its own part, one course at `w` -1 over the nave and the crossing, which replaces the plinth's top course there (the site's plinth stays under it); the apse and the aisles keep the plain floor.
- Phase 5: the figures are not seeded: each of the five apse bays has one standing figure (a blue robe under a red halo) by bay position and radius; the tessera grid is a red tessera every fourth `u` and `v` on the gold.
- Phase 5: `the_apse_is_gold` reads `castle::conch_cells`, a new public function (the conch's underside and the apse wall's face in the triforium band).
- Phase 5: files outside the list: `apps/castle/src/palette.rs`, `lib.rs`, `assets/materials.txt`; `apps/flythrough/tests/materials.rs`, `tests/determinism.rs`, `tests/gpu_outdoor/flicker.rs` (`flicker_castle`'s table from the castle's file: Phase 4's new indices had no slot there).
- Phase 5: the `apse` and `nave` stills at noon are owed: the owner's window sessions held the GPU lock at the commit (readings log).
- Phase 5: its `apse` and `nave` stills at noon were taken with Phase 6's build (the church is unchanged by Phase 6), in Phase 6's readings.
- Phase 6: today's fortress moved to `apps/castle/src/hall.rs` (the hall's list); `fortress.rs` is the crusader fortress. Bar 4's "no part of the cave's list comes from `fortress.rs`" reads each part's source file (`castle::part_files`, `#[track_caller]` on the part constructors).
- Phase 6: the site names its fortress (`castle::Fortress`, `Site::fortress`), not a parts list. The crusader's box is `castle::CRUSADER_LO..CRUSADER_HI`, `u` and `v` in -300..900 (75 tiles, `castle::tiles_of`), so the church keeps its local coordinates.
- Phase 6: the hills' site moved to `castle::HILL_SITE` (-280, 680) (re-scanned for the 1200 footprint, readings log), its floor `RAMP_RISE` (56) plus one over the surface at the ramp's foot, not at the gate's threshold.
- Phase 6: under the outer wall's footprint the ground below the floor is a world fill of castle stone (`Site::fill_box`, `ClearedSource::fill` in the fly-through, `castle_stamped` now takes the stone row), not plinth voxels in the `.vox`: the crusader's list writes no `PLINTH`, only the glacis and the ramp outside the footprint and the cistern's cut into it.
- Phase 6: the hills hold no dungeon: `--castle-shot dungeon` is refused on the hills, beside the plan's refusal of the four fortress shots in the cave; the shot key cycles the site's shots only (`CastleShot::next_on`).
- Phase 6: four rows at palette indices 22 to 25 (`castle limestone`, `basalt`, `palm bark`, `palm frond`); a `.vox` carries the castle's colours up to its list's highest index, so the cave's file and `castle_vector` hold. The running table reads 31 rows.
- Phase 6: the cistern is dry (no water row). The mashrabiya's diagonals are 2 thick every 6 voxels: the 1-thick lattice touched only at edges and floated.
- Phase 6: `no_fortress_voxel_floats` is a six-way voxel flood from the box's bottom over the fortress's voxels and the fill, as Phase 3's church test, not `find_unsupported` (coarse cells). The bars' tests read the parts through `castle::indices_in`, a new public function (the parts evaluated over a box, no file). `every_hills_shot_has_room_around_its_eye` added; the cave's soak test reads the hall's shots only.
- Phase 6: `castle_outdoor_vector`'s chunks are around the outer gate's threshold (`castle::OUTER[0]`), not `castle::GATE`.
- Phase 6: files outside the list: `apps/castle/Cargo.toml` (`svet-sim` as a dev-dependency), `src/hall.rs`, `palette.rs`, `assets/materials.txt`; `apps/flythrough/src/structures/mod.rs`, `scene.rs`, `setup.rs`, `run/keys.rs`, `cli/parse.rs`, `tests/materials.rs`.
- Phase 7 (taken on the recommendation, the orchestrator, 2026-12-08): the hills site's flat cut, with cliffs up to 9.8 m at the clear box's edges, is judged on screen in the window (the ward and the ramp runs); the apse reading dark at noon (auto exposure -4.55 EV, set by the glass in view) is judged in the window (the noon church runs), coloured light from the glass staying a followup.
- Creative pass (owner instruction 2026-12-08): free rein over form, composition, detail and materials inside `apps/castle`. Added: rows 26 to 33 (`castle limestone pale`, `ochre`, `cloth red`, `cloth white`, `earth`, `cypress`, `bloom`, `water`; the running table reads 39 rows) and the limestone retinted; ashlar blocks in three tints between basalt courses, plain stone inside the masses; `apps/castle/src/dressing.rs` (twin openwork west spires to `w` 624 with gold crosses, nine banners, striped voussoirs on both gates, the ground course and a processional way, twelve cypresses, way lanterns, bougainvillea, the loggia's roof garden, ramp and hall torches, four domes on the great hall); the cistern holds water; the shots `approach` and `skyline`.
- Creative pass: the church's apse clerestory is open tracery, a light well rises over the conch and a gilded corona hangs at the crossing; these are in the cave's church too, so `castle_vector` is re-pinned (vox `0x7bad_59b8_954a_1b65`, voxels `0x8ef5_2296_2412_5886`) and `castle_outdoor_vector` once; `the_castle_loads_through_the_scene` reads 66 placements (the corona's chain reaches an upper tile).
- Creative pass: the hills' cut is banked: `ClearedSource::bank` (`castle::CLEAR_BANK` 100 on the hills, 0 in the cave) clears a voxel only where its height over the box's floor is at least the bank minus its distance to the box's side, so the edges slope instead of standing as cliffs.
- Creative pass: the crusader box reaches `w` 640 (Phase 6: 450), for the spires; the tiles split `w` every 256.
- Creative pass: the apse at noon is not lifted by architecture: auto exposure -4.89 EV (Phase 6 -4.55); the open east clerestory lights it at 08:00 (readings log).
- Creative pass: files outside `apps/castle`: `apps/flythrough/src/structures/mod.rs`, `scene.rs`, `cli/flags.rs`, `tests/castle.rs`, `tests/determinism.rs`, `tests/materials.rs`; `docs/flythrough.md`.
- Creative pass: `scripts/test-changed.test.mjs`' `a_sim_change_builds_sim_and_its_dependents_only` fails since Phase 6 (`19aede60` made `svet-sim` a dev-dependency of `castle`, so `castle` is in its dependents); not fixed here.
- Owner, 2026-12-08, through the orchestrator: the creative pass's sheet (`live/creative/sheet.png`): "stills look awesome!"
- Owner question 3 (2026-12-08, applies at Phase 8): "this new castle should probably go into test release binary as well": option (a), a fifth tester scene `castle-sun` with the hills fortress beside `castle`, its camera path flying the approach between the cypresses, the gate and the ward.
- Phase 7 (owner, 2026-12-08): one free run at Rich on the hills over all times of day, not the plan's Floor and Rich runs at three hours. Verdict: "architecture is great, the only problems are lighting". Picks: no shape cut or added, no row changed. The four light findings and their stills are in the readings log.
- Phase 7 (owner, 2026-12-08, on the findings): "i don't think we should address castle by settings, we should fix root problem instead and merge as is i believe". Phase 8 makes no lighting pick; the findings are the backlog's "Root light fixes after the castle's window" and the entries it names.
- Owner question 4 (2026-12-08, applies at Phase 8): "add some pictures to readme as well": option (a), wider: the `castle` entry re-shot under the sun, and fortress entries added to `shots.json` from a candidates sheet for the owner's pick (the approach, the skyline at dusk, a noon aerial, the cave's candle ring).

- Phase 8: the `castle-sun` scene is the fourth in `Scene::ALL` (after `castle`), so the ruins scene is the sixth. Its flags are `--source outdoor --castle --time 12:00` (the orchestrator's answer, 2026-12-08); `--path castle-sun` needs the hills' default sparse trees and leaf fill, and `--time` joins `--sun` as free (`needed_flags`). Its path rises over the cypresses (28 apart, too close for the air test's 1 m clearance between them) and comes down to the `ward` shot; the air test pins its first key to the `gate` shot and holds the `approach` and `ward` shots' poses.
- Phase 8: files outside the list: `apps/flythrough/src/cli/parse.rs`, `cli/flags.rs`, `cli/mod.rs`, `cli/tests.rs`, `apps/flythrough/tests/path.rs`, `dist/README-TESTER.txt`, `docs/flythrough.md`. `apps/tester/src/menu.rs` is untouched (it cycles `Scene::ALL`).
- Phase 8: the cave's goldens are not re-blessed: `castle_gate.png` and `profile_portable_gate.png` read 0.0000 % of pixels over 2/255 at the tip (the gate pose does not see the church).
- Phase 8: `castle_vector` read 10.2 s (dev profile, load 7.6 to 13, the owner gaming), over done-when 2's 10 s: it generates every chunk of the cave castle's box, not its tiles only (readings log). Kept as it is on the orchestrator's answer (a), 2026-12-08: the close review reads it on a quiet machine.

- Phase 8: the README candidates were the `castle` entry's nine `candidates` (no entry without a file before the pick); the owner picked 4, 7 and 9 and the three were shot and committed (`9fed787c`: `castle` re-shot as the approach at noon, `castle-skyline`, `castle-candles`, the README's castle rows). The owner then postponed the pictures until the far field (2026-12-08, "lets postpone pictures for after far field work"): the picks and their poses are in the backlog's "Re-shoot once the far field is on main"; whether `9fed787c` stays is the orchestrator's call. Done-when 4 (`check-images.mjs` exit 0 with the picked entries) is deferred by the owner; it exited 0 at `9fed787c`.
- Phase 8: `castle-candles`' six renders were byte-identical (largest pair 0); its tolerance is 0.001, the smallest one-significant-figure share, not twice the largest pair.
- Phase 8: `apps/flythrough/src/cli/tests.rs` went over the 1200-line source cap with the castle-sun test; the two outdoor path tests moved to `cli/tests/paths.rs` (`581f6155`).
- Phase 8: the backlog's Plan 0120 line is marked done, and the Plan 0090 stamp-scene entry names this plan's flags; the "Taken by" line itself leaves at the close.
- Merge of main `d8084d36` (`84aff1f9`, after Phase 8's shots): no conflicts; Plan 0115's vegetation forms (vines off by default) leave `castle_outdoor_vector`, the castle-sun path's air test and the sun goldens unchanged (readings log).
- Followup: the nine-candidate sheet showed the window's light findings on the nave and apse tiles and the dark band past the streamed extent on the aerial; the backlog's entries already hold them.
- Followup: `scripts/test-changed.test.mjs`' `a_sim_change_builds_sim_and_its_dependents_only` (failing since Phase 6, `19aede60`) passes at the tip: `ci-cheap.mjs` 20 of 20.

### Close triggers

_(Facts for the architect. No recommendations, and no suggested version bump.)_

- **What shipped:** feature.
- **Public API changed:** a new library crate `apps/castle` (`castle`: `Site`, `Fortress`, `CastleShot`, `Stage`, the tile builders `castle_vox*`, `fortress_vox_where`, `castle_prefabs_on`, `stone_row`, `window_cells`, `conch_cells`, `indices_in`, `part_files`, its material file); in `flythrough`: `pub use castle`, `castle_stamped`, `hall_castle_source`, `outdoor_castle_materials`, `with_castle_rows`, `ClearedSource`'s `fill` and `bank`, `path::Scene::CastleSun` and `path::CASTLE_SUN`, `--castle` and `--vox` honoured on `--source outdoor`, `--path castle-sun`, the castle shots `crossing`, `apse`, `aisle`, `exterior`, `ward`, `ramp`, `wall`, `loggia`, `approach`, `skyline`. Nothing under `crates/` changed, and no shader.
- **Budget readings:** section 3, `prefab_bytes` on the hills 146 082 780 B (bar 200 MB), the cave 59 559 992 B (the creative pass's build, RTX host, readings log); section 7, first frame with the castle 8.2 to 15.6 s on the hills and 7.4 to 7.5 s in the cave (RTX 3080 Laptop, release, exclusive lock, load1 7.2 to 8.6, loaded, indicative); section 7, `castle_vector` 10.2 s and `castle_outdoor_vector` 1.5 s (dev profile, quick tier, load 7.6 to 13; the 10 s bar kept on the orchestrator's answer (a), read again by the close review); section 5, generation per chunk with the stamp in the Phase 1 and Phase 6 readings. Not taken: sections 2 and 3 on the tester's castle bench (Floor and Rich on the RTX, Portable on the RENOIR), the orchestrator's tip batch.
- **Gate at the tip:** before the second merge: build 0; quick tier 1598 of 1598 (55 skipped); doctests 0; workspace clippy 0; fmt 0; `cargo deny check` 0; `ci-cheap.mjs` 19 of 20 (file size, fixed by `581f6155`). After the merge `84aff1f9`: build 0; `test-changed --profile quick --since main` 1606 of 1606; clippy 0; fmt 0; `ci-cheap.mjs` 20 of 20; `gpu_castle_golden` 4 of 4 on lavapipe. The gate tier and the sole run are the close review's.
- **Outstanding `human` phases:** none. Done-when 4 deferred by the owner (2026-12-08) with the pictures.

## Followups

- The castle as a landmark in the ruins world (owner question 1).
- The window's light findings as engine work (the backlog's "Root light fixes after the
  castle's window"): glass lit by the sky behind it, with coloured light onto the floor (an
  ADR); the haze's glow through walls; the blotchy dawn interior; the window smear. The plan
  that changes the glass re-blesses Phase 8's sun goldens and re-shoots the README's castle.
- Plan 0090's stamp scene amendment, with this plan's flags (the backlog's "Plan 0090 owes a
  stamp scene").
