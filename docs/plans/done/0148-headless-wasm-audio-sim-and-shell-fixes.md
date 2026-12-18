# 0148: Headless, Wasm, audio, sim and shell fixes

> **Status:** done (2026-12-18)
> **Created:** 2026-12-17
> **Milestone:** M1 to M8 core correctness and safety in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0006, ADR-0010, ADR-0028, ADR-0062, ADR-0073, ADR-0115
> **Runs:** Wave 1 after Plan 0145 merges (Plan 0145 Phase 6 splits `crates/svet-world/src/stream/mod.rs` under 1,200 lines); beside Plan 0147, CPU-only (zero GPU lock).

## TL;DR

The 2026-12-17 deep code audit uncovered silent correctness bugs, real-time audio hazards, untrusted-input amplification holes, and simulation/shell edge cases across the non-GPU crates: non-resident `WorldWriter::stamp` placements vanish from far-field `ClipChunk`s and `Tier::LodOnly` mips; `solid_gradient` and `check_region` allow `i32` bounds bypasses and `CellCoord * 8` overflows; Wasm `host::apply` charges fuel *after* mutating a billion voxels, `Server::tick` lets one client exhaust Wasm's 64 MiB arena, `ready_timer` leaks `Ready` entries, and a 36 KB `.vox` allocates 32 GiB; `svet-audio` panics on the `cpal` callback on large/non-finite coordinates, permanently poisons FDN reverb on one `NaN`, and misses the turning budget on 12,288 scalar `cos()` calls; `CharacterController` hangs or loops forever on 1-voxel parapet lips, `SurfaceMover` allocates per sweep and hijacks on 5-degree wall grazes, and `svet-app`/`svet-editor` drop focus grab, stick keys, misparse `"1e-3"` and call `process::exit(1)`. This plan fixes all five groups with deterministic CPU tests and zero new knobs. The first thing seen is a stamped structure staying visible across `Full`, `LodOnly` and far-field clip streaming in a headless `svet-world` test.

## Context & decision

[`2026-12-17-deep-audit.md`](../../reviews/2026-12-17-deep-audit.md) (sections 1.4.4, 1.4.5a, 2.2, 2.3, 2.4, 2.5 and 4.4, Unit B) cataloged concrete defects against [`docs/nfr.md`](../../nfr.md) section 4 (`WorldLimits` parameter-range contract and Wasm `WorkRates` fuel boundary), section 5 (streaming edit reproduction across tiers and far rings), section 8 (controller determinism and 64-entity locomotion under 1.5 ms), and section 9 (32-voice turning HRTF callback under 1.0 ms with zero callback panics).

We ship Unit B as one five-phase CPU-only Wave 1 lane beside Plan 0147 after Plan 0145 closes, touching no WGSL and taking no GPU lock. Every untrusted boundary (`WorldLimits`, `WasmLogic`, `Server::tick`, `VoxScene`/`Rig`/`MaterialFile`, `Hrtf::load`, `CharacterController::tick`) validates or clamps inputs *before* allocating, looping or mutating state, and `crates/svet-app/src/shell.rs` (`1,167` lines) extracts its inline `#[cfg(test)]` module first so the shell fixes stay well below the 1,200-line file cap.

We rejected post-apply Wasm fuel charging with rollback (mutating `World`, `CoarseGrid` and `OpLog` is not cheaply reversible; worst-case pre-charging from decoded `Op` geometry before `host.apply` aborts cleanly with zero mutation). We rejected dense `Prefab` construction for sparse or scaled `.vox` models (building `8^3` bricks sparsely from `model.voxels` bounds work by populated bricks and enforces `MAX_TOTAL_VOXELS`). We rejected starting before Plan 0145 merges (`crates/svet-world/src/stream/mod.rs` sits at `1,200 / 1,200` lines on `main` until Plan 0145 Phase 6 splits `stream/types.rs`).

## Implementation phases

Each phase ships as one commit and carries one `**Owner skill:**`. Every phase runs CPU checks only (no GPU lock). Readings go in `docs/plans/logs/0148.md`.

### Phase 1: `svet-world` pending stamps in far and LOD streaming, `CellCoord` bounds and race test
- **Owner skill:** dev
- **What:** Notify `Streamer::note_edits` when pending stamps land on newly resident chunks, peek pending stamps during `load_lod` mip generation, enforce unclamped `i32` and `CellCoord` bounds in `solid_gradient` and `check_region`, assert local lattice indices, and test concurrent `WorldWriter`, `Streamer` spill and `ChangeCursor` steps.
- **Files touched:** `crates/svet-world/src/stream/mod.rs`, `crates/svet-world/src/stream/workers.rs`, `crates/svet-world/src/stamp.rs`, `crates/svet-world/src/query.rs`, `crates/svet-world/src/limits.rs`, `crates/svet-world/src/support.rs`, `crates/svet-world/src/collapse/`, `crates/svet-world/src/clip.rs`, `crates/svet-world/src/mips.rs`, `crates/svet-world/src/coords.rs`, `crates/svet-world/tests/stamp.rs`, `crates/svet-world/tests/queries.rs`, `crates/svet-world/tests/persist.rs`.
- **Done when:**
  - Exact: stamping across an unloaded chunk, loading it as `Tier::LodOnly` and then promoting it to `Tier::Full` produces `Tier::LodOnly` mips containing the stamped voxels (without consuming the pending stamp) and calls `note_edits(&placed)` on `Full` commit so `Overlay` patches covering `ClipChunk`s (`crates/svet-world/tests/stamp.rs`, < 2 s).
  - Exact: `World::solid_gradient(VoxelCoord([i32::MAX, 0, 0]), 1023)` and region ops (`find_unsupported`, `Op::Drop`, `Op::Remove`, `Op::Pile`) with any `|CellCoord[k]| > limits.coord_abs_max / 8` (or `> i32::MAX / 8`) return `Err(EditError::OutOfRange)` before arithmetic; out-of-range local coordinates in `ClipChunk::cell`, `ChunkMips::cell`, `brick_slot_of_local`, `brick_slot` and `index_in_brick` panic via `assert!` instead of negative-modulo aliasing (`crates/svet-world/tests/queries.rs`, < 1 s).
  - Exact: a seeded 3-way test driving `WorldWriter` edits, `Streamer` eviction/spill/reload and `ChangeCursor` drainage reproduces identical final chunk hashes and cursor sequences across runs (`crates/svet-world/tests/persist.rs`, < 3 s).

### Phase 2: Wasm fuel pre-charge, `Server` input caps, WASI timer cleanup and `.vox` / asset bounds
- **Owner skill:** dev
- **What:** Pre-charge Wasm `host::apply` fuel from decoded `Op` bounds and cell counts before mutating the world, close `ready_timer`'s `ResourceTable` leak, cap per-tick client input bytes and check `Server::resimulate`, build `.vox` `Prefab`s sparsely with `i64` bounds and `Rig`/`MaterialFile` caps, and add corrupt-byte tests.
- **Files touched:** `crates/svet-script-wasm/src/host.rs`, `crates/svet-script-wasm/src/wasi.rs`, `crates/svet-script-wasm/tests/`, `crates/svet-net/src/server.rs`, `crates/svet-net/tests/`, `crates/svet-assets/src/scene.rs`, `crates/svet-assets/src/rig.rs`, `crates/svet-assets/src/materials.rs`, `crates/svet-assets/tests/`, `crates/svet-dst/src/corrupt.rs`, `crates/svet-dst/tests/`.
- **Done when:**
  - Exact: a guest calling `host::apply` with fuel sufficient for wire bytes (`35`) but below the op's `WorkRates` cost (both a large `Op::Edit` box and a 4,096-cell `Op::Drop` where 0 cells fall, charged at `512` voxels per cell) traps out-of-fuel with **zero** world edits and `OpLog::is_empty()`; 100,000 `subscribe-duration` + pollable drops leave `ResourceTable` bounded with no leaked `Ready` entries (`crates/svet-script-wasm/tests/`, < 3 s).
  - Exact: `Server::tick` caps per-client and per-tick drained input payload bytes (dropping/queuing excess without exhausting Wasm's 64 MiB linear memory or dropping `WasmLogic::live`), and `Server::resimulate` returns `Err(ResimError)` on duplicate `Boundary` seqs or trailing unemitted `ops` (`crates/svet-net/tests/`, < 2 s).
  - Exact: `VoxScene::load` on a `SIZE [256, 256, 256]` + `XYZI(0)` model at `scale = 4` finishes in < 5 ms and < 1 MiB (sparse brick build, enforcing `MAX_TOTAL_VOXELS` on scaled non-skip voxels), refuses `i64` placement translations overflowing `i32`, checks `MAX_PARTS = 16` before `Rig` graph walks, and refuses `MaterialFile` inputs above `65,535` rows; `svet-dst`'s corrupt-byte suite covers `.vox`, `.rig`, `.voxtext`, `MaterialFile`, `Hrtf::load` and `svet_net::Message::decode` with zero panics (< 3 s).

### Phase 3: `svet-audio` `Hrtf::nearest` panic fix, FDN `NaN` guard and turning crossfade LUT
- **Owner skill:** dev
- **What:** Eliminate the real-time `cpal` callback panic in `Hrtf::nearest` (`normalize_or` overflow, `best_of` fallback and `Hrtf::load` finite checks), flush non-finite values in the 16-line FDN reverb and mixer smoothers, and replace `spatializer` turning `cos()` calls with a 256-entry raised-cosine LUT.
- **Files touched:** `crates/svet-audio/src/lib.rs`, `crates/svet-audio/src/hrtf.rs`, `crates/svet-audio/src/reverb/network.rs`, `crates/svet-audio/src/mixer/spatializer.rs`, `crates/svet-audio/src/mixer/render.rs`, `crates/svet-audio/tests/`, `docs/nfr.md`, `docs/nfr/09-audio.md`.
- **Done when:**
  - Exact: `Hrtf::nearest` and `Mixer::render` with source positions `[1e25, -1e25, 1e25]`, `[f32::INFINITY; 3]` and `[f32::NAN; 3]` return valid indices `< hrtf.len()` and finite stereo samples without panicking, and `Hrtf::load` rejects non-finite `az`/`el` with `Err(AudioError::Pack(_))` (< 1 s).
  - Exact: injecting a block containing `f32::NAN` and `f32::INFINITY` into `Mixer` with reverb active produces finite output and recovers to clean finite reverb decay on subsequent finite blocks (`flush(NaN) == 0.0`, < 1 s).
  - Exact & noisy: `CROSSFADE_256[i]` matches `0.5 - 0.5 * (PI * (i + 1) / 257.0).cos()` within `1e-7` for all `i in 0..256`; `cargo bench -p svet-audio --bench mixer` (32 turning HRTF voices, 256-frame block) is logged against `docs/nfr.md` section 9's `1.0 ms` line in `docs/nfr/09-audio.md` and `docs/plans/logs/0148.md`.

### Phase 4: `svet-sim` and `svet-entity` bounds, parapet climb, crease stability and spider `Boxes` reuse
- **Owner skill:** dev
- **What:** Bound `CharacterController` `wish` and `sweep` `MAX_DELTA` against `i128` overflow and chunk-loop hangs, climb to parapet clearance `clear_z` before stepping onto `landing_z`, cache `Boxes` and `solid_gradient` in `SurfaceMover` while filtering wall grazes and creases, fix `EntitySet` pose/raycast invariants, and hoist `Walkers::step`'s skip.
- **Files touched:** `crates/svet-sim/src/body.rs`, `crates/svet-sim/src/controller.rs`, `crates/svet-sim/src/surface.rs`, `crates/svet-sim/tests/`, `crates/svet-entity/src/pose.rs`, `crates/svet-entity/src/raycast.rs`, `crates/svet-entity/tests/`, `apps/flythrough/src/entities/placed.rs`, `docs/nfr.md`, `docs/nfr/08-collision-and-coarse-grids.md`.
- **Done when:**
  - Exact: `CharacterController::tick` and `sweep` with `[i64::MIN, i64::MAX]` or deltas above `MAX_DELTA` clamp/refuse in O(1) without `i128` overflow or multi-million-chunk `collect_boxes` loops; a body climbing a ledge topped by a 1-voxel parapet lip rises to `clear_z` (`f1[2]`), clears the lip forward and settles onto the floor behind it in one climb instead of looping climb-fall (`crates/svet-sim/tests/`, < 2 s; if `crates/svet-sim/tests/course.rs`'s pinned hash only moves if the course hits a parapet lip, verify or document).
  - Exact: `SurfaceMover::tick` at a 5-degree side-wall graze stays attached to its floor instead of flipping normal onto the wall, does not ping-pong normals across consecutive ticks in a 90-degree concave crease, and performs zero per-sweep `Vec<SolidBox>` heap allocations once its scratch `Boxes` warms; `ComposedPose` normalizes `root_q` identically for root and child parts, `EntitySet::raycast` clamps/refuses out-of-domain origins without `i128` overflow, and `Walkers::step` allocates 0 heap bytes across the whole step (`placed.rs` allocation test starts `counting::bytes()` *before* `w.step`, < 2 s).
  - Reading: 64-spider locomotion tick (`flythrough --source showcase --entities 64 --entities-walk on --headless`) is logged against `docs/nfr.md` section 8's `1.5 ms` line.

### Phase 5: `svet-app` window, focus and input fixes, `svet-editor` parsing and `setup.rs` error return
- **Owner skill:** dev
- **What:** Split `crates/svet-app/src/shell.rs` unit tests into `shell_tests.rs`, fix minimized swapchain reconfigure spins, Alt-Tab cursor re-grab, unfocused mouse motion, `egui`-consumed key releases and `Pacing::Cap` drift in `svet-app`, and fix stale empty file lists, scientific-notation parsing and `process::exit(1)` calls in `editor` and `flythrough`.
- **Files touched:** `crates/svet-app/src/shell.rs`, `crates/svet-app/src/shell_tests.rs`, `crates/svet-app/src/pacing.rs` (or where `Pacing` lives), `apps/editor/src/tree.rs`, `apps/editor/src/ui/settings.rs`, `apps/flythrough/src/setup.rs`, `apps/flythrough/src/main.rs`.
- **Done when:**
  - Exact: `crates/svet-app/src/shell.rs` is under 1,050 lines (`check-file-size.mjs` exits 0); `deliver` always forwards `Raw::Key(_, ElementState::Released)` and mouse button releases to `Input` even when `consumed == true`; `WindowEvent::Focused(false)` drops focus state so `DeviceEvent::MouseMotion` is ignored until `Focused(true)` re-applies `grab`; zero-sized / minimized `SurfaceError::Outdated` or `Lost` skips `surface.configure` without spinning; `Pacing::Cap { hz: 60 }` advances deadlines in 1/60 s phase steps without cumulative post-frame drift (`crates/svet-app` unit tests, < 1 s).
  - Exact: `Tree::take` in `apps/editor/src/tree.rs` clears `tree.files` when a `files` response ends with zero `Line::File` rows; `first_number("bias 1e-3")` and `first_number("-2.5E+4")` in `apps/editor/src/ui/settings.rs` return `Some(1e-3)` and `Some(-2.5e4)`; `apps/flythrough/src/setup.rs` contains zero `std::process::exit` calls, returning `Result` to `main.rs` (`svet-editor` and `flythrough` unit tests, < 2 s).

## Data shapes

```rust
// illustrative: parapet-safe climb state in crates/svet-sim/src/controller.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Climb {
    clear_z: i64,
    landing_z: i64,
    dir: [i64; 2],
}
```

## Budgets

- `docs/nfr.md` section 4, **Parameter range** and **Component boundary**: all out-of-range queries, region cell coordinates and Wasm fuel pre-charges reject in O(1) before allocation or mutation (`cargo bench -p svet-script-wasm --bench boundary` unchanged within noise).
- `docs/nfr.md` section 8, **Locomotion of 64 entities a tick** (`1.5 ms` budget; currently `2.84 ms` spiders on showcase): expected substantial drop from `Boxes` reuse, voxel-cached `solid_gradient` and hoisted `Walkers::step` skip; measured in Phase 4.
- `docs/nfr.md` section 9, **Mixer callback, 32 HRTF voices** (`1.0 ms` turning budget; currently `1.144 ms` loaded): expected ~0.15 ms drop from `CROSSFADE_256` LUT; measured in Phase 3.

## Risks & open questions

- **Merge dependency on Plan 0145:** `crates/svet-world/src/stream/mod.rs` is `1,200` lines on `main` `2251e50d`; Plan 0145 Phase 6 splits `stream/types.rs`. Plan 0148 must branch from `main` *after* Plan 0145 merges (or extract `stream/` helpers first if started earlier).
- **Determinism (`check-determinism.mjs`):** `svet-world`, `svet-sim`, `svet-entity` and `svet-net` fixes use integer / fixed-point math only (zero floats, zero `RandomState` iteration order). Check `crates/svet-sim/tests/course.rs` in Phase 4: `Climb`'s `clear_z` vs `landing_z` only differs when a ledge has a raised lip or drops below `f1[2]`; if the existing course exercises a step-down climb, confirm the new trajectory is physically cleaner before updating any pinned course vector.
- **Audio real-time callback safety:** `Hrtf::nearest`, `CROSSFADE_256` (`[f32; 256]` `const`/compile-time or `LazyLock`-free table) and `flush` do zero heap allocations and zero locks on the `cpal` thread.
- **1,200-line file caps:** `crates/svet-app/src/shell.rs` (`1,167`), `crates/svet-assets/src/rig.rs` (`1,151`), `apps/flythrough/src/setup.rs` (`1,106`) and `apps/flythrough/src/entities/placed.rs` (`1,094`) are near 1,200 lines; Phase 5 splits `shell_tests.rs` out of `shell.rs`, and new unit tests for `rig.rs`, `setup.rs` and `placed.rs` go in `tests/` integration files or sibling `*_tests.rs` submodules.

## What this plan does NOT do

- Shader `NaN` guards in `composite.wgsl` and `shaders/fsr2/`, `Store` 4 GiB cap, and `[0, 0]` `Targets::new` clamp (Wave 2, Audit Unit D, on the GPU lane).
- `Residency` `Arc::make_mut` outside `world.store.write_lock()` (Wave 2, Audit Unit E, paired with the mirror/bake-thread residency delta feed).
- `StampedSource` `coarse_chunk`/`halo` delegation and 8-frame SIMD HRTF `convolve` tiling (Wave 2, Audit Unit F).
- Decoupling `svet-editor` from `flythrough` into `svet-runtime` / `svet-inspect` (Wave 3, Audit Unit G).

## What this removes

- Unclamped `i32` query clamping in `World::solid_gradient_with_stats` (which masked out-of-range radii).
- Dense `s[0] * s[1] * s[2]` allocation on empty/sparse `.vox` models in `svet-assets/src/scene.rs`.
- Per-sample `f32::cos()` calls during HRTF crossfades in `crates/svet-audio/src/mixer/spatializer.rs`.
- Per-sweep `Vec<SolidBox>` allocations in `SurfaceMover::tick`, discarded `p.play.poses(l)` evaluations in `Walkers::step`, and `std::process::exit(1)` calls inside `apps/flythrough/src/setup.rs`.

**Knob growth:** none (`+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `svet-world` pending stamps in far and LOD streaming, `CellCoord` bounds and race test | dev | done (see Notes on `find_unsupported` return type) |
| 2: Wasm fuel pre-charge, `Server` input caps, WASI timer cleanup and `.vox` / asset bounds | dev | done (see Notes on `corrupt_seed_0`/`2` & `svet-dst` dev-deps) |
| 3: `svet-audio` `Hrtf::nearest` panic fix, FDN `NaN` guard and turning crossfade LUT | dev | done (see Notes on `output_hash.rs` pin & capped bench) |
| 4: `svet-sim` and `svet-entity` bounds, parapet climb, crease stability and spider `Boxes` reuse | dev | done (see Notes on surface/room hashes & capped 64-entity reading) |
| 5: `svet-app` window, focus and input fixes, `svet-editor` parsing and `setup.rs` error return | dev | done (see Notes on `svet-app`/`flythrough` plumbing) |

### Notes

- Phase 1: `find_unsupported` returns `Vec<Region>` (not `Result<_, EditError>`) and `tests/collapse.rs::a_changed_cell_on_the_edge_of_the_range_has_no_neighbor_past_it` requires edge `i32` cells to run without error; `support.rs` avoids `i32` overflow via `i64` boundary-anchor bounds and saturating `measure` math while `Op::Drop`/`Op::Remove`/`Op::Pile` reject out-of-range `CellCoord`s with `Err(EditError::OutOfRange { what: Field::Coord })`.
- Phase 2: `Server::resimulate`'s trailing-unemitted-ops check caught 1 previously silent corrupt-log case each in `svet-dst::corrupt` `corrupt_seed_0` (`[8, 0, 1, 0], 39`) and `corrupt_seed_2` (`[7, 0, 1, 0], 29`); `svet-assets` and `svet-audio` were added as `svet-dst` `[dev-dependencies]` (updating `scripts/test-changed.test.mjs`'s `rdeps(svet-assets)` pin to match the live dep graph). Follow-up fix in `crates/svet-assets/src/scene.rs`: raised `MAX_TOTAL_VOXELS` from `32M` to `128M` for multi-tile scenes like the castle and preserved empty prefab `size` when `bricks <= 65_536`.
- Phase 3: exact `f64` compile-time `CROSSFADE_256` differs from glibc `cosf` by 1 ULP (`5.96e-8`) at `i = 154`; cross-platform energies and sample probes in `crates/svet-audio/tests/output_hash.rs` stayed bit-unchanged while the Linux FNV-1a pin moved `0x0bb1_bae2_e686_a53f` -> `0x0d8b_e480_6834_b873`. Mixer bench (`live/p3-mixer-bench.log`) ran loaded and CPU-capped (`3301/4683 MHz`): static `0.7015 ms`, turning `1.1187 ms` (delta `0.4172 ms` vs `0.4544 ms` at `c85bac5`); uncapped quiet re-read remains owed.
- Phase 4: controller course hash in `crates/svet-sim/tests/course.rs` stayed unchanged; `SurfaceMover`'s graze/crease filter moved the surface course pin (`0x5c53_16e8_432b_4ce4` -> `0x673c_da05_c9d4_a7bd`) and `apps/flythrough/tests/wander.rs`'s room course pin (`0x5be3_dd0e_5eb9_8d53` -> `0xb387_7ad0_496e_a419`). 64-entity reading (`live/p4-entities-64.log`, loaded + CPU-capped `3301/4683 MHz`): room walkers p50 `322.2 us`, spiders `3364.8 us` (post-`edc2326e` slide loop); showcase 64 spiders `tick 2761 us`, frame CPU p50 `4.144 ms` (vs `5.535 ms` at `e1894054`); uncapped quiet re-read remains owed. Also touched `crates/svet-sim/src/sweep.rs` (`bounded` visibility + `sweep_in` clamp) and `crates/svet-entity/src/set.rs` (domain/saturating AABB guard), both inside plan crates.
- Phase 5: split `crates/svet-app/src/shell.rs` (`1,006` lines, < 1,050) by extracting `shell_tests.rs` and `pacing.rs`; also updated `crates/svet-app/src/input.rs` (`button_up`/`button_held`), `apps/editor/src/ui/mod.rs` (`Tree::begin` before reply loop), and `flythrough`'s `app.rs`/`run/switch.rs`/`entities/library.rs`/`structures/library.rs` callers of `setup::*` `Result` returns (all inside plan crates; zero `process::exit` in `setup.rs`).

### Close triggers

- **Public API changed:** `svet_app::Input::{button_up, button_held}` added (crate root unchanged, `check-surface.mjs` exit 0); `svet_editor::tree::Tree::begin` added; `flythrough::setup::flythrough` and `entities::library::table_of_args` return `Result<_, String>` (`try_library_text` added).
- **Budget readings:** `docs/nfr.md` section 8 (64-spider locomotion tick, `live/p4-entities-64.log`, ROG GA503QS Ryzen 9 5900HS + RTX 3080 Laptop, loaded + CPU-capped 3.30/4.68 GHz) and section 9 (32-voice turning HRTF block, `live/p3-mixer-bench.log`, same box, loaded + CPU-capped 3.30/4.68 GHz).
- **Tip check:** Phase 5 narrowed quick (`-p svet-app -p svet-editor -p flythrough`), workspace + `svet-editor` clippy (`-D warnings`, CI features), doctests, `cargo fmt --all --check`, `cargo deny check`, and `node scripts/ci-cheap.mjs` (20/20) all exit 0 at Phase 5 commit (ready for pre-close merge & close review).
- **Outstanding `human` phases:** none

### Close review (2026-12-18, fresh architect session)

- **Verdict:** Clean close with zero blocking findings. Every phase's behavioral done-when, determinism check, file-size cap (`stream/mod.rs` 992, `shell.rs` 1,006, `rig.rs` 1,157, `setup.rs` 1,099, `placed.rs` 1,096), and zero-knob budget (`check-budgets.mjs`) passed; all 34 new tests ran in 0.008–2.118 s.
- **Independent close gate (tip `903dac18`, lavapipe):** workspace gate `2154 passed, 0 failed, 329 skipped` (`1605.7 s`); sole gate `--since main` `7 passed, 0 failed, 59 skipped` (`106.6 s`); doctests `21 passed, 0 failed, 2 ignored`; workspace + `svet-editor` clippy (`-D warnings`), `cargo fmt --all --check`, `cargo deny check`, `node --test "scripts/*.test.mjs"` (`117/117`), and `node scripts/ci-cheap.mjs` (`20/20`) all passed.
- **Post-merge readings owed:** uncapped quiet-box re-reads of `docs/nfr.md` §8 (64-spider locomotion) and §9 (32-voice turning HRTF block), both recorded under the 3.30 GHz CPU cap.

## Followups

- Bounded `Server::ops` / `Server::inputs` retention window and explicit client `detach` API in `svet-net` when M9 QUIC replication is drafted.
