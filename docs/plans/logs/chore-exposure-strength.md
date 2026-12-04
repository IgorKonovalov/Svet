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

