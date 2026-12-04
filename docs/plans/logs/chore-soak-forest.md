# chore-soak-forest: readings

Route 1 of `docs/reviews/2026-12-04-soak-failures-triage.md`, with the owner's answers (a) to
both of its questions.

### Step 1, the pair (2026-12-04)

**Rig.** The three soak tests by name (`hold.sh` under the lane's untracked `live/`: `cargo
nextest run -p flythrough --test gpu_outdoor --test gpu_wobble --profile gpu --run-ignored only
--no-fail-fast -E '<the review's filter>' --no-capture`), lavapipe,
`SVET_REQUIRE_SOFTWARE_ADAPTER=1`, the exclusive perf lock, `lane-run.sh 4 6G`. Each old commit
in a detached worktree under `live/` (removed after) with its own target dir. Eight lanes open,
so every run is loaded (indicative for time; the figures are frame counts and shares on a
deterministic rig). The tip row is main at `2508e105` with an uncommitted exposure and
floor-material print (the scratch readings below).

| commit | what | fresh hole | forest after a turn | wobble far | lock taken, load / end, load |
|---|---|---|---|---|---|
| `c0aee08f` | main into plan-0116, the canopy test's last PASS | PASS 321.1 s | PASS 148.1 s | PASS 104.7 s | 23:15:31, 6.20 / 23:25:06, 22.59 |
| `6e4cfba7` | Plan 0116 Phase 1, the planted scatter | FAIL 197.6 s | FAIL 149.3 s | FAIL 99.0 s | 23:38:11, 13.26 / 23:45:38, 10.14 |
| `2508e105` | main, scratch prints | FAIL 180.3 s | FAIL 140.6 s | FAIL 92.9 s | 23:51:14, 5.58 / 23:58:08, 4.49 |

All three tests read the same failing figures at `6e4cfba7` and on main, so each is attributed
to `6e4cfba7` (the re-planting): verdict (i) for all three. No bisect (step 2) was needed.

**The fresh hole** (`flicker::a_fresh_hole_holds_its_value_until_its_light_lands`):
- `c0aee08f`: `hole A default: ring 1 lands D+[1, 2, 1] (reference D+4); before the landing
  white 0.00 % black 0.00 % (32 levels), after white 0.04 % black 0.11 %, ring white 0.02 %
  black 0.03 %, dots 0.01 % (settled 0.00 %), shift 0.29, away +0.11`; `hole B default: ring 1
  lands D+[1, 1, 1, 1, 2, 1] (reference D+4); before the landing white 0.00 % black 1.37 %,
  after white 0.04 % black 0.03 %, ring white 0.03 % black 1.21 %, dots 0.01 % (settled
  0.00 %), shift 0.11, away +0.03`. PASS.
- `6e4cfba7` and main, identical: `hole A default: ring 1 lands D+[1, 2, 1] (reference D+1);
  before the landing white 0.02 % black 0.10 % (32 levels), after white 0.12 % black 0.30 %,
  ring white 0.01 % black 0.47 %, dots 0.01 % (settled 0.00 %), shift 0.36, away +0.19`, then
  `A: the hole whitens over 8 levels before its light lands: 1.68 % against 0.10 %` (B not
  reached).

**The forest after a turn** (`the_forest_after_a_turn`), settle frames after the turn:

| commit | sun 60,180 (rest p99) | sun 10,180 (rest p99) | headlamp (rest p99) |
|---|---|---|---|
| `c0aee08f` | 6 (2.81) | 3 (1.12) | 42 (4.81) |
| `6e4cfba7` | 60 (4.25) | 6 (1.12) | 33 (4.75) |
| main | 60 (4.25) | 6 (1.12) | 33 (4.75) |

The per-frame series at `6e4cfba7` and main under 60,180 after the turn: `27 15 15 9 10 12 6 4 5 3
4 4 5 4 7 4 4 6 4 3 4 3 5 8 4 3 5 3 3 3 4 3 6 4 4 6 4 3 4 3 4 8 4 3 5 3 3 3 4 3 6 4 4 6 4 3 3 3
5 8 4 3 5 3`: the floor settles in about 8 frames, then a spike of 6 to 8 levels about every 9
frames holds it over rest + 2 to the run's end. At `c0aee08f`: `24 10 8 4 6 7 4 3 3 2 4 3 3 3 4
3 2 3 ...` (no value over 4 after frame 8). The headlamp's 42 -> 33 moves at `6e4cfba7` too, so
it is the scene, not `chore-lamp-readme`'s bulb (`12039a4f` is later).

Scratch, main: the floor class's materials (the hit's first solid voxel about it) at frames 20
and 73 are grass (5) and soil (6) only, under each sun and the headlamp (`{5: 101448, 6: 564}`
and `{5: 101703, 6: 613}`); the pixels over 4 levels are grass. No trunk, shrub or species bark
is counted as floor, so the triage's classifier hypothesis does not hold, and `canopy_at` is
unchanged.

**The wobble far** (`gpu_wobble::the_far_moves_no_worse_than_the_before`), queue frozen,
hold +0 / +30 / +60 far:

| commit | picks | before | albedo |
|---|---|---|---|
| `c0aee08f` | 27.27 / 12.17 / 10.13 % | 92.45 / 22.09 / 17.09 % | 5.59 / 1.71 / 0.33 % |
| `6e4cfba7`, main | 99.18 / 98.77 / 97.63 % | 98.74 / 97.58 / 91.58 % | 3.76 / 1.20 / 0.31 % |

Fails `hold +30: far 98.77 % over 4 against the before's 97.58 % + 1` at both. Scratch, main:
the exposure state through the hold (`ExposureState`'s `current`, `adapted_log2`,
`metered_log2`):

| arm | hold +0 | +30 | +60 | +119 |
|---|---|---|---|---|
| picks | 0.00189, 6.575, 5.136 | 0.00235, 6.257, 5.131 | 0.00279, 6.010, 5.133 | 0.00353, 5.671, 5.150 |
| before | 0.00214, 6.397, 5.445 | 0.00247, 6.187, 5.446 | 0.00277, 6.024, 5.451 | 0.00323, 5.801, 5.453 |
| albedo | 0.01031, 0, 0 | same | same | same |

The meter is steady through the hold; the adapted level ramps 0.90 EV (picks) and 0.60 EV
(before) toward it over the 120 frames, so every far pixel moves over 4 levels against the
hold's last frame in both arms. The albedo arm's exposure does not move and its far reads
1.20 % at +30. The undrained runs read the same exposure to 4 digits.

### Step 2, the restatements under the owner's (a) (2026-12-04)

**Rig for the pose searches.** CPU censuses of the forest of seed 1 (`ForestSource::new(
OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL)`) generated over the chunks within 8 of
the spawn's (2 under, 3 over in z), the same source code at `c0aee08f` and on main, as scratch
test files under `live/` (`scratch_pose.rs`, `scratch_turn.rs`, not committed). A candidate
eye is on a 16-voxel grid within 160 voxels of the spawn's column, at the spawn's height over
the ground (20 voxels, the first solid non-tree voxel under it), facing the spawn's heading;
candidates whose eye voxel is solid are skipped (441 and 439 read). The criteria are what the
old scene held at the test's own pose; the bar's figure is not one of them.

**The fresh hole.** The view (pitch -65, vfov 70 at 16:9, 64 x 36 rays): at `c0aee08f` the
spawn sees no tree and no sky (100 % ground), the centre ray on grass 19.5 voxels out, and
**14.2 %** of the sky open over the dig's footprint (5 x 5 ground points 8 voxels apart about
the centre's hit, 96 cosine-weighted rays each, unoccluded within 300 voxels). On main the
spawn reads the same view census and **27.1 %**: the re-planting moved the crowns north of
the hole away (top-down maps in the lane's `live/scratch-spawn-*.log`). The pick among
candidates with no tree in view, the centre on grass within 1 voxel of 19.5 out, by the
nearest footprint sky to 14.2 %: `[-96, 784, 587]`, 13.8 %, the centre 18.5 out (next:
`[-112, 784, 582]` 14.9 %, `[-144, 784, 579]` 15.2 %). With `dig_line`'s scene `above` moved
there (`forest_rig_about` the eye, the spawn's facing; scratch, reverted), the test reads
`hole A default: ring 1 lands D+[1, 2, 1] (reference D+1); before the landing white 0.00 %
black 0.02 % (32 levels), after white 0.06 % black 0.15 %, ring white 0.00 % black 0.03 %,
dots 0.01 % (settled 0.00 %), shift 0.28, away +0.20` and fails `A: the hole whitens over 8
levels before its light lands: 2.73 % against 0.10 %` (180.2 s; lock taken 00:26:19, load
3.25). The criteria picked a pose and it fails the bar, so the test stays as it is on main
(red, soak-only) and goes to the owner; no second pose was tried, since a pose picked after
seeing the bar is a pick by the bar. One difference the criteria do not carry: the reference
dig (sequence A at the queue's start) lands at D+4 at `c0aee08f` and D+1 at `6e4cfba7`, on
main and at the searched pose.

**The forest after a turn.** The turned view (yaw +90 degrees, pitch -10 from the spawn's
facing, vfov 70, 96 x 54 rays): at `c0aee08f` the spawn reads 3.3 % sky, 21.0 % tree, and of
the floor **4.2 %** in the sun at `60,180` and 3.1 % on a sun edge (a lit floor pixel beside a
shaded one). On main: 2.9 % sky, 18.2 % tree, **25.2 %** of the floor lit, 4.5 % on an edge.
The pick by the nearest in (tree / 5, lit / 2, edge / 1, sky / 2) points: `[-64, 640, 591]`,
2.6 % sky, 22.8 % tree, 2.9 % lit, 3.8 % edge (next: `[-16, 624, 592]`, `[0, 624, 582]`). The
test now runs there (`TURN_EYE`, `forest_rig_about`, the spawn's facing); `forest_rig` and the
other tests on it are unchanged, the bar `lamp + 16` unchanged. Read on main plus the change
(lock taken 00:26:19, load 3.25), PASS 140.4 s:

| arm | settled frames after the turn | rest p99 |
|---|---|---|
| sun 60,180 | 0 | 1.00 |
| sun 10,180 | 1 | 1.00 |
| headlamp | 60 | 6.50 |

Series under 60,180: `... 2 1 1 1 ...` (1 from the turn's second frame on). The headlamp's
series holds 4 to 10 after frame 40 (`... 7 10 5 7 7 5 5 7 9 5 9 4 7 7 7 5 6 6 6 9 5 7 7 5`), so
its settle is 60: the comparison's headroom moved from 42 + 16 to 60 + 16, while the sun arms
(0 and 1) would pass under the old pose's 42 too.

**The wobble far.** The owner's (a) to question 2: `gate_run` pins the exposure
(`Exposure::Manual`) at the settle's end, read from the exposure state, in every arm; the
+1 point bar and the four segments unchanged. Read on main plus the change (same hold), PASS
92.9 s, queue frozen:

| segment | picks | before | bar |
|---|---|---|---|
| still | 2.60 % | 4.65 % | 5.65 |
| fly | 9.04 % | 10.33 % | 11.33 |
| hold +30 | 6.16 % | 14.30 % | 15.30 |
| hold +60 | 4.48 % | 13.94 % | 14.94 |

Hold +0 picks 20.14 %, before 26.20 %; the albedo arm 3.76 / 1.20 / 0.31 % as before the
change; undrained +60 picks 4.57 %, before 13.95 %; far 5.3 % of the display.

### Gate (2026-12-05, main `2508e105` plus the change)

- `node scripts/test-changed.mjs --profile quick`: 551 passed, 38 skipped.
- `node scripts/test-changed.mjs --clippy`: clean; `cargo fmt --all --check`: clean; the
  file-size, comment-hygiene, test-tier, doc-link, budget and test-clock scripts: OK.
- `lane-check.sh 4 6G gpu_outdoor,gpu_wobble` (lavapipe, exclusive perf lock): 1 passed, 94
  skipped (every other test in the two binaries is soak-marked); the sole tests in reach, 4
  passed.
- The three soak tests by name, `--run-ignored only`, the hold above: the forest and the
  wobble PASS, the fresh hole FAIL (unchanged test).

### Owed

`flicker::a_fresh_hole_holds_its_value_until_its_light_lands` is attributed to `6e4cfba7` and
is not restated: the one pose the old scene's footprint criteria pick in today's forest fails
A's white bar (2.73 % against 0.10 %), worse than the spawn's 1.68 %. It stays red under its
soak mark. The owner's (b) or (c), or criteria the architect names, are its next step.
