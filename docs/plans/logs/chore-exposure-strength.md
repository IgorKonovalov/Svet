# Chore exposure-strength readings log

> Written by `dev`. Raw facts only. The chore has no plan file: its spec is the backlog entry
> "Auto exposure moves too hard (owner, 2026-12-04)" and the orchestrator's brief of 2026-12-04
> (owner's go the same day).

## The change

- `AutoExposure::strength` `k` (default 1.0), `AutoExposure::pivot_log2(ground)`,
  `AutoExposure::target(metered, pivot)`; `ExposureUniform::ev_strength` (the uniform grows
  from 128 to 144 bytes, three pad words); `exposure.wgsl` `target_of`.
- **The pivot, as built.** In log2 of frame luminance, the level whose exposure is the
  pivot's: while the frame holds a sky and the sunlit ground's irradiance `E` is over 0, `p =
  log2(0.5 E / pi)`, the luminance of a sunlit horizontal face of albedo 0.5, whose exposure
  `key 2^comp / 2^p` is `AutoExposure::ceiling`'s base (the anchored ceiling at `N` 0, before
  its `max` clamp). Else (no sky, as in the cave), `p = log2(key 2^comp)`, exposure 1.0.
- **Deviation from the brief (2026-12-04, after the orchestrator's stack-off arm):** the brief
  put the sunlit pivot "where a sky anchor applies". As built it follows the sky alone
  (`ExposureUniform::pivot_sky`, one of the pad words), not `sky_anchor_ev`: with the anchor
  tied to it, `--sky-anchor none` (the only switch that turns the anchor stack off) would also
  move the outdoor pivot to exposure 1.0, and the stack-off arm would compare a different
  pivot, not a missing stack. Every default run has the anchor on, so the two readings agree
  there.
- **Review 2026-12-04-overcomplication-engine finding 4:** it names `sky_anchor_share` 0 as a
  switch for the stack; the field's doc says 0 holds the anchor whatever is in view (never
  releases). The stack-off arm uses `--sky-anchor none` instead, under which the share, the
  floor and its read-back, the tau and the lift do nothing (`ceiling_target` and the pass
  return `max` without the anchor).
- **The order, as built.** The state's `metered_log2` stays the raw meter. The pull applies to
  the target only: the reset jumps the adapted level to `target(t)` and the step goes toward
  `target(t)`; the time constants and the rate cap act on that step; then the exposure is
  `key 2^comp / 2^a` clamped to `[min, ceiling]` with the ceiling (anchor, share release, lift)
  and highlight protection computed as before. Highlight protection's bound reads the adapted
  level as before, so it follows the pulled eye.
- At `k` exactly 1 both `AutoExposure::target` and `target_of` return the meter unchanged (no
  `p + 1 (t - p)` rounding), so the default is bit for bit today's.
- At night under the anchor `E` is small but over 0, so the pivot is a dark level: a lamp-lit
  scene brighter than it is pulled toward more exposure, and the ceiling (`max` at night)
  still bounds it. Recorded, not tuned.
- Settings: no new `RenderSettings::FIELDS` row. `lighting.exposure` (Live) is one leaf whose
  value is the whole `Exposure` enum, and the strength lies under it
  (`the_fields_are_the_leaves_of_the_debug_output_each_once`).
- HUD: the exposure row shows `strength K` and the banner `exposure strength K` while `K` is
  not 1. The row's `settles` uses the pulled target where the CPU knows the pivot (at `K` 1,
  or with no anchor in force); under the anchor at `K` under 1 it is hidden, since `E` is
  the GPU's. The row's methods moved to `hud/modes/exposure.rs` (`hud/modes.rs` sat at the
  1200-line cap); `Modes::symmetric` now takes the preset's key, min, floor and time
  constants over the start's auto, so it carries the strength (it listed the kept fields
  before; same result for every other field).
- Flag: `--exposure-strength K`, refused outside `(0, 1]`. 0 would freeze the eye at the
  pivot; small values are allowed for the window.

## Gate

- **Gate (0f87f3e9, 6 lanes, `CARGO_BUILD_JOBS=4`, `MemoryMax=5G`):** `node
  scripts/test-changed.mjs --profile quick -- --test-threads 2 --no-fail-fast` (flythrough,
  svet-app, svet-render, svet-tester): 842 run, 842 passed, 40 skipped, 71.7 s. `test-changed
  --clippy` exit 0. `cargo fmt --all --check` 0. check-spelling, check-comment-hygiene,
  check-file-size, check-doc-links, check-test-tiers, check-determinism, check-index-rows,
  check-plan-size, check-test-clocks, check-guide-examples, check-surface: all exit 0.
- **First quick run (before the pivot flag was gated on the strength):**
  `exposure::tests::the_ceiling_follows_the_sky` failed on `uniform(&none, true) ==
  uniform(&none, false)` (the new `pivot_sky` word); `pivot_sky` is now 1 only at a strength
  under 1, the assertion unchanged.
- **gpu (0f87f3e9, exclusive perf lock, lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, 1-minute
  load 2.96 before, 4.76 after):** `cargo nextest run -p flythrough -p svet-render --profile
  gpu -E 'binary(=gpu_exposure) | binary(=gpu_settings_rows) | binary(=gpu_golden)'`: 34 run,
  34 passed, 13 skipped, 128.6 s. The sole test
  `every_settings_row_changes_the_image_or_is_listed_inert` (`--run-ignored only`): 1 passed,
  19.0 s. No golden re-blessed. `test-changed --profile gpu --binaries ...` added every gpu
  binary of both packages through the touched shader (the whole gpu tier), so the named
  binaries ran directly.
- **Budgets (main's `scripts/check-budgets.mjs` at a7fba72b, run on this tree; not on the
  branch's base):** flythrough flags 213 over 212; AutoExposure fields 18 over 17; WGSL code
  lines 8094 over 8079; code lines apps/flythrough 52666 over 52626; crates/svet-render 40372
  over 40261. Caps not raised. The branch's diff against cd70ca4b: 426 insertions, 95
  deletions over 14 files (docs and tests included).

## The defaults (owner's window 2026-12-04)

- **The window (live/session-x.log, `== owner note`):** pit "i think 3" (strength 0.5); cave
  "I guess last one was the best" (arm 8: strength 0.5, `--sky-anchor none
  --exposure-highlight off --exposure-max 4`). The owner's decision (orchestrator, the same
  day): strength 0.5 with those limits off, the default.
- **As built:** `AutoExposure::eye()` (and so `Default`, every `RenderSettings` profile,
  `symmetric`, `instant` and the fly-through's adaptation presets and `Q`'s symmetric pass)
  is strength `DEFAULT_EXPOSURE_STRENGTH` 0.5, `sky_anchor_ev` `None`,
  `highlight_percentile` 0; `max` stays 2^4. The fly-through's `OUTDOOR_MAX` 4.0 -> 16.0 and
  `CAVE_EXPOSURE_MAX_EV` 2.0 -> 4.0, so every start's ceiling is +4 EV, arm 4's and arm 8's
  `--exposure-max 4` (a.max = 16). `CAVE_HIGHLIGHT_PULL_EV` 1.5 stays (inert with highlight
  off; arm 8 kept it too). The flags stay; their help, `docs/flythrough.md` and the banner
  name the new defaults (the banner names an anchor when one is set, highlight when on,
  strength when not 0.5; the HUD row names `strength` while not 1, as before).
- **Merges:** main at 133a7864 (9e25f49a), then main at d143c162 (ADR-0033 amended, Plan 0133
  Phase 7; the backlog entry closed). Both clean.

### Tests moved

Pins whose number follows from the new default:
- `exposure::tests::the_default_anchor_is_4` -> `the_default_is_half_strength_under_a_constant_ceiling`
  (strength 0.5, no anchor, highlight 0, max 16, the ceiling `max` with or without a sky).
- `cli::tests::the_outdoor_source_and_its_flags_parse`: the outdoor start's `max` 4.0 -> 16.0.
- `cli::tests::outdoor::the_ceiling_flags_reach_the_auto_exposure`: `(Some(4.0), 4.0)` ->
  `(None, 16.0)`; the banner names `sky anchor 4` and nothing for none.
- `the_exposure_highlight_reaches_the_run`: 99 -> 0 and unnamed; `off` unnamed; 99 named.
- `the_exposure_highlight_pull_reaches_the_run`: the cave's and the pull rows' `max` 4.0 -> 16.0.
- `the_exposure_strength_reaches_the_run`: 1 -> 0.5; the banner names 0.75 and 1, not 0.5; the
  row names 0.5 and 0.75, not 1.
- `hud::modes::tests::the_banner_names_each_change_and_fades_after_three_seconds`: the row
  `... +3.53 EV  scene -6.0 EV  settles +3.53 EV ...` -> `... +3.53 EV  strength 0.50  scene
  -6.0 EV  settles +1.76 EV ...` (no sky: pivot exposure 1, half of 3.53 EV).
- `svet-render::gpu_one_frame::the_example_renders_a_lit_box`: `IMAGE_HASH` 0xb810ab11a32a7c36
  -> 0x964ac6b408f97371 (the floor profile's auto exposure; before/after in live/rebless/).

Mechanism tests that read the anchor, highlight or strength 1 through `eye()`'s old defaults,
now set them explicitly (claims and bars unchanged):
- `svet-render` `exposure/tests.rs`: helper `anchored()` (anchor 4, highlight 99, strength 1)
  in `the_ceiling_follows_the_sky`, `the_ceiling_target_follows_the_sky_in_view`,
  `the_ceiling_target_follows_the_floor_too`, `the_release_is_bounded_by_the_lift`,
  `the_ceiling_steps_at_the_rate` (passed on the new default with a gap of 0, vacuously),
  `strength_1_steps_bit_identically_to_the_meter` (and `symmetric`/`instant` at strength 1).
- `svet-render` `tests/gpu_exposure.rs`: helper `full_eye()` (the same three) in place of
  `eye()` in `adr0033_eye`, the highlight rigs, `a_light_on_steps...`, the ceiling-rate rig;
  `symmetric(2.0)` and `instant()` at strength 1. 11 tests had failed (`check_against_reference`
  steps the f64 reference toward the raw meter). `a_still_scene_holds_the_exposure` stays on
  the new default (passed).
- `cli::tests::outdoor`: the share, floor and lift banner rows take `--sky-anchor 4` (their
  words are written only under an anchor).
- `hud::modes::tests::the_banner_and_row_name_the_sky_anchor`: its auto at strength 1; the
  banner names `sky anchor 4`.

Pins that follow from 0f87f3e9's uniform (128 -> 144 B), not the defaults; its gate did not run
these binaries: `EXPOSURE_GROWTH` `(128 - 96)` -> `(144 - 96)` and `EXPOSURE_BUFFERS` 128 -> 144
in `svet-render/tests/gpu_frame.rs` and `flythrough/tests/support/mod.rs`
(`gpu_frame::frame_bytes_hold_*` x3 and `gpu_look_field::only_a_split_frame_allocates_the_split_list`
read 100137616 against 100137600).

### Goldens re-blessed (lavapipe, `SVET_BLESS=1`)

`apps/flythrough/tests/golden/`: `outdoor_forest_afternoon.png` (SSIM 0.9541 under 0.98),
`sky_empty_noon.png` (85.92 % over 2/255), `sky_empty_sunset.png` (34.86 %), `sky_empty_night.png`
(blessed with the sunset; mean luma 202.1 -> 178.7). Before/after sheets: live/rebless/index.md
(untracked), for the owner before the merge.

### Gate (this tree)

- **gpu, every gpu binary of flythrough and svet-render (exclusive perf lock, lavapipe,
  `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, 4 jobs, load 9.71 before, 8.7..15 during), before the
  test fixes:** 366 run, 347 passed, 19 failed, 256 skipped, 1189.9 s; the 5 sole tests in
  reach 5 passed, 45.9 s.
- **bless run** (the three outdoor golden tests): 3 passed, 36.1 s.
- **after the fixes, unblessed:** `gpu_outdoor_golden`, `svet-render::gpu_exposure`,
  `gpu_frame`, `gpu_look_field`, `gpu_one_frame`: 38 run, 36 passed, 2 failed (the two
  `EXPOSURE_BUFFERS` pins, fixed after), 170.3 s, load 15.0 after; `gpu_frame` again: 15 run,
  15 passed, 51.7 s, load 20.9 before, 32.2 after.
- **Budgets (`check-budgets.mjs`):** flythrough flags 213 over 212; AutoExposure fields 18 over
  17; WGSL code lines 8094 over 8079; code lines apps/flythrough 52657 over 52626;
  crates/svet-render 40387 over 40261. Caps not raised.
