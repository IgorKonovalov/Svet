# Backlog

Active index of parked ideas, questions and owed follow-ups (dates in 2026). Full entries live in [`docs/backlog/`](backlog/) by area; cold ideas with no near use live in [`backlog-archive.md`](backlog-archive.md).

- **Keep this index under 3,000 words.** Write the full entry (under ~10 lines: context, mechanism, pick-up condition) in [`backlog/<area>.md`](backlog/) and add one pointer row here. Readings go in `docs/nfr/` or `docs/plans/logs/`.
- **An entry leaves when a plan or ADR takes it.** List it under [Taken by open plans and ADRs](#taken-by-open-plans-and-adrs) while open; delete both when the plan closes.
- **Cold ideas move to [`backlog-archive.md`](backlog-archive.md)** under a dated heading; move an archived entry back before picking it up.

| Area | File | Scope |
|---|---|---|
| [Next up](#next-up) | [`backlog/next-up.md`](backlog/next-up.md) | Ripe items whose pick-up condition is met |
| [Look and light](#look-and-light) | [`backlog/look-and-light.md`](backlog/look-and-light.md) | Sky, exposure, media volumes, multi-bounce GI |
| [Performance and the frame](#performance-and-the-frame) | [`backlog/performance-and-frame.md`](backlog/performance-and-frame.md) | 300+ entity BVH, porous >1 km raster, bake feed, startup |
| [World, streaming and structures](#world-streaming-and-structures) | [`backlog/world-and-streaming.md`](backlog/world-and-streaming.md) | Physics 2–6, >1 km octaves, biomes, drainage, saves |
| [Entities](#entities) | [`backlog/entities.md`](backlog/entities.md) | Walkable-grid AI pathfinding, blend trees, 32-part rigs |
| [Tooling, tests and process](#tooling-tests-and-process) | [`backlog/tooling-and-process.md`](backlog/tooling-and-process.md) | CI lavapipe, `svet-dst`, fuzz/Miri, `crates.io`, M7 debug lines |
| [Close-review leftovers, by plan](#close-review-leftovers-by-plan) | [`backlog/close-review-leftovers.md`](backlog/close-review-leftovers.md) | Live non-blocking close-review items by closed plan |
| [Later apps](#later-apps) | [`backlog/later-apps.md`](backlog/later-apps.md) | Editor sculpting brushes, `svet-assets` glTF/OBJ, `svet-net` M9 |

## Taken by open plans and ADRs

- **Mountains with `1.5 km` relief, spatial-hash dithered snowlines and `erosion.rs`/`bound.rs` decision**: [Plan 0166](plans/0166-mountains-with-kilometre-relief.md).
- **Tropical atoll, white-sand motus, 3D karst sea-stacks, submerged coral arches, coconut palms and `1 km` pelagic ocean (`apps/atoll`, `--source beach`)**: [Plan 0183](plans/0183-tropical-atoll-coral-lagoon-and-open-ocean.md).
- **Endless 7-hue crystal cave scene and hue-keeping luminance-shoulder tone map**: [Plan 0167](plans/0167-endless-crystal-cave-and-hue-keeping-tone-map.md).
- **Opaque `Material::metallic`, NDF-filtered GGX `spec` target and `Rich` glossy reflection march ([ADR-0128](adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md))**: [Plan 0173](plans/0173-opaque-metallic-and-ggx-specular-shading.md).
- **Near-camera toroidal GPU sub-voxel vegetation ring (`5 cm` vs `2.5 cm`), meadow wildflowers, wind, entity bending, 3D canopy leaf fringes, hanging vines and crown wind ([ADR-0129](adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md))**: [Plan 0127](plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) and [Plan 0174](plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md).
- **Post-M10 shader math, capability `SHADER_F16` ([ADR-0088](adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md)) and `override TABLE_FADING` specialization**: [Plan 0110](plans/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md).
- **Weather 1 (`0.2 m` `FallMap`, rain/snow, multi-rate drying, puddles, splashes & humidity haze, [ADR-0031](adrs/0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md)) and Weather 2 (Z-up moving `StormFront`s, 5-stage 3D forked lightning, megacave `WeatherZone`s & procedural `svet-audio` `WeatherSynth`, [ADR-0134](adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md))**: [Plan 0036](plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) and [Plan 0182](plans/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md).
- **Settings TOML file (`SVET_CONFIG`), `inspect/tree.rs` join & `save`/`reset`** ([Plan 0073](plans/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md)); **per-part squash/stretch ([ADR-0064](adrs/0064-a-parts-scale-is-per-axis-in-its-own-frame-and-moves-its-childrens-pivots-not-their-shapes.md)), staged structures + wire kind `11` `StampPolicy` + `foundation` ([ADR-0067](adrs/0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md)), entity variants + `MirrorPool::queue` cleanup ([ADR-0068](adrs/0068-an-entitys-variants-are-recipes-in-its-model-a-volume-per-part-and-a-palette-per-variant-picked-per-instance.md)), and posed entity world bake via `IntoAir` ([ADR-0069](adrs/0069-a-posed-entity-enters-the-world-as-a-baked-prefab-clipped-to-air-through-the-stamp-op.md))**: [0082](plans/0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md), [0084](plans/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md), [0085](plans/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) and [0192](plans/0192-posed-entity-baked-and-stamped-into-world.md).
- **Real-world water Archimedes buoyancy at `C_b`, quadratic hydrodynamic drag, `svet-sim` wading/swimming and lazy toroidal GPU 2D shallow-water waves** ([ADR-0135](adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)): [Plan 0184](plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md). Physics Slices 2–6 and **chunk-scale cellular dynamics** ([ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)) follow on the Physics track (`backlog/world-and-streaming.md`).
- **Pre-fire Notre-Dame de Paris `5 cm` flagship showcase (`apps/notre-dame`: Île de la Cité, Gothic stone shell, walkable *"La Forêt"* oak trusses, `96 m` *flèche*, CC0 orthophoto stained glass and shared `.vox` sculptures)** ([ADR-0132](adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md)): [Plans 0177](plans/0177-notre-dame-5-cm-site-and-gothic-masonry.md)–[0179](plans/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md).
- **Local participating media (temporal world-meter 3D froxel scattering, drifting cathedral shafts, hollow valley fog, retiring `SkyLuts::shaft` & `wide_open_air`, game-writable `MediaVolume`s, blackbody volumetric fire plumes and `svet-editor` placement)** ([ADR-0133](adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md)): [Plan 0180](plans/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) and [Plan 0181](plans/0181-volumetric-fire-plumes-and-editor-media-placement.md).
- **Floating collapsible `GPU time` / `CPU time` sparkline HUD in `svet-editor` and fixed-width right-aligned timing readouts (`fps_meter.rs`, editor timing pill & `Profiler` columns)**: [Plan 0186](plans/0186-floating-gpu-and-cpu-timing-hud-with-sparklines.md).
- **Profiler timeline `320x180` thumbnail rollback, `Jump viewport to frame` (`FramePose` ring), `live/profiles/latest/` spike bundle and `[Purge old]` retention chip**: [Plan 0193](plans/0193-profiler-timeline-viewport-replay-and-log-retention.md).
- **Clouds 1: volumetric cumulus shell (`Smooth` vs `Voxel` arm), high-altitude cirrus, `cloud_sky` LUT, `512^2` Beer Shadow Map and live sky controls ([ADR-0030](adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md))**: [Plan 0187](plans/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md).
- **Dedicated whorled pine/conifer grammar, flat needle pads and grown tree branch collars / bark scars**: [Plan 0188](plans/0188-whorled-conifer-grammar-and-trunk-collars.md).

## Standing close-review lists

- **Unpicked arms** ([full entry](backlog/performance-and-frame.md#unpicked-arms-each-with-the-date-it-leaves-by-owner-2026-12-15)) — `WaterReflection::Off` expires `2026-12-28` (`--water-reflection off` dropped in [Plan 0189](plans/done/0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md), enum variant in [Plan 0190](plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md) followup); `EntitySunShadow::Off` is permanent.
- **The README's images** — none stale (refreshed at `v0.100.0` after Plans 0034, 0037, 0160, 0172 and 0185).

## Next up

- [Read-only chunk handle](backlog/next-up.md#a-read-only-chunk-handle-the-last-write-path-past-the-worlds-writer-plan-0132-close-2026-12-05) (12-05) — right after Plans `0189`–`0191` merge
- [Tileable world-position colour per voxel](backlog/next-up.md#colour-from-a-picture-one-colour-per-voxel-by-world-position-archreon-2026-12-01) (12-01) — Rich trial on stone & bark
- [Giant mushrooms region kind](backlog/next-up.md#giant-mushrooms-a-fungal-region-kind-owner-2026-12-02) (12-02) — ripe content slice (0159 closed)
- [Depth of field and motion blur for photo/takes](backlog/next-up.md#depth-of-field-and-motion-blur-as-a-photo-and-trailer-mode-owner-2026-11-29) (11-29) — ripe now (0146 closed)

## Look and light

- [Black sky with live aerial sun glow after a live setting toggle](backlog/look-and-light.md#black-sky-with-live-aerial-sun-glow-after-a-live-setting-toggle-1-off-profile-owner-2026-12-19-window-0154) (12-19) — live `0154` window bug (`1 off profile` turns sky black while `sky_aerial` stays lit)
- [Zoom-gated per-voxel face bevels (`fwidth`-driven)](backlog/look-and-light.md#zoom-gated-per-voxel-face-bevels-fwidth-driven-jj3maj-2026-12-23) (12-23) — close-up tactile voxel edge darkening gated by pixel footprint (`@jj3maj` reference)
- [Backlit foliage subsurface transmission on `STYLE_ABSORB` crowns and sub-voxel grass](backlog/look-and-light.md#backlit-foliage-subsurface-transmission-on-style_absorb-crowns-and-sub-voxel-grass-owner-2026-12-23) (12-23) — thin-leaf sun transmission lobe reusing `exp(-absorb_tau)` alongside Plans 0174 & 0180
- [Analytical capsule ambient "body shade" for dynamic entities](backlog/look-and-light.md#analytical-capsule-ambient-body-shade-for-dynamic-entities-owner-2026-12-23) (12-23) — fitted part capsules + 2D ground-tile bitmask grounding entities & props in overcast/indoor light
- [Opt-in HDR display output (`Hdr::available`, FP16 scRGB and `paperWhite` HUD)](backlog/look-and-light.md#opt-in-hdr-display-output-hdravailable-fp16-scrgb-and-paperwhite-hud-owner-2026-12-23) (12-23) — FP16 scRGB `Presenter` output anchoring diffuse/HUD at `203` nits
- [World-space multi-bounce colour bleed (SHARC-style non-neural radiance cache)](backlog/look-and-light.md#world-space-multi-bounce-colour-bleed-sharc-style-non-neural-radiance-cache-owner-2026-12-25) (12-25) — frozen 64-bit `(cell, normal)` WGSL spatial-hash / second-bounce cache (`@FrostPunchDev` / SHARC reference)
- [Clouds 2: peak-immersion macro-density cascade and residual multi-scatter fit](backlog/look-and-light.md#clouds-2-peak-immersion-macro-density-cascade-and-residual-multi-scatter-fit-owner-2026-12-25) (12-25) — cloud-piercing `1.5 km` mountain immersion, coarse metric-radius density mips & `>= 2nd`-bounce Squared-ReLU residual MLP vs analytic azimuth fit after Plan 0187 (`@FinnFahrenkrug` / Grassi reference)
- [Night Sky Part 2: 3D marched aurora curtain shell after Clouds 1](backlog/look-and-light.md#night-sky-part-2-3d-marched-aurora-curtain-shell-after-clouds-1-deferred-from-plan-0037-2026-12-21) (12-21) — `90–320 km` aurora curtain shell and hemisphere `night_light` map after Plan 0187
- [Water 2: flow-aligned rivers, waterfalls, ripples and cellular fluids](backlog/look-and-light.md#water-2-flow-aligned-rivers-waterfalls-ripples-and-cellular-fluids-deferred-from-plan-0034-2026-12-21) (12-21) — river flow vectors, waterfalls, foam, caustics & ADR-0094 cellular fluids
- [Underwater Snell virtual-depth motion vectors](backlog/look-and-light.md#underwater-snell-virtual-depth-motion-vectors-plan-0034-phase-4-re-check-2026-12-21) (12-21) — refracted Snell's-window motion vectors for submerged camera pans
- [Thin exterior wall bright floor seam from 8-voxel brick-straddling interpolation](backlog/look-and-light.md#thin-exterior-wall-bright-floor-seam-from-8-voxel-brick-straddling-interpolation-owner-2026-12-21-window-0176) (12-21) — pre-existing `bake::Store` bilinear leak along thin outer church walls
- [Projected world-space decals without material-row multiplication](backlog/look-and-light.md#projected-world-space-decals-without-material-row-multiplication-owner-2026-12-19) (12-19) — OBB scorch/blood/crack decal ring in `composite`
- [Scene look presets and golden-hour atmosphere grade](backlog/look-and-light.md#scene-look-presets-and-golden-hour-atmosphere-grade-archreon-2026-12-01) (12-01) — per-scene TOML look presets & 4x sun disc after Plan 0073
- [Narrow far-normal band stalls bake queue](backlog/look-and-light.md#a-narrow-far-normal-band-stalls-the-bake-queue-architect-2026-12-06) (12-06) — next `bake/queue/tiers.rs` touch
- [`Uniform` emitter brick emits no light samples](backlog/look-and-light.md#a-uniform-emitter-brick-gives-no-light-samples-2026-11-13) (11-13) — solid `>= 8^3` emitters / lava
- [Per-source indirect light](backlog/look-and-light.md#per-source-indirect-light-2026-10-22-reaffirmed-2026-11-04) (10-22) — when consumer torches need bounce
- [General gameplay VFX particles and HUD compositing hook](backlog/look-and-light.md#general-gameplay-vfx-particles-and-game-hud-compositing-hook-owner-2026-12-19) (12-19) — client GPU particle emitters + `Presenter` UI pass

## Performance and the frame

- [300+ rigid-body / entity scaling: partitioned SAH BVH, `WorldBox` cache & off-thread tick](backlog/performance-and-frame.md#300-rigid-body--entity-scaling-partitioned-sah-bvh-per-brick-worldbox-cache-and-off-thread-solver-owner-2026-12-21-updated-2026-12-25) (12-21, updated 12-25) — partitioned binned SAH entity BVH, swept sun-shadow caster culling + Plan 0140 sun-walk micro-levers, cached brick `WorldBox` extraction & off-render-thread tick
- [GPU device-lost and uncaptured-error handling](backlog/performance-and-frame.md#gpu-device-lost-and-uncaptured-error-handling-owner-2026-12-20) (12-20) — `wgpu` callbacks and typed error recovery in `svet-render` / `svet-app`
- [Release `overflow-checks` reading in headless crates](backlog/performance-and-frame.md#release-overflow-checks-in-the-headless-crates-one-reading-of-its-cost-owner-2026-12-15) (12-15) — next exclusive timed batch
- [Outdoor porous far-raster quad count past 1 km](backlog/performance-and-frame.md#outdoor-porous-far-raster-quad-count-past-1-km-2026-12-05-updated-2026-12-25) (12-05, updated 12-25) — porous quad reduction & transmittance proxies when `CLIP_LEVELS > 3`
- [Smaller `gpu_far_field` rigs under 10 s](backlog/performance-and-frame.md#smaller-gpu_far_field-rigs-under-the-10-s-gate-line-plan-0033-close-2026-12-11) (12-11) — 20 soak tests; next `gpu_far_field` feature plan
- [Long pre-roll fills worker 64 MiB image cap & start race](backlog/performance-and-frame.md#a-long-pre-roll-fills-the-workers-64-mib-image-cap-and-a-start-race-2026-12-02) (12-02) — worker pool eviction
- [Bake thread feed vs frame on RTX](backlog/performance-and-frame.md#the-bake-threads-feed-on-the-rtx-the-step-against-the-frame-2026-11-26) (11-26) — next `BakeQueue` throughput pass after Plan 0190
- [Work off the render thread](backlog/performance-and-frame.md#work-off-the-render-thread-2026-11-26) (11-26) — background acoustics worker & async `--source` switch
- [Cold first start, warm cave pre-roll and loading stutter](backlog/performance-and-frame.md#start-up-cold-first-start-warm-cave-pre-roll-and-loading-stutter-2026-11-16-to-2026-12-19) (11-16) — before next tester archive
- [Small residencies (`3,4` hang, `2,3` settle)](backlog/performance-and-frame.md#small-residencies---residency-34-hang-and-23--46-pre-roll-cap-2026-11-20) (11-20) — clamp pre-roll wait radius before `r_full < 6` use
- [Unpicked arms expiry ledger](backlog/performance-and-frame.md#unpicked-arms-each-with-the-date-it-leaves-by-owner-2026-12-15) (12-15) — checked every close

## World, streaming and structures

- [Full-stack engine physics slices 2–6 (`ADR-0127`)](backlog/world-and-streaming.md#full-stack-engine-physics-slices-26-adr-0127-owner-2026-12-19) (12-19) — local `Prop` carving, fracture + WGSL micro-rubble, structural stress, player coupling + CCD, joints/ragdolls, cellular fluids
- [Physics-to-audio contact, scrape and fracture event sink](backlog/world-and-streaming.md#physics-to-audio-contact-scrape-and-fracture-event-sink-owner-2026-12-19) (12-19) — non-authoritative `ContactEvent` buffer for foley & particles
- [Sub-voxel detail (`5 cm` and `2.5 cm`) on off-grid physics props](backlog/world-and-streaming.md#sub-voxel-detail-5-cm-and-25-cm-on-off-grid-physics-props-owner-2026-12-19) (12-19) — `detail: 1 | 2 | 4` on `svet-physics` `BodyKind::Prop`
- [3D spline stamps for tunnels, roads and riverbeds](backlog/world-and-streaming.md#3d-spline-stamps-for-tunnels-roads-and-riverbeds-owner-2026-12-19) (12-19) — fixed-point spline segments in `StampedSource` BVH
- [Compacted world save checkpoints and format-version migration](backlog/world-and-streaming.md#compacted-world-save-checkpoints-and-format-version-migration-owner-2026-10-20-updated-2026-12-19) (10-20, updated 12-19) — packed dirty-chunk + `Prop` archive, op-log tail cursor & deterministic format migration
- [Sparse far-detail records and analytical far cliff strata](backlog/world-and-streaming.md#sparse-far-detail-records-and-analytical-far-cliff-strata-owner-2026-12-19) (12-19) — >1 km landmarks & sub-pixel strata fade
- [Far range past 1 km: 3D clip octaves (`2–6 km`) & curved 2.5D heightfield skirt (`3–20+ km`)](backlog/world-and-streaming.md#a-range-past-1-km-two-tier-horizon--3d-clip-octaves-26-km-and-curved-25d-heightfield-far-skirt-320-km-owner-2026-12-02-updated-2026-12-23) (12-08, updated 12-23) — Tier 1 `CLIP_LEVELS` `3 -> 4..6` after Plan 0166; Tier 2 toroidal curved heightfield skirt + BSM cloud shadows
- [Biomes beyond planting](backlog/world-and-streaming.md#biomes-beyond-the-planting-owner-2026-12-02) (12-02) — on owner request
- [Rivers and lakes by generation drainage](backlog/world-and-streaming.md#rivers-and-lakes-by-drainage-at-generation-owner-2026-12-02) (12-02) — consumer-side, paired with Water 2
- [Two-stage world source helper & declarative biome/ecotone recipes](backlog/world-and-streaming.md#two-stage-world-source-helper-and-declarative-biomeecotone-recipes-2026-11-19-2026-12-02-2026-12-22) (11-19, updated 12-22) — hot-reloaded terrain, moisture & scatter recipes for human/agent iteration
- [Shared rotated bough/foliage-cluster bricks (CLAS analog)](backlog/world-and-streaming.md#shared-rotated-bough-and-foliage-cluster-bricks-clas-analog-owner-2026-12-23) (12-23) — only if multi-biome flora tables outgrow Plan 0191's bit-plane `Prefab` compression
- [Shoreline ecotone, moss-capped boulders, driftwood and dead standing snags](backlog/world-and-streaming.md#shoreline-ecotone-moss-capped-boulders-driftwood-and-dead-standing-snags-owner-2026-12-22) (12-22) — alpine/forest lake shore belts, top-face moss boulders, driftwood & bare snags after Plans 0166 & 0188
- [Multi-tier woodland undergrowth and moisture-zoned meadow patches](backlog/world-and-streaming.md#multi-tier-woodland-undergrowth-and-moisture-zoned-meadow-patches-owner-2026-12-22) (12-22) — 4-tier turf/wildflowers/plumes/ferns/shrubs zoned by moisture after Plans 0127 & 0174
- [High-contrast macro geological landmarks: sheer valleys, sea arches and colossal caverns](backlog/world-and-streaming.md#high-contrast-macro-geological-landmarks-sheer-valleys-sea-arches-and-colossal-caverns-owner-2026-12-23) (12-23) — inland sheer river valleys, basalt stacks & glow-vine megacaverns beyond Plan 0183's coastal karst

## Entities

- [Flagship 32-part & socketed example entities (`rover`, `wyvern`) and compiled `entity_sockets` example](backlog/entities.md#flagship-32-part--socketed-example-entities-rover-wyvern-and-compiled-entity_sockets-example-owner-2026-12-23) (12-23) — `ruins` rover (24 parts + socketed wheels/beacon), `castle` wyvern (26–30 parts) & compiled `EntityMirror` + `Socket` example
- [Pathfinding over coarse grid and walkable map](backlog/entities.md#pathfinding-over-the-coarse-grid-and-the-walkable-map-2026-11-18-updated-2026-12-19) (11-18) — clearance classes, breach costs & jump links for AI navigation
- [Declarative clip state graphs and fixed-point blend trees in `svet-entity`](backlog/entities.md#declarative-clip-state-graphs-and-fixed-point-blend-trees-in-svet-entity-owner-2026-12-22) (12-22) — plain-text `.rig` state transitions, 1D/2D speed-turn blend trees & part-mask layers

## Tooling, tests and process

- [Residual CLI topic split and `svet-script-wasm` test-guest decoupling](backlog/tooling-and-process.md#residual-cli-topic-split-and-svet-script-wasm-test-guest-decoupling-2026-12-02-updated-2026-12-25) (12-02, updated 12-25) — after Plan 0189 decouples `svet-tester`
- [CI `llvmpipe` Mesa 26.2.6 tarball note](backlog/tooling-and-process.md#llvmpipe-on-ci-is-built-from-the-pinned-mesa-2626-tarball-2026-11-08) (11-08) — drop when runner ships Mesa >= 26.2.6
- [Windows draws 2–3x darker than Linux](backlog/tooling-and-process.md#windows-draws-23x-darker-than-linux-on-the-laptop-display-2026-11-15) (11-15) — next Windows boot check
- [Gamepad support in window](backlog/tooling-and-process.md#the-menu-with-a-gamepad-in-a-window-2026-11-16) (11-16) — next gamepad session
- [`svet-dst` storm shrink fails under heavy load](backlog/tooling-and-process.md#svet-dsts-storm-shrink-fails-under-heavy-parallel-load-plan-0129-close-2026-12-05) (12-05) — before next `svet-dst` plan
- [World-space debug lines and boxes](backlog/tooling-and-process.md#world-space-debug-lines-boxes-and-voxel-highlights-2026-11-19) (11-19) — M7 debug views
- [Publish core crates to `crates.io` and `docs.rs`](backlog/tooling-and-process.md#publish-core-crates-to-cratesio-and-docsrs-owner-2026-12-19) (12-19) — package metadata, `cargo doc` & first published `0.x`
- [Contributor onboarding: `CONTRIBUTING.md` and Discussions](backlog/tooling-and-process.md#contributor-onboarding-contributingmd-discussions-and-starter-issues-owner-2026-12-19) (12-19) — community links and starter issues
- [Coverage-guided fuzzing (`cargo-fuzz`) on decoders and boundaries](backlog/tooling-and-process.md#coverage-guided-fuzzing-cargo-fuzz-on-decoders-and-boundaries-owner-2026-12-20) (12-20) — nocturnal fuzzing + pinned crash corpus in CI
- [Miri and ThreadSanitizer checks on `unsafe` and concurrent paths](backlog/tooling-and-process.md#miri-and-threadsanitizer-checks-on-unsafe-and-concurrent-paths-owner-2026-12-20) (12-20) — Miri on production `unsafe` sites and weekly TSan in soak
- [Workspace-wide `cargo doc -D warnings` gate in CI](backlog/tooling-and-process.md#workspace-wide-cargo-doc--d-warnings-gate-in-ci-owner-2026-12-20) (12-20) — widen CI rustdoc check from `svet-render` to all library crates
- [Enforce `clippy::allow_attributes_without_reason` workspace-wide](backlog/tooling-and-process.md#enforce-clippyallow_attributes_without_reason-workspace-wide-owner-2026-12-20) (12-20) — require explicit `reason = "..."` on every `#[allow(...)]`
- [Verify first green macOS CI and release archive run on main](backlog/tooling-and-process.md#verify-first-green-macos-ci-and-release-archive-run-on-main-plan-0175-close-2026-12-21) (12-21) — pending live CI/release check & physical-Mac report zip
- [Native OS file dialogs, Wayland clipboard paste and `.vox` drag-and-drop](backlog/tooling-and-process.md#native-os-file-dialogs-wayland-clipboard-paste-and-vox-drag-and-drop-in-svet-editor-owner-2026-12-21-updated-2026-12-22) (12-21, updated 12-22) — `egui-winit` Wayland `Ctrl+V` clipboard, `rfd` / portal pickers & Wayland `.vox` drops
- [Headless asset, rig and op-log project doctor (`check` subcommand)](backlog/tooling-and-process.md#headless-asset-rig-and-op-log-project-doctor-check-subcommand-owner-2026-12-22) (12-22) — windowless `.vox`/`.rig`/material/log linter with JSON diagnostics
- [Offline generated crate API digest and `llms-full.txt`](backlog/tooling-and-process.md#offline-generated-crate-api-digest-and-llms-fulltxt-owner-2026-12-23) (12-23) — compact per-crate public API summaries + compiled recipe index

## Close-review leftovers, by plan

Live technical items in [`backlog/close-review-leftovers.md`](backlog/close-review-leftovers.md): [0142](backlog/close-review-leftovers.md#plan-0142-2026-12-15) · [0136](backlog/close-review-leftovers.md#plan-0136-2026-12-13).

## Later apps

- [Editor sculpting: material belt, integer-SDF/noise brushes, surface-paint and op-log undo](backlog/later-apps.md#editor-sculpting-material-belt-integer-sdfnoise-brushes-surface-paint-and-op-log-undo-owner-2026-12-01-updated-2026-12-19) (12-01, updated 12-19) — additive/subtractive/surface-paint brushes & undo over Plan 0170 3D ghosts
- [Full editor placing interface and asset browser](backlog/later-apps.md#full-editor-placing-interface-and-asset-browser-owner-2026-11-18-2026-12-11) (11-18) — transform gizmos, clearance preview & region copy-as-prefab
- [Editor setting tooltips and illustrated user manual](backlog/later-apps.md#editor-setting-tooltips-and-illustrated-user-manual-owner-2026-12-20) (12-20) — hover explanations for every Inspector setting + `docs/editor.md`
- [Unified editor and engine tool modes and exit UX](backlog/later-apps.md#unified-editor-and-engine-tool-modes-and-exit-ux-owner-2026-12-20) (12-20) — coherent active-tool state machine & unambiguous exit key
- [Heightmap and glTF/OBJ mesh import and export in `svet-assets`](backlog/later-apps.md#heightmap-and-gltfobj-mesh-import-and-export-in-svet-assets-owner-2026-12-19) (12-19) — 16-bit heightfields, deterministic mesh-to-prefab voxelizer & greedy-meshed DCC export
- [Multiplayer replication patterns and wire coverage for `svet-net` M9](backlog/later-apps.md#multiplayer-replication-patterns-and-wire-coverage-for-svet-net-m9-owner-2026-12-01-updated-2026-12-25) (12-01, updated 12-25) — motion/interest/lag-comp lanes, `ADR-0007` wire ADR & `svet-dst` wire/eviction extensions
- [Playable minimal starter game example with ECS and HUD](backlog/later-apps.md#playable-minimal-starter-game-example-with-ecs-and-game-hud-owner-2026-12-19) (12-19) — cohesive `~500–800` LOC template over `svet-runtime`
- [Technical video devlog series and showcase clips](backlog/later-apps.md#technical-video-devlog-series-and-short-form-showcase-clips-owner-2026-12-19) (12-19) — music beds, live OBS commentary trial & `"How a Svet Pixel Is Made"` explainer
- [Hot-reloaded client scripting (`svet-script-lua`)](backlog/later-apps.md#hot-reloaded-client-scripting-with-svet-script-lua-mlua-owner-2026-12-19) (12-19) — `mlua` client hooks for rapid prototyping & mods
- [Headless and editor `place-physics` drop-and-settle placement](backlog/later-apps.md#headless-and-editor-place-physics-drop-and-settle-placement-owner-2026-12-22) (12-22) — offline `BodyWorld::step` prop settling into resting poses
- [Opt-in engine-drawn HTML/CSS game UI crate (`svet-ui`)](backlog/later-apps.md#opt-in-engine-drawn-htmlcss-game-ui-crate-svet-ui-owner-2026-12-22) (12-22) — WebView-free Flexbox/CSS/shaped-text `wgpu` overlay crate
- [Editor UI layout, visual discipline and inspector ergonomics](backlog/later-apps.md#editor-ui-layout-visual-discipline-and-inspector-ergonomics-owner-2026-12-22) (12-22) — 2-column label-left grids, `Engine`/`World`/`Material` split, tool rail & domain inspectors
- [Populous-style true-3D island god-game consumer prototype](backlog/later-apps.md#populous-style-true-3d-island-god-game-consumer-prototype-owner-2026-12-25) (12-25) — sibling repo (`0.2–0.25 m` island, earth spells, cliff collapse & staged huts) after Plans 0084/0085/0181–0184 close
- [Dungeon Keeper-style true-3D subterranean keeper consumer prototype](backlog/later-apps.md#dungeon-keeper-style-true-3d-subterranean-keeper-consumer-prototype-owner-2026-12-25) (12-25) — sibling repo (`10 cm` multi-floor sapping, Possession, cavern audio & `cut_z` roof cutaway) after Plans 0084/0085/0173/0180–0181 close
