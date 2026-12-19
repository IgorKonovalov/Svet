# 0153: Canyon shadows, far-cliff sky and profile parity

> **Status:** done, 2026-12-19 (PASS)
> **Created:** 2026-12-19
> **Milestone:** M9 in `docs/roadmap.md`
> **Related ADRs:** ADR-0055, ADR-0070, ADR-0090, ADR-0095, ADR-0112, ADR-0113
> **Runs:** serial on the GPU lock; Plan 0154's CPU phases (1–2) run in parallel

## TL;DR

Eliminate the three rendering defects degrading canyon and forest depth across `F4` profiles: deep canyon shadows and giant trunks snapping sunlit past `switch_t[0]` (`sun_term.wgsl`'s 4-bit `STORE_AREA_MAX` wall clamp), far cliffs reading `1.0` open sky with no canyon-wall horizon or concavity occlusion (`above_column` clamping to `r_full`), and per-profile shimmer and contrast jumps when cycling `F4` (`Floor`, `Portable`, `Performance`, `High`, `Rich`). Phase 1 splits the `F4` discrepancies by render term at fixed poses before locking Phase 3's parity fix, followed by one Linux `F4` window check and `+0` permanent knobs.

## Context & decision

In the 2026-12-17 and 2026-12-18 windows (`--source ruins` and grown woods), canyon shadows read washed out, cycling `F4` introduced profile-dependent shimmer and near-to-far contrast jumps, far cliffs showed a bright seam past `switch_t[0]` (`864` voxels at `r_full = 16`, `608` at `Portable` `r_full = 12`), and tall trunks switched from sunlit at level 1 to shaded at level 0. Live code inspection names two deterministic shader causes and one multi-profile interaction:
1. `store_pack` (`sun_term.wgsl:91, 162`) saturates wall height at `STORE_AREA_MAX = 15.0` cells (`30..120` voxels across levels `1..3`), and `store_frac` (`sun_term.wgsl:281`) unconditionally clamps `z` upward to `t.top - h + r`, lifting every shaded hit on a taller cliff or 300-voxel trunk above a deeper shadow `line` (`s.depth`, 10 bits).
2. Past `switch_t[0]`, `!reads_store(rec)` holds: `sky_ray_open` (`light.wgsl:152`) misses the near mirror immediately and calls `above_column` (`mirror.wgsl:67`), wrapping `column_map` to the near window and returning `1.0` sky visibility with zero opposite-wall horizon or alcove occlusion, even though `level_columns` (`u32` clip-column heights out to 1 km) is already resident on `GpuWorld`.
3. Cycling `F4` (`Profile::ALL` in `crates/svet-render/src/settings.rs`: `Floor`, `Portable`, `Performance`, `High`, `Rich`) shifts `r_full` (`16` vs `12`), internal scale (`RenderScale::Two` 8-phase FSR 2 jitter vs `High`'s `RenderScale::One`), far levels (`3` vs `2`), and `Rich`'s near-only `color.ao_ramp = true`.

We first build a test-only / `far-read` diagnostic spike (Phase 1) that measures per-term rest jitter and near/far luminance jumps across all five `F4` profiles at fixed canyon and grown-woods poses. Phase 2 fixes `store_frac` on saturated walls (`area >= STORE_AREA_MAX`) and evaluates coarse clip-column horizon / concavity sky occlusion from `level_columns` outside `in_near`. Phase 3 resolves the dominant `F4` profile shimmer and `Rich` `ao_ramp` / `Portable` `switch_t[0]` seam mechanisms identified by Phase 1. Phase 4 runs one Linux `F4` window check, and Phase 5 re-blesses moved goldens and records RTX and RENOIR NFR §2 readings.

- **Rejected:** widening `STORE_AREA_MAX` in `sun_term.wgsl`'s 128-bit `Rgba32Uint` texel (`126` of `128` bits are already allocated across `frac`, 10-bit `depth`, `4 x 4` `area`, `3 x 7` `up` and `4 x 18` `walls`; skipping the lower clamp when `area == STORE_AREA_MAX` uses the existing 10-bit `depth` losslessly).
- **Rejected:** marching full 3D clip bricks per pixel in `sky_ray` (`level_columns` already stores exact per-level top heights in L1 texture cache with bounded O(1) horizon taps).

## Implementation phases

### Phase 1: Multi-profile canyon shadow and shimmer attribution spike
- **Owner skill:** dev
- **What:** Add a `far-read`-gated or integration-test diagnostic rig that dumps per-term (`composite`, `direct`, `sky`/indirect, `temporal`, `sun_term`) rest-frame pixel-change shares and near/far cliff luminance across all five `F4` profiles (`Floor`, `Portable`, `Performance`, `High`, `Rich`) at fixed ruins (`canyon`, `cliff`, `overlook`) and grown-woods (`vista`) poses into `docs/plans/logs/0153.md`.
- **Files touched:** `apps/flythrough/src/run/far_read.rs`, `apps/flythrough/tests/gpu_far_field.rs`, `docs/plans/logs/0153.md`
- **Done when:** Running the spike on RTX logs the 5-profile x 4-pose attribution table (16 settled rest frames and a slow yaw pan) in `docs/plans/logs/0153.md`, isolating the exact millisecond and pixel-flicker shares of `sun_term`, far sky, FSR 2 `RenderScale::Two` jitter, `Portable`'s `switch_t[0] = 608` boundary and `Rich`'s `color.ao_ramp`, with `+0` default CLI flags (`check-budgets.mjs` exits 0).

### Phase 2: Unclamped tall-wall `sun_term` shadows and `level_columns` far sky occlusion
- **Owner skill:** dev
- **What:** Stop `store_frac` (`sun_term.wgsl`) from clamping `z` upward to `t.top - h + r` when `s.area[k - 1u] >= STORE_AREA_MAX`, and evaluate `level_columns` coarse horizon and alcove sky occlusion for hits and `sky_ray_open` endpoints outside the near `column_map` window.
- **Files touched:** `crates/svet-render/src/shaders/sun_term.wgsl`, `crates/svet-render/src/shaders/mirror.wgsl`, `crates/svet-render/src/shaders/light.wgsl`, `crates/svet-render/src/shaders/pair.wgsl`, `crates/svet-render/src/frame/compose.rs`, `crates/svet-render/src/frame/marcher.rs`, `crates/svet-render/tests/gpu_sun.rs`, `apps/flythrough/tests/gpu_far_field/sun.rs`
- **Done when:** In `gpu_sun` (`< 6 s` on lavapipe), a 200-voxel cliff at level 1 whose shadow `line` sits 60 voxels below `t.top` shades hits at `z = t.top - 120` at `<= 0.05` key visibility instead of `1.0` while keeping a 10-voxel wall's `store_frac` unchanged; in `gpu_far_field` (`< 9 s` on lavapipe), a far canyon floor/wall past `switch_t[0]` flanked by taller `level_columns` walls reads strictly lower sky visibility (`<= 0.70`) than an open plateau (`>= 0.95`), reducing the near/far cliff luminance jump at `ruins --shot cliff`. Keep `crates/svet-render/src/gpu_world/columns.rs` (`1,130` lines) below `1,200` lines (splitting `columns/` if touched).

### Phase 3: `F4` profile shimmer and near-to-far parity fix
- **Owner skill:** dev
- **What:** Fix the dominant `F4` profile shimmer and cross-profile discrepancy mechanisms named by Phase 1's table (including `Rich`'s `color.ao_ramp` distance handoff into `switch_t[0]` and `RenderScale::Two` far-record temporal sky/albedo variance stabilization across `Floor`, `Portable`, `Performance` and `Rich` vs `High`).
- **Files touched:** `crates/svet-render/src/shaders/color.wgsl`, `crates/svet-render/src/shaders/composite.wgsl`, `crates/svet-render/src/shaders/temporal.wgsl`, `crates/svet-render/src/shaders/pair.wgsl`, `crates/svet-render/tests/gpu_color.rs`, `apps/flythrough/tests/gpu_look.rs`, `docs/plans/logs/0153.md`
- **Done when:** Re-running Phase 1's 5-profile table in `docs/plans/logs/0153.md` reduces rest-frame far shimmer (`out-of-range` / pixel-change share) on `RenderScale::Two` profiles (`Floor`, `Portable`, `Performance`, `Rich`) toward `High`, eliminates `Rich`'s hard `ao_ramp` step at `switch_t[0]` (`gpu_color` asserts `ao_ramp` fades smoothly to `1.0` across the dissolve band, `< 5 s` on lavapipe), and `gpu_look` verifies cycling all five `Profile::ALL` variants at one canyon pose produces finite, non-flickering frames (`< 8 s` on lavapipe).

### Phase 4: Owner `F4` profile window on ruins canyon and grown woods
- **Owner skill:** human
- **What:** Rehearse a 5-profile sheet (`scripts/rehearse-window.mjs`) and run one live Linux window cycling `F4` (`Floor`, `Portable`, `Performance`, `High`, `Rich`) in `--source ruins` (`canyon`, `cliff`, `overlook` at `09:00` and `16:30`) and grown woods (`--tree-form grown --woods sizes --spawn vista`).
- **Files touched:** `docs/plans/logs/0153.md`
- **Done when:** Rehearsal stills are inspected (`0` NaN/black/blown cells) and the owner records the live `F4` verdict (2026-12-19: `0153-p4-1..6` archived; owner approved Decision 1a in `docs/reviews/2026-12-19-near-far-lighting-architecture.md` — fix Defects A and C in Phase 4b and hand Defect B's near-field overhanging-crown trunk shadow to Option B's 3D sun-walk plan).

### Phase 4b: Surgical fixes for `F4` live `clip.levels` / `set_far` reset and `far_sky_horizon` cliff self-occlusion
- **Owner skill:** dev
- **What:** Keep `apps/flythrough/src/run/far.rs` (`live_switch`, `far_live_step`) pinned to the live streamer's `clip.levels` during `F4` cycling (respecting `ADR-0055` `Rebuild`), reset `SunTerms` layers `1..=3` (`stamps`, `versions`, `stale`) inside `GpuWorld::set_far` when recreating `level_columns`/`level_store`, and fix `pair.wgsl::far_sky_horizon` vertical-cliff self-occlusion (`own_h` step along pure `nf` and `mip 3` cliff-rim overlap).
- **Files touched:** `apps/flythrough/src/run/far.rs`, `crates/svet-render/src/gpu_world/far/sync.rs`, `crates/svet-render/src/gpu_world/sun_term.rs`, `crates/svet-render/src/shaders/pair.wgsl`, `apps/flythrough/tests/gpu_far_field/sun.rs`, `apps/flythrough/tests/gpu_look.rs`, `docs/plans/logs/0153.md`
- **Done when:** Cycling `F4` across `Floor -> Portable -> Performance -> High` triggers zero `set_far` stalls (`gpu_look` / unit test), calling `GpuWorld::set_far` cleanly resets `SunTerms` layers `1..=3` so `any_never_computed` and `written_marked` stay exact (unit test), `far_sky_horizon` on a sunlit vertical fluted cliff no longer drops ambient sky to `COVER_CAP` (`gpu_far_field` `< 9 s` lavapipe + headless RTX before/after still inspection), and `ci-cheap.mjs` exits 0.

### Phase 5: Rig cleanup, golden re-bless and NFR readings
- **Owner skill:** dev
- **What:** Remove any temporary Phase 1 diagnostic code not needed by regression tests, re-bless moved `gpu_far_field` and `gpu_outdoor_golden` baselines on lavapipe with inspected diff sheets, and record RTX 3080 ABBA and RADV RENOIR night-batch timings in `docs/nfr.md` §2 and `docs/nfr/02-frame-budget.md`.
- **Files touched:** `apps/flythrough/src/run/far_read.rs`, `apps/flythrough/tests/goldens/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0153.md`, `docs/backlog/look-and-light.md`, `docs/backlog.md`
- **Done when:** Every moved golden is re-blessed on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe with visual diff verification; RTX 3080 Floor (`1920x1080`) `gpu:light + gpu:temporal` stays within `+0.15 ms` of base (and Denoise remains `<= 2.0 ms` outdoors); RENOIR Portable/Floor forest and ruins cells are recorded or queued in `.git/svet-night-queue`; and workspace gate + `ci-cheap.mjs` (20/20) exit 0.

## Data shapes

```wgsl
// illustrative: sun_term.wgsl saturated-wall height handling in store_frac
let h = s.area[k - 1u] * t.cell;
let r = 0.5 * min(fp, h);
let z_hi = min(z, t.top - r);
let zc = select(z_hi, max(z_hi, t.top - h + r), s.area[k - 1u] < STORE_AREA_MAX);
```

## Budgets

- **`docs/nfr.md` §2 Lighting (`<= 4.0 ms` Floor RTX) & Denoise (`<= 2.0 ms` Floor RTX):** Bounded `level_columns` horizon taps (`<= 4–8` L1 `u32` texture loads on far pixels only) add `<= 0.10–0.15 ms` on RTX 3080 Floor and `<= 0.4 ms` on RADV RENOIR Portable. Measured by 2-pair interleaved ABBA (`--settle-far --frames 600 --sync-ms 0 --profiler-dump`) across Floor forest, hills and ruins plus High forest on RTX 3080 Laptop, and one RENOIR Portable/Floor night batch.
- **`docs/nfr.md` §3 Memory:** `+0 B` VRAM (`level_columns` is already allocated and populated inside the 156.1 MB column-tile budget).

## Risks & open questions

- **Over-darkening open far ridges:** Coarse `level_columns` cells (`20/40/80 cm`) average a cell's top; self-occlusion must step at least one target level cell outward along each horizon azimuth and bias by half a cell slope so convex ridges still read `~1.0` sky.
- **Pipeline bind-group limits in `P_LIGHT`:** Check `P_LIGHT`'s sampled/storage texture count against `device.rs` baseline limits before adding `level_columns`; if `P_LIGHT` is at a stage cap, compute the coarse far-sky horizon factor in `P_TEMPORAL` (which already binds `level_columns` via `sun_term.wgsl`!) and combine there.
- **File-size cap:** `crates/svet-render/src/gpu_world/columns.rs` is `1,130` lines (`check-file-size.mjs` cap `1,200`); split submodules if any Rust column code is added.

## What this plan does NOT do

- Does not reshape the ruins canyon terrain, strata thicknesses, rock palette or default `HAZE_PEAK` (that is Plan 0154).
- Does not change castle stained-glass transmittance, shadowed aerial haze shafts or interior `castle_sun_nave_golden` fireflies (that is Plan 0155).
- Does not add a fourth clip level past 1 km (`docs/backlog/world-and-streaming.md`).

## What this removes

- Removes the unconditional `t.top - h + r` lower clamp on saturated (`STORE_AREA_MAX`) walls in `sun_term.wgsl::store_frac` and the near-window `column_map` wrap fallback for far sky checks outside `in_near`.
- Retires any temporary Phase 1 diagnostic hooks in Phase 5 before close.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-19 | orchestrator (owner 1a) | 4 / 4b | Added Phase 4b for Defect A (`F4` live `clip.levels` + `GpuWorld::set_far` `SunTerms` reset) and Defect C (`far_sky_horizon` vertical-cliff self-occlusion); handed Defect B (near-field giant trunk shadow under overhanging crowns) to Option B's 3D sun-walk plan (`docs/reviews/2026-12-19-near-far-lighting-architecture.md`). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Multi-profile canyon shadow and shimmer attribution spike | dev | done |
| 2: Unclamped tall-wall `sun_term` shadows and `level_columns` far sky occlusion | dev | done |
| 3: `F4` profile shimmer and near-to-far parity fix | dev | done |
| 4: Owner `F4` profile window on ruins canyon and grown woods | human | done |
| 4b: Surgical fixes for `F4` live `clip.levels` / `set_far` reset and `far_sky_horizon` cliff self-occlusion | dev | done |
| 5: Rig cleanup, golden re-bless and NFR readings | dev | done |

### Notes

- Phase 2: `level_columns` was already bound in group 0 (`common.wgsl`), so no bind-group changes in `frame/compose.rs` or `frame/marcher.rs` were needed; added uniform-control-flow `far.levels > 3u` guards in `shade.wgsl`, `composite.wgsl`, `bake.wgsl` for llvmpipe.
- Phase 3: also edited `shade.wgsl` and `fsr2/accumulate.wgsl` to fold deterministic far sky into `accum` and bring `High` (`RenderScale::One`) rest shimmer in line with `RenderScale::Two`.
- Phase 4b: placed `far_fluted_vertical_cliff_and_set_far_sun_reset` in new `apps/flythrough/tests/gpu_far_field/sky.rs` (`sun.rs` was at `1,977 / 2,000` lines), passed `nf` from `temporal.wgsl`, and updated `RIM_HASH` (`0xe7e24d65616e2e9e`).
- Phase 5: re-blessed 15 moved lavapipe goldens (`a55c9d9b`) and updated `svet-render::gpu_one_frame` `IMAGE_HASH` (`29ddf665`); `castle_sun_nave_golden` intentionally untouched (held for Plan 0155). 8-cell RADV RENOIR night batch queued in `.git/svet-night-queue`.
- Close fix (Findings 2 & 3, `350ad048`): restored AMD's `scale_factor_influence` formula in `fsr2/accumulate.wgsl` while keeping still-camera accumulation weight when clamping at `box_scale_t == 0` (`fsr2_at_scale_1` passes lavapipe at `ES 1.309 px <= 1.328`, `GE 0.00570 >= 0.00558`; `High` rest change `< 1.0%` on RTX `ruins`), and replaced `temporal.wgsl`'s `grad_lambda <= 0.0` cliff with a `grad_lambda > ALPHA` override (`lighting.history` back to `0` pixels changed in `gpu_settings_rows`).
- Close fix (Finding 4, `91691872`): updated `a_far_record_keeps_no_light_from_the_store{,_small}` to check post-visit far pixels past `s + ramp` against their matching pre-visit folded `t_far` baseline (`r.kept = (0, 0, None)`, `bar 10 = 1.0000` on lavapipe).
- Close fix (Findings 1 & 5 + goldens, `4d3e929a`): updated pinned lavapipe hashes in `svet-render::gpu_frame`, `svet-render::gpu_one_frame` (`0x4a76_36f7_21b6_e166`) and `gpu_far_field::sun` (`NO_CELL_SETTLED_HASH = 0xfdaa_c40e_7c61_1580`), and re-blessed + verified unblessed (`0.0000 %`) the 10 PNG goldens moved by `350ad048`.
- Close fix (nit, `f06bf5e6`): switched `apps/flythrough/src/run/hud_feed.rs` to `self.live_levels().min(clip.levels)` and refreshed `live/bin/flythrough-p5`.

### Close triggers

- **Public API changed:** none
- **Budget readings:** `docs/nfr.md` §2 Lighting (`0.085-0.102 ms` Floor RTX) & Denoise (`1.032-1.397 ms` Floor RTX, `light+temp` delta `-0.028` to `+0.090 ms <= +0.15 ms`, ROG Zephyrus G15 GA503QS, RTX 3080 Laptop 8 GB, ABBA `3544bd38` vs `a55c9d9b`); 8 RADV RENOIR cells queued in `.git/svet-night-queue` against refreshed `live/bin/flythrough-p5`
- **Tip check:** authoritative close verification at `82913fca` (lavapipe: `2,166/2,166` default gate, `16/16` `svet-editor`, `7/7` sole, `53/53` area soak incl. `fsr2_at_scale_1` `ES 1.309 <= 1.328` / `GE 0.00570 >= 0.00558`; RTX: `93/93`; doctests, clippy, fmt, deny, `20/20` `ci-cheap.mjs`)
- **Outstanding `human` phases:** none (Phase 4 verdict recorded 2026-12-19, owner 1a)

## Followups

- Post-merge night batch: drain the 8 RADV RENOIR cells queued in `.git/svet-night-queue` against `live/bin/flythrough-base` (`3544bd38`) and `live/bin/flythrough-p5` (`82913fca`) and file their readings into `docs/nfr.md` §2 and `docs/nfr/02-frame-budget.md`.
- Near-field giant trunk shadow under overhanging crowns (Defect B) moves to Plan 0156 ([ADR-0122](../../adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md), owner Decision 1a/2a).
- Post-polish `shots.json` README gallery re-shoot moves to Plan 0157.
