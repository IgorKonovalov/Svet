# ADR-0134: Moving storm fronts, 5-stage forked lightning, subterranean weather zones and procedural storm audio

> **Status:** accepted
> **Date:** 2026-12-21
> **Related plan(s):** [Plan 0182](../plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md), [Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)

## Context

[ADR-0031](0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md) ([Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md))
establishes Svet's view-uniform outdoor weather, `0.2 m` `FallMap`, multi-rate surface drying,
puddles, surface splashes/`LIQUID` rings and humidity haze. Four capabilities remain beyond a
view-uniform outdoor pass ([`weather-and-storm-systems.md`](../references/weather-and-storm-systems.md)):

1. **Spatial storm arrival and recession:** Over `1..2 km` vistas (`apps/ruins`, `outdoor`,
   `Plan 0166` mountains), real squalls arrive as moving world-space fronts: an outflow wind-gust
   wave bends grass and tree crowns ([ADR-0129](0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md))
   ahead of precipitation, dark rain curtains hang under distant cells while the observer is still
   dry, and receding showers reveal an antisolar primary rainbow against low sun.
2. **Structured 3D lightning and cloud-pocket glow:** A uniform directional composite flash shows
   no stepped leader, no 3D forked channel or point-to-point arc, no localized ground-impact glow,
   and no internal storm-cloud pocket illumination under [ADR-0030](0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md).
3. **Megacave micro-climates without indoor rain leaks:** The first consumer and `--source crystals`
   / `--source cave` feature `30..100 m` subterranean vaults needing ceiling condensation drips,
   floor puddles, underground-lake splash rings, ice-cavern snow/frost, airborne spore squalls and
   vault arcs — while stone bridges/overhangs inside the vault shelter the floor below and normal
   caves or tall interiors (`33 m` Notre-Dame nave, castle halls) stay 100 % dry.
4. **Zero-asset real-time storm and thunder audio:** `svet-audio` ([ADR-0006](0006-hrtf-source-and-audio-thread-model.md),
   [ADR-0015](0015-late-reverb-as-a-shared-fdn-from-a-listener-ray-fan.md)) ships no WAV files and
   forbids allocation on its `256`-frame (`5.33 ms`) `48 kHz` callback (`docs/nfr.md` §9), yet
   storms and cave zones need directional gusts, shelter-muffled rain, post-rain eaves/stalactite
   drips, snow damping and `343 m/s` distance-delayed thunder.

## Decision

We extend `svet-render` and `svet-audio` with four deterministic-schedule, zero-voxel mechanisms:

1. **Renderer-free Z-up `StormFront` (`svet-render::weather`):** `StormFront::sample(tick, x_m, y_m)`
   evaluates a moving world-space front across horizontal `(x, y)` metres (Z-up), separating
   regional `front` cloud/curtain weight from undulating local `rain` cells, integrating cloud
   advection analytically (`area` of smoothstep ramps, independent of tick step size), driving a
   leading **wind-gust wave** into `ADR-0129` grass/crown shear ahead of local rain, marching a
   6-tap Beer-Lambert **distant rain curtain** beneath storm cells in the cloud/sky pass, and
   adding an **antisolar primary rainbow** (`~42 deg` RGB dispersion + Alexander's inner band) when
   sunlight illuminates receding shower droplets behind opaque geometry.
2. **5-stage seeded 3D forked lightning, `DirectedStrike` arcs and analytic cloud-pocket glow:**
   Each seeded strike or consumer-placed `DirectedStrike { from_m, to_m, via_m }` steps through
   closed-form stages (`leader` `116 ms` descent -> recursive 3D midpoint-displaced forked `bolt`
   `<= 1,500` segments + `return_stroke` pulses -> local inverse-square `impact` term -> `2.4 s`
   `afterglow`). `lightning.wgsl` draws depth-tested core filament + wide ionised-air halo ribbons
   after FSR 2 (`<= 216 KiB` lazy buffer), `composite.wgsl` adds the post-meter ground/contact
   `impact` flash, and Clouds 1's ray march evaluates Schneider's static world-space 3D noise
   charge-pocket mask modulated by `return_stroke + afterglow` with **`+0 B` extra 3D light volume**.
3. **Explicit subterranean `WeatherZone` volumes (`MAX_WEATHER_ZONES = 16`):** The consumer passes
   bounded `WeatherZone { aabb_m, ceiling_z_m, kind, intensity, wind_m_s }` volumes
   (`WeatherZoneKind::{Drip, Snow, Spores, Arcs}`) via `Frame::set_weather_zones` (`NOT_SETTINGS`).
   For `FallMap` texels inside an active zone's XY footprint, `fall_map.wgsl` starts its downward
   trace at `min(ceiling_z_m, aabb_m.max.z)` instead of `+z_top`, and `sky_open`, `precip.wgsl` and
   `lightning.wgsl` clamp effects to `aabb_m`. Megacaves get ceiling drips, floor puddles, `LIQUID`
   lake rings, frost cover, drifting spores and vault-to-pillar `Arcs`; bridges and side tunnels
   below `ceiling_z_m` stay dry via `FallMap`; and caves outside `WeatherZone`s stay 100 % dry.
4. **Pre-allocated procedural `WeatherSynth` on `svet-audio::Mixer`:** `Command::SetWeatherAudio`
   and `Command::TriggerThunder` drive a zero-allocation `48 kHz` DSP stage pre-allocated once in
   `Mixer` (`~1.15 MiB` fixed RAM: 5-band cascaded one-pole noise + 2-pole wind whistle, equal-power
   panned `wind_pan` gusts, `0..1` shelter spray muffling, `20`-slot swept-bubble drip impact pool
   with slow `2.4 s` post-rain runoff, snow HF damping, and `4` thunder slots sharing a stereo
   `3.0 s` 8-tap valley-echo ring with `d / 343 m/s` onset delay, `air = 1 / (1 + d / 430 m)` HF
   absorption, `8 kHz` splintering `crack`, `31..220 Hz` multi-clap `pressure` rumble, `77 %`
   rain-bed ducking, and cave send into `Mixer`'s shared FDN `Reverb`).

## Consequences

### Positive
- Moving squalls read across kilometre vistas (gusts bend trees before drops hit, distant curtains
  and rainbows match local rainfall), and lightning illuminates 3D forks, impact ground and internal
  cloud billows at `< 220 KiB` GPU memory and `0` extra 3D light textures.
- Reusing `FallMap` from `ceiling_z_m` gives subterranean `WeatherZone`s exact `0.2 m` overhang,
  bridge and dug-shelter occlusion while guaranteeing zero accidental rain in cathedrals or caves.
- Procedural `WeatherSynth` adds `0 B` of shipped audio assets, allocates `0 B` on the audio
  callback, and continuously adapts spectrum and delay to distance, snow and shelter (`<= 0.05 ms`
  per `256`-frame block).

### Negative
- Overlapping `WeatherZone`s resolve to at most one dominant zone per `FallMap` texel (`MAX_WEATHER_ZONES = 16`,
  highest priority/lowest `ceiling_z_m` enclosing the column), so stacked independent micro-climates
  in one vertical column cannot overlap simultaneously.
- `WeatherSynth` adds `~1.15 MiB` of standing RAM per `Mixer` instance for the pre-allocated stereo
  thunder reflection ring and envelope tables, and synthesized rain/thunder trades photographic
  field-recording nuance for zero-asset continuous physical parameterization.

## Alternatives considered

### Alternative A: Automatic ceiling-height heuristic for cave weather
Trigger subterranean condensation drips or snow wherever `ceiling_z - floor_z > 25 m`. Rejected
because architectural interiors (`33 m` Notre-Dame nave in `Plan 0177`, castle halls in `Plan 0120`)
and intentionally dry caverns exceed `25 m` and would rain indoors; explicit `WeatherZone` AABBs
keep dry interiors dry by construction and let games pick `Drip`, `Snow`, `Spores` or `Arcs` per room.

### Alternative B: 3D volumetric lightning light grids or `ADR-0044` analytic light slots
Propagate lightning through a 3D world/froxel light texture or insert transient points into
`Frame::set_lights`. Rejected because a dedicated 3D storm volume costs tens of MiB for a `2.4 s`
event and `ADR-0044` lights smear `40 ms` strokes across temporal direct-light history; Schneider's
analytic cloud-pocket mask + post-meter composite impact + depth-tested ribbons need `0` light volumes.

### Alternative C: Shipped multi-layer WAV loops and recorded thunder samples
Bundle multi-intensity rain, wind, drip and close/mid/far thunder WAVs in `svet-audio`. Rejected
because uncompressed/decoded multi-variant beds add tens of MB (dwarfing the `3.19 MB` HRIR pack),
introduce loop seams, and cannot continuously vary drop bubble pitch or `430 m` air dispersion.

### Alternative D: Voxel-stamped cave frost/puddles or CPU-raycast drip particles
Rejected for the determinism, op-log and CPU frame-budget reasons of [ADR-0031](0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md)
Alternatives A–B: `FallMap` from `ceiling_z_m` handles `32k` particles on the GPU in `< 0.5 ms`.

## Outcome

Accepted 2026-12-28 on [Plan 0182](../plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md):

- **3D lightning and cloud-pocket afterglow:** `LightningMesh` allocates a lazy `72,000 B` (`70.3 KiB <= 216 KiB`) segment buffer on first bolt (`+0 B` while idle or clear) and `+0 B` extra 3D light volume; `gpu:lightning` peaks at `0.006 ms` RTX 3080 `Floor` 1080p (`0.000 ms` between strikes), while `StormFront` rain curtains/rainbow + storm-cloud tint add `+0.10–0.12 ms` (`Floor`/`Rich`, well within the `<= 0.45 ms` combined bar) and post-meter material-tinted canyon flashes keep `meter_tiles` bit-identical (`0` `AutoExposure` pumping). Pure intra-cloud ("sheet") lightning also shipped as a first-class discharge kind driving Schneider's cloud-pocket multi-scatter without a ground ribbon.
- **Subterranean `WeatherZone`s:** `Frame::set_weather_zones` (`MAX_WEATHER_ZONES = 16`, `1,008 B` in existing `WeatherUniform`, `+0` `world_layout` bindings) traces `FallMap` downward from `ceiling_z_m` inside bounded cavern AABBs for `Drip`, `Snow`, `Spores` and `Arcs`, keeping bridge shadows and outside caves byte-identical to clear/dry baselines.
- **Procedural `WeatherSynth` refinement:** Morning-window listening replaced the initial white-noise rain wash and regular bubble-ping clock with a decorrelated stereo pink-tilted + sparse velvet-noise sheet plus a `24`-slot Poisson-timed multi-timbre drop pool (soft stone/soil thuds, mid-band foliage patter, subtle wet-puddle / `2.4 s` eaves-runoff bubbles), gapless continuous storm-front wind airflow across stage transitions and wraparound, and `3` seed-/distance-varied thunder archetypes (`1.1–1.8 s` close whip-crack, `2.5–4.5 s` multi-peaked crooked-channel roll, `4.6–7.2 s` long rolling intra-cloud rumble). Total fixed RAM settled at `1,254,448 B` (`1.196 MiB`), `0` callback allocations, and `0.0157 ms` per `256`-frame `48 kHz` block on Ryzen 9 5900HS (`0.468 ms` stacked on `32` turning HRTF voices, `<= 1.0 ms` met).
