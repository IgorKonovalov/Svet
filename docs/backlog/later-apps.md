# Backlog: Later apps

Editor sculpting tools and `svet-net` M9 multiplayer entries from [`../backlog.md`](../backlog.md). Unscheduled text-compiler (`ADR-0072`) and public website / WebGPU demo entries live in [`../backlog-archive.md`](../backlog-archive.md); showcase videos are taken by [Plan 0146](../plans/0146-a-video-showcase-offline-path-takes.md).

## Layered integer-SDF and noise brushes with surface-paint mode (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`docs/editor.md`, `shaders/terrain/world_edit.fragmentshader`, `src/engine/world.cpp` `InitOctreeNode`): composable pure-integer CSG primitives (hollow, rounded, torus, cylinder) + integer-noise masks with a surface-only `replace-material` mode (paint moss, scorch or ore onto existing surfaces without altering geometry), attached by AABB to streaming chunks so large authored edits apply lazily without forcing non-resident chunks to load.
**Pick up:** with the hand-building editor tools below.

## Building by hand: material belt, ghost brush preview, brushes and undo (Archreon, 2026-12-01)

Interactive voxel authoring tools for `svet-editor` / `flythrough` (zero gameplay in `crates/`): a material-slot belt, additive/subtractive/paint brushes (sphere, box, cylinder, slab, line, wall, flatten), a depth-tested ghost preview rendered by `svet-render`, and per-session undo driven by `svet-world`'s op log (`ADR-0007`).
**Pick up:** first dedicated sculpting-tools plan for `svet-editor` after [Plan 0164](../plans/0164-editor-idle-throttle-and-worldgen-overlays.md).

## Full editor placing interface and asset browser (owner, 2026-11-18, 2026-12-11)

Remaining multi-round `svet-editor` (`egui`, `ADR-0115`) items after [Plan 0164](../plans/0164-editor-idle-throttle-and-worldgen-overlays.md) and [Plans 0169](../plans/0169-editor-smoothness-rmb-focus-hud-and-inspector.md)–[0171](../plans/0171-in-editor-performance-profiler-tab-and-tracy-support.md) (which take RMB edit/latch focus, live `.vox` import/asset browser & 3D ghost placement, and the `Profiler` dock tab): 3D viewport transform/snapping gizmos on already-placed entities/lights, clearance/operation preview, and symmetry/copy-as-prefab extraction from world regions.
**Pick up:** one focused two-day `svet-editor` plan per round after [Plan 0170](../plans/0170-live-vox-import-and-3d-ghost-placement.md), guided by owner interviews.

## Heightmap import and greedy-meshed glTF and OBJ export in svet-assets (owner, 2026-12-19)

`svet-assets` imports `.vox`, `.rig`, `.materials` and `.voxtext` only (`backlog-archive.md` holds mesh-to-prefab voxelization), whereas peer tools (Avoyd, GVOX, `godot_voxel`) also ingest 16-bit heightfields and export carved structures as polygon meshes for DCC round-tripping. Add a deterministic 16-bit PNG/raw heightmap loader feeding `WorldSource` / `Curve` and an offline binary-greedy-meshed `.obj` / minimal `.gltf` exporter over any `Prefab` or `ChunkExtent`.
**Pick up:** when `svet-editor` or external art/trailer workflows need DCC mesh export or authored heightmap relief.

## Multiplayer replication patterns for `svet-net` M9 (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`server/world/replication/{motion,interest}.rs`, `held-server-updates.ts`, `lag_comp.rs`): quantized `Eq`-checked binary motion lane (matching `svet-entity` fixed-point + Q14 poses to suppress sub-precision chatter), hysteresis-banded enter/leave interest management, client-side `HeldServerUpdates` buffer for edits arriving before a streaming chunk lands, and game-agnostic tick-anchored lag compensation (`resolve_ray_at_tick` / `resolve_volume_at_tick`), all directly testable in `svet-dst`.
**Pick up:** when `svet-net` M9 QUIC / replication planning begins.

## ADR-0007 does not name Plan 0089's two wire messages (2026-12-01)

Plan 0089 added `Message::Boundary` and `Message::Start` to `svet-net`, which accepted `ADR-0007` does not mention. Record an Outcome or companion M9 wire ADR at the start of the `svet-net` M9 pass.
