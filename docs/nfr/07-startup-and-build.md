# NFR section 7: startup and build, the readings

> The budgets are in `../nfr.md` section 7, one bullet per figure; this file holds every reading
> taken against them, each naming its machine, commit and load. New readings go here. A reading
> that replaces a proposal also updates the bullet in `nfr.md`. A bare `§N` in this text is a
> section of `nfr.md`. The gate readings, the first-frame readings before Plan 0108, the loading
> screen's, the build's and pipeline creation's were in `nfr.md` until 2026-12-01.

## The test gate's wall time (the gate-time chore, 2026-11-24)

The chore on branch `chore-gate-time`, cut from main at `193cae15` (v0.72.0), owner's go of
2026-11-24 ("the gate-time cut first"), against the 19 min line of §7.

**Machine and conditions, every run below.** The dev reference (AMD Ryzen 9 5900HS, 16
threads, 30 GiB), lavapipe (Mesa 26.2.5, LLVM 23.1.3), `cargo nextest run --workspace --profile
gate --status-level pass --final-status-level fail`, the gate's binaries built before the run
(147 s, 12 build jobs, outside the lock), exclusive perf lock, 16G memory cap, no test-thread
cap, on AC power. A run starts once the 1-minute load is under 2 (the load at its start and end
are given). **The CPU ran capped at its 3.3 GHz base clock** (`scaling_max_freq` 3 301 000 kHz
on all 16 threads against `cpuinfo_max_freq` 4 683 471, amd-pstate-epp, boost flag 1): asusd
switched to its quiet profile when the AC dropped at 2026-11-23 15:14, and the cap stayed after
the AC came back. The readings below are at that cap, so they read about 1.42 times (4.68 / 3.30)
slower in compute-bound work than the same box at full clock.

### Attribution at the base (`193cae15`)

| | Reading |
|---|---|
| Wall (nextest summary) | **2145.0 s** (35.7 min); load 1.83 at the start, 3.05 at the end |
| Tests | 1361 run, 1361 passed, 242 skipped |
| The lavapipe group (334 tests in `gpu_*` binaries, `max-threads = 1`) | 2141.2 s serial |
| CPU tests (1027, beside the group) | 387.0 s serial |
| Tests over the 10 s line | 72 (62 GPU, 10 CPU), 17.1 min of the serial time |
| A GPU test's time | median 6.0 s, p25 3.9, p75 8.5, p90 12.4 |

- **What bounds the wall:** the lavapipe group's serial sum. 2141.2 s of GPU tests at one at a
  time against a 2145.0 s wall; the CPU tests finish beside it. Build time is outside the
  figure (the binaries were built first).
- **Why one at a time wasted the box:** the 1-minute load sat near 3 through the run on 16
  threads. Most of a GPU test's time is pipeline creation (each test process builds its frame's
  compute pipelines, which lavapipe compiles through LLVM on the calling thread), not
  rasterising, so one lavapipe process does not spread over the cores. Device creation and
  shader compilation per test process are the fixed cost; the engine's pipeline cache (its own
  backlog entry) is the lever on that cost and is not this chore's.
- **Box state against growth.** Against Plan 0096's lane gate of 2026-11-23 05:40 (`501bcd95`,
  same boot, `p9-gate3.log` in its archive), the tests both runs share (1 s or more) read a
  median 1.44 times longer on the GPU and 1.25 on the CPU (`castle_vector` 16.7 to 20.0 s,
  `showcase_vector` 11.8 to 15.3, `the_castle_path_flies_in_air` 12.3 to 17.4). Between those
  commits `svet-world`, `svet-sim`, `determinism.rs` and `path.rs` are unchanged and the
  manifests differ only in version numbers, so the CPU tests' growth is the box. The clock cap
  above (set at 15:14 that day, after that run) is 1.42 times, which accounts for the GPU
  tests' 1.44 within about 1 %; the CPU tests scale less than the clock (memory-bound work).
  Against Plan 0098's close log (`merge-gate.log`, loaded) the same tests read 0.99 (GPU) and
  0.98 (CPU): this quiet base and that loaded run agree. So the 2153 s at Plan 0098's close is
  the clock cap, not Plan 0098's shaders (an inference from the ratios; no run of main before
  Plan 0098 at the cap was taken).

### The lavapipe group's thread count

| `max-threads` | Commit | Wall | GPU serial sum | Median GPU test against N = 1 | Tests over 2x their N = 1 time | Load start / end |
|---|---|---|---|---|---|---|
| 1 (base) | `193cae15` | 2145.0 s | 2141.2 s | | | 1.83 / 3.05 |
| 2 | `193cae15` | 1190.3 s | 2369.2 s | 1.10 | 1: `gpu_entity_pool` `a_reload_keeps_the_picture_steady` 9.2 to 23.4 s | 1.76 / 4.59 |
| 3 | `a1bba8d1` (scripts only) | 889.7 s | 2651.3 s | 1.26 | 1: `gpu_bake` `a_baked_view_is_final_on_its_first_frame` 6.7 to 21.8 s | 1.99 / 4.61 |

Every run 1361 of 1361 passed. Plan 0072 Phase 4 read the same shape on 2026-11-12 (656 s at
1, 355 to 368 at 2, 259 to 262 at 3). The owner's go on two threads stands from 2026-11-22
(`docs/reviews/2026-11-22-backlog-review.md`, answer 3); `.config/nextest.toml` takes 2
(`909a2552`). Three is an owner question (the chore's report).

### Tests shortened (tier unchanged)

Each test below runs arms that share nothing but the device (each its own mirror and frame, or
its own fly-through process) one after another; they now run on scoped threads
(`support::joined` re-raises a thread's panic), so their pipeline compilation overlaps. No
assertion, scene, frame count or golden changed (`ad790c40`). Quiet means alone, one test
thread, load under 2 at the start, at the cap.

| Test | Base gate (N = 1) | Alone, quiet, after | Quiet after gate (N = 2) |
|---|---|---|---|
| `gpu_golden` `uniform_chunks_render_identically_from_their_mips` | 24.0 s | 10.3 s | 11.8 s |
| `gpu_loading` `a_sliced_pre_roll_bakes_what_an_unsliced_one_bakes` | 22.5 | 14.0 | 14.1 |
| `gpu_indirect` `the_channel_holds_the_lamps_bounce_only` | 19.8 | 7.7 | 8.7 |
| `gpu_dynamic_lights` `a_red_light_near_a_wall_draws_no_rings_under_fsr2` | 19.8 | 13.1 | 13.7 |
| `gpu_golden` `hit_buffer_views_match_the_single_pass_march` | 17.0 | 8.4 | 8.7 |
| `gpu_golden` `fsr2_golden_matches_and_rcas_is_bypassed_at_zero` | 17.0 | 12.9 | 12.1 |
| `gpu_golden` `upscaled_golden_sharpens_within_the_neighbourhood` | 15.8 | 12.5 | 11.6 |
| `gpu_entities` `the_probes_and_the_bake_see_no_entity` | 16.4 | not read alone | 10.5 |

The soak test `a_saturated_light_near_a_wall_draws_no_rings` shares the rings helper and
overlaps the same way.

### Tests whose tier changed

**None.** No test took the soak mark or the sole mark in this chore. The GPU tests over the line
at the cap that are over it at full clock too by the ratio (over 14.2 s at the cap) are the
gate's only test of their mechanism: most are the deliberate gate variants of soak tests
(`a_red_light_near_a_wall_draws_no_rings_under_fsr2`), the
three loading-screen runs are one fly-through process each, and the rest step one rig whose
state carries from arm to arm (a second bake on the same store, a frame swapped mid-run), so
overlapping their arms would change what they test. With the wall under the line they stay in
the gate and are listed here:

| Binary | Test | Base gate (N = 1) | Quiet after gate (N = 2) |
|---|---|---|---|
| `flythrough::gpu_loading` | `a_benchmark_warms_up_from_the_first_world_frame` | 17.7 | 21.3 |
| `flythrough::gpu_dynamic_lights` | `a_pulsing_emitter_marks_only_where_its_light_lands` | 17.4 | 18.8 |
| `flythrough::gpu_loading` | `a_source_switch_shows_the_loading_frames_before_the_new_world` | 12.8 (a) | (a) |
| `flythrough::gpu_bake` | `a_bake_with_no_key_light_leaves_the_other_words` | 16.4 | 15.7 |
| `flythrough::gpu_entities` | `a_moving_entity_leaves_no_ghost_and_no_stale_shadow` | 16.1 | 16.6 |
| `flythrough::gpu_entities` | `history_does_not_cross_between_instances` | 14.5 | 13.5 |
| `flythrough::gpu_golden` | `dark_cave_golden_is_lit_by_its_ore_alone` | 14.4 | 15.9 |
| `flythrough::gpu_bake_tiers` | `a_lod_only_chunk_in_a_partial_reach_casts_from_its_mip` | 14.3 | 13.5 |
| `flythrough::gpu_queue_reach` | `a_break_through_reaches_the_far_wall` | 14.3 | 13.1 |

(a) Corrected by Plan 0109 Phase 6a (2026-11-27, `85f36761`, lavapipe, exclusive perf lock, the
test alone by name, five runs, loaded at 3.7 to 9.9): the median of 11.1, 12.7, 12.8, 13.8 and
13.9 s. It read 17.0 and 18.1 s here, then 27 to 66 s from the Plan 0099 merge until Plan 0109
(the switched pre-roll's 30-step recheck); `docs/plans/logs/0109.md` holds the runs.

A test's time at two threads includes its partner's contention (median 1.10 times its N = 1
time), so `scripts/test-times.mjs` over a two-thread log counts more tests over the line than
the same tree at one (76 against 72 here); the line is read on a test's N = 1 time.

**The sole mark** (owner, 2026-11-24): a test over the line that is the gate's only test of its
mechanism and cannot be shortened may leave the gate as `#[ignore = "sole: <mechanism>"]`; the
soak and full tiers run it, and `node scripts/test-changed.mjs` runs it whenever its package or
a dependency changed (`a1bba8d1`). The list is derived from the marks:
`node scripts/test-changed.mjs --list-sole` (empty at this chore's tip). CI's push run does not
run a sole test, so **the weekly soak is its only other net**; a red weekly soak is then the
only signal from CI for those tests.

### After (`909a2552`)

**1133.2 s** (18.9 min, under the 19 min line by 7 s), 1361 run, 1361 passed, 242 skipped;
load 1.98 at the start and 4.14 at the end; the lavapipe group 2251.6 s serial at two threads,
the CPU tests 372.7 s; at the 3.3 GHz cap. The same tree's first run started at a load of 10.3
(the lock was held by a soak run while it queued): 1201.3 s, 1361 passed, loaded, indicative.

### The weekly soak run of 2026-11-23 (run 45165663078, main `123964e7`), read again

Red with 5 of 111 failing, 9978 s. Read on this tree (`909a2552`) under the perf lock, one
test thread, quiet at the start:

| Test | CI (`123964e7`, GPU tests in parallel) | Here (`909a2552`, lavapipe) |
|---|---|---|
| `gpu_wobble` `the_wobble_table_over_the_arm_set` | failed after 6575.7 s: `stop +0 near 19.30 % against the lighting-off 0.04 % + 2` | not run: a reading in `mod reading` with no assertion since Plan 0098 (`c46fb41a`) |
| `gpu_fsr2` `a_still_camera_under_our_upscaler_is_nearer_the_linear_supersampled_render_than_a_blit` | `ours 3.256 not below the blit's 2.738` | passed, 34.3 s |
| `gpu_upscale` `a_still_camera_upscales_nearer_the_supersampled_render_than_the_bilinear_blit` | `upscaled 3.341 not below bilinear 2.774` | passed, 32.8 s |
| `gpu_shutdown` `the_headless_flythrough_exits_through_every_teardown_stage_within_bound` | the run over its 120 s bound (stdout stops after `structures:`) | passed, 55.5 s |
| `gpu_outdoor` `the_underground_eye_reads_no_sky` | `surface stored 157.49023807374985` | **failed, the same value**, 224.2 s |

`the_underground_eye_reads_no_sky` is a real failure, deterministic across CI's and this box's
lavapipe: the surface reference's stored part reads 157.49 against the bar's 149.7 within 5 %
(+5.2 %), a reading taken at `2fe4598c`. The near-eye visibility bar before it passed; the
parts after the reference in the test's loop were not reached. Not fixed here: the reference moving is an engine
change to attribute, not a tier fault. The two still-camera upscaler failures do not reproduce
on this tree; whether main since `123964e7` or CI's older LLVM 21 lavapipe explains them, the
next weekly run shows. The shutdown bound is CI's load (the `ci-soak` profile runs the GPU tests
in parallel, and this test's fly-through process competes with them).

### The `gpu_wobble` soak tests on one baked store (Plan 0104 Phase 0b, `127e7672`)

Quoted from [`plans/logs/0104.md`](../plans/done/logs/0104.md) ("Phase 0b"), not read again. The
RTX 3080 Laptop (driver 615.78.08) and lavapipe (llvmpipe Mesa 26.2.5, LLVM 23.1.3) on the RTX
laptop machine, each test alone under the exclusive perf lock, nice 19, from a frozen release
copy of the binary at `127e7672`; the 1-minute load at the lock.

| Test | Adapter, frame | Load | Wall | Settle | Reads (fly 180 / fly 20) |
|---|---|---|---|---|---|
| `the_defaults_hold_still_at_rest_and_the_far_holds` | RTX, 1920x1080 | 1.42 (22:06:26) | 145 s | 30.1 s | 60.8 / 45.0 s |
| `the_defaults_hold_still_at_rest_and_the_far_holds` | lavapipe, 960x540 | 0.87 (22:09:30) | 253 s | 141.4 s | 60.6 / 46.9 s |
| `the_far_moves_no_worse_than_the_before` | RTX | 1.29 (22:08:51) | 5 s | 0.2 to 0.3 s each | |

The forest test before the shared settle (Plan 0104 Phase 0, six arms at 1920x1080) read 771 s
on the RTX and 12 538 s on lavapipe. Its bar on lavapipe is 600 s. The other test was not read
on lavapipe in Phase 0b.

## The gate's wall at each close, against the 19 min line (12 min until 2026-11-18)

Every run: the dev reference on lavapipe, release-free `cargo nextest run --profile gate`,
exclusive perf lock, `--status-level pass`. "Quiet" is a 1-minute load under about 3 at the lock
with no other lane building; a loaded run is indicative and not a reading against the line. The
notes below the table are the readings as recorded, in the same order.

| Date | Close of | Tree | Tests | Wall s | Load at the lock | Standing and note |
|---|---|---|---|---|---|---|
| 2026-11-05 | Plan 0057 | `bb5fa9d` | 731 | 1300.7 | 0.93, quiet | over 12 min |
| 2026-11-05 | (re-read) | `7cd77ad` | 729 | 1313.4 | 4.62, loaded | over 12 min |
| 2026-11-09 | Plan 0059 | `d1e3468` | 725 | 850.2 | 1.92, quiet | over 12 min |
| 2026-11-10 | Plan 0066 Phase 2 | `9359b82` | 725 then 697 | 771 then 505 | 0.70 and 1.40, quiet | under 12 min with the 28 soak marks |
| 2026-11-11 | Plan 0064 | `72ff4cb` | 757 | 553.4 | 3.8, quiet | under 12 min |
| 2026-11-12 | Plan 0072 Phase 1 | `5909af8` | 830 | 700.4, 793.6, 785.2 | 1.74 to 1.96, quiet | two of three over 12 min |
| 2026-11-13 | Plan 0072 Phases 2 and 4 | `1626405`, `e34e106` | 830 | 656.0 | 1.30 to 1.95, quiet | under 12 min at one lavapipe thread |
| 2026-11-13 | Plan 0072 | `4b7f822` | 844 | 609.8 | 1.46, quiet | under 12 min |
| 2026-11-16 | Plan 0063 | `8a6e8434` | 949 | 1038.6 | three lanes, loaded | over 12 min, indicative |
| 2026-11-17 | Plan 0069 | `11a4d2fb` | 1018 | 937.0 | 16.1, loaded | over 12 min, indicative |
| 2026-11-17 | Plan 0088 | `adfcb463` | 1105 | 1162.5 | 1.83, loaded | over 12 min, indicative |
| 2026-11-18 | Plan 0077 | `c1e3fa6f` | 1138 | 1107.4 | 2.9, quiet | over 12 min; the owner raised the line to 19 min the same day |
| 2026-11-18 | Plan 0079 | `26c92fb8` | 1174 | 1208.2 | 16.9, loaded | over 19 min by 68 s, indicative |
| 2026-11-19 | Plan 0083 | `95cd980b` | 1228 | 1263.3 | 6.77, loaded | over 19 min, indicative |
| 2026-11-19 | Plan 0086 | `f8cbcb2d` | 1255 | 1792.6 | 1.40, quiet | over 19 min by 653 s; accepted by the owner as a disclosed reading |
| 2026-11-20 | Plan 0094 | `fbe9af7c`, `0d956f17` | 1281, 1280 | 1711.4, 1588.2 | 1.82 quiet, about 3 loaded | over 19 min; accepted by the owner as a reading |
| 2026-11-22 | Plan 0097 | `339e4f18` | 1316 | 1498.0 | 3.15, loaded | over 19 min by 358 s, indicative |
| 2026-11-23 | Plan 0096 | `466460bd` | 1348 | 1470.4 | 17.66, loaded | over 19 min by 330 s, indicative |
| 2026-11-24 | Plan 0098 | `1f08691b` (`c5af509a`) | 1361 | 2153.4 | 21.6, loaded | over 19 min by 1013 s; the CPU's 3.3 GHz cap, not the plan |
| 2026-11-24 | Plan 0087 | `27cb1c65` | 1363 | 849.9 | 1.89, quiet | under 19 min; the first reading at full clock since the cap |
| 2026-11-24 | Plan 0102 Phase 4 | `be97152a` then `860c0ae6` | 1363 then 1358 | 894.3 then 868.3 | 1.51 and 3.12, loaded | the own upscaler's removal saves 26.0 s |
| 2026-11-24 | the gate-time chore | `193cae15` then `909a2552` | 1361 | 2145.0 then 1133.2 | under 2, CPU capped at 3.3 GHz | under 19 min with the lavapipe group at two threads |
| 2026-11-25 | Plan 0100 Phase 9 | `c5316ca7` | 1385 | 1419.6 | 29.9, loaded | not a reading against the line |
| 2026-11-26 | Plan 0099 Phase 6c | `fed59ead` | 1417 | 1000.0 (four parts summed) | 2.1 to 15.9, loaded | under 19 min as a sum of parts, indicative |
| 2026-11-26 | Plan 0104 Phase 6c | `7cd1f816` | 1439 | 1173.2 (four parts summed) | 10.2 to 11.7, loaded | over 19 min by 33 s as a sum of parts, indicative |
| 2026-11-26 | Plan 0106 | `40fbb9fa` | 1452 | 958.9 | 6.60, loaded | under 19 min, indicative |
| 2026-11-27 | Plan 0093 | `35772be5` | 1464 | 1038.7 | 30.67, loaded | under 19 min, indicative |
| 2026-12-04 | Plan 0128 Phase 6 | `89c957d7` | 1835 | 1076.1 | 1.91 at the start, a lane building mid-run | under 19 min; over 849.9 s by 226 s (about 985 s quiet-equivalent, an estimate) |
| 2026-12-04 | Plan 0128 close | `0ae0a4df` | 1835 | 958.6 | 0.23, quiet, no lane building | under 19 min by 181 s; over 849.9 s by 109 s (472 more tests) |
| 2026-11-27 | Plan 0105 | `89f04227` | 1476 | 1090.8 | 11.0, loaded | under 19 min, indicative |
| 2026-11-27 | Plans 0109 and 0108 | `c879115c` | 1491 | 1310.7 | 25.9, loaded | over 19 min by 171 s, not a reading against the line |
| 2026-11-27 | Plan 0107 | `c3f71262` | 1506 | 923.5 | 3.41, quiet | under 19 min |
| 2026-11-28 | Plan 0111 | `26069b0b` | 1519 | 970.8 | 1.42, quiet | under 19 min; one test over 10 s was the plan's, fixed at `b449c4ff` |
| 2026-11-30 | Plan 0089 | `83066e10` | 1585 | 1447.9 | about 50, loaded | over 19 min by 308 s, indicative; a quiet re-read owed |
| 2026-12-01 | Plan 0091 | `02bd1e7b` | 1651 | 1131.4 | 16.1, loaded | under 19 min by 9 s, indicative |
| 2026-12-03 | Plan 0125 | `972e1664` | 1819 | 1063.9 | 1.10 before the build, 2.75 at the end | under 19 min; 59 tests over 10 s, none the plan's |
| 2026-12-05 | Plan 0129 | `083294c4` | 1944 | 1894.3 | 20.7 at the lock, 11.2 at the end, three lanes, loaded | over 19 min by 754 s, indicative, not a reading against the line; 163 tests over 10 s, none the plan's |
| 2026-12-08 | Plan 0092 | `1319688d` | 1966 | 2523.1 | 7.49 at the start, 12.64 at the end, shared lock beside other lanes' gates, loaded | over 19 min by 1383 s, indicative, not a reading against the line; 237 tests over 10 s, none the plan's (`gpu_reload` 9.7 s) |
| 2026-12-13 | Plan 0136 | `3be38be6` | 2046 | 2078.2 | 6.74 at the start, 6.53 at the end, shared lock, CPU capped at 3.30 GHz, loaded | over 19 min by 938 s, indicative, not a reading against the line; 185 tests over 10 s; the plan's four `gpu_far_field` `filter` tests 24.2 to 37.7 s |
| 2026-12-14 | Plan 0141 | `d46851a7` | 2093 | 2432.0 | 15.4 at the start, 7.45 at the end, shared lock beside Plan 0142's lane, loaded | over 19 min by 1292 s, indicative, not a reading against the line; 205 tests over 10 s; the plan's `a_far_hit_with_no_sun_cell_reads_its_horizon` 38.5 s, its soak mark owed |
| 2026-12-18 | Plan 0147 | `f784d820` | 2121 | 1580.5 | 3.11 at the start, 2.14 at the end, exclusive lock, CPU capped at 3.30 GHz | over 19 min at 3.30 GHz cap (~1113 s full-clock equivalent, down 498 s vs Plan 0136's 2078.2 s at the same cap); 132 tests over 10 s (none new from Plan 0147) |

### The readings as recorded

**Reading (Plan 0057 close review, 2026-11-05, bb5fa9d with the fix pass and main merged, 731 tests, dev reference on lavapipe, exclusive perf lock, 16G cap, built tree, `--status-level pass`, load 0.93 at the start and 2.03 at the end, nothing else running):** gate **1300.7 s, over the 12 min proposal**. Earlier the same day, with reads beside it, 1702.5 s, 730 tests, load 1.77 to 1.85; dev's run at 2de29c6 924.7 s. Sum of tests about 1636 s, `flythrough::settle` the largest at 358 s over 37 tests, then `golden` 218 s, `look` 182 s. Over the 30 s line: `a_corner_tie_ray_hits_the_same_voxel_through_the_same_face_with_and_without_skips` 40.4 s (69.1 s in the earlier run), `a_dug_hole_settles_within_the_bar` 31.8 s.
**Reading (2026-11-05, 7cd77ad, 729 tests, all passed, dev reference on lavapipe, exclusive perf lock, 16G cap, built tree, `--status-level pass`, load 4.62 at the start and 2.81 at the end, so loaded, nothing else running):** gate **1313.4 s, over the 12 min proposal**, with those two tests on the soak list. Sum of tests about 1662 s, `flythrough::settle` 338 s over 36 tests. Over the 30 s line: `smoothed_normals_cut_the_normal_error_and_move_no_hit` 32.3 s, `the_tone_pass_reproduces_the_composites_bytes_on_every_golden_pose` 31.8 s, `castle_gate_golden` 31.1 s (its first render on that cache; alone 27.4 s cold, 11.4 to 13.3 s warm), `a_face_hidden_from_every_eye_is_settled_before_it_is_seen` 30.8 s.
**Reading (Plan 0059 close review, 2026-11-09, d1e3468 with main merged, 725 tests, all passed, 75 skipped, dev reference on lavapipe, exclusive perf lock, 16G cap, build in the same timed run, `--status-level pass`, load 1.92 at the start and 2.34 at the end):** gate **850.2 s, over the 12 min proposal** but 35 % under the 1313.4 s before the table's deletion, with the `flythrough::settle` binary back in the gate. Sum of tests 20.0 min serial. None over the 30 s line; the slowest `the_castle_stands_in_the_hall_with_its_gate_facing_the_spawn` 25.7 s.
**Reading (Plan 0066 Phase 2, 2026-11-10, dev reference on lavapipe, exclusive perf lock, 16G cap, built tree, `--status-level pass`, nothing else running):** before the 10 s marks, 9359b82, 725 tests, all passed, load 0.70 at the start and 1.60 at the end: gate **771 s**, 18.5 min serial, 28 tests over 10 s (7.5 min of it; the list is in the plan's readings log). With the 28 marked `#[ignore = "soak"]`, 697 tests, all passed, load 1.40 at the start and 1.56 at the end: gate **505 s, under the 12 min proposal**, 11.6 min serial; four tests read 10.9 to 12.9 s that read 5.9 to 10.0 s in the first run. The 28 alone under `--profile soak --run-ignored only`: 272 s, all passed. One phase's gpu check, `binary(=gpu_look)` (what `--binaries gpu_look` selects): 60 s wall, 11 tests. At the close (owner, 2026-11-11) `castle_vector` and `showcase_vector` went back into the gate as CPU tests (548f4b9), leaving 26 soak marks; the gate was not re-read after it.
**Reading (Plan 0064 close review, 2026-11-11, 72ff4cb with main merged, dev reference on lavapipe, exclusive perf lock, 16G cap, `scripts/build-guests.sh` first, `-j 12`, `--status-level pass`, load 3.8 at the start and 1.2 at the end):** 757 tests, all passed, 102 skipped: nextest **553.4 s**, 597 s with the build of the merged crates; under the 12 min proposal. Over the 10 s line, none of them the plan's: `castle_vector` 17.9 and `showcase_vector` 16.0 (CPU, in the gate by the owner's call), `a_baked_view_is_final_on_its_first_frame` 12.5, `uniform_chunks_render_identically_from_their_mips` 11.5, `the_rig_reads_the_default_look` 11.3, `the_score_blends_distance_and_the_view` 10.2 s.
**Reading (Plan 0072 Phase 1, 2026-11-12, 5909af8, dev reference on lavapipe, exclusive perf lock, 6G cap, built tree, guests built, `--status-level pass`, three runs, load 1.74 to 1.96 at the start and 1.46 to 2.76 at the end):** 830 tests, all passed, 104 skipped: nextest **700.4, 793.6 and 785.2 s**, the second and third over the 12 min proposal. The lavapipe group (189 tests, `max-threads = 1`) sums to 700.3, 793.5 and 785.1 s serial, the wall to 0.1 s; the 641 CPU tests sum to 241 to 265 s beside it. Over the 10 s line in the first run: `castle_vector` 18.7 and `showcase_vector` 18.4 (CPU), `a_baked_view_is_final_on_its_first_frame` 17.6, `the_castle_path_flies_in_air` 15.0 (CPU), and six lavapipe tests at 10.3 to 12.8 s.
**Reading (Plan 0072 Phases 2 and 4, 2026-11-13, 1626405 and e34e106, the same setup, Phase 2's dev profiles, load 1.30 to 1.95 at the start):** at `max-threads = 1`, **656.0 s**, under the 12 min proposal, 830 passed, 104 skipped. The lavapipe group at 2 and 3, three runs a cell, 830 passed in each: N = 2 354.6 to 368.2 s, N = 3 258.6 to 262.0 s, with or without `LP_NUM_THREADS=8`; but in every run `gpu_bake`'s `a_dug_emitter_leaves_the_near_ring_at_once` took 2.5 to 2.7 times its N = 1 time (17.4 to 19.2 s against 6.2 to 7.9), and at N = 3 `a_dug_hole_is_final_on_its_first_frame` too (18.2 to 19.1 s against 5.4 to 9.5). By Plan 0072's rule (no test over twice its N = 1 time) the group stays at 1 and the 12 min proposal stands; the review's 8 min (480 s) proposal is not taken.
**Reading (Plan 0072 close review, 2026-11-13, 4b7f822 with main c1d1d3f merged, dev reference on lavapipe, exclusive perf lock, 6G cap, -j4, built tree, guests built, `--status-level pass`, load 1.46 at the start and 2.16 at the end, a second lane building beside it):** 844 tests, all passed, 78 skipped: nextest **609.8 s, under the 12 min proposal**, the lavapipe group at `max-threads = 1`. Over the 10 s line: `castle_vector` 18.0, `the_castle_path_flies_in_air` 16.5, `showcase_vector` 16.1 (CPU), `a_baked_view_is_final_on_its_first_frame` 12.9, and four more at 10.3 to 11.4 s.
**Reading (Plan 0063 close, 2026-11-16, 8a6e8434 with main merged, dev reference on lavapipe, perf lock, 6G cap, -j4, `--test-threads 2`, `--status-level pass`, three lanes running, so loaded):** 949 tests, all passed, 99 skipped: nextest **1038.6 s, over the 12 min proposal**, taken from the lane's run on the same tree. The plan's own tests add about 6 s (`walker_walk_golden` 4.5 s, the rest under 0.5 s each). Fifteen tests over the 10 s line, none the plan's: `showcase_vector` 19.5 and `the_castle_path_flies_in_air` 19.4 (CPU, kept in the gate), `a_dig_is_never_withdrawn` 17.4, `a_baked_view_is_final_on_its_first_frame` 17.3, and eleven lavapipe tests at 10.0 to 13.3 s under this load; not re-read quiet.
**Reading (Plan 0069 close review, 2026-11-17, 11a4d2fb with main merged, dev reference on lavapipe, exclusive perf lock, 16G cap, `scripts/build-guests.sh` first, `--status-level pass`, two lanes, load 16.1 at the queue and 1.3 near the end, so loaded):** 1018 tests, all passed, 107 skipped: nextest **937.0 s, over the 12 min proposal**. The plan's own tests add about 17 s (`gpu_settings` 3.1 to 5.5 s each, the CPU tests under 0.1 s each). Twelve tests over the 10 s line, none the plan's: `castle_vector` 18.7, `the_castle_path_flies_in_air` 17.9 and `showcase_vector` 17.1 (CPU, kept in the gate), `a_baked_view_is_final_on_its_first_frame` 16.4, and eight more at 10.4 to 12.4 s.
**Reading (Plan 0088 close review, 2026-11-17, adfcb463 with main merged, dev reference on lavapipe, exclusive perf lock, 6G cap, `-j4`, `--test-threads 2`, `scripts/build-guests.sh` first, `--status-level pass`, three lanes open, load 1.83 at the start and 3.11 at the end, so loaded):** 1105 tests, all passed, 125 skipped: nextest **1162.5 s, over the 12 min proposal**. The plan's own tests add about 1 s (`the_outdoor_path_flies_in_air` 0.67 s, the rest under 0.25 s); its `a_path_run_writes_its_report` is soak, 130.3 s by name. Eleven lavapipe tests over the 10 s line, none the plan's, 10.1 to 13.8 s under this load; not re-read quiet.
**Reading (Plan 0077 close review, 2026-11-18, the closing tree at c1e3fa6f plus the close's docs and the 0.64.0 bump, main at becf18c7 (the fork), dev reference on lavapipe, exclusive perf lock, 16G cap, the gate's binaries built before the lock, `--status-level pass`, one lane, load 2.9 at the lock and 2.1 at the end, quiet):** 1138 tests, all passed, 127 skipped: nextest **1107.4 s, over the 12 min proposal**, as every close since Plan 0057's. The plan's own tests add about 30 s (`gpu_entity_library` 4.6 to 5.0 s each, `the_belt_and_the_chooser_over_the_carved_view` 7.2 s, `the_picker_draws_its_rows` 3.5 s with the spider's icon made in debug, the rest under 2 s). Fifteen tests over the 10 s line, none the plan's: `castle_vector` 19.9, `showcase_vector` 17.9, `the_castle_path_flies_in_air` 17.1 and `the_mouth_leads_in_and_the_chamber_is_roofed` 14.4 (CPU, kept in the gate), `a_baked_face_ignores_the_sky` 13.8, and ten more at 10.3 to 13.2 s.
**Reading (Plan 0079 close review, 2026-11-18, the merge of main 9202042e into plan-0079 26c92fb8 plus the close's docs and the 0.65.0 bump, dev reference on lavapipe, exclusive perf lock, 16G cap, the gate's binaries built before the lock, `--status-level pass`, three lanes open, load 16.9 at the lock (another lane building) and 6.4 at the end, loaded: indicative):** 1174 tests, all passed, 129 skipped: nextest **1208.2 s, over the 19 min budget set the same day (1140 s)** by 68 s. The plan's own tests are CPU and run beside the lavapipe group: `the_room_course_hashes_to_the_pinned_constant` 7.2 s, `the_wander_stays_in_the_room_and_never_embeds` 6.6 s, `a_dig_under_a_wandering_walker_drops_it` 1.3 s, the rest under 0.8 s (about 17 s serial against the plan's +15 s estimate); none joins the serial lavapipe group that sets the wall. Twenty-one tests over the 10 s line, none this plan's (`castle_vector` 22.8 s, `showcase_vector` 21.3 s, `the_castle_path_flies_in_air` 20.1 s, the rest 10.1 to 16.8 s). The dev's tip gate at 9eecac9b (6G cap, `--test-threads 2`, load 4.1 at the start) read 1218.6 s on 1148 tests. A quiet re-read is owed before the 19 min line is judged.
**Reading (Plan 0083 close review, 2026-11-19, the plan's tip 95cd980b (main 8af22f95 merged; one docs commit of main not in it), dev reference on lavapipe, exclusive perf lock, 16G cap, the gate's binaries built before the lock, `--status-level pass`, the owner's untracked structure moved aside, three lanes open, load 6.77 at the lock and 4.47 at the end, loaded: indicative):** 1228 tests, all passed, 134 skipped: nextest **1263.3 s, over the 19 min budget**, 21 min 15 s wall; 27.7 min serial, 29 tests over the 10 s line (7.2 min of it). The plan's own tests over the line are five CPU run tests that generate the castle's world (`the_spider_builds_on_every_source_castle` 26.4, `the_built_castle_has_an_icon` 24.0, `the_ghost_is_a_coarse_copy_in_its_frame` 23.7, `the_castle_loads_through_the_scene` 22.3, `the_castle_world_maps_the_structures` 21.6 s); two of them need only the castle's table, which `setup::world_table` gives without the build (`docs/backlog.md`, the gate entry). The dev's tip run at 9f06b84e read 1176 s at load 24.
**Reading (Plan 0086 close review, 2026-11-19, the plan's tip f8cbcb2d (main 901a9e26 merged), dev reference on lavapipe, exclusive perf lock, 16G cap, the gate's binaries built before the lock, `--status-level pass`, one other lane's worktree idle, load 1.40 at the lock and 2.43 at the end, quiet):** 1255 tests, all passed, 192 skipped: nextest **1792.6 s, over the 19 min budget** by 653 s; 29 min 53 s wall; 36.1 min serial, 61 tests over the 10 s line (14.3 min of it), every one of them a test main already had (the plan's four over the line are soak marks since Phase 24i). The dev's quiet readings on the same branch: 2096.4 s at 47cc3feb before the column map's flush was fixed (c682fa9d: `a_source_switch_shows_the_loading_frames_before_the_new_world` 200.2 s back to 16.9 here) and 1883.9 s at 23a89c7b. The rest of the growth over main's 1132 s is the light pass's pipeline compile on lavapipe, +2.2 to 2.6 s on every test that builds a frame (the readings log, "The gate's slowdown"; the penumbra spike's branch +1.25 s of the light stage's +2.85): **accepted by the owner 2026-11-19 as a disclosed reading**, Plan 0094 moves the default-off arms out of the default pipeline and gives the GPU tests a pipeline cache. `cargo deny check` reads advisories FAILED on main's wasmtime 49.0.5 pin (`docs/backlog.md`), as at Plan 0083's close.
**Reading (Plan 0094, 2026-11-20, dev reference on lavapipe, exclusive perf lock, the gate's binaries built before the lock):** the dev's quiet tip gate at `fbe9af7c` (load 1.82 at the lock, 2.02 at the end, quiet): 1281 run, 1277 passed (four frame inventories missing the exposure's +115 216 B, fixed and re-read by name), 210 skipped, **1711.4 s, over the 19 min budget** by 571 s; the close review's gate at `0d956f17` (main `982a953a` merged; load about 3 at the lock and 1.70 at the end, two other lanes open, loaded: indicative): 1280 tests, all passed, 211 skipped, **1588.2 s**, 32.5 min serial, 38 tests over the 10 s line, none of them this plan's. The light pass's default-off arms left the default pipeline (its stage 5.1 to 3.7 s on lavapipe debug); the plan's gate tests sum to 25.4 s. **The wall over the line is accepted by the owner as a reading (2026-11-20)**; cutting it is a later test-cost chore.
**Reading (Plan 0097 close review, 2026-11-22, the plan's tip `339e4f18` (main `ed2fb525` merged), dev reference on lavapipe, exclusive perf lock, 6G cap, 2 test threads, the gate's binaries built before the lock):** 1316 run, 1316 passed, 226 skipped, **1498.0 s, over the 19 min line** by 358 s; load 3.15 at the lock and 1.13 at the end with three lanes active, so **loaded, indicative**; 21 tests over the 10 s line, none of them this plan's (its gate tests are CPU tests under 0.1 s and one `gpu_exposure` test at 4.3 s, added by the fix pass and read apart). **The owner's acceptance of this wall is owed** (not assumed); the owner agreed on 2026-11-22 to the chore that reads the lavapipe group at two threads ([the backlog review](../reviews/2026-11-22-backlog-review.md), answer 3).
**Reading (Plan 0096 close review, 2026-11-23, the plan's tip `466460bd` (main `3e268ad0` merged), dev reference on lavapipe, exclusive perf lock, 16G cap, 12 build jobs, the gate's binaries built before the lock):** 1348 run, 1348 passed, 230 skipped, **1470.4 s, over the 19 min line** by 330 s; load 17.66 at the lock (the gate's own build just before) and 1.21 at the end, two lanes active, so **loaded, indicative**; 29.6 min serial, 27 tests over the 10 s line (6.0 min of it; `docs/backlog.md`, the gate entry). The first review's run at `05d0e6fe`: 1344 of 1344, 1463.3 s; the dev's tip run at `501bcd95`: 1437.1 s with one failure, fixed before the reviews. **The owner's acceptance of this wall is owed** (not assumed).
**Reading (Plan 0098 close review, 2026-11-24, the plan's tip `1f08691b`, whose tree for the tests is the merge `c5af509a` (main `f08ccff1` merged), dev reference on lavapipe, exclusive perf lock, the lane's run, verified by the review and not repeated (the owner's rule: one gate a plan, on the tree that holds main)):** 1361 run, 1361 passed, 242 skipped, **2153.4 s, over the 19 min line** by 1013 s; load 21.6 at the lock (the gate's own build just before), so **loaded, indicative**; 42.4 min serial, 74 tests over the 10 s line (17.4 min of it). The lane's four earlier runs on this branch read 2011 to 2177 s (2011.1 s at `89222195` at a load of 2.2). **Not attributed to the plan:** against Plan 0096's lane gate of 2026-11-23 (`p9-gate3.log` in its archived `live/`, 1344 tests, 1437 s) the CPU tests this plan does not touch read 1.25 to 1.4 times longer in every one of the branch's logs (`determinism::castle_vector` 16.7 s there, 20.4 to 23.4 s here; `showcase_vector` 11.8 against 15.5 to 16.2), the same ratio as the GPU binaries (`gpu_walk`'s eight tests 41.9 s against 59.5 to 63.3; `gpu_sun` 147.6 against 204 to 219 with one test more), so the box's state between the two days explains the reading as well as the plan's shaders do; no baseline of main was read on the same day. The plan's own gate tests: `gpu_queue::a_dig_jumps_every_open_job_and_withdraws_its_stale_one` 9.4 s, `gpu_sun::the_defaults_near_key_shadow_is_the_column_horizon` 5.8 s, the CPU tests under 0.1 s; its image tests are soak marks. The backlog's gate entry takes the attribution (a quiet run of main and of this tip back to back).
**Reading (Plan 0087 close review, 2026-11-24, the plan's tip `27cb1c65` (main `db1f4471` merged; the commit after it is docs only), dev reference on lavapipe, exclusive perf lock, 16G cap, 12 build jobs, the gate's binaries built before the lock, the lane's run, verified by the review and not repeated):** 1363 run, 1363 passed, 242 skipped, **849.9 s, under the 19 min line**; load 1.89 at the lock and 3.07 at the end, quiet. **The first gate reading at the dev box's full CPU clock** since the cap of 2026-11-23 lifted, so it is the re-read the 1133.2 s below was owed, not a like comparison of the rename (which moves no test: main's 1361 plus two new CPU tests). 33.0 min serial, 31 tests over the 10 s line (6.5 min of it; the longest `run::structure_tests::the_spider_builds_on_every_source_castle` 18.1 s), none of them the plan's.
**Reading (Plan 0102 Phase 4, 2026-11-24, the base `be97152a` and the tip `860c0ae6`, back to back in one hold of the exclusive perf lock, dev reference on lavapipe, 6G cap, 4 build jobs, 2 test threads (three lanes open), each run's binaries built before the lock):** base 1363 run, 1363 passed, 242 skipped, **894.3 s** (load 1.51 at the start, 3.12 at the end: loaded); tip 1358 run, 1358 passed, 233 skipped, **868.3 s** (load 3.12 to 2.97: loaded). The removal of the engine's own upscaler saves **26.0 s** of wall, under the plan's 30 s expectation; serial time 29.8 to 28.9 min. Per binary, base to tip: `gpu_upscale` 8 tests 43.6 s to none; `gpu_golden` 16 tests 128.6 s to 15, 116.3 s; `gpu_fsr2` 9 tests 81.7 s to 9, 77.5 s; `svet-render::gpu_frame` 6 tests 24.1 s to 12, 46.9 s (the four inventory tests and the scale-1.5 sizes test moved in). A new frame builds 13 compute pipelines (15 at the base); the two removed pipelines' creation read, cold, at the base (Plan 0102 Phase 1, `pipeline_times`, exclusive perf lock, loaded): `upscale` 28.1 ms and `sharpen` 1.8 ms on lavapipe (of 6602.5 ms for the frame's set), 124.0 and 11.1 ms on the RTX 3080 Laptop (of 40 913 ms cold, 5.8 and 1.5 ms warm), which is what a first frame no longer pays. The fix pass and the close ran no gate again (no gate test's code changed after `860c0ae6`); a quiet re-read of the saving is in the backlog. Logs `live/p4-gate-*.log` in the lane, [Plan 0102's readings log](../plans/done/logs/0102.md), Phase 4.
**Reading (the gate-time chore, 2026-11-24, branch `chore-gate-time` from main `193cae15`, dev reference on lavapipe, exclusive perf lock, 16G cap, the gate's binaries built before the lock, each run started at a load under 2; the CPU capped at its 3.3 GHz base clock since the AC drop of 2026-11-23, so about 1.42 times slower than full clock):** before, `193cae15` with the lavapipe group at one thread: **2145.0 s**, 1361 of 1361 passed, load 1.83 at the start and 3.05 at the end; the wall is the group's serial sum (334 GPU tests, 2141.2 s), most of a GPU test being single-threaded pipeline compilation. After, `909a2552` with the group at two threads (the owner's go of 2026-11-22) and eight tests' independent arms overlapped on threads (no assertion changed): **1133.2 s, under the 19 min line**, 1361 of 1361 passed, load 1.98 at the start and 4.14 at the end. No test changed tier. The 2153 s of Plan 0098's close is the clock cap, not the plan (the shared tests' ratios against Plan 0096's run of 2026-11-23 match the cap). The attribution, the thread sweep (three threads: 889.7 s), the shortened tests, the ten tests still over the line and the sole mark: [`docs/nfr/07-startup-and-build.md`](#the-test-gates-wall-time-the-gate-time-chore-2026-11-24).
**Reading (Plan 0100 Phase 9, 2026-11-25, the lane's tip `c5316ca7`, dev reference on lavapipe, exclusive perf lock, 16G cap, the gate's binaries built before the lock, two lanes open; the dev's run, not repeated at the close by the owner's rule):** 1385 tests, all passed, 239 skipped, **1419.6 s at load 29.9 at the lock and 7.3 at the end: loaded, indicative, over the 19 min line and not a reading against it.** Thirteen slow; the tests over 10 s are none of the plan's (the largest 10.0 to 10.3 s). The plan adds four tests to the gate, one on the GPU (`gpu_sun`'s `the_approach_penumbra_under_the_column_scores_the_cover_ray_alone`, 8.8 s in that run). A quiet re-read is owed (`docs/backlog.md`, "Plan 0100's leftovers").
**Reading (Plan 0099 Phase 6c, 2026-11-26, the merged tree `fed59ead` (main `c87bf7a6` in it; only documents changed after it), dev reference on lavapipe, 16G cap, the binaries archived before the locks, two lanes open; the dev's run in four parts, not repeated at the close by the owner's rule):** 1417 tests, all passed: the CPU part outside the lock 1081 (nextest 23.1 s) and three holds of the exclusive perf lock for the `gpu_*` binaries, 108, 100 and 128 tests (264.9, 303.7 and 408.3 s), **the nextest walls summed 1000.0 s, under the 19 min line; 1232 s with the CPU part's build and the three extractions. Loaded at every hold (2.1 to 15.9), and a sum of parts is not the one-run wall the line names: indicative.** `node scripts/test-times.mjs` names 49 tests over the 10 s line across the three holds at that load (10, 16 and 23), none of them a test the plan added. The plan's two soak-marked tests ran once by name (13.0 and 47.9 s).
**Reading (Plan 0104 Phase 6c, 2026-11-26, the merged tree `7cd1f816` (main `1bfa3e5b`, v0.76.0, in it; only documents changed after it), dev reference on lavapipe, 16G cap, 8 build jobs, the binaries archived before the locks, two lanes open with another lane building; the dev's run in four parts, not repeated at the close by the owner's rule):** 1439 tests, all passed: the CPU part outside the lock 1103 (nextest 30.4 s) and three holds of the exclusive perf lock for the `gpu_*` binaries, 108, 100 and 128 tests (457.1, 289.3 and 396.4 s), **the nextest walls summed 1173.2 s, 1314 s with the three extractions: over the 19 min line by 33 s and 174 s, loaded at every hold (10.2 to 11.7 in the first, then 10.8 falling to 2.8), so indicative and not a reading against the line; the line does not move.** Plan 0099's same three holds read 264.9, 303.7 and 408.3 s on the tree before this plan's: the difference is the first hold (`gpu_shutdown`'s two process tests at 107.7 and 93.8 s beside another lane's build), and this plan adds no test to the gate's GPU part. The tests over the 10 s line in these logs are none of the plan's. The plan's sole test (`every_settings_row_changes_the_image_or_is_listed_inert`) 15.9 s; its two soak tests by name, `gpu_wobble`'s forest test 391.0 s against its 600 s bar and the other 91.7 s, loaded (`docs/nfr/07-startup-and-build.md` holds their quiet pins). A quiet re-read of the gate tier stays owed (`docs/backlog.md`, "Plan 0100's leftovers").
**Reading (Plan 0106 close review, 2026-11-26, the lane's tip with main `830fc08c` (v0.78.0) merged, `40fbb9fa`; only documents changed after it; dev reference on lavapipe, exclusive perf lock, 6G cap, 2 test threads, the binaries built before the lock, other lanes working):** 1452 tests, all passed, 246 skipped, one run: nextest **958.9 s, under the 19 min line; load 6.60 at the lock and 3.91 at the end, so loaded and indicative.** Serial time 31.9 min; 35 tests over 10 s in this loaded two-at-a-time run (7.4 min). The plan's own: `a_source_switch_shows_the_loading_frames_before_the_new_world` 35.9 s (it read 17 to 18 s until the Plan 0099 merge: the switched pre-roll's 30-step recheck, Plan 0106 Rulings 3 to 5; it stays in the gate unmarked until Plan 0109 Phase 6 reads it on that plan's tree) and `a_sliced_pre_roll_bakes_what_an_unsliced_one_bakes` 14.8 s (14.0 and 14.1 s in `docs/nfr/07-startup-and-build.md`; now run with `--pre-roll-stepped` in both arms). The plan removes sleeps and adds blocking waits.
**Reading (Plan 0093 close review, 2026-11-27, the lane's tip `35772be5` with main `cbedce57` (v0.79.0) merged; only documents and the version changed after it; dev reference on lavapipe, exclusive perf lock with no wait, 6G cap, the binaries built before the lock, other lanes working):** 1464 tests, all passed, 247 skipped, one run: nextest **1038.7 s, under the 19 min line; load 30.67 at the lock (78 in its first two minutes) and 5.21 at the end, so loaded and indicative.** The dev's run of the same tree read 1127.2 s at a load of 5.8 to 8.1. 64 tests over 10 s in this loaded run, most of them within half a second of the line. The plan's own: `the_example_draws_a_frame_of_more_than_one_colour` 8.1 s, `still_at_writes_a_png_of_the_listed_frame` 8.8 s; its `settled_start_waits_for_full_residency_and_an_idle_queue` (148 s) is soak-marked.
**Reading (Plan 0105 close review, 2026-11-27, the lane's tip `89f04227` with main `5b2e4d5c` (v0.79.1) merged; only documents and the version changed after it; dev reference on lavapipe, exclusive perf lock after a 4-minute wait for another lane's, 6G cap, 4 build jobs, the binaries built inside the hold, other lanes building):** 1476 tests, all passed, 252 skipped, one run: nextest **1090.8 s, under the 19 min line; load 11.0 at the lock, about 20 at its highest and 8.5 at the end, so loaded and indicative.** The dev's run before main was merged (`a565ea0a`, 1464 tests) read 1051.6 s at a load of 6.3 to 5.2. 70 tests over 10 s in this loaded run. The plan's own gate tests: the queue's CPU tests of a whole dig 0.15 to 0.32 s, `the_dig_line_counts_the_chunks_with_no_block_a_dig_reached` 3.9 s; its `a_dig_at_depth_holds_no_light_over_its_landing` (10.5 s loaded) is soak-marked.
**Reading (Plan 0109 close review, 2026-11-27, the stack's tip `c879115c` (Plans 0109 and 0108 on one branch) with main `cc55ea22` (v0.80.0) merged; only documents and the version changed after it; dev reference on lavapipe, exclusive perf lock with no wait, 16G cap, 12 build jobs, the binaries built before the lock, other lanes building):** 1491 tests, all passed, 252 skipped, one run for both plans: nextest **1310.7 s, over the 19 min line by 171 s; load 25.9 at the lock (the run's own build had just ended), 18.0 midway and 7.9 at the end, so loaded and indicative, not a reading against the line.** Serial time 49.7 min; 97 tests over 10 s in this loaded run (70 in the Plan 0105 run an hour before), one over 30 s (`the_belt_and_the_chooser_over_the_carved_view`, 31.6 s). Plan 0109's own: its eight CPU tests of the queue 0.02 to 0.16 s, `a_source_switch_shows_the_loading_frames_before_the_new_world` 16.6 s (12.8 s alone, `docs/nfr/07-startup-and-build.md`; 35.9 s before the plan), `an_opening_without_a_mirror_event_rebuilds_nothing` 5.5 s, the three `gpu_shutdown` children 0.2 to 3.0 s on the default adapter.
**Reading (Plan 0107 close review, 2026-11-27, the lane's tip `c3f71262` (main `81f38aa5`, v0.82.0, in it; only documents and the version changed after it), dev reference on lavapipe, exclusive perf lock, 16G cap, 12 build jobs, the guests and the gate's binaries built before the lock, the only lane building):** 1506 run, 1506 passed, 252 skipped, **923.5 s, under the 19 min line**; load1 3.41 at ask and at hold, 3.64 at the end: quiet. The dev's tip run on `3608a1b7` read 911 s (1505 of 1506, the HUD golden since re-blessed).
**Reading (Plan 0111 close review, 2026-11-28, the lane's tip `26069b0b` (main `774d5e85` merged), dev reference on lavapipe, exclusive perf lock, 16G cap, 12 build jobs, the guests built before the lock, the only lane):** 1519 run, 1519 passed, 252 skipped, **970.8 s, under the 19 min line**; load1 1.42 at the start and 2.16 at the end. One test was over the line because of the plan: `a_source_switch_shows_the_loading_frames_before_the_new_world` read 107.3 s (main: 12.3 s alone). The 6 ms `--sync-ms` default held the pre-roll's near stage, which was the review's one major. After the fix (`b449c4ff`: the pre-roll syncs with no budget, and the run's budget is set where it ends), the fix pass's gate, `test-changed.mjs --profile gate --since 26069b0b` (flythrough and svet-tester, load1 4.42 at the start, loaded), read 647 passed, 216 skipped, 740.9 s, and the switched test 12.4 s. The test stays in the gate unmarked, as at Plans 0106 and 0109. Of that run's 49 tests over 10 s, none is the plan's.
**Reading (Plan 0089 close review, 2026-11-30, the lane's tip `83066e10` (main `11e4ee5a` merged; only documents and the version changed after it), dev reference on lavapipe, exclusive perf lock with no wait, 16G cap, 12 build jobs, the guests and the gate's binaries built before the lock, the only lane, but another session's cargo build ran beside the second half of the hold):** 1585 run, 1585 passed, 257 skipped, **1447.9 s, over the 19 min line by 308 s; load1 about 50 at the lock (the gate's own build just before), 17 to 25 in its second half and 6.1 at the end: loaded, indicative**, not attributed to the plan: its gate tests are CPU tests beside the lavapipe group (the longest `svet-dst::batch::the_batch_combined_hash_is_pinned` 10.3 s, the net seeds 3.0 to 3.2 s, the rest under 5 s) and four `gpu_mirror_schedule` tests of 1.1 to 2.1 s in the group. 113 tests over the 10 s line in this loaded run; the plan's two are CPU tests and stay in the gate by the owner's rule (`the_batch_combined_hash_is_pinned` 10.3 s, which reruns the eight seeds; `flythrough::replay::a_save_leaves_no_tmp_and_a_cut_save_keeps_its_whole_entries` 10.8 s, which runs the dig session first). A quiet re-read is owed before the wall is judged.

**Reading (Plan 0091 close review, 2026-12-01, the lane's tip `02bd1e7b` (main `4df374a3` merged), dev reference on lavapipe, exclusive perf lock after a 12-minute wait on Plan 0112's close gate, 16G cap, the gate's binaries built before the lock, a 4-job build of the `profiler` feature's tests beside its first minutes):** 1651 run, 1651 passed (1 slow), 259 skipped, **1131.4 s, under the 19 min line by 9 s; load1 16.1 at the lock, 4.5 at the end: loaded, indicative.** 71 tests over the 10 s line in this loaded run, none of them the plan's: its gate tests are CPU tests under 0.1 s and `gpu_hud_golden::the_profiler_page_frozen_on_a_spike` at 5.6 s. The feature's own tests (`tests/profiler.rs`) run in a second `-p flythrough --features profiler` gate pass (the plan's log).
**Reading (Plan 0126 close review, 2026-12-03, the merge of main into plan-0126 at `cf06bffd`, dev reference on lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, exclusive perf lock after a 21-minute wait on Plan 0128's lane, 24G cap, the gate's binaries built inside the hold, `--status-level pass`):** 1830 run, 1830 passed (3 slow), 301 skipped, **1083.0 s, under the 19 min line by 57 s; load1 5 to 10 around the hold (Plan 0128's lane beside it): loaded, indicative.** 49.9 min serial; 71 tests over the 10 s line (18.7 min of it), none the plan's: its gate tests are CPU tests under 2 s (`corner_early_out_matches_per_voxel_evaluation` 1.7 s); `dark_cave_golden_is_lit_by_its_ore_alone`, re-blessed by the plan, 14.6 s (14.4 s before it).
**Reading (Plan 0125 close review, 2026-12-03, the merge of main `e852596f` into plan-0125 at `972e1664`, dev reference on lavapipe, exclusive perf lock, 16G cap, guests and the gate's binaries built before the lock (184 s), `--status-level pass`, one lane):** 1819 run, 1819 passed (3 slow), 294 skipped, **1063.9 s, under the 19 min line by 76 s; load1 1.10 before the build, 2.75 at the end (the lock was taken straight after the build, so not a quiet reading).** 44.7 min serial; 59 tests over the 10 s line (14.7 min of it), none the plan's: its GPU test `a_frame_reads_the_voxel_size_from_the_mirror_it_encodes` 5.7 s, its CPU tests under 0.03 s.

**Reading (Plan 0121 close review, 2026-12-03, the lane's tip `886ccb53` (main `397d46cc` merged; Plans 0113, 0114 Phases 1 to 4 and 0115 Phases 1 and 2 in it; only documents and the version changed after it), dev reference on lavapipe, exclusive perf lock with no wait, 16G cap, 12 build jobs, the guests and the gate's binaries built inside the hold, the cores capped at 3.30 of 4.68 GHz since 2026-12-02 (the backlog's "The slow regime's CPU half")):** 1737 run, 1737 passed (2 slow), 276 skipped, **1210.7 s, over the 19 min line by 71 s; load1 4.0 at the lock, 3.1 at the end: quiet by load but clock-capped (Plan 0121's `plain` arms read 1.36 to 1.40x their uncapped figures), so indicative and not a reading against the line.** 79 tests over the 10 s line. The plan's and its lineage's gate tests are CPU tests: `the_vines_are_the_same_in_any_chunk_order` 17.3 s (5.8 s alone; stays by the owner's rule), `the_overgrowth_is_the_same_in_any_order` 5.9 s, `every_vine_hangs_from_a_lip` 3.8 s, `the_carve_test_changes_no_chunk` 3.3 s, `outdoor_vector` 3.1 s, the rest under 2 s.

**Reading (Plan 0122 re-close review, 2026-12-03, the lane's tip `fa24f407` (main `5e10b165`, v0.90.0, merged at `5c321b89`; Plan 0116 Phases 1 to 6 in it; only documents and the version changed after it), dev reference on lavapipe, exclusive perf lock with no wait, 16G cap, 12 build jobs and 12 test threads, the guests and the gate's binaries built before the lock, the cores capped at 3.30 of 4.68 GHz (the backlog's "The slow regime's CPU half")):** 1801 run, 1801 passed, 294 skipped, **1216.6 s, over the 19 min line by 77 s; load1 1.5 at the lock, 2.2 at the end, 18.5 at one sample mid-run: clock-capped, so indicative and not a reading against the line.** 83 tests over the 10 s line. The plan's and its lineage's gate tests over it are CPU tests in `flythrough::planted`, which stay by the owner's rule: `a_giant_is_one_piece` 28.5 s, `giants_never_float_on_the_hills` 25.7 s, `the_kinds_read_apart` 25.3 s, `the_biomes_are_the_same_in_any_order` 25.1 s, `the_sizes_are_the_same_in_any_order` 24.1 s (the backlog's "Plan 0122's leftovers"). `gpu_loading::a_source_switch_shows_the_loading_frames_before_the_new_world` 16.2 s, passed.

**Reading (Plan 0071 close review, 2026-12-03, the lane's tip `259a144f` (main `040a52c2`, v0.91.0, merged; only documents and the version changed after it), dev reference on lavapipe, exclusive perf lock with no wait, 16G cap, 12 build jobs and 12 test threads, the guests and the gate's binaries built before the lock, the cores **uncapped** at 4.68 GHz and on mains power for the whole run (`asusd` switched to battery and the 3.30 GHz cap at 09:36, after it)):** 1818 run, 1818 passed (2 slow), 294 skipped, **1027.6 s, under the 19 min line by 112 s; load1 1.1 at the lock, 3.0 at the end: quiet by load, uncapped, the first uncapped gate reading since the cap of 2026-12-02.** 64 tests over the 10 s line (83 in the capped run above). The plan's gate tests over it: `flythrough scene::tests::budget_matches_the_apps_arithmetic` 11.6 s (CPU, stays by the owner's rule; the backlog's "Plan 0071's leftovers"); `gpu_one_frame` and `world_rig_is_deterministic` under it. No start-commit reading at the same clock exists (the one above is capped), so the plan's 10 s growth line is not judged. `gpu_shutdown`'s two spawn tests read 41.3 s and 35.1 s (`slow`, passed; known since Plan 0106).

**Reading (Plan 0128 Phase 6, 2026-12-04, the merge of main `abf015ff` (v0.94.0) into plan-0128 at `89c957d7`, dev reference on lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, exclusive perf lock after Plan 0124's batch, 16G cap, 12 build jobs, guests and the gate's binaries built before the lock, `quiet_wait` passed, `--status-level pass`):** 1835 run, 1835 passed (2 slow), 306 skipped, **1076.1 s, under the 19 min line by 64 s, over Plan 0087's 849.9 s by 226 s; quiet at the start (load1 1.91, Tctl 49 C, GPU P0), load1 2.91 and 80 C at the end, but Plan 0124's lane built and ran its quick tier beside it from about 03:08 to 03:12, so the reading is loaded in that window.** The tests in it (`gpu_indirect`'s and `gpu_golden`'s) read 2 to 6 times their quiet alone times (4.6 to 9.8 s); with those two binaries at Phase 2's figures the wall is about 985 s, an estimate. The wall is the lavapipe group's serial sum over its two threads (1064 s of 2129); no GPU test reads over 10 s alone, so the difference to 849.9 s is the group's size, not one test (`docs/plans/logs/0128.md`, Phase 6, names the binaries). Phase 2's quiet gate on `7ca07ad6` read 1820 run, 1030.6 s, load1 1.94. 45.8 min serial; 56 tests over 10 s in the tier (13.6 min), 11 of them CPU tests, which stay.

**Reading (Plan 0128 close review, 2026-12-04, the lane's tip `0ae0a4df` (main `abf015ff`, v0.94.0, merged at `89c957d7`; only documents and the version changed after it), dev reference on lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, exclusive perf lock with no wait, 16G cap, guests and the gate's binaries built before the lock, `quiet_wait` passed, `--status-level pass`, every other lane's build held off by the orchestrator):** 1835 run, 1835 passed, 306 skipped, **958.6 s (nextest's summary), under the 19 min line by 181 s, over Plan 0087's 849.9 s by 109 s with 472 more tests; quiet: `quiet before: load 0.23 1.55 4.39 cpu 60C mhz 3997 gpu 39,1245MHz,P0 at 03:28:02`, `quiet after: load 2.73 3.45 4.34 cpu 81C mhz 3848 gpu 49,210MHz,P8 at 03:44:01`.** The plan's undisturbed wall: 117.5 s under Phase 6's disturbed 1076.1 s and 26 s under its 985 s estimate. 41.9 min serial; 39 tests over 10 s in the tier (8.4 min): the CPU vectors and castle builds Phase 3 left (`determinism::castle_vector` 23.8, `biomes_vector` 23.6, `castle::the_castle_loads_through_the_scene` 22.0, `path::the_castle_path_flies_in_air` 18.2, two `structure_tests`), which stay by the SOAK rule, and GPU tests that read under 10 s alone (`docs/plans/logs/0128.md`, Phases 2 and 6), over it here by the tier's contention (`gpu_bake`'s `a_baked_view_is_final_on_its_first_frame` 22.6 and `a_dug_emitter_leaves_the_near_ring_at_once` 21.7 ran beside the CPU group; 5.0 and 4.1 s alone).

**Reading (Plan 0114 close review, 2026-12-08, the lane's tip `75e7d69d` (main `e219cbe1` in its history; only documents changed after it), dev reference on lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, exclusive perf lock, 4 jobs and a 6G cap (five lanes open), guests and the gate's binaries built before the lock, `--status-level pass`, 1-minute load 8.4 at the start and 3.6 at the end; not quiet-gated, so indicative):** 1939 run, 1939 passed, 314 skipped, **1259.9 s**, over the 19 min line by 120 s at a 4-job cap. 48 tests over the 10 s line, none this plan's: its slowest gate tests are CPU, `the_ruins_path_flies_in_air` 3.9 s and `the_demo_vector_holds` 2.8 s. The sole run (`test-changed --profile gate --sole --since main`, shared perf lock): 6 passed, `ruins_lake_golden` 72.0 s beside the other five.

**Reading (Plan 0133 close review, 2026-12-13, the lane's tip `34090493` (main `2a9c6c4c` merged; only documents and `scripts/budgets.json` changed after it), dev reference on lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, shared perf lock after an 18-minute wait on other lanes' exclusive holds, another lane's shared hold beside it, 4 jobs and a 6G cap (three lanes open), guests and the gate's binaries built before the lock, `--status-level pass`, 1-minute load 4.6 when queued and 2.4 at the end, `scaling_max_freq` 4683471 after the run; not quiet-gated, so indicative):** 2042 run, 2042 passed, 322 skipped, **1190.8 s**, over the 19 min line by 51 s at a 4-job cap. 38 tests over the 10 s line under the shared hold, none rerun alone; of the tests this plan re-rigged, `a_tunnel_wall_takes_no_medium` reads 12.3 s at its unchanged frame count beside `gpu_aerial`'s other two over the line. The sole run (`test-changed --profile gate --sole --since main`, shared perf lock): 6 passed, 78.3 s.
**Reading (Plan 0136 close review, 2026-12-13, the lane's tip `3be38be6` (main `318886a6` merged; only documents and `scripts/budgets.json` changed after it), dev reference on lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, shared perf lock, 4 jobs and a 6G cap, `--no-fail-fast`, `--status-level pass`, 1-minute load 6.74 at the start and 6.53 at the end, `scaling_max_freq` 3301000 at both stamps (the stale 3.30 GHz cap, about 1.42 times slower than full clock); loaded and capped, so indicative):** 2046 run, 2046 passed, 323 skipped, **2078.2 s**, over the 19 min line by 938 s and not a reading against it. 69.3 min serial; 185 tests over the 10 s line (47.1 min of it), none rerun alone. The plan's own over the line are `gpu_far_field`'s `filter` tests: `the_composite_takes_its_own_texels_light` 37.7 s (the plan's "about 15 s"), `a_stored_pixel_is_no_tap` 31.3, `stored_light_passes_around_the_filter` 30.7 and `the_lamps_light_is_still_filtered` 24.2 s; a quiet, uncapped read of the four decides their soak marks (`docs/backlog.md`, "Plan 0136's leftovers"). The sole run (`test-changed --profile gate --sole --since main`, shared perf lock, load 15.2 at its end): 6 passed, 105.4 s (`a_source_switch_shows_the_loading_frames_before_the_new_world` 67.5 s, the settings rows walk 41.7 s). Logs `live/p0136-close-gate.log` and `live/p0136-close-sole.log` in the lane.
**Reading (Plan 0142 close review, 2026-12-15, the lane's tip with main `9dff617c` merged (`02cccbdb`), dev reference on lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, shared perf lock with no other lane open, 12 jobs and a 16G cap, guests and the gate's binaries built before the lock, `--no-fail-fast`, `--status-level pass`, 1-minute load 1.33 at the start and 2.79 at the end):** 2076 run, 2076 passed, 313 skipped, **1344.4 s**, over the 19 min line by 204 s under a shared hold, so not a reading against it; 58.1 min serial, 88 tests over the 10 s line (21.0 min of it), none rerun alone. The plan adds no gate test (Rust tests net -858 lines); its CPU claims `far_copies_match_the_downsample` 27.1 s and `classic_far_copies_match_the_downsample` 18.5 s stay in the gate. **The area soak** (the speed review's answer 2: the soak and sole marks of `gpu_fsr2`, `gpu_dynamic_lights`, `gpu_sun`, `gpu_settings`, `gpu_settings_rows`, `gpu_outdoor`, `gpu_golden` and `far_field_source`, one shared hold a part): 49 run, 40 passed, 9 failed; `fsr2_at_scale_1_keeps_stripe_edges_sharp_at_arms_length` passed in 1036.3 s. Every failure is main's too (`docs/backlog.md`, "Soak tests red on main"). Logs `live/close-gate.log` and `live/close-soak-*.log` in the lane.

## CI's walls, the tiers' first readings and the control renders (Plans 0043 to 0072)

**Reading (CI after Plan 0072, 2026-11-13, GitHub-hosted runners):** run 43377881019 on 9c256bb (cold cache, the profile change): Linux 26 min 29 s, Windows 33 min 9 s; gate on Linux 844 passed, 78 skipped, 437.6 s. Run 43395622401 on 393ed45 (warm): **Linux 15 min 6 s, Windows 18 min 47 s**, over Plan 0072's under-10 and under-15 min proposals. **Accepted by the owner 2026-11-13 ("record this time as accepted, let it be")**: these walls are the CI line; no further cut is owed.
**Reading (CI run 41332396750 on 929d1b3, 2026-11-01, the Linux arm, lavapipe, 745 tests,
the `ci` profile before the re-cut):** 5386 s wall for the test step, 354 min of serial
test time; 41 tests over 60 s take 320 of those minutes, 603 tests under 5 s take 4. The
five longest: `fsr2_at_scale_1_keeps_stripe_edges_sharp_at_arms_length` 2947 s,
`a_hole_in_the_wall_lights_the_dark_box_and_filling_it_darkens_it_again` 2173 s,
`the_vein_wall_patches_are_counted` 1538 s,
`a_reveal_behind_a_plug_follows_within_seventy_three_frames` 1374 s,
`the_vein_wall_holds_still_with_the_lamp_off` 1337 s. Those 41 are the first soak list. The
dev-reference reading of the re-cut tiers is owed by the first lane that runs them: the GPU
was held by Plan 0054's close review when the cut was made.
**Reading (Plan 0043 close review, 5877b8a, 599 tests, dev reference, Ryzen 9 5900HS and RTX
3080 Laptop GPU on lavapipe, built tree, `--test-threads 2`, other lanes running, so all
loaded):** quick 470 tests in 45.4 s, no lock, 1-minute load 6.40 to 8.80; gpu 124 tests in
201.5 s, exclusive perf lock, load 9.51 to 2.53; full 599 tests in 327.1 s, exclusive perf
lock, load 7.90 to 3.71. The dev lane read 44.8, 205.2 and 362.7 s at 8059d41, also loaded.
Before the tiers every phase gate was a full run under the lock, 4 to 7 minutes in the
lanes' logs at 87e4b67. The CI Linux job time against run 39808788735's 981 s was owed by the
first CI run after the merge into main (the Phase 3 amendment); the reading is run
41332396750's, above.
**Reading (Plan 0052 close review, 200607c with main 7ef72e6 merged, 745 tests, dev
reference on lavapipe, `CARGO_BUILD_JOBS=4`, `--test-threads 2`, exclusive perf lock, a 6 GiB
memory cap, built tree):** full 745 run, 744 passed, 1 failed (main's
`showcase_hall_golden_is_lit_by_its_four_ores`, owed to Plan 0050 Phase 6), 12 skipped,
**6040.6 s**, 1-minute load 3.94 at the start and 6.84 at the end with another project's
processes running (loaded). Plan 0040's close read 690 tests in 1440 s at load 3.5; the slow
list (Plan 0047's long emissive runs and the 1600-frame indirect golden among them) is most of
the difference, but the run printed no per-test times, so the split is not read.
**The two control renders (Plan 0052 Phase 6).** The indirect golden's control pass renders
64 frames (was 1600) and the showcase golden's dark pass 8 (was 64). Quiet readings, each test
alone, lavapipe, exclusive perf lock, load at each start 1.48 to 12.18 (lavapipe's own threads
from the run before): `indirect_golden_shows_the_vein_s_bounce_light` 151.57 s at the base,
115.70 s at the tip (-24 %); `showcase_hall_golden_is_lit_by_its_four_ores` 17.90 s and
14.56 s (-19 %). The showcase golden left the slow list. Re-read at the close review alone at
load 6.15 to 14.11 (loaded): indirect 149.0 s, showcase 16.5 s.

## Time to the first frame and the in-view wait after it, by the pre-roll's default (Plan 0108 Phase 4, 2026-11-27)

The defaults since Plan 0108 Phase 4 (the owner's pick at that plan's Phase 2): in a window the
light pre-roll ends at the near chunks (`--pre-roll near`) over a streamed source (`cave`,
`outdoor`) and runs in full (`full`, the near chunks and then the coarse pass in its 5 s box)
over a bounded one (`level`, `showcase`); `--headless` keeps `full`. `--pipeline-threads`
defaults to 4 on 16 or more logical CPUs, else 2 (the cold figures below).

**Warm, headless** (release, pipelines warm, `--bake-thread on`, the tree of Plan 0108 Phase 4's
commit `85f36761`, read before it was committed on `e6bba08b`, one start an arm, `--pre-roll` given so the headless run takes
the window's arm; dev host, Ryzen 9 5900HS, 16 logical CPUs; exclusive perf lock, 1-minute load
3.0 to 9.2: **loaded**, indicative). RTX: `--adapter RTX` (Floor, 1280 x 720), 4000 frames.
RENOIR (Radeon iGPU, RADV): `--adapter RENOIR --profile portable --render 1280x720`, 1000
frames. "In view lit" is the first `bake queue:` line (once a second) whose `bake queue view:`
line reads no in-view chunk without a block, minus `first frame after`; it read the same as
"in view final" (no blank and no coarse block in view) in every run that landed.

| adapter | scene | arm | first frame after ms | pre-roll steps, ms of steps | in view lit after the first frame | from the start |
|---|---|---|---|---|---|---|
| RTX 3080 Laptop | forest (`--source outdoor --spawn forest`) | `full` | 6336 | 277, 5678 | 4.9 s | 11.2 s |
| RTX 3080 Laptop | forest | `near` (the window's default) | 1246 | 61, 695 | 6.6 s | 7.8 s |
| RTX 3080 Laptop | cave (`--source cave`) | `full` | 8749 | 305, 8260 | 10.3 s | 19.0 s |
| RTX 3080 Laptop | cave | `near` (the window's default) | 4479 | 205, 3980 | 14.5 s | 19.0 s |
| RENOIR | forest | `full` | 6566 | 178, 5918 | 6.7 s | 13.3 s |
| RENOIR | forest | `near` (the window's default) | 1417 | 25, 886 | 10.1 s | 11.5 s |
| RENOIR | cave | `full` | 9499 | 197, 8905 | not by the run's end (28.1 s from the start: 721 in view without a block) | |
| RENOIR | cave | `near` (the window's default) | 4461 | 103, 3929 | not by the run's end (23.0 s: 1237 in view without a block) | |

Plan 0108 Phase 1's medians of three (the same host, loaded, `--frames 8`): forest `full`
6430 ms RTX and 6639 RENOIR, `near` 1445 and 1560; the showcase's hall (bounded, `full` stays
its window default) 1646 and 3505. Raw logs: `live/p4/` and `live/p1/` in the plan-0108 lane's
worktree (untracked); readings in `docs/plans/logs/0108.md`, Phases 1 and 4.

**Warm, in a window** (Plan 0108 Phase 2, the owner's sitting, 2026-11-27, release `e6721462`,
the owner moving; `docs/plans/logs/0108.md`, Phase 2): RTX forest `full` 8980 ms (the warm-up
9018), `near` 1882; the tunnel (`--spawn inside`) `near` 3924; the hall `near` 1514 RTX and 3683
RENOIR. The window's `full` start came about 2.5 s after the headless figure with the same
pre-roll (not attributed).

**Cold** (Plan 0108 Phase 3, release, `--headless --source outdoor --frames 3`, `full`, each
start on an emptied driver cache in a scratch directory, loaded; `docs/plans/logs/0108.md`,
Phase 3): first frame after, means of two, at `--pipeline-threads` 1 / 2 / 4: RTX 58 836 /
40 196 / 37 308 ms; RENOIR 16 886 / 13 455 / 12 425 ms. The pipeline span 49.0 / 31.0 / 28.0 s
(RTX) and 8.4 / 6.3 / 5.1 s (RENOIR).

**Against the 3 s proposal** (`../nfr.md` section 7, left a proposal): the window's warm default
reads under 3 s on the forest on both adapters headless (1.2 and 1.4 s) and in the window on the
RTX (1.9 s), and on the hall on the RTX (1.6 s headless); it reads over it on the cave (4.5 s on
both adapters headless), the tunnel (3.9 s, window), the hall on the RENOIR (3.5 s headless) and
every cold start (12.4 to 37.3 s at the default thread count).

## The near set at Chebyshev 1 and the reach streamed first (Plan 0124, the defaults since its Phase 7)

The defaults since Plan 0124 Phase 7: the pre-roll's near set is Chebyshev 1 (`--near 1`, 27
chunks; it was 2, 125 chunks), the streamer loads the near chunks' light footprint first
(`--reach-first on`, ADR-0104: 1 191 chunks at near 1 and light radius 4, against 2 033 at near
2), and a face with no record shows `parents held` (ADR-0103). The readings below are Plan 0124
Phase 5's start runs on those settings (`docs/plans/logs/0124.md`, Phase 5, "The start"):
release build of `f5655dd8` plus that phase's rig change; dev host, Ryzen 9 5900HS, RTX 3080
Laptop by `--adapter RTX`; exclusive perf lock; every run **loaded** (1-minute load 2.96 to 56.37,
the quiet gate timed out). Flags: `--headless --lamp off --time 12:00 --source outdoor --trees
forest --tree-form grown --woods sizes --pre-roll near --frames 30 --reach-first on --full-first
2 --no-record-sky parents --no-record-hold held --near 1|2`; G2 is `--eye
568.6,684.0,744.0,270,-15`, FS `--spawn forest`. K is the full load (in completion order) that
made the footprint whole; a start is **fast** when the pre-roll's first step finds fewer than
2 897 chunks resident full (the owner's rule, 2026-12-04). `--full-first` acts after the
pre-roll, so it moves none of these figures.

| pose | near | fast runs: K | near stage ms | first frame ms | slow runs: K, first frame ms |
|---|---|---|---|---|---|
| G2 | 1 | 1 203 | 230 | 1 818 | 1 198, 14 090; 1 203, 7 795 |
| G2 | 2 | 2 050, 2 057 | 711, 523 | 3 593, 1 806 | 2 045, 8 499 |
| FS | 1 | 1 205, 1 196 | 321, 313 | 1 814, 1 968 | 1 195, 3 080 |
| FS | 2 | 2 039 | 1 023 | 2 611 | 2 034, 12 014; 2 041, 13 496 |

- K at near 1 is within the owner's bar (1 191 + 64 = 1 255) on every fast start; K(near 1) /
  K(near 2) reads 0.586 (G2) and 0.589 (FS), the footprints' ratio 1 191 / 2 033 = 0.586.
- The near stage on fast starts: G2 0.37 and FS 0.31 of near 2's (medians).
- Against the 3 s proposal: the fast starts at near 1 read 1.8 to 2.0 s to the first frame
  (met); the slow starts, 3.1 to 14.1 s, are the start-up plan's (the slow-mode start, Plan
  0124's amendment of 2026-12-04, question 3).

## Time to the first frame: the readings in order (Plans 0001 to 0108)

The first paragraph summarises the table above; the rest are the readings before Plan 0108.

**Reading (Plan 0108 Phase 4, 2026-11-27, the window's default pre-roll by source and the
pipelines on 4 threads, release, loaded; the table, the in-view wait after the first frame and
the cold starts in [the readings file](#time-to-the-first-frame-and-the-in-view-wait-after-it-by-the-pre-rolls-default-plan-0108-phase-4-2026-11-27)):**
warm, headless, the window's arm: forest (`near`) 1246 ms RTX 3080 Laptop and 1417 ms RENOIR,
the in view lit 6.6 and 10.1 s after it (against `full`: 6336 and 6566 ms, then 4.9 and
6.7 s); cave (`near`) 4479 and 4461 ms, in view lit 14.5 s after it on the RTX (`full`: 8749
ms, 10.3 s), not by 23 s on the RENOIR in either arm. In a window, the owner's sitting: forest
`near` 1882 ms, `full` 8980 ms (RTX). Cold, `full`, 4 threads: 37.3 s RTX, 12.4 s RENOIR
(58.8 and 16.9 s on 1). The 3 s stays a proposal: met by the forest's and the hall's warm
default on the RTX, missed by the cave, the RENOIR's hall and every cold start.
**Reading (Plan 0001, 112cfa0, level-size bounded cave seed 1, 3200 chunks, RTX 3080 Laptop
GPU, Ryzen 9 5900HS, Hyprland):** 2226 to 2301 ms cold (dGPU suspended before launch),
1063 to 1187 ms warm; device creation dominates cold start (1838 to 1903 ms), the mirror
upload is 349 to 357 ms for 402 MB. 2282 ms on the owner's interactive run at 1d61aba.
**Reading (Plan 0002 Phase 8, streaming unbounded cave seed 1, headless on the RTX 3080
Laptop GPU, so no window or surface):** the first frame waits for the 33 chunks within
squared distance 4 of the spawn chunk: first frame at 1491 and 457 ms (device ready at 1268
and 417 ms); full residency (17 077 full, 40 700 LOD-only chunks) at 12 798 and 12 685 ms,
and at 12 134 and 11 697 ms at the fix-pass commit (076b1c4). The close review's cold run
(ffc73e8) read device ready 1968 ms and first frame 2075 ms. These runs create no window or
surface, so a windowed first frame adds that cost.
**Reading (Plan 0017, ef37395 and 3b9ea25, streaming seed 1 headless on the RTX 3080 Laptop
GPU, exclusive perf lock):** the mirror's one reservation at startup takes 63.0 to 109.9 ms
for 1930 to 3072 MiB (Phase 1's guess was under 50 ms; a probe put `create_buffer` near
18 ms per GiB, so the time follows the budget). First frame 516 to 1105 ms warm under
1-minute load 10.6 to 23.2 from other builds (2135 and 2669 ms with a cold device); Phase 1
read 414 to 513 ms at load 9.6 to 11.0 beside 367 and 375 ms on the base commit d11d0cb.
No quiet-box reading: every lane was building during these runs.
**Level-size first sync after narrowing (Plan 0002 Phases 5 and 8, RTX 3080 Laptop GPU):**
497 to 517 ms, up from Plan 0001's 349 to 357 ms for the `u16` mirror; the palette scan
before indices are written. Accepted at the Plan 0002 close (owner, 2026-10-16); TTFF stays
under 3 s.
**Reading (Plan 0042 Phase 4, 1474e59, `--castle`, streaming seed 1 headless, release, RTX
3080 Laptop GPU, exclusive perf lock, 1-minute load 2.4 to 13.0, loaded):** the castle's
build runs before the first chunk, single-threaded but for the tiles: generate 86 to 138 ms
(tiles on the machine's threads), encode 30 to 44 ms, parse 43 to 64 ms, map (palette to
prefabs) 405 to 492 ms, place (`StampedSource::new`, a rotated copy per prefab) 37 to 82 ms,
about 0.7 s in all over 18 runs. First frame 1087 to 2638 ms with the castle (1105 to 1303
ms at the gate shot) against 510 to 559 ms without it; full residency (17 077 full, 40 700
LOD-only chunks) at 8735 to 11 200 ms with it against 9343 to 9396 ms without. The census
at full residency: 1 547 872 `Full` bricks with the castle (its materials in 295 bricks of
3 to 4 materials and 407 with glass) against 1 640 292 without, the hall replacing cave
surface; mirror 841 816 812 B live against 871 679 852 B.
**Reading (Plan 0038 Phase 5, 654d3c6, `flythrough --source showcase --headless --frames
60`, release, RTX 3080 Laptop GPU, three warm runs, exclusive perf lock, 1-minute load 8.9,
loaded):** generation of the 1176 chunks 281 to 300 ms (71 282 `Full` bricks), device ready
443 to 470 ms, the first sync 83 to 86 ms for 33 554 128 B, first frame 664 to 700 ms. The
first sync's light-sample extraction (`SyncStats::light_us`) 8.297 to 8.812 ms for 16 471
samples from 21 484 bricks, the sync's sample budget (16 384 plus the last chunk); the rest of
the 99 326 follow over six more syncs (29 806 in two syncs since Phase 6a; the close's first
sync read 4.269 ms for 16 564 samples). Headless, so no window or surface.
**Reading (Plan 0038 Phase 6, e4b43bb, `flythrough --source showcase`, windowed, release, RTX
3080 Laptop GPU, exclusive perf lock per run):** cold (the dGPU runtime-suspended before
each) 2077, 2047 and 2081 ms at load 1.24, 0.68 and 7.56 (the last loaded); warm 671, 660
and 701 ms at load 7.12, 6.71 and 6.17 (loaded). Under the 3 s line. The session's first run
(load 1.50, not one of the six) read 4015 ms, over the line; it was not reproduced in the
next three (689 to 742 ms) and its cause was not read.

## The loading screen (Plan 0075, ADR-0059)

The lines: loading wall time (device ready to the first world frame) with the screen on within
3 % of off, median of three runs per scene on the RTX 3080 Laptop; the loading pass under 0.3 ms
of GPU at 1920 x 1080 there; loading-frame interval p95 at most 50 ms and max at most 200 ms
after the first; the first loading frame within 300 ms of `device ready`.

**Reading (Plan 0075 Phase 5, 559b48a4, headless at 1280 x 720, release, exclusive perf lock,
1-minute load 7.5 to 16.9, loaded):** cost, screen on against off, median of three: RTX 3080
Laptop cave +9.6 %, showcase -0.1 %, castle +8.1 %; RADV RENOIR +6.5, +1.8 and +8.3 %, so the
3 % line is **missed on the streamed worlds** (a bake step of 70 to 140 ms against the 25 ms
slice, and each frame waits for the previous slice's GPU work). Interval p95 on the RTX 96 to
104 ms (cave, castle) and 44 to 46 ms (showcase), max 115 to 134 ms. The loading pass at
1920 x 1080: RTX p50 0.079 ms, RENOIR 0.215 ms (lavapipe 1.88 ms; the 0.3 ms line counts on
the RTX only, owner). Device ready to the first loading frame 153 to 477 ms on the RTX.
**Reading (Plan 0075 Phase 6b, windowed, RTX, three warm runs and one cold per scene, loaded):**
the window to the first presented frame (the splash) 278 to 394 ms, against 513 to 10 595 ms
before. **Reading (Phase 7b, 90acb176, RTX, castle and showcase on an empty driver cache,
headless, loaded):** with the pipelines on a worker every loading gap is under 100 ms but one
or two of 130 to 210 ms at the first near-lighting frames, cold only (warm max 87 ms). The
owner accepted the cost, the interval and the cold gap at the Phase 6 and 7b windows; the
streamed worlds' stutter is Plan 0075's followup and the cold gap is in `docs/backlog.md`.

## The incremental build (Plans 0011 and 0072)

**Reading (Plan 0011 Phase 4, dev reference, AMD Ryzen 9 5900HS, `CARGO_BUILD_JOBS=3`,
exclusive perf lock, 1-minute load 1.99 to 1.91):** default-members `cargo build` after a
one-line change (a `pub const`) to `crates/svet-world/src/lib.rs`, alternated three times:
1.40 to 1.49 s on the tree before Plan 0011 (066d90e), 1.46 to 1.48 s at its tip (70b40ec
plus the bench). The default members compile no `wasmtime`: `cargo tree -e normal,build`
of them and `cargo tree -p flythrough -e normal` list none; `flythrough --features wasm`
brings it in. Under the 10 s budget, and unchanged at the Plan 0011 close: the default build
still compiles no `wasmtime` or `tokio`.
**Reading (Plan 0072 Phase 1, 2026-11-12, 5909af8, dev reference, rustc 1.97.1,
`CARGO_BUILD_JOBS=4`, exclusive perf lock, quiet: 1-minute load 1.80 to 1.93 at the start):**
the same change, a `pub const` appended to `crates/svet-world/src/lib.rs`, three runs:
default-members `cargo build` **3.3, 4.3 and 4.4 s, the 10 s budget met** (the chain
`svet-world` 0.6, `svet-render` 0.9, `flythrough` lib 0.5, its bin 1.3 s; `svet-tester` beside
it). The quick tier's test build for it (`cargo nextest run --workspace --profile quick
--no-run`) 43.2, 41.0 and 64.5 s (the third ended at load 14.6), 167 to 251 s of units at
four jobs, the longest the `flythrough` and `svet-script-wasm` test binaries (4.8 to 12.6 s
each). A fresh worktree's first test build is 455 to
479 s at four jobs, a third of its unit time `wasmtime` and `cranelift`
(`docs/plans/logs/0072.md`).
**Reading (Plan 0072 Phase 2, 2026-11-13, 17fb491 with dependencies at `debug =
"line-tables-only"`, the profile kept, the same machine, jobs, lock and scope, load 1.48 to
1.85 at the start, each in a new target dir):** the same change's `cargo build` **2.7 to
4.0 s, the 10 s budget met**; its quick-tier test build 17.8 to 22.4 s against the base's
33.1 to 52.1 s re-read beside it; the cold test build 402.6 to 416.8 s against 442.4 to
493.2 s, the target dir 12.2 GB against 17.7. With `[profile.dev] split-debuginfo =
"unpacked"` as well, 2.4 to 2.5, 12.2 to 12.5 and 397.8 to 400.4 s, 7.6 GB; not kept, since
rustc rejects it on x86_64-pc-windows-msvc and wasm32 and a profile cannot scope it to Linux.

## Pipeline creation (Plan 0046)

Pipeline creation, one compute pipeline per pass the renderer builds (attrib, the march hit
pass and the nine march-prefixed passes), read by
`cargo run -p svet-render --release --example pipeline_times` (cold is the first creation on
a fresh device, min the fastest of three). No budget; part of time to first frame.
**Reading (Plan 0046 Phase 1, on ce62f0c, Linux on Vulkan, driver shader caches off with
`MESA_SHADER_CACHE_DISABLE=true` and `__GL_SHADER_DISK_CACHE=0`, adapter by
`WGPU_ADAPTER_NAME`, exclusive perf lock, 1-minute load 10.4 to 11.1, so loaded):** sum of
the eleven cold creations 1396.1 ms on the RTX 3080 Laptop GPU (light 522.6, march 312.3,
gradient 265.1, attrib 75.3), 458.4 ms on the Radeon iGPU on RADV (light 152.7, march 90.9,
gradient 70.8, attrib 54.2), 299.0 ms on lavapipe (light 96.3, march 53.9, attrib 32.4).
Microsoft's Linux `dxc` 1.9.2609 on naga's Shader Model 6.0 HLSL of the same passes,
`-HV 2018 -Ges` as wgpu passes them, wall time per process, at load 8.95: attrib 437 ms,
march 283, light 517, gradient 390, upscale 111, the other six 46 to 81.
**Reading (Plan 0046 close, Windows DX12 on WARP, the `windows-latest` CI arm, a software
rasterizer, run 39843578678 on f3ed4a3):** sum of the eleven cold creations 76 623.6 ms
under FXC (`WGPU_DX12_COMPILER=fxc`; attrib 42 412.2, light 18 050.1, march 10 214.0,
gradient 4876.8) and 2507.9 ms under the default static DXC (light 744.6, attrib 596.0,
gradient 469.0, march 452.5); the full table is in Plan 0046's close review. Debug
`flythrough.exe` 37 744 128 B with static DXC linked; `machdxcompiler.lib` 113 589 902 B, an
upper bound on what the feature adds (no before-size was read). The compile is not WARP's
whole startup cost: with DXC the headless fly-through's `flythrough::shutdown` trace test on
the default look still failed at 121.055 s against its 120 s bound, and each `mirror`
attribute test still passed nextest's 90 s slow marker (15.3 s for the three at 578c8d3,
152.8 to 158.2 s under FXC after Plan 0028), so WARP's cost is the attribute pass's
execution. The test then ran `--look plain` there, a look Plan 0055 removed; it runs the
default look now, which has no attribute pass. The Windows `cargo build --workspace` step
delta is not read: the merge run's cache key changed with the lockfile.

## Shader reload (Plan 0092)

`Reloaded::ms` is the pipelines' creation inside `Frame::reload_shaders` (the frame stalls longer:
0.7 to 3.4 s more on the RTX in Plan 0092 Phase 3, the readings log's table). No budget.
**Reading (Plan 0092 Phase 4, 2026-12-08, release `flythrough` at 0fb706b1, headless `--source
showcase --watch-shaders` on a copy of the shaders, adapter by `--adapter rtx|radeon`, the
drivers' disk caches on, each edit a constant with digits new to the cache, exclusive perf lock,
1-minute load 9.5 to 19, so loaded; the rig `live/hotreload/series.sh`, untracked):**

| module (pipelines) | RTX 3080 Laptop, NVIDIA 615.78.08 | Radeon iGPU, RADV Mesa 26.2.5 |
|---|---|---|
| `composite.wgsl` (3) | 759, 703, 711 ms | 446, 339, 241 ms |
| `light.wgsl` (5) | 26 021, 26 573, 26 682 ms | 2398, 2329, 2297 ms |

The RTX's `light.wgsl` figure is the NVIDIA driver's cold compile: the same source in a fresh
`__GL_SHADER_DISK_CACHE_PATH` read 34 826 ms in a first process and 49 ms in the second, and with
`__GL_SHADER_DISK_CACHE=0` the start's pipelines took 24 725.5 ms (32.2 ms cached); in Phase 4 one
edited source reloaded 48 657 ms in the process that first compiled it and 29 ms in the next (a
fresh cache directory, load 38 to 42). Plan 0092's readings log has the runs. A full cache directory stops keeping new entries.

## The weekly soak on the dev box

Since 2026-12-01 (owner) the soak tier runs weekly on the dev reference under the perf lock,
by `scripts/soak-night.sh` (`../nfr.md` section 7), and not on CI's schedule. One reading a run, newest
last: the date, main's commit, tests run, passed and failed (by name), nextest's wall, the
1-minute load at the lock and at the end, and the tests `node scripts/test-times.mjs` names.
The whole log is `~/Work/svet-soak-logs/<date>.log`; the ranking is `<date>-times.txt` beside it.

| date | main | run, passed, failed | wall | load at the lock, at the end |
|---|---|---|---|---|
| 2026-12-06 | 4efd63bb | 148, 141, 7 | 3922 s | 0.00, 2.86 |
| 2026-12-13 | 2a9c6c4c | 185, 167, 18 | 7394 s | 8.01, 1.99 |
| 2026-12-16 | 9bf69819 | 163, 150, 13 (3 timed out) | 7105 s | — |
| 2026-12-20 | 02ce173b | 174, 171, 3 | 6196 s | — |
| 2026-12-30 | 68fa7acf6 | 177, 168, 9 | 4713 s | — |

Failed on 2026-12-06: `gpu_outdoor`'s `a_source_switch_leaves_nothing_behind`,
`a_source_switch_leaves_nothing_behind_in_60_frames`,
`ceiling::the_tunnel_exposes_for_its_walls_by_day` and
`flicker::a_fresh_hole_holds_its_value_until_its_light_lands`; `gpu_wobble`'s
`the_defaults_hold_still_at_rest_and_the_far_holds` and `the_far_moves_no_worse_than_the_before`;
`svet-render`'s `gpu_mirror_schedule::thirty_schedules_of_256_steps_mirror_as_fresh_uploads`.

Failed on 2026-12-13: the goldens `bloom_floor_hall`, `bloom_rich_hall`, `castle_sun_nave`,
`castle_sun_ward`, `portable_profile` (`gpu_castle_golden`), `color_floor_hall`,
`color_rich_hall`, `high_profile`, `performance_profile`, `outdoor_forest_sunset`,
`planted_biomes`, and `gpu_outdoor_golden`'s `outdoor_goldens_differ_by_time_of_day` and
`the_cave_mouth_is_lit_from_outside`; `gpu_outdoor`'s
`flicker::a_dig_changes_nothing_outside_its_reach`,
`flicker::a_fresh_hole_holds_its_value_until_its_light_lands` and
`the_underground_eye_reads_no_sky`; `gpu_wobble`'s `the_far_moves_no_worse_than_the_before`;
`svet-render`'s `gpu_sun::a_dig_at_depth_holds_no_light_over_its_landing`. The soak chore that
takes them is in `docs/backlog.md` ("Soak tests red on main").

Failed on 2026-12-20 (`02ce173b`, `171/174` passed in `6195.8 s`, `409.0 min` serial):
`flythrough::gpu_castle_golden::castle_sun_nave_golden` (`59.1042 %` pixels differ, `45.98 s`),
`flythrough::gpu_outdoor::flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (`1.19 %`
vs `1.15 %` on `A dig 1`, `402.82 s`), and
`flythrough::gpu_wobble::the_defaults_hold_still_at_rest_and_the_far_holds` (`fly 180`/`fly 20`
`far +30` rest margin, `841.52 s`). **Re-verified on 2026-12-25 (`main` @ `fdafa4f8`, lavapipe
`SVET_REQUIRE_SOFTWARE_ADAPTER=1`, exclusive perf lock, Ryzen 9 5900HS uncapped):** all **3/3
PASS** (`castle_sun_nave_golden` **`14.928 s`**, `flicker::a_fresh_hole_holds_its_value_until_its_light_lands`
**`452.940 s`**, `gpu_wobble::the_defaults_hold_still_at_rest_and_the_far_holds` **`590.706 s`**,
`0` failures remaining).

Failed on 2026-12-30 (`68fa7acf6` / `v0.104.0`, `168/177` passed in `4,712.9 s`): `flythrough::cpu`
`replay::a_stamp_and_a_collapse_replay_from_the_save`, `gpu_far_field` `far_field_default_golden` &
`the_hills_far_field_hits_every_level`, `gpu_outdoor` `a_still_camera_keeps_its_history`,
`flicker::a_fresh_hole_holds_its_value_until_its_light_lands` & `the_far_return_prints`, `gpu_path`
`the_ruins_path_run_writes_its_report`, `gpu_still` `settled_start_waits_for_full_residency_and_an_idle_queue`,
and `gpu_wobble` `the_defaults_hold_still_at_rest_and_the_far_holds` (full root-cause triage in
[`docs/reviews/2026-12-30-v0104-deep-audit.md`](../reviews/2026-12-30-v0104-deep-audit.md) §3.1).

## The grown items' build at load (Plan 0122)

Every grown variant of `--woods sizes` (shrubs to giants) builds in **3 382.6 ms on 4 threads**
and 12 811.2 ms on one (Plan 0122 Phase 4, 73677f10, Ryzen 9 5900HS, loaded); the whole
`--woods biomes` source with its two spawn searches in 4 549.4 to 4 626.0 ms on 4 threads
(Phase 8, loaded). That was over §7's 3 s first-frame line on its own, before any chunk;
`--woods first`, the default, builds Plan 0116's set in 72 ms on 4 threads. Every figure:
[Plan 0122's readings log](../plans/done/logs/0122.md).

**Plan 0150 (`d20568ba`, 2026-12-18, Ryzen 9 5900HS, release, exclusive perf lock, loaded and
CPU-capped at `3301 / 4683 MHz`: indicative; uncapped quiet re-read owed):** parallel species
crown pre-builds (`build_crowns`) plus non-cubic `levels_tiled` stopping at depth `n` cut
`planted::reading::sizes_load` (median of 3) to **611.5 ms on 4 threads** (min 610.2, max 620.8;
**5.53x faster**, well under the 3 s line) and **2 429.4 ms on 1 thread** (min 2 424.0, max
2 491.1; **5.27x faster**). In the same batch, `--castle` startup (Hall fortress, 66 models /
47,980,971 voxels, median of 3) with `--castle-out` unset ran generate **388 ms** (379–392),
encode/parse **0 ms** (skipped), map **1 138 ms** (1 126–1 158), place **9 ms** (6–18) =
**1 535 ms** total, vs **1 758 ms** with `--castle-out` (generate 397, encode 128 for 191.9 MB
`.vox`, parse 136, map 1 092, place 5 — eliminating 264 ms and 192 MB on default `--castle`
startup). Full figures: [Plan 0150's readings log](../plans/done/logs/0150.md).

**Plan 0159 (`d5c6971b`, 2026-12-21, Ryzen 9 5900HS uncapped, release, zero GPU lock;
[Plan 0159's readings log](../plans/done/logs/0159.md)):** expanded 80-item multi-species library
(`build_classes(1, 4, true)`) builds in **`678.1 ms` median** (`677.6-680.1 ms`, **met** `< 1.5 s`
plan bar and `< 3.0 s` §7 line).

**Plan 0185 (`980dc187`, 2026-12-22, Ryzen 9 5900HS uncapped, release, exclusive perf lock;
[Plan 0185's readings log](../plans/done/logs/0185.md)):** `ruins::shared_layers` (27 canyon flora
items) builds in **`146.17 ms`** parallel across up to 8 workers (`285.90 ms` 1-thread; warm cache
hit **`0.008 µs`**, **met** `< 150 ms`).

## The far field's start and fill (Plan 0139)

2026-12-13, f3668086 code (the tip 7d110e36), Ryzen 9 5900HS, headless, the exclusive perf lock; the
ruins at -3449.9 2930.7 842.0 yaw 327 pitch -15 and the forest (`--source outdoor --seed 1 --trees
none`). "Main" is 6a9242bf with its far field on, before Plans 0136 and 0140. Loaded by other lanes'
builds (RTX 1.4 to 15.1, RENOIR 1.0 to 7.4) and capped at 3301 MHz in part of the RTX's first two holds.
The runs, their loads and the tables a pair: `docs/plans/logs/0139.md`, Phase 6.

| line | RTX 3080 Laptop, Floor | RADV RENOIR, Portable |
|---|---|---|
| First frame, ruins: off, main, on, ms (medians of three) | 2562, 3481, 6816 | 2298, 2710, 5163 |
| on / off and on / main (bar 2.5 of main's) | 2.66, 1.96 | 2.25, 1.91 |
| First frame, forest: off, main, on, ms | 6919, 7104, 7615 | 6525, 7588, 7323 |
| on / off and on / main (bar 1.5 of main's) | 1.10, 1.07 | 1.12, 0.97 |
| The stage's wait, ruins and forest, ms | 2287 to 2928 for 11 079 chunks; 822 to 1046 for 10 800 | 1868 to 2029 for 10 687; 395 to 422 for 10 476 |
| Coarsest level in view mirrored | at the first frame | at the first frame |
| The same after a jump of 2 km, s (line 3 and 6) | 4.87, 3.28, 2.90 | 3.34, 2.95, 3.42 |
| Every level in view after the first frame, s (line 25 and 50) | 28.80, 18.80, 18.74 | 9.32, 9.67, 9.38 |
| The same after a jump, s | 35.44, 41.04, 26.24 | 12.89, 12.96, 13.62 |
| The full tier whole against main, cold (bar 1.3) | 1.25, 0.71, 0.88; medians 0.82 | 0.74, 0.88, 0.85; medians 0.88 |
| The same after a jump | 1.44, 1.27, 0.69; medians 1.24 | 1.02, 1.27, 1.24; medians 1.24 |
| Every level's ball mirrored after the first frame, forest, s (line 30 and 60) | 11.2 | 4.6 |
| The ruins' ball from the process's start against main (bar 0.6) | 0.52, 0.50, 0.56 | 0.57, 0.59, 0.53 |
| The coarse path's CPU seconds against main (bar 0.5) | 0.25, 0.23, 0.25 | 0.35, 0.33, 0.34 |


## The far field after jumps (Plan 0141)

2026-12-14, 73322c4c, Ryzen 9 5900HS, headless, the exclusive perf lock, not capped, load 0.8
to 5.1. Ruins at -3449.9 2930.7 842.0, yaw 327 pitch -15, `--far-read fill,0,jump` (the cold
start, a jump of 2 km along +x, the jump back). "Plan 0139's tip" is c5fdf2ce. "Filled" means
every level's ball is mirrored with nothing queued; an episode is read for at most 300 s.
The runs and their stamps: `docs/plans/logs/0141.md`, Phase 3.

| line | RTX 3080 Laptop, Floor | RADV RENOIR, Portable |
|---|---|---|
| Filled: cold start, jump away, jump back, s | 67.5, 67.7, 64.1 | 36.7, 38.7, 36.1 |
| The same on Plan 0139's tip, s | 61.3, not in 300, not in 300 | 38.9, not in 300, 35.7 |
| Clip chunks pending and quads refused after the jump back | 0, 0 | 0, 0 |
| The same on Plan 0139's tip | 696, 28 988 | 0, 8498 |
| Fill lines with a far hit on no computed sun cell | 0 of 191 | 0 of 94 |
| The scope `hit` settled at the pose, against the tip before Phase 2 (three pairs) | 1.241 against 1.294 ms | 2.802 against 2.731 ms |

## Gate and test-build speed (Plan 0147)

2026-12-18, `2e752aa5` (Phases 1–4 + Plan 0145 merged from `main`, plus Phase 5 script hardening),
dev reference (AMD Ryzen 9 5900HS, 16 threads, 30 GiB), RTX 3080 Laptop and llvmpipe (Mesa 26.2.5),
`lane-run.sh 12 16G` (`mold` + `sccache`, 2 lanes in `.git/svet-lane-count`). Both timed runs were
**loaded and CPU-capped at 3.30/4.68 GHz** (`CAPPED max 3301/4683 MHz`), so wall figures are
indicative. Full logs in `live/p5-inc-quick.log`, `live/p5-rtx-phase.log` and
[Plan 0147's readings log](../plans/done/logs/0147.md).

| Reading | Conditions & lock | Result |
|---|---|---|
| Startup compute pipelines (`Frame::new` / `Frame::with_threads`, `ee08f1fb`) | RTX 3080 Laptop & llvmpipe Mesa 26.2.5 | **6** (`5` in `pipeline_build_times` + `exposure`), down from 13 |
| Lavapipe `PipelineCache` (`a_software_adapter_uses_the_pipeline_cache`, `ee08f1fb`) | llvmpipe Mesa 26.2.5, `shared` lock | Cold write 84 B; fresh device reads **84 B** (`> 0 B`) |
| Incremental `quick` on 1-file `svet-render` touch (`test-changed.mjs --profile quick`) | No lock; load 18.12 -> 14.42, CAPPED 3.30 GHz | **55.55 s** compile+link (0 `gpu_*`, 0 examples) + **97.54 s** run (987 passed, 43 skipped, 11 `heavy-cpu` serial) = **153.92 s** wall |
| 1-binary RTX `scripts/lane.sh phase gpu_no_record` on 1-file `svet-render` touch | `rtx` perf lock for GPU step; load 11.55 -> 11.43, CAPPED 3.30 GHz | **239.32 s** wall (clippy 6 crates w/o `wasm` 41.54 s; `quick` compile 10.84 s + run 101.30 s; doctests 0.19 s compile; `gpu_no_record` compile **3.59 s** + RTX run **73.61 s**, 5/5 passed) |
| Warm Lavapipe `--workspace --profile gate` (`f784d820`) | Exclusive perf lock, `LANE_SLOT=gpu`, `lane-run.sh auto`, llvmpipe Mesa 26.2.5; load 3.11 -> 2.14, CAPPED 3.30 GHz | **1580.492 s** nextest wall (26m 20.5s; `74 s` build -> `1656.3 s` total), **2,121/2,121 passed** (329 skipped), 66.9 min serial, 132 over 10 s (~1,113 s full-clock equivalent; -498 s vs Plan 0136's `2078.2 s` at 3.30 GHz cap) |

## Touch-area soak and dig-landing readings (Plan 0165)

2026-12-20, `c86e9a1a` + Phase 3, dev reference (AMD Ryzen 9 5900HS, 16 threads, 30 GiB; CPU-capped `3301 / 4683 MHz`), RTX 3080 Laptop (NVIDIA 615.78.08) and llvmpipe (Mesa 26.2.5, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`). Full breakdown in [Plan 0165's readings log](../plans/done/logs/0165.md).

| Reading | Conditions & lock | Result |
|---|---|---|
| RTX 3080 `--dig-at` pair (12 digs, Floor 1080p, forest 15:00) | Exclusive perf lock, load `2.23 -> 3.57`, CAPPED 3.30 GHz (loaded, indicative) | Bake-thread `on` `less rest` p50 **12.874 ms** (in-view) / **13.606 ms** (after) vs lockstep `call` **21.374 / 18.349 ms**; rings 1+2 settle **241 / 138 ms** (`on`) vs **226.5 / 179.5 ms** (`off`); steady wall **7.57 ms** (`on`); round trip p50/p99/max **1/1/1** frames; `pool_full 0`, `unfaded 0` |
| Lavapipe touch-area `gpu_bake` (`--profile soak --run-ignored all`) | `shared` perf lock, `LANE_SLOT=gpu`, load `7.08 -> 10.89`, CAPPED 3.30 GHz | **28/28 passed** in **135.310 s** (`a_dig_burst` 5.032 s, `a_dug_row_matches` 5.048 s, `two_sequential_frames` 8.397 s / ~5.91 s full-clock) |
| Lavapipe touch-area `gpu_outdoor` (`--profile soak --run-ignored only`) | `shared` perf lock, `LANE_SLOT=gpu`, load `7.08 -> 10.89`, CAPPED 3.30 GHz | **12/12 passed** in **1477.376 s** (`0` red; `a_fresh_hole_holds_its_value_until_its_light_lands` PASS in 658.058 s 2-wide / 419.049 s solo; causal `the_underground_eye_streamed` PASS in 33.443 s / 29.435 s solo) |

## Post-jump far-field fill and per-level timings (Plan 0161)

2026-12-21, Plan 0161 (`a5a7653c`) vs `c6eb4b41`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, 8 workers, RTX 3080 Laptop 8 GB, Floor 1920 x 1080, exclusive perf lock, uncapped). Full breakdown in [Plan 0161's readings log](../plans/done/logs/0161.md).

| Reading | Conditions & lock | Result |
|---|---|---|
| 2 km jump `outdoor` (`reading::jump_2km_fill`, release, `0,0,180 -> 20000,0,180`) | Exclusive perf lock, load `2.14 -> 4.99`, uncapped (`live/p3-jump-2km.log`) | Coarsest (`L3`) in-view **0.440 s** (`<= 3 s` bar **met**); all in-view (`L1..L3`) **2.963 s** (`<= 25 s` bar **met**: `L3=0.44, L2=2.82, L1=2.96 s`); full balls `L1=3.76, L2=3.77, L3=3.79 s`; `columns_written=6,502`, `deferred=0` |
| 2 km jump `ruins` (`reading::jump_2km_fill`, release, `-3449.9,2930.7,842.0 -> +20 km/10`) | Exclusive perf lock, load `2.14 -> 4.99`, uncapped (`live/p3-jump-2km.log`) | Coarsest (`L3`) in-view **2.823 s** (`<= 3 s` bar **met** vs Plan 0139 `3.28-4.87 s` miss); all in-view (`L1..L3`) **18.658 s** (`<= 25 s` bar **met** vs Plan 0139 `26.24-41.04 s` miss: `L3=2.82, L2=14.32, L1=18.66 s`); full balls `L3=21.19, L2=24.42, L1=30.67 s`; `columns_written=6,973`, `deferred=0` |
| Cold-fill ABBA `outdoor` (`--eye 20000,0,180,0,-12 --frames 2400`) | Exclusive perf lock, load `2.92-8.33`, uncapped (`live/p3-abba/`) | `streaming the far ground`: `706 / 799 ms` -> **`604 / 675 ms`** (`-15%`); `far field: filled`: `4,804 / 4,968 ms` -> **`4,700 / 4,652 ms`** (`L1=4667/4624, L2=4700/4624, L3=4700/4652 ms`) |
| Cold-fill ABBA `ruins` (`--eye -3449.9,2930.7,842.0,327,-15 --frames 4000`) | Exclusive perf lock, load `2.69-6.97`, uncapped (`live/p3-abba/`) | `streaming the far ground`: `1,556 / 1,763 ms` -> **`1,605 / 1,692 ms`**; `update + poll + sync` p99 `7.11 / 7.08 ms` -> **`4.29 / 4.40 ms`** (`-38.8%`); full 360-deg balls `38.4 / 43.9 s` -> `42.3 / 43.5 s` (`L3=30.0/30.8, L2=34.4/35.3, L1=42.3/43.5 s`) |

## Stamped castle far-field startup (Plan 0160)

Readings on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, Floor `1280x720`,
`--settle-far`, commit `a5704060`, exclusive perf lock, load `4.95..5.80`: loaded, indicative;
[`docs/plans/logs/0160.md`](../plans/done/logs/0160.md)):

| Run | `streaming the far ground` | Pre-roll first-frame | `--settle-far` first-frame | GPU frame (`far raster`) | Peak RSS |
|---|---|---|---|---|---|
| `outdoor-bare` (`--trees none --far-field on`) | `453 ms` | `6,237 ms` | `12,224 ms` | `4.001 ms` (`0.769 ms`) | `1,957 MiB` |
| `outdoor-castle-bare` (`--trees none --castle --castle-shot skyline --far-field on`) | `422 ms` (`0.93x`) | `2,400 ms` (`0.38x`) | `15,782 ms` (`1.29x <= 1.5x`) | `4.156 ms` (`0.782 ms`) | `2,292 MiB` |
| `outdoor-castle-sparse` (`--castle --castle-shot skyline --far-field on`) | `400 ms` (`0.88x`) | `2,990 ms` (`0.48x`) | `19,447 ms` | `4.363 ms` (`0.897 ms`) | `2,412 MiB` |

Close-gate run (`989079bb`, exclusive perf lock, load `19.32 -> 2.52`, `live/close-gate.log`):
`--profile gate` passed `2,294/2,294` in `1,109.8 s` (`18 m 30 s`, under the `19 min` gate
budget); `--sole --since main` passed `7/7` in `48.6 s`; `flythrough --features wasm
binary(component)` passed `3/3` in `0.8 s`; `stamped_castle_fills_all_three_clip_levels` ran
in `8.183 s` on lavapipe (`< 9 s` plan bar and `< 10 s` soak line).

## Night sky 1: star catalogue startup and gate timings (Plan 0037)

Readings on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, 2026-12-21;
[`docs/plans/logs/0037.md`](../plans/done/logs/0037.md)):

- **Star catalogue decode + `6 x 32 x 32` cube binning (`reading::earth_catalog_build_time`,
  release, best of 5):** `StarCatalog::earth()` (`9,096` BSC5 `V/50` stars from `72,768 B`
  embedded binary) **`1.218 ms`**; `StarCatalog::generate(&StarParams::default())` (`9,000`
  procedural stars) **`1.605 ms`** (both **met** under `< 3 ms`).
- **Lavapipe gate timings (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`, warm pipeline cache,
  `live/p5-existing-goldens.log`):** `gpu_night_golden` 4/4 passed at `0.0000 %` (`5.999–6.963 s`
  each), `gpu_night` 11/11 passed (heavier 72-frame FSR 2 spread check marked
  `#[ignore = "soak"]`; warm tests `5.930–9.680 s <= 10 s`), `gpu_shader_portability` 3/3 passed
  (`0.613–1.287 s`, MSL 2.4 `47` entry points).

## macOS Metal Naga MSL 2.4 portability check (Plan 0175) and ADR-0136 note

- **Offline Naga MSL 2.4 portability (`afeb881a`, 2026-12-21, Ryzen 9 5900HS, exclusive lavapipe;
  [`docs/plans/logs/0175.md`](../plans/done/logs/0175.md)):** translating every shader entry point to
  MSL 2.4 and verifying Metal's 31-buffer-slot cap adds **`0.534 s`** (`gpu_shader_portability`
  **`1.207 s`** total, **met** `< 1.5 s`). Live `macos-latest` GitHub Actions wall time remains
  pending verification in `docs/backlog/tooling-and-process.md`.
- **Discrete GPU gate ([ADR-0136](../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md),
  2026-12-25):** RADV RENOIR startup/jump timing gates are retired alongside §2's iGPU frame-time
  gate; historical RENOIR numbers above remain preserved for reference.

## Parallel `ci-cheap.mjs` Node gates ([Plan 0189](../plans/done/0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md)) and `Fsr2::new` ([Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md))

- **Cheap Node gate block (`054c9a2c` / `b6d5a0b3`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS,
  2026-12-25; [`docs/plans/logs/0189.md`](../plans/done/logs/0189.md)):** single-pass lexing in
  `check-spelling.mjs` (`4.04 -> 1.23 s`, `--self-test` `4.04 -> 0.15 s`), `check-test-clocks.mjs`
  (`--self-test` `1.96 -> 0.08 s`) and 8-way parallel `ci-cheap.mjs` cut the 20-step Node gate
  block to **`2.20 s`** (`< 2.5 s` bar **met**), while `svet-tester` dropped `flythrough`,
  `svet-audio` and `gilrs` from its dependency tree.
- **Parallel `Fsr2::new` pipeline compilation (`4751e6f4`, 2026-12-25):** `Fsr2::new` compiles all
  8 FSR 2 compute pipelines concurrently via `frame::run_jobs`, and `PASSES.len()` dropped `23 -> 19`
  with `sun_half.wgsl` retired.

## Pull-evaluated `5 cm` Notre-Dame startup (`r_full = 32`, [Plan 0177](../plans/done/0177-notre-dame-5-cm-site-and-gothic-masonry.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md))

- **Warm `Floor` 1080p startup (`f8e04275`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS uncapped,
  NVIDIA RTX 3080 Laptop 8 GB at P0 `1755 MHz`, exclusive perf lock, load `4.89`,
  [`docs/plans/logs/0177.md`](../plans/done/logs/0177.md)):** `--source notre-dame --shot parvis`
  (`World::with_voxel_size(0.05)`, `r_full = 32`, zero whole-cathedral startup `.vox` build) reaches
  **`first frame after 1,391 ms` (`1.39 s < 3.0 s`, met)** (`device ready 284 ms`, `pipelines 93 ms`,
  `near residency 645 ms`, `far ground 386 ms`).
- **Close gate (`facb7e50` / `3583a4d2` with `main` `004bae83` merged, lavapipe,
  `live/close-gate.log`):** `--workspace --profile gate` passed **`2,498 / 2,498`** in `1,612.1 s`
  with `gpu_notre_dame` at **`8.515 s <= 10 s`** (`7.955 s` solo), `--sole --since main` passed
  `7/7` in `63.8 s`, and `ci-cheap.mjs` passed `22/22`.

## Whorled conifer and pine-scaffold table build times ([Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md), 2026-12-26)

Release CPU readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, commit `145ce1bf`, exclusive perf lock,
post-`sparse.rs`/`detail.rs` tightening, 1-minute load `8.96 -> 8.41`, CPU `82 -> 88 C`,
`3854 -> 3881 MHz` vs `4683 MHz` peak: loaded/thermal, indicative;
[`docs/plans/logs/0188.md`](../plans/done/logs/0188.md)):

- **`build_classes(1, 4, true)` (`planted::reading::grown_library_build_and_ram`, 80 items, 4 threads):**
  `1340.4 / 1267.1 / 1291.7 ms`, median **`1,291.66 ms < 1.5 s`** (`< 1.5 s` grown library and `< 3.0 s`
  warm start NFR lines **met**; Phase 4 sub-target amended from `<= 1.0 s` to §7's `< 1.5 s` grown-library
  line after owner-approved Run 2 giant 3D `PineTufts` clouds on `giant conifer (x4)` `1,499.5 ms` serial
  alongside `giant broadleaf (x4)` `1,243.1 ms`, `spruce (x6)` `325.5 ms`, `scots pine (x4)` `238.9 ms`).
- **`ruins::shared_layers` (`planted::reading::ruins_shared_layers_build_time`, 27 items, 3 cold seeds):**
  `148.76 / 145.14 / 145.55 ms`, median **`145.55 ms <= 150 ms` (met**, faster than pre-0188
  `146.17 ms` at `980dc187`).

## Interior material anatomy startup readings ([Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md), 2026-12-26)

Release readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS & NVIDIA GeForce RTX 3080 Laptop
GPU 8 GB, exclusive perf lock, commit `71212e75`;
[`docs/plans/logs/0194.md`](../plans/done/logs/0194.md)):

- **`build_classes(1, 4, true)` (`planted::reading::grown_library_build_and_ram`, 80 items, 4 threads; load `7.01 -> 6.39`, CPU `79 -> 87 C`, `3211 -> 3819 MHz`, loaded: indicative):**
  `1239.87 / 1227.26 / 1225.58 ms`, median **`1,227.26 ms < 1.5 s` (met** against §7's post-Plan
  0188 `< 1.5 s` grown-library line; faster than Plan 0188's `1,291.66 ms` at `88 C / 3.88 GHz`).
- **`ruins::shared_layers` (`planted::reading::ruins_shared_layers_build_time`, 27 items, 3 cold seeds; same hold):**
  `150.16 / 142.17 / 141.61 ms`, median **`142.17 ms <= 150 ms` (met**).
- **`--source outdoor --castle --castle-shot skyline --far-field on` (`1280x720` Floor, `--settle-far`, warm shader cache; load `13.50 -> 13.88`, CPU `88 -> 89 C`, `3267 -> 3539 MHz`, loaded: indicative):**
  `castle: generated 139 models, 30,545,884 voxels listed, in 626 ms`, `mapped 139 prefabs, 16,667,092 bytes in 1,550 ms`
  (`2,176 ms` combined under `13.50` load / `3.27 GHz` thermal throttle vs `4.68 GHz` peak; `~1.52 s` full-clock equivalent),
  `placed at [-280, 680, 538] in 0 ms`, `streaming the far ground` **`476.7 ms`**, pre-roll done at **`4,211 ms`**,
  `--settle-far` `first frame after 31,272 ms`, GPU frame `6.846 ms` (`far raster 0.990 ms`).

## Shared `apps/flora` multi-habit table builds and `Tab::Specimens` regrow ([Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md), 2026-12-27)

Release CPU readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, commit `bc7c5a8d3`,
`--release`, `live/p5-ram-build.log`, `perf-lock.sh exclusive`; [`docs/plans/logs/0199.md`](../plans/done/logs/0199.md)):

- **`build_classes(1, 4, true)` (`planted::reading::grown_library_build_and_ram`, 82 items, 4 threads):**
  `1,071.18 / 1,060.31 / 1,062.04 ms`, median **`1,062.04 ms` (`1.06 s`, met** `<= 1.2 s` target /
  `<= 1.5 s` cap; faster than Plan 0194's `1,227.26 ms` and Plan 0188's `1,291.66 ms` after
  replacing 1,500-point broadleaf colonisation with direct fixed-point `grow::scaffold`).
- **All 4 worlds (`planted::reading::phase3_all_worlds_build_and_ram`):** `outdoor = 1,062.04 ms`
  median (`1,590.1 ms` cold single shot), `mountains = 341.1 ms`, `ruins = 135.4 ms` (`<= 150 ms`),
  `atoll = 150.5 ms` (down from `547.1 ms` in Phase 3 after replacing palm mip resampling with
  direct analytical `L1..L3` `FarCopy` prefabs).
- **Single-specimen `Tab::Specimens` live regrow + `WorldWriter` restamp (Phase 2, commit `ce8ddd90f`, `--release`):**
  `oak` load **`12.39 ms`**, `height=96` scrub **`15.50 ms`**, `reset` **`17.48 ms`** (`<= 30 ms`
  budget **met**).

## Combined `apps/flora` undergrowth, boulders, driftwood & giant-mushroom builds ([Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md), 2026-12-27)

Release CPU readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, commit `43e718cdb`,
`--release`, `live/p5-cpu-readings.log`, `perf-lock.sh exclusive`, load `5.59 -> 4.55`,
`3519–3720 MHz`, `87–88 C`, loaded: indicative; [`docs/plans/logs/0200.md`](../plans/done/logs/0200.md)):

- **`build_classes(1, 4, true)` (`planted::reading::grown_library_build_and_ram`, `108` items, 4 threads):**
  `1,410.23 / 1,398.47 / 1,400.20 ms`, median **`1,400.20 ms` (`1.40 s`, met** `<= 1.5 s` cap even
  under `3.5–3.7 GHz` thermal/load throttling; `18.63 MB` bit-plane `Prefab` + `FarCopy`).
- **All 4 worlds (`planted::reading::phase3_all_worlds_build_and_ram`):** `outdoor = 1,390.6 ms`
  (`18.63 MB`), `mountains = 491.6 ms` (`2.08 MB`), `ruins = 279.3 ms` (`0.12 MB`; `shared_layers`
  median `278.95 ms`), `atoll = 222.5 ms` (`1.07 MB`), combined **`21.89 MB <= 40 MB`**.

## Notre-Dame `5 cm` warm startup and lavapipe goldens ([Plan 0179](../plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), 2026-12-28)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
`Floor` `1920x1080`, `r_full = 32, r_lod = 34`, `perf-lock.sh exclusive`,
[`docs/plans/logs/0179.md`](../plans/done/logs/0179.md)):

- **Warm startup (`< 3.0 s` met):** `warm-parvis-floor` first frame **`2,110 ms`** (`path-floor`
  **`1,803 ms`**, `load_ms = 1,286 ms`: pipelines `43.4 ms`, near chunks `149.6 ms`, near light
  `37.2 ms`, coarse pass `94.0 ms`, far ground `485.9 ms`; `0.83 GB` RSS over 30 frames).
- **Lavapipe goldens (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`, `b0e85f8c5`, `perf-lock.sh shared`):**
  `gpu_notre_dame_golden::north_rose_bounded_rig_golden` (`0.0000 %` diff, `7.58 s < 9.0 s` solo;
  `13.59 s` under shared load), `gpu_hud_golden` (`5/5`, `0.0000 %` diff, `5.26–7.14 s` each), and
  `gpu_shader_portability` (`4/4` including Metal call-graph inlining budget).

## Five-level far clipmap startup `far ground` and lavapipe gate ([Plan 0201](../plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md), [ADR-0142](../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), `b6e97c2f2`, 2026-12-28)

- **Coarsest `L5` `far ground` settle (`--settle-far`, RTX 3080 Laptop, 8 workers, `live/p4-abba/`):**
  `outdoor` **`524–1,052 ms`** (base L3 `395–504 ms`), `notre-dame` **`685–794 ms`** (base L3
  `461–462 ms`), `mountains` **`1,116–1,387 ms`** (base L3 `547–993 ms`) — all **met `<= 3 s`**.
  `ruins` reads `47.0–47.2 s` due to `apps/ruins/src/lib.rs`'s 16-entry `SITE_CACHE_LIMIT` across
  `1,024` regions over `8.2 km` (outside Plan 0201 scope; `cb45e751d` on `main` subsequently
  sharded `SITE_CACHE` to `8,192` regions).
- **Lavapipe goldens (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`, `perf-lock.sh shared`):** `atoll_shore.png`,
  `atoll_overlook.png` (Plan 0201 `liquid.wgsl` `L2..L5` reflection & bed-probe updates) and
  `menu.png` (stale pre-Plan-0201 golden missing Plan 0036's `Weather` settings tab) re-blessed
  and re-verified at `0.0000 %` diff (`<= 10 s` solo).

## Nepal Himalayas DEM decode and lavapipe goldens ([Plan 0203](../plans/done/0203-nepal-himalayas-public-domain-dem-world.md), `f7849e913`, 2026-12-28)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, lavapipe software adapter, commit `f7849e913`):

- **DEM startup decode (`apps/nepal/tests/cpu.rs`, `64`-bit `BitReader::refill`):** `177,726 B`
  `khumbu_dem.bin` (`576 x 576` posts) decodes deterministically in **`< 1 ms`** (`<= 2 ms` budget
  **met**, zero external crates).
- **Lavapipe goldens (`apps/flythrough/tests/gpu_nepal_golden.rs`, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`,
  `320x180`, 5 clip levels + `FarSkirt` + `4,000 m` sky, `perf-lock.sh shared`):** `nepal_tarn.png`,
  `nepal_amadablam.png`, and `nepal_glacier.png` blessed and verified at **`0.0000 %`** diff (`8.0–9.8 s`
  each on quiet lavapipe; `20.9–25.4 s` under 3-lane load `6+`).

## Device-scoped `ShaderCache`, parallel Frame-0 warm-up and non-blocking loading ([Plan 0212](../plans/done/0212-pipeline-cache-frame-0-warm-up-and-clip-priority.md), [ADR-0150](../adrs/0150-device-pipeline-cache-frame-zero-warmup-and-frustum-first-clip-priority.md), over `fde21ba1c`, 2026-12-29)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
Vulkan NVIDIA `615.78.08`, `--release`, `perf-lock.sh exclusive`, load `5.59 -> 7.19`,
`live/p4-{cold,warm,screen,arrival}.{out,err}`, [`docs/plans/logs/0212.md`](../plans/done/logs/0212.md)):

- **Warm `--profile rich` `building the pipelines` (`<= 2.0 s` and `<= 0.10x` cold met):**
  back-to-back `SVET_PIPELINE_CACHE=<tmp>/p4-pc.bin flythrough --headless --source ruins --path ruins --profile rich --frames 1 --adapter NVIDIA --report`:
  - Cold (`pipeline_cache_status: "cold"`): `the frame's 5 in 107 ms`, `the entity set's 26 in 31,869 ms`,
    stage `building the pipelines` **`31,910.4 ms`**, wrote `4,347,807 B` atomically via
    `<file>.<pid>.tmp` + `rename` on the background worker thread.
  - Warm (`pipeline_cache_status: "warm"`): `the frame's 5 in 80 ms`, `the entity set's 26 in 135 ms`,
    stage `building the pipelines` **`160.6 ms`** (**`0.0050x`** cold, **199x faster**), total
    start to `frame 0: submitted` **`3,482 ms`**.
- **Frame-0 handoff gap (`<= 250 ms` met, down from `7.5–10.9 s`) & non-blocking loading:**
  - `gpu_cache` (`5/5` pass on lavapipe `6.08–10.05 s` each + RTX): exact `(0, 0)` Frame-0/1
    `(compute_pipelines_created(), render_pipelines_created())` delta across `ruins` Floor/Rich,
    `cave`, and active-storm + bouncing-lamp rigs (`0` unused passes compiled on `cave`).
  - Headless `sync budget after the pre-roll` -> `frame 0: submitted`: **`222 ms`** cold
    (`36,140 -> 36,362 ms`), **`191 ms`** warm (`3,291 -> 3,482 ms`).
  - `--loading-screen on`: warm `done 1.000000` (`3,506 ms`) -> `frame 0: submitted` (`3,538 ms`)
    = **`32 ms`**, `1,268 ms` total device-ready to last loading frame (`31` frames, `p50 30.2 ms`,
    `28/30` frames `25–43 ms`, `p95 104.7 ms` from small `N = 30` with `207.7 ms` final `far sun
    term` drain; Phase 2's `1,754`-frame run measured `p50 26.7 ms, p95 27.4 ms <= 40 ms`).
- **Steady-state VRAM (`+0 B` met):** `frame targets` **`636,628,188 B`** (`636.6 MB`, matching
  pre-Plan-0212 Rich `ruins`), `mirror` **`3,489,449,536 B`** allocated.
- **Post-Plan-0110 `P_LIGHT_RICH*`, probe & `P_TEMPORAL_FADING` pre-warm ([Plan 0110](../plans/done/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md), `53de14cc7`, 2026-12-30):**
  scoping `enable f16;` strictly to `bloom.wgsl` ([ADR-0088](../adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md)) and adding `P_LIGHT_RICH*`, probe passes and `P_TEMPORAL_FADING` (`9` passes on `cave`, `32` on `ruins`) to worker `Frame::prepare_startup` holds warm `ShaderCache` `building the pipelines` at **`105.9 ms`** (`cave` Floor), **`100.4 ms`** (`cave` Rich) and **`192.9 ms`** (`ruins` Floor, vs `29.2–42.0 s` empty-cache cold, `0.0046x <= 0.10x`), with `0` lazy compiles on live `Floor -> High -> Rich` profile switches.

## Unpacked split DWARF, zlib skeleton sections & soft `target/` budget ([Plan 0213](../plans/done/0213-lean-lane-bootstrap-target-budget-and-sparse-docs.md), over `0f2d0be35`, 2026-12-30)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, 16 threads, 30 GiB, `mold` + `clang`,
`sccache 0.21.0` at `20 GiB`, [`docs/plans/logs/0213.md`](../plans/done/logs/0213.md)):

- **Linked Linux debug test binary sizes (`>= 40 %` shrink met):**
  - Bare `-C split-debuginfo=unpacked` under `[profile.dev]` `debug = "line-tables-only"` moved
    `.debug_info` (`7.86 -> 1.73 MB`, `-78 %`) and `.debug_str` (`12.04 -> 2.81 MB`, `-77 %`) to
    `.dwo` sidecars while leaving uncompressed skeleton `.debug_line` (`6.37 MB`) and
    `.debug_ranges` (`3.58 MB`) in the ELF (`59.03 -> 44.72 MB`, `-24.2 %`); adding
    `-C link-arg=-Wl,--compress-debug-sections=zlib` (owner pick; `zstd` rejected because libstd
    `backtrace` only decompresses `ELFCOMPRESS_ZLIB`) shrinks:
    - `svet_world` unit test binary: `20,111,888 -> 6,917,328 B` (**`-65.6 %`**, `-64.0 %` vs
      non-incremental `19,230,896 B`).
    - `svet_render` unit test binary: `59,029,552 -> 32,045,160 B` (**`-45.7 %`**, `-39.6 %` vs
      non-incremental `53,027,200 B`).
    - `flythrough::cpu` test binary: `108,187,552 -> 55,538,824 B` (**`-48.7 %`**).
- **`sccache` & backtraces:** `0` non-cacheable compilations across `211` executed `rustc` units;
  `[profile.debugging]` preserves `DW_TAG_formal_parameter` local-variable DWARF; `RUST_BACKTRACE=1`
  preserves `file:line` panic frames.
- **Sparse `scripts/lane.sh new` checkout & single-track `target/` steady state (`d5a8bb041`):**
  - Sparse `plan-*` worktree (`git sparse-checkout set --no-cone '/*' '!/docs/plans/done/' '!/docs/reviews/' '!/docs/images/' '!/site/'` after migrating `168` closed logs to `docs/plans/done/logs/`) skips **`491` tracked files (`23,881,588 B`, `23.88 MB` / `22.78 MiB`)**, dropping tracked `docs/` on disk from `26,396,983 B` (`26.40 MB`) to **`3,242,250 B` (`3.24 MB`, `-87.7 %`)** and seeding all `8` unchanged `target/guests/*.wasm` artifacts in `< 10 ms`.
  - Fresh `lane.sh new` + `lane.sh phase` + `lane.sh tip` cycle on a single-track engine crate (`crates/svet-sim`, compiling `12` workspace packages including `svet-render`, `flythrough`, `svet-editor`, `castle`, `notre-dame`, `svet-tester`, doctests, sole tests and `cargo doc --no-deps`): total `target/` reads **`3.51 GiB` (`3,765,776,183 B`, `3.77 GB` — met `~3–7 GB`, down from `28–43 GB`)** with **`0` `wasmtime`/`cranelift` artifacts** compiled.
  - `node scripts/ci-cheap.mjs --no-cargo` passes all **`23/23` steps in `2.2 s` (`< 2.5 s` met)** in both full and sparse `plan-*` worktrees.
- **Close gate (`f82d82968`, `perf-lock.sh exclusive`, `SVET_GATE_OK=1 SVET_REQUIRE_SOFTWARE_ADAPTER=1`, Ryzen 9 5900HS uncapped, quiet start `load 0.14 -> 2.68`, CPU `50 -> 88 C`):**
  `cargo nextest run --workspace --profile gate` passed **`2,929 / 2,929`** (`189` skipped) in **`1,841.7 s`** (`89.3 min` serial; `108` pre-existing tests `> 10 s`, `+0` tests added by Plan 0213; over the `19 min` line from `+635` tests added across Plans `0166`–`0212` since `989079bb`'s `1,109.8 s` at `2,294` tests); `--sole --since main` passed **`7/7`** in `71.2 s`; `lane-run.sh` soft `16 GiB` budget pruned **`6.77 GiB` (`6,930 MiB`)** and **`4.09 GiB` (`4,192 MiB`)** of superseded duplicate hashes on root `target/`; full `ci-cheap.mjs` (`24/24` in `39.1 s`), `clippy`, doctests, `fmt`, and `cargo deny check` exited `0`.

## Shared `LIGHT_MODULES` `ShaderModule`, walk-free non-walking passes, and bare `Frame::new` `VolumetricQuality::Off` ([Plan 0218](../plans/done/0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md), `b59c0dde6`, 2026-12-31)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB &
Mesa `26.2.5` llvmpipe LLVM `23.1.3`, commit `b59c0dde6`,
[`docs/plans/logs/0218.md`](../plans/done/logs/0218.md)):

- **Pipeline & WGSL module cuts (`gpu_frame`, `gpu_shader_portability`):**
  - All `9` `LIGHT_MODULES` specialization variants (`P_LIGHT*`) share **`1`** `wgpu::ShaderModule`
    (**`8` saved Naga/driver module parses**, atomic swap preserved across `Frame::reload_shaders`).
  - Non-walking passes `P_WATER_WAVE`, `P_FALL_MAP_CLOSE`, `P_FALL_MAP_SCATTER`, and `P_PROBE_BLEND`
    link `(WALK_WGSL, MIRROR_WGSL) == (false, false)` after splitting walking entry points into
    `water_bathy.wgsl`, `fall_map_trace.wgsl`, and `probe_trace.wgsl`.
  - Bare `Frame::new` defaults to `VolumetricQuality::Off` (`0 B` froxel targets, `0` froxel
    pipeline compiles/dispatches on bare `gpu_*` test frames; `RenderSettings::default()` stays
    `Medium` and discrete profiles are unchanged).
  - `BindCache::KEEP = 64` + `far_sun` `BindCache::io_at` hold `(0, 0)` `(bind_groups_built,
    views_built)` recreations across `16`-frame intermittent pass idle gaps (`sky`, `subvoxel`,
    `fall_map`, `far_sun`).

## Small-residency `--settled-start`, `DeviceHealth`, `LightHooks` constant-folding & close gate ([Plan 0220](../plans/done/0220-small-residency-settle-device-lost-and-knob-cleanup.md), `b724b3bae`, 2026-12-31)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, `4.68 GHz` uncapped, Mesa `26.2.5`
llvmpipe LLVM `23.1.3` + NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, commit `b724b3bae`,
[`docs/plans/done/logs/0220.md`](../plans/done/logs/0220.md)):

- **Small-residency lavapipe `--settled-start` (`< 15 s` met, down from `150 s` `120 s` pre-roll cap + `30 s` settle stall):**
  - `--source outdoor --residency 2,2 --render 320x180 --frames 2 --settled-start` (`--release`, `shared` lock, load `4.24`): process wall **`14.855 s`**, frame 0 submitted at **`14,114 ms`**, pre-roll **`662 ms`** (`4` steps, `27` chunks baked), settle **`152 ms`** (`33 full, 0 lod chunks, 0 jobs, 0 to refine, 0 provisional`).
  - `--source outdoor --residency 3,4 --near 2 --render 320x180 --frames 2 --settled-start` (`--release`, `shared` lock, load `4.24`): frame 0 submitted at **`14,980 ms`**, pre-roll **`991 ms`** (`7` steps, `98` chunks baked), settle **`146 ms`** (`123 full, 134 lod chunks, 0 jobs, 0 to refine, 0 provisional`); intermediate `r_full = 6..=8` (`MIN_R_FULL = 6`) also filters outer `ReachMode::Full` reach-crossing chunks in `pre_roll_near_chunks`.
- **Close gate & area soak (`perf-lock.sh exclusive` in `<= 20 min` holds, `12 jobs / 16G`):**
  - Workspace `gate` (`2,978` tests across CPU `190.9 s` + 3 GPU holds `1,037.3 s`, `812.7 s`, `312.2 s`, `load 2.45..9.30` + post-fix `gpu_frame`/`gpu_golden`/`gpu_still` `45/45` in `188.4 s`): **`2,978 / 2,978` PASS**; all newly added Plan 0220 gate tests `< 10 s` on lavapipe (`device_health` `6.83 s` & `0.125 s` 4-thread readback sync, `compose_tests` `1.09 s`, `equality` `0.52–1.59 s`).
  - `--sole --since 31a121db6`: **`7 / 7` PASS** (`81.6 s`).
  - Area soak (`gpu_still`, `gpu_path::the_ruins_path_run_writes_its_report`, `gpu_bake`, `gpu_shutdown`, `gpu_frame`, `gpu_sun`): **`18 / 18` PASS** (`202.5 s` lavapipe + `65.5 s` RTX `the_pipeline_cache_pays_on_a_hardware_adapter`), clearing overnight soak #6 and soak #9.
- **Knob & WGSL cuts (`scripts/budgets.json`, `scripts/loc.mjs`):** `flythrough flags` lowered `-11` (`164 -> 153`, `cli/mod.rs` `836 < 900` lines), `render settings rows` lowered `-1` (`73 -> 72`, `mark_colors` moved to app layer), `-100` net WGSL lines (`-16` uniform branches removed from non-`test-support` pipelines via `ENABLE_LIGHT_HOOKS = false` + 4 deleted `LightHooks` arms), `0` `apps/*` deps in `svet-script-wasm`, and `docs/backlog.md <= 3,000` words enforced in `check-nfr-words.mjs`.
