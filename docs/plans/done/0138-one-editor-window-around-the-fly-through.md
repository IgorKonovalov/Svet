# 0138: One editor window around the fly-through

> **Status:** done (2026-12-12): the editor shipped with window 0138a's picks; the frame ratio's third pair and a quiet re-read are owed in `docs/backlog.md`
> **Created:** 2026-12-11
> **Milestone:** M7 (tooling) in `docs/roadmap.md`
> **Related ADRs:** ADR-0115 (proposed with this plan), ADR-0093 (replaced), ADR-0009,
> ADR-0054, ADR-0058, ADR-0061, ADR-0072
> **Runs:** beside Plan 0137 (prefiltering); first after Plan 0033. Replaces Plan 0118.

## TL;DR

The interface becomes one window, `svet-editor`: the fly-through's view in the middle, the
scene's contents on the left, the selected thing's settings on the right, files, a console and
the log along the bottom, a main menu and a toolbar on top, as in the owner's two reference
stills. It is a new app that runs the fly-through's run in its own process and draws egui
panels around it (ADR-0115). Plan 0118's separate inspector app goes; its line protocol stays
as the agents' way in, and every click in a panel is one of its lines, shown in the console.
The `flythrough` binary keeps no UI library and stays the runner for tests, agents and
testers. The first thing the owner sees is `svet-editor --source ruins`: the ruins in the
middle panel and a settings list on the right whose click changes the frame.

## Context & problem

The owner, 2026-12-09, in Plan 0084's window: "I don't like our interface at all. First thing
after these plans finish we should rework it completely", after a structure could not be
placed without a mouse wheel and the menu, the belt and the HUD rows got in the way. The same
day, at Plan 0118's window 0118a: "it should be a singular app, not two separate windows",
with an editor layout as the model (`~/Work/svet-live-archive/owner-stills/plan-0118/`; the
second still names the regions). Window 0118a stopped there: the default screen, the pages
and the inspector's panels that Plan 0118 built were not judged.

Plan 0118 is built to its Phase 5 on branch `plan-0118` (tip `4cd72575`), not merged. Plan
0073 (a settings file and a text-grid settings menu) is approved, not built. Both workflows
are first class (ADR-0072): what a person does with a pointer, an agent does with text.

Budgets touched: `docs/nfr.md` section 2 (the frame) and section 7 (the build).

## Decision

Build `apps/editor` on `egui`, `egui-winit` and `egui-wgpu` without `eframe`, in one process
with the run, on a small general seam in `svet-app`; keep plan-0118's protocol and drive the
panels through it in process (ADR-0115 holds the reasons and the costs). The layout phases
are exploration and end in the owner's window.

We rejected keeping two processes (the owner's verdict), our own panels on the text overlay
(a guess of thousands of lines of UI code) and `eframe` on its `wgpu` backend (it unifies
every backend into the engine's `wgpu` and owns the event loop).

**What happens to plan-0118's branch.** It is not merged as it is. This plan's lane starts
from `plan-0118`'s tip with main merged in (no history rewritten), and Phase 1 deletes
`apps/inspector`. Reused: the fly-through's side whole (`apps/flythrough/src/inspect/`, its
tests, the pages writer, the notice, the default screen of its Phase 4, the tester's refusal
of its Phase 5) and, moved into `apps/editor`, the inspector's tree model, its settings,
readings and log panels and its source scan. Plan 0118 is `abandoned` (2026-12-11, replaced
by this plan; its file is under `done/`, where the branch's copy follows it at the lane's
merge of main) and ADR-0093 reads `superseded by ADR-0115`; its Phases 6 and 7 are this plan's Phases 5 and 6.

**The 0118 arms that expire here:** the `inspector` binary and its child launch; `--inspector`
and the Debug page's `inspector` action; the workspace's `eframe` pin with `glow`, `glutin`
and GL; the socket client (`apps/inspector/src/client.rs`) as the panels' transport. Unjudged
and carried to the window: the bare fly-through's default screen (glance row, changed-only
notice, badge, `F2`'s pages).

**What happens to Plan 0073.** It is cut to its file half (amended 2026-12-11): the
field table, the file and its layers, `--settings`, save and reset (its Phases 1, 2 and 4)
stay and run beside this plan. Its text-grid settings menu, the tester's menu rows and their
window (Phases 3, 5, 6, 7) are withdrawn: the editor's inspector draws the field table's rows
when `tree` carries them; whichever of the two plans lands second joins the table to `tree`.

**Plan 0137** shares no source file with this plan. The merge-order files are
`scripts/budgets.json`, `docs/flythrough.md`, `Cargo.lock` and the index READMEs; a setting
0137 adds to the key table shows in the editor with no edit here. Plan 0084 (parked) owns
structure placement: its entries appear through `tree` when it merges.

## Architecture diagram

```mermaid
flowchart LR
    subgraph editor["apps/editor (svet-editor)"]
        P[egui panels] -- "a line per action" --> S
        C[console] -- typed lines --> S
        P --> EW[egui-wgpu pass]
    end
    subgraph fly["apps/flythrough (library)"]
        S[Session::handle] --> KT[key table, scene, pages]
        KT --> RUN[Run]
        SRV[--inspect port] --> S
    end
    subgraph app["svet-app"]
        SH[shell: events hook, cursor mode]
    end
    AG[agent, nc] --> SRV
    SH --> P
    RUN -- "offscreen target, panel size" --> EW
    EW --> W[the one window]
```

## Implementation phases

The lane branches from `plan-0118` with main merged. Phases 2 to 4 are exploration (lane rules
2b and 14): no bars, every arm goes to the window, each arm is a row of the editor's View
menu that shows its state there. Their CPU tests of data and API stay with them.

### Phase 1: The walking skeleton: the run inside one window, one panel that flips it
- **Owner skill:** dev
- **What:** `apps/inspector` and the `eframe` pin leave. `apps/editor` wraps the
  fly-through's app: the scene renders offscreen at the middle panel's size and one right
  panel lists `tree`'s entries and flips them through `Session::handle`. `svet-app` gains the
  raw event hook and the cursor mode. `Tab` or a click gives the view the input, `Esc` or
  `Tab` gives it back.
- **Files touched:** `Cargo.toml`, `Cargo.lock`, `deny.toml`, `apps/editor/` (new),
  `apps/inspector/` (deleted; its tree, panels and tests move), `apps/flythrough/src/lib.rs`,
  `app.rs`, `inspect/mod.rs`, `cli/` (`--inspector` out), `crates/svet-app/src/shell.rs`,
  `input.rs`, `scripts/budgets.json`, `docs/plans/logs/0138.md`.
- **Done when:**
  - `a_panel_flip_is_the_menus_enter` (`apps/editor/tests/panel.rs`, CPU, under 1 s): the
    panel model's click on `lamp` hands `flip<TAB>lamp` to a `Session` over the test sink, the
    reply is `ok` and `get<TAB>lamp` then reads `on`. Exact.
  - `a_consumed_event_never_reaches_the_input` (`crates/svet-app`, CPU, under 1 s): a key
    press the hook answers "consumed" leaves `Input` with no key down; the same press not
    consumed sets it. Exact.
  - `the_editors_source_names_no_entry` (moved from `apps/inspector/tests/source.rs`, CPU,
    under 2 s): no label, group or page name of the fly-through's tables occurs in
    `apps/editor/src`. Exact.
  - `gpu_editor`, `the_scene_rect_is_the_runs_target` (lavapipe, a guess of 40 s from
    `gpu_inspect`'s 41 s, born `#[ignore = "soak"]`): one headless editor frame at 640 x 360
    with a 384 x 216 scene panel; the composed frame's scene rect equals the offscreen target
    read back in that frame, byte for byte, and a pixel of the right panel is the panel's
    fill. Exact.
  - Logged readings, no bar: `cargo tree -e features -i wgpu --edges normal` over the default
    members with and without `apps/editor` diff empty (if not, stop and report: ADR-0115
    rests on it); the crates new to `Cargo.lock`; `svet-editor`'s and `flythrough`'s release
    sizes; `cargo deny check` exits 0; `flythrough --help` holds no `--inspector`.

### Phase 2: The scene on the left, the selected thing on the right (exploration)
- **Owner skill:** dev
- **What:** The protocol gains `scene` (the run's things as a tree: the world's source, the
  sky and sun, lights, entities, placed structures, the camera and its paths) and each node
  names the groups and rows that are its settings.
- **Shape:** The hierarchy panel draws it; a selection
  fills the inspector with collapsible sections and numeric fields. Arm: the inspector shows
  the selection's sections, or every group with a search.
- **Files touched:** `apps/flythrough/src/inspect/` (`scene.rs` new, `session.rs`,
  `verbs.rs`), `apps/flythrough/tests/inspect.rs`, `apps/editor/src/ui/`.
- **Done when:** both arms are in the View menu and show their state; the log holds the
  `scene` answer of the cave, the ruins and the level. CPU, each under 1 s, exact:
  `scene_names_only_groups_the_tree_has` (every group a node names is a group of `tree`);
  `every_entry_is_under_some_node` (no entry of `tree` is unreachable from the hierarchy);
  `a_typed_number_is_the_entrys_set` (a field's `0.7` hands `set<TAB>dig radius<TAB>0.7` and
  `get` reads `0.7 m`; a value outside the range answers `err` naming the range).

### Phase 3: The bottom and the status bar: files, console, log, readings (exploration)
- **Owner skill:** dev
- **What:** A project panel lists what the run can take (`files DIR`: the folder's `.vox`
  and `.rig` files by kind, then each camera path by name; the paths are compiled into the
  binary and have no file) and a double click acts by kind through a verb.
- **Shape:** The console shows every line a panel sent and its reply and accepts typed lines with
  completion from `tree`. The status bar carries the glance row, the last notice and the
  `N off profile` badge; the readings pages are tabs. Arm: the glance row in the status bar,
  or over the view.
- **Files touched:** `apps/flythrough/src/inspect/` (`files.rs` new, `verbs.rs`),
  `apps/flythrough/tests/inspect.rs`, `apps/editor/src/ui/`.
- **Done when:** the arm is in the View menu and shows its state; the log holds a console
  transcript of ten panel actions replayed by `nc` against `--inspect` with the same replies.
  CPU, each under 1 s, exact: `the_console_shows_what_the_panel_sent` (a click's line and
  reply are the console's last two rows); `a_typed_line_is_a_panel_click` (the typed
  `flip<TAB>lamp` and the click leave the same `get`); `completion_is_the_trees_labels`
  (`la` offers `lamp` and `lamp bounce` and nothing the tree lacks); `files_lists_by_kind`
  (a fixture directory of one `.vox` and one `.rig` answers those two rows with their kinds,
  then one row per camera path of `path.rs`'s `PATHS`, by name).

### Phase 4: The top, the view's input and no wheel (exploration)
- **Owner skill:** dev
- **What:** The main menu (File, Edit, View, Run, Help from the key table's actions) and a
  toolbar: the source, the profile, the view mode, play, pause and step.
- **Shape:** (`pause` holds the
  run's tick and time of day, `step` advances one tick; if the run has no single hold point
  the toolbar ships without them and the log says why.) `F11` gives the view the whole
  window. An axis gizmo sits in the view's corner. Every wheel-bound move has a toolbar
  button or a field. Arm: the view takes the input on a click, or on `Tab` only.
- **Files touched:** `apps/flythrough/src/inspect/verbs.rs`, `run/` (the hold point),
  `apps/flythrough/tests/inspect.rs`, `apps/editor/src/ui/`.
- **Done when:** the arm is in the View menu and shows its state; the toolbar shows the
  source, profile, view mode and run state in words. CPU, each under 1 s, exact:
  `no_entry_needs_a_wheel` (every entry bound to the wheel also answers `step` or `act`);
  `a_paused_run_keeps_its_tick` (after `pause`, 10 frames leave the tick count equal; `step`
  adds 1); `the_maximised_view_is_the_window` (with `F11` the scene target's size is the
  surface's). Logged, no bar: the editor's frame against the bare fly-through's, as in
  Budgets.

### Phase 5: The owner's window
- **Owner skill:** human
- **What:** One run of `svet-editor` on the ruins and one of `flythrough` on the ruins (the
  bare default screen 0118 built). New versions only; no before.
- **Files touched:** `docs/plans/logs/0138.md` (the owner's notes).
- **Done when:** the owner has said, per region (menu, toolbar, hierarchy, view, inspector,
  project, console, status bar), keep, change or drop; picked each View-menu arm; judged a
  look with `F11`; placed or stepped something with the trackpad alone; and answered
  whether the bare fly-through keeps its `Tab` menu and its `F2` pages.

### Phase 6: The picks, the removals, the notes and the readings
- **Owner skill:** dev
- **What:** Apply the window's notes, remove every unpicked arm and dropped region, write
  the bars against the picks, take the tip readings and write the documents.
- **Files touched:** `apps/editor/`, `apps/flythrough/src/{inspect,hud,run}/`,
  `docs/flythrough.md`, `docs/development.md`, `docs/consumer-guide.md` (the shell's seam),
  `docs/nfr.md`, `README.md` if it names the interface.
- **Done when:** the View menu holds no arm row and the picks of window 0138a are the only
  code: the inspector is every group with a search (the selection's sections are gone), the
  glance row is over the view (the status bar keeps the notice and the badge), the view takes
  the input on a click or `Tab` (no `Tab`-only mode); every region stays and the bare
  fly-through's `Tab` menu and `F2` pages are untouched; `check-budgets.mjs` exits 0;
  `the_panels_cover_the_tree` (CPU, under 1 s, exact: every entry `tree` answers is drawn by
  some panel model state reachable from the hierarchy or the search); the editor's frame
  ratio of Budgets is in `docs/nfr.md` with its machine and commit; `docs/flythrough.md`
  describes `svet-editor`, `--inspect` and the protocol's verbs from `--help`'s text.

## Data shapes

Protocol additions, tab-separated, one message per line (illustrative):

```text
scene                       -> node <id> <parent> <kind> <label> <groups,comma>   ... ok
select <id>                 -> ok            (the run marks it; `get selection` reads it)
files                       -> file <kind> <path>                                  ... ok
open <path>                 -> ok | err <field> <why>
pause | step                -> ok
```

The shell's seam (illustrative):

```rust
pub enum Cursor { Grabbed, Free }
pub trait App {
    /// A raw window event before the shell's own handling; `true` keeps it from `Input`.
    fn window_event(&mut self, window: &Window, event: &WindowEvent) -> bool { false }
    /// Asked every frame; the shell grabs or frees the cursor on a change.
    fn cursor(&self) -> Cursor { Cursor::Grabbed }
}
```

## Budgets

- **Section 2, the frame.** The bare `flythrough` runs no new code per frame. The editor's
  cost is read as a noisy ratio: main-thread frame mean and GPU frame mean of `svet-editor`
  with the view maximised against `flythrough`, same source, pose, profile and render size,
  interleaved three times each on the RTX 3080 Laptop under the perf lock; the margin is the
  spread of the three control runs. ADR-0115's guess is 0.3 to 1.0 ms CPU, under 0.3 ms GPU;
  a guess. A second reading with the panels shown at 1920 x 1080 is logged, not judged.
- **Section 3, memory.** One offscreen target at the panel's size and egui's font atlas: a
  guess of under 16 MB of VRAM, read once from the memory page.
- **Section 7, the build.** Fresh and one-line-change build times of the workspace with the
  member, one reading at the tip. A change in `svet-world` rebuilds the editor (it links the
  run), unlike 0118's inspector.
- **Section 10.** Binary size is not a goal; the two sizes are logged at Phase 1.

## Risks & open questions

- **The feature map.** If `egui-wgpu` turns on a `wgpu` feature after all, Phase 1 stops and
  ADR-0115 is re-read before any panel is built.
- **Pin coupling.** A `wgpu` bump ahead of egui takes the editor out of `default-members`
  (ADR-0115). No plan in flight bumps `wgpu`.
- **Input.** The run reads raw mouse motion; with the cursor free the hook must keep motion
  and keys from it. Phase 1's test covers keys; the motion is checked by hand in rehearsal.
- **Threading.** egui runs on the main thread inside the frame; `ThreadPlan` is unchanged.
  No clock or thread enters `Session::handle`.
- **Determinism.** Nothing under `svet-world`, `svet-sim` or `svet-entity` changes.
- **The hierarchy may be thin.** A voxel world has few named things; if `scene` answers a
  handful of nodes the owner may drop the panel at the window. That is an answer.
- **GL is gone**, so the Wayland and Vulkan path is the only one the editor needs.

### Owner questions

**Answered 2026-12-11 (owner): the recommended option (a) of all seven.** So: egui in a new
`svet-editor`; the bare fly-through keeps its `Tab` menu until the window; Plan 0073 is cut to
its file half; 0118's default screen comes with the branch; fixed regions; both input arms
built; the tester archive unchanged.

**Answered 2026-12-12 (owner, window 0138a): the editor is kept.** "Editor is great, this is
the way to go. We will iterate on it, but overall good." Every region stays (menu, toolbar,
hierarchy, view, inspector, project, console, status bar). The picks: the inspector shows
every group with a search (lost: the selection's sections); the glance row sits over the view
(lost: in the status bar); the view takes the input on a click or `Tab` (lost: `Tab` only).
The bare fly-through keeps its `Tab` menu and its `F2` pages (question 2 stays at (a), no
removal plan). The `F11` look, the trackpad and the console drew no comment of their own; the
overall verdict covers them. The iteration is the backlog's "The editor: iterate after Plan
0138".

1. **The toolkit and the shape (ADR-0115).** (a, recommended) egui panels in one process
   around the run, in a new `svet-editor`; the `flythrough` binary keeps no UI library.
   (b) Our own panels on the text overlay: no dependency, a guess of thousands of lines.
   (c) Put egui into the `flythrough` binary itself: one binary, but its goldens and the
   tester archive carry the toolkit.
2. **The bare fly-through's `Tab` menu and palette (ADR-0061).** (a, recommended) They stay
   in this plan, for testers and for a run without the editor; you answer at the window
   whether they go, and a removal is a small plan of its own because it changes the tester
   archive. (b) Remove them in Phase 6: the tester archive then ships `svet-editor`.
3. **Plan 0073.** (a, recommended) Cut to its file half (field table, file, `--settings`,
   save, reset); the text-grid settings menu is withdrawn and the editor draws the fields.
   (b) Keep 0073 whole, a second settings menu in the bare fly-through. (c) Fold the file
   half into this plan.
4. **plan-0118's default screen in the bare fly-through** (glance row, notice, badge, `F2`
   pages; built, not judged). (a, recommended) It comes with the branch and you judge it in
   Phase 5's second run. (b) Leave it out: the bare fly-through keeps main's HUD.
5. **Docking.** (a, recommended) Fixed regions with resizable edges, no docking crate.
   (b) Panels that drag to another edge or tab together: one more dependency, later.
6. **The view's input.** (a, recommended) Both arms built: a click or `Tab` enters the view,
   `Esc` or `Tab` leaves; you pick at the window. (b) `Tab` only, as today's menu key.
7. **Who gets the editor.** (a, recommended) You and the agents; the tester archive ships
   `flythrough` and the launcher as today. (b) The archive ships the editor too.

## What this plan does NOT do

- No docking, no torn-off panels, no saved layout (owner question 5).
- No file-writing editor: nothing here writes `.vox`, `.rig` or a scene file; the project
  panel opens what exists. ADR-0072's layer 5 and its placement helper stay their own plan.
- No profiler view: Tracy and the puffin dump stay (ADR-0099).
- No camera-preview inset and no world-space gizmos (the backlog's line list, M7).
- No game-agnostic editor crate: nothing under `crates/` but the shell's two hooks. A
  consumer's editor is its own app on the same seam.
- No change to the tester archive, and no Windows run.
- Structure staging and its keys are Plan 0084's.

## What this removes

- `apps/inspector` (the binary, its socket client, its child launch) and the workspace's
  `eframe` pin with `glow`, `glutin` and the GL crates: they never reach main.
- `--inspector` and the Debug page's `inspector` action.
- Plan 0118 (abandoned) and ADR-0093 (superseded), with 0118's two-window
  rehearsal runner.
- Plan 0073's menu phases (withdrawn 2026-12-11).
- In Phase 6: every View-menu arm the owner does not pick and every region the owner drops.
- Not removed, and the question each still answers: ADR-0061's `Tab` menu and palette in
  the bare fly-through ("a tester or a run without the editor changes a setting"; owner
  question 2); ADR-0009's overlay (the bare binary's HUD and the goldens).

**Knob growth:** fly-through flags +1 (`--inspect`; cap 223 to 224, raised at approval). No render settings row,
no `Lighting` or `AutoExposure` field. `svet-editor` takes the fly-through's flags and adds
none; its View-menu arms are not flags and leave in Phase 6.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-11 | orchestrator, on the recommendation | 3 | Camera paths are compiled in and have no file, so the project panel lists the folder's `.vox` and `.rig` files, then each camera path by name; `files_lists_by_kind`'s fixture loses its path file. |
| 2026-12-12 | owner, window 0138a | 6 | The done-when names the picks (every group with a search, the glance over the view, a click or `Tab`) and the three losing arms that leave; no region is dropped. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings go
> to `docs/plans/logs/0138.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the walking skeleton | dev | done but `the_scene_rect_is_the_runs_target` (soak, not run in the lane); readings in [logs/0138.md](../logs/0138.md) | a94e6391 |
| 2: the scene and the selection | dev | done (exploration: arms in the View menu) | 4dd30be0 |
| 3: the bottom and the status bar | dev | done (exploration: the glance arm in the View menu); `files_lists_by_kind` on the recommended reading of "one path", owner question in Notes | 49c1425f |
| 4: the top, the input, no wheel | dev | done (exploration: the view-input arm in the View menu); the frame reading logged, inside the noise at the lanes' load | e006a397 |
| 5: the owner's window | human | done (window 0138a, 2026-12-12): keep all regions; every group with a search, the glance over the view, a click or `Tab`; the bare fly-through keeps `Tab` and `F2` | e938c5f4 |
| 6: picks, removals, notes, readings | dev | done but the frame ratio's third pair (owed: the owner's game held the RTX); readings in [logs/0138.md](../logs/0138.md) | committed with this row |

### Notes

- Step 0 (247cfe94): main merged in; the merge left `run/hud_feed.rs` and `hud/stats.rs` over
  the 1200-line cap. Phase 1 moves the banner and queue note writers to `run/hud_notes.rs` and
  the exposure and sky rows to `hud/stats/rows.rs` (files outside Phase 1's list).
- Phase 1: the fly-through's `main` body moved to `app::main_as`, shared by `svet-editor`'s
  `main` (`main.rs` outside the list), and `tests/menu.rs`'s scan of it follows it there.
- Phase 1: the plan names "the Debug page's `inspector` action"; the branch had none to remove.
- Phase 1: `the_scene_rect_is_the_runs_target` is born `#[ignore = "soak"]` as the plan says,
  and the lane cannot run an ignored test; it waits for the orchestrator's run.

- Phase 2: `scene` ends with `end`, as `tree` and `rows` do, where the Data shapes sketch
  shows `ok`. No `select` verb: the selection is the editor's own state.
- Phase 2: `set` reads a number's value without its unit (`0.7` of `0.7 m`), so a typed field
  sends the bare number.
- Phase 2: the editor's done-when tests are in `apps/editor/tests/panel.rs`, beside Phase 1's.
  The number field replaces 0118's slider in both arms.

- Phase 3, owner question: the done-when's fixture is "one `.vox`, one `.rig` and one path",
  but camera paths are compiled in (`path.rs` `PATHS`) and have no file. Built on (a), the
  recommended: `files DIR` lists the directory's files by kind, then every camera path by name
  (`file path NAME`), and the test's fixture is a `.vox` and a `.rig` (plus a file the run
  takes no flag for, left out), answering those two rows then the six path rows. (b) a path
  file format (a plan of its own). (c) `files` lists no paths; the toolbar or the Run menu
  picks them (Phase 4).
- Phase 3: `open` restarts the run through the source switch (`run/switch.rs`, `run/mod.rs`,
  outside the list): the parsed arguments with the kind's flag replaced. `open` of a `.rig`
  (`--model`) through a switch is untested.
- Phase 3: `files` lists `materials.txt` as `materials` beside scenes and models; the plan's
  "prefabs" and "the settings file" have no flag a run takes them by, so they are not listed.
- Phase 3: the ten-action transcript was replayed by a Python socket client
  (`live/p3_replay.py`, one line and its reply at a time) for `nc`, which this box lacks.
- Phase 3: the console's single-line field gives `Tab` to egui's focus; the console takes it
  (a field break after the verb, a label completed or narrowed to the labels' shared start).
- Phase 4: the hold is one point, `run/hold.rs`: held, the server's tick takes only the steps
  asked (the accumulator untouched) and the clock moves by those ticks' periods; the frame
  still draws, flies and bakes. Verbs `pause`, `play` and a bare `step` (`step LABEL` stays a
  number's), answering `ok paused|playing TICK`.
- Phase 4: what the toolbar and the main menu hold is `flythrough::inspect::roles` (the
  toolbar's labels, the wheel's actions, the menus' groups), so the editor's source still names
  no entry; a test checks each label against the tree. The panels moved from `app.rs` to
  `chrome.rs` (no GPU state) so the `F11` test lays them out without a device.
- Phase 4: the wheel's one move in a window is the belt's slot (`FIXED_ROWS`); `belt next` and
  `belt before` are its buttons. The `F11` test reads the scene's rect,
  which `fit_scene` sizes the run's target to; the target itself is in the soak `gpu_editor`.
  The test is `the_maximized_view_is_the_window`: `check-spelling.mjs` holds identifiers to
  American spelling.
- Phase 4: `Tab` enters the view only while no egui field wants the keys (the console's
  completion keeps it).

- Phase 6: selecting a hierarchy node opens the first group it names in the every-group
  inspector and empties the search (the coordinator's simplest reading of the plan's
  silence; `Model::select`).
- Phase 6: svet-app's `Cursor` joins `check-surface.mjs`'s pins (be0468dd, a file outside the
  list); the gate came with main.
- Phase 6: two fixes found by `gpu_editor`'s first runs: the egui texture deltas cleared
  once applied (04f0608b, a debug-build panic) and the inspector's rows wrapped so the panel
  keeps its width (9e9a4d23, with `a_full_inspector_keeps_its_width`, a test outside the
  done-when).
- Phase 6: `the_scene_rect_is_the_runs_target` was written before the picks; with the glance
  row over the view (the pick) and the gizmo, it compares the scene byte for byte outside
  the top 24 rows and the bottom-left 72 x 72 square and asserts the overlays changed some
  pixel (db7ca38e). For the close review: a narrower comparison than "byte for byte" over
  the whole rect, re-derived against the pick.
- Phase 6: `--help`'s `--inspect` row names every verb (`apps/flythrough/src/inspect/mod.rs`)
  so `docs/flythrough.md` can quote it.
- Phase 6: the frame reading uses `run.json`'s p50s (it has no mean), as Phase 4 did; the
  maximised arm is a reading-only build with the view maximised from the first frame
  (`live/p6-full-arm.patch`), since the editor has no maximised start flag.

### Close triggers

- **What shipped:** `apps/editor` (`svet-editor`) with the picks of window 0138a; the
  protocol's `scene`, `files`, `open`, `pause`, `play` and bare `step`; `apps/inspector` and
  the `eframe` pin removed.
- **Public API changed:** `svet_app::App::window_event`, `svet_app::App::cursor`,
  `svet_app::Cursor` (pinned in `check-surface.mjs`).
- **Budget readings:** the editor's frame ratio, two loaded pairs in `docs/nfr.md` section 2
  (9e9a4d23), the third owed; build sizes and the feature map at Phase 1 in the readings log.
- **Gate at the tip:** db7ca38e: workspace clippy exit 0; workspace quick tier 1681 run, 1660
  passed, 21 failed (svet-script-wasm, guests pruned), 27 of 27 after `build-guests.sh`;
  doctests exit 0; fmt exit 0; deny ok; ci-cheap 20 of 20; `gpu_editor`'s soak test passed on
  lavapipe (25.1 s, shared hold). The gate tier is the close review's.
- **Outstanding `human` phases:** none.

## Followups

- The backlog's "A typed command line in the window" is taken by Phase 3's console for the
  editor; the bare fly-through's palette is owner question 2's.
- The CLAUDE.md map gains `apps/editor` at the close (the harness repository).
