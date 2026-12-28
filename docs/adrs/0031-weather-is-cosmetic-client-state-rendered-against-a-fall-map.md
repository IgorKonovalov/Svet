# ADR-0031: Weather is cosmetic client state stepped by the game's ticks, and rain, snow, wetness and snow cover are rendered against a fall map traced through the mirror, never written as voxels

> **Status:** accepted 2026-12-27 (Plan 0036; redrafted 2026-12-21 against ADR-0029, ADR-0086, ADR-0095, ADR-0113, ADR-0122, ADR-0129, ADR-0133)
> **Date:** 2026-10-22
> **Related plan(s):** [Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md), [Plan 0182](../plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)

## Context

Svet needs dynamic rain, snow, wind, multi-rate wet surfaces, puddles, snow/frost cover, surface
splash/ring contacts, humidity haze and lightning driven by the consumer through a small
tick-stepped API ([`weather-and-storm-systems.md`](../references/weather-and-storm-systems.md)).
Three engine invariants shape the design:
1. **`svet-world` is headless, integer-deterministic and clock-free:** Writing falling snow,
   puddles or wetness as voxels or brick flags would turn every exposed chunk in a `200 m` radius
   into an edited chunk, saturating edit-persistence RAM, the op log, `GpuWorld::sync` and
   `BakeQueue` (`docs/nfr.md` §§2–6), while quantizing thin frost and water films to `10 cm`
   blocks.
2. **Caves and interiors must stay dry:** Because the first consumer is subterranean, rain inside a
   cave mouth, puddles under a bridge or snow beneath an overhang is an immediate visual failure.
   Every effect — falling particles, surface impacts, wetness, puddles, snow cover and sky flash —
   must agree on one dynamic shelter boundary that updates within frames when a player carves or
   stamps a roof.
3. **Zero baked-store or lighting-history churn ([ADR-0046](0046-static-emissive-light-is-baked-per-chunk-when-a-chunk-loads-or-changes.md), [ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md), [ADR-0086](0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md)):**
   `bake::Store` holds static emissive and sky visibility, `ProbeVolume` holds lamp bounce, and
   FSR 2 is the sole upscaler. Weather must neither trigger chunk re-bakes nor smear transient
   lightning pulses across temporal history or auto-exposure ([ADR-0033](0033-eye-adaptation-as-an-asymmetric-two-stage-exposure-on-the-gpu.md)).

## Decision

We keep weather as **cosmetic client state** in `svet-render` stepped explicitly by the game's
ticks (zero wall-clock reads, zero `svet-world` voxel writes) and render all outdoor precipitation,
contacts and surface states against a camera-centered **`0.2 m` GPU `FallMap`**:

1. **Tick-stepped `Weather` with multi-rate asymmetric drying (`svet-render::weather`):** The
   consumer sets a target `WeatherState` (`rain`, `snow`, Z-up horizontal `wind: [f32; 2]` m/s,
   `cloud_coverage`, `haze`, `lightning_per_minute`, plus optional overrides) and steps `Weather`
   by integer ticks. Surface reservoirs evolve with distinct physical exponential wetting and
   insolation-modulated drying constants ([`weather-and-storm-systems.md`](../references/weather-and-storm-systems.md) §2):
   canopy foliage (`leaf_water`, fast dry `~12 s`) sheds and dries rapidly, porous rock and soil
   (`wetness`, slow dry `~39 s`) stay dark after showers, standing closed-basin `puddles` drain
   slower still (`~75 s`) so sunlit puddles linger post-rain, `snow_cover` accumulates slowly and
   melts faster under rain-on-snow, and `aerosol_washout` scrubs background aerosols during
   sustained rain so clearing post-shower air and sunbeams read crisper. `wind` feeds [ADR-0129](0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)
   vegetation shear, and `haze` (modulated by `aerosol_washout`) scales near Koschmieder
   extinction in [ADR-0133](0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md)'s
   froxel volume (with an analytic per-pixel Beer-Lambert fallback when `volumetrics == Off`) plus
   far `sky_aerial` haze.
2. **Dirty-tile `0.2 m` `FallMap` (`fall_map.wgsl`):** Lazily allocated on active weather (`+0 B`
   when clear; `1 x 1` sentinel placeholder bound in `world_layout` slot `23`, lifting
   `SAMPLED_TEXTURES_NEEDED` by `+1` over the pre-plan baseline with `+0` storage buffers), two `1024 x 1024` `Rg32Float`
   maps (`16 MiB` total, `32 x 32` tiles of `32 x 32` texels = `6.4 m` chunk columns at `10 cm`,
   covering `204.8 m`) hold active and slant-rebuilding heights. Each texel traces downward along
   quantized wind slant `d = normalize(s_x, s_y, -1)` (`s` in `1/8` steps, `|s| <= 0.625`) from
   the far-field ceiling through clip levels and `GpuWorld`, storing first-solid `z_top` in `.r`
   and a `17 x 17` morphological closing (`max` then `min`) in `.g`. Per frame at most
   `tiles_per_frame` (`64` `Floor`/`Rich`, `16` `Portable`) dirty tiles re-trace in priority order:
   projected edit boxes, scrolled-in columns, `GpuWorld::sync`-written chunks, and background slant
   rebuilds (swapping maps atomically once all `1,024` tiles finish).
3. **Composite surface shading and `ADR-0029` puddles (`weather.wgsl`, `composite.wgsl`):**
   `sky_open(p, n)` samples `FallMap` with a `2 x 2` bilinear tap and `0.25 m` normal bias. On
   exposed hits (excluding `LIQUID`, refracted/under-liquid, translucent, emissive and `HIT_ENTITY`
   records), porous surfaces darken by Lagarde's roughness-weighted rule (`wetness` on rock/soil,
   `leaf_water` on foliage-styled rows); near-horizontal closed basins (`n.z > 0.9`,
   `close_z - z_top` above threshold) form **puddles** reusing [ADR-0029](0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)'s
   exact dielectric Fresnel in `Sky` mode with rain-ripple normal perturbation; and **`snow_cover`**
   evaluates the `27`-count `mirror.wgsl` voxel gradient `n_g` (read only when `snow_cover > 0`)
   plus `0.5 m` value noise so `15`-deg voxel stairs blanket smoothly while cliffs (`>= 63 deg`)
   and overhangs stay bare. When `lamp_bounce` is active, `probe_update.wgsl` reads weathered
   albedo so lamps over snow bounce bright light without touching `bake::Store`.
4. **Post-FSR 2 stateless precipitation and surface contacts (`precip.wgsl`):** Drawn as a zero-buffer
   instanced render pass on the output target after FSR 2 and before HUD so streaks never smear in
   temporal upscaling. Camera-wrapped rain streaks (Atlas terminal velocities, shutter stretch,
   sub-pixel optical compensation) and fluttering snowflakes discard below `FallMap` `.r` or behind
   `hit_pos.w`. World-hashed surface contacts at `FallMap` `z_top` draw upward **splash jets** on
   open rock/soil, drifting **powder puffs** on snow, and expanding concentric **ripple rings**
   strictly on `MaterialFlags::LIQUID` hits that pass an 8-point shoreline clearance check.
5. **Post-meter flash and Weather 2 extension seam:** `WeatherUniform` carries current and
   previous-frame `flash` radiance added in `composite.wgsl` after `meter_of` (preventing
   `AutoExposure` pumping) and marks open pixels in `fsr2/input.wgsl`'s reactive mask while keeping
   sheltered pixels untouched. [ADR-0134](0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md)
   ([Plan 0182](../plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)) extends
   this base with Z-up moving storm fronts, 5-stage 3D forked lightning, explicit subterranean
   `WeatherZone` ceiling overrides on `FallMap`, and procedural `svet-audio` storm synthesis.

## Consequences

### Positive
- One `0.2 m` `FallMap` keeps falling streaks, ground splashes, wetness, puddles, snow cover and
  sky flashes in exact geometric agreement at cave mouths, dug roof holes and overhangs.
- Zero `svet-world` mutation, zero op-log or save bytes, zero `bake::Store` churn, and `+0 B` /
  `~0.00 ms` cost when weather is clear.
- Multi-rate `leaf_water` vs `wetness` vs `snow_cover` and shoreline-checked `LIQUID`-only ripple
  rings give physically grounded post-storm transitions without per-voxel state.
- Stateless post-FSR 2 particles and contacts need `0 B` of particle buffers, never ghost through
  FSR 2 history, and render deterministically from `(seed, tick)` on lavapipe.

### Negative
- Active weather allocates `16.00 MiB` (`2 x 1024^2` `Rg32Float`) and lifts
  `SAMPLED_TEXTURES_NEEDED` by `+1` (cumulative `<= 24` with `0173` and `0187`, well within desktop Vulkan/Metal/DX12's `>= 128`).
- `FallMap` is a 2.5D height field along one quantized slant (`|s| <= 0.625`, `1/8` steps, 16-frame
  background swap on slant step) covering `204.8 m`; beyond `102.4 m` from the camera, surface
  cover falls back to surface normals (`sky_open = 1`).
- Cosmetic snow cover has zero collision thickness, and puddles use `Sky` Fresnel (`0` traced rays)
  rather than `ADR-0029`'s per-pixel world reflection ray.

## Alternatives considered

### Alternative A: Stamp snow, puddles and wetness as voxels or brick flags in `svet-world`
Rejected because every exposed chunk in view becomes an edited chunk, bloating edit-persistence
RAM, op logs, `GpuWorld::sync` and `BakeQueue` while producing blocky `10 cm` snow steps. Games
needing physical snowdrifts stamp them explicitly via world ops.

### Alternative B: CPU height map from `svet-world`'s `0.8 m` coarse grid
Rejected because `0.8 m` cells create visible 8-voxel drip-line staircases, omit far-field LOD
clip levels, and cost tens of milliseconds on CPU threads to refine to voxel resolution.

### Alternative C: Per-pixel and per-particle sky shadow rays without `FallMap`
Rejected because `~2.1 M` extra full-walk rays at 1080p plus `32k` particle rays cost `~2 ms` on
the dev reference (`> 5 ms` on floor hardware) and shimmer at drip lines without another denoiser.

### Alternative D: Screen-space rain scrolling layers or pre-FSR 2 particles
Rejected because flat depth layers break parallax during 6-DoF flight and leak across cave mouths,
while drawing streaks before FSR 2 creates severe ghost trails and reactive-mask flicker.

### Alternative E: Analytic light-list (`ADR-0044`) entries for sky lightning flashes
Rejected because `ADR-0044` lights have bounded point/cone reach and blend across temporal direct
lighting frames, smearing `30..50 ms` return strokes and resetting sheltered pixels' light history.

## Outcome

- **2026-12-27 (Plan 0036 close):** Active `FallMap` adds a lazy `512 KiB` (`64 * 32^2 * 8 B`)
  portable `fall_map_close` scratch storage buffer (`16.50 MiB` active total vs `16.00 MiB`
  projected; `+0 B` clear/off) because WebGPU core forbids `read_write` `rg32float` storage
  textures. Per the Phase 4 owner window, `KIND_PUFF` snow-ground contact dots were retired
  (snowflakes settle silently into `snow_cover` with softened distant billboard falloff, while rain
  `KIND_SPLASH` jets on solid ground and shoreline-checked `KIND_RING` ripples strictly on `LIQUID`
  remain) and `WeatherState::storm().lightning_per_minute` defaults to `0.0` until Plan 0182 ships
  3D forked lightning bolts (explicit `lightning_per_minute > 0` and forced `trigger_flash` stay
  intact).
