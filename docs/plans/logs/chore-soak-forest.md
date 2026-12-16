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

### The fresh hole's pose rules (architect, 2026-12-05; the dev brief)

**Amended 2026-12-15:** F5 is withdrawn and the frame is F1 and F3; the ruling and the brief
that replaces steps 1 and 2 are in [chore-soak-green's log](chore-soak-green.md), "The fresh
hole: the architect's ruling".

**The owner's answers (2026-12-05).** (1) The fresh-hole test is neither loosened nor left red:
the architect sets the rules its pose is chosen by, below. (2) `.github/workflows/soak.yml`
(the manual soak dispatch) stays.

**What the test measures** (read from `flicker.rs`, `dig_line.rs` and `bake/held.rs` at
`3828cd6c`). For the display pixels of a fresh hole, from each dig's frame to its ring-1
landing plus `DIG_FADE`, the record the edit wrote on the CPU (`held_cells`,
`DigEstimate::Depth`) against the pixel's own `before` and `after`. That record is the removed
surface's up visibility (the nearest record above the cell, else the chunk's summary, else no
base and 0) times `depth_form` of the rays that reach the base's height; the key light has
`KEY_BAKED` clear, so the sun on a held face is the column map's horizon, not a bake. White is
the held value over both `before` and `after`. So the figure has inputs that are the scene's
and the queue's, not the mechanism's: whether the dig's chunk held a record when the edit came,
the sky over the hole, and whether the sun at `10,180` reaches the hole's ground before, on the
held faces, and after the landing.

**Why the re-planting broke it.** The pose is the spawn (from `OutdoorSource` alone), so the
eye, the view (100 % ground) and the dig's box did not move; the trees about them did (the
footprint's sky 14.2 % -> 27.1 %, the turn test's sunlit floor at the same spawn 4.2 % ->
25.2 %, the reference dig's landing D+4 -> D+1, which says the dig's chunk bakes in a quarter
of the frames). A's white over 8 levels went 0.07 % -> 1.68 %, the size `DigEstimate::Surface`
read at the old pose (1.89 %, `docs/plans/logs/0105.md`, Phase 7a). The step-2 search matched
the view and the footprint's sky only, and its pose failed (2.73 %) with the reference still at
D+1: those two conditions are shown not to be the frame. **Not read:** which input carries the
white. The sun on the hole is the leading guess (a guess: nothing read it at `10,180`; the
unrun print is in `live/scratch_spawn.rs`).

**Bars.** Unchanged, every one (`white_bar`, `RING_AT`, `RING_WORST`, `BLACK_32`, the 2 %
clauses, the landing bounds). Nothing here shows a bar measured the wrong thing: each is a
reading of the mechanism at one frame of the scene, and the rules restore that frame.

#### The frame: five conditions, each a number read from the world or the queue

| | condition | where it is read | the old scene (`c0aee08f`, the spawn) | band |
|---|---|---|---|---|
| F1 | the view holds ground only: no tree and no sky ray; the centre ray ends on grass | CPU, the step-2 census (64 x 36 rays) | 100 % ground, grass at 19.5 voxels | exact; the distance within 1 voxel |
| F2 | every dig of A and B removes ground only, and no tree voxel stands within 16 voxels (`HELD_REACH`) of a dug box | CPU: the edits' per-material results on a copy of the world, the boxes dilated | to read | exact |
| F3 | the sky open over the footprint (5 x 5 points, 96 cosine rays) | CPU, the step-2 census | 14.2 % | within 5 points |
| F4 | the sun at `10,180` on the footprint: the share of its ground points a ray toward the sun leaves unoccluded, and the same for the centre's hit | CPU (`scratch_spawn.rs`' print) | to read | within 5 points; the centre's verdict exact |
| F5 | the queue at the first waiting dig: the store's word for the dig's chunk in N - 1 (none, coarse, block), the dug cells' base by source (`HeldBase`: above, summary, none), and the reference dig's landing | GPU, one run of sequence A (the head line, the held trace, `Claims::land`) | to read; the reference D+4 | the word and the leading base source exact; the reference within 1 frame |

A condition is **binding** when its reading separates the passing frame from both failing ones
(the spawn and `[-96, 784, 587]` on the tip). F1 and F3 are binding by the owner's pose and
stay. F2, F4 and F5 are read first (step 1) and bind where they separate.

#### Steps (dev)

1. **Read F2, F4 and F5 at three frames:** `c0aee08f` at the spawn (pass), the tip at the
   spawn (fail), the tip at `[-96, 784, 587]` (fail). F2 and F4 are CPU censuses at both
   commits; F5 is one hold of sequence A at each frame (scratch prints, not committed). Table
   in this log. **Stop, to the architect,** if none of the three separates the pass from both
   fails: the frame is then not the scene's and the white is a code question.
2. **Pick the pose by the binding conditions alone.** Candidates as in step 2's rig (a
   16-voxel grid within 160 voxels of the spawn's column, then 320; the spawn's height over
   the ground, heading and pitch). Keep those inside every CPU band; rank by the sum of each
   condition's distance from the old value over its band; write the ranked list here before
   any GPU run. Take them in rank order: the first whose F5 reads inside its band (one
   sequence-A hold, bars not read) is the pose. **No candidate is dropped for a bar.** The
   test's bars are then read once at that pose. A pose inside every band that misses a bar
   stays red and goes to the architect with its figures: that is the mechanism, not the
   planting.
3. **The pose is one constant** (`ABOVE_EYE`, as `TURN_EYE`), which `line_run`'s scene `above`
   and `above_rig` both take, so every reading on `above` moves with the test. Any other soak
   test on `above` is run by name once at the new pose and its line logged; a red one goes to
   the architect, no bar edited.
4. **The frame is asserted, twice, from one function.** `above_frame` returns the first
   condition out of its band as `the pose no longer frames <condition>: <read> against <old>
   within <band>`.
   - A CPU test in the gate tier (no device; expected under 5 s on the dev box, the census
     read 0.2 to 1.3 s) asserts F1 to F4 on the generated forest, so a re-planting or a
     scatter change fails the gate by name the day it lands.
   - The soak test asserts F1 to F4 before it opens the device and F5 after sequence A's
     run, before any bar. A bar miss can then only mean the mechanism.
5. The test's doc comment names the frame (the five conditions) in place of "the forest's
   spawn"; the comment carries the mechanism, the record is this log.

**Done when** (behavioural):
- Step 1's table is here and names the binding conditions.
- `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` passes by name on lavapipe
  (`--run-ignored only`, the perf lock; about 180 to 320 s loaded, soak-marked as now) with
  no bar constant changed (`git diff 3828cd6c` over `flicker.rs` and `dig_line.rs` shows none), its
  `hole A` and `hole B` lines logged.
- The bite: with `ABOVE_EYE` set to the spawn (scratch), the gate test and the soak test both
  fail with `the pose no longer frames ...` naming a binding condition, the soak test before
  any bar is read. Logged.
- `node scripts/test-changed.mjs --profile quick` and `--clippy`, `cargo fmt --all --check`,
  the file-size, test-tier, comment-hygiene, test-clock and budget scripts: exit 0.

**What this removes.** Nothing: the spawn's pose is replaced, not kept beside the new one. It
adds one helper and one CPU test (a guess: 80 to 120 test lines), the price of the gate naming
the cause.

**Not in this chore.** The turn test's criteria (`TURN_EYE`, step 2 above) get the same
assertion later (backlog). What the spawn itself now shows on a fresh dig is a look question,
not this test's (backlog).
