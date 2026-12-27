# Backlog: Look and light

Lighting, sky, far-field look, exposure and media entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0036`, `0127`, `0167`, `0174`, `0181`, `0182`, `0187`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Black sky with live aerial sun glow after a live setting toggle (`1 off profile`) (owner, 2026-12-19, window `0154`)

In window `0154` Run 3 (`--source ruins --time 17:15 --aerial 50`, still `~/Work/svet-live-archive/owner-stills/plan-0154/0154-p4-black-sky-and-haze-glow.jpg`), changing one profile-tracked setting (`1 off profile` in HUD) turned the entire sky background pitch black (`#000000`) while `sky_aerial`'s forward-scatter sun glow and direct terrain lighting stayed bright. Points to `sky_view_lut` reading zero/NaN or not re-dispatching after a live `RenderSettings` / `Tab` mutation while `sky_on()` and `SKY_AERIAL` remain active.
**Pick up:** sweep every profile-tracked `RenderSettings` row under `sky_on() + SKY_AERIAL` in a headless lavapipe test to reproduce and fix `SkyState` / `composite.wgsl` (still unfixed after `v0.100.0` / [Plan 0158](../plans/done/0158-settings-split-and-expired-arm-removal.md)).

## Projected world-space decals without material-row multiplication (owner, 2026-12-19)

Transient scorch, blood, crack, impact and chalk marks cannot multiply `MaterialTable` rows (`stone x {clean, cracked, charred, bloody}`) or mutate `svet-world` hashes and `bake::Store` blocks. Maintain a bounded ring buffer of oriented world-space decal boxes (`pos, basis, half_extents, pattern_id, albedo/roughness delta, fade`) evaluated in `composite.wgsl` against `hit_pos_in` and `hit_info_in` with zero `svet-world` writes.
**Pick up:** when `voxel-roguelite` combat/destruction or `svet-editor` needs transient surface marks beyond `replace-material` paint.

## Scene look presets and golden-hour atmosphere grade (Archreon, 2026-12-01)

With red-first water absorption ([Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md)), canyon haze (`HAZE_PEAK = 50.0`, [Plan 0154](../plans/done/0154-grand-canyon-strata-relief-and-haze-depth.md)), per-crown foliage variation ([Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md)) shipped and wildflower accents ([Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)) plus humidity haze ([Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)) taken, what remains is per-scene TOML atmosphere/look preset files layered over `ADR-0055` profiles and an optional `4x` angular sun disc for golden-hour aerial backlight.
**Pick up:** owner look window (ripe now; [Plan 0073](../plans/done/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) closed).

## A narrow far-normal band stalls the bake queue (architect, 2026-12-06)

`--far-normal 0,0.01` placed every in-view chunk into `bake/queue/tiers.rs`'s near band and stalled post-pre-roll job opening for 320 frames (`docs/plans/logs/0033.md`, A-1). Unread whether `--far-normal 0,0` (`face` look) stalls past light reach or whether bake tiers should decouple from `--far-normal`.
**Pick up:** next plan touching `bake/queue/tiers.rs`, or immediately if a consumer runs `face` look outdoors.

## A `Uniform` emitter brick gives no light samples (2026-11-13)

`crates/svet-render/src/gpu_world/emitters.rs` (`scan_masks`) extracts `LightSample`s from `Brick::Full` masks only, so an `8x8x8` `Brick::Uniform` made entirely of an emissive material emits zero candidate samples on its exposed faces toward adjacent air bricks.
**Pick up:** before shipping scenes with solid `>= 8^3` emissive blocks or lava pools.

## Per-source indirect light (2026-10-22, reaffirmed 2026-11-04)

Bounce light restricted to chosen sources (torches, campfires, dungeon braziers; headlamp direct-only). `Plan 0058` added `LightFlags::BOUNCE` for analytic list lights; left is a per-emissive-material bounce flag and `ADR-0043`'s probe-channel redesign (including cave-mouth sun bounce).
**Pick up:** when `voxel-roguelite` torches or cave mouths require indirect bounce.

## General gameplay VFX particles and game-HUD compositing hook (owner, 2026-12-19, updated 2026-12-25)

`ADR-0127` Slice 2 covers GPU micro-rubble and projected decals sit above, while games also need general cosmetic particles (sparks, embers, dust puffs, waterfall spray, rain splashes, muzzle flashes) and a documented way to composite custom 2D game UI over `Presenter`. Share one client-side `f32` WGSL compute particle kernel with Tier 3 micro-rubble that collides hundreds of thousands of cosmetic chips and droplets directly against `GpuWorld`'s existing 64-byte brick occupancy bitmasks (`mirror.wgsl`) in the same frame an edit lands (`@mogmek` *Waterfall Dreams* reference, zero `svet-world` writes or determinism cost), fed by a game-writable spawn list, and document a `Presenter` overlay pass in `docs/consumer-guide.md`.
**Pick up:** alongside `ADR-0127` Physics Slice 2 (GPU micro-rubble) or when the playable starter-game example needs gameplay VFX and HUD compositing.

## Water 2: flow-aligned rivers, waterfalls, ripples and cellular fluids (deferred from Plan 0034, 2026-12-21)

[Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) (Water 1) builds static-basin lakes and rivers (`apps/ruins` and `5 cm` Seine) with analytic waves, 4-corner tints, reflection, refraction and underwater fog, while [Plan 0184](../plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) ([ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)) claims rigid-body Archimedes buoyancy, hydrodynamic drag and the lazy toroidal GPU 2D shallow-water heightfield for interactive splash rounds, wakes, shoaling and solid-shoreline reflections (superseding the `[Ring; 32]` sprite sketch). Remaining for Water 2: surface flow vectors aligning wave motion along river channels, sloped water surfaces and vertical waterfall risers with shoreline/impact foam, underwater caustics, and [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) deterministic cellular fluid spreading and levelling.
**Pick up:** ready after [Plan 0184](../plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) / [Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) (Water 1 `0034` and showcase `0146` closed).

## Night Sky Part 2: 3D marched aurora curtain shell after Clouds 1 (deferred from Plan 0037, 2026-12-21)

[Plan 0037](../plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) (Night Sky Part 1) builds flux-conserving stars, procedural Milky Way, phased moon with maria, 3D moonlight shadows, sky bodies, airglow in `sky_view`/`E_sky` and the Purkinje night tint. Deferred to Part 2: the `90–320 km` 3D marched emissive aurora curtain shell (`aurora.wgsl`, quarter-res temporal history reusing [Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md)'s amortised update/reconstruction and cloud-occlusion skip) plus a hemisphere `night_light` map feeding `E_sky` and `cloud_sky`.
**Pick up:** after Clouds 1 ([Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md), [ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md)) lands so aurora shares cloud reconstruction and occlusion cleanly.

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
**Pick up:** alongside [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) / [Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) (froxel shafts + sub-voxel canopy) when tuning backlit forest look.

## Analytical capsule ambient "body shade" for dynamic entities (owner, 2026-12-23)

From the `2026-12-23` `georgevibing/raysynapse` teardown (`docs/body-shade.md`, `body-shade.slang`): `svet-entity` rigs and `svet-physics` bodies cast crisp direct sun shadows (`EntitySunShadow`), yet under overcast sky (`E_sky`) or baked interior light (`bake::Store`) they do not re-bake nearby floor cells and can look slightly floating. Fit a bounded list of bounding capsules from `svet-entity` part extents (collapsing limbs to a single torso capsule past a LOD blend distance), pack a 2D ground-tile bitmask of nearby bodies, and evaluate analytical capsule sky/ambient darkening in `composite.wgsl` (`0` shadow maps, `~0.14 ms` for 8 characters at 1080p in reference).
**Pick up:** when walking characters, rovers or fallen physics props need soft grounding shade in caves or overcast outdoor light.

## Opt-in HDR display output (`Hdr::available`, FP16 scRGB and `paperWhite` HUD, owner, 2026-12-23)

From the `2026-12-23` `georgevibing/raysynapse` teardown (`docs/hdr-display.md`): `svet-render` already shades in linear HDR (`composite_target_hdr.wgsl`, [Plan 0167](../plans/0167-endless-crystal-cave-and-hue-keeping-tone-map.md) hue-keeping tone map, bloom, auto-exposure), yet presents 8-bit SDR only. Add an opt-in `Presenter` output mode (`Hdr::Off | Available | Always`) configuring an FP16 scRGB / extended float surface when the active monitor supports HDR, anchoring diffuse white and the HUD at `paperWhite` (default `203` nits) while bright emissive crystals, fire plumes ([Plan 0181](../plans/0181-volumetric-fire-plumes-and-editor-media-placement.md)), stained glass and sunset skies lift into display headroom, with automatic SDR fallback and a readable `reason` when moving between monitors.
**Pick up:** after [Plan 0167](../plans/0167-endless-crystal-cave-and-hue-keeping-tone-map.md)'s hue-keeping tone map settles or when verifying HDR panels on Windows/Linux/macOS.

## World-space multi-bounce colour bleed (SHARC-style non-neural radiance cache, owner, 2026-12-25)

From the `2026-12-25` `@FrostPunchDev` Neushade reference (`~/Work/svet-live-archive/owner-stills/references/ref-neushade-frostpunchdev-2026-12-25-f{1,3}.jpg`) and NVIDIA's NRC -> SHARC (Spatial Hash Radiance Cache) progression: `bake::Store` (`ADR-0046`, `ADR-0070`, `ADR-0131`) bakes 1-bounce static emissive + chromatic sky visibility and `probe_update.wgsl` (`ADR-0023`) bounces `LIGHT_BOUNCE` analytic list lights only, so bright sunlit floor patches in castle/Notre-Dame naves, canyon overhangs and cave mouths do not bounce diffuse colour (`albedo * E_direct`) onto shadowed walls, ceilings or tumbling `svet-physics` bodies. Skip inline neural MLPs (`coop-vec` hardware lock-in and continuous SGD at-rest weight jitter) and accumulate `albedo * (E_sun * kv + E_store + prev_cache)` in a fixed-size portable WGSL 64-bit `(quantized_pos, normal_octant)` spatial hash table (`~4–16 MiB`, SHARC analog) or a second-bounce `ADR-0023` probe/store feed, freezing converged cells once sample age reaches a steady cap (`STEADY_FREEZE_MASK` rule, `ADR-0082`) and resetting age only on local edits, sun steps or nearby awake `svet-physics` motion.
**Pick up:** alongside [Per-source indirect light](#per-source-indirect-light-2026-10-22-reaffirmed-2026-11-04) when sunlit interiors, cave mouths or dynamic `svet-physics` rooms need multi-bounce diffuse colour bleeding.

## Clouds 2: orographic mountain-coupled cloud seas, ridge uplift and macro-density cascade (owner, 2026-12-25, updated 2026-12-27)

References (`~/Work/svet-live-archive/owner-stills/references/ref-mountain-cloud-sea-{1,2,3}-2026-12-27.jpg` and [`../references/volumetric-cloud-multiple-scattering.md`](../references/volumetric-cloud-multiple-scattering.md)): [Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) (Clouds 1) already renders 3D depth-clipped fly-through cumulus decks that can sit below high-altitude cameras while peaks poke through, yet its slab `[base_m, top_m]` is horizontally uniform so clouds pass straight through ridges instead of reacting to topography. Bind [Plan 0202](../plans/0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md)'s existing `3.13 MiB` `skirt_rings` toroidal `20 km` heightfield (`+0 B` extra texture VRAM) inside `cloud_march.wgsl` to drive: (1) **valley inversion cloud seas** pooling in basins and wrapping around massif flanks; (2) **orographic windward uplift, banner clouds and leeward Foehn evaporation** (`dot(wind_xy, grad_h) > 0` lifts local cloud condensation up windward cliffs and over ridge saddles while `dot(wind_xy, grad_h) < 0` dissolves clouds into wispy leeward tendrils, plus mountain heightfield self-shadowing into the cloud sea); and (3) coarse macro-density cascade + analytic vs Squared-ReLU residual multi-scatter evaluation inside cloud-piercing peaks.
**Pick up:** right after [Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) and [Plans 0202](../plans/0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md)–[0203](../plans/0203-nepal-himalayas-public-domain-dem-world.md) (`--source nepal` Khumbu `4.5 km` relief + `20 km` `skirt_rings`) land.

## Rare transient full-white or full-black sky flash during high-speed turbo flight (owner, 2026-12-26, window 0183)

During `Shift+Ctrl` `32x` (`96 m/s`) turbo flight in `--source beach` (`svet live session 2` Run 1), the sky portion of the viewport rarely flashed pure white or pure black for a moment while terrain stayed intact. Audit `SkyLuts` (`sky_view` / `sky_aerial` camera-altitude or sun-angle parameter edge cases, `0.0 / 0.0` `NaN` propagation into sky pixels, or uninitialized/mid-write LUT bind during rapid altitude transitions) and `AutoExposure` histogram clamping under extreme sky luminance spikes.
**Pick up:** next `svet-render` sky / atmosphere pass (e.g. alongside [Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) or standalone bug spike).

## Grazing-foreshortened ocean wave Nyquist filtering, finite-crest wind chop and nadir near-vs-L1 water transition (owner, 2026-12-27, session 3 Runs 5 & 7)

Observed in `svet live session 3` Run 7 (`--source beach`, `~/Work/svet-live-archive/owner-stills/plan-0200/run7-beach-ocean-wave-moire-and-uniform-stripes.jpg`) and Run 5 (`--source mountains`, `run5-mountains-lake-nadir-faint-circle.jpg`): (1) `liquid_wave_normal` in `crates/svet-render/src/shaders/hit.wgsl` sets `footprint_m = t_s * pixel_angle * voxel_size` without dividing by `|d.z|` (grazing foreshortening on a horizontal water plane), leaving `3–6 m` waves unfiltered at `7–20x` wider grazing pixel footprints (`10–15 m`/px) and producing concentric Nyquist moiré rings out toward the `1 km` horizon; (2) `liquid_params.waves` sums unmodulated infinite-crest 2D plane waves (`cos(k · p - ωt)`), reading as uniform parallel washboard stripes across open water; and (3) looking straight down (`-90 deg` nadir) over deep alpine lakes reveals a faint darker circular disc across the `switch_t[0]` near-mirror vs `L1` coarse water transition. Divide directional wave Nyquist footprints by grazing foreshortening, break infinite crests with directional spread / low-frequency envelope modulation, and match nadir `switch_t[0]` wave/refraction shading smoothly into `L1`.
**Pick up:** ready now as a focused `svet-render` `hit.wgsl` / `liquid.wgsl` water-surface polish pass after [Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) lands.


## Indoor small-aperture cathedral and cavern `bake::Store` Monte-Carlo variance and portal guidance (owner, 2026-12-27, session 4 Run 7)

Observed inside `5 cm` `--source notre-dame` crossing piers (`~/Work/svet-live-archive/owner-stills/plan-0178/s4-run7-notre-dame-pier-bake-noise.jpg`): dark cathedral piers lit primarily through narrow high-contrast clerestory lancets and rose windows exhibit mottled brick-scale `bake::Store` sky-visibility blotches at tier-0 `coarse` (`256` cosine-weighted hemisphere samples) and slow convergence up to `4,096` samples. Beyond [Plan 0204](../plans/0204-bounded-streaming-sync-eviction-and-bake-slots.md)'s `64`-slot `JobLoop` accelerating `256 -> 4,096` refinement, evaluate per-chunk directional sky-portal importance guidance (or low-sample indoor variance-clamped multi-brick smoothing in `bake/smooth.rs`) so dark vaults with small bright window apertures converge cleanly without mottled blotches.
**Pick up:** after [Plan 0204](../plans/0204-bounded-streaming-sync-eviction-and-bake-slots.md) and [Plan 0179](../plans/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md) (`notre-dame` stained glass) land.

## Near-camera sub-voxel procedural micro-relief inside hit voxel faces (owner, 2026-12-27)

At `<= 5–8 m`, `10 cm` and `5 cm` masonry, cobbles, bark and rock ledges already carry true 3D voxel silhouettes, occlusion and live carving without CryEngine-style Silhouette POM (`SilPOM`) extruded triangle shells or their grazing-angle edge swimming (`2026-12-27` `SilPOM` teardown), while `< 2–3 cm` tactile crunch (mortar grooves, chiselled stone pits, bark fissures) is currently shaded via colour/normal layers (`speckle`, `drift`, `octave`, `ramp`, `grain`, `SMOOTH_NORMAL`) with no ray-depth offset. Trial a `Profile::Rich` distance-and-`fwidth`-gated short procedural 3D/triplanar height march (`4–6` steps, `<= 1.5–2.5 cm` inward recess) inside hit opaque voxel faces in `svet-render` (`hit.wgsl` / `light.wgsl`), perturbing local normal, short self-shadow and hit depth strictly inward within the hit voxel's AABB so silhouettes never swim or tear and world storage stays at `10 cm` (`+0 B` `svet-world` / `GpuWorld`).
**Pick up:** alongside [Zoom-gated per-voxel face bevels](#zoom-gated-per-voxel-face-bevels-fwidth-driven-jj3maj-2026-12-23) and `Tileable world-position colour per voxel` (`backlog/next-up.md`) on a close-up material micro-detail exploration window.
