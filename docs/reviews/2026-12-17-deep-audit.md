# Independent deep code audit: lossless speed, bugs, architecture and test gates (2026-12-17)

> **Written:** 2026-12-17 by a fresh reviewer on main `60b6f7b3`.
> **Rule:** image quality comes first. Every performance finding in section 1 is strictly lossless
> (bit-identical output or exact mathematical equivalence). Where a naive cut would move the image
> (such as hardware bilinear taps before thresholding in `bloom_threshold`), that trap is named
> with its lossless replacement.
> **Scope:** all workspace crates and apps (`148,969` lines of Rust code, `8,478` lines of WGSL,
> `121,626` lines of tests), going deeper than
> [`2026-12-15-performance.md`](2026-12-15-performance.md) and
> [`2026-12-15-weekly.md`](2026-12-15-weekly.md).
> **Owner decision (2026-12-17):** commit and wire all major findings into the plans sequence and
> [`../backlog.md`](../backlog.md) so each track can draft and run in order.

## Verdict

The engine's rendering model and deterministic core are sound, and the major performance misses in
[`../nfr.md`](../nfr.md) do **not** require trading away image quality. Across the shaders, the
mirror sync, world generation, entities, audio and the test gate, large amounts of work are
computed eagerly and discarded, repeated per pixel for view-uniform values, executed under global
locks or unbinned allocators, or recompiled from scratch per test process. Alongside those
bottlenecks, the audit uncovered silent visual and simulation bugs (pending stamps vanishing from
the far field, `NaN` history and reverb poisoning, a real-time audio callback panic, and a
ledge-lip climb loop) and untrusted-input holes at the Wasm, network and `.vox` edges.

```mermaid
flowchart LR
    subgraph CPU["Main Thread and Workers"]
        S["stream_step and sync_far\n17k HashSet CoW under write_lock\nO(N) bin scans, 68 pct light churn"]
        U["Unnamed 1.95 ms frame self-time\n133k far_stats scan, 3x device.poll\n20 ComputePasses, HUD uploads"]
        W["Ruins and StampedSource\n85 pct sky/rock halo waste\n27x-512x coarse fallback"]
    end
    subgraph GPU["GPU Frame"]
        FR["far_raster\nNo Early-Z due to discard\narbitrary slot draw order"]
        HIT["hit and walk\nEager gradient27 discarded\nper-word u32 div in DDA"]
        TMP["temporal and atrous\nNo sky early-out, eager key_store\ndouble SSBO/tap reads, VGPR spill"]
        POST["composite, FSR 2, bloom\n16-tap view-constant loop per px\ndead spd_tail pass, 50M wasted sin()"]
    end
    W --> S --> U --> FR --> HIT --> TMP --> POST
```

---

## 1. Zero-image-loss performance bottlenecks

### 1.1 GPU shaders (`crates/svet-render/src/shaders/`)

1. **Eager `surface_normal` (`gradient27_normal`) computed and discarded in `hit.wgsl` (+ double-blend bug for `0 < w < 1`).**
   - **Where:** `crates/svet-render/src/shaders/hit.wgsl:262, 301-328`, `walk.wgsl:904-982`.
   - **Mechanism:** `window_term_normal(v, o, d, h, surface_normal(v, o, d, h))` evaluates `surface_normal` eagerly by value. Wherever `far_normal_weight(v, h.t) > 0.0`, `surface_normal` runs `gradient27_normal` (26 tree-descent occupancy lookups on 37 of 64 brick positions). Then `window_term_normal` checks `found && top - p.z <= 2.0` and, when `w >= 1.0` (`:321`) or `term_handoff(h.t) >= 1.0` (`:326`), overwrites and discards `n`. This explains the unattributed `+0.2 ms` rise in `gpu:hit` from 300 m altitude in [`../backlog.md`](../backlog.md). At `0 < w < 1`, `:321` also computes `mix(n, s, w)` where `n` already blended `nf` toward `g` by `w`, contradicting `:299` ("by `w` in place of the gradient's", which is `mix(nf, s, w)`).
   - **Lossless fix:** Evaluate the near-map and `term_handoff` conditions before calling `surface_normal`, skipping `gradient27_normal` wherever the prefiltered store normal takes full weight; replace `gradient27_normal`'s 27-iteration triple float loop (`walk.wgsl:912-929`) with 6 `countOneBits` (`popcnt`) bitmask operations over the three 3x3 bit layers.

2. **`temporal.wgsl` wastes 30 to 50 % of outdoor work on sky pixels, eager `store_key_visibility` walks, duplicate `store` directory walks and VGPR spilling.**
   - **Where:** `crates/svet-render/src/shaders/temporal.wgsl:247-790`, `store_read.wgsl:25-344`, `frame/pipelines.rs:110-125`.
   - **Mechanisms (beyond [Plan 0143](../plans/done/0143-the-smoothed-sky-normal-computed-once.md)):**
     - **No early-out on sky misses (`!rec.found`):** 30 to 50 % of outdoor pixels are sky, yet `temporal` runs all the way to `:790` — loading `irradiance_in`, `direct_in` and `vis_in`, calling `column_estimate((0,0,0), rec.n)` -> `textureLoad(column_map)` at `:623` because `estimate` stays `-1.0`, reading `sky_e` at `:640`, and storing four zeroed output textures. Returning after `hit_info_in` when `(info.w & HIT_FOUND) == 0u` retires whole sky workgroups at once.
     - **Eager `store_key_visibility` (up to 15 random SSBO loads a pixel) discarded on most pixels:** `:353` runs `store_key_visibility` on every store-reading pixel — at night (`--time 00:00`), on all ~50 % of daytime faces turned away from the sun (`vis.z == 0`), on settled near sunlit pixels (`w == 0 && key_cast && !reset`), and before the no-direct-lights `return` at `:419`. Its sole reader sits at `:698` inside `if (vis.z > 0.5 * KEY_FROM_STORE)` and `if (far_on && (!key_cast || w > 0.0 || reset))`. Sink `:353` to `:698`.
     - **Eager `column_estimate` on every far-field pixel:** At `:622-625`, every far record (`rec.level > 0u`, `sky_cast == false`, `estimate == -1.0`) calls `column_estimate` (`textureLoad(column_map)`) and `pair_step`, which `select(seed, ..., false)` discards. Guard with `if (sky_cast && !accepted && estimate < 0.0)`.
     - **Redundant reprojection loads:** `:517-520` loads `prev_pos_in` + `prev_info_in` + `unpack_hit` at `near` on 100 % of world pixels even when `w_sum > 1e-3` (`:521` never reads `hidden` then). Inside the 3x3 fallback (`:525-544`), it re-tests the 4 bilinear taps that already failed and loads all 4 history textures inside the loop on every improvement rather than once at `best_tap`.
     - **Duplicate `store` SSBO directory walks:** `store_head()` (`store_read.wgsl:25-37`) issues 7 SSBO reads 3 to 4 times a pixel (move those 7 words into `Params` uniform); `store_brick_value` and `store_sky_visibility` walk the same 2x2 `store_cell_at` + `store_fade` directory twice; `sky_cell_mean` walks `store_cell_at` 6 times on the same cell.
     - **Uber-kernel VGPR pressure (RENOIR's 21 to 32 ms cliff):** `pipelines.rs:110-125` links `walk.wgsl` (declaring a 23-scalar `var<private> walk: Walk` per lane) + `entity.wgsl` into `temporal`. Once [Plan 0143](../plans/done/0143-the-smoothed-sky-normal-computed-once.md) lands, split `Walk` out of `temporal`'s module list so occupancy recovers on 64-wide AMD wavefronts.

3. **`composite.wgsl` runs a view-constant 16-tap trig + `column_map` loop per pixel (explains High Forest `1.30 ms` vs Hills `0.62 ms`) and 5-tap `mark_at` when nothing is marked.**
   - **Where:** `crates/svet-render/src/shaders/composite.wgsl:194-215, 330-349, 420, 465`.
   - **Mechanism:** Whenever `open_hit < 1.0` (under forest canopy, in canyon shade or indoors), `open_weight` runs 16 iterations of `cos(a)`, `sin(a)` and `above_column(eye + ...)` (`16 * textureLoad(column_map)`). `eye` is `params.views[vi].origin` (at most 2 views), independent of the pixel — up to 33 million redundant texture loads and trig pairs per 1080p frame for 1 float. Meanwhile `mark_at(px)` (`:465`) reads `hit_info_in` 5 times per pixel even when zero entities carry a mark.
   - **Lossless fix:** Precompute `open_cam` per view on the CPU (or in `lane < MAX_VIEWS` into `var<workgroup>`) and gate `mark_at(px)` on a `FLAG_ANY_MARKS` bit in `Params.flags`.

4. **Runtime 32-bit integer divisions per word read in the ray marcher (`mirror.wgsl`, `walk.wgsl`).**
   - **Where:** `crates/svet-render/src/shaders/mirror.wgsl:17-20`, `walk.wgsl:325-333, 425-437`.
   - **Mechanism:** `unit / params.units_per_shard` expands to ~16 to 20 integer ALU ops per `slot_word` call because GPUs have no hardware integer divider. All units of a slot lie in one 4096-unit page and thus one shard, yet `mask_skip` runs 4 separate divisions and 4 shard `switch`es for one `vec4<u32>` and `brick_voxel` runs up to 6 per voxel.
   - **Lossless fix:** Resolve `(shard, base_word)` once on entering a brick, and replace runtime division of `unit >> 12` by `pages_per_shard` with a precomputed `u32` multiply-high shift pair in `Params` (2 ALU ops).

5. **FSR 2 dispatches a dead compute pass (`fsr2 spd tail`), wastes 50M `sin()` calls a 1080p frame in `accumulate.wgsl`, and repeats 24 `exposure_in` loads a thread in `rcas.wgsl`.**
   - **Where:** `crates/svet-render/src/shaders/fsr2/luminance_pyramid.wgsl:19-21, 192-252`, `fsr2/prepare.rs:243-252`, `shaders/fsr2/accumulate.wgsl:167-185`, `shaders/fsr2/rcas.wgsl:72-155`.
   - **Mechanisms & lossless fixes:**
     - **Dead `spd_tail` pass:** As `luminance_pyramid.wgsl:20` documents, no pass reads FSR 2's `exposure_out`. `spd_mips` already writes `mip_change_out` (mip 4); `mip5_out`, `auto_exposure` and the entire `fsr2 spd tail` pass + barrier can be removed.
     - **49.8M wasted `sin()` calls/frame:** In `history_sample` (`accumulate.wgsl:167-184`), `lanczos2_4(..., f.x)` runs inside `for (var y = 0; y < 4; y++)` with the same `f.x` 4 times (32 `sin()` calls instead of computing `wx = lanczos2_weights(f.x)` once = 8 `sin()` calls). Hoisting `wx` cuts 24 `sin()`s per output pixel bit-identically.
     - **24x `exposure_in` loads/thread:** `rcas.wgsl` loads the 1x1 `exposure_in` texture 6 times per pixel across 4 pixels per thread; hoist `inv_exp` once per thread.

6. **`atrous.wgsl` double `moments_pass_in` load per tap and `var<workgroup>` tiling for `atrous` + `bloom_threshold` (avoiding a horizon-bleed trap in Bloom).**
   - **Where:** `crates/svet-render/src/shaders/atrous.wgsl:284, 317-364`, `bloom.wgsl:75-126`, `frame/upscale.rs:44`.
   - **À-trous:** `:349` loads `moments_pass_in.w` in `passes(...)` and calls `filtered_cast(q)` (`:284`) which loads `moments_pass_in.w` a second time (200 loads/px over 4 passes instead of 100), re-fetches and decodes the `(0,0)` center tap already in registers, and uses no `var<workgroup>` cache (a `12x12` / `16x16` shared tile at strides 1 and 2 cuts `load_hit` + `octa16_decode` by 6x to 11x).
   - **Bloom quality trap:** Candidate 5 of [`2026-12-15-performance.md`](2026-12-15-performance.md) must **not** put hardware bilinear `textureSampleLevel` inside `bloom_threshold`: `bloom_texel` rejects sky pixels (`bloom_hit`) and runs `bloom_knee` + `karis` per texel before averaging, so pre-threshold bilinear filtering bleeds bright sky across dark horizon edges. Instead, cooperatively load `bloom_texel` once per texel of the `20x20 = 400`-texel workgroup tile into `var<workgroup>` (cutting `3,328` `rgba32float` loads + `3,328` `bloom_hit` loads + `3,328` knee evaluations per workgroup to `400` — an 88 % cut, bit-identical), narrow `composite`'s HDR target (`upscale.rs:44`) from `rgba32float` to `rgba16float` (matching every `HDR_MAX`-clamped upstream buffer), and use hardware `textureSampleLevel` only in `bloom_down`, `bloom_up` (36 loads -> 9 taps) and `bloom_add`.

---

### 1.2 Far-field raster, meshing and VRAM (`far_field.rs`, `far_raster.wgsl`, `gpu_world/far.rs`)

1. **Hardware Early-Z / Hi-Z is disabled across the entire far raster pass, and chunks draw in arbitrary modulo-slot order.**
   - **Where:** `crates/svet-render/src/shaders/far_raster.wgsl:168-183`, `frame/far_field.rs:340-408, 578-595`.
   - **Mechanism:** `discard;` in `far_raster.wgsl:172, 181` disables hardware Early-Z depth writes (forcing Late-Z) on NVIDIA and RADV, while `visible()` iterates `pool.draws.values()` (`BTreeMap<u32, DrawChunk>` by modulo grid `slot`), drawing distant chunks before nearer terrain. Over 90 % of visible chunks lie wholly inside `[switch_t[k-1], end_t[k-1])` where neither boundary `discard` can ever fire. `FarField::encode` also calls `device.create_bind_group` and creates 3 `TextureView`s every frame (`:340-372`), bypassing `BindCache`.
   - **Lossless fix:** Split visible chunks into interior-ring chunks (sorted front-to-back by `near`, drawn first on a `RING_CLIP = false` pipeline without `discard` so hardware Early-Z/Hi-Z rejects occluded canopies) followed by ring-boundary chunks (`RING_CLIP = true`), and cache the bind group and views.

2. **Face-ordering draw-call trap in [Plan 0144](../plans/done/0144-far-raster-facing-draws-and-indexed-quads.md).**
   - **Where:** `crates/svet-render/src/far_mesh.rs:103-106, 157`.
   - **Mechanism:** `far_mesh.rs` emits faces in axis-major order `2 * axis + dir`: `[-X(0), +X(1), -Y(2), +Y(3), -Z(4), +Z(5)]`. For a chunk in one camera octant (~90 % of chunks), the 3 facing directions are e.g. `{0, 2, 4}` or `{1, 3, 5}` — never contiguous, averaging **2.5 draws/chunk** (3 draws in 4 octants, 2 in 4).
   - **Lossless fix:** Order faces sign-major `[-X, -Y, -Z, +X, +Y, +Z]` (`3 * dir + axis`), merging 2 octants into **1 draw** and the other 6 into 2 (**1.75 draws/chunk**, -30 % CPU draw calls).

3. **Dead `brick_pool` VRAM and main-thread brick packing in `upload_clip_record`, plus `m.quads.clone()`.**
   - **Where:** `crates/svet-render/src/gpu_world/far.rs:855, 864, 1065-1084` vs `shaders/far_sun.wgsl:79-91`.
   - **Mechanism:** Every `ClipChunk::Cells` packs and uploads all 512 bricks (palettes, bit-planes, wide payloads, translucent units) on the render thread, yet the *only* shader reading clip records is `far_sun.wgsl`'s `record_cell_solid`, which reads **only unit 0's 16 opaque mask words (1 bit/cell)**. Every palette and payload unit is 100 % dead VRAM and wasted main-thread CPU. Line 864 also clones `m.quads.clone()` after removing `Arc<ClipMesh>` from `prepared`, and `MeshPool` retains quads for chunks outside `far_limit` (the 48 % corner volume of the `W^3` cube outside its sphere) and level-2/3 chunks completely covered by resident finer chunks.

---

### 1.3 CPU mirror sync, allocators and main-thread frame loop

1. **O(|bin_free_list|) linear scans in `PoolAlloc` and LIFO slot scattering across GPU pages.**
   - **Where:** `crates/svet-render/src/gpu_world/alloc.rs:226-270`.
   - **Mechanism:** `spare_in_page(k, p)` (`:228`) linearly scans `a.free` even though `spare_in_page(k, p) == slots_per_page(k) - page_live[p]` in O(1); `release_page(p)` (`:266`) runs `a.free.retain(|&u| u / PAGE_UNITS != p)` over tens of thousands of slots per emptied page; and LIFO `a.free.pop()` scatters a chunk's bricks across hundreds of pages, fragmenting `belt_copies` and hurting ray-marcher GPU L2 cache hits.
   - **Fix:** Give each page a free-slot bitset (`[u64; 32]` max for 2,048 slots) and each bin a `BTreeSet<u32>` of non-full pages: O(1) `spare_in_page`, `alloc`, `free_slot` and `release_page`, with contiguous slot locality per page.

2. **Root cause of `mirror sync: alloc` p99 15.3 to 18.6 ms in flight (`sync_far` misattributed + 6 main-thread stalls).**
   - **Where:** `crates/svet-render/src/gpu_world/mod.rs:977-979`, `gpu_world/far.rs:700-1085`, `gpu_world/columns.rs:488-527`.
   - **Mechanism:** `mod.rs:977` laps `Stage::Alloc` right before `sync_far`, which never laps a stage — billing all of `sync_far` to `alloc_us`. Inside `sync_far`: (a) `scroll` (`far.rs:760`) calls `world.clip_coords()`, allocating and scanning every clip chunk in the world; (b) `sync_far` takes a second full `sync_budget_time` (`far.rs:710, 958`) and subtracts `place_arrived` from its clock (`:713-715`); (c) `flush_far_columns` (`:1032-1058`) drains the entire `dirty_columns` `HashSet`, sorts all entries (`O(N log N)`), writes 1 to 2 tiles, and re-inserts the rest back into the `HashSet` every frame; (d) `tile_mips` (`columns.rs:488-527`) allocates 11 heap `Vec<i32>`s per tile for a fixed 341 `i32`s (`[i32; 341]` on stack).

3. **Root cause of `light place` 64 to 68 % re-placement churn and 6.3 ms p99.**
   - **Where:** `crates/svet-render/src/gpu_world/lights.rs:204-309, 708-835`.
   - **Mechanism:** `Ranges` places unbinned lengths (`1..=8192`) via First-Fit, splintering free space, and `place` (`:221-228`) evicts farthest chunks in **3D spatial-distance order**, which is uncorrelated with **1D buffer adjacency** — evicting 15 to 30 scattered chunks inside `hold` radius until two or three coalesce, then re-queuing all of them in `lights.wait` (`:793`) to re-allocate and re-build `Vec<LightSample>`s next sync. Also `:300` rebuilds `by_distance` (`BTreeMap`) on every 1-chunk focus step, and `:719` sums `l.bricks.values().map(Vec::len)` per chunk instead of caching `total_samples`.
   - **Fix:** Quarter-step size bins + Best-Fit, 1D buffer-offset sliding-window victim selection (evicting 2 to 3 adjacent `d > d2` chunks instead of 25 scattered ones), and cached `(Box<[LightSample]>, total_samples, power)` on clean `ChunkLights`.

4. **17,157-entry `HashSet<ChunkCoord>` Copy-on-Write cloned inside `world.store.write_lock()`.**
   - **Where:** `crates/svet-world/src/stream/mod.rs:965-987`, `stream/residency.rs:525-543`, `crates/svet-runtime/src/light.rs:58`.
   - **Mechanism:** `queue_view` shares `Arc<HashSet<ChunkCoord>>` (`streamer.full_chunks()`) with the background bake thread (`strong_count >= 2`). `commit_residency` acquires the global `world.store.write_lock()` (blocking all workers, ray queries and sync) and calls `self.plan.set_resident` / `unset_resident` -> `Arc::make_mut(&mut self.full)`, cloning all ~17,157 entries under the global write lock.
   - **Fix:** Mutate `self.plan` after dropping `world.store.write_lock()`, and send `(loaded, evicted)` deltas to the bake thread instead of sharing the `Arc<HashSet>`.

5. **Where the unnamed `1.95 ms` of main-thread `frame` self-time goes.**
   - **Where:** `apps/flythrough/src/run/far.rs:188-239`, `crates/svet-render/src/gpu_world/far.rs:475-512`, `apps/flythrough/src/run/frame.rs:51-57, 74-75, 583-645, 816-993`, `frame/encode.rs:571, 850-864`, `frame/far_sun.rs:455`, `hud.rs:377, 476-516`.
   - **Mechanisms:**
     - **133,800-entry `HashMap` scan every frame:** While `!self.far_filled` (true throughout flight), `far_fill_line` calls `debug::far_stats`, scanning all ~133,800 entries of `f.held` (`gpu_world/far.rs:483-497`) just to read `fs.pending` (computed in O(1) at `:479`). Add O(1) `GpuWorld::far_pending()`.
     - **Three unscoped `device.poll(Poll)` readbacks after `submit` (`frame.rs:624, 640, 643`):** Contends with `--bake-thread on` and runs `PassTimer` readbacks in `--headless` even when unused.
     - **~20 separate `ComputePass` scopes a frame (`encode.rs:857`):** Coalesce consecutive compute dispatches into one `ComputePass` when `timer.is_none()`, and skip 0-dispatch empty passes when `timer.is_some()` (`:850`).
     - **No-op `write_buffer` / `clear_buffer` calls:** `far_sun.rs:455` calls `write_far_sun` (3 buffer writes including `Params`) before `if tiles.is_empty() { return 0; }` (`:456`); `encode.rs:571` clears `baked.counters` even when `!count_store`; `HudOverlay` uploads unchanged text/params every frame (even in `--headless` during the 4 s banner); `stream.tick_ms` and `stream.cpu_ms` (`frame.rs:74-75`) push unboundedly every frame.

---

### 1.4 World generation, entities and audio CPU bottlenecks

1. **Why `Ruins` (`DecoratedSource<PlantedSource<RuinsSource>>`) is 13x to 18x slower: 85 to 90 % wasted work on pure sky and deep stone.**
   - **Where:** `apps/ruins/src/vegetation.rs:172-223`, `apps/ruins/src/lib.rs:502-537`, `apps/ruins/src/overgrowth.rs:259-308, 382-449`, `crates/svet-world/src/plant.rs:544-582`, `decorate/mod.rs:895-990`.
   - **Mechanism:** `Bounded` checks `canyon.band(lo, hi)` only in `coarse_chunk`, not in `Bounded::chunk`, `Bounded::halo` or `RuinsSource::halo`. For the ~85 % of `r_full=16` chunks in pure sky or deep stone, every chunk allocates 2.1 MiB of unpooled `Halo` `Vec`s, runs 6,561 2D terrain/ruin columns, runs 2D tree scatter + unculled Z root `drape::lay` (`plant.rs:558`, which lacks `plant_far_into`'s Z check!), rebuilds the 256x256 m `Site` uncached on every footing column (`ruins/src/lib.rs:524`), and scans `1.04M` `AIR` voxels (`Moss` and `Stain` also omit `Decoration::SITE_OFFSETS`). Adding the exact `canyon.band` early-out, thread-local `Halo` and `Site` caches, `drape` Z-bounds and `SITE_OFFSETS` is 100 % bit-identical.

2. **`StampedSource` omits `coarse_chunk`, `coarse_halo`, `halo` and `column` — 27x to 512x fallback amplification.**
   - **Where:** `crates/svet-world/src/source.rs:79-133, 297-307`, `clip.rs:172-182`.
   - **Mechanism:** Wrapping a source in `StampedSource` (`--castle`, `--vox`) makes `coarse_chunk` return `ClipFill::Unsupported` everywhere, forcing every far clip chunk (even kilometres from any placement) to generate `8^level` (`8`, `64` or `512`) full `64^3` chunks; `halo` likewise falls back to 27 full chunk generations. Delegate directly to `self.base` whenever the query AABB misses all placement AABBs.

3. **Why `--woods sizes` takes 3.38 s on 4 threads, `ChunkMips` allocates 73 `Box`es a chunk, and `castle_source` round-trips `.vox` bytes.**
   - **Where:** `apps/flythrough/src/trees/grown.rs:336-395`, `crates/svet-world/src/prefab/levels.rs:33-116`, `mips.rs:345`, `apps/castle/src/tiles.rs:79-89`, `apps/flythrough/src/setup.rs:553-571`.
   - **Mechanisms:** `build_classes` queues 4 `GIANT_BROADLEAF` jobs first so 3 of 4 threads stall idle on `OnceLock::get_or_init` (`grown.rs:393`); `levels_tiled` pads narrow `150x150x575` trees to `584^3` cubes and runs `cube_levels_at` 3 times, computing all 3 mip levels each pass and discarding 2; `ChunkMips::pack` (`mips.rs:345`) allocates 73 `Box::new([AIR; 512])` per chunk solely to pass by value to `Brick::from_voxels`; `castle`'s `tile_voxels` allocates 65,536 `Vec<&Part>`s per tile (6.55M allocs) and `castle_source` encodes and reparses the entire `VoxFile` in memory even when `--castle-out` is unset.

4. **Why 64 spiders take 2.84 ms locomotion tick / +3.07 ms frame CPU (vs 1.5 ms budget).**
   - **Where:** `crates/svet-sim/src/surface.rs:279-388`, `apps/flythrough/src/entities/placed.rs:586-595, 1072-1077`, `crates/svet-render/src/entities/display.rs:18-40, 184-218`.
   - **Mechanisms:** (a) Unlike `CharacterController`'s reused `Boxes`, `SurfaceMover::tick` runs 3 to 7 uncached `collect()` calls per spider (`192 to 448` heap `Vec<SolidBox>` allocations + `store.get()` lock/atomic cycles per tick) and re-runs `solid_gradient` (`2,197` voxels) every tick even when stationary or in the same voxel; (b) `Walkers::step` (`placed.rs:586-595`) evaluates `p.play.poses(l)` (128 heap allocations + 1,792 128-bit `nlerp`s per frame) *before* `Some(_) => continue` discards them (missed by `:1072`'s allocation test because `counting::bytes()` started *after* `w.step`); (c) `DisplayPose` builds two inverted `PartXform` matrices and extracts `f64` quaternions back out of `Mat3` even though `PartFrame.q` already holds the exact `Quat`.

5. **Why `svet-audio` 32-voice HRTF callback misses budget (0.690 ms static vs 0.6; 1.144 ms turning vs 1.0).**
   - **Where:** `crates/svet-audio/src/mixer/spatializer.rs:117-177`, `mixer/render.rs:144-153`, `reverb/network.rs:151, 450-497`.
   - **Mechanisms:** (a) During turning, `crossfade_weight(i, 256)` (`spatializer.rs:121, 147-150`) runs 12,288 scalar `f32::cos()` calls + divisions per 256-sample block (~0.16 ms — the entire turning miss) instead of reading a `[f32; 256]` LUT; (b) `convolve` dots 128 taps into 1 scalar sample at a time (24k to 49k horizontal SIMD sums/block instead of 8-frame `[f32; 8]` register tiling across L/R); (c) `render_tap` zips two `Chain` iterators 512 times/block, defeating AVX2 FMA vectorization.

---

## 2. Bugs, correctness errors and safety hazards

### 2.1 Shader `NaN` history-poisoning and pool limit bugs (`svet-render`)
1. **Unclamped `Exposure::Manual(0.0)` divides `0.0 / 0.0 = NaN`:** `frame/settings.rs:990-995` returns `Manual(e)` unclamped; `composite.wgsl:459, 464` divide `c / ex` (`NaN`/`Inf`), and `common.wgsl:495` divides by `exposure_state.previous`.
2. **Four `0.0 / 0.0` & `0.0 * Inf` `NaN` producers in `shaders/fsr2/`:**
   - `fsr2/depth_clip.wgsl:155-156`: black center + black neighbor beside a reactive pixel computes `0.0 / 0.0 = NaN` -> writes `NaN` to `dilated_reactive_out`, permanently poisoning `accumulate.wgsl`'s history.
   - `fsr2/depth_clip.wgsl:106-116`: 9 sky taps compute `0.0 / 0.0 = NaN` in `compute_depth_divergence`, and border taps set `depth_min = 0.0` via `* on_screen` (false border disocclusion every frame).
   - `fsr2/rcas.wgsl:111-112`: pure-black 5-tap cross (`mx4 == 0`) computes `0.0 * (1.0 / 0.0) = NaN`; unit-white (`mn4 == 1`) computes `0.0 * (1.0 / -0.0) = NaN`.
   - `fsr2/lock.wgsl:36`: `max / min` divides `0.0 / 0.0 = NaN` on zero-luma texels.
3. **Unclamped pool bitfields and `0x0` resize:** `bake/store.rs:497` packs `first as u32` into 30-bit `TABLE_FIRST` without capping `Store::new` / `fit_store` at 4 GiB; `far_field.rs:403` overflows `u32` vertex index `6 * (first + quads)` if `MeshPool` exceeds `u32::MAX / 6` quads; `frame/mod.rs:127, 619` passes `[0, 0]` dimensions unclamped to `Targets::new`; `Frame::encode` tracks no `GpuWorld` ID, ghosting history if a caller switches `GpuWorld` without manual reset.

### 2.2 World and streaming logic bugs (`svet-world`)
1. **Pending stamps (`WorldWriter::stamp`) vanish from far-field clip chunks and render un-stamped in `Tier::LodOnly`:** `stamp.rs:483-494` puts non-resident stamped chunks in `world.store.pending` (outside `EditResult.touched`). When they later stream in as `Full`, `commit_residency` (`stream/mod.rs:968-972`) applies `pending` into `placed`, and `Streamer::apply` (`:752-754`) strips `placed` from `ev.prepared` **without calling `self.note_edits(world, &placed)`** — so `Overlay` never patches far-field `ClipChunk`s and those structure halves vanish once the camera flies past `r_full`. Meanwhile `load_lod` (`stream/workers.rs:557-578`) ignores `pending`, showing un-stamped terrain in `LodOnly`.
2. **`World::solid_gradient` clamps to `i32` before `WorldLimits::check_query` (8x cap bypass):** `query.rs:127-132` clamps `c +- h` to `i32` for `check_query` (passing at `i32::MAX` with `half = 1023`), then iterates unclamped `(c - h)..=(c + h)` over `2047^3 = 8.58B` voxels (35,937 `store.get` lock cycles).
3. **Unchecked `CellCoord * 8` `i32` overflows & negative local aliasing:** `limits.rs:167-172` (`check_region`) never checks `CellCoord` magnitude, so guest-supplied `|c| > i32::MAX / 8` panics/wraps `c * 8` in `support.rs:208, 397` and `collapse/` (`snapshot.rs:73, 97`, `pile.rs:65`, `drop.rs:261`, `remove.rs:85`). Public `ClipChunk::cell` (`clip.rs:128`), `ChunkMips::cell` (`mips.rs:163`) and `brick_slot*` (`coords.rs:91-109`) use truncating `/` and `%` on signed `[i32; 3]` without `assert!`.

### 2.3 Authoritative server, Wasm sandbox and asset decoder security/DoS bugs
1. **Wasm `host::apply` pre-charge fuel bypass mutates 1 billion voxels on 35 remaining fuel:** `svet-script-wasm/src/host.rs:430-448` charges 35 fuel for wire bytes, calls `host.apply` (mutating `World`, `CoarseGrid` and `OpLog`), and only *afterwards* charges `apply_cost`! Also a 4,096-cell `Op::Drop` (~2M voxels scanned) where 0 cells fall returns `aabb() == None` (`:126-135`), charging only `per_call = 100` fuel (~200,000 full scans in one tick).
2. **Single-client input flood exhausts 64 MiB Wasm linear memory, wiping game state and halting server:** `svet-net/src/server.rs:398-404` drains `try_recv()` with no per-client/per-tick byte cap; ~1,100 x 64 KB messages exhaust `cabi_realloc`'s 64 MiB cap before `tick` runs (`host.rs:720-737`), dropping `self.live` (wiping guest state) and halting the server after 8 ticks (`133 ms`).
3. **Host `ResourceTable` leak on every WASI timer subscribe:** `svet-script-wasm/src/wasi.rs:171-174` pushes parent `Ready` + child `DynPollable` and drops the host `Resource<Ready>` handle, leaking `Ready` permanently when the guest drops the `Pollable`.
4. **36 KB `.vox` file allocates 32 GiB RAM + `10^12` iterations:** `svet-assets/src/scene.rs:342-378` runs dense `Prefab::from_fn([1024; 3])` at `scale = 4` on empty `SIZE [256,256,256]` + `XYZI(0)` models (bypassing `MAX_TOTAL_VOXELS` and `MAX_PLACEMENTS`); `placed_at` (`:278-300`) overflows `i32` on large `_t` translations; `rig.rs:637-770` runs O(P^3) checks before checking `MAX_PARTS = 16`; `materials.rs:182, 197` panics/wraps `u16` at 65,536 rows.
5. **`svet-net` unbounded log growth & `resimulate` hole:** `Server::ops`, `Server::inputs`, dead client `mpsc` channels (no `detach`) and `SimNet` `fates` grow without bound; `Server::resimulate` (`server.rs:551-578`) ignores duplicate `Boundary` entries and never asserts `server.ops == *ops` when re-run logic emits fewer ops.

### 2.4 Real-time audio callback panic and permanent FDN `NaN` poisoning (`svet-audio`)
1. **`cpal` callback panic (`usize::MAX` OOB) in `Hrtf::nearest`:** `svet-audio/src/lib.rs:172-178` (`normalize_or`) overflows `dot` to `+Inf` when coordinates `> 1.85e19`, yielding `Inf / Inf = NaN`; `hrtf.rs:81-90` (`best_of`) starts at `(NEG_INFINITY, usize::MAX)` and returns `usize::MAX` on any `NaN` (also unchecked on `az`/`el` in `Hrtf::load` at `:118`), panicking on the audio thread at `:190`.
2. **Permanent `NaN` feedback poisoning of 16-line FDN reverb:** `reverb/network.rs:146-148` (`flush`) returns `NaN` for `NaN`, permanently poisoning all 16 feedback delay rings if one non-finite sample or command enters. `pan` (`spatializer.rs:131`), mid-block `lowpass` (`render.rs:218`) and `held_sources` overflow (`mixer/mod.rs:517`, dropping `Arc` on the audio callback) are real-time subnormal/dealloc hazards.

### 2.5 Simulation, shell and editor bugs (`svet-sim`, `svet-entity`, `svet-app`, `apps/editor`)
1. **`CharacterController::tick` hang / `i128` overflow & `MAX_DELTA` `10^15`-chunk hang:** `controller.rs:202` bypasses `sweep`'s `bounded()` check on client `input.wish` (overflowing `i128` at `i64::MIN`), and even `MAX_DELTA = 2^31` fixed (`131,072` chunks/axis) loops `131,072^3 = 2.25e15` times in `body.rs:424-429`.
2. **Ledge-lip infinite climb-fall loop, spider crease ping-pong & unnormalized `root_q`:** `controller.rs:314-332, 530-553` sets `Climb.target_z` to `landing.z` instead of clearance `f1.z`, slamming into 1-voxel parapet lips in an infinite climb-fall loop; `surface.rs:333` calls `take_normal` on 5-degree side-wall grazes and ping-pongs normals in 90-degree concave creases; `svet-entity/src/pose.rs:142-143` uses unnormalized `self.root_q.matrix()` for root parts vs normalized `root.q` for child parts, and `EntitySet::raycast` (`raycast.rs:42, 188`) overflows `i128` outside its unchecked domain.
3. **Window shell and editor bugs:** `svet-app/src/shell.rs:311, 640-955` busy-spins reconfiguring `Outdated`/`Lost` minimized swapchains, loses pointer grab after Alt-Tab (`Focused` unhandled), leaks unfocused global `DeviceEvent::MouseMotion`, sticks held keys when `egui` consumes `Released`, and drifts ~55 fps at `Cap { hz: 60 }`. `apps/editor/src/tree.rs:29-39` leaks stale `files` on an empty response, `ui/settings.rs:46-55` parses `"1e-3"` as `1.0`, and `apps/flythrough/src/setup.rs:234, 569` calls `std::process::exit(1)` inside library functions linked by `svet-editor`.

---

## 3. Maintainability and architecture

1. **Inverted library boundary (`apps/flythrough` `58,732` LOC vs `crates/svet-runtime` `654` LOC, and `svet-editor` locked to `flythrough`).**
   - Seven multi-crate engine invariants a game (`~/Work/voxel-roguelite`) needs sit buried inside `apps/flythrough/src/`: (a) the 4-way edit invalidation protocol (`CoarseGrid::update` -> `Streamer::note_edits` -> `Frame::invalidate` -> `mirror.sync` + `light::step`, `run/edit.rs:49-61`); (b) far-field residency, ring sizing and settle (`run/far.rs`, `run/settle.rs`); (c) entity pose -> render mirror sync (`entities/`); (d) audio -> world occlusion/reflection ray driver (`audio.rs`); (e) deterministic log replay / net-tick pump (`replay.rs`); and (f) the `inspect/` protocol and `profiler/` dump. Because `apps/editor/Cargo.toml` links `flythrough` directly (`apps/editor/src/app.rs:14`), `svet-editor` cannot inspect or edit `voxel-roguelite`.
2. **Fragile whitespace-sensitive `.replace()` shader surgery:** `bake/pipeline.rs:148-182` and `frame/upscale.rs:33-48` mutate WGSL statements via exact string `.replace(...)` (panicking at runtime if formatting changes), and `Frame::reload_shaders` ignores `bake`, `fsr2/*`, `sky` LUTs, `exposure`, `far_sun` and `far_raster`. Replace with WGSL `override` constants and small adapter modules.
3. **15 files pressing the 1,200-line cap & `Params::lighting` bit exhaustion (31 of 32 bits used):** `stream/mod.rs` (`1,200`), `run/frame.rs` (`1,178`), `gpu_world/far.rs` (`1,176`), `bake/summary.rs` (`1,160`), `frame/pipelines.rs` (`1,158`), `settings.rs` (`1,064`), `frame/encode.rs` (`1,045`), `gpu_world/mod.rs` (`1,024`), `gpu_world/lights.rs` (`1,016`).

---

## 4. Testability and gate infrastructure (16 to 24 min gate)

1. **`wgpu::PipelineCache` is disabled on Lavapipe, and `Frame::new` eagerly compiles ~11 unused uber-shaders serially per test:** `test_support.rs:159` returns `None` on `DeviceType::Cpu` (the only CI/gate adapter), forcing Mesa `llvmpipe` LLVM ORCJIT to recompile ~8,500 lines of WGSL in every `nextest` process. Meanwhile default-off passes (`P_GRADIENT`, `P_GATHER`, `P_PROBE_TRACE`, `P_PROBE_BLEND`) have `lazy: false`, and `Hit(false, true)`, `FarField::new`, `FarSun::new` and `SkyState::new` compile eagerly on `pipelines: 1` thread.
2. **`heavy-cpu` serialization is missing from `profile.gate` in `.config/nextest.toml`:** `[[profile.quick.overrides]]` (`.config/nextest.toml:144-156`) serializes 11 multi-threaded scene tests (`ruins`, `castle_hill`, `planted`, `world_scale`) into `heavy-cpu`, but `profile.gate` inherits from `default`, not `quick` — so all 11 multi-threaded CPU scene builds thrash concurrently against `llvmpipe` JIT workers.
3. **509,740 lines of duplicate compilation across 44 test binaries (`mod support;`):** 44 integration test binaries in `apps/flythrough/tests/` each compile all `11,585` lines of `tests/support/` from scratch (`44 * 11,585 = 509,740` LOC). Extract `flythrough-test-support` as an internal `[dev-dependencies]` `.rlib`.
4. **Gate bypasses and missing invariant tests:** `gpu_wobble.rs:14-31` bypassed `check-budgets.mjs` and `check-test-tiers.mjs` (`ENV_CAP = 4` counted per `.rs` file instead of per test binary tree) by packing 38 comma-separated knobs into `SVET_WOBBLE`; `check-budgets.mjs:64` counts `{`/`}` inside strings/comments and allows raising `base`+`cap` together; `check-determinism.mjs` omits `apps/terrain`, `apps/ruins`, `svet-assets` and `svet-script-wasm`; `svet-dst/src/corrupt.rs` lacks `.vox`, `.rig`, `.voxtext`, `MaterialFile`, `Hrtf` and `svet_net::Message` corrupt-byte cases; `svet-audio` lacks `NaN`/subnormal tests; `svet-world` lacks a 3-way concurrent `WorldWriter` + `Streamer`/`persist` + `ChangeCursor` test.

---

## 5. Plan and chore map: every major finding assigned

Every major finding above maps to a two-day-or-shorter plan or zero-knob chore. Per the owner's
sequencing decision (2026-12-17), the currently `in-progress` plans (`0116`, `0144`, `0145`)
finish and close first without mid-lane interruption, and **all** units below run immediately
after them — before `0146` and every other unstarted feature plan:

| Unit | Kind | Covers findings | Knobs | Summary of phases / done-when |
|---|---|---|---|---|
| **A. Gate & test build speed** | chore (Wave 1 after in-progress plans close) | 4.1, 4.2, 4.3, 4.4 (linter fixes) | 0 | Move `heavy-cpu` to `[profile.default]`; flip default-off passes to `lazy: true` and lazy-init `FarField`/`FarSun`/`SkyState` pipelines; enable `PipelineCache` on `DeviceType::Cpu` keyed by `driver_info`; extract `tests/support` `.rlib`; fix `check-test-tiers.mjs` per-binary `ENV_CAP`, `check-budgets.mjs` lexer/base check, `check-determinism.mjs` crate list. |
| **B. Headless, Wasm, Audio & Sim safety + bugs** | chore / short plan (Wave 1, CPU only, beside A) | 1.4.4, 1.4.5(a), 2.2, 2.3, 2.4, 2.5, 4.4 (tests) | 0 | `Streamer::apply` calls `note_edits(&placed)` + `load_lod` pending stamps; `solid_gradient` & `check_region` `CellCoord` bounds + lattice `assert!`s; Wasm `host::apply` pre-charge fuel, `Op::Drop` cell rate, `Server::tick` input byte cap, WASI `Ready` leak, sparse `.vox` `Prefab` build + `i64` bounds + `Rig`/`MaterialFile` caps; `Hrtf::nearest` `NaN`/`usize::MAX` fix + FDN `flush(NaN)` + `[f32; 256]` turning LUT; `CharacterController` wish clamp + `clear_z` climb + `SurfaceMover` crease/graze + `Boxes` cache + `Walkers::step` early `continue`; `svet-app` focus/swapchain/key-up + `editor` tree/number/`process::exit` fixes; corrupt-byte & 3-way race tests. |
| **C. Amendment to Plan 0143 (unstarted)** | amendment (Wave 2 start) | 1.1.1, 1.1.2 (VGPR split) | 0 | Before `0143` starts: also make `surface_normal` lazy behind `window_term_normal` (`mix(nf, s, w)` fix), use 6x `countOneBits` in `gradient27_normal`, and drop `walk.wgsl`'s private `Walk` from `temporal`. (`0144` finishes as written; its follow-ups join Unit D.) |
| **D. Lossless GPU shader, post & far-raster cuts + `NaN` guards** | plan (Wave 2, serial on GPU lock after 0143) | 1.1.2..1.1.6, 1.2.1, 1.2.2, 2.1 | 0 | `far_raster` sign-major face order (`3 * dir + axis` -> 1.75 draws/chunk), Early-Z (`no discard`) interior-ring pipeline sorted front-to-back, cached `FarField` bind group/views, `MeshPool` `u32::MAX / 4` cap; `temporal.wgsl` `!rec.found` early-out, lazy `store_key_visibility` & `column_estimate`, `Params` `StoreHead`, shared 2x2 store taps, lazy `near`/3x3 loads; `composite.wgsl` precomputed `open_cam` + `FLAG_ANY_MARKS` + `rgba16float` HDR target; `mirror.wgsl` multiply-high shard index once per brick; `fsr2` delete `spd_tail`, hoist `lanczos2` `wx` & `rcas` exposure, fix all 5 exposure/FSR 2 `NaN` guards; `atrous` single `moments_pass_in` load + `var<workgroup>` tiling + `bloom_threshold` `20x20` `var<workgroup>` tiling + sampled `bloom_down`/`up`/`add`; `Store` 4 GiB cap + `[0,0]` resize clamp + `GpuWorld` ID on `Frame`. |
| **E. Mirror sync, light ranges & frame CPU stutter** | plan (Wave 2, after D) | 1.2.3, 1.3.1, 1.3.2, 1.3.3, 1.3.4, 1.3.5 | 0 | Move `Residency` `Arc::make_mut` outside `world.store.write_lock()` (and delta-feed bake thread); `PoolAlloc` per-page bitsets (O(1) `spare_in_page`/`release_page`, contiguous page locality); `sync_far` own `SyncStats` stage, 1-bit clip masks for `far_sun`, no `quads.clone()`, persistent sorted `dirty_columns`, stack `tile_mips`, O(1) `far_pending()`; `lights.rs` binned Best-Fit + 1D-contiguous eviction + cached `ChunkLights` slice; single post-submit `device.poll`, single untimed `ComputePass`, skip no-op `write_far_sun`/`clear_buffer`/`HudOverlay` writes. |
| **F. World generation & audio SIMD throughput** | plan (Wave 2, CPU only, parallel with 0143/D/E) | 1.4.1, 1.4.2, 1.4.3, 1.4.5(b,c) | 0 | `Ruins` `Bounded::chunk`/`halo` & `RuinsSource::halo` `canyon.band` early-outs, thread-local `Halo` & `Site` caches, `plant_into` Z-culled `drape::lay`, `Moss`/`Stain` `SITE_OFFSETS`; `StampedSource` `coarse_chunk`/`halo`/`column` AABB delegation; `--woods sizes` parallel cluster pre-jobs + single-pass non-cubic `levels_tiled`; `ChunkMips` stack `&[MaterialId; 512]` + `castle` column/round-trip fix; `svet-audio` 8-frame SIMD-tiled `convolve` & slice-split `render_tap`. |
| **G. `svet-runtime` coordinator & `svet-inspect` decoupling** | plan (Wave 3, after E settles) | 3.1, 3.2, 3.3 | 0 | Promote `WorldRuntime` (streaming+mirror step, atomic 4-way edit invalidation, far-field policy and settle) into `crates/svet-runtime`; extract `svet-inspect` protocol + `profiler` dump so `svet-editor` attaches to `voxel-roguelite` without linking `flythrough`; replace `.replace()` WGSL string surgery with `override`s/modules; split `gpu_world/far.rs`. |
