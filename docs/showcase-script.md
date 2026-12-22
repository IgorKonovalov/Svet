# The showcase video: narration script

The owner narrates; this file is his to edit (Plan 0146, Phase 3). The architect drafted it on
2026-12-16 from the tree, written to the owner's answers of 2026-12-16 (Plan 0146), refreshed
it on 2026-12-22 against `v0.100.0`-bound `main` (`5f1b604d`), and expanded it ~38 % (`225 s`
to `312 s`) for the owner's Phase 3 review of 2026-12-22.
Every figure cites its reading (machine, commit) from `docs/nfr.md` or Plan 0146's readings log
(`docs/plans/logs/0146.md`). Timings assume ~2.4 spoken words a second with two to three seconds
of visual breathing room per cut.

A **take** is a headless path run with every frame settled (`--take`, ADR-0120): repeatable,
the converged look at 3840 x 2160 `--profile rich` encoded to 1920 x 1080 at 60 fps, no HUD.
A **recording** is a 1920 x 1080 window filmed live with `scripts/record-screen.sh`: the live
pacing and the HUD's rows, one try, not repeatable. Captions are the owner's video editor's;
the engine draws only its own HUD rows.

| # | Segment | Seconds | Source |
|---|---|---|---|
| 1 | The world | 28 | take (`ruins-canyon`, 28 s) |
| 2 | Based on nature | 46 | takes (`ruins-overlook` 22 s, `woods-edge` 24 s) |
| 3 | Light | 48 | takes (`castle-nave` 14 s, `ruins-night` 14 s, `showcase-crystals` 10 s) and one 10 s recording |
| 4 | Edits are operations | 32 | recording (32 s) |
| 5 | Determinism | 38 | recordings (side-by-side replay and `svet-dst`, 38 s) |
| 6 | Entities | 22 | take (`entities-hills` 14 s) and `record-clip.sh` (8 s) |
| 7 | Performance | 34 | recordings and one profiler still (34 s) |
| 8 | The editor | 20 | recording (`svet-editor`, 20 s) |
| 9 | Audio | 24 | recording with sound (`record-screen.sh --audio`, 24 s) |
| 10 | Close | 20 | takes (`castle-close` 10 s, `castle-night` 10 s) |

About 312 s (5 min 12 s). Each cut leaves two to three seconds of visual breathing room, and
the audio segment speaks only over its first eight seconds so sixteen seconds of spatial audio
play cleanly on headphones.

## 1. The world (28 s)

- **Shot:** the ruins' Grand Canyon strata, gliding low along the canyon floor past arid bench
  pines and shoreline reeds and out over the canyon lake; take `ruins-canyon` (`28 s`,
  `--source ruins --time 09:00`, shot after Plan 0185 lands).
- **On screen:** layered red-rock beds in their own colours (Plan 0154), stunted pinyon pines
  and twisted junipers on dry sandstone benches with discontinuous reed stands along the sandy
  shore (Plan 0185), sheer canyon walls and ruined arches at full voxel detail, and clear
  turquoise-to-teal `LIQUID` lake water with Gerstner wave ripples, Snell refraction of the
  stone bed below, and traced canyon reflections (Plan 0034, ADR-0029).
- **Spoken:** "This is svet, a voxel engine in Rust. Every surface in view — the eroded canyon
  strata, the pinyon pines, twisted junipers and shoreline reeds, the ruined arches, and the
  lake bed refracted beneath the waves — is ten-centimetre voxels, metric-ready down to five,
  streamed around the camera and ray-marched directly from the brick map. Nothing is a mesh,
  and any of it can be dug."
- **Caption:** `10 cm voxels (5 cm metric-ready, Plan 0176), ray-marched directly from the
  brick map in wgpu compute (ADR-0001, ADR-0012)`.
- **Needs:** the `28 s` `ruins-canyon` take (Plan 0146, Phases 1, 2 and 4; sequenced after
  Plan 0185 canyon greenery lands).

## 2. Based on nature (46 s)

- **Shots:** the ruins' overlook rising from the reflective canyon lake across pinyon-dotted
  benches to the 1 km horizon (`ruins-overlook`, `22 s`); the grown woods' grove edge under
  the owner's fixed low sun (`woods-edge`, `24 s`, `--sun 15,215`).
- **On screen:** the drainage canyon and tinted lake cut by simulated hydraulic erosion, with
  Beer-Lambert depth absorption and sky reflections extending into the 1 km far field (Plan
  0034, ADR-0028, ADR-0029); Hillaire atmospheric scattering and valley haze toward the
  horizon (ADR-0026, Plan 0154); space-colonisation trees across both arid canyon pinyon and
  juniper benches (Plan 0185) and the temperate multi-species forest with surface roots,
  fallen logs and far-field mip copies (Plan 0116, Plan 0159, ADR-0091).
- **Spoken:** "We model processes, not hand-drawn looks. From its seed, the ruins world erodes
  a two-kilometre basin at start-up. Water fills the floor with Snell refraction, Beer-Lambert
  depth absorption and reflections into the one-kilometre far field, while Hillaire's physical
  sky scatters sunlight through valley haze. Trees grow by space colonisation with pipe-model
  branch radii: sparse pinyon and juniper on arid canyon benches, and eighty distinct trees
  across six temperate species in the woods, with roots draped onto the terrain, fallen logs on
  the floor, and mip copies out to the horizon."
- **Caption:** `2 km hydraulic erosion basin & Beer-Lambert water (ADR-0110, ADR-0029)`,
  `Hillaire physical sky & valley haze (ADR-0026)`, `Space-colonisation & pipe-model trees
  (ADR-0091, Plans 0159 & 0185)`.
- **Figures:** the 80-item multi-species grown forest library builds in 678.1 ms median on 4
  threads (`docs/nfr.md` section 7, `d5c6971b`, Ryzen 9 5900HS); Plan 0185's canyon `(seed,
  rows)` plant table (`ruins::shared_layers`, 27 flora items) builds in 146.17 ms median across
  up to 8 workers (`285.90 ms` 1-thread; warm cache hit `0.008 µs`, `0.756 MiB` RAM;
  `docs/nfr.md` section 7, `980dc187` / `1e65fa75`, Ryzen 9 5900HS, release); the 2 km
  hydraulic erosion basin (`Basin::build` 1024-cell `seed 1`, `3.33 MiB`, hash
  `0x0b0dc6f05b4af24a`) builds in 1.16 s (`1160.1 ms` median, `1152.1–1168.9 ms`, Ryzen 9
  5900HS, release, `load1 = 6.12` loaded indicative, Plan 0146 Phase 4a).
- **Needs:** two takes (`ruins-overlook` `22 s`, `woods-edge` `24 s`).

## 3. Light (48 s)

- **Shots:** the outdoor castle church's sunset nave, a golden sun shaft streaming through the
  west portal below the glowing stained-glass West Rose (`castle-nave`, `14 s`, `--time 17:56`,
  Plans 0155, 0160 and 0176); the ruins lake at night under real J2000 constellations, the
  Great Rift Milky Way and a full moon reflected across rippled canyon water (`ruins-night`,
  `14 s`, `--time 00:00 --moon-phase 180`, Plan 0037); the showcase hall's crystal
  clusters in seven hues (`showcase-crystals`, `10 s`); and one `10 s` live recording of a
  streamed vista arriving with steady sky light and zero dark pop-in (Plans 0145 and 0161).
- **On screen:** chromatic daylight and sky bleed transmitted through stained glass onto Gothic
  masonry; 9,096 real naked-eye catalogue stars, Milky Way dust lanes and silver-blue
  moonlight reflections on moving water beside warm braziers; seven hues of emissive crystal
  clusters bouncing light across cavern stone; and an incoming 1 km vista whose trunks and
  hills hold stable sky light from frame 0 while the live queue bakes.
- **Spoken:** "Every light source feeds one world-space lighting model. In the castle nave, low
  sunlight transmits chromatically through stained glass, casting coloured shafts and sky bleed
  across carved stone. At night, nine thousand real J2000 catalogue stars, the Milky Way's
  Great Rift and a phased moon light the canyon analytically and reflect across rippled lake
  water. Underground, emissive crystals in seven hues bake multi-directional bounce light into
  the world store and refine as you move. And while chunks stream in, unbaked surfaces hold
  steady sky light from frame zero instead of flickering from black."
- **Caption:** `Chromatic stained glass (ADR-0121, ADR-0131)`, `9,096 BSC5 J2000 stars, Milky
  Way & phased moon (ADR-0032)`, `World light store & frame-0 sky-lit streaming (ADR-0046,
  ADR-0095, ADR-0118)`.
- **Figures:** `StarCatalog::earth()` (9,096 BSC5 stars to `V <= 6.5`, 171 KiB VRAM) decodes
  in 1.22 ms (`docs/nfr.md` sections 3 and 7, Plan 0037); 2 km jump coarsest in-view lands in
  0.44 s outdoor and 2.82 s ruins, all in-view in 2.96 s and 18.66 s (`docs/nfr.md` section 7,
  `a5a7653c`, RTX 3080 Laptop, Plan 0161), with covered unbaked trunks sky-lit from frame 0
  (ADR-0118, Plan 0145); headless `headless-seg3-stream-load.mp4` (`1920x1080`, 60 fps, 10 s,
  `--pre-roll near`) captures the incoming 1 km forest arrival directly.
- **Needs:** three takes (`castle-nave` `14 s`, `ruins-night` `14 s`, `showcase-crystals`
  `10 s`); one `10 s` live windowed load recording.

## 4. Edits are operations (32 s)

- **Shot:** a `32 s` live recording in the ruins or streamed cave, terminal or HUD notice
  visible: carving into stone (printing exact removed voxel counts by material while ring-1
  bounce light fills the fresh cut immediately, Plan 0165), dropping and stacking off-grid
  props, then undercutting a stone pier so `DigLogic` severs the unsupported span via
  `Op::Detach` into a tumbling `svet-physics` compound rigid `Debris` body that collides,
  slides and settles (Plan 0172, ADR-0127).
- **On screen:** the carved cavity and immediate wall bounce light, the exact per-material edit
  result line, resting off-grid props, and the severed voxel pier tumbling on greedy `8^3`
  brick-box SAT contacts until it comes to rest.
- **Spoken:** "An edit is a geometric operation, not a diff: shape, parameters and tool go in,
  and exact removed counts by material come out as bounce light fills the cut. A hundred
  one-metre carves cost under a millisecond of CPU. Props stack off-grid, and undercutting a
  stone pier severs the span into a fixed-point compound rigid body that tumbles, collides and
  settles."
- **Caption:** the dig's printed result line and `Op::Detach -> svet-physics fixed-point
  compound SAT rigid body (ADR-0127)`.
- **Figures:** 100 radius-1 m sphere carves (4,169 voxels each) in 0.86 ms CPU (`docs/nfr.md`
  section 4, `85493243`, Ryzen 9 5900HS); fresh-hole ring-1 light wait 12.87 to 13.61 ms
  `less rest` p50 (Plan 0165); `find_unsupported` after `r = 10` carve 337 to 395 us
  (`7e42bbf`); 64 active colliding rigid bodies 1.245 ms per tick and 128 sleeping bodies
  2.46 ns (`docs/nfr.md` section 8, `3ae7c778`, Plan 0172).
- **Needs:** one `32 s` live recording (a take settles light and physics steps offline).

## 5. Determinism (38 s)

- **Shots:** two recordings of the same saved session (carves, stacked props and `Op::Detach`
  rigid-body tumbles) replayed (`--replay`) side by side, each printing the identical world and
  body state hash; followed by a terminal recording running the `svet-dst` seeded simulation
  batch and its `ddmin` shrinker (`38 s` total).
- **On screen:** two identical replay hashes; 1,000+ seeded world, faulty-channel and physics
  scenarios passing per-step invariant checks; a shrunk minimal `.dst` failure trace.
- **Spoken:** "World edits, the rigid-body solver, and sandboxed WebAssembly logic all run in
  integer and fixed-point math, with no wall clock or unseeded randomness. The same seed and
  operation log produce bit-identical voxels, poses and hashes across Linux, Windows and macOS
  in CI. Our deterministic simulation harness runs over a thousand seeded world, physics and
  network-fault scenarios, checking invariants every step and shrinking any failure to a
  minimal trace with delta debugging."
- **Caption:** the two replay hashes as printed; `Integer/fixed-point world, physics &
  svet-script-wasm across Linux, Windows & macOS CI; svet-dst ddmin shrinker (ADR-0010,
  ADR-0073, ADR-0127)`.
- **Figures:** world/op-log vector hash `0x2b6b6a0d1f9b8d75` (mips `0x6cc14fda4b7f5188`),
  pinned on Linux and confirmed across Linux, Windows and macOS CI
  (`apps/flythrough/tests/cpu/determinism.rs`, `crates/svet-physics/tests/replay.rs`, Plans
  0172 and 0175; `svet-script-wasm` deterministic tick clocks, seeded entropy and metered fuel,
  Plans 0011 and 0019); `svet-dst` world seeds 0 to 7 in the gate and 8 to 1007 in soak
  (`docs/nfr.md` section 6). Phase 4a saved replay (`determinism-demo.log`, `4` inputs / `4`
  ops) hashes `0x8f94ddf48f082dc3`, and Phase 6 `Op::Detach` physics replay
  (`seg4-edits-physics.log`, `3` inputs / `304` ops, detaching two compound `Debris` bodies of
  416 and 101 voxels) hashes `0x8cb2701c9bf4adf2` identically across repeated `--headless
  --level --replay` runs (Ryzen 9 5900HS, RTX 3080 Laptop, Plan 0146).
- **Needs:** two `--replay` recordings composed side by side in the owner's editor, plus one
  `svet-dst` terminal recording (`38 s` total).

## 6. Entities (22 s)

- **Shots:** a sunlit open wildflower-glade hillcrest take (`entities-hills`, `14 s`,
  `Woods::Biomes`) tracking a hero 14-part voxel spider crawling smoothly over curved terrain
  with Q14 quaternion support-surface easing (Plan 0162) and live cast sun shadows (ADR-0117),
  paired with an `8 s` surface-walking `.rig` clip (`walker.rig` striding straight down the
  level limestone cypress avenue of the crusader fortress under dappled midday sun,
  `clip --walk --source castle --time 12:30`, `60 fps`).
- **On screen:** a 14-part voxel spider crawling unclipped over a convex sunlit wildflower
  hillcrest with smooth normal transitions, sharp cast shadows and distant forest hills,
  followed by an elevated 3/4-front tracking shot of `walker.rig` striding with zero
  foot-sliding or vertical step bobbing across flat sunlit castle pavers.
- **Spoken:** "Creatures and props are voxel models too. Spiders crawl smoothly across curved
  terrain with fixed-point quaternion support easing and cast live sun shadows, drawn from a
  sparse five-hundred-twelve-body GPU block pool. Plain-text rig and voxtext files define up to
  thirty-two articulated parts with equipment sockets."
- **Caption:** `Plain-text .rig & .voxtext; 32 parts with sockets, Q14 surface crawl & 512-body
  sparse 4^3-block GPU pool (ADR-0051, ADR-0062, ADR-0117, ADR-0123, ADR-0127)`.
- **Figures:** up to `32` leaf-culled rigid parts per model with child entity sockets (Plan
  0163, ADR-0123); `EntityMirror` holds `512` bodies (`2,048` parts) in a `32 MiB` sparse
  `4^3`-block GPU `VolumePool` (`docs/nfr.md` section 3, Plan 0172, ADR-0127).
- **Needs:** one `14 s` `entities-hills` take and one `8 s` 60 fps `record-clip.sh` clip.

## 7. Performance (34 s)

- **Shots:** a live recording flying the grown forest, castle nave and ruins lake with the HUD
  glance/stat row on (`frame`, `main`, `bake` and `gpu` in ms; `docs/profiling.md`) on the
  RTX 3080 Laptop at `Floor`/`Rich` 1080p, then at `Portable` 720p on the laptop's integrated
  Radeon Vega iGPU; followed by a crisp still of `svet-editor`'s in-process `Profiler`
  timeline (Plan 0171) or Tracy (`34 s` total).
- **On screen:** the HUD timing row in white, comfortably inside the 16.6 ms and 33.3 ms frame
  budgets under WGSL FSR 2 upscaling, then the per-thread (`main`, `bake`) and per-pass GPU
  frame breakdown.
- **Spoken:** "It runs in real time with FSR 2 upscaling in WGSL. On a laptop RTX 3080 at
  Floor 1080p, the settled GPU march takes six to eight milliseconds in the grown forest and
  stained-glass nave, and stays under ten over reflective canyon water or the night sky. On the
  laptop's integrated Radeon Vega, Portable 720p stays inside thirty-three milliseconds, with
  main, bake and GPU passes timed every frame."
- **Caption:** `RTX 3080 Laptop, Floor/Rich 1080p (FSR 2 WGSL, ADR-0086)` and `Radeon Vega
  iGPU (RADV RENOIR), Portable 720p (< 33.3 ms)`.
- **Figures:** settled `march GPU` p50 on RTX 3080 Laptop (`Floor` 1080p, `--settle-far`,
  loaded indicative, `docs/nfr.md` section 2): 6.35 ms grown forest (`d5c6971b`, `Rich`
  6.78 ms, Plan 0159), 7.80 ms castle nave (`f2a4086d`, `Rich` 7.80 ms, Plan 0176), 8.83 ms
  castle approach (`d5c13391`, Plan 0155), 9.46 ms Water 1 ruins lake (`c168c63d`, `Rich`
  10.73 ms, Plan 0034), 8.84 ms Night Sky `00:00` (`Rich` 9.58 ms, Plan 0037). RADV RENOIR at
  `Portable` 720p (`--settle-far`, loaded indicative): settled wall p50 16.26 ms castle nave
  (GPU 14.61 ms) and 27.01 ms ruins (GPU 24.94 ms, `d5c13391`; cave bench 13.9 ms, `c3f71262`;
  grown-forest RENOIR re-read queued). No reading on the unacquired GTX 1660 baseline card may
  be spoken. Spoken figures cite these `docs/nfr.md` section 2 RTX 3080 Laptop and RADV RENOIR
  standings alongside the owner's live HUD flight recordings (`seg7a`/`seg7b`).
- **Needs:** two live HUD recordings and one high-resolution profiler timeline still (`34 s`
  total).

## 8. The editor (20 s)

- **Shot:** a `20 s` recording of `svet-editor --features profiler --source ruins` (Plans
  0138, 0164, 0169, 0170 and 0171): smooth RMB flight in the live viewport, dragging and
  dropping a `.vox` file from the desktop onto the window to place it with instant `4,096`-row
  material slab append, a hairline 3D wireframe ghost and zero world reload, then zooming and
  scrubbing CPU/GPU tracks in the built-in `Profiler` dock tab.
- **On screen:** `egui` hierarchy, searchable inspector and interactive `Profiler` timeline
  around the live view; an external `.vox` asset dropped in and stamped live with its own
  palette, glass and emissive rows; plain-text inspect-port parity.
- **Spoken:** "svet-editor wraps the live viewport with smooth flight, zero-reload vox
  drag-and-drop into the 4,096-row material slab with a hairline 3D ghost, and an interactive
  profiler you can zoom and scrub — while plain-text inspect commands give humans and AI
  agents equal control."
- **Caption:** `svet-editor: live .vox drop (4,096-row slab), interactive Profiler & plain-text
  agent inspect protocol (ADR-0115, ADR-0124, ADR-0125, ADR-0126)`.
- **Figures:** live `.vox` parse + runtime `4096`-row material slab append + ghost select
  takes 1.44 ms (`docs/nfr.md` section 4, Plan 0170); `egui` GPU pass costs 0.042 ms p50
  (`e3f559e1`), and the `Profiler` tab adds `+0.0 ms` closed and `+0.291 ms` CPU p50 open
  (`docs/nfr.md` section 2, `74595597`, Plan 0171).
- **Needs:** one `20 s` live `svet-editor` recording.

## 9. Audio (24 s)

- **Shot:** a `24 s` recording in the streamed cave with `--audio`, the device's output kept
  (`record-screen.sh --audio`, Plan 0146 Phase 2): a steady emitter knock, moving behind solid
  rock and resting props into full occlusion, hearing early wall reflections shift, and
  emerging back into clear line of sight.
- **On screen:** the cave corridor, props and the knock's emitter, muffled behind solid rock
  and opening up with room reflections as the camera clears the corner.
- **Spoken (over the first 8 s only):** "Sound runs SIMD HRTF filtering on the audio callback,
  tracing occlusion and early reflections across rock and props through the material table."
  Then ~16 s of pure spatial audio alone.
- **Caption:** `SIMD HRTF on the audio callback; ray occlusion & early reflections through the
  material table (ADR-0006, ADR-0015)`; `use headphones`.
- **Figures:** 32 HRTF voices per 256-frame (5.33 ms) callback block take 0.376 ms static and
  0.634 ms turning even CPU-capped (`docs/nfr.md` section 9, `d20568ba`, Plan 0150; 32-source
  16-ray acoustic fan 0.737 ms, `c85bac5`).
- **Needs:** one `24 s` `record-screen.sh --audio` recording; the HRIR pack ships under
  `crates/svet-audio/assets/`.

## 10. Close (20 s)

- **Shots:** the hills' crusader fortress (`castle-close` `10 s` dusk approach at `--time
  18:30`, and `castle-night` `10 s` night skyline at `--time 00:00 --moon-phase 45`), sweeping
  along the cypress processional way toward the Gothic church spires backed by a full kilometre
  of stamped far-field hills at dusk (Plan 0160), cutting to the night skyline as warm
  courtyard braziers and stained-glass lancets glow beneath real J2000 constellations, the
  Great Rift Milky Way and silver-blue moonlight (Plan 0037).
- **On screen:** the fortress battlements and church spires backed by 1 km hills at dusk, then
  warm brazier and rose-window light under constellations and the Milky Way.
- **Spoken:** "The castle is generated in integers, stamped from shared prefabs across a
  kilometre of hills, and lit by sun, stained glass, braziers and stars. svet is a modular Rust
  library workspace, not a monolithic framework: a game takes the crates it needs on Linux,
  Windows and macOS."
- **Caption:** `Shared rotated prefabs & 1 km castle far field (Plan 0160); modular Rust
  library workspace on Linux, Windows & macOS (ADR-0001, Plan 0175)`.
- **Figures:** 1,000 rotated `64^3` shared `Turned` placements add `< 2 MiB` beyond one
  559 KiB `Arc<Prefab>` (`castle: placed in 0 ms`, `docs/nfr.md` section 3, `a5704060`, Plan
  0160).
- **Needs:** two takes (`castle-close` `10 s` dusk approach and `castle-night` `10 s` night
  skyline).
