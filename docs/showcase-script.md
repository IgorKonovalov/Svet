# The showcase video: narration script

The owner narrates; this file is his to edit (Plan 0146, Phase 3). The architect drafted it on
2026-12-16 from the tree, written to the owner's answers of 2026-12-16 (Plan 0146).
Every figure cites its reading (machine, commit) or says `owed`: a figure the take or a
recording must read before the video ships. Timings are a guess at 2.5 spoken words a second.

A **take** is a headless path run with every frame settled (`--take`, ADR-0120): repeatable,
the converged look, no HUD. A **recording** is a window filmed live with
`scripts/record-screen.sh`: the live pacing and the HUD's rows, one try, not repeatable.
Captions are the owner's video editor's; the engine draws only its own HUD rows.

| # | Segment | Seconds | Source |
|---|---|---|---|
| 1 | The world | 20 | take |
| 2 | Based on nature | 35 | takes |
| 3 | Light | 35 | takes and one recording |
| 4 | Edits are operations | 20 | recording |
| 5 | Determinism | 30 | recordings |
| 6 | Entities | 15 | `record-clip.sh` |
| 7 | Performance | 25 | recordings |
| 8 | The editor | 10 | recording |
| 9 | Audio | 20 | recording with sound |
| 10 | Close | 15 | take |

About 225 s. The audio segment's narration is short and leaves the sound room to be heard.

## 1. The world

- **Shot:** the ruins' canyon, low along its floor and out over the lake; take `ruins-canyon`.
- **On screen:** rock beds in their own colours, the canyon walls at full detail, the lake.
- **Spoken:** "This is svet, a voxel engine written in Rust. Every surface here is made of
  ten-centimetre voxels, streamed in around the camera and ray-marched on the GPU. Nothing is
  a mesh, and any of it can be dug."
- **Caption:** `10 cm voxels, ray-marched in wgpu compute`.
- **Needs:** the take and its path (Plan 0146, Phases 1 and 2).

## 2. Based on nature

- **Shots:** the ruins' overlook rising to the horizon (`ruins-overlook`); the woods' grove
  edge under a low sun (`woods-edge`).
- **On screen:** the canyon as erosion cut it; the sky's colour toward the horizon; grown
  trees with roots and fallen logs.
- **Spoken:** "We model processes, not looks. This canyon was not drawn: the ruins world
  erodes a two-kilometre basin from its seed at start-up, and the canyon follows the water.
  The sky is a model of the atmosphere, scattering the sun through air and haze. The trees
  are grown, branch by branch, and leave roots and logs behind."
- **Caption:** `Simulated erosion basin (ADR-0110)`, `Hillaire's atmosphere (ADR-0026)`,
  `Grown trees (Plan 0116)`.
- **Figures:** the basin is 2 km across and eroded in about 1 to 2 s on the dev box
  (`docs/flythrough.md`, `--source ruins`; a stated figure, **owed** a reading with its commit
  if spoken).
- **Needs:** two takes.

## 3. Light

- **Shots:** the woods' key light and sky (`woods-edge`, continued); the far field to the
  horizon from the overlook (`ruins-overlook`, continued); the showcase hall's crystal
  clusters in seven hues (`showcase-crystals`); a recording of a place loading after Plan
  0145.
- **On screen:** sun shadows and sky light under the canopy; the land to about a kilometre;
  every glowing crystal lighting the hall; a place that streams in without going dark.
- **Spoken:** "The light is the sun, the sky and every glowing voxel, baked into a store the
  world carries and refined as you move. Past the detailed world, a far field carries the land
  to the horizon. Every crystal here is a light. And while a place loads, the light holds
  still instead of flickering in."
- **Caption:** `Far field: 3 levels to 1024 m` (`docs/flythrough.md`, `--far-field`).
- **Figures:** the load segment's time to in-view landing **owed** at Plan 0145's close (its
  readings log); the far field's reach is a design figure, not a reading.
- **Needs:** two takes; one recording on Plan 0145's light (the take settles every frame, so
  it cannot show loading).

## 4. Edits are operations

- **Shot:** a recording in the streamed cave, headlamp on: one dig, the terminal beside the
  window showing the edit's result line.
- **On screen:** the hole, the light landing on the new walls, the per-material counts.
- **Spoken:** "An edit is an operation, not a diff: a shape, its parameters and a tool go in,
  and the exact count of what it removed, by material, comes out. A hundred one-metre carves,
  over four thousand voxels each, cost under a millisecond of CPU."
- **Caption:** the dig's result line as printed.
- **Figures:** 100 carves of radius 1 m, 4169 voxels each, 0.86 ms of CPU on the RTX 3080
  Laptop's 5900HS (`docs/nfr.md` section 4, 85493243).
- **Needs:** a recording, the terminal in frame (a take settles the light at once).

## 5. Determinism

- **Shots:** two recordings of the same saved session replayed (`--replay`), side by side,
  each printing the world's hash; a terminal running the seeded simulation batch and its
  shrinker.
- **On screen:** two identical hashes; the batch's seeds passing; a shrunk failure file.
- **Spoken:** "The world is deterministic. The same operations on the same seed give the same
  voxels, bit for bit, on Linux and on Windows; CI checks it on every push. The same session
  replayed gives the same hash. A seeded simulation runs over a thousand scenarios against the
  engine's invariants, and shrinks any failure to the few steps that cause it."
- **Caption:** the two hashes as printed; `Same voxels on Linux and Windows, checked in CI`.
- **Figures:** the world vector's hash `0x2b6b6a0d1f9b8d75`, pinned on Linux and confirmed by
  the Windows CI arm (`apps/flythrough/tests/determinism.rs`); the batch's world seeds 0 to 7
  in the gate, 8 to 1007 in the soak tier (`docs/nfr.md` section 6). The replay's hash
  **owed** by the recording.
- **Needs:** the side-by-side is two recordings put together in the owner's editor; no engine
  change.

## 6. Entities

- **Shot:** the spider's `walk` and the walker's `walk` clips, orbited (`record-clip.sh`).
- **On screen:** voxel-model creatures, rigid parts posed by their clips.
- **Spoken:** "Creatures are voxel models too: rigid parts, posed in fixed point, animated by
  clips written as text."
- **Caption:** `.rig files: parts, materials and clips as text`.
- **Needs:** two clips at 60 fps; exists.

## 7. Performance

- **Shots:** a recording flying the woods with the stat row on (the frame, main, bake and GPU
  in ms, and the frame strip; `docs/profiling.md`), then the same on the iGPU at Portable;
  one still of Tracy's timeline.
- **On screen:** the row in white, under budget.
- **Spoken:** "It runs in real time. On a laptop RTX 3080 a frame of the forest takes about
  twelve milliseconds, and the integrated Vega of the same laptop runs it at Portable in
  about twenty-four."
- **Caption:** `RTX 3080 Laptop, Floor, 1080p` and `Radeon Vega iGPU, Portable, 720p`.
- **Figures:** wall p50 12.35 ms forest, 10.88 hills, 18.50 ruins, 13.44 cave (RTX 3080
  Laptop, Floor, 5216b71c, loaded); RENOIR at Portable 24.0 ms forest, 28.4 hills
  (cde2e966; older than the RTX figures). No reading on the baseline GPU class (GTX 1660):
  none may be spoken. Both **owed** a re-read at the recording's commit.
- **Needs:** two recordings; the stat row reads on video, Tracy's timeline does not at 1080p
  (small text, many lanes), so it is a still with a caption.

## 10. Close

- **Shot:** the hills' fortress: the processional way to the church's west front and into the
  nave (`castle-approach`).
- **Spoken:** "The castle is generated in integers, stamped into the hills, and lit by the
  same sun. svet is a library: a game takes the parts it needs."
- **Needs:** one take.

## 8. The editor

- **Shot:** a recording of `svet-editor --source ruins`: a click in the hierarchy, a setting
  changed in the inspector, the view answering.
- **Spoken:** "For people, one editor window around the view. For agents, the same actions as
  lines of text: every click is a line an agent could send."
- **Caption:** `svet-editor: egui panels around the run (ADR-0115)`.
- **Needs:** one recording; ready as Plan 0138 shipped it (the owner's window, 2026-12-12:
  "Editor is great, this is the way to go"); its leftovers are readings, not looks.

## 9. Audio

- **Shot:** a recording in the streamed cave with `--audio`, the device's output kept
  (`record-screen.sh --audio`, Plan 0146 Phase 2): a knock, then the camera behind a rock wall
  and out again.
- **On screen:** the cave; the knock's source.
- **Spoken (over the first 6 s only):** "Sound is spatial: heard through head-related
  filters, and muffled by the rock between you and it, read from the same materials."
  Then the sound alone.
- **Caption:** `HRTF on the device callback, occlusion through the material table`; "use
  headphones".
- **Needs:** the `--audio` option of `record-screen.sh`; the HRIR pack ships under
  `crates/svet-audio/assets/`.

