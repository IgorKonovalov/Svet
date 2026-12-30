# The fly-through: keys, modes and workflows

The fly-through (`apps/flythrough`) is the engine's testbed. The sources of truth for every bind
and flag are the code:

- `flythrough --help` prints every flag and default directly from the parser table
  (`apps/flythrough/src/cli/table.rs`).
- `flythrough --keys` prints every fixed key, shortcut and menu entry with its start value from
  `apps/flythrough/src/toggles.rs`.
- `flythrough --check-args ...` validates flags and exits without opening a window.
- `flythrough --library` lists the entity library (parts, size, pool bytes, clips or errors).

```sh
cargo run --release -p flythrough                       # the streamed cave
cargo run --release -p flythrough -- --level            # the bounded level
cargo run --release -p flythrough -- --source showcase  # the showcase cavern
cargo run --release -p flythrough -- --source crystals  # the endless seven-hue crystal cave
cargo run --release -p flythrough -- --source outdoor --time 12:00
cargo run --release -p flythrough -- --source beach --shot shore
cargo run --release -p flythrough -- --source mountains --shot lake --time 08:00
cargo run --release -p flythrough -- --source nepal --shot tarn --time 09:00
cargo run --release -p flythrough -- --help             # every flag and default
```

## HUD and overlays

In a window, the default view shows the crosshair, one glance row at the top
(`frame 16.8  main 9.1  bake -  gpu 7.2 ms`, quarter-second means coloured against budget;
`N off profile` and `, diag` badges on the right when off profile or debugging), and a bottom-left
frame meter (`62 fps  max 21.4 ms  avg 58 fps`: 1 s fps, 5 s max frame, 30 s average). A
`--headless` run draws no frame meter so stills, goldens and README images stay clean.

Any toggle prints to stdout and displays a single notice row for 3 s (`bloom: off (profile: 3)`
when off profile). The first 3 s show `profile floor, source cave  Tab menu,
F1 keys`. `F2` cycles stats pages (`off`, `place`, `perf`, `light`, `memory`, `off`): `perf` ranks
the five costliest GPU passes (`+N others` for the rest) and `memory` shows pool usage against
capacity.

## Keys

Keys are deliberately few (ADR-0061): fixed controls, a handful of shortcuts, and everything else
in the searchable `Tab` menu. `F1` opens the Keys page; `flythrough --keys` prints the full tree.

### In the settings drawer (`Tab`) and asset palette (`B` / `` ` ``)

Opening `Tab` or `B` / `` ` `` unlocks the OS cursor (`Cursor::Free`) and pauses camera look so you
can click controls directly without accidental camera drift:

- **`Tab` settings drawer:** left-docked two-column drawer (`<= 56` cols wide at `>= 1280x720`,
  leaving the live 3D viewport visible on the right) generated directly from `TOGGLES` and
  `ACTIONS`. Click category tabs on the left rail (with `Diagnostics` collapsed by default under
  `[+] Diagnostics`), flip `[ ON ]`/`[ OFF ]` pills, click/drag numeric bars, or type anywhere to
  search every setting; full keyboard (`Up`/`Down`/`Left`/`Right`/`Enter`/`Esc`) and gamepad
  parity remain active.
- **`B` / `` ` `` Unified Asset Palette:** category tabs (`All`, `Entities`, `Structures`,
  `Lights & Props`), 3D-icon card grid, asset-scoped search (`/` or click the search bar), and a
  contextual inspector pane (`Clip`, `Variant`, `Place as`, `Scale`, `Snap`, `Clear box`, `Light
  color`). Drag any card onto belt slot `1..9` (or click a slot, or hover + press `1..9`) to fill
  the **Cyan** `FILLING BELT` drop targets without closing; drag slot-to-slot to swap or drag
  outside to clear; click `[ Place ]`, double-click a card, or press `Enter` to close the palette
  and enter **Amber** `PLACING`.
- **Grey row:** unavailable under the current flags (`needs --audio`, `needs --sky on`, etc.);
  clicking or pressing `Enter` leaves it unchanged and shows the reason in the notice row.
- **Inert mark:** settings with no effect under the live state end `(inert: <reason>)`, driven by
  `apps/flythrough/src/inert.rs` and proved by `tests/gpu_settings_rows.rs`.

### Fixed

| Key | Does |
|-----|------|
| Mouse | Look |
| `W` `A` `S` `D` | Fly (or walk in walk mode) |
| `Space` / `C` | Rise / sink; walking, `Space` jumps or climbs a standable ledge within 1.2 m |
| `Shift` | Move faster (`4x` boost); hold `Shift` + `Ctrl` for instant turbo flight (`32x`, `96 m/s` at `1.0x`); hold RMB + mouse wheel to scale flight speed (`0.1x..40.0x`) |
| Left click | Dig at the crosshair (prints edit counts and later `dig settled: rings 1 and 2 ...`). In placement mode: place the ghost |
| `E` | In placement mode: place the ghost (same as left click); ignored out of it |
| Right click | Fill at the crosshair. In placement mode: leave placement mode |
| Wheel | Enter placement mode on the selected belt slot; in the mode, step the slot (wrapping at 9) |
| `1`..`9` | Always address belt slots `1`..`9` (arming **Amber** `PLACING`, or holstering back to **Slate** `SCULPT` when pressing the already-armed slot) |
| Middle click (`MMB`) | Eyedropper pick the aimed entity, prop, stamped structure or light onto the belt and arm `PLACING` |
| `B` / `` ` `` | Open/close the pointer-driven Unified Asset Palette (`Cursor::Free`, drag cards to belt slots) |
| `Tab` | Open/close the left-docked `Cursor::Free` settings drawer; type to search |
| `F1` | Open the Keys page (under `--tester`: the help panel) |
| `F2` | Cycle stats pages: off, place, perf, light, memory, off |
| `Esc` | Clear search, step back, close menu, or leave placement mode; otherwise prompts `Esc again to quit` for 2 s (first `Esc` quits while loading, under `--tester`, or to end a path run) |

While the menu is open, navigation, typing, wheel and clicks go to the menu (dig, fill and belt
pause); movement keys still move, the mouse still looks, and function keys still act.

### Shortcuts, by the menu's groups

| Group | Key | Does |
|-------|-----|------|
| moving | `G` | Toggle fly and walk mode (bounded and streamed worlds) |
| camera and paths | `T` | On `--path ... --path-mode tour`: resume the path from its nearest point |
| upscaler | `F10` | Cycle upscaler: off, fsr2 |
| upscaler | `F4` | Next render profile: floor, portable, performance, high, rich (`--profile`) |
| lighting | `F7` | Toggle the headlamp |
| lighting | `O` | Toggle `entity sun shadow`: hard, off (`--entity-sun-shadow`) |
| lights | `Backspace` | Remove the newest light or entity, whichever was added last |
| entities | `B` / `` ` `` | Open the Unified Asset Palette (drag cards onto Cyan belt slots, `[ Place ]`/double-click/`Enter` enters Amber `PLACING`) |
| entities | `R` | Turn the ghost 22.5 degrees about up (90 degrees for structures) |
| entities | `P` | Drop an interactive rigid-body prop (`crate` / `boulder`, ADR-0127) |
| entities | `Delete` | Remove the placed entity under the crosshair |
| entities | `Left`, `Right` | Previous / next clip on the aimed (or newest) placed entity, or on the ghost in placement mode |
| entities | `Down` | Pause or play that entity's or ghost's clip |
| structures | `F` | Toggle structure `snap`: `ground` or `free` |
| readings | `Enter` | Sample the next frames and print frame-time readings (menu closed) |
| readings | `H` | Toggle `show belt` (hide or show the 9-slot creative belt; defaults off on `--source specimens`) |
| debug | `F9` | Cycle view mode: shaded, normals, hitmask, steps, albedo |
| debug | `X` | Cycle cutaway: auto, on, off |
| debug | `F3` | `profiler freeze` (with `profiler` feature): arm, freeze immediately, or resume |
| debug | `U` | Toggle `mirror pack`: workers (default) or inline (`--mirror-pack`) |

All other controls live in the `Tab` menu without dedicated keys — including dig radius, look
presets (`grass`, `foliage detail` (`--foliage-detail off|on|vines|rich-vines|fringes|rich-dapple`:
`Floor`/`High` default `vines` for ceiling-pinned overhang vines & willow tendrils with clean
`10 cm` trees, `Rich` default `rich-vines` adding `4^3` macro-mask sun dapple, `Portable`/`Performance`
`off`, and opt-in still canopy fringes via `fringes`/`rich-dapple`), and `grass wind` for `2.5 cm`
cosmetic sub-voxel vegetation and directional gusts, ADR-0129), far normal, `far field` (`on`, `levels`, `off`), `bloom`, `water` (`water reflection`, `water foam`, `water caustics`), `aerial`, `mist`, voxel colour
layers (`speckle`, `drift`, `octave`, `ramp`, `grain`), lighting modes, light-queue controls,
`place a light` (`analytic` or `voxel lamp`), `wander`, `variant` (cycles/selects authored `.rig`
variants such as `spider`'s `base`/`damaged`/`dead`, ADR-0068), `entity into the world` (also
`entity: into the world` over `svet-inspect`; bakes the aimed or newest placed entity via
`svet_entity::bake_pose` and stamps it into air with wire kind `11`, retiring the GPU entity on
chunk sync; ADR-0069) and eye lights, audio mix, structures
(`choose a structure`, `place as` `stamp` or ray-pickable `prop`, `clear box`, `build in stages`,
`foundation`, `next stage`, `reveal`, `demolish`, `structure scale`,
`snap`), world/sky (`time`, `moon phase`, `sky bodies`, day cycle, live `--source` and `--trees`
switching), `weather` (`--weather clear|rain|storm|snow|fog|cycle|front|drip|spores|arcs` plus live `Tab` / Inspector
sliders for `weather`, `preset`, `weather cycle`, `rain`, `snow`, `wind`, `wind dir`, `overcast`,
`haze`, `lightning`, and the derived `moisture` readout; paired with `--audio`, synthesizes sample-free
5-band rain/wind/snow, overhang shelter muffling, `2.4 s` post-rain eaves/cave drips, and `343 m/s`
delayed air-absorbed thunder into the shared cave reverb), FSR 2 levers (`render scale`, `jitter phases`), and diagnosis switches (`filter`,
`key jitter`, `stair rules`, `queue freeze`). Run `flythrough --keys` to see the complete live tree.

The HUD's entities row reads `entities <n>/512 parts <m>/2048 over <k> pool <used>/<total> KB`
(`total` = `32768 KB`, plus `tick <us>` and `wander` when active). Library rigs with a `body` line tick at 60 Hz (at
most 8 ticks/frame): ground bodies (`walker`) stand and fall on floors; surface bodies (`spider`)
cling to floors, walls or ceilings. With `wander` on, placed bodies pick new headings every 5 to
15 s and sync their `walk`/`idle` clips; `--model` hot-reloads in place on save, resetting the
entity pool automatically if fragmentation blocks an upload.

### Creative belt and placement mode

In an interactive window (`!headless && !tester && !embedded`), the nine-slot pixel-card belt
(`1`..`9`) sits at the bottom of the screen and uses three distinct colour states so you always
know your active mode (ADR-0140):

- **Slate (`SCULPT`):** belt holstered; `LMB` digs, `RMB` fills, `1`..`9` or `Wheel` arms a slot,
  and `MMB` eyedropper-picks any aimed entity, prop, stamped structure or light.
- **Amber (`PLACING: <name>` — Red on refusal):** slot armed with a non-expiring action pill and
  live 3D ghost. `LMB` / `E` / `R2` places; pressing the active digit again, `RMB`, or `Esc`
  holsters back to `SCULPT`.
- **Cyan (`FILLING BELT`):** Unified Asset Palette (`B` / `` ` ``) open with unlocked cursor;
  drag cards onto slots, swap slots, or drag outside to clear without entering world placement.

In `svet-editor`, the same 9-slot visual thumbnail belt is driven over `svet-inspect` (`belt`,
`belt\tassign\t<1..9>\t<item|none>`, `belt\tselect\t<1..9|off>`, `belt\tpick`) and toggled live via
`View -> Creative belt` (synced with the host's `show belt` entry, defaulting hidden on
`--source specimens`): drag `.vox` or asset rows from the `Project` dock onto Cyan belt slots
without entering viewport focus, click a slot to arm Amber `PLACING` with contextual controls above
the belt, and quick-click `MMB` (`< 180 ms`, `< 4 px`) in the viewport to eyedropper-pick without
interrupting hold-`MMB` pan.

Live participating-media volumes (`Fog Box`, `Smoke Plume`, `Fire Plume`, ADR-0133) are placed via
the `place media` picker, belt items (`media:fog|smoke|fire`), or the `media` inspect verb
(`media\tadd\t<fog|smoke|fire>[\t<x>\t<y>\t<z>[\t<radius>\t<height>\t<density>\t<peak_temp_k>\t<buoyancy>\t<coupled_light>]]`,
`media\tmove\t<id>\t<x>\t<y>\t<z>`, `media\tset\t<id>\t<key>\t<val>`, `media\tremove\t<id>`,
`media\tlist`), mutating the live volume list without reloading the world (capped at
`MAX_MEDIA_VOLUMES = 32`) and exposing live Hierarchy selection and Inspector sliders (`density`,
`albedo`, `peak_temp_k`, `buoyancy`, `radius`, `height`, `coupled_light`) in `svet-editor`.

### Specimens studio (`--source specimens`) and `Tab::Specimens`

`--source specimens` (`--shot stage|trees|conifers|palms|all`, defaulting to the isolated single-specimen
`stage` plinth with zero distant gallery shadows and `show belt` hidden) opens the flora studio built
from `apps/flora` (ADR-0141). Launching `svet-editor --source specimens` auto-focuses `Tab::Specimens`.
Over `svet-inspect`, `specimen\tlist` enumerates every registered catalog preset, `specimen\tload\t<id>`
frames the active plinth and emits typed `knob` and `stat` rows, `specimen\tset\t<key>\t<val>` regrows
and restamps via `WorldWriter`, `specimen\treset` restores defaults, and
`specimen\tlayout\t<single|lifecycle|gallery>` switches between the isolated stage, a 7-stage lifecycle
comparison row (`Sapling` through `Uprooted`), and the full multi-plinth showcase gallery.

- **Entity ghost:** a lit live entity at the crosshair's first hit within 30 m (at least 3 m or
  1.5x longest extent), facing the camera and turned by `R`. Ground bodies drop to the floor;
  surface bodies attach to the aimed face and rotate around its normal. Left click, `E` or `R2`
  places it while keeping the mode active (up to 512 entities).
- **Structure ghost:** a coarse voxel copy inside a bounding-box frame (voxel-for-voxel up to 64
  voxels/side, downsampled beyond that), placed away from the camera. `snap ground` drops the base
  to the lowest ground hit across an up-to-8x8 column lattice; `snap free` (`F`) places directly at
  the aim hit or 30 m out. `R` turns 90 degrees. Left click or `E` either stamps through the server
  (`place as stamp`, clearing the box plus 1 m margin first when `clear box` is on, filling air
  beneath hillside overhangs down to terrain via `IntoAir` when `foundation` is on, and advancing
  layer-by-layer via `next stage`, slab-by-slab `reveal`, or `demolish` with support collapse when
  `build in stages` is on; nonresident
  chunks stamp as they arrive) or places a ray-pickable entity copy (`place as prop`). The castle builds asynchronously on first selection; boxes exceeding the 1024-voxel
  edit limit (including the 1 m margin) are refused with a red notice. Judge large structures on
  `--source outdoor --time 12:00`.

### Gamepad (`--pad on`, the default in a window)

| Input | Does |
|-------|------|
| Left stick | Move, speed set by deflection |
| Right stick | Look |
| `L1` / `R1` | Sink / rise |
| `R3` | Latch boost |
| `South` | Walking: jump; in menu: `Enter` |
| `R2` / `L2` | Dig / fill; in placement mode: place ghost / leave mode |
| D-pad up | Toggle structure `snap` (menu closed); in menu: move up or step number |
| D-pad down | In menu: move down or step number |
| D-pad left / right | Previous / next belt slot, entering placement mode; in menu: back / open |
| `North` | Toggle walk mode |
| `West` | Cycle cutaway; in placement mode: turn ghost |
| `East` | Knock (with `--audio`); in placement mode: leave; in menu: back |
| `Start` | Open or close menu |
| `Select` | Toggle stats overlay |

### Tester mode (`--tester`)

Only movement, look, left-click dig, `F1` (help panel), `T` (resume tour) and `Esc` (quit) are
active; the stats overlay and placement belt are off. The banner adds a wall-frame row
(`fps ... frame ... ms p99 ...` over the last 240 frames).

Benchmarks over a far field (`castle-sun`, `outdoor`, `woods`, `ruins`, `notre-dame`) pause at the first pose
until every far level's ball is generated and mirrored (up to 300 s, recorded in `run.json` as
`far_fill`), then begin timing the flight. Tours and non-`--tester` benchmarks start immediately.
The launcher (`svet-tester`) exposes `Scene::TESTER`.

Packaged builds resolve `materials.txt`, `entities/` and `structures/` from `assets/` next to the
executable; dev builds fall back to `apps/flythrough/assets`. `--materials`, `--library-dir` and
`--structures-dir` override either.

## Flags

Run `flythrough --help` for the complete list of flags, valid values and defaults (generated from
`apps/flythrough/src/cli/table.rs`). Flags are grouped into thirteen sections:

| Group | What it controls | Representative flags |
|-------|------------------|----------------------|
| Run | Help/key/library queries, seed, output size, frame cap, pacing, stills, mode-text dumps, offline takes, streaming budgets, profiling | `--help`, `--keys`, `--library`, `--check-args`, `--seed`, `--render`, `--frames`, `--pace`, `--dig-at`, `--sync-ms`, `--workers`, `--mirror-pack`, `--residency`, `--still`, `--mode-text`, `--still-at`, `--still-dir`, `--settled-start`, `--settle-far`, `--take`, `--profiler-dump` |
| Session | Headless mode, adapter pick, HUD, save/replay logs, logic host, camera paths, reports, tester mode, gamepad | `--headless`, `--adapter`, `--hud`, `--save`, `--replay`, `--logic`, `--path`, `--path-mode`, `--report`, `--tester`, `--pad` |
| World | Scene source, bounded level/room, named shots/poses, walk/glide start, vault and castle | `--source`, `--level`, `--room`, `--shot`, `--pose`, `--walk`, `--glide`, `--vault`, `--castle`, `--castle-shot` |
| Outdoors and the sky | Outdoor spawn, clock, sky, moon, far field, grown trees/woods/vines, sub-voxel grass/foliage & wind, aerial haze, mist, water reflections/foam/caustics, volumetric clouds, weather, entity sun shadow | `--spawn`, `--time`, `--day-length`, `--sky`, `--moon-phase`, `--far-field`, `--trees`, `--woods`, `--vines`, `--grass`, `--foliage-detail`, `--wind`, `--aerial`, `--mist`, `--water-reflection`, `--water-foam`, `--water-caustics`, `--clouds`, `--weather`, `--entity-sun-shadow` |
| Look | Look preset, debug views, cutaway, internal scale, upscaler, jitter and voxel colour layers | `--look`, `--far-normal`, `--view`, `--translucent-layers`, `--cutaway`, `--internal-scale`, `--upscaler`, `--sharpen`, `--jitter-phases`, `--color-speckle`, `--color-drift`, `--color-ramp`, `--color-grain` |
| Lighting | Headlamp, probe bounce, spatial filter, dynamic lights, placed entities/wander and exposure | `--lamp`, `--lamp-bounce`, `--filter`, `--light-floor`, `--lights`, `--entities`, `--entities-walk`, `--exposure` |
| Light store and queue | Bake slice, bake thread, store capacity, pre-roll mode and pre-roll drain | `--bake-slice`, `--bake-thread`, `--pre-roll`, `--pre-roll-drain` |
| Model viewer and assets | `.rig` viewer, live WGSL shader watch, material file, `.vox` startup stamps and asset folders | `--model`, `--clip`, `--watch-shaders`, `--materials`, `--vox`, `--vox-clear`, `--library-dir`, `--structures-dir` |
| Audio | Sound device, acoustic profile and room mix | `--audio`, `--acoustics`, `--flat-mix`, `--direct-delay` |
| Loading | Loading screen toggle during startup and in-process rebuilds | `--loading-screen` |
| Diagnostics | Loading slice, loading-frame quit and stepped pre-roll | `--load-slice`, `--quit-at-loading-frame`, `--pre-roll-stepped` |
| Render settings | Named quality profiles, `--settings` dump, bake tiers, dual-filter bloom and 3D froxel volumetrics | `--settings`, `--profile`, `--bake-tiers`, `--bloom`, `--bloom-threshold`, `--bloom-knee`, `--bloom-strength`, `--volumetrics` |
| Inspector | Loopback control socket for agents and `svet-editor` | `--inspect [ADDR]` |

Common invocations:

```sh
# Headless still after loading and baking settle (writes PNGs under target/stills/)
cargo run --release -p flythrough -- --source outdoor --time 15:00 \
  --headless --settled-start --still-at 60 --still-dir target/stills
```

```sh
# Inspect a .rig model with live hot-reload
cargo run --release -p flythrough -- --source showcase \
  --model apps/flythrough/assets/entities/spider/spider.rig --clip walk

# Benchmark a camera path on a named adapter
cargo run --release -p flythrough -- --path ruins --path-mode bench \
  --profile floor --render 1920x1080 --adapter RTX --report target/run

# Fly the endless seven-hue crystal cavern tour (Naica mega-beams & rosettes, Plan 0167)
cargo run --release -p flythrough -- --source crystals --path crystals --path-mode tour \
  --profile floor --render 1920x1080

# Fly the 5 cm Notre-Dame de Paris showcase tour (Parvis, Nave, Roses, La Foret, Fleche, Quai)
cargo run --release -p flythrough -- --source notre-dame --path notre-dame --path-mode tour \
  --profile rich --render 1920x1080

# Render an offline 60 fps path take with every frame settled (ADR-0120)
cargo run --release -p flythrough -- --headless --source ruins --path ruins-canyon \
  --profile rich --render 1920x1080 --take target/take/ruins-canyon

# Cheap preview of a take path: fly in a window, or render a fast 360p portable take
cargo run --release -p flythrough -- --source ruins --path ruins-canyon --path-mode tour
cargo run --release -p flythrough -- --headless --source ruins --path ruins-canyon \
  --profile portable --render 640x360 --take target/take/preview
```

### Lighting

Key lighting defaults (run `flythrough --help` for every lighting and light-queue flag):

- `--lamp off` (`--lamp-kelvin 3500`, `--lamp-bounce on`): headlamp starts off; `F7` toggles it.
- `--entity-sun-shadow hard`: entities cast hard sun/moon shadows onto world faces (`O` toggles).
- `--exposure auto` (`--exposure-comp 0`): adaptive eye exposure by default; pass a number for
  fixed exposure.
- `--library-dir` defaults to `entities` in the assets folder. If `--entities N` is requested with
  a missing or empty library directory, the run reports a clean diagnostic notice and adds no
  entities instead of panicking.
- `--watch-shaders [DIR]` hot-reloads edited WGSL modules under `crates/svet-render/src/shaders`
  four times a second; `--materials PATH` hot-reloads colour, roughness, opacity and emission.

### Render settings file (`settings.toml` and `SVET_CONFIG`)

Render settings layer in strict order `profile < file < flags < window` over `svet-render`'s five
quality profiles (`floor`, `portable`, `performance`, `high`, `rich`, ADR-0055, ADR-0058):

- **`--settings`** prints the resolved config path, effective profile, and one row per
  `RenderSettings::FIELDS` leaf with its apply class (`live`, `settle`, `rebuild`), `[source]`
  tag (`[profile]`, `[file]`, `[flag]`, `[window]`), value, and metric `[metres]` distances (for
  example, `[102 m full, 154 m lod]` on `build.residency` and `[4096 m far limit]` on
  `build.far_draw` at `Floor`). `inspect/tree.rs` reads the same shared field table.
- **Per-OS default paths** (windowed interactive runs only):
  - Linux: `$XDG_CONFIG_HOME/svet-flythrough/settings.toml` (falling back to
    `$HOME/.config/svet-flythrough/settings.toml`)
  - Windows: `%APPDATA%\svet-flythrough\settings.toml`
  - macOS: `$HOME/Library/Application Support/svet-flythrough/settings.toml`
- **`SVET_CONFIG=<path|none>` and headless/tester isolation:** `--headless`, `--tester`, and
  `SVET_CONFIG=none` ignore the default disk file so dev-box overrides never leak into headless
  goldens or tester runs. Setting `SVET_CONFIG=/path/to/file.toml` loads that file explicitly on
  any run (including `--headless` and `--tester`).
- **Warnings:** unknown, mistyped or out-of-range TOML keys warn with 1-based `line` numbers on
  stderr and in the HUD notice, leaving the affected keys at their profile defaults while valid
  keys in the same file still apply.
- **`settings save` and `settings reset`:** available under `upscaler` in the `Tab` menu, in
  `svet-editor`, and via `svet-inspect` (`act\tsettings save`, `act\tsettings reset`). `settings
  save` atomically writes (`.tmp` + rename) the active profile and only file/window deltas
  (omitting CLI flags); `settings reset` clears file and window overrides, reapplies the active
  profile, and removes the saved file.

## The editor and its protocol

`svet-editor` (`apps/editor`, ADR-0115, ADR-0124, ADR-0125, ADR-0126) wraps the fly-through in one egui
window: menu (`File -> Import .vox...`, `Edit`, `View`, `Run`, `Help`) and toolbar (`source /
profile / view`, play/pause, step) on top, live scene hierarchy on the left, viewport with
toggleable `egui` pills (clickable top-right FPS/CPU/Bake/GPU timing pill + overlay bar + axis
gizmo, plus a contextual bottom placement bar shown only while placing a structure, entity or
light) in the centre, searchable inspector on the right, dock (`Project`, `Console`, `Log`,
`Readings`, `Profiler`, `Specimens`) below, and a status bar at the bottom. Active frames default to
`Pacing::Compositor` (unless `--pace` overrides) and throttle to a 1 Hz heartbeat once settled.
It takes every fly-through flag and adds none:

```sh
cargo run --release -p svet-editor -- --source ruins
cargo run --release -p svet-editor -- --source ruins --inspect                 # also open agent port
cargo run --release -p svet-editor --features profiler -- --source ruins       # in-editor CPU scopes + allocs
cargo run --release -p svet-editor --features profiler-tracy -- --source ruins # external Tracy streaming
```

- **Live `.vox` import & 3D ghost placement (ADR-0125):** import any MagicaVoxel `.vox` model
  without restarting the world via `File -> Import .vox...` (built-in `egui` file browser with
  dimensions, placements and palette preview plus optional copy to `assets/structures/`), OS
  drag-and-drop onto the window (`HoveredFile` drop overlay + `DroppedFile`), clicking a `.vox`
  entry in the `Project` dock tab, or `import\tPATH[\tcopy]`. Referenced palette and `MATL`
  glass/emission rows append live into the fixed-capacity `4096`-row (`256 KiB`) GPU material
  slab, and Left-Click places the semi-transparent wireframe 3D ghost either as stamped world
  voxels (`Op::Stamp`, `place as stamp`) or as a ray-pickable `svet-entity` prop (`place as prop`).
  Wall/surface light placement (`place a light`) supports both Analytic point lights (editable in
  Scene Hierarchy) and stamped 3x3x3 Emissive voxel lamps entering `bake::Store`; carving shows a
  semi-transparent red silhouette. Bare `flythrough` windows render the exact same semi-transparent
  ghosts, wireframe boxes, wall light previews and red carve silhouettes.
- **Inspector & Hierarchy:** shows every group from `tree` with a search box, `egui::Slider` /
  `DragValue` numeric controls and `egui::ComboBox` dropdowns (including `clip` and `variant`
  selection plus `none` exit-placement choices in entity/structure/light pickers; embedded `svet-editor` hides
  redundant `belt next`/`belt before`/`clip before`/`clip after` rows and auto-exits active
  placement when switching Inspector tabs). The Scene Hierarchy lists live child nodes for placed
  entities, active analytic lights and stamped structures (click to select, double-click or `Focus`
  to aim the camera). Unavailable entries are greyed with their reason on hover. Panel splitter
  drags UV-crop the held offscreen target and commit resize on release; `Model::refresh` updates
  only when host state changes and polls `rows` only while `Readings` is open.
- **View input:** pointer starts free (`Cursor::Free`) over panels, splitters, popups and viewport
  pills. Click Left-Click inside the bare 3D viewport to focus/grab mouse+keyboard (`Esc` or `Tab`
  returns pointer), hold RMB over the viewport for temporary flight (`WASD`/`QE` move, scroll wheel
  adjusts fly speed), hold MMB to pan, or press `Tab` (outside text edits) for latched flight.
  `F11` hides all panels and viewport pills and locks focus into the engine (`Esc` or `F11` exits
  back to the editor with a free cursor).
- **Toolbar and console:** the top toolbar exposes `source`, `profile`, `view`, play/pause and
  single-tick step; the contextual bottom placement bar appears only during active placement
  (`Stamp`/`Prop`, `Rotate`/`90 deg`, `Scale 1x..4x`, `Snap`, `Clear box`, light type, `Exit
  (None)`). Every panel action sends a protocol line answered in the same frame and echoed in the
  Console tab (where typed lines support `Tab` completion).
- **In-editor `Profiler` tab & Tracy parity (ADR-0126):** click the top-right FPS/GPU viewport
  pill (or the `Profiler` dock tab) to open the profiler. It starts idle by default (`0` snapshot
  polls when closed or open-and-idle); use **`Record` / `Stop`** or **`Arm > 16.7 ms`** (which
  bypasses the `1 Hz` idle throttle while capturing and skips the click/wake transition) to
  accumulate up to `3,600` frames (`~60 s` @ 60 fps; full CPU/GPU scopes on the latest `480`
  frames) in a pannable/zoomable stacked CPU/GPU bar chart (`16.6 ms` / `33.3 ms` budget lines,
  horizontal scrubber, `<<` / `>>` Start/End jumps, `Left`/`Right` stepping, and automatic wall +
  alloc outlier flagging with **`Prev Spike` / `Next Spike`**). A draggable vertical splitter
  divides the `Main` / `svet bake` / `gpu` / `gpu bake` mini-timeline (left-drag pan, ruler-drag
  range zoom, `Ctrl+Wheel` / `W,S` cursor-anchored zoom, plain wheel vertical track scroll,
  `Shift+Wheel` / `A,D` horizontal pan, double-click span zoom-fit, `0` / `Home` / `1x` reset)
  plus per-pass GPU bars (including `gpu:egui`) on the left from the collapsible/sortable scope
  table (`file:line` source locations, `% Parent`, inline `[cp]` and right-click `Copy scope
  name` / `Copy full path` / `Copy location`) on the right, with one-click `Export trace.json`
  (`trace.json` + `tree.txt`). See [profiling.md](profiling.md#the-in-editor-profiler-tab-svet-editor).
- **Floating Timing HUD:** toggle via `View -> Timing HUD` or the top-right FPS pill / `HUD`
  chip (off by default, stays visible in `F11` fullscreen when enabled while keeping `F11` pure
  when hidden, zero cost when hidden, respects the `1 Hz` idle throttle). Displays translucent
  draggable `GPU time` and `CPU time` cards (double-click header to reset corners) with
  collapsible `>` stage groups and `120`-frame filled sparklines in every build (no
  `--features profiler` required). See [profiling.md](profiling.md#floating-timing-hud-svet-editor).

`--inspect [ADDR]` exposes the same UTF-8 tab-separated (`\t`) line protocol on loopback
(`127.0.0.1:8586` by default) in both `flythrough` and `svet-editor`. Replies start with a verb;
errors name the 1-based field index. See [development.md](development.md#editor) for exact reply
formats and `nc` examples.

| Verb | Does |
|------|------|
| `hello\t1` | Protocol/run versions and available `rows` pages |
| `tree` | Every menu entry: group, label, kind (`flip`, `number`, `action`), words, keys, range, needs, optional trailing pipe-separated choices |
| `scene` | Scene hierarchy nodes (including live entity, light and structure children) and the `tree` groups each opens |
| `focus\tID` | Aim the camera at and select a live `scene` instance node (`entity-N`, `light-N`, `structure-N`) |
| `files[\tDIR]` | Loadable files (`scene`, `model`, `materials`) and camera paths |
| `open\tPATH` | Restart the run with that file or camera path |
| `import\tPATH[\tcopy]` | Parse a `.vox` file live without restarting the world, append new palette/MATL rows, optionally copy to `assets/structures/`, and select its 3D placement ghost |
| `get\tLABEL` | Read an entry's current words |
| `flip\tLABEL` | Toggle or step a switch/cycle |
| `step\tLABEL\t+1` / `-1` | Step a numeric entry |
| `set\tLABEL\tWORDS` | Move an entry until it reads `WORDS` (or nearest step for numeric slider values), or error with valid states/range |
| `act\tLABEL` | Trigger an action entry |
| `pause` / `play` / `step` | Hold, resume or advance one tick |
| `watch\tglance` / `unwatch\tglance` | Stream (or stop streaming) per-frame glance or `notices` updates |
| `rows\tPAGE` | Read a stats page's formatted rows (`place`, `perf`, `light`, `memory`, `notice`) |
| `contour[\tSIZE[\tSTEP]]` | Sample a top-down elevation grid (`SIZE x SIZE`, default `48`, spaced by `STEP` voxels, default `8`) around the camera |
| `dump-profile[\tROOT]` | Atomically write the latest profiler spike bundle (`trace.json`, `tree.txt`, `frame.png`, `pose.json`) into `live/profiles/latest/` (or `ROOT/latest/`) |
| `belt` / `belt\tassign\|select\|pick` | List 9-slot creative belt rows, assign/clear a slot (`1..9`), arm/holster placement (`1..9\|off`), or eyedropper-pick at the crosshair |
| `specimen\tlist\|load\|set\|reset\|layout` | Drive `--source specimens` / `Tab::Specimens` presets, live knob restamping, default reset and `single`/`lifecycle`/`gallery` layout |
| `media\tlist\|add\|move\|set\|remove` | Inspect or mutate live `MediaVolume` / `ThermalEmitter` instances (`fog`, `smoke`, `fire`, up to `MAX_MEDIA_VOLUMES = 32`) without reloading the world |

## Recording clips

Two scripts turn model clips or live sessions into GIF/MP4 outputs for articles and the README
(see [entities.md](entities.md) for creating rigs).

`scripts/record-clip.sh` builds the `clip` example in release (6G memory-capped scope), renders
deterministic PNG frames under the GPU lock into `target/clip/frames/<rig>-<clip>/` (frame `n` at
tick `n * rate / fps`), and encodes via ffmpeg:

```sh
scripts/record-clip.sh                                    # spider's first clip as GIF
scripts/record-clip.sh --format both --width 800 -- --clip rear
scripts/record-clip.sh -- --rig apps/flythrough/assets/entities/walker/walker.rig \
  --clip walk --ahead 70 --orbit 24,3,-10 --aim 9
scripts/record-clip.sh --input target/clip/frames/spider-walk --crop 960:540:160:90
```

| Option | Does |
|--------|------|
| `--out BASE` | Output path without extension [`target/clip/<rig>-<clip>`] |
| `--format gif\|mp4\|both` | Two-pass palette GIF, H.264 MP4 (`yuv420p`, `faststart`), or both [gif] |
| `--width W` | Encoded width, height scaled proportionally [640] |
| `--fps N` | Render and encode frame rate [25] |
| `--crop W:H:X:Y` | Crop in rendered pixels before scaling |
| `--colors N` | GIF palette size [192] |
| `--crf N` | MP4 quality, lower is better [20] |
| `--input PATH` | Encode existing `frame-*.png` directory or video without rendering |
| `--no-build` | Reuse the existing release binary |

Arguments after `--` pass through to `cargo run --release -p flythrough --example clip`:

| Flag | Does |
|------|------|
| `--rig PATH`, `--clip NAME` | Rig and clip [spider; rig's first clip] |
| `--source`, `--shot`, `--seed` | Scene setup [showcase `hall`] |
| `--place X,Y,Z` | Feet voxel [floor `--ahead D` (80) voxels along shot] |
| `--facing DEG` | Model yaw from `-y` [towards camera] |
| `--orbit DIST,HEIGHT,ANGLE` | Orbit camera relative to feet [60,12,10] |
| `--aim H` | Orbit target height above feet in voxels [14] |
| `--at X,Y,Z`, `--yaw`, `--pitch` | Fixed camera instead of orbit |
| `--exposure auto\|E` | Exposure [manual 10] |
| `--size WxH` | Render size [1280x720] |
| `--loops N`, `--seconds S` | Clip passes or duration [1 loop] |
| `--walk` | Advance the entity along the floor by the clip's `stride` instead of marching in place |
| `--settle N`, `--warmup N` | Settle frames per pose and initial warmup [16, 64] |

A loop is seamless when `ticks * fps / rate` is an integer; the example warns otherwise.

`scripts/record-screen.sh` captures a live windowed session with `gpu-screen-recorder` and hands
the video to `record-clip.sh --input`. It counts down via expiring notifications (`--countdown 6`,
`--quiet 3`), dismisses pending notifications with `makoctl`, records `--seconds` (10) from
`--monitor NAME` (pass `--audio` to capture the default output device's sound as AAC), never moves
or focuses windows, and forwards `--format`, `--width`, `--fps`, `--crop`, `--colors`, `--crf`
(plus `--keep-raw` and `--dry-run`).

## Shooting the README's images

Every image under `docs/images/` is either a row in [`docs/images/shots.json`](images/shots.json)
or listed in its `frozen` map (kept, never re-rendered). Rows specify `source` (`flythrough` or
`clip`), `flags`, `still_at` or loop range `A..B[/S]`, `seed`, `width`, `quality`, `fps`, and
`tolerance` with its measurement `note`.

`node scripts/shoot-images.mjs` builds `flythrough` and `clip` in release (6G memory cap), renders
headless under the GPU lock (refusing new renders once a hold reaches 600 s, 300 s timeout per
render) into `target/shots/<id>/`, and encodes WebP stills or animated WebP loops with ffmpeg.
`flythrough` rows must carry `--headless --settled-start`.

```sh
node scripts/shoot-images.mjs                     # shoot every row
node scripts/shoot-images.mjs --only hero         # shoot one row
node scripts/shoot-images.mjs --print hero        # print copy-pasteable commands
node scripts/shoot-images.mjs --check             # re-render and compare against committed files
```

| Option | Does |
|--------|------|
| `--only ID,..` | Shoot selected rows only |
| `--candidates` | Render each row's `candidates` flag sets into `target/shots/candidates/` and tile labelled comparison sheets |
| `--takes` | Render `kind: "take"` offline 60 fps path showcase entries via `--take` into `~/Work/svet-showcase/<date>/<id>.mp4` (ADR-0120; combine with `--only ID`) |
| `--print ID` | Print the clear, render and encode commands and exit |
| `--check` | Re-render into `target/shots/check/`, compare 8 x 8 cell means (> 4/255 channel diff) against each row's `tolerance`, and exit 1 if any judged row exceeds it |
| `--no-build` | Reuse existing release binaries |
| `--manifest FILE` | Read `FILE` instead of `docs/images/shots.json` |

Cell-mean tolerances absorb tiny run-to-run noise and lossy block spread while catching real scene
or pass regressions; each tolerance comes from six or more runs documented in `note`. Rows whose
run-to-run noise exceeds a third of a known-wrong shift carry `tolerance: null` and an `unjudged`
note: `--check` still renders and prints them without failing, and `node scripts/check-images.mjs`
reports every unjudged row.
