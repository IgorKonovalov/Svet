# 0139: Far field fills fast with a stable stand-in

> **Status:** proposed (2026-12-12)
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
rock never shows. The finer levels then fill in view first, and the uniform chunks stop being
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
a uniform solid chunk as a fixed six-sided mesh that no neighbour's arrival meshes again. We
rejected a heightfield stand-in from the source (a second look that pops, no answer for
overhangs), meshing the uniform chunks on the workers (keeps the remesh), and hiding the gaps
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
  dev stops and the architect amends Phases 2 to 4.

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
  each at most 0.33 of the control's (noisy; proposals until Phase 1's readings).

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

### Phase 5: The tip's readings, the lines and the docs
- **Owner skill:** dev
- **What:** One batch at the tip against the bars under Budgets, on both adapters; `docs/nfr.md`
  section 7 and its readings file take the figures; `docs/consumer-guide.md` names `set_view`;
  the two backlog entries leave; Phase 1's rig stays behind `far-read` or goes.
- **Files touched:** `docs/nfr.md`, `docs/nfr/07-startup-and-build.md`, `docs/consumer-guide.md`,
  `docs/backlog.md`, `docs/plans/logs/0139.md`.
- **Done when:** the log holds the batch (machine, commit, load) with each bar met or named as
  missed; the gate tier is green under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`; `check-budgets.mjs`
  exits 0 with no cap raised.

### Phase 6: The owner's window
- **Owner skill:** human
- **What:** One run, ruins at Floor, starting at the owner's pose; then a fast flight down the
  canyon and a jump to a pose 2 km away. The new version only.
- **Files touched:** none; the stills go to `~/Work/svet-live-archive/owner-stills/plan-0139/`.
- **Done when:** the owner says the far slopes are whole from the first frame, that no column,
  cut face or hole showed at the start, in flight or after the jump, and that the fill no
  longer reads as a wait.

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

All timed figures below are proposals, guesses until Phase 1; Phase 5 reads them in one batch
(ruins at the owner's pose and Plan 0033's forest fill run; RTX 3080 Laptop at Floor, RADV
RENOIR at Portable, both on the Ryzen 9 5900HS; `--profiler-dump`, the far row's counts).

| line | RTX | RENOIR |
|---|---|---|
| Coarsest level in view mirrored | at the first world frame | at the first world frame |
| The same after a jump of 2 km | 1 s | 2 s |
| Every level in view mirrored, after the first frame or a jump | 10 s | 20 s |
| Every level's ball mirrored (today 46 s and 95 s on the forest, over 60 s in the ruins) | 30 s | 60 s |
| A face beside an absent clip chunk, pixels at any frame of the fill | 0, exact | 0, exact |
| The first world frame against the far field off (today at most 1.25) | 1.5, noisy | 1.5, noisy |

Held, each read as a ratio to main in the same batch: `docs/nfr.md` section 2's streaming line
(`update + poll + sync` p50 with the far field in flight, expected to fall with `far mesh
beside` gone), the primary rays' line (the far raster's vertex work, not to rise past the
control's spread), the frame's wall p50 while filling. Memory: no new store; the quad pool and
the records keep their reservations (`docs/nfr.md` section 3 unmoved, read once).

## Risks & open questions

- **Phase 1 may refute the reading.** If the upload, not the generation, is the wait, Phase 4's
  free entries and Phase 2's removal carry the gain and Phase 3 shrinks to the order; if the
  columns are not the sides, Phase 2 is rewritten. The architect amends before Phase 2 starts.
- **Determinism.** The view changes only arrival order. Phase 3's byte-equal test defends it;
  `svet-dst`'s streamed scenario runs with a seeded view.
- **A hole in place of a wall.** After a jump the coarsest level in view is absent for a time
  the plan bounds at a second. Question 2.
- **The LOD-only tier waits longer** behind the coarsest level's jobs: `docs/nfr.md`'s "in view
  landed" line is read in Phase 5's batch against main.
- **Threading.** No new thread or lock; the view is copied under the queue's lock at `update`.
- **GPU.** The vertex stage reads a storage buffer the pass already binds; no new feature.

### Owner questions

1. **The start.** (a, recommended) The first frame waits for the coarsest level in view, so no
   start ever shows a hole or a cut; the start is longer by that time (a guess: under a second
   on the RTX; Phase 4 reads it, bar 1.5 times today's). (b) No wait: the first frames show sky
   where the far field will be, for about that long.
2. **After a jump, until the coarsest level arrives** (bar: 1 s on the RTX, 2 s on the RENOIR).
   (a, recommended) Nothing special: sky where no level is mirrored, judged in the window. (b)
   The haze's colour at the far limit under the horizon there, a new look term in the hit pass.
3. **The finer levels and the near LOD ring share the workers.** (a, recommended) Only the
   coarsest level goes ahead of the LOD ring; the finer levels stay after it, in view first.
   (b) The finer levels' in-view jobs alternate one for one with the LOD ring's, if Phase 1
   shows the ring starves them; the near "in view landed" line may slip.
4. **The bars' figures** (Budgets: 1 s, 10 s and 30 s on the RTX, twice that on the RENOIR).
   (a, recommended) Take them as proposals; Phase 1's readings replace any that is out of
   reach, by an amendment on the recommendation. (b) The owner names the figures now.

## What this plan does NOT do

- No fourth level and no haze over the far limit (the backlog's "The far field's end fades
  into the haze"; Plan 0035).
- No change to what a clip chunk holds, the ring rule, the levels' radii or the pool's size.
- No view order for the near tier's queue or the bake queue.
- No vegetation in the far field (Plan 0116 Phase 6, Plan 0137).

## What this removes

`mesh_beside`, `remesh_uniform`, `remesh_one`, `note_neighbors`, `REMESH_WAIT`,
`FarState::remesh` and `remesh_waited`, `FarStats::remeshed`, the scopes `far mesh beside` and
`far remesh`; the per-crossing re-key of the whole upload queue; the test
`no_stage_waits_for_the_far_field` as written; `docs/nfr.md`'s "holds no stage" line; the two
backlog entries named in the Context. Phase 1's rig stays only behind the feature `far-read`.

**Knob growth:** none. No flag, no settings row, no `Lighting` or `AutoExposure` field. One
public call (`Streamer::set_view`) and one start-up stage.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings go to
> `docs/plans/logs/0139.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The fill timed and the columns counted | dev | not started | |
| 2: No face beside an absent clip chunk | dev | not started | |
| 3: One order: coarsest first, in view first | dev | not started | |
| 4: The start holds for the coarsest level; free entries | dev | not started | |
| 5: The tip's readings, the lines and the docs | dev | not started | |
| 6: The owner's window | human | not started | |

### Notes

### Close triggers

- **What shipped:**
- **Public API changed:**
- **Budget readings:**
- **Gate at the tip:**
- **Outstanding `human` phases:**

## Followups
