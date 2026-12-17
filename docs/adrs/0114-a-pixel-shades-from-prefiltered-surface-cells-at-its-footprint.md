# ADR-0114: A pixel shades from prefiltered surface cells at its footprint; its sample decides only the hit

> **Status:** accepted in part 2026-12-15 (Plan 0142's close): porous far copies; the surface cells rejected. Outcome below
> **Date:** 2026-12-11
> **Related plan(s):** [Plan 0137](../plans/done/0137-prefiltered-surface-cells-porous-far-copies-what-leaves.md),
> [Plan 0142](../plans/done/0142-band-reads-surface-cells-the-window-removals.md)

## Context

ADR-0112 gave the far field one rule: prefilter what you store, then read it at the pixel's
footprint. The owner asked for the same rule across the engine (2026-12-09: "the right
direction, both for performance and visuals ... maybe some parts of engine can be simplified
based on that (akin to fsr)").

The band between about 30 m and the far seam is where the rule is missing. There a voxel is
between two pixels and half a pixel wide, so each jittered sample of a pixel meets another
voxel and another face. The shading normal is recomputed at that voxel (`walk.wgsl`
`gradient27_normal`, 26 lookups or six mask words, in the hit pass and again in the light
passes), and the baked record is read through the face the sample happened to enter. On rock
the neighbours agree. On a sparse crown they do not, and the backlog holds what the owner saw
there: trees that wobble at 15 to 60 m, crowns that sparkle, shimmering streaks on distant
sunlit walls. Plan 0136 read the band as the largest share still changing at rest once the
lighting runs at full resolution.

Past the seam the opposite fault shows. A tree's far copy is its envelope, a solid sphere
reduced by the half rule, and from level 1 the crowns read as "smooth plastic domes" (window
0033k). A real crown is porous at every distance: its share of leaf to gap does not change as
you walk away from it.

This is a decision because the store costs VRAM and a bake pass with its own stale state, and
because a cheaper form exists (Alternative A) that uses no memory and fails on exactly the
surfaces the owner named.

## Decision

**The rule.** A pixel is a detector over its footprint. Wherever a world cell is under two
render pixels, what the pixel shades with (the normal, the weights of the baked record's
directions, the key's lit value) is read from a store of linear, sun-free quantities at the
footprint. The jittered sample decides one thing: which surface it hit. FSR 2 resolves edges;
the stores resolve shading. Over two pixels the crisp voxel and its face normal stay: that is
the look.

**Near window: surface cells.** `svet-render`'s mirror holds a tile of 64 cells of 2 x 2 x 2
voxels (the far field's level-1 cell size) for every full-detail brick that has a surface voxel
and lies inside the far seam, found through an index of 4 B a brick slot. A buried brick, a
uniform brick and the LOD-only ring, which the far field draws, hold none. A cell is 2 B: the
**mean of its surface voxels' 27-count gradient normals with the length kept**, the direction
in 12 bits and the length in 4 (the owner's answer of 2026-12-12 to Plan 0137's question 7:
sparse and near only, 2 B a cell where 4 B passes 150 MB, which the census reads in the cave
and the forest, so 2 B is the one format). The length
is the roughness: rock keeps it near 1 and shades as before, a leaf clump shortens it and
shades flat and matt, which is what a clump does at a distance (Toksvig). A pixel reads the
eight cells around its hit trilinearly and mixes from the face normal to the cell normal over
the range `look.far_normal` already names; a brick with no tile reads its face normal. A GPU
pass over the mirror writes a brick's cells when the brick or a neighbour within one voxel was
written, or when its chunk comes inside the seam; it does not run while the world is still.

**Far field: ADR-0112 stands.** The column store is the far field's surface and is not
changed. The near cells meet it at the seam at the same cell size.

**Porous matter keeps its coverage.** Which levels of a tree's far copy take the rule, and the
far quad pool that pays for it, are the owner's pick in Plan 0142's window (Plan 0137's answer
to question 8); the rule itself is this decision. A consumer marks an item's far copies porous
(`MipRule::Porous` in `svet-world`): a coarse cell is solid when a hash of its coordinate is
under the count of its solid children, so the solid share is the same at every level in
expectation. The decision is made once, in integers, when the copy is built, never per frame.
Rock and walls keep the half rule: a closed surface does not thin with distance.

**What is not stored:** a lit value, a unit normal, a yes or no visibility (ADR-0112's rule),
and anything `svet-world`, collision or the logic reads.

## Consequences

### Positive
- In the band, the shading normal and the record's direction no longer follow the jitter.
- The per-pixel gradient leaves the hit and light passes; it stays where a store is baked.
- A far crown has the near crown's density and a ragged outline, and the column store shades
  its uneven tops with short normals and its own shadows, with no change in the renderer.
- One handover rule by footprint, on a row that already exists.

### Negative
- **VRAM:** 128 B a near surface brick and 4 B a slot, under a ceiling of 150 MB (the owner,
  2026-12-12). From Plan 0137's census, as arithmetic until its Phase 2 reads the store: 14 MB
  in the ruins, 65 to 97 MB outdoors, 185 MB in the cave, with 1 to 11 MB of index. The
  ceiling is for scenes with a far field. The cave has none, so its whole full window is
  inside the seam: it takes what it reads, about 200 MB, inside `nfr.md` section 3's 3 GB
  (the owner, 2026-12-12, the plan's question 10). The first draft, 256 B on every live
  slot, read 346 MB on the hills and 717 MB in the cave against a guess of 70 and 110.
- **A coarse normal.** 12 bits of direction step by about 0.03 a component.
- **Tiles come and go with the eye.** A chunk crossing the seam bakes or frees its tiles.
- **A second bake with stale state.** A wrong stale rule shows as a normal that does not
  follow an edit. Until a brick's cells are written its pixels read the face normal.
- **Two stores of normals,** cells near and columns far, meeting at the seam.
- **Softer distant detail.** A cell's mean is smoother than a voxel's gradient; the owner
  judges it in a window.
- **Holes are geometry.** A porous copy merges into more quads than a solid one (on the forest
  2.27 times the envelope's at every level, 1.11 times with level 1 left solid; the far pool is
  9.5 M quads a level, 228 MB, since the owner's raise of 2026-12-12), on the pass that already
  misses its line on the RADV RENOIR, and a lit leaf beside a gap is the contrast
  Plan 0136 counted as dots. Both are read before the window.
- **No coverage blend.** The hit buffer holds one surface a pixel, so a half-covered pixel is
  still an edge for FSR 2.

## Alternatives considered

### Alternative A: the column store read inward, over the band
No memory and one store for the whole image. A column holds a top and four walls, so the
underside and flank of a crown, a trunk under it, an overhang and every cave wall get nothing:
the surfaces the backlog's entries are about, and the first consumer's whole world.

### Alternative B: a wider gradient at the hit
No state. It costs more lookups in every pass that needs the normal, and it is still centred
on the jittered voxel, so it moves with the sample.

### Alternative C: leave it to FSR 2 and the light's history
More frames of history average the noise. It is the second of settling after a turn the owner
named on 2026-11-26, and it re-decides distant things every frame, which he rejected.

### Alternative D: a coverage per cell, blended over what lies behind
The full form (aggregate G-buffer antialiasing, or a second hit layer). Shading is deferred
from one record a pixel; a second layer doubles the light passes' work for the pixels FSR 2
already resolves.

### Alternative E: stand-ins for distant trees (cards, impostors)
Plan 0116's Phase 6b tries cards past the seam and stays its own trial. In the band the owner
rejected simpler models, and a card serves trees only.

## Outcome

**2026-12-15, Plan 0142's close.** Accepted in part: the far half stands, the near half is
rejected on the owner's window.

- **Porous matter keeps its coverage: built and shipped.** The trees', shrubs' and logs' far
  copies are reduced under `MipRule::Porous` at every level (the fly-through's
  `trees::CANOPY_RULE`); the ground growth, a consumer's extra items, rock and walls keep the
  half rule. The envelope and the `--far-canopy` arms are gone. In window 0142a the owner read
  porous far crowns as trees ("distant trees looks great") and the envelope's and porous-far's
  as "not natural"; in window 0142b the grown woods' far crowns read as trees too. The far
  quad pool is 19.0 million quads a level, 456 MB at three levels; the far field's budget is
  0.65 GB reserved (the owner, 2026-12-15), read at 618.3 MB reserved and 559.6 MB live at
  its peak (Plan 0142's log). The price: `far raster` 2.27 (High) and 2.28 (Floor) times the
  envelope's on the RTX 3080 Laptop, and at the forest's vista every class of the error
  against the reference above the envelope's (band 2.32 times), accepted on the owner's eye.
- **Near window: surface cells, rejected.** Built by Plan 0137 and read by Plan 0142's Phase
  1, then removed: the store, its bake (`surface_bake.wgsl`), its index word and the hit
  pass's read. In the window the owner saw no shimmer under either arm ("band cells or voxels
  doesn't change much - use what is cheaper"), and a fresh start shades by the face normal
  for about 940 frames while the cells bake. The band keeps the per-voxel gradient normal, so
  the Decision's "the per-pixel gradient leaves the hit and light passes" does not hold.
- **The rule's other candidates.** The temporal mean of a store-lit key stays (removing it
  moved the motion tables); FSR 2's reactive mask lost its light term (inside the control's
  spread; a light change is FSR's rectification's); FSR 2's jitter takes 8 phases at every
  scale.
