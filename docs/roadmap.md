# Roadmap

The high-level plan: what the engine is, the decisions that shape it, and the milestone sequence. Each milestone becomes one or more numbered plans in `docs/plans/` when it is drafted. Numbers in
this document are **starting proposals** to be checked against measurements, not specs; the budgets they feed are in [`nfr.md`](nfr.md).

In a hurry: [What we are building](#what-we-are-building) is the engine in a screen, and each
heading under [Milestones](#milestones) carries its status. What the engine does today is the [README](../README.md)'s feature list; how a game calls it is [the consumer guide](consumer-guide.md).

Written 2026-10-16 from the founding interview; condensed to capability summaries on 2026-12-25 (per-plan historical close narratives live in `docs/plans/done/`, `CHANGELOG.md` and
`docs/nfr/0N-*.md`). Revise this file when a milestone closes or a decision changes; a changed decision also gets an ADR. External references live in [`references/voxel-optimizations.md`](references/voxel-optimizations.md) and [`references/anti-patterns.md`](references/anti-patterns.md) (audited in weekly reviews and plan interviews).

## What we are building

A game-agnostic voxel engine, as a Rust library workspace (ADR-0001):

- A **streaming world** of small voxels stored as a chunked brick map with LOD mips, a 5-level `4.1 km` far-field clipmap and a `4–20 km` toroidal 2.5D heightfield skirt, paged around focus points and generated on background threads by a source the game provides.
- A **compute ray marcher** on `wgpu` that lights the world from dynamic sources, baked emissive and chromatic sky-tint records, and unified 3D sun/moon walks, denoised and upscaled via FSR 2 within the discrete baseline GPU's budget.
- **Deterministic edit and rigid-body operations** that return what they changed, so a game can hang gameplay on destruction, collapse and off-grid props while replicating compact ops.
- **Spatial queries** (raycast, cylinder/sphere sweeps, region counts, coarse and walkable grids) that serve collision, acoustics and navigation from the same data.
- **A logic boundary** so a game's server logic is a component behind one trait, developed natively and shipped as WebAssembly (ADR-0010); a Lua host for client-side scripts is deferred until a consumer asks.

What the engine is not: a framework. No ECS, no scene editor in `crates/` (an optional protocol-driven `egui` editor app lives in `apps/editor`, ADR-0115), and no general asset
pipeline beyond voxel model import. A game owns its loop and composes the crates it needs.

**Two workflows, both first class (owner, 2026-11-17).** The engine is built to be worked with by a person alone or by an agent alone, neither a port of the other. For a person: readable text
formats, a window/editor that shows every live mode, clear errors. For an agent: text it writes reliably, headless build/run/check commands with machine-readable JSON diagnostics, rendered
stills, `--inspect` line protocol control and deterministic replay. Authoring level/logic text compiled to a component (`ADR-0072`) remains proposed and unscheduled.

## Decisions from the founding interview

Settled on 2026-10-16 and updated by accepted ADRs ([`adrs/README.md`](adrs/README.md)).

| Topic | Decision | Rejected |
|---|---|---|
| GPU path | `wgpu` + WGSL, DDA ray marching in compute, spatiotemporal denoiser, and **FSR 2.2.1 in WGSL as the engine's sole upscaler** ([ADR-0034](adrs/0034-fsr-2-ported-to-wgsl-as-the-default-upscaler-candidate.md), [ADR-0086](adrs/0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md) removing our own upscaler in [Plan 0102](plans/done/0102-remove-own-the-engines-own-upscaler-fsr-2-is-the-only-one.md)). Under [ADR-0113](adrs/0113-lighting-runs-at-the-render-resolution-fsr-2-is-the-one-upscaler-and-prefiltered-light-passes-around-the-spatial-filter.md) ([Plan 0136](plans/done/0136-full-resolution-lighting-and-the-filter-cut.md)), every profile shades at internal render resolution with `Floor`, `Portable` and `Rich` running FSR 2 at scale `2` | native Vulkan + hardware RT; `wgpu` with a native escape hatch; maintaining two upscalers or a half-res lighting tier |
| Engine shape | library workspace, no framework, optional thin `winit` shell (`svet-app`), composable runtime policy parts (`svet-runtime`, [ADR-0107](adrs/0107-the-engines-run-time-policy-lives-in-a-svet-runtime-crate-of-parts-the-game-calls-from-its-own-loop.md)), optional protocol-driven `egui` editor app (`apps/editor`, [ADR-0115](adrs/0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md)) | Bevy plugins; a full framework with its own ECS and loop |
| World model | streaming unbounded from day one; full detail ~100 m at 10 cm, 5-level coarse clipmap to ~4.1 km (`~2.05 km` at 5 cm) plus `4–20 km` toroidal 2.5D heightfield skirt ([ADR-0028](adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md), [ADR-0142](adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md)); voxel size one metric scalar per world ([Plan 0176](plans/done/0176-five-centimetre-world-readiness-and-chromatic-sky-bleed.md)) | bounded volumes only; kilometres at full detail; multi-resolution world voxels |
| Platforms | Linux + Windows, 2019 mid-range discrete desktop GPU baseline (GTX 1660 / RX 5600 class, 6 GB VRAM). Amended 2026-12-20 ([ADR-0130](adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md), [Plan 0175](plans/done/0175-macos-metal-build-ci-and-tester-archive.md)): macOS 13+ on Metal (`aarch64` & `x86_64`) joins as a compilation, CI and unsigned `svet-tester` target without a frame-time gate | macOS or integrated GPUs as a frame-time gate; RTX/RDNA2-only |
| First milestone | a fly-through with digging, built on a headless world crate tested without a window | headless-only first; sound graybox first |
| API surface | curated consumer root per Rust crate ([ADR-0105](adrs/0105-the-render-objects-hold-the-device-and-queue-they-were-built-with.md)), plus scripting: **WASM (`wasmtime`) for deterministic server logic, Lua (`mlua`) for client-side scripts** | Rust only; a C ABI; one runtime for both |
| Logic as a component (ADR-0010) | server logic implements `svet_net::Logic` (inputs in, edits/queries via `Host`, opaque bytes out), linking natively in development or compiling to `wasm32-wasip2`; Lua stays deferred | engine-owned loop with script hooks; native-only logic; Lua for server logic |
| Entities | MagicaVoxel-style volumes on up to 32 rigid parts with fixed-point poses, Q14 rotations, per-axis part scale, entity-to-part `Socket`s and per-instance `Variant` recipes ([ADR-0050](adrs/0050-entities-are-posed-voxel-volumes-in-their-own-pool-traced-after-the-world-march.md), [ADR-0051](adrs/0051-rigs-and-clips-are-text-files-sampled-in-fixed-point-by-tick.md), [ADR-0064](adrs/0064-a-parts-scale-is-per-axis-in-its-own-frame-and-moves-its-childrens-pivots-not-their-shapes.md), [ADR-0068](adrs/0068-an-entitys-variants-are-recipes-in-its-model-a-volume-per-part-and-a-palette-per-variant-picked-per-instance.md), [ADR-0123](adrs/0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md)), traced in a sparse `4^3`-block `32 MiB` GPU pool ([ADR-0127](adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)) | skinned triangle meshes with hybrid rasterize + RT; deciding later |
| Repo & harness | public GitHub (`MIT OR Apache-2.0`); ADRs, phased plans, `architect`/`dev`/`orchestrate` skills, deny hooks and CI gates | private/local only; ad-hoc commits without plans |
| Surface look | honest cubes (`face`) with distance-blended 27-count far shading normals ([ADR-0041](adrs/0041-the-surface-is-the-trilinear-zero-set-of-the-27-count-field.md), [ADR-0042](adrs/0042-the-far-shading-normal-blends-to-the-27-count-gradient-by-the-voxels-size-on-screen.md)) and Rich foliage `SMOOTH_NORMAL` ([Plan 0159](plans/done/0159-one-forest-grown-trees-and-foliage-normals.md)); the `3x` cost `--look field` path was retired in [Plan 0133](plans/done/0133-the-removals-the-light-history-the-field-look-the-unread-gpu-work-and-the-bake-slice-as-three-numbers.md) ([ADR-0109](adrs/0109-the-light-pass-keeps-one-path-the-screen-history-the-field-look-and-the-per-second-bake-budget-leave-the-tree.md), tag `archive/field-look`) | photorealism; ESVO contour planes or `field` as default |
| VR readiness | asymmetric multi-view frustum list, view-independent baked lighting store, and decoupled `Presenter` kept open from M2 on; actual OpenXR support is unscheduled on its own high-end GPU floor | building OpenXR now; standalone mobile VR; VR inside the baseline budget |
| Physics ([ADR-0127](adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)) | **full-stack three-tier engine physics.** Tier 1 (`svet-world`): active-brick cellular dynamics ([ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)), structural overhang failure and voxel-fine `Op::Detach`. Tier 2 (`svet-physics`, deterministic `i64`/`i128` fixed point): compound brick-box rigid bodies, 4-point SAT manifolds, warm-started Sequential Impulses, island sleeping, `Prop` (permanent off-grid carvable bodies with proxy occupancy) vs `Debris` (128-body LRU `Op::Settle`), and `512`-body / `2048`-part sparse `EntityMirror` (Slice 1 shipped in [Plan 0172](plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)). Tier 3 (`svet-render`): client-only `f32` WGSL micro-rubble | external float rigid-body engines (`rapier`, `avian`) in the authoritative world; connectivity-only vertical drop alone |
| Floor, profiles & discrete gate ([ADR-0055](adrs/0055-render-settings-are-one-struct-with-an-apply-class-per-field-and-profiles-are-named-values.md), [ADR-0090](adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md), [ADR-0136](adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)) | `RenderSettings` exposes five named profiles: **Floor** (`16.6 ms` gate at 1080p FSR 2 scale 2 on the 6 GB discrete baseline), **Rich** (`16.6 ms` gate at 1080p FSR 2 scale 2 on RTX 3080 Laptop with rich look forms), **Portable** (`1.26 GiB` / 720p low-VRAM data preset, **no** frame-time gate and **no** `Portable`-only shader passes/branches, ADR-0136), **Performance** and **High**. Direct sun/moon shadows use one stateless 3D hierarchical walk (`L0..L3`, [ADR-0122](adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md)), static emissive and 6-face chromatic sky tint read from the background-baked brick store ([ADR-0046](adrs/0046-static-emissive-light-is-baked-per-chunk-when-a-chunk-loads-or-changes.md), [ADR-0083](adrs/0083-the-live-bake-queue-runs-on-a-bake-thread-the-render-thread-applies-its-write-lists-and-issues-its-submits.md), [ADR-0131](adrs/0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md)), and probes serve dynamic lamp bounce ([ADR-0043](adrs/0043-emissive-light-from-a-world-space-per-face-table-and-a-lamp-bounce-probe-channel.md)) | Switch 1; integrated GPUs as a `33.3 ms` frame-time gate (retired 2026-12-25, ADR-0136); 120 fps as a gate; media stored as world bricks |
| Baseline card | the GTX 1660-class card is **not acquired** (2026-10-21). Under [ADR-0136](adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md) (2026-12-25), frame-time bars are read on discrete hardware (`RTX 3080 Laptop` dev reference against `nfr.md` §2); the dev box's `RADV RENOIR` iGPU is reserved for untimed Vulkan/Wave64 smoke checks | buying a GTX 1660 before M2 closes; queuing RENOIR timing batches on every render plan |
| Outdoors & image stability | outdoors is a general engine capability (M10: Hillaire sky, night stars/moon, 3D sun walk, `1 km` clipmap, optical liquids, clouds, cosmetic weather) with **image stability first** (zero shimmer or ~1 min settle; undrained arrival states hold calm coarse stand-ins) | testbed-only showcase; near fog as horizon; slow-settling path-traced noise; weather written into world voxels |

## The first consumer's needs, mapped

From `~/Work/voxel-roguelite/docs/engine-requirements.md` (P0 = first playable slice, P1 = before content production, P2 = later). M1 through M5 cover the first playable slice.

| Requirement area | Priority | Milestone |
|---|---|---|
| Bounded level volumes, 10 cm voxels, sparse storage, 16-bit material id | P0 | M1 |
| Carve ops (sphere, box, capsule, tool-along-ray) returning per-material counts; indestructible flag | P0 | M1 |
| First-person camera, stable close-range image | P0 | M1 |
| Dark scenes with few lights, emissive voxels as runtime-changeable lights, denoising under destruction | P0 | M2 |
| Material table: visuals, hardness, acoustic triple, opaque payload | P0 | M1 (table), M4 (acoustics) |
| Raycast, sweeps, point and region material queries | P0 | M1 (raycast, queries), M3 (sweeps) |
| Character controller & coarse `0.8 m` occupancy grid, incrementally updated | P0 | M3 |
| 3D positional audio with HRTF; occlusion and transmission through voxels | P0 | M4 |
| Generation as a pure function of `(seed, index, version)`; explicit seeds everywhere | P0 | M1 |
| Server/client split in-process; edits as deterministic compact ops; offline | P0 | M1 (ops), M5 (split) |
| Fall damage (landing speed from controller; damage rule is the game's) | P0 | M3 |
| Stacked levels generated in the background; prefab stamping with masks | P1 | M1 (streaming), M7 (stamping) |
| Additive edits; debris particles; region change notifications; walkable-space extraction | P1 | M1 (additive), M8 (debris), M3 (notifications, walkable) |
| Early reflections and reverb; material-driven synthesis hooks | P1 | M4 |
| Dynamic entities lit consistently | P1 | M6 |
| Listen server, prediction, replication, late join, positional voice | P1 | M9 |
| `.vox` import, debug views | P1 | M6 (import), M7 (views) |
| Volumetrics (dust, fog, fire) | P1 | M8 |
| Collapse & rigid-body physics, loot highlighting, dedicated servers | P2 | M8 (`find_unsupported`, collapse ops, `svet-physics` compound rigid bodies & `Op::Detach`, ADR-0127), M6 (emissive entities), M9+ |

## Storage shape

Implemented across [ADR-0002](adrs/0002-brick-map-layout-and-per-chunk-locked-access.md), [ADR-0003](adrs/0003-sphere-residency-with-lod-ring-and-edit-persistence.md), [ADR-0004](adrs/0004-palette-narrowed-sharded-brick-pool.md),
[ADR-0012](adrs/0012-mask-first-brick-with-per-brick-palette-planes.md), [ADR-0013](adrs/0013-mirror-reserves-its-vram-budget-up-front.md), [ADR-0028](adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md) and
[ADR-0106](adrs/0106-the-world-is-written-through-a-writer-it-was-moved-into-and-each-reader-follows-its-changes-by-its-own-cursor.md) (diagrams in [`architecture.md`](architecture.md)):

- **Voxel & material slab:** one `u16` `MaterialId` (`0` = `AIR`); all visual, physical, acoustic and game `payload` fields live on `Material` rows (up to `MAX_MATERIALS = 4096` append-only at
  runtime, [ADR-0125](adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md)).
- **Brick (`8^3`) & Chunk (`64^3`, `6.4 m` at `10 cm`):** a brick is either `Uniform(MaterialId)` or packed `Full` (64-byte occupancy bitmask + ascending palette + `0/1/2/4`-bit planes or `Wide`
  `u16`, uploaded directly into 64-byte binned GPU pool pages without widening). Each chunk owns sparse `32^3/16^3/8^3` LOD mips and `0.8 m` `CoarseGrid` / `WalkableMap` cells.
- **Far-field clipmap (`~1 km`):** three coarse clip levels (`20/40/80 cm` cells) generated directly via `WorldSource::coarse_chunk`, patched by an edit overlay, and rasterised into a
  depth/record prepass that bounds the near compute march ([ADR-0095](adrs/0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md)).
- **Single-writer, deterministic access:** `World::into_writer` yields one `WorldWriter` and one `Residency`; edits use 64/128-bit integer and `1/256`-voxel fixed-point math checked against
  `WorldLimits`, while readers (`GpuWorld`, secondary views, tests) pull incremental brick deltas via independent `ChangeCursor`s.

## Milestones

### M0: Bootstrap (done 2026-10-16)

Workspace skeleton, harness, [ADR-0001](adrs/0001-rust-library-workspace-wgpu-compute-ray-marching.md), initial `roadmap.md` and [`nfr.md`](nfr.md).

### M1: Fly-through with digging (done 2026-10-16)

Shipped across Plans [`0001`](plans/done/0001-bounded-brick-map-edits-and-headlamp-marcher.md),
[`0002`](plans/done/0002-streaming-residency-lod-ring-and-mirror-narrowing.md), [`0003`](plans/done/0003-edit-cost-span-fills-and-per-op-tables.md), [`0014`](plans/done/0014-edit-cost-brick-array-pool-and-cheaper-spans.md),
[`0015`](plans/done/0015-traversal-hierarchy-chunk-bits-brick-masks-and-translucent-class.md),
[`0017`](plans/done/0017-mirror-budget-reservation-page-kinds-and-pressure.md), [`0021`](plans/done/0021-packed-cpu-brick-census-kernel-and-readers.md),
[`0023`](plans/done/0023-render-thread-cpu-attribute-hitch-and-streaming-line.md), [`0027`](plans/done/0027-mirror-uploads-through-a-staging-belt.md),
[`0028`](plans/done/0028-size-classed-mirror-slots-and-surface-only-attributes.md) and [`0031`](plans/done/0031-edit-cost-third-pass.md):

- **World, edits & streaming (`svet-world`):** chunked brick map, sphere/box/capsule/tool-along-ray carve/fill/replace ops returning exact `EditResult` counts, CPU DDA raycast and box queries,
  background sphere residency with LOD ring, `Keep` promotion cache ([ADR-0111](adrs/0111-an-lod-load-keeps-its-chunk-for-promotion.md)),
  and RAM/disk edit persistence. Plan `0031`'s row-span planar kernel met `nfr.md` §4's `2.0 ms` edit budget (`0.77–0.86 ms` for 100 `r = 1 m` carves).
- **GPU mirror & hierarchical march (`svet-render`, `svet-app`, `apps/flythrough`):** up-front VRAM reservation ([ADR-0013](adrs/0013-mirror-reserves-its-vram-budget-up-front.md)), async
  staging-belt uploads ([ADR-0022](adrs/0022-mirror-uploads-through-a-staging-belt-and-copy-commands.md)), size-classed 64-byte packed brick pool ([ADR-0012](adrs/0012-mask-first-brick-with-per-brick-palette-planes.md)),
  and hierarchical occupancy-bit DDA with bounded translucent walk (Plan `0015` cut streamed 1080p primary rays from `6.69 ms` to `1.95 ms <= 3.0 ms`; [`Plan 0190`](plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md) cut flight `far_us` p99 by `-38.1%` and `far scroll` by `-68.6..-77.4%`).

### M2: Lighting that holds in the dark (in progress)

Shipped rendering foundation:

- **Hit-buffer split & named profiles:** lean `hit` G-buffer pass separated from `light`,
  `temporal`, `atrous` and `composite` ([ADR-0018](adrs/0018-direct-light-per-pixel-one-sample-from-a-hit-buffer-with-svgf-history-killed-by-edits.md)),
  asymmetric multi-view frustum list, and one `RenderSettings` surface with five profiles
  (`Floor`, `Portable`, `Performance`, `High`, `Rich`; [ADR-0055](adrs/0055-render-settings-are-one-struct-with-an-apply-class-per-field-and-profiles-are-named-values.md),
  [ADR-0090](adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md), [Plan 0158](plans/done/0158-settings-split-and-expired-arm-removal.md)).
- **Background-baked brick GI & causal dig landings:** per-chunk `8^3`-brick directional emissive
  irradiance and 6-face `R3G4B3` chromatic sky tint ([ADR-0046](adrs/0046-static-emissive-light-is-baked-per-chunk-when-a-chunk-loads-or-changes.md),
  [ADR-0070](adrs/0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md), [ADR-0131](adrs/0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md)),
  stepped off the render thread on `BakeThread` with standing `BatchPool` face listers ([ADR-0083](adrs/0083-the-live-bake-queue-runs-on-a-bake-thread-the-render-thread-applies-its-write-lists-and-issues-its-submits.md),
  [Plan 0168](plans/done/0168-dead-rigs-walker-and-doc-gate-cleanup.md)), single-write `TABLE_FADING`
  landing cross-fades ([ADR-0108](adrs/0108-a-landing-fades-in-the-light-pass-from-fade-words-in-the-block-head-the-old-block-kept-in-the-pool-until-the-fade-ends.md),
  [Plan 0131](plans/done/0131-the-landing-fade-in-the-light-pass-a-landing-is-one-write-and-the-fades-stage-goes.md)),
  and flash-free `depth` dig holds with dirty-neighbour parity ([ADR-0076](adrs/0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md),
  [Plan 0105](plans/done/0105-the-digs-flash-at-depth-a-held-estimate-that-follows-the-holes-own-light.md), [Plan 0165](plans/done/0165-fresh-hole-dig-landing-and-bake-parity.md)).
- **Dynamic lights, bounce, glass, exposure & post:** up to 16 shadowed analytic point/spot lights ([ADR-0044](adrs/0044-direct-light-from-a-fixed-list-of-analytic-lights-one-shadow-ray-each.md),
  [Plan 0058](plans/done/0058-dynamic-lights-a-list-of-analytic-lights-dropped-carried-and-bounced.md)), scrolling `32^3` probe volume for dynamic lamp bounce ([ADR-0023](adrs/0023-indirect-light-from-a-scrolling-probe-volume.md),
  [ADR-0043](adrs/0043-emissive-light-from-a-world-space-per-face-table-and-a-lamp-bounce-probe-channel.md)),
  metric `TRANSLUCENT` stained glass transmission/reflection ([ADR-0121](adrs/0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md),
  [Plan 0155](plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md), [Plan 0176](plans/done/0176-five-centimetre-world-readiness-and-chromatic-sky-bleed.md)),
  render-resolution lighting + FSR 2 scale 2 ([ADR-0086](adrs/0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md),
  [ADR-0113](adrs/0113-lighting-runs-at-the-render-resolution-fsr-2-is-the-one-upscaler-and-prefiltered-light-passes-around-the-spatial-filter.md)),
  asymmetric sky-anchored `AutoExposure` ([ADR-0033](adrs/0033-eye-adaptation-as-an-asymmetric-two-stage-exposure-on-the-gpu.md),
  [ADR-0081](adrs/0081-the-sky-anchor-holds-by-the-sky-over-the-cameras-floor-or-in-view-and-releases-where-both-are-absent.md)),
  dual-filter bloom ([ADR-0096](adrs/0096-bloom-is-a-dual-filter-chain-after-the-upscaler-before-the-tone-pass.md)),
  multi-tier emissive cave veins ([Plan 0126](plans/done/0126-the-caves-ore-at-several-brightnesses-a-few-veins-as-beacons.md)),
  opaque `Material::metallic`, NDF-filtered GGX `spec` target, directional store/sky reflections and `Rich` glossy reflection march ([ADR-0128](adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md), [Plan 0173](plans/done/0173-opaque-metallic-and-ggx-specular-shading.md)),
  and [Plan 0190](plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md)'s lossless render pass (`sun_half.wgsl` retired under [ADR-0136](adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md), `PassTimer` widened to `64`, `night` `NaN` guards, `composite` `ruins lake` Post recovered to `2.19 ms`, cooperative `8x8` tile-frustum entity culler, and `BakeQueue` `O(1)` ready sets).

**What remains in M2:**
- [`Plan 0167`](plans/0167-endless-crystal-cave-and-hue-keeping-tone-map.md): `--source crystals` high-chroma emissive stress scene and hue-keeping luminance-shoulder tone map.
- Optional per-source indirect probe bounce switch (`docs/backlog/look-and-light.md`, deferred until consumer torches ask for it; `Plan 0090`'s pixel-pop probe was retired `2026-12-25` with
  [ADR-0076](adrs/0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md) accepted).

### M3: Collision, character controller, coarse grids (done 2026-10-17)

Shipped in [Plan 0004](plans/done/0004-cylinder-sweeps-character-controller-and-coarse-grid.md) and
[Plan 0016](plans/done/0016-post-overnight-fix-pass-depenetration-restart-and-nits.md) ([ADR-0005](adrs/0005-vertical-cylinder-collision-by-integer-conservative-advancement.md)):
deterministic fixed-point vertical cylinder sweeps (`26.3 µs` accepted by owner `2026-10-17`, `nfr.md` §8), `CharacterController` (`2.60 µs/tick`: step, slide, fall, jump, ledge climb,
depenetration, metric `ControllerSettings::for_voxel_size`), incremental `0.8 m` `CoarseGrid` (`13.5 µs`) and `WalkableMap` (`8.1 µs`) updates returning `CellChange` deltas, plus off-grid
`svet-physics` `Prop` proxy occupancy (`sweep_with_occupancy`, [Plan 0172](plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)).

### M4: Spatial audio (done 2026-10-21)

Shipped across [Plan 0006](plans/done/0006-spatial-audio-hrtf-mixer-and-occlusion.md), [Plan 0020](plans/done/0020-cavern-reverb-directional-echoes-and-gliding-taps.md),
[Plan 0052](plans/done/0052-second-review-defects-and-the-waste-the-first-pass-missed.md),
[Plan 0148](plans/done/0148-headless-wasm-audio-sim-and-shell-fixes.md) and [Plan 0150](plans/done/0150-world-generation-and-audio-simd-throughput.md)
([ADR-0006](adrs/0006-hrtf-source-and-audio-thread-model.md), [ADR-0015](adrs/0015-late-reverb-as-a-shared-fdn-from-a-listener-ray-fan.md), [ADR-0020](adrs/0020-paired-mixer-bench-bounds-read-with-loops-aligned.md),
[ADR-0021](adrs/0021-echo-and-tail-levels-by-room-size-curves-and-a-tail-handed-between-two-networks.md)): zero-alloc `cpal` callback SADIE II HRTF mixer with 8-frame dual-ear SIMD convolution and
`CROSSFADE_256` (`0.259 ms` static / `0.429 ms` turning uncapped for 32 voices, `2.3x` under `nfr.md` §9), material-table ray occlusion (`occlusion_with`), gliding early reflection taps, and
Eyring room-fan dual-FDN late reverb handover, and zero-alloc procedural storm, shelter/drip and `343 m/s` delayed-thunder synthesis (`WeatherSynth`, [ADR-0134](adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md), [Plan 0182](plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)).

### M5: Simulation split and the logic component (done 2026-10-20)

Shipped across Plans [`0007`](plans/done/0007-op-log-byte-channel-shared-and-owned-clients.md),
[`0011`](plans/done/0011-wasm-host-for-the-logic-component.md), [`0016`](plans/done/0016-post-overnight-fix-pass-depenetration-restart-and-nits.md),
[`0018`](plans/done/0018-server-routed-stamp-drop-and-remove.md), [`0019`](plans/done/0019-metered-host-calls-and-shape-range-checks.md),
[`0148`](plans/done/0148-headless-wasm-audio-sim-and-shell-fixes.md), [`0170`](plans/done/0170-live-vox-import-and-3d-ghost-placement.md) and [`0172`](plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)
([ADR-0007](adrs/0007-server-op-log-byte-channel-shared-and-owned-clients.md), [ADR-0010](adrs/0010-game-logic-as-a-component-behind-a-logic-trait.md),
[ADR-0014](adrs/0014-prefab-identity-in-the-op-log.md)): `svet-net` `Server`/`Client` (`shared` & desync-checking `owned`) over `Channel`, `OpLog` &
`InputLog` (`LOG_FORMAT = 4` with runtime material rows, bumped to `5` for physics material fields in [`Plan 0191`](plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) and `6` for `Material::metallic` in [`Plan 0173`](plans/done/0173-opaque-metallic-and-ggx-specular-shading.md); wire op kinds
`1..=10`, plus kind `11` `StampPolicy` in [`Plan 0084`](plans/done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)),
and `svet-script-wasm` deterministic `wasm32-wasip2` component host (`1.56 µs` call overhead, pre-charged `WorkRates` fuel, memory cap, capped restart, native/Wasm hash parity).

### M6: Entities as voxel models (in progress)

- **Shipped:** `.vox` / `.voxtext` / `.rig` import ([Plan 0008](plans/done/0008-vox-import-and-prefab-stamping.md), [Plan 0062](plans/done/0062-entities-voxel-models-on-rigid-parts-traced-lit-shadowed-and-queried.md),
  [Plan 0063](plans/done/0063-rigs-and-clips-keyframe-animation-a-model-viewer-and-text-authoring.md); [ADR-0050](adrs/0050-entities-are-posed-voxel-volumes-in-their-own-pool-traced-after-the-world-march.md),
  [ADR-0051](adrs/0051-rigs-and-clips-are-text-files-sampled-in-fixed-point-by-tick.md)),
  64x64 orthographic library icons ([ADR-0075](adrs/0075-the-overlay-draws-image-tiles-in-its-cells-and-an-entitys-icon-is-a-still-made-once-on-the-cpu-through-the-entity-raycast.md))
  and silhouettes ([ADR-0074](adrs/0074-an-entity-instance-carries-a-mark-drawn-in-the-composite-as-an-outline-at-the-instance-edge-and-a-tint.md)),
  `SurfaceMover` wall/ceiling crawling with Q14 support easing ([ADR-0062](adrs/0062-surface-locomotion-is-a-kinematic-sphere-attached-to-a-contact-normal-in-vxe-sim.md),
  [Plan 0079](plans/done/0079-entities-aware-of-floor-and-walls-a-surface-mover-the-smoothed-normal-and-a-wandering-demo.md), [Plan 0162](plans/done/0162-smooth-spider-crawl-support-surface.md)), hard entity sun/moon
  shadows ([ADR-0117](adrs/0117-an-entity-shadows-a-world-face-by-an-entity-only-walk-toward-the-sun.md), [Plan 0140](plans/done/0140-entities-cast-sun-shadows-under-the-default-key.md)), `MAX_PARTS = 32` per-part
  world-AABB culling and acyclic `Socket` attachments ([ADR-0123](adrs/0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md),
  [Plan 0163](plans/done/0163-rigs-over-16-parts-and-entity-sockets.md)), `Plan 0172`'s widened `MAX_ENTITIES = 512` / `MAX_ENTITY_PARTS = 2048` sparse `4^3`-block `32 MiB`
  `EntityMirror` with near-entity sky occlusion and `-Z` soffit bounce, [`Plan 0191`](plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md)'s `0.873 ms` 64-spider locomotion & zero-alloc posing, per-axis fixed-point part scale (`PartPose::s`, `.rig` `scale` keys & `slime.rig`; [ADR-0064](adrs/0064-a-parts-scale-is-per-axis-in-its-own-frame-and-moves-its-childrens-pivots-not-their-shapes.md), [Plan 0082](plans/done/0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md)), `.rig` `variant` hide/swap/remap recipes with sparse word-`28` GPU variant palettes, `Playback::ended` holding clips & `spider` `damaged`/`dead`/`death` ([ADR-0068](adrs/0068-an-entitys-variants-are-recipes-in-its-model-a-volume-per-part-and-a-palette-per-variant-picked-per-instance.md), [Plan 0085](plans/done/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md)), deterministic integer posed-entity world baking (`svet_entity::bake_pose`) + sync-gated `StampPolicy::IntoAir` world-stamp handoff ([ADR-0069](adrs/0069-a-posed-entity-enters-the-world-as-a-baked-prefab-clipped-to-air-through-the-stamp-op.md), [Plan 0192](plans/done/0192-posed-entity-baked-and-stamped-into-world.md)), and shared `.vox` cathedral sculptures ([Plan 0179](plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md)).

### M7: Tooling (in progress)

- **Shipped:** `.vox` scene/material import, brick-backed prefabs with pre-lock pending out-of-sphere
  placements and shared `Turned` `Arc<Prefab>` stamps, plus `.vox` `LAYR` construction stages,
  `StampPolicy` (`Overwrite` / `IntoAir` / `Erase`, wire kind `11`), rotated `region` slabs, pure
  `reveal`/`demolish` planners and `foundation` `IntoAir` terrain fill ([ADR-0065](adrs/0065-materials-are-data-a-table-file-in-the-rig-grammar-and-every-vox-palette-entry-becomes-a-row.md),
  [ADR-0066](adrs/0066-a-large-prefab-is-stored-as-bricks-and-its-stamp-is-a-placement-the-world-finishes-as-chunks-arrive.md),
  [ADR-0067](adrs/0067-a-staged-structure-is-a-sequence-of-logged-stamps-over-the-map-with-a-write-policy-not-an-entity.md),
  [Plan 0083](plans/done/0083-anything-from-a-vox-palette-materials-a-material-file-and-large-scenes-stamped-into-the-world.md), [Plan 0084](plans/done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md), [Plan 0160](plans/done/0160-stamped-castle-far-field-and-shared-prefabs.md)); `apps/castle`
  integer Gothic fortress ([Plan 0042](plans/done/0042-generated-gothic-castle-stamped-at-generation.md), [Plan 0120](plans/done/0120-the-castle-rebuilt-under-the-sun-a-gothic-church-lit-from-above-and-a-crusader-fortress.md)), `apps/notre-dame` Slices 1–2 `5 cm` Île de la Cité + Gothic masonry shell, walkable *"La Forêt"* 13th-century oak roof trusses, batten-seamed `metallic` lead roof with shaft-lit lucarnes and `96 m` 1859 *flèche* with unbroken `L1..L3` coarse preservation ([ADR-0132](adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), [Plan 0177](plans/done/0177-notre-dame-5-cm-site-and-gothic-masonry.md), [Plan 0178](plans/done/0178-notre-dame-la-foret-trusses-roof-and-fleche.md)), and `apps/atoll` (`--source beach`) tropical atoll, coral lagoon & `1 km` open-ocean demo world ([Plan 0183](plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md));
  `profiling` facade with Tracy (`profiler-tracy`), puffin dump (`--profiler-dump`), in-editor `Profiler` dock tab with 2-tier 60 s `256x144` timeline replay, `Jump viewport to frame`, `live/profiles/latest/` spike bundle & `[Purge old]` retention, and floating GPU/CPU sparkline Timing HUD ([ADR-0077](adrs/0077-frame-profiling-through-the-profiling-facade-with-puffin-behind-an-app-feature.md),
  [ADR-0099](adrs/0099-the-profilers-deep-view-is-tracy-behind-an-app-feature-and-the-window-keeps-a-stat-row-a-2-s-strip-and-a-freeze-key.md),
  [ADR-0126](adrs/0126-svet-editor-hosts-an-in-process-frame-profiler-tab-beside-profiler-tracy.md), [Plan 0091](plans/done/0091-the-frame-profiler-scopes-across-threads-a-gpu-lane-a-dump-for-agents-and-a-hud-ticker.md),
  [Plan 0171](plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md), [Plan 0186](plans/done/0186-floating-gpu-and-cpu-timing-hud-with-sparklines.md), [Plan 0193](plans/done/0193-profiler-timeline-viewport-replay-and-log-retention.md));
  `--watch-shaders` live WGSL reload across all frame passes except `bake` ([Plan 0092](plans/done/0092-wgsl-hot-reload-in-the-fly-through-an-mtime-poll-pipelines-rebuilt-and-the-old-ones-kept-on-an-error.md),
  [Plan 0152](plans/done/0152-runtime-boundary-editor-decoupling-and-shader-overrides.md)); `svet-editor` (`apps/editor`) decoupled from `flythrough` with `1 Hz` idle throttle, RMB flight,
  live `.vox` import and 3D ghost placement ([ADR-0115](adrs/0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md),
  [ADR-0124](adrs/0124-editor-viewport-interaction-is-rmb-fly-with-uv-cropped-resize-and-embedded-hud-suppression.md),
  [ADR-0125](adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md),
  Plans [`0138`](plans/done/0138-one-editor-window-around-the-fly-through.md), [`0164`](plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md), [`0169`](plans/done/0169-editor-smoothness-rmb-focus-hud-and-inspector.md),
  [`0170`](plans/done/0170-live-vox-import-and-3d-ghost-placement.md)); unified 9-slot pixel-card creative belt, `Cursor::Free` pointer-driven Unified Asset Palette (`B`/`` ` ``) with drag-and-drop and `DragSprite`, `MMB` world eyedropper, left-docked `Tab` settings drawer and protocol-driven `svet-editor` thumbnail belt parity ([ADR-0140](adrs/0140-unified-creative-belt-pointer-asset-palette-and-free-fly-chrome.md), [Plan 0198](plans/done/0198-unified-creative-belt-asset-palette-and-chrome.md)); protocol-driven `Tab::Specimens` live flora inspector (`specimen` verbs, inline `Sun:` bar, isolated single-specimen stage & 7-stage lifecycle row) and live `H` / `View -> Creative belt` toggle ([ADR-0141](adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md), [Plan 0199](plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md)); app-side `settings.toml` / `SVET_CONFIG` TOML layering (`profile < file < flags < window`), `settings save`/`reset` and 10th-column `[metres]`/`[source]` `inspect/tree.rs` join ([ADR-0058](adrs/0058-the-apps-keep-render-settings-in-a-toml-file-layered-over-a-profile-through-an-app-side-field-table.md), [Plan 0073](plans/done/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md)); `svet-tester` & macOS Metal builds ([ADR-0054](adrs/0054-the-tester-build-is-a-launcher-that-runs-the-flythrough-per-scene.md),
  [ADR-0130](adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md), [Plan 0175](plans/done/0175-macos-metal-build-ci-and-tester-archive.md)), `12`-crate `crates.io` & `docs.rs` library packaging (`crates/svet` umbrella facade, semver caret manifests, `check-publish-hygiene.mjs`) and four-channel `itch.io` `butler` distribution (`svetengine.itch.io/svet`; [ADR-0145](adrs/0145-crates-io-workspace-packaging-umbrella-crate-and-itch-butler-distribution.md), [`Plan 0206`](plans/done/0206-crates-io-packaging-umbrella-crate-and-itch-distribution.md)); `svetengine.com` Astro 5 static website (`301` redirects on `svetengine.org` & `www.*`), token-swappable dual-audience flagship `/` (Alpine X-Ray Hero Curtain, `u64` carve sandbox, Game-Designer showcase & Bento gallery), `/create` designer workflow guide, `/architecture` multi-zoom SVG + synced `docs/nfr.md` route, generated `/llms.txt` + `/llms-full.txt` 12-crate API digests and DigitalOcean App Platform CDN deploy ([ADR-0147](adrs/0147-in-tree-astro-static-site-llms-digest-and-digitalocean-app-platform.md), [ADR-0149](adrs/0149-token-themed-dual-audience-site-zero-egress-explainers-and-guide-routes.md), [Plan 0208](plans/done/0208-public-website-llms-digest-and-digitalocean-deploy.md), [Plan 0210](plans/done/0210-dual-audience-flagship-site-and-interactive-explainers.md), [Plan 0211](plans/done/0211-designer-create-guide-and-architecture-site-routes.md)); offline 60 fps `--take`
  video showcase & `README.md` gallery ([ADR-0120](adrs/0120-a-video-take-is-a-headless-path-run-with-every-frame-settled.md), [Plan 0146](plans/done/0146-a-video-showcase-offline-path-takes.md),
  [Plan 0157](plans/done/0157-readme-redesign-and-post-polish-still-refresh.md)); and lavapipe `PipelineCache`, `apps/flythrough/src/test_support/` and tier/knob gates (Plans [`0043`](plans/done/0043-test-tiers-quick-gpu-full.md),
  [`0128`](plans/done/0128-the-gate-tiers-slowest-tests-read-quiet-cut-by-shared-fixtures-or-soak-marked-and-no-gpu-test-passes-by-skipping.md),
  [`0147`](plans/done/0147-gate-and-test-build-speed.md), [`0148`](plans/done/0148-headless-wasm-audio-sim-and-shell-fixes.md),
  [`0150`](plans/done/0150-world-generation-and-audio-simd-throughput.md), [`0158`](plans/done/0158-settings-split-and-expired-arm-removal.md), [`0168`](plans/done/0168-dead-rigs-walker-and-doc-gate-cleanup.md), [`0189`](plans/done/0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md), [`0212`](plans/done/0212-pipeline-cache-frame-0-warm-up-and-clip-priority.md) device-scoped OS `ShaderCache` & non-blocking `Frame::prepare_startup` [ADR-0150](adrs/0150-device-pipeline-cache-frame-zero-warmup-and-frustum-first-clip-priority.md)).
- **Open:**
  [`Plan 0110`](plans/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md)
  ([ADR-0088](adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md)), and world-space debug lines (`docs/backlog/tooling-and-process.md`).

### M8: Volumetrics, full-stack physics and debris (in progress)

- **Shipped collapse & physics Slice 1:** capped `0.8 m` support flood (`find_unsupported`) and integer `Op::Drop`, `Op::Remove`, yielding `drop_region_through` and `Op::Pile`
  ([ADR-0008](adrs/0008-collapse-as-capped-support-flood-and-rigid-vertical-drop.md), [ADR-0016](adrs/0016-a-falling-region-crushes-the-sub-threshold-voxels-in-its-path.md), Plans
  [`0009`](plans/done/0009-support-query-and-collapse-ops.md), [`0018`](plans/done/0018-server-routed-stamp-drop-and-remove.md), [`0022`](plans/done/0022-a-falling-region-crushes-sub-threshold-voxels.md)), upgraded to full-stack
  three-tier fixed-point rigid bodies in `svet-physics` ([ADR-0127](adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md),
  [Plan 0172](plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md): greedy brick-box compound shapes, 4-point SAT manifolds, Sequential Impulses, island sleeping at
  `2.46 ns` for 128 sleeping bodies / `1.245 ms` for 64 active colliding, voxel-fine `Op::Detach`, carvable off-grid `Prop`s and 128-body LRU `Debris` `Op::Settle`, plus [`Plan 0191`](plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md)'s `LogFile` format 5 physics material rows, `LIQUID` pass-through and `O(active)` sleeping-prop scaling at `9.13 µs` for 2 awake + 300 sleeping, [`Plan 0084`](plans/done/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)'s top-down `z_max -> z_min` staged structure `demolish` with `MAX_DETACH_CELLS = 48` `Op::Remove` fallback, and [`Plan 0194`](plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md)'s deterministic ragged boundary carving (`EditOp::with_ragged`, wire kind `12`), named `debris` resolution, calibrated `strength`/`density`/`debris` rows and multi-layer interior wood/masonry anatomy).
- **Shipped 3D froxel volumetrics:** world-meter `[0.5 m, 96.0 m]` temporal `Rgba16Float` 3D froxel scattering (`froxel_depth`, `froxel_scatter`, `froxel_integrate`), game-writable `Frame::set_media(&[MediaVolume])` (`MAX_MEDIA_VOLUMES = 32`), `ADR-0044` cave/interior analytic light halos, drifting indoor dust & stained-glass RGB cathedral shafts, `2 x 2` relative-depth bilateral `froxel_at` (`5 cm` mullion leak-free), and `VolumetricQuality` profile tiers (`0.38–0.73 ms` Floor / `0.52–1.25 ms` Rich indoor & cave, `+13.57 / +30.54 MiB` lazy VRAM), retiring `SkyLuts::shaft` and `wide_open_air` ([ADR-0133](adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md), [Plan 0180](plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md)).
- **Shipped water buoyancy & shallow-water waves:** fixed-point sub-octant Archimedes buoyancy at `C_b` (`(C_b - C_m) x F_b` self-righting/capsizing torque), anisotropic progressive linear + Morison quadratic drag, hydrostatic sleep (`2.88 ns` for 128 floating / `1.116 ms` for 64 active buoyant), deterministic 32-slot radial wave-packet prop coupling (`0` GPU->CPU readback), `svet-sim` wading/swimming, and lazy `512 x 512` (`6.00 MiB`, `+0 B` dry) toroidal `Rg32Float` GPU shallow-water waves (`0.033–0.034 ms` RTX 3080, depth shoaling & Neumann pier reflection; [ADR-0135](adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md), [Plan 0184](plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md)).
- **Shipped off-grid prop carving, impact fracture & paging (Physics Slice 2a):** wire kind `13` `Op::CarveBody` (`42 B <= 56 B`) with inverse-pose local carving, 6-connected splitting (`> 4` voxels into waking bodies; `1..=4` voxels into capped `RubbleBurst`s), `Host::raycast_body` (`logic.wit` native/Wasm parity), deterministic seeded `Material::strength` impact-plane fracture + `ContactEvent` telemetry, and `SpillIo`-backed `.vxp` sidecar prop paging on `Tier::Full` transitions (`146.87 µs` `16^3` carve split, `194.58 µs` `16^3` impact fracture, `2.35 µs` `128`-prop raycast, `1.344 ms` `64`-body step on Ryzen 9 5900HS; [ADR-0137](adrs/0137-off-grid-body-carving-wit-body-raycast-seeded-fracture-and-sidecar-prop-paging.md), [Plan 0195](plans/done/0195-off-grid-prop-carving-fracture-and-paging.md)).
- **Shipped structural cantilever shear & cascading world crush (Physics Slice 3a):** edit-triggered `45 deg`-corbel-cone integer cantilever shear, partial-brick voxel-hinge tree felling and multi-hop `< 64`-voxel fringe sweeping (`svet_world::stress`, `Host::overstressed` across native & `logic.wit`, `477.23 µs` `find_overstressed` / `858.84 µs` combined on Ryzen 9 5900HS), sparse `720`-axis / `3072`-brick whole-tree & hollow-spire single-body toppling with hinge-last partitioning and chunked `Op::Remove` fallback, and momentum-conserving `RigidBody`-into-world impact crushing in `Dynamics::body_step` (`46.85 µs` `16^3` roof crush, `1.333 ms` `64`-body step, `+0` wire op kinds, `+0` knobs; [ADR-0139](adrs/0139-edit-triggered-corbel-cone-cantilever-shear-and-momentum-conserving-world-crush.md), [Plan 0197](plans/done/0197-structural-cantilever-shear-and-cascading-world-crush.md)).
- **Shipped Tier 3 GPU micro-rubble, constitutive load paths & subterranean `WeatherZone`s:** sleeping `65,536`-slot LRU GPU micro-rubble ring (`1.00 MiB` lazy, post-FSR 2 instanced 3D boxes, [ADR-0138](adrs/0138-post-upscale-instanced-wgsl-micro-rubble-over-a-sleeping-lru-ring-and-mirror-bitmasks.md), [Plan 0196](plans/done/0196-gpu-micro-rubble-litter-and-contact-events.md)); constitutive `compressive`/`tensile`/`hardness` (`LOG_FORMAT = 7`), directed `0.8 m` tributary load DAG (`find_crushed`), spire buckling, mass-retaining breach lips and tower parapet snapping ([ADR-0144](adrs/0144-constitutive-material-mechanics-directed-load-paths-and-dead-weight-crushing.md), [Plan 0205](plans/done/0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md)); and `ceiling_z_m`-bounded subterranean `WeatherZone`s (`Drip`, `Snow`, `Spores`, `Arcs`; [ADR-0134](adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md), [Plan 0182](plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)).
- **Open M8 plans:**
  [`Plan 0181`](plans/0181-volumetric-fire-plumes-and-editor-media-placement.md) (blackbody volumetric fire/smoke plumes, `ThermalEmitter` & editor media placement, [ADR-0133](adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md)),
  followed by Physics Slices 4–6 (player coupling + CCD, joints/ragdolls, [ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)
  cellular dynamics) in [`backlog/world-and-streaming.md`](backlog/world-and-streaming.md).

### M9: Networking

- `svet-net`: a QUIC listen server (`quinn`), prediction and reconciliation for local edits, entity replication with interest management, late join by seed plus compressed op log, and
  positional voice through M4's acoustic occlusion (`docs/backlog/later-apps.md`).
- **ADRs expected:** transport (extending [ADR-0007](adrs/0007-server-op-log-byte-channel-shared-and-owned-clients.md)); voice codec.

### M10: Outdoors (in progress)

General open-sky engine mechanisms driven explicitly by the game (zero wall-clock reads; sequence in [`docs/plans/README.md`](plans/README.md)):

- **Shipped atmosphere, aerial haze, valley fog, night sky, clouds & weather:** Hillaire GPU atmosphere LUTs and game-controlled time of day ([ADR-0026](adrs/0026-atmosphere-from-hillaire-luts-built-on-the-gpu-at-runtime.md),
  [ADR-0027](adrs/0027-the-sun-shadow-is-one-per-pixel-ray-in-the-light-pass.md), [Plan 0032](plans/done/0032-sun-and-sky-hillaire-atmosphere-time-of-day-and-an-outdoor-testbed.md)),
  aerial perspective haze (`HAZE_PEAK = 50.0`), height-and-hollow 3D froxel valley fog (`<= 96 m`) and `16/4/1`-rooks `1.22 km` shadowed `sky_aerial` far mist ([ADR-0133](adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md), [Plan 0035](plans/done/0035-aerial-perspective-and-volumetric-clouds-with-cloud-shadows.md),
  [Plan 0154](plans/done/0154-grand-canyon-strata-relief-and-haze-depth.md), [Plan 0180](plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md)), Night Sky Part 1 (`9,096` J2000 BSC5 twinkling stars, procedural Milky Way, 5-mip `256^2` NASA LRO / procedural `MoonMap` phased moon with LOLA terminator crater relief, decoupled `Night::moon_disc` radiance and 3D
  moonlight shadows, `16` sky bodies, airglow and Purkinje `NightTint`; [ADR-0032](adrs/0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md), [ADR-0148](adrs/0148-mipmapped-orthographic-moon-hemisphere-in-night-data-and-decoupled-disc-radiance.md),
  [Plan 0037](plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md), [Plan 0209](plans/done/0209-lro-moon-albedo-relief-and-disc-exposure.md)), **Clouds 1** (lazy `128^3`/`32^3` GPU 3D noise, quarter-res `2x2` depth-clipped 3D fly-through cumulus shell, analytic upper cirrus, `192 x 64` `cloud_sky` LUT for `E_sky`/lake reflections, `512^2` altitude-aware Beer Shadow Map feeding sun shadows, crepuscular shafts & FSR 2 reactive edges, `0.339 ms` Floor / `+17.83 MiB` active / `+0 B` `Off`; [ADR-0030](adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md), [Plan 0187](plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md); Night Sky Part 2 aurora & Clouds 2 follow in `docs/backlog/look-and-light.md`), and **Weather 1** (clock-free tick-stepped `Weather`, multi-rate `leaf_water`/`wetness`/`puddles`/`snow_cover`/`aerosol_washout`, lazy `0.2 m` dirty-tile `FallMap`, closed-basin `Sky`-Fresnel puddles, `27`-count slope snow cover, Koschmieder humidity haze, post-FSR 2 rain streaks, softened snow, splashes & shoreline-checked `LIQUID` rings, `0.093–0.119 ms` settled Floor / `+16.50 MiB` active / `+0 B` clear; [ADR-0031](adrs/0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md), [Plan 0036](plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)).
- **Shipped unified 3D sun, calm outdoor GI & stained glass:** stateless 1-ray 3D hierarchical sun walk (`L0..L3`) with static `Rg32Uint` footprint-filtered far normals (`-97.81 MiB` `GpuWorld`
  VRAM; [ADR-0122](adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md), [Plan 0156](plans/done/0156-unified-3d-sun-walk-and-static-normals.md)), smoothed 27-bit mask
  sky normals and `level_columns` far-cliff sky occlusion (Plans [`0086`](plans/done/0086-still-outdoor-light-baked-sky-visibility-a-long-history-solid-canopy-shadows-and-stair-history.md),
  [`0096`](plans/done/0096-the-bake-queues-drain-tiers-a-drain-slice-the-step-and-the-slow-adapters-light-pass.md),
  [`0098`](plans/done/0098-a-calm-light-by-default-no-screen-history-smooth-sources-to-the-mid-range-and-the-fsr-2-turn.md),
  [`0124`](plans/done/0124-unbaked-faces-and-the-near-wait-a-graded-sky-answer-and-the-light-reach-streamed-first.md),
  [`0136`](plans/done/0136-full-resolution-lighting-and-the-filter-cut.md), [`0143`](plans/done/0143-the-smoothed-sky-normal-computed-once.md), [`0145`](plans/done/0145-stable-light-while-the-world-loads.md),
  [`0153`](plans/done/0153-canyon-shadows-far-sky-and-profile-parity.md)), and daylit stained glass + 6-face baked chromatic sky bleed + 3D froxel cathedral shafts ([Plan 0155](plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md),
  [Plan 0176](plans/done/0176-five-centimetre-world-readiness-and-chromatic-sky-bleed.md), [Plan 0180](plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md)).
- **Shipped `1 km` far-field clipmap & view-ordered streaming:** 3-level (`20/40/80 cm`) indexed sign-major quad raster prepass (`69.0 M` quad pool inside `0.72 GB` reserved VRAM), 1-unit clip
  masks, Q14 frustum + key-light sweep priority, atomic parent-hold stand-ins in `30 m/s` flight, and stamped `--castle` coarse mip support ([ADR-0028](adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md),
  [ADR-0095](adrs/0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md),
  [ADR-0116](adrs/0116-the-far-field-fills-coarsest-level-first-and-in-view-first-and-draws-no-face-beside-an-absent-clip-chunk.md),
  [ADR-0119](adrs/0119-the-coarsest-levels-casters-toward-the-key-light-fill-before-finer-levels-in-view.md), Plans [`0033`](plans/done/0033-far-field-clipmap-to-a-kilometre.md),
  [`0111`](plans/done/0111-the-stagger-in-flight-on-streamed-scenes-read-quiet-after-plan-0107-then-cut.md),
  [`0139`](plans/done/0139-far-field-fills-fast-with-a-stable-stand-in.md), [`0141`](plans/done/0141-far-field-after-jumps-pool-and-sun-cells.md),
  [`0142`](plans/done/0142-band-reads-surface-cells-the-window-removals.md), [`0144`](plans/done/0144-far-raster-facing-draws-and-indexed-quads.md),
  [`0149`](plans/done/0149-lossless-shader-post-and-far-raster-cuts.md), [`0151`](plans/done/0151-mirror-sync-light-ranges-and-frame-cpu.md),
  [`0160`](plans/done/0160-stamped-castle-far-field-and-shared-prefabs.md), [`0161`](plans/done/0161-view-ordered-streaming-and-atomic-parent-hold.md),
  [`0204`](plans/done/0204-bounded-streaming-sync-eviction-and-bake-slots.md) ([ADR-0143](adrs/0143-bounded-streaming-sync-evicting-image-pool-and-active-ring-bake-store.md): `O(1)` ring-bucketed `select`, bitset `PoolAlloc`, 32-shard evicting `64 MiB` `ImagePool`, stale worker cancellation, multi-chunk incremental steps, budgeted `FarState::scroll`/`ViewEpoch` and `64`-slot preemptible `JobLoop` + `r_bake = 20` active-ring `BakeQueue`/`Store`), and [`0212`](plans/done/0212-pipeline-cache-frame-0-warm-up-and-clip-priority.md) ([ADR-0150](adrs/0150-device-pipeline-cache-frame-zero-warmup-and-frustum-first-clip-priority.md): `L4..L5` `Bounded`/`MAX_COARSE_LEVEL`/`FarCopy` scale cutoffs and frustum-first `PLACE_MARGIN` clip priority)).
- **Shipped optical liquids (`Water 1` & `1.5`), buoyancy & shallow-water waves:** `MaterialFlags::LIQUID`, 8-wave metric Gerstner normals with `1 / |d.z|` grazing Nyquist filtering and 2D finite-crest swell envelopes, 4-corner `water_tint` depth grading, dielectric Fresnel reflections (`Sky`, `CoarseTrace`,
  `FullTrace`; expired `WaterReflection::Off` retired), `cloud_bsm` water shadows, seamless `-90 deg` nadir `switch_t[0]` blend, Snell refraction + submerged Snell's window/TIR + virtual-depth FSR 2 motion vectors, stateless `water_bathy` sea-stack wraparound surf foam, storm whitecaps, gentle-slope (`< 25 deg`, `<= 0.30 m`) wet-sand beach swash, profile-tiered wave-Jacobian seabed caustics, `4`/`6`-tap submerged sun shafts and `Group::Water` (`water_foam`, `water_caustics`; `+0 B` VRAM, `Floor` `11.00–14.97 ms <= 16.6`), far-field lake meshing, bounded hydrostatic dig-flooding, fixed-point `C_b` Archimedes buoyancy/drag, `svet-sim` wading/swimming, and lazy `512 x 512` (`6.00 MiB`, `+0 B` dry) toroidal GPU shallow-water waves ([ADR-0029](adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md),
  [Plan 0034](plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md), [ADR-0135](adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md), [Plan 0184](plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md), [ADR-0146](adrs/0146-stateless-inline-ocean-surf-foam-beach-swash-caustics-and-underwater-shafts.md), [Plan 0207](plans/done/0207-coastal-surf-foam-caustics-and-underwater-shafts.md)).
- **Shipped terrain, grown woods & demo worlds:** layered voxel colour ([ADR-0090](adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md),
  [Plan 0112](plans/done/0112-the-rich-profile-and-the-voxels-colour-in-layers.md)), seeded
  decoration pass with rule-shaped halos ([ADR-0097](adrs/0097-decoration-is-a-seeded-pull-pass-in-a-source-wrapper-over-a-haloed-neighbourhood-with-rules-the-consumer-supplies.md),
  [ADR-0100](adrs/0100-a-decoration-pass-reads-a-halo-shaped-by-what-its-rules-declare-and-chunks-share-no-cache-of-inner-voxels.md),
  Plans [`0113`](plans/done/0113-overgrowth-by-shape-a-seeded-decoration-pass-over-generated-chunks.md), [`0115`](plans/done/0115-vegetation-forms-clumps-vines-and-flowers-as-voxels-with-a-rich-detail-form.md),
  [`0121`](plans/done/0121-the-decoration-passs-own-cost-a-halo-shaped-by-the-rules-reads-and-a-presence-pre-test.md)), `GradientNoise`, `Curve` and Grand Canyon eroded strata + pinyon/juniper/riparian flora in
  `apps/ruins` ([ADR-0102](adrs/0102-the-engines-terrain-primitives-are-integer-gradient-noise-with-derivatives-and-a-fixed-point-curve.md), [ADR-0110](adrs/0110-a-bounded-simulated-basin-sampled-by-columns.md),
  Plans [`0114`](plans/done/0114-the-ruins-demo-world-canyons-a-lake-and-overgrown-ruins-in-apps.md), [`0123`](plans/done/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md),
  [`0154`](plans/done/0154-grand-canyon-strata-relief-and-haze-depth.md), [`0185`](plans/done/0185-canyon-pinyon-pines-junipers-reeds-and-scrub.md)), and 80-item
  multi-species grown `Woods::Sizes` / `Biomes` with whorled conifers, gnarled pine scaffolds, trunk collars/scars and porous far copies ([ADR-0091](adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md),
  [ADR-0101](adrs/0101-regions-are-seeded-sites-on-a-warped-jittered-lattice-and-what-a-region-plants-is-the-consumers-mix.md),
  Plans [`0116`](plans/done/0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md),
  [`0122`](plans/done/0122-tree-models-with-real-variety-size-classes-to-giants-and-a-first-region-map.md), [`0159`](plans/done/0159-one-forest-grown-trees-and-foliage-normals.md), [`0188`](plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md), [`0194`](plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md) concentric bark/sapwood/heartwood wood rings, open log ends & ashlar-over-rubble-core masonry, and [`0199`](plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md) shared `apps/flora` multi-leader `grow::scaffold` broadleaves, `Tips::Plates`, dorsal-ridged roots, 7 ecological `Habit`s, `FarCopy` L3 crown retention, analytical `L1..L3` far coconut palms, dry palm skirts, multi-plate reef corals & `--source specimens` studio, plus [`0200`](plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md) pure-integer `StoneField`/`Vessel`/`Frond` builders (`svet_world::shape`), 4-tier `10 cm` undergrowth, mossy/erratic/stratified boulders, damped-bedding talus scree, shoreline driftwood across four worlds, woodland fungi & the sixth `Regions` Vvardenfell `FungalGrove` `25–40 m` giant-mushroom biome [ADR-0141](adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md)), `1.5 km` (`15,000`-voxel) alpine `MountainSource` (`--source mountains`) with dithered snow/scree couloirs, subalpine conifer timberlines, watertight `L1..L3` clip rings and seamless `switch_t[0]` deep-water scattering ([Plan 0166](plans/done/0166-mountains-with-kilometre-relief.md)), `apps/notre-dame` Slices 1–3 `5 cm` Île de la Cité basin, Gothic limestone shell, walkable *"La Forêt"* oak trusses, `metallic` lead roof, `96 m` 1859 *flèche*, CC0 stained glass, shared `.vox` sculptures & `--path notre-dame` ([ADR-0132](adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), [Plan 0177](plans/done/0177-notre-dame-5-cm-site-and-gothic-masonry.md), [Plan 0178](plans/done/0178-notre-dame-la-foret-trusses-roof-and-fleche.md), [Plan 0179](plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md)), `apps/atoll` (`--source beach`) pull-evaluated tropical atoll, turquoise-to-cobalt carbonate lagoon, Seychelles karst headlands, submerged coral arch, `18–28 m` coconut palms, hydrostatic beach digging & `20 km` pelagic ocean ([Plan 0183](plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md), [Plan 0202](plans/done/0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md)), 5-level `4.1 km` (`2.05 km` at `5 cm`) clipmap + `4–20 km` toroidal `FarSkirt` & `apps/nepal` (`--source nepal`) 1:1 public-domain NASADEM Khumbu Himalayas ([ADR-0142](adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), [Plan 0201](plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md), [Plan 0202](plans/done/0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md), [Plan 0203](plans/done/0203-nepal-himalayas-public-domain-dem-world.md)), and **Weather 2** moving `StormFront`s, rain curtains, rainbows, 5-stage 3D forked lightning, cave `WeatherZone`s & `WeatherSynth` ([ADR-0134](adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md), [Plan 0182](plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)), and **near-camera sub-voxel meadow grass, wildflowers, gust wind & entity bending** (`128 x 128 x 32` `2.5 cm` toroidal GPU sub-brick pool with `R = 32 m` `[26, 32 m]` taper, shared-memory empty-brick skip, host-face `+Z` `bake::Store`/albedo anchoring, stateless `settings::Wind` + FSR 2 motion vectors, and decaying `64 KiB` entity-push trails; `25.84 MiB <= 26 MiB`, `overflow = 0`, `+0 B` `cave`/`Off`/`Portable`, Floor `12.66–13.27 ms` / Rich `14.89–15.55 ms <= 16.6 ms`; [ADR-0129](adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md), [Plan 0127](plans/done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)).
- **Open M10 plans:**
  - **Sub-voxel vegetation:** [`Plan 0174`](plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) ([ADR-0129](adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md): 3D canopy leaf fringes, hanging vines & crown wind over Plan 0127's pool).
  - **Landscapes, liquids, media & flagships:** [`Plan 0181`](plans/0181-volumetric-fire-plumes-and-editor-media-placement.md) (volumetric fire/smoke plumes
    & editor media placement, [ADR-0133](adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md))
    and [`Plan 0110`](plans/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md)
    (post-M10 shader math & `SHADER_F16`); Water 2 rivers/waterfalls and [ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) cellular fluids follow in `docs/backlog/`.

### Unscheduled: PC VR

Not a numbered milestone and not on the first consumer's list. Compute ray marching (zero per-view vertex work, uniform head pose for late latching, tile-dispatch foveation), head-relative HRTF
audio (M4) and shared `VolumePool` entities (M6) keep the door open. Adding VR requires a sibling `svet-xr` OpenXR shell (`openxr` + `wgpu-hal`), a dedicated high-end GPU profile in `nfr.md`
(90 Hz stereo is `3.3–6.6x` 1080p60 pixel rate, never a baseline-GPU target), and view-shared irradiance. Prerequisites: M2 closed, M6 hands/tools, and a headset on the dev box.

## Risks

- **Denoising & temporal stability (M2/M10):** mitigated by lavapipe golden SSIM + pixel floors,
  no-screen-history baked world records ([ADR-0082](adrs/0082-the-light-pass-keeps-no-screen-history-by-default-and-reads-smooth-sources-to-the-mid-range.md)),
  and discrete GPU timing bars on the RTX 3080 Laptop dev reference ([ADR-0136](adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md); the 6 GB discrete floor card remains unacquired).
- **VRAM & generation throughput at `1 km`:** mitigated by packed bit-plane bricks ([ADR-0012](adrs/0012-mask-first-brick-with-per-brick-palette-planes.md)),
  1-unit clip masks, up-front pool budgets ([ADR-0013](adrs/0013-mirror-reserves-its-vram-budget-up-front.md)),
  `RadiusRule` pressure demotion, and view/frustum-ordered worker streaming ([Plan 0161](plans/done/0161-view-ordered-streaming-and-atomic-parent-hold.md)).
- **`wgpu` feature & platform portability:** shaders stay pure WGSL checked offline against SPIR-V,
  DXIL and Naga MSL 2.4 (`gpu_shader_portability`, [ADR-0130](adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md));
  any capability-gated path (such as `SHADER_F16`, [ADR-0088](adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md)) requires its own ADR and `f32` fallback.
- **Determinism across platforms:** enforced by integer/fixed-point edit and physics math,
  `clippy.toml` + `check-determinism.mjs` bans, deterministic WASI clocks/fuel, and pinned CI vectors across Linux, Windows and macOS (`nfr.md` §6).
- **The upscaler port (M2, retired):** FSR 2.2.1 in WGSL shipped ([ADR-0034](adrs/0034-fsr-2-ported-to-wgsl-as-the-default-upscaler-candidate.md)),
  our own upscaler was removed ([ADR-0086](adrs/0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md)),
  and `Floor`/`Portable`/`Rich` run FSR 2 at scale `2` ([ADR-0113](adrs/0113-lighting-runs-at-the-render-resolution-fsr-2-is-the-one-upscaler-and-prefiltered-light-passes-around-the-spatial-filter.md)).

## What the engine will not do

- Own gameplay: loot, monsters, items, levels, AI, a gameplay noise model. The consumer builds those on the engine's queries and results.
- Be a framework: no ECS, no scene editor in `crates/` (`apps/editor` is an optional protocol-driven `egui` app, ADR-0115), and no general non-voxel asset pipeline.
- Run a floating-point or external non-deterministic rigid-body library (`rapier`, `avian`) in the authoritative world. Authoritative rigid bodies (`svet-physics`, ADR-0127) run in deterministic
  `i64`/`i128` fixed point through logged `Op`s; `f32` physics is restricted to client-only cosmetic Tier 3 WGSL micro-rubble.
