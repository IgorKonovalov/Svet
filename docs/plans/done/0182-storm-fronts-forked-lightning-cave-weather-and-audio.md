# 0182: Storm fronts, forked lightning, cave weather and audio

> **Status:** done 2026-12-28 (unified Wave-3 close gate 2,862/2,862 green at 08c1fb20c; session-3 storm audio/splash polish landed)
> **Created:** 2026-12-21
> **Milestone:** M4, M8 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0134 (accepted), ADR-0006, ADR-0015, ADR-0030, ADR-0031, ADR-0055, ADR-0076, ADR-0090, ADR-0129, ADR-0133, ADR-0136
> **Runs:** after Plan 0036 (Weather 1, closed) and Plan 0187 (Clouds 1, ADR-0030, closed)

## TL;DR

Build Weather 2 ([ADR-0134](../../adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md), [`weather-and-storm-systems.md`](../../references/weather-and-storm-systems.md)): renderer-free Z-up moving `StormFront`s (`StormFront::sample(tick, x_m, y_m)`) with pre-rain wind-gust waves driving [Plan 0127](../0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)/[0174](../0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) vegetation shear, distant Beer-Lambert rain curtains and post-shower antisolar primary rainbows; 5-stage seeded 3D forked lightning, point-to-point `DirectedStrike` arcs and zero-volume storm-cloud pocket afterglow; explicit subterranean `WeatherZone` micro-climates (`Drip`, `Snow`, `Spores`, `Arcs`) tracing `FallMap` downward from `ceiling_z_m`; and a zero-asset, zero-allocation procedural storm and `343 m/s` delayed-thunder synthesizer in `crates/svet-audio` (`+0` knobs).

## Context & decision

[Plan 0036](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) renders view-uniform outdoor precipitation against an open-sky `FallMap` with silent strike events, leaving kilometre-scale squall arrival, 3D lightning channels, `30..100 m` megacave micro-climates and storm audio unsolved. Per [ADR-0134](../../adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md), we evaluate Z-up `StormFront` cells in closed form, draw post-upscale depth-tested 3D core+halo lightning ribbons paired with Schneider's analytic world-space cloud-pocket mask (`0 B` extra 3D light volume), override `FallMap` ray starts to `ceiling_z_m` strictly inside explicit `WeatherZone` AABBs so overhangs and normal caves stay 100 % dry, and synthesize directional wind, rain, shelter muffling, drips and delayed thunder on `svet-audio::Mixer` with `0 B` of WAV assets or callback allocations.

## Architecture diagram

```mermaid
flowchart LR
  subgraph app["consumer / flythrough"]
    FRONT["StormFront::sample(tick, x_m, y_m)\n+ DirectedStrike + WeatherZone[<=16]"]
  end
  subgraph svet_render["svet-render"]
    FM["fall_map.wgsl\n(ceiling_z_m inside WeatherZone,\n+z_top outdoors)"]
    CLD["clouds + sky pass\n(6-tap rain curtain, primary bow,\nanalytic 3D pocket afterglow)"]
    BOLT["lightning.wgsl + precip.wgsl\n(5-stage 3D core+halo forks,\nzone Drip/Snow/Spores/Arcs)"]
  end
  subgraph svet_audio["svet-audio (48 kHz callback)"]
    SYN["WeatherSynth (0 allocs, ~1.15 MiB)\n(5-band rain/wind, wind_pan gusts,\nshelter + drips, d/343 m/s thunder)"] --> REV["shared FDN Reverb\n(ADR-0015)"]
  end
  FRONT --> FM
  FRONT --> CLD
  FRONT --> BOLT
  FRONT --> SYN
```

## Implementation phases

### Phase 1: Walking skeleton — Z-up `StormFront`, pre-rain wind wave, rain curtain and rainbow
- **Owner skill:** dev
- **What:** Add renderer-free Z-up `StormFront::sample(tick, x_m, y_m)` in `svet-render::weather` (regional `front` vs undulating local `rain` cells, analytic smoothstep `area` cloud travel, pre-rain wind-gust wave into `ADR-0129` foliage wind), add 6-tap Beer-Lambert distant rain curtains and antisolar primary rainbow (`~42 deg` RGB dispersion + Alexander's inner band) to the cloud/sky pass, and extend `--weather` with `front`.
- **Files touched:** `crates/svet-render/src/{lib,weather}.rs`, `crates/svet-render/src/weather/storm_front.rs`, `crates/svet-render/src/frame/{clouds,weather}.rs`, `crates/svet-render/src/shaders/{weather,clouds_common,cloud_march,cloud_sky,composite}.wgsl`, `crates/svet-render/tests/gpu_storm_front.rs`, `apps/flythrough/src/{cli/outdoor.rs,hud/modes/weather.rs,run/frame.rs}`, `scripts/check-surface.mjs`
- **Done when:** CPU unit tests (`< 1 s`, zero `wgpu` types) verify Z-up `(x_m, y_m)` kinematics (`gust` peaks strictly ahead of local `rain` arrival at `(0, 0)`, and integrated cloud `travel` agrees within `1e-5` across `1`-tick vs `60`-tick steps); in `gpu_storm_front` (`< 8 s` on lavapipe; RTX per-phase), an approaching shower cell `800 m` off dims distant sky through the rain curtain while local `precip` stays `0`, and receding drops under low sun (`sun_cos < -0.69`) render an antisolar primary bow peaking at `41.5 +- 1.0` deg (`R > B` outer-to-inner) strictly behind foreground rock.

### Phase 2: 5-stage 3D forked lightning, `DirectedStrike` arcs and subterranean `WeatherZone`s
- **Owner skill:** dev
- **What:** Add seeded 5-stage discharge (`leader` `116 ms` descent -> recursive 3D midpoint-displaced forked `bolt` `<= 1,500` segments + `return_stroke` pulses -> local `impact` -> `2.4 s` `afterglow`), point-to-point `DirectedStrike`, post-FSR 2 depth-tested core+halo ribbons (`lightning.wgsl`), analytic 3D cloud-pocket afterglow (`+0 B` light volume), and `Frame::set_weather_zones` (`MAX_WEATHER_ZONES = 16`, `ceiling_z_m` `FallMap` trace for `Drip | Snow | Spores | Arcs`).
- **Files touched:** `crates/svet-render/src/{lib,fall_map,precip,lightning,weather}.rs`, `crates/svet-render/src/weather/{channel,lightning,zones}.rs`, `crates/svet-render/src/fsr2/mod.rs`, `crates/svet-render/src/frame/{mod,clouds,weather,pipelines,encode}.rs`, `crates/svet-render/src/shaders/{fall_map,weather,precip,lightning,clouds_common,cloud_march,cloud_sky,composite}.wgsl`, `crates/svet-render/tests/gpu_weather_zones.rs`, `apps/flythrough/src/{cave.rs,cli/outdoor.rs,hud/modes/weather.rs,run/frame.rs}`, `scripts/check-surface.mjs`
- **Done when:** CPU tests (`< 1 s`) pin deterministic forked polylines (`<= 1,500` segments, monotonic leader `t0 < t1` to `1.0`, exact `DirectedStrike` endpoints, `stroke_at == 0` at `t >= 2.4 s`); in `gpu_weather_zones` (`< 9 s` on lavapipe; RTX per-phase), `t = -0.05 s` draws descending leader forks without ground impact, `t = 0` lights depth-tested bolt ribbons + post-meter `impact` (`meter_tiles` unchanged), `t = 0.6 s` glows only the cloud's 3D charge pocket, and a sealed `60 m` cavern with `WeatherZone { ceiling_z_m: 58.0, .. }` forms floor puddles, `LIQUID` rings, frost, spores and vault `Arcs` while a `z = 20 m` bridge shelters the floor below and outside tunnels stay 100 % dry.

### Phase 3: Sample-free procedural storm and delayed-thunder synth in `svet-audio`
- **Owner skill:** dev
- **What:** Add pre-allocated, zero-allocation `WeatherSynth` to `crates/svet-audio` (`Command::SetWeatherAudio`, `Command::TriggerThunder`): 5-band noise + whistle rain/wind bed, equal-power `wind_pan` gusts, `0..1` shelter muffling, `20`-slot swept-bubble post-rain drip pool, snow HF damping, and `343 m/s` delayed, `430 m` air-absorbed stereo thunder (`crack` + `31..220 Hz` `pressure` rumble + 8-tap valley echoes + `77 %` rain ducking + cave `Reverb` send), wired into `--audio`.
- **Files touched:** `crates/svet-audio/src/{lib,command,weather}.rs`, `crates/svet-audio/src/mixer/{mod,render}.rs`, `crates/svet-audio/tests/cpu.rs`, `crates/svet-audio/tests/cpu/weather_rain.rs`, `crates/svet-audio/benches/mixer.rs`, `apps/flythrough/src/{audio.rs,run/frame.rs}`, `docs/flythrough.md`, `scripts/check-surface.mjs`
- **Done when:** Headless `svet-audio` unit tests (`< 1 s`, no device) verify exact `0.0` output when idle, `0` heap allocations per `render_block`, `shelter = 1.0` cutting `> 2.5 kHz` spray energy by `>= 12 dB` while sustaining `2.4 s` runoff drips after `rain -> 0`, `snow = 1.0` damping HF rustle, and a `1,029 m` strike emitting `0.0` thunder before `3.00 s` (`144,000` frames at `48 kHz`), stronger HF roll-off than `200 m`, and `>= 40 %` rain-bed ducking; paired `ADR-0020` `mixer` bench logs block cost in `docs/plans/logs/0182.md`.

### Phase 4: Owner Linux look and audio window across `ruins`, `outdoor` and megacaves
- **Owner skill:** human
- **What:** Rehearse a visual sheet (`scripts/rehearse-window.mjs`) and run one live Linux `--audio` window across `--source ruins --weather front` (pre-rain gusts, canyon rain curtain, forked lightning + delayed thunder, rainbow), `--source outdoor --weather snow` (snow damping), and `--source crystals` / `--source cave` (`Drip`, `Snow`, `Spores`, `Arcs` `WeatherZone`s) on `Floor` and `Rich`.
- **Files touched:** `docs/plans/logs/0182.md`
- **Done when:** The owner confirms storm-front pacing (gusts leading rain, distant curtains, subtle rainbow), 5-stage 3D bolt + cloud-pocket afterglow realism, megacave `WeatherZone` drips/frost/spores/arcs and dry bridge overhangs, and procedural wind/rain/shelter/drip/thunder audio balance in `docs/plans/logs/0182.md`.

### Phase 5: Tuning, lavapipe goldens, paired audio bench and NFR §2/§3/§9 readings
- **Owner skill:** dev
- **What:** Apply Phase 4 visual and DSP polish (natural layered velvet-noise/patter rain audio, continuous gapless storm wind bed, brighter HDR 3D forked bolt & return-stroke flash, and varied close-crack / mid-roll / far-rumble thunder archetypes per seed & distance), accept `ADR-0134`, bless `gpu_storm_front`, `gpu_weather_zones` and `gpu_weather2_golden` on lavapipe, and file RTX 3080 and Ryzen 9 5900HS readings in `docs/nfr.md`.
- **Files touched:** `crates/svet-audio/src/weather.rs`, `crates/svet-audio/src/weather/`, `crates/svet-audio/tests/`, `crates/svet-audio/benches/mixer.rs`, `crates/svet-render/src/{weather.rs,weather/,shaders/lightning.wgsl,shaders/cloud_march.wgsl}`, `crates/svet-render/tests/{gpu_storm_front,gpu_weather_zones}.rs`, `apps/flythrough/src/{audio.rs,hud/modes/weather.rs}`, `apps/flythrough/tests/gpu_weather2_golden.rs`, `apps/flythrough/tests/golden/`, `docs/adrs/0134-storm-front-kinematics-forked-3d-lightning-cave-weather-zones-and-procedural-storm-audio.md`, `docs/adrs/README.md`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,03-memory,09-audio}.md`, `docs/plans/logs/0182.md`
- **Done when:** Every gate test runs `<= 10 s` on lavapipe and all goldens pass at `0.0000 %` while clear/dry cave goldens stay byte-identical; workspace gate and `ci-cheap.mjs` (`23/23`) exit `0`; RTX 3080 `Floor` 1080p holds `<= 16.6 ms` (curtain/bow + active bolt `<= 0.45 ms`, `Rich <= 16.6 ms`), and `WeatherSynth` adds `<= 0.05 ms` per `256`-frame `48 kHz` callback block (32-voice turning + storm `<= 1.0 ms`).

## Data shapes

```rust
// illustrative: crates/svet-render/src/weather/ (Z-up: horizontal (x, y) metres, height +z)
pub const MAX_WEATHER_ZONES: usize = 16;

pub struct StormFront {
    pub origin_xy_m: [f32; 2], pub bearing_rad: f32, pub span_m: f32,
    pub duration_ticks: u64, pub seed: u64,
} // StormFront::sample(&self, tick: u64, x_m: f32, y_m: f32) -> StormSample (front, rain, gust, wind_m_s, strike)

pub struct DirectedStrike {
    pub tick: u64, pub from_m: [f32; 3], pub to_m: [f32; 3],
    pub seed: u32, pub strength: f32, pub forks: u8,
}
pub enum WeatherZoneKind { Drip, Snow, Spores, Arcs }
pub struct WeatherZone {
    pub aabb_min_m: [f32; 3], pub ceiling_z_m: f32,
    pub aabb_max_m: [f32; 3], pub intensity: f32,
    pub wind_m_s: [f32; 2],   pub kind: WeatherZoneKind,
} // Frame::set_weather_zones(&mut self, zones: &[WeatherZone]) (NOT_SETTINGS)

// illustrative: crates/svet-audio/src/weather.rs (pre-allocated in Mixer, zero callback allocs)
pub struct WeatherAudio {
    pub rain: f32, pub wind: f32, pub snow: f32, pub storm: f32,
    pub gust: f32, pub wind_pan: f32, pub shelter: f32, // 0 = open sky/vault, 1 = deep cover
}
pub struct ThunderStrike { pub distance_m: f32, pub pan: f32, pub strength: f32, pub seed: u32 }
```

## Budgets

- **`docs/nfr.md` §3 Memory (`<= 1.5 GB` Misc VRAM) & §9 Audio RAM:**
  - `svet-render`: `<= 216 KiB` lazy `LightningMesh` ribbon buffer (`<= 1,500` segments) + `1 KiB` `WeatherZone` uniform + **`+0 B`** extra 3D light textures or `FallMap` allocations (reuses Plan 0036's `16 MiB` `FallMap`).
  - `svet-audio`: **`~1.15 MiB`** fixed RAM per `Mixer` (`4` pre-allocated thunder slots sharing a stereo `3.0 s` `48 kHz` valley-echo ring + subsampled `8 kHz`/`256 Hz` envelopes; **`0 B`** shipped WAVs, **`0`** callback allocations).
- **`docs/nfr.md` §2 GPU Frame (2-pair ABBA `PassTimer` on RTX 3080 Laptop `Floor`/`Rich` 1080p under `ADR-0136`):**
  - Distant rain curtain + rainbow in cloud/sky pass: `+0.08–0.20 ms` RTX `Floor` (`0.00 ms` indoors).
  - Active 3D lightning strike (`<= 2.4 s`): `lightning.wgsl` + cloud-pocket mask `<= 0.25 ms` RTX `Floor` (`0.00 ms` between strikes).
  - `WeatherZone` `FallMap` ceiling test (`<= 16` zones): `<= 0.03 ms` (`0.00 ms` when empty).
- **`docs/nfr.md` §9 Audio callback (`256` frames at `48 kHz` = `5.33 ms`, Ryzen 9 5900HS paired `ADR-0020` bench):**
  - Idle `WeatherSynth`: **`0.000 ms`**; full storm + drips + `2` overlapping thunder strikes: **`<= 0.05 ms` / block** (keeping 32-voice turning + storm `<= 1.0 ms`).

## Risks & open questions

- **Overlapping subterranean `WeatherZone`s:** When two zone AABBs overlap in XY, `fall_map.wgsl` picks the lowest `ceiling_z_m` whose `[aabb_min.z, ceiling_z_m]` brackets the camera/surface band so nested alcove overrides win deterministically.
- **Bright bolt ribbons, post-FSR 2 pass order, `PassTimer` and `world_layout` (`ADR-0096`):** Like Plan 0036's `"precip"`, `"lightning"` (`lightning.wgsl`, standalone `VERTEX_FRAGMENT` pass) slots into `FRAME_PASSES` (`36 -> 37`, within `PassTimer`'s `64`-pass `u64` bitmask) after `"fsr2 tone"` and before `"precip"`/`"exposure"` (`fsrs_passes_close_the_frame_passes` in `fsr2/mod.rs`), scaling HDR core+halo ribbons by `exposure_now()` so `meter_of` never sees thunderbolts (`0` `AutoExposure` pumping); `WeatherZone[<= 16]` packs into `@group(0)` binding `26`'s `WeatherUniform` (`+0` `world_layout` slots, keeping `SAMPLED_TEXTURES_NEEDED = 24` and `STORAGE_BUFFERS_NEEDED = 13` unchanged).
- **Subnormal float decay in `WeatherSynth` filters:** Reusing `mixer/render.rs`'s `settle(x, target)` and `reverb::flush` on all 5-band noise states, resonator poles and valley-echo states prevents CPU subnormal spikes as storms fade to silence.

## What this plan does NOT do

- **Supercell tornado vortices or debris physics:** AllWeatherJS's Vatistas cyclostrophic funnel march (`tornado.js`) and physical wind forces on rigid bodies (`svet-physics`) remain out of scope unless a consumer requests tornadoes.
- **Gameplay lightning damage or fire ignition:** `svet-render` and `svet-audio` stay purely cosmetic; a game that wants strikes to ignite `ADR-0094` cellular fire schedules the strike in server logic and hands `DirectedStrike` to clients.

## What this removes

- Removes `Plan 0036`'s stdout-only placeholder strike logging in `apps/flythrough` (replacing it with live `WeatherSynth` delayed thunder when `--audio` is active) and retires uniform-only flash rendering on outdoor storm presets in favour of 5-stage 3D forked channels.

**Knob growth:** `+0` flythrough CLI flags (extends Plan 0036's `--weather` preset enum with `front` and cave presets `drip|spores|arcs`), `+0` render settings rows (scales off Plan 0036's `WeatherQuality`), `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-28 | architect | 1, 2, 3 | Pre-lane drift sync at `v0.102.0`: updated cloud/weather paths to shipped `Plan 0187`/`0036` files (`weather.rs` + `weather/*`, `precip.rs`, `hud/modes/weather.rs`, `clouds_common`/`cloud_march`/`cloud_sky.wgsl`, `check-surface.mjs`), and pinned post-`"fsr2 tone"` `"lightning"` ordering (`FRAME_PASSES` `36 -> 37 <= 64`) with `+0` `world_layout` bindings. |
| 2026-12-28 | architect | 4, 5 | Morning window (`wave3-morning1` Runs 8 & 9) polish scope in Phase 5: natural layered velvet-noise/patter rain DSP, gapless storm-stage wind bed, brighter HDR 3D forked bolt & return-stroke flash, and varied per-bolt thunder duration/character archetypes (`ADR-0134` accepted). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — Z-up `StormFront`, pre-rain wind wave, rain curtain and rainbow | dev | done (`gpu_storm_front` 7.57 s lavapipe; see `### Notes`) |
| 2: 5-stage 3D forked lightning, `DirectedStrike` arcs and subterranean `WeatherZone`s | dev | done (`gpu_weather_zones` 8.28 s lavapipe, `pipeline_times` ok; see `### Notes`) |
| 3: Sample-free procedural storm and delayed-thunder synth in `svet-audio` | dev | done (5/5 `weather_rain` 0.18 s; full storm+2 thunders `+0.0169 ms`/block, `1.16 MiB` RAM) |
| 4: Owner Linux look and audio window across `ruins`, `outdoor` and megacaves | human | done (morning window 2026-12-28; Run 8 polish routed to Phase 5, Run 9 Spores approved) |
| 5: Tuning, lavapipe goldens, paired audio bench and NFR §2/§3/§9 readings | dev | done (4 Run 8 polish fixes + 3 lavapipe goldens `0.0000 %` + `WeatherSynth` `0.0157 ms` + RTX 3080 `Floor`/`Rich` `<= 16.6 ms`; `ADR-0134` accepted) |

### Notes

- Phase 1 minor same-crate file notes: updated `crates/svet-render/src/{frame/compose.rs,frame/pass_specs.rs,layout_tests.rs,settings.rs}` for `WEATHER_FLAG_STORM_FRONT`, `WeatherUniform` mirror, `cloud_sky`/`cloud_march` `WEATHER_WGSL` joins, and `RenderSettings::NOT_SETTINGS`, and `apps/flythrough/src/run/frame_prepare.rs` to feed camera XY into `StormFront` (`configure_frame` refactored to stay within clippy's 150-line cap).
- Phase 2 minor same-crate file notes: updated `crates/svet-render/src/{frame/compose.rs,frame/encode_binds.rs,frame/reload.rs,layout_tests.rs,settings.rs}` and `crates/svet-render/tests/cpu/surface.rs` (`FRAME_PUB_FNS` 70 -> 71 for `Frame::set_weather_zones`), plus `apps/flythrough/src/{profiler/names.rs,run/tables.rs}` (`gpu:lightning` scope and cave/showcase `WeatherZone` wiring). Kept `cloud_lightning_pocket` strictly in `cloud_march.wgsl` (omitted from `cloud_sky.wgsl`) so sky irradiance and lake reflections stay shimmer-free and ground `meter_tiles` stays unchanged.
- Phase 3 minor same-crate file notes: updated `apps/flythrough/src/hud/modes/weather.rs` to queue `PendingThunder` strike contacts for `apps/flythrough/src/run/frame.rs::audio_step` (`apps/flythrough/src/audio.rs` computes 5-ray `weather_shelter`, `weather_audio_target` and listener-relative `thunder_from_world`), and split two test helper functions in `crates/svet-render/tests/gpu_weather_zones.rs` under clippy's 150-line cap.
- Owner night-storm visual reference (`2026-12-23`, `@BrandynShips` `https://x.com/BrandynShips/status/2135783885677944887`, archived at `~/Work/svet-live-archive/owner-stills/references/ref-clouds-weather-brandynships-2026-12-23-f4.jpg`): support pure **intra-cloud ("sheet") lightning** as a first-class strike kind in Phase 2—firing Schneider's analytic 3D cloud-pocket multi-scatter glow inside moonlit storm towers without requiring a ground-strike ribbon—so distant/night storms pulse organically between ground bolts.
- Localized supercell & inspector UX reference (`2026-12-28`, IDEDARY *Realmdive 07* `6VC9N1TmyU0`, [`weather-and-storm-systems.md`](../../references/weather-and-storm-systems.md) §3, stills `ref-realmdive07-idedary-2026-12-28-f{1,4}*.jpg`): (a) drive local `anvil_top_m` lift and rain-base lowering in `cloud_march.wgsl`/`cloud_bsm.wgsl` from a bounded 2D convective cell envelope (not global `clouds.shell.x` alone) plus low froxel scud when a storm core intersects mountain slopes; and (b) expose `Here` (overhead) vs `Coming` (upwind-spawned) triggers and an `over you:` local `StormSample` readout in `Tab::Weather` (`+0` `RenderSettings` rows).

- Phase 5 minor same-crate file notes: split `crates/svet-audio/src/weather.rs` into `weather/{rain,thunder}.rs` (staying well under `1,200` lines), updated `crates/svet-render/src/{lightning.rs,frame/weather.rs,shaders/composite.wgsl}` for physical sky-scaled bolt radiance, overlap-normalized corona halo, and material-tinted post-meter canyon return-stroke flashes, and visually verified RTX 3080 canyon stills (`live/stills/ruins-canyon-{00010,00617,01040}.png`) plus all 3 lavapipe golden fixtures (`storm_curtain_bolt.png`, `storm_rainbow.png`, `cave_zone_drip_arcs.png`).

### Close triggers

- **Public API changed:** `svet_render::{StormFront, StormSample, DirectedStrike, WeatherZone, WeatherZoneKind, MAX_WEATHER_ZONES}`, `Frame::set_weather_zones`, `svet_audio::{WeatherAudio, ThunderStrike, Command::SetWeatherAudio, Command::TriggerThunder}`
- **Budget readings:** `docs/nfr.md` §2 (`StormFront` curtain/bow `+0.10–0.12 ms`, `gpu:lightning` `0.006 ms` peak / `+0.16–0.17 ms` combined `<= 0.45 ms`, RTX 3080 `Floor` `10.32–11.91 ms` / `Rich` `13.23 ms <= 16.6 ms`), §3 (`LightningMesh` lazy `70.3 KiB <= 216 KiB`, `WeatherUniform` `1,008 B`, `+0 B` 3D light volume, `frame targets` `637.1 MB` `42.5 %` of `1.5 GB`) and §9 (`WeatherSynth` `1.20 MiB` fixed RAM, `0` allocs, `0.0157 ms` / `256`-frame block `<= 0.05 ms`, 32 turning HRTF voices + storm `0.468 ms <= 1.0 ms`)
- **Tip check:** `scripts/lane.sh tip` exit 0 at `d8eab895c` (`7/7` sole gate tests on lavapipe + `23/23` `ci-cheap.mjs`)
- **Outstanding `human` phases:** none

## Followups
