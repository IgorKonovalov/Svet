# ADR-0101: Regions are seeded sites on a warped jittered lattice, and what a region plants is the consumer's mix

> **Status:** accepted 2026-12-03 (Plan 0122's close), with an Outcome
> **Date:** 2026-12-02
> **Related plan(s):** [Plan 0122](../plans/done/0122-tree-models-with-real-variety-size-classes-to-giants-and-a-first-region-map.md)
> (tree models with real variety and a first region map); extends
> [ADR-0091](0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)
> (the scatter over item tables)

## Context

The owner flew Plan 0116's grown trees on 2026-12-02 and asked for taller trees, some huge,
more variety, and "maybe this could be a good start for biomes". Variety that is the same
everywhere reads as noise, not as places. A forest of giants, a conifer stand and a glade read
as places only if the species mix and the density change across the world, in areas a walker
can cross in a minute or two (one to a few hundred metres).

ADR-0091's scatter gives each layer a density per column through the consumer's
`PlantSurface::sample`, which is a pure function of the column. Density can already vary by
place. The **species mix** cannot: a survivor plants an item picked by its hash with the
layer's fixed weights. Splitting each species into its own layer does not fix that, because
spacing holds within a layer only. Species in separate layers would need a cross radius between
every pair, and the earlier layer would always win.

Whatever decides "which kind of place is this column" must be pull-safe and integer. Any chunk
asks at any time, on any thread, and the answer must be the same as for its neighbours. It must
also answer at the far field's clip levels, because the far copies come from the same scatter.
It must work in an unbounded world without a list, which is ADR-0091's own finding against
placement lists. And it must name no gameplay: the engine does not know what a "conifer stand"
is.

The terrain reading (`docs/references/procedural-terrain-and-vegetation.md`, "Regions on a
jittered lattice") and Plan 0114's ruin sites already use the pattern that meets these terms:
decisions hashed per site on a coarse lattice, recomputed by each chunk for the few sites that
reach it.

## Decision

**`svet-world` gains `regions`: a partition of the plane into cells around seeded sites, one
per cell of a square lattice of `2^cell_log2` voxels, jittered inside its cell by a hash of
`(seed, cell)` and found after an optional integer domain warp (two `ValueNoise` fields offset
the query column). `Regions::sample(xy)` returns the nearest site, the second nearest, and the
column's distance in voxels to the bisector between them (the edge). All of it is integer: the
squared distances and the bisector distance `(|p - s2|^2 - |p - s1|^2) / (2 |s2 - s1|)`, with
`grow::isqrt` for the denominator. A site is a cell coordinate, a position and a hash. The
engine gives a site no kind. The consumer maps a site's hash, or its own fields read at the
site's position, to whatever it calls a region. `RegionSample::blend(band, h)` picks the second
site with probability `(band - edge) / (2 band)` inside the band and the first outside it, from
the caller's hash `h`. That is a dithered border, not a hard line.** The scatter gains one hook:
`PlantSurface::mix(layer, xy) -> u8` picks one of `Layer::mixes`, a list of weight vectors over
the layer's one item table. The default, mix 0, is the items' own weights, so every existing
planting is unchanged byte for byte. Spacing stays per layer whatever the mix. The engine picks
the item by hash under the mix's weights, and the consumer decides the mix per column, usually
from `Regions`.

## Consequences

### Positive
- A region is an identity: a site with a position and a hash. A consumer can centre a grove on
  it, read its own climate noise at its centre, or replace a hashed kind with a hand-placed one
  for a named site, as Plan 0114's ruins do with theirs.
- Pull-safe by construction. `sample` reads 25 site hashes and two noise samples and nothing
  generated, so a chunk and its neighbours agree at every level, near and far.
- Cheap. About 270 scatter samples per chunk across Plan 0122's five layers, at 25 hashes and
  distances each, is about 6 700 hashes a chunk (arithmetic). That is tens of microseconds
  against Plan 0116's 6.2 ms grown chunk.
- The mix hook changes no spacing and no existing hash. Plan 0116's pinned vectors and goldens
  stand under mix 0.
- The terrain, the ground cover and later the grass can read the same `Regions` the planting
  reads. One map decides the place, and each consumer system keeps its own table of what the
  place means.

### Negative
- Voronoi edges are straight between sites. The warp bends them, and with amplitude 0 the
  regions read as polygons. The warp's amplitude is a parameter the window picks.
- A region is one kind across its cell. There is no gradient inside it, such as trees thinning
  toward a meadow, unless the consumer adds one by edge distance or by its own noise. The band
  dithers a mix but does not blend sizes.
- Adjacency is random. A conifer stand can sit next to a giant grove with no transition the
  climate would give. The consumer can bias a site's kind by its own low-frequency field read
  at the site, which leaves that cost with the consumer.
- One more public module and one more trait method in `svet-world`, with a cross-platform vector
  to keep.

## Alternatives considered

### Alternative A: climate fields and a lookup table (temperature and moisture noise, a Whittaker-style table)

Two or more low-frequency noise fields per column, and a table from their values to a kind. It
gives natural adjacency and smooth gradients. It lost because regions have no identity and no
controlled size. A threshold on two noises gives slivers and blobs whose size the noise's
wavelength sets only loosely. There is nothing to centre a grove on, and every column pays the
fields where `Regions` pays one site search. Read at a site's centre, a climate field can still
pick that site's kind, so the chosen design keeps this option.

### Alternative B: no engine type; the consumer writes the region map inside `PlantSurface`

The minimal engine change is the `mix` hook alone. It lost because every consumer would
rewrite the same integer nearest-site search, warp, bisector distance and cross-platform
vector: the fly-through's hills, Plan 0114's canyon and the first consumer's delve. The search
is easy to get subtly order-dependent, and the vectors belong where the other determinism
vectors live. The consumer still owns everything with meaning.

### Alternative C: one scatter layer per species, density per region

This needs no hook: each species gets its own layer, and the region sets each layer's density.
It lost on spacing. Two species at full density in one place each keep only their own radius,
so they double-pack unless every pair carries a cross radius. The earlier layer always wins the
cross rule, so mixed stands lean to the first species, and the layer count grows with the
species list.

### Alternative D: a painted or listed map

An authored image or a list of regions. It lost on bounds: the world is unbounded, and ADR-0091
already rejected lists for planted content. A consumer that wants a painted area still has
`PlantSurface` and can override `mix` inside its painted bounds.

## Outcome

Plan 0122's close, 2026-12-03 (readings in `docs/plans/logs/0122.md`). The site search, the
bisector edge, the dithered blend and the `mix` hook hold as decided. Three details moved:

- **The cell is in voxels, not a power of two.** `Regions::cell` is a `u32` edge, not
  `cell_log2`, so the owner's lattice of 3072 voxels (307.2 m, Plan 0122's amendment) is
  expressible. The warp keeps its noise cell as a power of two.
- **Mix 0 is the items' own weights only when a layer lists no mixes.** A layer with
  `Layer::mixes` picks under `mixes[k]` for the surface's `k` (the last for any `k` past the
  list), so its mix 0 is its first listed vector. Every planting without mixes is unchanged
  byte for byte, as decided (Plan 0116's pins hold).
- **"Cheap" was the scatter's share, not the ground's.** A sample per scatter candidate stays
  cheap, but a consumer that also reads the region for every column's top voxel paid 1.1 to
  1.5 ms a chunk (Plan 0122 Phase 6). The consumer now looks a kind up once per square of
  columns when the square lies clear of every band by the warp's slope bound, exactly
  (`apps/flythrough`'s `block_kind`); the engine type is unchanged.
