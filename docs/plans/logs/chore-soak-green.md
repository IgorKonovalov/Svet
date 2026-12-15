# chore-soak-green: readings

The soak tier read test by test after the weekly run of 2026-12-13 (`2a9c6c4c`, 18 of 185
failed; `~/Work/svet-soak-logs/2026-12-13.log`) and Plan 0142's close (the backlog's "Soak tests
red on main"). Base `f014ec40`. Every reading is lavapipe (llvmpipe, Mesa 26.2.5, LLVM 23.1.3),
`SVET_REQUIRE_SOFTWARE_ADAPTER=1`, the shared perf lock unless a row says otherwise, on the dev
box (GA503QS) with four lanes open: 1-minute load 11 to 28, so every time is loaded. Old trees
ran in one scratch worktree under `live/` with its own target dir.

## The failing tests, each on the base

The 18 of the 2026-12-13 log and the three the close of Plan 0142 added, run by name.

| test | 2026-12-13 (`2a9c6c4c`) | base `f014ec40` |
|---|---|---|
| `gpu_bloom_golden` `bloom_floor_hall_golden` | 1.0556 % | 24.1840 % |
| `gpu_bloom_golden` `bloom_rich_hall_golden` | 1.0764 % | 24.0608 % |
| `gpu_color_golden` `color_floor_hall_golden` | 0.9566 % | 23.2743 % |
| `gpu_color_golden` `color_rich_hall_golden` | 0.8941 % | 30.4340 % |
| `gpu_golden` `high_profile_golden` | 0.6875 % | 18.7205 % |
| `gpu_golden` `performance_profile_golden` | 1.4705 % | 28.0608 % |
| `gpu_castle_golden` `portable_profile_golden` | 1.6597 % | 6.3038 % |
| `gpu_golden` `showcase_hall_golden_is_lit_by_its_four_ores` | passed | 22.8524 % |
| `gpu_castle_golden` `castle_sun_nave_golden`, `castle_sun_ward_golden` | 14.04 %, 88.31 % | pass (re-blessed by Plan 0136, `5a7c09b2`) |
| `gpu_outdoor_golden` `outdoor_forest_sunset_golden`, `outdoor_goldens_differ_by_time_of_day`, `planted_biomes_golden`, `the_cave_mouth_is_lit_from_outside` | 82.64 %, 86.31 %, SSIM 0.9763, 92.68 % | pass (re-blessed by Plan 0136, `5a7c09b2`) |
| `gpu_sun` `a_dig_at_depth_holds_no_light_over_its_landing` | cell [11, 11, 3] held 3 over a landed 1 | the same |
| `gpu_sun` `a_stairs_record_reads_its_slope` | passed | rays 3.1416 on every class, the record 0.8512 to 0.9553 of them |
| `gpu_sun` `a_shadowed_stairs_record_reads_its_rays` | passed | rays 3.1416 or 0.0000 by bin, 14 bins out |
| `gpu_outdoor` `flicker::a_dig_changes_nothing_outside_its_reach` | the history word one still step apart at N - 1 and N | not read in its old form (the code is the same) |
| `gpu_outdoor` `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` | A dig 1: the ring at D+0 1.12 % against 0.05 %, at D+1 0.88 % against 0.10 %, the worst frame 1.12 % against 0.10 % | A dig 1: the ring black at D+0 1.07 %, D+1 0.85 %; white 0.00 % at every level; 628.2 s |
| `gpu_outdoor` `the_underground_eye_reads_no_sky` | `surface stored 184.859` (13 851 hits) | `surface stored 184.861` (55 327 hits), direct 1398.1; 471.7 s |
| `gpu_wobble` `the_far_moves_no_worse_than_the_before` | hold +30: 94.63 % against 73.39 % + 1 | the test is gone: `c965f299` (Plan 0140 Phase 4) removed it with `KeyFar::Ray`, its before arm |

## Attribution

The short tests read at each code merge on main's first parent, the old goldens in place
(`live/bisect.sh`, one shared hold a commit). Share of pixels over 2/255.

| commit | bloom floor | bloom rich | color floor | color rich | high | performance | portable gate | showcase | dig at depth | stairs pair |
|---|---|---|---|---|---|---|---|---|---|---|
| `c17b02e2` (before Plan 0033's merge) | pass | pass | pass | pass | pass | pass | pass | pass | pass | not run |
| `2f3c9eec` (Plan 0033) | 1.0556 | 1.0764 | 0.9566 | 0.8941 | 0.6875 | 1.4705 | 1.6597 | pass | held 3 over 1 | not run |
| `2a9c6c4c` (the 2026-12-13 soak) | 1.0556 | 1.0764 | 0.9566 | 0.8941 | 0.6875 | 1.4705 | 1.6597 | pass | held 3 over 1 | pass |
| `318886a6` (Plan 0133) | 1.0556 | 1.0764 | 0.9566 | 0.8941 | 0.6875 | 1.4705 | 1.6597 | pass | held 3 over 1 | fail, rays 3.1416 |
| `924f2ce3` (Plan 0136) | 22.0139 | 21.9288 | 21.1198 | 25.1267 | 18.7205 | 25.1563 | 5.9601 | 21.0156 | held 3 over 1 | fail |
| `3404d1e5` (0140), `20d870e0` (0139), `a81a3c58` (0137), `f575bdfc` (0141) | as 0136 | as 0136 | as 0136 | as 0136 | as 0136 | as 0136 | as 0136 | as 0136 | held 3 over 1 | fail |
| `a9efef3c` (Plan 0142) | 24.1840 | 24.0608 | 23.2743 | 30.4340 | 18.7205 | 28.0608 | 6.3038 | 22.8524 | held 3 over 1 | fail |

Between `c17b02e2` and `2f3c9eec` on the first parent lie Plan 0033 and two CI fixture chores
(`7ed79183`, `e0167833`: no render code). Inside Plan 0033 (`live/bisect2.sh`):

| commit | dig at depth | the underground eye's surface reference |
|---|---|---|
| `dfb7bea0` (the parent of the sky ray's commit) | pass, the largest held over landed 0 bytes | stored 157.49, direct 1396.5 (13 851 hits), pass, 293.9 s |
| `33344db6` (brief 11g: one sky ray for the bake and the light pass) | fail: [11, 11, 3] face 1 held 3, landed 1 | stored 184.859, direct 1396.5 (13 851 hits), fail, 407.0 s |
| `2f3c9eec` (the merge) | the same | stored 184.859, fail, 292.9 s |

## Per test: class and fix

Class (a) a fault in the engine, (b) a reference a deliberate plan moved, (c) a test or rig
that no longer matches the code.

| test | class | what moved it | fix |
|---|---|---|---|
| the eight hall and gate goldens (the first table's eight rows) | b | Plan 0033's merge (about 1 %), Plan 0136 (the lighting at the render resolution, Floor at ratio 2), Plan 0142 (8 jitter phases; High at ratio 1 does not move) | re-blessed on the tip, `cc771821`; each read back at 0.0000 % |
| `performance_profile_golden`'s second claim | c | Plan 0136: Performance differs from Floor in `output_hint` alone, so its image is the floor's (0.0000 % differ) and "differs from the floor" cannot hold | `e392dcde`: a profile with no row but `output_hint` must draw the floor's image; any other must differ, as before |
| `a_stairs_record_reads_its_slope`, `a_shadowed_stairs_record_reads_its_rays` | c | Plan 0133 (`3306c664`, Phase 4's gate `sky_sample_read`: the light pass draws a sky sample only where the temporal pass takes a history; the rig's ray frame took none and read the pair's seed) | `2d2371c8`: the ray frame sets the far rest's history and the far normal's weight 1. Bars unchanged; the readings are Plan 0033 brief 11g's to the fourth digit (its A-2 table) |
| `flicker::a_dig_changes_nothing_outside_its_reach` | c | Plan 0033: `0af9cb61` (the still count in the history word's bits 16 and up), `65947902` (the far rest's history on, so bit 0 is set) | `ed2fdfd6`: the flags equal at N and N - 1, the still count one over N - 1's, the upscaler's bit set, the light bit as its setting's. Passed, 770.4 s |
| `the_underground_eye_reads_no_sky` | b | Plan 0033 brief 11g (`33344db6`): the bake's sky ray about the gradient normal, lifted a voxel; the hills' surface reference reads 184.86 where it read 157.49 | the reference re-derived (lane rule 2a), below |
| `castle_sun_*`, the four `gpu_outdoor_golden` tests | b | already re-blessed by Plan 0136 (`5a7c09b2`) | none: pass on the base |
| `the_far_moves_no_worse_than_the_before` | c | removed with its before arm by Plan 0140 Phase 4 (`c965f299`) | none |
| `a_dig_at_depth_holds_no_light_over_its_landing` | a, the bar loosened | Plan 0033 brief 11g (`33344db6`): the landed record at the shaft's foot fell (cell [11, 11, 3], face 1: landed byte 1) while the dig hold's CPU estimate (`bake/held.rs`, rays about the face's own direction) still writes 3; the bar is one byte | `90edbd62`: the bar is two bytes (the owner, 2026-12-15). Passed, 19.4 s: 20 dug cells, the largest held over landed 2 bytes |
| `gpu_bake_rule` `a_key_ray_that_ends_in_air_under_a_roof_is_not_lit` (new on 2026-12-15) | c | Plan 0133 Phase 4 (`3306c664`): the bake draws key rays under `key far baked` alone; the rig baked under the default key and read `{None: 64}` against `{Some(0): 64}` | `101dd6a0`: the rig sets `key far baked`. Bars unchanged; passed, 31.4 s |
| `gpu_bloom_golden` `bloom_vein_golden` (new on 2026-12-15) | b | passes at `318886a6` (Plan 0133); 7.2986 % at `924f2ce3` (Plan 0136); 8.2552 % on the tip (`a9efef3c` not read: the hold was cancelled for the owner's window) | re-blessed, `fada9979`; read back at 0.0000 % |
| `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` | open | red since Plan 0116's re-planting (`6e4cfba7`; `docs/reviews/2026-12-04-soak-failures-triage.md`); its white miss is gone (0.00 % at every level, 1.33 % on 2026-12-06) and the ring's bars miss (0.41 % on 2026-12-06, 1.12 % on 2026-12-13, 1.07 % here, against 0.05, 0.10 and 0.10 %) | **not fixed, red.** The owner's ruling of 2026-12-05 (no looser bar; the architect's pose rules) is on the unmerged branch `chore-soak-forest` (`36da53aa`), with `3828cd6c`'s restatement of two other tests. Reported |

A correction to `2d2371c8`'s message: it names `801b6b05` (Phase 6) as the commit the stairs
fail from. The gate `sky_sample_read` is `3306c664`'s (Phase 4); the first failing commit inside
Plan 0133's branch was not read.

## The underground eye's surface reference (lane rule 2a)

The claim and the 5 % bar stay; the stored reference moves from 157.49 to 184.86. The claim the
test exists for (the underground parts under 0.001 and 0.02) passed in every run below: the
near-eye baked visibility's mean 0.0000 in every face, the stored and direct parts 0.0000 in the
six views at both sky-ray counts.

| tree | form | surface stored | surface direct | hits | result |
|---|---|---|---|---|---|
| `dfb7bea0` (before brief 11g's commit) | old (157.49) | 157.49 | 1396.5 | 13 851 | passed, 293.9 s |
| `33344db6` (brief 11g's commit) | old | 184.859 | 1396.5 | 13 851 | failed, 407.0 s |
| `2f3c9eec` (Plan 0033's merge) | old | 184.859 | not reached | 13 851 | failed |
| `2a9c6c4c` (the weekly soak, 2026-12-13) | old | 184.859 | not reached | 13 851 | failed, 298.7 s |
| base `f014ec40` | old | 184.861 | 1398.1 | 55 327 | failed, 471.7 s |
| base | new (184.86) | the tip's run (the same engine) | | | |
| tip | old | the base's run (the same engine) | | | |
| tip | new | 184.86 | 1398.1 | 55 327 | passed, 239.3 s |

The value is the same to the fifth digit at the half lighting tier (13 851 hits, before Plan
0136) and at the render resolution (55 327 hits), so it is settled. The direct part reads 1398.1
against 1345 (+ 3.9 %, inside its 5 %): it moved before this chore read it
(`docs/plans/logs/chore-underground-eye.md`) and is 1.1 points from its bar.

## The hall row of the README's images

`node scripts/shoot-images.mjs --check --only hall`, RTX 3080 Laptop, one exclusive hold of the
perf lock a render, the release binary of this tip. Cell share at C 8, L 4.

| what | against the committed still | load1 at the hold |
|---|---|---|
| the re-shoot's own check (chore-readme-shots, 2026-12-15) | 0.003053 | not logged |
| six renders | 0.004336, 0.004248, 0.004336, 0.004336, 0.004248, 0.004336 | 11.4 to 14.1 |
| a seventh, at the new tolerance | 0.004336 | 4.4 |
| the release binary of `9dff617c` (before Plan 0142) | 0.005442 (0.0067 to 0.0069 against the six) | loaded |

The six among themselves, 15 pairs: 0 to 0.000841 (three renders identical). Their pre-rolls
differ (40 to 42 steps, 446 or 449 chunks baked, 43.4 M or 45.4 M samples; the settle 671 to
5823 steps) without moving them apart. The 98 differing cells of 22 600 lie about the ores'
glow. What separates the sessions is not read. Tolerance 0.009 (twice 0.004336, one
significant figure, the manifest's rule), `0a0772f2`.

## The full soak of 2026-12-15, cut off by the lane's cap

`SVET_GATE_OK=1 SVET_REQUIRE_SOFTWARE_ADAPTER=1 perf-lock.sh shared env LANE_SLOT=gpu lane-run.sh
4 6G cargo nextest run --workspace --profile soak --run-ignored only --no-fail-fast` on
`dc022b73`, two test threads, started 11:33:22 at load 18.76. The scope died to its cap at
11:42:57 (the kernel's OOM killer; 6G memory peak, 1G swap peak) with
`gpu_emissive_stillness` `the_vein_wall_holds_still_with_bloom` and `gpu_dynamic_lights`
`a_saturated_light_near_a_wall_draws_no_rings` running: `Summary [538.311s] 27/162 tests run:
23 passed, 4 failed, 2226 skipped`, 135 not run. The two that failed on their own are the two
rows above marked new. The cap was not raised; the orchestrator runs the tier at 16G.

## The forest branch and the fresh hole (the owner's answers of 2026-12-15)

`chore-soak-forest` merged, `51079ec7`. `gpu_wobble.rs` keeps this side (Plan 0140 Phase 4
removed the test `3828cd6c` changed). `the_forest_after_a_turn` now runs at `TURN_EYE`; it
passed at the spawn in the weekly soaks of 2026-12-06 and 2026-12-13, and **it has not been run
at `TURN_EYE` on this tree** (its hold was queued when the lane stopped).

The fresh hole today (base, the spawn): `hole A default: ring 1 lands D+[1, 2, 1] (reference
D+1); before the landing white 0.00 % black 0.00 % (32 levels), after white 0.00 % black 0.04 %,
ring white 0.00 % black 1.07 %`. The white the pose rules were written about is gone; the miss
is the ring's black (D+0 1.07 % against 0.05 %, D+1 0.85 % against 0.10 %).

The rules' one binding GPU condition, the reference dig's landing (D+4 in the old scene, band
D+3 to D+5), read on `51079ec7` at the spawn and at the first three eyes of the forest
chore's ranked list (`~/Work/svet-live-archive/chore-soak-forest/uncommitted-wip.patch` holds
that chore's step 1 and step 2 tables, never committed), one hold, 427.6 s, bars not read:

| eye | reference landings of A's three digs |
|---|---|
| the spawn | D+[1, 2, 1] |
| `[-112, 784, 582]` (rank 1) | D+[1, 2, 1] |
| `[-96, 768, 581]` (rank 2) | D+[9, 2, 1] |
| `[-96, 784, 587]` (rank 3) | D+[1, 2, 1] |

None is inside D+3 to D+5. Ranks 4 to 8 are not read. The CPU conditions (F1 to F4) were not
read on this tree: the forest chore's census file (`tests/support/above_frame.rs`) was never
committed and is not in the archive; `scratch_pose.rs` there is the older census.

### After the reboot (2026-12-15, `736827c8`)

Lavapipe, the shared perf lock, three lanes open (`lane-run.sh 4 6G`).

`the_forest_after_a_turn` at `TURN_EYE`, by name: passed, 207.5 s, 1-minute load 15.5 at its
end. `sun 60,180: floor p99 at rest 1.00, settled 0 frames after the turn`; `sun 10,180:
settled 0 frames`; `the headlamp: settled 5 frames after the turn`.

The reference landing at ranks 4 to 8 (`live/scratch-ref.patch` applied for the run and taken
out again, not committed; one hold, 609.3 s, load 4.4 at its end, bars not read):

| eye | reference landings of A's three digs |
|---|---|
| `[-144, 784, 579]` (rank 4) | D+[1, 2, 1] |
| `[-128, 784, 577]` (rank 5) | D+[8, 2, 1] |
| `[64, 496, 619]` (rank 6) | D+[1, 8, 7] |
| `[-112, 800, 587]` (rank 7) | D+[1, 2, 1] |
| `[-144, 800, 582]` (rank 8) | D+[1, 2, 1] |

With the table above: at the spawn and the eight ranked eyes no dig of A's reference lands in
D+3 to D+5 (the landings read are 1, 2, 7, 8 and 9). By the rules' step 2 no candidate's F5 is
in its band, so no pose is picked and the test is **not restated: it stays red**, its bars
untouched. Stopped for the architect with these two tables: the band is the old scene's queue
and the queue's code has moved since (Plan 0133's bake slice); the white the rules were
written about reads 0.00 %, and the miss is the ring's black. F1 to F4 were not read on this
tree (the census file was never committed).

The owner's answers 4 and 5 and the dig bar's re-read are lines in `docs/backlog.md`; the
full soak and `docs/nfr/07-startup-and-build.md`'s "No run yet" are the orchestrator's.

### The fresh hole: the architect's ruling (2026-12-15)

No run was made for this ruling; every figure is one already logged or archived.

**The band D+3 to D+5 is withdrawn, and Plan 0133's slice did not move it.**

- The reference landing is another run's figure (sequence A at the queue's start), not an
  input of the runs the bars read. Those runs' own landings are D+[1, 2, 1] at the old scene's
  pass and at both fails of 2026-12-05 (the forest chore's step 1 table, archived in
  `~/Work/svet-live-archive/chore-soak-forest/uncommitted-wip.patch`). The test uses the
  reference once, as `l <= reference + 1`, and that holds today.
- It separated the pass from the fails because all three figures crossed the re-planting
  (`6e4cfba7`), over three frames. The rules took a correlate for a condition: the architect's
  error.
- It read D+1 at the spawn on 2026-12-04 and at rank 1 on 2026-12-05
  (`f5-cand1.out` in the same archive), before Plan 0133 was on main. No eye of today's forest
  has ever read inside the band.
- F5's other two clauses (the store's word, the base's source) read the same at the pass and
  both fails. So F5 binds nothing and leaves the frame, which is F1 and F3, the owner's pose.

**Today's miss is not the pose's question.** The weekly soaks, at the spawn, sequence A:

| soak | commit | white over 8 levels | ring black, dig 1 at D+0 / D+1 |
|---|---|---|---|
| 2026-12-06 | `4efd63bb` | 1.33 % | 0.41 % (the run's worst; the test stopped at the white) |
| 2026-12-13 | `2a9c6c4c` (Plan 0033 in, Plan 0133 not) | 0.00 % | 1.12 / 0.88 % |
| this chore | `f014ec40` (Plan 0133 in) | 0.00 % | 1.07 / 0.85 % |

Both figures moved between `4efd63bb` and `2a9c6c4c`, before Plan 0133 merged; digs 2 and 3
read 0.00 %. The merge that moved them is not read. A guess: Plan 0033's one sky ray
(`33344db6`), which also left the dig hold's estimate at depth 3 over a landed 1; Plan 0120's
lighting fixes lie in the same range.

**What the test asserts: what it asserts now.** The claim and every bar stay. The ring at D+0
is the held record's value in the edit's own frame, before any fade.

**Not waiting for Plan 0131.** Its fade moves the frames from the landing on; it leaves
`bake/held.rs` and the edit's write alone (its Phase 3 notes on `plan-0131`), so its close
cannot turn a D+0 miss green, and the owner's answer of 2026-12-05 was not to leave the test
red. Its tip check of this test (the triage's route 3) is still owed once the test is green.
**No plan yet:** nothing read names the mechanism; the two reads below are a plan's spike at
a chore's size.

#### The dev brief (a chore: test code and readings, no engine code, no bar constant)

1. **The pose is rank 1, `[-112, 784, 582]`** (F1 19.5 voxels, F3 14.9 %): the rules' step 2
   with F5 gone. Steps 3 to 5 of "The fresh hole's pose rules" stand with F1 and F3 as the
   asserted frame (`ABOVE_EYE`, `above_frame`, the gate-tier CPU test, the soak test's check
   before any bar). The census is written again from the step 1 rig's text in the archived
   patch; it was never committed.
2. **The bars are read once at that pose,** by name, the `hole A` and `hole B` lines and each
   dig's ring line logged here.
   - Every bar passes: the test is green at `ABOVE_EYE`. Done.
   - A bar misses: the test stays red, no constant edited, the lines to the architect. By the
     rules that is the mechanism, not the planting.
3. **The spawn's ring is attributed either way** (it is the look the default run shows): the
   test by name, unchanged, at the spawn, on main's first-parent merges between `4efd63bb` and
   `2a9c6c4c`, `c17b02e2` and `2f3c9eec` first; inside Plan 0033 the pair `dfb7bea0` and
   `33344db6` (`live/bisect2.sh`'s). One table here: commit, white over 8, dig 1's ring at D+0
   and D+1. A guess of four to six holds of about 10 minutes, lavapipe, the perf lock.

**Done when:** the test passes by name with `git diff` showing no bar constant changed, or is
red with step 2's lines logged; step 3's table names the first commit whose ring reads over
0.10 %; the bite of the pose rules' done-when holds for F1 and F3.

**Owner question, open** (it changes a plan's scope or a bar, so it is not decided here): who
takes the held estimate's disagreement with the landed record, once step 3 names its commit.
The backlog's line gives `gpu_sun`'s two-byte bar to "Plan 0131's dig-hold rewrite", and Plan
0131 as amended does not touch the estimate.

### The fresh hole at rank 1 (dev, 2026-12-15)

**The owner's answer to the ruling's question (2026-12-15): "accept the ring".** The held
estimate's disagreement with the landed record (about 1 % of the ring darker for one to two
frames at the dig) is accepted; `RING_AT` and `RING_WORST` were to be re-blessed to the
readings at rank 1, every other bar as written, and a miss of anything but the ring's black
stops with no constant edited. The brief's step 3 (the spawn's attribution) is dropped under
this answer and was not run.

**The frame** (`tests/support/above_frame.rs`, written again from the forest chore's step 1
rig text and `scratch_pose.rs`; F1 and F3 only). `outdoor::the_dig_from_above_keeps_its_frame`
by name, the quick profile, `lane-run.sh 4 6G`: passed, 2.80 s.

| eye | ground in view | centre ray | footprint sky | `above_frame` |
|---|---|---|---|---|
| `ABOVE_EYE` `[-112, 784, 582]` | 100.0 % | grass at 19.5 | 14.9 % | in the frame |
| the spawn `[0, 640, 579]` | 100.0 % | grass at 19.5 | 27.1 % | `the pose no longer frames the sky over the footprint: 27.1 % against 14.2 % within 5 points` |

The test asserts both rows (the spawn's miss by its message), which is the bite on the gate's
side; the soak test calls the same function before its first run. The scratch bite of the soak
test (`ABOVE_EYE` at the spawn) was not run.

**The bars at `ABOVE_EYE`, read once** (`flicker::a_fresh_hole_holds_its_value_until_its_light_lands`
by name, lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, `--profile gpu --run-ignored all`,
`lane-run.sh 4 6G`, three lanes open; no bar constant edited):

| hold | wall | 1-minute load, start / end | result |
|---|---|---|---|
| shared perf lock | 227.4 s | 10.0 / 4.3 | failed |
| exclusive perf lock (lane rule 6's rerun) | 271.4 s | 4.8 / 8.5 | failed, every figure the same |

`hole A default: ring 1 lands D+[1, 2, 1] (reference D+1); before the landing white 0.00 %
black 0.00 % (32 levels), after white 0.00 % black 0.01 %, ring white 0.00 % black 0.00 %, dots
0.00 % (settled 0.00 %), shift 0.26, away +0.08`

`over 8 levels: before the landing + fade white 1.27 % black 11.95 %`; `over 16 levels: white
0.38 % black 0.63 %`; over 32 and 64, 0.00 %.

**The miss:** `A: the hole whitens over 8 levels before its light lands: 1.27 % against
0.10 %` (the white over 16 levels, 0.38 % against 0.05 %, is behind it). The test stops there:
A's per-dig ring lines and all of B are not read. The ring's black, the one bar the owner's
answer loosens, reads 0.00 % at this pose, so there is nothing to re-bless and nothing was.

| pose | white over 8 levels | ring black (the run's worst) | the first miss |
|---|---|---|---|
| the spawn (`f014ec40`, above) | 0.00 % | 1.07 % | the ring at D+0 |
| `ABOVE_EYE` (this tree) | 1.27 % | 0.00 % | the white over 8 |

Stopped for the owner and the architect with this table, by the owner's rule and the brief's
step 2 ("a bar misses: the test stays red, no constant edited"). The pose, the frame and the
gate test are committed; the test is red under its soak mark at `ABOVE_EYE`.

### The fresh hole back at the spawn, A's ring re-blessed (dev, 2026-12-15)

**The owner's answer to the table above (2026-12-15): the spawn and the accepted ring.** The
test goes back to the spawn; `ABOVE_EYE`, `above_frame` and the gate test of `1cf9670e` are
removed (they would guard no test's pose); only `RING_AT` and `RING_WORST` are re-blessed, to
the spawn's readings by the constants' rule (rounded up to 0.05, plus 0.05); a miss of
anything but the ring stops.

**Re-blessed, the owner's loosening of 2026-12-15** (A only; the readings are the soak's of
this chore, above, and both holds below):

| constant | was | read at the spawn | now |
|---|---|---|---|
| `RING_AT`, A dig 1, D+0 | 0.05 | 1.07 % | 1.15 |
| `RING_AT`, A dig 1, D+1 | 0.10 | 0.85 % | 0.90 |
| `RING_WORST`, A | 0.10 | 1.07 % (D1+0) | 1.15 |

A's digs 2 and 3 read 0.00 / 0.00 % and keep their bars. No other constant is edited.

**The test by name at the spawn** (lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`,
`--profile gpu --run-ignored all`, `lane-run.sh 4 6G`):

| hold | wall | 1-minute load, start / end | result |
|---|---|---|---|
| shared perf lock | 416.2 s | 11.7 / 11.5 | A passes; fails at B |
| exclusive perf lock (lane rule 6's rerun) | 347.7 s | 11.1 / 4.3 | the same, every figure |

`hole A default: ring 1 lands D+[1, 2, 1] (reference D+1); before the landing white 0.00 %
black 0.00 % (32 levels), after white 0.00 % black 0.04 %, ring white 0.00 % black 1.07 %, dots
0.01 % (settled 0.00 %), shift 0.94, away +0.35`; A dig 1 `1.07 %, D+1 0.85 %`, digs 2 and 3
`0.00 %, 0.00 %`; the worst frame D1+0. **A passes every bar** with the three constants above.

`hole B default: ring 1 lands D+[1, 1, 1, 1, 3, 1] (reference D+1); before the landing white
0.28 % black 2.93 % (32 levels), after white 0.00 % black 0.01 %, ring white 21.67 % black
1.83 %, dots 0.06 % (settled 0.00 %), shift 0.35, away +0.02`. B's white before the landing:
over 8 levels 0.29 %, 16 0.28 %, 32 0.28 %, 64 0.27 %; black 13.14, 6.91, 2.93, 0.00 %.
`frames over 2 % at 4 levels: D5+0 ring 21.5/0.9 hole 0.3/17.2; D5+1 ring 21.7/0.3 hole
0.3/14.9; D5+2 ring 8.0/0.1 hole 0.2/12.5`; dig 5 `digs whole 2 at D+0, +2 from D-1`.

**The miss:** `B dig 5: ring 1 lands D+3 (reference D+1)`, the landing bound
(`l <= reference + 1`), not a ring bar. The test stops there, so B's per-dig ring lines are
not read. From the `hole B` line the bars behind it would read: the black over 32 levels
before the landing 2.93 % (2 %, and `BLACK_32` 1.55 %), the white over 16 levels 0.28 %
(0.15 %), the ring's white 21.67 % (2 %), the ring's black 1.83 % (`RING_WORST` 1.35 %). In
the old scene (`c0aee08f`, the forest chore's log) B read D+[1, 1, 1, 1, 2, 1] against a
reference of D+4, black 1.37 %, ring white 0.03 % black 1.21 %. B has not been read on this
forest before: every soak since the re-planting stopped at A.

Stopped for the owner and the architect by the owner's rule: B's `RING_AT` and `RING_WORST`
are not re-blessed (unread behind the landing's miss), and the test is red at B's dig 5.

