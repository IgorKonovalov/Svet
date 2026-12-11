# ADR-0095: The far field's clip levels are rasterised as meshes into a depth prepass that bounds the compute march; the near field and every secondary ray stay marched

> **Status:** accepted 2026-12-11 (Plan 0033's close; the owner's pick in a window, 2026-12-06);
> supersedes ADR-0028's render clauses: a clip chunk mirrored as a chunk record, the level rule
> in the march, any ray taking the far field. Outcome below.
> **Date:** 2026-12-01
> **Related plan(s):** [Plan 0033](../plans/done/0033-far-field-clipmap-to-a-kilometre.md) ("Amended
> 2026-12-01 (architect, the owner's go): the far field's direction")
> **Claims:** the backlog's "A hybrid far field: raster the far LOD as meshes, march near" (the
> owner's agreed direction, 2026-11-20) and the rasterised-boxes arm of "A beam prepass".

## Context

ADR-0028 draws the far field by marching three clip levels of coarse cells, mirrored as chunk
records and packed bricks, with a level picked per point along the primary ray. Its own Negative
names the cost: a ray that reaches 1 km crosses about 50 chunk-sized cells of air, and a grazing
ray along terrain pays for every level it crosses at brick or cell granularity. The world half of
Plan 0033 (the clip levels, the source's coarse path, the half rule, the overlay, the clip
residency) merged into main on 2026-12-01 and is not in question here; this decision is about
how the cells are drawn.

The hit pass is already the slow adapter's largest stage with no far field at all. At 1080p the
RADV RENOIR reads 21.9 ms on the hills and 10.7 ms in the forest, of 53 and 44 ms frames
(`f8cbcb2d`, loaded); the RTX 3080 Laptop reads 2.33 and 1.21 ms of 6.7 to 6.8 ms. `docs/nfr.md`
section 2 records the RENOIR's primary rays as a miss with no lever left in the shipped
settings. The far field extends every horizon pixel's ray from 154 m to 1 km.

The owner leaned to a hybrid on 2026-11-20 and agreed it later that day: rasterise the far LOD
as meshes, march near. Raster is cheap where the march is dear (a quad's cost does not grow
with the ray's length) and dear where the march is cheap (meshing every 10 cm voxel costs
triangles, edit latency and a second copy beside the brick map), which is why only the far
levels are candidates: they are not edited at that scale (edits reach them as overlay patches,
one clip chunk at a time) and their cells are one to two pixels wide by construction.

ADR-0001 marches the world in compute and names no raster pass for geometry; the frame's three
render pipelines today draw the HUD, the loading screen and the present blit. Since ADR-0082 no
lighting ray is cast at a far face: the key light there is the column map's horizon (ADR-0079,
ADR-0084), and Plan 0033's brief 6 extends that horizon over level tiles built from the clip
chunks' tops. A raster far field therefore loses no shadow: the tiles come from the cells, not
from the drawing. ADR-0091 keeps far trees as cells (far copies) and holds cards as a trial.

## Decision

**The clip levels are drawn by one render pass before the hit pass, and the hit pass marches
the near field only as far as that pass's depth.** Each `Cells` clip chunk is meshed where it is
generated (the stream worker, beside the slot image of Plan 0107): its exposed cell faces,
merged by binary greedy meshing, packed as quads into a vertex pool that `svet-render` reserves
under ADR-0013 with bins like the brick pool's. The mirror holds no clip brick and no clip
record; a level's wrapped table window names each clip chunk's quad range. The pass draws the
levels' quads (one indirect draw a level over the frustum-culled clip chunks of its ring, the
vertices pulled from the pool) under the frame's jitter into a depth target and a `u32` record
(material, face, level) at the internal resolution, with its near plane at the first band's
start. The hit pass takes that depth as the ray's `t_limit` and adopts the raster record where
the near march ends without a hit, so the hit buffer holds one record a pixel as today and every
pass after it is unchanged. The level switch is per clip chunk (a level's chunk is drawn where
the finer level's ball does not guarantee it), not per pixel. The far normal is the quad's face.
A clip chunk is re-meshed when the overlay patches it.

The near field stays marched in compute, as does every secondary ray (the list lights' shadow
rays, the lamp's probes, the translucent walk, a traced reflection): no secondary ray has a far
field. On the Rich profile the clip bricks are also mirrored beside the meshes (owner,
2026-12-01), so a traced reflection sees the far field there; Floor and below keep the limit. Shading happens nowhere in the raster pass. The shader is WGSL and branches on no
backend; MSAA on the prepass is a setting read against stillness, not a default.

## Consequences

### Positive
- The far field's frame cost is quads drawn, not voxels crossed: a grazing horizon costs what a
  head-on one does, on the slow adapter most of all.
- The far field's VRAM is quads and level tiles instead of bricks and records: about 50 MB for
  three levels by arithmetic against 0.135 GB read for the marched levels (a guess until the
  spike reads it).
- The frame after the hit buffer is untouched: light, denoise, FSR 2 and aerial perspective
  read the same record; the column horizon over the levels is the same mechanism.
- Plan 0116's far-tree cards, if the owner picks them, are a draw in the same pass instead of a
  traced quad in the march.
- MSAA on the prepass is a stability lever the march cannot have.

### Negative
- A render pass draws world geometry for the first time: ADR-0001's marched world gains one
  bounded exception, and the frame has a second way to put a surface in the hit buffer.
- A second representation of the far cells, built from them and kept beside them; the mesher
  runs on the stream workers (tens of microseconds a chunk by Morley's figure, unread here) and
  again at every overlay patch.
- Below Rich, no secondary ray sees the far field: a traced reflection of a far ridge is the
  sky. Rich mirrors the clip bricks too, at their VRAM (owner, 2026-12-01).
- Micro-triangles: a riser quad of one cell at level 3's far edge is half a pixel and still
  rasterises as a 2 x 2 fragment quad; the fill cost at the horizon is per quad, not per pixel.
- The level switch is a hard edge per clip chunk that pops by up to half a cell as the ring
  passes, and a fade across it is a dither again.
- Stability is not raster's for free: one coverage sample a pixel aliases as one ray does. The
  spike reads both arms on the same rig before this decision stands.

## Alternatives considered

### Alternative A: the marched clipmap as ADR-0028 wrote it
One representation and one walk at every distance, any ray able to opt in. It loses if the
spike reads what the arithmetic says: the far march adds steps to every horizon pixel on an
adapter whose hit pass already misses its line by 3.5 to 7 times, and grazing rays pay for the
surface they skim. It is kept as the arm that costs nothing when off, and it wins if it meets
Plan 0033's bars on both adapters.

### Alternative B: a coarse beam prepass over the marched levels
A 1/8-resolution march of the levels that gives each ray a start distance; compute-only, no
mesher. It cuts the empty-space steps and not the grazing case, where the surface sets the
steps, and a tile's conservative minimum under-reaches at silhouettes. It is Plan 0033's fallback
if the raster arm is excluded on stillness and the march misses its cost bar.

### Alternative C: a global lattice, one plane per voxel slice rasterised and the voxel looked up per fragment
Morley's renderer. Rejected (backlog, 2026-11-20): it is a renderer in place of the march, with
the overdraw of every slice, for the whole world and not the far levels alone.

### Alternative D: mesh the near field too
Teardown-style meshed chunks everywhere. Rejected: every 10 cm voxel as triangles costs
triangles, edit latency on every carve and a mesh beside the brick map, where the compute march
already meets its line on the dev reference; the hit pass is 1.4 to 1.9 ms of a 7.8 ms frame on
the RTX in the near field.

### Alternative E: impostors or a rendered horizon for the far terrain
ADR-0028's Alternative C, which stands: not geometry, so no column tile and no edit shows.
Cards for far trees alone are ADR-0091's Alternative F, a trial setting.

## Outcome

**2026-12-11, Plan 0033's close.** The spike (brief 0) found no winner by its rules: the
two arms agreed on 100 % of the pixels. The owner picked the raster in a window (Plan 0033
Phase 13, 2026-12-06), and the march was deleted (Phase 14): about 400 code lines, 220 of them
WGSL, and 374.5 MiB of VRAM on the canyon. The raster draws the far field in every profile:
three levels to 1024 m, two to 512 m at Portable. The fly-through draws it on every source
with a coarse path.

Measured (brief 8, `e32d9012`, horizon view, loaded). The raster costs 1.2 ms on the RTX 3080
Laptop and 6.1 ms on the RADV RENOIR whatever the sun, as vertex work on sub-pixel quads. The
hit pass with it is 1.16 to 1.37 times its control on the RTX (3.22 to 3.34 ms, over the 3.0
ms line where the control is under it) and 1.31 times on the RENOIR. That is over the 1.15
this decision projected. The lever is fewer quads past level 1 (the backlog's "The hit pass
with no far field reads over its 3.0 ms line").

Two changes from the Decision as written:
- A level's start rule follows what is mirrored: an unmirrored finer chunk shows the coarser
  level (ADR-0028's Outcome).
- Back faces are culled, and each level is drawn from an overlap before its start, so the
  seam has no hole (Phase 11f-2).
