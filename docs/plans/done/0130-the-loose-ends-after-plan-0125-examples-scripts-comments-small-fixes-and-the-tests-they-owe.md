# 0130: The loose ends after Plan 0125: examples and scripts, small fixes the close reviews left, and the tests they owe

> **Status:** done (closed 2026-12-04, v0.96.0): every phase's done-when met, clean close
> review; what it left is the backlog's "Plan 0130's leftovers". Approved (owner, 2026-12-03, backlog review Q1 (a): in its proposed slot, after
> Plans 0125 and 0128, a lane between plans). Drafted 2026-12-03 by the backlog review.
> **Created:** 2026-12-03. It gathers the small items whose pick-up condition is met and that
> no plan owns: the backlog's Next up chores (comment and manifest drift, the rustdoc
> warnings, a script test's `target/`, the old hero example, `--adapter`'s silent fallback,
> `restart for:`), "Codebase review 2026-12-02: small fixes", "Edit coalescing per chunk per
> tick: a check first", "The bake and strip examples drift", and the chore items of Plans 0071,
> 0083, 0097, 0098, 0099, 0104 (via "The sun's term at small faces"), 0105 and 0119's
> leftovers. Each item's source entry is named beside it.
> **Milestone:** none (chores). Patch version at the close.
> **Related ADRs:** none.
> **Runs:** after Plan 0125 merges (its renames touch most files below) and after Plan 0128
> (which edits several of the same test files), as a lane between plans; phases are
> independent and may land in any order. Drafted on pre-0125 code (main `77d4f7f4`); file and
> item names below follow Plan 0125's post-merge forms where it renames them (`FrameInput` for
> `Params`, `frame/params.rs` if 0125 renamed the file, American identifiers); `dev` follows a
> name 0125 left elsewhere and notes it.

## TL;DR

About thirty small items, each a few lines, grouped by where they live so a phase is one
review's worth of diff. Nothing moves on screen and no pinned hash or golden changes, except
where an item says so. The first thing seen: `cargo run --example one_frame` writes under
`target/` and the working tree stays clean.

## Context & problem

Close reviews and the 2026-12-02 codebase review left small findings, none blocking, each "a dev
chore when its area is next open". Their areas were open for weeks without anyone taking them,
and the backlog grew around them. Plan 0125 renames across every crate, so these wait until it
merges and then go together.

## Decision

One chore plan, five independent phases by area. An item that turns out larger than a few hours
is left with a note in the log and goes back to the backlog, not stretched here.

## Implementation phases

### Phase 1: examples and scripts
- **Owner skill:** dev
- **What:**
  - `one_frame` and the audio example write `one_frame.png` and `knock.wav` under `target/`,
    not the working directory (Plan 0071's leftovers).
  - `apps/flythrough/examples/hero.rs` writes under `target/` without `--out`, or is retired if
    no plan log reads its `--shot all` or `--carve` (check first; "The old hero example").
  - `scripts/shoot-images.test.mjs` makes its temporary directory under the system's temporary
    folder ("A script test needs `target/`").
  - `apps/flythrough/examples/bake.rs` and `strip.rs` take `flythrough::default_lighting()` as
    `hero.rs` and `clip.rs` do ("The bake and strip examples drift").
- **Files touched:** `crates/svet-render/examples/one_frame.rs`, `crates/svet-audio/examples/*`,
  `apps/flythrough/examples/{hero,bake,strip}.rs`, `scripts/shoot-images.test.mjs`.
- **Done when:** after `cargo run --example one_frame` and the audio example, `git status
  --porcelain` is empty; `node --test scripts/shoot-images.test.mjs` passes on a checkout with
  no `target/` (under 10 s); `gpu_one_frame`'s hash unchanged.

### Phase 2: `svet-render`
- **Owner skill:** dev
- **What:**
  - The `private_intra_doc_links` warnings of `cargo doc -p svet-render --no-deps` (64 on
    2026-11-17; recount after 0125) go to zero, and CI's doc build runs with
    `RUSTDOCFLAGS=-D warnings` so the count cannot grow.
  - `FrameInput::column_top` and `GpuWorld::column_top_max` (with the column map's `top_max`),
    left from the removed `key horizon walk`, go unless a pass reads them ("The sun's term at
    small faces").
  - The bloom chain's textures are dropped when its level count goes to 0 or FSR 2 is off, and
    `BloomBinds::passes` stops building a `Vec` of names a frame (Plan 0119's leftovers).
  - The entity instance word 27 is written as `coarse / detail` directly (one ulp off today for
    coarse 7, 13, 14 and 15; Plan 0083's leftovers).
  - `Lists::take` takes a list over the cap and counts it instead of refusing it under a
    `debug_assert!` (Plan 0099's leftovers).
  - `Fade` carries a flag for a dig's fade instead of `frames == DIG_FADE` (Plan 0098's).
  - `Frame::reset_exposure` resets `SkyAround`'s smoother too (Plan 0097's).
  - A const assert ties `entity.wgsl`'s stack of 8 to `MAX_ENTITIES` (codebase review).
- **Files touched:** `crates/svet-render/src/**` for the items above, `crates/svet-render/src/shaders/entity.wgsl`,
  `.github/workflows/ci.yml`.
- **Done when:** `RUSTDOCFLAGS=-D warnings cargo doc -p svet-render --no-deps` exits 0; a CPU
  test that the instance word for coarse 7, 13, 14 and 15 equals `coarse / detail` as `f32`
  (under 1 s); `the_floor_share_settles_at_tau` gains a clause that after `reset_exposure` the
  floor's share starts from the new place's value (in its binary, about its current time);
  every golden and `gpu_one_frame`'s hash unchanged except where the word 27 fix moves an
  entity golden, which is re-blessed on lavapipe with the before and after in the log.

> **Amended 2026-12-03 (owner):** Phase 2 also takes ADR-0105's rule to the types it did not
> name (Plan 0125's close review; backlog "Plan 0125's leftovers"). `PassTimer`'s five read
> methods (`read_ms`, `try_read_ms`, `read_all_ms`, `try_read_all_ms`,
> `try_read_all_ms_aged`, `frame/timer.rs`) drop their device; `debug::encoded_voxel_size` and
> `test_support::sync_now` drop the pair where a holder beside them carries it. Done when:
> `PassTimer` is in `surface.rs`'s `HOLDERS` and `no_method_takes_the_device_or_the_queue`
> passes; the CHANGELOG notes the signature change.

### Phase 3: `svet-world` and `svet-assets`
- **Owner skill:** dev
- **What:**
  - **Edit coalescing, a check:** two carves on one chunk, one sync, one upload, read from the
    sync's counters; if it reads two, the fix is in the dirty set ("Edit coalescing per chunk
    per tick").
  - `VoxScene::load` honours a hidden layer on every layered transform of a path, not only the
    outermost (Plan 0083's leftovers).
  - The grammar example in `materials.rs` and the comment in `rows.rs` stop naming the
    fly-through's castle and torch (Plan 0083's).
  - The determinism gate's gaps (codebase review): `iter_over_hash_type` catches `.iter()`,
    `.keys()` and `.drain()` chains over `RandomState` maps; `svet-net` joins `FLOAT_CRATES`;
    the world maps on `RandomState` (`store.rs`) move to the bake queue's `ChunkHasher`.
- **Files touched:** `crates/svet-world/{src/store.rs,tests/*}`, `crates/svet-assets/src/{scene.rs,materials.rs,rows.rs}`,
  `crates/svet-assets/tests/*`, `scripts/check-determinism.mjs` and its fixtures.
- **Done when:** `two_carves_on_one_chunk_upload_once` (CPU, under 1 s) passes;
  `hidden_layers_and_nodes_are_not_placed` gains the nested case and passes; the determinism
  script's new fixtures bite (a `.keys()` over a `RandomState` map exits 1); every
  cross-platform vector unchanged.

### Phase 4: the apps
- **Owner skill:** dev
- **What:**
  - `--adapter NAME` refuses (prints the adapters and exits non-zero) when nothing matches,
    matches case-insensitively, and accepts the short names `SVET_TEST_ADAPTER` takes.
  - The profile row's `restart for:` lists only `Rebuild`-class fields the fly-through does not
    set itself (`build.record_chunks` and live toggles leave it).
  - Per frame (codebase review): the entities library's deep clone (`entities/placed.rs`),
    `split_frames`' unbounded growth (`run/queue.rs`), style tables rebuilt to compare
    (`run/frame.rs`).
  - Plan 0083's testbed items: the placed notice counts ops applied, `register_prefab`'s errors
    reach the notice, a click while the ghost's worker builds reuses it, `Entry::refusal`'s
    margin matches the air box's.
  - Plan 0105's text: `DigEstimate::Depth`'s doc, `--dig-estimate`'s help and its
    `docs/flythrough.md` row describe the shipped estimate; `QueueStats::held_ns`'s comment
    names `held_cells`.
  - `gpu_bloom_golden` reads the cave's exposure constants instead of literals (Plan 0119's).
- **Files touched:** `crates/svet-app/src/*` (adapter pick), `apps/flythrough/src/{run/profile.rs,run/queue.rs,run/frame.rs,entities/placed.rs,structures/*,cli/*}`,
  `apps/flythrough/tests/gpu_bloom_golden.rs`, `docs/flythrough.md`.
- **Done when:** `an_adapter_that_matches_nothing_is_refused` (CPU, under 1 s, on a fixture
  list of adapter names); `the_restart_row_names_only_rebuild_fields` (CPU, flips the lamp and
  cycles the profile, under 2 s); a 600-frame headless cave run's `split_frames` holds at most
  its window (a CPU test of the cap, under 1 s); `gpu_bloom_golden` unchanged.

### Phase 5: comments, manifests and docs
- **Owner skill:** dev
- **What:** `apps/flythrough/examples/world_budget.rs` describes today's mirror (no ADR-0011
  pages and planes, no `contour` argument); every crate's `Cargo.toml` has a real
  `description` and the non-published crates `publish = false`; `gpu_frame.rs`'s "the default"
  names whose default; stale ADR citations (0092, 0040, 0036) in code comments; the five flags
  missing from `docs/flythrough.md`; `run/mod.rs`'s `//! TODO`; `gpu_look.rs`'s reading moves
  into `mod reading`, readings named as bars renamed, `dig_depth.rs`'s two lines that never run
  removed or run (codebase review).
- **Files touched:** the files named, `crates/*/Cargo.toml`, `docs/flythrough.md`.
- **Done when:** `node scripts/check-comment-hygiene.mjs`, `check-test-tiers.mjs` and
  `check-doc-links.mjs` exit 0; `cargo deny check` clean; `flythrough --help`'s flags all appear
  in `docs/flythrough.md` (a grep in the log).

> **Amended at the close 2026-12-04 (architect, loosens nothing):** `dig_depth.rs`'s two
> asserting readings stay as they are, in `mod reading`, run by name on the RTX as the backlog
> entry "The forest dig at depth is checked by name on the RTX alone" tells a plan to: they
> do run, on demand, so the item is met by that entry rather than by a tier. Soak would put a
> 25.5-minute rig on lavapipe, dropping their asserts loosens a bar, and deleting them drops
> the by-name check. The version is a minor bump (v0.96.0), not the patch the header names:
> Phases 2 and 4 change public signatures (`PassTimer`'s reads, `Bloom::output`,
> `pick_adapter`), and SemVer 0.x breaks only at a minor.

## Budgets

None move. The bloom texture drop frees 27.6 MB at 1080p when bloom is off (Plan 0119's
reading), read once with `--census` before and after.

## Risks & open questions

- **The word 27 fix** may move an entity golden by a pixel; re-blessed on lavapipe with the
  pair in the log, or the fix waits for the next entity plan if the owner prefers.
- **`ChunkHasher` for the world's maps** changes iteration order where something iterates a
  map; the determinism vectors are the check, and any vector move stops the phase.

## What this plan does NOT do

- The gate's test times (Plan 0128), the runtime layer (Plan 0129).
- The CLI split by topic and `svet-tester`'s dependency on the whole `flythrough` lib (codebase
  review): larger than a chore; they stay in the backlog.

## Implementation log

> Written by `dev`. Readings and resume notes go to [`docs/plans/logs/0130.md`](../logs/0130.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: examples and scripts | dev | done | e67b9525 |
| 2: `svet-render` | dev | done | 32f88ccc |
| 3: `svet-world` and `svet-assets` | dev | done | 7c1cabd1 |
| 4: the apps | dev | done | d7b3612d |
| 5: comments, manifests and docs | dev | done | 4bbe40ca |

### Notes

- Name mapping (tree after Plans 0125, 0126, 0128): Phase 1's files are where the plan names
  them; no rename applied.
- Routed here from Plan 0126 (orchestrator, 2026-12-04): `scripts/test-changed.mjs` did not map
  a change under `apps/flythrough/assets` to svet-assets' tests (its round trip over
  `materials.txt`). Done in Phase 1 by a discovery, not a path map: `crossReads` reads every
  tracked `.rs` file for a `CARGO_MANIFEST_DIR` literal, `include_str!`, `include_bytes!` or
  `#[path]` that resolves to a tracked path outside the reader's package, and a change to that
  path selects the reader. Self-tests `an_asset_another_package_reads_selects_that_package` and
  `a_read_marks_a_docs_file_and_reaches_only_its_reader` in `scripts/test-changed.test.mjs`.
  It also finds README.md read by svet-app, svet-render and svet-world (their doc and example
  tests quote it) and svet-world's bench clock read by svet-net and svet-script-wasm: a README
  change now selects those packages and their dependents (nearly the workspace).
- Phase 1 files outside its `Files touched`: `scripts/test-changed.mjs` and its test (the routed
  item); `apps/flythrough/examples/strip/args.rs` (strip's flag defaults);
  `README.md`, `docs/consumer-guide.md` and `crates/svet-render/src/lib.rs` (they quote or
  describe `one_frame` and `knock`; `check-guide-examples.mjs` holds the quotes equal).
- `one_frame` and `knock` write beside the example's binary
  (`std::env::current_exe()?.with_file_name(..)`, `target/debug/examples/`), not `target/`
  itself: a cwd-relative `target/` needs a `create_dir_all` line, which put `one_frame`'s
  consumer code at 60 lines against the guide's cap of under 60.
- `hero` stays (Plan 0093 keeps `--shot all` as the light write-ups' review tool; Plan 0055's
  log reads `--out docs/images/hero.png`); its default `--out` moved from
  `docs/images/hero.png` to `target/hero/hero.png`.
- `strip`'s `--store-read` and `--weights` now default to the fly-through's (`normal`, `face`),
  where they took the library's (`face`, `normal`); `bake`'s five lightings start from
  `default_lighting()`, so its readings read the store by the normal and weigh by the face.
- Phase 2, two items found already done on the tree, not changed: `Lists::take` takes every list
  whatever its size and `ListsApplied::whole` counts the units over the cap (`5301e227`, Plan
  0111); `Fade` carries `dig: bool` and nothing compares `frames == DIG_FADE` (since Plan 0099).
- Phase 2, the rustdoc warnings were 176 (172 private-item links, 4 unresolved), not 64: each
  private link is now a plain code span; the unresolved four point at `Frame::invalidate` and
  `QueueRead::settled`, or are plain spans for the test-support-only `FrameOnce::render` and
  `RenderSettings::PROFILE_PICKS`. CI had no `cargo doc` step: one is added (Linux arm,
  `RUSTDOCFLAGS: -D warnings`).
- Phase 2, `Params::column_top` became the padding word `_pad_window` on both sides (the
  uniform's layout is unchanged); `the_column_top_max_is_the_maps_maximum` (`gpu_sun`) lost its
  `column_top_max` clause and is renamed `the_column_maps_highest_top_follows_a_stamp`; the CPU
  test `a_tile_top_is_the_largest_of_its_cells` went with `tile_top`.
- Phase 2, the bloom's pipelines are kept and only its textures dropped while it is off;
  `Bloom::output` returns an `Option`. New gate test `the_chain_off_holds_no_texture`
  (`gpu_bloom`); `off_is_byte_for_byte_off` (soak) gains a bytes-0 clause. The Budgets line's
  `--census` reading was not taken: `--census` prints the brick census, and a fly-through run
  holds one bloom setting; the drop is read by that test instead.
- Phase 2, the walk stack is `ENTITY_STACK` (entities/mod.rs), written into the WGSL prelude and
  used for the array and the push bound in `entity.wgsl`, with the const assert beside it.
- Phase 2, `Frame::reset_exposure` resets the smoother itself; `restart_as_new` no longer resets
  it separately. The done-when clause is in the CPU test on `SkyAround` (the frame's call is
  `SkyAround::reset`); no GPU test asserts the frame path.
- Phase 2, the amendment's signature change reached files outside `Files touched`: every caller
  of the timer's reads, `encoded_voxel_size` and `test_support::sync_now` in `apps/flythrough`
  (src `setup.rs`, `run/frame.rs`, `run/hud_feed.rs` (`read_passes` lost its device),
  `examples/bake.rs`, tests) and in `crates/svet-render/tests`; `GpuWorld`'s `device` and
  `queue` are `pub(crate)` for `test_support`; `CHANGELOG.md` under Unreleased. The two
  test-support `SyncNow` traits (`crates/svet-render/tests/support`,
  `apps/flythrough/tests/support`, 178 method calls) still take the pair; the flythrough one
  ignores it (`_device`, `_queue`). Six flythrough test files' UFCS calls
  `support::SyncNow::sync_now(..)` now call `svet_render::test_support::sync_now` directly.
- Phase 3, the edit-coalescing check read one upload: no fix. Its test reads the dirty-chunk set
  the sync drains (`take_dirty`), since `SyncStats` needs a device.
- Phase 3 files outside its `Files touched`: `crates/svet-world/src/hash.rs` (`ChunkHasher` moved
  there from `crates/svet-render/src/bake/queue/mod.rs`, which now imports it).
- Phase 4, `--adapter`: `svet_app::pick_adapter` returns `Result<usize, String>` (the words name
  the request and every adapter); `run` and `run_headless` return the error, which the
  fly-through exits 1 on. `fallback` and `lavapipe` stand for the software adapter (`fallback`
  also matches WARP's name); `rtx` and `radeon` are plain substrings. The CPU test is in
  svet-app's `shell.rs` unit tests; the flythrough copy of the pick's asserts went.
- Phase 4, `restart for:` keeps the profile's differing fields of the `Rebuild` class only, minus
  `FLYTHROUGH_REBUILD_FIELDS` (`build.record_chunks`, `build.sync_budget_time`, `output_hint`;
  `cli/settings.rs`).
- Phase 4, per frame: `split_frames` is four ring `Series` of 7200 frames each (`SPLIT_WINDOW`,
  about 230 KB once) and a whole-run count per class; the line's percentiles read the newest
  window. The viewer keeps the `Loaded` a reload replaced (`Viewer::take_replaced`), so
  `poll_viewer` clones nothing. The style and colour tables are keyed by their inputs
  (`run/tables.rs`, `TableKey`, kept in `Gfx::tables`; `set_sky_and_styles` moved there with it
  to keep `run/frame.rs` under the cap).
- Phase 4, Plan 0083's items: the notice counts the placement's own `Applied` events by the
  sequence numbers `submit` returned and names a refusal (`, 1 refused (<why>)`); a prefab
  collision refuses the placement before any op goes in (`--vox-op`'s path prints it); `scene_at`
  refuses `<name> x<scale>: building` while the body worker makes that scale; `Entry::refusal`
  checks the air box (margin each side and above) with `clear box` on and the bare box off, and
  prints the box it checked: the chapel at x2 reads `116 x 84 x 90` and the castle `1220 x 1220 x
  1010`, the pinned words in `structure_limit_tests.rs` moved with it.
- Phase 4 files outside its `Files touched`: `crates/svet-app/src/shell.rs` (named as
  `svet-app/src/*`), `crates/svet-render/src/frame/settings/sky_light.rs` and
  `bake/queue/stats.rs` (Plan 0105's doc texts), `apps/flythrough/src/{app.rs,setup.rs,viewer.rs,
  run/{mod.rs,keys.rs,edit.rs,switch.rs,tables.rs,loading/pre_roll.rs,hud_live_tests.rs,
  structure_limit_tests.rs},structures/{library.rs,words.rs}}`, `scripts/test-clocks-allow.txt`
  (one row: the ghost-worker test polls the worker's channel), `CHANGELOG.md` (`pick_adapter`).
- Phase 5, the misnamed readings renamed `reads_...` are the review's three files' claim-named
  ones (seven in `gpu_sun/reading.rs`, three in `gpu_outdoor.rs`); `gpu_frame.rs`'s pipeline cache
  test asserts its bar and keeps its name. `docs/backlog.md` still cites
  `a_thin_far_wall_does_not_leak` by its old name.
- Phase 5, ADR-0036's stillness citations re-cite ADR-0046 (the bake that superseded ADR-0043's
  table), where the review proposed 0043.
- Phase 5, `world_budget.rs`: its `--surface` census and attribute budget line stay, named as
  arithmetic over ADR-0011's removed layout; only doc comments and three printed labels changed.
- Phase 5, not done: `dig_depth.rs`'s two asserting readings are unchanged. Soak puts them on
  lavapipe (the backlog reads the rig's start at 25.5 minutes there), dropping their asserts
  loosens a bar, and removing them drops the RTX by-name check the backlog entry "The forest
  dig at depth is checked by name on the RTX alone" relies on. A pick for the close review.

### Close triggers

- Tip `4bbe40ca` (main `061c3152` unmoved; no merge). Every reading in `docs/plans/logs/0130.md`,
  "Tip check"; dev box GA503QS, lavapipe, exclusive perf lock.
- `cargo nextest run --workspace --profile quick`: 1475 passed, 51 skipped, 110.2 s.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `cargo
  deny check`, `RUSTDOCFLAGS=-D warnings cargo doc -p svet-render -p svet-app --no-deps`: exit 0.
- Doctests of the six touched crates: 11 passed, 2 ignored. Check scripts: each exit 0; script
  self-tests 73 of 73.
- gpu, the 21 named binaries the phases reach (`--since main` selects the whole tier): 141
  passed, 159 skipped, 448.9 s, load 1.63 to 2.87. Sole tests in reach: 5 of 5, 40.8 s.
- Budgets: none move; the bloom drop's `--census` reading was not taken (Phase 2 note).
- Open for the review: `dig_depth.rs`'s two asserting readings (Phase 5 note).

## Followups
