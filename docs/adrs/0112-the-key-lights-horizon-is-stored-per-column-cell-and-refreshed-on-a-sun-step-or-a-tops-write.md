# ADR-0112: The key light's horizon is stored per column cell and refreshed on a sun step or a tops write

> **Status:** proposed
> **Date:** 2026-12-08
> **Related plan(s):** [Plan 0033](../plans/0033-far-field-clipmap-to-a-kilometre.md) (Phase 7, brief 7b)

## Context

ADR-0079 and ADR-0082 made the column map's horizon the key light's smooth source wherever no
record or ray answers: inside the near window where a voxel is under 6 pixels, and, since Plan
0033's brief 6, at every hit of a clip level. ADR-0079 chose the horizon because it needs no
state: a walk over the column tops toward the sun, from the hit, every frame.

The horizon is world-space and still while the sun is. The hit is not. Plan 0033's brief 7a
(RTX 3080 Laptop at High, the owner's two eyes of window 0033g, a pan and a walk) read the far
slopes' shimmer in motion as the key light's term, through two factors that each follow the
jittered hit across a slope's staircase: the walk's answer and the gradient normal's cosine.
Either one held alone leaves 11 to 20 % of far pixels changing; both held, 1.65 and 1.84 %, the
albedo view's level.

The owner's direction on that reading (2026-12-08): "if we know that nothing is changed on
this slopes - not sun angle, not shadows, why do we do that? we should have some form of shadow
map already", then "storing and refreshing no sun/terrain change only is the way. we need proper
tracing only in near region", and, asked where the stored term stops, to extend it into the
near window now.

This is a decision because it gives the horizon state, which ADR-0079 chose it to avoid, and
spends VRAM and a refresh pass to do so.

## Decision

Wherever the column horizon is the key light's source, a pixel reads it from a term stored per
column map cell, not from a walk at its hit. The term is one `r32uint` texel beside the cell's
top, in the near column map and in each clip level's tiles: the key's visibility as a fraction
filtered over the cell, the depth under the cell's top to which the column still sees the sun,
and the normal of the tops' slope. A compute pass writes a tile's texels when the key light has
turned past a step since the tile's stamp or when a tops tile that can shadow it was written;
with the sun and the terrain still it does not run. A pixel takes the visibility and the normal
of the cells under it and the cosine from the live sun: one cell's as brief 7b built it, a blend
over the cells under the lighting pixel if brief 7c's readings name the cell's edge. The near window's record and ray keep answering
where they answer today (ADR-0082's sources and its hand-over stand); the term replaces only
the walk.

## Consequences

### Positive
- At a still sun and terrain the key term at such a pixel is a function of its cell alone: the
  jitter, a turn and a walk cannot change it, by construction.
- A pixel pays two loads where it paid a walk of up to 19 steps, and at a clip hit 26 normal
  lookups.
- A clip level's shading normal no longer reads the clip slots.

### Negative
- **Still per cell is not still per pixel.** Brief 7b read the far share in motion at 2 to 8
  times the held control's with one cell loaded per lighting pixel (run1's pan, RTX 3080 Laptop at
  High: 13.30 against 1.65 %): a cell is half a lighting pixel to two wide and steps against its
  neighbour, so the term's read needs a filter over the pixel's footprint (Plan 0033 brief 7c).
- **State to keep right.** A stale rule (the sun's step, the shadow strip of a written tile)
  that is wrong shows as a shadow that does not move or a strip that lags. The stale set has an
  exact CPU test; the strip is conservative.
- **VRAM:** 4 B a map cell: 27 144 192 B for three levels and 10 653 696 B for the near map at
  the fly-through's window of side 51, by arithmetic, not read on a device.
- **A running day is not free.** Each step re-walks every tile, 131 072 walks a frame under the
  pass's budget until the queue empties; at a step as fine as the sun's disc it never empties
  while the day runs.
- **Shadows move in steps** of the sun's step, tile by tile, unless the step is the disc's.
- **The normal is a heightfield's.** A wall, an overhang or a canopy from below gets its
  column's slope where it reads the term's normal; the near window therefore takes the stored
  normal only at a hit within a cell of its column's top.
- The term is float work on the GPU: it is not part of the deterministic world, and its tests
  are lavapipe's.

## Alternatives considered

### Alternative A: keep the walk at the hit and hold the hit still (a raster without jitter, a held normal)
What brief 7b first carried as arms. Brief 7a read each factor held alone: the far share rises.
A raster at one phase also costs FSR 2 its sub-pixel samples at far silhouettes, and a walk or a
turn still moves the hit across the staircase.

### Alternative B: a history of the key term per pixel
The cheap average ADR-0082 removed: it lags a shadow's edge after a move (Plan 0033's rule C),
restarts on disocclusion, and the owner's windows of 2026-11-21 read it as the slopes' wobble.

### Alternative C: a light-space shadow map (cascades to 1 km)
The usual form of "a shadow map". It needs a raster of the whole far field from the sun on
every sun move, its texels do not sit on world cells so its edges crawl as the cascades follow
the camera, and it holds no normal. The column tops are already a world-space height map; the
stored term is that map's shadow, addressed by the cells the pixels already resolve.

### Alternative D: the lit product, visibility times cosine, in one byte
Half the memory. The cosine would then step with the sun's step (up to sin 3 degrees = 0.052
at once on a grazing slope), and a cliff's face would be lit or dark whole, since one fraction
at the top holds no shadow line down the column.
