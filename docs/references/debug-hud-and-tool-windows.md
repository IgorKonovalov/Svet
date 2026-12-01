# Debug HUDs and tool windows: what the fly-through shows, how engines layer it, our options

Collected 2026-12-01 after the owner's request: "research what we can do about hud. its way too
much information to be readable. maybe some of it should go to performance profiler etc, maybe
we should have an app window with menus etc. research best practices". The profiler's own views
are already being replaced under ADR-0092 (a stat overlay in the window and `puffin_viewer`
beside it, on branch `plan-0091`), and the frame-profiler reading behind it is
`docs/references/frame-profilers-in-engines.md` on the same branch. This page does not repeat
either: it covers everything else on the screen, and where the profiler's two views sit in it.
The menu's own conventions are in [in-game-menu-ux.md](in-game-menu-ux.md).

Web sources were read on 2026-12-01. Items marked **(unverified)** come from memory or a page
that did not say it outright.

## 1. What the fly-through shows today

Read from `apps/flythrough/src/hud/` (`stats.rs`, `modes.rs`, `menu/`), the
[fly-through page](../flythrough.md), and one headless run of the main checkout's debug binary
(built 2026-11-28): `flythrough --headless --frames 20 --hud --mode-text ... --still-at 19`, the
streamed cave at 1280 x 720 under the floor profile. The overlay is ADR-0009's 8 x 8 font at
scale 2: 80 columns, 45 rows.

**By default** (no `--hud`), the scene carries the crosshair and the frame-time strip, and for
3 s after the start and after every toggle (`BANNER_MS`) a banner:
- the first frame's banner: 2 rows, one of them **274 characters** (`light: live queue, bricks
  8/4096,1024,256, coarse 8/256 first, near 2 at 4096, full-first 2, budget frame:1.5, ...`),
  clipped at column 80, so 194 characters are off screen;
- the mode banner: the whole modes line wrapped to 40 columns, **8 rows** (`look face, far
  normal 4..8` / `source cave, lighting half` / ... / `exposure auto eye +0.00 EV`). A press of
  `F7` redraws all 8 rows, not the one that changed;
- a notice row (3 s) and, with entities, the belt. Under `--tester`: one `fps / frame / p99` row.

**With `--hud` (`F2`)**: **29 HUD rows plus the 2 banner rows, 31 of 45 rows** (about 70 % of
the frame's height), 2174 characters, 7 rows wider than 80 columns and cut off at the right
edge, the widest 406. The still shows them over the scene with no backdrop, white and yellow on
a bright wall. The rows, grouped:

| Group | Rows | Example | Who needs it | How often |
|---|---|---|---|---|
| Frame | 4 | `fps 7.5  frame mean 132.97 p50 ... max ...`, `cpu`, `pace`, `gpu march ... hud` | owner (is it smooth), developer, tester | glance, always |
| GPU passes | 1 (17 numbers) | `gpu sky transmittance 0.00 ... exposure 0.22 ms` | developer chasing perf | inspect, during a perf task |
| Light store and queue | 2 | `lights 829532 samples, 138 probes live, store 424 4.2 MB ...` then the whole modes line again; `in view: 125 waiting ... step 197.00 ms ...` | developer of the light, agent | inspect |
| Upscaler and exposure | 3 | `fsr2 8.20 ms, 853x480 to 1280x720`; `exposure auto eye +2.00 EV scene -4.5 EV ...` | owner judging the look, developer | inspect |
| Settings (the modes) | 9 | `profile: floor`, `look ...`, `source cave, lighting half, ...`, `queue ...`, `cutaway ...`, `lights 1/16 ...`, `clear box ...`, `mirror pack workers` | owner (what am I looking at), agent | after a change; otherwise never |
| Memory and streaming | 8 | `mirror 502945580 B live ...`, `mirror pressure 0.620 of 3221014080 B`, `world 17077 full + 40700 lod chunks`, `cpu bytes ...`, `rss ...`, `world sample ... call 42.294 ms` | developer of storage and streaming | inspect, rare |
| Place and last edit | 2 | `no edit yet`, `chunk 0 0 0, fly at x 32.5 y 32.5 z 32.5 (voxels)` | owner (report a spot), tester, agent | on demand |
| HUD self-cost | 1 | `format 23 us` | developer of the HUD | almost never |

**Three readability faults** beside the sheer count:
1. **Duplication.** The modes line (`source cave, lighting half, store read normal, ...`,
   about 200 characters) is printed three times with `--hud`: at the end of the `lights` row,
   as a settings row, and in the banner. The queue's words appear in the banner, the `in view`
   row and the `queue` row.
2. **No hierarchy.** Every row has the same weight, colour (white or yellow) and font; the
   frame time (glance) sits beside `format 23 us` (never). Raw byte counts
   (`3221014080 B`) need counting digits.
3. **The banner restates state instead of reporting a change.** Toggling one entry shows all
   modes, so the eye has to find the one word that moved.

The menu (ADR-0061, Plan 0080): 14 groups and about 100 entries (`flythrough --keys`; the
`debug` page alone has 23), drawn as an 80 x 45 panel with live values and a palette. It already
shows every setting's value where it is changed; that is the place the settings rows belong.

## 2. How others layer it

**Unreal.** A viewport's **Show** menu toggles what is drawn by category (Lighting, Post
Processing, Visualize, Developer, ...)
(<https://dev.epicgames.com/documentation/en-us/unreal-engine/viewport-show-flags-in-unreal-engine>).
The **Outliner** is a tree of the level and **Details** shows the selected item's properties,
with a search box; the **Output Log** and the command console sit in the bottom bar
(<https://dev.epicgames.com/documentation/en-us/unreal-engine/unreal-editor-interface>). Console
variables are registered names, typed or loaded from `ConsoleVariables.ini`, with a Console
Variables Editor panel
(<https://dev.epicgames.com/documentation/en-us/unreal-engine/console-variables-cplusplus-in-unreal-engine>).
Stats are opt-in per group (`stat unit`, `stat gpu`), never all at once
(<https://dev.epicgames.com/documentation/unreal-engine/stat-commands-in-unreal-engine>). **Play
In Editor** runs in the editor's viewport (default), a new editor window, or a **standalone
process** outside the editor
(<https://dev.epicgames.com/documentation/en-us/unreal-engine/play-in-editor-settings-in-unreal-engine>).
The lesson: settings and logs live in panels, the viewport carries only what was asked for.

**Godot 4.** "The game always runs in a separate process, no matter the embedding mode used";
since 4.4 the editor's **Game** workspace embeds that window (floating by default) and adds
pause, frame advance, speed and a camera override
(<https://docs.godotengine.org/en/stable/tutorials/editor/game_embedding.html>,
<https://godotengine.org/releases/4.4>). While the game runs the Scene dock gains a **Remote**
tab that inspects and edits the live nodes
(<https://docs.godotengine.org/en/stable/tutorials/scripting/debug/overview_of_debugging_tools.html>),
and the Debugger panel holds Profiler, Visual Profiler, **Monitors** (graphs recorded even
while the tab is closed) and Video RAM
(<https://docs.godotengine.org/en/stable/tutorials/scripting/debug/debugger_panel.html>). The
lesson: the game's window carries no debug UI at all; everything streams to the editor.

**Minecraft (Java).** F3 is the one dense text screen (coordinates, biome, FPS, memory,
system), with graph sub-pages on `F3+1` (profiler pie), `F3+2` (FPS and TPS), `F3+3`
(network); since 1.21.9 **`F3+F6` opens a debug options menu where each entry is set to Off,
In Overlay or Always** (<https://minecraft.wiki/w/Debug_screen>). World overlays are separate
toggles: `F3+B` hitboxes, `F3+G` chunk borders (<https://minecraft.wiki/w/Debug_hotkey>). The
lesson: after years of one wall of text, Mojang let the player pick rows, and added an
"always" tier for the few kept on screen.

**Voxel games.** Luanti's `F5` cycles off, debug info, info plus a profiler graph, info plus
wireframe; `F6` cycles profiler pages "only useful for developers"
(<https://docs.luanti.org/for-creators/debug/>). A cycle of a few fixed layers, not one wall.
Teardown's and Veloren's debug views have no page we could find **(unverified)**.

**Immediate-mode tool UIs.** Dear ImGui's stated aim is "content creation tools and
visualization / debug tools", for programmers, not end-user UI; its `docking` branch adds
dockable panels and multi-viewports (panels torn out into OS windows)
(<https://github.com/ocornut/imgui>). In Rust, egui is the same idea
(<https://github.com/emilk/egui>; 0.37.0, MIT OR Apache-2.0); `egui-wgpu 0.37.0` needs
`wgpu ^30.0` and `egui-winit 0.37.0` needs `winit ^0.30.13`, which match our pins today (read
from crates.io's API). `bevy-inspector-egui` gives a world inspector (entities, resources,
assets) as a plugin (<https://github.com/jakobhellermann/bevy-inspector-egui>); the Bevy editor
prototypes repo was archived 2026-04-16 with the work moved into Bevy and the community
(<https://github.com/bevyengine/bevy_editor_prototypes>); Bevy's FPS overlay is a dev-tools
plugin "not for shipped games" (<https://bevy.org/examples/dev-tools/fps-overlay/>). Separate
tool windows attached to a running process are the norm for profilers and capture tools: Tracy
is "remote telemetry" (<https://github.com/wolfpld/tracy>), RenderDoc attaches to a launched
process **(unverified page)**, and ADR-0092 picks `puffin_viewer` on the same pattern.

**HUD design guidance.** Fagerholt and Lorentzon's thesis sorts game UI on two axes (in the
fiction or not, in the 3D space or not) into diegetic, non-diegetic, spatial and meta
(<https://publications.lib.chalmers.se/records/fulltext/111921.pdf>; summary at
<https://gamedeveloper.com/design/user-interface-design-in-video-games>). A debug HUD is
non-diegetic by nature; the spatial kind (labels on the world, chunk borders, light gizmos) is
the debug overlay that answers "where" questions; Peacocke et al. found the best placement
depends on the item (ammo read best diegetic or spatial, health best on the HUD)
(<https://www.yorku.ca/mack/ec2018.html>). Nielsen's
**progressive disclosure**: show the few frequently needed items first, reveal the specialised
ones on request, and keep to **two levels**, because "users often get lost" beyond
(<https://www.nngroup.com/articles/progressive-disclosure/>). Glance versus inspect: a glance
item is read in under a second without stopping (a number with a colour against a line); an
inspect item is read with the game paused or the camera still, and belongs on a page the
reader opens for it.

**The common pattern**, from all of the above:
1. **One glance line, always or one key away**: frame time against a budget, little else.
2. **Opt-in pages by topic**, one at a time (Unreal's stat groups, Minecraft's sub-pages,
   Luanti's cycle), never all at once.
3. **State (settings) lives where it is changed** (a panel or menu), not on the HUD; the HUD
   reports a *change* briefly.
4. **Deep tools go to a second window** (Insights, Godot's debugger, Tracy, puffin_viewer),
   which also survives the game's crash and leaves the game's frame clean.

## 3. Options for this engine

Constraints: the engine knows no gameplay and the HUD is the testbed's, not the engine's (the
overlay draws rows it is handed, ADR-0009); [ADR-0001](../adrs/0001-rust-library-workspace-wgpu-compute-ray-marching.md)
renders by compute with ADR-0009's own text overlay and no UI library; dependencies are a cost
(exact pins, `cargo deny`); every toggle shows its mode in the window and the owner judges in
the window (the owner's rules, [flythrough.md](../flythrough.md) "Every toggle prints its mode");
the tester build ([ADR-0054](../adrs/0054-the-tester-build-is-a-launcher-that-runs-the-flythrough-per-scene.md))
ships to outside testers; agents read `--mode-text`, `run.json` and stdout, not the screen.

### (A) A layered in-window HUD on the overlay we have

What moves where:
- **Layer 0, default**: crosshair, and a **change notice** that names only the entry that
  changed and its new value (`lamp off`, 1 row, 3 s), replacing the 8-row mode banner. A
  small corner badge while any setting is off its profile (`3 off profile`) or a diagnosis
  switch is on (`diag: queue freeze`), so the window never hides a non-default state.
- **Layer 1, `F2`**: ADR-0092's at-a-glance row (frame, main, bake, GPU in ms, coloured against
  the budget table) plus one row of place (`chunk`, eye position, profile name). 2 to 3 rows.
- **Layer 2, `F2` cycles or the menu picks**: one page at a time, each under 15 rows with a
  dim backdrop: *perf* (ADR-0092's stat overlay: graph, timers, counters), *light* (store,
  queue, exposure, upscaler sizes), *memory and streaming* (mirror, pool, pressure, world,
  RSS in MB). A `readings` group entry lets the owner pin rows Minecraft-style, if wanted.
- **Settings leave the HUD**: a menu page `current settings` lists every value with the ones
  off the profile marked, generated from ADR-0061's key table and ADR-0058's field table. The
  first-frame `light:` banner becomes that page's queue section. The full modes line stays in
  stdout, `--mode-text` and `run.json` for agents.
- **Deep perf** goes to `puffin_viewer` per ADR-0092.

Gains: no dependency, no ADR conflict (ADR-0009, ADR-0061 and ADR-0092 all stand), goldens
stay bit-exact, the tester build is untouched (it already shows one row), and the owner keeps
judging in one window. Costs: apps-only work in `apps/flythrough/src/hud/` and `menu/`; at most
a backdrop cell bit in `svet-render`'s overlay, which ADR-0061 already allows. Text-only:
no plots beyond the strip, no mouse. An ADR is warranted (it reverses the "banner shows the
whole line" convention and the `--hud` row set).

### (B) A separate inspector app beside the fly-through, over a local socket

What moves where: a new app (`apps/inspector`), an OS window with a menu bar and panels:
settings (the menu's tree with live values, as widgets), readings, the log (stdout's lines),
and a launcher for `puffin_viewer`. The fly-through opens a loopback port under a feature
(as ADR-0092's `--profiler-serve` does) and speaks a **line protocol in the key table's
words**: `get`, `set <entry> <value>`, `tree` (what `--keys` prints), and a stream of the HUD's
rows and notices. The fly-through keeps layer 0 and 1 of (A).

Gains: real widgets, mouse, resizable panels, and the game's frame clean, Godot's model; a
text protocol an agent can drive as well as a person (the owner's human-and-agent aim); a
crash of the game leaves the inspector and its log up. Costs: a GUI toolkit in the workspace
for the new app only: `eframe` (egui) is the natural pick; on its glow backend it adds no
second `wgpu`, on its wgpu backend it couples to our `wgpu` pin as ADR-0061 Alternative B
feared (aligned today at `wgpu 30`). A socket server, a protocol and its tests; the tester
build would not ship it, so testers see (A)'s layers anyway. Two windows on one screen is
awkward on a laptop and under a tiling compositor, and it moves settings out of the window
the owner judges in. Needs an ADR (a new app, a new dependency tree, an apps-side protocol);
it does not touch `crates/`.

### (C) A dockable in-window UI (egui) with menus and panels

What moves where: `egui-wgpu` and `egui-winit` in the fly-through, drawn after the overlay; a
menu bar, a settings panel, a stats panel with plots, docked at the frame's edges or floating;
`puffin_egui` could even show the flame view inside (ADR-0092 Alternative D).

Gains: the richest single-window experience, Unreal's editor in miniature; plots and sliders
for free. Costs: it reverses ADR-0009 Alternative A and ADR-0061 Alternative B, both rejected
for egui's tree and its version coupling to `wgpu` and `winit`; a mouse cursor in a
mouse-look app (`svet_app::Input` reports no position today); anti-aliased triangles in the
frame, so goldens with a panel open stop being bit-exact; panels cover the scene the owner
judges; and egui would reach the tester build unless feature-gated. Needs an ADR superseding
parts of ADR-0009 and ADR-0061.

## 4. Recommendation

**(A) now; (B) only if (A)'s pages still leave the owner reaching for a mouse.** The fault the
owner named is density, and the reading above says density is fixed by layering and by moving
state to where it is changed, not by a toolkit: 31 rows become 1 to 3 by default, a page of
under 15 on request, and the settings move to a menu page that already exists in shape. (A)
pairs with ADR-0092 without overlap (its stat overlay *is* layer 2's perf page) and costs no
dependency. (B) is the right second step if the owner wants a desktop tool with menus: it
keeps the game window clean and gives agents a protocol, and its toolkit stays out of the
engine and the tester. (C) loses to both: it re-opens two settled rejections to put panels
over the very frame the owner judges.

A cheap first cut inside (A), before any ADR: remove the duplicates (the modes line on the
`lights` row, the queue words on `in view`), print bytes in MB, and make the banner name only
the changed entry.

## 5. Owner questions that decide it

1. **Default screen**: nothing but the crosshair and a change notice, or the one glance row
   always on?
2. **The banner**: only the entry you changed (`lamp off`), or the whole state as today?
3. **Off-profile badge**: is a one-row `3 off profile` corner mark enough of "every toggle
   shows its mode in the window", with the full list one menu page away?
4. **A second window**: do you want a desktop app with a menu bar and mouse beside the game
   (B), or does every look and setting question stay in the one window you judge in?
5. **Pages**: a fixed cycle on `F2` (perf, light, memory), or a pick-your-rows page like
   Minecraft's `F3+F6`?
6. **The mouse**: is a cursor in the fly-through (needed by C, wanted by B's inspector only)
   acceptable at all?
7. **Testers**: should outside testers ever see more than the one frame row?
