# ADR-0133: Local participating media use a temporal world-meter froxel volume with bounded game-writable emitters

> **Status:** accepted
> **Date:** 2026-12-26
> **Related plan(s):** [Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md), [Plan 0181](../plans/0181-volumetric-fire-plumes-and-editor-media-placement.md)

## Context

Under [ADR-0026](0026-atmosphere-from-hillaire-luts-built-on-the-gpu-at-runtime.md), [ADR-0030](0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md) and [Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md), atmospheric media are split between a `32 x 32 x 32` far aerial-perspective volume (`sky_aerial`, `0..32 km`) and a quarter-resolution screen-space ray march (`SkyLuts::shaft`, `sky_shaft`, `6/8/20` uniform steps over `0..64 m`) composited through a `3 x 3` bilateral upsample (`shaft_at`) alongside a `12`-tap `above_column` doorway roof-bisection loop and a `far_mist_sun_gate` column check in `composite.wgsl`.

Four concrete engine needs outgrow that screen-space shaft pass:
1. **Local light scattering and non-uniform density:** Analytic point and spot lights (`MAX_LIGHTS = 16`, [ADR-0044](0044-direct-light-from-a-fixed-list-of-analytic-lights-one-shadow-ray-each.md)) cast zero volumetric halos in caves or night cathedrals, indoor dust shafts are flat uniform density rather than drifting air wisps, and outdoor mist is purely altitude-planar rather than pooling in terrain hollows and valleys.
2. **Game-writable smoke, fog and volumetric fire:** Consumers and `svet-editor` need bounded local media volumes (smoke, steam, valley pockets, and blackbody thermal fire plumes with self-attenuating dark rising smoke, referencing Archreon Labs Devlog 1 `https://www.youtube.com/watch?v=O-r5DVO7_iE`) that work identically underground (`sky` off) and outdoors (`sky` on), without mutating deterministic `svet-world` voxels or `bake::Store`.
3. **Thin `5 cm` geometry and sunset wall leaks:** Under [ADR-0131](0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md) (`0.05 m` Notre-Dame lancet mullions and thin walls), coarse quarter-res screen marching and heuristic `far_mist_sun_gate` / `above_column` doorway probes either blur across thin mullions or paste sunset mist Mie bloom onto shadowed wall faces.
4. **Hard GPU and limit bounds (`docs/nfr.md` §2–§3):** `composite.wgsl` sits at the `SAMPLED_TEXTURES_NEEDED` ceiling in `device.rs`, `wgpu::Limits::default()` caps `max_texture_dimension_3d` at `256`, and `Floor` 1080p headroom is `2.6 ms` ([ADR-0136](0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)).

## Decision

We replace `Plan 0155`'s quarter-resolution screen-space `SkyLuts::shaft` march and `composite.wgsl`'s doorway/mist shadow heuristics with a **world-meter camera-frustum 3D froxel scattering volume** (`wgpu::TextureDimension::D3`, `Rgba16Float`, exponential Z-slicing over `[0.5 m, 96.0 m]`) and a per-frame game-writable **`MediaVolume` list** (`Frame::set_media`, `MAX_MEDIA_VOLUMES = 32`), all client-side cosmetic state in `svet-render` with zero `svet-world` or `bake::Store` changes:

- **Three compute passes, three `Rgba16Float` 3D textures, zero limit raises:**
  1. `froxel_depth`: reduces `hit_pos_in` to a `W x H` `Rg32Float` tile `(min_t, max_t)` depth-bounds texture (`<= 115 KiB` at `Rich`).
  2. `froxel_scatter`: at `@workgroup_size(4, 4, 4)` over `W x H x D` with Interleaved Gradient Noise (IGN) spatial+temporal slice jitter (citing Krupitskas `https://gpu.krupitskas.com/volumetric-fog/`), early-outs slices strictly past `tile_max_t + dz`, skips solid voxels (`solid_at`), injects physical density, scattering albedo (with optional Rayleigh/Mie scattering blend tint), phase asymmetry `g` and emission (drifting indoor dust wisps, outdoor height-and-hollow valley fog from `column_map`/`level_columns`, and active `MediaVolume`s including Planck blackbody thermal fire plumes with ceiling deflection), skips all shadow walks when extinction and emission are zero, evaluates direct sun + [ADR-0121](0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md) stained-glass RGB `T(L)`, in-reach [ADR-0044](0044-direct-light-from-a-fixed-list-of-analytic-lights-one-shadow-ray-each.md) analytic lights (bounded coarse shadow walk) and ambient sky/probe floor, and temporally blends with `scatter_hist[prev]` via `prev_views[0]` reprojection (rejecting out-of-frustum, depth-discontinuous or `sky_changed` history).
  3. `froxel_integrate`: walks `z = 0..D` front-to-back per `(x, y)` column with analytical Beer-Lambert slice integration into `froxel_acc` (`rgb = L_in * view_scale`, `a = transmittance T`).
- **World-meter scaling and anti-leak composite lookup:** Every distance, slice bound, noise wavelength and `MediaVolume` extent is authored in physical metres and converted via `FroxelUniform::voxel_size` (independent of `sky_on()`, so caves with no sky work natively). `composite.wgsl` binds `froxel_acc` in binding `16` (reusing retired `shaft_in`, keeping `SAMPLED_TEXTURES_NEEDED == 20`), biases lookup depth slightly toward the camera (`0.35 * dz`), and applies a `2 x 2` relative-depth (`|z_n - z| / max(z, 0.1)`) bilateral XY tap over `hit_pos_in` so `5 cm` stone walls and lancet mullions never bleed lit air from behind.
- **Shadowed far haze and mist past `96 m`:** `sky_aerial` (`32 x 32 x 32`, `0..32 km`) carries shadowed far haze and far ground-mist direct scatter beyond `96 m` via `far_sun_vis_column`, retiring `SkyLuts::shaft`, `sky_shaft`, `shaft_at`, `far_mist_sun_gate`, unshadowed `mist_light` and `composite.wgsl`'s `wide_open_air` / `wide_open_span` doorway bisection loop.
- **Profile tiers (`RenderSettings::volumetrics: VolumetricQuality`, `ApplyClass::Settle`):**
  - `Off`: `1 x 1 x 1` placeholder (`24 B`, `0` passes).
  - `Low` (`Portable` default): `96 x 54 x 48` (`5.70 MiB`), full-rate scatter (`light_cap = 4`, zero `Portable`-only checkerboard shader branch per [ADR-0136](0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)).
  - `Medium` (`Floor`, `Performance`, `High` default): `128 x 72 x 64` (`13.50 MiB`), full-rate scatter.
  - `High` (`Rich` default): `192 x 108 x 64` (`30.38 MiB`, exact `10:1` at 1080p and `4^3`-aligned for sharper colonnade/lancet shafts), full-rate scatter with multi-tap plume self-extinction and finer turbulence.

## Consequences

### Positive
- Unifies cathedral stained-glass shafts, height-and-hollow valley fog, dungeon mist, analytic torch/chandelier light cones, smoke plumes and blackbody volumetric fire in one physically consistent Beer-Lambert pipeline (`c * T + L_in`) across both `10 cm` and `5 cm` worlds, indoors and outdoors.
- Eliminates sunset ground-mist wall bloom and doorway roof-probe heuristics while keeping `SAMPLED_TEXTURES_NEEDED == 20` and every 3D texture dimension `<= 192 < 256` (`wgpu::Limits::default()`).
- Depth early-out and zero-density fast-skip keep clear caves and open skies cheap, and temporal accumulation removes `2 x 2` / `4 x 4` spatial dither banding without per-pixel ray-marching cost scaling linearly with light and volume counts.
- `Frame::set_media` mirrors `Frame::set_lights` (`RenderSettings::NOT_SETTINGS`): game-agnostic, zero `svet-world` mutation, zero `bake::Store` invalidation.

### Negative
- Adds `5.70 MiB` (`Low`), `13.50 MiB` (`Medium`) or `30.38 MiB` (`High`) of `Rgba16Float` 3D targets plus `~0.04–0.16 MiB` for `froxel_depth` (`< 2.1 %` of `docs/nfr.md` §3's `1.5 GB` misc VRAM budget, offset by `-0.52..1.04 MB` retiring `SkyLuts::shaft`).
- Temporal reprojection introduces brief (`~4–8` frame) convergence lag on newly disoccluded frustum edges or fast-moving spotlights; frustum/depth/sky-jump rejection prevents smear at the cost of 1-frame noise at freshly uncovered borders.
- Froxel cell widths (`~1.5–10 cm` near, `~0.5–1.5 m` at `30 m`) soften sub-decimetre volumetric fire edges beyond `~10 m` compared to per-pixel ray marching.
- Caps simultaneous local volumes at `MAX_MEDIA_VOLUMES = 32` per frame; worlds with hundreds of active volumes require consumer distance culling or a future world-space 3D density texture input.

## Alternatives considered

### Alternative A: Extend quarter-resolution screen-space marching (`SkyLuts::shaft`)
Add local `MediaVolume` loops, analytic light loops and temporal screen-space reprojection to `Plan 0155`'s `sky_shaft` quarter-res pass. Rejected because screen-space marching cannot share lighting evaluations across depth slices, multiplies per-pixel cost by `steps * (lights + volumes)`, breaks depth-discontinuous motion reprojection across `5 cm` mullions, and retains `composite.wgsl`'s heuristic doorway and mist gates.

### Alternative B: Camera-scrolling world-space 3D irradiance and density grid
Store density and scattered radiance in a uniform world-aligned clipmap or scrolling grid like `ProbeVolume` ([ADR-0023](0023-indirect-light-from-a-scrolling-probe-volume.md)). Rejected because covering `96 m` at `25 cm` resolution requires `768^3` cells (`> 3.6 GiB`), while a `1–2 m` world grid blurs stained-glass shafts, leaks through `5 cm` walls, and wastes `> 80 %` of ray walks outside the camera frustum. (A world-space 3D cellular smoke density grid can later feed `froxel_scatter` as an optional density source without changing the froxel integrator.)

### Alternative C: Store smoke, fog and fire as `TRANSLUCENT` voxels in `svet-world`
Write animated smoke and fire into the brick map as translucent/emissive materials. Rejected (as in the 2026-10-17 founding interview, `docs/roadmap.md`) because per-frame voxel writes break deterministic chunk hashing, saturate the op log and `GpuWorld::sync`, trigger continuous `BakeQueue` re-bakes, and quantize drifting media to hard voxel cubes.

## Outcome

**2026-12-26 ([Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md), commits `c2b49862` / `4bc85e18`):**
- **Shader & compile split:** Walk-free `froxel_depth` (writing `(tile_max_t_m, prev_tile_max_t_m)`) and `froxel_integrate` live in `froxel_integrate.wgsl` (`&[COMMON_WGSL, FROXEL_INTEGRATE_WGSL]`) so only `froxel_scatter` (`froxel.wgsl`) compiles `walk.wgsl` + `sky_atmosphere.wgsl` (lavapipe `gpu_media` `6.46–6.97 s`). Inside `froxel_scatter`, direct sun (`ADR-0121` glass `T(L)`) and `ADR-0044` analytic lights share one runtime-bounded `while` loop with a single `froxel_shadow_march` call site to avoid 17x driver loop unrolling (`42.5 s -> 1.94 s` cold RTX compile).
- **Far `sky_aerial` sun filter (`> 96 m`):** To eliminate `32 x 32` sunset haze block swimming past the `96 m` froxel far plane while holding `SAMPLED_TEXTURES_NEEDED == 20`, `sky_aerial.wgsl` hoists `aerial_cell_max_hit_km` outside the 32-slice loop and filters `far_sun_vis_with_wall` (`1.22 km` reach) over distance-tiered `16/4/1`-rooks `2.3`-cell tent footprints, cutting `gpu:sky aerial` from `5.95 ms` to `1.62 ms` (`castle`) and `8.17 ms` to `1.97–2.20 ms` (`ruins`). `SkyLuts::shaft`, `sky_shaft`, `shaft_at`, `far_mist_sun_gate`, `mist_light` and `wide_open_air` left the tree (`0` matches in `crates/`).
- **Measured RTX 3080 Laptop 1080p budgets (2-pair ABBA, `1920x1080` from `960x540` FSR 2 scale 2, `A = --volumetrics off` vs `B = profile default`):** Lazy 3D target allocation (`+0 B` at `Off` or dry sky-off views without media) measures exact **`+13.57 MiB`** (`+14,232,640 B`) on `Floor` (`Medium`, `128x72x64`) and **`+30.54 MiB`** (`+32,019,520 B`) on `Rich` (`High`, `192x108x64`). Combined froxel passes (`depth + scatter + integrate`) read **`0.38–0.73 ms` (`Floor`) / `0.52–1.25 ms` (`Rich`)** on indoor/cave scenes (`cave` `0.376 / 0.517 ms`, `castle nave` `0.734 / 1.251 ms`, met `<= 0.85 / 1.65 ms`) and **`1.41–1.45 ms` (`Floor`) / `2.33–2.51 ms` (`Rich`)** on open-air low-sun canyon/canopy scenes (`forest 08:00` `1.407 / 2.511 ms`, `ruins lake 07:30` `1.448 / 2.332 ms`, met `<= 1.50 / 2.60 ms`), keeping total GPU frame time at **`4.60–12.96 ms <= 16.6 ms`** across all 8 cells (far-slice `[24 m, 96 m]` open-air shadow amortization parked in `docs/backlog/performance-and-frame.md`).
- **Scope split:** Planck blackbody thermal fire plumes, ceiling smoke deflection, coupled flickering thermal lights and `svet-editor` media placement ship in [Plan 0181](../plans/0181-volumetric-fire-plumes-and-editor-media-placement.md).
