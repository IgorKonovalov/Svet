# 0152: Runtime boundary, editor decoupling and shader overrides

> **Status:** done, 2026-12-19
> **Milestone:** M10 — Engine polish & audit Wave 3
> **ADRs:** ADR-0001, ADR-0093, ADR-0107, ADR-0115
> **Runs:** Wave 3 architecture boundary lane, after [0151](0151-mirror-sync-light-ranges-and-frame-cpu.md) merges; closes the [2026-12-17 deep audit](../../reviews/2026-12-17-deep-audit.md) units before [0146](../0146-a-video-showcase-offline-path-takes.md).

## Goal

Promote multi-crate world/far-field/settle runtime glue and the game-agnostic `svet-inspect`
protocol + profiler collector out of `apps/flythrough` into `crates/svet-runtime` so external
consumers (`voxel-roguelite`) and `svet-editor` no longer copy or link the testbed, eliminate
fragile `.replace()` WGSL text surgery in `svet-render`, and split near-cap hot files
([2026-12-17 deep audit](../../reviews/2026-12-17-deep-audit.md) section 3). Every phase preserves
rendered output and wire behaviour bit-for-bit and adds zero knobs.

## Phases

### Phase 1 — Stable `GpuWorld` far reads, `svet_runtime::edit` and `streaming::step_world`

**Owner skill:** `dev`

**What:** Promote `far_stats`, `clip_mirrored` and `far_unmirrored_in_view` from `svet_render::debug` to stable methods on `GpuWorld`. Add composable borrow-based `svet_runtime::edit::note_edit` (4-way `CoarseGrid`, `WalkableMap`, `Streamer::note_edits`, `Frame::invalidate`) and `svet_runtime::streaming::step_world`, rewiring `apps/flythrough` and `crates/svet-runtime/examples/streamed.rs` (plus [docs/consumer-guide.md](../../consumer-guide.md)).

**Done when:**
- A `svet-runtime` integration test exercises `edit::note_edit` and `streaming::step_world` end-to-end on a streamed world edit, asserting `CoarseGrid`, `WalkableMap`, `Streamer` clip overlay and `Frame` edit invalidation all update together.
- `crates/svet-runtime/examples/streamed.rs`, `gpu_runtime_example` and `node scripts/check-guide-examples.mjs` pass.

### Phase 2 — Far-field policy and headless `Settle` in `svet-runtime`

**Owner skill:** `dev`

**What:** Move engine-generic far-field policy (`far_levels`, `clip_residency`, `switch_t` over `CHUNK_EDGE`, `stream_view`, `swept_view`, `far_mirror_config` and per-frame `FarStep`) into `svet_runtime::far`, and move `Settle` / `Watch` / `FarRead` stall detection into `svet_runtime::startup`, rewiring `apps/flythrough/src/run/{far,settle,loading,pilot}.rs` off `svet_render::debug` and updating `check-surface.mjs` pins.

**Done when:**
- `apps/flythrough/src/run/{far,settle,pilot}.rs` and `run/loading/pre_roll.rs` make zero calls to `svet_render::debug::{far_stats, clip_mirrored, far_unmirrored_in_view}` for run-loop decisions.
- Unit tests in `svet-runtime` cover `switch_t`, `Watch::stuck`, `Watch::far_stalled` (`FAR_STALL_SYNCS`) and `settled_after`, `node scripts/check-surface.mjs` passes with zero shared root names across crates, and `flythrough` `--settle-far` tests pass unchanged.

### Phase 3 — Game-agnostic `svet_runtime::inspect`, `profiler` collector and decoupled `svet-editor`

**Owner skill:** `dev`

**What:** Move the game-agnostic `svet-inspect` line protocol (`Session`, `Server`, `Host`, `Glance`, `Hold`, `Roles`) and `Counting` / puffin profiler dump helpers into `svet-runtime`. Parameterize `svet_editor::app::Editor<A: InspectApp>` and gate `apps/editor`'s `flythrough` dependency behind its default binary feature so `svet_editor` (`--no-default-features`) compiles and tests without `flythrough`.

**Done when:**
- `cargo test -p svet-editor --lib --test cpu --no-default-features` passes and `cargo tree -p svet-editor --no-default-features` contains no `flythrough` edge, proving an external game can embed `svet_editor::app::Editor` over its own `InspectApp` + `svet_runtime::inspect::Host`.
- `cargo test -p svet-editor` (default binary + `gpu_editor`) and `flythrough` `--inspect` / `--profiler-dump` integration tests pass with identical wire replies and report JSON.

### Phase 4 — WGSL `override`s and adapter modules replacing `.replace()` surgery, plus hot-reload

**Owner skill:** `dev`

**What:** Replace `bake/pipeline.rs` `replace_once` with 3-line `lod_origin_chunk` / `light_table_at` adapter modules, replace `upscale.rs` `hdr_variant` `.replacen` with `override HDR_TARGET: bool` and 1-line `target_tex` binding modules, replace `compose.rs` `ARMS_BEGIN`/`ARMS_END` stripping with `override WALK_ARMS: bool`, and extend `Frame::reload_shaders` to cover `fsr2`, `far_raster`, `far_sun`, `sky` and `exposure`.

**Done when:**
- `crates/svet-render/src/` contains zero WGSL `.replace(` / `.replacen(` calls and zero `ARMS_BEGIN` / `ARMS_END` comment-stripping loops, and `Composed::locate` maps `walk.wgsl` error line numbers accurately without arm-offset drift.
- `shader_sources` validation, `the_bake_module_reads_the_entrys_job`, hot-reload tests for `fsr2` / `far_raster` / `exposure` / `sky`, `gpu_bake`, `gpu_upscale` and `gpu_golden` pass unchanged on lavapipe.

### Phase 5 — Split `gpu_world/far.rs` and `frame/pipelines.rs` under cap and close Wave 3

**Owner skill:** `dev`

**What:** Split `crates/svet-render/src/gpu_world/far.rs` into focused submodules under `gpu_world/far/` (`mod.rs`, `sync.rs`, `readings.rs` beside `flush`, `free`, `pool`, `ranges`) and split `PASSES` / reload helpers out of `frame/pipelines.rs` so every `svet-render` and `flythrough/src/run` file sits below 1,000 lines, verifying goldens and net LOC.

**Done when:**
- Every file under `crates/svet-render/src/gpu_world/far/`, `crates/svet-render/src/frame/` and `apps/flythrough/src/run/` is `< 1,050` lines (`node scripts/check-file-size.mjs` passes with `>= 150` lines of headroom on all touched files).
- `node scripts/ci-cheap.mjs`, `SVET_REQUIRE_SOFTWARE_ADAPTER=1 cargo nextest run --profile gate` (at close) and `cargo build -p svet-editor` pass with zero golden diffs, and `node scripts/loc.mjs` delta is recorded in `docs/plans/logs/0152.md`.

## Data shapes

```rust
// crates/svet-runtime/src/edit.rs (ADR-0107 composable borrow-based part)
pub struct EditTargets<'a> {
    pub coarse: Option<&'a mut svet_world::CoarseGrid>,
    pub walkable: Option<&'a mut svet_world::WalkableMap>,
    pub streamer: Option<&'a mut svet_world::Streamer>,
    pub frame: Option<&'a mut svet_render::Frame>,
}
pub fn note_edit(world: &svet_world::World, result: &svet_world::EditResult, targets: EditTargets<'_>);

// apps/editor/src/app.rs (decoupled from flythrough)
pub trait InspectApp: svet_app::App {
    fn resized(&mut self, gpu: &svet_app::Gpu);
    fn inspect_line(&mut self, session: &mut svet_runtime::inspect::Session, line: &str, out: &mut Vec<String>);
    fn glance(&self, dt: f32) -> Option<svet_runtime::inspect::Glance>;
    fn held(&self) -> bool;
    fn camera_basis(&self) -> [[f32; 3]; 3];
    fn notice(&self) -> Option<&str>;
}
```

`crates/svet-runtime` adds root modules `edit`, `far`, `inspect` (and optional feature-gated `profiler` turning on `profiling` + `puffin`), pinned in `scripts/check-surface.mjs`. `GpuWorld` gains stable methods `far_stats`, `far_pending`, `clip_mirrored` and `far_unmirrored_in_view` (adding zero new root type names to `svet-render`).

## Budgets

Against [docs/nfr.md](../../nfr.md) sections 2 (frame time), 7 (build/startup) and 10 (maintainability / file caps):

- **Frame & GPU cost (section 2):** `0.00 ms` regression — WGSL `override` constants (`HDR_TARGET`, `WALK_ARMS`) and static 3-line module hooks fold at pipeline creation identically to the old text replacements.
- **Consumer & editor build graph (section 7):** an external game embedding `svet-editor` with `default-features = false` drops `apps/flythrough` (`~58k` LOC + `castle`, `ruins`, `terrain`, `gilrs`, `svet-audio`, `svet-net`) from its editor dependency graph while keeping single-window `egui-wgpu` rendering (ADR-0115).
- **Code & file caps:** eliminates duplicated runtime glue between `apps/flythrough` and `crates/svet-runtime/examples/streamed.rs`, deletes three WGSL string-surgery paths, and drops `gpu_world/far.rs` (`1,142` lines), `frame/pipelines.rs` (`1,159` lines) and `apps/flythrough/src/run/frame.rs` (`1,179` lines) below `1,050` lines each.

## Risks & open questions

- **ADR-0107 composable parts (no framework loop owner):** Every new `svet-runtime` item (`edit::note_edit`, `streaming::step_world`, `far::*`, `startup::Settle`, `inspect::Session`) must borrow its inputs and return values rather than owning `World`, `Frame` or the event loop (ADR-0107 Alternative B remains rejected).
- **WGSL `texture_storage_2d` format typing:** In WGSL, storage texture formats (`rgba8unorm` vs `rgba16float`) are type tokens and cannot be parameterized by an `override`. Phase 4 pairs `override HDR_TARGET: bool` with two 1-line `@group(2) @binding(4) var target_tex` declaration modules (`composite_target_ldr.wgsl` and `composite_target_hdr.wgsl`) so zero `.replacen` calls remain.
- **Guide & surface gates:** Updating `crates/svet-runtime/examples/streamed.rs` requires updating its verbatim quote in [docs/consumer-guide.md](../../consumer-guide.md) (`check-guide-examples.mjs`) and refreshing `svet-runtime`'s pin list in `scripts/check-surface.mjs --write-pins`.

## What this plan does NOT do

- Evicting `MeshPool` quads outside the `far_limit` sphere or under finer resident clip levels — kept separate from this behavior-preserving boundary refactor and parked for the World-track far-field range plan ([world-and-streaming.md](../../backlog/world-and-streaming.md)).
- Promoting testbed-specific entity walker/spider showcase glue, audio probe ray schedules or deterministic replay CLI commands into `svet-runtime` — games own their entity and audio loops (ADR-0001, ADR-0107).
- Adding a new workspace crate (`inspect` and `profiler` live in `svet-runtime`, keeping the crate count unchanged).

## What this removes

- `replace_once`, `TABLE_READ` and `LOD_ORIGIN` in `crates/svet-render/src/bake/pipeline.rs`, `hdr_variant` `.replacen` in `crates/svet-render/src/frame/upscale.rs`, and `compose_arms` / `ARMS_BEGIN` / `ARMS_END` / `PassSpec::arms` in `crates/svet-render/src/frame/{compose,pipelines}.rs`.
- `apps/editor`'s mandatory library dependency on `apps/flythrough` (`svet_editor` compiles standalone against `svet-app`, `svet-render` and `svet-runtime`).
- Run-loop steering calls to `svet_render::debug::{far_stats, clip_mirrored, far_unmirrored_in_view}` in `apps/flythrough/src/run/`.

**Knob growth:** none (`+0` flags, `+0` material rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

None yet.

## Implementation log

- **Phase 1:** done — promoted `GpuWorld::{far_stats, clip_mirrored, far_unmirrored_in_view}` (beside `far_pending`), added composable `svet_runtime::edit::note_edit` (`EditTargets`/`EditNotes`) and `svet_runtime::streaming::{step_world, WorldStep, WorldStepResult, pressure_radii}`, rewired `apps/flythrough` and `crates/svet-runtime/examples/streamed.rs` (+ `docs/consumer-guide.md`, `scripts/check-surface.mjs` pin). Deviations: `note_edit` returns `EditNotes` (`coarse_changes`, `walkable_changes`) so callers (`flythrough`'s `Coarse::last` line and games) observe the changed cells; `svet-runtime` added `profiling.workspace = true` so `step_world` preserves `"stream: request chunks"` / `"stream: take arrivals"` scopes (and `profiler/names.rs` scans `crates/svet-runtime/src`); `apps/flythrough/src/edits.rs` dropped unused `Coarse::update`.
- **Phase 2:** done — added `svet_runtime::far` (`R_CLIP`, `VIEW_MARGIN_DEG`, `FAR_BUDGET`, `CLIP_QUADS`, `CLIP_RECORDS`, `far_levels`, `clip_residency`, `switch_t` over `CHUNK_EDGE`, `stream_view`, `swept_view`, `far_mirror_config`, `FarStep`/`FarStepDelta`) and moved `Settle`, `Watch`, `FarRead`, `SETTLE_STALL`, `FAR_STALL_SYNCS`, `IDLE_STEPS`, `settled_after` and `settle_progress_mark` into `svet_runtime::startup`. Rewired `apps/flythrough/src/run/{far,settle,pilot,far_read,hud_feed}.rs`, `run/loading/pre_roll.rs` and `streaming.rs` off `svet_render::debug::{far_stats, clip_mirrored, far_unmirrored_in_view}`, and refreshed `scripts/check-surface.mjs` (+`far`). Deviations: also replaced `svet_render::debug::{far_stats, clip_mirrored}` in `apps/flythrough/src/{streaming,run/hud_feed,run/far_read}.rs` so zero calls remain across `apps/flythrough/src/`.
- **Phase 3:** done — moved the game-agnostic `svet-inspect` protocol (`Session`, `Server`, `Host`, `Hello`, `Glance`, `Hold`, `Roles`, `DEFAULT_PORT`, `default_addr`, `parse_addr`) into `svet_runtime::inspect`, added feature-gated `svet_runtime::profiler` (`Counting`, `Allocs`, `PuffinCollector`, `PuffinDump`, `unpack_puffin_frame`, `ScopeCategory`), parameterized `svet_editor::app::Editor<A: InspectApp>` over `InspectApp` with `flythrough` gated behind default feature `flythrough`, and rewired `apps/flythrough` + `apps/editor` (`scripts/check-surface.mjs` +`inspect`). Deviations: `InspectApp` inherits `svet_app::App::resized` (no duplicate method), returns `Option<(bool, u64)>` from `held()` and `Option<[[f32; 3]; 3]>` from `camera_basis()` to match `Chrome`'s pre-run `None` states and tick display, and adds defaulted `roles(&self) -> Roles` so `Chrome` renders host menus/toolbar/keys without naming `flythrough`.
- **Phase 4:** done — removed `replace_once`/`TABLE_READ`/`LOD_ORIGIN` in `bake/pipeline.rs` (replaced by `lod_origin_camera.wgsl` + `light_table_frame.wgsl` hooks beside `bake.wgsl`), removed `hdr_variant` `.replacen` in `frame/upscale.rs` (replaced by `override HDR_TARGET: bool` + `composite_target_{ldr,hdr}.wgsl`), removed `compose_arms` / `ARMS_BEGIN` / `ARMS_END` / `PassSpec::arms` (replaced by `override WALK_ARMS: bool` in `walk.wgsl`), and extended `Frame::reload_shaders` to cover `fsr2`, `far_raster`, `far_sun`, `sky` and `exposure` with atomic validation-scope swap and `gpu_reload` tests. Deviations: Plan 0152 names `gpu_upscale` in Phase 4 Done-when; the actual test binary is `gpu_fsr2` (both `svet-render::gpu_fsr2` and `flythrough::gpu_fsr2` ran and passed).
- **Phase 5:** done — split `gpu_world/far.rs` into `gpu_world/far/{mod,sync,readings}.rs` (max `525` lines), split `frame/{pipelines,encode,far_field}.rs` (adding `pass_specs.rs`, `reload.rs`, `encode_binds.rs`, `far_field_tests.rs`; max `1,020` lines across `frame/`), and split `apps/flythrough/src/run/{frame,keys,hud_feed,tests,menu_tests,picker_tests,structure_tests}.rs` (adding `frame_prepare.rs`, `placement.rs`, `hud_state.rs`, `banner_tests.rs`, `menu_edit_tests.rs`, `picker_belt_tests.rs`, `structure_belt_tests.rs`; max `1,037` lines across `run/`), recording the `loc.mjs` delta in `docs/plans/logs/0152.md`. Deviations: also split the other files `>= 1,050` lines in `frame/` and `flythrough/src/run/` so every `.rs` file in all three directories sits `< 1,050` lines.

### Notes

- Phase 1: `edit::note_edit` returns `EditNotes` (`coarse_changes`, `walkable_changes`) rather than `()`; `svet-runtime` depends on `profiling.workspace = true` so `step_world` preserves `"stream: request chunks"` / `"stream: take arrivals"` scopes, and `apps/flythrough/src/profiler/names.rs` scans `crates/svet-runtime/src`; `docs/consumer-guide.md` prose was updated (`examples/streamed.rs` exceeds the 60-line quote cap).
- Phase 2: also replaced remaining `svet_render::debug::{far_stats, clip_mirrored}` calls in `apps/flythrough/src/{streaming,run/hud_feed,run/far_read}.rs` so zero remain under `apps/flythrough/src/`.
- Phase 3: `InspectApp` inherits `svet_app::App::resized` (no duplicate method), returns `Option<(bool, u64)>` from `held()` and `Option<[[f32; 3]; 3]>` from `camera_basis()` to preserve `Chrome` pre-run `None` states, and adds defaulted `roles(&self) -> Roles`.
- Phase 4: Plan 0152 Done-when names `gpu_upscale`; the workspace binary is `gpu_fsr2` (`svet-render::gpu_fsr2` and `flythrough::gpu_fsr2`).
- Phase 5: also split `frame/{encode,far_field}.rs` and `apps/flythrough/src/run/{frame,keys,hud_feed,tests,menu_tests,picker_tests,structure_tests}.rs` so every `.rs` file in all three target directories is `< 1,050` lines while keeping the two `heavy-cpu` tests in `structure_tests.rs` so `.config/nextest.toml` stays unchanged.

### Close triggers

- **Public API changed:** `svet-render`: `GpuWorld::{far_stats, far_pending, clip_mirrored, far_unmirrored_in_view}` (zero new root names, `55` pinned); `Frame::reload_shaders` extended to `fsr2`, `far_raster`, `far_sun`, `sky` and `exposure`. `svet-runtime`: root modules `edit`, `far`, `inspect` (pins `5 -> 8` in `scripts/check-surface.mjs`, zero shared root names), feature-gated `profiler` (`#[cfg(feature = "profiler")]`), `streaming::{step_world, WorldStep, WorldStepResult, pressure_radii}`, and `startup::{Settle, Watch, FarRead, SETTLE_STALL, FAR_STALL_SYNCS, IDLE_STEPS, settled_after, settle_progress_mark}`. `svet-editor`: `InspectApp`, `Editor<A: InspectApp>`, default feature `flythrough` (`--no-default-features` drops `flythrough`).
- **Budget readings:** `docs/plans/logs/0152.md` (ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB; pure boundary/override/split refactor, `+0` knobs; `loc.mjs` delta vs `main` `cc269d77`: `+1,250` Rust code, `+1,059` Rust test, `+213` comment, `+10` WGSL, test:code `0.75`; max file lines: `gpu_world/far/` `525`, `frame/` `1,020`, `flythrough/src/run/` `1,037`).
- **Tip check:** `tip check exit 0 at 2e03f56d` (`scripts/lane.sh phase --since main`, workspace clippy with `flythrough/wasm,profiler,far-read`, `svet-editor` clippy/test/build with `--no-default-features` and default features, `cargo fmt --all --check`, `cargo deny check`, `node scripts/ci-cheap.mjs` `20/20`; Phase 4 GPU binaries `132/132` RTX and `131/131` lavapipe; `--profile gate` left for fresh close reviewer).
- **Close review (2026-12-19, fresh session, CLOSED at `75ff487d`):** Zero stopping findings, zero major findings (one non-blocking doc-link nit in `apps/editor/src/app.rs:5`). Workspace gate `2205/2205` passed (`1218.2s`, lavapipe), sole gate `7/7` passed (`58.1s`), `svet-editor` standalone (`--no-default-features`) `9/9` passed with zero `flythrough` edges, `svet-editor` gate `16/16` passed, area soak `7/7` passed (`318.8s`, including `gpu_editor` and `gpu_inspect`), RTX check `56/56` passed (`58.3s`), doctests `21/21` passed (`2` ignored), clippy/fmt/deny/`ci-cheap.mjs` (`20/20`) all green.
- **Outstanding `human` phases:** none

## Followups

- **[0146](../0146-a-video-showcase-offline-path-takes.md) and post-audit tracks:** once `0151` and `0152` close, all seven units (A–G) of the [2026-12-17 deep audit](../../reviews/2026-12-17-deep-audit.md) are complete and the feature, showcase and world tracks resume.
- **Far-field `MeshPool` sphere-corner and covered-level trimming:** evaluate alongside the World-track far-field range plan (`A range past 1 km`).
