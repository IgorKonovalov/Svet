# 0136: Full-resolution lighting and the filter cut

> **Status:** in-progress (2026-12-09)
> **Created:** 2026-12-09
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md), on the look track; the light path of every scene
> **Related ADRs:** ADR-0113 (proposed with this plan); ADR-0018, 0043, 0055, 0079, 0112
> **Runs:** stacked on Plan 0033 (branch `plan-0136` from `plan-0033` at `acaf9255`); merges into main only after 0033.
> **Source:** the owner, 2026-12-09: "we have way too many problems due to running half lighting resolution"; Plan
> 0033 answer 21 (its bars 2 and 6 move here); main's backlog entry "Prefiltering beyond the far field" (its 7f and
> 7g lines; this plan takes those two lines, the entry's three stores stay for the prefiltering plan).
> **Readings** go in [`logs/0136.md`](logs/0136.md).

## TL;DR

The lighting runs at the render resolution in every profile and the half tier leaves. Phase 1 read it: with full
resolution and no filter the flicker at rest falls to a fifth near, a quarter at middle distance and far, and Floor
at FSR 2's ratio 2 costs no more than today's Floor. It also read the opposite of what ADR-0113 expected for the
white dots: 190 becomes 643. The dots come from the far store's read, which sharpens with the lighting grid and
picks its value by the face the jittered ray lands on; the half grid and the filter were hiding it. So the plan
changes: a short reading (Phase 1b) names the read's fix, the filter leaves every pixel whose light is stored, near
as well as far, and the read is fixed here. Two owner questions are open.

## Context & problem

- **Phase 1** (RTX 3080 Laptop, High, ruins; [`logs/0136.md`](logs/0136.md), `f463fd22`). Changed share at rest,
  near / band / far, %: as built 2.11 / 3.86 / 2.96; full 1.10 / 2.05 / 1.57; filter off 1.38 / 2.85 / 2.53; both
  0.38 / 1.06 / 0.63. The out-of-range metric holds (albedo 0, 0.019, 0.019 of the changed share). Dots at rest and
  on the glide: 190 / 850 as built, 643 / 1614 with both; `heldlit` 31 / 61.
- **Why the dots rise** (the log's "Phase 1 re-read"). A far record's key is `lit_read` at the jittered hit
  (`far_field.wgsl:92`). Its footprint is the lighting pixel's (`sun_term.wgsl:56`), so at full resolution it
  halves: one layer finer (`:415`) and one octave more of the mix toward the hit face's own class (`:336`, `:390`).
  Nothing averages it after: no history in motion (`temporal.wgsl:1156-1161`), its own texel in the composite
  (`composite.wgsl:139-141`). Phase 1's binary predates Plan 0033's 7g (i), which reverted weights that add dots.
- **The filter smooths stored light.** At High no near pixel casts a key ray, 0.03 % a sky ray, none a list light;
  yet the filter costs 7.7 of 36 ms and raises the rest share (near 0.38 to 1.10).
- **The far's rest remainder is the same read**: one jitter phase takes the far to 0.014; the normal and the key
  held together to 0.085, under the near.
- **Cost** (frame ms; RTX loaded, indicative). High: 19 as built, 36 full, 25 both. Floor on the RTX: 10 shipped;
  full at 1.5 16 to 17; full at 2 10.7, 8.8 with the filter off. RADV RENOIR Floor: 79, 135 to 154, 88, 77.
- **Budgets:** `docs/nfr.md` section 2, Floor's lighting (4.0 ms), denoise (2.0 ms) and frame (16.6 ms) lines.
- **The consumer** needs a still image in the dark, where the lamp's and the list lights' rays are traced: the
  filter stays for those pixels. The owner's standing priority is a stable image first (2026-11-03).

## Decision

ADR-0113, with two premises Phase 1 contradicts; its text is revised when the owner answers, and it stays proposed
until the close.

- **Contradicted: "the dots are one half-resolution sample handed whole to a pixel".** Full resolution with no
  filter reads more dots. The selector is in the read; the grid and the filter masked as much as they carried.
- **Contradicted: "the filter stays on the near's traced samples".** At High outdoors the near traces almost
  nothing. The rule stands (a stored read passes around, a traced sample is filtered) but it is per pixel, not
  near against far.
- **Stands:** the lighting grid is the render grid; FSR 2 is the one upscaler; a profile that cannot pay lowers its
  scale (answer 1a: Floor at ratio 2, since 1.5 reads at the frame line and 3.3 times the denoise line).

**The shape** (candidates weighed in the log): (1) full resolution in every profile; (2) a pixel with no traced
sample this frame passes around the filter and is no tap, near or far (question 2); (3) the far read's footprint
and own-face mix take the form Phase 1b reads (question 3). Rejected: full resolution only from Performance up
(answer 1a; Floor at 2 with the filter cut costs under today's); the read anchored at the cell's centre as the
shipped form (a cell is wider than a pixel at each level's start: blocks), read in 1b as the bound only.

## Architecture diagram

```mermaid
flowchart LR
    subgraph render[svet-render, one grid at the render resolution]
        H[hit pass: far read at a fixed footprint] --> L[light pass: rays where traced]
        H --> S[stored reads, near and far: key, sky, emissive]
        L --> T[temporal means]
        T --> A[a-trous: traced pixels only]
        S --> C[composite: its own texel]
        A --> C
        C --> F[FSR 2: the one upscaler]
    end
    F --> O[output]
```

## Implementation phases

Phases 1b to 3 are before the owner's window: CPU and exact tests stay with their phase, image bars and goldens are
Phase 5's. Answer 19 carries over: the window opens only on Phase 3's bars. Phase 1b is taken on the
recommendation (orchestrator, 2026-12-10): a reading, no bar loosened, no scope changed. Phases 2 to 5 wait for
questions 2 and 3.

### Phase 1: The reading, full resolution with the filter on and off
- **Owner skill:** dev
- **What:** Done at `f463fd22`: the out-of-range count, then change, dots, cost, lavapipe, the terms and the rest
  remainder for the four arms. The tables are in the log; its items as written are under "Phase 1 re-read".
- **Files touched:** `apps/flythrough/src/run/far_motion.rs`, `far_read.rs`, `tests/gpu_far_field.rs`, the log.
- **Done when:** the log holds the six tables (it does).

### Phase 1b: The read's form, and what still needs the filter
- **Owner skill:** dev
- **What:** No production code. Merge `plan-0033` (7g (i) is in). Four reading builds of the far read, uncommitted,
  each diff in the log: `fp2` (the footprint two render pixels at any grid), `own0` (no mix toward the own face),
  `fp2own0`, `cell` (`own0` read at the level cell's centre). Then one batch.
- **Files touched:** `docs/plans/logs/0136.md`, `live/p0136-1b.sh`; reading builds of `sun_term.wgsl` and
  `far_field.wgsl` under `live/bin/`.
- **Done when:** the log holds, each with machine, load and commit (no expected figure):
  1. **Dots on the merged tip** (R1's pose, 2555 x 1403, High): as built, full, filter off, both, `heldlit` both;
     at rest and on the glide.
  2. **The four builds at full with the filter off:** dots at rest and on the glide; run1 at rest and on the pan,
     the changed and out-of-range shares by class, beside item 1's both.
  3. **The terms** (Phase 1's `terms`): the share of near pixels with a key ray, a sky ray, a list or lamp ray, at
     Floor in the ruins (run1), and in `--source cave` with `--lamp on` at High and at Floor.
  4. **Cost** (`--profiler-dump`, each arm interleaved with its base twice): Rich on the RTX and Portable on the
     RADV RENOIR as shipped, full at 1.5 and full at 2, the filter on and off; the scopes and lines as Phase 1's.
  5. One line: whether the `atrous` scope steps again in item 4's runs, and in which.
  **The pick is a rule:** Phase 2 builds the form with the lowest sum of rest and glide dots among `fp2`, `own0`
  and `fp2own0`; within a tenth, the earlier in that order. If none reads under item 1's as built, a stop for
  the architect with the tables.

### Phase 2: Full by default, stored light around the filter, the read fixed
- **Owner skill:** dev
- **What:** Every profile's lighting is full; Floor moves to FSR 2's ratio 2 (answer 1a), Rich and Portable where
  1b read a miss at 1.5. `lit_read` takes 1b's form. In `atrous.wgsl` a pixel with no traced sample writes its
  input and weighs 0 as a tap. The half tier stays as the window's before arm (`lighting half` on screen).
- **Files touched:** `crates/svet-render/src/settings.rs`, `frame/settings.rs`, `shaders/atrous.wgsl`,
  `temporal.wgsl` (the moments' kind), `sun_term.wgsl` (`light_px_voxels`, `lit_layer`), `far_field.wgsl`;
  `apps/flythrough/tests/gpu_far_field.rs`, the golden tests' moved hashes.
- **Done when:**
  1. **Exact, lavapipe, `gpu_far_field`, new, about 15 s:** on the open slope at full resolution every pixel with
     no traced sample, near and far, has a composite bit-identical with `lighting.filter` on and off;
     `acaf9255` breaks it.
  2. **Exact, lavapipe, `gpu_far_field`, new, about 15 s:** on the walled slope a traced pixel beside the seam
     holds the same light with the store-lit pixels around it lit and dark (a stored pixel is no tap).
  3. **A property, lavapipe, `gpu_far_field`, new, about 15 s:** in a closed room under the lamp, a pixel in the
     lamp's penumbra differs with `lighting.filter` on and off (the traced light is still filtered).
  4. **Exact, CPU or lavapipe, about 5 s:** the far read at one hit is bit-identical at the half and the full
     grid (its footprint no longer follows the grid), if 1b's pick holds `fp2`.
  5. `a_far_rest_is_still_under_the_jitter_small`, `no_sun_leaks_into_cast_shadow_at_the_seam_small` and 0033's
     bars 3 and 5 pass with no assert changed; each moved golden is named in the log and re-blessed on lavapipe.
  6. **Noisy, a ratio in one batch** (RTX, run1 High at rest, `--profiler-dump`, interleaved twice with Phase 1's
     full arm): `atrous` is at most 1.0 times that arm's; the ratio is logged.
  7. The settings table prints `full` for every profile; the window's HUD shows the lighting mode.

### Phase 3: The bars before the window, and the runner rehearsed
- **Owner skill:** dev
- **What:** One batch of the bars below on Phase 2's binary beside the base binary (the stacked base's code,
  rebuilt), then `live/session0136.sh` rehearsed with `scripts/rehearse-window.mjs`, and one reading in the
  window's shape (windowed size, HUD on, free pacing) of the frame at High and Floor.
- **Files touched:** `live/p0136-bars.sh`, `live/session0136.sh`, `docs/plans/logs/0136.md`.
- **Done when** (noisy: ratios in one batch on the RTX, each margin at least the spread of three base runs):
  1. **Dots** (0033's bar 2; R1's pose, 2555 x 1403, High, noon): at rest and on the glide at most `heldlit`'s
     own count.
  2. **Rest** (0033's bar 6; run1, High, 2000 x 1098): the far's changed share at most 1.25 times the same run's
     near share; near, band and far each at most 0.5 times the base binary's (Phase 1's both read 0.18, 0.27 and
     0.21).
  3. **Motion** (0033's bar 6, restated, answer 1b; run1 pan, run2r walk): the far's out-of-range share at most
     1.25 times the same run's near's, and each class's at most the base binary's. The plain changed share is
     logged.
  4. **Floor's frame** (a guess; RTX and RADV RENOIR, `--profiler-dump`, interleaved twice): at ratio 2 at most
     1.10 times Floor as shipped.
  5. A miss: the tables, one stop for the architect. All pass: the rehearsal sheet has no loud line; the window
     is not opened.

### Phase 4: The owner's window
- **Owner skill:** human
- **What:** `live/session0136.sh`, one run a binary and source, the arms as keys inside it: the ruins at High and
  at Floor, at rest, on a turn and on a walk, at 0033i's poses; the cave under the lamp at Floor. Floor carries
  the before arm (half at 1.5) because its scale is a judgment call: steadier light against softer geometry.
- **Files touched:** none.
- **Done when:** the owner has said, for High and for Floor, whether the dots and the flicker at rest, on the
  turn and on the walk are gone near, at middle distance and far, and has picked Floor's arm. His words go in the
  log; a fault he names is a brief by amendment.

### Phase 5: The half tier leaves; bars, goldens and the tip's readings
- **Owner skill:** dev
- **What:** The removals of "What this removes", against Phase 4's picks. Phase 3's bars become tests where exact
  and a `mod reading` where noisy. One batch of absolute readings at the tip.
- **Files touched:** `crates/svet-render/src/frame/` (`settings.rs`, `mod.rs`, `apply.rs`, `encode.rs`),
  `settings.rs`, `shaders/composite.wgsl`, `atrous.wgsl`, `gradient.wgsl`, `temporal.wgsl`, `common.wgsl`;
  `apps/flythrough/src/cli/`, `hud/modes.rs`, `run/`; the tests that name the tier; `docs/flythrough.md`.
- **Done when:**
  1. `LightingResolution` and `--lighting` are gone: `flythrough --lighting half` exits with the gone-since
     message; `node scripts/check-budgets.mjs` exits 0 with no cap raised.
  2. **Exact, lavapipe, `gpu_far_field`, about 15 s:** at rest under the jitter the composite's light at every
     hit pixel is the filter target's texel at that pixel (no pixel takes a neighbour's light).
  3. Every default golden is re-blessed once on lavapipe, each named in the log;
     `half_resolution_dark_cave_golden_stays_near_the_full_one` leaves.
  4. **The tip's batch** (RTX and RADV RENOIR, quiet, exclusive lock; forest, hills, ruins, the cave under the
     lamp; Floor and High): the frame and the light, temporal, a-trous and FSR 2 scopes beside `nfr.md` section
     2's lines, in the log for the close; the `atrous` scope's steps, if they recur, named with their runs. A
     Floor line missed on the RTX is disclosed with its scope, not tuned here.
  5. The gate tier passes under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`.

## Data shapes

No new type, buffer or format. The lighting targets are sized as the hit buffer; `Params::light_scale`,
`light_offset` and `prev_light_offset` leave the uniform (its layout test moves).

## Budgets

- **Measured, indicative** (Phase 1, `f463fd22`; RTX 3080 Laptop loaded, RADV RENOIR; the log's item 3). Floor at
  ratio 2 with the filter off: frame 8.8 to 10.8 ms on the RTX against 9.8 to 10.8 as shipped, 76.5 to 78.2 on the
  RENOIR against 79.3 to 79.9. Denoise there is the temporal pass alone, 2.2 to 2.7 ms on the RTX against the
  2.0 line (as shipped 1.9 to 2.9); lighting 1.1 to 1.5 against 4.0. The RENOIR misses the frame in every arm,
  shipped too.
- **High** has no gate: 19 ms as built, 25 with both switches on the RTX (1.3 times).
- **A guess:** the pass-around costs the filter's dispatch with an early out a stored pixel; Phase 2's item 6
  and Phase 3's item 4 read it.
- **VRAM** (`nfr.md` section 3, measured): `frame_bytes` at Floor 274.1 MB shipped, 338.3 at full and 1.5, 237.9
  at full and 2; at High 508.7 to 661.7 MB (+153.0).
- **The close** reads Phase 5's batch into `docs/nfr.md` section 2 and `docs/nfr/02-frame-budget.md`.

## Risks & open questions

- **No form of the read reaches bar 2.** No arm has met `heldlit`'s count yet (0033's best read 135). Then 1b's
  stop, and the bar's form is an owner question.
- **A scene whose near is traced** (the cave under the lamp) keeps the filter's cost at full resolution: 1b's
  item 3 and the tip's batch read it; Floor's scale answers it.
- **The `atrous` scope steps** by doublings in blocks of about six frames in some runs while `temporal` stays
  flat; the iteration count is fixed per frame (`frame/encode.rs:940`). Unexplained; 1b and the tip log it.
- **Shared shaders with Plan 0033**, whose 7g has landed and which still runs its later briefs in
  `hit.wgsl`, `far_field.wgsl`, `temporal.wgsl`, `composite.wgsl` and `atrous.wgsl`. This lane merges
  `plan-0033` at each phase start, re-reads paths, and merges into main only after 0033 closes. 0033's Phase 10
  writes its bars against the grid it has then; if 0136 is approved, Phase 10's bars 2 and 6 are this plan's.
- **Plan 0133** (approved) removes the light history from `temporal.wgsl` and `atrous.wgsl` (`far_rest`,
  `light_history_far`). Whichever lands second re-reads; neither waits.
- **The far's remainder at rest** (1.64 times the near with both switches) is the read at the jittered hit:
  Phase 2's form of the read is its mechanism, Phase 3's item 2 its bar.
- **Rule D's mean of the far key and 11j's exact rest test** stand: the temporal pass still owns the key.
- **Lavapipe wall time:** four times the lighting pixels in every GPU test; Phase 2 logs the gpu tier's wall time
  against `nfr.md` section 7's soak line.
- No determinism, threading or GPU-feature change: no new binding, format or limit.

## What this plan does NOT do

- The prefiltered normal for the middle band, coverage mips, distant crowns: the prefiltering plan (backlog).
- The near sun's visibility as a baked fraction, fewer rays, FSR 2's history length: the same plan.
- A change to ADR-0112's store or its bake; of its read, only the footprint and the own-face mix (question 3).
  The horizon against the near's ray (0033's bar 4).
- The a-trous filter's removal where a sample is traced, or a change of its iterations.
- A Windows run, a baseline-card reading (not acquired).

## What this removes

- `LightingResolution`, `RenderSettings::lighting_resolution` and its row, `--lighting`, the menu's toggle,
  `set_resolution`; `HALF_OFFSET`, `Params::light_scale` and the two light offsets, `full_px`, `on_light_grid`.
- `composite.wgsl`'s `downsample` entry and `lit_at`'s four taps with the `(n . n')^32 * exp(-plane)` weights.
- The a-trous filter on every store-lit pixel, `far_rest` with it, and the read's mix toward the own face if
  1b picks `own0`. Phase 1b's four reading builds are never committed.
- `half_resolution_dark_cave_golden_stays_near_the_full_one`; the half tier's arms in the cli, HUD and run tests.
- Brief 7g (ii) is never built (0033 answer 21).
- **Net lines, a guess:** minus 400 to 700 (WGSL about minus 100, Rust and tests the rest; Phase 1's count adds
  about 60 behind the `far-read` feature). The close reads `scripts/loc.mjs`.

**Knob growth:** none added. Net minus one settings row and minus one fly-through flag; no `Lighting` field. The
approval raises no cap in `scripts/budgets.json`; Phase 5 lowers none (a close's call).

## Owner answers

1. **2026-12-09 (owner, relayed by the orchestrator; the recommended option of each question).** The plan is
   approved. (a) Floor: if full lighting at FSR 2's ratio 1.5 misses its lines in Phase 1, Floor runs full
   lighting at ratio 2, judged against today's Floor in the window; half is not kept as an exception. (b) The
   motion bars count the out-of-range share; the plain changed share is logged. (c) Phase 1 starts now, beside
   Plan 0033's brief 7g (iii); Phases 2 on wait for 7g to land on `plan-0033`.

## Owner questions

Recommended option first. Not taken: each changes the plan's scope.

2. **The filter leaves every pixel whose light is stored, near as well as far.** (a) Yes: the filter runs only
   where a ray was cast this frame (the lamp, list lights, a stale sky cell). At High outdoors that is almost no
   pixel; the rest flicker near reads 0.38 against 1.10 with the filter, and Floor costs under today's. (b) As
   approved, the near stays filtered: Floor at ratio 2 reads 1.10 times today's on the slow adapter.
3. **The far store's read is fixed in this plan.** (a) Yes: its footprint and own-face mix take the form Phase 1b
   reads; without it the plan as approved reads 643 dots against 190. (b) The read stays and the dots bar moves
   to the prefiltering plan: this plan would ship more dots than today.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-10 | architect, on the recommendation (orchestrator) | 1b (new) | Phase 1 contradicts ADR-0113's dots premise, so a reading of the far read's form and of what still needs the filter runs before Phase 2. |
| 2026-12-10 | architect; waits for questions 2 and 3 | 2 to 5 | Stored light passes around the filter near and far, the far read takes 1b's form, Floor's frame gains a bar; the reasoning is the log's "Phase 1 re-read". |

## Implementation log

> Written by `dev`. Readings go to [`logs/0136.md`](logs/0136.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: The reading | dev | done; readings in the log (RTX, RENOIR, lavapipe); deviations in the log's Phase 1 | 0cfe0c30 (tools, wip), committed with this row |
| 1b: The read's form | dev | read; the pick rule's branch is a stop for the architect (no form under as built's 674 dots; `fp2` 921); readings and deviations in the log's Phase 1b | committed with this row |
| 2: Full by default, stored light around the filter | dev | not started; waits for questions 2 and 3 | |
| 3: The bars and the rehearsal | dev | not started | |
| 4: The owner's window | human | not started | |
| 5: The half tier leaves | dev | not started | |

### Notes

### Close triggers
