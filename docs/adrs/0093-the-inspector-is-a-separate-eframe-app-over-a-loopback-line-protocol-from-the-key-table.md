# ADR-0093: The inspector is a separate eframe app over a loopback line protocol from the key table; the window keeps a glance row and a changed-only notice

> **Status:** superseded by [ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md)
> (2026-12-11; never accepted: the owner rejected the second window at Plan 0118's window 0118a.
> ADR-0115 keeps the protocol of parts 3, 4 and 6)
> **Date:** 2026-12-01
> **Related plan(s):** [Plan 0118](../plans/done/0118-the-inspector-app-beside-the-fly-through-and-the-window-trimmed-to-a-glance-row.md)
> (builds it). Rests on [ADR-0009](0009-testbed-hud-as-embedded-bitmap-font-overlay-pass.md)
> (the overlay), [ADR-0061](0061-the-apps-input-is-menu-first-a-minimal-fixed-key-set-one-overlay-menu-with-a-palette-from-one-key-table.md)
> (the menu and the key table), [ADR-0054](0054-the-tester-build-is-a-launcher-that-runs-the-flythrough-per-scene.md)
> (the tester), [ADR-0072](0072-designer-authoring-is-a-layered-text-stack-text-files-a-separate-compiler-an-optional-editor.md)
> (both workflows, line-based text), [ADR-0077](0077-frame-profiling-through-the-profiling-facade-with-puffin-behind-an-app-feature.md)
> (the `profiling` facade, puffin behind `profiler`) and
> [ADR-0099](0099-the-profilers-deep-view-is-tracy-behind-an-app-feature-and-the-window-keeps-a-stat-row-a-2-s-strip-and-a-freeze-key.md)
> (the profiler's views: Tracy is the deep view, the window keeps a stat row, a 2 s strip and
> `F3`; accepted 2026-12-01, superseding ADR-0092). It reverses none of them: see "What this
> does not reverse".
>
> **Amended 2026-12-03 (Plan 0125 names):** `glance_colour` is `glance_color`.

## Context

The owner on 2026-12-01: the fly-through's HUD is "way too much information to be readable".
The reading behind this record is
[debug-hud-and-tool-windows.md](../references/debug-hud-and-tool-windows.md): with `--hud` the
overlay shows 31 of its 45 rows, the modes line is printed three times, the banner restates
the whole state at every toggle, and the first frame's `light:` banner is 274 characters on an
80-column grid. The engines read there split the job the same way: one glance line in the
game, state where it is changed, deep tools in a second window that survives the game.

The owner picked, from that page's options: **(B) a separate inspector app**, a desktop
window with menus and panels talking to the running fly-through over a local socket, the way
Godot's editor talks to its game; a **default screen** of the crosshair, an always-on glance
row (frame ms with main and GPU) and a one-row notice when something changes; and a **banner
that names only what changed** (`shadows: off (profile: on)`) plus a small `N off profile`
badge while any setting differs from its profile. The page's other questions were not asked
and take their recommended option: the badge satisfies "every toggle shows its mode in the
window" with the full list one request away (3); `F2` cycles a few fixed pages rather than a
pick-your-rows list (5); outside testers keep the one frame row they see today (7).

Three earlier records bear on the toolkit and the boundary, and this one must say what it
changes about each:

- **ADR-0009** rejected `egui` in the fly-through for its dependency tree and its version
  coupling to `wgpu`, and gave the engine a text overlay with no UI library.
- **ADR-0061** rejected `egui` again for the menu: "the version coupling, the one cost no pin
  removes", anti-aliased triangles that end bit-exact goldens, a cursor in a mouse-look app;
  and added "if the menu outgrows text rows, the library goes into an optional app-side
  crate, never into `vxe-render`".
- **ADR-0072** made both workflows first class and ruled (owner, 2026-11-18) that every new
  text format is line-based and hand-parsed, with positions in its errors.

What the versions say today (crates.io, read 2026-12-01). `eframe` 0.37.0 (2026-10-15, MIT
OR Apache-2.0) is the newest; its `egui-winit` needs `winit ^0.30.13` and its `egui-wgpu`
needs `wgpu ^30.0`, which match the workspace's `=0.30.13` and `=30.0.1`. But eframe's `wgpu`
feature is `["wgpu_no_default_features", "egui-wgpu/default"]`, and `egui-wgpu`'s `default`
is `wgpu/default` plus `wgpu/webgl` and `wgpu/metal`: every backend. One `cargo build` of the
workspace unifies features per crate version, so an inspector on that backend would switch
the fly-through's own `wgpu` from ADR-0001's two backends to all of them. `Cargo.lock` holds no
`egui` crate; it already holds `ahash 0.8.12`, `bytemuck 1.25.2`, `parking_lot 0.12.5`,
`profiling 1.0.18`, `raw-window-handle 0.6.2`, `web-time 1.1.0`, `thiserror 2.0.21` and
`document-features 0.2.12`, which egui's tree also uses.

What the tree gives the protocol for free: `menu::entries()` is one view over
`toggles::TOGGLES` and `toggles::ACTIONS` (`apps/flythrough/src/hud/menu/entries.rs`); each
entry has a label, a group, its value in words from the same getter its HUD row uses, a kind
(a flip, a number with a step and a range in words, an action), its binds and what it needs
of the run (`needs --audio`). `flythrough --keys` already prints that tree. Plan 0073's field
table will add every `RenderSettings` leaf with a typed setter and a source
(profile, file, flag, window).

What Plan 0091 settled before this record was refreshed (ADR-0099, accepted at its close on
2026-12-01). The profiler's deep view for a person is **Tracy's viewer**, a separate C++
program fed by the fly-through's `profiler-tracy` feature on Tracy's own loopback port (8086):
the timeline of every thread, the GPU lanes, a frame graph to pause and pick from, zoom,
statistics, capture comparison, and a timeline message for every setting change, key or menu
line (`Run::say` sends each one). For an agent, the `profiler` feature's dump (`trace.json`,
`tree.txt`, `scopes_top`) stays. `puffin_viewer`, `puffin_http`, `--profiler-serve` and
`--profiler-viewer` are gone, so the version gap between `puffin_egui` (egui 0.33) and the
newest egui no longer bears on anything here. In the window, under `profiler`, the readings
page's `profiler page` entry shows one row, `frame  main  bake  gpu` in ms, coloured by its
worst figure against the budget table (`hud/stats/profiler_page.rs`, `profiler/budget.rs`, both
compiled in every build), and a state row over a frame-time strip of the last 2 s; `F3` arms a
freeze on the next frame over the line, `Left`/`Right` pick a bar. That row is shown on
request and only in a profiler build: the default window still draws the mode banner and, on
`F2`, the full stats overlay. ADR-0099's Alternative B, our own profiler view as a tab of this
inspector, lost for now and stays open only if Tracy's build or version pin binds.

## Decision

**The inspector is its own binary, `apps/inspector`, on `eframe` 0.37.0 with its `glow`
backend, pinned exactly, and it talks to a running fly-through over a loopback TCP line
protocol whose vocabulary is generated from the key table.** The fly-through keeps the
overlay of ADR-0009 and the menu of ADR-0061, and by default draws only the crosshair, one
glance row and a changed-only notice.

The parts, each with its reason:

1. **The process boundary.** The inspector is a separate process and a separate workspace
   member (`apps/inspector`, a default member so clippy, fmt and CI keep it building). Nothing
   under `crates/` changes, and the fly-through links no UI library: the toolkit's whole tree
   lives in the inspector's binary. A crash of the fly-through leaves the inspector, its log
   and its last readings on screen.
2. **The toolkit.** `eframe = "=0.37.0"` with `default-features = false` and the features
   `default_fonts`, `glow`, `wayland`, `x11`; `egui = "=0.37.0"`. The **glow** backend, not
   the wgpu one, because eframe's `wgpu` feature enables `wgpu/default` and a workspace build
   would unify those backends into the fly-through's `wgpu` (above). With glow the inspector
   shares nothing of the engine's GPU stack: no `wgpu` dependency, no feature unification, no
   `wgpu` version coupling. The `winit` coupling that ADR-0061 named remains and is bounded:
   the inspector depends on `eframe`, never on the workspace's `winit` pin, so when the engine
   bumps `winit` ahead of `egui-winit` the lockfile holds two `winit` majors for the inspector
   alone (`cargo deny`'s `multiple-versions` is `warn`) and the engine's bump never waits for
   egui. `default_fonts` brings `epaint_default_fonts`, licensed `(MIT OR Apache-2.0) AND
   OFL-1.1 AND Ubuntu-font-1.0`; `deny.toml` allows the two font licences with that reason.
   The inspector ships in no tester archive (`scripts/package-tester.sh` copies `svet-tester`
   and `flythrough` only), so the notices template is untouched.
3. **The protocol.** Loopback TCP (`127.0.0.1`, default port 8586, `0` for an ephemeral port
   printed at start), `std::net` only: no `tokio`, no `serde`, no Unix socket (Rust's `std`
   has none on Windows, and Windows is a shipped platform). One message per line, UTF-8,
   fields separated by tabs so a label with spaces (`lamp bounce`) is one field, in ADR-0072's
   layer-4 shape: line-based, hand-parsed, every error naming the field it is at
   (`err	2	no entry "lampp"; nearest: lamp, lamp bounce`). **The key table is the single
   source:** `tree` returns `menu::entries()` (group, label, kind, value, keys, range,
   availability), `get`, `flip`, `step` and `act` are the menu's own verbs on an entry, `set`
   reaches a value by the entry's own moves and errs with the states it has, and `rows PAGE`
   returns the HUD's rows of a page as the overlay would draw them. The inspector's source
   names no entry, no page and no setting: it draws what `tree` and `rows` give it, by kind. An
   agent drives the same socket with `nc` or a script; the headless truth stays `--mode-text`,
   `--keys` and `run.json`.
4. **Where the server runs.** A listener thread blocks on `accept` and `read_line` and pushes
   parsed commands into a channel; the frame loop drains the channel at the one point it
   reads input, so a `flip` over the socket is the menu's `Enter` on that entry in that frame,
   through `Entry::act`, and the notice it raises is the same row. Replies and the watched
   streams go out through a bounded channel to a writer thread; a full channel drops stream
   lines (`glance`), never a reply. The threads sleep on I/O and take no core: `ThreadPlan`
   is unchanged. The session's core (`Session::handle(line, &mut Modes, &RunView, now) ->
   replies`) is the same code with no thread, which is what the tests drive (the lockstep rule
   of `best-practices.md`, Threading).
5. **Discovery and launch.** `--inspect [ADDR]` opens the port; `--inspector` also starts the
   `inspector` binary beside the fly-through's with `--url ADDR` as a child process (as the
   tester's launcher starts the fly-through, ADR-0054), or prints why not; the Debug page gains
   an `inspector` action that does the same at run time, and the banner reads `inspector:
   listening on 127.0.0.1:8586`. A `--tester` child refuses `--inspect`: a tester's machine
   opens no port, and the tester's launcher never passes the flag.
6. **What stays in the window.** The owner judges in the window, so every state it needs is
   there: the crosshair; a glance row, always on and in every build, in ADR-0099's shape
   (`frame  main  bake  gpu` in ms, the row coloured by its worst figure against the budget
   table through the same `glance_color` and lines; whether the default row drops `bake` is
   Plan 0118's owner question); a one-row notice for 3 s naming only the entry that changed and
   its new value, with the profile's value when the entry is a profile field; a `N off
   profile` badge in a corner while any setting differs from its profile or a diagnosis
   switch is on; the menu of ADR-0061 on `Tab`; and `F2` cycling a few fixed pages (place,
   perf, light, memory), each under 15 rows. The `perf` page is the stats overlay's frame and
   GPU rows; under `profiler` ADR-0099's profiler page (its two rows and the 2 s strip) draws
   in their place while its entry is on or `F3` has armed or frozen it, and `F3` arming moves
   the cycle to `perf`. `F3`, `Left`/`Right` and the strip are ADR-0099's and unchanged. The
   modes line and the first frame's `light:` banner leave the window for the inspector's
   panels, stdout, `--mode-text` and `run.json`.
7. **What the inspector owns, and what it leaves to Tracy.** The inspector owns the run's
   state where it is changed and read: the settings (every entry of the key table, and Plan
   0073's fields when they land, by `tree`, `get`, `flip`, `step`, `set`, `act`), the scene and
   run state as text (the place row, the readings pages `rows` returns, the notices' log), and
   the line protocol that serves an agent the same verbs. It draws no profiler: no timeline,
   no frame graph with a pick or zoom, no scope tree, no counters, no freeze, no capture.
   Those are Tracy's for a person, the puffin dump's for an agent and, for "is this frame
   over", the window's row, strip and `F3` (ADR-0099). The `glance` stream stays in the
   protocol because an agent reads it with `nc` and the inspector's header shows its numbers;
   it is a figure, not a view. A setting changed over the socket goes through `Run::say` as a
   key does, so under `profiler-tracy` Tracy's timeline marks it with no code of the
   inspector's: Tracy and the inspector run side by side, the inspector as the hand on the
   settings, Tracy as the eye on the frames.

```mermaid
flowchart LR
    subgraph fly[flythrough, one process]
        T[key table: TOGGLES, ACTIONS, 0073 fields]
        M[menu: Tab, pages, palette]
        O[overlay: crosshair, glance row, notice, badge, F2 pages]
        S[inspect::Session: tree, get, flip, step, act, rows, watch]
        L[listener + writer threads]
        T --> M
        T --> S
        S -->|notice| O
        S <--> L
    end
    subgraph insp[inspector, a second process]
        C[client: lines in, lines out]
        P[panels by group and kind, readings, log]
        C --> P
    end
    L <-->|127.0.0.1:8586, one line per message| C
    A[an agent: nc, a script] <--> L
```

### What this does not reverse

- **ADR-0009 stands.** The fly-through and every crate draw text through the overlay and
  link no UI library; the goldens stay bit-exact. The library that ADR-0009 Alternative A and
  ADR-0061 Alternative B kept out of the fly-through goes where ADR-0061 said it would if ever
  taken: an app-side binary, never `svet-render`, and not even the fly-through.
- **ADR-0061 stands.** The fixed key set, the one menu, the palette, the one routing rule and
  the key table as the single source are unchanged; the inspector is a second front end over
  the same table, and every entry stays reachable in the window without it. Whether the
  window's menu later shrinks once the inspector exists is Plan 0118's owner question, not
  this record.
- **ADR-0099 and ADR-0077 stand.** Tracy behind `profiler-tracy` is the deep view and its
  own process; the puffin dump behind `profiler` is the agent's; the inspector hosts neither
  and draws no profiler view (Alternative C below). ADR-0099's stat row is the glance row's
  shape and its writer, its strip and `F3` are unchanged, and its profiler page is what the
  `perf` page shows under `profiler`. ADR-0099's Alternative B (a profiler tab here) stays
  where that record left it: open only if Tracy's build or pin binds, and then by a new ADR.
- **ADR-0054 stands.** The tester archive ships the launcher and the fly-through, no port
  and no inspector; testers see the one frame row they see today.
- **ADR-0055 and ADR-0058 stand.** The engine stays file-free and name-free; the protocol
  talks to the app's tables, never to `svet-render` by name.
- **ADR-0072's layer 5 is not this.** The editor it foresees is a view over text files; the
  inspector reads and writes a running process's state and no file. It is a seed the editor
  may grow from (the same toolkit, the same socket), not the editor.

## Consequences

### Positive

- The game window carries one row by default, and a change is read as a change, not found in
  eight rows of state. The reading's three faults (duplication, no hierarchy, a banner that
  restates) are gone from the window.
- Widgets, a mouse, resizable panels and a log, with no cursor in the fly-through and no
  change to `svet-app`; the inspector reaches every entry the menu reaches, by the same table,
  so a plan that adds an entry adds it to the inspector for free.
- One protocol serves a person and an agent: an agent flips a setting mid-run and reads the
  glance row over the socket without a restart, the owner's two-workflow aim applied to the
  testbed.
- The engine's GPU stack is untouched: no `wgpu` in the inspector, no feature unification, no
  bump held by egui's train.
- The inspector and Tracy compose without code: a setting flipped over the socket is a
  `Run::say` like a key, so a `profiler-tracy` run shows its message on Tracy's timeline.

### Negative

- **Two windows on one screen.** On the laptop and under a tiling compositor the inspector
  takes space from the window the owner judges in, and it moves the settings' full state out
  of that window. Plan 0118's owner window decides whether that trade holds.
- **A second UI toolkit in the repository**, with its own fonts, its release train and its
  crate tree in `Cargo.lock` (a guess of 20 to 35 crates new to the lockfile, read in Plan
  0118 Phase 1), two font licences in `deny.toml`, and compile time on every fresh workspace
  build.
- **A protocol is an API surface.** It is generated from the table, so it cannot miss an
  entry, but its verbs, its field order and its version line are ours to keep; a change is a
  version bump the inspector checks at `hello`.
- **An unauthenticated loopback port.** Anything on the machine can flip a setting of a run
  started with `--inspect`. Acceptable for a testbed on a developer's machine; it is why the
  flag is opt-in and refused under `--tester`, and why nothing is ever bound off loopback.
- **GL in the inspector.** The glow backend needs a working EGL or GLX on Linux and WGL on
  Windows; a machine with Vulkan and no GL cannot run the inspector (the fly-through runs
  unaffected). The owner's machines have both.
- **The window's state is terser than before.** A tester or an agent watching the screen no
  longer sees the modes line; they have `--mode-text`, stdout and the socket.
- **An always-on `gpu` figure times the GPU every frame.** The frame's pass timer runs today
  only while the HUD shows (or a reading asks for it); a glance row that is always on keeps it
  on, a timestamp resolve and read each frame. Plan 0118 reads its cost and asks the owner.
- **Three windows when profiling.** A `profiler-tracy` session with the inspector is the game,
  Tracy and the inspector on one laptop screen.

## Alternatives considered

### Alternative A: a layered in-window HUD only (the reading's option A)

Layer 0 the crosshair and the notice, layer 1 the glance row, layer 2 pages on `F2`, settings
on a menu page: no dependency, no ADR conflict, the owner in one window. This record takes
all of its layers for the window. It lost as the whole answer because the owner asked for a
desktop tool with menus and a mouse, which a text grid with no cursor cannot give, and
because its settings page is one more in-window list of the state the owner found unreadable.

### Alternative B: egui inside the fly-through (the reading's option C)

Panels and plots in the one window, Unreal's editor in miniature. It lost for the reasons
ADR-0009 and ADR-0061 recorded and this reading confirmed: egui's tree and release train in
the testbed and, through feature unification, in the engine's `wgpu`; anti-aliased triangles
over a frame whose goldens are bit-exact; a cursor in a mouse-look app; and panels over the
very frame the owner judges. It would have reversed two accepted records to do what a second
process does without touching them.

### Alternative C: the inspector hosts the profiler's view

A profiler tab in the inspector, one window fewer: first drafted as `puffin_egui` in place of
`puffin_viewer` (lost then on a version fact: `puffin_egui` 0.30.0 is on egui 0.33.3 and one
process cannot run two egui versions under one context), and since Plan 0091 as our own frame
graph, pick and zoom over this record's socket (ADR-0099 Alternative B). It lost to ADR-0099:
at the owner's window Tracy placed the stutter, zoomed and showed a setting's step without a
reload, and puffin's viewer is gone. A tab here would rebuild Tracy's frame graph, zoom and
marks before it answered one stall. It comes back only through a new ADR, if Tracy's build or
its version pin binds.

### Alternative D: eframe on its wgpu backend

The research page's natural pick, and the versions align today. It lost on the feature map:
eframe's `wgpu` feature pulls `egui-wgpu/default`, which pulls `wgpu/default`, and a
workspace build would hand every backend to the fly-through's `wgpu`, against ADR-0001. If
eframe gains a way to take `egui-wgpu` with no default features, the backend is one feature
flip in `apps/inspector/Cargo.toml` and this record's reason is gone; the process boundary
and the protocol do not depend on it.

### Alternative E: a Unix socket, or JSON over the socket

A Unix socket is the local-only idiom on Linux, but Rust's `std` has no Unix socket on
Windows, a shipped platform. JSON with `serde` gives typed messages but adds `serde_json` to
two apps for messages that are a verb and a few fields, and it breaks the owner's rule that
new text formats are line-based and hand-parsed with positions in their errors (ADR-0072,
answer 6). Loopback TCP with tab-separated lines costs no crate and reads in `nc`.

## Outcome

_(Added at acceptance if implementation falsifies something above.)_
