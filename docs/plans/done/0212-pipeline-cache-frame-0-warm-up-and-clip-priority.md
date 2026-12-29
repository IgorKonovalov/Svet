# 0212: Pipeline cache, Frame-0 warm-up and clip priority

> **Status:** done 2026-12-29 (shipped device-scoped SVETPC01 ShaderCache, background Frame::prepare_startup with live per-pipeline progress and 0 Frame-0 compiles, L4..L5 Bounded/MAX_COARSE_LEVEL/FarCopy scale cutoffs and frustum-first PLACE_MARGIN clip priority; +0 knobs, +0 B VRAM)
> **Created:** 2026-12-29
> **Milestone:** M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0150, ADR-0059, ADR-0091, ADR-0097, ADR-0116, ADR-0119, ADR-0142

## TL;DR

Eliminate the four `--source ruins --profile rich` startup and arrival regressions with zero new knobs or crate dependencies: persist a checksummed device-scoped `wgpu::PipelineCache` (`svet_render::ShaderCache`) in the user's OS cache directory so warm `--profile rich` pipeline startup drops from `30.6 s` to `<= 2.0 s`, warm every active Frame-0 compute and render pass (and flush `ShaderCache`) on the background `startup::Build` worker thread with live `"<done> / <total> pipelines"` progress and time-sliced world/far steps so the main UI thread never freezes and `0` pipelines compile lazily at `100% done` (`7.5–10.9 s` main-thread freeze gone), bound `apps/ruins::Bounded`, `Decoration` and `FarCopy` at `L4..L5` (`1.6–3.2 m` cells) so `ruins` `far ground` drops from `39.1 s` to `<= 3.0 s`, and demote out-of-frustum `margin == true` turn-margin clip jobs behind in-frustum `Tier::Full` and `L1..L4` visible rings so foreground `10 cm` canyon detail streams immediately on Frame 0.

## Context & decision

Repeated `--source ruins --profile rich` launches on RTX 3080 Laptop hit `30.6 s` cold `building the pipelines`, `39.1 s` `streaming the far ground`, a `7.5–10.9 s` main-thread freeze at `100% done`, and foreground canyon chunks stalled at `3.2 m` `L5` blocks while workers drained off-screen `10 deg` turn-margin `L5` jobs. We implement all four mechanisms recorded in [ADR-0150](../../adrs/0150-device-pipeline-cache-frame-zero-warmup-and-frustum-first-clip-priority.md).

## Architecture diagram

```mermaid
flowchart LR
    subgraph App["apps/flythrough & apps/editor"]
        PC["pipeline_cache.rs (OS cache dir)"]
        PR["pre_roll.rs & build_gfx"]
    end
    subgraph Render["crates/svet-render"]
        SC["ShaderCache (SVETPC01 + FNV-1a)"]
        FW["Frame::prepare_startup (parallel)"]
    end
    subgraph Runtime["crates/svet-runtime"]
        FG["startup::far_ground (frustum_holds_clip)"]
    end
    subgraph World["crates/svet-world & apps/ruins"]
        BD["Bounded[1..=5] + MAX_COARSE_LEVEL + FarCopy cutoff"]
        QT["Queue::take (classes 0..=6, margin=4)"]
    end
    PC -->|"bytes / atomic rename"| SC
    PR -->|"FrameWarmup"| FW
    FW -->|"all compute & render pipes"| SC
    PR -->|"steady VIEW_MARGIN_DEG frustum"| FG
    FG --> QT
    BD --> QT
```

## Implementation phases

### Phase 1: Device-scoped `ShaderCache` and atomic OS cache persistence
- **Owner skill:** dev
- **What:** Expose `svet_render::ShaderCache` (`wanted_features`, deterministic FNV-1a-keyed `file_key`, checksummed `open` with `fallback: true`, `bytes`, and `debug::render_pipelines_created`), route every compute and render pipeline builder through the per-device cache registry, and persist atomic user-cache files in `apps/flythrough` (shared by `svet-editor`) with `SVET_PIPELINE_CACHE` override and `run.json` diagnostics.
- **Files touched:** `crates/svet-render/src/cache.rs`, `crates/svet-render/src/lib.rs`, `crates/svet-render/src/gpu_util.rs`, `crates/svet-render/src/{hud.rs,present.rs,loading.rs,rubble.rs,precip.rs,lightning.rs,readback_thumb.rs}`, `crates/svet-render/src/frame/far_field.rs`, `crates/svet-render/tests/gpu_cache.rs`, `apps/flythrough/src/pipeline_cache.rs`, `apps/flythrough/src/{lib.rs,app.rs,report.rs}`, `apps/flythrough/src/run/mod.rs`, `scripts/check-surface.mjs`.
- **Done when:**
  1. `rg -n 'cache:\s*None' crates/svet-render/src/` returns `0` matches: every `create_compute_pipeline` and `create_render_pipeline` in `svet-render` reads `gpu_util::pipeline_cache(device)` and increments `debug::compute_pipelines_created()` or `debug::render_pipelines_created()`, and `ShaderCache::drop` detaches its `wgpu::Device` entry from `PIPELINE_CACHES`.
  2. CPU unit tests in `crates/svet-render/src/cache.rs` and `apps/flythrough/src/pipeline_cache.rs` prove `ShaderCache::file_key` uses FNV-1a 64 (never `DefaultHasher`) over `wgpu::util::pipeline_cache_key`, adapter vendor/device/backend/driver strings, crate version and all WGSL sources (`shader_sources()` plus `HUD_WGSL`, `PRESENT_WGSL`, `LOADING_WGSL`, `BLOOM_WGSL`), flips on a 1-byte shader or driver-string change, resolves `$XDG_CACHE_HOME` / `%LOCALAPPDATA%` / `~/Library/Caches` across `Os::{Linux, Windows, MacOs}`, and defaults off on `wgpu::DeviceType::Cpu` unless `SVET_PIPELINE_CACHE=<path>` is set (`SVET_PIPELINE_CACHE=off` forces disabled).
  3. `gpu_cache` (lavapipe + RTX) proves cold `ShaderCache::open(..., None)` -> `Frame::new` -> `bytes()` emits a valid 36-byte-header `SVETPC01` envelope (`> 36 B` when `Features::PIPELINE_CACHE` is supported), warm `open(..., Some(&bytes))` returns `CacheStatus::Warm`, and truncated, bit-flipped, wrong-magic and wrong-key slices return `CacheStatus::Cold(ColdReason::Envelope | ColdReason::Key)` without panicking and still emit fresh valid `bytes()`.
  4. Two back-to-back `SVET_PIPELINE_CACHE=<tmp>/pc.bin flythrough --headless --source ruins --profile rich --frames 1 --adapter NVIDIA --report <dir>` runs write `<tmp>/pc.bin` atomically (`<file>.<pid>.tmp` + `rename`), record `pipeline_cache_status: "cold"` then `"warm"` in `run.json` (plus `start-up: pipeline cache:` on stderr), and cut warm `building the pipelines` wall time to `<= 0.10x` of cold and `<= 2,000 ms`.

### Phase 2: Capability-driven background warm-up, per-pipeline loading progress and non-blocking main thread
- **Owner skill:** dev
- **What:** Add `svet_render::FrameWarmup` and `Frame::prepare_startup(&self, warmup: FrameWarmup, threads: usize)` (with per-pipeline atomic progress reporting) to compile every active Frame-0 compute and render pass on the background `startup::Build` worker thread during `Stage::Build` (both cold/warm start and `--loading-screen on` in-process `--source` switches) and flush `ShaderCache` to disk on that worker thread before handing `Gfx` back; keep `Pending::StreamBuilding` and `Stage::Far` `mirror.sync` time-sliced behind `LoadingScreen` so the main UI thread never freezes and shows live `"k / N pipelines"` progress throughout loading.
- **Files touched:** `crates/svet-render/src/frame/{pipelines.rs,mod.rs,sky.rs,bloom.rs,clouds.rs,far_field.rs,far_sun.rs,weather.rs}`, `crates/svet-render/src/lib.rs`, `crates/svet-render/tests/cpu/surface.rs`, `crates/svet-render/tests/gpu_cache.rs`, `apps/flythrough/src/{app.rs,pipeline_cache.rs}`, `apps/flythrough/src/run/{mod.rs,loading.rs,loading/pre_roll.rs,switch.rs,frame.rs,frame_prepare.rs}`, `scripts/check-surface.mjs`.
- **Done when:**
  1. `Frame::prepare_startup` warms active passes in parallel across `threads` worker threads (`Bloom` at configured `bloom_levels`, `SkyLuts` + `P_SKY_AERIAL` when `sky`, 7 `cloud_*` passes when `clouds`, `FarSun` + `FarField` raster + `P_FAR_SKIRT` when `far_field`/`far_skirt`, `P_LIQUID` + `P_WATER_BATHY` + `P_WATER_WAVE` when `has_liquid`, `P_TEMPORAL_COUNTING` when `count_store`, `P_GATHER`/`P_PROBE_TRACE`/`P_PROBE_BLEND` when `probes`, active `Weather` / `Froxels` / `ViewMode::Steps` passes), and `build_gfx` pre-builds `gfx.meter` when `!headless && !embedded` (`FRAME_PUB_FNS` updated in `surface.rs`).
  2. Under `--loading-screen on` (both initial launch and `start_loading_switched` in-process `--source` switches, plus `svet-editor` embedded loading), pipeline compilation and `ShaderCache` disk persistence (`bytes()` + `<pid>.tmp` + `rename`) execute strictly on the background `startup::Build` worker thread — never on the main event-loop thread — while `LoadingScreen` updates live per-pipeline progress (`"<done> / <total> pipelines"` in `Loading::detail()` and monotonic `built` units after each compiled pipeline job), `Pending::StreamBuilding` polls non-blockingly behind loading frames instead of blocking `App::init`, and `Stage::Far` keeps `mirror.set_sync_budget_time(Some(slice))` so the main UI thread stays responsive (`p95 <= 40 ms`) from splash to Frame 0.
  3. In `gpu_cache` (lavapipe + RTX), across `ruins`-equivalent (`Profile::Floor` and `Profile::Rich`, wet + sky + clouds + far + skirt + `count_store`), `cave`-equivalent (dry, sky-less, no far field), and an active-storm + bouncing-lamp rig, `(compute_pipelines_created(), render_pipelines_created())` recorded right after startup `prepare_startup` increases by **`(0, 0)`** across `place_far` and Frame 0 + Frame 1 `Frame::render`; on dry, sky-less `cave`, `prepare_startup` compiles **`0`** sky, cloud, liquid, water-wave, weather or far-field pipelines.
  4. On RTX 3080 Laptop (`--source ruins --profile rich --adapter NVIDIA`), the main-thread wall gap from `Stage::Far` completion (`100% done`) to Frame 0 presentation measures `<= 250 ms` (down from `7.5–10.9 s`), and both cold and warm runs persist all warmed Frame-0 passes in `ShaderCache`.

### Phase 3: `L4..L5` `Bounded` early-out, `Decoration::MAX_COARSE_LEVEL` and cell-scale `FarCopy` cutoff
- **Owner skill:** dev
- **What:** Widen `apps/ruins::Bounded::growth` from `3` to `CLIP_LEVELS` (`5`), add `Decoration::MAX_COARSE_LEVEL` (default `CLIP_LEVELS`, set to `3` on sub-meter `Moss` and `Stain`), and skip `FarCopy::build` at `level >= 4` whenever a prefab's max voxel dimension is `< 2 << level` so coarse `L4..L5` chunks skip sub-cell surface halos and undergrowth/coral/boulder scatter.
- **Files touched:** `crates/svet-world/src/decorate/mod.rs`, `crates/svet-world/src/plant/{far.rs,tests.rs}`, `crates/svet-world/tests/cpu/decorate.rs`, `apps/ruins/src/{vegetation.rs,overgrowth.rs}`, `apps/ruins/tests/cpu/{far_field.rs,overgrowth.rs,vegetation.rs}`, `apps/atoll/tests/cpu.rs`, `apps/nepal/tests/cpu.rs`.
- **Done when:**
  1. `apps/ruins::Bounded` precomputes `[Growth; CLIP_LEVELS as usize]` (with `Moss`/`Stain` halo dilation `0` for `level > 3`), `a_bounded_clip_chunk_is_the_stacks` in `apps/ruins/tests/cpu/far_field.rs` passes across `levels 1..=5`, and high-sky (`cz >= 4`) and deep-bedrock (`cz <= -2`) `ruins` `L4` and `L5` `coarse_chunk` calls invoke inner `Stack::coarse_chunk` **`0`** times (`crates/svet-world/src/decorate/mod.rs` remains `<= 1,200` lines).
  2. `DecoratedSource::{coarse_chunk, coarse_halo}` delegates directly to `self.inner` without allocating `Halo` buffers when `at.level > R::MAX_COARSE_LEVEL`, keeping `L1..L3` `coarse_chunk` hashes bit-identical (`0xcfac3bcefb4c8503` in `apps/ruins/tests/cpu/vegetation.rs` unchanged) while `ruins` `L4` and `L5` allocate `0` `Moss`/`Stain` `Halo`s.
  3. `FarCopy::build` returns `None` for `level >= 4` when `prefab.size().into_iter().max().unwrap_or(0) < (2u32 << level)` (`< 32` voxels at `L4`, `< 64` voxels at `L5`, leaving `levels 1..=3` bit-identical): tall forest/mountain trees, coconut palms (`>= 180` voxels) and giant mushrooms keep non-empty `L4` and `L5` `FarCopy` mips; `ruins` pinyons and junipers (`38..58` voxels) keep `L4` and skip `L5`; sub-`3.2 m` undergrowth, boulders and `MipRule::AnySolid` corals/littoral scrub in `apps/flora` return `None` at `L4` and `L5`, so all `6` `ruins` scatter layers report `writes_at_level(5) == false` (`0` `RuinsSurface::sample` calls at `L5`).
  4. On RTX 3080 Laptop + Ryzen 9 5900HS (`flythrough --headless --source ruins --profile rich --frames 1 --adapter NVIDIA`), `start-up: far ground` settles in `<= 3.0 s` (down from `39.1–47.2 s`).

### Phase 4: Frustum-first clip priority, steady startup `StreamView` and `docs/nfr.md` readings
- **Owner skill:** dev
- **What:** Demote out-of-frustum `margin == true` clip jobs to worker class `4` behind `Tier::Full` (class `2`) and casters + exact-frustum `L1..L4` (class `3`), test `StreamView::frustum_holds_clip` in `svet_runtime::startup::far_ground` so `flythrough` holds one `VIEW_MARGIN_DEG` frustum view from pre-roll through Frame 0 without rekeying, and record cold/warm RTX readings in `docs/nfr.md`.
- **Files touched:** `crates/svet-world/src/stream/{clip.rs,residency.rs,workers.rs}`, `crates/svet-world/tests/cpu/clip_stream.rs`, `crates/svet-runtime/src/startup.rs`, `apps/flythrough/src/run/loading/pre_roll.rs`, `docs/nfr.md`, `docs/nfr/{05-streaming.md,07-startup-and-build.md}`, `docs/plans/logs/0212.md`.
- **Done when:**
  1. `Key::class` (`0` priority-footprint `Tier::Full`, `2` other `Tier::Full`, `5` `Tier::LodOnly`) and `ClipKey::class` (`1` exact-frustum `PLACE_COARSEST`, `3` `PLACE_CASTER` + exact-frustum `PLACE_FINER`, `4` `margin == true` `PLACE_COARSEST | PLACE_FINER`, `6` `PLACE_OUTSIDE`) keep every plain-cone `ADR-0116`/`ADR-0119` test and pinned hash `0xa3fe_c48c_4718_05af` bit-identical while proving in `clip_stream.rs` (lockstep, 1 worker, `frustum_view` with `10 deg` margin + sun sweep) that `100%` of exact-frustum `L5` jobs pop before `Tier::Full`, `100%` of in-frustum `Tier::Full` jobs pop before `PLACE_CASTER`, `PLACE_FINER` and every `margin == true` clip job, and `100%` of exact-frustum `L1..L4` jobs pop before any `margin == true` `L5` or `L1..L4` job.
  2. `svet_runtime::startup::far_ground` checks `view.frustum_holds_clip(focus_chunk, at)` (falling back to `holds_clip` when no frustum planes are set) and `apps/flythrough/src/run/loading/pre_roll.rs` passes `stream_view(..., VIEW_MARGIN_DEG)` throughout `residency_step`, `pre_roll_stage` and `far_ground_stage`, so stepping from `Stage::Far` into Frame 0 `Run::stream_step` triggers **`0`** `view_epoch` bumps and **`0`** `apply_view_rekey` passes, while `gpu_far_field` (`start.rs`, `five_levels.rs`) and `gpu_load_light` (`a_caster_out_of_view_lands_before_the_finer_levels`) pass with `0` sky holes.
  3. Headless RTX reading (`flythrough --headless --source ruins --profile rich --frames 180 --adapter NVIDIA`, exclusive perf lock) logs progressive `Tier::Full` foreground arrivals across Frames `1..=180` (`resident_full` growing monotonically past the `2,033`-chunk pre-roll footprint instead of stalling behind turn-margin `L5` jobs), and `docs/nfr.md` (§5, §7), `docs/nfr/{05-streaming.md,07-startup-and-build.md}` and `docs/plans/logs/0212.md` record cold vs warm `pipelines`, Frame-0 handoff gap, `ruins` `far ground` and foreground arrival readings with commit SHA and hardware.

## Data shapes

```rust
// illustrative: crates/svet-render/src/cache.rs (36-byte SVETPC01 little-endian envelope)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColdReason {
    Unsupported,
    NoBytes,
    Envelope,
    Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheStatus {
    Warm,
    Cold(ColdReason),
}

pub struct ShaderCache { /* device, Option<wgpu::PipelineCache>, key_hash, status */ }

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameWarmup {
    pub entities: bool,
    pub has_liquid: bool,
    pub sky: bool,
    pub clouds: bool,
    pub far_field: bool,
    pub far_skirt: bool,
    pub froxels: bool,
    pub weather: bool,
    pub probes: bool,
    pub count_store: bool,
    pub steps_view: bool,
}

// illustrative: crates/svet-world/src/decorate/mod.rs
pub trait Decoration: Sync {
    const MAX_COARSE_LEVEL: u8 = crate::lod::CLIP_LEVELS; // 3 on apps/ruins::{Moss, Stain}
    // ...
}
```

Worker priority classes in `Queue::take` (`crates/svet-world/src/stream/{residency.rs,clip.rs}`):
`0` footprint `Tier::Full` < `1` exact-frustum `L5` < `2` remaining `Tier::Full` (`view_band == 0` surface-adjacent first) < `3` `L5` sun-sweep casters + exact-frustum `L1..L4` < `4` turn-margin (`margin == true`) `L5` then `L1..L4` < `5` `Tier::LodOnly` < `6` outside clip.

## Budgets

| `docs/nfr.md` line | Baseline before Plan 0212 | Target / bar | Close measurement |
|---|---|---|---|
| §7 Warm `--profile rich` `building the pipelines` | `30.6 s` every launch (NVIDIA cache miss/eviction) | `<= 2.0 s` and `<= 0.10x` cold | Two consecutive `flythrough --headless --source ruins --profile rich --frames 1 --adapter NVIDIA --report <dir>` runs (RTX 3080 Laptop, exclusive perf lock) |
| §7 `100% done` to Frame 0 handoff & loading responsiveness | `7.5–10.9 s` freeze at `100% done` + `552–770 ms` `Stage::Far` frame spikes + stuck `11/21` pipeline bar | `0` Frame-0/1 pipeline compiles; wall gap `<= 250 ms`; `loading_frame` `p95 <= 40 ms` with live `"k / N pipelines"` progress | `gpu_cache` exact `(0, 0)` counter delta + RTX `--source ruins --profile rich` startup & loading-interval log |
| §5 `ruins` 5-level `L5` `far ground` settle | `39.1–47.2 s` | `<= 3.0 s` (matching `outdoor`/`notre-dame`/`mountains`/`nepal`) | `flythrough --headless --source ruins --profile rich --frames 1 --adapter NVIDIA` (`start-up: far ground`) |
| §5 Foreground `Tier::Full` arrival after Frame 0 | Starved (`0` pulled changes while `margin == true` `L5` runs at class `1`) | `0` `margin == true` clip jobs ahead of `Tier::Full` or visible `L1..L4`; monotonic `resident_full` growth on Frames `1..=180` | `clip_stream.rs` lockstep order proof + `flythrough --headless --source ruins --profile rich --frames 180 --adapter NVIDIA` |
| §3 VRAM (`frame targets` / `mirror`) | Unchanged | `+0 B` steady-state VRAM | `frame targets` & `mirror` lines in `logs/0212.md` |

## Risks & open questions

- **Corrupt or cross-driver pipeline cache bytes:** `wgpu::Device::create_pipeline_cache` is `unsafe` because drivers validate vendor blobs unevenly. Mitigated by checking the 36-byte `SVETPC01` magic, format version, deterministic FNV-1a 64 engine+adapter+driver key (including `wgpu::util::pipeline_cache_key`, `driver`, `driver_info`, crate version and all WGSL sources) and payload FNV-1a 64 checksum before calling `wgpu`, passing `fallback: true`, and writing disk files via `<pid>.tmp` + atomic `rename`.
- **Sandboxed and parallel CI lavapipe tests:** Default user-cache I/O skips `wgpu::DeviceType::Cpu` unless `SVET_PIPELINE_CACHE=<path>` is explicitly set, so parallel lavapipe tests never contend on `$HOME/.cache` while dedicated cache round-trip tests exercise temp paths on lavapipe.
- **Discrete baseline & untimed backends (`ADR-0130`, `ADR-0136`):** Vulkan on Linux and Windows (GTX 1660 / RX 5600 discrete baseline, RADV, NVIDIA) supports `Features::PIPELINE_CACHE`; macOS Metal and adapters lacking the feature take `ColdReason::Unsupported` as a clean no-op.
- **Coarse `L4..L5` visual parity:** `levels 1..=3` (`<= 740 m`) remain bit-identical; at `L4` (`0.74..1.48 km`, `1.6 m` cells) `>= 3.2 m` pinyons, junipers and forest trees remain present, and at `L5` (`1.48..4.10 km`, `3.2 m` cells) `>= 6.4 m` trees, palms, giant mushrooms and masonry structures remain intact while sub-cell undergrowth/moss noise disappears.

## What this plan does NOT do

- Does not change warm `--source cave` `near` pre-roll (`4.48 s` vs `3.0 s`) or `70–140 ms` bake-step intervals during the loading screen (`docs/backlog/performance-and-frame.md`).
- Does not drop or compress resident CPU `ClipChunk`s during `96 m/s` `r_full = 32` turbo flight (`docs/backlog/performance-and-frame.md`).
- Does not add background runtime pipeline compilation for mid-session live setting toggles after Frame 0; once warmed at startup and persisted in `ShaderCache`, subsequent launches hit the disk cache directly.

## What this removes

- Removes the stale 3-level `[Growth; 3]` cap in `apps/ruins::Bounded` left behind when `CLIP_LEVELS` widened from `3` to `5`.
- Removes all `7` hardcoded `cache: None` render-pipeline call sites in `crates/svet-render/src/`.
- Removes the `0.0 deg -> 10.0 deg` startup-to-Frame-0 `StreamView` cone mismatch between `apps/flythrough/src/run/loading/pre_roll.rs` and `apps/flythrough/src/run/frame.rs`.
- Removes `L4..L5` `Moss`/`Stain` `Halo` allocations and sub-2-cell `FarCopy` scatter evaluations (`< 3.2 m` at `L4`, `< 6.4 m` at `L5`).

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields, `+0` Cargo dependencies).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-29 | owner / orchestrator | 2 | Ensure the main UI thread never freezes during startup or in-process `--source` switches: run all pipeline warm-up and `ShaderCache` disk writes on the background `startup::Build` worker with live per-pipeline progress (`"<done> / <total> pipelines"`), poll `Pending::StreamBuilding` behind loading frames instead of blocking `App::init`, and keep `Stage::Far` `mirror.sync` time-sliced under `--loading-screen on`. |
| 2026-12-29 | orchestrator | 3 | Pre-emptively add `apps/nepal/tests/cpu.rs` (and `apps/ruins/tests/cpu/vegetation.rs`) to Phase 3 `Files touched` (`taken on the recommendation, orchestrator, 2026-12-29`): `FarCopy::build`'s `level >= 4` sub-2-cell cutoff deterministically drops sub-cell alpine boulders/cushions at `L4..L5` while keeping `near`, `L1..L3` and `macro` pinned hashes bit-identical. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Device-scoped `ShaderCache` and atomic OS cache persistence | dev | done (warm `building the pipelines` `96.5 ms` vs `30,547.3 ms` cold, `0.0032x`, RTX 3080 Laptop; `gpu_cache` pass RTX + lavapipe) |
| 2: Capability-driven background warm-up, per-pipeline loading progress and non-blocking main thread | dev | done (`gpu_cache` 5/5 pass RTX+lavapipe `(0, 0)` Frame-0/1 compiles; RTX cold/warm handoff `212/231 ms <= 250 ms`, `--loading-screen on` `p95 27.4 ms <= 40 ms`, `40 ms` `100% done -> Frame 0`) |
| 3: `L4..L5` `Bounded` early-out, `Decoration::MAX_COARSE_LEVEL` and cell-scale `FarCopy` cutoff | dev | done (`ruins` L5 `far ground` `637 ms` / stage `795.8 ms <= 3.0 s` on RTX 3080 Laptop + Ryzen 9 5900HS; `decorate/mod.rs` `1,164` lines) |
| 4: Frustum-first clip priority, steady startup `StreamView` and `docs/nfr.md` readings | dev | done (RTX 3080 Laptop: warm pipelines `160.6 ms` `0.0050x` cold, handoff `32–222 ms <= 250 ms`, `ruins` L5 `far ground` `324–1,244 ms <= 3.0 s`, `+6,676` `Tier::Full` chunks over Frames `1..=180`, `+0 B` VRAM; lavapipe `gpu_far_field`/`gpu_load_light`/`gpu_loading` pass) |

### Notes

- Phase 1: touched additional files inside named crate `apps/flythrough` (`src/setup.rs`, `src/run/loading.rs`, `src/run/tour.rs`, `src/test_support/{settings.rs,unit.rs}`, `src/report/tests.rs`, `tests/{profiler.rs,cpu/path.rs}`) to wire `pipeline_cache` into `Flythrough`/`Run`/`Build::spawn` and `pipeline_cache_status` into `RunReport` + tests; ran the `--report` RTX check with `--source ruins --path ruins` because `--report` requires `--path`.
- Phase 2: touched additional files inside named crates `crates/svet-render` (`src/{gpu_util.rs,precip.rs,lightning.rs}`, `src/frame/{marcher.rs,readings.rs}`) and `apps/flythrough` (`src/{setup.rs,run/tests.rs}`) to expose `debug::{pipelines_finished, startup_pipeline_count}`, `Precip`/`Lightning`/`Marcher` warm-up hooks and `GfxPlan`/`Flythrough` struct fields.
- Phase 3: touched additional files inside named crate `crates/svet-world` (`src/source/mod.rs` for `pub(crate) fn default_coarse_halo`, `src/decorate/sites.rs` to move `find_anchors` keeping `decorate/mod.rs` at `1,164 <= 1,200` lines, and `src/plant/far/tests.rs`); fixed a clippy `doc_lazy_continuation` warning in `crates/svet-render/tests/gpu_cache.rs`.
- Phase 4: touched additional files inside named crates `crates/svet-runtime` (`src/far.rs` test `stream_view_widens_with_margin`) and `apps/flythrough` (`src/run/loading.rs` `residency_step` `VIEW_MARGIN_DEG` and `src/run/far.rs` test `the_cone_with_no_margin_holds_every_clip_chunk_the_frame_meets`) to keep startup `StreamView` margin uniform from `Stage::Residency` through Frame 0 and align unit tests with frustum-filtered `far_ground`.
- Close-review follow-up: re-blessed `apps/flythrough/tests/golden/{nepal_amadablam.png,nepal_tarn.png}` on lavapipe after visually verifying crisp ridges and zero sky holes (`gpu_nepal_golden` `3/3` pass without `SVET_BLESS`), and updated the two `Stage::Far` sync-budget comments in `apps/flythrough/src/run/loading/pre_roll.rs`.

### Close triggers

- **Public API changed:** `svet_render::{ShaderCache, CacheStatus, ColdReason, FrameWarmup}`, `Frame::prepare_startup`, `svet_render::debug::{render_pipelines_created, pipelines_finished, startup_pipeline_count}`, `svet_world::decorate::Decoration::MAX_COARSE_LEVEL`
- **Budget readings:** recorded in `docs/nfr.md` (§5, §7), `docs/nfr/{05-streaming,07-startup-and-build}.md`, and `docs/plans/logs/0212.md` (RTX 3080 Laptop + Ryzen 9 5900HS, exclusive perf lock): warm Rich pipelines `160.6 ms` vs `31,910.4 ms` cold (`0.0050x <= 0.10x`, `<= 2.0 s`), Frame-0 handoff `32 ms` (`--loading-screen on`) / `191–222 ms <= 250 ms` headless (`0` Frame-0/1 compiles), `ruins` L5 `far ground` `324–1,244 ms` (stage `396.6–1,426.3 ms <= 3.0 s`), `+6,676` `Tier::Full` chunks across Frames `1..=180` (`0` rekeys), `+0 B` steady VRAM (`636.6 MB` targets, `3,489 MB` mirror)
- **Tip check:** `tip check exit 0 at 9e8aabb24` (`scripts/lane.sh tip`: 7/7 sole tests pass on lavapipe in `64.5 s`, `node scripts/ci-cheap.mjs` `24/24` passed, `cargo deny check` ok; full workspace `quick` `2,301/2,301` + doctests pass)
- **Outstanding `human` phases:** none

## Followups
