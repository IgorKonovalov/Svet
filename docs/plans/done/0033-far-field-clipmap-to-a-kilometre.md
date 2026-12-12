# 0033: The far field: a clipmap of three coarse chunk levels to about 1 km

> **Status:** done (2026-12-11): the far field to 1 km, rasterised in every profile; misses on the RENOIR's rings and the RTX hit pass recorded
> **Cut 2026-12-04 to 2026-12-08 (architect):** text moved verbatim to [logs/0033.md](../logs/0033.md) ("Moved from the
> plan"); the file before is at `a7fba72b`. The one rewrite (owner, 2026-12-04) follows Phase 14, for the raster.
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** [ADR-0028](../../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md) (proposed with
> this plan; revised in place 2026-11-17 and 2026-11-26),
> [ADR-0095](../../adrs/0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md)
> (proposed: the raster arm, pending brief 0), ADR-0112 (proposed with brief 7b: the stored sun term); ADR-0003, 0012, 0013, 0027, 0034, 0042, 0046, 0049, 0070, 0079, 0082,
> 0083, 0090.
> **Source:** the owner's outdoor answers (2026-10-22: view range about 1 km with the far-field clipmap; the forest as
> the scene); his priority of 2026-11-03 (a stable image, no flicker or aliasing); the review of 2026-11-10.
> **Runs:** brief 7g done (answer 21). Then the shortened path (answer 16), for the raster only: 4a (with 1b's bars)
> and 4b (with the fly-through's switches) in one run, the window (9), then 8 (one batch of readings), 10. Plan 0035's brief 5a runs before them.
> **Paths:** the names below are the tree's as read on 2026-11-26 (main `69d5ce97`) with Plan 0125's renames
> (`LodSettings`, `GpuWorldConfig`, `MirrorWindow`). `dev` re-reads them at each brief's start and the tree wins. Plan
> 0081, named by the re-reads for a hit bit and a binding, was dropped on 2026-12-03: no brief waits for it.
> **Readings** go in `docs/plans/logs/0033.md`. `dev` edits no `nfr` file: the rows are the architect's at the close,
> from brief 8's live bytes and quiet rates with the census cited.
> **Exploration (owner, 2026-11-10; lane rules 2b):** Phases 1 to 8 are exploration and the owner's window in Phase 9 is
> their gate (Phase 11's stillness line is the one bar before a window, the owner's order of 2026-12-05). Each lands its
> CPU tests of data, determinism and API. Every test that judges the image (goldens, SSIM or pixel floors, stillness,
> settle and difference bars) runs as a reading from `live/`, a `mod reading` or the strip tool, goes in the readings
> log, and is written as a test in Phase 10 against the picks.

## TL;DR

Beyond the full-detail sphere the world is drawn from three coarse levels of 20, 40 and 80 cm cells. Each level is a
sphere of 22 *clip chunks* (a chunk of 64³ cells: 12.8, 25.6 and 51.2 m on an edge) around the camera, generated
directly by the source's `coarse_chunk`, streamed by the clip residency and patched by an overlay of half-rule mips
where the world was edited. **That world half is built and on main.** The render half draws those cells to 1024 m: the
primary ray's hit record gains a level, a clip hit reads no baked light, and the key light's far occluder is the column
map's horizon continued over the levels, with no lighting ray. Brief 0's spike read the marched clipmap (ADR-0028)
against the levels rasterised as meshes into a depth prepass (ADR-0095) and found no winner. **The owner picked the
raster in a window (Phase 13, 2026-12-06): it draws the far field in every profile, and the march is deleted (Phase
14).** The far light is still at rest (Phase 11). Open: the far slopes' shimmer in motion (window 0033g). Phase 7 read
it as the key light recomputed at every jittered hit; the sunlight is stored per world cell, prefiltered, refreshed only
when the sun steps or the terrain changes and read at the pixel's footprint (answers 14 and 18). The headless proof
is a box 150 m away on a ground plane: absent with the far field off, hit at exactly its face with it on.

## Context & problem

The owner wants outdoor scenes seen to about 1 km as a general engine capability (2026-10-22). The LOD-only ring cannot
grow to it: a 1 km ball is about 30 million chunks, each generated at full detail before downsampling. ADR-0028 records
the decision and the rejected alternatives. The arithmetic the plan rests on (`chunks_in_ball` and the disc of the same
rule):

- **Pixel footprint.** At the fly-through's 1-radian vertical field of view a pixel subtends `2 tan(0.5) / H`: 1.012
  mrad at 1080 and 1.517 mrad at 720. The default frame is FSR 2 at 1.5, so a 1080p window marches a 720p internal
  frame. A level-`k` cell (`0.1 x 2^k` m) is one pixel at `98.8 x 2^k` m at 1080 and at `65.9 x 2^k` m at 720.
- **Switch distances.** Level `k` takes over at `s_k = (r_(k-1) - 2) x 64 x 2^(k-1)` voxels, `r_0 = r_full`, `r_k =
  r_clip`: the distance inside which every finer chunk is resident. Under a jittered frame the switch moves closer by up
  to `w_k = 64 x 2^(k-1)` voxels. At `r_full` 16 and `r_clip` 22: s_1 = 896 voxels (89.6 m, band from 83.2 m), s_2 =
  2560 (256 m, from 243.2 m), s_3 = 5120 (512 m, from 486.4 m). Level 3 is guaranteed to (22 - 2) x 512 = 10 240 voxels,
  1024 m, the far limit. Where its level starts a cell is 2.38, 1.63 and 1.63 px at 1080p and 1.58, 1.08 and 1.08 px at
  the 720p internal frame; where it ends, 0.77 and 0.51 px. Every clip cell is near or under one internal pixel, the
  regime the owner's stability priority is about.
- **`r_full` moves.** The pressure rule moves `r_full` by one chunk through `Streamer::set_radii`, so `s_1` moves by 64
  voxels (6.4 m) a step; `s_2` and `s_3` depend on `r_clip` only. At Portable `lod.r_full` is 12, so `s_1` is 640 voxels
  (64 m).
- **Residency and the census** (brief 4a's arithmetic; brief 2b's readings): the log, "Moved from the plan, 2026-12-06".
- **The forest is a finite 307 m square** (`TREE_BOX_EDGE` 3072, Plan 0032's scene, between `MOUTH` and `FOREST`),
  `LEAF_FILL` is 64 (the owner's pick) and the default `--trees` is `sparse`, so every bare-hills run passes `--trees
  none`. From the forest's own spawn every tree is inside 256 m, so far trees are judged from the poses under "The world
  half".

## Decision

**Three clip levels of clip chunks, generated by the source** (ADR-0028; built). `WorldSource::coarse_chunk(at:
ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill` is a provided method answering `Unsupported`; a source that
implements it fills a level's 64³ cells or answers `Uniform(material)`. `svet-world`'s `clip.rs` holds `ClipCoord`,
`ClipChunk` (`Uniform` or `Cells`), the `ClipResidency` (levels 1 to 3, `r_clip`, hysteresis, rule) the `Streamer`
drives as more tiers on its worker pool, and the edit overlay (`ChunkMips` under the residency's rule, kept per edited
chunk beside its persistence entry). Both readings of the half rule are built (owner, 2026-10-22): `MipRule::Half` (the
default: a cell with at least 4 of its 8 children, level by level) and `MipRule::HalfVolume` (at least half of its `8^k`
voxels); they agree at level 1. The streamer passes the rule to `coarse_chunk` and builds the overlay under it, so cells
and overlay never disagree. Phase 9 picks the default.

**The cells reach the frame as meshes** (ADR-0095; the owner's pick, Phase 13): each `Cells` clip chunk is meshed, one
render pass before the hit pass writes depth and a record, and the near march ends at the raster depth. The text below
that names `far_walk.wgsl`, clip records or a walk that takes the far field is the march's, as written before the pick;
"Briefs 1b to 8 on the raster" says how each brief reads, and the one rewrite after Phase 14 folds it in.

**Who sees the far field.** Only the primary ray (the cube look): the raster's depth and record end its near march. The
key light takes the column horizon over the levels (Phase 6), with no ray. The sky ray, the per-pixel sources' pair, the
bake's rays (level 0 only; nothing of the far field enters `Shadow`), the probe rays, the translucent walk, the glass
reflection and the field look take none. With the far field off the frame is today's and every existing golden holds its
floor. The march's level rule and its table of callers are in the log.

**Absent is sky** (Plan 0032 Phase 10; ADR-0027's Outcome). An absent chunk sends the walk one level coarser at the same
point: a level holds its whole ball, so a missing finer chunk shows the coarser cell and never a hole. At the coarsest
level an absent clip chunk is air to the primary ray (the ball's edge, or a clip chunk not yet generated).
Nothing is an occluder by its absence.

**A clip hit and light.** A clip hit (level above 0) reads no baked store: `reads_store` is false for it, its emissive
term is 0, and it is not counted in `store_missing`. The store also holds the sky's and the key light's visibility per
face (ADR-0070, ADR-0079); a clip hit reads none of it. Its sky term is `E_sky(n)` unoccluded with no ray, behind a
setting `far_field.sky_ray` (`off` by default, a `Live` row; owner, 2026-11-17). The bake's sky rays cap at the chunk's
reach, so a far ridge does not darken a near face's baked visibility; that loss at the horizon band is accepted and read
in Phase 8's low-sun runs. Its key light is the column horizon (Phase 6). It takes the list lights as any hit does. Its
stored normal is the clip normal (`face`, or a `gradient` over the hit cell's 3³ neighbourhood); ADR-0042's blend and
ADR-0049's store read are for level-0 hits. The near far normal is `[4, 8]` (`DEFAULT_FAR_NORMAL`), so the near side of
the first seam is at full far weight (a voxel is 0.6 px at `s_1`).

**`clip_switch` follows the live radii.** The mirror writes `s_1` from the streamer's current `r_full` at every sync.
With the far field on the application keeps the residency's `r_lod` equal to `r_full` in every `set_radii` call, so the
LOD-only ring stays empty when the pressure rule moves `r_full` (`Residency::r_lod`, `BuildSettings::residency` and the
pressure rule's call in `run/frame.rs` are edited, not the renderer).

**Rejected** (the rest are in ADR-0028): a cylinder instead of a sphere per level (uniform clip chunks cost a table
entry, and one residency rule is worth more than the saving); storing only each level's shell (a whole ball is the
fallback for late finer data and the support of the continuous switch); switching level on residency alone (the boundary
would be the chunk sphere's staircase) in favour of the distance rule with residency as the fallback; a record in the
baked store for a clip cell (outdoor light is the sun and the sky, and the store's key has no level); a lighting ray
over the far field (a per-frame ray on every far pixel that the defaults have no history to average, ADR-0082).

## Architecture diagram

```mermaid
flowchart LR
    subgraph world [svet-world, built]
        S[WorldSource\ncoarse_chunk] --> W[Streamer\nfull + clip tiers\non workers]
        E[edit result\ntouched chunks] --> O[edit overlay\nhalf-rule mips] --> W
        W --> C[(World: full chunks,\nclip chunks per level)]
    end
    subgraph render [svet-render, the raster arm]
        C --> M[mirror sync\nnear window + level tables\nquads per clip chunk]
        M --> H[hit pass\nraster depth bounds the march]
        C --> T[level column tiles] --> K[key_horizon.wgsl\n7 more steps over the levels]
        H -.level 0 only.-> B[bake and probe rays\ntoday's walk]
    end
```

## The world half (briefs 1a to 5): done, on main since 2026-12-01

Phases 1 (world half), 2, 3 and 5 are built; their text, the rulings that amended them and dev's notes are in the
readings log. What stands from them for the briefs still to run:

- **Names.** `ClipFill { Unsupported, Uniform, Cells }` (the plan's `Coarse`); `ClipChunk::Cells(Box<Chunk>)`;
  `CLIP_LEVELS` 3; `World::generate_clip(level, extent, rule, source, threads)` returns the clip chunks inserted;
  `PlaneBoxSource` is public in `svet-world` (`clip.rs`) for the render tests; `Streamer::note_edits(&World,
  &[ChunkCoord])`; the fly-through's `trees::FarCanopy::{Envelope, Voxels}` and `trees::FarTrees::{Sampled, Exact}`.
- **The outdoor coarse path is the point sample.** A cell is solid exactly when its test voxel (`lo + e / 2 - 1` on each
  axis) is solid in the full detail. The caverns are left out (they are sealed: no viewer outside sees one), the tunnel
  and the chamber are carved, and the top solid cell of every column is grass at every level. ADR-0028 carries the
  clauses: exposure is read inside the chunk (a neighbour across the chunk's face is not air); an interior left out must
  be sealed; a coarse path that samples is judged against the full detail at its test voxel.
- **Far trees** (owner, 2026-11-17, 2026-11-26, 2026-11-27). The canopy is its envelope as solid `leaf` at levels 1 to 3
  (`FarCanopy::Envelope`; the half rule over the voxels stays as the arm `Voxels`). The default cells are the sampled
  envelope (`FarTrees::Sampled`: a cell that meets a tree's box takes the envelope forest's material at its test voxel,
  no full chunk generated); the exact reduction stays as the arm `Exact`. A far trunk is a whole cell or absent by where
  the test voxels fall: at level 2 a radius-3 trunk always keeps a cell and a radius-2 trunk most times; at level 3
  about 45 % and 20 % (arithmetic). The owner judges the far forest by eye at Phase 9. The forest's box stays until he
  asks for more.
- **Poses for far trees** (ruling 3). Every item that judges trees at levels 2 and 3 (brief 0, brief 7's canopy arms,
  Phase 8's bars 5 and 6, Phase 9) runs from the hills south of the box, facing +y, 30 m over the ground: `[0, -2624]`
  (the box across the rings of levels 1 and 2) and `[0, -5568]` (levels 2 and 3). Brief 4b adds them as spawns beside
  `vista`.
- **Recorded limits, each looked at once in Phase 9 from beyond `s_1`:** a dig that opens a cavern shows rock in the
  unedited chunks behind it; the tunnel's roof slot draws a feature thinner than a cell as a whole cell where its test
  voxel hits it; an edited chunk under a far canopy shows a 6.4 m notch (its overlay is the exact mips of a fill-64
  canopy beside solid envelopes); a thin cap whose only air neighbour is across a chunk face takes the plain majority
  (under `HalfVolume`, grass over soil shows soil at levels 2 and 3 on that contour).
- **Not covered (brief 5):** a placement written into a chunk at insertion (ADR-0066) and `StampedSource`'s prefabs are
  absent from the clip levels; Plan 0116's far copies write theirs through `PlantedSource::coarse_chunk`.
- **Scenes are not changed to pass a bar** (owner, 2026-11-22): the roof slot and the forest's box stay as generated.

## Implementation phases

The phases run as **briefs**, each one commit and one log row:

| brief | from | takes | runs |
|---|---|---|---|
| 1a, 2a, 2a', 2a'', 2b, 2c, 3, 5 | the world half | done | |
| 0 | the spike (2026-12-01) | "The render half's direction" | `gpu_far_field`, `gpu_bake`; runs under the lock |
| 11a to 11d | Phase 11: the stillness split, then its levers, both arms | done | |
| 12 | Phase 12: the canyon, the live arm switch, the reach on screen | done | |
| 13 | Phase 13: the owner's arm window (human) | done: raster | |
| 11e | Phase 11: the far faces' light history at rest, a reading then one of two arms | its bars | `gpu_far_field`; readings under the lock |
| 14 | Phase 14: the march, the `plane` filter and the fade's hook deleted | its bars | `gpu_far_field`, `gpu_bake`, `gpu_color_golden` |
| 14b | the far field's generation as a start-up stage | its bars | quick |
| 4a | Phase 1's bars on brief 0's skeleton, then Phase 4's mirror: three scrolling windows, the sync order, meshes from the workers, `clip_switch` live | Phase 1's bars 1, 2, 3, 6 and 7; Phase 4's 2, 6 and 7 | `gpu_far_field`, `gpu_bake`, `gpu_mirror_tiers` |
| 4b | Phase 4's draw: the ring rule, the bounds, the far limit, the clip normals, the `levels` view; Phase 8's fly-through half: settings, flags, entries, banner words, HUD rows, `--settle-far`, the spawns | Phase 4's bars 1, 3, 4 and 5; Phase 8's 1 and 2 | `gpu_far_field`; quick |
| 6 | Phase 6 | its bars | `gpu_far_field`, `gpu_mirror_tiers` |
| 7a to 7e | Phase 7: the footprint reading, the far sun term per cell and its filtered read (built), then 7d (reverted), then 7e: window 0033h's two readings and the prefiltered store in three steps; **before every brief below** | 7e's 1 to 6 | quick; `gpu_far_field`; readings under the lock |
| 8 | Phase 8 bar 3: one batch of readings at the tip, both adapters | readings | runs under the lock |
| 9, 10 | as written | | |

The briefs run in the table's order, but 4a and 4b follow 7e. **No Phase 7 brief follows 7d** (answer 16) but 7e,
for the two faults of window 0033h (answer 17) and the store that answers them (answer 18). Briefs 4a to 8 are
built for the raster only ("Briefs 1b to 8 on the raster").

**Goldens.** Every golden this plan adds is blessed on lavapipe at 320 x 180 under the harness's floor: at most 0.1 % of
pixels differ by more than 2/255. Every existing golden holds that floor with the far field off, and each render brief's
run asserts it; a re-bless of an existing golden is a deviation to disclose. This plan's goldens live in its own
`apps/flythrough/tests/gpu_far_field.rs`, never in `gpu_golden.rs`.

**Tests and tiers.** A render brief runs `test-changed.mjs --profile gpu --binaries <names>` with the `gpu_*` binaries
it names, under the perf lock; the whole gpu tier and the gate are the tip's. **Every test time below is an estimate,
nothing was run.** A GPU test over 10 s on lavapipe is `#[ignore = "soak"]` and never a brief's only gate: the brief
keeps a smaller gated variant. No test waits by a clock: the tests use `wait_idle`. A number a done-when only records is
printed by the test that asserts beside it, or lives in a named `reading::<name>`. A batch of runs is projected from its
first arm and stops for the architect past 20 minutes under the lock (owner, 2026-11-25).

**Slots, bits and caps** (the binding, the table bit and the `info.w` bits read on 2026-11-26, for briefs 1b to 6): the
log, "Moved from the plan, 2026-12-06". A brief takes the next free binding, bit or word; the tree wins.

### Phase 1: Walking skeleton: a box at 150 m (brief 0 built it; its bars are brief 4a's)
- **Owner skill:** dev
- **What:** brief 0's static skeleton stands: the mesher, the pool, the far pass, the level in the hit bits,
  `reads_store` false at a clip hit. Brief 4a's first commit holds the bars below as tests on the raster record,
  before anything scrolls; no clip record or slot is built for them.
- **Files touched:** `apps/flythrough/tests/{gpu_far_field,gpu_bake}.rs`, `tests/golden/far_skeleton.png` (new).
  Tests 1 to 3 are in the tree by name (brief 0): `dev` reads each against its bar and writes what is missing.
- **Done when:**
  1. `a_box_at_150_m_is_hit_with_the_far_field_on` (`gpu_far_field.rs`, about 10 s): with the near store generated over
     chunks [-4, 4) x [-4, 4) x [-1, 1), level 1 over clip chunks [-4, 16) x [-8, 8) x [-2, 2), `r_full` 4 (so s_1 = 2 x
     64 = 128 voxels, w_1 = 64, the hard switch at 96) and a box at x in [1500, 1600), y in [-100, 100), z in [0, 200)
     voxels (`PlaneBoxSource`: voxels with `z < 0` material 3, plus boxes), a camera at (0.5, 0.5, 20.5) looking +x: the
     hit buffer's ground pixels with t < 96 carry level 0 and those with t >= 96 level 1, every ground hit at z = 0
     within 1e-3 voxels with normal +z; the pixel whose ray passes nearest (1500, 0.5, 20.5) hits x = 1500 within 1e-3
     voxels with normal -x and level 1; with no clip levels the same pixel misses and no ground hit lies beyond the near
     extent. `far_skeleton.png` is blessed on lavapipe.
  2. `a_clip_hit_reads_no_store_and_is_not_missing` (`gpu_far_field.rs`, about 10 s): in the same scene with the store
     on, the frame's store counters read `missing == 0`, and every level-1 pixel's emissive term is exactly 0.
  3. `a_baked_face_is_the_same_with_the_far_field_on_and_off` (`gpu_bake.rs`, about 15 s): one chunk with an emitter
     baked twice, with level 1 resident and the camera at two poses 40 chunks apart, and with no clip levels: the three
     stores are byte-equal. `gpu_bake.rs`'s two `assert_eq!(stats.missing, 0)` sites and Plan 0032's baked-face test
     pass unchanged.
  6. (4 and 5 are the world half's, done.) Every existing golden holds its floor.
  7. **The `Shadow` bar:** the bake queue's job count and `Shadow`'s bytes are the same with the far field on and off
     (lockstep, stepped by count). A clip chunk never takes a job or a record; the rule-by-record (ADR-0080, ADR-0085)
     reads the near map's tiles only.

### Phase 4: Three levels in the mirror, scrolling, the ring and the clip normals (briefs 4a, 4b)
- **Owner skill:** dev
- **What:** the level windows scroll with the camera (brief 4a, after Phase 1's bars) and the draw gets its ring
  rule, bounds, far limit and normals, with the fly-through's switches of Phase 8 (brief 4b).
- **Brief 4a:** the vertex pool's bins under ADR-0013's reservation and three wrapped level windows whose entries
  name a clip chunk's quad range, moved when the focus's level-`k` chunk changes (entries leaving freed, entering
  written absent); sync ordered near first, then ring, then fallback clip chunks, under the existing partial-sync and
  deferral rules. A `Cells` clip chunk is meshed on the worker that generated it, beside its slot image (Plan 0107's
  `SlotImage`, `StreamEvents::prepared`), and re-meshed at an overlay patch; if the tree still packs inline, brief 8
  reads the cost. `clip_switch` is written at every sync from the live `r_full` and `r_clip`.
- **Brief 4b:** the ring rule per clip chunk (a level's chunk is drawn where the finer level's ball does not
  guarantee it: the same `s_k`, by chunk; the ring's hard edge stands where the bars say band); the per-level bound
  of non-empty clip chunks and frustum culling per clip chunk; the far limit at `(r_clip - 2) x 64 x 8` voxels as the
  far clip plane; the clip normal as brief 11b built it, its mode a setting; a `levels` view that tints hits by level,
  from the record. Then Phase 8's fly-through half. **Not built** (answer 16): the strip re-read (MSAA 4x on the
  prepass, a per-chunk fade against the hard edge): the backlog's "The far field's cut readings".
- **Files touched:** `crates/svet-render/src/gpu_world/{mod,window,slot,alloc}.rs`, `frame/far_field.rs`,
  `shaders/far_raster.wgsl`, `crates/svet-render/tests/gpu_mirror_tiers.rs`, `apps/flythrough/tests/gpu_far_field.rs`,
  `tests/golden/{far_field.png, far_levels.png}`; Phase 8's files (brief 4b). The tree wins.
- **Done when:**
  1. `three_levels_switch_by_distance` (`gpu_far_field.rs`, about 15 s): with the plane source streamed at `r_full` 4,
     `r_clip` 6, levels 1 to 3 (so s_1 = 128, s_2 = 4 x 128 = 512, s_3 = 4 x 256 = 1024 voxels, far limit 4 x 512 =
     2048), every below-horizon pixel's hit lies at z = 0 within 1e-3 voxels with normal +z, band on and off, and its
     level is 0 for t < 64, 1 for 128 <= t < 384, 2 for 512 <= t < 768 and 3 for t >= 1024 (with the band on, either
     neighbour inside [s_k - w_k, s_k)); no pixel hits beyond t = 2048.
  2. `the_level_tables_follow_the_focus` (`gpu_mirror_tiers.rs`, about 10 s): after the focus moves 20 level-1 chunks in
     +x and the mirror syncs, the assertions of 1 hold from the new pose and a level table entry's readback matches
     `World::clip` for every resident clip chunk.
  3. `the_first_switch_follows_the_live_r_full` (`gpu_far_field.rs`, about 10 s): in the scene of 1, after `set_radii(3,
     3)` and a sync, `clip_switch`'s first distance reads (3 - 2) x 64 = 64 voxels, ground pixels with t >= 64 carry
     level 1 (band off: from 32), and no pixel's level is 0 beyond 64; back at `set_radii(4, 4)` the assertions of 1
     hold again.
  4. `clip_normals_gradient_beats_face_on_a_slope` (`gpu_far_field.rs`, about 10 s): on the plane `z < x / 4` every clip
     hit lies within one cell of its level of the analytic surface, and the gradient mode's mean angular error against
     the analytic normal (14.04 degrees from +z) is below the face mode's; the test prints both.
  5. `far_field.png` (the outdoor source from the `outside` spawn looking at the horizon, `r_full` 4, `r_clip` 6, band
     off; about 20 s) and `far_levels.png` (the same in the `levels` view) are blessed on lavapipe.
     `far_field_default.png`, the same view at `r_full` 16 and `r_clip` 22, is born `#[ignore = "soak"]` (minutes, a
     guess).
  6. With no clip levels every existing golden holds its floor and Plan 0015's skip-equality test still holds.
  7. **The window's out-of-reach pose** (brief 4a; `live/verdicts/raster-out-of-reach-hud.png`): under `--source ruins`
     at seed 1, after a flight from the spawn to x -271.7, y 1412.4, z 1382.3 voxels (chunk -5, 22, 21; noon, `r_full`
     16) and `--settle-far`, the frame's far hits equal, on at least 99 % of the far pixels, those of a run whose levels
     are placed around that eye, and no pixel under the horizon is a miss in one and a hit in the other (the black voids
     of Phase 13). The banner's `static` and `out of reach` words are gone.

### Phase 6: The key light over the far field is the column map's horizon (brief 6, done)
- **Owner skill:** dev
- **Done 2026-12-08** (the log's "Brief 6 ... as built"; what stands, the log's "Moved from the plan, 2026-12-09
  (brief 7e)"): each clip level keeps column tiles as the near map does (a map cell is two level cells);
  `key_horizon.wgsl` walks them to 10 240 voxels. The bars are tests in `gpu_far_field.rs`; Phase 7 reuses bar 1's
  wall scene. Given up (owner, 2026-11-26): a far overhang or a canopy seen from below shadows as a column.

### Phase 7: The far sun term per cell, and the footprint switch (briefs 7a to 7g)
- **Owner skill:** dev
- **What:** wherever the column horizon answers the key light (every clip hit, and the window where a voxel is under
  6 pixels) a pixel reads the key from a store kept per world cell, refreshed only on a sun step or a terrain change
  (ADR-0112, answers 14, 15 and 18): prefiltered, read at the pixel's footprint (7e to 7g). Exploration.
- **7a, done** (the log's "Brief 7a"): the far shimmer in motion is the key's term, through its visibility and the
  normal's cosine each alone; far changed share, base / both held (`heldlit`): 15.15 / 1.65 % (run1, pan).
- **7b, built** (`79b5a29c` to `77d45df5`; what stands, the log's "Moved from the plan, 2026-12-09 (brief 7e)"): one
  `r32uint` texel per map cell of the near map and each level (visibility, lit depth, the tops' Sobel normal), written
  by `far_sun.wgsl`. `look.far_footprint` stays `off` and leaves in Phase 10 (answer 17); `look.far_sun_step` is kept.
- **7c, built** (`1a90be9a` to `311970a1`; the same log section): the rest writes 0 tiles; the read is `term_filtered`
  (bilinear over four map cells, each tap on the hit's branch). Far share 1.63 to 6.13 times `heldlit`'s moving, 52 at rest.
- **7d, built, missed and reverted** (`bc3aa9f8` to `b4619786`; the log's "Moved from the plan, 2026-12-09 (7d
  closed)"). R stands: with no jitter the far rest share is 0.002 %; the far normal carries most of the rest.
- **7e, built, missed** (`5d9853aa` to `bfd638fe`; as written, the log's "Moved from the plan, 2026-12-09 (brief
  7f)"). What stands: R1 (the dots are lit lips; `heldlit` itself reads 30 at rest and 62 on the glide), R2 (the far
  key's visibility carries the near against the far), the store's bake, `lit_read` at every site, bars 3 and 5.
  Missed: dots 134 and 1035, bar 4 on every band, bar 6 on every cell; the hit pass 1.57 times 7c's.
- **7f, built, missed** (`1eba4c11`, `1e834b6a`; as written, the log's "Moved from the plan, 2026-12-09 (brief
  7g)"). What stands: R (at rest the upsample and the filter carry 77 % of the far's changes over `heldlit`, the read
  23 %; in motion full resolution and no filter raise every share), the bake's fallback (a wall class with no
  surface cell takes the up mean), one read a far pixel (the lit value in the record's bits 9..15,
  `Params::far_key`), bars 3 and 5. Missed: dots 189 and 845 against `heldlit`'s 32 and 65, bar 4 pooled on
  materials 11 and 16, bar 6 at rest and on the pan, the hit pass 1.26 times 7c's.
- **7g, the lighting grid's filters trust the prefiltered read** (the log's "Brief 7g re-read", with `file:line`;
  causes read in the code, inferences until R and (ii) read them), on 7f's tip:
  - **R, no code** (`flythrough-7foldw` and `flythrough-7f`, RTX, one batch): the dots at rest and on the glide and
    bar 6's three cells, each as built and under `held` (the far normal up after the read, the lit value the
    store's, so the filters' normal weights are 1), `heldlit` beside. One sentence: the share of the dots and of
    the far's changes the normal's use after the read carries. No expected figure; (ii) is built whatever it reads.
  - **(i) The weights go back.** `sun_term.wgsl`'s `lit_layer` weighs as `bfd638fe`'s (a class by its whole area,
    the own mix by `face / fp`); the bake's fallback and (ii)'s skip of the classes facing away stay: the arm read
    as `flythrough-7foldw` (dots 135 and 773 against 7f's 189 and 845; both of 7f's failing tests pass on it).
  - **(ii) dropped (answer 21)**: Plan 0136 takes the filters; the text is in the log's "Moved from the plan, 2026-12-09 (7g ii)".
  - **(iii) The hit pass under its bar.** Re-read after (i). Over 1.2: two reading builds (the far record's read
    skipped, the window's two reads skipped; not committed) split the pass, and the cut goes to the larger.
  - **The window.** `live/session0033j.sh` on 7g's last binary, rehearsed only when bars 2 and 6 pass (answers 19, 20).
  - **Removes:** `store_weight` and (i)'s own mix; `sun::the_store_read_far_from_a_wall_is_the_open_slopes` with
    its rig (no arm breaks it); the normal's power between far records in both filters. No knob, flag or setting.
  - **Not here:** the far key at the display's resolution (7f's (iii): R's moving cells rose under full resolution,
    and it ends rule D's mean of the far key; it goes with the whole frame's in the backlog's "Prefiltering beyond
    the far field"); the upsample and the filter at near records, the middle band's flicker included (the same
    entry); a bake change; the horizon's visibility against the near's ray (R2's carrier of bar 4); a looser bar.
- **Files touched (7g):** `shaders/sun_term.wgsl`, `composite.wgsl`, `atrous.wgsl`, `hit.wgsl` and `far_field.wgsl`
  ((iii) only); `apps/flythrough/tests/gpu_far_field.rs` and `gpu_far_field/sun.rs`.
- **Done when (7g):**
  1. R's table and sentence are in the log before (i)'s commit.
  2. **(i), exact, lavapipe, `gpu_far_field`:** `a_far_rest_is_still_under_the_jitter_small`,
     `no_sun_leaks_into_cast_shadow_at_the_seam_small` and bars 3 and 5 pass with no assert or rig changed; a
     moved hash is named and re-blessed.
  3. **(ii)**: dropped (answer 21), its done-when moved with it.
  4. **(iii), noisy, a ratio in one batch** (RTX, run1 High at rest, `--profiler-dump`, interleaved with 7c's and
     7f's binaries twice): `hit` at most 1.2 times 7c's; `atrous` and `composite` at most 1.05 times 7f's (a
     guess). A miss: the split, the cost in ms beside `nfr.md` section 2 (High has no gate; Floor is brief 8's), one stop.
  5. **Bars 2 and 6 under answer 19** (RTX, after (ii)): dots at most `heldlit`'s own count at rest and on the
     glide; bar 6's three cells at most 1.25 times the same run's near share; bar 4 pooled a material is logged,
     not a gate (answer 20). A miss:
     the tables, one stop for the architect. All pass: window 0033j rehearsed, not opened.
- **The bar Phase 10 writes** (noisy: a ratio in one batch): on run1's pan and run2r's walk the far changed share
  is at most 1.25 times the same run's near changed share (answer 19), with 7e's bar 2 under answer 19 and bar 4 a logged reading (answer 20). Bars 1
  and 2 of Phase 11 stand.
- **Not here:** a history of the far key or normal in motion (rule C); the far raster without jitter; a looser
  motion bar; the radii by footprint and a fourth level (brief 8b); a range past 1 km (backlog).

### Phase 8: The fly-through's switches and HUD rows (in brief 4b), one batch of readings (brief 8)
- **Owner skill:** dev
- **What:** the far field's settings, flags, menu entries, banner words and HUD rows, built in brief 4b and cut to
  what Phase 9 flies; brief 8 after the window (orchestrator, 2026-12-09), one batch at the tip on both adapters, aerial perspective on at its defaults.
- **Settings** (ADR-0055): `BuildSettings` gains `far_field: FarFieldSettings { levels: u8, r_clip: i32, hysteresis:
  i32, rule: MipRule }` (every field `Rebuild`) and `RenderSettings` gains `far_field.band: bool` and
  `far_field.normals: ClipNormals` (`Settle`), each a `FIELDS` row with a `with_test_value` arm and a `PROFILE_PICKS`
  row (Floor 3 levels at `r_clip` 22, about 1 km; Portable 2 levels, ending at 512 m; Performance, High and Rich as
  Floor). A `Frame::set_*` this plan adds is in `SETTERS` or `NOT_SETTINGS`.
- **Flags:** `--far-field off|on` (the outdoor default on), `--far-radius R`, `--far-rule level|volume` (default
  `level`; a start-up flag: changing it regenerates every clip chunk and the overlay), `--settle-far`, `--spawn vista`
  and the two far-tree spawns. "clip" in a flag or a HUD word is a recording or animation clip; the words say `far
  field`, `far levels`, `far rule`.
- **Menu entries, not keys** (ADR-0061): the far-field cycle (`on`, `levels` view, `off`) and the clip-normals switch
  are `Press::Menu` toggles (group `Look`) whose `get` is the banner's word (`far field on, 3 levels to 1024 m, normals
  gradient, rule level`); `--keys` lists them. `r_lod` is kept equal to `r_full` in every `set_radii` call while the far
  field is on, the pressure rule's included. Under the field look the far field is off and the banner says so.
- **HUD and spawns:** rows for clip chunks resident per level against their ball, clip bytes live and the overlay.
  `--spawn vista` stands over `FOREST`, 30 m above the ground (canopy tops reach at most 11.8 m), facing +y with
  pitch 0; it has 122 m of trees ahead, and the log says where the bare hills begin; the two far-tree poses are
  spawns beside it. With `--settle-far` a headless run starts counting `--frames` when every clip level reports its
  ball resident, and labels itself unsettled by state: the streamer idle with a level short of its ball. The outdoor
  autopilot flies at 10 m/s with the far field on and off.
- **Files touched:** `apps/flythrough/src/cli/outdoor.rs` (the flags), `cli/tests/outdoor.rs`, `toggles/`,
  `hud/modes.rs` (the words), `hud/stats.rs` `memory_rows` (fed by `run/hud_feed.rs`), `run/frame.rs` (the
  residency's `r_lod`), `streaming.rs`, the settings' rows and the fly-through's `render_settings()`,
  `docs/flythrough.md`. The tree wins.
- **Done when:**
  1. `the_far_field_banner_names_each_mode` (a unit test beside the fly-through's other banner tests, CPU, under 1 s):
     three activations of the far-field entry find the banner naming `far field levels`, `far field off`, `far field on`
     in turn, shown from each activation; the clip-normals entry flips `normals gradient` to `normals face`; a parse of
     `--far-rule volume` names `rule volume` and the default `rule level`; with the field look selected the line reads
     `far field off (field look)`. Plan 0080's `every_toggle_and_action_is_an_entry` and
     `the_source_reads_no_key_the_tables_miss` and `every_setter_is_a_setting_or_an_input` pass.
  2. `the_pressure_rule_keeps_the_ring_empty` (the same module, CPU, about 2 s): with the far field on, a forced
     pressure step that lowers `r_full` by one calls `set_radii` with `r_lod` equal to the new `r_full`, and the
     streamer loads no `LodOnly` chunk before or after.
  3. **Brief 8, the readings** (one batch under the exclusive lock, the RTX 3080 Laptop and the RADV RENOIR, each
     labelled; projected from its first arm; as written in the log's "Moved from the plan, 2026-12-05", bars 3 and
     4, less the fallback pixels). The open autopilot run under `--settle-far`: residency per level equal to its
     ball, live bytes under 0.5 GB, the near latency p95 under 500 ms, each ring's under one of its own steps,
     generation per worker, the streaming timers and the time to first frame beside the far field off. The horizon
     view's hit and light passes at 45 and 10 degrees, the hit pass as a ratio to the control of its batch (brief 0
     read the 3.0 ms line missed with no far field). The frame per profile. These feed the `nfr` rows.
  4. **Cut (answer 16), each to its home:** the per-level exit line with its fallback mark, and the forest's low-sun
     tables with the far-tree shadow ratios (bars 5 and 6; the owner judges the far forest by eye in Phase 9, answer
     7): the backlog's "The far field's cut readings". The longer reach and Rich's fourth level: the backlog's "A
     range past 1 km".

### Phase 9: The owner's windowed outdoor flight
- **Owner skill:** human
- **What:** the outdoor fly-through on Linux at 2560 x 1440 under the defaults, aerial perspective on, banner and HUD
  visible, with Phase 7's tables at hand; the term is judged at High (its switch is out: answer 17), with the day
  running (`--day-cycle`); `far sun step` is no step of it. No camera is held and no `--pre-roll-drain` is
  passed.
- **The flight, one window:** he looks at the horizon at each switch distance in the `levels` view and shaded; flies
  slow and 30 m/s passes along the terrain watching for seams, popping, the ring's edge and shimmer, at rest and in
  motion (brief 7d's stillness verdict is taken here); compares clip normals `gradient` against `face` and the seam
  where the near far normal meets them. From `--spawn vista --trees forest` and the far-tree poses he runs the day
  from 16:00 through sunset and holds `--sun 10,270`, shaded and in the `levels` view. He looks once at each recorded
  limit of the world half (a dig into a cavern, the roof slot, a dig under a tree) from beyond `s_1`, and at the sky
  term on the horizon at sunset. If Plan 0114's Phases 1 to 3 have merged, the canyon is a second scene.
- **The arms no default uses, his to drop from the flight** (answer 16): `--far-rule volume` against `level`;
  `--leaf-fill` 64 against 128; `r_full` 24 against 16 (level 1 then starts at 134 to 141 m) and `r_full` 10 (level 1
  from 45 to 51 m with solid canopies: do trees stop wobbling where they turn coarse; the backlog's "distant trees"
  entry is updated at the close). An arm he drops keeps today's default and the close lists it as expiring.
- **Files touched:** this plan's log.
- **Done when:** the owner has recorded in the readings log (with the `== owner note` lines read) a verdict on the
  seams, popping and stillness of the far field, the default clip normal mode, whether distant forest shadows read
  at each level band, whether far canopies look too dense or too sparse, whether trunks missing under far crowns
  are visible and the limits above; and, for each arm he flew, whether the outdoor `r_full` default stays 16 and the
  default clip rule (`level` or `volume`), which `dev` then sets as the `--far-rule` default and records; ADR-0028's
  Outcome records it at the close.

### Phase 10: The picks as tests
- **Owner skill:** dev
- **What:** the image tests, goldens and bars Phases 1 to 8 name (Phase 7's motion bar among them), written now with
  the values the Phase 9 window settled, the readings they replace cited from the log; brief 7b's switch row
  leaves (answer 17); the cost per profile table (Portable, Floor, Rich) for `docs/nfr/02-frame-budget.md`.
- **The rest cell** (answer 16; noisy, a ratio in one batch, as brief 7d's bar 3): run1 High at rest, the far
  changed share is at most 1.25 times the same run's near share (answer 19), beside the two motion cells. A row of brief 8 is
  read again where the window moved the default it rests on.
- **Files touched:** the `gpu_*` test files and `golden/` images Phases 1 to 8 name, `docs/plans/logs/0033.md`.
- **Done when:** every image test Phases 1 to 8 name exists, asserts the picked value or the bar the plan states (a bar
  the window moved says so in the log, with the owner's words), and passes in the gpu tier under the lock; each one over
  10 s on lavapipe is `#[ignore = "soak"]` and passes once by name. A test for a mechanism the window dropped is not
  written, and the log names it.

## The render half's direction (architect, 2026-12-01, the owner's go; the pick, 2026-12-06)

Where this section and Phases 1 to 10 disagree, this wins (as written: the log's "Moved from the plan, 2026-12-08
(answer 15)"). Brief 0 read the marched clipmap (ADR-0028) against the levels rasterised into a depth prepass
(ADR-0095); the owner picked the raster in Phase 13. What holds under it: the world's far field does not change with
the draw, and a far tree beyond `s_1` is its envelope's cells; every pass after the hit pass reads the hit record and
nothing else of the far field; `svet-world` does not change, and a mesh is a pure function of one clip chunk's cells
(a CPU test pins its hash); brief 0's skeleton is static, generated around the spawn, behind `--far-draw`.

### Phase 11: The far field is still (briefs 11a to 11j)
- **Owner skill:** dev
- **What:** the far pixels' still change split into its sources and fixed (11a to 11e), the seam at the full radius
  dissolved (11f, 11g), the wash after a pass ended (11h) and the seam's hand-over in motion (11i); then 11j, the rest.
- **Reading rules, for every comparison from here on:** a far region is taken by distance (`switch_t`), one mask for
  every run; it judges only above 1000 pixels a frame; one cell is run three times and that spread is the margin; a time
  is a ratio to the control of its batch. Runs are on the RTX 3080 Laptop at `--profile high` (the window's machine and
  profile), from `vista` and the forest pose at noon and `--sun 10,270`; the RENOIR at Portable is recorded.
- **Briefs 11a to 11d, done** (tables and text in the log). `--far-read` sits behind the `far-read` feature. The
  jitter carries the share. The clip normal is the 3x3x3 occupancy gradient of the hit's level (RTX vista noon 28.1 to
  19.3 %). 11c: the speckle's amplitude fades by the pixels a voxel spans (`color.wgsl`), kept. 11d's `plane`: deleted.
- **Briefs 11e, 11f and 11g, done** (each as written is the log's "Moved from the plan, 2026-12-07"; the tables are in
  the log). What stands:
  - **11e:** `light history far` (`Lighting::light_history_far`: a lighting pixel at far weight 1 keeps its history),
    on in every profile, with arm A, the owner's pick by eye in window 0033b: in `atrous.wgsl` such a pixel takes the
    7 x 7 spatial variance at every age. Plan 0133's Phase 6 lists the far history to go; it stays, and ADR-0109 takes
    the exception (answer 12's open question).
  - **11f:** the seam is the sphere `|p - eye| = s` (`switch_t.x`, 864 voxels at `r_full` 16). 11f-2: back faces
    culled and level 1 drawn from before `s`, so no hole. 11f-3: (1) a cell turns to its far record by its own hash
    over `[s - BAND, s)`; (2) a far record inside `s` reads the store (`reads_store` by distance), casts no ray and
    keeps no history; (3) over `[s, s + RAMP)` the light mixes from the store's to the far estimate's by distance
    (`light_ramp_far`, `ramp_store_light`). `BAND` and `RAMP` are 128 voxels (`Params::far_seam`).
  - **11g:** the bake and the frame draw one sky ray (`sky_ray`, `light.wgsl`), about the gradient normal, lifted.
- **Brief 11h, done (`a5f32e36`).** A far record that reads no store holds no accumulated light (rig `far_pass`).
- **Brief 11i, done to rule C (`c60f0af4` to `949144c1`; as written in the log's "Moved from the plan, 2026-12-07
  (brief 11j)" and "2026-12-08 (the sun term)").** Rule A: over the ramp the store's share is the far record's stored
  part, whole each frame. Rule B: a key slot whose taps are of two sources holds no history. Bars 13 and 14 pass gated.
- **Brief 11j, done (`26b69e74` to 11j-3; as written in the log's "Moved from the plan, 2026-12-08 (the footprint
  amendment)" and "(the sun term)").** Rule D: `Params` carries `still`, and in `temporal.wgsl` the far-only direct
  blend's weight is `max(a, 1 / (still + 1))`; in motion a far pixel has no mean. Window 0033g: the rest settles
  "almost instant, but shimmers hard on move": Phase 7.
- **Done when** (bars 1 to 18 as written are in the log, each met or ruled there. Bars 1, bit-equal far hits at a
  still camera, and 2, the stillness line, stand for Phases 7, 10 and 14: a far region's still changed share is at most
  the larger of twice level 0's in the run and level 0's at the low sun). Brief 11j's bars 19 to 22: met, in the log.

### Phases 12 and 14, brief 14b (done; each as written is the log's "Moved from the plan, 2026-12-08")
- **Owner skill:** dev
- **What stands** (as written: the log's "Moved from the plan, 2026-12-08 (answer 15)"): the ruins source's levels
  over the canyon, the menu's `far field` entry, the static placement's radii 28, 24, 22 at High (brief 4a removes it
  with the banner's reach words); the march and `FarFilter` are gone, the clip records, slots and tables stay for
  the clip normal; `--far-read` stays behind its feature; `Stage::Far` counts the clip chunks generated and meshed.

### Phase 13: The owner picked the arm in a window (done, 2026-12-06)
- **Owner skill:** human
- **What stands** (answer 12; his words in the log's "Phase 13: the owner's window"): the raster in every profile.

### Briefs 1b to 8 on the raster

| brief | how it reads |
|---|---|
| 4a, 4b | Phases 1 and 4 are written for the raster: the vertex pool in place of the clip records and slots, the ring's edge in place of the band; bar 7 is 4a's |
| 7a to 7e | Phase 7 is written for the raster; its old strip re-read (the ring's hard edge against a per-chunk fade, MSAA 4x on the prepass against none) is cut to the backlog (answer 16) |
| 8, 9, 10 | as written; a `--view steps` run reads the near march alone |

The Budgets table's "§2 Primary rays" row reads the hit pass as brief 0 defines it (raster plus march), and "§3 World in
VRAM, live" reads the vertex pool. ADR-0095 is accepted at the close and ADR-0028's render clauses are superseded by it.

## Data shapes

- **Hit flags:** two bits hold the hit's level (0 near, 1 to 3 clip), read by `reads_store` and by the `levels` view.

## What Plans 0034 to 0037 may rely on

- A primary hit beyond the near sphere is an ordinary hit record: `t` up to the far limit (10 240 voxels at the
  defaults), a normal, a material, and its level (0 to 3) in the hit flags. A primary miss means nothing within the far
  limit.
- A clip hit reads no baked store and carries emissive 0; its sky term is `E_sky(n)` unoccluded; it takes the direct
  terms as any hit does.
- The key light is occluded by far-field geometry through the column horizon over the levels, before any history. A
  pixel reads the horizon from a term stored per map cell (ADR-0112), not at the hit. No lighting ray walks the far field.
- No secondary ray has a far field, in any profile (answer 12 withdraws answer 8's Rich clause): a far ridge in a
  reflection reads as sky, and Plan 0034's `Trace` sets no far-field variable. The bake never had one.
- The translucent walk, the glass reflection, the probe rays and the field look have no far field.
- Phases 7 to 9 run with Plan 0035's aerial perspective on at its defaults; the fly-through's flags and the `levels`
  view are Phase 8's.

## Budgets

Every projection is a guess until its reading. §2's Upscale line and §7's time to first frame are already over and are
read as a delta. The "before" of every row is read at the render half's base, on both adapters, under the perf lock, the
generation rate per worker included (section 5's 6.95e7 voxels a second predates the bake thread and the workers' slot
images).

| `nfr.md` figure | line | projection or reading | how the close measures it |
|---|---|---|---|
| §3 World in VRAM, live | 3 GB; this plan's bar 0.5 GB | census: 0.135 GB hills, 0.156 to 0.161 GB forest for three levels with records (26 MB reserved) and tables (1.2 MB); plus 27 MB of level column maps and 162.5 MB of the prefiltered store (16 B a map cell: 108 576 768 B for the levels, 42 614 784 B near at a window of side 51, 11 310 080 B of mips; arithmetic, where 7b's term held 37.8 MB); a forest over every surface clip chunk would add about 0.13 GB (arithmetic) | the outdoor autopilot's live bytes, both adapters (brief 8) |
| §3 World in RAM | 4 GB | census: 0.157 to 0.176 GB; overlay bounded by edited chunks | `StreamStats`; `VmHWM` in the flight |
| §5 Generation throughput | near face 3.3e8 voxels/s at 10 m/s | hills: 0.28 to 0.51 of a worker for the three faces (loaded); the forest under the sampled arm: brief 2c's readings in the log | brief 8: cells/s/worker and busy share, quiet |
| §5 Residency latency | 500 ms p95 near | unchanged near; ring p95 under 1.28, 2.56, 5.12 s by level (bars) | brief 8's autopilot, far field on |
| §2 Primary rays | 3.0 ms | outdoor horizon view, far field on: under 3.0 ms on the NVIDIA card (bar, a guess; +0.3 to 1.0 ms over off); iGPU recorded | brief 0, then brief 8: timestamps, median of the last 30 of 300 frames, quiet box, both adapters |
| §2 Lighting | 4.0 ms at Floor | a horizon pixel: up to 8 loads of the store and 8 of the tops, no walk; the store's pass at most 131 072 walks a frame while tiles are stale, none at rest (arithmetic); no projection in ms | brief 8, at 45 and 10 degrees, both adapters |
| §2 Streaming line (render thread) | 1.0 ms (a recorded miss) | clip syncs add uploads of surface clip chunks and table entries; no projection | brief 8's timers, beside off |
| §2 Frame per profile | Portable 33.3 ms at 720p; Rich 16.6 ms on the RTX 3080 Laptop | Portable: two levels to 512 m; every other profile: three to 1 km | brief 8, both adapters; Phase 10's table |
| §7 Time to first frame | 3 s (proposal; already missed) | clip generation starts under the light pre-roll; the delta is read | brief 8, far field on against off |
| §7 Gate wall time | 12 min (proposal) | this plan's gated tests add about 3 minutes on lavapipe by the estimates above | `node scripts/test-times.mjs` on the tip's gate log |

The RTX forest's frame is 8.3 ms wall while the view bakes and the RENOIR's 24 ms of its 33.3 at Portable, so the slow
adapter fits only at the low end: Portable's two levels are the lever.

**The raster's VRAM is the far field's whole budget once the march is gone** (Phase 12, RTX at High, radii 28, 24, 22):
229.1 MiB on the canyon and 137.8 MiB on `vista`, against 603.7 and 357.3 with both arms. The 374.5 MiB the march held
on the canyon is what a longer reach may spend (the owner, Phase 13); the backlog's "A range past 1 km" costs it.

## Risks & open questions

- **Sub-pixel cells under the default frame** are the plan's main risk against the owner's priority: a clip cell is 1.6
  px at best and half a pixel at each level's end, and the band changes a pixel's level frame to frame by design.
  Brief 0 read it (13 to 24 % of far pixels change a frame under either arm); Phase 11 fixed the rest, Phase 7 is the
  answer in motion: the switch by footprint and a normal filtered to the lighting pixel.
- **The seam of two normals** (the 27-count gradient of voxels near, the clip normal far). Phase 9 judges it, and the
  `face` clip normal is the lever.
- **The far light history against Plan 0133.** Brief 11e builds on `light_history_far`, which Plan 0133's Phase 6 lists
  to go; answer 12 holds the open question. If 11e stops, the shimmer at High has no fix inside the frame budget.
- **The source's coarse path is the consumer's work.** The world half's property tests are the template a consumer
  copies; `Unsupported` is always safe (no far field).
- **Precision:** at 1 km a position is 10 240 voxels from the camera; `f32` keeps about 1e-3 voxel there, within the
  walk's plane-order tolerance.

## What this plan does NOT do

- **Sky, sun, moon and time of day** (Plan 0032): this plan adds no light term.
- **Baked or emissive light at a clip hit**, a clip cell in the baked store, or a far field for the bake's rays or any
  lighting ray.
- **A far field for the probe rays, the translucent walk, the glass reflection or the field look.** Translucent voxels
  beyond the near window are not drawn as glass.
- **Water surfaces, reflection and refraction** (Plan 0034), **aerial perspective and volumetric clouds** (Plan 0035: it
  consumes the far-field hit distance this plan writes), **weather, wet surfaces and snow cover** (Plan 0036), including
  their far-terrain cases.
- **Antialiasing mechanisms** beyond Phase 11's: it builds the levers its split names for the far field; anything
  wider is its own plan.
- **Streaming, the band or the far key light under the march.** Only the raster gets briefs 1b to 8.
- **A stand-in for near trees** (the 15 to 60 m band), raster or cached.
- **Retiring ADR-0003's LOD-only ring**, or a coarse path for the cave source.
- **More than three levels, or a horizon beyond 1024 m.** The overlay uses the three `ChunkMips` levels; deeper
  levels need deeper mips. A fourth level and a longer reach are the backlog's "A range past 1 km" (answer 16); a
  fifth is Plan 0123's prerequisite plan, not this one.
- **CPU queries, raycasts or collision against clip levels**, and edits beyond `r_full`.

## What this removes

- **Phase 14, after the owner's window:** the march whole (about 400 code lines, 220 of them WGSL; 374.5 MiB on the
  canyon), `--far-draw` and `build.far_draw` cut to two values, `--far-read`'s `agree` and `split`; the `plane` filter
  whole (`look.far_filter`, its pass, entry and tests, about 250 lines); the speckle fade's hook; `far_light_wide` if
  11e's arm is a default. **Brief 11e:** the arm its reading does not pick and both reading bits, in its own commit.
- **Brief 11a:** `--far-read` left the default testbed for a cargo feature.
- **Brief 11h:** the fallback's held mean at far records and the ramp's scale of the emissive sample. **Brief 11i:** the
  direct part as a carrier of the ramp's store light and a far record's disc jitter; it adds the taps' source test.
  **Brief 11j:** nothing (it adds `still`); **brief 6** then removes the far key ray, its slot and rule D's clause 1.
- **Brief 4a:** brief 0's static placement (`upload_far`'s one-shot path, `generate_far`) and Phase 12's reach words,
  when the levels stream.
- **Phase 7's stop rule and first reading,** taken by Phase 11. **Brief 7b:** the walk at a hit
  (`far_key_visibility`, `key_horizon_at`'s), the clip normal's 26 lookups a far pixel with their read of the clip slots, and the two arms
  the stored term makes redundant before they are built (the column normal: the term's normal is that slope; the
  raster without jitter: the term does not follow the hit). **Phase 10:** `look.far_footprint` (unpicked: answer 17), with
  its entry, and the cap lowered by one; `look.far_sun_step` stays for a consumer's real-size sun (2026-12-09).
- **Brief 7e (answer 18):** the term's branch per pixel (up face, skin, wall), 7c's 4-cell filter of unit normals, the
  Sobel normal with its octahedral bits and the `r32uint` term textures; 7e's fix per fault, never built. No knob added.
- **The shortened path (answer 16), never built:** the exit line and its fallback mark, the strip re-read's arms,
  Rich's fourth-level setting, brief 8c's forest runs. **The close** lists each arm Phase 9 drops as expiring.
- **Knob growth (owner, 2026-12-08, answers 13 to 15):** brief 7b adds two render settings rows, `look.far_footprint`
  and the temporary `look.far_sun_step` (two `LookSettings` fields, two menu entries); the stored term has no setting,
  no flag, no `Lighting` or `AutoExposure` field. Answer 13 raised `render settings rows` 102 to 105 for three rows;
  7b's first commit lowers the cap to 104. About 550 lines added, a third WGSL, and about 150 removed (guesses),
  inside the over-cap state below.
- **Not removed:** ADR-0003's LOD-only ring, which still draws a source that answers `Unsupported`.

**The over-cap state ends at Phase 14.** Five budgets of `scripts/budgets.json` are over their caps since brief 0 (the
log's gates have the counts); brief 11e adds one flag and an estimated 60 lines (a guess). **The lane does not merge
into main before Phase 14**; the close proposes the raster's raise for what is still over.

## Owner answers and architect calls in force

1. **2026-10-22 (owner).** The scene includes Plan 0032's seeded forest; both readings of the half rule are built and
   judged on screen, the level-by-level rule the default until he picks.
2. **2026-11-03 (owner).** "the main thing that I care about for now is a stable image without any flicker or aliasing
   artiacts. we move towards this image by any means possible, considering performance of course. all other things
   doesnt really matter as of now, so just go with recommended". So the forest matrix is cut to 300 frames and the worst
   cases.
3. **2026-11-10 (owner).** Phases 1 to 8 are exploration (the header).
4. **2026-11-10 (architect calls, the owner away; each his to overturn).** The Decision's rules on the store, the bake,
   the probes, the clip normal and `clip_switch`; Phase 7 and its stop rule at twice level 0's changed share; Phase 3's
   settled runs at `r_clip` 6; `--settle-far`; the gated `far_field.png` at `r_full` 4 and `r_clip` 6, the
   default-radius golden a soak test; no key, bit or binding named.
5. **2026-11-17 (owner).** The sky term at a clip hit is `E_sky(n)` unoccluded with no ray (`far_field.sky_ray` off by
   default). The far canopy is its envelope as solid `leaf` at levels 2 and 3.
6. **2026-11-26 (owner: "All recommended on outdoor questions, start 0033 world briefs").** The key light over the far
   field is the column horizon, no ray. The envelope at level 1 too, the half rule kept as an arm. No raster or cached
   stand-in for near trees; the arm is Phase 9's flight at `r_full` 10. The world briefs start.
7. **2026-11-27 (owner).** The sampled envelope is the default far tree, the exact reduction an arm; he judges the far
   forest by eye at Phase 9. The notch under an edited chunk is a recorded limit, looked at once. The forest's box
   stays.
8. **2026-12-01 to 2026-12-05 (owner; answers 8 to 10 as written are in the log).** The go for the render half with
   brief 0, both arms; one rewrite of this plan after the pick; both arms to a window of their own (Phase 13), so only
   the picked arm gets briefs 1b to 8. MSAA 4x is read as an arm. Answer 8's Rich clause is withdrawn by answer 12.
11. **2026-12-06 (architect, on the recommendation; the owner may change each at Phase 13; reasons in the log).** (1)
    The speckle fades by its screen footprint, in this plan (11c); no colour mip; the goldens it moves are re-blessed.
    (2) High's lighting stays at half resolution: full is unmeasured in time and not needed for the line. (3) The
    filtered normal for window hits is brief 11d here, before Phase 12, as exploration. (4) Bar 2 is not re-stated.
12. **2026-12-06 (owner, the Phase 13 window; his words in the log).** The raster draws the far field in every profile
    and the march is deleted: answer 8's Rich clause is withdrawn ("yes" to the recommended option, confirmed again
    through the orchestrator). `far_filter plane` goes. The speckle fade stays and its hook goes. Full lighting at High
    is the fallback, not the pick. Far faces at rest should look like the moving picture: yes (brief 11e). He wants a
    reach past 100 m. **Open, on the architect's recommendation until he answers:** Plan 0133's Phase 6 waits for brief
    11e's reading and keeps the far band's history if 11e's arm meets its bars.
13. **2026-12-08 (owner, on the footprint study; as given in the log's "The footprint amendment").** Phase 7 is 7a,
    the reading, and 7b, before the window; temporary `Live` settings show their mode and leave in Phase 10 if unpicked
    (three approved; answer 14 leaves one); Floor's nearer levels are judged at Floor; level 3's tail stays to 1024 m
    under Plan 0035's haze; a range past 1 km is a backlog entry now and a plan after this one closes.
14. **2026-12-08 (owner, on brief 7a's verdict).** "shimmer is post effect of recalculation. but if we know that nothing
    is changed on this slopes - not sun angle, not shadows, why do we do that? we should have some form of shadow map
    already." And, confirming: "yes, I think storing and refreshing no sun/terrain change only is the way. we need
    proper tracing only in near region". So the far field's only key answer is a term stored per world cell, with no
    evaluation per pixel and frame at a far hit; the near window keeps its sources; the handoff is Phase 7's.
15. **2026-12-08 (owner, on answer 14's three questions).** "1 b 2 we need to try 3 a": the stored term extends into
    the near window now, wherever the horizon answers; both far steps (3 degrees and the sun's disc) are tried in the
    window; no before switch.
16. **2026-12-09 (owner, on the log's "Brief 7d re-read").** The shortened path: no Phase 7 brief after 7d; 1b
    folds into 4a and 8a into 4b; 8b and 8c are one batch; Phase 9 is one window, its unpicked arms his to drop;
    the rest cell joins Phase 10's bar at 1.25 times `heldlit` (Q2). No bar is loosened.
17. **2026-12-09 (owner, window 0033h on 7c's binary; the log's "Window 0033h").** Turning and the far shadows over
    the day are fine; a little shimmer flying and at rest (7d's). The footprint at 2 px is far worse, 1 px almost
    as `off`: `off` stays, both arms expire. Two faults (7e): white dots on the far slopes; near against far.
18. **2026-12-09 (owner, on the research he asked for).** "yes, prefiltered store is logical next step in my idea":
    the far key is a prefiltered store read at the pixel's footprint (ADR-0112 as revised), not a fix per fault.
19. **2026-12-09 (owner, after window 0033i on 7e; the log's "Brief 7f re-read").** The references change, each the
    recommended option: bar 6 is 1.25 times the near's own changed share in the same run and cell (`heldlit` a
    reading); bar 2's dots are at most `heldlit`'s own count in the same batch, not 0; bar 4 pools walls and skin a
    material. The window on a brief opens only when its bars pass. 0033i on 7e: image overall good, near against
    far almost no difference and no band, Floor not bad; dots on shadowed slopes, a little flicker mid-distance.
20. **2026-12-09 (owner, the recommended option).** Bar 4 (the near against the far, pooled a material) is a
    logged reading the owner judges in the window, not a gate; no visibility brief follows 7g for it.
21. **2026-12-09 (owner, the recommended option).** Full-resolution lighting with the filter cut is Plan 0136,
    stacked on this plan. Brief 7g keeps R, (i) and (iii) and drops (ii); bars 2 and 6 move to Plan 0136 (read
    and logged here, not gates); 7g opens no window. Phase 9's window judges the far look as built.

## Amendments

An amendment rewrites its phase in place and leaves a row here; `a7fba72b` holds each as appended.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-11-10 | architect, owner | all | The review pass against ADR-0046's store: the calls of answer 4; Phases 1 to 8 as exploration, image tests in Phase 10. |
| 2026-11-13 | architect | all | Paths re-read through Plan 0045's split of the mega-files. |
| 2026-11-17 | architect | Decision, 1, 2, 4, 6, 8 | Re-read after Plan 0032's close: absent is sky, `ClipFill`, the `--far-*` flags, settings and menu entries, the far-field uniform, the kind-dependent hit bits, the sky term at a clip hit, the canopy envelope. |
| 2026-11-26 | architect | 6, all | Re-read at `69d5ce97`: Phase 6 rewritten as the column horizon over the levels; no lighting ray takes the far field; `far_walk.wgsl`; the phases cut into briefs; lighting line 4.0 ms. |
| 2026-11-26 | architect | 2, 7, 8, 9 | Three rulings on the world half. Brief 2a's bar 1 restated (caverns exempt and sealed, the tunnel carved, exposure inside the chunk); the point sample and the top cell grass (briefs 2a', 2a''); the census of brief 2b (guesses replaced by readings, the sampled tree arm and the rock bound in brief 2c, the far-tree poses, `nfr` rows at the close). |
| 2026-11-27 | orchestrator | 5 | Brief 5 carries the sampled default (`FarTrees::Sampled`). |
| 2026-11-28 | architect | 7, 8, 9, 10 | The target look (ADR-0090): cost per profile, Rich's fourth level as a candidate, the canyon as a second scene, aerial perspective on. |
| 2026-12-01 | architect, owner | the render half | Brief 0, the spike of march against raster (ADR-0095); the briefs under each outcome. |
| 2026-12-03 | architect | all | Plan 0125's names (`LodSettings`, `GpuWorldConfig`, `MirrorWindow`). |
| 2026-12-04 | owner | brief 0 | Brief 0 beside Plan 0129; one rewrite after its pick. |
| 2026-12-04 | architect | all | The cut to the plan cap: errata folded, the world half's text to the readings log. |
| 2026-12-05 | architect | brief 0 | Brief 0 read; the pick rules set aside as noise-fired; A recommended, the owner's question in answer 10. |
| 2026-12-05 | owner, architect | 7, 11 to 14 (new) | The owner's answer 10: both arms to a window. Phase 11 makes the far field still under both, Phase 12 builds the window's needs, Phase 13 is the pick, Phase 14 deletes the lost arm; Phase 7's stop rule moves to 11; the options and brief 0's text to the log; `## What this removes`. |
| 2026-12-06 | architect | 11, 13, 14 | Brief 11b's stop ruled (answer 11): briefs 11c (the speckle's footprint fade) and 11d (a filtered normal under the band, two arms); bar 2 kept, bar 4 lets 11c's goldens move. Taken on the recommendation (orchestrator, owner's merge-on-recommended rule), owner may change at the Phase 13 window. |
| 2026-12-06 | owner, architect | 4, 8, 11, 13, 14, 14b (new) | Amended 2026-12-06 (owner window). Phase 13 done: the raster in every profile (answer 12). Brief 11e: the far light history at rest, a reading then one of two arms. Phase 14 deletes the march, the `plane` filter and the fade's hook, and ends the over-cap state. Brief 14b: the loader's far stage. Brief 4a's bar at the out-of-reach pose; 8b costs a longer reach; briefs 1b to 8 for the raster only. |
| 2026-12-06 | owner, orchestrator, architect | 11 (briefs 11f, 11g) | Seven rows, as written in the log's "The footprint amendment": window 0033b (arm A the owner's pick by eye; 11f new), the seam read and dissolved (11f-1 to 11f-3, the independent review), 11g's one sky ray, A-1 read as passed on the stairs and bar 5 a logged reading, both on the recommendation. |
| 2026-12-07 | architect | 11 (brief 11h, new), 13, 14, 14b | Owner window 0033d: shade the switch line passed over stays washed. Read in the code: a far record holds a store pixel's accumulated light as a fallback mean past `FALLBACK_CAP`; 11h writes none there, with an exact test of a pass in and back. Briefs 11e to 11g and Phases 13, 14 and 14b cut to what stands, their text to the log. |
| 2026-12-07 | architect | 11 (brief 11i, new; 11h cut to what stands) | Owner window 0033e: the wash is gone at rest, the seam shows in motion. Read in the code: the ramp's store light rides the direct part's mean and lags at a turned pixel; the key slot's tags blend across the seam and misread as sun in cast shadow. 11i: one carrier for the store's light, no history for a mixed slot, exact tests on 11h's pass rig. |
| 2026-12-07 | architect | 11 (brief 11i: rule C, new) | Bars 13 and 14 stopped on a third carrier: a far key mean that slid along the surface lags a shadow's edge by up to 256 frames. Rule C: a far record's key is the frame's centre ray with no mean, and the direct part keeps no history under the far light history. Rule A stands on its far-side counts; path 1's arm was aimed at the wrong side. |
| 2026-12-07 | architect | 11 (brief 11j, new; 11i cut to what stands), 6 | Owner window 0033f: the band is acceptable, the far rocks shimmer at rest, a far shadow changes shape with the distance. Rule D: the far key's mean and the far-only direct blend run while the view is still (`still` in `Params`), with an exact still test under the jitter. The shadow is two key sources across `s`: a reading, then brief 6 moves to follow 11j and ends the far key ray. |
| 2026-12-08 | architect, taken on the recommendation, orchestrator, 2026-12-08 | 6, 11 (11j-1, 11j-4 cut to what stands) | 11j-4 read: the horizon misses shadows the far ray sees, two thirds of them cast from past its 512 voxels inside the window. Brief 6 stands and starts; its march reads the near map past 512 and takes a span's tallest top at its cell's entry; bar 6 and a reading added, no bar loosened. |
| 2026-12-08 | owner, 2026-12-08; architect | 7 (briefs 7a, 7b), 9, 10, 11 to 14b cut to what stands | Answer 13 on the footprint study: Phase 7 is the footprint reading (7a), then three temporary `Live` arms (7b: the switch by footprint, the column normal, the far raster without jitter), after brief 6 and before the window; an exact switch table, a guessed 1.25 motion bar for Phase 10; the settings rows cap rises by three; the old strip re-read moves to brief 4b's end. |
| 2026-12-08 | owner direction and answer, 2026-12-08; architect | 7 (brief 7b), 6 cut to what stands | Answer 14 on 7a's verdict: a clip hit's key light is a term stored per map cell beside the level tiles (visibility, lit depth, normal; 4 B), refreshed on a sun step (`lighting.key_step`) or a tops write, mixed in by distance over the band. The column normal and the no-jitter arms are cut as redundant; the footprint switch stays; one settings row, the cap to 103; the motion bar's control is `heldlit`. |
| 2026-12-08 | answer 15, owner, 2026-12-08; architect | 7 (brief 7b) | The stored term extends into the near window wherever the column horizon answers (ADR-0112, proposed; 10.7 MB more), the record and the ray keeping their pixels; a temporary row `look.far_sun_step` (`key`, `disc`) for the window's trial of both steps, the cap to 104; the bars take the near map; no before switch. |
| 2026-12-09 | architect, taken on the recommendation, orchestrator, 2026-12-09 | 7 (brief 7c, new; 7b cut to what stands), 9 | Bar 6 missed (2.0 to 8.1 times `heldlit`). Read in the code: the term is still per cell, but one lighting pixel loads one cell half to two pixels wide. Brief 7c: four readings, the rest writes no tile, then the read filtered over the cells under the lighting pixel; the landing keeps its fade; `far_sun_step` stays, out of the window. No bar loosened. |
| 2026-12-09 | architect, taken on the recommendation, orchestrator, 2026-12-09 | 7 (brief 7d, new; 7c cut to what stands) | Bar 6 missed again (1.63 to 6.13 times `heldlit` moving) and the far changes at rest with the term's bytes constant (4.30 against 0.082 %). Read in the code: the term is read at the jittered hit. Brief 7d: a split at rest, then the read at the pixel's centre ray, the layer by the footprint along the ground, and the sky term under rule D at rest if the rest bar is still missed; a rest bar of 1.25 times `heldlit`; rule C stands. No bar loosened. |
| 2026-12-09 | owner, 2026-12-09: the shortened path | 1, 4, 8, 9, 10; Budgets | Brief 1b folds into 4a and 8a into 4b, less the strip re-read and the per-level exit line; 8b and 8c are one batch at the tip (brief 8), less the longer reach, Rich's fourth level and the forest tables; Phase 9 is one window whose unpicked arms the owner may drop; Phase 10 gains the rest cell at 1.25 times `heldlit`; no Phase 7 brief follows 7d. Each cut item's home and the text as written: the log's "The shortened path". |
| 2026-12-09 | owner's window 0033h, orchestrator, 2026-12-09; architect | 7 (brief 7e, new; 7b cut to a pointer), 9, 10 | Answer 17: `look.far_footprint` leaves in Phase 10 with both arms. Brief 7e after 7d: the dots read per pixel on 7c's and 7d's binaries and classed, the same band read near and far under two `r_full`, a fix by outcome, a dot bar of 0 and a near-against-far bar; a fix that needs new stored data stops. No bar loosened. |
| 2026-12-09 | orchestrator, taken on the recommendation, 2026-12-09 | 7 (7d closed, 7e) | 7d missed rest after A, B and C and read worse than 7c on every cell (rest 4.47 against 4.30 %; motion 1.79 to 6.72 times `heldlit`); A broke 7b's bar 3. A and B are reverted, C is dropped, and the exact test's centre-ray form goes with A. Kept: R's split (no jitter 0.002 %: the jitter alone moves a far pixel at rest; the normal carries most). 7e runs on 7c's code and re-reads the rest and pan cells after its fixes; a display-side brief follows only if rest still misses. No bar loosened. |
| 2026-12-09 | owner, 2026-12-09: the prefiltered store, after the research; architect | 7 (brief 7e's fixes; 7b to 7d cut), Budgets | Answer 18: 7e keeps R1 and R2 and replaces its fix per fault with a store of prefiltered facets per map cell (mean normals with length, a visible fraction, the shadow line; 16 B, 162.5 MB by arithmetic), baked (i), read trilinearly at the footprint (ii), read by the near at the handoff if the seam needs it (iii); the branch per pixel, the Sobel normal and 7c's filter leave; the dots, near-against-far and 1.25 bars unchanged; ADR-0112 revised in place. |
| 2026-12-09 | architect, taken on the recommendation, orchestrator, 2026-12-09 | 7 (brief 7f, new; 7e cut to what stands) | Bars 2, 4 and 6 missed under the store. Read in the code: a class weighs by its whole wall, so a tall wall owns the ground at its foot (the two failing tests, the dark tops); the own-face mix ignores foreshortening (the lips); the composite's upsample re-picks its taps by each frame's normals. Brief 7f: a split at rest, the weights by the footprint's height, one read a far pixel, the far key at full resolution if the split names the upsample, window 0033i rehearsed whatever the bars read. No bar loosened; the bars' references are owner questions in the log. |
| 2026-12-09 | owner, answer 19 | 7 (7f's bars), 10 | Bar 6's reference is the near's own share, bar 2's dots at most `heldlit`'s count, bar 4 pooled a material; a brief's window opens only on passing bars. |
| 2026-12-09 | orchestrator, taken on the recommendation, 2026-12-09 | 7 (7f (i)) | (i)'s exact stop: a level-1 map cell holding a riser between its columns finds no wall cell and falls back to the bare face, which faces away at a grazing view. One bake line, a wall with no surface cell takes the up mean, lands with (i)'s weights; the new test's layer is the coarsest the read reaches, on a slope with levels 2 and 3. No bar changed. |
| 2026-12-09 | architect, taken on the recommendation, orchestrator, 2026-12-09 (bar 4's question open, the log) | 7 (brief 7g, new; 7f cut to what stands) | Bars 2, 4 and 6 and the hit pass missed again. Read in the code: the lighting grid holds one jittered record of each 2 x 2 and both filters hand its light on by `(n . n')^32` and `^128` and a plane distance in voxels, so a prefiltered far read is re-picked a pixel. Brief 7g: (i)'s weights reverted (the fallback fixed their tests), far pairs weigh by position in footprints, the hit pass split and cut; the far key at full resolution goes to the backlog's prefiltering plan. No bar loosened. |
| 2026-12-09 | owner, answer 20 | 7 (7g's done-when 5), 10 | Bar 4 is a logged reading judged in the window, not a gate (the owner saw almost no near against far difference in 0033i). |
| 2026-12-09 | owner, answer 21 | 7 (brief 7g), 10 | 7g's (ii) dropped; bars 2 and 6 and the far key at full resolution go to Plan 0136 (full-resolution lighting); no 7g window. |
| 2026-12-09 | orchestrator, taken (the owner: the window sooner) | 4, 8, 9 | 4a and 4b run in one agent; brief 8's batch moves after Phase 9 (the window needs Phase 7's tables, not 8's). No bar or scope changed. |

## Implementation log

> Written by `dev`: one row per brief as its commit lands, then the close block. **The phases above are the contract.
> This section records what happened.** Observations, never conclusions: no pass list, no self-assessment. Deviations
> and unmet done-whens are **always** disclosed. Readings, gate counts, attempts, notes and resume notes go to the
> readings log.

Readings, gate counts, attempts and the notes on briefs 1a to 5: [logs/0033.md](../logs/0033.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1a: the world half of the skeleton | dev | done; deviations in the log's notes | 60870431 |
| 2a: the outdoor source's coarse path | dev | stopped: bar 1 fails on the caverns, bars 2 and 3 pass; deviations in the log's notes | 784aeed5 |
| 2a': the rest of brief 2a | dev | stopped: bar 1c fails at level 1 (2 cells in the tunnel's roof slot); bars 1 (gate, wide), 1b, 2 (gate, wide), 5b pass; deviations in the log's notes | 04a86a57, e7689f1c, 8487d754 |
| 2a'': the point sample asserted and the top cell grass | dev | done; deviations in the log's notes | 76851b58, 4e1f454e |
| 2b: the census | dev | done: readings only (../logs/0033.md); deviations in the log's notes | b385cc35 |
| 2c: the sampled tree arm, the rock bound, the census by CPU time (architect, 2026-11-26) | dev | done: readings in logs/0033.md; no stop; deviations in the log's notes | cec8488f, bcaa6325, b9877bd7, ae5b1c95 |
| 3: Clip residency on the streamer (after the merge of main, adb4252f) | dev | done: bars 1 to 5 pass; bar 6 read (../logs/0033.md); deviations in the log's notes | b7c1f022 |
| 5: Edits fold into the far field, and the sampled default (orchestrator, 2026-11-27) | dev | done: both bars pass, Phase 3's pinned hash unchanged; deviations in the log's notes | committed with this row |
| 0: the spike, march against raster (2026-12-01) | dev | stopped for the architect: readings in logs/0033.md; agreement 100 %; the pick rules' letter gives the fallback on two few-pixel regions; deviations in the log | ab01cc36, 5d433974, 5524ba0e, a8e4932e |
| 11a: the stillness split, both arms | dev | done: every cell read on both adapters (../logs/0033.md); the jitter carries the share, the clip normal its largest named source; a residual at High unsplit; deviations in the log | committed with this row |
| 11b: the stillness levers, both arms | dev | stopped for the architect: the clip normal built (far share at noon 28 to 19 %); bar 2 missed at noon; what is left is the colour speckle, the lighting resolution, the normal's remainder; 11a's residual was a rig fault (../logs/0033.md) | committed with this row |
| 11c: the speckle's footprint fade | dev | done: bar 2 met at every RTX and RENOIR cell under both draws (vista noon 10.63 against 11.03); bar 3's test passes; color_floor_hall and color_rich_hall re-blessed; the RENOIR's far share rises 0.92 to 1.66 % (../logs/0033.md) | committed with this row |
| 11d: a filtered normal under the band, two arms | dev | done (exploration): `plane` built behind `look.far_filter`; `occupancy` not built (a full chunk holds no mips; logs/0033.md); ruins far share 27.8 to 17.8 % still, 32.9 to 20.5 % pan; vista and forest slightly up; hit slot x1.05 to 1.10 | committed with this row |
| 12: the window's build: the canyon, the live arm switch, the reach | dev | done: levels under ruins, the `far field` entry steps march/raster/off live, radii 28/24/22 for a 1024-voxel reach (+124 MiB canyon, +77 vista); bars 1 and 2 pass (99.83 % agree); stills under `target/far-p12/`; `--light-hooks` fixed; `plane` alone to the window (../logs/0033.md) | committed with this row |
| 11e-1: the far light history at rest, the reading | dev | done: `--light-history-far`, the rest's reading; at rest 82 % of far pixels hold a live variance and the filter changes 27 % (1.4 % darker); the history's far mean is 14 % under the no-history mean with the filter on or off, still or panning; the drifts fixed; the turn not read (../logs/0033.md) | 1ed5bf89 |
| 11e-2: the far light history at rest, the fix | dev | stopped for the architect: arms A and B read, neither meets bar 4(c) (rest/pan high-pass A 1.65, B 2.19; line 1.2); the far darkening is the sky pair's history, not the filter (../logs/0033.md); no arm committed | 3b74fd1c |
| 11e-2 (amended at f6ff084f): arm A, the owner's pick, the default | dev | done: the far rest's spatial variance under `light_history_far`, on in all five profiles (each at half lighting); no hook, arm B never committed; bar 6's test passes (before the arm the slope reads 1.64, with it 0.97; line 1.2); no golden moved; RTX mesa still far 13.09 % (was 20.38), GPU 0.95 of the old High; `key far mix` leaves the inert table (../logs/0033.md) | 65947902 |
| 11f-1: the seam, the reading | dev | done: the pose is yaw 195, pitch 3; 1311 to 1818 leaks a frame, 91 to 94 % within 3 px of a level-0 hit (the stills' line), so 11f-2 goes ahead; far-lit bins 1.11 to 1.27 times near-lit at the same `t`; the approach read; `run/far_seam.rs` a new file (deviation); logs/0033.md | 61ebe079 |
| 11f-2: no hole | dev | done: back faces culled, level 1 drawn from 16 voxels before its start; 0 leaks in each frame at the pose, still and on the approach; `the_seam_has_no_hole` passes (fails on the base); no golden moved; 11f-3 held for a design review; logs/0033.md | dda13451 |
| 11f-3: the dissolve | dev | stopped for the architect at bar 7: the store answers the ramp once landed (frames 305 to 320: 0 unanswered; frames 1 to 16: 24 to 81 %); rules 1 and 2 built (`Params::far_seam`, a deviation from the far uniform), rule 3 not; bar 7 far over store 1.038 as shipped, 1.266 with `keyoff`: the sky rays' pair against the baked record; logs/0033.md | 6f621d1c |
| 11g A: one sky ray | dev | stopped for the architect at A-1: `g-rays-face` over `g-store-face-skyface` 3.354 and 3.097 (line 0.05); A-2's `sky_ray` built before the stop, committed `wip`: bar 2 holds on lavapipe (record over rays 0.983 to 0.989), bar 3 misses (1.065, 1.093); no golden run; logs/0033.md | 33344db6 |
| 11g A-1 on the stairs (amended at 95fe9705) | dev | stopped for the architect at A-1: on the parent's shaders, record under `Face` over rays reads 1.007 and 1.003 on the treads but 0.898 and 0.891 on the risers (line 0.05); the default read over the tip's record 0.863 to 0.874 at 1 in 2, 0.750 at 1 in 1; bars 2 to 4 and the goldens not run; logs/0033.md | 787d39e0 |
| 11g A-2 (A-1 read as passed at 4f984747) | dev | done to bar 4: bar 3 rewritten by place; bars 2, 3 and 4 pass on lavapipe (record over rays 0.983 to 0.989 open, 0.985 and 0.990 across the roof's edge); no golden moved (two `look_*` stills under 0.1 % not re-blessed); budgets over five caps, 62 WGSL lines of them this brief's; bars 5 and 6 at the pose and B not run; logs/0033.md | 68f93ed7 |
| 11g bar 5 at the pose | dev | stopped for the architect: the store over `skyalways` with `keyoff` 1.095 before `s` and 1.064 past it (line 0.03; as shipped 1.016, 1.019); every run's store rows sky by record 0.9995 or more; 11f-3's bar 7 re-read 0.957 `keyoff`, 0.956 shipped; bar 6, B-1 and rule 3 not run; logs/0033.md | 116e48ad |
| 11g bar 6, B-1; 11f-3 rule 3; 11g bars 7, 8 | dev | done (bar 5 restated at aee799d2): bar 6 slots 0.95 to 1.01 of the parent, the bake's ns a sample 1.36 (RTX) and 1.29 (RENOIR) over its 1.05 (logged); B-1's table; rule 3 built (`light_ramp_far`, the store's light mixed in by distance over `[s, s + RAMP)`); bar 7 holds as shipped, misses with `keyoff` (1.508 at `s`, line 1.334); bar 8 holds; no golden moved; logs/0033.md | aa26148e |
| 13: The owner's arm window | human | done 2026-12-06: the raster, the march deleted; `plane` goes, the speckle fade stays; verdicts in logs/0033.md ("Phase 13") | no code |
| 14: the march, the `plane` filter and the fade's hook deleted | dev | done: the march, `FarFilter`, `speckle_full` and `far_light_wide` out (no name left); clip records, slots and tables kept, the raster's clip normal reads them; `split`, `residual`, `normals` readings out with `agree` (deviation); rows 102 under cap, four caps still over (../logs/0033.md) | 99652757, 15778a31, 66266b70, 4f66a77f, 38d2c4e0 |
| 14b: the far field's generation as a start-up stage (after the merge of main, 9d79a1a9) | dev | done: `Stage::Far` ("placing the far field") between the residency and the pre-roll; its units the clip chunks generated (done on entry: generation still runs before the window, deviation) and meshed in 1024-chunk steps (`FarMeshing`); `the_far_stage_is_listed_and_counted` passes; canyon at High, 3 runs: stage 3.8 s, last bar value shown 59 to 76 ms; a 1.09 s hold at the placement step (../logs/0033.md) | 1d3b65fd |
| 11h: a far record keeps no light from its time in the store | dev | done: a far record that reads no store writes accumulated 0 at any history, the ramp's scale of the emissive sample out (WGSL -5 code lines); `a_far_record_keeps_no_light_from_the_store_small` bit on 81d10f23 (18281 past-`s` pixel-frames kept light, 834 aged >= 64) and passes; bars 8, 9, 11 met; bar 10 read (1.046), its canyon half not read: no in-and-back path in the fly-through (deviation); rig deviations in logs/0033.md | a5f32e36 |
| 11i: the seam hands the light over in motion | dev | stopped for the architect at bars 13 and 14: rule A (the ramp's store light is the stored part) and rule B (a key slot of two tap sources resets) built (WGSL +4 code lines); bar 12 bites on the parent (path 1 198 store pixel-frames, all key light by `key_off`; path 2 9105); on the tip 11h's rig 212 far pixel-frames and the walled rig 9105 keep direct light: a far key mean that slid along the surface lags the shadow's edge in motion, a third carrier ; gpu 70 of 72 (the two new tests), no golden moved; window 0033f prepared (../logs/0033.md) | c60f0af4, 09430899, 4c3e05e1, f4452ae5 |
| 11i-4: rule C, the far key and the direct part keep no history | dev | done: rule C built (WGSL +1); bars 13, 14 and 17 pass gated and in the soak variants (0 pixel-frames each) after the rig's near chunks widened to x 384 (deviation: the column horizon reads open past the near window's edge, 1809 before, parent 7121); gpu 72 of 72, no golden failed; window 0033f rebuilt (../logs/0033.md) | 949144c1, committed with this row |
| 11j-1: the still test under the jitter | dev | done: `a_far_rest_is_still_under_the_jitter_small` (gated, 24 frames) and its 64-frame soak arm (deviation: 12.8 and 14.7 s, over the soak line); bar 20 bites on `949144c1` (129 steps over 0.25 M, pixel 1070 by M); `69d3b1eb` and each one-clause arm read 0 (../logs/0033.md) | 26b69e74 |
| 11j-2: rule D, the means run while the view is still | dev | done: `still` in `Params::history` bits 16..32 (deviation: no new word); bar 19 passes (0 steps over 0.25 M, mean 0.000334 M against 0.052632 on the parent); bar 21: bar 16's binaries 71 of 71, both soak variants pass, WGSL 8798 (line 8803); the first gpu run stopped past its projection (../logs/0033.md) | 0af9cb61 |
| 11j-4: the shadow's two sources, a reading | dev | done: `--far-read shadow,FROM` (new file `run/far_shadow.rs`, deviation); canyon eye and 300 voxels on, RTX: 19379 cells joined, 7.05 % disagree; far ray against the column horizon 423 of 1735 (all shadowed by the ray, lit by the horizon), far ray against a near ray 0 of 628; far ray flips 912 of 13993 between poses, 637 of 17120 at a still camera (../logs/0033.md) | 29b7a5c8 |
| 11j-3: the readings, window 0033g prepared and rehearsed | dev | done: bars 19 to 22 read (../logs/0033.md); `live/bin/flythrough-11j`, runner `live/session0033g.sh` (keys lines), rehearsal 5 runs ok, no loud line; the window not opened; quick 1581 of 1581, clippy clean, ci-cheap 18 of 20 (the four known caps) | 411be12e |
| 4a: Phase 1's bars on the skeleton, then three levels in the mirror, scrolling | dev | built, stopped short of its readings: Phase 1's bars as tests (bar 1 two-sided and `far_skeleton.png`, bars 3 and 7 with `Shadow`'s notes); the windows scroll and stream; Phase 4 bar 2 and bar 7's claim headless pass (13 000 of 13 000 far pixels equal); on a real High flight the far stage stalled with 9 829 clip chunks deferred (records or quad pool full), now ended after 64 still ticks with a loud line; the flight's quad and record counts, the meshing-alone cost and bar 7's ruins pose wait on the perf lock. Deviations: svet-world's `prepare_clip`, `GpuWorldConfig::clip_quads`, `Cells` meshed alone, `debug::far_stats`, `debug::clip_table_base`, `debug::far_mesh_alone_cost`, `CLIP_UNIFORM_BIT` in internals, `set_far` in `NOT_SETTINGS`, two profiler scope rows, surface pins (../logs/0033.md) | 7fa45c33, 946b03d5, c77dad5a, committed with this row |
| 4b: the ring rule, the far limit and the clip normals; the fly-through's switches and HUD rows | dev | done but its RTX run: the ring rule's ends in the raster, draws culled by their quads' box, the `levels` view (`Params::flags` bit 20), the `far field` cycle and `far field normals` switch, `--far-field` (renamed from `--far-draw`, default still off), `--far-rule`, `--settle-far`, spawns `vista`, `south`, `far-south`, the banner row and the HUD's `far levels` row; Phase 4 bars 1, 3, 4 and Phase 8 bars 1, 2 pass; bar 5's goldens wait for Phase 10 (rule 2b). Deviations: the clip normal switch drives the hook `far_face` (no settings row), `--far-radius` and Phase 8's settings rows not built, flags 224 over the cap 219 (../logs/0033.md) | committed with this row |
| 4a fix: the far stage's stall at the vista | dev | the quad pool's power-of-two bins took 18.80 M quads for the vista ball's 12.74 M live (the CPU census, logs/0033.md) against a pool of 15.9 M: bins now step a quarter of a doubling (14.04 M), and the forest census (19.95 M in the bins) sizes the pool at 8.4 M quads a level (201.6 MB, was 127.2); `Run::mirror_config` no longer drops `FAR_BUDGET` (the far's records and slots came out of the near's 3 GiB). Deviations: `debug::far_clip_quads`, `debug::far_range_quads`, `FarStats::pool_quads` gains the ranges taken, the census's quad lines in `world_budget` (../logs/0033.md) | committed with this row |
| 6: the key light over the far field (rewritten 2026-11-26; brief 6 as amended at 6ecd9b05) | dev | done: the clip levels' column tiles and the march past 512 voxels over the near map and the levels; a far record casts no key ray (rule C's centre ray, rule D's clause 1 out); bars 1 to 6 pass on lavapipe, bar 6 bites on 6ecd9b05 (16 631 of 16 631 lit at 45 degrees); bar 19 reads the key slot (deviation); the device asks 17 sampled textures (deviation); bar 7: far cells flip 2.28 % between the poses (the ray 6.52 %), 0.93 and 0.82 % at rest (3.91, 3.09); the horizon holds 47 and 46 % of the ray's far shadows; gpu_far_field, gpu_bake, gpu_mirror_tiers and bar 16's goldens pass, none re-blessed; WGSL 9023 lines (../logs/0033.md) | committed with this row |
| 7a: the footprint reading (amended 2026-12-08) | dev | stopped for the architect: High at both eyes, pan and walk, read (../logs/0033.md); cells 0.5 to 2 px; the still hatching goes with the normal held, but the moving far share rises with it (15.15 -> 18.98 % at run1's pan) and the key light carries 70 to 88 % of it; full lighting a quarter or less; control spread 0.01 points; stills and Floor not read; the `lit` arm built, not run; 7b not built; deviations in the log | 376461f5, committed with this row |
| 7b: the sun term per cell, far and near, the footprint switch and the step (amended 2026-12-08) | dev | built, two stops: the term (near map and three levels), its pass, drain and reads; bars 3 and 4 pass on lavapipe (0 of 9446 moved; 6139 tiles in 48 frames); the history-off stair hashes and `media_dawn` re-blessed as the term's effect; stopped: `a_records_landing_at_the_far_is_one_fade` (a step 0.0703 over 0.0664, brief 11i's rule B) and `every_settings_row_changes_the_image_or_is_listed_inert` (`lighting.sky_history` 16 px, floor 20), questions; bar 6 (RTX): the far share 2.0 to 8.1 times `heldlit` (run1 pan High 13.30 against 1.65 %), not within 1.25; deviations: the far stage drains under the sky and a clip wall takes its cell's horizontal normal (77d45df5), no `--profiler-dump` at the 6G cap, debug readings `sun_term_texel` and `read_texels4`; functional +1204 lines (Rust +1063, WGSL +141), tests +535 (../logs/0033.md) | 6d9665a4 |
| 7c: the readings, the filtered read, Q1 and Q2 | dev | stopped for the architect at bar 6: R1 (rest: far 5.71 % against heldlit 0.08), R3 (a coarser cell does not lower the far share), R4 (before: 64 % of far changes keep their lighting pixel's values; at the tip: 51 % move a value within a cell); the filtered read (bilinear over the four cells of the finest layer at least a lighting pixel wide) at clip hits and the handoff, the rest writes skipped and drained (the pass runs 0 of 90 frames at rest), Q1 and Q2 built; bars 2, 3, 13 and 14 pass; bar 6 not met: far share 1.63 to 6.13 times heldlit moving (run1 High pan 10.01 against 1.63 %, 7b 13.30); the rest frame's hit +0.58 ms; window 0033h re-rehearsed; deviations in the log's notes | 1a90be9a, 6246c315, 463bec91, e2d432dc, 735f7685, 0cbbc85d, 984e612d, 311970a1, committed with this row |
| 7d: the read point still under the jitter | dev | stopped for the architect: R (the far normal carries the rest, 4.30 to 1.16 % held; no jitter 0.002 %); A (the read at the centre ray) and B (the layer by the footprint along the ground) built, the exact test bit-equal (0 of 9323 moved; control on 7c 906); C built and read, not committed (4.47 to 4.45 %); the rest bar missed (4.47 % against heldlit 0.082); motion 1.79 to 6.72 times heldlit, over 7c on every cell; `the_sun_term_is_still_under_jitter` fails at A (a riser's centre ray meets its plane under the tread); gpu 60 of 61, sole 5 of 5; window 0033i rehearsed (../logs/0033.md) | bc3aa9f8, b5f0fb06, 766076ca, committed with this row |
| 7e: window 0033h's dots, the near against the far | dev | stopped at the orchestrator's word after R1 and R2, no fix: 7d's A and B reverted (gpu 63 of 63, sole 5 of 5, quick 576); R1 at `--eye 1058.6,-604.4,135.1,240,0`: class (b), a lit lip (7c 192 dots at rest, 1626 on the glide; `held` 26 / 386; `heldlit` 30 / 62; 7d 234 / 926); R2: the carrier is the key's far visibility (key off d95 6.05 to 16.89; face normals 10.95 to 60.00), the rest 0.85 to 7.72 darker; probes `dots[N]` and `band` (../logs/0033.md) | 610dc1ce, fd3056ea, committed with this row |
| 7e (i): the store's bake beside the term | dev | built: a 16 B `rgba32uint` texel per map cell of the near map and the levels, the gradient normals from the mirror, the areas, the fraction and the line; two mips over level 3 by a second pipeline; a turn or a strip alone keeps the geometry (scratch copy); bar 3 passes on lavapipe (1904 cells exact; 20 mip texels; a turn to 10 degrees moves no geometry bit); the image not read by any pass; gpu tier 225 of 226 before the pipeline count (15, the mips; deviation), sole 5 of 5 (../logs/0033.md) | 5d9853aa |
| 7e (ii): `lit_read` at every site, the term gone | dev | stopped (the brief's rule: dots left after (ii)): at R1's pose 134 dots at rest and 1035 on the glide against 7c's 191 and 1640; bar 4 over its line on every band (d95 11.53 to 61.46; near-near 5.11 at most, n-full-1 not the outlier); bar 6 over 1.25 times heldlit on every cell (pan 7.04 against 2.04, walk 2.75 against 2.31, rest 3.01 against 0.10); bar 5 exact on lavapipe; the levels' store 189 MB live; the hit pass 1.57 times 7c's at rest; (iii) and the window not built (../logs/0033.md) | df6bd7e0 |
| 7f R and (i): the split, the weights by the footprint, the bake's riser | dev | R (7e's binary, RTX): at rest the upsample alone carries 42 % of the far share over heldlit, the filter 6 %, both 77 %, the read 23 %, so (iii) not built; (i) as briefed left both tests failing (the riser inside a map cell held the bare face); with the amendment's bake fallback (the up mean) both pass, with or without the weights; the new exact test passes and does not bite on bfd638fe (a wall weighs only within a map cell); the stair hashes re-blessed (../logs/0033.md) | 1eba4c11 |
| 7f (ii): one read a far pixel | dev | the hit pass reads the store once a far record, the lit value in the record's flag bits 9..15, the temporal pass's far read gone; the key in `Params::far_key` (deviation: files outside the brief's); a world hit's instance stops below the lit bits (the first build lost the far history under the jitter); the read skips classes facing away and unpacks a wall only when read; `gpu_far_field` 24 of 24; timing and bars in the next row (../logs/0033.md) | 1e834b6a |
| 7f: the bars and the window | dev | stopped (the bars miss; the window only on passing bars, orchestrator 2026-12-09): dots 189 at rest and 845 on the glide against heldlit's 32 and 65 (7e's weights with the fallback 135 and 773); bar 4 over by part and pooled; bar 6 far 2.96 / 6.48 / 2.90 against heldlit's lines 0.10 / 2.04 / 2.31 and the near's 2.64 / 5.72 / 11.62 (rest, pan, walk); the hit pass 1.26 and 1.28 times 7c's (bar 1.2), the temporal 0.92 and 0.93; `live/session0033j.sh` written, not rehearsed (../logs/0033.md) | committed with this row |
| 7g R and (i): the normal after the read; the weights back | dev | R (RTX): `held` carries 62 % of 7foldw's rest dots over heldlit and 33 % of the glide's, 63 / 31 / 58 % of the far share (rest, pan, walk); (i) `store_weight` and the foreshortened own mix reverted, the fallback kept, the new store test and its rig removed; gpu_far_field 21 of 21, portability 2 of 2, the stair hashes re-blessed (0x6eb08dac9acc5dd0, 0x9cb77b4a01ab112d); (ii) dropped by answer 21 before its commit | 2323f8f8 |
| 7g (iii) and the bars: the hit pass re-read | dev | done, no cut: `hit` 7g / 7c 1.19 and 1.12 in one interleaved batch (under 1.2); the split read anyway (the far record's read 2.08 and 1.10 ms, the window's two reads 1.58 and 0.37 ms); one atrous outlier on 7g-b (2.78 times 7f's, unexplained, the same binary's other run 1.03). Bars logged, not a gate (answers 20, 21): dots 135 / 768 against heldlit 28 / 69; bar 4 pooled 12 under, 11 and 16 over; bar 6 far 2.73 / 6.30 / 2.66 against 1.25 times the near 2.55 / 5.64 / 11.45. Gpu tier 409 of 409; no window | committed with this row |
| 9 fix: the flight stutter's known cause | dev | the mirror holds the workers' clip meshes while no far state exists, so clip chunks streamed before `set_far` are not meshed on the render thread; `clip_chunks_streamed_before_the_far_field_keep_their_worker_meshes` passes (0 of 6 on the base). The flight's stutter is not this: High p99 249.8 / 251.9 ms and max 271.7 / 357.6 ms, base / fix (Floor 250.3 / 259.5, 346.7 / 339.9), p50 about 20 ms; the profiler names `remesh_uniform` (up to 279 ms a call) and the uniform chunks' `mesh_beside` on the render thread at each window scroll, not changed (scope). Pink trunks and the 9.3 s switch logged, not fixed. Deviations: four profiler scope rows (../logs/0033.md, "Phase 9 findings") | 3b84f591 |
| 9 fix, second part: the far field's meshing under the sync's time budget | dev | the far field's uploads and its uniform chunks' new meshes stop once its part of a sync has spent `sync_budget_time` (its own slice after the near window's; at least one of each a sync); the rest stays pending, counted in `FarStats::pending`; the far stage syncs with no time budget, its stall count sees the new meshes. `the_far_fields_meshing_stops_at_the_syncs_time_budget` passes (324 uploads and 158 new meshes in the first sync on the base). Flight (RTX, 2560 x 1440, round b): High p50 / p99 / max 21.1 / 367.2 / 756.1 ms before, 33.2 / 103.9 / 116.2 after; Floor 21.2 / 248.5 / 334.3 before, 32.1 / 86.4 / 95.7 after. Bar (a guess) missed: p99 over 1.5 x p50 at both, one High frame over 100 ms; p50 up 11 to 12 ms (the far meshing runs every frame). Next cost: `mirror sync: far field` self time (unscoped, `flush_far`'s column tiles and sun terms) on the scroll frames. Deviations: `apps/flythrough/src/run/loading.rs` (the far stage's budget and stall) (../logs/0033.md, "Phase 9 fix, second part") | 163d9c28 |
| 9 fix, third part: the column tiles under the budget | dev | rule 7b: the p50 rise is the budgeted far meshing in every frame (`far remesh` +5.5, `far mesh beside` +4.5 ms p50), not `flush_far`; `flush_far` scoped, its column tiles written under the far field's share of the time budget (at least one a sync, the rest in `pending`); `the_far_fields_column_tiles_stop_at_the_syncs_time_budget` passes (81 tiles in the first sync without the check). Flight (round d): High p50 / p99 / max 20.6 / 267.4 / 335.9 before, 32.2 / 68.9 / 72.7 after; Floor 21.0 / 248.2 / 343.6 before, 31.0 / 64.8 / 72.0 after. Bar (a guess): max met; p99 under 2 x p50 and p50 within 10 % missed. Next cost: the far meshing itself (one new mesh about 5 ms, each `Cells` neighbour's rows built whole). Deviations: `FarStats::columns_written`, `debug::far_column_texels`, `COPY_SRC` on the level texture, three scope rows in `apps/flythrough/src/profiler/names.rs` (../logs/0033.md, "Phase 9 fix, third part") | 5bad4dc2 |
| 9 fix, fourth part: the facing slice; the new meshes' wait | dev | `mesh_chunk` reads each neighbour's facing layer of bricks only, bit-identical (`a_neighbours_facing_slice_meshes_as_its_whole_rows`); a sync whose far share is spent meshes no uniform chunk again, up to 8 such syncs in a row. Flight (round e): High p50 / p99 / max 20.5 / 261.2 / 338.4 base, 31.3 / 64.7 / 70.4 slice, 28.6 / 62.7 / 65.9 slice and wait; Floor 21.1 / 247.9 / 343.8, 30.7 / 112.5 / 133.5, 28.7 / 58.2 / 68.0. The slice moved no scope; the wait kept (better at both). Bar (a guess): max met; p99 under 2 x p50 and p50 within 10 % missed. Next cost: the per-sync drain and sort of the whole remesh and pending sets (not split by a scope) (../logs/0033.md, "Phase 9 fix, fourth part") | the slice c1f2687a; the wait committed with this row |
| 8: the readings, one batch at the tip | dev | done: one batch, RTX 3080 Laptop (Floor) and RADV RENOIR (Portable), exclusive lock a run, mostly loaded. Open autopilot: settled residency the ball at each level; far live peak 258.3 MB RTX, 224.5 MB RENOIR (under 0.5 GB); near p95 164 to 311 ms (under 500); rings mirrored p95 0.91 / 1.75 / 2.77 s on the RTX (under 1.28 / 2.56 / 5.12), **missed on the RENOIR** (23.4 and 26.0 s, 30 365 and 16 047 waiting; its `far upload` scope spends the sync's far share on few chunks); inserted p95 under 0.44 s on both; clip 6.68e7 cells/s/worker, busy share 0.0897; `update + poll + sync` p50 16.4 on against 5.1 off (RTX). Time to first frame +19.7 s RTX, +11.6 s RENOIR (the far stage). Horizon hit pass over its control 1.37 / 1.16 RTX, 1.31 / 1.32 RENOIR (45 / 10 degrees). GPU frame RTX 6.9 / 7.6 / 11.6 / 7.4, RENOIR 28.1 / 59.7 / 105.3 / 61.6 ms (Portable, Floor, High, Rich); flight wall p50 29.3 ms at 10 m/s, 28 at 30 m/s (accepted). Deviations: the autopilot's far lines, the far stage's tick time (every far-on latency read 0 before), `debug::clip_mirrored`; `run/pilot.rs`, `autopilot.rs`, `run/loading.rs`, svet-render outside the files touched; gpu tier not run (../logs/0033.md, "Brief 8") | e32d9012, committed with this row |
| 9: The owner's windowed outdoor flight | human | done (owner, window 0033k): picks gradient clip normals (`face` expires at the close); the arms not flown (`--far-rule volume`, `--leaf-fill` 128, `r_full` 24 and 10) dropped, defaults kept, expiring at the close; findings: tree crowns at far level 1 read as smooth domes against the near's leafy voxels, flight stutter at High and Floor (mirror sync over budget), a 9.3 s frame on the normals switch, trunks pink at level 1 (../logs/0033.md, "Phase 9") | no code |
| 10: The picks as tests | dev | done: `look.far_footprint` out with its entry, switch and arm words, cap 103 (functional -106 lines); Phase 4 bar 5 written: `far_field.png`, `far_levels.png` (soak, 19 to 22 s), `far_field_default.png` (soak, 96 to 100 s), the gated arm `the_hills_far_field_hits_every_level` (10.2 to 10.5 s alone, over the 10 s line by up to 0.5 s); every other image test of Phases 1 to 8 already in the tree; bars 2 and 6 and the rest cell moved to Plan 0136 (answer 21), not written or read; the dropped arms and the `face` normal (expiring at the close) not tested; the cost per profile table left for the close from brief 8; quick 910 of 910, gpu_far_field 26 of 26 (../logs/0033.md, "Phase 10") | 7fd9a7b5, 83a1fcda, committed with this row |
| main merged in (lane rule 1, before the close) | dev | done: 131 commits of main (0120 castle crate, 0114 and 0115 ruins and vegetation, 0092 WGSL hot reload, 0076); nine conflicts resolved, both sides kept; the far field's clip residency now enters through `far_config` on main's `stream_over`; `Needs::FarField` moved into main's `toggles/needs.rs`; the lane's `sun_term`, `far_field` and `far_sun` modules in main's `SHADER_MODULES` (`far_raster.wgsl` a lone source); `FRAME_PUB_FNS` 62; test identifiers in `far_mesh.rs` spelled American (main's spelling gate; the Phase 9 row's test name is now `a_neighbors_facing_slice_meshes_as_its_whole_rows`); main's `vegetation_floor.png` re-blessed for the lane's look (SSIM 0.8770, 85.17 % of pixels over 2/255 against main's bless; 1.0000 and 0 after); Budgets: flags 225 of 220 still open, rows 103 of 103 (../logs/0033.md, "Main merged in") | d4cd21b1, committed with this row |
| close fix pass: Findings 4 and 6 (lane plan-0033-cuts) | dev | done: the `face` arm, `--far-rule` with `MipRule::HalfVolume`, and `--leaf-fill` out (flags 223, cap not raised; functional -185 lines; gpu tier 398 of 398); bar 4 is `the_clip_normal_follows_a_slope`; 21 far tests over 10 s alone soaked, each passed once by name, `three_levels_switch_by_distance` stays gated (9.1 s); no smaller gated variant written: the rigs' floor is about 7 to 13 s (../logs/0033.md, "Close fix pass: the cuts and the soak") | 09b40e9d, 12da66d9, fc4e716e, committed with this row |
| close fix pass: Findings 1, 2, 3 and 5 | dev | done: no stage waits for the far field (placed at the pre-roll's end, an ordered upload queue, the ring rule on what is mirrored); time to the first frame on / off at the tip 0.68 RTX Floor, 1.06 RENOIR Portable (bar 1.25, loaded 41 to 55, indicative); `far upload` split into `: order` and `: writes`, one cut (the queue kept across syncs); RENOIR in-view unmirrored p50 0 in two tip runs but not 0 (max 204 and 3186), `far mesh beside` the cost left (the backlog's meshing off the render thread); the far field on in every profile where the source has a coarse path; `ruins_lake.png` passes on main, fails at the tip with the lane's light (`light_history_far` about 30 % of it), re-blessed once after Finding 2; gpu tier 398 of 398 with the software adapter required, the six sole tests 6 of 6 (../logs/0033.md, "Close fix pass: Findings 1, 2, 3 and 5") | a59ee59c, ce7a4298, e56abdb2, committed with this row |
| close fix pass: re-review N1 and N2 | dev | done: `flags.rs` 1200 lines (two doc comments rewrapped, no code change); the five comments naming the loader's far stage now name `Run::place_far` at the pre-roll's end | committed with this row |

### Notes

- Brief 6's owner questions (orchestrator, 2026-12-08): moved to the log's "Moved from the plan, 2026-12-09 (Notes)".
- Brief 7b's question 5 (`look.far_sun_step`, `key` and `disc`, stays as the engine's row, out of the
  window, not cut at Phase 10): owner confirmed 2026-12-09.
