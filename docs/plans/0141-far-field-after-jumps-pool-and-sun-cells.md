# 0141: Far field after jumps: pool and sun cells

> **Status:** approved (2026-12-13, owner)
> **Created:** 2026-12-13
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md)
> **Related ADRs:** ADR-0116, ADR-0095, ADR-0112; none new
> **Runs:** after Plan 0139 closes, from main. Approval pending the owner.
> **Source:** Plan 0139's Phases 9 and 10, moved whole on 2026-12-13 by the owner's rule that
> a lane lives at most two days ([its log](logs/0139.md), the split).
> **Readings** go in `docs/plans/logs/0141.md`.

## TL;DR

Two defects of the far field that Plan 0139's first run found beside the owner's finding,
and that its two days had no room for. After a second jump of 2 km the quad pool refuses
meshes although a fifth of its ranges are free, so level 1 stays short for good; the pool
now merges its free ranges. And a far slope whose sun cell is not yet computed reads fully
lit, a bright flash while the field fills; it now reads its own horizon. The first thing
seen is a reading: the refusals by cause after two jumps. The first thing on screen is two
jumps away and back with every level whole behind the camera.

## Context & problem

- **The pool.** Plan 0139's run 1: after two jumps the pool's ranges sit at capacity with
  15.2 M quads live of 28.5 M taken and 6 011 clip chunks pending. Its Phase 3 runs:
  `NOT filled after 300.0 s` in every jump episode, level 1's ball short out of view by
  9 332 to 23 219 chunks. Read in code, not yet counted: `QuadRanges` keeps a free list a
  bin, and a range freed in one bin never serves another.
- **The sun cell.** Where no layer holds a computed cell, `lit_read` and
  `store_own_visibility` answer fully lit ([Plan 0139's log](logs/0139.md), "The sun term
  where no cell is computed"). While the far field fills, a far hit under a caster is
  bright until its tile is computed.
- **The owner's rules:** stable image first; no waiting.

## Decision

Free ranges of the quad pool merge with their neighbours and serve any size; a far hit with
no computed sun cell takes its visibility from the horizon walk its cell's pass would take.
We rejected a larger pool (the size is the owner's, and the stranded fifth would strand
again), compaction on the GPU (quads move, a frame's cost for a range's gain) and holding a
far hit dark until its cell is computed (a dark flash for a bright one).

## Architecture diagram

```mermaid
flowchart LR
    subgraph render[svet-render]
        M[clip mesh] --> A[QuadRanges: alloc, best fit]
        A --> P[quad pool]
        F[release] --> G[merge with free neighbours] --> A
        H[far hit] --> C{sun cell computed?}
        C -- yes --> L[lit_read: the cell]
        C -- no --> W[horizon walk at the hit] --> L2[lit_read: the walk]
    end
```

## Implementation phases

**Order of work:** 1, 2, 3, 4. If Plan 0139's Phase 5 (the haze) missed its cut, it lands
here first, by an architect's amendment that moves its text.

### Phase 1: The quad pool merges its free ranges
- **Owner skill:** dev
- **What:** `QuadRanges` merges a released range with its free neighbours, and a request
  with no free range of its bin takes the smallest free range that holds it, the rest staying
  free. The pool's size, the bins' rounding and the bindings stay. No quad moves on the GPU.
- **Files touched:** `crates/svet-render/src/gpu_world/far.rs`,
  `apps/flythrough/src/run/far_fill.rs`, `docs/plans/logs/0141.md`.
- **Done when:** first the reading, on Plan 0139's tip (the rig under `far-read`), `fill,0,jump` at Floor: at each episode's end
  the refusals by cause (records, quads) and the free quads by bin. If the records refuse, or
  the free quads are under what the pending chunks need, the dev stops and the architect
  amends: the pool's size is the owner's. Then, in `svet-render`'s unit tests (under 1 s
  each): `a_released_pool_is_one_free_range` (a seeded spread of meshes filled to the first
  refusal, every range released in a seeded order: one free range of the pool's capacity,
  exact); `a_released_pool_serves_another_size` (filled with ranges of the smallest bin,
  all released, then meshes of 40 000 quads: exactly `capacity / range_quads(40 000)`
  served, rounded down, where the tree before serves 0); no range handed out overlaps a live one, at
  every alloc of both runs (property); `the_quad_pool_fills_to_its_capacity_within_a_quarter`
  holds as written. At Floor, `fill,0,jump`: both jumps fill (0 clip chunks pending a level)
  and the jump back has 0 syncs stopped by the pool (a property; order-dependent, so noisy).

### Phase 2: A far hit with no sun cell reads its horizon
- **Owner skill:** dev
- **What:** Where no layer holds a computed cell, `lit_read` and `store_own_visibility` take
  the key's visibility from the horizon walk the cell's own pass would take, at the hit
  (`key_levels_tan`; a near cell both parts), times the face's cosine for `lit_read`. Never 1
  by default.
- **Files touched:** `crates/svet-render/src/shaders/sun_term.wgsl`, `key_horizon.wgsl`,
  `far_field.wgsl`, `crates/svet-render/src/gpu_world/readings.rs` (`debug::hold_sun_term`),
  `apps/flythrough/tests/gpu_far_field/sun.rs`, `apps/flythrough/src/run/far_fill.rs`,
  `docs/plans/logs/0141.md`.
- **Done when:** first the reading, on Plan 0139's tip at its Phase 1's pose
  (ruins, -3449.9 2930.7 842.0, yaw 327 pitch -15), a cold start and a jump: the
  far hit pixels with no computed cell at each line of the fill's timeline. If the count is
  over 0 once the fill and the sun term's queue are done, the dev stops: those cells are
  never computed, not late, and the architect amends. Then, in `gpu_far_field`,
  `a_far_hit_with_no_sun_cell_reads_its_horizon` (the wall rig of
  `a_far_wall_shadows_the_ground_at_the_camera`, the sun term's pass held by
  `debug::hold_sun_term` so no tile is computed; about 6 s on lavapipe, a guess): every far
  ground pixel the test's own horizon (the wall's top over the pixel's distance against the
  sun's elevation) puts under the wall by more than the disc's ramp has the record's lit
  field 0, exact (the tree before reads the cosine there, so the test fails on it); every one in the
  open by more than the ramp has the field's value for the face's cosine, exact, the rig's
  elevation chosen off a rounding edge; with the pass released and settled the image is
  byte-equal to the one before this phase, exact. Timed, interleaved with the tip before it,
  settled at that pose: the scope `hit` at most the control's plus its spread (noisy);
  while filling, the pixels that take the walk and `hit`'s milliseconds are logged, no bar.
  If the hit pass cannot bind what the walk reads, the dev stops and the architect amends.

### Phase 3: The tip's readings and the docs
- **Owner skill:** dev
- **What:** One batch at the tip against the bars under Budgets, on both adapters; the docs
  take the figures; the rig under `far-read` stays or goes.
- **Files touched:** `docs/nfr.md`, `docs/nfr/07-startup-and-build.md`, `docs/backlog.md`,
  `docs/plans/logs/0141.md`.
- **Done when:** the log holds the batch (machine, commit, load) with each bar met or named
  as missed; a ratio line is three pairs back to back in one hold; the gate tier is green
  under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`; `check-budgets.mjs` exits 0 with no cap raised;
  `test-times.mjs` on that gate's log, read quiet, and a test of this plan over the soak
  line takes its mark.

### Phase 4: The owner's window
- **Owner skill:** human
- **What:** One run, ruins at Floor from the owner's pose: a jump 2 km away, a full turn,
  the jump back, a full turn. The new version only.
- **Files touched:** none; the stills go to `~/Work/svet-live-archive/owner-stills/plan-0141/`.
- **Done when:** the owner says that after each jump the far land is whole all the way
  round, with no part left coarse for good, and that no far slope flashes bright before it
  takes its shadow.

## Data shapes

```rust
// illustrative
/// Free ranges of the quad pool by start; neighbours merge at a release.
struct QuadRanges {
    free: BTreeMap<u32, u32>, // start -> quads, no two adjacent
    capacity: u32,
}
```

No new buffer and no new binding for the pool. Phase 2 binds to the hit pass what the sun
term's own pass reads for its walk; if it cannot, the dev stops.

## Budgets

Read in Phase 3's batch: ruins at the owner's pose, RTX 3080 Laptop at Floor and RADV RENOIR
at Portable, both on the Ryzen 9 5900HS; `--profiler-dump`, the far row's counts.

| line | RTX | RENOIR |
|---|---|---|
| Clip chunks pending after two jumps of 2 km at Floor, the quad pool at its size | 0 | 0 |
| A far hit with no computed sun cell that reads fully lit under a caster (Phase 2's rig) | 0, exact | 0, exact |
| Every level's ball mirrored after a jump of 2 km, against Plan 0139's tip in the same batch (there: not in 300 s) | filled, a property | filled, a property |
| The scope `hit`, settled, against the tip before Phase 2 | the control's plus its spread, noisy | the same |

Held: `docs/nfr.md` section 3 (the pool and the records keep their reservations, read
once); the frame's wall p50 while filling, as a ratio to the tip before.

## Risks & open questions

- **The pool's reading may refute the plan.** If the records refuse, or the free quads are
  under what the pending chunks need, merging gains nothing: the dev stops after Phase 1's
  reading and the pool's size is the owner's question.
- **Fragmentation.** Best fit without compaction can still strand quads between live
  ranges. Phase 1's property test bounds one seeded order; the jump run reads the rest.
- **The walk in the hit pass** costs a march a pixel while cells are missing. Phase 2 logs
  how many pixels and for how long; Plan 0139's order shortens it.
- **GPU.** Phase 2 may need a binding the hit pass does not hold; no new feature.
  `debug::hold_sun_term` is a test hook: if it passes a pinned count of public functions,
  the dev stops and reports.
- **Determinism, threading.** None touched: render side only, no new thread or lock.

## What this plan does NOT do

- No change to the pool's size, the bins' rounding, the levels or the fill's order (Plan
  0139); no compaction.
- No haze, no start-up stage (Plan 0139), unless its Phase 5 moves here.
- No fix of the upload queue's re-key (`docs/backlog.md`, if Plan 0139 leaves the entry).

## What this removes

`QuadRanges`' free list a bin; the fully lit answer of `lit_read` and
`store_own_visibility` where no cell is computed. The rig under `far-read` goes at Phase 3
unless a later plan is named for it.

**Knob growth:** none. No flag, no settings row, no `Lighting` or `AutoExposure` field; no
cap in `scripts/budgets.json` moves.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings go to
> `docs/plans/logs/0141.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The quad pool merges its free ranges | dev | not started | |
| 2: A far hit with no sun cell reads its horizon | dev | not started | |
| 3: The tip's readings and the docs | dev | not started | |
| 4: The owner's window | human | not started | |

### Notes

### Close triggers

- **What shipped:**
- **Public API changed:**
- **Budget readings:**
- **Gate at the tip:**
- **Outstanding `human` phases:**

## Followups
