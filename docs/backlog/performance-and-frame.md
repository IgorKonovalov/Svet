# Backlog: Performance and the frame

GPU shader, far-raster, mirror sync, bake thread, startup and unpicked-arm entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0110`, `0158`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## 300+ rigid-body / entity scaling: partitioned SAH BVH, per-brick `WorldBox` cache and off-thread solver (owner, 2026-12-21, updated 2026-12-23)

Owner observed frame lag appearing past `300+` live rigid bodies in Plan `0172`'s window (`MAX_ENTITIES = 512`; persistent `Prop` bodies never auto-settle while `Debris` settles at `128`). Three scaling levers identified: (1) `EntityMirror` rebuilds a single centroid median-split BVH every frame and walks it up to `3x`/pixel (`hit`, `sun_visibility_3d`, `sky_ray`), causing wide leaf AABB overlap and full-tree rebuilds in dense `300+`-body piles — switch CPU build to a **dirty-sector / static-vs-awake partitioned binned SAH BVH** (compute analog of HPG 2026 PTLAS, [`../references/massive-dynamic-foliage-and-partitioned-bvh.md`](../references/massive-dynamic-foliage-and-partitioned-bvh.md), rebuilding and uploading only spatial sectors or the dynamic sub-tree containing awake/moving bodies while sleeping `Prop` sectors stay untouched), cap `entity_march` reach on secondary `sky_ray`s, frustum/distance-cull sleeping distant props, and add swept sun-shadow caster culling (rejecting off-screen entities whose AABB swept away from the sun down to the shadow floor misses the camera frustum, per `corporateshark/lightweightvk_ai` `cd825b6`); (2) `svet-physics::collect_world_boxes` re-extracts and greedy-merges `Brick::Full` masks per awake body each tick without caching per `(ChunkCoord, slot, gen)`; (3) `Server::tick` runs synchronously on the render thread (`TICK_CAP = 4` catch-up amplification).
**Pick up:** dedicated physics/entity scaling pass alongside or right after [Plan 0184](../plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) / Physics Slice 2.

## Portable on the baseline iGPU misses its 33.3 ms line while the view loads (RENOIR, 2026-12-16, updated 2026-12-19)

Post-0143/0144/0149 RENOIR night batch (`f42e3c63`, `Portable` `1280x720 --settle-far --frames 600`, uncapped): settled wall p50 **meets** `33.3 ms` in both forest (`25.17 ms`, GPU sum `21.68 ms`: `far raster` `11.09`, `hit` `3.30`, `temporal` `2.28`) and ruins (`22.79 ms`, GPU sum `19.41 ms`: `far raster` `5.09`, `hit` `4.78`, `temporal` `3.27`), and ruins `while in view waits` meets at `31.57 ms`. Still open: forest tier-2 `in view` refinement (`36.65 ms` wall p50: CPU `8.79` + Portable `6.0 ms` bake drain slice + `far raster` `11.09 ms`) and an un-pre-rolled quiet `--path outdoor` flight re-read after Plans `0151`, `0156` and `0161`.
**Pick up:** quiet `--path outdoor` RENOIR flight re-read and Plan `0161` post-merge RADV RENOIR `Portable` close check (Plans `0156` and `0161` closed), plus porous far-copy quad cuts or Portable bake-slice tuning if forest loading stays over `33.3 ms`.

## Release `overflow-checks` in the headless crates: one reading of its cost (owner, 2026-12-15)

Enabling `overflow-checks = true` for `svet-world`, `svet-sim` and `svet-net` in `[profile.release]` closes silent integer-wrap divergence between dev and release builds (`2026-12-15-weekly.md` question 6b). Needs one interleaved ABBA pair on `svet-world` edit benches and one `flythrough` streaming run under `perf-lock.sh exclusive` so the owner can judge the measured ratio.
**Pick up:** next exclusive CPU/frame benchmark batch.

## Outdoor primary rays + porous far raster on RTX and RENOIR (2026-12-05, updated 2026-12-19)

Consolidates "The hit pass with no far field reads over its 3.0 ms line" and "The far raster is half the RENOIR's march": after Plans `0143`, `0144` and `0149`, RTX Floor `hit + far raster` reads `3.41 ms` forest (`0.88 + 2.53`, porous crowns), `3.12 ms` hills (`1.55 + 1.56`) and `2.19 ms` ruins (`1.22 + 0.97`), while RENOIR Portable `far raster` reads `5.09 ms` ruins and `11.09 ms` forest (`3.83 M` level-1 porous quads).
**Pick up:** [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md)'s grown `sizes` default met `2.182 ms <= 3.0 ms` on RTX Floor (`d5c6971b`, loaded indicative; post-merge RADV RENOIR night batch owed); revisit if RENOIR Portable forest raster or >1 km scaling needs coplanar/sub-pixel porous quad reduction, transmittance-matched coarse canopy proxies past level 1, or profile-adaptive LOD/wind budgets ([`../references/massive-dynamic-foliage-and-partitioned-bvh.md`](../references/massive-dynamic-foliage-and-partitioned-bvh.md)).

## Smaller `gpu_far_field` rigs under the 10 s gate line (Plan 0033 close, 2026-12-11)

Twenty-one `gpu_far_field` tests sit in `soak` (`10–71 s` on lavapipe). Writing compact `< 10 s` 1-level, narrow-window gate variants for core far-clip claims brings them into every close gate instead of weekly soak only.
**Pick up:** alongside [Plan 0160](../plans/done/0160-stamped-castle-far-field-and-shared-prefabs.md) when editing `gpu_far_field`.

## A LOD chunk is a full generation, mipped: the LOD shell from the coarse path (2026-12-02)

`svet-world` `stream/workers.rs::load_lod` generates all `~40,750` `Tier::LodOnly` chunks (`r_full 16..r_lod 24`) at full `64^3` detail before downsampling. Sampling `WorldSource::coarse_chunk` at level 1 where supported could cut shell worker CPU `1.6x–5x`.
**Pick up:** only if `Tier::LodOnly` generation still shows up in fast-flight traces after Plan 0150's band/cache cuts and [Plan 0161](../plans/done/0161-view-ordered-streaming-and-atomic-parent-hold.md)'s view-ordered streaming.

## The live queue's slice in a flight (2026-12-02)

Plan 0124 Phase 5 measured ~250 chunks baked/s in flight once unbaked faces held stable sky estimates.
**Pick up:** only if a live flight window after Plans `0155` and `0156` shows visibly slow bake catch-up.

## A long pre-roll fills the workers' 64 MiB image cap, and a start race (2026-12-02)

When the mirror workers' pre-packed slot-image buffer hits its `64 MiB` cap during long pre-rolls (`1.9–3.3 %` refused in cave bench), `sync` falls back to inline packing on the render thread, and switched outdoor starts occasionally hit a slow candidate-rescoring path.
**Pick up:** add farthest-chunk eviction to the `64 MiB` worker image pool on the next streaming/startup pass.

## The bake thread's feed on the RTX: the step against the frame (2026-11-26)

RTX Floor feeds `0.58–0.61` of the drain slice per frame (target `>= 0.85`, forest settled in `17.9–19.0 s` vs `10 s` line in `docs/nfr.md` §2). Candidate levers: multi-frame planned submits per bake step, persistent snapshot sets across steps, and march-touched chunk priority bits.
**Pick up:** next dedicated `BakeQueue` throughput plan.

## Work off the render thread (2026-11-26)

Three parked items from `2026-11-26-work-off-the-render-thread.md`:
- Move `Acoustics::update` (`0.74 ms` at 32 sources) to a background worker when a consumer runs dozens of moving sources.
- Run server tick, Wasm logic and entity movers on a dedicated tick thread when the first consumer decouples tick rate from render frames.
- Run live `--source` world switches asynchronously off the render thread so the window stays responsive during rebuilds.

## Start-up: cold first start, warm cave pre-roll and loading stutter (2026-11-16 to 2026-12-19)

Plan 0147 cut startup compute pipelines from `13` to `6` via `OnceLock`, and Plan 0150 cut `--woods sizes` to `611 ms` and `--castle` to `1.54 s`. Still open in `docs/nfr.md` §7: cold NVIDIA driver first-compile (`light` pipeline ~19 s cold), warm `--source cave` under `near` (`4.5 s` vs `3.0 s` line), and `70–140 ms` bake-step frame intervals during the loading screen.
- **First-move stagger right after window open (owner, 2026-12-19, window `0154`):** trying to move immediately after a live window opens causes one large stagger/freeze, after which flight is smooth. Unattributed: candidates are initial streaming/bake drain still saturating CPU/GPU (`full residency ~30 s`), first focus-chunk/frustum rescore + `sync`/`far_raster` burst on first camera motion, or first-frame `dt`/mouse-grab hitch. Capture a headless `--profiler-dump` with an early move/pan (`--pan 4` at frame 10 without `--settle-far`) to pinpoint the exact spike scope.
**Pick up:** before packaging the next public `svet-tester` release archive or on the next streaming/startup pass.

## Small residencies: `--residency 3,4` hang and `2,3` / `4,6` pre-roll cap (2026-11-20)

Headless runs at tiny residencies (`--residency 3,4`, or `2,3` / `4,6 --near 0`) hang or hit the `120 s` pre-roll cap because the pre-roll wait condition expects chunks outside the tiny window (`logs/0032.md`, `logs/0075.md`).
**Pick up:** clamp pre-roll wait radius to `r_full` before any consumer or test rig uses `r_full < 6`.

## Unpicked arms, each with the date it leaves by (owner, 2026-12-15)

Standing close-review expiry ledger (`2026-12-15-weekly.md` question 2a):
- **Scheduled for removal in [Plan 0158](../plans/0158-settings-split-and-expired-arm-removal.md) (after `2026-12-22`):** `EntityLight::Own`, `SkyNormal::Face`, `ShadowWalk::Full`, `StoreRead::Normal`, `LightWeights::Face`, `YoungFilter::Edges`, `HistoryKill::Gradient` (`gradient.wgsl`, strata target, `--history`), and off-default rows `light_history_far`, `sky_rays`, `sky_history`, `key_history`, `candidates`, `sky_bounce`, `column_wait` (`Penumbra`, `KeyFar`, `KeyFarMix`, `KeyCover` and `FarSunStep` retired by [Plan 0156](../plans/done/0156-unified-3d-sun-walk-and-static-normals.md)).
- **Expires `2026-12-28` (Plan 0034):** `WaterReflection::Off` (diagnostic reflection-off override; `Sky`, `CoarseTrace` and `FullTrace` are the profile defaults for `Portable`, `Floor`/`Performance`/`High` and `Rich`).
- **Never expires:** `EntitySunShadow::Off` (slow-adapter switch, Plan 0140 answer 4a).

## Frame ledger refresh and worker refocus (2026-11-10, 2026-12-02)

`docs/nfr/02-frame-budget.md`'s old `2026-10-31` scenario table predates list lights and the bake slice (refresh on the next full NFR §2 quiet sweep, alongside an uncapped evicting cave-glide reading of Plan 0151's 1D light-range eviction); `svet-world` worker-side residency refocus (`Plan 0117`) remains parked unless `poll` lock contention ever appears in traces.

## GPU device-lost and uncaptured-error handling (owner, 2026-12-20)

Neither `crates/` nor `apps/` registers `wgpu::Device::on_uncaptured_error` or `set_device_lost_callback`, so a Windows TDR driver reset, GPU hang or VRAM OOM hits `wgpu`'s default panic handler or `.expect(...)` in `readback.rs` / `readback_ring.rs`. Register explicit handlers and surface a typed `RenderError::DeviceLost` (and clean diagnostic exit in apps) so consumers can recover or save state instead of aborting.
**Pick up:** before `v1.0` / first consumer shipping on Windows or next `svet-render` / `svet-app` resilience plan.
