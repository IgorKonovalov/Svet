# 0139: Far field fills fast with a stable stand-in

> **Status:** done (2026-12-13): the coarsest level is the far ground from the first frame and fills in view first; no face beside an absent clip chunk; two RTX lines after a jump named missed
> **Created:** 2026-12-12
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0116 (proposed with this plan); ADR-0028, 0095, 0112
> **Runs:** beside the look track (Plans 0136, 0137); its window after 0136's. Closes by
> 2026-12-14 15:00, the lane's two days; Plan 0141 takes what does not fit.
> **Source:** the owner, window 0136, 2026-12-12; stills `run2-owner-8-half-cubes.png`,
> `run2-owner-9-hud.png`, `run2-owner-10-filled.png`, `run1-owner-1.png`, `run1-owner-3.png` under
> `~/Work/svet-live-archive/owner-stills/plan-0136/`.
> **Readings** go in `docs/plans/logs/0139.md`.

## TL;DR

In the ruins the far field takes over a minute to fill, and while it fills it shows giant
streaked columns and dark holes. This plan makes the coarsest clip level the stand-in: it is
generated and uploaded first, what the view holds before the rest, and a start holds the first
frame for it. No face is drawn beside a clip chunk that has not arrived, so the cut through the
rock never shows. The finer levels then fill in view first, and the uniform chunks stop being
meshed on the render thread. The haze where no level is mirrored after a jump (the owner's
answer 2) is Plan 0141's. Phase 1 measures before any mechanism is built: it times the fill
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
chunk of the coarsest level (built in Plan 0141). We
rejected a heightfield stand-in from the source (a second look that pops, no answer for
overhangs), meshing the uniform chunks on the workers (keeps the remesh), and keeping the order while hiding the gaps
under haze (keeps the minute).

## Architecture diagram

```mermaid
flowchart LR
    subgraph world[svet-world]
        V[view hint] --> K[ClipKey: level, in view, ring, distance]
        K --> W[workers: near full, coarsest clip in view, full, finer clip in view, LOD ring, clip out of view]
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

**Order of work:** 1, 2, 8, 3, 4, 6, 7. Phase 8 answers Phase 1's run 1 and keeps its
number. Phases 9 (the quad pool) and 10 (the sun cell) are Plan 0141's Phases 1 and 2, and
Phase 5 (the haze where no level is mirrored) is its Phase 5, first in its order: the lane
closes by 2026-12-14 15:00, and Phase 4 cannot land by Phase 5's cut (2026-12-13 19:00)
behind the GPU's turns. After Phase 4 the lane goes on to Phase 6. Phase 7 may run ahead of
Phase 6's batch, as soon as Phase 4 lands and the owner is at the desk.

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
  tests: a uniform solid chunk between two uniform solid neighbours has no draw, and gains its
  six quads when a neighbour becomes `Cells` or a uniform chunk of a translucent material
  (table entry `CLIP_UNIFORM_BIT | EMPTY_BIT | material`), and no uniform chunk is ever
  meshed: `FarStats::meshed` (the render thread's mesh calls) is 0 while only uniform chunks
  upload and rises by exactly 1, the `Cells` neighbour's own mesh, when it arrives; by 0 for
  the translucent one (exact). `FarStats::remeshed` is gone. The plateau test prints, no bar,
  the stone pixels with the half at y >= 0 held: a hit behind an absent chunk is Plan 0141 Phase 5's.
  Timed, interleaved with main at Phase 1's pose: the
  scope `mirror sync: far field` p50 while filling at most 0.8 of the control's (noisy; a
  proposal, amended if Phase 1's split gives `far mesh beside` under a fifth of it), and
  `far raster` no more than the control's plus its spread.

### Phase 3: One order: coarsest first, in view first
- **Owner skill:** dev
- **What:** `Streamer::set_view` takes an optional view cone. `ClipKey`: level (coarsest first),
  in view, fallback (finer levels only), distance. A worker takes full jobs inside the priority
  footprint (ADR-0104), the coarsest level's clip jobs in view, the other full jobs, the finer
  levels' in view, the LOD-only tier, then the clip jobs out of view. `order_key` takes the
  same terms.
- **Files touched:** `crates/svet-world/src/stream/clip.rs`, `stream/workers.rs`,
  `stream/residency.rs`, `stream/mod.rs`, `crates/svet-render/src/gpu_world/far.rs`,
  `apps/flythrough/src/run/far.rs`, `crates/svet-dst/` (the streamed scenario sets a view).
- **Done when:** CPU, under lockstep (`svet-world`, under 2 s each), a view and a footprint
  set, every pop of the first fill checked (property): no clip job while a full job inside the
  footprint is queued; no full job outside it while a coarsest-level clip job in view is
  queued; no finer-level clip job while any full job is queued, and none in view while a
  coarser one in view is queued; no LOD-only job while a clip job in view is queued; no clip
  job out of view while a LOD-only job is queued, and none while a coarser one out of view is
  queued. At the coarsest level, of two clip jobs in view the nearer is taken first whatever
  their fallback flags (property). With no footprint set, no clip job is taken while a full
  job is queued. With and without a view the world after the fill is byte-equal (the existing
  content hash); the incremental queue's oracle still agrees with a rebuild. A turn of the view
  re-keys only past a fixed angle step, and the scope `far upload: order` reads at most the
  control's p99 (noisy, interleaved). Timed at Phase 1's pose, interleaved with main, three
  pairs, a cold start and a jump: seconds to the coarsest level in view mirrored, and to every
  level in view mirrored, each at most 0.33 of the control's; seconds to the full tier whole
  at most 1.3 of the control's (noisy; proposals). The time to the last LOD-only chunk in view
  is logged against the control's, no bar.

### Phase 4: The start holds for the coarsest level; free entries
- **Owner skill:** dev
- **What:** A start-up stage waits for the coarsest level in view, generated and mirrored
  without a sync budget. Uniform air entries and undrawn uniform solid ones are written in
  runs outside the time budget. The HUD's far row adds the clip chunks in view still waiting.
- **Files touched:** `crates/svet-runtime/src/startup.rs`, `apps/flythrough/src/run/loading.rs`,
  `run/loading/pre_roll.rs`, `run/hud_feed.rs`, `hud/stats.rs`, `run/far_fill.rs` (the rig's
  line), `crates/svet-render/src/gpu_world/far.rs`, `crates/svet-render/tests/gpu_mirror_tiers.rs`,
  `crates/svet-world/src/stream/clip.rs`, `stream/mod.rs`, `crates/svet-dst/src/storm.rs`,
  `docs/flythrough.md`, `apps/flythrough/src/run/far.rs`, `tests/gpu_far_field/start.rs`.
- **Done when:** `a_start_shows_the_coarsest_level_in_view` (`gpu_far_field`, about 6 s on
  lavapipe, a guess): at the first world frame of a streamed start, 0 clip chunks of the
  coarsest level in the view cone are absent from the mirror, exact, and the frame holds 0
  pixels of sky under the rig's known skyline, exact, the full tier outside the start's near
  chunks not yet landed: there the coarsest level is the ground. `no_stage_waits_for_the_far_field` is
  rewritten to the new stage's order. A sync that writes 10 000 uniform air entries uploads
  the same count of `Cells` chunks as one that writes none (exact, the sync clock stubbed).
  Timed, interleaved with main: the time to the first world frame at most 1.5 of the control's
  on the forest and 2.5 on the ruins (noisy; owner answer 10), on the medians of three pairs. Logged with the ruins pair, no bar, each
  against main's: the column tiles written a fill (`FarStats::columns_written`), `far columns`
  p50 and p90 a sync, and the sun term's far writes and same-writes
  (`SunTermCauses::writes`, `writes_same`). Phase 2 read 1.7 to 1.9 times main's tiles.
  **Owed by Phase 3, here:** `the_mirror_uploads_what_the_events_view_holds_first`
  (`gpu_mirror_tiers`, about 2 s on lavapipe, a guess): two `Cells` clip chunks of the
  coarsest level pending, A nearer the focus and outside the cone of `StreamEvents::view`, B
  farther and inside it; a sync whose byte budget stops it after one upload mirrors B and
  not A, exact; the same events with no view mirror A, exact. It fails with
  `take_clip_events` not taking the view. `StreamView::turned`, `StreamView::STEP_COS` and
  `Streamer::view` are visible to their crate only (no caller outside it); the storm's
  `set_view` goes (it streams no clip level). Phase 3's unread bar, timed: `fill,0,fly`
  ended inside the flight, so the dump's 240 frames are the fill's, with focus crossings;
  three pairs against `flythrough-p1`, back to back in one hold; `far upload: order` p99 at
  most the control's p99 (noisy), its calls and longest call logged. Over it: logged and
  reported, no variant (lane rule 14).
  **To finish, after the first frame's miss on the ruins (the stage waited 3.4 to 11 s for
  the cone's 14 591 chunks):** `stream_view` takes the turn margin; the loading's three
  callers (the residency step, the pre-roll, the far ground) pass none, the frame loop and
  the HUD `VIEW_MARGIN_DEG`. The camera does not turn while loading, and the cone with no
  margin still holds the frame's corners. The wait set stays the stage's own cone, so the
  start test's two exact claims stand as written, its view built with no margin. CPU, in
  `run/far.rs` (under 1 s): at Phase 1's pose and three other facings, every clip chunk of
  the coarsest level's ball whose bounding sphere meets the frame is in `far_ground` under
  the cone with no margin (property). The stage's line at Phase 1's pose reads about 11 080
  chunks (the architect's replica of `holds_clip`, which gives the 14 591 read), logged.
  The first world frame sets the frame loop's cone: one key of the order again, its
  `far upload: order` call and the pending count logged, no bar. If the first world frame's
  camera is not the stage's, the dev stops. Then the first frame's pairs again, both
  sources, three back to back in one hold, against the bar as written. A miss on the ruins
  is logged and reported, no variant, and the phase lands with it named: its bar is owner
  question 10 (the log).

### Phase 6: The tip's readings, the lines and the docs
- **Owner skill:** dev
- **What:** One batch at the tip against the bars under Budgets, on both adapters; `docs/nfr.md`
  section 7 and its readings file take the figures; `docs/consumer-guide.md` names `set_view`
  and what no view costs; the backlog entries leave; Phase 1's rig stays behind `far-read`
  (Plan 0141 reads with it).
- **Files touched:** `docs/nfr.md`, `docs/nfr/07-startup-and-build.md`, `docs/consumer-guide.md`,
  `docs/backlog.md`, `docs/plans/logs/0139.md`.
- **Done when:** the log holds the batch (machine, commit, load) with each bar met or named as
  missed; the gate tier is green under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`; `check-budgets.mjs`
  exits 0 with no cap raised. `test-times.mjs` on that gate's log, read quiet: a test of this
  plan over the soak line takes its mark, and Phase 2's plateau test, the gate's only pixel
  test of the side collapse, takes `#[ignore = "sole: the far raster's side collapse"]`, not
  the soak mark. The batch gives `far columns`' share of `mirror sync: far field` while
  filling and Phase 4's tile counts; if `far columns` is that scope's largest child, the dev
  adds a backlog entry (one tile write a column a sync's arrivals), no fix here. A ratio
  line is three pairs back to back in one hold, each run's load logged; the log gives each
  pair's ratio and the ratio of the three's medians (owner question 7 picks which one the
  full tier's line is judged on). The ruins' whole ball is logged both from the first clip
  job and from the process's start (owner question 8). The lines after a jump are read on
  the jump away only: the ball after two jumps is Plan 0141's. `docs/consumer-guide.md`
  says that a streamer with no view takes every clip chunk as in view, so the full tier
  waits for the coarsest level's whole ball. The backlog's "far upload queue's rebuild"
  entry leaves only if Phase 4 read `far upload: order` at most the control's; else it
  stays, naming the view's step beside the focus crossing.

### Phase 7: The owner's window
- **Owner skill:** human
- **What:** One run, ruins at Floor, starting at the owner's pose; then a fast flight down the
  canyon and a jump to a pose 2 km away. The new version only.
- **Files touched:** none; the stills go to `~/Work/svet-live-archive/owner-stills/plan-0139/`.
- **Done when:** the owner says the far slopes are whole from the first frame, that no column,
  cut face or dark hole showed at the start, in flight or after the jump, that the coarsest
  level standing as the ground past the nearest chunks, until the full tier lands, reads as
  a stand-in and not a defect, and that the fill no longer reads as a wait. The brief names
  what this window does not hold, Plan 0141's: level 1 short out of view after a second jump
  (the pool), a far slope lit before its sun cell is computed, the dark under-sky where no
  level is mirrored for the seconds after the jump (the haze), and, at the start, a turn
  inside the first second: the cone's margin arrives after the first frame. It also gives
  the two waits after a jump as Phase 6 read them on the RTX (the coarsest level in view
  about 3 to 5 s, every level in view 26 to 41 s), so the owner judges the wait knowing it.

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
  time line, and the log holds each ball's share by bound, and each level's CPU seconds for
  its clip chunks in view at Phase 1's pose with and without the bound (no bar: the jump's
  line and the first frame's ratio rest on the coarsest level's figure, which the dev reports
  with the phase). Timed, the sample's CPU seconds
  for the three balls, interleaved with main, three pairs: at most 0.5 of the control's
  (noisy; a proposal: run 1's uniform answers are 70 to 88 % of a level's cost). If the bound
  answers under half of a ball's uniform chunks, the dev logs the share and stops: the cost
  is inside the band, and the architect amends.

## Data shapes

```rust
// illustrative
/// What the far field's fill order looks toward; `None` orders by level, ring and distance,
/// every chunk in view. The mirror reads the keyed view from `StreamEvents::view`.
pub struct StreamView {
    pub forward: [i32; 3], // Q14, a unit vector
    pub cos_half: i32,     // Q14, the cone's half angle with a margin
}
impl Streamer { pub fn set_view(&mut self, view: Option<StreamView>); }

// ClipKey, smaller first:
// (outside the view, levels under the coarsest, fallback, d2, at)
// the view ahead of the level: a finer chunk in view goes before a coarser one out of it
// fallback is false for every chunk of the coarsest level: there it is the ground
// no view set: every clip chunk counts as in view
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
| The same after a jump of 2 km | 3 s | 6 s |
| Every level in view mirrored, after the first frame or a jump | 25 s | 50 s |
| The full tier whole, after the first frame or a jump, against main in the same batch | 1.3, noisy | 1.3, noisy |
| Every level's ball mirrored, the forest (today 46 s and 95 s) | 30 s | 60 s |
| The same in the ruins, from the process's start, against main in the same batch (answer 8) | 0.6, noisy | 0.6, noisy |
| A face beside an absent clip chunk, pixels at any frame of the fill | 0, exact | 0, exact |
| The coarse path's CPU seconds for the three balls against main (Phase 8) | 0.5, noisy | 0.5, noisy |
| The first world frame against main in the same batch, on the medians of three pairs (answer 10) | 1.5, the ruins 2.5, noisy | 1.5, the ruins 2.5, noisy |

The lines "a far hit with no computed sun cell", "clip chunks pending after two jumps", "a
dark under-sky pixel where a ray crosses an unmirrored coarsest chunk" and "a far hit shown
behind an unmirrored coarsest chunk" are Plan 0141's.

Held, each read as a ratio to main in the same batch: `docs/nfr.md` section 2's streaming line
(`update + poll + sync` p50 with the far field in flight, expected to fall with `far mesh
beside` gone), the primary rays' line (the far raster's vertex work, not to rise past the
control's spread), the frame's wall p50 while filling. Memory: no new store; the quad pool and
the records keep their reservations (`docs/nfr.md` section 3 unmoved, read once).

Run 1 put two lines out of reach as first written; the owner's answers 5 and 6 settled them.
Run 3 (RTX at Floor, loaded and capped at its start, so indicative) then split the near jobs:
the full tier alone ends 13.5 s after the first frame and 14.5 to 18.2 s after a jump, and
the clip chunks in view cost 96.6 CPU seconds by the sample, 50.2 of them the coarsest
level's. So, **for the owner's digest, moved on the recommendation (orchestrator,
2026-12-12)**:

- **The order (Phase 3).** The coarsest level's clip jobs in view go ahead of the full jobs
  outside the priority footprint. The finer levels' stay behind the whole full tier: a
  level 1 chunk mirrored over a full chunk not landed draws nothing there.
- **"The same after a jump of 2 km": 1 s to 3 s (RTX), 2 s to 6 s (RENOIR).** Looser. The
  footprint's full jobs are about 1 s; the coarsest level in view is 6.3 s on eight workers
  before Phase 8 and a guess of 1 to 3.5 s after it. The haze that covers the wait is Plan 0141 Phase 5's.
- **"Every level in view mirrored": 10 s to 25 s (RTX), 20 s to 50 s (RENOIR).** Looser. The
  finer levels cannot go ahead of the full tier, whose 13.5 to 18.2 s this plan does not
  touch; the coarsest level stands in meanwhile. Main reads 145 to 149 s after the first frame and
  not in 300 s after a jump (the log, Phase 1's closing table).
- **New: the full tier whole, at most 1.3 of main's.** It lands later by the coarsest level
  in view.
- **Moved on the ruins by owner answer 10:** the first world frame's 1.5 becomes 2.5 there
  (Phase 4's pairs read 2.56 before the margin trim; the forest 1.14 keeps 1.5).

A view order for the full tier's queue would bring the 25 s back toward 10 s; it is outside
this plan (see below) and the owner's to ask for.

**The first frame's row is against main** (taken on the recommendation, orchestrator,
2026-12-13). It said "against the far field off (today at most 1.25)", the form of Plan
0033's line that this plan removes; Phase 4's done-when, question 10 and its answer all say
"of main's", and the 2.5 was set on a reading against main (2.56). Phase 6 logs both forms.

**Phase 6's RTX batch read two lines over, both after a jump; no bar is moved** (the log,
"Amendment of 2026-12-13 (architect), fourth"). The coarsest level in view: 2.90 s quiet,
3.28 and 4.87 loaded, against 3. Every level in view: 26.2 s quiet, 35.4 and 41.0 loaded,
against 25. Both are the workers' serial order times the source's speed, with no headroom in
the bar; the load is on top. Neither is Plan 0141's. They are owner questions 11 and 12.

No line for the column tiles (Phase 2 read 1.7 to 1.9 times main's writes a fill): their CPU
cost sits inside `mirror sync: far field`, 0.13 to 0.16 of main's with them, and the
streaming line above holds it; Phases 4 and 6 log the count and the sun term's writes. No
line for `far raster`'s absolute cost (14.11 ms of the RENOIR's 29.15 ms march at Portable,
run 5): this plan holds it as a ratio to main; the cost is the backlog's.

## Risks & open questions

- **Phase 1 may refute the reading.** If the upload, not the generation, is the wait, Phase 4's
  free entries and Phase 2's removal carry the gain and Phase 3 shrinks to the order; if the
  columns are not the sides, Phase 2 is rewritten. The architect amends before Phase 2 starts.
- **Determinism.** The view changes only arrival order. Phase 3's byte-equal test defends it
  (seven workers, the view turned between steps).
- **No haze here.** After a jump the coarsest level in view is absent for up to three
  seconds on the RTX, and a pixel under the horizon there reads the dark under-sky until
  Plan 0141 Phase 5.
- **The start's wait is the source's cost.** The stage is as long as the coarse path takes
  for the cone's chunks, then their meshes on the render thread: on the ruins over the
  first frame's bar (owner question 10). A cheaper coarse path or upload is a later plan's.
- **The LOD-only tier waits longer** behind every level's clip jobs in view (a guess: 5 to
  10 s on the RTX's CPU before Phase 8, less after): `docs/nfr.md`'s "in view landed" line is
  read in Phase 6's batch against main.
- **The coarse path's cost is the source's, not the order's.** Run 1: about 545 CPU seconds
  for the three balls, no chunk answered by bound. Phase 8 removes the sky's and the deep
  rock's share; the chunks inside the band keep their 2 to 10 ms. If that share still holds
  the bars, the next step is one column read shared down a clip column, by amendment. More
  worker threads are not taken: the eight share the machine with the render and bake threads.
- **The pool after jumps and the far hit with no sun cell** are Plan 0141's, with their
  risks. Until it lands, level 1 stays short out of view after a second jump.
- **A turn re-keys the upload queue.** `far upload: order` rebuilds the pending set's order
  at each focus crossing, as on main, and now at each 8 degree step of the view: about
  1.7 ms at 9 000 pending (Phase 3's closing spin), unread at a fill's 100 000. Phase 4's
  free entries take the uniform chunks out of the set, and its pair reads the scope.
- **Two bars the owner set on 2026-12-13** (answers 7 and 8): the full tier's 1.3 on the
  medians of three pairs, the ruins' whole ball from the process's start at 0.6.
- **Threading.** No new thread or lock; the view is copied under the queue's lock at `update`.
- **GPU.** The vertex stage reads a storage buffer the pass already binds; no new feature.

### Owner answers (2026-12-12, at approval)

1. **The start: (a).** The first frame waits for the coarsest level in view (Phase 4).
2. **After a jump: (b), not the recommendation.** Under the horizon, where no level is
   mirrored, the haze's colour at the far limit, a look term in the hit pass (Phase 5).
3. **The workers: (a), replaced by answer 5.** Only the coarsest level went ahead of the LOD
   ring.
4. **The bars' figures: (a), not asked, taken on the recommendation.** They are proposals;
   Phase 1's readings replace any out of reach, by an amendment on the recommendation.

### Owner answers (2026-12-12, after Phase 1's run 1)

5. **The workers' order: (a), in place of answer 3.** The clip chunks in view of every level,
   coarsest first, go ahead of the LOD-only ring; the clip chunks out of view stay after it.
   "Every level in view" keeps its 10 s and 20 s (Phase 3).
6. **The whole ball's line in the ruins: (a).** A ratio: from the first clip job to every
   level's ball mirrored, at most 0.33 of main's in the same batch. The 30 s and 60 s stay
   for the forest.

### Owner answers (2026-12-13, after Phase 3)

7. **The full tier's 1.3: (a).** Judged on the ratio of the medians of three pairs taken back
   to back in one hold; Phase 3's 1.23 meets it, and Phase 6 reads it the same way.
8. **The ruins' whole ball: (a), replacing answer 6.** Counted from the process's start, at
   most 0.6 of main's in the same batch (noisy). The 30 s and 60 s stay for the forest.
9. **Plan 0141 approved** as this batch's remainder; it starts when this plan closes.
10. **The ruins' first world frame: (a).** At most 2.5 of main's on the medians of three pairs
    (the wait is a loading stage, stable image first); the forest keeps 1.5.

### Owner questions (2026-12-13, after Phase 6's RTX batch)

11. **The coarsest level in view after a jump, 3 s on the RTX (read 2.90, 3.28, 4.87).**
    (a), recommended: the bar stays and the close names the line missed; the backlog takes
    what would give it headroom (the order narrowed to the frame after a jump, or a cheaper
    coarse path). (b) 4 s on the medians of three: looser. (c) A phase here: the cone with no
    turn margin until the coarsest level in view lands (a guess: 2.3 s quiet); a turn in
    those seconds then shows ground the order left behind, and the lane closes on 12-14.
12. **Every level in view after a jump, 25 s on the RTX (read 26.2, 35.4, 41.0).** (a),
    recommended: the bar stays, met after the first frame (18.8 s) and named missed after a
    jump at the close; the backlog takes the view order for the full tier's queue, a plan
    after 0141. (b) After a jump, 30 s on a quiet reading or the full tier's own time plus
    8 s: looser. (c) The view order for the full tier here: a mechanism phase in
    `svet-world`, past the lane's two days.

Answered by the owner, 2026-12-13: 11 (a) and 12 (a). Both bars stay; the close names both
lines missed after a jump on the RTX; the backlog takes "The far land after a jump: an order
narrowed to the frame" and "The full tier's queue in view order".

## What this plan does NOT do

- No haze: none over the settled far limit (the backlog's "The far field's end fades into
  the haze"; Plan 0035), none where a chunk is not mirrored (Plan 0141 Phase 5). No fourth
  level.
- No change to what a clip chunk holds, the ring rule, the levels' radii or the pool's size;
  no compaction of the pool, no more worker threads.
- No view order for the near tier's queue or the bake queue.
- No vegetation in the far field (Plan 0116 Phase 6, Plan 0137).

## What this removes

`mesh_beside`, `remesh_uniform`, `remesh_one`, `note_neighbors`, `REMESH_WAIT`,
`FarState::remesh` and `remesh_waited`, `FarStats::remeshed`, the scopes `far mesh beside` and
`far remesh`; the uniform chunks' share of the upload queue's re-key (Phase 4's free entries;
the re-key itself stays); the test
`no_stage_waits_for_the_far_field` as written; `docs/nfr.md`'s "holds no stage" line; the two
backlog entries named in the Context. Phase 1's rig stays only behind the feature `far-read`.
Phase 8 removes nothing: the stack's
unbounded path stays as what the bound is tested against.

**Knob growth:** none. No flag, no settings row, no `Lighting` or `AutoExposure` field; no cap in
`scripts/budgets.json` moves. Public: `Streamer::set_view`,
`StreamView` (`new`, `holds_clip`), the field `StreamEvents::view`; one start-up stage.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-12 | architect, the owner's answers | 5 to 7 | Answer 2 (b): Phase 5, the haze where no level is mirrored, added; the readings and the window move to 6 and 7. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator | 8 | Run 1: no clip chunk is answered by bound; the ruins' source answers sky and deep rock before its layers run. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator | 9 | Run 1: after two jumps the pool's ranges sit at capacity with a fifth of them not live; freed ranges merge, the size stays. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator | 10 | A far hit with no computed sun cell read fully lit; it reads its own horizon walk. |
| 2026-12-13 | orchestrator, the owner's answers 7 to 9 | 3, 6, Budgets | The full tier's 1.3 is judged on the medians of three pairs (Phase 3 met at 1.23); the ruins' whole ball counts from the process's start at most 0.6 of main's; Plan 0141 approved. |
| 2026-12-12 | architect, the owner's answers | 3, Budgets | Answers 5 and 6: the clip chunks in view of every level go ahead of the LOD-only ring; the ruins' whole ball is a ratio of 0.33 against main. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator; **looser bars, for the digest** | 3, 4, 7, 8, Budgets | Run 3: the coarsest level in view goes ahead of the full tier outside the footprint, nearest first; the jump's line 1 s to 3 s (RENOIR 2 s to 6 s), every level in view 10 s to 25 s (20 s to 50 s); new line, the full tier whole at most 1.3 of main's. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator, 2026-12-12 | 2 | The translucent uniform entry (`CLIP_UNIFORM_BIT` with `EMPTY_BIT`) and `FarStats::meshed` accepted; the done-when restated on them. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator, 2026-12-12 | 5, Budgets | Phase 2's limit: a far hit behind an unmirrored chunk of the coarsest level is dropped and reads as the haze; Phase 5 owns it, with its test. |
| 2026-12-13 | architect, taken on the recommendation, orchestrator, 2026-12-13 | 5 | The hit test's rig holds the two clip columns nearest the eye (the half at y >= 0 reads 0 stone pixels), asserts its case is on screen and is run on the tree before the phase; Phase 2's two printed holds leave. No bar moved. |
| 2026-12-13 | architect, taken on the recommendation, orchestrator, 2026-12-13 | 4, 6, Budgets | Readings, no bar: the column tiles written and the sun term's writes (Phase 4), `far columns`' share and the plan's tests against the soak line, quiet (Phase 6). No soak mark on Phase 2's test from a capped, loaded reading. |
| 2026-12-13 | architect, the owner's two-day rule | 9, 10, 6, 7, Budgets | The lane closes by 2026-12-14 15:00: Phases 9 and 10 move to Plan 0141 (draft) with their two Budgets lines; Phase 5 starts only if Phase 4 lands by 2026-12-13 19:00. |
| 2026-12-13 | architect, taken on the recommendation, orchestrator, 2026-12-13 | 4, 6, Data shapes | Phase 3's eight items: the key's order and `StreamEvents::view` accepted; Phase 4 takes the mirror's view test, the trims and the unread `far upload: order` pair; Phase 6 logs both forms of two ratio lines. No bar moved; questions 7 and 8 are the owner's. |
| 2026-12-13 | architect, taken on the recommendation, orchestrator, 2026-12-13 | 4 | The first frame's miss on the ruins: the loading's cone takes no turn margin (about 11 080 chunks waited for, not 14 591), the pairs are read again; no bar moved, no scope. The bar is owner question 10. |
| 2026-12-13 | architect, the plan's cut for Phase 5 | 5, 7, Budgets | Phase 4 cannot land by 19:00 behind the GPU's turns: Phase 5 moves whole to Plan 0141 (its Phase 5, first in its order) with its two Budgets lines; the window's haze clause leaves. |
| 2026-12-13 | architect, taken on the recommendation, orchestrator, 2026-12-13 | 7, Budgets | Phase 6's RTX batch, one code reading: the first frame's row is worded against main, as answer 10 (a wording fix, the bar as answered). The two lines missed after a jump keep their bars and are owner questions 11 and 12; neither is Plan 0141's. The window's brief names both waits. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings go to
> `docs/plans/logs/0139.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The fill timed and the columns counted | dev | done: the rig; runs 1 to 5 (RTX at Floor and High, RENOIR at Portable, a cold start and two jumps each) and the headless settle. The wait is the workers' order and the coarse path's cost, the columns are the sides ([log](../logs/0139.md), "What Phase 1 says") | 7bf8a72d (wip), 6a9242bf (the rig), the readings with this row |
| 2: No face beside an absent clip chunk | dev | done: the vertex stage collapses a side beside an absent or uniform solid chunk, a uniform solid chunk draws six fixed quads, the remesh is gone. The plateau test reads 3250 stone pixels on the tree before and 0 after; `mirror sync: far field` 0.16 and 0.13 of the control's; `far raster` inside the control's spread. For the architect: the half at y >= 0 prints 0 stone pixels, not over 0; the near two fifths at x < 640 prints 2878; the plateau test reads 16.9 and 18.9 s on lavapipe, capped ([log](../logs/0139.md), Phase 2) | 5f809f19 (wip), 6fd33874 (wip), 5912cf71 (the GPU binaries' run) |
| 3: One order: coarsest first, in view first | dev | done, with two done-whens not met as written: the workers take the six classes in order (`Queue::take`), `Streamer::set_view` takes the cone, the mirror keys its uploads on the streamer's keyed view (`StreamEvents::view`). RTX at Floor, uncapped, six pairs against main under the rig: the coarsest level in view mirrored 1.9 to 4.1 s after a first frame or a jump (main 117 to 176 s cold, not in 300 s after a jump), every level in view 18.9 to 36.9 s (0.14 to 0.24 of main's cold), the ball 60 to 102 s against 119 to 180 s. **The full tier whole reads 0.84 to 1.75 of main's cold and 1.08 to 2.17 after a jump: over 1.3 in two of six cold pairs and in one pair's jumps (that pair at load 10 against 4).** **`far upload: order` against the control's p99 is not read: the dump holds a run's last 240 frames.** For the architect: the view reaches the mirror as a `StreamEvents` field, not a second call; with no view every clip job is in view ([log](../logs/0139.md), Phase 3) | eb41d4ef (wip), the readings with this row |
| 4: The start holds for the coarsest level; free entries | dev | done: the stage `streaming the far ground` waits for the coarsest level's clip chunks in the loading's cone (no turn margin: 11 079 at the pose), generated and mirrored with no sync budget; uniform chunks that draw nothing are written free of the queue and the budget; the HUD's far row names the clip chunks in view still waiting. The start test reads 0 absent and 0 sky pixels under the skyline. First frame, medians of three pairs against `flythrough-p1` (RTX at Floor, capped at 3301 MHz): ruins 1.99 (bar 2.5), forest 1.10 (bar 1.5). `far upload: order` in flight: the longest call 0.022 to 0.034 ms against the control's 0.033 in the one window of three that holds it; pending at the leave 39 to 464 against 43 540 to 49 269. A fill writes 1.88 times the control's column tiles ([log](../logs/0139.md), "Phase 4") | ffa9b21a and f3668086 (wip, the code), 260d0f26 (wip, the first readings), the readings and two moved assertions with this row |
| 5 | dev | moved to Plan 0141 (its Phase 5), not started here | |
| 6: The tip's readings, the lines and the docs | dev | done, with two lines named missed on the RTX (owner answers 11 and 12: the bars stay). One batch at f3668086's code against `flythrough-p1` (main before Plans 0136 and 0140), RTX at Floor and RADV RENOIR at Portable, loaded, the cap on in part of the RTX's first two holds. Met on both adapters: the coarsest level in view at the first world frame (0.00 s in 6 of 6 runs each); every level in view after the first frame 18.8 s and 9.4 s (25, 50); the full tier whole on the medians, cold 0.82 and 0.88, after a jump 1.24 and 1.24 (1.3); the forest's ball 11.2 s and 4.6 s (30, 60); the ruins' ball from the process's start 0.50 and 0.57 (0.6); the coarse path 0.23 and 0.35 (0.5); the first frame against main, forest 1.07 and 0.97 (1.5), ruins 1.96 and 1.91 (2.5). **Missed after a jump on the RTX: the coarsest level in view 4.87, 3.28, 2.90 s (3); every level in view 35.44, 41.04, 26.24 s (25).** The RENOIR's read 3.34, 2.95, 3.42 s (6) and 12.89, 12.96, 13.62 s (50): met. `far columns` is 0.40 to 0.44 of `mirror sync: far field` while filling, its largest self cost: the backlog has the entry. Gate tier on lavapipe: 2065 passed, 323 skipped; none of the plan's tests over the soak line (the plateau test 9.1 s loaded), so no mark; `check-budgets.mjs` exits 0, no cap raised. `docs/nfr.md` section 7 and its readings file, `docs/consumer-guide.md` (`set_view`) and the backlog carry the rest ([log](../logs/0139.md), "Phase 6") | 872727cd and d2491224 (wip, the RTX batch and the docs), 4ad04e84 (the amendment), the RENOIR's jumps and the gate with this row |
| 7: The owner's window | human | done, window 0139a (2026-12-13, ruins at Floor, RTX, the tip 12096462): (a) the first frame's far slopes whole, yes; (c) after the 2 km jump the coarse stand-in reads as acceptable, "a bit of cubes is seen far away ... acceptable if not an easy fix" (`0139a-far-cubes.png`; the backlog's "Mid-distance far cells read as cubes"); (d) the fast flight ok. Seen besides: on the jump back the far slopes cast no shadow for a few seconds while loading, Plan 0141's sun cell (named in its context). Stills under `~/Work/svet-live-archive/owner-stills/plan-0139/` | close review |
| 8: The ruins' source answers by bound | dev | done: `ruins::Bounded` answers a clip chunk of sky or deep rock before the stack runs; 262 chunks of six columns equal the stack's, the stack never asked for a bounded one. The three balls' sample 0.248 of the control's in each of three pairs (166 against 669 CPU s, RTX at Floor, capped at 3301 MHz); by bound 77.7, 90.0 and 95.3 % of a ball's uniform chunks; the coarsest level in view 14.6 CPU s against 57.5. For the architect: the test does not bite on the air margin or the reads' growth ([log](../logs/0139.md), Phase 8) | bebd11d0 (wip), the readings with this row |
| 9, 10 | dev | moved to Plan 0141 (Phases 1 and 2), not started here | |

### Notes

- Phase 1 deviations: the rig is a new file `apps/flythrough/src/run/far_fill.rs` (the `fill`
  arm of `--far-read`), wired in `run/far_read.rs` and `run/mod.rs`; the stop counters are
  `FarStats::stopped` in `crates/svet-render/src/gpu_world/far.rs`, not in `readings.rs`; the
  settle's uploads-a-step line is in `run/settle.rs` under `far-read`. `examples/settle.rs` is
  untouched. The rig has an arm the plan does not name, `fill,FROM,fly` (the
  owner's flight to the pose, 6a9242bf).
- Phase 2 deviations, accepted by the architect (2026-12-12): a uniform chunk of a
  translucent material writes `CLIP_UNIFORM_BIT | EMPTY_BIT | material`, no new bit, since
  the vertex stage does not bind the material table; the mesh-call count is
  `FarStats::meshed`. Its limit (a hit behind an absent chunk, from inside the rock) is
  Phase 5's, by amendment.
- Phase 2 deviations at its commit: the test is `a_held_back_neighbor_shows_no_side` (the
  spelling gate takes `neighbor` in an identifier); `far.rs`'s unit tests moved to
  `gpu_world/far/tests.rs` (the file-size gate: 1223 lines over 1200); the `FarStats`
  claims are in `crates/svet-render/tests/gpu_mirror_tiers.rs`, not unit tests (they need a
  mirror); also touched, for the removed stats and scopes and the vertex stage's bindings:
  `frame/far_field.rs`, `far_field.wgsl` (a comment), `apps/flythrough/src/profiler/names.rs`,
  `run/far_fill.rs`, `run/settle.rs`. The plateau test prints a second hold, the two columns
  of clip chunks nearest the eye.
- Phase 2's GPU binaries ran on bebd11d0, Phase 8's code committed over Phase 2's tree while
  the run waited for the perf lock, not on 6fd33874 alone.
- Phase 8 deviations (bebd11d0): `ruins::Vegetated` is now `Bounded<Stack>`, a struct over
  the stack, with `Bounded::new`, `stack()` and `bound()` public and `Stack` the old alias;
  `apps/ruins/tests/vegetation.rs` reads the planted source through `stack()` (two lines,
  outside the phase's files). The rig's sample adds a line a level for the chunks in view
  and times each chunk with and without the bound. The timed control is Phase 2's binary
  (5f809f19), whose source is main's. Every timed run was capped at 3301 MHz.
- Phase 8, a done-when the test meets only in part: weakened in the working tree, the bound's
  air margin and its growth by the reads do not fail `a_bounded_clip_chunk_is_the_stacks` at
  its two columns; the stone test's terms do.
- Phase 2, the architect's rulings (2026-12-13, on the recommendation): the plateau test
  takes no soak mark on a reading at a capped clock and load 9 (18.9 s; the line is read
  quiet). Phase 5 cuts its two printed holds and Phase 6's gate log decides, with the `sole`
  mark if it is over. Phase 5's rig holds the near two columns, not the half at y >= 0. The
  column tiles' rise has no bar: Phases 4 and 6 log it.

- Phase 3 deviations (eb41d4ef). The key's fields are (outside the view, level, fallback,
  distance), the view ahead of the level, not the Data shapes' (level, outside the view, ...):
  the done-when's "no clip job out of view while a LOD-only job is queued" and "none in
  view while a coarser one in view is queued" need it; the mirror's `order_key` has the same
  fields. `StreamView` has private fields, `StreamView::new` and a set-back it computes once
  (no division a key); `Streamer::view` reads the keyed view. Public surface past the plan's
  "one public call": `StreamEvents::view` (how the mirror gets the view: a
  `GpuWorld::set_far_view` passed `svet-render`'s pinned count of `GpuWorld` pub fns, 57, and
  was not added), `StreamView::{new, turned, holds_clip, STEP_COS}`, `Streamer::view`. With no
  view set every clip job counts as in view, so a caller that sets none gets every level
  ahead of the LOD-only tier. `svet-dst`'s storm sets a seeded view, which moves nothing
  there: its streamer has no clip level. Files outside the phase's list:
  `apps/flythrough/src/run/frame.rs`, `run/loading.rs`, `run/loading/pre_roll.rs` (the view
  set before each update), `run/far_fill.rs` (the rig's two near readings),
  `crates/svet-render/src/gpu_world/far/tests.rs`, `crates/svet-world/tests/clip_stream.rs`.
  The existing test `jobs_order_full_then_ring_then_fallback` is rewritten to the new order
  as `jobs_order_full_then_coarsest_then_ring_then_fallback` (its pose and `r_clip` moved so
  each level holds a chunk inside its switch). No test holds the mirror's read of
  `StreamEvents::view`; `order_key` has a unit test.
- Phase 3, done-whens not met as written: the full tier whole at most 1.3 of the control's
  (noisy) is over in two of six cold pairs and in pair 4's jumps; the scope `far upload:
  order` against the control's p99 is not read (the profiler dump holds the last 240
  frames of a run, the rig's closing spin). The timed control is `flythrough-p1` (6a9242bf,
  main's far field under the rig), so the ratios hold Phases 2 and 8 as well as the order.
  Pair 1 is void: the CPU cap lifted during its control run. Pair 1's hold was 27 minutes,
  over lane rule 6's 20; the later runs took a hold each.
- Phase 3, the architect's rulings (2026-12-13; the log's amendment of that date). The full
  tier's line: no mechanism past the one the plan priced (the coarsest level in view ahead
  of the full jobs outside the footprint); the bar's form is owner question 7. `far upload:
  order` is read in Phase 4. Accepted: the key's order, `StreamEvents::view`, no view as all
  in view, the rewritten order test, the files outside the list. Owed, Phase 4's: the
  mirror's view test, three items narrowed to the crate, the storm's inert view removed.
  `stream/mod.rs` and `run/frame.rs` sit at the file cap: a phase that grows one splits it
  first, in a move-only commit; no cap moves.

### Close triggers

- **What shipped:** feature. The far field fills in one order on both sides (in view first,
  the coarsest level first, ahead of the full tier outside the footprint); a start waits for
  the coarsest level in view (`streaming the far ground`); the raster draws no side beside an
  absent or uniform solid clip chunk; a uniform chunk is never meshed and one that draws
  nothing is written free of the sync's budgets; the ruins' source answers sky and deep rock
  by bound. The uniform chunks' remesh and `mesh_beside` left.
- **Public API changed:** added `svet_world::stream::StreamView` (`new`, `holds_clip`),
  `Streamer::set_view`, `StreamEvents::view`; `svet_runtime::startup::Stages::{new, list}`
  take a fourth flag and `Startup::Far` is a stage; `FarStats::{free, meshed, stopped}` added
  and `FarStats::remeshed` removed (`svet_render::debug`); `ruins::Bounded`. No flag, no
  settings row; `--far-read fill` is behind the feature `far-read`.
- **Budget readings:** `docs/nfr.md` section 7 and `docs/nfr/07-startup-and-build.md`, "The
  far field's start and fill"; the log's Phase 6. Missed on the RTX after a jump of 2 km: the
  coarsest level in view (3.28 s median, line 3 s) and every level in view (35.4 s, line 25
  s), the bars kept by the owner's answers 11 (a) and 12 (a), each with its backlog entry.
- **Gate at the tip:** the close review's run on the merge with main (4a809d48), lavapipe
  required, the shared perf lock, load 6.3 to 4.2: 2069 passed, 313 skipped, in 1446 s; the
  sole pass since main 6 passed.
- **Outstanding `human` phases:** none.

## Followups

- `docs/backlog.md`: "The far land after a jump: an order narrowed to the frame" (answer 11),
  "The full tier's queue in view order" (answer 12), "Mid-distance far cells read as cubes on
  the plateau after the fill" (window 0139a), "The far field's column tiles are its sync's
  largest cost while filling" (Phase 6).
- Plan 0141 (approved, stacked after this plan): the pool after jumps, the sun cell (the
  window's slope without shadows while loading) and the haze where no level is mirrored.
- The close review's minors (2026-12-13): the far ground stage reads the mirror through `svet_render::debug::clip_mirrored`,
  the app's only read of one clip chunk; the Budgets' memory line ("read once") was not
  read, and no buffer or reservation changed; `far_sun_step`'s `disc` arm (Plan 0033's
  temporary arm, no question named) expires with this close, removed in a chore unless the
  owner names its question; the plateau test and the start test read 10.2 and 10.3 s in the
  close's loaded shared gate, at the soak line: re-read alone before any mark.

The dev's notes at Phase 4, kept as written:

- Phase 4 deviations (ffa9b21a, f3668086). New files: `apps/flythrough/tests/gpu_far_field/start.rs`
  (the amendment lists it) and `crates/svet-render/src/gpu_world/far/free.rs` (the free
  pass; `far.rs` would pass the file-size cap with it). Outside the list, for the new
  stage, field and scope: `apps/flythrough/src/cli/tests/outdoor.rs`, `hud/stats/tests.rs`,
  `profiler/names.rs`, `tests/gpu_far_field.rs`, `run/frame.rs` (the margin's argument),
  `crates/svet-world/tests/clip_stream.rs`. The loading test is
  `the_far_ground_is_the_last_stage_of_a_far_start`. `Stages::new` and `Stages::list` take
  a fourth flag (the far ground); `FarStats::free` is a new public field, and
  `FarStats::uploaded` counts the queue's uploads alone. Written free besides air and
  undrawn solid: a uniform chunk of a translucent material, and an arrival outside the
  window or with no chunk in the world. The stage reads the mirror through
  `svet_render::debug::clip_mirrored`: a consumer has no other read of one clip chunk.
- Phase 4, "no caller outside it" did not hold: `svet-world`'s own integration tests read
  `Streamer::view` and `StreamView::turned`. They read `StreamEvents::view` now, and
  `turned`'s claims are a unit test in `stream/clip.rs`.
- Phase 4, the cone's property test measures "meets the frame" as the distance to the
  frame's pyramid, not the rig's four plane tests: a sphere beside a corner edge passes the
  planes without touching the frame, and the cone rightly leaves it out (the log).
- Phase 4's figures against guesses: the start test runs 7.95 s (6 s guessed); `Stage::Far`'s
  weight 0.05 is a guess (the stage was 2.3 of 5.1 s on the ruins, 0.9 of 7.6 s on the
  forest). The second timed batch ran capped at 3301 MHz, and its change side carries Plan
  0136 and Plan 0140 from the merge of main while the control (`flythrough-p1`) does not.
  The flight's hold ran 21 minutes. The control's dumps hold `far upload: order` in one
  window of three, so that bar is met on a thin reading.
- Phase 4 changed two of Phase 2's assertions in `gpu_mirror_tiers.rs`: the upload count of
  undrawn uniform solid chunks is asserted on `FarStats::free` (3 free, 0 uploaded; the
  released translucent one 1 uploaded), since `uploaded` no longer counts a free entry.
