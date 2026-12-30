# ADR-0128: Opaque metallic and GGX specular shading use a dedicated light-pass specular target and Rich glossy reflection march

> **Status:** accepted
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0173](../plans/done/0173-opaque-metallic-and-ggx-specular-shading.md)

## Context

`svet_world::Material::roughness` (including `.vox` `_metal` rows parsed in `svet-assets`) is already staged into `materials[id][0].w` alongside seven spare `f32` slots in `materials[id][2..3]` (`crates/svet-render/src/gpu_world/format.rs`), yet no WGSL shader reads `roughness`, `Material` carries no `metallic` scalar, and `composite.wgsl` shades every opaque hit as pure matte Lambertian (`albedo * tint * E / PI`). Gold mosaics in `apps/castle`, ironwork, crystal facets, and `.vox` metal props all render as chalk.

Three engine constraints shape how opaque conductors and glossy dielectrics fit the frame:

- **Conductors have zero diffuse albedo indoors.** Under physical energy conservation, a pure metal (`metallic = 1.0`) scales diffuse reflectance by `1.0 - metallic = 0.0` and tints Fresnel reflectance `F0 = mix(vec3(0.04), albedo, metallic)`. Inside caves or vaulted interiors where no direct sun or analytic list light reaches a face, a metal turns black unless it reflects directional radiance from `bake::Store` ([ADR-0046](0046-static-emissive-light-is-baked-per-chunk-when-a-chunk-loads-or-changes.md), [ADR-0070](0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md)) and the open sky hemisphere.
- **View-dependent highlights cannot pass through world-position temporal history or `atrous`.** `temporal.wgsl` reprojects by world hit position assuming view-independent irradiance, which ghosts specular highlights when the camera orbits a static block, and `atrous.wgsl` blurs sharp glints across neighboring texels. Conversely, `composite.wgsl` does not bind `bake::Store` or run per-light shadow marches, whereas `shade.wgsl` already runs at full render resolution ([ADR-0113](0113-lighting-runs-at-the-render-resolution-fsr-2-is-the-one-upscaler-and-prefiltered-light-passes-around-the-spatial-filter.md)), links `walk.wgsl` and `entity.wgsl`, binds `light_store`, and casts exact shadow rays for every analytic list light ([ADR-0044](0044-direct-light-from-a-fixed-list-of-analytic-lights-one-shadow-ray-each.md)).
- **Sub-pixel cube faces and `[2, 6]` far normals alias sharp GGX lobes.** Without normal-distribution filtering (`kaplanyan-2016-ndf-filtering.pdf`), `roughness < 0.2` sparkles under FSR 2 sub-pixel jitter in flight ([ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)).

## Decision

We add `metallic: f32` (`0.0..=1.0`, default `0.0`, `1.0` for `.vox` `_metal`) to `svet_world::Material` (encoded in `LogFile` format 5 `Material::encode`/`decode` for runtime `Op::DefineMaterial` imports) and `.materials`, packed into `materials[id][2].x` (`+0 B` storage buffer growth), and split opaque specular shading across `shade.wgsl` and `composite.wgsl` via one render-resolution `rgba16float` `spec` target (`SAMPLED_TEXTURES_NEEDED + 1` in `device.rs`, `+0` render settings knobs):

1. **Screen-footprint NDF roughness filtering:** Both passes compute effective GGX alpha `alpha_eff = clamp(sqrt(roughness^4 + variance_px), 0.04, 1.0)` from screen-space normal derivatives / `voxel_output_px` so distant cube edges and `[2, 6]` smoothed normals widen their highlight lobe instead of sparkling under FSR 2 jitter.
2. **Light-pass `spec_out` (`shade.wgsl`):** While looping over `lights.l[0..count]` (`ADR-0044`), `shade.wgsl` reuses each light's already-computed shadow visibility to accumulate NDF-filtered Trowbridge-Reitz GGX + Schlick-Fresnel specular radiance, plus directional `light_store` / sky environment reflection along `R = reflect(ray.d, n)` weighted by roughness-attenuated Fresnel. Under `Profile::Rich` ([ADR-0090](0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)), hits with `roughness <= 0.35` and `metallic > 0.0` (or grazing Fresnel above threshold) cast **one deterministic, unjittered short glossy reflection march** (`march` + `entity_march`, capped reach) along `R` and shade the reflected hit directly from `light_store`, `sky`, and coarse key sun/moon visibility, blending smoothly to the directional store/sky estimate across `roughness` `0.25..0.35` and distance cap. `spec_out` is stored pre-exposed and bypasses `temporal.wgsl` and `atrous.wgsl`.
3. **Composite energy conservation and sun specular (`composite.wgsl`):** `composite.wgsl` scales diffuse Lambertian by `(1.0 - metallic) * (1.0 - F_view)` and adds `spec_in.rgb` plus analytic NDF-filtered GGX from `sky.key_dir` weighted by settled `pair_in.g` key visibility (`0` extra rays).

## Consequences

### Positive
- Delivers physically grounded conductors and glossy dielectrics across `.vox` imports, `.materials` files, castle mosaics/ironwork, crystals, and future `Plan 0036` wet surfaces with `+0` settings knobs and `+0 B` material buffer or G-buffer growth.
- Reuses `shade.wgsl`'s existing list-light shadow rays and `composite.wgsl`'s settled `pair_in.g` key visibility (`0` extra rays on `Portable`, `Floor`, `Performance` and `High`), keeps `walk.wgsl` marcher register pressure out of `composite.wgsl`, and prevents `atrous` blur or `temporal` orbit ghosting on sharp glints.
- Gives `Profile::Rich` true local voxel reflections on smooth gold, iron and polished stone without stochastic 1-spp reflection noise.

### Negative
- **Frame-target VRAM (`docs/nfr.md` §3):** Adds one render-resolution `rgba16float` (`8 B/px`) texture (`~1.84 MB` at `Portable` `360p` internal, `~4.15 MB` at `Floor`/`Rich` `540p` internal, `~16.59 MB` at `High` `1080p` internal), well inside §3's `1.5 GB` budget (`~555 MB` Floor today).
- **GPU frame time (`docs/nfr.md` §2):** Adds `spec_out` write/read bandwidth and GGX ALU (`~0.10–0.20 ms` estimated on RTX Floor, `~0.40–0.80 ms` on RTX Rich in metal-heavy views), measured via ABBA on RTX 3080 Laptop in Plan 0173 ([ADR-0136](0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)).
- **Deterministic single-ray `Rich` reflection limit:** Because `Rich` casts one unjittered reflection ray along `R` (to uphold `ADR-0082` calm light with zero screen history), `roughness` in `0.15..0.35` softens by analytical lobe attenuation and store blending rather than multi-ray cone integration.

## Alternatives considered

### Alternative A: Shade all GGX and `Rich` reflection rays inside `composite.wgsl` (`+0 MB` VRAM)
Bind `bake::Store`, `lights`, `walk.wgsl` and `entity.wgsl` into `composite.wgsl` so no `spec_out` texture is allocated. Rejected because `composite.wgsl` either loses per-light shadow occlusion on point/spot specular highlights or re-casts shadow rays already traced in `shade.wgsl` while inflating `composite`'s register count across every pixel.

### Alternative B: Fold view-dependent specular into `shade.wgsl`'s `direct_out` before `temporal` and `atrous`
Add GGX directly into `direct_out` with `+0 MB` VRAM. Rejected because `temporal.wgsl` reprojects by world hit position (causing view-dependent highlights to lag and ghost during camera motion) and four `atrous` passes smear crisp metallic glints across neighboring texels.

## Outcome

**2026-12-26 ([Plan 0173](../plans/done/0173-opaque-metallic-and-ggx-specular-shading.md)):**
- `LogFile` bumped `LOG_FORMAT` `5 -> 6` (since [Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) took format `5` for integer physics material fields), backward-decoding formats `4` and `5` with `metallic == 0.0` and rejecting non-finite or out-of-range (`0.0..=1.0`) format-6 `metallic` values (`-0.0` normalized to `+0.0`).
- `Profile::Rich`'s reflection-march light variants (`P_LIGHT_RICH*`, `override GLOSSY_REFLECT: bool = true`, driven by `WaterReflection::FullTrace` with `+0` knobs) pre-warm on the background startup worker inside `Frame::prepare_entities` and `Frame::prepare_light_arms` so Frame 0 compiles zero pipelines on the UI thread, and `shade.wgsl::store_cardinal` snaps `axis < 0` entity hits to their dominant cardinal face so indoor metallic and `Rich`-reflected entities sample `bake::Store`.
- Measured on RTX 3080 Laptop (`1920x1080` output / `960x540` internal, `497c8bc6`, [`docs/plans/logs/0173.md`](../plans/done/logs/0173.md)): `Floor` `Lighting` `0.697–3.250 ms <= 4.0 ms`, `Floor` `Post` delta `-0.069..+0.009 ms`, `Rich` glossy march `+0.019..+0.611 ms` GPU (`Rich - Floor = +0.025..+1.396 ms <= 6.0 ms`), and `Targets::spec` `+4,147,200 B` (`+4.15 MB` at `540p` internal, `+0 B` material/mirror buffers).
