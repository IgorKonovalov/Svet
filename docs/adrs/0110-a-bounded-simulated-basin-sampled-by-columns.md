# ADR-0110: A bounded, simulated basin, sampled by columns

> **Status:** accepted (2026-12-05, at Plan 0123 Part A's review; see Outcome). Was: proposed (2026-12-04)
> **Date:** 2026-12-04
> **Related plan(s):** [Plan 0123](../plans/done/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md)
> (Phase 4c); builds on [ADR-0102](0102-the-engines-terrain-primitives-are-integer-gradient-noise-with-derivatives-and-a-fixed-point-curve.md)

## Context

Until now every terrain here was a pure function of the seed and the column, the first rule of
[the terrain reading](../references/procedural-terrain-and-vegetation.md) ("pull, not push";
the owner's 2026-11-28 answers), which set simulation aside for "offline, bounded maps". Plan
0123's eroded canyon was built that way, and the owner's window found it "not natural at all":
its channel is a noise's contour line, closed loops that never join as a tree or run downhill.
The plan's decision memo drew three ways on as pictures. Only the simulated one had the
structure of the owner's reference photos (a drainage tree, cliff bands over debris slopes,
buttes), and the owner picked it (2026-12-04, questions 8 to 11).

## Decision

A consumer's terrain may read **a map simulated once from the seed over a bounded square**, and
its columns stay pure functions of (seed, column, that map). `apps/terrain` gains
`terrain::basin`; the engine gains nothing (ADR-0102's line holds: filters stay with the
consumer). The rules that keep it inside the engine's determinism and budgets:

1. **A function of the seed and its size alone.** Built by one thread in a fixed order: integer
   heights in voxels, `isqrt`, one `i64` division a step, the flood ordered by (height, index).
   No float, no clock, no thread count in the result. Its hash is pinned on both CI arms.
2. **Built before any chunk reads it, then read-only and shared.** Chunks are still built in
   any order on any thread; two builders racing for one seed yield the same bytes.
3. **Bounded in space and memory.** The size is a parameter with a stated cost: at most 4
   bytes a cell after the build (16-bit heights plus lowest and highest mips). Outside the
   square the consumer's plain column function answers, blended over a margin.
4. **A column samples it, then adds its own detail.** A warped bilinear read, fine octaves,
   the bed's row. The mips give exact `Uniform` answers for a chunk's footprint, so the bound
   never comes from a sampled maximum.
5. **Start-up is a budget.** The build is timed per seed at the consumer's size. Over the
   consumer's line (2 s for the canyon demo, the owner's), the bytes are cached in a file keyed
   by seed, size and version and checked by the pinned hash; a cache never changes a voxel.

## Consequences

### Positive
- Drainage networks, benches and buttes come from one rule set, not one column tweak each.
- A column gets cheaper: no per-column erosion filter, and exact bounds from the mips.
- Tests stay exact: a 128-cell basin builds well under a second and pins like any vector.

### Negative
- The terrain is no longer endless: the canyon is a square in a plain plateau.
- Start-up work and a few megabytes held for the world's life, where there were none.
- Features are no finer than the cell (2 m in the demo); finer detail is still column noise,
  and overhangs still need a 3D density.
- A change to the simulation re-pins every vector that reads the basin.

## Alternatives considered

### Alternative A: pure column functions everywhere (the rule as recorded)
Endless, order-free and with no start-up cost. It lost on the result: a column cannot know
where water from elsewhere would run, so it draws contours, not a drainage tree. Column tweaks
(beds, a rolling offset, a warped channel) kept the loops in the prototype pictures. The rule
stays the default: a terrain takes a basin only where its look needs flow.

### Alternative B: the analytic gully filter, turned up
`terrain::Erosion`, with more and larger octaves. It ribs a slope that already exists and
fades to nothing on flat ground; its source says its lines break. It suits a mountain's flank
and stays for Plan 0123's Part B. It does not cut a canyon system.

### Alternative C: a basin baked offline into a shipped file
No start-up cost and no cache rule. It lost on the seed: one baked file is one world, and the
owner asked for the basin made from the seed at world start. The cache of rule 5 is this
alternative kept as a fallback, never as the source of truth.

### Alternative D: simulating per chunk with a halo while streaming
It keeps the world endless. It lost on rule 1 of the reading: flow needs the whole catchment,
so a halo wide enough is the bounded map again, rebuilt per chunk.

## Outcome (2026-12-05, Plan 0123 Part A's review)

Built as `terrain::basin` (Plan 0123 Phase 4c) and picked at the owner's window; Phase 6 made
the basin the canyon's only shape. Each rule held, with these readings and departures:

- **Rule 1:** heights erode as Q8 voxels in `i32` and are kept as `i16` voxels; the flood runs
  in FIFO buckets of one voxel of filled height, a fixed order on one thread rather than a
  literal (height, index) key; routing is refreshed every fourth pass. The hashes of a
  128-cell basin at seeds 1 and 2 are pinned, and four racing builders give the same bytes.
- **Rule 2:** the basin is built on its first read, under a process-wide lock, and kept for
  the process's life; in the fly-through the start shot's columns read it before the first
  chunk.
- **Rule 3:** 3,495,252 bytes at the demo's 1,024 cells (the cap 4 MiB).
- **Rule 4:** the bed rows sharpen a column's height only where its cells span a steep wall,
  so a hard bed does not read as a flat lid over the plateau.
- **Rule 5:** seed 1 builds in 1,116 ms median (seeds 1 to 5 within 1,071 to 1,118 ms, one
  thread, RTX 3080 Laptop host, loaded), under the 2 s line, so no cache was written.
