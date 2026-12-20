# 0164: Editor idle throttle and worldgen overlays

> **Status:** done, 2026-12-20 (close review PASS)
> **Created:** 2026-12-19
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0077, ADR-0107, ADR-0115
> **Runs:** Tools lane, after or beside Plan 0158 and Plan 0073

## TL;DR

Make `svet-editor` and window rehearsals fast and laptop-friendly: throttle `svet-editor` redraws to input/dirty-only (`1 Hz` glance heartbeat) once camera, simulation tick, streaming and bake queue settle so an open editor idles silently without contending for the GPU, time `egui`'s GPU pass for `docs/nfr.md` §2, add warm `--pre-roll near` pipeline priming to `scripts/rehearse-window.mjs`, and add top-down contour and A/B split worldgen inspection overlays in `svet-editor`.

## Context & decision

Following Plan 0138 (`svet-editor`) and Plan 0152 (`InspectApp` decoupling), three high-leverage workflow improvements stand out: (1) an open `svet-editor` currently redraws at `60 Hz` continuously even when nothing in the scene or UI moves, heating the laptop and colliding with background lanes; (2) `scripts/rehearse-window.mjs` cold-starts headless runs under `--pre-roll full`, masking real `--pre-roll near` window load behaviour and rebuilding pipelines per shot; and (3) tuning terrain/biomes lacks top-down elevation-contour and A/B split-screen comparison views inside the editor, while `egui`'s own GPU pass lacks a `PassTimer` reading in `docs/nfr.md` §2.

- **Rejected:** throttling `svet-editor` while the bake thread, streamer or simulation tick still has pending work (redraw throttling engages strictly when `settled && !input_dirty`).
- **Rejected:** changing `--headless`'s default `--pre-roll full` (would disturb every existing golden test; `rehearse-window.mjs` warms pipelines once and explicitly passes `--pre-roll near`).

## Implementation phases

### Phase 1: `svet-editor` settled idle-draw throttle and `egui` GPU pass timer
- **Owner skill:** dev
- **What:** Throttle `svet-editor` frame rendering to `ControlFlow::WaitUntil` (`1 Hz` heartbeat, waking immediately on `winit` input or `InspectApp` dirty state) whenever camera, tick, streamer and bake queue are settled, and record `egui-wgpu` GPU pass ms alongside bare `flythrough` in `docs/nfr.md` §2.
- **Files touched:** `crates/svet-app/src/shell.rs`, `apps/editor/src/app.rs`, `apps/editor/tests/cpu.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0164.md`
- **Done when:** In `apps/editor/tests/cpu.rs` (`< 2 s`), a settled `InspectApp` with no input schedules `<= 2` redraws over `1.5 s` of simulated idle time and wakes on the exact frame an input or inspect command arrives; `gpu_editor` (`< 25 s` on lavapipe, doc comment updated) verifies non-zero `egui` GPU timer readout; and quiet uncapped RTX 3080 ABBA pairs record `svet-editor` vs bare `flythrough` CPU and GPU p50 in `docs/nfr.md` §2.

### Phase 2: Warm `--pre-roll near` mode and multi-shot batching in `rehearse-window.mjs`
- **Owner skill:** dev
- **What:** Update `scripts/rehearse-window.mjs` to prime driver pipeline caches once before multi-shot batches, default window rehearsals and load strips to `--pre-roll near` on warm runs, and support A/B split-sheet comparison generation without cold-booting per cell.
- **Files touched:** `scripts/rehearse-window.mjs`, `scripts/rehearse-window.test.mjs`, `docs/development.md`, `docs/plans/logs/0164.md`
- **Done when:** `node --test scripts/rehearse-window.test.mjs` (`< 2 s`, replacing stale `--key-far ray` fixture strings) asserts warm primer execution, `--pre-roll near` forwarding on rehearsal runs, and A/B split composition; `docs/development.md` documents the warm rehearsal flow.

### Phase 3: Top-down elevation/contour and A/B split worldgen inspection overlays in `svet-editor`
- **Owner skill:** dev
- **What:** Add an editor viewport overlay bar in `apps/editor` (backed by `svet-inspect` commands) offering a top-down elevation/contour map view and a draggable A/B vertical split slider comparing a pinned reference capture against the live viewport.
- **Files touched:** `crates/svet-runtime/src/inspect/`, `apps/flythrough/src/inspect/`, `apps/editor/src/ui/`, `apps/editor/src/app.rs`, `apps/editor/tests/cpu.rs`, `apps/editor/tests/gpu_editor.rs`
- **Done when:** `apps/editor/tests/cpu.rs` (`< 2 s`) and `gpu_editor` (`< 25 s` on lavapipe) verify pinning reference frame A, dragging the A/B split divider to `0.5` (left half matching A, right half live B), and toggling the top-down contour inspection view, while `cargo test -p svet-editor --no-default-features` stays `flythrough`-free.

### Phase 4: Owner window on `svet-editor` idle throttle and worldgen overlays
- **Owner skill:** human
- **What:** Launch `svet-editor` on Linux over `--source ruins` and `--source outdoor`, verify GPU idle drop when hands-off after settle, and test the A/B split slider and top-down worldgen contour view.
- **Files touched:** `docs/plans/logs/0164.md`
- **Done when:** The owner confirms `svet-editor` idles quietly at rest and approves the worldgen inspection controls (2026-12-20, `live/session0164.log` & `owner-stills/plan-0164/0164-p4-editor-focus-and-dual-hud.jpg`: owner approved closing after fixing live idle throttle, handing splitter focus hijack, embedded engine menu, and duplicate HUDs to Plan `0169`; `session0164.log` showed `120–150 fps` 80 s after `bake queue: empty`, triggering Phase 4b).

### Phase 4b: Fix live `Flythrough::is_settled` and `Editor::is_idle_throttled` engagement
- **Owner skill:** dev
- **What:** Diagnose why `svet-editor` stayed at `120–150 fps` in `live/session0164.log` (`bake queue: empty`, `depth 0`, `jobs 0`, `0` in-view waiting, `0` pending chunks) and fix `Run::is_settled` (`apps/flythrough/src/run/frame.rs`), `Editor::is_idle_throttled` (`apps/editor/src/app.rs`), and/or `shell.rs` so a real settled `svet-editor` over streamed `ruins`/`outdoor` engages `1 Hz` `ControlFlow::WaitUntil` cleanly when idle (without stalling active bake, streaming, or input/UI response).
- **Files touched:** `apps/flythrough/src/run/frame.rs`, `apps/editor/src/app.rs`, `crates/svet-app/src/shell.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/plans/logs/0164.md`
- **Done when:** A real streamed `Flythrough` wrapped in `Editor` (`apps/editor/tests/gpu_editor.rs` or `apps/flythrough/tests/cpu.rs`, `< 15 s` on lavapipe) transitions `is_settled() == true` and `is_idle_throttled() == true` after settling on `ruins`/`outdoor` (even when out-of-view chunks remain coarse or `depth == 0 && jobs == 0 && in_view_waiting == 0`), drops to `<= 2` redraws per `1.5 s` of simulated idle time, wakes immediately on input/inspect, and `ci-cheap.mjs` (`22/22`) exits 0.

## Data shapes

```rust
// illustrative: settled idle predicate on InspectApp in apps/editor/src/app.rs
fn is_settled(&self) -> bool // true when camera still, tick held/idle, streamer & bake drained
```

## Budgets

- **`docs/nfr.md` §2 `svet-editor` overhead (`+0.3..1.0 ms` CPU, `< +0.3 ms` GPU active; `< 2 %` GPU idle when settled):** Active overhead measured by 2-pair uncapped interleaved ABBA on RTX 3080 (`ruins` path, Floor `1920x1080`, `egui` GPU timer enabled); settled idle redraw rate (`1 Hz`) verified in Phase 1 and Phase 4.

## Risks & open questions

- **Wayland frame callbacks when throttled:** Ensure `winit` `Window::request_redraw()` is driven by `ControlFlow::WaitUntil(Instant + 1s)` when settled and switches cleanly back to continuous redraw on any pointer motion, key press or `InspectApp` state mutation.

## What this plan does NOT do

- Does not add voxel sculpting brushes, material belts or undo gizmos (`docs/backlog/later-apps.md`, separate editor-tools plan).

## What this removes

- Removes continuous `60 Hz` idle GPU redraws in settled `svet-editor` windows, cold single-run `--pre-roll full` defaults in `rehearse-window.mjs`, and stale `--key-far ray` strings in `rehearse-window.test.mjs`.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-20 | orchestrator (owner) | 4 / 4b | Recorded Phase 4 window findings (3 editor UX issues handed to Plan `0169`) and added Phase 4b after `live/session0164.log` showed `120–150 fps` 80 s after `bake queue: empty`, to fix live `Flythrough::is_settled` / `Editor::is_idle_throttled` engagement before close. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `svet-editor` settled idle-draw throttle and `egui` GPU pass timer | dev | done |
| 2: Warm `--pre-roll near` mode and multi-shot batching in `rehearse-window.mjs` | dev | done |
| 3: Top-down elevation/contour and A/B split worldgen inspection overlays in `svet-editor` | dev | done |
| 4: Owner window on `svet-editor` idle throttle and worldgen overlays | human | done |
| 4b: Fix live `Flythrough::is_settled` and `Editor::is_idle_throttled` engagement | dev | done |

### Notes

- Phase 1 deviation (files inside plan-named crates): added `Flythrough::is_settled` (`apps/flythrough/src/app.rs`, `apps/flythrough/src/run/{frame,hold,mod}.rs`, `apps/flythrough/src/test_support/unit.rs`) and `svet_app::shell::{RedrawPlan, plan_redraw}` + unit tests (`crates/svet-app/src/shell_tests.rs`) so `svet-editor` over `flythrough` implements `InspectApp::is_settled` and CPU tests drive the real shell scheduler directly.
- Phase 1 ABBA ran under workstation CPU cap (`3301/4683 MHz`, 1-min load `7.21-8.99`) and is labelled loaded/capped indicative in `docs/nfr.md` §2 and `docs/nfr/02-frame-budget.md`.
- Phase 3 deviation (file inside plan-named crate): updated `apps/editor/src/chrome.rs` (`Chrome::overlay` and `Chrome::panels_with_overlays`) alongside `apps/editor/src/ui/overlay.rs` to draw the right-aligned viewport overlay bar inside `OVERLAY_TOP`, the draggable A/B vertical split, and the top-down contour map without changing `Chrome::panels`'s existing signature.
- Phase 4b deviation (file inside plan-named crate): reworded one doc comment in `apps/editor/src/ui/overlay.rs` (`used to fetch` -> `that fetches`) to satisfy `check-comment-hygiene.mjs`.

### Close triggers

- **Public API changed:** `svet_editor::app::InspectApp::is_settled` (default `false`), `svet_app::App::idle_redraw_interval` (default `None`), `svet_app::shell::{RedrawPlan, plan_redraw}`, `svet_runtime::inspect::{ElevationGrid, Host::contour, CONTOUR_DEFAULT_SIZE, CONTOUR_DEFAULT_STEP}`
- **Budget readings:** `docs/nfr.md` §2 RTX 3080 ABBA (`live/p1-abba/`, Floor 1080p `ruins`, loaded/capped): wall `+0.56 ms`, egui CPU `+0.57 ms`, `egui` GPU `PassTimer` `0.039 ms` p50 (`0.062-0.070 ms` p99), total GPU `+0.047 ms`
- **Tip check:** exit 0 — close review (`2b477e80`): `2240/2240` workspace gate (`1565.8 s`, 0 > 60 s), `21/21` `svet-editor` gate (`13.8 s`), `6/6` sole (`70.0 s`), `1/1` `gpu_editor` soak (`10.9 s`), `11/11` `svet-editor --no-default-features`, workspace `--no-default-features` check, `20` doctests, clippy, fmt, deny, `22/22` `ci-cheap.mjs`
- **Outstanding `human` phases:** none (Phase 4 findings recorded 2026-12-20; UX items handed to Plan `0169`)

## Followups

- **Phase 4 owner UX findings (splitter focus hijack, embedded engine `Tab` menu, duplicate bitmap/egui HUDs):** tracked in [Plan 0169](../0169-editor-smoothness-rmb-focus-hud-and-inspector.md) (ADR-0124).
- **Quiet uncapped RTX 3080 ABBA re-read for `svet-editor` vs bare `flythrough`:** noted in `docs/nfr.md` §2 (Phase 1 ABBA ran under CPU cap `3301/4683 MHz`, load `7.21-8.99`).
- **Non-blocking close-review nits:** `streamed_ruins_editor_settles_and_throttles_idle_redraws` ran `13.64 s` on lavapipe (under its `< 15 s` Phase 4b target, over the general `10 s` soak line); `Editor::egui_gpu_samples` (`apps/editor/src/app.rs`) appends per drawn frame and can move to a fixed ring buffer in [Plan 0171](../0171-in-editor-performance-profiler-tab-and-tracy-support.md).
