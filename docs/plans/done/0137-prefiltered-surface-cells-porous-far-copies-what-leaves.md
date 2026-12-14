# 0137: Prefiltered surface cells, porous far copies, what leaves

> **Status:** done 2026-12-14: the reference rig, the surface cells (off) and the porous far arms landed with no default path through them; the read, the window and the removals are Plan 0142
> **Created:** 2026-12-11
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), on the look track; the shading of every scene
> **Related ADRs:** ADR-0114 (proposed with this plan); ADR-0042, 0079, 0082, 0086, 0091, 0095, 0112, 0113
> **Runs:** stacked on Plan 0136; closes after 0136 merges. Split at day two (2026-12-13): the read, the
> window and the removals are [Plan 0142](../0142-band-reads-surface-cells-the-window-removals.md).
> **Source:** the owner, 2026-12-09 (the backlog's "Prefiltering beyond the far field", removed at approval);
> [the research](../../references/prefiltering-across-the-engine.md); Plan 0033's close; Plan 0136's answer 2.
> **Readings** go in `docs/plans/logs/0137.md`.

## TL;DR

ADR-0112's rule (prefilter what you store, read it at the pixel's footprint) moves into the near window and
into the trees' far copies, and each store names what it lets go. Three parts. **A reference:** the image
averaged over many jittered frames is what a pixel should show, and every reading in this plan is a distance
to it. **Surface cells:** per brick, the mean normal of each 20 cm cell with its length kept, read where a
voxel is under two pixels; the per-pixel gradient leaves the hit and light passes. **Porous far copies:** a
tree's far copy keeps the crown's share of leaf to gap at every level, in place of the solid envelope that
reads as a plastic dome. Then one phase switches off what the stores may have made redundant (the temporal
mean of a stored key, FSR 2's light mask, two normal modes, the envelope) and reads each against the
reference. The first thing seen is Phase 1's table: how far today's frame is from the reference, by distance
band and by light term.

**Split by the two-day rule (2026-12-13).** This plan closes with what landed: the reference rig (Phase 1),
the cells' store and bake, off by default (Phase 2), and `MipRule::Porous` with the two far arms behind
`far-read` (Phase 4). Nothing reads the cells yet and no default image moves. The band's read, the owner's
window, the removals and the bars are Plan 0142; what the stores let go (the old Phase 5) is Plan
0142's Phase 2 (the owner, 2026-12-13).

## Context & problem

- **The band.** From about 30 m to the far seam a voxel is two pixels to half a pixel wide. Each jittered
  sample meets another voxel: its normal is recomputed there (`walk.wgsl` `gradient27_normal`, called from
  `hit.wgsl`, `sky_light.wgsl` and `temporal.wgsl`) and the baked record is read by the face it entered.
  The backlog's entries on this band: trees that wobble and crowns that sparkle, shimmering streaks on
  distant sunlit walls, rounded leaf clumps, dotted rows on near slopes under a low sun.
- **Plan 0136's readings** (its log, Phase 1b, RTX 3080 Laptop at High, ruins at rest): with the lighting at
  full resolution and stored light around the filter, the band still changes most (0.88 % against 0.30 near
  and 0.53 far). No reading splits that share by term. That is Phase 1.
- **The far crowns** (window 0033k): from level 1 "smooth plastic domes", trunks pink. A classic tree's far
  copy is its envelope (`apps/flythrough/src/trees.rs` `FarCanopy::Envelope`), a solid sphere under
  `MipRule::Half`. `FarCanopy::Voxels` thins a sparse crown with each level. Neither keeps its density.
- **The dots bar.** Plan 0136's answer 2 moved "far dots at most `heldlit`'s count" here. `heldlit` is a far
  field with no shading, so no shaded image meets it; what a supersampled image holds is unread.
- **The far against the near.** Plan 0136's answer 3 moved Plan 0033's bar 6 here (the far's out-of-range
  share at most 1.25 times the near's). 0136's tip reads 3.0 times at rest and 2.1 on the pan, where the
  near fell further than the far; which term holds the far's part is unread. Plan 0142's bar 8.
- **Blocky patches on the near ground** in the re-shot `sunrise` and `canopy` stills (backlog, 2026-12-11):
  unread. `sun_term.wgsl` `store_own_visibility` takes one map cell with no blend, which would draw 20 cm
  blocks; a guess until Phase 1 reads it.
- **Budgets:** `docs/nfr.md` section 2 (primary rays, lighting, denoise, upscale, the frame per profile),
  section 3 (world in VRAM), section 7 (the soak line).
- **Requirements:** a stable image first (owner, 2026-11-03); nature first (2026-12-06): a mechanism is a
  natural process simplified, art knobs only on top.

## Decision

ADR-0114. A pixel is a detector over its footprint: the reference is its mean, and a store is right when one
sample read from it lands on that mean. The stores hold what nature keeps with distance: a surface's mean
orientation and how much its parts disagree (the normal's length), and a crown's share of leaf to gap. The
one art knob is the row that already says where the crisp voxel gives way, `look.far_normal`.

Rejected (the ADR's alternatives): the column store read inward (no memory, but blind to a crown's flank and
underside and to every cave wall); a wider gradient at the hit; more history; a coverage blend over a second
hit layer; cards in the band.

**Not built unless Phase 1 says so:** the near sun's visibility as a baked fraction (Plan 0136 read no near
key ray in the ruins at Floor; Phase 1 reads the share at High) and a confidence per baked record.

## Architecture diagram

```mermaid
flowchart LR
    subgraph world[svet-world]
        P[prefab] -->|MipRule::Porous| FC[far copies, three levels]
    end
    subgraph render[svet-render]
        M[(mirror: bricks, mip bricks)] -->|on a write| SB[surface bake]
        SB --> SC[(surface cells: a tile a near surface brick)]
        FC --> FM[far meshes] --> CS[(column store, ADR-0112)]
        SC -->|voxel under 2 px| H[hit pass: one normal in the record]
        CS -->|far hit| H
        H --> L[light and temporal passes: read the record's normal]
        L --> F[FSR 2: edges only]
    end
    subgraph app[flythrough, feature far-read]
        F --> R[reference: mean of N jittered frames]
        R --> T[error tables by band and term]
    end
```

## Implementation phases

Phases 1, 2 and 4 are exploration (lane rules 2b and 14): no image bar, readings are logged without a
stop, every arm goes to Plan 0142's window. CPU and exact tests of data stay with their phase. Image bars
and goldens are Plan 0142's, against the picks. Every arm and rig is behind the `far-read` feature.
Phase numbers keep their places so the log and the commits still name them.

### Phase 1: The reference and the split
- **Owner skill:** dev
- **What:** A reading rig, no production change: `reference` accumulates the pre-upscale image over N jittered
  frames at rest (64, a guess) and reports each single frame's mean absolute error against it, by band (near,
  band, far) and by term view (albedo, normal, key, sky, emissive). Then one batch and the code facts below.
- **Files touched:** `apps/flythrough/src/run/reference.rs` (new, `far-read`), `far_dots.rs`, `far_motion.rs`,
  `apps/flythrough/examples/world_budget/`, `docs/plans/logs/0137.md`.
- **Done when:** the log holds, each with machine, load and commit, no expected figure:
  1. **The error table** on main and on `plan-0136`'s tip: RTX at High and Floor; the ruins at Plan 0136's
     run1 and R1 poses, the forest at the vista (`--spawn vista --trees forest`, the rig's cell for window
     0033k's far crowns) and Plan 0104's canopy start, the low-sun
     slope of the backlog's "Dotted rows" entry, the `sunrise` and `canopy` entries of
     `docs/images/shots.json`.
  2. **Dots:** `far_dots`' count a frame on the reference image beside the single frame's, at R1's pose.
  3. **The sources in the band** (0136's `terms`): the share of band pixels whose normal is the gradient,
     whose key is a record, a ray or the column store, at Floor and High.
  4. **Code facts, with `file:line`:** which profiles' defaults use `NormalMode::Trilinear8` or `Gradient27`
     and `LIGHTING_STORE_BY_NORMAL`; whether a mip brick's unit has a Full brick's format; the storage
     bindings and sampled textures the hit pass has free under the baseline's limits; the far cell material
     and store value of a trunk at level 1 (the pink); for the blocky patches, the source each patch pixel
     reads and the cell size of the pattern.
  5. **The census** (`world_budget`): bricks with voxels in the mirror on the hills, the forest, the ruins
     and the cave at the default residency, and the cells' bytes at 256 B a brick.
  6. **Cost of what would leave** (`--profiler-dump`, interleaved twice): the `hit` scope with
     `look.far_normal` at its default and off.
  7. **Owed after the re-read (amendment 1), before Phase 2:**
     (a) the census counting only Full bricks that hold a surface voxel, split inside and outside level
     1's switch with its hysteresis, the LOD-only ring's mip slots apart: the four scenes and the vista
     at rest;
     (b) the error table at the vista and the slope, High and Floor, with `near` split by footprint (a
     voxel over 8 px, 2 to 8, under 2) and each class's normal source: the seam class the rig calls
     `band` is 83 to 90 % far-field pixels, so the cells' ground is inside `near`;
     (c) at `sunrise`, the share of near pixels whose key is `store_own_visibility`'s and the patches'
     cell size from a still (item 4 gave the code path only);
     (d) `canopy`: its cells are void, the lit image drifts while the rig reads rest. The series over 600
     frames of the shaded mean, the exposure and the light queue's terms; the rig's gate takes the term
     that moves, and a production fault goes to the backlog with the reading.
  The re-read is amendment 1, on items 1 and 3 to 6. The ruins cells and item 2 wait on the far pool.

### Phase 2: Surface cells in the mirror
- **Owner skill:** dev
- **What:** The walking skeleton, on answer 2's 7 (a): `gpu_world::SurfaceCells`, a sparse store. A tile of
  64 cells (2 x 2 x 2 voxels each) only for a full-detail brick with a surface voxel inside the far seam,
  found through a 4 B index a slot. `surface_bake.wgsl` writes a stale tile from the mirror with
  `walk.wgsl`'s gradient. Nothing reads the cells yet.
- **The rules** (Data shapes has the layout):
  - **Inside the far seam** is a brick centre nearer the eye than level 1's switch plus its 64 voxels
    (item 7a's `before` and `within` classes), compared a chunk at a time so a step of the eye moves whole
    chunks. Past it, buried bricks, mip bricks and uniform bricks hold no tile and read the face normal.
  - **One format, 2 B a cell.** Item 7a reads 4 B a cell over the 150 MB ceiling in the cave (369 MB) and
    in the forest through the seam (194 MB), so the answer's 2 B is the only format built.
  - **The tile decision is CPU code at the feed,** with no readback: a superset of the surface bricks is
    allowed and item 6 reads what it costs. Tiles come from a free list; a full store leaves a brick
    without a tile, counted.
- **Files touched:** `crates/svet-render/src/gpu_world/surface.rs` (new), `gpu_world/mod.rs`, `feed.rs`,
  `frame/` (the pass and its drain), `shaders/surface_bake.wgsl` (new), `tests/gpu_surface.rs` (new).
- **Done when:**
  1. **Exact, CPU, `surface.rs` unit tests, under 1 s:** a one-voxel edit stales 8 bricks when the voxel is
     a brick's local (0, 0, 0) and 1 brick at local (2, 2, 2); a still world stales none. A slab's surface
     bricks hold one tile each and its buried, uniform and mip bricks none; a chunk moved past the seam
     frees its tiles and the free list hands the same tiles out again.
  2. **Exact, lavapipe, `gpu_surface`, under 10 s:** a slab solid for z < 8, read two cells or more from
     the rig's edge. Every cell holding voxels of z = 7 reads the normal code (0, 0) and length 15; every
     other cell reads 0.
  3. **Lavapipe, `gpu_surface`, under 10 s:** a stair solid where z <= x, read the same way. Every cell
     with `cx == cz` decodes to (-0.7071, 0, 0.7071) within 0.04 a component (the 6-bit code's step; the
     gradient there is (6, 0, -6)) with length 15; every other cell reads 0. The same values across a
     brick's and a chunk's face.
  4. **A property, lavapipe, `gpu_surface`, under 10 s:** a sphere of leaf kept at 96 of 256 by a hash: the
     mean length over its cells with a surface voxel is under 12 of 15, and over the slab's it is 15.
  5. With the world still, the pass dispatches nothing (a count of dispatches over 8 frames is 0).
  6. The log holds, at item 7a's five scenes beside its census: tiles live, the store's bytes with its
     index, the tiles the CPU rule allots over the census's count, and bricks left without a tile. The
     cave takes what it reads (answer 3, 10 (a); about 200 MB by the census). A scene with a far field
     over 150 MB is one stop for the architect.

### Phase 3: moved

The band reads the cells: Plan 0142's Phase 1.

### Phase 4: Porous far copies
- **Owner skill:** dev
- **What:** `MipRule::Porous` in `svet-world`: a cell is solid when `hash3` of its coordinate and level,
  modulo 8, is under its count of solid children; its material is `majority`. The classic and grown trees'
  far copies take it behind `--far-canopy` in the fly-through, and the HUD shows the arm.
- **The arms** (answer 2's 8 (a), both to the window): `porous-far` keeps the envelope's copy at level 1
  and takes the rule at levels 2 and 3, on the shipped pool. `porous` takes it at every level, on a pool
  of 16 M quads a level that the `far-read` build reserves only while that arm is on (384 MB). No shipped
  pool changes in this plan.
- **The shipped pool** is 9.5 M quads a level on main (merge `16f3da76`); `dev` merges main before any GPU
  reading. There the ruins at High settle on the envelope with 94 k quads to spare (the pool's ranges at
  28.41 M of 28.5 M). The ruins take no arm (item 5), so that headroom is not at stake in this phase.
- **Files touched:** `crates/svet-world/src/mips.rs`, `prefab/levels.rs`, `tests/clip.rs`,
  `tests/mip_vectors.rs` (new); `apps/flythrough/src/trees.rs`, `trees/grown.rs`, `run/far.rs` (the arm's
  pool, `far-read`), `cli/` and `hud/modes.rs` (`far-read`), `examples/world_budget/far.rs`.
- **Done when:**
  1. **Exact, CPU, `clip.rs`, under 1 s:** a 16 x 16 x 16 cube of one material reduces to 512, 64 and 8 solid
     cells; an empty prefab to 0, 0 and 0.
  2. **A property on deterministic code, CPU, `clip.rs`, under 1 s:** a 32-voxel cube kept at 96 of 256 by a
     hash with another salt reduces to between 1376 and 1696 cells at level 1, 135 and 249 at level 2, 4 and
     44 at level 3 (the expectations 1536, 192 and 24, five standard deviations each side). The three counts
     it prints are then pinned as a cross-platform vector in `mip_vectors.rs`, on both CI arms.
  3. `MipRule::Half`'s tests pass with no assert changed; `check-determinism.mjs` exits 0.
  4. **Exact, CPU, `run/far.rs` unit test, under 1 s:** the far pool is 16 M quads a level under `porous`
     in the `far-read` build and the shipped figure under every other arm and in a build without the
     feature.
  5. The log holds, on the forest, for the envelope, `porous-far` and `porous`: quads a far chunk and in
     the pool's bins (CPU, `world_budget`; read: 19.95 M, 22.14 M and 45.29 M at the vista); the far
     field whole at rest (far pending 0, no deferred sync) with the pool's top; the `far raster` scope as
     a ratio to the envelope's (RTX and RADV RENOIR, interleaved twice); Phase 1's error table and dots
     at the vista, the three arms in one batch on one binary after main's merge (the envelope's and
     `porous-far`'s tables in the log are an earlier binary's on the 8.4 M pool: both are retaken);
     stills of one tree at each level; a trunk's colour at level 1 in the albedo
     view (Phase 1 found `BARK` in the far copy and no pink in the code). No ruins run under a
     porous arm: the ruins hold no tree, their far copies are clumps and flower patches under
     `apps/ruins`' own `FAR_RULE`, and `--far-canopy` reaches the forest only (the log, "The ruins and
     the near shaded rows").

### Phases 5 to 7: moved

- **5, what the stores let go:** Plan 0142's Phase 2 (amendment 7).
- **6, the runner rehearsed, and 7, the owner's window:** Plan 0142's Phases 3 and 4.
- **The old Phase 8's removals, bars and tip readings:** Plan 0142's Phase 5.

### Phase 8: The tip as it closes
- **Owner skill:** dev
- **What:** No new mechanism. Main, holding Plan 0136's close, is merged in; the tests below defend that
  what stays in the tree costs a default run nothing; the close triggers are written.
- **Files touched:** `crates/svet-render/src/gpu_world/surface.rs` (a unit test),
  `apps/flythrough/src/cli/` (a test, if none holds the claim), `docs/plans/logs/0137.md`, this plan's log.
- **Done when:**
  1. Main with Plan 0136 closed is merged into the lane. If 0136 is not on main, that is a stop for the
     orchestrator, not a reason to merge `plan-0136` again.
  2. **Exact, CPU, `surface.rs` unit test, under 1 s:** `GpuWorldConfig::default().surface_tiles` is 0,
     and a store of 0 tiles fed a slab tracks no brick, allots no tile and queues no bake.
  3. **Exact, CPU, `apps/flythrough` unit test, under 1 s:** a build without `far-read` rejects
     `--far-canopy` and `--far-read` as unknown flags. The log names the test if one already holds it.
  4. **Noisy, a ratio in one batch** (RTX, High, the forest's default run, `--profiler-dump`, interleaved
     twice, three base runs for the spread): the frame and the `hit` scope at the tip are each at most 1.0
     plus the spread against main's binary. The `mirror` line's live bytes are logged beside main's.
  5. The gate tier passes under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`; clippy, fmt and `cargo deny` exit 0;
     `node scripts/check-budgets.mjs` exits 0 with no cap raised. The four `gpu_surface` tests' times in
     that run are logged (the 10 s line is the gate run's, quiet: `nfr.md` section 7).
  6. The close triggers and `scripts/loc.mjs`'s net lines against the plan's base are in the log.

## Data shapes

The container is Phase 1's item 4: the hit pass has ten sampled textures free and no storage buffer or
storage texture, so the cells are a texture it reads with `textureLoad`, bound as a storage texture only
in the bake's own layout. One 8192 x 8192 `r16uint` holds 1 048 576 tiles (128 MiB); a store over that is
an array. The index is 4 B a slot, a second texture or a spare word of the unit (read at Phase 2's start).

```rust
// illustrative: svet-render, one r16uint texel a cell, an 8 x 8 tile a surface brick
// bits 0..6, 6..12: the mean normal's octahedral code, two signed values in -31..=31 over 31
// bits 12..16: round(15 * the mean's length), at least 1 with a surface voxel; 0 is no tap
pub struct SurfaceCells { /* texture, the slot index, free tiles, stale units, drain cursor */ }

// svet-world, beside AnySolid and Half
pub enum MipRule { AnySolid, Half, Porous }
```

A surface voxel is an opaque voxel with a face neighbour that is not opaque. A cell's mean is over its surface
voxels; a cell with none stores 0 and is no tap. An index entry is set when its tile is written.

## Budgets

- **VRAM** (`nfr.md` section 3, 3 GB, met at 0.30 to 0.47 GB): the ceiling is 150 MB (answer 2). Read
  in Phase 2 (RTX, High's residency, `6e48a76e`), live tiles at 2 B a cell: ruins 17 MB, vista 87,
  hills 95, forest 122, cave 185; the index is a spare word of the slot, 0 B. The chunk-at-a-time seam
  keeps item 7a's `past` class (3 to 26 MB of those figures) and stays (amendment 6). The cave takes
  what it reads, inside section 3's 3 GB; the ceiling stands for scenes with a far field (answer 3).
  The store is off by default at this close, so no shipped figure moves; what it reserves when on
  (four layers of 32 MiB with a far field, six without) is Plan 0142's Phase 1.
- **RAM:** the store's CPU state reads 0.10 kB a live tile, 68 to 149 MB at the four big scenes
  (Phase 2). A reading with no line of its own under section 3's 4 GB; 0 with the store off.
- **Primary rays** (3.0 ms, missed outdoors on the RTX at 3.22 to 3.34 ms): untouched by a default
  run here; Phase 8's ratio reads it.
- **The far raster** (inside primary rays; 1.2 ms RTX, 6.1 ms RENOIR): porous copies take 2.27 times the
  envelope's quads in the pool's bins on the forest (3.51 at level 1, 1.37 and 1.02 at levels 2 and 3;
  CPU), `porous-far` 1.11 times. Phase 4 read its time as a ratio (the log, bar 4).
- **The far quad pool:** shipped at 9.5 M quads a level (28.5 M, 228 MB at 8 B a quad) by the owner's
  2026-12-12 raise from 8.4 M (25.2 M, 201.6 MB), a chore on main, so the ruins fit at High. On the
  forest the envelope takes 19.95 M, `porous-far` 22.14 M, `porous` 45.29 M. `porous` runs on 16 M a
  level (48 M, 384 MB) in the `far-read` build only. The shipped pool is the owner's pick in Plan
  0142's window.
- **The surface bake:** one dispatch a frame over at most 1024 stale tiles, none at rest (Phase 2).
- **Lavapipe:** each named GPU test under the 10 s soak line of `nfr.md` section 7, which is the gate
  tier's run on a quiet dev reference. A phase reads its tests alone under the shared lock; a parallel
  run beside other lanes' work is no reading. The close's gate run is the judge.
- **The close** writes no figure into `docs/nfr.md`: Phase 8's ratio defends that none moved. The
  primary rays, far raster, denoise and upscale lines are Plan 0142's.

## Risks & open questions

The risks of the read, the window and the removals moved with their phases to Plan 0142.

- **Code with no reader at the close.** The store, its bake and `MipRule::Porous` merge with no default
  path through them. They are Plan 0142's first phase, not unpicked arms: 0142's close removes whatever
  its window does not pick.
- **The cave near its reserve.** Its high water is 1 508 946 of six layers' 1 572 864 tiles (Phase 2). A
  brick left without a tile reads the face normal and is counted.
- **A mixed arm's light.** Under `porous-far` level 1 is a solid dome lit by level 2's porous store
  (the log, "The porous-far crowns at level 1"). The arm stays and is judged as that in 0142's window.
- **Stacked on Plan 0136.** This lane holds 0136's commits; it merges after 0136 does.
- **Determinism:** `MipRule::Porous` is integer and seeded, with a cross-platform vector. The cells are GPU
  floats in `svet-render`, outside the deterministic world; their tests are lavapipe's.
- **Threading:** the bake is on the render thread's queue, as ADR-0112's refresh is. No new thread.

## What this plan does NOT do

- **The band's read, the owner's window, any removal or image bar:** Plan 0142. ADR-0114 stays proposed
  until that plan's close.
- **A change to ADR-0112's column store or its read**, or the a-trous filter and the lighting grid (Plan 0136).
- **Coverage mips for the LOD-only ring, the dropped thin roof and the mip exposure at a chunk face:**
  `svet-world`'s mips, in the backlog; the far field draws the source's coarse cells, not those mips.
- **Fewer far quads or the far meshing off the render thread:** the backlog's performance entries.
- **Cards for far trees:** Plan 0116's Phase 6b, which now compares against the porous copies.
- **A mean albedo per cell, specular antialiasing, filterable shadow maps:** the first if a later reading
  finds albedo in the band's error; the others with Plan 0034's reflections.
- **Cloud shadows:** Plan 0035's cloud phases multiply the key at the read, the band's included.
- **Anything `svet-world`'s queries, collision or the logic reads.** No Windows run, no baseline-card reading.

## What this removes

Nothing at this close, and the reason: every removal waits on a read path that is not built (the
gradient in the hit, sky and temporal passes) or on the owner's pick in a window that has not run (the
envelope, `FarCanopy`, the normal modes). The table of what each store lets go is Plan 0142's, which
removes it in its Phase 5. The close reads `scripts/loc.mjs`: the net lines are growth, carried by 0142.

- **Carried to Plan 0142's close, not expiring here:** `--far-canopy` and its `porous` and `porous-far`
  arms, the `far-read` pool of 16 M quads a level, the surface store off by default, Phase 1's rig.
- **Stays:** `heldlit` as a reading hook; no bar reads it.

**Knob growth:** none at approval. The arms are one flag behind the `far-read` feature. The approval raised
no cap; the counter reads `--far-canopy` whatever its `cfg`, and Plans 0136's and 0140's closes lowered the
cap to main's count, so the owner raised the flythrough flags' cap to 208 on 2026-12-13 (`863cb08f`) until
Plan 0142's close lowers it again.

## Owner answers

1. **2026-12-11 (owner, relayed by the orchestrator; the recommended option of each question).** The plan is
   approved. 1 (a): surface cells in the mirror. 2 (a): porous far copies, judged beside the envelope in
   this plan's window. 3 (a): Phases 1 and 4 start now beside Plans 0136 and 0133; the render phases wait
   for 0136's merge and 0133's Phase 6. 4 (a): the dots bar's reference is the supersampled image. 5 (a): a
   candidate inside the control's spread leaves without a window arm. 6 (a): the blocky patches are this
   plan's if Phase 1 reads their source as a store read. No cap is raised (knob growth: none).

2. **2026-12-12 (owner, relayed by the orchestrator; the recommended option of each question).** 7 (a):
   sparse and near only cells, ceiling 150 MB, 2 B a cell over it with no new question. 8 (a): both porous
   arms to the window, `porous` at every level only in the `far-read` build on 16 M a level, the shipped
   pool his pick after the window. 9 (a): bar 2's 0.75 reads near-window pixels whose voxel is under two
   pixels; the seam class is held to 1.0 plus the spread. Apart from this plan he raised the shipped far
   pool from 8.4 M to 9.5 M quads a level so the ruins fit at High (a chore on main). No cap is raised.

3. **2026-12-12 (owner, relayed by the orchestrator; the recommended option).** 10 (a): the cave takes what
   it reads, about 200 MB of cells, inside section 3's 3 GB; the 150 MB ceiling stands for scenes with a
   far field; nothing more is built. From Plan 0136's question 6 (a), the same day: Plan 0033's bar 6
   (the far at most 1.25 times the near by the out-of-range share, at rest and on the pan) is this
   plan's, read by term against the reference image: Phase 8's bar 8.

## Owner questions (1 to 6: answer 1; 7 to 9: answer 2; 10: answer 3)

Recommended option first.

1. **The band's store.** (a) Surface cells in the mirror: about 70 to 110 MB (a guess), serves a crown's
   flank and underside, trunks and cave walls. (b) The far field's column store read inward: no memory, one
   store for the whole image, blind to those surfaces. (c) Both as arms in the window: more code to remove.
2. **Far crowns.** (a) Porous copies, judged beside the envelope in this plan's window; the envelope leaves
   if you pick them. (b) Wait for Plan 0116's card trial and judge all three there.
3. **Order.** (a) Phases 1 and 4 start at approval beside Plans 0136 and 0133 (they share no files); the
   render phases wait for 0136's merge and 0133's Phase 6; the window comes after 0136's. (b) The whole plan
   waits for both.
4. **The dots bar from Plan 0136.** (a) Its reference becomes the supersampled image: far dots at most 1.25
   times what that image itself holds. (b) It stays at `heldlit`'s count, which no shaded far field meets.
5. **Removals nobody can see.** (a) A candidate that reads inside the control's spread on every table leaves
   without a window arm. (b) Every candidate gets a key in the window.
6. **The blocky patches on the near ground.** (a) This plan takes them if Phase 1 reads their source as a
   store read; otherwise they go to the lighting root-fix with the reading. (b) They wait for the root-fix.

7. **The cells' size.** Phase 1's census read the drafted store (256 B on every live brick slot) at 346
   to 717 MB against an approved guess of 70 to 110.
   (a) Sparse and near only: a tile only for a full-detail brick that holds a surface voxel inside the
   far seam, found through 4 B a slot. Ceiling 150 MB: a scene over it takes 2 B a cell (the normal in
   12 bits, its length in 4) with no new question.
   (b) 40 cm cells, eight a brick, on every slot: 43 to 90 MB, softer normals.
   (c) As drafted, on every slot: 346 to 717 MB.
   (d) No cells: Phases 2 and 3 leave.
8. **Porous at level 1, and the far pool.** On the forest the envelope takes 19.95 M quads in the pool's
   bins, porous at every level 45.3 M; the pool held 25.2 M.
   (a) Both arms go to the window and no shipped pool changes yet: `porous-far` on the shipped pool,
   `porous` at every level only in the `far-read` build on 16 M a level (384 MB while that arm is on).
   The shipped pool is your pick after the window.
   (b) Levels 2 and 3 only, level 1 porous never read.
   (c) Raise the shipped pool now to 16 M a level.
   (d) The envelope stays and `MipRule::Porous` leaves the fly-through.
9. **What Phase 8's bar 2 calls the band.** (a) Bar 2's 0.75 reads the cells' own ground (near-window
   pixels whose voxel is under two pixels, item 7b's class); the seam class joins near and far at 1.0
   plus the spread. (b) Bar 2 stays on the seam class, where 83 to 90 % of pixels are the far field's.
10. **The cave over the ceiling.** At 2 B a cell the census puts the cave's tiles at 185 MB plus 11 MB
   of index (arithmetic; Phase 2 reads it): the cave has no far field, so every surface brick of its
   full window is inside the seam. Outdoors reads 14 to 97 MB.
   (a) The cave takes what it reads, about 200 MB, inside section 3's 3 GB; the ceiling stands for
   scenes with a far field. Nothing more is built.
   (b) Tiles only where a voxel can be under two pixels (past about 30 m of the eye): under the ceiling
   by a guess, and tiles are baked and freed as the eye moves.
   (c) No cells where there is no far field: the cave keeps the per-pixel gradient and the removal of
   `gradient27_normal` from the hit pass does not happen.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-12 | architect, taken on the recommendation, orchestrator, 2026-12-12 | 1 to 5 | The re-read after Phase 1 (log, "The re-read"): Phase 1 owes item 7 (the sparse census, the footprint classes, the patches on screen, the `canopy` drift); Phase 2 waits on question 7 with its container settled; Phase 4 gains the `porous-far` arm and reads what today's pool holds; Phase 5 takes item 7c and runs with or without the cells; the budgets carry the readings. No bar, pool or VRAM figure moved: those are questions 7 to 9. |
| 2026-12-12 | architect, on the owner's answer 2 | 2, 3, 4, 6, 7, 8 | Questions 7 to 9, each (a) (log, "The answers"): Phase 2 is the sparse near store at 2 B a cell, the one format, because the census reads 4 B over the 150 MB ceiling in the cave and the forest; Phase 4 takes both porous arms to the window, `porous` on a `far-read` pool of 16 M a level; Phase 8's bar 2 reads the near class under two pixels and the far pool is the owner's Phase 7 pick. The pool figures read the owner's raise to 9.5 M a level. Question 10 (the cave at 2 B is over the ceiling) is new. |
| 2026-12-12 | architect, on the owner's answer 3 | 1, 2, 4, 8 | Question 10 (a): the cave takes what it reads, about 200 MB, and the 150 MB ceiling stands for scenes with a far field. Phase 8 gains bar 8, Plan 0033's far-against-near bar from Plan 0136's answer 3, read by term on Phase 1's rig. Phase 4 names main's 9.5 M pool (`16f3da76`) and the ruins' 94 k of headroom as a reading to take. The forest's error table and dots are at the vista, where Phase 1's are, not "the 0033k tree pose": the three arms are retaken there in one batch (log, "Answer 3"). |
| 2026-12-12 | architect, taken on the recommendation, orchestrator, 2026-12-12 | 4, 6, 7 | The ruins take no `--far-canopy` arm and stay out of it: no tree stands there, so Phase 4 takes no ruins run under a porous arm, Phase 6 reads the ruins once and Phase 7 judges the far arms on the forest (log, "The ruins and the near shaded rows"). No bar, pool or scope moved. The same section reads the near shaded rows' rise as a stale `svet-render` in the `main-rig` binaries (Notes). |
| 2026-12-13 | architect, taken on the recommendation, orchestrator, 2026-12-13 | 6, 7 | `porous-far`'s level 1 crowns are the envelope's domes lit by level 2's porous store, on main's renderer and on Plan 0136's alike: ADR-0112's read mixes layers that this arm builds from two surfaces (log, "The porous-far crowns at level 1"). No code fault and no fix in this plan; the arm goes to the window named as what it shows. No bar, pool or scope moved. |
| 2026-12-13 | architect, taken on the recommendation, orchestrator, 2026-12-13 | 3, 5 to 8 | The split at day two and Phase 2's four questions (log, "The split and Phase 2's questions"). Phases 3, 6 and 7 and the old Phase 8 move to Plan 0142; Phase 5 goes to the backlog; Phase 8 is the tip as it closes. The chunk-at-a-time seam stays, the CPU state is a reading with no line, a store with a far field reserves four layers and one without six, and the 10 s line is the quiet gate run's. No bar, ceiling or pool moved. |
| 2026-12-13 | architect, on the owner's answer to Plan 0142's question 1 | 5 to 8 | The old Phase 5 leaves the backlog and is Plan 0142's Phase 2; 0142's runner, window and removals are its Phases 3, 4 and 5 wherever this plan's log table, its notes and `logs/0137.md` say 2, 3 and 4. |

## Implementation log

> Written by `dev`. Readings go to `docs/plans/logs/0137.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The reference and the split | dev | done: items 1 to 7 logged (amendment 1's 7a to 7d); the ruins cells (bar 8's baseline) and item 2's R1 dots read on the merge of `plan-0136` (`2defda8f`), with no main column for the ruins | 06f6c57c (wip), 3793416a, e3cd699f, 75b40d5a, 1dbfe4f4, e7e5714e, 4e54494e |
| 2: Surface cells in the mirror | dev | done-whens 1 to 6 logged (the log, "Phase 2"); for the architect: the chunk-at-a-time seam releases nothing outdoors, the CPU state, what a shipped store reserves | b8e97a61, 2c4008ba, 844c0dbd, 6e48a76e (wip), 8cbdf986 |
| 3: The band reads the cells | dev | moved to Plan 0142 Phase 1 (amendment 6) | |
| 4: Porous far copies | dev | done-whens 1 to 5 logged (5 on `p4m`, three arms; the ruins take no arm, amendment 4); the ruins envelope cell took no reference in 4000 frames | 54d9493a (wip), 6401f769, 42c43116, the bar 4 readings commit, 9a2cbedb, 1ecabf0d, 5cb29674, 17210fd7, 711bcef3 |
| 5: What the stores let go | dev | moved to the backlog (amendment 6) | |
| 6: The runner rehearsed | dev | moved to Plan 0142 Phase 2 (amendment 6) | |
| 7: The owner's window | human | moved to Plan 0142 Phase 3 (amendment 6) | |
| 8: The tip as it closes | dev | done-whens 1 to 4 and 6 logged (the log, "Phase 8"); 5 misses on one gate: `check-budgets.mjs` exits 1 on the merged tree, flythrough flags 208 over the cap of 207, for the owner (Notes); the gate tier is the close review's | 06b97fb9, 64ceaee3, dcdbaf5a (merges), 34fea39f (wip), committed with this row |

### Notes

- Phase 4: `apps/flythrough/src/setup.rs` and `crates/svet-world/src/grow/tests.rs` are outside the
  phase's files.
- **The binaries `main-rig`, `main-rig2` and `main-rig3` ran Plan 0136's `svet-render`** (architect,
  2026-12-12; the log, "The ruins and the near shaded rows"): every GPU reading the log labels `main`
  before `p4m` is 0136's renderer under main's fly-through. The near shaded rows' rise at `p4m` is
  that label, not main's merge. No bar is re-based: no bar of this plan is an absolute from those
  tables. Phase 1 item 1's `main` column exists only at the vista at High (`p4m`) and is not retaken:
  flagged for the owner as a reading dropped.
- **One target directory a checkout.** A binary a reading names is built into its own
  `CARGO_TARGET_DIR`, and its log line carries `--keys`' `lighting` word beside the commit.
- **Lane stacked on `plan-0136`** (`2defda8f`, holding main `318886a6`): Phase 2 is built and read
  on Plan 0136's renderer.
- Phase 2, where the build differs from the phase's text (the log, "What was built"): the store is
  `rgba16uint`, four cells a texel (`r16uint` is no storage format without a device feature), 2 B a
  cell as planned; the index is header word 10 of the brick's slot, written by a second dispatch that
  binds the pool read-write; one dispatch a frame over the batch (at most 1024 tiles), not one a
  brick; the stale set drains in coordinate order, not nearest first; the store keeps six face
  layers a tracked brick on the CPU (about 0.1 kB a live tile) so a brick-granular feed stales
  exactly 8 and 1 bricks; a neighbour the store does not track counts as not opaque.
- Phase 2, outside the phase's files: `gpu_world/slot.rs`, `gpu_world/readings.rs`, `lib.rs` (the
  `debug` re-exports), `settings/tests.rs`, `shaders/` composed in `frame/compose.rs`,
  `apps/flythrough/src/run/{mod,far_read,surface_census}.rs` and `profiler/names.rs` (the census
  run's store line, three profiler rows). Public API: `GpuWorldConfig::surface_tiles` (0, the
  default, is no store) and `surface_radius`. The store is off in every run but `--far-read census`.
- If the window's pick is a porous arm, whether the ruins' clumps take `MipRule::Porous` is a question
  for Plan 0142's Phase 4; nothing here builds it.
- **Phase 8, done-when 5 unmet as stated: `check-budgets.mjs` exits 1** on the tree after main's
  merge, `flythrough flags -> 208, over its cap of 207`. Plan 0136's and Plan 0140's closes lowered
  the cap to main's count; the row over it is this plan's `--far-canopy` (behind `far-read`; the
  counter reads the row whatever its `cfg`). "What this removes" says knob growth none and that the
  approval raised no cap. No cap is raised and no flag moved here. `ci-cheap.mjs` reads 18 of 20 for
  the same cause.
- Phase 8, done-when 1: `plan-0136`'s tip was merged once more (`06b97fb9`) on the orchestrator's
  word before Plan 0136 was on main, against the done-when's text; main followed twice (`64ceaee3`,
  `dcdbaf5a`). The merges resolved conflicts in `docs/adrs/README.md` and `docs/plans/README.md`.
- Phase 8, done-when 4: three rounds in place of "interleaved twice, three base runs" (the
  orchestrator's batch), and taken twice. The first batch is no reading (the CPU cap lifted inside
  it and every GPU scope moved together in its third round); the retake with the order turned is
  the one logged against the bar.

### Close triggers

- **What shipped:** feature, off by default. Phase 1's reference rig and census (`far-read`), Phase
  2's surface cell store and bake (`GpuWorldConfig::surface_tiles` 0 by default: no store, no
  texture, no dispatch), Phase 4's `MipRule::Porous` and the `--far-canopy` arms (`far-read`).
  Nothing reads the cells and no default image moves.
- **Public API changed:** `svet-world`: `MipRule::Porous`. `svet-render`:
  `GpuWorldConfig::surface_tiles` and `surface_radius`; under `debug`, `SurfaceStats`,
  `SurfaceBakeRun`, `surface_stats`, `surface_tile`, `read_surface_cells`, `read_surface_index`,
  `surface_bake_run`, `drain_surface_cells`, `tile_texel`, `decode_cell`, `TILES_ROW`,
  `LAYER_TILES`, `TILE_BYTES`. Shaders: `surface_bake.wgsl` (new); header word 10 of a brick's
  slot is the surface index. Fly-through, `far-read` only: `--far-canopy`, `--far-read census`
  and `reference`. `CHANGELOG.md` is not in the lane's diff.
- **Budget readings:** no `docs/nfr.md` figure is written. The default forest run at the vista,
  RTX 3080 Laptop, High, 1920 x 1080, tip `dcdbaf5a` over main `3404d1e5`, medians of three
  interleaved pairs in one exclusive hold, the CPU free: frame p50 0.9845 (bar 1.0482), `gpu:hit`
  0.9872 (bar 1.0484); `mirror` live bytes 436 361 004 in both. With the store on (Phase 2, RTX,
  High, `6e48a76e`): live tiles 17 to 185 MB at the five scenes, CPU state 20 to 149 MB. The far
  pool under `porous`: 16 M quads a level, 384 MB, `far-read` only (Phase 4). Net lines by
  `scripts/loc.mjs`, `dcdbaf5a` against main `3404d1e5`: Rust code +1 897, Rust test +671, WGSL
  +83. Knobs by `check-budgets.mjs`: flythrough flags 208 against main's 207 and a cap of 207;
  the other three counts as main's.
- **Gate at the tip:** on `dcdbaf5a`'s tree, 4 jobs and a 6G cap: `cargo build --workspace` exit
  0; `cargo clippy --workspace --all-targets --features
  flythrough/wasm,flythrough/profiler,flythrough/far-read -- -D warnings` exit 0; `cargo fmt --all
  --check` exit 0; `cargo deny check` exit 0; `cargo nextest run --workspace --profile quick` 1676
  run, 1676 passed, 55 skipped; **`node scripts/check-budgets.mjs` exit 1** (flythrough flags 208
  over 207) and `node scripts/ci-cheap.mjs` 18 of 20 for it. Not run: the gate tier, the sole pass
  and the doctests (the close review's). `gpu_surface` alone on lavapipe: the log, "Phase 8".
- **Outstanding `human` phases:** none here; the window is Plan 0142's Phase 3.
- **Close fix pass (2026-12-13):** the close review's gate failed `gpu_frame`'s two pinned counts
  (14 compute pipelines against 12): `Frame::new` built the surface bake's two with no store. They
  are now built at the first frame that finds `surface_store()` (a `OnceLock`, as the marcher's
  lazy pipelines), so a default frame builds 12 again; the header-word comments name word 10 as
  the surface index. After merge `9455c469` (main `20d870e0`, Plan 0139): CI's clippy line and fmt
  clean; quick 975 of 976 (`porous_far_takes_the_envelope_near_and_the_porous_rule_past` timed out
  at 30 s under load, 18.2 s alone); gpu tier over the change's binaries on lavapipe, shared lock,
  265 of 265 in 1252 s, `gpu_frame` and `gpu_surface` among them (logs `live/fix-*.log`).
- **Close review (2026-12-14, a fresh session) at `773cc7f7`:** the fix builds nothing of the store
  in a default run (`SurfaceBake::default()`, the pipelines in a `OnceLock` reached only from
  `dispatch_surface`, which runs only with `surface_store()`; the pipelines hold no size of the store,
  so a store sized later binds as one sized first); the merge's `far_read.rs` keeps main's fill step
  first through `own_step`. On lavapipe, shared lock, 12 jobs and a 16G cap, after
  `scripts/build-guests.sh`: the gate tier 2086 run, 2086 passed, 313 skipped (1790 s, load 2.45 at
  the start); the sole pass (`test-changed.mjs --profile gate --sole --since main`) 6 of 6; doctests
  21 passed, 0 failed; `ci-cheap.mjs` 20 of 20. Net lines by `scripts/loc.mjs` against main
  `20d870e0`: Rust code +1 903, Rust test +671, comments +418, WGSL +83.

## Followups

From the close reviews (2026-12-13 and 12-14, fresh sessions; the first failed the gate on `gpu_frame`'s pinned
pipeline count, fixed in `773cc7f7` and re-reviewed). Every item is Plan 0142's or a chore beside it.

- **The flag cap.** `scripts/budgets.json` holds the flythrough flags at 208, the owner's dated raise
  of 2026-12-13 (`863cb08f`) for `--far-canopy`, in place of this plan's "knob growth: none" and
  Phase 8's "no cap raised". `check-budgets.mjs` exits 0 at the close. Plan 0142's close lowers the
  cap to 207 again when the arm goes, or carries the owner's answer on what it keeps.
- **Carried to Plan 0142, not expiring here:** `--far-canopy` (`envelope`, `voxels`, `porous`,
  `porous-far`), the `far-read` pool of 16 M quads a level, the surface store off by default with
  `GpuWorldConfig::surface_tiles` and `surface_radius`, `--far-read census` and `reference`. Each
  leaves at 0142's close unless its window picks it.
- **`porous_far_takes_the_envelope_near_and_the_porous_rule_past` crosses the quick tier's 30 s
  kill under load** (minor): 9.7 to 18 s alone, killed at 30 s in four quick runs under the lanes'
  load, 47.2 s in the close's gate run (the gate's slowest test; the gate profile does not kill). A CPU test takes no soak or sole mark (`.config/nextest.toml`); the fix is a shorter test with
  the same claim: each of its six `at` calls builds every tree variant and its far copies through
  `classic_items`, where one variant a canopy arm is all it compares. Before 0142's Phase 1, or the
  first lane whose quick tier it kills.
- **`MipRule::Porous` on a chunk** (nit): `ChunkMips` under the rule hashes chunk-local
  coordinates (origin 0), so every chunk would repeat one pattern of holes. No caller passes it
  today; a terrain or ruins use (0137's note on the ruins' clumps) passes the chunk's origin.
- **Phase 1 item 1's `main` column** exists only at the vista at High and is not retaken (Notes):
  a reading dropped, for the owner.
