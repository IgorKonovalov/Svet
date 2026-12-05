# Procedural canyons, mesas and strata: external sources, and the one idea we take from each

Read 2026-12-04 for Plan 0123's variety phase, after the owner's canyon window: the eroded
canyon "looks very mechanical and unnatural; more variety, more noise". This file says what
makes a canyon read as rock, which published techniques produce it, and what each costs in
this engine. The broader terrain reading is
[procedural-terrain-and-vegetation.md](procedural-terrain-and-vegetation.md); its filter
applies here unchanged: a technique must be a pure integer function of the seed and the
column (no neighbour read, no simulation over a grid), and it must have a coarse answer.

Costs are in gradient-noise samples a column. Plan 0123's Phase 3 read four octaves at 165 ns,
so one sample is about 41 ns on the RTX host CPU; the eroded canyon has room for about four
more under its 4x bar (a guess from Phase 4's 2.79x).

Each entry says how it was read: **read** (the page itself), **abstract** (the abstract and
what later papers say of it) or **secondhand** (a search summary only). Nothing below was
measured here.

## What the still shows, and what real canyon walls do instead

| the still (`--canyon eroded`, the overlook) | a Colorado Plateau wall |
|---|---|
| risers of one height, evenly spaced, all the way round | beds from a few decimetres to a hundred metres; no two neighbours alike |
| every riser the same profile | hard beds stand as cliffs, soft beds lie back as slopes; the profile is a staircase of unequal steps |
| bands dead level | beds dip a degree or two, roll gently, and step across faults |
| mesas as extruded blobs, one wall angle | a cap rock over a slope; alcoves, spurs and side canyons in plan |
| the floor pitted by the terrace rule | a flat wash of fill, cut banks at its edges |
| one colour | each formation its own colour; that is how the eye reads the bedding at all |

## Geology: the rules the look follows

- **Differential erosion: cliff formers and slope formers** (MiraCosta College's Colorado
  Plateau page; the Grand Staircase and Malgosa Crest articles; secondhand). Sandstone and
  limestone stand as cliffs and cap the plateaus; shale and mudstone weather back into slopes.
  The Grand Canyon's wall is the alternation: Coconino cliff, Hermit slope, Esplanade bench.
  Bed thickness sets the cliff's height and the bench's width. **Take:** a bed table where
  each bed has a thickness and a share of it that stands as a cliff. **Cost:** none in noise;
  it replaces the uniform riser curve with a longer one.
- **Scarp retreat** (Wikipedia, "Scarp retreat"; read). A hard cap protects the cliff; the
  soft rock under it erodes, the cap is undermined and a section falls. In dry climates the
  near-vertical face is 10 % to 75 % of the scarp's height and the rest is a debris-covered
  rampart. A thick, strong cap gives a tall cliff; a thin one a low cliff that retreats fast.
  **Take:** the cliff share of a bed is a per-bed number in that range, not one constant; and
  the slope under a cliff is the apron, so a slope former directly under a cliff former gives
  the debris apron with no talus pass. **Cost:** none.
- **Talus angle** (Wikipedia, "Scree"; ASU course notes; an encyclopedia entry; secondhand).
  Debris lies at about 30 to 40 degrees, often gentler and concave toward its foot. **Take:**
  the canyon's raw wall, before the beds, should stand near that angle, so slope formers read
  as slopes; today's channel ramp is far steeper, which is why every wall is one cliff. No
  figure is pinned: the owner's window picks the ramp. **Cost:** a constant.
- **Dip, folds and faults** (University of North Texas course notes on landforms on tilted
  strata; secondhand). Level beds give mesas and stepped canyons; a slight dip gives cuestas,
  with benches that climb along a wall; a fault offsets every bed at once. **Take:** a dip
  plane and a gentle roll on the bedding. A fault (a step in the same offset across a line)
  is the next lever if the bands still read ruled, not taken now.
- **Hoodoos, alcoves and overhangs.** They need a resistant cap over a column of soft rock in
  3D. Not reachable from a heightfield; Plan 0123 lists 3D density as out of scope.

## Techniques

### Strata as a lookup by height

- **Minecraft's badlands bands** (the Minecraft Wiki, "Badlands"; read; a community page).
  Each world holds a pool of 192 terracotta layers; a voxel's colour is
  `layers[(offset(x, z) + y) % 192]`, where a low-frequency noise shifts the lookup by up to 7
  blocks a column. One table, one noise sample, and the cliffs read as bedded and gently
  rolling. The bands are colour only: the shape does not know them. **Take:** the exact
  pattern, for shape and colour both: a voxel's bed is the table's entry at `z - w(x, y)`.
  **Cost:** one low-frequency sample a column, a table lookup a voxel.
- **Houdini's HeightField Terrace, and SideFX's "Terracing" guide** (read). The node takes a
  step ramp so steps differ in height, and outputs mesa and cliff masks. For folded or tilted
  terraces the guide's workaround is: subtract a low-frequency pattern from the height,
  terrace, add the pattern back; a linear pattern tilts the terraces. **Take:** that identity,
  `ground = S(raw - w) + w`: the offset `w` warps and tilts the beds and cancels out of the
  height, so no bound moves by it. **Cost:** the same sample as the colour lookup's.
- **vale, issue 338, "Give each height layer strata that erosion cuts at different rates"** (a
  hobby project's design note; read; unverified). Hardness is looked up at the rock depth,
  `height - displacement`, in alternating hard and soft bands, with one contrast setting. It
  expects stepped valley sides on flat strata and cuestas on tilted ones. **Take:** only the
  confirmation that the displacement idea carries shape as well as colour.
- **Beneš and Forsbach, "Layered Data Representation for Visual Simulation of Terrain
  Erosion", SCCG 2001** (abstract). Each cell of a heightfield holds a stack of strata, one
  material each, between a bare heightfield and voxels in cost; thermal weathering runs on it
  with a talus angle. **Take:** the vocabulary (a column is a stack of beds). Our stack is the
  same table everywhere, displaced, so nothing is stored a cell. The weathering pass itself is
  a grid simulation and fails the filter.
- **Peytavie, Galin, Grosjean and Mérillou, "Arches: a Framework for Modeling Complex
  Terrains", Eurographics 2009** (abstract). Material stacks with air and water layers, an
  implicit surface over them, sculpted by tools; stabilisation moves loose material between
  neighbouring stacks by an angle rule. It is how overhangs and arches are authored.
  **Rejected here:** authored and simulated, bounded maps. It is the reference when a consumer
  asks for arches.
- **Paris, Galin, Peytavie, Guérin and Gain, "Terrain Amplification with Implicit 3D
  Features", ACM TOG 2019** (abstract). A resistance function built from strata, warp-made
  folds and fault lines decides where erosion primitives carve a cliff, giving stratified
  overhanging cliffs and hoodoos. **Take:** the resistance field as noise-perturbed strata
  plus a warp plus faults is the same recipe as above, in 3D. **Rejected here:** the 3D
  carving; it is the reference for a later overhang plan.
- **"Procedural Method for Fast Table Mountains Modelling in Virtual Environments", Applied
  Sciences 9(11), 2019** (secondhand; the page refused the fetch). A heightfield with hardness
  a point that brakes a gradation factor, aimed at the eroded look without simulating erosion.
  **Take:** nothing new over the bed table; listed so the next reader does not search for it
  again.

### The plan shape: warp

- **Inigo Quilez, "Domain Warping"** (iquilezles.org; read). `f(p + s * g(p))` with `g` an
  fBm turns round blobs into folded, flowing shapes; the article warps by four units of its
  noise's cell and nests the warp once more. The intermediate warp vectors can drive colour.
  **Take:** one warp on the channel noise's sample position, by `terrain::Warp`, which exists
  and carries the Jacobian, so the erosion still reads a true gradient. The warp makes spurs,
  alcoves and narrows from the smooth channel. Nested warp is not taken (twice the cost for a
  look nobody has asked for). **Cost:** two samples a column.
- **Quilez's derivative fBm** (already in the terrain reading). Slope-damped octaves are in
  `apps/terrain` as `fbm2_damped`; the canyon does not use them. Not taken now: they smooth
  steep ground, and the complaint is too little detail, not too much.

### Erosion that makes the walls

- **Cordonnier, Braun, Cani, Beneš, Galin, Peytavie and Guérin, "Large Scale Terrain
  Generation from Tectonic Uplift and Fluvial Erosion", Eurographics 2016** (abstract). An
  uplift map and the stream power law, solved implicitly over a stream graph, give ranges with
  dendritic valleys. **Rejected here:** it solves over the whole domain, so it is not local.
  It is the reference for a baked region map, if a consumer ever bakes one.
- **Galin et al., "A Review of Digital Terrain Modeling", Eurographics 2019 STAR** (in the
  terrain reading). Its sorting holds: only the procedural family is local. Thermal erosion
  (talus by moving material to lower neighbours until the talus angle holds) is in its
  simulation family, so a true talus pass is out; the apron comes from the bed table instead.
- **runevision, "Fast and Gorgeous Erosion Filter"** (in the terrain reading; Plan 0123's
  filter). It stays. Its gullies fade on flat ground and show on slopes, so slope formers are
  where it will be seen once the walls lie back.

### Read again after the owner's verdict and photos (2026-12-04, the decision memo)

The filter at this file's head (no simulation over a grid) is what the owner's second verdict
puts in question; these entries are what a baked or start-up map would stand on.

- **Braun and Willett, "A very efficient O(n) implicit and parallel method to solve the stream
  power equation governing fluvial incision and landscape evolution", Geomorphology 180-181,
  2013** (abstract and highlights; secondhand for the algorithm). Cells are ordered from the
  outlets upstream; with the slope exponent at 1 the implicit step is one division a cell,
  stable at any time step. Landlab's notes add the caveat: only the steady state is
  independent of the step, and knickpoints smear. **Take:** the update
  `h = (h + F h_receiver) / (1 + F)`, `F = K area^m dt / distance`, with `m = 1/2` so the
  integer form needs `isqrt` and no power.
- **vault80, "Stream-power heightmap erosion in Three.js"** (read). A 512 grid: steepest-descent
  drainage, the implicit incision low to high, a little uplift, then thermal erosion past a
  talus angle and droplets on steep faces only. The author's finding is ours: droplets "only
  scratch a slope, they never build that network"; the stream power pass builds it. A large
  coefficient erases the valley. **Take:** the pass order, and the warning.
- **Cordonnier et al. 2016** (above) is the same law at range scale; no longer "rejected here"
  if the owner takes the memo's option B, where the domain is one bounded basin.
- **runevision, "Fast and Gorgeous Erosion Filter", read again for its limits** (read). It
  needs a height and a gradient and fades on flat ground; each octave's gullies bend the slope
  the next one reads. The post says its drainage lines are "interpolated stripes" that "cannot
  consistently produce unbroken lines" and may stop halfway down a slope, and that the fade
  target by altitude "is indeed not robust in the general case". MPL-2.0. Lineage: Clay John's
  "Eroded Terrain Noise" (2018), Felix Westin (Fewes, 2023). **Take:** it decorates slopes
  (Part B's flanks); it does not make a drainage network, which is what the canyon lacks.
- **runevision, "Phacelle: Cheap Directional Noise"** (secondhand; the blog's 2026 archive and
  a port's comments). The filter's stripe function published alone: stripes aligned to an
  input direction, the name from "phase" and "cell". Nothing to take beyond the filter.
- **The owner's two photos of the Grand Canyon** (`docs/references/local/canyon/`, not in the
  repository). The target: a jointed caprock rim, cliff bands over debris slopes in unequal
  beds, side gullies and spurs at every scale, an inner gorge with a river, isolated stepped
  buttes, colour by layer, plants on benches, ridges paling into haze.

## What Plan 0123 takes, ranked by look for cost

1. **Beds.** A table of beds (thickness, cliff share, a rock row) replaces the uniform
   riser; the channel's ramp lies back toward a talus slope so slope formers are slopes; the
   channel's floor skips the beds. Answers the equal bands, the single riser profile, the one
   colour and the pitted floor. No new noise sample.
2. **Bedding that rolls and dips.** The lookup offset `w`: one low-frequency octave and a
   plane. Answers the ruled, level bands. One sample.
3. **A warped channel.** `terrain::Warp` on the channel's sample position. Answers the blob
   mesas. Two samples.

Parked, in order: a fault line in `w`; a hash dither of the rows at a bed's boundary; the
nested warp; cap rocks and hoodoos (3D).

## Sources

- Scarp retreat: <https://en.wikipedia.org/wiki/Scarp_retreat>; scree:
  <https://en.wikipedia.org/wiki/Scree>
- Colorado Plateau: <https://gotbooks.miracosta.edu/geology/regions/colorado_plateau.html>,
  <https://en.wikipedia.org/wiki/Grand_Staircase>, <https://en.wikipedia.org/wiki/Malgosa_Crest>
- Tilted strata: <https://sites.geography.unt.edu/~williams/geog_3350/examreviews/diastrophism2.htm>
- Minecraft badlands: <https://minecraft.wiki/w/Badlands>
- Houdini: <https://www.sidefx.com/docs/houdini/heightfields/terracing.html>,
  <https://www.sidefx.com/docs/houdini/nodes/sop/heightfield_terrace.html>
- vale issue 338: <https://github.com/zachhannum/vale/issues/338>
- Beneš and Forsbach 2001:
  <https://www.cs.purdue.edu/cgvlab/www/resources/papers/Benes-2001-Layered_data_representation_for_visual_simulation_of_terrain_ero.pdf>
- Arches 2009: <https://perso.liris.cnrs.fr/eric.galin/Articles/2009-arches.pdf>
- Paris et al. 2019: <https://hal.science/hal-02273097v1>
- Table mountains 2019: <https://doi.org/10.3390/app9112352>
- Quilez, domain warping: <https://iquilezles.org/articles/warp/>
- Cordonnier et al. 2016: <https://www.cs.purdue.edu/cgvlab/www/publications/cordonnier2016large/>
- Braun and Willett 2013: <https://www.sciencedirect.com/science/article/abs/pii/S0169555X12004618>;
  Landlab's eroder: <https://landlab.readthedocs.io/en/latest/generated/api/landlab.components.stream_power.fastscape_stream_power.html>
- vault80: <https://vault80.com/blog/eroding-a-heightmap/>
- runevision, the erosion filter: <https://blog.runevision.com/2026/03/fast-and-gorgeous-erosion-filter.html>;
  the 2026 archive (Phacelle): <https://blog.runevision.com/2026/>
