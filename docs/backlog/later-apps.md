# Backlog: Later apps

Authoring, full editor tools, project site and video showcase entries from [`../backlog.md`](../backlog.md). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Layered integer-SDF and noise brushes with surface-paint mode (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`docs/editor.md`, `shaders/terrain/world_edit.fragmentshader`, `src/engine/world.cpp` `InitOctreeNode`): composable pure-integer CSG primitives (hollow, rounded, torus, cylinder) + integer-noise masks with a separate surface-only `replace-material` mode (paint moss, scorch or ore onto existing voxels without changing geometry), attached by AABB to streaming chunks so large authored edits apply lazily without forcing non-resident chunks to load.
**Pick up:** with the hand-building editor tools and ADR-0072 text authoring.

## Multiplayer replication patterns for `svet-net` M9 (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`server/world/replication/{motion,interest}.rs`, `held-server-updates.ts`, `lag_comp.rs`): quantized `Eq`-checked binary motion lane (aligning with `svet-entity` fixed-point + Q14 poses to suppress sub-precision chatter), hysteresis-banded enter/leave interest management, client-side `HeldServerUpdates` buffer for edits arriving before a streaming chunk lands, and game-agnostic tick-anchored lag compensation (`resolve_ray_at_tick` / `resolve_volume_at_tick`).
**Pick up:** when `svet-net` M9 multiplayer work starts (testable directly in `svet-dst`).

## ADR-0007 does not name Plan 0089's two wire messages

Owed from the 2026-12-01 review (m5): Plan 0089 added `Message::Boundary` and `Message::Start`;
ADR-0007 (accepted) does not list them. **What it takes:** a short new ADR, or a dated Outcome if
they falsify something it recorded; architect work. **Pick up:** the next architect pass on
`svet-net`.

## The in-window menu's future beside the inspector (owner, 2026-12-01)

Plan 0118 keeps ADR-0061's menu whole and adds the inspector. "If we add a separate app on top of
engine - menu should be there." After 0118's window, a plan decides which pages stay in the game
window and which live only in the inspector (a superseding ADR for part of ADR-0061). **Owner,
2026-12-02 (a):** the menu stays ADR-0009's grid; the polished look (a proportional font, framed
panels, a pointer; The Far Lands' panels) goes into the inspector and the editor app.
**2026-12-11:** Plan 0118 is abandoned for Plan 0138's one editor window; the bare fly-through
keeps the menu through that plan and the owner answers at its Phase 5 window whether it goes
(a removal is a small plan of its own with a superseding ADR for part of ADR-0061). **Pick
up:** after Plan 0138's window.

## Designer authoring: level and logic text, a separate compiler, an editor over the text

Parked 2026-11-17 (owner: "letting non programmer build levels and game logic", "a layered
architecture and keep the text", "a future idea after everything that we have will be polished").
ADR-0072 (proposed) records the frame: five layers, text the truth at each, a compiler in `tools/`
that emits a logic component and baked level data, an optional editor over the same text, the
human and the agent workflow first class; six owner questions, question 6 answered (every new text
format is a layer-4 file: line-based, hand-parsed, diffable; new fly-through scenes stay Rust until
the stack exists). **Waits on** destruction, physics and water (the dynamics entry, M8, M10's
liquids). Pick up with a spike plan as the ADR's "What a first plan would be" describes.

## A proper editor interface, like Unity's or Godot's, with the placing interface (owner, 2026-11-18, 2026-11-29)

"This is really needed" (after iolite's editor). Its own app under `apps/`, ADR-0072's layer 5: a
view over the layer-4 text files, never a format of its own. Panels (a scene tree, an inspector
generated from the type, an asset browser, a palette, a console of edit results), a viewport
with gizmos, snapping and a preview of what an operation clears, voxel tools (brushes, symmetry,
selection, copy as prefab, scatter and erode), undo by the op log, play mode. The placing
interface from a survey of best practices (Unity, Godot, Unreal, Minecraft, Teardown, Valheim,
Satisfactory, MagicaVoxel). **Open:** the toolkit, and whether it moves ahead of ADR-0072's
spike. **2026-12-11:** the toolkit is egui (ADR-0115) and Plan 0138's editor is the first step. Long form in the archive.

## Building by hand: a belt of materials, a ghost preview, brushes, undo (Archreon, 2026-12-01)

The owner liked the video's interface: a belt of material slots, dig and place with the picked
material, a ghost preview of the brush, brushes (sphere, cube, cylinder, slab; line, wall,
floor, smooth, flatten), undo per player. A fly-through feature (no gameplay in `crates/`):
place as a fill op, the brush preview drawn by `svet-render`, undo from the op log (ADR-0007).
The edit algebra it would grow into is archived. **Pick up:** a testbed plan when the owner asks;
it is the editor's first tool.

## The project site: a page first, the WebGPU demo after (owner, 2026-10-16, 2026-12-03)

The web demo is its own app under `apps/`; the native paths never change or lose performance
for it (2026-10-16). Its four conditions read as met on 2026-12-03. Proposed order: a static
project page (the README's images, the showcase videos, docs, the tester downloads), then the
WebGPU demo as its own plan starting with an interview (the bake thread under wasm, streaming and
files in a browser). **Pick-up condition:** the owner has a domain and hosting set up. It runs as
a lane beside the queue.

## Showcase videos like the ones that inspired us (owner, 2026-12-02)

"After that we can start create videos like the ones we get an inspiration from." Camera paths
per shot (`--path` files), headless renders at a fixed step encoded by `scripts/record-clip.sh`
(the same seed and path give the same video), `record-screen.sh` only for hand-driven shots;
2 to 4 minute devlogs, one subject each. **When:** after Plan 0115's look, the trees, bloom and
the README's re-shoot land (the first three have); depth of field and motion blur (Next up) are
polish, not a prerequisite. 2026-12-06, the owner after Plan 0033's window: "ready for video
soon". The gates left: 0033 brief 11e-2 (arm A, the owner's pick, as the default) and brief 11f (no seam
between the full and coarse radius), brief 4a (the far field follows the
camera, no voids past 100 m), fast flight at 30 m/s with no pop-in (0135 closed partial; read again with the far field), the README's re-shoot.
First subject: the canyon and the low-sun hills to the horizon.
