# Backlog: Tooling, tests and process

Test gate, soak, README stills, CLI, documentation and editor entries from [`../backlog.md`](../backlog.md). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Refresh README.md and curate its image set (owner, 2026-12-18)

From the 2026-12-18 independent README review: tighten the root [`README.md`](../../README.md)
visuals from 19 images to 10–11 high-signal stills and fix stale commands, prerequisites and
framing.

- **Image set (19 -> 10–11 curated images):**
  - **Keep (6):** `castle-skyline.webp` (Hero Banner base candidate), `castle.webp`,
    `castle-candles.webp` (move from Audio to Lighting), `ruins-lake.webp`,
    `ruins-canyon.webp`, and `spider-walk.webp` (move from Simulation to Entities).
  - **Re-shoot (3):** `banner.webp` (retire the frozen Nov 29 Plan 0081 lollipop-tree binary),
    `dig.webp` (wider, better-lit crater without harsh white blowout), and `hall.webp` (switch
    from dark `--shot crystals` to `--shot hall`).
  - **Cut from README (9):** delete 8 from `docs/images/` and `docs/images/shots.json`
    (`lamp-cave`, `canopy`, `sunrise`, `mist-forest`, `ruins-facade`, `chapel`, `skylight`,
    `walkers`); drop `walker-walk.webp` from the README while keeping the file for
    [`docs/entities.md`](../entities.md); remove the bottom Gallery section.
  - **Add (2):** `woods-dawn.webp` (new entry in `shots.json`: grown woods/biomes, mist and 1 km
    far field) and optional `editor.webp` (`svet-editor --source ruins`, windowed capture in
    `frozen`, or keep `hud.webp`).
- **Text and factual drift fixes:**
  - Add prerequisites: Linux (`clang`, `mold`, Vulkan, Wayland/X11, ALSA, `udev`), Windows
    (Vulkan/DX12), pinned Rust `1.97`, and explicit no-macOS support note.
  - Fix the stale Entities `--eye` (`190,384,218,0,-65`), qualify or fix the `shoot-images.mjs`
    claim, and clarify `F3` (`--features profiler` vs `profiler-tracy`).
  - Add grown woods (`--tree-form grown --woods biomes`) and `svet-editor` commands to
    Quickstart plus a compact Workspace Crates table; move Features and visuals ahead of the
    80-line code block.
  - Clarify the RTX perf line (`Floor` profile, FSR 2, 1080p; GTX 1660 baseline) and
    Lavapipe/WARP on `one_frame`; use `Fixed3::voxels(...)` in the snippet; point the wishlist
    text-authoring link to [ADR-0072](../adrs/0072-designer-authoring-is-a-layered-text-stack-text-files-a-separate-compiler-an-optional-editor.md).

**Pick up:** after the 2026-12-17 audit waves finish, alongside the post-audit smoke window.

## The quick tier never builds the logic component (orchestrator, 2026-12-16)

`c6311e8b` (the decoders chore) dropped `export_logic!` from `apps/flythrough/logic/src/lib.rs`;
the component still compiled, with no `init` export, and only CI's `binary(component)` step
saw it, red on both systems (run 49670742624); fixed by `chore-win-guest`. **What it takes:**
`unused_crate_dependencies` on the `component` build, or the quick tier runs
`binary(component)` after `scripts/build-guests.sh` when `apps/flythrough/logic` changes.
**Pick up:** the next chore in the tooling area.

## A census of the reading tests, then a removal chore (owner, 2026-12-15)

[the weekly review of 2026-12-15](../reviews/2026-12-15-weekly.md), finding 3, question 4 (a): the `#[ignore = "reading"]` tests run in no tier and most
print rather than assert; `gpu_outdoor/dig_depth.rs` is known wrong and still there.
**What it takes:** a census from `check-test-tiers.mjs`'s list: each reading test with the
last log that cites a run of it (`docs/plans/logs/`, `docs/nfr/`); then one chore removes
those no log of an open plan cites, and the seven unit tests behind `far-read` go with
their rigs (Plan 0144's close). **Pick up:** once `chore-soak-green` is on main and one
weekly soak is green. From now a close keeps a reading test only if the plan's log cites a
run of it (the architect skill's review step).

## Rehearsals and load strips start as a window does: `--pre-roll near`, the second run (owner, 2026-12-15)

A default headless run hides every fault of a load: `--headless` defaults to `--pre-roll full`
and a window to `near`, and a binary's first run spends about 30 s building pipelines while
the streamer fills the world, so its frame 60 is within 0.5 % of settled
([the light-on-load spike](../reviews/2026-12-15-light-on-load-spike.md), section 1). The owner:
`--pre-roll full` stays the headless default (the goldens start as they did); a window's
rehearsal and any load strip pass `--pre-roll near` and are the binary's second, warm run.
**What it takes (a dev chore, no knob):** `scripts/rehearse-window.mjs` runs the binary once
to warm the pipelines, then passes `--pre-roll near` on the run it shoots; the orchestrate
skill's window brief and `docs/development.md` say so in a line. Plan 0145's own strips name
the flags in its phases and do not wait on this.

## Found at Plan 0131's close, none of it the plan's (close review, 2026-12-15)

Each was read on main `51dc2fff` and on the plan's tip the same night, with the same result;
logs `live/close-*.log` in the plan-0131 lane.

- **Six asserting tests fail on the RTX and pass on lavapipe** (`SVET_TEST_ADAPTER=rtx`; they
  reach the RTX since the runner's `--adapter`): `gpu_entities::the_probes_and_the_bake_see_no_entity`
  and `gpu_frame::world_rig_is_deterministic` (a `wgpu-core` panic, "Cannot get non-existent
  resource PipelineCacheId"), `gpu_frame::frame_bytes_hold_the_store_and_no_emissive_history`
  (the frame's bytes), `gpu_far_field`'s `clip::a_held_back_neighbor_shows_no_side`,
  `clip::an_unmirrored_level_reads_as_haze` and `filter::the_composite_takes_its_own_texels_light`.
  **Pick up:** before a phase's RTX run is trusted as a gate for those binaries.
- **Seven soak goldens red on main** (lavapipe): `bloom_floor_hall.png` 24.18 % of pixels over
  2/255 (1.06 % at the weekly soak of 2026-12-13), `bloom_rich_hall.png` 24.06 %,
  `bloom_vein.png` 8.26 %, `far_field.png` 91.61 %, `far_field_default.png` 3.27 %,
  `ore_beacon.png` 12.81 %, and `golden::the_hills_far_field_hits_every_level` (hits by level
  `[17899, 8962, 5454, 2819]` against `[17899, 8960, 6128, 3560]`). The last five were green
  on 2026-12-13. The bloom three were re-blessed by chore-soak-green, the last four by
  chore-soak-triage (2026-12-16; the entry below).
- **Two gate goldens differ from their committed files by bytes, within tolerance**:
  `castle_gate.png` and `cutaway_level.png`, rewritten the same at main `adf93499` and at the
  plan's tip (Plan 0131's log, Phase 6). A re-bless with the soak chore.

## Soak tests red on main (Plan 0142's close review, 2026-12-15)

The close's area soak failed on main and the lane alike. chore-soak-green (2026-12-15) read
each test, with the weekly soak's failures of 2026-12-13, on its base and attributed it: the
class table of [its log](../plans/logs/chore-soak-green.md) names every test, the commit that
moved it and the fix (goldens re-blessed, rigs and references restated, bars as written but
the one below). Left:

- **`flicker::a_fresh_hole_holds_its_value_until_its_light_lands` is red; ruled 2026-12-15.**
  The miss is the ring's black at the spawn (A dig 1, 1.07 % at D+0 against 0.05 %); the white
  reads 0.00 %. The architect's ruling ([the chore's log](../plans/logs/chore-soak-green.md),
  "The fresh hole: the architect's ruling"): the pose rules' D+3 to D+5 band is withdrawn (the
  reference landing is another run's figure and read D+1 before Plan 0133 merged), the miss
  dates from between the soaks of 2026-12-06 and 2026-12-13, and it does not wait for Plan
  0131, whose fade leaves the edit's held record alone. No bar was loosened. **What it
  takes:** a dev chore on the log's brief: the pose at rank 1 with F1 and F3 asserted, the
  bars read once there, and the spawn's ring attributed to a commit. **Pick up:** now; it
  fails every soak until then. Plan 0131's tip check of this test is owed once it is green.
  **The owner, 2026-12-15: the ring is accepted** (the held estimate against the landed
  record, about 1 % of the ring darker for one to two frames at the dig; no plan owns it, the
  attribution dropped), and the test stays at the spawn: rank 1 of the pose rules whitens A
  (1.27 % over 8 levels against 0.10 %) and was withdrawn the same day. A's ring bars are
  re-blessed (dig 1, 1.07 / 0.85 %) and **A passes; the test is red at B**, which no soak
  since the re-planting had reached: `B dig 5: ring 1 lands D+3 (reference D+1)`, with the
  black before the landing at 2.93 % and the ring's white at 21.67 % behind it (the log's
  "The fresh hole back at the spawn"). **Pick up:** the owner's or the architect's word on
  B's dig 5; none of it is the accepted ring.
- **`gpu_sun`'s `a_dig_at_depth_holds_no_light_over_its_landing` passes at two bytes, not
  one** (the owner, 2026-12-15): the hold's CPU estimate writes 3 where the landed record
  reads 1 since Plan 0033's one sky ray. **Accepted by the owner (2026-12-15):** the
  estimate's disagreement with the landed record stays, with no plan owning it; the bar is two
  bytes and is not owed to Plan 0131, which leaves `bake/held.rs` untouched.
- **No full soak has run on the fixed tree** (the lane's 6G cap killed the one attempt). The
  orchestrator runs it; `docs/nfr/07-startup-and-build.md` takes its line.

## The weekly soak of 2026-12-16 triaged (chore-soak-triage, 2026-12-16)

The soak on `9bf69819` had 10 red and 3 timed out. Each was read alone on lavapipe and placed
by commit in a scratch tree; the far goldens, `ore_beacon.png` and the path runs are fixed
(the branch's commits say which commit moved each). The rest, done on the owner's answers
of 2026-12-16 (the fresh hole stays red, above):

- **`a_far_face_at_rest_keeps_the_open_filters_picture` and `_small` are retired** (the
  owner, 2026-12-16): red since Plan 0136's merge `924f2ce3`, they tested `far_rest`, which
  left with ADR-0113 (frame 40's far high-pass 2.06 / 2.23 times frame 3's against 1.2).
- **Two outdoor soak runs outlasted their kill once the far field was in the window**
  (Plan 0139's load stage `ffa9b21a` draws it from frame 0; lavapipe's `far raster` is 0.8 to
  1.4 s a frame at 320 x 180). The owner's answers, 2026-12-16: the source switch runs with
  `--far-field off` (it tests the near world): 116.6 s, its switched child 70.8 s of the
  400 s guard at a load of 23. The radius run takes 400 frames and asserts at least 300
  after full residency, which lands in the load: 830.0 s at a load of 34.
- **The two long dst series outlasted the soak's 1800 s kill alone**, which `8c1519f5` set
  from the lavapipe tests only (the batch 2205 s, the net 3577 s, one thread each, as at the
  soaks of 12-06 and 12-13). The owner's answer, 2026-12-16: split into shards, every seed
  kept, the seeds in the test's name. The net runs four shards of 50
  (`net_seeds_154_to_203_of_512_ticks_pass` 956.4 s alone at a load of 24), the batch four of
  250 (`seeds_758_to_1007_of_1024_steps_pass` 409.9 s at a load of 7.5).

## The README's images: what is left after the re-shoot of 2026-12-03

Plan 0131's close (2026-12-15, `shoot-images.mjs --check` at its tip `beeec1dc`): `hall` is
over its tolerance (cell share 0.004912 against 0.003), the other judged entries within; not
read on main, and the hall's bloom goldens are red on main (above), so the plan is not shown
to be its cause. Re-shoot `hall` with the next release's images.

Plan 0093 closed on the owner's word; chore-lamp-readme re-shot every entry at v0.92.0. Left:
the `flythrough` entries take `--pre-roll-stepped` and every `unjudged` entry is read again (one
`dig` render ran past the script's 300 s timeout: read why first); `walkers` needs a judged
tolerance (an architect's ruling); the noise sets (`--noise N`) with the next re-shoot; the
owner's glance at the page on GitHub; the Tracy still (`manual`); the `hud` still after Plan
0107's row. **A new hero** (owner, 2026-12-03): composed from a current render with its pose in
`shots.json`, after the ore beacons or tall grass give a better scene (the banner shows the
dropped Plan 0081 grass). **`castle` over its tolerance after Plan 0128** (the close's `--check`
at v0.95.0, 2026-12-04: cell share 0.003142 against 0.003, load1 6.72 at the hold; the sky
anchor's floor moved to 1/16, or noise at the margin; Plan 0124's close read 0.003230 on
2026-12-05, every other judged entry within): taken by Plan 0035's brief 5g, which re-shoots
every row `--check` names when it adds the dawn stills (owner, 2026-12-05: a sunrise and a
misty forest). **The hills at a low sun under the far field** (owner, 2026-12-06, Plan 0033's
Phase 13 window: "wow this is amazing"): a new entry in `shots.json` after Plan 0033 merges,
from run 6 (`--source outdoor --seed 1 --eye 0,-5568,906,90,0 --sun 10,270`, the far field on)
or run 5's eye (`0,640,859,90,0`) at a low sun facing it; the still he saw is
`live/verdicts/hills-lowsun-raster-amazing.png` in the plan's worktree. **Over at Plan 0134's close** (`--check`, 2026-12-06, on main 4efd63bb plus
0134, load1 5.76 at the hold): `skylight` 0.81 against 0.007, moved by Plan 0134 (the dug
shaft's stepped wall now lit, as the per-pixel key ray lit it; the committed still shows the old
black wall); `canopy` 0.022, `mist-forest` 0.013, `sunrise` 0.0043 and `hud` 0.030 not
attributed (the canopy still's trees sit shifted, not a light change). **Pick up:** the rest
with the next re-shoot, before a release tag. Long form in the archive.

**Stale after Plan 0138** (close review, 2026-12-12; `--check` not run, the GPU lock held
for the owner): `hud`, whose `--hud` run now draws Plan 0118's glance row and `F2` pages.

**Stale after Plan 0136** (close review, 2026-12-13; `--check` not run, on the orchestrator's
word): every entry rendered at the defaults. Floor went to FSR 2 at 2 with the lighting at the
render resolution, and every default golden moved with it. The re-shoot goes with the next
release.

**Maybe stale after Plan 0139** (close review, 2026-12-13; `--check` not run, Plan 0137's
batch held the GPU): the `outdoor` and `ruins` entries draw the far field, which now fills
in view first and draws no side beside an absent clip chunk; a still taken before its
levels are whole may move. Read them with the same re-shoot.

**Stale after Plan 0142** (close review, 2026-12-15; `--check` on the lane's tip with main
merged, RTX, one exclusive hold of 522 s, load1 7.0 at the hold): 0 of 16 judged entries within
tolerance (`walkers` and `ruins-canyon` unjudged), every one over by Plan 0136's move and Plan
0142's on top of it: porous far crowns where the far field shows, and FSR 2's 8 jitter phases at
every scale. The re-shoot goes with the next release; `live/close-shots-check.log` in the lane.

**Re-shot after the land loads** (chore-readme-shots, 2026-12-15, main a9efef3c, RTX; the owner's
word of 2026-12-14, "wait enough for land to load"): the outdoor and ruins rows take their still
past the far field's fill and the light queue's first empty, by frame count (their notes give the
frames read). A `--settled-start` outdoor run fills the far field inside the settle; its light
queue empties about a thousand frames after frame 0. A ruins run (`--pre-roll-stepped`, no
settle) fills about 3000 frames in; its old still at 1199 was before the fill. The castle rows
draw no far field (a castle run turns it off). The new files wait for the owner's look before
their commit. `--check` on the new files: every judged row within but `hall` (0.003053 against
0.003, a row not moved). Left: the noise sets (the tolerances are the old ones), `walkers`'
tolerance and `ruins-canyon`'s re-judging.

**The hall row's spread across sessions is unexplained** (chore-soak-green, 2026-12-15): the
same still read 0.003053, 0.0043 and 0.0054 against the committed file in three sessions (the
last on the binary before Plan 0142), while renders inside one session agree far closer
([the readings](../plans/logs/chore-soak-green.md), "The hall row"). The tolerance was widened to
0.009 to hold it. **What it takes:** what differs between sessions read (the pre-roll's step
and chunk counts differ inside a session without moving the image, so not those).
**Pick up:** at the next re-shoot of the hall row.

**Re-shot after Plan 0033 merged** (orchestrator, 2026-12-11, main 2f3c9eec; the owner took all 16 moved
stills): the far field ends the black band past the streamed extent, and `mist-forest`'s far slopes lose
their stair steps. Seen in the side-by-side sheets: `sunrise` and `canopy` show a blocky patch pattern on
the near ground, `sunrise`'s nearest crown has a stepped edge, and there is less sun glare than before.
Plan 0137's item 7c read the patches (2026-12-12): each is one voxel face, dark where it is turned
from the low sun, with no edge on a store's 20 cm grid, so it is not a store read and goes to the
lighting root-fix draft with that reading (owner, 2026-12-11; "Root light fixes after the castle's
window").
The castle's picks (Plan 0120's sheet, 2026-12-08; the owner then postponed the pictures to
here): tile 4, the cypress approach at noon (`--source outdoor --castle-shot approach --time
12:00 --lamp off --frames 301`, frame 300; the eye world (-416, 980, 556), yaw 0, pitch 14);
tile 7, the skyline at dusk (`--source outdoor --castle-shot skyline --time 18:30 --lamp off
--frames 301`, frame 300; (-570, 390, 698), yaw 45, pitch 12); tile 9, the cave castle's
crossing (`--castle-shot crossing --lamp off --frames 64`, frame 63; (482, 32, 72), yaw 0,
pitch 75), each `--headless --settled-start --render 1920x1080` at seed 1. Plan 0120's lane
committed these three as `castle`, `castle-skyline` and `castle-candles` in
`docs/images/shots.json` and the README (`9fed787c`), the orchestrator's call to keep or drop. At
the re-shoot `castle-candles`' tolerance becomes 0: its six renders were byte-identical, and
Plan 0093's G13 says a set whose every pair reads 0 keeps 0 (Plan 0120's close; 0.001 today).

## Plan 0090 owes a stamp scene and a reading of the key mean's fade-in (2026-11-18)

From Plan 0083's window 83b ("castle flickers badly" inside a castle placed a moment before)
and Plan 0086's flicker amendment. Owed: an architect amendment to
[Plan 0090](../plans/0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md):
(1) a prefab stamped on the hills at noon, the eye inside, counting the pixels that break rules
1 to 5 over its settle; (2) the key mean's fade-in at an edit-cast shadow against the owner's
`F`, which since Plans 0133 and 0140 (the near light history and `KeyFar::Ray` gone) no world
face shows: the key mean is kept at an entity hit alone, so (2) is void unless a mean returns. The scene's flags
exist since Plan 0120: `--source outdoor --castle` stamps the fortress on the hills at start-up
(its Phase 1 followup names a pose). **Pick up:** before Plan 0090's lane (after 0092).

## Builds write less: one gpu test binary, smaller debug info (owner, 2026-12-01)

Two close reviews and three lanes left the desktop disk-bound (IO full-stall 73 %): each
`tests/gpu_*.rs` links the whole engine, about 40 links per gate per worktree. (a) Fold the gpu
tests into one or two binaries: an order of magnitude fewer writes and a smaller `target/`, but
`check-test-tiers`, `test-changed.mjs --binaries`, the gpu map and every plan's binary names move
to test-name filters. (b) `debug = "line-tables-only"` for test builds: one line, but
`-Csplit-debuginfo=unpacked` (2026-12-01) already keeps debug info out of the links, so read
`target/` size and link time before and after. Pick up: (b) as a quick reading when lanes are
idle; (a) only if `target/` stays a problem after the prune and the bfq + IOWeight fix.

## Reading rigs out of the default testbed: a flag census, then a removal chore (owner, 2026-12-04)

[Process review](../reviews/2026-12-04-overcomplication-process.md) finding 5, question 6 (a):
closed plans left their reading rigs as fly-through flags and example arms. **What it takes:**
a census now (each flag and `SVET_*` variable of `flythrough --help` and the examples: the
plan that added it, who reads it today, keep, move behind a feature or into an example, or
delete), written as a table in a review file; then one chore that applies it. From today a
close moves or deletes its own rigs (architect close ceremony). **Pick up:** the census any
time (it reads, writes no code); the removal chore after Plan 0129 closes, which moves the
same files.

## Timing inside a phase as interleaved pairs or counts: a trial (owner, 2026-12-04)

[Process review](../reviews/2026-12-04-overcomplication-process.md) finding 4, question 5 (a): a
timed phase reads its change as interleaved A/B pairs of one binary, or as a count (jobs,
rays, bytes), and absolute milliseconds are read once, at the tip, under the quiet gate.
**Pick up:** the next performance plan is written this way; its close review says whether
the pairs decided what the quiet batches used to, and the owner then adopts or drops it.

## A word cap on `nfr.md`, in a gate (owner, 2026-12-04)

[Verbosity review](../reviews/2026-12-04-verbosity-docs.md) finding 4, question 4 (a): `nfr.md`
was cut on 2026-12-01 and grew 21 % in three days, by the close ceremonies; the rule alone did
not hold it. **What it takes:** a dev chore: a word cap on `docs/nfr.md` in a doc gate (a
proposal: 4,500 words, under today's size, so the chore's first step moves the newest close
narrations to their `docs/nfr/0N-<area>.md`), beside the plans index's 2,000-word cap in
`check-index-rows.mjs`. **Pick up:** now, with the other gate chores of 2026-12-04.

## `flythrough.md` points at `--help` and loses its flag copy (owner, 2026-12-01 and 2026-12-04)

Approved in the docs audit of 2026-12-01 and never entered anywhere; the page has grown from
13,210 to 16,229 words since ([verbosity review](../reviews/2026-12-04-verbosity-docs.md)
finding 4). **What it takes:** a docs chore with a `dev` half: the long form of each flag
into the module docs `--help` prints, the page kept to keys, modes and worked commands.
**Pick up:** after Plan 0129 closes, which moves the files the flags live in.

## The codebase review's larger chores (2026-12-02)

From `docs/reviews/2026-12-02-codebase-health.md` section 2, what Plan 0130 leaves: the CLI
split by topic (`cli/mod.rs` and `cli/flags.rs` are one table cut at the 1 200-line cap);
`svet-script-wasm` dev-depending on the app crate `flythrough-logic` and `svet-tester` on the
whole `flythrough` lib; `frame/settings.rs` to `params.rs` if Plan 0125 did not rename it.
**Pick up:** the next plan that edits the CLI, or a chore lane when idle.

## llvmpipe on CI is built from the Mesa 26.2.6 tarball

Mesa 26.0.x's own SIGSEGV (2026-11-08); CI's Linux arm and the weekly soak build lavapipe from the
release tarball by sha256 in `.github/actions/lavapipe` (owner: no package source that cannot be
pinned). **Left:** the build comes out once the runner image ships Mesa 26.2 or later. The bisect
is in this file's history at `193cae15`.

## Renders on the RTX that differ run to run, and a headless pre-roll paced by the machine (2026-11-26)

The clip example (no queue, no clock) departs from frame 12 in about a hundred pixels run to run;
a settled start differs under load in one patch (the settle ends on chunks and jobs, not on the
light store, and the coarse pass ends on its 5 s wall box). The pre-roll's box and cap count wall
time, so a headless run's light depends on the adapter's pace; whether `--headless` takes
`--pre-roll-stepped` by default (it moves every golden after a boxed pre-roll, once) is the
parked question. **The reading:** departures over twenty runs, then one pass off at a time.
**Pick up:** when a golden or loop's check turns flaky. Long form in the archive.

## Windows draws the whole image two to three times darker than Linux

Noted 2026-11-15 (the owner's Windows run, v0.54.0, RTX on Vulkan, the window on the iGPU's
display): every scene about 2 to 3x darker. The code side is done (chore-surface-format: the
format and colour space logged and in `run.json`, 8-bit UNORM preferred, the exact sRGB decode;
the Windows run used `Bgra8Unorm` and a straight copy, so no code path explains it). **Left:** a
Windows and a Linux screenshot of the same pose compared by pixel values; equal bytes point at the
display or OS (HDR's SDR brightness, Vari-Bright). At the owner's next Windows check.
## The menu with a gamepad, in a window

Owed since Plan 0080's close (no pad at hand): one windowed run with a pad, Start through the
tree, South into the dig radius's edit mode, the D-pad stepping and repeating, East back, Select
for the stats. The headless tests cover the mapping. At the next window session with a pad.
## The F9 steps view drops the window to about 14 fps

Seen 2026-11-21 (`docs/plans/logs/0098.md`, scene A; RTX): the `steps` view drops the window to
about 14 fps and the compositor flags it unresponsive. Unread: the view's own pass, or a cheaper
path it disables. Pick up with the debug views (M7) or Plan 0138's editor.
## The forest dig at depth is checked by name on the RTX alone (2026-11-27)

From Plan 0105: the forest's bars at depth (`gpu_outdoor`'s `dig_depth::reading`) could not become
a soak test, since on lavapipe the rig's start alone took 25.5 minutes on a debug build. Lavapipe
holds the synthetic shaft and the fresh hole from above; no CI run sees the forest's sky at depth
or a dig into a shaft's wall from inside. **What it takes:** a forest rig that drains on lavapipe
inside the soak tier's time (unread: the drain's frame count there, whether a hole 7 m down holds
enough pixels at a quarter size); not an edited forest. **Until then** a plan that touches the held
estimate, the dig's hold or the temporal pass's dig path names those two readings on the RTX.
## `svet-dst`'s storm shrink fails under load (Plan 0129 close, 2026-12-05)

`storm::a_feed_that_skips_the_eviction_is_caught_and_shrunk_to_a_file` (Plan 0132) failed two
of three workspace quick runs at a 1-minute load of 16 to 19 during Plan 0129's tip check: the
shrunk file's replay read `pull` where the first run read `shadow`. It passed 3 of 3 alone, and
neither `svet-dst` nor `svet-world` differs from main there (`docs/plans/logs/0129.md`, Phase 5).
A deterministic shrink should not follow the load; something in the storm's run reads timing or
thread order. **What it takes:** the failing seed's two runs side by side, the check each step
reads, and the source of the order. **Pick up:** before the next plan in `svet-dst`.

## `the_underground_eye_streamed` passes without its leak, and its queue bakes one chunk in 240 frames (2026-11-26)

From Plan 0106's close (`docs/plans/logs/0106.md`, Phase 6b). The soak test bounds the direct
part's provisional leak at frames 60 and 240; on today's tree `direct` reads 0.0000 at every
frame, so the bounds hold with nothing to bound. Read, not explained: the whole stream is in place
at frame 1, and from frame 30 to 240 the queue's line stands at `baked 1 unbaked 925, depth 924,
waiting reach 16, hit chunks with no block 35`. **What it takes:** the queue's per-step line on
this rig for 240 frames (why 924 chunks stay unbaked; Plan 0109's blocked mark is a candidate);
then the causal form of the claim (the stream held behind a gate the test releases, as
`gpu_shutdown`'s `Gated` source). Not a simpler scene, no bound moved. **Pick up** before the next
plan that touches the column wait or the young visibility pair. Plan 0124 Phase 6b touches the
catch-up and adds a gated rig to `gpu_queue_reach` (the leak asserted before the release); this
soak test's own causal form is still owed.
## A second `Frame` on one rig does not drain its bake queue, and the dig rig's queue never drains

Two sightings, read in this order. **The dig rig** (Plan 0098's close): with the window's queue
flags the rig holds 102 to 107 chunks in view waiting after 30 000 frames on the RTX, because its
frames are submitted with no wait on the device, so its job loop reads back one submit in about
190 frames; "drained" and "waiting" are the same state on the RENOIR's runs. **What it takes:**
the rig's stepper polls the device a frame as the fly-through's loop does, then Plan 0098's landing
table read again on a truly drained queue. **A second `Frame`** (Plan 0094's Phases 1 and 2): on
the hills, the castle and the forest the queue did not drain in 30 000 stepped frames on a second
frame where a fresh process drained in 1200 to 3300; Plan 0094 runs every arm in its own process.
Read before any gate test shares a rig between two frames.
## A dug chunk's settled light differs from a one-shot bake

Read 2026-11-10 (Plan 0060 Phase 3, `a_dig_is_never_withdrawn`): after the dig settles, chunk
[2, 0, 0] differs from a one-shot bake of the edited world; the other chunks match. Not the
withdrawal and not the order (the same under both). A guess: a neighbour whose light reads the dug
chunk is not re-baked after the dig, or is re-baked before the dig's own job lands. **What it
takes:** a headless test that digs, settles and compares every chunk with a one-shot bake, then a
fix in the live queue's dirty-neighbour rule. Added at the owner's call (2026-11-11).
## Mouse pointing and text events for the apps' menu

Parked 2026-11-16 (Plan 0080's question 4). `svet_app::Input` reports no cursor position and no
text events, so the menu is keys, wheel and clicks, and its palette types from `KeyCode` (wrong
letters on a non-QWERTY layout). **What it takes:** `Input::cursor` from `CursorMoved`, the cursor
unlocked and shown while the menu is open (the Wayland grab quirks), a hit test per row,
`KeyEvent::text` as bytes for the filter. **Pick up** with "The in-window menu's future beside the
inspector" (Later apps), or when a non-QWERTY layout types wrong. A reference for the pointer-driven
form: The Far Lands' inventory panel (click into a slot, drag onto a slot, a search box;
[`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](../reviews/2026-12-02-far-lands-render-distance-and-menus-look.md), menus 1 and 2).
## A documentation site

Parked 2026-11-11 (owner: "will address this later"). A public site (Starlight, rustdoc beside
it, mermaid built in CI, a Pages workflow); Starlight's npm tree falls outside `cargo deny`, mdBook
is the lighter alternative, so an ADR. A cheap first step needs no site: four numbered guides in
`docs/` (get started, build, a first consumer, the threads), each under a page. **Pick up** when
the owner asks.
## A consumer's settings file in the render example

Parked 2026-11-12 (owner, at the settings-menu interview). The fly-through and the tester keep
render settings in a TOML file through an app-side field table
([Plan 0073](../plans/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md),
ADR-0058); the engine stays file-free (ADR-0055). An example showing a consumer doing the same
belongs in [Plan 0071](../plans/done/0071-the-consumers-path-a-render-example-a-renderer-tested-alone-names-and-errors.md)'s
render example or beside it. Pick up after Plan 0073 closes, if 0071 has not taken it.
## Per-job performance tracking: reserve, retire and scopes per streaming and bake job

From another voxel engine (2026-11-19): a job's scopes drawn over its reserve-to-retire span. Our
streaming workers and bake jobs are timed as stages and per-second lines, never as one job from
its queueing to its retirement, so a job that waits long and runs short reads the same as one that
runs long. **What it takes:** a job id and a reserve and retire frame index on each job, recorded
into the profiler's frames as a span on the job's worker lane; a tally of jobs retired late per
second on the HUD. Size S on top of Plan 0091, which leaves it here. **Pick up** after Plan 0091,
when a streaming or settle entry asks why a chunk arrived late.
## World-space debug lines: lines, boxes and a highlighted voxel over the frame

From another voxel engine (2026-11-19). We have a cutaway view, the HUD's text grid and the entity
mark (ADR-0074); no way to draw a chunk's box, a sweep's path, a light's reach or a job's chunk in
the world. **What it takes:** a line list the app fills each frame (world-space segments with a
colour), drawn by one pass after the composite and depth-tested against the hit buffer's distance;
`svet-render` owns the pass, the app owns the list. Size M. M7's debug views (material ids, coarse
grids, flags) need it as their canvas; Plan 0091 leaves it here. **Pick up** with the first M7
debug view, after Plan 0138.
## A typed command line in the window, on the inspector's words (2026-12-02)

From [`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](../reviews/2026-12-02-far-lands-render-distance-and-menus-look.md) (menu 4): a slash-command console
with a completion list of commands and their arguments (`/time set <sunrise|day|noon|...>`), a
history of answers, and unknown commands in red. Our palette finds and flips an entry but takes
no argument. **What it takes:** the palette accepts a typed line in Plan 0118's protocol words
(`set time 21:00`, `flip lamp`), completion from the key table, the answer as the notice row;
one grammar for the owner, the agents and the inspector; apps only. Needs text events ("Mouse
pointing and text events", above). **Owner-decided
2026-12-02 (a):** the palette accepts typed protocol lines with completion from the key table;
not dropped in favour of the inspector alone. **2026-12-11:** Plan 0138 Phase 3 builds the
console in the editor; the bare fly-through's palette waits on the owner's answer at Plan
0138's window (whether the `Tab` menu stays). **2026-12-12:** it stays, with the `F2` pages
(window 0138a). **Pick up:** now; Plan 0138 closed 2026-12-12.
## The editor: iterate after Plan 0138 (owner, 2026-12-12)

At window 0138a: "Editor is great, this is the way to go. We will iterate on it, but overall
good." Every region was kept and the arms picked (every group with a search, the glance over
the view, a click or `Tab` into the view); the `F11` look, the trackpad and the console drew
no comment of their own, so nothing names what the next round changes yet. **What it takes:**
a short interview on what he reaches for first in the editor, then a plan per round, each
ending in a window. **Pick up:** now;
[Plan 0138](../plans/done/0138-one-editor-window-around-the-fly-through.md) closed 2026-12-12.
