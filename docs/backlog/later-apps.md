# Backlog: Later apps

Editor sculpting tools, asset pipelines, public site / standalone WebGPU showcase and `svet-net` M9 multiplayer entries from [`../backlog.md`](../backlog.md) (the `5 cm` Notre-Dame flagship showcase is taken by approved [Plans 0177](../plans/0177-notre-dame-5-cm-site-and-gothic-masonry.md)–[0179](../plans/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md)). Unscheduled text-compiler (`ADR-0072`) entries live in [`../backlog-archive.md`](../backlog-archive.md).

## Editor sculpting: material belt, integer-SDF/noise brushes, surface-paint and op-log undo (owner, 2026-12-01, updated 2026-12-19)

Interactive voxel authoring tools for `svet-editor` / `flythrough` (zero gameplay in `crates/`, building on [Plan 0170](../plans/done/0170-live-vox-import-and-3d-ghost-placement.md)'s 3D ghost and red carve silhouette previews): a material-slot belt, composable pure-integer CSG/SDF primitives (sphere, box, cylinder, slab, line, wall, flatten, hollow, rounded, torus) + integer-noise masks, a surface-only `replace-material` mode (`scallyw4g/bonsai` teardown: paint moss, scorch or ore onto existing surfaces without altering geometry, attached lazily by AABB to streaming chunks), and per-session undo driven by `svet-world`'s op log (`ADR-0007`).
**Pick up:** ready now as the first dedicated sculpting-tools plan for `svet-editor`.

## Full editor placing interface and asset browser (owner, 2026-11-18, 2026-12-11)

Remaining multi-round `svet-editor` (`egui`, `ADR-0115`) items after [Plan 0164](../plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md) and [Plans 0169](../plans/done/0169-editor-smoothness-rmb-focus-hud-and-inspector.md)–[0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md) (which took RMB edit/latch focus, live `.vox` import/asset browser & 3D ghost placement, and the `Profiler` dock tab): 3D viewport transform/snapping gizmos on already-placed entities/lights, clearance/operation preview, and symmetry/copy-as-prefab extraction from world regions.
**Pick up:** ready now — one focused two-day `svet-editor` plan per round, guided by owner interviews.

## Editor setting tooltips and illustrated user manual (owner, 2026-12-20)

Every setting, toggle, slider and action in `svet-editor`'s Inspector and top bar should show a concise hover tooltip explaining what it changes, its units/tradeoffs and any preconditions (sourced directly from `svet-inspect` / `toggles` metadata so tooltips never drift from the code), paired with an extensive `docs/editor.md` guide featuring screenshots, workflow walkthroughs and runnable examples (importing `.vox` assets, placing lights/entities/structures, worldgen contour/A-B overlays, and reading the `Profiler` tab).
**Pick up:** ready now ([Plans 0170](../plans/done/0170-live-vox-import-and-3d-ghost-placement.md)–[0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md) closed).

## Unified editor and engine tool modes and exit UX (owner, 2026-12-20)

Placement and editing modes (entity placement, structure stamping, light placement, carve/dig, and camera flight) grew incrementally and need one coherent, intuitive tool state machine across both `svet-editor` and bare `flythrough`: an explicit active-tool indicator, one consistent unambiguous cancel/exit key inside the viewport, predictable transitions between tools and flight, and clean mode handoffs.
**Pick up:** ready now — dedicated `/architect` interview + focused editor-UX plan ([Plans 0170](../plans/done/0170-live-vox-import-and-3d-ghost-placement.md)–[0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md) closed).

## Heightmap and glTF/OBJ mesh import and export in svet-assets (owner, 2026-12-19)

`svet-assets` currently imports `.vox`, `.rig`, `.materials` and `.voxtext` only. Add three deterministic offline DCC round-tripping paths (new crate dependency requires an ADR): (1) a 16-bit PNG/raw heightmap loader feeding `WorldSource` / `Curve`; (2) an offline deterministic `glTF`/`OBJ` mesh-to-`Prefab` voxelizer (exterior flood fill or winding-number fill, colours quantized to the material palette, promoted from [`../backlog-archive.md`](../backlog-archive.md)); and (3) a binary-greedy-meshed `.obj` / minimal `.gltf` exporter over any `Prefab` or `ChunkExtent`.
**Pick up:** when `svet-editor` or external art/trailer workflows need DCC mesh import/export or authored heightmap relief.

## Multiplayer replication patterns and wire coverage for `svet-net` M9 (owner, 2026-12-01, updated 2026-12-25)

Consolidates M9 networking, `ADR-0007` wire messages, and `Plan 0089` `svet-dst` extensions: (1) from `voxelize/voxelize` (`2026-12-19` teardown), quantized `Eq`-checked binary motion lane (matching `svet-entity` fixed-point + Q14 poses), hysteresis-banded enter/leave interest management, client-side `HeldServerUpdates` buffer for edits arriving before streaming chunks land, and tick-anchored lag compensation (`resolve_ray_at_tick`); (2) record an Outcome or companion M9 wire ADR covering `Message::Boundary` / `Message::Start` (`Plan 0089`), `LOG_FORMAT = 5` runtime material/physics rows (`Plans 0170/0191`), and wire op kinds `7..=11` (`Plans 0172/0084`); (3) extend `svet-dst` with a byte-level wire `Channel` seam beside `SimNet` (`ADR-0073` Alternative A), `SurfaceMover` crawlers in `net`, and a `loom`/`shuttle` pass over `ChunkStore` eviction races.
**Pick up:** when `svet-net` M9 QUIC / replication planning begins.

## Playable minimal starter game example with ECS and game HUD (owner, 2026-12-19)

`apps/` holds visual testbeds and `svet-editor`, while `docs/consumer-guide.md` shows single-crate snippets rather than one cohesive playable loop. Add a compact (`~500–800` LOC) standalone starter game template wiring `svet-world`, `svet-render`, `svet-sim`, `svet-audio` and `svet-runtime` with a lightweight external ECS (`hecs` or `bevy_ecs`), an `egui` HUD composited over `Presenter`, entity encounters, win/lose flow and save/restart.
**Pick up:** ready now ([Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) and `v0.100.0` closed), or alongside the first `crates.io` release.

## Technical video devlog series and short-form showcase clips (owner, 2026-12-19)

With [Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md)'s offline `--take` renderer and the manual `@svet_voxel` X export workflow shipped, ongoing media items are: (1) curating additional CC0/Public Domain ambient tracks or recorded Moog Matriarch / felt-keys beds in `~/Work/svet-media/audio/` (with `SOURCES.txt`); (2) trialling live OBS free-flight commentary devlogs alongside offline `--take` episodes; and (3) producing a 60–120 s `"How a Svet Pixel Is Made"` explainer interleaving real pass wipes with programmatic `EMPTY_BIT` / brick-mask / `far raster` / 3D sun-walk / `BakeThread` animations plus interactive blog visuals.
**Pick up:** ongoing across M10 showcase milestones.

## Hot-reloaded client scripting with `svet-script-lua` (`mlua`) (owner, 2026-12-19)

`docs/roadmap.md` reserves `svet-script-lua` (`mlua`) for client-side scripts alongside deterministic Wasm server logic (`svet-script-wasm`), currently deferred until a consumer asks. Adding sandboxed, hot-reloaded Lua hooks for UI, camera, audio triggers and rapid prototyping removes the Rust recompile cycle for modders and designers.
**Pick up:** when a consumer game, starter template or modding story needs fast client-side iteration without Rust rebuilds.

## Headless and editor `place-physics` drop-and-settle placement (owner, 2026-12-22)

From the `2026-12-22` `Arakuma-Studio/JasperEngine` teardown (`jasperengine-editor place-physics`): let humans and AI agents spawn one or more `Prop`s / prefabs above uneven terrain or existing structures and advance `svet-physics` (`BodyWorld::step`, [ADR-0127](../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)) headlessly until all bodies enter island sleep (or hit a deterministic tick cap), writing their resting poses (or stamped voxels) straight into the scene/op-log — exposed identically as an `svet-editor` viewport/Inspector verb and a windowless `--inspect` / CLI command.
**Pick up:** ready now ([Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) closed) on the next `svet-editor` placement or Physics 2 authoring pass.

## Opt-in engine-drawn HTML/CSS game UI crate (`svet-ui`, owner, 2026-12-22)

`egui` fits developer tooling (`svet-editor`), whereas shipping consumer games and AI-agent workflows benefit from declarative HTML + CSS menus, HUDs, inventories, transitions and localized typography without embedding an OS WebView or Chromium/CEF (which breaks headless lavapipe CI goldens, Wayland fullscreen compositing and cross-OS parity). Build an opt-in non-default workspace crate (`svet-ui`, paired with `Presenter`'s `wgpu::TextureView` overlay hook and `svet-script-lua` / Rust data bindings, requires a dependency ADR) rendering a fast Flexbox/Grid + CSS + shaped-text + SVG subset directly in `wgpu` (`< 0.2 ms` GPU) with headless lavapipe golden tests.
**Pick up:** alongside `svet-script-lua` or the playable starter-game template once `Presenter`'s game-HUD compositing hook lands.

## Editor UI layout, visual discipline and inspector ergonomics (owner, 2026-12-22)

Reference patterns gathered for `svet-editor` (`egui`, [ADR-0115](../adrs/0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md); append future UI examples here):
- **Visual hierarchy (Detis Engine shots, 2026-12-22):** neutral dark charcoal panels + 1 px hairlines, one cool accent (teal/cyan) for active states/links/selection and one warm accent (amber/orange) reserved for active viewport tools/dirty markers; **neutral dark `CollapsingHeader` bars** (not loud accent bars), **strict 2-column label-left / full-width-widget-right property grids** (prevents right-side label clipping), labeled hairline sub-dividers (`── Tone Mapping ──`), and thin R/G/B left-edge stripes on 3-channel XYZ/RGB drag boxes.
- **Panel separation:** split non-entity global authoring into bottom-left tabs (**`Engine Settings`** with `UI Scale (%)`, `Reset to Defaults`, audio bus dB sliders | **`World Settings`** for exposure/fog/wind/weather/color | **`Material Editor`** for palette rows with inline material preview chips), keep top-left **`World Inspector`** with `+ Add`, search filter, collapsible folders and orange `*` dirty indicators (plus `* Unsaved changes` in the menu bar), and reserve the right dock for **`Entity Inspector` | `Asset/Entity Browser`**.
- **Viewport frame & domain inspectors:** hug the viewport with a slim left vertical tool rail (Translate/Rotate/Scale, space, snap, grid, visibility — feeding `Unified editor and engine tool modes`) and a compact top viewport strip (icon toggles with orange active state, Play/Pause accent button, inline `Spectator Speed` drag value); rotated OBB selection wireframes + planar XY/XZ/YZ gizmo squares; domain inspectors for `svet-entity` clips (`Time` scrubber, `Speed`, `Loop`, `Attachment Sockets`), `svet-physics` bodies (`Debug Visualization` toggle) and emitters (`Active` counts, swatches); actionable `Log` toolbar (`Info`/`Warning`/`Error` filters, `Auto-scroll`, `Copy`, `Clear`) + sibling `Content Issues` tab alongside the headless `check` project doctor.
**Pick up:** paired with `Unified editor and engine tool modes and exit UX` and `Editor setting tooltips and illustrated user manual` for the next dedicated `svet-editor` UX polish plan (keep `svet-editor` protocol-driven via `svet-inspect` metadata).

## Populous-style true-3D island god-game consumer prototype (owner, 2026-12-25)

Second consumer prototype in a sibling repository (keeping `crates/` strictly game-agnostic alongside `~/Work/voxel-roguelite`), trading *Populous: The Beginning*'s 1998 toroidal heightmap globe for a true-3D volcanic island/archipelago (`SEA_LEVEL_Z = 0` ocean, `voxel_size = 0.2–0.25 m`, smooth RTS-god-view to Shaman-shoulder camera). Vertical slice ("The Shaman's Island"): three `OpLog`-replicated earth-shaping spells (*Landbridge* `Mode::Fill` displacing `LIQUID`, *Undercut/Erode* `Mode::Carve` with hydrostatic sea flooding + `find_unsupported` / `svet-physics` rigid-body cliff collapse, and *Blast* crater + knockback drowning) plus a one-tribe loop (~40–60 compact 4-part `.rig` Braves with `ADR-0074` team tints/outlines and 1-part far LODs, harvesting wood via `EditResult`, flattening `WalkableMap` plots, and stamping staged `.vox` huts). Also serves as the second-consumer pressure test on RTS zoom-out `MAX_ENTITIES` / `MAX_ENTITY_PARTS` caps and high-altitude `RadiusRule` residency.
**Pick up:** once Plans [0084](../plans/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) (staged structures), [0085](../plans/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) (entity variants), [0183](../plans/0183-tropical-atoll-coral-lagoon-and-open-ocean.md) (island & open ocean) and [0181](../plans/0181-volumetric-fire-plumes-and-editor-media-placement.md)/[0182](../plans/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md)/[0184](../plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) (fire plumes, 3D lightning, water buoyancy) close so the full M6/M8/M10 capability picture is in place.

## Dungeon Keeper-style true-3D subterranean keeper consumer prototype (owner, 2026-12-25)

Sibling-repository consumer prototype (keeping `crates/` game-agnostic) bringing true-3D verticality and physical `10 cm` voxel destruction to the *Dungeon Keeper* formula: multi-floor subterranean digging & gold-seam mining (`EditOp` + `EditResult` ore yield, `INDESTRUCTIBLE` bedrock/gems, high-`hardness` reinforced masonry and room stamps), sapping tunnels & murder-holes that collapse upper floors into lava/water chasms (`find_unsupported` + `svet-physics` + `LIQUID`), ray-probed acoustic pickaxe occlusion + FDN cavern reverb (`svet-audio`), and seamless first-person *Possession* (`CharacterController`, ceiling-crawling `SurfaceMover` and `16–32` part socketed rigs well inside `MAX_ENTITIES = 512`). Needs one small engine-side `svet-render` addition when picked up: a primary-ray horizontal `cut_z` roof-cutaway plane in `hit.wgsl` so overhead Keeper view sees inside enclosed multi-story rooms while baked GI, shadows, cavern reverb, structural collapse and first-person *Possession* keep the real closed ceiling.
**Pick up:** once Plans [0084](../plans/0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) (staged structures / masonry & room stamps), [0085](../plans/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) (entity variants), [0173](../plans/0173-opaque-metallic-and-ggx-specular-shading.md) (`Material::metallic` GGX treasury gold/armour glint) and [0180](../plans/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md)/[0181](../plans/0181-volumetric-fire-plumes-and-editor-media-placement.md) (subterranean mist, torch halos & brazier/forge fire plumes) close, paired with a `svet-render` primary-ray `cut_z` cutaway plan.

## Public engine website, API docs and standalone WebGPU showcase demo (owner, 2026-12-25)

Promoted back from [`../backlog-archive.md`](../backlog-archive.md) (`A documentation site and project page / WebGPU demo`): build a unified public project website combining engine showcase media, architecture guides, rendered `rustdoc` / API reference and an embedded standalone browser WebGPU + Wasm interactive demo (`voxel.tsx.md` playable-card takeaway). Keep the web demo as its own bounded showcase target so native `flythrough` and `crates/` never trade native desktop performance or headless/CLI ergonomics for browser constraints.
**Pick up:** later, once M8/M10 core features and the `crates.io` public API surface stabilise and the owner sets up the main project domain.
