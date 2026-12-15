# ADR-0119: The coarsest level's casters toward the key light fill before finer levels in view

> **Status:** accepted (owner, 2026-12-15, at Plan 0145's approval)
> **Date:** 2026-12-15
> **Related plan(s):** [Plan 0145](../plans/0145-stable-light-while-the-world-loads.md)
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
