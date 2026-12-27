# 0187: Volumetric clouds, cirrus and Beer Shadow Map

> **Status:** done 2026-12-27 (volumetric cumulus, cirrus, cloud_sky LUT, 512^2 BSM and 3D fly-through clouds shipped; CloudStyle::Voxel retired; 0.339 ms Floor / +17.83 MiB)
> **Created:** 2026-12-24
> **Milestone:** M10: Outdoors in `docs/roadmap.md`
> **Related ADRs:** ADR-0030 (accepted), ADR-0026, ADR-0029, ADR-0031, ADR-0032, ADR-0055, ADR-0070, ADR-0086, ADR-0090, ADR-0122, ADR-0133, ADR-0136
> **Runs:** Look lane, after Plan 0190 (`PassTimer` 64 & `sun_half` retirement); ahead of Plan 0036 (Weather 1), Plan 0182 (Weather 2) and Night Sky Part 2 (Aurora)

## TL;DR

Build Clouds 1 per redrafted [ADR-0030](../../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md): seeded GPU 3D Perlin-Worley/Worley noise volumes, a quarter-res temporally reconstructed cumulus shell with height-bounded anvil towers (`1.5–9 km`) and an upper cirrus sheet (`9–11 km`), a `192 x 64` `cloud_sky` hemisphere LUT feeding `E_sky` ambient light and `liquid.wgsl` lake reflections, a `512^2` `rgba16float` Beer Shadow Map casting altitude-accurate ground/mountain shadows and `sky_aerial` crepuscular shafts (plus a clean hook for [Plan 0180](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) froxels), smooth vs voxel-stepped cumulus trialled in the owner window, partly-cloudy (`~0.45`) defaults in outdoor scenes, and live `Tab`/Inspector sliders (`+1` `--clouds` flag, `+1` `CloudQuality` row).

## Context & decision

Outdoor worlds (`outdoor`, `ruins`, `castle`) have atmosphere, water, night sky and 3D sun shadows, yet cloudless skies with no cloud shadows or crepuscular shafts, blocking [Plan 0036](../0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md), [Plan 0182](../0182-storm-fronts-forked-lightning-cave-weather-and-audio.md) and Aurora. Per [ADR-0030](../../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md), we bind all cloud resources through a dedicated `Group::Clouds` (`@group(1)`, zero `GpuWorld` layout churn, never compiled into `bake.wgsl`), bake seeded 3D noise once lazily (`0 B` when `Off`), and feed `E_sky`, `liquid.wgsl`, `sky_light.wgsl` and `sky_aerial.wgsl` from `cloud_sky` and the Beer Shadow Map.

## Architecture diagram

```mermaid
flowchart LR
  subgraph app["consumer / flythrough"]
    CFG["Clouds config\n(coverage, density, base/top,\nwind, cirrus, style, seed)"]
  end
  subgraph svet_render["svet-render (@group(1) Group::Clouds)"]
    NOISE[("3D noise bake once\n128^3 base + 32^3 detail")] --> MARCH["cloud_march +\ncloud_reconstruct\n(quarter-res 2x2)"]
    NOISE --> CSKY["cloud_sky\n(192x64 hemisphere)"]
    NOISE --> BSM["cloud_bsm\n(512^2 rgba16float\nfront, ext, opt_d, T)"]
    CSKY --> ESKY["sky_irradiance -> E_sky"]
    CSKY --> LIQ["liquid.wgsl\n(lake reflections)"]
    BSM --> LIGHT["sky_light\n(altitude-aware sun T)"]
    BSM --> AER["sky_aerial (+ 0180 hook)\n(crepuscular shafts)"]
    MARCH --> COMP["composite.wgsl\n(depth-gated blend)"]
    BSM --> FSR["fsr2/input.wgsl\n(shadow-edge reactive)"]
  end
  CFG --> MARCH
  CFG --> CSKY
  CFG --> BSM
```

## Implementation phases

### Phase 1: Walking skeleton — `Clouds` API, `CloudQuality`, 3D noise bake, cirrus and live sliders
- **Owner skill:** dev
- **What:** Add `Clouds`, `CloudStyle` (`Smooth | Voxel`), `CloudQuality` (`Off | Low | Medium | High`, `Live`), `Frame::set_clouds` (`NOT_SETTINGS`), lazy `Group::Clouds` (`@group(1)`), one-time GPU `128^3`+`32^3` noise bake (`cloud_noise.wgsl`), analytic upper cirrus (`9–11 km`) in `composite.wgsl`, `--clouds`, and live `Tab`/Inspector cloud sliders (`coverage`, `density`, `base_m`, `thickness_m`, `wind_speed`, `wind_dir`, `cirrus_coverage`, `cirrus_optical_depth`, `style`).
- **Files touched:** `crates/svet-render/src/{clouds,settings,device,lib}.rs`, `crates/svet-render/src/frame/{mod,clouds,pass_specs,pipelines,encode,settings}.rs`, `crates/svet-render/src/shaders/{clouds_common,cloud_noise,composite}.wgsl`, `crates/svet-render/tests/gpu_clouds.rs`, `apps/flythrough/src/{cli/outdoor.rs,toggles/,hud/modes/,run/frame.rs}`
- **Done when:** CPU tests (`< 1 s`) verify `CloudUniform` `bytemuck` layout (`<= 256 B`), `RenderSettings::FIELDS` / `NOT_SETTINGS` coverage, and `--clouds` plus `Tab` slider mutations via `tree`; in `gpu_clouds` (`< 7 s` on lavapipe; RTX per-phase), `CloudQuality::Off` adds `0 B` of cloud textures and changes `0` pixels vs baseline, `cloud_noise` produces non-degenerate finite texels deterministic per `seed`, and `cirrus_coverage = 0.6` brightens sunlit zenith sky streaks while leaving foreground terrain pixels bit-identical.

### Phase 2: Quarter-res temporal cumulus shell, voxel-stepped arm and `cloud_sky` LUT (exploration)
- **Owner skill:** dev
- **What:** Add `cloud_march.wgsl` and `cloud_reconstruct.wgsl` (uniform quarter-res `2x2` across `Low`/`Medium`/`High` with zero `Portable` `4x4` branch per `ADR-0136`, `1x1` inside shell or `every` test mode; `1.5–9 km` archetypes, 3-octave multi-scatter with front-lit backscatter floor and sunset clamp, plus `CloudStyle::Voxel` arm), composite blending, and `192 x 64` `cloud_sky.wgsl` feeding `E_sky` and `liquid.wgsl`.
- **Files touched:** `crates/svet-render/src/frame/{clouds,sky,liquid,timer,pass_specs,pipelines,encode}.rs`, `crates/svet-render/src/shaders/{clouds_common,cloud_march,cloud_reconstruct,cloud_sky,sky_irradiance,liquid,composite}.wgsl`, `crates/svet-render/tests/gpu_clouds.rs`
- **Done when:** Exploration phase (both `Smooth` and `Voxel` arms built behind `CloudStyle`, shown in the window notice, reading table including a `0 / 90 / 180 deg` sun-azimuth luminance sweep logged in `docs/plans/logs/0187.md` per [`volumetric-cloud-multiple-scattering.md`](../../references/volumetric-cloud-multiple-scattering.md)); in `gpu_clouds` (`< 9 s` on lavapipe; RTX per-phase), `coverage = 0.6` renders finite (`0` `NaN`/`Inf`) lit cumulus over sky misses in both `Smooth` and `Voxel` modes, deterministic across repeated frames at fixed `(seed, time)`, `cloud_sky` shifts `E_sky[+z]` under overcast (`coverage = 0.95`) relative to clear sky (`coverage = 0.0`), and a flat `LIQUID` water tile reflects cloud luminance modulation when `coverage = 0.7`.

### Phase 3: `512^2` Beer Shadow Map, altitude-aware sun shadows, crepuscular shafts and outdoor defaults
- **Owner skill:** dev
- **What:** Add `cloud_bsm.wgsl` (`512^2` `rgba16float` world-snapped `8 km` Beer Shadow Map storing front depth, extinction, optical-depth depth and total transmittance, plus previous-frame BSM), wire altitude-aware cloud transmittance into `sky_light.wgsl`, sky-scale crepuscular rays into `sky_aerial.wgsl` (and BSM helper ready for Plan 0180), shadow-edge reactive masks into `fsr2/input.wgsl`, and partly-cloudy (`~0.45`) outdoor defaults.
- **Files touched:** `crates/svet-render/src/frame/{clouds,encode,pass_specs,pipelines}.rs`, `crates/svet-render/src/shaders/{cloud_bsm,clouds_common,sky_light,sky_aerial,fsr2/input}.wgsl`, `crates/svet-render/tests/gpu_clouds.rs`, `apps/flythrough/src/{run/frame.rs,hud/stats/}`, `docs/flythrough.md`
- **Done when:** In `gpu_clouds` (`< 9 s` on lavapipe; RTX per-phase), an overhead cloud patch (`coverage = 0.85`) attenuates ground direct sun luminance while keeping shadowed ground softly lit by `E_sky` (`> 0`), a high-altitude receiver above the BSM `front_depth` receives higher sun transmittance than ground below it (altitude-accurate peak shading), `sky_aerial` under low sun (`10 deg`) shows spatial crepuscular luminance variation across cloud gaps (`max / min > 1.25`), and shifting cloud wind marks only moving shadow-edge pixels reactive in `fsr2/input.wgsl`.

### Phase 4: Owner Linux look window across smooth vs voxel cumulus, cirrus, lakes and sunset shafts
- **Owner skill:** human
- **What:** Rehearse a multi-scene sheet (`scripts/rehearse-window.mjs`) and run one live Linux window across `--source ruins --shot lake` (morning cumulus + cirrus reflected in the lake, `17:15` sunset crepuscular shafts & scatter clamp) and `--source outdoor --castle` (moving ground cloud shadows, anvil towers, live `Tab` sliders) comparing `CloudStyle::Smooth` vs `CloudStyle::Voxel` across `Floor` and `Rich`.
- **Files touched:** `docs/plans/logs/0187.md`
- **Done when:** The owner picks the default cloud style (and whether the unpicked arm stays or leaves) and confirms front-lit (`0 deg`) vs backlit (`180 deg`) cumulus brightness balance, silhouette/shading, cirrus mares'-tails, lake cloud reflections, BSM ground shadow softness, crepuscular rays, and sunset colour balance in `docs/plans/logs/0187.md`.

### Phase 5: Apply picks, 3D depth-clipped fly-through clouds, shimmer/wind fixes, lavapipe goldens and NFR readings
- **Owner skill:** dev
- **What:** Retire `CloudStyle` (`Smooth` wins), depth-clip `cloud_march`/`cloud_reconstruct` against `rec.t * voxel_size` and blend `cloud_frame_in` over `rec.found` terrain for 3D fly-through clouds, switch to exponential near-cloud steps + Nyquist detail fade, advance cloud wind independent of `day cycle`, bless lavapipe goldens, and record RTX 3080 ABBA readings in `docs/nfr*`.
- **Files touched:** `crates/svet-render/src/clouds.rs`, `crates/svet-render/src/shaders/{clouds_common,cloud_march,cloud_reconstruct,composite}.wgsl`, `crates/svet-render/tests/gpu_clouds.rs`, `apps/flythrough/src/{hud/modes/clouds.rs,run/tables.rs,run/frame.rs}`, `apps/flythrough/tests/gpu_clouds_golden.rs`, `apps/flythrough/tests/golden/`, `scripts/check-surface.mjs`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,03-memory}.md`, `docs/backlog.md`, `docs/plans/logs/0187.md`
- **Done when:** `CloudStyle` / `Voxel` is completely retired (`check-surface.mjs` updated); in `gpu_clouds` (`<= 10 s` per gate test on lavapipe; full 16-frame convergence tests marked `#[ignore = "soak"]`), (1) a camera above or inside a low cloud slab (`base_m = 200 m`) overlays/attenuates distant terrain behind the slab (`rec.found`) while leaving near foreground terrain in front of `t_start` clear, (2) flying inside `[base_m, base_m + thickness_m]` renders finite 3D cloud immersion (`0` `NaN`/`Inf`), (3) settled rest frames at `base_m = 300 m, wind_m_s = [0, 0]` hold near-zero frame-to-frame RMS shimmer, and (4) `flythrough` CPU tests verify `cloud wind > 0` advances `Clouds::time_s` when `day cycle` is `off`; all goldens pass at `0.0000 %` while `CloudQuality::Off` goldens stay byte-identical; workspace gate and `ci-cheap.mjs` (`22/22`) exit `0`; and RTX 3080 `Floor` 1080p cloud passes (`cloud_march + cloud_reconstruct + cloud_sky + cloud_bsm`) read `<= 1.10 ms` (total frame `<= 16.6 ms`, `Rich <= 16.6 ms`).

## Data shapes

```rust
// illustrative: crates/svet-render/src/clouds.rs (Z-up, metres, no wgpu types)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudQuality { Off, Low, Medium, High } // RenderSettings::clouds (ApplyClass::Live)
// Profile defaults (all use 2x2 quarter-res amortisation; zero 4x4 Portable branch per ADR-0136):
//   Portable => Low (2x2 amortised, 32 steps),
//   Floor | Performance | High => Medium (2x2 amortised, 48 steps),
//   Rich => High (2x2 amortised, 64 steps, finer detail erosion).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CloudStyle { #[default] Smooth, Voxel } // window arm; unpicked leaves at Phase 5 unless kept

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clouds {
    pub seed: u32,
    pub coverage: f32,             // 0..1 cumulus coverage (outdoor default ~0.45)
    pub density: f32,              // extinction scale (default 0.04 m^-1)
    pub base_m: f32,               // cumulus base altitude (default 1500.0 m)
    pub thickness_m: f32,          // fair-weather slab thickness (default 2500.0 m; anvils up to 9000 m)
    pub anvil_top_m: f32,          // storm-cell ceiling (default 8500.0 m; skipped when coverage low)
    pub wind_m_s: [f32; 2],        // Z-up horizontal wind (m/s)
    pub time_s: f32,               // caller-driven simulation seconds (no engine wall clock)
    pub cirrus_coverage: f32,      // 0..1 high-altitude cirrus (9-11 km, default 0.30)
    pub cirrus_optical_depth: f32, // cirrus optical thickness (default 0.35)
    pub style: CloudStyle,
}
// Frame::set_clouds(&mut self, clouds: Option<Clouds>) (RenderSettings::NOT_SETTINGS)
```

## Budgets

- **`docs/nfr.md` §3 Memory (Misc VRAM `<= 1.5 GB`, `+0 B` `svet-world` RAM/VRAM):**
  - `CloudQuality::Off` or `set_clouds(None)` (e.g. caves): **`+0 B`** (`1 x 1` placeholder textures + `256 B` uniform).
  - Active `Floor` 1080p (internal `1280 x 720`, quarter-res `640 x 360`): `128^3` mipped base (`10.67 MiB`) + `32^3` mipped detail (`0.17 MiB`) + `2 x 512^2` `Rgba16Float` BSM (`4.00 MiB`) + `192 x 64` `Rgba16Float` `cloud_sky` (`0.09 MiB`) + quarter-res colour/depth ping-pong (`2 x (1.76 + 0.88) = 5.28 MiB`) = **`~20.2 MiB`** (`~21.2 MB`, `< 1.5 %` of `1.5 GB`).
  - `Rich` 1080p / `High` 1440p: **`~20–30 MiB`**.
- **`docs/nfr.md` §2 Frame (verified at Phase 5 via 2-pair ABBA `PassTimer` timestamps on RTX 3080 Laptop `Floor`/`Rich` 1080p under `ADR-0136`):**
  - RTX 3080 `Floor` 1080p: `cloud_march` `0.35–0.60 ms` + `cloud_reconstruct` `0.08–0.15 ms` + `cloud_bsm` `0.15–0.25 ms` + `cloud_sky` `0.04–0.08 ms` = **`<= 1.10 ms`** (inside §2's `2.6 ms` headroom; total `<= 16.6 ms`).
  - RTX 3080 `Rich` 1080p: `0.9–1.6 ms` (inside `Rich` `6.0 ms` forms budget; total `<= 16.6 ms`).

## Risks & open questions

- **Sampled-texture & `PassTimer` limits (`device.rs`, `frame/timer.rs`):** Binding `Group::Clouds` (`@group(1)`) adds `2` sampled textures in `composite.wgsl` (`cloud_frame`, `cloud_sky`), `1` in `sky_light`/`sky_aerial` (`cloud_bsm`), and `1` in `liquid.wgsl` (`cloud_sky`). Bump `SAMPLED_TEXTURES_NEEDED` additively by `+2` over pre-plan `device.rs` (`<= 24` cumulative with `0173` `+1` and `0036` `+1`, `+0` storage buffers) and ensure `PassTimer` uses `64` passes (`AtomicU64`, widened in `Plan 0190`).
- **Default-on outdoor goldens:** Enabling partly-cloudy (`~0.45`) skies by default on `outdoor`, `ruins` and `castle` will shift existing outdoor sky/lake goldens; Phase 5 re-blesses them cleanly while keeping `CloudQuality::Off` (`--clouds off`) bit-identical to pre-0187 clear skies.
- **10x sun-azimuth brightness swing (front-lit grey drop & sunset blow-out):** Standard 3-octave Wrenninge/HG multi-scattering drops to `~0.21x` true brightness when front-lit (`0 deg`, sun behind camera) and overshoots to `~2.17x` looking straight into low sun (`180 deg`) ([`volumetric-cloud-multiple-scattering.md`](../../references/volumetric-cloud-multiple-scattering.md)); pair a front-lit multi-scatter backscatter floor with the forward phase peak clamp, couple `cloud_sky` into `sky_irradiance`, and check `0 / 90 / 180 deg` azimuths in Phases 2 and 4.
- **Temporal disocclusion on fast camera cuts:** Reprojection failure falls back to spatial neighbour fill inside the `2x2` block and resets history cleanly on large view jumps or `coverage`/`seed` discontinuities (`0` `NaN`/`Inf`).

## What this plan does NOT do

- **Precipitation, rain curtains, rainbows or storm-cloud lightning pockets:** Owned by [Plan 0036](../0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) (Weather 1) and [Plan 0182](../0182-storm-fronts-forked-lightning-cave-weather-and-audio.md) (Weather 2), which drive `Clouds` coverage/wind and plug into `cloud_march`/`cloud_bsm`.
- **3D marched aurora curtain shell:** Night Sky Part 2 (parked in `docs/backlog/look-and-light.md`), reuses `cloud_reconstruct` and `cloud_sky` after this plan lands.
- **Clouds 2 (local cloud-piercing mountain immersion / volumetric god-rays past `8 km`):** Future follow-up if [Plan 0166](0166-mountains-with-kilometre-relief.md) peaks pierce `base_m`.

## What this removes

- Replaces the unbuilt 2026-10-22 `ADR-0030` draft (1-channel ground-only `r32float` map and removed light-pass history assumptions) with the post-`0156`/`0180` BSM + `cloud_sky` design.
- Phase 5 removes the unpicked `CloudStyle` arm (`Voxel` or `Smooth`) unless the owner explicitly keeps both (then dated in `docs/backlog.md`).

**Knob growth:** `+1` flythrough CLI flag (`--clouds`), `+1` render settings row (`RenderSettings::clouds: CloudQuality`, `Live`), `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-25 | architect | 2, 4 | Added front-lit (`0 deg`) multi-scatter backscatter floor alongside the `180 deg` forward clamp and a `0 / 90 / 180 deg` sun-azimuth sweep (`volumetric-cloud-multiple-scattering.md`). |
| 2026-12-27 | owner | 4, 5 | Session 3 window (`live/session3.sh` Runs 1 & 2): picked `Smooth` and retired `CloudStyle::Voxel`; required depth-clipped 3D fly-through cloud compositing over `rec.found` terrain, near-concentrated step spacing + Nyquist detail-erosion fade to eliminate low-cloud shimmer, and `day cycle`-independent `cloud wind` advection in Phase 5. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `Clouds` API, `CloudQuality`, 3D noise bake, cirrus and live sliders | dev | done |
| 2: Quarter-res temporal cumulus shell, voxel-stepped arm and `cloud_sky` LUT (exploration) | dev | done |
| 3: `512^2` Beer Shadow Map, altitude-aware sun shadows, crepuscular shafts and outdoor defaults | dev | done |
| 4: Owner Linux look window across smooth vs voxel cumulus, cirrus, lakes and sunset shafts | human | done (2026-12-27, `live/session3.sh` Runs 1 & 2; `Smooth` picked, `Voxel` retired; 3D terrain depth-clip/fly-through, low-cloud shimmer & wind fixes recorded for Phase 5) |
| 5: Apply picks, 3D depth-clipped fly-through clouds, shimmer/wind fixes, lavapipe goldens and NFR readings | dev | done |

### Notes

- Phase 1: `CloudUniform::info` replaces WGSL reserved keyword `meta`; cloud noise baking is skipped when `coverage == 0 || density == 0` (cirrus-only needs `0 B` 3D noise); live `Tab`/Inspector slider labels use compact `<= 13`-char names (`cloud cover`, `cloud thick`, `cloud wind`, `cloud dir`, `cirrus cover`, `cirrus depth`) so `svet-editor`'s 256 px inspector keeps its width.
- Phase 2: `sky_irradiance.wgsl` gates `cloud_sky` coupling on `CLOUD_FLAG_CUMULUS` so cirrus-only preserves foreground terrain bit-identity while `liquid.wgsl` reflects both cumulus and cirrus; `cloud_sky` and sun optical-depth marches use single-tap nearest 3D noise at mip 1/2 while primary `Smooth` cumulus keeps trilinear base + detail erosion.
- Phase 3: `@group(1)` `Group::CloudsBsm` (`cloud_bsm` + `cloud_bsm_prev`) keeps `SAMPLED_TEXTURES_NEEDED` at `23 <= 24`; cloud multi-scatter sun gain tuned from `2.6 -> 1.15` with cloud-belly height attenuation so overcast `E_sky` respects Lambertian energy conservation and never outshines direct sun; world-metre positions derive from `params.voxel_size` (`0.05 m` Notre-Dame, `0.10 m` elsewhere).
- Phase 5: Retired `CloudStyle` / `Voxel` (`svet-render` surface `81 -> 80`); bound `hit_pos_in` to `cloud_march` and `cloud_reconstruct` for depth-clipped 3D fly-through compositing over `rec.found`/`is_liq`/`far_haze` with Beer-Lambert silhouette floor; added near-concentrated step warp, Nyquist detail-erosion LOD, continuous base-noise mip blending, and `CloudModes::elapsed_s` independent of `day cycle`; split heavy `gpu_clouds` tests so all 12 cloud gate tests run `4.12–5.57 s <= 10 s` solo on lavapipe.

### Close triggers

- **Public API changed:** `svet_render::{Clouds, CloudQuality}`, `Frame::set_clouds`, `RenderSettings::clouds`
- **Budget readings:** RTX 3080 Laptop 1080p `ruins lake 09:30` (2-pair ABBA, `perf-lock exclusive`, loaded: indicative): `Floor` clouds **`0.339 ms <= 1.10 ms`** (`gpu frame` **`10.157–10.234 ms <= 16.6 ms`**), `Rich` clouds **`0.371–0.372 ms`** (`gpu frame` **`12.393–12.397 ms <= 16.6 ms`**); lazy cloud VRAM **`+0 B`** `Off`, **`+17.83 MiB`** (`+18,694,984 B`) active `Floor`/`Rich` (`docs/nfr.md` §2/§3)
- **Tip check:** lavapipe close gate (`17/17` GPU gate, `1/1` area soak, `7/7` `test-changed --sole`, `cargo deny check`, `22/22` `ci-cheap.mjs`) exit `0` at `6abae0da4` (`4afd59c13` + `main` merge)
- **Outstanding `human` phases:** none (Phase 4 completed `2026-12-27`)

## Followups
