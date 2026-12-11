# 0118: The inspector app beside the fly-through over a loopback line protocol, and the window trimmed to a glance row

> **Status:** abandoned 2026-12-11. Replaced by [Plan 0138](../0138-one-editor-window-around-the-fly-through.md)
> after the owner's verdict at window 0118a (2026-12-09): one editor window, not a second app.
> Built to Phase 5 on branch `plan-0118`, never merged; Plan 0138's lane starts from that tip.
> Approved 2026-12-01.
> **Created:** 2026-12-01
> **Milestone:** M7 in `docs/roadmap.md` (tooling: the testbed's readout and its debug views).
> Apps only: `apps/flythrough` and a new `apps/inspector`; nothing under `crates/`.
> **Related ADRs:** [ADR-0093](../../adrs/0093-the-inspector-is-a-separate-eframe-app-over-a-loopback-line-protocol-from-the-key-table.md)
> (proposed: the process boundary, eframe on glow, the line protocol from the key table, the
> window's default). Rests on [ADR-0009](../../adrs/0009-testbed-hud-as-embedded-bitmap-font-overlay-pass.md),
> [ADR-0061](../../adrs/0061-the-apps-input-is-menu-first-a-minimal-fixed-key-set-one-overlay-menu-with-a-palette-from-one-key-table.md),
> [ADR-0054](../../adrs/0054-the-tester-build-is-a-launcher-that-runs-the-flythrough-per-scene.md)
> and ADR-0092 (branch `plan-0091`), none of which it changes.
> **Source:** the owner, 2026-12-01, on [the HUD reading](../../references/debug-hud-and-tool-windows.md):
> shape (B), a separate inspector app; the default screen is the crosshair, an always-on
> glance row and a one-row notice; the banner names only what changed, with a `N off profile`
> badge. The reading's questions 3, 5 and 7 take their recommendations (the badge is enough,
> `F2` cycles fixed pages, testers see one row).
> **Starts after:** [Plan 0091](0091-the-frame-profiler-scopes-across-threads-a-gpu-lane-a-dump-for-agents-and-a-hud-ticker.md)
> has merged (its Phases 10 and 13 rewrite `hud/stats` and the banner this plan trims, and its
> `perf` page is this plan's `F2` perf page). Beside the look track, as its own lane. Its
> relation to [Plan 0073](../0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md)
> is owner question 1.
> **Amended 2026-12-01 (architect, refresh after Plan 0091):** drafted before Plan 0091 closed;
> its section of that name, after "What this plan does NOT do", re-maps the phases to ADR-0099
> and wins over the body where they differ. Three new owner questions are listed there.
>
> **Amended 2026-12-03 (Plan 0125 names):** `glance_colour` is `glance_color`.

## TL;DR

A second window. `flythrough --inspector` opens a loopback port and starts `inspector`, an
eframe app with a panel per menu group, every entry drawn by its kind (a switch, a cycle, a
number with its range, an action, a greyed one with its reason), live values, a search box,
readings pages (perf, light, memory) and a log. It speaks a tab-separated line protocol whose
words are the key table's (`tree`, `get`, `flip`, `step`, `act`, `set`, `rows`, `watch`), so an
agent drives it with `nc`. The fly-through's window drops to the owner's default: the
crosshair, one glance row (`frame 16.8  main 9.1  gpu 7.2 ms`), a one-row notice that names
only what changed (`shadows: off (profile: on)`), a corner badge `2 off profile` while any
setting is off its profile, the menu on `Tab`, and `F2` cycling four pages of under 15 rows.
The first thing seen: in the inspector, a click on `lamp` and the fly-through's window shows
`lamp off` for 3 s and nothing else; headless, `printf 'flip\tlamp\n' | nc 127.0.0.1 8586`
answers `ok	lamp	lamp off`.

## Context & problem

The reading's inventory (section 1 of the page above, from a headless run of the main
checkout's binary): with `--hud` 31 of 45 rows, 2174 characters, seven rows wider than the
80-column grid; the modes line printed three times; a banner of up to 8 rows that redraws the
whole state when one word moved; a first-frame banner of 274 characters clipped at 80. The
owner: "its way too much information to be readable". The engines read in section 2 agree on
one shape: a glance line in the game, state where it is changed, deep tools in a second
window.

What the tree gives this plan (main `ca8842d0`, 2026-12-01):

- **One table behind the menu.** `menu::entries()` (`apps/flythrough/src/hud/menu/entries.rs`)
  is a view over `toggles::TOGGLES` and `toggles::ACTIONS`: label, group (`Group::ALL`, 13
  pages), value in words from the HUD row's getter, kind (`flip`, `Number { step, range }`, an
  `Act`), binds, `Needs` with its reason. `flythrough --keys` prints the tree; `tests/toggles.rs`
  and the menu's source scan hold the keys to the table.
- **The overlay** (`svet_render::HudOverlay`, ADR-0009, ADR-0075): 80 x 45 cells at 1280 x
  720, a colour per cell, a backdrop bit, tiles. `run/frame.rs` picks what it shows: the stats
  rows, or the banner alone (`Modes::write_banner`, `hud/modes.rs`), the notice row
  (`Run::say`, `run/keys.rs`), the belt.
- **The profile's edit count exists**: `profile_row` (`cli/settings.rs`) already counts the
  fields off the profile (`profile: floor +2`); the badge is that count on its own.
- **The headless dumps for agents exist**: `--mode-text PATH` writes the first frame's banner,
  the modes line, the mode rows and the stats rows; `--keys` the tree; `run.json` the report;
  `scripts/rehearse-window.mjs` reads them. None of them is the window.
- **Plan 0091** (in progress) is rewriting `hud/stats` into a `stats: profiler` page with an
  at-a-glance row, a frame graph and a timers table, and starting `puffin_viewer` beside the
  fly-through; its `--profiler-serve` is the precedent for an opt-in loopback server.
- **No UI library in the lockfile**; `winit =0.30.13` and `wgpu =30.0.1` in the workspace
  table; `serde_json` present only transitively. ADR-0093 records the versions.

The figures it touches: `docs/nfr.md` section 2 (the frame's CPU: the server's drain each
frame, and the overlay's format cost falling with the row count) and section 7 (the build: a
new binary and its crates in the everyday build). No memory figure.

## Decision

Build ADR-0093. `apps/flythrough/src/inspect/` holds the protocol: a `Session` that answers
one line at a time over `Modes` and `RunView` (no thread, the tests' path), the `tree` and
`rows` writers over `menu::entries()` and the HUD's page writers, and a `Server` (a listener
thread, a writer thread, two channels) the frame loop drains where it reads input. A new
`apps/inspector` binary on `eframe` 0.37.0 (glow) connects, asks `tree`, and builds its panels
from the rows by group and kind; it polls `rows PAGE` for the open readings page and watches
`glance` and `notices`. The fly-through's overlay takes the owner's default. Plan 0091's
`stats: profiler` page becomes the `perf` page of the `F2` cycle, unchanged inside.

We rejected JSON and `serde` for the protocol (ADR-0093 Alternative E), eframe's wgpu backend
(Alternative D: feature unification into the engine's `wgpu`), `puffin_egui` in the inspector
(Alternative C: egui 0.33 against 0.37; owner question 3), and a mirror of the in-window menu
drawn by hand in the inspector (it would be the second copy of the settings ADR-0061 forbids:
the inspector names no entry).

## Architecture diagram

```mermaid
flowchart LR
    subgraph fly[apps/flythrough]
        KT[TOGGLES, ACTIONS, 0073's fields]
        MN[hud::menu]
        OV[overlay: crosshair, glance, notice, badge, F2 pages]
        SS[inspect::Session]
        SV[inspect::Server: listener, writer]
        FR[run/frame.rs: drains at the input point]
        KT --> MN
        KT --> SS
        SS --> OV
        SV --> FR --> SS
    end
    subgraph insp[apps/inspector]
        CL[client.rs: lines]
        TR[tree.rs: rows to groups and kinds]
        UI[ui: settings panels, readings, log, glance]
        CL --> TR --> UI
    end
    SV <-->|127.0.0.1:8586| CL
    AG[agent: nc, script] <--> SV
    MT[--mode-text, --keys, run.json] -.unchanged.- KT
```

## Implementation phases

Each phase ships as its own commit; `dev` implements all dev phases in one session. Per phase:
`node scripts/test-changed.mjs --profile quick`, clippy with and without `--features
profiler`, fmt; a phase that names a `gpu_*` binary runs it under the perf lock. At the tip:
`cargo nextest run --workspace --profile gate` under the lock, doctests, clippy, fmt, `cargo
deny check`, the doc and tier gates. Readings, the dependency lists and the window's notes go
to `docs/plans/logs/0118.md`. Phases 2 to 4 are **exploration** for the look (the inspector's
layout and the window's rows are the owner's in Phase 6); their data, protocol and text tests
are asserted as named.

### Phase 1: The walking skeleton: `--inspect`, the session, the inspector connects, flips one entry, the window shows the change
- **Owner skill:** dev
- **What:** `apps/flythrough/src/inspect/{mod.rs,session.rs,server.rs,tree.rs}`: the flag
  `--inspect [ADDR]` (default `127.0.0.1:8586`; port `0` prints the bound port as
  `inspector: listening on 127.0.0.1:PORT`), the `hello`, `tree`, `get`, `flip` and `watch
  glance` verbs, the listener and writer threads, the drain at the frame's input point (one
  call in `run/frame.rs`), a flipped entry raising the same notice a key press does. The
  `glance` line carries the frame's wall ms, the main thread's CPU ms and the GPU ms the HUD
  already computes. `apps/inspector`: `Cargo.toml` (`eframe =0.37.0`, `egui =0.37.0`, pins in
  the workspace table), `src/{main.rs,client.rs,tree.rs,ui/mod.rs}`: `--url ADDR`, a
  connection, the glance numbers at the top, one flat list of the tree's entries with a
  button per flip entry. `deny.toml` gains `OFL-1.1` and `Ubuntu-font-1.0` with the reason.
  `Cargo.toml`'s `default-members` gains `apps/inspector`. `docs/flythrough.md` gains the
  flag; `docs/development.md` gains an "Inspector" section (how to start it, the protocol's
  verbs, `nc` lines for an agent).
- **Files touched:** `Cargo.toml`, `Cargo.lock`, `deny.toml`, `apps/flythrough/Cargo.toml`,
  `apps/flythrough/src/inspect/` (new), `apps/flythrough/src/lib.rs`,
  `apps/flythrough/src/cli/mod.rs` (the flag row chained from `inspect/mod.rs`: `cli/flags.rs`
  is at 1189 of 1200 lines), `apps/flythrough/src/run/frame.rs` (one call; at 1132),
  `apps/flythrough/tests/inspect.rs` (new), `apps/inspector/` (new),
  `apps/inspector/tests/{client.rs,source.rs}` (new), `docs/flythrough.md`,
  `docs/development.md`, `.github/workflows/ci.yml` (nothing expected: the workspace build
  and clippy take the new member; the phase records it).
- **Done when:**
  - `the_tree_lists_every_entry_once` (CPU, under 1 s): `Session::handle("tree")` over a
    `Modes` at the start values yields one `entry` row per `menu::entries()` item, in tree
    order, each with its group, label, kind (`flip`, `number`, `action`), value words equal
    to `Entry::words`, binds equal to `Entry::keys`, and `needs <reason>` for an unavailable
    one; then `end`.
  - `a_flip_is_the_menus_enter` (CPU, under 1 s): `flip	lamp` answers `ok	lamp	lamp off`,
    `get	lamp` then reads `lamp off`, and the notice the session set equals what
    `toggles::press` returns for the same toggle; `flip	lampp` answers `err	2	no entry
    "lampp"; nearest: lamp, lamp bounce`; `flip` on an entry that `needs --audio` answers
    `err	2	lamp trim: needs --audio` and changes nothing; `hello	1` answers
    `ok	svet-inspect	1	flythrough	<version>` and `hello	9` answers `err	2	protocol 9;
    this fly-through speaks 1`.
  - `a_scripted_client_over_tcp` (CPU, under 2 s): a `Server` on port 0 over a `Session`
    stepped by the test (no window, no device); a `TcpStream` client sends `hello	1`,
    `tree`, `flip	lamp`, `watch	glance`, reads the replies above and, after the test feeds
    three frames of `(16.8, 9.1, 7.2)`, three `glance	16.8	9.1	7.2	59.5` lines; a second
    client connecting while the first is up is answered too; the client closing ends its
    session without a panic in the server's threads.
  - `tests/gpu_inspect.rs` (lavapipe, about 5 s: a `Frame::new` at 2.4 to 2.8 s plus 16
    frames): `flythrough --headless --level --frames 16 --inspect 127.0.0.1:0` prints its
    port; a client flips `lamp` and asks `rows	notice` on a later frame, which reads `lamp
    off`; over the 10 s line it is born `#[ignore = "soak"]` and the phase says so.
  - `apps/inspector/tests/source.rs`: no string literal in `apps/inspector/src/` equals an
    entry label, a group name or a page name of the fly-through's tables (the test reads
    `flythrough --keys`'s words from the library's `menu::entries()`, never a fixed list).
  - `apps/inspector/tests/client.rs` (CPU, under 1 s): against a fixture server (a thread
    with a listener answering a fixed `tree`), the client module yields the parsed entries
    with their kinds and values, and a `glance` line becomes the three numbers.
  - By hand, in the readings log: `cargo tree -p inspector -e normal` and the crates new to
    `Cargo.lock` (the guess is 20 to 35); `cargo deny check` exit 0; `cargo tree -p
    flythrough -e features -i wgpu` lists the same `wgpu` features with and without
    `apps/inspector` in `default-members` (the glow backend's whole reason); the fresh and
    the warm incremental build time of the everyday `cargo build` with and without the
    member (section 7's incremental line, under 10 s, must hold when the inspector is
    untouched). On the RTX, by hand: the inspector shows live glance numbers, a click on
    `lamp` shows `lamp off` in the fly-through's window.

### Phase 2: The menu's pages as the inspector's panels, data-driven (exploration)
- **Owner skill:** dev
- **What:** the protocol gains `step	LABEL	+1|-1`, `act	LABEL`, `set	LABEL	WORDS` (a
  flip or a step repeated until `get` reads the words, bounded by the cycle's length or the
  range; else `err` with the states or the range in words), `watch	notices` (every notice
  and banner text the window sets, as `notice	TEXT`), `unwatch`, and `tree` rows carry the
  number's range. The inspector draws a side bar of the groups and a panel per group: a flip
  entry as a button showing its value words (a two-state one as a checkbox), a number as a
  slider or drag value within its range (each change one `step`), an action as a button, an
  unavailable entry disabled with its reason as the tooltip, the shortcut beside the label; a
  search box filtering every group's entries by their words (the palette's rule: every word a
  case-insensitive substring); values refresh from `notices` and a `tree` every second. Plan
  0073's field table, when it has merged, joins the tree with kind `value` and a typed `set`
  (its rows carry the source: profile, file, flag, window); until then the render settings
  are the entries the table already has.
- **Files touched:** `apps/flythrough/src/inspect/{session.rs,tree.rs}`,
  `apps/flythrough/tests/inspect.rs`, `apps/inspector/src/{client.rs,tree.rs}`,
  `apps/inspector/src/ui/{settings.rs,search.rs}` (new), `apps/inspector/tests/{client.rs,tree.rs}`,
  `docs/development.md`.
- **Done when:**
  - `a_number_steps_within_its_range` (CPU): `step	dig radius	+1` answers the new words and
    the range; stepping past the range's end answers the end's words with `ok` and a `held`
    note, never past it; `set	dig radius	0.5 m` reaches it by steps and `set	dig radius	9 km`
    answers `err	3	out of range: <range words>`.
  - `set_reaches_a_cycles_state_or_names_them` (CPU): for a three-state cycle entry in the
    table (the test picks it from `menu::entries()` by kind, not by name), `set` to each state
    reads it back, and `set` to a word of no state answers `err	3	no such state; states:
    a, b, c` with the entry unchanged.
  - `an_action_runs_once` (CPU): `act` on an action with no mode answers `ok	<label>` and the
    session's action list (a test sink in place of `Run::act`) holds it once; `act` on a flip
    entry answers `err	1	flip, not act`.
  - `the_tree_becomes_panels_by_group` (inspector, CPU): a fixture `tree` of 13 groups with
    one entry of each kind yields 13 panels in tree order, the number's widget bounded by its
    range, the unavailable entry disabled with its reason, and the search `lam` leaves the
    entries whose words contain it, across groups.
  - `hud_live_tests.rs`'s walk (every row live) still passes: no HUD row changed in this phase.

### Phase 3: The readings pages, the log and the place (exploration)
- **Owner skill:** dev
- **What:** `rows	PAGE` answers the overlay's rows of a page as the window would draw them
  (`place`, `perf`, `light`, `memory`, `notice`), each `row	PAGE	N	COLOUR	TEXT`; the pages
  are the `F2` cycle's (Phase 4 defines them; this phase writes them from the stats rows that
  exist, grouped as the reading's table groups them: frame and GPU passes under `perf`, the
  light store, queue, upscaler and exposure under `light`, mirror, pool, pressure, world and
  RSS under `memory`, bytes in MB). The inspector shows a `readings` tab with the four pages
  at once (text rows in a monospace font, coloured as the overlay colours them), a sparkline
  of the last 240 `glance` frames drawn with egui's painter (no plot crate), a `log` tab of
  every `notice` with its time, and the place row (chunk, eye position, profile) in the title
  bar. `rows` is answered from the HUD's reused buffers; the page writers allocate nothing
  per call beyond the reply lines.
- **Files touched:** `apps/flythrough/src/inspect/{session.rs,rows.rs}` (new file),
  `apps/flythrough/src/hud/stats/pages.rs` (new: the page split; `stats.rs` is at 1037),
  `apps/flythrough/tests/inspect.rs`, `apps/inspector/src/ui/{readings.rs,log.rs,glance.rs}`
  (new), `apps/inspector/tests/tree.rs`.
- **Done when:**
  - `rows_of_a_page_equal_the_overlays` (CPU): for a `HudStats` fed fixed values, `rows	memory`
    equals the rows `pages::write(Page::Memory)` hands the overlay, text and colour, with
    `3221014080 B` printed as `3072 MB`; `rows	nowhere` answers `err	2	no page "nowhere";
    pages: place, perf, light, memory, notice`.
  - `the_pages_hold_every_stats_row_once` (CPU): every row the stats HUD writes today is in
    exactly one page (the test derives the row set from the writers, never a fixed list); the
    modes line is in none of them (it is `tree`'s).
  - `the_sparkline_holds_240_frames` (inspector, CPU): 300 fed `glance` lines leave the last
    240, oldest first, and the max of the window.
  - Plan 0091 Phase 6's allocation test (the HUD refresh allocates nothing per frame) passes
    with a page answered through `rows` between two refreshes.

### Phase 4: The window's default: the glance row, the changed-only notice, the badge, `F2`'s cycle (exploration)
- **Owner skill:** dev
- **What:** the owner's picks. With no change in the last 3 s the overlay holds the crosshair
  and one glance row, `frame 16.8  main 9.1  gpu 7.2 ms`, each number coloured against the
  budget table (Plan 0091's `profiler/budget.rs`). A change shows a one-row notice for 3 s
  naming the entry and its new words, and the profile's value when the entry is a profile
  field (`shadows: off (profile: on)`): the mode banner's whole line, the `look` words and the
  first frame's `light:` banner no longer draw; the first frame shows `profile floor, source
  cave` once. A badge in the top right, `N off profile`, while the profile's edit count is over
  0 or a `Diag` switch is on (`2 off profile, diag`); none otherwise. `F2` cycles `off`,
  `place`, `perf` (Plan 0091's page as it stands), `light`, `memory`, then `off`; `--hud`
  starts on `perf`; the menu's `readings` entries pick a page by name; each page under 15
  rows with the backdrop bit; `--mode-text`, `--keys`, stdout and `run.json` keep the full
  modes line and every page's rows, so `scripts/rehearse-window.mjs` and the agents' dumps
  do not change. Under `--tester` nothing changes: the one frame row, no `F2`.
- **Files touched:** `apps/flythrough/src/hud/notice.rs` (new: the changed-only text and the
  badge; `hud/modes.rs` is at 1084), `apps/flythrough/src/hud/modes.rs` (the banner's call
  only), `apps/flythrough/src/hud/stats/pages.rs`, `apps/flythrough/src/run/frame.rs`,
  `apps/flythrough/src/run/hud_lines.rs`, `apps/flythrough/src/run/keys.rs`,
  `apps/flythrough/src/toggles.rs` (the `readings` entries), `apps/flythrough/src/run/still.rs`
  (`--mode-text` keeps its content), `apps/flythrough/tests/toggles.rs`,
  `apps/flythrough/src/run/hud_live_tests.rs`, `apps/flythrough/src/hud/stats/tests.rs`,
  `docs/flythrough.md`.
- **Done when:**
  - `the_default_overlay_is_one_row` (CPU): the rows the frame gives the overlay 3.1 s after
    the start with no change are exactly one, matching `frame N.N  main N.N  gpu N.N ms`,
    plus the crosshair's cells; 0.5 s after a `lamp` flip they are that row and `lamp off`,
    and no row holds the modes line's words (`source`, `lighting`, `store read`).
  - `the_notice_names_the_profiles_value` (CPU): flipping an entry that writes a profile field
    off the profile's value gives `<label>: <value> (profile: <value>)`; flipping it back gives
    `<label>: <value>` with no parenthesis.
  - `the_badge_counts_the_edits` (CPU): one profile field edited gives the badge `1 off
    profile`; a second, `2 off profile`; `F4` to another profile keeps the count the
    `profile_row` reports; a `Diag` switch on adds `, diag`; the reset leaves no badge.
  - `f2_cycles_the_pages` (CPU): five presses walk `off, place, perf, light, memory, off`,
    the window's row count under 15 on each page, and `--hud` starts on `perf`.
  - `mode_text_keeps_the_full_dump` (CPU, the existing `still.rs` tests extended): the
    `--mode-text` file of a headless run holds the modes line and the rows of every page.
  - `tests/toggles.rs` still holds that every toggle's flip changes its row's words, and
    `hud_live_tests.rs` that every row is live, over the pages.
  - A still of the default screen and of each page on the RTX (the cave, a dig) in the
    readings log for Phase 6. No golden yet: Phase 7 writes it after the window.

### Phase 5: The tester's stance
- **Owner skill:** dev
- **What:** a `--tester` run refuses `--inspect` and `--inspector` at parse (`--tester opens no
  port`, exit 2); the launcher's `fly_args` never passes them; the archive ships no inspector
  (`scripts/package-tester.sh`'s binary list is unchanged, and the phase says so); the
  tester's one frame row is unchanged; `dist/README-TESTER.txt` is unchanged. The inspector's
  `--help` names the fly-through's flag and the pinned versions.
- **Files touched:** `apps/flythrough/src/inspect/mod.rs`, `apps/flythrough/src/cli/parse.rs`
  (one refusal), `apps/flythrough/src/cli/tests.rs` (at 1192: the case goes in
  `inspect/mod.rs`'s tests), `apps/tester/src/run.rs` (nothing expected; the test says so).
- **Done when:**
  - `a_tester_run_opens_no_port` (CPU): `--tester --inspect` and `--tester --inspector` are
    refused with the reason; Plan 0068's `fly_args` table test still passes every run's
    arguments under `--check-args`, and none of them contains `--inspect`.
  - `the_archive_lists_no_inspector`: the packaging script's binary loop names `svet-tester`
    and `flythrough` only (a CPU test over the script's text, or the existing packaging test
    if one lists the binaries; the phase names which).

### Phase 6: The owner's window
- **Owner skill:** human
- **What:** on the RTX laptop (Linux, Hyprland), the streamed cave and the outdoor hills:
  (a) the default screen (the crosshair, the glance row, a flip's notice, the badge after a
  profile edit); (b) `F2` through the four pages; (c) `--inspector`: the two windows on the
  laptop's screen and under the compositor's tiling, a flip from the inspector read in the
  fly-through's window, a number dragged, the search box, the readings tab, the log; (d) the
  in-window menu beside the inspector: which the owner reaches for, and whether the menu
  should keep every page (owner question 2); (e) what is missing, misplaced or too much.
- **Files touched:** `docs/plans/logs/0118.md` (the owner's words, the stills).
- **Done when:** the owner's words are in the readings log for (a) to (e), and owner
  questions 2 and 4 are answered there.

### Phase 7: The window's notes, the goldens and the readings
- **Owner skill:** dev
- **What:** Phase 6's notes go in. Then the goldens against the picks: `gpu_hud_golden`'s
  `tests/golden/hud.png` re-blessed on lavapipe for the default screen and the `perf` page
  (the repo's golden floor), `docs/images/hud.webp` re-shot through `scripts/shoot-images.mjs`
  with its caption in `shots.json`, `docs/flythrough.md`'s "Every toggle prints its mode"
  paragraph rewritten for the notice, the badge, the pages and the inspector. The readings
  (Budgets): the frame CPU p50 and p99 with and without `--inspect` and a watching client;
  the overlay's format cost on the default screen against the old `--hud` row set; the
  build's figures from Phase 1 confirmed at the tip.
- **Files touched:** the files Phase 6 names, `apps/flythrough/tests/gpu_hud_golden.rs`,
  `apps/flythrough/tests/golden/hud.png`, `docs/images/hud.webp`, `docs/images/shots.json`,
  `docs/flythrough.md`, `docs/development.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`,
  `docs/nfr/07-startup-and-build.md`, `docs/plans/logs/0118.md`.
- **Done when:** each note names its commit or the owner's "leave it"; `gpu_hud_golden`
  passes on lavapipe in under 10 s with the new images; `node scripts/check-images.mjs` and
  `shoot-images.mjs --check` exit 0; the readings are in the NFR files with machine, commit
  and load; the gate tier passes at the tip with and without `--features profiler`.

## Data shapes

The protocol, version 1. One message per line, fields separated by a tab, UTF-8, `\n` ends a
line; a reply's first field is its verb; an error names the 1-based field it is at.

```text
# client -> fly-through                    # fly-through -> client
hello	1                                   ok	svet-inspect	1	flythrough	0.85.0
tree                                       entry	lighting	lamp	flip	lamp on	F7	-	-
                                           entry	moving	dig radius	number	0.5 m	wheel	0.1 m..4 m	-
                                           entry	audio	lamp trim	flip	lamp trim 0 dB	-	-	needs --audio
                                           end
get	lamp                                   value	lamp	lamp on
flip	lamp                                 ok	lamp	lamp off
step	dig radius	+1                        ok	dig radius	0.6 m
set	lamp	on                                ok	lamp	lamp on
act	drop light                             ok	drop light
rows	memory                               row	memory	1	white	mirror 480 MB live, 3072 MB budget ...
                                           end
watch	glance                               glance	16.8	9.1	7.2	59.5        (one line a frame)
watch	notices                              notice	lamp off                      (as the window sets it)
flip	lampp                                err	2	no entry "lampp"; nearest: lamp, lamp bounce
```

```rust
// illustrative, apps/flythrough/src/inspect/
pub struct Session { watching: Watch, version_seen: Option<u32> }
impl Session {
    /// One line in, the reply lines out; the same code with or without the socket threads.
    pub fn handle(&mut self, line: &str, m: &mut Modes, v: &RunView, now_ms: f64, out: &mut Vec<String>);
    /// Each frame, after the drain: the watched streams for this frame.
    pub fn frame(&mut self, glance: Glance, notice: Option<&str>, out: &mut Vec<String>);
}
pub struct Server { commands: Receiver<(ClientId, String)>, replies: SyncSender<(ClientId, String)> }
pub struct Glance { pub frame_ms: f32, pub main_ms: f32, pub gpu_ms: Option<f32>, pub fps: f32 }
```

```toml
# illustrative, apps/inspector/Cargo.toml: the only member that links a UI library
[dependencies]
eframe = { workspace = true }   # "=0.37.0", default-features = false, features = ["default_fonts", "glow", "wayland", "x11"]
egui = { workspace = true }     # "=0.37.0"
```

## Budgets

- **`docs/nfr.md` section 2, the frame's CPU.** The server's cost with no client is one
  `try_recv` on an empty channel a frame (a guess: under 0.001 ms, unmeasurable against the
  run-to-run noise); with a client watching `glance` and polling one page at 4 Hz, the
  formatting and the channel sends, a guess of under 0.02 ms a frame. Read in Phase 7 on the
  level and the `--glide 300` cave, headless, RTX 3080 Laptop, quiet, `--frames 600`, three
  runs each of: no `--inspect`; `--inspect` with no client; `--inspect` with the scripted
  client watching. Under Plan 0091's feature the drain carries a scope, `inspector serve`, so
  the same reading is in the profiler's table.
- **Section 2, the overlay's own cost.** The default screen writes one row where `--hud`
  wrote 29; `format 23 us` (the HUD's self-cost row) is read before and after on the same
  pose. A figure, not a bar.
- **Section 7, the build.** The crates new to `Cargo.lock` (a guess of 20 to 35: egui,
  epaint, emath, ecolor, epaint_default_fonts, egui-winit, egui_glow, eframe, glow, glutin,
  glutin-winit and their platform crates, the font rasteriser's crates, `type-map`, `image`;
  `ahash`, `bytemuck`, `parking_lot`, `profiling`, `raw-window-handle`, `web-time`,
  `thiserror 2` and `winit 0.30.13` are already there); the fresh `cargo build` time with and
  without the member, and the warm incremental time of a one-line change in `svet-world` with
  the inspector untouched (section 7's 10 s line must hold: the inspector re-links only). Read
  in Phase 1, confirmed in Phase 7. `cargo deny check` exit 0 at every phase.
- **No memory figure moves.** The inspector is its own process; the server's buffers are the
  HUD's reused ones plus a bounded reply channel (64 lines).

## Risks & open questions

- **Feature unification.** The glow backend is chosen so the inspector adds no `wgpu`
  dependency; Phase 1 asserts the fly-through's `wgpu` feature set is the same with and
  without the member. If egui's `glow` path turns out to pull a `wgpu` feature through some
  crate, the member leaves `default-members` (built like `svet-script-wasm`, on request and
  in CI) and the plan says so; the process boundary does not move.
- **GL on the dev box.** eframe's glow backend wants EGL under Wayland. The RTX laptop has
  it; if the inspector cannot open a GL context there, Phase 1 stops and the architect reopens
  ADR-0093 Alternative D with a way to take `egui-wgpu` without `wgpu/default`.
- **The font licences.** `deny.toml` gains `OFL-1.1` and `Ubuntu-font-1.0` for
  `epaint_default_fonts` only; if `cargo deny` flags another licence in egui's tree, the phase
  stops and names it. The inspector is not in any shipped archive.
- **Threads.** Two sleeping threads (listener, writer) in the fly-through under `--inspect`
  only; `ThreadPlan` is unchanged; the session's core runs with no thread in every test, and
  `scripts/check-determinism.mjs` does not scan `apps/` (the plan touches no deterministic
  crate).
- **Protocol drift.** The vocabulary is generated, so an entry cannot be missed; the verbs
  and field order are version 1, checked at `hello`. A change bumps the version and the
  inspector's expected one in the same commit.
- **Two windows on one screen.** The owner's window (Phase 6) decides whether the trade holds
  on the laptop; if not, the inspector stays for agents and the second monitor, and the
  in-window pages carry the owner (Alternative A's layers are all built by Phase 4 anyway).
- **The HUD golden and the README's image** change with the default screen; both are
  re-blessed in Phase 7 after the window, never before.
- **File caps.** `cli/flags.rs` (1189), `cli/tests.rs` (1192), `run/frame.rs` (1132),
  `hud/modes.rs` (1084), `hud/stats.rs` (1037), `toggles.rs` (1181) sit near the 1200-line
  cap; every phase puts its code in `inspect/`, `hud/notice.rs` and `hud/stats/pages.rs` and
  leaves one call in each capped file. `scripts/check-file-size.mjs` gates it.

### Owner questions

**Answered 2026-12-01 (the owner):** 1 (a), 2 (a), 3 (a), 4 (a): every recommended option. On 2,
the owner adds: "keep but we should plan later on what to do with it as well - if we add a
separate app on top of engine - menu should be there". That is a later plan, parked in the
backlog's "The in-window menu's future beside the inspector". The questions as asked:

1. **Plan 0073 (the settings file and menu pages).** (a) **Kept and independent**
   (recommended): 0073 runs as approved, its field table and layers being exactly what the
   protocol's `value` rows need; when it merges, 0118 Phase 2's `tree` gains its rows (an
   amendment note on 0073's followups, one commit). 0118 does not wait for it. (b) Absorbed:
   0073's Phases 1, 2, 4 and 5 (the table, the file, save, the tester) move into this plan as
   Phases 2b to 2e, its Phase 3 pages are dropped and 0073 closes as superseded; this plan
   grows by four phases and waits on nothing. (c) 0073 re-scoped to the table and the file
   only, its menu pages replaced by the inspector's panels; a settings edit in the window
   would then be `F4` and the key table's entries alone.
2. **The in-window menu once the inspector exists.** (a) **Keeps every page**
   (recommended): ADR-0061 stands as accepted, the owner judges in one window on the laptop,
   and the inspector is a second front end. (b) Shrinks to the palette and the fixed keys,
   the pages living in the inspector only: a superseding ADR for part of ADR-0061, decided
   after Phase 6's window, not before.
3. **`puffin_egui` in the inspector.** (a) **No** (recommended): `puffin_viewer` stays its own
   process per ADR-0092; `puffin_egui` 0.30.0 is on egui 0.33.3 and the inspector on 0.37.0, so
   hosting it would pin the inspector two egui releases back; a flame tab is a cheap followup
   the day `puffin_egui` matches the inspector's egui. (b) Yes, now: the inspector on eframe
   0.33.3 to host it, with the viewer's window gone.
4. **The glance row's third number.** (a) **GPU** (recommended, the owner's words): `frame`,
   `main`, `gpu`. (b) Also `bake` while the bake thread is on, as ADR-0092's at-a-glance row
   has it: four numbers in the row that is always on. Answered at the window if not before.

## What this plan does NOT do

- **No remote or networked inspection.** Loopback only, no authentication, no TLS, no
  discovery beyond a printed port. A remote tool is a different ADR.
- **Nothing under `crates/`.** `svet-app` gains no cursor position (the backlog's "Mouse
  pointing and text events" entry stays), `svet-render`'s overlay gains no facility, and no
  crate names an entry, a page or a socket. If a phase finds it needs a general mechanism,
  it stops and says so; none is foreseen.
- **No gameplay**, no entity or world inspector (the scene tree, the placed things'
  parameters, the asset browser are the backlog's "A proper editor interface" entry, ADR-0072
  layer 5, over text files; this inspector is run state only).
- **No `puffin_egui`** (owner question 3) and no change to Plan 0091's views.
- **No stdout mirror.** The log tab shows the notices and the protocol's own lines; a log
  facade over the fly-through's `println!`s is a followup if the owner asks for the log.
- **No settings file**: Plan 0073's, per owner question 1.
- **No Windows run** (owner, 2026-11-15: Windows once in a while, not per plan); the inspector
  builds for Windows in CI's `cargo build --workspace`.
- **No UI goldens for the inspector**: its drawing is egui's; the tested part is the mapping
  from `tree` and `rows` to panels, and the owner's window judges the rest.
- **No pick-your-rows page** (the reading's question 5): `F2` cycles fixed pages.

### Amended 2026-12-01 (architect, refresh after Plan 0091)

This plan was drafted while Plan 0091 was in progress and named its views as ADR-0092 drew
them. Plan 0091 closed on 2026-12-01 (v0.86.0, main `b29b17af`) with
[ADR-0099](../../adrs/0099-the-profilers-deep-view-is-tracy-behind-an-app-feature-and-the-window-keeps-a-stat-row-a-2-s-strip-and-a-freeze-key.md)
accepted in place of ADR-0092, and ADR-0093 is refreshed to match. Where this section and the
body above differ, this section holds. The approval stands; nothing here changes a phase's
owner or the order.

**What Plan 0091 left in the tree** (read at `64b5a18a`):
- **Tracy is the person's deep view** behind `profiler-tracy` (`profiler/tracy.rs`, Tracy's
  port 8086, `scripts/install-tracy.sh`, `docs/profiling.md`). Every `Run::say` line goes to
  its timeline (`run/keys.rs`, `note`). `puffin_viewer`, `puffin_http`, `--profiler-serve`,
  `--profiler-viewer` and their install script are gone; `profiler` (puffin) stays for the
  dump and `scopes_top`.
- **The stat row is a page, not the default.** `hud/stats/profiler_page.rs` (compiled in every
  build, as is `profiler/budget.rs`) writes `frame  main  bake  gpu` in ms, the row coloured by
  its worst figure through `glance_color` (the overlay colours whole rows), from the
  collector's `FrameRecord`s, so only under `profiler`. It shows when the readings page's
  `profiler page` entry is on or `F3` has armed or frozen it, over a 2 s strip. `F3` is
  `profiler freeze`; `profiler dump` has no key; without the feature all three are grey.
  Golden: `gpu_hud_golden::the_profiler_page_frozen_on_a_spike` (`tests/golden/profiler_page.png`).
- **The default window is unchanged by 0091:** the mode banner, the first frame's `light:`
  banner, and `F2` toggling the full stats overlay (`hud/menu/mod.rs`; `--hud` starts it).
  So this plan's window trim (Phase 4) is **not** done; it builds on 0091's row instead of
  writing its own.
- **The pass timer runs only on some frames** (`run/frame.rs`: the HUD shown, the autopilot,
  `--report`, a lamp or fade reading, a `--frames` run's last 30). A `gpu` figure in an
  always-on row needs it on every frame.
- **Files grew:** `run/frame.rs` 1158, `cli/flags.rs` 1190, `cli/tests.rs` 1192,
  `toggles.rs` 1194, `hud/modes.rs` 1095, `hud/stats.rs` 1060 (cap 1200). The rule of "Risks:
  File caps" holds with these figures: one call per capped file, the code in new files.

**The phases, re-mapped:**

- **Phase 1 (kept, two changes).** (i) The `glance` line carries ADR-0099's figures:
  `glance	FRAME	MAIN	BAKE	GPU	FPS`, `-` for a figure absent this frame (no bake thread, the
  pass timer off), subject to owner question 5. The source in every build is the HUD's own
  clocks (the wall frame, `HudStats::cpu_ms`, the bake thread's step time the queue row
  reads, the pass total), not the collector, so the line is the same with and without a
  feature; `a_scripted_client_over_tcp` feeds `(16.8, 9.1, 4.0, 7.2)` and reads
  `glance	16.8	9.1	4.0	7.2	59.5`, and a frame fed with no bake and no pass set reads
  `glance	16.8	9.1	-	-	59.5`. (ii) The frame loop's drain carries a scope,
  `inspector serve`, with its row in `profiler/names.rs` (its source scan,
  `every_scope_budget_scope_and_counter_the_source_declares_has_a_row`, fails without one).
  `HudStats::cpu_ms` is the render thread's CPU from the frame's start to its submit; the row
  calls it `main`. Unchanged: the port 8586 (puffin's 8585 is gone, Tracy's is 8086), the
  verbs, the inspector's skeleton. Per phase, clippy runs with no feature, with
  `profiler`, and on the dev box with `profiler-tracy` (CI builds no Tracy, ADR-0099). The
  Context bullet "`--profiler-serve` is the precedent" is void: the precedent for a loopback
  opt-in is now Tracy's client, which is not ours; the server is new code either way.
- **Phase 2 (kept).** The tree carries `profiler page`, `profiler freeze` and `profiler dump`
  as it carries any entry, with `needs` and the not-built reason in a build without the
  feature (`the_tree_lists_every_entry_once` holds it by construction). One done-when added:
  `act_takes_a_dump_under_the_feature` (CPU, `required-features = ["profiler"]`, under 2 s):
  `act	profiler dump` over a session fed 10 frames answers `ok	profiler dump` and the notice
  that names the dump's directory, which then holds `tree.txt`. That is the agent's way to
  take a dump mid-run without a restart; nothing else is built for it.
- **Phase 3 (rescoped).** The `perf` page is no longer "Plan 0091's `stats: profiler` page"
  (that page, with its 240-frame graph, timers table and counters, did not survive 0091's
  Phase 13). It is: the stats overlay's frame and GPU-pass rows; under `profiler`, while the
  `profiler page` entry is on or `F3` has armed or frozen it, 0091's two rows in their place,
  as today. `rows	perf` answers the text rows only; the strip is tiles and is not sent. The
  inspector's `readings` tab draws the pages as text. **Dropped:** the 240-frame sparkline
  (`ui/glance.rs` and `the_sparkline_holds_240_frames`), on owner question 6's
  recommendation: the inspector's header shows the `glance` numbers and nothing more, because
  a frame graph is the window's strip and Tracy's (ADR-0093 part 7). The allocation done-when
  names its test: `tests/profiler.rs`'s `the_hud_refresh_allocates_nothing_over_240_frames`
  (`profiler` feature) passes with a `rows	perf` answered between two refreshes, the profiler
  page shown. `the_pages_hold_every_stats_row_once` adds: the profiler page's two rows are in
  `perf` and no other page.
- **Phase 4 (kept, built on 0091's row).** The glance row is ADR-0099's row (owner question 5
  decides `bake`), written by one function shared with the profiler page: `glance_color`,
  `frame_line_ms` and the `gpu march` line from `profiler_page.rs`, the row coloured by its
  worst figure, not per number. Its figures are Phase 1's HUD clocks in a build without the
  feature; under `profiler` while the profiler page shows, the page's collector means as
  today. The pass timer runs on every frame the glance row shows, on owner question 7's
  recommendation; Phase 1 reads its cost (below). `F2` cycles `off, place, perf, light,
  memory`; `F3` arming or freezing moves the cycle to `perf`, and `F3`, `Left`/`Right` and the
  strip keep ADR-0099's behaviour. The `profiler page` entry stays as it is (no key). Done-when
  changes: `the_default_overlay_is_one_row` matches `frame N.N  main N.N  bake N.N  gpu N.N ms`
  (or the three-figure form if question 5 goes that way), its colour the worst figure's;
  `f2_cycles_the_pages` adds that `F3` from `off` arms and shows `perf`; `hud_live_tests.rs`'s
  `F3` arming test still passes over the cycle. Files touched add `hud/stats/profiler_page.rs`
  (the shared writer), `profiler/freeze.rs` (the cycle on arm) and `docs/profiling.md` ("The
  overlay in the window").
- **Phase 5 (kept).** Nothing of 0091's changes it; Tracy ships in no archive either.
- **Phase 6 (kept, one item added).** (f) Under `--features profiler`, `F3` with the cycle: an
  armed freeze over the `perf` page, the pick, and back to the glance row. The owner answers
  questions 5 to 7 here if not before.
- **Phase 7 (kept, two changes).** `tests/golden/profiler_page.png` is re-blessed only if the
  shared writer changes its pixels, and the phase says which; `hud.png` is re-blessed as
  written. The readings add the pass timer's cost on every frame (frame CPU p50 and p99 with
  the glance row and without, the level and the `--glide 300` cave, as the plan's other
  readings), and `docs/profiling.md`'s overlay section is rewritten with the
  cycle. Under `profiler`, the `inspector serve` scope's self time in `tree.txt` is the
  server's cost as the profiler sees it.

**Lines of the body this replaces:** the header's "ADR-0092 (branch `plan-0091`)" reads
ADR-0099; Context's Plan 0091 bullet reads as above; the Decision's "Plan 0091's `stats:
profiler` page becomes the `perf` page ..., unchanged inside" reads as Phase 3 here; the
Decision's rejection of `puffin_egui` (Alternative C) reads as ADR-0093's refreshed
Alternative C; owner question 3 is moot (`puffin_viewer` is gone; the inspector draws no
profiler view, ADR-0093 part 7); "What this plan does NOT do"'s "No `puffin_egui`" reads "no
profiler view in the inspector: no timeline, frame graph, scope tree, counters or freeze
(ADR-0099)"; the Followups' flame tab reads "a profiler tab in the inspector, only through a
new ADR if Tracy's build or pin binds (ADR-0099 Alternative B)".

**Owner questions** (numbered after the four answered above):

5. **The glance row's figures, now that ADR-0099 shows four.** Question 4 was answered (a)
   `frame  main  gpu` before the owner saw ADR-0099's row at Plan 0091's Phase 12b window.
   (a) **ADR-0099's four, `frame  main  bake  gpu`** (recommended): one row shape and one
   writer for the default row and the profiler page, `bake -` while the bake thread is off;
   it is the row the owner kept at that window. (b) Three in the
   default row, as answered, and four on the profiler page: two writers, two shapes of the
   same row.
6. **The inspector's 240-frame sparkline.** (a) **Dropped** (recommended): the window's 2 s
   strip and Tracy's frame graph already draw the frames; the inspector shows the `glance`
   numbers only, and owns the settings, not the profile. (b) Kept as drafted: a third frame
   graph, cheap to draw, the only one in a build with no profiler feature.
7. **The pass timer on every frame.** Plan 0091's Phase 12 asked whether the GPU should be
   timed every frame and the question was not answered. (a) **On every frame the glance row
   shows** (recommended): the row's `gpu` is the figure the owner asked for, and Phase 1 reads
   the cost; if the frame CPU p50 rises over 0.05 ms (a guess of the line, not a reading), the
   timer runs one frame in four and the row holds the last read. (b) The timer only while a
   page, the menu or a reading asks, as today; the default row reads `gpu -` otherwise.

**Answered 2026-12-01 (owner):** 5 (a) ADR-0099's four, `frame  main  bake  gpu`, one writer;
6 (a) the sparkline dropped; 7 (a) the pass timer on every frame the glance row shows, with
the one-in-four fallback over 0.05 ms.

### Amended 2026-12-02 (owner, Far Lands review)

The owner, 2026-12-02, on [the Far Lands review](../../reviews/2026-12-02-far-lands-render-distance-and-menus-look.md)
(menu 3; its owner question "the ranked top passes and pools used of capacity", answer (a)):
the `perf` and `memory` pages take the shape of that game's debug panel, which answers "what
costs most now" and "how full is each pool" in a few rows. The backlog's "The perf and memory
pages as ranked top passes and pools used of capacity" is taken here. The approval stands; no
phase's owner or order changes, and the phases above are left as written: where they and this
section differ on the two pages' rows, this section holds. It lands in **Phase 4**, which
defines the pages; Phase 3's `rows` answers whatever the page writers give the overlay, so its
`rows_of_a_page_equal_the_overlays` holds the new rows by construction (its `3072 MB` example
stays a capacity figure), and the Data shapes' `rows	memory` line reads as below.

**The `perf` page: the five costliest GPU passes, ranked.**
- The frame's GPU passes, from the same figures the glance row's `gpu` reads (the pass timer in
  a build without the feature; the collector's means under `profiler` while the profiler page
  shows), are sorted by time, costliest first, and cut to five rows, `1  light  1.85 ms` ...;
  one row after them sums the rest, `+N others  0.41 ms`, so the five and that row add to the
  `gpu` figure. FSR 2's passes count as one `fsr2`, as the upscale row already sums them.
- The order is a reading of a window, not of one frame: the rank uses each pass's mean over the
  last 0.5 s and is re-taken twice a second, so rows do not swap every frame (stable image
  first); the times on the rows refresh as the page's other rows do.
- A frame with five passes or fewer shows them all and no `others` row.
- `--mode-text`, `--keys`, stdout and `run.json` keep every pass in its fixed order (Phase 4's
  rule that the dumps do not change holds); only the window's page and `rows	perf` rank.

**The `memory` page: each pool with a capacity as used / capacity (%).**
- A pool whose capacity the HUD knows reads `used / capacity UNIT (P %)`, bytes in MB: the
  mirror `mirror 480 / 3072 MB (16 %)`; the GPU pool `gpu pool 1504197 / 5960000 slots
  (25 %)` (live of live plus free); the light store where it reports a capacity. The
  pressure row reads `mirror pressure 92 % of 3072 MB, r_full 15 of 16`, yellow past
  `PRESSURE_HIGH` as today; any pool row turns yellow past the same 90 %.
- A figure with no fixed capacity (RSS, the world's CPU estimate, the upload) stays a plain
  figure in MB; no row invents a denominator.

**Done when (added to Phase 4's):**
- `the_perf_page_ranks_the_five_costliest_passes` (CPU): a `HudStats` fed eight passes with
  fixed times gives the `perf` page five pass rows in falling time order, then `+3 others`
  with the three smallest summed, and the six rows' times add to the `gpu` figure within
  0.01 ms; fed four passes it gives four rows in falling order and no `others` row; two FSR 2
  passes rank as one `fsr2` row with their sum.
- `the_rank_holds_for_half_a_second` (CPU, fed frames, no clock): two passes whose times cross
  every frame keep their order between two re-ranks 0.5 s of fed frame time apart, and take the
  order of their means at the re-rank.
- `the_memory_page_shows_pools_used_of_capacity` (CPU): a `HudStats` fed a mirror of
  503316480 B live in a 3221225472 B reservation and a pool of 1000 live, 3000 free slots gives
  the rows `mirror 480 / 3072 MB (16 %)` and `gpu pool 1000 / 4000 slots (25 %)`; a pressure
  of 0.922 gives `mirror pressure 92 % of 3072 MB` in yellow; the RSS row holds no `/` and no
  `%`.
- `mode_text_keeps_the_full_dump` (above) still finds every pass, in its fixed order, in the
  `--mode-text` file.
- Phase 6's window judges the two pages on the cave and the level: the owner reads the costliest
  pass and the fullest pool at a glance, and the ranked rows do not jump.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions:
> no pass list, no self-assessment. Deviations and unmet done-whens are **always** disclosed.
> Keep it shorter than `## Implementation phases`. Readings, gate counts, attempts, sweeps and
> resume notes go to the plan's readings log, `docs/plans/logs/0118.md` (started from
> `templates/readings-log.md`), and this section links it once it exists.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the walking skeleton | dev | done; readings in [logs/0118.md](../logs/0118.md) | c7dddb9a |
| 2: the menu's pages as panels | dev | done | 03dc8253 |
| 3: the readings pages, the log, the place | dev | done | 7d5c1c2b |
| 4: the window's default | dev | done (exploration) | b37f02db |
| 5: the tester's stance | dev | done | committed with this row |
| 6: the owner's window | human | not started | |
| 7: notes, goldens, readings | dev | not started | |

### Notes

_(Deviations from the plan, with the commit, stated without justification. Done-whens not
satisfiable as stated, and what was done instead. Followups noticed and not acted on. One line
each. Empty is fine.)_

- Phase 1: the session's notice is the entry's words (`lamp on`), not the line `toggles::press`
  returns (the toggle's whole HUD row); `a_flip_is_the_menus_enter` asserts the words and that
  the press line holds them. Commit: Phase 1's.
- Phase 1: the session talks to the run through a `Host` trait (`Run`, and a `Sink` over modes
  for the tests), the server has a reader thread per client beside the listener and the writer,
  the frame's one call is `Run::inspect_step` right after the input step, and the server rides
  `Flythrough` across a source switch (`run/switch.rs`, `app.rs`, `setup.rs`, `test_support.rs`,
  `cli/parse.rs` touched). Commit: Phase 1's.
- Phase 1: the flag rows sit in `inspect::sections()`, chained from `cli/settings.rs`'s
  `late_sections`, not `cli/mod.rs`; `menu::start_state` is split out of `keys_text` so the
  tests start where `--keys` does. `--inspector` (start the app) lands here too. Commit:
  Phase 1's.
- Phase 1: `apps/inspector` has a `lib.rs` (the client, the tree, the UI) for its tests, and a
  dev-dependency on `flythrough` for the source scan. `deny.toml`'s font licences are a
  `[[licenses.exceptions]]` row for `epaint_default_fonts` alone. Commit: Phase 1's.
- Phase 1: `gpu_inspect` runs `--frames 48 --pre-roll off --near 0 --coarse 0` and flips after
  the first frame (the first frame holds the start-up for seconds and the notice's 3 s lapse
  across it); about 41 s on lavapipe, born `#[ignore = "soak"]`. Commit: Phase 1's.
- Phase 1: `rows` answers the `notice` page alone (Phase 3 adds the others); `tree` carries the
  number's range from the start. Commit: Phase 1's.
- Phase 2: the verbs `step`, `set` and `act` live in a new `inspect/verbs.rs` beside
  `session.rs`; the inspector's source scan leaves out the reply words (`session::REPLIES`),
  `notice` being a page and a reply. Commit: Phase 2's.
- Phase 2: `act_takes_a_dump_under_the_feature` is a unit test in `inspect/tests.rs` (it needs
  a run, crate-private) and `.github/workflows/ci.yml`'s `profiler` test line takes
  `test(/^inspect::tests::/)` beside `binary(profiler)`; an action that sets its own notice
  keeps it over the label. Commit: Phase 2's.
- Phase 3: `hello`'s answer gains a sixth field, the pages `rows` answers
  (`place,perf,light,memory,notice`), so the inspector asks pages it does not name. Commit:
  Phase 3's.
- Phase 3: `HudStats` gains `profile` (the render profile's name), a `place` row after the
  eye's row, so the place row carries the profile; with a profile set it is in the whole dump
  too (`hud:` on stdout gains `profile NAME`). The last edit and the pad rows sit on `place`,
  the GPU passes' row on `perf`, the store and size rows on `light`. Commit: Phase 3's.
- Phase 3: `rows PAGE` refreshes the HUD's values first while the stats overlay is hidden
  (`Run::refresh_hud_stats`, the window size left out of the size row then). The allocation
  done-when writes `rows perf` through the page writer into the session's kind of reused
  buffers inside the counted frames; the reply lines' own strings are outside it. Commit:
  Phase 3's.
- Phase 3: the sparkline (`ui/glance.rs`, `the_sparkline_holds_240_frames`) is not built, per
  the 2026-12-01 amendment; `the_readings_keep_each_pages_last_answer` tests the readings
  model instead. Commit: Phase 3's.
- Phase 4: the run's side of the default screen is a new `run/window.rs` (the glance row's
  feed, the notice, the badge's count, `F2`'s cycle); `hud/notice.rs` holds the text, the
  glance accumulator and the readings entries. `run/profile.rs` (`live_settings_with`),
  `cli/settings.rs` (`profile_base`, `off_profile`), `run/mod.rs`, `run/tests.rs`,
  `run/menu_tests.rs`, `viewer.rs`, `shaders.rs`, `hud/menu/{mod.rs,entries.rs}`,
  `inspect/{mod.rs,session.rs,verbs.rs}` and `tests/gpu_inspect.rs` touched. Commit: Phase 4's.
- Phase 4: the lamp writes `lighting.lamp`, a profile field, so its notice follows the profile
  rule: `lamp: on (profile: off)` on the level (whose profile starts it off), not `lamp off`.
  `the_default_overlay_is_one_row` and `gpu_inspect` assert that form. `Host::show` takes the
  entry's label so a flip from the inspector reads as a key press does. Commit: Phase 4's.
- Phase 4: the glance row's figures are means re-taken every 15 frames (a quarter second), the
  same writer as the profiler page's first row at one decimal (the page keeps two); it is not
  drawn while the profiler page shows its own. The badge is at the glance row's right end, not
  on a row of its own; on a page the page's rows come first and the glance row under them.
  Commit: Phase 4's.
- Phase 4: the default screen keeps, beside the glance row and the notice: the shader error
  band, the model viewer's standing error (now in every overlay, the modes block being on no
  page), a path run's mode row, `--pose`'s row, the quit question and the pre-roll drain's
  `HOLD STILL`. The start's notice reads `profile floor, source cave  Tab menu, F1 keys`.
  Dropped from the window (kept in `--mode-text`'s banner): the pace row, the queue row, the
  mirror pack row, the mode banner, the upscaler's and the pan's banners. Commit: Phase 4's.
- Phase 4: the readings entries are four actions, `place page` to `memory page` (on/off from a
  new `RunView::stats`), each showing its page or turning the overlay off. The stats strip
  draws on the `perf` page only. The memory page's light store has no capacity row (the store
  reports none). Commit: Phase 4's.
- Phase 4: the pass timer runs on every frame outside `--tester` (owner question 7 (a)); the
  one-in-four fallback is not built (Phase 7 reads the cost). Commit: Phase 4's.
- Phase 4: the stills of the default screen and each page on the RTX were not taken: a
  `--still-at` composes the overlay only under the stats overlay, and the lane takes no
  window; they join Phase 6's window.
- Phase 5: the refusal is a `TESTER_REFUSAL` const in `inspect/mod.rs`, checked first in
  `cli/parse.rs`'s `check_path`; its test is `inspect::tester_tests`. The `fly_args` assertion
  (no `--inspect` in any run's flags) went into `apps/tester/tests/run.rs`'s
  `the_flythrough_accepts_every_choice`; `apps/tester/src/run.rs` is unchanged.
  `the_archive_lists_no_inspector` is a new test in `scripts/package-tester.test.mjs` over the
  script's text; `scripts/package-tester.sh` and `dist/README-TESTER.txt` are unchanged. The
  inspector's `--help` already named the flag and the pins (Phase 1). Commit: Phase 5's.
- Found at Phase 4, on Phase 1's files: `node scripts/ci-cheap.mjs` fails Budgets (`flythrough
  flags` 222 over its cap of 220: `--inspect`, `--inspector`; the plan carries no knob-growth
  line), Test clocks (8 wall-clock waits in `tests/inspect.rs` and `tests/gpu_inspect.rs`) and
  Script tests (`scripts/test-changed.test.mjs` expects no `inspector` dependent). Not acted on.
- Fix after Phase 5: the test clocks moved onto channel waits (`Server::serve_next`, a blocking
  `recv` then the drain; `gpu_inspect` reads the run's stdout with `recv`), and
  `scripts/test-changed.test.mjs` expects `inspector` among the dependents of `flythrough` and
  `svet-assets`. Budgets (`flythrough flags` 222 of 220) is left for the owner; Script tests
  still fails on it through `check-budgets.test.mjs`. Commit: the `fix(flythrough)` after
  Phase 5's.
- Taken on the recommendation (orchestrator, 2026-12-09): the lamp's notice follows the
  profile rule (`lamp: on (profile: off)`), as Phase 4 built it, not the TL;DR's `lamp off`.
- Drift: Plan 0073 is approved, not built: no field table joins `tree` (Phase 2's "when it has
  merged" clause stays open).
- Phase 1, by hand on the RTX (the inspector's window shows live glance numbers, a click on
  `lamp` shows in the fly-through's window): not taken; no window can open in this lane. It
  joins Phase 6's window.
- Rehearsal 0118a's three Phase 4 faults: `323ba379`, `e50c9e97`, `60b92d1b` (readings log).

### Close triggers

- **What shipped:**
- **Public API changed:**
- **Budget readings:**
- **Gate at the tip:**
- **Outstanding `human` phases:**

## Followups

- A flame tab in the inspector when `puffin_egui` releases against egui 0.37 (owner question 3).
- A log facade so the inspector's log tab carries the fly-through's stdout lines.
- Plan 0073's field table in `tree` (owner question 1a: one commit on 0073's merge).
- The backlog's "A proper editor interface" entry: this inspector's toolkit and socket are
  what it would start from, over ADR-0072's text files.
