# Backlog: Tooling, tests and process

CI, cross-platform debugging, fuzzing, profiler and debug-view entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0221`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Shader call-graph switch, statement and nesting-depth budget in `gpu_shader_portability` (owner, 2026-12-31)

`v0.105.0` CI failed on both Windows DX12 (`0x8007000E` OOM after 6m15s) and macOS Metal (`CompilerError` code 2 after 28s) compiling `hit` while `gpu_shader_portability` stayed green, because `every_shader_stays_within_call_graph_inlining_budget` only caps expanded `loops <= 200` and `image_ops <= 176` — missing storage-buffer `brick_pool0..3` `switch` / statement blowups and nested-loop depth (`hit` jumped from `132 -> 201` switches, `8,404 -> 10,869` statements, loop depth `3 -> 4`, fixed in `f9c049959`). Extend `gpu_shader_portability.rs` to also budget call-graph-expanded `switch`es, statements (or storage loads) and loop nesting depth, and sweep the remaining secondary call-site duplicates (`store_glazed_vault_bounce`'s 5 unrolled `glazed_record_face` calls in `store_read.wgsl`, and eager `select(..., subvoxel_host_voxel(rec.p), rec.subvoxel != 0u)` in `composite.wgsl` and `sky_light.wgsl`).
**Pick up:** next tooling/shader hygiene chore or before any new shader module joins `HIT_MODULES` / `LIGHT_MODULES`.

## `llvmpipe` on CI is built from the pinned Mesa 26.2.6 tarball (2026-11-08)

`.github/actions/lavapipe` builds Mesa `26.2.6` by `sha256` to avoid Ubuntu runner Mesa `26.0.x` SIGSEGVs without unpinnable PPAs.
**Pick up:** remove the tarball build once GitHub's pinned runner image ships Mesa `>= 26.2.6` natively.

## The menu with a gamepad, in a window (2026-11-16)

Headless unit tests cover `gilrs` pad routing (`Plan 0080`, `ADR-0019`); one live Linux window sanity check with a physical controller (`Start`, `South`, D-pad repeat, `East`, `Select`) remains unrun.
**Pick up:** next window session with a gamepad plugged in.

## World-space debug lines, boxes and voxel highlights (2026-11-19)

A post-composite depth-tested line-segment pass in `svet-render` fed an app-owned segment list each frame to visualize chunk AABBs, cylinder sweeps, `CoarseGrid` / `WalkableMap` cells, light reaches and bake jobs (`M7` debug views).
**Pick up:** first M7 spatial debug-view plan.

## Coverage-guided fuzzing (`cargo-fuzz`) on decoders and boundaries (owner, 2026-12-20)

Audits (`2026-12-15-weekly.md`, `2026-12-17-deep-audit.md`) showed boundary/corrupt inputs slipping past happy-path unit tests. Add a `fuzz/` harness covering `LogFile::decode`, `Prefab::decode`, `svet_net::Message`, `.vox`/`.rig`/`.voxtext`/`MaterialFile` (`svet-assets`), `Hrtf::load` (`svet-audio`), `WorldLimits` fixed-point edits, and `svet-script-wasm` host calls; run time-boxed nocturnal fuzzing in `scripts/soak-night.sh` and replay pinned crash corpora in CI.
**Pick up:** before `svet-net` M9 networking or public `crates.io` release.

## Miri and ThreadSanitizer checks on `unsafe` and concurrent paths (owner, 2026-12-20)

Production `unsafe` is concentrated in a handful of audited sites (`bake/queue/batch_pool.rs`, `svet-script-wasm/src/host.rs`, `svet-runtime/src/profiler/alloc.rs`). Add a Miri test step covering those CPU paths and a weekly TSan pass in `scripts/soak-night.sh` over `svet-world` streaming and `svet-audio`'s lock-free ring buffers to catch UB and data races automatically.
**Pick up:** next tooling/soak hygiene chore.

## Verify first green macOS CI and release archive run on main (Plan 0175 close, 2026-12-21)

Verified green on `v0.104.0` (`ab4f12741`, `2026-12-30`): `ci.yml` (`52658738322`, `check (macos-latest)` passed in `49m 56s`) and `release.yml` (`52658737653`, `macos` job building and smoke-checking both `macos-aarch64` and Rosetta `macos-x86_64` archives + `cargo-about` notices and publishing GitHub Release `v0.104.0`, 5/5 jobs green). Remaining from [Plan 0175](../plans/done/0175-macos-metal-build-ci-and-tester-archive.md) Phase 4: log any physical-Mac `svet-tester` report zip when received.
**Pick up:** when a physical-Mac `svet-tester` report zip arrives.

## Native OS file dialogs, Wayland clipboard paste and `.vox` drag-and-drop in `svet-editor` (owner, 2026-12-21, updated 2026-12-22)

`svet-editor` builds `egui-winit` with `default-features = false` without its `"clipboard"` feature (so `Ctrl+V` cannot paste external paths into `Import .vox...` or Inspector fields on Wayland without switching windows), uses typed path inputs instead of OS file pickers (`Export trace.json` writes under `live/profiles/` since [Plan 0193](../plans/done/0193-profiler-timeline-viewport-replay-and-log-retention.md)), and misses Wayland/Hyprland file-manager `.vox` drops (`WindowEvent::DroppedFile` only fires on X11/XWayland). Enable Wayland/X11 clipboard paste in `egui-winit` (checking `cargo deny` for any new sub-crates), wire native OS file dialogs (`rfd` / `xdg-desktop-portal` on Linux, native pickers on Windows/macOS), and support Wayland `text/uri-list` `.vox` drops.
**Pick up:** ready now ([Plan 0171](../plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md) closed) on the next `svet-editor` UX polish plan.

## Headless asset, rig and op-log project doctor (`check` subcommand, owner, 2026-12-22)

From the `2026-12-22` `Arakuma-Studio/JasperEngine` teardown (`jasperengine-editor check --project`): a fast windowless lint command over `.vox`, `.rig`, `.voxtext`, material tables and saved op-logs that flags unreferenced or duplicate palette rows, out-of-range optical/physical material parameters, unreachable/overlapping rig sockets or degenerate clip keys, and stale format versions with structured JSON diagnostics for humans, CI and AI agents.
**Pick up:** alongside `svet-editor` asset browser work or before the first external consumer asset pipeline lock.

## Overnight soak baseline failures on lavapipe (`68fa7acf6` / `v0.104.0`, 2026-12-30)

The `2026-12-30` `v0.104.0` overnight soak (`68fa7acf6` in `~/Work/svet-soak-logs/2026-12-30.log`, `168/177` passed in `4,712.9 s`; baseline exclusion list for Mode 4 area soaks; full `file:line` triage in [`docs/reviews/2026-12-30-v0104-deep-audit.md`](../reviews/2026-12-30-v0104-deep-audit.md) §3.1) cleared `flythrough::gpu_far_field golden::far_field_goldens` (re-blessed in [Plan 0167](../plans/done/0167-endless-crystal-cave-and-hue-keeping-tone-map.md)), [Plan 0220](../plans/done/0220-small-residency-settle-device-lost-and-knob-cleanup.md) (`b724b3bae`, `2026-12-31`) cleared `flythrough::gpu_still settled_start_waits_for_full_residency_and_an_idle_queue` (`< 15 s` `r_full`-clamped pre-roll/settle) and `flythrough::gpu_path the_ruins_path_run_writes_its_report` (`Sealed::prune_capped` + `Store::rewindow_unit` active-ring `BakeQueue` pool sync), leaving 7 open red soak tests:
- `flythrough::cpu replay::a_stamp_and_a_collapse_replay_from_the_save` (`apps/flythrough/tests/cpu/replay.rs:455`, **newly observed at `68fa7acf6`**): tick 3 carve now detaches `region 12 1:1482` plus 7 cantilevered sub-brick slivers (`op 2 carved .. op 14 detached`) instead of `region 8 1:1248` (`op 1 detached`) after ragged boundary carving ([Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md)), `45 deg` cantilever shear ([Plan 0197](../plans/done/0197-structural-cantilever-shear-and-cascading-world-crush.md)) and `0`-support sub-brick island detachment ([Plan 0205](../plans/done/0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md)).
- `flythrough::gpu_far_field golden::far_field_default_golden` (`apps/flythrough/src/test_support/shared.rs:217`, recurred from `12-27`): `far_field_default.png` untouched since [Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md).
- `flythrough::gpu_far_field golden::the_hills_far_field_hits_every_level` (`apps/flythrough/tests/gpu_far_field/golden.rs:239`, **newly observed at `68fa7acf6`**): `hits by level [18024, 8805, 10928, 4271]` vs pinned `[18086, 8568, 10711, 4845]` from [Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md) before [Plans 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md)–[0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md).
- `flythrough::gpu_outdoor a_still_camera_keeps_its_history` (`apps/flythrough/tests/gpu_outdoor/bars.rs:293`, recurred from `12-27`): `canopy.rs:153` checks only `m == BARK`, misclassifying multi-bark trunk-collar pixels inside `pair.wgsl:469`'s `far_normal_weight < 1.0` zone as `Class::Floor`.
- `flythrough::gpu_outdoor flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (`apps/flythrough/tests/gpu_outdoor/flicker.rs:127`, recurred from `12-06..12-27`): [Plan 0218](../plans/done/0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md) landed bare `Frame::new` `VolumetricQuality::Off` + local edit-box froxel decay and verified `flicker.rs` runs `SkyState::aerial == false` (`0` froxel dispatches; `A dig 3` `D+1` `0.08%` vs `0.05%` post-`0188`/`0194`/`0199`/`0200` `Spawn::Forest` scene drift, routed to [Plan 0221](../plans/0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md) Phase 2).
- `flythrough::gpu_outdoor the_far_return_prints` (`apps/flythrough/tests/gpu_outdoor/far_return.rs:46`, recurred from `12-27`): `far 2.5 % of the display` vs `> 5.0 %` (`picks 78.59 %`; foreground `Spawn::Forest` trunk/crown occludes background).
- `flythrough::gpu_wobble the_defaults_hold_still_at_rest_and_the_far_holds` (`apps/flythrough/tests/gpu_wobble.rs:1511`, recurred from `12-06`, `12-20`, `12-27`): `fly 180: far +30 28.26 % <= 17.05 %; fly 20: far +30 30.48 % <= 17.79 %` ([Plan 0218](../plans/done/0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md) froze `still > 7.5` `froxel.wgsl` IGN strata to `100.0%` outdoor rest stability and verified `gpu_wobble.rs` runs `SkyState::aerial == false`, missing on disoccluding `Spawn::Forest` boulder/shrub rims; routed to [Plan 0221](../plans/0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md) Phase 2).
**Pick up:** remaining 7 claimed by [Plan 0221](../plans/0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md) ([Plans 0218](../plans/done/0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md) and [0220](../plans/done/0220-small-residency-settle-device-lost-and-knob-cleanup.md) closed `2026-12-31`; `docs/reviews/2026-12-30-v0104-deep-audit.md` §5); keep this standing exclusion list until all pass on lavapipe.


## Post-roster codebase-wide deep architectural, lean and end-to-end performance audit (owner, 2026-12-27)

Once all currently active M8/M10 plans in [`../plans/README.md`](../plans/README.md) close (following the model of [`../reviews/2026-12-25-weekly.md`](../reviews/2026-12-25-weekly.md) that spawned lean Plans `0189`–`0191`), run a fresh-session, isolated-worktree codebase-wide review and benchmark sweep across two pillars: (1) **Architectural, lean & anti-pattern audit** — `scripts/loc.mjs` growth, god-modules approaching `1,200` lines, unread/unpicked knobs & flags, crate-boundary and [`../references/anti-patterns.md`](../references/anti-patterns.md) compliance, frame-path allocations/locks, and determinism/safety invariants; and (2) **Full end-to-end performance & memory sweep** — settled + `32x` (`96 m/s`) turbo-flight + active physics/weather/volumetrics frame-time (`Floor` & `Rich` 1080p RTX 3080 + 6 GB discrete baseline VRAM probes), WGSL VGPR/occupancy stats, startup/pipeline compile times, and `World` + `BakeQueue` peak RSS across every flagship scene (`notre-dame`, `nepal`, `beach`, `mountains`, `ruins`, `castle`, `outdoor`, `crystals`), writing `docs/reviews/<date>-post-m10-audit.md` and concrete lean/optimization plans.
**Pick up:** the `v0.104.0` deep audit completed in [`2026-12-30-v0104-deep-audit.md`](../reviews/2026-12-30-v0104-deep-audit.md) (spawning Plans `0218`–`0221`; `0218` and `0220` closed `2026-12-31`); run the next post-roster audit and full RTX/VRAM/RSS/startup benchmark sweep once the active plans in `docs/plans/README.md` finish.
