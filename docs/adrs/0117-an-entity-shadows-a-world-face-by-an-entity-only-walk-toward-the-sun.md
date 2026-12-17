# ADR-0117: An entity shadows a world face by an entity-only walk toward the sun

> **Status:** accepted (2026-12-13, at Plan 0140's close), with the Outcome below.
> **Date:** 2026-12-12
> **Related plan(s):** [Plan 0140](../plans/done/0140-entities-cast-sun-shadows-under-the-default-key.md)
> (builds it). Rests on ADR-0050 (the entity walk), ADR-0079, ADR-0082 and ADR-0084 (a world
> face's key visibility has no ray and no screen history) and keeps all four.

## Context

An entity casts no sun shadow on the ground under the defaults. The owner saw it in window 0133
(2026-12-12); the readings are in `docs/plans/logs/0133.md`, "The spiders' sun shadow". An
entity shadows a world face only through a ray the light pass casts with `ENTITY_SHADOWS`: the
list lights' shadow rays and the key ray. Since ADR-0079 and ADR-0082 a world cube face casts no
key ray under `key far column` (the default) or `key far baked`: its key visibility is the
column map's horizon or the baked record, read in the temporal pass with no screen history. The
horizon and the bake are built from the world alone and never see an entity (ADR-0050). Only
`KeyFar::Ray` casts the key ray at a world face, and that arm is the per-pixel disc ray ADR-0082
moved away from: one raw sample a frame once the screen history leaves (Plan 0133), and a world
march at every sunlit pixel.

The constraints. The image is stable first: no grain, no flicker at a moving shadow's edge. The
shadow follows the entity in the same frame, since an entity moves every tick. The mechanism
follows the physical one (the sun's rays stopped by the body, the disc's penumbra), not a drawn
blob. The frame's lighting line is 4.0 ms and the entities' headroom 2.6 ms (`docs/nfr.md`
section 2), and a frame with no entity pays nothing, as today (the `ENTITIES` false pipelines).

What makes this a decision: the world's key visibility deliberately stopped casting rays, and
an entity's shadow needs something that sees entities per frame. That is either a ray of some
kind at the world's pixels again, or a second representation of the entities as seen from the
sun, or the entities written into the world's own shadow source.

## Decision

At a world cube face where the light pass leaves the key light to the far estimate, the light
pass walks the entities alone from the face toward the sun: `entity_march` over the tree of the
entities' boxes, with no world march, along the disc's centre, with no random number. The
result is a factor in 0 to 1 that multiplies the face's shown key visibility in the same frame,
with no screen history. The tree is the bounds test: a pixel whose sun ray misses the root box
costs one slab test, and only a ray that enters a leaf's box marches a part's voxels. The edge
is either the hard silhouette or the disc's penumbra scored by the ray's closest pass by an
entity voxel (deterministic, as `walk.wgsl`'s approach score is for the world); the owner picks
by eye in Plan 0140's window. The world's key sources (the horizon, the record) are unchanged
and still never see an entity. An entity hit keeps its own key ray. `KeyFar::Ray` then answers
no question and leaves at Plan 0140's close.

## Consequences

### Positive
- An entity's sun shadow under the default key setting, in the frame the entity moves, with no
  history to lag or ghost.
- Deterministic per pixel and per frame: no grain to filter, the same answer on every frame of
  a still scene.
- No new target, pass or representation: the walk, the tree and the pool exist (ADR-0050).
- A frame with no entity runs the pipelines it runs today.

### Negative
- A walk at every sunlit world face while any entity is drawn. Its cost grows with how much of
  the view lies in the sun-swept volume of the entities' boxes; a crowd spread over the view
  makes the root box cover most pixels. A guess until Plan 0140's Phase 1 reads it.
- Two sources multiply at one face (the world's horizon, the entity factor), so the entity's
  edge and a tree's edge beside it can differ in softness.
- The edge is computed at lighting resolution; at the half lighting tier it is upsampled, and
  thin parts (a spider's legs) may alias. The window judges it.
- The shadow's length is capped by the key ray's length setting, and a far-field face (a clip
  level's hit) gets none.
- The sky term is untouched: an entity in shade or under an overcast sky darkens nothing under
  it.

## Alternatives considered

### Alternative A: a shadow map of the entities from the sun

Draw the entities' voxels into a depth target in the sun's frame each frame (one map over all
entities, or a tile per entity), and sample it with a filter at each sunlit world face. The
lookup is cheap and filtered. It lost because it is a second representation with its own
faults: a new pass and target (VRAM, a raster or a compute splat of every part), texel density
that falls as the entities spread, edges that crawl as an entity moves across texels, and a
bias term between the map and the voxels. The walk reads the same voxels the eye sees.

### Alternative B: entities written into the column map's horizon

Stamp each entity's boxes into the column heights the horizon reads, each frame. One source
would then shade trees and entities alike. It lost because the column map is a height per
column: it cannot hold the gap under a body on legs, its cells are coarser than a leg, and a
per-frame re-stamp makes the world's shadow source depend on entities, which ADR-0050 rules
out (the baked and far light never see an entity).

### Alternative C: `KeyFar::Ray` where an entity is near

Cast the full key ray (world and entities, a disc sample) only at pixels whose sun ray crosses
an entity's box. It lost because inside that volume the world's shadow would switch source, from
the horizon to a raw disc sample: a visible patch of grain that travels with the entity.

## Outcome

**2026-12-13, Plan 0140's close.** The Decision stands. What the plan read
(`docs/plans/logs/0140.md`):

- **The edge is the hard silhouette.** Both edges went to window 0140a; the owner: "no
  meaningful difference between soft and hard, use what is cheaper". The closest-pass penumbra
  left the tree. As built it was at most one model voxel wide, outside the silhouette.
- **The factor rides `vis_out`'s g under a tag in b** (`KEY_ENTITY`), and multiplies the far
  estimate the temporal pass shows; the key slot keeps the world's value. No new target,
  binding or pipeline, and a frame with no entity builds and runs what it did.
- **The root box does not cull as the Decision guessed.** At the plan's pose (straight down on
  the ring, the sun at 15:00) half of the sunlit pixels' rays enter the root box and over a
  third a leaf's, at 4 spiders and at the part cap alike. The sun's walk leaves at its first
  hit; the horizon skip and a length cap are in the backlog.
- **The cost.** The light pass's GPU p50 with the part cap full (36 spiders drawn), 1080p:
  1.10 to 1.13 times the row off on the RTX 3080 Laptop at Floor (3.04 to 3.53 ms against the
  4.0 ms line), 1.20 to 1.25 times on RADV RENOIR at Portable; read loaded under a CPU cap,
  indicative (`docs/nfr/02-frame-budget.md`).
- **`KeyFar::Ray` left**, with the tests that read its ray. The key ray at a world cube face
  is still cast on a frame whose history is invalid, on a sky-change frame, and under `key far
  baked` with the approach penumbra.
- **One frame without the shadow.** On a frame whose history is invalid a near face casts the
  key ray, runs no walk and shows the far estimate, so "in the same frame" does not hold on
  the first frame after a reset (the backlog, "Plan 0140's leftovers").
- **Not judged:** the low sun, and the edge against a tree's shadow in the owner's words.
