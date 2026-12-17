# ADR-0115: The editor is one window: egui panels around the fly-through's run in one process, and the line protocol stays the agents' way in

> **Status:** accepted (2026-12-12, Plan 0138's close)
> **Date:** 2026-12-11
> **Related plan(s):** [Plan 0138](../plans/done/0138-one-editor-window-around-the-fly-through.md)
> (builds it). Replaces ADR-0093 (proposed, never accepted), whose protocol it keeps. Rests on
> ADR-0009, ADR-0054, ADR-0061 and ADR-0072 and reverses none of them: see "What this does not
> reverse".

## Context

ADR-0093 put the tool in a second process: `apps/inspector`, an `eframe` app on `glow`, beside
the fly-through over a loopback line protocol. Plan 0118 built it. At window 0118a
(2026-12-09) the owner judged it by eye: "totally wrong interface", "it should be a singular
app, not two separate windows", and pointed at an editor layout as the model: one window, the
view in the middle, the scene's contents on the left, the selected thing's settings on the
right, files and the log along the bottom, a main menu and a toolbar on top (the stills are in
`~/Work/svet-live-archive/owner-stills/plan-0118/`). ADR-0093 named this cost itself ("two
windows on one screen ... Plan 0118's owner window decides whether that trade holds"). It did
not hold.

One window means the panels and the engine's frame share a surface, so the toolkit meets the
engine's `wgpu`. ADR-0093 rejected that on one fact: `eframe`'s `wgpu` feature turns on
`egui-wgpu/default`, which turns on `wgpu/default`, and a workspace build would unify every
backend into the engine's `wgpu`. That fact is about `eframe`. Read in the registry on
2026-12-11: `egui-wgpu` 0.37.0 itself depends on `wgpu ^30.0` with `default-features = false`
and the features `std` and `wgsl`, both already in the workspace's set, and `egui-winit`
0.37.0 on `winit ^0.30.13` with no default features. Taken without `eframe` and without their
defaults, the two add no `wgpu` feature. Plan 0138 Phase 1 proves it with `cargo tree`.

What the tree gives: the shell hands every app the device and a target view
(`svet_app::App::frame`), the fly-through's library already renders into an offscreen target
of any size (its headless path), `svet_render` re-exports `wgpu`, and plan-0118's session core
(`Session::handle`) is the menu's own verbs on the key table with no thread in it.

Costs known today: Plan 0118 read 43 crates that the `eframe` and `glow` inspector alone
compiled, a 10.0 MB release `inspector` and a 21.5 MB release `flythrough` with `profiler`
(`live/bin` of its lane, 2026-12-09). `docs/nfr.md` section 10 lists binary size as not a
goal; section 2's frame budget is the one that binds.

## Decision

**The editor is a new app, `apps/editor` (binary `svet-editor`), that runs the fly-through's
run in its own process and draws egui panels around it in the one window.** It depends on
`egui`, `egui-winit` and `egui-wgpu` 0.37.0, pinned exactly, without `eframe` and with no
default features (`egui`: `default_fonts`; `egui-winit`: `wayland`, `x11`; `egui-wgpu`: none).
No docking crate: the layout is egui's own side, top and bottom panels, resizable, in fixed
regions.

1. **One process, one device.** `svet-editor` wraps the fly-through's app in the shell's `App`
   trait. Each frame it hands the run an offscreen target the size of the scene panel, then
   draws the panels into the surface with `egui-wgpu`'s renderer, the scene target shown as a
   registered texture at one texel per pixel. The run renders fewer pixels than the window.
2. **The seam is `svet-app`'s, and general.** The shell gains two things any app with its own
   UI needs: a raw window-event hook (the window and the event, answered "consumed" or not)
   and a cursor mode the app sets per frame (grabbed for mouse-look, free for a pointer).
   `svet-app` names no toolkit. Nothing else under `crates/` changes.
3. **The `flythrough` binary links no UI library.** It stays the runner of the headless
   tests, the goldens, the agents and the tester archive (ADR-0054), with ADR-0009's overlay.
   egui's tree is in `svet-editor` alone.
4. **The line protocol stays, in process and on the port.** Every panel action is a protocol
   line handed to `Session::handle` in process, no socket; the console panel shows each line
   and accepts typed ones. `--inspect` still opens the loopback port, on `flythrough` and on
   `svet-editor`, so an agent drives the run the owner is looking at with the same words. The
   panels are data-driven as in ADR-0093: the editor's source names no entry, group or page,
   it draws what `tree`, `scene` and `rows` answer.
5. **The view is judged whole.** One key gives the scene the whole window with the panels
   hidden, so a look is judged as the fly-through shows it.
6. **GPU code.** No WGSL of ours and no pass of ours leaves `svet-render`. The egui renderer
   is a third-party crate's `wgpu` code called from an app with the device the shell hands
   every app; it branches on no backend.

### What this does not reverse

- **ADR-0009 and ADR-0061** rejected egui *in the fly-through* (its tree in the testbed,
  anti-aliased triangles over bit-exact goldens, a cursor in a mouse-look app) and ADR-0061
  added: "if the menu outgrows text rows, the library goes into an optional app-side crate,
  never into `vxe-render`". This is that crate. The goldens are the bare binary's; the cursor
  is free only while the panels have it.
- **ADR-0054 stands.** The tester archive ships the launcher and `flythrough`, no editor and
  no port.
- **ADR-0072's layer 5 is nearer, not built.** The editor reads and changes a running
  process's state through text lines; it writes no file format of its own. A file-writing
  editor is still layer 5's own record.
- **ADR-0093's parts 3, 4 and 6 are kept** (the protocol, where the server runs, the key
  table as the single source); its parts 1, 2 and 5 (the process boundary, `eframe` on
  `glow`, the child launch) are what this record replaces.

## Consequences

### Positive
- One window in the owner's layout, with widgets, a pointer and resizable panels, and no
  second window on a laptop screen.
- A person and an agent act on one run with one vocabulary; the console teaches the words.
- Fewer crates than ADR-0093's choice: no `eframe`, `glow`, `glutin` or GL at all (a guess of
  30 to 35 crates new to the lockfile against the 43 read; Plan 0138 Phase 1 reads it).
- A setting any plan adds to the key table appears in the editor with no edit there.

### Negative
- **The editor is coupled to the engine's `wgpu` and `winit` pins.** `egui-wgpu` 0.37 needs
  `wgpu ^30`. When the engine bumps `wgpu` ahead of egui, `apps/editor` leaves
  `default-members` until egui follows, and the owner works in the bare fly-through
  meanwhile. The engine's bump never waits. ADR-0093 avoided this; one window cannot.
- **A crash of the run takes the panels with it.** The log is on stdout as well.
- **Frame cost.** egui lays out and tessellates every frame on the main thread and adds one
  render pass: a guess of 0.3 to 1.0 ms of CPU and under 0.3 ms of GPU at 1080p on the RTX
  3080 Laptop, not measured. Plan 0138 reads it as a ratio against the bare fly-through and
  the maximised view is the judged frame.
- **Binary size.** A guess of 24 to 27 MB for `svet-editor` against `flythrough`'s 21.5 MB,
  not measured; not an `nfr.md` goal, read once at Phase 1.
- **A second UI toolkit in the repository**, its fonts (the `OFL-1.1` and `Ubuntu-font-1.0`
  exception for `epaint_default_fonts` in `deny.toml`) and its release train.
- **Two front ends remain** while the bare fly-through keeps ADR-0061's menu: Plan 0138's
  owner question 2.
- **A fixed layout.** No panel is dragged to another edge or torn off.

## Alternatives considered

### Alternative A: keep two processes (ADR-0093 as built)
The engine's GPU stack untouched and a tool that survives a crash. It lost at the owner's
window, by eye, on the cost it had named. Embedding the fly-through's window in the inspector
(X11 reparenting, a shared texture across processes) would hide the seam with platform paths
Wayland does not offer and `wgpu` does not expose; each is a vendor path.

### Alternative B: our own panels on ADR-0009's overlay
No dependency and no pin coupling. It lost on what a Unity-like layout needs that a text grid
lacks: a pointer with hit testing, text fields with a caret, scrolling, a tree, drag-resized
splitters, proportional text. A guess of 3,000 to 5,000 lines of UI code of our own to reach
what the toolkit gives, against "code is a cost"; ADR-0061 already said the library comes
when the menu outgrows text rows.

### Alternative C: `eframe` on its `wgpu` backend, the run in a paint callback
The least glue. It lost twice: `eframe`'s `wgpu` feature unifies every backend into the
engine's `wgpu` (ADR-0093's Alternative D, still true of `eframe`), and `eframe` owns the
event loop, so the shell's pacing, its headless path and its adapter pick would be bypassed
for the editor alone.

Other toolkits were not weighed at length: Dear ImGui's bindings bring a C++ build, `iced`
its own renderer and `wgpu` pin, Slint licence terms (GPL-3.0 or its own) outside `deny.toml`'s
allow list. egui's tree is
already read and its pins already match.

## Outcome

2026-12-12, at Plan 0138's close. The decision held: `egui-wgpu` and `egui-winit` add no
`wgpu`, `wgpu-core`, `wgpu-hal`, `winit` or `naga` feature to the default members (Phase 1's
`cargo tree`), and the owner kept every region at window 0138a. Three guesses above read
otherwise:

- **Crates:** 55 new to the lockfile against the guess of 30 to 35; 32 of them compile for
  `svet-editor` beyond the fly-through's tree, the clipboard and image crates being optional
  entries that do not compile.
- **Binary size:** `svet-editor` 28.2 MB against the guess of 24 to 27 MB (`flythrough`
  22.4 MB), both release with `profiler`.
- **Frame cost:** not read at a usable load. Two interleaved pairs on the RTX 3080 Laptop,
  loaded, put the view-maximised editor's main-thread p50 at 1.14 and 1.00 of the bare
  fly-through's and its GPU p50 at 1.15 and 1.15, inside the control runs' spread (`docs/nfr.md`
  section 2). That GPU figure is the sum of the run's own pass timers: egui's pass has no
  timer or profiler scope, so the guess of under 0.3 ms of GPU is still unmeasured. A quiet
  re-read with that scope is in `docs/backlog.md`.
