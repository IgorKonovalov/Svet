# 0190: Lossless render and WGSL speed and safety

> **Status:** done 2026-12-25 (sun_half retired, PassTimer 64, night NaN fixed, composite 0.78 ms / Post 2.19 ms met, 36-spider gpu:hit -1.26 ms, far_us p99 -38%)
> **Created:** 2026-12-25
> **Milestone:** M2 in `docs/roadmap.md`
> **Related ADRs:** ADR-0122, ADR-0128, ADR-0136
> **Runs:** parallel with Plans 0189 and 0191 (touches `crates/svet-render/` only)

## TL;DR

Retire Portable-only `sun_half.wgsl` and `Targets::sun_half` under [ADR-0136](../../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md) (`PASSES` `23 -> 19`, `FRAME_PASSES` `26`), fix `night.wgsl`'s cross-backend `pow(negative, 2.0)` `NaN` undefined behavior and `liquid.wgsl`'s store-fade/stale/tint gaps, recover the `+1.41 ms` `composite.wgsl` regression on `ruins lake` so `Floor` `Post` returns well below `3.0 ms`, cut 512-body `EntityMirror` ray-marching cost by `~45–65 %`, add sky-miss early-outs in `atrous`, division-free window modulo across 10 shaders, cave `sky_on()` short-circuiting and dry-view `liquid` skipping, fix the open `alloc_us` and `far_us` CPU frame spikes plus `BakeQueue` linear scans, widen `PassTimer` to `64` passes, parallelize `Fsr2::new`, and prune dead WGSL inclusions and `internals` re-exports — 100 % lossless on image quality.

## Context & decision

[ADR-0136](../../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md) retires `Profile::Portable`'s dedicated half-resolution `sun_half.wgsl` pass while keeping `Profile::Portable` as a zero-branch `RenderSettings` preset. [The 2026-12-25 audit](../../reviews/2026-12-25-weekly.md) uncovered 20+ strictly lossless GPU/CPU wins and `NaN` safety fixes across `crates/svet-render`, including the exact `wide_open_air` / `open_cam` / `walk.wgsl` bottleneck behind `c7cee029`'s `+1.41 ms` `composite` jump on `ruins --shot lake` (`3.14–3.17 ms` `Post` vs `3.0 ms` budget) and the `PassTimer <= 32` cliff ahead of Plans 0180 and 0187. To stay 100 % file-disjoint from Plans 0189 and 0191, every edit in this plan stays strictly inside `crates/svet-render/`.

## Implementation phases

### Phase 1: Retire `sun_half.wgsl`, widen `PassTimer` to 64, and fix `night`/`liquid`/`exposure` `NaN` & store bugs
- **Owner skill:** dev
- **What:** Delete `shaders/sun_half.wgsl`, `Targets::sun_half`, `sun_half_bind` and `shade.wgsl` binding `6` (`Profile::Portable` uses the unified 3D sun walk); widen `PassTimer` (`frame/timer.rs`) to `64` passes (`AtomicU64`); replace `pow(..., 2.0)` with `night_sq` and pre-filter star `asin` in `night.wgsl`; clamp `AutoExposure::{key, min} >= 1e-6`; add a lavapipe `NaN`/`Inf` ratchet test.
- **Files touched:** `crates/svet-render/src/shaders/sun_half.wgsl`, `crates/svet-render/src/shaders/shade.wgsl`, `crates/svet-render/src/shaders/night.wgsl`, `crates/svet-render/src/frame/`, `crates/svet-render/src/exposure.rs`, `crates/svet-render/tests/gpu_frame.rs`, `crates/svet-render/tests/gpu_night.rs`
- **Done when:** `PASSES.len() == 19` (`FRAME_PASSES.len() == 26`), `PassTimer::with_passes(64)` succeeds in a unit test, `gpu_night` (`< 8 s` lavapipe, uncited `mod reading` pruned) and `gpu_frame` (`< 10 s` per test on lavapipe) pass with a degenerate-input finite-texel assertion (`0` `NaN`/`Inf` pixels across night Milky Way, `AutoExposure { key: 0.0, min: 0.0, .. }` and zero-light views).

### Phase 2: Recover `composite` (`-1.0+ ms`), add `atrous`/`shade`/`liquid` early-outs, and drop dead shader links
- **Owner skill:** dev
- **What:** Add `wide_open_air` early exits and CPU `open_cam` in `composite.wgsl`, gate `meter_sum`, lazy-load `layer_in`/`liquid_add_in`, drop dead `WALK_WGSL`/`entity`/`sky*` links, and parallelize `Fsr2::new`. Add `HIT_FOUND` early-outs in `atrous.wgsl`, guard `shade.wgsl` sky probes on `sky_on()`, skip dry-view `liquid`, and honour `TABLE_FADING`/`SKY_STALE`/`TINT_WORD` + `fresnel < 1.0` in `liquid.wgsl`.
- **Files touched:** `crates/svet-render/src/shaders/composite.wgsl`, `crates/svet-render/src/shaders/color.wgsl`, `crates/svet-render/src/shaders/atrous.wgsl`, `crates/svet-render/src/shaders/shade.wgsl`, `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/liquid.wgsl`, `crates/svet-render/src/shaders/far_sun.wgsl`, `crates/svet-render/src/shaders/mirror.wgsl`, `crates/svet-render/src/frame/`, `crates/svet-render/src/fsr2/pipelines.rs`, `crates/svet-render/tests/gpu_liquid.rs`, `crates/svet-render/tests/gpu_sun.rs`
- **Done when:** `gpu_shader_portability` (`< 2 s`), `gpu_liquid` (`< 10 s`, expired `mod reading` pruned) and `gpu_sun` (`< 10 s`) pass on lavapipe with existing goldens within lossless float ULP (`0.0000 %` diff), and an RTX 3080 1080p `Floor` `--source ruins --shot lake --settle-far` reading shows `composite` dropping well below `1.0 ms` (`Post = composite + bloom + fsr2 <= 3.0 ms`).

### Phase 3: Speed up 512-body `EntityMirror` DDA/BVH, eliminate chunk-modulo divisions, and deduplicate WGSL/exports
- **Owner skill:** dev
- **What:** Replace integer divisions in `entity.wgsl` with `& -4`, cache `4^3` block occupancy, order BVH children front-to-back, and separate opaque parts from ghosts. Replace chunk-modulo `%` across 10 shaders with `wrap_rel` and `gradient27_normal` `/` with shifts; unify `CLIP_UNIFORM_BIT` and prune unused `svet_render::{internals, debug}` exports.
- **Files touched:** `crates/svet-render/src/shaders/entity.wgsl`, `crates/svet-render/src/shaders/common.wgsl`, `crates/svet-render/src/shaders/walk.wgsl`, `crates/svet-render/src/shaders/mirror.wgsl`, `crates/svet-render/src/shaders/sky_light.wgsl`, `crates/svet-render/src/shaders/far_field.wgsl`, `crates/svet-render/src/shaders/far_raster.wgsl`, `crates/svet-render/src/shaders/key_horizon.wgsl`, `crates/svet-render/src/shaders/pair.wgsl`, `crates/svet-render/src/entities/`, `crates/svet-render/src/gpu_world/`, `crates/svet-render/src/lib.rs`, `crates/svet-render/tests/gpu_entities.rs`
- **Done when:** `crates/svet-render/tests/gpu_entities.rs` (`< 10 s` lavapipe, expired `sky_lighting::reading` pruned) proves bit-identical ray hits across positive and negative ray directions (`d[axis] < 0` and `> 0`) and `walks_entities() == false` when only `ENTITY_GHOST` instances exist, `check-surface.mjs` exits `0`, and RTX 3080 36/256-spider `gpu:hit` drops by `>= 35 %`.

### Phase 4: Cut render-thread `alloc_us` / `far_us` p99 spikes and `BakeQueue` linear scans
- **Owner skill:** dev
- **What:** Precompute `ClipSheet` and brick masks in worker `ClipMeshPrep`, fast-path `Brick::Uniform` and lazy-allocate `sheet_of`, use stack `[u64; 8]` upload masks, reuse `Fit` scratch maps, batch `SlotImage` drops off `Stage::Alloc`, dirty-track `ColumnSheets::flush_with`, and range-evict `far.held` slabs. Add `Shadow` `unready_lights`/`emitters` sets, allocation-free `count_chain_landing`, `ChunkMap` in `BakeQueue`, and drop `BakeQueue::key_step`.
- **Files touched:** `crates/svet-render/src/gpu_world/window.rs`, `crates/svet-render/src/gpu_world/columns.rs`, `crates/svet-render/src/gpu_world/far/`, `crates/svet-render/src/gpu_world/slot.rs`, `crates/svet-render/src/gpu_world/alloc.rs`, `crates/svet-render/src/bake/queue/`, `crates/svet-render/src/bake/summary.rs`, `crates/svet-render/tests/gpu_mirror_tiers.rs`, `crates/svet-render/tests/gpu_mirror_alloc.rs`
- **Done when:** `svet-render` CPU unit tests (`< 5 s`), `gpu_mirror_alloc` (`< 8 s`) and `gpu_mirror_tiers` (`< 10 s`) pass on lavapipe, steady-state `Shadow::lights_ready_near` is `O(1)` when `unready_lights.is_empty()`, and RTX 3080 `Floor` `--path outdoor` / `--path ruins` reading records `alloc_us` and `far_us` p99 improvements in `docs/plans/logs/0190.md`.

## Data shapes

```wgsl
// illustrative: crates/svet-render/src/shaders/common.wgsl
fn wrap_rel(rel: vec3<i32>, min_mod: vec3<i32>, w: vec3<i32>) -> vec3<i32> {
    let s = rel + min_mod;
    return select(s, s - w, s >= w);
}
```

## Budgets

- **`docs/nfr.md` §2 Frame:** Recovers `ruins --shot lake` `Floor` `Post` below `3.0 ms` (`composite` `< 0.8 ms`, down from `1.75 ms`), cuts `EntityMirror` `gpu:hit` at 36/256 spiders by `>= 35–50 %`, reduces `alloc_us` p99 toward `<= 3.0 ms` and `far_us` scroll spikes, and drops `FRAME_PASSES` `26 -> 25`.
- **`docs/nfr.md` §3 Memory & §7 Startup:** Frees `Targets::sun_half` (`-0.52 MB` at 1080p, `-2.07 MB` High) and parallelizes `Fsr2::new`'s 8 pipeline compiles (`-150..400 ms` cold startup).

## Risks & open questions

- **Cross-lane disjointness:** Touch **only** `crates/svet-render/`. Do not delete `WaterReflection::Off`, `far_mesh_alone_cost` or `RuleHashes` yet because `apps/flythrough` on `main` references them until [Plan 0189](0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md) merges.
- **Naga MSL 2.4 & lavapipe parity:** Run `gpu_shader_portability` after every WGSL edit so Vulkan, DX12 and Metal stay valid.

## What this plan does NOT do

- Half-precision `f16` shader specialization (`Plan 0110`, deferred post-M10) or retiring `SkyLuts::shaft` (`Plan 0180`).

## What this removes

- `crates/svet-render/src/shaders/sun_half.wgsl`, `Targets::sun_half`, `sun_half_bind`, `shade.wgsl` binding `6`, `wg_open_cam` workgroup reduction in `composite.wgsl`, `WALK_WGSL` links in `composite`/`composite hdr`/`far_sun`, `entity`/`sky*` links in `"fsr2 input"`, unreachable `hit.wgsl:206-210`, `BakeQueue::key_step`/`DEFAULT_KEY_STEP`, 3 `svet-render` expired `mod reading` blocks (`night/catalog.rs`, `gpu_night.rs`, `gpu_liquid.rs`, `gpu_entities/sky_lighting.rs`), duplicate `CLIP_UNIFORM_BIT` definitions, and ~40 unused `svet_render::internals` re-exports.

**Knob growth:** none (`+0` flags, `+0` settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-25 | owner/orchestrator | 3 | Accepted `-32.3%` 36-spider entity cost (`-28.5%` total `gpu:hit`, `-4.9%` at 256 spiders) via cooperative `8x8` tile-frustum culling without expanding `EntityMirror::bytes()` (`33,849,344 B` pinned). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Retire `sun_half.wgsl`, widen `PassTimer` & fix `night`/`exposure` `NaN`s | dev | done |
| 2: Recover `composite`, add `atrous`/`shade`/`liquid` early-outs & parallel `Fsr2` | dev | done |
| 3: Speed up `EntityMirror` DDA/BVH, division-free modulo & WGSL/export dedup | dev | done |
| 4: Cut render-thread `alloc_us`/`far_us` spikes & `BakeQueue` linear scans | dev | done |

### Notes

- Phase 1: `sun_half` was dispatched inside `FRAME_PASSES`'s `"light"` slot rather than its own `FRAME_PASSES` entry, so retiring `sun_half.wgsl` reduces `PASSES.len()` (`23 -> 19`) and removes the second dispatch from `"light"` while `FRAME_PASSES.len()` stays `26` (all 26 entries are live passes). All 16 `pow(..., 2.0)` calls in `night.wgsl` (13 in the audit plus the second `pow` on lines 421-425) were replaced with `night_sq`.

- Phase 2: Added lossless mip-5 max-height fast-accept (`footprint_all_above_mip5`) in `composite.wgsl` and pulled `window_min_mod`/`clip_min_mod` (`wrap_rel2`/`wrap_rel3`) forward into `mirror.wgsl` because `wide_open_air` early exits alone left `composite` at `1.826 ms` on `ruins --shot lake`; together they cut `composite` to `0.779 ms` (`Post = 2.19 ms <= 3.0 ms`) with bit-exact agreement on lavapipe `gpu_aerial` and `gpu_frame::composite_precomputed_open_cam_and_flag_any_marks`.

- Phase 3: Left `apps/flythrough/tests/gpu_entities/sky_lighting.rs` untouched for Wave-2 disjointness with Plan 0189 and added `crates/svet-render/tests/gpu_entities.rs` (`0.78 s` lavapipe). Pruned 35 unused `svet_render::{internals, debug}` re-exports (8 kept for `#![deny(unnameable_types)]` reachability; `WaterReflection::Off`, `far_mesh_alone_cost`, `RuleHashes` kept). On RTX 3080, `entity.wgsl` micro-opts alone (`& -4`, `4^3` block cache, front-to-back BVH push) gave `< 1 %` on cave 36/256 spiders (`4.46 -> 4.43 ms`, `17.17 -> 17.26 ms`); adding cooperative `8x8` tile-frustum culling + front-to-back lockstep part tracing in `hit.wgsl` cut 36-spider `gpu:hit` by `-28.5 %` (`4.431 -> 3.169 ms`, `-32.3 %` of entity cost over `0.521 ms` base) and 256-spider `gpu:hit` by `-4.9 %` (`16.759 -> 15.939 ms`, ring tiles overflow `TILE_MAX_PARTS = 128`), short of the `>= 35 %` target without changing `EntityMirror::bytes()` (`33,849,344 B` pinned in `apps/flythrough/tests/gpu_entities.rs`).

- Phase 4: Moved `GpuWorld::{liquid_visible_in, column_top_cpu, open_cam_for}` to `gpu_world/readings.rs` to keep `gpu_world/mod.rs` under the 1,200-line cap; batched `Images::defer_drop` into `Images::flush_drops` (once per sync) after per-image channel wakeups regressed `drop image`. On RTX 3080 1080p `Floor`, `far scroll` dropped `-69..-77%`, `far upload` `-35%`, `note columns` `-26..-39%`, steady `copy_us` p50 `-75..-83%`, `outdoor` `alloc_us`/`far_us` p99 `5,044 -> 4,658 us` / `15,241 -> 9,438 us`, and `ruins` `BakeQueue` p50 `3.54 -> 2.87 ms` (`-18.9%`).

### Close triggers

- **Public API changed:** pruned 35 unused `svet_render::{internals, debug}` white-box exports; removed dead `BakeQueue::key_step`; `PassTimer` capacity `32 -> 64`
- **Budget readings:** RTX 3080 1080p `Floor`: `ruins lake` `composite` `1.75 -> 0.78 ms` (`Post` `2.19 ms <= 3.0 ms`), 36-spider `gpu:hit` `4.43 -> 3.17 ms` (`-28.5%` / `-32.3%` entity cost), `outdoor`/`ruins` `far scroll` `-69..-77%`, `far upload` `-35%`, `alloc_us`/`far_us` p99 `5,044 -> 4,658 us` / `15,241 -> 9,438 us`, `Targets::bytes` `-921,600 B` (720p)
- **Tip check:** `tip check exit 0 at 884f9fe8` (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `node scripts/ci-cheap.mjs` 22/22, `svet-render --lib` 323/323, lavapipe `gpu_mirror_{alloc,tiers,image}` 41/41)
- **Outstanding `human` phases:** none

## Followups

- Drop `WaterReflection::Off`, `far_mesh_alone_cost` and `RuleHashes` from `crates/svet-render` right after Plan 0189 merges.
