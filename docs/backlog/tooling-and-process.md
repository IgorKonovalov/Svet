# Backlog: Tooling, tests and process

CI, cross-platform debugging, `svet-dst`, profiler and debug-view entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0073`, `0090`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Residual CLI topic split and app-dependency edges (2026-12-02, updated 2026-12-19)

Plan 0152 decoupled `svet-editor` from `flythrough` and renamed/split `svet-render` frame internals. Left from `2026-12-02-codebase-health.md` §2: splitting `apps/flythrough/src/cli/{mod,flags}.rs` cleanly by topic, removing `svet-script-wasm`'s dev-dependency on app crate `flythrough-logic` (using a minimal guest fixture), and narrowing `svet-tester` so it does not link the entire `flythrough` rlib just for scene metadata.
**Pick up:** next idle chore or CLI refactor after [Plan 0158](../plans/done/0158-settings-split-and-expired-arm-removal.md) finishes deleting flags ([Plan 0168](../plans/done/0168-dead-rigs-walker-and-doc-gate-cleanup.md) closed 2026-12-19).

## `llvmpipe` on CI is built from the pinned Mesa 26.2.6 tarball (2026-11-08)

`.github/actions/lavapipe` builds Mesa `26.2.6` by `sha256` to avoid Ubuntu runner Mesa `26.0.x` SIGSEGVs without unpinnable PPAs.
**Pick up:** remove the tarball build once GitHub's pinned runner image ships Mesa `>= 26.2.6` natively.

## Run-to-run RTX pixel variance and wall-paced headless pre-roll (2026-11-26)

Hardware GPU runs depart by ~100 pixels across sessions, and boxed wall-time pre-rolls vary slightly under heavy CPU load unless `--pre-roll-stepped` (or `--take`, [Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md)) is passed.
**Pick up:** only if an RTX check or non-`--take` still loop becomes flaky.

## Windows draws 2–3x darker than Linux on the laptop display (2026-11-15)

`chore-surface-format` verified `Bgra8Unorm` and exact sRGB encode on both OSes, pointing at Windows HDR-on-SDR display brightness or AMD Vari-Bright on the iGPU panel.
**Pick up:** compare raw PNG pixel bytes from identical poses on Windows and Linux at the owner's next Windows boot.

## The menu with a gamepad, in a window (2026-11-16)

Headless unit tests cover `gilrs` pad routing (`Plan 0080`, `ADR-0019`); one live Linux window sanity check with a physical controller (`Start`, `South`, D-pad repeat, `East`, `Select`) remains unrun.
**Pick up:** next window session with a gamepad plugged in.

## The `F9` steps view drops the window to ~14 fps (2026-11-21)

Enabling the `COUNT_STEPS` (`F9`) debug view on RTX dropped frame rate to ~14 fps (`logs/0098.md`), triggering Wayland compositor unresponsiveness warnings.
**Pick up:** profile `Marcher`'s `COUNT_STEPS` atomic/counter overhead when working on M7 debug views.

## Forest dig at depth checked on RTX alone (2026-11-27)

Full-res streamed forest dig-at-depth (`Plan 0105`) was too heavy for debug lavapipe (`25.5 min`), leaving synthetic shaft/hole tests on CI lavapipe and full forest depth digs as manual RTX checks.
**Pick up:** check whether post-0147 `PipelineCache` + quarter-res (`160x90`) lets a compact forest depth-dig test run inside `soak` (`< 60 s`) after [Plan 0165](../plans/done/0165-fresh-hole-dig-landing-and-bake-parity.md).

## `svet-dst`'s storm shrink fails under heavy parallel load (Plan 0129 close, 2026-12-05)

`storm::a_feed_that_skips_the_eviction_is_caught_and_shrunk_to_a_file` passed 3/3 standalone but failed 2/3 times under load 16–19 (`pull` vs `shadow` mismatch on shrunk replay), implying a thread-timing read inside the storm scenario's step driver.
**Pick up:** before the next `svet-dst` or `svet-net` M9 plan.

## Per-job reserve-to-retire profiler spans (2026-11-19)

Record `job_id`, `reserve_frame` and `retire_frame` spans across streaming and bake workers in `svet_runtime::profiler` (plus a late-retired jobs/s HUD counter) to separate queue wait time from worker execution time.
**Pick up:** when diagnosing streaming or bake tail latency.

## World-space debug lines, boxes and voxel highlights (2026-11-19)

A post-composite depth-tested line-segment pass in `svet-render` fed an app-owned segment list each frame to visualize chunk AABBs, cylinder sweeps, `CoarseGrid` / `WalkableMap` cells, light reaches and bake jobs (`M7` debug views).
**Pick up:** first M7 spatial debug-view plan.

## Typed protocol command line in the bare `flythrough` window (2026-12-02, 2026-12-12)

`svet-editor` already provides the `svet-inspect` console (`Plan 0138`); bare `flythrough` kept its `Tab` overlay palette (`window 0138a`) without `winit` `KeyEvent::text` argument entry (`set time 21:00`).
**Pick up:** if the owner wants slash/protocol typing inside bare `flythrough` without opening `svet-editor`.

## Publish core crates to `crates.io` and `docs.rs` (owner, 2026-12-19)

Workspace crates are git-only today, leaving Svet invisible on `crates.io`, `docs.rs`, `lib.rs` and `arewegameyet.rs`. Add package metadata (`description`, `repository`, `readme`, `keywords`, `categories`), verify `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` and `cargo publish --dry-run` in topological order (`svet-world` through `svet-render`, `svet-app`, `svet-runtime`), and cut the first published `0.x` release once the `v0.99.0` API stabilizes.
**Pick up:** after [Plan 0157](../plans/done/0157-readme-redesign-and-post-polish-still-refresh.md) (`v0.99.0`) and [Plan 0158](../plans/done/0158-settings-split-and-expired-arm-removal.md) (settings split) land.

## Contributor onboarding: `CONTRIBUTING.md`, Discussions and starter issues (owner, 2026-12-19)

Root `README.md` currently lists no community channel or contribution guide for external visitors. Add a concise `CONTRIBUTING.md` (prerequisites, `scripts/ci-cheap.mjs`, conventional commits, crate ownership), link GitHub Discussions or Discord from `README.md`, and maintain a small set of self-contained starter issues.
**Pick up:** alongside [Plan 0157](../plans/done/0157-readme-redesign-and-post-polish-still-refresh.md) or before the first public video devlog push.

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

## Deduplicate `CLIP_UNIFORM_BIT` and prune unused `svet_render::internals` exports (owner, 2026-12-20)

`CLIP_UNIFORM_BIT` is defined separately in `far_field.wgsl` and `far_raster.wgsl` instead of coming from the shared prelude, and `svet_render::internals` carries a broad set of white-box re-exports whose external callers have shrunk after recent cleanups. Move `CLIP_UNIFORM_BIT` into the shared prelude and sweep unreferenced `internals` re-exports.
**Pick up:** alongside [Plan 0158](../plans/done/0158-settings-split-and-expired-arm-removal.md) or the next lean-review chore.

## Verify first green macOS CI and release archive run on main (Plan 0175 close, 2026-12-21)

[Plan 0175](../plans/done/0175-macos-metal-build-ci-and-tester-archive.md) closed with Phase 4 deferred by the owner to the next `main` push / `v0.99.0` release. Check the first `ci.yml` (`macos-latest`) and `release.yml` (`macos-aarch64` + `macos-x86_64`) runs on GitHub Actions (`cargo-about` notices across all four targets, `otool -l` `minos 13.0`, Rosetta `x86_64` smoke check, populated macOS `system.json`), record job wall times in [`docs/plans/logs/0175.md`](../plans/logs/0175.md) and `docs/nfr.md` §7, and log any physical-Mac report zip when received.
**Pick up:** on the next `main` push and `v0.99.0` release run.

## Native OS file dialogs, Wayland clipboard paste and `.vox` drag-and-drop in `svet-editor` (owner, 2026-12-21, updated 2026-12-22)

`svet-editor` currently writes `Export trace.json` into a fixed `profile-<secs>/` directory, builds `egui-winit` with `default-features = false` without its `"clipboard"` feature (so `Ctrl+V` cannot paste external paths into `Import .vox...` or Inspector fields on Wayland without switching windows), and misses Wayland/Hyprland file-manager `.vox` drops (`WindowEvent::DroppedFile` only fires on X11/XWayland). Enable Wayland/X11 clipboard paste in `egui-winit` (checking `cargo deny` for any new sub-crates), wire native OS file dialogs (`rfd` / `xdg-desktop-portal` on Linux, native pickers on Windows/macOS), and support Wayland `text/uri-list` `.vox` drops.
**Pick up:** next `svet-editor` UX polish plan (after Plan 0171).

## Profiler timeline viewport replay (owner, 2026-12-21)

Scrubbing across a recorded `Profiler` session currently inspects CPU/GPU timings and scopes without showing what the 3D viewport rendered on that frame. Evaluate two approaches and plan the winner: (a) low-res per-frame filmstrip thumbnails captured into a bounded ring while recording, versus (b) deterministic camera pose + op-log replay into the live viewport when scrubbing frozen frames.
**Pick up:** next `svet-editor` profiler / inspection plan when frame-to-visual spike attribution is needed.

## Two remaining `2026-12-20` weekly soak failures on lavapipe (`02ce173b`, 2026-12-21)

The `2026-12-20` Sunday weekly soak (`02ce173b` in `~/Work/svet-soak-logs/2026-12-20.log`, `171/174` passed; `castle_sun_nave_golden` since refreshed by Plans 0155/0176) left two red lavapipe tests:
- `flythrough::gpu_outdoor flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (`apps/flythrough/tests/gpu_outdoor/flicker.rs:137`): `A dig 1` ring black-over-4-levels at `D+0` read `1.19 %` against `1.15 %` (`+0.04` pp; digs 2 and 3 read `0.00 %` and `0.01 %`).
- `flythrough::gpu_wobble the_defaults_hold_still_at_rest_and_the_far_holds` (`apps/flythrough/tests/gpu_wobble.rs:1589`): near pairs held (`0.01 % <= 2.5 %`), while `far +30` at rest read `20.91 %` vs `15.05 % + 2` (`fly 180`) and `18.66 %` vs `15.79 % + 2` (`fly 20`) after Plans 0156/0159 moved far shading.
**Pick up:** next light-stability or soak-hygiene pass (or alongside [Plan 0090](../plans/0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md)).

## Headless asset, rig and op-log project doctor (`check` subcommand, owner, 2026-12-22)

From the `2026-12-22` `Arakuma-Studio/JasperEngine` teardown (`jasperengine-editor check --project`): a fast windowless lint command over `.vox`, `.rig`, `.voxtext`, material tables and saved op-logs that flags unreferenced or duplicate palette rows, out-of-range optical/physical material parameters, unreachable/overlapping rig sockets or degenerate clip keys, and stale format versions with structured JSON diagnostics for humans, CI and AI agents.
**Pick up:** alongside `svet-editor` asset browser work or before the first external consumer asset pipeline lock.

## Offline generated crate API digest and `llms-full.txt` (owner, 2026-12-23)

From the `2026-12-23` `georgevibing/raysynapse` teardown (`tools/digest.mjs`, `docs/api/index.md`, `llms-full.txt`): generate compact (~40–200 line) per-crate public API digests directly from `crates/*/src/` (or `rustdoc` JSON) alongside `docs/consumer-guide.md`'s CI-compiled recipes, plus a single concatenated `llms-full.txt` / offline lookup index so external humans and AI agents building games on `svet` can read every public type and method without scanning multi-thousand-line crates.
**Pick up:** alongside the `crates.io` / `docs.rs` publish pass or public documentation site.
