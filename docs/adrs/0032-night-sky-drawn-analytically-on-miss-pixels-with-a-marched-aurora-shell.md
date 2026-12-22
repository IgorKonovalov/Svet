# ADR-0032: Night sky draws flux-conserving stars, Milky Way, phased moon and sky bodies analytically with sky-LUT airglow and night tint

> **Status:** accepted (2026-12-21, Plan 0037; Aurora deferred to Night Sky Part 2 after Clouds 1)
> **Date:** 2026-10-22
> **Related plan(s):** [Plan 0037](../plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md)

## Context

Under [ADR-0026](0026-atmosphere-from-hillaire-luts-built-on-the-gpu-at-runtime.md) (Hillaire `Rgba32Float` sky-view LUT), [ADR-0070](0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md) (`E_sky` 6-axis hemisphere irradiance reduction) and [ADR-0122](0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md) (unified 3D hierarchical directional shadow walk), the renderer already switches `Sky::key_light()` to the moon whenever the sun drops below the horizon, casting exact 3D moonlight shadows across trees, arches and canyon walls at zero extra shadow cost.

Four gaps leave night scenes flat and unusable for the showcase ([Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md)):
1. **Empty sky dome:** Miss pixels show only atmospheric moon scattering (or pitch black `#000000` when the moon is down/new) — no stars, no Milky Way band and no airglow ambient floor into `E_sky`.
2. **Flat untextured full moon:** `sky.wgsl::disc_of` draws an untextured flat white circle with no Lommel-Seeliger phase terminator, lunar maria detail or earthshine, and `daylight.rs` locks the moon rigidly opposite the sun at full phase.
3. **Sub-pixel star aliasing under FSR 2 ([ADR-0086](0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md)):** `Floor` renders at `960 x 540` internal (`RenderScale::Two`) with sub-pixel jitter and RCAS sharpening; naive point-sampled stars crawl and strobe frame to frame.
4. **Neutral dim-daylight colour at night:** Physically exposed moonlight reads as a dim grey-white copy of daylight rather than the cooler, lower-saturation Purkinje scotopic night look the owner chose (`2026-10-22`), while warm torches, lanterns and stained glass must keep their full saturation.

Volumetric clouds ([ADR-0030](0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md)) are not built yet, so splitting Night Sky into **Part 1 (Stars, Milky Way, Moon Phases, Moonlight, Sky Bodies & Night Tint)** now and **Part 2 (3D Marched Aurora Shell)** after Clouds 1 avoids building dead cloud-coupling stubs and keeps Part 1 within a 2-day lane.

## Decision

We render Night Sky Part 1 analytically in `svet-render` behind `Frame::set_night(Option<Night>)`, `Frame::set_star_catalog(Option<&StarCatalog>)`, `Frame::set_sky_bodies(&[SkyBody])` and `Frame::set_night_tint(Option<NightTint>)` (`None` by default, leaving cave and daylight frames byte-identical):

1. **Cube-binned flux-conserving star catalogue + procedural Milky Way (`composite.wgsl`, `liquid.wgsl`, `night.wgsl`):** `StarCatalog::earth()` decodes an embedded `~72 KiB` public-domain J2000 Earth naked-eye star table (Yale Bright Star Catalogue 5th Rev. Ed. `V/50`, `~9,096` real stars to mag `6.5` with exact constellations and Ballesteros `B-V` -> blackbody colours), while `StarCatalog::generate(&StarParams)` builds a deterministic seeded catalogue for procedural worlds and `StarCatalog::from_stars` accepts a custom consumer list. Stars bin into a `6 x 32 x 32` cube grid packed with up to `MAX_SKY_BODIES = 16` bodies into one read-only `@group(2) @binding(17)` `night_data: array<u32>` storage buffer (`~170 KiB` total; reading `sky_e` (`96 B`) as `var<uniform>` in `composite.wgsl` and `liquid.wgsl` keeps `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20` unchanged and Metal MSL 2.4 at `<= 21 / 31` buffers). On night miss pixels (skipped by a single branch in daylight), `composite.wgsl` evaluates a bold procedural galactic-coordinate Milky Way arch (`+0 B` VRAM: warm golden-rose Sagittarius core, lavender-to-cobalt spiral arms, sharp multi-octave `exp(-tau)` Great Rift dark dust-extinction lanes and fine unresolved star-cloud granulation) and splats each star in the pixel's `3 x 3` cube neighbourhood by integrating a tight Gaussian PSF (`star_psf_px`, in internal pixels) over the pixel's jittered box via `erf` divided by pixel solid angle — conserving total flux across every FSR 2 jitter phase without saturating ACES wings into fat discs — modulated by air-mass-weighted smooth twinkle driven by `Night::time_s`; `liquid.wgsl` ([ADR-0029](0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)) shares `night.wgsl` to reflect the Milky Way, phased moon, sky bodies and wave-spread stars on water and through submerged Snell's window.
2. **Phased moon with procedural maria, sky bodies and `ADR-0122` moonlight:** `sky.wgsl::disc_of` gains `BodyLook::{Flat, Lit { earthshine, maria }}`: Lommel-Seeliger sphere shading lit by `sky.sun_dir` (exact flux normalization clamped at `1e-4` for new moon), optional subtle procedural lunar maria modulation in moon-local sphere coordinates (`+0 B` texture array), and earthshine on the dark limb; opaque bodies (`radius > 0`) occlude stars behind them even at new moon. `SkyBody` (`MAX_SKY_BODIES = 16`) draws planets, comets (`TailAxis::AwayFromSun`) and meteors (`TailAxis::Toward`) analytically on miss pixels and water reflections. `moon_phase_illuminance(full, alpha)` implements Allen's phase law; directional moonlight shadows reuse `Sky::key_light()` and `ADR-0122`'s `sun_visibility_3d` directly with zero extra shadow passes.
3. **Airglow ambient sky floor in `sky_view.wgsl`:** When `Night` sets non-zero `background` airglow radiance, `sky_view.wgsl` adds `background * transmittance_from(...)` directly into the `Rgba32Float` sky-view LUT via `SkyUniform` (with zero new passes or textures). `sky_irradiance.wgsl` automatically integrates it into `E_sky` for moonless terrain lighting, and [ADR-0029](0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md) water reflections inherit the deep night dome alongside `night.wgsl`.
4. **Luminance-preserving Purkinje night tint (`composite.wgsl`):** `NightTint { strength, hue, full_below, none_above }` runs per pixel after exposure metering (`meter_of` stays invariant) and before tone mapping / FSR 2 `HDR` output, reading pre-exposure luminance `Y = luminance(c / ex)`. A smoothstep in `log10(Y)` shifts chromaticity toward unit-luminance `hue` while keeping `Y` exact: dim moonlit stone and shadows turn cool silver-blue while warm torches, lanterns and sunlit surfaces above `none_above` stay untouched.

## Consequences

### Positive
- Total VRAM is `~170 KiB` (`+0 B` render targets, `+0 B` skybox cube map, `+0 B` body texture array), `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20` stay unchanged, and daylight frames pay a single uniform branch (`0.00 ms`).
- Stars conserve flux across FSR 2 jitter phases, sit ahead of bloom for subtle halos on bright stars/moon, mask cleanly against voxel silhouettes (`hit_info`), and reflect smoothly on calm and rippled water (`liquid.wgsl`).
- Moonless nights get stable, flicker-free ambient skylight through `E_sky` (`ADR-0070`) and full 3D moonlight shadows through `ADR-0122` with zero new passes or shadow rays.
- Aurora (Part 2) can later layer cleanly into `sky_view` / quarter-res clouds once Clouds 1 (`ADR-0030`) exists, without touching Part 1's API.

### Negative
- Evaluating `~13` binned star candidates + procedural Milky Way on night miss pixels adds `~0.10–0.20 ms` to `composite` on RTX `Floor` (`~0.03–0.06 ms` in `liquid` on water scenes; `~0.5–1.0 ms` in `composite` on RENOIR `Portable` when looking mostly at sky).
- No 3D marched aurora curtains in Part 1 (deferred to Night Sky Part 2 after Clouds 1).

## Alternatives considered

### Alternative A: Painted `1024^2 x 6` skybox cube map for stars and Milky Way
Costs `33.6 MB` (`rgb9e5ufloat` with mips), magnifies and blurs under narrow FOV, flickers under bilinear sampling + FSR 2 jitter, cannot twinkle per star, and cannot take a consumer catalogue. Rejected in favour of flux-splatted catalogue stars plus a zero-VRAM procedural galactic band.

### Alternative B: Draw stars post-FSR 2 at output resolution in `fsr2/tone.wgsl`
Produces 1-output-pixel stars at `1080p`/`4K`, but bypasses HDR bloom, duplicates the miss path when FSR 2 is off, and cannot anti-alias star occlusion cleanly against internal-res silhouettes (causing `2 x 2` stair-stepping around pine needles and spires). Retained only as the named fallback if Phase 1's FSR 2 jitter reading exceeds its `10 %` flux-spread bound.

### Alternative C: Build the 3D marched aurora shell and `night_light` map now in one plan
Requires `~9.9 MB` of quarter-res temporal history buffers, duplicates cloud reprojection before Clouds 1 (`ADR-0030`) lands, and exceeds the 2-day lane budget ahead of `Plan 0146`. Deferring Aurora to Night Sky Part 2 after Clouds 1 keeps both halves lean and avoids throwaway cloud-coupling code.

## Outcome

Accepted `2026-12-21` at [Plan 0037](../plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md)'s close:

- `StarCatalog::earth()` shipped alongside `StarCatalog::generate` and `StarCatalog::from_stars`, decoding `9,096` real J2000 stars from the embedded `72,768 B` public-domain Yale Bright Star Catalogue (`V/50`) and cube-binning into `6 x 32 x 32` cells in `1.218 ms` on Ryzen 9 5900HS (`StarCatalog::generate()` `9,000` stars in `1.605 ms`, `< 3 ms`).
- `DEFAULT_STAR_PSF_PX = 0.52` holds FSR 2 flux spread at `5.797 %` (`scale=2`) and `4.472 %` (`scale=1`) (`<= 10 %` bar on both RTX 3080 Laptop and lavapipe, verified over `72` frames in `gpu_night` soak); Alternative B was not needed.
- Active night VRAM reads `+171,268 B` (`~0.17 MB`: `NightUniform` `112 B` + `night_data` `171,140 B` + `SkyUniform::airglow` `16 B`; `+0 B` `NightState` with `Night::None` or cave; `+0 B` render targets), with `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20` unchanged (MSL 2.4 `47` entry points).
- RTX 3080 Laptop 1080p ABBA `composite` delta reads `+0.007 ms` matched P5 at `12:00` (`<= 0.02 ms`) and `+0.133 ms` Floor / `+0.131 ms` Rich at `00:00` (`<= 0.25 ms`, `march GPU` `8.843 / 9.581 ms <= 16.6 ms`; `ruins lake 00:00` `liquid` `+0.111 ms`); RADV RENOIR `Portable` `00:00` cells are queued in `.git/svet-night-queue` for the post-merge night batch.
- The 3D marched aurora curtain shell and hemisphere `night_light` map remain deferred to Night Sky Part 2 after Clouds 1 (`docs/backlog/look-and-light.md`).
