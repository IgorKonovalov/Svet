# 0110: Post-M10 shader math hot paths and f16

> **Status:** done 2026-12-30 (override STORE_FADING, hot f32 cuts, capability-gated f16 bloom, Rich warmup, +0 knobs)
> **Created:** 2026-11-27
> **Milestone:** M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0088 (accepted), ADR-0077, ADR-0108, ADR-0130, ADR-0136
> **Runs:** GPU tail optimization lane, deferred until after Plan 0190 and M10 Look (`0173`, `0180`, `0187`, `0036`, `0181`, `0182`, `0127`, `0174`) close

## TL;DR

Run a measurement-gated shader optimization pass once all M10 Look shaders settle ([ADR-0088](../../adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md), [ADR-0136](../../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)): specialize `temporal.wgsl` with `override TABLE_FADING: bool` to skip steady-state landing-fade double-taps, apply `f32` transcendental/invariant rewrites in hot M10 passes (`shade`, `composite`, `froxel_*`, `cloud_*`), and evaluate capability-driven `Features::SHADER_F16` (`enable f16; alias hf = f16;` vs `alias hf = f32;`) with **`+0` CLI flags and `+0` `RenderSettings` rows** — keeping only rewrites and `hf` conversions that save `>= 5 %` of their pass on RTX 3080 ABBA (retiring `ADR-0088` if `< 5 %`).

## Context & decision

Deferred after M10 Look per owner decision (`2026-11-27`, reconfirmed Q2 `2026-12-25`), while [Plan 0190](0190-lossless-render-and-wgsl-speed-and-safety.md) and [Plan 0191](0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) already take the lossless WGSL/spider fixes on today's tree and [ADR-0136](../../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md) retires RADV RENOIR sysfs clock sweeps and RENOIR timing bars. Gating `hf` purely on `device.features().contains(Features::SHADER_F16)` keeps knob growth at `+0` and requires every `hf` module to pass `gpu_shader_portability` (offline Naga WGSL -> MSL 2.4 under [ADR-0130](../../adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md)).

## Implementation phases

### Phase 1: `override TABLE_FADING` specialization and post-M10 `f32` hot-path rewrites
- **Owner skill:** dev
- **What:** Specialize `temporal.wgsl` with `override TABLE_FADING: bool` so steady-state frames skip landing-fade double-taps, hoist post-M10 `f32` loop invariants and constant `pow`/`exp` algebra across hot shaders, and keep only changes saving `>= 5 %` of their pass on RTX 3080 ABBA.
- **Files touched:** `crates/svet-render/src/frame/{pipelines,encode}.rs`, `crates/svet-render/src/shaders/{temporal,shade,composite,froxel,cloud_march}.wgsl`, `crates/svet-render/tests/gpu_shader_portability.rs`, `docs/plans/logs/0110.md`
- **Done when:** `temporal` dispatches the `TABLE_FADING = false` pipeline whenever `bake::Store` has zero fading blocks and switches cleanly during active fades (`gpu_outdoor` / `gpu_bake` pass on lavapipe `< 10 s`); `gpu_shader_portability` (`< 2 s`) passes; every lavapipe golden passes within existing tolerance; and `docs/plans/logs/0110.md` records 2-pair RTX 3080 ABBA (`profile-top.mjs --against`) reverting any rewrite under `5 %`.

### Phase 2: Capability-driven `SHADER_F16` (`alias hf`) evaluation and portability gate
- **Owner skill:** dev
- **What:** Request `Features::SHADER_F16` when supported and emit `enable f16; alias hf = f16;` (else `alias hf = f32;`, `+0` knobs) in `frame/compose.rs`, verifying Naga MSL 2.4 portability and keeping `hf` only in passes winning `>= 5 %` on RTX ABBA.
- **Files touched:** `crates/svet-app/src/shell.rs`, `crates/svet-render/src/{device,test_support}.rs`, `crates/svet-render/src/frame/compose.rs`, `crates/svet-render/src/shaders/`, `crates/svet-render/tests/{gpu_shader_portability,gpu_shader_f16}.rs`, `docs/plans/logs/0110.md`
- **Done when:** `gpu_shader_portability` (`< 2 s`) validates every composed shader under both `alias hf = f32;` and `enable f16; alias hf = f16;` through Naga WGSL and MSL 2.4; `gpu_shader_f16` (`< 8 s` on lavapipe) asserts `SSIM >= 0.99` and `<= 2/255` post-tonemap delta between `f32` and `f16` devices with `0` `NaN`/`Inf` pixels; and passes under `< 5 %` RTX ABBA gain revert to `f32`.

### Phase 3: Owner Linux visual stability window (if any `hf = f16` pass cleared `5 %`)
- **Owner skill:** human
- **What:** Fly slow pans and digs across `--source outdoor`, `--source ruins --shot lake` and `--source cave` on Linux (`Floor` and `Rich`, RTX `SHADER_F16` active) checking sky, fog, clouds and dark gradients for `f16` banding or shimmer.
- **Files touched:** `docs/plans/logs/0110.md`
- **Done when:** The owner confirms zero visible banding, colour shift or temporal flicker in `docs/plans/logs/0110.md` (skipped if Phase 2 reverted all `hf` passes under the `5 %` keep bar).

### Phase 4: Finalize `ADR-0088` outcome and file NFR §2 standings
- **Owner skill:** dev
- **What:** Apply Phase 3 verdict, accept `ADR-0088` (or mark it withdrawn/rejected if no pass cleared `5 %`), prune any temporary `mod reading` bench code if uncited, and update `docs/nfr.md` and `docs/nfr/02-frame-budget.md`.
- **Files touched:** `docs/adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md`, `docs/adrs/README.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0110.md`
- **Done when:** Workspace gate, `check-budgets.mjs` (`+0` knobs) and `node scripts/ci-cheap.mjs` (`22/22`) exit `0`, and `docs/nfr.md` §2 records the post-M10 RTX 3080 `Floor` and `Rich` pass timings.

## Data shapes

```wgsl
// illustrative: crates/svet-render/src/frame/compose.rs & temporal.wgsl
// enable f16; alias hf = f16;  (when device has Features::SHADER_F16; else alias hf = f32;)
override TABLE_FADING: bool = true;
```

## Budgets

- **`docs/nfr.md` §2 Frame & §7 Startup:** Recovers `~0.10–0.15 ms` steady-state `gpu:temporal` via `override TABLE_FADING = false`, plus `>= 5 %` per kept post-M10 pass on RTX 3080 Laptop (`Floor` & `Rich` 1080p); cold startup measured to ensure dual `temporal` pipeline specialization adds `< 30 ms`.

## Risks & open questions

- **`f16` range overflow (`65504`) or temporal flicker:** Positions, distances, ray `t`, depths, pre-exposure radiance above `1.0`, accumulation and temporal history buffers stay strictly `f32` ([ADR-0088](../../adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md)).
- **Naga MSL 2.4 `f16` codegen quirks:** Caught immediately offline in Phase 2 by `gpu_shader_portability`.

## What this plan does NOT do

- Modify integer `isqrt` in deterministic crates (`svet-world`, `svet-sim`, `svet-entity`, `svet-physics`) or require `sudo` `amdgpu` sysfs clock sweeps.

## What this removes

- Eliminates steady-state `TABLE_FADING` double-tap overhead in `temporal.wgsl` when no baked block is fading, and retires `ADR-0088` cleanly at Phase 4 if `f16` yields `< 5 %` on RTX Ampere.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-25 | owner | all | Deferred post-M10 Look & post-`0190`; dropped `RenderSettings::shader_f16` (`+0` knobs), RENOIR sysfs clock sweep and RENOIR bars (`ADR-0136`), folded `override TABLE_FADING` and Naga MSL 2.4 check (Q2). |
| 2026-12-30 | owner | 2, 3, 4 | Phase 3 window confirmed zero visual regression (`-0.703 ms` GPU at 1440p vs `v0.104.0`), and caught a `27.4 s` main-thread lazy compile freeze switching `High -> Rich` in `cave` (`P_LIGHT_RICH` cold-compiled under global `enable f16;`). Scope `enable f16; alias hf = f16;` strictly to composed shaders using `hf` (`bloom.wgsl`) and warm `P_LIGHT_RICH` / `P_LIGHT_RICH_BARE` in `Frame::startup_jobs` before closing Phase 4. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `override TABLE_FADING` & post-M10 `f32` hot-path rewrites | dev | done (see [log](logs/0110.md); deviations in Notes) |
| 2: Capability-driven `SHADER_F16` (`alias hf`) & MSL 2.4 check | dev | done (see [log](logs/0110.md); deviations in Notes) |
| 3: Owner Linux visual stability window | human | done (see [log](logs/0110.md); `Rich` switch freeze routed to Phase 4) |
| 4: Finalize `ADR-0088` outcome & file NFR §2 standings | dev | done (see [log](logs/0110.md); deviations in Notes) |

### Notes

- **Phase 1 deviations (`svet-render` same-crate, `+0` knobs, `+0` pub API):** Named the pipeline override `override STORE_FADING: bool = true;` instead of `TABLE_FADING` because `frame/compose.rs::PRELUDE` already defines `const TABLE_FADING: u32` (shared with `hit.wgsl` / sibling lane `plan-0174`). Touched unlisted same-crate files `bake/writes.rs` (`PoolHead::has_fading` lock-free mirror), `frame/pass_specs.rs` (`P_TEMPORAL_FADING`), `frame/compose.rs` (unit test), `shaders/store_read.wgsl`, `shaders/froxel_integrate.wgsl` (`froxel_depth` only), and `tests/gpu_queue.rs` (steady/fade switching test); ordered `Frame::startup_jobs` LPT-first for parallel warmup. Reverted `shade.wgsl`, `froxel.wgsl`, `cloud_march.wgsl`, and `froxel_integrate` loop (`< 5 %` pass gain on RTX 3080 AB). Warm `ShaderCache` startup delta is `+9 ms` (`< 30 ms`); brand-new empty driver-cache cold startup on 27-pass `ruins` is `+1004 ms` (`Frame::new -1068 ms`, `prepare_startup +2072 ms` for zero mid-flight fade compile hitch under ADR-0150; see `docs/plans/logs/0110.md`).

- **Phase 2 deviations (`svet-render` same-crate, `+0` knobs, `+0` pub API beyond `SHADER_F16` device request):** Wired `device_has_f16` / `*_for(shader_f16)` through all unlisted same-crate pipeline builders (`cache.rs`, `exposure.rs`, `lib.rs`, `lightning.rs`, `precip.rs`, `rubble.rs`, `bake/pipeline.rs`, `frame/{bloom,far_field,far_sun,marcher,pass_specs,pipelines,sky,thermal,upscale}.rs`, `fsr2/{mod,pipelines}.rs`) so every composed shader receives the `hf` header and `ShaderCache` (`ADR-0150`) separates `f32`/`f16` blobs cleanly. Added `test_support::{device_on_with_f16, pipeline_cache_file_for}` so `gpu_shader_f16` tests both precisions on one adapter. Probed 10 disjoint hot shaders on RTX 3080 AB; kept `bloom.wgsl` (`-21%` to `-32%` across all 3 bloom scopes; `-18%` to `-28%` pure `f16` vs `f32` attribution) and reverted the other 9 (`< 5 %`). Phase 3 (`human` visual stability window) is required.

- **Phase 4 amendment & close notes (`svet-render` same-crate, `+0` knobs):** Scoped `enable f16; alias hf = f16;` strictly to shaders referencing `hf`/`hf2`/`hf3`/`hf4` (`uses_hf_alias` / `hf_header_for` in `frame/compose.rs`, `frame/bloom.rs`, `fsr2/{mod,pipelines}.rs`), leaving pure-`f32` pipelines (`light*`, `hit*`, `temporal*`, `froxel*`, `cloud*`, `fsr2*`) free of `enable f16;`, and expanded `Frame::startup_jobs` (`frame/pipelines.rs`) to pre-warm both `Floor` and `Rich` light pairs (`P_LIGHT_RICH` / `P_LIGHT_RICH_BARE`) plus `[P_PROBE_TRACE, P_PROBE_BLEND, P_GATHER]` on the background loading worker (`gpu_cache::prepare_startup_floor_warms_rich_profile_switch_with_zero_lazy_compiles` proves `(0, 0)` lazy compiles across `Floor -> High -> Rich`; warm `ShaderCache` startup `100.4–192.9 ms < 400 ms`). Accepted `ADR-0088` and filed RTX 3080 Laptop ABBA standings in `docs/nfr.md` (§2, §7) and `docs/nfr/02-frame-budget.md`.

### Close triggers

- **Public API changed:** optional `wgpu::Features::SHADER_F16` device request in `svet-app` / `svet-render` when adapter supports it (`+0` knobs)
- **Budget readings:** RTX 3080 Laptop 1080p `Floor` & `Rich` ABBA pass timings (`docs/nfr.md` §2, `docs/nfr/02-frame-budget.md`) and warm/cold `ShaderCache` startup (`§7`)
- **Tip check:** passed (`scripts/lane.sh tip` exit `0` at `53de14cc7`, `23/23` `ci-cheap.mjs --no-cargo`, `RUSTDOCFLAGS=-D warnings cargo doc` clean)
- **Outstanding `human` phases:** none (Phase 3 done)

## Followups
