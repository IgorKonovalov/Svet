# The showcase video: narration script

The owner narrates; this file is his to edit (Plan 0146, Phase 3). The architect drafted it on
2026-12-16 from the tree, written to the owner's answers of 2026-12-16 (Plan 0146), and
refreshed it on 2026-12-22 against `v0.100.0`-bound `main` (`5f1b604d`).
Every figure cites its reading (machine, commit) or says `owed`: a figure the take or a
recording must read before the video ships. Timings are a guess at 2.5 spoken words a second.

A **take** is a headless path run with every frame settled (`--take`, ADR-0120): repeatable,
the converged look at 3840 x 2160 `--profile rich` encoded to 1920 x 1080 at 60 fps, no HUD.
A **recording** is a 1920 x 1080 window filmed live with `scripts/record-screen.sh`: the live
pacing and the HUD's rows, one try, not repeatable. Captions are the owner's video editor's;
the engine draws only its own HUD rows.

| # | Segment | Seconds | Source |
|---|---|---|---|
| 1 | The world | 20 | take |
| 2 | Based on nature | 35 | takes |
| 3 | Light | 35 | takes and one recording |
| 4 | Edits are operations | 20 | recording |
| 5 | Determinism | 30 | recordings |
| 6 | Entities | 15 | take and `record-clip.sh` |
| 7 | Performance | 25 | recordings and one still |
| 8 | The editor | 10 | recording |
| 9 | Audio | 20 | recording with sound |
| 10 | Close | 15 | takes |

About 225 s. The audio segment's narration is short and leaves the sound room to be heard.

## 1. The world

- **Shot:** the ruins' Grand Canyon strata, low along its floor and out over the canyon lake;
  take `ruins-canyon` (`--source ruins --time 09:00`).
- **On screen:** layered red-rock beds in their own colours (Plan 0154), sheer canyon walls at
  full detail, and clear turquoise-to-teal `LIQUID` lake water with Gerstner wave ripples,
  Snell refraction of the stone bed below, and traced canyon reflections (Plan 0034,
  ADR-0029).
- **Spoken:** "This is svet, a voxel engine written in Rust. Every surface here — the cliffs,
  the ruins and the lake bed beneath the waves — is made of ten-centimetre voxels, streamed in
  around the camera and ray-marched on the GPU. Nothing is a mesh, and any of it can be dug."
- **Caption:** `10 cm voxels (5 cm metric-ready, Plan 0176), ray-marched in wgpu compute`.
- **Needs:** the take and its path (Plan 0146, Phases 1 and 2).

## 2. Based on nature

- **Shots:** the ruins' overlook rising over the reflective canyon lake to the horizon
  (`ruins-overlook`); the grown woods' grove edge under the owner's fixed low sun
  (`woods-edge`, `--sun 15,215`).
- **On screen:** the canyon and its tinted lake as erosion cut them, still reflecting the sky
  into the 1 km far field (Plan 0034); atmospheric scattering and valley haze toward the
  horizon; multi-species grown trees — pines, birch, willow, spreading oak and spruce — with
  surface roots and fallen logs (Plan 0159).
- **Spoken:** "We model processes, not looks. This canyon was not drawn: the ruins world
  erodes a two-kilometre basin from its seed at start-up, and water fills its floor with real
  refraction and depth absorption. The sky scatters sunlight through air and haze, and the
  forest grows eighty distinct trees across six species, branch by branch."
- **Caption:** `Simulated erosion basin & metric water (ADR-0110, ADR-0029)`, `Hillaire's
  atmosphere (ADR-0026)`, `Multi-species grown forest (Plan 0159)`.
- **Figures:** the 80-item multi-species grown library builds in 678.1 ms median on 4 threads
  (`docs/nfr.md` section 7, `d5c6971b`, Ryzen 9 5900HS); the 2 km basin's erosion start-up
  time is **owed** a reading at Phase 4's commit if spoken.
- **Needs:** two takes (`ruins-overlook`, `woods-edge`).

## 3. Light

- **Shots:** the outdoor castle church's sunset nave, a golden volumetric sun shaft streaming
  through the west portal below the glowing stained-glass West Rose (`castle-nave`,
  `--time 17:56`, Plans 0155, 0160 and 0176); the ruins lake at night under real J2000
  constellations, the Great Rift Milky Way and a phased moon reflected across rippled water
  (`ruins-night`, `--time 20:30 --moon-phase 90` or `00:00`, Plan 0037); the showcase hall's
  crystal clusters in seven hues (`showcase-crystals`); and one live recording of a place
  streaming in without going dark (Plans 0145 and 0161).
- **On screen:** chromatic daylight transmitted through stained glass onto stone; nine
  thousand real naked-eye stars, Milky Way dust lanes and silver-blue moonlight reflections on
  moving water beside warm braziers; every glowing crystal lighting the cavern; and a streamed
  vista whose trunks and hills hold stable sky light while baking.
- **Spoken:** "Light comes from the sun, the sky, stained glass, nine thousand real catalogue
  stars, a phased moon, and every glowing voxel, baked into a world store and refined as you
  move. Past the detailed world, a far field carries land and lakes to a kilometre. And while
  a place streams in, unbaked surfaces hold steady sky light instead of flickering from black."
- **Caption:** `Chromatic stained glass (ADR-0121, ADR-0131)`, `BSC5 J2000 stars, Milky Way &
  phased moon (ADR-0032)`, `3-level 1024 m far field (ADR-0095)`.
- **Figures:** `StarCatalog::earth()` (9,096 BSC5 stars to `V <= 6.5`, 171 KiB VRAM) decodes
  in 1.22 ms (`docs/nfr.md` sections 3 and 7, Plan 0037); 2 km jump coarsest in-view lands in
  0.44 s outdoor and 2.82 s ruins, all in-view in 2.96 s and 18.66 s (`docs/nfr.md` section 7,
  `a5a7653c`, RTX 3080 Laptop, Plan 0161), with covered unbaked trunks sky-lit from frame 0
  (ADR-0118, Plan 0145). Live load recording's exact time **owed** at Phase 4's commit if
  spoken.
- **Needs:** three takes (`castle-nave`, `ruins-night`, `showcase-crystals`); one live
  windowed load recording.

## 4. Edits are operations

- **Shot:** a recording in the ruins or streamed cave, terminal or HUD notice visible: carving
  into stone (printing exact removed voxel counts by material while fresh-hole bounce light
  lands immediately, Plan 0165), then undercutting a stone pier or arch so `DigLogic` severs
  the unsupported span via `Op::Detach` into a tumbling `svet-physics` rigid `Debris` body
  that bounces, slides and settles (Plan 0172, ADR-0127).
- **On screen:** the carved hole and fresh wall light, the per-material edit result line, and
  the severed voxel pier tumbling off-grid on compound brick-box contacts until it comes to
  rest.
- **Spoken:** "An edit is an operation, not a diff: a shape, its parameters and a tool go in,
  and the exact count of what it removed, by material, comes out. Undercut a stone pier and
  the unsupported span detaches as a fixed-point rigid body that tumbles, collides and settles.
  A hundred one-metre carves cost under a millisecond of CPU."
- **Caption:** the dig's printed result line and `Op::Detach -> svet-physics compound SAT
  rigid body (ADR-0127)`.
- **Figures:** 100 radius-1 m sphere carves (4,169 voxels each) in 0.86 ms CPU (`docs/nfr.md`
  section 4, `85493243`, Ryzen 9 5900HS); fresh-hole ring-1 light wait 12.87 to 13.61 ms
  `less rest` p50 (Plan 0165); `find_unsupported` after `r = 10` carve 337 to 395 us
  (`7e42bbf`); 64 active colliding rigid bodies 1.245 ms per tick and 128 sleeping bodies
  2.46 ns (`docs/nfr.md` section 8, `3ae7c778`, Plan 0172).
- **Needs:** one live recording (a take settles light and physics steps offline).

## 5. Determinism

- **Shots:** two recordings of the same saved session (carves and `Op::Detach` rigid-body
  tumbles) replayed (`--replay`) side by side, each printing the identical world hash; a
  terminal running the `svet-dst` seeded simulation batch and its shrinker.
- **On screen:** two identical hashes; seeded world, network and physics scenarios passing; a
  shrunk `.dst` failure file.
- **Spoken:** "Both the world and its rigid-body physics run in integer and fixed-point math.
  The same operations on the same seed give bit-identical voxels and body poses on Linux,
  Windows and macOS, checked in CI on every push. A seeded simulation tests over a thousand
  scenarios against the engine's invariants and shrinks any failure to the few steps that
  cause it."
- **Caption:** the two replay hashes as printed; `Bit-identical voxels & fixed-point physics
  across Linux, Windows and macOS CI`.
- **Figures:** world/op-log vector hash `0x2b6b6a0d1f9b8d75` (mips `0x6cc14fda4b7f5188`),
  pinned on Linux and confirmed across CI arms (`apps/flythrough/tests/cpu/determinism.rs`,
  `crates/svet-physics/tests/replay.rs`, Plans 0172 and 0175); `svet-dst` world seeds 0 to 7
  in the gate and 8 to 1007 in soak (`docs/nfr.md` section 6). The live replay's hash is
  **owed** by Phase 4's recording.
- **Needs:** two recordings composed side by side in the owner's editor, plus one terminal
  recording.

## 6. Entities

- **Shots:** a clean ground-level outdoor take (`entities-hills`) of voxel spiders crawling
  smoothly across sunlit grassy hills with Q14 support-surface easing (Plan 0162) and live
  cast sun shadows (ADR-0117), paired with an orbited `.rig` clip (`walker` or `spider`,
  `record-clip.sh --fps 60`).
- **On screen:** multi-part voxel creatures crawling unclipped over curved terrain, casting
  sharp shadows on the grass, and an orbited `.rig` walk cycle.
- **Spoken:** "Creatures and props are voxel models too: up to thirty-two rigid parts with
  equipment sockets, posed in fixed point from plain-text rig files and drawn from a sparse
  GPU pool."
- **Caption:** `.rig & .voxtext as text; 32 parts, sockets & 512-body sparse pool (ADR-0123,
  ADR-0127)`.
- **Needs:** one `entities-hills` take and one 60 fps `record-clip.sh` clip.

## 7. Performance

- **Shots:** a recording flying the grown forest and ruins lake with the HUD glance/stat row
  on (`frame`, `main`, `bake` and `gpu` in ms; `docs/profiling.md`) on the RTX 3080 Laptop,
  then at `Portable` 720p on the laptop's Radeon Vega iGPU; plus one crisp still of
  `svet-editor`'s in-process `Profiler` mini-timeline (Plan 0171) or Tracy.
- **On screen:** the HUD timing row in white, comfortably inside the 16.6 ms and 33.3 ms frame
  budgets, followed by the per-thread / per-pass timeline still.
- **Spoken:** "It runs in real time. On a laptop RTX 3080 the settled GPU march of the grown
  forest or castle nave takes about six to eight milliseconds — under ten even over reflective
  canyon water or a starry night — and the laptop's integrated Vega runs the ruins and castle
  at Portable inside thirty-three milliseconds."
- **Caption:** `RTX 3080 Laptop, Floor/Rich, 1080p` and `Radeon Vega iGPU (RADV RENOIR),
  Portable, 720p`.
- **Figures:** settled `march GPU` p50 on RTX 3080 Laptop (`Floor` 1080p, `--settle-far`,
  loaded indicative, `docs/nfr.md` section 2): 6.35 ms grown forest (`d5c6971b`, `Rich`
  6.78 ms, Plan 0159), 7.80 ms castle nave (`f2a4086d`, `Rich` 7.80 ms, Plan 0176), 8.83 ms
  castle approach (`d5c13391`, Plan 0155), 9.46 ms Water 1 ruins lake (`c168c63d`, `Rich`
  10.73 ms, Plan 0034), 8.84 ms Night Sky `00:00` (`Rich` 9.58 ms, Plan 0037). RADV RENOIR at
  `Portable` 720p (`--settle-far`, loaded indicative): settled wall p50 16.26 ms castle nave
  (GPU 14.61 ms) and 27.01 ms ruins (GPU 24.94 ms, `d5c13391`; cave bench 13.9 ms, `c3f71262`;
  grown-forest RENOIR re-read queued). No reading on the unacquired GTX 1660 baseline card may
  be spoken. Live flight wall/GPU readings are **owed** a re-read at Phase 4's commit so
  spoken numbers match the filmed HUD.
- **Needs:** two recordings and one high-resolution profiler timeline still.

## 8. The editor

- **Shot:** a recording of `svet-editor --features profiler --source ruins` (Plans 0138, 0164,
  0169, 0170 and 0171): smooth RMB flight in the viewport, dragging and dropping a `.vox` file
  from the desktop onto the window to place it live with a hairline 3D wireframe ghost and
  zero world reload, and clicking a frame bar in the built-in `Profiler` dock tab to inspect
  CPU/GPU tracks and scopes.
- **On screen:** `egui` hierarchy, inspector and `Profiler` mini-timeline around the live view;
  an external `.vox` asset dropped in and stamped with its own palette and glass/emission rows.
- **Spoken:** "For people, an editor window wraps the live view with zero-reload vox
  drag-and-drop and a built-in frame profiler. For agents, every click and import is a plain
  line of text over the inspect port."
- **Caption:** `svet-editor: live .vox drop, in-process Profiler & agent text protocol
  (ADR-0115, ADR-0125, ADR-0126)`.
- **Figures:** live `.vox` parse + runtime `4096`-row material slab append + ghost select
  takes 1.44 ms (`docs/nfr.md` section 4, Plan 0170); `egui` GPU pass costs 0.042 ms p50
  (`e3f559e1`), and the `Profiler` tab adds `+0.0 ms` closed and `+0.291 ms` CPU p50 open
  (`docs/nfr.md` section 2, `74595597`, Plan 0171).
- **Needs:** one recording.

## 9. Audio

- **Shot:** a recording in the streamed cave with `--audio`, the device's output kept
  (`record-screen.sh --audio`, Plan 0146 Phase 2): a knock, then moving behind a rock wall and
  back into line of sight.
- **On screen:** the cave and the knock's emitter, muffled behind solid rock and opening up as
  the camera clears the corner.
- **Spoken (over the first 6 s only):** "Sound is spatial: filtered per ear with head-related
  transfer functions, and muffled by the rock and props between you and it, traced through the
  same material table." Then the sound alone.
- **Caption:** `SIMD HRTF on the device callback, occlusion through the material table
  (ADR-0006)`; `use headphones`.
- **Figures:** 32 HRTF voices per 256-frame (5.33 ms) callback block take 0.376 ms static and
  0.634 ms turning even CPU-capped (`docs/nfr.md` section 9, `d20568ba`, Plan 0150; 32-source
  16-ray acoustic fan 0.737 ms, `c85bac5`).
- **Needs:** `record-screen.sh --audio`; the HRIR pack ships under
  `crates/svet-audio/assets/`.

## 10. Close

- **Shots:** the hills' crusader fortress (`castle-close`: `castle-approach` and
  `castle-skyline`), sweeping over the processional way and Gothic church spires against a
  full kilometre of stamped far-field hills at dusk (Plan 0160), cutting to night as warm
  courtyard braziers and stained-glass lancets glow beneath the Milky Way and silver-blue
  moonlight (Plan 0037).
- **On screen:** the fortress battlements and church spires backed by 1 km hills instead of
  flat haze, then warm brazier and rose-window light under constellations and the Great Rift.
- **Spoken:** "The castle is generated in integers, stamped onto a kilometre of hills through
  shared prefabs, and lit by the same sun, stars and braziers. svet is a library workspace on
  Linux, Windows and macOS: a game takes the crates it needs."
- **Caption:** `Shared rotated prefabs & 1 km castle far field (Plan 0160); Linux, Windows &
  macOS (Plan 0175)`.
- **Figures:** 1,000 rotated `64^3` shared `Turned` placements add `< 2 MiB` beyond one
  559 KiB `Arc<Prefab>` (`castle: placed in 0 ms`, `docs/nfr.md` section 3, `a5704060`, Plan
  0160).
- **Needs:** one or two takes (`castle-close`).
