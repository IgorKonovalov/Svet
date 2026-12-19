# Backlog

Active index of parked ideas, questions and owed follow-ups (dates in 2026). Full entries live in [`docs/backlog/`](backlog/) by area; cold ideas with no near use live in [`backlog-archive.md`](backlog-archive.md).

- **Keep this index under 3,000 words.** Write the full entry (under ~10 lines: context, mechanism, pick-up condition) in [`backlog/<area>.md`](backlog/) and add one pointer row here. Readings go in `docs/nfr/` or `docs/plans/logs/`.
- **An entry leaves when a plan or ADR takes it.** List it under [Taken by open plans and ADRs](#taken-by-open-plans-and-adrs) while open; delete both when the plan closes.
- **Cold ideas move to [`backlog-archive.md`](backlog-archive.md)** under a dated heading; move an archived entry back before picking it up.

| Area | File | Scope |
|---|---|---|
| [Next up](#next-up) | [`backlog/next-up.md`](backlog/next-up.md) | Ripe items whose pick-up condition is met |
| [Look and light](#look-and-light) | [`backlog/look-and-light.md`](backlog/look-and-light.md) | Sky, sun term, bake quality, exposure, water, haze |
| [Performance and the frame](#performance-and-the-frame) | [`backlog/performance-and-frame.md`](backlog/performance-and-frame.md) | Shaders, far raster, sync, startup, arms |
| [World, streaming and structures](#world-streaming-and-structures) | [`backlog/world-and-streaming.md`](backlog/world-and-streaming.md) | Forest, castle, mountains, far rings, terrain |
| [Entities](#entities) | [`backlog/entities.md`](backlog/entities.md) | Placement, smooth crawl, pathfinding, crowd scaling |
| [Tooling, tests and process](#tooling-tests-and-process) | [`backlog/tooling-and-process.md`](backlog/tooling-and-process.md) | CPU test binaries, soak, README stills, CLI, docs, editor |
| [Close-review leftovers, by plan](#close-review-leftovers-by-plan) | [`backlog/close-review-leftovers.md`](backlog/close-review-leftovers.md) | Non-blocking close-review items by closed plan |
| [Later apps](#later-apps) | [`backlog/later-apps.md`](backlog/later-apps.md) | Authoring, full editor tools, project site, videos |

## Taken by open plans and ADRs

- **Tall grass, 5 cm cosmetic blades, wind and variety**: [Plan 0127](plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) (approved 12-03).
- **Overgrown ruins look and planted far copies**: ADR-0090, [Plan 0116](plans/done/0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md) (closed 12-17; one-forest plan left).
- **Distant sunlit wall streaks** (12-05, [`logs/0134.md`](plans/logs/0134.md)) and **`cave_mouth.png` dark patch** (12-07): next outdoor-light window.
- **Weather haze** ([Plan 0036](plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)), **reflected sun and wakes** ([Plan 0034](plans/0034-water-surface-waves-reflection-refraction-underwater-fog.md)), **view distance in metres** ([Plan 0073](plans/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md)).
- **Chunk-scale dynamics** ([ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)) and **rigid-body collapse** ([ADR-0098](adrs/0098-collapse-is-rigid-bodies-in-fixed-point-detached-by-the-flood-fractured-by-seed-and-settled-back-into-voxels.md)): after M10.

## Standing close-review lists

- **Unpicked arms** ([full entry](backlog/performance-and-frame.md#unpicked-arms-each-with-the-date-it-leaves-by-owner-2026-12-15)) — expire at the first close in their area after the date unless used in a window since:
  - **Now:** `EntityLight::Own` (with `mode_banner.png` re-bless).
  - **After 2026-12-22 (`sky_light.rs`):** `Penumbra::Approach`, `KeyFar::Baked`, `KeyFarMix::Blend`, `SkyNormal::Face`, `KeyCover::Ray`.
  - **After 2026-12-22 (`frame/settings.rs`):** `FarSunStep::Disc`, `ShadowWalk::Full`, `StoreRead::Normal`, `LightWeights::Face`, `YoungFilter::Edges`, `HistoryKill::Gradient` (`gradient.wgsl`, strata target, `--history`).
  - **After 2026-12-22 (`lighting.*` rows):** `light_history_far` off, `sky_rays`, `sky_history`, `key_history`, `candidates`, `sky_bounce`, `column_wait`.
  - **Never expires:** `EntitySunShadow::Off` (slow-adapter switch, Plan 0140).
- **The README's images** ([full entry](backlog/tooling-and-process.md#the-readmes-images-what-is-left-after-the-re-shoot-of-2026-12-03)) — record stale `shoot-images.mjs --check` rows there by plan; re-shoot before a release tag.

## Next up

- [Second round of lean reviews](backlog/next-up.md#a-second-round-of-lean-reviews-after-the-open-lanes-land-owner-2026-12-05) (12-05) — after open lanes land
- [Read-only chunk handle](backlog/next-up.md#a-read-only-chunk-handle-the-last-write-path-past-the-worlds-writer-plan-0132-close-2026-12-05) (12-05) — next world-reader plan
- [Standing lister pool for bake queue](backlog/next-up.md#the-bake-queues-listing-spawns-a-short-lived-thread-per-batch-2026-12-01) (12-01) — ripe (`svet-render` chore)
- [Hue-keeping tone map for overlapping lights](backlog/next-up.md#overlapping-coloured-lights-go-white-a-hue-keeping-tone-map-2026-11-15) (11-15) — ripe (owner window)
- [Atmosphere, golden-hour haze and palette look](backlog/next-up.md#the-atmosphere-and-the-palette-do-most-of-the-work-archreon-2026-12-01) (12-01) — ripe (look track)
- [Smooth shading normal on foliage rows](backlog/next-up.md#rounded-leaf-clumps-a-smooth-shading-normal-on-foliage-rows-2026-12-02) (12-02) — ripe (window trial)
- [Tileable world-position colour per voxel](backlog/next-up.md#colour-from-a-picture-one-colour-per-voxel-by-world-position-archreon-2026-12-01) (12-01) — ripe (Rich trial)
- [Giant mushrooms region kind](backlog/next-up.md#giant-mushrooms-a-fungal-region-kind-owner-2026-12-02) (12-02) — ripe (world content)
- [Models over 16 parts and entity sockets](backlog/next-up.md#models-over-16-parts-and-one-model-attached-to-anothers-part-github-issue-1-2026-12-09) (12-09) — after lighting/far-field
- [Far field end fades into haze](backlog/next-up.md#the-far-fields-end-fades-into-the-haze-owner-window-0033k-2026-12-09) (12-09) — far-field follow-up
- [Far land fill narrowed to frame cone after jump](backlog/next-up.md#the-far-land-after-a-jump-an-order-narrowed-to-the-frame-owner-plan-0139-answer-11-2026-12-13) (12-13) — streaming order
- [Full tier queue in view order](backlog/next-up.md#the-full-tiers-queue-in-view-order-owner-plan-0139-answer-12-2026-12-13) (12-13) — streaming order
- [Mid-distance far cells read as cubes after jump](backlog/next-up.md#mid-distance-far-cells-read-as-cubes-on-the-plateau-after-the-fill-owner-window-0139a-2026-12-13) (12-13) — level-colour reading first
- [Skip `FAR_WALK` hit arm at night](backlog/next-up.md#the-hit-pass-keeps-its-far-walk-arm-at-night-plan-0141s-close-review-2026-12-14) (12-14) — next hit/sun-term plan
- [Grid-snapped cubemap backdrop past far levels](backlog/next-up.md#the-distant-land-as-a-cubemap-from-a-grid-snapped-origin-owner-2026-12-13) (12-13) — only if far shimmer stays
- [Endless multi-hue crystal cave scene](backlog/next-up.md#an-endless-crystal-cave-many-coloured-lights-as-a-demo-and-a-stress-reading-owner-2026-12-13) (12-13) — ripe (demo/stress scene)
- [Share rotated prefabs across placements](backlog/next-up.md#prefabs-shared-across-placements-not-copied) (11-19) — ripe (`StampedSource` / `stamp`)
- [Depth of field and motion blur for photo/takes](backlog/next-up.md#depth-of-field-and-motion-blur-as-a-photo-and-trailer-mode-owner-2026-11-29) (11-29) — after Plan 0146

## Look and light

- [Far-field contact GTAO with plane-distance bilateral filter](backlog/look-and-light.md#far-field-contact-gtao-with-plane-distance-bilateral-filter-owner-2026-12-19) (12-19) — after Option B 3D sun walk
- [Four-corner bilinear chunk climate and water tints](backlog/look-and-light.md#four-corner-bilinear-chunk-climate-and-water-tints-owner-2026-12-19) (12-19) — next biome / Water 1 pass
- [Canyon shadows, `F4` profile shimmer & profile discrepancies](backlog/look-and-light.md#canyon-shadows-f4-profile-shimmer-and-per-profile-discrepancies-owner-2026-12-18) (12-18) — post-audit look track (before 0146 / ruins look pass)
- [Level-1 sun term clamps tall trunks to 30 voxels](backlog/look-and-light.md#level-1-sun-term-clamps-tall-trunk-heights-to-30-voxels-store_area_max-plan-0145-phase-7-2026-12-17) (12-17) — far-to-near sun matching
- [Far-field cliffs past `r_full` read 1.0 sky vis](backlog/look-and-light.md#far-field-cliffs-past-r_full-read-10-sky-visibility-no-local-ao-or-canyon-horizon-plan-0145-phase-7-2026-12-17) (12-17) — next far lighting plan
- [Absent column shows neighbour faces while loading](backlog/look-and-light.md#an-absent-column-shows-its-neighbours-faces-through-the-hole-before-it-lands-plan-0145-phase-1-2026-12-16) (12-16) — if load hole shows
- [Far shimmer under jitter unattributed](backlog/look-and-light.md#the-fars-shimmer-under-the-jitter-has-no-mechanisms-owner-architect-plan-0136-phase-3-2026-12-12) (12-12) — after term split reading
- [Fallback mean leaking into entity pixels](backlog/look-and-light.md#a-fallbacks-mean-can-take-a-store-pixels-light-architect-2026-12-07) (12-07) — if entity tint shows
- [Narrow far-normal band stalls bake queue](backlog/look-and-light.md#a-narrow-far-normal-band-stalls-the-bake-queue-architect-2026-12-06) (12-06) — parked
- [Other worlds' skies (Moon, Mars, Titan, Saturn)](backlog/look-and-light.md#other-worlds-skies-the-moon-mars-titan-inside-saturns-clouds-owner-2026-12-06) (12-06) — after clouds and night sky
- [Haze weight and humidity driver](backlog/look-and-light.md#the-haze-too-heavy-and-too-near-humidity-as-its-driver-owner-2026-12-06) (12-06) — with clouds 1 or weather
- [Provisional sky glow in closed hall](backlog/look-and-light.md#a-provisional-sky-glows-in-a-closed-hall-owner-2026-12-04) (12-04) — if visible in window
- [Parent sky mean mixes covered and open faces](backlog/look-and-light.md#a-parents-sky-mean-mixes-covered-and-open-faces-plan-0124-phase-7-2026-12-05) (12-05) — if dim rooms show
- [One-second FSR 2 history settle after turn](backlog/look-and-light.md#a-second-of-settling-after-a-turn-fsr-2s-history-owner-2026-11-26) (11-26) — if named in window
- [Exposure at pit mouth and dug interiors](backlog/look-and-light.md#the-exposure-at-a-pits-mouth-and-how-dug-interiors-should-look-owner-2026-11-20-2026-11-27) (11-20) — look track
- [Black band between canopy and sky at 20 m](backlog/look-and-light.md#a-black-band-between-the-forest-canopy-and-the-sky-seen-from-20-m-up-2026-11-26) (11-26) — canopy look
- [Dotted rows and moire on low-sun slopes](backlog/look-and-light.md#dotted-rows-and-moire-on-near-slopes-under-a-low-sun-owners-window-2026-12-06) (12-06) — paired with grass rings
- [Rings of dark dots on grass slopes](backlog/look-and-light.md#rings-of-dark-dots-on-grass-slopes-window-0133-2026-12-12) (12-12) — paired with slope moire
- [Majority mip drops 1–2 voxel roofs](backlog/look-and-light.md#a-mip-by-majority-can-drop-a-roof-one-or-two-voxels-thick) (11-22) — coarse mip rule
- [Mip exposure at chunk boundary face](backlog/look-and-light.md#mip-exposure-at-a-chunk-face-a-surface-on-the-face-between-two-chunks-downsamples-to-the-material-below-plan-0113-phase-4-2026-12-01) (12-01) — decoration mip rule
- [Fired list-lights visibility grain](backlog/look-and-light.md#the-fired-lights-grain-the-list-lights-visibility-on-a-running-mean) (11-18) — when consumer fires flares
- [`Uniform` emitter brick emits no light samples](backlog/look-and-light.md#a-uniform-emitter-brick-gives-no-light-samples) (11-13) — large emitter shapes
- [Darker scenes and seed-varied light intensity](backlog/look-and-light.md#darker-scenes-and-light-intensity-varied-by-seed-2026-11-15) (11-15) — after Windows gamma check
- [Light shafts inside structures and haze](backlog/look-and-light.md#light-shafts-inside-structures-and-through-haze-owner-2026-11-20) (11-20) — arm of clouds 1
- [Local game-writable smoke and valley fog volume](backlog/look-and-light.md#smoke-and-valley-fog-a-game-writable-local-media-volume-wanted-owner-2026-12-02) (12-02) — M8 media volume
- [Mirrors, lenses and turning lighthouse](backlog/look-and-light.md#mirrors-lenses-and-a-turning-lighthouse-owner-2026-12-03) (12-03) — after Plan 0034 reflections
- [Castle root light fixes outline](backlog/look-and-light.md#root-light-fixes-after-the-castles-window-a-plans-outline-owner-2026-12-08) (12-08) — look track after Plan 0146
- [Glass lit by sky behind it](backlog/look-and-light.md#glass-lit-by-the-sky-behind-it-not-self-lit-owner-2026-12-08) (12-08) — castle root light fixes
- [Blotchy dim-interior indirect light at dawn](backlog/look-and-light.md#blotchy-indirect-light-in-a-dim-interior-and-on-walls-at-dawn-owner-2026-12-08) (12-08) — castle root light fixes
- [Smeared stripes over church side windows](backlog/look-and-light.md#smeared-stripes-over-the-churchs-side-windows-owner-2026-12-08) (12-08) — castle root light fixes
- [Unbaked-nave sky-ray fireflies (`castle_sun_nave_golden`)](backlog/look-and-light.md#unbaked-roofed-interior-sky-ray-fireflies-in-castle_sun_nave_golden-soak-2026-12-19) (12-19) — Look Polish wave (`v0.99.0`, intentionally un-blessed)
- [Per-source indirect light](backlog/look-and-light.md#per-source-indirect-light-2026-10-22-reaffirmed-2026-11-04) (10-22) — when consumer torches need bounce
- [World-space light grid past 16 lights](backlog/look-and-light.md#more-than-sixteen-lights-a-world-space-light-grid-2026-11-10) (11-10) — when scene exceeds 16 lights
- [Flowing water field, waves and river slope](backlog/look-and-light.md#flowing-water-on-screen-a-flow-field-flow-aligned-waves-a-rivers-slope-2026-12-02) (12-02) — water 2
- [Cosmetic GPU height field over moving water](backlog/look-and-light.md#moving-water-drawn-through-a-cosmetic-gpu-height-field-over-the-liquid-voxels-2026-12-02) (12-02) — water 2
- [Trunk under own crown gets no settled sun](backlog/look-and-light.md#a-trunk-under-its-own-crown-gets-no-sun-once-settled-owner-2026-12-15) (12-15) — woods light plan
- [Lit strip in shadow and dark band on ruins lake](backlog/look-and-light.md#a-lit-strip-in-a-shadow-and-a-dark-band-on-the-ruins-lake-at-rest-owner-2026-12-15) (12-15) — look or water 1
- [White frame 0 in headless runs](backlog/look-and-light.md#frame-0-of-a-headless-run-is-white-2026-12-15) (12-15) — exposure start
- [Sun walk levers and entity light-pass cost](backlog/look-and-light.md#the-sun-walks-levers-not-taken-and-the-light-passs-cost-with-entities-plan-0140-2026-12-13) (12-13) — next entity render reading
- [Fresh hole light lands a frame late in scene B](backlog/look-and-light.md#a-fresh-holes-light-lands-a-frame-late-in-scene-b-owner-2026-12-15) (12-15) — dig-light look plan

## Performance and the frame

- [Portable on RENOIR misses 33.3 ms while loading](backlog/performance-and-frame.md#portable-on-the-baseline-igpu-misses-its-333-ms-line-while-the-view-loads-renoir-2026-12-16) (12-16) — post-0149 settled 22.8–25.2 ms met; forest refine 36.7 ms & `--path outdoor` flight open
- [Release `overflow-checks` reading in headless crates](backlog/performance-and-frame.md#release-overflow-checks-in-the-headless-crates-one-reading-of-its-cost-owner-2026-12-15) (12-15) — next exclusive timed batch
- [Landing fade tap costs `gpu:temporal` +0.15 ms](backlog/performance-and-frame.md#the-landing-fades-code-in-the-tap-costs-gputemporal-015-ms-at-rest-plan-0131s-close-2026-12-15) (12-15) — temporal perf track
- [Hit pass without far field over 3.0 ms outdoors](backlog/performance-and-frame.md#the-hit-pass-with-no-far-field-reads-over-its-30-ms-line-outdoors-on-the-rtx-2026-12-05) (12-05) — hit perf track
- [Far raster half of RENOIR march in ruins](backlog/performance-and-frame.md#the-far-raster-is-half-the-renoirs-march-in-the-ruins-at-portable-plan-0139-phase-1-2026-12-13) (12-13) — post-0144/0149 Portable ruins 5.09 ms; forest porous copies 11.09 ms / far range open
- [Far-field column tiles dominate sync while filling](backlog/performance-and-frame.md#the-far-fields-column-tiles-are-its-syncs-largest-cost-while-filling-plan-0139-phase-6-2026-12-13) (12-13) — unchanged-texel skip left for next far-field plan (Plan 0151 cut queue/mips)
- [Start wait for far ground on slow source](backlog/performance-and-frame.md#the-starts-wait-for-the-far-ground-on-a-slow-source-plan-0139-owner-answer-10-2026-12-13) (12-13) — far-field sync batching / ruins coarse column sharing (Plan 0150 cut ruins band/halo/site cost)
- [Ruins far levels fill for minutes](backlog/performance-and-frame.md#the-ruins-far-levels-fill-for-minutes-owner-2026-12-15) (12-15) — re-read after Plan 0150; far-field follow-up
- [Per-level far fill time after first frame](backlog/performance-and-frame.md#each-far-levels-fill-time-after-the-first-frame-plan-0033s-close-2026-12-11) (12-11) — next far-field reading
- [Smaller `gpu_far_field` rigs under 10 s](backlog/performance-and-frame.md#smaller-far-rigs-under-the-10-s-line-plan-0033s-close-2026-12-11) (12-11) — next `gpu_far_field` touch
- [Build LOD shell from coarse path](backlog/performance-and-frame.md#a-lod-chunk-is-a-full-generation-mipped-the-lod-shell-from-the-coarse-path-2026-12-02) (12-02) — clip/LOD shell unify
- [Live queue slice in flight on stable no-record](backlog/performance-and-frame.md#the-live-queues-slice-in-a-flight-read-again-on-the-stable-no-record-image-2026-12-02) (12-02) — if flight drain looks slow
- [Long pre-roll fills worker image cap & start race](backlog/performance-and-frame.md#a-long-pre-roll-fills-the-workers-image-cap-and-a-race-in-the-start-2026-12-02) (12-02) — startup/streaming
- [Bake thread feed vs frame on RTX](backlog/performance-and-frame.md#the-bake-threads-feed-on-the-rtx-the-step-against-the-frame-2026-11-26) (11-26) — next bake-thread plan
- [Work off the render thread](backlog/performance-and-frame.md#work-off-the-render-thread-what-the-review-of-2026-11-26-parked) (11-26) — parked
- [Cold first start, light pre-roll and loading stutter](backlog/performance-and-frame.md#start-up-the-cold-first-start-the-light-pre-roll-and-the-loading-stutter-2026-11-16-to-2026-11-27) (11-16) — when consumer asks
- [Small residencies (`3,4` hang, `2,3` settle)](backlog/performance-and-frame.md#small-residencies-a-headless-run-at---residency-34-hangs-and-the-pre-roll-never-settles-at-23-or-46) (11-20) — before small-residency use
- [CPU-drawn first frame before GPU device](backlog/performance-and-frame.md#a-cpu-drawn-first-frame-before-the-device) (11-16) — if blank start reported
- [Beam prepass or distance value per brick](backlog/performance-and-frame.md#a-beam-prepass-or-a-distance-value-per-brick-near-field) (12-01) — RENOIR steps reading first
- [Shader toolchain spike](backlog/performance-and-frame.md#the-shader-toolchain-spike-another-compiler-pipeline-constants-narrower-targets-2026-10-31) (10-31) — beside Plan 0110
- [Split shipped settings from debug levers](backlog/performance-and-frame.md#shipped-settings-split-from-debug-levers-one-lighting-default-owner-2026-12-04) (12-04) — ripe on tools lane
- [Unpicked arms expiry list](backlog/performance-and-frame.md#unpicked-arms-each-with-the-date-it-leaves-by-owner-2026-12-15) (12-15) — checked every close
- [Budget lines over with no owner](backlog/performance-and-frame.md#budget-lines-over-with-no-owner) (11-10) — frame ledger refresh
- [Plan 0117 sync throughput and worker refocus](backlog/performance-and-frame.md#plan-0117s-followups-the-syncs-throughput-and-the-refocus-on-the-workers-2026-12-02) (12-02) — with fast-flight upload
- [Settled start slow on `--source ruins`](backlog/performance-and-frame.md#settled-start-never-settles-on---source-ruins-2026-12-08) (12-08) — re-read after Plan 0150; LOD shell residency
- [Fast flight outruns generation at 30 m/s](backlog/performance-and-frame.md#fast-flight-outruns-generation-at-30-ms-owners-windows-2026-12-05-and-2026-12-06) (12-05) — 30 m/s window check
- [Mirror uploads fraction of 30 m/s flight](backlog/performance-and-frame.md#the-streamed-mirror-uploads-a-fraction-of-what-a-fast-flight-lands-2026-12-04) (12-04) — paired with 30 m/s entry

## World, streaming and structures

- [Sparse far-detail records and analytical far cliff strata](backlog/world-and-streaming.md#sparse-far-detail-records-and-analytical-far-cliff-strata-owner-2026-12-19) (12-19) — castle far field / > 1 km range
- [Sibling-geometry streaming priority and atomic parent-hold](backlog/world-and-streaming.md#sibling-geometry-streaming-priority-and-atomic-parent-hold-fallback-owner-2026-12-19) (12-19) — streaming order / load holes
- [Spatial-hash dithered slopes and `no_libm` hardening](backlog/world-and-streaming.md#spatial-hash-dithered-slope-transitions-and-no_libm-determinism-hardening-owner-2026-12-19) (12-19) — next terrain / determinism chore
- [One forest: pick grown trees, remove classic](backlog/world-and-streaming.md#one-forest-the-grown-trees-picked-at-a-window-classic-removed-owner-2026-12-04) (12-04) — world lane #1
- [Stamped castle's far field](backlog/world-and-streaming.md#a-stamped-castles-far-field-the-hills-past-the-castle-owner-2026-12-15) (12-15) — world lane #2 (intersecting castle coarse path; disjoint fast path landed in Plan 0150)
- [Mountains with 1.5 km relief](backlog/world-and-streaming.md#the-mountains-15-km-of-relief-a-new-plan-owner-2026-12-15) (12-15) — world lane #3
- [Far range past 1 km by pixel footprint](backlog/world-and-streaming.md#a-range-past-1-km-levels-and-radii-by-pixel-footprint-more-octaves-owner-2026-12-08) (12-08) — after core world lane
- [Far-field cut readings](backlog/world-and-streaming.md#the-far-fields-cut-readings-the-strip-re-read-the-exit-line-the-forest-tables-owner-2026-12-09) (12-09) — only if window asks
- [Horizon past 2 km (clip levels > 4)](backlog/world-and-streaming.md#a-horizon-past-2-km-clip-levels-beyond-the-fourth-2026-12-02) (12-02) — future far-field plan
- [Biomes beyond planting](backlog/world-and-streaming.md#biomes-beyond-the-planting-owner-2026-12-02) (12-02) — on owner request
- [Overall canyon look & strata (Grand Canyon USA reference)](backlog/world-and-streaming.md#overall-canyon-look-and-strata-against-grand-canyon-usa-reference-owner-2026-12-05-2026-12-18) (12-05, 12-18) — post-audit ruins look pass
- [Rivers and lakes by generation drainage](backlog/world-and-streaming.md#rivers-and-lakes-by-drainage-at-generation-2026-12-02) (12-02) — terrain/water follow-up
- [Consumer-side node graph for terrain rules](backlog/world-and-streaming.md#a-node-graph-for-terrain-rules-consumer-side-owner-2026-11-29) (11-29) — multi-biome consumer tool
- [Two-stage world source (shape, then slope)](backlog/world-and-streaming.md#a-two-stage-world-source-shape-then-decorate-by-slope) (11-19) — terrain recipes
- [Foundation under snapped structure](backlog/world-and-streaming.md#a-foundation-under-a-snapped-structure) (11-19) — with Plan 0084
- [Versioned saves and logs migrated on load](backlog/world-and-streaming.md#versioned-saves-and-logs-migrated-on-load) (10-20) — before shipped consumer saves

## Entities

- [Entities placed cleanly in tester scene](backlog/entities.md#entities-in-a-tester-scene-owner-2026-12-15) (12-15) — entities track
- [Smooth support surface for sporadic spider crawl](backlog/entities.md#the-spiders-movement-is-sporadic-not-smooth-owner-window-0133-2026-12-12) (12-12) — own plan on entities track
- [Pathfinding over coarse grid and walkable map](backlog/entities.md#pathfinding-over-the-coarse-grid-and-the-walkable-map) (11-18) — when consumer needs AI navigation
- <a id="hundreds-or-thousands-of-entities"></a>[Hundreds or thousands of entities](backlog/entities.md#hundreds-or-thousands-of-entities) (11-16) — when > 64 on screen needed
- [Remove built-in walker and scripted circle](backlog/entities.md#the-built-in-walker-and-its-scripted-circle-go-now-the-tester-archive-ships-the-library) (11-18) — ripe removal chore

## Tooling, tests and process

- [Redesign README on Bonsai + Voxelize layout for v0.99.0](backlog/tooling-and-process.md#redesign-readmemd-on-bonsai-and-voxelize-layout-for-v0990-owner-2026-12-19) (12-19) — after Look Polish wave (0153–0155)
- [Editor idle-draw throttle, warm capture & worldgen overlays](backlog/tooling-and-process.md#editor-idle-draw-throttle-warm-capture-daemon-and-worldgen-overlays-owner-2026-12-19) (12-19) — next `svet-editor` / rehearsal pass
- [Quick tier skips building logic component](backlog/tooling-and-process.md#the-quick-tier-never-builds-the-logic-component-orchestrator-2026-12-16) (12-16) — next tooling chore
- [Reading-test census and removal chore](backlog/tooling-and-process.md#a-census-of-the-reading-tests-then-a-removal-chore-owner-2026-12-15) (12-15) — after first green weekly soak
- [Warm `--pre-roll near` for rehearsals and strips](backlog/tooling-and-process.md#rehearsals-and-load-strips-start-as-a-window-does---pre-roll-near-the-second-run-owner-2026-12-15) (12-15) — `rehearse-window.mjs` chore
- [Findings at Plan 0131's close](backlog/tooling-and-process.md#found-at-plan-0131s-close-none-of-it-the-plans-close-review-2026-12-15) (12-15) — RTX 5 fixed in 0147; 2 gate goldens left
- [Soak tests red on main (`fresh_hole` B dig 5)](backlog/tooling-and-process.md#soak-tests-red-on-main-plan-0142s-close-review-2026-12-15) (12-15) — soak triage
- [Weekly soak of 2026-12-16 triaged](backlog/tooling-and-process.md#the-weekly-soak-of-2026-12-16-triaged-chore-soak-triage-2026-12-16) (12-16) — recorded history
- [The README's images left after 2026-12-03](backlog/tooling-and-process.md#the-readmes-images-what-is-left-after-the-re-shoot-of-2026-12-03) (12-03) — before next release tag
- [Plan 0090 stamp scene and key-mean fade reading](backlog/tooling-and-process.md#plan-0090-owes-a-stamp-scene-and-a-reading-of-the-key-means-fade-in-2026-11-18) (11-18) — before Plan 0090 redraft
- [One `gpu` test binary and smaller debug info](backlog/tooling-and-process.md#builds-write-less-one-gpu-test-binary-smaller-debug-info-owner-2026-12-01) (12-01) — after CPU binary consolidation
- [Flag census and reading-rig removal](backlog/tooling-and-process.md#reading-rigs-out-of-the-default-testbed-a-flag-census-then-a-removal-chore-owner-2026-12-04) (12-04) — tools lane flag-removal chore
- [Interleaved pairs or counts trial review](backlog/tooling-and-process.md#timing-inside-a-phase-as-interleaved-pairs-or-counts-a-trial-owner-2026-12-04) (12-04) — active perf convention
- [Word-cap gate on `nfr.md`](backlog/tooling-and-process.md#a-word-cap-on-nfrmd-in-a-gate-owner-2026-12-04) (12-04) — doc-gate chore
- [`flythrough.md` points at `--help`](backlog/tooling-and-process.md#flythroughmd-points-at---help-and-loses-its-flag-copy-owner-2026-12-01-and-2026-12-04) (12-01) — ripe docs chore
- [Codebase review CLI chores](backlog/tooling-and-process.md#the-codebase-reviews-larger-chores-2026-12-02) (12-02) — next CLI edit
- [CI `llvmpipe` Mesa 26.2.6 tarball note](backlog/tooling-and-process.md#llvmpipe-on-ci-is-built-from-the-mesa-2626-tarball) (11-08) — CI reference
- [Run-to-run RTX variance & machine-paced pre-roll](backlog/tooling-and-process.md#renders-on-the-rtx-that-differ-run-to-run-and-a-headless-pre-roll-paced-by-the-machine-2026-11-26) (11-26) — if test turns flaky
- [Windows draws 2–3x darker than Linux](backlog/tooling-and-process.md#windows-draws-the-whole-image-two-to-three-times-darker-than-linux) (11-15) — Windows swapchain sRGB check
- [Gamepad support in tester/app menu](backlog/tooling-and-process.md#the-menu-with-a-gamepad-in-a-window) (11-16) — menu polish
- [F9 steps view drops window to ~14 fps](backlog/tooling-and-process.md#the-f9-steps-view-drops-the-window-to-about-14-fps) (11-21) — debug view perf
- [Forest dig at depth checked on RTX only](backlog/tooling-and-process.md#the-forest-dig-at-depth-is-checked-by-name-on-the-rtx-alone-2026-11-27) (11-27) — soak coverage
- [`svet-dst` storm shrink fails under load](backlog/tooling-and-process.md#svet-dsts-storm-shrink-fails-under-load-plan-0129-close-2026-12-05) (12-05) — before next `svet-dst` plan
- [`the_underground_eye_streamed` leak & slow drain](backlog/tooling-and-process.md#the_underground_eye_streamed-passes-without-its-leak-and-its-queue-bakes-one-chunk-in-240-frames-2026-11-26) (11-26) — before column-wait changes
- [Second `Frame` on rig & dig rig queue drain](backlog/tooling-and-process.md#a-second-frame-on-one-rig-does-not-drain-its-bake-queue-and-the-dig-rigs-queue-never-drains) (11-26) — test rig cleanup
- [Dug chunk settled light vs one-shot bake](backlog/tooling-and-process.md#a-dug-chunks-settled-light-differs-from-a-one-shot-bake) (11-10) — bake parity
- [Mouse pointing and text events for app menu](backlog/tooling-and-process.md#mouse-pointing-and-text-events-for-the-apps-menu) (11-16) — superseded/paired with `egui` editor
- [Documentation site (`mdBook` + `rustdoc`)](backlog/tooling-and-process.md#a-documentation-site) (11-11) — when owner asks
- [Consumer settings file in render example](backlog/tooling-and-process.md#a-consumers-settings-file-in-the-render-example) (11-12) — with Plan 0073
- [Per-job reserve/retire profiler tracking](backlog/tooling-and-process.md#per-job-performance-tracking-reserve-retire-and-scopes-per-streaming-and-bake-job) (11-19) — streaming latency diagnostics
- [World-space debug lines and boxes](backlog/tooling-and-process.md#world-space-debug-lines-lines-boxes-and-a-highlighted-voxel-over-the-frame) (11-19) — M7 debug views
- [Typed command line in window over inspector](backlog/tooling-and-process.md#a-typed-command-line-in-the-window-on-the-inspectors-words-2026-12-02) (12-02) — ripe editor/window feature
- [Editor iteration after Plan 0138](backlog/tooling-and-process.md#the-editor-iterate-after-plan-0138-owner-2026-12-12) (12-12) — tools lane after Plan 0073

## Close-review leftovers, by plan

Full per-plan notes in [`backlog/close-review-leftovers.md`](backlog/close-review-leftovers.md): [0142](backlog/close-review-leftovers.md#plan-0142s-leftovers-close-review-2026-12-15) · [0136](backlog/close-review-leftovers.md#plan-0136s-leftovers-close-review-2026-12-13) · [0140](backlog/close-review-leftovers.md#plan-0140s-leftovers-close-review-2026-12-13) · [0133](backlog/close-review-leftovers.md#plan-0133s-leftovers-close-review-2026-12-13) · [0138](backlog/close-review-leftovers.md#plan-0138s-leftovers-close-review-2026-12-12) · [0120](backlog/close-review-leftovers.md#plan-0120s-leftovers-close-review-2026-12-09) · [0115](backlog/close-review-leftovers.md#plan-0115s-leftovers-close-review-2026-12-08) · [0129](backlog/close-review-leftovers.md#plan-0129s-leftovers-close-review-2026-12-05) · [0124](backlog/close-review-leftovers.md#plan-0124s-leftovers-close-review-2026-12-05) · [0130](backlog/close-review-leftovers.md#plan-0130s-leftovers-close-review-2026-12-04) · [0128](backlog/close-review-leftovers.md#plan-0128s-leftovers-close-review-2026-12-04) · [0126](backlog/close-review-leftovers.md#plan-0126s-leftovers-close-review-2026-12-03) · [0125](backlog/close-review-leftovers.md#plan-0125s-leftovers-close-review-2026-12-03) · [0122](backlog/close-review-leftovers.md#plan-0122s-leftovers-close-review-2026-12-02-re-close-2026-12-03) · [0114](backlog/close-review-leftovers.md#plan-0114s-leftovers-close-review-2026-12-08) · [0121](backlog/close-review-leftovers.md#plan-0121s-leftovers-close-review-2026-12-03) · [0119](backlog/close-review-leftovers.md#plan-0119s-leftovers-close-review-2026-12-02) · [0071](backlog/close-review-leftovers.md#plan-0071s-leftovers-close-review-2026-12-03) · [0112](backlog/close-review-leftovers.md#plan-0112s-leftovers-close-review-2026-12-01) · [0091](backlog/close-review-leftovers.md#plan-0091s-leftovers-close-review-2026-12-01) · [0117](backlog/close-review-leftovers.md#plan-0117s-leftovers-close-review-2026-12-02) · [0111](backlog/close-review-leftovers.md#plan-0111s-leftovers-close-review-2026-11-28) · [0109](backlog/close-review-leftovers.md#plan-0109s-leftovers-close-review-2026-11-27) · [0108](backlog/close-review-leftovers.md#plan-0108s-leftovers-close-review-2026-11-27) · [0107](backlog/close-review-leftovers.md#plan-0107s-leftovers-close-review-2026-11-27) · [0105](backlog/close-review-leftovers.md#plan-0105s-leftovers-close-review-2026-11-27) · [0101 & 0099](backlog/close-review-leftovers.md#plan-0101s-and-0099s-leftovers-the-record-by-rule-the-bake-thread-2026-11-26) · [0100](backlog/close-review-leftovers.md#plan-0100s-leftovers-close-review-2026-11-25) · [0098/0097/0094](backlog/close-review-leftovers.md#plan-0098s-0097s-and-0094s-leftovers-2026-11-20-to-2026-11-24) · [0096](backlog/close-review-leftovers.md#plan-0096s-leftovers-close-review-2026-11-23) · [0083](backlog/close-review-leftovers.md#plan-0083s-leftovers-close-review-2026-11-19) · [0044 & 0106](backlog/close-review-leftovers.md#plan-0044s-and-0106s-leftovers-2026-11-16-2026-11-26) · [0102](backlog/close-review-leftovers.md#plan-0102s-leftovers-the-close-2026-11-25) · [0089](backlog/close-review-leftovers.md#plan-0089s-followups-close-review-2026-11-30) · [0113](backlog/close-review-leftovers.md#plan-0113s-followups-close-review-2026-12-01).

## Later apps

- [Layered integer-SDF/noise brushes with surface-paint mode](backlog/later-apps.md#layered-integer-sdf-and-noise-brushes-with-surface-paint-mode-owner-2026-12-19) (12-19) — editor tools & ADR-0072 authoring
- [Multiplayer replication patterns for `svet-net` M9](backlog/later-apps.md#multiplayer-replication-patterns-for-svet-net-m9-owner-2026-12-19) (12-19) — `svet-net` M9 (`svet-dst` tested)
- [ADR-0007 missing Plan 0089's two wire messages](backlog/later-apps.md#adr-0007-does-not-name-plan-0089s-two-wire-messages) (12-01) — next `svet-net` architect pass
- [In-window menu future beside inspector](backlog/later-apps.md#the-in-window-menus-future-beside-the-inspector-owner-2026-12-01) (12-01) — after editor settles
- [Designer authoring: level/logic text & compiler](backlog/later-apps.md#designer-authoring-level-and-logic-text-a-separate-compiler-an-editor-over-the-text) (11-17) — ADR-0072 (unscheduled)
- [Full editor with placing interface](backlog/later-apps.md#a-proper-editor-interface-like-unitys-or-godots-with-the-placing-interface-owner-2026-11-18-2026-11-29) (11-18) — future editor milestone
- [Hand-building belt, ghost preview, brushes, undo](backlog/later-apps.md#building-by-hand-a-belt-of-materials-a-ghost-preview-brushes-undo-archreon-2026-12-01) (12-01) — editor's first tool
- [Project site first, WebGPU demo later](backlog/later-apps.md#the-project-site-a-page-first-the-webgpu-demo-after-owner-2026-10-16-2026-12-03) (12-03) — when owner asks
- [Showcase videos](backlog/later-apps.md#showcase-videos-like-the-ones-that-inspired-us-owner-2026-12-02) (12-02) — started by Plan 0146
