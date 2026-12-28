# Weather, storm fronts, forked lightning and procedural storm audio: external sources

Annotated external sources and distilled physical approximations for Weather 1
([Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md),
[ADR-0031](../adrs/0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md)) and
Weather 2 ([Plan 0182](../plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md),
[ADR-0134](../adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md)),
collected 2026-12-21. Primary code and math cross-checked against Max Liebscher's MIT reference
implementation **AllWeatherJS** (`https://github.com/maxliebscher/AllWeatherJS`, local copy in
gitignored `docs/references/local/AllWeatherJS`). Numbers are the sources' own unless marked
**(adapted for Svet)**.

## 1. Precipitation kinematics and surface contacts

- **Atlas, D., Srivastava, R. C. and Sekhon, R. S., "Doppler Radar Characteristics of
  Precipitation at Vertical Incidence", Reviews of Geophysics 11(1):1-35, 1973.** Empirical
  raindrop terminal velocity `v_t(D) = 9.65 - 10.3 exp(-600 D)` m/s for drop diameter `D` in
  metres (`0.2..6 mm`), giving `~9..15 m/s` fall speeds versus `0.68..1.65 m/s` for snowflakes.
  Smaller drops and flakes carry higher wind-drag couplings (`0.77..0.99` snow, `0.49..0.75` rain),
  plus sinusoidal flake flutter (`0.17 cos(phi), 0.13 sin(1.31 phi)` m/s).
- **Stateless camera-wrapped volumes and sub-pixel optical streaks** (AllWeatherJS
  `src/precipitation-core.js`, `src/precipitation.js`; Tatarchuk 2006 rejected for flat-layer
  parallax failure). Positions wrap deterministically inside a world-aligned camera box from an
  integrated wind-fall offset (`p_i = box_min + fract((hash3(i) + offset - box_min) / box) * box`)
  with zero simulation buffers. A rain streak stretches from `p` to `p - v * t_shutter` (`~15 ms`
  shutter). When drop diameter `D` subtends less than `~1.7..2.15` pixels, clamping quad width to
  `~2 px` while scaling alpha by `(D / width)^0.74` conserves streak energy without 1-pixel
  aliasing flicker.
- **Three distinct ground-contact reactions** (`src/precipitation.js`):
  1. **Splash jets** on non-liquid solid ground (`~146 ms` lifetime): upward narrow multi-crown
     bell jets (`h ~ 4..14 cm`) that break up and drift slightly downwind.
  2. **Powder puffs** on snow-covered ground (`~230..350 ms` lifetime): low, widening soft puffs
     (`alpha * (1 - 0.67 * wetness)`) suppressed as snow turns to slush.
  3. **Concentric ripple rings** strictly on standing liquid (`~290..480 ms` lifetime): expanding
     damped crest-and-trough rings (`r` growing to `~20..42 cm`) admitted only when an 8-point
     circumscribed octagon clears dry banks so decals never hang over shorelines or steps.

## 2. Wet porosity, multi-rate drying, puddles and humidity haze

- **Lagarde, S., "Water drop 3b: Physically based wet surfaces", blog / SIGGRAPH 2012-2013
  notes.** Water filling surface micro-cavities lowers internal diffuse retro-reflection without
  requiring a glossy mirror lobe on rough stone: `albedo_wet = albedo * (1 - 0.45 * w * porosity)`,
  using material roughness as the porosity proxy. Standing puddles in closed depressions switch to
  low underlying diffuse weight (`0.3`) plus exact unpolarized dielectric Fresnel reflection of
  water (`n = 1.333`, `F_0 = 0.0204`), rippled during active rain.
- **Asymmetric multi-rate exponential wetting and drying** (`src/weather.js`, `src/runoff.js`).
  Surfaces wet rapidly and dry at distinct physical rates `x <- lerp(x, target, 1 - exp(-dt / tau))`
  modulated by solar insolation `S = 1.28 - 0.82 * cloud_coverage`:
  - **Canopy foliage (`leaf_water`):** `tau_wet = 1.45 s`, `tau_dry = 12 s / S` (thin leaves shed
    and evaporate water within seconds after a shower).
  - **Porous rock and soil (`wetness`):** `tau_wet = 4.4 s`, `tau_dry = 39 s / S` (stone and closed
    basins stay dark and puddled long after leaves dry).
  - **Snow and frost cover (`snow_cover`):** `tau_acc = 42 s`,
    `tau_melt = 110 s / (S + 2.7 * rain)` (rain-on-snow accelerates melt nearly `4x`, retreating
    first from steeper and noise-thinned rock faces). Visual target (`@_kevin356` subalpine snow
    trail, `~/Work/svet-live-archive/owner-stills/references/ref-winter-scene-kevin356-2026-12-22.mp4`):
    exposed upward-facing conifer bough shelves across multiple whorls hold bright snow cushions
    against dark charcoal-green undersides and inner trunks, thin shrub twig tips protrude through
    ground snow, and heavy overcast fog (`V_m ~ 50..80 m`) silhouettes tree ranks into cool grey.
- **Koschmieder visual range and Beer-Lambert storm haze** ([`aerial-perspective-and-mist.md`](aerial-perspective-and-mist.md);
  Hillaire EGSR 2020 / Frostbite 2015). Visual range `V_m` sets extinction `sigma_t = 3.912 / V_m`
  (`2 %` contrast floor; `V_m = 150 m` gives `sigma_t = 0.02608 m^-1`), applied strictly as
  energy-conserving `c * T + L_in` (`T = exp(-sigma_t * d)`), never an unlit background lerp.

## 3. Moving storm fronts, rain curtains and antisolar rainbows

- **Regional front vs localized shower cells** (Aszyk, "Hybrid Weather Simulation System for
  Real-Time Rendering", CESCG 2026; Guerrilla *Nubis, Evolved*; AllWeatherJS `src/storm-front.js`).
  Along downwind unit axis `u` over span `L_span` (`~3.3 km`), projecting horizontal offset `rel`
  into `(along, cross)` yields an undulating local phase
  `local = phase - along + 0.61 sin(0.68 cross + twist) + 0.24 sin(2.08 cross - twist)`.
  Integrating smoothstep ramps analytically (`area(a, b, phase)`) keeps global cloud advection
  independent of observer motion and tick subdivision.
- **Stateless wind-lattice storm scheduling for multiplayer parity** (`rornic/ochre`, Apache-2.0,
  via Blueprint Bin guide `weather-effects--rornic-ochre`, [`blueprintbin-survey-2026-12.md`](blueprintbin-survey-2026-12.md)).
  Instead of stepping mutable storm objects, cells are keyed on a 2D `(cell, time_slot)` lattice
  fixed in the wind-drifting frame `p_wind = p - W * t` (while terrain climate `moisture, warmth`
  is evaluated at world `p`), overlapping cells combine by order-independent per-channel `max`, and
  lightning strikes draw from a `4 s`-slotted stream seeded by `(world_seed, quantized_core_wind_pos, slot)`.
  No draw depends on camera position (viewer reach only culls candidate cores), so every client and
  any `svet-net` late joiner reconstructs identical storm fronts and bolt timestamps from `(seed, tick)`.
- **Pre-rain gust front:** Cold-pool outflow arrives ahead of precipitation: a leading `gust` band
  (`local in [3.1, 7.45]`) and squall band (`[8.35, 23.0]`) precede the `rain` core (`[9.0, 22.4]`),
  driving turbulent lateral wind shear into grass and tree crowns before the first drops hit.
- **Distant rain curtains and antisolar primary rainbow** (`src/clouds/curtain.js`, `march.js`).
  A 5-to-8-tap Beer-Lambert chord integral beneath storm cells (`64 m..3.3 km`, wind-slanted
  toward the ground) renders dark rain shafts and forward-scattered silver feet (`mu^14`) across
  valleys without near-camera particles. When post-shower sun shines opposite the view
  (`sun_cos = dot(ray, sun_dir) < -0.69`), angular distance `theta = acos(clamp(-sun_cos, 0, 1))`
  around the primary caustic (`[0.736, 0.719, 0.701]` rad, `~40.2..42.2 deg`, Gaussian width `~58..69`)
  plus Alexander's inner brightening (`theta < 0.71` rad) draws a physically placed rainbow gated
  by sunlight and falling droplets behind opaque terrain.
- **Radially bounded 2D convective `Supercell` envelopes, `Here`/`Coming` triggers and terrain-warp
  traps** (IDEDARY, *Realmdive development 07*, YouTube `6VC9N1TmyU0`, 2026-12-28 teardown; stills
  at `~/Work/svet-live-archive/owner-stills/references/ref-realmdive07-idedary-2026-12-28-f{1..4}*.jpg`):
  - **Local 2D convective anvil envelope:** Lifting `anvil_top_m` globally from a scalar coverage
    value flattens clear-sky contrast; modulating local ceiling (`fair_top -> anvil_top_m`) and
    dark rain-pedestal base lowering by a bounded 2D convective cell mask lets an isolated
    cumulonimbus supercell tower over a mountain massif or island while `5–15 km` surroundings stay
    sunny (`Over you: clear`). Inside mountain storm cores (`13:50–14:30`), coupling local storm
    contact into near-ground froxel scud bridges the cloud base and wet forest canopy.
  - **`Here` vs upwind `Coming` inspector UX + `Over you:` readout:** Exposing instant `Here`
    (cell overhead now) and `Coming` (cell spawned upwind to observe pre-rain gusts, approaching
    rain curtains and shadow arrival) triggers alongside a physical observer line
    (`over you: clear | gust | shower | storm`, local rain rate, wind, next-change ETA) makes
    localized moving weather reproducible for humans and `--inspect` agents with `+0` settings rows.
  - **Orographic coordinate-warp trap (`09:35–09:50`):** Subtracting raw terrain height directly
    from 3D cloud noise coordinates (`q.z -= h_ground(x, y)`) shears 3D Worley cells where
    `|grad_h|` is steep, exposing polygonal height-grid facets and vertical curtain pillars under
    ridge spillovers. Keep 3D noise coordinates un-sheared in world metres and feed pre-smoothed
    elevation + `dot(wind_xy, grad_h)` into the condensation threshold / LCL floor instead.

## 4. Five-stage forked lightning and storm-cloud pocket afterglow

- **Kim, T. and Lin, M. C., "Physically Based Animation and Rendering of Lightning", IEEE TVCG
  13(2):380-391, 2007** (`src/weather/channel.js`, `src/lightning.js`). Seeded recursive 3D
  midpoint displacement (`amplitude *= 0.505` per split, uneven midpoint jitter `0.5 +- 0.095`)
  with transverse excursion clamping builds a `<= 1,500`-segment trunk (`level 0`) and 3 levels of
  tapering forks (or waypoint-clamped point-to-point `DirectedStrike` arcs). Rendering overlapping
  view-aligned core filament and `5..7x` wider ionised-air halo ribbons approximates atmospheric
  point-spread scattering in one depth-tested draw without a screen-space convolution pass.
- **Five-stage temporal discharge** (`src/weather/lightning.js`):
  1. `leader` (`t in [-116 ms, 0)`): faint stepped downward growth (`t0..t1` normalized arc arrival).
  2. `bolt` & `return_stroke` (`t >= 0`): 2-3 fast exponential flares (`tau ~ 42..64 ms` at `0`,
     `~150 ms`, `~340 ms`) driving ribbon radiance.
  3. `impact` (`tau ~ 68..108 ms`): local inverse-square flash at the ground or target contact.
  4. `afterglow` (`tau ~ 470 ms`, dying by `2.4 s`): slower intra-cloud glow between and after strokes.
- **Schneider, A., "The Real-Time Volumetric Superstorms of Horizon Forbidden West", GDC 2022,
  slide 93** (`src/clouds/march.js`). Evaluates a static world-space 3D noise charge-pocket mask
  (`exp(-dot(q, q))` main + offset branch lobes times cloud grain) inline during the cloud march,
  modulated by `return_stroke` and `afterglow`. Stores **zero extra 3D light volume**.

## 5. Sample-free procedural storm and thunder DSP

- **Zero-asset `48 kHz` synthesis** (`src/sound-dsp.js`; complements [`room-acoustics.md`](room-acoustics.md)).
  Cascading five one-pole low-passes (`6850, 2380, 680, 187, 39 Hz`) over white noise isolates
  `spray`, `rustle`, `roof` and `wind` bands alongside a 2-pole wind whistle (`~230..570 Hz`),
  equal-power panned `wind_wash` gusts, snow HF damping (`1 - 0.65 * snow`), shelter spray
  muffling (`1 - 0.81 * shelter`), and a fixed `20`-slot pool of frequency-swept 2-pole bubble
  resonators for rain spatter and slow-draining (`tau_off ~ 2.4 s`) eaves/stalactite drips.
- **Acoustic thunder propagation:** Delayed by speed of sound `t_arr = d / 343 m/s` with
  atmospheric HF absorption `air = 1 / (1 + d / 430 m)` (`crack ~ air^0.78`, `body ~ air^0.32`),
  combining a `230 ms` splintering `8 kHz` crackle front, a `4.3 s` multi-clap `31..220 Hz`
  pressure rumble, an 8-tap (`0.17..2.62 s`) stereo valley reflection line, and `~77 %` ducking of
  the rain bed so close thunder punches cleanly without clipping.

## 6. Svet adaptations **(adapted for Svet)**

- **Z-up coordinate frame:** AllWeatherJS's Y-up `(x, z)` horizontal plane maps to Svet's Z-up
  `(x, y)` plane with altitude `+z`, vertical normal `n.z`, and downward fall vector
  `normalize(s_x, s_y, -1)`.
- **`0.2 m` GPU `FallMap` and explicit subterranean `WeatherZone`s:** Dirty `32 x 32`-texel chunk
  tiles trace through `GpuWorld` + far clip levels from `+z_top` outdoors, and from explicit
  `WeatherZone::ceiling_z_m` inside bounded megacave AABBs so `30..100 m` caverns support drips,
  puddles, `LIQUID` rings, snow, spores and vault arcs while overhangs below `ceiling_z_m` and
  ordinary caves stay dry.
- **Pre-allocated callback audio:** Unlike JS per-strike `Float32Array` allocation, `svet-audio`
  pre-allocates fixed thunder slots and a shared stereo valley-echo ring once in `Mixer::new`.
