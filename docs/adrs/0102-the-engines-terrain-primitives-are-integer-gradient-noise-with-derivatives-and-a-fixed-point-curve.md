# ADR-0102: The engine's terrain primitives are integer gradient noise with analytic derivatives and a fixed-point curve; the filters built on them stay with the consumer

> **Status:** proposed
> **Date:** 2026-12-02
> **Related plan(s):** [Plan 0123](../plans/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md)
> (terrain primitives and their proof)

## Context

Every terrain in the tree is built from `svet_world::hash::ValueNoise`: the fly-through's
hills (`apps/flythrough/src/outdoor.rs`, about +-20 m), the cave, the showcase, and Plan
0114's canyon on `plan-0114` (`apps/ruins/src/canyon.rs`). `ValueNoise` blends its lattice
values trilinearly. Its slope jumps on every lattice line, so a smooth hillside shows creases
on a square grid, and it has no derivative a caller can use. The reading
([procedural terrain and vegetation](../references/procedural-terrain-and-vegetation.md),
gaps 2 and 3) found that the techniques we want next all need a derivative: slope-damped
octaves, domain warp with a smooth result, the erosion filter, and decorating by slope
(rock on steep faces, snow on gentle ones).

The rules are fixed. A chunk is a pure function of the seed and its coordinate, built in any
order on any thread. Anything the engine ships is integer or fixed point and bit-identical on
Linux and Windows, and CI asserts that with pinned vectors. The far field (ADR-0028) asks the
source for coarse cells directly, so every terrain function needs an answer at a cell's test
voxel. The roadmap says terrain stays the game's `WorldSource`; the engine supplies
mechanisms.

The decision is where the line falls between the engine and the consumer, and which noise
family the engine owns. A float noise crate, a simplex family and a smoother value noise are
all reasonable choices.

## Decision

`svet-world` gains two primitives beside `ValueNoise` and owns nothing else for terrain:

1. **`GradientNoise`**, a Perlin-style gradient noise on a power-of-two lattice, in 2D and
   3D, with a quintic fade. Each sample returns its value in `ValueNoise`'s units
   (`-32768..=32767`) and its analytic gradient in fixed point (Q16 noise units per voxel).
   Its arithmetic is integer only: a Q16 fraction inside the cell, a 16-direction Q14 gradient
   table in 2D and Perlin's 12 edge vectors in 3D, corners hashed by `hash3`. A published
   constant bounds the gradient's magnitude, so a consumer can bound a column's height over a
   chunk's footprint without sampling every column.
2. **`Curve`**, a fixed-point remap through `(in, out)` knots, either piecewise linear or
   monotone cubic (Fritsch-Carlson tangents, so it does not overshoot between monotone
   knots). It can repeat with a period and a rise, which gives terraces from one curve. Each
   evaluation returns the value and its slope, so a remapped height keeps its gradient by the
   chain rule. A curve also answers the output range over an input interval, for the same
   bounds.

The filters built from them stay with the consumer, in `apps/`: fBm recipes, domain warp, the
erosion filter (a clean reimplementation from runevision's published description, never a
port of the MPL-2.0 source, owner 2026-11-28), shaping by parameter fields, and decoration by
slope. One of them moves into `svet-world` only when a second consumer, outside the scene
that proved it, wants it. That takes a superseding note on this ADR.

## Consequences

### Positive
- Terrain can be smooth (C2 across cells) and still bit-identical. The cross-platform vectors
  follow `ValueNoise`'s own `noise_is_pinned` pattern.
- The derivative is free with the value. Erosion, slope-damped octaves and decoration by slope
  need no neighbour read, so they stay pull-safe and need no halo.
- Bounds from the slope constant and `Curve::range` let a tall source answer most chunks
  `Uniform` without generating them. A kilometre of relief spans about 156 chunk layers, so
  that is what makes a mountain source affordable.
- The engine's terrain surface stays two types. Rules, recipes and looks stay the
  consumer's, as the roadmap says.

### Negative
- One more noise to keep. `ValueNoise` stays because the cave, the hills, the showcase and the
  canyon pin vectors on it, and nothing migrates them in this plan.
- Gradient noise is slower per sample than value noise in 2D: four hashed corners, a fade and
  its derivative, and dot products. Plan 0123 Phase 1 reads the cost.
- A square lattice with 16 directions still has a faint axis bias. A consumer that sees it
  rotates its octaves (an exact integer rotation such as `(3, 4) / 5`). Simplex would not
  need that.
- Leaving the erosion filter in `apps/` means a second consumer copies it until it is
  promoted.

## Alternatives considered

### Alternative A: a float noise crate (`noise`, `fastnoise-lite`)
Mature, fast and full of features (simplex, cellular, warp). It lost on determinism: float
results drift across platforms, compilers and FMA contraction, and the engine pins
generation bit for bit on both CI arms. A consumer's own source may still use one if it
accepts the drift.

### Alternative B: simplex or OpenSimplex2 in integers
Better isotropy and fewer corners per sample in 3D. It lost on fit. Its skewed lattice does not
align with power-of-two cells, so a chunk can no longer hash a big octave's corners once for
the whole footprint, which is the pattern `ValueNoise::corners` serves. Its fixed-point
derivative and slope bound are harder to state exactly. The bias it fixes is the faint one
above, which an octave rotation also fixes. Revisit if the canyon window shows axis-aligned
features that rotation does not remove.

### Alternative C: value noise with a quintic fade
The smallest change: `ValueNoise` with its linear weights swapped for the quintic fade. It
lost on shape. Its extremes sit on the lattice points, so peaks and pits line up on a grid, and
its derivative is zero at every lattice point, which flattens the slope-driven filters there.
Gradient noise has zeros at the lattice points and its extremes in between.

### Alternative D: the erosion filter in `svet-world` now
It would serve every future consumer at once. It lost on the rule that the engine owns
mechanisms a second user has asked for. One scene has asked so far, and its parameters are
still a look judged by eye, so it would be engine API before anything settled it.
