# 0113: Overgrowth by shape: a seeded decoration pass over generated chunks, rules the consumer supplies

> **Status:** done (closed 2026-12-01: the pass, its helpers, anchors and coarse answer as planned, every named test asserting its claim; the generation projection unread under its own condition, a source with a direct `halo`, owed to Plan 0114)
> **Fable second pass 2026-12-01 (architect):** the draft of 2026-11-28 (Opus) reviewed against
> main `d2900926` and the `plan-0033` branch; this file is the result. Changed: the coarse
> answer (new Phase 4, the backlog's "Vegetation and overgrowth in the far field", taken), the
> halo arithmetic with anchors, the skeleton test moved onto a chunk boundary so it defends
> the halo, the stain test's geometry, the public order check, the tests' location, and what
> this plan needs from Plan 0033 (nothing until Phase 4). The ADR for the pass's shape is
> written at the owner's go, with the next free number then.
> **Created:** 2026-11-28
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), the target look
> **Related ADRs:** [ADR-0090](../../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (rule 1: a generation pass has no profile),
> [ADR-0066](../../adrs/0066-a-large-prefab-is-stored-as-bricks-and-its-stamp-is-a-placement-the-world-finishes-as-chunks-arrive.md)
> (the stamp's masked write, which anchored prefabs reuse),
> [ADR-0028](../../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)
> (the far field asks the source for coarse chunks: the coarse answer of Phase 4),
> [ADR-0091](../../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)
> (free-standing content is the scatter's, not an anchor's: the line drawn below). An ADR for
> this pass's shape (the pull rule, the bounded halo; the three rejected alternatives in
> Decision) is owed at the owner's go.
> **Source:** the owner, 2026-11-28 (the target look: moss on tops and ledges, foliage spilling
> over edges, damp staining down stone); the backlog's "The target look" entry, which named
> this "a placement rule over the world's geometry, offered as a general generation pass whose
> rules the game supplies"; [the terrain and vegetation reading](../../references/procedural-terrain-and-vegetation.md),
> gap 1 (the far field must see overgrowth; the owner said yes 2026-11-28).
> **Starts after:** nothing. Phases 1 to 3 build on main's `WorldSource::chunk` and need no
> other plan; they run on the world lane beside the look track. **Phase 4 needs
> `WorldSource::coarse_chunk`, `ClipCoord`, `ClipFill` and `MipRule` from Plan 0033's brief 1a,
> which is on the unmerged `plan-0033` branch** (its world briefs 1a, 2a to 2c, 3 and 5 have
> commits there; none is on main, and the branch's render half waits on the parked Plan 0081).
> Phase 4 starts when that world half is on main, by whatever route the owner picks (Plan
> 0114's "Starts after" names the question). The rules this pass is judged with are Plan 0114
> Phase 4's; its window is Plan 0114's Phase 7. This plan has no window of its own.

## TL;DR

`svet-world` gains `DecoratedSource<S, R>`, a source wrapper like `StampedSource` that runs a
consumer's `Decoration` rules over each chunk the inner source generates. A rule reads the
inner voxels in a bounded neighbourhood around a voxel (its reach, at most 16 voxels) and
decides that voxel's material: stone with sky above becomes moss, air beside a ledge's lip
becomes a hanging spill, stone under a ledge within a few voxels becomes stained. The pass is
**pull-style**: each chunk computes only its own voxels from the inner source's voxels, never
from the pass's output in another chunk, so the result is the same in any generation order,
on any thread and on both platforms. Small objects (a tuft, a short vine) are anchored
prefabs the same pull rule places within the reach; anything free-standing or larger is Plan
0116's scatter. The same rules answer the far field's coarse chunks on the coarse grid, so a
distant mossed ledge is green at 1 km too. The engine owns the mechanism and its
neighbourhood helpers; the consumer (Plan 0114's demo world here) owns the rules and the
materials. The first thing seen is a CPU test: a stone slab whose top is a chunk boundary
gains a one-voxel moss top in every chunk order, so the halo is proven by the skeleton.

## Context & problem

- The target look's strongest trait is overgrowth that follows shape. Our sources write
  terrain and placements, but nothing places material by the geometry already generated, and
  a consumer that writes it inside its own source must solve the chunk edges (a ledge's lip is
  in one chunk, its spill in the next) and the order independence itself.
- `svet-world` is headless and deterministic (CLAUDE.md): integer math, explicit seeds, the
  same bytes on Linux and Windows.
- ADR-0028's far field asks the source for coarse chunks directly. A pass defined on
  full-detail chunks alone leaves every clip chunk bare, and the target look's far cliffs are
  green on top (the reading's gap 1).
- Touches `docs/nfr.md` section 5 (streaming: a chunk's generation time, and a clip chunk's)
  and section 3 (more mixed bricks in RAM and in the mirror).

## Decision

A `Decoration` trait with a declared `REACH` (voxels, 1 to 16) and one method,
`decide(&self, n: &Neighbourhood, v: VoxelCoord) -> MaterialId`, called for each voxel of a
candidate brick; `Neighbourhood` reads the inner source's materials within the reach and offers
integer helpers (`exposed(face)`, `sky_above(max)`, `lip(dir)`, `below_solid(within)`,
`hash(seed, v)` over `hash3`, `noise(&ValueNoise, v)`). The wrapper generates the inner chunk
plus a halo of `H` voxels on every side (`H` worked out below), skips bricks whose halo'd
neighbourhood is all one material, calls `decide` on the rest, and writes only the chunk's own
voxels. **The contract on a rule:** `decide` is a pure function of the neighbourhood, the seed
and the voxel, and returns the voxel's own material when every voxel within its reach is that
material (no contrast, no decoration); the trait's doc says so and the uniform skip relies on
it. Up to two passes run in sequence; pass 2 reads pass 1's output, so pass 1 is evaluated
over the chunk grown by pass 2's reach and the inner halo is the sum of both reaches. An
anchor rule (`anchors(&self, n, v) -> Option<(PrefabId, Rot)>`) places a small prefab at a
voxel; a chunk writes every anchored prefab whose box meets it, found by evaluating `anchors`
over the chunk grown by the prefab table's largest extent `E`, which must be at most 16. The
halo comes from a new method on `WorldSource`, `halo(coord, margin, out)`, whose default
generates the neighbouring chunks (correct, slow) and which a per-voxel source (`FnSource`,
the demo's sources) implements directly. **The coarse answer** (Phase 4): `DecoratedSource`
implements `coarse_chunk` by running the same rules on the inner source's coarse cells with
the reach scaled to cells (`max(1, REACH >> level)`), through a `coarse_halo` of the same
shape; anchored prefabs have no coarse answer here (they are at most 16 voxels, and a
one-voxel strand fills 1 of a level-1 cell's 8 children, under any `MipRule`'s keep).

**The line against Plan 0116 (its review note 2):** an anchor is for growth attached to a
shape, decided by a predicate on the neighbourhood at the attachment voxel (a lip, an
under-face, a mossed top) and no larger than the reach: moss, stains, spills, tufts, short
vines. Anything free-standing (a tree, a clump on open ground, a log, a flower patch) is the
scatter's (ADR-0091): it gets spacing between items, layers and far copies, which an anchor
never does.

We rejected: **colouring by shape in the renderer** (a shader tints faces by normal and
occlusion: cheap, but not in the world, so digging reveals nothing, spills need geometry, and
audio and collision see bare stone; Plan 0112's colour layers already take the render-side
part); **decoration as logged edits after a chunk loads** (the op log would grow with
exploration, edits would depend on residency order, and each load would spend the edit budget);
**leaving it to each consumer's source** (every consumer re-solves the halo and the order
independence; the engine gives it once).

## Architecture diagram

```mermaid
flowchart LR
    subgraph consumer[the consumer: apps/ruins]
        R[Decoration rules\nREACH, decide, anchors]
        S[inner WorldSource\nchunk, halo, coarse_chunk, coarse_halo]
    end
    subgraph world[svet-world]
        H[halo: chunk + H voxels\nor clip chunk + H cells] --> P[pass 1: decide per\ncandidate voxel or cell]
        P --> P2[pass 2, optional]
        P2 --> W[write own voxels\n+ anchored prefabs, full detail only]
        W --> C[Chunk or ClipChunk\nto the streamer]
    end
    S --> H
    R --> P
    R --> P2
```

## Implementation phases

Tests live in `crates/svet-world/tests/decorate.rs` (the crate's integration tests, beside
`tests/stamp.rs`), except where a phase says otherwise. Every test here is CPU and runs on
both CI arms.

### Phase 1: The wrapper, one pass, moss on an open top (walking skeleton)
- **Owner skill:** dev
- **What:** `Decoration`, `Neighbourhood` with `exposed` and `hash`, `DecoratedSource` with one
  pass, `WorldSource::halo` with its default and `FnSource`'s direct one, and
  `decorate::order_check(extent, source, threads) -> Result<(), OrderMismatch>`, a public
  helper that decorates an extent ascending, descending and on `threads` threads and compares
  per-chunk `voxel_hash`es, so a consumer's own rules get the same test for free (Plan 0114
  Phase 4 calls it).
- **Files touched:** new `crates/svet-world/src/decorate.rs`, new
  `crates/svet-world/tests/decorate.rs`, `crates/svet-world/src/source.rs`,
  `crates/svet-world/src/lib.rs`.
- **Done when:**
  1. `a_slab_under_sky_gains_a_moss_top_across_the_chunk_boundary` (under 1 s): over a
     3 x 3 x 2 chunk extent (192 x 192 x 128 voxels) of stone below `z = 64` and air above, a
     rule "stone with air above becomes moss" turns exactly the 192 x 192 = 36 864 voxels at
     `z = 63` to moss and nothing else. `z = 63` is the top row of the lower chunks, so its
     "air above" is read through the halo from the chunks above: the skeleton defends the
     halo, not only the rule.
  2. `decoration_is_the_same_in_any_chunk_order` (about 2 s): a seeded `ValueNoise` terrain
     over 4 x 4 x 2 chunks decorated by `order_check` on 4 threads is `Ok`, and each chunk
     equals the matching region of a brute-force pass over the whole extent held in one array
     (the oracle), so the halo is proven against a pass that needs none.
  3. `the_default_halo_agrees_with_the_direct_one` (under 2 s): `FnSource` with its direct
     halo and the same function behind the default halo (a wrapper that hides `halo`)
     decorate to equal per-chunk hashes.

### Phase 2: The helpers, the second pass and the skip
- **Owner skill:** dev
- **What:** `sky_above`, `lip`, `below_solid`, `noise`; two passes; the uniform-brick skip.
- **Files touched:** `decorate.rs`, `tests/decorate.rs`.
- **Done when:**
  1. Each helper has a test on a hand-built neighbourhood stating its value at named voxels
     (for example `lip(+x)` is true at the last stone voxel of a ledge whose `+x` neighbour and
     the voxel below that are air, and false one voxel back).
  2. `a_stain_runs_down_from_a_ledge` (under 1 s): pass 1 mosses the open top; pass 2 (reach
     6) turns to `stain` each stone voxel with an air face toward `+x` that lies at most 6
     voxels below a moss voxel of its column. On a ledge 20 voxels wide whose `+x` face shows
     11 stone voxels per column (the top one mossed by pass 1, then 10 below it), exactly the
     6 under the moss are stained in every column (20 x 6 = 120 voxels) and the 4 under those
     stay stone.
  3. `a_uniform_neighbourhood_is_never_visited` (under 1 s): over a 2 x 2 x 2 extent of solid
     stone with a one-brick air pocket, the count of `decide` calls (a counting rule) equals
     the voxels of the bricks within reach of the pocket and no more; the worked count is in
     the test from the pocket's position and the reach.
  4. A reading: chunk generation time with and without the pass at reach 8 and 16 on Plan
     0114's canyon source if it has merged, else on the fly-through's hills (`OutdoorSource`),
     the RTX host, 64 chunks, median of three; and the share of bricks skipped.

### Phase 3: Anchors and small prefabs within the reach
- **Owner skill:** dev
- **What:** `anchors`, a prefab table (`PrefabRegistry` ids) with each prefab's rotated extent
  checked against 16 at construction (`DecorateError::ExtentOverReach`, not a panic),
  anchored prefabs written pull-style through the stamp's masked write.
- **Files touched:** `decorate.rs`, `tests/decorate.rs`, `crates/svet-world/src/prefab.rs` if
  the extent needs a helper.
- **Done when:**
  1. `an_anchored_prefab_crosses_a_chunk_edge_whole` (under 1 s): a 5 x 5 x 5 prefab
     anchored two voxels from a chunk edge is written whole (125 voxels, each at its place)
     across both chunks in either order.
  2. A prefab larger than 16 on any axis after rotation is refused with
     `DecorateError::ExtentOverReach`.
  3. `decoration_is_the_same_in_any_chunk_order` holds with anchors, and its oracle agrees.

### Phase 4: The coarse answer (after Plan 0033's world half is on main)
- **Owner skill:** dev
- **What:** `WorldSource::coarse_halo(at, margin_cells, rule, out)` with the default (the
  neighbouring clip chunks' `coarse_chunk`) and `FnSource`'s direct one (the function at each
  cell's centre, the centre-sampled rule Plan 0033's Phase 2 gives terrain);
  `DecoratedSource::coarse_chunk` runs the rules over the inner coarse cells with the reach
  scaled (`max(1, REACH >> level)`), a `Neighbourhood` whose unit is one cell and whose
  `hash` and `noise` take the cell's minimum voxel. A clip chunk the inner answers
  `Uniform(_)` is answered `Uniform(_)` (the contract: no contrast, no decoration);
  `Unsupported` passes through. Anchors are not run on the coarse grid.
- **Files touched:** `decorate.rs`, `source.rs`, `tests/decorate.rs`.
- **Done when:**
  1. `a_coarse_slab_has_a_moss_top` (under 2 s): the 2 x 2 x 2 chunk slab (stone below
     `z = 64`) as one level-1 clip chunk (64³ cells of 2 voxels): the moss rule on the coarse
     grid turns exactly the 64 x 64 = 4096 cells at cell `z = 31` to moss and nothing else;
     and the `Half` downsample of the decorated full-detail chunks over the same footprint
     has the same 4096 moss cells (the moss voxels are the only exposed children of those
     cells, so the exposed majority is moss).
     *Amended 2026-12-01 (orchestrator, architect's kind):* the slab top moves inside chunk
     `z = 0`: stone below `z = 60`, so the moss voxels sit at `z = 59` and the moss cells at
     cell `z = 29`, for both halves. At `z = 64` the moss lies on the face between two
     full-detail chunks; the mips read exposure inside a chunk only, so no child counts as
     exposed and the all-children tie goes to stone. That is a property of the mips, not of
     this pass, and is parked in `docs/backlog.md` (mip exposure at a chunk face).
  2. `coarse_decoration_sits_within_a_cell_of_the_downsample` (about 5 s): on the Phase 1
     noise terrain over 4 x 4 x 2 chunks (one 2 x 2 x 1 region of level-1 clip chunks), every
     cell where the coarse pass and the `Half` downsample of the decorated full-detail chunks
     differ lies within one cell (26-neighbourhood) of a cell where the downsample changes
     between solid and air; the test prints the share of exposed cells whose material
     differs. This is Plan 0033's `coarse_cells_sit_within_a_cell_of_the_downsample` bar
     applied to the decorated source; its on-screen twin is the level-1 seam, which Plan
     0033's brief 7 (the stillness reading) reads when its render half runs: that brief gains
     a decorated region then (an amendment to 0033, owed when Plan 0114 Phase 4 has rules).
  3. `the_coarse_answer_is_the_same_in_any_order` (under 2 s): the clip chunks of the region
     above generated ascending, descending and on 4 threads give equal hashes.

### Phase 5: Cross-platform vectors and the budget readings
- **Owner skill:** dev
- **What:** a fixed vector (seed, rules, extent, expected per-chunk hashes at full detail and
  at level 1) asserted on both CI arms; the RAM and mirror figures on the demo world.
- **Files touched:** `crates/svet-world/tests/decorate_vectors.rs`,
  `docs/nfr/03-memory.md`, `docs/nfr.md` section 5 (a reading row).
- **Done when:** the vector test passes on Linux and Windows CI (under 3 s); the readings log
  records generation time per chunk and per level-1 clip chunk, mixed-brick count and mirror
  bytes with and without the pass on Plan 0114's world at its default residency (or the
  hills, if 0114 has not merged), RTX host.

## Data shapes

```rust
// illustrative
pub trait Decoration: Sync {
    const REACH: u8;                       // voxels at full detail, 1..=16; cells = max(1, REACH >> level)
    fn decide(&self, n: &Neighbourhood, v: VoxelCoord) -> MaterialId;
    fn anchors(&self, _n: &Neighbourhood, _v: VoxelCoord) -> Option<(u64 /* PrefabRegistry id */, Rot)> { None }
}
pub struct DecoratedSource<S, R, R2 = ()> { /* inner, pass 1, optional pass 2, prefabs, seed */ }
pub trait WorldSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk);
    fn halo(&self, coord: ChunkCoord, margin: u8, out: &mut Halo) { /* default: neighbours' chunk() */ }
    // with Plan 0033's brief 1a on main:
    // fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill;
    // fn coarse_halo(&self, at: ClipCoord, margin: u8, rule: MipRule, out: &mut Halo) -> ClipFill;
}
```

**Halo arithmetic for a 64-voxel chunk (262 144 voxels).** The inner halo is
`H = R1 + R2 + E` (pass 1's reach, pass 2's reach if any, the largest anchored extent if any),
because pass 2 at a chunk voxel reads pass 1 within `R2`, pass 1 there reads the inner within
`R1`, and an anchor up to `E` outside the chunk reads its neighbourhood the same way. Reads
per chunk: `H = 8`: 80³ = 512 000 (1.95x the chunk); `H = 16`: 96³ = 884 736 (3.4x);
`H = 32`: 128³ = 2 097 152 (8.0x), so a rule set is kept small, and the uniform skip is what
keeps the pass near the chunk's own cost; Phase 2 reads it. The cap is `H <= 32`, checked at
construction (`DecorateError::HaloOverCap`). On the coarse grid the same `H` in cells reads
the same counts per clip chunk.

## Budgets

| `nfr.md` figure | projection (a guess) | how the close measures it |
|---|---|---|
| Section 5, a chunk's generation on the stream workers | at most 2x the inner source at `H = 8` with the skip; the baseline is the cave's 1.03e8 to 1.25e8 voxels/s/thread (section 5), about 2.1 to 2.5 ms a chunk | Phase 2 reading, 64 chunks, median of three |
| Section 5, a clip chunk's coarse generation | the same ratio over the inner coarse path; read, not projected (0033's own rate is not yet on record) | Phase 5 reading, per level |
| Section 3, RAM and mirror | mixed bricks rise where tops and cliffs are decorated; the count is read, not projected | Phase 5 reading |
| Section 2, frame | none on any profile (ADR-0090 rule 1) | unchanged |

## Risks & open questions

- **Determinism:** `decide` is consumer code. The trait's doc requires a pure function of the
  neighbourhood, the seed and the voxel; `order_check` catches order dependence in the engine
  and in a consumer's rule alike, and Plan 0114 Phase 4 runs it on the demo's rules. Float in
  a consumer's rule is the consumer's drift; the engine's helpers are integer.
- **The default halo is 27 chunk generations** for a source without a direct halo; its doc
  says so, and the demo's sources implement `halo` and `coarse_halo` directly.
- **The coarse answer is a rule on coarse cells, not a downsample of the decorated voxels**,
  so a rule whose output depends on fine structure (a stain 6 voxels deep at level 3's 8-voxel
  cells) rounds to a cell or vanishes; Phase 4's bar bounds the disagreement to the surface
  cells, and the seam reading (0033's brief 7) is where a visible mismatch would show.
- **Edits and persistence:** an edited chunk is saved and restored as is; an unedited one is
  regenerated identically. A dig next to a decorated voxel does not re-decorate (a decoration
  is generation, not simulation). Regrowth over time is not this plan.

## What this plan does NOT do

- No rules or materials of any game; the demo's are Plan 0114's.
- No growth over time, no spreading simulation (the backlog's "Noita-style dynamics").
- No profile: the world is the same under every profile.
- No free-standing content through anchors: trees, clumps on open ground, logs and flower
  patches are [Plan 0116](../0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md)'s
  scatter.
- No coarse answer for anchored prefabs (under a cell at level 3; Plan 0116's far copies are
  the path if a window misses them).
- No vine longer than the reach. If Plan 0114's window wants vines over 1.6 m, a followup
  adds an anisotropic anchor search (upward by the strand's length, a column read) to this
  pass.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to `docs/plans/logs/0113.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the wrapper, one pass, moss on an open top | dev | done; deviations in Notes; readings in [the log](../logs/0113.md) | 41796a33 |
| 2: the helpers, the second pass and the skip | dev | done; deviations in Notes; readings in [the log](../logs/0113.md) | c96006dc |
| 3: anchors and small prefabs | dev | done; deviations in Notes; readings in [the log](../logs/0113.md) | 80dc0301 |
| 4: the coarse answer | dev | done (done-when 1 as amended 2026-12-01: both halves asserted in the fix); deviations in Notes; readings in [the log](../logs/0113.md) | f66f917f, fix f3bd8fe3 |
| 5: cross-platform vectors and the readings | dev | done on Linux; the Windows arm is read at the merge's CI (Notes); readings in [the log](../logs/0113.md) | committed with this row |

### Notes

- Phase 1: `Neighbourhood::hash(salt)` hashes the pass's seed, a salt and the voxel (the plan's
  `hash(seed, v)` with the seed taken from the pass); `Neighbourhood` also offers `material()`
  and `get(offset)`, a read past the reach panics. `exposed` means the face's neighbour is
  `AIR`. `decorate::chunk_hash` and `Halo::with_box` are public (the tests' oracle and the
  hand-built neighbourhoods of Phase 2 use them). `UniformSource` implements `halo` directly.
  `DecoratedSource::coarse_chunk` answers `Unsupported` until Phase 4. A reach outside
  `1..=16` is a compile error (`const` assert in `DecoratedSource::new`), not a
  `DecorateError`. The ADR for the pass's shape is not yet written (owed at the go).
- Phase 2: the second pass is `DecoratedSource::then(rule)`, a type parameter defaulting to
  `NoPass` (a hidden `Decoration::PASS_THROUGH` const marks it); its `hash` is seeded by
  `mix64(seed)`. `lip(face)`: the voxel is not air, the voxel across `face` and the one
  below that are air. `below_solid(within)` returns the distance to the first non-air voxel
  below (`Option<u8>`). The skip reads per-8³-cell materials of the halo, then the grown box
  itself when the cells disagree. The reading ran on the canyon (Plan 0114 Phase 1 and 2,
  on this lane's base), whose `RuinsSource` has no direct `halo`, so the default (27 chunk
  generations) is in the figure; the plan's 2x projection at `H = 8` is not met by that path
  (readings log). A per-voxel `FnSource(material)` wrapper of the canyon took 1.6 s a chunk
  and was dropped from the reading. `lib.rs` re-exports `NoPass` (outside the phase's files).
- Phase 3: the table is set by `DecoratedSource::with_prefabs(PrefabRegistry) ->
  Result<_, DecorateError>`, which also returns `DecorateError::HaloOverCap` (`MAX_HALO` = 32);
  `then` panics on a source that already has a table (call it before `with_prefabs`). The
  rotated prefab's minimum corner sits at the anchor voxel. Both passes may anchor, each over
  its own input; anchored prefabs are written after both passes (read by neither), pass 1's
  before pass 2's, each in ascending `(z, y, x)`. Anchors are evaluated over the chunk grown
  by `E - 1` toward `-` only (the prefab extends `+` from its anchor), with the uniform-tile
  skip under the same contract as `decide` (stated on `anchors`). An anchored id missing from
  the table panics. Rotated prefabs are cached per chunk call. `Cells` is built once per halo
  and shared by the decide and anchor walks. No test anchors from pass 2. `lib.rs` re-exports
  `DecorateError` (outside the phase's files); `prefab.rs` is unchanged.
- Phase 4: **unmet:** done-when 1's second half. The `Half` downsample of the decorated slab
  has 0 moss cells at cell `z = 31` (4096 stone): the moss voxels at `z = 63` lie on the face
  between full chunks `z = 0` and `z = 1`, and the downsample reads exposure inside a chunk
  only, so no child of those cells is exposed and the all-children majority ties 4 moss to 4
  stone, going to the lower id (stone). Met in the Phase 4 fix after the amendment of
  2026-12-01 (slab below `z = 60`, moss cells at cell `z = 29`): both halves asserted, the
  reading `reading::the_downsampled_slab_top` removed.
  Deviations: `Neighbourhood` gains `level()` and `cells(voxels)` (`max(1, voxels >> level)`,
  0 stays 0); `sky_above` and `below_solid` scale their distance by it and count cells on the
  coarse grid; a rule reading a raw offset past `cells(REACH)` panics on the coarse grid as
  past the reach anywhere, so the tests' `Mixed` and `StainBelowMoss` read `n.cells(2)` and
  `n.cells(6)` (unchanged at full detail). `at()` on the coarse grid is the cell's minimum
  voxel and is the `v` passed to `decide`. The inner's `Uniform` passes through when its whole
  `coarse_halo` is one material (not when only the centre clip chunk is), and a decorated clip
  chunk whose cells come out all one material is answered `Uniform`. `coarse_halo` returns a
  `ClipFill`; `FnSource`'s `coarse_chunk` stays `Unsupported` while its `coarse_halo` is
  centre-sampled; `UniformSource` answers `coarse_halo` directly. An added test,
  `the_default_coarse_halo_reads_the_neighbours`, covers the default on `PlaneBoxSource`.
- Phase 5: **unconfirmed:** the vector test on Windows CI (not run; no mingw gcc on this box);
  it passes on Linux. The readings ran on the hills (Plan 0114 not merged), with the default
  `halo` and `coarse_halo` (the hills implement neither), in the dev profile at opt-level 2,
  not release. `nfr.md` section 5 gains a bullet, not a table row (the section has no table).

### Close triggers

- **Generation (`docs/nfr.md` section 5):** read on the hills through the trait's default halo
  (27 chunk generations), 11.78 against 174.43 ms a chunk, 1.24 against 30.18 ms a level-1
  clip chunk, residency to idle 85.5 against 2240.4 s (f3bd8fe3 plus Phase 5's tree, Ryzen 9
  5900HS, loaded). The plan's 2x at `H = 8` assumed a direct `halo` (Risks); no source has one
  yet, so the projection is unread under its condition, not met or missed. Phase 2's canyon
  reading puts the rule's own work at about 2.5 ms a chunk over the default halo's 20.3.
- **RAM and mirror (section 3):** read on the hills at the default residency: CPU bytes
  +13.2 %, mirror bytes +13.5 % (290.5 to 329.7 MiB); `docs/nfr/03-memory.md`.
- **Determinism:** the fixed vector is blessed on Linux; the Windows arm reads it at the merge's
  CI run.

## Followups

- **The coarse grid's reach is a trap for a rule written at full detail** (close review): a
  raw `Neighbourhood::get` offset past `cells(REACH)` panics on the coarse grid only (at level
  4 every reach is one cell), on a stream worker, and `Done::Panicked` resumes it on the main
  thread; `order_check` runs full detail only, so a consumer's tests do not hit it. Owed before
  Plan 0114 Phase 4's rules: either `order_check` gains a coarse arm over the far field's levels,
  or 0114 Phase 4 gains a done-when that runs its rules' `coarse_chunk` at every level (an
  architect amendment to 0114).
- **The direct-halo reading** (close review): Plan 0114 owes `RuinsSource` a direct `halo`
  (its Phase 1 note) and `coarse_halo` (its Phase 4); its Phase 4 readings are this plan's
  generation projection read under its condition.
- **Mip exposure at a chunk face:** `docs/backlog.md` (Phase 4's amendment).
- **Process (close review):** Phase 5's decorated residency ran 37 min under the perf lock,
  past the owner's 20-minute line, without a projection from its first arm (the inner arm's
  85.5 s at the 15x per-chunk ratio projected about 21 min).
