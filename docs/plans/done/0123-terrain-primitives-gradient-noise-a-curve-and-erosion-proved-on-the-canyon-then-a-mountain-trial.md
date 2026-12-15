# 0123: Terrain primitives: integer gradient noise with derivatives and a fixed-point curve in `svet-world`, erosion in `apps/`, proved on the canyon, then a mountain trial

> **Status:** done (2026-12-15), closed at Part A: `GradientNoise` and `Curve` in `svet-world`, the terrain recipes in `apps/terrain` and the ruins canyon carved by a basin shipped; the mountains (Part B) become a new plan
> **Close (2026-12-15, the owner's answer 5 (a) to [the open plans review](../../reviews/2026-12-15-open-plans.md)):**
> **shipped**, on main since 2026-12-05: Phases 1 to 6, reviewed clean in a fresh session that
> day (Notes); its net lines are under "What this removes". ADR-0102 is accepted with an
> Outcome (ADR-0110 was accepted at the part review). **Moved out:** Phases 7, 8 and 9, the
> mountains, become a new two-day plan drafted at its turn, against three clip levels and the
> shipped haze and mist (the fitted fog and the fourth level Phase 8 judges are not in the
> tree); Phase 8b, the mountains seen whole, goes to the far-range plan. Both are lines in
> `docs/backlog.md`. `apps/terrain/src/erosion.rs` and `bound.rs` have no caller in a scene:
> they stay until the mountains' plan closes and leave there if it does not use them. The
> Part B text below is that draft's notes, not a contract. No second close review ran;
> nothing was built or measured for this close.
> **Shape (owner, 2026-12-02):** one plan in two parts. Part A (Phases 1 to 6: the primitives,
> the erosion filter, the canyon) merges into main after a mid-plan review. Part B (Phases 7
> to 9: the mountain trial, 1.5 km of relief) waits on its blockers. The owner's questions and
> answers are this file's last section.
> **Created:** 2026-12-02
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md) (terrain stays the game's
> `WorldSource`; the engine supplies mechanisms)
> **Related ADRs:** [ADR-0102](../../adrs/0102-the-engines-terrain-primitives-are-integer-gradient-noise-with-derivatives-and-a-fixed-point-curve.md)
> (proposed with this plan: what the engine owns for terrain and what stays with the consumer),
> [ADR-0028](../../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md) (the
> source's coarse path, which every new terrain function answers),
> [ADR-0101](../../adrs/0101-regions-are-seeded-sites-on-a-warped-jittered-lattice-and-what-a-region-plants-is-the-consumers-mix.md)
> (regions; this plan does not shape terrain by region), [ADR-0110](../../adrs/0110-a-bounded-simulated-basin-sampled-by-columns.md)
> (proposed 2026-12-04: Phase 4c's basin)
> **Source:** the owner's "yes lets draft" (2026-12-02) to a terrain plan that takes smooth
> noise, erosion and shaping curves, proves them on Plan 0114's canyon and leads to the
> mountain trial, after the current lanes. Taken from
> [the terrain reading](../../references/procedural-terrain-and-vegetation.md) (gaps 2, 3 and 6,
> the owner's 2026-11-28 answers) and from the backlog's "Terrain noise gaps", "A two-stage
> world source" (the remap and decoration by slope) and "A mountain source in the testbed".
> **Starts after:** **Phase 4** needs `apps/ruins` (Plan 0114, in the lane's tree).
> **Phases 7 to 9** wait on Plan 0033's render half and Plan 0035's brief 5a on main (owner,
> 2026-12-02, the landscapes review). Phase 4 serialises with 0114 Phase 6 and Plan 0120 on
> the fly-through's `cli/*`, and Phase 7 does the same on `scene.rs` and `setup.rs`.
> **Exploration (lane rules 2b):** Phases 3, 4, 4c and 7 are exploration, gated by the owner's
> windows in Phases 5 and 8. Every phase lands its CPU tests of data, determinism and API.
> The goldens wait for Phases 6 and 9.

## TL;DR

`svet-world` gains `GradientNoise` and `Curve` (ADR-0102). `GradientNoise` is Perlin-style
noise on a power-of-two lattice, in 2D and 3D, with a quintic fade. Each sample returns its
value and its exact gradient in fixed point. `Curve` remaps a value through `(in, out)` knots,
either linear or monotone cubic. It can repeat as terraces, and it returns its slope too, so a
remapped height keeps its gradient. Everything is integer and pinned on both CI arms.

A new consumer crate, `apps/terrain`, builds on them: fBm with slope-damped octaves, domain
warp, an erosion filter reimplemented from runevision's description, a column-height bound,
and a relief preview. The preview draws a hillshade PNG headless, and it is the first thing
anyone sees: today's hills drawn with value noise (creases on a 51 m grid) beside the same
octaves drawn with gradient noise (smooth).

The proof comes in two steps.
1. **The canyon** (Part A, on main 2026-12-05). The eroded shape's window (2026-12-04) found
   it "not natural at all"; the owner picked, from prototype pictures, a canyon carved by a
   small erosion simulation over a bounded basin (2 km square, about 120 m deep), which the
   columns sample (Phase 4c, ADR-0110). Phase 6 made it the only shape: `Terraced`, `Eroded`
   and `--canyon` are gone.
2. **The mountains.** After Plan 0033's render half and Plan 0035's haze, `--source
   mountains` gives the testbed 1.5 km of relief (owner; the draft had 800 m) with rock on
   steep faces and snow above a line. The far field, the fitted fog and low cloud need that
   much relief to be judged. The peaks stand whole only with a fifth clip level, a plan of
   its own, which Phase 8b waits on.

## Context & problem

- **Value noise creases.** `ValueNoise` blends linearly, so its slope jumps on every lattice
  line and it has no usable derivative. Every source in the tree is built on it: the hills,
  the cave, the showcase and the canyon on `plan-0114`. Plan 0114 deferred gradient noise and
  erosion "if the cliffs read as lattice" (its "does NOT do").
- **The next techniques need a derivative.** Slope-damped octaves, a smooth domain warp,
  the erosion filter and decoration by slope all take one. A derivative computed with the
  value needs no neighbour read, so it stays pull-safe with no halo.
- **No tall relief.** The hills are about +-20 m and the canyon about +-30 m with a 25 m
  channel (`canyon.rs`: amplitudes 180, 80, 30 and 10 over a shift of 15). The landscapes
  review (2026-12-02) found that the far-field levels, the fitted fog, low cloud among peaks
  and a horizon past 2 km cannot be judged without hundreds of metres of relief.
- **A kilometre of relief is about 156 chunk layers** (10,000 voxels / 64). A source must
  answer most of them `Uniform` from a bound, without computing 4,096 columns for each. The
  bound needs a slope limit on the noise, which value noise gives only between its corners.
- **Every terrain function needs a coarse answer** (ADR-0028; the reading's filter, rule 3).
  The clipmap asks the source for cells of `2^k` voxels directly.
- **Figures touched:** `docs/nfr.md` section 5 (generation per chunk, residency to idle),
  section 3 (the mirror on tall terrain), section 2 (the frame on the mountains, as a
  reading) and section 6 (new pinned vectors).

## Decision

The engine owns two primitives and nothing else for terrain (ADR-0102). `GradientNoise` is
integer gradient noise with a quintic fade and analytic Q16 derivatives, in 2D and 3D, with a
published slope bound. `Curve` is a fixed-point remap, linear or monotone cubic, optionally
repeating, that returns its slope and bounds its output over an interval. Both sit beside
`ValueNoise`, and nothing migrates off `ValueNoise` here.
The 3D form ships though the mountain is a heightfield: it is small, and it is what caves and
overhangs will ask for. The curve is both piecewise linear (the backlog's polyline) and
monotone cubic, since the owner wants a smooth look and the linear form creases at every knot.

Everything composed from them is the consumer's, in a new `apps/terrain` crate: fBm recipes,
warp, the erosion filter, the column bound and the mountain source. The erosion filter is
reimplemented from runevision's published prose and figures, with integer weights and an
integer cosine. It is promoted into `svet-world` only when a consumer outside these scenes asks
for it.

The proof runs on the canyon first, as an opt-in shape judged by eye, and on a mountain source
second. Each new function's coarse answer is the same column function sampled at the cell's
test column, so the far field needs no new mechanism.

Rejected:
- **A float noise crate:** it is not bit-identical across the CI arms.
- **Simplex in integers:** it breaks the power-of-two corner reuse, and its slope bound is
  harder to state.
- **Value noise with a quintic fade:** its extremes sit on a grid, and its derivative is zero
  at every lattice point.
- **Erosion in the engine now:** one consumer has asked.

These are recorded in ADR-0102.

- **Proving on a copy of the canyon:** rejected. Two canyons drift apart, and the pick has to
  land in the one the demo ships.
- **Replacing the canyon in place:** rejected. It re-pins Plan 0114's vectors and golden before
  anyone has seen the result.

## Architecture diagram

```mermaid
flowchart LR
    subgraph W[svet-world]
        GN[GradientNoise 2D/3D<br/>value + Q16 gradient, MAX_SLOPE]
        CU[Curve<br/>linear / smooth / repeating, slope, range]
        VN[ValueNoise, unchanged]
    end
    subgraph T[apps/terrain]
        FBM[fbm, warp] --> ER[erosion filter]
        ER --> BD[column bound]
        RL[relief preview PNG]
        MS[MountainSource<br/>height, slope materials, coarse path]
    end
    subgraph R[apps/ruins]
        CY[canyon: the basin sampled]
    end
    subgraph F[apps/flythrough]
        FL[--source ruins, --source mountains]
    end
    BS[terrain::basin] --> CY
    GN --> FBM
    FBM --> CY
    BD --> MS
    ER --> MS
    CY --> FL
    MS --> FL
```

## Implementation phases

### Phase 1: Gradient noise in 2D, and the hills drawn both ways (walking skeleton)
- **Owner skill:** dev
- **What:** `svet_world::noise::GradientNoise::sample2` (Q16 gradient, `MAX_SLOPE`, `corners2`/`interpolate2`), the new crate `apps/terrain` with `fbm2` and the relief example, the noise bench.
- **Done when:** done (35c1d53e): `gradient_noise_is_pinned`, `the_gradient_is_the_derivative`, `no_crease_at_the_lattice`, `the_value_and_slope_stay_in_bounds`, `the_relief_draws_the_hills`. The text as written is in [the readings log](../logs/0123.md#part-as-phases-1-to-4c-as-written-moved-at-the-part-review-2026-12-05).

### Phase 2: 3D gradient noise and the curve
- **Owner skill:** dev
- **What:** `GradientNoise::sample3` and `svet_world::curve::Curve` (linear or monotone cubic, optional repeat, `eval` with its slope, exact `range`); the relief example's `--curve`.
- **Done when:** done (2f6330e5): the 3D pin and derivative tests and the six curve tests (knots, no overshoot, slope, repeat, range, pin). The text as written is in [the readings log](../logs/0123.md#part-as-phases-1-to-4c-as-written-moved-at-the-part-review-2026-12-05).

### Phase 3: fBm, warp and the erosion filter in `apps/terrain` (exploration)
- **Owner skill:** dev
- **What:** slope-damped `fbm2`, `warp2`, the erosion filter implemented clean-room from runevision's published description, `ColumnBound`; the cost pass and the same-batch ratio (bar 4x).
- **Done when:** done (8a8e76bc, c757e7dd): `erosion_is_pinned`, `erosion_stays_in_its_band`, `the_erosion_gradient_is_the_derivative`, `the_bound_brackets_every_column`; ratio 2.37 to 3.56 after the cost pass. The text as written is in [the readings log](../logs/0123.md#part-as-phases-1-to-4c-as-written-moved-at-the-part-review-2026-12-05).

### Phase 4: The canyon on the primitives, as an opt-in shape (exploration)
- **Owner skill:** dev
- **What:** `CanyonShape::Eroded` beside `Terraced` behind `--canyon`, rotated octaves, the thread-local pivot store. Both shapes left at Phase 6.
- **Done when:** done (67a65a54); its tests went with the shapes at Phase 6. The text as written is in [the readings log](../logs/0123.md#part-as-phases-1-to-4c-as-written-moved-at-the-part-review-2026-12-05).

### Phase 4b: Variety by column tweaks (superseded by Phase 4c, 2026-12-04)
- **Owner skill:** dev
- **What:** not built; superseded by Phase 4c (owner, question 8). Its per-seed bed table
  lives on in 4c; its text is in [the readings log](../logs/0123.md#phase-4b-as-written-paused-2026-12-04).
- **Done when:** nothing to do.

### Phase 4c: The carved canyon: a simulated basin the columns sample (exploration)
- **Owner skill:** dev
- **What:** `terrain::basin` (ADR-0110): an integer heightfield over a bounded 2 km square at 2 m cells, eroded once per seed, shared read-only; the canyon samples it warped, adds two fine octaves and takes its bed rows. The owner picked it at Phase 5.
- **Done when:** done (f8fc277e, c5fe0dcb): `the_basin_is_pinned` (4 racing builders), `every_cell_drains`, `the_basin_is_bounded`, `a_column_stays_in_its_cells_band`, the order, lake and ruin tests over it; seed 1 builds in 1.1 s, so no cache. The text as written is in [the readings log](../logs/0123.md#part-as-phases-1-to-4c-as-written-moved-at-the-part-review-2026-12-05).

### Phase 5: The owner's canyon window
- **Owner skill:** human
- **What:** the first window (2026-12-04) picked `eroded` at strength 2 over `terraced`, then
  found the whole unnatural; the basin supersedes that pick. The window re-runs after Phase 4c
  on Linux at the default render profile: today's `eroded` (the before), then `carved`, from
  the `overlook`, `lake` and `canyon` shots, with the overgrowth on once. The owner's
  reference photos (`live/verdicts/owner-reference-canyon-river.png` and `-haze.png`) are
  named beside the runs. The owner picks:
  - `carved`, or what it still lacks (parked: a jointed rim, a river along the trunk, pools at
    the spill levels, nested warp);
  - by eye, the depth, the beds (thicknesses, hardness, colours), the passes, the warp and the
    fine octaves; the dev rebuilds a constant between runs;
  - whether the start-up and fill times are acceptable.
- **Done when:** the picks are in the readings log, with the `== owner note` lines from the
  live log read before the verdict is recorded.

### Phase 6: The canyon picks as defaults, and Part A's merge
- **Owner skill:** dev
- **What:** the picks become the crate's constants.
  - **The picked shape becomes the default** and its vector is pinned on both arms. If
    that is `carved`, `Eroded` leaves with its `--canyon` value and the pieces "What this
    removes" lists. Plan 0114's vectors are re-pinned once and disclosed. If 0114's Phase 8
    golden exists by then, it is re-blessed (`gpu_ruins`, about 6 s on lavapipe).
  - **`Terraced`** is deleted with `value_fbm2` and its test arms (owner, question 6).
  - **The far-cell bar** (Notes) is asserted for the picked shape, or its exemption is named.

  The readings log records the Part A tip for the mid-plan review (question 1).
- **Files touched:** `apps/ruins/src/canyon.rs`, `apps/ruins/tests/*.rs` (vectors),
  `apps/flythrough/tests/gpu_ruins.rs` (if it exists and the default flipped),
  `docs/flythrough.md`.
- **Done when:** the order tests and vectors pass on both CI arms with the picked default. If
  re-blessed, `gpu_ruins` passes at its SSIM floor of 0.98 (`--binaries gpu_ruins`). The
  quick tier is green over the changed crates.

### Phase 7: The mountain source (Part B; exploration; after Plan 0033's render half and Plan 0035 brief 5a are on main)
- **Owner skill:** dev
- **What:** `terrain::MountainSource`. Its height is built in four steps:
  1. A low-frequency massif field (`GradientNoise` at cell `2^15`, 3.3 km) through a `Smooth`
     curve gives the base: valley floors near `VALLEY_Z`, and peaks up to `VALLEY_Z +
     RELIEF`, with `RELIEF` 15,000 voxels (1.5 km; owner, 2026-12-02), the floor of the range
     Phase 8b picks in. The relief example also renders the height with the massif at cell
     `2^16` (PNGs in the readings log; an arm, not a setting), for Phase 8's pick.
  2. Ridged octaves (`32767 - |n|`) add ridges and spires.
  3. Slope-damped `fbm2` adds detail.
  4. The erosion filter runs at the canyon's picked strength.

  **Materials come from the column's analytic gradient** (the two-stage source: shape, then
  decorate by slope), with no neighbour read:
  - rock where the slope exceeds `S_CLIFF`;
  - snow on the top voxels where `z` is above `SNOWLINE` (plus a noise of +-20 m) and the
    slope is under `S_SNOW`;
  - grass over soil elsewhere.

  It also has:
  - **A per-chunk `ColumnBound`:** a chunk wholly above `hi` is `Uniform(AIR)` and one wholly
    below `lo - SOIL_DEPTH` is `Uniform(ROCK)`, with no column computed.
  - **The coarse path:** the column function at each cell's test column; at the clip chunk
    level, the bound answers first.

  The fly-through takes `--source mountains`, with spawns and shots `valley`, `ridge` and
  `summit`, and the banner shows `mountains`. A snow row goes into the testbed's table.
  `world_budget` gains `--source mountains`.
- **Files touched:** `apps/terrain/src/mountains.rs` (new), `apps/terrain/src/lib.rs`,
  `apps/terrain/assets/materials.txt` (new), `apps/terrain/tests/mountains.rs` (new),
  `apps/flythrough/Cargo.toml`, `apps/flythrough/src/scene.rs`, `apps/flythrough/src/setup.rs`,
  `apps/flythrough/src/cli/{parse,mod,outdoor,tests}.rs`, `apps/flythrough/src/run/switch.rs`,
  `apps/flythrough/examples/world_budget.rs`, `docs/flythrough.md`.
- **Done when:**
  1. `the_mountains_are_the_same_in_any_order` (CPU, about 2 s): 4 x 4 x 2 chunks at the
     valley spawn's surface, generated ascending, descending and on 4 threads, give equal
     `voxel_hash`es. An 8-chunk vector at seed 1 holds on both arms.
  2. `the_bound_never_lies` (CPU, about 2 s at opt-level 2): for every chunk of 8 x 8 chunk
     columns over the steepest place in a 2 km window, from the lowest `lo` to the highest
     `hi` layer, a chunk the bound answers `Uniform` equals its full generation. Only the
     layer next to the band on each side is generated in full, because the bound's claim for
     layers farther out follows from the exact heights of the footprint, which the test also
     checks against `[lo, hi]`. Up to 8.2 plus 2 layers over 64 chunk columns is about 650
     full chunks at about 2.7 ms, so 2 to 3 s.
  3. `the_relief_reaches_its_target` (CPU, about 1 s): over a 40,960-column (4,096 m, level
     5's far limit) window around the valley spawn, sampled every 64 columns (640 x 640 =
     409,600 columns), the highest surface minus the lowest is at least `0.8 * RELIEF`
     (12,000 voxels). A 2 km window holds about half a `2^15` cell, which may not reach a
     peak.
  4. `snow_lies_above_the_line_on_gentle_slopes` (CPU, about 1 s): every snow voxel over the
     test 1's extent and a 4 x 4 x 2 extent at the `ridge` spawn has `z` of at least
     `SNOWLINE - 200` and its column's slope under `S_SNOW`, with zero exceptions. Every top
     voxel that is rock has its column's slope over `S_CLIFF`.
  5. `mountain_coarse_cells_sit_within_a_cell_of_the_downsample` (CPU, about 5 s): Plan 0033
     Phase 2's bar over 4 x 4 x 2 level-1 clip chunks on the `ridge` slope (256 full chunks
     generated), with no exemption. It prints the exposed cells whose material differs by
     level.
  6. **Readings** (quiet-gated, RTX host):
     - ms per chunk that computes columns, and the share of chunks the bound answers
       `Uniform` over the streamed residency;
     - residency to idle at Floor's radii;
     - `world_budget --source mountains --stream` mirror bytes against the hills' 0.30 GB
       live;
     - the frame at Floor with `--profiler-dump` from the `valley` shot, ranked by
       `profile-top.mjs`: the frame total, the far-field scopes Plan 0033's render half names,
       and the main thread's sync scope, each against the same run on `--source outdoor`;
     - the bound's looseness (Budgets): of the chunks that compute columns, the share that
       come out uniform, and their time against the surface chunks'; the bound's mean band
       in layers against the log's 6.8 to 8.2;
     - the census of the mountains per clip level, at levels 1 to 3 and at 4 if Plan 0033
       kept it: clip chunks by kind, `Cells` against the reservation of 4,096 records a
       level, bytes a level; and the log's five-level table recomputed from those readings in
       the log, marked a projection.

### Phase 8: The owner's mountain window
- **Owner skill:** human
- **What:** as soon as Plan 0033's render half and Plan 0035's brief 5a are on main, the
  owner flies `--source mountains` on Linux at Floor, and at Rich with Plan 0033's fourth
  level if that plan kept it, the haze and its fitted fog on. They judge the cliffs, the
  snowline, the erosion at this scale and the relief inside the fog, and picks:
  - `SNOWLINE`, `S_CLIFF`, `S_SNOW` and the erosion strength;
  - the massif cell, `2^15` or `2^16`;
  - whether the landscapes review's clouds among peaks are wanted now.

  `RELIEF` stays 15,000 until Phase 8b. The horizon past 2 km is already answered (wanted,
  owner 2026-12-02). **What this window cannot show:** at Floor no 1.5 km peak is whole from
  the valley: the cut runs across every flank at 1,024 m, and the fitted fog hides it there.
  From the `ridge` and `summit` shots the camera stands near the peaks' height, so
  neighbouring peaks stand whole out to about 1 km at Floor and 2 km at Rich's fourth level.
  The window does not judge the horizon or the peaks whole.
- **Done when:** the picks and the clouds verdict are in the readings log, with the
  `== owner note` lines read; the log says the peaks were judged fog-limited.

### Phase 8b: The mountains seen whole
- **Owner skill:** human
- **Starts after:** the fifth-level plan (Risks) merges into main.
- **What:** on Linux at Rich with five levels and the fitted fog at 4,096 m, the owner flies
  `--source mountains` from the `valley`, `ridge` and `summit` shots. The dev sets `RELIEF` by
  flag or constant at 15,000, 17,500 and 20,000 for the flight. They pick `RELIEF` in
  `15,000..=20,000` and says whether the peaks stand whole and the level-5 band holds still.
- **Done when:** the pick and the verdict are in the readings log, with the `== owner note`
  lines read.

### Phase 9: The mountain picks as defaults, vectors and a golden
- **Owner skill:** dev
- **Starts after:** Phase 8b, so `RELIEF` is final before any vector is pinned.
- **What:** the picks of Phases 8 and 8b become `MountainSource`'s constants, its vectors are
  re-pinned, and a golden is taken of the `valley` shot at Floor on lavapipe (three levels,
  so it does not depend on the fifth).
- **Files touched:** `apps/terrain/src/mountains.rs`, `apps/terrain/tests/mountains.rs`,
  `apps/flythrough/tests/gpu_mountains.rs` (new).
- **Done when:** Phase 7's tests and vector pass on both CI arms at the picks
  (`the_relief_reaches_its_target` at the picked `RELIEF`), and
  `gpu_mountains` passes at an SSIM floor of 0.98 (`--binaries gpu_mountains`). Its expected
  time on lavapipe is about 6 to 8 s, a guess from `gpu_ruins`' 6 s, since the far field adds
  clip chunks. If the first read is over 10 s, it is born `#[ignore = "soak"]` and disclosed.

## Data shapes

The types landed in Phases 1 and 2 as `svet_world::noise::{GradientNoise, Sample2, Sample3}`
and `svet_world::curve::{Curve, CurveKind}`; their doc comments are the source.

- **Fixed-point ranges:** the fraction `t` is in `0..=65536` (Q16), so `t^5` is evaluated
  as successive `>> 16` products in `i64` and never exceeds 2^33. A gradient in Q16 per voxel
  is at most `MAX_SLOPE * 65536 >> cell_log2`. With `MAX_SLOPE` under 2^18 (8x the 2D value
  range; the draft's derivation gave about 5.2x, Phase 1 landed 6.73x), that is under 2^34 at
  cell `2^1`, inside `i64`. Heights to 25,000 voxels fit `i32`; amplitude sums are `i64`.

## Budgets

| `nfr.md` figure | projection (a guess; arithmetic in the cell) | how it is measured |
|---|---|---|
| §5 generation per chunk, the canyon | The terraced canyon read 0.54 to 0.85 ms per chunk, ruins off, over 1,232 chunks (0114's log). Per column, the eroded canyon adds about 4 octaves x 30 ns of gradient noise, plus erosion of about 4 octaves x 9 cells x 10 ns = 360 ns, for about 0.5 µs a column, or 2.0 ms per chunk that computes all 4,096 columns. That is 3x to 5x. **Phase 3 read** 165 ns for the 4 octaves and 870 to 1,150 ns for 3 erosion octaves (loaded), 27 hashed lookups a column among them; its cost pass and ratio check answer it. **Bar 4x, bare**, a ratio in one batch, checked at Phases 3 and 4 | Phase 4's `reading::generation`, RTX host, quiet-gated |
| §5 generation and start-up, the carved canyon | Per column a bilinear read, two warp samples and two fine octaves, no filter: under `eroded`'s 2.79x, a guess. The build: 1 to 3 s at 1,024 x 1,024 cells, a guess (the float prototype read 17 to 21 s unoptimised); the owner's line is 2 s, then a cache file. Held: at most 4 MiB. Readings | Phase 4c, done-whens 7 and 8 |
| §5 residency to idle | The canyon read 21.7 s plain (loaded), and the eroded one scales with the generation ratio on surface chunks only. A reading | Phase 4, Phase 7 |
| §5 generation, the mountains | The bound's band is `64 + 2 * (L * 45 + A_hi)` voxels (the 45 is the footprint's half-diagonal, `32 x sqrt 2`); the log's arithmetic puts it at 6.8 to 8.2 chunk layers that compute columns, about 97 % of the relief's span `Uniform` without work. A surface chunk costs about 2.7 ms (the erosion and about 8 octaves). **Phase 3 read the hills' limit at 6.57, not 2,** and a band 14x the footprint's true span: the limit sums every octave's worst slope. So `L` here is a floor, and most chunks in the band compute 4,096 columns to find themselves uniform. Phase 7 reads that share; if those chunks outweigh the surface ones, the lever is the footprint's exact lowest and highest column, computed once and shared by its layers (exhaustive, so still no sampled maximum), by amendment then. A reading | Phase 7 |
| §3 mirror, the mountains | Surface per unit of ground grows by `1 / cos(slope)`: x1.15 at 30 degrees, more on cliffs. Projected x1.3 to x1.8 the hills' 0.30 GB live at the same radii, 0.39 to 0.54 GB (the draft's 800 m had x1.2 to x1.5); a guess | Phase 7 `world_budget --source mountains --stream` |
| §2 frame, the mountains at Floor | Not projected (the far field's march over tall relief is new). A reading, with the dump's scopes against `--source outdoor` | Phase 7 |
| §6 determinism | new vectors: 2D and 3D noise, the curve, the erosion, the eroded canyon, the mountains, each on both CI arms | Phases 1 to 4, 7 and 9 |

Part B's arithmetic at 1.5 km (the massif's slope, the bound's band of 6.8 to 8.2 chunk
layers, what each far field shows, the five-level table) is in the readings log,
["Part B's arithmetic at 1.5 km"](../logs/0123.md#part-bs-arithmetic-at-15-km): guesses until
Phase 7 reads them.

## Risks & open questions

- **The erosion description may not be enough** for a faithful clean reimplementation. Phase 3
  stops with what is missing, and the owner's answer stands: skip it, port nothing. The
  canyon and the mountains still gain the smooth noise, the curve and the slope materials.
- **Generation cost.** The 4x bar is a guess from arithmetic (Budgets). Phase 3 reads it
  before the canyon depends on it. Fewer erosion octaves at the canyon's scale is the first
  lever.
- **Overgrowth on the eroded canyon.** Plan 0114's rules read tops and lips. An eroded riser
  that is a slope, not a wall, changes where moss and stain land. Phase 5 judges it with the
  overgrowth on.
- **Tall relief and the far limit.** Peaks are cut at 1,024 m at Floor (the log's Part B arithmetic), so Phase 8
  judges the mountains fog-limited and `RELIEF` is picked at Phase 8b, with five levels.
- **The fifth clip level is a prerequisite plan of its own** (recommended; no fifth level
  here, as "does NOT do" says). It needs, in the engine:
  - `ClipResidency` levels 1 to 5 (today 1 to 3; Plan 0033 reads a fourth as a Rich candidate
    in its Phase 8 and lists "more than three levels" out of scope);
  - the edit overlay at levels 4 and 5: two more `ChunkMips` levels (16- and 32-voxel cells,
    4^3 and 2^3 cells a chunk), or a recorded limit that edits fold in to level 3 only. That
    is a choice with a rejected alternative, so an ADR or an amendment of ADR-0028;
  - the mirror's tables, the record reservation per level and its pressure term (ADR-0013),
    and, under whichever arm Plan 0033's brief 0 picks, a fifth indirect draw (ADR-0095) or a
    fifth level in the march's rule (ADR-0028);
  - the far limit at 4,096 m and Plan 0035's fitted fog to it;
  - a profile row: five levels as a Rich setting (ADR-0090), Floor staying at three.

  It is drafted at Plan 0033's brief 0 verdict and lands after Plan 0033 closes. Its
  mechanism depends on brief 0's pick (march or raster), unknown today; it is `svet-world`
  and `svet-render` work with a design choice and its own section 3 and Rich frame readings,
  while Part B is an apps trial with no engine change; and Plan 0033, in its render half,
  should not grow a level it lists as out of scope. The cost: this plan's close waits on it
  (Phase 8b). The owner's lever, if that wait grows long: close at Phase 8 with `RELIEF` at
  15,000 and hand Phase 8b's pick to the level plan's window.
- **The basin is one tuned picture so far** (seed 1, a toy shader). At 10 cm a hard bed is a
  ramp until the bed curve sharpens it, and the grid's eight directions may show. Phase 5 judges.
- **The bound must never lie.** A wrong `Uniform` is a hole or a slab in the world.
  `the_bound_never_lies` is a gate test, and the bound is computed from published constants
  (`MAX_SLOPE`, `Curve::range`, `Erosion::max_delta`), never from a sampled maximum.
- **Determinism:** `apps/terrain` is integer-only, like `apps/ruins`, so its vectors hold on
  both arms. The relief example's shading may use floats, since it writes an image, not a
  vector. `check-determinism.mjs` reads neither crate (only the engine's deterministic
  crates and the fly-through's generation files), and it does not look for a thread-local:
  the eroded canyon's guards are its order test on 4 threads, its vector on both arms and
  `the_pivot_store_changes_no_column`.
- **Drift found while drafting:** the backlog's "A horizon past 2 km" called the fifth clip
  level "1.6 m cells, about 4 km". Level `k` has `2^k`-voxel cells, so 1.6 m is the fourth
  level (reaching about 2.25 km), and the fifth is 3.2 m cells (about 4.5 km). Corrected in
  the backlog with this plan. The landscapes review keeps its wording as a record.

## What this plan does NOT do

- No rivers, lakes by drainage or waterfalls (the backlog's "Rivers and lakes by drainage",
  the consumer's source).
- No fifth clip level or horizon past 2 km (the backlog's entry; Phase 8 only asks whether it
  is wanted now).
- No biomes or terrain shape per region (the backlog's "Biomes beyond the planting"; ADR-0101's
  regions are untouched), and no climate fields.
- No node graph and no hot-reloaded parameters file (the backlog's "A node graph for terrain
  rules", and the rest of "A two-stage world source").
- No migration of the hills, the cave or the showcase off `ValueNoise`. Their vectors stand.
- No snow on trees or ledges by a decoration rule (the landscapes review's lever 2, a Plan
  0113 rule), no trees on the mountains, and no 3D density with overhangs. The 3D noise
  ships for later.
- No GPU generation, and no float noise anywhere a vector pins.

## What this removes

- **Phase 4c:** Phase 4b whole: its `bedded`, `folded` and `ragged` arms are never built.
- **Phase 6, if the window takes `carved`:** `Eroded` and its `--canyon` value, the channel
  noise and `carve`, `eroded_base`, the thread-local pivot store, the uniform riser and its
  curve, and the canyon's use of `Erosion` (which stays for Part B's slopes only and goes at
  Phase 9 unless that window picks it); `Terraced` with `value_fbm2` and its test arms
  (question 6) either way.
- **Growth, read at the part review (2026-12-05, `loc.mjs` against main):** code +1,954
  (`apps/terrain` +1,375, of it the basin 4c added after the draft's +250 to +300 guess;
  `crates/svet-world` +363; `apps/ruins` +216, not the guessed 60 under: the basin's sampling,
  bands and bed rows), tests +1,005; flags, settings rows and WGSL unchanged. Phase 6 removed
  299 code and 217 test lines. The caps were raised on the review's recommendation.

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the
readings log.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-02 | owner | 7, 8, 8b, 9, Budgets, Risks | Relief is 1.5 km (answer 4c), not 800 m: `RELIEF` 15,000, picked in `15,000..=20,000` at a new Phase 8b that waits on a fifth-clip-level plan of its own. Folded into the phases 2026-12-04. |
| 2026-12-04 | architect | 3, 4, 7, Budgets | Phase 3 gains a cost pass (pivots held per cell, then `i64` weights) and its done-when 6 becomes a same-batch ratio with the fallback order; the derivative test's stencil is +-2; octave rotation moves to Phase 4's eroded shape; Phase 7 reads the bound's wasted chunks. |
| 2026-12-04 | architect | 4, Risks | `Eroded` is its own gradient-noise field, so its band test compares it with its own base, not with `Terraced`, and the lake claim is its own test; the pivots live in a thread-local store in `canyon.rs` (`sites.rs` untouched), with a test that it changes no column; the phase names its `apps/terrain` files, the terrace curve's fixed points and the shape's `Z_LOW`/`Z_HIGH`. |
| 2026-12-04 | owner | 4b, 6 | Answers 6 and 7: `Terraced` goes at Phase 6; the bed table is drawn per seed. |
| 2026-12-04 | owner | 4b (new), 5, 6 | The first canyon window took `eroded` and found it mechanical: a new Phase 4b builds three variety arms (beds, rolling bedding, a warped channel), the window re-runs with today's `eroded` as the before, and Phase 6 deletes the unpicked arms. Part B's arithmetic moved to the readings log and the answered questions were shortened, for the size cap. |
| 2026-12-04 | architect | 4b, 4c (new), 5 | **Proposed, awaiting owner (questions 8 to 11), not decided:** after the owner's "doesn't look natural at all" and their two reference photos, Phase 4b is paused (its text moved to the readings log) and Phase 4c proposes a canyon carved by an erosion simulation over a bounded basin. The memo and its pictures (`live/proto/index.md`) are in the readings log. |
| 2026-12-04 | owner | 4b, 4c, 5, 6 | Answers 8 to 11, after the prototype pictures (picture 5): the simulated basin (ADR-0110), a 2 km square at 2 m cells in a plain plateau, about 120 m deep, built at world start from the seed, a cache file if that reads over 2 s. Phase 4c is the next dev phase and 4b is superseded; the window re-runs at the default profile beside the reference photos; the first window's `eroded` strength 2 is superseded by the basin. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to [`docs/plans/logs/0123.md`](../logs/0123.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: gradient noise in 2D, the hills both ways | dev | done; deviations: `MAX_SLOPE` 6.73x the value range (plan: about 5.2x); the relief test's oracle wording read as "faces away" ([log](../logs/0123.md#phase-1-gradient-noise-in-2d-and-the-hills-drawn-both-ways)) | 35c1d53e |
| 2: 3D noise and the curve | dev | done; deviations: the tangent limiter is Fritsch-Carlson's `[0, 3]^2` square, not the circle; held ends have zero tangents; a repeating curve's knots span under its period and a wrap segment joins the last knot to the first's image; no 3D slope constant; the test run narrowed to svet-world's lib and terrain ([log](../logs/0123.md#phase-2-3d-gradient-noise-and-the-curve)) | 2f6330e5 |
| 3: fBm, warp, erosion, the bound | dev | done; deviations: the filter's open constants chosen and the post's fade target, stacked fading, normalized and straight gullies, gully weight, rounding and ridge map left out; direction and fade read per pivot; no octave rotation; the bound takes `Curve::range`, not the curve's largest slope; the timing reading is the example's `--time`; cost pass (amended): pivots held per cell, `i64` weights, then the finest erosion octave dropped (ratio 4.004 to 4.008, then 2.37 and 3.56, loaded) ([log](../logs/0123.md#phase-3-the-cost-pass-and-the-ratio-amended-2026-12-04)) | c757e7dd |
| 4: the canyon's eroded shape | dev | done; deviations: done-when 1's far-cell bar unmet for `Eroded` (61 / 25 / 14 far cells at levels 1 to 3, terrace trenches on the channel floor) and kept a printed reading (Notes); the banner reads `ruins, eroded` (done-when 6 greps it), not `canyon eroded`, under the 9-row cap; `riser_pairs` counts pairs on different terraces; per-shape far-field box and overgrowth extent; files outside the list: `flythrough/src/cli/outdoor.rs` (the flag beside `--source`), `ruins/tests/overgrowth.rs`, `terrain/src/lib.rs`; bar 2.79x; the overgrown residency read loaded ([log](../logs/0123.md#phase-4-the-eroded-canyon-2026-12-04)) | 67a65a54 |
| 4b: variety by column tweaks | dev | superseded by 4c (owner, 12-04), not built | |
| 4c: the carved canyon (owner's yes 12-04) | dev | done; seed 1's build 1,116 ms median (loaded), no cache; carved 0.92x terraced a chunk; far cells 14 / 0 / 0 printed; deviations: Q8 build heights, a FIFO-bucket flood, routing every 4th pass, the bed sharpening in the column, test basins 256 and 512 cells in ruins; files outside the list: `ruins/src/overgrowth.rs`, `flythrough/src/cli/mod.rs`, the far-field harness; the prototype's flood bug and the retune ([log](../logs/0123.md#phase-4c-the-carved-canyon-2026-12-04)) | f8fc277e, c5fe0dcb |
| 5: the owner's canyon window | human | first window 2026-12-04: `eroded` over `terraced`, more variety asked ([log](../logs/0123.md#phase-5-the-first-canyon-window-and-the-variety-amendment-2026-12-04)); re-runs after 4c; second window 2026-12-04 on `carved`: "so much better", depth, beds, start-up, fill and the air view acceptable; found a flat lid on the plateau (the bed sharpening) ([log](../logs/0123.md#phase-5-the-second-canyon-window-carved-2026-12-04)); the fix accepted and carved picked, "go 123" 12-05 ([log](../logs/0123.md#phase-5-the-verdict-carried-forward-2026-12-05)) | 564ba7bb |
| 6: the canyon picks, Part A's merge | dev | done; main merged first (25664f77, then d5925442 as 50c4c07f); carved the only shape, `Terraced`, `Eroded`, `--canyon` and `value_fbm2` deleted, net -299 code and -217 test lines; far-cell bar asserted (0 far, 0 exempt); deviations: the far-field harness generates a chunk's margin around its box (11 face cells read far without it); the relief's value-noise arm and `--noise` went with `value_fbm2`; fixtures re-aimed; files outside the list: `apps/flythrough/src/{cli/mod,cli/outdoor,cli/parse,setup}.rs`, `apps/ruins/src/{lib,sites,preview}.rs`, `apps/ruins/examples/preview.rs`, `apps/terrain/{src/fbm,src/lib,src/relief,examples/relief,tests/relief}.rs`, `docs/development.md`, `scripts/budgets.json` (the `apps/terrain` entry) ([log](../logs/0123.md#phase-6-the-canyon-picks-as-defaults-and-part-as-merge-2026-12-05)) | dd0f2800 (wip), committed with this row |
| 7: the mountain source | dev | not built; moved to the mountains' plan at the close | |
| 8: the owner's mountain window | human | not run; moved to the mountains' plan at the close | |
| 8b: the mountains seen whole, five levels (amended 12-02) | human | not run; moved to the far-range plan at the close | |
| 9: the mountain picks, vectors, golden | dev | not built; moved to the mountains' plan at the close | |

### Notes

- Phase 4 done-when 1, the far-cell bar for `Eroded` (orchestrator, 2026-12-04, reversible):
  option (c). It stays a printed reading in this exploration phase (61 / 25 / 14 at levels 1
  to 3) and stays asserted for `Terraced`; the riser width is the owner's pick at the Phase 5
  window, and Phase 6 decides between exempting terrace trenches and the riser.
- Phase 6: `Eroded` is deleted, so the riser question closes; the bar is asserted for
  `carved` with no exemption beyond the flattened margin's.
- Leftovers from the second window (owner, 2026-12-05), not this plan's phases: the canyon's
  rock reads less red than the owner's reference; a black band below the horizon (Plan 0033). Both are in `docs/backlog.md`.
- **Part A's review (architect, fresh session, 2026-12-05):** clean on 7c46bf3b; Part A
  merges into main. ADR-0110 accepted with an Outcome; ADR-0102 stays proposed until the close.
  `Erosion`, `Pivots` with `over_with`, `ColumnBound`, `fbm2_damped` and `warp2` have no caller
  outside `apps/terrain` until Phase 7: Phase 9's close removes what Part B does not use.

### Close triggers

## Followups

- Promote the erosion filter into `svet-world` when a consumer outside these scenes asks
  (ADR-0102).
- Snow by altitude and exposure as a Plan 0113 decoration rule, over trees and ledges.
- `check-determinism.mjs` over `apps/ruins` and `apps/terrain`'s generation files, as it reads
  the fly-through's.

## Owner questions and answers (2026-12-02)

Drafted without the interview; answered 2026-12-02, which was the go. ADR-0102 stays
`proposed` until the close. The options not taken are in this file's history.

1. **One plan or two:** one plan; Part A (Phases 1 to 6) gets a mid-plan review and merges
   into main; Part B starts when its blockers land; the close review follows Phase 9.
2. **How the canyon takes the primitives:** an opt-in shape beside 0114's terraced canyon,
   the default only if the Phase 5 window picks it (0114's vectors re-pinned then).
3. **Where the consumer's terrain code lives** (not asked; the recommendation): a new
   `apps/terrain` crate, used by `ruins` and the fly-through.
4. **How tall are the mountains:** 1.5 km or more, not the recommended 800 m. They need the
   fifth clip level to be seen whole; Part B is written for it (Amendments).
5. **What the erosion may cost:** at most 4x the terraced canyon per chunk, bare; over that,
   fewer octaves first, then none.
6. **`Terraced` once a bedded shape is the default:** deleted at Phase 6 (owner, 2026-12-04).
7. **The bed table:** drawn per world seed, not one authored constant (owner, 2026-12-04).

8. **How the canyon gets its shape:** (B) a simulated basin the columns sample, Phase 4c
   (owner, 2026-12-04, from picture 5 of the prototypes); the first window's `eroded`
   strength 2 is superseded by it.
9. **The demo canyon becomes bounded:** a 2 km square at 2 m cells, plain plateau beyond.
10. **How deep:** about 120 m rim to floor.
11. **When the basin is made:** at world start from the seed, measured, with a cache file as
    the fallback over 2 s.
