# 0033: The far field: a clipmap of three coarse chunk levels to about 1 km

> **Status:** in-progress (2026-12-05)
> **Cut 2026-12-04 and 2026-12-06 (architect):** text moved verbatim to [logs/0033.md](logs/0033.md) ("Moved from the
> plan"); the file before is at `a7fba72b`. The one rewrite (owner, 2026-12-04) follows Phase 14, for the raster.
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md)
> **Related ADRs:** [ADR-0028](../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md) (proposed with
> this plan; revised in place 2026-11-17 and 2026-11-26),
> [ADR-0095](../adrs/0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md)
> (proposed: the raster arm, pending brief 0); ADR-0003, 0012, 0013, 0027, 0034, 0042, 0046, 0049, 0070, 0079, 0082,
> 0083, 0090.
> **Source:** the owner's outdoor answers (2026-10-22: view range about 1 km with the far-field clipmap; the forest as
> the scene); his priority of 2026-11-03 (a stable image, no flicker or aliasing); the review of 2026-11-10.
> **Runs:** brief 11e-2 (arm A, the owner's pick, lands as the default), brief 11f (the near and far radius dissolve with no seam; brief 11g, one sky estimate, inside it), then Phase 14 (the deletions) and brief 14b (the
> loader's stage), on brief 0's static skeleton. The later render briefs (1b, 4a, 4b, 6, 7, 8a to 8c, 9, 10) run after
> Plan 0129 and Phase 14, for the raster only. Plan 0035's brief 5a (aerial perspective) runs before them.
> **Paths:** the names below are the tree's as read on 2026-11-26 (main `69d5ce97`) with Plan 0125's renames
> (`LodSettings`, `GpuWorldConfig`, `MirrorWindow`). `dev` re-reads them at each brief's start and the tree wins. Plan
> 0081, named by the re-reads for a hit bit and a binding, was dropped on 2026-12-03: no brief waits for it.
> **Readings** go in `docs/plans/logs/0033.md`. `dev` edits no `nfr` file: the rows are the architect's at the close,
> from brief 8b's live bytes and quiet rates with the census cited.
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
14).** What the window left open is the far faces' shimmer at High: brief 11e keeps their light history and makes the
picture at rest the moving one. The headless proof is a box 150 m away on a ground plane: absent with the far field off,
hit at exactly its face with it on.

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
level an absent clip chunk is air to the primary ray (the ball's edge, or a clip chunk not yet generated; the fallback
mark of Phase 8 counts it). Nothing is an occluder by its absence.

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
  (the box across the rings of levels 1 and 2) and `[0, -5568]` (levels 2 and 3). Brief 8a adds them as spawns beside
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
| 1b | Phase 1, render half | bars 1, 2, 3 and 6, the `Shadow` bar | `gpu_far_field`, `gpu_bake` |
| 4a | Phase 4, mirror: three windows, scrolling, clip records, the sync order, slot images from the workers, `clip_switch` live | bars 2 and 6 | `gpu_mirror_tiers` |
| 4b | Phase 4, walk: the band, the bounds, the far limit, the clip normals, the `levels` view | bars 1, 3, 4 and 5 | `gpu_far_field` |
| 6 | Phase 6 | its bars | `gpu_far_field`, `gpu_mirror_tiers` |
| 7 | Phase 7 | the re-read after brief 4b | the strip example |
| 8a | Phase 8: the switches, the banner, the HUD rows, the flags, `--settle-far`, the exit line, the two spawns | bars 1 and 2 | quick |
| 8b | Phase 8 bars 3 and 4: the autopilot and the horizon readings | readings | runs under the lock |
| 8c | Phase 8 bars 5 and 6: the forest under a low sun | readings | runs under the lock |
| 9, 10 | as written | | |

The briefs run in the table's order. Briefs 1b to 8 are built for the raster only ("Briefs 1b to 8 on the raster").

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

### Phase 1: Walking skeleton: one level, bounded, a box at 150 m (brief 1b; brief 0 builds it first)
- **Owner skill:** dev
- **What:** the mirror's level-1 table window at the tail of `chunk_table` (static, no scrolling yet), uniform table
  entries, clip records; the level rule in `far_walk.wgsl` behind the walk-scope variables, with a hard switch at `s_1 -
  w_1 / 2`; the far-field uniform; the level in the hit bits; `reads_store` gains `&& level == 0` (`hitrec.wgsl`), and
  `temporal.wgsl`'s `counters[0]` does not count a clip hit missing; `bake_source()` (`bake/pipeline.rs`) compiles with
  the variables at their default.
- **Files touched:** `crates/svet-render/src/gpu_world/{mod,window,slot,format}.rs`, `frame/far_field.rs` (new; its
  binding in `frame/pipelines.rs`), `shaders/{far_walk (new),hit,hitrec,temporal}.wgsl`, `bake/pipeline.rs`;
  `apps/flythrough/tests/gpu_far_field.rs` (new), `gpu_bake.rs`, `tests/support/mod.rs`, `tests/golden/far_skeleton.png`
  (new).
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

### Phase 4: Three levels in the mirror, scrolling, the band and the clip normals (briefs 4a, 4b)
- **Owner skill:** dev
- **What:** the level tables scroll with the camera (brief 4a) and the walk gets its band, bounds, far limit and normals
  (brief 4b).
- **Brief 4a:** the mirror's three wrapped level windows, moved when the focus's level-`k` chunk changes (entries
  leaving freed, entering written absent), uniform entries, clip records reserved by `GpuWorldConfig::clip_records` per
  level, sync ordered near first, then ring, then fallback clip chunks, under the existing partial-sync and deferral
  rules. A `Cells` clip chunk has a chunk's layout, so it takes its slot image on the worker that generated it (Plan
  0107's `SlotImage`, `StreamEvents::prepared`); if the tree still packs inline, brief 8b reads the cost. `clip_switch`
  is written at every sync from the live `r_full` and `r_clip`.
- **Brief 4b:** the per-level bound of non-empty clip chunks (an AABB in voxels, refreshed at sync) through which a ray
  leaves early; the dithered band when the frame is jittered (every profile's default; a hard switch at `s_k - w_k / 2`
  otherwise, which is the native-scale goldens'), its dither read from `blue_noise` (binding 12) through `rand(px, dim)`
  or a direct load as `fsr2/tone.wgsl` does; the far limit at `(r_clip - 2) x 64 x 8` voxels; the clip normal mode
  written to a clip hit's normal, with ADR-0042's blend skipped for it; a `levels` view that tints hits by level.
- **Files touched:** `crates/svet-render/src/gpu_world/{mod,window,slot,alloc}.rs`, `frame/far_field.rs`,
  `shaders/far_walk.wgsl`, `crates/svet-render/tests/gpu_mirror_tiers.rs` (the level tables' test, beside the LOD
  tiers), `apps/flythrough/tests/gpu_far_field.rs`, `tests/golden/{far_field.png, far_levels.png}`.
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

### Phase 6: The key light over the far field is the column map's horizon (brief 6)
- **Owner skill:** dev
- **What:** the far occluder enters where a far face already takes its key light, with no ray and no history: each clip
  level keeps column tiles, and the column horizon walks on over them.
- **Today:** under the defaults no key ray is cast at a far face (ADR-0082): where a voxel is under 6 pixels
  (`KeyFarMix::Step`) the key light's visibility is the column map's horizon toward the sun, 12 steps to 512 voxels over
  the near window's footprint. Every clip cell is under 1.6 px, so a clip hit is always far.
- **Mechanism:** each clip level keeps column tiles as the near map does: per `Cells` clip chunk a sheet of 32 x 32 tops
  (a map cell is two level cells: 4, 8 and 16 voxels), written at upload and drop into an `r32sint` texture per level
  addressed like the level's table (47 x 32 = 1504 texels an edge, 9 048 064 B a level, 27 144 192 B for three, by
  arithmetic). `column_key_visibility` (`key_horizon.wgsl`) continues past the near map's footprint into the finest
  level resident at each step, with **7 more steps** of the same series (ratio `128^(1/11)` = 1.554; `1.554^7` = 21.9
  covers 512 to 10 240 voxels), and ends lit at the far limit or in an absent level. A clip hit reads it from its own
  position, lifted by the level's map cell. A near face's source (the ray under `key_cover ray`, the record) is
  multiplied by the levels' horizon beyond the near window, so a ridge 400 m away still shadows the ground at the
  camera. The rule-by-record and the bake read the near tiles only. Given up (owner, 2026-11-26): a far overhang or a
  canopy seen from below shadows as a column.
- **Files touched:** `crates/svet-render/src/gpu_world/columns.rs` (the level tiles), the level windows' upload path,
  `shaders/key_horizon.wgsl`, `shaders/shade.wgsl` (it re-casts the key ray in the steps view), `frame/far_field.rs`,
  `apps/flythrough/tests/ gpu_far_field.rs`, `crates/svet-render/tests/gpu_mirror_tiers.rs`. `probe_update.wgsl` is
  unchanged, and asserted so.
- **Done when** (each read on the key light's visibility):
  1. `a_far_wall_shadows_the_ground_at_the_camera` (`gpu_far_field.rs`, about 15 s): on the ground plane with a wall at
     x in [4000, 4200), |y| < 2000, z in [0, 1000) voxels (aligned to every level's cells; at `r_full` 4 and `r_clip` 22
     it is level 2's, s_2 = 2560; the levels are generated with `generate_clip` over the extent the horizon crosses, not
     the whole ball) and the key light in the +x direction, the ground is shadowed for x > 4000 - 1000 / tan(elevation):
     at 10 degrees from x = -1671, at 30 degrees from x = 2268. From a camera at (0.5, 0.5, 20.5) looking +x and down,
     the visibility reads 0 on every ground pixel with hit x in [0, 500) at 10 degrees, non-zero on all of them at 30
     degrees, and non-zero on all of them at 10 degrees with the far field off. The wall is 200 voxels thick, under the
     last steps' spacing, so the bar fails if the march steps over it: the refinement or a max over the step's span must
     hold it.
  2. `a_far_top_face_does_not_shadow_itself` (`gpu_far_field.rs`, about 10 s): from a camera at (0.5, 0.5, 1500.5)
     looking at the wall's top (z = 1000, normal +z, level-2 hits) every top pixel is lit at 10 degrees.
  3. `probe_rays_walk_no_clip_level` (`gpu_far_field.rs`, about 10 s): with the lamp and its bounce on in the scene of
     Phase 1, the probe volume's texels are byte-equal with level 1 resident and with no clip levels.
  4. The store rule holds with the sky on: in the scene of 1 with the store on, `missing == 0` and every clip pixel's
     emissive term is 0. Plan 0032's baked-face test and Phase 1's stay green.
  5. Two consecutive frames' key visibility at a still camera are bit-equal (about 8 s, `gpu_far_field`), and Phase 1's
     `Shadow` bar holds with the level tiles present.

### Phase 7: The far field's stillness re-read with the picked arm's levers (brief 7)
- **Owner skill:** dev
- **What:** Phase 11's reading taken again once brief 4b has built the band and the clip normals. No mechanism is added.
- **The reading:** `reading::far_field_strip` with the strip rig, as written in the readings log ("Moved from the plan,
  2026-12-05"): the outdoor source from `vista` at the default frame, still and panning, per region by level; the arms
  band dithered against the hard switch and normals `gradient` against `face`; the canopy arms from the far-tree poses;
  the mean colour either side of each switch distance. Under Phase 11's reading rules.
- **Files touched:** `apps/flythrough/examples/strip.rs`, `tests/gpu_strip.rs`, `tests/support/aliasing.rs`,
  `docs/plans/logs/0033.md`.
- **Done when:** the log holds the table per arm and region on both adapters, and it goes to Phase 9 as what the owner
  is about to judge. No stop rule: the stillness line is Phase 11's, and a band or normal arm that breaks it is not a
  default.

### Phase 8: The fly-through's switches, HUD rows and readings on both adapters (briefs 8a, 8b, 8c)
- **Owner skill:** dev
- **What:** the far field's settings, flags, menu entries, banner words, HUD rows and exit line (brief 8a), then the
  readings on both adapters with aerial perspective on at its defaults (briefs 8b and 8c).
- **Settings** (ADR-0055): `BuildSettings` gains `far_field: FarFieldSettings { levels: u8, r_clip: i32, hysteresis:
  i32, rule: MipRule }` (every field `Rebuild`) and `RenderSettings` gains `far_field.band: bool` and
  `far_field.normals: ClipNormals` (`Settle`), each a `FIELDS` row with a `with_test_value` arm and a `PROFILE_PICKS`
  row (Floor 3 levels at `r_clip` 22, about 1 km; Portable 2 levels, ending at 512 m; Performance and High as Floor;
  Rich: a fourth level, about 2 km, is a candidate setting read here on the RTX for frame and VRAM against Plan 0112's
  "Rich forms" line and kept only if the owner's window picks it). A `Frame::set_*` this plan adds is in `SETTERS` or
  `NOT_SETTINGS`.
- **Flags:** `--far-field off|on` (the outdoor default on), `--far-radius R`, `--far-rule level|volume` (default
  `level`; a start-up flag: changing it regenerates every clip chunk and the overlay), `--settle-far`, `--spawn vista`
  and the two far-tree spawns. "clip" in a flag or a HUD word is a recording or animation clip; the words say `far
  field`, `far levels`, `far rule`.
- **Menu entries, not keys** (ADR-0061): the far-field cycle (`on`, `levels` view, `off`) and the clip-normals switch
  are `Press::Menu` toggles (group `Look`) whose `get` is the banner's word (`far field on, 3 levels to 1024 m, normals
  gradient, rule level`); `--keys` lists them. `r_lod` is kept equal to `r_full` in every `set_radii` call while the far
  field is on, the pressure rule's included. Under the field look the far field is off and the banner says so.
- **HUD, spawns and the exit line:** rows for clip chunks resident per level against their ball, clip bytes live and the
  overlay. `--spawn vista` stands over `FOREST`, 30 m above the ground (canopy tops reach at most 11.8 m), facing +y
  with pitch 0; it has 122 m of trees ahead, and the log says where the bare hills begin. With `--settle-far` a headless
  run starts counting `--frames` when every clip level reports its ball resident, and labels itself unsettled by state:
  the streamer idle with a level short of its ball. With `--frames`, an exit line (beside the steps line) prints, per
  hit level 0 to 3, the count of ground pixels (hit material `grass` or `soil`), their mean linear luminance before the
  tone map, and the count of fallback pixels (level from an absent finer chunk, not from the distance). The outdoor
  autopilot flies at 10 m/s with the far field on and off.
- **Files touched:** `apps/flythrough/src/cli/outdoor.rs` (the flags), `cli/tests/outdoor.rs`, `toggles/`,
  `hud/modes.rs` (the words), `hud/stats.rs` `memory_rows` (fed by `run/hud_feed.rs`), `run/frame.rs`
  (`print_exit_readings`, the residency's `r_lod`), `streaming.rs`, the settings' rows and the fly-through's
  `render_settings()`, `crates/svet-render/src/shaders/far_walk.wgsl` (the fallback mark), `docs/flythrough.md`.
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
  3. to 6. **The readings** (briefs 8b and 8c; as written in the readings log, "Moved from the plan, 2026-12-05"): the
     open autopilot run (residency per level, live bytes under 0.5 GB, the near latency p95 under 500 ms, each ring's
     under one of its own steps, the streaming timers, the fallback pixels); the horizon view's hit and light passes on
     both adapters; the forest under a low sun; whether far tree shadows survive. The rewrite restates the hit pass's
     line as a ratio to the control (brief 0 read the 3.0 ms line missed with no far field) and the far-tree arms.
     **A longer reach** (owner, 2026-12-06: "even further if we can"; brief 8b): larger radii and a fourth level are
     costed for every profile on the raster's pool, VRAM and the far raster's time per step against the control, and go
     to Phase 9 as the owner's pick. No bar.

### Phase 9: The owner's windowed outdoor flight
- **Owner skill:** human
- **What:** the outdoor fly-through on Linux at 2560 x 1440 under the defaults, aerial perspective on, banner and HUD
  visible, with Phase 7's table at hand. No camera is held and no `--pre-roll-drain` is passed: the still views are the
  owner standing still.
- **The flight:** he looks at the horizon at each switch distance in the `levels` view and shaded; flies slow and 30 m/s
  passes along the terrain watching for seams, popping and shimmer in the band; compares clip normals `gradient` against
  `face` and the seam where the near far normal meets them; flies once at `r_full` 24 against 16 (level 1 then starts at
  134 to 141 m) and once at `r_full` 10 (level 1 from 45 to 51 m with solid canopies: do trees stop wobbling where they
  turn coarse; the backlog's "distant trees" entry is updated at the close). From `--spawn vista --trees forest` and the
  far-tree poses he runs the day from 16:00 through sunset and holds `--sun 10,270`, shaded and in the `levels` view, at
  `--far-rule level` and `volume`, each at `--leaf-fill` 128 and 64. He looks once at each recorded limit of the world
  half (a dig into a cavern, the roof slot, a dig under a tree) from beyond `s_1`, at the sky term on the horizon at
  sunset, and at Rich's fourth level if Phase 8 read it. If Plan 0114's Phases 1 to 3 have merged, the canyon is a
  second scene; nothing waits for it.
- **Files touched:** this plan's log.
- **Done when:** the owner has recorded in the readings log (with the `== owner note` lines read) a verdict on the
  seams, popping and stillness of the far field, the default clip normal mode, whether the outdoor `r_full` default
  stays 16, whether distant forest shadows read at each level band, whether far canopies look too dense or too sparse,
  whether trunks missing under far crowns are visible, the limits above, the fourth level, and the default clip rule
  (`level` or `volume`), which `dev` then sets as the `--far-rule` default and records; ADR-0028's Outcome records it at
  the close.

### Phase 10: The picks as tests
- **Owner skill:** dev
- **What:** the image tests, goldens and bars Phases 1 to 8 name, written now with the values the Phase 9 window
  settled, and the readings they replace cited from the log; the cost per profile table (Portable, Floor, Rich) for
  `docs/nfr/02-frame-budget.md`.
- **Files touched:** the `gpu_*` test files and `golden/` images Phases 1 to 8 name, `docs/plans/logs/0033.md`.
- **Done when:** every image test Phases 1 to 8 name exists, asserts the picked value or the bar the plan states (a bar
  the window moved says so in the log, with the owner's words), and passes in the gpu tier under the lock; each one over
  10 s on lavapipe is `#[ignore = "soak"]` and passes once by name. A test for a mechanism the window dropped is not
  written, and the log names it.

## The render half's direction (architect, 2026-12-01, the owner's go; the pick, 2026-12-06)

Where this section and Phases 1 to 10 disagree, this wins. The render half opened with brief 0, a spike of the two ways
of drawing the clip levels: **A, the marched clipmap** (ADR-0028's render clauses), and **B, the hybrid** (ADR-0095: the
levels meshed and rasterised into a depth prepass that bounds the near march). The arms agreed on 100 % of the far
pixels, stillness tied and time split by pose; the owner picked B in Phase 13. A beam prepass over marched levels (C)
was never built. The options' text, brief 0 as written and what held under every option are in the log.

- **The world's far field does not change with the draw.** Plan 0116's far copies and Plan 0115's blobs write cells into
  the clip chunks. A far tree beyond `s_1` is its envelope's cells, drawn as cubes; the 15 to 60 m wobble of the
  "distant trees" entry lies inside the near field, its arm is Phase 9's flight at `r_full` 10, and no stand-in for that
  band is built here (owner, 2026-11-26).
- **The key light and the hit record.** Phase 6's level tiles are built from the clip chunks' cells on the CPU. Every
  pass after the hit pass reads the hit record and nothing else of the far field.
- **Determinism.** `svet-world` does not change. A mesh is a pure function of one clip chunk's cells; a CPU test pins
  its hash on `PlaneBoxSource`.
- **Brief 0's skeleton** (`ab01cc36` to `a8e4932e`) is static: the levels are generated around the spawn before the
  first frame, with no streamer, behind `--far-draw` (the row `build.far_draw`, `Rebuild`).

### Phase 11: The far field is still (briefs 11a to 11e)
- **Owner skill:** dev
- **What:** the far pixels' still change split into its sources (11a, 11b), the speckle's footprint fade (11c) and a
  filtered normal (11d), all done; then 11e, the window's lead: the far faces keep their light history and look at rest
  as they do in motion.
- **Reading rules, for every comparison from here on:** a far region is taken by distance (`switch_t`), one mask for
  every run; it judges only above 1000 pixels a frame; one cell is run three times and that spread is the margin; a time
  is a ratio to the control of its batch. Runs are on the RTX 3080 Laptop at `--profile high` (the window's machine and
  profile), from `vista` and the forest pose at noon and `--sun 10,270`; the RENOIR at Portable is recorded.
- **Briefs 11a to 11d, done** (tables in the log; 11c's and 11d's text as written is under "Moved from the plan,
  2026-12-06: the window's amendment"). `--far-read` sits behind the `far-read` feature. The jitter carries the share.
  The clip normal (the 3x3x3 occupancy gradient of the hit's level, the face a reading hook) took RTX vista noon from
  28.1 to 19.3 %. 11c: in `color.wgsl` the speckle's amplitude fades by the pixels a voxel spans, at every hit and
  profile; it met the stillness line at every cell and is kept (answer 12). 11d: `plane` behind `look.far_filter`, off
  in every profile, unpicked: Phase 14 deletes it.
- **Brief 11e, the far faces' light history at rest** (the window's lead; the code reading is the log's "Owner window
  lead", the in-window check that contradicts it is in "Phase 13"). `light history far` (`Lighting::light_history_far`:
  a lighting pixel at far weight 1 keeps its history) ended the shimmer at High's half lighting resolution. At a still
  camera the far faces went dark and dotted in 20 to 30 frames, and the menu's `filter` off made them better, where the
  reading predicted no change. Raster only, two commits:
  - **11e-1, the reading.** A flag `--light-history-far on|off` (headless has only `gpu_wobble`'s `hfar` token). At the
    mesa pose (`--source ruins --seed 1 --eye 1525.3,-567.2,-88.6,190,-8 --profile high --far-draw raster`, 2530 x 1378,
    `--settled-start`, 160 frames): the log's five runs, the reference (lighting full, history off) and the control
    (High as shipped). Per run: the far region's changed share (`--far-read still,120`, still and `--pan 0.05`, as 11d
    read it), its mean linear luminance and its high-pass energy (the mean absolute difference from a 3-pixel blur) at
    frame 150, the GPU frame and the light slot. For runs 1 and 2, a difference image and the changed pixels split by
    age (under and from `VARIANCE_AGE`) and by variance (zero or not): where the a-trous filter still acts at rest, and
    whether it darkens. `hfar` at Plan 0098's turn, where the arm left W2 at 35.21 %, is read once. Two drifts are
    fixed: `history_agrees`' comment (the code returns before the position test), and `key_from_store`'s no-history
    clause reads bit 2, so a near face casts no key ray whose mean is never shown.
  - **11e-2, the fix:** one of two arms, each first behind a `LightHooks` bit so one batch reads both; the loser and
    both bits leave in this commit. **(A)** In `atrous.wgsl` `variance`, a pixel at far weight 1 under history bit 2
    takes the 7 x 7 spatial estimate at every age: the filter stays open on a still input. **(B)** Such a pixel skips
    the a-trous filter and shows its own temporal mean. The picked arm becomes `light history far`'s behaviour, and the
    setting turns on in the profiles whose lighting is at half resolution (High; the tree wins). The goldens it moves
    are re-blessed on lavapipe and named.
  - **Plan 0133's Phase 6 lists this arm to go** (`light_history_far`, the history block, `history_agrees`,
    `light_history_at`). If the pick meets its bars the far band's history stays and ADR-0109 takes the exception:
    answer 12's open question.
- **Files touched:** `shaders/{atrous,temporal,shade}.wgsl` (the tree wins), `settings.rs` and the hooks,
  `apps/flythrough/src/cli/`, `run/far_read.rs`, `tests/gpu_far_field.rs`, the moved goldens, `docs/flythrough.md`,
  `docs/plans/logs/0033.md`.
- **Done when** (bar 1, the still camera's bit-equal far hits, passed in 11b):
  2. **The stillness line** (noisy; met by 11c at every RTX cell, vista noon 10.63 against 11.03): with the camera
     still, every far region's changed share is at most the larger of twice level 0's share in the same run and level
     0's share at the low sun from the same pose in the same batch.
  3. 11e-1: `the_light_history_far_flag_parses` (CPU, under 1 s); the log holds the seven runs' table, the split of runs
     1 and 2 and the images under `target/far-11e/`.
  4. **11e's bars** (noisy; one batch on the RTX at High under the lock, the control and the reference run three times,
     their spread the margin). (a) The far region's changed share at the mesa pose, still and at `--pan 0.05`, is at
     most the reference's. (b) The GPU frame is at most 1.10 of the control's (the architect's line, a guess) and under
     the reference's; the light slot is recorded. (c) No darkening: at rest the far region's mean luminance is within 2
     % of the same arm's panning frame, and its high-pass energy at most 1.2 times the panning frame's (the lead's
     stills read equal means at 1.8 times the contrast, so the mean alone passes on the dotted picture).
  5. **The pick is arm A, by the owner's eye (2026-12-06, window 0033b on a scratch build of the tip plus the 11e-2
     hooks: "the fix works and looks good; it does not feel dark").** Arm A read (a) 13.09 still (misses 9.53), (c) mean
     1.163 and high-pass 1.65 (`3b74fd1c`); the owner's window overrides (a) still and (c) for A, and no darkening fix is
     built unless a later window asks. 11e-2 lands A as the default with B and both bits removed; (b) is read and
     recorded, not a stop. **This blocks the first showcase video** (backlog "Showcase videos"). The rule below stood
     before the window: the arm that meets (a) to (c); if both do, the one whose (c) is nearer the panning frame, B on a tie
     (it skips work). If neither does, stop for the architect: full lighting at High is the fallback (the window read 45
     ms of GPU at native, 22.6 fps), and it is the owner's question.
  6. `a_far_face_at_rest_keeps_the_open_filters_picture` (`gpu_far_field.rs`, about 15 s on lavapipe, an estimate; over
     10 s it is born `#[ignore = "soak"]` beside a smaller gated variant): on a stepped slope past the far normal's band
     with the history on and a still camera, the far region's high-pass energy at frame 40 is at most 1.2 times its
     value at frame 3 (every age under `VARIANCE_AGE`), and with the history off the frame is bit-equal to the one
     before the brief.
  7. Phase 1's bars 1 to 3 hold; every golden not named as moved holds.

### Phase 12: What the window needed: the canyon, a live arm switch, the reach (brief 12, done)
- **Owner skill:** dev
- **What:** the far field under `--source ruins`, the arm switched in the window without a restart, and the static
  levels' reach on screen. The phase as written is in the log.
- **What stands:** the ruins source's `coarse_chunk` and its levels over the canyon's heights; the menu's `far field`
  entry (group `Look`); the static placement's radii 28, 24, 22 at High for a reach of 1024 voxels from the spawn, the
  banner's `static, reach 100 m` and `out of reach` (brief 4a removes both with the placement).
- **Files touched:** `apps/flythrough/src/setup.rs`, `run/far.rs`, `toggles/`, `hud/modes.rs`,
  `apps/flythrough/tests/gpu_far_field.rs`.
- **Done when** (met; the log has the readings): `the_far_field_banner_names_the_arm` (CPU) and
  `the_canyon_has_a_far_field_under_both_arms` (`gpu_far_field.rs`: the arms' `t` agree within a cell on 99.83 % of the
  far pixels) pass; the stills are under `target/far-p12/`.

- **Brief 11f, the seam between the full and the coarse radius (owner window 0033b, 2026-12-06; blocks the video).**
  A line of bright dots traces the border where full voxels end and level 1 begins, and moves with the camera (stills:
  `~/Work/svet-live-archive/owner-stills/plan-0033/lod-seam-13..16.png`). The owner: the levels may differ, "but they
  should dissolve into each other with ease, so no border is visible". **The code reading (architect; the log's "Brief
  11f: the seam, a code reading"), not yet a measurement:** the seam is the sphere `|p - eye| = switch_t.x` (864 voxels
  at `r_full` 16), where `march` ends (`near_limit`) and `far_raster.wgsl` discards every nearer fragment. A level-1
  cell is 2 voxels under `MipRule::Half`, so its face stands up to a cell in front of the voxels': there the near walk
  has ended, the far front face is discarded, and the pass (no culling) hands the hit pass the mesa's back face, sunlit:
  a dot. Around the dots the line is the switch of everything at one radius: cell size, normal, and light (the store
  near, the column horizon far). Raster only, three commits; no setting and no flag is added.
  - **11f-1, the reading (dev, first; no mechanism before it).** Under `far-read`, `--far-read seam,FROM` at the
    owner's pose (`--source ruins --seed 1 --profile high --far-draw raster`, eye 1063.9,-627.2,-121.2, the yaw and
    pitch that frame lod-seam-13's mesa, recorded; noon as the stills; `--settled-start`, 16 frames, 2555 x 1403):
    per frame, the **leaks** (pixels whose adopted far record is a back face: the record's face sign against the
    ray), the leaks' `t` less `switch_t.x`, the count of leaks within 3 pixels of a level-0 hit, and the strip
    table (hits by `t` in 8 bins of 16 voxels each side of `switch_t.x`: share at level 1, mean luminance, high-pass
    energy as 11e-1 reads it). **If the leaks are under 100 a frame or do not lie on the stills' line, stop for the
    architect:** the cause is elsewhere (the log lists the next suspects).
  - **11f-2, no hole.** The raster keeps a level-1 fragment from `switch_t.x - BAND - 16` voxels (`visible` by the same
    distance) and the hit pass adopts the record wherever the near walk missed, at any `t`. The pass culls back faces
    (the `-` faces' winding turned in `vs`), so a hole can only show what lies behind, never an inside.
  - **11f-3, the dissolve: the cells turn by hash, the light changes by distance, never both in one place.** `BAND` =
    128 and `RAMP` = 128 voxels, in the far uniform's spare words (both 0 in the native-scale goldens' tests). The
    review behind it is the log's "Brief 11f-3 reviewed". Three rules:
    1. **A cell turns by its own hash.** A near hit whose level-1 cell `c = hit voxel >> 1` has its centre at `t_c`
       in `[s - BAND, s)` from the eye, and whose pixel holds a far record, becomes that record when `hash(c) < (t_c -
       (s - BAND)) / BAND`. The weight is the cell centre's, not the hit's `t`: every pixel of a cell agrees under
       the jitter, and on a monotone approach a cell turns once.
    2. **Only the cell changes at a turn.** At `t < s` a far record is lit as the near face beside it: it reads the
       store (`reads_store` by distance, not by level; a store cell is 4 or 8 voxels, coarser than the level-1 cell),
       casts no key or sky ray and keeps no light history. A pixel that changes cell under the jitter (a cell is 1.5
       to 3 pixels at `s`) then changes no light path, and the half-resolution light may read either cell's record.
    3. **The light's source changes past the band, by distance alone.** Over `[s, s + RAMP)` a far record's key
       visibility, sky visibility and bounce mix from the store's (record or chain) to the far estimate's by
       `(t - s) / RAMP`, as `temporal.wgsl` mixes the key by the far normal's weight; past it the far light as shipped.

    **Read first, with 11f-1's rig (no bar):** per bin over `[s - BAND, s + RAMP)`, the share of hits the store
    answers by record, by chain and not at all, and the band's near hits whose pixel holds no far record (thin things
    level 1 drops: they stay whole to `s`). **Stop for the architect** if the store leaves over 1 % of a ramp bin
    unanswered (the ramp then moves inside `s`, which costs full-voxel reach: the owner's call). **Levers the tone bar
    may ask for, each only on its attribution** (the light hooks hold the far normal, material and key): the normal,
    then both levels' shading normal in the band is the voxel gradient mixed to the clip normal by the band's weight;
    the colour, then the speckle fades by the voxel's footprint at both levels; anything else stops for the architect.
    **Not built unless the window asks:** a screen-anchored dither, the same band at levels 2 and 3, a miss adopted
    at a turned cell with no far record.
  - **Files touched:** `shaders/{far_raster,far_walk,hit,hitrec,shade,temporal}.wgsl`, `frame/far_field.rs`,
    `run/{far,far_read,far_seam}.rs`, `tests/gpu_far_field.rs`, the far goldens that move (named),
    `docs/flythrough.md`, the log.
  - **Done when** (3 to 9 read by `--far-read seam` at the pose, RTX 3080 Laptop at High; lines marked a guess are
    the architect's, from contrast thresholds, and the window overrides them):
    1. 11f-1's table is in the log, the stills under `target/far-11f/`.
    2. **No leak (exact):** at the pose, in each of the 16 frames, 0 pixels adopt a back-face record; and
       `the_seam_has_no_hole` (`gpu_far_field.rs`, about 10 s on lavapipe, an estimate): on a 1-in-4 slope with a
       box behind it, `r_full` 4, every pixel under the horizon is a hit, none is a back face, and each hit lies
       within one level-1 cell of the analytic surface, with `BAND` 0 and 64.
    3. **The dissolve (the predicate exact, the shares a property):** in each of 16 jittered frames every level-0 hit
       in the band lies in a cell the predicate keeps (recomputed on the CPU from the hit's voxel and the eye); with
       the jitter off no pixel changes level between frames; over the 8 bins the share at level 1 rises bin to bin,
       from at most 0.25 to at least 0.75, 0 before the band and 1 past `s`. `the_seam_has_no_hole` asserts the first.
    4. **No bright line (noisy, the control is in the frame):** pixels over 3 times their 5 x 5 median luminance, per
       1000 pixels, in the strip `[s - BAND - 16, s + 16)` are at most 1.5 times the same count in `[s + 16, s + BAND
       + 48)`; 11f-1 reads both before.
    5. **One tone in the stipple (noisy; the hash draws both samples from one surface):** in each of the band's six
       middle bins holding 1000 pixels of each level, mean luminance at level 1 over level 0 is within 0.03 of 1 (a
       guess), as shipped and with `--light-hooks keyoff` (the shadow's fill alone). The control is the level-0
       pixels split by a second hash bit; where it is over 0.01 off 1, the line is 3 times it.
    6. **The band is as still as its sides (noisy):** at rest, the band's share of pixels changing by over 2/255
       between frames is at most 1.25 times the larger of `[s - 2 BAND, s - BAND)`'s and `[s + RAMP, s + RAMP +
       BAND)`'s, three runs; the far light history holds no band pixel (exact: 0 band pixels with a history age).
    7. **The ramp's step (noisy, a stop not a tune):** the strip `[s, s + RAMP)`'s mean luminance with `RAMP` at 1
       (the far estimate) over its mean with `RAMP` past the reach (the store), as shipped and with `keyoff`: each
       within 0.05 of 1 (a guess). Over it, stop for the architect with the table: the bias is a brief of its
       own, not a wider ramp (read 1.038 and 1.266: brief 11g, which this bar is re-read after).
    8. **In motion (noisy):** on an approach of 0.5 voxels a frame over 256 frames that ends at the pose, and under
       `--pan 0.05`, bar 6's ratio holds at 1.25 and bar 4's at 1.5 in every frame, not in the mean; the stills of
       frames 64, 128 and 192 and the difference image go to `target/far-11f/`. The path is a camera path file.
    9. Bar 2 holds with the band counted as a far region. The hit, far-raster, light and temporal slots are each at
       most 1.05 of the control's in one batch (a guess: no pass or target is added, the band casts fewer rays); the
       RENOIR at Portable is recorded.
    10. **The owner's window** (human): at the pose, still, on a slow approach and a pan; at walking height over
       open ground, where the band is a few pixels tall; and at the forest pose. No line, no dots, no grain band.
- **Brief 11g, one sky estimate and the detail across `s` (architect, 2026-12-06; after 11f-3's rules 1 and 2, before
  its rule 3 and bars 3 to 10).** Two parts, each with its own bars: **A** the sky light's tone, **B** the detail's
  edge. The reading behind both is the log's "Brief 11g: the two sky estimates, a reading".
  **A, the cause (code and a CPU integration; the split at the pose is A-1):** no factor is missing. Both estimates
  count cosine-weighted rays that reach the sky and colour the share by `sky_open_by_normal`. The frame's ray at
  far-normal weight 1 leaves the hit lifted one voxel about the shading normal: it lights the slope. The bake's
  leaves each cube face about the face's axis: it lights the staircase, and `sky_baked_term` mixes the directions
  by the gradient's squared components. On a one-voxel staircase under a uniform sky the rays read 1.00 of the
  store's mix on the flat and on a wall, 1.06 at 10 degrees, 1.22 at 30, 1.33 at 45; the lifted ray is the smooth
  slope's `(1 + c) / 2` to 0.5 %. **The record is the wrong one:** a slope of 10 cm voxels is a slope (ADR-0070's
  outcome; the key light shades by the same normal). 11e-2's "0.43 of the record's" compared the rays with the
  reset pair's seed at far hits, the column's binary answer, not a record: both signs stand.
  **B, the cause (11f-3's logs re-read):** on the same level-1 pixels of `[s, s + 128)` the store's light holds
  1.6 to 1.7 times the far estimate's relative high-pass with `keyoff` (0.036 to 0.038 against 0.021 to 0.028) and
  1.4 times as shipped; its share of pixels changing frame to frame is 0.05 against 0.01. With the rays' sky term
  at the store's pixels (`skyalways`) the store's side reads 0.021. Inside the band the relative high-pass does
  not follow the level-1 share (0.044 at 6 %, 0.042 at 94 %). So the edge in the owner's still
  (`live/verdicts/0033c-seam-after-11f3.png`) is the light's switch at `s`, not the cells': in shade it is the
  record's mix (a tread reads twice a riser, so the gradient's wobble is grain), in the sun the key's source too
  (a per-face record against the column horizon). The speckle and the grain are one function of the voxel and
  its footprint at both levels; the detail shell ends at the far-normal band, far inside `s`; the clip normal is
  the same gradient over cells of 2 voxels and turns with the cell, by hash.
  - **A-1, the face estimate on the stairs (dev, first; rewritten 2026-12-06).** The pose's face runs measured no
    ray and no record: `--far-normal 0,0.01` puts every in-view chunk in the queue's near band (nothing bakes past
    the pre-roll: sky record 0 in the strip) and, under the far light history, leaves no pixel a history, so
    `g-rays-face` is the column prior and the `g-store-face*` runs the no-record chain (the log, "A-1 re-read").
    No pose run changes `--far-normal`. The split is read on `gpu_sun/slope.rs`'s open stairs instead, on lavapipe,
    with the five shader files A-2 changed checked out from `dfb7bea0` over the tree and restored after (nothing
    committed; the rig's look is face normals, no lift, there): the record frame under `SkyNormal::Face` against
    the rays, per stair and class, and the record frame's default read. **Stop for the architect** unless record
    over rays under `Face` is within 0.05 of 1 in all four classes (one estimate drawn twice; a guess from the CPU
    table: treads 0.78 and 0.87 of `pi`, risers a half). The default read's mean over the tip's record is logged
    (a guess: 0.75 at 1 in 1, 0.84 at 1 in 2).
  - **A-2, the bake draws the frame's ray.** One function, `sky_ray` (`light.wgsl`), serves `bake_round` and
    `sky_visibility_sample`: origin `shadow_origin(p, nf) + g * LIFT` with the origin cell skipped, direction
    `cosine_direction(g, ..)`, open above the horizon by `sky_ray_open`. `g` is the face's 27-count gradient
    normal (`nf` where it vanishes), once per entry in the bake; a clip level's hit keeps its clip normal, an
    entity's or a field's `rec.n` and no lift. The light pass takes it at every distance, so a stale ring's ray and
    its record are one estimate. The read, the record's layout, the counts, the cap and the key ray stay.
  - **B-1, the detail's reading after A-2 (dev; no bar).** The strip table of 11f-3's bar 7 again: relative
    high-pass (high-pass over mean) and changing share per bin, store and far estimate, `keyoff` and as shipped.
    Expected (a guess): with `keyoff` the store's falls to the far's; as shipped a rest stays, the key's.
  - **B-2 is 11f-3's rule 3, unchanged:** the light's source mixes over `[s, s + RAMP)`, which ramps the key's
    detail with its tone. No ramp of the normal or the cells is added: the hash turns them, and no reading puts a
    step there. **Not built unless B's bars miss after rule 3:** the store's sky and key terms pooled as the far's
    are at far weight 1 (the a-trous takes the pair's term, the store's part passes around it); it costs filter
    taps on every store pixel past the far-normal band and is the architect's call on B-1's table.
  - **Files touched:** `shaders/{light,bake,sky_light,shade}.wgsl`, `bake/job_loop.rs` only if `g` is computed on
    the CPU, `tests/gpu_bake.rs`, `crates/svet-render/tests/gpu_sun/`, the goldens that move, the log.
  - **Done when** (A: 1 to 6; B: 7 and 8; the pose's bars on the RTX 3080 Laptop at High, fixed exposure):
    1. A-1's table is in the log and its stop rule passed.
    2. **A slope's record reads its slope (noisy by rays; `a_stairs_record_reads_its_slope`, `gpu_bake.rs`, about
       20 s on lavapipe, an estimate):** under `Sky::uniform(1.0)`, one-voxel staircases of 1 in 1 and 1 in 2 in
       the open, baked at the default settings: the stored sky term's mean over the treads' pixels and over the
       risers' pixels is each within 3 % of the reference, and the reference within 5 % of `pi (1 + c) / 2` (a
       guess: the gradient is not the slope's normal to the digit). The reference is the same pixels' term from
       the rays alone (`sky_ray_always`, no bake, the ray count at its cap, 64 frames' mean).
    3. **Shadowed faces (noisy; restated 2026-12-06: pixels are picked by place, never by the reference's value):**
       on the roofed 1 in 1, per class, in bins of 8 voxels (a cell) along the axis across the roof's edge: the
       record's mean over the whole view is within 3 % of the rays', and each bin's record lies within the range of
       the rays' means of that bin and its two neighbours, widened by 0.03 of the open value (the record is the
       rays' profile at the store's footprint: a cell's mean, bilinear). The table goes to the log; a miss stops for
       the architect (the cap, the column rule under the roof, `g` once an entry), not for two visibilities.
    4. **The flat cases hold (exact as today):** `the_open_floor_reads_pi_under_a_uniform_sky`, the open wall's
       `pi / 2`, the closed boxes' 0, `the_sky_term_switches_without_a_dip`, unchanged and passing.
    5. **At the pose (noisy; the control repeats to 0.2 %):** the store's strip over the `skyalways` strip is
       within 0.03 of 1 in `[s - 128, s)` and in `[s, s + 128)` as shipped (sunlit); `keyoff` (shadow's fill) is
       read and logged, not a stop (restated 2026-12-06: 1.095 / 1.064 read, the residue goes to the window). 11f-3's bar 7 is re-read beside it; over 0.05 with `keyoff` it returns to the architect with
       the table, the rest being the far estimate's own. A pose run counts only where its
       `far read seam store` rows read the sky by record at 0.99 or more in every strip bin.
    6. **Cost (noisy, one batch against the parent commit; guesses):** the light and temporal slots within 1.03 of
       the control's on the RTX at High and the RENOIR at Portable (no pass, binding or store read is added); the
       bake's ns a sample within 1.05 (2.1 on the RTX in 11f-3's run), else `g` moves to the lister. No VRAM.
    7. **B, no texture edge at `s` (noisy; after rule 3):** the relative high-pass of each bin of `[s - 32, s +
       RAMP)` is within 1.15 of the bin before it, `keyoff` and as shipped (a guess; the control is the same ratio
       over `[s - 128, s - 32)`, and where that is over 1.10 the line is 1.05 times it).
    8. **B, as still on both sides (noisy):** the changing share over `[s, s + RAMP)` at most 1.25 times `[s - 128,
       s)`'s, as 11f-3's bar 6 counts it. Then 11f-3's bar 10, the owner's window, judges A and B together.
  - **Goldens that move, and why that is right.** Every golden with a baked sky on a face that is not flat:
    `gpu_outdoor_golden`'s scenes, the sky scenes of `gpu_golden` and `gpu_bloom_golden`,
    `a_small_far_staircase_reads_the_mix_and_matches_its_golden`, the far goldens with store faces in view; the
    README's outdoor shots go to the backlog's list at the close. Slopes and stairs brighten by 1.06 to 1.39 in
    the sky's part, flat floors and plain walls hold, and within a voxel of a concave edge the contact shade
    softens (the lift): right for a slope, a judgment at a wall's foot, which the window looks at. A golden with
    no sky does not move (exact). Re-blessed on lavapipe, each named with its mean's change in the log.
  - **Removes:** the bake's and the light pass's own sky-ray code (one function replaces two); no flag, setting
    or record word is added. `SkyNormal::Face` and the direction mix both read the new record correctly; A-2
    reads the two (mean and high-pass at the pose), and the unpicked one leaves with its row and flag in Phase
    14. **Not done:** the no-record chain's graded horizon stays a face estimate (its step at a landing is
    read); the far key's 0.964; two visibilities a direction (the fallback if the window misses the contact
    shade).

### Phase 13: The owner picked the arm in a window (done, 2026-12-06)
- **Owner skill:** human
- **What:** the owner's window on the dev box (RTX 3080 Laptop, Linux, `--profile high`, 2530 x 1378 native): the
  canyon, its overlook, Plan 0134's mesa, the hills and the forest at a low sun. His words, the session's notes and the
  stills (`live/verdicts/`) are in the log ("Phase 13: the owner's window").
- **The verdicts:**
  1. **The arm is the raster.** Near quality is the same under `off`, `march` and `raster`, and the raster drew the
     furthest. Answer 8 again: raster in every profile, the march deleted ("yes").
  2. **`far_filter plane` goes:** it "doesn't change situation with shimmer, what is better for performance is right"
     (the hit slot at 1.05 to 1.10 of `off`'s, 11d's log); "plane fine" on the hills.
  3. **The speckle fade stays, its hook goes:** "not much of a change really", then kept (through the orchestrator).
  4. **Full lighting at High stops the shimmer** at 22.6 fps (GPU 45 ms, light 6.93 ms): the fallback, not the pick.
  5. **The lead:** `light history far` stops the shimmer too; moving, the picture is good; stopped, it goes dark and
     dotted. Far faces at rest should look like the moving picture: yes. Brief 11e.
  6. **The loader** sits at 100 % for 5 to 7 s while the levels generate (brief 14b). **Past the reach** the static
     levels leave black voids (brief 4a's bar 7, at his pose). **He wants a reach past 100 m** (Budgets; brief 8b's
     costing).
  7. **Not judged here:** the void band per arm (run 2: "no significant difference"), the reference photos. The hills at
     a low sun under the raster are a README image after the merge, and the near slopes' dotted rows under full lighting
     are logged: both are in `docs/backlog.md`.
- **Files touched:** this plan's log.
- **Done when** (met): the readings log holds the owner's words on the arm, answer 8, the normal's filter, the speckle
  fade, High's lighting resolution and whether the far field is still enough.

### Phase 14: The march, the `plane` filter and the fade's hook are deleted
- **Owner skill:** dev
- **What:** everything the window did not pick leaves in one phase after brief 11e, before any later brief builds on the
  skeleton, and the over-cap state ends. The architect then marks ADR-0095 (answer 8's Rich clause withdrawn) and runs
  the one rewrite.
- **The march:** `shaders/far_walk.wgsl`, its hooks in `walk.wgsl` and `field_walk.wgsl`, the clip records, slots and
  level tables the march alone reads in `gpu_world/far.rs`, `upload_far`'s march half. An estimate from the files at
  `a8e4932e`: about 400 lines out, 220 of them WGSL; 374.5 MiB on the canyon at High (Phase 12).
- **Its switches:** `build.far_draw` and `--far-draw` drop to `on|off`, the menu's `far field` entry and the banner's
  words with them; `--far-read`'s `agree` and `split` readings go, and `still` stays behind its feature for Phases 7 and
  10.
- **The `plane` filter, whole:** the row `look.far_filter` and `FarFilter`, the `far filter` pass in `composite.wgsl`,
  its menu entry and banner word, `--far-read`'s `plane` source and value, its two tests. About 250 lines (11d's guess).
- **The fade's hook:** `LightHooks::speckle_full` and `--light-hooks specklefull`; the fade stays.
  `a_voxel_under_a_pixel_takes_the_speckles_mean` keeps its first half, and its second reads the rows whose voxels span
  3 pixels or more against the material's two speckle extremes within 1/255 (the tree wins on the form).
- **What 11e left:** `far_light_wide` (Plan 0098's unpicked arm) if 11e's arm is a default; if 11e stopped, nothing of
  the light history is touched here.
- **Files touched:** the files above, `apps/flythrough/src/run/far.rs`, `run/far_read.rs`, `cli/`, `toggles/`,
  `hud/modes.rs`, the settings rows, `tests/{gpu_far_field,gpu_color_golden}.rs`, `docs/flythrough.md`.
- **Done when:** no name of the deleted code is left in `crates/` or `apps/` (`far_walk`, `FarFilter`, `far_filter`,
  `speckle_full`, `specklefull`; a grep in the log); `node scripts/check-budgets.mjs` exits 0, or the log names each cap
  still over with its count, for the close's raise (five were over at `a3bb7ecd`); the log holds the counts before and
  after and the net lines against the estimates; Phase 1's bars 1 to 3, Phase 11's bar 1 and Phase 12's bar 2 (as a hit
  of level 1 or more under the raster) pass (`gpu_far_field`, `gpu_bake`); every existing golden holds with the far
  field off. The lane may merge into main from here.

### Brief 14b: The far field's generation is a start-up stage
- **Owner skill:** dev
- **What:** the loading bar counts the far levels' generation and meshing, so it no longer sits at 100 % while they run.
  After Phase 14 and the lane's merge of main (Plan 0129's `svet_runtime::startup`).
- **Mechanism:** a stage in `svet_runtime::startup::Stage`'s list when the far field is on, between the near residency
  and the pre-roll, whose units are the placement's clip chunks generated and meshed; the fly-through's `generate_far`
  and `upload_far` report into it. Brief 4a keeps the stage when the levels stream: its units are the levels' first
  balls.
- **Files touched:** `crates/svet-runtime/src/startup.rs`, `apps/flythrough/src/{setup.rs,run/loading.rs,run/far.rs}`
  (the tree wins), `docs/plans/logs/0033.md`.
- **Done when:** `the_far_stage_is_listed_and_counted` (`svet-runtime`, CPU, under 1 s): with the far field on the list
  holds the stage and the progress is under 1 until its last unit is set; with it off the list is today's. A headless
  canyon run at High prints the stage's time beside the others, and the log holds the bar's value against time: its last
  value before the first world frame is shown for at most 0.5 s (noisy; a property of one run, read three times).

### Briefs 1b to 8 on the raster

| brief | how it reads |
|---|---|
| 1b | as written for the skeleton; no clip record or slot is built; brief 0's mesher, pool and pass are its commit; bars 1 to 3 and 6 read on the raster record |
| 4a | the vertex pool in place of the clip records and slots: bins, ADR-0013's reservation, three scrolling level windows whose entries name a clip chunk's quad range; a `Cells` clip chunk meshed on the worker that generated it beside its slot image, re-meshed at an overlay patch; the sync order as written; `clip_switch` live; bar 7 |
| 4b | the ring rule per clip chunk (a level's chunk is drawn where the finer level's ball does not guarantee it: the same `s_k`, by chunk), the far limit as the far clip plane, frustum culling per clip chunk, the `levels` view from the record; the clip normal as 11b built it; the band is replaced by the ring's edge, and a per-chunk fade is a lever brief 7 reads, not built first |
| 6 | as written: the level tiles from the clip chunks' cells, the horizon's 7 more steps; the tiles are written from the `ClipChunk` when its mesh is uploaded, not from a record |
| 7 | as written with the arms renamed: the ring's hard edge against a per-chunk fade; MSAA 4x on the prepass against none |
| 8a to 8c, 9, 10 | as written; 8c's `--view steps` reads the near march alone; 8b costs the longer reach; Phase 9 adds the ring's edge in flight to what the owner watches |

The Budgets table's "§2 Primary rays" row reads the hit pass as brief 0 defines it (raster plus march), and "§3 World in
VRAM, live" reads the vertex pool. ADR-0095 is accepted at the close and ADR-0028's render clauses are superseded by it.

## Data shapes

- **Hit flags:** two bits hold the hit's level (0 near, 1 to 3 clip), read by `reads_store` and by the `levels` view;
  the fallback mark of Phase 8 takes one more.

## What Plans 0034 to 0037 may rely on

- A primary hit beyond the near sphere is an ordinary hit record: `t` up to the far limit (10 240 voxels at the
  defaults), a normal, a material, and its level (0 to 3) in the hit flags. A primary miss means nothing within the far
  limit.
- A clip hit reads no baked store and carries emissive 0; its sky term is `E_sky(n)` unoccluded; it takes the direct
  terms as any hit does.
- The key light is occluded by far-field geometry through the column horizon over the levels, where a far face already
  takes its key light, before any history. No lighting ray walks the far field.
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
| §3 World in VRAM, live | 3 GB; this plan's bar 0.5 GB | census: 0.135 GB hills, 0.156 to 0.161 GB forest for three levels with records (26 MB reserved) and tables (1.2 MB); plus 27 MB of level column maps (arithmetic); a forest over every surface clip chunk would add about 0.13 GB (arithmetic) | the outdoor autopilot's live bytes, both adapters (brief 8b) |
| §3 World in RAM | 4 GB | census: 0.157 to 0.176 GB; overlay bounded by edited chunks | `StreamStats`; `VmHWM` in the flight |
| §5 Generation throughput | near face 3.3e8 voxels/s at 10 m/s | hills: 0.28 to 0.51 of a worker for the three faces (loaded); the forest under the sampled arm: brief 2c's readings in the log | brief 8b: cells/s/worker and busy share, quiet |
| §5 Residency latency | 500 ms p95 near | unchanged near; ring p95 under 1.28, 2.56, 5.12 s by level (bars) | brief 8b's autopilot, far field on |
| §2 Primary rays | 3.0 ms | outdoor horizon view, far field on: under 3.0 ms on the NVIDIA card (bar, a guess; +0.3 to 1.0 ms over off); iGPU recorded | brief 0, then brief 8b: timestamps, median of the last 30 of 300 frames, quiet box, both adapters |
| §2 Lighting | 4.0 ms at Floor | the horizon's 7 more steps a far pixel; no projection | brief 8b, at 45 and 10 degrees, both adapters |
| §2 Primary rays, lighting and frame, forest at low sun | 3.0 ms; 4.0 ms; 16.6 ms | no projection | brief 8c's configurations per adapter; no bar |
| §2 Streaming line (render thread) | 1.0 ms (a recorded miss) | clip syncs add uploads of surface clip chunks and table entries; no projection | brief 8b's timers, beside off |
| §2 Frame per profile | Portable 33.3 ms at 720p; Rich 16.6 ms on the RTX 3080 Laptop | Portable: two levels to 512 m; Floor: three to 1 km; Rich: a fourth to about 2 km, a candidate | Phase 8 on the RTX; Phase 10's table |
| §7 Time to first frame | 3 s (proposal; already missed) | clip generation starts under the light pre-roll; the delta is read | brief 8b, far field on against off |
| §7 Gate wall time | 12 min (proposal) | this plan's gated tests add about 3 minutes on lavapipe by the estimates above | `node scripts/test-times.mjs` on the tip's gate log |

The RTX forest's frame is 8.3 ms wall while the view bakes and the RENOIR's 24 ms of its 33.3 at Portable, so the slow
adapter fits only at the low end: Portable's two levels are the lever.

**The raster's VRAM is the far field's whole budget once the march is gone** (Phase 12, RTX at High, radii 28, 24, 22):
229.1 MiB on the canyon and 137.8 MiB on `vista`, against 603.7 and 357.3 with both arms. The 374.5 MiB the march held
on the canyon is what a longer reach may spend (the owner, Phase 13); brief 8b costs it.

## Risks & open questions

- **Sub-pixel cells under the default frame** are the plan's main risk against the owner's priority: a clip cell is 1.6
  px at best and half a pixel at each level's end, and the band changes a pixel's level frame to frame by design.
  Brief 0 read it (13 to 24 % of far pixels change a frame under either arm); Phase 11 is the fix and Phase 7 re-reads.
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
- **More than three levels at Floor, or a horizon beyond 1024 m.** The overlay uses the three `ChunkMips` levels; deeper
  levels need deeper mips. Rich's fourth level is read as a candidate only (Phase 8); a fifth is Plan 0123's
  prerequisite plan, not this one.
- **CPU queries, raycasts or collision against clip levels**, and edits beyond `r_full`.

## What this removes

- **Phase 14, after the owner's window:** the march whole (about 400 code lines, 220 of them WGSL; 374.5 MiB on the
  canyon), `--far-draw` and `build.far_draw` cut to two values, `--far-read`'s `agree` and `split`; the `plane` filter
  whole (`look.far_filter`, its pass, entry and tests, about 250 lines); the speckle fade's hook; `far_light_wide` if
  11e's arm is a default. **Brief 11e:** the arm its reading does not pick and both reading bits, in its own commit.
- **Brief 11a:** `--far-read` left the default testbed for a cargo feature.
- **Brief 4a:** brief 0's static placement (`upload_far`'s one-shot path, `generate_far`) and Phase 12's reach words,
  when the levels stream.
- **Phase 7's stop rule and first reading,** taken by Phase 11.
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
8. **2026-12-01 (owner).** The go for the render half with brief 0, both arms. Under B the Rich profile was to keep the
   clip bricks for a traced ray: withdrawn by answer 12. MSAA 4x is read as an arm.
9. **2026-12-04 (owner).** One rewrite of this plan after the pick.
10. **2026-12-05 (owner).** Brief 0's pick rules fired on noise and are set aside; both arms went to a window of their
    own (Phase 13), so only the picked arm gets briefs 1b to 8. (Answers 8 to 10 as written are in the log.)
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
| 2026-12-06 | owner, orchestrator | 11 | Window 0033b: arm A is the owner's pick by eye (bars (a) still and (c) overridden); brief 11f (new): the full and coarse radius dissolve with no seam. Both block the first video. |
| 2026-12-06 | architect | 11 (brief 11f) | The seam read in the code: a hole between the near walk's end and the raster's discard, and one hard radius for cells, normal and light. 11f-1 reads the leaks, 11f-2 closes the hole, 11f-3 dissolves the switch over 128 voxels by the surface cell's hash; exact and in-frame bars. |
| 2026-12-06 | architect (independent review) | 11 (brief 11f-3) | The dissolve reviewed: the hash turns cells only, by the cell centre's distance; a far record inside `s` reads the store, so the stipple holds one light and no history; the light's source ramps over 128 voxels past `s`; bars for the stipple's tone, the band at rest, the ramp's step and an approach. |
| 2026-12-06 | architect | 11 (brief 11g, new) | Bar 7's stop read: the sky rays light the slope (lifted, about the shading normal), the record the staircase (per face, mixed by squared components), 1.06 to 1.39 apart on slopes; the bake draws the frame's ray (part A, 3 % bars). The texture edge at `s` is the light's switch, not the cells' (part B: read after A, carried by 11f-3's rule 3). |
| 2026-12-06 | architect | 11 (brief 11g: A-1, bar 3) | A-1's 3.354 read: the face runs baked nothing and kept no history (`--far-normal 0,0.01`), so they compared the column prior with the no-record chain; the cause stands on the valid runs. A-1 moves to the stairs rig on the parent's shaders; bar 3 picks pixels by place, not by the reference's value; A-2 stands. |
| 2026-12-06 | orchestrator, on the recommendation (owner's merge-on-recommended rule) | 11 (brief 11g: A-1) | A-1 on the stairs (787d39e0): treads pass under `Face` (1.007, 1.003); risers read 0.898 / 0.891, the record an open wall's pi/2 and the old frame's rays 0.555 pi because the frame's ray already draws about the shading (gradient) normal with the lift, the very difference 11g names. A-1 is read as **passed** (the record is a faithful face estimate; the gap is the normal), and A-2 at the tip agrees 0.981 to 1.001 in all four classes. The dev proceeds to bar 3 by place, bars 2 to 4 and the goldens; the architect may revisit. |
| 2026-12-06 | orchestrator, overnight (owner away until the window) | 11 (brief 11g: bar 5) | Bar 5 at the pose (116e48ad): as shipped holds (1.016, 1.019); `keyoff` read 1.095 / 1.064 and becomes a logged reading, not a stop, since 11f-3's bar 7 now holds (0.957) and the owner judges the seam by eye; bar 6, B-1, rule 3 and the window prep go on. The weekly review's question 4 asks the owner whether look readings after a pick stop at all. |

## Implementation log

> Written by `dev`: one row per brief as its commit lands, then the close block. **The phases above are the contract.
> This section records what happened.** Observations, never conclusions: no pass list, no self-assessment. Deviations
> and unmet done-whens are **always** disclosed. Readings, gate counts, attempts, notes and resume notes go to the
> readings log.

Readings, gate counts, attempts and the notes on briefs 1a to 5: [logs/0033.md](logs/0033.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1a: the world half of the skeleton | dev | done; deviations in the log's notes | 60870431 |
| 2a: the outdoor source's coarse path | dev | stopped: bar 1 fails on the caverns, bars 2 and 3 pass; deviations in the log's notes | 784aeed5 |
| 2a': the rest of brief 2a | dev | stopped: bar 1c fails at level 1 (2 cells in the tunnel's roof slot); bars 1 (gate, wide), 1b, 2 (gate, wide), 5b pass; deviations in the log's notes | 04a86a57, e7689f1c, 8487d754 |
| 2a'': the point sample asserted and the top cell grass | dev | done; deviations in the log's notes | 76851b58, 4e1f454e |
| 2b: the census | dev | done: readings only (logs/0033.md); deviations in the log's notes | b385cc35 |
| 2c: the sampled tree arm, the rock bound, the census by CPU time (architect, 2026-11-26) | dev | done: readings in logs/0033.md; no stop; deviations in the log's notes | cec8488f, bcaa6325, b9877bd7, ae5b1c95 |
| 3: Clip residency on the streamer (after the merge of main, adb4252f) | dev | done: bars 1 to 5 pass; bar 6 read (logs/0033.md); deviations in the log's notes | b7c1f022 |
| 5: Edits fold into the far field, and the sampled default (orchestrator, 2026-11-27) | dev | done: both bars pass, Phase 3's pinned hash unchanged; deviations in the log's notes | committed with this row |
| 0: the spike, march against raster (2026-12-01) | dev | stopped for the architect: readings in logs/0033.md; agreement 100 %; the pick rules' letter gives the fallback on two few-pixel regions; deviations in the log | ab01cc36, 5d433974, 5524ba0e, a8e4932e |
| 11a: the stillness split, both arms | dev | done: every cell read on both adapters (logs/0033.md); the jitter carries the share, the clip normal its largest named source; a residual at High unsplit; deviations in the log | committed with this row |
| 11b: the stillness levers, both arms | dev | stopped for the architect: the clip normal built (far share at noon 28 to 19 %); bar 2 missed at noon; what is left is the colour speckle, the lighting resolution, the normal's remainder; 11a's residual was a rig fault (logs/0033.md) | committed with this row |
| 11c: the speckle's footprint fade | dev | done: bar 2 met at every RTX and RENOIR cell under both draws (vista noon 10.63 against 11.03); bar 3's test passes; color_floor_hall and color_rich_hall re-blessed; the RENOIR's far share rises 0.92 to 1.66 % (logs/0033.md) | committed with this row |
| 11d: a filtered normal under the band, two arms | dev | done (exploration): `plane` built behind `look.far_filter`; `occupancy` not built (a full chunk holds no mips; logs/0033.md); ruins far share 27.8 to 17.8 % still, 32.9 to 20.5 % pan; vista and forest slightly up; hit slot x1.05 to 1.10 | committed with this row |
| 12: the window's build: the canyon, the live arm switch, the reach | dev | done: levels under ruins, the `far field` entry steps march/raster/off live, radii 28/24/22 for a 1024-voxel reach (+124 MiB canyon, +77 vista); bars 1 and 2 pass (99.83 % agree); stills under `target/far-p12/`; `--light-hooks` fixed; `plane` alone to the window (logs/0033.md) | committed with this row |
| 11e-1: the far light history at rest, the reading | dev | done: `--light-history-far`, the rest's reading; at rest 82 % of far pixels hold a live variance and the filter changes 27 % (1.4 % darker); the history's far mean is 14 % under the no-history mean with the filter on or off, still or panning; the drifts fixed; the turn not read (logs/0033.md) | 1ed5bf89 |
| 11e-2: the far light history at rest, the fix | dev | stopped for the architect: arms A and B read, neither meets bar 4(c) (rest/pan high-pass A 1.65, B 2.19; line 1.2); the far darkening is the sky pair's history, not the filter (logs/0033.md); no arm committed | 3b74fd1c |
| 11e-2 (amended at f6ff084f): arm A, the owner's pick, the default | dev | done: the far rest's spatial variance under `light_history_far`, on in all five profiles (each at half lighting); no hook, arm B never committed; bar 6's test passes (before the arm the slope reads 1.64, with it 0.97; line 1.2); no golden moved; RTX mesa still far 13.09 % (was 20.38), GPU 0.95 of the old High; `key far mix` leaves the inert table (logs/0033.md) | 65947902 |
| 11f-1: the seam, the reading | dev | done: the pose is yaw 195, pitch 3; 1311 to 1818 leaks a frame, 91 to 94 % within 3 px of a level-0 hit (the stills' line), so 11f-2 goes ahead; far-lit bins 1.11 to 1.27 times near-lit at the same `t`; the approach read; `run/far_seam.rs` a new file (deviation); logs/0033.md | 61ebe079 |
| 11f-2: no hole | dev | done: back faces culled, level 1 drawn from 16 voxels before its start; 0 leaks in each frame at the pose, still and on the approach; `the_seam_has_no_hole` passes (fails on the base); no golden moved; 11f-3 held for a design review; logs/0033.md | dda13451 |
| 11f-3: the dissolve | dev | stopped for the architect at bar 7: the store answers the ramp once landed (frames 305 to 320: 0 unanswered; frames 1 to 16: 24 to 81 %); rules 1 and 2 built (`Params::far_seam`, a deviation from the far uniform), rule 3 not; bar 7 far over store 1.038 as shipped, 1.266 with `keyoff`: the sky rays' pair against the baked record; logs/0033.md | 6f621d1c |
| 11g A: one sky ray | dev | stopped for the architect at A-1: `g-rays-face` over `g-store-face-skyface` 3.354 and 3.097 (line 0.05); A-2's `sky_ray` built before the stop, committed `wip`: bar 2 holds on lavapipe (record over rays 0.983 to 0.989), bar 3 misses (1.065, 1.093); no golden run; logs/0033.md | 33344db6 |
| 11g A-1 on the stairs (amended at 95fe9705) | dev | stopped for the architect at A-1: on the parent's shaders, record under `Face` over rays reads 1.007 and 1.003 on the treads but 0.898 and 0.891 on the risers (line 0.05); the default read over the tip's record 0.863 to 0.874 at 1 in 2, 0.750 at 1 in 1; bars 2 to 4 and the goldens not run; logs/0033.md | 787d39e0 |
| 11g A-2 (A-1 read as passed at 4f984747) | dev | done to bar 4: bar 3 rewritten by place; bars 2, 3 and 4 pass on lavapipe (record over rays 0.983 to 0.989 open, 0.985 and 0.990 across the roof's edge); no golden moved (two `look_*` stills under 0.1 % not re-blessed); budgets over five caps, 62 WGSL lines of them this brief's; bars 5 and 6 at the pose and B not run; logs/0033.md | 68f93ed7 |
| 11g bar 5 at the pose | dev | stopped for the architect: the store over `skyalways` with `keyoff` 1.095 before `s` and 1.064 past it (line 0.03; as shipped 1.016, 1.019); every run's store rows sky by record 0.9995 or more; 11f-3's bar 7 re-read 0.957 `keyoff`, 0.956 shipped; bar 6, B-1 and rule 3 not run; logs/0033.md | 116e48ad |
| 11g bar 6, B-1; 11f-3 rule 3; 11g bars 7, 8 | dev | done (bar 5 restated at aee799d2): bar 6 slots 0.95 to 1.01 of the parent, the bake's ns a sample 1.36 (RTX) and 1.29 (RENOIR) over its 1.05 (logged); B-1's table; rule 3 built (`light_ramp_far`, the store's light mixed in by distance over `[s, s + RAMP)`); bar 7 holds as shipped, misses with `keyoff` (1.508 at `s`, line 1.334); bar 8 holds; no golden moved; logs/0033.md | aa26148e |
| 13: The owner's arm window | human | done 2026-12-06: the raster, the march deleted; `plane` goes, the speckle fade stays; verdicts in logs/0033.md ("Phase 13") | no code |
| 14: the march, the `plane` filter and the fade's hook deleted | dev | done: the march, `FarFilter`, `speckle_full` and `far_light_wide` out (no name left); clip records, slots and tables kept, the raster's clip normal reads them; `split`, `residual`, `normals` readings out with `agree` (deviation); rows 102 under cap, four caps still over (logs/0033.md) | 99652757, 15778a31, 66266b70, 4f66a77f, 38d2c4e0 |
| 14b: the far field's generation as a start-up stage (after the merge of main, 9d79a1a9) | dev | done: `Stage::Far` ("placing the far field") between the residency and the pre-roll; its units the clip chunks generated (done on entry: generation still runs before the window, deviation) and meshed in 1024-chunk steps (`FarMeshing`); `the_far_stage_is_listed_and_counted` passes; canyon at High, 3 runs: stage 3.8 s, last bar value shown 59 to 76 ms; a 1.09 s hold at the placement step (logs/0033.md) | committed with this row |
| 1b: the render half of the skeleton: a box at 150 m | dev | not started | |
| 4a: three levels in the mirror, scrolling | dev | not started | |
| 4b: the band, the bounds and the clip normals | dev | not started | |
| 6: the key light over the far field (rewritten 2026-11-26) | dev | not started | |
| 7: Is the far field still? A reading | dev | not started | |
| 8a: the fly-through's switches and HUD rows | dev | not started | |
| 8b: the autopilot and horizon readings | dev | not started | |
| 8c: the forest under a low sun | dev | not started | |
| 9: The owner's windowed outdoor flight | human | not started | |
| 10: The picks as tests | dev | not started | |
