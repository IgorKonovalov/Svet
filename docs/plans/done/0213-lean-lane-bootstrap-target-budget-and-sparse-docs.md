# 0213: Lean lane bootstrap, target budget and sparse docs

> **Status:** done 2026-12-30 (live lane caps, unpacked+zlib Linux DWARF -45.7..-65.6%, 16 GiB soft target budget, sparse lane.sh new & closed-log archive)
> **Created:** 2026-12-29
> **Milestone:** M7 build and lane infrastructure in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0001, ADR-0010, ADR-0105
> **Runs:** parallel with all code and Look lanes (touches `scripts/`, `.cargo/config.toml`, `docs/plans/` and `~/Work/LLM_Skills/projects/voxel-engine/`; zero `crates/` or `apps/` edits)

## TL;DR

Parallel lanes currently leak disk, I/O and context in four places: `.git/svet-lane-count` silently drifts to `1` while 7–8 worktrees run (`12` jobs / `16G` per slot instead of `4` / `6G`), `scripts/lane.sh tip` runs `ci-cheap.mjs` outside `lane-run.sh` which silently triggers an uncapped cold `cargo doc` build of `svet-script-wasm` (`wasmtime` + `cranelift`), per-lane `target/debug` balloons to `28–43 GB` (`18 GB` in `incremental/`, `23 GB` in `deps/` with up to 24 duplicate `119 MB` test binaries each carrying `52.5 %` inline DWARF), and every `git worktree add` checks out `~570` historical files (`21 MB` across `docs/plans/done/`, `154` closed logs in `docs/plans/logs/`, `docs/images/`, `docs/reviews/` and `site/`). This plan eliminates silent script behaviors first, shrinks and soft-budgets `target/debug` with explicit opt-outs when wide or debugger builds need headroom, and adds a single `scripts/lane.sh new` bootstrap with per-worktree sparse-checkout and closed-log archiving.

## Context & decision

[`docs/nfr.md`](../../nfr.md) §7 and [`docs/nfr/07-startup-and-build.md`](../../nfr/07-startup-and-build.md) govern build and gate efficiency on the 16-thread / 30 GB dev laptop (`Kingston SNV3S1000G` NVMe under LUKS + btrfs + `kyber`). Following [`0147`](0147-gate-and-test-build-speed.md) and [`0189`](0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md), a live multi-lane audit on `2026-12-29` measured `153 GB` across 7 active `plan-*` worktree `target/` trees (`173 GB` free on `/` at `82 %`), `sccache -s` locked at `10 GiB` whenever spawned outside `lane-run.sh`, `50.6 MB` `svet_render` test binaries carrying `26.6 MB` (`52.5 %`) of duplicated `.debug_*` sections across `70+` linked targets, and `154/154` numbered files in `docs/plans/logs/` (`6.81 MB`) belonging to already-closed plans.

We sequence the fixes into three phases matching the owner's priority: (1) stop every silent or uncapped script path and derive lane counts dynamically from `git worktree list`; (2) halve linked test binaries on Linux via `-C split-debuginfo=unpacked` (verified cacheable by `sccache 0.21.0` with full `file:line` panic backtraces), default `CARGO_INCREMENTAL=0` inside `.agents/worktrees/*` (`CARGO_INCREMENTAL=1` still honored on demand), and replace toothless `1 h` / `40`-file pruning with `5 min` / newest-2 duplicate pruning plus a **soft `16 GiB` `target/` budget** that tightens duplicate pruning to newest-1 and warns on stderr while honoring explicit overrides (`LANE_TARGET_UNCAPPED=1`, `target/.uncapped`, `LANE_TARGET_BUDGET_GB=<N>`, or `SVET_GATE_OK=1` -> `28 GiB`); and (3) add `scripts/lane.sh new` (sparse-checkout for `plan-*` code lanes, automatic `link.sh` wiring, `target/guests/*.wasm` seeding), archive closed logs into `docs/plans/done/logs/`, and make `check-doc-links.mjs` git-index-aware so the `935` inbound links from live docs into `done/` resolve cleanly in sparse worktrees.

We rejected a destructive hard cap on `target/debug` that deletes a target's sole current binary or fails builds (wide `--workspace` refactors, close gates and `[profile.debugging]` runs legitimately exceed `16 GiB` and need an explicit allow mechanism without rebuild thrash). We rejected putting `split-debuginfo = "unpacked"` in cross-platform `[profile.dev]` in `Cargo.toml` (`x86_64-pc-windows-msvc` supports only `packed` `.pdb` or `off`; scoping `-C split-debuginfo=unpacked` to `[target.x86_64-unknown-linux-gnu]` in `.cargo/config.toml` and `lane-run.sh` leaves Windows MSVC, macOS and `wasm32-wasip2` untouched with matching fingerprints). We rejected claiming `sccache` shares local path crates across distinct worktrees (Cargo hashes each worktree's path into `-C metadata`; `sccache` shares all ~250 registry crates across worktrees and caches within-worktree feature-closure switches once `CARGO_INCREMENTAL=0`).

## Implementation phases

Each phase ships as one commit (`LLM_Skills` harness edits commit in `~/Work/LLM_Skills` and sync via `link.sh` alongside the paired phase). Readings go in `docs/plans/logs/0213.md`.

### Phase 1: Live lane-count banner, capped `tip` docs, `20 GiB` `sccache` config and race-free trash
- **Owner skill:** dev
- **What:** Derive active lane count live from `git worktree list` in `lane-run.sh` and `scripts/lane.sh` with a stderr cap banner, add `--no-cargo` to `scripts/ci-cheap.mjs` so `lane.sh tip` runs narrowed `cargo doc --no-deps` inside `lane-run.sh`, block uncapped `ci-cheap.mjs` in `block-uncapped-build.js`, persist 20 GiB `sccache` config, and fix `archive-live.sh` trash races.
- **Files touched:** `scripts/lane.sh`, `scripts/ci-cheap.mjs`, `scripts/ci-cheap.test.mjs`, `scripts/close-plan.test.mjs`, `scripts/setup-dev.sh`, plus `~/Work/LLM_Skills/projects/voxel-engine/skills/orchestrate/references/lane-run.sh`, `~/Work/LLM_Skills/projects/voxel-engine/skills/orchestrate/references/archive-live.sh`, `~/Work/LLM_Skills/projects/voxel-engine/hooks/block-uncapped-build.js`, `~/Work/LLM_Skills/projects/voxel-engine/hooks/hooks.test.mjs`.
- **Done when:**
  - Exact: `lane-run.sh auto` and `scripts/lane.sh` count active `plan-*` worktrees from `git worktree list --porcelain` excluding worktrees holding `<worktree>/live/IDLE` (`SVET_LANE_COUNT` overrides when set; `.git/svet-lane-count` is retired and deleted if present) and print `lane-run.sh: auto (<N> plan lanes -> <jobs> jobs, <mem> mem)` to stderr (`>= 3` -> `4` jobs / `6G`, `0..2` -> `12` jobs / `16G`), so paused `human`-waiting worktrees marked `live/IDLE` never throttle a solo building lane.
  - Exact: `node scripts/ci-cheap.mjs --no-cargo --list` skips `cargo doc` steps as `skip  ... (--no-cargo)` while default `ci-cheap.mjs` keeps full CI parity; `scripts/lane.sh tip` runs `ci-cheap.mjs --no-cargo` plus `lane_run env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p <each>` narrowed to changed `crates/*` libraries (`0` Cargo spawns on app/doc/script-only branches, and no `svet-script-wasm` / `wasmtime` build unless `svet-script-wasm` or `svet` changed); `block-uncapped-build.js` denies `node scripts/ci-cheap.mjs` without `--no-cargo` or `--list` outside `lane-run.sh`.
  - Exact: `scripts/setup-dev.sh` and `lane-run.sh` ensure `${XDG_CONFIG_HOME:-$HOME/.config}/sccache/config` sets `cache_size = "20G"` when missing so restarted daemons report `Max cache size 20 GiB`; `archive-live.sh --remove` deletes `"$trash"` and stale `$trash_root/*` entries older than 5 minutes instead of `rm -rf "$trash_root"`. `node --test scripts/ci-cheap.test.mjs scripts/close-plan.test.mjs` and `node --test "hooks/*.test.mjs"` in `LLM_Skills` exit 0.

### Phase 2: Unpacked Linux DWARF, worktree `CARGO_INCREMENTAL=0` and soft `target/` budget with opt-out
- **Owner skill:** dev
- **What:** Enable unpacked split DWARF on Linux `x86_64` builds to halve linked test-binary sizes, default `CARGO_INCREMENTAL=0` inside `.agents/worktrees/*` to drop `18 GB` `incremental/` trees and let `sccache` cache within-lane feature rebuilds, tighten duplicate-hash pruning in `lane-run.sh`, and add a soft `16 GiB` `target/` budget with explicit uncapped overrides.
- **Files touched:** `.cargo/config.toml`, `docs/development.md`, `docs/nfr.md`, `docs/nfr/07-startup-and-build.md`, plus `~/Work/LLM_Skills/projects/voxel-engine/skills/orchestrate/references/lane-run.sh`.
- **Done when:**
  - Exact: `.cargo/config.toml` `[target.x86_64-unknown-linux-gnu]` and `lane-run.sh`'s `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS` pass identical tokens `["-C", "linker=clang", "-C", "link-arg=-fuse-ld=mold", "-C", "split-debuginfo=unpacked"]`; a linked Linux test binary (`svet_render` or `svet_world` unit test target) shrinks by `>= 40 %` vs packed DWARF, `sccache` records `0` non-cacheable compilations on it, `[profile.debugging]` still produces full local-variable DWARF on demand, and `RUST_BACKTRACE=1` preserves `file:line` frames.
  - Exact: `lane-run.sh` defaults `CARGO_INCREMENTAL=0` when running inside `*/.agents/worktrees/*` unless the caller sets `CARGO_INCREMENTAL` (`CARGO_INCREMENTAL=1` remains honored), leaving `main` interactive builds incremental by default.
  - Exact: `lane-run.sh` `prune()` runs every `300 s` (`LANE_PRUNE_INTERVAL_S=300`), sweeps superseded duplicate hashes (`> 300 s` old, keeping newest `2` per stem with no `40`-file cap) across linked executables in `*/deps` and `*/examples` plus workspace-crate `lib*` `.rlib`/`.rmeta` stems and orphaned `.dwo` sidecars (leaving third-party registry `.rlib`/`.rmeta` untouched so multi-semver crates and default-vs-`--no-default-features` builds never thrash), logs reclaimed MiB/GiB to stderr whenever `>= 256 MiB` is freed, and enforces soft budget `LANE_TARGET_BUDGET_GB` (default `16`, raised automatically to `28` when `SVET_GATE_OK=1`, bypassed completely when `LANE_TARGET_UNCAPPED=1` or `<target>/.uncapped` exists): above budget, `prune()` drops superseded executable and workspace `lib*` duplicates to newest-`1` (never deleting any target's sole current artifact or live `.dwo`) and prints a stderr warning naming the override knobs.

### Phase 3: `scripts/lane.sh new` sparse bootstrap, closed-log archiving and conditional pre-lane drift check
- **Owner skill:** dev
- **What:** Add `scripts/lane.sh new` to create worktrees with per-worktree sparse-checkout on code lanes, link `LLM_Skills` hooks and seed `target/guests/*.wasm`; archive closed logs to `docs/plans/done/logs/` in `close-plan.mjs`; make `check-doc-links.mjs` git-index-aware for sparse trees; skip unchanged `done/` plans in `check-plan-size.mjs`; and gate pre-lane drift passes in `orchestrate`.
- **Files touched:** `scripts/lane.sh`, `scripts/close-plan.mjs`, `scripts/close-plan.test.mjs`, `scripts/check-doc-links.mjs`, `scripts/check-images.mjs`, `scripts/check-site.mjs`, `scripts/check-site.test.mjs`, `scripts/check-plan-size.mjs`, `scripts/check-plan-size.test.mjs`, `docs/development.md`, `docs/plans/logs/` (migrating existing closed logs to `docs/plans/done/logs/` with link updates across `docs/`), plus `~/Work/LLM_Skills/projects/voxel-engine/skills/orchestrate/SKILL.md`, `~/Work/LLM_Skills/projects/voxel-engine/skills/orchestrate/references/lane-rules.md`.
- **Done when:**
  - Exact: `node scripts/close-plan.mjs NNNN` moves `docs/plans/logs/NNNN.md` (when present) to `docs/plans/done/logs/NNNN.md` alongside `docs/plans/done/NNNN-*.md` and rewrites all incoming/outgoing relative markdown links; all existing closed-plan logs in `docs/plans/logs/` move to `docs/plans/done/logs/` so `docs/plans/logs/` holds only active plans' logs (`0` broken links under `check-doc-links.mjs`).
  - Exact: `scripts/lane.sh new <name> [<base>] [--full-checkout]` creates `.agents/worktrees/<name>` on branch `<name>` from `<base>` (default `main`), runs `~/Work/LLM_Skills/link.sh` + `--check` (failing non-zero if unwired), copies `main/target/guests/*.wasm` into `<worktree>/target/guests/` whenever `git diff --quiet main -- crates/svet-script-wasm/guests apps/flythrough/logic crates/svet-script-wasm/wit`, and—for `plan-*` names without `--full-checkout`—enables `extensions.worktreeConfig` + per-worktree `git sparse-checkout set --no-cone '/*' '!/docs/plans/done/' '!/docs/reviews/' '!/docs/images/' '!/site/'` (`arch-*` and `--full-checkout` keep full trees).
  - Exact: `scripts/check-doc-links.mjs` resolves links targeting git-tracked paths that are sparse-skipped (`SKIP_WORKTREE`) on disk by reading blob bytes (`git cat-file -p :<repo-rel>`) for heading/anchor checks, and `scripts/check-images.mjs`, `scripts/check-site.mjs` and `scripts/check-site.test.mjs` detect when `docs/images/` or `site/` are sparse-skipped (`0` staged/modified paths under those prefixes) and skip repo-disk checks cleanly while keeping seeded fixture self-tests active, so `node scripts/ci-cheap.mjs --no-cargo` passes all steps inside a sparse `plan-*` worktree; `scripts/check-plan-size.mjs` skips `docs/plans/done/` files unless `--all` is passed or a `done/` file appears in `git status --porcelain` / `HEAD~1..HEAD` (`ci.yml` passes `--all` or stays covered).
  - Exact: `orchestrate/SKILL.md` runs `scripts/lane.sh new` instead of 4 manual commands and skips the pre-lane `architect` drift subagent when `git log <plan-last-commit>..main -- <files-touched>` is empty (`hooks/harness-budget.mjs` exits 0).

## Data shapes

```toml
# illustrative: .cargo/config.toml (matched verbatim in lane-run.sh)
[target.x86_64-unknown-linux-gnu]
rustflags = ["-C", "linker=clang", "-C", "link-arg=-fuse-ld=mold", "-C", "split-debuginfo=unpacked"]
```

```sh
# illustrative: soft target/ budget & opt-outs in lane-run.sh
LANE_TARGET_BUDGET_GB=${LANE_TARGET_BUDGET_GB:-$([ "${SVET_GATE_OK:-0}" = 1 ] && echo 28 || echo 16)}
# Opt-outs when wide refactors, close gates or debugging sessions need full artifact retention:
#   LANE_TARGET_UNCAPPED=1 | touch <worktree>/target/.uncapped | LANE_TARGET_BUDGET_GB=32
#   CARGO_INCREMENTAL=1    | cargo build --profile debugging
```

## Budgets

- **`docs/nfr.md` §7 (Build & lane footprint on Ryzen 9 5900HS / 30 GB / 1 TB NVMe):**
  - Per-lane `target/debug` steady state drops from `28–43 GB` (`18 GB` `incremental/` + `23 GB` packed-DWARF duplicates) to **`~3–7 GB`** on typical single-track lanes (soft budget `16 GiB`, `28 GiB` under `SVET_GATE_OK=1`, opt-out via `LANE_TARGET_UNCAPPED=1` or `target/.uncapped`), measured at close across a fresh `lane.sh new` + `lane.sh phase` + `lane.sh tip` cycle.
  - Linked Linux debug test binary size (`svet_render` unit test binary and `flythrough::cpu`) drops by **`>= 40 %`** (`~51 MB -> ~25 MB`, `~119 MB -> ~58 MB`), cutting `mold` write I/O per link by half.
  - Sparse `plan-*` worktree checkout drops **`~570` tracked historical/site files (`~21 MB`, `-90 %` of `docs/` bytes)** from agent `grep`/glob and worktree creation.
  - `scripts/lane.sh tip` on a non-Wasm branch spawns **`0` `wasmtime`/`cranelift` Cargo jobs** and runs `ci-cheap.mjs --no-cargo` in `< 2.5 s`.

## Risks & open questions

- **`close-plan.mjs` inside a sparse worktree:** Close ceremonies run in `architect` review sessions (`arch-*` or `main`, which keep `--full-checkout`); if someone invokes `close-plan.mjs` inside a sparse `plan-*` worktree, `close-plan.mjs` checks `git sparse-checkout list` and either expands `docs/` first (`git sparse-checkout disable`) or exits with a clear instruction so incoming link rewrites across `docs/plans/done/` and `docs/reviews/` never miss sparse-skipped files.
- **Cross-OS Cargo config safety:** `-C split-debuginfo=unpacked` lives strictly under `[target.x86_64-unknown-linux-gnu]` (never `[profile.dev]`), so Windows MSVC (`.pdb`), macOS Metal and `wasm32-wasip2` guest builds keep their native debuginfo defaults.
- **Concurrent builds during `prune()`:** `prune()` runs only after acquiring a `lane-run.sh` build slot, never touches the newest hash of any stem even over the soft budget, and ignores files modified within the last `300 s`, preventing races with active test runs in the same worktree.

## What this plan does NOT do

- Change engine runtime code, WGSL shaders, public crate APIs or `[profile.release]`.
- Re-enable btrfs `cp --reflink` seeding of `target/` across worktrees (previously measured to stall desktop `fsync` under LUKS + `kyber`).
- Force `CARGO_INCREMENTAL=0` on the root `main` checkout when working interactively outside `.agents/worktrees/*`.

## What this removes

- `.git/svet-lane-count` manual state file (replaced by live `git worktree list` counting + `SVET_LANE_COUNT` override).
- Uncapped `cargo doc` execution inside `lane.sh tip` via bare `ci-cheap.mjs`.
- `18 GB`/lane `target/debug/incremental/` trees in `.agents/worktrees/*` (by default) and `154` closed-plan log files sitting in active `docs/plans/logs/`.
- 4-step manual worktree setup in `orchestrate` and unconditional pre-lane `architect` drift subagent launches on freshly drafted plans.

**Knob growth:** none (`+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-29 | owner / orchestrator | 1, 2, 3 | Pre-lane review fixes: exclude `<worktree>/live/IDLE` paused `human`-waiting worktrees from live lane-cap counting; restrict `prune()` `.rlib`/`.rmeta` cleanup to workspace `lib*` stems (+ orphaned `.dwo` sidecars) so multi-semver / multi-feature third-party registry `.rlib`s never thrash; teach `check-images.mjs`, `check-site.mjs` and `check-site.test.mjs` to skip sparse-excluded `docs/images/` and `site/` trees cleanly inside `ci-cheap.mjs --no-cargo`. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Live lane-count banner, capped `tip` docs, `20 GiB` `sccache` config and race-free trash | dev | done (rig note: `sccache 0.21.0` config uses `[cache.disk]` `size = 21474836480` since top-level `cache_size` is rejected by `sccache`) |
| 2: Unpacked Linux DWARF, worktree `CARGO_INCREMENTAL=0` and soft `target/` budget with opt-out | dev | done (owner ruling: added `-C link-arg=-Wl,--compress-debug-sections=zlib` alongside `-C split-debuginfo=unpacked` so skeleton `.debug_line`/`.debug_ranges` compress `-45.7..-65.6 %` with full `RUST_BACKTRACE=1` `file:line`) |
| 3: `scripts/lane.sh new` sparse bootstrap, closed-log archiving and conditional pre-lane drift check | dev | done (migrated `168` closed/finished logs to `docs/plans/done/logs/`; also guarded repo-disk reads in `shoot-images.test.mjs` and `sync-site.test.mjs` so `ci-cheap.mjs --no-cargo` passes all `23/23` steps in sparse `plan-*` worktrees) |

### Notes

- Phase 1: `sccache 0.21.0` rejects top-level `cache_size = "20G"` (`unknown field cache_size`); writing `[cache.disk]` `size = 21474836480` in `${XDG_CONFIG_HOME:-$HOME/.config}/sccache/config` achieves the required `Max cache size 20 GiB` daemon report. Also updated `hooks/orchestrate-scripts.test.mjs` in `LLM_Skills` alongside `hooks.test.mjs` so `node --test "hooks/*.test.mjs"` covers live `git worktree list` counting, `live/IDLE` exclusion, `.git/svet-lane-count` deletion, and concurrent `archive-live.sh --remove` trash preservation.
- Phase 2: Under `[profile.dev]` `debug = "line-tables-only"`, bare `-C split-debuginfo=unpacked` left `16.5 MB` of uncompressed skeleton `.debug_line`/`.debug_ranges` in `svet_render` (`59.03 -> 44.72 MB`, `-24.2 %`). Per owner ruling, added `"-C", "link-arg=-Wl,--compress-debug-sections=zlib"` identically in `.cargo/config.toml` and `lane-run.sh` (`zstd` rejected because libstd `backtrace` drops `file:line` on `ELFCOMPRESS_ZSTD`), achieving `-65.6 %` on `svet_world` (`20.11 -> 6.92 MB`), `-45.7 %` on `svet_render` (`59.03 -> 32.05 MB`), and `-48.7 %` on `flythrough::cpu` (`108.19 -> 55.54 MB`) with `0` non-cacheable `sccache` compilations and full `RUST_BACKTRACE=1` `file:line` frames. Also matched `rustc`'s unprefixed `<crate>-<hash>.*.dwo` sidecar naming for `lib<crate>-<hash>.rlib` units in `lane-run.sh` `prune()`.
- Phase 3: Migrated all `168` closed/finished logs (`162` `NNNN.md` + `6` `chore-*.md`/`wobble-spike.md` per owner ruling) from `docs/plans/logs/` to `docs/plans/done/logs/` (`0` broken links across `3,675` checked links). Also taught `scripts/check-index-rows.mjs`, `scripts/shoot-images.test.mjs` and `scripts/sync-site.test.mjs` (run inside `ci-cheap.mjs --no-cargo`) to handle sparse-skipped paths (`git archive HEAD` materializes temp fixtures so all seeded/API self-tests stay active), memoized `buildSiteData` across identical realpath/mtime inputs in `scripts/check-site.mjs` (`ci-cheap.mjs --no-cargo` runs `23/23` steps in `2.2 s < 2.5 s`), and stripped subshell parentheses in `block-uncapped-build.js` when tokenizing `--no-cargo`/`--list`.

### Close triggers

- **Public API changed:** none
- **Budget readings:** `docs/nfr.md` §7 / `docs/nfr/07-startup-and-build.md` on Ryzen 9 5900HS (`30 GiB`, Linux `x86_64`, `mold` + `clang`, `sccache 0.21.0` at `20 GiB`):
  - Linked Linux debug test binary shrink (`-C split-debuginfo=unpacked` + `-Wl,--compress-debug-sections=zlib`, `0` non-cacheable `sccache` compilations, `RUST_BACKTRACE=1` `file:line` & `[profile.debugging]` preserved): `svet_world` **`20.11 -> 6.92 MB` (`-65.6 %`)**, `svet_render` **`59.03 -> 32.05 MB` (`-45.7 %`)**, `flythrough::cpu` **`108.19 -> 55.54 MB` (`-48.7 %`, met `>= 40 %`)**.
  - Sparse `scripts/lane.sh new` worktree checkout: skips **`491` tracked files (`23.88 MB` / `22.78 MiB`)**, dropping tracked `docs/` on disk from `26.40 MB` to **`3.24 MB` (`-87.7 %`)**, and seeds all `8` unchanged `target/guests/*.wasm` files.
  - Fresh single-track `lane.sh new` + `lane.sh phase` + `lane.sh tip` cycle (`crates/svet-sim`): steady-state `target/` **`3.51 GiB` (`3.77 GB`, met `~3–7 GB`)** with **`0` `wasmtime`/`cranelift` Cargo jobs**, and `ci-cheap.mjs --no-cargo` **`2.2 s` (`< 2.5 s` met)** across all `23/23` steps.
- **Tip check:** `tip check exit 0 at 94ae0e329` (`scripts/lane.sh tip` + `cargo deny check`)
- **Outstanding `human` phases:** none

## Followups
