# ADR-0121: Translucent glass transmits coloured daylight and reflects sky and store light

> **Status:** accepted, 2026-12-21
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md)

## Context

Under ADR-0047, a `MaterialFlags::TRANSLUCENT` solid filters primary rays by `T(L) = glass_tint(albedo)^L` with fixed floor `0.8 * (0.5 + 0.5 * albedo / max(albedo))` (`hit.wgsl:144`), reflects `R * (E_store + E_lights) / PI` from its entry face (`glass_reflected`), and is skipped as air by `walk.wgsl`'s opaque DDA (`lookup_walk`), while setting `walk.saw_translucent` (`walk.wgsl:513`) whenever a ray enters a brick carrying `TRANSLUCENT_BIT`.

Plan 0120's stained-glass windows could not use ADR-0047 as built for three reasons exposed in the 2026-12-08 castle window (`0120-dusk-glass-glow-outside.png`, `0120-dusk-glass-lit-vault.png`, `0120-glass-flat-panel-outside.png`):
1. `glass_tint` floors every channel at `0.40` per voxel (`>= 0.16` across a 2-voxel pane) and ignores `Material::opacity`, washing deep ruby, emerald or violet stained glass toward pale pastel.
2. `glass_reflected` reads only `glass_store_value` (static emissive `rgb9e5` from `bake::Store`) plus analytic point/spot lights — zero sky and zero sun — so a non-emitting exterior window pane with no nearby torch reflects `(0, 0, 0)` and reads as a black hole instead of dark glass catching the sky.
3. Shadow rays (`sky_light.wgsl`, `light.wgsl`, `bake.wgsl`) pass through `TRANSLUCENT` bricks with `T = (1, 1, 1)`, casting unattenuated white sunlight onto floors behind stained glass instead of projecting the pane's colour. Working around this by making `castle glass*` opaque emitting rows caused windows to glow like flat neon panels from outside at sunset when auto-exposure rose ~100x.

## Decision

We extend ADR-0047's translucent-solid filter to shadow rays and sky reflection without adding fields to `svet_world::Material` or changing `bake::Store`'s time-invariant record format:

- **Opacity-weighted channel transmittance:** A `TRANSLUCENT` row's per-voxel transmittance `glass_tint(albedo, opacity)` scales its optical density by `Material::opacity` (already uploaded in `materials[m * 4 + 1]`), so low-opacity clear glass stays pale while high-opacity stained glass reaches rich saturated channel extinction without a separate transmittance field.
- **Sky and store in the reflected share:** `glass_reflected` adds the entry face's baked sky visibility (from `glass_store`'s ADR-0070 direction tail, or the graded no-record sky fallback) coloured by the live `sky_e` hemisphere irradiance to `E_store + E_lights` before multiplying by Schlick Fresnel `R / PI` (`F0 = 0.04`). From outside in daylight or dusk, a pane stays dark against stone while catching a subtle sky sheen.
- **Coloured sunlight and attenuated sky through glass:** Opaque and shadow walks keep skipping `TRANSLUCENT` voxels while tracking `walk.saw_translucent`. Only when an unoccluded key ray, bake ray or live sky ray saw `walk.saw_translucent == true` does it run a bounded `tlookup` transmittance pass `T(L) = prod glass_tint^seg` (skipping non-`TRANSLUCENT_BIT` bricks in 8-voxel jumps): live key light multiplies `key_light_at(p, n)` by `T(L)` in RGB (projecting moving coloured sun patches onto interior floors and walls), and bake/live sky and baked key visibilities attenuate by `luminance(T(L))`.

## Consequences

### Positive
- Stained glass scales physically across the 100x dawn-to-night exposure range: bright from inside against daylight, dark with a faint sky reflection from outside at dusk, and dark at night unless lit by interior candles or torches.
- Direct sunlight through stained-glass lancets and rose windows projects coloured patches onto interior floors and columns, while rays that cross no `TRANSLUCENT_BIT` brick (`99.9%` of rays outdoors) pay zero extra `tlookup` steps.
- Zero new fields on `Material`, zero new render settings or CLI flags, and `bake::Store` remains invariant across sun movement.

### Negative
- Key and bake rays inside glazed rooms take a `tlookup` segment pass when `walk.saw_translucent` is true; capped to `translucent_layers` (`2` on `Portable`, `4` on `Floor`+) so cost stays bounded.
- Baked diffuse sky light through stained glass carries scalar luminance attenuation rather than multi-bounce chromatic sky bleed (direct sun patches carry full RGB `T(L)`).
- Existing `translucent` and `castle` goldens move and must be re-blessed on lavapipe.

## Alternatives considered

### Alternative A: Scale opaque glass emission by live sky luminance
Keep `castle glass*` as opaque rows and multiply their emission by the sky's current irradiance. Rejected because an emitter radiates equally from exterior and interior faces (still glowing unnaturally from outside at dusk) and illuminates rooms isotropically with no sun-angle directionality or projected floor patches.

### Alternative B: Bake coloured daylight transmission into `bake::Store` `rgb9e5`
Store transmitted sun and sky colour in the brick's static `rgb9e5` emissive words. Rejected because `bake::Store` records are time-invariant across the day cycle (ADR-0070, ADR-0079): baking daylight RGB into static records would either freeze noon window colour into midnight or force full-world re-bakes on every sun step.

## Outcome

Accepted `2026-12-21` at Plan 0155's close (`0311bcde`, `+0` permanent knobs, `+0 B` world/mirror VRAM).

- **Implementation refinements:** Shared `glass_tint(albedo, opacity)` lives in `common.wgsl` and `translucent_transmit`/`translucent_transmit_dist` in `walk.wgsl`; `HIT_TRANSLUCENT` is gated on `glass.entered` in `hit.wgsl`; `glass_reflected` adds opacity-weighted rough-glass diffuse scatter `(1 - R) * 0.28 * opacity * albedo * E_local / PI` and sunlit backlit forward scatter plus per-voxel antique density variation in shaded view so cave candle-lit panes and interior cathedral windows read naturally while dusk/midnight exterior glass stays dark; `sky_light.wgsl` applies a deterministic 4-tap frosted-glass cross (`0` cost off glass); `sun_half.wgsl` (`Portable`) carries RGB transmittance; and `bake::Store` sky visibility bytes use perceptual `sqrt(v)` encoding (`+0 B` VRAM) with continuous `f32` `sky_open`, 2-pass `sqrt`-space bilateral smoothing (`smooth_block_sky`), and `sqrt`-attenuated thin-sheet skylight transmission in `light.wgsl` to eliminate 8-voxel dark-interior quantization blobs.
- **Paired shaft pass and follow-on plans:** Plan 0155's quarter-res `SkyLuts::shaft` pass (`+0.12 MB` Portable / `+0.26 MB` Floor) cleared every `docs/nfr.md` §2/§3 budget (RTX 3080 Floor Lighting `1.025–2.833 ms`, Denoise `0.988–1.183 ms`, Post `1.710–2.255 ms`, GPU sum `7.80–10.35 ms`; Rich `sky aerial` `2.452–2.754 ms`, GPU sum `8.495–11.529 ms`), while `sky aerial` read `1.417–1.926 ms` RTX Floor (over Plan 0155's initial `<= 0.15 ms` estimate, within §2's `2.6 ms` headroom). Approved Plan 0180 (ADR-0133) retires `SkyLuts::shaft` into a `0.40–0.75 ms` temporal 3D froxel pass, and approved Plan 0176 (ADR-0131) generalizes `glass_tint` to metric per-cm optical density and baked 6-face chromatic sky tint.
