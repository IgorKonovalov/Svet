# Backlog: Tooling, tests and process

CI, cross-platform debugging, `svet-dst`, profiler and debug-view entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0198`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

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

## Publish core crates to `crates.io` and `docs.rs` (owner, 2026-12-19, updated 2026-12-26)

Workspace crates are git-only today, leaving Svet invisible on `crates.io`, `docs.rs`, `lib.rs` and `arewegameyet.rs` and leaving the `svet` / `svet-*` namespace unreserved. Per owner (`2026-12-26`), `0.x` alpha breaking changes are acceptable, so publication does not wait on an API freeze. Clear the four packaging blockers in a 1-day ADR + plan: (1) relax `"=X.Y.Z"` exact pins on public library `[dependencies]` (`wgpu`, `winit`, `glam`, `bytemuck`, `cpal`) to semver caret ranges while keeping `Cargo.lock` + `cargo deny` exact in-repo; (2) break the `svet-render` -> `svet-dst` and self-referential `[dev-dependencies]` cycle so `cargo package --verify` passes in topological order (`svet-world` through `svet-runtime`/`svet-script-wasm` + optional `svet` umbrella); (3) set `publish = false` on `apps/*`, `svet-dst` and Wasm guests with `exclude` rules (`tests/golden/**`, `< 10 MiB` tarball check incl. `svet-audio` HRIR); and (4) add `readme`, `keywords`, `categories` and `package.metadata.docs.rs` flags.
**Pick up:** ripe anytime in `0.x` alpha (e.g. right after `0201`–`0202` and `0194`–`0197`, or earlier to reserve `svet` / `svet-*` on `crates.io`).

## Contributor onboarding: `CONTRIBUTING.md`, Discussions and starter issues (owner, 2026-12-19)

Root `README.md` currently lists no community channel or contribution guide for external visitors. Add a concise `CONTRIBUTING.md` (prerequisites, `scripts/ci-cheap.mjs`, conventional commits, crate ownership), link GitHub Discussions or Discord from `README.md`, and maintain a small set of self-contained starter issues.
**Pick up:** ready now, ahead of the next public video devlog or `crates.io` push.

## Coverage-guided fuzzing (`cargo-fuzz`) on decoders and boundaries (owner, 2026-12-20)

Audits (`2026-12-15-weekly.md`, `2026-12-17-deep-audit.md`) showed boundary/corrupt inputs slipping past happy-path unit tests. Add a `fuzz/` harness covering `LogFile::decode`, `Prefab::decode`, `svet_net::Message`, `.vox`/`.rig`/`.voxtext`/`MaterialFile` (`svet-assets`), `Hrtf::load` (`svet-audio`), `WorldLimits` fixed-point edits, and `svet-script-wasm` host calls; run time-boxed nocturnal fuzzing in `scripts/soak-night.sh` and replay pinned crash corpora in CI.
**Pick up:** before `svet-net` M9 networking or public `crates.io` release.

## Miri and ThreadSanitizer checks on `unsafe` and concurrent paths (owner, 2026-12-20)

Production `unsafe` is concentrated in a handful of audited sites (`bake/queue/batch_pool.rs`, `svet-script-wasm/src/host.rs`, `svet-runtime/src/profiler/alloc.rs`). Add a Miri test step covering those CPU paths and a weekly TSan pass in `scripts/soak-night.sh` over `svet-world` streaming and `svet-audio`'s lock-free ring buffers to catch UB and data races automatically.
**Pick up:** next tooling/soak hygiene chore.

## Verify first green macOS CI and release archive run on main (Plan 0175 close, 2026-12-21)

[Plan 0175](../plans/done/0175-macos-metal-build-ci-and-tester-archive.md) closed with Phase 4 deferred by the owner; still unchecked live as of `2026-12-25` (`v0.99.0`/`v0.100.0` tagged). Verify the `ci.yml` (`macos-latest`) and `release.yml` (`macos-aarch64` + `macos-x86_64`) GitHub Actions runs (`cargo-about` notices across all four targets, `otool -l` `minos 13.0`, Rosetta `x86_64` smoke check, populated macOS `system.json`), record job wall times in [`docs/plans/logs/0175.md`](../plans/logs/0175.md) and `docs/nfr.md` §7, and log any physical-Mac report zip when received.
**Pick up:** next live macOS CI / physical-Mac verification pass.

## Native OS file dialogs, Wayland clipboard paste and `.vox` drag-and-drop in `svet-editor` (owner, 2026-12-21, updated 2026-12-22)

`svet-editor` builds `egui-winit` with `default-features = false` without its `"clipboard"` feature (so `Ctrl+V` cannot paste external paths into `Import .vox...` or Inspector fields on Wayland without switching windows), uses typed path inputs instead of OS file pickers (`Export trace.json` writes under `live/profiles/` since [Plan 0193](../plans/done/0193-profiler-timeline-viewport-replay-and-log-retention.md)), and misses Wayland/Hyprland file-manager `.vox` drops (`WindowEvent::DroppedFile` only fires on X11/XWayland). Enable Wayland/X11 clipboard paste in `egui-winit` (checking `cargo deny` for any new sub-crates), wire native OS file dialogs (`rfd` / `xdg-desktop-portal` on Linux, native pickers on Windows/macOS), and support Wayland `text/uri-list` `.vox` drops.
**Pick up:** ready now ([Plan 0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md) closed) on the next `svet-editor` UX polish plan.

## Headless asset, rig and op-log project doctor (`check` subcommand, owner, 2026-12-22)

From the `2026-12-22` `Arakuma-Studio/JasperEngine` teardown (`jasperengine-editor check --project`): a fast windowless lint command over `.vox`, `.rig`, `.voxtext`, material tables and saved op-logs that flags unreferenced or duplicate palette rows, out-of-range optical/physical material parameters, unreachable/overlapping rig sockets or degenerate clip keys, and stale format versions with structured JSON diagnostics for humans, CI and AI agents.
**Pick up:** alongside `svet-editor` asset browser work or before the first external consumer asset pipeline lock.

## Offline generated crate API digest and `llms-full.txt` (owner, 2026-12-23)

From the `2026-12-23` `georgevibing/raysynapse` teardown (`tools/digest.mjs`, `docs/api/index.md`, `llms-full.txt`): generate compact (~40–200 line) per-crate public API digests directly from `crates/*/src/` (or `rustdoc` JSON) alongside `docs/consumer-guide.md`'s CI-compiled recipes, plus a single concatenated `llms-full.txt` / offline lookup index so external humans and AI agents building games on `svet` can read every public type and method without scanning multi-thousand-line crates.
**Pick up:** alongside the `crates.io` / `docs.rs` publish pass or public documentation site.

## Sunday weekly soak baseline failures on lavapipe (`e951b1c4`, 2026-12-27)

The `2026-12-27` Sunday weekly soak (`e951b1c4` in `~/Work/svet-soak-logs/2026-12-27.log`, `161/169` passed in `6095.4 s`; baseline exclusion list for Mode 4 area soaks after the three `2026-12-20` `02ce173b` failures had re-verified `3/3` green at `fdafa4f8` on `2026-12-25`) left 8 red soak tests (2 recurred from prior Sunday soaks, 2 recurred from `2026-12-16` after passing on `2026-12-20`, and 4 newly observed at `e951b1c4`):
- `flythrough::cpu castle::the_castle_stands_in_the_hall_with_its_gate_facing_the_spawn` (`apps/flythrough/tests/cpu/castle.rs:106`, **newly observed at `e951b1c4`**): `left: 36, right: 5` at `[202, 152, 42]` (10 voxels inside the curtain wall, now rubble core `36` rather than outer ashlar stone `5` + updated `STONE` count after [Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md)).
- `flythrough::gpu_far_field golden::far_field_default_golden` (`apps/flythrough/src/test_support/shared.rs:217`, **newly observed at `e951b1c4`** after passing `12-20`; previously red `12-16`): `far_field_default.png: 0.1354 % of pixels differ` (`> 2/255`; soak golden unrefreshed after [Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md) and [Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md)).
- `flythrough::gpu_far_field golden::far_field_goldens` (`apps/flythrough/src/test_support/shared.rs:217`, **newly observed at `e951b1c4`** after passing `12-20`; previously red `12-16`): `far_field.png: 0.2865 % of pixels differ` (`> 2/255`; soak golden unrefreshed after Plans `0188` and `0180`).
- `flythrough::gpu_outdoor a_still_camera_keeps_its_history` (`apps/flythrough/tests/gpu_outdoor/bars.rs:293`, **newly observed at `e951b1c4`**): `floor: 8.895 %` against `<= 1.0 %` (`age < 32` across `4924` floor px, trunks `73.221 %` of `5213` px, `0.0` rejections/frame in `10,180` still forest after Plans `0188` and `0180`).
- `flythrough::gpu_outdoor flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (`apps/flythrough/tests/gpu_outdoor/flicker.rs:127`, **recurred from `12-06` / `12-13` / `12-16` / `12-20` Sunday soaks**): `B: the hole whitens over 8 levels before its light lands: 0.81 % against 0.40 %` (sequence `A` held `0.00 %`).
- `flythrough::gpu_outdoor the_far_return_prints` (`apps/flythrough/tests/gpu_outdoor/far_return.rs:46`, **newly observed at `e951b1c4`**): `far 3.6 % of the display` against `> 5.0 %` (`picks 80.29 %`; denser [Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md) conifer crowns occlude more of the 3x3x2 seed-1 forest background).
- `flythrough::gpu_still settled_start_waits_for_full_residency_and_an_idle_queue` (`apps/flythrough/tests/gpu_still.rs:162`, **newly observed at `e951b1c4`**): `--residency 2,2 --settled-start` hit the `120 s` pre-roll cap (`25` chunks baked) and exited with `settled start: not settled, nothing moved for 30 s` (`33 full, 0 lod chunks, 0 jobs, 25 to refine`; related to [`Small residencies`](performance-and-frame.md#small-residencies---residency-34-hang-and-23--46-pre-roll-cap-2026-11-20)).
- `flythrough::gpu_wobble the_defaults_hold_still_at_rest_and_the_far_holds` (`apps/flythrough/tests/gpu_wobble.rs:1511`, **recurred from `12-06` and `12-20` Sunday soaks**): `fly 180: the stop +0 near at rest 2.46 % against 2.05 %; fly 180: far +30 at rest 21.80 % against 15.05 % + 2` (`fly 20` passed at `1.32 %` and `17.54 % <= 15.79 % + 2`).
**Pick up:** soak-hygiene / golden-rebless chore between lane waves (and alongside [`Small residencies`](performance-and-frame.md#small-residencies---residency-34-hang-and-23--46-pre-roll-cap-2026-11-20) and light-stability follow-ups).


## Post-roster codebase-wide deep architectural, lean and end-to-end performance audit (owner, 2026-12-27)

Once all currently active M8/M10 plans in [`../plans/README.md`](../plans/README.md) close (following the model of [`../reviews/2026-12-25-weekly.md`](../reviews/2026-12-25-weekly.md) that spawned lean Plans `0189`–`0191`), run a fresh-session, isolated-worktree codebase-wide review and benchmark sweep across two pillars: (1) **Architectural, lean & anti-pattern audit** — `scripts/loc.mjs` growth, god-modules approaching `1,200` lines, unread/unpicked knobs & flags, crate-boundary and [`../references/anti-patterns.md`](../references/anti-patterns.md) compliance, frame-path allocations/locks, and determinism/safety invariants; and (2) **Full end-to-end performance & memory sweep** — settled + `32x` (`96 m/s`) turbo-flight + active physics/weather/volumetrics frame-time (`Floor` & `Rich` 1080p RTX 3080 + 6 GB discrete baseline VRAM probes), WGSL VGPR/occupancy stats, startup/pipeline compile times, and `World` + `BakeQueue` peak RSS across every flagship scene (`notre-dame`, `nepal`, `beach`, `mountains`, `ruins`, `castle`, `outdoor`, `crystals`), writing `docs/reviews/<date>-post-m10-audit.md` and concrete lean/optimization plans.
**Pick up:** immediately after the active 19-plan roster in `docs/plans/README.md` finishes, ahead of the milestone release tag and `crates.io` publication.
