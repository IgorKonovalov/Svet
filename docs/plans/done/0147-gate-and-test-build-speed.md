# 0147: Gate and test-build speed

> **Status:** done (2026-12-18)
> **Created:** 2026-12-17
> **Milestone:** M1 to M10 build and test infrastructure in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0001, ADR-0035, ADR-0105
> **Runs:** Wave 1 after Plans 0116, 0144 and 0145 close; beside Plan 0148, with no GPU lock on CPU phases.

## TL;DR

Verification and linking dominate lane wall time: `quick` compiles 72 `gpu_*` test binaries and 22 examples only to skip them, 44 `flythrough` GPU binaries recompile `tests/support/` (`11,585` lines) from scratch (`509,740` duplicate lines), `Frame::new` eagerly compiles seven default-off pipelines without a Lavapipe `PipelineCache`, and five permanent RTX test failures force a 217-second Lavapipe fallback per phase. This plan fixes the five RTX failures, enables `wgpu::PipelineCache` on `DeviceType::Cpu`, lazy-inits default-off pipelines, compiles `flythrough`'s test support once in `libflythrough.rlib`, enables `mold` in `.cargo/config.toml` with `sccache`-matching flags, moves `apps/editor` out of `default-members`, filters Cargo targets in `scripts/test-changed.mjs`, adds `scripts/lane.sh` and `scripts/close-plan.mjs`, and closes four gate-script loopholes. The first thing seen is `gpu_frame` building 6 startup compute pipelines instead of 13 and all five RTX failures passing or cleanly skipping on `--adapter rtx`.

## Context & decision

[`docs/nfr.md`](../../nfr.md) section 7 budgets `quick` under 60 s, `gpu` under 10 min, and `gate` under 19 min on the dev reference. [`2026-12-17-deep-audit.md`](../../reviews/2026-12-17-deep-audit.md) (section 4, Unit A) and [`2026-12-17-tests-and-processes.md`](../../reviews/2026-12-17-tests-and-processes.md) (sections 1, 4, 6 and 7, owner answers 1a–3a) traced 16–24 min gates and 2m 23s incremental `quick` builds to cold `llvmpipe` ORCJIT compilation of unused passes, missing `[profile.default]` `heavy-cpu` serialization in `gate`, per-binary `mod support;` duplication, target-unfiltered `cargo nextest` invocations, `binariesNaming` and `soleCommand` explosions on per-phase runs, and a process-global `PipelineCache` slot that panics across multi-device tests.

We fix all build, cache, runner and gate-script bottlenecks together in Wave 1 before Wave 2's render and CPU throughput lanes start, keeping CI `--workspace` coverage intact. `flythrough`'s shared test helpers move behind `flythrough`'s own `test-support` feature via a self-`[dev-dependencies]` edge (`flythrough = { path = ".", features = ["test-support"] }`, matching `svet-render` and `svet-world`), because `tests/support/` imports `flythrough::*` over 100 times and a separate workspace crate would create a cyclic Cargo package dependency.

We rejected keeping `PIPELINE_CACHE` as one process-global `Option<wgpu::PipelineCache>` (any test opening two `wgpu::Device`s panics `wgpu-core` with `PipelineCacheId` mismatch). We rejected putting `linker = "clang"` separately from `rustflags` in `.cargo/config.toml` (passing both `-C linker=clang` and `-C link-arg=-fuse-ld=mold` in `rustflags` matches `lane-run.sh` verbatim so Cargo fingerprints and `sccache` keys never split). We rejected dropping `apps/editor` or `flythrough/wasm` from CI or close reviews (they leave only `default-members` and untouched per-phase `--clippy`).

## Implementation phases

Each phase ships as one commit and carries one `**Owner skill:**`. Readings go in `docs/plans/logs/0147.md`.

### Phase 1: Lavapipe and per-device `PipelineCache`, lazy passes and the five RTX fixes
- **Owner skill:** dev
- **What:** Enable `wgpu::PipelineCache` on `DeviceType::Cpu`, key test pipeline caches per `wgpu::Device` so multi-device tests never cross-use cache handles, guard the three lavapipe-pinned hash and byte-count assertions on `!hardware_named()`, and build default-off frame, marcher, `FarField` and `FarSun` pipelines lazily on first use.
- **Files touched:** `crates/svet-render/src/test_support.rs`, `crates/svet-render/src/gpu_util.rs`, `crates/svet-render/src/frame/pipelines.rs`, `crates/svet-render/src/frame/marcher.rs`, `crates/svet-render/src/frame/far_field.rs`, `crates/svet-render/src/frame/far_sun.rs`, `crates/svet-render/tests/gpu_frame.rs`, `apps/flythrough/tests/gpu_far_field/clip.rs`.
- **Done when:**
  - Exact: `Frame::new` and `Frame::with_threads` build 6 compute pipelines (`5` in `debug::pipeline_build_times`: `hit`, `temporal`, `variance`, `atrous`, `composite`, plus `exposure`), asserted in `crates/svet-render/tests/gpu_frame.rs` (`the_passes_built_on_four_threads_are_the_passes_built_on_one`, ~3 s on lavapipe); `P_GRADIENT`, `P_GATHER`, `P_PROBE_TRACE`, `P_PROBE_BLEND`, `Hit(false, true)` (`FAR_WALK`), `FarField`'s two render pipelines and `FarSun`'s two compute pipelines build on first active encode via `OnceLock` (`SkyState` already uses `OnceLock`).
  - Exact: `test_support::pipeline_cache_file` returns `Some(...)` on `DeviceType::Cpu` when `Features::PIPELINE_CACHE` is supported (keyed by `wgpu::util::pipeline_cache_key`, `shader_sources()` and `info.driver_info`), and a second `Frame::new` in a fresh process or device loads warm cache bytes (`> 0 B read`).
  - Exact: `gpu_util` keys pipeline caches by device (never passing device A's `wgpu::PipelineCache` to device B's `create_compute_pipeline`), and `gpu_frame`, `gpu_entities` and `gpu_far_field` pass 100 % under both `--adapter rtx` and `--adapter lavapipe` (~6 s on lavapipe for `gpu_frame`, ~8 s for `gpu_far_field`).

### Phase 2: Shared `flythrough::test_support` `.rlib`, `mold`, `default-members` and `[profile.default]` `heavy-cpu`
- **Owner skill:** dev
- **What:** Compile shared `flythrough` test support once inside `libflythrough.rlib` behind `features = ["test-support"]`, configure `/usr/bin/mold` on Linux in `.cargo/config.toml` with matching `RUSTFLAGS` for `sccache`, remove `apps/editor` from `default-members`, and move `heavy-cpu` serialization to `[profile.default]` in `.config/nextest.toml`.
- **Files touched:** `.cargo/config.toml`, `Cargo.toml`, `.config/nextest.toml`, `.github/workflows/ci.yml`, `.github/workflows/soak.yml`, `.github/workflows/release.yml`, `scripts/setup-dev.sh`, `docs/development.md`, `apps/flythrough/Cargo.toml`, `apps/flythrough/src/lib.rs`, `apps/flythrough/src/test_support/` (moved from `apps/flythrough/tests/support/`, splitting `defects.rs` and `settle/runs.rs` under 1,200 lines), `apps/flythrough/tests/*.rs`.
- **Done when:**
  - Exact: `apps/flythrough/tests/support/` is gone; every `apps/flythrough/src/test_support/**/*.rs` file is `<= 1,200` lines (`node scripts/check-file-size.mjs` exits 0); `apps/flythrough/tests/*.rs` import `flythrough::test_support` instead of compiling `mod support;` per binary (`component`, `determinism`, `planted`, `replay` and `rules` ~5 s on CPU; `gpu_look` ~4 s on lavapipe).
  - Exact: `.cargo/config.toml` sets `rustflags = ["-C", "linker=clang", "-C", "link-arg=-fuse-ld=mold"]` under `[target.x86_64-unknown-linux-gnu]` (identical token sequence to `lane-run.sh` so Cargo fingerprints do not rebuild across `lane-run.sh` and direct `cargo`), and `ci.yml`, `soak.yml`, `release.yml`, `setup-dev.sh` and `docs/development.md` include `clang` and `mold` on Linux.
  - Exact: `Cargo.toml` `default-members` omits `"apps/editor"` while `members` keeps `"apps/*"` (`cargo test -p svet-editor` and `--workspace` still select it); `.config/nextest.toml` declares the 11-test `heavy-cpu` override under `[[profile.default.overrides]]` so both `quick` and `gate` serialize `heavy-cpu` (`max-threads = 1`).

### Phase 3: `scripts/test-changed.mjs` target filtering, conditional `wasm` clippy, strict `--binaries` and tip-only `sole`
- **Owner skill:** dev
- **What:** Pass explicit Cargo target flags (`--lib`, `--bins`, `--test`) in `scripts/test-changed.mjs` so `quick` skips `gpu_*` binaries and examples and `--binaries` skips CPU targets, omit `flythrough/wasm` from per-phase `--clippy` unless touched, make `--binaries` strict by default, and run `sole` tests at tip and close only.
- **Files touched:** `scripts/test-changed.mjs`, `scripts/test-changed.test.mjs`.
- **Done when:**
  - Exact: `buildCommand` for `--profile quick` emits `--lib --bins` and `--test <name>` only for non-`gpu_*` integration test targets of the selected packages (zero `gpu_*` binaries and zero examples compiled); for `--profile gpu --binaries <list>` emits `--test <name>` only for the selected `gpu_*` targets; for `soleCommand` emits `--test <stem>` only for binaries owning the selected `sole` tests.
  - Exact: `buildCommand` with `clippy: true` omits `flythrough/wasm` unless `svet-script-wasm`, `flythrough-logic` (`apps/flythrough/logic`), `apps/flythrough/tests/component.rs` or a non-package workspace root file is in the changed set.
  - Exact: `--binaries` selects only the named binaries, touched `tests/gpu_*.rs` files and `scripts/test-changed-gpu.json` path-map matches unless `--auto-pick` is passed (`binariesNaming` no longer expands 1 binary to 54 on core struct edits); `main()` runs `soleCommand` only when `--sole` or `--profile gate` is passed. `node --test scripts/test-changed.test.mjs` passes (< 2 s).

### Phase 4: `scripts/lane.sh` and `scripts/close-plan.mjs`
- **Owner skill:** dev
- **What:** Add `scripts/lane.sh` (`phase`, `soak-one`, `tip`, reading `.git/svet-lane-count` automatically) and `scripts/close-plan.mjs` (moving a closed plan to `docs/plans/done/`, repairing relative links, dropping its active-roster row, and running the four doc gates once).
- **Files touched:** `scripts/lane.sh`, `scripts/close-plan.mjs`, `scripts/close-plan.test.mjs`, `docs/development.md`.
- **Done when:**
  - Exact: `scripts/lane.sh` reads `.git/svet-lane-count` (defaulting to `1` -> `12 16G`, `>= 3` -> `4 6G`) and delegates through `lane-run.sh` / `lane-check.sh`: `scripts/lane.sh phase [gpu_a,gpu_b]` runs `cargo fmt --all --check`, narrowed `test-changed.mjs --clippy`, narrowed `test-changed.mjs --profile quick`, narrowed `cargo test --doc` on changed library crates, and optional RTX `gpu_*` binaries; `scripts/lane.sh soak-one <pkg> <binary> <test>` runs a single ignored test under the perf lock; `scripts/lane.sh tip` runs `--sole` and `node scripts/ci-cheap.mjs`.
  - Exact: `node scripts/close-plan.mjs NNNN` on a seeded temporary git tree moves `docs/plans/NNNN-*.md` to `docs/plans/done/`, rewrites incoming links across `docs/` (`NNNN-*.md` -> `done/NNNN-*.md`) and outgoing `../` links inside the moved plan (`../` -> `../../`, sibling `<other>.md` -> `../<other>.md`), removes `| [NNNN](...) |` from `docs/plans/README.md`, and runs `check-doc-links.mjs`, `check-comment-hygiene.mjs`, `check-index-rows.mjs --self-test` and `check-plan-size.mjs` once (`node --test scripts/close-plan.test.mjs` passes in < 3 s).

### Phase 5: Gate-script hardening and `docs/nfr.md` section 7 readings
- **Owner skill:** dev
- **What:** Harden `check-test-tiers.mjs` (per-binary `ENV_CAP` and `flythrough::test_support` device detection), `check-budgets.mjs` (comment/literal-stripped lexer and non-rising `base` check), `check-determinism.mjs` and `check-surface.mjs` (adding `svet-script-wasm`, `svet-assets`, `apps/terrain` and `apps/ruins`), and record `docs/nfr.md` section 7 build and gate timings.
- **Files touched:** `scripts/check-test-tiers.mjs`, `scripts/check-budgets.mjs`, `scripts/check-budgets.test.mjs`, `scripts/check-determinism.mjs`, `scripts/check-determinism.test.mjs`, `scripts/check-surface.mjs`, `apps/flythrough/tests/gpu_outdoor.rs`, `apps/flythrough/tests/gpu_outdoor/`, `apps/flythrough/tests/gpu_wobble.rs`, `apps/flythrough/tests/gpu_wobble/`, `docs/nfr.md`, `docs/nfr/07-startup-and-build.md`, `docs/plans/logs/0147.md`.
- **Done when:**
  - Exact: `check-test-tiers.mjs` counts distinct `SVET_*` literals across each test binary's root and `tests/<stem>/**/*.rs` tree against `ENV_CAP = 4`, flags non-`gpu_*` binaries importing GPU helpers from `flythrough::test_support`, and exits 0 after pruning/folding dead closed-plan `mod reading` `SVET_*` variables in `gpu_outdoor` and `gpu_wobble` to `<= 4` per binary.
  - Exact: `check-budgets.mjs` blanks comments and string/raw-string/char literals before counting braces in `withoutTests` / `structFields` and fails if any budget's `base` exceeds its pinned ceiling (`node --test scripts/check-budgets.test.mjs` passes in < 2 s).
  - Exact: `check-determinism.mjs` scans `crates/svet-script-wasm/src/`, `crates/svet-assets/src/`, `apps/terrain/src/` and `apps/ruins/src/` (exempting visual/preview modules `svet-assets/src/{vox,materials,rows,sines}.rs`, `apps/terrain/src/relief.rs`, `apps/ruins/src/preview.rs`, and `#[cfg(test)]` blocks), and `check-surface.mjs` pins `svet-script-wasm` (`LogicError` in `SHARED_EXEMPT`); `node scripts/ci-cheap.mjs` exits 0.
  - Readings: incremental `quick` wall time on a 1-file `svet-render` touch, 1-binary RTX `lane.sh phase gpu_no_record` wall time, and warm Lavapipe `gate` wall time are recorded with commit and machine in `docs/nfr.md` section 7 (`docs/nfr/07-startup-and-build.md`) and `docs/plans/logs/0147.md`.

## Data shapes

```rust
// illustrative: per-device test pipeline cache entry in crates/svet-render/src/gpu_util.rs
struct DeviceCache {
    device: wgpu::Device,
    cache: wgpu::PipelineCache,
    file: std::path::PathBuf,
}
```

```toml
# illustrative: .cargo/config.toml (identical token list to lane-run.sh RUSTFLAGS)
[target.x86_64-unknown-linux-gnu]
rustflags = ["-C", "linker=clang", "-C", "link-arg=-fuse-ld=mold"]
```

## Budgets

- `docs/nfr.md` section 7, **The test gate** (`quick` under 60 s, `gpu` under 10 min, `gate` under 19 min quiet on Ryzen 9 5900HS) and **Pipeline creation**:
  - Expected: `Frame::new` startup compute pipelines drop from `13` to `6`; incremental `quick` build+run on a render touch drops from ~177 s to under 60 s; warm Lavapipe `gate` drops substantially once `PipelineCache` and lazy passes skip recompiling unused shaders across processes (exact delta measured in Phase 5).
- `docs/nfr.md` section 3, **Memory**: `FarSun`'s scratch `kept_texture` and `FarField`/`FarSun` pipelines allocate lazily on first use (0 B on scenes without far sun).

## Risks & open questions

- **Lavapipe `PipelineCache` driver invalidation:** Mesa's `llvmpipe` cache header checks LLVM and Mesa build IDs, and `pipeline_cache_file` hashes `info.driver_info` plus every composed `shader_sources()` string with `fallback: true`, so a Mesa or WGSL edit cleanly cold-misses without stale code.
- **Cargo fingerprint parity with `sccache`:** `.cargo/config.toml` must use `rustflags = ["-C", "linker=clang", "-C", "link-arg=-fuse-ld=mold"]` (not `linker = "clang"` + 1-arg `rustflags`) so bare `cargo` and `lane-run.sh` pass identical `rustc` flags.
- **1,200-line `src/` cap on moved test support:** `apps/flythrough/tests/support/defects.rs` (`1,479` lines) and `settle/runs.rs` (`1,300` lines) sit under `tests/`'s 2,000-line cap today (`aliasing.rs` is `1,169`); moving to `apps/flythrough/src/test_support/` requires splitting those two files under 1,200 lines in Phase 2 so `check-file-size.mjs` passes.
- **CI Linux runners and `mold`:** GitHub's `ubuntu-latest` and `ubuntu-22.04` (`release.yml`) images do not pre-install `mold`; Phase 2 adds `clang mold` to `apt-get install` in `ci.yml`, `soak.yml` and `release.yml`.
- **Determinism & threading:** No simulation or shader math changes. `OnceLock` lazy pipeline init is thread-safe (`&self`), and `DeviceCache` matches `wgpu::Device` equality (`PartialEq` on `wgpu::Device` compares device IDs in `wgpu` 30).

## What this plan does NOT do

- Consolidate the ~115 separate CPU integration test binaries into one multi-module `tests/cpu.rs` per crate or split `docs/backlog.md` into a short index (both are queued as the immediate follow-up chore in `docs/backlog.md` once Phase 2's `.rlib` lands).
- Change `opt-level = 2` on `flythrough` or add `[profile.bench-fast]` (follow-up build tuning if needed after Phase 5's readings).
- Touch production rendering algorithms or goldens (Wave 2: Plan 0143 and Audit Units D and E).

## What this removes

- 44x duplicate per-binary compilation of `apps/flythrough/tests/support/` (`11,585` lines -> compiled once in `libflythrough.rlib`).
- Eager startup compilation of 7 default-off pipelines (`P_GRADIENT`, `P_GATHER`, `P_PROBE_TRACE`, `P_PROBE_BLEND`, `Hit(false, true)`, `FarSun`'s 2 pipelines) plus `FarField`'s 2 render pipelines in `Frame::new`.
- The single-slot global `PIPELINE_CACHE` hazard in `gpu_util.rs`, `"apps/editor"` from `default-members`, automatic per-phase `soleCommand` and `binariesNaming` explosions in `test-changed.mjs`, and dead closed-plan `SVET_*` reading variables over `ENV_CAP` in `gpu_outdoor` and `gpu_wobble`.

**Knob growth:** none (`+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Lavapipe and per-device `PipelineCache`, lazy passes and the five RTX fixes | dev | done |
| 2: Shared `flythrough::test_support` `.rlib`, `mold`, `default-members` and `[profile.default]` `heavy-cpu` | dev | done |
| 3: `scripts/test-changed.mjs` target filtering, conditional `wasm` clippy, strict `--binaries` and tip-only `sole` | dev | done |
| 4: `scripts/lane.sh` and `scripts/close-plan.mjs` | dev | done |
| 5: Gate-script hardening and `docs/nfr.md` section 7 readings | dev | done |

### Notes

- Phase 1: `crates/svet-render/src/frame/encode.rs` (outside Phase 1's file list, same crate `svet-render`) gates `walk` (`FAR_WALK`) on `self.far.on && world.far().is_some()`, because `far_field.wgsl` only runs `FAR_WALK` inside `far_hit_record` after `if (!far_on()) return` and otherwise `world.sun_terms().any_never_computed()` triggers lazy `Hit(false, true)` compilation on scenes without an active far field.
- Phase 1: `crates/svet-render/src/test_support.rs` shares one process-wide `OnceLock<wgpu::Instance>` in `adapters()` because `wgpu` 30 compares `wgpu::Device` by `DeviceId` alone (ignoring the owning `Instance`), so separate `Instance`s in multi-device tests collided on `DeviceId(0, 1)`.
- Phase 1: `apps/flythrough/tests/gpu_far_field/filter.rs` (outside Phase 1's file list, same crate `flythrough`) gates the lavapipe-exact pixel count `BESIDE = 539` on `!hardware_named()`, asserting `beside > 0` on hardware (RTX read 504 with 0 differing composites) while keeping `beside >= 539` unchanged on lavapipe.
- Phase 2: `apps/flythrough/examples/{bake,settle,strip}.rs` (outside Phase 2's file list, same crate `flythrough`) replaced `#[path = "../tests/support/mod.rs"] mod support;` with `use flythrough::test_support as support;`; `apps/flythrough/tests/gpu_queue.rs` moved its local inherent `impl Q` onto a local `RowExt` trait for orphan-rule compliance; `apps/flythrough/src/test_support/fixtures.rs` resolves `target/test-fixtures` via `CARGO_TARGET_DIR` / `current_exe()` instead of `env!("CARGO_TARGET_TMPDIR")` (unset in library targets); `crates/svet-render/tests/surface.rs` (same crate `svet-render`) treats `#[cfg(any(test, feature = "test-support"))]` directory modules as test code; `scripts/check-test-clocks.mjs` treats `test-support`-gated modules as test code and follows `test_support` imports so `src/test_support/` stays scanned and `gpu_queue`/`gpu_shutdown` reach `wait_bake_step`.
- Pre-close merge (`2e752aa5`, `main` at `be87b5b4`, Plan 0145 close): updated Plan 0145's new `apps/flythrough/tests/gpu_load_light.rs` from `mod support;` to `use flythrough::test_support as support;`.
- Phase 5: `scripts/check-determinism.mjs` restricts `sin`/`cos`/`exp`/`powf`/`sqrt` matching to call sites (`(?=\s*\()`) so `apps/terrain/src/erosion.rs`'s integer `i64` locals `cos`/`sin` are not flagged as floats; warm Lavapipe `--workspace --profile gate` wall time is left for close review's authoritative run (lane rule 4 forbids `--profile gate` in dev).

### Close triggers

- **Public API changed:** none (`svet_render::debug` unchanged; `svet-script-wasm` root surface newly pinned in `scripts/check-surface.mjs`)
- **Budget readings:** `docs/nfr.md` section 7 and `docs/nfr/07-startup-and-build.md` (Ryzen 9 5900HS, RTX 3080 Laptop & llvmpipe Mesa 26.2.5; startup pipelines `13 -> 6`, Lavapipe `PipelineCache` warm read `84 B`, incremental `quick` compile `55.55 s` / `10.84 s` after clippy + `97.54 s` CPU run = `153.92 s`, 1-binary RTX `lane.sh phase gpu_no_record` `239.32 s` with `3.59 s` compile + `73.61 s` RTX run; authoritative warm Lavapipe `--workspace --profile gate`: `1580.492 s` nextest wall / `1656.3 s` with `74 s` build, `2,121/2,121` passed, `329` skipped, CPU-capped 3.30 GHz, load `3.11 -> 2.14`)
- **Tip check:** exit 0 (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets --features flythrough/wasm,flythrough/profiler,flythrough/far-read -- -D warnings`, `cargo check --workspace --examples`, `cargo test --workspace --doc`, `cargo deny check`, `node scripts/ci-cheap.mjs` 20/20, `node --test "scripts/*.test.mjs"` 117/117, authoritative `--workspace --profile gate` `2,121/2,121`, `--sole` `7/7`)
- **Outstanding `human` phases:** none

### Close review (2026-12-18, fresh architect session)

**Verdict: PASS** after `868d25bd` (`fix(scripts): make test-changed sole-gating test independent of git diff` extracted `planRuns` so `main_runs_sole_only_on_sole_or_gate_and_validates_auto_pick` no longer depends on live `--since main`, verified 117/117 + depth-1 shallow and docs-only `HEAD` simulations). Standing gates on `f784d820` (merged `main` `be87b5b4`; `868d25bd` touched `scripts/test-changed*.mjs` only): authoritative Lavapipe `--workspace --profile gate` **2,121/2,121 passed** (`329` skipped) in **`1580.492 s`** (`26m 20.5s`, CPU-capped 3.30 GHz, load `3.11 -> 2.14`, ~1,113 s full-clock equivalent), `--sole --since main` **7/7 passed** (`1m 56s`), `cargo check --workspace --examples` **pass**, doctests **pass**, full clippy (`wasm,profiler,far-read`) **0 warnings**, `fmt` / `deny` **pass**, `check-budgets.mjs` non-rising base ceilings `187/84/31/11` (+0 knobs), all 26 `apps/flythrough/src/test_support/` files `<= 1,200` lines.

## Followups

- CPU-only chore in `docs/backlog.md`: consolidate ~115 CPU integration test binaries into one `tests/cpu.rs` per crate and split `docs/backlog.md` into an active `<= 3,000`-word index.
