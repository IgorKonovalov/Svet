# 0119: Bloom from HDR emission: a soft knee and a dual-filter chain after the upscaler, before the tone pass, in a floor and a rich form

> **Status:** done (closed 2026-12-02, v0.89.0; approved 2026-12-01: the owner, "approve both
> plans"). Close review: clean; every phase and amendment landed as amended, the gate tier green
> on the merged tree, the chain's cost readings loaded and the soak-marked claims read at the
> close; leftovers in the backlog's "Plan 0119's leftovers".
> **Created:** 2026-12-01
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), the look track
> **Related ADRs:** [ADR-0096](../../adrs/0096-bloom-is-a-dual-filter-chain-after-the-upscaler-before-the-tone-pass.md)
> (accepted at the close, with an Outcome: the placement after FSR 2 and the chain's shape),
> [ADR-0090](../../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (a floor and a rich form, a cost per profile),
> [ADR-0086](../../adrs/0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md)
> (FSR 2 is the only upscaler),
> [ADR-0076](../../adrs/0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)
> (the stillness rules), ADR-0055 (a mechanism lands as render settings with profile rows),
> ADR-0061 (a menu entry, not a key)
> **Source:** the backlog's "Bloom from HDR emission" (strengthened 2026-11-29 by iolite's
> "in action" video; the owner asked to take it, paired with the castle's self-lit glass);
> the owner's "stable image first" (2026-11-03).
> **Starts after:** Plan 0112 closes and merges (first on the look track; this plan is the
> next, ahead of Plan 0035's brief 5a). It shares `settings.rs`, the profile picks and the
> mode row with 0112, so it does not start beside it. It needs nothing from Plan 0120 (the
> castle): the castle's glass is one more thing to look at in the window if 0120 has merged.
> **Interview skipped** (the owner asked for the plan). The guesses, in one line: the knee is
> on exposed luminance at 1.0 with a soft width of 0.5 and a strength of 0.04 of the halo's
> energy; the floor form is 3 levels, the rich form 5; Portable stays off until the RENOIR
> reads it under 1.0 ms.

## TL;DR

`svet-render` gains a bloom pass: the part of each pixel's exposed luminance above a soft
knee, blurred by a dual-filter chain (downsample by a 13-tap filter, upsample by a tent) over
the upscaled image and added back before the tone map, so a lamp, an ore vein, a torch, a
stained-glass window or the sun's disc glows past its own pixels. It sits after FSR 2's
accumulation and before RCAS and the tone pass (ADR-0096), is stateless, and is a render
setting with a level count: 0 off, 3 the floor form, 5 the rich form (ADR-0090), shown in the
fly-through's mode row and set from the menu. The first thing seen: the cave's ore vein with a
soft halo in the fly-through, and in a test a 16 x 16 patch of radiance 100 on black whose
glow reaches 8 pixels out and is exactly zero past 32.

## Context & problem

- Emitters clip at their own pixels: the castle's torch (`emission 3.0 1.7 0.6`) and the
  cave's ore (`emission 1.6 0.9 0.35`) read as flat white or orange tiles with a hard edge.
  iolite's warm look (stills 2026-11-29) rests on the glow around the sun, lit windows and
  lanterns; the Crystal Islands frames (`docs/reviews/2026-11-20-crystal-islands-look.md`,
  trait 10) show faint bloom at most, so the owner's pick is for the iolite class.
- The first consumer is a delve lit by lamps and ore in the dark: a glow that reads as light
  spilling, not a tile, serves it directly.
- The frame's order (`frame/encode.rs`, `FRAME_PASSES`) is composite (linear HDR before
  exposure, `rgba32float` under FSR 2) → FSR 2 → our tone pass (exposure, tone map, display
  encode; folded into RCAS when sharpening) → the exposure meter. The bloom's place in that
  order is ADR-0096's decision.
- Touches `docs/nfr.md` section 2 (the Floor's "upscale, tone map, post" 3.0 ms line, already
  near its edge under FSR 2; the Rich lines Plan 0112 Phase 1 adds) and section 3 (frame
  targets, the "everything else in VRAM" 1.5 GB line).

## Decision

The bloom is one chain over the image the tone arithmetic reads (the accumulate pass's
output, or the composite's colour when FSR 2 is bypassed), at output resolution, between
`fsr2 accumulate` and `fsr2 rcas` in `FRAME_PASSES`: a threshold pass computes
`Y_e = exposure * luma(c)` and a soft knee `k(Y_e)` (zero below `threshold - knee`, the full
`Y_e - threshold` above `threshold + knee`, a quadratic between), writing `c * k / Y_e` at half
resolution; `L - 1` further downsamples by the 13-tap filter, the first with a
luminance-weighted (Karis) average; `L` tent upsamples add the levels; the result times
`strength / L` is added into the image in place. Four `RenderSettings` fields, all `Live`:
`bloom_levels` (0 to 5), `bloom_threshold`, `bloom_knee`, `bloom_strength`. The level count is
the form: 3 at Floor, Performance and High, 5 at Rich, 0 at Portable until read. The term has
no history (ADR-0076: nothing to keep in the world, its input is FSR 2's accumulation of a
world-space-lit image), and every switch of its settings is a `Live` step, as the other
`Live` fields are. We rejected a pre-upscale bloom at internal resolution (cheaper, but FSR 2
would reproject a glow as geometry; ADR-0096 A), a single wide separable blur (fifty times the
reads for the rich reach; ADR-0096 B), and a glow folded into the tone pass (a ring, not a
halo; ADR-0096 C).

## Architecture diagram

```mermaid
flowchart LR
    subgraph svet-render
        C[composite: linear HDR, internal res] --> F[FSR 2 accumulate: output res, still HDR]
        F --> T[threshold + soft knee, half res]
        T --> D[13-tap downsample x L-1, Karis on the first]
        D --> U[tent upsample x L, levels summed]
        U -->|"+ strength / L, in place"| F
        F --> R[RCAS + tone, or the tone pass]
        C -->|meter tiles, unchanged| E[exposure pass]
    end
    R --> P[present]
```

## Implementation phases

Each phase ships as its own commit. `dev` implements all phases in one session with no review
between phases. The architect reviews once at the end, in a fresh session. Phases 2 and 3 are
**exploration**: readings and data tests, no image tests, until the owner's window (Phase 4);
Phase 5 writes the goldens against the picks.

### Phase 1: The chain on a synthetic image (walking skeleton)
- **Owner skill:** dev
- **What:** `crates/svet-render/src/frame/bloom.rs` (the textures for 5 levels at the output
  size, resized with the frame; the pipelines; the encode of the passes) and
  `shaders/bloom.wgsl` (the threshold, the 13-tap downsample, the tent upsample, one source
  with an entry point each); `FRAME_PASSES` gains `bloom threshold`, `bloom down` and
  `bloom up` between `fsr2 accumulate` and `fsr2 rcas` (a `PassTimer` scope each, so Plan
  0091's `gpu` lane reads them); the four `RenderSettings` fields with the `Live` class, their
  `set_*` as field setters (Plan 0069 Phase 2's gate), `PROFILE_PICKS` rows (the Data shapes
  table; `RICH_FIELDS` gains `bloom_levels`); with `bloom_levels == 0` no bloom pass is
  dispatched.
- **Files touched:** new `crates/svet-render/src/frame/bloom.rs`,
  `crates/svet-render/src/shaders/bloom.wgsl`, `crates/svet-render/tests/gpu_bloom.rs`;
  `crates/svet-render/src/frame/encode.rs` (the three names and the call; the file is at
  1122 of 1200 lines, so the encode of the passes lives in `bloom.rs`),
  `crates/svet-render/src/frame/mod.rs`, `crates/svet-render/src/frame/pipelines.rs`,
  `crates/svet-render/src/frame/targets.rs` (bytes), `crates/svet-render/src/settings.rs`,
  `crates/svet-render/src/settings/tests.rs`, `crates/svet-render/tests/gpu_settings.rs`.
- **Done when** (all in `gpu_bloom`, lavapipe, a 256 x 144 frame with FSR 2 bypassed so the
  chain reads the composite's colour; the input is written through the test support's HDR
  seam, or a test-only `Frame::set_tone_input` if none exists, disclosed in the log):
  1. `the_knee_is_soft_and_exact` (about 2 s): with `threshold 1.0`, `knee 0.5`, exposure 1
     and `strength 1`, a uniform image at exposed luminance 0.4 gives a bloom term of exactly
     0 everywhere; at 2.0 the term's luminance at the image's centre equals `1.0` (the part
     above the threshold) within 1/256 after the chain's `1/L` scaling; at 0.75 it lies
     strictly between 0 and `0.75 - 1.0 + 0.5 = 0.25` (the knee's band).
  2. `the_halo_reaches_two_to_the_l_and_stops_at_two_to_the_l_plus_two` (about 3 s): a
     16 x 16 patch of radiance 100 centred on black, Karis off; with `L = 3` the pixel 8 from
     the patch's edge reads above 0 and every pixel farther than 32 reads exactly 0; with
     `L = 5` the pixel 32 out reads above 0 and every pixel farther than 128 reads exactly 0
     (the downsample reads 2 texels and the tent 1 texel of the level below, so the reach is
     `2 * sum(2^i, i = 1..L) = 2^(L+2) - 4` plus the bilinear half texels, under `2^(L+2)`).
  3. `the_chain_keeps_the_energy` (about 2 s): the same patch, Karis off, `strength 1`: the
     sum of the term's luminance over the image equals the sum of the thresholded input's
     luminance within 2 % (the 13-tap and tent weights each sum to 1; the patch sits more
     than 128 pixels from every edge, so no tap is clamped).
  4. `a_lone_pixel_cannot_flash` (about 2 s): one pixel at exposed luminance 10 000 on black;
     with the Karis average on, the term's peak is under 1 % of its peak with the average off.
  5. `off_is_byte_for_byte_off` (about 2 s): with `bloom_levels 0` the frame's bytes equal
     the frame's bytes at the commit before this phase's shader exists (the test renders with
     the pass list filtered, `Fsr2::dispatched`-style, and compares), and no `bloom` name is
     dispatched.
  6. `the_bloom_fields_are_settings` (`gpu_settings`, existing pattern, under 1 s): the four
     fields carry the `Live` class, and `the_profiles_hold_the_owners_picks` holds with the
     rows of the Data shapes table.

### Amended 2026-12-02 (orchestrator, an arithmetic fix; the owner reviews it at Phase 4): done-when 2's outer radii come from the chain's footprint

The plan's sum left out the bilinear footprints, which grow by a texel of each level. The
chain's exact CPU footprint is 37 px at `L = 3` and 181 px at `L = 5`, and the lane read 37 and
171 on lavapipe (the 5-level tail underflows in binary16). The filters stay as drafted (the
13-tap down, the tent at plus or minus 1 lower texel). How far the glow reaches is a look, and
the owner judges it in the window (Phase 4). Narrowing the tent (37 to 30 px at 3 levels) is an
arm the window can ask for, not a fix.

- **Done-when 2 now reads:** the test is renamed `the_halo_reach_is_bounded_by_the_chains_footprint`
  and runs on a 512 x 512 frame. It takes the same patch with Karis off. At `L = 3` the pixel 8
  from the patch's edge reads above 0, and every pixel farther than 37 reads exactly 0. At
  `L = 5` the pixel 32 out reads above 0, and every pixel farther than 181 reads exactly 0. The
  test's doc comment shows how the footprint is computed, per level.
- **The TL;DR's "exactly zero past 32"** reads as 37 under this amendment.
- **The lane's other Phase 1 deviations are accepted as drafted** (the readings log, resume
  notes of 2026-12-02):
  - the separate bloomed image bound in place of FSR's output, since in-place `read_write`
    would feed FSR's history and is not core WebGPU;
  - the up chain's own textures;
  - the Karis weights on each tap's 2 x 2 texels;
  - done-when 6 in `tests/settings.rs`;
  - done-when 5 against a frame that never made the chain.
- **The VRAM projection becomes about 27 MB at 1080p, a guess from texture sizes.** The extra
  is mostly the 16.6 MB bloomed image. Phase 3 reads it from `Frame::frame_bytes` against
  section 3's 1.5 GB "everything else".

### Phase 2: The fly-through: the mode row, the menu, the first stills (exploration)
- **Owner skill:** dev
- **What:** `--bloom off|3|5|N` and the Look page's entry (ADR-0061; `bloom: off | 3 | 5`
  cycles), the mode row reads `bloom: off|3|5`, a changed-settings notice; the four fields in
  the settings file (Plan 0073's page when it lands; until then the CLI flags
  `--bloom-threshold`, `--bloom-knee`, `--bloom-strength`); stills by `--still-at` for the
  readings log: the cave's ore vein (`--source cave`, the README's `dig` pose with the lamp
  on), the showcase hall's lamps, the castle's torches (`--castle --castle-shot nave`), the
  hills at noon with the sun in view (`--source outdoor --time 12:00`), each at `off`, `3`
  and `5`.
- **Files touched:** `apps/flythrough/src/cli/settings.rs` (the flag, the mode row and its
  test), `apps/flythrough/src/cli/parse.rs`, `apps/flythrough/src/run/menu.rs` and
  `menu_tests.rs`, `apps/flythrough/src/hud/modes.rs` (at its cap: the row's text comes from
  `settings.rs`), `docs/flythrough.md`, `docs/plans/logs/0119.md`.
- **Done when:**
  1. The mode row test in `cli/settings.rs` reads `bloom: 3` by default and `bloom: 5` after
     the menu entry cycles twice from `off`; `--bloom 7` is refused with the range in the
     message (CPU, under 1 s).
  2. `the_menu_entry_sets_the_field` (`run/menu_tests.rs`, CPU, under 1 s): the Look page's
     entry calls `set_bloom_levels` and the notice text names the new value.
  3. The twelve stills are in the lane's `live/` and named in the readings log with their
     flags, each with the HUD's exposure line, and the readings log says which pixels clip in
     each (the stills are readings, not tests).

### Phase 3: The cost per profile and the stillness readings (exploration)
- **Owner skill:** dev
- **What:** the bloom passes' GPU time by `PassTimer` at `3` and `5` levels, headless 1920 x
  1080 at Floor and Rich on the RTX 3080 Laptop and 1280 x 720 at Portable on the RADV RENOIR,
  on the hills at noon, the cave and the castle, 600 frames, three runs each, quiet under the
  perf lock with the power state logged; the frame's p50 and p99 beside them; the VRAM of the
  chain's textures from `targets.rs`'s bytes; the stillness arm: the vein wall with the lamp
  off at `3` and `5` levels, the luma flicker over `the_vein_wall_holds_still_with_the_lamp_off`'s
  window; and a slow pan over the hills with the sun in view, the halo's per-frame luma
  change at a fixed pixel ring around the disc (a reading of how the halo moves under
  motion, since FSR 2's jitter is under it).
- **Files touched:** `apps/flythrough/tests/gpu_emissive_stillness.rs` (the bloom arm of the
  existing test, `#[ignore = "soak"]` as its siblings are if over 10 s), `docs/plans/logs/0119.md`,
  `docs/nfr/02-frame-budget.md` (the readings).
- **Done when:**
  1. `the_vein_wall_holds_still_with_bloom` (`gpu_emissive_stillness`, about 12 s on lavapipe,
     born `#[ignore = "soak"]`): the luma flicker of the bloomed frame at `3` and at `5`
     levels over the same window is under the existing arm's absolute bar, 0.06 (the chain is
     a positive low-pass of a still input, so it cannot add flicker; the test says so by
     measuring the picture, not by comparing arms).
  2. The readings table is in the log: per adapter and profile, the bloom passes' ms at 3 and
     5, the frame's p50 and p99 with and without, the textures' bytes; against the Floor
     "upscale, tone map, post" 3.0 ms line and the Rich line. The RENOIR's reading decides
     Portable's row for Phase 5 (3 if the passes read under 1.0 ms at 720p, else 0).

### Phase 4: The owner's window
- **Owner skill:** human
- **What:** on Linux, in a window, the owner flies the cave's ore vein with the lamp on and
  off, the showcase hall, the castle's nave (and its stained glass if Plan 0120 has merged)
  and the hills at noon and at dusk (`--time 18:30`), at Floor and at Rich, cycling the menu
  entry, and judges: the glow's reach at 3 and 5, the knee (does a lit wall bloom, which it
  should not), the strength, whether the glow pulses as the exposure adapts in the cave, and
  whether the sun's halo is still under a slow pan. The orchestrator prepares the runs; no
  camera is held.
- **Done when:** the picks (levels per profile, threshold, knee, strength, or "drop it") are
  in the readings log with the scene each came from.

### Answered 2026-12-02 (owner, the Phase 4 window): the picks, and two findings before Phase 5

The owner watched all seven runs (`live/session1.log`) and said "bloom is good". The picks are
the drafted defaults: levels 3 at Floor, Performance and High, 5 at Rich, 0 at Portable;
threshold 1.0, knee 0.5, strength 0.04. The narrower tent is not asked for. Phase 3's
stillness arm stays over a bypassed FSR 2 (the lane's option (a)). Two findings come first, as
Phase 4b:

### Phase 4b: the exposure jump at a blooming ore, and the showcase's ore (added 2026-12-02)
- **Owner skill:** dev
- **What:**
  1. **A reading first, no fix.** The owner says the exposure moves "way too high" when they
     comes close to the blooming ore. In run 1's log the eye's exposure climbs from +0.2 to the
     +2.00 EV ceiling while the scene term falls from -2.7 to -5.2 EV. A headless path from the
     README `dig` pose to about 1 m from the vein, at bloom off, 3 and 5, records per frame
     every term of `exposure auto` (eye, scene, settles, ceiling, anchor, lift, sky, floor and
     hi). The meter's code reading says which pixels drive the climb: the ore's own radiance,
     the dark rock around it, or the bloom's term, if the meter reads after the chain. The
     readings log holds the table and the attribution. The lane then stops with options and a
     recommendation, for an amendment. It does not tune the meter in this phase.
  2. **The showcase's ore glows enough to bloom.** The hall reads too dark, and the owner saw
     no bloom there at its manual +0.58 EV. Raise the showcase's emissive ore radiance (its
     material rows in `apps/flythrough`, not the engine) until the hall's ores pass the
     threshold.
- **Done when:**
  1. The readings log holds the approach table at levels 0, 3 and 5 and the attribution, plus
     the lane's options for the meter.
  2. At `--source showcase --shot hall --profile floor`, the bloom changes by more than 2/255
     at least 0.2 % of the pixels: that is the vein's figure at the cave pose, and the reading
     goes in the log. The hall's mean luminance rises, also in the log. The stills of the hall
     at off, 3 and 5 sit beside it. The showcase goldens that move are re-blessed and named in
     the log. The owner judges the result at the next window or at the close.

### Phase 5: The picks as defaults, the goldens, the cost per profile
- **Owner skill:** dev
- **What:** the picks as the fields' defaults and the profile rows; goldens
  `bloom_floor_hall.png` and `bloom_rich_hall.png` (the showcase hall, lavapipe, following
  Plan 0112 Phase 6's `colour_*_hall` pattern) and `bloom_vein_lamp.png` (the cave's ore
  vein at the README `dig` pose with the lamp on, Floor); the cost per profile table in
  `docs/nfr/02-frame-budget.md` and the Floor and Rich lines' readings in `docs/nfr.md`
  section 2; the backlog's entry marked done.
- **Files touched:** `crates/svet-render/src/settings.rs`, new
  `apps/flythrough/tests/gpu_bloom_golden.rs` and its goldens under `tests/golden/`,
  `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/flythrough.md`, `docs/backlog.md`.
- **Done when:**
  1. `bloom_floor_hall_golden`, `bloom_rich_hall_golden` and `bloom_vein_lamp_golden`
     (`gpu_bloom_golden`, each about 8 to 12 s on lavapipe, born `#[ignore = "soak"]` like
     `profile_hall_golden`): each image differs from its blessed golden in at most 0.1 % of
     pixels by more than 2/255; the Rich hall differs from the Floor hall in more than 0.1 %
     of pixels if the rich form was picked (the wider halo is visible), else one hall golden.
  2. `the_glow_is_outside_the_emitter` (`gpu_bloom_golden`, about 8 s): in the vein still,
     the mean luma of the ring 4 to 12 pixels outside the ore's own pixels (found by the
     emitter mask of the composite at `bloom 0`) is higher with the picked levels than at
     `bloom 0` by at least 4/255, and the ring 40 pixels out is unchanged at the floor form.
  3. The cost per profile table names the form per profile and its reading per adapter.
  4. If Plan 0090 has merged by this phase, its counter runs on the bloom-on tree in the
     close's gate: rule 1's count on its scenes may not rise (the pop counter's ratchet).

## Data shapes

```rust
// illustrative: the fields in RenderSettings (all `Live`)
pub bloom_levels: u32,    // 0 off; 1..=5 the chain's depth; the form
pub bloom_threshold: f32, // exposed luminance where the knee is centred, 1.0
pub bloom_knee: f32,      // half width of the soft knee, 0.5
pub bloom_strength: f32,  // the halo's share of the thresholded energy, 0.04
```

| field | Floor | Portable | Performance | High | Rich |
|---|---|---|---|---|---|
| `bloom_levels` | 3 | 0 (3 if the Phase 3 RENOIR reading is under 1.0 ms) | 3 | 3 | 5 |
| the other three | the defaults in every profile | | | | |

WGSL: the threshold, downsample and upsample entry points share one source; the levels are
`rgba16float` storage textures, level `i` at `ceil(output / 2^i)`, allocated for 5 at the
frame's size and resized with it; level 1 at 1920 x 1080 is 960 x 540 x 8 B = 4.15 MB, the
five together 5.5 MB (one chain; the upsample writes level `i-1` in place), under 10 MB at
2560 x 1440. The last upsample adds into the tone input in place (`read_write`).

## Budgets

| `nfr.md` figure | profile | form | projection (a guess) | how the close measures it |
|---|---|---|---|---|
| Section 2, Floor "upscale, tone map, post" 3.0 ms (FSR 2 reads 2.1 to 2.4 ms of it on the RTX today) | Floor | 3 levels | +0.2 to 0.4 ms RTX at 1080p; the line may go over by that, which the table says | Phase 3, `PassTimer`, RTX, quiet |
| Section 2, Portable 33.3 ms (FSR 2 reads 15.7 to 16.1 ms on the RENOIR today) | Portable | 0, or 3 | +0.5 to 1.0 ms RENOIR at 720p if on | Phase 3, RENOIR, Portable |
| Section 2, the Rich line Plan 0112 Phase 1 adds | Rich | 5 levels | +0.3 to 0.5 ms RTX | Phase 3, RTX, Rich |
| Section 3, "everything else in VRAM" 1.5 GB | all | | 5.5 MB at 1080p, under 10 MB at 1440p | Phase 3, `targets.rs` bytes |
| Section 7, the gate's 19 min | | | +6 CPU-and-lavapipe tests of 2 to 3 s; the goldens and the stillness arm are soak | the gate at the tip, `test-times.mjs` |

No world, streaming or CPU cost: the chain is GPU-only and stateless.

## Risks & open questions

- **The exposure pulses the glow.** The knee is on exposed luminance, so as the eye adapts the
  same lamp's halo grows or shrinks at the exposure's rate (capped by ADR-0076 rule 5 at
  3.75 EV/s). The Phase 2 cave stills and the window judge it; the fallback is a knee on
  absolute radiance scaled by the scene's anchor, a setting.
- **The RTX Floor line is already at its edge** (2.93 to 2.96 ms under FSR 2 since Plan 0055).
  The table above says the line may go over by the chain's cost; the close records it as a
  reading and the owner decides whether the line moves (ADR-0090 kept the floor's budget).
- **Fireflies through the knee.** A one-voxel emitter far away is one bright pixel; the Karis
  average on the first level bounds it (Phase 1 bar 4), and FSR 2's accumulation already
  averages the jittered samples under it.
- **`encode.rs` at its cap** (1122 of 1200): the bloom's encode is in `bloom.rs`; if the three
  names and the call cross the cap, the FSR section of `encode.rs` splits to a sibling first,
  disclosed in the log.
- **No translucent emitters today**: the castle's glass is translucent and not emissive; a
  self-lit pane is Plan 0120's, and this plan blooms whatever radiance reaches the tone input.

## What this plan does NOT do

- No depth of field and no motion blur (the backlog's photo-mode entry, after this plan).
- No lens dirt, streaks, anamorphic shapes or a per-material bloom weight.
- No hue-keeping tone map (the backlog's "Overlapping coloured lights go white"); the chain
  adds radiance before the same tone map.
- No change to the exposure meter or to FSR 2's inputs; no bloom at internal resolution.
- No change to the world or to any emitter's radiance; the castle's stained glass is Plan
  0120's.
- No Windows run (owner, 2026-11-15).

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions:
> no pass list, no self-assessment. Deviations and unmet done-whens are **always** disclosed.
> Keep it shorter than `## Implementation phases`. Readings, gate counts, attempts, sweeps and
> resume notes go to the plan's readings log, [`docs/plans/logs/0119.md`](../logs/0119.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: the chain on a synthetic image | dev | done (the wip at 5aca5564; done-when 2 under the 2026-12-02 amendment) | 23be10aa |
| 2: the fly-through: mode row, menu, stills | dev | done (exploration) | b3ac4cba |
| 3: the cost per profile and the stillness readings | dev | done (exploration; readings loaded) | 05981466 |
| 4: the owner's window | human | done 2026-12-02 (`live/session1.log`; picks in the plan's Answered block) | |
| 4b: the exposure at a blooming ore, the showcase's ore | dev | done (the meter's options await an amendment) | 00387c79 |
| 5: the picks, the goldens, the cost table | dev | done (the pull bound e76a5416; the vein golden and the glow test on the level's vein, lamp off, under c788fb22) | committed with this row |

### Notes

- Phase 1: the chain writes a separate rgba16float bloomed image the tone pass binds in place of FSR's output, not an in-place `read_write` add (5aca5564).
- Phase 1: the up chain keeps its own textures for levels 1 to 4 (5aca5564).
- Phase 1: the Karis average weights each tap's 2 x 2 texels, not the 13-tap's five groups (5aca5564).
- Phase 1: `targets.rs` unchanged; `Frame::frame_bytes` adds `Bloom::bytes` (5aca5564).
- Phase 1: files outside the list: `fsr2/{mod,prepare}.rs`, `frame/{compose,upscale,apply}.rs`, `lib.rs`, `layout_tests.rs`, flythrough `cli/settings.rs`, `run/hud_live_tests.rs`, `profiler/{names,budget}.rs` (5aca5564).
- Phase 1: `the_bloom_fields_are_settings` is in `tests/settings.rs` (CPU), not `gpu_settings.rs` (5aca5564).
- Phase 1: done-whens 2 and 3 run on a 512 x 512 frame; done-when 5 compares against a frame that never made the chain, not the commit before (5aca5564).
- Phase 1: done-when 2 renamed `the_halo_reach_is_bounded_by_the_chains_footprint`, radii 37 and 181 (the 2026-12-02 amendment).
- Phase 1: `gpu_bloom`'s tests read 8 to 16 s each on loaded lavapipe against the plan's 2 to 3 s; none is soak-marked.
- Phase 1: Floor, Performance and High bloom at 3 levels from 5aca5564; the soak-marked goldens (`colour_*_hall`, `profile_hall_golden` and others) were not run and may move.
- Phase 1: `gpu_bloom.rs`'s comment-hygiene finding ("The plan's frame") fixed in 1111c608.
- Phase 2: the menu entry lives in `toggles.rs` (the Look group), not `run/menu.rs` (no such file); the row's words in `cli/settings.rs` (`BloomArgs`).
- Phase 2: files outside the list: `cli/mod.rs` (the `LookArgs` field, `settings` made `pub(crate)`), `cli/colour.rs` (the start modes), `toggles.rs`, `run/{keys,frame,profile}.rs`, `run/hud_live_tests.rs`.
- Phase 2: the bloom's words sit before the colour's on the look row (`view shaded, bloom: 3, colour: ...`), and a knob off its default is named after the count.
- Phase 2: the three knob flags are in `--help`'s Render settings section, not the Look section (`cli/flags.rs` is at 1193 of 1200 lines).
- Phase 2: `the_menu_entry_sets_the_field` reads `Run::live_settings` and the args (a bare run has no frame); the frame takes the four fields each frame in `run/frame.rs`.
- Phase 2: the hall still is `--shot hall` with no lamp flag; the hills still's pose is `--eye 0,640,579,270,35`, the plan names none.
- Phase 2: `tests/golden/hud.png` re-blessed on lavapipe for the look row's `bloom: 3` (e5c6d672; the gate tier read 6 pixels in that row's band).
- Phase 3: `the_vein_wall_holds_still_with_bloom` runs FSR 2 made at the output size and bypassed, so the chain reads the composite the lamp-off arm reads; with FSR 2 live the same window reads 0.28 to 0.35/255 at bloom off, 3 and 5 alike (FSR 2's jitter), over the 0.06 bar.
- Phase 3: `tests/support/stillness.rs` (outside the list) gains `run_with`, a frame set-up hook.
- Phase 3: every cost figure is loaded (1-minute load 3.80 to 42.81), not quiet; the per-pass ms are the closing line's median of 30 frames, the frame's p50 and p99 over 600.
- Phase 3: the RTX bloom passes read 0.627 to 1.096 ms at 1080p against the plan's 0.2 to 0.4 guess; the RENOIR 1.385 to 1.559 ms at 720p, so Portable's row stays 0.
- Phase 3: the chain's VRAM reads 27.6 MB at 1080p and 12.3 MB at 720p (the amendment's guess: about 27 MB).
- Phase 4: the owner's typed notes differ from the picks as relayed: run 1 "too faint, can be a bit more", run 2 (strength 0.08) "better", runs 6 and 7 the sun's halo "too big" (verbatim in the readings log).
- Phase 4b: the approach reading ran on a scratch per-frame print (`live/p4b/scratch-print.patch`), not committed; the path is the dig pose's eye turned toward the vein, not the pose's own heading.
- Phase 4b: the showcase's ore row is x3 (4.8, 2.7, 1.05) in `materials.txt` and `AMBER_EMISSION`; the 0.2 % bar already held at x1 (0.461 %).
- Phase 5: `bloom_vein_lamp_golden` and `the_glow_is_outside_the_emitter` are not written: the meter's amendment moves the vein pose's exposure.
- Phase 5: files outside the list: `tests/support/showcase.rs` (`showcase_hall_with`); `settings.rs` and `docs/flythrough.md` unchanged (the picks were the defaults).
- Amendments 2026-12-02: strength 0.08 in `frame/bloom.rs` (`DEFAULT_BLOOM_STRENGTH`), not `settings.rs`; the sky mask binds the hit records in `frame/bloom.rs` and `bloom.wgsl`; `gpu_bloom`'s world became a rock wall and gained `the_sky_passes_nothing`.
- Amendment (architect) 2026-12-02: the uniform holds `2^-K` (0 for `None`) in the old `_pad1`, renamed `hi_pull`, not `K` (e76a5416).
- Amendment (architect) 2026-12-02: the cave's start is set in `OutdoorArgs::set_ceiling_and_pull` (`cli/outdoor.rs`), as `cli/mod.rs` is at its 1200-line cap; `profile_edits` takes the run's source, so the cave's start counts as no edit (e76a5416).
- Amendment (architect) 2026-12-02: files outside the list: `cli/settings.rs`, `cli/tests.rs`, `hud/modes.rs`, `layout_tests.rs` (e76a5416).
- Amendment (architect) 2026-12-02: four `gpu_bloom` tests soak-marked (23 to 24 s loaded).
- Amendment (architect) 2026-12-02: the cave at the README `dig` pose does not settle on lavapipe (readings log); the vein golden and the glow test render the level's vein at `VEIN_POSE` in process (9c5ab702), lamp off (c788fb22): lamp on, the near ring read +0.77/255 against the 4/255 bar.
- Amendment c788fb22: the golden is `bloom_vein_golden` (`bloom_vein.png`); both tests born `#[ignore = "soak"]` (9.7 and 18.8 s); "unchanged" at the 40..44 ring is asserted as under 0.5/255 (read 0.000).
- Amendments 2026-12-02: four goldens beyond the two hall goldens re-blessed at 0.08 (`colour_floor_hall`, `colour_rich_hall`, `profile_high_hall`, `profile_performance_hall`).

### Close triggers

_(Facts for the architect. No recommendations, and no suggested version bump.)_

- **What shipped:** feature
- **Public API changed:** svet-render: the bloom chain and its settings fields (`RenderSettings::bloom_levels`, `bloom_threshold`, `bloom_knee`, `bloom_strength`, the profile rows, `Frame::set_bloom_levels`), `bloom.wgsl` binding the hit records; `AutoExposure::highlight_max_pull_ev` and `ExposureUniform::hi_pull` (was `_pad1`). flythrough: `--bloom`, `--bloom-threshold`, `--bloom-knee`, `--bloom-strength`, `--exposure-highlight-pull`; the cave's start exposure (ceiling +2 EV, K 1.5); the showcase's amber ore x3.
- **Budget readings:** the chain on the RTX 3080 Laptop at 1080p 0.627 to 1.096 ms, on the RENOIR iGPU at 720p 1.385 to 1.559 ms, VRAM 27.6 MB at 1080p and 12.3 MB at 720p (05981466; loaded, 1-minute load 3.80 to 42.81). The swing at the cave's start: 1.72 EV lamp on, 0.00 lamp off (RTX, e76a5416, loaded).
- **Gate at the tip:** the tip check at 20fde593 (lane rule 4 of 2026-12-02, no gate tier): build 0, workspace clippy 0, fmt 0, quick 1322 of 1322 (31 skipped), doctests ok, deny ok, `test-changed --profile gpu --since main` 364 of 364 then 2 of 2, `--sole --since main` 2 of 2, nine doc and tier scripts 0. After it: `gpu_bloom_golden --run-ignored all` on lavapipe 4 of 4 (99.5 s), `cargo clippy -p flythrough --all-targets -D warnings` 0, `check-test-tiers` 0.
- **Outstanding `human` phases:** none

## Followups

- Depth of field and motion blur as a photo mode (the backlog, owner 2026-11-29).
- A per-material bloom weight, if the window asks for a glow a material's radiance does not earn.

### Amended 2026-12-02 (owner): the window's picks corrected, the sun left out, the meter compared in a window

The block "Answered 2026-12-02 (owner, the Phase 4 window)" relayed the drafted defaults as the
picks. The owner's typed notes in `live/session1.log` say otherwise. That block is wrong where
it disagrees with this one. The notes, verbatim:
- Run 1: "too faint, can be a bit more. exposure change is too strong close to the blooming
  ore".
- Run 2 (strength 0.08): "better".
- Run 3: "haven't seen much difference".
- Run 4: "good".
- Run 5: "nothing blooms at all".
- Run 6: "too big".
- Run 7: "too big as well. in reality sun doesn't glow at all, only sometimes a bit at noon, or
  in the mist".

The owner's answers:
1. **Strength 0.08** is the default in every profile that blooms. The two hall goldens are
   re-blessed at it.
2. **The sky and the sun's disc are left out of the bloom.** The threshold pass weights a pixel
   by whether the hit record holds a surface; a miss, meaning sky, contributes nothing. Only
   surfaces bloom: emitters, torches, lamps, a lit pane. A glow in mist is Plan 0035's aerial
   perspective, not this plan's.
   - Done-when: on the hills at noon (run 6's pose), with the bloom off and at 3 levels, the
     image differs in no sky pixel by more than 1/255, and the cave vein's figure stays above
     its Phase 4b bar.
   - This lives in `bloom.wgsl`'s threshold, plus the record binding if it is not bound there
     already.
3. **The exposure swing goes to a window with two arms.** Phase 4b's reading found the swing is
   the meter's highlight cap, not the bloom.
   - **(a)** `--exposure-max 2`, the cave's ceiling at +2 EV.
   - **(b)** `--exposure-highlight 99.8`.
   - The before is today's meter. The lane builds the binary after items 1 and 2, and the
     orchestrator writes and rehearses the runner. Its runs are the vein approach with the lamp
     on and with it off, at each arm and the before.
   - The owner's pick becomes the cave's setting. `bloom_vein_lamp_golden` and
     `the_glow_is_outside_the_emitter` are written after it.
   - If neither arm satisfies, option (c), reading the tail as a mean in `exposure.wgsl`, goes
     to a follow-up.
4. **Four `gpu_bloom` tests read 11.2 to 12.3 s, over the 10 s line.** They are loaded readings.
   The close review decides soak marks from its own gate.

### Amended 2026-12-02 (owner): lower the swing, no window

The owner: "we can just lower amount of swing for exposure and will be good". This replaces
item 3 of the amendment above. There is no window for the meter.

- The lane re-reads Phase 4b's approach (the lamp on and off, at bloom 3) under arm (a)
  `--exposure-max 2`, arm (b) `--exposure-highlight 99.8`, and both together.
- It keeps the setting, or the pair, with the smallest swing that also meets both bars below.
  That pick becomes the cave's default, set in the cave's settings in apps, not in the engine.
  - **Swing:** at most 2.0 EV between the approach's highest and lowest eye exposure, with the
    lamp on and with it off. Today the lamp-on swing is 5.2 EV.
  - **Exposure at the dig pose:** no more than 2.0 EV below today's +3.6 EV, so the cave does
    not turn black.
- If no setting meets both bars, the lane stops with the table, and option (c) (reading the
  tail as a mean in `exposure.wgsl`) goes to an amendment.
- `bloom_vein_lamp_golden` and `the_glow_is_outside_the_emitter` are written at the kept
  setting. The owner sees the result at the close or in a later window.

### Amended 2026-12-02 (architect): the exposure swing near the ore

Amended 2026-12-02 (architect, owner intent "lower the swing"). This replaces the two bars and
the stop rule of "Amended 2026-12-02 (owner): lower the swing, no window". The lane's table is
in the readings log, "Phase 5, the amendments of 2026-12-02". No window.

**The mechanism of the low end (a code reading of 95b1b60d).**
- The composite writes, per 8 x 8 meter tile, the largest brightest-channel log2 of its hit
  pixels (`composite.wgsl:228-230`, `meter_of` at `composite.wgsl:241-248`).
- The exposure pass bins each tile's maximum at the tile's whole pixel count (`exposure.wgsl:267-269`):
  one ore or lamp-lit texel counts as 64 bright pixels.
- `tail_level` (`exposure.wgsl:135-147`) reads the edge of the top `1 - P/100` of that histogram
  (P 99, `DEFAULT_EXPOSURE_HIGHLIGHT`, `exposure.rs:208`).
- The cap is `hi_white / 2^L` (`exposure.wgsl:322-323`, `hi_white` 2.863, +1.52 EV), and the eye
  is clamped under it (`exposure.wgsl:329`). **Nothing bounds how far under the meter's own
  exposure the cap may pull.**
- At 1.7 m with the lamp on, the bright tiles are 21 % of the view (Phase 4b's table). The tail
  reads +3.10 log2, so the cap is +1.52 - 3.10 = -1.58 EV. The meter alone settles at +2.06 EV.
  Highlight protection pulls 3.6 EV under the meter, and that is the low end of every arm.
  Neither the ceiling (a) nor the percentile (b) touches that pull.

**The pick: bound highlight protection's pull, beside arm (a).**
- A new `AutoExposure` field, `highlight_max_pull_ev: Option<f32>`, sets how many EV the cap
  may pull the eye under its own exposure. `None` is today's behaviour, bit for bit, and it
  stays the engine's default, so no other scene or golden moves.
- In the pass, with `e = key / 2^adapted`:
  `upper = min(ceiling, max(h.cap, min(e, ceiling) * 2^-K))`. The uniform takes `K` in
  `_pad1` (`exposure.wgsl:96`), so the uniform's size is unchanged.
- The eye is then never more than `K` EV under what it would be with highlight protection off.
- The fly-through gets a flag, `--exposure-highlight-pull EV|off`, in `cli/outdoor.rs` beside
  `--exposure-highlight`. Its row goes in `docs/flythrough.md`.
- The cave source's start (`Args::start_auto`, `apps/flythrough/src/cli/mod.rs`) sets
  **ceiling +2 EV and K = 1.5 EV** when neither flag is given. That is the cave's setting, in
  apps. ADR-0081 names highlight protection. If the close wants the bound in the engine's
  default, that is an ADR-0081 amendment, not this plan's.

**Rejected, one line each:**
- (a) alone: 3.52 EV, and the low end stays at -1.52.
- (b) P 99.8: 2.70 EV, and the path's start falls to +0.73. Any 0.2 % of bright pixels then
  darkens the whole view.
- (c) the tail as a mean: Phase 4b projects -2.26 EV at 1.7 m with the lamp on. That is the
  same depth spread over 8 m, not a smaller swing.
- (d) a slower cap rate: the same swing, only slower.
- Highlight protection off in the cave: the lamp-lit wall at 0.5 m clips with no bound at all.
  That is K = 0 (today is K = infinity); K = 1.5 keeps part of the protection.
- Counting a tile at its bright pixels instead of 64: the composite would need a per-pixel
  histogram. The tile dumps cannot project it offline, and the lamp-lit ledge is genuinely
  bright, so the result is unknown.

**The arithmetic against the lane's table** (lamp on, arm (a)'s ceiling of +2, K 1.5; `e` taken
as the "settles" column, which the eye tracks on this path since the meter darkens at about 0.02
EV per frame, under the rate cap's 0.0625):

| frame | settles `e` | cap (hi) | `min(e, 2) - 1.5` | eye under the pick |
|---|---|---|---|---|
| 40 to 440 | +3.40 to +4.00 | +2.42 to +3.68 | +0.50 | +2.00 (the ceiling) |
| 480 | +2.60 | +1.84 | +0.50 | +1.84 ((a)'s row reads +1.87) |
| 520 | +1.85 | +0.50 | +0.35 | +0.50 |
| 560 | +2.06 | -1.58 | +0.50 | +0.50 |

- Lamp on: +2.00 down to about +0.35 to +0.50, a swing of about 1.5 to 1.65 EV.
- Lamp off: the cap stays over +2 up to frame 560 ((a)'s row), so the swing is 0.
- The frames between the table's rows are not in it. The bar below leaves 0.35 to 0.5 EV for a
  `settles` dip under +1.85 between rows.

**The bars**, read by `live/p5/swing.sh` and `swing.py` with one more arm, `pick` = `--exposure-max
2 --exposure-highlight-pull 1.5` (also run with no flag, to show that the cave's default equals
the arm):
1. **Swing:** at most 2.0 EV between the highest and lowest eye exposure over frames 0 to 560 of
   the approach, with the lamp on and with it off.
2. **The path's start** (the approach rig's `--eye 32,32,32,211.4,9.6`, frames 0 to 40; this is
   the pose the old bar's +3.6 EV came from): at least +1.6 EV. +2.00 is expected.
3. **The README `dig` pose** (`--eye 32,32,32,180,-10 --lamp on`, frame 239, the rig's `dig`
   kind): at least +0.64 EV, today's +0.69 minus 0.05. The bound can only raise it.
- The table row goes in the readings log, in the lane's table's form.

**Dev steps left:**
1. The engine change: the field, the uniform word, the pass's line and `highlight.rs`'s doc.
   A test in `crates/svet-render/tests/gpu_exposure.rs` beside
   `the_highlight_caps_the_eye_at_the_bright_tail`, on its `highlight_wall` scene: with K = 1,
   the eye reads `min(e, ceiling) / 2` within 0.02 EV where the unbounded cap sits more than 1 EV
   under it, and with `None` it equals today's cap. Then the flag and the cave default in apps,
   with a CLI test beside `the_exposure_highlight_reaches_the_run`.
2. The swing reading: the bars above, `pick` and the default.
3. The old step 4: `bloom_vein_lamp_golden` and `the_glow_is_outside_the_emitter`, at the cave's
   new default.
4. The old step 5: the tip gate.
- **Stop rule:** if bar 1, 2 or 3 is missed, the lane stops and goes back to the orchestrator
  with the table. It tries no K, ceiling or percentile variants.

### Amended 2026-12-02 (owner's standing rule: the recommended option): the vein golden in process

The pull bound met all three bars (swing 1.72 EV lamp on, 0.00 off; path start +2.00; README
`dig` pose +0.69; `live/p5/swing-table-pull.md`). Step 3 stopped: the cave at the README `dig`
pose does not settle on lavapipe (`--settled-start` exits after 443 s at 320x180, "not settled
after 50000 steps"), and without the settled start the still depends on the machine's speed.

- **The golden and the glow test render in process from the level's ore vein** (the
  `vein_level` helper `gpu_emissive_stillness` uses), lamp on, Floor, with the cave's exposure
  applied by hand: ceiling 4.0 (+2 EV) and `highlight_max_pull_ev` 1.5. `bloom_vein_lamp_golden`
  and `the_glow_is_outside_the_emitter` keep their names and their claims (the bloom's term is
  zero inside the emitter's own pixels to within the golden's floor, and non-zero in a ring
  around it); the scene is the level's vein, not the streamed cave's. Expected wall on lavapipe:
  a few seconds each (state the reading; over 10 s is soak).
- Rejected: an in-process streamed-cave rig (unknown cost on lavapipe, likely soak, for a scene
  the level's vein already shows) and dropping the vein golden (the plan's one image bar on a
  real emitter).
- Then Phase 5's row, the close block, and the hand-back for the close review.

### Amended 2026-12-02 (owner's standing rule: the recommended option): the vein golden with the lamp off

The in-process vein at `VEIN_POSE` with the lamp on misses done-when 2: the lamp-lit wall clips
(230 to 255 luma) and blooms everywhere, so the 4..12 ring moves +0.77/255 against the 4/255
bar while the ore (mean 136.6) sits under the knee. With the lamp off the same rig meets both
claims: +5.41/255 in the 4..12 ring and 0.000 in the 40..44 ring (log, "Phase 5, the amendment
of 2026-12-02 (9c5ab702)").

- **Both tests render with the lamp off** at `VEIN_POSE`, keeping the cave's exposure (ceiling
  4.0, K 1.5). The golden is renamed `bloom_vein_golden` (the scene has no lamp); its claim and
  the glow test's claims stand as written.
- Both are born soak-marked: one still takes 9.8 to 9.9 s on lavapipe, so the golden reads
  about 10 to 15 s and the glow test about 20 to 28 s.
- Rejected: a new lamp-on pose away from the wall (a new reading for a scene the lamp-off
  vein already defends) and a mixed pair (two scenes for one claim).
