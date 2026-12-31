# Backlog

Active index of parked ideas, questions and owed follow-ups (dates in 2026); concrete defects in shipped code live in [`bugs.md`](bugs.md). Full entries live in [`docs/backlog/`](backlog/) by area; cold ideas with no near use live in [`backlog-archive.md`](backlog-archive.md).

- **Keep this index under 3,000 words.** Write the full entry (under ~10 lines: context, mechanism, pick-up condition) in [`backlog/<area>.md`](backlog/) and add one pointer row here. Readings go in `docs/nfr/` or `docs/plans/logs/`.
- **An entry leaves when a plan or ADR takes it.** List it under [Taken by open plans and ADRs](#taken-by-open-plans-and-adrs) while open; delete both when the plan closes.
- **Cold ideas move to [`backlog-archive.md`](backlog-archive.md)** under a dated heading; move an archived entry back before picking it up.

| Area | File | Scope |
|---|---|---|
| [Next up](#next-up) | [`backlog/next-up.md`](backlog/next-up.md) | Ripe items whose pick-up condition is met |
| [Look and light](#look-and-light) | [`backlog/look-and-light.md`](backlog/look-and-light.md) | Sky, exposure, media volumes, multi-bounce GI |
| [Performance and the frame](#performance-and-the-frame) | [`backlog/performance-and-frame.md`](backlog/performance-and-frame.md) | 300+ entity BVH, porous >1 km raster, bake feed, startup |
| [World, streaming and structures](#world-streaming-and-structures) | [`backlog/world-and-streaming.md`](backlog/world-and-streaming.md) | Physics 4–6, splines, biomes, drainage, saves |
| [Entities](#entities) | [`backlog/entities.md`](backlog/entities.md) | Walkable-grid AI pathfinding, blend trees, 32-part rigs |
| [Tooling, tests and process](#tooling-tests-and-process) | [`backlog/tooling-and-process.md`](backlog/tooling-and-process.md) | CI lavapipe, fuzz/Miri, project doctor, M7 debug lines, soak baseline |
| [Close-review leftovers, by plan](#close-review-leftovers-by-plan) | [`backlog/close-review-leftovers.md`](backlog/close-review-leftovers.md) | Live non-blocking close-review items by closed plan |
| [Later apps](#later-apps) | [`backlog/later-apps.md`](backlog/later-apps.md) | Editor sculpting brushes, `svet-assets` glTF/OBJ, `svet-net` M9 |

## Taken by open plans and ADRs

- **Showcase Cavern 2.0 pale-limestone megacave rebuild, semi-transparent emissive materials (`TRANSLUCENT` + `emission`) and `sky_vis`-gated underground cave water**: [Plan 0214](plans/0214-showcase-cavern-translucent-emission-and-cave-water.md).
- **Diegetic spatial audio, submerged hydrophone filter, portal/surf/bioacoustic emitters, material footsteps, `ContactEvent`/`EditResult` foley and CC0 sample-based thunder ([ADR-0151](adrs/0151-diegetic-spatial-audio-submerged-hydrophone-filter-and-consumer-thunder-samples.md))**: [Plan 0215](plans/0215-diegetic-spatial-audio-foley-and-cc0-thunder.md).
- **Clouds 2: `skirt_rings`-coupled orographic valley cloud seas and ridge uplift, `cloud_bsm` + `> 4 km` `far_skirt` cloud-shadow tail, `sky_aerial` cloud haze, climate regimes and fibrous wind-sheared cirrus**: [Plan 0217](plans/0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md).
- **Lavapipe `gate < 1,140 s` shared-`Frame` `gpu_*` consolidation, `< 10 s` gate trims, residual `2026-12-30` soak clear (`177/177`), `heavy-cpu` refresh, and quiet post-`v0.104.0` RTX/Ryzen NFR sweep**: [Plan 0221](plans/0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md).

## Standing close-review lists

- **Unpicked arms** ([full entry](backlog/performance-and-frame.md#unpicked-arms-each-with-the-date-it-leaves-by-owner-2026-12-15)) — `EntitySunShadow::Off` is permanent (`0` dated arms pending).
- **Overnight soak baseline (`2026-12-30`, `68fa7acf6` / `v0.104.0`)** ([full entry](backlog/tooling-and-process.md#overnight-soak-baseline-failures-on-lavapipe-68fa7acf6--v01040-2026-12-30)) — `7` of `177` open (`168/177` passed in `4,712.9 s` at `68fa7acf6`; `gpu_still` `2,2` pre-roll/settle & `gpu_path` `ruins` active-ring `BakeQueue` pool assert cleared in [Plan 0220](plans/done/0220-small-residency-settle-device-lost-and-knob-cleanup.md) at `b724b3bae`; `2` `gpu_far_field`, `3` `gpu_outdoor`, `gpu_wobble` rest/far, `cpu::replay` session trace remain); baseline exclusion list for Mode 4 area soaks.
- **The README's images** — `0` stale shots (`2026-12-31` at `v0.105.0`: `notre-dame.webp`, unfrozen `notre-dame-nave.webp` and `fungal-grove.webp` + companion X-ray Hero Curtain plates refreshed on top of the `v0.104.0` 17-shot gallery sweep).

## Next up

- [Tileable world-position colour per voxel](backlog/next-up.md#colour-from-a-picture-one-colour-per-voxel-by-world-position-archreon-2026-12-01) (12-01) — Rich trial on stone & bark
- [Depth of field and motion blur for photo/takes](backlog/next-up.md#depth-of-field-and-motion-blur-as-a-photo-and-trailer-mode-owner-2026-11-29) (11-29) — photo & offline `--take` mode

## Look and light

- [`5 cm` Notre-Dame night light streaming lag, far-chunk `BakeQueue` seeding and `1440p` `Rich` frame/CPU budget](backlog/look-and-light.md#5-cm-notre-dame-night-light-streaming-lag-far-chunk-bakequeue-seeding-and-1440p-rich-framecpu-budget-owner-2026-12-31-session-1-run-1) (12-31) — view-frustum tier-0 emissive seeding across visible `5 cm` chunks + metric emitter reach + `r_full = 32` `BakeQueue` `checks`/`1440p` `Rich` perf pass

- [Analytic R3V beam singularity split and fold-integrated caustics](backlog/look-and-light.md#analytic-r3v-beam-singularity-split-and-fold-integrated-caustics-moroz-r3v-2026-12-30) (12-30) — compact $C^1$ $K_R(h)$ froxel + closed-form `arsinh`/`erf` beam residual (`+0 B` VRAM) & `erf` fold-integrated `Rich` water caustics (`Moroz R3V`)
- [Near-camera sub-voxel procedural micro-relief inside hit voxel faces](backlog/look-and-light.md#near-camera-sub-voxel-procedural-micro-relief-inside-hit-voxel-faces-owner-2026-12-27) (12-27) — inward-bounded `<= 2.5 cm` procedural triplanar height/self-shadow march inside near hit voxel faces (`+0 B` world storage, zero `SilPOM` edge swimming)
- [Indoor small-aperture cathedral and cavern `bake::Store` Monte-Carlo variance and portal guidance](backlog/look-and-light.md#indoor-small-aperture-cathedral-and-cavern-bakestore-monte-carlo-variance-and-portal-guidance-owner-2026-12-27-session-4-run-7) (12-27) — portal-guided hemisphere sampling / variance-clamped smoothing for dark vaults lit by small bright window apertures
- [Zoom-gated per-voxel face bevels (`fwidth`-driven)](backlog/look-and-light.md#zoom-gated-per-voxel-face-bevels-fwidth-driven-jj3maj-2026-12-23) (12-23) — close-up tactile voxel edge darkening gated by pixel footprint (`@jj3maj` reference)
- [Backlit foliage subsurface transmission on `STYLE_ABSORB` crowns and sub-voxel grass](backlog/look-and-light.md#backlit-foliage-subsurface-transmission-on-style_absorb-crowns-and-sub-voxel-grass-owner-2026-12-23) (12-23) — thin-leaf sun transmission lobe reusing `exp(-absorb_tau)` (ready now after Plans 0174 & 0180)
- [Analytical capsule ambient "body shade" for dynamic entities](backlog/look-and-light.md#analytical-capsule-ambient-body-shade-for-dynamic-entities-owner-2026-12-23) (12-23) — fitted part capsules + 2D ground-tile bitmask grounding entities & props in overcast/indoor light
- [Opt-in HDR display output (`Hdr::available`, FP16 scRGB and `paperWhite` HUD)](backlog/look-and-light.md#opt-in-hdr-display-output-hdravailable-fp16-scrgb-and-paperwhite-hud-owner-2026-12-23) (12-23) — FP16 scRGB `Presenter` output anchoring diffuse/HUD at `203` nits
- [World-space multi-bounce colour bleed (SHARC-style non-neural radiance cache)](backlog/look-and-light.md#world-space-multi-bounce-colour-bleed-sharc-style-non-neural-radiance-cache-owner-2026-12-25) (12-25) — frozen 64-bit `(cell, normal)` WGSL spatial-hash / second-bounce cache (`@FrostPunchDev` / SHARC reference)
- [Night Sky Part 2: 3D marched aurora curtain shell after Clouds 1](backlog/look-and-light.md#night-sky-part-2-3d-marched-aurora-curtain-shell-after-clouds-1-deferred-from-plan-0037-2026-12-21) (12-21) — `90–320 km` aurora curtain shell and hemisphere `night_light` map
- [Water 2: flow-aligned rivers, waterfalls and cellular fluids](backlog/look-and-light.md#water-2-flow-aligned-rivers-waterfalls-and-cellular-fluids-deferred-from-plan-0034-2026-12-21) (12-21, updated 12-28) — river drainage flow vectors, sloped water surfaces, vertical waterfall risers + cascade foam & ADR-0094 cellular fluids
- [Projected world-space decals without material-row multiplication](backlog/look-and-light.md#projected-world-space-decals-without-material-row-multiplication-owner-2026-12-19) (12-19) — OBB scorch/blood/crack decal ring in `composite`
- [Scene look presets and golden-hour atmosphere grade](backlog/look-and-light.md#scene-look-presets-and-golden-hour-atmosphere-grade-archreon-2026-12-01) (12-01) — per-scene TOML look presets & 4x sun disc
- [Per-source indirect light](backlog/look-and-light.md#per-source-indirect-light-2026-10-22-reaffirmed-2026-11-04) (10-22) — when consumer torches need bounce
- [General gameplay VFX particles and HUD compositing hook](backlog/look-and-light.md#general-gameplay-vfx-particles-and-game-hud-compositing-hook-owner-2026-12-19-updated-2026-12-25) (12-19, updated 12-27) — client GPU particles (sparks, embers, fountain/waterfall droplets, dust motes, fireflies) colliding via `mirror.wgsl` bitmasks + `Presenter` UI pass

## Performance and the frame

- [300+ rigid-body / entity scaling: partitioned SAH BVH, `WorldBox` cache & off-thread tick](backlog/performance-and-frame.md#300-rigid-body--entity-scaling-partitioned-sah-bvh-per-brick-worldbox-cache-and-off-thread-solver-owner-2026-12-21-updated-2026-12-27) (12-21, updated 12-27) — partitioned binned SAH entity BVH, brick-DDA `carve_body` raycasts, physics catch-up cap, swept sun-shadow caster culling, cached brick `WorldBox` extraction & off-render-thread tick
- [Shader VGPR and subgroup occupancy register-pressure audit](backlog/performance-and-frame.md#shader-vgpr-and-subgroup-occupancy-register-pressure-audit-owner-2026-12-25) (12-25) — RADV `shaderstats` / Nsight VGPR & wave-occupancy pass (ready now after Plan 0110)
- [Open-air low-sun far-slice froxel shadow amortization](backlog/performance-and-frame.md#open-air-low-sun-far-slice-froxel-shadow-amortization-plan-0180-2026-12-26) (12-26) — cut open-air canyon/canopy `froxel_scatter` (`1.19 / 2.27 ms`) under `0.85 / 1.65 ms` via temporal half-rate or coarser far-slice DDA in `[24 m, 96 m]`
- [Release `overflow-checks` reading in headless crates](backlog/performance-and-frame.md#release-overflow-checks-in-the-headless-crates-one-reading-of-its-cost-owner-2026-12-15) (12-15) — next exclusive timed batch
- [Outdoor porous far-raster quad count past 1 km](backlog/performance-and-frame.md#outdoor-porous-far-raster-quad-count-past-1-km-2026-12-05-updated-2026-12-25) (12-05, updated 12-25) — porous quad reduction & transmittance proxies across `L1..L5`
- [Smaller `gpu_far_field` rigs under 10 s](backlog/performance-and-frame.md#smaller-gpu_far_field-rigs-under-the-10-s-gate-line-plan-0033-close-2026-12-11) (12-11) — 20 soak tests; next `gpu_far_field` feature plan
- [Bake thread feed vs frame on RTX](backlog/performance-and-frame.md#the-bake-threads-feed-on-the-rtx-the-step-against-the-frame-2026-11-26) (11-26) — next `BakeQueue` throughput pass
- [Work off the render thread](backlog/performance-and-frame.md#work-off-the-render-thread-2026-11-26) (11-26) — background acoustics worker & async `--source` switch
- [Warm cave pre-roll and loading-screen bake-step stutter](backlog/performance-and-frame.md#start-up-cold-first-start-warm-cave-pre-roll-and-loading-stutter-2026-11-16-to-2026-12-19) (11-16) — warm `cave` `4.5 s` pre-roll & `70–140 ms` loading bake intervals (`wgpu::PipelineCache` & Frame-0 warm-up taken by [Plan 0212](plans/done/0212-pipeline-cache-frame-0-warm-up-and-clip-priority.md))
- [Unpicked arms expiry ledger](backlog/performance-and-frame.md#unpicked-arms-each-with-the-date-it-leaves-by-owner-2026-12-15) (12-15) — checked every close

## World, streaming and structures

- [Full-stack engine physics slices 4–6 (`ADR-0127`)](backlog/world-and-streaming.md#full-stack-engine-physics-slices-46-adr-0127-owner-2026-12-19) (12-19, updated 12-27) — player grab/elevator coupling + CCD, joints/ragdolls (hinge doors, cogs, marble run, Newton's cradle), cellular fluids
- [Sub-voxel detail (`5 cm` and `2.5 cm`) on off-grid physics props](backlog/world-and-streaming.md#sub-voxel-detail-5-cm-and-25-cm-on-off-grid-physics-props-owner-2026-12-19) (12-19) — `detail: 1 | 2 | 4` on `svet-physics` `BodyKind::Prop`
- [3D spline stamps for tunnels, roads and riverbeds](backlog/world-and-streaming.md#3d-spline-stamps-for-tunnels-roads-and-riverbeds-owner-2026-12-19) (12-19) — fixed-point spline segments in `StampedSource` BVH
- [Compacted world save checkpoints and format-version migration](backlog/world-and-streaming.md#compacted-world-save-checkpoints-and-format-version-migration-owner-2026-10-20-updated-2026-12-27) (10-20, updated 12-27) — `zstd` dirty-chunk + `Prop` KV archive, op-log tail cursor & lazy on-load format migration
- [Sparse far-detail records and analytical far cliff strata](backlog/world-and-streaming.md#sparse-far-detail-records-and-analytical-far-cliff-strata-owner-2026-12-19) (12-19) — >1 km landmarks & sub-pixel strata fade
- [Biomes beyond planting](backlog/world-and-streaming.md#biomes-beyond-the-planting-owner-2026-12-02) (12-02) — on owner request
- [Rivers and lakes by generation drainage](backlog/world-and-streaming.md#rivers-and-lakes-by-drainage-at-generation-owner-2026-12-02) (12-02) — consumer-side, paired with Water 2
- [Two-stage world source helper & declarative biome/ecotone recipes](backlog/world-and-streaming.md#two-stage-world-source-helper-and-declarative-biomeecotone-recipes-2026-11-19-2026-12-02-2026-12-22) (11-19, updated 12-22) — hot-reloaded terrain, moisture & scatter recipes for human/agent iteration
- [Shared rotated bough/foliage-cluster bricks (CLAS analog)](backlog/world-and-streaming.md#shared-rotated-bough-and-foliage-cluster-bricks-clas-analog-owner-2026-12-23) (12-23) — only if multi-biome flora tables outgrow Plan 0191's bit-plane `Prefab` compression
- [Moisture-zoned sub-voxel wildflower carpets](backlog/world-and-streaming.md#moisture-zoned-sub-voxel-wildflower-carpets-owner-2026-12-22) (12-22) — macro moisture/shore zoning on `ADR-0129` sub-brick wildflowers (ready now after Plans 0127, 0174 & 0200)
- [High-contrast macro geological landmarks: sheer valleys, sea arches and colossal caverns](backlog/world-and-streaming.md#high-contrast-macro-geological-landmarks-sheer-valleys-sea-arches-and-colossal-caverns-owner-2026-12-23) (12-23) — inland sheer river valleys, basalt stacks & glow-vine megacaverns beyond coastal karst
- [Pre-collapse structural creep, dust-trickle warnings and `svet-audio` rock-groan / timber-creak synthesis](backlog/world-and-streaming.md#pre-collapse-structural-creep-dust-trickle-warnings-and-svet-audio-rock-groan--timber-creak-synthesis-owner-2026-12-27) (12-27) — multi-second `850..999 permille` roof creep, positional rock-groan / timber-creak synthesis & pebble trickles with shoring-post load relief
- [Morrowind Vvardenfell-inspired underground giant-mushroom megacavern showcase](backlog/world-and-streaming.md#morrowind-vvardenfell-inspired-underground-giant-mushroom-megacavern-showcase-owner-2026-12-27-session-3-run-4) (12-27) — `40–80 m` subterranean Telvanni/Vvardenfell giant-mushroom cavern vault with dark pools, earthy umber/olive caps & froxel spore mist

## Entities

- [Emissive entities cast dynamic light onto nearby world surfaces](backlog/entities.md#emissive-entities-cast-dynamic-light-onto-nearby-world-surfaces-owner-2026-12-26-window-0198) (12-26, updated 12-27) — automatic dynamic point-light flux from emissive entity parts, rolling `svet-physics` `Prop`s & held torches
- [Flagship 32-part & socketed example entities (`rover`, `wyvern`) and compiled `entity_sockets` example](backlog/entities.md#flagship-32-part--socketed-example-entities-rover-wyvern-and-compiled-entity_sockets-example-owner-2026-12-23) (12-23) — `ruins` rover (24 parts + socketed wheels/beacon), `castle` wyvern (26–30 parts) & compiled `EntityMirror` + `Socket` example
- [Pathfinding over coarse grid and walkable map](backlog/entities.md#pathfinding-over-the-coarse-grid-and-the-walkable-map-2026-11-18-updated-2026-12-19) (11-18) — clearance classes, breach costs & jump links for AI navigation
- [Declarative clip state graphs and fixed-point blend trees in `svet-entity`](backlog/entities.md#declarative-clip-state-graphs-and-fixed-point-blend-trees-in-svet-entity-owner-2026-12-22) (12-22) — plain-text `.rig` state transitions, 1D/2D speed-turn blend trees & part-mask layers

## Tooling, tests and process

- [Post-roster codebase-wide deep architectural, lean and end-to-end performance audit](backlog/tooling-and-process.md#post-roster-codebase-wide-deep-architectural-lean-and-end-to-end-performance-audit-owner-2026-12-27) (12-27) — full lean/anti-pattern codebase review + end-to-end RTX/VRAM/RSS/startup benchmark sweep once all active plans close
- [CI `llvmpipe` Mesa 26.2.6 tarball note](backlog/tooling-and-process.md#llvmpipe-on-ci-is-built-from-the-pinned-mesa-2626-tarball-2026-11-08) (11-08) — drop when runner ships Mesa >= 26.2.6
- [Gamepad support in window](backlog/tooling-and-process.md#the-menu-with-a-gamepad-in-a-window-2026-11-16) (11-16) — next gamepad session
- [World-space debug lines and boxes](backlog/tooling-and-process.md#world-space-debug-lines-boxes-and-voxel-highlights-2026-11-19) (11-19) — M7 debug views
- [Coverage-guided fuzzing (`cargo-fuzz`) on decoders and boundaries](backlog/tooling-and-process.md#coverage-guided-fuzzing-cargo-fuzz-on-decoders-and-boundaries-owner-2026-12-20) (12-20) — nocturnal fuzzing + pinned crash corpus in CI
- [Miri and ThreadSanitizer checks on `unsafe` and concurrent paths](backlog/tooling-and-process.md#miri-and-threadsanitizer-checks-on-unsafe-and-concurrent-paths-owner-2026-12-20) (12-20) — Miri on production `unsafe` sites and weekly TSan in soak
- [Log physical-Mac `svet-tester` report zip (`ci.yml` & `release.yml` macOS verified green at `v0.104.0`)](backlog/tooling-and-process.md#verify-first-green-macos-ci-and-release-archive-run-on-main-plan-0175-close-2026-12-21) (12-21, verified 12-30) — `macos-latest` CI (`49m 56s`) & `macos-aarch64`/`macos-x86_64` release archives verified green on `v0.104.0`; physical-Mac report zip left
- [Native OS file dialogs, Wayland clipboard paste and `.vox` drag-and-drop](backlog/tooling-and-process.md#native-os-file-dialogs-wayland-clipboard-paste-and-vox-drag-and-drop-in-svet-editor-owner-2026-12-21-updated-2026-12-22) (12-21, updated 12-22) — `egui-winit` Wayland `Ctrl+V` clipboard, `rfd` / portal pickers & Wayland `.vox` drops
- [Headless asset, rig and op-log project doctor (`check` subcommand)](backlog/tooling-and-process.md#headless-asset-rig-and-op-log-project-doctor-check-subcommand-owner-2026-12-22) (12-22) — windowless `.vox`/`.rig`/material/log linter with JSON diagnostics
- [Overnight soak baseline failures on lavapipe (`2026-12-30`, `68fa7acf6` / `v0.104.0`)](backlog/tooling-and-process.md#overnight-soak-baseline-failures-on-lavapipe-68fa7acf6--v01040-2026-12-30) (12-30) — 9 red soak tests of 177 (`168/177` passed in `4,712.9 s`; full root-cause triage in [`2026-12-30-v0104-deep-audit.md`](reviews/2026-12-30-v0104-deep-audit.md))

## Close-review leftovers, by plan

Live technical items in [`backlog/close-review-leftovers.md`](backlog/close-review-leftovers.md): [0142](backlog/close-review-leftovers.md#plan-0142-2026-12-15) · [0136](backlog/close-review-leftovers.md#plan-0136-2026-12-13).

## Later apps

- [Public website `svetengine.org` primary domain flip, dark/light `tokens.css` theme switcher and Russian (`/ru/`) localization](backlog/later-apps.md#public-website-darklight-tokenscss-theme-switcher-and-russian-ru-localization-owner-2026-12-29) (12-29) — flip primary authority to `https://svetengine.org` (`svetengine.com` `301` -> `.org`), add `[data-theme="daylight"]` light palette + toggle, and localized `/ru/{,create/,architecture/}` routes with Cyrillic `.woff2` subsets
- [Patagonia (Fitz Roy & Cerro Torre) public-domain DEM granite-monolith showcase (`--source patagonia`)](backlog/later-apps.md#patagonia-fitz-roy--cerro-torre-public-domain-dem-granite-monolith-showcase---source-patagonia-owner-2026-12-28-session-2-run-4) (12-28) — `2,500+ m` near-vertical `75–85 deg` golden granite spires rising straight out of low-elevation turquoise glacial lakes (`Laguna Torre`, `Laguna de los Tres`) & wind-sheared *Nothofagus* beech forest
- [Interconnected "Sandbox Valley" all-systems playground scene](backlog/later-apps.md#interconnected-sandbox-valley-all-systems-playground-scene-owner-2026-12-27) (12-27) — `~200 m` John-Lin-style multi-landmark pocket valley (stained-glass chapel, waterfall/fountain, physics contraption hall, held torch & live audio/day-night loop)
- [Studio sun-azimuth, lighting presets and live weather preview in `Tab::Specimens`](backlog/later-apps.md#studio-sun-azimuth-lighting-presets-and-live-weather-preview-in-tabspecimens-owner-2026-12-27-session-4-run-2) (12-27) — `360 deg` studio sun-azimuth scrub, `Dawn`/`Noon`/`Golden`/`Midnight` chips & `Rain`/`Snow` bough preview in `Specimens`
- [Editor sculpting: material belt, integer-SDF/noise brushes, surface-paint and op-log undo](backlog/later-apps.md#editor-sculpting-material-belt-integer-sdfnoise-brushes-surface-paint-and-op-log-undo-owner-2026-12-01-updated-2026-12-19) (12-01, updated 12-19) — additive/subtractive/surface-paint brushes & undo over Plan 0170 3D ghosts
- [Full editor placing interface and asset browser](backlog/later-apps.md#full-editor-placing-interface-and-asset-browser-owner-2026-11-18-2026-12-11) (11-18) — transform gizmos, clearance preview & region copy-as-prefab
- [Editor setting tooltips and illustrated user manual](backlog/later-apps.md#editor-setting-tooltips-and-illustrated-user-manual-owner-2026-12-20) (12-20) — hover explanations for every Inspector setting + `docs/editor.md`
- [Heightmap and glTF/OBJ mesh import and export in `svet-assets`](backlog/later-apps.md#heightmap-and-gltfobj-mesh-import-and-export-in-svet-assets-owner-2026-12-19) (12-19) — 16-bit heightfields, deterministic mesh-to-prefab voxelizer & greedy-meshed DCC export
- [Multiplayer replication patterns and wire coverage for `svet-net` M9](backlog/later-apps.md#multiplayer-replication-patterns-and-wire-coverage-for-svet-net-m9-owner-2026-12-01-updated-2026-12-27) (12-01, updated 12-27) — motion/visibility-culled interest/lag-comp lanes, cached asset push, `ADR-0007` wire ADR & `svet-dst` extensions
- [Playable minimal starter game example with ECS and HUD](backlog/later-apps.md#playable-minimal-starter-game-example-with-ecs-and-game-hud-owner-2026-12-19) (12-19) — cohesive `~500–800` LOC template over `svet-runtime`
- [Technical video devlog series and showcase clips](backlog/later-apps.md#technical-video-devlog-series-and-short-form-showcase-clips-owner-2026-12-19-updated-2026-12-29) (12-19, updated 12-29) — music beds, live OBS commentary trial, `"How a Svet Pixel Is Made"` 3-beat minimalist 2D grid explainers & A/B pass-wipe packaging rules
- [Hot-reloaded client scripting (`svet-script-lua`)](backlog/later-apps.md#hot-reloaded-client-scripting-with-svet-script-lua-mlua-owner-2026-12-19-updated-2026-12-27) (12-19, updated 12-27) — sandboxed local `mlua` client hooks (bulk boundary, no remote/X-ray scripts)
- [Public website Stage 3: standalone browser WebGPU demo island](backlog/later-apps.md#public-website-stage-3-standalone-browser-webgpu-showcase-demo-island-owner-2026-12-25-updated-2026-12-28) (12-25, updated 12-29) — click-to-launch separate browser WebGPU + Wasm micro-chunk demo once M8/M10 settle (Stages 1–2 shipped in [Plans 0208](plans/done/0208-public-website-llms-digest-and-digitalocean-deploy.md), [0210](plans/done/0210-dual-audience-flagship-site-and-interactive-explainers.md)–[0211](plans/done/0211-designer-create-guide-and-architecture-site-routes.md))
- [Headless and editor `place-physics` drop-and-settle placement](backlog/later-apps.md#headless-and-editor-place-physics-drop-and-settle-placement-owner-2026-12-22) (12-22) — offline `BodyWorld::step` prop settling into resting poses
- [Opt-in engine-drawn HTML/CSS game UI crate (`svet-ui`)](backlog/later-apps.md#opt-in-engine-drawn-htmlcss-game-ui-crate-svet-ui-owner-2026-12-22-updated-2026-12-27) (12-22, updated 12-27) — WebView-free client-local Flexbox/CSS/shaped-text `wgpu` overlay crate
- [Editor UI layout, visual discipline and inspector ergonomics](backlog/later-apps.md#editor-ui-layout-visual-discipline-and-inspector-ergonomics-owner-2026-12-22) (12-22) — 2-column label-left grids, `Engine`/`World`/`Material` split, tool rail & domain inspectors
- [Right-click context menus across viewport, hierarchy, inspector and profiler in `svet-editor`](backlog/later-apps.md#right-click-context-menus-across-viewport-hierarchy-inspector-and-profiler-in-svet-editor-owner-2026-12-25) (12-25) — click-without-drag 3D hit menu, per-row setting reset/flag copy, hierarchy & timeline pin menus
- [Populous-style true-3D island god-game consumer prototype](backlog/later-apps.md#populous-style-true-3d-island-god-game-consumer-prototype-owner-2026-12-25) (12-25) — sibling repo (`0.2–0.25 m` island, earth spells, cliff collapse & staged huts)
- [Dungeon Keeper-style true-3D subterranean keeper consumer prototype](backlog/later-apps.md#dungeon-keeper-style-true-3d-subterranean-keeper-consumer-prototype-owner-2026-12-25) (12-25) — sibling repo (`10 cm` multi-floor sapping, Possession, cavern audio & `cut_z` roof cutaway)
