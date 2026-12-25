# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0199.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0036](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) | Weather 1: fall map, rain, snow, puddles, splashes and haze | approved 12-21 | M10, ADR-0031 (proposed). After 0180 (best after 0187 & 0188): `0.2 m` `FallMap`, multi-rate drying, puddles, splashes & haze. +1 flag/row. |
| [0073](0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) | TOML settings file and inspector field table | approved 12-25 | M7, ADR-0058. 3-phase `RenderSettings::FIELDS` TOML layering, `SVET_CONFIG`, `inspect/tree.rs` join & `save`/`reset`. +0 knobs. |
| [0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) | Staged structures, StampPolicy, region, reveal and demolish | approved 12-25 | M7/M8, ADR-0067 (proposed). Wire kind `11`, `.vox` stages & `reveal`/`demolish`; unblocks 0192. +0 knobs. |
| [0085](0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) | Entity variants, holding clips and pool cleanup | approved 12-25 | M6, ADR-0068 (proposed). `u32` hidden/swap/remap variants, word-`28` GPU packing, `Playback::ended` & `MirrorPool` cleanup. +0 knobs. |
| [0110](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) | Post-M10 shader math hot paths and f16 | approved 12-25 | M7/M10, ADR-0088 (proposed). Post-M10 Look: `override TABLE_FADING`, `f32` algebra & capability `SHADER_F16` (`>= 5%` RTX). +0 knobs. |
| [0127](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) | Sub-voxel meadow grass, wildflowers, wind and bending | approved 12-19 | M10, ADR-0129 (proposed). Toroidal sub-brick ring (`5` vs `2.5 cm`), wind & bend. +2 flags. |
| [0166](0166-mountains-with-kilometre-relief.md) | Mountains with kilometre relief | approved 12-19 | M10, World lane after 0188. `1.5 km` relief on 3 clip levels; decides `erosion.rs`/`bound.rs`. +0 knobs. |
| [0167](0167-endless-crystal-cave-and-hue-keeping-tone-map.md) | Endless crystal cave and hue-keeping tone map | approved 12-19 | M2/M7, Look/Demo lane. `--source crystals` stress scene & hue-keeping shoulder (`composite` + `fsr2/tone`). +0 knobs. |
| [0173](0173-opaque-metallic-and-ggx-specular-shading.md) | Opaque metallic and GGX specular shading | approved 12-19 | M2/M10, ADR-0128 (proposed). `Material::metallic` (`LogFile` v6), light-pass `spec` target & `Rich` glossy ray; unblocks 0178. +0 knobs. |
| [0174](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) | Sub-voxel foliage fringes, hanging vines and crown wind | approved 12-19 | M10, ADR-0129 (proposed). After 0127: 3D leaf tufts, hanging vines, crown wind & `Rich` dapple. +1 flag. |
| [0177](0177-notre-dame-5-cm-site-and-gothic-masonry.md) | Notre-Dame 5 cm site and Gothic masonry | approved 12-20 | M7/M10, ADR-0132 (proposed). `--source notre-dame`, Île de la Cité & `33 m`/`69 m` stone shell. +0 knobs. |
| [0178](0178-notre-dame-la-foret-trusses-roof-and-fleche.md) | Notre-Dame La Foret trusses, roof and fleche | approved 12-20 | M7/M10, ADR-0132 (proposed). After 0177 & 0173: walkable 13th-c. oak trusses, `metallic` lead roof & `96 m` 1859 *flèche*. +0 knobs. |
| [0179](0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md) | Notre-Dame stained glass, bespoke sculptures and tour | approved 12-20 | M6/M7/M10, ADR-0132 (proposed). After 0178: CC0 rose/lancet `TRANSLUCENT` glass, shared `.vox` sculptures & `--path notre-dame`. +0 knobs. |
| [0180](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) | Temporal froxel volumetrics, valley fog and shafts | approved 12-20 | M8/M10, ADR-0133 (proposed). Temporal 3D froxels, valley fog, light halos, `MediaVolume`; retires `SkyLuts::shaft` & `wide_open_air`. +1 row/flag. |
| [0181](0181-volumetric-fire-plumes-and-editor-media-placement.md) | Volumetric fire plumes and editor media placement | approved 12-20 | M7/M8, ADR-0133 (proposed). After 0180: blackbody fire & smoke plumes, ceiling deflection, `ThermalEmitter` & editor media. +0 knobs. |
| [0182](0182-storm-fronts-forked-lightning-cave-weather-and-audio.md) | Storm fronts, forked lightning, cave weather and audio | approved 12-21 | M4/M8/M10, ADR-0134 (proposed). After 0036 & 0187: Z-up `StormFront`, 5-stage 3D lightning, megacave `WeatherZone`s & `svet-audio` synth. +0 knobs. |
| [0183](0183-tropical-atoll-coral-lagoon-and-open-ocean.md) | Tropical atoll, coral lagoon and open ocean | approved 12-21 | M7/M10, ADR-0029, 0091. `apps/atoll` (`--source beach`), `1 km` pelagic ocean, karst arches, palms & corals. +0 knobs. |
| [0184](0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) | Water buoyancy, hydrodynamic drag and shallow-water waves | approved 12-21 | M8/M10, ADR-0135 (proposed). Fixed-point `C_b` buoyancy, drag, `svet-sim` wading & lazy `6 MiB` GPU 2D shallow-water waves. +0 knobs. |
| [0186](0186-floating-gpu-and-cpu-timing-hud-with-sparklines.md) | Floating GPU and CPU timing HUD with sparklines | approved 12-22 | M7, ADR-0126. Opt-in collapsible GPU/CPU sparkline cards in `svet-editor`, zero-alloc `CpuStages` & tabular readouts. +0 knobs. |
| [0187](0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) | Volumetric clouds, cirrus and Beer Shadow Map | approved 12-24 | M10, ADR-0030 (proposed). Quarter-res `2x2` cumulus (`Smooth` vs `Voxel`), cirrus, `cloud_sky` LUT & `512^2` BSM; unblocks 0182. +1 flag/row. |
| [0188](0188-whorled-conifer-grammar-and-trunk-collars.md) | Whorled conifer grammar and trunk collars | approved 12-24 | M10, ADR-0091. Headless CPU lane: whorled `grow::conifer`, flat `Tips::Pads`, `WoodDetail` collars/scars across outdoor & ruins. +0 knobs. |
| [0192](0192-posed-entity-baked-and-stamped-into-world.md) | Posed entity baked and stamped into world | approved 12-25 | M6/M7, ADR-0069 (proposed). After 0084 & 0085: integer `svet_entity::bake` stamped via `0084` `StampPolicy::IntoAir`. +0 knobs. |
| [0193](0193-profiler-timeline-viewport-replay-and-log-retention.md) | Profiler timeline viewport replay and log retention | approved 12-25 | M7, ADR-0115, 0124, 0126. After 0186: `320x180` thumb ring, `FramePose` jump, `live/profiles/latest/` & purge chip. +0 knobs. |
| [0194](0194-interior-material-anatomy-in-trees-and-masonry.md) | Interior material anatomy in trees and masonry | approved 12-25 | M8/M10, ADR-0065, 0091, 0127. After 0188: concentric wood rings, rubble-core walls, ragged carve teeth & `debris`. +0 knobs. |
| [0195](0195-off-grid-prop-carving-fracture-and-paging.md) | Off-grid prop carving, fracture and paging | approved 12-25 | M8, ADR-0137 (proposed). Wire kind `12` `CarveBody`, WIT `raycast-body`, seeded fracture, crumbs & `.vxp` paging. +0 knobs. |
| [0196](0196-gpu-micro-rubble-litter-and-contact-events.md) | GPU micro-rubble litter and contact events | approved 12-25 | M8, ADR-0138 (proposed). After 0195: `64K` sleeping GPU chip ring (`5`/`10 cm`), `mirror.wgsl` bounce & post-FSR 2 boxes. +0 knobs. |
| [0197](0197-structural-cantilever-shear-and-cascading-world-crush.md) | Structural cantilever shear and cascading world crush | approved 12-25 | M8, ADR-0139 (proposed). After 0194 & 0195: `45 deg` corbel-cone shear, voxel tree-felling hinge & world impact crush. +0 knobs. |
| [0198](0198-unified-creative-belt-asset-palette-and-chrome.md) | Unified creative belt, asset palette and chrome | draft 12-25 | M7, ADR-0140 (proposed). 9-slot pixel-card belt, `Cursor::Free` drag-to-slot palette, `MMB` eyedropper, `Tab` drawer & `svet-editor` belt parity. +0 knobs. |
<!-- roster:end -->

## Sequence

Current post-`v0.100.0` order as of 2026-12-25 (following [the 2026-12-25 weekly and lean audit](../reviews/2026-12-25-weekly.md), [ADR-0136](../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md), and closed Wave-2 lean plans [`0189`](done/0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md)–[`0191`](done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md)). Closed foundation plans live in [`done/`](done/). Active work runs across five disjoint feature tracks; plans sharing `composite.wgsl`, `shade.wgsl`, `RenderSettings`, `apps/editor/src/app.rs` or `apps/flythrough/src/cli/` serialize within their track while independent CPU/World/Editor lanes run concurrently:

1. **Look, Atmosphere & Sub-Voxel (GPU track — serialize on shaders, `RenderSettings` & GPU lock):**
   - [`0173`](0173-opaque-metallic-and-ggx-specular-shading.md) (metallic & GGX specular; unblocks `0178`) → [`0180`](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) (temporal 3D froxels, retires `SkyLuts::shaft` & `wide_open_air`; unblocks `0181` & `0036`) → [`0187`](0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) (Clouds 1: quarter-res `2x2` cumulus, cirrus, `cloud_sky` & `512^2` BSM; unblocks `0182`) → [`0036`](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) (Weather 1: `0.2 m` `FallMap`, rain/snow, puddles, wetness) → [`0182`](0182-storm-fronts-forked-lightning-cave-weather-and-audio.md) (Weather 2: storm fronts, 3D forked lightning, cave `WeatherZone`s & `svet-audio` `WeatherSynth`) and [`0181`](0181-volumetric-fire-plumes-and-editor-media-placement.md) (volumetric fire plumes & editor media placement).
   - [`0167`](0167-endless-crystal-cave-and-hue-keeping-tone-map.md) (`--source crystals` & hue-keeping tone map) and [`0127`](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) → [`0174`](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) (sub-voxel meadow grass, wildflowers, wind & foliage fringes; shares `RenderSettings::wind` with `0036`/`0182`).
   - Tail shader pass once M10 Look settles: [`0110`](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) (`override TABLE_FADING`, `f32` hot-path algebra & capability `SHADER_F16` evaluation, `+0` knobs).
2. **Headless CPU World, Flora & Biomes:**
   - [`0188`](0188-whorled-conifer-grammar-and-trunk-collars.md) (whorled conifers, `Tips::Pads` & `WoodDetail` collars/scars) → [`0194`](0194-interior-material-anatomy-in-trees-and-masonry.md) (bark/sapwood/heartwood wood rings, ashlar-over-rubble-core masonry, ragged teeth & `debris` rows) and [`0166`](0166-mountains-with-kilometre-relief.md) (`1.5 km` alpine mountains & timberlines).
   - [`0183`](0183-tropical-atoll-coral-lagoon-and-open-ocean.md) (`apps/atoll` `--source beach` coral lagoon & `1 km` pelagic ocean; pairs with `0184` wading & shallow waves).
3. **Physics, Stamping & Entities:**
   - [`0184`](0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) (fixed-point `C_b` Archimedes buoyancy, drag, `svet-sim` wading/swimming & lazy `6 MiB` GPU shallow-water waves).
   - [`0195`](0195-off-grid-prop-carving-fracture-and-paging.md) (`Op::CarveBody` wire kind `12`, WIT `raycast-body`, seeded impact fracture, `RubbleBurst`/`ContactEvent` sinks & `.vxp` prop paging) → [`0196`](0196-gpu-micro-rubble-litter-and-contact-events.md) (`64K` sleeping GPU micro-rubble ring & post-FSR 2 3D box litter) and [`0197`](0197-structural-cantilever-shear-and-cascading-world-crush.md) (`45 deg` corbel-cone cantilever shear, voxel tree-felling hinge & cascading world-impact crush).
   - [`0084`](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) (`StampPolicy` wire kind `11`, `.vox` stages, `reveal`/`demolish`) + [`0082`](done/0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md) (per-part scale, closed) → [`0085`](0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) (entity variants & `Hold` clips) → [`0192`](0192-posed-entity-baked-and-stamped-into-world.md) (`svet_entity::bake` stamped via `0084` `StampPolicy::IntoAir`).
4. **Notre-Dame `5 cm` Flagship (`apps/notre-dame`):**
   - [`0177`](0177-notre-dame-5-cm-site-and-gothic-masonry.md) (Slice 1: Île de la Cité site & Gothic stone shell) → [`0178`](0178-notre-dame-la-foret-trusses-roof-and-fleche.md) (Slice 2: *"La Forêt"* oak trusses, `metallic` lead roof & `96 m` *flèche*; requires `0177` + `0173`) → [`0179`](0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md) (Slice 3: CC0 stained glass, `.vox` sculptures & `--path notre-dame`).
5. **Tools, Editor & Config:**
   - [`0186`](0186-floating-gpu-and-cpu-timing-hud-with-sparklines.md) (floating GPU/CPU sparkline Timing HUD & tabular readouts) → [`0193`](0193-profiler-timeline-viewport-replay-and-log-retention.md) (after `0186`: `Profiler` `320x180` thumbnail ring, `Jump viewport to frame`, `live/profiles/latest/` & purge chip) → [`0198`](0198-unified-creative-belt-asset-palette-and-chrome.md) (unified 9-slot creative belt, `Cursor::Free` drag-to-slot asset palette, `MMB` eyedropper, free-fly `Tab` drawer & `svet-editor` belt parity) → [`0073`](0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) (`settings.toml` joined to `inspect/tree.rs`).

## Conventions

- One plan per milestone slice, numbered when drafted, never reserved ahead.
- A row carries at most two sentences of live constraint. What landed and why belongs in the
  plan file.
- A closed plan leaves this file; `done/` records it.
- One sequence, replaced when the order changes. The next free number is a number.
- The file stays under 2,000 words (owner, 2026-12-04).
