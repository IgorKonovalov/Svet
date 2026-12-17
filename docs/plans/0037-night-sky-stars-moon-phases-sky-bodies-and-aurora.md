# 0037: The night sky: a star field, the moon's phases, sky bodies the game lists, an aurora that lights the ground, and a night tint

> **Status:** approved (2026-10-22)
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md)
> **Related ADRs:** [ADR-0032](../adrs/0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md)
> (proposed with this plan), ADR-0026, ADR-0027, ADR-0030, ADR-0043, ADR-0046, ADR-0055, ADR-0061, ADR-0070 (Decision 8
> rests on it), ADR-0090.
> **Source:** the owner's question of 2026-10-22 about a comet and northern lights at night, the outdoor batch's
> standing answers (the game sets time; readings on both adapters), and the owner's answers that the night look is a
> blue-shifted, desaturated tint (2026-10-22) and that no flicker and no aliasing come first (2026-11-03).
> **Starts after:** [Plan 0035](done/0035-aerial-perspective-and-volumetric-clouds-with-cloud-shadows.md) closes and merges,
> before Plan 0036 (owner, 2026-11-17, Plan 0036's question 2). The base is main after that merge. It builds on [Plan
> 0032](done/0032-sun-and-sky-hillaire-atmosphere-time-of-day-and-an-outdoor-testbed.md)'s "Interface for Plans 0033 to
> 0037", on Plan 0086's `E_sky`, on [Plan 0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md)'s
> liquid shader and secondary-ray miss lookup, and on Plan 0035's `CloudUpdate`, `cloud_reconstruct`, `cloud_sky` and
> the composite's `media` section ("What Plans 0036 and 0037 may rely on"). The names `dev` finds in the tree at the
> start commit win; a name that differs is logged.
> **Paths:** the paths below are the tree's at the 2026-11-17 re-read (main 3b3986d0). `dev` re-reads every path at the
> start commit; a moved path is not a deviation. An older name resolves through "Where things moved" in [Plan
> 0045](done/0045-structure-pass-split-the-mega-files-share-the-fixtures.md).
> **Readings** go in `docs/plans/logs/0037.md`, started at Phase 1 from an existing log's shape.

## TL;DR

A seeded star catalogue to magnitude 6.5 (or one the game supplies) turns with the time of day and the latitude and
hides behind clouds and the moon; each star is drawn by its flux, so its brightness does not depend on the jitter or the
resolution. The moon shows its phases. The game lists sky bodies each frame; a comet's tail points away from the sun. An
aurora of curtains 90 to 320 km up, animated by the game's time, is marched at quarter resolution on sky pixels. Its
glow lights the ground through Plan 0086's `E_sky`, which gains a small hemisphere map of the night's light, and through
no other path. A night tint moves dark pixels toward a desaturated blue the game sets without changing their luminance.
All of it is off by default and costs nothing off.

## Context & problem

After Plans 0032 to 0036 a miss pixel at night shows the sky-view LUT (the moon's in-scattering) plus the moon's flat
disc, under clouds, and nothing else. The first consumer is underground and sets the sky off; it must see no change. The
engine names no game concept: "comet" and "meteors" are testbed presets of one body primitive. ADR-0032 holds the why.

**Light on the ground** (ADR-0070, Plan 0086). The sky term at a face is `v(n) E_sky(n)`: a visibility baked per brick
direction into the store, times six axis irradiances reduced each frame from the sky-view LUT (or from `cloud_sky` under
Plan 0035's clouds). The sky ray runs only where the store is stale and scores 1 or 0. The probes and the baked emissive
store take no sky term (ADR-0043, ADR-0046), so the night's light reaches the ground only through `E_sky`.

- **Units.** `SUN_ILLUMINANCE` is 3000 frame units (`sky.rs`) for about 127 500 lux. A magnitude-0 star gives about
  2.54e-6 lux, so `3000 x 2.54e-6 / 127 500 = 5.98e-8` frame units. The testbed's moon is `E_sun / 400 000 = 7.5e-3`
  (`MOON_OVER_SUN`). At `OUTDOOR_MAX` 4.0 stars show to about magnitude 4 to 5; `Night::star_gain` is for a game that
  wants more.
- **Aurora geometry.** A sharp lower border near 100 km, green (557.7 nm) above it, red (630.0 nm) from about 180 to 300
  km. With ground radius `R = 6360 km`, a ray from the ground crosses a shell from 90 to 320 km over 230 km straight up;
  423.19 km at 30 degrees of elevation (176.38 to 599.58 km); 781.85 km at 10 degrees (435.92 to 1217.77); 969.01 km at
  0 degrees (1073.73 to 2042.74). A 1 km curtain at 150 km subtends 0.38 degrees: eight 1080p pixels.
- **The moon's phases.** A Lommel-Seeliger sphere (Jensen et al. 2001) at phase angle `alpha` has disc-integrated
  brightness, relative to full, `Phi(alpha) = 1 - sin(alpha/2) tan(alpha/2) ln(cot(alpha/4))`: 0.7440 at 45 degrees,
  0.3768 at 90, 0.1760 at 120, 0.0453 at 150, 0 at 180. The real moon falls faster: Allen's law `m(alpha) = -12.73 +
  0.026 alpha + 4e-9 alpha^4` (degrees) gives 0.3353 of full at 45 degrees, 0.0910 at 90 and 0.0116 at 135.

## Decision

We build ADR-0032's night sky in `svet-render`, in a new `night` module behind `Frame::set_night(Option<Night>)`. `None`
is the default, and with `None` every image is byte for byte the same. ADR-0032's Decision states each mechanism; the
items below add what the code needs.

1. **The composite's order for a primary miss.** At the miss site (`composite.wgsl`: `c = (sky_radiance(d) +
   body_disc(d)) * ex`) we start from `B = texture(d) + stars(d)`. Each opaque body (and the moon's disc) lays its
   coverage `a` over it as `B (1 - a) + L_body`. Additive bodies and the aurora add on top. The airglow adds last: it
   sits at 90 km, in front of the moon. The sum is multiplied by the atmosphere's transmittance along `d`;
   `sky_radiance(d)` and the sun disc are added; the whole is multiplied by `exposure_now()` once, ahead of the variant
   select, so both variants and the meter carry it. Plan 0035's `media` section and the layers follow.
2. **Stars.** `StarCatalog::generate(&StarParams)` builds the seeded field on the CPU. Star `i` of `N` (brightest first)
   takes `u = (i + h_i) / N` with `h_i` a PCG hash of `(seed, i)` in `[0, 1)`, and magnitude `m = limit + log10(u) /
   slope`, clamped to `brightest`: the number brighter than `m` is `N 10^(slope (m - limit))` within one, by
   stratification. Directions are uniform on the sphere from two more hashes. A star's colour comes from its temperature
   through a table of blackbody colours in linear sRGB of unit luminance (Wyman, Sloan and Shirley 2013).
   `StarCatalog::from_stars` takes a supplied list. Per star the composite adds `E_star x fraction / Omega_pixel`, the
   fraction of a Gaussian of sigma `star_psf_px` (internal pixels) inside the pixel's jittered box being a product of
   two `erf` differences. The loop is skipped where the catalogue's brightest star would be under 1/256 of the pixel's
   sky radiance.
3. **The celestial frame.** `celestial_to_world(sidereal_angle, latitude)` rotates the celestial frame (+z the pole, +x
   the zero of right ascension) to world axes (+x east, +y north, +z up): a star at `(ra, dec)` lands at
   `body_direction(theta - ra, dec, latitude)`. The game sets the sidereal angle; the testbed uses the sun's hour angle
   (`DECLINATION` 0, an equinox).
4. **Twinkle, airglow and the sky texture.** A star's flux is multiplied by `1 + a n(i, t)`: `n` a smooth hashed noise
   in `[-1, 1]` of the star's index and `Night::time_s`, `a = twinkle x clamp((X
   - 1) / 9, 0, 1)`, air mass `X = 1 / sin(elevation)`. `Frame::set_sky_texture` takes an optional `rgb9e5ufloat` cube
     map in the celestial frame, scaled by `Night::texture_scale`.
5. **The moon's phases.** `BodyLook::{Flat, Lit { earthshine }}` and an optional texture apply to the moon
   (`Night::moon_look`) and to every sky body. Lit shading draws a sphere lit from the sun's direction with weight `w =
   2 mu0 / (mu0 + mu)` (`mu0 = n.s`, `mu = n.v`). The radiance is normalised so the disc's flux equals the body's
   illuminance: `L = E w / (Omega Phi_c)` with `Phi_c = max(Phi(alpha), 1e-4)`. Earthshine adds `earthshine x E / (Omega
   Phi_c)` where `mu0 <= 0`. **The clamp of the division by `Phi` at 1e-4 is the only guard** (not a switch on `Phi`).
   `moon_phase_illuminance(full, alpha)` is Allen's law; `phase_angle(sun, body)` is `pi - acos(s.m)`. The moon stays
   Plan 0032's light: the game passes the phase-scaled illuminance.
6. **Sky bodies.** `Frame::set_sky_bodies(&[SkyBody])` writes up to `MAX_SKY_BODIES` into a buffer reserved once, and
   returns an error beyond that. A body narrower than half an internal pixel is splatted like a star. A tail is a fan
   along a great circle from the head: radiance `L0 exp(-s / length) exp(-(q / (width + spread s))^2)` for angular
   distance `s` along the axis and `q` across it. The CPU culls the list to the bodies whose disc or tail can reach the
   view.
7. **The aurora.** Emission at a point is `F(x, y) P(h)`. `F` sums, over the 1 to 4 curtains, a Gaussian of the signed
   distance to a line warped by fold noise drifting with `time_s`, times `1 - contrast + contrast r(s, t)`, `r` the
   striation noise along the curtain (a 256 x 256 `rg8unorm` tile from the seed). `P` is the green exponential above a
   sharp lower border, the red band above it, and the edge colour's thin fringe at the border. `aurora.wgsl` marches
   each texel of a buffer at half the internal size per axis whose 2 x 2 internal pixels hold a miss: 32 steps through
   the shell segment from a blue-noise offset. Each step integrates the curtain Gaussian along the step with `erf`, from
   the signed distances at its ends; `P` is read at the step's closest approach to the curtain. It writes radiance and a
   validity bit, and skips a texel where the reconstructed cloud transmittance is under 0.01 or the aurora's peak is
   under 1/256 of the sky's radiance. Plan 0035's `CloudUpdate` and its reconstruction serve it with the aurora's own
   buffers, zero wind and the shell's mid distance as depth. The composite upsamples it bilinearly with zero weight on
   invalid texels, on miss pixels only.
8. **Night light, through `E_sky`** (ADR-0070, Plan 0086; this replaces ADR-0032's sky-ray read). `night_light`, a 128 x
   64 `rgba16float` map over the upper hemisphere (azimuth by elevation) with a mip chain, is rebuilt every frame while
   a night is set, before the light pass. It holds the aurora marched at 16 steps, the background, the catalogue's mean
   radiance (its total flux over `4 pi`, a CPU constant) and the sky texture's lowest useful mip, times the atmosphere's
   transmittance. Plan 0086's reduction gains it: `E_sky(axis)` for each of the six axes is the cosine-weighted integral
   of `sky_radiance` (or `cloud_sky`) **plus `night_light`** over the hemisphere about that axis, so every face reads
   the night's light through its baked visibility, with no per-pixel ray, no target and no history. `night_light(d)`
   (the lookup, in `night.wgsl`) is also added at Plan 0034's secondary-ray miss and at the background of the march that
   fills `cloud_sky`, so under clouds `E_sky` carries the night's light through `cloud_sky`, and clouds hide it. The sky
   ray, where the store is stale, scores a visibility and reads no map. `night.wgsl` is composed into the reduction
   pass's module and the liquid pass's, never into `bake_source()`. **Lost by design:** the aurora's directional
   shadowing on the ground is averaged into six axis values (ADR-0070's Negative; the Followup buys it back). A changing
   night light raises neither `LIGHTING_LIGHTS_CHANGED` nor `LIGHTING_EMISSION_CHANGED`; it adds its own now-and-then
   pair to the upscalers' comparison (`sky_light_changed` in `sky.wgsl`, or beside it, in every upscaler input that
   calls it): the map's cosine-weighted zenith irradiance for this frame and for one frame older, one CPU-side scalar
   triple read from the map's top mip.
9. **The night tint** (the owner's answer, 2026-10-22). `NightTint`, set by `Frame::set_night_tint` and independent of
   `Night`, is ADR-0032's decision 4 with Phase 8's formula. `Y` is the pre-exposure luminance, read from the
   composite's `c / ex` where the meter reads it, so a bright lamp at night keeps its colour. The mix keeps `Y` exactly,
   so the meter, the stars' flux and every luminance test are unchanged. It runs after the layer and the meter's read
   and before the tone map (`select(display(c), c, HDR_TARGET)`), in both variants.

**Settings and inputs** (ADR-0055, Plan 0069). `RenderSettings` gains `night.aurora_update: CloudUpdate` (`Settle`),
`night.star_psf_px: f32` (`Settle`, Phase 2's pick as the Floor value) and `night.twinkle: f32` (`Live`), each a
`FIELDS` row with a `with_test_value` arm, a `PROFILE_PICKS` row (Floor `OneInFour`, Portable `OneInSixteen`) and the
fly-through's `render_settings()`. The six `Frame::set_*` calls of Data shapes are per-frame inputs or data in
`NOT_SETTINGS`, or `every_setter_is_a_setting_or_an_input` fails. The tint's values are the testbed's, passed through
`set_night_tint`, not settings rows.

## Architecture diagram

```mermaid
flowchart LR
    T[game or testbed clock:\nsidereal angle, time_s,\nbody list, aurora state] --> N
    subgraph render [svet-render]
        N[Night uniform\nbodies buffer] --> NL[night_light map\naurora 16 steps + airglow\n+ mean starlight]
        NL --> SL[night_light d added at:\nE_sky reduction, liquid misses,\ncloud_sky background]
        SL --> D[(sky term v x E_sky\nPlan 0086)]
        N --> A[aurora.wgsl\nquarter res, sky pixels]
        CR[(cloud transmittance\nPlan 0035)] --> A
        A --> R[cloud_reconstruct\nzero wind, by direction]
        SC[(star catalogue\ncube-binned)] --> C
        R --> C[composite miss site:\nstars, bodies, aurora,\nairglow x T_atm + sky,\nthen clouds]
        N --> C
        C --> X[meter, tint,\ntone map]
    end
```

## Implementation phases

Each phase ships as its own commit; the architect reviews once at the end, in a fresh session.

**Exploration (owner, 2026-11-10, lane rules 2b).** Phases 1 to 9 are exploration, gated by the owner's window in
Phase 10. Each lands its CPU tests of data, determinism and API. Every test below that judges the image (goldens,
pixel floors, stillness, settle and difference bars) runs as a reading from `live/`, a `mod reading` or the strip
tool, recorded in the readings log, and becomes a test in Phase 11 against the picks. The mechanisms and bars stand.

**Tests and tiers.** A render phase runs the gpu tier on the `gpu_*` binaries it names. **Every wall time below (in
brackets) is an estimate on lavapipe: nothing was run.** A test over 10 s on lavapipe (`docs/nfr.md` section 7) is born
`#[ignore = "soak"]`, and where that would take a phase's only gated bar, the phase names a smaller gated variant.

**Goldens.** Every golden is blessed on lavapipe at 320 x 180: at most 0.1 % of pixels differ by more than 2/255 in any
channel. They go in a new `apps/flythrough/tests/gpu_night_golden.rs` on `gpu_outdoor_golden.rs`'s rigs (`Empty`,
`Hills`, `vfov` 70), not `gpu_golden.rs` (near the file cap). Every existing golden stays byte-identical while `Night`
and `NightTint` are `None`: the earlier goldens drive `Frame` directly, so the testbed's new defaults leave them alone.

**The analytic rig.** The analytic tests use a 320 x 180 frame with a 90 degree horizontal field (`f` = 160 px), jitter
off unless the test names it. "Probe dispatch" is a test-only compute entry in `night.wgsl` that evaluates a shader
function over a grid into a storage buffer; Phase 1 builds it. "Flux" in a bar is the sum of `radiance x Omega_pixel`,
with `Omega_pixel = cos^3(theta) / f^2`.

**Entries, not keys** (ADR-0061, Plan 0080). The stars cycle, the moon-phase step, the bodies cycle, the aurora cycle
and the tint toggle are `Press::Menu` entries of `toggles.rs` (group `Lighting`), no key; an entry's `get` is the
banner's word; `--keys` lists them; `every_toggle_and_action_is_an_entry` and `the_source_reads_no_key_the_tables_miss`
pass. No phase names a binding or a flag bit: `dev` takes the next free slot at the phase's start. The banner's mode
word is the contract: in each of Phases 1, 3 to 6 and 8 the fly-through's banner test (no adapter, under 1 s) finds the
entry's words in turn on `Modes::line()` (`stars off`, `stars on`, `stars twinkle`; `moon phase 0` by 45 to `moon phase
315` and back to 0; `sky bodies none`, `comet`, `meteors`; `aurora off`, `quiet`, `active`, `storm`; `night tint on`,
`night tint off`), then the banner empty 3 s after the last; that is a done-when of each of those phases and of Phase 9.

**Where things are** (re-read 2026-11-17; the tree's names win):

- **The night files:** `crates/svet-render/src/night.rs` (with its unit tests), `shaders/night.wgsl`, `composite.wgsl`,
  a new `frame/night.rs` (on `frame/sky.rs`'s pattern; `SkyUniform` has one free word, so the night uniform is its own)
  and `tests/gpu_night.rs`.
- **The frame:** `frame/encode.rs` (`FRAME_PASSES`, near the file cap: `night_light` goes before `light`, `aurora` and
  `aurora_reconstruct` between `gather` and `composite`, all before `upscale`, which
  `fsrs_passes_close_the_frame_passes` pins), `frame/compose.rs` (`shader_sources`). `composite.wgsl` group 2 uses
  bindings 0 to 10, declared in three places (`frame/pipelines.rs`, `frame/upscale.rs` `composite_hdr_pass`,
  `frame/encode.rs`). `LIGHTING_SKY_CHANGED` is bit 10 (`frame/settings.rs`; bits 11 and 16 up are free).
- **The switch files:** `cli/outdoor.rs` (the flags; `cli/flags.rs` is near the cap), `cli/tests.rs`, `toggles.rs`, a
  new banner module (`hud/modes.rs` is at the cap), `run/frame.rs` (`set_night` goes beside the clock's `advance` and
  `set_sky`), a new `apps/flythrough/src/night.rs` beside `daylight.rs` (`Clock`, `LATITUDE_DEG` 45),
  `docs/flythrough.md` (every key and flag).

### Phase 1: A seeded catalogue, the celestial frame and stars on miss pixels (walking skeleton)
- **Owner skill:** dev
- **What:** Decisions 2 and 3 with a white star colour, `erf` as Abramowitz and Stegun 7.1.26, and the probe-dispatch
  entry. The fly-through gets `--night off|on` and the stars entry.
- **Files touched:** the night files (new), `settings.rs` (`NOT_SETTINGS`, the rows), `lib.rs`, the switch files, new
  `gpu_night_golden.rs`, new golden `night_empty_stars.png`.
- **Done when** (GPU tests in `gpu_night.rs`, unit tests in `night.rs`):
  1. `the_seeded_magnitude_law_counts_within_one` (unit, under 1 s): for `StarParams::default()` at seed 1 (count 9000,
     limit 6.5, slope 0.5, brightest -1.5), the stars brighter than 0.5, 2.5 and 4.5 number 9, 90 and 900, each within 1
     (`9000 x 10^(0.5 (m - 6.5))`), and all 9000 are at most 6.5. Two generations at seed 1 are equal star for star;
     seed 2 differs.
  2. `the_celestial_frame_agrees_with_body_direction` (unit, under 1 s): for 64 seeded `(theta, latitude, ra, dec)`,
     `celestial_to_world(theta, latitude) x unit(ra, dec)` equals `body_direction(theta - ra, dec, latitude)` within
     1e-5. At latitude 45 degrees the pole lands at elevation 45 degrees toward +y for `theta` 0, 90, 180 and 270
     degrees.
  3. `a_star_lands_where_the_geometry_says` (3 s): a one-star catalogue at `ra = 0`, `dec = 0`, latitude 45 degrees,
     `theta = 0`, the camera facing south pitched up 45 degrees: the star's flux-weighted centroid is the image centre
     `(160, 90)` within 0.1 px. At `theta = 15` degrees it is the projection of `body_direction(15 degrees, 0, 45
     degrees)` within 0.1 px.
  4. `a_stars_flux_is_the_same_at_every_jitter` (probe dispatch, a uniform test sky with transmittance 1; 5 s): for a
     star of illuminance `E = 1e-4` at an arbitrary sub-pixel position, the flux over the 9 x 9 pixels around it equals
     `E` within 1 %, at `star_psf_px` 0.6 and 1.0, at every offset of FSR 2's sequence at scale 1.5
     (`fsr2::jitter_offset` over its 18 `jitter_phases`) and of the frame's own `jitter_at` sequence where the tree
     still has one.
  5. With `Night` `None`, every existing golden is byte-identical, and `night_none_reserves_nothing` (2 s) reads
     `frame_bytes` equal before and after `set_night(None)`.
  6. `night_empty_stars_golden` (6 s) blesses `night_empty_stars.png`: an empty world, Plan 0032's sky with the sun and
     the moon at -45 degrees, seed 1, latitude 45 degrees, the camera facing north pitched up 45 degrees, manual
     exposure 4.0, `zero_mag_illuminance` 1e-5.

### Phase 2: A still star through the upscalers, measured before the splat is built on
- **Owner skill:** dev
- **What:** `reading::star_spread_through_the_upscalers` in `gpu_night.rs` renders a magnitude-1 star on a black uniform
  test sky (transmittance 1, manual exposure 4.0, still camera) off a pixel centre, 36 settle frames then 36 measured
  (two of FSR 2's 18-phase sequences).
- **The table** (to the log): for each of `star_psf_px` 0.25, 0.6 and 1.0, under FSR 2 at 1.5 with sharpness 0 and with
  the fly-through's default sharpness, and under every other upscaler the tree has at the start commit (read, gates
  nothing): the summed display-linear output over a 13 x 13 output window per frame; its spread over the 36 frames,
  `(max - min) / mean`; and its mean over the composite's flux scaled to output pixels.
- **The stop rule.** The default `star_psf_px` is the smallest of 0.6 and 1.0 whose spread under FSR 2 at 1.5, at the
  default sharpness, is at most 10 %, and whose mean is within 25 % of the composite's flux. Both thresholds are
  proposals. **If neither value meets both, `dev` stops and the architect amends the plan before Phase 3.** The named
  candidates are a wider splat with the flux kept, a star term marked reactive so FSR 2's lock does not hold it, or
  stars added after the upscaler at output resolution; none is built without the reading.
- **Files touched:** `gpu_night.rs`, `night.rs` (the default `star_psf_px`), the log.
- **Done when:**
  1. The log holds the table and the default `star_psf_px` with the rule that chose it, or the stop.
  2. `a_still_star_holds_through_fsr2` in `gpu_night.rs` (72 frames at 320 x 180 under FSR 2 at 1.5; 15 s): at the
     default `star_psf_px` the spread is at most 10 % and the mean is within 25 % of the composite's flux. It also
     asserts the spread at 1.0 is at most that at 0.25, printing both.

### Phase 3: The stars' look: colour, twinkle, a band, airglow and a sky texture
- **Owner skill:** dev
- **What:** Decision 4 and the colour of Decision 2. Temperature is log-uniform in 3000 to 12 000 K and
  `color_saturation` is 0.6 (guesses); the blackbody table has 64 entries over 1000 to 40 000 K in log steps,
  luminance 1. `StarBand { pole, fraction, width }`: a band star's latitude from the band's plane is uniform within
  `+-width`. The sky texture's face is up to 1024, with mips.
- **Files touched:** the night files, the switch files.
- **Done when** (GPU tests in `gpu_night.rs`, unit tests in `night.rs`):
  1. `the_blackbody_table_runs_red_to_blue` (unit, under 1 s): the 3000 K entry has `R > G > B`, the 15 000 K entry `B >
     G > R`, the 6500 K entry's largest channel is under 1.15 times its smallest, and each entry's luminance (Rec. 709
     weights) is 1 within 1e-3.
  2. `twinkle_grows_with_air_mass` (probe dispatch, a uniform test sky, `twinkle = 0.5`; 4 s): a star at the zenith
     reads the same flux, bit for bit, at 32 values of `time_s` spaced by 0.05 s. A star at elevation 10 degrees differs
     between at least two of those times, and every reading lies within `E (1 +- 0.2644)` (`X = 5.759`, `a = 0.5 x 4.759
     / 9`).
  3. `the_band_holds_its_fraction` (unit, under 1 s): with `fraction = 0.3` and `width = 10` degrees, the stars within
     10 degrees of the band's plane number at least `0.3 x 9000 = 2700` plus `0.7 x 9000 x sin(10 degrees) = 1094`, less
     3 %. Phase 1 bar 1's counts are unchanged.
  4. `airglow_sits_behind_the_atmosphere` (an empty world, the sun and the moon at -45 degrees, stars off; 3 s): a pixel
     at the zenith reads `background x (0.9404, 0.8677, 0.7623)` within 1 % (Plan 0032's zenith transmittance).
  5. `the_sky_texture_turns_with_the_sidereal_angle` (4 s): on a cube map black but for a 3 x 3 patch of radiance 1 at
     the celestial pole, at latitude 45 degrees with the camera north pitched up 45 degrees, the brightest pixel is
     within 1 px of the centre at `theta` 0 and 90 degrees.
  6. `daylight_skips_the_star_loop` (3 s): at noon the composite is byte-identical, stars on or off.

### Phase 4: The moon's phases
- **Owner skill:** dev
- **What:** Decision 5: `BodyTexture { slot, north }`, `Frame::set_body_texture(slot, &[u8])` (256 x 256
  `rgba8unorm-srgb`, one array with mips, allocated on the first call) and the Lit disc at `sky.wgsl`'s `disc_of`.
- **The testbed's moon.** Today it is always full and opposite the sun (`daylight.rs`). `--moon-phase DEG` takes a
  position in the cycle, 0 to 315 in steps of 45: 0 is full, 180 is new, and the moon sits at the sun's hour angle plus
  `180 - DEG` degrees. The phase angle is the fold `alpha = DEG` for `DEG <= 180` and `360 - DEG` above (225, 270 and
  315 give 135, 90 and 45), with the lit limb on the other side. The moon entry steps the position by 45 degrees. The
  testbed passes `moon_phase_illuminance(E_sun / 400 000, alpha)` and `Lit { earthshine: 0.002 }` (a guess).
- **Files touched:** the night files, `sky.wgsl` (`disc_of`), `sky.rs`, new `apps/flythrough/src/night.rs` (the
  testbed's moon and, later, its presets), the switch files.
- **Done when** (GPU tests in `gpu_night.rs`):
  1. `the_phase_helpers_match_allens_law` (a unit test in `night.rs`, under 1 s): `moon_phase_illuminance(1, 90
     degrees)` is 0.0910 within 0.5 %, and at 0 degrees exactly 1. `phase_angle` of opposite directions is 0, of equal
     directions `pi`. The testbed's fold maps 225, 270 and 315 to 135, 90 and 45 (a unit test beside the flag's parser,
     under 1 s).
  2. `the_lit_disc_is_the_flat_disc_at_full` (probe dispatch, a test moon of angular radius 5 degrees at the image
     centre, `f tan(5 degrees) = 14.0` px; 3 s): at phase 0, every pixel of the Lit disc equals the Flat disc's within
     1e-5 relative.
  3. `a_lit_discs_flux_is_its_illuminance` (4 s): at phases 45, 90 and 120 degrees with earthshine 0, the disc's flux
     equals `E` within 2 %.
  4. `the_terminator_splits_the_disc_at_quarter` (3 s): at phase 90 degrees with the sun to the right of the moon as
     seen, every pixel whose centre is inside the disc and right of its centre column reads above 0, and every one left
     of it reads exactly 0 with earthshine 0, or `0.002 E / (0.3768 Omega)` within 1 % with earthshine 0.002.
  5. `a_new_moon_is_finite` (3 s): at phase 180 degrees (`Phi` 0, the clamp 1e-4) every pixel inside the disc is finite;
     it reads exactly 0 with earthshine 0, and `0.002 E / (1e-4 Omega) = 20 E / Omega` within 1 % with earthshine 0.002.
     No pixel of the frame is NaN or infinite.
  6. `the_moon_hides_the_star_behind_it` (3 s): with a star behind the disc's centre, the centre pixel reads the same
     with the star in the catalogue and without it.

### Phase 5: Sky bodies and their tails
- **Owner skill:** dev
- **What:** Decision 6, and two testbed presets with the bodies entry. `comet`: a head of angular radius 0.05 degrees
  and a tail of length 12 degrees away from the sun, above the western horizon. `meteors`: a seeded schedule in the
  testbed's time: a radiant, a start every 2 to 8 s, 0.3 to 1.0 s lives, 10 to 30 degrees per second away from the
  radiant, a trail `Toward` the radiant.
- **Files touched:** the night files, `apps/flythrough/src/night.rs`, the switch files, `gpu_night_golden.rs`, new
  golden `dusk_comet.png`.
- **Done when** (probe dispatch or lavapipe readback of pre-display radiance, a uniform test sky with transmittance 1,
  jitter off; each test in `gpu_night.rs`, 3 to 4 s):
  1. `a_flat_body_covers_its_disc`: a Flat body of angular radius 2 degrees at the image centre covers an area (the sum
     of its edge coverage) of 98.07 px within 2 % (`r = 160 tan(2 degrees) = 5.587` px). The same body 20 degrees right
     of the view axis on the horizon has its coverage centroid at x = 218.24 within 0.25 px (`160 + 160 tan(20
     degrees)`), y = 90 within 0.1 px, and an area of `98.07 / cos^3(20 degrees) = 118.2` px within 3 %.
  2. `a_tail_points_away_from_the_sun`: a head at elevation 15 degrees in the view's centre, the sun at the same azimuth
     at elevation -7 degrees: the tail's flux centroid (outside the head's disc) lies at x = 160 within 0.5 px and above
     the head, and the rows below the head's centre hold under 1 % of the tail's flux. With `Toward(dir)` for a `dir` 30
     degrees right of the head, the centroid lies on the projected arc toward it within 0.5 px.
  3. `a_point_body_is_splatted_like_a_star`: a body of radius 0.001 degrees and illuminance `E` reads the same flux as a
     catalogue star of the same `E` within 1 %.
  4. `the_body_list_refuses_one_over_its_cap`: `set_sky_bodies` with `MAX_SKY_BODIES` bodies succeeds, and with one more
     returns the error and leaves the previous list in place.
  5. `dusk_comet_golden` (10 s) blesses `dusk_comet.png`: the outdoor source with seed 1, spawn `outside` facing west,
     18:40 (the sun at -7.05 degrees), the comet preset, stars on, moon phase 180, clouds off, instant auto exposure.

### Phase 6: The aurora
- **Owner skill:** dev
- **What:** Decision 7, with `AuroraDebug::{UniformShell { emission_per_km }, Constant(L)}`, the shell segment as Plan
  0035's `cloud_segment` generalised to any two radii, and the `aurora` and `aurora_reconstruct` passes. `--aurora` and
  the aurora entry choose the preset; `--aurora-update every|one-in-four|one-in-sixteen` the update.
- **The presets** (intensities are guesses tuned at Phase 10): `quiet` is one curtain, green only, peak emission 1e-4
  per km. `active` is three curtains with folds, rays and red tops, 5e-4. `storm` is four curtains with the band
  overhead (the corona), the edge colour on and fast drift, 2e-3.
- **Files touched:** new `shaders/aurora.wgsl`, the night files, Plan 0035's `frame/clouds.rs` and cloud shaders
  (`cloud_segment` shared, `cloud_reconstruct` bindable for the aurora's buffers), `frame/encode.rs`, new
  `crates/svet-render/tests/gpu_aurora.rs`, `apps/flythrough/src/night.rs`, the switch files, `gpu_night_golden.rs`, new
  golden `night_aurora.png`.
- **Done when** (an empty world, the sun and the moon at -45 degrees, stars off, clouds off, update `Every`; each test
  in `gpu_aurora.rs`):
  1. `a_uniform_shell_reads_its_path_length` (5 s): with `UniformShell { emission_per_km: e }`, the texel straight up
     reads `230 e (0.9404, 0.8677, 0.7623)` within 1 %, and the texel at elevation 30 degrees reads `423.19 e (0.8844,
     0.7528, 0.5811)` within 1 %: Plan 0032's zenith transmittance and `exp(-2 x (0.0614, 0.1420, 0.2714))`, the flat
     air mass of 2.
  2. `a_thin_curtain_is_not_missed` (6 s): with intensity 1, no folds, no striations and one straight vertical curtain
     of thickness 0.5 km at 200 km north of the camera, every texel whose ray crosses the curtain's plane between 100
     and 300 km up reads above 0, at 8 steps and at 32. The 8-step and 32-step readings of the texel at elevation 45
     degrees agree within 5 %.
  3. `no_aurora_runs_no_pass` (3 s): with `Night::aurora` `None`, the frame is byte for byte the frame before this
     phase, and the timestamp list has no aurora pass.
  4. `the_aurora_moves_only_with_its_time` (5 s): two frames at the same `Aurora::time_s` are byte-identical, and frames
     at `time_s` 100 and 101 differ in over 1 % of the aurora's pixels.
  5. `an_overcast_sky_skips_the_march` (5 s): under `CloudWeather::overcast()` with its coverage set to 1 (transmittance
     0 on every sky texel, which the test asserts first), every texel skips, and the miss pixels equal those with the
     aurora off.
  6. `the_meter_sees_a_constant_aurora` (4 s): with `Constant(0.05)` and instant auto exposure, the exposure settles at
     `0.18 / 0.05 = 3.6` within 1 % after 2 frames.
  7. `one_in_four_converges_on_a_still_aurora` (two 16-frame series; 12 s): with a still camera on `active` and `time_s`
     frozen, `OneInFour` after 16 frames is closer to `Every` after 16 frames than `Every`'s first frame is. It prints
     both differences; the 64-frame form is soak (45 s).
  8. `night_aurora_golden` (12 s) blesses `night_aurora.png`: the outdoor source with seed 1, spawn `outside` facing
     north pitched up 10 degrees, 00:00, moon phase 180, stars on, `active` at `time_s = 100`, update `Every`, instant
     auto exposure.

### Phase 7: Night light: the aurora and the airglow light the ground through `E_sky`
- **Owner skill:** dev
- **What:** Decision 8: the `night_light` map and its pass, the lookup added at its three sites, and the now-and-then
  pair. No probe shader, bake source or store binding changes.
- **The reading** (no stop rule: with no per-pixel ray at rest the baked path is still by construction, and the
  long-history fallback of ADR-0027 Alternative F is the tree's). `reading::night_light_stillness` in the fly-through's
  `tests/gpu_night_light.rs`, on Plan 0032 Phase 6's rig (the level rock floor, a still camera 40 voxels above it
  looking down at 45 degrees, the filter on, FSR 2 at 1.5 and native), the sun and the moon at -45 degrees, lamp off,
  stars off, prints to the log: the six `E_sky` values frame to frame under `active` at a running `time_s` (a CPU
  readback of the sky uniform, mean and largest step over 64 frames) beside Plan 0032's jump rule; and the stale path (a
  freshly dug floor under `active`, where the ray runs on Plan 0086's pair) against the headlamp's statistics on the
  same floor with the night off: the mean and the 99th percentile of the absolute frame-to-frame change in display
  levels over 64 still frames after 64 settle frames, manual exposure pinned so the floor reads mid-grey.
- **Files touched:** `aurora.wgsl` (the map's entry), the night files, Plan 0086's reduction pass (`sky_view.wgsl` or
  the pass after it, as 0086 Phase 4 lands it), `liquid.wgsl`, `cloud_shadow.wgsl` (the `cloud_sky` background),
  `sky.wgsl` (`sky_light_changed`, the pair) with `fsr2/input.wgsl` and `upscale.wgsl`, `frame/encode.rs`,
  `gpu_aurora.rs`, new `apps/flythrough/tests/gpu_night_light.rs`, `apps/flythrough/tests/gpu_bake.rs`, the log.
- **Done when** (Plan 0032 Phase 6's level scene of a 1024 x 1024 voxel rock floor, the sun and the moon at -45 degrees,
  lamp off, no list light, no emissive material, filter off, manual exposure 1.0, stars off, `UniformShell` aurora
  unless a bar names another; the sky term is read where the temporal pass writes it (the store's part); tests in
  `gpu_night_light.rs` unless named):
  1. The log holds the reading's table.
  2. `the_night_map_is_the_march` in `gpu_aurora.rs` (5 s): its zenith is Phase 6 bar 1's within 1 %.
  3. `the_floor_reads_the_night_maps_cosine_integral` (a 64-frame mean; 10 s): `E_ref` is the read-back map's radiance
     times `cos(theta)` integrated about `+z` on the CPU. The open floor's visibility is 1, so the sky term at the floor
     pixel under the camera, read over the frame's exposure, is within 10 % of `E_ref`, as is a floor pixel 400 voxels
     out.
  4. `a_dark_night_lights_nothing` (4 s): with the aurora, stars and background off, the floor's sky term is exactly 0.
  5. `a_closed_box_takes_no_night_light` (8 s): Plan 0032 Phase 6's closed rock box (`v` is 0) reads under 2 % of bar
     3's value inside, under the camera and at 400 voxels.
  6. `an_overcast_sky_takes_the_night_light` (a 64-frame mean; 12 s): with the coverage-1 overcast of Phase 6 bar 5, the
     floor's sky term (through `cloud_sky`) is under 2 % of bar 3's.
  7. `the_aurora_lit_floor_is_as_still_as_the_lamp_lit_one` (the reading's rig on the picked preset, 128 frames at 320 x
     180 under FSR 2; 25 s, a candidate for the soak mark, in which case a 32-frame native variant stays in the gate):
     the 99th-percentile frame-to-frame change of the aurora-lit floor is at or under the lamp-lit floor's. The
     stale-path arm is a reading.
  8. `a_stepped_aurora_reaches_the_floor_on_the_next_frame` (8 s): with `UniformShell` stepped from `e` to `2 e` between
     two frames, the floor's sky term is within 10 % of its new value on the frame after the step (`E_sky` is read per
     frame with no history), and the upscalers' change mask is set on the floor's pixels through Decision 8's pair.
  9. `a_baked_face_ignores_the_sky` in `gpu_bake.rs` gains a night arm (5 s more): a baked face's emissive words are
     byte-equal with a `Night` and a `storm` aurora set and with `Night` `None` (Plan 0086's visibility words bake
     geometry and do not see the night).
  10. `no_night_changes_the_light_pass` (4 s): with no `Night` the light pass matches the base commit's.

### Phase 8: The night tint (the owner's "movie night" look)
- **Owner skill:** dev
- **What:** Decision 9, independent of `Night` (a lamp-lit cave can use it too), applied to every pixel, hit or miss.
  `--night-tint off|on` and `--night-tint-strength S` (0 to 1); the default is `on` with `--source outdoor` (the owner's
  chosen look) and `off` with the cave source.
- **The formula.** The composite's colour is pre-exposed, so the tint reads `c = colour / ex` and writes back times
  `ex`. With `W = (0.2126, 0.7152, 0.0722)`: `Y = dot(c, W)`; `t = clamp((log10(none_above) - log10(max(Y, 1e-30))) /
  (log10(none_above) - log10(full_below)), 0, 1)` (the floor keeps `log10` defined at `Y = 0`, where `t` is 1); `w =
  strength x t^2 (3 - 2t)`; `h = hue / dot(hue, W)`; `c' = mix(c, Y h, w)`, skipped where `w = 0`.
- **The testbed's values** (guesses the owner tunes at Phase 10): `strength` 0.8, `hue` (0.80, 0.92, 1.30), `none_above
  = 3 E_sun / 127 500` (3 cd/m2, 0.0706 at `E_sun` 3000) and `full_below = 1e-3 E_sun / 127 500` (0.001 cd/m2,
  2.353e-5). A floor of albedo 0.3 under the testbed's full moon (`Y = 7.16e-4`) gets `w = 0.487`, a moonless floor `w =
  0.8`, a noon floor `w = 0`.
- **The tint and noise.** Between the bounds `w` depends on the pixel's own `Y`, so a pixel whose luminance moves from
  frame to frame (a dim wall under the headlamp's sampled shadow) moves in chromaticity too. **If bar 4 fails, `dev`
  stops and the architect amends this phase**; the named candidate is a weight read from a filtered luminance (the
  meter's tile mean around the pixel).
- **Files touched:** the night files, `lib.rs`, new `apps/flythrough/tests/gpu_night_tint.rs`, the switch files,
  `gpu_night_golden.rs`, new golden `night_tint_moonless.png`.
- **Done when:**
  1. `the_tint_follows_its_luminance_ramp` in `gpu_night.rs` (probe dispatch; 3 s). The test uses `NightTint {
     strength: 1, hue: (0.80, 0.92, 1.30), full_below: 1e-4, none_above: 1e-1 }` and an input of chromaticity `(0.6,
     0.4, 0.2)` scaled to unit luminance, `k = (1.4016, 0.9344, 0.4672)`; saturation is `(max - min) / max`, blue share
     `B / (R + G + B)`. The normalised hue is `h = (0.8678, 0.9979, 1.4101)` (`dot(hue, W) = 0.92192`). The ramp is `c
     = Y k` for `Y` in {1, 0.1, 0.01, 0.001, 1e-4, 1e-5, 0}. Each component of `c' / Y` is within 1e-4 of the table. At
     `Y` 1 and 0.1 the output equals the input bit for bit; at `Y = 0` it is exactly 0 and finite. Every output's
     luminance equals its `Y` within 1e-5 relative. Below `none_above` saturation is under the input's and the blue
     share rises strictly as `Y` falls to `full_below`.

     | `Y` | `t` | `w` | `c' / Y` | saturation | blue share |
     |---|---|---|---|---|---|
     | 1, 0.1 | 0 | 0 | `k` | 0.6667 | 0.1667 |
     | 0.01 | 1/3 | 7/27 = 0.2593 | (1.2632, 0.9509, 0.7117) | 0.4366 | 0.2432 |
     | 0.001 | 2/3 | 20/27 = 0.7407 | (1.0062, 0.9814, 1.1656) | 0.1580 | 0.3697 |
     | 1e-4, 1e-5 | 1 | 1 | `h` | 0.3846 | 0.4305 |

  2. `the_tint_off_is_the_frame_before` in `gpu_night.rs` (4 s): with `None` or `strength` 0 the frame is byte-identical
     to the frame before this phase. A `Frame` that renders with the tint on, then off, renders the next frame byte for
     byte as a `Frame` that never set it.
  3. `the_meter_ignores_the_tint` in `gpu_night_tint.rs` (8 s): on bar 5's pose under instant auto exposure, the settled
     exposure is bit-identical, tint on or off.
  4. `the_tint_moves_a_dim_lamp_lit_wall_no_more_than_the_lamp_does` in `gpu_night_tint.rs` (the cave source, a still
     camera 2 m from a rock wall, the headlamp dimmed so the wall's mean `Y` sits at the geometric middle of the
     testbed's bounds, `t = 0.5`, where the ramp is steepest; FSR 2 at 1.5; 32 measured frames after 32 settle frames;
     12 s): the 99th-percentile frame-to-frame change of any display channel over the wall's pixels with the tint on is
     at most 1.25 times that with the tint off, plus one display level (both are proposals). It prints both percentiles
     and the spread of the wall's mean blue share, tint on and off.
  5. `night_tint_moonless_golden` (12 s) blesses `night_tint_moonless.png`: Phase 9's `night_stars_moonless` pose with
     the testbed's tint. The same test renders the pose with the tint off and reads the HDR target over the exposure:
     each pixel's luminance matches within 1e-5 relative, and the mean blue share over pixels with a channel above
     `full_below` is higher with the tint on. It prints both means.

### Phase 9: The testbed's night, the goldens and the readings on both adapters
- **Owner skill:** dev
- **What:** the outdoor source's defaults become `--night on` with stars on, the moon Lit, airglow `background` at 1/100
  of the full moon's sky radiance at the zenith (a guess), no bodies, the aurora off. The testbed sets both `time_s`
  from its one clock. `zero_mag_illuminance` is `E_sun x 2.54e-6 / 127 500` times `--star-gain` (default 1).
- **The HUD and the autopilot.** A stats HUD row beside `SkyRow` (`night_light` is its own row: `sky_row` sums passes
  named `sky *`) shows the night passes' GPU time, the star count, the active bodies and the aurora preset. The
  autopilot prints the `aurora`, `aurora_reconstruct` and `night_light` timestamps, the composite's time with stars on
  and off, and the night's bytes.
- **Files touched:** the switch files, `apps/flythrough/src/night.rs`, `hud/stats.rs`, `run/hud_feed.rs`,
  `apps/flythrough/examples/hero.rs` (`--night`, `--aurora`, `--moon-phase`), `gpu_night_golden.rs`,
  `apps/flythrough/tests/gpu_hud_golden.rs` (if the HUD row moves its golden), new golden `night_stars_moonless.png`,
  `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/nfr.md` section 7, the log.
- **Done when:**
  1. `night_stars_moonless_golden` (12 s) blesses `night_stars_moonless.png`: the outdoor source with seed 1, spawn
     `outside` facing north pitched up 30 degrees, 00:00, moon phase 180, stars at gain 1, `--night-tint off`, instant
     auto exposure. The settled exposure equals `OUTDOOR_MAX` (4.0), because a moonless sky's mean is far under `key /
     max`.
  2. `the_night_goldens_differ` in `gpu_night_golden.rs` (reads the blessed files, no render; under 1 s):
     `night_empty_stars`, `dusk_comet`, `night_aurora` and `night_stars_moonless` differ pairwise in more than 10 % of
     their pixels by more than 8/255. `night_tint_moonless` is left out: it keeps every pixel's luminance, and Phase 8
     bar 5 states its difference as a property.
  3. **Runs on both adapters** (runs, not tests; `--adapter`, quiet box, under the perf lock, 1920 x 1080 output at
     internal scale 1.5, 300 frames after the queue and the streamer are idle, the median of the last 30, three runs
     each; a run that cannot wait for idle says "unsettled"): `flythrough --source outdoor --headless --seed 1 --render
     1920x1080 --internal-scale 1.5 --frames 300 --time 00:00 --moon-phase 180`, with `--aurora off`, `active` and
     `storm`, each update mode for `storm`, and the scattered cloud preset beside clouds off for `active`. Each run
     reads `aurora`, `aurora_reconstruct`, `night_light`, the composite, the light pass and the temporal pass (where the
     sky term is written). The same pose at `--night off` is the baseline; the outdoor frame as Plan 0032 Phase 7 read
     it (5.1 to 5.6 ms RTX, 37.5 to 45.8 ms RENOIR at 1080p) is re-read at the lane's start. `--time 12:00` with the
     night on shows the daylight skip as a composite time within noise of `--night off`. The moonless pose with
     `--aurora off` is also read with `--night-tint on` and `off`.
  4. The frame-time rows are in `docs/nfr/02-frame-budget.md` (the close replaces the ledger's "night sky" row, 0.25 to
     0.65 ms RTX, budgeted), the bytes in `docs/nfr/03-memory.md`, the catalogue's generation time in `docs/nfr.md`
     section 7; the slow adapter's rows are recorded against Portable's 33.3 ms line; the log names the default aurora
     update per adapter.

### Phase 10: The owner's windowed check
- **Owner skill:** human
- **What:** the owner flies the outdoor source at night on Linux (pinged when ready, batched with the other outdoor
  checks), judged on the default, FSR 2 at 1.5; the slow adapter is the update-mode run alone. The flight adds to the
  verdicts' list: clouds off and scattered under the aurora, straight up into a `storm` corona, `--star-gain` at 1, 4
  and 16, the tint under a moonless sky, a full moon and at dusk with `--night-tint-strength` at 0.5, 0.8 and 1.
- **Files touched:** the log (the verdicts), then ADR-0032's Outcome at the close.
- **Done when:** the owner has recorded a verdict on: the stars' brightness and gain; twinkle; the stars in motion (no
  shimmer at scale 1.5, or the `star_psf_px` to keep); the moon's phases and earthshine; the comet and the meteors; the
  aurora presets' intensities and colours; the aurora's motion under the update mode each adapter keeps; whether its
  glow on the ground reads and holds still; the night's darkness (the exposure's `max`, `star_gain` and airglow kept
  under the tint); the tint (its strength, hue and bounds, whether a dim lamp-lit wall holds its colour still, and
  whether the outdoor testbed keeps the tint on by default). Every switch's banner was seen on screen.

### Phase 11: The picks as tests
- **Owner skill:** dev
- **What:** the image tests, goldens and bars Phases 1 to 9 name, written with the values the Phase 10 window settled,
  the readings they replace cited from the log.
- **Files touched:** the `gpu_*` test files and `golden/` images those phases name, the log.
- **Done when:** every image test Phases 1 to 9 name exists, asserts the picked value or the bar the plan states (a bar
  the window moved says so in the log, with the owner's words), and passes in the gpu tier under the lock; each one over
  10 s on lavapipe is `#[ignore = "soak"]` and passes once by name. A test for a mechanism the window dropped is not
  written, and the log names it.

## Data shapes

```rust
// illustrative: crates/svet-render/src/night.rs (every field pub)
struct Night {
    celestial_to_world: [[f32; 3]; 3],  // from celestial_to_world(sidereal, latitude)
    time_s: f32,                        // the game's time; drives the stars' twinkle only
    zero_mag_illuminance: f32,          // frame units; a mag-0 star's illuminance
    star_gain: f32, star_psf_px: f32, twinkle: f32,   // 1.0, Phase 2's pick, 0.0
    background: [f32; 3], texture_scale: [f32; 3],    // airglow radiance, frame units
    moon_look: BodyLook, moon_texture: Option<BodyTexture>, // Flat keeps Plan 0032's disc
    aurora: Option<Aurora> }
struct StarParams { seed: u32, count: u32, limit: f32, slope: f32, brightest: f32,
    temperature_k: [f32; 2], color_saturation: f32, band: Option<StarBand> }
    // defaults: count 9000, limit 6.5, slope 0.5, brightest -1.5, [3000, 12000], 0.6
struct Star { ra: f32, dec: f32, magnitude: f32, temperature_k: f32 }
enum BodyLook { Flat, Lit { earthshine: f32 } }
struct BodyTexture { slot: u8, north: [f32; 3] }
struct SkyBody { direction: [f32; 3], angular_radius: f32, illuminance: [f32; 3],
    look: BodyLook, texture: Option<BodyTexture>, tail: Option<Tail> }
struct Tail { axis: TailAxis, radiance: [f32; 3], length: f32, width: f32, spread: f32 } // radians
enum TailAxis { AwayFromSun, Toward([f32; 3]) }
struct Aurora { seed: u32, intensity: f32,
    color_low: [f32; 3], color_high: [f32; 3], color_edge: [f32; 3],
    bottom_km: f32, top_km: f32, green_scale_km: f32, high_weight: f32, edge_weight: f32,
    band_center_km: [f32; 2], band_azimuth: f32, curtains: u32, spacing_km: f32,
    thickness_km: f32, fold_amplitude_km: f32, fold_scale_km: f32, ray_scale_km: f32,
    ray_contrast: f32, drift_km_s: f32, flicker_hz: f32,
    time_s: f32,                        // the game's time; drives drift and flicker only
    update: CloudUpdate, debug: Option<AuroraDebug> }
struct NightTint { strength: f32,      // 0..1; the weight below full_below
    hue: [f32; 3],                      // linear RGB; normalised to unit luminance
    full_below: f32, none_above: f32 }  // pre-exposure luminance, frame units
pub const MAX_SKY_BODIES: usize = 64;
pub fn celestial_to_world(sidereal_angle: f32, latitude: f32) -> [[f32; 3]; 3];
pub fn moon_phase_illuminance(full: [f32; 3], phase_angle: f32) -> [f32; 3];
pub fn phase_angle(sun: [f32; 3], body: [f32; 3]) -> f32;  // 0 (full) to pi (new)
// Frame::set_night(Option<Night>), set_star_catalog(Option<&StarCatalog>),
// set_sky_bodies(&[SkyBody]) -> Result<(), SkyBodiesFull>,
// set_body_texture(slot, &[u8]), set_sky_texture(Option<SkyTexture<'_>>),
// set_night_tint(Option<NightTint>)
```

The listing is the 2026-10-22 shape: it still shows `star_psf_px`, `twinkle` and the aurora's `update` as fields, which
the Decision's settings paragraph makes `RenderSettings` rows.

A game may run the two `time_s` at different rates or freeze one. Both are `f32` and enter only through `fract`-wrapped
phases: at 86 400 s the step is 7.8 ms; a game running for days wraps them.

`Night` and `Aurora` are `Copy`, and the per-frame setters take values and slices, so the game allocates nothing per
frame. `GpuStar` is 32 bytes: the direction (12), the flux relative to magnitude 0 (4), the colour as three `f16` (8,
with 2 bytes spare) and the index for the twinkle hash (4), plus 4 bytes of padding. `GpuBody` is 96 bytes in six
16-byte rows. The night uniform also holds the night light's zenith irradiance for this frame and for one frame older
(Decision 8).

GPU resources (1080p internal as the worst case; at 720p internal, the default, the aurora rows shrink to 4/9). The rows
marked optional are allocated on their first set; the others total 9 868 636 B, about 9.9 MB (4 684 636 B, about 4.7 MB,
at 720p internal). No frame target and no history is added for the night's light on the ground: it rides in Plan 0086's
`E_sky`.

| resource | format | size | bytes |
|---|---|---|---|
| star catalogue, default | storage, `GpuStar` | 9000 x 32 B | 288 000 |
| star cell offsets | storage `u32` | 6 x 32 x 32 + 1 | 24 580 |
| sky bodies | storage, `GpuBody` | 64 x 96 B | 6 144 |
| aurora noise tile | `rg8unorm` | 256 x 256 | 131 072 |
| aurora history | `rgba16float` | 960 x 540, two copies | 8 294 400 |
| aurora marched samples (amortised modes) | `rgba16float` | 480 x 270 | 1 036 800 |
| `night_light` with its mips | `rgba16float` | 128 x 64 down to 1 x 1 | 87 384 |
| night uniform | uniform | one block | under 256 |
| optional: body textures | `rgba8unorm-srgb` array with mips | 8 x 256 x 256 | 2 796 192 |
| optional: sky texture, face 512 | `rgb9e5ufloat` cube with mips | 6 x 512 x 512 | 8 388 600 |
| optional: sky texture, face 1024 (the cap) | the same | 6 x 1024 x 1024 | 33 554 424 |
| optional: a catalogue at the cap `MAX_STARS` 65 536 | storage | 65 536 x 32 B | 2 097 152 |

## Budgets

Every projection is a guess for the dev box (the RTX 3080 Laptop) at 1080p output and 720p internal on an all-sky night
view: nothing is built. The close replaces each with a reading on both named adapters (with the Cezanne RADV), at a
named commit, in `docs/nfr/02-frame-budget.md` and `docs/nfr/03-memory.md`. The "before" of every row is a run at this
plan's start commit, same pose, `--night off`.

| `nfr.md` figure | projection (a guess) | how the close measures it |
|---|---|---|
| Section 2, Upscale, tone map, post. **The line is already over under the FSR 2 default** (`docs/nfr.md` section 2), so the reading is the delta, not a fit | composite with stars and bodies: +0.05 to 0.15 ms (about 13 star tests per miss pixel); the slow adapter about eight times that. In daylight, a branch. The tint: under 0.01 ms | Phase 9's runs: the composite's timestamp with the night on against `--night off`, at 00:00 and 12:00, and with the tint on against off |
| Section 2, Headroom (entities, volumetrics, game work) | aurora `Every` at quarter resolution, 230 400 rays of 32 steps: 0.2 to 0.5 ms; `night_light` under 0.05 ms; the slow adapter eight times the march, so `OneInFour` is its candidate. Zero with the aurora off, near zero under overcast | `aurora`, `aurora_reconstruct` and `night_light` timestamps, Phase 9's runs, every update mode |
| Section 2, Lighting | the night map's reads (the `E_sky` reduction, the liquid misses), under 0.05 ms | the light pass's and the temporal pass's timestamps, night on against off, same pose |
| Section 3, Everything else in VRAM | 4.7 MB at 720p internal by default, 9.9 MB at 1080p internal, plus the optional textures (Data shapes) | `Frame::frame_bytes` printed by the autopilot |
| Section 7, time to first frame. **The line is already missed** (Plan 0059's close) | the catalogue generated and binned on the CPU, under 5 ms | the autopilot's startup timers, night on against off |
| Section 7, test times | no gate test over 10 s on lavapipe | `node scripts/test-times.mjs` on the tip's gate log |

**The headroom share.** The headroom line is 2.6 ms (`docs/nfr.md` section 2), and Plan 0062's entities read 0.5 to 2.2
ms on it. Plan 0035 owns the table that allots it on the floor across the outdoor plans: 1.0 ms to Plan 0035, 0.8 ms to
Plan 0036 and 0.3 ms to this plan, proposals until measured; Plan 0035's owner question 2 says how the profiles
arbitrate. The 0.3 ms covers the aurora, `night_light` and the composite's star and body share, and stands as the
dev-box bar. The floor projects two to three times the dev box, so the dev-box reading must stay under about 0.1 to 0.15
ms; that likely makes `OneInFour` the aurora's default everywhere, which Phase 9 decides. The slow adapter's reading is
recorded, not gated; a miss is recorded with the profile measured.

**Cost per profile**
([ADR-0090](../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)).
Every look plan states the form each profile applies (Portable, Floor and Plan 0112's Rich) and its reading on that
profile's card. This plan's re-read before its go adds that table here and names which of its switches are the rich
form; until then its forms are its Floor values.

## Risks & open questions

1. **How dark is the night? Answered 2026-10-22 (owner): the tint.** At physical brightness a moonless landscape is
   black and a moonlit one dim. The owner chose the "night look" (Phase 8); `max`, `star_gain` and the airglow are still
   tuned at Phase 10 under it. The tint's bounds are tied to `E_sun`: if the owner retunes it, the testbed's bounds move
   with it.
2. **The aurora's light lags under clouds only.** `E_sky` is read per frame; `cloud_sky` refreshes an eighth of its
   texels a frame, so under clouds a pulsing display lights the ground a fraction of a second late.
3. **Plans 0034 and 0035's names** (`liquid.wgsl`, `frame/clouds.rs`, `cloud_light.wgsl`, `cloud_sky`) are plans' names
   until they land. If `cloud_reconstruct` cannot be bound to the aurora's buffers, `dev` factors its reprojection into
   a shared WGSL function and logs it.
4. **Determinism.** Nothing touches `svet-world`. The catalogue is generated on the CPU from integer hashes with `f64`
   arithmetic and pinned by its counts, not by bytes across platforms. A game that needs a star's or the moon's
   direction in server logic computes it there with the same formulas.
5. **Adapter features.** `rgb9e5ufloat` is a sampled format in WebGPU core; storage textures are `rgba16float`. No
   subgroups, 64-bit atomics or binding arrays (body textures: one array texture).
6. **The gradient history mode** re-shades the headlamp only; the night light is not taught to it.

## What this plan does NOT do

- **Earlier plans' work.** Plan 0032: the atmosphere, the sun and the moon as lights, the sky ray, the exposure model
  and `body_direction` (this plan draws the moon's phase shape and gives the phase's illuminance as a helper; the game
  still sets the moon's light). Plan 0033: the far field (bodies, stars and the aurora show on misses only, so far
  terrain hides them). Plan 0034: stars reflected or refracted in water, a followup (its misses get the night light
  only; a primary ray through glass that then misses shows the stars, as it shows the sky). Plan 0035: the clouds, their
  buffers, the aerial perspective and the media rule (this plan lays the night terms under them and reuses the update
  modes). Plan 0036: weather and lightning.
- **Night light in the probes, in the baked store or on translucent layers,** and any bounce of it. Per-source indirect
  light is a backlog entry.
- Light from sky bodies (a comet or a second moon casts no light or shadow; a second key light is a later plan),
  eclipses, in-scattering of the aurora's glow in the lower atmosphere, the zodiacal light, planets' own ephemerides
  (the game computes directions), motion blur of meteors, a low-light exposure key, a scotopic-luminance brightness
  shift or a spatial night blur (Phase 8 tints chromaticity only), and any server-side or deterministic sky state.

References worth an annotated entry in `docs/references/` (not added by this plan), beside those cited above: Lawlor and
Genetti 2011 and Baranoski et al. 2003 (the aurora), Allen's Astrophysical Quantities, Krawczyk et al. 2005 (the
exposure key not taken), Thompson, Shirley and Ferwerda 2002 and CIE 191:2010 (the tint).

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the readings log.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-11-10 | architect (owner away; each call the recommended option, the owner may overturn any) | all | Review pass: a measuring phase after Phase 1 (the phases renumbered), night light with no target of its own, the proposal thresholds named, no key or binding named, everything judged on FSR 2 at 1.5. |
| 2026-11-10 | owner | 1 to 9, 11 | Test cost: Phases 1 to 9 are exploration; image tests are written in the new Phase 11. |
| 2026-11-13 | architect | all | Plan 0045 moved the files; the Paths note. |
| 2026-11-17 | architect | Decision 8, 7, all | Re-read at main 3b3986d0: night light goes through Plan 0086's `E_sky` (ADR-0070), Phase 7's stop rule and mip pick go, bar 8 is the next frame; tree paths, settings rows, menu entries, the 10 s soak line, the 2.6 ms headroom. |
| 2026-11-17 | owner | header | Runs after Plan 0035, before Plan 0036. |
| 2026-11-28 | architect | Budgets | Cost per profile under ADR-0090, owed at the re-read before the go. |
| 2026-12-03 | architect | all | Plan 0125's names (`StarCatalog`, `color_*`, `band_center_km`, crate-private `jitter_at`). |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases above are the contract.
> This section records what happened.** Observations, never conclusions: no pass list, no self-assessment. Deviations
> and unmet done-whens are **always** disclosed. Keep it shorter than `## Implementation phases`. Readings, gate counts,
> attempts, sweeps and resume notes go to the plan's readings log, `docs/plans/logs/0037.md` (started from
> `templates/readings-log.md`), and this section links it once it exists.

| phase | owner | state | commit |
|---|---|---|---|
| 1: A seeded catalogue, the celestial frame and stars on miss pixels | dev | not started | |
| 2: A still star through the upscalers, measured | dev | not started | |
| 3: The stars' look: colour, twinkle, a band, airglow and a sky texture | dev | not started | |
| 4: The moon's phases | dev | not started | |
| 5: Sky bodies and their tails | dev | not started | |
| 6: The aurora | dev | not started | |
| 7: Night light through the sky ray | dev | not started | |
| 8: The night tint | dev | not started | |
| 9: The testbed's night, the goldens and the readings on both adapters | dev | not started | |
| 10: The owner's windowed check | human | not started | |
| 11: The picks as tests | dev | not started | |

### Notes

_(Deviations from the plan, with the commit, stated without justification. Done-whens not satisfiable as stated, and
what was done instead. Followups noticed and not acted on. One line each. Empty is fine.)_

### Close triggers

_(Facts for the architect. No recommendations, and no suggested version bump.)_

- **What shipped:** feature / fix-only / docs-chore-only
- **Public API changed:** types, traits, functions, shader interfaces, config (list them, or none)
- **Budget readings:** each `nfr.md` figure touched, with its measured value, machine and commit
- **Gate at the tip:** the commands run (build, nextest, doctests, clippy, fmt, deny), exit codes, test counts
- **Outstanding `human` phases:** which, or none

## Followups

- Stars and bodies in calm-water reflections (Plan 0034's reflection ray with the splat at the reflected footprint).
- A night-adapted exposure key (Krawczyk et al. 2005), as its own plan and ADR, if Phase 10 finds the tint alone leaves
  the night too bright or too flat.
- The aurora's directional shadowing on the ground at full map resolution, if the owner misses it: a longer-history sky
  target (ADR-0027, Alternative F).
