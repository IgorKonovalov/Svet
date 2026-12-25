# 0189: Dead rigs, examples, profiler interning and gate scripts

> **Status:** done 2026-12-25 (-9.6k LOC dead rigs/examples cut, F9 & gpu_far_field fixed, puffin interned, ci-cheap 2.2 s)
> **Created:** 2026-12-25
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0054, ADR-0077, ADR-0126
> **Runs:** parallel with Plans 0190 and 0191 (touches `apps/`, `crates/svet-runtime/`, `scripts/`, `.github/workflows/ci.yml` only; never touches `crates/svet-render/` or headless `crates/svet-*`)

## TL;DR

Cut `~10,500` lines of expired reading rigs, one-off historical examples and uncited reading tests from `apps/flythrough` (`-6` default CLI flags, gating `flight_trace.rs` and `slow_frames.rs` behind a non-default `flight-trace` feature for another `-2` default flags), fix the `F9` steps-view `~14 fps` GPU-readback stall and Plan 0161's `gpu_far_field` focus soak test, unify puffin scope interning + editor panel caching to cut `70–80 %` of `svet-editor` per-frame heap allocations, split `apps/editor/src/app.rs` off its `1,199`-line ceiling, drop `flythrough` from `svet-tester`, and fix `loc.mjs`, `test-changed.mjs` and `ci-cheap.mjs` (`14 s -> < 2.5 s`).

## Context & decision

[The 2026-12-25 weekly and lean audit](../../reviews/2026-12-25-weekly.md) found `28,715` lines of tests and examples miscounted as `flythrough` runtime code by `scripts/loc.mjs`, `~10,500` lines of zero-caller reading rigs and historical examples still compiled or linked in `apps/flythrough`, `11,327–14,022` heap allocations per `svet-editor` frame caused by un-interned `puffin::ScopeId` strings and 3x/frame `settings::panels` rebuilds, unthrottled full-frame GPU readbacks stalling `F9` to `~14 fps`, `README.md` edits triggering all 17 workspace packages in `test-changed.mjs`, and `--self-test` scanning the repo twice in `ci.yml`. Per owner answer A1 (`2026-12-25`), `flight_trace.rs` (`--flight-trace`, `--exit-after`) and `slow_frames.rs` stay behind a non-default `flight-trace` Cargo feature while all other expired rigs and the seven zero-caller examples leave. To stay 100 % file-disjoint from [Plan 0190](../0190-lossless-render-and-wgsl-speed-and-safety.md), this plan leaves `crates/svet-render` untouched (`WaterReflection::Off`'s CLI `"off"` token leaves `apps/flythrough` here; the enum variant itself can drop at merge).

## Implementation phases

### Phase 1: Gate `flight-trace`, cut expired `flythrough` rigs and fix `F9` & `gpu_far_field`
- **Owner skill:** dev
- **What:** Gate `flight_trace.rs`, `cli/flight.rs` and `slow_frames.rs` behind non-default feature `flight-trace`; delete feature `far-read` (`far_read.rs`, `far_shadow.rs`, `ci.yml` entry), `--fade-reading`, `--queue-rule-reading`, `--read-missing`, `--dump-black` (moving `black_dump_lines` to `test_support/streamed.rs`), `--lamp-toggle`, `Woods::First`, CLI `"off"` on `--water-reflection`, and `GONE_SINCE_*` tombstones; throttle `F9` readbacks and fix `gpu_far_field::the_far_field_follows_the_focus`.
- **Files touched:** `apps/flythrough/Cargo.toml`, `apps/flythrough/src/cli/`, `apps/flythrough/src/run/`, `apps/flythrough/src/trees.rs`, `apps/flythrough/src/test_support/`, `apps/flythrough/tests/gpu_far_field.rs`, `apps/flythrough/tests/gpu_outdoor_golden.rs`, `apps/flythrough/tests/cpu/planted.rs`, `scripts/budgets.json`, `scripts/rehearse-window.mjs`, `.github/workflows/ci.yml`
- **Done when:** Default `flythrough` drops `-8` CLI flags (lowering `flythrough flags` `base` and `cap` by `8` in `scripts/budgets.json`), `ViewMode::Steps` (`frame_prepare.rs:88-105`) calls `read_rgba8`/`read_rgba16f` only when `self.hud.cadence.due(hud)` is true, `flythrough::cpu` (`< 5 s`) passes, and `flythrough::gpu_far_field::the_far_field_follows_the_focus` passes (`< 45 s`, soak) by asserting held level-1 stand-ins before mirroring shifted near chunks.

### Phase 2: Delete seven dead `examples/`, `aliasing.rs`, `gpu_strip.rs` and expired `mod reading` blocks
- **Owner skill:** dev
- **What:** Delete `examples/{strip.rs, strip/args.rs, settle.rs, decor_cost.rs, hero.rs, ore_kinds.rs, regions_map.rs, castle_gen.rs}`, `src/test_support/aliasing.rs` (inlining `dots` into `examples/bake.rs`) and `tests/gpu_strip.rs`; delete expired `mod reading` blocks and dead `SVET_*` hooks (`SVET_TALLY_OUT`, `SVET_HELD_PNG`, `SVET_OUTDOOR_ARM`, `SVET_DIG`, retired `SVET_WOBBLE` tokens) across `apps/`; gate `ruins`/`terrain` PNG helpers behind `test-support`.
- **Files touched:** `apps/flythrough/examples/`, `apps/flythrough/src/test_support/`, `apps/flythrough/tests/`, `apps/ruins/Cargo.toml`, `apps/ruins/src/`, `apps/ruins/tests/`, `apps/terrain/Cargo.toml`, `apps/terrain/src/`, `apps/terrain/tests/`
- **Done when:** `examples/clip.rs`, `examples/bake.rs` and `examples/world_budget.rs` compile cleanly (`cargo check --examples -p flythrough`), `png` is no longer a non-dev dependency of `apps/ruins` or `apps/terrain`, `terraces::reading` (Plan 0166) remains intact, and `flythrough::cpu`, `ruins::cpu` and `terrain::cpu` pass (`< 5 s` each).

### Phase 3: Intern puffin scopes, cut `svet-editor` frame allocations, split `editor/src/app.rs` and slim `svet-tester`
- **Owner skill:** dev
- **What:** Intern `puffin::ScopeId -> Arc<ScopeMeta>` in `svet-runtime::profiler` and `flythrough::profiler`; cache `settings::panels` on `(generation, search, group)` in `apps/editor/src/ui/mod.rs`, index `EntryRow`s in `chrome.rs`, guard `scope_key_at` and unhovered tooltips in `ui/profiler/`, split `apps/editor/src/app.rs` below `950` lines, and move tester path/report metadata to `svet-runtime` so `apps/tester` drops its `flythrough` dependency.
- **Files touched:** `crates/svet-runtime/src/`, `apps/flythrough/src/profiler/`, `apps/flythrough/src/path/`, `apps/flythrough/src/report/`, `apps/editor/src/`, `apps/tester/Cargo.toml`, `apps/tester/src/`
- **Done when:** `apps/editor/src/app.rs` is `< 950` lines (`check-file-size.mjs` passes), `cargo tree -p svet-tester` no longer includes `flythrough`, `svet-audio` or `gilrs`, and unit tests in `svet-runtime`, `svet-editor` (`editor::cpu`, `< 5 s`) and `svet-tester` (`tester::cpu`, `< 3 s`) prove zero per-scope `String` re-allocation on repeated `ScopeId` frames and 1x panel rebuild per `tree.generation`.

### Phase 4: Fix `loc.mjs` test/example attribution, `test-changed.mjs` `crossReads` and `ci-cheap.mjs` speed
- **Owner skill:** dev
- **What:** Teach `scripts/loc.mjs` to classify `test_support*`, out-of-line `#[cfg(test)] mod name;` files and `examples/` accurately; narrow `scripts/test-changed.mjs` `crossReads()` so doc/test/bench/example inclusions emit `package(=reader)` or `--doc -p reader` instead of workspace-wide `rdeps(...)`; drop duplicate full-repo scans from `check-spelling.mjs --self-test` and `check-test-clocks.mjs --self-test`, lex once in `check-spelling.mjs`, and parallelize `ci-cheap.mjs`'s read-only Node gates.
- **Files touched:** `scripts/loc.mjs`, `scripts/test-changed.mjs`, `scripts/test-changed.test.mjs`, `scripts/check-spelling.mjs`, `scripts/check-test-clocks.mjs`, `scripts/ci-cheap.mjs`, `scripts/ci-cheap.test.mjs`
- **Done when:** `node --test "scripts/*.test.mjs"` passes (`< 3 s`) including new regression assertions that touching `README.md` or `apps/castle/assets/materials.txt` does not emit `rdeps(svet-world)` / `rdeps(svet-assets)`, `node scripts/loc.mjs` reports `flythrough` runtime code separately from tests/examples, and `ci-cheap.mjs`'s Node gate block runs in `< 2.5 s`.

## Data shapes

```rust
// illustrative: crates/svet-runtime/src/profiler/mod.rs
pub struct ScopeMeta {
    pub name: Arc<str>,
    pub location: Option<Arc<str>>,
}
```

## Budgets

- **`docs/nfr.md` §2 (`svet-editor` `allocs/frame`):** Interning `puffin::ScopeId` + caching `settings::panels` + borrowing `EntryRow`s cuts active/profiler-open frame allocations by `~70–80 %` (measured in Phase 3 unit test allocation counter and at close).
- **`docs/nfr.md` §7 (Build & CI gates):** Drops 1 gate GPU test binary (`gpu_strip`), removes `flythrough` + `cpal` + `gilrs` from `svet-tester`, cuts `README.md`/asset `test-changed.mjs` blast radius from 17 packages to 0–1, and cuts Node gate wall time from `~9–14 s` to `< 2.5 s`.

## Risks & open questions

- **Cross-lane disjointness:** Do not edit any file under `crates/svet-render/` or headless `crates/svet-{world,physics,sim,entity,assets,audio,net,script-wasm}/` so Plans 0190 and 0191 merge with zero conflicts.
- **Kept examples & features:** `examples/{clip.rs, bake.rs, world_budget.rs}` stay working, and `--features flight-trace` compiles cleanly under `cargo check -p flythrough --features flight-trace`.

## What this plan does NOT do

- Remove `WaterReflection::Off`, `far_mesh_alone_cost` or `RuleHashes` inside `crates/svet-render` (left untouched until `0189` and `0190` merge).
- Batch `gpu_golden` / `gpu_frame` per-process device creation (parked for a dedicated test-harness pass).

## What this removes

- Feature `far-read` (`far_read.rs`, `far_shadow.rs`, `ci.yml` clippy arm), default-build `flight_trace.rs`/`slow_frames.rs` (moved behind `flight-trace`), CLI flags `--fade-reading`, `--queue-rule-reading`, `--read-missing`, `--dump-black`, `--lamp-toggle`, `--woods first` (`Woods::First`), `--water-reflection off`, 18 `GONE_SINCE_*` tombstones, 7 examples (`strip`, `settle`, `decor_cost`, `hero`, `ore_kinds`, `regions_map`, `castle_gen`), `test_support/aliasing.rs`, `tests/gpu_strip.rs`, 9 `apps/` expired `mod reading` blocks, 4 dead `SVET_*` vars, and `svet-tester`'s `flythrough` dependency (`~-10,500` raw LOC).

**Knob growth:** `-8` default `flythrough flags` (lowering `base` and `cap` by `8` in `scripts/budgets.json`), `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Gate `flight-trace`, cut expired rigs & fix `F9` / `gpu_far_field` | dev | done |
| 2: Delete dead `examples/`, `aliasing.rs`, `gpu_strip.rs` & `mod reading` | dev | done |
| 3: Intern puffin scopes, cut editor allocs, split `app.rs` & slim `tester` | dev | done |
| 4: Fix `loc.mjs`, `test-changed.mjs` `crossReads` & `ci-cheap.mjs` speed | dev | done |

### Notes

- `apps/editor/src/app.rs` split to `811` lines (`app_viewport.rs`: `408` lines); `svet-tester` depends on `svet-runtime` only (no `flythrough`, `svet-audio`, or `gilrs`).
- After merging `main` (`8983d600`, which trimmed `docs/plans/README.md` rows `0189`–`0191` and retired Plan 0090), dropped `apps/flythrough/tests/gpu_outdoor/defects.rs` (`the_dig_flash`) and verified `check-index-rows.mjs` + `node --test "scripts/*.test.mjs"` (`123/123`).

### Close triggers

- **Public API changed:** `svet_runtime::tester` metadata (`check-surface.mjs` pin updated `9 -> 10`) & `svet_runtime::profiler::{ScopeMeta, ScopeInterner}` (`Arc<str>` scope names/locations); `apps/flythrough` `-6` scanned + `2` behind `flight-trace` (`156 / 162`, `base 153, cap 162`)
- **Budget readings:** `ci-cheap` Node gate block (20 `node scripts/*` steps, `jobs=8`, ASUS ROG Zephyrus G15) `2.20 s` (`< 2.5 s`); `node --test "scripts/*.test.mjs"` `0.82 s` (`< 3 s`); `loc.mjs` `flythrough` `38,859` Rust code / `67,200` test / `4,426` examples; branch delta `-9,408` net LOC (`+2,483 / -11,891` across 109 files vs `a7923d9f`)
- **Tip check:** exit 0 at `054c9a2c` (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace --all-targets --features flythrough/wasm,flythrough/profiler -- -D warnings`, `cargo check -p flythrough --features flight-trace`, `check-{budgets,comment-hygiene,determinism,doc-links,file-size,guide-examples,images,nfr-words,plan-size,spelling,surface,test-clocks,test-tiers}.mjs` all exit 0; see `docs/plans/logs/0189.md`)
- **Outstanding `human` phases:** none

## Followups
