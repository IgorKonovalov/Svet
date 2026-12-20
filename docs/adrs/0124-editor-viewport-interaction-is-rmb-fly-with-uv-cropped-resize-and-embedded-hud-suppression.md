# ADR-0124: Editor viewport interaction is RMB-fly with a free pointer, UV-cropped resize and embedded HUD suppression

> **Status:** accepted, 2026-12-20
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0169](../plans/done/0169-editor-smoothness-rmb-focus-hud-and-inspector.md). Refines [ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md) and [ADR-0009](0009-testbed-hud-as-embedded-bitmap-font-overlay-pass.md).

## Context

Under ADR-0115 (Plan 0138), `svet-editor` shipped a binary modal viewport (`chrome.view: bool`) where any Left-Click inside the 3D scene locks and hides the pointer for FPS mouselook (`Tab` or `Esc` releases it), while `ShellConfig::lock_cursor` locks the pointer at window creation even before the first `egui` frame runs. Simultaneously, dragging any side or dock splitter calls `fit_scene` -> `Run::resized` -> `Frame::set_sizes` on every mouse-move pixel, destroying and reallocating ~500 MB of render targets (`hit`, `direct`, `irradiance`, temporal histories, FSR 2, bloom) 60+ times per second and resetting temporal accumulation.

In addition, `Flythrough` renders its own bitmap `HudOverlay` (glance row, `+N off profile` badge, banners, corner `fps_meter`, `F2` stats pages and `Tab` menu) into the offscreen scene texture while `svet-editor` paints an `egui` glance string directly over row 0 of that bitmap HUD, and `svet-editor` defaults to unthrottled `--pace free` (`ControlFlow::Poll`, no Wayland compositor frame callback).

## Decision

We adopt a non-modal scene-editor interaction and frame loop in `svet-editor` while keeping bare `flythrough` unchanged:

- **Free pointer by default, RMB-hold fly and `Tab` latch:** `svet-editor` opens with `Cursor::Free` and applies cursor grab changes immediately on the triggering `WindowEvent`. Holding Right-Mouse Button (`RMB`) inside the scene viewport temporarily locks the pointer for `WASD`/`QE` flight (scroll wheel adjusts fly speed, middle-drag pans) and frees it immediately on RMB release, leaving Left-Click free in the viewport for 3D picking, asset placement and brushes. Pressing `Tab` (outside text edits) latches continuous hands-free mouselook for trackpad flight or `Walk` playtesting (`Esc` or `Tab` returns to free-pointer edit mode).
- **Compositor pacing and settled splitter resize:** `svet-editor` defaults to `Pacing::Compositor` while active (combining with Plan 0164's `1 Hz` settled idle sleep unless `--pace` overrides it), sizes the initial offscreen target using `window.scale_factor()`, and holds/UV-crops an oversized or previous offscreen target while a panel splitter is actively dragged, calling `Frame::set_sizes` only once pointer drag releases.
- **Embedded HUD suppression and `F11` pure view:** `InspectApp::set_embedded(true)` suppresses `Flythrough`'s bitmap `HudOverlay` and `fps_meter` inside `svet-editor`, replacing them with toggleable `egui` viewport overlay pills (dropdowns for Source/Profile/View, a compact FPS/CPU/Bake/GPU pill, axis gizmo and bottom placement bar). Pressing `F11` hides all panels and pills for a 100 % chrome-free viewport.

## Consequences

### Positive
- Eliminates the `Click -> Esc -> Click` modal loop when tuning sliders and reserves Left-Click in the 3D scene for entity selection, `.vox` ghost stamping (Plan 0170) and future sculpting brushes, while keeping zero-button `Tab` latch for trackpads.
- Dragging panel splitters stays at 60 fps with zero per-pixel 500 MB VRAM target reallocation or FSR 2 reset, and HiDPI Wayland startups avoid double-allocating `Frame` on Frame 1.
- Removes double-drawn bitmap + `egui` HUD text collisions while preserving bare `flythrough`'s bitmap HUD and golden tests untouched.

### Negative
- While a splitter is mid-drag, expanding the viewport beyond the held offscreen texture either reveals clamped/letterboxed margins or renders into a padded target until mouse release commits `Frame::set_sizes`.
- `Flythrough`'s `Tab` bitmap menu and `F2` bitmap pages are disabled when `embedded == true`; every setting and reading they expose must remain reachable through `svet-editor`'s panels and `egui` pills.

## Alternatives considered

### Alternative A: Keep Left-Click modal viewport capture (Plan 0138's rule)
Keep Left-Click entering FPS mouselook and require `Esc` or `Tab` to touch panels. Rejected because Left-Click capture makes 3D viewport selection, gizmos and click-to-place `.vox` stamping impossible without mode-fighting, and punishes rapid slider iteration.

### Alternative B: Reallocate `Frame` targets live on every splitter-drag pixel
Keep calling `Frame::set_sizes` every frame `scene_px` changes. Rejected because reallocating dozens of full-resolution textures per mouse-move event stalls the render thread and wipes temporal lighting and FSR 2 history.

## Outcome

**Accepted 2026-12-20 ([Plan 0169](../plans/done/0169-editor-smoothness-rmb-focus-hud-and-inspector.md) close).** Implementation and the Phase 5 live window confirmed compositor pacing, settled-only UV-cropped splitter resize, dirty-driven `Model::refresh`, embedded bitmap-HUD suppression, and rich `egui` widgets/hierarchy, with four owner-directed refinements applied in Phase 4b:

- **Viewport LMB focus alongside RMB-hold:** clicking LMB inside the bare 3D viewport (outside panels, splitters, popups and viewport pills) focuses and grabs mouse+keyboard into the engine (`Esc`/`Tab` returns to `Cursor::Free`), while panel splitters (including their seam guard) and `egui` UI remain strictly immune; holding RMB for temporary flight and MMB for panning remain supported.
- **Single top-bar dropdowns:** the duplicated top-left `source / profile / view` viewport pill was removed so the single `ComboBox` set lives exclusively in the top toolbar, and `belt next` / `belt before` were removed from the permanent top toolbar; `choose an entity` and `choose a structure` Inspector controls became real `egui` choice menus.
- **`F11` maximized focus lock:** entering `F11` pure view automatically locks engine focus, ignores `Tab` unfocusing while maximized, and exits maximized view cleanly on `Esc` (or `F11`), restoring editor chrome and `Cursor::Free`.
- **Unfocused background loading:** while unfocused and unsettled (`!focused && idle_redraw_interval().is_none()`), `svet-app::shell` skips Wayland `pre_present_notify()` frame callbacks and paces via `WaitUntil` (`~30 Hz` fallback, `UNFOCUSED_ACTIVE_INTERVAL`) so background loading, streaming and baking finish without compositor starvation while settled idle keeps the `1 Hz` heartbeat.
