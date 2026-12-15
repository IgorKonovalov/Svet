# Spike: the light while the world loads (2026-12-15)

A half-day reading spike on the backlog's "The grown woods' light on load" and "The ruins' far
shading looks wrong while loading" (windows 0142b and 0142a). No production code, no knob. One
still set uses a one-line uncommitted patch that turns the `levels` view on from the environment.

- **Machine:** RTX 3080 Laptop (GA503QS, driver 615.78.08): the dev box, not the floor.
  `perf-lock.sh rtx`, other lanes working (load 5 to 22): times are indicative. No RADV run.
- **Commit:** main `adf93499`, release. Runners and logs: the worktree's `live/strip*`.
- **Shape:** `flythrough --headless --adapter RTX --profile high --bake-thread on --pre-roll
  near --frames N --still-at ...`, then `--source outdoor --trees forest --tree-form grown
  --woods sizes|biomes --spawn vista`, or `--source ruins --seed 1 --eye
  1525.3,-567.2,-88.6,190,-8` (window 0142a's pose), or `--eye 1448,1000,-400,90,-33` (a pose
  over the first lake). Times are seconds after the first drawn frame, from the log's `mark:
  frame N: submitted` lines.
- **Stills:** `~/Work/svet-live-archive/owner-stills/spike-light-on-load/` (`<run>-fNNNNN.png`).
  Patches are mean display RGB of a fixed rectangle, read with ImageMagick.

## 1. What reproduces on main

All of it reproduces on main, so Plan 0142's build is not needed. **A default headless run
hides it.** `--headless` defaults to `--pre-roll full` and a window to `near`
(`apps/flythrough/src/cli/mod.rs:589`), and a binary's first run spends about 30 s building
pipelines while the streamer fills the world. The first strip (defaults, cold) differed from its
settled frame by 0.5 % from frame 60 (`sizes-prerollfull-f00060.png`). With `--pre-roll near`
on a second run the first frame comes at 6 to 12 s with a handful of chunks baked, as the
owner's window did (0142b: 6.3 s, 17 chunks).

| run | patch | while loading | settled |
|---|---|---|---|
| sizes, vista | the giant's trunk | (2,3,5) from 0.4 s to past 7.3 s | (25,23,23) by 11.0 s |
| sizes, vista | a bare tree's trunk, far field | (130,124,114) to 7.3 s, (97,95,93) at 11.0 s | (46,47,47) by 17.6 s |
| sizes, vista | the near canopy | (71,91,49) at 0.4 s | (45,62,32) from 7.3 s |
| biomes, vista | open hills, middle distance | (102,130,65) to 6.7 s, **(68,91,48) at 10.6 s**, (87,112,58) at 16.7 s | (98,125,63) by 29.0 s |
| ruins, start pose | the far canyon wall | (97,80,57) to 30.9 s | (57,50,40) by 47.4 s |
| ruins, start pose | left cliff, grey deviation along a row | 6 to 7 (black vertical stripes) to 9.4 s | 1 from 13.6 s |
| ruins, lake pose | ground below the lake | (116,116,77), then (63,66,51) at 5.2 s, (30,42,40) at 18.3 s | (38,48,44) from 31.6 s |

Stills: `sizes-f*`, the trunk's crops in `sizes-trunk-f00001-00080-00160-01499.png`,
`biomes-f*`, `ruins-f*`, `ruins-lakepose-f*`. The far field's ball was whole at 35.9 s (sizes)
and 50.4 s (biomes). On the ruins it never was: after 66 s each level held about a third of its
44 473 clip chunks, so the ruins are "still loading" for minutes.

The owner's words map onto the rows: "black until the light settles" is row 1, "pale, washed
out" row 2, "the middle distance darkens" row 4, "long striped shadows" rows 6 and 7. The lake
reads (30,60,71) once its near chunks land and settles at (34,68,82): flat, but not the load's
fault at this pose. An aside: frame 0 of every headless run is white (mean 251 of 255), as the
exposure starts at 1.0 (`crates/svet-render/src/exposure.rs:347`); not checked in a window.

## 2. The mechanism

A pixel goes through three light models while its place loads, and they do not agree. The
levels view (`sizes-levels-coldstart-f*.png`, `ruins-levels-f*.png`) shows which is on screen.

**A. A far record past level 1's start** (a level's cell, level 3 standing in at first). Its
sun is the prefiltered sun term of its own level's column cell (`far_field.wgsl:99`,
`sun_term.wgsl:395` `lit_read`, shown at `temporal.wgsl:1150`); its sky is a pair seeded from
the binary column test (`temporal.wgsl:1029`, `pair.wgsl:37`). No baked record is read.

**B. A world face with no record**: a near voxel whose chunk has no block yet, and also a
stand-in cell nearer than level 1's start, which reads the store as a near face does
(`hitrec.wgsl:223`). Its sky is ADR-0103's held value: a parent's record capped at 0.15 under
cover, else the graded horizon, which is 0 under the face's own column top (`pair.wgsl:276`,
`:338`, `:365`, through `temporal.wgsl:408`). Its sun is the column horizon of its near map
cell (`key_horizon.wgsl:483`, `sun_term.wgsl:422`), 0 under a column top.

**C. A face with a record**: the baked sky visibility, and the same column horizon for the sun
(`key far column`, `key cover off`: the defaults).

Four separate causes sit in the gaps between them.

1. **Black under cover is model B.** Both of B's terms come from the column map, a heightfield
   that reads a crown as an opaque roof: sky at most 0.15, sun 0. The record, baked with rays
   through the leaves, then reads (25,23,23). ADR-0103 names this as a negative ("under a
   crown it stays dark"); the grown giants made it a whole trunk. An existing arm proves it:
   under `--no-record-hold seeded` the trunk reads (12,11,12) at 0.03 s, (22,20,20) at 2.1 s,
   (25,22,22) at 4.1 s, never black (`sizes-seeded-f*`). `--no-record-sky binary` stays black.
2. **Pale in the far field is model A on level 3.** The bare tree is a level-3 record until
   level 1 lands. Level 3's column tops (1.6 m cells) hold no thin crown, so its trunk reads
   lit and open; level 1's tops hold the crown and the trunk reads 2.8 times darker. The ruins'
   far wall is the same, 1.7 times brighter at level 3. The owner's hypothesis holds with the
   sign turned: the coarse level reads too bright, and the dark is the near face with no record.
3. **The dark step on open ground is the sun going missing over a whole chunk column** for
   about 90 frames (7 to 12 s here) after it lands: (101,135,65), then (21,39,27), then a
   plateau at (44,66,36), bluer, so the sky is there and the sun is not
   (`biomes-dense-f*`). It is not a missing record: with the bake starved (`--bake-slice
   0.1,0.1,0.1`, 56 chunks baked against 1 463 by frame 300) the step and its recovery are the
   same. It is not a terrain shadow: `--sun 80,180` shows it too (`biomes-sun80-f*`). The
   `seeded`, `binary` and `--key-far baked` arms all show it (stills every 8 frames). **Not
   pinned.** What is left: the key term between a tile's landing and its re-walk (the stale
   set serves 128 tiles a frame, `gpu_world/sun_term.rs:392`, while a fill keeps staling
   strips), or the key slot's source switch in `temporal.wgsl:1086` to `:1147`. A cell walked
   with no top is written lit (`far_sun.wgsl:221`), so that reading is out.
4. **The ruins' stripes are two things.** (i) The vertical black stripes on the left cliff are
   on level-3 records (blue in `ruins-levels-f00001.png`): model A's store is one value a
   column cell, and at a footprint far under a cell the read goes whole to the record's own
   class and its hard shadow line (`sun_term.wgsl:373`, `:290`). They go when the near chunk
   lands. This is cause 2's family. (ii) At the lake pose the sun's shadows themselves
   grow for about 20 s (the table's last row). From the code: the horizon walk ends, lit so
   far, at the first point no level holds (`key_horizon.wgsl:361`), and the fill is in view
   first (ADR-0116), so a caster toward the sun and out of view is absent longest. Consistent
   with the stills, not proven. Not the woods' cause. (iii) A lit strip inside a shadow and a
   dark band on the lake, both along the sun's azimuth, the shape of the owner's img22, are
   **not a fault of the load**: a run with every level whole before frame 0 (`--settle-far`,
   `ruins-lakepose-settledfar-f00119.png`) shows both, 0.7 % mean difference from
   `ruins-lakepose-f01499.png`. An at-rest fault of the sun term; a backlog entry of its own.

**Plan 0131.** Its change is who mixes the 16-frame fade when a record lands: the step from B
to C. Every cause above sits before that moment (what a face reads with no block, what a far
record reads, the sun term), so none is under 0131's change and 0131 does not fix or move
them. One contact: a fix of cause 1 changes the value a first landing fades from, in the lines
of `pair.wgsl` and `temporal.wgsl` that 0131 edits, so it lands after 0131 merges.

## 3. Fix options

**Option 1, cause 1: a covered face with no record takes a traced sky value.** Where the
face's lifted point lies under its own column top (the test `pair.wgsl:338` already makes),
cast the sky ray and seed from the arm's value, as `seeded` does today everywhere; keep `held`
in the open, where it reads right (open hills with no record: 125 against 125 settled).
- Cost: a branch in the no-record sky path (`temporal.wgsl:395`); rays at covered no-record
  pixels only. ADR-0103's reading bounds it: `seeded` on the whole screen cost 0.15 to 0.25 ms
  over `held` on this RTX. The covered share is a guess.
- Rejected: a fixed floor or a higher `COVER_CAP` (ADR-0103's Alternative A). A constant cannot
  tell a crown from a cave roof, where 0 is right.
- Proof: the sizes strip: the trunk's patch never under half its settled value, and
  ADR-0103's covered-face tests stay green.

**Option 2, cause 4 (ii) and the pin of cause 3: the sun term while the far field fills.**
The weakest case of the three: its mechanism is read from code, so the test comes first.
First a GPU test that lands one chunk column in a streamed scene and reads the key slot's
source and value per pixel each frame (`debug::visibility_pair`, `readings::source_word`),
which pins cause 3. Then, for the casters: after level 3 in view, the fill takes level 3's
clip chunks whose down-sun strip crosses the view (the sweep `gpu_world/sun_term.rs` already
computes for staling) before any finer level.
- Cost: an order change in the far streamer plus the test; finer levels in view arrive later
  by the casters' time (a guess: 1 to 3 s on the hills, more on the ruins). No shader change.
- Rejected: end the walk shadowed at an absent tile. Everything unfilled goes dark instead of
  lit, the larger error.
- Proof: the lake strip: the ground patch reaches its settled value within a few seconds and
  holds; the test's sun value at a landed column never dips under its settled value.

**Option 3, causes 4 (i) and 2: a stand-in level is read at its own cell's footprint.** In
`lit_read` the footprint is at least the record's cell, so the own-class weight is 0 and the
taps mix across columns: no column stripes at close range.
- Cost: one `max` in `sun_term.wgsl:396`; shader only. It does not darken a pale level-3
  trunk: that crown is missing from level 3's geometry, and how long it shows is the fill's.
- Rejected: scale level 3's light by a constant. Level 3 reads right on open ground
  (102 against 98 settled), so a constant darkens the hills to fix the woods.
- Proof: the ruins' start strip: the left cliff's row deviation at most 1 at every frame.

## 4. Recommendation

One plan, after 0131 merges: the pinning test first (it decides what cause 3's fix is), then
Option 1, Option 2's order, Option 3's clamp, and one window run from a rehearsal that uses
`--pre-roll near`. Not a chore: it touches the light pass, the far streamer's order and ADR-0103's
decision (held everywhere becomes held in the open), so it wants an ADR amendment.
A chore beside it, in the harness: a window's rehearsal and any load strip pass `--pre-roll
near` and are the binary's second run, or they show none of this.

## 5. Owner questions

1. **The look at rest.** A trunk under its own crown reads no sun at all once settled
   ((25,23,23) near, (46,47,47) at level 1), by `key far column` with `key cover off`. Is that
   part of "near trees very dark"? Recommended: no, this plan is the load only; the sun under
   a canopy at rest goes to the backlog as its own look question.
2. **Cause 1.** A traced value for covered faces while they wait (recommended), or keep
   `held` and accept a black trunk for 7 to 11 s, or a fixed floor (rejected above)?
3. **The ruins' fill.** A third of each level after 66 s. Is the fill's length in scope, or
   only that what shows meanwhile is stable? Recommended: stable meanwhile here; the
   throughput is Plan 0141's follow-up.
4. **The order.** Level 3's sun-ward casters before the finer levels in view, so detail in
   view lands a little later. Recommended: yes.
5. **Headless starts.** Keep `--pre-roll full` as the headless default (the goldens start as
   they did) and make rehearsals pass `near`? Recommended: yes.

6. **The strip at rest** (cause 4 iii). To the backlog as a sun-term fault, outside this plan?
   Recommended: yes; it needs its own reading of which tile and class the strip's pixels read.

Not done: the owner's exact img22 pose (he flew; the log holds none), a RADV reading, and the
woods' levels view from a warm start (the patched binary's one run started cold, at 63 s, so
its stills show which level a pixel is, not when).
