# 0168: Dead rigs, walker and doc-gate cleanup

> **Status:** done, 2026-12-19 (PASS)
> **Created:** 2026-12-19
> **Milestone:** M1 to M10 codebase and harness hygiene in `docs/roadmap.md`
> **Related ADRs:** ADR-0001, ADR-0054, ADR-0105, ADR-0109
> **Runs:** Idle CPU lane anytime (Phases 1–4 require zero owner windows and minimal GPU lock)

## TL;DR

Execute the two zero-knob codebase, test-rig, gate and documentation cleanup batches identified in the `2026-12-19` backlog sweep: delete remaining field-look dead readers (`MaterialFlags::CRISP`, `ViewMode::Cracks`, `--thin-rig`, `--seam-rig`, `--band-census`, `Stage::Field`, `SyncStats::pack_us`), delete the procedural built-in walker fallback, prune uncited `#[ignore = "reading"]` tests and unused reading-rig flags while replacing per-batch `bake list <n>` thread spawns with a standing pool, and harden `check-determinism.mjs` (`apps/castle/src/*` glob + `mul_add` ban), `quick` logic-component verification, `docs/flythrough.md` (`--help` deduplication) and a `docs/nfr.md` word-cap gate.

## Context & decision

Over `1,500+` lines of dead code, `176` `#[ignore = "reading"]` blocks, `62` legacy `builtin` walker call sites, `761` short-lived `bake list <n>` thread spawns per capture, and `26,900` words across `docs/flythrough.md` (`17,699`) and `docs/nfr.md` (`9,228`) accumulated across closed plans `0079`–`0144`. Grouping them into four focused, mechanical commits removes dead API and flags (lowering `scripts/budgets.json` caps), eliminates OS thread-spawn churn in `BakeQueue`, closes two gate blind spots, and cuts documentation bloat permanently via automated word-cap enforcement.

- **Rejected:** keeping `MaterialFlags::CRISP` or `library::builtin` walker "just in case" (`Plan 0133` removed the field surface and `scripts/package-tester.sh` ships `assets/entities/`).
- **Rejected:** trimming `docs/nfr.md` once without adding a word-cap check (the `2026-12-01` manual cut regrew `21 %` in three days before `check-index-rows.mjs` capped `plans/README.md`).

## Implementation phases

### Phase 1: Remove field-look dead readers, unify `SyncNow` and clean stale comments
- **Owner skill:** dev
- **What:** Remove `MaterialFlags::CRISP` (and `.rig` `crisp` / `--crisp`), `ViewMode::Cracks` (`CrackShares`), `--thin-rig`, `--seam-rig`, `--band-census`, `svet_runtime::startup::Stage::Field`, and `SyncStats::pack_us` (`Stage::Pack`), unify test-support `SyncNow` onto `sync_now(gpu, world)`, and fix stale `0136`/`0133`/`0120` comments.
- **Files touched:** `crates/svet-world/src/material.rs`, `crates/svet-assets/src/`, `crates/svet-render/src/`, `crates/svet-runtime/src/startup.rs`, `crates/svet-render/tests/support/mod.rs`, `apps/flythrough/src/`, `apps/castle/tests/palette.rs`, `scripts/budgets.json`
- **Done when:** Zero hits for `CRISP`, `ViewMode::Cracks`, `thin_rig`, `seam_rig`, `band_census`, `Stage::Field` or `pack_us` remain in `crates/` or `apps/`; `scripts/budgets.json` flag cap is lowered by the removed flags (`>= 4`); and `scripts/lane.sh phase` passes (`< 60 s`).

### Phase 2: Remove built-in procedural walker and scripted `f32` circle
- **Owner skill:** dev
- **What:** Delete `apps/flythrough/src/entities/walker.rs`, `Walkers::walk_pose`, `Pick::Builtin`, `Source::Builtin` and `with_walker`, migrating tests onto `assets/entities/walker/walker.rig` and returning a clear diagnostic message if `--entities` runs with a missing library directory.
- **Files touched:** `apps/flythrough/src/entities/`, `apps/flythrough/src/cli/`, `apps/flythrough/src/test_support/`, `apps/flythrough/tests/`
- **Done when:** Zero references to `with_walker`, `Pick::Builtin`, `Source::Builtin` or `walk_pose` remain across `apps/` and `crates/`, missing-library runs report a clean non-panicking notice, and `flythrough` CPU + `gpu_entities` tests pass (`< 8 s` on lavapipe).

### Phase 3: Standing `bake list` worker pool and uncited reading-test / rig-flag pruning
- **Owner skill:** dev
- **What:** Replace per-batch `std::thread::scope` `bake list <n>` OS thread spawns in `crates/svet-render/src/bake/queue/` (`list.rs`, `open.rs`, `digs.rs`) with a standing reusable worker pool, and delete `#[ignore = "reading"]` tests (`gpu_outdoor/dig_depth.rs`, `far-read` unit remnants, etc.) and testbed rig flags cited by no open plan.
- **Files touched:** `crates/svet-render/src/bake/queue/`, `crates/svet-render/tests/`, `apps/flythrough/src/cli/`, `apps/flythrough/tests/`, `scripts/budgets.json`, `docs/plans/logs/0168.md`
- **Done when:** Running a 240-frame streamed cave/outdoor bake session spawns `<= N` standing `bake list` threads once at queue init instead of hundreds per run (`gpu_bake` test, `< 5 s`); every deleted `#[ignore = "reading"]` test and rig flag is listed in `docs/plans/logs/0168.md` with `scripts/budgets.json` lowered to match; and `check-test-tiers.mjs` exits 0.

### Phase 4: Determinism & Wasm gates, `flythrough.md` `--help` trim and `nfr.md` word-cap gate
- **Owner skill:** dev
- **What:** Glob all `apps/castle/src/*.rs` and ban `mul_add` / signed-zero-ambiguous float `min`/`max` in `scripts/check-determinism.mjs`, build/verify `flythrough-logic` (`component`) in `test-changed.mjs` when `apps/flythrough/logic` changes, trim `docs/flythrough.md` to keys/modes/examples pointing flags at `--help`, and enforce a `<= 5,500`-word cap on `docs/nfr.md`.
- **Files touched:** `scripts/check-determinism.mjs`, `scripts/check-determinism.test.mjs`, `scripts/test-changed.mjs`, `scripts/test-changed.test.mjs`, `scripts/check-index-rows.mjs` (or `check-nfr-words.mjs` wired into `ci-cheap.mjs` and `ci.yml`), `apps/castle/tests/`, `docs/flythrough.md`, `docs/nfr.md`, `docs/nfr/`
- **Done when:** `node --test scripts/check-determinism.test.mjs scripts/test-changed.test.mjs` passes (`< 3 s`), catching `mul_add` and new files in `apps/castle/src/`; touching `apps/flythrough/logic` triggers Wasm export verification; `docs/flythrough.md` drops below `4,500` words (from `17,699`) with `flythrough --help` holding full flag docs; `docs/nfr.md` drops below `5,500` words (moving historical close narratives into `docs/nfr/0N-*.md`) enforced by `ci-cheap.mjs`; and `ci-cheap.mjs` exits 0.

## Data shapes

No new public types; `MaterialFlags::CRISP` (`svet-world`), `Stage::Field` (`svet-runtime`) and `SyncStats::pack_us` (`svet-render`) leave.

## Budgets

- **`docs/nfr.md` §2 Live queue step (`<= 1.0 ms` CPU):** Standing `bake list` worker threads eliminate `700+` `pthread_create`/join syscalls per streamed run (before/after `light queue: step` logged in `docs/plans/logs/0168.md`).
- **Code & docs footprint:** Removes `>= 1,500` lines of dead Rust/tests and `>= 16,000` words of duplicate Markdown (`scripts/loc.mjs` logged at close).

## Risks & open questions

- **Breaking `MaterialFlags::CRISP` consumers:** `CRISP` has had zero shader or engine readers since Plan 0133 (`2026-12-13`); record its removal in `Close triggers` (`Public API changed`) for the next release tag's 150-word migration note.

## What this plan does NOT do

- Does not split `RenderSettings` debug levers or expire the `2026-12-22` rendering arms (that is Plan 0158).

## What this removes

- Removes `MaterialFlags::CRISP`, `ViewMode::Cracks`, `--thin-rig`, `--seam-rig`, `--band-census`, `Stage::Field`, `SyncStats::pack_us`, `apps/flythrough/src/entities/walker.rs` (`Pick::Builtin`, `walk_pose`), uncited `#[ignore = "reading"]` tests and rig flags, per-batch `bake list` thread spawns, duplicate flag prose in `docs/flythrough.md`, and inline close-history bloat in `docs/nfr.md`.

**Knob growth:** `-5` or more flags (`scripts/budgets.json` lowered at close), `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Remove field-look dead readers, unify `SyncNow` and clean stale comments | dev | done |
| 2: Remove built-in procedural walker and scripted `f32` circle | dev | done |
| 3: Standing `bake list` worker pool and uncited reading-test / rig-flag pruning | dev | done |
| 4: Determinism & Wasm gates, `flythrough.md` `--help` trim and `nfr.md` word-cap gate | dev | done |

### Notes

- Phase 1: Removing `SyncNow` and `MaterialFlags::CRISP`/`ViewMode::Cracks`/`SyncStats::pack_us` also touched test and example call sites inside `crates/svet-render/tests/`, `crates/svet-world/tests/`, `crates/svet-assets/tests/`, `apps/flythrough/tests/`, `apps/flythrough/examples/`, and `apps/flythrough/assets/materials.txt` (all within crates/apps named by Phase 1); `apps/castle/tests/palette.rs` lives at `apps/castle/tests/cpu/palette.rs`.
- Phase 2: Moved `walker` and `walker eye` material rows into `apps/flythrough/assets/materials.txt` (removing `with_walker`; entity rig rows now append via `setup::world_table`), updated `crates/svet-assets/tests/cpu/materials.rs`, and re-blessed `walker_albedo.png`, `walker_shadow.png`, and `walker_sun_shadow.png` on lavapipe for the 6-part `assets/entities/walker/walker.rig`.
- Phase 3: Kept `apps/flythrough/src/run/far_read.rs` (`--far-read`) because open Plan 0153 cites it; pruned 150 uncited reading tests (keeping the 5 open-plan-cited readings: `the_underground_eye`, `the_underground_eye_streamed`, `the_dig_flash`, `wobble`, `terraces`) plus dead `flythrough::census::brick_counts`, and removed 11 unused testbed rig flags (`scripts/budgets.json` `flythrough flags` `183/184 -> 172/173`).
- Phase 4: Replaced two float `.max()` calls in `apps/terrain/src/relief.rs` flagged by the new `FLOAT_MINMAX` determinism ban; updated `apps/flythrough/tests/cpu/castle.rs::the_castle_generator_holds_no_floating_point` (moved from `apps/castle/tests/`) to walk `apps/castle/src/` dynamically; wired `scripts/check-nfr-words.mjs` (`<= 5,500` words) into `.github/workflows/ci.yml` and `scripts/ci-cheap.mjs`.

### Close triggers

- **Public API changed:** `svet_world::MaterialFlags::CRISP`, `svet_runtime::startup::Stage::Field`, `svet_render::ViewMode::Cracks`, `svet_render::SyncStats::pack_us` removed
- **Budget readings:** `scripts/loc.mjs` (`-1,435` Rust code, `-16,273` Rust test, `-17` WGSL, `-19,501` words across `docs/flythrough.md` and `docs/nfr.md`), `scripts/check-budgets.mjs` (`flythrough flags 172/173`, `-15`), and `light queue: step` / `list faces` before/after RTX CPU readings in `docs/plans/logs/0168.md`
- **Tip check:** exit 0 at `60e97cf9` (`lane.sh phase --since main`, `svet-editor` default + `--no-default-features`, workspace `clippy -D warnings`, `fmt`, `deny`, `ci-cheap.mjs` `22/22`); authoritative `--profile gate` and `--sole` left for fresh close reviewer
- **Outstanding `human` phases:** none

## Followups
