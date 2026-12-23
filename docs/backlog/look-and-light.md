# Backlog: Look and light

Lighting, sky, far-field look, exposure and media entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0127`, `0167`, `0173`, `0174`, `0180`, `0181`, `0036`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Black sky with live aerial sun glow after a live setting toggle (`1 off profile`) (owner, 2026-12-19, window `0154`)

In window `0154` Run 3 (`--source ruins --time 17:15 --aerial 50`, still `~/Work/svet-live-archive/owner-stills/plan-0154/0154-p4-black-sky-and-haze-glow.jpg`), changing one profile-tracked setting (`1 off profile` in HUD) turned the entire sky background pitch black (`#000000`) while `sky_aerial`'s forward-scatter sun glow and direct terrain lighting stayed bright. Points to `sky_view_lut` reading zero/NaN or not re-dispatching after a live `RenderSettings` / `Tab` mutation while `sky_on()` and `SKY_AERIAL` remain active.
**Pick up:** sweep every profile-tracked `RenderSettings` row under `sky_on() + SKY_AERIAL` in a headless lavapipe test to reproduce and fix `SkyState` / `composite.wgsl` before `v0.99.0` (or alongside [Plan 0158](../plans/done/0158-settings-split-and-expired-arm-removal.md)).

## Far-field contact GTAO with plane-distance bilateral filter (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`shaders/Ao.fragmentshader`, `Lighting.fragmentshader` `FilterAmbientOcclusion`): horizon-based screen-space GTAO over the hit buffer, filtered by a `4x4` bilateral kernel weighted by `dot(N, Ns)^16` and plane distance `|dot(Delta, N)| / (2 * PixelFootprint)` so 90-degree voxel corners stay crisp. Gated to far or unbaked pixels past `r_full`, it adds canyon crevice grounding with zero `svet-world` or `LightStore` changes; evaluate half-res (`2x2`) AO with a `3x3` depth-weighted bilateral upsample (cut SSAO `1.60 -> 0.55 ms` at near-identical quality in `corporateshark/lightweightvk_ai` `3171f15`).
**Pick up:** after [Plan 0156](../plans/done/0156-unified-3d-sun-walk-and-static-normals.md) lands, if far cliffs still want stronger local crevice grounding.

## Projected world-space decals without material-row multiplication (owner, 2026-12-19)

Transient scorch, blood, crack, impact and chalk marks cannot multiply `MaterialTable` rows (`stone x {clean, cracked, charred, bloody}`) or mutate `svet-world` hashes and `bake::Store` blocks. Maintain a bounded ring buffer of oriented world-space decal boxes (`pos, basis, half_extents, pattern_id, albedo/roughness delta, fade`) evaluated in `composite.wgsl` against `hit_pos_in` and `hit_info_in` with zero `svet-world` writes.
**Pick up:** when `voxel-roguelite` combat/destruction or `svet-editor` needs transient surface marks beyond `replace-material` paint.

## Scene look presets and golden-hour atmosphere grade (Archreon, 2026-12-01)

Archreon's look leans heavily on per-scene atmosphere presets: golden-hour aerial backlight, a 4x angular sun disc option, five wildflower accent hues (paired with Plan 0127), water absorbing red first (Plan 0034), and one look file per scene layered over `ADR-0055` profiles (Plan 0073). Per-crown foliage shade variation landed in [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md); canyon haze peak (`HAZE_PEAK = 50.0`) landed in [Plan 0154](../plans/done/0154-grand-canyon-strata-relief-and-haze-depth.md) (humidity driver stays open for [Plan 0036](../plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)).
**Pick up:** owner look window once `0073` lands.

## A fallback's mean can take a store pixel's light (architect, 2026-12-07)

`temporal.wgsl` sums reprojected taps' accumulated values without checking pixel kind (`moments.w`), so a translucent or entity border pixel can inherit a neighbouring baked-store face's value after a pan (far records and the removed field surface no longer carry it). No defect has been observed on screen.
**Pick up:** only if a held tint appears beside a moving entity or glass border.

## A narrow far-normal band stalls the bake queue (architect, 2026-12-06)

`--far-normal 0,0.01` placed every in-view chunk into `bake/queue/tiers.rs`'s near band and stalled post-pre-roll job opening for 320 frames (`docs/plans/logs/0033.md`, A-1). Unread whether `--far-normal 0,0` (`face` look) stalls past light reach or whether bake tiers should decouple from `--far-normal`.
**Pick up:** next plan touching `bake/queue/tiers.rs`, or immediately if a consumer runs `face` look outdoors.

## A parent's sky mean mixes covered and open faces (Plan 0124 Phase 7, 2026-12-05)

A parent record and chunk summary store one directional sky mean, mixing roof-top open faces with dark ceiling/floor faces underneath (`COVER_CAP` bounds the leak, leaving rooms dim until baked). Splitting covered vs open directional means requires a store-record format ADR.
**Pick up:** only if unbaked dim rooms bother the eye after [Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md).

## A second of settling after a turn: FSR 2's history (owner, 2026-11-26)

After a 60-degree turn (`clip S`, Plan 0104), geometric outline pixels take ~1 s to settle under FSR 2 (`22.05` levels mean change vs `0.007` without upscaler). Needs a diagnostic reading across `RenderScale` 1 vs 2 and turn-triggered FSR 2 history reset before designing any cut.
**Pick up:** if named in a live window after `0153` and `0156`.

## The exposure at a pit's mouth, and how dug interiors should look (owner, 2026-11-20, 2026-12-04)

Looking down a freshly dug forest pit (`2026-11-27-pit-mouth-exposure.png`), auto-exposure brightened upper tunnel walls around a dark bottom; the owner prefers dug interiors darker than true physical aperture. Since `2026-12-04`, `ADR-0033` uses partial (`0.5`) eye compensation.
**Pick up:** re-check pit-mouth exposure in a window under current partial compensation before drafting any concavity/metering adjustment.

## A black band between the forest canopy and the sky, seen from 20 m up (2026-11-26, 2026-12-06)

Seen at 20 m above the sunset forest (`logs/0093.md` candidate 9) and over the carved canyon horizon (`logs/0123.md`). Unattributed between residency edge, far-normal band and sky horizon term.
**Pick up:** re-check after Plan `0156` merges (`0153` and `0154` closed); run a horizon term-split strip if still visible.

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

[Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) (Water 1) builds static-basin lakes and rivers (`apps/ruins` and `5 cm` Seine) with analytic waves, 4-corner tints, reflection, refraction and underwater fog, while [Plan 0184](../plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) ([ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md), `draft`) claims rigid-body Archimedes buoyancy, hydrodynamic drag and the lazy toroidal GPU 2D shallow-water heightfield for interactive splash rounds, wakes, shoaling and solid-shoreline reflections (superseding the `[Ring; 32]` sprite sketch). Remaining for Water 2: surface flow vectors aligning wave motion along river channels, sloped water surfaces and vertical waterfall risers with shoreline/impact foam, underwater caustics, and [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) deterministic cellular fluid spreading and levelling.
**Pick up:** after Water 1 (`Plan 0034`) closes and `Plan 0146` showcase ships (alongside Clouds 1 / Physics fluid coupling).

## Night Sky Part 2: 3D marched aurora curtain shell after Clouds 1 (deferred from Plan 0037, 2026-12-21)

[Plan 0037](../plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) (Night Sky Part 1) builds flux-conserving stars, procedural Milky Way, phased moon with maria, 3D moonlight shadows, sky bodies, airglow in `sky_view`/`E_sky` and the Purkinje night tint. Deferred to Part 2: the `90–320 km` 3D marched emissive aurora curtain shell (`aurora.wgsl`, quarter-res temporal history reusing Clouds 1's amortised update/reconstruction and cloud-occlusion skip) plus a hemisphere `night_light` map feeding `E_sky` and `cloud_sky`.
**Pick up:** after Clouds 1 ([ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md)) lands so aurora shares cloud reconstruction and occlusion cleanly.

## Thin exterior wall bright floor seam from 8-voxel brick-straddling interpolation (owner, 2026-12-21, window `0176`)

Observed during Plan `0176` Phase 4 re-check pass (`~/Work/svet-live-archive/owner-stills/plan-0176/0176-p4-recheck-pass-wall-seam.jpg`, pre-existing and independent of Plan `0176`): along the outer castle church aisles where an `8`-voxel `bake::Store` brick straddles a thin exterior wall, `store_read.wgsl`'s 2x2 bilinear cell interpolation blends bright outside sky visibility from the exterior side of the wall onto the interior floor margin, leaving a thin bright seam along the wall base.
**Pick up:** next `bake::Store` light-leak or interior-boundary pass (visibility/occlusion-gated tap rejection or `4`-voxel cell fallback on exterior-straddling bricks).

## Clouds 1: volumetric cumulus shell, high-altitude cirrus and live sky controls (owner, 2026-12-22, updated 2026-12-23)

Redraft [ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md) against the post-`0156`/`0180` render pipeline as Clouds 1: quarter-res temporally reconstructed ray-marched cloud shell paired with an analytic/thin high-altitude **cirrus layer** (`cirrus_coverage`, `cirrus_optical_depth`; target look for wind-streaked radial cirrus mares'-tails over warm sun-lit / shadowed low cumulus puffs reflected in lake water: `~/Work/svet-live-archive/owner-stills/references/ref-alpine-glacial-lake-cirrus-2026-12-22.jpg`) and live `Tab` menu / `svet-editor` Inspector sliders (`cloud coverage`, `density`, `base m`, `thickness m`, `wind speed`, `wind direction`, `cirrus coverage`, `cirrus optical depth`, plus aerial perspective / haze) coupled to [Plan 0036](../plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)'s `WeatherCycle`. From the `@BrandynShips` Three.js/WebGPU + Takram/Nubis day-cycle reference (`2026-12-23`, `~/Work/svet-live-archive/owner-stills/references/ref-clouds-weather-brandynships-2026-12-23-f{1,2,3,4}.jpg`), incorporate three upgrades over the 2026-10-22 `ADR-0030` draft: (1) upgrade the 1-channel `r32float` ground shadow map to a multi-channel **Beer Shadow Map (`rgba16float`, front depth + extinction + optical-depth depth)** so `sky_aerial` / [Plan 0180](../plans/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) froxels cast sky-scale crepuscular rays, tall anvils shadow lower cloud decks, and [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) kilometre-relief peaks receive altitude-accurate shadows (while baked `E_sky` keeps ground shadows softly sky-lit rather than harsh black); (2) support **multi-archetype vertical profiles** extending storm cells up to `~8–10 km` cumulonimbus anvil ceilings with weather-map height bounds (empty-altitude skip over fair-weather sky); and (3) apply **transmittance-weighted depth aerial perspective** (`sky_transmittance` + `sky_aerial`) on clouds and `cloud_sky` hemisphere coupling into `E_sky`, clamping low-angle sunset forward-scatter saturation. Also evaluate a **voxel-stepped cumulus geometry mode** (`@jj3maj` *Infinite* landscape reference, `2026-12-23`) pairing coarse voxel-quantized cloud silhouettes with full volumetric multi-scattering, sunset rim-lit undersides and distant rain/virga shafts so clouds stay visually cohesive with voxel horizons.
**Pick up:** Look track after [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) and ahead of Weather 1 ([Plan 0036](../plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)) and Weather 2 ([Plan 0182](../plans/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)).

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
