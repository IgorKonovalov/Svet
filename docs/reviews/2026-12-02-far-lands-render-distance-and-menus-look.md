# The Far Lands look, 2026-12-02: render distance and menus, what the frames show, what we do, and the gap

> **Written:** 2026-12-02 on the branch `look-review-1202e` from main `8d5e45fb`. **Read-only:** no
> cargo, no GPU run (the lanes hold the perf lock). Every engine claim below is read from the
> file, plan or ADR it names; a claim this review infers says so.
> **Asked for by the owner,** who found Sam Berk's "Exploring an Infinite Micro Voxel Paradise"
> (YouTube `trmHRxfAt9Y`, 2026-10-31, 11:45) and asked to "look at the render distance and
> menus". The judgement is from sixteen frames at 1920 wide (the menus cropped and enlarged to
> read them), named below by their timestamp. The frames are copyrighted and are not in the tree;
> each is described, and the menus' words are listed as text.
> **What the author states** (the video's description; no devlog is linked): an engine and game
> in Rust, "made up of tiny cubes called voxels, and drawn by raymarching"; "infinite chunked
> terrain with LoD, fire, water, clouds, day/night, a few tools, basic inventory and menus";
> settings and optimisation still to come before a playable demo. The title screen names the
> game "The Far Lands, a micro-voxel world". **Read from its own debug panel** (on screen, every
> frame): frame and GPU pass times, a brick pool of 5,960,000, a 1.04 GB light store, a 2.00 GB
> light RAM cap, RAM and VRAM. **Not stated:** the reach in metres or chunks, the LOD method, the
> voxel size, the hardware. Everything about those below is inferred.
> **What this is not:** a plan. It splits content levers from engine levers, and the levers
> worth keeping went to [`docs/backlog.md`](../backlog.md) the same day, each citing this
> review. Today's other look reviews are cited, not repeated:
> [the landscapes review](2026-12-02-micro-voxel-landscapes-look.md) (haze at the view's end,
> a horizon past 2 km), [the clouds review](2026-12-02-micro-voxel-clouds-and-weather-look.md)
> and [the rivers review](2026-12-02-micro-voxel-rivers-look.md).

The one-paragraph verdict: **the reach is long and quiet, and the menus are a game's, not a
testbed's.** From the air the terrain runs to a flat horizon under the cloud deck, the far
ground reads as a few flat averaged colours, haze is light at noon and thick and sun-coloured
at sunset, and no frame shows a LOD seam, a hole or a hard far edge; the author says LOD, not
how. That reach is what Plan 0033's render half (brief 0, ADR-0095) and Plan 0035's fitted fog
already carry; today the fly-through's view ends at about 154 m, so the gap is real but already
planned, and nothing in the frames asks for a new far-field mechanism. The menus are polished
and small: a mouse-driven inventory panel with tabs, a search box, a swatch grid and the
brush's shape, radius in metres and force; a nine-slot hotbar; a one-line status pill; a toast
per edit; a slash-command console with completion; a dense, ranked debug panel; a title screen.
**No settings screen, render-distance slider or graphics preset is shown**: the title's
`Settings` is never opened. Of the menus, the game-facing parts (title, inventory, hotbar) are a
consumer's, not the engine's; three testbed lessons are worth keeping (a typed command line, a
ranked and capacity-relative debug panel, a view distance shown in metres), and the panels'
look (a proportional font, framed boxes, a pointer) is the open question for our 8 x 8 overlay.

## The frames

| at | what is on screen |
|---|---|
| 0:13 | Walking in a desert canyon: striped red, tan and grey strata in walls tens of metres high, a lava pool, scrub; a sun with a halo; white clouds with blocky edges. Debug panel: 98 fps, GPU 9.92 ms, `bricks 1504197 / 5960000 (27 %)`, `stream 4184 queued, 512 in flight`, `light RAM 0.08 GB / 2.00 GB`, `RAM 2.64 GB VRAM 5.45 GB`. |
| 0:36 | The inventory panel open over a fresh dig in grass and rock. |
| 1:10 | The inventory panel, read whole (below, menu 1). Dark night ground with a moire of concentric rings on the voxel floor. |
| 1:20 | A dug cave lit by three placed torches, warm pools of light on the floor, the same ring moire. Status pill `11:30 sun · flying · savanna · build · free (Q) · refuse · yaw 332°`; a toast under it, `placed a torch at voxel [15170, 82, 13114] (floor)`. Debug panel: 60 fps, `lighting 6.07` ms the top pass. |
| 2:40 | A waterfall into a blue pool at the foot of a striped mesa; voxel grass in the foreground; beyond the rim, flat desert with three banded rock pillars a few hundred metres off, lightly hazed. |
| 3:46 | Flying over badlands: sand plain with cloud shadows as large soft dark blobs, rows of banded pillars, a table mountain, floating islands above; the far plain to the horizon is one flat green-grey band under the cloud base, no relief, no seam. `stream 42669 queued, 512 in flight`, `bricks 791138 / 5960000 (13 %)`. |
| 3:52 | Above the cloud layer (blocky voxel clouds): savanna, mesas and floating islands under it; the horizon a hazy line. `stream 2824 queued`. |
| 5:36 | The inventory on its "Ores and gems" tab (menu 2); radius set to 1.86 m; a status line under the hotbar, `water · sphere r 1.9 m`. |
| 6:12 | From the air over a "fairyland" biome: a green meadow with magenta trees and red-capped mushrooms, autumn forest to the right, canyon country behind; haze lifts the far third toward grey-white. |
| 7:24 | Sunset from a forest ridge: autumn trees and conifers near; the valley below fills with warm, sun-coloured haze; far ridges flatten to silhouettes; two lava pools far off stay saturated orange through the haze. Debug panel: 48 fps, `sway 6.96` ms the top pass. |
| 7:36 | Sunset over a mushroom biome: glowing violet mushroom caps, a lava pool; the horizon a warm band where the terrain meets the sky. |
| 8:33 | Night above a sea of cloud: the moon, stars, a dark peak through the deck. `light RAM 2.00 GB / 2.00 GB`: the cap reached. |
| 10:12 | Night meadow: tall grass as voxel columns, fireflies or glowing flowers as specks on a far slope, posterised grey clouds in three or four flat tones against a starry sky. |
| 10:27 | The console open (menu 4): a command line at the bottom left with a completion list above it. |
| 11:00 | The console's history: commands, their answers, and an unknown command in red. |
| 11:44 | The title screen over the live night scene (menu 5). |

The panel at the top right is on in every frame, so each frame carries its own readings; none
names the machine.

## Render distance

### 1. How far it draws (3:46, 3:52, 6:12, 7:24)

- **In the frames:** from flying height the terrain runs to a horizon that meets the cloud deck
  (3:46) or a haze band (7:24, 7:36). Banded pillars and a table mountain stand clear at what
  reads as several hundred metres to about a kilometre (inferred from their size against the
  2:40 waterfall's mesa); the plain beyond them runs on as a flat band. The reach in metres is
  not stated and cannot be read; "infinite" in the title is the world's extent, not the view's.
- **Ours today:** the fly-through's residency is `r_full` 16 and `r_lod` 24 chunks
  (`apps/flythrough/src/scene.rs`, `RESIDENCY`), and a chunk is 64 voxels, 6.4 m, so the view
  ends at about 154 m, the figure ADR-0095's context quotes ("from 154 m to 1 km").
  [Plan 0033](../plans/done/0033-far-field-clipmap-to-a-kilometre.md) draws three coarse levels of
  20, 40 and 80 cm cells to 1024 m at Floor, two to 512 m at Portable, and a fourth to about
  2 km as a Rich candidate (its "Amended 2026-11-28" section). Its world half merged on
  2026-12-01; the render half opens with brief 0, the spike between the marched clipmap
  ([ADR-0028](../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)) and a
  rasterised far field
  ([ADR-0095](../adrs/0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md),
  proposed). [Plan 0123](../plans/done/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md)
  (approved today, 1.5 km of relief) wants a fifth level, the backlog's "A horizon past 2 km".
- **Gap:** reach, today; carried. Nothing here is beyond Plan 0033 at Floor: the frames show no
  relief that needs the fifth level (the tallest thing is a mesa).

### 2. The far ground's look: averaged colour, no seam (3:46, 6:12, 7:24)

- **In the frames:** the far plain at 3:46 is one flat green-grey, no texture, no strata; the
  6:12 forest to the right goes from single trees to a smooth mottled carpet over a few hundred
  metres with no visible band where the detail changes. Cloud shadows lie across the far ground
  as soft blobs. From stills, no seam, ring or dithered band shows at any distance (motion not
  judged: a seam that moves with the camera would need the video at speed).
- **Ours today:** Plan 0033 switches level by distance in a dithered band that FSR 2 resolves
  (83 to 90 m, 243 to 256 m and 486 to 512 m at the defaults; its TL;DR), each cell about one
  to two internal pixels wide where its level starts, so the plan's design is that the band is
  sub-pixel; its Phase 9 flight is where that is judged. Far canopies are the canopy envelope as
  solid `leaf` at levels 2 and 3 (its 2026-11-17 answer), which is the 6:12 carpet. Cloud
  shadows on the ground are [Plan 0035](../plans/done/0035-aerial-perspective-and-volumetric-clouds-with-cloud-shadows.md)'s.
- **Gap:** none new. The frames are a reference for Plan 0033's Phase 9 flight: an averaged far
  colour reads as calm, and the eye accepts a flat far band once haze sits over it.

### 3. Haze and the view's end (2:40, 6:12, 7:24, 7:36)

- **In the frames:** light at noon (2:40's pillars a few hundred metres off are barely
  lifted), heavier from the air (6:12), and at sunset a thick, warm, sun-coloured haze that
  fills the valley and turns ridges to silhouettes (7:24). The terrain's end at 7:36 meets the
  sky in a warm band with no hard edge. The panel's pass names include `fog_emissive` and
  `cloud_view`; what they do is not stated.
- **Ours today:** Plan 0035's aerial perspective (brief 5a) and, amended today, its fog fitted
  to the far limit ("Amended 2026-12-02 (owner, video reviews)"; the backlog's "The view's end"
  entry, from the landscapes review's trait 1), a render setting on in Portable and Floor,
  judged at 5a-w.
- **Gap:** carried. This video's haze is lighter than the landscapes video's at noon and as
  heavy at sunset; it supports the fitted fog's per-profile strength rather than one fixed
  thickness, which 5a-w's window already judges.

### 4. Emitters seen through the haze at distance (7:24, 7:36)

- **In the frames:** lava pools far down the valley stay saturated orange through the warm
  haze, brighter than the terrain around them.
- **Ours today:** a clip hit reads no baked light (Plan 0033's TL;DR; the backlog's "Baked or
  emissive light on far-field cells"), but the composite still adds a hit material's own
  emission (`albedo * lit / pi + emission`, read in the Crystal Islands review); whether a clip
  cell keeps its emissive row through the half rule, and whether Plan 0035's haze attenuates
  emission as it attenuates reflected light, is not checked here.
- **Gap:** a reading for Plan 0035's 5a-w and Plan 0033's flight, with a lava or ember row in
  the far field. No entry: if it reads wrong, it is a fault in a plan that is open.

### 5. Memory and streaming, read off their panel (0:13, 3:46, 8:33)

- **On screen:** VRAM 5.45 GB from the first frame to the last (inferred: reserved up front, as
  our [ADR-0013](../adrs/0013-mirror-reserves-its-vram-budget-up-front.md) mirror does); a brick
  pool of 5,960,000 slots at 8 to 30 % use; a light store of 1.04 GB in pages and blocks; a
  2.00 GB light RAM cap, full by 8:33; process RAM 2.6 to 5.3 GB; a stream queue that reaches
  42,669 chunks with 512 in flight while flying fast (3:46) and drains to 0 when still. No
  frame in the flight shows a hole where the queue was long (inferred: a coarse level drawn
  before the fine one arrives, or the queue's far end is behind haze).
- **Ours:** `docs/nfr.md` section 3 holds the world at 3 GB of VRAM with LOD to about 1 km
  (0.30 to 0.47 GB live today) and everything else at 1.5 GB, on a 6 GB baseline card; Plan
  0033 adds about 27 MB of level tiles (its "Budgets and bars"). Their 5.45 GB would not fit
  our baseline, but no hardware or reach is stated, so the figure only says the class of cost.
- **Gap:** none in the budgets. The readout itself is a menu lesson (menu 3).

## Menus

The engine is a library, not a framework: a game's title screen, inventory and hotbar are the
consumer's, drawn with whatever UI it brings. Ours to compare are the fly-through's menu
([ADR-0061](../adrs/0061-the-apps-input-is-menu-first-a-minimal-fixed-key-set-one-overlay-menu-with-a-palette-from-one-key-table.md),
Plan 0080, closed), its settings pages
([Plan 0073](../plans/done/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md),
approved, not started), the inspector and the window's glance row
([Plan 0118](../plans/done/0118-the-inspector-app-beside-the-fly-through-and-the-window-trimmed-to-a-glance-row.md),
[ADR-0093](../adrs/0093-the-inspector-is-a-separate-eframe-app-over-a-loopback-line-protocol-from-the-key-table.md),
approved), the profiler's stat row ([`docs/profiling.md`](../profiling.md)) and the tester's
launcher (`apps/tester/src/menu.rs`).

### Menu 1 and 2: the inventory panel (0:36, 1:10, 5:36)

- **On screen,** a centred panel about a third of the screen wide, dark translucent fill, a
  warm brown double frame, a proportional sans font at about 16 px: a title `Inventory` and a
  `search` box; `E or Esc closes` at the right; eight category tabs (`Blocks`, `Ores and gems`,
  `Wood and leaves`, `Plants`, `Building`, `Liquids`, `Tools`, `World`), the selected one with a
  gold border; a grid of colour swatches (28 on `Blocks`, 15 on `Ores and gems`); `brush (Q)`
  as three buttons `sphere`, `box`, `cylinder`; `radius` as a slider and a value box
  (`0.90 m`, `1.86 m`); `break force` as a slider and a box (`0.35`); a last row
  `performance (F6)` with a checkbox, `A/B panel (F3)` and `debug overlay (F1)` buttons; a hint
  footer: `click: into the selected slot · drag: onto a slot · right click a slot: clear · 1-9
  or the wheel: select`. The cursor is shown and drives it.
- **Ours:** the fly-through's menu is one overlay of 80 x 45 cells of ADR-0009's 8 x 8 font at
  scale 2, 13 groups (`Group::ALL` in `apps/flythrough/src/hud/menu/mod.rs`) and about 100
  entries with live values and a palette that filters by typing
  ([the debug-HUD reference](../references/debug-hud-and-tool-windows.md), section 1); keys, the wheel and clicks drive it, with no cursor position
  (the backlog's "Mouse pointing and text events for the apps' menu"). The dig radius is
  already a number row in metres, `dig radius < 0.5 m > 0.1..3.0 m` (`docs/flythrough.md`);
  the material belt is the backlog's "Building by hand" (from Archreon, 2026-12-01), which
  already names the belt, brushes (sphere, cube, cylinder, slab) and a ghost preview.
- **Gap:** the inventory is a game's, and our belt entry covers what the testbed needs of it.
  What this panel shows better than ours is the tool's whole state in one place (material,
  brush, radius, force) with its keys beside it, where ours spreads the dig radius, the belt
  and the placing rows over the `moving` and structures pages. Testbed polish, for the belt
  entry's plan; the metres habit lands in the view-distance entry below.

### Menu 3: the debug panel (every frame)

- **On screen,** top right, a small monospace block on a dark backdrop, thirteen rows and a
  frame-time sparkline: `98 fps 10.19 ms p99 12.6`; `CPU 4.41 ms GPU 9.92 ms`; then **the five
  costliest GPU passes, ranked, the set changing with the scene** (`lighting`, `taa`, `cache`,
  `primary`, `sway` at 0:13; `primary`, `taa`, `lighting`, `cache`, `cloud_view` at 3:52;
  `sway` first at 6.96 ms at 7:24; `atrous` and `fog_emissive` elsewhere); `sim 0.00 ms
  water 22 bodies, 0 tiles, 500 streams`; `bricks N / 5960000 (P %)`; `stream N queued, M in
  flight`; `light P % pages, Q % blocks of 1.04 GB`; `light RAM X GB / 2.00 GB`;
  `RAM X GB VRAM 5.45 GB`.
- **Ours:** the stat row `frame 19.20 main 18.70 bake 4.00 gpu 9.10 ms` with a 2 s strip and
  `F3` freeze (`docs/profiling.md`, Plan 0091); the `--hud` view's GPU row of 17 numbers in a
  fixed order and its memory rows in raw bytes (`mirror pressure 0.620 of 3221014080 B`), which
  the debug-HUD reference names as faults; Plan 0118 Phase 4 trims the window to one glance row
  and gives `F2` four pages (`place`, `perf`, `light`, `memory`) of under 15 rows each.
- **Gap: small, and the one menu lesson for the engine's own tooling.** Their panel answers
  "what costs most right now" and "how full is each pool" in thirteen rows by two choices: the
  GPU passes **ranked and cut to five**, and each fixed pool as **used of capacity with a
  percent**. Ours has every number and neither shape. Filed as "The perf and memory pages as
  ranked top passes and pools used of capacity" for Plan 0118's pages.

### Menu 4: the console (10:27, 11:00)

- **On screen,** bottom left, a text field `/ time se` with a gold frame and above it a
  completion list of the matching commands with their arguments:
  `/time set <sunrise|day|noon|sunset|night|midnight>`, `/time set <hour>`,
  `/time add <hours>`, `/time stop`, `/time start`, `/time query`. The history keeps commands
  and answers (`/time set day`, `time set to 07:00`), and an unknown command answers in red
  (`unknown command /but`).
- **Ours:** the palette finds an entry by its words and flips or steps it; it takes no
  argument, so "set the time to 21:00" is finding the time-of-day number row (an hour a step,
  `docs/flythrough.md`), then `Enter` to edit it: two steps where theirs is one line. Plan 0118's protocol already has the grammar a
  console needs (`get`, `flip`, `step`, `act`, `set` with the key table's words), typed by an
  agent through `nc`.
- **Gap:** a typed command line in the window, on the inspector's words, so the owner and an
  agent type the same line. Filed as "A typed command line in the window, on the inspector's
  words".

### Menu 5: the title screen (11:44)

- **On screen,** the live night scene behind a darkened veil; a pixel-font title
  `THE FAR LANDS` in gold, `a micro-voxel world` under it; a framed column of seven full-width
  buttons: `Continue: world`, `Play (seed 9376844304274048923)`, `New world`, `Multiplayer`,
  `Load`, `Settings`, `Quit`.
- **Ours:** the tester's launcher, a separate window drawn with the same `HudOverlay`
  (`apps/tester/src/main.rs`), rows `scene < … >`, `mode < benchmark | tour >`,
  `output < … >`, `profile < … >`, `run`, `run all benchmarks`, `save report`,
  `open report folder`, `quit` (`apps/tester/src/menu.rs`); the fly-through starts straight
  into a scene.
- **Gap:** a game's front end; the consumer's. The tester's launcher does its job. Nothing filed.

### Menu 6: the status pill, the toast, the hotbar (every frame)

- **On screen,** top centre, one framed line: the clock and `sun`/`moon`, `walking`/`flying`,
  the biome name, the build mode with its snap state, and the yaw; under it, for a few seconds
  after an edit, a toast naming the edit and the voxel (`placed a torch at voxel [15170, 82,
  13114] (floor)`); at the bottom, a nine-slot hotbar with two-letter tool labels (`Pl`, `Sh`,
  `Ax`, `Ob`, `Bd`, `Fi`, `To`) or a material swatch, the number under each, the selected slot
  ringed.
- **Ours:** Plan 0118 Phase 4's changed-only notice (`shadows: off (profile: on)`), the
  `N off profile` badge and the `place` page; the last edit's result in the `place` rows; the
  backlog's belt entry.
- **Gap:** none to file. The toast with the voxel's coordinates is our notice row given the
  edit's result, which every edit already returns; worth naming to Plan 0118's Phase 4
  window as a case, not as a new mechanism.

### What is not shown: settings, a render-distance slider, graphics presets

The video opens no settings screen; the title's `Settings` button is the only sign of one,
and the description says settings are still to come. So the owner's "render distance and
menus" has no slider to compare. Ours, when Plans 0033 and 0073 land: the profile row on top
of the settings pages (Floor, Portable, Performance, High, Rich; `crates/svet-render/src/settings.rs`),
each `RenderSettings` field a value row with `*` when it differs from its profile (Plan 0073's
2026-11-16 amendment), and Plan 0033's far-field cycle (`on`, `levels`, `off`) as a menu entry
in `Look` (its "Interface changes"). What neither plan says is that the row shows **metres**:
`far field < 3 levels >` tells a tester nothing about how far they see. Filed as "The view
distance shown in metres".

## The rest of the look, briefly

- **Clouds:** blocky voxel clouds with flat posterised shading in three or four tones (10:12),
  their shadows soft blobs on the ground (3:46); the camera flies through and above them
  (3:52, 8:33). The clouds review and Plan 0035 carry this; the posterised shading is a
  style, not a lever.
- **Terrain:** strata bands in every cliff (0:13, 2:40); our canyon source (Plan 0114) and
  Plan 0123's primitives are the content side.
- **Water:** a waterfall and pools of flat saturated blue with white foam voxels (2:40);
  the rivers review and Plan 0034.
- **Night:** moonlit, stars, glowing specks in the meadow (10:12); the clouds review's night.
- **Aliasing:** a ring moire on flat voxel floors in the dark cave (1:10, 1:20), the one
  instability in the frames; our stable-image priority (ADR-0076's rules, FSR 2) is the
  difference.
- **Foliage sway** costs up to 6.96 ms on their GPU at 7:24, the top pass; the backlog's
  "Tall grass, wind and variety" entry carries wind.

## Content levers (no engine change)

1. Fly the far field's flight (Plan 0033 Phase 9) over a scene with a flat plain to the
   horizon and a few tall landmarks, as 3:46 does: the flat band under haze is the calm case,
   the landmarks the popping case.
2. Put one emissive row (lava or ember) in the far field of that flight and of 5a-w (trait 4).
3. Testbed polish: the tool's whole state in one place (the belt entry's plan), as menu 1 does.

## Engine and tooling levers, ranked by payoff over cost

1. **The perf and memory pages as ranked top passes and pools used of capacity** (menu 3).
   New. Small; apps only; fits Plan 0118's pages. The readings exist; the shape is new.
2. **A typed command line in the window, on the inspector's words** (menu 4). New. Small to
   medium; apps only; after Plan 0118, whose protocol is the grammar.
3. **The view distance shown in metres** (what is not shown). New. Small; apps only; Plans
   0033 and 0073's rows.
4. The overlay's look: a proportional font, framed panels and a pointer (menus 1 and 2).
   Existing entries ("The in-window menu's future beside the inspector", "Mouse pointing and
   text events"); this review adds the reference, not an entry.
5. Reach, haze and the view's end (render distance 1 to 3): Plans 0033 and 0035 as amended;
   no new entry.

## For the owner

- **The overlay's look** (menus 1 and 2): their panels use a proportional font, framed boxes
  and a mouse pointer; ours is ADR-0009's 8 x 8 grid. Options: (a) **leave the in-window menu
  as a grid and take the look into the inspector and, later, the editor app** (recommended:
  the engine is a library and a consumer brings its own UI; the inspector is eframe and gets
  this look for free; the in-window menu's future is already parked for after Plan 0118);
  (b) a second, proportional bitmap font and a frame style in `svet-render`'s overlay, an
  ADR beside ADR-0009; (c) a UI library over the wgpu device in the apps, which ADR-0009 and
  ADR-0061 refused for the testbed.
- **The ranked top passes and pools used of capacity** (menu 3): (a) **an architect amendment
  to Plan 0118 Phase 4 at its start, so the `perf` and `memory` pages take this shape**
  (recommended: the pages are being written anyway, and the change is a sort and a
  denominator); (b) a chore after Plan 0118 closes.
- **The console** (menu 4): (a) **after Plan 0118, the palette accepts a typed line in the
  protocol's words (`set time 21:00`), with completion from the key table** (recommended: one
  grammar for the owner, the agents and the inspector); (b) not wanted; the inspector is enough.
- **Render distance:** nothing new to decide. The frames support the course set: Plan 0033's
  brief 0, then the fitted fog at 5a-w. The one question is whether the far-field row shows
  metres (recommended: yes, `far field < 3 levels, 1024 m >`, when Plan 0073's rows land).

**Answered 2026-12-02 (owner): all recommended.** The overlay's look (a): the in-window menu
stays a grid, the polished look goes into the inspector and the later editor app ("The
in-window menu's future beside the inspector"). The ranked passes and pools (a): Plan 0118's
"Amended 2026-12-02 (owner, Far Lands review)", in Phase 4. The console (a): after Plan 0118,
typed protocol lines with completion from the key table ("A typed command line in the window,
on the inspector's words"). Metres on the far-field row: yes, Plan 0073's "Amended 2026-12-02
(owner, Far Lands review)", in Phase 3 ("The view distance shown in metres").
