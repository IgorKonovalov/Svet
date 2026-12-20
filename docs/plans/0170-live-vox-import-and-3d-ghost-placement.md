# 0170: Live vox import and 3D ghost placement

> **Status:** approved, 2026-12-19
> **Created:** 2026-12-19
> **Milestone:** M6/M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0125, ADR-0124, ADR-0065, ADR-0066, ADR-0106, ADR-0115
> **Runs:** Tools lane, after Plan 0169

## TL;DR

Import any MagicaVoxel `.vox` model directly inside a running `svet-editor` session—via `File -> Import .vox...` (`egui` file browser with `.vox` preview), OS drag-and-drop onto the window, or `import\t<path>`—with zero world reload: append new `.vox` palette and `MATL` glass/emission rows live into an append-only `MAX_MATERIALS = 4096` slab (`256 KiB` pre-sized GPU buffer), add the asset and its rendered voxel icon to the Project/Assets panel (with optional copy to `assets/structures/`), and place it immediately in the 3D viewport via a live ghost preview either as stamped world voxels (`Op::Stamp`) or as a rigid `svet-entity` prop ([ADR-0125](../adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md)).

## Context & decision

Today, double-clicking a `.vox` in `svet-editor` fires `open\t<path>`, tearing down and restarting the entire world because `World`'s `MaterialTable` and `GpuWorld`'s material buffer are frozen at startup (`setup::world_table`), and there is no way to browse or drop external `.vox` files into a live scene. Per [ADR-0125](../adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md), `WorldWriter` and `GpuWorld` gain append-only runtime material rows up to `MAX_MATERIALS = 4096` (`256 KiB` VRAM), and `svet-editor` drives live zero-reload `.vox` import and 3D ghost placement (World Stamp or Entity Prop) over one `import` protocol verb with zero external dialog dependencies.

## Implementation phases

### Phase 1: Append-only runtime `MaterialTable` in `svet-world` and `256 KiB` slab in `svet-render`
- **Owner skill:** dev
- **What:** Allow `WorldWriter::append_materials` to append new `Material` rows up to `MAX_MATERIALS = 4096` behind append-safe concurrent reader access without mutating existing `MaterialId`s, persist appended rows in save logs for deterministic replay, and pre-allocate `GpuWorld`'s material buffer to `4096` rows (`256 KiB`) with incremental upload on `sync`.
- **Files touched:** `crates/svet-world/src/material.rs`, `crates/svet-world/src/store.rs`, `crates/svet-world/src/writer.rs`, `crates/svet-world/src/log/`, `crates/svet-world/tests/edits.rs`, `crates/svet-render/src/gpu_world/mod.rs`, `crates/svet-render/src/gpu_world/stage.rs`, `crates/svet-render/tests/gpu_mirror.rs`
- **Done when:** In `crates/svet-world/tests/edits.rs` (`< 2 s`), appending 12 palette rows via `WorldWriter::append_materials` assigns sequential `MaterialId`s, refuses rows past `MAX_MATERIALS` without partial mutation, and round-trips bit-identically through save/replay; in `gpu_mirror` (`< 8 s` on lavapipe; RTX per-phase), a prefab stamped with newly appended emissive and glass rows renders its exact albedo/emission after `GpuWorld::sync` with zero bind-group reallocation.

### Phase 2: `import` verb, live structure/entity-prop registration and 3D ghost placement
- **Owner skill:** dev
- **What:** Add `import\t<path>[\tcopy]` to `svet-inspect` and `flythrough`: parse the `.vox` with `svet-assets`, deduplicate or append its `PaletteRows` live via `WorldWriter`, register it in the live asset library (optionally copying into `assets/structures/<name>/<name>.vox`), render its icon, render 3D entity/structure placement ghosts semi-transparently (and add a live 3D surface marker/preview for light placement on walls), and support placing the 3D ghost on Left-Click either as `Op::Stamp` world voxels or as a placed `svet-entity` prop.
- **Files touched:** `apps/flythrough/src/structures/library.rs`, `apps/flythrough/src/structures/mod.rs`, `apps/flythrough/src/run/placement.rs`, `apps/flythrough/src/inspect/files.rs`, `apps/flythrough/src/inspect/verbs.rs`, `apps/flythrough/src/inspect/tests.rs`
- **Done when:** In `apps/flythrough/src/inspect/tests.rs` (`< 2 s`), sending `import\t<fixture.vox>` on a live `Run` keeps `run.frame > 0` (zero world teardown/restart), appends the `.vox`'s new palette rows, selects its 3D ghost, stamps exact voxel counts into the world in Stamp mode (`Op::Stamp`), and spawns a ray-pickable `EntityId` in Prop mode (`< 2 s`).

### Phase 3: In-editor `.vox` file browser, OS drag-and-drop and viewport placement bar
- **Owner skill:** dev
- **What:** Build the zero-dependency `egui` `File -> Import .vox...` modal (directory navigation, `.vox` search filter, dimensions/placements/palette preview, "Copy to project `assets/structures/`" checkbox), handle `WindowEvent::DroppedFile` / `HoveredFile` drop-zone overlay, fix Project-tab `.vox` clicks to import/select rather than restart the world, expose Stamp-vs-Prop, Rotate (`90 deg`), Scale (`1..=4`), Snap and Clear-box controls in the `egui` placement bar, and fold the Plan `0169` Phase 5 placement UX tweaks: remove the floating bottom `belt next | belt before` viewport pill (and Inspector `belt next`/`before` rows) when embedded, turn clip selection into a `ComboBox` dropdown, add a `None` / exit-placement choice in entity & structure pickers, and auto-exit active placement mode when switching Inspector tabs (e.g. `entities` -> `lights`).
- **Files touched:** `crates/svet-app/src/shell.rs`, `apps/editor/src/app.rs`, `apps/editor/src/chrome.rs`, `apps/editor/src/ui/import.rs`, `apps/editor/src/ui/bottom.rs`, `apps/editor/tests/cpu/panel.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/flythrough.md`, `docs/nfr.md`, `docs/plans/logs/0170.md`
- **Done when:** In `apps/editor/tests/cpu/panel.rs` (`< 2 s`), dropping a `.vox` path via `WindowEvent::DroppedFile` and confirming the `Import .vox` modal both emit `import\t<path>` and activate the placement bar; in `gpu_editor` (`< 25 s` on lavapipe, `#[ignore = "soak"]`; RTX per-phase), importing a multi-color `.vox` and Left-Clicking in the viewport stamps the model and renders its new palette colors in `scene_texture` without resetting the scene.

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

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Append-only runtime `MaterialTable` in `svet-world` and `256 KiB` slab in `svet-render` | dev | not started |
| 2: `import` verb, live structure/entity-prop registration and 3D ghost placement | dev | not started |
| 3: In-editor `.vox` file browser, OS drag-and-drop and viewport placement bar | dev | not started |
| 4: Owner window on live `.vox` import and placement | human | not started |

### Notes

- Owner visual reference (2026-12-20): *Building a ray-traced voxel engine from scratch | Devlog 1* (`https://www.youtube.com/watch?v=O-r5DVO7_iE`, especially around `01:50`) — reference for live light placement preview on walls and overall placing/removing UX.

### Close triggers

- **Public API changed:** `svet_world::{MAX_MATERIALS, WorldWriter::append_materials}`, `svet_render::GpuWorld` appendable material upload
- **Budget readings:** `docs/nfr.md` §3 `GpuWorld` material buffer (`256 KiB`), §4 live `.vox` import + stamp latency reading on RTX 3080
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 4

## Followups
