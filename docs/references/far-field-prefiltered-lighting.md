# Far-field prefiltered lighting: external sources

For Plan 0033's brief 7e and ADR-0112 (the owner's window 0033h: white dots on the far slopes,
the near and the far shaded differently; three briefs, 7c to 7e, each moved the far sun term's
read and none made it still). Collected 2026-12-09 by the orchestrator's research agent, at the
owner's request; his answer on it: "yes, prefiltered store is logical next step in my idea".

**None of these was opened by the architect.** Each entry is the research report's summary of
the source, **(not opened)** in this file's sense; a sentence marked **(from memory)** is the
architect's and was not checked against the text; so are the first names, years, venues and
subtitles the report does not give. Numbers marked **(derived here)** are ours. An entry marked
**(checked)** was read against the copy saved in the gitignored `docs/references/local/`
(2026-12-09), named in it.

## The principle the sources share

**Prefilter what you store, then sample it at the pixel's footprint.** A lighting value kept per
cell is piecewise constant. The jitter moves a pixel's sample across a cell's edge, or onto the
other facet of the same cell, and the value jumps. A stored quantity that is linear in the
surface under it (a lit value, an unnormalised mean normal, a visible fraction) can be averaged
into coarser cells and read with a linear filter; a unit normal and a yes-or-no visibility
cannot. Plan 0033's brief 7c filtered the second kind and brief 7d moved the point it was read
at: both left a choice per pixel between the top face, the skin and the wall.

## Sources

### 1. Shading in the surface's own space, mips of the lit result

- **"Object Space Lighting"**, Oxide Games (the Nitrous engine), 2016.
  <https://www.oxidegames.com/wp-content/uploads/2016/03/Object-Space-Lighting-Rev-21.pdf>, and
  **"Generalized Decoupled and Object Space Shading System"**, Oxide Games, 2022.
  <https://www.oxidegames.com/wp-content/uploads/2022/07/Generalized-Decoupled-and-Object-Space-Shading-System.pdf>.
  The surface is shaded into its own parameterisation, mips of the lit result are built, and
  the raster does a filtered lookup. **(Checked,** 2016, `oxide-2016-object-space-lighting.pdf`
  and `oxide-2022-decoupled-object-space-shading.pdf`: shading accumulates into a master shading
  texture, mips are computed on it, and the raster references it.) **The one idea taken:** the far raster looks light up; it
  does not compute it. Our parameterisation is the column map's cells, which the far field
  already holds per level.
- **"Rock-Solid Shading: Image Stability Without Sacrificing Detail"**, Dan Baker and Stephen
  Hill, SIGGRAPH 2012 Advances in Real-Time Rendering.
  <https://advances.realtimerendering.com/s2012/Ubisoft/Rock-Solid%20Shading.pdf>. Light at the
  base mip and build the mips from that; lighting evaluated unfiltered on a minified surface
  shimmers. **(Checked,** `baker-hill-2012-rock-solid-shading.pdf`: texture-space shading,
  "light at the base mip texture resolution and generate mipmaps"; highlights shimmer under
  object, camera or light motion.) **The one idea taken:** the far shimmer is aliasing of the lighting's inputs, so
  the cure is in what is stored, not in a history.
- **Object and texture space lighting**, a forum thread with Sebastian Aaltonen on virtual
  textured terrain. <https://forum.beyond3d.com/threads/object-texture-space-lighting.57676/>.
  Background for the above on terrain.
- **"Object space lighting as an alternative"**, a blog note.
  <https://kihx.blogspot.com/2016/03/object-space-lighting-as-alternative.html>. **The one idea
  taken, as a warning:** a store of lit results is re-shaded whenever the light moves, so the
  time of day is the cost. ADR-0112 keeps the cosine out of the stored bytes for this reason.

### 2. Normals that keep the appearance at a coarser level

- **"Mipmapping Normal Maps"**, Michael Toksvig, 2005.
  <https://www.researchgate.net/publication/220494180_Mipmapping_Normal_Maps>. Average the
  normals without renormalising; the shortened length is the spread of the normals under the
  texel. **(Checked,** `toksvig-2005-mipmapping-normal-maps.pdf`: the average of unit normals is
  shorter than unit length, and the shortening is used as a measure of their spread.) **The one idea taken:** a cell stores the mean normal of its surface with its length
  kept, so cells average into coarser cells and a linear filter over them is valid.
- **"LEAN Mapping"**, Marc Olano and Dan Baker, I3D 2010.
  <https://dl.acm.org/doi/pdf/10.1145/1730804.1730834>. First and second moments of the normal
  filter linearly and combine across layers. **(Checked,** `olano-baker-2010-lean-mapping.pdf`:
  filtering diffuse-shaded bumps can use the un-normalised mean normal, so our key term, a
  diffuse cosine, needs the first moment only.)
- **"Specular Showdown in the Wild West"**, Stephen Hill, 2011.
  <https://blog.selfshadow.com/2011/07/22/specular-showdown/>. A survey of the normal variance
  methods; background.
- **"Level-of-Detail for Production-Scale Path Tracing"**, M. Prus, C. Eisenacher and
  M. Stamminger, VMV 2015.
  <https://diglib.eg.org/server/api/core/bitstreams/67704986-a9f7-44a7-afe1-3fdeb6c6a267/content>.
  **(Checked,** `prus-eisenacher-stamminger-2015-lod-production-path-tracing.pdf`: a sparse voxel
  octree with averaged BRDF parameters and a normal distribution per voxel; shading builds a BRDF
  from the averaged parameters and evaluates it with a normal sampled from the distribution.)
  **The one idea taken:** a coarse cell's value is the area-weighted mean over the fine surface
  under it, walls included.
- **"Efficient Sparse Voxel Octrees"**, Samuli Laine and Tero Karras, I3D 2010.
  <https://users.aalto.fi/~laines9/publications/laine2010i3d_paper.pdf>. Coarse voxels carry
  filtered contours and shading attributes of their children; background for the same idea.

### 3. Sun visibility that filters

- **Horizon mapping**, Nelson Max, 1988 (no link in the report). The horizon angle per surface
  point and direction answers a shadow test with no ray. Our column horizon (ADR-0079) is this.
- **Terrain horizon angles**, Naty Hoffman and Kenny Mitchell.
  <https://www.farpeek.com/hoffmitch.pdf>. Horizon angles per terrain texel along the sun's
  path, compared softly. **(Checked,** `hoffman-mitchell-terrain-horizon-angles.pdf`: horizon
  angles stored per lightmap texel along the sun's arc, and a linear ramp across the sun's
  disc, Eq. 7.) **The one idea taken:** the compare is a ramp, so the stored
  visibility is a fraction and filters.
- **A heightfield visibility pyramid**, Snyder et al., 2008.
  <https://cim.mcgill.ca/~derek/files/hfvisib.pdf>. Horizon queries answered from a pyramid of
  the height field; background for the walk over the levels we already do.
- **Fourier horizon maps**, Fritsch et al., HPG 2025.
  <https://www.cg.cs.tu-bs.de/upload/publications/fritsch2025fchorizonmaps/fritsch2025fchorizonmaps.pdf>.
  The horizon as a few coefficients per texel that mip-filter. Not taken: our sun is one
  direction at a time, refreshed on its step.

### 4. The lookup's level follows the pixel's footprint

- **"Filtering Distributions of Normals for Shading Antialiasing"**, Kaplanyan et al., HPG 2016.
  <https://research.nvidia.com/sites/default/files/publications/NDFFiltering.pdf>, and
  Tokuyoshi and Kaplanyan, I3D 2019 (no link in the report). The filter's width is the pixel's
  footprint on the surface. **The one idea taken, with a caveat from the report:** the layer is
  chosen by the lighting pixel's footprint, and FSR 2's negative mip bias must not apply to the
  lighting lookup.

### 5. Shipped terrain: shading data per world tile

- **"Terrain Rendering in Far Cry 5"**, GDC 2018.
  <https://gdcvault.com/play/1025480/Terrain-Rendering-in-Far-Cry>; notes at
  <https://wolfand11.github.io/blogs/graphics/TerrainRenderingInFarCry5.html>. And **Ghost of
  Tsushima's streaming talk**, GDC 2021.
  <https://archive.thedatadungeon.com/ghost_of_tsushima_2020/documents/gdc_2021/ghost_streaming_gdc2021.pdf>.
  Far terrain reads world-space shading data stored per tile at the tile's level of detail.
  Evidence that the store per world cell is the usual form, not an invention.

### 6. Voxel engines (the report calls this weak evidence)

- **Teardown**: a world-space shadow volume. <https://acko.net/blog/teardown-frame-teardown/>,
  <https://blog.voxagon.se/2024/12/29/year-summary.html>.
- **Voxy and Distant Horizons**: light baked into the level-of-detail data when a chunk is
  converted. <https://modrinth.com/mod/i-see-your-chunks>.

## What the report recommends, and what we took

One prefiltered store per cell: on a sun or terrain change, each cell's sun term from the near
field's per-voxel normals and a soft visibility fraction over the cell's surface, walls
included; a lit value stored, not a normal and a bit; a mip chain over the clipmap levels; a
trilinear read at the pixel's footprint; the near tracer reading the same store at the
transition; a temporal neighbourhood clamp only as a backstop.

ADR-0112 takes all of it, with one change of form that sources 1 and 2 together ask for: the
lit value is kept as its linear parts (the mean normal per facing direction with its length,
the visible fraction, the shadow line's height), so its product with the live sun is the lit
value and the cosine never waits for a refresh.
