# Performance review: where the frame goes and what to cut (2026-12-15)

A fresh reviewer, who wrote none of the code. The owner's question: "engine performance review,
maybe we can cut something and make fps go a little up". Docs only: no code, flag or setting was
added; every reading uses the fly-through's existing flags.

- **Machine:** ROG Zephyrus G15 GA503QS, NVIDIA RTX 3080 Laptop 8 GB (driver 615.78.08), Ryzen 9
  5900HS. This is the dev box, not the floor (`docs/nfr.md` section 1). Nothing ran on the RADV
  RENOIR today (it drives the owner's display); its column below is Plan 0142's batch.
- **Commit:** main `f014ec40`, release, `--features profiler`. The idle-queue table is Plan
  0142's tip batch at `5216b71c` (`~/Work/svet-live-archive/plan-0142/p0142/r-tip-*`); the one
  code commit since, `df4b054f`, changes the far pool's capacity only.
- **Shape:** `flythrough --headless --adapter RTX --render 1920x1080 --sync-ms 0 --settle-far
  --frames 600 --profiler-dump DIR` (`--settled-start` where there is no far field); the GPU
  thread's self p50 over the dump's last 240 frames. One exclusive perf lock hold a section,
  runs back to back. Runner, trees and logs: the worktree's `live/perf.sh`, `live/perf2.sh`,
  `live/perf/`.
- **Loaded, indicative.** Three other lanes built and tested: 1-minute load 2.4 to 30, CPU 77
  to 97 C. The same binary read in two states inside one hold (the forest at Floor 8.1 and
  9.9 to 10.3 ms, every GPU scope but `atrous` moving together: the machine, lane rule 7b). So
  a toggle is judged on its own scope and against FSR 2's sum in the same run, never on the
  frame total of one run. "A guess" marks every figure not read.

**The three findings that matter.**

1. **At rest the frame is the GPU's, and two passes hold half of it outdoors**: the temporal
   pass and the far raster (44 to 60 % of Floor's GPU frame, 46 to 58 % of High's).
2. **Most of the temporal pass is one read, the smoothed sky normal's baked term**, recomputed
   for every pixel every frame and twice at most pixels. `--sky-normal face` takes the pass
   from 1.76 to 0.54 ms in the forest and 2.94 to 0.81 ms in the ruins at Floor, 6.41 to 2.16 ms
   at High: 15 to 25 % of the GPU frame. The look can stay; the way it is computed is the cut.
3. **Four arms someone might cut for speed cost nothing measurable**: `--key-far column`,
   `--key-cover off`, `--light-history-far off`, `--store-read face`. They are code, not frame
   time.

## 1. Where the frame goes

### At rest, the queue idle (Plan 0142's batch, `5216b71c`, 3300 frames, GPU self p50, ms)

| RTX, 1920 x 1080 | GPU sum | far raster | hit | light | temporal | a-trous | composite | FSR 2 | bloom | sky | wall p50 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Floor forest | 9.46 | 3.59 | 0.85 | 0.10 | 2.07 | 0.30 | 0.32 | 1.17 | 0.83 | 0.21 | 12.35 |
| Floor hills | 8.02 | 1.78 | 1.44 | 0.29 | 1.93 | 0.30 | 0.16 | 1.16 | 0.72 | 0.21 | 10.88 |
| Floor ruins | 9.11 | 1.91 | 1.73 | 0.47 | 2.69 | 0.27 | 0.18 | 1.08 | 0.57 | 0.19 | 18.50 |
| Floor cave | 3.18 | - | 0.67 | 0.09 | 0.21 | 0.27 | 0.12 | 1.16 | 0.64 | - | 13.44 |
| High forest | 21.79 | 4.54 | 2.95 | 0.35 | 8.06 | 1.04 | 1.30 | 2.17 | 1.07 | 0.23 | 25.15 |
| High hills | 19.10 | 2.19 | 4.63 | 0.51 | 6.64 | 1.14 | 0.62 | 2.21 | 0.85 | 0.23 | 22.05 |
| High ruins | 27.06 | 2.67 | 6.90 | 1.44 | 10.58 | 1.14 | 0.72 | 2.25 | 1.07 | 0.23 | 36.58 |
| High cave | 6.51 | - | 1.50 | 0.30 | 0.53 | 1.07 | 0.43 | 1.99 | 0.63 | - | 17.21 |

Settled, the frame's CPU p50 is 2.0 ms outdoors, so the rate at rest is the GPU's. The wall
column is headless: it adds the live queue's lockstep step, which a window runs on the bake
thread.

### Today, `f014ec40` (600 frames after the settled start, the queue still refining)

| RTX, 1920 x 1080 | GPU sum | far raster | hit | light | temporal | a-trous | composite | FSR 2 | bloom | sky |
|---|---|---|---|---|---|---|---|---|---|---|
| Floor forest (4 runs; 2 more in the slow state read 9.90, 10.30) | 8.08-8.26 | 3.02-3.11 | 0.72-0.74 | 0.08 | 1.76-1.80 | 0.27 | 0.28 | 1.04-1.06 | 0.71 | 0.18 |
| Floor hills (3 runs) | 8.18-9.61 | 1.86-2.17 | 1.50-1.74 | 0.30 | 2.00-2.33 | 0.27 | 0.17 | 1.18-1.34 | 0.66-0.95 | 0.22 |
| Floor ruins (4 runs) | 9.84-9.97 | 2.06-2.10 | 1.85-1.88 | 0.51 | 2.92-2.96 | 0.29 | 0.19 | 1.16 | 0.63 | 0.20 |
| Floor castle on the hills (`--castle-shot exterior`, no far field) | 6.19 | - | 1.50 | 0.09 | 1.78 | 0.28 | 0.25 | 1.23 | 0.84 | 0.21 |
| High forest (2 runs) | 17.90-19.04 | 3.68-4.07 | 2.37-2.60 | 0.30 | 6.41-6.80 | 1.04 | 1.07 | 1.95 | 0.88 | 0.19 |
| High ruins | 25.96 | 2.55 | 6.66 | 1.39 | 10.21 | 1.14 | 0.71 | 2.19 | 0.82 | 0.22 |
| High castle on the hills | 14.99 | - | 4.42 | 0.29 | 5.26 | 1.05 | 0.88 | 1.97 | 0.87 | 0.20 |

Today's cells agree with the batch's within the two machine states.

### In flight (`--path`, bench mode, Floor, `--bake-thread on` as a window has it)

| path | frames | wall p50 / p99 | GPU p50 | frame CPU p50 / p99 | over 33.3 ms | their largest stage |
|---|---|---|---|---|---|---|
| outdoor | 4404 | 11.98 / 50.05 | 7.67 | 2.90 / 33.87 | 152 (3.5 %), 7 over 100 ms | `alloc` 69, present 70, `copy` 11 |
| ruins | 6660 | 19.70 / 48.42 | 9.28 | 7.26 / 32.74 | 314 (4.7 %), 10 over 100 ms | `alloc` 106, update 29, `copy` 15 |

The median frame in flight is still mostly the GPU's; the slow frames are the mirror sync's
`alloc` (p99 15.3 to 18.6 ms), an open miss `docs/nfr.md` already carries. In the ruins the main
thread's self p50 is `frame` 1.95 ms (work no scope names), `frame submit` 1.85, `frame encode`
1.48, `mirror sync: belt copies` 0.62. Headless, the wall is the CPU and the GPU in series; a
window overlaps them, so the window's rate is unread here.

### The slow adapter, for the shares (Plan 0142's batch, RADV RENOIR, Floor)

Forest 73.57 ms: temporal 23.61, far raster 22.95, hit 8.46, FSR 2 7.22. Hills 64.58: 21.82,
11.82, 13.88, 7.28. Ruins 83.51: 32.36, 14.63, 17.89, 7.28. The same two passes lead, with a
larger share: 52 to 63 %.

## 2. What the toggles read

Floor, 1920 x 1080, each section one hold; `temporal` / FSR 2's sum in the same run beside it.

| arm (an existing flag) | forest: its scope | ruins: its scope | reads as |
|---|---|---|---|
| base (bracketing runs) | temporal 1.76-1.80 (1.68-1.70); slow state 2.21 (1.81) | temporal 2.92-2.96 (2.52-2.53) | |
| `--sky-normal face` | **temporal 0.54 (0.49)** | **temporal 0.81 (0.70)** | the smoothed sky term is 1.25 and 2.1 ms |
| `--sky-normal face --store-read face` | temporal 0.50 | - | the store read by normal adds 0.04 |
| `--store-read face` | temporal 1.71 (1.64) | - | nothing |
| `--key-far column` | temporal 1.76 (1.68) | 2.91 (2.51) | nothing |
| `--key-cover off` | temporal 1.77 (1.69), light 0.08 | 2.94 (2.53), light 0.51 | nothing |
| `--light-hooks keyoff` | temporal 2.20 (1.76, slow state) | - | nothing |
| `--light-history-far off` | temporal 1.80 (1.65) | - | nothing |
| `--far-field off` | far raster 3.0-3.8 to 0; temporal 2.31 (1.72) | far raster 2.06 to 0; light 0.51 to 0.10 | the raster is its whole cost; the levels' horizon walk is not temporal's |
| `--bloom off` | bloom 0.70-0.76 to 0 | bloom 0.62-0.64 to 0; sum 9.18 against 9.84-9.97 | bloom costs its own scopes |
| `--filter off` | a-trous 0.27 to 0 | - | the filter costs 0.27 |

Hills, one hold: day 2.06, `--time 00:00` 2.04, `--sky off` **0.33**. The cave with `--lamp on`:
temporal 0.25 (a-trous 1.31, light 0.59). So the reprojection and the key light are cheap; the
sky's baked term is the cost. High forest: base 6.41 (sum 17.90), `--sky-normal face` 2.16 (sum
14.99, in a slower state), `--internal-scale 1.5` sum 12.12 (temporal 3.40, hit 1.32).

## 3. Ranked candidates

| # | candidate | gain | risk to the image | lines | carrier |
|---|---|---|---|---|---|
| 1 | **The smoothed sky term, computed once.** `temporal.wgsl` calls `sky_baked_term` at line 796 for the pair's seed and again at 1042 after the fade; outdoors the first result is used only by the no-history return, which a sunlit frame never takes. Fold the first call into that return. | Up to half of the 1.25 to 2.1 ms at Floor (4.3 at High), a guess: the driver may already sink it. Read by the pair on `gpu:temporal`. | None: the same values, goldens equal. | About 0 net | A chore |
| 2 | **The gradient normal, not 27 probes a pixel a frame.** `sky_baked_term` calls `gradient27_normal` (`walk.wgsl:904`); its fast path holds only for a voxel at local 1 to 6 of a full brick (27 of 64), the rest take 26 occupancy descents, then up to two more directions' store reads of five cells each. The normal is a function of the voxels, which the bake already computes per face (`bake.wgsl:176`). Options for the plan: the hit pass carries it, or the store's record does. | The rest of the 1.25 to 2.1 ms (Floor), 4.3 (High); on the RENOIR a guessed 15 to 23 ms of Floor's 65 to 84 if the share holds. | Low if the hit pass carries it (same normal). A store format change is an ADR and a memory line. | +50 to 150, a guess | A short perf plan, its Phase 1 a spike that splits gradient, direction reads and the duplicate with pipeline-constant arms (the `FAR_WALK` idiom); or Plan 0110 re-cut with this first |
| 3 | **The far raster draws only the faces that can face the eye.** The mesher emits a chunk's quads by face direction (`far_mesh.rs`, axis then side), `DrawChunk` keeps one range, and every quad of all six directions runs the vertex stage before the back-face cull. Six sub-ranges a chunk, and a chunk wholly on one side of the eye on an axis skips the far-facing one. | 0.3 to 0.5 of the raster (1.8 to 3.8 ms Floor, 2.2 to 4.5 High), a guess. The raster is vertex-bound: High over Floor reads 1.2 to 1.4 at four times the pixels, and it follows the live quads (41 M forest, 15 M hills). | None: those triangles are culled today. | +60, a guess | A small plan or chore; bar: the far goldens equal, a ratio on `gpu:far raster` |
| 4 | **Four vertices a quad.** The pass draws six unindexed vertices a quad (`pass.draw(6 * first..)`); one shared index buffer makes it four. | Up to a third of the raster's vertex work, a guess. | None. | +30, a guess | With 3 |
| 5 | **Bloom's reads through a sampler.** The threshold pass reads 52 texels and 52 hit records a level-1 texel; the up and add passes make each bilinear tap of four loads (36 a texel at the output size). The chain and FSR 2's output are `rgba16float`, which filters; only the bypassed upscaler's input is `rgba32float`. | A guessed half of 0.6 to 0.95 ms (Floor and High alike; 20 % of the cave's frame). | Rounding only; the goldens re-bless on lavapipe. | +20 if the load path stays for the bypass | A chore, or the next bloom plan |
| 6 | **High at ratio 1.5.** An existing setting. | Forest 17.90 to 12.12 ms (-32 %), read. | The owner's eye: High is FSR 2 at ratio 1, the sharpest and most stable arm. | A profile row | Owner question 4 |
| 7 | **Level 1's raster end nearer at ratio 2.** At Floor's 540 rows a 20 cm cell is under a pixel from level 1's start (86 m) and 0.3 px at its end (250 m); the coarser level covers the same ground (the ring rule). | A guessed half of the raster in the forest (level 1 holds 29.7 M of its 41.4 M quads). No lever reads it today. | Real: 40 cm cells nearer, and FSR 2 rebuilds detail under the internal pixel. A window's call. | A profile row, +30 | After 3 and 4 are read; owner question 5 |
| 8 | **Small.** The sky's view, aerial and irradiance passes run every frame (0.18 to 0.23 ms); irradiance moves with the sun alone. The ruins' light pass pays 0.4 ms with the far field on. `frame`'s 1.95 ms of unnamed self time in the ruins path wants a scope. | 0.04 to 0.4 ms | None | Small | The next plan in each area |

Candidates 1 and 2 are the backlog's "a perf pass on `temporal.wgsl`" (Plan 0136's leftovers),
now with its reading: the 3 ms is the sky term, not the reprojection. They also bring Floor's
denoise line (2.0 ms, missed at 3.3 to 3.4) inside its figure outdoors if the whole gain lands:
0.54 + 0.27 in the forest.

## 4. What not to cut

- **FSR 2 and its 8 jitter phases** (1.05 to 1.3 ms at Floor, 2.0 to 2.2 at High). It is the
  stable image; its cost is fixed by the output size.
- **The a-trous filter.** 0.27 ms outdoors; off saves only that, and under the lamp it is the
  denoise (1.31 ms in the cave).
- **The smoothed sky normal as a look.** `face` is 1.25 to 2.1 ms cheaper and changes every
  stair's light. The cut is candidates 1 and 2. Whether Portable takes `face` is question 3.
- **Porous far copies.** The owner took their price on 2026-12-15 (2.28 times the far raster).
  Candidates 3 and 4 lower the raster under them without touching the copies.
- **`key far`, `key cover`, the far history, the store read by normal, as speed cuts.** None
  moves a scope past the run-to-run spread. Their case is code, and the settings split owns it.
- **The light pass and the baked store's read.** 0.08 to 0.51 ms at Floor.
- **The sync's `alloc` and the far columns' writes.** The in-flight stutter is theirs, and
  `docs/backlog.md` already holds both with their fixes; nothing new to add.

Not found by reading: a cut in the hit pass (0.7 to 1.9 ms Floor, 2.4 to 6.9 High). It is Plan
0110's subject.

## 5. Readings owed

- **On the RENOIR** (none taken; the owner was at the desk): `--sky-normal face` against the
  base at Floor and Portable, forest and ruins; `--bloom off`; the two paths at Portable; the
  castle cells. The projection in candidate 2 is a guess until then.
- **Quiet and uncapped:** every absolute figure here. The ratios and the scope pairs stand.
- **The window's rate.** Headless serialises the CPU and the GPU; no window was opened.
- **Candidates 3, 4, 5, 7:** no existing flag reads them. Each plan's first phase reads quads
  drawn a level and a direction against `gpu:far raster`, and the bloom's passes by level.
- **The duplicate's share** (candidate 1): an interleaved pair once the call moves.

## 6. Owner questions

1. **The sky term in the temporal pass (candidates 1 and 2).** (a) The fold as a chore now, and
   a short perf plan for the gradient normal with a spike first; (b) the fold only; (c) leave
   it and re-cut the denoise line. **Recommended: (a).** It is the largest read gain and keeps
   the look.
2. **The far raster's vertex work (candidates 3 and 4).** (a) One small plan now, both
   together, no image change; (b) wait for the next far-field plan. **Recommended: (a).**
3. **`sky normal face` on Portable**, the slow adapter's profile, until candidate 2 lands:
   (a) no, read it on the RENOIR first and decide on the number; (b) yes now; (c) never, the
   look is one across profiles. **Recommended: (a).**
4. **High's ratio (candidate 6).** Which profile is the fps judged on? (a) High stays at ratio
   1 and Floor is the fps profile; (b) High moves to 1.5 after a window; (c) a window with
   both first. **Recommended: (a)**: stable image first, and Floor already reads 8 to 10 ms.
5. **Level 1's raster end by pixel footprint (candidate 7).** (a) Not yet: read the raster
   after candidates 3 and 4, then a window arm if it still leads; (b) an arm in the next
   far-field window; (c) drop it. **Recommended: (a).**
6. **Bloom (candidate 5).** (a) The sampled reads as a chore; (b) leave it. **Recommended:
   (a)**, after 1 and 2: it is the smaller gain.

## 7. Owner answers (2026-12-15)

The owner took every recommendation: (a) to questions 1 to 6. The sky term's fold is a chore
now, and the gradient normal computed once is a short perf plan with a spike first; the far
raster's facing draw and indexed quads are one small plan now; no `sky normal face` on
Portable until RADV reads it; High stays at ratio 1; level 1's raster end waits for the far
raster plan's reading; bloom's sampled reads are a chore after the sky term's plan.
