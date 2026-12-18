# 0145: Stable light while the world loads

> **Status:** done (2026-12-18)
> **Owner answers:** approved 2026-12-15 with the recommended answers: `--no-record-hold` and its row and field leave in Phase 6; the caster order is a public sweep on `svet-world`'s `StreamView`; ADR-0118 and ADR-0119 accepted.
> **Created:** 2026-12-15
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0118 and ADR-0119 (accepted, this plan's); ADR-0103, ADR-0116, ADR-0079, ADR-0108
> **Runs:** look track, first; after Plan 0131 is on main (the same lines of `pair.wgsl` and `temporal.wgsl`).
> **Source:** [the light-on-load spike](../../reviews/2026-12-15-light-on-load-spike.md); the owner
> took its six recommendations on 2026-12-15.
> **Readings** go in `docs/plans/logs/0145.md`.

## TL;DR

While a place loads, a pixel passes through three light models that do not agree, and the
owner sees it: a giant's trunk black for 7 to 11 s, open hills that darken for about 90 frames
after a chunk column lands, sun shadows that grow for 20 s on the ruins, black stripes on a
cliff. This plan makes what shows meanwhile stable; it does not make the load shorter. Four
changes, a test first: a headless GPU test that reproduces the dark step and names its source;
a covered face with no record traces its sky (ADR-0118) and is never black; the coarsest
level's casters toward the sun fill before finer levels in view (ADR-0119); a stand-in far
record reads its sun term at its own cell's footprint; then the dark step's fix, by what the
test found. No knob is added and one arm leaves. The first thing seen is Phase 1's table of
the key slot's source and value per frame over a landing column.

## Context & problem

- **The readings** are the spike's section 1 (RTX 3080 Laptop, main `adf93499`, High,
  `--pre-roll near`, the binary's second run): the giant's trunk (2,3,5) against (25,23,23)
  settled; open hills (102,130,65), then (68,91,48) at 10.6 s, settled (98,125,63); the
  ruins' ground under the lake (116,116,77) falling to (30,42,40) over 18 s; the left
  cliff's row deviation 6 to 7 against 1 settled.
- **The models** (the spike's section 2): A, a far record (its level's prefiltered sun term,
  a sky pair from the binary column seed); B, a face with no record (ADR-0103's held value,
  the column horizon for the sun); C, a face with a record.
- **Four causes.** (1) B under a crown: both terms come from the column map, which reads a
  crown as a roof; `--no-record-hold seeded` is never black there. (2) and (4 i) A on level
  3 at close range: one value a column cell, read at a footprint far under the cell, so the
  record's own class and its hard line show. (3) The sun missing over a landed chunk column
  for about 90 frames: **not pinned**; not a missing record, not a terrain shadow. (4 ii) The
  horizon walk ends lit at the first point no level holds, and the fill is in view first, so
  a caster toward the sun and out of view is absent longest: read from code, not proven.
- **Rule broken:** the owner's "no waiting for light" (a stable approximation while baking)
  and ADR-0076 rule 6. Consumer requirement: the streaming world of `project-context.md`.
- **Budgets:** `docs/nfr.md` section 2, Lighting (4.0 ms) and Denoise (2.0 ms, missed
  outdoors today); section 5, the far field's rings.

## Decision

Fix each cause where it is made, and keep one look per state:

- **Cause 1:** under its own column top a no-record face casts the sky ray, seeded from
  ADR-0103's capped value; in the open it stays held (ADR-0118). We rejected a fixed floor or
  a higher `COVER_CAP` (a constant cannot tell a crown from a cave roof) and keeping `held`
  (a black trunk for 7 to 11 s).
- **Cause 4 (ii):** the coarsest level's clip chunks that lie toward the key light from the
  view fill before any finer level (ADR-0119), and the horizon walk falls through to the
  next coarser level at a tile whose chunks are not all mirrored (its Outcome, 2026-12-16).
  We rejected ending the walk shadowed at an absent tile: everything unfilled goes dark.
- **Causes 2 and 4 (i):** `lit_read` takes a stand-in record at a footprint no smaller than
  its own cell. We rejected a constant on level 3's light: level 3 reads right on open
  ground (102 against 98), so a constant darkens the hills to fix the woods.
- **Cause 3:** fixed in Phase 5 by what Phase 1's test names; the two candidates are stated
  there. No mechanism is committed before the reading.

## Architecture diagram

```mermaid
flowchart LR
    subgraph svet-world
        V[StreamView: cone + key-light sweep] --> Q[Queue::take: coarsest in view, coarsest casters, finer in view]
    end
    subgraph svet-runtime
        K[key light direction] --> V
    end
    subgraph svet-render
        Q --> T[sun-term tiles, column maps]
        T --> L[lit_read: footprint at least the record's cell]
        N[no-record face] -->|open: held| P[sky pair]
        N -->|covered: sky ray, seeded| P
        L --> S[temporal: key slot]
        P --> S
    end
```

## Implementation phases

Each phase is one dev brief and one commit, on main with Plan 0131 merged. GPU tests run per
phase on the RTX by binary; lavapipe is the close's. Load strips are `flythrough --headless
--adapter RTX --profile high --bake-thread on --pre-roll near`, the binary's second run, at
the spike's three poses, patches as the spike read them. Strip figures are readings unless a
phase says bar. Timing is ABBA on the RTX under the exclusive lock, `--profiler-dump`, self
p50; the allowance is the larger of 0.1 ms and 5 % of the base's scope.

### Phase 1: The dark step, reproduced in a test
- **Owner skill:** dev
- **What:** A strip first reads whether the step still shows on main. Then a lockstep GPU rig
  lands one chunk column as a fill does, in two parts with the sun term's pass held between
  them, and reads the key slot's source and value at that column's pixels every frame, with
  the sun-term tile's state beside it. Exploration of cause 3.
- **Files touched:** `apps/flythrough/tests/gpu_load_light.rs` (new binary `gpu_load_light`),
  `crates/svet-render/src/frame/readings.rs` and `gpu_world/readings.rs` (a tile's state by
  coordinate, if no reading has it), `docs/plans/logs/0145.md`.
- **Done when:**
  - First, a reading: the biomes strip as the spike ran it (no `--far-read`, the binary's
    second run, under `perf-lock.sh rtx` beside working lanes, as the spike's was), a still
    every 8 frames from 8 to 330 and the last one, each opened beside the last. The log names
    the frames that show a dark region the last frame lacks, or says none does; if none does,
    the same strip on `adf93499` in the same batch says whether the spike's step still shows
    there. The step is a region, not a patch mean: it has a stepped edge, ends on chunk
    column edges and is absent at rest (`biomes-dense-f00228.png`).
  - `a_landed_column_keeps_its_sun` is marked `#[ignore = "soak"]`, its assertion Phase 5's
    claim: the key value at a pixel of the landed column, lit when settled, is at no frame
    after the column's last chunk lands under its settled value less 0.1. The rig, with the
    far field whole and at rest: a first part of the held column lands that leaves the
    tile's tops under their settled heights, and the pass walks the tile; then
    `debug::hold_sun_term` holds the pass (the stand-in for a fill's queue, which serves the
    never computed, then the stale nearest first, at a fixed count a frame), the rest lands,
    90 frames are read, the pass is released and 30 more are read. Both orders run: the
    lower chunks first, and the top chunk first.
  - On main the test fails, and the log holds its per-frame table (frame, source word, key
    value, tile state: absent, never computed, stale, computed) for the 120 frames, per
    order, with one sentence naming what the table shows: a stale tile's term (its last
    walk's fraction and shadow line, `store_own_visibility`) read against tops written
    since, or neither. The key slot's source switch is not a candidate: under the default
    a store face and a far record both tag the horizon, and `key_far_fade` is monotonic
    between two sources' values within 16 frames.
  - If the test passes in both orders, the phase stops for the architect with the strip's
    reading and the table. 740 s on lavapipe for the two orders (measured), so it stays soak.
  - A reading, no claim: what the column's pixels show before its first chunk lands (the
    log's run 4).

### Phase 2: A covered face with no record traces its sky
- **Owner skill:** dev
- **What:** In the no-record sky path (`store_sky_fallback`, `no_record_value`), a face whose
  lifted point is under its own column top returns no held value, so the light pass casts
  the sky ray, seeded from the capped chain value as `seeded` does; an open face stays held.
  `shade.wgsl`'s `sky_chained` follows.
- **Files touched:** `crates/svet-render/src/shaders/pair.wgsl`, `temporal.wgsl` (or
  `store_read.wgsl`, where Plan 0131 leaves the path), `shade.wgsl`,
  `apps/flythrough/tests/gpu_no_record.rs`, `docs/plans/logs/0145.md`.
- **Done when:**
  - Exact property, `gpu_no_record`: new `a_trunk_under_a_porous_crown_is_lit_before_its_bake`
    (a column under a crown of leaves with gaps, its chunk held out): from the 16th frame the
    trunk faces' sky visibility is at least half their baked record's, and the source word
    reads a ray, not held. About 8 s on lavapipe, a guess.
  - Exact: the binary's three existing tests pass unchanged in claim:
    `a_closed_box_s_unbaked_floor_reads_at_most_its_record_and_the_cover_cap` (a closed box
    traces to 0), `a_floor_under_a_slab_shows_sky_before_its_chunk_bakes`,
    `a_landing_reaches_its_record_by_frame_16`. An open face's value is bit-equal to the
    base's (`held`).
  - Noisy, one bar: sizes vista with the bake starved (`--bake-slice 0.1,0.1,0.1`), two ABBA
    pairs against `--no-record-hold seeded` on the base: `gpu:light` plus `gpu:temporal` is
    at most the seeded arm's plus the allowance (the whole-screen ray bounds the covered
    share).
  - Readings: the same sum against the base's `held`; the sizes strip's trunk patch per
    still (the spike's bar, a reading here: never under half its settled value).

### Phase 3: The coarsest level's casters before finer levels
Amended, taken on the owner's answer, 2026-12-16: the walk falls through at an absent tile.
- **Owner skill:** dev
- **What:** `StreamView` takes an optional sweep (a Q14 direction and a reach in voxels); a
  coarsest-level clip job whose chunk lies in the cone swept along it goes after the
  coarsest in view and before every finer level. The horizon walk falls through to the next
  coarser level at a tile whose clip chunks are not all mirrored (ADR-0119's Outcome).
- **The mark:** one `u32` per level tile in the chunk table buffer (`chunk_table`), after the
  clip levels' entries: `far.table_base + 3 W^3 + (k - 1) W^2` plus the tile's wrapped slot.
  It is non-zero while a chunk of that column of the window that the level's fill holds at
  rest is `ABSENT`. `flush_far` writes it with the column's tile; `hold_clip_entry` dirties
  the column on every hold (today only on one with a sheet); `free_clip` and a window move
  already do (a z move too); `set_far` starts every mark set. The mark is part of the
  version `SunTerms::written` compares, so its clearing stales the strip as a tops write does.
- **The walk:** `level_box` passes over a level whose tile is marked when a coarser level's
  window holds the point; the coarsest level is read as today. `span_tallest` and
  `column_descend` read through `level_box` and need no rule of their own (the descent
  already drops a box not under its size).
- **Files touched:** `crates/svet-world/src/stream/clip.rs`, `stream/workers.rs`,
  `stream/mod.rs`, `crates/svet-render/src/gpu_world/far.rs` (the order and the marks),
  `gpu_world/sun_term.rs`, `gpu_world/readings.rs` (the marks, a reading),
  `shaders/key_horizon.wgsl`, `crates/svet-runtime/src/streaming.rs`, the fly-through's view
  calls (the log's list), `apps/flythrough/tests/gpu_load_light.rs`, `docs/consumer-guide.md`.
- **Done when:**
  - Exact, `svet-world` unit tests (under 1 s each): with a view and a sweep set, `Queue::take`
    pops every coarsest job in view, then every coarsest job in the sweep, before the first
    finer job in view; with no sweep the pop order is today's, key for key; the sweep moves
    no chunk's content (the residents' hash after the fill equals the base's).
  - Exact, `gpu_load_light`: `a_caster_out_of_view_lands_before_the_finer_levels` (a ridge
    behind the camera toward a low sun, the view on flat ground): the ridge's coarsest chunk
    is mirrored before the first level-1 chunk in view, and the ground pixel in its shadow
    reads shadowed from that frame on; the control (no sweep) reads it lit at that frame.
    Where the sun term's queue alone delays the shadow past that frame, the log names the
    frames (mirrored, tile written, strip walked) and the phase stops for the architect; the
    bar is not loosened in the lane. Born soak if over the line.
  - Exact, no change at rest: after the fill every level tile's mark is clear (a test in
    `gpu_load_light` on the hills rig, by the marks' reading), and the key slot of a fixed
    view of that rig at rest hashes bit-equal to the commit before the fall-through; both
    hashes in the log.
  - The start's stage still waits for the coarsest level in view only (ADR-0116): the first
    frame's time on the ruins and the forest, one pair each, a reading.
  - Readings: the lake strip's ground patch per still; seconds until level 1 is whole in
    view, change against base, hills and ruins (the spike's guess: 1 to 3 s later on the
    hills, more on the ruins).

### Phase 4: A stand-in record reads at its cell's footprint
Amended on the recommendation, 2026-12-16: a stand-in's taps take no face-normal offset.
Amended, taken on the owner's answer, 2026-12-16: the store's wall sample takes the inner
column, and the test checks the lit side's level.
- **Owner skill:** dev
- **What:** `lit_read` (`sun_term.wgsl`) reads a stand-in record (its level nearer than its
  switch distance) at a footprint of at least its own cell, own class 0, taps at the hit; a
  ring record keeps today's read. `store_geometry` (`far_sun.wgsl`) takes a wall's sample on
  the inner layer column where the outer has no surface.
- **Why the second change:** with the own class at 0, the taps' point is the only term of
  the read that follows the face normal; it moves a quarter of the tap spacing where
  neighbour pixels hit a stepped face's x and y sides (read from the code; the bar confirms
  it). Not the cell's centre: one value per cell is a step at the cell's period.
- **Why the store fix:** the architect's code reading of 2026-12-16 (the lane's
  `live/p4-reading.md`; the dev copies its findings and figures into the log) found the last
  step's cause. `store_geometry` sizes a cell's wall by the drop to its neighbour but samples
  the wall's normal only on the outer layer column; on a face off the grid the riser sits on
  the inner column in every other map-cell row, the sample finds nothing, and the wall keeps
  the up mean's normal (0.795 on the cliff, against the real wall's 0.637). The hit's jump at
  the stand-in's silhouette then reads the two cells' contrast as a step of 0.111. Measured
  with the fix in a throwaway tree on `3a888865`: largest step 0.008, 0 of 45 493 pairs over
  0.05, key mean 0.644 (against 0.724). A footprint floor of two cells also met the step
  (0.016) but read the mean at 0.385, a darkening; rejected, and the level check below
  exists to fail it.
- **At rest:** the store is shared, so ring records and the near map read the corrected wall
  too. A stepped wall off the grid shows its own facing's sun term in every map-cell row,
  where today every other row shows the up mean's: those rows move to the wall's value,
  darker where the up mean faced the sun better (the cliff, 0.795 to 0.637), brighter where
  the sun grazes the top and faces the wall; the rows stop alternating. Walls on
  the grid and open ground do not move (the outer column already holds their surface).
- **Files touched:** `crates/svet-render/src/shaders/sun_term.wgsl`, `far_sun.wgsl`,
  `far_field.wgsl`, `hit.wgsl` and `temporal.wgsl` (the callers' `least`),
  `apps/flythrough/tests/gpu_far_field/sun.rs`, a moved golden's baseline (below),
  `docs/plans/logs/0145.md`.
- **Done when:**
  - Exact property, `gpu_far_field`: `a_stand_in_cell_shows_no_column_stripe` (level 3 alone
    mirrored, a cliff 27 degrees off the grid across a shadow line): along a pixel row on the
    lit side no two neighbours' key values differ by more than 0.05, where the base reads a
    largest step of 0.195 and the footprint clamp alone 0.096 (RTX, measured). About 8 s on
    lavapipe, a guess.
  - Exact, the same test: the lit side's key mean is in [0.594, 0.694], within 0.05 of the
    0.644 the code reading measured with the store fix (the test's comment cites it), so a
    change that darkens the stand-in (the two-cell floor's 0.385) or keeps the fallback
    (0.724) fails.
  - Exact: no golden with every level whole changes, other than by the store fix
    (`gpu_far_field`, `gpu_outdoor_golden`, `gpu_ruins`, the soak-marked ones by name). With
    every level whole no read is a stand-in, so a move there is the store's: it is
    re-blessed only with a still pair (base and tip, opened) in the log whose differences
    are stepped walls' light and that names the store fix as the cause. A golden that moves
    anywhere else stops the phase for the architect and is not re-blessed.
  - Reading: the ruins' start strip, the left cliff's row deviation per still (the spike's
    bar, a reading here: at most 1).

### Phase 2b: A covered face where no ray is drawn stays held
Taken on the owner's answer, 2026-12-16. Runs after Phase 4, before Phase 5.
Amended, taken on the owner's answer, 2026-12-16: 2b lands on its exact bars; the a-trous
bar moves to Phase 6's rest batch.
- **Owner skill:** dev
- **What:** Phase 2 sets `vis.a = 1` on every covered no-record face, so the a-trous filters
  it even where `sky_sample_read` is false and no ray is drawn (nearer than about 24 m). In
  `shade_px` such a face keeps the held answer: no `vis.a`, ADR-0113's pass-around, the held
  value it shows now. A face that draws its ray is unchanged.
- **Files touched:** `crates/svet-render/src/shaders/shade.wgsl` (`shade_px`, `sky_chained`'s
  caller); `store_read.wgsl` (`no_record_holds`) only if the temporal pass's held read must
  follow; `apps/flythrough/tests/gpu_no_record.rs`; `docs/plans/logs/0145.md`.
- **Done when:**
  - Exact, `gpu_no_record`: new `a_near_covered_face_with_no_ray_is_held` (the slab rig,
    light history on, the covered floor nearer than the far normal's band): its word is
    held, its `vis.a` 0, its value bit-equal to the Phase 4 tip's. The slab and box tests'
    covered-floor word moves back to held where their rig draws no ray; their values do not
    move. `a_trunk_under_a_porous_crown_is_lit_before_its_bake` passes unchanged.
  - Reading, no bar: the cold-load cell (RTX 3080 Laptop, High, sizes vista,
    `--bake-slice 0.1,0.1,0.1`, 600 frames, self p50 of the last 240), two ABBA pairs against
    the Phase 4 tip: `gpu:atrous` and `gpu:light`. Taken (indicative, CPU capped): a-trous
    1.81 and 1.84 against the tip's 1.72 and 1.74, light inside the allowance. The load-time
    a-trous cost is far covered faces that draw their ray, which 2b does not touch; its bar
    is Phase 6's, at rest.
  - A still pair at the same cell, frame 600, the Phase 4 tip beside this one: no visible
    change near the camera; the log names the largest channel difference over the near
    floor and trunk patches.
- **Deviations, accepted:** the "no ray drawn" test is a `sky_ray_drawn` helper in
  `walk.wgsl` (the light history's setting and the far normal's weight), not this frame's
  history bit, which held every pixel at a history reset; the light and temporal passes both
  read it, so `pair.wgsl`, `temporal.wgsl` and `walk.wgsl` join the files. The new test's far
  normal band is [0.1, 0.2] pixels, not the profiles' [4, 8], under which the slab rig's
  floor draws the ray at every pixel.

### Phase 5: The dark step's fix
Amended on the recommendation, 2026-12-16: Phase 1's rig named the stale near tile. Amended
again, taken on the recommendation, orchestrator, 2026-12-16: the strip's region is the same
fault one layer out (stale clip-level tiles read by far-raster pixels; reading in
`docs/plans/logs/0145.md`, Phase 5). Amended on the recommendation, 2026-12-17: `flush_far`
drains every level column whose drawn chunk changed in the same sync before applying the time
budget to the scroll/free backlog, and splits `far.rs` under the 1200-line source cap.
- **Owner skill:** dev
- **What:** A sun-term tile whose texels change (its tops, or for a level tile its Phase 3
  absent mark) is cleared to not computed at the write, near and level alike, with its store
  texels; `flush_far` flushes every level column whose drawn clip chunk changed in the same
  sync ahead of the time-budgeted backlog, and splits `far.rs` within the 1200-line cap.
- **Reads while not computed:** a near hit over a not-computed cell reads the hit's walk over
  the live tops (`key_walk_visibility`), not a coarser layer; a level hit reads the next
  coarser computed layer or the walk (`lit_read`'s fall-through in `far_field.wgsl`
  `far_hit_record`, and `FAR_WALK`, both there today; `lit_layer` returns not found when the
  tap holding the hit itself is not computed).
- **Why the walk:** a level-1 map cell is 4 voxels, and `store_own_visibility`'s up-face test
  reads its top over a near hit beside a step as an overhang and returns 0 (read from the
  code). A written tile's 3 x 3 and its strip keep their store: their tops did not move.
  Phase 3's mark is not shared: the store's computed bit already marks the tile.
- **Why level tiles too:** while the near tiles fill the pass's 128-tile cap (Phase 5 makes
  them never computed, their strips stale more), a re-written level tile kept its stamp and
  store and stayed stale 100 to 200 frames; the env-gated experiment that cleared it read at
  most 1.0 % on the strip in three runs of four (control 16 to 23 %).
- **Why drawn columns flush in the same sync:** the `--far-read shadow` reading of 2026-12-17
  (`live/p5-diag/run1/run.log`) showed ~480k dark L1/L2 pixels with `books [0, 0, 74992]` and
  `hit_walks false` for 226 consecutive frames (f48 to f274; `run1` 23.2 % -> 21.7 %, `run2`
  10.3 % at f152 to f232): `upload_queue` writes draws (`write_draw`) and `flush_far` flushes
  all `table_dirty` entries immediately so newly uploaded meshes render on that frame, but
  `upload_queue` already spent `sync_budget_time` (6 ms), so `flush_far`'s `far_time_spent`
  tripped after 1 column tile a frame (in lexicographical coordinate order). Measured drain
  cost: ~195 tiles in 6.2 ms (~32 us a tile), so flushing the ~7 to 30 columns whose drawn
  chunks changed in a sync costs ~0.25 to 0.96 ms. Track those columns in `FarState`
  (`urgent_columns`, inserted on `write_draw` and in-window `free_clip` of a drawn chunk),
  flush all of them first (removing them from `dirty_columns`), then check `far_time_spent`
  once before draining the remaining scroll/free `dirty_columns` (guaranteeing at least one
  non-urgent tile only when no urgent column flushed). Scroll frames and free uniform entries
  keep their time-budget guarantees unchanged.
- **Files touched:** `crates/svet-render/src/gpu_world/columns.rs` (`ColumnMap::flush`,
  `clear_store_tile` made layer-aware for the level store's array layers),
  `gpu_world/sun_term.rs` (`SunTerms::written_marked`: the stamp, stale bit and causes reset
  for every layer, not only `NEAR`; its unit tests' counts), `gpu_world/far.rs` and a new
  sibling submodule under `gpu_world/far/` (`flush_far` clears a level tile's store texels
  when its texels change, flushes `urgent_columns` in the same sync before the time-budgeted
  backlog, and splits `far.rs` to at most 1200 lines), the level-3 store mips (the second
  texture of `level_store_textures`, two mips over level 3: a cleared level-3 tile's texels
  there are cleared too, or not read while the tile is not computed),
  `shaders/sun_term.wgsl` (`store_own_visibility`, `lit_layer`),
  `crates/svet-render/tests/gpu_mirror_tiers.rs`, `apps/flythrough/tests/gpu_load_light.rs`.
  Optional: a level-1 twin of `a_landed_column_keeps_its_sun`, its clip chunks held by
  `debug::hold_clip`.
- **Done when:**
  - Exact, `gpu_mirror_tiers`: new
    `a_drawn_clip_chunks_column_flushes_in_the_same_sync_under_budget` (about 1 s on
    lavapipe): with lower solid clip chunks already mirrored and `Computed`, two higher
    `Cells` chunks in distinct non-first columns upload in one sync under
    `sync_budget_time = Some(2 * step)` (`stepping_clock` on `SyncPoint::Uploaded`) alongside
    a backlog of other dirty columns; at the end of that single sync both uploaded columns
    hold their new higher tops (`debug::far_column_texels`) and `SunTileState::NeverComputed`
    (`debug::sun_term_state`), while the non-uploaded dirty columns remain pending for later
    syncs. Both existing budget tests in `gpu_mirror_tiers`
    (`the_far_fields_column_tiles_stop_at_the_syncs_time_budget` and
    `uniform_air_entries_take_none_of_a_syncs_time_budget`) pass unchanged.
  - Exact, `gpu_load_light`: `a_landed_column_keeps_its_sun` passes as Phase 1 wrote it, in
    both orders, on the RTX; 740 s on lavapipe, so it stays soak and the close's area soak
    runs it there. A twin with the column in shadow reads no frame above its settled value
    plus 0.1.
  - Exact: no golden changes (the goldens are at rest, where no tile is written);
    `crates/svet-render/src/gpu_world/far.rs` and its new submodule are each at most 1200
    lines (`check-file-size.mjs`).
  - Noisy, one bar: the biomes strip as Phase 1 ran it (stills every 8 frames from 8 to 328
    and 699): no still has more than 3 % of its pixels (a quarter scale, grey) darker than
    frame 699's by over 15 %, **in each of the two runs of one batch** (the cold first run
    and the second); expected at most 1 %. One run does not prove the fix: the unfixed
    binary reads 2.5 to 23 % run to run.
  - A miss stops the phase for the architect with the stills and `--far-read shadow` reading.
    The bar is not loosened in the lane.
  - Readings, no bar: `gpu:hit` through the fill (more pixels on `FAR_WALK` while level
    tiles are not computed), and whether the never-computed-first queue now starves the near
    tiles (passes served by layer, frames 128 to 330).

### Phase 6: Removals, the tip's readings, the docs
- **Owner skill:** dev
- **What:** The `seeded` arm leaves with `--no-record-hold`, its settings row and
  `Lighting::no_record_hold`; Phase 1's tile reading stays only if a test reads it;
  `stream/mod.rs` (1211 lines after Phase 3) splits under the 1200-line cap. One RTX batch
  reads the frame against `docs/nfr.md`, and the three strips are shot once more at the tip.
- **Files touched:** `crates/svet-world/src/stream/mod.rs` (trimmed/split under 1200 lines),
  `crates/svet-render/src/settings.rs`, `settings/fields.rs`,
  `frame/settings/sky_light.rs`, `shaders/pair.wgsl`, `apps/flythrough/src/cli/outdoor.rs`,
  `toggles.rs`, `hud/modes/sky_words.rs`, their tests, `docs/flythrough.md`, `docs/nfr.md`,
  `scripts/budgets.json` (the counts fall; no raise), `docs/plans/logs/0145.md`.
- **Done when:** `--no-record-hold` is refused; `node scripts/check-budgets.mjs` and
  `node scripts/ci-cheap.mjs` (including `check-file-size.mjs`) exit 0 at the lowered counts;
  forest (sizes vista), hills and ruins at Floor and the forest at High,
  ended on state (`--settle-far`): `gpu:light`, `gpu:temporal` and the GPU sum beside the
  Lighting and Denoise lines with machine and commit, and the same three scopes at frame
  120 of a `--pre-roll near` warm run, a reading; the three strips' patch tables at the tip
  are in the log; `node scripts/loc.mjs`'s net against the base is in the log.
  - Noisy, one bar (Phase 2b's, moved here on the owner's answer, 2026-12-16): at rest
    (`--settled-start`, sizes vista, High, 300 frames, self p50 of the last 240, two ABBA
    pairs under `perf-lock.sh rtx`) against the base `9fce6d34`'s `held`, `gpu:atrous` is at
    most the base's plus the allowance in both pairs (the base read 1.05 ms, so about
    1.15 ms; Phase 2 read 1.15). A miss stops the phase for the architect with the readings.

### Phase 7: The owner's window, through a load
- **Owner skill:** human
- **What:** The owner watches a load from the first frame, on the binary's second run, at
  High on the RTX: the grown woods from the vista (`--woods sizes`, then `biomes`) and the
  ruins canyon (seed 1, window 0142a's pose). The new version only.
- **Files touched:** none; stills to `~/Work/svet-live-archive/owner-stills/plan-0145/`.
- **Done when:** the owner says of each run whether a trunk is black, the middle distance
  darkens, shadows grow or stripes show while it loads; his words and stills are in the log.

### Phase 8: Close covered no-record faces trace their sky too
- **Owner skill:** dev
- **What:** Drop the `far_normal_weight >= 1.0` cut on covered no-record faces so unbaked
  trunks and shrubs closer than ~20 m trace and accumulate sky rays under `light_history_far`
  instead of holding pitch black. At rest every near chunk is baked (`sky_baked == true`), so
  the change touches zero pixels at rest.
- **Files touched:** `crates/svet-render/src/shaders/{walk,shade,temporal,pair,store_read}.wgsl`,
  `apps/flythrough/tests/gpu_no_record.rs`, `docs/plans/logs/0145.md`.
- **Mechanism:**
  1. `walk.wgsl`: `sky_ray_drawn` checks `(params.history & 4u) != 0u` alone (dropping the
     `far_normal_weight(v, t) >= 1.0` cut; update call sites in `shade.wgsl` and
     `temporal.wgsl`, plus comments in `pair.wgsl` and `store_read.wgsl`).
  2. `shade.wgsl`: in `!baked && sky_on() && sky.sky_rays > 0u`, cast `sky_visibility_sample`
     when `sky_sample_read(rec, view_here)` or `reads_store(rec) && !sky_baked(sv, sf) &&
     !sky_stale(sv) && (params.history & 1u) != 0u` (leaving dig-stale near bricks, near
     entities, `SKY_RAY_ALWAYS` on baked faces and `light_history_far: false` untouched).
  3. `temporal.wgsl`: widen `hist` to `light_history_at(gid.xy, rec) || (sky_cast && stored &&
     !on_entity && !rec_face && (params.history & 1u) != 0u)` so close covered no-record faces
     accumulate `pair_step` and filter through `atrous.wgsl` until their chunk bakes, then
     return to `light_history_at` with `passes_filter == true` once `sky_baked` lands.
  4. `gpu_no_record.rs`: replace Phase 2b's `a_near_covered_face_with_no_ray_is_held` with
     `a_near_covered_face_casts_its_sky_ray` on the slab rig (`light_history_far: true`,
     `far_normal: NEAR_BAND`), keeping the `light_history_far: false` hold tests passing.
- **Done when:**
  - Exact, lavapipe (`SVET_REQUIRE_SOFTWARE_ADAPTER=1 cargo nextest run --profile gate -p
    flythrough --test gpu_no_record --test gpu_far_field`): `a_near_covered_face_casts_its_sky_ray`
    passes (by frame 16 every covered no-record floor pixel has `vis.a != 0`, a cast no-record
    source word, and median sky visibility within 0.15 of its baked record and above
    `COVER_CAP`); `light_history_far: false` slab and closed-box tests still hold; `gpu_far_field`
    passes with zero golden diffs.
  - Headless moving-through-woods flight check (RTX, under `perf-lock.sh`): run
    `flythrough --headless --adapter RTX --profile high --source outdoor --spawn forest --trees
    forest --tree-form grown --woods sizes --far-field on --bake-thread on --pre-roll near
    --glide 180 --frames 240 --still-at 40,80,120,160,200 --still-dir live/p8-woods-flight
    --dump-black` (and the same command on pre-Phase-8 binary into `live/p8-woods-before` for
    A/B comparison). Confirm `--dump-black` reports non-zero no-record pixels during flight and
    inspect the PNG stills directly to verify close unbaked trunks and shrubs within 20 m are
    lit by sky light rather than pitch black (with no regressions on open ground or far trees).
  - Noisy, one bar (RTX, two ABBA pairs under `perf-lock.sh` against base `9fce6d34` `held`):
    `flythrough --headless --adapter RTX --profile high --settled-start --source outdoor --spawn
    vista --trees forest --tree-form grown --woods sizes --far-field on --frames 300
    --profiler-dump live/p8-atrous-rest` — at-rest `gpu:atrous` self p50 of the last 240 frames
    stays at most the base's plus 0.100 ms in both pairs (expected ~1.05 ms). Readings and
    still paths recorded in `docs/plans/logs/0145.md`.
  - Tip checks: `node scripts/test-changed.mjs --profile quick`, `cargo clippy --workspace
    --all-targets -- -D warnings`, `cargo fmt --all --check`, and `node scripts/ci-cheap.mjs`
    exit 0.

## Data shapes

```rust
// illustrative: svet-world, stream/clip.rs
impl StreamView {
    /// Also wants, for the coarsest level only, the cone's chunks moved up to `reach`
    /// voxels along `toward` (Q14 unit). An order hint: it changes no chunk.
    pub fn with_sweep(self, toward: [i32; 3], reach: u32) -> Self;
}
```

`reach` is the runtime's: the world's top span over the key light's tangent, capped at the
far limit. No store, record or uniform changes size.

## Budgets

- **Section 2, Lighting and Denoise.** Phase 2 adds rays at covered no-record pixels,
  measured on the RTX 3080 Laptop, High, sizes vista, `f930ff1a` against `9fce6d34`'s `held`,
  self p50 of the last 240 frames. At load (the bake starved, `--bake-slice 0.1,0.1,0.1`,
  600 frames, two quiet ABBA pairs): `gpu:light` 2.32 to 2.38 -> 4.70 to 5.24 ms,
  `gpu:atrous` 1.05 -> 1.73 to 1.84. At rest (`--settled-start`, 300 frames, two pairs under
  `perf-lock.sh rtx`, indicative): light 2.26 to 2.40 -> 2.41 to 2.58, a-trous 1.05 -> 1.15,
  temporal 4.35 to 4.50 -> 3.64 to 3.89. Taken on the owner's answer, 2026-12-16: the
  Lighting line (4.0 ms) applies at rest, and the load-time figure is outside it. The plan's
  guess of 0.15 to 0.25 ms (Plan 0124's G2, light plus temporal net, a castle) is withdrawn.
  Phase 2b holds near covered faces and takes back none of the load-time a-trous rise (far
  covered faces draw their ray); the a-trous bar is at rest, Phase 6's: at most the base's
  1.05 ms plus the allowance (0.1 ms), taken on the owner's answer, 2026-12-16. Phase 4 is
  one `max` and one more store sample where the outer column is empty. Measured at rest by
  Phase 6's batch, RTX; one RENOIR night batch at the close (Portable, forest and ruins, a
  reading).
- **Phase 5, the strip's noise (RTX 3080 Laptop, a reading).** The strip's step moves with
  how the near fill, the far fill and the sun queue interleave: the same unfixed binary has
  read 2.5 to 23 % across runs, the level-reset experiment 0.4 to 1.0 % (the measure's floor)
  in three runs of four and 7.6 % for two stills in one cold run. Hence the bar in each of
  two runs. The level reset's `gpu:hit` cost through the fill (more `FAR_WALK` pixels) is not
  measured; a guess of small, read in Phase 5.
- **Section 5, streaming.** Phase 3 moves order, not work: finer levels in view land later
  by the casters' time (a guess: 1 to 3 s on the hills, more on the ruins). Read in Phase 3.
- **Section 7, start-up.** The first frame is not held for a caster; read in Phase 3.
- **Section 3, memory:** Phase 3's absent marks, 3 W^2 words in the chunk table (a few KB);
  from the layout, not measured.

## Risks & open questions

- **Cause 3 is not pinned.** If Phase 1 shows neither candidate, Phase 5 is rewritten by
  amendment on the table; Phases 2 to 4 do not wait on it.
- **The sun term's queue after a landing.** Phase 3's probe saw the shadow 57 frames after
  level 2's chunk landed. If that delay is the queue's and not the fall-through's, the
  claim "from that frame on" stops Phase 3 for an amendment of the queue's order.
- **A low sun.** The sweep's reach grows as the sun falls; capped at the far limit it can
  hold most of the coarsest level ahead of every finer one. Phase 3's reading at a low sun
  (`--sun 10,180`) decides whether the reach needs a tighter cap; that is an amendment.
- **Phase 4 and the rest image.** If the shader cannot tell a stand-in from a ring record,
  the clamp softens far shadow lines at rest; the phase stops on a moved golden.
- **The traced value flickers.** A ray on a young pixel is noise ADR-0103 chose `held` to
  avoid. The seed and the pair's mean carry it today under `seeded`; the window judges.
- **Determinism:** `StreamView` is an order hint; the Phase 3 hash test defends it.
  **Threading:** the sweep is set on the frame thread as the view is. **GPU features:** none.
- **Merge order:** Plan 0131 rewrites the no-record path's callers and splits
  `temporal.wgsl` (1197 lines on main); the drift check re-reads Phases 2 and 5 after it.

## What this plan does NOT do

- The look at rest: a trunk under its own crown reads no sun once settled, and the lit
  strip and dark band at the lake. Both are backlog entries under Look and light (2026-12-15).
- Shorten the fill: the ruins hold a third of each level after 66 s; the backlog's "The
  ruins' far levels fill for minutes", a far-field plan after Plan 0141.
- Darken a pale level-3 trunk: the crown is missing from level 3's geometry; how long it
  shows is the fill's.
- Change `--pre-roll full` as the headless default, or the rehearsal harness (backlog,
  Tooling).
- The landing fade itself (Plan 0131), `COVER_CAP`'s value, the parents' two means.

## What this removes

- The `seeded` arm everywhere: `--no-record-hold`, `lighting.no_record_hold`,
  `Lighting::no_record_hold`, `NoRecordHold`, its HUD word and tests (Phase 6). Its question
  (what a ray reads under cover) is the default's answer now. `--no-record-sky binary` stays
  as the tests' control.
- The backlog's two entries this plan takes (the woods' light on load, the ruins' far
  shading while loading).
- Expected net: +250 to +400 lines, most of them tests; a guess, the close reads `loc.mjs`.

**Knob growth:** none added. Net -1 flythrough flag, -1 render settings row, -1 `Lighting`
field (Phase 6); the caps fall to the counts at the close.

## Owner questions

1. **`--no-record-hold` leaves in Phase 6.** Recommended: yes; the default now traces where
   `seeded` was right and holds where `held` was.
2. **The order is in `svet-world`'s public `StreamView`** (a sweep any consumer can set),
   not a private call from the runtime. Recommended: yes; the streamer already takes the
   view this way.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-16 | architect, taken on the recommendation, orchestrator | 1, 5 | Phase 1 reads the strip first, and its rig lands the column in two parts with the sun term's pass held, since a whole column landing on an idle queue is walked in its landing frame and cannot dip; the source switch leaves the candidates. |
| 2026-12-16 | architect, taken on the owner's answer, 2026-12-16 | 2b, Budgets | Phase 2b added (runs after Phase 4): a covered face where no ray is drawn stays held and skips the a-trous again. The Budgets line holds Phase 2's measured load and rest figures; the Lighting line applies at rest, the load-time figure is outside it. |
| 2026-12-16 | architect, taken on the owner's answer, 2026-12-16 | 3, Budgets | Phase 3 carries the shader change ADR-0119's Outcome adds: the walk falls through to the next coarser level at a tile with an absent mark; the order's claim is unchanged, and no change at rest is checked bit-equal. |
| 2026-12-16 | architect, on the recommendation (orchestrator) | 4 | A stand-in read's taps take no face-normal offset; the base's measured step (0.195) replaces the 0.5 the text expected; the test lives in `gpu_far_field`. |
| 2026-12-16 | architect, on the recommendation (orchestrator) | 5, 1 | Phase 5's cause is the stale near tile Phase 1 read: a tile written by its own tops reads as not computed and its hits walk; the rig in both orders and the strip's bar; the rig stays soak (740 s on lavapipe). |
| 2026-12-16 | architect, taken on the owner's answer, 2026-12-16 | 4 | The store fix: `store_geometry` (`far_sun.wgsl`) takes the inner layer column where the outer has no surface (the code reading's cause of the 0.111 step; measured 0.008, mean 0.644). The test adds a level check (the lit mean in [0.594, 0.694]); a golden moved by the store fix is re-blessed only with a still pair naming it; the at-rest effect on stepped walls is stated. |
| 2026-12-16 | architect, taken on the owner's answer, 2026-12-16 | 2b, 6, Budgets | 2b lands on its exact bars; its cold-load a-trous bar (missed: 1.81 and 1.84 against 1.55) becomes a reading, and the a-trous bar moves to Phase 6's rest batch against `9fce6d34`'s `held` (1.05 ms plus the allowance). The 2b deviations are recorded: `sky_ray_drawn` rather than the history bit, the test's far normal band [0.1, 0.2]. |
| 2026-12-16 | architect, taken on the recommendation, orchestrator, 2026-12-16 | 5, Budgets | Phase 5's reset extends to level tiles: a level tile whose texels change goes never computed and its level-store texels (and level 3's store mips) are cleared; its hits fall through to the coarser layer or the walk. The plan's "level tiles keep today's read" goes. The strip's 3 % bar holds in each of two runs of one batch; a cold-run residual stops the dev with the `--far-read shadow` reading, never a looser bar. No bar loosened; inside the plan's goal. |
| 2026-12-17 | architect, on the recommendation (orchestrator) | 5, 6 | `flush_far` drains every level column whose drawn clip chunk changed in the same sync (`urgent_columns`) before applying `far_time_spent` to the remaining scroll/free `dirty_columns` backlog, fixing the 1-tile/frame starvation behind `upload_queue` that left drawn L1/L2 meshes over stale `Computed` tiles in both runs; adds `gpu_mirror_tiers` regression test `a_drawn_clip_chunks_column_flushes_in_the_same_sync_under_budget`; splits `far.rs` (Phase 5) and `stream/mod.rs` (Phase 6) under the 1200-line cap. |
| 2026-12-17 | architect, taken on the owner's answer (Option A), 2026-12-17 | 7, 8 | Phase 7 live window on grown woods (`0145-close-trees-black.jpg`): unbaked trunks and shrubs under ~20 m (`far_normal_weight < 1.0`) showed pitch black because Phase 2b's `sky_ray_drawn`, `sky_sample_read` and `light_history_at` all gated on `far_normal_weight >= 1.0`. Added Phase 8 (`dev`) to trace and accumulate sky rays on close covered no-record faces under `light_history_far`, with headless moving-through-woods A/B still verification (owner approved) and an at-rest `gpu:atrous` ABBA (`<= base + 0.100 ms`). Rest-look trunk sun, far-cliff AO and absent-near-chunk holes filed to `docs/backlog.md` (`main` `89c144f8`). |

## Implementation log

| phase | owner | state | commit |
|---|---|---|---|
| 1: The dark step, reproduced in a test | dev | done as amended: the strip shows a dark region on main at frames 144 to 168; the rig's lower-chunks-first order fails on the stale near tile (90 frames at min 0, mean 0.932), RTX and lavapipe ([log](../logs/0145.md)) | `909e8539`, the log's |
| 2: A covered face with no record traces its sky | dev | done; see Notes for the bar's pairs and the strip ([log](../logs/0145.md)) | `f930ff1a` |
| 2b: A covered face where no ray is drawn stays held | dev | done as amended: the near floor held, its values bit-equal to `3a888865`'s, the trunk test passes (RTX and lavapipe); the cold-load `gpu:atrous` 1.81 and 1.84 ms is a reading, the bar moves to Phase 6 ([log](../logs/0145.md)) | `fe060252` |
| 3: The coarsest level's casters before finer levels | dev | done as amended: the caster's shadow from frame 0, the control lit; no tile marked at rest and the key slot's hash at rest equal to `474820ad`'s; the readings of the start, the lake strip and the fill's seconds not taken (see Notes) ([log](../logs/0145.md)) | `c2bbd257`, `909e8539`, `750b7bb9` |
| 4: A stand-in record reads at its cell's footprint | dev | done as amended: with the taps at the hit and the store fix the largest step is 0.008 and the lit mean 0.644 (RTX and lavapipe); after merging main (`89799dc9`, `4eb98f8e`), `far_field.png` (with `far_levels.png`) and `far_field_default.png` re-blessed once on lavapipe with opened base/tip sheets naming Phase 2 and the store fix as the causes; other goldens pass unchanged ([log](../logs/0145.md)) | `94d3f04d`, `3a888865`, `b2acf621`, `34f0bc20` |
| 5: The dark step's fix | dev | done as amended: level tiles reset and clear (`level_store` + level-3 mips), `lit_layer` rejects uncomputed own tap, `flush_far` drains `urgent_columns` in the same sync, `far.rs` split to 1155 + 233 lines; `gpu_mirror_tiers` 17/17 on lavapipe, `gpu_load_light` exact soak tests 3/3 on RTX, far goldens 2/2 on lavapipe (0.0000 % diff); biomes strip 2-run batch reads max 1.0 % (0.0 % from f96) in both `run1` and `run2` against 3.0 % bar ([log](../logs/0145.md)) | `1e93c4ad`, `99985614` |
| 6: Removals, the tip's readings, the docs | dev | done: `NoRecordHold` / `--no-record-hold` / `lighting.no_record_hold` removed (`--no-record-hold` refused, `debug::sun_term_state` and `debug::far_marked_tiles` kept for tests), `stream/mod.rs` split to 972 + 251 lines, `scripts/budgets.json` lowered (187/188, 84/84, 31/31, 11/11); at-rest `gpu:atrous` ABBA passes in both pairs (1.053 vs 1.052 ms, +0.001 against 0.100 allowance); RTX rest + warm-load NFR batch and tip strips recorded; RENOIR Portable forest & ruins queued; `loc.mjs` functional net +351 vs `main` (`2251e50d`); Step 4 tip check exit 0 ([log](../logs/0145.md)) | `63ba54d4` |
| 7: The owner's window, through a load | human | done (binary `fe64538d+p6`, `live/session0145.log`, stills in `~/Work/svet-live-archive/owner-stills/plan-0145/`): Run 2 (`biomes`) clear from far away (PASS); Run 1 close unbaked trees `<20 m` pitch black (`0145-close-trees-black.jpg`) -> Phase 8 (owner chose Option A with headless woods-flight still check); Run 1 giant-trunk distance sun (`0145-trunk-dist-1..3.jpg`) and Run 3 far-cliff AO / absent-chunk holes (`0145-ruins-1..4.jpg`) diagnosed pre-existing and filed to `docs/backlog.md` (`main` `89c144f8`) | owner window |
| 8: Close covered no-record faces trace their sky too | dev | done: dropped `far_normal_weight >= 1.0` cut from `sky_ray_drawn`, widened close covered no-record sky cast (`shade.wgsl`) and history (`temporal.wgsl`); lavapipe `gpu_no_record` 5/5 (`a_near_covered_face_casts_its_sky_ray` passes on both `slab_world` and `crown_world` under `NEAR_BAND`) and `gpu_far_field` 15/15 default + 3/3 soak goldens (0 diffs); RTX moving-through-woods A/B stills (`p8-woods-starved-before` vs `p8-woods-starved-after`) confirm unbaked close trunks `<20 m` lit (RGB `(8,9,10) -> (59,53,51)` at f80, `(2,4,6) -> (21,25,28)` at f200); at-rest `gpu:atrous` ABBA passes in both pairs (`1.053` vs `1.052` ms, `+0.001` against `0.100` ms allowance); close-review fix `28f54547` re-blessed all 9 moved `gpu_outdoor_golden` PNGs on lavapipe with opened before/after diff sheets ([log](../logs/0145.md)) | `80613967`, `28f54547` |

### Notes

- **Phase 2, the trunk test reads a face, not a pixel.** `a_trunk_under_a_porous_crown_is_lit_before_its_bake`
  holds each record cell of the trunk (8 voxels a side, its read pixels' mean) to half its
  record's mean at frames 16 to 24, and every pixel's word to the ray's. Per pixel 87 of 648
  readings are under half the pixel's own record (one binary sample a frame); the least face
  reads 0.708 of its record.
- **Phase 2, the trunk test turns the light history and the far normal's band on** (every
  profile's values; the library's defaults are off and 0): with them off the pair shows its
  seed and takes no sample.
- **Phase 2, two assertions of the existing tests moved with ADR-0118.** The covered floor's
  word is now the ray's (`SOURCE_NO_VALUE`, was `SOURCE_LEVEL2`) in
  `a_floor_under_a_slab_shows_sky_before_its_chunk_bakes` and
  `a_closed_box_s_unbaked_floor_reads_at_most_its_record_and_the_cover_cap`; every value
  assertion is as it was (the rig takes no light history, so the pair shows its seed, the cap).
  The slab test also holds the open floor past the slab to a held word.
- **Phase 2, a file outside the list:** `crates/svet-render/src/frame/settings/sky_light.rs`
  (`NoRecordHold::Held`'s doc line).
- **Phase 2, the bar's second ABBA pair is void** (the CPU cap came on between its two runs);
  its retake did not get the lock behind the lavapipe soak. The valid pair reads +0.525 ms
  against an allowance of 0.576 ms. The reading against the base's `held` is +2.83 ms on the
  two scopes' sum (11.15 against 8.32, RTX, High, the bake starved), where the Budgets
  section expects 0.15 to 0.25 ms.
- **Phase 2, the RTX run of `gpu_no_record` was not taken:** `lane-check.sh` waited on the
  perf lock; the binary's four tests passed on lavapipe.
- **Phase 2, the sizes strip does not tell the tip from the base in this session:** both read
  the trunk's patch at its settled value from frame 1 (the first frame came at 55 s and 79 s on
  a loaded, capped machine, against the spike's 6 to 12 s).
- **Phase 3, files outside the list:** the fly-through sets the streamer's view, not
  `svet-runtime`, so the sweep is wired in `apps/flythrough/src/run/far.rs`, `run/frame.rs`,
  `run/loading.rs`, `run/loading/pre_roll.rs`, `cli/outdoor.rs` and `outdoor.rs`; the
  runtime holds the helper (`streaming::key_light_sweep`). The mirror's order is in
  `gpu_world/far.rs` and `far/tests.rs`.
- **Phase 1, `a_landed_column_keeps_its_sun` is 740 s on lavapipe** (the plan's guess: 20 s):
  two orders, each a fill of the hills to rest; it stays soak.
- **Phase 1's `rig` over clippy's 150 lines** is split: the frame's setup is `lit_frame`.
- **Phase 4, the test is in `gpu_far_field` (`sun.rs`), not `gpu_sun`:** the far field's rig
  helpers are that binary's.
- **Phase 3, a public field added:** `svet_world::StreamEvents::clip_ball` (the clip levels'
  ball radius), taken on the recommendation by the orchestrator, 2026-12-16: the mark's set
  "that the level's fill holds at rest" is the streamer's ball, which the mirror did not know.
- **Phase 3, files outside the list:** `crates/svet-render/src/gpu_world/mod.rs` (the chunk
  table's size), `shaders/common.wgsl` (the binding's doc line).
- **Phase 3, the caster test's rig check moved:** "the ground reads lit at the first frame"
  failed once the walk fell through (the ridge's chunk lands before the first frame, so the
  ground is shadowed from frame 0); the lit check is the control's, at the frame the ridge's
  chunk is mirrored, as the done-when words it.
- **Phase 3, readings not taken this session:** the first frame's time on the ruins and the
  forest, the lake strip, the seconds until level 1 is whole in view, the low sun's reach.
  No fly-through binary was built for them.

- **Phase 2b, the new test's far normal band is [0.1, 0.2] pixels** (a rig detail): under
  the profiles' [4, 8] the slab rig's floor draws the ray at every pixel.
- **Phase 2b, files outside the list:** `crates/svet-render/src/shaders/walk.wgsl`
  (`sky_ray_drawn`, beside `far_normal_weight`), `temporal.wgsl` and `pair.wgsl` (the
  temporal pass's held read follows the light pass's, so the word and the value agree).

- **Phase 5, the shadowed twin's sun** is the highest of 12, 9, 6, 4 and 3 degrees that
  shadows the held column (9 degrees on these hills; 12 finds no azimuth), a rig detail.
- **Phase 5, two unit tests' counts moved with the mechanism:** `sun_term.rs`'s written tile
  leaves the stale set (40 to 39) and each test asserts it never computed instead; with the
  level-tile amendment `a_level_write_stales_every_layer_under_its_strip`'s stale count moved
  from 38 to 37 and asserts the written level tile `NeverComputed`.
- **Phase 5, `urgent_columns` inserts in `upload_clip` after `write_draw`, not inside
  `write_draw` itself:** `draw_uniform_beside` also calls `write_draw` from `place_arrived` /
  `write_free` (free uniform air chunks arriving on a scroll frame give draws to adjacent
  uniform solid chunks across the whole slab: 76 columns in sync 1 of
  `the_far_fields_column_tiles_stop_at_the_syncs_time_budget`), so inserting only on uploaded
  draws in `upload_clip` and in-window drawn frees in `free_clip` keeps scroll frames and free
  uniform entries within their time-budget guarantees.

- **Phase 4, the ruins' strip measure is the log's own** (a patch's grey deviation along a
  row): the spike's review gives no patch.
- **Phase 4, `far_levels.png` re-blessed with `far_field.png`:** `golden::far_field_goldens`
  checks both `far_field.png` and `far_levels.png` (the same shaded frame tinted by the
  `levels` debug view, as in main's `a25bef89`).
- **Phase 6, files outside the list:** `crates/svet-world/src/stream/types.rs` (split from
  `stream/mod.rs` under the 1200-line cap), `crates/svet-render/src/frame/compose.rs`,
  `crates/svet-render/src/frame/settings.rs`, `crates/svet-render/src/frame/settings/tests.rs`,
  `crates/svet-render/src/shaders/{shade,store_read}.wgsl`, `crates/svet-render/tests/gpu_sun.rs`,
  `apps/flythrough/src/cli/mod.rs`, `apps/flythrough/src/hud/modes.rs`,
  `apps/flythrough/src/run/hud_live_tests.rs`, `apps/flythrough/tests/{gpu_no_record,gpu_settings_rows}.rs`
  (all part of removing `NoRecordHold` / `LIGHTING2_NO_RECORD_HELD`).
- **Phase 6, `debug::sun_term_state` and `debug::far_marked_tiles` kept:** both remain read
  by `gpu_mirror_tiers` (`a_drawn_clip_chunks_column_flushes_in_the_same_sync_under_budget`)
  and `gpu_load_light` (`a_landed_column_keeps_its_sun`, `the_filled_levels_carry_no_absent_mark`).
- **Phase 6, `gpu_settings_rows.rs` `LIVE_UNDER`:** removed `("lighting.sky_history", seeded)`
  and `fn seeded` when `NoRecordHold::Seeded` left; `lighting.sky_history` remains in `INERT`
  as `Why::Absent`, and `every_settings_row_changes_the_image_or_is_listed_inert` passes on
  lavapipe.
- **Phase 8 rig details:** `slab_world()` `floor_pixels` baked median is `0.1289 < COVER_CAP`,
  so `a_near_covered_face_casts_its_sky_ray` checks both `slab_world()` (`|diff| <= 0.15`,
  range spanning `COVER_CAP`) and `crown_world()` (`med_unbaked > COVER_CAP`, `|diff| <= 0.15`)
  under `NEAR_BAND`. `--dump-black` with `--bake-thread on` panics (`baked.rs:598`), and
  `--spawn forest` glides underground by f80; A/B flight stills use level flight with
  `--bake-thread off --dump-black` (see `docs/plans/logs/0145.md`).

### Close triggers

- **Public API changed:** added `svet_world::stream::StreamView::with_sweep`,
  `svet_world::stream::StreamEvents::clip_ball`, `svet_runtime::streaming::key_light_sweep`,
  `svet_render::debug::{SunTileState, sun_term_state, far_marked_tiles}`; removed
  `svet_render::settings::NoRecordHold` and `svet_render::settings::Lighting::no_record_hold`.
  Flag removed: `--no-record-hold`; settings row removed: `lighting.no_record_hold`.
- **Budgets (ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, 1920 x 1080, Phase 6 tip on
  `fe64538d`, `perf-lock.sh exclusive`, loaded, CPU capped 3301 MHz: indicative):**
  - At-rest `gpu:atrous` ABBA bar (High, sizes vista, `--settled-start`, 300 frames, self p50
    of last 240, against base `9fce6d34` `held`): Phase 8 (`live/p8-atrous-rest`, exclusive,
    GPU 1740–1755 MHz P0, CPU capped 3301 MHz) pair 1 & 2 `1.053` vs `1.052` ms (`+0.001` ms,
    allowance `0.100` ms) — both pass.
  - Rest NFR batch (`--settle-far`, 600 frames, last 240 p50): Floor forest (sizes vista)
    `gpu:light` `0.724`, `gpu:temporal` `1.083`, `gpu:atrous` `0.281`, GPU sum `7.014` ms;
    Floor hills `0.292` / `1.241` / `0.285` / `6.816` ms; Floor ruins `0.450` / `1.595` /
    `0.294` / `7.060` ms; High forest `2.232` / `3.302` / `1.054` / `16.897` ms.
  - Warm load reading (`--pre-roll near`, frame 120): Floor forest `gpu:light` `0.934`,
    `gpu:temporal` `1.630`, `gpu:atrous` `0.488`, GPU sum `7.369` ms; Floor hills `0.277` /
    `1.069` / `0.375` / `6.060` ms; Floor ruins `0.985` / `2.305` / `0.471` / `7.946` ms;
    High forest `2.770` / `4.559` / `1.361` / `19.014` ms.
  - RENOIR night batch (`radv-portable-forest`, `radv-portable-ruins`, Portable 1280 x 720,
    `--settle-far`): queued in `.git/svet-night-queue`.
  - Knob budgets (`scripts/budgets.json`): lowered to 187/188 flags, 84/84 settings rows,
    31/31 `Lighting` fields, 11/11 `AutoExposure` fields (`check-budgets.mjs` exit 0).
  - Net lines (`scripts/loc.mjs` against `main` `2251e50d`): Rust code `+306`, WGSL code
    `+48` (`+3` in Phase 8), functional net `+354`, Rust test `+1,994`, comment `+414`.
- **Tip check:** exit 0 on Phase 8 working tree (changed `quick` 992/992, workspace clippy
  `-D warnings`, `cargo fmt --all --check`, `ci-cheap.mjs` 20/20, lavapipe `gpu_no_record`
  5/5 and `gpu_far_field` 15/15 default + 3/3 soak goldens with 0 diffs).
- **Close review (fresh session, 2026-12-18, `28f54547`):** PASS — closed cleanly. Initial workspace gate on `80613967` caught 3 gate + 4 soak stale `gpu_outdoor_golden` baselines moved by Phase 8; `28f54547` re-blessed all 9 PNGs on lavapipe with opened before/after diff sheets verifying strictly covered unbaked faces taking ADR-0118 sky light plus auto-exposure shift. Authoritative lavapipe verification (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`, `perf-lock.sh exclusive`): workspace gate **2,120/2,120** passed (2,117/2,120 across 208 binaries on `80613967` + 5/5 `gpu_outdoor_golden` gate on `28f54547` in 142.9 s), `gpu_outdoor_golden` soak **4/4** passed (87.0 s), sole gate **7/7** passed (97.3 s), area soak (`gpu_far_field`, `gpu_no_record`, `gpu_load_light`) **32/32** passed (1,277.8 s: all 5 `gpu_load_light` soak tests and all 27 `gpu_far_field` soak tests green). Doctests, clippy (default and `flythrough/far-read`), `cargo fmt --all --check`, `cargo deny check`, `check-budgets.mjs` and `ci-cheap.mjs` (20/20) all pass. Minor note: `a_near_covered_face_casts_its_sky_ray` ran 26.6 s on lavapipe (over 10 s soak line). Post-merge batch owed: RENOIR Portable forest & ruins night cells (queued in `.git/svet-night-queue`, at-rest `--settle-far` invariant across Phase 8) filed to `docs/nfr.md` on main once run.

## Followups
