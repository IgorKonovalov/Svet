# Backlog: Performance and the frame

GPU shader, far-raster, mirror sync, bake thread, startup and unpicked-arm entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0110`, `0190`, `0191`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## 300+ rigid-body / entity scaling: partitioned SAH BVH, per-brick `WorldBox` cache and off-thread solver (owner, 2026-12-21, updated 2026-12-27)

[Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md) adds front-to-back `EntityMirror` BVH traversal and block-occupancy caching, and [Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) narrows `BodyWorld::step` to `O(active)` bodies alongside sleeping props. Remaining levers for dense `300+`-body active piles (`MAX_ENTITIES = 512`) and `5 cm` mega-structure demolition (`~/Work/svet-live-archive/owner-stills/plan-0204/0204-p5-run1-notre-dame-demolish-freeze.jpg`, where detaching a `34`-chunk / `464,698`-voxel spire body `#2` + `173` fragments wedged inside Notre-Dame pushed empty-click `carved: nothing` raycasts from `1.1 ms -> 70.2 ms`, `gpu` from `16.5 ms -> 69.2 ms`, and `main` fixed-step physics catch-up ticks to `333.8 ms`, `max 4,968.6 ms`): (1) accelerate CPU `svet-entity` / `carve_body` dynamic-body ray queries with a **2-level brick-occupancy DDA + entity BVH** so empty/miss clicks never linearly scan `465k`-voxel body prefabs (`70 ms -> < 0.1 ms`); (2) cap per-frame fixed-step `Op::BodyStep` catch-up substeps and force wedged low-displacement compound islands to sleep (alongside [Plan 0205](../plans/done/0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md)'s dead-weight masonry comminution + [Plan 0196](../plans/done/0196-gpu-micro-rubble-litter-and-contact-events.md)'s GPU micro-rubble replacing indestructible `3,072`-brick stone mega-bodies) plus cached greedy-merged `svet-physics::collect_world_boxes` per `(ChunkCoord, slot, gen)`; (3) switch CPU `EntityMirror` BVH build to a **dirty-sector / static-vs-awake partitioned binned SAH BVH** ([`../references/massive-dynamic-foliage-and-partitioned-bvh.md`](../references/massive-dynamic-foliage-and-partitioned-bvh.md)), cap `entity_march` reach on secondary `sky_ray`s, frustum/distance-cull sleeping distant props, and add swept sun-shadow caster culling; (4) move `Server::tick`, Wasm logic and entity movers to a dedicated tick thread (`TICK_CAP = 4`).
**Pick up:** dedicated physics/entity scaling pass alongside [Plan 0196](../plans/done/0196-gpu-micro-rubble-litter-and-contact-events.md) and [Plan 0205](../plans/done/0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md).

## Release `overflow-checks` in the headless crates: one reading of its cost (owner, 2026-12-15)

Enabling `overflow-checks = true` for `svet-world`, `svet-sim`, `svet-physics` and `svet-net` in `[profile.release]` closes silent integer-wrap divergence between dev and release builds (`2026-12-15-weekly.md` question 6b). Needs one interleaved ABBA pair on `svet-world` edit benches and one `flythrough` streaming run under `perf-lock.sh exclusive` so the owner can judge the measured ratio.
**Pick up:** next exclusive CPU/frame benchmark batch.

## Outdoor porous far-raster quad count past 1 km (2026-12-05, updated 2026-12-25)

RTX 3080 `Floor` `hit + far raster` now meets `<= 3.0 ms` across all settled 3-level (`1 km`) outdoor scenes (`2.132 ms` grown `sizes` forest, `2.302 ms` `ruins lake`, `1.767 ms` `castle nave` at `fdafa4f8`), and [ADR-0136](../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md) retires the RENOIR iGPU gate. When `CLIP_LEVELS` widens past `3` (`2–6 km` horizons after [Plan 0166](../plans/done/0166-mountains-with-kilometre-relief.md)), revisit coplanar/sub-pixel porous foliage quad reduction and transmittance-matched coarse canopy proxies past level 1 ([`../references/massive-dynamic-foliage-and-partitioned-bvh.md`](../references/massive-dynamic-foliage-and-partitioned-bvh.md)) to keep `MeshPool` VRAM and `far raster` flat.
**Pick up:** if [Plan 0201](../plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md)'s 5-level clipmap or [Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md)'s flat needle pads push porous `far raster + hit` toward §2's `3.0 ms` primary budget.

## Smaller `gpu_far_field` rigs under the 10 s gate line (Plan 0033 close, 2026-12-11)

Twenty `gpu_far_field` tests sit in `soak` (`10–71 s` on lavapipe). Writing compact `< 10 s` 1-level, narrow-window gate variants for core far-clip claims brings them into every close gate instead of weekly soak only.
**Pick up:** next `gpu_far_field` feature plan.

## The bake thread's feed on the RTX: the step against the frame (2026-11-26)

RTX Floor feeds `0.58–0.61` of the drain slice per frame (target `>= 0.85`, forest settled in `17.9–19.0 s` vs `10 s` line in `docs/nfr.md` §2). Candidate levers after [Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md) Phase 4's `BakeQueue` linear-scan cuts: multi-frame planned submits per bake step, persistent snapshot sets across steps, and march-touched chunk priority bits.
**Pick up:** next dedicated `BakeQueue` throughput plan.

## Work off the render thread (2026-11-26)

Two remaining render-thread offloading items from `2026-11-26-work-off-the-render-thread.md` (off-render-thread `Server::tick` is tracked under `300+ rigid-body / entity scaling` above):
- Move `Acoustics::update` (`0.74 ms` at 32 sources) to a background worker when a consumer runs dozens of moving sources.
- Run live `--source` world switches asynchronously off the render thread so the window stays responsive during rebuilds.

## Start-up: cold first start, warm cave pre-roll and loading stutter (2026-11-16 to 2026-12-19)

Plan 0147 cut startup compute pipelines from `13` to `6` via `OnceLock`, [Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md) parallelizes `Fsr2::new`'s 8 pipeline compiles, and [Plan 0212](../plans/done/0212-pipeline-cache-frame-0-warm-up-and-clip-priority.md) ([ADR-0150](../adrs/0150-device-pipeline-cache-frame-zero-warmup-and-frustum-first-clip-priority.md)) shipped device-scoped OS `ShaderCache` persistence (`160.6 ms` warm `--profile rich`) and background `Frame::prepare_startup` warm-up (`0` Frame-0 lazy compiles, `32 ms` handoff). Still open in `docs/nfr.md` §7: first-ever uncached driver compile before `ShaderCache` warms (`light` pipeline ~19–32 s cold), warm `--source cave` under `near` (`4.5 s` vs `3.0 s` line), `70–140 ms` bake-step frame intervals during the loading screen, and the `0154` window first-move stagger right after window open (capture a headless `--profiler-dump` with `--pan 4` at frame 10 without `--settle-far` to pinpoint the spike scope).
**Pick up:** before packaging the next public `svet-tester` release archive or on the next streaming/startup pass.

## Small residencies: `--residency 3,4` hang and `2,3` / `4,6` pre-roll cap (2026-11-20)

Headless runs at tiny residencies (`--residency 3,4`, or `2,3` / `4,6 --near 0`) hang or hit the `120 s` pre-roll cap because the pre-roll wait condition expects chunks outside the tiny window (`logs/0032.md`, `logs/0075.md`).
**Pick up:** clamp pre-roll wait radius to `r_full` before any consumer or test rig uses `r_full < 6`.

## Unpicked arms, each with the date it leaves by (owner, 2026-12-15)

Standing close-review expiry ledger (`2026-12-15-weekly.md` question 2a):
- **Expires `2026-12-28` (Plan 0034):** `WaterReflection::Off` (`--water-reflection off` CLI token drops in [Plan 0189](../plans/done/0189-dead-rigs-examples-profiler-interning-and-gate-scripts.md), and the `svet-render` enum variant drops right after Plans `0189` and `0190` merge).
- **Never expires:** `EntitySunShadow::Off` (explicit shadow-off preset, Plan 0140 answer 4a).

## GPU device-lost and uncaptured-error handling (owner, 2026-12-20)

Neither `crates/` nor `apps/` registers `wgpu::Device::on_uncaptured_error` or `set_device_lost_callback`, so a Windows TDR driver reset, GPU hang or VRAM OOM hits `wgpu`'s default panic handler or `.expect(...)` in `readback.rs` / `readback_ring.rs`. Register explicit handlers and surface a typed `RenderError::DeviceLost` (and clean diagnostic exit in apps) so consumers can recover or save state instead of aborting.
**Pick up:** before `v1.0` / first consumer shipping on Windows or next `svet-render` / `svet-app` resilience plan.

## Shader VGPR and subgroup occupancy register-pressure audit (owner, 2026-12-25)

Heavy ray-marching and volumetric WGSL compute shaders often sit near a GPU hardware VGPR wave-occupancy step function (`@3merillon` *mote* / `@andreintg` *Unbound* reference, where cutting density-march register spills halved RTX 3080 frame times). Dump compiled pipeline executable statistics (`VK_KHR_pipeline_executable_properties` / `RADV_DEBUG=shaderstats` on RADV and Nsight Compute on RTX 3080) across `hit.wgsl`, `shade.wgsl`, `entity.wgsl`, `froxel_*.wgsl` and `cloud_*.wgsl` to pinpoint register spills and live-variable peaks, tightening loop-carried temporaries or narrow structs where crossing a VGPR tier lifts active waves per CU/SM.
**Pick up:** alongside or immediately after [Plan 0110](../plans/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) (`SHADER_F16`) once M10 Look shaders settle.

## Open-air low-sun far-slice froxel shadow amortization (Plan 0180, 2026-12-26)

On RTX 3080 Laptop 1080p ([Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md), `c2b49862`), `froxel_depth + froxel_scatter + froxel_integrate` meets `<= 0.85 / 1.65 ms` on `castle` (`0.734 / 1.251 ms`) and `cave` (`0.376 / 0.517 ms`), while open-air low-sun `ruins` (`1.448 / 2.332 ms`) and `forest` (`1.407 / 2.511 ms`) keep total GPU `9.8–13.0 ms <= 16.6 ms` because surrounding canyon ridges and multi-layer canopy prevent `froxel_sun_clears_window_mip5` from early-accepting. Amortizing far `[24 m, 96 m]` open-air sun-shadow slices across 2 frames (checkerboard temporal update) or switching far slices to coarser mip-level DDA walks should cut open-air `froxel_scatter` under `0.85 / 1.65 ms` without changing indoor shaft sharpness.
**Pick up:** alongside [Plan 0181](../plans/0181-volumetric-fire-plumes-and-editor-media-placement.md) or [Plan 0110](../plans/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) (`SHADER_F16`).

## 96 m/s `r_full = 32` `take arrivals` / `world.changes` pull contention and CPU `ClipChunk` retention (Plan 0204 close, 2026-12-27)

[Plan 0204](../plans/done/0204-bounded-streaming-sync-eviction-and-bake-slots.md) ([ADR-0143](../adrs/0143-bounded-streaming-sync-evicting-image-pool-and-active-ring-bake-store.md)) cut `stream: request chunks` p50 `35.25 -> 3.04 ms`, `mirror sync: take image` `6.60 -> 0.000 ms`, `far` p99 `-42%..-66%`, `notre-dame` `alloc` p50 `7.24 -> 0.02 ms`, `slotless_stops` `264–268 -> 0`, and CPU `World + active-ring BakeQueue/Store` `VmHWM` on `r_full = 32` `notre-dame` to `1.388 GB <= 4.0 GB`. Two remaining `96 m/s` `r_full = 32` bottlenecks remain: (1) under continuous headless `96 m/s` `--glide`, `~1,600` chunk arrivals/frame spend `15.7 ms` in `stream: take arrivals` (`WorldStore::write_lock` batch insert/evict) and `12.1 ms` in `mirror sync: pull` (`world.changes` lock contention against stream workers), pushing headless `--glide` `update + poll + sync` p50/p99 to `14.5–44.2 / 47.3–95.7 ms` (interactive `beach` p50 `0.018 ms`, `0` frames `> 100 ms`); (2) full-RTX Linux `notre-dame --settled-start` `VmHWM` reads `10.74 GB` (vs `11.31 GB` base) due to `~5.01 GB` NVIDIA Vulkan host-backed buffers plus `133,419` resident CPU `ClipChunk`s (`L1..L3`). Slice `take arrivals` / shard `world.changes` pull lock and cap/drop CPU `ClipChunk`s after `ClipMesh` upload alongside [Plan 0201](../plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md)'s `r_clip` narrowing.
**Pick up:** alongside [Plan 0201](../plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md) or the next streaming-throughput pass.
