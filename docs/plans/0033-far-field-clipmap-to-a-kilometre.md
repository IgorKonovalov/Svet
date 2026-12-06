# 0033: The far field: a clipmap of three coarse chunk levels to about 1 km

> **Status:** in-progress (2026-12-05)
> **Cut 2026-12-04 and 2026-12-06 (architect):** text moved verbatim to [logs/0033.md](logs/0033.md) ("Moved from the
> plan"); the file before is at `a7fba72b`. The one rewrite (owner, 2026-12-04) follows Phase 13's pick.
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md)
> **Related ADRs:** [ADR-0028](../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md) (proposed with
> this plan; revised in place 2026-11-17 and 2026-11-26),
> [ADR-0095](../adrs/0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md)
> (proposed: the raster arm, pending brief 0); ADR-0003, 0012, 0013, 0027, 0034, 0042, 0046, 0049, 0070, 0079, 0082,
> 0083, 0090.
> **Source:** the owner's outdoor answers (2026-10-22: view range about 1 km with the far-field clipmap; the forest as
> the scene); his priority of 2026-11-03 (a stable image, no flicker or aliasing); the review of 2026-11-10.
> **Runs:** Phases 11 to 14 (far stillness, the window's build, the owner's arm window, the lost arm's deletion) run
> now on brief 0's static skeleton, beside Plan 0129, of which they need nothing. The later render briefs (1b, 4a, 4b,
> 6, 7, 8a to 8c, 9, 10) run after Plan 0129 and Phase 14. Plan 0035's brief 5a (aerial perspective) runs before them.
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
map's horizon continued over the levels, with no lighting ray. How the cells are drawn is open: brief 0's spike read the
marched clipmap (ADR-0028) against the levels rasterised as meshes into a depth prepass (ADR-0095) and found no winner,
and neither still. **Both stay as flag-selected arms until the owner picks one by eye in a window (Phase 13); first the
far field is made still under both (Phase 11), and the lost arm is deleted right after the pick (Phase 14).** The
headless proof is a box 150 m away on a ground plane: absent with the far field off, hit at exactly its face with it on,
under both arms.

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

**How the cells reach the frame is Phase 13's pick** ("The render half's direction"). As written (arm A) the mirror gives
each level a wrapped table window at the tail of the chunk table; a `Uniform` clip chunk is a table entry with no
record, a `Cells` clip chunk a record and slots from Plan 0028's bins under ADR-0013's reservation, with clip records
reserved apart from the near ones.

**The level rule, and who takes it.** A walk that takes the far field picks its level at a point `p` as the larger of
the ray's level so far and the level of `|p - origin|`, coarser on an absent chunk, with the dithered band, a per-level
bound of non-empty chunks a ray may leave early through, the level in the hit flags and a clip normal mode. `march(o, d,
t_limit, cutaway)` has no lighting argument: "takes the far field" and the level origin are two walk-scope variables the
caller sets around its `march`, left at "no far field" by every other caller. **Only the hit pass sets them** (owner,
2026-11-26):

| caller | far field | level origin |
|---|---|---|
| primary ray (cube look) | yes | the camera |
| key light (the directional sample) | no ray: the column horizon over the levels (Phase 6) | |
| sky ray, the per-pixel sources' pair | no | as today |
| the bake's rays (`bake_source()`, on the bake thread over `Shadow`) | no: level 0 only; no clip table, record or slot enters `Shadow` | the job's chunk |
| probe rays (`probe_update.wgsl`) | no: today's walk | as today |
| translucent walk, glass reflection | no | as today |
| field look (`field_march`) | no: the far field is off under it | as today |

With no clip levels, or for a caller that does not take them, the walk is today's and every existing golden holds its
floor.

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
    subgraph render [svet-render, Phase 13 picks the arm]
        C --> M[mirror sync\nnear window + level tables\narm A: records and bricks\narm B: quads]
        M --> H[hit pass\narm A: far_walk.wgsl\narm B: raster depth bounds the march]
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
| 11a to 11d | Phase 11: the stillness split, then its levers, both arms | its bars | `gpu_far_field`; readings under the lock |
| 12 | Phase 12: the canyon, the live arm switch, the reach on screen | its bars | quick, `gpu_far_field` |
| 13 | Phase 13: the owner's arm window (human) | the pick | |
| 14 | Phase 14: the lost arm deleted | its bars | `gpu_far_field`, `gpu_bake` |
| 1b | Phase 1, render half | bars 1, 2, 3 and 6, the `Shadow` bar | `gpu_far_field`, `gpu_bake` |
| 4a | Phase 4, mirror: three windows, scrolling, clip records, the sync order, slot images from the workers, `clip_switch` live | bars 2 and 6 | `gpu_mirror_tiers` |
| 4b | Phase 4, walk: the band, the bounds, the far limit, the clip normals, the `levels` view | bars 1, 3, 4 and 5 | `gpu_far_field` |
| 6 | Phase 6 | its bars | `gpu_far_field`, `gpu_mirror_tiers` |
| 7 | Phase 7 | the re-read after brief 4b | the strip example |
| 8a | Phase 8: the switches, the banner, the HUD rows, the flags, `--settle-far`, the exit line, the two spawns | bars 1 and 2 | quick |
| 8b | Phase 8 bars 3 and 4: the autopilot and the horizon readings | readings | runs under the lock |
| 8c | Phase 8 bars 5 and 6: the forest under a low sun | readings | runs under the lock |
| 9, 10 | as written | | |

The briefs run in the table's order. Briefs 1b to 7 are written for arm A; the table under "The render half's
direction" says how each reads if Phase 13 picks arm B.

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

## The render half's direction (architect, 2026-12-01, the owner's go)

Read at main `8464f8ac` (the world half merged) against the backlog's "A hybrid far field" (the owner's agreed direction
of 2026-11-20), "A beam prepass" and "Distant trees that do not wobble". Where this section and Phases 1 to 10 disagree,
this wins. **The render half opens with brief 0, a spike that measures the two ways of drawing the clip levels before
either is built in full.** ADR-0095 (proposed) records the hybrid for the case the spike confirms it.

### What is the same under every option

- **The world's far field.** Plan 0116's far copies and Plan 0115's blobs write cells into the clip chunks; what draws
  the cells does not change what is in them. A far tree beyond `s_1` is its envelope's cells, drawn as cubes. The 15 to
  60 m wobble of the "distant trees" entry lies inside the near field under every option; the plan's arm for it is Phase
  9's flight at `r_full` 10, and no raster or cached stand-in for that band is built here (owner, 2026-11-26).
- **The key light and the hit record.** Phase 6's level tiles are built from the clip chunks' cells on the CPU, not from
  what the frame drew. Every pass after the hit pass reads the hit record and nothing else of the far field, so the
  frame after the hit buffer is the same code under both options.
- **Determinism.** `svet-world` changes under no option. A mesh is a pure function of one clip chunk's cells; a CPU test
  pins its hash on `PlaneBoxSource`.

### The options, and brief 0 as read

**A, the marched clipmap** (ADR-0028's render clauses): one representation, any ray may opt in, the absent-chunk
fallback is free; its cost is steps. **B, the hybrid** (ADR-0095): each `Cells` clip chunk is meshed, one render pass
before the hit pass writes depth and a record, and the near march ends at the raster depth; a second representation, a
level switch per clip chunk, and no far field for a secondary ray unless the bricks stay (answer 8). **C, a beam prepass
over the marched levels**, is the lever if the picked march's steps cost too much; not built. The options' full text and
brief 0 as written are in the readings log ("Moved from the plan, 2026-12-05").

**Brief 0 is done** (`ab01cc36` to `a8e4932e`; its readings are in the log). Both arms stand on one static skeleton:
the clip levels generated around the spawn before the first frame, no streamer; `--far-draw off|march|raster` (the row
`build.far_draw`, `Rebuild`), the banner reading `far field <arm>`; both arms' buffers placed in every far-field run.
The arms agree on 100 % of the far pixels, stillness ties, time splits by pose, and neither was still (Phase 11).

### Phase 11: The far field is still, under both arms (briefs 11a to 11d)
- **Owner skill:** dev
- **What:** the far pixels' still change split into its sources (11a and 11b, done), then the two levers the split
  named: the colour speckle's footprint fade (11c) and a filtered normal for hits under a pixel (11d). It is the
  window's precondition: a far field that shimmers decides nothing.
- **Reading rules, for every comparison from here on:** a far region is taken by distance (`switch_t`), one mask for
  both arms; it judges only above 1000 pixels a frame; one cell is run three times and that spread is the margin; a time
  is a ratio to the control of its batch. Runs are on the RTX 3080 Laptop at `--profile high` (the window's machine and
  profile), from `vista` and the forest pose at noon and `--sun 10,270`; the RENOIR at Portable is recorded.
- **Briefs 11a and 11b, done** (tables in the log). `--far-read` sits behind the `far-read` feature with its `split`,
  `residual` and `normals` readings. The jitter carries the share. The clip normal (the 3x3x3 occupancy gradient of the
  hit's level, one path for both draws, the face a reading hook) takes RTX vista noon from 28.1 to 19.3 %. Left at noon
  at High: the colour speckle (held: 10.7 %), the lighting resolution, the normal's remainder. Nothing is unnamed.
- **Brief 11c, the speckle's footprint fade** (ruling 1 of answer 11). In `color.wgsl` the speckle's amplitude is
  multiplied by `smoothstep(1, 3, px)`, `px` the output pixels a voxel spans at the hit, so a voxel under a pixel takes
  the layer's mean, factor 1: what a colour mip would hold, with no store. It applies at every hit, window and clip, on
  every profile. No setting; a reading hook beside `farface` turns it off for the split and the window. Drift and grain
  are untouched. `live/11b-speckle-fade.diff` is the form 11b read. The goldens it moves are re-blessed on lavapipe.
- **Brief 11d, a filtered normal where a voxel is under the far normal's band** (ruling 3; exploration, no line). The
  owner's streaks (Plan 0134's verdict) are window hits whose normal alternates at the pixel scale, and a point sample a
  cell gave blotches. Two arms behind one `Live` row `look.far_filter` (`off|plane|occupancy`), with a `Look` menu entry
  and a banner word: `plane`, the normal of the plane through the hit record's neighbours (hits within 2 pixels at a like
  depth), one path for window and clip hits and both draws; `occupancy`, the 27-count gradient over cells of `2^m` voxels
  spanning 2 pixels, a cell's occupancy the solid share of its 8 children in the mirror's mip (a box, not a point). Each
  blends in across `look.far_normal`'s band and leaves a hit above the band alone. dev reads the tree first (what the
  pass can read of its neighbours, what the mirror holds of a full chunk's mips); an arm the tree cannot serve is logged
  with the reason and not built. Every profile stays `off` until Phase 13. A guess: 250 lines, 120 of them WGSL.
- **Files touched:** `shaders/{color,hit,hitrec,shade,far_walk}.wgsl` (the tree wins), `settings.rs` and the hooks,
  `apps/flythrough/src/run/far_read.rs`, `toggles/`, `hud/modes.rs`, `tests/{gpu_far_field,gpu_color_golden}.rs`, the
  moved goldens, `docs/flythrough.md`, `docs/plans/logs/0033.md`.
- **Done when** (bar 1, the still camera's bit-equal far hits, passed in 11b):
  2. **The stillness line** (noisy; 11c's bar, read at its tip with `far_filter` off; not re-stated, ruling 4): with the
     camera still, at every pose and sun above and under each arm, every far region's changed share is at most the larger
     of twice level 0's share in the same run and level 0's share at the low sun from the same pose in the same batch.
     The read form met it at every RTX cell (vista noon 10.63 against 11.03).
  3. 11c, `a_voxel_under_a_pixel_takes_the_speckles_mean` (`gpu_color_golden.rs`, about 5 s on lavapipe, an estimate):
     on a flat floor of one speckled material in the albedo view, a pixel whose voxel spans at most 1 pixel is the
     material's albedo within 1/255, and the rows whose voxels span 3 pixels or more are bit-equal to the hook's frame.
  4. 11c's log: the split's `base`, `color`, `light-full` and `normal` rows at the four RTX cells and the RENOIR's
     vista, both draws; `composite` as a ratio to the hook's run; each re-blessed golden named with its difference
     image and the pixels a voxel spans in it. Every other golden holds with the far field off (11c and 11d).
  5. 11d, `the_far_filter_entry_names_its_mode` (beside the banner tests, CPU, under 1 s): three activations find the
     banner's word `plane`, `occupancy`, `off` in turn; and one `gpu_far_field.rs` case (about 10 s, an estimate): at a
     pose whose every voxel spans more than the band, each arm's frame is bit-equal to `off`'s.
  6. 11d's log: `--far-read normals` per arm at the ruins pose of Plan 0134's verdict (still and `--pan 0.05`), `vista`
     and the forest pose; the hit pass and the GPU frame as ratios to `off`; per arm a still and the 64-frame difference
     image under `target/far-11d/`, and one sheet of the ruins stills; Phase 1's bars 1 to 3 read under each arm.
  7. **Stop, 11c only:** a cell misses the line by more than 1 point (the read form met every cell, so the brief
     differs from it). A miss within 1 point is logged with the split and goes to the window as a reading. 11d has no
     stop: an arm that reads blotchy is logged with its still and goes to the window, and Phase 12 starts.

### Phase 12: What the window needs: the canyon, a live arm switch, the reach (brief 12)
- **Owner skill:** dev
- **What:** the far field under `--source ruins`, the arm switched in the window without a restart, and how far the
  static levels reach shown on screen.
- **The canyon.** `--far-draw` places the levels under `--source ruins` as it does outdoors (the source implements
  `coarse_chunk`; `apps/ruins/tests/far_field.rs`), over the height its relief needs.
- **The switch.** A `Press::Menu` entry (group `Look`) cycles `march`, `raster`, `off` with no rebuild (both arms'
  buffers are placed already); the banner's word is its `get`.
- **The reach.** The levels are placed once around the spawn, so every level's guarantee holds only within a reach of
  that centre (the least, over the levels, of the placement's half-edge less the next switch distance; dev reads it from
  the tree). Levels 1 and 2 are placed wide enough for a reach of 100 m, the VRAM that adds is logged, and the banner
  reads `far field march, static, reach 100 m` and `out of reach` beyond it. Brief 4a removes this with the placement.
- **Files touched:** `apps/flythrough/src/setup.rs`, `run/far.rs`, `toggles/`, `hud/modes.rs`, `docs/flythrough.md`,
  `apps/flythrough/tests/gpu_far_field.rs`, `docs/plans/logs/0033.md`.
- **Done when:**
  1. `the_far_field_banner_names_the_arm` (beside the fly-through's banner tests, CPU, under 1 s): three activations of
     the entry find the banner naming `far field raster`, `far field off`, `far field march` in turn, each from its
     activation; with the eye past the reach the line ends `out of reach`. Plan 0080's entry tests pass.
  2. `the_canyon_has_a_far_field_under_both_arms` (`gpu_far_field.rs`, about 15 s, an estimate): from a pose in the
     ruins scene at small radii, a pixel that misses with the far field off is a hit of level 1 or more under each arm,
     and the arms' `t` agree within one cell of the level on at least 99 % of the far pixels.
  3. The log names headless stills at `--profile high`, saved under `target/`: the canyon pose and `vista` under `off`,
     `march` and `raster`, and says per still whether a black band lies between the far terrain and the sky.

### Phase 13: The owner picks the arm in a window
- **Owner skill:** human
- **What:** the owner picks the arm that draws the far field, by eye, on the dev box (RTX 3080 Laptop, Linux) at
  `--profile high`, with his reference photos beside the window: `docs/references/local/canyon/` and
  `docs/references/local/haze/`.
- **The session:** the canyon (`--source ruins`) and the outdoor `vista` and forest poses, at noon and at `--sun
  10,270`, aerial as the tree has it, banner visible. Standing still he flips the arm (the arms agree per pixel, so a
  still view differs only by what moves). Flying slow and fast inside the reach he watches the level edges: per pixel
  under the march, per clip chunk under the raster. On the canyon he looks for the black void band at the far horizon
  under `off`, `march` and `raster`. At Plan 0134's mesa pose, still and on a slow pan, he cycles `far_filter` and flips
  the speckle fade's hook. Phase 11's tables and sheet and Phase 12's stills are at hand.
- **Not seen here, by construction:** streaming, edits (the raster's re-mesh under a dig), the band, the clip normal
  modes and the far key light. They are built for the picked arm only, and Phase 9 judges them.
- **Files touched:** this plan's log.
- **Done when:** the readings log holds the owner's words on: the arm, `march` or `raster`; if `raster`, answer 8 again
  (raster in every profile, recommended, so the march is deleted; or Rich keeps the bricks and the march stays as its
  path); the normal's filter (`off`, `plane` or `occupancy`); the speckle fade and High's half lighting resolution, kept
  or not (answer 11); the void band, per arm and with the far field off; whether the far field is still enough; and what
  the photos show that neither arm does, noted for Plan 0035. "Neither" is a stop for the architect.

### Phase 14: The lost arm is deleted
- **Owner skill:** dev
- **What:** the unpicked arm leaves whole in the first commit after the pick (the owner's rule of 2026-12-04), before
  any later brief builds on the skeleton. The architect then marks ADR-0095 and runs the one rewrite.
- **If the raster lost:** `far_mesh.rs`, `shaders/far_raster.wgsl`, the raster pass, its targets and pipeline in
  `frame/far_field.rs`, the mesh pool in `gpu_world/far.rs`, the raster record's adoption in `hit.wgsl`. An estimate
  from the files' code lines at `a8e4932e`: about 750 lines out, 70 of them WGSL; 125 MB of pool and targets.
- **If the march lost** (answer 8 withdrawn): `shaders/far_walk.wgsl`, its hooks in `walk.wgsl` and `field_walk.wgsl`,
  the clip records and slots in `gpu_world/far.rs`. About 400 lines out, 220 of them WGSL; 180 MB. With answer 8 kept,
  nothing of the march goes and the log says so: that cost is put to the owner in Phase 13.
- **Either way:** `build.far_draw` and `--far-draw` drop to `on|off`, the menu entry with them; `--far-read`'s `agree`
  and `split` readings go, and `still` stays behind its feature for Phases 7 and 10. The unpicked `far_filter` arms go
  (the row too, if one arm or none is left); the speckle fade's hook goes, and the fade with it if the owner drops it.
- **Files touched:** the files above, `apps/flythrough/src/run/far.rs`, `cli/`, the settings row, `docs/flythrough.md`.
- **Done when:** no name of the lost arm is left in `crates/` or `apps/` (`far_raster`, `FarMesh` and `MeshPool`, or
  `far_walk`; a grep in the log); the log holds `node scripts/check-budgets.mjs`'s counts before and after and the net
  lines against the estimate above; Phase 1's bars 1 to 3 and Phase 11's bar 1 pass under the picked arm (`gpu_far_field`,
  `gpu_bake`); every existing golden holds with the far field off.

### Briefs 1b, 4a, 4b, 6 and 7 under each outcome

| brief | A picked | B picked |
|---|---|---|
| 1b | as written; brief 0's skeleton is its commit, arm B's files removed | as written for the skeleton; no clip record or slot is built; brief 0's mesher, pool and pass are its commit; bars 1 to 3 and 6 read on the raster record; `far_field.draw` stays |
| 4a | as written | the vertex pool in place of the clip records and slots: bins, ADR-0013's reservation, three scrolling level windows whose entries name a clip chunk's quad range; a `Cells` clip chunk meshed on the worker that generated it beside its slot image, re-meshed at an overlay patch; the sync order as written; `clip_switch` live |
| 4b | as written: the band, the bounds, the far limit, the clip normals, the `levels` view | the ring rule per clip chunk (a level's chunk is drawn where the finer level's ball does not guarantee it: the same `s_k`, by chunk), the far limit as the far clip plane, frustum culling per clip chunk, the `levels` view from the record; the clip normal is the face (`gradient` is not built; a smoothed vertex normal is the lever if Phase 9 asks); the band is replaced by the ring's edge, and a per-chunk fade is a lever brief 7 reads, not built first |
| 6 | as written | as written: the level tiles from the clip chunks' cells, the horizon's 7 more steps; the tiles are written from the `ClipChunk` when its mesh is uploaded, not from a record |
| 7 | as written | as written with the arms renamed: the ring's hard edge against a per-chunk fade; MSAA 4x on the prepass against none; the `gradient` arm dropped |
| 8a to 8c, 9, 10 | as written | as written; 8c's `--view steps` reads the near march alone; Phase 9 adds the ring's edge in flight to what the owner watches |

Under either outcome the Budgets table's "§2 Primary rays" row reads the hit pass as brief 0 defines it (under B: raster
plus march), and "§3 World in VRAM, live" reads the vertex pool in place of the clip pool under B. Under B, ADR-0095 is
accepted at the close and ADR-0028's render clauses are superseded by it; under A, ADR-0095 is marked rejected at the
close with the spike's numbers in its Outcome, and ADR-0028 is accepted whole.

## Data shapes

- **Chunk table (arm A):** `[near window W0^3][level 1 W^3][level 2 W^3][level 3 W^3]`, `W = 2 (r_clip + h) + 1`, index
  `rem_euclid(coord, W)` per axis. A clip entry is absent (`ABSENT`), a record index with the existing empty bit, or bit
  31 set with the uniform material under `MATERIAL_MASK` and no record (uniform air is the empty bit with no record).
- **The far-field uniform:** `clip_levels`, `clip_window` (W), `clip_min[3]`, `clip_switch` and `clip_band` (voxels; the
  first switch from the live `r_full`), `clip_bounds_min[3]` and `clip_bounds_max[3]`, `far_limit`, `clip_normals`. The
  near walk's `lod1_r2` and `lod2_r2` stay for the LOD-only ring. The bake's copy reads `clip_levels` as 0 by
  construction.
- **Hit flags:** two bits hold the hit's level (0 near, 1 to 3 clip), read by `reads_store` and by the `levels` view;
  the fallback mark of Phase 8 takes one more.
- **Mirror (arm A):** clip records reserved apart (`GpuWorldConfig::clip_records`, per level, default 4096: 3 x 4096 x
  2112 B = 25 952 256 B), clip slots from the shared bins; pressure's record term reads near and clip records
  separately, the larger counting.

## What Plans 0034 to 0037 may rely on

- A primary hit beyond the near sphere is an ordinary hit record: `t` up to the far limit (10 240 voxels at the
  defaults), a normal, a material, and its level (0 to 3) in the hit flags. A primary miss means nothing within the far
  limit.
- A clip hit reads no baked store and carries emissive 0; its sky term is `E_sky(n)` unoccluded; it takes the direct
  terms as any hit does.
- The key light is occluded by far-field geometry through the column horizon over the levels, where a far face already
  takes its key light, before any history. No lighting ray walks the far field.
- Under arm A a later plan's secondary ray (a reflection, a refraction) may take the far field by setting the walk's
  variables and naming its level origin; the bake never does. Under arm B no secondary ray has a far field at Floor (a
  far ridge in a reflection reads as sky), and Rich keeps the clip bricks so Plan 0034's `Trace` can (owner,
  2026-12-01).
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

## Risks & open questions

- **Sub-pixel cells under the default frame** are the plan's main risk against the owner's priority: a clip cell is 1.6
  px at best and half a pixel at each level's end, and the band changes a pixel's level frame to frame by design.
  Brief 0 read it (13 to 24 % of far pixels change a frame under either arm); Phase 11 is the fix and Phase 7 re-reads.
- **The seam of two normals** (the 27-count gradient of voxels near, the clip normal far). Phase 9 judges it, and the
  `face` clip normal is the lever.
- **Grazing rays are the step cost** (arm A). If the hit pass misses its bar, the levers are arm B or C, and a lower
  `r_clip` in the portable profile.
- **The first seam's margin is thin in flight** (0.27 chunk, 0.17 s at 10 m/s against a 500 ms p95 latency): the
  "coarser on an absent chunk" fallback fires there. It shows coarser geometry, never a hole; Phase 8 counts the pixels.
  Without jitter the hard switch shows up to half a coarse cell of surface offset on grazing terrain (Phase 4's plane
  test bounds it).
- **The source's coarse path is the consumer's work.** The world half's property tests are the template a consumer
  copies; `Unsupported` is always safe (no far field).
- **Editing the walk reaches the bake's module.** Phase 1's baked-face test, the `Shadow` bar and Plan 0032's test are
  the guard, and every later brief keeps them green.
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
- **Streaming, the band or the far key light under both arms.** Only the picked arm gets briefs 1b to 8.
- **A stand-in for near trees** (the 15 to 60 m band), raster or cached.
- **Retiring ADR-0003's LOD-only ring**, or a coarse path for the cave source.
- **More than three levels at Floor, or a horizon beyond 1024 m.** The overlay uses the three `ChunkMips` levels; deeper
  levels need deeper mips. Rich's fourth level is read as a candidate only (Phase 8); a fifth is Plan 0123's
  prerequisite plan, not this one.
- **CPU queries, raycasts or collision against clip levels**, and edits beyond `r_full`.

## What this removes

- **Phase 14: the arm the window does not pick**, whole: about 750 code lines if it is the raster, about 400 if it is
  the march (estimates; Phase 14 has the files), with `--far-draw` and `build.far_draw` cut to two values and
  `--far-read`'s `agree` and `split` readings.
- **Brief 11a:** `--far-read` leaves the default testbed for a cargo feature. **11c, 11d:** nothing until Phase 14,
  which takes the fade's hook and the `far_filter` arms the owner does not pick.
- **Brief 4a:** brief 0's static placement (`upload_far`'s one-shot path, `generate_far`) and Phase 12's reach words,
  when the levels stream.
- **Phase 7's stop rule and first reading,** taken by Phase 11.
- **Not removed:** ADR-0003's LOD-only ring, which still draws a source that answers `Unsupported`.

**What both arms cost until the pick.** Five budgets of `scripts/budgets.json` are over their caps since brief 0 (the
log's gates have the counts); the arm that loses is 400 to 750 of those lines, and briefs 11c to 12 add an estimated
300 to 500 (a guess). Both arms are placed in every far-field run: 305 MB at Floor, inside the 0.5 GB bar. **The lane
does not merge into main before Phase 14**, so main's caps never carry two arms; the close proposes the picked arm's raise.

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
8. **2026-12-01 (owner).** The go for the render half with brief 0. Under B, **the Rich profile keeps the clip bricks**
   in the mirror beside the meshes, at A's VRAM, so a traced ray (Plan 0034's `Trace`) sees the far field; Floor accepts
   the limit (not the recommendation, which was the limit everywhere). MSAA 4x is read as an arm. Both arms now, 36
   runs.
9. **2026-12-04 (owner).** Brief 0 starts beside Plan 0129 once Plan 0132 merges; one rewrite of this plan after brief
   0's pick.
10. **2026-12-05 (owner).** Brief 0's pick rules fired on noise and are set aside (the log's "The architect's pick").
    Which arm draws the far field: **both, decided in a window** (the march was recommended). The window is its own,
    Phase 13, on the static skeleton, so only the picked arm gets briefs 1b to 8. If he picks B, answer 8 is asked again.

11. **2026-12-06 (architect, on the recommendation; the owner may change each at Phase 13; reasons in the log).** (1)
    The speckle fades by its screen footprint, in this plan (11c); no colour mip; the goldens it moves are re-blessed.
    (2) High's lighting stays at half resolution: full is unmeasured in time and not needed for the line. (3) The
    filtered normal for window hits is brief 11d here, before Phase 12, as exploration. (4) Bar 2 is not re-stated.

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
| 13: The owner's arm window | human | not started | |
| 14: the lost arm deleted | dev | not started | |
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
