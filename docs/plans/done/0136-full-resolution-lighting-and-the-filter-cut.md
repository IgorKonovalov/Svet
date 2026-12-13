# 0136: Full-resolution lighting and the filter cut

> **Status:** done (2026-12-13): the lighting runs at the render resolution on every profile and the half tier is gone; Floor's denoise line is an open miss outdoors on the RTX, disclosed
> **Created:** 2026-12-09
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), on the look track; the light path of every scene
> **Related ADRs:** ADR-0113 (proposed with this plan); ADR-0018, 0043, 0055, 0079, 0112
> **Runs:** branch `plan-0136`, on main since Plan 0033 merged (2026-12-11); the base binary is main's render code.
> **Source:** the owner, 2026-12-09: "we have way too many problems due to running half lighting resolution"; Plan
> 0033 answer 21 (its bars 2 and 6 move here); main's backlog entry "Prefiltering beyond the far field" (its 7f and
> 7g lines; this plan takes those two lines, the entry's three stores stay for the prefiltering plan).
> **Readings** go in [`logs/0136.md`](../logs/0136.md).

## TL;DR

The lighting runs at the render resolution in every profile and the half tier leaves. Phases 1 and 1b read it: at
full resolution with no filter the flicker at rest falls to about a fifth, near and far, and Floor's settings at
FSR 2's ratio 2 cost 0.88 to 0.96 of today's. The white-dot count goes the other way, 8 a frame today and 43, and
none of 1b's four forms of the far read brings it back under today's; the best, the read at today's two-pixel
footprint, reads 14. The re-read says why. The count is of bright specks in one frame, standing ones included, so
it falls with every blur laid on the far's light; its reference, `heldlit`, is a far field with no shading at
all. No read reaches that without blurring away what this plan sharpens. The owner took the recommended answer to all three questions (answer 2). Phase 3 read every near and band bar and Floor's frame met; the far reads
0.53 of today's at rest against a bar of 0.5 and stands over the near, where the scene and the far field
changed under the bars since 1b (the log's "Phase 3 re-read"). The owner took (a) on questions 5 and 6
(answer 3): the far at rest is held to at most today's, which it meets, and the far-against-near bar moves to
Plan 0137. Phase 3 is done on its readings and the window is next.

## Context & problem

- **Phase 1** (RTX 3080 Laptop, High, ruins; [`logs/0136.md`](../logs/0136.md), `f463fd22`). Changed share at rest,
  near / band / far, %: as built 2.11 / 3.86 / 2.96; full 1.10 / 2.05 / 1.57; filter off 1.38 / 2.85 / 2.53; both
  0.38 / 1.06 / 0.63. The out-of-range metric holds (albedo 0, 0.019, 0.019 of the changed share). Dots at rest and
  on the glide: 190 / 850 as built, 643 / 1614 with both; `heldlit` 31 / 61.
- **Phase 1b** (RTX, the merged tip `aefe8861`; the log's "Phase 1b"). Dots at R1's pose, summed over 16 frames
  at rest / 60 on the glide: as built 122 / 552; full 304 / 982; filter off 172 / 614; both 686 / 1217; `fp2`
  227 / 694; `own0` 298 / 863; `fp2own0` 238 / 692; `cell` 281 / 884; `heldlit` 23 / 23, with both 29 / 15.
  run1's changed share at rest, near / band / far, %: as built 2.04 / 3.67 / 2.72; both 0.36 / 1.46 / 0.61;
  `fp2` 0.30 / 0.88 / 0.53. Out of range on the pan: as built 0.550 / 0.949 / 0.445; `fp2` 0.093 / 0.267 / 0.084.
- **What a dot is** (the log's "Phase 1b re-read"; `far_dots.rs`). A far display pixel, after FSR 2 and its
  sharpening, at least 48 of 255 brighter than every pixel on the edge of the 5 x 5 square around it, in one
  frame. No frame is compared with another: at rest the same pixels count frame after frame (as built 7 or 8
  in each of 16). About half sit on a depth edge. The arms order by the blur on the far's lit value: none 43 a
  frame, two pixels 14, the half grid's upsample 11, the filter 8, a constant 1.4.
- **What `heldlit` holds.** Every far record takes the normal +z (`far_field.wgsl:98-101`) and the key's lit
  value is that normal's cosine (`temporal.wgsl:1159-1160`): one number for the whole far field. It removes the
  light's variation in space, so no grid or filter changes its count. It is the reference with no shading, not a
  mechanism.
- **What the bar waits on.** `own0` and `cell` leave the dots, so the carrier is neither the face pick nor the
  jitter but the store's own contrast at a cell one to two pixels wide, and coverage at depth edges, which the
  read does not have: the prefiltering plan's.
- **The filter smooths stored light.** In the ruins at Floor no near pixel casts a key ray, 0.05 % a sky ray,
  none a list light, and 19 % still carry a variance: stored reads moving with the jitter. In the cave the lamp
  lights 57 to 59 % of the pixels and 0.001 % carry a variance, so at rest the filter passes almost nothing there.
- **Cost** (1b, frame over as shipped in the same pass). Rich on the RTX: full at 1.5 1.58 to 1.69, with the
  filter off 1.23 to 1.30; full at 2 1.13 to 1.37, with the filter off 0.88 to 0.90. Portable on the RADV
  RENOIR: 1.64 to 1.65, 1.38 to 1.40; 1.09 to 1.11, 0.96.
- **Phase 3's far** (the log's "Phase 3 re-read"). Since 1b's tree the ruins took Plan 0115's vegetation with
  its far copies and the far field Plan 0033's Phases 9 and 10: the far's changed share at rest rose in both
  binaries (base 2.72 to 3.69, the tip's form 0.53 to 1.96) and `heldlit`, the far with no shading, reads 555
  dots a frame where it read 1.4. This plan changes two things at a far pixel, the grid its light is read on
  and the filter, which it now passes around (`--filter off` reads the tip's far the same); the read's
  footprint is today's. At rest the far's key is a running mean (`temporal.wgsl`, the still blend);
  what has no mean ahead of FSR 2 is the albedo and the shading normal at the jittered hit.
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
is two render pixels at any grid, today's (1b's `fp2`), and the dots bar waits for the far's prefilter (question
3). Rejected: full resolution only from Performance up (answer 1a); the read with no own-face mix (`fp2own0`
gains nothing on `fp2`: 930 dots against 921, the band at rest 1.007 against 0.880); the read at the cell's
centre (`cell`: 281 and 884 dots, and blocks); a footprint of the ring's five pixels (it meets the dots bar by
blurring the far's shading away).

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
recommendation (orchestrator, 2026-12-10): a reading, no bar loosened, no scope changed. Phases 2 to 5 are
written for the recommended answers, which the owner took (answer 2).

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

### Phase 2: Full by default, stored light around the filter, the read's footprint
- **Owner skill:** dev
- **What:** Every profile's lighting is full; Floor, Portable and Rich move to FSR 2's ratio 2 (answer 1a).
  `light_px_voxels` reads two render pixels at any grid (1b's `fp2`). In `atrous.wgsl` a pixel with no traced
  sample writes its input and weighs 0 as a tap. The half tier stays as the window's before arm.
- **Files touched:** `crates/svet-render/src/settings.rs`, `frame/settings.rs`, `shaders/atrous.wgsl`,
  `temporal.wgsl` (the moments' kind), `sun_term.wgsl` (`light_px_voxels`);
  `apps/flythrough/tests/gpu_far_field.rs`, the golden tests' moved hashes.
- **Done when:**
  1. **Exact, lavapipe, `gpu_far_field`, new, about 15 s:** on the open slope at full resolution every pixel with
     no traced sample, near and far, has a composite bit-identical with `lighting.filter` on and off;
     `acaf9255` breaks it.
  2. **Exact, lavapipe, `gpu_far_field`, new, about 15 s:** on the walled slope a traced pixel beside the seam
     holds the same light with the store-lit pixels around it lit and dark (a stored pixel is no tap).
  3. **A property, lavapipe, `gpu_far_field`, new, about 15 s:** in a closed room under the lamp, a pixel in the
     lamp's penumbra differs with `lighting.filter` on and off (the traced light is still filtered).
  4. **Exact, lavapipe, `gpu_far_field`, new, about 15 s:** on the open slope the hit buffer's far records
     (normal and lit value) are bit-identical at `lighting half` and `full` (the footprint no longer follows the
     grid).
  5. `a_far_rest_is_still_under_the_jitter_small`, `no_sun_leaks_into_cast_shadow_at_the_seam_small` and 0033's
     bars 3 and 5 pass with no assert changed; each moved golden is named in the log and re-blessed on lavapipe.
  6. **Noisy, a ratio in one batch** (RTX, run1 High at rest, `--profiler-dump`, interleaved twice with Phase 1's
     full arm): `atrous` is at most 1.0 times that arm's; the ratio is logged.
  7. The settings table prints `full` for every profile; the window's HUD shows the lighting mode
     (`lighting half` or `full`).

### Phase 3: The bars before the window, and the runner rehearsed
- **Owner skill:** dev
- **What:** One batch of the bars and readings below on Phase 2's binary beside the base binary (the stacked
  base's code, rebuilt), then `live/session0136.sh` rehearsed with `scripts/rehearse-window.mjs`, and one reading
  in the window's shape (windowed size, HUD on, free pacing) of the frame at High and Floor.
- **Files touched:** `live/p0136-bars.sh`, `live/session0136.sh`, `apps/flythrough/src/run/far_dots.rs` (the
  standing share), `docs/plans/logs/0136.md`.
- **Done when** (noisy: ratios in one batch on the RTX. A bar's margin is its allowance: the tip passes where
  its worst run is at most the bar's multiple of the base runs' mean plus the spread of the three base runs):
  1. **Dots, a reading under question 3 (a)** (R1's pose, 2555 x 1403, High, noon; Phase 2's binary, the base
     and `heldlit`): a frame, at rest and on the glide; at rest the share standing (a dot at the same display
     pixel the frame before); the same at `--sharpen 0`. No expected figure. As approved this is a bar at
     `heldlit`'s count, which no arm built meets (1.4 a frame against 7.6 to 43).
  2. **Rest** (run1, High, 2000 x 1098): near and band each at most 0.5 times the base binary's changed
     share (read: 0.28 and 0.40). The far's changed share and its out-of-range share are each at most the
     base's (answer 3, question 5 (a); read: 0.53 and 0.19 of the base's). The far's out-of-range share
     against the same run's near's is logged, no bar (read: 3.0 times).
  3. **Motion** (answer 1b; run1 pan, run2r walk): each class's out-of-range share at most the base binary's.
     The far's against the same run's near's is logged, no bar (read: 2.1 times on the pan, 0.25 on the
     walk), and so is the plain changed share. Read: every class passes on both; the walk's band reads 0.347
     to 0.359 under every base run's 0.474 to 0.727. Plan 0033's bar 6, the far at most 1.25 times the near,
     is Plan 0137's (answer 3, question 6 (a)), restated there by term against its reference image.
  4. **Floor's frame** (RTX and RADV RENOIR, `--profiler-dump`, interleaved twice): at ratio 2 at most 1.10
     times Floor as shipped (1b read Rich at 0.88 to 0.90 and Portable at 0.96).
  5. **The cave, a reading** (`--source cave --lamp on`, Floor, at rest and on a walk, `lighting.filter` on and
     off): the changed and out-of-range shares, logged with one sentence on whether the lamp's light differs.
  6. A miss: the tables, one stop for the architect. All pass: the rehearsal sheet has no loud line; the window
     is not opened. Read: as first written three far bars missed (item 2's far at 0.53 against 0.5 and its
     far against near at 3.0 times, item 3's far against near on the pan at 2.1 times). Under answer 3 items 2
     and 3 pass on the same readings: the phase is done, with no further arm or batch.

### Phase 4: The owner's window
- **Owner skill:** human
- **Opens on Phase 3's readings as they are** (answer 3), with no further batch.
- **What:** `live/session0136.sh`, the arms as keys: the ruins at High and Floor, at rest, on a turn and a walk,
  at 0033i's poses and R1's; the cave under the lamp at Floor. Both carry the before arm (`lighting half`; Floor
  at 1.5) as judgment calls: High's standing dots against shimmer, Floor's steadier light against softer geometry.
- **Files touched:** none.
- **Done when:** the owner has said, for High and for Floor, whether the dots and the flicker at rest, on the
  turn and on the walk are gone near, at middle distance and far, whether the far's dots at High are a fault
  beside today's, and has picked Floor's arm. His words go in the log; a fault he names is a brief by amendment.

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
     Floor line missed on the RTX is disclosed with its scope, not tuned here. Every run's quiet stamp reads
     no CPU cap or labels its cell as capped (Phase 3's later parts ran capped at 3.3 GHz); a capped cell's
     CPU-side figures are indicative.
  5. The gate tier passes under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`.
  6. **Exact, lavapipe, `gpu_settings_rows`, about 30 s:** the settings rows walk passes with `INERT` as it is
     and its 20-pixel floor unchanged. `look.far_normal`'s test value (`settings.rs` `look_test_value`) is the
     band off, `[0, 0]`, from a band on and the default band from off; the walk's `OUT` comment names ratio 2's
     96 x 54. Under 20 pixels there is a stop, not an `INERT` line (the log's "Phase 5 re-read").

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
- **Measured, indicative** (1b, `aefe8861`, full at ratio 2 with the filter off): Rich on the RTX 8.8 ms against
  9.8 to 10.0 as shipped, denoise 2.2 against the 2.0 line (as shipped 1.9 to 2.0; with the filter 4.1 to 5.0);
  Portable on the RENOIR 32.3 against 33.5 to 33.8.
- **A guess:** the pass-around costs the filter's dispatch with an early out a stored pixel; Phase 2's item 6
  and Phase 3's item 4 read it.
- **VRAM** (`nfr.md` section 3, measured): `frame_bytes` at Floor 274.1 MB shipped, 338.3 at full and 1.5, 237.9
  at full and 2; at High 508.7 to 661.7 MB (+153.0).
- **The close** reads Phase 5's batch into `docs/nfr.md` section 2 and `docs/nfr/02-frame-budget.md`.

## Risks & open questions

- **The dots bar is out of this plan's reach** (question 3). Its reference has no shading; the grid, the filter's
  scope and the read's footprint only move the count with the blur. Not read: how many dots a supersampled
  reference holds, and what the sharpening adds (Phase 3 reads the second).
- **More standing dots than today** at High (`fp2` 14 a frame against 8 at R1's pose) is what question 3 (a)
  ships; the window judges it beside today's.
- **The cave under the lamp** keeps the filter's cost at full resolution while its variance there reads near 0
  at rest: Phase 3's item 5 and the tip's batch read it. The filter's removal there is not this plan's.
- **Lavapipe's small scene** read the near stiller with the filter (Phase 1): Phase 2's exact tests settle it.
- **The `atrous` scope steps** by doublings in blocks of about six frames in some runs while `temporal` stays
  flat; the iteration count is fixed per frame (`frame/encode.rs:940`). Unexplained; 1b and the tip log it.
- **The far's bars read a scene that moved** (answer 3): a ratio against the base holds through a scene
  change only where the arm's part is the whole of the count, and the far's count now holds a part both
  binaries share. So the far at rest is held to today's, not to half of it, and the far against the near is
  Plan 0137's bar. How large the shared part is, by term, is unread here; 0137's Phase 1 reads it on this tip.
- **Plan 0033** is merged and closed; its bars 2 and 6 are this plan's (answer 21).
- **Plan 0133** (approved) removes the light history from `temporal.wgsl` and `atrous.wgsl` (`far_rest`,
  `light_history_far`). Whichever lands second re-reads; neither waits.
- **The far's remainder at rest** (1.75 times the near's changed share with `fp2`, 0.5 times its out-of-range
  share) is the read at the jittered hit: question 4, Phase 3's item 2.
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
- The a-trous filter on every store-lit pixel and `far_rest` with it; the grid's factor in `light_px_voxels`.
  The read's mix toward the own face stays (`own0` gains nothing). Phase 1b's reading builds are never committed.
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

2. **2026-12-10 (owner, "go recommended", relayed by the orchestrator).** Questions 2, 3 and 4 take (a): stored
   light passes around the filter near and far; the far read is `fp2` and the dots bar goes to the prefiltering
   plan, the dots logged here and shown in the window beside today's; the rest bar compares far with near by the
   out-of-range share. Phases 2 to 5 stand as amended on 2026-12-10.

3. **2026-12-12 (owner, relayed by the orchestrator; the recommended option of each).** Question 5 (a): the far
   at rest is held to "at most today's", its changed share and its out-of-range share each at most the base's
   (read 0.53 and 0.19, a pass); near and band keep "at most half". Question 6 (a): the far-against-near bar
   (Plan 0033's bar 6) moves to Plan 0137, restated there by term against its reference image; here the ratio
   is logged and "each class at most today's" stays. Phase 3 is done; Phase 4 opens on its readings.

## Owner questions (answered: answer 3)

Recommended option first. Not taken: each loosens a bar or moves one out of the plan. Readings: the log's
"Phase 3" and "Phase 3 re-read".

5. **The far at rest reads 0.53 of today's against a bar of 0.5; near and band read 0.28 and 0.40.**
   The bar's 0.5 was set from 1b's reading of 0.19 on a scene that has since gained far vegetation and a
   re-meshed far field; both binaries' far rose with it. The plan's two changes at a far pixel, the grid and
   the filter's leave, are in the 0.53; nothing else of this plan can move it.
   (a) The far at rest is held to "at most today's": its changed share and its out-of-range share at most
   the base's (read: 0.53 and 0.19). Near and band keep "at most half". The 0.53 is logged and the window
   shows the far beside today's.
   (b) One more reading before the window, no new code: Phase 1's item 6 on both binaries (the far's changed
   pixels less those that also change under `heldlit`, the far with no shading), and the 0.5 is judged on
   that part. One short batch; a second stop if it misses.
   (c) The bar stays: the plan stops at Phase 3 until the far's own shimmer has a mechanism (no plan holds
   one today; Plan 0137 changes neither ADR-0112's store nor its read).
6. **The far against the near, by the out-of-range share: 3.0 times at rest and 2.1 on the pan against a bar
   of 1.25; 0.25 on the walk, which passes.**
   Against today's the tip's far reads 0.19 at rest, 0.43 on the pan and 0.38 on the walk; the near fell
   further (0.07 and 0.24), so the ratio between them rose. The bar came from Plan 0033 (its bar 6) and
   measures the far field against the near, not this plan's change.
   (a) The bar moves to Plan 0137 with the dots bar, restated there against its reference image by term
   (its Phase 1 reads this plan's tip); here the ratio is logged and "each class at most today's" stays,
   which every class meets at rest, on the pan and on the walk.
   (b) The bar stays here as a reading the window must answer: Phase 4's done-when gains "the far is no
   worse than the near at rest and on the turn", and a "no" is a brief by amendment.
   (c) The bar stays as written: the plan stops at Phase 3, as in 5 (c).

## Owner questions (answered: answer 2)

Recommended option first. Not taken: each changes the plan's scope or a bar. Readings: the log's "Phase 1b" and
"Phase 1b re-read".

2. **The filter leaves every pixel whose light is stored, near as well as far.**
   (a) Yes: the filter runs only where a ray was cast this frame (the lamp, list lights, a stale sky cell). In the
   ruins at Floor that is 0.05 % of the near pixels; what the filter blurs there is stored light. Near flicker at
   rest 0.36 % against today's 2.04; Floor, Portable and Rich at ratio 2 cost 0.88 to 0.96 of today's.
   (b) The near stays filtered, as approved: 1.09 to 1.37 times today's at ratio 2, denoise 4.1 to 5.0 ms against
   the 2.0 line, near flicker 1.10 (Phase 1).
   The dots do not decide this one: they are far pixels, which pass around the filter in both.
3. **The far dots: the bar moves to the prefiltering plan; this plan keeps the read at today's footprint.**
   No form of the read reaches today's count (122 at rest, 552 on the glide; the best, `fp2`, 227 and 694), and
   none can reach `heldlit`'s 23 short of blurring the far's shading away: the count is of bright specks in one
   frame, standing ones included, and `heldlit` is the far with no shading.
   (a) Phase 2 builds `fp2` (686 dots become 227; the far's shimmer on the pan a fifth of today's, 0.084 against
   0.445). The bar "at most `heldlit`'s count" goes to the prefiltering plan with the mechanism it needs (coverage
   at depth edges); here the dots are logged and shown in the window beside today's. This ships about 14 standing
   dots a frame at High where today has 8.
   (b) The far records stay under a spatial filter at full resolution: not read (one more reading before Phase
   2); it gives back far flicker and the filter's cost, and reverses ADR-0113's item 3.
   (c) The bar stays and the plan stops until the prefiltering plan lands.
4. **The rest bar compares the far with the near by the out-of-range share, as the motion bars do (answer 1b).**
   (a) Yes: with `fp2` the far reads 0.002 % against the near's 0.004 (today 0.198 and 0.232); "each class at
   most half of today's changed share" stays (read: 0.15, 0.24, 0.19).
   (b) As approved, the far's changed share at most 1.25 times the near's: every form reads 1.69 to 1.76 (today
   1.34) because the near fell to a seventh and the far to a fifth; the plan stops there too.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-10 | architect, on the recommendation (orchestrator) | 1b (new) | Phase 1 contradicts ADR-0113's dots premise, so a reading of the far read's form and of what still needs the filter runs before Phase 2. |
| 2026-12-10 | architect; owner answer 2 | 2 to 5 | Stored light passes around the filter near and far, the far read takes 1b's form, Floor's frame gains a bar; the reasoning is the log's "Phase 1 re-read". |
| 2026-12-10 | architect, taken on the recommendation, orchestrator, 2026-12-10 | 2, 3 | On 1b's stop: Phase 2's item 4 loses its "if" (the footprint must be named once the grid's factor leaves, and two render pixels is today's read); Phase 3 logs the dots a frame with the standing share and at `--sharpen 0`, and the cave with the filter on and off. No bar loosened, no scope changed. |
| 2026-12-10 | architect; owner answer 2 | 2 to 4 | On 1b's stop: the dots bar becomes a reading (question 3), the rest bar's far against near takes the out-of-range share (question 4), Floor, Portable and Rich move to ratio 2 together, High gains the before arm; the reasoning is the log's "Phase 1b re-read". |
| 2026-12-12 | architect, taken on the recommendation, orchestrator, 2026-12-12 | 3, 5 | On Phase 3's stop: a bar's margin is written out as its allowance, so the walk's band passes as read; the three far misses stand until questions 5 and 6; the tip's batch runs uncapped. No bar loosened, no scope changed; the reasoning is the log's "Phase 3 re-read". |
| 2026-12-12 | architect; owner answer 3 | 3, 4 | Questions 5 (a) and 6 (a): the far at rest is held to at most today's by the changed and the out-of-range share; the far-against-near bar leaves for Plan 0137 and the ratio is logged; Phase 3 passes on its readings and Phase 4 opens on them. |
| 2026-12-13 | architect, taken on the recommendation, orchestrator, 2026-12-13 | 5 | On Phase 5's stop: the walk's `look.far_normal` reads 0 because Phase 2's ratio 2 renders the walk at 96 x 54, where every hit is under the band's `lo` at the default and at the test value alike. The row is live; its test value becomes the band off (done-when 6). No bar loosened, no scope changed, `INERT` untouched; the reasoning is the log's "Phase 5 re-read". |

| 2026-12-13 | architect at the close, taken on the recommendation, orchestrator, 2026-12-13 | 5 | Done-when 4's "a capped run is run again" becomes "a capped cell is labelled": the stale 3.30 GHz cap came and went all day and the owner's rule of 2026-12-13 is that a capped CPU never blocks work. The 13 capped cells of the tip's batch stand, labelled; their GPU scopes are the reading, their wall figures indicative. No bar loosened; the uncapped wall read is a backlog item. |

## Implementation log

> Written by `dev`. Readings go to [`logs/0136.md`](../logs/0136.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: The reading | dev | done; readings in the log (RTX, RENOIR, lavapipe); deviations in the log's Phase 1 | 0cfe0c30 (tools, wip), committed with this row |
| 1b: The read's form | dev | read; the pick rule's branch is a stop for the architect (no form under as built's 674 dots; `fp2` 921); readings and deviations in the log's Phase 1b | committed with this row |
| 2: Full by default, stored light around the filter | dev | done; items 1 to 7 met (lavapipe exact tests, the soak set, `atrous` 0.15 of the base on the RTX, the settings table); 21 goldens re-blessed; deviations in the log's Phase 2 | 07b4d739 (wip), committed with this row |
| 3: The bars and the rehearsal | dev | read; a miss, one stop for the architect (done-when 6): rest's far 0.53 of the base (bar 0.5) and its far against near 3.0 times, the pan's far against near 2.1 times, the walk's band margin within the base's spread; Floor's frame 0.88 to 1.00 of shipped on both adapters; the runner rehearsed with no loud line, the window not opened; readings and the merges in the log's Phase 3 | 7ba92bcb |
| 4: The owner's window | human | held 2026-12-12; the owner's words in the log's Phase 4: no shimmer and no dots at High, full better than half; Floor keeps full lighting at ratio 2 (not kept: half at 1.5); the cave good; one fault named for this plan, black holes in the far land at full lighting at R1's pose | 78e28954 |
| 5: The half tier leaves | dev | done but for one clause; done-whens 1, 2, 3 and 6 met on lavapipe (the tier and `--lighting` gone, the composite test 0 of 6985, 19 goldens re-blessed and named, the walk passes with `look.far_normal` at 16183 pixels); done-when 4's 16 cells are in the log, 13 of them read under the 3.3 GHz CPU cap (its no-cap clause not met for those, on the orchestrator's instruction); Floor's denoise line missed on the RTX outdoors (3.3 to 3.4 ms against 2.0, the temporal scope), disclosed, not tuned; done-when 5 (the gate tier) is the close review's; deviations and readings in the log's Phase 5 | d7f450cd, 5a7c09b2 (wip), 76228856 and 67ed9da6 (the merges of main `87f83fa2` and `318886a6`), 36992002 (the walk's test value), committed with this row |

### Notes

- Phase 4's named fault (black holes in the far land at full lighting, R1's pose, High) was read
  headless after the window and not reproduced as a difference between the arms: unfilled, both
  arms draw the same black; settled, neither draws any (the log's "After the window"). No code
  changed for it. The merge of main `16f3da76` is `c66e1452`.

- Phase 5, done-when 4: 13 of the 16 tip cells read under the 3.3 GHz CPU cap, against the
  clause "a capped run is run again" (the cap came and went through 2026-12-13; the orchestrator's
  instruction was to take the cells in the machine's state and label them). The three uncapped
  cells are the RTX's Floor forest, hills and ruins. An uncapped re-read of the CPU-side figures
  is not taken.
- Phase 5, the Floor denoise line (`nfr.md` section 2, 2.0 ms) is missed on the RTX in the forest,
  the hills and the ruins: 3.3 to 3.4 ms, 3.0 to 3.2 of it the temporal scope. Not tuned.
- Phase 5, done-when 5 (the gate tier) is not run in the lane (lane rule 4).
- The merge of main `318886a6` is `67ed9da6`; three `gpu_frame` exact counts moved by both sides'
  removals (the log's Phase 5 item 7). The whole gpu tier of `flythrough` and `svet-render` ran
  in one shared hold of 2152 s there, over lane rule 6's 20 minutes.
- Followups noticed, not acted on: `frame/settings.rs`'s doc of `light_history_far` and
  `gpu_far_field.rs`'s `STAIR_OFF_HASH` doc still name `atrous.wgsl` `far_rest`, which this plan
  removed; `INERT`'s reason for `lighting.key_cover` says "at 128 wide" (the walk renders 96).

### Close triggers

- **What shipped:** the lighting at the render resolution on every profile (Floor, Portable and
  Rich at ratio 2), stored light passing around the a-trous filter, the far read's two-pixel
  footprint; `LightingResolution`, `--lighting`, the `downsample` pass and `far_rest` removed.
- **Public API changed:** removed `LightingResolution`, `RenderSettings::lighting_resolution`
  and its row, `Frame::set_resolution`, `--lighting` (refused with a gone-since message).
- **Budget readings:** the log's Phase 5 item 4, 16 cells on `67ed9da6` (RTX 3080 Laptop and RADV
  RENOIR; forest, hills, ruins, cave; Floor and High; 1920 x 1080), 3 uncapped and 13 under the
  3.3 GHz CPU cap, loads 1 to 23. On the RTX at Floor: GPU frame 11.8, 11.8, 13.9 and 6.1 ms;
  lighting 0.18 to 1.79 ms (line 4.0); denoise 3.41, 3.31, 3.43 and 2.02 ms (line 2.0); FSR 2
  1.12 to 1.68 ms. Frame targets 533.9 MB at Floor, 921.4 at High. Knobs by `check-budgets.mjs`
  on the merged tree: flags 206 of 208, rows 91 of 93, `Lighting` fields 36 of 37, `AutoExposure`
  11 of 11. Lines, the branch against its merge base with main, Rust and WGSL: + 1448, - 1219
  over 96 files; `scripts/loc.mjs` at the tip: 145 632 Rust code, 120 064 Rust test, 8 274 WGSL.
- **Gate at the tip:** on `67ed9da6` (`4 6G`): build, clippy with `-D warnings`, fmt and
  `build-guests.sh` exit 0; the quick tier over the workspace 1661 run, 1661 passed, 55 skipped;
  the gpu tier of `flythrough` and `svet-render` on lavapipe 383 run, 383 passed. On `36992002`:
  clippy, fmt, doctests and `cargo deny check` exit 0, `ci-cheap.mjs` 20 of 20,
  `test-changed.mjs --profile quick` 957 passed, the settings rows walk 1 passed. The gate tier
  and the sole run: not run, the close review's.
- **Outstanding `human` phases:** none (Phase 4 held 2026-12-12).

### Close notes (the close review, 2026-12-13, a fresh session)

Clean: no blocker, no major. Settled on the recommendation (taken on the recommendation,
orchestrator, 2026-12-13):

- **The 13 capped tip cells stand, labelled** (the amendment of 2026-12-13): the GPU scopes are
  the reading, the wall figures are indicative.
- **Floor's denoise line is missed outdoors on the RTX** (3.31 to 3.43 ms against 2.0, the
  temporal pass): accepted as disclosed, an open miss in `docs/nfr.md` section 2, not tuned.

The gate at the close, on `3be38be6` (lavapipe required, shared perf lock, `4 6G`, the CPU
capped at 3.30 GHz, load 6.7): 2046 run, 2046 passed, 323 skipped, 2078.2 s, loaded and
indicative; the sole run 6 of 6, 105.4 s (`docs/nfr/07-startup-and-build.md`). ADR-0113 is
accepted with an Outcome. `scripts/budgets.json` falls to the counts plus Plan 0140's approved
line. The README's images are stale at every default entry; `--check` was not run. The minors
(`dig_depth`'s reading miscount, the stale comment words, the four `filter` tests' gate time)
are in the backlog.

## Followups

- `docs/backlog.md`, "Plan 0136's leftovers (close review, 2026-12-13)" and "The README's images".
- Plan 0137 takes the far's dots bar and its bar against the near; Plan 0139 the unfilled far.
- A dev chore: `gpu_outdoor/dig_depth.rs`'s held-pixel count (the kind modulo 4) and the stale
  comment words.
