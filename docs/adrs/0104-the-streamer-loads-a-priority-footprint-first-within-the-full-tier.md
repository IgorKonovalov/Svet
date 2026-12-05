# ADR-0104: The streamer loads a priority footprint first within the full tier: a box around the focus chunk dilated by a reach, set by the caller

> **Status:** accepted 2026-12-05 (Plan 0124's close), with an Outcome
> **Date:** 2026-12-02
> **Related plan(s):** [Plan 0124](../plans/done/0124-unbaked-faces-and-the-near-wait-a-graded-sky-answer-and-the-light-reach-streamed-first.md)
> **Supersedes in part:** [ADR-0003](0003-sphere-residency-with-lod-ring-and-edit-persistence.md)'s
> queue order ("ordered by squared distance to the nearest focus with ties broken by
> coordinate"), within the full tier only, where a caller sets a footprint. The resident set,
> the tiers, LOD after full, the drop of unwanted jobs and `poll` stay as ADR-0003 has them.
> **Builds on:** [ADR-0046](0046-static-emissive-light-is-baked-per-chunk-when-a-chunk-loads-or-changes.md)
> (the reach rule: a near chunk bakes once every chunk within its light reach is mirrored full),
> [ADR-0059](0059-loading-runs-as-time-sliced-steps-on-the-apps-frame-loop-behind-an-engine-loading-frame.md)
> (the pre-roll's near stage)

## Context

[The loading review](../reviews/2026-12-02-loading-and-black-trunks.md) (Finding 2) read the
window's "lighting the near chunks: 22 / 125" as the near set **waiting for the streamer**. In
run 6, 11 817 of 12 057 pre-roll steps sent nothing. The 125 near chunks (Chebyshev 2) bake
only once their reach is resident full. That reach is 2 033 chunks, the farthest at d2 77
(8.77 chunks). The streamer loads by squared distance, so the footprint is whole only once
every chunk with d2 up to 77 is in: 2 897 chunks, 2 801 of them before d2 reaches 77. About
30 % of the wait (864 chunks) is loading chunks no near chunk needs yet.

`svet-world` knows no light. The footprint must be a shape the streamer can test without one.
The reach rule (`in_reach`, `bake/summary.rs`) is a gap metric between chunk boxes. Over the
box of near chunks of half side `N` it is: offset `o` from the focus chunk is in the footprint
when the sum over axes of `max(|o_i| - N - 1, 0)^2` is under `R^2`. That is a box of half side
`N + 1` dilated by an open ball of radius `R`, which is a general shape.

## Decision

**`Streamer` takes an optional priority footprint, `{ half: N, reach: R }`, around each focus
chunk. Within the full tier, a job inside the footprint sorts before every job outside it, and
the order inside each part stays squared distance with ties by coordinate. The key becomes
(tier, outside the footprint, d2, coord). It is recomputed wherever the queue is rebuilt or
shifted by a focus step. With no footprint set, the order is ADR-0003's, byte for byte.** The
renderer's caller (the fly-through) sets it from the pre-roll's near radius and the light
radius, `{ DEFAULT_NEAR, DEFAULT_LIGHT_RADIUS }`, at start and in flight. The arithmetic for
both near radii is in Plan 0124's Budgets.

## Consequences

### Positive
- The near stage waits for 2 033 chunks, not 2 897. At a near radius of 1 it waits for 1 191,
  not 1 503.
- The same order keeps a flight's light reach ahead of the view's far shell. That was the
  backlog's "a streamer that loads the light radius ahead of the view".
- Deterministic: a pure key over integers, so the same focus gives the same order.

### Negative
- A footprint corner (8.77 chunks out) loads before a 3-chunk ring in another direction is
  completed past it. On screen that ring is already inside the footprint, so nothing visible
  waits. A caller that sets a footprint with no reason to can starve its own near view.
- The key grows by one bool, and a shift re-keys the jobs whose footprint membership changed.
  That is a cost on every focus step (read in Plan 0124 Phase 4).
- `svet-dst`'s streamed scenarios and any test that pins a job order move where a footprint is
  set. None sets one today.

## Alternatives considered

### Alternative A: a new tier for the footprint

A tier between full and LOD would also work, but tiers mean residency kinds (what is stored),
not urgency. A third tier leaks into eviction and demotion, which read the tier.

### Alternative B: `--reach partial` for the near set at start

It bakes from what is resident and refines later. A near record baked against missing
neighbours is wrong by a factor at the landing, in front of the camera, at the first frame
(ADR-0076 rule 3).

### Alternative C: a shorter light reach (3 chunks)

The footprint shrinks to 1 299 chunks, but every record then misses light from 3 to 4 chunks
away (19 to 26 m). That changes the settled image the owner called "stunning".

### Alternative D: more workers, or a faster generation alone

This helps every order equally and keeps the 30 % waste. Plan 0124 Phase 1 reads the workers'
pace first, and any cut there follows that reading.

## Outcome

Plan 0124's close, 2026-12-05 (readings in `docs/plans/logs/0124.md`; the start figures in
`docs/nfr/07-startup-and-build.md`). The key, the shift and `Streamer::set_priority` hold as
decided, and with no footprint the order is ADR-0003's job for job (`svet-world`'s
`tests/stream.rs`). The fly-through always sets the footprint `{ half: near, reach: 4 }`; its
`--reach-first off` arm was deleted at the close. With the pre-roll's near set at Chebyshev 1
(`DEFAULT_NEAR`, the owner's window) the footprint is 1 191 chunks; on fast starts it was whole
by full load 1 196 to 1 205, within the owner's bar of 1 255, and the first frame came at 1.8
to 2.0 s on the RTX 3080 Laptop, loaded. Slow starts (the ball already landed before the first
step) are the start-up plan's.
