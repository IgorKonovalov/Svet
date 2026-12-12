# The fly-through: every key and flag

The fly-through (`apps/flythrough`) is the engine's testbed. This page lists every key it binds
and every flag it reads. The sources of truth are the code: `flythrough --help` prints one row
per flag from the same table the parser reads (`apps/flythrough/src/cli/table.rs`), the keys
are two tables in `apps/flythrough/src/toggles.rs` (`flythrough --keys` prints them), and the long-form notes are the
`flythrough::cli` module docs. When this page and `--help` disagree, `--help` is right and this
page is stale.

```sh
cargo run --release -p flythrough                       # the streamed cave
cargo run --release -p flythrough -- --level            # the bounded level
cargo run --release -p flythrough -- --source showcase  # the showcase cavern
cargo run --release -p flythrough -- --help             # every flag
```

Every toggle prints its mode to stdout and shows it in the window. With no change the window
holds the crosshair and one glance row, `frame 16.8  main 9.1  bake -  gpu 7.2 ms` (the means
over a quarter second, coloured by the worst figure against its budget line; `bake -` while
the bake thread is off). A change shows one notice row for 3 s naming only what changed: a
toggle that writes a render settings field reads `shadow walk: full (profile: coarse)` while
off the profile's value and `shadow walk: coarse` back on it, any other its words (`dig radius
0.6 m`). The glance row's right end carries a badge, `2 off profile`, while settings are off
the profile (the profile row's `+2`), with `, diag` while a debug hook is on. The first 3 s
show `profile floor, source cave  Tab menu, F1 keys`. `F2` cycles the stats pages, `off`,
`place`, `perf`, `light`, `memory`, `off`, each under 15 rows over the glance row and a dim
backdrop; the Readings page's `place page` to `memory page` entries pick one by name. The
`perf` page ranks the five costliest GPU passes (re-ranked twice a second, `+N others` summing
the rest) and the `memory` page reads each pool as used of its capacity
(`mirror 480 / 3072 MB (16 %)`). The menu, `flythrough --inspect`'s `tree`, `--mode-text`,
stdout and `run.json` keep every mode and every row.

A window always shows the frame meter in its bottom-left corner, over the stats overlay, the
banner and the menu alike: `62 fps  max 21.4 ms  avg 58 fps`, the frames per second over the
last 1 s, the longest frame over the last 5 s and the frames per second over the last 30 s, all
from the wall time between presents and remade four times a second. It is one row of white
text at the stats overlay's glyph scale (2), on the bottom row a cell in from the left edge,
under the stats' strip, drawn over the scene with the glyphs' drop shadow and no backdrop. A `--headless` run
draws no meter, so no still, golden or README image shows it.

## Keys

The keys are few (ADR-0061): a fixed set, a shortcut on a handful of entries, and everything
else in the menu. `Tab` opens the menu: a page per group, each entry with its live value and
its key where it keeps one; `Enter` flips or runs the selected entry, `Esc` goes back and
closes. Typing on any page searches the whole tree (`lam` finds the lamp, its bounce and the
missing light). `F1` opens the Keys page: every entry with its binds. `flythrough --keys`
prints the same tree with every entry's start value and key, from the tables in
`apps/flythrough/src/toggles.rs`; this section is that output's fixed and shortcut rows.

### In the menu

The menu draws as a panel of 80 x 45 cells at the largest whole glyph scale that fits the
window (2 at 1280 x 720, 3 at 1920 x 1080), centred, over a dimmed box behind its rows; the
window's top-right corner reads `fps <n>  frame <median> ms p99 <ms>` while it is open.

- **A switch or a cycle** (the lamp, the missing light, the view): `Enter` flips it or steps
  it to its next state; its row shows the new value.
- **A number** (the dig radius, which has no key, the queue's angle weight, the echo and tail trims, the
  pre-delay): `Enter` edits it. The row reads `dig radius  < 0.5 m >  0.1..3.0 m`: the value
  between `<` and `>`, its range after. `Up` and `Down` (the pad's D-pad) step it, held they
  repeat after 275 ms every 50 ms, and it stops at its range's ends; `Enter` or `Esc` (the
  pad's `South` or `East`) keep the value and leave the edit.
- **A grey row** is an entry the run cannot act on, with the reason on its own row after its
  value, on its page and in the search (`needs --audio`, `needs --pan`, `needs --path`,
  `needs --castle`, `needs --model`, `needs --level`, `needs --sky on`,
  `needs --source outdoor`); `Enter` on it changes nothing and says
  the reason. A group whose entries
  all need the same flag is grey on the root with the reason beside it. `--keys` prints
  `unavailable: <reason>` on those rows.
- **The notice row**, above the footer, holds the last line an action printed for 3 s, in
  yellow: `readings: sampling 30 frames` and then the frame line, the logic's `stamped: ...`,
  a refused entry's reason.
- **An inert mark**: an entry whose settings row changes nothing under the run's live
  settings ends `(inert: <reason>)`, and the notice of its change says the same
  (`penumbra disc (inert: key far column)`, `sky rays 3 (inert: no sky ray shown)`); the
  mark goes when the row it waits on
  changes. The rows and their conditions are one table, `apps/flythrough/src/inert.rs`, which
  `tests/gpu_settings_rows.rs` proves by rendering; a row inert for what the run cannot tell
  (a rebuild, the live queue, motion) carries no mark.

### Fixed

| Key | Does |
|-----|------|
| Mouse | Look |
| `W` `A` `S` `D` | Fly (or walk, in walk mode) |
| `Space` / `C` | Rise / sink; walking, `Space` jumps, or climbs a ledge with a standable top within 1.2 m |
| `Shift` | Faster |
| Left click | Dig at the crosshair; the edit result prints to the terminal, and once the dig's rings 1 and 2 are baked a `dig settled: rings 1 and 2 ...` line whose `digs whole N` counts the chunks the dig reached that held no light block (with the bake thread on, known a frame or more after the edit, so not on the edit's line). In placement mode: place the ghost |
| `E` | In placement mode: place the ghost, as the left click does; out of it nothing (in the menu it types) |
| Right click | Fill at the crosshair. In placement mode: leave it |
| Wheel | Enter placement mode at the belt's selected slot; in the mode, step the slot (down the next, wrapping at nine) |
| `1`..`9` | While the belt is shown (placement mode, and the chooser over it): the belt's slots, `4` included; `1`, `4` and `6` then drop, remove and fire nothing. Out of the mode they keep their shortcuts below and no digit enters the mode |
| `Tab` | The menu; type on any page to search |
| `F1` | The Keys page (with `--tester`: the help panel) |
| `F2` | Cycle the stats pages: off, place, perf, light, memory, off |
| `Esc` | Clear the search, go back a page, close the menu; with the menu closed, leave placement mode, else ask before quitting: the banner reads `Esc again to quit` for 2 s, a second `Esc` inside that quits, any other key, a click or a pad button cancels (on a path run, end it so its report says how; under `--tester` and while loading the first `Esc` quits) |

While the menu is open the arrows, `Enter`, `Backspace`, `Esc`, the letters, digits and
punctuation, the wheel and the clicks are the menu's: the dig, the fill and the belt
pause, and a letter or digit shortcut types instead of acting. The movement keys still move
(their press also types), the mouse still looks, and the function keys still act, the open
row showing the new value.

### Shortcuts, by the menu's groups

| Group | Key | Does |
|-------|-----|------|
| moving | `G` | Toggle fly and walk mode (bounded worlds only) |
| camera and paths | `T` | On a `--path ... --path-mode tour` run: resume the path from its nearest point after a key took the camera |
| upscaler | `F10` | Cycle the upscaler: off, fsr2 |
| upscaler | `F4` | The next render profile: floor, portable, performance, high, rich (`--profile`) |
| lighting | `F7` | Toggle the headlamp |
| lights | `1` | Drop a point light of the picked colour (intensity 600) 2 voxels off the looked-at surface (20 voxels ahead on a miss); the banner names `lights <n>/<cap>`, `cap` the frame's light cap (16, the portable profile's 4). Sixteen slots, the headlamp's among them while it is on; a drop into a full list prints a line and adds nothing |
| lights | `4` | Remove the newest light or walker, whichever was added last (in placement mode `4` is the belt's slot 4) |
| lights | `6` | Fire a point light of the picked colour (intensity 600) along the view ray at 20 m/s; it stops 2 voxels short of the first surface (or after 40 m) and stays there as a dropped light |
| entities | `` ` `` | `choose an entity`: the chooser (also the `entities` page's first row). Four rows per library entry beside its icon: a blank row, its name, parts and size on the cursor's row (an entry in error: its name grey, its error red), then its clips (the one a placement starts on marked `*`) and the belt's slot that holds it. `Enter` (or the left click, or the pad's `South`, or `` ` ``) on an entry puts it in the belt's selected slot (or selects the slot already holding it), closes the menu and enters placement mode; a digit `1`..`9` puts it in that slot and the chooser stays open; letters search the menu as on any page |
| entities | `R` | `turn the ghost`: 22.5 degrees about the up axis per press, kept until the mode ends; on a structure's slot a quarter turn (90 degrees) |
| entities | `Delete` | Remove the placed entity under the crosshair, the menu open or not, in placement mode or not |
| entities | `Left`, `Right` | The aimed (else the newest) placed entity's clip before and after (menu closed); in placement mode, the ghost's |
| entities | `Down` | Pause or play that entity's clip (menu closed); in placement mode, the ghost's |
| structures | `F` | `snap`: a structure's box on the ground under its footprint or free where the aim points (`ground`, `free`; the pad's D-pad up with the menu closed); the notice says the new snap, the HUD row ends `snap ground` or `snap free` and the belt's digits row ends with `free` in yellow while free |
| readings | `Enter` | Sample the next frames and print frame-time readings (menu closed) |
| debug | `F9` | Cycle the view: shaded, normals, hitmask, steps, cracks, albedo |
| debug | `X` | Cycle the cutaway: auto, on, off |
| debug | `F3` | `profiler freeze`, under the `profiler` feature: arm the freeze, freeze at once, run again ([Run](#run), below the flags) |
| debug | `U` | `mirror pack`: workers (the default) or inline (`--mirror-pack`); the mirror uses or drops the images that arrive from the next sync, the workers follow from their next chunk |

Everything else is an entry of the menu (`Tab`) with no key: the dig radius (`moving`), the
look presets and far normal, under `--far-field on` the `far field` row (look page; `Enter` steps
on, the `levels` view (each hit tinted by its level: levels 1, 2 and 3 red, green and blue) and
off with no rebuild, its buffers placed at the start; the look row names the mode and the
banner's own row reads `far field on, 3 levels to 1024 m`; under
the field look it reads `far field off (field look)`; the levels stream around the eye and their
windows scroll with it), the `far sun step` row (look page; `Enter` steps key and disc: the angle the key turns before the far sun term is stale, `lighting.key_step` or the sun's disc radius; the look row names it with the far field placed and at `disc` always; temporary), the `bloom` row (`bloom: 3` on the look row; `Enter` steps off, 3,
5, and the notice says `render settings: bloom: 5`), with a sky set the `aerial` row (lighting page; `Enter` steps on and off, the entry reading `haze x300 at 0.99` with the share the sun leaves the haze, the lighting row `aerial off`) and the `mist` row (look page; `Enter` steps dawn and off, the entry reading `mist dawn 30/km 8 m at 0.99`, the lighting row `mist off`), the `voxel color` row (the voxels' colour layers on, `colour: off` or the layers joined by
` + `, as `colour: speckle + drift 48 m + ramp + grain`; `Enter` steps off, speckle, drift,
ramp, speckle + drift, all three, keeping the grain and the octave), the `speckle amount` row
(`speckle 0.05-0.1`, the rows' own picks, or one amplitude; `Enter` steps the picks, 0.05, 0.1,
0.2, 0.3 and back on every colour row of the scene and turns the speckle on), the `drift amount`
row (`drift 0.5`; `Enter` steps the drift's brightness amount 0.3, 0.5, 0.7 on every row, the
hue's turn scaled with it, and turns the drift on), the `drift octave` row (`octave 6 m` or
`octave off`; `Enter` turns the drift's second octave on, with the drift, and off), the `voxel
grain` row (`grain 4@8-16px`, its cells a voxel and fade band in output pixels a voxel, or `grain
off`; `Enter` turns it on and off); `F4` sets the layers as the profile does (the ramp on at
`rich` only, the grain off in every profile); the look row names the layers while one is on, as
`colour: speckle 0.05-0.1 + drift 0.5@48 m + octave 6 m + ramp + grain 4@8-16px`,
the sharpening and pan, the lighting modes but the lamp, the lights' carry, colour and bounce
flag, the light queue's order, weights, withdrawal, budget, full-first, missing light and
reach, the wander (`wander` under `entities`: every placed body wanders, the built-in walkers
walk their circle) and the eye lights, the audio's sounds and mix, the bench, the stamp,
the crumble, the coarse print, the castle shot and the shadow ray, the `structures` group
(`choose a structure`: the structures' chooser, four rows per structure beside its icon, its
name, placements and size, then the palette rows its file added and its slot; `Enter`, a
digit and `` ` `` act as on the entities' chooser; `clear box` on or off [on], `structure
scale` 1 to 4 [1] and `snap` (`F`) ground or free [ground], shown on the HUD's `clear box on,
structure scale 1, snap ground` row), and the world and sky page:
the time of day (a number, an hour a step, held between 00:00 and 23:59) and the day cycle
(`--day-length`) and the sky rays (1 to 4) under a sky, the next world source (`--source`'s
order: cave, level, showcase, outdoor, ruins, and back, rebuilt in process with that source's start
settings; the window, the frame, the clock and the menu stay; a source that refuses the run's
other flags is passed over), and on the outdoor hills the next `--trees` (none, sparse, forest,
and back), rebuilt in process as the source is. Under `--loading-screen on` a rebuild shows the
loading screen at once, naming what loads (`loading outdoor, trees sparse`, `switching from
cave`), and loads behind it as start-up does; the run then comes back with the menu and the
switch's notice.

The `debug` page also holds the diagnosis switches, menu only and free while off, each named on
the lighting row and in the banner when it is off its default: `penumbra` (disc, approach;
`--penumbra`), `sky normal` (smoothed, face; `--sky-normal`), `filter` (the a-trous filter on
or off; `--filter`), `light history` (on: the light passes read last frame's lighting through
their history test; off, the default, every lighting pixel restarts each frame and the
upscaler keeps its history; `--light-history`, a render setting), `landing fade` (on: a
landing block's sky visibilities ride the store's fade with its light, so a landing arrives
softly with no light history; `--landing-fade`, a render setting), `source fade` (on: where a
pixel takes no light history, a face whose chunk's first block just landed mixes its sky term
from the column's answer to the block's over 16 frames, so the switch of source is one fade;
`--source-fade`, a render setting), `light history far` (off: the light passes keep no history where the far normal's weight is 1
either, so a still far face shows this frame's light alone; on by default, `--light-history-far`), `key jitter` (off: the key light's shadow ray runs along the
disc's centre; it shows only where the ray's mean is shown, which under the defaults is an
entity or a field surface, or with `light history` on), `stair rules` (off: the far normal's stair rules in the history test and the
key and sky rays' lift), `queue freeze` (on: the live queue takes no step, so no record
lands) and `key cover` (off, ray: the source that adds the sun back where the key light's
column horizon reads shadow; `--key-cover`, a render setting). Two FSR 2 levers sit beside them, applied from the next frame and named in the
upscaler's banner: `render scale` (1.5, 1, 2: FSR 2 at 1 is its antialiasing at native;
`--internal-scale`) and `jitter phases` (FSR 2's own count, 8, 32; `--jitter-phases`).

The HUD's entities row reads `entities <n>/64 parts <m>/512 over <k> pool <used>/<total> KB`
(then `tick <us>`, the movers' CPU a tick as the median over the last second, once a body has
ticked, and `wander` while the wander is on): the entity pool's bytes in use, rounded up to
whole KB, against its size. A library entry whose rig has a `body` line moves at a 60 Hz tick
(at most 8 ticks a frame), wander on or off: a ground body (the walker) stands on the floor and
falls when it is dug away, a surface body (the spider) clings to the face it touches, wall or
ceiling, and falls and lands when that is dug away. With the wander on (`wander on` in the
banner) each body picks a new heading every 5 to 15 s, mostly within a quarter turn, and walks or crawls at 1 or 1.5 m/s, its
`walk` clip kept in step with the distance and `idle` played when it stands still; with it off
each stands where it is on the clip the chooser gave it. A `--model` reload frees the replaced model, so the figure holds still over
saves that keep the model's size. When an upload is refused although the pool's free bytes
would hold it (no hole is large enough), the pool is cleared and every placed model uploaded
again, and the banner reads `entity pool reset`; a `--model` model refused after that keeps
its error on screen in red until a reload builds.

### Placement mode

The belt is nine slots, `1`..`9`, drawn centred along the bottom of the window in placement
mode and under the open chooser (its frame on the selected slot; a chooser digit moves the
frame to the slot it fills), over a dimmed box: each slot's digit and its entry's name, the selected slot
framed by `+`, `-` and `|` (the frame's top and bottom rows yellow), and the selected entry's
name above the belt for 3 s after the selection changes (`slot 5 empty  (choose with `)` for
an empty slot, an entry in error with its name grey and its error red). The belt starts filled with the library
in the chooser's order with the walker first (`--model`'s rig first, then the walker, then the
entries that build, then those in error, each in name order); a slot keeps its entry for the
run, and the chooser's digits change it: a digit on an empty slot moves the entry there, on an
occupied slot swaps the two (the same digit on the old slot swaps them back; an entry from no
slot moves the holder to the next empty slot, or off a full belt), and the notice says both
moves (`slot 4 walker, slot 1 castle`). The wheel, the pad's D-pad left and right or the chooser's `Enter` enter the mode from the
view, never a digit; in the mode every digit `1`..`9` selects its slot (`Delete` removes the
aimed entity). Opening the menu, `Esc`, the right click, `L2` or the pad's `East` leave it.

In the mode the menu is closed and the camera free. The selected slot's entry stands at the aim
as the ghost, a real entity lit where it will stand, facing the camera, turned by `R`: at the
camera ray's first world hit within 30 m, never nearer than 3 m or 1.5 times the model's
longest extent (the walker at 3 m, the spider at about 10.4 m), the feet on the hit when it is
a floor, and under a wall or a ceiling hit moved back by half the model's footprint and dropped
to the floor (up to 10 m below). A surface body (the spider) stands on the face it is aimed at
instead, wall or ceiling, its legs to the face, facing up the face (`R` turns it about the
face's normal), and a click attaches it there. With no hit, or a hit nearer than that distance,
the ghost stands at that distance along the view, dropped to the floor. The left click (or `R2`, or `E`) places
it there on its clip and turn (`placed spider #3 (rear)`) and the mode stays, a new ghost at
the aim; the dig and the fill rest while the mode is on. An empty slot, an entry in error or a
full set (64) stands no ghost and the banner says why. Under `--tester` there is no belt and no
mode.

The belt also holds the structures (`apps/flythrough/assets/structures`, then the generated
castle), filled after the entities: walker, spider, chapel, castle, slot 5 empty (the
spider's rows join every source's table at the start, `entities: 2 entries, +3 rows`). A
structure's ghost is a coarse copy of the structure inside a frame of its box at the scale and
turn, marked as one entity: the copy is the structure voxel for voxel while it is at most 64
voxels a side, else one voxel for each cube of `k` voxels (the least `k` that fits: 10 for the
castle), and the frame is its twelve edges, or its eight corners for a box over 64 voxels a
side. It writes no voxel. Its name row is the structure's size
(`chapel  4.8 x 3.2 x 4.0 m`, `  x2` after it at scale 2). The box's near side is at the
crosshair's first world hit within 30 m (on a wall or a ceiling, dropped to the floor below),
or the view's 3 m point dropped to the floor with no hit; its footprint grows away from the
camera along the view, so the camera is never inside it. With `snap ground` (the default) its
base is the lowest of a lattice of columns over the footprint (up to 8 x 8, corners included),
each cast down from just over that point: on a slope the uphill side stands in the cut
`clear box` makes, and a column that finds no ground within 10 m caps the base 10 m under the
point. With `snap free` (`F`) the box stands where the crosshair's first hit is, on any face
and with no drop, or 30 m along the view in the air, its base at that point. `R`
turns it a quarter turn. The left click (or `E`) places it as logged stamps through the server: with
`clear box` on, a stamp of written air over the box and 1 m on its sides and above, then a
stamp per placement; a part of the box not resident is written as its chunks arrive. The
notice reads `placed chapel 4.8 x 3.2 x 4.0 m: 5 ops, 4 chunks now, 0 pending`, and the mode
stays. The castle builds on a worker the first time its slot is selected (`castle: building`
in grey until it arrives; its icon and its ghost arrive with it). A box past the edit limit
(1024 voxels a side with its 1 m margin each side) is refused: the click places nothing and
the notice over the view reads `castle x2: 1200 x 1200 x 1000 voxels, over the edit limit
of 1024`, and while that slot is selected at that scale the belt's name row stays on screen with
the same words in grey, the reason in red. The castle (60 x 60 x 50 m) is past the limit at
every scale over 1; were it not, it would read `castle: scale 1 only`, having no file to scale. A
structure larger than the cave's rooms stands in its cleared box with the cut rock around it:
the fly-through has no notion of a room, so judge a large structure on the outdoor hills
(`--source outdoor --time 12:00`).

### Gamepad (`--pad on`, the default in a window)

| Input | Does |
|-------|------|
| Left stick | Move, at a speed set by its deflection |
| Right stick | Look |
| `L1` / `R1` | Sink / rise |
| `R3` | Latch boost |
| `South` | Walking: jump; in the menu: `Enter` |
| `R2` / `L2` | Dig / fill; in placement mode, place the ghost / leave the mode |
| D-pad up | The structures' `snap`, ground or free (menu closed); in the menu: move the selection up, or step the number being edited |
| D-pad down | In the menu: move the selection down, or step the number being edited |
| D-pad left / right | The belt's slot before / after, entering placement mode (`belt before`, `belt next`); in the menu: back a page / open |
| `North` | Toggle walk mode |
| `West` | Cycle the cutaway; in placement mode, turn the ghost (the cutaway is then the menu's) |
| `East` | Knock (with `--audio`); in placement mode, leave it; in the menu: back |
| `Start` | Open or close the menu |
| `Select` | Toggle the stats overlay |

### Tester mode (`--tester`)

Only movement, look, the left click's dig, `F1` (a help panel), `T` and `Esc` act. Every other
key is off, the stats overlay among them.

The banner carries one frame row under the path's rows, once a frame is drawn: `fps 59.9  frame
16.7 ms p99 18.2`, the wall frame window's fps, median and p99 over the last 240 frames (the
open menu's readout, from the same window). The banner is drawn on every frame in any mode, so
the row adds a few glyphs to the overlay pass already there; that pass is inside the wall frame
times `run.json` reports and outside its GPU figure (the sum of the frame's passes, which
leaves the overlay out).

A packaged build reads its assets (`materials.txt`, `entities/`, `structures/`) from `assets/`
beside the executable when that folder exists, as in the tester's archive; a dev build, with no
such folder beside it under `target/`, reads `apps/flythrough/assets`. `--materials`,
`--library-dir` and `--structures-dir` override either.

## Flags

Grouped as `--help` groups them. A default in brackets is the code's.

### Run

| Flag | Does |
|------|------|
| `--help`, `-h` | Print every flag and exit |
| `--keys` | Print the keys and the menu's tree at the start modes, and exit |
| `--library` | Print the entities library (each entry's parts, size in voxels, pool bytes and clips, the first marked `*`, or its error) and exit |
| `--check-args` | Parse the arguments, print `arguments ok` and exit, opening nothing |
| `--seed N` | The world's seed [1] |
| `--render WxH\|window` | Fix the frame's output resolution, the window scaling it; `window` is the window's size, also under the portable profile. Without the flag a window draws at its own size, but the portable profile draws at its hint (1280 x 720) in a window too: its march runs at 853 x 480 (FSR 2 at 1.5), FSR 2 makes 1280 x 720, and the window stretches that to its own shape (about 3 % at 2530 x 1378, no letterbox). The HUD's size row reads the internal, the output and the window's size (`fsr2 16.37 ms, 853x480 to 1280x720, window 2530x1378`) [the window's; portable's 1280x720] |
| `--frames N` | Exit after `N` frames, printing the readings (`Enter`) over the last ones |
| `--pace free\|compositor` | Wait for the compositor's frame callback before each present or not [free] |
| `--bench N` | Send `N` bench inputs on the first frame |
| `--dig-at F,..` | Dig at each of these frames |
| `--bench-at F,..` | A bench input at each of these frames |
| `--still PATH`, `--mode-text PATH` | With `--headless` and `--frames`: write the last frame's output (no HUD) as a binary PPM, and the first frame's banner, the mode banner as it shows at its start, the mode rows and the stats HUD's rows as text; `scripts/rehearse-window.mjs` renders a live session's runs with them before the window opens |
| `--still-at F,..`, `--still-dir DIR` | Write each listed drawn frame (counted from 0, as `--dig-at` counts) as an RGB PNG, `DIR/<scene>-<F:05>.png` (`showcase-hall`, `outdoor-15-00` from the start's clock, `castle-nave`, `cave`, `room-40`), headless or in a window, and print `still: DIR/<file> WxH frame F`; the frame's output, or with the stats HUD showing the output under the overlay as drawn. Under `--frames N` each frame is under `N`. `DIR` defaults to `target/stills` and is made if missing |
| `--profiler-dump DIR` | Under the `profiler` feature (`cargo run -p flythrough --features profiler`): at exit, write the frame profiler's last 240 frames (the `profiling` scopes of the engine, the fly-through and wgpu, collected by puffin; ADR-0077) to `DIR/trace.json`, a Chrome trace that Perfetto opens (wgpu's own scopes left out unless `--profiler-dump-wgpu`; one `X` event a scope: `ts` and `dur` in microseconds from the first frame, `tid` the thread, `args.thread` its name) and `DIR/tree.txt`, the engine view (wgpu's scopes folded into the scope that called them): one row per scope path per thread with calls, total, self and max (one call) ms over the frames and the per-frame self p50 and p99, indented as a tree, then the 25 paths by self total; print `profiler: N frames, T threads -> DIR/trace.json and tree.txt`, then `profiler: the dump written in X ms; scopes a frame p50 S max M` (the scopes the ring held per frame, wgpu's included). With `--report`, `run.json`'s `scopes_top` holds the 20 paths by self p50 (`name` the path, `thread`, `self_p50_ms`, `self_p99_ms`, `calls_per_frame`) from the same frames (`null` without the flag). `node scripts/profile-top.mjs DIR [--against DIR2] [--top n] [--thread name]` ranks a dump's `tree.txt`, or prints the change of self p50 per path from `DIR` to `DIR2`. A build without the feature refuses the flag (`profiler: built without the feature`, exit 2) |
| `--profiler-dump-wgpu` | Under the `profiler` feature: `--profiler-dump`'s `trace.json` keeps wgpu's own scopes too (nearly every event of a frame; a streamed run's trace grows to hundreds of MB); refused without the feature |
| `--profiler-dump-all` | Under the `profiler` feature: `--profiler-dump`'s `trace.json` writes every call of a scope as its own event. Without it, more than 64 calls of one scope under one parent in one frame fold into one `X` event named as the scope, from the first call's start to the last call's end, with `args.calls`, `args.total_ms` and `args.max_ms` (the calls' children read as that event's); `tree.txt` and `scopes_top` count every call either way; refused without the feature |
| `--profiler-freeze-at F` | Under the `profiler` feature: at drawn frame `F` (counted from 0, as `--dig-at` counts) freeze the profiler as a second `F3` (`profiler freeze`) does, the pick on the tallest bar of the held 2 s, so a headless run's `--still-at` frames show the profiler page on the frozen frame; refused without the feature |
| `--profiler-tracy-sampling` | Under the `profiler-tracy` feature: turn on Tracy's call-stack sampling, context switches and system tracing (Tracy's `TRACY_NO_SYS_TRACE` left unset). Off by default: a capture then holds the engine's zones and named threads only, with no `[unknown]` ghost zones and none of the driver's threads ([`docs/profiling.md`](profiling.md)); refused without the feature |
| `--eye X,Y,Z,YAW,PITCH` | Start the camera at this point in voxels (as the HUD reads it), facing YAW degrees (counter-clockwise from +x, 90 north) and PITCH degrees up, on any source, in place of its spawn, shot, castle shot or pose; a streamed world centres on it. Refused with `--path`; a source switch starts the next source at its own camera (a live session's, a rehearsal's or a still's pose) |
| `--settled-start` | With `--headless` only (refused in a window): after the light pre-roll and before frame 0, step the stream until full residency (nothing queued or in flight, nothing pending on the mirror), then the stream and the live queue in lockstep at 40 ms a step until the queue has no job and nothing to refine on 3 steps in a row; ended by that state, however many steps it takes. Prints `settled: F full, L lod chunks, J jobs, C to refine, P provisional after S steps (R to residency, Q of the queue), T ms`; when no counter of the work (the streamer's, the mirror's, the far field's, the queue's) has moved for 30 s of wall time it prints `settled start: not settled, nothing moved ...` and the run exits non-zero without drawing a frame. `run.json`'s `settle` reads `settled`, `far unsettled` or `failed` |
| `--settle-far` | `--settled-start` (so `--headless` only) that also waits for the far field under `--far-field on`: no clip job queued or in flight on the streamer and no clip chunk pending on the mirror; then prints `settled far: levels [N, N, N] of B, mirror (...)` with each level's resident clip chunks against its ball, `settled far: unsettled, ...` when a level is short of its ball with the streamer idle. When the far field's pool is full (its uploads deferred on 64 syncs in a row, nothing uploaded, the streamer idle) it prints `settled far: stalled ...`, stops waiting for the far field, settles the rest and prints `settled far: unsettled, N deferred (pool full), ...`; `run.json`'s `settle` reads `far unsettled` |
| `--far-field on\|off` | The far field (ADR-0028, ADR-0095): clip levels of 20, 40 and 80 cm cells streamed around the eye and rasterised past the full-detail sphere to about 1 km (`--source outdoor` and `ruins`; two levels to 512 m at Portable). The banner's far row reads `far field on, 3 levels to 1024 m`; the stats HUD's `far levels` row each level's resident clip chunks against its ball, the mirror's far bytes live and the edit overlay, yellow while a level is short. It fills behind the first frame, coarsest level first, a coarser level showing where a finer clip chunk has not arrived [on in every profile where the source has a coarse path (`outdoor` and `ruins`, not with `--castle` or a `--vox` scene); off elsewhere] |
| `--sync-budget MIB` | The mirror's upload bytes a frame |
| `--sync-ms MS` | The streamed mirror's sync time a frame: selection and upload stop between chunks once it is spent, the rest pending nearest first (ADR-0089); the banner's `mirror sync 6 ms a frame` row [6; 0 is none] |
| `--workers N` | The streamer's generation workers, at least 1; the bake's listing threads take what the workers and the render and bake threads leave, at least 1, and the start-up's `threads:` line prints the sum against the logical CPUs (`svet_render::ThreadPlan`) [half the logical cores] |
| `--mirror-pack inline\|workers` | Where a streamed world's new mirror records are packed: on the render thread, or copied from the slot images the stream workers make (ADR-0056; the bytes are the same); the banner's and the HUD's `mirror pack workers` row; `U` flips it [workers] |
| `--residency R_FULL,R_LOD` | The streamed full and LOD radii in chunks, hysteresis 1 [16,24] |
| `--mirror-budget MIB` | The VRAM the mirror reserves at startup [3072 streamed; on the level what it needs plus dig headroom]. While streaming, the full radius drops a chunk after 30 frames with the mirror's pressure over 0.9 and returns after 300 frames under 0.7, down to 6 |

Budget scopes (`profiler::budget`, every build, feature or not) time a stage against its line
from one table, the same lines the stats HUD colours its rows by: `frame` (16.67 ms), `mirror
sync` (the streaming line 1.0 ms), `light queue: step` (1.0 ms, provisional: `nfr.md` has no
line for it yet), and the frame timer's GPU groups when a set is read: `gpu march` (the
frame's GPU total, 3.0), `gpu lighting` (light, temporal, probes, gather; 6.0), `gpu denoise`
(atrous; 3.0), `gpu upscale` (composite and FSR 2's passes; 1.5). With `--report`, `run.json`'s
`budget_overruns` holds one `{scope, line_ms, frames, over}` a budget: the readings and those
over the line, over the whole run. The stats HUD's row under `cpu`, `over: frame 3/240  mirror
sync 12/240  light queue: step 0/240`, counts over the last 240 frames those that read each CPU budget and
those with a reading over it, yellow with any. Under `--profiler-dump` each overrun is an
instant event (`ph` `i`) `over: <scope>` in `trace.json`, with `args.ms` and `args.line_ms`.

The stats HUD's strip is the frame ticker: one bar a frame, the last 240, the newest at the
right, with red lines at one and two 60 Hz frames (16.7 and 33.3 ms; the strip's top is
33.3; the first line is the frame's budget, `nfr.md` section 2). Under the `profiler` feature
a run always collects its last 240 frames (`--profiler-dump` only adds the dump at exit), and
the debug page has two entries: `profiler freeze` (`F3`; `off`, `armed`, `frozen at frame
N`) and `profiler dump` (no key). The first `F3` arms the freeze and shows the stats overlay
with the profiler page: the next frame over the 16.7 ms line pauses the collector and holds
its last 2 s of frames, the pick on that frame. A second `F3` while armed freezes at once, the
pick on the newest frame; one while frozen runs the collector again. While frozen the
profiler page's row reads `profiler: frozen on frame N, bar B/M, Left/Right pick` (stdout and
`--mode-text` say `profiler: frozen at frame N`), the ticker shows the held frames, and `Left`
and `Right` move the pick (its bar yellow, the column above it grey; the clips' keys while not
frozen). `profiler dump` writes the ring as it stands (the frozen frames while frozen) at once
to `profile-<secs>` under `--profiler-dump`'s directory, or under the working directory
without it, and says where. A build without the feature shows both grey, `profiler: built
without the feature`.

The readings page's `profiler page` entry (`on`, `off`; no key, ADR-0099) shows the stats
overlay with the profiler page in place of the stats rows; it also shows while armed or
frozen. The page is two rows over a strip of the last 2 s of frames (the ticker cut to the
frames whose lengths sum to 2 s, about 120 at 60 fps): at a glance `frame  main  bake  gpu` in
ms (`main` and `bake` the outermost scopes of the `main` and `svet bake` threads, `gpu` the
frame's pass total, `-` when absent), the row white under its line, yellow up to 1.5 times it,
red above, from its worst figure (`frame`, `main` and `bake` against the frame's 16.67 ms,
`gpu` against `gpu march`'s 3 ms), the mean of the last 60 frames live (read every 15 shown
frames) or the picked frame's frozen; then the state, `profiler: live, mean of the last 60
frames, F3 freezes`, `profiler: armed, freezes on the next frame over 16.7 ms` or `profiler:
frozen on frame N, bar K/M, Left/Right pick`. The scope tree of a frame is Tracy's
(`profiler-tracy`, [`docs/profiling.md`](profiling.md)) or the dump's. A build without the
feature shows the entry grey.

Every name the profiler shows reads without its parent (`mirror sync: place lights`, `light
queue: forget unheld`, `frame submit`) and has a row in `apps/flythrough/src/profiler/names.rs`:
its group (`frame`, `world sync`, `light queue`, `bake`, `stream`, `gpu`) and one line saying what
it times or counts. Beside the scopes each frame carries counters the frame loop already holds
(`profiler/counters.rs`): `stream: chunks in` and `out`, `mirror sync: chunks`, `bricks` and
`bytes uploaded`, `light queue: depth`, `frame lights`, `entities`, and the frame's
`allocations` and `allocated bytes`; the dump's `trace.json` writes each as a counter event
(`ph` `C`, `args.value`) at the frame's start.

### Session

| Flag | Does |
|------|------|
| `--autopilot` | Dig, fly 300 m out and back through the streamed cave, print the streaming readings |
| `--headless` | Render the same frames offscreen, with no window |
| `--adapter NAME` | Use the first adapter whose name contains it, ignoring case; `fallback` or `lavapipe` name the software adapter, as `SVET_TEST_ADAPTER` does. A name no adapter matches is refused: the run prints the adapters and exits 1 |
| `--hud` | Start with the stats overlay on its `perf` page |
| `--census` | Print the brick census on exit |
| `--save PATH` | Write the session's log file on exit and print the world's hash (with `--level`) |
| `--replay PATH` | Re-simulate a saved session before the first frame |
| `--logic native\|wasm[=PATH]` | The server's logic: native [default], or a component (needs `--features wasm` and `scripts/build-guests.sh`) |
| `--path cave\|showcase\|castle\|castle-sun\|outdoor\|ruins` | Fly that scene's camera path (the scene's own flags and seed 1 required; `castle` needs `--castle` in the cave; `castle-sun` needs `--source outdoor --castle` with the sparse trees and the default leaf fill, and takes any `--time`; `ruins` needs `--source ruins`; `outdoor` needs `--source outdoor` with the `outside` spawn, the sparse trees and the default leaf fill, and takes any `--sun` or `--time`) |
| `--path-mode bench\|tour` | Fly the path once by wall time with the lamp off, then exit [bench]; or loop it |
| `--report DIR` | Write `DIR/run.json` at exit (with `--path`, or with `--queue-rule-reading`: the queue's object alone, scene, path and mode `none`) |
| `--tester` | Only movement, look, the dig, `F1`, `T` and `Esc` act |
| `--pad on\|off` | Read a gamepad in a window [on; never headless or under the autopilot] |

### World

| Flag | Does |
|------|------|
| `--source cave\|level\|showcase\|outdoor\|ruins` | The world: the streamed noise cave [default], the bounded level, the showcase cavern (a bounded 72 m hall lit by four ores; light radius 19 and its `hall` shot unless told otherwise; no `--save`, `--replay`, `--vault`, `--autopilot`, `--room` or `--castle`), the streamed outdoor hills with a cave mouth under a sky (no `--level`, `--vault`, `--room`, a rig, `--save` or `--replay`), or the streamed ruins demo world (the `ruins` crate: a 2 km basin eroded once from the seed at start-up, about 1 to 2 s on the dev box, with rock beds of their own colours and lakes, in a plain plateau beyond; ADR-0110) under the same sky, started at its `lake` shot (refuses what the outdoor hills refuse; its rows come from the crate's own material file, which the window does not reload). The banner's line starts `source NAME` |
| `--spawn outside\|inside\|forest\|grove\|edge\|vista\|south\|far-south` | Where `--source outdoor` starts: 30 m before the cave mouth facing it, 2 m up [default], 3 m inside the tunnel facing out, 64 m north of the mouth facing north, 2 m up, 10 degrees down, the same in the core of the giant grove nearest the forest spawn on the seed's region map (`grove`), or on the border between a grove and a glade nearest it (`edge`); `vista`, `south` and `far-south` stand 30 m over the ground facing north, level, at the forest spawn's column, at y -2624 (the forest across levels 1 and 2) and at y -5568 (across levels 2 and 3) |
| `--trees none\|sparse\|forest` | Trees on the outdoor hills: a scatter (ADR-0091) of about 360 or 3800 trees at least 30 voxels apart over a 3072-voxel box between the mouth and the forest spawn; the banner's source reads `outdoor, trees NAME` [sparse] |
| `--vines on\|off` | Vines hung under the lips of the outdoor hills and their trees: the hills (and the forest) stream through the vines' decoration pass, a several-fold dearer chunk. The `streaming the outdoor hills` line names `vines on` or `vines off`; the banner names `vines on` [off] |
| `--tree-form classic\|grown` | The outdoor trees' prefabs: a trunk and a hashed sphere of leaves, or grown by space colonisation at load (broadleaf, conifer and bare trees, the broadleaf and bare with roots laid on the ground, shrubs with the clump and the patch, and logs resting on flat ground, in three layers); the banner's source reads `outdoor, trees NAME, tree form grown` for the grown form [classic] |
| `--woods first\|sizes\|biomes` | The grown form's layers: `first`, its three (trees, shrubs, logs); `sizes`, one layer per size class (giants of 38 to 58 m, tall trees of 13 to 24 m in five species, the grown trees, shrubs, logs), each kept off the larger ones by a cross radius; `biomes`, the sizes over the whole hills by region (307 m regions of mixed wood, conifer stand, giant grove, glade and scrub, each with its own densities, species mix and ground row). The banner's source adds `woods sizes` or `woods biomes` [first] |
| `--leaf-shadow brick\|voxel\|absorb` | How a canopy shadows the sun and the sky: as its 8^3 bricks (a light's shadow ray stops where it enters a brick holding leaves, so no fleck shows through), voxel by voxel, or as a transmittance (the key light's ray and the sky rays pass the leaves, attenuated by `exp(-0.15 x)` over the path `x` in voxels through them); the banner reads `leaf shadow brick` or `leaf shadow absorb` with a sky set and names nothing for `voxel` [voxel] |
| `--sun EL,AZ` | Fix the sun at this elevation and azimuth in degrees (clockwise from north, 180 south), the moon opposite; the menu's `time` and `day cycle` leave it, and the banner reads `sun EL/AZ fixed` in place of the time |
| `--time HH:MM` | The time of day the sky starts at, latitude 45 at an equinox [12:00]; the banner names it while a sky is set |
| `--day-cycle` | Start with the day cycle running, as the menu's `day cycle` entry sets it (a reading lever for the key light's re-bake under a moving sun) |
| `--day-length S` | Seconds for a whole day while the cycle runs (the menu's `day cycle`) [1200] |
| `--sun-radius DEG` | The sun's angular radius, 0.05 to 10 degrees: a wider disc softens every sun shadow (the real sun's is 0.2665) [3] |
| `--moon-radius DEG` | The moon's angular radius, 0.05 to 10 degrees: its disc in the sky and its shadows' softness [3] |
| `--sky-rays N` | Cosine-weighted sky rays a lighting pixel casts where no baked sky visibility is fresh, 0 (bake only) to 4; the banner names the count [1] |
| `--sky-history N` | Frames the sky rays' running mean (the visibility pair) holds at most, 1 to 1024 [64]; the banner names it when not the default |
| `--key-history N` | Frames the key light's visibility mean (the pair's `g`) holds at most, 1 to 1024 [256]; the banner names it when not the default |
| `--key-far baked\|column\|ray` | The key light's visibility where a voxel is small on screen (ADR-0079), with no ray and no screen history: `baked` reads the store's baked value per brick direction over the sun's disc where fresh, else the column map's horizon toward the sun (softened by the disc's radius), a switch between the two riding one fade; `column` reads the horizon at every far face; the band is blended or stepped by `--key-far-mix` and a near pixel's restarted mean is seeded from the estimate, so with `--light-history off` (the default) every world face shows the estimate at every distance: under `column` the sun's shadow is the column map's, with no penumbra but the horizon's ramp and no sun under cover (ADR-0082); `ray` casts the per-pixel disc ray everywhere; the banner reads `key far baked`, `key far ray` or `key far column, key far mix blend` with a sky set (nothing for the default), and the menu's lighting page switches both (`key far` cycles baked, column, ray; `key far mix`) [column] |
| `--key-far-mix blend\|step` | Inside the far normal's band under `--key-far baked` or `column`: the ray's mean blended to the far estimate by the band's weight, or the estimate from the weight's half; with `--light-history off` both show the estimate alone and the choice only moves where the ray is cast [step] |
| `--light-history on\|off` | The light passes read last frame's lighting through their history test (`Lighting::light_history`, ADR-0082); off, every lighting pixel is this frame's alone and the upscaler keeps its own history; the lighting row and the banner read `light history on` while it is on, and the debug page's `light history` switches it [off] |
| `--light-history-far on\|off` | With `--light-history off`, a lighting pixel whose voxel is small enough on screen that the far normal's weight is 1 reads last frame's lighting (`Lighting::light_history_far`, every profile's) and keeps the a-trous filter's spatial variance at every age, so a still far face keeps its first frames' picture; every nearer pixel is this frame's alone; the lighting row and the banner read `light history far off` while it is off, and the debug page's `light history far` switches it [on] |
| `--landing-fade on\|off` | A landing block's sky visibilities ride the store's fade with its direction values and key visibilities (`Lighting::landing_fade`); off, they change in the frame the block lands and only the light history softens it; the banner reads `landing fade on`, and the debug page's `landing fade` switches it [off] |
| `--source-fade on\|off` | A landing's switch of source fades (`Lighting::source_fade`): a block records the frame its chunk's first block landed, and where a pixel takes no light history its sky term mixes from the column's answer to the block's baked term over 16 frames; off, the term switches in the frame the block lands; the banner reads `source fade on`, and the debug page's `source fade` switches it [off] |
| `--dig-hold on\|rays\|off` | What a dig shows until its re-bake lands where a pixel takes no light history (`Lighting::dig_hold`). Every edit box is held from its frame until the live queue holds no dig and 17 frames more. `on`: at the edit each brick the box dilated by one voxel touches takes a record in the light store made on the CPU against the world, a value per cell and direction: the up visibility of the nearest store record at or above the cell (the surface the dig cut through; else the chunk summary's), no more than the cell's own old record's, times the square root of the share of 12 fixed rays from the empty voxel before up to 8 of the cell's faces of that direction that leave 16 voxels without meeting an opaque voxel (a ray that does not rise is closed), at least 0.02; the light pass reads it as any record (no ray, no pair kept) and the store fades it to the bake's record over the dig's fade (4 frames) when the job lands; a ring face whose record the dig marked stale keeps its record's baked term. `rays`: the ring as `on`, and the box's sky visibility takes its pair's history over the cast rays, seeded by the stale record or the column's answer. `off`: the ring shows the cast ray's seed and the hole the seed's estimate until the re-bake lands. The banner reads `dig hold rays` or `dig hold off`, and the debug page's `dig hold` cycles it [on] |
| `--dig-estimate surface\|depth` | The record a dig holds under `--dig-hold on` until its re-bake lands (`Lighting::dig_estimate`). `surface`: the value `--dig-hold on` names, at least 0.02 of the open sky, and a cell with no face its base at least 0.02. `depth`: no floor on any path; a ray that leaves 16 voxels counts open only where it goes on to the height the removed surface's record was read at, the share of the 12 rays slides toward its root (the share itself up to one ray, its root from two), and a value under one byte is written 0, so a dug face none of whose rays climbs out holds 0 and rises to its baked light over the dig's fade. Either way only the faces the dig made change; the rest read what they read before. `surface` flashes at depth: a dug face starts brighter than its landed light (the owner's window, Plan 0105). The banner and the HUD's lighting row read `dig estimate surface` [depth] |
| `--penumbra disc\|approach` | The key light's penumbra near (ADR-0079): `approach` casts one shadow ray toward the sun's or moon's disc centre and scores how close it passes the rock beside it (a voxel of an absorbing material, such as `--leaf-shadow absorb`'s leaves, does not count), times the ray's transmittance, taken as the value with no history: the same every frame, on the lit side of an edge only; with `--light-history off` and `--key-far column` (the defaults) a world face casts no key ray for it, and it scores `--key-cover ray`'s ray where that is cast and changes nothing else; `disc` casts one ray a frame toward a random point of the disc and keeps its running mean, which is shown only where the mean has a history: with `--light-history off` and `--key-far baked` or `column` (the defaults) a world face shows the far estimate instead and no disc penumbra, and an entity or a field surface shows the frame's one sample; the banner reads `penumbra approach` with a sky set (nothing for the default) [disc] |
| `--sky-normal face\|smoothed` | The normal a cube face's baked sky light reads its visibilities by: the face's own (the far normal's blend far off), or the 27-count gradient's at every distance, so a tread and a riser of a one-voxel stair read the slope's blend; the surface and the sun keep the face normal; the banner reads `sky normal face` with a sky set [smoothed] |
| `--key-cover off\|ray` | The source that adds the key light back on a cube face where its column horizon (read at the hit) reads under 1; the face shows the larger of the horizon and the source, so a source only adds (ADR-0084, Plan 0100 Phase 6). `ray`: near (the far normal's weight under one half), one ray from the face's centre toward the sun's or moon's disc centre, times its transmittance through absorbing leaves, cast every frame with no random number and no history; `--penumbra approach` scores its closest approach instead, `--key-cap` caps its length; past the half the horizon alone. Entities, field surfaces, `--light-history on` and `--key-far ray` are as without it. Named on the lighting row and in the banner off `off`; the debug page's `key cover` cycles it. Default `off`. |
| `--no-record-sky binary\|parents` | The sky visibility a cube face shows while its own cell and its chunk's summary hold no sky record (ADR-0103): `binary` the column test, 1 above its column's top of solid, else 0; `parents` the level-1 then level-2 parent's record, then the graded horizon (over 8 azimuths of the column map, the cosine-weighted share about the face's normal of the directions above it, the bake's estimator); a value from a parent is at most 0.15 (`COVER_CAP`) where the face is covered (lifted off it, under its own column's top), since a parent's mean counts a roof's top and the floor under it alike. A chunk whose summary is stale (a dig's job queued) keeps the ray. Named on the lighting row as `no record sky ARM, no record hold HOLD`, the default included; the debug page's `no record sky` cycles it and `no record hold` flips the hold. Default `parents`. |
| `--no-record-hold held\|seeded` | What a no-record face does with that value: `held` shows it with no sky ray until the face's record lands, the landing mixed from it over 16 frames under `--source-fade on`; `seeded` casts the sky ray and seeds its reset pair from it (with no light history the seed is what shows). Default `held`. |
| `--sky-bounce B` | The baked sky light's bounce floor, 0 to 1: this share of a face's visibility is its brick's six visibilities' mean weighted toward the normal (no ray); the banner reads `sky bounce B` with a sky set [0] |
| `--key-cap V\|off` | The key light's shadow ray's length in voxels, past which a face counts lit (a slow adapter's lever, Plan 0096 Phase 6; 1536 its first guess); the banner reads `key cap V voxels`. Default off. |
| `--sky-down-skip on\|off` | No sky ray from a face whose normal points down: its sky visibility reads 0 (a slow adapter's lever, Plan 0096 Phase 6); the banner reads `no sky ray looking down`. Default off. |
| `--sky-anchor N\|none` | While a sky is set, the auto exposure opens at most `N` EV (-4 to 12) over the exposure that puts a sunlit horizontal face of albedo 0.5 at mid-grey (the sky's and the key light's irradiance on it, each frame), so a noon tunnel stays dark; the anchor lowers the constant ceiling under it and never lifts it over it (a dark sky, as at night, leaves the constant ceiling); the banner reads `sky anchor N` (nothing for the default, none) and the exposure row `ceiling +X EV (anchor N, sky S %)`. `none` keeps the constant ceiling [none] |
| `--sky-anchor-share X\|off` | The share of the metered view that is sky (over 0 to 1) at and over which the sky anchor holds in full; under it the ceiling releases toward the constant one, log2-linear in the share and all the way with no sky in view, and moves at the exposure's rate (ADR-0076 rule 5), so a tunnel exposes for its walls and the view out of a cave does not blow out; the exposure row reads `(anchor N, sky S %)`, the banner `sky anchor share X` (`sky anchor share off`; nothing for the default). `off` holds the anchor whatever is in view [0.00390625: 1/256] |
| `--sky-anchor-floor X\|off` | The share of the hemisphere over the camera's floor that is open sky (over 0 to 1; the baked `+z` sky visibility of the first record under the eye, the eye's chunk summary out of reach, ADR-0081) at and over which the sky anchor holds in full whatever is in view: the anchor holds by the larger of this share over `X` and the view's over `--sky-anchor-share`, so a forest floor in shade keeps the daylight ceiling and a tunnel or cave, whose floor sees no sky, still releases. The share is smoothed over 1 s before it reaches the exposure and reads absent (the view's share alone) until a record under the eye is baked; the exposure row reads `(anchor N, lift L, sky S %, floor F %)` (`floor -` while absent), the banner `sky anchor floor X` (`sky anchor floor off`; nothing for the default). `off` anchors by the view alone (the before) [0.0625: 1/16] |
| `--sky-anchor-lift L\|off` | By day, where the sky anchor releases (too little sky in view and over the floor), the ceiling's target opens at most `L` EV (0 to 12) over the anchored ceiling instead of up to the constant one: `min(max, c_a 2^L)` is the release's top, the two shares still place the target between it and the anchored ceiling (ADR-0081, amended), so a tunnel or cave stays dark against the daylight it is cut from; `0` holds the anchor everywhere; a dark sky, as at night (the anchored ceiling at the constant one), is untouched. The exposure row reads `lift L` after the anchor (`lift off`), the banner `sky anchor lift L` (`sky anchor lift off`; nothing for the default). `off` releases to the constant ceiling (the before) [4] |
| `--column-wait on\|off` | `on`: the live queue bakes a chunk once every column over its reach holds all the chunks the streamer will hold (the sky rule's tops are final); `off`: once none of those chunks waits to upload, and a chunk baked under a column not yet final bakes again once when it is if a column top over its reach moved since (else its mark clears with no job), ahead of the first bakes when it is in view (faster first light, a provisional sky meanwhile). The banner names `column wait on` [off] |
| `--dump-black` | Once a second while the store's black count is over 0, print the lighting pixels with no record value grouped by the chunk they hit: its distance in chunks, whether it holds a block, its queue tracks, the chunks that hold its columns from final and whether its reach crosses the full radius (the queue's own test, as `--reach partial` reads it). Counts the store's reads; the banner names `dump black` [off] |
| `--exposure-max EV` | The auto exposure's constant ceiling in EV, -16 to 8; the exposure row names it as `ceiling +X EV` [+4] |
| `--exposure-rate EV/s` | The most the auto exposure moves toward its target a second, 0 to 64, `0` for no cap (ADR-0076 rule 5); a frame steps at most `EV/s` times its own time, and no further than a 15 fps frame's; the banner reads `exposure rate N EV/s` when not the default [3.75: 1/16 EV a frame at 60 Hz] |
| `--exposure-highlight P\|off` | Highlight protection: the auto exposure is also capped so the level over which the brightest `100 - P` percent of the view lies (each hit pixel's brightest channel, the largest per 8 x 8 meter tile; sky pixels never set it) maps at or under 0.95 after the tone curve, smoothed at the eye's own rate; 50 to 100, `off` lets the bright tail clip. A view with no bright tail leaves the cap over the ceiling. The HUD's exposure row reads the cap as `hi +X EV`; the banner reads `exposure highlight P` while it is on [off] |
| `--exposure-highlight-pull EV\|off` | The most highlight protection pulls the auto exposure under the one it holds with the protection off, 0 to 16 EV: the eye is clamped under `max(cap, min(e, ceiling) 2^-K)`, so a view full of bright tiles (a lamp-lit wall, an ore vein close up) darkens it by at most `K` EV; `off` leaves the cap alone. Unset in the cave, `K` is 1.5 [1.5 for the cave, else off] |
| `--exposure-strength K` | How far the auto exposure compensates, over 0 to 1 (`AutoExposure::strength`): the eye steps toward `pivot + K (meter - pivot)` in EV instead of the meter, the pivot being the sunlit ground's exposure (a horizontal face of albedo 0.5 at the key, the sky anchor's base) while a sky is set, with `--sky-anchor` on or `none`, else exposure 1. At 0.5 a scene 3 EV off the pivot moves the eye 1.5 EV: dark places read darker, bright ones brighter. How far, not how fast: the time constants, the rate cap, the limits, the ceiling and highlight protection act on the pulled target. The banner reads `exposure strength K` and the HUD's exposure row `strength K` when not 1, the banner when not the default; under a sky at K under 1 the row's `settles` is hidden (its pivot is the GPU's) [0.5] |
| `--sky on\|off` | A sky over the world [on for `--source outdoor` and `--source ruins`, else off] |
| `--aerial on\|off\|N` | The aerial perspective (ADR-0030), the switch of both media (`off`: neither the haze nor the mist): each hit's light through the air between it and the camera, read from a 32 x 32 x 32 volume of the atmosphere built each frame. `on` turns it on with the aerosol's haze at its peak `S` = 300 times physical on the view path (the sun's own path and the sky stay physical), a Koschmieder visibility near 3 km at the peak (3.912 / (4.4e-6 S) m; the owner's pick, 2026-12-06); a number `N` (1 or more) turns it on with the peak `S` = `N` (about 0.9 km at 1000, 9 km at 100), named on the lighting row and in the banner as `haze xN` when it is not 300, and in the menu's entry, so far hits converge on the lit haze's colour; a downward miss over the mist's base takes the haze as the base plane would. Both media are scaled by the sun's height `z` (its direction's zenith cosine) by `f = exp(-(z / 0.35)^4)`, the haze `1 + (S - 1) f` and the mist's density `D f`: their peaks near the horizon (about 0.99 at 06:30 and 17:20), 0.40 at 20 degrees, 0.016 at 30, and the same under the horizon. Neither medium reaches a pixel whose hit sees no sky while the camera stands under cover (a cave, a sealed room), and both fade over a few metres walking in. The lighting row reads `aerial off` with a sky set; the menu's `aerial` entry steps on, off, keeping the peak [on] |
| `--mist off\|dawn` | A ground mist on the sky (ADR-0030), on while `--aerial` is: `dawn` is `D` = 30 per km at its peak at and under its base (scaled by the sun as the haze is), falling by e every 8 metres over it, the base on the scene's level (the ruins' first lake's water, else the outdoor hills' base). Integrated in closed form along each pixel's ray, hits and misses alike (a level or downward miss under its base never leaves it), lit by the sky's mean radiance and the key light through its own slant depth (Henyey-Greenstein, g 0.6), with no shadow. With no `--mist` the outdoor hills start with the dawn mist and every other source with none (the haze alone). The lighting row reads a mist other than its source's (`mist off` on the hills, `mist dawn 30/km 8 m` elsewhere); the menu's `mist` entry (look page) steps off, dawn [dawn under `--source outdoor`, else off] |
| `--switch-at F,..` | Switch the source at these frames, as the menu's `source` entry does, and print the spawn's hash at the end |
| `--switch-to cave\|level\|showcase\|outdoor\|ruins` | The source every in-process switch (`--switch-at`, the menu's `source` entry) goes to, instead of the next in `--source`'s order |
| `--spawn-hash` | Print the voxel hash of the chunks within 2 of the spawn's chunk at the end, after the last frame waits for the stream's chunks in flight to arrive (a `mark:` line names the wait's ms and the chunks); the hash `--switch-at` implies does not wait |
| `--level` | The bounded level (as `--source level`) |
| `--thin-rig` | A bounded scene of thin features for the field look |
| `--seam-rig` | A bounded scene of seams for the field look |
| `--room METERS` | A closed cube of air of that edge, 1 to 100 m |
| `--shot NAME` | The shot the camera starts at, on a source that has shots: the showcase's `hall\|chasm\|crystals` [hall], the ruins' `lake\|canyon\|overlook\|facade\|cliff` [lake] (placed by the first lake site from the origin) |
| `--pose vein\|patch\|beacon\|NAME` | With the level: a still camera, the settle rig's (`vein`, `patch`, `far`, `vein-flight`) or the beacon vein's (`beacon`, 10 m out from the beacon nearest the spawn with a dim and an ordinary vein in view; `beacon-far`, 30 m out on the same line facing it, `--glide 20` flies to `beacon` in 10 s) |
| `--walk` | Start in walk mode (on a bounded world) |
| `--glide V` | Move along the heading at `V` voxels a second |
| `--vault` | A 16-voxel room with an indestructible shell 10 m along +x from the spawn |
| `--castle` | A generated castle in the streamed cave's hall; under `--source outdoor` on the hills, its floor one voxel over the ground at the gate, its box over the floor (and 1 m on its sides and above) cleared to air, its plinth of castle stone down to 10 m under the floor, the gate west, north of the cave mouth (`castle: placed at [X, Y, Z]`); its path is `--path castle-sun` |
| `--castle-out PATH` | Also write the castle's `.vox` (implies `--castle`) |
| `--castle-shot gate\|nave\|window\|dungeon\|crossing\|apse\|aisle\|exterior\|ward\|ramp\|wall\|loggia\|approach\|skyline` | The castle pose to start at (implies `--castle`); `gate` is the cave's spawn in the hall, and on the hills over the ramp's foot looking up its first leg; `nave` looks west along the vault at the rose, `window` at the north aisle's flyers from outside, `crossing` up the lantern at its oculus, `apse` east into the choir, `aisle` along the north aisle, `exterior` at the west front from the ward. The hills' crusader fortress only: `ward` along the outer ward to the great hall's loggia, `ramp` up the ramp's second leg at the gate's towers, `wall` along the outer wall's walk, `loggia` along the loggia's arcade, `approach` from the outer gate up the processional way at the inner gate and the church's west front, `skyline` over the outer wall's south-west corner at the church's spires; the cave refuses these with an error naming `--source outdoor`, and the hills refuse `dungeon` (the cave's) |
| `--crisp none\|rock\|all` | The table rows marked crisp, which the field look draws as cubes [none] |

### Look

| Flag | Does |
|------|------|
| `--look PRESET` | The starting preset: `face` (honest cubes with the far normal; named here, with it off), `field` (the smooth surface, opt-in), `trilinear8`, `gradient27` [face] |
| `--face-mix K` | The preset's face mix, 0 to 0.5 |
| `--far-normal LO,HI` | Face mode's far normal band in pixels a voxel (every profile's 4..8, ADR-0082); the menu's `far normal` steps 4..8, 8..12, 2..6, 1..2, off [4,8] |
| `--band-census` | Print the field surface's band census |
| `--view VIEW` | `shaded`, `normals`, `hitmask`, `steps`, `cracks` or `albedo` [shaded] |
| `--translucent-layers N` | Translucent voxels composited before the hit [4; 0 ignores them] |
| `--cutaway auto\|on\|off` | The cutaway view's start state [auto: on while the camera is in rock] |
| `--internal-scale 1\|1.5\|2` | The output size over the internal size [1.5] |
| `--sharpen S` | FSR 2's sharpening, 0 to 1 [0.5] |
| `--upscaler off\|fsr2` | The upscaler; `off` renders at the output size [fsr2, or off at scale 1 but under `--profile high`] |
| `--pan DEG_PER_S` | Turn the camera at a constant yaw rate (the menu's `pan` entry stops and starts it) |
| `--jitter-phases N` | FSR 2's jitter phase count, 1 to 1024 |
| `--dither on\|off` | FSR 2's static one-level dither [off] |
| `--color-speckle off\|on\|A` | The voxels' colour, layer 1 (ADR-0090): a fixed per-voxel speckle of four shades, the albedo times `1 + A s` with `s` one of -1, -1/3, 1/3, 1 from a hash of the voxel; on the showcase's palette rows, the hills' grass, soil and rock and the cave's rock, ore and shell, none on another source; `on` at each row's pick (0.05 on the grass and the soil, 0.1 on the rest), `A` at amplitude `A` on every row, 0 to 0.3; the menu's `voxel color` row steps the layers, its `speckle amount` row steps `A` [the profile's: on] |
| `--color-drift on\|off` | The voxels' colour, layer 2 (ADR-0090): the brightness scaled by `1 + A n`, `n` a value noise over cells of `--color-drift-cell` metres read at each voxel's centre and `A` `--color-drift-amount`, and the hue of the brighter half turned toward a dry yellow (up to 0.04 of a turn at the preset's amount; none on a grey row or one far from yellow), on the same preset rows [the profile's: on] |
| `--color-drift-cell M` | The drift's cell in metres, 16 to 64 [48] |
| `--color-drift-amount A` | The drift's brightness amount on every preset row, 0 to 1; at 0.5 the factor spans 0.85 to 1.15 over about 90 % of the ground; the hue's turn scales with it; the menu's `drift amount` row steps it [0.5] |
| `--color-drift-octave on\|off` | The drift's second octave: a value noise over 6 m cells at half the weight added to the first; the menu's `drift octave` row turns it [the profile's: off] |
| `--color-ramp on\|off` | Layer 2's arm, the AO ramp: the preset rows' albedo replaced by a colour along a dark, mid and bright one (0.3 to 0.35 of the albedo toward a damp green, 0.7 of it, the albedo) by the openness of the hit face's corners, from its 8 neighbours one voxel out [the profile's: on at `rich`, else off] |
| `--color-grain on\|off` | The voxels' colour, layer 3 (ADR-0090; off in every profile): the albedo times `1 + g w n`, `n` a value noise in each face's plane at `--color-grain-cells` cells a voxel, `g` the preset rows' amplitude (0.15), `w` a smoothstep over the voxel's size on screen in output pixels across `--color-grain-px`, none under its low end; the menu's `voxel grain` row turns it [off] |
| `--color-grain-px LO,HI` | The grain's fade band in output pixels a voxel; LO is raised to twice the cells, so a grain cell is drawn over 2 output pixels or not at all [8,16] |
| `--color-grain-cells C` | The grain's cells a voxel on each of a face's axes, 4 to 8 [4] |

### Lighting

| Flag | Does |
|------|------|
| `--lamp on\|off` | The headlamp [off] |
| `--lamp-kelvin K\|white` | The headlamp's colour: a black body's at `K` kelvin, 1700 to 12000, at unit luminance so the lamp's brightness and the exposure stay (`svet_render::LightSettings::kelvin_color`), or `white`; the mode line names it after `lamp on` (`lamp on 3500 K`) [3500, a warm white; the owner's pick of 2026-12-03] |
| `--lamp-bounce on\|off` (alias `--indirect`) | The lamp's bounce from the probe volume, ADR-0043 [on] |
| `--shadow-walk full\|coarse` | The walk shadow rays take [coarse] |
| `--store-read face\|normal` | How a cube face reads the store, ADR-0049 [normal] |
| `--light-weights normal\|face` | The normal the light's filters compare [face] |
| `--young-filter luma\|edges` | The a-trous weights at a pixel younger than 4 frames: all, or plane and normal only (the menu's `young filter`) [luma] |
| `--entity-light own\|world` | An entity's emissive light: its own sample, or the baked light of the world faces around it (the menu's `entity light`) [world] |
| `--filter on\|off` | The a-trous filter runs [on] |
| `--atrous-iterations 1\|2\|4` | The a-trous iterations a frame runs while the filter is on; the menu steps them [4] |
| `--light-radius N` | Chunks whose emitters light the frame, 0 to 64 [4; 19 on the showcase] |
| `--light-floor F` | A list light reaches `sqrt(intensity / F)` voxels, `F` 0 or more; 0 is no reach (ADR-0044) [0.1] |
| `--history edits\|gradient` | What kills the temporal history [edits] |
| `--lighting full\|half` | The lighting passes' resolution [half] |
| `--probe-spacing N` | Voxels between probes, 4 to 64 [16] |
| `--probe-rays N` | Rays each updated probe traces, 1 to 64 [64] |
| `--probe-slices N` | The probes refreshed a frame, one in N: 8, 16 or 32 [8] |
| `--emissive-ore on\|off` | The ore glows and lights the cave [on] |
| `--ore-kinds one\|three` | The cave's ore veins in one brightness, or dim, ore and rare beacons (default three): on the cave and the level, each vein takes one kind, the rows `ore dim` and `ore beacon` of the material file; the banner reads `ore one` or `ore three`, `run.json` records the kinds and their shares, and a `--save` writes cave version 1 or 2 (3 at another `--beacon-share`), which `--replay` follows [three] |
| `--beacon-lights 0\|1\|2` | The nearest beacon veins that also light the cave as list lights, after the headlamp's slot: each a point light just out of its vein's face nearest the vein's peak, of intensity 18 (its term at 1 m the vein's baked term at 5 times the ore), rescanned within 64 m when the camera enters another chunk or a listed peak is dug; the banner reads `beacon lights N` on the cave and the level [0] |
| `--beacon-light-intensity F` | Each beacon list light's intensity, above 0: 18 matches the vein's baked term at 1 m and reaches 1.3 m at the default light floor, about 600 reaches about 7.7 m; the banner reads `beacon lights N at F` while `--beacon-lights` is above 0 [18] |
| `--beacon-share P` | The percent of veins drawing the beacon kind under three kinds, 0 to 60, the dim's 40 % kept (2.5 is shares `[26214, 1638]` out of 65536); the banner reads `P % beacons` after `ore three`; a `--save` at a share other than 5 writes cave version 3, which `--replay` refuses [5] |
| `--lamp-toggle N` | Switch the lamp every `N` frames |
| `--entities N` | Start with `N` of the library's selected entry (voxel-model entities) on a 3 m ring around the spawn [0] |
| `--lights N` | Start with `N` list lights on a 3 m ring around the spawn [0] |
| `--lights-bounce on\|off` | The `--lights` ring's lights feed the lamp's bounce channel [off] |
| `--entities-walk on\|off` | The wander starts, as the menu's `wander` sets it: every placed body wanders, the built-in walkers walk their circle [off] |
| `--model PATH` | View a `.rig` and the `.vox` it names (the library is `apps/flythrough/assets/entities/<name>/<name>.rig`, [entities.md](entities.md)): it is the library's first entry, selected, so `` ` `` and `--entities N` place it (a rig of the library itself is that entry, not a second one); a saved change to either file reloads its instances only |
| `--clip NAME` | The `--model` clip to play first [the rig's first] |
| `--watch-shaders [DIR]` | Read the renderer's WGSL modules from `DIR` four times a second [`crates/svet-render/src/shaders` of the tree the binary was built from; a tester archive has none and prints `shaders: no directory`]. A saved change rebuilds the frame's pipelines that join the module (the hit pass, the frame's passes, the composite's FSR 2 variant; not the bake, FSR 2, the sky's LUTs, the field or the exposure) and the banner reads `shaders: reloaded composite.wgsl, 3 pipelines, 712 ms` (the pipelines' creation); a compile error prints wgpu's message and draws its first three lines in red at the window's top while the old pipelines keep drawing, until a save compiles. The constants `frame/compose.rs` writes into the prelude, a pass's pipeline constants and its bind group layouts come from Rust: a change to one is a rebuild. The debug page's `shaders` row reads `off`, `watching DIR` or `error (file:line)`; `Enter` on it reloads at once. A large module freezes the window while the driver compiles it (`light.wgsl` about 26 s on the RTX the first time, under 0.1 s once cached); NVIDIA's full shader cache stops keeping new entries, so clear `~/.cache/nvidia/GLCache` |
| `--materials PATH` | The material table file [`materials.txt` in the assets folder (`apps/flythrough/assets`, or `assets/` beside a packaged executable); the built-in copy when that is missing]. Each scene takes its rows by name; while the window is open a saved change of colour, roughness, opacity or emission shows within a second (`materials reloaded`, the emissive chunks re-baked), a row added, removed or renamed or a class changed (`flags`, emitting or not) waits for a restart (`materials: shape changed, restart`), and an error names its line. A `--model` whose `.rig` has no `material` line for a palette entry takes the entry's colour and MagicaVoxel material as a row (`vox #rrggbb ...`, the HUD's `rows +N`) |
| `--vox PATH[@x,y,z][*k]` | Place a MagicaVoxel scene in the streamed cave, or on the outdoor hills under `--source outdoor` (ahead of `--spawn`), at the start ([structures](../apps/flythrough/assets/structures/README.md)): its palette as material rows (glass, glow, metal), hidden layers left out, mirrored groups mirrored, `k` world voxels per `.vox` voxel per axis (1 to 4) [1]; its box's minimum corner at `x,y,z`, or 3 m ahead of the spawn, its base 1.6 m below it |
| `--vox-clear on\|off` | Carve `--vox`'s box, and 1 m on its sides and above, to air first [on] |
| `--vox-op` | Place `--vox` as logged ops instead of through the cave's source: a stamp of written air over the box (with `--vox-clear on`) and a stamp per placement, submitted on the first tick (a chunk not resident is written when it arrives), so the two paths can be compared |
| `--structures-dir DIR` | The structures library: every `DIR/<name>/<name>.vox` is a belt item after the entities, then the castle; each file's palette rows join the world's table at the start (`structures: N entries, +R rows`) [`structures` in the assets folder: `apps/flythrough/assets`, or `assets/` beside a packaged executable] |
| `--library-dir DIR` | The entities library: every `DIR/<name>/<name>.rig` is an entry, in name order; `--model`'s rig comes first. A missing or empty library gives the built-in walker [`entities` in the assets folder: `apps/flythrough/assets`, or `assets/` beside a packaged executable] |
| `--fade-reading` | Headless: dig, settle, switch the lamp off and print how the light fades |
| `--exposure auto\|E` | Adapt like an eye, or a fixed exposure [auto] |
| `--adaptation eye\|symmetric\|instant` | The auto exposure's preset [eye] |
| `--adapt LIGHT,CONE,ROD,FLOOR` | The preset's time constants and cone floor |
| `--metering center\|average` | How the meter weights the frame |
| `--exposure-comp EV` | The auto exposure's compensation in EV, -4 to 4; the banner names it when it is not 0 [0] |

### Light store and queue

| Flag | Does |
|------|------|
| `--bake-slice MS` | The queue's slice a frame, 0.1 to 100 ms [1.5] |
| `--bake-budget frame:MS\|second:MS,CAP` | The queue's budget, ADR-0052 |
| `--coarse N` | The coarse pass's samples a brick direction, 0 to 4096 [256] |
| `--near R` | Chunks baked in full before the first frame, 0 to 8 [1]. A streamed world loads these chunks dilated by the light radius (the near chunks' light footprint: 1 191 chunks at near 1, 2 033 at near 2, at radius 4) before the rest of its full ball, at start and in flight, ADR-0104; stdout's `streamer: reach first` line names it, the loading screen's near row reads `lighting the near chunks: 22 / 27, streaming 840 of 1 191 reach chunks` while footprint chunks are owed, and `pre-roll reach: ... whole at step S` prints with the chunks resident full then |
| `--pre-roll-drain SECONDS` | From the first drawn frame hold the camera (keys and the menu still act) and bake at 40 ms a frame until the queue has no job and no coarse chunk left for 1.5 s or `SECONDS` pass, 1 to 600; then the budget returns. The banner reads `pre-roll: draining J jobs, C coarse chunks to refine, ... HOLD STILL`, then `pre-roll: landed` or `timed out`; stdout closes with the far lighting pixels' (over 15 m) share whose store record is fresh |
| `--pre-roll full\|near\|off` | Where the start-up's light pre-roll ends: `full`, the near chunks in full and then the coarse pass for up to 5 s of work; `near`, at the near chunks (the coarse box at 0 ms: the coarse pass runs in the live queue behind the first frame, on the bake thread where it is on); `off`, at once, with no near chunk held (a reading's arm). The live queue after the first frame is the same in all three (`--near` and `--coarse` set it). The banner's and the HUD's queue rows read `pre-roll full`, `near` or `off` beside `bake thread on\|off`; the first opening after the pre-roll prints `first frame light:`, the chunks still waiting (blank/coarse) in the near shell, in view and out. `near` and `off` refuse `--pre-roll-drain`; with `--pre-roll-stepped` they keep their 0 ms box. The rows name the mode in effect, given or by default [`near` in a window over `outdoor`; `full` in a window over every other source (the streamed `cave`, the bounded `level`, `showcase`, a room or a rig), under `--headless`, and with `--pre-roll-drain`; the tester's runs, in a window, take the window's] |
| `--full-first off\|N` | The queue's full-first radius after the pre-roll [`--near`'s] |
| `--missing-light black\|neighbor\|parent\|chain` | What a face with no baked value reads, ADR-0053 [chain] |
| `--reach full\|partial` | Whether a near-band chunk waits for its whole light reach (a mid- or far-band chunk whose reach crosses the full radius bakes from the chunks resident either way, ADR-0080) [full] |
| `--bake-drain off\|DRAIN,LINE` | The live queue's slice a frame in ms while a chunk in view waits for its tier's record (at least `--bake-budget`'s) and once none does, each 0.1 to 100; `off` is the budget alone. The `bake queue:` line names the slice `drain` or `line` [the profile's: 1.5,1 at floor, 6,1 at portable] |
| `--bake-tiers NEAR,MID,FAR` | The live queue's samples a brick direction by a chunk's band on screen (the far-normal band at the output's focal length), each 16 to 65536; the HUD's `light:` row names the tiers in force as `bricks 8/NEAR,MID,FAR` (a profile switched in the menu brings its own) [the profile's: 4096,1024,256 at floor, 1024,256,256 at portable] |
| `--queue-order score\|distance` | The live queue's order |
| `--queue-weights A,R\|A,tier` | The score's angle and refine weights |
| `--queue-withdraw on\|off` | Withdraw the jobs of chunks the camera passed |
| `--bake-thread on\|off` | Run the live queue's sliced steps on the bake thread (ADR-0083; the pre-roll and the one-shot bakes stay lockstep); the banner's queue row and the HUD's queue row read `bake thread on` or `off`; a profile does not set it, every profile's being `off` [on in a window, off under `--headless`] |
| `--bake-depth N` | The submits the bake thread's steps hold unread at most, 1 to 8 (a reading's knob; lockstep, the pre-roll and the one-shot bakes hold two whatever it is) [3] |
| `--apply-mib N` | The MiB a frame applies of the bake thread's write lists at most, 1 to 16; the lists stay at most 1 MiB, a list over the cap at the front applies alone in its frame, an edit's with every list before it whatever the cap; the banner's `bake apply N MiB a frame` row names it (a reading's knob; lockstep applies every list the frame it is made) [2] |
| `--bake-slots N` | The live queue's table slots the bake thread's steps open jobs into, 16 to 64 (a reading's knob; lockstep and the pre-roll keep 16 whatever it is) [16] |
| `--queue-census` | Read the queue's view census at every opening, its listing once |
| `--queue-rule-reading` | Count the jobs opened for chunks the zero rule would answer, and hash the zeroed chunks' blocks and the store's once the queue is empty and at the end (a reading) |
| `--queue-rule-audit` | The zero rule writes no record; compare each job it would answer with its record (a reading; implies --queue-rule-reading) |
| `--edit-ms MS` | The slice's growth while a dig waits, 0 to 100 ms [3] |
| `--bake-ring1-stretch X` | A dig's ring 1 goes whole in a submit within X times the priced cap, 1.0 to 2.0; the HUD and the banner name it when not the default (`stretch 1.0`) [1.5] |
| `--dig-reach on\|off` | A dig re-bakes the chunks within the light radius [on] |
| `--read-missing` | Read the store's no-value count while a dig waits |

The queue step's time splits in two (ADR-0083): `render`, its time in `wgpu` calls (the
writes, the candidate tables, the encode, the submit, the poll, the mapped read and unmap),
which stays on the render thread, and `movable`, the rest. The HUD's queue row reads `step
1.25 ms (render 0.40, movable 0.85)` (p50s over the last second); the `bake queue step:` line
prints `render` and `movable` p50/p99 with their means and the stages' mean, the bytes
written a step p50/p99 by buffer (`pool`, `table`, `summary`, `job`), and each stage's mean
with its render share in brackets; the `frames:` summary's `queue step` lines carry the same
split by regime.

The `bake queue:` line's `N ns a sample (price F ms a dispatch + P ns)` is the mean cost a
sample of the submits read back and the price the next submit's sample cap is sized by: a
dispatch's fixed part `F` and the cost `P` of each sample beyond it, so a slice that grows (a
dig's `--edit-ms`) or shrinks (the drain's end) draws what it buys. With no spread of submit
sizes read yet the price is the mean (`F` 0).

With the bake thread on, the `bake queue slice:` line ends with `projected at the draw p50 X
caps` (the loop's samples left and the listing pool's estimates over the cap at each submit,
`NaN` in lockstep), `fill world W masks M` (the samples the pool's returned listings pushed
over their bounds, for chunks listed from the world and from prepared masks; 1 until 16 of a
kind returned) and `pool guard G` (the openings stopped by the pool's limit of 64 candidates).
Its `out of rounds N (K with no table slot free)` counts the submits whose plan ran out of
rounds, and of them those planned with every table slot held (16 in lockstep, `--bake-slots`
on the bake thread); `steps with every submit slot unread B of S` the steps that could send no
submit for the bound in flight, of the steps taken; `steps neither blocked nor sent I` the steps
that sent no submit with a submit slot free (out of rounds, every table slot held, or nothing to
do), since the queue started; `jobs open at the draw p50 J max M` the jobs open after each
submit since the last line (`NaN` where none was sent);
its last field, `wasted samples W of D drawn`, the samples read back into nothing (rounds past
a face's stop, a withdrawn job's, a map that failed) of all the loop read back.
With the bake thread on, a frame issues at most one submit and carries any later one to the
next frame; the teardown's `frames: bake round trip:` line reads the submits issued and read,
their round trip in frames from the issue to the frame whose message carried the read-back
(p50, p99, max), the frames that carried a submit and the issuer's peak readback buffers.
The one exception is an edit's frame: it waits for the results of the step that read its box
(its ops and lists; the books' snapshot after that step follows as its own entry and the frame
does not wait for it, unless the queue traces digs), applies the held block in that frame, and issues the dig's submit behind any carried one, so it may issue
two. Write lists apply in the order the bake thread made them, so the edit's frame applies
every list made before the edit's with it, whatever the frame's byte cap. The teardown's
`frames: bake thread dig wait:` lines, one while chunks in view wait for their tier and one
after, read those frames: the wait's p50, p99 and max in ms; `less rest`, the p50 and p99 over
the dig frames of each frame's wait less that frame's own `rest` (the wait here is the span
between the send's instant and the take's return, which the parts sum to; the p50 of six
frames is not the difference of two p50s); its parts' p50 and p99 (`rest`,
the step in progress at the send; `pickup`, to the dig's step taking its message; `boxes`, the
step to its edit's box taken; `step_rest`, the step's rest; `snapshot`, 0 unless the queue
traces digs, then the books' snapshot with the dig trace; `handback`, to the render thread's
take); the
frame's issue and apply laps; the dig frames by the submits they issued (1, 2, 3 or more); and
the frames that applied bytes over the cap with those bytes' p50 and max. The `bake thread
render laps:` line's `wait` lap is the same wait. In either mode the `frames: bake dig call:`
lines read the dig frames by the same two states, the bake call's p50, p99 and max in ms
(lockstep's step, or the thread's frame call with its wait) beside the wait. The teardown's
`frames: bake thread snapshot:` line ends with the books' snapshots the bake thread made
after its steps: their count and ms p50, p99 and max (each step's, on the bake thread, outside
its stage table).
The teardown's `frames: queue fed:` line reads the frames while chunks in view wait for their
tier (the steps' `drain` state, as the `queue split` line files them): `fed F`, the samples the
frames' steps planned into submits over the caps granted, summed over those frames (a frame that
took no step counts the newest cap), with its two factors, `submits a frame` (the submits the
steps planned over the frames) and `drawn a submit` (the samples a submit planned over the mean
cap); either mode. With the bake thread on, the `frames: bake thread cycle:` line reads the bake
thread's steps whose cycles ended in those frames, p50 and mean in ms: `wait`, from the thread
free to the message taken; `step`, the step; `snapshot`, the books' snapshot after it;
`hand-over`, the step's results and the books put in the outbox; and `sum`, their total, the
time from one step's pick-up to the next's, beside the frames' wall over the same frames.

After the `frames: N frames;` line the teardown prints the `slow frame:` block: one line for
each of the 64 slowest frames whose wall was over 33.3 ms, in frame order, then a `slow frames:`
summary over every such frame. A frame's wall is the span from its start to the next frame's
(the `dt` the `frames:` line's `wall` reads), and its line splits it into that frame's own
stages in ms: `acquire` (the window's surface acquire for the next frame; 0 headless),
`update`, `poll` with the chunks it inserted and the chunks its events evicted and demoted, `events` (the poll's events applied to the mirror
and the frame), `sync` with its stages (`select`, `size`, `pack`, `place` and `note` the light's
two parts, `copy`, `alloc`, `lock`, `other`), the bricks it packed, its `writes` (the staged runs, one belt copy each),
the column-map `tiles` it wrote and its `belt copies` (the staging belt's slices allocated), `queue` (the live queue's
step on the render thread) with the bake thread's render laps (`build` to `wait`, then `other`;
`no laps` in lockstep; `apply` carries the store's writes it applied, the `write_buffer` calls
they took and their bytes), `prepare` (the frame's start to the encode, less the stages above),
`encode` (to the command buffer's finish), `submit`, `after` (the submit to the frame's end: the
read-backs and the readings), `present` (the window's present; headless, the wait for the device
to idle that stands for it), and `rest`, the wall less every named stage. On Linux the line
ends with the render thread's involuntary context switches and minor and major page faults
over the frame's wall. The summary counts the frames over 33.3 ms and over 100 ms, names for
each leaf stage (a stage with parts counts by its parts) the slow frames it was the largest in
and its mean over them, counts those whose `rest` is over a fifth of their wall, and gives the
counters' means over a slow frame beside any frame's.

### Audio

| Flag | Does |
|------|------|
| `--audio` | Open the default output device |
| `--audio-debug` | `--audio` plus the callback's readings and a recording |
| `--room-line` | Print the room line whenever a fan completes |
| `--absorption A` | The cave row's absorption per metre, 0 to 1 |
| `--mic` | Play the input device at the listener (implies `--audio`) |
| `--echo-db DB` | The echoes' trim |
| `--tail-db DB` | The tail's trim |
| `--predelay-ms MS` | The tail's pre-delay |
| `--tail-glide` | The tail's lines glide instead of handing over |
| `--flat-mix` | Both room curves flat at 0 dB |
| `--direct-delay` | The direct path's propagation delay |

### Loading

| Flag | Does |
|------|------|
| `--loading-screen on\|off` | Step the start-up (the entity pipelines, the level's upload or the streamed near residency, the light pre-roll, the field's fill) from the frame loop behind loading frames: a turning voxel cube, a bar that only moves forward, the scene, the stage and its count; the menu's in-process rebuilds (`source`, `trees`, `--switch-at`) load the same way; off runs it all before the first frame [on in a window, off headless] |
| `--pipeline-threads N` | Create the start-up pipelines (the frame's, the entity set's, the light pass arms') on N scoped threads, 1 to 8, each pipeline once; each build prints `start-up: pipelines on N threads: <build> <count> in <ms> ms (<pipeline> <ms>, ...)` [4 on a machine of 16 or more logical CPUs, else 2; in a window and headless alike] |
| `--loading-fade MS` | Fade the loading frame out over the first world frames; 0 cuts [250] |

With the screen on, the window's first frame is a still loading frame (the background, the
scene and an empty bar), drawn as soon as the device exists and before the frame and the
mirror are created; the turning loading frames follow. The castle's prefabs build beside the
window and the device, not before them.

`Esc` or the window's close during loading ends the run through the ordinary teardown; a
benchmark so ended reports `ended: "aborted"` with 0 frames. Under `--tester` the loading
frame's title is the path's scene and mode (`castle - benchmark`). `run.json` is schema 2:
`load_ms` (device ready to the first world frame) and `load_stages` (`[{name, ms}]`, each
stage's step time); `settle` is how `--settled-start` ended (`settled`, `far unsettled`,
`failed`), `null` without it.

### Render settings

| Flag | Does |
|------|------|
| `--settings` | Print every render setting the flags give (`svet_render::RenderSettings`, ADR-0055), one line per field: its name, its apply class (`live`, `settle`, `rebuild`) and its value; then exit |
| `--profile floor\|portable\|performance\|high\|rich` | The render profile (`svet_render::Profile`) the other flags edit, whatever their order: floor (1080p, FSR 2 at 1.5), portable (720p, FSR 2 at 1.5, fewer layers and lights, no lamp bounce, a smaller residency), performance (the window's size, FSR 2 at 2), high (1080p, FSR 2 at 1; not for the slow adapter) or rich (the floor with the look features' rich forms, ADR-0090, held to its own budget on the RTX 3080 Laptop: the voxels' colour's AO ramp over the floor's speckle and drift); its output hint sizes a headless run with no `--render` and the window it opens; the portable profile's sizes its frame in a window too (`--render`). The HUD's first mode row reads `profile: portable +1` with one field edited [floor] |
| `--light-cap N` | Slots of the list of lights shaded, the headlamp's included, 1 to 16 [the profile's] |
| `--bloom off\|3\|5\|N` | The bloom's level count (ADR-0096): the part of each pixel's exposed luminance above a soft knee, blurred over `N` halvings (a 13-tap downsample, a tent upsample) and added before the tone map; it runs under FSR 2 alone, in the shaded view; 3 is the floor form, 5 the rich one, `N` 1 to 5; the look row reads `bloom: 3`, and the menu's `bloom` entry steps off, 3, 5 [the profile's: 3, 0 at portable, 5 at rich] |
| `--bloom-threshold Y` | The exposed luminance the bloom's knee is centred on, 0.1 to 16; named on the look row when not 1 [1] |
| `--bloom-knee K` | The knee's half width, 0 to 4: nothing below `Y - K`, all above `Y + K`, a quadratic between; named on the look row when not 0.5 [0.5] |
| `--bloom-strength S` | The share of the thresholded energy the halo adds back, 0 to 1; named on the look row when not 0.08 [0.08] |
| `--light-samples N` | The mirror's light-sample buffer in samples, 1024 to 1048576 (a reading lever: a smaller buffer fills and evicts) [1048576] |
| `--light-hooks NAME[,NAME]` | The light passes' reading hooks (a reading lever): `keyoff` casts no key light ray, `skyalways` casts the sky ray whatever the record; the lighting row names the set ones, `light hooks keyoff+skyalways` [none] |

`F4` (or the menu's `profile` entry, on the upscaler page) cycles the profiles in the window:
the next one's translucent layers, lamp bounce, light cap, internal scale and bake budget apply
from the next frame, and the profile row names the fields that wait for a restart with
`--profile` (`restart for: lod.r_full, build.mirror_budget_bytes, build.residency`).

### Inspector

| Flag | Does |
|------|------|
| `--inspect [ADDR]` | Open a loopback port for agents: tab-separated lines (hello, tree, scene, files, open, get, flip, step, set, act, pause, play, watch glance\|notices, rows PAGE); port `0` takes a free one and prints it [`127.0.0.1:8586`]. The run prints `inspector: listening on ADDR`; a non-loopback address is refused, and so is the flag with `--tester`. The verbs are under [The editor and its protocol](#the-editor-and-its-protocol) |

### Diagnostics

| Flag | Does |
|------|------|
| `--load-slice MS` | The start-up step time a loading frame spends before it draws [25] |
| `--quit-at-loading-frame N` | Act as `Esc` at loading frame `N`, a test's way to end a run while it loads |
| `--pre-roll-stepped` | With `--headless` (refused without it): wait on the device before every light pre-roll step, with or without the loading screen, and end the pre-roll by its chunks only (no 5 s box, no 120 s cap), so its steps, chunks and samples do not depend on the machine's pace; off by default |
| `--flight-trace` | Once a wall second after the first world frame print `flight: t S s, frame p99 X ms max Y ms, pending P, unread U, pulled N, scans K, resident F full L lod, queued Q, in flight I, kept K chunks B MiB promoted P`: that second's frames' wall p99 and max, the mirror's chunks waiting for an upload, the mirror's change feed entries left unread after the second's last sync and the entries its syncs pulled over the second (the mirror's own cursor, ADR-0106; `-` without a streamed mirror), `World::scans` over the run (walks of every resident chunk), the resident chunks (`lod -` on a bounded world) the streamer's queued jobs and its jobs queued or running, demotions included (`-` without one), and its keep (ADR-0111): the chunks LOD-only loads generated and hold for their promotion, their MiB and the full loads taken from it over the run (`kept -` without a streamer). At the end `flight summary:` gives the maxima of `pending` and `unread` over the second minute and the last 60 s, their ratio and `plateau` (the last 60 s within 110 % of the second minute) or `rising`, the per-second p99's maximum, the frames over 16.6 and 33.3 ms over the run and again from 10 s on (the first load left out), the most entries one sync pulled (`largest pull`), then the in-view landing from the first world frame (`in view landed T s after the first world frame`, or `none read`); off by default |
| `--exit-after S` | End the run `S` wall seconds (over 0) after the first world frame, printing the readings as `--frames` does; the way to run a fixed time across machines |

### Removed flags

Flags from earlier plans (`--steady`, `--sampler`, `--emissive-history` and others from Plan
0057; `--light`, `--preload` and others from Plan 0059; `--jitter` and `--upscaler own` from
Plan 0102, which removed the engine's own upscaler) are refused with a message that names
the plan. The lists are in `apps/flythrough/src/cli/flags.rs`; `--help` prints only the
flags that are read.

## The editor and its protocol

`svet-editor` (`apps/editor`, ADR-0115) is one window around the fly-through's run: the menu
and the toolbar on top, the scene's things on the left, the run's view in the middle with the
glance row and an axis gizmo over it, the inspector on the right, the dock (Project, Console,
Log, Readings) under the view and the status bar at the bottom (the last notice, the
`N off profile` badge, the last line sent). It takes every flag of this page and adds none:

```sh
cargo run --release -p svet-editor -- --source ruins
cargo run --release -p svet-editor -- --source ruins --inspect   # and an agent's port
```

- **The inspector** lists every group of the run's `tree`, one open at a time, with a search
  box over all of them (the menu palette's rule: every word in the label, the words or the
  group). Selecting a thing in the scene panel opens its first group. A switch is a checkbox,
  a cycle a button showing its words, a number `-`, a field and `+`, an action a button; an
  entry the run cannot take now is greyed, its reason on hover.
- **The view's input.** A click in the view or `Tab` gives the view the mouse and the run's
  keys; `Esc` or `Tab` gives them back to the panels. `F11` gives the view the whole window.
- **The toolbar** holds the source, the profile and the view mode as buttons with their words,
  the run's state (`playing, tick N` or `paused at tick N`), play or pause, one tick, and the
  wheel's moves as buttons. The main menu holds File (the files to open), the fly-through's
  actions by group, View and Help (the keys).
- **Every panel click is a protocol line**, answered by the run in the same frame and shown
  with its reply in the Console tab, where a typed line does the same (`Tab` completes a
  label from the tree).

The bare `flythrough` keeps its `Tab` menu, its palette and its `F2` pages. `--inspect` opens
the same protocol on a loopback port on either binary, so an agent drives the run a person is
looking at. One message a line, tab-separated fields (`\t`), UTF-8; a reply's first field is
its verb, and an error names the 1-based field it is at. [development.md](development.md#editor)
has each verb's answer and the `nc` lines.

| Verb | Does |
|------|------|
| `hello\t1` | the protocol and run versions and the pages `rows` answers |
| `tree` | every menu entry: group, label, kind (`flip`, `number`, `action`), words, keys, range, why unavailable |
| `scene` | the run's things as a tree, each naming the groups of `tree` it opens |
| `files[\tDIR]` | the files the run takes by kind (`scene`, `model`, `materials`), then each camera path by name |
| `open\tPATH` | the run restarted with the file or camera path under its kind's flag |
| `get\tLABEL` | an entry's words |
| `flip\tLABEL` | the menu's `Enter` on a switch or a cycle |
| `step\tLABEL\t+1` / `-1` | an arrow on a number |
| `set\tLABEL\tWORDS` | the entry moved until it reads `WORDS`, else an error naming the states or the range |
| `act\tLABEL` | the menu's `Enter` on an action |
| `pause` / `play` / `step` | the run's tick and time of day held, let go, or let through one tick |
| `watch\tglance` / `watch\tnotices` | a `glance` line each frame / a `notice` line per notice (`unwatch` stops) |
| `rows\tPAGE` | a stats page's rows as the window draws them, and `notice` |

## Recording clips

Two scripts turn a model's clip into a GIF or MP4 for articles and the README. The models and
how to make one are in [entities.md](entities.md).

`scripts/record-clip.sh` renders headlessly: it builds the fly-through's `clip` example
(release, in a 6G memory-capped scope), renders numbered PNGs under the GPU lock into
`target/clip/frames/<rig>-<clip>/`, and encodes them with ffmpeg. Frame `n` shows the clip at
tick `n * rate / fps`, so a recording is the same on every run.

```sh
scripts/record-clip.sh                                    # the spider's first clip, a GIF
scripts/record-clip.sh --format both --width 800 -- --clip rear
scripts/record-clip.sh -- --rig apps/flythrough/assets/entities/walker/walker.rig \
  --clip walk --ahead 70 --orbit 24,3,-10 --aim 9          # the walker, close up
scripts/record-clip.sh --input target/clip/frames/spider-walk --crop 960:540:160:90
```

| Option | Does |
|--------|------|
| `--out BASE` | The outputs' path without extension [`target/clip/<rig>-<clip>`] |
| `--format gif\|mp4\|both` | A looping GIF (two-pass palette, ordered dither), an H.264 MP4 (yuv420p, faststart), or both [gif] |
| `--width W` | The encoded width, the height in proportion [640] |
| `--fps N` | Frames a second, rendered and encoded [25] |
| `--crop W:H:X:Y` | Crop the frames, in rendered pixels, before scaling |
| `--colors N` | The GIF palette's colours [192] |
| `--crf N` | The MP4's quality, lower is better [20] |
| `--input PATH` | Encode a directory of `frame-*.png` or a video instead of rendering |
| `--no-build` | Run the example as already built |

Everything after `--` goes to the example; `cargo run --release -p flythrough --example clip --
--help` lists its flags. The ones that frame a recording:

| Flag | Does |
|------|------|
| `--rig PATH`, `--clip NAME` | The model and its clip [the spider; the rig's first clip] |
| `--source`, `--shot`, `--seed` | The world, as the hero's [the showcase's `hall`] |
| `--place X,Y,Z` | The model's feet voxel [the floor `--ahead D` voxels (80) along the shot's heading] |
| `--facing DEG` | The model's yaw from facing -y [towards the shot's eye] |
| `--orbit DIST,HEIGHT,ANGLE` | The camera `DIST` voxels from the feet across the floor, `HEIGHT` over them, `ANGLE` degrees round from the model's front [60,12,10] |
| `--aim H` | The orbit looks at the point `H` voxels over the feet [14] |
| `--at X,Y,Z`, `--yaw`, `--pitch` | A fixed camera instead of the orbit |
| `--exposure auto\|E` | The exposure [a manual 10] |
| `--size WxH` | The rendered size [1280x720] |
| `--loops N`, `--seconds S` | One or more passes of the clip, or a time [1 loop] |
| `--settle N`, `--warmup N` | Frames drawn at each pose before it is kept, and before the first [16, 64] |

A loop is seamless when its ticks fill whole frames (`ticks * fps / rate` whole); the example
says so when they do not. The lighting is the hero's: lamp and bounce off, probes at 32.

`scripts/record-screen.sh` is the fallback for a scene that needs hands on the controls: start
the fly-through in a window yourself, then run it. It counts down in desktop notifications that
expire after 1.5 s, the last at `--quiet` seconds (3) before the recording starts so that none
is on screen at its first frame, dismisses any others (`makoctl`, when installed), records a
monitor with `gpu-screen-recorder` for `--seconds` (10), stops it with SIGINT and hands the
video to `record-clip.sh --input`. It never closes, moves or focuses a window. `--monitor NAME`
picks the monitor (the first `gpu-screen-recorder --list-capture-options` names by default),
`--countdown N` the countdown with the quiet gap in it (6), `--keep-raw` keeps the recording,
`--dry-run` prints the schedule and the commands and records nothing, and `--format`,
`--width`, `--fps`, `--crop` (in screen pixels, `W:H:X:Y`), `--colors` and `--crf` go to the
encode.

## Shooting the README's images

Every image under `docs/images/` is a row of [`docs/images/shots.json`](images/shots.json),
or named in its `frozen` map (kept, never re-rendered). A row says how the image is made: the
`source` (`flythrough`, or `clip` for the example above), its `flags`, the frame (`still_at`,
or a range `A..B` for a loop from the fly-through, `A..B/S` for every `S`-th frame of it: a
headless frame is 1/60 s, so a loop of every third frame at `fps` 20 plays in real time), the
seed, the encoded `width`, `quality` and, for a loop, `fps`, and the `tolerance` that `--check` holds it to, with the reading
behind it in `note`.

`node scripts/shoot-images.mjs` builds the fly-through and the `clip` example in release (in a
6G memory-capped scope), renders the rows headless into `target/shots/<id>/`, and after each
hold encodes the frames with ffmpeg into the row's file: a still as WebP, a loop as animated
WebP, scaled to `width` with lanczos. It takes the GPU lock once per batch of rows, starts no
render once a hold is 600 s old and gives a render 300 s, so no hold passes 15 minutes; it
prints each hold's wait and length, each file's bytes, and its cap when over it. A
`flythrough` row runs `--headless --settled-start`, so its frames count from a world that has
finished loading and baking (the manifest is refused without both). After a look change,
refreshing the images is this command and a commit.

```sh
node scripts/shoot-images.mjs                     # every row
node scripts/shoot-images.mjs --only hero         # one row
node scripts/shoot-images.mjs --print hero        # the row's commands, copy-pasteable
node scripts/shoot-images.mjs --check             # re-render and compare with the committed files
```

| Option | Does |
|--------|------|
| `--only ID,..` | Shoot these rows only |
| `--print ID` | Print the row's three commands (clear its frames, render, encode) and exit |
| `--check` | Render and encode into `target/shots/check/`, decode the new and the committed file, cut each frame into 8 x 8 cells, and print the share of cells whose mean in one channel is more than 4 of 255 apart (and the largest cell difference) against the row's `tolerance`, and for a loop its worst frame and that frame's share, unjudged; exit 1 when one is over |
| `--no-build` | Use the release binaries as already built |
| `--manifest FILE` | Read `FILE` instead of `docs/images/shots.json` |

A frame is not bit-identical from run to run on every scene (the outdoor hills differ in a few
pixels in a thousand), and the lossy encoder spreads a small change over its blocks, so
`--check` compares cell means: noise averages out inside a cell, while a changed scene, a
missing pass or another hour moves whole cells. A row's tolerance is read from six runs or
more in that quantity (every pair of them), not assumed, and `note` names the reading. A loop
is judged by its share over all its frames; run-to-run noise there is a spike in a few frames,
so the worst frame is printed beside it and not judged.

A row whose runs differ from each other by more than a third of what a wrong picture reads
(the same row with its yaw turned 2 degrees, or a loop started one frame late) has no
tolerance the check could hold: its `tolerance` is `null` and it carries `unjudged`, a line
with the largest pair, the smallest wrong share and the date. `--check` still renders it and
prints its share marked unjudged, but never counts it towards the exit code, and
`node scripts/check-images.mjs` names every unjudged row on each run.
