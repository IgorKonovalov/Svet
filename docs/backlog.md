# Backlog

Active index of parked ideas, questions and owed follow-ups (dates in 2026). Full entries live in [`docs/backlog/`](backlog/) by area; cold ideas with no near use live in [`backlog-archive.md`](backlog-archive.md).

- **Keep this index under 3,000 words.** Write the full entry (under ~10 lines: context, mechanism, pick-up condition) in [`backlog/<area>.md`](backlog/) and add one pointer row here. Readings go in `docs/nfr/` or `docs/plans/logs/`.
- **An entry leaves when a plan or ADR takes it.** List it under [Taken by open plans and ADRs](#taken-by-open-plans-and-adrs) while open; delete both when the plan closes.
- **Cold ideas move to [`backlog-archive.md`](backlog-archive.md)** under a dated heading; move an archived entry back before picking it up.

| Area | File | Scope |
|---|---|---|
| [Next up](#next-up) | [`backlog/next-up.md`](backlog/next-up.md) | Ripe items whose pick-up condition is met |
| [Look and light](#look-and-light) | [`backlog/look-and-light.md`](backlog/look-and-light.md) | Sky, exposure, media volumes, multi-light scaling |
| [Performance and the frame](#performance-and-the-frame) | [`backlog/performance-and-frame.md`](backlog/performance-and-frame.md) | RENOIR loading, porous raster, bake feed, startup |
| [World, streaming and structures](#world-streaming-and-structures) | [`backlog/world-and-streaming.md`](backlog/world-and-streaming.md) | >1 km octaves, biomes, drainage, save migration |
| [Entities](#entities) | [`backlog/entities.md`](backlog/entities.md) | Walkable-grid and surface AI pathfinding |
| [Tooling, tests and process](#tooling-tests-and-process) | [`backlog/tooling-and-process.md`](backlog/tooling-and-process.md) | CI lavapipe, `svet-dst`, job spans, M7 debug lines |
| [Close-review leftovers, by plan](#close-review-leftovers-by-plan) | [`backlog/close-review-leftovers.md`](backlog/close-review-leftovers.md) | Live non-blocking close-review items by closed plan |
| [Later apps](#later-apps) | [`backlog/later-apps.md`](backlog/later-apps.md) | Editor sculpting brushes, `svet-net` M9 replication |

## Taken by open plans and ADRs

- **Mountains with `1.5 km` relief, spatial-hash dithered snowlines and `erosion.rs`/`bound.rs` decision**: [Plan 0166](plans/0166-mountains-with-kilometre-relief.md).
- **Endless 7-hue crystal cave scene and hue-keeping luminance-shoulder tone map**: [Plan 0167](plans/0167-endless-crystal-cave-and-hue-keeping-tone-map.md).
- **Opaque `Material::metallic`, NDF-filtered GGX `spec` target and `Rich` glossy reflection march ([ADR-0128](adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md))**: [Plan 0173](plans/0173-opaque-metallic-and-ggx-specular-shading.md).
- **Near-camera toroidal GPU sub-voxel vegetation ring (`5 cm` vs `2.5 cm`), meadow wildflowers, wind, entity bending, 3D canopy leaf fringes, hanging vines and crown wind ([ADR-0129](adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md))**: [Plan 0127](plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) and [Plan 0174](plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md).
- **Shader math, `f16` and landing-fade `override` tap specialization**: [Plan 0110](plans/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md).
- **Weather haze and humidity driver** ([Plan 0036](plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)); **settings file, consumer example and `tree` join** ([Plan 0073](plans/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md)); **squash/stretch, staged structures + snapped foundation, entity variants + `MirrorPool::queue` cleanup, and stamped castle pop counter** ([0082](plans/0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md), [0084](plans/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md), [0085](plans/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md), [0090](plans/0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md)).
- **Real-world water Archimedes buoyancy at `C_b`, quadratic hydrodynamic drag, `svet-sim` wading/swimming and lazy toroidal GPU 2D shallow-water waves** ([ADR-0135](adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)): [Plan 0184](plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) (after closed [Plan 0172](plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) / [ADR-0127](adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md) & Plan 0034). Physics Slices 2–6 and **chunk-scale cellular dynamics** ([ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)) follow on the Physics track (`backlog/world-and-streaming.md`).
- **Pre-fire Notre-Dame de Paris `5 cm` flagship showcase (`apps/notre-dame`: Île de la Cité, Gothic stone shell, walkable *"La Forêt"* oak trusses, `96 m` *flèche*, CC0 orthophoto stained glass and shared `.vox` sculptures)** ([ADR-0132](adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md)): [Plans 0177](plans/0177-notre-dame-5-cm-site-and-gothic-masonry.md)–[0179](plans/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md) (`draft`).
- **Local participating media (temporal world-meter 3D froxel scattering, drifting cathedral shafts, hollow valley fog, retiring `SkyLuts::shaft` heuristics, game-writable `MediaVolume`s, blackbody volumetric fire plumes and `svet-editor` placement)** ([ADR-0133](adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md)): [Plan 0180](plans/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) and [Plan 0181](plans/0181-volumetric-fire-plumes-and-editor-media-placement.md).
- **Floating collapsible `GPU time` / `CPU time` sparkline HUD in `svet-editor` and fixed-width right-aligned timing readouts (`fps_meter.rs`, editor timing pill & `Profiler` columns)**: [Plan 0186](plans/0186-floating-gpu-and-cpu-timing-hud-with-sparklines.md).

## Standing close-review lists

- **Unpicked arms** ([full entry](backlog/performance-and-frame.md#unpicked-arms-each-with-the-date-it-leaves-by-owner-2026-12-15)) — all `2026-12-22` arms retired (sun arms in Plan `0156`, `EntityLight::Own` & remaining arms in closed [Plan 0158](plans/done/0158-settings-split-and-expired-arm-removal.md)); `WaterReflection::Off` expires `2026-12-28` (Plan `0034`); `EntitySunShadow::Off` is permanent.
- **The README's images** — none stale (refreshed at v0.100.0 after Plans 0034, 0037, 0160, 0172 and 0185).

## Next up

- [Second round of lean reviews](backlog/next-up.md#a-second-round-of-lean-reviews-after-the-open-lanes-land-owner-2026-12-05) (12-05) — after current Look Polish & cleanup wave lands
- [Read-only chunk handle](backlog/next-up.md#a-read-only-chunk-handle-the-last-write-path-past-the-worlds-writer-plan-0132-close-2026-12-05) (12-05) — next `svet-world` reader plan
- [Tileable world-position colour per voxel](backlog/next-up.md#colour-from-a-picture-one-colour-per-voxel-by-world-position-archreon-2026-12-01) (12-01) — Rich trial on stone & bark
- [Giant mushrooms region kind](backlog/next-up.md#giant-mushrooms-a-fungal-region-kind-owner-2026-12-02) (12-02) — ripe content slice (0159 closed)
- [Mid-distance far cells read as cubes after jump](backlog/next-up.md#mid-distance-far-cells-read-as-cubes-on-the-plateau-after-the-fill-owner-window-0139a-2026-12-13) (12-13) — re-check after Plans 0156 & 0161
- [Depth of field and motion blur for photo/takes](backlog/next-up.md#depth-of-field-and-motion-blur-as-a-photo-and-trailer-mode-owner-2026-11-29) (11-29) — after Plan 0146

## Look and light

- [Clouds 1: volumetric cumulus shell, high-altitude cirrus and live sky controls](backlog/look-and-light.md#clouds-1-volumetric-cumulus-shell-high-altitude-cirrus-and-live-sky-controls-owner-2026-12-22-updated-2026-12-23) (12-22, updated 12-23) — `ADR-0030` cloud shell with Beer Shadow Map crepuscular shafts, height-bounded anvil towers, depth-weighted aerial haze, cirrus layer, voxel-stepped mode & live `Tab`/Inspector sliders
- [Zoom-gated per-voxel face bevels (`fwidth`-driven)](backlog/look-and-light.md#zoom-gated-per-voxel-face-bevels-fwidth-driven-jj3maj-2026-12-23) (12-23) — close-up tactile voxel edge darkening gated by pixel footprint (`@jj3maj` reference)
- [Backlit foliage subsurface transmission on `STYLE_ABSORB` crowns and sub-voxel grass](backlog/look-and-light.md#backlit-foliage-subsurface-transmission-on-style_absorb-crowns-and-sub-voxel-grass-owner-2026-12-23) (12-23) — thin-leaf sun transmission lobe reusing `exp(-absorb_tau)` for glowing backlit crowns & grass alongside Plans 0174 & 0180 (`@CorporateShark` reference)
- [Analytical capsule ambient "body shade" for dynamic entities](backlog/look-and-light.md#analytical-capsule-ambient-body-shade-for-dynamic-entities-owner-2026-12-23) (12-23) — fitted part capsules + 2D ground-tile bitmask grounding `svet-entity` rigs & `svet-physics` props in overcast/baked indoor light (`raysynapse` reference)
- [Opt-in HDR display output (`Hdr::available`, FP16 scRGB and `paperWhite` HUD)](backlog/look-and-light.md#opt-in-hdr-display-output-hdravailable-fp16-scrgb-and-paperwhite-hud-owner-2026-12-23) (12-23) — FP16 scRGB/extended float `Presenter` output anchoring diffuse/HUD at `203` nits while highlights lift into panel headroom (`raysynapse` reference)
- [Night Sky Part 2: 3D marched aurora curtain shell after Clouds 1](backlog/look-and-light.md#night-sky-part-2-3d-marched-aurora-curtain-shell-after-clouds-1-deferred-from-plan-0037-2026-12-21) (12-21) — `90–320 km` aurora curtain shell and hemisphere `night_light` map after Clouds 1
- [Water 2: flow-aligned rivers, waterfalls, ripples and cellular fluids](backlog/look-and-light.md#water-2-flow-aligned-rivers-waterfalls-ripples-and-cellular-fluids-deferred-from-plan-0034-2026-12-21) (12-21) — river flow vectors, waterfalls, foam, ripples, caustics & ADR-0094 cellular fluids
- [Underwater Snell virtual-depth motion vectors](backlog/look-and-light.md#underwater-snell-virtual-depth-motion-vectors-plan-0034-phase-4-re-check-2026-12-21) (12-21) — refracted Snell's-window motion vectors for submerged camera pans (`0034-p4-recheck-{1,2,3}`)
- [Thin exterior wall bright floor seam from 8-voxel brick-straddling interpolation](backlog/look-and-light.md#thin-exterior-wall-bright-floor-seam-from-8-voxel-brick-straddling-interpolation-owner-2026-12-21-window-0176) (12-21) — pre-existing `bake::Store` bilinear leak along thin outer church walls (`0176` window)
- [Projected world-space decals without material-row multiplication](backlog/look-and-light.md#projected-world-space-decals-without-material-row-multiplication-owner-2026-12-19) (12-19) — OBB scorch/blood/crack decal ring in `composite`
- [Shader `NaN`/`Inf` regression ratchet on lavapipe](backlog/look-and-light.md#shader-naninf-regression-ratchet-on-lavapipe-owner-2026-12-20) (12-20) — degenerate-scene finite-texel gate across HDR, history and output buffers
- [Far-field contact GTAO with plane-distance bilateral filter](backlog/look-and-light.md#far-field-contact-gtao-with-plane-distance-bilateral-filter-owner-2026-12-19) (12-19, updated 12-21) — half-res (`2x2`) AO + depth-bilateral upsample if far cliffs need crease grounding
- [Scene look presets and golden-hour atmosphere grade](backlog/look-and-light.md#scene-look-presets-and-golden-hour-atmosphere-grade-archreon-2026-12-01) (12-01) — after Plan 0073 (0154 & 0159 closed)
- [Fallback mean leaking into entity/glass border pixels](backlog/look-and-light.md#a-fallbacks-mean-can-take-a-store-pixels-light-architect-2026-12-07) (12-07) — only if border tint shows
- [Narrow far-normal band stalls bake queue](backlog/look-and-light.md#a-narrow-far-normal-band-stalls-the-bake-queue-architect-2026-12-06) (12-06) — next `bake/queue/tiers.rs` touch
- [Parent sky mean mixes covered and open faces](backlog/look-and-light.md#a-parents-sky-mean-mixes-covered-and-open-faces-plan-0124-phase-7-2026-12-05) (12-05) — only if dim rooms show after Plan 0155
- [One-second FSR 2 history settle after turn](backlog/look-and-light.md#a-second-of-settling-after-a-turn-fsr-2s-history-owner-2026-11-26) (11-26) — if named in window
- [Exposure at pit mouth and dug interiors](backlog/look-and-light.md#the-exposure-at-a-pits-mouth-and-how-dug-interiors-should-look-owner-2026-11-20-2026-12-04) (11-20) — re-check under partial compensation
- [Black band between canopy and sky at 20 m](backlog/look-and-light.md#a-black-band-between-the-forest-canopy-and-the-sky-seen-from-20-m-up-2026-11-26-2026-12-06) (11-26) — re-check now that Plans 0153–0156 closed
- [Mip exposure at chunk boundary face](backlog/look-and-light.md#mip-exposure-at-a-chunk-face-plan-0113-phase-4-2026-12-01) (12-01) — thin surface mips
- [Fired list-lights visibility grain](backlog/look-and-light.md#the-fired-lights-grain-list-lights-visibility-on-a-running-mean-2026-11-18) (11-18) — when consumer fires flares
- [`Uniform` emitter brick emits no light samples](backlog/look-and-light.md#a-uniform-emitter-brick-gives-no-light-samples-2026-11-13) (11-13) — solid `>= 8^3` emitters / lava
- [Darker scenes and seed-varied light intensity](backlog/look-and-light.md#darker-scenes-and-light-intensity-varied-by-seed-2026-11-15) (11-15) — after Windows brightness check
- [Per-source indirect light](backlog/look-and-light.md#per-source-indirect-light-2026-10-22-reaffirmed-2026-11-04) (10-22) — when consumer torches need bounce
- [World-space light grid past 16 lights](backlog/look-and-light.md#more-than-sixteen-lights-a-world-space-light-grid-2026-11-10) (11-10) — when scene exceeds 16 analytic lights
- [General gameplay VFX particles and HUD compositing hook](backlog/look-and-light.md#general-gameplay-vfx-particles-and-game-hud-compositing-hook-owner-2026-12-19) (12-19) — client GPU particle emitters + `Presenter` UI pass

## Performance and the frame

- [300+ rigid-body / entity scaling: partitioned SAH BVH, `WorldBox` cache & off-thread tick](backlog/performance-and-frame.md#300-rigid-body--entity-scaling-partitioned-sah-bvh-per-brick-worldbox-cache-and-off-thread-solver-owner-2026-12-21-updated-2026-12-23) (12-21, updated 12-23) — dirty-sector / static-vs-awake partitioned binned SAH entity BVH (HPG 2026 PTLAS analog), swept sun-shadow caster culling, cached brick `WorldBox` extraction & off-render-thread tick
- [Portable on RENOIR misses 33.3 ms while forest refines](backlog/performance-and-frame.md#portable-on-the-baseline-igpu-misses-its-333-ms-line-while-the-view-loads-renoir-2026-12-16-updated-2026-12-19) (12-16) — settled met `22.8–25.2 ms`; forest refine & `--path outdoor` flight open
- [GPU device-lost and uncaptured-error handling](backlog/performance-and-frame.md#gpu-device-lost-and-uncaptured-error-handling-owner-2026-12-20) (12-20) — `wgpu` callbacks and typed error recovery in `svet-render` / `svet-app`
- [Release `overflow-checks` reading in headless crates](backlog/performance-and-frame.md#release-overflow-checks-in-the-headless-crates-one-reading-of-its-cost-owner-2026-12-15) (12-15) — next exclusive timed batch
- [Outdoor primary rays + porous far raster on RTX & RENOIR](backlog/performance-and-frame.md#outdoor-primary-rays--porous-far-raster-on-rtx-and-renoir-2026-12-05-updated-2026-12-19) (12-05) — porous quad count past level 1
- [Smaller `gpu_far_field` rigs under 10 s](backlog/performance-and-frame.md#smaller-gpu_far_field-rigs-under-the-10-s-gate-line-plan-0033-close-2026-12-11) (12-11) — with Plan 0160
- [Build LOD shell from coarse path](backlog/performance-and-frame.md#a-lod-chunk-is-a-full-generation-mipped-the-lod-shell-from-the-coarse-path-2026-12-02) (12-02) — if post-0161 `load_lod` still binds
- [Live queue slice in flight](backlog/performance-and-frame.md#the-live-queues-slice-in-a-flight-2026-12-02) (12-02) — if flight drain looks slow
- [Long pre-roll fills worker 64 MiB image cap & start race](backlog/performance-and-frame.md#a-long-pre-roll-fills-the-workers-64-mib-image-cap-and-a-start-race-2026-12-02) (12-02) — worker pool eviction
- [Bake thread feed vs frame on RTX](backlog/performance-and-frame.md#the-bake-threads-feed-on-the-rtx-the-step-against-the-frame-2026-11-26) (11-26) — next `BakeQueue` throughput pass
- [Work off the render thread](backlog/performance-and-frame.md#work-off-the-render-thread-2026-11-26) (11-26) — acoustics worker, tick thread, async source switch
- [Cold first start, warm cave pre-roll and loading stutter](backlog/performance-and-frame.md#start-up-cold-first-start-warm-cave-pre-roll-and-loading-stutter-2026-11-16-to-2026-12-19) (11-16) — before next tester archive
- [Small residencies (`3,4` hang, `2,3` settle)](backlog/performance-and-frame.md#small-residencies---residency-34-hang-and-23--46-pre-roll-cap-2026-11-20) (11-20) — before `r_full < 6` use
- [Unpicked arms expiry ledger](backlog/performance-and-frame.md#unpicked-arms-each-with-the-date-it-leaves-by-owner-2026-12-15) (12-15) — checked every close
- [Frame ledger refresh and worker refocus](backlog/performance-and-frame.md#frame-ledger-refresh-and-worker-refocus-2026-11-10-2026-12-02) (11-10) — next full NFR §2 sweep

## World, streaming and structures

- [Full-stack engine physics slices 2–6 (`ADR-0127`)](backlog/world-and-streaming.md#full-stack-engine-physics-slices-26-adr-0127-owner-2026-12-19) (12-19) — local `Prop` carving, fracture + WGSL micro-rubble, structural stress, player coupling + CCD, joints/ragdolls, cellular + buoyancy after Plan 0172
- [Physics-to-audio contact, scrape and fracture event sink](backlog/world-and-streaming.md#physics-to-audio-contact-scrape-and-fracture-event-sink-owner-2026-12-19) (12-19) — non-authoritative `ContactEvent` buffer for foley & particles
- [Sub-voxel detail (`5 cm` and `2.5 cm`) on off-grid physics props](backlog/world-and-streaming.md#sub-voxel-detail-5-cm-and-25-cm-on-off-grid-physics-props-owner-2026-12-19) (12-19) — `detail: 1 | 2 | 4` on `svet-physics` `BodyKind::Prop`
- [3D spline stamps for tunnels, roads and riverbeds](backlog/world-and-streaming.md#3d-spline-stamps-for-tunnels-roads-and-riverbeds-owner-2026-12-19) (12-19) — fixed-point spline segments in `StampedSource` BVH
- [Compacted world save snapshots and op-log checkpoints](backlog/world-and-streaming.md#compacted-world-save-snapshots-and-op-log-checkpoints-owner-2026-12-19) (12-19) — packed dirty-chunk + `Prop` archive + op-log tail cursor
- [Sparse far-detail records and analytical far cliff strata](backlog/world-and-streaming.md#sparse-far-detail-records-and-analytical-far-cliff-strata-owner-2026-12-19) (12-19) — >1 km landmarks & sub-pixel strata fade
- [Far range past 1 km: 3D clip octaves (`2–6 km`) & curved 2.5D heightfield skirt (`3–20+ km`)](backlog/world-and-streaming.md#a-range-past-1-km-two-tier-horizon--3d-clip-octaves-26-km-and-curved-25d-heightfield-far-skirt-320-km-owner-2026-12-02-updated-2026-12-23) (12-08, updated 12-23) — Tier 1 `CLIP_LEVELS` `3 -> 4..6` after Plan 0166; Tier 2 toroidal curved heightfield skirt into `sky_aerial`'s `32 km` volume + BSM cloud shadows
- [Far-field cut readings](backlog/world-and-streaming.md#the-far-fields-cut-readings-owner-2026-12-09) (12-09) — only if window asks
- [Biomes beyond planting](backlog/world-and-streaming.md#biomes-beyond-the-planting-owner-2026-12-02) (12-02) — on owner request
- [Rivers and lakes by generation drainage](backlog/world-and-streaming.md#rivers-and-lakes-by-drainage-at-generation-owner-2026-12-02) (12-02) — consumer-side, paired with Water 2
- [Two-stage world source helper & declarative biome/ecotone recipes](backlog/world-and-streaming.md#two-stage-world-source-helper-and-declarative-biomeecotone-recipes-2026-11-19-2026-12-02-2026-12-22) (11-19, updated 12-22) — hot-reloaded terrain, moisture & scatter recipes for human/agent iteration
- [Versioned saves and logs migrated on load](backlog/world-and-streaming.md#versioned-saves-and-logs-migrated-on-load-2026-10-20) (10-20) — before shipped consumer saves
- [Grown tree trunk detail: branch collars and bark scars](backlog/world-and-streaming.md#grown-tree-trunk-detail-branch-collars-and-bark-scars-owner-2026-12-21) (12-21) — thickened branch junctions & healed bark scars/birch eyes in tree grower
- [Dedicated pine and conifer tree generation grammar](backlog/world-and-streaming.md#dedicated-pine-and-conifer-tree-generation-grammar-owner-2026-12-22-updated-2026-12-23) (12-22, updated 12-23) — whorled radial branch tiers, open bough gaps, flat needle-pad sprays & shared rotated bough/foliage-cluster bricks (CLAS analog)
- [Shoreline ecotone, moss-capped boulders, driftwood and dead standing snags](backlog/world-and-streaming.md#shoreline-ecotone-moss-capped-boulders-driftwood-and-dead-standing-snags-owner-2026-12-22) (12-22) — alpine/forest lake shore belts, top-face moss boulders, driftwood & bare forest snags
- [Multi-tier woodland undergrowth and moisture-zoned meadow patches](backlog/world-and-streaming.md#multi-tier-woodland-undergrowth-and-moisture-zoned-meadow-patches-owner-2026-12-22) (12-22) — 4-tier turf/wildflowers/plumes/ferns/shrubs zoned by moisture & shore proximity after Plans 0127 & 0174
- [High-contrast macro geological landmarks: sheer valleys, sea arches and colossal caverns](backlog/world-and-streaming.md#high-contrast-macro-geological-landmarks-sheer-valleys-sea-arches-and-colossal-caverns-owner-2026-12-23) (12-23) — sheer river valleys, basalt sea stacks/arches, isolated coastal peaks & glow-vine caverns contrasted against flat water/meadows (`@jj3maj` reference)

## Entities

- [Flagship 32-part & socketed example entities (`rover`, `wyvern`) and compiled `entity_sockets` example](backlog/entities.md#flagship-32-part--socketed-example-entities-rover-wyvern-and-compiled-entity_sockets-example-owner-2026-12-23) (12-23) — `ruins` rover (24 parts + socketed wheels/beacon), `castle` wyvern (26–30 parts, 3-joint wings) & compiled Rust `EntityMirror` + `Socket` example
- [Pathfinding over coarse grid and walkable map](backlog/entities.md#pathfinding-over-the-coarse-grid-and-the-walkable-map-2026-11-18-updated-2026-12-19) (11-18) — clearance classes, breach costs & jump links for AI navigation
- [Declarative clip state graphs and fixed-point blend trees in `svet-entity`](backlog/entities.md#declarative-clip-state-graphs-and-fixed-point-blend-trees-in-svet-entity-owner-2026-12-22) (12-22) — plain-text `.rig` state transitions, 1D/2D speed-turn blend trees & part-mask layers

## Tooling, tests and process

- [Residual CLI topic split and app-dependency edges](backlog/tooling-and-process.md#residual-cli-topic-split-and-app-dependency-edges-2026-12-02-updated-2026-12-19) (12-02) — ripe (Plan 0158 closed)
- [CI `llvmpipe` Mesa 26.2.6 tarball note](backlog/tooling-and-process.md#llvmpipe-on-ci-is-built-from-the-pinned-mesa-2626-tarball-2026-11-08) (11-08) — drop when runner ships Mesa >= 26.2.6
- [Run-to-run RTX variance & wall-paced pre-roll](backlog/tooling-and-process.md#run-to-run-rtx-pixel-variance-and-wall-paced-headless-pre-roll-2026-11-26) (11-26) — if test turns flaky
- [Windows draws 2–3x darker than Linux](backlog/tooling-and-process.md#windows-draws-23x-darker-than-linux-on-the-laptop-display-2026-11-15) (11-15) — next Windows boot check
- [Gamepad support in window](backlog/tooling-and-process.md#the-menu-with-a-gamepad-in-a-window-2026-11-16) (11-16) — next gamepad session
- [`F9` steps view drops window to ~14 fps](backlog/tooling-and-process.md#the-f9-steps-view-drops-the-window-to-14-fps-2026-11-21) (11-21) — M7 debug views
- [Forest dig at depth checked on RTX alone](backlog/tooling-and-process.md#forest-dig-at-depth-checked-on-rtx-alone-2026-11-27) (11-27) — soak coverage (Plan 0165 closed)
- [`svet-dst` storm shrink fails under heavy load](backlog/tooling-and-process.md#svet-dsts-storm-shrink-fails-under-heavy-parallel-load-plan-0129-close-2026-12-05) (12-05) — before next `svet-dst` plan
- [Per-job reserve/retire profiler spans](backlog/tooling-and-process.md#per-job-reserve-to-retire-profiler-spans-2026-11-19) (11-19) — streaming latency diagnostics
- [World-space debug lines and boxes](backlog/tooling-and-process.md#world-space-debug-lines-boxes-and-voxel-highlights-2026-11-19) (11-19) — M7 debug views
- [Typed protocol command line in bare `flythrough`](backlog/tooling-and-process.md#typed-protocol-command-line-in-the-bare-flythrough-window-2026-12-02-2026-12-12) (12-02) — optional non-editor console
- [Publish core crates to `crates.io` and `docs.rs`](backlog/tooling-and-process.md#publish-core-crates-to-cratesio-and-docsrs-owner-2026-12-19) (12-19) — package metadata, `cargo doc` & first published `0.x`
- [Contributor onboarding: `CONTRIBUTING.md` and Discussions](backlog/tooling-and-process.md#contributor-onboarding-contributingmd-discussions-and-starter-issues-owner-2026-12-19) (12-19) — community links and starter issues
- [Coverage-guided fuzzing (`cargo-fuzz`) on decoders and boundaries](backlog/tooling-and-process.md#coverage-guided-fuzzing-cargo-fuzz-on-decoders-and-boundaries-owner-2026-12-20) (12-20) — nocturnal fuzzing + pinned crash corpus in CI for `.vox`, logs, wire, audio and Wasm edges
- [Miri and ThreadSanitizer checks on `unsafe` and concurrent paths](backlog/tooling-and-process.md#miri-and-threadsanitizer-checks-on-unsafe-and-concurrent-paths-owner-2026-12-20) (12-20) — Miri on production `unsafe` sites and weekly TSan in soak on streaming and audio rings
- [Workspace-wide `cargo doc -D warnings` gate in CI](backlog/tooling-and-process.md#workspace-wide-cargo-doc--d-warnings-gate-in-ci-owner-2026-12-20) (12-20) — widen CI rustdoc check from `svet-render` to all library crates
- [Enforce `clippy::allow_attributes_without_reason` workspace-wide](backlog/tooling-and-process.md#enforce-clippyallow_attributes_without_reason-workspace-wide-owner-2026-12-20) (12-20) — require explicit `reason = "..."` on every `#[allow(...)]`
- [Deduplicate `CLIP_UNIFORM_BIT` and prune unused `svet_render::internals` exports](backlog/tooling-and-process.md#deduplicate-clip_uniform_bit-and-prune-unused-svet_renderinternals-exports-owner-2026-12-20) (12-20) — single WGSL prelude constant and white-box export sweep
- [Verify first green macOS CI and release archive run on main](backlog/tooling-and-process.md#verify-first-green-macos-ci-and-release-archive-run-on-main-plan-0175-close-2026-12-21) (12-21) — deferred Plan 0175 Phase 4 check on next `main` push / `v0.99.0` release & physical-Mac report zip
- [Native OS file dialogs, Wayland clipboard paste and `.vox` drag-and-drop](backlog/tooling-and-process.md#native-os-file-dialogs-wayland-clipboard-paste-and-vox-drag-and-drop-in-svet-editor-owner-2026-12-21-updated-2026-12-22) (12-21, updated 12-22) — `egui-winit` Wayland `Ctrl+V` clipboard, `rfd` / portal pickers & Wayland `.vox` drops
- [Profiler timeline viewport replay](backlog/tooling-and-process.md#profiler-timeline-viewport-replay-owner-2026-12-21) (12-21) — filmstrip thumbnails vs deterministic camera/op-log replay when scrubbing recorded sessions
- [Two remaining `2026-12-20` weekly soak failures on lavapipe](backlog/tooling-and-process.md#two-remaining-2026-12-20-weekly-soak-failures-on-lavapipe-02ce173b-2026-12-21) (12-21) — `gpu_outdoor` `D+0` ring `1.19 %` vs `1.15 %` & `gpu_wobble` `far +30` rest margin at `02ce173b`
- [Headless asset, rig and op-log project doctor (`check` subcommand)](backlog/tooling-and-process.md#headless-asset-rig-and-op-log-project-doctor-check-subcommand-owner-2026-12-22) (12-22) — windowless `.vox`/`.rig`/material/log linter with JSON diagnostics
- [Offline generated crate API digest and `llms-full.txt`](backlog/tooling-and-process.md#offline-generated-crate-api-digest-and-llms-fulltxt-owner-2026-12-23) (12-23) — compact per-crate public API summaries + compiled recipe index for external humans & agents (`raysynapse` reference)

## Close-review leftovers, by plan

Live technical items in [`backlog/close-review-leftovers.md`](backlog/close-review-leftovers.md): [0142](backlog/close-review-leftovers.md#plan-0142-2026-12-15) · [0140](backlog/close-review-leftovers.md#plan-0140-2026-12-13) · [0136](backlog/close-review-leftovers.md#plan-0136-2026-12-13) · [0133](backlog/close-review-leftovers.md#plan-0133-2026-12-13) · [0130](backlog/close-review-leftovers.md#plan-0130-2026-12-04) · [0128](backlog/close-review-leftovers.md#plan-0128-2026-12-04) · [0124 & 0115](backlog/close-review-leftovers.md#plan-0124--plan-0115-2026-12-05-2026-12-08) · [0121](backlog/close-review-leftovers.md#plan-0121-2026-12-03) · [0120](backlog/close-review-leftovers.md#plan-0120-2026-12-09) · [0089](backlog/close-review-leftovers.md#plan-0089-2026-11-30).

## Later apps

- [Layered integer-SDF/noise brushes with surface-paint mode](backlog/later-apps.md#layered-integer-sdf-and-noise-brushes-with-surface-paint-mode-owner-2026-12-19) (12-19) — editor sculpting tools
- [Hand-building belt, ghost preview, brushes and undo](backlog/later-apps.md#building-by-hand-material-belt-ghost-brush-preview-brushes-and-undo-archreon-2026-12-01) (12-01) — editor's first tool after Plan 0164
- [Full editor placing interface and asset browser](backlog/later-apps.md#full-editor-placing-interface-and-asset-browser-owner-2026-11-18-2026-12-11) (11-18) — multi-round `svet-editor` evolution
- [Editor setting tooltips and illustrated user manual](backlog/later-apps.md#editor-setting-tooltips-and-illustrated-user-manual-owner-2026-12-20) (12-20) — hover explanations for every Inspector setting + `docs/editor.md` with screenshots and examples
- [Unified editor and engine tool modes and exit UX](backlog/later-apps.md#unified-editor-and-engine-tool-modes-and-exit-ux-owner-2026-12-20) (12-20) — coherent active-tool state machine & unambiguous exit key across `svet-editor` and bare `flythrough`
- [Heightmap import and greedy-meshed glTF/OBJ export](backlog/later-apps.md#heightmap-import-and-greedy-meshed-gltf-and-obj-export-in-svet-assets-owner-2026-12-19) (12-19) — 16-bit heightfields & DCC mesh export in `svet-assets`
- [Multiplayer replication patterns for `svet-net` M9](backlog/later-apps.md#multiplayer-replication-patterns-for-svet-net-m9-owner-2026-12-19) (12-19) — `svet-net` M9 (`svet-dst` tested)
- [ADR-0007 missing Plan 0089's two wire messages](backlog/later-apps.md#adr-0007-does-not-name-plan-0089s-two-wire-messages-2026-12-01) (12-01) — next `svet-net` architect pass
- [Playable minimal starter game example with ECS and HUD](backlog/later-apps.md#playable-minimal-starter-game-example-with-ecs-and-game-hud-owner-2026-12-19) (12-19) — cohesive `~500–800` LOC template over `svet-runtime`
- [Browser WebGPU demo app and public documentation site](backlog/later-apps.md#browser-webgpu-demo-app-and-public-documentation-site-owner-2026-12-19) (12-19) — separate bounded Wasm/WebGPU demo + `rustdoc` site
- [Technical video devlog series and showcase clips](backlog/later-apps.md#technical-video-devlog-series-and-short-form-showcase-clips-owner-2026-12-19) (12-19) — YouTube devlogs & manual `@svet_voxel` X/Twitter short clips on Plan 0146 `--take`
- [Mesh-to-prefab voxelizer (`glTF` / `OBJ` import)](backlog/later-apps.md#mesh-to-prefab-voxelizer-gltf--obj-import-in-svet-assets-owner-2026-12-19) (12-19) — deterministic offline mesh voxelization in `svet-assets`
- [Hot-reloaded client scripting (`svet-script-lua`)](backlog/later-apps.md#hot-reloaded-client-scripting-with-svet-script-lua-mlua-owner-2026-12-19) (12-19) — `mlua` client hooks for rapid prototyping & mods
- [Headless and editor `place-physics` drop-and-settle placement](backlog/later-apps.md#headless-and-editor-place-physics-drop-and-settle-placement-owner-2026-12-22) (12-22) — offline `BodyWorld::step` prop settling into resting poses from `svet-editor` & CLI
- [Opt-in engine-drawn HTML/CSS game UI crate (`svet-ui`)](backlog/later-apps.md#opt-in-engine-drawn-htmlcss-game-ui-crate-svet-ui-owner-2026-12-22) (12-22) — WebView-free Flexbox/CSS/shaped-text `wgpu` overlay crate with lavapipe goldens & Lua/Rust bindings
- [Editor UI layout, visual discipline and inspector ergonomics](backlog/later-apps.md#editor-ui-layout-visual-discipline-and-inspector-ergonomics-owner-2026-12-22) (12-22) — 2-column label-left grids, `Engine`/`World`/`Material` split, vertical viewport tool rail, domain inspectors & `Log` toolbar
