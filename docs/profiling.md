# Profiling the fly-through

How to find out why a frame was slow. The decisions behind it are ADR-0077 (the `profiling`
facade, a collector only behind a feature), ADR-0099 (the views: Tracy is the deep view) and
ADR-0126 (the in-editor `Profiler` dock tab in `svet-editor` beside `profiler-tracy`).
Without a profiler feature the engine's scopes compile to nothing.

| Build | For | What you get |
|---|---|---|
| `--features profiler-tracy` | a person (`flythrough` or `svet-editor`) | [Tracy](https://github.com/wolfpld/tracy): the timeline of every thread, the GPU lanes, a frame graph, statistics, a live view while you play |
| `--features profiler` | an agent, the overlay, and `svet-editor` | `--profiler-dump DIR`: a Chrome trace and a text tree of the last 240 frames, ranked by `scripts/profile-top.mjs`; `run.json`'s `scopes_top`; the HUD's `profiler page`; `svet-editor`'s in-process `Profiler` dock tab (mini-timeline, scope table, `allocs/frame`, `Export trace.json`) |

The two features exclude each other: the `profiling` facade takes one collector.

## Setup

`scripts/setup-dev.sh` installs Tracy with the other developer tools (`--dry-run` prints every
pin, `--no-tracy` skips it). Tracy alone is `scripts/install-tracy.sh`: on Linux it builds
Tracy v0.14.0 from its tagged source; on Windows it unpacks Tracy's official v0.14.0 release
archive. Either checks every download against its sha256 and installs into
`~/.local/opt/tracy-0.14.0/bin`: `tracy-profiler` (the viewer), `tracy-capture` and
`tracy-csvexport` (headless). The viewer must be v0.14.0: the client the fly-through links
speaks that version's protocol, and a viewer of another version refuses the connection.

## Tracy: a session

```sh
~/.local/opt/tracy-0.14.0/bin/tracy-profiler -a 127.0.0.1 &
cargo run --release -p flythrough --features profiler-tracy -- --source cave --glide 300 --hud
# or inside the editor:
cargo run --release -p svet-editor --features profiler-tracy -- --source ruins
```

Start the viewer first and press **Connect** (or start the fly-through first: its client keeps
the run's events until a viewer connects, on `127.0.0.1` port 8086). The capture is the
viewer's: it stays open after the fly-through exits, and **Save** in the viewer's top bar keeps
it as a `.tracy` file.

### What the window shows

- **The frame graph** (the top strip): one bar a frame, its height the frame's time. A tall
  bar is the frame to look at. The frame boundary is the fly-through's frame loop
  (`profiling::finish_frame!`).
- **The timeline**, one track a thread, each zone a scope the code names
  (`apps/flythrough/src/profiler/names.rs` says what each one does):
  - `Main thread`: the frame loop: `frame`, under it the world's sync (`mirror sync`, the slot
    stages), the light queue, the encode and the submit.
  - `svet bake`: the light bake's thread (`bake thread: step`, `light queue: ...`).
  - `svet-bake-list-<n>`, `bake open <n>`, `bake digs <n>`: the bake's standing `BatchPool`
    face-listing workers and short-lived helpers.
  - `stream <n>`: the world's stream workers (no zones of their own: the world crate is not
    instrumented; with sampling on, their samples show).
  - `gen <n>`, `world gen <n>`, `clip gen <n>`, `start-up build`, `pipelines <n>`,
    `entity icons`, `castle structure`, `structure ghost`, `castle build <n>`: loading-time
    threads.
  - Tracy's own threads (`Tracy Profiler`, `Tracy Symbol Worker`, ...) appear only with
    sampling on.
- **The GPU tracks**, `gpu` (the frame's passes, each `gpu:<pass>`) and `gpu bake` (one
  `gpu:bake` span per bake step that read its timer). They are the frame timer's readings
  placed end to end from the moment the fly-through hands them over, on the CPU's clock: one
  to three frames after the frame that drew them, so read their lengths, not their alignment
  with the CPU zones. They fill only on frames the timer runs (the HUD shown, the autopilot,
  `--report`, a `--frames` run's last 30). Tracy draws GPU zones in its own dark red; red is
  not an error.
- **Plots**: `frame ms`, each frame's wall time.
- **Messages** (the timeline's small triangles, and the Messages window): every setting
  change, `setting: <field> = <value>` (a key, the menu or a flag at start, the last marked
  `(at start)`), every line a key or the menu prints, and every budget overrun, `over: <scope>
  <ms> ms (line <ms> ms)`.

**What to ignore:** `[unknown]` ghost zones and `_RNv...` names come from call-stack sampling,
which is off unless `--profiler-tracy-sampling` turns it on (with it, sampled Rust symbols read
demangled). The driver's threads (`[vkps]`, `[vkcf]`, `flythro:disk$0`) and `gilrs` show only
with that flag too, through system tracing. wgpu's own zones sit under the engine's; they are
wgpu's validation and command recording.

### Finding why a frame was slow

1. **Pause** the live view (the viewer's pause button, or Space over the timeline) once the
   stutter has happened. The capture keeps running behind.
2. **Find the tallest frame** in the frame graph and click it: the timeline jumps to it.
3. **Zoom and pan**: mouse wheel zooms around the pointer, right-drag pans, a left-drag over
   the frame graph selects a range. Open the frame's longest zone on the `Main thread` track;
   a click opens the zone's window (its time, self time, children).
4. **Statistics** (the top bar): every zone's count, total, mean and self time over the
   capture or the selected range. Sort by total or by self to see what costs the most overall.
5. **Find zone**: pick a zone by name to see the histogram of its times and jump to its slowest
   calls. This is how a once-every-20-seconds spike is told apart from a steady cost.
6. **A setting change and the step after it**: change a setting in the running fly-through
   (the menu, or `F4` for the render profile). Its `setting: ...` message marks the moment on
   the timeline; the frame graph and `frame ms` before and after it show the change, with no
   reload.
7. **Compare** two captures (a base and a fix): save each, open one, then the viewer's
   **Compare** loads the other and draws each zone's time distribution from both.

Headless, a capture is taken without the viewer:

```sh
~/.local/opt/tracy-0.14.0/bin/tracy-capture -o run.tracy -a 127.0.0.1 -f &
target/release/flythrough --headless --level --frames 600
~/.local/opt/tracy-0.14.0/bin/tracy-csvexport run.tracy        # each zone: count, total, mean, ...
~/.local/opt/tracy-0.14.0/bin/tracy-csvexport -g run.tracy     # each GPU span
~/.local/opt/tracy-0.14.0/bin/tracy-csvexport -m run.tracy     # the messages
```

## The puffin dump, for agents

```sh
cargo run --release -p flythrough --features profiler -- --headless --level --frames 600 --profiler-dump live/dump
node scripts/profile-top.mjs live/dump                      # the hot list: scopes by self time
node scripts/profile-top.mjs live/dump --against live/dump2 # the per-scope change of a fix
```

`DIR/tree.txt` is the scope tree of the last 240 frames (calls, total, self, max, self p50 and
p99 per scope), `DIR/trace.json` a Chrome trace (Perfetto opens it), and a run with `--report`
writes `scopes_top` into `run.json`. The flags (`--profiler-dump-wgpu`, `--profiler-dump-all`,
`--profiler-freeze-at`) are in [the fly-through's guide](flythrough.md).

## The overlay in the window

The stat overlay answers "is this frame over"; the timeline is Tracy's. The window's glance
row (`frame 16.8  main 9.1  bake -  gpu 7.2 ms`, `docs/flythrough.md`) is the same row from the
HUD's own clocks in every build. Under `--features profiler` the menu's `profiler page`
(Readings) shows two rows in place of the `perf` page (`F2`'s cycle) over a frame-time strip
of the last 2 s; arming or freezing with `F3` moves the cycle to `perf`:

```
frame 19.20  main 18.70  bake 4.00  gpu 9.10 ms
profiler: live, mean of the last 60 frames, F3 freezes
```

- **The row:** the frame, the main thread's and the bake thread's outermost scopes, and the
  GPU's pass total, in ms (the mean of the last 60 frames), white under the budget line,
  yellow up to 1.5 times it, red above (`frame`, `main` and `bake` against the frame's
  16.67 ms, `gpu` against `gpu march`'s 3 ms).
- **The strip:** one bar a frame, the newest at the right; the lower red line is the frame's
  budget (16.7 ms), the upper one two frames (33.3 ms).
- **`F3` freezes on the next slow frame.** The first press arms it (the page shows, the state
  row reads `armed`); the next frame over 16.7 ms pauses the collector and holds the last 2 s,
  the pick on that frame and the row on its figures. `Left` and `Right` move the pick. A
  second `F3` while armed freezes at once; one while frozen runs again. The same entry is
  the Debug page's `profiler freeze`.

The page tells which part of the frame is over; why is Tracy's: the next step is the
`profiler-tracy` build on the same scene and Tracy's frame graph, as above.

## The in-editor Profiler tab (`svet-editor`)

`svet-editor` hosts an in-process **`Profiler` dock tab** (ADR-0126) fed through a typed
`InspectApp::profiler_snapshot` seam (zero ASCII protocol serialization). The tab starts **idle
by default** (`0` snapshot polls when closed or open-and-idle). Click the top-right
FPS/CPU/Bake/GPU timing pill in the viewport (or select `Profiler` in the bottom dock) to open
it:

```sh
cargo run --release -p svet-editor --features profiler -- --source ruins        # full CPU scope tree + allocs/frame
cargo run --release -p svet-editor --features profiler-tracy -- --source ruins  # external Tracy v0.14.0 capture
```

- **Explicit capture & spike arming:** press **`Record` / `Stop`** to start or stop a session,
  or **`Arm > 16.7 ms`** to auto-freeze on the next frame spike. Capturing bypasses the editor's
  `1 Hz` idle throttle so live frames flow continuously, and skips the click/wake transition so
  the opening frame does not record a false spike.
- **Session bar chart (up to `3,600` frames):** accumulates up to `3,600` frames (`~60 s` @ 60
  fps; full CPU/GPU scopes are retained on the latest `480` frames) and switches between
  `CPU / GPU` and per-pass `GPU Passes` modes with `16.6 ms` and `33.3 ms` budget lines. Pan,
  zoom, or drag the horizontal scrubber across the recorded session, jump to either end with
  `<<` / `>>`, click any bar to inspect/freeze that frame, and step older/newer frames with
  `Left` / `Right` (or `<` / `>`).
- **Abnormal-frame detection:** automatically flags wall-time and allocation spikes across the
  recorded session; jump between flagged outliers with **`Prev Spike`** / **`Next Spike`**.
- **Mini-timeline & GPU pass bars (left, resizable via draggable vertical splitter):** shows the
  `Main`, `svet bake`, `gpu`, and `gpu bake` tracks with hover tooltips, and horizontal GPU pass
  budget bars (including `gpu:egui`) in encode order below. Navigate the timeline with left-drag
  pan, ruler-drag range zoom, `Ctrl+Wheel` / `W,S` cursor-anchored zoom, plain wheel vertical
  track scroll, `Shift+Wheel` / `A,D` horizontal pan, double-click span to zoom-fit, and
  `0` / `Home` / `1x` reset.
- **Sortable scope hierarchy table (right):** collapsible `Hierarchy` and flat `Hot List` views
  over `Scope`, `Total ms`, `Self ms`, `% Frame`, `Calls`, and `Allocs`, with `file:line` source
  locations and `% Parent` share, plus inline `[cp]` and right-click Copy actions (`Copy scope
  name`, `Copy full path`, `Copy location`). Clicking a span in the mini-timeline expands its
  ancestors and highlights/scrolls to its row in the table (and vice versa).
- **Timeline viewport replay (`256x144` 2-tier 60 s filmstrip & `Jump viewport to frame`):** while
  recording or armed, a non-blocking triple-buffered `256x144` GPU thumbnail tap populates a
  2-tier RGB8 RAM ring covering the full `3,600`-frame (`60 s`) timeline inside `<= 110 MiB`
  (`1:1` for the newest `240` frames, `1:5` (`frame_index % 5 == 0`, `12 Hz`) up to `3,600`
  frames, max `913` thumbnails = `96.3 MiB`, allocated lazily on first capture and freed on
  `Clear`, `0` blits while idle) alongside a `3,600`-frame `FramePose` ring. Hovering or stepping
  (`Left`/`Right`, `Prev Spike`/`Next Spike`) across frozen frames resolves a crisp preview within
  `<= 4` frames (`<= 67 ms`) across the entire `60 s` timeline, updates a single reusable preview
  texture only on frame-index change, and shows coordinates, time of day, tick/op sequence and
  spike tags; frames strictly older than `3,600` show their `FramePose` with an
  `"outside 3600-frame filmstrip — click Jump viewport to frame"` note. Click **`Jump viewport
  to frame`** (or press **`J`** while frozen) to snap the live 3D camera and sun time of day to
  that frame while keeping the `Profiler` session frozen.
- **One-click export, `latest/` spike bundle & retention:** `Export trace.json` writes a
  Chrome Trace Event file (`trace.json`, Perfetto-compatible), text summary (`tree.txt`),
  `frame.png`, and `pose.json` (with exact CLI reproduction flags) into
  `live/profiles/profile-<secs>/` and atomically refreshes `live/profiles/latest/`. Armed spike
  auto-freezes and the headless `svet-inspect` `dump-profile` verb overwrite
  `live/profiles/latest/` in place without creating sibling directories. When exports under
  `live/profiles/` exceed `500 MB` or `7` days, a non-intrusive `Profiles: X MB — [Purge old]`
  toolbar chip appears and prunes older unpinned `profile-*` directories while keeping `latest/`,
  pinned exports (containing `.pinned`), and the newest 3 exports.
- **Without `--features profiler`:** the `Profiler` tab still displays live frame/CPU/bake
  clocks and all GPU `PassTimer` bars (including `gpu:egui`), alongside a banner noting that
  CPU scope trees and `allocs/frame` require `--features profiler`.

## Floating Timing HUD (`svet-editor`)

For a lightweight live glance while flying or tweaking settings without opening the bottom dock,
`svet-editor` includes an opt-in floating **Timing HUD** (off by default; zero polling and zero
overhead when hidden, persists on screen in `F11` fullscreen when enabled while keeping `F11` pure
when hidden, draggable cards with double-click header corner reset, and respecting the `1 Hz` idle
throttle when settled):

- **Toggle:** enable via `View -> Timing HUD`, the top-right `HUD` chip beside the FPS pill, or
  the top-right FPS/CPU/Bake/GPU timing pill itself.
- **Two translucent corner cards (`120`-frame filled area sparklines):**
  - **Bottom-left (`GPU time`):** `Frame` total and collapsible `>` stage groups summed from
    `FRAME_PASSES` + `"egui"` (`Sky & Atmosphere`, `March & Far`, `Lighting & GI`, `FSR 2`,
    `Post & UI`, plus `Other` for unassigned passes and `Bake GPU` when non-zero). Shows
    `GPU timestamps unavailable` cleanly on devices without `TIMESTAMP_QUERY`.
  - **Bottom-right (`CPU time`):** `Frame` (`main_ms`) and collapsible `>` render-thread CPU
    stage groups populated unconditionally in every build (`Stream & Sync`, `Bake Queue` +
    background bake thread, `Prepare`, `Encode`, `Submit & Readback`, and dimmed `Waiting`).
- **Zero-jitter tabular readouts:** numeric timing columns in `svet-editor`'s top-right pill,
  Timing HUD cards, `Profiler` scope table, and bare `flythrough`'s corner `fps_meter` are
  fixed-width and right-aligned across digit boundaries.
