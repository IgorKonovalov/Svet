# 0037: Night sky 1: stars, Milky Way, moon phases and tint

> **Status:** approved, 2026-12-21
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in `docs/roadmap.md`
> **Related ADRs:** ADR-0032 (proposed), ADR-0026, ADR-0033, ADR-0055, ADR-0061, ADR-0070, ADR-0076, ADR-0086, ADR-0122
> **Runs:** Look lane, after Plan 0034 (Water 1) and ahead of Plan 0146 (video showcase)

## TL;DR

Build Night Sky Part 1 ([ADR-0032](../adrs/0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md)): a cube-binned, flux-conserving twinkling star catalogue (`9,000` stars) and procedural Milky Way band stable under FSR 2, physically phased moon disc with procedural lunar maria and earthshine, silver-blue 3D moonlight shadows reusing [ADR-0122](../adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md) (`0` extra shadow passes), airglow ambient sky in `sky_view`/`E_sky`, optional sky bodies (planets, comets, meteors) and a luminance-preserving Purkinje night tint (`~170 KiB` VRAM, `+1` CLI flag `--moon-phase`, `+0` settings rows; Aurora deferred to Part 2 after Clouds 1).

## Context & decision

Today outdoor nights show only flat moon scattering (or black on a new moon) and an untextured full white moon disc, while `Sky::key_light()` already drives [ADR-0122](../adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md)'s unified 3D shadow walk whenever the sun is down. Per [ADR-0032](../adrs/0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md), we pack the cube-binned star catalogue and up to `16` sky bodies into one `~170 KiB` `night_data` storage buffer (`STORAGE_BUFFERS_NEEDED` `13 -> 14`), feed night airglow through `sky_view.wgsl` into `E_sky`, draw stars, Milky Way, phased moon and Purkinje `NightTint` in `composite.wgsl`, and keep daylight/cave frames byte-identical.

## Architecture diagram

```mermaid
flowchart LR
  subgraph app["consumer / flythrough"]
    CLK["Clock + moon_phase\nNight + StarCatalog + NightTint"]
  end
  subgraph svet_render["svet-render"]
    UNI["NightUniform (~256 B)\nnight_data (~170 KiB:\ncells + GpuStar + GpuBody)"]
    SV["sky_view.wgsl\n+ airglow * T_atm"] --> ESKY["sky_irradiance.wgsl\nE_sky (+ liquid sky)"]
    KEY["Sky::key_light (moon)\nADR-0122 sun_visibility_3d"] --> LIT["light + temporal"]
    UNI --> COMP["composite.wgsl\nMilky Way + erf stars\n+ phased moon + bodies\n-> meter -> NightTint"]
    SV --> COMP
    LIT --> COMP
  end
  CLK --> UNI
  CLK --> SV
```

## Implementation phases

### Phase 1: Walking skeleton — `StarCatalog`, celestial frame, flux-conserving stars and FSR 2 check
- **Owner skill:** dev
- **What:** Add `night.rs` (`StarCatalog::generate`, `from_stars`, `celestial_to_world`, 64-entry blackbody table, `StarBand`, `Night`), pack cells + `16 B` `GpuStar`s into unified `night_data` (`STORAGE_BUFFERS_NEEDED` `13 -> 14`), add `erf` flux-conserving star splat, twinkle and procedural Milky Way in `night.wgsl` + `composite.wgsl`, and measure a still star through FSR 2 (`scale = 2` and `1`).
- **Files touched:** `crates/svet-render/src/night.rs`, `crates/svet-render/src/frame/{night,pass_specs,output_binds,pipelines,compose}.rs`, `crates/svet-render/src/shaders/{night,composite}.wgsl`, `crates/svet-render/src/{device,settings,lib}.rs`, `crates/svet-render/tests/gpu_night.rs`
- **Done when:** CPU unit tests in `night.rs` (`< 1 s`) pin stratified magnitude counts within `1`, `celestial_to_world` agreement with `body_direction` within `1e-5`, blackbody Rec. 709 unit luminance within `1e-3` and `StarBand` fraction; in `gpu_night` (`< 8 s` on lavapipe; RTX per-phase), a star's summed flux over `9 x 9` pixels equals `E` within `1 %` across all FSR 2 jitter phases, zenith twinkle stays bit-identical across `time_s` while `10`-deg elevation twinkles, daylight skips the loop byte-identically, `set_night(None)` reserves `+0 B`, and the FSR 2 reading (`docs/plans/logs/0037.md`) selects `star_psf_px` (`<= 10 %` flux spread over `36` frames; stop for architect amendment if missed).

### Phase 2: Phased moon with procedural maria, sky bodies and airglow in `sky_view` / `E_sky`
- **Owner skill:** dev
- **What:** Upgrade `sky.wgsl::disc_of` with `BodyLook::{Flat, Lit { earthshine }}` (Lommel-Seeliger terminator, `1e-4` new-moon clamp, procedural lunar maria) and `moon_phase_illuminance` (Allen's law); add `SkyBody` (`MAX_SKY_BODIES = 16`, `TailAxis::{AwayFromSun, Toward}`) in `night.wgsl` + `composite.wgsl`; add `Night::background` airglow in `sky_view.wgsl` so `E_sky` and water reflections receive moonless ambient night sky.
- **Files touched:** `crates/svet-render/src/{night,sky}.rs`, `crates/svet-render/src/frame/{night,sky}.rs`, `crates/svet-render/src/shaders/{sky,sky_view,night,composite}.wgsl`, `crates/svet-render/tests/gpu_night.rs`
- **Done when:** CPU tests (`< 1 s`) pin Allen's law (`0.0910` at `90` deg within `0.5 %`, `1.0` at `0` deg) and `MAX_SKY_BODIES` cap error; in `gpu_night` (`< 8 s` on lavapipe; RTX per-phase), `Lit` matches `Flat` within `1e-5` at phase `0`, splits cleanly at the quarter-moon terminator with exact `earthshine` and finite new-moon texels (`0` `NaN`/`Inf`), hides stars behind the moon, points a comet tail `AwayFromSun`, and feeds `Night::background` through `sky_view` into `E_sky(+z)` so a moonless open floor reads non-zero ambient skylight while a closed box reads `0`.

### Phase 3: Purkinje `NightTint`, testbed `--moon-phase` and night showcase wiring
- **Owner skill:** dev
- **What:** Implement luminance-preserving `NightTint` (`Frame::set_night_tint`, `NOT_SETTINGS`) in `composite.wgsl` after `meter_of` and before tone mapping; wire default outdoor night sky (stars, Milky Way, phased moon with silver-blue moonlight + airglow, Purkinje tint) and `--moon-phase DEG` + menu entries (`moon phase`, `sky bodies`) into `apps/flythrough`, showing active mode notices on change.
- **Files touched:** `crates/svet-render/src/{night,settings,lib}.rs`, `crates/svet-render/src/shaders/composite.wgsl`, `crates/svet-render/tests/gpu_night.rs`, `apps/flythrough/src/{night.rs,daylight.rs,cli/outdoor.rs,toggles.rs,hud/,run/tables.rs}`, `docs/flythrough.md`
- **Done when:** CPU tests (`< 1 s`) parse/refuse `--moon-phase` (`0..360`) and verify the menu notice words; in `gpu_night` (`< 9 s` on lavapipe; RTX per-phase), `NightTint` matches the `log10(Y)` smoothstep table within `1e-4`, preserves pixel luminance `Y` within `1e-5` relative, leaves settled `AutoExposure` bit-identical, leaves warm torch-lit walls (`Y > none_above`) untouched while cooling moonlit stone (`Y < none_above`), and keeps dim-wall frame-to-frame chromatic delta `<= 1.25x` tint-off under FSR 2 (logged in `docs/plans/logs/0037.md`).

### Phase 4: Owner night look window across `ruins`, `castle` and `outdoor`
- **Owner skill:** human
- **What:** Rehearse a night sheet (`scripts/rehearse-window.mjs`) and run one live Linux window at `--time 00:00` and `--time 20:30` across `--source ruins --shot lake` (stars + moon reflected on water), `--source outdoor --castle` (moonlight shadows vs warm nave interior) and `--source outdoor` (Milky Way + moon phases `0/90/180` + comet preset) on `Floor`, `Rich` and `Portable`.
- **Files touched:** `docs/plans/logs/0037.md`
- **Done when:** The owner confirms star density/brightness, Milky Way subtlety, zero FSR 2 star crawl/shimmer in flight, moon phase/maria look, silver-blue moonlight readability vs warm indoor lanterns, Purkinje tint strength, and testbed defaults ahead of `Plan 0146`.

### Phase 5: Tuning, lavapipe goldens, NFR §2/§3 readings and doc updates
- **Owner skill:** dev
- **What:** Apply any Phase 4 tuning, bless `gpu_night` and `apps/flythrough/tests/gpu_night_golden.rs` goldens (`night_stars`, `night_moon_quarter`, `dusk_comet`) on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe, record 2-pair RTX 3080 (`Floor`, `Rich`) and RADV RENOIR (`Portable`) ABBA timings at `00:00` and `12:00` plus VRAM in `docs/nfr.md` / `docs/nfr/02-frame-budget.md` / `03-memory.md`, and flag stale README stills.
- **Files touched:** `crates/svet-render/tests/gpu_night.rs`, `apps/flythrough/tests/gpu_night_golden.rs`, `apps/flythrough/tests/goldens/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/backlog.md`, `docs/plans/logs/0037.md`
- **Done when:** Every gate test passes `<= 10 s` on lavapipe (heavier 72-frame FSR 2 spread check marked `#[ignore = "soak"]`) and all night goldens pass at `0.0000 %` while existing day/cave goldens remain byte-identical; workspace gate and `ci-cheap.mjs` (`22/22`) exit `0`; RTX 3080 `Floor` `12:00` composite delta is within noise (`<= 0.02 ms`) and `00:00` delta is `<= 0.25 ms` (total `<= 16.6 ms`); and RADV RENOIR `Portable` holds settled `00:00` wall p50 `<= 33.3 ms`.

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
// Unified GPU buffer `night_data: array<u32>` (~170 KiB):
//   6 * 32 * 32 + 1 cell offsets (24.6 KiB) + 9000 * 16 B GpuStar (144 KiB) + 16 * 64 B GpuBody (1 KiB)
// Frame::set_night(Option<Night>), set_star_catalog(Option<&StarCatalog>),
//        set_sky_bodies(&[SkyBody]) -> Result<(), SkyBodiesFull>, set_night_tint(Option<NightTint>)
```

## Budgets

- **`docs/nfr.md` §3 Memory (Misc VRAM `<= 1.5 GB`):** `night_data` (`169.6 KiB` at default `9,000` stars) + `NightUniform` (`256 B`) = **`~0.17 MB`** (lazily allocated on first `set_night(Some(..))`; **`+0 B`** with `Night::None` or on cave worlds; **`+0 B`** render targets).
- **`docs/nfr.md` §2 Frame (estimates on all-sky `00:00` view; verified via 2-pair ABBA `PassTimer` timestamps on RTX 3080 Laptop `Floor`/`Rich` 1080p and one RADV RENOIR `Portable` 720p batch):**
  - Daylight (`12:00`): `<= 0.02 ms` delta (single uniform branch skips star/Milky Way loop).
  - RTX 3080 `Floor` / `Rich` `00:00`: `composite` `+0.10–0.20 ms` (cap `<= 0.25 ms`, stays inside §2's `3.0 ms` Post line and `16.6 ms` frame); `sky_view` `+0.01 ms`; `light` `+0.00 ms` (reuses `ADR-0122` `sun_visibility_3d`).
  - RADV RENOIR `Portable` `00:00` (`640 x 360` internal): `composite` `+0.4–0.9 ms`, holding settled wall p50 `<= 33.3 ms`.
- **`docs/nfr.md` §7 Startup:** CPU generation and cube-binning of `9,000` stars `< 3 ms`.

## Risks & open questions

- **FSR 2 `RenderScale::Two` star ringing or crawl:** At `960 x 540` internal with `sharpness = 0.5`, too-small `star_psf_px` flickers across jitter phases while too-large sigma blurs stars into `3 px` blobs. Phase 1 measures `star_psf_px` in `{0.45, 0.60, 0.80, 1.0}` directly under FSR 2 (`scale = 2` and `1`) before Phase 2; fallback is marking bright stars lightly reactive or moving star splat to post-upscale `fsr2/tone.wgsl`.
- **Night brightness vs warm indoor lanterns:** Physical full-moon illuminance (`1/400,000` of sun) reads near-black under `AutoExposure::max = 16.0`; the testbed uses a brighter artistic moonlight scale (`~0.08–0.12` frame units, judged in Phase 4) while keeping `Body::moon` physical in `svet-render` and preserving `AutoExposure` untouched.
- **Storage-buffer limit (`device.rs`):** Binding unified `night_data` in `composite.wgsl` lifts `STORAGE_BUFFERS_NEEDED` from `13` to `14` (within Vulkan 1.2's `16`, Metal's `31` and DX12's `64` minimums; `device.rs` unit tests updated in Phase 1).

## What this plan does NOT do

- **Night Sky Part 2 (Aurora):** The 3D marched aurora curtain shell (`90–320 km`), quarter-res temporal history buffers and `night_light` hemisphere map are deferred to Night Sky Part 2 after Clouds 1 (`ADR-0030`, tracked in `docs/backlog/look-and-light.md`).
- **Painted skybox cube maps or body texture arrays:** Replaced in Part 1 by zero-VRAM procedural Milky Way and procedural lunar maria; optional `set_sky_texture` stays out of Part 1 unless a consumer requests it.
- **Stars reflected individually in calm water:** Water reflects `sky_view` (including airglow) plus the spread moon glint via `Plan 0034`; reflected star catalogues remain a future followup.
- **Dynamic exposure key changes (`Krawczyk et al.`), eclipses or planet ephemerides:** Consumer computes body directions; `AutoExposure` stays unchanged.

## What this removes

- Removes `apps/flythrough/src/daylight.rs`'s hardcoded full-moon-only opposite-sun assumption and replaces `sky.wgsl::disc_of`'s flat untextured moon circle with `BodyLook`-driven phased shading (keeping `Flat` available for tests).

**Knob growth:** `+1` flythrough CLI flag (`--moon-phase`), `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-21 | architect | all | Redrafted Night Sky Part 1 against post-0155/0156/0170 tree (`ADR-0070`, `ADR-0086`, `ADR-0122`): 5-phase 2-day lane, `~170 KiB` unified `night_data` buffer, procedural Milky Way + lunar maria, airglow in `sky_view`/`E_sky`, `+1` CLI flag (`--moon-phase`); deferred Aurora to Part 2 after Clouds 1. |
| 2026-12-21 | owner | 3 | Approved Plan 0037: kept `AutoExposure::max = 16.0` unchanged with artistic testbed full-moon illuminance + airglow + Purkinje `NightTint`, and kept `+1` CLI flag (`--moon-phase DEG`) only. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `StarCatalog`, celestial frame, flux-conserving stars and FSR 2 check | dev | not started |
| 2: Phased moon with procedural maria, sky bodies and airglow in `sky_view` / `E_sky` | dev | not started |
| 3: Purkinje `NightTint`, testbed `--moon-phase` and night showcase wiring | dev | not started |
| 4: Owner night look window across `ruins`, `castle` and `outdoor` | human | not started |
| 5: Tuning, lavapipe goldens, NFR §2/§3 readings and doc updates | dev | not started |

### Notes

### Close triggers

- **Public API changed:** `svet_render::{Night, StarParams, StarCatalog, Star, StarBand, BodyLook, SkyBody, Tail, TailAxis, NightTint, MAX_SKY_BODIES, celestial_to_world, moon_phase_illuminance, phase_angle}`, `Frame::{set_night, set_star_catalog, set_sky_bodies, set_night_tint}`
- **Budget readings:** `docs/nfr.md` §2 (`composite`, `sky_view`, `light`, frame wall p50 at `00:00` and `12:00`), §3 (`night_data` VRAM) and §7 (star catalogue build ms) on RTX 3080 Laptop and RADV RENOIR
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 4

## Followups
