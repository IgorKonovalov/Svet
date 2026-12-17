# ADR-0116: The far field fills coarsest level first and in view first, and draws no face beside an absent clip chunk

> **Status:** accepted (2026-12-13, at Plan 0139's close), with the Outcome below.
> **Date:** 2026-12-12
> **Related plan(s):** [Plan 0139](../plans/done/0139-far-field-fills-fast-with-a-stable-stand-in.md)
> (builds it). Rests on ADR-0028 and ADR-0095 and keeps their levels, meshes and ring rule. It
> reverses one recorded choice, "the far field holds no start-up stage" (Plan 0033's close,
> `docs/nfr.md` section 7), and replaces the uniform chunks' neighbour meshing.

## Context

The owner's window of 2026-12-12 (ruins at Floor, the stills under
`~/Work/svet-live-archive/owner-stills/plan-0136/`): the far field took over a minute to fill,
and while it filled the far slopes showed giant streaked columns, flat blue faces and dark
holes. The owner's rules are that nothing waits a minute and that the image is stable while
work is in flight.

Three facts from the tree, each read in the code and none yet timed (Plan 0139 Phase 1 times
them):

- **The two queues disagree.** The mirror uploads the coarsest level first (`FarState::order`,
  `gpu_world/far.rs`), so that a finer clip chunk not yet arrived has a coarser one to show. The
  streamer that generates the clip chunks does not: `ClipKey` (`stream/clip.rs`) orders by ring,
  then by distance, with no level term and no view term, and a worker takes a clip job only
  after every near job, the LOD-only ring included. The mirror cannot upload a coarse chunk that
  does not exist yet.
- **A resident clip chunk draws its sides.** A `Cells` clip chunk is meshed alone, its
  neighbours as air; a uniform solid one is meshed against its neighbours with an absent one as
  air (`mesh_alone`, `mesh_beside`). At the edge of the set that has arrived, the sides are the
  cut through the rock: the columns. This is a reading of the code; Phase 1 confirms it by count.
- **A uniform solid chunk is meshed again on the render thread each time a neighbour comes or
  goes** (`remesh_uniform`): the cost `docs/backlog.md` names as the largest left in the far
  field's sync.

## Decision

The far field fills in one order on both sides: what the view holds first, and inside it the
coarsest level first, then the ring, then by distance (a finer chunk in view goes before a
coarser one out of it; the mirror reads the keyed view from the stream's events). The streamer takes the view as an
optional hint that changes only when a chunk arrives, never what it holds; a worker takes the
clip jobs in view of every level before the LOD-only tier's, and the ones out of view after it. A start holds the first frame for the
coarsest level in view, and for nothing finer. The raster pass draws no face that lies on its
chunk's side beside an absent clip chunk, and none beside a uniform solid one; a uniform solid
clip chunk is a fixed mesh of its six sides, drawn while a neighbour is neither absent nor
uniform solid, so no neighbour's arrival meshes anything. A miss under the horizon whose ray
crosses an unmirrored chunk of the coarsest level before the far limit is shaded as the haze at
that limit.

So the stand-in is the coarsest level itself: one representation, one look, present from the
first frame, replaced in place by the ring rule ADR-0095 already has.

## Consequences

### Positive
- The first frame after a start has the far field's coarsest level wherever the view looks,
  and no cut face is ever on screen.
- `mesh_beside` and the remesh pass leave the render thread, with their wait counter and set.
- The fill's order is one rule a reader finds in two places that agree.

### Negative
- The first frame waits for the coarsest level in view: the start is longer by that time, on
  every source with a coarse path. `docs/nfr.md`'s "at most 1.25 times off" line is rewritten.
- `svet-world`'s streamer gains a view input. The world's content stays a pure function of the
  source and the edits, but the arrival order now depends on a camera, which a headless
  consumer must set or leave unset.
- Where the coarsest level has not arrived after a teleport, a pixel under the horizon takes
  the haze's colour at the far limit (the owner's answer, 2026-12-12): distance in place of a
  wrong wall, and one more walk in the hit pass on those misses. The plan bounds how long.
- The vertex stage reads the level table for each side quad: a table read a vertex on the far
  raster, whose vertex work is already over its line on the RTX.

## Alternatives considered

### Alternative A: a heightfield stand-in the source provides

A new `WorldSource` call answers a height and a material per column at a coarse pitch, drawn as
one mesh to the far limit until the levels arrive. It is the cheapest thing to generate. It
lost because it is a second representation with its own look that pops into the first (the
owner's stable image), a source with overhangs, caves or floating structures has no honest
answer, and every source would owe a second coarse path beside `coarse_chunk`.

### Alternative B: mesh the uniform chunks on the stream workers

The backlog's own proposal: a worker meshes a uniform solid clip chunk against a snapshot of
its neighbours. It moves the cost off the render thread but keeps the remesh on every
neighbour's arrival, and a snapshot taken on a worker is stale by the upload. A fixed mesh
culled against the table needs no snapshot.

### Alternative C: keep the order, hide the gaps

Leave the queues as they are and fade the far field in under the haze, or draw the sides in the
haze's colour. It hides the columns and keeps the minute, which is the half of the finding the
owner called unacceptable.

## Outcome

**2026-12-13, Plan 0139's close.** The Decision stands; its haze clause is Plan 0141's. What
the plan read (`docs/plans/logs/0139.md`):

- **The columns were the sides.** Phase 1's still classed them as side quads beside a clip
  chunk not yet mirrored; with the vertex stage's collapse the plateau test reads 0 stone
  pixels where it read 3250, and no uniform chunk is meshed (`FarStats::meshed` 0 over a fill).
- **The wait was the workers' order and the coarse path's cost, not the upload.** The order
  as built puts the view ahead of the level (in view, then coarser, then ring before
  fallback, then nearer), on both sides; only the coarsest level's clip jobs in view go ahead
  of the full tier outside the footprint. The ruins' source answering sky and deep rock by
  bound (an app's own bound, no trait change) cut the coarse path to 0.23 to 0.35 of main's CPU seconds.
- **The start's stage waits on the cone with no turn margin**; the frame loop's cone keeps
  its margin. The first frame reads 1.96 (RTX) and 1.91 (RENOIR) of main's on the ruins,
  under the owner's 2.5, and 1.07 and 0.97 on the forest.
- **After a jump of 2 km on the RTX two lines miss**, the bars kept by the owner: the
  coarsest level in view 3.28 s (3 s) and every level in view 35.4 s (25 s), both the
  workers' serial order times the source's speed. The backlog holds both levers.
- **The owner's window 0139a:** the first frame whole, the stand-in after the jump
  acceptable with a few cubes far away, the fast flight clean.
