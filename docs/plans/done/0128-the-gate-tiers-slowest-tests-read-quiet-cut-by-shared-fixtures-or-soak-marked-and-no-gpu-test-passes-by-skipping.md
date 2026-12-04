# 0128: The gate tier's slowest tests: read quiet, cut by shared fixtures and smaller scenes or soak-marked, and no GPU test passes by skipping

> **Status:** done, closed 2026-12-04 (v0.95.0): no GPU test passes by skipping in any tier
> `test-changed.mjs` runs, the CPU tests that timed out under load are cut by a disk fixture or a
> skipped build, the GPU tests over the line share a frame, split or take a `sole:` mark, and the
> sky anchor's floor is 1/16 (the owner's pick; ADR-0081's Outcome); the gate's undisturbed
> close reading is in `docs/nfr/07-startup-and-build.md` (approved by the owner, 2026-12-03,
> backlog review Q1 (a)). Drafted 2026-12-03 by the backlog review.
> **Created:** 2026-12-03, from the backlog's "The gate tier's slowest tests, cut or
> soak-marked" (owner, 2026-12-02), "The gate tier's tests over the 10 s line, and its wall
> time", "`replay::a_save_leaves_no_tmp_...` times out under load", "GPU tests skip as passes
> outside CI" (`docs/reviews/2026-12-02-codebase-health.md` section 4), "The soak tier's two
> open readings", and the test items of Plans 0071, 0097, 0112, 0121 and 0122's leftovers.
> **Milestone:** cross-cutting (tooling, M7). No engine code changes.
> **Related ADRs:** none (the tier rules are `.config/nextest.toml`'s and `docs/nfr.md` section
> 7's; this plan applies them).
> **Runs:** after Plan 0125 merges (it renames most of the files below), as a lane that touches
> tests, test support and scripts only. Proposed slot: beside the world-write ADR and Plan
> 0126, before Plan 0124; its quiet readings take the GPU lock with nothing else building.
> Drafted on pre-0125 code (main `77d4f7f4`); names follow Plan 0125's post-merge forms.

## TL;DR

A gate tier takes 1188 to 1311 s at lane load against the 19 min line, 98 tests sit over the
10 s line, and five CPU tests time out at the quick tier's 30 s kill whenever two lanes build
(the castle structure tests, the castle spider, the replay save, the grown items' tests). This
plan first makes the GPU tiers honest (a GPU test that finds no lavapipe fails outside CI too),
then reads the top tests quiet, then cuts each one whose cost is its setup (a smaller world,
fewer frames, one `Frame` across a test's arms, a fixture cached on disk) and soak-marks the
rest over the line. The first thing seen: `node scripts/test-changed.mjs --profile gpu` exits
non-zero on a machine with lavapipe hidden, where today it prints green.

## Context & problem

- **The numbers.** `node scripts/test-times.mjs` on Plan 0117's tip gate: 1681 tests, 48.7 min
  serial, 98 over 10 s holding 23.9 min (top: `gpu_sun` `an_absent_chunk_is_sky_to_the_sun`
  48.1 s, `gpu_walk` 38.6 s, `gpu_settings_rows` 31.6 s). Quiet, the gate read 849.9 s at Plan
  0087's close (`docs/nfr/07-startup-and-build.md`); every gate since was read loaded.
- **The timeouts.** At loads of 15 to 33 the quick tier kills, at 30 s,
  `run::structure_tests::the_castle_world_maps_the_structures` and
  `the_spider_builds_on_every_source_castle` (5 to 7 s alone; Plans 0071, 0121 and 0122's logs),
  `replay::a_save_leaves_no_tmp_and_a_cut_save_keeps_its_whole_entries` (5 to 12 s alone),
  and three of Plan 0122's grown-item tests (`a_giant_is_one_piece` and its siblings in
  `apps/flythrough/tests/planted.rs` and `outdoor.rs`, 6 to 9 s alone, 24 to 29 s in the gate).
  `scene::budget_matches_the_apps_arithmetic` read 11.6 s in Plan 0071's close gate, 4.5 s
  alone, against a stated under 1 s.
- **Why sharing is not a `OnceLock`.** nextest runs each test in its own process, so a fixture
  built once per binary is built once per test. A shared build is either a smaller build, a
  table that needs no build (two castle tests need only the castle's material table, which
  `setup::world_table(&args, &setup::materials(&args))` gives without building the castle),
  one test holding several claims, or a fixture cached on disk under `target/` keyed by the
  hash of its inputs.
- **Green by skipping.** `test_support::missing()` (`crates/svet-render/src/test_support.rs`)
  prints "skipped" and returns unless `SVET_REQUIRE_SOFTWARE_ADAPTER=1`. CI and `soak.yml` set
  it; `scripts/test-changed.mjs` and the documented gate command do not, so a run with lavapipe
  hidden is a green GPU tier that tested nothing (about 625 sites). `gpu_path.rs` and
  `gpu_frame_waits.rs` spawn the fly-through and do not check at all.
- **Two soak tests that may no longer test their claim** (chore-soak, 2026-11-30):
  `gpu_sun`'s `a_far_staircase_keeps_its_history` reads its "stair rules off" arm equal to "on"
  (0.0004) and asserts only "on"; `gpu_exposure`'s vein pose meters -11.07 EV lamp off, below
  `max`'s clamp, not the documented about -4.9.

## Decision

Truth first, then time. No claim is weakened to save time: a test either keeps its assertions
on a cheaper setup, or moves to the soak tier with its claim intact (a CPU test over the line
stays in the gate, for the Windows arm, unless the owner says otherwise). We rejected **raising
the quick tier's 30 s kill** (the timeout is the signal; `.config/nextest.toml` says the fix is
the mark) and **a fourth lavapipe thread** before the quiet reading (at three, one test slowed
3x; the owner's question stays open with the reading in hand).

## Implementation phases

### Phase 1: no GPU test passes by skipping
- **Owner skill:** dev
- **What:** `scripts/test-changed.mjs` sets `SVET_REQUIRE_SOFTWARE_ADAPTER=1` for `--profile gpu`
  and `--profile gate` unless `--allow-skip` is passed; `docs/development.md` and `CLAUDE.md`'s
  gate command name it; the two spawning tests (`gpu_path.rs`, `gpu_frame_waits.rs`) call one
  helper in their support module that fails the same way when no software adapter is found.
- **Files touched:** `scripts/test-changed.mjs`, its test file, `apps/flythrough/tests/support/mod.rs`,
  `apps/flythrough/tests/gpu_path.rs`, `apps/flythrough/tests/gpu_frame_waits.rs`,
  `docs/development.md`.
- **Done when:** with `VK_ICD_FILENAMES` pointed at a missing file,
  `node scripts/test-changed.mjs --profile gpu --binaries gpu_one_frame` exits non-zero and names
  the test, and with `--allow-skip` exits 0; `gpu_path` run the same way fails (each under 10 s);
  the script's self-test covers both.

### Phase 1b: the other spawning tests (Amended 2026-12-03, orchestrator)
- **Owner skill:** dev
- **What:** Phase 1 found five more test files that spawn the fly-through and still pass by
  skipping on the child's "no adapter" message: `gpu_loading`, `gpu_still` (three sites with no
  variable check), `gpu_shutdown`, `gpu_outdoor` and `gpu_profiler`. Each calls the support
  module's `has_software_adapter()` before it spawns, as `gpu_path` and `gpu_frame_waits` do, and
  the old skip on the child's message goes. Headless `--adapter`'s silent fallback is Plan 0130
  Phase 4's; this phase does not wait for it, because the helper checks before the spawn.
- **Files touched:** `apps/flythrough/tests/{gpu_loading,gpu_still,gpu_shutdown,gpu_outdoor,gpu_profiler}.rs`
  (or wherever those binaries live), their support module if a binary has its own.
- **Done when:** `grep` finds no skip on a child's "no adapter" message in `apps/*/tests/`; with
  `VK_ICD_FILENAMES` pointed at a missing file and the variable set, each of the five binaries
  fails (each under 10 s); with lavapipe present each passes, no assertion changed.

### Phase 2: the quiet reading
- **Owner skill:** dev
- **What:** one gate run on the tip after Phase 1, `--status-level pass`, under the perf lock
  with `quiet-gate.sh` passing (load under 2, no lane building, the CPU not capped), tee'd to a
  log; `node scripts/test-times.mjs` on it; then each of the top 25 and the six CPU tests named
  above alone. A table in the readings log: test, tier time, alone time, its cost (world build,
  `Frame::new` and its compile, frames stepped, a spawned child), and the proposed cut.
- **Files touched:** `docs/plans/logs/0128.md`.
- **Done when:** the table exists with every row's cost attributed; the gate's wall time and
  the 1-minute load are recorded beside Plan 0087's 849.9 s.

### Phase 3: the CPU tests that time out under load
- **Owner skill:** dev
- **What:** by the Phase 2 table. Expected cuts (each confirmed by the table first):
  - the two castle structure tests that need only the table take `world_table` without the
    build; the castle spider builds a smaller castle or shares a disk-cached build;
  - the replay tests record one dig session into a disk-cached fixture (keyed by the hash of
    the binary's dig inputs) and each test cuts its own copy;
  - the grown-item tests share a disk-cached grown set (keyed by the rows' hash), or fold
    claims on one build into one test;
  - `budget_matches_the_apps_arithmetic` checks the arithmetic on three small worlds whose
    expected figures it computes;
  - `the_vines_are_the_same_in_any_chunk_order` on fewer chunks if its claim holds there.
  The cache lives under `target/test-fixtures/`, is rebuilt when its key changes, and a test
  never passes on a stale one (the key holds every input).
- **Files touched:** `apps/flythrough/src/run/structure_tests.rs`, `apps/flythrough/tests/replay.rs`,
  `apps/flythrough/tests/planted.rs`, `apps/flythrough/tests/outdoor.rs`,
  `apps/flythrough/src/scene.rs` (its test), `apps/flythrough/tests/support/` (the cache helper).
- **Done when:** each named test reads under 5 s alone, quiet; a quick tier run with a second
  build running beside it (load above 15) kills none of them; every assertion of every changed
  test is unchanged (the diff touches setup only), and a fixture whose key input changes is
  rebuilt (a CPU test of the helper, under 1 s).

### Phase 4: the GPU tests over the line
- **Owner skill:** dev
- **What:** by the table: one `Frame` across a test's arms where the arms differ in settings
  only (`Frame::new` on lavapipe is 2.4 to 2.8 s, mostly the light pass's compile); fewer frames
  where a test's claim is reached earlier (read, not guessed); then `#[ignore = "soak"]` for the
  rest over 10 s quiet, or `sole: <mechanism>` where the test is its mechanism's only gate test.
  `gpu_loading::a_pre_roll_boxed_at_zero_ends_at_the_near_chunks` takes the soak mark if it
  reads over the line (its CPU twin holds the claim);
  `gpu_frame::the_passes_built_on_four_threads_are_the_passes_built_on_one` has no twin and
  stays.
- **Files touched:** the `tests/gpu_*.rs` files the table names, in `crates/svet-render` and
  `apps/flythrough`.
- **Done when:** `node scripts/test-times.mjs` on a quiet gate after this phase names no gate
  test over 10 s that the table did not keep with a reason; `node scripts/check-test-tiers.mjs`
  exits 0.

### Phase 5: the two soak tests' claims
- **Owner skill:** dev
- **What:** `a_far_staircase_keeps_its_history` asserts that "off" differs from "on" by the
  margin the stair rules make, at a pose where they do (find one; if none exists under light
  history, say so and remove the arm with the claim stated in the log); the vein pose in
  `gpu_exposure` is re-chosen to meter inside `max`'s range, or its documented figure and claim
  follow what it now tests.
- **Files touched:** `crates/svet-render/tests/gpu_sun/history.rs`, `crates/svet-render/tests/gpu_exposure.rs`.
- **Done when:** each test fails with the mechanism it guards turned off (a bite run, recorded
  in the log) and passes with it on; both stay soak-marked.

> **Amended 2026-12-03 (orchestrator): two more soak tests from Phase 1b's runs.**
> - `gpu_outdoor`'s `a_source_switch_leaves_nothing_behind` and `..._in_60_frames` fail at
>   `gpu_outdoor.rs:108`: the switch now lands on `ruins` (after `outdoor` in the source list
>   since Plan 0114 Phase 1, 16b696bb) while the test expects `cave`. The claim is "a switch
>   leaves nothing of the old source behind", not the list's order: the test names its target
>   source explicitly (cave, as written) rather than stepping the list, so a new source cannot
>   break it again. No scene changes.
> - `ceiling::the_shade_under_the_canopy_keeps_the_anchor` failed once at `ceiling.rs:276`
>   (ceiling -3.60 against c_a -4.34) at load ~30. Read it alone, quiet; if it passes alone,
>   say what load does to it (frames stepped against a wall clock, or a settle count) and make
>   it hold under load without loosening its margin; if it fails alone, it is a regression:
>   bisect to the commit and stop for the architect.
> - **Done when (added):** both source-switch tests and the ceiling test pass with lavapipe;
>   the source-switch test fails with the old-source cleanup disabled (a bite run, logged).

> **Amended 2026-12-03 (orchestrator, architect's call): the staircase and the canopy, after
> Phase 5's readings** (`logs/0128.md`, Phase 5; a1c9ad2f).
> - **Staircase:** no pose of 13 makes the stair rules change the counts (the still camera's
>   own-pixel tap skips the material and normal tests; tread and riser normals agree at the far
>   normal's full weight). The test is rewritten around what `no_stair` still changes, the key
>   and sky ray lift (as `reading::a_thin_far_wall_does_not_leak` compares it): its claim names
>   the lift, and it fails with the lift disabled (a bite run, logged). Soak-marked as before.
> - **Canopy:** `the_shade_under_the_canopy_keeps_the_anchor` fails deterministically from
>   `6e4cfba7` (Plan 0116 Phase 1 moved the outdoor trees), not from a mechanism: its W2 poses
>   are fixed coordinates in a forest that now grows elsewhere. The W2 shade pose and the 1 %-sky
>   pose are re-derived in the current forest by the same criteria W2 chose them (the log
>   states them and shows the search), the bars unchanged; the scene is not edited. The new
>   poses' stills go to the owner at the next window, beside the old ones from the W2 log.
> - **Done when (added):** the staircase test fails with the lift off and passes with it on;
>   the canopy test passes at the new poses and fails with the anchor disabled (a bite run).

> **Amended 2026-12-03 (owner): the canopy is the sky anchor's floor, judged at a window.**
> Phase 5's search (20fff89b) found no single re-derived pose: 252 shade candidates, only 62
> over `F_floor` = 1/8, and Plan 0097's own rule on the current forest gives 1/16, so deep forest
> shade likely reads too bright again (W2's complaint). The owner judges 1/8 against 1/16 at
> tonight's window. Before it: a fly-through flag `--sky-anchor-floor F` (the
> `AutoExposure::sky_anchor_floor` value; default the current 1/8), named in the mode banner,
> with a CPU parse-and-banner test and its `docs/flythrough.md` row; and the stills of the old
> shade pose under both values. After the window: the pick becomes ADR-0081's default (an
> Outcome note on the ADR by the architect at the close), and the canopy test holds at its
> **old** poses under the picked value; if the owner keeps 1/8, the test moves to the nearest
> candidate over 1/8 (`[364.5, 684.5, 571.4]`) with the thin margin stated in its doc. Also:
> `check-test-clocks` fails on this branch (`scripts/test-clocks-allow.txt:28`, the bake-thread
> row of `gpu_shutdown.rs`, lost its site in Phase 1b's edit): the row follows the site.

> **Amended 2026-12-03 (owner): the pick is 1/16.** At the window (`plan-0126`'s
> `live/session-ore.log`, runs 14-15, 21:23) the owner picked `--sky-anchor-floor 0.0625`: "1/16
> I think. Not much difference really. Looks ok." `AutoExposure::sky_anchor_floor`'s default
> becomes 1/16; the canopy test holds at its **old** W2 poses under it, bars unchanged, and
> fails with the anchor disabled (a bite run); goldens and pins the default moves are re-blessed
> on lavapipe with before/after in the log; ADR-0081 gains an Outcome note at the close (the
> architect's). The flag stays a setting.

### Phase 6: the gate at the tip
- **Owner skill:** dev
- **What:** the gate tier, quiet, at the tip; `docs/nfr/07-startup-and-build.md` gets the
  reading.
- **Files touched:** `docs/nfr/07-startup-and-build.md`, `docs/plans/logs/0128.md`.
- **Done when:** the wall time is recorded with its load; it is under 849.9 s or the log says
  which tests hold the difference.

## Budgets

`docs/nfr.md` section 7: the gate's wall time (19 min line) and the 10 s soak line. Measured at
Phases 2 and 6, quiet, on the dev box, by `test-times.mjs`.

## Risks & open questions

- **A disk cache that hides a change:** the key must hold every input (source code paths the
  build reads are not inputs a hash sees). The helper keys on the build's own output version
  constant plus its parameters, and a test asserts a changed parameter misses.
- **Soak marks move coverage to the weekly run.** Each mark names the claim; the table says
  which mechanism leaves the gate.
- **Three lavapipe threads:** the owner's question; this plan reads it only if he asks.

## What this plan does NOT do

- The gate-sized forms of soak-born rigs that Plans 0098 to 0106 owe (the backlog's
  close-review leftovers); a test-net plan of its own if the owner wants them.
- One GPU test binary (the backlog's "Builds write less").
- Any engine change.

## Implementation log

> Written by `dev`. Readings and resume notes go to [the readings log](../logs/0128.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: no GPU test passes by skipping | dev | done | 16102b15 |
| 1b: the other spawning tests | dev | done | 12b41644 |
| 2: the quiet reading | dev | done: gate 1030.6 s at load 1.94, 65 over 10 s; table of 28 in the readings log | 45ab02dd |
| 3: the CPU tests that time out | dev | done: the named tests 0.015 to 1.96 s alone (loaded); two loaded quick tiers 535 of 535 | 049eb237 |
| 4: the GPU tests over the line | dev | done: 5 tests share a frame, 3 split (quiet alone 4.6 to 9.2 s), 3 `sole:`; `gpu_shutdown`'s children on lavapipe | committed with this row |
| 5: the two soak tests' claims | dev | done: exposure, source switch, staircase; the canopy at the old poses under the floor's default 1/16 | 1eac22c8, a1c9ad2f, 20fff89b, 13a49ddc, 7ca07ad6 |
| 6: the gate at the tip | dev | done: main (v0.94.0) merged at 89c957d7; gate 1835 of 1835 passed, 1076.1 s, quiet at the start (load 1.91) but a lane building mid-run; over 849.9 s, the log names what holds it; no GPU test over 10 s alone | committed with this row |

### Notes

- Phase 1: `test-changed.mjs` sets `SVET_REQUIRE_SOFTWARE_ADAPTER=1` for the soak and full
  tiers too, not only gpu and gate (every tier that runs GPU tests).
- Phase 1: `CLAUDE.md`'s gate command is not edited here: it lives in the local `.claude/`
  repo, outside the lane's worktree; owed to the orchestrator.
- Phase 3: `apps/flythrough/src/trees.rs`, outside the phase's files, gains
  `ForestSource::woods_built` (`woods` split at its build) so a cached set feeds the source.
- Phase 3: the cache helper is two files, `tests/support/fixtures.rs` and
  `tests/support/grown_set.rs`; its two tests live in `grown_set.rs` (the `planted` binary),
  not in `planted.rs`, which would pass the 2000-line cap.
- Phase 3: `budget_matches_the_apps_arithmetic` is split into one test per world (the cave's,
  `_castle`, `_showcase`), not cut to three small worlds with computed figures; the
  `OLD_BUDGETS` pins stay.
- Phase 3: the vines' order test runs over 18 chunks of the 32 and asserts that count.
- Phase 3: the alone readings are loaded (load 7 to 10.5, plan 0124's lane beside), not quiet.
- Phase 3: a cold cache key still pays the build in the first test that asks, the others
  waiting on its lock (the giant 15.3 s at load 13.6 to 21.0 in the quick tier).
- Phase 3: Phase 2's other proposed CPU cuts are not taken: `determinism::biomes_vector`
  and `castle_vector`, `path::the_castle_path_flies_in_air` (outside the phase's files), and
  `structure_tests`' `the_ghost_is_a_coarse_copy_in_its_frame` and
  `the_built_castle_has_an_icon` (not named by the phase).
- Phase 1: `gpu_path` and `gpu_frame_waits` are soak-marked, so the gpu tier selects neither;
  their done-when run is `cargo nextest run --run-ignored only` with the variable set, as the
  script sets it. Their helper asks for lavapipe in the test's own process before the spawn;
  the child-stderr "no adapter" skip in both is removed.
- Phase 1, followup: five more spawning test files keep the child-stderr skip (readings log,
  Phase 1); with lavapipe hidden their children fall back to another adapter.
- Phase 1b: the gpu runs used a `--features profiler` build for all five binaries (one build
  for `gpu_profiler`, whose binary needs the feature), not `test-changed.mjs --profile gpu`'s
  featureless build.
- Phase 1b: `gpu_shutdown`'s spawned runs pass no `--adapter llvmpipe` (the child takes the
  default adapter); the helper now asks for lavapipe before them all the same.
- Phase 1b, followup: `gpu_outdoor`'s `a_source_switch_leaves_nothing_behind` and
  `..._in_60_frames` (soak) fail with lavapipe present: the switch from outdoor goes to ruins,
  the assertion names cave (the source list since 16b696bb). Not changed here.
- Phase 1b, followup: `gpu_outdoor`'s `ceiling::the_shade_under_the_canopy_keeps_the_anchor`
  (soak, in-process, not touched) failed in the same run.
- Phase 5 ran before Phases 2 to 4 (they wait for a quiet machine; the phases are
  independent).
- Phase 5: `gpu_exposure.rs` is `apps/flythrough/tests/gpu_exposure.rs`, not the plan's
  `crates/svet-render/tests/`.
- Phase 5: the source-switch tests name the cave through a new fly-through flag,
  `--switch-to` (`apps/flythrough/src/cli/{mod,outdoor,parse}.rs`, `run/switch.rs` with a unit
  test, `docs/flythrough.md`): files outside the phase's list.
- Phase 5: `gpu_exposure.rs` gains `reading::vein_meter`.
- Phase 5, unmet: `a_far_staircase_keeps_its_history` has no pose found where the stair rules
  change the history counts (readings log, Phase 5: off and on equal at every pose, speed and
  a two-material staircase); its "off" arm is removed (the phase's fallback) and the test
  fails with neither the stair rules off nor the still camera's own-pixel rule off.
  Superseded under the amendment of 2026-12-03 (4504f765): the test reads the key ray's lift.
- Phase 5 (amendment 4504f765): the staircase test sets `KeyFar::Ray` and the sun 60 degrees up
  behind the staircase; under the default `KeyFar::Column` the store answers a face at the far
  normal's full weight with no key ray, and the lift read equal off and on at every pose tried
  (readings log). `far_run` takes the far source; the sky rays' lift is not read (`far_run`
  casts no sky ray).
- Phase 5, followup: `reading::a_thin_far_wall_does_not_leak` runs under the default far
  source, where the lift acts on no key ray; its off and on arms compare nothing.
- Phase 5: `ceiling.rs` gains `reading::the_w2_poses_in_the_forest`, the pose search.
- Phase 5, unmet: `ceiling::the_shade_under_the_canopy_keeps_the_anchor` fails alone at load
  2.61 with the same numbers as at load ~30 (ceiling -3.6026 against c_a -4.3399); first
  failing commit `6e4cfba7` (Plan 0116 Phase 1, the classic trees moved onto a scatter
  layer); the test is unchanged, stopped for the architect. The quiet gate timed out (900 s)
  before that read.
- Phase 5, unmet (amendment 4504f765): the canopy's poses are not re-derived and the test is
  unchanged. By W2's criteria (no sky in view facing -x at pitch -30, the old eye height over
  the ground) 252 eyes of the current forest qualify as the shade spot, the old pose among
  them (floor 0.1020); their floor shares' median is 0.0941 and 62 of 252 reach `F_floor`
  1/8, so the criteria do not pick a pose and the bar passes or fails by which one is taken
  (readings log). Stopped for the architect.
- Phase 5, observed: `check-test-clocks.mjs` exits 1 on `scripts/test-clocks-allow.txt:28`
  (`gpu_shutdown.rs`'s bake-thread row, its site gone); not changed here.
- Phase 5 (amendment eedce7ba): `--sky-anchor-floor X|off`, its banner words, its CPU test
  (`the_sky_anchor_floor_reaches_the_run`) and its `docs/flythrough.md` row were already on the
  branch; no code changed. It takes decimals only (`0.0625`), not `1/16`.
- Phase 5 (amendment eedce7ba): the allow-list's `gpu_shutdown.rs` row is removed, not moved.
  Its site is unchanged, but rule 3 no longer reports it: Phase 1b's `mod support;` makes the
  file reach `tests/support/queue.rs`, which names `wait_bake_step`, so the file counts as
  waiting on steps though its test does not.
- Phase 5 (amendment b53fc86f): no golden or pin moved under 1/16 (all 13 re-blessed files
  byte-identical, none committed); three soak tests fail before and after alike, not this
  change: `flicker::a_fresh_hole_holds_its_value_until_its_light_lands`,
  `the_forest_after_a_turn`, `gpu_wobble::the_far_moves_no_worse_than_the_before` (readings log).
- Phase 5 (amendment b53fc86f): the before arms ran in one lock hold of 27.3 min, over the
  lane's 25 min line; the after arms in two holds.
- Phase 4: three tests are split in two, each arm's assertions as written, not cut by a shared
  frame (the arms differ in world or pose, not in settings): `dark_cave_golden_...` (the
  ore-dark arm is `the_dark_cave_is_black_with_the_ore_dark`), `gpu_sun`'s
  `a_closed_box_takes_no_sky_light` (`a_far_closed_box_...`) and
  `an_absent_chunk_is_sky_to_the_sun` (`a_synced_air_chunk_is_sky_to_the_sun`).
- Phase 4: `apps/flythrough/tests/support/bake.rs`, outside the phase's files, gains
  `rig_with` (`rig_on` with the caller's frame).
- Phase 4: `gpu_entities` (three tests) and `gpu_sun` (two) are not in Phase 2's table: they
  are ranks 26 to 65 of its gate, read alone here; four read over 10 s quiet and are cut.
- Phase 4: `gpu_shutdown`'s `headless_run` passes `--adapter llvmpipe`; its children ran on
  the RTX (Phase 2's 34.6 s in the gate). On lavapipe the quitting test reads 5.96 s quiet.
- Phase 4, unmet as stated: the done-when's quiet gate is Phase 6's run; the phase's own gpu
  tier ran loaded (load 6 to 13) and names 13 non-sole tests at 10.0 to 12.4 s, each under
  10 s alone (readings log, Phase 4).
- Phase 4: the three `sole:` marks (`fsr_follows_the_eyes_moving_exposure`,
  `a_benchmark_warms_up_from_the_first_world_frame`,
  `a_source_switch_shows_the_loading_frames_before_the_new_world`) were not re-read quiet
  after the mark; their quiet figures are Phase 2's (12.4 to 12.8 s).
- Phase 2: the gate read 1030.6 s (1820 run, load 1.94 at the start, 3.07 at the end) against
  Plan 0087's 849.9 s (1363 run); the alone runs are 28 tests (the top 25 hold three of the
  plan's six CPU tests), read in two passes, one `quiet_wait` per pass; the CPU read 91C at
  each pass's end.
- Phase 2, observed: `gpu_shutdown`'s spawned children name no `--adapter` and run on the
  RTX here (1.4 s alone, 34.6 s in the gate); not changed.
- Plan 0125 names: none of Phase 1's names changed (`svet_render::test_support::software_adapter`,
  `REQUIRE_SOFTWARE`).

### Close triggers

## Followups
