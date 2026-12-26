# 0166: Mountains with kilometre relief

> **Status:** done 2026-12-26 (1.5 km alpine mountains, watertight clip rings, deep-water switch_t[0] continuity and Shift+Ctrl turbo flight landed)
> **Created:** 2026-12-19
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0028, ADR-0095, ADR-0097, ADR-0102, ADR-0122
> **Runs:** World lane #3, after Plans 0156, 0159, 0160 and 0188 (whorled conifers) close

## TL;DR

Build the mountain demo scene ([Plan 0123](0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md) Part B successor) in deterministic integer math over `svet_world::GradientNoise` and `Curve`: up to `1.5 km` (`15,000` voxels) of ridged alpine relief across the three shipped clip levels, spatial-hash dithered rock/scree/snow slope-and-altitude transitions, verification that `level_columns` and 3D sun shadows hold full kilometre relief, and a clean keep-or-delete decision on `apps/terrain/src/{erosion,bound}.rs`.

## Context & decision

Plan 0123 closed cleanly at Part A on `2026-12-15` (owner question 5a), deferring Part B to a standalone two-day plan written against the shipped three clip levels (`1 km` horizontal radius), calibrated aerial haze/mist, and [Plan 0156](0156-unified-3d-sun-walk-and-static-normals.md)'s 3D sun shadows. We also fold spatial-hash dithered slope/altitude material transitions (`scallyw4g/bonsai` / `voxelize` teardown, `2026-12-19`) so snowline and scree boundaries avoid horizontal 10 cm terraces, and settle `erosion.rs` and `bound.rs` at close so zero uncalled terrain modules linger in `apps/terrain`.

- **Rejected:** waiting on a 4th/5th clip-level extension first (owner answer 5a: prove 1.5 km relief on 3 clip levels first; far-range past 1 km follows only if the mountain window asks for longer sightlines).
- **Rejected:** floating-point noise or platform `libm` calls (`check-determinism.mjs` enforces integer-only math across `apps/terrain/`).

## Implementation phases

### Phase 1: Deterministic integer mountain source, snowline dithering and column-height check
- **Owner skill:** dev
- **What:** Build `MountainSource` in `apps/terrain` (wired as `--source mountains` or `--terrain mountains` in `flythrough` without exceeding flag budgets by extending `--source`) using `GradientNoise`, `Curve`, spatial-hash dithered slope/altitude snow-scree-rock transitions, and verify `level_columns` `i32`/`u32` packing up to `15,000` voxels (`1.5 km`) of relief.
- **Files touched:** `apps/terrain/src/`, `apps/terrain/tests/cpu.rs`, `crates/svet-render/src/gpu_world/columns.rs` (if column height clamping assumes `< 15,000` voxels), `apps/flythrough/src/{scene.rs,setup.rs}`, `apps/flythrough/src/cli/{run_mode,outdoor,parse}.rs`, `apps/flythrough/tests/cpu/far_field_source.rs`
- **Done when:** `MountainSource::fill` and `coarse_chunk` match across levels `1..3` with pinned cross-platform hashes and `>= 12,000` voxels of peak-to-valley relief (`apps/terrain/tests/cpu.rs`, `< 3 s`), `check-determinism.mjs` exits 0, `level_columns` and `gpu_far_field` (`< 9 s` on lavapipe) preserve exact heights at `z = 15,000` without overflow or wrap, and `+0` CLI flags are added (`--source mountains` is an enum variant of existing `--source`).

### Phase 2: Rehearsal sheet and owner mountain window
- **Owner skill:** human
- **What:** Render a 3-arm mountain relief/snowline contact sheet (`08:00`, `12:00`, `17:00`) and fly `--source mountains` in a live Linux window judging ridge scale, dithered snow/talus transitions, shadows and 1 km horizon framing.
- **Files touched:** `docs/plans/logs/0166.md`
- **Done when:** The owner picks the default mountain relief curve and snowline parameters, and notes whether 3 clip levels suffice or whether the >1 km far-range plan should be scheduled next.

### Phase 3: Lock mountain defaults, settle `erosion.rs`/`bound.rs` and record NFR readings
- **Owner skill:** dev
- **What:** Lock the Phase 2 picks, delete `apps/terrain/src/erosion.rs` and `bound.rs` if unused by `Basin` and `MountainSource` (or document and test them if used), bless one lavapipe `mountains_golden.png`, and record NFR §2, §3 and §5 readings.
- **Files touched:** `apps/terrain/src/lib.rs`, `apps/terrain/src/erosion.rs`, `apps/terrain/src/bound.rs`, `apps/flythrough/tests/gpu_outdoor_golden.rs`, `apps/flythrough/tests/golden/mountains_golden.png`, `docs/flythrough.md`, `docs/nfr.md`, `docs/plans/logs/0166.md`
- **Done when:** Zero uncalled modules remain in `apps/terrain/src/`; `mountains_golden` passes in `< 8 s` on lavapipe; RTX 3080 mountain generation, VRAM and frame timings are logged in `docs/nfr.md`; and workspace gate + `ci-cheap.mjs` (`22/22`) exit 0.

## Data shapes

```rust
// illustrative: deterministic spatial-hash dithered snow/scree transition in apps/terrain
let h = (hash3(seed, x, y ^ z) & 0xff) as i32; // 0..=255
let is_snow = snow_weight_q8 > h;
```

## Budgets

- **`docs/nfr.md` §2 Frame time, §3 Far-field VRAM (`<= 0.72 GB` reserved) & §5 Streaming:** Tall 1.5 km slopes span more vertical chunks per `(x, y)` column; Phase 1 uses tight per-column `z` band early-outs (like `Ruins` in Plan 0150) so air/deep-rock chunks finish in `< 0.01 ms` and far-quad live count stays within the `69.0 M` quad pool.

## Risks & open questions

- **Vertical residency and quad-pool pressure on steep 1.5 km faces:** Verify live `mesh_bytes` and quad counts across all three clip levels at high-altitude mountain vistas in Phase 1 before Phase 2's window.

## What this plan does NOT do

- Does not add a 4th or 5th clip level past 1 km (`docs/backlog/world-and-streaming.md`, evaluated after Phase 2's window).

## What this removes

- Removes `apps/terrain/src/erosion.rs` and `apps/terrain/src/bound.rs` if `MountainSource` does not call them at Phase 3 close (closing Plan 0123 Part A's deferred cleanup).

**Knob growth:** `+0` flags (`mountains` joins existing `--source`), `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Deterministic integer mountain source, snowline dithering and column-height check | dev | done (2026-12-25; see `docs/plans/logs/0166.md`) |
| 2: Rehearsal sheet and owner mountain window | human | done (2026-12-25; mountains approved on 3 clip levels; keep `erosion.rs`, delete `bound.rs`; 4 live-window fixes routed to Phase 3) |
| 3: Lock mountain defaults, settle `erosion.rs`/`bound.rs` and record NFR readings | dev | done (2026-12-25; see `docs/plans/logs/0166.md`) |

### Notes

- Owner visual reference (2026-12-20): Archreon Labs generated terrain (`https://www.youtube.com/watch?v=wHqeuCw6fSI`) — alpine snow-capped ridges above a continuous conifer-carpeted valley; scatter dense far-field conifer canopy height into the clip map so distant valley forests seamlessly meet near-camera grown pines from Plan `0159`.
- Owner visual reference (2026-12-22): external-engine alpine glacial lake & valley view (`~/Work/svet-live-archive/owner-stills/references/ref-alpine-glacial-lake-cirrus-2026-12-22.jpg`, mirrored in `docs/references/local/mountains/ref-alpine-glacial-lake-cirrus-2026-12-22.jpg`) — U-shaped glacial valley walls rising directly from a calm valley-floor lake, snow pockets held selectively in upper concave couloirs/chutes and ridge crests, sharp subalpine conifer timberline clothing lower talus aprons and thinning up steep faces, and cobble-strewn shallow gravelly shoreline grading into dark deep water.
- Phase 1 deviations (2026-12-25): touched unlisted files inside named crate `apps/flythrough` (`Cargo.toml` to depend on `terrain`, `src/cli/{flags,mod,settings,tests}.rs`, `src/materials.rs`, `src/run/{loading,still,switch,tables}.rs`, `tests/gpu_far_field.rs`) required to wire `RunMode::Mountains` across exhaustive matches and prove `z = 15,000` on lavapipe; `crates/svet-render/src/gpu_world/columns.rs` needed zero edits (`r32sint` already holds exact `z = 15,000` without overflow or wrap). `MountainSource` calls `crate::erosion::Erosion` directly for downhill alpine couloirs/chutes, informing Phase 3's keep-or-delete decision on `erosion.rs`/`bound.rs`.
- Phase 3 deviations (2026-12-25): owner Phase 2 live-window feedback folded into Phase 3 across `crates/svet-render` (`shaders/{liquid,sky_aerial,sun_term,pair,temporal,far_field,far_raster}.wgsl`, `frame/{far_field,far_field_tests}.rs`, `tests/gpu_liquid.rs`), `apps/terrain` (`mountains.rs`, `tests/cpu.rs`, `tests/cpu/mountains.rs`), `apps/flythrough` (`src/{fly,mountains,scene}.rs`, `src/cli/color.rs`, `src/hud/menu/{mod,route}.rs`, `src/path/mod.rs`, `src/run/{frame,keys,picker_belt_tests}.rs`, `tests/cpu/{far_field_source,menu}.rs`, `tests/gpu_far_field.rs`, `tests/gpu_far_field/clip.rs`), `scripts/check-determinism.mjs`, `docs/flythrough.md`, and `docs/nfr/{02-frame-budget,03-memory,05-streaming}.md` for the 3 Run 3 rendering bugs, watertight Level 1<->2<->3 (`fs` Early-Z + `fs_clip` recessed-depth standby dissolve), `Shift + Ctrl` instant `32x` turbo flight (`96 m/s` at `1.0x`, plus `RMB + Wheel` up to `40x`), `Profile::Rich` mountain AO-ramp `color_rows()` lookup, and Mode 4 Audit Stopping #1 + Small #1-#4. `apps/terrain/src/erosion.rs` kept (called by `MountainSource`); `apps/terrain/src/bound.rs` and `apps/terrain/tests/cpu/bound.rs` deleted.

### Close triggers

- **Public API changed:** none in `crates/*` (`apps/terrain::MountainSource`, `apps/terrain::ColumnBound` deleted, `flythrough --source mountains`, `Fly::speed_scale`/`speed_mps`/`turbo_speed_mps`)
- **Budget readings:** `docs/nfr.md` + `docs/nfr/{02-frame-budget,03-memory,05-streaming}.md` mountain 1080p `Floor`/`Rich` readings on RTX 3080 Laptop and Ryzen 9 5900HS (`Floor` GPU p50 `12.710 ms`, wall `15.740 ms`; `Rich` GPU p50 `14.907 ms`; far reserved `654.7 MB <= 0.72 GB`)
- **Tip check:** exit 0 at `0f81ac9d` (post-`main` `d494ebcc` sync: full workspace lavapipe `--profile gate` `2526/2526` passed in `live/close-gate.log`, `test-changed.mjs --profile gate --sole --since main` `7/7` passed in `live/close-gate-sole.log`, `node scripts/ci-cheap.mjs` `22/22`, `cargo fmt`, `cargo deny check`, workspace + Wasm guest `clippy`, `scripts/build-guests.sh`, workspace `--doc`; prior pre-sync tip check exit 0 at `c8d2fc89`)
- **Outstanding `human` phases:** none

## Followups
