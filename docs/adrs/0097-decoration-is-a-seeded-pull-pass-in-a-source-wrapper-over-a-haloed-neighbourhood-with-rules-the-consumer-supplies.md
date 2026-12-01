# ADR-0097: Decoration is a seeded pull pass in a source wrapper over a halo'd neighbourhood, with rules the consumer supplies

> **Status:** accepted (Plan 0113 closed 2026-12-01)
> **Date:** 2026-12-01
> **Related plan(s):** [Plan 0113](../plans/done/0113-overgrowth-by-shape-a-seeded-decoration-pass-over-generated-chunks.md)
> (Phases 1 and 2 built the wrapper, the helpers, the second pass and the skip before this
> record was written; the plan owed it at the owner's go)

## Context

The target look's strongest trait is overgrowth that follows shape: moss on tops and ledges,
foliage spilling over lips, damp stains running down stone under an overhang. Our sources
write terrain and placements, but nothing places material by the geometry already generated.
A rule of that kind reads a voxel's surroundings ("stone with sky above", "the lip of a ledge
toward +x", "stone within six voxels under a mossed top"), and the surroundings cross chunk
edges: a ledge's lip is in one chunk and its spill in the next.

Three rules of this engine shape the answer. A chunk is a pure function of the seed, its
coordinate and the source, generated in any order on any stream worker and bit-identical on
Linux and Windows (CLAUDE.md; `docs/roadmap.md`, "Generation determinism"), so a pass may not
read another chunk's *output*. The engine owns mechanisms and the consumer owns rules and
materials: nothing under `crates/` names moss. And ADR-0028's far field asks the source for
coarse chunks directly (Plan 0033's `coarse_chunk`, which ADR-0095 meshes from the generated
cells), so a pass defined on full-detail chunks alone leaves every clip chunk bare, and the
look's far cliffs are green on top
([the terrain and vegetation reading](../references/procedural-terrain-and-vegetation.md),
gap 1; the owner said yes 2026-11-28).

Two neighbouring mechanisms already exist. `StampedSource` (ADR-0066) wraps a source and
writes placements over its chunks: the wrapper shape, and the masked write an anchored prefab
reuses. ADR-0091's scatter (Plan 0116) places free-standing prefabs with spacing, layers and
far copies. The line between an attached decoration and a planted thing had to be drawn, or
both would grow a copy of the other.

The render-side part of the look is taken separately: Plan 0112's colour layers tint faces.
A tint is not in the world, so it does not survive a dig, has no geometry for a spill, and
collision, audio and the far field see bare stone; the pass here puts the material in the
voxels.

## Decision

**A `DecoratedSource<S, R, R2>` in `svet-world` wraps a `WorldSource` and runs the consumer's
`Decoration` rules over each chunk the inner source generates, pull-style, over a halo of the
inner source's voxels.** A rule declares a `REACH` (1 to 16 voxels, a compile-time assertion)
and one method, `decide(&Neighbourhood, VoxelCoord) -> MaterialId`. For each chunk the wrapper
asks the inner source for the chunk grown by the sum of the passes' reaches on every side
(`WorldSource::halo(coord, margin, out)`), evaluates the rules, and writes only the chunk's own
voxels. **The pull rule:** a chunk's result is a function of the inner source's voxels within
the reach, the pass's seed and the voxel, never of the pass's output in another chunk, so the
result is the same in any generation order, on any thread and on both platforms.
`decorate::order_check(extent, source, threads)` generates an extent ascending, descending and
threaded and compares per-chunk hashes; it is public, so a consumer's own rules get the same
proof (Plan 0114 Phase 4 runs it).

**Determinism is by seed and order.** The pass takes one `u64` seed; `Neighbourhood::hash(salt)`
hashes the seed, a salt and the voxel (`hash3(seed ^ mix64(salt), v)`), so two rules at one
voxel draw independent values. Up to two passes run in a fixed order: pass 2 reads pass 1's
output, is seeded by `mix64(seed)`, and pass 1 is evaluated over the chunk grown by pass 2's
reach. Every helper (`exposed`, `sky_above`, `lip`, `below_solid`, `noise` over `ValueNoise`)
is integer. A read past the reach panics, because a rule reading further would see voxels that
differ by which chunk is generating.

**The halo contract.** `WorldSource::halo` has a default that generates every chunk the grown
box meets and copies the box out of them: correct for any source, and 27 chunk generations
per call at a margin up to 64. Plan 0113 Phase 2 read it on Plan 0114's canyon at reach 8 (RTX
host CPU, one thread, 64 chunks, median of three): the inner `RuinsSource::chunk` is
0.74 ms a chunk, the decorated chunk 22.81 ms, of which the default halo alone is 20.30 ms;
reach 16 reads 21.78 and 21.03 ms. The default is the inner cost times the 27 generations; the
rule's own work is under 2 ms. **The lever is a direct `halo` per source**: a source that can
answer a box of voxels without generating chunks implements it (`FnSource` and `UniformSource`
do; a per-voxel wrap of a source that resolves a site per voxel is not that lever: the canyon
through `FnSource` took 1.6 s a chunk). The default stays, because a correct slow path for
every source beats a fast path only some sources have, and its doc says what it costs.

**The uniform-brick skip is part of the rule's contract.** `decide` returns the voxel's own
material when every voxel within its reach is that material (no contrast, no decoration); the
trait's doc says so. The pass relies on it: a brick whose box grown by the reach is one
material in what the pass reads is written as that `Uniform` brick without a call to `decide`,
read first from per-8³-cell materials of the halo and then from the voxels when the cells
disagree. On the canyon 89.9 % of bricks were skipped at reach 8 and 83.2 % at reach 16.

**The line against ADR-0091.** An anchor (Plan 0113 Phase 3: `anchors(&Neighbourhood, v) ->
Option<(PrefabId, Rot)>`, each prefab's rotated extent at most 16) is for growth attached to a
shape, decided by a predicate at the attachment voxel and no larger than the reach: moss,
stains, spills, tufts, short vines. Anything free-standing (a tree, a clump on open ground, a
log, a flower patch) is the scatter's: it gets spacing, layers and far copies, which an anchor
never does.

**The coarse answer** (Plan 0113 Phase 4): `DecoratedSource::coarse_chunk` runs the same rules
over the inner source's coarse cells, the reach scaled to cells (`max(1, REACH >> level)`),
through a `coarse_halo` of the same shape. A clip chunk the inner answers `Uniform(_)` stays
`Uniform(_)` (the contract: no contrast, no decoration); anchors are not run on the coarse
grid (under a cell at level 3). A distant mossed ledge is green because the rule says so on
the coarse grid, not because the fine voxels were downsampled.

## Consequences

### Positive
- Overgrowth that follows shape is generation: it is in the voxels, so a dig, a collision
  probe, an audio probe and the far field all see it, and an unedited chunk regenerates
  identically with no log growth.
- The consumer writes a predicate and names its materials; the halo, the order independence,
  the skip, the seeding and the coarse scaling are solved once in the engine.
- Order independence is a public test (`order_check`), run by the engine's tests and by the
  consumer's.
- No profile and no frame cost (ADR-0090 rule 1): the world is the same under every profile.

### Negative
- A source without a direct `halo` pays 27 generations a chunk: 22.8 ms against 0.74 ms on the
  canyon. Plan 0113's projection of at most 2x the inner source at `H = 8` is not met on that
  path, and Plan 0114's `RuinsSource` must implement `halo` for the pass to be near the chunk's
  own cost. A shared cache of inner chunks across neighbouring generations would cut the
  default's cost without changing the contract; it is not planned.
- The reach is capped at 16 voxels and the halo at 32 (Plan 0113's `H <= 32`), so a vine
  longer than 1.6 m and any rule that reads further are out; a followup adds an anisotropic
  search if a window wants it. Reads per chunk grow as the cube of the margin (1.95x the chunk
  at `H = 8`, 3.4x at 16, 8x at 32); the skip is what keeps the pass cheap.
- `decide` is consumer code: purity and the uniform contract are a documented contract and a
  test, not a type. Float in a consumer's rule drifts between platforms, and that drift is
  the consumer's.
- The coarse answer is a rule on cells, not a downsample of the decorated voxels, so a rule
  whose output depends on fine structure rounds to a cell or vanishes; Phase 4's bar bounds
  the disagreement to the surface cells, and Plan 0033's seam reading is where a mismatch
  would show.
- More mixed bricks where tops and cliffs are decorated: RAM and mirror bytes rise, read at
  Plan 0113's close (`docs/nfr.md` section 3).
- A decoration is generation, not simulation: a dig beside a mossed voxel does not re-decorate,
  and nothing regrows.

## Alternatives considered

### Alternative A: a post-pass over resident chunks after streaming

Decorate a chunk once it and its neighbours are resident, writing into the world. It needs no
halo and no extra generation. It lost because it is not pull-safe: the result depends on which
neighbours were resident when the pass ran, so the same chunk decorates differently by
residency order and at the edge of the resident ball; a re-stream regenerates it differently,
and the changed voxels are either a silent mutation that persistence must then save as if
edited, or logged edits (the plan's rejected form), which grow the op log with exploration and
spend the edit budget on every load.

### Alternative B: rules inside each source

Each consumer decorates inside its own `WorldSource::chunk`. No new engine type. It lost
because every consumer re-solves the halo and the order independence, with no shared
`Neighbourhood`, skip, `order_check` or coarse scaling; and inside one source the undecorated
voxels are not separable from the decorated ones, so a second pass over the first's output and
the coarse rule over the inner cells are reinvented per consumer. The engine gives the
mechanism once; `apps/` keeps the rules.

### Alternative C: a global erosion-style pass

A simulation over the field (moisture flowing down and pooling, growth spreading from seeds,
iterated to a steady state), as the hydraulic erosion literature does for terrain. It gives
the most natural staining. It lost on the reading's rule 1: each step reads its neighbours'
*output* and iterates, so no chunk can recompute it alone, and a bounded seeded region that
every chunk recomputes is a halo pass by another name at many times the cost. The reading's
one erosion technique that survives (an analytic filter evaluated per point) is the same
pull shape this pass has.

### Alternative D: colouring by shape in the renderer

A shader tints faces by normal and occlusion. Cheapest, and part of it is taken by Plan 0112's
colour layers. As the whole answer it lost because a tint is not in the world: digging reveals
nothing, a spill needs geometry, and collision, audio and the far field's coarse cells see
bare stone.

## Outcome

_(Added at acceptance if Plan 0113's Phases 3 to 5 falsify something above.)_
