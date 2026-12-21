# 0034: Water 1: ruins lake, 4-corner tints, waves, reflection and refraction

> **Status:** in-progress, 2026-12-21
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in `docs/roadmap.md`
> **Related ADRs:** ADR-0029 (proposed), ADR-0046, ADR-0047, ADR-0055, ADR-0070, ADR-0076, ADR-0090, ADR-0095, ADR-0113, ADR-0121, ADR-0122, ADR-0125, ADR-0131
> **Runs:** Look lane, ahead of Plan 0037 (Stars & Moon) and Plan 0146 (video showcase)

## TL;DR

Build Water 1 ([ADR-0029](../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)): a `MaterialFlags::LIQUID` class with metric Beer-Lambert depth absorption, analytic Gerstner wave normals, exact Fresnel reflections (`Sky` on `Portable`, coarse world `Trace` on `Floor`, full `Trace` on `Rich`, overridable via `--water-reflection sky|trace|off`), Snell refraction, underwater fog and Snell's window, far-field lake shading, and `4`-corner bilinear chunk water tints (`WorldSource::water_tint`) so `apps/ruins` canyon lakes (and `5 cm` `apps/notre-dame` Seine channels) render clear turquoise shallows, reflective wave surfaces and deep canyon reflections with `+1` flag and `+1` settings row.

## Context & decision

Today `apps/ruins` lakes use `MaterialFlags::TRANSLUCENT` glass filtering, which saturates after four voxels with no refraction, waves or reflection, and vanishes into dry sand in [ADR-0095](../adrs/0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md) far-field overlooks. Per [ADR-0029](../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md), we pack six metric `LiquidOptics` floats into the existing `16`-float [ADR-0125](../adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md) GPU material row (`+0 B` slab growth), reclaim `composite.wgsl`'s dead duplicate `light_pos_in`/`light_info_in` bindings (`5`, `6`) for `liquid_add`/`liquid_mul` (`SAMPLED_TEXTURES_NEEDED` stays `20`), and keep all liquid targets lazy so dry worlds pay `+0 B` and `0.00 ms`.

## Architecture diagram

```mermaid
flowchart LR
  subgraph svet_world["svet-world"]
    MAT["MaterialFlags::LIQUID\nLiquidOptics (metric)"]
    TINT["WorldSource::water_tint\n(4-corner XY RGBA8)"]
  end
  subgraph svet_render["svet-render"]
    HIT["hit.wgsl + far_mesh\nwave normal, Snell bend,\nliquid_span, far lake"] --> REC[(liquid_rec\nRgba32Uint)]
    HIT --> HBUF[(hit_pos / hit_info\nHIT_REFRACTED | UNDER_LIQUID)]
    HBUF --> LIGHT["light + temporal + atrous\nunder-liquid shadow depth,\napparent-point reproject"]
    REC --> LIQ["liquid.wgsl\nFresnel reflection, glint,\nBeer-Lambert, 4-corner tint"]
    TINT --> LIQ
    LIGHT --> LIQ
    LIQ --> COMP["composite.wgsl\nreclaimed bindings 5 & 6"]
    REC --> FSR["fsr2/input.wgsl\nsurface motion + reactive"]
  end
  MAT --> HIT
  MAT --> LIQ
```

## Implementation phases

### Phase 1: Walking skeleton — `LIQUID` class, Snell refraction, Beer-Lambert depth and `liquid.wgsl`
- **Owner skill:** dev
- **What:** Add `MaterialFlags::LIQUID` (`Self(4)`), metric `LiquidOptics`, `.materials` keywords and conditional `LogFile` encoding; pack optics into existing `materials[m * 4 + 2..4]` lanes (`+0 B`, preserving `[2].x` for Plan 0173); wire `hit.wgsl` surface detection, Snell refraction and `liquid_span`, `liquid.wgsl` Fresnel sky reflection + Beer-Lambert absorption + in-scatter, and `composite.wgsl` bindings `5`/`6` on `apps/ruins` `water`.
- **Files touched:** `crates/svet-world/src/material.rs`, `crates/svet-assets/src/materials.rs`, `crates/svet-render/src/gpu_world/{format,stage}.rs`, `crates/svet-render/src/frame/{targets,pass_specs,marcher,encode,output_binds,liquid}.rs`, `crates/svet-render/src/shaders/{common,hitrec,walk,hit,liquid,composite}.wgsl`, `crates/svet-render/src/settings.rs`, `crates/svet-render/tests/gpu_liquid.rs`, `apps/ruins/assets/materials.txt`
- **Done when:** CPU unit tests (`< 1 s`) verify `Material::liquid` sets `TRANSLUCENT | LIQUID`, `LogFile` round-trips liquid rows while leaving non-liquid bytes identical, and `MATERIAL_FLOATS == 16`; in `gpu_liquid` (`< 7 s` on lavapipe; RTX per-phase), a flat `ior = 1.333` pond matches exact dielectric Fresnel at `0`, `45`, `60` and `80` deg within `1e-3`, refracts a `45`-deg ray onto a `2 m` floor within `0.01` voxel of Snell's offset identically at `0.10 m` and `0.05 m` `voxel_size`, absorbs `1 m` of water (`absorption_m = [0.45, 0.06, 0.02]`) within `1e-3` of `(1 - F) * exp(-sigma_a)`, and keeps dry worlds at `+0 B` `frame_bytes` and byte-identical goldens.

### Phase 2: Metric Gerstner waves, 4-corner chunk water tints and far-field lake meshing
- **Owner skill:** dev
- **What:** Add `LiquidParams` (`Frame::set_liquid`, `NOT_SETTINGS`) with eight footprint-faded metric Gerstner waves driven by the app clock, `WorldSource::water_tint` (`4`-corner XY `[[u8; 4]; 4]` uploaded into a wrapped `16 B`/column buffer and bilinearly sampled in `liquid.wgsl`), `RuinsSource::water_tint` grading shallow turquoise to deep teal, and `far_mesh.rs` + `hit.wgsl` far-field `LIQUID` lake shading.
- **Files touched:** `crates/svet-world/src/source.rs`, `crates/svet-render/src/gpu_world/{mod,window,far/mod}.rs`, `crates/svet-render/src/far_mesh.rs`, `crates/svet-render/src/frame/liquid.rs`, `crates/svet-render/src/shaders/{hit,liquid}.wgsl`, `crates/svet-render/tests/gpu_liquid.rs`, `apps/ruins/src/{lib,canyon}.rs`, `apps/flythrough/src/run/tables.rs`
- **Done when:** CPU tests (`< 1 s`) verify `LiquidParams::wind_waves` clamps `sum(Q k A) <= 1.0`, `RuinsSource::water_tint` agrees across shared chunk corners with deterministic `u8` values, and `far_mesh` emits `+z` water quads while clip shadow occupancy keeps `TRANSLUCENT` clear; in `gpu_liquid` (`< 8 s` on lavapipe; RTX per-phase), a single metric wave tilts the `+z` normal by its exact analytic slope and fades to `(0, 0, 1)` past `4`-pixel footprints, `4`-corner tints interpolate seamlessly across chunk borders, and a far-field level-1 lake reflects the sky instead of showing dry sand.

### Phase 3: Profile world reflections, sun glint, underwater fog and FSR 2 history stability
- **Owner skill:** dev
- **What:** Trace world reflection rays in `liquid.wgsl` (`Portable`: `Sky` + spread glint; `Floor`: coarse-escalated near/far walk + `bake::Store`/`sky_e` + key; `Rich`: full near/far walk + exact key shadow), add `RenderSettings::water_reflection` (`Off | Sky | CoarseTrace | FullTrace`) and `--water-reflection sky|trace|off` + HUD menu toggle in `apps/flythrough`, add submerged-camera start, Snell's window, total internal reflection and under-liquid shadow-ray absorption (`sky_light.wgsl`, `light.wgsl`), plus apparent-point reprojection (`temporal.wgsl`) and surface-point motion + reactive mask (`fsr2/input.wgsl`).
- **Files touched:** `crates/svet-render/src/shaders/{walk,hit,liquid,light,sky_light,temporal,fsr2/input}.wgsl`, `crates/svet-render/src/frame/{liquid,encode}.rs`, `crates/svet-render/src/settings.rs`, `crates/svet-render/src/fsr2/prepare.rs`, `crates/svet-render/tests/gpu_liquid.rs`, `apps/flythrough/src/{cli/ruins.rs,toggles.rs,hud/,run/tables.rs}`, `docs/flythrough.md`
- **Done when:** In `gpu_liquid` (`< 9 s` on lavapipe; RTX per-phase), `Trace` reflects an off-screen emissive wall behind the camera within `1e-3` of `F * E` while `Sky` reads `0`, a submerged camera sees sky inside the `48.6`-deg critical angle and total internal reflection beyond it, a shadow ray through `1 m` of water dims a floor by `exp(-sigma_a * L_m)` within `1 %` while `bake::Store` stays byte-unchanged, and under FSR 2 (`scale = 2`) a still camera over frozen waves records `0` surface motion and frame-to-frame delta `<= 1.5x` dry shore (with moving-wave sparkle and RTX/RENOIR timings logged in `docs/plans/logs/0034.md`).

### Phase 4: Owner look window on ruins lake, overlook and underwater dive
- **Owner skill:** human
- **What:** Rehearse a sheet (`scripts/rehearse-window.mjs`) and run a live Linux window on `--source ruins` (`--shot lake`, `--shot overlook`, diving underwater, digging shoreline/lakebed, noon and `--time 17:15` low sun) cycling `F4` across `Floor`, `Rich` and `Portable`.
- **Files touched:** `docs/plans/logs/0034.md`
- **Done when:** The owner confirms wave scale/smoothness, reflection stability under FSR 2, seamless `4`-corner shallow-to-deep turquoise lake grading from close-up out across `switch_t[0]` to `overlook`, smooth lag-free (`<= 16.6 ms`) noise-free underwater Snell's window and TIR when looking up, hydrostatic water refill when digging beside or under the lake, and `Floor` `CoarseTrace` reflection choice.

### Phase 5: Window fixes (underwater TIR/perf, far-lake bed transmission, hydrostatic dig-flood), goldens and NFR readings
- **Owner skill:** dev
- **What:** Fix all three Phase 4 window findings: (1) early submerged detection + bounded liquid shadow walks + deterministic `liquid_trace_world` TIR shading & submerged FSR 2 reactive mask (`<= 16.6 ms` underwater looking up, `0` TIR stipple); (2) clip-level `-z` bed-depth & albedo probe + far `water_tints` coverage for `LIQ_FAR_WATER` so far lakes match close-up turquoise shallows; (3) `World::raycast` passing through `LIQUID`, `Mode::Fill` displacing `LIQUID`, `support` ignoring `LIQUID`, and bounded deterministic hydrostatic `Mode::Carve` dig-flooding (`crates/svet-world`); then re-rehearse for owner re-check, bless lavapipe goldens, and record RTX/RENOIR NFR §2/§3 readings.
- **Files touched:** `crates/svet-world/src/{edit,raycast,support,material}.rs`, `crates/svet-world/tests/cpu/edits.rs`, `crates/svet-render/src/shaders/{walk,hit,liquid,sky_light,fsr2/input}.wgsl`, `crates/svet-render/src/gpu_world/{window,far/mod}.rs`, `crates/svet-render/tests/gpu_liquid.rs`, `apps/flythrough/tests/gpu_ruins_golden.rs`, `apps/flythrough/tests/goldens/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/backlog.md`, `docs/plans/logs/0034.md`
- **Done when:** CPU tests (`< 1 s`) verify `World::raycast` hits solid beds through `LIQUID`, `Mode::Carve` in open water changes `0` voxels, shoreline/underwater `Mode::Carve` floods connected resident air at `z <= neighbor_liquid_z` deterministically (capped at `MAX_HYDROSTATIC_FLOOD`) while dry worlds stay bit-identical; in `gpu_liquid` (`<= 10 s` on lavapipe), far-field shallow `1 m` water over sand matches near-field RGB within `0.06` linear (`B > G > 1.8 * R`) and underwater TIR has zero 1-spp variance across wave frames; RTX 3080 `Floor` 1080p `ruins --shot lake` holds `<= 16.6 ms` both above water and submerged looking up; and after owner re-check pass, workspace gate and `ci-cheap.mjs` (`22/22`) exit `0`.

## Data shapes

```rust
// illustrative: crates/svet-world/src/material.rs & source.rs (zero gameplay nouns)
impl MaterialFlags { pub const LIQUID: Self = Self(4); } // paired with TRANSLUCENT

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidOptics {
    pub absorption_m: [f32; 3], // Beer-Lambert extinction per metre (m^-1)
    pub scattering_m: f32,      // isotropic in-scatter per metre (tinted by albedo * water_tint)
    pub ior: f32,               // index of refraction relative to air (water: 1.333)
    pub wave_scale: f32,        // multiplier on LiquidParams wave amplitude (0 = mirror-still)
}
// Packed into existing MATERIAL_FLOATS = 16 GPU row:
//   [2].y = ior, [2].w = wave_scale, [3].xyz = absorption_m, [3].w = scattering_m
//   ([2].x stays 0.0 for Plan 0173 metallic; [2].z stays opacity).

// WorldSource default method (pure integer function of chunk XY, untouched by edits):
//   fn water_tint(&self, _chunk_xy: [i32; 2]) -> [[u8; 4]; 4] { [[255; 4]; 4] }

// illustrative: crates/svet-render/src/liquid.rs (per-frame input, NOT_SETTINGS)
pub struct Wave { pub dir: [f32; 2], pub wavelength_m: f32, pub amplitude_m: f32, pub steepness: f32 }
pub struct LiquidParams { pub time_s: f32, pub gravity_m_s2: f32, pub waves: [Wave; 8] }
// Frame::set_liquid(&mut self, params: &LiquidParams)
```

Profile reflection defaults (`RenderSettings::water_reflection`, overridable via `--water-reflection sky|trace|off` and HUD menu): `Portable => Sky`, `Floor | Performance | High => CoarseTrace`, `Rich => FullTrace` (`trace` on CLI picks the profile's traced tier, `CoarseTrace` on `Floor` and `FullTrace` on `Rich`).

## Budgets

- **`docs/nfr.md` §3 Memory (Misc VRAM `<= 1.5 GB`):** Three internal-res targets (`liquid_rec` `Rgba32Uint` `16 B` + `liquid_add` `Rgba16Float` `8 B` + `liquid_mul` `Rgba16Float` `8 B` = `32 B/px`), lazily allocated only when the world holds a `LIQUID` row, plus wrapped `water_tints` (`16 B`/window column):
  - Dry worlds (`cave`, `castle`, `outdoor`): **`+0 B`**.
  - `Portable` (`640 x 360` internal): **`+7.37 MB`** + `~22 KiB` tints.
  - `Floor` / `Rich` (`960 x 540` internal): **`+16.59 MB`** + `41.6 KiB` tints (`502.95 -> 519.6 MB`, `34.6 %` of `1.5 GB`).
  - `High` (`1920 x 1080` internal): **`+66.36 MB`** + `41.6 KiB` tints.
  - `GpuWorld` material slab: **`+0 B`** (`256 KiB` unchanged).
- **`docs/nfr.md` §2 Frame (estimates on `ruins --shot lake` ~35 % lake screen share; verified via 2-pair ABBA `PassTimer` timestamps on RTX 3080 Laptop `Floor`/`Rich` 1080p and one RADV RENOIR `Portable` 720p batch):**
  - RTX 3080 `Floor` 1080p: `hit` `+0.20–0.40 ms` (stays `<= 3.0 ms`), `liquid` (`CoarseTrace`) `0.45–0.85 ms`, total GPU `~10.5–11.0 ms` (`<= 16.6 ms`).
  - RTX 3080 `Rich` 1080p: `liquid` (`FullTrace`) `0.75–1.30 ms` (inside `Rich` `6.0 ms` forms line), total GPU `<= 16.6 ms`.
  - RADV RENOIR `Portable` 720p: `hit` `+0.6–1.1 ms`, `liquid` (`Sky`) `0.15–0.35 ms`, settled wall p50 `~28.0–28.6 ms` (`<= 33.3 ms`).

## Risks & open questions

- **`Floor` `CoarseTrace` cost on RTX / baseline projection:** If Phase 3 reads `liquid` over `1.0 ms` on RTX `Floor` (implying `> 2.5 ms` on GTX 1660 floor), `Floor` steps down to `Sky` reflection (keeping `Trace` as `Rich`'s signature form per ADR-0090) and Phase 4 confirms by eye.
- **FSR 2 wave/glint shimmer at `RenderScale::Two`:** Footprint-faded Gerstner waves (`smoothstep(2f, 4f, wavelength)`) and energy-conserving `Spread` sun glint prevent 1-pixel specular sparkle; Phase 3 measures moving-wave frame-to-frame delta under FSR 2 before Phase 4's window.
- **Binding limits (`device.rs`):** Reclaiming `composite.wgsl` bindings `5` and `6` (`light_pos_in`/`light_info_in`, dead duplicates since ADR-0113) keeps `SAMPLED_TEXTURES_NEEDED == 20`, `temporal.wgsl` reaches `20 <= 20`, and `liquid.wgsl` uses `15 <= 20` sampled textures and `13 <= 13` storage buffers — zero adapter-limit raises.
- **`HIT_ENTITY` bit separation:** `HIT_REFRACTED` (bit `9`) and `HIT_UNDER_LIQUID` (bit `10`) in `hit_info.w` apply only when `HIT_ENTITY == 0`, preserving Plan 0172's entity bit layout; `liquid_rec` carries full 32-bit flags for every pixel.

## What this plan does NOT do

- **Water 2 (flow, waterfalls and animated cellular fluids):** Flow-aligned surface vectors, sloped rivers, vertical waterfall risers, shoreline foam, interactive ripple rings (`Ring; 32`) and [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) multi-tick cellular fluid flow and buoyancy are deferred to Water 2 (`docs/backlog/look-and-light.md`); Water 1 includes bounded single-op hydrostatic dig-flooding at adjacent liquid levels.
- **Opaque emissive lava pools and `Uniform` emitter extraction:** Tracked separately in `docs/backlog/look-and-light.md`.
- **Underwater caustics, baked-store liquid absorption, swimming physics or underwater audio filtering:** Deferred to later plans; liquid voxels remain solid to `svet-sim` collision here.

## What this removes

- Removes `composite.wgsl`'s dead duplicate `light_pos_in` (binding `5`) and `light_info_in` (binding `6`) texture bindings left over from pre-ADR-0113 half-res lighting, and replaces `apps/ruins`'s placeholder `TRANSLUCENT`-only glass `water` row with a real `LIQUID` row.

**Knob growth:** `+1` flag (`--water-reflection`), `+1` render settings row (`water_reflection`), `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-21 | architect | all | Redrafted Water 1 against post-0155/0156/0170 tree (`ADR-0121`, `ADR-0122`, `ADR-0125`, `ADR-0095`, `ADR-0131`): 5-phase 2-day lane, `MATERIAL_FLOATS = 16` zero-growth packing, 4-corner chunk tints, far-field lake meshing, `+0` knobs; deferred ripples, lava and flow to Water 2/backlog. |
| 2026-12-21 | owner | 3 | Approved Plan 0034: kept `CoarseTrace` on `Floor` (`Sky` on `Portable`, `FullTrace` on `Rich`), and added `+1` `RenderSettings::water_reflection` row + `--water-reflection sky|trace|off` flag/menu toggle for live A/B comparison. |
| 2026-12-21 | owner | 4–5 | Window 1 passed surface look/reflections and raised 3 fixes for Phase 5 + re-check: (1) fix `95.4 ms` GPU lag & 1-spp TIR noise when looking up underwater; (2) match far-field `LIQ_FAR_WATER` shallow-to-deep bed transmission & tint to near-field turquoise grading; (3) add bounded deterministic hydrostatic `Mode::Carve` dig-flooding and liquid-transparent `World::raycast`. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `LIQUID` class, Snell refraction, Beer-Lambert depth and `liquid.wgsl` | dev | done |
| 2: Metric Gerstner waves, 4-corner chunk water tints and far-field lake meshing | dev | done |
| 3: Profile world reflections, sun glint, underwater fog and FSR 2 history stability | dev | done |
| 4: Owner look window on ruins lake, overlook and underwater dive | human | done |
| 5: Window fixes, lavapipe goldens, NFR §2/§3 readings and doc updates | dev | done |

### Notes

- Phase 1 (`99b4ab63`): touched additional mechanical wiring files outside the short Phase 1 list — `crates/svet-world/src/lib.rs`, `crates/svet-world/tests/cpu/edits.rs`, `crates/svet-assets/tests/cpu/materials.rs`, `crates/svet-render/src/gpu_world/{mod,slot}.rs`, `crates/svet-render/src/frame/{compose,encode_binds,mod,readings,settings,settings/sky_light,upscale}.rs`, `crates/svet-render/src/layout_tests.rs`, `apps/flythrough/src/profiler/names.rs` (`gpu:liquid` scope), and `scripts/check-surface.mjs` (`LiquidOptics` pin). Refactored `hit.wgsl` `main()` into a single 2-pass loop with `!COUNT_STEPS` dead-code elimination to prevent NVIDIA Vulkan pipeline-compile blowup in `hit counting`.
- Phase 2: touched additional mechanical wiring files outside the short Phase 2 list — `crates/svet-world/src/{decorate/mod,plant,store,stream/mod}.rs` (`water_tint` wrapper forwarding and `World`/`Streamer` propagation), `crates/svet-render/src/{lib,settings,layout_tests}.rs`, `crates/svet-render/src/frame/{mod,marcher,pass_specs,encode_binds}.rs`, `crates/svet-render/src/gpu_world/{image,slot,far/readings}.rs`, `crates/svet-render/src/shaders/far_field.wgsl`, `apps/ruins/src/vegetation.rs`, `apps/flythrough/src/daylight.rs` (`Clock::elapsed_s`), and `scripts/check-surface.mjs` (`LiquidParams`, `Wave` pins). Stored wrapped `16 B`/column near-window water tints in an `Rgba32Uint` texture (`W_x x W_y`, `1` sampled texture -> `15 <= 20` sampled textures in `liquid.wgsl`, preserving storage buffer slot `13/13` for Phase 3 `bake::Store`).
- Phase 3: touched additional mechanical wiring files outside the short Phase 3 list — `crates/svet-render/src/frame/{apply,compose,encode,encode_binds,mod,pass_specs,settings/sky_light,state}.rs`, `crates/svet-render/src/settings/{fields,picks,tests}.rs`, `crates/svet-render/src/fsr2/pipelines.rs`, `crates/svet-render/src/test_support.rs`, `crates/svet-render/src/shaders/{shade,walk}.wgsl`, and `apps/flythrough/src/{cli/{color,mod,outdoor,parse,settings,tests/outdoor},hud/modes,run/{frame_prepare,hud_live_tests,profile},toggles}.rs`. Collapsed `liquid.wgsl`'s reflection trace and `FullTrace` exact key shadow into a single 2-pass loop (matching `hit.wgsl`) to keep NVIDIA pipeline builds fast, and hoisted `fsr2/input.wgsl`'s `edits` box loop into uniform control flow to avoid a Mesa llvmpipe JIT NULL-descriptor crash on shoreline workgroups.

- Phase 4 re-check fixes: (1) early submerged exit in `hit.wgsl`, deterministic TIR/Snell internal reflection shading with underwater downwelling normal smoothing in `liquid.wgsl`, `LIQUID_ONLY_BIT` skipping stained-glass shadow walks in `walk.wgsl`/`sky_light.wgsl`/`light.wgsl`, and submerged reactive mask in `fsr2/input.wgsl` (underwater looking up `45 deg` on RTX 1080p `Floor`: `95.4 -> 9.07 ms` p50); (2) downward `-z` clip-level bed probe + lazy `level_materials` `R16Uint` tiles (`+0 B` dry worlds) + `256 x 256` centered `water_tints` (`1.0 MiB` on far-field liquid worlds) with 64-entry TLS `LAKE_CACHE` in `ruins`; (3) `MaterialTable::has_liquid`, liquid-transparent `World::raycast`, solid `Mode::Fill` water displacement, non-supporting water in `support.rs`/`collapse/`, and bounded deterministic `Mode::Carve` hydrostatic flooding (`crates/svet-world/src/flood.rs`, `MAX_HYDROSTATIC_FLOOD = 32_768`, `check-surface.mjs` pin).
- Phase 5: merged `main` (`89749f81`, `c168c63d`), integrating `ClipSheet` + `LevelColumnCache` coalescing with lazy `level_materials` and Plan 0161 parent-hold + Plan 0176 metric glass into `hit.wgsl`; added `SUBMERGED_LIQUID_REACTIVE = 0.85` in `fsr2/input.wgsl` (verified in `gpu_liquid`); added `"hlsl-out"` to `naga` in `Cargo.toml` for `macos-latest` `--workspace` `examples/pipeline_times.rs`; blessed the existing `apps/flythrough/tests/gpu_ruins.rs` + `apps/flythrough/tests/golden/ruins_lake.png` (vs shorthand `gpu_ruins_golden.rs`/`goldens/` in the Phase 5 list) with `LiquidParams::wind_waves(0.0, [0.866, 0.5], 3.5)` (`SSIM 1.0000`, `0.0000 %` diff on re-run); reused `Frame::resize(16, 16)` in `submerged_camera` (`13.1 -> 7.255 s` on lavapipe); updated `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md` and `docs/development.md` (with RADV RENOIR `Portable` 720p queued in `.git/svet-night-queue`).

### Close triggers

- **Public API changed:** `svet_world::{MaterialFlags::LIQUID, LiquidOptics, MAX_HYDROSTATIC_FLOOD, MaterialTable::has_liquid, WorldSource::water_tint}`, `svet_assets` `.materials` liquid keywords, `svet_render::{Wave, LiquidParams, WaterReflection, Frame::set_liquid, Frame::set_water_reflection, GpuWorld::water_tint_bytes}`
- **Budget readings:** `docs/nfr.md` §2/§3, `docs/nfr/02-frame-budget.md` and `docs/nfr/03-memory.md` on ROG Zephyrus G15 GA503QS (RTX 3080 Laptop 8 GB, 1080p `ruins --time 12:00`, `c168c63d` + Phase 5): `Floor` `lake` `march GPU` p50 `9.456 ms` (`gpu:liquid` `0.239 ms` `CoarseTrace` vs `0.051 ms` `Sky`), `Rich` `lake` `10.733 ms` (`0.343 ms` `FullTrace`), submerged up `45 deg` `8.475 ms` Floor / `12.200 ms` Rich (`<= 16.6 ms`), `overlook` `9.008 ms`; VRAM `+0 B` dry worlds, `+7.37 / +16.59 / +66.36 MB` `frame_bytes` on Portable / Floor+Rich / High plus `1.00 MiB` `water_tints` and `3.10 MiB` Floor / `2.12 MiB` Portable `level_materials`; RADV RENOIR `Portable` 720p queued in `.git/svet-night-queue` for post-merge night batch
- **Tip check:** Phase 5 checks exit `0` (`quick`, RTX + lavapipe `gpu_liquid` & `gpu_shader_portability` incl. MSL 2.4, lavapipe `ruins_lake_golden` `SSIM 1.0000`, full workspace `clippy`, `fmt`, `ci-cheap.mjs` `22/22`)
- **Outstanding `human` phases:** none (Phase 4 passed)

## Followups
