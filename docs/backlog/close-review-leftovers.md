# Backlog: Close-review leftovers, by plan

Non-blocking close-review items from [`../backlog.md`](../backlog.md), grouped by closed plan. Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

Small items a close review found, none blocking, each a reading or a fix when its area is next
open. An item leaves when it is done or a plan takes it; the chore and test items of 2026-12-03
went to Plans 0128 and 0130.

## Plan 0142's leftovers (close review, 2026-12-15)

From [Plan 0142](../plans/done/0142-band-reads-surface-cells-the-window-removals.md) (readings in
`docs/plans/logs/0142.md`).

- **The far copies' placement against their full detail is no longer claimed.** Done-when 9
  rewrote `far_field_source.rs`'s `far_copies_hold` to compare the coarse path with the same
  plants' copies rebuilt from each prefab: both go through `PlantedSource`'s placement, so a
  wrong turn or anchor of a copy would pass. The old claim (each plant cell of the world's
  downsample has one of the coarse path within a cell) still holds under the half rule.
  **What it takes:** a third path in the test, every item rebuilt under `FAR_RULE`, read
  against the downsample within a cell as before. **Pick up:** the next change to
  `svet-world`'s plant far copies or the fly-through's trees.
- **Done-when 8's "each class at most main's" was read against main at rest only.** On run1's
  pan the tip's out-of-range shares (near 0.144 to 0.145 %, band 0.494 to 0.504, far 0.278
  to 0.279) sit inside the Phase 3 binary's `nostore` controls (0.144, 0.477 to 0.569, 0.279
  to 0.281), the per-voxel band as shipped, but that binary is not main. **What it takes:**
  main's run1 pan, three runs, beside the tip's. **Pick up:** with the far-shimmer entry's
  next reading.

## Plan 0136's leftovers (close review, 2026-12-13)

From [Plan 0136](../plans/done/0136-full-resolution-lighting-and-the-filter-cut.md) (readings in
`docs/plans/logs/0136.md`).

- **Floor's denoise line is missed outdoors on the RTX**: 3.31 to 3.43 ms against 2.0 in the
  forest, the hills and the ruins at rest, 3.0 to 3.2 ms of it the temporal pass over
  960 x 540; the cave under the lamp reads 2.02 (the a-trous 1.80). Disclosed, not tuned
  (the plan's Phase 5, done-when 4). The lighting line beside it has room: 0.2 to 1.8 ms of
  4.0. **What it takes:** the owner's word on one of two: the two lines are re-cut (lighting
  and denoise hold 6.0 ms between them and the pair reads 3.6 to 5.2), or a perf pass on `temporal.wgsl`
  (a `profile-top.mjs` reading of what its 3 ms is at a stored pixel, which needs no
  reprojection of a traced mean). **Pick up:** with Plan 0110 (the math hot paths), or sooner
  if the Floor frame's wall line reads over 16.6 ms at ratio 2.
- **The frame's wall line is unread at ratio 2.** "The frame, wall p50, while in view waits"
  (`docs/nfr.md` section 2) was last read at ratio 1.5 with the half tier. The tip's batch
  read the GPU scopes; 13 of its 16 cells ran under the stale 3.30 GHz CPU cap, labelled, and
  their wall figures are indicative (the owner's rule of 2026-12-13: a capped CPU never
  blocks work). **What it takes:** one quiet, uncapped run of the line's own command per
  scene. **Pick up:** at the next tip batch of a render plan; it holds nothing.
- **`dig_depth`'s reading miscounts the held pixels.** `gpu_outdoor/dig_depth.rs` counts a
  `dig_held` pixel as a moments' w in `[2, 3)`; a pixel that passes around the filter now
  carries `KIND_PASSES` (4) more, so a held pixel with no ray reads 6 and the printed "dig_held
  pixels" line undercounts (by the code; not run). A reading (`#[ignore = "reading"]`), no
  gate test. **What it takes:** the kind taken modulo 4 there, and one run of the reading.
  **Pick up:** before Plan 0131's Phase 2 reads a landing with it.
- **Words the removal left stale in source comments** (none asserted): the fly-through's module
  doc and `upscaler_picks_the_kind_and_scale`'s doc name a default scale of 1.5
  (`cli/mod.rs`, `cli/tests.rs`), as do `examples/settle.rs`, `tests/support/showcase.rs` and
  `tests/support/settle/mod.rs`; `gpu_far_field.rs` `lit_pixels` still takes a `light` grid
  and names `composite.wgsl`'s `downsample`; `LightWeights`' doc says "under both" of one
  filter; `tests/support/media.rs` and `gpu_sun.rs` name a lighting tier; `hud/notice.rs`'s
  `value_of` example is `lighting half`. `svet_render::debug::light_hit_positions` is now
  `hit_positions` under a second name. **What it takes:** a chore, comments and one accessor.
- **`light_history_far`'s question is open.** Its doc line asks whether the far rest needs
  the history with no spatial filter on its stored light; Plan 0133 left the question for
  this plan's filter and this plan read nothing for it (`far_rest`, the one reader in the
  filter, left). **What it takes:** a rig that renders the row on and off at a far face at
  rest (the stair rig `far_rest_reading` was retired with its tests on 2026-12-16; it is in
  the history at `ecf76491`), read for what the eye would see of the difference, at the
  render resolution. **Pick up:** with Plan 0137's Phase 1, which reads the far by term on this tip.
- **The arms Plan 0133 listed** are dated in "Unpicked arms, each with the date it leaves
  by" (Performance and the frame). This plan adds no arm.
- **Performance differs from Floor in its output hint alone** since Floor took ratio 2
  (`settings/tests.rs` `the_default_is_the_floor_and_the_profiles_differ_in_their_rows`).
  Since Plan 0136 it draws Floor's image exactly (0.0000 % of pixels differ on lavapipe;
  `gpu_golden`'s `performance_profile_golden` asserts that, chore-soak-green). The owner keeps
  the profile (2026-12-15); whether it stays a row is the settings split's.
  **Pick up:** the settings split.
- **`emission_lands` and `fresh_lands` keep four taps** (`hitrec.wgsl`: the pixel and its
  three neighbours toward + x and + y, what the full tier read, so FSR 2's reactive marks are
  the window's). With one grid the own texel may be enough. **What it takes:** the reactive
  mask's tests (`gpu_fsr2`) with one tap. **Pick up:** when FSR 2's marks are next open.
- **The soak tier is unread at the render resolution** beyond the 37 soak tests Phases 2 and
  5 ran by name: every test that built a default `Frame` ran the half tier before. The weekly
  soak is the net; a red test there is this plan's.
- **The owner's window, not reproduced headless:** black holes in the far land at High at
  R1's pose (both arms draw the same black before the far field holds a level), and a far
  wall lit as a hard bright rectangle through the canyon's shadow (where no layer of the sun
  term holds a computed cell the read returns lit). Both are the unfilled far's:
  [Plan 0139](../plans/done/0139-far-field-fills-fast-with-a-stable-stand-in.md) read them; the
  stills are under `~/Work/svet-live-archive/owner-stills/plan-0136/`.
- **The plan's four `filter` tests read 24 to 38 s in the close's gate** (`gpu_far_field`
  `filter::the_composite_takes_its_own_texels_light` 37.7 s, `a_stored_pixel_is_no_tap` 31.3,
  `stored_light_passes_around_the_filter` 30.7, `the_lamps_light_is_still_filtered` 24.2), under
  the 3.30 GHz cap at load 6.7, so indicative (`docs/nfr/07-startup-and-build.md`). **What it
  takes:** the four alone, quiet and uncapped; one still over 10 s is shortened, or takes the
  soak mark if another gate test holds its mechanism. **Pick up:** the next gate-time chore.
- **Lane rule 6:** one shared hold of the whole gpu tier ran 2152 s after the merge of main
  (the path map took every gpu binary where two were named). Not projected; a note for the
  orchestrator's rules, not a code item.

## Plan 0140's leftovers (close review, 2026-12-13)

From [Plan 0140](../plans/done/0140-entities-cast-sun-shadows-under-the-default-key.md) (readings
in `docs/plans/logs/0140.md`); the walk's levers not taken are under "The sun walk's levers
not taken" above.

- **An entity's sun shadow is absent for one frame after a history reset** (the first frame,
  a resize, `Frame::reset_history`). A near cube face casts the key ray there
  (`shade.wgsl`'s `key_from_store` is false), the light pass runs no entities' walk, and the
  temporal pass shows the reset mean's seed, the far estimate (`pair.wgsl`'s `key_mean`), not
  the ray's sample. Read from the code, not from a run. **What it takes:** the walk's share on
  the cast branch too (or the share multiplied into the seed), and a test that reads the
  first frame after a reset. Pick up with the next entities plan in the light pass.
- **No bar reads** the disc penumbra's width from a cast ray (shown at an entity hit alone)
  or a tree shadow's travel with the sun
  (the tests read the ray's geometry under `KeyFar::Ray` and left with it; the world's sun
  shadow is the column horizon's, read by `gpu_sun`'s `key.rs`). `lighting.key_far` is listed
  inert in the settings walk (the live queue): its one gate test of the image is
  `a_records_landing_at_the_far_is_one_fade`. The `key_cap` row left with the flag-removal
  chore (2026-12-15), so no test of it is owed.
- **This plan's arms** (`penumbra`'s `approach` and `key_history` off its default; `key_cap`
  left with the flag-removal chore) are dated in "Unpicked arms, each with the date it leaves by".
- **The budget batch was read loaded under the 3.30 GHz CPU cap** (`docs/nfr.md` section 2,
  indicative): re-read `off` and `hard` quiet and uncapped with the next light-pass batch.
- **`shoot-images.mjs --check` was not run at the close** (the GPU turn was another lane's).
  The shots that draw an entity are `walkers` and `spider-walk`, in the showcase; a key light
  there would put a shadow under the spider that the committed clips lack. Read them at the
  next check.
- **The low sun was not judged** at window 0140a; the stills at 17:15 are in the lane's
  `live/p2-stills/`.
- **Nit:** `scripts/rehearse-window.test.mjs` still uses `--key-far ray` in its fixture
  strings (any flag would do).

## Plan 0133's leftovers (close review, 2026-12-13)

From [Plan 0133](../plans/done/0133-the-removals-the-light-history-the-field-look-the-unread-gpu-work-and-the-bake-slice-as-three-numbers.md)
(readings in `docs/plans/logs/0133.md`).

- **The field look's readers are still in the tree** (the log's Phase 2, "Left for later"):
  `MaterialFlags::CRISP` with the `.rig` grammar's `crisp` and `--crisp`, the cracks view
  (`ViewMode::Cracks`, `CrackShares`), `--thin-rig`, `--seam-rig`, `--band-census`,
  `svet-runtime`'s `startup::Stage::Field`, `SyncStats::pack_us` with `Stage::Pack`, and
  `debug::MarchTimer`. Nothing reads them since the field left. **What it takes:** a chore;
  `CRISP` is public API of `svet-world` and `svet-assets`, so the changelog names it. The
  flags' cap in `scripts/budgets.json` falls with it.
- **This plan's arms** are dated in "Unpicked arms, each with the date it leaves by"
  (Performance and the frame). `lighting.history`'s `gradient` changes 706 and 941 pixels at
  the far rest under a turning lamp and none in a still frame.
- **No gate test reads the far rest's history.** The near-history tests left with the arm;
  what they asserted (`Frame::reset_history`, the edit box's kill, the reprojection, an
  exposure step killing nothing) still runs at the far rest, read only by the soak test
  `a_still_camera_keeps_its_history` (`a_far_staircase_keeps_its_history` left with
  `KeyFar::Ray`, Plan 0140). No committed
  test tells `gradient` from `edits` there: the soak test
  `the_lamp_light_that_left_the_cone_drops_in_each_history_mode` passes with both modes on
  the same frames. **What it takes:** one rig under 10 s at the far rest (a reset, an edit, a
  lamp turn), or the row's removal. Pick up with Plan 0131's Phase 2 (Plan 0136 closed without it).
- **`gpu_sun`'s shared `frame` helper lost `light_history: true`** and its call sites pass;
  they were not read one by one for whether each still reads the key ray's mean or passes on
  the far estimate alone (`the_penumbra_holds_still_on_the_long_history` among them). **Done
  2026-12-13:** Plan 0140's Phase 4 read them, a row a test (`docs/plans/logs/0140.md`, Step 3).
- **`a_dig_changes_nothing_outside_its_reach`** (`gpu_outdoor/flicker.rs`, soak) was not run
  after Phase 6; the next weekly soak reads it.
- **The hills' frames until no chunk in view waits are two-valued** on the base and the tip
  alike (353 against 1254 and 1381 on the base; `docs/nfr/02-frame-budget.md`): a rest of 26
  to 48 chunks in view waits until the queue is near empty, or does not. Unexplained; the
  timing batch ran under the 3.30 GHz cap. Pick up with the live queue's next plan, and
  re-read the pairs uncapped then.
- **Nit:** `apps/flythrough/examples/hero.rs`' module doc still says only `--look field`
  mirrors the field's band slots; both are gone.

## Plan 0138's leftovers (close review, 2026-12-12)

- **The editor's frame against the bare fly-through's is not read at a usable load**
  (`docs/nfr.md` section 2): three interleaved pairs, loaded, the third under the 3.30 GHz CPU
  cap; GPU 1.15, 1.15 and 1.00. egui's CPU scopes read +0.45 ms with the panels shown. The GPU
  p50 sums the run's own pass timers, so egui's GPU pass is in no reading, and ADR-0115's guess
  of under 0.3 ms of GPU is unmeasured. **What it takes:** a GPU timer (or a profiler scope and
  a Tracy capture) on the egui pass, then a quiet, uncapped re-read, as Plan 0138's readings log
  (Phase 6) ran the pairs. Pick up at the editor's next round.
- **`gpu_bloom_golden::bloom_floor_hall_golden` (soak) fails on main**: 1.0556 % of pixels past
  2/255 on lavapipe (llvmpipe, Mesa 26.2.5) at main 16125cb8 and on the lane alike (Plan 0138's
  readings log, Phase 6); Plan 0138's diff touches nothing it renders. Read it at the next soak
  pass: a re-bless if the hall's light moved by a plan, a fix if not.
  **Done 2026-12-15:** moved by Plan 0033's merge, then Plans 0136 and 0142; re-blessed
  (chore-soak-green, `cc771821`).
- **Nit:** `apps/editor/tests/gpu_editor.rs`' doc comment still guesses about 40 s; it read
  25.1 s on lavapipe under a shared hold.

## Plan 0120's leftovers (close review, 2026-12-09)

- **The integer-only gates miss two castle files**: `flythrough::castle`'s
  `the_castle_generator_holds_no_floating_point` lists `apps/castle/src/*.rs` by hand without
  `dressing.rs`, and `scripts/check-determinism.mjs`' generation list lacks `dressing.rs` and
  `hall.rs`. Neither names a float today. Fix: read the directory in both, a chore.
- **The hills lose their coarse path and direct halo under `--castle` and `--vox`**: the outermost
  `StampedSource<ClearedSource<_>>` answers `chunk` only (Plan 0120's Phase 1 followup).
  Pick up with the LOD shell from the coarse path ("A LOD chunk is a full generation" above) or
  Plan 0033's far copy of a stamped source, whichever comes first.
- **`castle_vector` builds every tile and the 1100 chunks of the cave's box**, not only its own
  tiles as Plan 0120's done-when 2 wrote; it holds the 10 s bar (7.7 to 8.2 s alone at the
  close, loaded). Trim it only if it crosses the bar again.
- **Nits**: `apps/castle/tests/palette.rs`' `the_stages_partition_the_castle` comment still names
  the keep and its west tower (gone since Phase 3); `apps/flythrough/src/cli/mod.rs`' usage line
  lists the castle shots without `approach` and `skyline`.

## Plan 0115's leftovers (close review, 2026-12-08)

From [Plan 0115](../plans/done/0115-vegetation-forms-clumps-vines-and-flowers-as-voxels-with-a-rich-detail-form.md)
(readings in `docs/plans/logs/0115.md`).
- **The vined chunk misses `docs/nfr.md` section 5's 2x line**: 4.4x the plain chunk at the
  mouth and 6.5x on the surface after the sites (Phase 4b, loaded), the hills' halo the most of
  it. `--vines` stays off; its flip is "The vines' default flip" under Plan 0124's leftovers.
- **The floor form's frame cost on the RTX at Floor is unread:** every delta against the bare
  hills lies inside the bare arm's spread under load 15 to 40, so the plan's "under 0.3 ms" is
  neither met nor missed; the RENOIR reads +0.1 ms for the vines at Portable, repeated. **Pick
  up:** a quiet RTX pair of `bare` against `woodsvines` (`live/cost/batch.sh` on the lane's
  tree) when a quiet window is scheduled, or with Plan 0127's cost readings.
- **`vegetation_floor.png` defends the vines more than the clumps:** from the `inside` spawn
  the clumps lie 130 to 190 voxels out, not readable at 320 x 180. A pose with a clump near the
  eye when the golden is next re-blessed.
- **The unpicked `--woods sizes` and `biomes` (Plan 0122) reached the next close in their
  area:** the backlog's "`--woods sizes` and `biomes` readings owed before either becomes a
  default" (Plan 0122's leftovers) names their question. **Kept (owner, 2026-12-08):** `sizes`
  carries the trees' variety and `biomes` the regions a later world needs; both stay settings
  until that reading makes one a default. This plan's own arm for the next close: `--vines`
  (off; its question is the wall-time bar above).

## Plan 0129's leftovers (close review, 2026-12-05)

From [Plan 0129](../plans/done/0129-an-engine-runtime-layer-out-of-the-testbed-the-streaming-radius-the-queue-step-the-start-up-stages-and-the-entity-pool.md)
(readings in `docs/plans/logs/0129.md`).
- **The quiet RTX start-up pair is owed.** The plan's before and after of the first frame ran
  loaded (three lanes): one binary spread 7.3 to 26.8 s, so section 7's line is unread for the
  move. **Pick up:** the next quiet window; the base binary is main `d2fae043`, the tip the merge.
- **`entity_pool::MirrorPool::queue` is read by nothing** (`crates/svet-runtime/src/entity_pool.rs`,
  carried over from the fly-through's type): `EntityMirror` writes through its own queue. Drop
  the field and its pin at the crate's next surface change.

## Plan 0124's leftovers (close review, 2026-12-05)

From [Plan 0124](../plans/done/0124-unbaked-faces-and-the-near-wait-a-graded-sky-answer-and-the-light-reach-streamed-first.md)
(readings and the close review in `docs/plans/logs/0124.md`).
- **Phase 6b's mechanism unread outdoors.** At G2 and FF the columns never turned final in 1 800
  frames, so no catch-up ran and none was cleared in either binary; the stills showed no harm.
  Plan 0124's question 3 (open, the code runs on (A)). **Pick up:** a pose that reaches final columns
  (after Plan 0132 or Plan 0033), or (B) at the owner's word.
- **LOD-only chunks pay the whole decoration pass** (routed to Plan 0124 on 2026-12-03, never
  placed): a `WorldSource` hook for an LOD-only load, default `chunk`, that `Vined` answers from
  its inner source; an ADR (rejected: decorated mips; cost: vines appear at promotion). Readings
  in `docs/plans/logs/0121.md`. **Pick up:** with the vines' default below, or the next
  streaming plan.
- **The vines' default flip** (`--vines`, off since 2026-12-03; Plan 0115): flip it back only
  against a wall-time bar on the switched pre-roll (`pre-roll: ... ms of steps`), read with the
  reach streamed first (now the default) and the hook above. **Pick up:** after Plan 0115's
  Phase 4b (the anchor search from sites, amended 2026-12-08), with the hook.
- **The budget raises the plan's growth needs** (check-budgets fails on 7 counts at the close;
  the counts are in the readings log, "Close-review fix pass"). The owner's call at the merge;
  `no_record_sky` and `no_record_hold` (2 flags, 2 rows, 2 fields) stayed at Plan 0133's
  close (2026-12-13): its walk read `no_record_hold` live under the defaults, and the caps were
  lowered there to the counts.

## Plan 0130's leftovers (close review, 2026-12-04)

From [Plan 0130](../plans/done/0130-the-loose-ends-after-plan-0125-examples-scripts-comments-small-fixes-and-the-tests-they-owe.md)
(readings in `docs/plans/logs/0130.md`).
- **The two test-support `SyncNow` traits still take the device and queue**
  (`crates/svet-render/tests/support`, `apps/flythrough/tests/support`; 178 calls; the
  fly-through's trait ignores them). ADR-0105's `HOLDERS` gate reads the public surface, not test
  support, so nothing fails. **Pick up:** after Plan 0132 closes (it edits the same test files),
  as one mechanical pass onto `svet_render::test_support::sync_now(gpu, world)`.
- **A README edit selects nearly the whole workspace in `test-changed.mjs`:** `crossReads` finds
  the README read by svet-world's crate doc, svet-app's and svet-render's example tests, and a
  read selects the reader and its dependents. Correct, but no current read can change a
  dependent's behaviour (a test file or a doc attribute). **Pick up:** when a docs pass's
  quick tier is felt: a read from `tests/`, `examples/` or a `#[doc]` attribute selects the
  reader alone (`package(...)`, not `rdeps(...)`), with a self-test.
- **`check-determinism.mjs`'s `hash` rule misses a field whose name the crate also declares
  with another type** (`coarse.rs`'s `cells`, collected and sorted anyway). The other
  `RandomState` maps in `svet-world` stay: the rule reads each of their iterations as
  order-free. **Pick up:** the next time the script grows a rule, resolve fields by their
  struct.
- **The prefab-collision refusal has no test** (`app.rs` and `run/keys.rs`, the placement's
  `register_prefab` calls): forcing one needs two prefabs with one 64-bit id. **Pick
  up:** a test that registers one id twice, when the placement path is next open.
- **The bloom drop's 27.6 MB at 1080p is arithmetic** over `Bloom::bytes`' sizes, held to 0
  while off by `gpu_bloom::the_chain_off_holds_no_texture`; the Budgets line's `--census`
  reading was not taken (`--census` prints the brick census). **Pick up:** if a VRAM census
  of the frame's textures is ever added.
- **`gpu_look`'s contour reading lost its byte-exact check of `look_contour.png`;**
  `contour_golden` holds the same render at the goldens' tolerance (0.1 % of pixels over
  2/255). A nit: restore an exact check only if a contour regression slips under it.
- **`Run::cycle_profile`'s doc lists the LOD radius among the fields that wait for a restart;**
  `lod.r_full` is a `Live` field the cycle does not set, carried by `build.residency`, which
  the row names. A nit for the next edit of `run/profile.rs`.
- **`bake`'s and `strip`'s readings from before v0.96.0 read the library's lighting** (store
  read `face`, weights `normal`); from v0.96.0 they start from `default_lighting()`. Compare
  across the change only with the flags set explicitly.

## Plan 0128's leftovers (close review, 2026-12-04)

From [Plan 0128](../plans/done/0128-the-gate-tiers-slowest-tests-read-quiet-cut-by-shared-fixtures-or-soak-marked-and-no-gpu-test-passes-by-skipping.md)
(readings in `docs/plans/logs/0128.md`; the close gate's undisturbed reading, 958.6 s, in
`docs/nfr/07-startup-and-build.md`).
- **Tests at the 10 s line alone.** `gpu_golden::primary_golden_shows_the_carve` 9.76 s and
  `gpu_bake::a_piece_reads_what_the_whole_world_reads` 9.54 s quiet; `gpu_fsr2`'s
  `locks_form_on_the_stripe_edges` 9.9, `gpu_walk`'s `a_ray_past_the_full_brick_...` 9.9 and
  `gpu_sun`'s `the_open_floor_reads_pi_...` 9.8 loaded (11.4 to 11.7 s in the close gate). One
  more test or a slower Mesa puts them over. **Pick up:** read the last three alone and quiet,
  and cut by a shared frame or a smaller rig the first time any of them grows.
- **The CPU tests over the line that Phase 3 left:** `determinism::castle_vector` and
  `biomes_vector` (23.8 and 23.6 s in the close gate), `castle::the_castle_loads_through_the_scene`
  22.0, `path::the_castle_path_flies_in_air` 18.2, `structure_tests`'
  `the_ghost_is_a_coarse_copy_in_its_frame` 16.7 and `the_built_castle_has_an_icon` 14.7,
  `planted::a_giant_survives_the_far_levels` 13.2, `the_forests_direct_halo_is_the_default`
  12.6, `tiled_far_copies_are_the_cube_ones` 10.8. They stay in the gate (the SOAK rule's
  Windows arm), 3.6 to 4.2 s alone where read. **Pick up:** the disk fixture of
  `apps/flythrough/tests/support/fixtures.rs` for the castle's build, if the quick tier times
  them out under load again.
- **`gpu_shutdown`'s 34.6 s on the RTX is unexplained.** Before Phase 4 its spawned children
  took the machine's default adapter: 1.4 s alone, 34.6 s in Phase 2's gate. On lavapipe
  (`--adapter llvmpipe`, Phase 4) the quitting test reads 5.96 s alone and 8.0 s in the close
  gate, so the gate no longer pays it, but why an RTX child slowed 25 times beside the lavapipe
  group is not read. **Pick up:** if a test or the tester launcher spawns a child on the RTX
  beside other GPU work again (a context contention on the NVIDIA driver is the guess).
- **The three `sole:` marks were not re-read quiet** after the mark
  (`fsr_follows_the_eyes_moving_exposure`, `a_benchmark_warms_up_from_the_first_world_frame`,
  `a_source_switch_shows_the_loading_frames_before_the_new_world`; Phase 2's 12.4 to 12.8 s).
  **Pick up:** with the next quiet gpu-tier reading.
- **`gpu_sun`'s `reading::reads_a_thin_far_walls_leak` compares nothing** under the default
  far source (`KeyFar::Column` casts no key ray to lift), as Phase 5 found for the staircase.
  **Done 2026-12-13:** removed with `KeyFar::Ray` (Plan 0140, Phase 4).
- **Three soak tests fail before and after the floor's change alike** (Phase 5, under
  b53fc86f): `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (1.68 % against
  0.10 %), `the_forest_after_a_turn` (the sunlit floor settles in 60 frames, the headlamp's in
  33), `gpu_wobble::the_far_moves_no_worse_than_the_before` (hold +30: 98.77 % against 97.58 %
  + 1). Triaged in [the soak failures triage](../reviews/2026-12-04-soak-failures-triage.md)
  (2026-12-04): all three passed CI's weekly soak at `11e4ee5a` and share the forest of seed 1,
  re-planted in the window (Plans 0116 and 0122). `chore-soak-forest` attributed all three to
  `6e4cfba7` and restated the turn and the wobble; the fresh hole is still red. **Pick up:**
  "The fresh hole's pose rules" in [the chore's log](../plans/logs/chore-soak-forest.md) (owner,
  2026-12-05: the architect sets the pose's rules; no looser bar).
  **Read 2026-12-15** (chore-soak-green): the rules pick no pose on today's tree, and the
  turn test passes at `TURN_EYE`; "Soak tests red on main" above carries what is left.
  - **The forest's spawn now whitens a fresh hole on lavapipe** (A's white over 8 levels
    1.68 % against 0.07 % before the re-planting, the size `DigEstimate::Surface` read). The
    test moves to a pose that frames the old conditions, so the spawn's own look is undefended
    and nobody has looked at it in a window. **Pick up:** once the rules' step 1 names the
    input that carries the white, an owner look at the spawn's dig at `--sun 10,180`.
  - **`the_forest_after_a_turn`'s pose (`TURN_EYE`) has criteria in the log but no assertion**:
    a re-planting would fail it as a bar miss again. **Pick up:** the fresh hole's
    `above_frame` pattern, when that test is next open.
- **The weekly soak of 2026-12-06 at 4efd63bb: 7 of 148 failed** (orchestrator, 2026-12-08; log
  `~/Work/svet-soak-logs/2026-12-06.log`). Taken already: the two `gpu_wobble` tests (the rest bars
  re-read, a6681417; the far against the before, above), `a_fresh_hole_holds_its_value_until_its_light_lands`
  (above, `chore-soak-forest`), `thirty_schedules_of_256_steps_mirror_as_fresh_uploads` (the LOD-mips
  fix f4af924b, unconfirmed by a soak). Not attributed: `gpu_outdoor`'s
  `a_source_switch_leaves_nothing_behind` and its `_in_60_frames` form, and
  `ceiling::the_tunnel_exposes_for_its_walls_by_day` (exposure strength 344ea5d2 suspected, not read).
  **Pick up:** the next weekly soak on a main past 317bd691; any of the three still red goes to a chore.
- **The lavapipe threads' question stays open** (three against two; the owner's): the gate's
  wall is the lavapipe group's serial sum over its two threads.

## Plan 0126's leftovers (close review, 2026-12-03)

From [Plan 0126](../plans/done/0126-the-caves-ore-at-several-brightnesses-a-few-veins-as-beacons.md)
(readings in `docs/plans/logs/0126.md`, Phase 2's quiet retake of reading 6).
- **RENOIR reads `three` slower than `one`**: on the cave's bench path at Floor, wall p50 +1.2
  to 1.9 ms and cpu p50 +1 to 2 ms in two quiet pairs, light samples written +9 to 10 % and the
  mirror sync's light placement +170 to 300 us, while no scope in the dumps' last 240 frames
  moves more than 0.13 ms; the RTX reads +0.07 ms. The kinds relabel ore only, so the same
  emitters were expected. No line breaks (RENOIR at Floor has no gate). **Pick up:** a
  `profile-top.mjs --against` diff over the whole path, not the last 240 frames, and why the
  samples written differ (the placement's order, or the run's own timing).
- **The kinds' order on screen has thin margins**: `ore_beacon_golden_orders_the_kinds` (soak)
  reads beacon/ore 1.157 and ore/dim 1.057 in display luma over 28, 15 and 47 pixels, and the
  order failed (0.977) when the store was baked within 1 chunk. Tone mapping and bloom compress
  the 12 : 1 : 0.25 radiance. **Pick up:** assert the order on the pre-tone-map radiance or on
  more pixels, the next time a cave golden moves.

## Plan 0125's leftovers (close review, 2026-12-03)

From [Plan 0125](../plans/done/0125-the-api-surface-a-consumer-root-per-crate-the-scale-from-the-mirror.md)
(readings in `docs/plans/logs/0125.md`).
- **The compile time before and after** the plan (its Budgets' reading, a reading only) was
  not taken: read `cargo build --workspace` at `03e6e53d` and at the merge when convenient.

## Plan 0122's leftovers (close review, 2026-12-02; re-close 2026-12-03)

From [Plan 0122](../plans/done/0122-tree-models-with-real-variety-size-classes-to-giants-and-a-first-region-map.md)
(readings in `docs/plans/logs/0122.md`). Its slow CPU tests are Plan 0128's.
- **`--woods sizes` and `biomes` readings owed before either becomes a default:** the far-field
  memory and the near census, the slow pan's hit pass, the RADV iGPU, the start-up (the grown
  items' build 3.4 to 4.6 s on 4 threads, loaded, against the 3 s line).
- **The vines on the switched outdoor start** (125 loading frames against 5) and **the vined
  hills' residency** (Plan 0121's leftovers): with the vines' wall-time bar in Plan 0124's leftovers.
- **The `profiler` build's bimodal outdoor start:** a Tracy capture with worker scopes when the
  loading screen is next open.

## Plan 0114's leftovers (close review, 2026-12-08)

- **The ruins' frame per profile is unread:** Floor on the RTX, the RENOIR at Portable and Rich
  on the RTX, at the `lake` shot (`docs/nfr.md` section 2); the orchestrator's tip batch.
- **The leaf-shadow styles under `--source ruins`:** the fly-through applies `outdoor_styles`
  (the hills' leaf row ids, 8 to 25) to the ruins' table, where those ids are other rows. Inert
  at the default `--leaf-shadow voxel`; `brick` or `absorb` styles the wrong rows. Fix: style
  by the scene's own foliage rows, or none, outside the hills.
- **The overgrowth's reach under a fast camera:** the Phase 7 conditional (a shorter stain and
  tufts if the fill is slow) stays open on the owner's "difficult to say"; its reading is the
  fast-flight entry's ruins run.

## Plan 0121's leftovers (close review, 2026-12-03)

- **The hills' rock-band early-out** reads rock where `OutdoorSource::material` can read a
  cavern in the band's lowest seven layers; fix with the next re-pin of `outdoor_vector`.

## Plan 0119's leftovers (close review, 2026-12-02)

- **The cost readings were all loaded:** owed quiet, release, three rounds: the chain at 3 and
  5 levels on the RTX at 1080p, and on the RENOIR at 720p (Portable stays at 0 levels).
- **The cave at the README `dig` pose does not settle on lavapipe** (443 s, "not settled after
  50000 steps"): read why before a streamed-cave golden is asked for.
- **The pull bound lives in the apps;** moving it into `AutoExposure::eye()` is an ADR-0081
  amendment.

## Plan 0071's leftovers (close review, 2026-12-03)

`gpu_one_frame`'s hash is pinned on this machine's lavapipe (Mesa 26.2.5); CI runs 26.2.6. If
the first CI run after Plan 0125's merge reads another hash, re-pin it from CI or compare by the
goldens' tolerance. The other items are Plans 0125, 0128 and 0130's.

## Plan 0112's leftovers (close review, 2026-12-01)

From [Plan 0112](../plans/done/0112-the-rich-profile-and-the-voxels-colour-in-layers.md). Every
reading was taken loaded (1-minute load 1.8 to 39; the figures are in
`docs/nfr/02-frame-budget.md`, "The Rich profile and the voxels' colour per profile"). Owed in a
quiet slot, RTX, release, headless: Phase 1's re-read of the Rich profile against Floor (the
hills, the forest and the castle gate, three rounds; the castle's loaded Rich runs read over
Floor's range), and a quiet timing of `a_zero_row_leaves_the_composite_unchanged` (marked
`sole`, 13 to 95 s loaded; it leaves the sole mark if it reads under the 10 s line). Portable's
`composite` delta on the RENOIR (+0.075 to +0.195 ms against a guess of under 0.05) is accepted
as a reading. The grain stays an off setting in every profile (ADR-0090's Outcome).
## Plan 0091's leftovers (close review, 2026-12-01)

Its Phase 13 readings were all taken loaded (1-minute load 6.8 to 31.4; the figures are in
`docs/nfr/02-frame-budget.md`, "The frame profiler's overhead"). Owed in a quiet slot, RTX,
release, headless, three rounds: the `profiler` build's frame CPU p50 against the feature-off
build on the level and the `--glide 300` cave (the cave's 4522 scopes a frame are fifteen times
the line's premise); the `profiler` and `profiler-tracy` builds' added compile time; and the cave
dump's write time (7.5 s for 240 frames against 7.5 ms on the level: profile `Dump::write`'s
fold, engine view and aggregate before an agent or the window's `profiler dump` entry leans on
it). Plan 0117 cut the queue step to 0.76 to 1.01 ms a frame in the cave glide; the 1.0 ms line
stands (`docs/nfr.md` section 2).

## Plan 0117's leftovers (close review, 2026-12-02)

From [Plan 0117](../plans/done/0117-the-streamed-caves-main-thread-measured-then-cut-the-belts-copies-alloc-light-place-update-and-the-queues-forget.md)
(readings in `docs/plans/logs/0117.md`). **Waiting for the 12 s pre-roll to come back** (a boot
or a fix; every run since 2026-12-02 reads 50 s): Phase 4b's pairs (under Plan 0096's), Phase
8a's `--sync-ms 5` against 6 (the owner's budget question), the cave's frame against 16.6 and
33.3 ms, the census spike (21.25 ms; a render-thread `wait` over 0 reopens it). Also: the
outdoor's main-thread mean, one boot, both binaries quiet; in view landed in the forest (Phase
7a's cut should show there).

## Plan 0111's leftovers (close review, 2026-11-28)

- **Phase 6g** (the render thread never waits on the workers' queue lock) **and 6h's cut half**
  were not run: pick up on a loaded tester run whose `slow frame:` lines are `update`-led or
  copy-led with 20 or more writes.
- **`alloc` p99 over its 3.0 ms line** reads the sync budget while it binds (Plan 0117's
  ruling); open: a reading where the budget does not bind. The hitch line is read at 720p only.

## Plan 0109's leftovers (close review, 2026-11-27)

- **A dropped mark un-passes a chunk** (`QueueRead::passed`); unseen; with the next plan that
  moves the coarse pass's end.
- **Two branches of the rule have no CPU test** (`quiet_until`'s reset, `BlockedMarks::untracked`).
- **`RUN_BOUND` (440 s)** is sized on gate children alone; resize at the next change to
  `gpu_shutdown`.
- `bake/held.rs` and `shaders/temporal.wgsl` stand at 1197 of 1200 lines: the next change splits.

## Plan 0108's leftovers (close review, 2026-11-27)

- `--source cave` under `near` in a window is unseen (one launch at the owner's next sitting).
- No gate test starts the fly-through under `near` (one headless start beside `gpu_loading`'s).
- The in-view wait after the first frame was read once an arm, loaded: three starts quiet.

## Plan 0107's leftovers (close review, 2026-11-27)

- No test asserts the first selection's sizes against the upload's (`GpuWorld::select`).
- `mirror pack` shows on a bounded scene with no streamer: hide it or say so.
- The held images reach the 64 MiB cap in the cave bench (1.9 to 3.3 % refused); the cap was
  never re-read (with "A long pre-roll fills the workers' image cap").

## Plan 0105's leftovers (close review, 2026-11-27)

- **The edit's wait against its line, quiet:** Plan 0099 Phase 6d's `--dig-at` pairs on the RTX
  at load under 2, into `docs/nfr/04-edits.md`; before the next tester archive.
- **The shader's read of the dig's mark has no gate test** (soak tests only).
- A whole dig's look (a darker ring for two frames, 1.37 % of the hole black before the
  landing): if the owner names a dark blink.

## Plan 0101's and 0099's leftovers: the record by rule, the bake thread (2026-11-26)

- **A ruled record's border under a moving camera** is unread; the `faceless` set has the
  border's dependence too.
- **The in-view landing follows the pre-roll's length** by about 20 s: a rig that pins the
  pre-roll to a step count before the next plan moves the drain rows.
- **A lockstep opening that only rules sets `quiet_until`**: a test with only buried chunks.
- **Gate-sized forms** of `gpu_bake_rule`'s rigs and of the two soak tests that prove the bake
  thread end to end; no test covers `CycleLine::line`, `FrameMessage::coalesce` or
  `--bake-slots`.
- **The bake thread's inbox** is bounded by its pace, not the residency; not read.

## Plan 0100's leftovers (close review, 2026-11-25)

- **A gate test for the bake's key ray at its cap.** The claim (a closed cave's floor bakes key 0
  on 64 of 64 faces, 255 with no roof) is `gpu_bake_rule`'s soak test
  `a_key_ray_that_ends_in_air_under_a_roof_is_not_lit` (18.6 to 19.7 s on lavapipe); the gate's
  sibling passes with or without the clause. Owed: the same claim on a rig small enough for the
  gate (one settle, a cave a few chunks wide, air taller than a light radius of 1), under 10 s.

## Plan 0098's, 0097's and 0094's leftovers (2026-11-20 to 2026-11-24)

- Sequence B's "settled after" claim is thin; no gate test renders a held record (a rig under
  10 s). The other items here left with Plan 0133 (2026-12-13): `dig_hold` and its `rays` arm,
  the exposure's floor term and lift, and `a_rare_hit_is_clamped`.

## Plan 0096's leftovers (close review, 2026-11-23)

- **The glide's `light place` where a buffer evicts** (2.16 / 6.19 ms p50 / p99): Phase 4b's
  victim scan ships unread; three pairs in a run that evicts, against Plan 0117's bars, or
  revert the scan.
- **The listing census reads no bands:** give it the view's `Bands`, with a CPU test.
- **Portable's 720p is stretched** to the window's shape (about 3 % wide): the hint's pixel count
  at the window's aspect, and the fixed output as a readable row of the profile.

## Plan 0083's leftovers (close review, 2026-11-19)

**Pending placements (`svet-world`):** the poll thread blits every placement an inserted chunk
lists under the store's write lock (`stream/mod.rs`, `commit_residency`), up to a 64^3 blit a
placement while every reader waits: blit into the held chunk first, then apply what arrived
since under the lock. A placement outside a finite `World::extent` lives for the session: drop
it at stamp time and report the bytes. **Pick up:** the next plan on stamping or the streamer's
poll. The testbed and asset items were done by Plan 0130 (v0.96.0).

## Plan 0044's and 0106's leftovers (2026-11-16, 2026-11-26)

- `a_frame_after_the_second_builds_no_bind_group` cycles lighting variations only; widen it from
  the settings surface's list.
- Four goldens differ by a few pixels from the dev box's lavapipe (within tolerance): re-bless on
  CI if one drifts.
- Two soak sites `check-test-clocks.mjs` cannot see; the `--spawn-hash` wait has never waited;
  two `svet-world` lock tests stand on 10 000 yields (a hook inside `World::apply`);
  `gpu_frame_waits`' 300-frame test is soak-marked, so the frame's read-backs run in no gate.

## Plan 0102's leftovers (the close, 2026-11-25)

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
## Plan 0089's followups (close review, 2026-11-30)

From [Plan 0089](../plans/done/0089-deterministic-simulation-testing-seeded-scenarios-a-simulated-channel-a-mirror-oracle-and-gates.md)
(ADR-0073). The byte-level channel seam is owed to M9's transport plan as a second `Channel`
beside `SimNet` (ADR-0073, Alternative A); the baked-light store under the mirror schedule, as a
reading first (the bake re-bakes dependents under a budget, so equality with a fresh bake is not
the contract); the generator's inputs through the logic component (it would pull `wasmtime` into
`svet-dst`'s build); a loom or shuttle pass over the store's write lock and the eviction race; the
surface mover as a second walker in the net scenario; the soak batches' first weekly reading
(estimated 15 to 25 min CPU and about 10 min lavapipe).

## Plan 0113's followups (close review, 2026-12-01)

The coarse arm of `order_check` landed with Plan 0114's Phase 4. Left: **the direct-halo
reading**, the 2x generation projection at `H = 8`: `RuinsSource` has a direct `halo` since
Plan 0114 but reads only at its rules' margin of 23; `docs/nfr.md` section 5.
