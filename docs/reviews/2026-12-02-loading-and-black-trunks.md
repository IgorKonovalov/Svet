# Loading and black trunks, 2026-12-02: what the giants' window showed while the light baked

> **Written:** 2026-12-02 on the branch `arch-load-1202` from main `da151363`. **A code
> reading, no fix.** The code is read at `895b7b22`, the build of Plan 0122's window binary
> (`live/bin/flythrough-0122` in the `plan-0122` worktree); no file cited below changed between
> it and the lane's tip. The evidence is the owner's window of Plan 0122 Phase 7 (`live/session2.log`
> and `live/session2-findings/` in that worktree: `notes.md`, `2.png`, `3.png`, `4.png`).
> **One headless reading** was taken under the perf lock, with the same binary, at 19:10. It used
> run 3's pose (`--headless --adapter RTX --render 960x540 --source outdoor --trees forest
> --tree-form grown --woods sizes --lamp off --time 12:00 --eye 0,560,600,90,28 --pre-roll near
> --frames 150 --dump-black`). The 1-minute load was 29.6 at its start: **loaded**. It decides
> one question: are unbaked faces dark because they have no record, or do they have a wrong one?
> Its log and stills were kept outside the tree (`/tmp/arch-load-1202/`). The numbers are quoted
> below.
> **Machine load.** Another lane's test gate shared the machine for most of the window: the
> 1-minute load read 8.9 to 21.4 at the starts of runs 2 to 7 (2.4 at run 1). Every timing below
> from runs 2 to 7 is **loaded**. The mechanisms are separated from the load by counts that do
> not depend on the machine's pace (steps that sent nothing, samples drawn, chunks waiting).

> **Routed 2026-12-02:** the owner answered the four questions below, all (A). The new plan is
> [Plan 0124](../plans/done/0124-unbaked-faces-and-the-near-wait-a-graded-sky-answer-and-the-light-reach-streamed-first.md)
> with ADR-0103 and ADR-0104. One drift in point 3 of Finding 1: the default far key is
> `KeyFar::Column` (ADR-0082), the horizon at every far face, record or not, so the key term
> does not change at a landing; the plan leaves it alone.

**The verdict.** **Neither finding is the bake's cost, and dropping roots would not move
either.**

- **The black trunk** is the sky and sun answer a face gets before its chunk holds a record. That
  answer is a **binary column test**: open above its column's top, shut under it. A giant's whole
  trunk stands under its own crown's column, so every unbaked trunk face starts at 0 sky and 0
  sun. A far face gets no rays to lift it. It stays black until its chunk bakes. A chunk in the
  near band bakes only once its reach is streamed, and the headless reading at run 3's pose found
  the dark faces in exactly such chunks: `blocked`, with no record (not a record that reads
  dark). ADR-0076 rule 6 already forbids this: "a prior that is binary ... is not a coarse
  answer".
- **The slow "lighting the near chunks"** is the near set **waiting for the streamer**, not
  baking. The 125 near chunks bake only once every chunk within their light reach is mirrored
  full. That footprint is 2 033 chunks, reaching 8.8 chunks from the camera. The streamer loads
  nearest first, so the footprint is complete only once its ball has passed 8.8 chunks: about
  2 900 chunks. Under the session's load it streamed about 100 to 140 chunks a second. Runs 1
  and 2 compiled their pipelines for 40 s, so the streamer had 40 s of head start before the
  pre-roll (inferred: the footprint was in by then).
  Their pre-roll took 120 to 134 steps (1.7 s). Runs 3 to 7 had warm pipelines and drew about as
  many samples (2.2 to 3.1e8), but took 12 000 to 24 000 steps (22 to 51 s). In run 6, 11 817 of
  its 12 057 steps sent nothing.
- **"Coarsing"** in the HUD is the light queue's coarse tier: chunks lit at 256 samples a brick,
  waiting for the full count. The light's cost per chunk scales with **surface bricks**, and a
  giant's surface bricks are mostly **leaves**. Roots lie in the ground's own surface layer and
  add few. In this build, far copies are not streamed at all (the fly-through sets no clip
  residency; Plan 0033's render half is not merged). A LOD chunk is a full generation, mipped.
  So no plant part is "coarsed" separately, and there is nothing yet to drop from a coarse copy.

The fixes are routed below: a new plan for the light (the no-record answer and the near set's
wait), the per-part reading as that plan's spike, and no amendment to Plan 0122 or Plan 0116
until that spike reads.

## Finding 1: "coarsing takes so long and during it the tree trunk appears black"

**What the owner saw** (`2.png`, run 2, `--woods sizes --spawn forest`, 12:00, lamp off, the
camera at chunk 8 10 11, x 568.6 y 684.0 z 744.0 voxels). A giant broadleaf's trunk is black from
below eye level up to the crown. The crown is lit, and so is the trunk's lowest stretch. The
HUD reads `missing 26941 (light chain: fallback 17958 black 8983)`, `in view: 172 waiting (6
coarse)`, `queue depth 1527, coarse 1589`.

### The mechanism

1. **The HUD's "light chain: fallback / black" is the emissive store, not the sky.** The
   missing-light chain (ADR-0053; `crates/svet-render/src/bake/summary.rs:405` `chain`,
   `crates/svet-render/src/shaders/temporal.wgsl:541` `store_fallback`) gives a face with no
   brick record the first value for its direction among four sources: its chunk's summary, the
   mean of its six face neighbours' summaries, the level-1 parent (2 x 2 x 2 chunks) and the
   level-2 parent (4 x 4 x 4 chunks, 25.6 m). The counters (`temporal.wgsl:805` to `:816`) count
   the pixels with no record, and among them those the chain leaves empty. With the lamp off
   and no emitter in view, that value is 0 whether the chain answers or not. **The counters say
   where records are missing. They do not say what the pixel shows.**
2. **The sky term of a face with no record: own summary, else rays seeded by a binary column
   test.** `temporal.wgsl:854` reads `store_sky_fallback` (`:394`). It returns the chunk's own
   summary and nothing further: no neighbours, no parents. The column answer behind it is a
   reading hook, off by default (`LIGHTING_HOOK_COLUMN_PRIOR`,
   `crates/svet-render/src/frame/settings.rs:264`). With no record, the pixel's visibility pair
   is seeded at `temporal.wgsl:1075` to `:1077` from `column_estimate`
   (`crates/svet-render/src/shaders/pair.wgsl:36`). That is `select(0.0, 1.0,
   above_column(...))`: **1 above the column's top of solid, 0 under it**, at weight
   `SEED_COLUMN = 2` samples (`pair.wgsl:31`). The live sky rays (`sky rays 1`, `lighting half`:
   one ray per lighting pixel at half resolution, `sky_light.wgsl:171`) then pull it toward the
   truth. In a flight every reprojected history is short, so the seed dominates.
3. **The sun on a far face with no record is the column horizon.** Where a voxel is small on
   screen, the key light's visibility is the far estimate with no ray. That is the store's where
   fresh, else the column map's horizon (`LIGHTING_KEY_BAKED`, ADR-0079;
   `key_horizon.wgsl:125` `key_horizon_at`). A face under a column whose top is the crown reads
   that horizon as shadow.
4. **A giant's trunk is the worst case for both.** A giant broadleaf's crown has a radius of 110
   to 150 voxels (`apps/flythrough/src/trees/species.rs:231`). Every column within that radius
   has the crown's top as its top of solid. So every trunk face below the crown is "under its
   column": the seed is 0 and the horizon is 0. The trunk's sides are vertical and the sun at
   noon is high, so nothing else lights them. The forest floor is under canopy too, but it is
   near and low: it bakes in the near and mid bands first. The giant's trunk is tall and far.
   It is in view, in the far band, and on a column the queue reaches late.
5. **Why the queue reaches it late.** The live queue bakes blank chunks before any refinement
   (ADR-0046's coarse-first rule; `Refine::Tier`, `crates/svet-render/src/bake/order.rs:36`).
   It orders them by ADR-0048's score of distance and view angle. A near-band chunk waits for
   its reach: every chunk within four chunks mirrored full (ADR-0046;
   `crates/svet-render/src/bake/queue/mod.rs:884` `bakeable`). A mid- or far-band chunk bakes
   from what is resident (`ReachMode::for_band`, `summary.rs:74`). The column wait is off by
   default (`--column-wait`, `bake/queue/mod.rs:896`): a chunk under a column that is not final
   bakes provisionally and is baked again once the column is final. At 90 to 95 s into
   run 2 the queue line reads 350 to 492 chunks in view waiting, 302 to 484 of them in the far
   band. Bake time was 21.7 to 56.2 ms a second against a slice of 1.5 ms a frame at about 66
   fps (about 99 ms a second), and 19 to 39 chunks baked a second. 1968 of the 3323 steps since the start sent
   nothing (the `bake queue slice` lines, `session2.log` around run 2's 90 s). In the same
   lines, `still black` read 0.097 to 0.243 of the 388 240 lighting pixels while the camera flew.

### Why the lowest stretch of the trunk was lit

That stretch is inferred to be in chunks that had baked. They are low, near the canopy's own
chunks, and reached sooner. A record answers directly, and a fallback would read the canopy
cells' summaries. The black part starts where the trunk's chunks have no record of their own.

### The reading: no record, not a wrong one

At run 3's pose, 50 m south of a giant broadleaf and looking up at 28 degrees, the headless run's
pre-roll took 20 764 steps (43.2 s of steps at load 29.6). The stills at frames 40 and 149 show
every trunk under a crown dark, the near trunks as well as the far ones. `--dump-black` at frames
60 and 120 read the same: 6 253 and 6 282 lighting pixels with no record value, over 82 and 80
chunks (1 447 and 1 443 of them with no chain value either). Of the 162 chunk rows over the two
dumps:

- 137 are `blocked`, with no block (`block no`): 12 254 of the 12 535 pixels. They were 3.7 to
  8.8 chunks out, at z 8 to 12, the ground at z 9. These are the forest floor's, the canopy's and
  the trunks' chunks.
- 20 are `provisional` near chunks, with a brick lacking a record (`brick without a record`): 1
  to 34 pixels each.
- 5 have no track, 8.5 to 9 chunks out.
- By its construction the dump lists only faces with no record value. A dark face with a record
  would show in the stills but not here. The stills' dark trunks stand where the listed chunks
  lie, north of the camera at z 9 to 12 (inferred from the coordinates and the view).

The queue line at frame 120 reads `baked 224 (+0 in 1.0 s)`, `depth 1833`. The streamer had
loaded 3 057 chunks in the run's 47 s. A chunk 5 chunks out needs the ball to about 10 chunks
before its reach is whole. **So the dark faces are faces with no record. They show the
no-record answer of points 2 and 3, and they stay dark for as long as their reach is not
resident.** (The dump also lists each chunk's column-finality blockers: 2 372 to 2 671 a chunk,
the lowest at z -15 to -13, the LOD ball's rock 22 to 24 chunks under the ground. With the
column wait off they do not block. They would block every chunk if the wait were turned on.)

### The fix (routed to a new plan, Finding 1's half)

**A stable answer for a face with no record, never black.** This is ADR-0076 rule 6, applied to
the sky and key terms as the emissive chain already applies it:

- **The sky's chain.** The sky channel reads the same chain the emissive part reads: own, the
  neighbours' mean, level 1, level 2. Summaries already carry each direction's sky visibility
  (`RecordMean::vis`, `summary.rs:137`), so no new store is needed. Only `store_sky_fallback`
  reads further down the chain.
- **A graded column answer where the chain is empty.** Not the binary `above_column`. Instead,
  the fraction of N azimuths (8 is a guess) whose column-map horizon, from the face along its
  normal's hemisphere, sits below a cone. This is the far key estimate's horizon walk turned to
  the sky. A face under a crown then reads a partial sky, not 0. **This is a mechanism to
  measure, not a pick:** its error against the baked visibility on the giant's trunk and on the
  forest floor is the spike's reading.
- **The landing fades** (ADR-0076 rule 3) as every no-ray value does today
  (`source_faded`, `temporal.wgsl`).
- **The far key horizon.** The same graded horizon, or the chain's key visibility, where the store
  has none. The chain's summaries carry the key part too (ADR-0079).

**Rejected:**

- **More sky rays for young pixels** (for example 4 a pixel until the record lands). This
  costs light-pass time on exactly the frames that are already loaded. A far, thin trunk
  under a short history still reads noisy. It answers "faster", not "stable".
- **Bake tall far columns first** (an order term for chunks on a tall column). It moves which
  face is black; it does not remove black. The queue cannot land everything in view in under a
  second in a flight (19 to 39 chunks a second above).
- **Treat the crown's column as open under the crown** (a column top that ignores leaves). That
  would make the sky rays' own column rule (ADR-0070) wrong for every canopy shadow it gets right
  today.

## Finding 2: "we take a long time lighting single chunk when loading"

**What the owner saw** (`4.png`, run 6, `--woods biomes --spawn forest`): the loading screen
reads `lighting the near chunks: 22 / 125 chunks, 66 %, 14.9 s`.

### The mechanism

1. **The pre-roll's near stage** (ADR-0059; `crates/svet-render/src/bake/pre_roll.rs:117`
   `PreRoll::step`) steps the live queue until the camera's chunk and the 125 chunks within 2 of
   it (Chebyshev) hold their light at the full count (`near 2 at 4096`). Under `--pre-roll near`,
   the fly-through's window default over `outdoor`, the coarse pass then ends at once (its box is
   0 ms).
2. **A near chunk bakes only when its reach is ready** (`reach full`, the default, `ReachMode::Full`,
   `summary.rs:59`). Ready means every chunk within the light radius (4 chunks,
   `DEFAULT_LIGHT_RADIUS`, `gpu_world/lights.rs:386`; `in_reach`, `summary.rs:106`) is
   mirrored full and current. The pre-roll does not wait on the columns (`pre-roll: column wait
   off` in every run's log).
3. **The footprint, worked** (arithmetic on `in_reach` at radius 4 over the 5 x 5 x 5 near set):
   **2 033 chunks within reach.** The farthest is 8.8 chunks from the camera's chunk. The
   streamer orders full loads by tier, then by squared distance
   (`crates/svet-world/src/stream/residency.rs:14` `Key`). So the footprint is whole only once
   the ball has passed 8.8 chunks: **about 2 900 chunks**, most of them uniform air or rock but
   each generated and mirrored. Run 6 read 3 326 full chunks 5 s after its first frame. The near
   stage ended at 22.1 s of steps, which is consistent with that.
4. **The streamer's pace in the window.** Each run's end line (`streaming: residency latency
   ...`) reads the full fill at about 3 150 to 3 500 chunks by 5 s after the first frame in runs 3
   to 7. Wanted-to-mirrored latency was p95 84 to 101 s since the start in runs 2 to 7, and 30.6
   s in run 1. Under the session's load that is about 100 to 140 chunks a second. A near chunk
   generates in 5.2 to 6.3 ms on one thread under `biomes` (Plan 0122's log, Phase 6, loaded)
   against 2.6 to 3.6 ms on the bare hills. The workers are 8 on 16 logical CPUs, shared with a
   test gate that was compiling.
5. **The A/B the window ran by accident.** Same binary, same pre-roll, same settings:

   | run | pipelines built (ms) | pre-roll steps | chunks baked | samples | steps' time (ms) |
   |---|---|---|---|---|---|
   | 1 `first`, forest | 47 589 (cold) | 120 | 134 | 1.82e8 | 1 694 |
   | 2 `sizes`, forest | 42 915 (cold) | 134 | 143 | 2.18e8 | 1 699 |
   | 3 `sizes`, the giant | 324 | 13 962 | 209 | 3.09e8 | 25 344 |
   | 4 `biomes`, grove | 547 | 23 850 | 196 | 2.41e8 | 51 422 |
   | 5 `biomes`, edge | 460 | 20 153 | 203 | 2.16e8 | 40 343 |
   | 6 `biomes`, forest (`4.png`) | 290 | 12 057 | 205 | 2.66e8 | 22 107 |
   | 7 `sizes`, grove | 303 | 12 984 | 209 | 3.07e8 | 23 734 |

   Runs 1 and 2 started the pre-roll after about 45 s of pipeline builds. By then the streamer
   had filled the footprint, and the same sample count took 1.7 s. In runs 3 to 7 the samples
   are within 1.7x of run 2's, and the steps are about 100x as many. Run 6's own line reads
   `steps neither blocked nor sent 11817` of 12 057. Its view census at the end reads `reach not
   ready 14 of 14` and in-view ages of p50 8 727 frames. **The near stage is paced by the
   streamer, not by the bake.** The load slowed the streamer (CPU) more than the bake (GPU).
   With the woods `first` and a quiet machine, the first frame came at 1.2 to 1.9 s (Plan 0108;
   the backlog's "The light pre-roll: what Plan 0108 left over the 3 s proposal").
6. **"Single chunk".** The counter is chunks settled, `22 / 125`. Near chunks land in bursts:
   a group lands each time the streamer's ball completes the reach of another group. Between
   bursts the screen sits still for seconds (run 6's progress held at 0.658 from 4.5 s to 7.8 s).
   That reads as one chunk taking seconds.
7. **The headless reading agrees.** At load 29.6, the same near stage took 20 764 steps and 43.2 s
   of steps for 3.09e8 samples. Run 3 drew the same samples in 13 962 steps and 25.3 s.

### The fix (routed to the same new plan, Finding 2's half)

The wait is the streamer's ball growing to the footprint's far corner. Three levers shorten it,
each counted on `in_reach` (arithmetic, chunks the streamer must have loaded first):

| near set (Chebyshev) | light reach | footprint | farthest (chunks) | ball to it |
|---|---|---|---|---|
| 2 (today) | 4 | 2 033 | 8.8 | 2 897 |
| 2, the footprint loaded first | 4 | 2 033 | 8.8 | 2 033 |
| 1 | 4 | 1 191 | 7.1 | 1 503 |
| 1, the footprint loaded first | 4 | 1 191 | 7.1 | 1 191 |

- **A smaller near set once Finding 1's answer is in.** Today the ring between Chebyshev 1 and
  2 would show the binary seed in front of the camera. With a stable no-record answer, it shows
  that answer and fades to its record as the queue lands it. The ball to wait for
  halves (2 897 to 1 503 chunks). This depends on Finding 1's fix and is ordered after it.
- **The streamer loads the light's footprint first.** At start and in flight, the full-tier
  queue's order puts the near set's reach ahead of the ball's other chunks at the same tier: a
  key term in `residency.rs`'s `Key`, not a new tier. That takes about 30 % off the wait (2 897 to
  2 033). The backlog's "The near shell's cost in a flight, and the streaming edge" asked for
  this ("a streamer that loads the light radius ahead of the view"). This plan takes that entry.
- **The streamer's own pace, read with the profiler.** The workers' time per chunk under
  `sizes` and `biomes` around a giant, with full and LOD loads apart. Plan 0122's single-thread
  medians (5.2 to 6.3 ms a near chunk) do not explain 100 to 140 chunks a second on 8 workers,
  even loaded. The spike diffs a `--profiler-dump` at the grove against one on the bare hills
  (`profile-top.mjs --against`, lane rule 7b) before any cut is chosen.
- **The loading screen counts what it waits for.** It names the reach chunks still owed beside
  the near chunks settled, so a wait reads as streaming, not lighting.

**Rejected:**

- **`--reach partial` for the near set at start.** It bakes from what is resident and refines
  later. A near record baked against missing neighbours is wrong by a factor at the landing.
  That breaks ADR-0076 rule 3 in front of the camera, at the first frame.
- **A shorter light reach** (3 chunks). The footprint shrinks (1 299 chunks at near 2), but every
  record then misses light from 3 to 4 chunks away (19 to 26 m): the emitters and the sky rays
  the bake reaches today. That changes the settled image the owner called "stunning".
- **A larger bake slice in the pre-roll.** The bake was idle in 98 % of the steps.

## Finding 3: "do something with coarsing to load faster. maybe some details can go? like roots"

### What "coarse" means in this build

- **In the HUD it is the light's coarse tier.** `coarse 8/256 first`: a chunk first takes a
  block at 256 samples a brick direction, and it is refined to its band's count (4 096, 1 024 or
  256) after every blank chunk (ADR-0046, ADR-0080). `coarse 1589` counts the chunks still on
  that block.
- **The world's LOD shell is not a coarse copy.** A LOD chunk (`r_lod 24`) is a **full
  generation, then mipped** (`crates/svet-world/src/stream/workers.rs:315` `load_lod`). The ball
  from 16 to 24 chunks is about 4/3 pi (24^3 - 16^3) = **40 750 LOD chunks** against **17 157
  full**. Every one of them is generated at full detail and then dropped. Full loads sort
  before LOD loads, so the LOD shell does not delay the near set. It does fill the workers'
  time once the full ball is done, and it competes with chunks that enter as the camera flies.
- **The far copies (ADR-0091, Plan 0116, Plan 0122's turned views) are not streamed.** The
  fly-through sets no `ClipResidency` (`stream/mod.rs:83`). `coarse_chunk` runs only in
  readings until Plan 0033's render half lands. A part dropped from a far copy today changes
  nothing the window shows.

### What a giant adds, and per part

From Plan 0122's readings log (Phase 4, loaded), per variant: the **giant broadleaf** stores
4 684 632 B base and 1 485 916 B far copies. The **giant conifer** stores 2 282 072 B and 737 288 B.
At about 1 KB a mixed brick (512 voxels at 2 B), that is about **4 600 and 2 200 mixed
bricks** (arithmetic; uniform interior bricks cost no bytes). A giant meets up to 7 x 7 x 10 =
490 chunks (Plan 0122's data shapes). The parts, from `species.rs` and Plan 0122's log:

| part | where it is built | the giant broadleaf | the giant conifer | surface bricks it adds to the bake (estimate) |
|---|---|---|---|---|
| **leaves** (cluster crowns: a small scaffold per tip with leaf blobs of radii 3, 3, 2) | the prefab, `Tips::Crowns` | 6 cluster variants on about 210 tips (Phase 2 reading) | 6 cluster variants, a tiered crown from about 154 voxels up | **the bulk**: every leaf brick is a surface brick on most of its directions. The guess is 60 to 75 % of a giant's mixed bricks |
| **trunk and scaffold** (piped radii, the root capped at 16 to 25 voxels for the broadleaf, 14 to 22 for the conifer) | the prefab | a shell scaffold of 1 500 points | 3 000 points, a clear trunk to about 60 % of its height | a ring of surface bricks a brick layer: about 13 to 20 a layer at a 32 to 50 voxel trunk, 40 to 60 layers |
| **thin branches** (the scaffold's and clusters' tips under a few voxels) | the prefab | inside the crowns | inside the tiers | **few**: mostly inside leaf bricks that are already surface |
| **roots** (a drape of radius 80 to 120 voxels, laid on the ground at stamp time) | `Item::with_drape`, `species.rs:500`; level 1 only in the far copies | yes | none (`roots: None`) | **few**: they lie in the ground's own surface brick layer, so most of their bricks are surface bricks already |
| **footing** (24 voxels of fill under the anchor) | `Item::with_footing` | yes | yes | none visible: under the ground |

The estimates in the last column are **unmeasured** (no reading splits bricks by part). Their
order is clear from the shapes. **The bake's cost per giant is its leaves. Roots and thin
branches are the two parts that would save the least light time.** For generation, the drape
costs a column read per root column (Plan 0116's `ColumnReader`), but no reading isolates it.
Under `biomes` a grove's near chunk costs 2.31x the bare hills', and a glade with no giant costs
1.73x. So the giants are not the whole of the generation cost either (Plan 0122's log, Phase
6's "Surprise").

### What dropping parts would save

- **From the far copies:** nothing on screen today; see above. Once Plan 0033 streams them,
  the far copies already leave the drape out at levels 2 and 3 (`plant/far.rs` module docs).
- **From the first bake** (bake a chunk's leaves later, or not at all, and its trunk and ground
  first): the leaf bricks are what the eye reads as the crown. A crown baked last is a crown on
  the no-record answer, which is Finding 1's fix. The light's whole saving would come from the
  leaves, and it would be paid in crowns lit by an estimate. **Rejected as a first lever** until
  Finding 1's answer has been read on crowns.
- **From generation** (the LOD shell): a LOD chunk generated from the source's coarse path at
  level 1, not a full chunk mipped, would cut the shell's generation by the coarse path's ratio.
  Plan 0122 measured level-1 coarse chunks at 9 to 31 ms each under `biomes` against 5.2 to 6.3
  ms for a full chunk. A level-1 clip chunk covers 8 full chunks, so that is about 1.1 to 3.9 ms
  per full chunk's volume against 5.2 to 6.3. **A gain of 1.6x to 5x, guessed from two
  readings not taken for this.** That belongs to Plan 0033's far field, which owns the clip
  stream and the LOD shell's future. It goes to the backlog (below), not into Plan 0122.

### The owner's direction, answered

"Some details can go, like roots": **not as the first lever.** Roots are about the cheapest
part to the light, and no copy that streams today holds them apart. What loads slowly is the
near set waiting on the streamer (Finding 2), and what looks broken is the no-record answer
(Finding 1). If the new plan's spike shows a giant's generation dominated by one part, that part
is cut where it is generated, by Plan 0122 or Plan 0116. That is decided by the spike's per-part
reading.

## Routing

| fix | routed to | why there |
|---|---|---|
| The no-record answer: the sky and key terms read the chain, then a graded column horizon; never the binary seed | **(b) a new plan** (next free number at draft), with an ADR if the graded horizon is chosen over a fixed floor | a light-source change under ADR-0076's binding clause; svet-render only |
| The near set's wait: the streamer loads the reach footprint first; the near set at Chebyshev 1 once the no-record answer is in; the loading screen names the reach chunks owed; the workers' time per chunk read with the profiler | **(b) the same new plan**, phases after the no-record answer | crosses svet-world's streamer and svet-render's queue and pre-roll; one plan keeps the start-up reading in one place |
| Per part, the bricks and the generation time of a giant (leaves, trunk and scaffold, thin branches, roots, footing): one CPU reading in `apps/flythrough/tests/planted.rs` beside `giant_costs` | **(b) the new plan's Phase 1 spike** | measure before the mechanism; it decides whether any part is cut |
| A part cut from generation or from the first bake | **(a) Plan 0122 or Plan 0116, only if the spike names a part**; no amendment now | Plan 0122 owns the giants' rows; Plan 0116 owns drapes and far copies |
| A LOD chunk from the coarse path, not a full generation mipped | **(c) the backlog**, beside Plan 0033 | Plan 0033 owns the clip stream and the LOD shell's future |
| The live queue's slice in a flight (1.5 ms a frame; 19 to 39 chunks a second; 1968 of the 3323 steps since the start sent nothing) | **(c) the backlog**, read again after the new plan | the no-record answer changes what a slow drain costs the eye; read the drain on that image first |

**A note on main.** Main carries Plan 0117's cuts to the queue step's main-thread time
(`ed3097f6` and the phases before it). They change the frame's CPU, not the waits named here.

## Owner questions

1. **What a face with no record shows for sky and sun.**
   - **(A, recommended)** The chain (own, neighbours, level 1, level 2) as the emissive part
     already reads it, and where the chain is empty a graded column horizon (the share of
     azimuths open above a cone). It is measured on the giant's trunk and the forest floor before
     it is pinned.
   - (B) The chain, then a fixed floor (for example 0.3 of the open sky) where it is empty.
   - (C) Today's binary column seed plus more sky rays on young pixels.
2. **The near set's wait at start and in flight.**
   - **(A, recommended)** Both levers: the streamer loads the near set's reach first, and the
     near set shrinks to Chebyshev 1 once a face with no record shows the stable answer. The wait
     drops from a ball of 2 897 chunks to 1 191.
   - (B) The streamer's order alone, near set unchanged (2 033).
   - (C) Neither: only show the streaming owed on the loading screen.
3. **Cutting plant parts (roots first).**
   - **(A, recommended)** Not before the spike's per-part reading. A part is cut only where the
     reading shows it pays: in generation (Plan 0122 or Plan 0116) or in the first bake.
   - (B) Drop roots from giants now (Plan 0122 amendment) and judge in a window.
   - (C) Drop roots and thin branches from every LOD chunk's generation now.
4. **The order of work against the lanes in flight.**
   - **(A, recommended)** Draft the new plan now and start it after Plan 0122 merges. Plan 0122
     Phase 8 pins the giants and regions this plan reads on.
   - (B) Start it beside Plan 0122, on main.
