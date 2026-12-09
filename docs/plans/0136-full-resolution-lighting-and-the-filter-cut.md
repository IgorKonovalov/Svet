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

The lighting runs at the render resolution in every profile, and the half tier with its upsample leaves the tree.
The a-trous filter stops touching light that is read from a prefiltered store (every far record); it stays on the
near's traced samples. Plan 0033's readings say the half grid's upsample and the filter carry about three quarters
of the flicker at rest, near, middle and far, and that the white dots are one half-resolution sample handed whole
to a pixel. The cost is real: at High on the RTX the frame read 43 ms as built, 63 at full resolution, 51 at full
with no filter (indicative). Floor is not read yet, so Phase 1 is a reading, with no production code: cost and
flicker for each arm on the RTX, the slow adapter and lavapipe. Then one owner window.

## Context & problem

- **The carrier is the lighting grid** (Plan 0033's log, "Brief 7f" R and "Brief 7g re-read"; RTX, High, ruins).
  Changed share at rest, near / band / far, %: as built 2.29 / 5.52 / 3.01; full resolution 1.30 / 3.61 / 1.79;
  full with the filter off 0.42 / 1.91 / 0.77. The dots: one jittered record a 2 x 2, handed on by
  `bil * (n . n')^32 * exp(-plane)` (`composite.wgsl` `lit_at`) and `(n . n')^128 * exp(-plane)`
  (`atrous.wgsl` `edge_weight`): edge stops undoing a prefiltered read.
- **The owner saw it**: window 0033i, "dots on shadowed slopes, a little flicker mid-distance" (answer 19).
- **Motion reads the other way.** Full resolution and no filter raise the plain changed share on the pan and the
  walk (pan far 7.04 to 10.93 %): "a sharper picture changes more a frame". The bar must count flicker, not detail.
- **What full resolution does not fix by itself.** With both switches the far still reads 1.83 times the near at
  rest (0.77 against 0.42), over answer 19's 1.25: 23 % of the far's rest share is "left to the read". Phase 1
  names its carrier before a mechanism is written for it.
- **Budgets:** `docs/nfr.md` section 2, Floor's lighting (4.0 ms), denoise (2.0 ms) and frame (16.6 ms) lines.
  The baseline card is not acquired; Floor is read on the RTX 3080 Laptop and the RADV RENOIR, which bracket it.
- **The consumer** needs a still image in the dark and outdoors (`project-context.md`); the owner's standing
  priority is a stable image first (2026-11-03).

## Decision

ADR-0113. The lighting grid is the render grid; a profile's render scale is its one resolution lever and FSR 2 the
one upscaler; light read from a prefiltered store passes around the spatial filter, and the filter with the
temporal means stays on per-pixel samples.

**What stays filtered, and why** (read in `temporal.wgsl`'s and `atrous.wgsl`'s headers; Phase 1 counts each): the
near key's shadow ray toward a point of the sun's disc (a yes or no a pixel: the penumbra and every edge are
noise until averaged), a sky ray where no fresh record answers (stale, missing, a dig box), the list lights' and
the lamp's shadow rays and the lamp bounce, a fallback hit's emissive part, an entity hit. **What passes
around:** a far record's key (ADR-0112's lit value) and sky term, as a cube face's baked emissive part and its
baked sky visibility already do.

Rejected: half kept per profile (the flicker stays on the profile a game ships, two grids to test); brief 7g (ii)'s
far-pair weights (far only, a second rule in both filters; answer 21); stored light at full and traced light at
half (keeps the upsample; the fallback if Floor cannot pay); a checkerboard grid (FSR 2 sees whole pixels flip).

## Architecture diagram

```mermaid
flowchart LR
    subgraph render[svet-render, one grid at the render resolution]
        H[hit pass] --> L[light pass: rays where traced]
        H --> S[stored reads: far key, sky, emissive]
        L --> T[temporal means]
        T --> A[a-trous: traced samples only]
        S --> C[composite: its own texel]
        A --> C
        C --> F[FSR 2: the one upscaler]
    end
    F --> O[output]
```

## Implementation phases

Phases 1 to 3 are exploration before the owner's window (lane rules 2b, 14): CPU and exact tests stay with their
phase, image bars and goldens are Phase 5's. Answer 19 carries over: the window opens only on Phase 3's bars.

### Phase 1: The reading, full resolution with the filter on and off
- **Owner skill:** dev
- **What:** No production code. The motion reading (`--far-read motion`, feature `far-read`) gains one count, the
  out-of-range share: a compared pixel whose luma lies more than 4 of 255 outside the range of the previous
  frame's 3 x 3 at its reprojected pixel. Then one batch of runs.
- **Files touched:** `apps/flythrough/src/run/far_motion.rs`, `docs/plans/logs/0136.md`, `live/p0136-r.sh`.
- **Done when:** the log holds, each with machine, load and commit:
  1. **Change, RTX** (High, ruins, 2000 x 1098; run1 rest and pan, run2r walk, as brief 7f's R): arms as built,
     `--lighting full`, `--filter off`, both, `heldlit`; near, band and far; the changed share and the
     out-of-range share; the dots at R1's pose, at rest and on the glide.
  2. **The metric's check** (a property, a guess): on run1's pan in `--view albedo` the out-of-range share is
     under a tenth of the changed share in every class. A miss is a stop for the architect: the motion bars need
     another form.
  3. **Cost, RTX and RADV RENOIR** (`--profiler-dump`, at rest and on the pan, each arm interleaved with the base
     twice): High; Floor at 1080p output as shipped, with `--lighting full`, and with `--lighting full
     --internal-scale 2`, each with the filter on and off. Scopes: hit, light, temporal, a-trous (variance and
     iterations), composite, FSR 2, the frame; beside `nfr.md` section 2's Floor lines.
  4. **Lavapipe** (exact; `gpu_far_field`'s small slope scene, a `mod reading`, about 60 s, `#[ignore = "soak"]`):
     the four arms' rest changed share by class and dots. No timing.
  5. **What needs the filter:** at rest and on the pan at full resolution, the share of near pixels whose
     variance is over zero, by term (key ray, sky ray cast, list lights), from the moments and `vis` targets.
  6. **What is left at rest:** with both switches, the far over the near, again with `look.far_jitter` off: one
     sentence naming the carrier of the far's remainder.
  No expected figure. The architect re-reads Phases 2 to 5 against these tables before Phase 2 starts.

### Phase 2: Full resolution by default, far records around the filter
- **Owner skill:** dev
- **What:** Every profile's lighting is full; Floor, Portable and Rich move to FSR 2's ratio 2 where Phase 1 read a
  miss of their lines at 1.5 (answer 1a). In `atrous.wgsl` a far record writes its input in `variance` and each iteration and
  weighs 0 as a tap. The half tier stays as the window's before arm, its mode on screen (`lighting half`).
- **Files touched:** `crates/svet-render/src/settings.rs`, `frame/settings.rs`, `shaders/atrous.wgsl`,
  `sun_term.wgsl` (`light_px_voxels`); `apps/flythrough/tests/gpu_far_field.rs`, the golden tests' moved hashes.
- **Done when:**
  1. **Exact, lavapipe, `gpu_far_field`, new, about 15 s:** on the open slope at full resolution every far
     pixel's composite is bit-identical with `lighting.filter` on and off; `acaf9255` breaks it.
  2. **Exact, lavapipe, `gpu_far_field`, new, about 15 s:** on the walled slope a near pixel beside the seam holds
     the same light with the far records behind it lit and dark (a far record is no tap).
  3. `a_far_rest_is_still_under_the_jitter_small`, `no_sun_leaks_into_cast_shadow_at_the_seam_small` and 0033's
     bars 3 and 5 pass with no assert changed; each moved golden is named in the log and re-blessed on lavapipe.
  4. **Noisy, a ratio in one batch** (RTX, run1 High at rest, `--profiler-dump`, interleaved twice with Phase 1's
     full arm): `atrous` is at most 1.0 times that arm's; the ratio is logged.
  5. The settings table prints `full` for every profile; the window's HUD shows the lighting mode.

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
     near share; near, band and far each at most 0.5 times the base binary's (a guess: R's best arm read 0.18,
     0.35 and 0.26). The band and near halves are the middle-distance target.
  3. **Motion** (0033's bar 6, restated, answer 1b; run1 pan, run2r walk): the far's out-of-range share at most 1.25 times
     the same run's near's, and each class's at most the base binary's. The plain changed share is logged.
  4. A miss: the tables, one stop for the architect. All pass: the rehearsal sheet has no loud line; the window
     is not opened.

### Phase 4: The owner's window
- **Owner skill:** human
- **What:** `live/session0136.sh`, one run a binary and source, the arms as keys inside it: the ruins at High and
  at Floor, at rest, on a turn and on a walk, at 0033i's poses. Floor carries the before arm (half at 1.5)
  because its scale is a judgment call: steadier light against softer geometry.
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
  4. **The tip's batch** (RTX and RADV RENOIR, quiet, exclusive lock; forest, hills, ruins; Floor and High): the
     frame and the light, temporal, a-trous and FSR 2 scopes beside `nfr.md` section 2's lines, in the log for
     the close. A Floor line missed on the RTX is disclosed with its scope, not tuned here.
  5. The gate tier passes under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`.

## Data shapes

No new type, buffer or format. The lighting targets are sized as the hit buffer; `Params::light_scale`,
`light_offset` and `prev_light_offset` leave the uniform (its layout test moves).

## Budgets

- **Indicative, measured** (RTX 3080 Laptop, High, ruins run1 at rest, 2000 x 1098, brief 7f's reading runs with
  the motion rig on, load 1.9 to 24.9; [`logs/0136.md`](logs/0136.md)): GPU frame 43.3 ms as built, 63.0 full,
  51.1 full with no filter; light 3.0 to 9.3, temporal 6.4 to 16.5, a-trous 3.8 to 13.4. High has no gate.
- **Floor: a guess until Phase 1.** Scaled by pixels from the High rows, light plus temporal at full is about
  10 ms at 1280 x 720 against the 6.0 ms the lighting and denoise lines allow. At FSR 2's ratio 2 the lighting
  grid is 2.25 times today's, not 4, and the hit pass, the largest scope, traces 0.56 of today's pixels.
- **VRAM** (`nfr.md` section 3): the lighting targets grow four times; `frame_bytes` is read in Phase 1 (a guess:
  tens of MB at 1080p).
- **The close** reads Phase 5's batch into `docs/nfr.md` section 2 and `docs/nfr/02-frame-budget.md`.

## Risks & open questions

- **Floor cannot pay at any scale the owner accepts.** Then ADR-0113's third alternative (stored light at full,
  traced at half) is an amendment, and the removal shrinks to the far pairs' weights.
- **Shared shaders with Plan 0033**, which still runs 7g (iii) (the hit pass's cut) and 4a, 4b, 8, 9 and 10 in
  `hit.wgsl`, `far_field.wgsl`, `temporal.wgsl`, `composite.wgsl` and `atrous.wgsl`. This lane merges
  `plan-0033` at each phase start, re-reads paths, and merges into main only after 0033 closes. 0033's Phase 10
  writes its bars against the grid it has then; if 0136 is approved, Phase 10's bars 2 and 6 are this plan's.
- **Plan 0133** (approved) removes the light history from `temporal.wgsl` and `atrous.wgsl` (`far_rest`,
  `light_history_far`). Whichever lands second re-reads; neither waits.
- **The motion metric is untried.** Phase 1's check 2 is its test.
- **The far's remainder at rest** (1.83 times the near with both switches) may need a mechanism this draft does
  not hold: Phase 1's item 6, then an amendment.
- **Rule D's mean of the far key and 11j's exact rest test** stand: the temporal pass still owns the key.
- **Lavapipe wall time:** four times the lighting pixels in every GPU test; Phase 2 logs the gpu tier's wall time
  against `nfr.md` section 7's soak line.
- No determinism, threading or GPU-feature change: no new binding, format or limit.

## What this plan does NOT do

- The prefiltered normal for the middle band, coverage mips, distant crowns: the prefiltering plan (backlog).
- The near sun's visibility as a baked fraction, fewer rays, FSR 2's history length: the same plan.
- A change to ADR-0112's store, its bake or its read; the horizon against the near's ray (0033's bar 4).
- The a-trous filter's removal on the near, or a change of its iterations.
- A Windows run, a baseline-card reading (not acquired).

## What this removes

- `LightingResolution`, `RenderSettings::lighting_resolution` and its row, `--lighting`, the menu's toggle,
  `set_resolution`; `HALF_OFFSET`, `Params::light_scale` and the two light offsets, `full_px`, `on_light_grid`.
- `composite.wgsl`'s `downsample` entry and `lit_at`'s four taps with the `(n . n')^32 * exp(-plane)` weights.
- The a-trous filter on far records, and `far_rest` if Phase 1 shows nothing reads it at full resolution.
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

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

> Written by `dev`. Readings go to [`logs/0136.md`](logs/0136.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: The reading | dev | done; readings in the log (RTX, RENOIR, lavapipe); deviations in the log's Phase 1 | 0cfe0c30 (tools, wip), committed with this row |
| 2: Full by default, far around the filter | dev | not started | |
| 3: The bars and the rehearsal | dev | not started | |
| 4: The owner's window | human | not started | |
| 5: The half tier leaves | dev | not started | |

### Notes

### Close triggers
