# 0170: Live vox import and 3D ghost placement

> **Status:** done, 2026-12-20 (PASS)
> **Created:** 2026-12-19
> **Milestone:** M6/M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0125, ADR-0124, ADR-0065, ADR-0066, ADR-0106, ADR-0115
> **Runs:** Tools lane, after Plan 0169

## TL;DR

Import any MagicaVoxel `.vox` model directly inside a running `svet-editor` session—via `File -> Import .vox...` (`egui` file browser with `.vox` preview), OS drag-and-drop onto the window, or `import\t<path>`—with zero world reload: append new `.vox` palette and `MATL` glass/emission rows live into an append-only `MAX_MATERIALS = 4096` slab (`256 KiB` pre-sized GPU buffer), add the asset and its rendered voxel icon to the Project/Assets panel (with optional copy to `assets/structures/`), and place it immediately in the 3D viewport via a live ghost preview either as stamped world voxels (`Op::Stamp`) or as a rigid `svet-entity` prop ([ADR-0125](../../adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md)).

## Context & decision

Today, double-clicking a `.vox` in `svet-editor` fires `open\t<path>`, tearing down and restarting the entire world because `World`'s `MaterialTable` and `GpuWorld`'s material buffer are frozen at startup (`setup::world_table`), and there is no way to browse or drop external `.vox` files into a live scene. Per [ADR-0125](../../adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md), `WorldWriter` and `GpuWorld` gain append-only runtime material rows up to `MAX_MATERIALS = 4096` (`256 KiB` VRAM), and `svet-editor` drives live zero-reload `.vox` import and 3D ghost placement (World Stamp or Entity Prop) over one `import` protocol verb with zero external dialog dependencies.

## Implementation phases

### Phase 1: Append-only runtime `MaterialTable` in `svet-world` and `256 KiB` slab in `svet-render`
- **Owner skill:** dev
- **What:** Allow `WorldWriter::append_materials` to append new `Material` rows up to `MAX_MATERIALS = 4096` behind append-safe concurrent reader access without mutating existing `MaterialId`s, persist appended rows in save logs for deterministic replay, and pre-allocate `GpuWorld`'s material buffer to `4096` rows (`256 KiB`) with incremental upload on `sync`.
- **Files touched:** `crates/svet-world/src/material.rs`, `crates/svet-world/src/store.rs`, `crates/svet-world/src/writer.rs`, `crates/svet-world/src/log/`, `crates/svet-world/tests/edits.rs`, `crates/svet-render/src/gpu_world/mod.rs`, `crates/svet-render/src/gpu_world/stage.rs`, `crates/svet-render/tests/gpu_mirror.rs`
- **Done when:** In `crates/svet-world/tests/edits.rs` (`< 2 s`), appending 12 palette rows via `WorldWriter::append_materials` assigns sequential `MaterialId`s, refuses rows past `MAX_MATERIALS` without partial mutation, and round-trips bit-identically through save/replay; in `gpu_mirror` (`< 8 s` on lavapipe; RTX per-phase), a prefab stamped with newly appended emissive and glass rows renders its exact albedo/emission after `GpuWorld::sync` with zero bind-group reallocation.

### Phase 2: `import` verb, live structure/entity-prop registration and 3D ghost placement
- **Owner skill:** dev
- **What:** Add `import\t<path>[\tcopy]` to parse `.vox` files, append new `PaletteRows` live via `WorldWriter`, register the asset with its rendered icon, show semi-transparent wireframe 3D ghosts (and wall placement previews for analytic lights and voxel lamps, plus red carve silhouettes), and place on LMB as `Op::Stamp` or a `svet-entity` prop.
- **Files touched:** `apps/flythrough/src/structures/library.rs`, `apps/flythrough/src/structures/mod.rs`, `apps/flythrough/src/run/placement.rs`, `apps/flythrough/src/inspect/files.rs`, `apps/flythrough/src/inspect/verbs.rs`, `apps/flythrough/src/inspect/tests.rs`
- **Done when:** In `apps/flythrough/src/inspect/tests.rs` (`< 2 s`), sending `import\t<fixture.vox>` on a live `Run` keeps `run.frame > 0` (zero world teardown/restart), appends the `.vox`'s new palette rows, selects its 3D ghost, stamps exact voxel counts into the world in Stamp mode (`Op::Stamp`), and spawns a ray-pickable `EntityId` in Prop mode (`< 2 s`).

### Phase 3: In-editor `.vox` file browser, OS drag-and-drop and viewport placement bar
- **Owner skill:** dev
- **What:** Add the `egui` `File -> Import .vox...` modal, `DroppedFile` overlay, non-restarting Project `.vox` clicks, and placement bar (Stamp/Prop, Rotate, Scale, Snap, Clear-box, light-type picker). Fold Plan `0169` Phase 5 UX tweaks: drop embedded bottom/Inspector `belt next`/`before`, add clip `ComboBox`, `None` exit-placement choice, and auto-exit placement on Inspector tab switches.
- **Files touched:** `crates/svet-app/src/shell.rs`, `apps/editor/src/app.rs`, `apps/editor/src/chrome.rs`, `apps/editor/src/ui/import.rs`, `apps/editor/src/ui/bottom.rs`, `apps/editor/tests/cpu/panel.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/flythrough.md`, `docs/nfr.md`, `docs/plans/logs/0170.md`
- **Done when:** In `apps/editor/tests/cpu/panel.rs` (`< 2 s`), dropping a `.vox` path via `WindowEvent::DroppedFile` and confirming the `Import .vox` modal both emit `import\t<path>` and activate the placement bar; in `gpu_editor` (`< 25 s` on lavapipe, `#[ignore = "soak"]`; RTX per-phase), importing a multi-color `.vox` and Left-Clicking in the viewport stamps the model and renders its new palette colors in `scene_texture` without resetting the scene.

### Phase 3b: Finer translucent wireframe bounding-box edges
- **Owner skill:** dev
- **What:** Thin the 3D placement wireframe bounding-box edge thickness in `crates/svet-render/src/shaders/entity.wgsl` (and/or `hit.wgsl`) so placement boxes read as crisp, delicate hairline edges across both `svet-editor` and bare `flythrough` without obscuring the semi-transparent ghost or wall behind them.
- **Files touched:** `crates/svet-render/src/shaders/entity.wgsl`, `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/tests/gpu_mirror.rs`, `docs/plans/logs/0170.md`
- **Done when:** Wireframe bounding-box edge width is tightened cleanly (e.g., ~`1/3`–`1/4` of Phase 2's thickness or crisp pixel-scale edge thickness that stays visible at both near and mid distances); `gpu_mirror`, `gpu_editor`, `test-changed --profile quick`, `clippy`, `fmt`, and `ci-cheap.mjs` (`22/22`) pass on lavapipe and RTX.

### Phase 4: Owner window on live `.vox` import and placement
- **Owner skill:** human
- **What:** Launch `svet-editor --source ruins` on Linux, import external `.vox` models via both `File -> Import .vox...` and OS drag-and-drop from a file manager, test Rotate/Scale/Clear-box and Stamp-vs-Entity-Prop placement with Left-Click while flying with RMB.
- **Files touched:** `docs/plans/logs/0170.md`
- **Done when:** The owner imports external `.vox` models live without reload and approves both World Stamp and Entity Prop placement workflows.

## Data shapes

```rust
// illustrative: crates/svet-world/src/material.rs & apps/editor/src/ui/import.rs
pub const MAX_MATERIALS: usize = 4096;

pub enum PlaceAs {
    WorldStamp { clear_box: bool, scale: u32, quarters: u8 },
    EntityProp { quarters: u8 },
}
```

## Budgets

- **`docs/nfr.md` §3 Memory (`+256 KiB` fixed GPU material buffer):** `4096 × 64 B = 262,144 B` reserved once in `GpuWorld`, `< 0.02 %` of the 1.5 GB frame/misc VRAM budget; logged in `docs/nfr/03-memory.md`.
- **`docs/nfr.md` §4 Edits & §6 Determinism:** Appended runtime materials + `Op::Stamp` log save/replay verified bit-identical across runs in `crates/svet-world/tests/edits.rs`.

## Risks & open questions

- **Large `.vox` scenes (`> MAX_PARTS` or `> MAX_EDGE` per part) in Entity Prop mode:** Multi-model `.vox` scenes exceeding `svet-entity` single-entity bounds fall back cleanly to `coarse_model` or report why Entity Prop mode requires World Stamp mode (`structures::scene_model` already checks `MAX_PARTS` and `MAX_EDGE`).
- **Emissive `.vox` stamps and live bake queue:** When newly appended material rows carry `emission != [0.0; 3]`, `GpuWorld::sync` updates `mats` emission flags before processing chunk diffs so the stamped chunk immediately enters `BakeQueue` as an emitter.

## What this plan does NOT do

- Does not edit individual voxels inside an imported `.vox` asset or write `.vox` files back to disk from the viewport (sculpting brushes and copy-as-prefab stay in `docs/backlog/later-apps.md`).

## What this removes

- Removes the world-destroying `open\t<path>` `--vox` restart behavior when clicking `.vox` structures in `svet-editor`'s `Project` tab (`--vox` CLI startup flag and `.rig` viewer switches remain).

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-20 | orchestrator (owner) | 2 / 3 | Folded 5 placement UX tweaks from Plan `0169` Phase 5 (`owner-stills/plan-0169/0169-p5-bottom-belt-pill.png`): drop floating bottom & Inspector `belt next`/`before`, clip `ComboBox`, `None` exit-placement + auto-exit on Inspector tab switch, semi-transparent 3D placement ghosts, and live 3D wall placement preview for lights. |
| 2026-12-20 | orchestrator (owner) | 3b / 4 | Recorded Phase 4 owner approval of Plan `0170` (`live/session0170.log`); added Phase 3b to thin wireframe bounding-box edges and filed unified tool/mode exit UX in `docs/backlog/later-apps.md`. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Append-only runtime `MaterialTable` in `svet-world` and `256 KiB` slab in `svet-render` | dev | done |
| 2: `import` verb, live structure/entity-prop registration and 3D ghost placement | dev | done |
| 3: In-editor `.vox` file browser, OS drag-and-drop and viewport placement bar | dev | done |
| 3b: Finer translucent wireframe bounding-box edges | dev | done |
| 4: Owner window on live `.vox` import and placement | human | done |

### Notes

- Owner visual reference (2026-12-20): *Building a ray-traced voxel engine from scratch | Devlog 1* (`https://www.youtube.com/watch?v=O-r5DVO7_iE`, especially around `01:50`) — reference for live light placement preview on walls and overall placing/removing UX.
- Owner placement UX decisions (2026-12-20):
  1. Light placement offers **both** light types — pick **Analytic point light** (editable/selectable in Scene Hierarchy) or **Emissive voxel lamp** (stamped world voxels entering `bake::Store`) first, then aim and place on any wall/surface.
  2. Preview visual language: **translucent wireframe bounding box + semi-transparent ghost** for placing lights, entities and structures, and a **semi-transparent red silhouette** for carving/removing voxels — implemented in the shared `flythrough`/`svet-render` path so bare `flythrough` windows get the exact same previews as `svet-editor`.
- Phase 1 deviations: `crates/svet-world/src/log.rs` is a single module (not `log/`), `crates/svet-world/tests/cpu/edits.rs` holds the edit tests, `World::materials()` returns `RwLockReadGuard<'_, MaterialTable>` (updating `&world.materials()` callers and `docs/consumer-guide.md`), `LogFile` bumped to format `4` (`materials: Vec<Material>`), and `gpu_look.rs` / `gpu_level_mirror.rs` material-buffer size assertions updated to `MAX_MATERIALS * 64` (`256 KiB`).
- Phase 2 deviations: shared semi-transparent 3D ghost + wireframe + red carve silhouette rendering was implemented in `svet-render` (`EntityMirror::set_ghosts`, `entity.wgsl`, `hit.wgsl`) and `flythrough` so bare `flythrough` and `svet-editor` share identical visuals (per 2026-12-20 owner clarification); `Server::append_materials` added to `svet-net` and `EntitySet::bounds` to `svet-entity`; `structures::missing_rows` filters to palette indices actually referenced by `.vox` voxels so imports do not consume unused palette slots.
- Phase 3 deviations: `svet-app/src/shell.rs` already forwards `HoveredFile`/`HoveredFileCancelled`/`DroppedFile` to `App::window_event` and wakes idle throttling, so no shell edit was needed; `Roles::placement` was added in `svet-runtime` and populated in `flythrough::inspect::roles::ROLES` so `svet-editor` renders the contextual placement bar and tab-switch auto-exit without naming any flythrough entries (`source::the_editors_source_names_no_entry`); new Plan 0170 editor CPU tests live in `apps/editor/tests/cpu/placement.rs` so `panel.rs` stays under the 2,000-line file-size cap; `HoveredFileCancelled` (`winit::event::WindowEvent`) was added to `scripts/spelling-allow.txt`.
- Close-review fix pass: fixed 4 findings (`entity.wgsl` `WIRE_CORNER_MAX = 32` + per-arm hairline sizing & tied-axis corner detection with `gpu_mirror` 8-corner `[80, 80, 80]` hairline test; `placement.rs` case-insensitive `.vox` check + canonical-path self-copy guard with unit test; `material.rs` `TRANSLUCENT` append-only doc comment).

### Close triggers

- **Public API changed:** `svet_world::{MAX_MATERIALS, WorldWriter::append_materials}`, `svet_render::GpuWorld` appendable material upload
- **Budget readings:** `docs/nfr.md` §3 `GpuWorld` material buffer (`256 KiB`), §4 live `.vox` import + stamp latency reading on RTX 3080
- **Tip check:** exit 0 at `a94812f7` / `64f1b37d` (full workspace gate `2241/2241`, `svet-editor` gate `35/35`, `--sole` `7/7`, `gpu_mirror` `4/4` + `gpu_shader_portability` `2/2` on RTX & llvmpipe, `gpu_editor` soak `2/2` on RTX & llvmpipe, `svet-world` + `flythrough` lib `529/529`, `--no-default-features`, doctests, `clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `cargo deny check`, `ci-cheap.mjs` `22/22`)
- **Outstanding `human` phases:** none (Phase 4 approved 2026-12-20 with Phase 3b wireframe thinning tweak and unified modes UX filed in `docs/backlog/later-apps.md`)

## Followups

- Unified tool/placement mode state machine and unambiguous in-viewport exit UX across `svet-editor` and bare `flythrough` filed in `docs/backlog/later-apps.md` (`Unified editor and engine tool modes and exit UX`, owner 2026-12-20).
