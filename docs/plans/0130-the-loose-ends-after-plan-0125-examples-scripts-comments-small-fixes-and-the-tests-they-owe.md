# 0130: The loose ends after Plan 0125: examples and scripts, small fixes the close reviews left, and the tests they owe

> **Status:** approved (owner, 2026-12-03, backlog review Q1 (a): in its proposed slot, after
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

> Written by `dev`. Readings and resume notes go to `docs/plans/logs/0130.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: examples and scripts | dev | not started | |
| 2: `svet-render` | dev | not started | |
| 3: `svet-world` and `svet-assets` | dev | not started | |
| 4: the apps | dev | not started | |
| 5: comments, manifests and docs | dev | not started | |

### Notes

### Close triggers

## Followups
