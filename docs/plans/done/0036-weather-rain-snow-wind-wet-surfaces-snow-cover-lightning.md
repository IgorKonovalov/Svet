# 0036: Weather 1: fall map, rain, snow, puddles, splashes and haze

> **Status:** done 2026-12-27 (Weather 1 shipped: lazy 0.2 m FallMap, multi-rate drying, Sky-Fresnel puddles, 27-count snow, splashes, LIQUID rings & haze; 0.093–0.119 ms settled Floor / +16.50 MiB active / +0 B clear)
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in `docs/roadmap.md`
> **Related ADRs:** ADR-0031 (accepted), ADR-0029, ADR-0033, ADR-0055, ADR-0061, ADR-0076, ADR-0086, ADR-0090, ADR-0095, ADR-0129, ADR-0133, ADR-0136
> **Runs:** Look lane, after Plan 0034 (Water 1), Plan 0037 (Night sky 1) and Plan 0180 (Froxel volumetrics); ahead of Plan 0182 (Weather 2)

## TL;DR

Build Weather 1 ([ADR-0031](../../adrs/0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md), [`weather-and-storm-systems.md`](../../references/weather-and-storm-systems.md)): a clock-free tick-stepped `Weather` state with multi-rate surface drying (fast `leaf_water` on foliage, slower `wetness` on porous rock/soil, lingering `puddles` drainage, rain-accelerated `snow_cover` melt, and rain `aerosol_washout` wet deposition clearing post-shower haze), a lazy `0.2 m` camera-centered dirty-tile `FallMap` traced through `GpuWorld` and far clip levels, closed-basin puddles reusing [Plan 0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md)'s `Sky` Fresnel, `27`-count slope snow cover, humidity haze driving [Plan 0180](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) froxels and `sky_aerial`, post-FSR 2 stateless rain streaks, snow, splashes and `LIQUID` rings, and live weather sliders, an autonomous `Weather Cycle` toggle and a derived moisture/washout readout in the `Tab` menu / `svet-editor` Inspector (`+1` `--weather` flag, `+1` `WeatherQuality` row).

## Context & decision

Outdoor scenes (`outdoor`, `ruins`, `castle`) have sky, water, stars and froxel fog planned or landed, yet no precipitation, wet stone, snow cover or dynamic shelter test ensuring caves and dug roofs stay dry. Per [ADR-0031](../../adrs/0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md), weather stays cosmetic client state in `svet-render` (`0` voxel writes, `0` `bake::Store` invalidations): one lazy `2 x 1024^2` `Rg32Float` `FallMap` (`world_layout` slot `23`, `SAMPLED_TEXTURES_NEEDED` bumped by `+1` over pre-plan `device.rs`, `+0` storage buffers, `PassTimer` `64`-pass bitmask) gates surface shading in `composite.wgsl` and stateless post-FSR 2 streaks and ground/lake contacts in `precip.wgsl`, while moving storm fronts, 5-stage 3D forked lightning, cave `WeatherZone`s and procedural `svet-audio` synth follow in [Plan 0182](../0182-storm-fronts-forked-lightning-cave-weather-and-audio.md).

## Architecture diagram

```mermaid
flowchart LR
  subgraph app["consumer / flythrough"]
    STEP["Weather::set_target + step(ticks)\n(seed, Z-up wind_m_s, presets)"]
  end
  subgraph svet_render["svet-render"]
    UNI["WeatherUniform\n(wetness, leaf_water, snow_cover,\nhaze, flash now/prev)"]
    DIRTY["edit boxes + scroll +\nGpuWorld::sync chunks"] --> FM["fall_map.wgsl\n(trace + 17x17 close)"]
    FM --> MAP[("FallMap 2x Rg32Float\n1024^2 at 0.2 m")]
    UNI --> HAZE["froxel_scatter + sky_aerial\n(Koschmieder humidity haze)"]
    MAP --> COMP["composite.wgsl\n(sky_open, wet/leaf_water,\nADR-0029 Sky puddles, snow,\npost-meter flash)"]
    UNI --> COMP
    HAZE --> COMP
    COMP --> FSR["FSR 2\n(flash reactive mask)"] --> PR["precip.wgsl\n(streaks, snow, splashes,\npowder puffs, LIQUID rings)"]
    MAP --> PR
  end
  STEP --> UNI
```

## Implementation phases

### Phase 1: Walking skeleton — `Weather` multi-rate drying, washout, live controls and haze
- **Owner skill:** dev
- **What:** Add clock-free `Weather` (`WeatherState`, asymmetric wetting/drying for `wetness`, fast foliage `leaf_water`, slower `puddles` drainage, rain-accelerated `snow_cover` melt, rain `aerosol_washout`, seeded `SplitMix64` strikes, optional `WeatherCycle`), `Frame::set_weather` (`NOT_SETTINGS`), `RenderSettings::weather: WeatherQuality` (`Live`), unoccluded cover in `composite.wgsl`, washout-modulated `haze` in `froxel.wgsl`/`sky_aerial.wgsl`, `--weather`, and live `Tab`/Inspector weather sliders plus derived state readout.
- **Files touched:** `crates/svet-render/src/{weather,settings,lib}.rs`, `crates/svet-render/src/frame/{mod,weather,settings}.rs`, `crates/svet-render/src/shaders/{common,weather,composite,froxel,sky_aerial}.wgsl`, `crates/svet-render/tests/gpu_weather.rs`, `apps/flythrough/src/{cli/outdoor.rs,toggles/,hud/modes/,run/frame.rs}`
- **Done when:** CPU unit tests (`< 1 s`) verify `leaf_water` dries `> 2.5x` faster than `wetness` and `puddles` drain slower than `wetness` after `rain -> 0`, sustained rain lifts `aerosol_washout` toward `1.0` and attenuates post-rain background `sky_aerial` haze while `rain = 0` recovers slowly, rain-on-snow melts `snow_cover` `> 2.5x` faster than dry overcast, `36_000 x 1` vs `360 x 100` tick steps produce identical strike lists and `WeatherCycle` state, and `--weather` plus the `weather` menu group's live sliders, `weather cycle` toggle and moisture/washout readout update cleanly via `tree`; in `gpu_weather` (`< 7 s` on lavapipe; RTX per-phase), `WeatherState::default()` changes `0` pixels (`+0 B` `frame_bytes`), `wetness = 1` darkens `albedo = 0.5, roughness = 1` rock to `0.275 +- 2/255` while foliage rows follow `leaf_water`, `snow_cover = 1` reads `[0.90, 0.90, 0.92] +- 2/255`, and `haze = 1` (`150 m` range, `aerosol_washout = 0`) gives `exp(-3.912 * d / 150)` transmittance at `75 m` (`0.1414`) and `150 m` (`0.0200`) within `2e-3`.

### Phase 2: `0.2 m` dirty-tile `FallMap`, `ADR-0029` puddles, slope snow and flash reactive mask
- **Owner skill:** dev
- **What:** Build lazy `2 x 1024^2` `Rg32Float` `FallMap` (`fall_map.wgsl` slanted `trace` through mirror + far clip levels and `17 x 17` morphological `close`, dirty-tile updates on edits, scrolls and `GpuWorld::sync` chunks, `world_layout` slot `23`, `SAMPLED_TEXTURES_NEEDED + 1`), `sky_open`, closed-basin `Sky` Fresnel puddles, `27`-count slope snow, `probe_update.wgsl` snow bounce, and post-meter flash + `fsr2/input.wgsl` reactive mask.
- **Files touched:** `crates/svet-render/src/{fall_map,device}.rs`, `crates/svet-render/src/gpu_world/mod.rs`, `crates/svet-render/src/frame/{weather,pass_specs,pipelines,encode}.rs`, `crates/svet-render/src/shaders/{fall_map,weather,liquid,composite,probe_update,fsr2/input}.wgsl`, `crates/svet-render/tests/gpu_weather.rs`
- **Done when:** In `gpu_weather` (`< 9 s` on lavapipe at `8 x 8` tiles; full `1,024`-tile 16-frame fill marked `#[ignore = "soak"]`), vertical and slanted (`s = (0.5, 0)`) fall shelter downwind ground under a roof slab; a radius-8 roof carve opens only texels under its projected box while untouched tiles stay bit-identical; a `20 x 20 x 1`-voxel open basin forms a `Sky`-Fresnel puddle at `wetness = 1.0` and dries to porous rock at `0.5`; snow blankets a `15`-deg stair (`27`-count gradient) while leaving `70`-deg cliffs, roofed floors (`> 0.5 m` inside drip line), `LIQUID` surfaces and `HIT_ENTITY` hits untouched; and a forced flash leaves `meter_tiles` bit-identical and marks only open ground reactive in FSR 2.

### Phase 3: Post-FSR 2 rain streaks, drifting snow, ground splashes, powder puffs and `LIQUID` rings
- **Owner skill:** dev
- **What:** Add `precip.wgsl` zero-buffer instanced render pass after FSR 2: camera-wrapped rain streaks (Atlas terminal speeds, shutter stretch, sub-pixel width compensation) and fluttering snowflakes culled against `FallMap` and `hit_pos`, plus world-hashed contacts at `FallMap` `z_top` (splash jets on rock/soil, powder puffs on snow, shoreline-checked concentric ripple rings strictly on `LIQUID` voxels), `ADR-0129` wind hand-off and HUD `PassTimer` stats.
- **Files touched:** `crates/svet-render/src/precip.rs`, `crates/svet-render/src/frame/{pipelines,encode,targets}.rs`, `crates/svet-render/src/shaders/precip.wgsl`, `crates/svet-render/tests/gpu_weather.rs`, `apps/flythrough/src/{hud/stats/,run/frame.rs,run/hud_feed.rs}`, `docs/flythrough.md`
- **Done when:** In `gpu_weather` (`< 9 s` on lavapipe; RTX per-phase), inside the cave-mouth tunnel looking out (`rain = 1.0`), `precip` writes `0` covered pixels inside the tunnel (`> 0.5 m` past drip line), wind-tilted streaks outside, and byte-identical pixels on repeated renders of the same `(seed, tick)`; surface contacts emit upward splash jets on open solid ground, powder puffs on snow, `0` contacts under roofs, and concentric ripple rings strictly on `MaterialFlags::LIQUID` hits whose 8-point octagon clears dry shorelines (`0` overhanging bank decals).

### Phase 4: Owner Linux look window across storm, snow, cave mouth and canyon lake
- **Owner skill:** human
- **What:** Rehearse a multi-scene sheet (`scripts/rehearse-window.mjs`) and run one live Linux window across `--source outdoor --castle` (cave/nave mouth, roof dig in rain, tree vs stone multi-rate drying, snow hillside) and `--source ruins --shot lake` (lake `LIQUID` ripple rings, canyon puddles and humidity haze) cycling `--weather` across `Floor` and `Rich`.
- **Files touched:** `docs/plans/logs/0036.md`
- **Done when:** The owner confirms `0.2 m` drip-line softness, streak/flake optical brightness, rock splash jets vs snow powder puffs vs `LIQUID`-only lake rings, `15`-deg slope snow cover on honest cubes, fast `leaf_water` drying vs lingering wet stone/puddles, humidity haze density, and FSR 2 flash stability in `docs/plans/logs/0036.md`.

### Phase 5: Snow-dot and bolt-less flash tuning, lavapipe goldens, NFR §2/§3 readings and doc updates
- **Owner skill:** dev
- **What:** Merge `plan-0187` Phase 5, remove popping `KIND_PUFF` snow-ground contact dots and soften distant flake falloff in `precip.wgsl`, set the `storm` preset's `lightning_per_minute = 0.0` until `Plan 0182` renders 3D bolts, bless `gpu_weather` and `gpu_weather_golden` on lavapipe, and record 2-pair RTX 3080 ABBA timings and lazy `FallMap` VRAM in `docs/nfr*`.
- **Files touched:** `crates/svet-render/src/{weather,precip}.rs`, `crates/svet-render/src/shaders/precip.wgsl`, `crates/svet-render/tests/gpu_weather.rs`, `crates/svet-render/tests/gpu_weather/precip.rs`, `apps/flythrough/src/hud/modes/`, `apps/flythrough/tests/gpu_weather_golden.rs`, `apps/flythrough/tests/golden/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/backlog.md`, `docs/plans/logs/0036.md`
- **Done when:** `KIND_PUFF` snow-ground popping dots are removed (rain `KIND_SPLASH` jets on rock/soil and `KIND_RING` ripples strictly on `LIQUID` remain intact, while falling snow settles silently without ground flashes) and the `storm` preset defaults to `lightning_per_minute = 0.0` (while explicit `lightning_per_minute > 0` and forced-strike API/tests stay green); every gate test runs `<= 10 s` on lavapipe and all weather goldens pass at `0.0000 %` while clear-weather goldens stay byte-identical; workspace gate and `ci-cheap.mjs` (`22/22`) exit `0`; and RTX 3080 `Floor` 1080p storm delta (`fall_map + precip + composite`) holds `<= 0.80 ms` (total `<= 16.6 ms`, `Rich <= 16.6 ms`).

## Data shapes

```rust
// illustrative: crates/svet-render/src/weather.rs (Z-up, metres, no wgpu types)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeatherState {
    pub rain: f32,                 // 0..1 precipitation rate
    pub snow: f32,                 // 0..1 snowfall rate
    pub wind_m_s: [f32; 2],        // horizontal Z-up (x, y) wind in m/s; slants FallMap & streaks
    pub cloud_coverage: f32,       // 0..1 insolation & cloud driver
    pub haze: f32,                 // 0..1 Koschmieder extinction scale (150 m floor at 1.0)
    pub lightning_per_minute: f32, // seeded strike rate (0 = forced strikes only)
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceMoisture {
    pub wetness: f32,         // porous rock/soil dampness (tau_wet 4.4 s, tau_dry 39 s / S)
    pub leaf_water: f32,      // fast-drying canopy foliage film (tau_wet 1.45 s, tau_dry 12 s / S)
    pub puddles: f32,         // closed-basin standing water (tau_fill 8 s, tau_drain 75 s / S)
    pub snow_cover: f32,      // snow & frost blanket (tau_acc 42 s, tau_melt 110 s / (S + 2.7 * rain))
    pub aerosol_washout: f32, // 0..1 wet-deposition haze scrub clearing post-rain air (tau_wash 18 s, tau_recover 180 s)
}
pub enum WeatherQuality { Off, Low, Medium, High } // RenderSettings::weather (ApplyClass::Live)
// Profile defaults: Portable => Low (16 tiles/f, 0.45x particles),
//   Floor | Performance | High => Medium (64 tiles/f, 1.0x), Rich => High (64 tiles/f, 1.6x).
```

## Budgets

- **`docs/nfr.md` §3 Memory (Misc VRAM `<= 1.5 GB`, `+0 B` `svet-world` RAM/VRAM):**
  - Clear weather (`WeatherQuality::Off` or zero active weather): **`+0 B`** (`8 B` `1 x 1` sentinel placeholder + `256 B` uniform).
  - Active weather (`Low | Medium | High`): `2 x 1024 x 1024` `Rg32Float` `FallMap` = **`16.00 MiB`** (`16.78 MB`, `1.1 %` of `1.5 GB`) + `< 2 KiB` tile list; `precip.wgsl` uses **`+0 B`** vertex/particle buffers.
- **`docs/nfr.md` §2 Frame (verified via 2-pair ABBA `PassTimer` timestamps on RTX 3080 Laptop `Floor`/`Rich` 1080p under `ADR-0136`):**
  - RTX 3080 `Floor` 1080p storm: `fall_map` `0.06–0.15 ms` (`65,536` rays), `precip` `0.20–0.45 ms`, `composite` weather terms `0.05–0.15 ms` -> total **`<= 0.80 ms`** (inside §2's `2.6 ms` headroom; snow `27`-count gradient logged separately).
  - RTX 3080 `Rich` 1080p: `0.50–1.10 ms` (inside `Rich` `6.0 ms` forms line, total `<= 16.6 ms`).

## Risks & open questions

- **Sampled-texture limit & wind sharing (`device.rs`, `ADR-0129`):** Binding `FallMap` in `world_layout` slot `23` lifts `SAMPLED_TEXTURES_NEEDED` by `+1` additively over pre-plan `device.rs` (`<= 24` cumulative with `0173` `+1` and `0187` `+2`; `+0` storage buffers, `PassTimer` widened to `64` in `0190`), and reuses `Plan 0127`'s `RenderSettings::wind` directly when `0127` lands first.
- **Cave-mouth puddle sky reflection:** `Sky` Fresnel (`0` extra rays) can reflect bright sky near an overhang lip; attenuating puddle sky reflection smoothly by `sky_open^2` suppresses bright lip glare, judged in Phase 4.
- **Shoreline ring clipping on `10 cm` / `5 cm` banks:** The 8-point octagon test in `precip.wgsl` requires both `FallMap` height continuity and `LIQUID` material presence across the full expanded radius `r_max`, rejecting partial bank hits.

## What this plan does NOT do

- **Weather 2 ([Plan 0182](../0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)):** Moving world-space `StormFront` cells, pre-rain wind-gust waves, distant rain curtains, antisolar rainbows, 5-stage 3D forked lightning & `DirectedStrike` arcs, cloud pocket afterglow, subterranean megacave `WeatherZone`s, and procedural `svet-audio` storm/thunder DSP follow in Plan 0182.
- **Physical snowdrifts or cellular water pooling:** `svet-world` voxels remain untouched (`ADR-0094` cellular fluids live on the Physics track).

## What this removes

- Replaces the pre-`ADR-0086`/`ADR-0133` eight-phase Nov-2026 draft (`upscale.wgsl` `own` hooks, standalone `--fall-tiles` CLI knob, unsplit single-rate wetness, and unbuilt `Plan 0035` media placeholders) with a 5-phase post-`0156`/`0180` design.

**Knob growth:** `+1` flythrough CLI flag (`--weather`), `+1` render settings row (`RenderSettings::weather: WeatherQuality`, `Live`), `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-21 | architect | all | Redrafted as Weather 1 against post-0156/0180 tree (`ADR-0029`, `ADR-0086`, `ADR-0129`, `ADR-0133`): 5-phase lane, multi-rate `wetness`/`leaf_water`/`snow_cover` drying, GPU splash/powder/`LIQUID`-ring contacts, froxel humidity haze, `+1` flag/row; split storm fronts, 3D forked lightning, cave `WeatherZone`s and `svet-audio` synth into Plan 0182. |
| 2026-12-22 | architect | 1 | Added slower `puddles` drainage lag, rain `aerosol_washout` wet deposition clearing post-shower `sky_aerial` haze, and live `Tab`/Inspector weather sliders, `WeatherCycle` toggle and derived moisture/washout readout (`+0` extra CLI flags or `RenderSettings` rows). |
| 2026-12-27 | owner | 3, 4, 5 | Session 3 window (`live/session3.sh` Runs 1 & 2): weather, snow cover, wind-cloud coupling and menus approved; removed popping `KIND_PUFF` snow-ground contact dots (softening distant snow billboard falloff) and muted bolt-less `storm` preset auto-lightning (`lightning_per_minute = 0.0`) until Plan 0182 ships 3D forked bolts. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `Weather` multi-rate drying, washout, live controls and haze | dev | done (2026-12-27; deviations: `apps/editor/tests/cpu/panel.rs` tab count 13->14 for new `Group::Weather`, `scripts/check-surface.mjs` pins, `apps/flythrough/src/inspect/scene.rs` node group) |
| 2: `0.2 m` dirty-tile `FallMap`, `ADR-0029` puddles, slope snow and flash reactive mask | dev | done (2026-12-27; deviations: `apps/flythrough/src/profiler/names.rs` `"gpu:fall map"`, `512 KiB` portable `fall_map_close` scratch buffer, reused existing `GpuWorld::chunk_xy_uploads_since` leaving `gpu_world/mod.rs` and `liquid.wgsl` untouched) |
| 3: Post-FSR 2 rain streaks, drifting snow, ground splashes, powder puffs and `LIQUID` rings | dev | done (2026-12-27; deviations: `apps/flythrough/src/profiler/names.rs` `"gpu:precip"`, `tests/gpu_weather/precip.rs` submodule to stay `< 1,200` lines, `ADR-0129` not yet on this branch so wind hand-off feeds `Clouds` + `LiquidParams::wind_waves`) |
| 4: Owner Linux look window across storm, snow, cave mouth and canyon lake | human | done (2026-12-27, `live/session3.sh` Runs 1 & 2; rain/snow cover/menus approved; snow ground dots removal & storm auto-flash mute folded into Phase 5) |
| 5: Snow-dot and bolt-less flash tuning, lavapipe goldens, NFR §2/§3 readings and doc updates | dev | done (2026-12-27; deviations: none — `docs/backlog.md` unchanged because clear weather shifts `0` pixels relative to `plan-0187`) |

### Notes

- Phase 1 deviation (2026-12-27): adding `Group::Weather` for the plan's `weather` menu group / `svet-editor` Inspector tab required wiring `Group::Weather` into `apps/flythrough/src/inspect/scene.rs` and updating the hardcoded tab-count check (`13 -> 14`) in `apps/editor/tests/cpu/panel.rs`, plus updating `scripts/check-surface.mjs` root pins and `crates/svet-render/tests/cpu/surface.rs` `FRAME_PUB_FNS` (`69 -> 70`) for `Frame::set_weather`.
- Phase 2 deviations (2026-12-27): registered `"gpu:fall map"` in `apps/flythrough/src/profiler/names.rs` for the new `FRAME_PASSES` entry (placed before `"water wave"` to keep `"water wave"` immediately before `"hit"`); added a lazy `512 KiB` (`64 * 32^2 * 8 B`) portable `fall_map_close` scratch buffer (`16.50 MiB` active total, `+0 B` when clear) because WebGPU core forbids `read_write` `rg32float` storage textures; reused existing `GpuWorld::chunk_xy_uploads_since` and implemented `ADR-0029` `Sky` dielectric Fresnel in `weather.wgsl` so near-cap `gpu_world/mod.rs` and `liquid.wgsl` (`1,164` lines) needed `0` edits.
- Phase 3 deviations (2026-12-27): registered `"gpu:precip"` in `apps/flythrough/src/profiler/names.rs` (placed between `"fsr2 tone"` and `"exposure"` in `FRAME_PASSES`, updating `fsr2/mod.rs`'s pass-order assertion); split Phase 3 GPU tests into `crates/svet-render/tests/gpu_weather/precip.rs` loaded via `#[path]` from `gpu_weather.rs` to keep every file `< 1,200` lines; `ADR-0129` (`Plan 0127`) is not on this branch yet, so active weather wind feeds `Clouds` (`Plan 0187`) and `LiquidParams::wind_waves` in `apps/flythrough/src/run/tables.rs` while leaving clear weather untouched.
- Owner winter visual reference (2026-12-22): `@_kevin356` foggy subalpine snow-forest trail (`https://x.com/_kevin356/status/2135124194409238531`, archived at `~/Work/svet-live-archive/owner-stills/references/ref-winter-scene-kevin356-2026-12-22.{mp4,f1.jpg,f2.jpg,f3.jpg}` and `docs/references/local/weather/`):
  1. **Layered conifer bough snow caps vs dark charcoal undersides:** snow piles onto exposed upward-facing outer branch shelves across multiple vertical whorls while bough undersides and inner trunk faces stay dark blackish-green (Phase 2 note: gate foliage snow cover with `FallMap` roof occlusion plus local upward baked `sky_open` so exposed lower outer boughs still catch snow shelves instead of snowing only the single highest `z_top` crown tip, while caves and inner trunks stay dry).
  2. **Short-range overcast fog layering (`V_m ~ 50–80 m`):** high-contrast near silhouettes step smoothly through mid-grey (`20–35 m`) into uniform cool overcast fog (`#6c7072`) by `~60–80 m` under diffuse sky ambient (`cloud_coverage -> 1.0`).
  3. **Scrub twig protrusion:** steep/thin woody shrub tips break through lumpy snow-blanketed ground cover rather than coating vertical twigs uniformly white.

### Close triggers

- **Public API changed:** `svet_render::{Weather, WeatherState, SurfaceMoisture, WeatherCycle, WeatherEvent, WeatherQuality}`, `Frame::set_weather`, `RenderSettings::weather`
- **Budget readings:** `docs/nfr.md` §2 (`Floor` storm delta `0.093–0.119 ms` settled / `0.378 ms` streaming `<= 0.80 ms`, `gpu frame` `10.704–12.125 ms` Floor / `12.715–12.723 ms` Rich `<= 16.6 ms`, snow `27`-count gradient `+0.127 ms` composite) and §3 (lazy `FallMap` `+0 B` clear/off, `+16.50 MiB` active) on RTX 3080 Laptop (`fd8dbfd65`)
- **Tip check:** `scripts/lane.sh tip` exit 0 at `fd8dbfd65`; Mode 4 close gate on merged `c897e3339` (`fb563caee` + `main` `5aa0f3c1d`): `16/16` lavapipe `gpu_weather`/`gpu_weather_golden`/`gpu_shader_portability`, `1/1` `gpu_weather` soak (`8.21 s`), `7/7` sole changed gate tests, `cargo deny check` ok
- **Outstanding `human` phases:** none (Phase 4 completed 2026-12-27)

## Followups

- [Plan 0182](../0182-storm-fronts-forked-lightning-cave-weather-and-audio.md): Weather 2 — moving world-space `StormFront`s, 5-stage 3D forked lightning & `DirectedStrike` arcs, subterranean `WeatherZone` micro-climates and procedural `svet-audio` storm/thunder DSP.
