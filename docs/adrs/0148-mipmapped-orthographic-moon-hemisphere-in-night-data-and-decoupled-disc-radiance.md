# ADR-0148: Phased moon samples a mipmapped orthographic albedo-height hemisphere in `night_data` with decoupled disc radiance

> **Status:** accepted
> **Date:** 2026-12-28
> **Related plan(s):** [Plan 0209](../plans/done/0209-lro-moon-albedo-relief-and-disc-exposure.md); amends Clause 2 of [ADR-0032](0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md)

## Context

Under [ADR-0032](0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md) ([Plan 0037](../plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md)), `sky.wgsl::disc_of_lit` shades the moon disc from the physical solid-angle radiance identity `E * T / Omega` modulated by Lommel-Seeliger sphere illumination and a 3-sine gyroid (`lunar_maria`) in world-`+Z` billboard coordinates.

Comparing `flythrough`'s rendered moon against full-moon and twilight-gibbous reference photographs exposes four concrete failures:
1. **75x HDR disc clipping:** When a consumer or testbed boosts `sky.moon.illuminance` for readable moonlit terrain (`ARTISTIC_FULL_MOON = 0.045` under night `AutoExposure::max = 16`), dividing `E` by `Omega` (`0.0086 sr` at `3 deg` radius, `0.0038 sr` at `2 deg`) yields `43..170` linear post-exposure HDR across the lit hemisphere, clipping 100% of lit pixels to `#FFFFFF` in ACES and erasing maria contrast.
2. **Unrecognizable 3-sine gyroid geography:** Three `dot(sin(p), cos(p.yzx))` waves produce generic camouflage blobs with none of the tidally locked near-side features humans immediately recognize (Mare Imbrium, Serenitatis, Tranquillitatis, Crisium, Procellarum, and Tycho/Copernicus ejecta rays), while locking tangent axes to world `+Z` prevents natural parallactic rotation across moonrise, transit and moonset.
3. **Smooth terminator with zero crater relief:** Using an unperturbed geometric sphere normal `n_world` produces a razor-smooth phase arc instead of 3D sunlit crater rims and shadowed bowls along the oblique terminator off full moon (`alpha > 10 deg`) that flatten naturally at full-moon opposition (`alpha -> 0`).
4. **Blue chromaticity bleed onto lunar regolith:** Tinting `sky.moon.illuminance` cool silver-blue for ground lighting dyes the disc blue, and once unclipped disc luminance drops into `0.03..0.08` pre-exposure it falls inside `NightTint`'s `[full_below, none_above]` Purkinje window (`[0.025, 0.30]`), washing blue over dark maria and earthshine instead of preserving warm buff-silver regolith against a cool blue night sky.

 Meanwhile, `svet-render` is already at `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20` (with Metal MSL 2.4 capped at `<= 31` buffer bindings under [ADR-0130](0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md)), and `svet-render` must stay game-agnostic so alien or procedural worlds are not locked to Earth's Moon.

## Decision

We amend Clause 2 of [ADR-0032](0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md) by moving lit celestial-disc shading into `night.wgsl`, packing an optional 5-mip `256 x 256` orthographic near-side `(albedo_u8, height_u8)` lunar hemisphere (`MoonMap`) into the existing `@group(2) @binding(17)` `night_data: array<u32>` storage buffer behind `Frame::set_moon_map(Option<&MoonMap>)`, and adding `Night::moon_disc: Option<[f32; 3]>` (`None` by default) to decouple eye-adapted disc display radiance and regolith chromaticity from `sky.moon.illuminance`:

1. **Game-agnostic `MoonMap` packed in `night_data` (`+0` bindings):** `MoonMap::earth()` decodes an embedded `128 KiB` US-Government-public-domain NASA LRO CGI Moon Kit near-side orthographic `(albedo_u8, height_u8)` grid (`256 x 256`, WAC albedo + LOLA elevation) and builds mips `128..16` deterministically on CPU (`43,648` `u32` words = `174,592 B` total VRAM; `+0 B` when `set_moon_map(None)`). `MoonMap::generate(seed)` synthesizes a deterministic integer/fixed-point cratered basin-and-ray hemisphere for procedural worlds, and `MoonMap::from_orthographic` accepts custom power-of-two (`16..=512`) grids.
2. **Trilinear orthographic sampling, LOLA terminator relief & celestial north (`night.wgsl`):** Projecting `Night::celestial_to_world`'s north pole (`cel_col2`) onto the moon plane defines selenographic `(u_east, v_north)` with natural sky-arc tilt and no zenith flip; orthographic UV `0.5 + 0.5 * vec2(dx, -dy)` samples `(albedo, dh/du, dh/dv)` trilinearly at footprint LOD `log2(res * pix / sin(radius))` so sub-pixel rays and rims never shimmer across FSR 2 Halton jitter phases ([ADR-0086](0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md)). Height gradients perturb `n_world` before `dot(n_crater, sun_dir)` with an opposition-surge shadow-hiding factor near `alpha = 0` plus subtle limb darkening, retiring `sky.wgsl::lunar_maria` and removing dead lit-disc WGSL from the nine non-night passes that include `SKY_WGSL`.
3. **Decoupled `Night::moon_disc` radiance and `NightTint` disc mask (`composite.wgsl`, `liquid.wgsl`):** When `Night::moon_disc` is `None`, `night.wgsl` preserves exact physical `E * T / Omega` flux parity with `BodyLook::Flat`; when `Some(rgb)`, top-of-atmosphere mean lit-disc radiance uses `rgb * transmittance(alt_m, l.z)` independently of `sky.moon_e / Omega` (leaving terrain key light, cloud silver-lining, froxels and `liquid_body_glint` driven by `sky.moon_e`), and `composite.wgsl` attenuates `apply_night_tint` by `1.0 - moon_cover` on miss pixels so Purkinje blue tint leaves the lunar disc's warm-silver regolith untouched.

## Consequences

### Positive
- Reproduces both full-moon opposition (crisp unclipped Maria + Tycho/Copernicus ejecta rays) and off-full/twilight phases (3D terminator crater shadows + warm buff-silver regolith against a deep blue sky) from one model while keeping `sky.moon_e` world illumination untouched.
- Adds **`+0` new texture or storage-buffer bindings** (`STORAGE_BUFFERS_NEEDED == 13`, `SAMPLED_TEXTURES_NEEDED == 20` unchanged), **`+0 B` VRAM** in daylight/cave frames, and **`+170.5 KiB` VRAM** when `MoonMap::earth()` is active (`~0.34 MiB` total `NightState` with `StarCatalog::earth()`).
- Precomputed mip filtering over `256..16` prevents FSR 2 `RenderScale::Two` sub-pixel jitter shimmer on `20..60 px` discs, and moving `disc_of_lit` out of `sky.wgsl` trims nine non-night compute shaders.

### Negative
- Embeds `131,072 B` (`128 KiB`, `~60 KiB` gzipped in `.crate`) of public-domain binary data in `crates/svet-render/assets/moon_lro_256.bin` alongside `stars_bsc5.bin` (`72 KiB`) and `blue_noise_128.r8` (`16 KiB`).
- Orthographic near-side projection models mean tidal lock (`(0 deg, 0 deg)` sub-Earth point) without `+/- 6..8 deg` optical libration wobble.

## Alternatives considered

### Alternative A: Zero-asset analytical spherical-cap harmonics, Voronoi craters and radial rays in WGSL
Replaces `lunar_maria` with ~12 fitted spherical-cap maria lobes, 2–3 procedural radial ray bursts and multi-octave cellular crater normals (`+0 B` binary/VRAM). Rejected because `~80–100` lines of transcendental WGSL remain visibly synthetic beside a real Moon photograph and risk sub-pixel procedural aliasing under FSR 2 jitter unless analytically band-limited, whereas `128 KiB` of public-domain NASA LRO data costs `< 0.01 ms` with exact mip filtering.

### Alternative B: Bind a dedicated `Rg8Unorm` 2D hardware texture with mips for the moon
Uses hardware `textureSampleLevel` instead of manual bilinear unpacking from `night_data`. Rejected because `svet-render` is already at `SAMPLED_TEXTURES_NEEDED == 20` across `composite` and `liquid`, whereas `night_data` (`@group(2) @binding(17)`) is already bound in both passes and evaluated on `< 0.3 %` of screen pixels (`< 0.01 ms`).

### Alternative C: Lower `sky.moon.illuminance` (`ARTISTIC_FULL_MOON`) until `E / Omega * ex` no longer clips
Fixes disc white-out without `Night::moon_disc`, but cuts moonlit terrain, cloud and aerial-scatter luminance by `40–75x` (turning full-moon nights pitch black), because a physical camera cannot simultaneously expose a `0.12`-albedo sunlit lunar surface (`~2,500 cd/m^2`) and a moonlit landscape (`~0.01 cd/m^2`) within one global linear exposure scalar.
