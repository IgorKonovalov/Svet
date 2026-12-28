# ADR-0030: Volumetric clouds use a quarter-res temporal cumulus shell, analytic cirrus, a Beer Shadow Map and a `cloud_sky` hemisphere LUT

> **Status:** accepted 2026-12-27 (Plan 0187; redrafted 2026-12-24 against the post-0156/0180 pipeline)
> **Date:** 2026-10-22 (redrafted 2026-12-24)
> **Related plan(s):** [Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md), [Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md), [Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md), [Plan 0182](../plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)

## Context

The engine has Hillaire atmosphere LUTs (`ADR-0026`), a unified 3D hierarchical sun walk (`ADR-0122`, no light-pass screen history per `ADR-0109`), optical water with reflected sky (`ADR-0029`), night sky with phased moonlight (`ADR-0032`), and scheduled local froxel volumetrics (`ADR-0133`) plus weather (`ADR-0031`, `ADR-0134`), yet outdoor skies carry no cloud cover, no cloud ground shadows and no sky-scale crepuscular shafts. The 2026-10-22 draft predated `ADR-0070` (`E_sky`), `ADR-0109`, `ADR-0122`, `ADR-0029` and `ADR-0133`; it assumed a 1-channel `r32float` ground-only shadow map, no high-altitude cirrus, no water reflection hook, and a removed light-pass history path.

`docs/nfr.md` §2 leaves `2.6 ms` of headroom on the 1080p `Floor` gate (discrete baseline under [ADR-0136](0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)) and `1.5 GB` for non-world VRAM (`555 MB` used at Floor). A cloud ray at 5 deg elevation crosses `17–44 km` of shell; marching every internal pixel every frame at `64` steps would spend the whole headroom budget before weather or froxels run. At the same time, alpine-lake reflections (`ADR-0029`), `E_sky` ambient shifts (`ADR-0070`), kilometre-relief mountain peaks (`Plan 0166`) and sky-scale crepuscular rays (`sky_aerial` / `ADR-0133`) all need cloud light and altitude-accurate cloud shadows without duplicating the primary cloud march.

## Decision

We render clouds in `svet-render` as a client-only cosmetic multi-layer sky system behind a dedicated bind group (`Group::Clouds`, `@group(1)` on `light`, `sky_aerial`, `liquid` and `composite`, never compiled into `bake.wgsl` or `probe_update.wgsl`; `+2` over pre-plan `SAMPLED_TEXTURES_NEEDED`, `PassTimer` `64`-pass bitmask) with zero `svet-world` writes and `0 B` lazy VRAM when `CloudQuality::Off`. A one-time seeded GPU noise pass bakes a `128^3` Perlin-Worley/Worley base volume (`rgba8unorm`, mipped) and a `32^3` Worley detail volume (`~10.8 MiB`) shaped by a procedural weather field with height-bounded archetypes (`1.5–9.0 km` anvil ceiling, skipping empty upper altitude in fair weather). Each frame runs four small compute passes:

1. **Quarter-res temporal cumulus march + reconstruction (`cloud_march`, `cloud_reconstruct`):** half internal resolution per axis (`2x2` checker amortisation across `Low`, `Medium` and `High` with zero `Portable`-only `4x4` shader branch under [ADR-0136](0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md); `1x1` inside the shell or for goldens), lit with energy-conserving Hillaire/Wrenninge multi-scattering (3 octaves, dual-lobe Henyey-Greenstein with front-lit `0 deg` backscatter compensation and low-angle `180 deg` forward clamp per [`volumetric-cloud-multiple-scattering.md`](../references/volumetric-cloud-multiple-scattering.md), key light from `sky_transmittance`, ambient from `sky_view`, transmittance-weighted depth aerial perspective) and an analytic upper **cirrus sheet** (`9–11 km`), reprojected by cloud front depth and wind velocity. Smooth volumetric cumulus and a voxel-quantized cumulus geometry mode (`CloudStyle`) are trialled in Plan 0187's owner window; the unpicked arm leaves at close unless kept by owner call.
2. **Low-res hemisphere sky map (`cloud_sky`, `192 x 64` `Rgba16Float`):** marches cumulus + cirrus over the upper hemisphere at coarse steps so `sky_irradiance.wgsl` (`E_sky`) shifts ground ambient smoothly under cloud cover and `liquid.wgsl` reflects clouds in lakes at one texture lookup.
3. **Beer Shadow Map (`cloud_bsm`, `512 x 512` `Rgba16Float`, `~2 MiB`):** world-snapped over an `8 km` square around the camera projection along `key_dir`, storing `(front_depth_m, mean_extinction, optical_depth_depth_m, mean_transmittance)` per texel. `sky_light.wgsl` evaluates altitude-aware transmittance at each receiver's altitude (giving kilometre-relief peaks accurate shadows and soft sky-lit ground shadows through `E_sky`), `sky_aerial.wgsl` (and `Plan 0180`'s `froxel_scatter`) samples the same BSM for sky-scale crepuscular shafts, and `fsr2/input.wgsl` flags moving cloud-shadow edges reactive without raising a global lighting-reset bit.
4. **Composite integration (`composite.wgsl`):** blends reconstructed cumulus + cirrus behind foreground geometry (respecting near/far hit depth and applying aerial haze consistently) while keeping clear-sky (`CloudQuality::Off` or `coverage == 0 && cirrus == 0`) byte-identical.

## Consequences

### Positive
- Quarter-res `2x2` amortisation keeps primary cloud rays at `1/16` of internal pixels across every profile, leaving room for Weather 1 (`Plan 0036`), Froxels (`Plan 0180`) and Weather 2 (`Plan 0182`) inside `docs/nfr.md` §2.
- One `rgba16float` Beer Shadow Map serves four consumers at one bilinear tap each: ground direct sun shadows, kilometre-relief peak shadows, anvil-on-lower-deck self-shadowing, and `sky_aerial` / froxel crepuscular rays.
- One `192 x 64` `cloud_sky` LUT feeds both `E_sky` irradiance and `liquid.wgsl` lake reflections (and later Night Sky Part 2's aurora coupling) without marching clouds per water ray.
- Using `@group(1)` (`Group::Clouds`) avoids adding bindings to `GpuWorld`'s `world_layout` and leaves `bake.wgsl` and `probe_update.wgsl` untouched.

### Negative
- Temporal reconstruction can soften fast camera snaps or newly revealed sky edges for `2–4` frames.
- A single front depth per quarter-res cloud texel gives a coarse occlusion boundary if terrain peaks pierce the cloud base; altitude-aware BSM still shadows those peaks accurately, while per-pixel peak immersion would need a full-res depth-bounded march later.
- `192 x 64` `cloud_sky` reflections in flat mirror-still water are softer than primary sky clouds (adequate with `ADR-0029` analytic waves).
- Adds `~24–32 MiB` of lazy VRAM at `Floor` 1080p when clouds are active (`~10.8 MiB` noise, `~2 MiB` BSM, `~0.1 MiB` `cloud_sky`, `~11–18 MiB` quarter-res colour/depth history ping-pong).

## Alternatives considered

### Alternative A: Half-res spatial-only march (no temporal history)

Marching every half-res texel each frame with blue-noise jitter and bilateral upsampling eliminates temporal reprojection lag and saves `~10 MiB` of history VRAM, but casts `4x` more rays per frame (`~1.8–2.8 ms` RTX `Floor`, consuming the entire discrete `Floor` headroom unless step counts drop to visible banding).

### Alternative B: Analytic 3D-hash density (no 3D noise textures)

Evaluating 3D FBM/Worley noise inline in WGSL saves `~10.8 MiB` of VRAM and skips one-time noise bake passes, but multiplies ALU cost `2–3x` across every cloud march and BSM step, hurting low-elevation horizon rays and `Portable` throughput.

### Alternative C: Single-channel `r32float` ground shadow map without `cloud_sky`

Keeping the 2026-10-22 draft's 1-channel ground transmittance map saves `1 MiB` of BSM VRAM, but loses front-depth altitude testing for kilometre-relief peaks and sky-scale `sky_aerial` crepuscular shafts, and omitting `cloud_sky` leaves lakes reflecting cloudless sky even under heavy cumulus/cirrus.

### Alternative D: Inline neural multi-scattering MLP per raymarch step

Replacing 3-octave analytic multi-scattering with a tiny scalar MLP (`13 -> 16 -> 16 -> 3`, `512` MACs/step over `6+6` metric-radius density taps, [`volumetric-cloud-multiple-scattering.md`](../references/volumetric-cloud-multiple-scattering.md)) holds `0.90–1.01x` path-traced brightness across sun azimuths on pre-baked isolated clouds, but assumes a pre-built world-space 3D density mip pyramid we do not store for a procedural `1.5–9 km` shell, adds per-step scalar ALU pressure on the discrete baseline GPU, and locks droplet albedo/phase plus a 2-band sky into offline weights; deferred to Clouds 2 if a coarse macro-density cascade is ever built for mountain-peak immersion.

## Outcome

Accepted `2026-12-27` on close of [Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) (`6abae0da4`). All four compute passes (`cloud_sky`, `cloud_bsm`, `cloud_march`, `cloud_reconstruct`) plus one-time lazy `128^3`/`32^3` 3D noise baking (`cloud_noise`) and analytic upper cirrus shipped behind `@group(1)` (`Group::Clouds` / `Group::CloudsBsm`, `SAMPLED_TEXTURES_NEEDED` `21 -> 23 <= 24`, `FRAME_PASSES` `30 -> 34 <= 64`). Two Phase 4–5 refinements landed over the initial draft:

- **`Smooth` cumulus won; `CloudStyle::Voxel` retired:** owner window picked smooth volumetric cumulus and dropped the voxel-stepped arm (`svet-render` public surface `+2`: `Clouds`, `CloudQuality`).
- **3D depth-clipped fly-through compositing with `2x2` checker retained inside the deck:** `cloud_march` and `cloud_reconstruct` bind `hit_pos_in` and composite over primary terrain/liquid/far-haze hits with a Beer-Lambert silhouette floor (`t_min = exp(-path_in_shell * density * 1.15)`), near-concentrated progressive step warp, Nyquist detail-erosion LOD, and `>= 150 m` minimum reprojection depth while keeping `2x2` checker amortisation inside/near the cloud shell (`0.544 ms` `march + recon` at `1920x1080` internal stress vs `59.4 ms` full-rate).
- **Measured budgets (`49ae2a1d8`, RTX 3080 Laptop 1080p `ruins lake 09:30`, `docs/nfr.md` §2/§3):** `Floor` clouds **`0.339 ms <= 1.10 ms`** (`gpu frame` `10.157–10.234 ms <= 16.6 ms`), `Rich` clouds **`0.371–0.372 ms`** (`gpu frame` `12.393–12.397 ms <= 16.6 ms`); lazy VRAM **`+0 B`** when `Off` / caves and **`+17.83 MiB`** (`+18,694,984 B`) active `Floor`/`Rich`.
