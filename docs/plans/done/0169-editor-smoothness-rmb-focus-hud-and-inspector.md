# 0169: Editor smoothness, RMB focus, HUD and inspector

> **Status:** done, 2026-12-20 (close review PASS)
> **Created:** 2026-12-19
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0124, ADR-0115, ADR-0009, ADR-0107
> **Runs:** Tools lane, after Plan 0164 (and beside or after Plan 0158)

## TL;DR

Eliminate `svet-editor`'s resize stalls, input latency and overlapping HUDs while upgrading navigation and widgets to Godot/Unity standards: default active frames to `Pacing::Compositor` with free startup cursor and immediate event-time cursor grab/release, UV-crop the held offscreen target during active splitter drags so `Frame::set_sizes` reallocates only on drag release, switch viewport focus to hold-RMB flight (`WASD`/`QE`, wheel fly speed, middle-drag pan) plus `Tab` latch so Left-Click stays free for 3D selection/placement, suppress `Flythrough`'s duplicate bitmap `HudOverlay` via `InspectApp::set_embedded(true)` in favor of clean `egui` viewport pills (`F11` = 100 % chrome-free), and upgrade the Inspector and Scene Hierarchy to real `egui::Slider`/`DragValue` + `ComboBox` dropdowns and live entity/light/structure nodes ([ADR-0124](../../adrs/0124-editor-viewport-interaction-is-rmb-fly-with-uv-cropped-resize-and-embedded-hud-suppression.md)).

## Context & decision

Following Plan 0138 and Plan 0152, `svet-editor` feels laggy and modal because dragging any splitter reallocates ~500 MB of 3D targets every pixel, Left-Click traps the pointer into FPS mouselook, `Model::refresh` re-serializes all `tree`/`scene`/`rows` pages every 30 frames, and `Flythrough` burns its bitmap HUD underneath `egui`'s glance text. Per [ADR-0124](../../adrs/0124-editor-viewport-interaction-is-rmb-fly-with-uv-cropped-resize-and-embedded-hud-suppression.md), `svet-editor` adopts non-modal RMB-hold flight (`Tab` latch for trackpad/`Walk`), compositor pacing, settled-only `Frame::set_sizes` resize, embedded bitmap-HUD suppression with `egui` viewport pills, and rich widgets/hierarchy nodes over `svet-inspect`.

## Implementation phases

### Phase 1: Compositor pacing, immediate cursor grab, HiDPI sizing and UV-cropped splitter drag
- **Owner skill:** dev
- **What:** Honor `App::cursor()` at `Shell::create` and immediately on `window_event` transitions, default `svet-editor` active pacing to `Pacing::Compositor` (preserving Plan 0164's `1 Hz` settled idle sleep), scale `scene_guess` by `scale_factor`, and UV-crop the existing offscreen scene texture while a panel splitter drags so `Frame::set_sizes` runs only on pointer release.
- **Files touched:** `crates/svet-app/src/shell.rs`, `crates/svet-app/tests/cpu/shell.rs`, `apps/flythrough/src/app.rs`, `apps/editor/src/app.rs`, `apps/editor/src/chrome.rs`, `apps/editor/tests/cpu/panel.rs`
- **Done when:** In `crates/svet-app/tests/cpu/shell.rs` (`< 1 s`), an `App` returning `Cursor::Free` starts unlocked even when `lock_cursor` is true and grabs/frees on the exact event; in `apps/editor/tests/cpu/panel.rs` (`< 2 s`), a 20-step simulated splitter drag triggers `0` `InspectApp::resized` calls mid-drag and exactly `1` call on mouse release, and HiDPI `ppp = 2.0` `init` matches Frame 1's `scene_px` with zero Frame-1 target reallocation.

### Phase 2: RMB-hold flight, `Tab` latch and dirty-driven `Model::refresh`
- **Owner skill:** dev
- **What:** Replace Left-Click modal viewport capture with hold-RMB flight (`Cursor::Grabbed` while RMB is held over the viewport, wheel adjusts fly speed, middle-drag pans, Left-Click stays free and unconsumed for viewport tools) plus `Tab` hands-free latch (`Esc`/`Tab` unlatches), and gate `Model::refresh` on host dirty generations while polling `rows` only when `Readings` is open.
- **Files touched:** `crates/svet-runtime/src/inspect/mod.rs`, `apps/flythrough/src/inspect/mod.rs`, `apps/flythrough/src/fly.rs`, `apps/editor/src/app.rs`, `apps/editor/src/ui/mod.rs`, `apps/editor/tests/cpu/panel.rs`
- **Done when:** In `apps/editor/tests/cpu/panel.rs` (`< 2 s`), Left-Clicking inside `scene_rect` leaves `cursor() == Cursor::Free`, RMB press inside `scene_rect` switches to `Cursor::Grabbed` and forwards `WASD` until RMB release restores `Cursor::Free`, `Tab` latches `Cursor::Grabbed` until `Esc`/`Tab`, and 120 idle frames with `Readings` closed issue `0` `rows\t*` protocol queries and `0` redundant `tree` re-parses when no host state changed.

### Phase 3: Embedded bitmap-HUD suppression, `egui` viewport pills and pure `F11`
- **Owner skill:** dev
- **What:** Add `InspectApp::set_embedded(bool)` so `Flythrough` skips encoding its bitmap `HudOverlay` and `fps_meter` inside `svet-editor`, replace them with toggleable `egui` viewport pills (top-left Source/Profile/View dropdowns, top-right FPS/CPU/Bake/GPU pill + axis gizmo, bottom placement belt bar), and make `F11` hide both side panels and viewport pills.
- **Files touched:** `crates/svet-runtime/src/inspect/mod.rs`, `apps/flythrough/src/app.rs`, `apps/flythrough/src/run/frame.rs`, `apps/flythrough/src/run/frame_prepare.rs`, `apps/editor/src/app.rs`, `apps/editor/src/chrome.rs`, `apps/editor/tests/cpu/panel.rs`, `apps/editor/tests/gpu_editor.rs`
- **Done when:** In `gpu_editor` (`< 25 s` on lavapipe, `#[ignore = "soak"]`; RTX per-phase), the offscreen `scene_texture` contains zero bitmap `HudOverlay` glyphs across the entire rect (full byte-for-byte match against a bare `--hud off` render without Plan 0138's 24-row top skip), `egui` draws the top-right timing pill over the composed surface, and toggling `F11` makes the composed surface match the bare scene byte for byte across 100 % of pixels; bare `flythrough` HUD tests stay green.

### Phase 4: Sliders, `ComboBox` choices and live Scene Hierarchy instances
- **Owner skill:** dev
- **What:** Extend `tree` `entry` lines with pipe-separated enum choices so `Widget::Cycle` renders an `egui::ComboBox` and `Widget::Number` renders a ranged `egui::Slider` (or `DragValue` when unbounded), and extend `scene` to emit live child nodes for placed entities, active analytic lights and stamped structures with click-to-select/focus actions.
- **Files touched:** `apps/flythrough/src/inspect/tree.rs`, `apps/flythrough/src/inspect/scene.rs`, `apps/flythrough/src/inspect/verbs.rs`, `apps/editor/src/line.rs`, `apps/editor/src/ui/settings.rs`, `apps/editor/src/ui/mod.rs`, `apps/editor/tests/cpu/line.rs`, `apps/editor/tests/cpu/panel.rs`, `docs/flythrough.md`, `docs/nfr.md`, `docs/plans/logs/0169.md`
- **Done when:** In `apps/editor/tests/cpu/panel.rs` (`< 2 s`), dragging a ranged `Number` slider or picking a `ComboBox` option sends `set\t<label>\t<value>`, spawning 2 entities and 1 light adds 3 selectable instance nodes under `entities` and `lights` in `scene`, and `cargo test -p svet-editor --no-default-features` compiles cleanly without `flythrough`; RTX 3080 ABBA records `svet-editor` CPU/GPU p50 and `allocs/frame` in `docs/nfr.md` §2.

### Phase 4b: Owner Phase 5 UX fixes, unfocused background loading and exhaustive button audit
- **Owner skill:** dev
- **What:** Apply the 7 owner findings from the first Phase 5 live window (`owner-stills/plan-0169/0169-p5-{duplicate-toolbar-and-belt,choose-entity-inspector}.png`): (1) LMB click inside the 3D viewport (outside `egui` panels, splitters and overlay widgets) focuses and grabs mouse+keyboard into the engine (`Esc`/`Tab` releases; RMB-hold also works; splitters/panels never hijack focus); (2) remove duplicated `source / profile / view` viewport pill, keeping the single dropdown set in the top bar; (3) remove `belt next` / `belt before` from the permanent top toolbar; (4) replace legacy bitmap-overlay `choose an entity` and `choose a structure` Inspector buttons with real `egui` picker menus/dropdowns listing available entities and structures; (5) in maximized (`F11`) view, keep focus locked in the engine, disable `Tab` unfocusing while maximized, and make `Esc` exit maximized view back to the editor with a free cursor; (6) audit and wire/gate every toolbar and Inspector control against a real `Flythrough` host so zero enabled buttons are silent no-ops; and (7) prevent `Pacing::Compositor` / Wayland frame-callback starvation from pausing startup loading, streaming or baking when the window is unfocused (`!settled && !focused`).
- **Files touched:** `crates/svet-app/src/shell.rs`, `crates/svet-app/tests/cpu/shell.rs`, `apps/flythrough/src/inspect/`, `apps/editor/src/app.rs`, `apps/editor/src/chrome.rs`, `apps/editor/src/ui/`, `apps/editor/tests/cpu/panel.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/plans/logs/0169.md`
- **Done when:** CPU tests (`< 2 s`) verify LMB viewport click grabs while splitter drags stay unhijacked, top bar has the single `source / profile / view` dropdowns and no `belt next`/`belt before`, `entities`/`structures` tabs present real `egui` entity/structure pickers, `F11` maximized ignores `Tab` unfocus and exits on `Esc`, an exhaustive test (`every_editor_inspector_entry_is_wired_or_disabled`) exercises every toolbar and Inspector entry on a real `Flythrough` host with `0` enabled silent no-ops, `shell` tests prove `!settled && !focused` keeps scheduling frames without stalling on compositor callbacks while settled idle stays `1 Hz`, `gpu_editor` + `svet-editor --no-default-features` + `ci-cheap.mjs` (`22/22`) pass, and `live/session0169.sh` is rebuilt and re-rehearsed for Phase 5 re-check.

### Phase 5: Owner window on `svet-editor` smoothness, RMB navigation and HUD pills
- **Owner skill:** human
- **What:** Run `svet-editor --source ruins` and `--source outdoor` on Linux, test splitter resizing, RMB-hold flight + `Tab` latch, `egui` viewport pills, `F11` pure view, Inspector sliders/dropdowns and live Scene Hierarchy selection.
- **Files touched:** `docs/plans/logs/0169.md`
- **Done when:** The owner confirms zero resize/input lag, clean non-overlapping viewport pills, natural RMB + `Tab` camera control and responsive sliders/dropdowns.

## Data shapes

```rust
// illustrative: apps/editor/src/app.rs & apps/editor/src/ui/settings.rs
pub trait InspectApp: App {
    fn set_embedded(&mut self, embedded: bool) { let _ = embedded; }
    fn state_generation(&self) -> u64 { 0 }
    // ... existing methods
}

pub enum Widget<'a> {
    Check { on: bool },
    Combo { current: &'a str, choices: &'a [String] },
    Slider { value: f64, range: Option<(f64, f64)>, unit: &'a str },
    Action,
}
```

## Budgets

- **`docs/nfr.md` §2 `svet-editor` frame & `allocs/frame`:** Active steady-state `Model::refresh` drops from 4 full page formats + `tree` parse every 30 frames to `0` string allocations when clean; splitter drag performs `0` GPU target allocations until mouse-up. Measured by 2-pair RTX 3080 ABBA (`ruins`, Floor `1920x1080`) in `docs/nfr.md` §2.

## Risks & open questions

- **Wayland pointer warp / lock on RMB release:** `CursorGrabMode::Locked` holds the pointer in place on Wayland while RMB is down; verify on Hyprland that `Cursor::Free` on RMB release restores normal `egui` hover state on the very next motion event without a jump.
- **Protocol compatibility for `--inspect` agents:** Append optional `choices` as a trailing tab field on `entry` lines (or keep `set\t<label>\t<choice>` alongside `flip\t<label>`) so existing `svet-inspect` scripts continue working unchanged.

## What this plan does NOT do

- Does not add `.vox` file import or runtime `MaterialTable` appending (that is [Plan 0170](../0170-live-vox-import-and-3d-ghost-placement.md)).
- Does not add the in-editor `Profiler` dock tab or `profiler-tracy` feature (that is [Plan 0171](../0171-in-editor-performance-profiler-tab-and-tracy-support.md)).

## What this removes

- Removes Left-Click modal cursor trapping in `svet-editor`, per-pixel `Frame::set_sizes` reallocations during splitter drags, unconditional 30-frame `tree`/`rows` re-serialization, double-drawn bitmap `HudOverlay` inside `svet-editor`'s scene target, and Plan 0138's 24-row top skip hack in `gpu_editor`.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-20 | orchestrator (owner) | 4b / 5 | Recorded owner Phase 5 window findings (LMB click-to-focus viewport with immune splitters, single top-bar `source/profile/view`, drop toolbar `belt next/before`, real `egui` entity/structure pickers, `F11` maximized locks `Tab` and exits on `Esc`, exhaustive button-wiring test, and unfocused Wayland background loading fix) as Phase 4b before Phase 5 re-check and close. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Compositor pacing, immediate cursor grab, HiDPI sizing and UV-cropped splitter drag | dev | done |
| 2: RMB-hold flight, `Tab` latch and dirty-driven `Model::refresh` | dev | done |
| 3: Embedded bitmap-HUD suppression, `egui` viewport pills and pure `F11` | dev | done |
| 4: Sliders, `ComboBox` choices and live Scene Hierarchy instances | dev | done |
| 4b: Owner Phase 5 UX fixes, unfocused background loading and exhaustive button audit | dev | done |
| 5: Owner window on `svet-editor` smoothness, RMB navigation and HUD pills | human | done |

### Notes

- Phase 1: also touched `apps/flythrough/src/cli/{mod,flags,parse}.rs` (track explicit `--pace` flag so `svet-editor` defaults to `Pacing::Compositor` unless `--pace` overrides), `apps/editor/src/main.rs` (apply `Pacing::Compositor` default), `apps/editor/src/ui/overlay.rs` (`viewport_uv_crop` + `ViewportTextures::scene_size`), and `apps/editor/tests/cpu.rs` (`ViewportTextures` field). Added `App::set_scale_factor` default method and `svet_app::shell::CursorState` helper so HiDPI scale factor reaches `Editor::init` before Frame 1 and `svet-app` tests verify immediate cursor transitions headlessly.
- Phase 2: also touched `crates/svet-runtime/src/inspect/session.rs` (`Host::state_generation`), `apps/flythrough/src/{app,setup}.rs`, `apps/flythrough/src/run/{mod,frame,keys,placement}.rs`, `apps/flythrough/src/inspect/session.rs`, `apps/flythrough/src/hud/menu/mod.rs` and `apps/flythrough/tests/cpu/menu.rs` (`KeyQ` in `FIXED_KEYS`), `apps/flythrough/src/test_support/unit.rs` (`state_gen` field), and `apps/editor/src/chrome.rs` (`ViewInput` enum and menu bar hint).
- Phase 3: also touched `apps/flythrough/src/{setup.rs,run/mod.rs,run/keys.rs,test_support/unit.rs}` (`embedded` field and RMB fill suppression when embedded) and `apps/editor/src/ui/overlay.rs` (`draw_bar_in` anchor below top-right timing pill).
- Phase 4: also touched `crates/svet-runtime/src/inspect/session.rs` (`focus` verb + `Host::focus`), `apps/flythrough/src/hud/modes.rs` & `apps/flythrough/src/run/placement.rs` (track `stamped_structures` for live hierarchy nodes), `apps/flythrough/src/inspect/{mod,session}.rs` (`MenuHost::{open_source, focus}` wiring), `apps/flythrough/tests/cpu/inspect.rs` (8- or 9-field `entry` line check), and `apps/editor/src/chrome.rs` (toolbar `ComboBox` widgets and scene `focus` forwarding).
- Phase 4b: also touched `apps/flythrough/src/app.rs` (`Flythrough::start_cpu_run` for real-host CPU tests), `apps/flythrough/src/toggles.rs` & `apps/flythrough/src/toggles/needs.rs` (`Needs::{Light, Removable, Placing, FaceNormals}` gating unmet preconditions on `bounce`, `remove the newest`, `turn the ghost`, and `far normal`), `apps/flythrough/tests/cpu/menu.rs` (add placed light to `every_menu_only_entry_is_reached_by_its_words`), and `apps/editor/src/ui/readings.rs` (`focus_page` promotion when activating readings pages in embedded mode). Also fixed `verbs::reads` (`:`-prefixed choices like `bloom`) and `verbs::set_profile` (suffixed profile words like `portable +6, ...`) caught by the exhaustive audit.

### Close triggers

- **Public API changed:** `svet_editor::app::InspectApp::{set_embedded, state_generation}`, `svet_editor::app::Editor::exit_full`, `svet_editor::chrome::Chrome::{set_full, pointer_in_splitter_margin}`, `svet_app::shell::{UNFOCUSED_ACTIVE_INTERVAL, should_request_frame_callback, plan_redraw_for_focus}`
- **Budget readings:** `docs/nfr.md` §2 RTX 3080 ABBA `svet-editor` CPU/GPU p50 and steady-state `allocs/frame`
- **Tip check:** exit 0 at Phase 4b (`test-changed --profile quick --since main`, `svet-editor --no-default-features` 18/18, `svet-editor --test cpu` 28/28, `svet-app --test cpu` 4/4, `gpu_editor` 3/3 + soak 1/1 on lavapipe & RTX, `gpu_hud_golden` 7/7 on lavapipe, workspace `clippy -D warnings`, `cargo fmt --check`, `cargo deny check`, `ci-cheap.mjs` 22/22)
- **Outstanding `human` phases:** none (Phase 5 re-check passed on Linux RTX 3080, 2026-12-20; 5 placement UX tweaks handed to Plan `0170`)

## Followups

- Handed to [Plan 0170](../0170-live-vox-import-and-3d-ghost-placement.md) (owner 2026-12-20, `owner-stills/plan-0169/0169-p5-bottom-belt-pill.png`): remove the floating bottom `belt next | belt before` viewport pill (and Inspector `belt next`/`before` entries) in `svet-editor`, make clip selection a `ComboBox` dropdown, add a `None` / exit-placement choice + auto-exit placement mode when switching Inspector tabs (e.g. `entities` -> `lights`), render 3D entity/structure placement ghosts semi-transparent, and show a live 3D surface placement marker/preview when placing lights on walls.
