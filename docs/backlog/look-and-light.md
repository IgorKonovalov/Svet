# Backlog: Look and light

Lighting, sky, far-field look, exposure and media entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0036`, `0127`, `0167`, `0173`, `0174`, `0180`, `0181`, `0182`, `0187`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Black sky with live aerial sun glow after a live setting toggle (`1 off profile`) (owner, 2026-12-19, window `0154`)

In window `0154` Run 3 (`--source ruins --time 17:15 --aerial 50`, still `~/Work/svet-live-archive/owner-stills/plan-0154/0154-p4-black-sky-and-haze-glow.jpg`), changing one profile-tracked setting (`1 off profile` in HUD) turned the entire sky background pitch black (`#000000`) while `sky_aerial`'s forward-scatter sun glow and direct terrain lighting stayed bright. Points to `sky_view_lut` reading zero/NaN or not re-dispatching after a live `RenderSettings` / `Tab` mutation while `sky_on()` and `SKY_AERIAL` remain active.
**Pick up:** sweep every profile-tracked `RenderSettings` row under `sky_on() + SKY_AERIAL` in a headless lavapipe test to reproduce and fix `SkyState` / `composite.wgsl` (still unfixed after `v0.100.0` / [Plan 0158](../plans/done/0158-settings-split-and-expired-arm-removal.md)).

## Far-field contact GTAO with plane-distance bilateral filter (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`shaders/Ao.fragmentshader`, `Lighting.fragmentshader` `FilterAmbientOcclusion`): horizon-based screen-space GTAO over the hit buffer, filtered by a `4x4` bilateral kernel weighted by `dot(N, Ns)^16` and plane distance `|dot(Delta, N)| / (2 * PixelFootprint)` so 90-degree voxel corners stay crisp. Gated to far or unbaked pixels past `r_full`, it adds canyon crevice grounding with zero `svet-world` or `LightStore` changes; evaluate half-res (`2x2`) AO with a `3x3` depth-weighted bilateral upsample (cut SSAO `1.60 -> 0.55 ms` at near-identical quality in `corporateshark/lightweightvk_ai` `3171f15`).
**Pick up:** ready now ([Plan 0156](../plans/done/0156-unified-3d-sun-walk-and-static-normals.md) closed), if far cliffs still want stronger local crevice grounding.

## Projected world-space decals without material-row multiplication (owner, 2026-12-19)

Transient scorch, blood, crack, impact and chalk marks cannot multiply `MaterialTable` rows (`stone x {clean, cracked, charred, bloody}`) or mutate `svet-world` hashes and `bake::Store` blocks. Maintain a bounded ring buffer of oriented world-space decal boxes (`pos, basis, half_extents, pattern_id, albedo/roughness delta, fade`) evaluated in `composite.wgsl` against `hit_pos_in` and `hit_info_in` with zero `svet-world` writes.
**Pick up:** when `voxel-roguelite` combat/destruction or `svet-editor` needs transient surface marks beyond `replace-material` paint.

## Scene look presets and golden-hour atmosphere grade (Archreon, 2026-12-01)

Archreon's look leans heavily on per-scene atmosphere presets: golden-hour aerial backlight, a 4x angular sun disc option, five wildflower accent hues (paired with Plan 0127), water absorbing red first (Plan 0034), and one look file per scene layered over `ADR-0055` profiles (Plan 0073). Per-crown foliage shade variation landed in [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md); canyon haze peak (`HAZE_PEAK = 50.0`) landed in [Plan 0154](../plans/done/0154-grand-canyon-strata-relief-and-haze-depth.md) (humidity driver stays open for [Plan 0036](../plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)).
**Pick up:** owner look window once `0073` lands.

## A narrow far-normal band stalls the bake queue (architect, 2026-12-06)

`--far-normal 0,0.01` placed every in-view chunk into `bake/queue/tiers.rs`'s near band and stalled post-pre-roll job opening for 320 frames (`docs/plans/logs/0033.md`, A-1). Unread whether `--far-normal 0,0` (`face` look) stalls past light reach or whether bake tiers should decouple from `--far-normal`.
**Pick up:** next plan touching `bake/queue/tiers.rs`, or immediately if a consumer runs `face` look outdoors.

## The exposure at a pit's mouth, and how dug interiors should look (owner, 2026-11-20, 2026-12-04)

Looking down a freshly dug forest pit (`2026-11-27-pit-mouth-exposure.png`), auto-exposure brightened upper tunnel walls around a dark bottom; the owner prefers dug interiors darker than true physical aperture. Since `2026-12-04`, `ADR-0033` uses partial (`0.5`) eye compensation.
**Pick up:** re-check pit-mouth exposure in a window under current partial compensation before drafting any concavity/metering adjustment.

## A black band between the forest canopy and the sky, seen from 20 m up (2026-11-26, 2026-12-06)

Seen at 20 m above the sunset forest (`logs/0093.md` candidate 9) and over the carved canyon horizon (`logs/0123.md`). Unattributed between residency edge, far-normal band and sky horizon term.
**Pick up:** ready to re-check now that Plans `0153`, `0154` and `0156` have closed; run a horizon term-split strip if still visible.

## Mip exposure at a chunk face (Plan 0113 Phase 4, 2026-12-01)

`Half` mip downsampling checks air exposure within its own chunk only, so a 1-voxel surface decoration (`moss`, `snow`, `sand`) lying exactly on a `64`-voxel chunk boundary (`z = 64 * k`) falls back to the underlying rock majority at LOD mips.
**Pick up:** measure on-screen visibility at `6.4 m` intervals when touching chunk mip generation or snow cover (`Plan 0036`).

## The fired lights' grain: list lights' visibility on a running mean (2026-11-18)

Shooting moving dynamic flares (`1`–`6`) in dark caves produces `25–28` levels p99 wall grain in flight because `LIGHTING_LIGHTS_CHANGED` bypasses history on moving list lights (`ADR-0082`). Fixing it requires a dedicated reprojected shadow-visibility mean per moving list light.
**Pick up:** when a consumer fires moving flares in dark caves or the owner calls out flare grain.

## A `Uniform` emitter brick gives no light samples (2026-11-13)

`crates/svet-render/src/gpu_world/emitters.rs` (`scan_masks`) extracts `LightSample`s from `Brick::Full` masks only, so an `8x8x8` `Brick::Uniform` made entirely of an emissive material emits zero candidate samples on its exposed faces toward adjacent air bricks.
**Pick up:** before shipping scenes with solid `>= 8^3` emissive blocks or lava pools.

## Darker scenes, and light intensity varied by seed (2026-11-15)

Seeded per-light intensity variation across non-cave test scenes (`ADR-0044`), parked behind Plan 0126's ore beacons (done) and the Windows swapchain/display brightness check (`tooling-and-process.md`).
**Pick up:** after comparing Windows and Linux pixel screenshots on the dev laptop.

## Per-source indirect light (2026-10-22, reaffirmed 2026-11-04)

Bounce light restricted to chosen sources (torches, campfires, dungeon braziers; headlamp direct-only). `Plan 0058` added `LightFlags::BOUNCE` for analytic list lights; left is a per-emissive-material bounce flag and `ADR-0043`'s probe-channel redesign (including cave-mouth sun bounce).
**Pick up:** when `voxel-roguelite` torches or cave mouths require indirect bounce.

## More than sixteen lights: a world-space light grid (2026-11-10)

`ADR-0044` caps analytic list lights at `MAX_LIGHTS = 16` (`0.17 ms`/light RTX, `1.54 ms`/light RENOIR). Scaling to dozens of glowing entities or flares starts with hysteretic top-16 importance selection, then a camera-centered world-space cell bitmask grid (amending `ADR-0044`).
**Pick up:** when a scene requires more than 16 simultaneous analytic lights.

## General gameplay VFX particles and game-HUD compositing hook (owner, 2026-12-19)

`ADR-0127` Slice 2 covers GPU micro-rubble and projected decals sit above, while games also need general cosmetic particles (sparks, embers, dust puffs, muzzle flashes) and a documented way to composite custom 2D game UI over `Presenter`. Extend the client-side `f32` GPU particle buffer with a game-fed spawn list for emissive/small-voxel/billboard VFX and document a `Presenter` overlay pass in `docs/consumer-guide.md`.
**Pick up:** alongside `ADR-0127` Physics Slice 2 (GPU micro-rubble) or when the playable starter-game example needs gameplay VFX and HUD compositing.

## Shader `NaN`/`Inf` regression ratchet on lavapipe (owner, 2026-12-20)

Normal showcase goldens do not exercise degenerate inputs (`all-black`, `unit-white`, `Exposure::Manual(0.0)`, sky-only border taps, rapid turns) where `0.0 / 0.0` divisions can permanently poison FSR 2 or temporal light history (`2026-12-17-deep-audit.md` §2.1). Add a compact `gpu_*` lavapipe test rendering those extremes and asserting zero non-finite (`NaN`/`Inf`) texels across HDR, history and output buffers.
**Pick up:** next `svet-render` shader or test-hygiene chore.

## Water 2: flow-aligned rivers, waterfalls, ripples and cellular fluids (deferred from Plan 0034, 2026-12-21)

[Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) (Water 1) builds static-basin lakes and rivers (`apps/ruins` and `5 cm` Seine) with analytic waves, 4-corner tints, reflection, refraction and underwater fog, while [Plan 0184](../plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) ([ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)) claims rigid-body Archimedes buoyancy, hydrodynamic drag and the lazy toroidal GPU 2D shallow-water heightfield for interactive splash rounds, wakes, shoaling and solid-shoreline reflections (superseding the `[Ring; 32]` sprite sketch). Remaining for Water 2: surface flow vectors aligning wave motion along river channels, sloped water surfaces and vertical waterfall risers with shoreline/impact foam, underwater caustics, and [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) deterministic cellular fluid spreading and levelling.
**Pick up:** ready after [Plan 0184](../plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) / [Plan 0187](../plans/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) (Water 1 `0034` and showcase `0146` closed).

## Night Sky Part 2: 3D marched aurora curtain shell after Clouds 1 (deferred from Plan 0037, 2026-12-21)

[Plan 0037](../plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) (Night Sky Part 1) builds flux-conserving stars, procedural Milky Way, phased moon with maria, 3D moonlight shadows, sky bodies, airglow in `sky_view`/`E_sky` and the Purkinje night tint. Deferred to Part 2: the `90–320 km` 3D marched emissive aurora curtain shell (`aurora.wgsl`, quarter-res temporal history reusing Clouds 1's amortised update/reconstruction and cloud-occlusion skip) plus a hemisphere `night_light` map feeding `E_sky` and `cloud_sky`.
**Pick up:** after Clouds 1 ([ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md)) lands so aurora shares cloud reconstruction and occlusion cleanly.

## Thin exterior wall bright floor seam from 8-voxel brick-straddling interpolation (owner, 2026-12-21, window `0176`)

Observed during Plan `0176` Phase 4 re-check pass (`~/Work/svet-live-archive/owner-stills/plan-0176/0176-p4-recheck-pass-wall-seam.jpg`, pre-existing and independent of Plan `0176`): along the outer castle church aisles where an `8`-voxel `bake::Store` brick straddles a thin exterior wall, `store_read.wgsl`'s 2x2 bilinear cell interpolation blends bright outside sky visibility from the exterior side of the wall onto the interior floor margin, leaving a thin bright seam along the wall base.
**Pick up:** next `bake::Store` light-leak or interior-boundary pass (visibility/occlusion-gated tap rejection or `4`-voxel cell fallback on exterior-straddling bricks).

## Underwater Snell virtual-depth motion vectors (Plan 0034 Phase 4 re-check, 2026-12-21)

When submerged and panning under Snell's window (`~/Work/svet-live-archive/owner-stills/plan-0034/0034-p4-recheck-1-snell-window-12ms.jpg`, `0034-p4-recheck-2-snell-reprojection-smear.jpg`, `0034-p4-recheck-3-sunset-tir-and-snell-smear.jpg`), `fsr2/input.wgsl` projects the water surface point `p_surf`, which matches the surface wave ripples but differs from the refracted above-water cliffs/sky parallax seen through Snell's window. Plan 0034 Phase 5 raised `SUBMERGED_LIQUID_REACTIVE` to `0.85` to curb ghosting; a full fix projects the virtual refracted depth (or splits sky/cliff motion inside Snell's window from surface-wave TIR motion).
**Pick up:** alongside Water 2 (`Plan 0034` followup) or the next FSR 2 underwater/refraction pass.

## Zoom-gated per-voxel face bevels (`fwidth`-driven, `@jj3maj`, 2026-12-23)

From `@jj3maj`'s `jovanj.com` viewer (`orbit.js`): darken voxel face margins by a material-weighted factor (`~0.2 * bevel`) *only* when a voxel face spans multiple screen pixels (`fwidth`-gated smoothstep), giving close-up stone masonry and hero props crisp tactile block definition without aliasing or muddying distant silhouettes. Evaluate alongside the `Tileable world-position colour per voxel` trial (`backlog/next-up.md`) as a zero-geometry close-up surface detail option in `composite.wgsl` / `light.wgsl`.
**Pick up:** next close-up material look pass or when evaluating per-material surface micro-relief at `10 cm` / `5 cm` scale.

## Backlit foliage subsurface transmission on `STYLE_ABSORB` crowns and sub-voxel grass (owner, 2026-12-23)

Visual reference (`@CorporateShark` / `lightweightvk_ai` backlit woodland shot, `2026-12-23`): sun-facing canopy interiors and foreground grass tips glow warm yellow-green via thin-leaf subsurface transmission (`pow(max(dot(V, -L), 0), p)` + wrapped warm-tinted diffuse) against deep shadowed trunks and volumetric sunbeams. Today `hit.wgsl` does backlit forward scatter for stained glass (`Plan 0155`) while `sky_light.wgsl`'s `sun_visibility_3d` early-outs whenever `dot(n, key_dir) <= 0`, leaving back-facing `STYLE_ABSORB` leaves and grass flat dark; allow porous foliage hits to reuse `exp(-absorb_tau)` sun transmittance for a bounded backlit chlorophyll transmission lobe on `10 cm` crowns and `ADR-0129` sub-voxel grass/leaf fringes. Match effective optical transmittance across `2.5–5 cm` sub-voxels -> `10 cm` crowns -> far clipmap levels and taper wind-shear amplitude to `0` ahead of ring edge `R` so distant canopies do not darken or shimmer across LOD boundaries ([`../references/massive-dynamic-foliage-and-partitioned-bvh.md`](../references/massive-dynamic-foliage-and-partitioned-bvh.md)).
**Pick up:** alongside [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) / [Plan 0180](../plans/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) (froxel shafts + sub-voxel canopy) when tuning backlit forest look.

## Analytical capsule ambient "body shade" for dynamic entities (owner, 2026-12-23)

From the `2026-12-23` `georgevibing/raysynapse` teardown (`docs/body-shade.md`, `body-shade.slang`): `svet-entity` rigs and `svet-physics` bodies cast crisp direct sun shadows (`EntitySunShadow`), yet under overcast sky (`E_sky`) or baked interior light (`bake::Store`) they do not re-bake nearby floor cells and can look slightly floating. Fit a bounded list of bounding capsules from `svet-entity` part extents (collapsing limbs to a single torso capsule past a LOD blend distance), pack a 2D ground-tile bitmask of nearby bodies, and evaluate analytical capsule sky/ambient darkening in `composite.wgsl` (`0` shadow maps, `~0.14 ms` for 8 characters at 1080p in reference).
**Pick up:** when walking characters, rovers or fallen physics props need soft grounding shade in caves or overcast outdoor light.

## Opt-in HDR display output (`Hdr::available`, FP16 scRGB and `paperWhite` HUD, owner, 2026-12-23)

From the `2026-12-23` `georgevibing/raysynapse` teardown (`docs/hdr-display.md`): `svet-render` already shades in linear HDR (`composite_target_hdr.wgsl`, [Plan 0167](../plans/0167-endless-crystal-cave-and-hue-keeping-tone-map.md) hue-keeping tone map, bloom, auto-exposure), yet presents 8-bit SDR only. Add an opt-in `Presenter` output mode (`Hdr::Off | Available | Always`) configuring an FP16 scRGB / extended float surface when the active monitor supports HDR, anchoring diffuse white and the HUD at `paperWhite` (default `203` nits) while bright emissive crystals, fire plumes ([Plan 0181](../plans/0181-volumetric-fire-plumes-and-editor-media-placement.md)), stained glass and sunset skies lift into display headroom, with automatic SDR fallback and a readable `reason` when moving between monitors.
**Pick up:** after [Plan 0167](../plans/0167-endless-crystal-cave-and-hue-keeping-tone-map.md)'s hue-keeping tone map settles or when verifying HDR panels on Windows/Linux/macOS.

## World-space multi-bounce colour bleed (SHARC-style non-neural radiance cache, owner, 2026-12-25)

From the `2026-12-25` `@FrostPunchDev` Neushade reference (`~/Work/svet-live-archive/owner-stills/references/ref-neushade-frostpunchdev-2026-12-25-f{1,3}.jpg`) and NVIDIA's NRC -> SHARC (Spatial Hash Radiance Cache) progression: `bake::Store` (`ADR-0046`, `ADR-0070`, `ADR-0131`) bakes 1-bounce static emissive + chromatic sky visibility and `probe_update.wgsl` (`ADR-0023`) bounces `LIGHT_BOUNCE` analytic list lights only, so bright sunlit floor patches in castle/Notre-Dame naves, canyon overhangs and cave mouths do not bounce diffuse colour (`albedo * E_direct`) onto shadowed walls, ceilings or tumbling `svet-physics` bodies. Skip inline neural MLPs (`coop-vec` hardware lock-in and continuous SGD at-rest weight jitter) and accumulate `albedo * (E_sun * kv + E_store + prev_cache)` in a fixed-size portable WGSL 64-bit `(quantized_pos, normal_octant)` spatial hash table (`~4–16 MiB`, SHARC analog) or a second-bounce `ADR-0023` probe/store feed, freezing converged cells once sample age reaches a steady cap (`STEADY_FREEZE_MASK` rule, `ADR-0082`) and resetting age only on local edits, sun steps or nearby awake `svet-physics` motion.
**Pick up:** alongside [Per-source indirect light](#per-source-indirect-light-2026-10-22-reaffirmed-2026-11-04) when sunlit interiors, cave mouths or dynamic `svet-physics` rooms need multi-bounce diffuse colour bleeding.

## Clouds 2: peak-immersion macro-density cascade and residual multi-scatter fit (owner, 2026-12-25)

[Plan 0187](../plans/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) (Clouds 1) marches procedural `1.5–9 km` cumulus at quarter resolution with a single front depth and analytic 3-octave multi-scattering (amended with a front-lit `0 deg` backscatter floor and `0..180 deg` azimuth sweep). If [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) `1.5 km` peaks or aerial fly-throughs immerse the camera inside cloud decks and build a coarse world-space macro-density mip cascade (`6..192 m` metric radii), A/B an analytic sun-azimuth fit against Grassi's inline WGSL residual MLP ([`../references/volumetric-cloud-multiple-scattering.md`](../references/volumetric-cloud-multiple-scattering.md): keep bounce 1 exact HG + Beer, predict only `>= 2`-bounce `(sun, sky, ground)` residual via `C^1` Squared ReLU `max(x, 0)^2` trained on raw linear camera-first-hit Monte Carlo radiance, gated to `Rich` if `512` scalar MACs/step move `Portable`).
**Pick up:** after [Plan 0187](../plans/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) and [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) land, when mountains or high-altitude scenes fly inside the cloud shell.
