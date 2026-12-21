# ADR-0029: Liquid surfaces use analytic metric waves, Fresnel reflection, Snell refraction, Beer-Lambert absorption and 4-corner chunk tints

> **Status:** proposed (redrafted 2026-12-21 against ADR-0095, ADR-0113, ADR-0121, ADR-0122, ADR-0125, ADR-0131)
> **Date:** 2026-10-22
> **Related plan(s):** [Plan 0034](../plans/0034-water-surface-waves-reflection-refraction-underwater-fog.md)

## Context

Under [ADR-0121](0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md) ([Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md)), `MaterialFlags::TRANSLUCENT` voxels filter straight primary rays by `glass_tint(albedo, opacity)^seg` up to `translucent_layers` (`2` Portable, `4` Floor+) and reflect baked store/sky irradiance via Schlick Fresnel. That fits thin glass panes (`1–2` voxels) and fails on lakes and rivers (`apps/ruins` canyon lakes are up to `6 m` / `60` voxels deep; `apps/notre-dame`'s Seine runs at `5 cm` `World::voxel_size`): a straight layer-capped filter saturates immediately, bends no ray, reflects no canyon cliffs or sky, shows no Fresnel transition, and renders flat dry sand in [ADR-0095](0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md)'s far-field clip levels because `far_mesh.rs` skips `TRANSLUCENT` cells.

Today's post-`0155`/`0156`/`0170` architecture gives clean leverage for liquids with minimal VRAM and zero determinism cost:
- **Zero-growth GPU material slab ([ADR-0125](0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md)):** `GpuWorld`'s fixed `4096 x 64 B` (`MATERIAL_FLOATS = 16`) slab already holds `6` unused floats per row (`[2].y`, `[2].w`, `[3].xyzw`) alongside `[2].x` (reserved for Plan 0173 `metallic`) and `[2].z` (`opacity`), plus free `MaterialFlags` bit `4`.
- **Render-resolution lighting ([ADR-0113](0113-lighting-runs-at-the-render-resolution-fsr-2-is-the-one-upscaler-and-prefiltered-light-passes-around-the-spatial-filter.md)) & [ADR-0122](0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md):** `Floor` and `Rich` run at `960 x 540` internal (`518k` px, `Portable` `640 x 360`), `composite.wgsl` bindings `5` and `6` (`light_pos_in`, `light_info_in`) are now dead duplicates of `hit_pos_in`/`hit_info_in` that can be reclaimed without raising `SAMPLED_TEXTURES_NEEDED` (`20`), and unified 3D shadow walks read `hit_info` directly.
- **Scale-invariant metric optics ([ADR-0131](0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md)):** Expressing wave wavelengths, gravity, absorption and scattering in metres via `GpuWorld::voxel_size` makes `10 cm` (`apps/ruins`) and `5 cm` (`apps/notre-dame`) water physically identical.
- **Single-row regional grading:** Varying a lake from clear turquoise shallows to deep cobalt basins or silty emerald bays without multiplying `MaterialId` rows needs per-chunk spatial tinting owned by world generation and untouched by edits.

## Decision

We represent a liquid as a `MaterialFlags::LIQUID` (`Self(4)`, always paired with `TRANSLUCENT`) row whose six metric `LiquidOptics` floats (`ior`, `wave_scale`, `absorption_m[3]`, `scattering_m`) pack into the existing `16`-float GPU material row (`+0 B` slab growth) and are shaded across `hit.wgsl`, a dedicated `liquid.wgsl` pass between `gather` and `composite`, `far_mesh.rs`, and `composite.wgsl`:

1. **Analytic metric waves and Snell refraction (`hit.wgsl`):** `translucent_march` stops at the first `LIQUID` face (`t_s`); glass ahead of it keeps [ADR-0121](0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md)'s filter. On `+z` faces, the shading normal is the analytic normal of eight metric Gerstner waves from `Frame::set_liquid(&LiquidParams)` (deep-water dispersion with `time_s`, scaled by `wave_scale`, each wave smoothly faded out under `2–4` pixel footprints to prevent distant shimmer); geometry never mutates. The ray bends by Snell's law (`1 -> ior`), measures the liquid path length `L` via `liquid_span`, and continues the opaque march to the underwater floor (`HIT_REFRACTED | HIT_UNDER_LIQUID`), writing a `16 B` `Rgba32Uint` `liquid_rec` per pixel. Cameras starting inside a liquid march from the submerged state, refract out inside Snell's window, and undergo total internal reflection beyond the critical angle.
2. **Fresnel reflection, Beer-Lambert depth absorption and 4-corner chunk tints (`liquid.wgsl`):** Exact unpolarized dielectric Fresnel splits reflection from transmission. Every liquid span attenuates transmitted light by metric Beer-Lambert `T = exp(-(absorption_m * clarity_scale + scattering_m) * L_m)` and adds single-scattered ambient light tinted by `albedo * water_tint.rgb` from the floor's filtered irradiance (`E / PI * (1 - T)`). A pure, edit-invariant `WorldSource::water_tint(chunk_xy) -> [[u8; 4]; 4]` supplies premultiplied RGB + clarity at the four XY chunk corners into a wrapped `16 B`/column window buffer (`~42 KiB` on `Floor`), bilinearly interpolated at the surface point. Reflections follow [ADR-0090](0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md) by profile: `Portable` reads `sky_radiance(r)` plus footprint-spread sun/moon glint (`0` extra rays); `Floor` traces one coarse-escalated world ray shaded from `bake::Store`, `sky_e`, unshadowed/horizon key light and `sky_radiance + spread glint`; `Rich` traces full near+far reflection with exact key shadow. `liquid.wgsl` writes `liquid_add` and `liquid_mul` (`Rgba16Float`), bound into `composite.wgsl`'s reclaimed bindings `5` and `6` (`c = glass_reflected * ex + T_glass * (liquid_add + liquid_mul * c_hit)`). All three liquid targets allocate lazily only when the world has a `LIQUID` row (`+0 B` on dry worlds).
3. **Far-field lakes (`far_mesh.rs`, `hit.wgsl`) and underwater shadow attenuation:** Clip levels `1..3` mesh `LIQUID` surfaces as quads (while clip shadow occupancy masks keep `TRANSLUCENT` clear), and `hit.wgsl` routes far `LIQUID` hits into `liquid_rec` (`LIQ_FAR_WATER`) with the same footprint-faded wave normal, Fresnel reflection, glint and deep-water/4-corner tint so lakes read continuously across `switch_t[0]`. Per-frame shadow rays (`sky_light.wgsl`, `light.wgsl`) from `HIT_UNDER_LIQUID` hits attenuate by metric Beer-Lambert optical depth; `bake::Store` leaves liquids unabsorbed so static bakes stay fast and simple.
4. **History and FSR 2 stability ([ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)):** `temporal.wgsl` reprojects `HIT_REFRACTED` floor hits by their apparent point (`o + d * (t_s + |p_hit - p_surface|)`), `atrous` never blurs `liquid_add`/`liquid_mul`, and `fsr2/input.wgsl` writes surface-point motion vectors plus a liquid reactive mask weight on liquid pixels.

## Consequences

### Positive
- Off-screen canyon walls, arches, bridges and cave ceilings reflect cleanly without screen-edge popping, and lakes read seamlessly from close shore shallows out to `1 km` far-field overlooks.
- Zero `GpuWorld` material-slab growth (`MATERIAL_FLOATS` stays `16`), zero `Chunk` RAM growth, zero `SAMPLED_TEXTURES_NEEDED`/`STORAGE_BUFFERS_NEEDED` limit raises, and `+0 B` / `0.00 ms` overhead on worlds without `LIQUID` rows.
- Physical metric units (`m^-1`, metres) work identically at `10 cm` (`apps/ruins`) and `5 cm` (`apps/notre-dame` Seine).
- One `water` material row grades across turquoise shallows, deep cobalt basins and turbid bays via `42 KiB` 4-corner bilinear chunk tints with zero edit/determinism coupling.

### Negative
- Liquid surfaces remain flat voxel faces with analytic wave normals (no displaced wave silhouette at grazing horizons).
- Active liquid worlds reserve `32 B`/internal pixel (`7.4 MB` Portable, `16.6 MB` Floor/Rich, `66.4 MB` High) for `liquid_rec`, `liquid_add` and `liquid_mul`.
- Baked emissive and sky light in `bake::Store` are not attenuated through liquid spans; only per-frame direct shadow rays and the view path absorb.
- Water flow vectors, waterfalls, foam, interactive ripple rings and cellular spreading are deferred to Water 2 (`ADR-0094`).

## Alternatives considered

### Alternative A: Screen-space reflections (SSR) or a planar mirrored pass
SSR marches the hit buffer cheaply but vanishes whenever a reflected canyon cliff or cave ceiling sits above the frustum, causing edge pop on camera pitch ([ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)). A planar mirrored pass only works for one flat plane height and doubles full-frame primary work across multi-tier pools. One coarse-escalated world ray per liquid pixel is simpler and exact off-screen.

### Alternative B: Displaced heightfield geometry or frame-by-frame voxel edits
Mutating voxels for waves violates edit-as-operation determinism and quantizes waves to blocky steps; ray-marching a displaced slab above every liquid face adds root-finding cost in primary rays for sub-voxel silhouettes. Deferred as an optional future `Rich` enhancement only if flat horizons bother the eye.

### Alternative C: Widen GPU material rows to 5 `vec4`s (`80 B`) and add a separate `Chunk` tint array
Widening `MATERIAL_FLOATS` from `16` to `20` churns every shader's `materials[m * 4u]` indexing and grows the `4096`-row slab (`ADR-0125`) when `6` spare floats already sit unused in `[2..3]`. Storing 4-corner water tints on `Chunk` structs would bloat RAM for air/rock chunks that contain no water; a wrapped `window_size.x * window_size.y` column buffer costs `~42 KiB` total and never touches `Chunk` or edit persistence.

## Outcome

_(Added only at acceptance if implementation falsified something above. Dated. Never rewrite the body.)_
