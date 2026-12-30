# Triage, 2026-12-04: three soak tests red on main with no owner

> **Written:** 2026-12-04, on main at `9abc996d` (v0.96.0), in an architect worktree. **Read-only:**
> no cargo, no GPU, no soak run. Two dev lanes (0124, 0132) held the machine, and no single run
> decides any of the three (see "Why no run here"). The figures are readings already in the tree,
> in the readings logs, or in the GitHub Actions log of the weekly soak run `46420451145`, each
> named by run, plan and machine.
> **Scope:** the three soak tests that Plan 0128's Phase 5 saw fail before and after the sky
> anchor floor's change (`docs/plans/logs/0128.md`, "Phase 5 under the amendment of 2026-12-03
> (b53fc86f)"; the backlog's "Plan 0128's leftovers").
> **What this is not:** a plan or an ADR. Loosening any bar is the owner's pick (owner questions
> below).

## Verdict

**All three are (iii): we can't tell without a reading, but the window is narrow and one pair of
runs probably decides all three.** None is a stale bar under an accepted look decision: the sky
anchor's floor (Plan 0128, ADR-0081's term) is ruled out by Plan 0128's own before and after
runs, and the headlamp chores are ruled out for two of the three by their rigs. All three passed
in CI's weekly soak on 2026-11-30 at `11e4ee5a` (lavapipe on `ubuntu-latest`). All three fail
on the dev box at `b53fc86f` (2026-12-03). All three rigs generate the same scene, the forest of
seed 1 (`ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL)`), and Plans
0116 and 0122 re-planted that forest inside the window. Plan 0128 bisected a fourth soak test on
the same scene, `ceiling::the_shade_under_the_canopy_keeps_the_anchor`, to exactly that
re-planting: `6e4cfba7` (Plan 0116 Phase 1, the classic trees moved onto a scatter layer, six
goldens re-blessed). The leading hypothesis is therefore that each test's pose or rig now meets
different trees, which is an accepted world change and not a light regression. It is a
hypothesis: none of the three has been run on either side of `6e4cfba7`.

The soak came off CI in the 2026-12-01 review's chore (`98929a8c`). The dev box's weekly soak
has not run since, so the first sight of these was Plan 0128's Phase 5 run.

## The window

- **Last green:** run `46420451145`, scheduled, head `11e4ee5a` (2026-11-29). PASS
  `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` 1940.3 s,
  `the_forest_after_a_turn` 982.6 s, `gpu_wobble::the_far_moves_no_worse_than_the_before`
  695.0 s (CI's 4 vCPUs; the run's nine failures were other tests, which `chore-soak` greened).
  The passes printed no figures (nextest captures a passing test's output).
- **First red:** Plan 0128 Phase 5, `b53fc86f`, dev box (GA503QS), lavapipe, the perf lock,
  base and after arms alike.
- **Between:** 126 first-parent commits. These code merges touch the render, the world or
  these tests: `41581d21` (Plan 0089), `8d62fbae` (`chore-soak`), `ca8842d0` (Plan 0033's world
  half), `98929a8c` and `a1df459c` (the 12-01 chores), `b29b17af` (0091), `9f7ba715` (0112),
  `9b41b85b` (0117), `620ca5dc` (0119), `fc0030fe` (0071 Phase 0), `dc1b356e` (`chore-lamp`),
  `5e10b165` (0121), `5ab6321b` (0122, carrying Plan 0116 Phases 1 to 6), `040a52c2`,
  `03e6e53d` (0071), `12039a4f` (`chore-lamp-readme`), `4140c7c6` (0125), `3560f27a`.
- **The re-planting inside `5ab6321b`'s branch** (40 first-parent commits): `c0aee08f` (main
  into plan-0116, the canopy test's last PASS) -> `6e4cfba7` (Plan 0116 Phase 1, its first
  FAIL) -> `92410391` (Phase 4, grown trees, shrubs and logs on the hills) -> Plan 0122's
  species, sizes and regions (`--woods first` stays the default, ADR-0101's Outcome).

## Per test

### 1. `flicker::a_fresh_hole_holds_its_value_until_its_light_lands`

- **Where:** `apps/flythrough/tests/gpu_outdoor/flicker.rs:131`. It defends Plan 0098 Phase 17's
  claim: a fresh hole holds its value until its light lands, and the light lands within a few
  frames. The pose is the owner's at window 98d: the forest's spawn at `--sun 10,180`, looking
  steeply down. Sequences A and B run on the waiting queue.
- **The failing assertion:** A's white share over 8 levels before the landing, 1.68 % against
  0.10 %. The bar is `white_bar = [0.10, 0.05]` for A (`flicker.rs:154`). Plan 0105
  Phase 7b3 set it (`595d211a`, 2026-11-27), carried by 7b3b (`e1060437`), from Phase 7a's
  lavapipe reading of 0.07 %. Plan 0099 read the test PASS at 282.7 s loaded on the dev box, and
  CI passed it on 11-30.
- **What could have moved it:** 1.68 % is 17 times the bar and 24 times the reading behind it.
  That is a step change, not drift. In the window:
  - The re-planting (`6e4cfba7`, `92410391`, Plan 0122). The spawn comes from `OutdoorSource`
    alone, so the pose is unchanged, but the trees around the dig are not. A canopy shading the
    hole differently changes the gap between the held value and the landed light.
  - Plan 0117's queue cuts (`9b41b85b`). The test runs on the waiting queue, so a landing's
    order and timing matter.
  - Plan 0119's bloom (`620ca5dc`, strength 0.08 after the upscaler) adds a spread around a
    bright face that reaches the hole's pixels.

  `chore-lamp` (`dc1b356e`) is a weak suspect. `dig_spec`'s default arm takes
  `flythrough::default_lighting()`, so the lamp is off since 12-02, and a lit or unlit hole
  reads differently against its own before and after. But Plan 0128's runs at 1/8 and 1/16 read
  the same 1.68 %, so whatever moved it is not exposure-bound.
- **Verdict (iii):** a step change after the bar's own plan, cause not read. If the bisect pins
  it on the re-planting, it is the scene; if on 0117 or 0119, it is a regression of that plan's
  area.

### 2. `the_forest_after_a_turn`

- **Where:** `apps/flythrough/tests/gpu_outdoor/bars.rs:182`. It defends Plan 0086 Phase 19 bar
  4: after a 90-degree turn, the floor under each sun (`60,180`, `10,180`) settles within the
  headlamp's frames plus 16. The rig is `support::terms::forest_rig` (the forest's spawn,
  chunks within 4 of it), exposure pinned at its settled value before the turn
  (`forest_floor_run`, `gpu_outdoor.rs:1755`).
- **The failing assertion:** `*s <= lamp + 16`, set at the test's birth (`23a89c7b`,
  2026-11-19). The readings at birth (`docs/plans/logs/0086.md`, Phase 19 bar 4): sun 60,180
  settles in 7 frames, 10,180 in 6, the lamp in 42. Now: sun 60,180 in 60, the lamp in 33.
  Plan 0128's log does not record 10,180's figure.
- **What could have moved it:** the sun arm slowed by about 8 times, and the lamp arm got faster.
  - The lamp is ruled out on the sun arms: the rig sets `lamp: sky.is_none()`.
  - Exposure is ruled out: pinned `Manual` after the settle.
  - The lamp's 42 -> 33 fits `chore-lamp-readme`'s warm 3500 K bulb (`12039a4f`): a different
    colour, so a different p99 line.
  - The sun's 7 -> 60 fits the re-planting. The test's floor class is "any hit not a leaf and
    not `BARK`" (`canopy_at`). Plan 0116 Phase 4's grown trees, shrubs and logs and Plan 0122's
    species rows may carry materials outside that pair, so their faces count as floor, and a
    sunlit crown's penumbra on them settles as a canopy does. This is a guess from the code;
    nobody has read it.
- **Verdict (iii):** cause not read. The lamp arm's shift has a candidate in an accepted
  decision (the 3500 K bulb), but it moved the bar the wrong way to explain the failure. The
  sun arm's sevenfold slowdown is the failure.

### 3. `gpu_wobble::the_far_moves_no_worse_than_the_before`

- **Where:** `apps/flythrough/tests/gpu_wobble.rs:1935`. It defends Plan 0095 Phase 10 bar 1
  (ADR-0079 as amended 2026-11-20): with the queue frozen, the picks' far class moves no worse
  than the before's (`key far ray`, `penumbra disc`) plus 1 point, on still, fly, and hold +30
  and +60 against the hold's last frame. The rig is `support::wobble::forest`, a 3 x 3 x 2 chunk
  forest of seed 1 with the lamp off (`lamp: false`), auto exposure and a fixed sun.
- **The failing assertion:** `p <= b + 1.0` at hold +30: picks 98.77 % against the before's
  97.58 %. The bar dates from `ce1a7050` (2026-11-20). The readings behind it: Plan 0104 on
  lavapipe (`docs/plans/logs/0104.md`, "The two soak tests, by name") read the picks' hold
  +0 / +30 / +60 far as 27.78 / 12.65 / 10.93 %, and the before's hold +30 about 21.9 % (the RTX
  row). CI passed it on 11-30.
- **What could have moved it:** both arms now read about 98 % at +30, against 13 and 22 % before.
  That means nearly every far pixel still moves by over 4 levels between +30 and the hold's last
  frame, in both arms. A common-mode term moves the whole frame through a frozen hold, and the
  test's verdict is now the difference of two saturated shares. The only whole-frame term in
  the rig that changes over a still hold is the auto exposure ramping after the 60-degree turn.
  - The re-planting can start that ramp: the turn now faces different trees, so the meter
    swings and the time constant (ADR-0081) spans the hold.
  - `e76a5416` (Plan 0119, highlight protection's pull) is `None` by default, so it is ruled
    out unless the outdoor flags set it.
  - Plan 0112's colour drift is spatial and off by default, so it is ruled out.
  - The lamp is ruled out (`lamp: false`).
  - The floor's 1/8 -> 1/16 is ruled out (Plan 0128 read the same figures before and after).
- **Verdict (iii):** the shape says the hold isn't still in either arm, not that the picks
  wobble more. Read the exposure through the hold before anything else.

## Why no run here

No single run decides any of these. All three already fail on main (Plan 0128's runs), and the
pass is CI's, on another machine's Mesa. A verdict needs a pair: a pass and a fail on adjacent
commits on the same box. Each side is a build at an old commit (a guess of 5 to 10 min at the
lane caps, outside the lock) plus a hold. On the dev box the three tests' loaded alone times
are about 100 to 126 s (wobble, Plan 0104), 189 s (forest, Plan 0086) and 283 s (fresh hole,
Plan 0099), so one hold of all three is about 10 min. Two lanes contend for the lock today.

## Routes

1. **A chore lane, `chore-soak-forest` (dev; the orchestrator starts it when the lock has room,
   after Plan 0124's and 0132's current GPU phases).**
   - **Step 1, the pair:** one detached worktree, one hold per commit: the three tests by name
     (`--profile gpu --run-ignored only -E '(binary(gpu_outdoor) & (test(=flicker::a_fresh_hole_holds_its_value_until_its_light_lands) | test(=the_forest_after_a_turn))) | (binary(gpu_wobble) & test(=the_far_moves_no_worse_than_the_before))' --no-capture`),
     lavapipe, `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, the perf lock. Run it at `c0aee08f`, then at
     `6e4cfba7`, each hold about 10 min. A shared `CARGO_TARGET_DIR` keeps the second build
     incremental.
     - A test that passes at `c0aee08f` and fails at `6e4cfba7` is the re-planting: route it to
       owner question 1.
     - A test that fails at `c0aee08f` means the box (Mesa, thread count) or something earlier
       in the window. Read it at `11e4ee5a` once to tell the two apart.
     - A test that passes at both continues to step 2.
   - **Step 2, only for tests step 1 leaves unpinned:** bisect the rest of the window. Inside
     `5ab6321b`'s branch from `6e4cfba7` (39 commits, about 6 steps), or on main's first parent
     from `5ab6321b` to `b53fc86f` (6 code merges, about 3 steps). Each hold runs only the
     unpinned tests and stays under the 20-min line. The worst case is about 9 holds, roughly
     1 h 30 min of lock spread over the day. Stop and go to the architect if step 1 pins none.
   - **Readings owed beside each run** (the tests print them; keep the `--no-capture` lines in
     the lane's log):
     - For the fresh hole: the full `hole A` and `hole B` lines.
     - For the forest: the `10,180` settle and the per-frame series.
     - For wobble: the hold +60 figures, and one extra print of the exposure state at hold +0,
       +30 and +119 for both arms. That print is a scratch reading, not committed.
   - **Done when:** each of the three is attributed to one first-failing commit, with its
     printed figures at that commit and at its parent, or shown to fail at `11e4ee5a` on the dev
     box. The attribution is written as a dated `docs/plans/logs/chore-soak-forest.md`, and
     each test's verdict is (i) or (ii). No bar is edited in this lane.
2. **After the chore, per verdict:**
   - **Re-planting:** the owner's answer to question 1, carried out as a dev chore with the bars
     unchanged (the precedent is Plan 0128's `20fff89b`, the W2 poses searched in the current
     forest).
   - **The forest test's floor class:** if the miss is non-`BARK` trunk or shrub materials
     counted as floor, the classifier is fixed to the planted materials. That's a test fix, not
     a loosening; the bar stays.
   - **Wobble with a moving exposure:** owner question 2.
   - **A code regression (Plan 0117 or 0119):** a fix in that plan's area, filed under that
     plan's leftovers in the backlog with the bisect's commit.
3. **An amendment owed to Plan 0131 once the fresh-hole test is green again:** Phase 3 rewrites
   the dig hold's frames and Phase 6 already runs one `gpu_outdoor` soak bar at its tip
   (`a_still_camera_keeps_its_history`). Its tip should run
   `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` too, with its assertions
   unchanged. Not written now: a red bar can't be a tip check. The architect writes it when the
   chore closes.

## Owner questions

Each holds until the chore lane's step 1 names a cause.

1. **A test whose failure the bisect pins on the forest's re-planting (Plans 0116 and 0122,
   accepted): what happens to its bar?**
   - **(a) Recommended:** restate the rig on today's forest with the bar unchanged. Search the
     pose (or the turn's heading) in the current forest for the conditions the claim names,
     as Plan 0128 did for the canopy test's W2 poses. The claim and its number stay, and the
     scene stays the real one.
   - **(b)** Re-bless the bar at the current forest's reading plus a margin. That is a
     loosening, for example the fresh hole's A from 0.10 % to about 2 %, or the forest's
     lamp + 16 to about lamp + 30. Only (b) loosens a bar.
   - **(c)** Keep it red and soak-only until Plan 0116's far half re-plants again. That leaves
     the claim undefended in the meantime.

   Freezing the old scatter for the tests isn't offered: the owner's 2026-11-22 rule is that a
   scene is never simplified so a check passes.
2. **`the_far_moves_no_worse_than_the_before`, if the hold's ~98 % is the auto exposure still
   ramping after the turn in both arms: what does the bar read?**
   - **(a) Recommended:** pin the exposure at the settle's end, as `the_forest_after_a_turn`
     already does (`Exposure::Manual` at the settled value). The hold then reads the light, not
     the eye. The +1 point bar stays, and the claim (the picks against the before) is unchanged,
     since both arms shared the exposure term. That's a restatement, not a loosening. It gives
     up nothing the before arm was defending, but it does stop the test seeing an exposure ramp
     that differs between the arms.
   - **(b)** Keep auto exposure and read the hold from the frame the exposure settles, or
     longer than 120 frames. That's a protocol change that runs longer on lavapipe.
   - **(c)** Drop the +30 clause and keep +60. That is a loosening.

## Owner answers (2026-12-04)

Both questions: **(a)**. A test pinned on the re-planting gets its pose found again in today's
forest with its bar unchanged; the wobble test pins the exposure at the settle's end, its +1 point
bar unchanged. The owner adds that auto exposure moves too hard and should be softer (backlog,
"Auto exposure moves too hard"); the wobble restatement stands either way, since it reads the
light, not the eye.

## Owner answers (2026-12-05)

The chore attributed all three to `6e4cfba7` and restated two
([its log](../plans/done/logs/chore-soak-forest.md)). The third, the fresh hole, failed at the one
pose its step-2 criteria picked. The owner's answers:

- **The fresh hole: the architect sets the rules its pose is chosen by**, in place of (b), a
  looser bar, or (c), leaving it red. The rules are the log's "The fresh hole's pose rules":
  five frame conditions read from the world and the queue, the pose picked by them alone, and
  the frame asserted in a gate-tier CPU test and at the soak test's start, so a later
  re-planting fails as "the pose no longer frames ...", not as a bar miss. Every bar stays.
- **`.github/workflows/soak.yml` stays** (the manual soak dispatch).

Route 3 (Plan 0131's tip check) still waits on the test going green.

## The architect's ruling (2026-12-15)

The rules picked no pose on today's tree: no eye reads the reference landing inside D+3 to
D+5. The ruling is in [chore-soak-green's log](../plans/done/logs/chore-soak-green.md), "The fresh
hole: the architect's ruling":

- **F5 leaves the frame.** The reference landing is another run's figure, not an input of the
  runs the bars read, and it read D+1 in today's forest before Plan 0133 merged. The frame is
  F1 and F3; the pose is the ranked list's first.
- **Every bar stays.** The miss today is the ring's black at the dig's own frame, which moved
  between the soaks of 2026-12-06 and 2026-12-13. The dev reads the bars once at the pose and
  attributes the spawn's ring to a commit.
- **Route 3 still waits on green**, and the test does not wait for Plan 0131: its fade leaves
  the edit's held record alone.

## Bookkeeping in this branch

- `docs/backlog.md`, "Plan 0128's leftovers": the entry for these three now points here.
