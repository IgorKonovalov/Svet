# 0139: Far field fills fast with a stable stand-in

> **Status:** in-progress (2026-12-12)
> **Created:** 2026-12-12
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md)
> **Related ADRs:** ADR-0116 (proposed with this plan); ADR-0028, 0095, 0112
> **Runs:** beside the look track (Plans 0136, 0137); its window after 0136's.
> **Source:** the owner, window 0136, 2026-12-12; stills `run2-owner-8-half-cubes.png`,
> `run2-owner-9-hud.png`, `run2-owner-10-filled.png`, `run1-owner-1.png`, `run1-owner-3.png` under
> `~/Work/svet-live-archive/owner-stills/plan-0136/`.
> **Readings** go in `docs/plans/logs/0139.md`.

## TL;DR

In the ruins the far field takes over a minute to fill, and while it fills it shows giant
streaked columns and dark holes. This plan makes the coarsest clip level the stand-in: it is
generated and uploaded first, what the view holds before the rest, and a start holds the first
frame for it. No face is drawn beside a clip chunk that has not arrived, so the cut through the
rock never shows. After a jump, a pixel under the horizon whose ray crosses a clip chunk not
yet mirrored takes the haze's colour at the far limit, not the dark under-sky. The finer levels then fill in view first, and the uniform chunks stop being
meshed on the render thread. Phase 1 measures before any mechanism is built: it times the fill
per level and proves what the columns are. The first thing seen is its table; the first thing
on screen is a canyon start with the far slopes whole, coarse, from frame one.

## Context & problem

- **The finding.** Ruins at Floor, fly at x -3449.9 y 2930.7 z 842.0 voxels. The HUD read `far
  levels 11913 12502 15088 of 44473` early and `44228 43491 24127` after more than a minute
  (the streamer's residents per level, `run/hud_feed.rs` `far_sample`). The same at lighting
  half, so it is main's far field. Headless, the ruins at High took 155 s and 55 273 steps to
  `settled far`. `docs/nfr.md` section 7 reads 46 s (RTX) and 95 s (RENOIR) on the forest.
- **The generation order has no level and no view** (`stream/clip.rs` `ClipKey`: ring, then
  distance), and a worker takes a clip job only after every near job (`stream/workers.rs`,
  `Queue::clip`). The mirror's upload order is coarsest first (`gpu_world/far.rs` `order_key`),
  which cannot help while the coarse chunks do not exist. The HUD's early counts show level 1
  ahead of level 3.
- **The columns, read in code, not yet counted:** the sides of the clip chunks at the edge of
  the set that has arrived. `mesh_alone` meshes a `Cells` chunk with its neighbours as air;
  `mesh_beside` takes an absent neighbour as air. The strata in `run1-owner-3.png` are the
  rock's interior materials; the arc in `run2-owner-9-hud.png` is the ball's edge, nearest first.
- **The upload** spends its time budget (`far_time_spent`, the sync's 6 ms) on every clip chunk
  of the ball, uniform air included, and meshes each uniform solid chunk again when a neighbour
  comes or goes (`remesh_uniform`; the backlog's "The far field's meshing off the render
  thread" and "The far upload queue's rebuild at each focus-chunk crossing", both taken here).
- **The owner's rules:** no waiting (a minute is unacceptable, a stable approximation meanwhile),
  stable image first, decide by measurement on screen.

## Decision

ADR-0116: one fill order on both sides (coarsest level first, in view first), the coarsest
level in view held for by the start, no face beside an absent or uniform solid clip chunk, and
a uniform solid chunk as a fixed six-sided mesh that no neighbour's arrival meshes again; and,
the owner's answer 2, the haze's colour where a ray under the horizon crosses an unmirrored
chunk of the coarsest level. We
rejected a heightfield stand-in from the source (a second look that pops, no answer for
overhangs), meshing the uniform chunks on the workers (keeps the remesh), and keeping the order while hiding the gaps
under haze (keeps the minute).

## Architecture diagram

```mermaid
flowchart LR
    subgraph world[svet-world]
        V[view hint] --> K[ClipKey: level, in view, ring, distance]
        K --> W[workers: full tier, coarsest level, LOD ring, finer levels]
        W --> E[StreamEvents]
    end
    subgraph render[svet-render]
        E --> O[FarState order: same key]
        O --> T[level table]
        O --> Q[quad pool]
        T --> R[far raster: side quad culled beside absent]
        Q --> R
    end
    subgraph app[flythrough]
        S[start stage: coarsest in view] --> F[first frame]
    end
    T --> S
```

## Implementation phases

**Order of work:** 1, 2, 8, 3, 9, 4, 5, 10, 6, 7. Phases 8 to 10 answer Phase 1's run 1 and
keep their numbers, so no reference moves.

### Phase 1: The fill timed and the columns counted
- **Owner skill:** dev
- **What:** A reading rig under the feature `far-read` (or `examples/settle.rs`): the fill's
  timeline per level and the fragments of a half-filled far field by class. No mechanism.
- **Files touched:** `apps/flythrough/src/run/far_read.rs`, `apps/flythrough/examples/settle.rs`,
  `crates/svet-render/src/gpu_world/readings.rs`, `docs/plans/logs/0139.md`.
- **Done when:** the log holds, for the ruins at the owner's pose (facing as
  `run2-owner-8-half-cubes.png`) on the RTX at Floor and High and the RENOIR at Portable, paced
  as a window (sync budget on), from a cold start and after a jump there from 2 km away:
  1. per level, seconds to *in view* and to *the ball*, generated and mirrored, four columns;
  2. the workers' split: near jobs taken before the first clip job and before the last, CPU
     seconds a clip chunk per level by answer (uniform by bound, uniform after columns, cells);
  3. the mirror's split by profiler scope (`mirror sync: far upload`, `far mesh beside`, `far
     remesh`, `far upload: order`, `far columns`): calls and ms a sync, uploads a sync, syncs
     stopped by time, bytes or pool, remeshes per uniform chunk;
  4. a headless still with the fill stopped at the HUD's early counts, and its far fragments
     by class: a side beside an absent neighbour (`Cells`, uniform), any other face; and what a
     pixel reads where no level is mirrored;
  5. the headless `settled far` run's steps explained as uploads a step.
  The log names the dominant source of the time and says whether the columns are the sides.
  Exploration: no bars. If the columns are not the sides, or generation is not the wait, the
  dev stops and the architect amends Phases 2 to 5.

### Phase 2: No face beside an absent clip chunk
- **Owner skill:** dev
- **What:** The far raster's vertex stage collapses a quad on its chunk's side whose neighbour's
  table entry is absent or uniform solid. A uniform solid chunk becomes a fixed six-sided mesh,
  drawn while a neighbour is neither; `mesh_beside` and the remesh pass leave.
- **Files touched:** `crates/svet-render/src/shaders/far_raster.wgsl`,
  `crates/svet-render/src/gpu_world/far.rs`, `crates/svet-render/src/far_mesh.rs`,
  `apps/flythrough/tests/gpu_far_field/clip.rs`.
- **Done when:** in `gpu_far_field`, `a_held_back_neighbour_shows_no_side` (a plateau of stone
  under a one-cell cap of a second material, half its clip chunks held by `debug::hold_clip`,
  seen from the side): 0 pixels of stone, exact; with nothing held the image equals the one
  before this phase, exact (about 4 s each on lavapipe, a guess). In `svet-render`'s unit
  tests: a uniform solid chunk between two uniform solid neighbours has no draw, and gains one
  when a neighbour becomes `Cells`, with no mesh call (the count of `mesh_chunk` calls is 0,
  exact). `FarStats::remeshed` is gone. Timed, interleaved with main at Phase 1's pose: the
  scope `mirror sync: far field` p50 while filling at most 0.8 of the control's (noisy; a
  proposal, amended if Phase 1's split gives `far mesh beside` under a fifth of it), and
  `far raster` no more than the control's plus its spread.

### Phase 3: One order: coarsest first, in view first
- **Owner skill:** dev
- **What:** `Streamer::set_view` takes an optional view cone; `ClipKey` orders by level
  (coarsest first), in view, ring, distance; a worker takes the coarsest level's jobs before
  the LOD-only tier. `order_key` takes the same terms and keys each level against its own clip
  chunk.
- **Files touched:** `crates/svet-world/src/stream/clip.rs`, `stream/workers.rs`,
  `stream/mod.rs`, `crates/svet-render/src/gpu_world/far.rs`, `apps/flythrough/src/run/far.rs`,
  `crates/svet-dst/` (the streamed scenario sets a view).
- **Done when:** CPU, under lockstep (`svet-world`, under 2 s each): with a view set, no
  finer-level clip job is taken while a coarsest-level job is queued, and inside a level no job
  outside the cone while one inside it is queued (property, every pop of the first fill
  checked); with and without a view the world after the fill is byte-equal (the existing
  content hash); the incremental queue's oracle still agrees with a rebuild. A turn of the view
  re-keys only past a fixed angle step, and the scope `far upload: order` reads at most the
  control's p99 (noisy, interleaved). Timed at Phase 1's pose, interleaved with main, three
  pairs: seconds to the coarsest level in view mirrored, and to every level in view mirrored,
  each at most 0.33 of the control's (noisy; proposals until Phase 1's readings). Until owner
  question 1 is answered the second ratio is logged, not a stop: under answer 3 the finer
  levels start after the LOD-only ring, 60 s into run 1.

### Phase 4: The start holds for the coarsest level; free entries
- **Owner skill:** dev
- **What:** A start-up stage waits for the coarsest level in view, generated and mirrored
  without a sync budget. Uniform air entries and undrawn uniform solid ones are written in
  runs outside the time budget. The HUD's far row adds the clip chunks in view still waiting.
- **Files touched:** `crates/svet-runtime/src/startup.rs`, `apps/flythrough/src/run/loading.rs`,
  `run/loading/pre_roll.rs`, `run/hud_feed.rs`, `hud/stats.rs`,
  `crates/svet-render/src/gpu_world/far.rs`, `docs/flythrough.md`.
- **Done when:** `a_start_shows_the_coarsest_level_in_view` (`gpu_far_field`, about 6 s on
  lavapipe, a guess): at the first world frame of a streamed start, 0 clip chunks of the
  coarsest level in the view cone are absent from the mirror, exact, and the frame holds 0
  pixels of sky under the rig's known skyline, exact. `no_stage_waits_for_the_far_field` is
  rewritten to the new stage's order. A sync that writes 10 000 uniform air entries uploads
  the same count of `Cells` chunks as one that writes none (exact, the sync clock stubbed).
  Timed, interleaved with main: the time to the first world frame at most 1.5 of the control's
  on the forest and the ruins (noisy; a proposal).

### Phase 5: The haze where no level is mirrored
- **Owner skill:** dev
- **What:** On a miss under the horizon the hit pass walks the ray across the coarsest level's
  table in clip chunk steps to the far limit and marks the pixel when it crosses an absent
  entry. The composite shades a marked pixel as the aerial volume's value at the far limit
  over the sky at the horizon of its azimuth.
- **Files touched:** `crates/svet-render/src/shaders/far_field.wgsl`, `hit.wgsl`, `hitrec.wgsl`,
  `composite.wgsl`, `crates/svet-render/src/frame/far_field.rs`,
  `apps/flythrough/tests/gpu_far_field/clip.rs`.
- **Done when:** in `gpu_far_field`, `an_unmirrored_level_reads_as_haze` (about 5 s on lavapipe,
  a guess), a plateau seen from above its rim, the far field on: with every clip chunk of the
  coarsest level held by `debug::hold_clip`, the marked pixels are exactly the misses under the
  horizon (the two counts equal), and each is within 2/255 a channel of `inscatter(limit) +
  transmittance(limit) x sky(horizon, azimuth)`, which the test computes from the read-back
  volume and sky view; with nothing held, 0 pixels are marked and the image is byte-equal to
  Phase 4's, exact; a miss above the horizon is never marked; a ray that leaves the level's
  ball through its far limit with every entry on its way mirrored is not marked (the world's
  edge from altitude keeps today's image, exact). The walk is bounded: at most twice the
  window's edge in steps, asserted in the shader's CPU twin. Timed, interleaved with Phase 4's
  tip at Phase 1's pose, settled and from a pose 300 m up over the far limit: the scope `hit`
  at most the control's plus its spread (noisy). No setting: the term is on whenever the far
  field is.

### Phase 6: The tip's readings, the lines and the docs
- **Owner skill:** dev
- **What:** One batch at the tip against the bars under Budgets, on both adapters; `docs/nfr.md`
  section 7 and its readings file take the figures; `docs/consumer-guide.md` names `set_view`;
  the two backlog entries leave; Phase 1's rig stays behind `far-read` or goes.
- **Files touched:** `docs/nfr.md`, `docs/nfr/07-startup-and-build.md`, `docs/consumer-guide.md`,
  `docs/backlog.md`, `docs/plans/logs/0139.md`.
- **Done when:** the log holds the batch (machine, commit, load) with each bar met or named as
  missed; the gate tier is green under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`; `check-budgets.mjs`
  exits 0 with no cap raised.

### Phase 7: The owner's window
- **Owner skill:** human
- **What:** One run, ruins at Floor, starting at the owner's pose; then a fast flight down the
  canyon and a jump to a pose 2 km away. The new version only.
- **Files touched:** none; the stills go to `~/Work/svet-live-archive/owner-stills/plan-0139/`.
- **Done when:** the owner says the far slopes are whole from the first frame, that no column,
  cut face or dark hole showed at the start, in flight or after the jump, that the haze after
  the jump reads as distance and gives way without a pop that bothers, and that the fill no
  longer reads as a wait.

### Phase 8: The ruins' source answers by bound
- **Owner skill:** dev
- **What:** The ruins' streamed source answers `Uniform` for a clip chunk whose box, grown by
  the decoration's read and the tallest plant, lies wholly over or under the canyon's band:
  before its layers run, no column read, no plant listed. Today a chunk of sky pays for both
  (`DecoratedSource::coarse_chunk` asks `coarse_halo`, which has no bound).
- **Files touched:** `apps/ruins/src/vegetation.rs`, `apps/ruins/src/lib.rs`,
  `apps/ruins/tests/far_field.rs`, `apps/flythrough/src/run/far_fill.rs`,
  `docs/plans/logs/0139.md`.
- **Done when:** CPU, in `apps/ruins` (`a_bounded_clip_chunk_is_the_stacks`, about 4 s, a
  guess): for every clip chunk of two columns of each level's ball at Phase 1's pose, one
  through the canyon's floor and one over a structure, the answer and the cells equal the
  unbounded stack's, exact; a chunk the bound answers calls the inner source 0 times (a
  counting inner, exact); each column's highest and lowest chunk are answered by the bound.
  The rig's cost sample (`fill_cost`) counts "by bound" by the path that answered, not by a
  time line, and the log holds each ball's share by bound. Timed, the sample's CPU seconds
  for the three balls, interleaved with main, three pairs: at most 0.5 of the control's
  (noisy; a proposal: run 1's uniform answers are 70 to 88 % of a level's cost). If the bound
  answers under half of a ball's uniform chunks, the dev logs the share and stops: the cost
  is inside the band, and the architect amends.

### Phase 9: The quad pool merges its free ranges
- **Owner skill:** dev
- **What:** `QuadRanges` merges a released range with its free neighbours, and a request
  with no free range of its bin takes the smallest free range that holds it, the rest staying
  free. The pool's size, the bins' rounding and the bindings stay. No quad moves on the GPU.
- **Files touched:** `crates/svet-render/src/gpu_world/far.rs`,
  `apps/flythrough/src/run/far_fill.rs`, `docs/plans/logs/0139.md`.
- **Done when:** first the reading, on main, `fill,0,jump` at Floor: at each episode's end
  the refusals by cause (records, quads) and the free quads by bin. If the records refuse, or
  the free quads are under what the pending chunks need, the dev stops and the architect
  amends: the pool's size is the owner's. Then, in `svet-render`'s unit tests (under 1 s
  each): `a_released_pool_is_one_free_range` (a seeded spread of meshes filled to the first
  refusal, every range released in a seeded order: one free range of the pool's capacity,
  exact); `a_released_pool_serves_another_size` (filled with ranges of the smallest bin,
  all released, then meshes of 40 000 quads: exactly `capacity / range_quads(40 000)`
  served, rounded down, where main serves 0); no range handed out overlaps a live one, at
  every alloc of both runs (property); `the_quad_pool_fills_to_its_capacity_within_a_quarter`
  holds as written. At Floor, `fill,0,jump`: both jumps fill (0 clip chunks pending a level)
  and the jump back has 0 syncs stopped by the pool (a property; order-dependent, so noisy).

### Phase 10: A far hit with no sun cell reads its horizon
- **Owner skill:** dev
- **What:** Where no layer holds a computed cell, `lit_read` and `store_own_visibility` take
  the key's visibility from the horizon walk the cell's own pass would take, at the hit
  (`key_levels_tan`; a near cell both parts), times the face's cosine for `lit_read`. Never 1
  by default.
- **Files touched:** `crates/svet-render/src/shaders/sun_term.wgsl`, `key_horizon.wgsl`,
  `far_field.wgsl`, `crates/svet-render/src/gpu_world/readings.rs` (`debug::hold_sun_term`),
  `apps/flythrough/tests/gpu_far_field/sun.rs`, `apps/flythrough/src/run/far_fill.rs`,
  `docs/plans/logs/0139.md`.
- **Done when:** first the reading, on main at Phase 1's pose, a cold start and a jump: the
  far hit pixels with no computed cell at each line of the fill's timeline. If the count is
  over 0 once the fill and the sun term's queue are done, the dev stops: those cells are
  never computed, not late, and the architect amends. Then, in `gpu_far_field`,
  `a_far_hit_with_no_sun_cell_reads_its_horizon` (the wall rig of
  `a_far_wall_shadows_the_ground_at_the_camera`, the sun term's pass held by
  `debug::hold_sun_term` so no tile is computed; about 6 s on lavapipe, a guess): every far
  ground pixel the test's own horizon (the wall's top over the pixel's distance against the
  sun's elevation) puts under the wall by more than the disc's ramp has the record's lit
  field 0, exact (main reads the cosine there, so the test fails on main); every one in the
  open by more than the ramp has the field's value for the face's cosine, exact, the rig's
  elevation chosen off a rounding edge; with the pass released and settled the image is
  byte-equal to the one before this phase, exact. Timed, interleaved with the tip before it,
  settled at Phase 1's pose: the scope `hit` at most the control's plus its spread (noisy);
  while filling, the pixels that take the walk and `hit`'s milliseconds are logged, no bar.
  If the hit pass cannot bind what the walk reads, the dev stops and the architect amends.

## Data shapes

```rust
// illustrative
/// What the far field's fill order looks toward; `None` orders by level, ring and distance.
pub struct StreamView {
    pub forward: [i32; 3], // Q14, a unit vector
    pub cos_half: i32,     // Q14, the cone's half angle with a margin
}
impl Streamer { pub fn set_view(&mut self, view: Option<StreamView>); }

// ClipKey, smaller first:
// (coarsest level first, outside the view, fallback, d2, at)
```

A side quad needs no new bit: it is one whose face looks out of its chunk at cell 0 or 63 on
the face's axis, which the vertex stage reads from the quad's words.

## Budgets

All timed figures below are proposals, guesses until Phase 1; Phase 6 reads them in one batch
(ruins at the owner's pose and Plan 0033's forest fill run; RTX 3080 Laptop at Floor, RADV
RENOIR at Portable, both on the Ryzen 9 5900HS; `--profiler-dump`, the far row's counts).

| line | RTX | RENOIR |
|---|---|---|
| Coarsest level in view mirrored | at the first world frame | at the first world frame |
| The same after a jump of 2 km | 1 s | 2 s |
| Every level in view mirrored, after the first frame or a jump | 10 s | 20 s |
| Every level's ball mirrored (today 46 s and 95 s on the forest, over 60 s in the ruins) | 30 s | 60 s |
| A face beside an absent clip chunk, pixels at any frame of the fill | 0, exact | 0, exact |
| A dark under-sky pixel where a ray crosses an unmirrored coarsest chunk | 0, exact | 0, exact |
| A far hit with no computed sun cell that reads fully lit under a caster (Phase 10's rig) | 0, exact | 0, exact |
| Clip chunks pending after two jumps of 2 km at Floor, the quad pool at its size | 0 | 0 |
| The coarse path's CPU seconds for the three balls against main (Phase 8) | 0.5, noisy | 0.5, noisy |
| The first world frame against the far field off (today at most 1.25) | 1.5, noisy | 1.5, noisy |

Held, each read as a ratio to main in the same batch: `docs/nfr.md` section 2's streaming line
(`update + poll + sync` p50 with the far field in flight, expected to fall with `far mesh
beside` gone), the primary rays' line (the far raster's vertex work, not to rise past the
control's spread; Phase 5's walk runs only on misses under the horizon and is read in the scope
`hit`), the frame's wall p50 while filling. Memory: no new store; the quad pool and
the records keep their reservations (`docs/nfr.md` section 3 unmoved, read once).

Run 1 (RTX at Floor, the machine loaded and its CPU capped, so indicative) puts two lines out
of reach as written, and both wait for the owner (questions 1 and 2): "every level in view"
after a cold start, because the finer levels start after 56 707 near jobs, 60 s; and "every
level's ball" in the ruins, because those near jobs alone pass 30 s. The 10 s and 20 s
figures also need the near jobs split by tier (full, LOD-only), which run 1 did not print.

## Risks & open questions

- **Phase 1 may refute the reading.** If the upload, not the generation, is the wait, Phase 4's
  free entries and Phase 2's removal carry the gain and Phase 3 shrinks to the order; if the
  columns are not the sides, Phase 2 is rewritten. The architect amends before Phase 2 starts.
- **Determinism.** The view changes only arrival order. Phase 3's byte-equal test defends it;
  `svet-dst`'s streamed scenario runs with a seeded view.
- **Haze in place of a wall.** After a jump the coarsest level in view is absent for a time the
  plan bounds at a second; Phase 5 fills it with the haze. The swap from haze to the level is a
  change of image the owner judges in the window. If the hit record has no free bit for the
  mark, the dev stops and the architect amends.
- **The LOD-only tier waits longer** behind the coarsest level's jobs: `docs/nfr.md`'s "in view
  landed" line is read in Phase 6's batch against main.
- **The coarse path's cost is the source's, not the order's.** Run 1: about 545 CPU seconds
  for the three balls, no chunk answered by bound. Phase 8 removes the sky's and the deep
  rock's share; the chunks inside the band keep their 2 to 10 ms. If that share still holds
  the bars, the next step is one column read shared down a clip column, by amendment. More
  worker threads are not taken: the eight share the machine with the render and bake threads.
- **The pool after jumps.** Read as free ranges stranded in bins the new pose does not ask
  for (15.2 M live of 28.5 M taken, 6 011 chunks pending); a reading of the code, which
  Phase 9's first step confirms or refutes before anything is built.
- **The walk in the hit pass** costs a march a pixel while cells are missing. Phase 10 logs
  how many pixels and for how long; Phase 3's order shortens it.
- **Threading.** No new thread or lock; the view is copied under the queue's lock at `update`.
- **GPU.** The vertex stage reads a storage buffer the pass already binds; no new feature.

### Owner answers (2026-12-12, at approval)

1. **The start: (a).** The first frame waits for the coarsest level in view (Phase 4).
2. **After a jump: (b), not the recommendation.** Under the horizon, where no level is
   mirrored, the haze's colour at the far limit, a look term in the hit pass (Phase 5).
3. **The workers: (a).** Only the coarsest level goes ahead of the LOD ring; the finer levels
   stay after it, in view first. No alternation is built.
4. **The bars' figures: (a), not asked, taken on the recommendation.** They are proposals;
   Phase 1's readings replace any out of reach, by an amendment on the recommendation.

### Owner questions (2026-12-12, from Phase 1's run 1)

1. **The workers' order, again.** Run 1: no clip job starts until 56 707 near jobs are done,
   60 s. Under answer 3 the finer levels still wait that long, so "every level in view in
   10 s" cannot hold after a cold start or a jump.
   - **(a) recommended:** the clip chunks in view of every level, coarsest first, go ahead of
     the LOD-only ring; the clip chunks out of view stay after it. The bar stands. The LOD-only
     ring starts later by the in-view clip work (a guess: 5 to 10 s on the RTX's CPU before
     Phase 8, less after).
   - (b) answer 3 stands. The line becomes "every level in view at most 10 s (RTX) and 20 s
     (RENOIR) after the last near job", about 70 s after a cold start in the ruins today.
   - (c) a fixed share of the workers (one in four) takes clip jobs first while both queues
     hold work. Both fills slow a little; no line is certain.
2. **The whole ball's line in the ruins.** The near jobs alone take 60 s there (indicative),
   so 30 s and 60 s from a start are out of reach whatever this plan does to the far field.
   - **(a) recommended:** in the ruins the line is a ratio: from the first clip job to every
     level's ball mirrored, at most 0.33 of main's in the same batch (main: about 100 s). The
     30 s and 60 s stay for the forest, where today's 46 s and 95 s were read.
   - (b) keep 30 s and 60 s in the ruins and add the near tier's fill to this plan (a view
     order and a bound for the near queue): a larger plan, and the NOT-do list changes.
   - (c) drop the whole ball's line; only what is in view is a bar.

## What this plan does NOT do

- No fourth level and no haze over the settled far limit (the backlog's "The far field's end
  fades into the haze"; Plan 0035): Phase 5's term shows only where a chunk is not mirrored.
- No change to what a clip chunk holds, the ring rule, the levels' radii or the pool's size;
  no compaction of the pool, no more worker threads.
- No view order for the near tier's queue or the bake queue.
- No vegetation in the far field (Plan 0116 Phase 6, Plan 0137).

## What this removes

`mesh_beside`, `remesh_uniform`, `remesh_one`, `note_neighbors`, `REMESH_WAIT`,
`FarState::remesh` and `remesh_waited`, `FarStats::remeshed`, the scopes `far mesh beside` and
`far remesh`; the per-crossing re-key of the whole upload queue; the test
`no_stage_waits_for_the_far_field` as written; `docs/nfr.md`'s "holds no stage" line; the two
backlog entries named in the Context. Phase 1's rig stays only behind the feature `far-read`.
Phase 9: `QuadRanges`' free list a bin. Phase 10: the fully lit answer of `lit_read` and
`store_own_visibility` where no cell is computed. Phase 8 removes nothing: the stack's
unbounded path stays as what the bound is tested against.

**Knob growth:** none. No flag, no settings row, no `Lighting` or `AutoExposure` field; no cap in
`scripts/budgets.json` moves. Phase 5's haze has no switch. One public call
(`Streamer::set_view`) and one start-up stage.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-12 | architect, the owner's answers | 5 to 7 | Answer 2 (b): Phase 5, the haze where no level is mirrored, added; the readings and the window move to 6 and 7. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator | 8 | Run 1: no clip chunk is answered by bound; the ruins' source answers sky and deep rock before its layers run. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator | 9 | Run 1: after two jumps the pool's ranges sit at capacity with a fifth of them not live; freed ranges merge, the size stays. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator | 10 | A far hit with no computed sun cell read fully lit; it reads its own horizon walk. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator | 3, Budgets | The second ratio is logged until owner question 1; two lines wait for questions 1 and 2. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings go to
> `docs/plans/logs/0139.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The fill timed and the columns counted | dev | in progress: the rig and run 1 (RTX, Floor); High, RENOIR, the scopes and the settle run left ([log](logs/0139.md), resume notes) | wip, committed with this row |
| 2: No face beside an absent clip chunk | dev | not started | |
| 3: One order: coarsest first, in view first | dev | not started | |
| 4: The start holds for the coarsest level; free entries | dev | not started | |
| 5: The haze where no level is mirrored | dev | not started | |
| 6: The tip's readings, the lines and the docs | dev | not started | |
| 7: The owner's window | human | not started | |
| 8: The ruins' source answers by bound | dev | not started | |
| 9: The quad pool merges its free ranges | dev | not started | |
| 10: A far hit with no sun cell reads its horizon | dev | not started | |

### Notes

- Phase 1 deviations: the rig is a new file `apps/flythrough/src/run/far_fill.rs` (the `fill`
  arm of `--far-read`), wired in `run/far_read.rs` and `run/mod.rs`; the stop counters are
  `FarStats::stopped` in `crates/svet-render/src/gpu_world/far.rs`, not in `readings.rs`; the
  settle's uploads-a-step line is in `run/settle.rs` under `far-read`. `examples/settle.rs` is
  untouched.

### Close triggers

- **What shipped:**
- **Public API changed:**
- **Budget readings:**
- **Gate at the tip:**
- **Outstanding `human` phases:**

## Followups
