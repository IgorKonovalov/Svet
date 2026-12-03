# ADR-0100: A decoration pass reads a halo shaped by what its rules declare, and chunks share no cache of inner voxels

> **Status:** accepted 2026-12-03 (Plan 0121 close), with an Outcome
> **Date:** 2026-12-01
> **Related plan(s):** [Plan 0121](../plans/done/0121-the-decoration-passs-own-cost-a-halo-shaped-by-the-rules-reads-and-a-presence-pre-test.md)
> (the decoration pass's own cost); extends
> [ADR-0097](0097-decoration-is-a-seeded-pull-pass-in-a-source-wrapper-over-a-haloed-neighbourhood-with-rules-the-consumer-supplies.md)

## Context

ADR-0097's pass reads the inner source over the chunk grown by one margin on every side: the
sum of the passes' reaches plus the largest anchored prefab's extent. The margin is a cube, so
the read box grows as its cube and the rule's real reads do not. Two consumers read it on
2026-12-01 (Ryzen 9 5900HS, one thread, loaded; the readings logs of Plans 0114 and 0115 on
their branches):

- Plan 0115's vines (reach 16, strands 16 tall, margin 32): the box is 128³, 8x the chunk's
  voxels; the hills' halo alone is 149 ms against a 21 ms chunk, a vined chunk 231 to 235 ms
  (10.7 to 11.2x), and 64 % of the time is `ValueNoise`, the hills generating the halo.
- Plan 0114's overgrowth (moss reach 6, stain reach 10, tufts 7, margin 23): the box is 110³,
  5.08x the chunk; the canyon chunk is 1.33 to 1.44 ms plain and 24.6 to 27.7 ms overgrown
  (18.5x), of which the halo is 6.8 to 9.6 ms and the rest is the rule run.

The rules read much less than the cube. A vine hangs down from its lip: its rule reads at most
1 voxel below and beside its anchor and up to 16 above it, and its strands are at most 6
voxels across and 16 tall. Moss reads 1 voxel down and 6 up; stain reads its four sides and
10 up. Neither turns its prefabs. And ADR-0097's code grows the second pass's input, and the
anchor search, by the full margin on both sides, though an anchor's prefab sits at its minimum
corner and so only reaches into the chunk from the minus side.

There are two ways to stop paying for voxels nobody reads: read fewer (shape the box to the
reads), or generate each voxel once and share it (a cache of the inner source's chunks or
columns, read by every neighbour whose halo meets them). The two can stack. They differ in
what they cost the engine: one is a declaration on the rule, the other is shared mutable state
on the stream workers.

## Decision

**A rule declares the box it reads, its prefabs' turns and whether it anchors, and the pass
reads exactly the union those declarations need, per axis and per pass. Neighbouring chunks
share no cache of the inner source's voxels.**

- `Decoration::READS` is the offset box a rule reads, `lo` and `hi` per axis, within
  `[-REACH, REACH]`; its default is the cube of `REACH`, so a rule that declares nothing reads
  what it reads today. `Neighbourhood::get` panics outside the box, as it panics past the
  reach today. On the coarse grid each bound scales as the reach does
  (`sign(c) * max(1, |c| >> level)`).
- `Decoration::ANCHORS` (default `true`) says whether the rule anchors; a pass that does not
  is neither searched nor grows its input for the search.
- `Decoration::TURNS` (default any of the 24 rotations) says which rotations the rule's
  anchors return: any, quarter turns about `z`, or none. The anchor extent is then per axis
  (the largest prefab extent on each axis under those turns), and placing a prefab under a
  turn the rule did not declare panics.
- The second pass's input is the chunk grown by its `READS` (and, when it anchors, the anchor
  region grown by its `READS`); the inner halo is the first pass's `READS` over that, unioned
  with the first pass's anchor region grown by its `READS`. The anchor region of a pass is
  the chunk grown on the minus side of each axis by that axis's extent minus 1.
- `WorldSource::halo` and `coarse_halo` take their box from `out` (a `Halo` of any box), not
  from a symmetric margin. The default still generates every chunk the box meets.
- The uniform skip reads the shaped box: a tile whose box grown by `READS` is one material is
  that material, the rule's contract restated on the declared box.

For Plan 0115's vines this is a box of 76 x 76 x 96 voxels (2.12x the chunk, from 8x); for
Plan 0114's overgrowth an inner box of 78 x 78 x 84 (1.95x, from 5.08x) and a second-pass
input of 66 x 66 x 74 (1.23x, from 3.59x). The output does not change: every voxel a rule
reads is inside its box, so every pinned vector holds.

## Consequences

### Positive
- No shared state: a chunk is still one call over one buffer on one worker, its cost the same
  in any generation order, and `order_check` needs no hook to defeat a warm cache.
- The cut is on every source, direct `halo` or default, and on the rule run as well as the
  halo (a smaller second-pass input, no search for a pass that does not anchor).
- A rule that declares nothing behaves as today, so existing rules and vectors are untouched
  until their owner narrows them.

### Negative
- The floor is the shaped box, not the chunk: the vined hills still generate about 2.1 chunks'
  worth of voxels per chunk (about 39.5 ms of 21 ms bare, projected from the 149 ms halo), where
  a perfect cache would generate about one. On the hills that is about 15 to 18 ms a chunk left
  on the table, if the cache hit every time.
- The declaration is the consumer's to keep true. A box that is too small panics loudly at
  the first read outside it (no silent drift), but a box that is too large costs silently.
- More API on `Decoration` (three constants), and a breaking change to `WorldSource::halo`'s
  signature (every direct `halo` in the tree already reads `out`'s box and ignores the margin).
- A wide rule that truly reads a cube (a blur, a distance field) gains nothing; only the cache
  or a shorter reach helps it.

## Alternatives considered

### Alternative A: a shared cache of the inner source's chunks (or columns)

Each inner chunk, generated once, stays in a bounded cache keyed by its coordinate, and every
neighbour whose halo meets it copies from it; a decorated chunk then costs about one inner
generation plus the copies. It does not threaten determinism (the inner source is pure, so a
hit equals a miss), and it is the only lever that brings the halo near 1x. It lost, for now,
on what it puts on the stream workers: a lock or a sharded map shared by every worker, a
memory budget (the frontier of the residency sphere, on the order of a thousand chunks), a
cost per chunk that depends on generation order and eviction (so a reading of it depends on
residency), and an `order_check` that must start each order cold or prove nothing about the
miss path. The shaped box takes the vined halo from 8x to 2.1x without any of that, and the
rest of the vined chunk's cost (82 ms of 231 is not the halo) is the rule run, which a cache
does not touch. Plan 0121's Phase 1 reads what a cache would hit in the residency stream's
order; if the shaped box and the pre-test miss the plan's bars with the halo still over half
the remaining cost, a new ADR supersedes this clause and takes the cache.

### Alternative B: keep the cube and shorten the reaches

Vines of 8 instead of 16 make a margin of 16 (3.4x the chunk instead of 8x). The owner rejected
it on 2026-12-01 ("fix the engine first"): the reach is the look's, and the cube's waste is the
engine's.

### Alternative C: size the box from reads traced at run time

Run the rules once with a recording `Neighbourhood` and grow the box to what they touched. It
needs no declaration, but a trace over some chunks does not bound the reads over all chunks, so
the box would either need a safety margin (the cube again) or could be too small on a chunk the
trace never saw, which is a silent order-dependent read. A declared box with a panic guard is
both bounded and loud.

## Outcome

_(Added at acceptance if Plan 0121 falsifies something above.)_

## Outcome (2026-12-03, Plan 0121's close)

The decision held as written: the rules declare `READS`, `ANCHORS` and `TURNS`, the pass
reads the union, no cache was added, and every pinned vector stayed bit-identical. Two figures
in the Decision and the Negative consequences were wrong for the vines:

- **The vines' box.** A strand of length 16 at drift 3 is 11 voxels across, not 6, so the vine
  rule reads `[-1, -1, -1]..[10, 10, 16]` and its inner box is 85 x 85 x 96 voxels (2.65x the
  chunk), not 76 x 76 x 96 (2.12x). The narrower declaration panicked at its first read
  outside it, as this ADR intended. The canyon's boxes (78 x 78 x 84 and 66 x 66 x 74) held.
- **The halo's floor on the hills.** The hills build their halo from whole bricks, so the cost
  scales with the brick cover (12³ bricks for the vines' box, 0.42 of the cube's), not the
  voxels. After Plan 0121 Phase 5's per-brick carve test in the testbed source, the mouth's
  vined chunk reads 56.3 ms quiet (halo 34.6 ms) against 214.5 ms before the plan.

Phase 1 read the alternative's hit rate (58 % at 8192 chunks, 11.2 inner chunks generated per
decorated chunk), so the cache's rejection is checked, not assumed. Readings: Plan 0121's
readings log and `docs/nfr/05-streaming.md`.
