# 0141: Far field after jumps: pool and sun cells

> **Status:** done (2026-12-14): the quad pool's free ranges merge, so both 2 km jumps fill on both adapters; a far hit with no sun cell reads its horizon; the haze where no level is mirrored; one test of the plan owes its soak mark
> **Created:** 2026-12-13
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0116, ADR-0095, ADR-0112; none new
> **Runs:** after Plan 0139 closes, from main.
> **Source:** Plan 0139's Phases 9, 10 and 5, moved whole on 2026-12-13 by the owner's rule
> that a lane lives at most two days ([its log](../logs/0139.md), the split and the cut).
> **Readings** go in `docs/plans/logs/0141.md`.

## TL;DR

Three things Plan 0139's two days had no room for: the haze the owner chose where no level
is mirrored after a jump (a pixel under the horizon there reads the dark under-sky, and
now the haze's colour at the far limit), and two defects its first run found. After a second jump of 2 km the quad pool refuses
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
  `store_own_visibility` answer fully lit ([Plan 0139's log](../logs/0139.md), "The sun term
  where no cell is computed"). While the far field fills, a far hit under a caster is
  bright until its tile is computed. Seen in Plan 0139's window 0139a (2026-12-13): on the
  jump back the far canyon slopes showed no cast shadow for a few seconds while loading, then
  the shadows landed (`owner-stills/plan-0139/0139a-slope-shadow-loading.png` and
  `0139a-slope-shadow-after.png` in the live archive).
- **The haze.** After a jump the coarsest level in view is absent for up to three seconds
  on the RTX (Plan 0139's Budgets). There a miss under the horizon reads the dark
  under-sky, and a far hit behind an unmirrored chunk shows the rock's inside (its Phase 2
  read 2878 stone pixels with the near two clip columns held). The owner's answer 2 there,
  ADR-0116.
- **The owner's rules:** stable image first; no waiting.

## Decision

Free ranges of the quad pool merge with their neighbours and serve any size; a far hit with
no computed sun cell takes its visibility from the horizon walk its cell's pass would take;
and ADR-0116's haze: a pixel under the horizon whose ray crosses an unmirrored chunk of the
coarsest level takes the aerial volume's colour at the far limit.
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

**Order of work:** 5, 1, 2, 3, 4. Phase 5 is Plan 0139's Phase 5 (the haze), which missed
its cut there; it keeps its number and its text. **The cut:** three mechanism phases are
over the pace Plan 0139 read (a mechanism phase with a timed pair is five to eight hours,
most of it the GPU's turn). Phase 2 starts only if Phase 1's commit lands within 20 hours
of the lane's first commit; later, it moves to a next plan by an architect's amendment.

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
- **The hit pass's walk is a pipeline variant** (taken on the recommendation, orchestrator,
  2026-12-14). The first timed pair missed `hit` by 0.06 to 0.08 ms with no pixel walking: the
  driver sizes registers for the whole kernel, so the inlined walk costs every frame. A
  branch, a uniform check or a function boundary cannot change that. So: an `override FAR_WALK: bool
  = true` gates `far_hit_record`'s walk, and the walk there is the levels part only (a far hit's
  layer is 1 to 3; the near part stays for `store_own_visibility`'s near callers). The hit pass
  keeps a walk and a no-walk pipeline per `ENTITIES` arm, each pair built together, and `hit`
  and `hit walk` both at start-up. The frame picks the walk arm while
  `SunTerms::any_never_computed()` holds: a slot of a placed layer stamped 0, read after the
  frame's sun-term step and regardless of `held` or the key. Added to Done when: a
  `sun_term.rs` unit test that the flag is set after a placement scrolls a slot and while
  held, and clear once every slot is stamped; the timed pair is retaken once, same bar. The
  RTX reading logs the arm at each fill line. If the retake misses again, the dev stops; that
  owner question is (a) accept the cost, or (b) the walk at temporal's reader with a record
  bit. Added files: `frame/marcher.rs`, `frame/encode.rs`, `frame/pipelines.rs`,
  `gpu_world/sun_term.rs`, under `crates/svet-render/src/`.
- **Allowed touch, `temporal.wgsl`:** the never-true `if (far.levels > 3u) { return; }` at
  the entry, a uniform `far` read that keeps llvmpipe from a null descriptor in
  `key_levels_tan` (the log's bisect).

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
  round, with no part left coarse for good, that no far slope flashes bright before it
  takes its shadow, and that the haze after a jump reads as distance and gives way without
  a pop that bothers.

### Phase 5: The haze where no level is mirrored
- **Owner skill:** dev
- **What:** The hit pass walks a ray that ends in a far hit, or a miss under the horizon,
  across the coarsest level's table and marks the pixel where it crosses an absent entry first.
  A marked hit is dropped. The composite shades a marked pixel under the horizon as the
  aerial volume at the far limit over its horizon sky.
- **Files touched:** `crates/svet-render/src/shaders/far_field.wgsl`, `hit.wgsl`, `hitrec.wgsl`,
  `composite.wgsl`, `crates/svet-render/src/frame/far_field.rs`,
  `apps/flythrough/tests/gpu_far_field/clip.rs`.
- **Done when:** in `gpu_far_field`, `an_unmirrored_level_reads_as_haze` (about 8 s on lavapipe
  quiet, a guess: Plan 0139 Phase 2's test on this rig read 18.9 s capped and loaded), a plateau seen from above its rim, the far field on: with every clip chunk of the
  coarsest level held by `debug::hold_clip`, the marked pixels are exactly the misses under the
  horizon (the two counts equal), and each is within 2/255 a channel of `inscatter(limit) +
  transmittance(limit) x sky(horizon, azimuth)`, which the test computes from the read-back
  volume and sky view; with nothing held, 0 pixels are marked and the image is byte-equal to
  Plan 0139's tip's, exact; a miss above the horizon is never marked; a ray that leaves the level's
  ball through its far limit with every entry on its way mirrored is not marked (the world's
  edge from altitude keeps today's image, exact). `a_hit_behind_an_unmirrored_chunk_reads_as_haze`
  (about 8 s quiet, a guess; Plan 0139 Phase 2's plateau and eye, its two columns of clip chunks nearest
  the eye held, clip x 3 and 4, voxels x < 640: every ray into the plateau crosses held chunks
  before the ones left, which stand beside each other): the test's own walk finds over 0 rays
  that cross a held chunk and then meet the side a chunk left draws toward a `Cells` chunk
  left in front of it (asserted first, so the case is on screen); the marked pixels are
  exactly those whose ray that walk takes across a held chunk before its far hit or the limit
  (the two sets equal); 0 pixels are stone, exact; a marked hit above the horizon has the
  image of the miss at its pixel, exact; a near hit is never marked. **It bites:** the dev
  runs the test on the tree before this phase first and logs its stone count, which is
  that Phase 2's printed reading for this hold and must be over 0 (the half at y >= 0 reads 0: no
  ray from this eye crosses it into the half left). If it is 0, the dev takes another hold of
  the plateau's clip chunks, or the eye moved in y, whose count before the phase is over 0,
  notes the deviation and goes on: every assertion stands. That Phase 2's test (`a_held_back_neighbor_shows_no_side`) loses its two
  printed holds here (two of its five frames). The walk is bounded: at most twice the window's edge in steps,
  asserted in the shader's CPU twin, and no ray walks while no chunk of the coarsest level's
  ball is unmirrored. Timed, interleaved with Plan 0139's tip at its Phase 1's pose, settled and
  from a pose 300 m up over the far limit: the scope `hit` at most the control's plus its
  spread (noisy); while filling after a jump, the marked pixels and `hit`'s milliseconds are
  logged, no bar. No setting: the term is on whenever the far field is.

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
| The scope `hit`, settled, against the tip before Phase 2, and before Phase 5 | the control's plus its spread, noisy | the same |
| A dark under-sky pixel where a ray crosses an unmirrored coarsest chunk (Phase 5's rig) | 0, exact | 0, exact |
| A far hit shown behind an unmirrored coarsest chunk (Phase 5's rig) | 0, exact | 0, exact |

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
- **Haze in place of a wall.** The swap from the haze to the level is a change of image
  the owner judges in the window. If the hit record has no free bit for the mark, the dev
  stops and the architect amends. Phase 5's walk runs on far hits and on misses under the
  horizon, only while a chunk of the coarsest level's ball is unmirrored.
- **Determinism, threading.** None touched: render side only, no new thread or lock.

## What this plan does NOT do

- No change to the pool's size, the bins' rounding, the levels or the fill's order (Plan
  0139); no compaction.
- No start-up stage (Plan 0139) and no haze over the settled far limit (Plan 0035): Phase
  5's term shows only where a chunk is not mirrored.
- No fix of the upload queue's re-key (`docs/backlog.md`, if Plan 0139 leaves the entry).

## What this removes

`QuadRanges`' free list a bin; the fully lit answer of `lit_read` and
`store_own_visibility` where no cell is computed; the dark under-sky where no level is
mirrored, and the two printed holds of `a_held_back_neighbor_shows_no_side`. The rig under `far-read` goes at Phase 3
unless a later plan is named for it.

**Knob growth:** none. No flag, no settings row, no `Lighting` or `AutoExposure` field; no
cap in `scripts/budgets.json` moves. Phase 5's haze has no switch.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-13 | architect, Plan 0139's cut for its Phase 5 | 5, 4, Budgets | The haze where no level is mirrored lands here first, its text moved whole with its two Budgets lines; the window judges it; Phase 2 takes a cut for the lane's two days. |
| 2026-12-14 | architect, orchestrator's recommendation | 2 | `hit`'s miss with no pixel walking: the walk moves into a pipeline variant picked while a slot is never computed, the hit side the levels part only, one retake; the temporal guard allowed. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings go to
> `docs/plans/logs/0141.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 5: The haze where no level is mirrored | dev | done: both haze tests pass on lavapipe; the walk also runs on near hits the dissolve turns; `WHOLE_HASH` re-derived (option A, orchestrator, 2026-12-14: 500 misses past the finite world carry the haze); `hit` p50 at the pose 0.990 against 1.010 ms, from 300 m up 0.874 against 0.733 (one pair, to retake in Phase 3) | ec14d7d5, e6863f4c |
| 1: The quad pool merges its free ranges | dev | done: the base reading refused after jumps with 3 to 5 times the need free in ranges; the two unit tests and the fill-to-capacity test pass; at Floor both jumps fill (107.6 s, 75.4 s), 0 refusals, 0 syncs stopped by the pool | this commit |
| 2: A far hit with no sun cell reads its horizon | dev | done: the walk runs in a `FAR_WALK` arm of the hit pass, picked while a slot is never computed; `a_far_hit_with_no_sun_cell_reads_its_horizon` and the gpu tier pass on lavapipe (283 + 6); RTX fill lines, walk arm on 3 of 161; the retaken pair `hit` p50 1.331 and 1.325 against base2 1.340, bar 1.387 (the first base void, the machine); the walk flag ignores the key light (log) | 3c928e47, this commit |
| 3: The tip's readings and the docs | dev | done: after two 2 km jumps every level fills on both adapters (RTX 67.7, 64.1 s; RENOIR 38.7, 36.1 s), 0 clip chunks pending, 0 refused, where Plan 0139's tip does not fill in 300 s; no far hit on an uncomputed sun cell on any fill line; `hit` level with the tip before Phase 2 (RTX 1.241 against 1.294 ms, RENOIR 2.802 against 2.731); against Plan 0139's tip +0.2 ms from 300 m up, split to the merge of Plan 0137 (Phase 5 alone level; backlog); `check-budgets.mjs` 0, no cap raised; the gate and `test-times.mjs` left for the close review; the `far-read` rig goes after Phase 4's window | this commit |
| 4: The owner's window | human | done: window 0141a, 2026-12-14, the owner: "all good", "jump is good" (haze as distance with no pop, no bright flash before the shadow, whole all round); the cold fill and the jump away seen, the jump back not seen (closed at about 111 s; Phase 3's batch fills it on both adapters); the `far-read` rig stays, named by Plan 0142 and the backlog (log) | this commit |

### Notes

### Close triggers

- **What shipped:** fix and feature. `QuadRanges` keeps free ranges by start and by size,
  best fit, merged at a release, so a range freed in one bin serves any other; a far hit
  whose column holds no computed sun cell takes the key's visibility from the horizon walk
  its cell's pass would take, in a `FAR_WALK` arm of the hit pass picked while a slot is never
  computed; a pixel under the horizon whose ray crosses an absent entry of the coarsest
  level reads the aerial volume at the far limit over its horizon sky (`HIT_HAZE`, ADR-0116).
- **Public API changed:** added `svet_render::debug::hold_sun_term`, `far_pending_need`,
  `hit_walks`, `far_raster_plane`, `internals::haze_walk`, and `FarStats::refused` by cause
  and `FarStats::pool_free` by bin. Shader interface: `FarField::absent` (a word added to the
  far uniform), the hit record's flag bit 1 is `HIT_HAZE`, the override `FAR_WALK`; no new
  binding. No flag, settings row or knob.
- **Budget readings:** `docs/nfr.md` section 7's far fill line and
  `docs/nfr/07-startup-and-build.md`, "The far field after jumps (Plan 0141)": after two
  2 km jumps every level fills on the RTX at Floor (67.7, 64.1 s) and the RENOIR at Portable
  (38.7, 36.1 s), 0 pending, 0 refused, where Plan 0139's tip leaves them unfilled after
  300 s; 0 fill lines with a far hit on no computed sun cell. `gpu:hit` settled, three pairs:
  level with the tip before Phase 2 on both adapters; against the tip before Phase 5 +0.11 ms
  at the pose and +0.16 ms from 300 m up on the RTX, split to the merge of Plan 0137 (Phase 5
  alone -0.02 ms; `docs/backlog.md`). The held frame wall p50 while filling, read at the close
  from the batch's frame marks (`live/p1/*/run.log`, the lane's runs): against the tip before
  Phase 2, the cold fill, RTX 15 against 15 ms (1.00) and RENOIR 46 to 47 against 45 ms
  (about 1.03, the hold's first base run left out); against Plan 0139's tip, RTX 15 to 16
  against 17 ms in every episode (0.9 or under), RENOIR jump back 45 against 42 ms (1.07),
  jump away 51 against 38 ms, not like for like (that tip refuses its meshes and never fills).
  The RTX's p90 while filling, about 20 to 30 ms, rose with the merge of Plan 0137, not this
  plan's phases. The memory line held: the pool and the records keep their reservations.
- **Gate at the tip:** d46851a7, `SVET_GATE_OK=1 SVET_REQUIRE_SOFTWARE_ADAPTER=1`, gate
  profile, after `scripts/build-guests.sh`, shared perf lock: 2093 run, 2093 passed, 313
  skipped, 2432.0 s at load 15.4 to 7.5 beside Plan 0142's lane, indicative. 205 tests over
  10 s; of this plan's, `a_far_hit_with_no_sun_cell_reads_its_horizon` read 38.5 s (the
  lane's 22.7 to 85.8 s): it owes its soak mark; the two haze tests read 10.4 and 9.8 s,
  loaded, at the line.
- **Outstanding `human` phases:** none. Window 0141a saw the cold fill and the jump away;
  the jump back is Phase 3's batch.

## Followups

- **Owed chore:** `#[ignore = "soak"]` on `a_far_hit_with_no_sun_cell_reads_its_horizon`
  (`apps/flythrough/tests/gpu_far_field/sun.rs`), with its doc comment's time; Phase 3's
  done-when, not done in the lane.
- `docs/backlog.md`, "The hit pass keeps its far walk arm at night": the walk flag ignores
  the key light, as the amendment wrote it.
- `docs/backlog.md`, "Plan 0137's merge costs gpu:hit +0.2 ms from 300 m up".
- The rig under `far-read` stays: Plan 0142 names the feature and decides what leaves at
  its Phase 5; the backlog's fill-order entries read their fixes on `--far-read fill,0,jump`.
- **Arms:** this plan adds none (`FAR_WALK` is picked by the frame, not a setting). Plan
  0139's close expired `look.far_sun_step = disc` (Plan 0033's temporary arm, no question
  named); it is still in the tree: a chore removes it unless the owner names its question.
- Close review nits: `a_hit_behind_an_unmirrored_chunk_reads_as_haze`'s "a near hit is
  never marked" cannot fail, since the hit pass clears `found` on a marked pixel; the
  marked set's equality with the test's own walk carries that claim.
