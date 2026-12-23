# Backlog: Later apps

Editor sculpting tools and `svet-net` M9 multiplayer entries from [`../backlog.md`](../backlog.md) (the `5 cm` Notre-Dame flagship showcase is taken by draft [Plans 0177](../plans/0177-notre-dame-5-cm-site-and-gothic-masonry.md)–[0179](../plans/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md)). Unscheduled text-compiler (`ADR-0072`) and public website / WebGPU demo entries live in [`../backlog-archive.md`](../backlog-archive.md).

## Layered integer-SDF and noise brushes with surface-paint mode (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`docs/editor.md`, `shaders/terrain/world_edit.fragmentshader`, `src/engine/world.cpp` `InitOctreeNode`): composable pure-integer CSG primitives (hollow, rounded, torus, cylinder) + integer-noise masks with a surface-only `replace-material` mode (paint moss, scorch or ore onto existing surfaces without altering geometry), attached by AABB to streaming chunks so large authored edits apply lazily without forcing non-resident chunks to load.
**Pick up:** with the hand-building editor tools below.

## Building by hand: material belt, ghost brush preview, brushes and undo (Archreon, 2026-12-01)

Interactive voxel authoring tools for `svet-editor` / `flythrough` (zero gameplay in `crates/`): a material-slot belt, additive/subtractive/paint brushes (sphere, box, cylinder, slab, line, wall, flatten), a depth-tested ghost preview rendered by `svet-render`, and per-session undo driven by `svet-world`'s op log (`ADR-0007`).
**Pick up:** first dedicated sculpting-tools plan for `svet-editor` after [Plan 0164](../plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md).

## Full editor placing interface and asset browser (owner, 2026-11-18, 2026-12-11)

Remaining multi-round `svet-editor` (`egui`, `ADR-0115`) items after [Plan 0164](../plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md) and [Plans 0169](../plans/done/0169-editor-smoothness-rmb-focus-hud-and-inspector.md)–[0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md) (which take RMB edit/latch focus, live `.vox` import/asset browser & 3D ghost placement, and the `Profiler` dock tab): 3D viewport transform/snapping gizmos on already-placed entities/lights, clearance/operation preview, and symmetry/copy-as-prefab extraction from world regions.
**Pick up:** one focused two-day `svet-editor` plan per round after [Plan 0170](../plans/done/0170-live-vox-import-and-3d-ghost-placement.md), guided by owner interviews.

## Editor setting tooltips and illustrated user manual (owner, 2026-12-20)

Every setting, toggle, slider and action in `svet-editor`'s Inspector and top bar should show a concise hover tooltip explaining what it changes, its units/tradeoffs and any preconditions (sourced directly from `svet-inspect` / `toggles` metadata so tooltips never drift from the code), paired with an extensive `docs/editor.md` guide featuring screenshots, workflow walkthroughs and runnable examples (importing `.vox` assets, placing lights/entities/structures, worldgen contour/A-B overlays, and reading the `Profiler` tab).
**Pick up:** right after [Plans 0170](../plans/done/0170-live-vox-import-and-3d-ghost-placement.md)–[0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md) settle the core `svet-editor` UI.

## Unified editor and engine tool modes and exit UX (owner, 2026-12-20)

Placement and editing modes (entity placement, structure stamping, light placement, carve/dig, and camera flight) grew incrementally and need one coherent, intuitive tool state machine across both `svet-editor` and bare `flythrough`: an explicit active-tool indicator, one consistent unambiguous cancel/exit key inside the viewport, predictable transitions between tools and flight, and clean mode handoffs.
**Pick up:** dedicated `/architect` interview + focused editor-UX plan right after [Plans 0170](../plans/done/0170-live-vox-import-and-3d-ghost-placement.md)–[0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md).

## Heightmap import and greedy-meshed glTF and OBJ export in svet-assets (owner, 2026-12-19)

`svet-assets` imports `.vox`, `.rig`, `.materials` and `.voxtext` only (`backlog-archive.md` holds mesh-to-prefab voxelization), whereas peer tools (Avoyd, GVOX, `godot_voxel`) also ingest 16-bit heightfields and export carved structures as polygon meshes for DCC round-tripping. Add a deterministic 16-bit PNG/raw heightmap loader feeding `WorldSource` / `Curve` and an offline binary-greedy-meshed `.obj` / minimal `.gltf` exporter over any `Prefab` or `ChunkExtent`.
**Pick up:** when `svet-editor` or external art/trailer workflows need DCC mesh export or authored heightmap relief.

## Multiplayer replication patterns for `svet-net` M9 (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`server/world/replication/{motion,interest}.rs`, `held-server-updates.ts`, `lag_comp.rs`): quantized `Eq`-checked binary motion lane (matching `svet-entity` fixed-point + Q14 poses to suppress sub-precision chatter), hysteresis-banded enter/leave interest management, client-side `HeldServerUpdates` buffer for edits arriving before a streaming chunk lands, and game-agnostic tick-anchored lag compensation (`resolve_ray_at_tick` / `resolve_volume_at_tick`), all directly testable in `svet-dst`.
**Pick up:** when `svet-net` M9 QUIC / replication planning begins.

## ADR-0007 does not name Plan 0089's two wire messages (2026-12-01)

Plan 0089 added `Message::Boundary` and `Message::Start` to `svet-net`, which accepted `ADR-0007` does not mention. Record an Outcome or companion M9 wire ADR at the start of the `svet-net` M9 pass.

## Playable minimal starter game example with ECS and game HUD (owner, 2026-12-19)

`apps/` holds visual testbeds and `svet-editor`, while `docs/consumer-guide.md` shows single-crate snippets rather than one cohesive playable loop. Add a compact (`~500–800` LOC) standalone starter game template wiring `svet-world`, `svet-render`, `svet-sim`, `svet-audio` and `svet-runtime` with a lightweight external ECS (`hecs` or `bevy_ecs`), an `egui` HUD composited over `Presenter`, entity encounters, win/lose flow and save/restart.
**Pick up:** after `v0.99.0` and [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md), or alongside the first `crates.io` release.

## Browser WebGPU demo app and public documentation site (owner, 2026-12-19)

Promoted back from [`../backlog-archive.md`](../backlog-archive.md) ("A documentation site and project page / WebGPU demo"): a clickable browser URL converts far more GitHub and devlog visitors than native release archives or a local toolchain build. Keep `apps/flythrough` native-first (`AGENTS.md`), and ship a separate bounded-world WebGPU/Wasm showcase app beside a static `rustdoc` + project showcase page once domain and hosting exist.
**Pick up:** when public video devlogs and `crates.io` outreach start driving external traffic.

## Technical video devlog series and short-form showcase clips (owner, 2026-12-19)

Svet's internals (10 cm compute ray marcher, 1 km porous clipmap, WGSL FSR 2, deterministic integer edits + `svet-dst` shrinking, HRTF voxel acoustics and fixed-point rigid-body destruction) make strong 6–12 min technical YouTube devlogs and 15–30 s interactive clips. Use [Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md)'s deterministic `--take` captures, `scripts/record-clip.sh`, `scripts/record-screen.sh`, [Plan 0164](../plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md) overlays and `F9` step views for clean A/B comparisons and live destruction footage.

**X/Twitter promotion (owner, 2026-12-20):** Run the dedicated Svet engine account [`@svet_voxel`](https://x.com/svet_voxel) completely separate from the owner's personal profile, posted **manually** (no bot/API auto-posting). Pair a lightweight local helper (X-safe `H.264` `yuv420p` 15–30 s MP4 export + milestone draft copy from closed plans/`CHANGELOG.md`) with manual posting in first-person builder voice, native video in the root post, and GitHub/`svet-tester` links in a self-reply (warm up the fresh account in Rust/gamedev replies before major launches; optionally mirror the same MP4s to Bluesky).

**Background music beds for silent clips & showcase Take 2 (owner, 2026-12-21, updated 2026-12-22):** Curate additional CC0 / Public Domain ambient tracks or recorded Moog Matriarch / electronic piano takes in `~/Work/svet-media/audio/` (with `SOURCES.txt` for any third-party CC0 URLs/licenses) alongside a minimal slow-pad + simple triadic/sus chords + sparse felt-keys bed (replacing the busy polymodal synth suites). For `v0.100.0` showcase Take 2 (`~/Work/svet-showcase/2026-12-22/TOMORROW-TODO.md`): re-render `rig-walker-walk` and the castle far-plane takes after the `2026-12-22` joint-shadow, castle-foliage `SHADOW_ABSORB` and below-horizon `far_haze` fixes, swap in the slow pad/keys bed, and retake voiceover in `07 editor -> 08 performance` order. For future episodes, also trial live OBS free-flight commentary devlogs alongside offline `--take` clips.

**Animated "How a Svet Pixel Is Made" explainer & interactive blog visuals (owner, 2026-12-21):** After the short pass-wipe clip, produce (a) a 60–120 s technical explainer interleaving real engine pass wipes with programmatic Manim/Canvas animations of `64^3` `EMPTY_BIT` chunk skips, `8^3` brick bitmask traversal, `far raster` depth bounding, `L0..L3` 3D sun shadow escalation and `BakeThread` GI convergence, and (b) interactive scrubbable SVG/Canvas visuals for future engineering blog posts.

**Pick up:** right after [Plan 0157](../plans/done/0157-readme-redesign-and-post-polish-still-refresh.md) and [Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md) land, with follow-up episodes around Physics ([Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)) and Water ([Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md)).

## Mesh-to-prefab voxelizer (`glTF` / `OBJ` import) in `svet-assets` (owner, 2026-12-19)

Promoted back from [`../backlog-archive.md`](../backlog-archive.md) ("Sculptures: props voxelised from meshes"): `svet-assets` imports `.vox`, `.rig`, `.materials` and `.voxtext` only, forcing teams with existing 3D art to recreate assets from scratch. Add an offline deterministic mesh-to-`Prefab` voxelizer (`glTF`/`OBJ` via exterior flood fill or winding-number fill, colours quantized to the material palette; new dep requires an ADR).
**Pick up:** alongside DCC export (`Heightmap import and greedy-meshed glTF and OBJ export`) or when `svet-editor` asset import expands past `.vox`.

## Hot-reloaded client scripting with `svet-script-lua` (`mlua`) (owner, 2026-12-19)

`docs/roadmap.md` reserves `svet-script-lua` (`mlua`) for client-side scripts alongside deterministic Wasm server logic (`svet-script-wasm`), currently deferred until a consumer asks. Adding sandboxed, hot-reloaded Lua hooks for UI, camera, audio triggers and rapid prototyping removes the Rust recompile cycle for modders and designers.
**Pick up:** when a consumer game, starter template or modding story needs fast client-side iteration without Rust rebuilds.

## Headless and editor `place-physics` drop-and-settle placement (owner, 2026-12-22)

From the `2026-12-22` `Arakuma-Studio/JasperEngine` teardown (`jasperengine-editor place-physics`): let humans and AI agents spawn one or more `Prop`s / prefabs above uneven terrain or existing structures and advance `svet-physics` (`BodyWorld::step`, [ADR-0127](../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)) headlessly until all bodies enter island sleep (or hit a deterministic tick cap), writing their resting poses (or stamped voxels) straight into the scene/op-log — exposed identically as an `svet-editor` viewport/Inspector verb and a windowless `--inspect` / CLI command.
**Pick up:** next `svet-editor` placement or Physics 2 authoring pass after [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md).

## Opt-in engine-drawn HTML/CSS game UI crate (`svet-ui`, owner, 2026-12-22)

`egui` fits developer tooling (`svet-editor`), whereas shipping consumer games and AI-agent workflows benefit from declarative HTML + CSS menus, HUDs, inventories, transitions and localized typography without embedding an OS WebView or Chromium/CEF (which breaks headless lavapipe CI goldens, Wayland fullscreen compositing and cross-OS parity). Build an opt-in non-default workspace crate (`svet-ui`, paired with `Presenter`'s `wgpu::TextureView` overlay hook and `svet-script-lua` / Rust data bindings, requires a dependency ADR) rendering a fast Flexbox/Grid + CSS + shaped-text + SVG subset directly in `wgpu` (`< 0.2 ms` GPU) with headless lavapipe golden tests.
**Pick up:** alongside `svet-script-lua` or the playable starter-game template once `Presenter`'s game-HUD compositing hook lands.

## Editor UI layout, visual discipline and inspector ergonomics (owner, 2026-12-22)

Reference patterns gathered for `svet-editor` (`egui`, [ADR-0115](../adrs/0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md); append future UI examples here):
- **Visual hierarchy (Detis Engine shots, 2026-12-22):** neutral dark charcoal panels + 1 px hairlines, one cool accent (teal/cyan) for active states/links/selection and one warm accent (amber/orange) reserved for active viewport tools/dirty markers; **neutral dark `CollapsingHeader` bars** (not loud accent bars), **strict 2-column label-left / full-width-widget-right property grids** (prevents right-side label clipping), labeled hairline sub-dividers (`── Tone Mapping ──`), and thin R/G/B left-edge stripes on 3-channel XYZ/RGB drag boxes.
- **Panel separation:** split non-entity global authoring into bottom-left tabs (**`Engine Settings`** with `UI Scale (%)`, `Reset to Defaults`, audio bus dB sliders | **`World Settings`** for exposure/fog/wind/weather/color | **`Material Editor`** for palette rows with inline material preview chips), keep top-left **`World Inspector`** with `+ Add`, search filter, collapsible folders and orange `*` dirty indicators (plus `* Unsaved changes` in the menu bar), and reserve the right dock for **`Entity Inspector` | `Asset/Entity Browser`**.
- **Viewport frame & domain inspectors:** hug the viewport with a slim left vertical tool rail (Translate/Rotate/Scale, space, snap, grid, visibility — feeding `Unified editor and engine tool modes`) and a compact top viewport strip (icon toggles with orange active state, Play/Pause accent button, inline `Spectator Speed` drag value); rotated OBB selection wireframes + planar XY/XZ/YZ gizmo squares; domain inspectors for `svet-entity` clips (`Time` scrubber, `Speed`, `Loop`, `Attachment Sockets`), `svet-physics` bodies (`Debug Visualization` toggle) and emitters (`Active` counts, swatches); actionable `Log` toolbar (`Info`/`Warning`/`Error` filters, `Auto-scroll`, `Copy`, `Clear`) + sibling `Content Issues` tab alongside the headless `check` project doctor.
**Pick up:** paired with `Unified editor and engine tool modes and exit UX` and `Editor setting tooltips and illustrated user manual` for the next dedicated `svet-editor` UX polish plan (keep `svet-editor` protocol-driven via `svet-inspect` metadata).
