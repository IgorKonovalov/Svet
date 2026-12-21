# 0037: Night sky 1: stars, Milky Way, moon phases and tint

> **Status:** done, 2026-12-21 (closed; ADR-0032 accepted)
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in `docs/roadmap.md`
> **Related ADRs:** ADR-0032 (accepted), ADR-0026, ADR-0033, ADR-0055, ADR-0061, ADR-0070, ADR-0076, ADR-0086, ADR-0122
> **Runs:** Look lane, after Plan 0034 (Water 1) and ahead of Plan 0146 (video showcase)

## TL;DR

Build Night Sky Part 1 ([ADR-0032](../../adrs/0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md)): a cube-binned, flux-conserving twinkling star catalogue — shipping the real J2000 Earth naked-eye sky (`StarCatalog::earth()`, Yale Bright Star Catalogue 5th Rev. Ed. `V/50`, `~9,096` real stars to `V <= 6.5` with exact constellations and `B-V` colours in `~72 KiB` embedded binary data, alongside `StarCatalog::generate` for procedural worlds) — and a bold multi-hue procedural Milky Way band (warm golden-rose Sagittarius core, violet-to-cobalt spiral arms and sharp dark Great Rift dust-extinction filaments) stable under FSR 2, physically phased moon disc with procedural lunar maria and earthshine, silver-blue 3D moonlight shadows reusing [ADR-0122](../../adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md) (`0` extra shadow passes), airglow ambient sky in `sky_view`/`E_sky`, optional sky bodies (planets, comets, meteors), wave-spread night water reflections in `liquid.wgsl` ([ADR-0029](../../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)) and a luminance-preserving Purkinje night tint (`~170 KiB` VRAM, `+0` device-limit raises, `+1` CLI flag `--moon-phase`, `+0` settings rows; Aurora deferred to Part 2 after Clouds 1).

## Context & decision

Today outdoor nights show only flat moon scattering (or black on a new moon) and an untextured full white moon disc, while `Sky::key_light()` already drives [ADR-0122](../../adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md)'s unified 3D shadow walk and `liquid.wgsl` ([ADR-0029](../../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)) reflects only `sky_view` plus unphased sun/moon glints. Per [ADR-0032](../../adrs/0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md), we bind `sky_e` (`96 B`) as `var<uniform>` in `composite` and `liquid` so `@group(0) @binding(25)` `NightUniform` (`~256 B`) and `@group(2) @binding(17)` `night_data` (`~170 KiB`) serve both `composite.wgsl` (`LDR` + FSR 2 `HDR`) and `liquid.wgsl` with `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20` unchanged, feed airglow through `SkyUniform` and `sky_view.wgsl` into `E_sky`, apply `NightTint` after `meter_of`, and keep daylight/cave frames byte-identical.

## Architecture diagram

```mermaid
flowchart LR
  subgraph app["consumer / flythrough"]
    CLK["Clock + moon_phase\nNight + StarCatalog + NightTint"]
  end
  subgraph svet_render["svet-render"]
    UNI["NightUniform (@group(0) @binding(25))\nnight_data (~170 KiB, @group(2) @binding(17))"]
    SV["sky_view.wgsl\n+ airglow * T_atm"] --> ESKY["sky_irradiance.wgsl\nE_sky (uniform in liquid/composite)"]
    KEY["Sky::key_light (moon)\nADR-0122 sun_visibility_3d"] --> LIT["light + temporal"]
    UNI --> LIQ["liquid.wgsl\nnight sky + wave-spread stars/moon"]
    UNI --> COMP["composite.wgsl (LDR + HDR)\nMilky Way + erf stars + phased moon\n+ bodies -> meter -> NightTint"]
    SV --> LIQ
    ESKY --> LIQ
    LIQ --> COMP
    SV --> COMP
    LIT --> COMP
  end
  CLK --> UNI
  CLK --> SV
```

## Implementation phases

### Phase 1: Walking skeleton — `StarCatalog`, celestial frame, flux-conserving stars and FSR 2 check
- **Owner skill:** dev
- **What:** Add `night.rs` (`StarCatalog`, `celestial_to_world`, 64-entry blackbody table, `StarBand`, `Night`); bind `sky_e` as `var<uniform>` so `@group(0) @binding(25)` `NightUniform` and `@group(2) @binding(17)` `night_data` (`~170 KiB`) keep `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20`; draw `erf` stars, twinkle and Milky Way in `night.wgsl`, `composite.wgsl` (`LDR`/`HDR`) and `liquid.wgsl`; and measure FSR 2 star stability.
- **Files touched:** `crates/svet-render/src/night.rs`, `crates/svet-render/src/frame/{mod,night,sky,pass_specs,output_binds,encode_binds,pipelines,upscale,compose}.rs`, `crates/svet-render/src/shaders/{night,composite,liquid}.wgsl`, `crates/svet-render/src/{settings,lib,layout_tests}.rs`, `crates/svet-render/tests/gpu_night.rs`, `scripts/check-surface.mjs`
- **Done when:** CPU unit tests in `night.rs` (`< 1 s`) pin stratified magnitude counts within `1`, `celestial_to_world` agreement with `body_direction` within `1e-5`, blackbody Rec. 709 unit luminance within `1e-3` and `StarBand` fraction; `layout_tests` and `gpu_shader_portability` (`< 2 s`, MSL 2.4 `<= 31` buffers and FXC rules, with `device.rs` limits unchanged at `13` storage buffers and `20` sampled textures) pass; in `gpu_night` (`< 8 s` on lavapipe; RTX per-phase), a star's summed flux over `9 x 9` pixels equals `E` within `1 %` across all FSR 2 jitter phases, zenith twinkle stays bit-identical across `time_s` while `10`-deg elevation twinkles, daylight skips the loop byte-identically, `set_night(None)` reserves `+0 B`, and the FSR 2 reading (`docs/plans/logs/0037.md`) selects `star_psf_px` (`<= 10 %` flux spread over `36` frames; stop for architect amendment if missed).

### Phase 2: Phased moon with procedural maria, sky bodies, airglow and night water reflections
- **Owner skill:** dev
- **What:** Upgrade `sky.wgsl::disc_of` with `BodyLook::{Flat, Lit { earthshine, maria }}` (Lommel-Seeliger terminator, `1e-4` new-moon clamp, radius-based star occlusion) and Allen's `moon_phase_illuminance`; add `SkyBody` (`MAX_SKY_BODIES = 16`, `TailAxis`) in `night.wgsl` for `composite.wgsl` and wave-spread `liquid.wgsl` water reflections; and feed `Night::background` airglow through `SkyUniform` and `sky_view.wgsl` into `E_sky`.
- **Files touched:** `crates/svet-render/src/{night,sky,settings,lib,layout_tests}.rs`, `crates/svet-render/src/frame/{night,sky,compose}.rs`, `crates/svet-render/src/shaders/{sky_atmosphere,sky,sky_view,night,liquid,composite}.wgsl`, `crates/svet-render/tests/gpu_night.rs`, `scripts/check-surface.mjs`
- **Done when:** CPU tests (`< 1 s`) pin Allen's law (`0.0910` at `90` deg within `0.5 %`, `1.0` at `0` deg) and `MAX_SKY_BODIES` cap error; in `gpu_night` (`< 8 s` on lavapipe; RTX per-phase), `Lit` matches `Flat` within `1e-5` at phase `0` (`maria = 0`), splits cleanly at the quarter-moon terminator with exact `earthshine` and finite new-moon texels (`0` `NaN`/`Inf`), hides stars behind even a dark `e = 0` moon disc, points a comet tail `AwayFromSun`, reflects stars, Milky Way and phased moon on a `LIQUID` water pool (crisp when calm, smoothly spread with wave roughness and visible upward through Snell's window), and feeds `Night::background` through `sky_view` into `E_sky(+z)` so a moonless open floor reads non-zero ambient skylight while a closed box reads `0`.

### Phase 3: Purkinje `NightTint`, testbed `--moon-phase` and night showcase wiring
- **Owner skill:** dev
- **What:** Implement luminance-preserving Purkinje `NightTint` (`Frame::set_night_tint`, `NOT_SETTINGS`) in `composite.wgsl` right after `meter_of` (covering both `LDR` and FSR 2 `HDR` paths); wire default outdoor night sky (stars, Milky Way, phased silver-blue moonlight + airglow, tint), `--moon-phase DEG` and menu toggles (`moon phase`, `sky bodies`, kept in `night.rs` under `toggles.rs`'s 1200-line cap) into `apps/flythrough`.
- **Files touched:** `crates/svet-render/src/{night,settings,lib,layout_tests}.rs`, `crates/svet-render/src/shaders/{night,composite}.wgsl`, `crates/svet-render/tests/gpu_night.rs`, `apps/flythrough/src/{lib,night,daylight,toggles}.rs`, `apps/flythrough/src/cli/outdoor.rs`, `apps/flythrough/src/hud/modes.rs`, `apps/flythrough/src/run/tables.rs`, `docs/flythrough.md`, `scripts/check-surface.mjs`
- **Done when:** CPU tests (`< 1 s`) parse/refuse `--moon-phase` (`0..360`, `h_moon = h + PI + deg` so `0` = full, `90` = waxing western quarter, `180` = new, `270` = waning quarter) and verify menu notice words while `Clock::sky` keeps unscripted `MOON_OVER_SUN` (artistic night moonlight + airglow + `NightTint` applied by `night.rs` in `set_sky_and_styles` only once `sun_dir.z <= 0` so daytime and `Clock::sky`-only goldens stay byte-identical); in `gpu_night` (`< 9 s` on lavapipe; RTX per-phase), `NightTint` matches the `log10(Y)` smoothstep table within `1e-4`, preserves pixel luminance `Y` within `1e-5` relative, leaves settled `AutoExposure` bit-identical, leaves warm torch-lit walls (`Y > none_above`) untouched while cooling moonlit stone (`Y < none_above`), and keeps dim-wall frame-to-frame chromatic delta `<= 1.25x` tint-off under FSR 2 (`docs/plans/logs/0037.md`).

### Phase 4: Owner night look window across `ruins`, `castle` and `outdoor`
- **Owner skill:** human
- **What:** Rehearse a night sheet (`scripts/rehearse-window.mjs`) and run one live Linux window across `--source ruins --shot lake` (`00:00` stars/Milky Way plus `04:00` full and `20:30 --moon-phase 90` quarter western moon reflected on water), `--source outdoor --castle` (`00:00` moonlight shadows vs warm nave interior) and `--source outdoor` (Milky Way, phases `0/90/180`, comet) on `Floor`, `Rich` and `Portable`.
- **Files touched:** `docs/plans/logs/0037.md`
- **Done when:** The owner confirms star density/brightness, Milky Way subtlety, zero FSR 2 star crawl/shimmer in flight and on rippled lake water, moon phase/maria look, silver-blue moonlight readability vs warm indoor lanterns, Purkinje tint strength, and testbed defaults ahead of `Plan 0146`.

### Phase 5: Tuning, lavapipe goldens, NFR §2/§3/§7 readings and doc updates
- **Owner skill:** dev
- **What:** Apply any Phase 4 tuning, bless `gpu_night` and `apps/flythrough/tests/gpu_night_golden.rs` goldens (`night_stars`, `night_moon_quarter`, `dusk_comet`, `ruins_lake_night`) on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe, record 2-pair RTX 3080 (`Floor`, `Rich`) and RADV RENOIR (`Portable`) ABBA timings at `00:00` and `12:00` plus VRAM and star-build ms in `docs/nfr.md` / `docs/nfr/02,03,07`, and flag stale README stills.
- **Files touched:** `crates/svet-render/tests/gpu_night.rs`, `apps/flythrough/tests/gpu_night_golden.rs`, `apps/flythrough/tests/golden/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/nfr/07-startup-and-build.md`, `docs/backlog.md`, `docs/plans/logs/0037.md`
- **Done when:** Every gate test passes `<= 10 s` on lavapipe (heavier 72-frame FSR 2 spread check marked `#[ignore = "soak"]`) and all night goldens pass at `0.0000 %` while existing day/cave/outdoor goldens remain byte-identical; workspace gate and `ci-cheap.mjs` exit `0`; RTX 3080 `Floor` `12:00` composite delta is within noise (`<= 0.02 ms`) and `00:00` delta is `<= 0.25 ms` (total `<= 16.6 ms`); and RADV RENOIR `Portable` holds settled `00:00` wall p50 `<= 33.3 ms`.

## Data shapes

```rust
// illustrative: crates/svet-render/src/night.rs (all per-frame/data inputs in NOT_SETTINGS)
pub const MAX_SKY_BODIES: usize = 16;

pub struct Night {
    pub celestial_to_world: [[f32; 3]; 3],
    pub time_s: f32,               // game clock for twinkle only
    pub zero_mag_illuminance: f32, // frame radiance units for mag-0 star
    pub star_gain: f32,
    pub star_psf_px: f32,          // Gaussian sigma in internal pixels (Phase 1 pick)
    pub twinkle: f32,              // 0..1 horizon air-mass twinkle strength
    pub milky_way: f32,            // 0 = off, 1 = procedural galactic band radiance scale
    pub background: [f32; 3],      // airglow zenith radiance (frame units) fed into sky_view
    pub moon_look: BodyLook,       // Flat | Lit { earthshine: f32, maria: f32 }
}
pub struct StarParams {
    pub seed: u32, pub count: u32, pub limit: f32, pub slope: f32, pub brightest: f32,
    pub temperature_k: [f32; 2], pub color_saturation: f32, pub band: Option<StarBand>,
}
pub enum BodyLook { Flat, Lit { earthshine: f32, maria: f32 } }
pub struct SkyBody {
    pub direction: [f32; 3], pub angular_radius: f32, pub illuminance: [f32; 3],
    pub look: BodyLook, pub tail: Option<Tail>,
}
pub struct NightTint { pub strength: f32, pub hue: [f32; 3], pub full_below: f32, pub none_above: f32 }
// @group(0) @binding(25) var<uniform> night: NightUniform (~256 B);
// @group(2) @binding(17) var<storage, read> night_data: array<u32> (~170 KiB, bound in composite & liquid,
//   16 B placeholder until first set_night/set_star_catalog; sky_e switched to var<uniform> in both passes):
//   6 * 32 * 32 + 1 cell offsets (24.6 KiB) + 9000 * 16 B GpuStar (144 KiB) + 16 * 64 B GpuBody (1 KiB)
// Frame::set_night(Option<Night>), set_star_catalog(Option<&StarCatalog>),
//        set_sky_bodies(&[SkyBody]) -> Result<(), SkyBodiesFull>, set_night_tint(Option<NightTint>)
```

## Budgets

- **`docs/nfr.md` §3 Memory (Misc VRAM `<= 1.5 GB`):** `night_data` (`169.6 KiB` at default `9,000` stars) + `NightUniform` (`256 B`) = **`~0.17 MB`** (`night_data` lazily allocated on first `set_night(Some(..))` / `set_star_catalog(Some(..))`; **`+0 B`** reported in `Frame::frame_bytes()` with `Night::None` or on cave worlds; **`+0 B`** render targets).
- **`docs/nfr.md` §2 Frame (estimates on all-sky `00:00` view; verified via 2-pair ABBA `PassTimer` timestamps on RTX 3080 Laptop `Floor`/`Rich` 1080p and one RADV RENOIR `Portable` 720p batch):**
  - Daylight (`12:00`): `<= 0.02 ms` delta (single uniform branch skips star/Milky Way loop in `composite` and `liquid`).
  - RTX 3080 `Floor` / `Rich` `00:00`: `composite` `+0.10–0.20 ms` (cap `<= 0.25 ms`, stays inside §2's `3.0 ms` Post line and `16.6 ms` frame); `liquid` `+0.03–0.06 ms` on water scenes (`0.00 ms` on dry worlds); `sky_view` `+0.01 ms`; `light` `+0.00 ms` (reuses `ADR-0122` `sun_visibility_3d`).
  - RADV RENOIR `Portable` `00:00` (`640 x 360` internal): `composite` `+0.4–0.9 ms`, holding settled wall p50 `<= 33.3 ms`.
- **`docs/nfr.md` §7 Startup:** CPU generation and cube-binning of `9,000` stars `< 3 ms`.

## Risks & open questions

- **FSR 2 `RenderScale::Two` star ringing or crawl:** At `960 x 540` internal with `sharpness = 0.5`, too-small `star_psf_px` flickers across jitter phases while too-large sigma blurs stars into `3 px` blobs. Phase 1 measures `star_psf_px` in `{0.45, 0.60, 0.80, 1.0}` directly under FSR 2 (`scale = 2` and `1`) before Phase 2; fallback is marking bright star miss pixels lightly reactive in `fsr2/input.wgsl` (noting post-upscale tone mapping runs in `fsr2/rcas.wgsl` whenever `sharpness > 0` and `fsr2/tone.wgsl` only at `sharpness == 0`).
- **Night brightness vs warm indoor lanterns:** Physical full-moon illuminance (`1/400,000` of sun) reads near-black under `AutoExposure::max = 16.0`; `apps/flythrough/src/night.rs` fades in an artistic moonlight scale (`~0.08–0.12` frame units, judged in Phase 4) only once `sun_dir.z <= 0` while keeping `Body::moon` and `Clock::sky` physical and `AutoExposure` untouched.
- **Stage binding & Metal MSL 2.4 limits (`device.rs`, `gpu_shader_portability.rs`):** Adding `BufferUsages::UNIFORM` to `SkyState::irradiance` (`96 B`) and reading `sky_e` as `var<uniform>` in `composite.wgsl` and `liquid.wgsl` frees one storage-buffer slot in both passes for `@group(2) @binding(17)` `night_data`, while `@group(0) @binding(25)` `NightUniform` sits at `<= 8 / 12` uniform buffers per stage — holding **`STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20` unchanged** and Metal MSL 2.4 at `<= 21 / 31` buffer slots.

## What this plan does NOT do

- **Night Sky Part 2 (Aurora):** The 3D marched aurora curtain shell (`90–320 km`), quarter-res temporal history buffers and `night_light` hemisphere map are deferred to Night Sky Part 2 after Clouds 1 (`ADR-0030`, tracked in `docs/backlog/look-and-light.md`).
- **Painted skybox cube maps or body texture arrays:** Replaced in Part 1 by zero-VRAM procedural Milky Way and procedural lunar maria; optional `set_sky_texture` stays out of Part 1 unless a consumer requests it.
- **Dynamic exposure key changes (`Krawczyk et al.`), eclipses or planet ephemerides:** Consumer computes body directions; `AutoExposure` stays unchanged.

## What this removes

- Removes `apps/flythrough/src/daylight.rs`'s hardcoded full-moon-only opposite-sun assumption and replaces `sky.wgsl::disc_of`'s flat untextured moon circle with `BodyLook`-driven phased shading (keeping `Flat` available for tests).

**Knob growth:** `+1` flythrough CLI flag (`--moon-phase`), `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-21 | architect | all | Redrafted Night Sky Part 1 against post-0155/0156/0170 tree (`ADR-0070`, `ADR-0086`, `ADR-0122`): 5-phase 2-day lane, `~170 KiB` unified `night_data` buffer, procedural Milky Way + lunar maria, airglow in `sky_view`/`E_sky`, `+1` CLI flag (`--moon-phase`); deferred Aurora to Part 2 after Clouds 1. |
| 2026-12-21 | owner | 3 | Approved Plan 0037: kept `AutoExposure::max = 16.0` unchanged with artistic testbed full-moon illuminance + airglow + Purkinje `NightTint`, and kept `+1` CLI flag (`--moon-phase DEG`) only. |
| 2026-12-21 | architect | all | Pre-lane drift check against post-0034/0175 tree: wired `night.wgsl` into `liquid.wgsl` for wave-spread night water reflections (`ruins --shot lake`), switched `sky_e` (`96 B`) to `var<uniform>` in `composite`/`liquid` so `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20` stay unchanged within MSL 2.4 caps, and refreshed touched paths (`frame/upscale.rs`, `tests/golden/`, `check-surface.mjs`). |
| 2026-12-21 | owner + architect | 1, 3, 4 | Phase 4 Window 1 feedback (`~/Work/svet-live-archive/owner-stills/plan-0037/0037-p4-{1,2}-*.jpg`): (1) merge `main` (`Plan 0160`) to drop pre-0160 clipped castle tree; (2) ship real J2000 Earth naked-eye stars (`StarCatalog::earth()`, public-domain Yale Bright Star Catalogue 5th Rev. Ed. `V/50`, `~9,096` stars with real RA/Dec/Vmag/B-V constellations in `~72 KiB` embedded table) as testbed default alongside `StarCatalog::generate`; (3) eliminate ACES wing saturation and tighten star PSF so stars read as sharp pinpoints with true magnitude hierarchy instead of fat discs; (4) upgrade `milky_way_radiance` to a bold, high-contrast galactic arch with warm golden-rose Sagittarius core, lavender/cobalt outer star clouds, sharp `exp(-tau)` Great Rift dark dust filaments and fine unresolved stellar granulation. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `StarCatalog`, celestial frame, flux-conserving stars and FSR 2 check | dev | done |
| 2: Phased moon with procedural maria, sky bodies, airglow and night water reflections | dev | done |
| 3: Purkinje `NightTint`, testbed `--moon-phase` and night showcase wiring | dev | done |
| 4: Owner night look window across `ruins`, `castle` and `outdoor` | human | done |
| 5: Tuning, lavapipe goldens, NFR §2/§3/§7 readings and doc updates | dev | done |

### Notes

- Phase 1: updated `crates/svet-render/tests/cpu/surface.rs` (`FRAME_PUB_FNS` 62 -> 64 and added `src/frame/night.rs` to `FRAME_FILES`) for `Frame::{set_night, set_star_catalog}`.
- Phase 2: updated `crates/svet-render/tests/cpu/surface.rs` (`FRAME_PUB_FNS` 64 -> 65) for `Frame::set_sky_bodies`.
- Phase 3: updated `crates/svet-render/tests/cpu/surface.rs` (`FRAME_PUB_FNS` 65 -> 66) for `Frame::set_night_tint`, and updated `crates/svet-render/src/frame/{night,compose}.rs` to carry `NightTint` uniform flags and setter.
- Phase 4 / 5: split `crates/svet-render/src/night.rs` into `crates/svet-render/src/night/{mod,catalog}.rs` + `crates/svet-render/src/stars_bsc5.bin` (`72,768 B`, `9,096` real Yale BSC5 `V/50` J2000 stars) to stay within the `1,200`-line source cap; selected `DEFAULT_STAR_PSF_PX = 0.52` (`<= 10 %` FSR 2 spread on both RTX and lavapipe); switched `milky_way_radiance` to 4-octave rotated 3D fractal value-fBm star clouds and Beer-Lambert Great Rift dust lanes (`TESTBED_MILKY_WAY = 1.05` after Phase 4 pass verdict); queued RADV RENOIR `Portable` `00:00` cells in `.git/svet-night-queue` per lane rule 8; `ruins_lake_night_golden` uses a compact `3 x 3 x 1`-chunk `ruins::materials()` canyon lake so all 4 night goldens run `<= 10 s` (`6.0–7.0 s`) on lavapipe.

### Close triggers

- **Public API changed:** `svet_render::{Night, StarParams, StarCatalog, Star, StarBand, BodyLook, SkyBody, Tail, TailAxis, NightTint, MAX_SKY_BODIES, celestial_to_world, moon_phase_illuminance, phase_angle}` (`StarCatalog::earth()` added on `StarCatalog`), `Frame::{set_night, set_star_catalog, set_sky_bodies, set_night_tint}`
- **Budget readings:** ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB driver `615.78.08`, Floor/Rich 1080p, 2-pair ABBA vs `c83e1c38`, exclusive lock, loaded indicative): §2 `12:00` `composite` `+0.007 ms` matched P5 (`<= 0.02 ms`), `00:00` `composite` `+0.133 ms` Floor / `+0.131 ms` Rich (`<= 0.25 ms`, `march GPU` `8.843 / 9.581 ms <= 16.6 ms`), `ruins lake 00:00` `liquid` `+0.111 ms` (`march GPU` `10.056 ms`), `sky view` `+0.002–0.003 ms`, RADV RENOIR `Portable` `00:00` queued in `.git/svet-night-queue`; §3 VRAM `+0 B` `NightState` with `Night::None`/cave (`+16 B` `SkyUniform::airglow`), `+171,268 B` (`~0.17 MB`) active night (`9,096` BSC5 stars), `+0 B` render targets; §7 `StarCatalog::earth()` `1.218 ms`, `StarCatalog::generate()` `1.605 ms` (`< 3 ms`)
- **Tip check:** exit 0 at `a9a479f4` (`ci-cheap` 22/22, workspace `clippy --all-targets -D warnings`, `fmt --check`, `test-changed --profile quick` 1081/1081, doctests 2/2, lavapipe `gpu_night_golden` + `gpu_night` + `gpu_shader_portability` + `gpu_outdoor_golden` + `gpu_castle_golden` 23/23)
- **Outstanding `human` phases:** none

## Followups
