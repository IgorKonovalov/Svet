# Backlog: Tooling, tests and process

CI, cross-platform debugging, `svet-dst`, profiler and debug-view entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0073`, `0186`, `0189`, `0190`, `0193`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Residual CLI topic split and `svet-script-wasm` test-guest decoupling (2026-12-02, updated 2026-12-25)

Plan 0152 decoupled `svet-editor` from `flythrough` and [Plan 0189](../plans/done/0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md) decouples `svet-tester` from `flythrough`. Left from `2026-12-02-codebase-health.md` §2: splitting `apps/flythrough/src/cli/{mod,flags}.rs` cleanly by topic below `900` lines and replacing `svet-script-wasm`'s dev-dependency on app crate `flythrough-logic` with a minimal standalone guest fixture under `crates/svet-script-wasm/guests/`.
**Pick up:** after [Plan 0189](../plans/done/0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md) merges.

## `llvmpipe` on CI is built from the pinned Mesa 26.2.6 tarball (2026-11-08)

`.github/actions/lavapipe` builds Mesa `26.2.6` by `sha256` to avoid Ubuntu runner Mesa `26.0.x` SIGSEGVs without unpinnable PPAs.
**Pick up:** remove the tarball build once GitHub's pinned runner image ships Mesa `>= 26.2.6` natively.

## Windows draws 2–3x darker than Linux on the laptop display (2026-11-15)

`chore-surface-format` verified `Bgra8Unorm` and exact sRGB encode on both OSes, pointing at Windows HDR-on-SDR display brightness or AMD Vari-Bright on the iGPU panel.
**Pick up:** compare raw PNG pixel bytes from identical poses on Windows and Linux at the owner's next Windows boot.

## The menu with a gamepad, in a window (2026-11-16)

Headless unit tests cover `gilrs` pad routing (`Plan 0080`, `ADR-0019`); one live Linux window sanity check with a physical controller (`Start`, `South`, D-pad repeat, `East`, `Select`) remains unrun.
**Pick up:** next window session with a gamepad plugged in.

## `svet-dst`'s storm shrink fails under heavy parallel load (Plan 0129 close, 2026-12-05)

`storm::a_feed_that_skips_the_eviction_is_caught_and_shrunk_to_a_file` passed 3/3 standalone but failed 2/3 times under load 16–19 (`pull` vs `shadow` mismatch on shrunk replay), implying a thread-timing read inside the storm scenario's step driver.
**Pick up:** before the next `svet-dst` or `svet-net` M9 plan.

## World-space debug lines, boxes and voxel highlights (2026-11-19)

A post-composite depth-tested line-segment pass in `svet-render` fed an app-owned segment list each frame to visualize chunk AABBs, cylinder sweeps, `CoarseGrid` / `WalkableMap` cells, light reaches and bake jobs (`M7` debug views).
**Pick up:** first M7 spatial debug-view plan.

## Publish core crates to `crates.io` and `docs.rs` (owner, 2026-12-19)

Workspace crates are git-only today, leaving Svet invisible on `crates.io`, `docs.rs`, `lib.rs` and `arewegameyet.rs`. Add package metadata (`description`, `repository`, `readme`, `keywords`, `categories`), verify `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` and `cargo publish --dry-run` in topological order (`svet-world` through `svet-render`, `svet-app`, `svet-runtime`), and cut the first published `0.x` release once the post-`v0.100.0` API stabilizes.
**Pick up:** ready now ([Plan 0157](../plans/done/0157-readme-redesign-and-post-polish-still-refresh.md) and [Plan 0158](../plans/done/0158-settings-split-and-expired-arm-removal.md) closed).

## Contributor onboarding: `CONTRIBUTING.md`, Discussions and starter issues (owner, 2026-12-19)

Root `README.md` currently lists no community channel or contribution guide for external visitors. Add a concise `CONTRIBUTING.md` (prerequisites, `scripts/ci-cheap.mjs`, conventional commits, crate ownership), link GitHub Discussions or Discord from `README.md`, and maintain a small set of self-contained starter issues.
**Pick up:** ready now, ahead of the next public video devlog or `crates.io` push.

## Coverage-guided fuzzing (`cargo-fuzz`) on decoders and boundaries (owner, 2026-12-20)

Audits (`2026-12-15-weekly.md`, `2026-12-17-deep-audit.md`) showed boundary/corrupt inputs slipping past happy-path unit tests. Add a `fuzz/` harness covering `LogFile::decode`, `Prefab::decode`, `svet_net::Message`, `.vox`/`.rig`/`.voxtext`/`MaterialFile` (`svet-assets`), `Hrtf::load` (`svet-audio`), `WorldLimits` fixed-point edits, and `svet-script-wasm` host calls; run time-boxed nocturnal fuzzing in `scripts/soak-night.sh` and replay pinned crash corpora in CI.
**Pick up:** before `svet-net` M9 networking or public `crates.io` release.

## Miri and ThreadSanitizer checks on `unsafe` and concurrent paths (owner, 2026-12-20)

Production `unsafe` is concentrated in a handful of audited sites (`bake/queue/batch_pool.rs`, `svet-script-wasm/src/host.rs`, `svet-runtime/src/profiler/alloc.rs`). Add a Miri test step covering those CPU paths and a weekly TSan pass in `scripts/soak-night.sh` over `svet-world` streaming and `svet-audio`'s lock-free ring buffers to catch UB and data races automatically.
**Pick up:** next tooling/soak hygiene chore.

## Workspace-wide `cargo doc -D warnings` gate in CI (owner, 2026-12-20)

`.github/workflows/ci.yml` currently runs `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` on `svet-render` alone, leaving broken intra-doc links unchecked in the other ten engine crates. Widen the CI step to every library crate under `crates/`.
**Pick up:** quick CI chore, ahead of the `crates.io` / `docs.rs` publish pass.

## Enforce `clippy::allow_attributes_without_reason` workspace-wide (owner, 2026-12-20)

Many of the workspace's `#[allow(...)]` attributes carry no `reason = "..."` string. Enable `allow_attributes_without_reason = "deny"` under `[workspace.lints.clippy]` in `Cargo.toml` and annotate or remove existing suppressions so stale lint overrides stay visible.
**Pick up:** quick zero-knob code-hygiene chore.

## Verify first green macOS CI and release archive run on main (Plan 0175 close, 2026-12-21)

[Plan 0175](../plans/done/0175-macos-metal-build-ci-and-tester-archive.md) closed with Phase 4 deferred by the owner; still unchecked live as of `2026-12-25` (`v0.99.0`/`v0.100.0` tagged). Verify the `ci.yml` (`macos-latest`) and `release.yml` (`macos-aarch64` + `macos-x86_64`) GitHub Actions runs (`cargo-about` notices across all four targets, `otool -l` `minos 13.0`, Rosetta `x86_64` smoke check, populated macOS `system.json`), record job wall times in [`docs/plans/logs/0175.md`](../plans/logs/0175.md) and `docs/nfr.md` §7, and log any physical-Mac report zip when received.
**Pick up:** next live macOS CI / physical-Mac verification pass.

## Native OS file dialogs, Wayland clipboard paste and `.vox` drag-and-drop in `svet-editor` (owner, 2026-12-21, updated 2026-12-22)

`svet-editor` builds `egui-winit` with `default-features = false` without its `"clipboard"` feature (so `Ctrl+V` cannot paste external paths into `Import .vox...` or Inspector fields on Wayland without switching windows), uses typed path inputs instead of OS file pickers (`Export trace.json` directory layout moves to `live/profiles/` in [Plan 0193](../plans/0193-profiler-timeline-viewport-replay-and-log-retention.md)), and misses Wayland/Hyprland file-manager `.vox` drops (`WindowEvent::DroppedFile` only fires on X11/XWayland). Enable Wayland/X11 clipboard paste in `egui-winit` (checking `cargo deny` for any new sub-crates), wire native OS file dialogs (`rfd` / `xdg-desktop-portal` on Linux, native pickers on Windows/macOS), and support Wayland `text/uri-list` `.vox` drops.
**Pick up:** ready now ([Plan 0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md) closed) on the next `svet-editor` UX polish plan.

## Headless asset, rig and op-log project doctor (`check` subcommand, owner, 2026-12-22)

From the `2026-12-22` `Arakuma-Studio/JasperEngine` teardown (`jasperengine-editor check --project`): a fast windowless lint command over `.vox`, `.rig`, `.voxtext`, material tables and saved op-logs that flags unreferenced or duplicate palette rows, out-of-range optical/physical material parameters, unreachable/overlapping rig sockets or degenerate clip keys, and stale format versions with structured JSON diagnostics for humans, CI and AI agents.
**Pick up:** alongside `svet-editor` asset browser work or before the first external consumer asset pipeline lock.

## Offline generated crate API digest and `llms-full.txt` (owner, 2026-12-23)

From the `2026-12-23` `georgevibing/raysynapse` teardown (`tools/digest.mjs`, `docs/api/index.md`, `llms-full.txt`): generate compact (~40–200 line) per-crate public API digests directly from `crates/*/src/` (or `rustdoc` JSON) alongside `docs/consumer-guide.md`'s CI-compiled recipes, plus a single concatenated `llms-full.txt` / offline lookup index so external humans and AI agents building games on `svet` can read every public type and method without scanning multi-thousand-line crates.
**Pick up:** alongside the `crates.io` / `docs.rs` publish pass or public documentation site.
