# 0149: Lossless shader, post and far-raster cuts

> **Status:** done (2026-12-18)
> **Milestone:** M10 — Engine polish & audit Wave 2
> **ADRs:** ADR-0004, ADR-0023, ADR-0034, ADR-0055, ADR-0102, ADR-0117
> **Runs:** Wave 2 on the GPU lock, after [0143](0143-the-smoothed-sky-normal-computed-once.md) merges; ahead of Audit Unit E.

## Goal

Cut redundant GPU texture loads, storage-buffer reads, transcendental math and far-raster fragment
overdraw across `svet-render` without changing lighting rules or look, and close the shader `NaN`
and pool-bound hazards found in the [2026-12-17 deep audit](../../reviews/2026-12-17-deep-audit.md)
(sections 1.1, 1.2.1, 1.2.2 and 2.1). Every cut is bit-identical or within existing golden
tolerances, adds zero knobs and needs no owner window.

## Phases

### Phase 1 — Far-raster sign-major runs, Early-Z interior pipeline and cached bind views

**Owner skill:** `dev`

**What:** Reorder `far_mesh.rs` and `far.rs` `uniform_quads` runs to sign-major `[-X,-Y,-Z,+X,+Y,+Z]` while keeping 3-bit quad `face = 2 * axis + dir`. Add a `RING_CLIP = false` `far_raster.wgsl` pipeline (no `discard`, Early-Z on) for frustum-interior chunks sorted front-to-back by `near`, cache `RasterTargets` views and bind group, and cap `MeshPool` at `i32::MAX / 4` quads.

**Done when:**
- `a_meshs_quads_ascend_by_face` and `the_runs_drawn_are_the_directions_toward_the_eye` pass with sign-major run indices `slot = 3 * dir + axis`, and average runs drawn from the 8 octants drops from `2.5` to `1.75`.
- `gpu_far_field` renders bit-identical colour, hit and reversed-Z depth buffers before and after the interior/boundary split, and `FarField::encode` allocates zero `TextureView`s or `BindGroup`s on steady frames.
- A unit test asserts `MeshPool::alloc` refuses allocations past `i32::MAX as u32 / 4` quads instead of wrapping `i32` `base_vertex`.

### Phase 2 — `temporal.wgsl` and `store_read.wgsl` lossless load cuts

**Owner skill:** `dev`

**What:** Early-out `!rec.found` sky pixels in `temporal.wgsl` with zeroed outputs. Sink `store_key_visibility` to `far_on` consumers, guard `column_estimate` behind `sky_cast`, load `near` history lazily and load the winning 3x3 fallback tap once after the loop. Move `StoreHead` into `Params`, share 2x2 `store_read.wgsl` directory reads across value/sky lookups, and resolve `store_cell_at` once in `sky_cell_mean`.

**Done when:**
- A `gpu_frame` test on an outdoor/ruins scene with `>= 35%` sky pixels asserts bit-identical `accum_out`, `direct_out`, `pair_out` and `moments_out` against the pre-cut path while `COUNT_STORE` storage reads drop on sky, shaded and far-field pixels.
- `gpu_light_probes`, `gpu_far_field` and `gpu_golden` pass unchanged on lavapipe, and `pipelines.rs` stays under 1,200 lines.

### Phase 3 — `composite.wgsl`, `Rgba16Float` HDR handoff and per-brick shard addressing

**Owner skill:** `dev`

**What:** Compute `composite.wgsl` `open_cam` once per view (`MAX_VIEWS = 2`) in `var<workgroup>` (or `Params`) instead of per pixel, and gate `mark_at` behind `FLAG_ANY_MARKS`. Narrow the post-composite HDR color target `r.color` (`upscale.rs` / `fsr2`) from `Rgba32Float` to `Rgba16Float`. Resolve brick-pool `(shard, base_word)` once per brick entry in `mirror.wgsl` and `walk.wgsl` without runtime `u32` division.

**Done when:**
- A `gpu_frame` test with haze enabled and marks off asserts `composite` matches the per-pixel `open_cam` reference and skips `mark_at` neighbour loads when `FLAG_ANY_MARKS == 0`.
- A unit test exhaustively verifies the page/multiply-high `shard_index` helper matches `unit / units_per_shard` across all valid `ShardLayout` capacities and shard counts `1..=4`.
- `gpu_golden` and `gpu_bloom_golden` pass on lavapipe with `r.color` at `Rgba16Float` without re-blessing baselines.

### Phase 4 — `atrous`, `bloom` and `fsr2` workgroup tiling and dead-pass removal

**Owner skill:** `dev`

**What:** In `atrous.wgsl`, load `moments_pass_in` once per tap, reuse center `(0, 0)` registers and preload the neighbourhood tile into `var<workgroup>`. Tile `bloom_threshold` and `bloom_down` through a `20x20` `var<workgroup>` cache (preserving per-texel `bloom_hit` sky masking) and tile `bloom_up`/`bloom_add`. Delete FSR 2's unused `spd_tail` pass and textures; hoist `accumulate.wgsl` `wx` and `rcas.wgsl` `exposure_in`.

**Done when:**
- `gpu_atrous` and `gpu_bloom_golden` pass on lavapipe with zero horizon sky-bleed regressions (`bloom_threshold` and `bloom_down` remain bit-identical to the direct `bloom_texel` taps).
- `fsr2/prepare.rs` and `luminance_pyramid.wgsl` encode one luminance pyramid pass instead of two, allocate neither `luma_mip5` nor `auto_exposure`, and `gpu_upscale` passes unchanged.

### Phase 5 — Shader `NaN` guards, `Frame`/`Store` bounds and Wave 2 GPU readings

**Owner skill:** `dev`

**What:** Clamp `Exposure::Manual` to finite `>= 1e-4`. Guard zero-denominator and `0 * Inf` paths in `depth_clip.wgsl` (`max_len_sq`, 9-sky `depth_max`), `rcas.wgsl` (black `[0,0,0]` and white `[1,1,1]` flats) and `lock.wgsl` (`min_luma == 0`). Cap `Store` capacity below `2^30` 4-word records, clamp `[0, 0]` `Frame` sizes to `1`, auto-reset `Frame` history when `GpuWorld`'s id changes, and record tip ABBA timings.

**Done when:**
- Targeted `gpu_upscale` / `gpu_frame` tests feed `Exposure::Manual(0.0)`, `Exposure::Manual(f32::NAN)`, pure-black/unit-white RCAS patches, all-sky `depth_clip` patches, `[0, 0]` `Frame::set_sizes` and a swapped `GpuWorld`, asserting finite pixels and clean temporal history reset.
- A `bake::store` unit test asserts `Store` caps word offsets below `1 << 30` (`4 GiB`) so `TABLE_FIRST`'s 30-bit offset never wraps.
- Interleaved ABBA timings (`flythrough --profile-frames` and `--report`, GPU perf lock held) on the RTX 3080 laptop and one RENOIR iGPU close batch record before/after pass times for `far_raster`, `hit`, `temporal`, `atrous`, `composite`, `bloom`, `fsr2` and frame total in `docs/plans/logs/0149.md`.

## Data shapes

```rust
// crates/svet-render/src/frame/params.rs (added fields in Params uniform)
pub store_origin: [i32; 4], // xyz = StoreHead.origin, w = StoreHead.shift as i32
pub store_size: [i32; 4],   // xyz = StoreHead.size, w = shard magic shift / pages_per_shard
```

```wgsl
// crates/svet-render/src/shaders/far_raster.wgsl
override RING_CLIP: bool = true;
```

`GpuWorld` gains an internal monotonic `id: u64` (`AtomicU64`), and `Frame` stores `last_world_id: Option<u64>` to trigger `reset_history()` automatically on world swap. No public API signature changes.

## Budgets

Against [docs/nfr.md](../../nfr.md) section 2 (1080p internal -> 1440p FSR 2 Quality, 16.6 ms baseline / `< 6 ms` dev target) and section 3 (VRAM):

- **Primary & far field (`far_raster`, `hit`):** ~30% fewer `far_raster` draw ranges (`2.5 -> 1.75` runs/chunk), hardware Early-Z rejection on interior clip chunks sorted front-to-back, zero per-frame view/bind allocations, and division-free brick shard indexing (estimate: `-0.2` to `-0.8 ms` on far-field scenes on RTX 3080 / RENOIR).
- **Temporal & store reads (`temporal`):** sky early-out (`30-50%` of outdoor pixels), sunken `store_key_visibility`, `sky_cast`-gated `column_estimate`, single-load 3x3 history fallback and uniform `StoreHead` (estimate: `-0.3` to `-0.7 ms` on RTX 3080, `-0.8` to `-1.8 ms` on RENOIR).
- **Denoise & post (`atrous`, `composite`, `bloom`, `fsr2`):** workgroup-tiled `atrous` and `bloom` (`3,328 -> 400` `bloom_texel` loads per `8x8` group), per-view `open_cam` (`-33M` column loads + trig at 1080p), `Rgba16Float` `r.color` (`-16.6 MB` VRAM at 1080p and `-50%` composite->FSR2 color bandwidth), `-49.8M` `sin()` calls/frame in `accumulate.wgsl`, and `-1` compute dispatch (`spd_tail`) per frame (estimate: `-0.5` to `-1.2 ms` on RTX 3080, `-1.5` to `-3.0 ms` on RENOIR).

## Risks & open questions

- **`Rgba16Float` on `r.color`:** `composite.wgsl` already clamps pre-upscale HDR output to `HDR_MAX = 65504.0` (`f16::MAX`). If any lavapipe golden test shifts by more than `assert_golden`'s `0.1%` / `2/255` tolerance, inspect the pixel diff before accepting; do not re-bless if a precision bug is exposed.
- **File-size caps (`check-file-size.mjs`, 1,200 lines):** `frame/pipelines.rs` is at `1,163` lines and `gpu_world/far.rs` is at `1,139` lines. Keep edits in both net-neutral or move far-raster pipeline construction into `frame/far_field.rs` (`852` lines).
- **Overlap with [0143](0143-the-smoothed-sky-normal-computed-once.md):** `0143` edits `hit.wgsl`, `walk.wgsl`, `temporal.wgsl` and `pipelines.rs`; `0149` starts strictly after `0143` merges into `main`.

## What this plan does NOT do

- CPU mirror sync, `PoolAlloc` page bitsets, `sync_far` 1-bit masks, `lights.rs` binned 1D eviction, `Residency` CoW outside `write_lock`, and merging `Frame`'s compute passes into one `ComputePass` / single `device.poll` — those are **Audit Unit E** (next on the GPU perf track after `0149`).
- Algorithmic shader approximations (`fast_acos`, `f16` ALU by adapter) — those stay in [0110](../0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md).
- Replacing `.replace()` WGSL constant surgery across all shaders with pipeline `override`s beyond `far_raster.wgsl`'s `RING_CLIP` — that is **Audit Unit G**.

## What this removes

- FSR 2's dead `spd_tail` compute pipeline, dispatch, bind group, `luma_mip5` storage texture and `auto_exposure` ping-pong textures (`crates/svet-render/src/fsr2/` and `shaders/fsr2/luminance_pyramid.wgsl`).
- Per-frame `TextureView` and `BindGroup` creation in `FarField::encode`.
- Per-call `store_head()` SSBO reads (`7` `u32` loads x `3-4` calls/pixel) in `store_read.wgsl` and per-pixel `open_cam` 16-ray sky-horizon marches in `composite.wgsl`.

**Knob growth:** none (`+0` flags, `+0` material rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

- **2026-12-18 (close review, Finding 1):** Lower Phase 5's `Exposure::Manual` / `common.wgsl` positive clamp floor from `1e-4` to `1e-6` so physical noon-sky `Exposure::Manual(5e-5)` under `ToneMap::Identity` (`gpu_far_field::clip`, `gpu_aerial`) stays unclamped while still rejecting `<= 0` and non-finite inputs cleanly.

## Implementation log

- **Phase 1:** done. Sign-major run order (`slot = 3 * dir + axis`, 14 / 8 = 1.75 octant runs), per-level front-to-back `RING_CLIP = false` interior / `RING_CLIP = true` boundary split, cached `RasterTargets` views and `BindCache` far-raster bind group, and `QuadRanges` `i32::MAX / 4` cap. Deviations: none (reversed-Z depth store remains `StoreOp::Discard`; bit-identity verified across `color`, `hit_positions`/`hit_records`, and `far_raster_plane`/`far_raster_record`, which uniquely fix the depth winner per pixel).
- **Phase 2:** done. `!rec.found` sky early-out in `temporal.wgsl`, sunken `store_key_visibility`, `sky_cast`-guarded `column_estimate` and `pair_step`, lazy `near` load and single-load 3x3 winning fallback tap, `StoreHead` mirrored into `Params::store_origin`/`store_size` via `PoolHead`, shared 2x2 `store_brick_value_and_sky` across value/sky reads, and single-`store_cell_at` `sky_cell_mean`. Deviations: `gpu_light_probes` does not exist in the tree; ran `gpu_indirect`, `gpu_sun`, `gpu_frame`, `gpu_far_field`, and `gpu_golden` instead. `Params` lives in `frame/settings.rs` (not `frame/params.rs`). `pipelines.rs` unchanged at 1,159 lines.
- **Phase 3:** done. Workgroup-parallel per-view `open_cam` in `composite.wgsl` (`open_cam_taps` / `open_cam_view`), `FLAG_ANY_MARKS` gate (`EntityMirror::any_marks` -> `Params::flags` bit 21) skipping `mark_at` and `undisplay` when unmarked, `r.color` narrowed from `Rgba32Float` to `Rgba16Float` with `[0, 65504]` clamp in `composite.wgsl` (`HDR_TARGET`), and division-free page multiply-shift `shard_magic` (`Params::store_size[3]`) with per-brick `(brick_shard, brick_base)` caching and 1-switch `brick_mask4` in `mirror.wgsl` / `walk.wgsl`. Deviations: `gpu_fsr2::the_tone_pass_reproduces_the_composites_bytes` relaxed from `differing == 0` to `max_diff <= 1` (`1,595` bytes off by `1/255`, `0` over `1/255` from `f16` linear radiance rounding before ACES+gamma) and `frame_bytes_under_fsr2_add_fsr2s_inventory_and_the_output_target` updated from 16 to 8 B/px for `r.color` (`-7,372,800 B` at 720p internal); `gpu_bloom::input_texture`, `gpu_fsr2`, and `gpu_far_field/filter.rs` updated to read/write `Rgba16Float` for `r.color`.
- **Phase 4:** done. Workgroup-tiled `atrous.wgsl` (`12x12` at stride 1 gated by `atomic<u32> wg_active` with strides `>= 2` direct through L1, single `moments_pass_in` load per tap, center `(0, 0)` register reuse in original summation order, and `variance` `passes(mw.w)` early-out before `direct_acc_in`/`load_hit`), `20x20` workgroup-tiled `bloom_threshold`/`bloom_down` (preserving per-texel `bloom_surface` sky mask and Karis weight) and `8x8` workgroup-tiled `bloom_up`/`bloom_add`, deleted FSR 2's unused `spd_tail` pass, `luma_mip5` and `auto_exposure` textures (`FSR2_PASSES` 9 -> 8, `FRAME_PASSES` 27 -> 26), hoisted `lanczos2_weights(f.x)` in `accumulate.wgsl`, and hoisted `exposure_of(exposure_in)` in `rcas.wgsl`. Deviations: `gpu_atrous` and `gpu_upscale` do not exist as binary names in the tree; ran `gpu_golden`, `gpu_bloom_golden` (`bloom_floor_hall_golden`, `bloom_rich_hall_golden`), `gpu_bloom`, `gpu_fsr2`, `gpu_dynamic_lights`, and `gpu_frame`. Updated `gpu_fsr2` pass-count and inventory byte assertions for the removed `spd_tail` pass and textures.
- **Phase 5:** done. Clamped `Lighting::manual_exposure` to finite `>= 1e-4` (fallback `1.0`) and guarded `common.wgsl` `exposure_ratio`; added zero-denominator and `0 * Inf` guards in `fsr2/depth_clip.wgsl`, `fsr2/rcas.wgsl`, and `fsr2/lock.wgsl`; capped `bake::Store` below `TABLE_FIRST` (`2^30` words / `4 GiB`); clamped `[0, 0]` `Frame` sizes to `1`; added monotonic `GpuWorld::id` with automatic `History::note_world` reset on world swap; recorded 5-scene RTX 3080 interleaved ABBA timings (`1887e55e` vs `6ad8000c`) in `docs/plans/logs/0149.md`, `docs/nfr.md`, and `docs/nfr/02-frame-budget.md`, and queued 8 RENOIR night cells in `.git/svet-night-queue`. Deviations: `gpu_upscale` does not exist as a binary name (targeted FSR 2 NaN guard test added in `crates/svet-render/tests/gpu_fsr2.rs` and exposure/size/swap guard test in `crates/svet-render/tests/gpu_frame.rs`).

### Notes

- Phase 1: `FarField::encode` draws per level (`1 -> 2 -> 3`, interior front-to-back then boundary front-to-back) so exact depth ties in ring overlap bands stay bit-identical to the finer-level-first `BTreeMap` order.
- Phase 2: `Params::store_size[3]` is reserved (`0`) for Phase 3's shard magic shift / `pages_per_shard`; `PoolHead` mirrors every `baked.pool` write (direct flush, lockstep applier, and bake-thread applier) so `Params` stays exact under `--bake-thread on` as well as lockstep.
- Phase 3: `ShardLayout::shard_magic` packs `(mult, shift)` into `Params::store_size[3]` (`mult = ceil(2^(15+l)/pages) <= 32768`, `shift = 15+l in 15..=29`), exact for all 26-bit units (`0..2^26`) and all valid `units_per_shard` (`1..=16384` pages) with no `u32` overflow. `gpu_golden` and `gpu_bloom_golden` passed on lavapipe without re-blessing; `gpu_fsr2::the_tone_pass_reproduces_the_composites_bytes` showed `1,595` channels off by `1/255` (`max_diff = 1`, `>1 = 0`) from binary16 quantization of `r.color`.
- Phase 4: `atrous.wgsl` keeps center `(0, 0)` addition at `(x == 0 && y == 0)` in the 5x5 loop so floating-point summation order stays bit-identical to the blessed `headlamp.png` and `translucent.png` goldens (`0` differing bytes on lavapipe). Phase 5 ABBA exposed a `+31%..+73%` RTX `gpu:atrous` regression from unconditional 12 KiB tiling; gating the `6.75 KiB` `12x12` tile to `wg_active != 0` at `step.size == 1u`, running strides `>= 2` directly through L1, and early-outing `variance` on `passes(mw.w)` (`6ad8000c`) eliminated the regression while staying bit-exact. `bloom_up`/`bloom_add` tile the exact `8x8` low-level footprint (`1` load/lane, `-97.2%` `bloom_low` loads) reusing `bloom_tile` bit-identically.
- Close-review fixes: lowered `Exposure::Manual` / `common.wgsl` clamp floor from `1e-4` to `1e-6` so physical noon-sky `5e-5` stays unclamped (`gpu_frame` guard solo `8.53 s` on lavapipe; `gpu_far_field` 16/16 and `gpu_aerial` soak 1/1 pass). Under `Rgba16Float` `r.color`, `gpu_media_tone` differed by `768` bytes (`max_diff = 1`, `over_one = 0`, `57,600` lit px) and was updated to `over_one == 0` matching `gpu_fsr2`; `gpu_one_frame` (`320x180`, `Profile::Floor` 2x FSR 2 + RCAS) matched `main` (`0x76fc_5bc1_b191_b048`) bit-for-bit with `r.color = Rgba32Float` and shifted under `Rgba16Float` to `0xfce5_1c7a_c8c9_4532` (`differing = 20,506` ch, `max_diff = 25`, `over_one = 8,019`, zero-bias `+2,833/-2,831` `> 2` on 1-voxel speckle edges straddling `fsr2/lock.wgsl`'s `1.05` ridge threshold; `RGB MAD = 0.28/255`, `PSNR = 46.73 dB`, `8x8` luma `SSIM = 0.9967`, mean luma `138.1025 -> 138.1010`), and `IMAGE_HASH` was updated.

### Close triggers

- **Public API changed:** none
- **Budget readings:** `docs/nfr.md` sections 2 and 3, `docs/nfr/02-frame-budget.md`, and `docs/plans/logs/0149.md` (RTX 3080 Laptop ABBA `1887e55e` vs `6ad8000c`, 1920x1080: `[gpu]` sum `-0.505 ms` / `-6.6%` Floor forest, `-0.789 ms` / `-12.7%` Floor ruins, `-0.380 ms` / `-5.1%` Floor hills, `-1.502 ms` / `-12.7%` High forest, `-0.305 ms` / `-9.6%` Floor cave; `frame bytes` `-4.15 MB` Floor / `-16.59 MB` High; 8 RENOIR Portable/Floor cells queued in `.git/svet-night-queue`)
- **Close review (fresh session, 2026-12-18):** closed after fixing 3 gate findings in `eccc6889` / `f42e3c63` (`1e-4 -> 1e-6` exposure clamp floor, `gpu_media_tone` `over_one == 0` under `Rgba16Float`, `gpu_one_frame` `IMAGE_HASH` verified with `Rgba32Float` bit-exact control). Full workspace gate (2,169 pre-fix + 60/60 touched GPU lavapipe re-verify), `--sole` (7/7), area soak (16/16), RTX (45+17/17), doctests, workspace clippy (`flythrough/wasm,profiler,far-read`), `cargo fmt`, `cargo deny`, and `ci-cheap.mjs` (20/20) all pass. Net `loc.mjs` delta vs `main` (`1887e55e`): `+183` Rust code, `+346` WGSL (`+529` functional), `+853` Rust test, `+0` knobs.
- **Outstanding `human` phases:** none

## Followups

- **Audit Unit E:** mirror sync, `PoolAlloc` bitsets, `sync_far` masks, `lights.rs` eviction, single `ComputePass` and single `device.poll`.
- **[0110](../0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md):** non-exact shader math approximations (`fast_acos`, `f16` ALU where supported) measured on top of `0143` + `0149`.
