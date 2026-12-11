# ADR-0112: The key light's horizon is stored per column cell and refreshed on a sun step or a tops write

> **Status:** accepted 2026-12-11 (Plan 0033's close), as revised 2026-12-09; Outcome below
> **Date:** 2026-12-08 (the stored format and its read revised in place 2026-12-09: the prefiltered store)
> **Related plan(s):** [Plan 0033](../plans/done/0033-far-field-clipmap-to-a-kilometre.md) (Phase 7, briefs 7b to 7e)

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

Brief 7b stored, per column cell, what the walk and the normal lookup had computed at a hit: a
visibility, a lit depth and the unit normal of the tops' slope. That is still per cell and not
per pixel. Three briefs then moved the read (the log's "Bar 6", "Brief 7d", "Window 0033h"): 7c
filtered it over four cells, 7d read it at the pixel's centre ray, 7e planned a fix per fault.
The far share at rest stayed 52 times the held control's, the jitter its only per-frame input
and the far normal its largest carrier, and the owner's window 0033h showed white dots on dark
far faces and a far cliff shaded unlike the near one beside it. In each a far pixel still picks
one of three answers by where its jittered sample lands: the top face, the terrain's skin, or
the wall below.

The owner asked for research (`docs/references/far-field-prefiltered-lighting.md`). Its
principle: prefilter what you store, then sample it at the pixel's footprint. His answer
(2026-12-09): "yes, prefiltered store is logical next step in my idea".

This is a decision because it gives the horizon state, which ADR-0079 chose it to avoid, and
spends VRAM and a refresh pass to do so; and because the stored form decides whether a filter
over it means anything.

## Decision

Wherever the column horizon is the key light's source, a pixel reads the key's lit value from a
**prefiltered store** kept per column map cell, in the near column map and in each clip level's
tiles. It computes nothing at its hit and chooses nothing by its hit.

**What a cell stores.** A cell's surface is its top and the walls its column shows toward each
of its four sides. Per facet class (up, and the four horizontal directions) the cell holds the
**mean of its surface's normals with the length kept**, the normals being the near field's own
rule (the 27-count gradient of `walk.wgsl`) applied to the layer's own cells in the mirror: a
voxel in the near map, a level cell in a level. Beside them: each wall's area, the **visible
fraction** of the key's disc over the cell's top (the horizon's soft compare, widened over the
cell), and the **height of the shadow line** down the column. Every one of these is linear in
the surface under the cell, so cells average into a coarser cell and a linear filter across
cells and layers is exact for the lit value. At most 16 B a cell.

**The lit value** of a facet class is its visible fraction times the dot of its mean normal
with the live sun, clamped at 0. The store is the lit value with the sun's direction left out,
which is the one factor that changes every frame of a running day: the cosine is always the
live sun's, as the near field's is, and only the visibility waits for a refresh.

**The read.** A pixel takes the store **trilinearly at its lighting pixel's footprint**:
bilinear over the cells of the finest layer whose cell spans the footprint, mixed toward the
next coarser layer, the layers being the mip chain (the near map, the three levels, and two
coarser mips over the last level). The facet classes are weighed by their area as the pixel's
view direction sees it, which is smooth across the screen and does not depend on which face
the jittered sample met; a wall's visible fraction is the share of the footprint's height that
lies above the shadow line. Where a face is wider than the footprint (near the handoff) the
weight moves, by the same footprint ratio, to the class of the face the record holds. The
shading normal the sky term and the denoiser use is the same weighted mean, normalised. FSR
2's negative mip bias does not apply to this lookup.

**The refresh.** A compute pass writes a tile when the key light has turned past a step since
the tile's stamp, or when a tops tile that can shadow it was written (the stale set, unchanged).
A sun step rewrites only the visible fraction and the shadow line, one horizon walk a cell; the
normals and areas are rewritten only for a tile whose own cells or neighbours changed. With the
sun and the terrain still the pass does not run.

**The near field** keeps its record and its ray where they answer today (ADR-0082's sources and
hand-over stand). Where the horizon answers inside the window, a near hit reads the store's
visibility for its own face. Over the handoff's band it may mix its own lit product toward the
store's lit value, so both sides of the seam read one source (Plan 0033 brief 7e, step iii).

A temporal neighbourhood clamp on the far key is a backstop only, not built unless the bars
miss with the store in place.

## Consequences

### Positive
- At a still sun and terrain the lit value at a far pixel is a continuous function of where it
  looks: no branch flips under the jitter, so there is no bright lip among dark wall pixels.
- The far cell is a simplified copy of the near surface under it: the same normal rule, averaged.
- The cosine is live: a sun step moves shadow edges only, which the owner judged over a day in
  window 0033h ("the far shadows look fine at every time of day").
- A pixel pays loads and no walk, and a clip level's shading normal reads no clip slot.
- The Sobel normal, its octahedral bits, the three branches at a hit and the 4-cell filter of
  normals leave the tree.

### Negative
- **VRAM:** 16 B a cell where brief 7b spent 4: 151 191 552 B over the near map and three
  levels at the fly-through's default windows, and 11 310 080 B for two mips over the last
  level; 162.5 MB against 37.8, by arithmetic, not read on a device.
- **The bake reads the mirror**, not only the tops: a gradient over 26 neighbours per surface
  cell, for each tile a write stales. A guess: within the pass's budget, since a sun step skips it.
- **Masking is ignored.** The class weights take each facet's projected area and not what a
  nearer facet hides. A guess that this does not show past the handoff.
- **A column is still a column.** An overhang or a canopy seen from below reads its column's
  facets (given up by the owner, 2026-11-26).
- **State to keep right.** A stale rule that is wrong shows as a shadow that does not move or a
  strip that lags. The stale set has an exact CPU test; the strip is conservative.
- **Shadows move in steps** of the sun's step, tile by tile, unless the step is the disc's. A
  running day re-walks every tile each step, 131 072 walks a frame until the queue empties.
- The store is float work on the GPU: it is not part of the deterministic world, and its tests
  are lavapipe's.

## Alternatives considered

### Alternative A: keep the walk at the hit and hold the hit still (a raster without jitter, a held normal)
What brief 7b first carried as arms. Brief 7a read each factor held alone: the far share rises.
A raster at one phase also costs FSR 2 its sub-pixel samples at far silhouettes, and a walk or a
turn still moves the hit across the staircase.

### Alternative B: a history of the key term per pixel
The cheap average ADR-0082 removed: it lags a shadow's edge after a move (Plan 0033's rule C),
restarts on disocclusion, and the owner's windows of 2026-11-21 read it as the slopes' wobble.
The research keeps it only as a clamp behind a prefiltered store.

### Alternative C: a light-space shadow map (cascades to 1 km)
The usual form of "a shadow map". It needs a raster of the whole far field from the sun on
every sun move, its texels do not sit on world cells so its edges crawl as the cascades follow
the camera, and it holds no normal. The column tops are already a world-space height map; the
store is that map's shadow, addressed by the cells the pixels already resolve.

### Alternative D: the lit product as one scalar per cell (or per facet class)
The literal form of "a lit value", a quarter to a half of the memory. The cosine would then
step with the sun's step (up to sin 3 degrees = 0.052 at once on a grazing slope) while the
near field's cosine is live, so the handoff would show a seam whenever the sun moves; a step
fine enough to hide it never lets the queue empty in a running day. One scalar a cell also
lights a cliff's face with its top's value when seen from the side. The mean normals are the
same lit value with the sun factored out.

### Alternative E: a unit normal, a visibility and a lit depth per cell, filtered at the read (briefs 7b and 7c, as built)
A unit normal and a point visibility are not linear in the surface, so a bilinear blend of
them is not the surface's lit value, and the read had to pick a branch (up face, skin, wall)
by the jittered hit. Read on the RTX 3080 Laptop at High: the far share 1.63 to 6.13 times the
held control's moving and 52 times at rest; the owner's window 0033h found the dots and the
near-against-far difference on this code.

### Alternative F: the same term read where the pixel's centre ray meets the face (brief 7d)
Built, missed and reverted: it holds the read's point still, but the face and its branch are
still the jittered record's. It read worse than 7c on every cell (rest 4.47 against 4.30 %) and
broke 7b's exact test.

### Alternative G: a fix per fault on the same term (brief 7e as first written)
Fill a missed pixel from a neighbour's plane, ramp the skin and wall branches over one cell,
drop a default tap, clamp a sky sample, take the wall's normal from two layers. Each is a
patch at one place where a value is chosen per pixel, and the three briefs before it moved the
read without converging. The store removes the choice.

## Outcome

**2026-12-11, Plan 0033's close.** The prefiltered store stands as revised on 2026-12-09:
- a 16 B `rgba32uint` texel per map cell over the near map and the three levels;
- two mips over level 3;
- one read per far pixel at its footprint;
- refreshed only on a sun step or a tops write.

The near window reads the same store (Plan 0033's answer 15). `look.far_sun_step` stays as the
engine's row for a consumer's real-size sun (owner, 2026-12-09). The store is 162.5 MB by
arithmetic (Plan 0033's Budgets table) inside the far field's VRAM reading (ADR-0028's
Outcome). One change in the drain: the fly-through runs the queue to empty when the far field
is placed, at the pre-roll's end, over what is mirrored then. Chunks that arrive later are
marked and computed by the per-frame pass, never-computed tiles first.
