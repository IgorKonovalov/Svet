# 0034: Liquid surfaces: analytic waves, traced reflection and refraction rays, and absorption under the surface

> **Status:** approved (2026-10-22)
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in `docs/roadmap.md`
> **Related ADRs:**
> [ADR-0029](../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md) (proposed
> with this plan), [ADR-0047](../adrs/0047-translucent-solids-filter-by-path-length-with-a-baked-reflected-share.md)
> (the path-length law a liquid follows),
> [ADR-0046](../adrs/0046-static-emissive-light-is-baked-per-chunk-when-a-chunk-loads-or-changes.md) (the baked store),
> ADR-0070 (the baked sky, Plan 0086), ADR-0044 (the direct target), ADR-0026 and ADR-0027 (the sky radiance, the key
> light), [ADR-0034](../adrs/0034-fsr-2-ported-to-wgsl-as-the-default-upscaler-candidate.md) (FSR 2), ADR-0012 (the
> translucent class is fixed for the world's life), ADR-0090 (a form per profile)
> **Source:** the owner's answers of 2026-10-22 (outdoors as a general engine capability; liquids render first, flow
> later; decide by measurement, a smooth natural look; readings on both adapters; every testbed toggle shows its mode in
> the window) and those under "Owner answers".
> **Starts after:** [Plan 0033](done/0033-far-field-clipmap-to-a-kilometre.md)'s render half closes and merges; the base
> commit is main after that merge. The M10 order is linear (owner, 2026-11-10): Plans 0032, 0033, 0034, 0035, 0036,
> 0037.
> **Relies on:** [Plan 0032](done/0032-sun-and-sky-hillaire-atmosphere-time-of-day-and-an-outdoor-testbed.md)'s
> "Interface for Plans 0033 to 0037" and nothing else of it; [Plan
> 0058](done/0058-dynamic-lights-a-list-of-analytic-lights-dropped-carried-and-bounced.md)'s direct target and light
> list; Plan 0033 only for secondary rays through `march`. If Plan 0033 closes with a different shape, the architect
> re-reads Phases 2, 4 and 5 before the go.
> **Names:** paths and names are the tree's at main 3b3986d0 (the 2026-11-17 re-read, after Plan 0045's file split). The
> tree's names win, and `dev` re-reads the paths at the base commit.

## TL;DR

A material row can be a liquid (`MaterialFlags::LIQUID`, always with `TRANSLUCENT`), with absorption, scattering, an
index of refraction and two wave scales. The hit pass records the first face where a liquid meets air, bends the ray by
Snell's law and walks on to the floor, which is lit like any other surface. A liquid pass traces one reflection ray and
weighs it against transmission by the exact Fresnel equations; every liquid span absorbs by Beer-Lambert and gains
in-scatter from the floor's light. Waves are a normal, not geometry: eight Gerstner waves and up to 32 ripple rings on
the flat face, animated by the game's time. A camera under the surface sees Snell's window and fog; lava is the same
class, opaque at its surface. The goldens are a lake at noon, the same lake from under water, and a lava pool lighting a
dark basin.

## Context & problem

ADR-0047 (Plan 0059) draws a translucent solid as a filter, and ADR-0029's Context says why that is wrong for a lake:
the ray does not bend, nothing of the world reflects, the tint comes from the albedo instead of a depth colour, there is
no in-scatter, and a camera under the surface sees the same filter in every direction. Outdoors (the owner's M10) water
is the commonest translucent surface, and the roadmap's floor decision already placed it in the brick map. The
consumer's case is a pool in a cave lit by a vein or by lava.

What the phases lean on: the game owns the clock; emissive light and the sky's visibility are baked into the brick store
(ADR-0046; ADR-0070 by Plan 0086 colours the visibility by six axis irradiances `E_sky(n)` at read and puts nothing of
the sky in the direct target); the `direct` target holds the list lights (the headlamp is slot 0) and the key light,
pre-exposed (ADR-0033); the `own` upscaler is still in the tree (`upscale.wgsl` takes the surface point and no bar reads
it).

## Decision

We build ADR-0029. **The liquid is a material class; its surface is the face where it meets a cell that is neither
opaque nor the same liquid; the shading normal there is analytic.**

1. **`svet-world` gains a flag and five carried floats.** `MaterialFlags::LIQUID` and `Material::liquid: LiquidOptics`
   are renderer data carried by the table, as `albedo` is. No voxel data changes and no edit path reads a float.
2. **The hit pass records the surface and bends the ray.** `translucent_march` stops at the first liquid face. A
   translucent solid in front of that face keeps ADR-0047's filter; a liquid voxel is never filtered as glass. On a face
   whose normal is world up (+z, as the cutaway view assumes) the normal is a sum of eight Gerstner waves and the game's
   ripple rings from `LiquidParams`, which the game sets per frame with its own time. The transmitted ray bends by
   Snell's law and is walked to the floor, which becomes the pixel's hit (`HIT_REFRACTED`).
3. **One absorption law, two stores.** A liquid span absorbs by `exp(-(absorption + scattering) L)` per channel over its
   path length `L`, which is ADR-0047's `tint^(L / d)` with the coefficients stated by the row instead of derived from
   its albedo. The composite has one rule: `c = glass_reflected * ex + T_glass * (liquid_add + liquid_mul * c_hit)`. The
   liquid's two terms stay in targets of their own (`rgba16float`), because the reflection ray and the in-scatter are
   computed after lighting and the numeric bars need more than rgb9e5's nine bits.
4. **A liquid pass shades the reflection after lighting.** `liquid.wgsl` runs after `atrous` and `gather` and before
   `composite`. It traces the reflection ray and shades its hit: on a cube face, the brick store's emissive value and
   its sky visibility times `E_sky(n)` (a read-only store binding on this pass, as the hit pass has; `E_sky(n)`
   unoccluded where the hit has no store block, and no sky ray); where there is no face, one stochastic emissive sample
   (`emissive_estimate`); always the hit's own emission, the key light (`key_light_at`) and the list of lights in one
   call (`lights_lit_rgb` or `light_term`: the lamp, slot 0, with one shadow ray, the other fifteen unshadowed). A miss
   reads `sky_radiance(r)` plus the glint, the sun's disc in the form Phase 9 picks (`sky_radiance` holds no disc).
5. **In-scatter takes the floor's light.** The in-scatter `S` along a span is `scattering / (absorption + scattering) *
   (E / PI) * (1 - T)`, with `E` the filtered irradiance the composite reads for that pixel (the `direct` target plus
   the store's part, which holds the emissive and the sky term; pre-exposed, before albedo). That value is shadowed,
   filtered and holds still, and it costs no ray. On a refracted miss `E` is `PI * sky_radiance(+z) * exposure_now()`.
6. **The bake takes no liquid term.** Baked light (emissive, and the sky's visibility) is not absorbed by a liquid.
   Every per-frame lighting ray is: the light pass's shadow rays from a hit under liquid multiply their visibility by
   the liquid's transmittance along the segment, and the sky ray does so where it runs. The switch is a walk-scope
   variable set around `march` by the light pass's callers, as `shadowed()` sets `coarse_span`; `bake_source()` leaves
   it off.
7. **History follows the surface** (Phase 7, measured before it is built): reprojection by the apparent point, the
   surface point's motion and a `reactive_liquid` tuning for FSR 2, and no history or a-trous filter on reflected and
   refracted radiance.
8. **A liquid opaque within one voxel (lava) is its own hit**, lit and emissive like rock; only its reflection is added,
   and none for a rough row.
9. **A floor form and a rich form per profile** (ADR-0090). The reflection is `Sky` on Portable, `Sky` or the
   screen-space `Screen` arm on Floor (the window picks), and `Trace` on Rich; the reflection's settings field joins
   `RICH_FIELDS` with the value `Trace` (Plan 0112: the Rich column of `PROFILE_PICKS`).

The rejected options (displaced geometry, screen-space or planar reflections as the only form, the glass filter kept,
rough reflections through the denoiser, baked absorption) are in ADR-0029.

## Architecture diagram

```mermaid
flowchart LR
    subgraph world [svet-world]
        MT[material table\nLIQUID, LiquidOptics]
    end
    subgraph game [the consumer]
        LP[LiquidParams\ntime, 8 waves]
    end
    subgraph render [svet-render]
        H[hit pass\nliquid face, wave normal,\nbent ray to the floor] --> HB[(hit buffer\nrefracted hit)]
        H --> LR[(liquid record\nt, normal, span)]
        HB --> L[light pass\nper-frame shadow rays\napply liquid depth]
        ST[(baked store\nemissive only)] --> T
        L --> T[temporal, a-trous\napparent-point reprojection]
        LR --> Q[liquid pass\nreflection ray, Fresnel,\nBeer-Lambert, in-scatter]
        ST --> Q
        T --> Q
        Q --> C[composite\nadd + mul x lit hit]
        T --> C --> U[FSR 2\nliquid by surface point]
    end
    MT --> H
    LP --> H
    LP --> Q
```

## Implementation phases

Each phase ships as its own commit; the architect reviews once at the end, in a fresh session. Paths without a crate are
under `crates/svet-render/src/` (shaders under `shaders/`) or, for `cli/`, `run/`, `hud/`, `toggles.rs`, `outdoor.rs`
and `scene.rs`, under `apps/flythrough/src/`.

**Exploration (owner, 2026-11-10; lane rules 2b).** Phases 1 to 8 are exploration, gated by the owner's window in
Phase 9. Each lands its CPU tests of data, determinism and API. Every test below that judges the image (goldens, pixel
floors, stillness and difference bars) runs as a reading (`live/`, a `mod reading` or the strip tool) in the readings
log, and becomes a test in Phase 10 against the picks. The mechanisms and bars stand; only when they become tests
moves.

**Goldens and numeric tests.** Every golden is blessed on lavapipe at 320 x 180 under the harness's floor (at most 0.1 %
of pixels differ by more than 2/255), bakes first (`Frame::bake_until`) where it has emissive light, then renders
`SETTLE_FRAMES`. The three goldens live in `apps/flythrough/tests/gpu_outdoor_golden.rs` (the `Hills` rig). Every
existing golden stays byte-identical in a world with no liquid row, and each phase's run asserts it. Numeric tests read
the liquid targets back with `readback::read_rgba16f` in linear values, lamp off, every filter off, exposure fixed at 1
and the identity tone map unless they say otherwise. "A uniform sky of radiance `s`" is Plan 0032's `Sky::uniform(s)`:
`s` above the horizon, 0 below, no discs and no directional light.

**Tests and tiers.** A phase runs `test-changed.mjs --profile quick` and `--profile gpu --binaries <names>` with the
`gpu_*` binaries it names, under the perf lock; the tip runs the gate tier. **Every time below is an estimate: nothing
was run.** A test `dev` reads over 10 s on lavapipe (60 s on CI; `docs/nfr.md` section 7) is born `#[ignore = "soak"]`,
and the phase keeps a smaller variant of the same claim in the gate. A number that is only logged is printed by the test
that asserts beside it, or lives in a `reading::<name>` inside a `mod reading`; a fly-through run is a run, not a test.
Readings go to `docs/plans/logs/0034.md`.

**Slots, bits and switches.** `MaterialFlags::LIQUID` is 8. The two hit-record flags take bits 10 and 11 of `info.w`,
meaningful when `HIT_ENTITY` (bit 5) is clear (Plan 0033 holds 7 to 9); `dev` extends `unpack_hit`'s kind switch and
gates `rec.instance` readers by `rec.entity`. Group 1's next free binding was 7 at the re-read; `dev` reads the tree at
the base commit. A testbed switch is a `Press::Menu` toggle of `toggles::TOGGLES` (group `Look`) with no key (ADR-0061,
Plan 0080): its `get` is the banner's word, `--keys` lists it, and 0080's `every_toggle_and_action_is_an_entry` and
`the_source_reads_no_key_the_tables_miss` pass. Every new `pub fn set_*` on `Frame` is in `RenderSettings::SETTERS` or
`NOT_SETTINGS`, or `every_setter_is_a_setting_or_an_input` fails.

### Phase 1: The liquid class, the surface record, and a Fresnel sky reflection
- **Owner skill:** dev
- **What:** the walking skeleton. `MaterialFlags::LIQUID`, `LiquidOptics`, `Material::liquid` (a constructor that sets
  `TRANSLUCENT | LIQUID`) and `MaterialTable::is_liquid` in `svet-world`. The GPU material row grows to five `vec4`
  (Data shapes) and carries the liquid bit and the optics; `MATERIAL_LIQUID` joins the prelude's flag constants.
  `translucent_march` stops at the first liquid face. The hit pass writes the liquid record (`liquid_out`) with the face
  normal and the straight ray's hit unchanged. A new `liquid.wgsl` pass writes `liquid_add = F * sky_radiance(reflect(d,
  n)) * exposure_now()` and `liquid_mul = 1 - F`, `F` by the exact unpolarised dielectric Fresnel equations, and the
  composite takes Decision 3's rule. `Frame::frame_bytes` counts the three targets. The outdoor source gains a pond (a
  rock basin filled with a testbed water row, id 9 in `outdoor_materials`, to a fixed height), off the route from
  `MOUTH` to `FOREST` so Plan 0088's path test stays green (liquid voxels are solid to every CPU reader); `OUTDOOR_HASH`
  is re-pinned once with the reason and the pond's columns in the log.
- **Files touched:** `crates/svet-world/src/material.rs`, new `crates/svet-world/tests/liquid_material.rs`,
  `gpu_world/{format,stage}.rs` (the five rows, the liquid bit), `frame/compose.rs` (the flag constant), `walk.wgsl`,
  `hit.wgsl` (the walk's stop, the record), `hitrec.wgsl` (bits 10 and 11), new `liquid.wgsl`, `composite.wgsl`,
  `frame/{targets,encode,pipelines,compose}.rs` (the targets, `liquid` in `FRAME_PASSES` between `gather` and
  `composite`), new `frame/liquid.rs` (state, pipelines, the `LiquidParams` uniform with its defaults, on
  `frame/sky.rs`'s pattern), `lib.rs`, `settings.rs` (`NOT_SETTINGS`), `crates/svet-render/tests/gpu_mirror_alloc.rs`,
  new `crates/svet-render/tests/gpu_liquid.rs`, `outdoor.rs`, `scene.rs`, `apps/flythrough/tests/determinism.rs`.
- **Done when:**
  - `liquid_material.rs`, `a_liquid_row_is_translucent_and_liquid` (CPU, under 1 s): `Material::liquid(..)` reads
    `is_translucent()` and `is_liquid()` true; a row with `LIQUID` and no `TRANSLUCENT` reads `is_liquid()` false.
  - `gpu_mirror_alloc.rs`, `a_liquid_row_without_translucent_uploads_as_opaque` (about 2 s): the upload puts that row's
    voxels in the opaque mask of one brick.
  - `gpu_liquid.rs`, `a_flat_pond_reflects_the_sky_by_fresnel` (about 4 s): over a flat pond (wave amplitude 0) of the
    testbed water (`ior` 1.33) on a floor of albedo 0, under a uniform sky of radiance 1, a view ray meeting the surface
    at incidence 0, 45, 60 and 80 degrees reads `liquid_add` of 0.02006, 0.02752, 0.05913 and 0.34692 within 1e-3 in
    every channel (the exact Fresnel values for n = 1.33, worked in the log), and `liquid_mul` of one minus each.
  - The same test at exposure fixed at 2 and incidence 45 degrees reads `liquid_add` of 0.05504 within 2e-3 and
    `liquid_mul` of 0.97248 within 1e-3: the absolute sky term is pre-exposed once, the factor is not.
  - Every existing golden renders byte for byte (no liquid row in them; the five `vec4` move no pixel), including
    `translucent.png`, whose glass rows are not liquid.
  - `apps/flythrough/tests/determinism.rs` hashes of every world without the pond are unchanged.

### Phase 2: The bent ray, the floor in the hit buffer, and absorption
- **Owner skill:** dev
- **What:** at the surface the transmitted direction bends by Snell's law; a `liquid_span` walk (a translucent-walk
  variant that runs while the cell is the liquid) measures the span to the first non-liquid cell, and the opaque walk
  continues from there along the bent ray. Its hit is the pixel's hit (`HIT_REFRACTED`, and `HIT_UNDER_LIQUID` when
  the span ended on it). The liquid pass multiplies the transmitted part by `T = exp(-(absorption + scattering) L)`
  and adds the in-scatter `S` of Decision 5 per channel (zero scattering gives zero in-scatter, guarded). `add = F *
  R + (1 - F) * S`, `mul = (1 - F) * T`. A refracted ray that misses folds `sky_radiance(t_dir) * exposure_now()`
  into `add`, takes `E = PI * sky_radiance(+z) * exposure_now()`, and flags the record so the composite takes `c_hit
  = 0`. A new test hook, `Frame::set_test_irradiance` (in `NOT_SETTINGS`), writes a constant into the irradiance the
  liquid pass reads. The row's absorption colour is also read at the shallows of Plan 0114's lake (if its Phase 1 has
  merged) at depths of 2, 5 and 20 voxels, for the window to pick the row's colour there; the golden scene stays this
  plan's pond.
- **Files touched:** `walk.wgsl`, `hit.wgsl` (`liquid_span`, the bend, the flags), `hitrec.wgsl`, `liquid.wgsl`,
  `composite.wgsl`, `frame/liquid.rs`, `settings.rs`, `tests/gpu_liquid.rs`.
- **Done when:**
  - `the_refracted_floor_sits_where_snell_puts_it` (about 3 s): a view ray at incidence 45 degrees meeting a flat
    surface at `(x_s, y_s, z_s)` over a floor 20 voxels below reads a hit position of `x_s + 12.5546` within 0.01 voxel
    on the ray's horizontal axis and the floor's `z` (refraction angle `asin(sin 45 / 1.33)` = 32.118 degrees, `20 tan
    32.118` = 12.5546); with `ior` 1.0 the same ray reads `x_s + 20.0`.
  - `ten_voxels_of_water_absorb_by_beer_lambert` (about 3 s): looking straight down through 10 voxels of water with
    absorption `[0.045, 0.006, 0.002]` per voxel and scattering 0, over a floor of albedo 0 and emission `[1, 1, 1]`,
    under a uniform sky of radiance 0: `liquid_mul` reads `[0.62484, 0.92287, 0.96054]` within 1e-3 (`(1 - 0.02006)
    exp(-0.45, -0.06, -0.02)`), and the composite's pixel equals that value encoded within 2/255.
  - `a_scattering_span_gains_the_floors_light` (about 3 s): with absorption 0, scattering `[0.05, 0.05, 0.05]` per
    voxel, looking straight down through 20 voxels onto a floor of albedo 0 under a uniform sky of 0, and the test
    irradiance set to `PI`, `liquid_add` reads `(1 - 0.02006) * 0.63212` = 0.61944 within 2e-3 (`1 - e^-1` of a radiance
    of 1).

### Phase 3: Waves: an analytic normal with the game's time
- **Owner skill:** dev
- **What:** `LiquidParams` carries `time_s`, `gravity` (voxels per s^2, for deep-water dispersion `omega = sqrt(g k)`)
  and eight `Wave`s (direction, wavelength in voxels, amplitude in voxels, steepness); `LiquidParams::wind_waves(dir,
  longest, shortest, steepness)` fills them (wavelengths geometric between the two, directions spread about the wind by
  a fixed table); the frame clamps the sum of `Q k A` to 1 so no crest loops. On a face whose normal is +z, the normal
  is the Gerstner normal (Finch, "Effective Water Simulation from Physical Models", GPU Gems ch. 1) at the face point,
  each wave's amplitude scaled by the row's `wave_amplitude` and its time by `wave_speed`, and each faded by
  `smoothstep(2f, 4f, wavelength)` with `f` the pixel's footprint at the surface (`t_s` times the view's angle per
  pixel, computed as `body_disc` does from `params.views[0]`). The normal starts at `(0, 0, 1)`; each wave, with `theta
  = k dot(dir, p.xy) - sqrt(g k) * speed * time_s` and its faded amplitude `a`, subtracts `dir * k a cos(theta)` in xy
  and `steepness * k a sin(theta)` in z, normalised after the sum. Other faces keep the face normal. The fly-through
  supplies its clock's time (`run/frame.rs`); the engine reads none.
- **Ripple rings (owner, 2026-12-02).** `LiquidParams` gains `rings: [Ring; 32]` and `ring_count`; the game fills
  them each frame (a splash, a bobber, a paddle stroke) and drops the old ones. A wake is a train of rings the game
  emits along a path; the engine has no wake of its own. At a +z liquid face point `p` with `|p.z - z| < 1` voxel,
  `rho = |p.xy - centre|`, `tau = time_s - t0_s`, `x = rho - speed * tau`, `k = 2 PI / wavelength`: for `tau >= 0`,
  `h = amplitude * exp(-decay * tau) * g(x) * sin(k x)` with the envelope `g(x) = exp(-(x / wavelength)^2)`, and the
  normal before normalising loses `dh/drho * (p.xy - centre) / rho` in xy (nothing where `rho < 1e-3`), summed after
  the eight Gerstner waves. Each ring takes the same footprint fade and the row's `wave_amplitude` scale. A ring is a
  function of `time_s` and its own fields: no state, no history, replayed exactly by the same inputs (ADR-0029,
  ADR-0076). The fly-through's menu gains a `Press::Menu` action that drops one ring where the crosshair's ray meets
  a liquid face (wavelength 4, amplitude 0.3, speed 5, decay 0.7: 0.4 m rings at 0.5 m/s, starting values the window
  reads).
- **Files touched:** `frame/liquid.rs` (`LiquidParams`, `Wave`, `Ring`, the uniform), `hit.wgsl` (`wave_normal`),
  `liquid.wgsl`, `run/frame.rs` (the time), `toggles.rs` (the ring action), `tests/gpu_liquid.rs`.
- **Done when:**
  - A unit test in the module that holds `LiquidParams`, `wind_waves_never_loop_a_crest` (CPU, under 1 s): for steepness
    0, 0.3 and 1 the sum of `Q k A` over the eight waves is at most 1.
  - `one_wave_tilts_the_normal_by_its_slope` (about 4 s): one wave (direction +x, wavelength 32 voxels, amplitude 1
    voxel, steepness 0, the other seven of amplitude 0, `gravity` 98.1) at a surface point with phase 0 at `time_s` 0
    reads a recorded normal of `(-0.19267, 0, 0.98126)` within 1e-3 (`k = 2 PI / 32` = 0.19635); at `time_s` 1.43163
    (one period, `omega = sqrt(98.1 k)` = 4.38884) the same; at half a period `(0.19267, 0, 0.98126)`; with the row's
    `wave_speed` 0.5, `time_s` 1.43163 reads the half-period normal.
  - The same test: that wave at wavelength 8 on a surface pixel whose footprint is 4 voxels or more reads `(0, 0, 1)`
    within 1e-4 (faded out).
  - `still_waves_change_no_pixel` (about 3 s): with every amplitude 0 and `ring_count` 0 the frame matches Phase 2's
    byte for byte; a side face of the pond (carved open) reads its face normal at any time.
  - `a_ring_tilts_the_normal_at_its_front` (about 4 s): every Gerstner amplitude 0, one ring at the origin's column on
    the pond's surface height, amplitude 0.5, wavelength 8 (`k` = 0.785398), speed 10, decay 0, `t0_s` 0, read at
    `time_s` 1 along +x: at `rho` 10 (the front, `x` 0, `g` 1, `g'` 0) `dh/drho = 0.5 k = 0.392699` and the recorded
    normal reads `(-0.36553, 0, 0.93080)` within 1e-3; at `rho` 6 (`x` -4, `g = e^-0.25 = 0.77880`, `sin(k x)` 0, `cos(k
    x)` -1) `dh/drho = -0.5 * 0.77880 * 0.785398 = -0.30583` and it reads `(0.29246, 0, 0.95628)`; at `rho` 34 (`x` 24,
    `g = e^-9`) it reads `(0, 0, 1)` within 1e-4; at `time_s` -0.1 (before the ring) `(0, 0, 1)` exactly. With decay 0.5
    the front reads `(-0.23170, 0, 0.97279)` (`0.392699 * e^-0.5 = 0.238184`). The same ring with `z` one voxel above
    the pond's surface leaves every normal at `(0, 0, 1)`.
  - The same test: two frames at the same `time_s` and ring list read the same normals bit for bit, and a ring at
    wavelength 8 on a pixel whose footprint is 4 voxels or more reads `(0, 0, 1)` within 1e-4.

### Phase 4: The traced reflection, and the lake at noon
- **Owner skill:** dev
- **What:** the liquid pass traces the reflection ray from the surface (offset along the face normal as the shadow-ray
  origin is) through `march` and shades its hit as Decision 4 states; the sum is absolute and enters `liquid_add` times
  `exposure_now()`, clamped at `HDR_MAX`. The reflection ray sets Plan 0033's walk-scope "takes the far field" with the
  camera as its level origin (a lake reflects the far hills); the refraction walk and `liquid_span` do not, and this
  plan adds no far-field code. A liquid row whose roughness is 0.3 or more traces nothing and adds no reflection. The
  setting `liquid.reflection: ReflectionMode` is `Trace`, `Sky` (no ray, the miss term only), `Off` (no reflection term)
  or `Screen`, and `liquid.glint: GlintMode` picks the sun's form on a miss (both in Data shapes). The golden
  `lake_noon.png` (the outdoor pond with a rock pillar on its shore, `--time 12:00`, `wind_waves` at steepness 0.3,
  `time_s` 2.0, baked first, `SETTLE_FRAMES`) is blessed.
- **The `Screen` arm (2026-11-28, exploration).** It reflects the composite's own colour along the reflected ray in
  screen space at the internal resolution and falls back to `sky_radiance(r)` where the ray leaves the screen or meets
  nothing. Its readings are its cost on both adapters and its stillness on a slow pan: a screen-space reflection loses
  what leaves the screen, so it must pass ADR-0076's rules like any other term, else Floor keeps `Sky`.
- **The glint (owner, 2026-12-02).** Every reflected miss, the `Sky` arm and a `Trace` ray that misses, reads
  `sky_radiance(r) + glint(r)`; the reflection's `Off` reads neither. `Off`: no disc. `Disc`: `body_disc(r)`, the
  composite's own disc, its edge one camera pixel wide. `Spread`: each body's disc with its radius widened to `r' =
  sqrt(r^2 + sigma^2)`, `sigma = 2 f * sum(k_i^2 a_i)` over the eight waves and the rings at their faded amplitudes
  `a_i`, `f` the pixel's footprint (the reflected direction turns twice as fast as the normal, and `k^2 a` bounds the
  normal's turn per voxel); `disc_of` divides a body's illuminance by its disc's own solid angle, so the widened disc
  carries the same energy at a lower peak. The refracted miss (Phase 2) and the view from under water (Phase 5) keep
  `sky_radiance` alone; the window says if the sun through Snell's window is missed. A glint one pixel wide that changes
  every frame is what FSR 2 shows as sparkle, so the form is measured in Phase 7 and picked in Phase 9.
- **Files touched:** `liquid.wgsl`, `light.wgsl` (only if a callable function needs a new argument; the bake compiles
  this file, so any new argument is one the bake's calls leave at its old meaning), `frame/liquid.rs` (the store binding
  on the liquid pass), `settings.rs` (`liquid.reflection`, `liquid.glint`), `tests/gpu_liquid.rs`,
  `apps/flythrough/tests/gpu_outdoor_golden.rs`, new `apps/flythrough/tests/golden/lake_noon.png`.
- **Done when:**
  - `off_screen_content_reflects` (about 5 s): a camera above a flat pond looking down at 45 degrees, a floor of albedo
    0, a uniform sky of radiance 0, and a wall of emission `[1, 0, 0]` and albedo 0 behind the camera, outside the
    frustum (no pixel's hit record holds the wall's material), baked first (one flat emitter lights none of its own
    faces, so the store holds 0 there): with the reflection at `Trace` the centre pixel's `liquid_add` reads `[0.02752,
    0, 0]` within 1e-3, and at `Sky` it reads `[0, 0, 0]`.
  - The same test under a uniform sky of 1 with the wall removed reads 0.02752 at `Trace` and at `Sky` alike (a ray that
    misses reads the sky), and 0 at `Off`.
  - `a_reflected_face_reads_the_store` (about 6 s): the wall given albedo 0.5 and no emission, an emissive block of
    emission `[0, 1, 0]` lighting it from outside the frustum, baked: the centre pixel's `liquid_add` equals `F` times
    the wall's albedo over `PI` times the store's value at the reflected face within 2 %, and is identical on two
    consecutive frames (no stochastic sample on a face). Both tests assert the stored sky value under
    `Sky::uniform(1.0)` (`pi` on an open floor, as Plan 0086's tests do).
  - `the_bake_takes_no_liquid_pass_term` (about 6 s, in `gpu_bake.rs` beside Plan 0032's baked-face test): a baked face
    beside the pond is byte-equal before and after this phase's shader edits, with reflection at `Trace` and at `Off`.
  - `lake_noon.png` is blessed (`the_lake_at_noon_golden`, about 20 s with its bake), and the same pose with the
    reflection at `Sky` differs from it in the pillar's reflection region; the test asserts the difference and prints
    the pixel count.
  - `a_reflected_miss_carries_the_sun` (about 4 s): Plan 0032's sky (not `Sky::uniform`, whose disc is 0) with the sun
    45 degrees up, a flat pond, the `Sky` arm, a camera whose centre pixel reflects to the sun's centre (incidence 45
    degrees, `F` 0.02752): `liquid_add` at glint `Disc` minus `liquid_add` at glint `Off` equals 0.02752 times
    `body_disc(r)` times the exposure within 2 %, the disc read back from a camera looking along `r` (its composite's
    miss minus the sky with the discs off). On the flat pond (`sigma` 0) `Spread` reads the same as `Disc` within 1e-3.
    The bars under `Sky::uniform` are unchanged (`body_disc` returns 0 there).
  - The same test with Phase 3's one wave (wavelength 32, amplitude 1, `k` 0.19635, `k^2 a` 0.038553) at a footprint of
    0.5 voxel: `sigma` 0.038553, and the sun's radius 0.0046513 rad (0.2665 degrees, `sky.rs`) widens to `r'` 0.038833,
    so the glint's peak reads `(r / r')^2 = 0.01435` of `Disc`'s within 1 % (`sin^2(r/2) / sin^2(r'/2)` = 0.014346).
  - The `Screen` arm's cost and slow-pan stillness readings are in the log.

### Phase 5: Under the surface: the camera in the liquid, Snell's window, and shadow rays through water
- **Owner skill:** dev
- **What:** a primary ray whose first cell is a liquid starts in the span: it walks the liquid to its first non-liquid
  cell; an opaque cell is the hit (`HIT_UNDER_LIQUID`, span `t_hit`); a face to air is the surface from below, where the
  ray refracts out (`1.33 -> 1`) or, beyond the critical angle of 48.753 degrees, reflects totally, the reflection ray
  then walking back through the liquid with its own span's absorption. `add = S0 + T0 * F * R`, `mul = T0 * (1 - F)` for
  the span before the surface. Every per-frame lighting ray from a hit flagged `HIT_UNDER_LIQUID` (the key light's, the
  lamp's and the list's rays, and the sky ray where it runs) whose walk saw a translucent brick runs `liquid_depth`
  along its segment and multiplies its visibility by `exp(-optical depth)`, behind Decision 6's walk-scope switch; the
  baked sky visibility is not attenuated (Risks). The golden `under_water.png` (the pond's camera 6 voxels under the
  surface, looking up 30 degrees from horizontal, noon, the Phase 4 waves) is blessed.
- **Files touched:** `walk.wgsl` (the start state, `liquid_depth`, the switch), `light.wgsl` (`shadowed()`),
  `sky_light.wgsl` (`sky_shadowed`), `liquid.wgsl`, `frame/liquid.rs`, `tests/gpu_liquid.rs`,
  `apps/flythrough/tests/gpu_bake.rs`, `apps/flythrough/tests/gpu_outdoor_golden.rs`, new
  `apps/flythrough/tests/golden/under_water.png`.
- **Done when:**
  - `snells_window_from_below` (about 5 s): a camera under a flat surface (absorption and scattering 0) under a uniform
    sky of 1, over walls and floor of albedo 0: a ray 30 degrees from the vertical reads `liquid_mul` of 0.97491 within
    1e-3 and a final pixel value of 0.97491 encoded within 2/255 (`1 - F` from the dense side, 0.02509); a ray at 45
    degrees reads `liquid_mul` of 0.86581 (`F` = 0.13419); a ray at 50 and at 60 degrees reads 0 (total internal
    reflection onto black walls). No pixel whose ray is beyond 48.753 degrees from the vertical takes the sky.
  - `a_wall_through_twenty_voxels_of_water` (about 3 s): a camera in water with absorption `[0.045, 0.006, 0.002]`
    looking horizontally at a wall of emission `[1, 1, 1]` and albedo 0 20 voxels away reads `[0.40657, 0.88692,
    0.96079]` within 2e-3 (`exp(-20 sigma)`), with no surface crossing (the record's from-below flag clear).
  - `gpu_liquid.rs`, `a_shadow_ray_through_water_dims_by_its_depth` (about 4 s): a floor under 10 voxels of water
    (absorption as above, scattering 0), no `Sky`, lamp off, lit by one list light of Plan 0058 placed 30 degrees from
    the zenith of the floor's centre and far enough that its ray leaves through the top face: the centre pixel's
    `direct` value divided by the same with the water removed reads `[0.59475, 0.93306, 0.97717]` within 1 % per channel
    (`exp(-sigma 10 / cos 30)`). The list light is exact, so one frame is enough.
  - The same rig under a `Sky` with the sun 30 degrees from the zenith reads, on the key light alone, a `direct` value
    lower with the water than without in every channel, red the most.
  - `baked_light_ignores_the_liquid` (about 6 s, `gpu_bake.rs`): a baked floor face under the pond is byte-equal to the
    same face with the water rows removed.
  - `under_water.png` is blessed (`the_lake_from_below_golden`, about 20 s).

### Phase 6: Lava: an opaque emissive liquid and its light samples
- **Owner skill:** dev
- **What:** a liquid whose one-voxel transmittance `exp(-(absorption + scattering))` is under 1/255 in every channel
  (absorption plus scattering over `ln 255` = 5.5413 per voxel) is opaque at its surface: the hit pass writes the
  surface itself as the hit (material, wave normal), so it reads its store cell and its direct light like rock and the
  composite adds its emission, and the liquid pass adds only its reflection (none for a rough row). `exposed_emitters`
  counts an emissive liquid voxel's face as exposed when the voxel across it is air (material 0); its interior faces
  against the same liquid do not emit (the rule is `scan_masks`, which takes an emitter only when emissive and opaque
  today). Its consumer is the bake's candidate table, so the pool lights the basin through the store. The outdoor source
  gains a lava pool in a closed rock basin under a roof (dark), off the `MOUTH` to `FOREST` route, and the golden
  `lava_pool.png` (lamp off, the pool as the only light, `wave_speed` 0.2 and roughness 0.6 on the lava row, baked
  first, `SETTLE_FRAMES`) is blessed.
- **Files touched:** `hit.wgsl`, `liquid.wgsl`, `gpu_world/emitters.rs` (`scan_masks`), `gpu_world/lights.rs`
  (`exposed_emitters`), `crates/svet-render/tests/gpu_mirror_budget.rs` (the counts), `tests/gpu_liquid.rs`,
  `outdoor.rs`, `scene.rs` (the pool), `apps/flythrough/tests/gpu_outdoor_golden.rs`, new
  `apps/flythrough/tests/golden/lava_pool.png`.
- **Done when:**
  - `gpu_mirror_budget.rs`, `an_emissive_liquid_shows_its_air_faces` (about 2 s): a 4 x 4 x 1 pool of an emissive liquid
    row with absorption 8 per voxel in a rock basin, air above, holds 16 light samples after a sync, each showing the +z
    face alone; the same pool 4 x 4 x 2 deep holds 16 (the lower layer has no air face); before this phase the rule took
    0.
  - `an_opaque_liquid_is_its_own_hit` (about 4 s): replacing the rock under the lava by a rock of albedo 1 changes no
    lava pixel of the frame (the surface is the hit; nothing beneath is walked), and a lava pixel's hit record holds the
    lava's material id.
  - `the_pool_is_the_basins_only_light` (about 8 s at 96 x 54, gated): baked, the basin's walls read above 0 beside the
    pool; with the lava's emission scale set to 0 the walls read black in every pixel that is not lava, with no re-bake
    (the store keeps unit emission).
  - `lava_pool.png` is blessed (`the_lava_pool_golden`, about 25 s with its bake, so `#[ignore = "soak"]` if `dev` reads
    it over 10 s; the gated test above carries the claim).

### Phase 7: History on liquid pixels: measured, then the temporal pass and FSR 2
- **Owner skill:** dev
- **What:** two steps, the second written by the first. **Step 1, the measurement.** With no change to the upscaler's
  inputs, `dev` reads how liquid pixels behave under FSR 2 at 1.5: a still camera over the wave pond with the waves
  frozen and with the waves moving, and a one-voxel sideways move over the flat pond. The readings are the lake's mean
  absolute frame-to-frame change in the upscaled output beside the dry shore's in the same frames, and beside the native
  render's. They go in the log as the "before". **Step 2, the mechanism.** The temporal pass reprojects a
  `HIT_REFRACTED` pixel by its apparent point (`o + d (t_s + |hit - surface point|)`, the straight ray at the bent
  path's length) and compares the real hit positions as it does today. `fsr2/input.wgsl` writes the surface point's
  motion on liquid pixels and the setting `fsr2.reactive_liquid` in its reactive mask (a starting value the owner
  reviews in Phase 9, beside `reactive_translucent`; `InputUniform` has one free `_pad` word for it). The a-trous filter
  leaves `liquid_add` and `liquid_mul` alone (they are not its inputs). **Stop rule.** If step 2 does not bring the
  frozen-wave bar below under its bound, or raises the moving-wave reading above step 1's, `dev` stops and the architect
  amends the mechanism (a reactive value from the wave slope, or a lock on liquid pixels) before Phase 8.
- **Files touched:** `temporal.wgsl`, `fsr2/input.wgsl`, `fsr2/{settings,prepare}.rs`, `upscale.wgsl` (the surface point
  only; no bar reads it), `settings.rs` (`fsr2.reactive_liquid`), `apps/flythrough/tests/gpu_lights.rs`, new
  `apps/flythrough/tests/gpu_liquid_history.rs` (`gpu_fsr2.rs` is near its line cap).
- **Done when:**
  - `gpu_lights.rs`, `a_refracted_floor_keeps_its_age` (about 5 s): a still camera over a flat pond for 16 frames reads
    age 16 in every refracted floor pixel, as on dry ground; a camera moving one voxel sideways keeps temporal age at
    least 1 in a fraction of refracted floor pixels at least as large as reprojection by the real hit position keeps.
    The test asserts the comparison and prints both fractions.
  - `gpu_liquid_history.rs`, `fsr2_moves_liquid_pixels_by_their_surface_point` (about 8 s): with a still camera over the
    flat pond the motion target reads exactly 0 on liquid pixels; on a sideways move it equals the surface point's
    reprojection; the reactive mask reads the tuning on liquid pixels and not on dry ones away from an edit.
  - `gpu_liquid_history.rs`, `a_frozen_lake_holds_as_still_as_its_shore` (about 20 s, soak): under FSR 2 at 1.5, a still
    camera, the waves frozen at steepness 0.3, after 32 frames: the lake's mean absolute frame-to-frame change in the
    upscaled output is at most 1.5 times the dry shore's in the same frames. The 1.5 is a proposal; step 1's reading
    replaces it by an architect note if the "before" already sits elsewhere. It is also read with the sun in the
    reflection at glint `Disc` and at `Spread`; an arm over its bound is named in the log.
  - `gpu_liquid_history.rs`, `reading::liquid_wave_ratio` (in `mod reading`, run by hand): with waves moving at
    steepness 0.3 and a still camera, the lake's mean absolute frame-to-frame change over 32 frames in the FSR 2 output
    and in the native render, and their ratio, before and after step 2. Phase 9 judges it.
  - `reading::liquid_glint_sparkle` (in `mod reading`, run by hand): the sun 20 degrees up behind the pond, still
    camera, waves moving at steepness 0.3, 32 frames under FSR 2 at 1.5: the lake's mean absolute frame-to-frame change
    and its brightest 0.1 % of pixels' share of that change, for glint `Off`, `Disc` and `Spread`, beside the dry
    shore's.

### Phase 8: The testbed's switches, the mode banner, and the readings
- **Owner skill:** dev
- **What:** `--liquid-reflection trace|sky|off` and `--waves on|frozen` (the testbed freezing the time it passes, not a
  setting), each with a menu toggle; a menu cycle for the glint; all shown on the mode banner for 3 s after start and
  after each change. `--spawn` gains `lake`, `under-water` and `lava`, the goldens' poses. The settings of Data shapes
  reach `render_settings()` with their `PROFILE_PICKS` rows. `hud/stats.rs` and the autopilot already print every
  `FRAME_PASSES` entry's time, so the liquid pass needs no new row: the lighting line's colour sum gains it, and a
  reflection-ray count is added (a GPU counter on `temporal.wgsl`'s `counters` pattern). Readings on both adapters
  (`nfr.md` section 1).
- **Files touched:** `cli/outdoor.rs`, `cli/tests.rs`, `toggles.rs`, a new module for the banner's liquid words
  (`hud/modes.rs` is at its line cap) with their unit tests, `hud/stats.rs`, `run/hud_feed.rs`, `settings.rs`,
  `docs/flythrough.md` (flags, entries), `docs/nfr/02-frame-budget.md` and `docs/nfr/03-memory.md` (the readings),
  `crates/svet-render/tests/gpu_frame.rs`, `docs/plans/logs/0034.md`.
- **Done when:**
  - A CPU unit test in the banner's module, `the_liquid_banner_names_its_modes` (under 1 s), drives the frame clock: the
    reflection entry's activation changes the banner's text through `reflection trace`, `reflection sky`, `reflection
    off` and back, the waves entry through `waves on` and `waves frozen`, the glint entry through `glint off`, `glint
    disc` and `glint spread`, the ring action reads `ripple`, and the banner reads empty 3 s after the last change.
  - The parse test, `the_liquid_flags_parse_and_refuse` (CPU, under 1 s), pins the two new flags, the three new
    `--spawn` values and their refusal of an unknown value.
  - Runs, not tests: on the dev box's RTX 3080 Laptop and on its Radeon iGPU (`--adapter`), quiet box, 1080p output at
    the default internal scale and upscaler, `flythrough --headless --source outdoor --seed 1 --spawn lake --frames
    300`, median of the last 30, three runs: the hit pass, the liquid pass and the frame are read in each reflection
    form at its profile (RTX at Floor and Rich, RENOIR at Portable) and recorded in `docs/nfr/02-frame-budget.md` with
    the adapter, the commit and the lake's share of the screen; the same at `--spawn under-water` and `--spawn lava`;
    and the liquid pass at `ring_count` 32 against 0 (a guess: under 0.1 ms on the RTX for the half-screen lake). No
    flag waits for residency, so each reading says whether the queue had drained. The base is the outdoor frame as Plan
    0032 Phase 7 read it (5.1 to 5.6 ms RTX, 37.5 to 45.8 ms RENOIR at 1080p), re-read at the lane's start; the ledger's
    "liquids" row (0.9 to 1.2 ms RTX, budgeted) is what the close replaces.
  - `gpu_frame.rs`, `the_liquid_targets_cost_thirty_two_bytes_a_pixel` (about 2 s): `frame_bytes` rises by 32 bytes per
    internal pixel over the same frame before Phase 1 and no more (29.5 MB at 1280 x 720).

### Phase 9: The owner's windowed check
- **Owner skill:** human
- **What:** the owner flies the outdoor lake at noon and at a low sun, dives under it, holds the camera still over
  moving waves, sweeps across the lake at speed, visits the lava pool, drops rings, and tries the menu entries while
  watching the banner, on the dev box.
- **Files touched:** this plan's log, then ADR-0029's Outcome at the close.
- **Done when:** the owner has recorded a verdict on the wave look (smooth or busy, the horizon's flat silhouette
  acceptable or a followup for displaced geometry); on smearing or shimmer of reflections with a still and a moving
  camera (`reactive_liquid` kept or a new value); on the rings' look, their stillness under FSR 2 and the action's
  starting values; on the glint arm per profile, judged with the sun on moving water and a slow pan (an arm that
  sparkles is not picked: stable image first, owner 2026-11-03); on the depth colour, the row's colour at the shallows
  and the underwater fog (the in-scatter's floor-light estimate kept or replaced); and a default for
  `--liquid-reflection` per profile (`Screen` or `Sky` on Floor).

### Phase 10: The picks as tests

- **Owner skill:** dev
- **What:** the image tests, goldens and bars Phases 1 to 8 name, written now with the values the Phase 9 window
  settled, and the readings they replace cited from the log.
- **Files touched:** the `gpu_*` test files and `golden/` images Phases 1 to 8 name, `docs/nfr/02-frame-budget.md`,
  `docs/plans/logs/0034.md`.
- **Done when:** every image test Phases 1 to 8 name exists, asserts the picked value or the bar the plan states (a bar
  the window moved says so in the log, with the owner's words), and passes in the gpu tier under the lock; each one over
  10 s on lavapipe is `#[ignore = "soak"]` and passes once by name. A test for a mechanism the window dropped is not
  written, and the log names it. The picked glint arm's bars are written, and Decision item 4 reads "a miss reads
  `sky_radiance(r)` plus the picked glint". The cost per profile table is in `docs/nfr/02-frame-budget.md`, `Trace`'s
  Rich share named against Plan 0112's "Rich forms" line (6.0 ms, a proposal).

## Data shapes

```rust
// illustrative: svet-world, carried by the table like albedo; read only with LIQUID
impl MaterialFlags { pub const LIQUID: Self = Self(8); } // with TRANSLUCENT only
pub struct LiquidOptics {             // Clone, Copy, Debug, PartialEq, Default
    pub absorption: [f32; 3], // per voxel of path, Beer-Lambert
    pub scattering: [f32; 3], // per voxel of path, isotropic, toward the ambient light
    pub ior: f32,             // relative to air; the testbed's water 1.33
    pub wave_amplitude: f32,  // scale on the frame's waves; 0 is a still surface
    pub wave_speed: f32,      // scale on the frame's time
}
// Material gains `pub liquid: LiquidOptics` (Material::named: all zero, ior 1.0).
// illustrative: svet-render
pub struct Wave { pub dir: [f32; 2], pub wavelength: f32, pub amplitude: f32, pub steepness: f32 }
// voxels and the game's seconds; 32 bytes, 1 KB for 32, in the liquid uniform
pub struct Ring { pub centre: [f32; 2], pub z: f32, pub t0_s: f32, pub amplitude: f32,
                  pub wavelength: f32, pub speed: f32, pub decay: f32 }
pub struct LiquidParams {             // a per-frame input (NOT_SETTINGS), as set_sky is
    pub time_s: f32,                  // the game's clock; the engine reads none
    pub gravity: f32,                 // voxels / s^2 (98.1 at 10 cm voxels)
    pub waves: [Wave; 8],
    pub rings: [Ring; 32],
    pub ring_count: u32,
}
impl Frame { pub fn set_liquid(&mut self, p: &LiquidParams) { /* one uniform of its own */ } }
// RenderSettings (Plan 0069, ADR-0055): each Live, a FIELDS row with a with_test_value arm and
// a PROFILE_PICKS row. `reflection` left LiquidParams for it at the 2026-11-17 re-read.
// liquid.reflection: ReflectionMode   // Trace | Sky | Off | Screen; Portable Sky, Rich Trace
//                                     //   (RICH_FIELDS), Floor's default is Phase 9's pick
// liquid.glint: GlintMode             // Off | Disc | Spread; Spread everywhere until Phase 9
// fsr2.reactive_liquid: f32
```

GPU material row, five `vec4` (was four, `MATERIAL_FLOATS` 16 to 20): the nine liquid floats take the spare lanes (8, 9
and 11 to 15; lane 10, `opacity`, is read by no shader) plus one more `vec4`, with the liquid bit beside the translucent
one. Plan 0086 takes no row lane (its per-material word is `Frame`-owned). The `m * 4u` reads are nine, in `walk.wgsl`,
`hit.wgsl`, `hitrec.wgsl`, `common.wgsl` (two), `composite.wgsl` (two), `field.wgsl`, `probe_update.wgsl`.

Per-pixel targets at the internal resolution, no history:

| target | format | bytes | content |
|---|---|---|---|
| `liquid_out` (record) | rgba32uint | 16 | `t_s` (f32 bits, BIG for none); wave normal as two snorm16 octahedral coordinates; liquid material and flags (surface, camera in liquid, from below, total internal reflection, opaque liquid, refracted miss); the span length (f32 bits) |
| `liquid_add` | rgba16float | 8 | pre-exposed: `F R + (1 - F) S`, or `S0 + T0 F R` from below |
| `liquid_mul` | rgba16float | 8 | a factor, not exposed: `(1 - F) T`, or `T0 (1 - F)` from below |

32 bytes per pixel (Budgets). `liquid` sits in `FRAME_PASSES` after `atrous` and `gather` and before `composite`: FSR
2's input pass, after the composite, reads the record, and `exposure` stays last (`fsrs_passes_close_the_frame_passes`
pins the tail).

**Exposure.** `liquid_add` is pre-exposed: every absolute term is multiplied by `exposure_now()` once, where it enters;
the in-scatter's `E` comes from pre-exposed targets and is not multiplied again; the sum is clamped at `HDR_MAX`.
`liquid_mul` is a factor and never exposed. The composite adds `liquid_add` to `c`, so the meter reads it.

**The store on the liquid pass** is bound read-only and read with `store_voxel`, `store_face` and `store_brick_value` at
the reflected hit (a third copy beside the hit pass's `glass_store_value`, or a shared module `dev` factors out; the log
says which). The pass writes nothing to the store, and no liquid term enters the bake's source or bindings.

**Tree facts at main 3b3986d0 (2026-11-17) the phases do not carry.** `frame/encode.rs` (1193 lines), `hud/modes.rs`
(1197) and `cli/flags.rs` (1190) sit at the 1200-line cap, so additions go to new modules or a split `dev` makes first.
Group 1 holds `layer_out` and `transmit_out` at bindings 2 and 5 and `glass_store` at 6. `frame/pipelines.rs` `PASSES`
is `[PassSpec; 15]`; `frame/compose.rs`'s `shader_sources` feeds `gpu_shader_portability.rs`, which needs no edit.
`SkyUniform` has one free word, so `LiquidParams` is a uniform of its own. Every `Material` literal uses
`..Material::named(..)`, so a new field breaks none. `gpu_world/slot.rs` already uploads a non-translucent row as
opaque. `castle_materials` requires exactly its five rows and cannot take the water row.

## Budgets

Every projection is a guess until Phase 8 reads it on both adapters, against a "before" read at this plan's base commit
(`docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`).

| `nfr.md` figure | line | projection (a guess) | how the close measures it |
|---|---|---|---|
| Section 2, primary rays | 3.0 ms | the refraction walk adds one walk per transmitting liquid pixel: a lake on half of a 1280 x 720 internal frame is 0.46 M walks, about 0.4 ms on the RTX 3080 Laptop at Plan 0015's 0.9 ms per million; lava adds none | Phase 8, `--spawn lake`, both adapters |
| Section 2, lighting | 6.0 ms | the liquid pass on the same half-screen lake: a reflection walk and two shadow rays at the reflected hit, about 0.8 to 1.4 ms on the RTX in `Trace` (guessed with a sky ray there, which Plan 0086 removed), under 0.1 ms in `Sky`; shadow rays of under-liquid hits add a `liquid_depth` walk only where they saw a translucent brick; 32 rings under 0.1 ms | Phase 8, each reflection form at its profile, both adapters |
| Section 2, upscale, tone map, post | 1.5 ms | unchanged within noise: one flag test and a different motion point per liquid pixel. The line is already over under the FSR 2 default (`docs/nfr.md` section 2 records the miss), so the reading is the delta against the base commit | Phase 8 |
| Section 3, everything else in VRAM | 1.5 GB | +29.5 MB at 1280 x 720 internal, +66.4 MB at 1080p internal | `frame_bytes`, Phase 8's test |
| Section 2, streaming, upload, light extraction | 1.0 ms | none: the table grows by one `vec4` per row; the extraction's rule change touches only emissive liquid voxels | the autopilot's `light_us`, unchanged on a world with no liquid |

The Radeon iGPU's figures have no projection; Phase 8 records them, labelled by adapter. If the RTX reads the liquid
pass over 1.5 ms in `Trace` on the half-screen lake, the close says so and the owner picks the default per profile in
Phase 9. Phase 10 writes the cost per profile table.

## Risks & open questions

- **A glossy surface lit by small lights: weigh multiple importance sampling (owner, 2026-12-13).**
  Where the reflection meets a lamp, a list light or a bright emissive rather than the analytic sun
  disc, one traced reflection ray finds the light by luck (fireflies) and light sampling alone fails
  at low roughness. Veach's balance heuristic over the reflection ray and a light sample (the
  emissive store's candidates, `emissive.wgsl`) is the standard answer. The architect weighs it
  when Phases 4 and 6 are re-read; it is no arm until a reading shows the noise.

- **Baked light under water is not absorbed.** A lake floor takes the store's emissive and sky light at full strength,
  while the lamp, the list lights, the key light and the sky ray where it runs are dimmed by the water: in a cave pool
  lit only by emissive rock the floor reads brighter and less coloured than under the lamp. The view path still absorbs
  (`liquid_mul`), so the floor is tinted once. Absorbing in the bake's shadow test would re-bake every chunk with a
  liquid; it is a followup if Phase 9 asks.
- **The in-scatter's `E` is the floor's light, not the span's.** A deep absorbing lake's floor is dim, so its in-scatter
  reads low near the surface; a shallow pool is right. Phase 9 judges the depth colour. The fallback is the key light at
  the span's midpoint, dimmed to it and unshadowed, plus `PI * sky_radiance(+z)`; one function in `liquid.wgsl`.
- **Noise in reflections.** On a cube face the reflected hit reads the store, which holds still. Two terms are
  one-sample and unfiltered: the key light's disc sample, and the emissive sample on a hit with no face. Only FSR 2's
  history smooths them, and the glint can sparkle. Phase 7's readings and Phase 9's window judge it.
- **List lights reflect unshadowed.** A light behind a wall still shows in the reflection of the wall's far side. Plan
  0058 makes the same cut for glass. A shadow ray each is a followup.
- **Waves alias at a distance.** The footprint fade removes waves under two pixels and the slope they carried, so a far
  lake reads smoother than a real one. A distance roughness (LEAN-style slope variance) is a followup if Phase 9 asks.
- **Refraction and history.** Reprojection by the apparent point is exact for a flat surface and a still camera; under
  steep waves the floor's history resets more. Phase 7 reads the fraction.
- **Limits.** A reflection or shadow ray that meets another liquid surface sees no interface (no Fresnel, no bend), and
  the lamp channel's probe rays treat liquids as air. Glass behind a liquid surface is not drawn (the walk stops at the
  first liquid face); no scene has one today. Waves exist only on +z faces; a consumer with another up axis needs a
  parameter.
- **Plan 0033's render half is not built yet.** If its walk-scope far-field switch or a name read on 2026-11-17 is
  missing or shaped differently at the base commit, `dev` stops for an architect amendment before Phase 2.
- **Determinism and adapter features.** `svet-world` changes only the table's shape (a flag, five carried fields; no
  voxel data, no float in any edit path). No new adapter feature: two more `rgba16float` storage textures, one
  `rgba32uint`, one uniform, the store read-only on one more pass.
- **Collision and audio.** Liquid voxels stay solid to every CPU reader (Plan 0015's rule): free flight enters the
  water, walk mode stands on it. The acoustic triple is unchanged.

## What this plan does NOT do

- **Flowing liquid.** Spreading, levelling and draining are a later deterministic simulation plan in `svet-world`
  (owner, 2026-10-22); a carve into a lake here leaves a static hole. A flow field on the surface is a followup plan
  after Phase 9's window (owner, 2026-12-02).
- **Absorb baked light** (Risks).
- **Caustics, light shafts under water and refraction of light paths.** Shadow rays go straight through the surface;
  volumetric light belongs with Plan 0035's volumetrics.
- **Displaced wave geometry** (ADR-0029 Alternative A), the field surface on a liquid (owner, 2026-11-03), and rough or
  glossy reflections for any material (Alternative D).
- **Rain on water, wind-driven waves from weather, wet surfaces.** `Frame::set_liquid` lets a game or a later plan set
  the waves from its weather; no M10 plan has a phase that does.
- **Puddles.** Plan 0036's wet surfaces are its own; if they reflect, they call this plan's Fresnel and
  `ReflectionMode::Sky` code and add no second implementation.
- **The sky, sun and time of day** (Plan 0032, read here), **the far field** (Plan 0033, which rays pass through as it
  stands) and **aerial perspective and clouds** (Plan 0035).
- **Sunlight bounce or sky light in the probes** (Plan 0032 offers neither), **swimming**, a passable class for
  collision, underwater audio filtering, and any change to **glass** (non-liquid translucent rows keep ADR-0047's
  filter).

## Owner answers

1. **Liquids keep their flat faces (owner, 2026-11-03).** "the main thing that I care about for now is a stable image
   without any flicker or aliasing artiacts. we move towards this image by any means possible, considering performance
   of course. all other things doesnt really matter as of now, so just go with recommended" So the recommended option:
   flat faces with analytic normals stay, as ADR-0029 decides, and a liquid does not take the field surface. This
   answers the owner's open item of 2026-11-01 ([Plan
   0054](done/0054-field-surface-trilinear-zero-set-of-the-27-fraction.md) owner answers 13 and 14, and its Followup
   "Smooth for liquids"). No new ADR.
2. **The order and the test cost (owner, 2026-11-10).** Plans 0060, 0061, 0058, 0044, 0045, then M10 with Plan 0032
   redesigned first; this plan stays approved, after Plan 0033. Phases 1 to 8 are exploration and the image bars become
   tests in Phase 10.
3. **The target look (owner, 2026-11-28,** `docs/references/local/wbk-voxel-2026/`**):** a lake mirroring the cliffs,
   turquoise over the shallows; with ADR-0090 it gives Decision 9, the shallows reading and the cost per profile.
4. **Ripple rings now, the flow field later (owner, 2026-12-02, "all recommended"** to question 4 of [the micro voxel
   rivers review](../reviews/2026-12-02-micro-voxel-rivers-look.md)**).** [The landscapes
   review](../reviews/2026-12-02-micro-voxel-landscapes-look.md) (trait 5) found that a reflection that misses shows no
   sun, which is the glint.

### Architect calls of the 2026-11-10 pass

Each took the recommended option while the owner was away and stands until he overturns it. Calls 1 to 4 and 9 are
Decisions 3, 5, 4 and 6 and the start after Plan 0033. Call 5 (one sky ray at the reflected hit) is superseded by Plan
0086, which also closes Phase 9's "sky ray kept or dropped" item. Call 6: the upscaler half measures first, with a stop
rule; the frozen-lake bound of 1.5 is a proposal. Call 7: no `own` rule or bar (`LIQUID_ALPHA` and the 95 % keep-share
bar are struck). Call 8: the shadow-ray bar uses a list light, because the sun arrives with a sky ray the test cannot
switch off through Plan 0032's Interface; the sun keeps a property bar.

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the readings log.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-11-10 | architect (review pass), owner (test cost) | all | The calls under Owner answers; Phases 1 to 8 are exploration, the image bars are written as tests in a new Phase 10. |
| 2026-11-13 | architect | Files touched | Plan 0045 split the files the plan named; folded by the 2026-11-17 map. |
| 2026-11-17 | architect (re-read at 3b3986d0) | Decision 4 and 6, all phases, Data shapes | The tree's names and paths; Plan 0086's baked sky replaces the reflected hit's sky ray; the liquid depth is a walk-scope switch; five `vec4` rows; hit bits 10 and 11; settings and menu entries instead of flags and keys alone; the soak line at 10 s; the pond off Plan 0088's route. |
| 2026-11-28 | architect (target look) | Decision 9, 2, 4, 8, 10 | A form per profile under ADR-0090 with the `Screen` arm; the shallows reading; the cost per profile table. |
| 2026-12-02 | owner (video reviews) | 3, 4, 7, 8, 9, 10 | Ripple rings; the sun's glint on a reflected miss (`liquid.glint`); the flow field to Followups. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases above are the contract.
> This section records what happened.** Observations, never conclusions: no pass list, no self-assessment. Deviations
> and unmet done-whens are **always** disclosed. Keep it shorter than `## Implementation phases`. Readings, gate counts,
> attempts, sweeps and resume notes go to the plan's readings log, `docs/plans/logs/0034.md` (started from
> `templates/readings-log.md`), and this section links it once it exists.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The liquid class, the surface record, and a Fresnel sky reflection | dev | not started | |
| 2: The bent ray, the floor in the hit buffer, and absorption | dev | not started | |
| 3: Waves: an analytic normal with the game's time | dev | not started | |
| 4: The traced reflection, and the lake at noon | dev | not started | |
| 5: Under the surface: the camera in the liquid, Snell's window, and shadow rays through water | dev | not started | |
| 6: Lava: an opaque emissive liquid and its light samples | dev | not started | |
| 7: History on liquid pixels: measured, then the temporal pass and FSR 2 | dev | not started | |
| 8: The testbed's switches, the mode banner, and the readings | dev | not started | |
| 9: The owner's windowed check | human | not started | |
| 10: The picks as tests | dev | not started | |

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

- Flowing liquids: a deterministic spread-and-level simulation in `svet-world` with a passable collision class (the
  owner's "flow later").
- A flow field on liquid surfaces: flow-aligned waves, a river's slope, risers shaded as surface, the vector read by
  floating bodies; Water 2 plan after Water 1's ruins-lake window (folded from backlog 2026-12-19).
- Four-corner bilinear chunk water and climate tints (28 B per chunk: 12 B RGB climate + 16 B premultiplied RGBA water
  tint at the 4 XZ corners, owned by generation and untouched by edits, interpolated in the shader so one `u16` water or
  foliage row grades clear-to-muddy or across regions; folded into Water 1 / biome pass 2026-12-19).
- The followups Risks and Decision 3 name: the liquid's depth in the bake's shadow test, `liquid_mul` folded into
  `transmit`, a distance roughness for faded waves, shadow rays for list lights at a reflected hit, liquid interfaces on
  secondary rays. Caustics on underwater floors, from the same wave sum.
- A reference worth adding to `docs/references/`: Finch, "Effective Water Simulation from Physical Models", GPU Gems
  (2004), ch. 1; Tessendorf, "Simulating Ocean Water" (2001).
