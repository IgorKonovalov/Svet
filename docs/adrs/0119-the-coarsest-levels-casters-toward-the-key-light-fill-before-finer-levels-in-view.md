# ADR-0119: The coarsest level's casters toward the key light fill before finer levels in view

> **Status:** accepted (2026-12-18, Plan 0145 close); see Outcome
> **Date:** 2026-12-15
> **Related plan(s):** [Plan 0145](../plans/done/0145-stable-light-while-the-world-loads.md)
> (Phase 3 builds and reads it)
> **Supersedes in part:** [ADR-0116](0116-the-far-field-fills-coarsest-level-first-and-in-view-first-and-draws-no-face-beside-an-absent-clip-chunk.md)'s
> clause "a finer chunk in view goes before a coarser one out of it", for the coarsest
> level's chunks in the sweep below, once this ADR is accepted. The rest of ADR-0116 stays:
> the view first, the start's wait on the coarsest level in view alone, the raster rules.

## Context

The key light's far visibility is a horizon walk over the levels' column maps (ADR-0079). The
walk ends, lit so far, at the first point no level holds. ADR-0116 fills what the view holds
first, so a ridge toward the sun and behind the camera is among the last chunks to arrive, and
until it does the ground in view that it shadows reads lit.

[The light-on-load spike](../reviews/2026-12-15-light-on-load-spike.md) saw the result on the
ruins: the ground under the first lake reads (116,116,77), then (63,66,51) at 5.2 s and
(30,42,40) at 18.3 s, as shadows grow for about 20 s. The mechanism is read from the code and
is consistent with the stills, not proven; Plan 0145 Phase 3's test proves or refutes it.

## Decision

**After the coarsest level's clip chunks in view, the fill takes the coarsest level's chunks
that lie in the view's cone swept toward the key light, up to a reach the caller gives, before
any finer level's chunk.** The streamer takes the sweep as part of its optional view hint (a
direction and a reach, integers); it changes only the order of arrival. The start holds the
first frame for the coarsest level in view, as before, and for no caster. With the key light
down, or no sweep set, the order is ADR-0116's.

## Consequences

### Positive
- A shadow that will be there is there within the coarsest level's fill, at that level's
  resolution, and is refined in place; it does not grow across the ground for 20 s.
- No shader change, and no new state: the sun term's staling already sweeps the same strip.

### Negative
- Finer levels in view land later by the casters' time: 1 to 3 s on the hills and more on the
  ruins, a guess. Detail the eye is on waits for chunks it is not on.
- At a low sun the sweep is long; capped at the far limit it can put most of the coarsest
  level ahead of every finer one.
- The streamer's hint grows a second term a consumer has to set to get the benefit.

## Alternatives considered

### Alternative A: end the walk shadowed at an absent tile

No order change. Everything unfilled toward the sun reads dark instead of lit: at a cold start
that is most of the view, the larger error, and it brightens as it loads.

### Alternative B: hold the first frame for the casters

The start waits for the sweep as it waits for the view. The shadows are right from frame 0,
and the first frame, already 1.9 times main's on the ruins (ADR-0116's Outcome), grows with
the sun's angle.

### Alternative C: keep ADR-0116's order

The status quo: shadows that grow while the owner watches (window 0142a).

## Outcome

**2026-12-16, Plan 0145 Phase 3, taken on the owner's answer.** The order holds and the
consequence "no shader change" is falsified. What the phase read (`docs/plans/logs/0145.md`,
RTX 3080 Laptop): the ridge's level-3 chunk is mirrored at frame 0 and the first level-1
chunk in view at frame 35, but the ground in its shadow reads lit until frame 149, 57 frames
after level 2's chunk over the ridge lands. `key_horizon.wgsl`'s `level_box` takes the finest
level whose window holds a point, not whose chunk is mirrored there; an absent chunk writes no
sheet, so its tile reads no top and the walk goes on lit at that level without reaching the
coarser level that holds the caster. The Context's "ends at the first point no level holds"
read a level as holding where its chunk is mirrored; the code reads its window.

**The Decision gains a clause.** The horizon walk (`level_box`, and the far steps through
`span_tallest` and `column_descend`) falls through to the next coarser level at a level tile
whose clip chunks are not all mirrored, as the raster already draws a coarser level where a
finer one has not arrived (ADR-0116). A tile carries an absent mark, written with its column
tile and cleared when its last chunk lands; the coarsest level has nothing to fall to and is
read as before. At rest every mark is clear and nothing changes. The consequence "no new
state" becomes one mark word per level tile; the mark's change stales the sun term's strip as
a tops write does.

**Rejected with it:** the sweep taking every level's casters, not only the coarsest's, before
finer levels in view (no shader change, but most of the fill ahead of the view at a low sun,
the negative above, made larger); and landing the order alone with the shadow
deferred to a later plan (the order with no effect on screen).

**2026-12-18, Plan 0145 close.** Landed and verified on RTX and lavapipe:

- Phase 3 shipped `StreamView::with_sweep` (`svet-world`), `svet_runtime::streaming::key_light_sweep`,
  `StreamEvents::clip_ball`, per-tile absent marks (`3 W^2` words past the clip tables in
  `chunk_table`), and `key_horizon.wgsl` `level_box` fall-through. Verified by
  `a_caster_out_of_view_lands_before_the_finer_levels` (ridge mirrored at frame 0, ground
  shadowed from frame 0; control lit) and `the_filled_levels_carry_no_absent_mark` (zero marks
  at rest, bit-equal at-rest key hash).
- Phase 5 completed load-time sun stability on the same tiles: any near or level sun-term tile
  whose tops or absent mark changes resets to `NeverComputed` and clears its store texels
  (including level 3's two mips), `lit_layer` rejects an uncomputed own tap, and `flush_far`
  drains `urgent_columns` (columns whose drawn clip chunk changed in the sync) ahead of the
  time-budgeted `dirty_columns` backlog (`a_drawn_clip_chunks_column_flushes_in_the_same_sync_under_budget`,
  biomes strip max `1.0 %` vs `3.0 %` bar in both cold and warm runs).
