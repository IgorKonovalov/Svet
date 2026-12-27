# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0204.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0036](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) | Weather 1: fall map, rain, snow, puddles, splashes and haze | approved 12-21 | M10, ADR-0031 (proposed). After 0180 (best after 0187 & 0188): `0.2 m` `FallMap`, multi-rate drying, puddles, splashes & haze. +1 flag/row. |
| [0110](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) | Post-M10 shader math hot paths and f16 | approved 12-25 | M7/M10, ADR-0088 (proposed). Post-M10 Look: `override TABLE_FADING`, `f32` algebra & capability `SHADER_F16` (`>= 5%` RTX). +0 knobs. |
| [0127](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) | Sub-voxel meadow grass, wildflowers, wind and bending | approved 12-19 | M10, ADR-0129 (proposed). Toroidal sub-brick ring (`5` vs `2.5 cm`), wind & bend. +2 flags. |
| [0167](0167-endless-crystal-cave-and-hue-keeping-tone-map.md) | Endless crystal cave and hue-keeping tone map | approved 12-19 | M2/M7, Look/Demo lane. `--source crystals` stress scene & hue-keeping shoulder (`composite` + `fsr2/tone`). +0 knobs. |
| [0174](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) | Sub-voxel foliage fringes, hanging vines and crown wind | approved 12-19 | M10, ADR-0129 (proposed). After 0127: 3D leaf tufts, hanging vines, crown wind & `Rich` dapple. +1 flag. |
| [0178](0178-notre-dame-la-foret-trusses-roof-and-fleche.md) | Notre-Dame La Foret trusses, roof and fleche | approved 12-20 | M7/M10, ADR-0132. Ready (0177 & 0173 closed): walkable 13th-c. oak trusses, `metallic` lead roof & `96 m` 1859 *flèche*. +0 knobs. |
| [0179](0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md) | Notre-Dame stained glass, bespoke sculptures and tour | approved 12-20 | M6/M7/M10, ADR-0132. After 0178: CC0 rose/lancet `TRANSLUCENT` glass, shared `.vox` sculptures & `--path notre-dame`. +0 knobs. |
| [0181](0181-volumetric-fire-plumes-and-editor-media-placement.md) | Volumetric fire plumes and editor media placement | approved 12-20 | M7/M8, ADR-0133 (proposed). After 0180: blackbody fire & smoke plumes, ceiling deflection, `ThermalEmitter` & editor media. +0 knobs. |
| [0182](0182-storm-fronts-forked-lightning-cave-weather-and-audio.md) | Storm fronts, forked lightning, cave weather and audio | approved 12-21 | M4/M8/M10, ADR-0134 (proposed). After 0036 & 0187: Z-up `StormFront`, 5-stage 3D lightning, megacave `WeatherZone`s & `svet-audio` synth. +0 knobs. |
| [0184](0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) | Water buoyancy, hydrodynamic drag and shallow-water waves | approved 12-21 | M8/M10, ADR-0135 (proposed). Fixed-point `C_b` buoyancy, drag, `svet-sim` wading & lazy `6 MiB` GPU 2D shallow-water waves. +0 knobs. |
| [0187](0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) | Volumetric clouds, cirrus and Beer Shadow Map | approved 12-24 | M10, ADR-0030 (proposed). Quarter-res `2x2` cumulus (`Smooth` vs `Voxel`), cirrus, `cloud_sky` LUT & `512^2` BSM; unblocks 0182. +1 flag/row. |
| [0195](0195-off-grid-prop-carving-fracture-and-paging.md) | Off-grid prop carving, fracture and paging | approved 12-25 | M8, ADR-0137 (proposed). Wire kind `12` `CarveBody`, WIT `raycast-body`, seeded fracture, crumbs & `.vxp` paging. +0 knobs. |
| [0196](0196-gpu-micro-rubble-litter-and-contact-events.md) | GPU micro-rubble litter and contact events | approved 12-25 | M8, ADR-0138 (proposed). After 0195: `64K` sleeping GPU chip ring (`5`/`10 cm`), `mirror.wgsl` bounce & post-FSR 2 boxes. +0 knobs. |
| [0197](0197-structural-cantilever-shear-and-cascading-world-crush.md) | Structural cantilever shear and cascading world crush | approved 12-25 | M8, ADR-0139 (proposed). After 0194 & 0195: `45 deg` corbel-cone shear, voxel tree-felling hinge & world impact crush. +0 knobs. |
| [0199](0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md) | Tree habits, broadleaf scaffolds and Specimens inspector | approved 12-26 | M7/M10, ADR-0141 (proposed). After 0188/0166/0183/0194 (& 0198): `apps/flora`, 7 tree `Habit`s, broadleaf scaffolds, dorsal roots & editor `Specimens` tab. +0 knobs. |
| [0200](0200-undergrowth-boulders-driftwood-and-fungal-biomes.md) | Undergrowth, boulders, driftwood and fungal biomes | approved 12-26 | M10, ADR-0141 (proposed). After 0199: 4-tier `10 cm` undergrowth, `StoneField` boulders/scree, driftwood, woodland fungi & `20-40 m` fungal `Regions` kind. +0 knobs. |
| [0201](0201-five-level-far-clipmap-and-mesh-pool-eviction.md) | Five-level far clipmap and MeshPool eviction | approved 12-26 | M5/M10, ADR-0142 (proposed). `CLIP_LEVELS 3->5` (`~4.1 km` at `10 cm`, `~2.05 km` at `5 cm`), pixel-footprint `r_clip` & `MeshPool` eviction `<= 0.72 GB`. +0 knobs. |
| [0202](0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md) | Toroidal heightfield far skirt to twenty kilometres | approved 12-26 | M5/M10, ADR-0142 (proposed). After 0201: `4..20 km` 2.5D toroidal skirt (`< 4 MiB`, `< 0.30 ms` RTX), `sky_aerial` `0..32 km`, deep water & `0187` BSM. +0 knobs. |
| [0203](0203-nepal-himalayas-public-domain-dem-world.md) | Nepal Himalayas public-domain DEM world | approved 12-26 | M7/M10, ADR-0142 & 0141 (proposed). After 0187, 0200 & 0202: `apps/nepal` (`--source nepal`), `<= 320 KiB` NASADEM Khumbu tile, `10 cm` crags/tarns & `20 km` peaks. +0 knobs. |
<!-- roster:end -->

## Sequence

Current post-`v0.100.0` order as of 2026-12-25 (following [the 2026-12-25 weekly and lean audit](../reviews/2026-12-25-weekly.md), [ADR-0136](../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md), and closed Wave-2 lean plans [`0189`](done/0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md)–[`0191`](done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md)). Closed foundation plans live in [`done/`](done/). Active work runs across five disjoint feature tracks; plans sharing `composite.wgsl`, `shade.wgsl`, `RenderSettings`, `apps/editor/src/app.rs` or `apps/flythrough/src/cli/` serialize within their track while independent CPU/World/Editor lanes run concurrently:

1. **Look, Atmosphere & Sub-Voxel (GPU track — serialize on shaders, `RenderSettings` & GPU lock):**
   - [`0173`](done/0173-opaque-metallic-and-ggx-specular-shading.md) (metallic & GGX specular; unblocks `0178`) → [`0180`](done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) (temporal 3D froxels, retires `SkyLuts::shaft` & `wide_open_air`; unblocks `0181` & `0036`) → [`0187`](0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) (Clouds 1: quarter-res `2x2` cumulus, cirrus, `cloud_sky` & `512^2` BSM; unblocks `0182`) → [`0036`](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) (Weather 1: `0.2 m` `FallMap`, rain/snow, puddles, wetness) → [`0182`](0182-storm-fronts-forked-lightning-cave-weather-and-audio.md) (Weather 2: storm fronts, 3D forked lightning, cave `WeatherZone`s & `svet-audio` `WeatherSynth`) and [`0181`](0181-volumetric-fire-plumes-and-editor-media-placement.md) (volumetric fire plumes & editor media placement).
   - [`0167`](0167-endless-crystal-cave-and-hue-keeping-tone-map.md) (`--source crystals` & hue-keeping tone map) and [`0127`](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) → [`0174`](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) (sub-voxel meadow grass, wildflowers, wind & foliage fringes; shares `RenderSettings::wind` with `0036`/`0182`).
   - Tail shader pass once M10 Look settles: [`0110`](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) (`override TABLE_FADING`, `f32` hot-path algebra & capability `SHADER_F16` evaluation, `+0` knobs).
2. **Headless CPU World, Flora & Biomes:**
   - [`0188`](done/0188-whorled-conifer-grammar-and-trunk-collars.md) (whorled conifers, gnarled pine scaffolds & `WoodDetail` collars/scars, closed) → [`0194`](done/0194-interior-material-anatomy-in-trees-and-masonry.md) (bark/sapwood/heartwood wood rings, ashlar-over-rubble-core masonry, ragged teeth & `debris` rows, closed) and [`0166`](done/0166-mountains-with-kilometre-relief.md) (`1.5 km` alpine mountains & timberlines, closed).
   - [`0183`](done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md) (`apps/atoll` `--source beach` coral lagoon & `1 km` pelagic ocean, closed; pairs with `0184` wading & shallow waves).
   - Procedural flora/geology refresh & variety pass once `0188`, `0166`, `0183` and `0194` merge: [`0199`](0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md) (`apps/flora`, 7 ecological tree `Habit`s, multi-leader broadleaf scaffolds, dorsal buttress roots, palm/coral refresh & `svet-editor` `Specimens` live inspector tab) → [`0200`](0200-undergrowth-boulders-driftwood-and-fungal-biomes.md) (4-tier `10 cm` undergrowth, `StoneField` boulders/scree, shoreline driftwood, woodland fungi & sixth `Regions` `20–40 m` `FungalGrove` biome).
   - Multi-kilometre far horizon & `1:1` DEM Himalayas ([ADR-0142](../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md); serialize `0201`–`0202` on `svet-render` shaders): [`0201`](0201-five-level-far-clipmap-and-mesh-pool-eviction.md) (Tier 1: `CLIP_LEVELS 3 -> 5` out to `4.1 km` / `2.05 km`, pixel-footprint `r_clip` & `MeshPool` eviction `<= 0.72 GB`) → [`0202`](0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md) (Tier 2: `4..20 km` 2.5D toroidal heightfield skirt `< 4 MiB` / `< 0.30 ms`, `sky_aerial` `0..32 km` & `0187` BSM hook) → [`0203`](0203-nepal-himalayas-public-domain-dem-world.md) (after `0187`, `0200` & `0202`: `apps/nepal` `--source nepal` Khumbu NASADEM `<= 320 KiB`, `10 cm` crags/seracs/tarns/moraines & `20 km` `8,500 m` peaks).
3. **Physics, Stamping & Entities:**
   - [`0184`](0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) (fixed-point `C_b` Archimedes buoyancy, drag, `svet-sim` wading/swimming & lazy `6 MiB` GPU shallow-water waves).
   - [`0195`](0195-off-grid-prop-carving-fracture-and-paging.md) (`Op::CarveBody` wire kind `12`, WIT `raycast-body`, seeded impact fracture, `RubbleBurst`/`ContactEvent` sinks & `.vxp` prop paging) → [`0196`](0196-gpu-micro-rubble-litter-and-contact-events.md) (`64K` sleeping GPU micro-rubble ring & post-FSR 2 3D box litter) and [`0197`](0197-structural-cantilever-shear-and-cascading-world-crush.md) (`45 deg` corbel-cone cantilever shear, voxel tree-felling hinge & cascading world-impact crush).
   - [`0084`](done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) (`StampPolicy` wire kind `11`, `.vox` stages, `reveal`/`demolish`, closed) + [`0082`](done/0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md) (per-part scale, closed) → [`0085`](done/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) (entity variants & `Hold` clips, closed) → [`0192`](done/0192-posed-entity-baked-and-stamped-into-world.md) (`svet_entity::bake` stamped via `0084` `StampPolicy::IntoAir`).
4. **Notre-Dame `5 cm` Flagship (`apps/notre-dame`):**
   - [`0177`](done/0177-notre-dame-5-cm-site-and-gothic-masonry.md) (Slice 1: Île de la Cité site & Gothic stone shell, closed) → [`0178`](0178-notre-dame-la-foret-trusses-roof-and-fleche.md) (Slice 2: *"La Forêt"* oak trusses, `metallic` lead roof & `96 m` *flèche*; ready) → [`0179`](0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md) (Slice 3: CC0 stained glass, `.vox` sculptures & `--path notre-dame`).
5. **Tools, Editor & Config:**
   - [`0186`](done/0186-floating-gpu-and-cpu-timing-hud-with-sparklines.md) (floating GPU/CPU sparkline Timing HUD & tabular readouts) → [`0193`](done/0193-profiler-timeline-viewport-replay-and-log-retention.md) (after `0186`: `Profiler` `320x180` thumbnail ring, `Jump viewport to frame`, `live/profiles/latest/` & purge chip) → [`0073`](done/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) (`settings.toml` joined to `inspect/tree.rs`, closed) → [`0198`](done/0198-unified-creative-belt-asset-palette-and-chrome.md) (unified 9-slot creative belt, `Cursor::Free` drag-to-slot asset palette, `MMB` eyedropper, free-fly `Tab` drawer & `svet-editor` belt parity).

## Conventions

- One plan per milestone slice, numbered when drafted, never reserved ahead.
- A row carries at most two sentences of live constraint. What landed and why belongs in the
  plan file.
- A closed plan leaves this file; `done/` records it.
- One sequence, replaced when the order changes. The next free number is a number.
- The file stays under 2,000 words (owner, 2026-12-04).
