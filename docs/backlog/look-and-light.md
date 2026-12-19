# Backlog: Look and light

Lighting, sky, far-field look, exposure and media entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0153`–`0156`, `0165`, `0167`, `0034`–`0037`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Far-field contact GTAO with plane-distance bilateral filter (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`shaders/Ao.fragmentshader`, `Lighting.fragmentshader` `FilterAmbientOcclusion`): horizon-based screen-space GTAO over the hit buffer, filtered by a `4x4` bilateral kernel weighted by `dot(N, Ns)^16` and plane distance `|dot(Delta, N)| / (2 * PixelFootprint)` so 90-degree voxel corners stay crisp. Gated to far or unbaked pixels past `r_full`, it adds canyon crevice grounding with zero `svet-world` or `LightStore` changes.
**Pick up:** after [Plan 0156](../plans/0156-unified-3d-sun-walk-and-static-normals.md) lands, if far cliffs still want stronger local crevice grounding.

## Opaque metallic and GGX specular shading (owner, 2026-12-19)

`Material::roughness` (including `.vox` `_metal` rows) is staged in `materials[id][0].w` alongside spare floats in `materials[id][2..3]`, yet no WGSL shader reads `roughness`, `Material` carries no `metallic` scalar, and `composite.wgsl` shades every opaque hit as pure matte Lambertian (`albedo * tint * E / PI`). Add `metallic: f32` to `Material`, `.materials` and `.vox` `_metal` (`1.0`), evaluate NDF-filtered GGX microfacet specular (`kaplanyan-2016-ndf-filtering.pdf` to suppress sub-pixel cube/FSR 2 sparkle) from the sun/moon key light, headlamp and analytic list lights (`ADR-0044`), and reflect directional `bake::Store` / sky hemisphere radiance along `reflect(d, n)` so indoor metals (`diffuse = (1 - metallic) * albedo = 0`) never turn black (also reused by [Plan 0036](../plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) wet surfaces).
**Pick up:** candidate look plan now (moves to `Taken by open plans` once drafted).

## Projected world-space decals without material-row multiplication (owner, 2026-12-19)

Transient scorch, blood, crack, impact and chalk marks cannot multiply `MaterialTable` rows (`stone x {clean, cracked, charred, bloody}`) or mutate `svet-world` hashes and `bake::Store` blocks. Maintain a bounded ring buffer of oriented world-space decal boxes (`pos, basis, half_extents, pattern_id, albedo/roughness delta, fade`) evaluated in `composite.wgsl` against `hit_pos_in` and `hit_info_in` with zero `svet-world` writes.
**Pick up:** when `voxel-roguelite` combat/destruction or `svet-editor` needs transient surface marks beyond `replace-material` paint.

## Tree-crown and hanging-vine wind sway (owner, 2026-12-19)

[Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) sways near-camera grass and flowers only, leaving world-voxel tree crowns ([Plan 0159](../plans/0159-one-forest-grown-trees-and-foliage-normals.md)) and hanging vines (`--vines`) rigid. Extend `settings::Wind` (`0` offset at `strength = 0`) to foliage- and vine-flagged material rows via coherent world-space ray/cluster shear with `prev_world` motion vectors (or sub-voxel canopy leaves if vegetation sub-voxels extend to crowns).
**Pick up:** after Plans `0159` and `0127` land, or folded into the sub-voxel vegetation plan.

## Scene look presets and golden-hour atmosphere grade (Archreon, 2026-12-01)

Archreon's look leans heavily on per-scene atmosphere presets: golden-hour aerial backlight, a 4x angular sun disc option, five wildflower accent hues (paired with Plan 0127), water absorbing red first (Plan 0034), and one look file per scene layered over `ADR-0055` profiles (Plan 0073). Per-crown foliage shade variation is taken by [Plan 0159](../plans/0159-one-forest-grown-trees-and-foliage-normals.md) and canyon haze peak by [Plan 0154](../plans/0154-grand-canyon-strata-relief-and-haze-depth.md).
**Pick up:** owner look window once `0154`, `0159` and `0073` land.

## A fallback's mean can take a store pixel's light (architect, 2026-12-07)

`temporal.wgsl` sums reprojected taps' accumulated values without checking pixel kind (`moments.w`), so a translucent or entity border pixel can inherit a neighbouring baked-store face's value after a pan (far records and the removed field surface no longer carry it). No defect has been observed on screen.
**Pick up:** only if a held tint appears beside a moving entity or glass border.

## A narrow far-normal band stalls the bake queue (architect, 2026-12-06)

`--far-normal 0,0.01` placed every in-view chunk into `bake/queue/tiers.rs`'s near band and stalled post-pre-roll job opening for 320 frames (`docs/plans/logs/0033.md`, A-1). Unread whether `--far-normal 0,0` (`face` look) stalls past light reach or whether bake tiers should decouple from `--far-normal`.
**Pick up:** next plan touching `bake/queue/tiers.rs`, or immediately if a consumer runs `face` look outdoors.

## A parent's sky mean mixes covered and open faces (Plan 0124 Phase 7, 2026-12-05)

A parent record and chunk summary store one directional sky mean, mixing roof-top open faces with dark ceiling/floor faces underneath (`COVER_CAP` bounds the leak, leaving rooms dim until baked). Splitting covered vs open directional means requires a store-record format ADR.
**Pick up:** only if unbaked dim rooms bother the eye after [Plan 0155](../plans/0155-castle-daylight-glass-haze-shafts-and-interior-light.md).

## A second of settling after a turn: FSR 2's history (owner, 2026-11-26)

After a 60-degree turn (`clip S`, Plan 0104), geometric outline pixels take ~1 s to settle under FSR 2 (`22.05` levels mean change vs `0.007` without upscaler). Needs a diagnostic reading across `RenderScale` 1 vs 2 and turn-triggered FSR 2 history reset before designing any cut.
**Pick up:** if named in a live window after `0153` and `0156`.

## The exposure at a pit's mouth, and how dug interiors should look (owner, 2026-11-20, 2026-12-04)

Looking down a freshly dug forest pit (`2026-11-27-pit-mouth-exposure.png`), auto-exposure brightened upper tunnel walls around a dark bottom; the owner prefers dug interiors darker than true physical aperture. Since `2026-12-04`, `ADR-0033` uses partial (`0.5`) eye compensation.
**Pick up:** re-check pit-mouth exposure in a window under current partial compensation before drafting any concavity/metering adjustment.

## A black band between the forest canopy and the sky, seen from 20 m up (2026-11-26, 2026-12-06)

Seen at 20 m above the sunset forest (`logs/0093.md` candidate 9) and over the carved canyon horizon (`logs/0123.md`). Unattributed between residency edge, far-normal band and sky horizon term.
**Pick up:** re-check after Plans `0153`, `0154` and `0156` merge; run a horizon term-split strip if still visible.

## Mip exposure at a chunk face (Plan 0113 Phase 4, 2026-12-01)

`Half` mip downsampling checks air exposure within its own chunk only, so a 1-voxel surface decoration (`moss`, `snow`, `sand`) lying exactly on a `64`-voxel chunk boundary (`z = 64 * k`) falls back to the underlying rock majority at LOD mips.
**Pick up:** measure on-screen visibility at `6.4 m` intervals when touching chunk mip generation or snow cover (`Plan 0036`).

## The fired lights' grain: list lights' visibility on a running mean (2026-11-18)

Shooting moving dynamic flares (`1`–`6`) in dark caves produces `25–28` levels p99 wall grain in flight because `LIGHTING_LIGHTS_CHANGED` bypasses history on moving list lights (`ADR-0082`). Fixing it requires a dedicated reprojected shadow-visibility mean per moving list light.
**Pick up:** when a consumer fires moving flares in dark caves or the owner calls out flare grain.

## A `Uniform` emitter brick gives no light samples (2026-11-13)

`crates/svet-render/src/gpu_world/emitters.rs` (`scan_masks`) extracts `LightSample`s from `Brick::Full` masks only, so an `8x8x8` `Brick::Uniform` made entirely of an emissive material emits zero candidate samples on its exposed faces toward adjacent air bricks.
**Pick up:** before shipping scenes with solid `>= 8^3` emissive blocks or lava pools (`Plan 0034`).

## Darker scenes, and light intensity varied by seed (2026-11-15)

Seeded per-light intensity variation across non-cave test scenes (`ADR-0044`), parked behind Plan 0126's ore beacons (done) and the Windows swapchain/display brightness check (`tooling-and-process.md`).
**Pick up:** after comparing Windows and Linux pixel screenshots on the dev laptop.

## Smoke and valley fog: a game-writable local media volume (wanted, owner 2026-12-02)

A coarse local density volume near the camera (and/or per region) that a game writes (smoke, steam, dungeon mist) plus height-and-hollow valley fog, sampled in `composite` / aerial media without touching `bake::Store` (`M8` volumetrics, paired ADR beside `ADR-0030`).
**Pick up:** after Clouds 1 and Weather (`Plan 0036`) settle outdoor media slots.

## Per-source indirect light (2026-10-22, reaffirmed 2026-11-04)

Bounce light restricted to chosen sources (torches, campfires, dungeon braziers; headlamp direct-only). `Plan 0058` added `LightFlags::BOUNCE` for analytic list lights; left is a per-emissive-material bounce flag and `ADR-0043`'s probe-channel redesign (including cave-mouth sun bounce).
**Pick up:** when `voxel-roguelite` torches or cave mouths require indirect bounce.

## More than sixteen lights: a world-space light grid (2026-11-10)

`ADR-0044` caps analytic list lights at `MAX_LIGHTS = 16` (`0.17 ms`/light RTX, `1.54 ms`/light RENOIR). Scaling to dozens of glowing entities or flares starts with hysteretic top-16 importance selection, then a camera-centered world-space cell bitmask grid (amending `ADR-0044`).
**Pick up:** when a scene requires more than 16 simultaneous analytic lights.
