# 0206: Crates.io packaging, umbrella crate and itch.io distribution

> **Status:** done 2026-12-28 (12 crates published on crates.io at 0.102.0; 4-channel svet-tester builds pushed to svetengine.itch.io/svet)
> **Created:** 2026-12-27
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0145, ADR-0001, ADR-0054, ADR-0071, ADR-0130
> **Runs:** Tools / Release packaging lane right after `v0.102.0`, independent of GPU look lanes

## TL;DR

Prepare all 12 unclaimed `crates.io` library packages (`svet` plus the 11 `svet-*` engine crates) and four-platform `itch.io` `svet-tester` distribution right after `v0.102.0` ([ADR-0145](../../adrs/0145-crates-io-workspace-packaging-umbrella-crate-and-itch-butler-distribution.md)): relax `"=X.Y.Z"` manifest pins to semver carets without changing `Cargo.lock`, break `svet-render -> svet-dst` and self-referential `[dev-dependencies]` cycles via versionless path dev-dependencies, add `crates.io` metadata and `< 4 MiB` tarball `exclude` rules, add a thin feature-gated `crates/svet` umbrella crate (`cargo add svet`) plus `scripts/publish-crates.sh` and CI gate `scripts/check-publish-hygiene.mjs`, and add `scripts/publish-itch.sh` (`butler push --userversion` across Linux, Windows, Apple Silicon and Intel macOS) with `dist/ITCH-PAGE.md` (`+0` knobs).

## Context & decision

Workspace crates are git-only today, `"=X.Y.Z"` pins in `[workspace.dependencies]` would cause downstream Cargo solver conflicts, versioned self/workspace `[dev-dependencies]` (`svet-dst` and self `test-support` entries) block topological `cargo publish`, bare `svet` has no facade crate, and `svet-tester` release archives ship only on GitHub Releases while `svet-voxel.itch.io` and `svet-engine.itch.io` sit unclaimed. Per [ADR-0145](../../adrs/0145-crates-io-workspace-packaging-umbrella-crate-and-itch-butler-distribution.md), we publish the 11 library `crates/*` plus a thin `crates/svet` umbrella crate using semver caret floors and stripped path-only `[dev-dependencies]`, enforce manifest hygiene in `ci-cheap.mjs`, and push unpacked `release.yml` `svet-tester` archives to `itch.io` via an idempotent `butler` script.

```mermaid
flowchart LR
  subgraph cratesio["crates.io & docs.rs (scripts/publish-crates.sh)"]
    R0["Rank 0: svet-world · svet-app"]
    R1["Rank 1: svet-sim · svet-entity\nsvet-audio · svet-net"]
    R2["Rank 2: svet-assets · svet-physics\nsvet-script-wasm · svet-render"]
    R3["Rank 3: svet-runtime"]
    R4["Rank 4: svet (umbrella facade)"]
    R0 --> R1 --> R2 --> R3 --> R4
  end
  subgraph itchio["itch.io (scripts/publish-itch.sh + dist/ITCH-PAGE.md)"]
    REL["GitHub Release v* archives\n(release.yml 4 targets)"]
    BUT["butler push --userversion\nlinux · windows · macos-aarch64 · macos-x86_64"]
    REL --> BUT
  end
```

## Implementation phases

### Phase 1: Walking skeleton — semver caret manifests, dev-dependency cycle break and 11-crate packaging
- **Owner skill:** dev
- **What:** Relax `[workspace.dependencies]` `"=X.Y.Z"` pins to three-component semver carets while keeping `Cargo.lock` resolved versions identical, drop `version` from `svet-dst` and workspace `[dev-dependencies]` in published crates, add `crates.io` metadata and `exclude` lists across all 11 library `crates/*`, and verify every `.crate` tarball stays under `4 MiB` (`< 10 MiB` cap).
- **Files touched:** `Cargo.toml`, `crates/{svet-world,svet-sim,svet-entity,svet-physics,svet-assets,svet-audio,svet-net,svet-render,svet-app,svet-runtime,svet-script-wasm}/Cargo.toml`
- **Done when:** `git diff Cargo.lock` shows `0` resolved version changes and `cargo deny check` exits `0` across all 4 targets; `svet-dst` in `[workspace.dependencies]` carries no `version`, and every self-referential (`svet-world`, `svet-audio`, `svet-net`, `svet-render` via `path = "."`) and sibling `svet-*` `[dev-dependencies]` entry in the 11 published crates uses `path` without `version` so Cargo strips them from packaged manifests while `node scripts/test-changed.mjs --profile quick` passes with `0` dropped tests; `[workspace.package]` defines `homepage = "https://svetengine.com"` and `readme = "README.md"` inherited by all 11 crates alongside explicit `documentation`, `keywords` (`<= 5`), valid `crates.io` `categories`, `[package.metadata.docs.rs]` (`all-features = true` on `svet-runtime` and `svet-script-wasm`) and `exclude` (`tests/**`, `guests/**`, `assets/*.py`, `live/**`); and `cargo package -p svet-world -p svet-app` (full `--verify`) plus `cargo package --workspace --no-verify` succeed, producing 11 `.crate` tarballs each `< 4 MiB` whose `cargo package --list` excludes `tests/**` and `guests/**` while keeping `sadie2_d2_48k.hrir`, `LICENSE-SADIE-II.txt`, `blue_noise_128.r8`, `stars_bsc5.bin`, `wit/logic.wit`, `README.md`, `examples/` and `benches/`.

### Phase 2: `crates/svet` umbrella crate, topological `publish-crates.sh` and `check-publish-hygiene.mjs` CI gate
- **Owner skill:** dev
- **What:** Add the thin `crates/svet` umbrella crate (`default-members`, feature-gated core crate re-exports and rustdoc quickstart), update `README.md` and `docs/consumer-guide.md`, add topological `scripts/publish-crates.sh` (`--dry-run` and `--live`), and wire `scripts/check-publish-hygiene.mjs` plus `-p svet` docs into `.github/workflows/ci.yml` and `ci-cheap.mjs`.
- **Files touched:** `Cargo.toml`, `Cargo.lock`, `crates/svet/Cargo.toml`, `crates/svet/src/lib.rs`, `crates/svet/tests/cpu.rs`, `scripts/publish-crates.sh`, `scripts/check-publish-hygiene.mjs`, `scripts/check-publish-hygiene.test.mjs`, `scripts/check-surface.mjs`, `scripts/test-changed.test.mjs`, `.github/workflows/ci.yml`, `README.md`, `docs/{consumer-guide,development}.md`
- **Done when:** `crates/svet` compiles in `default-members` re-exporting `world`, `sim`, `entity`, `physics`, `assets`, `audio`, `net`, `render`, `app` and `runtime` behind individual opt-out default features plus non-default `script-wasm` and `profiler` (`[package.metadata.docs.rs] all-features = true`), verified by `crates/svet/tests/cpu.rs` (both default and `--no-default-features --features world,sim,physics,net`) and `cargo test --doc -p svet -p svet-world` (keeping `README.md`'s `rust` fence compatible with `svet-world`'s `ReadmeDoctests`); `scripts/check-publish-hygiene.mjs` and `scripts/check-publish-hygiene.test.mjs` verify all 12 published manifests, `publish = false` on every other workspace member, semver caret format (`"X.Y.Z"` without `"="` or `"*"`), matching `svet*` workspace versions, versionless workspace `[dev-dependencies]`, and valid `crates.io` keyword/category slugs; `scripts/publish-crates.sh --dry-run` verifies all 12 `.crate` tarballs (`< 4 MiB` each) and passes multi-package topological `cargo publish --dry-run`; and `node scripts/ci-cheap.mjs` (including `cargo doc --no-deps -p svet ... --all-features` with `RUSTDOCFLAGS="-D warnings"`, `check-publish-hygiene.mjs`, `check-surface.mjs` and `node --test "scripts/*.test.mjs"`) exits `0`.

### Phase 3: Idempotent `publish-itch.sh` (`butler push`) and `dist/ITCH-PAGE.md` showcase copy
- **Owner skill:** dev
- **What:** Add idempotent `scripts/publish-itch.sh` (`--dry-run` and `--live`) pulling or reading `v*` `release.yml` `svet-tester` archives and pushing unpacked `linux-x86_64`, `windows-x86_64`, `macos-aarch64` and `macos-x86_64` channels via `butler push --userversion`, plus `dist/ITCH-PAGE.md` showcase copy and `docs/images/` screenshot manifest.
- **Files touched:** `scripts/publish-itch.sh`, `scripts/publish-itch.test.mjs`, `dist/ITCH-PAGE.md`, `docs/development.md`
- **Done when:** `scripts/publish-itch.sh` accepts `--dry-run` or `--live` with `--dir <DIR>` or `--tag v<X.Y.Z>` (downloading via `gh release download` when `--tag` is given) and `SVET_ITCH_TARGET` (default `svetengine/svet`), validates all four archives (`svet-tester-<ver>-linux-x86_64.tar.gz`, `svet-tester-<ver>-windows-x86_64.zip`, `svet-tester-<ver>-macos-aarch64.tar.gz`, `svet-tester-<ver>-macos-x86_64.tar.gz`), unpacks each archive's inner `svet-tester-<ver>-*` payload directory into a clean staging folder verifying `svet-tester[.exe]`, `flythrough[.exe]`, `assets/materials.txt`, `README-TESTER.txt` and `THIRD-PARTY-NOTICES.txt` sit at top level with executable permissions preserved on Unix binaries, and pushes channels `linux-x86_64`, `windows-x86_64`, `macos-aarch64` and `macos-x86_64` with `--userversion <ver>`; `node --test scripts/publish-itch.test.mjs` verifies seeded archives in `--dry-run` and mocked-`butler` `--live` mode plus non-zero failure on missing binaries or mismatched versions; `dist/ITCH-PAGE.md` provides ready-to-paste `itch.io` tagline (`<= 120` chars), overview, scene list, controls, 6 GB discrete-GPU baseline notes, macOS `xattr -cr .` / Windows SmartScreen instructions, local report privacy note and cover/gallery paths under `docs/images/`; and `node scripts/ci-cheap.mjs` exits `0`.

### Phase 4: Owner `crates.io` publication and `itch.io` project page launch
- **Owner skill:** human
- **What:** Run `cargo login` and `scripts/publish-crates.sh --live` right after `v0.102.0` to claim and publish all 12 crates on `crates.io` and `docs.rs`, register `svetengine` on `itch.io` with `butler login`, and run `scripts/publish-itch.sh --live` to populate the `itch.io` page (`https://svetengine.itch.io/svet`).
- **Files touched:** `docs/plans/logs/0206.md`
- **Done when:** All 12 crates (`svet`, `svet-world`, `svet-app`, `svet-sim`, `svet-entity`, `svet-audio`, `svet-net`, `svet-assets`, `svet-physics`, `svet-script-wasm`, `svet-render`, `svet-runtime`) are live on `crates.io` at the `v0.102.x` release version with green `docs.rs` builds and `cargo add svet` verified in a scratch directory; `https://svetengine.itch.io/svet` holds all four `butler` channels (`linux-x86_64`, `windows-x86_64`, `macos-aarch64`, `macos-x86_64`) populated with `dist/ITCH-PAGE.md` copy and `docs/images/` screenshots; and URLs plus publication notes are recorded in `docs/plans/logs/0206.md`.

## Data shapes

```toml
# illustrative: crates/svet/Cargo.toml (umbrella facade, in default-members)
[package]
name = "svet"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
homepage.workspace = true
readme.workspace = true
rust-version.workspace = true
documentation = "https://docs.rs/svet"
description = "Native Rust voxel engine: deterministic brick-map worlds, WGSL compute ray marching, physics and spatial audio"
keywords = ["voxel", "game-engine", "wgpu", "ray-marching", "physics"]
categories = ["game-engines", "rendering::engine", "simulation"]
exclude = ["tests/**"]

[features]
default = ["world", "sim", "entity", "physics", "assets", "audio", "net", "render", "app", "runtime"]
world = ["dep:svet-world"]
# ... one opt-out feature per core crate; opt-in `script-wasm = ["dep:svet-script-wasm"]` and `profiler = ["svet-runtime/profiler"]`
```

```text
# Topological publish order (scripts/publish-crates.sh)
1. svet-world  svet-app
2. svet-sim    svet-entity  svet-audio  svet-net
3. svet-assets svet-physics svet-script-wasm svet-render
4. svet-runtime
5. svet

# itch.io butler channels (scripts/publish-itch.sh, default SVET_ITCH_TARGET=svetengine/svet)
linux-x86_64   <- svet-tester-<ver>-linux-x86_64.tar.gz   (unpacked inner folder)
windows-x86_64 <- svet-tester-<ver>-windows-x86_64.zip    (unpacked inner folder)
macos-aarch64  <- svet-tester-<ver>-macos-aarch64.tar.gz  (unpacked inner folder)
macos-x86_64   <- svet-tester-<ver>-macos-x86_64.tar.gz   (unpacked inner folder)
```

## Budgets

- **No `docs/nfr.md` frame-time, VRAM, edit or RSS figure moves:** `crates/svet` is a zero-cost `pub use` re-export facade (`0` shaders, `0` runtime allocations), `script-wasm` stays non-default so `wasmtime` never enters `default-members` builds, and `Cargo.lock` keeps identical dependency versions.
- **`crates.io` `10 MiB` compressed `.crate` tarball cap:** Every `.crate` archive stays `< 4 MiB` compressed (`svet-audio` embeds `2.90 MiB` raw `sadie2_d2_48k.hrir`, `svet-render` `< 1.5 MiB` with `tests/**` excluded, all other 10 crates `< 500 KiB`), asserted by `scripts/publish-crates.sh --dry-run`.
- **`docs/nfr.md` §7 CI cheap gate:** `scripts/check-publish-hygiene.mjs` runs in `< 0.2 s` in pure Node without invoking `cargo`.

## Risks & open questions

- **`README.md` doctests compiled inside `svet-world` (`ReadmeDoctests`):** `crates/svet-world/src/lib.rs` includes `../../../README.md` under `#[cfg(doctest)]`, compiling every non-`ignore` `rust` fence in `README.md` against `svet_world` alone, while `crates/svet-app/tests/cpu/readme_example.rs` pins the `minimal_window.rs` marker span. Phase 2 keeps `README.md`'s compiled `rust` fence on `svet_world` (showing `svet` and `svet-world` in the `toml` dependency block) and places compiled `use svet::...` doctests in `crates/svet/src/lib.rs`.
- **`crates.io` sparse-index propagation delay and new-crate rate limits:** Initial publication of 12 new crates can hit `crates.io`'s burst creation rate limit or brief sparse-index lag between ranks. `scripts/publish-crates.sh --live` checks the sparse index before each crate (skipping already-published crates so a rate-limited or interrupted run resumes idempotently) and polls sparse-index visibility with bounded backoff before moving to dependent crates.
- **`docs.rs` offline Linux container builds:** `docs.rs` builds on `x86_64-unknown-linux-gnu` with network disabled. `wgpu`'s `static-dxc` (`mach-dxcompiler-rs` build-script download) is gated behind Windows MSVC only and is inert on Linux, so keeping `docs.rs` on its default `x86_64-unknown-linux-gnu` target builds all 12 crates cleanly offline.
- **`itch.io` nested directory trap on `.tar.gz` uploads:** Pushing a raw `.tar.gz` via `butler` uploads a single compressed file instead of a Wharf-patched runnable directory. `scripts/publish-itch.sh` unpacks each verified `release.yml` archive and pushes its inner payload folder directly so `itch.io` generates clean web `.zip` downloads, preserves Unix executable permissions, and delta-patches updates in the `itch.io` app.

## What this plan does NOT do

- Does not publish `crates/svet-dst`, Wasm test `guests/*`, or any `apps/*` crate (`flythrough`, `svet-editor`, `svet-tester`, `atoll`, `castle`, `flora`, `notre-dame`, `ruins`, `terrain`) to `crates.io`.
- Does not store `CARGO_REGISTRY_TOKEN` or `BUTLER_API_KEY` in GitHub Actions or auto-publish from `release.yml` on tag push ([ADR-0145](../../adrs/0145-crates-io-workspace-packaging-umbrella-crate-and-itch-butler-distribution.md) Alternative C).
- Does not freeze `0.x` public APIs or add Apple Developer ID notarization / Windows EV Authenticode signing ([ADR-0130](../../adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md)).

## What this removes

- Removes `"=X.Y.Z"` exact-pin requirements from published manifests in `[workspace.dependencies]` (replaced by `"X.Y.Z"` semver floors + `Cargo.lock` + `check-publish-hygiene.mjs`), removes `version` from `svet-dst` in `[workspace.dependencies]` and from workspace-internal `[dev-dependencies]` in published `crates/*`, and replaces the "not on crates.io yet; depend on git" instructions in `README.md` and `docs/consumer-guide.md`.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-27 | owner / orchestrator | 1, 3 | Pinned `[workspace.package]` `homepage = "https://svetengine.com"` (owner registered `svetengine.com` and `svetengine.org`) and linked `https://svetengine.com` in `dist/ITCH-PAGE.md` and `README.md`. |
| 2026-12-28 | owner / orchestrator | 3, 4 | Updated default `itch.io` target from `svet-voxel/svet` to `svetengine/svet` (`https://svetengine.itch.io/svet`, matching `svetengine.com` and `svetengine.org`) across `publish-itch.sh`, `dist/ITCH-PAGE.md` and `README.md`. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — semver caret manifests, dev-dependency cycle break and 11-crate packaging | dev | done |
| 2: `crates/svet` umbrella crate, topological `publish-crates.sh` and `check-publish-hygiene.mjs` CI gate | dev | done |
| 3: Idempotent `publish-itch.sh` (`butler push`) and `dist/ITCH-PAGE.md` showcase copy | dev | done |
| 4: Owner `crates.io` publication and `itch.io` project page launch | human | done |

### Notes

- Phase 1: `cargo package --workspace` in Cargo 1.97 visits `publish = false` `apps/*` crates (which use versionless workspace path deps like `atoll -> flora`), so `.crate` tarball verification passes the published library packages explicitly (and `scripts/publish-crates.sh` in Phase 2 does the same).

### Close triggers

- **Public API changed:** new `svet` umbrella facade crate (`crates/svet`) re-exporting `world`, `sim`, `entity`, `physics`, `assets`, `audio`, `net`, `render`, `app`, `runtime` behind default features and opt-in `script_wasm` / `profiler`
- **Budget readings:** all 12 `.crate` tarballs `< 4 MiB` compressed (max `svet-audio` `2.5 MiB`, `svet-render` `1.2 MiB`, `svet-world` `411 KiB`, `svet` `7 KiB`, all `< 10 MiB` `crates.io` cap); `check-publish-hygiene.mjs` `16.5 ms` (`< 200 ms`); `Cargo.lock` `0` external version changes
- **Tip check:** `scripts/lane.sh tip` exit 0 (`7/7` sole tests on lavapipe + `23/23` `ci-cheap.mjs` steps, `live/phase3-tip.log`) on Phase 3 tree
- **Outstanding `human` phases:** none

## Followups

- Optional offline generated crate API digest (`llms-full.txt`) and `CONTRIBUTING.md` onboarding guide in [`docs/backlog/tooling-and-process.md`](../../backlog/tooling-and-process.md).
