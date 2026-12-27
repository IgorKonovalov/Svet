# ADR-0140: Unified nine-slot creative belt, pointer-driven asset palette and pixel-card free-fly chrome

> **Status:** accepted
> **Date:** 2026-12-25
> **Related plan(s):** [Plan 0198](../plans/done/0198-unified-creative-belt-asset-palette-and-chrome.md); extends [ADR-0009](0009-testbed-hud-as-embedded-bitmap-font-overlay-pass.md), [ADR-0061](0061-the-apps-input-is-menu-first-a-minimal-fixed-key-set-one-overlay-menu-with-a-palette-from-one-key-table.md), [ADR-0075](0075-the-overlay-draws-image-tiles-in-its-cells-and-an-entitys-icon-is-a-still-made-once-on-the-cpu-through-the-entity-raycast.md), [ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md) and [ADR-0124](0124-editor-viewport-interaction-is-rmb-fly-with-uv-cropped-resize-and-embedded-hud-suppression.md)

## Context

Creative placement across `apps/flythrough` and `apps/editor` (`svet-editor`) grew across four separate plans and has become hard for a human to read or control:

- **Ambiguity between filling the belt and placing in the world:** in `flythrough`, the nine-slot belt is hidden during normal flight (`!belt.on`), digits `2, 3, 5, 7, 8, 9` do nothing while `1, 4, 6` trigger legacy point-light actions, and scrolling the wheel silently flips `belt.on = true` without a persistent mode indicator (the slot name row vanishes after `BANNER_MS = 3 s`). Opening the entity chooser (`` ` ``) or structure chooser (`Tab -> structures -> choose a structure`) keeps `Cursor::Grabbed`, draws the exact same yellow `+------+` belt frame as live world placement, and routes any Left-Click or `Enter` to `Run::choose`, which silently overwrites the active slot, closes the menu and enters world placement. Typing a search query disables `1..9` slot assignment and switches `Menu::rows` from assets to settings toggles.
- **Fragmented items and missing visual belt in `svet-editor`:** entities (`PageId::Entities`), `.vox` structures (`PageId::Structures`), wall lights (`Modes::light_place`) and rigid-body props (`KeyP`) live in four separate state machines instead of one unified palette and belt. Meanwhile, `svet-editor` replaced its bottom belt pill with a hidden text-only `draw_placement_bar` that shows no nine-slot hotbar, no 3D thumbnails, and no drag-and-drop from `Project` onto slots `1..9`.
- **Raw ASCII chrome and locked-cursor `Tab` wall in free-fly:** `svet_render::HudOverlay` ([ADR-0009](0009-testbed-hud-as-embedded-bitmap-font-overlay-pass.md), [ADR-0075](0075-the-overlay-draws-image-tiles-in-its-cells-and-an-entitys-icon-is-a-still-made-once-on-the-cpu-through-the-entity-raycast.md)) exposes only four primary text colors, one flat `0.7` black backdrop bit, a 32-tile cap and `+------+` / `|` ASCII borders, while `Tab` opens a full-screen `80x45` text sheet with no mouse cursor (`svet_app::Input` tracks no cursor position) and camera `MouseLook` still spinning behind the text.
- **Dependency and layering constraints (`AGENTS.md`):** nothing under `crates/` may name gameplay concepts, entities, structures, belts or menus, and `apps/flythrough` must remain in `default-members` without linking `egui` (`egui-wgpu` and `egui-winit` stay confined to `apps/editor` per [ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md) so `wgpu` bumps and pixel-exact lavapipe HUD goldens never couple to a UI crate).

```mermaid
stateDiagram-v2
    [*] --> FreeFlySculpt
    FreeFlySculpt: "Free-Fly / Sculpt (Cursor::Grabbed, Slate belt)"
    WorldPlacing: "World Placing (Cursor::Grabbed, Amber/Red belt + 3D ghost)"
    AssetPalette: "Asset Palette (Cursor::Free, Cyan drop-target belt)"
    SettingsDrawer: "Settings Drawer (Cursor::Free, left-docked controls)"

    FreeFlySculpt --> WorldPlacing: "1..9 / Wheel / MMB Eyedropper"
    WorldPlacing --> FreeFlySculpt: "Active digit / RMB / Esc (Holster)"
    FreeFlySculpt --> AssetPalette: "B / Backquote"
    WorldPlacing --> AssetPalette: "B / Backquote"
    AssetPalette --> AssetPalette: "Drag to slot 1..9 / Click slot / Hover + 1..9"
    AssetPalette --> WorldPlacing: "Double-click / [Place] / Enter"
    AssetPalette --> FreeFlySculpt: "Esc / B"
    FreeFlySculpt --> SettingsDrawer: "Tab"
    WorldPlacing --> SettingsDrawer: "Tab"
    SettingsDrawer --> FreeFlySculpt: "Tab / Esc"
```

## Decision

We adopt one unified nine-slot creative belt, an unmistakable two-mode visual and pointer contract (`FILLING BELT` with `Cursor::Free` vs `PLACING` with `Cursor::Grabbed`), and pixel-card free-fly chrome across `flythrough` and `svet-editor`, keeping `crates/` game-agnostic and `flythrough` free of UI-library dependencies:

1. **Game-agnostic pointer and pixel-card primitives in `svet-app` and `svet-render`:** `svet_app::Input` records window cursor coordinates (`cursor_pos: Option<[f32; 2]>`) from `WindowEvent::CursorMoved` / `CursorLeft` without feeding `mouse_delta` while `App::cursor()` returns `Cursor::Free`. `svet_render::HudOverlay` keeps its single `128 KiB` `u32` cell grid (`256 x 128`) and single fullscreen integer WGSL pass, repurposing unused cell-word bits for an 8-color semantic foreground palette (bits `8..12`), 4-bit card backdrop/tint styles (bits `12..16`), a `64`-tile `64x64` RGBA8 atlas (`1 MiB`, bits `18..24` index, `24..28` sub-cell), and a 4-bit crisp pixel-border mask (`BORDER_TOP | RIGHT | BOTTOM | LEFT` in bits `28..32`), plus one pixel-positioned `drag_tile` uniform so a dragged thumbnail tracks the mouse smoothly without cell snapping.
2. **Unified nine-slot belt, direct `1..9` muscle memory and `MMB` eyedropper:** a belt slot holds any `BeltItem` (`Entity`, `Structure`, `Light`, `Prop`). Outside `--headless`, `--tester` and `--take`, the nine-slot card belt remains anchored at the bottom center: **Slate** when holstered in `SCULPT` free-fly (`LMB` carve, `RMB` fill; `1..9` or `Wheel` equips and arms a slot), **Amber** (or **Red** when refused) with a non-expiring status and key-hint pill (`PLACING: <name> — LMB/E Place · RMB/Esc Holster · R Rotate`) while armed in the world, and **Cyan** with drop-target frames while the Asset Palette is open. Pressing the already-armed digit, `RMB` or `Esc` holsters back to `SCULPT`. Middle-clicking (`MMB`) an aimed entity, prop or stamped structure in the world picks it onto the belt and arms placement (quick click `< 180 ms` and `< 4 px` in `svet-editor` so hold-`MMB` camera pan stays intact).
3. **Pointer-driven Asset Palette (`B` / `` ` ``) and left-docked `Tab` Settings Drawer:** opening either unlocks the pointer (`Cursor::Free`) and pauses `MouseLook` and world edits. The Unified Asset Palette replaces separate `Entities` and `Structures` pages with category tabs (`All`, `Entities`, `Structures`, `Lights & Props`), asset-scoped search, and a 3D-icon card grid where single-clicking inspects a card, **dragging onto slot `1..9` (or clicking a slot / pressing `1..9` on hover) assigns the belt without closing**, and **`[Place]`, double-click or `Enter` closes the palette and enters `PLACING`**. `Tab` opens a left-docked two-column settings drawer over `TOGGLES` and `ACTIONS` with clickable category tabs, `[ON]`/`[OFF]` switches and draggable numeric bars while keeping the 3D scene visible on the right.
4. **Protocol-driven `svet-editor` parity:** `svet_runtime::inspect::Host` gains generic `belt` query/assign/select verbs and `InspectApp` exposes `64x64` RGBA8 tile bytes by id so `svet-editor` renders the same persistent nine-slot visual thumbnail belt, mode colors, contextual placement controls, and `Project`-to-slot `egui` drag-and-drop without naming game items.

## Consequences

### Positive
- Eliminates the central human confusion: **Cyan + free cursor + open Palette** always means *filling/organizing the belt*, **Amber + locked cursor + 3D ghost + non-expiring action pill** always means *placing into the world*, and **Slate + locked cursor** always means *free-fly / sculpt*.
- Restores universal sandbox muscle memory (`1..9` always maps spatially to belt slots `1..9`, drag-and-drop or hover+`1..9` binds slots in bulk without closing the browser, and `MMB` clones from the 3D scene in one click).
- Upgrades `flythrough`'s belt, asset browser and `Tab` settings from raw ASCII pipes and a full-screen locked-cursor text wall to clean pixel-bordered cards, switches and value bars with full mouse, keyboard and gamepad support — at `+0` external crate dependencies and bit-exact lavapipe goldens.
- Unifies `svet-editor` and bare `flythrough` around one placement state machine and visual hotbar model over `svet-inspect`.

### Negative
- Atlas storage in `HudOverlay` grows by `+512 KiB` (`512 KiB -> 1 MiB` for `MAX_TILES = 64`; `CELL_BYTES` stays `128 KiB`), well inside `docs/nfr.md` §3's `1.5 GB` VRAM line.
- Existing `gpu_hud_golden` PNG baselines (`belt.png`, `chooser.png`, `structures.png`) and ASCII-frame unit assertions (`+------+`, `|walker|`) must be replaced with tests and lavapipe-blessed goldens for the new pixel-card belt, unified palette and left-docked settings drawer.
- Reclaiming digits `1`, `4` and `6` for spatial belt slots `1..9` in all free-fly states moves bare `drop a light`, `remove the newest` and `fire a light` off top-row digits onto belt `Light` items, `Delete` / `Backspace`, and `Tab -> Lights` (preserving `--keys` single-source invariants).
- `apps/flythrough` owns a lightweight 2D cell-grid hit-test and drag state machine (~250–350 LOC) for `Cursor::Free` pointer clicks, drags and slider scrubs.

## Alternatives considered

### Alternative A: Link `egui` (`egui-wgpu` + `egui-winit`) directly into `apps/flythrough`

Render the nine-slot belt, drag-and-drop asset browser and `Tab` settings drawer with `egui` widgets in both `flythrough` and `svet-editor`. Rejected because it reverses [ADR-0009](0009-testbed-hud-as-embedded-bitmap-font-overlay-pass.md), [ADR-0061](0061-the-apps-input-is-menu-first-a-minimal-fixed-key-set-one-overlay-menu-with-a-palette-from-one-key-table.md) and [ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md): `flythrough` sits in `default-members` and drives `svet-tester` ([ADR-0054](0054-the-tester-build-is-a-launcher-that-runs-the-flythrough-per-scene.md)) and pixel-exact lavapipe HUD goldens. Pulling `egui-wgpu` and `egui-winit` into `flythrough` couples routine `wgpu` upgrades and `cargo test` to `egui`'s release train, replaces bit-exact integer overlay goldens with anti-aliased triangle meshes, and adds `egui` CPU/GPU pass overhead to the bare testbed.

### Alternative B: Radial wheel in `flythrough` (`Cursor::Grabbed` always), drag-and-drop only in `svet-editor`

Keep `flythrough` strictly cursor-locked (`Cursor::Grabbed`) by replacing the chooser with an 8-wedge mouse-flick radial menu and keyboard-only `1..9` binding, while restricting pointer drag-and-drop and visual cards to `svet-editor`. Rejected because a radial ring scales poorly once entities, `.vox` structures, runtime imports, lights and physics props exceed 8 entries, cannot support type-to-search or visual drag-to-belt organization in free-fly mode, and leaves `flythrough`'s `Tab` settings overlay as a full-screen keyboard-only text sheet with the camera rotating behind it.

## Outcome

_(Appended at acceptance if implementation falsifies something above.)_
