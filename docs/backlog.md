# Backlog

Ideas, parked questions and owed follow-ups that no plan, ADR or roadmap milestone carries yet.
This is the owner's parking lot: anything said in a session that is "later" lands here, dated,
so it is visible in the tree instead of in an agent's memory.

Rules:

- **One entry per idea**, dated when it was parked, with the context it came from, what it would
  take, and the condition for picking it up. Keep an entry under about ten lines; the long form
  goes in the plan or ADR that eventually takes it. Readings belong in `docs/nfr/` or a plan's
  log, not here.
- **An entry leaves when a plan or ADR takes it.** Replace its body with one line naming the plan
  or ADR while that plan is open; delete the line when the plan closes, or when the owner drops
  the idea. The roadmap still owns the milestones; an idea that becomes a milestone item moves
  there.
- **Anyone edits this file**, by hand, in the session the idea comes up. The architect reads it at
  every plan interview and close review and asks which entries are ripe. A new entry goes under
  the section of its kind; "Next up" holds only entries whose pick-up condition is met.

The sections: Next up, Look and light, Performance and the frame, World, streaming and
structures, Entities, Tooling, tests and process, Close-review leftovers by plan, Ideas from
another voxel engine, Later apps. Reviews of this file: `docs/reviews/*-backlog-review.md`.

## Next up

### The cave's ore at several brightnesses, a few veins as beacons (owner, 2026-12-03)

The owner: every ore piece in the cave glows at the same brightness; wants variety, and some
veins bright enough to act as a lighthouse. Today it is one row (`cave::ORE`, `ORE_EMISSION` in
`apps/flythrough/src/scene.rs`) placed by one noise threshold (`apps/flythrough/src/cave.rs`).
**What it takes:** app-side only (emission is per material row; the engine needs nothing new):
two or three ore rows (dim, the current, a rare beacon at several times the radiance), each vein
picked by a seeded low-frequency field so a vein reads as one; the beacon's reach through the
baked light and bloom (Plan 0119) read first, and whether a beacon also takes a slot in the light
list (ADR-0044) to light far. An owner window picks the ratios. **Order:** a small lane after
Plan 0071 merges, beside the API review.

### The API surface reviewed after Plan 0071 (owner, 2026-12-03)

The owner read Plan 0071's consumer guide: understandable, the engine reads deterministic and
easy to use, but the API surface needs a review once 0071 is in. **What it takes:** a fresh
architect review of every crate's public surface on main after the merge (names, groupings, what
is still internal made public, what a game needs and cannot reach, the first consumer's use),
written to `docs/reviews/`, its fixes as a plan for the owner. **Order:** right after 0071
merges, before the pass that amends plans drafted on old names, so those are amended once.

### Plan 0071's leftovers (close review, 2026-12-03)

The close review's minor findings; the API review above takes the first three.
- **The voxel scale is not yet in one place.** `World::voxel_size` feeds the headlamp
  (`LightSettings::headlamp_for`) and the audio probes, but `Sky::metres_per_voxel` and
  `RenderSettings`' `fsr2.metres_per_voxel` default to 0.1 on their own, `COLOUR_METRES_PER_VOXEL` is a
  constant, the fly-through hard-codes `METRES_PER_VOXEL = 0.1` and calls
  `LightSettings::headlamp()`, and `Mixer::new`, `Mixer::panning` and `taps` take the scale as an
  argument. `docs/consumer-guide.md`'s "The scale" calls it "one number the world carries" and
  named none of the render settings (the close added a line naming them). **What it takes:** a settings
  helper (`RenderSettings::for_world`, or the frame reading the world it is given) later.
- **The deprecated names go at v0.93.0.** Plan 0071's `#[deprecated(since = "0.92.0")]`
  aliases and forwarders (the light handle's, `debug`'s, the renames', `Frame::step`) are kept
  one minor; the CHANGELOG lists them.
- **The audio's `metres_per_voxel` arguments were removed, not deprecated** (`occlusion`,
  `reflections`, `Acoustics::update`); no consumer had code, so nothing broke. Noted for the
  API review's rule on breaks.
- **The examples write into the working directory** (`one_frame.png`, `knock.wav`) and
  `.gitignore` names neither: write under `target/`, or ignore the two names.
- **`gpu_one_frame`'s hash is pinned on this machine's lavapipe** (Mesa 26.2.5, LLVM 23.1.3),
  CI's is the pinned Mesa 26.2.6 build; the branch has not run on CI. If the first CI run after
  the merge reads another hash, re-pin it from CI (where goldens are blessed) or compare by the
  goldens' tolerance.
- **`budget_matches_the_apps_arithmetic` read 11.6 s in the close gate** (CPU, 4.5 s alone; the
  plan asked under 1 s): the three worlds' builds. "The gate tier's slowest tests" below takes it.

### The gate tier's slowest tests, cut or soak-marked (owner, 2026-12-02)

A gate tier takes 1188 to 1311 s at lane load (plan-0116, 0117, 0119 tip gates, 2026-12-01/02);
`node scripts/test-times.mjs` on plan-0117's tip gate log: 1681 tests, 48.7 min serial, 98 over
10 s holding 23.9 min of it (top: `gpu_sun` `an_absent_chunk_is_sky_to_the_sun` 48.1 s,
`gpu_walk` 38.6 s, `gpu_settings_rows` 31.6 s). A chore lane after the current lanes: read the
top 25 quiet (the soak line is judged at load under 2, not under lanes' builds), cut each one
whose cost is its scene's size (a smaller world, fewer frames, a shared fixture), soak-mark the
rest over the line. The same day the lanes' tip gate became the tip check and the gate tier runs
once per plan, in the close review.

### `replay::a_save_leaves_no_tmp_and_a_cut_save_keeps_its_whole_entries` times out under load (2026-12-01)

It runs the dig session before cutting the save: 5 to 12 s alone, 33 to 42 s (the quick tier's
timeout) at load 40 to 50, three times in three lanes on 2026-12-01. Either share one recorded
dig session across the replay tests (a fixture built once) or move it to the gate tier; read it
quiet before choosing.

### A wandering spider turns on the spot and does not travel (2026-11-27)

Done 2026-12-01 by chore-backlog-1201 (edc2326e).

### The README's images after the unattended close (owner, 2026-11-26)

From [Plan 0093](plans/done/0093-the-readme-rewrite-with-reproducible-screenshots-a-shot-manifest-a-shoot-script-and-an-image-gate.md)
(its "Amended 2026-11-26, late evening"; readings in `docs/plans/logs/0093.md`). The owner closed
it on his word ("use what we have as images, merge and push") without his second look. Left:

- **The `dig` loop after Plan 0105:** done 2026-12-01 by chore-backlog-1201 (48f1a997); its
  noise set (and `skylight`'s, which re-rendered to the same bytes) not read again: with the
  noise sets below.
- **The stepped pre-roll on the entries** (`--pre-roll-stepped`, in main since v0.79.0): the
  `flythrough` entries shoot on `--settled-start` with the wall box, so a still may hold the
  load-dependent patch ("Renders on the RTX that differ run to run", Tooling). The entries take
  the flag, `validate` asks for it, and every entry marked `unjudged` in `docs/images/shots.json`
  (`node scripts/check-images.mjs` names them) is read again. One `dig` render with it ran past
  the script's 300 s timeout; read why first.
- **`walkers` has no judged tolerance** (twice its largest pair is over a third of its smallest
  wrong share, the loop one frame late): a wrong picture scaled to the motion (the loop late by
  the frames at which its share passes three times the doubled pair; the yaw turned 2 degrees
  reads 0.526575), an architect's ruling. The loop was re-shot with the spider walking
  2026-12-01 (48f1a997, frames 0..180 every third, unjudged); its noise set is not read.
- **The noise sets kept by the script:** `--noise N` adds N renders to an entry's set, `--check`
  on unchanged sources offers its render to the set, a new set starts nearer fourteen renders
  than six. With the next re-shoot.
- **His glance at the page on GitHub** (each loop plays, the hero fits a 1080p width, the phone
  view): no command reads it. A loop that shows as a still takes its entry's GIF `fallback`.
- **A castle under the sun** (his "castle 2, maybe its better under sunlight"): the castle stands
  in the streamed cave and `--vox` is ignored on `--source outdoor`; a plan of its own, with "The
  castle: a Gothic church lit from above" (Look and light).
- The two README bullets that said more than the code: done 2026-12-01 by chore-backlog-1201
  (fb380894).
- **A full re-shoot after the look plans land** (owner, 2026-12-02: "at some point we will have
  to update readme pictures"). Bloom (Plan 0119), the grown trees (Plan 0116) and the tree models
  and regions (Plan 0122) change what the hero, `skylight` and the outdoor entries show. One
  chore once 0122 merges: re-shoot every entry in `docs/images/shots.json` with the stepped
  pre-roll above, add the Tracy still (a `manual` entry in `scripts/shoot-images.mjs`, owed
  since 2026-12-01) and the `hud` still, then the owner looks at the page on GitHub.
  **The owner's notes on the page (2026-12-02):** every still re-shot with bloom (Plan 0119);
  the hero (`banner`) keeps its composition (owner: "hero image by itself is fine"), but it
  shows the old grass and no colour change between voxels, which the engine no longer draws,
  so it is re-rendered at the same pose on the current defaults (Plan 0112's per-voxel colour
  layers, Plan 0115's grass, the grown trees); and the `walkers` loop is replaced: the spider climbing a crystal reads as
  erratic ("too erratic as it climbs on crystal"). Its replacement shows a calm walk on open
  ground or a wall, picked from candidates by the owner (with "A wandering spider turns on the
  spot", Next up, if the wander is the cause).
- **Stale after Plan 0119 (bloom, its close 2026-12-02):** `node scripts/shoot-images.mjs
  --check` on the close's tree (v0.89.0, RTX, one lock hold of 572 s) read 0 of 9 judged entries
  within tolerance: `hall` 0.496 (0.003), `lamp-cave` 0.702 (0.005), `canopy` 0.083 (0.006),
  `skylight` 0.177 (0.006), `spider-walk` 0.999 (0.01), `walker-walk` 0.999 (0.003), `chapel`
  0.888 (0), `castle` 0.701 (0.003), `hud` 0.635 (0.03); `dig` and `walkers` unjudged. The check
  does not split the bloom's share from what Plans 0112, 0115 and 0117 changed before it; the
  walks' near-total shares are more than a glow. All of them go in the re-shoot above.
- **Stale after Plan 0122 (its re-close 2026-12-03, `fa24f407` with v0.90.0 merged; the
  lineage of Plans 0113 to 0116 and 0121 with it):** `node scripts/shoot-images.mjs --check`
  (RTX, one lock hold of 276 s, load1 3.8) read 0 of 9 judged entries within tolerance: `hall`
  0.496 (0.003), `lamp-cave` 0.758 (0.005), `canopy` 0.782 (0.006), `skylight` 0.176 (0.006),
  `spider-walk` 0.999 (0.01), `walker-walk` 0.999 (0.003), `chapel` 0.888 (0), `castle` 0.705
  (0.003), `hud` 0.633 (0.03); `dig` and `walkers` unjudged. Against the Plan 0119 list only
  `canopy` (0.083 to 0.782; a guess: the trees re-placed by the scatter, Plan 0116) and `lamp-cave`
  moved much; the rest is bloom and the lamp's default. All of them go in the re-shoot above,
  which follows this merge.
- **The lamp chore (2026-12-02, chore-lamp):** the headlamp starts off and is a 2400 K bulb
  (`--lamp-kelvin`), so `canopy`, `skylight` and `castle` now render with the lamp off and `dig`
  and `lamp-cave` with a warm lamp; `--check` on its tip read the same 0 of 9 as above
  (`lamp-cave` 0.758, `canopy` 0.122, `castle` 0.705). Whether `castle` passes `--lamp on` is
  the owner's call at the re-shoot.

### Plan 0090 owes a stamp scene (a freshly placed castle under the sky) and a reading of the key mean's fade-in against `F`

Parked 2026-11-18 from Plan 0083's window 83b (25.png: inside a castle placed from the belt a
moment before, walls clipped white and blue, the vault dark and grainy, "castle flickers badly")
and Plan 0086's flicker amendment (the stamped chunks baked behind the carve's dig ring; Phases 21
(a) and 21a took the fix). Owed: an architect amendment to
[Plan 0090](plans/0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md)
before its lane; its scene table has the castle's hall with no sky, not a stamp under one.
(1) A scene: a prefab stamped on the hills at noon, the eye inside, counting the pixels that
break rules 1 to 5 over its settle, by source. (2) The key mean's fade-in at an edit-cast shadow
outside its box against the `F` the owner calibrates in Phase 5; under ADR-0082's defaults the
light pass keeps no screen history, so this applies with light history on only, and the
amendment says whether it still earns a scene. **Pick up:** before Plan 0090's lane (after 0092).

### The soak tier's two open readings (chore-soak, 2026-11-30)

The 2026-11-30 soak fix (branch `chore-soak`) greened nine tests that ADR-0082's history-off
default and Plan 0097's highlight cap had broken unseen (the gate never runs soak tests). For the
architect: `gpu_sun` `a_far_staircase_keeps_its_history` reads the "stair rules off" arm the same
as "on" (0.0004) with light history opted in, and only "on" is asserted, so the test may no
longer show the stair rules matter; `gpu_exposure`'s vein pose meters -11.07 EV lamp-off (below
`max`'s clamp), not the documented about -4.9, so the pose may no longer test its regime (it runs
with `highlight_percentile: 0`). The three castle profile goldens were re-blessed for the
history-off grain (pairs in `docs/references/local/soak-2026-11-30/`, local only).

### GPU tests skip as passes outside CI (2026-12-02 review)

`docs/reviews/2026-12-02-codebase-health.md` section 4. `test_support::missing()`
(`crates/svet-render/src/test_support.rs:39`) prints "skipped" and the test returns green unless
`SVET_REQUIRE_SOFTWARE_ADAPTER=1`. CI sets it; `scripts/test-changed.mjs` and the local gate
command do not, so a run with lavapipe hidden is a green gpu tier that tested nothing (about 625
sites). Folds in the 2026-11-17 entry on `gpu_path.rs` and `gpu_frame_waits.rs`, which spawn
the fly-through and lack the check. **What it takes:** set the variable in `test-changed.mjs
--profile gpu` and the gate's documented command, one helper for the spawning tests. A dev chore.

### Comment, manifest and index drift found by the 2026-11-12 review

Parked 2026-11-12; still there 2026-12-02. `apps/flythrough/examples/world_budget.rs` describes
ADR-0011's attribute pages and planes (25 "contour" lines; line 428 prints a `contour` argument
that is `field: bool` at `scene.rs:194`); `crates/svet-world/Cargo.toml` and
`crates/svet-render/Cargo.toml` carry `description = "placeholder; see docs/roadmap.md"` and no
crate sets `publish = false`; `svet-render/tests/gpu_frame.rs` calls `lamp_bounce` off "the
default", which is the library's and not the fly-through's. ("Reservoir" left this entry
2026-12-02: `emissive.wgsl:120-157` is a live mechanism.) A dev chore of one commit.

### The private-intra-doc-link warnings in `cargo doc -p svet-render`

Noted 2026-11-17 from Plan 0069 Phase 2 (`cargo doc -p svet-render --no-deps` printed 64
`private_intra_doc_links` warnings; the owner: a separate chore). **What it takes:** make each
linked item `pub`, or a plain code span, then `RUSTDOCFLAGS=-D warnings` on the doc build in CI
so the count cannot grow again. A dev chore.

### A script test needs `target/` to exist (2026-11-27)

`scripts/shoot-images.test.mjs`, "the CLI prints a candidate's commands...", makes its temporary
directory inside `target/`, which exists only after a cargo build; CI builds first, a fresh
checkout fails. Owed: the directory under the system's temporary folder, or `target/` created.

### The old hero example still writes `docs/images/hero.png` by default (2026-11-27)

`apps/flythrough/examples/hero.rs`, `out_path`: without `--out` it writes a file Plan 0093
removed; `node scripts/check-images.mjs` refuses it, so it cannot slip into a commit. **What it
takes:** the default under `target/` (one line), or the example retired if nothing reads its shots
(`--shot all` and `--carve` have readers in older plans' logs; check first).

### `--adapter NAME` that matches nothing falls back silently

Noted 2026-11-17 (Plan 0032's readings): `--adapter radeon` matched no adapter name on the dev box
and the fly-through ran on the RTX without a word, so a reading was labelled with the wrong
machine (`svet_app::pick_adapter` takes the first name containing the substring). **Chore:** refuse
(or print the adapters and exit) when nothing matches, match case-insensitively, and accept the
short names the tests' `SVET_TEST_ADAPTER` takes.

### The profile row's `restart for:` names live fields

Noted 2026-11-17 at Plan 0080's close: after a toggle, the render profile row lists live fields
as waiting for a restart (`profile: performance, restart for: lighting.lamp, build.record_chunks`).
`Run::cycle_profile` (`apps/flythrough/src/run/profile.rs`) takes the pending list from
`RenderSettings::changed_fields` against the live settings, toggles included, and
`build.record_chunks` (which the fly-through sizes itself) shows on every cycle. **Chore:** filter
the pending list to the `Rebuild` class and to fields the fly-through does not set itself, with a
test that flips the lamp and cycles. With Plan 0073's settings pages, which show the same classes.

## Look and light

### The castle: a Gothic church lit from above, and a crusader fortress (owner, 2026-11-29)

**Taken 2026-12-01 by [Plan 0120](plans/0120-the-castle-rebuilt-under-the-sun-a-gothic-church-lit-from-above-and-a-crusader-fortress.md) (draft)**; the body stays until its go.

The owner asked for a castle rebuild (`apps/flythrough/src/castle.rs`: integer parts, 8 palette
slots, one blue glass, stamped in a cave hall, so no daylight reaches it). **His brief:** the
church "lighted up with a lot of lights that are coming from the top, with beautiful mosaics and
stained glass", in the Gothic manner; "for the rest of castle just use all imagination and
inspiration from crusades castle on middle east".

**Recommendations (not rulings):** the church as a three-storey wall (arcade, triforium,
clerestory), side aisles, a transept with a lantern tower, an apse with an ambulatory, lierne
vaults with bosses, clustered piers, flying buttresses and pinnacles; light from above as self-lit
stained glass in the clerestory and apse (emitters in several hues: medallions, borders, rose
tracery), a lantern and an oculus, few candles at floor level; a Byzantine gold-ground mosaic in
the apse and a Cosmatesque geometric floor; the fortress after Krak des Chevaliers, Margat, Kerak
and Atlit (concentric walls, a talus glacis, round towers with machicolations, a bent entrance
ramp, honey limestone with basalt and ablaq bands, flat roof terraces, a great hall with a loggia,
cisterns, stables, a windmill on the wall, palms and mashrabiya).

**What it takes:** about 20 palette slots; coloured emitter materials checked against the light
list's capacity; new parts in `castle.rs` with its goldens re-blessed. Sunlight through coloured
glass needs the castle outdoors (`--vox` is ignored outdoors today; Plan 0114's ruins world is the
place) and coloured transmission: engine work and an ADR. **Pick up:** an architect plan when the
owner says; start with the clerestory glass, the apse, the mosaic and the floor. Pair with bloom
("Bloom from HDR emission", Ideas).

### Tall grass, wind and variety: a separate plan; Plan 0081 is parked (owner, 2026-11-29)

The owner parked Plan 0081's lane on 2026-11-29 ("park it for now, and come back later as a
separate plan"). Branch `plan-0081` stays at 8e8198f4, unmerged; `docs/plans/logs/0081.md` holds
every reading and verdict (the two 3f'' riser bars at 99 % still fail: 97.5 % and 95.9 %).

**What the windows showed:** tall blades (`[2,6]@16`, his pick) are cut at every edge (flat tops
at the next step's floor, crests against the sky, the side of a dug hole), and the cut moves with
the view, because the layer finds blades only within the cells near a ray's hit; the wind should
be stronger (8,3 over 3,1) with a noise function and a direction, and the far grass wobbles; the
grass is "too uniform"; `[2,8]` with clumps and patches "flickers a bit".

**What it takes:** a design for tall grass (short blades on Floor with tall on Rich, a march over
the whole frame, or tall growth as voxels, which iolite's "in action" video shows as thick blades
of real voxels never cut at an edge: read it first); a wind field with direction and noise;
variety (colour, density, bare patches, a mix of kinds); a cure for the far wobble. A second
witness for growth as voxels: the micro voxel landscapes video's blades are one-voxel columns in
two or three hues a patch, never cut ([`reviews/2026-12-02-micro-voxel-landscapes-look.md`](reviews/2026-12-02-micro-voxel-landscapes-look.md), trait 7).

**Also owed to this plan (owner, 2026-12-01):** Plan 0115's Phase 6, the rich forms `Leaf` and
`Hang`: two element kinds in the detail layer's style table, a style row each for the foliage and
vine rows, faded with its band and swayed by its wind, `Profile::RICH_FIELDS` (Plan 0112) gaining
their switch. Cost, from Plan 0081's log (brief 3f' bar 5, RTX, Floor, 1080p): the layer on top
faces read 0.97 to 1.25 ms over off; side faces added 0.5 to 1.1 ms; `Leaf` runs on every face of
every clump, so about 2 to 3 ms at Rich, a third to a half of Plan 0112's 6.0 ms Rich forms line.
Done when: the style table round-trips both kinds and Plan 0112's
`the_rich_profile_differs_from_floor_only_in_its_listed_fields` holds; a `Hang` element's lowest
point at wind 0 is its row's length below the face within one 32nd of a voxel (GPU probe test);
cost at Rich on the RTX on the hills and the ruins, stillness at wind 0, a `vegetation_rich.png`
golden on lavapipe (SSIM 0.98) after its window.

**Pick up:** a new architect plan when the owner says, after Plan 0115's Phases 1 to 5 have shown
what growth as voxels gives. Read Plan 0081's log first.

### Distant trees that do not wobble: a stable far representation (owner, 2026-11-22)

What is left of the wobble after Plan 0098's calm picks: sparse leaves at 15 to 60 m flip between
jitter positions under FSR 2 while moving (the owner at W2: "not too bad"; `far light wide` "not
calmer", a setting, off). He rejected changing models ("we don't know what models will be used in
the end and can't simplify models") and wants distant things not re-decided every frame ("maybe
use rasterised objects when they are in distance"). Three ways, none measured: (1) a cached or
rasterized stand-in at distance, folded by the owner into
[Plan 0033](plans/0033-far-field-clipmap-to-a-kilometre.md) (its question 3: no stand-in in that
plan; Phase 9's flight at `r_full` 10 is the arm; see "A hybrid far field", Ideas); (2) partial
coverage in the far voxel data (a canopy cell answers a share of leaf; risk: soft trees); (3) no
jitter in the far band (far rays through the pixel centre; Plan 0098 Phase 5's unbuilt `far
jitter` arm, which wants a small phase since the hit pass has no previous hit to read). Proposed
order: 3, then 2, 1 with Plan 0033. **Pick up:** with Plan 0033's render half; a plan that takes
this takes the next entry too.
**Read 2026-12-01** at Plan 0033's amendment: the 15 to 60 m band lies inside the near field under
either drawing of the far field; the arm there stays Phase 9's flight at `r_full` 10, and beyond
`s_1` a far tree is its envelope's cells under both arms of brief 0.

### Sunlit tree crowns sparkle in motion under the defaults (owner, 2026-11-26)

Parked at [Plan 0104](plans/done/0104-the-wobble-anchored-to-the-owners-eye-clips-he-ranks-a-measure-that-ranks-them-then-the-remedy.md)'s
close ("there is wobble on trees that are lighted, top left corner during movement"; "dots
sparkling, or maybe its changing brightness on distant trees that were lighted"). Anchors: clips
`C-a.mkv`, `C-b.mkv`, his screenshots and `map-C-a-c1.png` under `live/anchor-0104/` (untracked;
rendered again by `SVET_CLIP=C:default` and `C:ray`, `gpu_wobble/clips.rs`). Not shown to be the
sun's shadow (`key cover ray` scores a tenth over the defaults, the same on the sunlit leaves
alone); no measure ranks it. Likely a crown at that size is sparse lit leaves over dark gaps whose
samples change with the camera: the entry above, nearer. **A plan reads first:** a blind pair at
the canopy start, the defaults against the upscaler off at the internal size (widen the clip rig's
`native` arm to `C`); the same clip with the key light off (sparkle still there is geometry); the
far rays through the pixel centre. It starts with an interview: dots or brightness, at what
distance.

### A second of settling after a turn: FSR 2's history (owner, 2026-11-26)

Parked at Plan 0104's close ("change in shadow is clearly seen towards the end of tunnel"; clip
`S`, the hold after the 60-degree turn, frame 413). Anchors under `live/anchor-0104/`
(`SVET_CLIP=S:default` and `S:native`, `SVET_MEASURE=control`). **Read:** it is the upscaler's:
frames 398 against 440 with the exposure pinned, outline pixels, 22.05 levels mean with FSR 2 at
1.5 against 0.007 with no upscaler at the same internal size; two seconds later 2.27 against
0.000; every geometric edge changes alike. The exposure settling after the turn is a second,
smaller part (2.70 levels unpinned against 0.08). **A plan reads first:** the same frame pair under
`render scale` 1 and 2 and `jitter phases` 8 and 32, and with FSR 2's history reset at the turn
against kept, to say whether it is history refilled after disocclusion or a wrong motion or
reactive input at edges; then the owner's eye on a clip pair. **Pick up:** when he names it again,
or with the crowns' plan if that one takes the upscaler's inputs.

### The sun's term at small faces: the wobble in motion, the near shadow's hole, sun under cover near (2026-11-25)

What [Plan 0104](plans/done/0104-the-wobble-anchored-to-the-owners-eye-clips-he-ranks-a-measure-that-ranks-them-then-the-remedy.md)
left (closed 2026-11-26 with no remedy; the defaults "almost good, esp Tb"):

- **The edge of light stepping on slopes** is close to gone under the defaults and clearest with
  no upscaler. A provisional reading: the share of a world unit's frame pairs a quarter second
  apart whose lit share differs by over a tenth (`gpu_wobble/measure.rs`, `SVET_MEASURE=T-a,T-b`:
  `T a` 0.01507 against `T b` 0.01123, his order). It is a measure once it ranks a second pair he
  ranked blind.
- **The near shadow's hole:** the column horizon is read 2.5 voxels off the face, so a caster
  inside the lift casts nothing (16.4 % of the terraces' key-lit pixels read lit where 64 disc rays
  read shadow; Plan 0100 Phase 5b). The arm is a contact ray a few voxels long, an ADR over
  ADR-0084's "a cover source only adds".
- **Sun under cover as a default** was not taken: `key cover ray` stays a setting, off; `key cover
  record`, `key at` and `key horizon walk` were removed (ADR-0084's Outcome).
- **Untried remedies** (the plan's "After Phase 4"): the sun's term at the internal rate, the
  cosine's step at face edges, the 0-or-1 horizon, `lit_at`'s nearest tap, FSR 2 as the only
  antialiasing in motion, the contact ray; a clip with the key light off cuts across the first
  three and is the first to render.
- **A uniform word no pass reads:** `Params::column_top` and `GpuWorld::column_top_max` (with
  the column map's `top_max`) stay from the removed `key horizon walk`. Remove them with the next
  change to the frame's uniform block, unless a plan reads the window's highest top.

**Pick up** when the owner asks for the hole, for sun under cover, or names the stepping edge.
The anchors: `live/anchor-0104/` (untracked; checksums and the spec in
[`logs/0104.md`](plans/logs/0104.md), "Phase 6").

### The sun's shadow near under the calm defaults: soft, true under cover, no screen history (2026-11-23)

From Plan 0098's W3 (the requirement, steady sun patches under canopies, went to Plan 0100; light
history on was rejected). Left, none read, for a plan when the owner asks for a penumbra or a
consumer renders with no bake: a penumbra of the disc's true width (the key light on a world face
is the column map's horizon at every distance, a hard edge but for the ramp; a true ray near seams
against the column where they disagree, and a running mean is the history ADR-0082 removed); a
shadow's edge on an entity or a field surface (the raw disc sample, one ray a frame, unread); the
sky term under cover with no store bound or before a bake lands (such a face has no sky light; the
sky ray cast where no record is fresh is never shown with the history off, but the dig hold reads
it, so skipping it needs the hold's box as its exception).

### A dig's landing: the slight colour change, and the dig delayed until its light is ready (owner, 2026-11-24)

Under `--dig-hold on` the owner accepts the dig ("so much better, not ideal but acceptable";
"change of color is there, but slight"). Left: the held estimate's distance from the baked record,
shown as one 4-frame fade when ring 1 lands, and again smaller at the chunk's second job (the soak
image test's sequence B: 3.01 % of the hole's pixels over 4 levels above and 4.72 % below their
settled value; nothing under 32 levels; the histogram in `docs/plans/logs/0098.md`). Parked, not
needed now (owner); the flash at depth was Plan 0105's.

- **Way 1, a held value nearer the landed one:** more rays, the brick's own emitters, or the
  chunk's coarse answer as a second term in `bake/held.rs`; Plan 0098 Phase 14's error table is
  the instrument.
- **Way 2, the owner's delay (staged records):** the old picture held until the dig's light is
  ready (2 to 3 frames on the RTX, about 6 on the Radeon); feasible only with staged mirror
  records (a two-phase commit in `gpu_world` under ADR-0013 and ADR-0022), so a plan with its own
  ADR; the design and five rejected lines are in Plan 0098's "Amendment at window 98d" and
  ADR-0082's Outcome.
- **Two switches with no fade:** a new dig into a chunk whose fade still runs ends that fade with
  a step (`take_boxes`, `bake/queue/digs.rs`); a stale ring record steps to its re-bake's in one
  frame (under 4 levels, Plan 0098 Phase 8).

**Pick up** if the owner asks, or a consumer's digging reads as a flicker.

### `depth` on the present tree flashes slightly more than on 2026-11-26's binary (2026-11-27)

From [Plan 0105](plans/done/0105-the-digs-flash-at-depth-a-held-estimate-that-follows-the-holes-own-light.md)'s
blind look (`docs/plans/logs/0105.md`, "Phase 7b4"): blind, the owner read `7b1725c2` as flashing
less than `e1060437`, then accepted the present one ("b is acceptable as well"). Cause not found.
Established: an ordinary dig's held bytes are equal by the code; the two launches differed (lamp,
queue depth, time of day); the dig's frame is longer in the new binaries (the render thread's
wait 9 to 10 ms median against 13 to 19). Candidates, none read: the longer dig frame, the deeper
queue behind a dig, `store_dig_held` at an ordinary dig, F1's drop in a burst, chains of digs.
**The reading (dev, no source change):** his flight headless on both binaries, alone under the
lock on the RTX (`--source outdoor --spawn forest --trees forest --time 15:00 --profile floor
--lamp off`, the eye straight down, a dozen digs four frames apart from frame 300, lockstep and
thread, one `--still` a run), the whiter and darker shares in the dig's region as Phase 7b2
printed them; then the intermediate commits (`d7cf21c4`, `7786593a`, `92f3aff5`, `421609a9`,
`55432ec1`, `6dfc0b1a`, `595d211a`) only if the pair differs. **Pick up** when the owner says the
dig bothers him again, or with the next plan that edits the queue's step at an edit.

### The exposure is too bright at the beginning of a dug tunnel (owner, 2026-11-27)

Looking down a pit he had just dug (forest at 15:00, floor, bake thread on, `depth`): "exposure is
too bright on beginning of tunnel"; the pit's upper walls read a light blue-grey around a black
bottom. Not attributed. Candidates: the exposure metering on a frame that is mostly the pit's dark
interior (the mouth over-exposes), the sky visibility the walls near the mouth hold, the far-normal
band. His to judge again after a reading names the cause. Screenshot:
`live/owner-notes/2026-11-27-pit-mouth-exposure.png` in the main checkout.

### How dug interiors should look: darker, less sky than the true aperture

Parked 2026-11-20 by the owner (Plan 0094's window 94a: "the hole reads lit"; a radius-0.5 m
hole's floor blue-grey under a shaded hill, walls dark brown). **Read (Plan 0094 Phase 7a,
`gpu_sun` `reading::the_dug_floors_baked_visibility_against_its_aperture`): `geometry`.** The
record is right for its cell, but the cell is the 8-voxel brick: a radius-5 sphere's record
reads 0.718 where the bowl's own faces see 0.473, so a small hole's floor shows the brick's mean.
The owner's call: even a correct aperture is not the look; a dug interior should read darker and
take less sky than the geometry gives. Candidates: the walls' bounce folded into the floor's
record, a darker soil row (a consumer's palette), an occlusion term at concave faces from the
column map or the coarse grid. A look plan; read first on the 94a scenes (the hills at 16:00, the
forest at `10,180`) with the true aperture printed beside the stored value.

### The sky record's one step in a dark cave mouth: black, or tens of display levels (2026-11-27, arithmetic, unread)

A record's sky visibility is a `u8` from at most 256 rays a brick direction, so the least light a
baked face can show is 1/255 of the open sky's irradiance: 0.60 at noon (152.8 for open ground,
[`logs/0086.md`](plans/logs/0086.md)), 87 times the 6.8e-3 that shows deep in the tunnel, so tens
of display levels once the eye has opened to the dark. Where the truth is between a tenth of a
step and a step (the tunnel between stations 5 and 6, the last metre of light in any cave mouth or
pit), a brick direction holds 0, 1 or 2 by the luck of its rays. Nobody has reported it; a still
pattern, not a flicker. **First:** one headless still of the tunnel at station 5.5 facing in,
beside the same pose with no store and `light history on` as the reference; blotches a brick wide
in the first alone make it a look matter. **If real:** a wider visibility word where the value is
small (the record has two spare bytes, ADR-0070), more sky rays where 256 find few, or a floor
under which the read fades to the column's answer. **Pick up** if the owner names blotches or a
hard edge inside a cave mouth, or with the next plan on the sky channel's record.

### A black band between the forest canopy and the sky, seen from 20 m up (2026-11-26)

Plan 0093's hero candidate 9 (20 m above the forest floor at sunset, lamp off; the command in
`docs/plans/logs/0093.md`): a black band across the whole width between the canopy's top and the
sky. Unread: the residency's edge (absent is sky, so a dark band is terrain or canopy in shadow),
the far normal's band, the fog's lower bound, or the sky's horizon term below the eye. **What it
takes:** the still, the same pose at noon and with `--far-normal` off, a strip across the band.
A visible fault at any high viewpoint. **Pick up:** with Plan 0033's render half, which changes
what lies beyond the residency.

### The baked key record's cell blend carries light across a shadow edge

Found 2026-11-22 (branch `diag-leak`, its log `docs/plans/logs/diag-leak.md` on that branch;
window 97b: a blinking sunlit wall and a white patch in a dark tunnel). With the far estimate
forced on every face, `KeyFar::Baked`'s blend between brick-direction cells (ADR-0079) puts 12 225
px bright where the truth is shadowed, against 912 for the column map's horizon. Neither symptom
reproduced headless. Under Plan 0098's defaults the column's horizon is the key at every distance,
so the record is off by default; Plan 0100 reads it far where the column reads shadow (ADR-0084).
**What it takes:** a debug view of each pixel's key source tag to catch the lit state live; then a
blend that does not cross a shadow edge (the own cell only, gated by the cells' agreement, or a
finer record). The white patch from the spawn is real light through a roof slot of the generator
(the valley dips under the tunnel's crown over x 192 to 266): the owner's call to close.

### A mip by majority can drop a roof one or two voxels thick

Raised 2026-11-22, untested: at LOD 1 the mip's majority rule may remove a 1 to 2 voxel roof (the
tunnel at x 266 to 290) and let the sun into an enclosed place at a distance. Any far geometry
read from a coarser mip (far hits, visibility) wants "any solid" coverage, not the majority.
**What it takes:** a CPU test of the mip of a one-voxel slab over air, and a reading of the far
shadow under it. **Pick up:** with Plan 0033's render half, which reads coarser mips for far hits.

### The fired lights' grain: the list lights' visibility on a running mean

Parked 2026-11-18 (Plan 0086 Phase 22, "when I shoot light, walls becoming grainy"; Phase 16 read
it as the list lights', not the sky's: five lights fired, the lit patch's p99 change 25 to 28
levels in flight and 5 to 6 at rest, the same with the sky off). In flight the list changes every
frame and `LIGHTING_LIGHTS_CHANGED` takes the direct part's sample as it is. **What it takes:** the
list lights' shadow visibility on a running mean of its own, reprojected and reset where the light
moves; a running mean is a screen history, which ADR-0082 took out of the default pass, so the
mechanism is chosen again under that ADR after the grain is read under today's defaults. **Pick
up** when a consumer fires lights at walls in the dark, or the owner calls the grain.

### Settle early: a coarse area answer where an estimate is not still, and a hold once it is

The owner's principle (2026-11-19): while an estimate is young or restarting, show a coarse answer
pooled over its neighbourhood and narrow it as it ages; once still, hold it and move only through
one fade. It is ADR-0076 rule 6 (Plan 0094); the hold at the cap was rejected at window 94a and
removed (ADR-0076's Alternative F), the age-weighted pool is off by default. **Places it might
still apply, each unread:** the exposure (a hold within 1/64 EV), the lamp channel (hold a probe
within its band), the denoiser's footprint (wide while the variance is young), the fired lights'
grain (above), the entity lighting (a part's coarse grain holds its light until it moves), the far
field and LOD transitions (hold a tile's value across a mip switch, fade the switch). Pick up per
place when its flicker is read; Plan 0090's counter names the places.

### A held fallback still moves on screen

Parked 2026-11-05 (the ruling on `the_vein_wall_patches_are_counted`): with every hit a fallback,
the accumulation is bit-identical over the window yet the filter reads 90.95 patches a step and
the composite 51.10; by a code read `temporal.wgsl` keeps blending each frame's noisy sample into
the moments after the emissive part holds, and `atrous.wgsl` weights its taps by that variance.
Glass and the field look may shimmer at rest. ADR-0082 has since taken the screen history out of
the default pass. **What it takes:** read a glass pane at rest under today's defaults; then hold
the moments with the mean, or pass a held part around the filter.

### A `Uniform` emitter brick gives no light samples

Noted 2026-11-13: `note_lights` scans `Full` bricks only, so a brick made entirely of one emissive
material contributes no light samples, even on its faces toward air. Not seen on screen. A look
check: a solid emissive block of 8 or more voxels a side in the cave beside a hollow one.

### Overlapping coloured lights go white: a hue-keeping tone map

Parked 2026-11-15 (Plan 0058's re-window; the owner: "not sure colours mix well"). Two lights at
600 overlap as white with cyan only on the edge: auto exposure sits at its +4 EV ceiling, so every
channel clips; the lights add correctly, the per-channel clip loses the hue. The Crystal Islands
frames clip the same way ([`reviews/2026-11-20-crystal-islands-look.md`](reviews/2026-11-20-crystal-islands-look.md),
trait 2), so this is ranked second of that review's levers, after Plan 0112's colour layers.
**What it takes:** a tone map that desaturates toward white past a luminance shoulder (hue kept),
or dimmer lights; either moves goldens and is the owner's eye. **Pick up:** the look plan after
Plan 0112.

### The target look: overgrown ruins in canyons, from wbk's Vulkan voxel renderer

Taken 2026-11-28 by ADR-0090 (floor and rich forms, a Rich profile) and Plans 0112 to 0116,
approved 2026-12-01 (`plans/README.md`, "From 2026-12-01").

### Vegetation and overgrowth in the far field (2026-11-28)

Taken 2026-12-01 by Plan 0113 (closed 2026-12-01: decoration rules on the coarse grid; the seam's
on-screen check owed to Plan 0033's brief 7), Plan 0115 (strands vanish by the half rule; blobs ride the far
copies) and [Plan 0116](plans/0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md)
Phase 5 (far prefabs from each item's mips or supplied; ADR-0091 rejects a density field).

### Mip exposure at a chunk face: a surface on the face between two chunks downsamples to the material below (Plan 0113 Phase 4, 2026-12-01)

The `Half` downsample reads exposure inside its own chunk, so a voxel whose air neighbour sits
in the next chunk is not exposed; a cell whose exposed children all lie on that face falls back
to the all-children majority (ties to the lower id). On terrain, a thin surface material (moss,
snow, sand over stone) vanishes from the mips on every chunk-face layer, a band every 6.4 m of
height at distance. Plan 0113's decorated slab at `z = 64` read 0 moss cells against 4096 on
the coarse grid. Fix in the mips (read the neighbour chunk's face, or the coarse grid's
exposure); measure the on-screen band first.

### FSR 2's accumulation past AMD's cap for still pixels

Parked 2026-11-28 (owner: "all recommended", Plan 0081's 3b question 3). The grass's shimmer at
wind 0 is FSR 2's accumulation rippling over jittered sub-pixel contrast: a new sample enters at
about 1 - 0.974 of a pixel's history, so a pixel alternating between element and face moves by its
contrast times that share each frame. Letting a still pixel accumulate past AMD's cap (ADR-0034)
would roughly halve the ripple across the whole image. **What it takes:** a spike beside a
stillness plan, measured on Plan 0090's scenes and 3c's rig (`mod reading` of
`apps/flythrough/tests/gpu_detail.rs`).

### Darker scenes, and light intensity varied by seed

Noted 2026-11-15 (owner: "we should make lights darker, or random in darkness as well"). What is
left is a seeded per-light intensity spread in the test scenes (consumer side: the scale over the
table is ADR-0045, the per-light intensity ADR-0044; the randomness belongs to the scene's seed).
The Crystal Islands caves sit one to two EV under our key with dimmer, more varied emitters
(that review's trait 3). Pick up after the Windows brightness entry (Tooling) is explained, so
"darker" is judged on a correct image.

### A cheaper `absorb` canopy shadow

Parked 2026-11-18 (Plan 0086 Phase 15; "shadows are good but fps dropped significantly":
`absorb` stays a setting, off). As built, the forest's light pass reads 17.4 to 18.1 ms on the RTX
against 4.1 to 4.5 and 87.7 to 88.3 ms on the RENOIR against 18.4 to 20.3
(`docs/plans/logs/0086.md`, Phase 14 bar 4): every shadow ray steps voxel by voxel inside every
leaf brick, and 49 % of the canopy's brick projection holds columns with no leaf voxel. **What it
takes:** a per-brick leaf density (one byte from the mirror's masks at upload, or the 2^3 coarse
masks' count) so the walk steps bricks and adds `sigma x fill x path`; a brick-scale blur of the
voxel truth, which also fills the no-leaf columns. **Pick up** when a canopy's continuous shadow
is wanted as a default or by a consumer (the ruins world has trees), with Phase 14's rig as the bar.

### Light shafts inside structures: visible sun beams through openings

Noted 2026-11-20 by the owner inside the castle's keep ("it would be nice in the future rays of
light inside such structures"). A low-resolution in-scattering march along the view ray that
samples the key light's shadow, temporally stable (no grain while it converges). Belongs with
Plan 0035's volumetrics (ADR-0030's cloud shell), though that plan lists light shafts through
cloud gaps as out of scope, so no plan carries them. **Outdoors too (2026-12-02):** the micro
voxel landscapes video shows faint sun shafts through haze between forest trunks and over a
river ([`reviews/2026-12-02-micro-voxel-landscapes-look.md`](reviews/2026-12-02-micro-voxel-landscapes-look.md), trait 4); same march, the haze as its medium.
Cost unmeasured; the slow adapter against `docs/nfr.md` section 2's headroom. **Pick up:** as an
arm of Plan 0035's cloud phases, or with the castle plan.

### Weather thickens the haze: snow and storm pull the horizon in (2026-12-02)

From the MishMash clouds-and-weather review
([`docs/reviews/2026-12-02-micro-voxel-clouds-and-weather-look.md`](reviews/2026-12-02-micro-voxel-clouds-and-weather-look.md),
trait W1): its snow and storm read as weather mostly because the haze closes to 30 to 150 m with
them. Plan 0036's `WeatherState` drives the clouds and nothing in Plan 0035's aerial volume.
**What it takes:** a haze target in `WeatherState`, stepped by the same ticks, scaling the
aerial volume's Mie and height-fog density (0035's 2026-11-28 Rich term, then needed on every
profile in a weather-only form). Small. **Pick up:** as an amendment at Plan 0036's re-read,
after 0035 brief 5a has shown the volume (the review's owner question 1). **Owner,
2026-12-02: taken.** Plan 0036's section "Amended 2026-12-02 (owner, video reviews)" holds the
field, the visibility floor and the bars (and finds the 32-slice volume too coarse for a 150 m
haze, so an analytic per-pixel term is recommended); its re-read after brief 5a writes them into
the phases, and this entry leaves then.

### Snow and wetness per place: melt around heat, a cover map (2026-12-02)

Same review, trait W3: snow lies everywhere but a soft-edged patch around torches. Plan 0036's
snow cover and wetness are one level for the view; its Followups name only a per-place rain
rate. **What it takes:** a per-place multiplier on cover and wetness, from a 2D map the game
supplies around the camera or from ADR-0044's list lights flagged as heat. Cosmetic, client-only
(ADR-0031). Also seen: whole plants white on every side (a palette swap there; 0036's gradient
leaves blade sides green). **Pick up:** after Plan 0036's window, when a surface consumer asks.

### Smoke and valley fog: a game-writable local media volume (wanted, owner 2026-12-02)

**Wanted (owner, 2026-12-02): "we will definitely need smoke and valley fog."** Not parked: an
engine mechanism to design. This entry folds three that came before it: the clouds review's
"cloud density from a coarse world grid" (trait C4 of
[`reviews/2026-12-02-micro-voxel-clouds-and-weather-look.md`](reviews/2026-12-02-micro-voxel-clouds-and-weather-look.md)),
the landscapes review's "clouds among the peaks and fog banks in valleys" (trait 3 of
[`reviews/2026-12-02-micro-voxel-landscapes-look.md`](reviews/2026-12-02-micro-voxel-landscapes-look.md)),
and the roadmap's M8 note (dust, fog, mist and smoke as a separate coarse volume, a froxel or a
per-brick density grid marched at half resolution and composited over the opaque hit; owner,
2026-10-17). **The sky stays ADR-0030's** (owner, 2026-12-02, the clouds review's question 3):
the shell's seeded noise and 2D weather map, no stored grid for clouds.

**The shape asked for:** a coarse density grid near the camera (and/or per region) that a
consumer writes (smoke from fires, steam, a fog bank), plus a valley-fog source (density by
height above the ground and by terrain hollows; the closing Plan 0036's fall map runs for puddle
basins finds hollows the same way), sampled at the M8 slot of Plan 0035's `media` section and by
its shadow and sky reductions (the cloud shadow map, `cloud_sky`), its density added to the
shell's where they overlap, so a deck among peaks and the mist under it are one medium. What
sits near it: Plan 0035's Rich height-fog term (2026-11-28), Plan 0036's weather haze (its
2026-12-02 section: the homogeneous case, one source of this volume if this lands first), Plan
0035's far-limit fog (2026-12-02), and "Light shafts inside structures" above (the same march,
lit through the key light's shadow).

**What it takes:** an ADR beside ADR-0030 that settles
- a local volume against the shell: which media go where, and how they add;
- its storage: camera froxels, a world-space brick density grid, or a clipmap of both;
- who writes it: a consumer API (density and colour boxes, emitters with lifetimes) and the
  engine's valley source;
- determinism: if gameplay must replay it (smoke that blocks sight), a consumer-written grid
  stepped on the world tick in integer math beside ADR-0094; else render-side only, cosmetic
  as ADR-0031 makes the weather;
- light: the key light's shadow through it, the list lights, a fire's glow in its own smoke;
  nothing enters the bake (ADR-0046).

**Order:** after Plan 0035's media composite lands (brief 5a, then 5b's cloud slot) and after
Plan 0036's re-read picks the haze term's form. **Risks:** stable image first: a puff that
appears, a dig that vents, a bank that moves all change density under a half-resolution march
with history, so every change needs a fade per transition (ADR-0076) and FSR 2's reactive and
change masks; cost against `docs/nfr.md` section 2's headroom, which Plan 0035's 2026-11-17
question 2 already found over by construction on the Floor with entities and weather.
**Owner questions for the ADR:** cosmetic only, or seen by gameplay and replayed; a
world-space grid or camera froxels; the valley fog from an engine rule over the terrain or a
consumer's source; Portable's form (off, or a coarser grid); whether low cloud among peaks is
this volume or a lowered shell base (Plan 0035's low-deck preset reads the latter first).

### Per-source indirect light

Parked 2026-10-22, reaffirmed 2026-11-04. The owner wants bounce light only from some sources
("fire on a stick or fire in a dungeon"; the headlamp and simple lights direct only). ADR-0043
shrank the probe volume to a lamp-bounce channel for this redesign; Plan 0058 built the per-light
`BOUNCE` flag under `Lighting::lamp_bounce`. Left: the per-emissive-material flag and the
channel's redesign. Sky light is a sky ray, so a cave mouth gets no bounced sun until this is
taken; Plan 0037's night light has no bounce either. The Crystal Islands caves read as first-order
light, so it ranks fourth of that review's levers.

### More than sixteen lights: a world-space light grid

Parked 2026-11-10. ADR-0044 shades sixteen list lights, each pixel looping over all; Plan 0062
allows 64 entities, so a scene of glowing creatures meets the cap first. **The mechanism:** a grid
of cells around the camera (a guess: 16-voxel cells, 64 a side) holding per cell a bit mask of
the lights whose reach touches it; a pixel, a shadow ray's origin or a probe hit shades only
those, still exactly. World space, not screen tiles, because the bounce channel and the change
mask need it at points that are not pixels. Many lights overlapping one spot still cost a ray
each. **The cheaper first step:** keep the slots and let the engine pick the sixteen that matter
most to the view, with hysteresis (lights can pop). Cost per light in reach (Plan 0058): 0.17 ms
RTX, 1.54 ms RENOIR. **Pick up when** a scene wants more than sixteen; an ADR amending ADR-0044.

### Per-face light cells as a near-camera enhancement over the brick level

Parked 2026-11-08 at Plan 0059's pick ("bricks everywhere": 8-voxel cell, 4096 samples a
direction); 512-sample face cells did not look better, and a near ring of about 1.9 x 10^5 faces
adds about 1.3 s to a fresh start and doubles a dig's re-bake. The store puts a brick's record
before its face run and the read prefers a face cell when one exists, so the option is cheap to
keep. The Crystal Islands review names this as the one engine difference in how a small emitter's
glow falls off on a near wall (ranked third). **Pick up when** close-range light reads too soft:
shadow edges smeared over 8 voxels, light bleeding round thin walls.

### Baked or emissive light on far-field cells

Parked 2026-11-10. Plan 0033 gives a far-field hit no store value, so distant emitters do not
light far terrain. A coarse store block per clip brick is ADR-0028's Alternative F; only if a
reading or the owner's flight asks.

### The view's end: a haze fitted to the far limit and the absent clip chunks (2026-12-02)

From [`reviews/2026-12-02-micro-voxel-landscapes-look.md`](reviews/2026-12-02-micro-voxel-landscapes-look.md) (trait 1): its author's "adaptive fog hides far-chunk
transitions". Plan 0033 ends the primary ray at the far limit and makes an absent coarsest clip
chunk air (sky) to it, with no fade at the limit, so a ridge cut at 1 km or a chunk not yet
generated shows an edge or a hole unless the haze is thick there; clear-air aerial perspective
at 1 km is thin (inferred). **What it takes:** a distance term in Plan 0035's composite `media`
section that reaches full sky colour at the far limit (per profile: 512 m Portable, 1 km Floor)
and over an absent coarsest chunk; stateless; a render setting. **Pick up:** after Plan 0035's
brief 5a and Plan 0033's render half, at the 5a-w window or Plan 0033's flight. **Owner,
2026-12-02: the fitted fog as a render setting, on in Portable and Floor, judged at 5a-w.**
Plan 0035's section "Amended 2026-12-02 (owner, video reviews)" builds it in brief 5a; this
entry leaves when that brief lands.

### Rounded leaf clumps: a smooth shading normal on foliage rows (2026-12-02)

From [`reviews/2026-12-02-micro-voxel-landscapes-look.md`](reviews/2026-12-02-micro-voxel-landscapes-look.md) (trait 8): a crown's clumps shade like balls (lit top, dark rim),
the steps visible only on the outline; inferred a smoothed normal. Ours is the face normal,
blended to the 27-count gradient only where a voxel is small on screen (ADR-0042; the whole frame
read about +1.5 ms on the RTX and looked plastic up close). **What it takes:** the gradient (or a
wider kernel) as the shading normal on rows a per-material style word marks (ADR-0063, render
side), not on rock; cost a share of that 1.5 ms (a guess). **Pick up:** a window trial on Plan
0122's trees after its Phase 7.

### Plan 0034's reflected sun: a reflection miss adds the body's disc (2026-12-02)

Plan 0034's Decision item 4 has a reflection that misses read `sky_radiance(r)`; the sun's and
moon's discs are not in that function (the composite's miss adds `body_disc(d)` separately,
`composite.wgsl`; `sky.wgsl`), so as written water would show no sun glints, which the micro
voxel landscapes video's water rests on ([`reviews/2026-12-02-micro-voxel-landscapes-look.md`](reviews/2026-12-02-micro-voxel-landscapes-look.md), trait 5). **What it
takes:** the liquid pass's miss adds `body_disc(r)`, with a bar for a glint. **Pick up:** Plan
0034's phase that writes `liquid.wgsl`; this entry leaves then. **Owner, 2026-12-02: taken.**
Plan 0034's section "Amended 2026-12-02 (owner, video reviews)" adds a glint setting (`Off`,
`Disc`, `Spread`) to every reflected miss; its sparkle under FSR 2 (the rivers review's caution)
is read in Phase 7 and the arm picked at Phase 9's window.

### Ripple rings and wakes on liquid surfaces (2026-12-02)

From [the micro voxel rivers review](reviews/2026-12-02-micro-voxel-rivers-look.md) (water 4):
crisp rings around a bobber or a splash, and wakes behind boats. Plan 0034's waves are a global
Gerstner sum. **What it takes:** a short list of ring sources in `LiquidParams` (where, when,
how strong), supplied by the game each frame and summed into the analytic normal. It is
stateless and deterministic in time, so it fits ADR-0029 and ADR-0076. Small. **Pick up:** as
an amendment to Plan 0034 Phase 3 before its go, or as its followup, whichever the owner picks.
**Owner, 2026-12-02: the amendment now.** Plan 0034's section "Amended 2026-12-02 (owner, video
reviews)" puts 32 rings in `LiquidParams` in Phase 3 (a wake is a ring train the game emits);
this entry leaves when that phase lands.

### Flowing water on screen: a flow field, flow-aligned waves, a river's slope (2026-12-02)

From [the micro voxel rivers review](reviews/2026-12-02-micro-voxel-rivers-look.md) (water 2
and 3): a river's ripples stretch along its flow, the surface tilts downhill, and boats drift
with the current. Under Plan 0034 a river is 10 cm flat terraces with risers and global waves.
**What it takes:**
- a flow vector per liquid surface column, supplied by the source and carried by the mirror;
- the wave normal stretched along it and tilted by the river's gradient;
- liquid risers shaded as surface, keeping the owner's flat faces (2026-11-03);
- the same vector read by floating bodies.

A river is static voxels plus this field. ADR-0094's one-voxel-a-tick step cannot run
kilometres of river. **Pick up:** after Plan 0034's window. **Owner, 2026-12-02: a followup
plan after Plan 0034's Phase 9 window** (named in that plan's Followups by its 2026-12-02
section); the river's generation stays the consumer's ("Rivers and lakes by drainage", World).

### Moving water drawn through a cosmetic GPU height field over the liquid voxels (2026-12-02)

From [the GPU water review](reviews/2026-12-02-gpu-water-look.md) (Sam Berk's video, inferred:
a compute-shader height field drawn as a mesh). Under ADR-0094 a breaking dam is a 10 cm
staircase moving one voxel a tick, and Plan 0034 cannot raise a swell (ADR-0029, Negative).
**What it takes:** an ADR beside ADR-0029 and ADR-0094. A render-side skin: a world-aligned
height field (virtual-pipe shallow water) in a window around the camera, stepped by the game's
ticks as ADR-0031's weather is, relaxing toward the mirror's liquid voxels and clamped within one
voxel of them. It drives the normal, ADR-0029 Alternative A's slab silhouette (Rich), foam, and
the flow vector of "Flowing water on screen". It never writes a voxel and no deterministic
reader sees it. Rejected: the GPU simulation as the truth (ADR-0094 Alternative A, ADR-0007), a
rasterised water mesh. Risks: rest exactly for rule 1, wet/dry slivers at the shore. **Pick
up:** with ADR-0094's plan, after M10. **Owner, 2026-12-02 (the review's question 1, (a)):
stays here; its ADR is drafted alongside ADR-0094's plan after M10.** The silhouette before any
simulation (question 2, (a)): only if Plan 0034's Phase 9 window shows flat horizons, then a
Rich followup of ADR-0029 Alternative A's slab intersection over the Gerstner sum; nothing is
planned for it before that window. **Frames pass, 2026-12-02** (the review's addendum): the author
states LOD columns of flow and volume to the horizon, screen-space reflections, a greedy-meshed
rasterised world; the GPU water is his truth. In motion his failures are all edges and all
flicker: metres-tall wet/dry triangles at every bank, LOD-seam pop, 0.2 s spikes, reflection miss
patches. The clamp and the wet/dry rule above stay the must-haves; the window (no LOD, water at
rest at the truth outside it) stays, its edge a rule-3 fade. The cost guess stands (his whole
GPU row, RTX 4070, reads 1.2 to 1.5 ms; not ours). **Added lever:** the skin's readings run on
fixed testbed scenes with the fly-through's camera paths: a carve at a shore, a dam release, a tap into a
still lake, a drain, a flood over uneven ground.

## Performance and the frame

### A LOD chunk is a full generation, mipped: the LOD shell from the coarse path (2026-12-02)

From [the loading review](reviews/2026-12-02-loading-and-black-trunks.md), Finding 3. Each LOD
chunk, in the ball from 16 to 24 chunks (about 40 750 of them against 17 157 full), is generated
at full detail and then mipped (`svet-world` `stream/workers.rs` `load_lod`). Under `biomes`, a
level-1 coarse chunk read 9 to 31 ms (Plan 0122's log, Phase 6) for 8 full chunks' volume,
against 5.2 to 6.3 ms a full chunk. That is a guessed 1.6x to 5x on the shell's generation.
**What it takes:** `load_lod` reads the source's `coarse_chunk` at level 1 where the source
supports it, and a test that the mips equal or bound the full chunk's within the far copies'
rule. **Pick up** with Plan 0033's render half, which owns the clip stream and the shell's future.

### The live queue's slice in a flight, read again on the stable no-record image (2026-12-02)

From [the loading review](reviews/2026-12-02-loading-and-black-trunks.md), Finding 1. In run 2
of Plan 0122's window (loaded), flying over giants, the queue baked 19 to 39 chunks a second at
21.7 to 56.2 ms a second of bake, against a 1.5 ms slice a frame at about 66 fps. 350 to 492
chunks in view were waiting, and 1968 of 3323 steps sent nothing. **What it takes:** the same
flight read again once a face with no record shows a stable answer (Plan 0124, whose Phase 5 reads it first),
then a slice or order change only if the eye still finds the drain slow. **Pick up** at Plan 0124's close.

### A long pre-roll fills the workers' image cap and the sync packs on the main thread (2026-12-02)

Plan 0117's quiet batch (`docs/plans/logs/0117.md`, "The quiet batch, read"): after a reboot the
same binary's cave pre-roll took about 50 s of steps instead of 12 (march GPU p50 6.1 to 6.4 ms
against 4.6; the GPU's Dynamic Boost daemon not running is a candidate), the workers' mirror
images (64 MiB cap) filled with chunks the sync did not take, 44 000 later images were refused,
and the sync packed its chunks on the main thread at about 2 ms each: 3 chunks a sync against 93,
`full residency after` 87 to 110 s against 48. A slower adapter or CPU would meet the same cliff.
**What it takes:** a reading of which chunks hold the cap at the pre-roll's end, then an
eviction rule for held images (the farthest, or those the sync's order will not reach), with a
test that a capped pool still feeds the nearest chunks. With the next streaming plan.

**The slow regime's CPU half, found 2026-12-02 (Plan 0121's quiet rerun):** every core's
`scaling_max_freq` reads 3.30 GHz against `cpuinfo_max_freq` 4.68 GHz, with boost on,
`amd-pstate-epp` at `performance`, the platform profile and `asusctl` at Performance, on AC, the
chip cool (Tctl 44 to 55 C). CPU-bound readings run about 1.39x slower than before the reboot
(Plan 0121's untouched `plain` arm: 1.364x to 1.399x). `nvidia-powerd` logs at boot "Client
(presumably SBIOS) has requested to disable Dynamic Boost DC controller", which points at a
firmware limit rather than a setting. Not changed by an agent (system config is the owner's);
the readings taken since the morning reboot carry the factor until it is lifted.

**A race in the start (Plan 0122's close fix pass, 2026-12-02, `docs/plans/logs/0122.md` on
`plan-0122`, "Close review fix pass"):** the switched outdoor pre-roll has a fast and a slow
mode, on main too. The fast one lights the camera's chunk in its first steps; the slow one misses
that window, then every step syncs and re-scores the streamer's flood (17 077 chunks against about
1 000) with no time budget: `write bricks` 7.2 s, `pack slot` 2.6 s at 4 849 calls a frame, the
light queue's `open jobs` 5.5 s, and the camera's chunk lit at 51 s of steps. Read in the
`profiler` build, which loses the race more often (a guess: its counting slows the main thread's
first steps), so profiler dumps of the loading phase are not fair start-up evidence. Plan 0124
(the reach streamed first) should read this race before it pins its order.

### The bake queue's listing spawns a short-lived thread per batch (2026-12-01)

Plan 0091 Phase 13's sampled Tracy capture (the level, 60 frames, `--profiler-tracy-sampling`)
held 761 threads named `bake list <n>`: the live queue's scoped listing in `svet-render` starts
one thread per batch and joins it, so the frame pays a spawn and a join each time. A pool, or
one standing lister, would keep the parallel listing without the spawns. The readings are in
`docs/plans/logs/0091.md`, Phase 13. Pick up with Plan 0117 (the CPU cuts), which owns the
queue step's main-thread cost.

### The landing fade rewrites every fading block each step for 16 frames (2026-11-28)

Read at Plan 0111 Phase 6e: `advance_fades` (`crates/svet-render/src/bake/queue/digs.rs`) calls
`store.show` for every fading chunk every bake step until `FADE` = 16 frames are up, so a landing
is written 17 times (the block, its summary, its parents each time). On the quiet headless outdoor
(RTX, `5301e227`, five runs) the fades' shows are 3.21 of the 3.61 GB the run applied (89 %), 693
to 718 KB a step mean, over the 2 MiB apply cap on their own in the largest step; after a window
move's slab lands, the 16 fade steps leave 15.5 to 18.3 MB waiting, so that slab's light lands 7
to 9 frames late. The bake thread's largest producer of writes and CPU on a streamed scene with
sky; Plan 0117 reads the `fades` stage and leaves this lever here. **What it takes:** a fade the
shader runs from the block's landing word (the frame it landed in, which the shader already reads)
and the value it fades from, so a landing is one write and the `fades` stage goes; an ADR, since a
double-width block and a fade start word are the two shapes and each costs pool bytes or a
divergent read. **Pick up:** after Plan 0117's reading, or when the owner's eye reads a move's
slab as late or its fade as stretched.

### The bake thread's feed on the RTX: the step against the frame (2026-11-26)

From [Plan 0099](plans/done/0099-the-bake-step-off-the-main-thread-a-bake-thread-write-lists-and-the-in-view-drain.md)'s
close: with the bake thread on, the RTX at Floor feeds 0.58 to 0.61 of the drain slice a frame
against a bar of 0.85, and the forest's view is final at 17.9 to 19.0 s against 10
(`docs/nfr.md` section 2). Two factors (Phase 4d): submits a frame 0.69 to 0.71 (a step takes
10.5 to 11.1 ms start to start against a frame of 8.3; the thread never waits) and the share of
its cap a submit carries (0.86 forest, 0.66 to 0.70 hills). Three fixes missed their derivations
in the plan, so a follow-on starts with a reading. **Levers, unbuilt:** a step that plans a submit
for each frame it spanned, up to the depth in flight (removes the bound; lengthens the step in
progress when a dig is sent, an image-side trade); the snapshot's sets kept between steps (1.2 to
1.4 ms a step); the walks of the open jobs made once a step (`JobCtx::plan`, `close_ended`,
`samples_left`) and the opening's walk (3.25 ms p50) not run every step; a plan that finds no row
free taking the open jobs' further rounds. The order stays (the owner at the window: "all good,
start roughly same"); a dig that finds no free row (3 of 12 digs waiting a round trip, 133 to 144
ms against 78 to 118) stays too ("good as well"). **Pick up:** with Plan 0117 or after it, as the
next bake-thread plan.

### Plan 0099's readings not taken (2026-11-26)

Each needs a line or a rig change: a per-step submit line for the ten steps after `draining`
ends (the `bake queue:` line's slice mixes drain and line submits); the bake thread's outbox and
books' snapshot at their peak on the teardown's `bake thread` lines (bounded by construction at 8
MiB; `Books::bytes` counted, not printed); the RENOIR's edit's wait while in view waits, pooled
(the `bake thread dig wait:` line prints a run's p50 only; thread 10.6 and 12.6 ms against
lockstep's 10.9 and 9.3, accepted as disclosed). Pick up with the feed's follow-on above.

### Work off the render thread: what the review of 2026-11-26 parked

From [the review of 2026-11-26](reviews/2026-11-26-work-off-the-render-thread.md); its ranks 1 to
3 became Plans 0107 and 0108 (closed). Parked, each with its condition:

- **The acoustics probes on a worker.** `Acoustics::update` runs on the render thread every
  frame, 0.74 to 1.03 ms a call at 32 sources all due (`docs/nfr.md` section 9), unread in the
  app since 2026-10-17. First the chunk handle cached across a ray's steps, then a worker. **When**
  a consumer's scene keeps dozens of moving sources due.
- **The tick, the logic and the movers on a tick thread, the frame blending poses.** Movers cost
  +0.40 ms (64 walkers) to +3.07 ms (64 spiders) of frame CPU. They cannot leave alone: `svet-sim`
  is deterministic only if its queries see the world between ops, so the tick, the logic and the
  movers move together, and that loop is the consumer's. **When** the first consumer runs
  creatures on its server tick; "The spider's mover tick" (Entities) comes first.
- **A shared worker pattern lifted from the bake thread:** premature with one user. **When** a
  second dedicated thread is planned (a coalescing typed message, a bounded result queue, the
  panic's text, a lockstep mode; no job system or `rayon` until three pools compete on a reading).
- **`poll` applies every finished chunk in one frame, no cap**, under the store's write lock.
  Read 2026-11-27 (RTX, quiet, thread on): `poll` p99 3.6 to 3.7 ms on the cave bench, 0.95 to 1.0
  in the forest, `lock` p99 at most 0.05 ms. Plan 0117 reads `poll` again; a cap if a slow frame
  goes to it.
- **A scene switch joins the world's build on the render thread** after one loading frame
  (`run/switch.rs`): the window does not answer meanwhile. **With** a start-up plan.
- **The fly-through ticks the server once a rendered frame**, not on a fixed step; a consumer who
  copies the loop gets a tick rate that follows the frame rate. A sentence for the consumer's guide
  or a fixed-step accumulator in the testbed. **With** the next plan on the guide or the tick.

### A due catch-up waits behind every ready first bake, with no bound (2026-11-27)

From [Plan 0109](plans/done/0109-a-blocked-chunk-is-checked-again-when-its-blocker-clears-the-start-on-a-streamed-world.md)
(Rulings 5, 7 and 9): under `column_wait` off a block baked under a column not yet final is owed
one more bake, which under the `refine tier` order opens only when no first bake is ready; on the
RTX no opening reached it in 45 s (8600 to 9000 first bakes waiting). Parked because nothing is
seen: provisional against final read 0 cells apart at the outdoor's spawn and `--spawn inside`.
**What would reopen it:** a pose where opaque voxels in a footprint column more than the light
reach (4 chunks, 25.6 m) above the chunk arrive after it bakes (a start under a cliff); there the
block holds more sky than is true until the backlog empties, then fades once. **The reading:**
headless, for a pose's near chunks, count those whose footprint column's top chunk lies above the
chunk's reach; at a pose over 0, Plan 0109 Phase 2c's three runs. **Then:** Plan 0109's unwritten
Phase 2e, a setting whose other arm opens a due catch-up near the camera among the first bakes.

### The mirror's notes for the bake's shadow: a whole read on the render thread (2026-11-27)

**Done** by Plan 0117 Phase 6b (`e0a514ac`): the column map keeps each tile slot's lowest top at
its flush and answers a clean flushed column from it; three quiet cave pairs read `light queue:
setup` p50 1.09 to 0.39 ms and `light notes` 1.17 to 0.41 ms a frame (`docs/plans/logs/0117.md`).

### The mirror pressure's record term misleads: the radius rule on lavapipe, the HUD on a bounded level

Two faces of one cause: `GpuWorld::pressure` (ADR-0013) is the larger of the pool-unit term and
the record term, and a chunk demoted from full keeps its record.

- **On lavapipe the streamed radius walks to its floor** (Plan 0109, Ruling 8): the mirror
  reserves 63550 records, the outdoor defaults hold 57777 (term 0.909), the fly-through's
  `RadiusRule` drops `r_full` a chunk after 30 frames over 0.9, the term stays 0.909, and the
  radius falls 16 to 6 in 300 frames. Every headless lavapipe run of the outdoor past about 30
  frames after full residency loses its outer chunks and their light. The RTX reads 0.620.
  **What it takes:** the rule lowers the radius only for the term a smaller radius can lower, or
  the reservation follows the two radii; a unit test on `RadiusRule`. **Before** the next plan
  that reads a streamed start on lavapipe for more than a few frames.
- **The HUD paints a bounded level's full reservation as pressure** (Plan 0058 Phase 5f):
  `scene::level_mirror_budget` reserves one record per chunk, so once every chunk is mirrored the
  term is 1.000 by construction and the HUD shows yellow (`hud::PRESSURE_HIGH` 0.9) with nothing
  refused. **What it takes:** leave the record term out when the reservation covers every chunk
  of a bounded world, or show the two terms apart; with the next HUD or mirror-budget change.

### The cold first start: pipeline creation on the RTX and the Radeon (2026-11-24)

A first-ever start (a tester's first run, a driver update) builds every pipeline cold. Plan 0108
Phase 3 split the build over threads (at 4 threads the first frame 37.3 s from 58.8 on the RTX,
12.4 from 16.9 on the RENOIR; `--pipeline-threads` 4 on 16 or more logical CPUs, else 2); the two
`light` pipelines are 37 s of the RTX's 49 s and bound the span at any count. **Still here for a
start-up plan:** the census acted on (which pipelines a default start needs before its first
frame, the rest built behind it or while the loading screen shows), the default-off arms built
behind the first frame (`absorb`'s arms stage 42 s at 1 thread, 25 at 4; `absorb`'s cold start
read 70 s at window 94b), why `light` costs the NVIDIA compiler 19 s, the exposure, sky, FSR 2 and
bake pipelines not yet split (`--pipeline-threads`' default moved into `svet_render::ThreadPlan`
by the 2026-12-01 review's chore). **Pick up:** before the next tester archive, or when the owner asks for a faster first
start. [Plan 0103](plans/0103-a-pipeline-cache-for-the-renderer-bytes-the-consumer-keeps.md) (the
pipeline cache, parked: the driver's own cache already warms a second start) does not help a
first start.

### The light pre-roll: what Plan 0108 left over the 3 s proposal (2026-11-27)

Plan 0108 gave `--pre-roll full|near|off` (`near` in a window over a streamed source, `full` in a
bounded scene and headless); the forest's first frame comes at 1.2 to 1.9 s. **Over the 3 s line
of `docs/nfr.md` section 7:** the cave under `near` (4.5 s; its near stage 3.9 to 4.0 s of steps),
the tunnel in the window (3.9 s), the hall on the RENOIR (3.5 s). With "Plan 0108's leftovers".

### The RENOIR's line slice is mostly a dispatch's fixed cost (2026-11-25)

From Plan 0099's code reading: a bake dispatch costs the RADV RENOIR about 0.8 ms before its
first sample, so Portable's 1.0 ms line buys about 20 000 samples a frame once the view has
drained (the RTX: 0.5 to 0.9 million). **What it takes:** one submit every few frames under the
line, sized to the frames it stands for, or a line per profile. **Pick up** when the RENOIR's
whole-residency drain is next looked at.

### The bake queue ordered by what the march touched (2026-11-20)

From a devlog (voxelbee, devlog 5): the march sets a bit per chunk it hit this frame, read back a
frame late, so the in-view drain orders jobs by actual visibility (skipping chunks behind hills)
and could order the mirror's uploads the same way. Not its eviction (pop-in on a turn; the
mirror's distance window, ADR-0013, stays). Cost guess: one atomic-free store per hit into a
bitset of the window's chunks, one small readback. **Pick up** with the feed's follow-on if the
in-view drain still misses its line (it does: 17.9 to 19.0 s against 10 on the RTX forest).

### Small residencies: a headless run at `--residency 3,4` hangs, and the pre-roll never settles at `2,3` or `4,6`

Two sightings, one inferred cause (the pre-roll's wait at a window too small to hold the chunks
it waits for): a headless fly-through with `--residency 3,4` hangs after the live queue starts and
before frame 1, on the plain cave and the outdoor alike (`docs/plans/logs/0032.md`, Phase 3;
`6,8` and `8,12` run); with `--residency 2,3` or `4,6` and `--near 0` the pre-roll runs to its
120 s cap, the camera's chunk never settled (`docs/plans/logs/0075.md`). Not bisected. **What it
takes:** a headless repro at main with the pre-roll's wait condition logged per chunk, then a fix
in that condition. **Pick up** before a consumer runs small residencies, or a test rig needs one.

### A headless run's pre-roll is paced by the machine (2026-11-26)

From Plan 0106's Ruling 1: the pre-roll's 5 s box and 120 s cap count the summed wall time of its
steps, and a lockstep step reads a bake read-back at whichever step it has mapped by, so a
headless run's `pre-roll:` counts and the light its first frames show depend on the adapter's
pace. By decision for a window (ADR-0059). Plan 0106 Phase 7 added `--pre-roll-stepped` (a device
wait a step, no box, no cap) for one test. **Parked question:** whether `--headless` takes it by
default: it would move every golden and pin that follows a boxed pre-roll, once, and cost the
waits on every headless start. **Pick up** when a golden or pinned reading after a pre-roll moves
between two runs of one tree (see "Renders on the RTX that differ run to run", Tooling).

### The loading frames stutter on the streamed worlds

Noted 2026-11-16 (Plan 0075's close; the owner saw "like fps in 30-40" and accepted it). On the
cave and the castle the loading frames run near 24 fps (interval p95 96 to 104 ms on the RTX): a
pre-roll bake step runs 70 to 140 ms against the 25 ms slice, and each loading frame waits for the
previous slice's GPU work. **What it takes:** a bake step split under the slice (fewer samples a
step, or a step bounded by time), read on the castle. **Pick up** with a start-up plan, or when a
tester reports a jerky load. Two smaller start-up facts for the same plan: the first near-lighting
step stalls 130 to 210 ms on a cold driver cache (Plan 0075 Phase 7b; every pipeline exists before
it, so it is the driver's first use), and the window's `full` start comes 2.5 s after the headless
one, not attributed (Plan 0108's leftovers).

### A CPU-drawn first frame before the device

Parked 2026-11-16 by the owner. The window shows a loading frame 0.3 to 0.4 s after process start
(RTX), drawn by the GPU right after the device; before it are the instance (78 to 244 ms; about
1.6 s twice on a first launch after a pause, a guess at the dGPU waking), the device and the
surface. On Wayland nothing shows until a buffer is attached, so a frame before the device needs a
CPU-filled buffer (`softbuffer`, or wl_shm and GDI by hand): a dependency and its ADR, about 100
lines in `svet-app`, read on both platforms. **Pick up** if a tester reports a blank window at
start, after a reading of how often the slow instance happens (the `start-up:` lines).

### Rebuild the world live behind the loading screen

Parked 2026-11-15 by Plan 0075. A `Rebuild`-class settings change (ADR-0055) could drop to the
loading screen, rebuild and step back in, instead of a restart. **What it takes:** a
drop-and-recreate test first, headless (build, drop, build again; the mirror's VRAM reservation
and the process's RSS return to the first build's figures within a stated slack), then the run's
stages re-entered from a live run. **Pick up** if a rebuild-class setting proves common.

### The window's frame rate out of focus

Parked 2026-11-11 (Plan 0064's close): the frame rate moves a lot with the window's workspace in
or out of focus. Expected for `--pace compositor` (Hyprland throttles a hidden window's frame
callbacks); whether it also moves `--pace free`, the default, is not isolated. **What it takes:**
one windowed pair per pacing, focused and on another workspace, read with the `frames:` line's
wall time. **Pick up** at the next windowed perf session, or if the owner reports the game slowing
when tabbed back. A fact for every windowed reading: the dev box's panel hangs off the AMD iGPU
and Hyprland composites there, so a windowed frame crosses GPUs before it shows; an external
display on the RTX's port would avoid the crossing.

### A beam prepass, or a distance value per brick

The primary walk skips by occupancy only (chunk, 2 x 2 x 2 brick groups, uniform bricks, the
in-brick mask); there is no coarse depth prepass and no distance field. A 1/8-resolution beam pass
over the chunk, group and brick levels would start each ray near its hit; a 3-bit Chebyshev
distance per brick, mirror-side only, would lengthen the fixed 16-voxel group skip. Both pay in
halls and outdoors, little in veins. **A second arm (owner, 2026-11-22): rasterized brick boxes**
(Douglas Dwyer, Voxel Devlog #4, youtube.com/watch?v=h81I8hR56vQ): a tight box per occupied brick
drawn by the rasterizer, the march only inside the box, so the depth buffer skips empty space.
Known costs: a box list kept current under edits and streaming (a second mirror), a fragment that
writes depth loses the early depth test, a ray that misses inside a box is a discard (a sparse
canopy stacks them), and a raster pass changes ADR-0001's all-compute stack: its own ADR. Why:
the RENOIR's hit pass read 25 to 34 ms at Plan 0096's window (2530 x 1378, Portable). **Pick
up:** read the steps view's histogram first; the spike reads both arms on the RENOIR in the forest
and the hall before Plan 0033's render half, whose rays are the long ones. The raster question is
decided once, with "A hybrid far field" (Ideas): the owner's "leave open" of 2026-11-22 stands
until Plan 0033's re-read.
**The raster question is decided 2026-12-01** by Plan 0033's brief 0 and ADR-0095 (proposed): the
rasterised arm is the far levels' meshes, not per-brick boxes; arm 1 (the beam pass over the far
levels) is that plan's fallback C. The near field's beam prepass stays this entry's.

### The shader toolchain spike: another compiler, pipeline constants, narrower targets

Parked 2026-10-31, merged 2026-12-01 from three entries. Run when no lane holds the GPU, after
Plan 0092's hot reload (its loop made short) and beside Plan 0110 (shader math and f16, which
does not take these). (1) Compare naga's SPIR-V against `spirv-opt -O` on the hit shader (VGPRs,
milliseconds, both adapters), then wgpu subgroups on the walk. (2) `FLAG_SKIPS`, `FLAG_MASKS`,
`FLAG_CUTAWAY`, `FLAG_FIELD_SPLIT`, `coarse_span`, `forced_level`, the composite's view-mode
chains and `LIGHTING_GRADIENT` are tested per step or per pixel from a uniform and fixed for a
pipeline's life: `override` constants let the compiler drop them (Plan 0044 Phase 5 did
`override COUNT_STEPS`, the pattern to copy). (3) `hit_pos` is `rgba32float` and every screen
pass taps it (a ray length in `r32float` moves every golden); FSR 2's colour input is
`rgba32float` though clamped to half range; the hit pass writes the translucent layer and
transmittance on every pixel; FSR 2's input pass could fold into the composite. Each 0.1 ms or so
on the RTX, more on the Radeon where bandwidth is the limit. Rust against C for the CPU side was
asked and answered no.

### The a-trous under the baked light: skip the whole pass with the lamp off and the `face` look

Plan 0065 skips the filter only where its input is zero; Plan 0058 made `atrous_iterations` a
setting (1, 2 or 4). Left: with the lamp off and the `face` look the whole pass could be skipped
on the CPU side; it changes the rare fallback pixels, so the owner's eye. With a frame-cost plan.

### Budget lines over with no owner

What is left of the 2026-11-10 static review: **streaming CPU p50, 1.0 ms** (3.4 to 4.2 ms on
record; Plan 0117 reads the sync in motion); **the frame ledger** (`docs/nfr/02-frame-budget.md`,
"Frame ledger (2026-10-31)") whose scenario tables still read `own`, the table light and the
probes with no row for the list lights or the bake's slice: the rewrite is owed at the next close
that re-reads the split; **time to first frame, 3 s** (section 7): the entry "The light pre-roll"
above. Plan 0091's budget scopes make each line executable, so a line with no owner at least has
a counter.

### Slot words packed on the workers

Done as [Plan 0107](plans/done/0107-the-mirrors-slot-image-packed-on-the-stream-workers.md)
(`--mirror-pack workers`, the default since Plan 0111, ADR-0089); it cut the sync's p99 by 10 to
15 % and left `alloc` where it was (p99 4.88 ms against 3.0 on the quiet cave: "Plan 0111's
leftovers"). Plan 0117 Phase 3 read it: `alloc` is the budget's in-budget stage (the entry
there).

### Plan 0117's followups: the sync's throughput items and the refocus on the workers (2026-12-02)

Plan 0117's 2026-12-02 amendment found that the streamed mirror's 6 ms sync budget (ADR-0089)
pins the stages before it. A cut inside the budget therefore uploads more chunks per sync, and
the frame does not get faster. Its readings are in `docs/plans/logs/0117.md`. Three items it
does not take:

- **Phase 2 (a)'s run groups, as a throughput item.** These are the belt copies grouped by
  run. They take about 0.4 ms a frame inside the budget, and a loaded pair read them as having
  no effect on the frame. The source is kept under the lane's `live/p2-reverted/` until the
  lane is removed.
- **The stream refocus applied on the workers** (Phase 5's mechanism as first drafted).
  `poll` writes `ResidencyPlan`'s `in_flight` and `wanted_since` on every arrival, so sharing
  them is a threading change in `svet-world`. That needs an ADR and a plan of its own.
  Profiler scopes inside `svet-world` would reverse ADR-0077 and are an owner question.
- **The light buffer's churn:** Phase 4b took it (the victim whose release makes the fit); its
  reading is owed, under "Plan 0096's leftovers".

### Plan 0117's leftovers (close review, 2026-12-02)

From [Plan 0117](plans/done/0117-the-streamed-caves-main-thread-measured-then-cut-the-belts-copies-alloc-light-place-update-and-the-queues-forget.md)
(readings in `docs/plans/logs/0117.md`; figures in `docs/nfr/02-frame-budget.md`).

- **Readings left in the regime before the 2026-12-02 reboot.** Every run since reads a 50 s
  pre-roll and 3 chunks a sync (the entry "A long pre-roll fills the workers' image cap"), so
  these wait for a boot or a fix that brings the 12 s pre-roll back: Phase 4b's pairs (under
  "Plan 0096's leftovers"); Phase 8a's `--sync-ms 5` against 6, which decides the owner's
  budget question (5 ms the default, 6 kept, or 5 at Floor only); the cave's frame against 16.6
  and 33.3 at the tip; the census spike (21.25 ms against the 5 ms bar, accepted while the
  render thread's `wait` reads 0; a `wait` over 0 reopens it).
- **The outdoor's main-thread frame mean, one boot:** Phase 1's binary against the tip, quiet,
  to pin the 2.2 to 5.6 ms jump to the boot (both binaries read it, loaded) within 0.3 ms.
- **In view landed, the forest:** not read by Plan 0117 (Plan 0099's protocol); Phase 7a's
  bake step cut (0.83 to 1.18 ms a frame) should show there.

## World, streaming and structures

### LOD-only chunks pay the whole decoration pass (Plan 0121 Phase 1, 2026-12-02)

Routed to Plan 0124 by Plan 0115's amendment of 2026-12-03 (LOD-only chunks answered
undecorated, a `WorldSource` LOD hook, ADR owed); readings in `docs/plans/logs/0121.md`.

### A horizon past 2 km: clip levels beyond the fourth, for mountain-scale relief (2026-12-02)

From [`reviews/2026-12-02-micro-voxel-landscapes-look.md`](reviews/2026-12-02-micro-voxel-landscapes-look.md) (trait 2): 3 km mountains seen whole, at 3 GB of VRAM and 5 to 6
GB of RAM on an M1 Pro (stated). Plan 0033 draws three levels to about 1 km at Floor, a fourth
to about 2 km as a Rich candidate, and lists "more than three levels, or a horizon beyond
1024 m" out of scope (deeper levels need deeper mips); ADR-0028 rejected a heightfield and a
rendered horizon. **What it takes:** a fifth level (3.2 m cells, about 4.5 km; level `k` has `2^k`-voxel cells, so 1.6 m is the fourth), deeper mips, the
VRAM per level against `docs/nfr.md` section 3, and a source with that relief (our hills are
about +-20 m; Plan 0123 and the "Biomes" entry). **Pick up:** after Plan 0033's
Phase 8 reading of the fourth level, and only when a scene has the relief. **Now wanted by
[Plan 0123](plans/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md)
Part B (owner, 2026-12-02: 1.5 km of relief or more)**: its Phase 8b judges the mountains whole
at five levels (far limit 4,096 m). The architect recommends a plan of its own, drafted at Plan
0033's brief 0 verdict and landing after 0033 closes; Plan 0123's "Amended 2026-12-02 (owner)"
lists what it needs and projects its VRAM.

### The view distance shown in metres (2026-12-02)

From [`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](reviews/2026-12-02-far-lands-render-distance-and-menus-look.md) (what is not shown): the
render distance a tester sets should read as a distance. Plan 0033's menu entry cycles `on`,
`levels`, `off`, and Plan 0073 draws each field as a value row; neither says the row shows how
far the view reaches. **What it takes:** the far-field row's words carry the far limit, e.g.
`far field < 3 levels, 1024 m >` (Portable 512 m, Floor 1024 m, Rich 2048 m), and the residency
row its full-detail radius in metres; apps only. **Pick up:** with Plan 0073's rows or Plan
0033's brief 4b, whichever lands second. **Owner, 2026-12-02: yes.** Taken into Plan 0073's
Phase 3 by its "Amended 2026-12-02 (owner, Far Lands review)" section (the residency rows in
metres now; the far field's row when Plan 0033 makes it a field, else on 0033's own row).

### Chunk-scale world dynamics: a cellular material step and an event scheduler

Parked 2026-11-03 and 2026-11-04. The owner wants Noita or Teardown style dynamics (sand, flowing
liquids, fire, reactions) and "large world events" over many chunks. The storage layer is ready
(64³ chunks behind per-chunk locks, two-tier residency, every op returning its touched chunks, the
coarse grid updated from that result) and the simulation layer is absent: nothing revisits chunks
over time, no active set or dirty-chunk scheduler; collapse (ADR-0008) is pull-based and per edit.
**Feasibility (2026-11-03):** powders, liquids, fire and material-pair reactions fit as one
deterministic op kind, "step N with seed S", through the op log, over resident chunks only, with a
brick checkerboard for order and a per-chunk dirty bitmap as the active set; cost is set by active
voxels; the mirror's re-upload of every active brick may starve before the CPU does. Rigid bodies
conflict with ADR-0008 and stay cosmetic and client-side; gas as voxels conflicts with M8's coarse
volume. **What it takes:** an ADR generalising M10's "flowing liquids" into the cellular step plus
a per-tick chunk scheduler (rejected: GPU-side authoritative simulation, a rigid-body engine), then
a plan with a headless proof (a sand column released over a pit lands as the same pile with the
same hash on both CI arms) and a per-tick line in `nfr.md`. **Pick up:** the owner's word; the
lighting base is settled (the calm defaults accepted at Plans 0098 to 0104), and it needs no GPU
lock, so it can run beside the look track. **ADR drafted 2026-12-01:
[ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)
(proposed); the plan after M10.**

### Collapse as bodies: plan after M10, beside ADR-0094's plan (ADR-0098 proposed)

Parked 2026-12-01 (the owner: collapse "should be reworked anyways", no roll, no pieces, no
debris). [ADR-0098](adrs/0098-collapse-is-rigid-bodies-in-fixed-point-detached-by-the-flood-fractured-by-seed-and-settled-back-into-voxels.md)
(proposed) records the shape: a `svet-physics` crate, three ops (`Detach`, `BodyStep`, `Settle`)
through the log, a fixed-point integrator, seeded fracture over strength rows, fragments to
`Powder`, voxels again at rest, chips and dust on the client; seven owner questions in the ADR.
**What it takes:** its plan, drafted after M10 closes, next to ADR-0094's plan (the two meet at
the powder spill). **Pick up:** the owner's go on the ADR; M10 closed. The plan also takes
the owner's 2026-12-02 answers in "Felling and loose pieces" below (a note in ADR-0098).

### Felling and loose pieces: what ADR-0098's plan should weigh (2026-12-02)

From [the micro voxel rivers review](reviews/2026-12-02-micro-voxel-rivers-look.md)
(destruction): an axe cuts a giant trunk into pieces that lie tilted on their own grid, stay
editable while tilted, and are picked up whole. Three points meet ADR-0098:
- **A fine cut.** A notch empties no 0.8 m brick layer of a thick trunk, and `Detach` lifts
  whole bricks. The fix is a `Detach` from a seed voxel, flooding voxels in a capped box.
- **Resting rotated.** Resting bodies kept as entities up to a cap, the oldest settling.
- **Edits to a resting body.**

Taking a body as an item is a consumer op whose result is its census. **Pick up:** with
ADR-0098's plan; the owner's answers are in the review. **Owner-decided, 2026-12-02 (all
recommended):**
- **Felling:** ADR-0098's plan takes the fine cut: a `Detach` form from a seed voxel that floods
  voxels inside a capped box, so the part above a notch is exactly one body.
- **Resting pieces:** ADR-0098's settle onto the grid stays, with its snap to the nearest of the
  24 axis turns (within about 10 degrees) kept open for the plan's window; resting bodies are
  not kept as rotated entities.
- **Edits to a resting body:** after the settle only, as ADR-0098 says.

ADR-0098 (proposed) carries a dated note; no plan for it exists yet, so its plan picks these up
when it is drafted after M10.

### Giant mushrooms: a fungal region kind (owner, 2026-12-02)

The owner after Plan 0122's window: "it would be nice to see giant mushrooms", pointing at the
fungal-forest regions of older open-world RPGs as the mood (tall stalks, broad caps, an alien
landmark at a distance), not at any one game's models. **What it takes:** content over Plan
0122's grower, no new mechanism: a stalk and a cap are a `Revolved` envelope (Plan 0122 Phase 2)
with a thin column profile and a wide, low dome (or shelf brackets on the stalk), a soft
gill-coloured underside row, optional emissive spots under the cap (the material table's
emissive rows, Plan 0119's bloom picks them up at night), and sizes from shrub-height clusters
to giants of 20 to 40 m. Placed as a sixth region kind through `PlantSurface::mix` (ADR-0101),
on its own ground row (a spore-dusted soil), rare enough to be a find. **When:** after Plan
0122's Phase 8b re-look settles the five kinds, as a short content plan or an amendment; the
far copies and the bake cost per part follow the loading reading of 2026-12-02 (giants' small
parts dropped from the coarse copies).

### Biomes beyond the planting (owner, 2026-12-02)

At Plan 0116's near window the owner called the grown trees "a good start for biomes".
[Plan 0122](plans/done/0122-tree-models-with-real-variety-size-classes-to-giants-and-a-first-region-map.md)
takes the start: `svet_world::regions` (ADR-0101, proposed), and the fly-through's region
kinds deciding the trees' densities, species mix and the ground's top row. **Left here:**
- terrain shape per region (heights, cliffs, erosion; with the node-graph and noise entries
  below);
- climate fields read at a site's centre to bias its kind, so neighbours follow a climate;
- grass, tall grass and flowers per region (Plan 0081's successor and Plan 0115's layers);
- Plan 0114's ruin sites on `Regions`;
- a consumer-side cache of grown items keyed by the rows' hash, if giants push the first frame
  past 3 s.
- a size weight per region kind, so some kinds run larger than others, as Minecraft's snow biomes
  run larger than its deserts (Plan 0122 takes one region size, 307 m, owner 2026-12-02).

**Pick up:** after Plan 0122's window, by the owner's word.

### Rivers and lakes by drainage at generation (2026-12-02)

From [the micro voxel rivers review](reviews/2026-12-02-micro-voxel-rivers-look.md) (water 1).
MishMash's description: rivers, lakes and waterfalls come from "a terrain physics simulation",
so rivers always flow downhill and erode a bed. A river is global, while our chunks generate
alone and in any order. **What it takes:** a coarse drainage map built in integers over a
coarse height grid, once per world or per large tile with fixed borders, read by chunks as they
read noise. It lives in the consumer's source ("terrain stays the game's source"), with at most
a `svet-world` helper. It feeds the flow field (Look and light). **Pick up:** with the terrain
noise entries or Plan 0114's lake. **Owner-decided, 2026-12-02:** generation lives in the
consumer's source; the engine adds only the flow field on liquids and perhaps a coarse drainage
helper in `svet-world`. No engine hydrology module.

### Giants clad in ivy, hollow logs under them (2026-12-02)

From [the micro voxel rivers review](reviews/2026-12-02-micro-voxel-rivers-look.md) (trees):
redwood-like giants almost wholly under a two-green ivy, buttress roots and stumps at their
feet, and hollow fallen logs among them. This is content over Plan 0122's giants: Plan 0115's
vines at a high coverage on a giant's bark row, and a hollow log row in Plan 0116's log layer.
Logs lying at any angle are the engine question in "Felling and loose pieces". **Pick up:** at
Plan 0122's Phase 7 window.

### A node graph for terrain rules, consumer side (owner, 2026-11-29)

Terrain rules authored as nodes (noise, shaping, splines, biome fields) and evaluated in code: gap
6 of `docs/references/procedural-terrain-and-vegetation.md` (parameter fields owned by the
consumer, not biomes in the engine) and ADR-0072's authoring goal (text, then a compiler, then
WASM). **What it takes:** a text graph format that compiles to a deterministic integer source, so
the engine stays rule-free. The coarse volume preview (a source's density as a volume) belongs
with it; Plan 0114 Phase 1 ships the slice previews. **Pick up:** after the demo (Plan 0114) needs
more than one biome.

### A two-stage world source: shape, then decorate by slope

From another voxel engine (2026-11-19): shape (solid or air, with colour), take the gradient,
then decorate with the surface normal in hand (cliff rock on steep faces, grass on flat ground),
tuned in a hot-reloaded playground. **What it takes:** a `WorldSource` helper in `svet-world`, on
the CPU, and a reloadable parameters file in the fly-through. The part to copy first: the
noise-to-value remap through a polyline (a table of `(in, out)` points, integer-friendly) and a
small visualizer that draws the curve while it is edited; terrace, plateau and cliff come from
that one remap. **Pick up:** with Plan 0114's canyon or Plan 0113's rules by shape, which are the
same idea. **Partly taken 2026-12-02 by [Plan 0123](plans/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md)** (approved): the remap as `svet_world::Curve`,
its plot in the relief example, and decoration by slope in the mountain source. Left here: the
`WorldSource` helper and the hot-reloaded parameters file.

### Prefabs shared across placements, not copied

Two paths copy a prefab per placement. `svet_world::StampedSource` keeps its own rotated copy for
every placement, so a forest of about 3 850 trees would hold 3 850 copies (1 to 2 GB estimated, not
measured; Plan 0032's lane wrote a fly-through `ForestSource` over 64 shared prefabs instead).
`World::stamp` takes `&Prefab`, so a placement past residency copies the prefab into a fresh `Arc`
(`stamp.rs`, the `Placement` push) and a rotated stamp materialises its rotation once more
(bounded by the pending prefabs' bytes, the castle's 45 MB at most; Plan 0083's close). **What it
takes:** placements reference a shared prefab and an orientation (an `Arc` and a rotation); a
`stamp` over the `Arc`. **Pick up:** before Plan 0116's scatter, which is the next dense
generation-time placement.

### A foundation under a snapped structure

Parked 2026-11-19 (Plan 0083's window 83c: the castle's ghost floated over the hills). The snap
takes one column (the lowest), so on a slope one side is sunk or floats. A foundation that fills
the footprint's columns from the base down to the terrain is a stamp that writes into air only,
which Plan 0084's write policy (ADR-0067) gives. **Pick up** when 0084 lands: `foundation on|off`
beside `clear box`, the fill in the structure's most-used row, as a third stamp of the click.

### `.vox` import: down-scaling, a full-detail preview, a row's class changed live

Parked 2026-11-16 at Plans 0083 and 0084. **Down-scaling** a model (a majority vote per 2³, or a
non-integer scale): Plan 0083 scales up by an integer only, since a vote changes thin features;
pick up if a scene authored finer than 10 cm is wanted. **A full-detail preview** before placing:
Plan 0083 shows a coarse copy; the pool's 64-voxel parts (ADR-0050) cannot hold full detail. **A
row's class changed live** (stone to glass without a restart): ADR-0065 fixes a row's translucent,
emissive and opaque class for the world's life because the slot packing and the emitter lists read
it at the first sync; lifting it re-packs every brick holding the row and re-bakes its chunks.
Pick up if the materials file's reload hits the `restart` banner often.

### Automatic extremity bounds from declarative noise layers

Parked 2026-11-12 (the video "500 million voxels/sec - Voxel engine optimizations",
youtube.com/watch?v=ru_oz09Zo-s). When terrain is described as data (named noise layers with a
range, mapping, scale and upsample factor), the generator derives each column's or brick's
solid-below and air-above bounds from the config itself, so a new biome skips noise outside its
band with no hand-written proof (the cave already aligns its lattices with bricks and proves a
brick uniform from its corners). Also not taken: noise shared by name across biomes. Rejected: RLE
columns (slow random access and edits). **Pick up** only if the engine ships a configurable terrain
generator (the node graph entry above).

### Edit coalescing per chunk per tick: a check first

From another voxel engine (2026-11-19). Ours should already coalesce: `sync` visits the world's
dirty-chunk set, so two ops on one chunk between syncs should give one upload; not asserted
anywhere. **What it takes:** a headless test that applies two carves on one chunk, syncs once and
reads one upload from the sync's counters; if it reads two, the fix is in the dirty set. Size S.
**Pick up** at the next sync or edit-cost plan (Plan 0117).

### Edit algebra, layered brushes, and edits you can still change

Three ideas from another voxel engine (2026-11-19), in order. **Edit algebra:** union, intersect
and subtract, each also smooth with a blend radius; hollow, rounding, stretch, repeat and rotation
over rect, sphere, line, cylinder, plane, torus and pyramid (we have sphere, box and capsule with
carve, fill and replace, `svet-world` `shape.rs`); the smooth minimum in fixed point, each still
one logged op that reports what it changed; size M; when a consumer wants arches, rounded rooms or
hollow shells as single edits. **Layered procedural brushes as one op:** up to 16 layers, each a
shape or a noise (Perlin, Voronoi, white, lattice) with a blend and clamps, saved as a brush file;
an op kind that names its brush by content id like ADR-0014's prefabs, seeded integer noise, the
file in `svet-assets`; size M to L, likely an ADR; after the algebra. **Edits you can still
change:** a level kept as records of edits (region, brush, order, hidden) in named layers,
re-applied when chunks generate; we replay an append-only log (ADR-0007) and persist edited chunks
(ADR-0003), so moving or hiding a past edit is a level document beside the runtime log that
regenerates the chunks an edit touched; size L, an ADR, read against ADR-0072's authoring text
first; with the editor entries (Later apps).

### Example-based generation from a `.vox` (voxel synthesis)

From another voxel engine: cut a `.vox` into 8-cubed tiles, record the six-direction adjacencies
and solve a new volume by constraint propagation (WFC style), so one hand-made sample gives endless
cave or room variants. **What it takes:** the rules baked in `svet-assets`, a seeded solver as a
`WorldSource` in `svet-world`. Size M to L. **Pick up** when a consumer wants generated interiors
from samples.

### Versioned saves and logs, migrated on load

Our spill and log files refuse any other version (`persist.rs`, `wire.rs`). **What it takes:** pure
migration functions in `svet-world`, one per version step, each tested on fixed vectors. Size S to
M. **Pick up before** the first consumer ships a save or a recorded log that must survive an
engine upgrade.

### Fan-in continuations: "generate these chunks, then bake their light" as one dependency

From another voxel engine (2026-11-19): a job names a continuation that runs once every job in its
group has retired. Ours poll: the live queue re-checks each frame whether a chunk's reach is
resident before its bake may run. **What it takes:** a group counter on the streaming pool's jobs
and a continuation the last one fires; scheduling only, determinism holds. Size S to M. **Pick
up** when a reading names the poll's latency, not the bake, as the wait.

### Hot-reload a logic component, then replay to the current tick

Swap the WASM component when it is rebuilt, then replay the op and input log from the seed to the
current tick, so state stays exact. **What it takes:** a watcher in the fly-through (Plan 0092's
mtime watcher should serve every reloadable file: the WGSL, this component, the settings file) and
a re-instance in `svet-script-wasm`, driven through `svet-net`'s log. Size S to M. **Pick up with**
the authoring loop (ADR-0072), or sooner if writing logic gets slow.

### An engine runtime layer out of the testbed (2026-12-02 review)

`docs/reviews/2026-12-02-codebase-health.md` section 2; owner, 2026-12-02: a plan of its own,
not in Plan 0071. **Placed (owner, 2026-12-02):** drafted while Plan 0071 runs; it runs after Plan 0124
and before Plan 0033's render half, so the outdoor plans land in the engine layer. About 3k lines of engine policy live in `apps/flythrough`: the streaming
radius from mirror pressure (`streaming.rs`), the bake queue's per-frame step and drain rules
(`run/queue.rs`), start-up staging (`run/loading.rs`, `loading/pre_roll.rs`, ADR-0059) and the
entity pool's recovery (`entities/pool.rs`). A second consumer rewrites all of it. **What it
takes:** an ADR (a new `svet-runtime` crate or modules in `svet-render`; the rejected one named)
and a plan that moves them with the testbed as the first caller. **Pick up:** after Plan 0071.

## Entities

### The spider's mover tick costs twice the guess

Read 2026-11-18 at Plan 0079's close (`docs/nfr.md` section 8): 64 spiders' movers read 1.4 ms a
tick in the room course and 2.8 ms on the showcase, +3.07 ms of frame CPU against +1.5 guessed,
while 64 walkers read 0.35 ms. Suspects, none attributed: the pose work per tick (`sample` of a
fourteen-part clip, `blend` while fading, the `Pose` clones into `set_pose` and `prev`, all
allocating), the sphere sweep's candidate boxes where a spider dwells at a pillar's edge (up to 220
ticks), `solid_gradient` at `half` 6 (0.92 µs alone). Plan 0110 Phase 1 profiles `Walkers::tick`
as a reading only. **What it takes:** the cut the profile names (a pose written in place, a tick
every other frame for bodies out of view, a cheaper dwell). **Pick up when** a scene needs more
than about 30 crawlers, or before the first consumer runs creatures on its server tick.

### Pathfinding over the coarse grid and the walkable map

Parked 2026-11-18 (Plan 0079: a seeded wander, no pathfinding). The engine has the movers,
`probe_ahead`, the coarse grid and the per-brick walkable map (0.8 m cells); a creature that goes
somewhere needs a path over them. **What it takes:** a search over the walkable cells (for a
crawler, over faces: the gradient and the contact normals say which are climbable), integer costs
so the server's path is the same on every platform, a string-pull to waypoints the mover's heading
can follow, invalidation when an edit changes a cell (M3's region notifications), a budget per
tick. A plan and an ADR (the graph: cells, faces or both). **Pick up when** the first consumer
asks for a creature that hunts or flees.

### Hundreds or thousands of entities

Parked 2026-11-16 by the owner ("minecraft can have thousands of entities"). Today `MAX_ENTITIES`
64, `MAX_ENTITY_PARTS` 512, 6 instance bits in the hit record; the cost is the trace (64 walkers
+3.4 to 4.4 ms on the RTX, +32 to 34 ms on the Radeon iGPU, growing with screen cover and
shadowing lights). **The owner's direction: trace only the near ones, merge the crowded ones.**
Distance tiers (near traced in full; mid on a coarse merged model; far as one box or impostor, or
dropped below a pixel), clusters re-voxelized together on the GPU into one volume walked once per
ray, shadow rays testing the near tier only; the server's ray query stays exact per entity. On the
CPU side a per-chunk entity list as the broadphase, and an LRU eviction of models from the pool on
top of Plan 0078's free list. **Thousands** means entities rasterized into the hit buffer, which
reverses ADR-0050: an ADR and a spike first. **Pick up when** a consumer needs more than 64 on
screen.

### Jelly entities: see-through glowing voxels, and true soft bodies

Parked 2026-11-16 (the owner's "jelly-like entities, slimes"). Squash and stretch is Plan 0082.
Left: **see-through glowing jelly** (an entity voxel is an opaque cube today; it waits for Plan
0034's translucent voxels, then an amendment that runs the entity walk inside the translucent
march) and **true soft bodies** (a lattice or field over the part's volume sampled by the ray,
which the pool, the grid walk and the query's determinism rest against; ADR-0064's Alternative C):
an ADR and a spike that reads the walk's cost under a deformation field on both adapters. **Pick
up when** a consumer asks for a creature that bends, splits, merges or is seen through.

### Per-entity voxel damage: real holes carved into one instance's parts

Parked 2026-11-16 at Plan 0085's draft. Plan 0085 gives an entity modes without touching its
voxels. A bite where the pick struck needs copy-on-write volumes per instance (under ADR-0060's
allocator, the instance's volume word naming the copy), a per-instance pool budget and eviction, an
edit op on an entity (shape in the part's frame through the composed pose in fixed point, reporting
what it removed per material), the op in the log (an entity op kind, so the model and pose in the
save, ADR-0069's Alternative A), and a per-entity `Arc<Prefab>` for the headless query. A plan and
an ADR. **Pick up when** a consumer asks for damage that shows where it landed.

### Entity placement extras parked at Plan 0077's amendment

From [`references/entity-placement-ux.md`](references/entity-placement-ux.md): a translucent
ghost (Valheim; translucent entity voxels in `entity.wgsl`), model icons as an engine facility
(the fly-through makes them on the CPU through `EntitySet::raycast`; a consumer with an inventory
wants the same renderer, so it moves to `svet-entity` or `svet-assets` at a second user), "pick"
the aimed entity into the belt, several belts. **Pick up** when a consumer or the owner asks; the
first two are small plans, the last two rows in the key table.

### A timeline for clips, kept open

Parked 2026-11-16 at Plan 0063's window: typed keys are enough "for now, but keep it open"; a
timeline or curve view stays out of the engine (ADR-0051). If typed keys fail on a longer clip,
ADR-0051's Alternative A (glTF from Blender) is re-read first.

### The built-in walker and its scripted circle go with the library in the tester archive

Parked 2026-11-18 (Plan 0079's Decision 5). `apps/flythrough/src/entities/walker.rs` and
`Walkers::walk_pose` (its `f32` circle) exist only for a run with no entities library, which the
tester archive is (`scripts/package-tester.sh` ships none). **What it takes:** the archive packs
`apps/flythrough/assets/entities/`; `library::builtin`, the circle and the `with_walker` rows go;
the tests move to the library's walker. A chore. **Pick up** with the next tester release that
ships the library.

## Tooling, tests and process

### Builds write less: one gpu test binary, smaller debug info (owner, 2026-12-01)

Two close reviews and three lanes left the desktop disk-bound (IO full-stall 73 %): each
`tests/gpu_*.rs` links the whole engine, about 40 links per gate per worktree. (a) Fold the gpu
tests into one or two binaries: an order of magnitude fewer writes and a smaller `target/`, but
`check-test-tiers`, `test-changed.mjs --binaries`, the gpu map and every plan's binary names move
to test-name filters. (b) `debug = "line-tables-only"` for test builds: one line, but
`-Csplit-debuginfo=unpacked` (2026-12-01) already keeps debug info out of the links, so read
`target/` size and link time before and after. Pick up: (b) as a quick reading when lanes are
idle; (a) only if `target/` stays a problem after the prune and the bfq + IOWeight fix.

### One cap for all lanes: a systemd slice (owner, 2026-12-01)

Each lane caps itself (4 jobs, 6 GiB); nothing caps the sum (about 20 rustc and linkers on
2026-12-01). Put every lane scope in `--slice=svet-lanes.slice` with one CPU weight, one memory
cap and one IOWeight. Gains one knob and no cross-lane OOM; costs lanes slowing each other, a
shared OOM when the slice hits its cap, and noisier timing readings. Needs the io delegation from
the bfq fix. Pick up only if the lag returns with bfq + IOWeight=10 in place.

### Codebase review 2026-12-02: small fixes

`docs/reviews/2026-12-02-codebase-health.md` sections 2 to 5, the minor and nit rows no plan
owns. Per-frame: the entity library's deep clone (`entities/placed.rs:315`), `split_frames`'
unbounded growth (`run/queue.rs:165`), style tables rebuilt to compare (`run/frame.rs:1110`).
World maps on `RandomState` SipHash (`store.rs:47`) to the bake queue's `ChunkHasher`, which
also closes the determinism gate's hash-chain gap; svet-net into `FLOAT_CRATES`. A const
assert tying `entity.wgsl`'s stack of 8 to `MAX_ENTITIES`. Tests: `gpu_look.rs:288` to
`mod reading`; readings named as bars renamed; `dig_depth.rs:1163,1176` never run. Docs: stale
ADR citations (0092, 0040, 0036), 5 flags missing from `docs/flythrough.md`, `run/mod.rs`'s
`//! TODO`, `frame/settings.rs` to `params.rs`, CLI flags split by topic. Dev chores; batch two.

### The gate tier's tests over the 10 s line, and its wall time

The gate's readings live in `docs/nfr.md` section 7 and `docs/nfr/07-startup-and-build.md`
(quiet at the full clock: 849.9 s at Plan 0087's close, under the 19 min line; the lavapipe group
runs at `max-threads = 2` since 2026-11-24). What is still owed, merged 2026-12-01 from four
entries:

- **The tests over the 10 s line.** 31 at Plan 0087's close by `node scripts/test-times.mjs`;
  not read which share the two lavapipe threads with a neighbour and which are over alone. Each
  is the gate's only test of its mechanism (the list is in `docs/nfr/07-startup-and-build.md`). On
  lavapipe a `Frame::new` costs 2.4 to 2.8 s and a 16-frame mean about 0.08 s, so sharing one
  Frame across a test's arms cuts more than fewer frames. Plan 0083's five castle tests: two
  (`the_spider_builds_on_every_source_castle`, `the_castle_world_maps_the_structures`) need only
  the castle's material table, which `setup::world_table(&args, &setup::materials(&args))` gives
  without the build; three need the built castle (soak marks or one shared build).
- **Two tests at the line since Plan 0108** (`gpu_loading::a_pre_roll_boxed_at_zero_ends_at_the_near_chunks`,
  `gpu_frame::the_passes_built_on_four_threads_are_the_passes_built_on_one`): the first takes
  `#[ignore = "soak"]` on a quiet reading over the line (its CPU twin holds the claim), the second
  has no twin and stays.
- **A quiet re-read** after the closes of Plans 0100 to 0111, whose gates were loaded (1000 to
  1420 s): main after the merges, per-binary sums compared with the 849.9 s log.
- **The per-test fixed cost is the light pass's compile on lavapipe** (which keeps no compiled
  code, so no cache helps): the fly-through's light-pass build stage read 3.7 s against 2.7 before
  Plan 0086, about 1.4 s on every frame-building test. The next step: a per-module compile reading
  (`pipeline_times` per `PASSES` row) to name the module that grew.
- **Three lavapipe threads (owner question):** at 3 one test slowed 3x
  (`a_baked_view_is_final_on_its_first_frame`, 6.7 to 21.8 s; wall 889.7 s against 1190 at 2 on
  the capped clock). A one-line change in `.config/nextest.toml`.

### The dev box's clock: the lane rules' power check is owed

The AC drop of 2026-11-23 left every core capped at 3.3 GHz for a day (readings from 2026-11-23
15:14 to the evening of 2026-11-24 are "at the cap", about 1.42 times slower in compute-bound
work); the owner restored it by re-registering the amd_pstate driver. **Owed:** a check in the
lane rules' power check (`scaling_max_freq` against `cpuinfo_max_freq`) so the next one is caught.

### `svet-render::exposure` hangs on WARP since Plan 0057 Phase 7

Done 2026-12-01 by chore-backlog-1201 (9e07594f).

### llvmpipe on CI is built from the Mesa 26.2.6 tarball

Mesa 26.0.x's own SIGSEGV (2026-11-08); CI's Linux arm and the weekly soak build lavapipe from the
release tarball by sha256 in `.github/actions/lavapipe` (owner: no package source that cannot be
pinned). **Left:** the build comes out once the runner image ships Mesa 26.2 or later. The bisect
is in this file's history at `193cae15`.

### `split-debuginfo` on Linux only (owner question)

Done 2026-12-01 by chore-backlog-1201 (46ac86d2).

### The harness after Plan 0098's windows: what the settings walk left open

The chore (2026-11-23 to 25) is done: `scripts/rehearse-window.mjs` renders a session's runs
headless into one sheet, `apps/flythrough/tests/gpu_settings_rows.rs` walks every render settings
row with its `INERT` list (each inert row with its reason), `apps/flythrough/src/inert.rs` marks
inert menu entries, `run/hud_live_tests.rs` proves every HUD row from live state. **Open:**
whether `Frame::reset_exposure` should set the exposure the next frame's passes use, so a caller's
reset (a jump of the view) has no first frame at the old exposure (the walk works around it with
`Frame::restart_as_new`). Two inert rows whose need is open: `lighting.sky_down_skip` and
`lighting.candidates` (0 pixels in every arrangement the walk tried).

### Renders on the RTX that differ run to run: the clip example, and settled starts under load (2026-11-26, 2026-11-27)

Three findings of Plan 0093 (`docs/plans/logs/0093.md`, C3, D3, G9, G12), one question: a still or
loop claimed as one picture per command is one picture most of the time.

- **The clip example** (`clip --clip walk --seed 1 --fps 25`, no live queue, no bake thread, no
  clock): two runs are the same for frames 0 to 11 and differ from frame 12 on in about a hundred
  scattered pixels (largest channel difference 14); a seventh render of the spider's loop left the
  common frames at frame 6 with 55 to 79 pixels off at the night's lowest load, so load is not
  what moves it. The cause is inside `Frame::step`'s passes or the driver. **The reading:** count
  the departures over some twenty runs and the frame each leaves at, then pairs with one pass off
  at a time (the upscaler at scale 1, the filter, the temporal pass, the entity pool), on the RTX
  and on lavapipe.
- **Settled starts** (`--settled-start`): the forest's hero differs under load in one 24 x 24 patch
  (a far tree crown, another shading, up to 60 levels); the lamp cave's still has three states
  over fourteen renders (the rare ones under higher load). Every run prints the same `settled:`
  counts; the settle ends on chunks and jobs, not on the light store, and the pre-roll's coarse
  pass is ended by its 5 s wall box (1489 to 2564 coarse chunks left). **The reading:** the same
  shots with `--pre-roll-stepped` under load and idle, the PNGs grouped; if the groups remain, the
  light records of the chunks under the differing pixels, and whether the settle's end should wait
  on the light store.

**Pick up** when a golden or a loop's check turns flaky, or a plan asks for bit-identical frames
from a fixed-step tool.

### Windows draws the whole image two to three times darker than Linux

Noted 2026-11-15 (the owner's Windows run, v0.54.0, RTX on Vulkan, the window on the iGPU's
display): every scene about 2 to 3x darker. The code side is done (chore-surface-format: the
format and colour space logged and in `run.json`, 8-bit UNORM preferred, the exact sRGB decode;
the Windows run used `Bgra8Unorm` and a straight copy, so no code path explains it). **Left:** a
Windows and a Linux screenshot of the same pose compared by pixel values; equal bytes point at the
display or OS (HDR's SDR brightness, Vari-Bright). At the owner's next Windows check.

### The menu with a gamepad, in a window

Owed since Plan 0080's close (no pad at hand): one windowed run with a pad, Start through the
tree, South into the dig radius's edit mode, the D-pad stepping and repeating, East back, Select
for the stats. The headless tests cover the mapping. At the next window session with a pad.

### The F9 steps view drops the window to about 14 fps

Seen 2026-11-21 (`docs/plans/logs/0098.md`, scene A; RTX): the `steps` view drops the window to
about 14 fps and the compositor flags it unresponsive. Unread: the view's own pass, or a cheaper
path it disables. Pick up with the debug views (M7) or Plan 0118's inspector.

### The forest dig at depth is checked by name on the RTX alone (2026-11-27)

From Plan 0105: the forest's bars at depth (`gpu_outdoor`'s `dig_depth::reading`) could not become
a soak test, since on lavapipe the rig's start alone took 25.5 minutes on a debug build. Lavapipe
holds the synthetic shaft and the fresh hole from above; no CI run sees the forest's sky at depth
or a dig into a shaft's wall from inside. **What it takes:** a forest rig that drains on lavapipe
inside the soak tier's time (unread: the drain's frame count there, whether a hole 7 m down holds
enough pixels at a quarter size); not an edited forest. **Until then** a plan that touches the held
estimate, the dig's hold or the temporal pass's dig path names those two readings on the RTX.

### `the_underground_eye_streamed` passes without its leak, and its queue bakes one chunk in 240 frames (2026-11-26)

From Plan 0106's close (`docs/plans/logs/0106.md`, Phase 6b). The soak test bounds the direct
part's provisional leak at frames 60 and 240; on today's tree `direct` reads 0.0000 at every
frame, so the bounds hold with nothing to bound. Read, not explained: the whole stream is in place
at frame 1, and from frame 30 to 240 the queue's line stands at `baked 1 unbaked 925, depth 924,
waiting reach 16, hit chunks with no block 35`. **What it takes:** the queue's per-step line on
this rig for 240 frames (why 924 chunks stay unbaked; Plan 0109's blocked mark is a candidate);
then the causal form of the claim (the stream held behind a gate the test releases, as
`gpu_shutdown`'s `Gated` source). Not a simpler scene, no bound moved. **Pick up** before the next
plan that touches the column wait or the young visibility pair.

### A second `Frame` on one rig does not drain its bake queue, and the dig rig's queue never drains

Two sightings, read in this order. **The dig rig** (Plan 0098's close): with the window's queue
flags the rig holds 102 to 107 chunks in view waiting after 30 000 frames on the RTX, because its
frames are submitted with no wait on the device, so its job loop reads back one submit in about
190 frames; "drained" and "waiting" are the same state on the RENOIR's runs. **What it takes:**
the rig's stepper polls the device a frame as the fly-through's loop does, then Plan 0098's landing
table read again on a truly drained queue. **A second `Frame`** (Plan 0094's Phases 1 and 2): on
the hills, the castle and the forest the queue did not drain in 30 000 stepped frames on a second
frame where a fresh process drained in 1200 to 3300; Plan 0094 runs every arm in its own process.
Read before any gate test shares a rig between two frames.

### A dug chunk's settled light differs from a one-shot bake

Read 2026-11-10 (Plan 0060 Phase 3, `a_dig_is_never_withdrawn`): after the dig settles, chunk
[2, 0, 0] differs from a one-shot bake of the edited world; the other chunks match. Not the
withdrawal and not the order (the same under both). A guess: a neighbour whose light reads the dug
chunk is not re-baked after the dig, or is re-baked before the dig's own job lands. **What it
takes:** a headless test that digs, settles and compares every chunk with a one-shot bake, then a
fix in the live queue's dirty-neighbour rule. Added at the owner's call (2026-11-11).

### The bake and strip examples drift from the fly-through's lighting defaults

Parked 2026-11-13. `apps/flythrough/examples/bake.rs` and `strip.rs` build the library's `Lighting`
and miss the fly-through's defaults (`flythrough::default_lighting()`, which `hero.rs` and
`clip.rs` take), so their readings and stills differ from the window. The fix is one call each and
a re-read of anything that cites their figures. Pick up when a plan next reads a strip or a bake.

### Mouse pointing and text events for the apps' menu

Parked 2026-11-16 (Plan 0080's question 4). `svet_app::Input` reports no cursor position and no
text events, so the menu is keys, wheel and clicks, and its palette types from `KeyCode` (wrong
letters on a non-QWERTY layout). **What it takes:** `Input::cursor` from `CursorMoved`, the cursor
unlocked and shown while the menu is open (the Wayland grab quirks), a hit test per row,
`KeyEvent::text` as bytes for the filter. **Pick up** with "The in-window menu's future beside the
inspector" (Later apps), or when a non-QWERTY layout types wrong. A reference for the pointer-driven
form: The Far Lands' inventory panel (click into a slot, drag onto a slot, a search box;
[`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](reviews/2026-12-02-far-lands-render-distance-and-menus-look.md), menus 1 and 2).

### A documentation site

Parked 2026-11-11 (owner: "will address this later"). A public site (Starlight, rustdoc beside
it, mermaid built in CI, a Pages workflow); Starlight's npm tree falls outside `cargo deny`, mdBook
is the lighter alternative, so an ADR. A cheap first step needs no site: four numbered guides in
`docs/` (get started, build, a first consumer, the threads), each under a page. **Pick up** when
the owner asks.

### A consumer's settings file in the render example

Parked 2026-11-12 (owner, at the settings-menu interview). The fly-through and the tester keep
render settings in a TOML file through an app-side field table
([Plan 0073](plans/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md),
ADR-0058); the engine stays file-free (ADR-0055). An example showing a consumer doing the same
belongs in [Plan 0071](plans/done/0071-the-consumers-path-a-render-example-a-renderer-tested-alone-names-and-errors.md)'s
render example or beside it. Pick up after Plan 0073 closes, if 0071 has not taken it.

### Per-job performance tracking: reserve, retire and scopes per streaming and bake job

From another voxel engine (2026-11-19): a job's scopes drawn over its reserve-to-retire span. Our
streaming workers and bake jobs are timed as stages and per-second lines, never as one job from
its queueing to its retirement, so a job that waits long and runs short reads the same as one that
runs long. **What it takes:** a job id and a reserve and retire frame index on each job, recorded
into the profiler's frames as a span on the job's worker lane; a tally of jobs retired late per
second on the HUD. Size S on top of Plan 0091, which leaves it here. **Pick up** after Plan 0091,
when a streaming or settle entry asks why a chunk arrived late.

### World-space debug lines: lines, boxes and a highlighted voxel over the frame

From another voxel engine (2026-11-19). We have a cutaway view, the HUD's text grid and the entity
mark (ADR-0074); no way to draw a chunk's box, a sweep's path, a light's reach or a job's chunk in
the world. **What it takes:** a line list the app fills each frame (world-space segments with a
colour), drawn by one pass after the composite and depth-tested against the hit buffer's distance;
`svet-render` owns the pass, the app owns the list. Size M. M7's debug views (material ids, coarse
grids, flags) need it as their canvas; Plan 0091 leaves it here. **Pick up** with the first M7
debug view, after Plan 0118.

### The perf and memory pages as ranked top passes and pools used of capacity (2026-12-02)

From [`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](reviews/2026-12-02-far-lands-render-distance-and-menus-look.md) (menu 3): The Far Lands'
debug panel answers "what costs most now" and "how full is each pool" in thirteen rows: the
five costliest GPU passes ranked (the set changes with the scene), and each fixed pool as used
of capacity with a percent (`bricks 1504197 / 5960000 (27 %)`, `light RAM 0.08 GB / 2.00 GB`).
Ours shows every pass in a fixed order and pools in raw bytes. **What it takes:** a sort and a
cut to five of the GPU scopes on the `perf` page; the mirror, store and queue rows as used / cap
(%) on the `memory` page; apps only. **Owner, 2026-12-02 (a): taken** into Plan 0118 Phase 4
by its "Amended 2026-12-02 (owner, Far Lands review)" section; the entry leaves when that
phase lands.

### A typed command line in the window, on the inspector's words (2026-12-02)

From [`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](reviews/2026-12-02-far-lands-render-distance-and-menus-look.md) (menu 4): a slash-command console
with a completion list of commands and their arguments (`/time set <sunrise|day|noon|...>`), a
history of answers, and unknown commands in red. Our palette finds and flips an entry but takes
no argument. **What it takes:** the palette accepts a typed line in Plan 0118's protocol words
(`set time 21:00`, `flip lamp`), completion from the key table, the answer as the notice row;
one grammar for the owner, the agents and the inspector; apps only. Needs text events ("Mouse
pointing and text events", above). **Pick up:** after Plan 0118 closes. **Owner-decided
2026-12-02 (a):** after Plan 0118, the palette accepts typed protocol lines with completion from
the key table; not dropped in favour of the inspector alone.

## Close-review leftovers, by plan

Small items a close review found, none blocking, each a dev chore or a reading when its area is
next open. An item leaves when it is done or a plan takes it.

### Plan 0122's leftovers (close review, 2026-12-02; re-close 2026-12-03)

From [Plan 0122](plans/done/0122-tree-models-with-real-variety-size-classes-to-giants-and-a-first-region-map.md)
(ADR-0101; readings in `docs/plans/logs/0122.md`).

- **Two CPU tests soak-marked against `docs/nfr.md` section 7** (a CPU test over the 10 s line
  stays in the gate, for the Windows arm): `planted::a_turn_is_a_view_of_its_prefab` and
  `far_field_source::giant_far_copies_match_the_downsample`. Unmark them, or cut their scenes so
  they fit; the owner's call if neither.
- **The plan's CPU tests run over their stated times** in the re-close gate (clock-capped,
  indicative): `a_giant_is_one_piece` 28.5 s, `giants_never_float_on_the_hills` 25.7 s,
  `the_kinds_read_apart` 25.3 s, `the_biomes_are_the_same_in_any_order` 25.1 s,
  `the_sizes_are_the_same_in_any_order` 24.1 s; alone they pass in 6 to 9 s, and the merge
  check's quick tier timed three of them out at 30 s at a load of 15 to 27.
  The entry "The gate tier's slowest tests" (Next up) takes them: share the grown items' build
  across the tests (a fixture built once) before any mark.
- **`--woods sizes` and `biomes` readings owed before either becomes a default:** the far-field
  memory and the near census (`world_budget` has no `--woods` arm), the slow pan's hit pass,
  the RADV iGPU, and the start-up: the grown items' build reads 3.4 to 4.6 s on 4 threads,
  loaded, against section 7's 3 s line. The far switches with giants wait on Plan 0033's render
  half, with Plan 0116's far half.
- **The vines on the switched outdoor start:** with `--vines on` the switch reads 125 loading
  frames (plain debug build, loaded), against 5 with the vines off and the test's 1 000-frame
  backstop. Read it again with Plan 0124's wall-time bar for the vines' default (with "Plan
  0121's leftovers").
- **The `profiler` build's bimodal outdoor start** (5 or about 100 loading frames on main and
  the tip alike; the fix pass's second reading): a hypothesised race between the main thread's
  first steps and the workers, untested. Take a Tracy capture with worker scopes when the
  loading screen is next open.
- **The plan's Notes still read the switch test as failing** (written before the fix pass); the
  close status line says it passes. History, kept as written.

### Plan 0121's leftovers (close review, 2026-12-03)

From [Plan 0121](plans/done/0121-the-decoration-passs-own-cost-a-halo-shaped-by-the-rules-reads-and-a-presence-pre-test.md)
(ADR-0100; readings in `docs/plans/logs/0121.md`).

- **The overgrown canyon's residency to idle is unread** on the finished engine (306.6 s
  before, 21.7 s plain). Its rig was `live/decor_ruins.rs`, untracked on Plan 0114's lane and
  gone; `decor_cost residency` streams only the hills. **Owed by Plan 0114** before its close:
  a committed `--scene canyon` arm of `decor_cost residency`, read once.
- **The vined hills' residency after Phase 5** is unread (361.5 s before it, 83.8 s bare,
  loaded). Read it with Plan 0124's wall-time bar for the vines' default.
- **`the_vines_are_the_same_in_any_chunk_order` read 17.3 s in the close gate** (CPU, stays in
  the gate by the owner's rule; 5.8 s alone); the gate entry "The gate tier's slowest tests"
  takes it.
- **The hills' rock-band early-out outside the carve's grown box** reads rock where
  `OutdoorSource::material` can read a cavern in the band's lowest seven layers (Phase 5's
  Notes). Kept for bit identity; fix it with the next re-pin of `outdoor_vector`.

### Plan 0119's leftovers (close review, 2026-12-02)

From [Plan 0119](plans/done/0119-bloom-from-hdr-emission-a-dual-filter-chain-after-the-upscaler-before-the-tone-pass.md)
(readings in `docs/plans/logs/0119.md`).

- **The cost readings were all loaded** (1-minute load 3.8 to 42.8; `docs/nfr/02-frame-budget.md`,
  "The bloom per profile"). Owed in a quiet slot, release, headless, three rounds: the chain at
  3 and 5 levels on the RTX 3080 Laptop at 1080p (FSR 2 and the floor form read 1.96 to 2.70 ms
  against the Floor's 3.0 ms line; one hills run at 5 levels read 3.06), and on the RENOIR at
  720p, where 1.39 to 1.56 ms keeps Portable at 0 levels against the plan's 1.0 ms bar.
- **The sky's done-when was read on the RTX only** (the hills at noon, no sky pixel moved). On
  lavapipe `--settled-start` on the outdoor source never settles, so no committed test holds it
  on a real sky; `the_sky_passes_nothing` holds it on an all-air chunk.
- **The cave at the README `dig` pose does not settle on lavapipe** (`--settled-start` exits
  "not settled after 50000 steps" after 443 s at 320 x 180). The vein golden renders the level's
  vein in process for that reason. Read why before a streamed-cave golden is asked for.
- **`gpu_bloom_golden` sets the cave's exposure by hand** (ceiling 4.0, pull 1.5), not from the
  fly-through's `CAVE_EXPOSURE_MAX_EV` and `CAVE_HIGHLIGHT_PULL_EV`; a change to either leaves
  the golden on the old pair. Read the constants (or `set_ceiling_and_pull`) in the test.
- **The chain's textures stay allocated** (27.6 MB at 1080p) after the level count goes to 0 or
  FSR 2 is turned off; `Bloom` is made once and never dropped. `BloomBinds::passes` also builds a
  `Vec` of names every frame. Both are small; take them with the next edit of `frame/bloom.rs`.
- **The pull bound lives in the apps** (the cave's start, `OutdoorArgs::set_ceiling_and_pull`);
  the engine's default stays `None`. Moving it into `AutoExposure::eye()` is an ADR-0081
  amendment, not a chore.

### Plan 0112's leftovers (close review, 2026-12-01)

From [Plan 0112](plans/done/0112-the-rich-profile-and-the-voxels-colour-in-layers.md). Every
reading was taken loaded (1-minute load 1.8 to 39; the figures are in
`docs/nfr/02-frame-budget.md`, "The Rich profile and the voxels' colour per profile"). Owed in a
quiet slot, RTX, release, headless: Phase 1's re-read of the Rich profile against Floor (the
hills, the forest and the castle gate, three rounds; the castle's loaded Rich runs read over
Floor's range), and a quiet timing of `a_zero_row_leaves_the_composite_unchanged` (marked
`sole`, 13 to 95 s loaded; it leaves the sole mark if it reads under the 10 s line). Portable's
`composite` delta on the RENOIR (+0.075 to +0.195 ms against a guess of under 0.05) is accepted
as a reading. The grain stays an off setting in every profile (ADR-0090's Outcome).

### Plan 0091's leftovers (close review, 2026-12-01)

Its Phase 13 readings were all taken loaded (1-minute load 6.8 to 31.4; the figures are in
`docs/nfr/02-frame-budget.md`, "The frame profiler's overhead"). Owed in a quiet slot, RTX,
release, headless, three rounds: the `profiler` build's frame CPU p50 against the feature-off
build on the level and the `--glide 300` cave (the cave's 4522 scopes a frame are fifteen times
the line's premise); the `profiler` and `profiler-tracy` builds' added compile time; and the cave
dump's write time (7.5 s for 240 frames against 7.5 ms on the level: profile `Dump::write`'s
fold, engine view and aggregate before an agent or the window's `profiler dump` entry leans on
it). Plan 0117 cut the queue step to 0.76 to 1.01 ms a frame in the cave glide; the 1.0 ms line
stands (`docs/nfr.md` section 2).

### Plan 0111's leftovers (close review, 2026-11-28)

From [Plan 0111](plans/done/0111-the-stagger-in-flight-on-streamed-scenes-read-quiet-after-plan-0107-then-cut.md)
(readings in `docs/plans/logs/0111.md`).

- **Phase 6g (the render thread never waits on the workers' queue lock) was not run;** its text,
  test and bars stay in the plan. **Pick up:** a loaded tester run on the tip whose `slow frame:`
  lines are `update`-led.
- **6h's cut half (the column map's strip flush) was not built;** the quiet cave printed no slow
  frame, so no copy-led frame was left to cut. **Pick up:** a run whose copy-led `slow frame:`
  lines carry 20 or more writes and tiles together; `gpu_world/columns.rs` is Plan 0033's
  level-tiles brief's.
- **`alloc` p99 is still over its 3.0 ms line:** 4.88 / 4.90 ms on the quiet cave at 2560 x 1440
  (`docs/nfr.md` section 2). Plan 0117 Phase 3 read why: `allocate slots` is the stage that
  spends ADR-0089's 6 ms sync budget while chunks are pending, so its p99 reads the budget, not a
  chunk's cost; its cut (`note columns` 1.55 to 0.32 ms a frame) bought 24.5 % less in-budget
  cost a chunk and 45 more chunks a sync. Plan 0117's close (2026-12-02) ruled the line reads a
  chunk's cost only where the budget does not bind (`time deferred chunks` p50 0); while it binds,
  the in-budget cost a chunk is the figure (`docs/nfr.md` section 2). Open: a reading where the
  budget does not bind.
- **The hitch line is read at 720p only** (Phase 7); the RENOIR is not read under the defaults.
- **The `bake lists:` exit line holds the backlog's peak, not its frame:** a line naming the
  peak's frame and the frames it took to drain. With the landing fade's rewrite (Performance).

### Plan 0109's leftovers (close review, 2026-11-27)

From [Plan 0109](plans/done/0109-a-blocked-chunk-is-checked-again-when-its-blocker-clears-the-start-on-a-streamed-world.md).

- **A dropped mark un-passes a chunk:** `QueueRead::passed` counts a blocked mark as passed, so the
  pre-roll's coarse count can fall between steps on a streamed world; unseen (every run ends its
  coarse pass on the 5 s box). A reading with the next plan that moves the coarse pass's end.
- **Two branches of the rule have no CPU test** (the drop's `quiet_until` reset and
  `BlockedMarks::untracked`): two tests on `bake/queue/blocked_tests.rs`'s rig.
- **`RUN_BOUND` (440 s) is a kill guard sized on gate children alone;** resize to 490 s or pass
  the adapter to `gpu_shutdown`'s children at the next change to that file.
- **The border fix's side effect (`52700c24`), unmeasured:** while the store lacks a chunk the
  shadow still holds, its ruled neighbours are listed and dropped at every opening; a count per
  opening in a moving thread-on run.
- `bake/held.rs` and `shaders/temporal.wgsl` stand at 1197 of 1200 lines: the next change to
  either splits it first.

### Plan 0108's leftovers (close review, 2026-11-27)

From [Plan 0108](plans/done/0108-the-start-up-readings-a-shorter-pre-roll-and-the-cold-pipelines-split.md).

- **`--source cave` under `near` in a window is unseen (an owner look):** one launch of `--source
  cave --hud` at his next sitting; if he sees black patches, `cave` takes `full` (one line of
  `default_pre_roll` and its test's row).
- **No gate test starts the fly-through under `near`:** one headless `--pre-roll near` start
  beside the loading children (`gpu_loading`), asserting the queue row and the box text.
- **The in-view wait after the first frame was read once an arm, loaded** (`near` 6.6 s against
  4.9 on the RTX forest, 10.1 against 6.7 on the RENOIR): three starts an arm at a quiet hour
  before the figures are compared.
- **The tester's runs start on `near`,** so a run's frame figures from an archive before v0.82.0
  are not comparable with one after over the first seconds.

### Plan 0107's leftovers (close review, 2026-11-27)

From [Plan 0107](plans/done/0107-the-mirrors-slot-image-packed-on-the-stream-workers.md).

- **The first selection reads the material flags** (`GpuWorld::select`): no test asserts the first
  selection's sizes against the upload's. A CPU or lavapipe test: a first sync over translucent
  bricks at a tight budget selects what the second sync would.
- **`mirror pack` shows where it does nothing:** the HUD row, the `U` key and the `threads:` line
  are live on a bounded scene with no streamer. Hide them without a streamer, or say so.
- **The README's `hud` still was not re-shot** after the row landed (with "The README's images").
- **`run.json` carries neither `poll` nor the two `streaming:` exit lines;** stdout only.
- **The held images reach the 64 MiB cap in the cave bench** (1.9 to 3.3 % of the chunks refused,
  packed inline); the cap is the plan's proposal, never re-set, not re-read under the defaults.
- **Phase 6 (the light placement's wanted set kept in order) was not run;** with "Plan 0096's
  leftovers", the glide's `light place`.

### Plan 0105's leftovers (close review, 2026-11-27)

From [Plan 0105](plans/done/0105-the-digs-flash-at-depth-a-held-estimate-that-follows-the-holes-own-light.md)
(rulings in `docs/plans/logs/0105.md`).

- **The edit's wait against its line, on a quiet machine:** `docs/nfr.md` section 4 pins it at
  most lockstep's bake call on the same dig frames; Plan 0105 added work at an edit and every
  reading of 2026-11-27 is loaded. Plan 0099 Phase 6d's `--dig-at` pairs on the RTX at load1 under
  2, written into `docs/nfr/04-edits.md`. The first quiet hour, before the next tester archive.
- **A whole dig's look, judged by nobody on purpose:** the ground beside the hole darker on 0.46 %
  of the ring for two frames, 1.37 % of the hole black over 32 levels before the landing (0.25 % at
  Phase 7a; the rise unexplained). Pick up if the owner names a dark blink digging far from baked
  light.
- **The shader's read of the dig's mark has no gate test:** `store_dig_held` and the moments' w 2
  are held by soak tests alone; a change to `temporal.wgsl`'s dig path is caught weekly.
- **A small chore:** `DigEstimate::Depth`'s doc, `--dig-estimate`'s help and its `docs/flythrough.md`
  row describe Phase 3's estimate, not the shipped one (`bake/held.rs`'s module comment has it
  right); the print `dig_held pixels` (`gpu_outdoor/dig_depth.rs`) counts every pixel whose
  moments' w is 2 (a dig's mark or a stale ring face), so rename it or give the hold a mark of its
  own; `QueueStats::held_ns`'s comment names `held_visibilities`, the call is `held_cells`.
- **Two `surface` figures read higher under load** (the held estimate 4.10 ms, the D+0 step 5.8 to
  11.5 ms at load1 44 to 49); `surface` is not the default. Read again with the first item.

### Plan 0100's leftovers (close review, 2026-11-25)

- **A gate test for the bake's key ray at its cap.** The claim (a closed cave's floor bakes key 0
  on 64 of 64 faces, 255 with no roof) is `gpu_bake_rule`'s soak test
  `a_key_ray_that_ends_in_air_under_a_roof_is_not_lit` (18.6 to 19.7 s on lavapipe); the gate's
  sibling passes with or without the clause. Owed: the same claim on a rig small enough for the
  gate (one settle, a cave a few chunks wide, air taller than a light radius of 1), under 10 s.
- **Plan 0100's own GPU test** (`gpu_sun`'s `the_approach_penumbra_under_the_column_scores_the_cover_ray_alone`,
  8.8 s loaded) is read against the 10 s line with the gate's quiet re-read (Tooling).

### Plan 0101's leftovers: the record by rule (2026-11-26)

From [Plan 0101](plans/done/0101-the-record-by-rule-at-every-opening-an-audit-on-the-real-scenes-first-then-the-three-exclusions-lifted.md)
([ADR-0085](adrs/0085-the-zero-record-is-ruled-on-the-mirror-as-it-stands-exact-by-the-re-list-not-by-the-columns-finality.md)).
None is a fault seen in a run.

- **A ruled record's border under the bake thread:** the chore `chore-border-faces` (2026-11-27)
  drops a ruled listing whose step's shadow holds a neighbour full. Left: a moving camera and the
  image are not read; the count per opening is Plan 0109's leftover above.
- **The in-view landing follows the pre-roll's length, by about 20 s:** every RTX forest run whose
  pre-roll ran 378 steps or more landed its view 12.0 to 13.5 s after the first frame, every one of
  285 to 315 steps in 30.0 to 37.9 s (`docs/plans/logs/0101.md`, "The second close review"). A
  drain row is comparable only between runs of one pre-roll length; a reading rig that pins the
  pre-roll to a step count is owed before the next plan that moves these rows.
- **A lockstep opening that only rules sets `quiet_until`:** a ruled push opens no job, so such
  an opening reads as nothing ready (`open_step`, `score_and_census`, `counted_idle`). A test on
  the rule's rig with only buried chunks would show whether the drain stalls.
- **A gate-sized form of the two soak-born rule rigs** (`gpu_bake_rule`, 9 to 13 s each on
  lavapipe).
- **The `faceless` set has the border's dependence too:** a chunk with no face against neighbours
  read as rock is marked faceless and nothing lists it again when a neighbour arrives.
- **A debug build with the bake thread on a real scene** is run by no test (`sync_pool`'s
  whole-reading check is a `debug_assert`); read once by hand at the close, no panic.

### Plan 0099's leftovers: the bake thread (2026-11-26)

From the close's reading of `bake/thread.rs` and `bake/link.rs`.

- **A write list over the frame's cap is dropped in a release build:** `Lists::take` refuses a
  list over the cap and its callers check with `debug_assert!` only. The maker never makes one
  (the two caps are one constant), so an invariant, not a path; the fix is to take the list
  whatever its size and count it (the `over` reading exists).
- **The two tests that prove the thread end to end are soak-marked** (`gpu_queue`'s
  `the_threaded_queue_drains_to_the_lockstep_store`, `gpu_shutdown`'s
  `the_headless_flythrough_with_the_bake_thread_exits_within_bound`, which also asserts nothing
  that shows the thread started): a gate-sized form of each is owed.
- **No test covers** `CycleLine::line`'s text, that a run prints `queue fed:` and `bake thread
  cycle:`, `FrameMessage::coalesce` on its own, or that `Frame::set_bake_thread(false)` and
  `--bake-slots` reach their mechanisms.
- **The inbox is bounded by the bake thread's pace, not by the residency** (ADR-0083 states the
  residency, which holds for the change list only); a stalled bake thread grows it until the stall
  ends. Not read.

### Plan 0098's leftovers (close review, 2026-11-24)

- **Sequence B's "settled after" claim is thin** (`dig_line::hold::claims`): B's digs 16 frames
  apart, or the reference at the chunk's second landing.
- **No gate test renders a held record:** `gpu_lights::a_fresh_hole_holds_one_value_between_black_and_white`
  is a soak mark (11 to 13 s on lavapipe); a smaller rig under 10 s.
- **`every_profile_holds_the_calm_picks` does not read `dig_hold`:** one more field in the tuple.
- **`open_digs` knows a dig's fade by `frames == DIG_FADE`** (`bake/queue/digs.rs`): a flag on
  `Fade` says it.
- **`--dig-hold rays` stays as the image test's bite check;** the owner rejected its picture, so
  remove it once the test has a bite check that needs no arm (the owner's call).
- Under `key far baked` (not a pick) the key record still steps at a landing; `source fade` mixes
  in linear light from black, so its first frames are large on the display.

### Plan 0097's leftovers (close review, 2026-11-23)

- **`SkyAround` is not reset on an exposure reset or a teleport:** its `reset` runs only when the
  floor's term is off (`frame/encode.rs`), so after a jump the floor's share smooths from the old
  place's value. Reset the smoother with `Frame::reset_exposure`, a clause in
  `the_floor_share_settles_at_tau`.
- **The floor term and the lift reach the shader through soak tests alone;** a gate-size rig with
  a baked floor record would close it.
- **`tau_around` (1 s) has no word from the owner.** Whether highlight protection wants an ADR of
  its own (ADR-0081's Outcome records it meanwhile) is open too.
- **Readings owed quiet:** the stop guard's lavapipe time (8.65 and 8.95 s loaded; its soak mark
  comes off under 10 s) and the floor walk's CPU time.

### Plan 0096's leftovers (close review, 2026-11-23)

- **The glide's `light place` where a default buffer evicts:** 2.16 / 6.19 ms p50 / p99 in the
  owner's cave glide against "under 2 ms". Plan 0117 Phase 4a read it quiet: the wanted set is 34
  to 36 % of `place lights`' self (the ordered set was not built), and 64 to 68 % of the chunks
  written are re-placements of far chunks evicted for a fit they did not make (fragmentation:
  about 8 000 free samples in about 1 000 holes). Phase 4b's victim-by-the-run-it-frees
  (`43e0c34f`) is built and tested and ships (Plan 0117's close: no worse than the farthest-first
  loop by its oracle test); its quiet pairs (2026-12-02) evicted nothing on either arm, so it is
  unread. **Pick up:** three pairs (`pre4b` against the tip) in a run that evicts, against Phase
  4b's bars in Plan 0117; if bar (2) (`write lights` at least 0.5 ms a frame lower) misses,
  revert the scan and keep `light_demand`.
- **The listing census reads no bands** (`--queue-census` counts every surface chunk as near): give
  the census the view's `Bands`, with a CPU test.
- **Faceless chunks at the residency's edge reach the listing** (one listing each, no job); as is
  unless a census shows the count growing faster than the sphere's surface.
- **The Portable profile's 720p is stretched to the window's shape** (about 3 % wide, no
  letterbox; the owner called it acceptable). The fix: the hint's pixel count at the window's
  aspect; and the fixed output as a readable row of the engine's profile so a game that picks
  `Profile::Portable` is told.
- **The per-phase GPU run picks its binaries from the changed files:** done 2026-12-01 by
  chore-backlog-1201 (2c005552).

### Plan 0094's leftovers (close review, 2026-11-20)

`a_rare_hit_is_clamped` (`gpu_sun/history.rs`, soak) passes with the clamp off too; a clause on
what the clamp changes, or a rig with more than one hit. Unread costs: the no-record prior's arm A
on the RENOIR during a stamp's bake (a linear guess of 14.6 ms, `docs/nfr/02-frame-budget.md`), the
no-ray fade's temporal and composite cost.

### Plan 0083's leftovers (close review, 2026-11-19)

- **Pending placements (`svet-world`):** the poll thread blits every placement an inserted chunk
  lists under the store's write lock (`stream/mod.rs`, `commit_residency`), up to a 64³ blit a
  placement while every reader waits: blit into the held chunk first, then apply what arrived since
  under the lock. A placement outside a finite `World::extent` lives for the session: drop those
  coordinates at stamp time and report the pending bytes. Two stamps at once can order an overlap
  differently in resident and pending chunks: `stamp`'s doc says the caller serialises stamps. The
  `Arc` copy is "Prefabs shared across placements" (World).
- **Scenes (`svet-assets`):** `VoxScene::load` honours a hidden layer only on the outermost
  layered transform of a path; check every transform's layer and add the nested case to
  `hidden_layers_and_nodes_are_not_placed`. The grammar example in `materials.rs` and a comment in
  `rows.rs` name the fly-through's castle and torch.
- **The coarse grain (`svet-render`):** instance word 27 is derived from `detail / coarse` and
  inverted, one ulp off for coarse 7, 13, 14 and 15; write `coarse / detail` directly.
- **The testbed:** the placed notice counts ops submitted, not applied, and `register_prefab`'s
  errors are dropped; a click while the ghost's worker builds the same scene builds it again on the
  frame thread (`scene_at`); `Entry::refusal` adds the 1 m margin on every axis while the air box
  adds it above only; `Modes::edit_axis_max` starts at the default until a slot is entered;
  `a_key_places_as_the_click_does` compares prefab ids only; `run/structure_tests.rs` is near its
  cap, the next test splits it.
- **Owed readings** (the plan's Budgets table): the live queue's settle after a runtime castle,
  `VmHWM` at `--frames 3000` with and without `--castle`, the first frame with `--vox chapel`
  against the plain cave, the material term of `GpuWorld::mirror_bytes` with 255 rows, `--census`
  for `Wide` bricks with the castle placed. With Plan 0084 or a readings chore.

### Plan 0044's leftovers (close review, 2026-11-16)

- Four followups: a workgroup-tiled upscale and a-trous with a decoded guide texture (a measured
  plan); one blue-noise load per pixel for `rand` (changes the noise, the owner's eye); whether
  the residency pressure rule (`RadiusRule`, `Deferrals`) becomes an engine type; a per-update ray
  budget for the audio probes.
- `a_frame_after_the_second_builds_no_bind_group` cycles six lighting variations under the
  upscalers, not the exposure modes, the full lighting tier, the store read, the shadow walk or
  the debug views; widen it from the settings surface's list.
- `castle_gate.png`, `look_gradient27.png`, `look_trilinear8.png` and `outdoor_night.png` differ
  by a few pixels from the dev box's lavapipe (within tolerance; CI's lavapipe blesses them).
  Re-bless on CI if one drifts past.

### Plan 0106's leftovers (close review, 2026-11-26)

- Two soak sites `check-test-clocks.mjs` cannot see (Ruling 6's `ages.iter().any(..)` over 240
  unwaited frames in `gpu_frame_waits.rs`, Ruling 7's build-stage race in `gpu_loading.rs`),
  accepted with their margins; the march timer's rate of delivery has no gate form. Pick up if
  either goes red in the weekly soak.
- **The `--spawn-hash` wait has never waited** (all 18 children read `0.0 ms, 0 chunks`); correct
  by construction, unobserved.
- Two `svet-world` lock tests are weakened by pace (`tests/stream.rs`: 10 000 yields stand in for
  "the other thread reached its lock"); a causal form needs a hook inside `World::apply`.
- **The frame path's GPU waits in the gate:** `a_shown_hud_and_the_queue_line_wait_on_the_gpu_nowhere`
  (`gpu_frame_waits.rs`, 300 frames, 12.3 s on lavapipe) is soak-marked, so the fly-through's
  wiring runs in no gate; a variant of about 120 frames with the queue line due once, or a CPU test
  on the call sites. With the next plan that touches the frame's read-backs.

### Plan 0102's leftovers (the close, 2026-11-25)

- **A still shadow edge moves under FSR 2's jitter:** on the level's spawn the frame with no
  upscaler reads 0.000/255 at rest; FSR 2 reads 1.419 whole-image and 4.512/255 at the lamp-shadow
  boundary at scale 1.5 (its input at the boundary moves 35.7 and 24.0/255).
  `gpu_fsr2::fsr2_at_scale_1_5_holds_its_shadow_wobble_on_a_still_camera` (soak) bars the figures
  plus 10 % as a regression bar on the picture the owner accepted; by ADR-0076 nothing but a
  `FLICKERS` material varies at rest, so this is a fault with no fix designed. Not an owner
  question until a fix has a cost; "The sun's term at small faces" (Look) reads the same mechanism.
- **The settle rig's seed stride** (`SEED_STRIDE`, `tests/support/settle/runs.rs`, `1 << 20`) was
  a multiple of the removed upscaler's 16 phases; FSR 2 at 1.5 has 18. Read whether any settle run
  compares across seeds; if one does, a stride that is a multiple of the rig's phase count.

### Plan 0089's followups (close review, 2026-11-30)

From [Plan 0089](plans/done/0089-deterministic-simulation-testing-seeded-scenarios-a-simulated-channel-a-mirror-oracle-and-gates.md)
(ADR-0073). The byte-level channel seam is owed to M9's transport plan as a second `Channel`
beside `SimNet` (ADR-0073, Alternative A); the baked-light store under the mirror schedule, as a
reading first (the bake re-bakes dependents under a budget, so equality with a fresh bake is not
the contract); the generator's inputs through the logic component (it would pull `wasmtime` into
`svet-dst`'s build); a loom or shuttle pass over the store's write lock and the eviction race; the
surface mover as a second walker in the net scenario; the soak batches' first weekly reading
(estimated 15 to 25 min CPU and about 10 min lavapipe).

### Plan 0113's followups (close review, 2026-12-01)

From [Plan 0113](plans/done/0113-overgrowth-by-shape-a-seeded-decoration-pass-over-generated-chunks.md)
(ADR-0097). **Before Plan 0114 Phase 4's rules:** a rule's raw `Neighbourhood::get` past
`cells(REACH)` panics on the coarse grid only (one cell at level 4 and up), on a stream worker
whose panic resumes on the main thread, and `order_check` runs full detail only; give
`order_check` a coarse arm over the far field's levels, or amend 0114 Phase 4 with a done-when
that runs its rules' `coarse_chunk` at every level. **The direct-halo reading:** the 2x
generation projection is unread until a source has a direct `halo` (Plan 0114 owes
`RuinsSource` one); `docs/nfr.md` section 5.

## Ideas from another voxel engine

Parked 2026-11-19: the owner pointed at another voxel engine, a C++ engine with meshed chunks, GL
deferred shading and an in-engine editor, under WTFPL, active. What we already carry was left out.
Its world, tooling and editor ideas are filed under their kinds above and in Later apps; the
render ideas stay here.

**Rejected as alternatives (2026-11-19), so nobody re-opens them from that engine:** its 2.0 moved
generation and editing to the GPU; ours stay on the CPU in `svet-world`, headless and
deterministic (ADR-0001), and a GPU source would break replay from seed plus log (ADR-0007). Its
1.6.2 stores a 16-bit HSV colour per voxel; ours stores a material id whose row carries colour,
class and an opaque payload (ADR-0065).

### A hybrid far field: raster the far LOD as meshes, march near

The hit pass reads 1.4 to 1.9 ms of a 7.8 ms GPU frame (RTX, hills, window 86c); the rest is
light, denoise and FSR 2, which raster would not remove. Where raster can win is a long view, where
the march crosses much empty space to the far LOD. **What it takes:** meshes of the far mips only
(not edited at that scale), drawn into the hit buffer's depth and normal before the march, which
then starts at the near band; an ADR, measurements on both adapters. The mesher: binary greedy
meshing (Davis Morley, "Greedy Meshing Voxels Fast", Handmade Seattle 2022; tens of microseconds a
64³ chunk; the explainer in `references/voxel-optimizations.md`); his "global lattice" is
rejected (a renderer in place of the march). **Owner, 2026-11-20: "agreed on far distance", the
hybrid is the agreed direction for the far field; 2026-11-22: the raster pass is "left open" until
Plan 0033's re-read.** Plan 0033 as approved marches the clipmap (ADR-0028) and says no raster
stand-in in that plan; its render half follows Plan 0112 on the look track and has not been re-read
against this. **Pick up:** the re-read before Plan 0033's render half starts, as an ADR either way,
together with "A beam prepass" (Performance) and "Distant trees" (Look).
**Taken 2026-12-01** by Plan 0033's amendment "the far field's direction" (brief 0, a spike of the
marched clipmap against the rasterised levels on both adapters) and ADR-0095 (proposed); this
entry leaves at that plan's close with the spike's pick.

### Inspector rows derived from struct annotations

A code generator makes a live inspector for any struct, with ranges, conditions and skip flags, so
brushes, particles and nodes need no hand-written UI. Our field table (ADR-0058) covers the render
settings. **What it takes:** a small proc-macro crate that derives overlay or inspector rows, used
by the apps (a range, a skip, an escape to a hand-written row); `crates/` gains no UI dependency.
Size M. **Pick up with** Plan 0118's inspector or the editor entry (Later apps).

### Bloom from HDR emission

**Done 2026-12-02 by [Plan 0119](plans/done/0119-bloom-from-hdr-emission-a-dual-filter-chain-after-the-upscaler-before-the-tone-pass.md)**
with ADR-0096: the `bloom_levels` render setting, 3 levels at Floor, Performance and High, 5 at
Rich, off at Portable, threshold 1, knee 0.5, strength 0.04 (the owner's picks at the plan's
window); its cost per profile is in `docs/nfr/02-frame-budget.md`, "The bloom per profile".

Emission above 1.0 gathered into a luminance target and blurred through a three-level downsample
and upsample chain. We have no bloom. **What it takes:** a pass in `svet-render` after the
upscaler, as a render setting (ADR-0055), no flicker (ADR-0076), judged in a window. Size S to M.
The Crystal Islands frames show faint bloom at most (that review's trait 10); iolite's "in action"
video rests visibly on bloom around the sun, lit windows and lanterns, and **the owner asked to
take it (2026-11-29)**. **Pick up:** a small plan after Plan 0112, paired with the castle's
self-lit stained glass; Plan 0090's counter holds it to rule 1.

### Showcase videos like the ones that inspired us (owner, 2026-12-02)

The owner, after the three MishMash videos (`docs/reviews/2026-12-02-micro-voxel-*-look.md`): "after
that we can start create videos like the ones we get an inspiration from". **When:** after the
vegetation forms (Plan 0115), the grown trees and their models (Plans 0116, 0122), bloom (Plan
0119) and the README's re-shoot land, so the videos show the look the hero will. **What it
takes:** a fly-through camera path per shot (the `--path` files, ADR-0054's reports), headless
renders at a fixed frame step encoded by `scripts/record-clip.sh` (repeatable, the same seed and
path give the same video) for the flights, and `scripts/record-screen.sh` only for shots that need
a hand on the controls (a dig, a walk); captions and cuts in an editor of the owner's choice. A
short devlog form (2 to 4 minutes, one subject each: the world from the air, digging, light,
creatures) like the references. With "Depth of field and motion blur, as a photo and trailer
mode" below for the trailer's polish, not as a prerequisite.

### Depth of field and motion blur, as a photo and trailer mode (owner, 2026-11-29)

From iolite's video. ADR-0076 and "stable image first" rule out blur in normal play, so these are
render settings off in every profile, on for a photo mode and camera-path renders (trailers, the
README's images). **What it takes:** a depth-of-field pass from the depth target (focus distance
and aperture as settings), a motion-blur pass from the motion vectors FSR 2 already reads. **Pick
up after** bloom, with a camera path that shows them.

### Lit world-space sprites (cards)

Instanced quads written into the hit buffer, depth-tested, lit and occluded like geometry;
billboard, tint, alpha cutoff, one sprite array. Uses: markers, decals, cheap debris, the impostors
"Hundreds or thousands of entities" names; Plan 0116's Phase 6b trials cards for far trees. **What
it takes:** sprites traced or merged into `svet-render`'s hit buffer, which touches its layout.
Size M. **Pick up when** far entities or decals are asked for.

### From Archreon's devlog (owner, 2026-12-01): what makes it pretty, and what we can take

Source: the devlog video "Building a ray-traced voxel engine from scratch" (Archreon Labs,
2026-10-14) and archreon.com/journal (eight entries, August to November 2026). It is a one-person
C#/Vulkan engine: 5 cm voxels, one byte each, sparse 8^3 bricks, hardware ray tracing with one
path-traced sample per pixel and one bounce, an SVGF-family denoiser, nothing baked. The owner:
"I wish our engine would look that pretty". **Not taken from it:** per-frame path tracing and its
denoiser (our floor card has no hardware RT, wgpu exposes no intersection shaders, and we chose
a stable image over live bounce, ADR-0043 and ADR-0046); its first far field, rings of 10 and 20 cm
voxels (it dropped them after edits went wrong at a distance; our clip levels are its current
design). Each idea below is a separate entry.

### Colour from a picture, one colour per voxel by world position (Archreon, 2026-12-01)

Archreon bakes a photo texture to one colour per voxel, read at the voxel's world position, so
neighbouring cubes join without a seam: bark, stone floors and soil read as material, not paint.
That is not the image-on-faces the owner refused on 2026-11-27 (no sub-voxel picture, no per-cube
outline, nothing to sparkle under FSR 2). It is a fourth colour layer after Plan 0112's three: a
material row names a small tileable image, and the voxel's colour is its pixel at (x, z) or by
its face axis. Its props share one palette of at most 112 colours, k-means in Oklab, about one
just-noticeable difference of error. **Pick up** after Plan 0112 closes, as a Rich-form trial on
the castle's stone and the hills' bark.

### Detail carved into geometry: stone joints, displaced rock (Archreon, 2026-12-01)

Archreon carves stone joints up to 3 voxels deep into its walls, and displaces rock and earth
surfaces by up to most of a metre from a texture; the journal finds the carved joint cheaper to
draw than one faked in the shader. For us it is generation-time work: a joint pattern as a stamp
rule in the decoration pass (ADR-0097) or in the castle's prefabs, and a displacement term in the
hills and canyon sources. **Pick up** with Plan 0114's ruins or the next castle pass; it pays
only once the decoration pass's cost is fixed (done by Plan 0121, closed 2026-12-03, ADR-0100).

### The atmosphere and the palette do most of the work (Archreon, 2026-12-01)

Most of the video's beauty is not voxel detail: aerial haze and backlight at golden hour, the sun
drawn 4x its real angular size (softer shadows with distance), haze a quarter as thick as
physical, a bold autumn palette with three shades per tree crown, five flower colours, water with
Beer-Lambert absorption (red absorbed fastest: clear rims, teal centres), and one look file per
scene (sun, haze, fill, leaf transmission, grade). **What it takes:** an owner window on the
hills with the sky, haze and grade knobs we have, plus per-crown shade variation in the tree
generator; a look file per scene is close to our render profiles (ADR-0055). **Pick up** at the
next look plan after 0112, as the first window.

### Building by hand: a belt of materials, a ghost preview, brushes, undo (Archreon, 2026-12-01)

The owner liked the video's interface: a belt of material slots on screen, dig and place with the
picked material, a ghost preview of the brush before the click, brushes (sphere, cube, cylinder,
slab; line, wall, floor, smooth, flatten), and undo per player. Our fly-through digs with one
tool and places entities from a list. **What it takes:** a fly-through feature (no gameplay in
`crates/`): a belt bound to material ids, place as a fill op, the brush as an op preview drawn by
`svet-render`, undo from the op log (ADR-0007 already records every op). It pairs with "Edit
algebra, layered brushes" in "World". Size M. **Pick up** as a testbed plan after the restart.

### Sculptures: props voxelised from meshes (Archreon, 2026-12-01)

The video's courtyard holds statues and props imported from meshes: an exterior flood fill (with a
lid under the model) or a winding-number test for closed meshes, colours snapped to the shared
Oklab palette. Ours import `.vox` only (`svet-assets`). **What it takes:** a mesh importer (glTF
or OBJ) to a prefab at a chosen detail, offline, deterministic; a dependency, so an ADR. Pairs
with the castle and ruins scenes. **Pick up** when a scene asks for props we cannot draw in `.vox`.

### Flames made of real voxels (Archreon, 2026-12-01)

The owner liked fire built of voxels: Archreon runs a 30 Hz heat-spread simulation like its water
(heat goes up and downwind, scaled by flammability and wetness; grass fire creeps about 16 cm/s),
its flames are lit voxels, and only the brightest are kept as real lights. The roadmap has fire as
a separate coarse volume; the Noita-style dynamics entry ("World") holds the cellular step. **The
scale question:** at our 10 cm a flame voxel is twice Archreon's; the finer path is entity parts at
`detail` 2 or 4 (5 or 2.5 cm, `docs/entities.md`), short-lived flame parts on the emitter, lit by
the fired-light list. **Pick up** with the cellular dynamics plan, or a fire look trial before it.

### Finer than 10 cm where it shows: grass, flowers, flames (owner, 2026-12-01)

The owner's worry: Archreon's grass blades are one 5 cm voxel wide and its flowers 1 to 2 voxels;
at our 10 cm a one-voxel blade is twice as wide and a flower is a single cube. Paths we have, none
taken: the render-side grass layer (Plan 0081, parked: sub-voxel blades drawn at the hit; its cut
edges were the fault), entity parts at `detail` 2 or 4 (finer, but capped by
`svet_render::MAX_ENTITIES` a frame), and Plan 0115's sprinkle of single-voxel flowers. A finer
world grid only for vegetation (a sub-voxel brick kind) is the big option: an ADR on storage and
the mirror. At Archreon's scale 1 km^2 costs about 28 GB on the GPU; ours is 8x fewer voxels.
**Pick up** at the tall-grass plan (Plan 0081's successor) and decide there by an owner window.
**The owner's direction (2026-12-03):** Plan 0081 is dropped (its drawn blades looked bad); the
finer grid is the option to weigh, and its cost is smaller than the full-world figure because
(1) the fine voxels can be cosmetic: no collision, edits, acoustics or navigation, so a slimmer
record and no world-side queries; (2) they exist only within a view distance near the camera, so
the memory is a ring around the player, not 1 km^2. The plan's first step is a window spike: one
meadow as 10 cm voxel blades and as 5 cm cosmetic fine voxels. Order unchanged: the plan stays
behind Plan 0124 and the look track.

### Methods worth copying: stutter, timing, determinism, wind (Archreon, 2026-12-01)

- **Stutter:** its visible-brick lists were rebuilt every 2 m of flight (over 500,000 bricks,
  125 to 200 ms); patching only the columns crossing a border, under a 1.5 ms budget a frame, cut
  the slowest 1 % of frames from 155 to 19 ms. Read against "The loading frames stutter".
- **Timing:** time the work as well as the frame (an edit read 2 ms alone and 6 ms in the engine,
  from machine load); paired, interleaved A/B builds compared by median; when the noise exceeds
  the effect, say "I don't know yet" and run more rounds. For the lanes' loaded readings.
- **Determinism:** a region's hash matches built alone, beside neighbours, in any order or thread
  count; trees seeded per world cell and stamped per region (our `order_check`'s property).
- **Wind:** leaf blocks move as rigid pieces every frame with a box refit (about 0.05 ms), with
  motion vectors for the history; trees and grass share one wind wave. For Plan 0081's successor.

## Later apps

### ADR-0007 does not name Plan 0089's two wire messages

Owed from the 2026-12-01 review (m5): Plan 0089 added `Message::Boundary` and `Message::Start`;
ADR-0007 (accepted) does not list them. **What it takes:** a short new ADR, or a dated Outcome if
they falsify something it recorded; architect work. **Pick up:** the next architect pass on
`svet-net`.

### The in-window menu's future beside the inspector

Parked 2026-12-01 (the owner, on Plan 0118's question 2: "keep but we should plan later on what
to do with it as well - if we add a separate app on top of engine - menu should be there"). Plan
0118 keeps ADR-0061's in-window menu whole and adds the inspector as a second front end. **What it
takes:** after 0118's window (Phase 6), a plan decides which pages stay in the game window and
which live only in the inspector; shrinking the menu means a superseding ADR for part of ADR-0061.
**Pick up:** after Plan 0118 closes. A reference for the look (2026-12-02): The Far Lands' panels,
a proportional font, framed boxes and a pointer over the live scene
([`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](reviews/2026-12-02-far-lands-render-distance-and-menus-look.md), menus 1 and 2); that review
recommends the look go to the inspector and the editor app, and the overlay stay a grid.
**Owner, 2026-12-02 (a):** the in-window menu stays ADR-0009's grid; the polished look (a
proportional font, framed panels, a pointer) goes into the inspector (eframe) and the later
editor app; no second overlay font and no UI library in the window.

### Designer authoring: level and logic text, a separate compiler, an editor over the text

Parked 2026-11-17 (owner: "letting non programmer build levels and game logic", "a layered
architecture and keep the text", "a future idea after everything that we have will be polished").
ADR-0072 (proposed) records the frame: five layers, text the truth at each, a compiler in `tools/`
that emits a logic component and baked level data, an optional editor over the same text, the
human and the agent workflow first class; six owner questions, question 6 answered (every new text
format is a layer-4 file: line-based, hand-parsed, diffable; new fly-through scenes stay Rust until
the stack exists). **Waits on** destruction, physics and water (the dynamics entry, M8, M10's
liquids). Pick up with a spike plan as the ADR's "What a first plan would be" describes.

### A proper editor interface, like Unity's or Godot's

Parked 2026-11-18 (owner: "we should build a proper interface, similar to the one that has unity
or godot"); **sharpened 2026-11-29 (owner: "this is really needed")** after iolite's editor (a
world inspector tree with visibility toggles, a prefab browser, palette, brush and procedural
panels, the camera speed on screen, all over the live render). The roadmap refuses a scene editor
inside the engine, so this is its own app under `apps/`, ADR-0072's layer 5: a view over the
layer-4 text files, written back in canonical layout, never a format of its own.

**What it holds:** panels (a scene tree of placements, entities, lights and the source's settings;
an inspector generated from the type, "Inspector rows derived from struct annotations"; an asset
browser with thumbnails for prefabs, `.vox`, `.rig` and materials; a palette; a console showing
every operation's edit result); the viewport (gizmos to move, turn and scale with their limits
shown; snapping to grid, surface or footprint; a preview of what an operation clears or adds; a
free camera with its speed shown; a play mode that runs the consumer's logic and returns with the
world restored); voxel tools (add, remove and paint brushes with sphere, box, cylinder and noise
shapes; symmetry; a selection volume; copy and paste as a prefab; scatter, overgrowth and erode as
procedural tools, from Plans 0116 and 0113; the source previews as a panel); undo by rewinding the
op log (ADR-0007), saving as ADR-0072's level text plus prefabs as `.vox`. **Headless first:**
every tool a function from operations to results, tested without a window.

**Open:** the UI toolkit (egui over the wgpu device, or another; ADR-0009's reasons against a UI
library were the testbed's), and whether it waits for ADR-0072's text formats (recommended: the
level file first). **Owner question for the next roadmap review:** does it move ahead of
ADR-0072's spike, as a placement and voxel-tool editor over today's formats? Plan 0118's inspector
is the first step either way.

### The placing interface, from best practices (part of the editor epic)

Parked 2026-11-19 (Plan 0083's window 83d; the owner: "for right interface of placing we should
create a separate backlog entry and look for best practices"). The fly-through's placement mode
grew one request at a time (a belt, a frame ghost, a coarse ghost, the snap, the free mode, a scale
whose limits show only on stdout). **What it takes:** a survey of how editors and building games
place large objects (Unity, Godot, Unreal, Minecraft's structure blocks, Teardown, Valheim,
Satisfactory, MagicaVoxel): snapping, free placement, rotate and scale gizmos with limits shown, a
preview of what will be cleared, undo, keyboard, mouse and pad parity. **Pick up with** the editor
above.

### Web demo as a separate app

Decided 2026-10-16: a WebGPU and wasm demo for blog interactivity is its own app under `apps/`; the
native paths never change or lose performance for it; any crate support is target-gated. Not
before the engine has steady lighting, coloured materials, a sky and interesting architecture.

### The project site: a page first, the WebGPU demo after (owner, 2026-12-03)

The four conditions above read as met on 2026-12-03 (baked light, coloured materials, the sky,
the castle and ruins scenes). Proposed order: a static project page (the README's images, the
showcase videos, docs, the tester downloads), then the WebGPU demo above as its own plan, which
starts with an architect interview (the bake thread and threads under wasm, streaming and file
access in a browser). **Pick-up condition:** the owner has a domain name and the hosting set up;
until then nothing is built. It runs as a lane beside the queue, not during a plan that runs alone.

### A second consumer in mind: a user-built, multiplayer game platform

Parked 2026-11-17 (a Roblox-style game). Already fits: logged deterministic ops, sandboxed logic
components, `svet-net`'s server tick and logs, entities and prefabs, ADR-0072's stack. Missing in
the engine: rigid bodies (an ADR against ADR-0008), the network at scale (QUIC, interest
management, dozens of players), platforms beyond Linux and Windows. The platform itself (accounts,
publishing, moderation) is a consumer product, never `crates/`. Use: a second consumer to test the
physics, networking and authoring designs against; no plan of its own.

### Mobile and tablet targets: Android and iOS

Parked 2026-11-17 (owner: "a distant and theoretic idea"). `wgpu` and `winit` reach both; the cost
is a render profile for tile GPUs (the Radeon iGPU already reads 22 ms of GPU on the outdoor bench),
a WGSL limits audit against mobile `wgpu` limits, touch input and the app lifecycle, Wasmtime on
iOS without a JIT (Pulley or ahead-of-time components), aarch64 determinism vectors in CI. A new
target is an ADR (ADR-0001 names Linux and Windows) and about a milestone's work; the cheap first
step is the limits audit. Tablets before phones.
