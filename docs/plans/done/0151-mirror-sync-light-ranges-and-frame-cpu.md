# 0151: Mirror sync, light ranges and frame CPU

> **Status:** done (2026-12-18)
> **Milestone:** M10 — Engine polish & audit Wave 2
> **ADRs:** ADR-0002, ADR-0013, ADR-0046, ADR-0083, ADR-0105, ADR-0112
> **Runs:** Wave 2 on the GPU lock, after [0149](0149-lossless-shader-post-and-far-raster-cuts.md) merges; ahead of Audit Unit G.

## Goal

Eliminate main-thread frame stutter, global store write-lock stalls, dead clip-record VRAM and
light-range eviction churn identified in sections 1.2.3 and 1.3 of the
[2026-12-17 deep audit](../../reviews/2026-12-17-deep-audit.md) (tracked as Audit Unit E in
[performance-and-frame.md](../../backlog/performance-and-frame.md)). Every change is lossless in
rendered output, adds zero knobs and needs no owner window.

## Phases

### Phase 1 — `Residency` updates outside `write_lock` and delta-fed bake residency

**Owner skill:** `dev`

**What:** Move `self.plan.set_resident` and `unset_resident` outside `world.store.write_lock()` in `Streamer::commit_residency`. Replace per-frame `Arc<HashSet<ChunkCoord>>` sharing with the bake thread by keeping a `ChunkSet` on the bake side fed `(loaded_full, left_full)` deltas, eliminating 17,157-entry `Arc::make_mut` clones every streaming frame.

**Done when:**
- `svet-world` streaming tests verify `world.store.write_lock()` performs only `HashMap` insert/remove/take and pending-stamp work, and `Arc::strong_count(&streamer.full_chunks()) == 1` holds across threaded bake steps (zero `HashSet` CoW clones).
- `gpu_bake` and `svet-runtime` queue tests assert lockstep and threaded `BakeQueue` open the exact same resident full chunks across loads, demotions, evictions and `join_bake` handoff.

### Phase 2 — `PoolAlloc` per-page free-slot bitsets and contiguous page locality

**Owner skill:** `dev`

**What:** Replace `BinAlloc::free` `Vec<u32>` scans and LIFO pops with per-page free-slot bitsets (`[u64; 64]`, up to 4,096 slots/page) and per-bin `BTreeSet<u32>` non-full page sets. Compute `spare_in_page` in `O(1)` (`slots_per_page - page_live`), release emptied pages in `O(1)`, and allocate lowest-page lowest-slot first.

**Done when:**
- Unit tests in `gpu_world` assert `O(1)` `spare_in_page`, `alloc`, `free_slot` and `release_page`, identical `Fit::place` predictions under mixed-bin tier-change churn, and contiguous within-page slot assignment on freshly uploaded chunks.
- `gpu_mirror` and `gpu_walk` pass unchanged on lavapipe.

### Phase 3 — `sync_far` stage split, 1-unit clip masks, persistent column queue and `far_pending`

**Owner skill:** `dev`

**What:** Prepend `1` to `BINS` and upload 1-unit (`64 B`) 1-bit opaque masks (and `0`-unit sentinels for uniform/all-opaque bricks) in `upload_clip_record`. Give `sync_far` its own `SyncStats` stage, drop `m.quads.clone()`, avoid `world.clip_coords()` scans on `scroll`, keep `dirty_columns` sorted persistently, stack-allocate `tile_mips`, and add `O(1)` `GpuWorld::far_pending()`.

**Done when:**
- `gpu_far_field` and `far_sun` tests render bit-identical sun-term texels and far-field images while `upload_clip_record` allocates `0` pool units for solid multi-material clip bricks and `1` unit (`64 B`) for mixed surface bricks (`>= 50%` clip-record pool unit drop on outdoor/ruins scenes).
- `SyncStats` reports `far_us` separately from `alloc_us`, `tile_mips` makes `0` heap allocations, `far_fill_line` reads `O(1)` `far_pending()`, and `gpu_world/far.rs` stays `<= 1,200` lines.

### Phase 4 — `lights.rs` binned Best-Fit, 1D-contiguous eviction and cached `ChunkLights`

**Owner skill:** `dev`

**What:** Bin light-sample ranges to quarter-step sizes with Best-Fit lookup, pick eviction victims with a 1D buffer-offset sliding window over `d > d2` chunks instead of uncorrelated 3D farthest-first eviction, avoid full `by_distance` rebuilds on unit focus steps, and cache `(Box<[LightSample]>, total, power)` on clean `ChunkLights`.

**Done when:**
- Unit tests on `Ranges` (extracting `gpu_world/lights/ranges.rs` if needed to stay `<= 1,200` lines) prove a large incoming emitter chunk evicts a minimal contiguous 1D span of `d > d2` ranges rather than scattered chunks, cutting flight re-placement churn (`light_evicted` / `light_chunks_written`) by `>= 50%` on a seeded flight test.
- `gpu_bake` and `gpu_frame` emitter and candidate-table tests pass unchanged.

### Phase 5 — Coalesced `ComputePass`, single `device.poll`, no-op upload skips and flight readings

**Owner skill:** `dev`

**What:** Coalesce consecutive untimed compute dispatches into single `ComputePass` scopes, track written `PassTimer` slots by bitmask to skip empty timed passes safely, coalesce post-submit readbacks to one `device.poll`, skip no-op `write_far_sun`, `clear_buffer(counters)` and unchanged `HudOverlay` writes, and record flight CPU/VRAM ABBA readings.

**Done when:**
- `gpu_frame` and `PassTimer` tests assert untimed `Frame::encode` opens at most `2` `ComputePass`es (`1` without bloom/capture), timed `Frame::encode` skips 0-dispatch passes and returns `0.0 ms` for unwritten slots with zero query-resolve validation errors, and `HudOverlay` issues `0` `write_buffer` calls when unchanged.
- `apps/flythrough/src/run/frame.rs` (`1,179` lines on `main`) stays `<= 1,200` lines.
- Interleaved ABBA flight runs (`flythrough --path --profile-frames --report`, GPU perf lock held) on RTX 3080 (`outdoor` forest and `ruins` flights) record before/after CPU p50/p99 for `mirror sync` (`alloc_us`, `far_us`, `light_place_us`), `stream_step`, main-thread `frame` self-time and clip-record pool bytes in `docs/plans/logs/0151.md` and [docs/nfr.md](../../nfr.md) sections 2, 3 and 5.

## Data shapes

```rust
// crates/svet-render/src/gpu_world/format.rs
pub const BINS: [u32; 11] = [1, 2, 3, 4, 6, 8, 12, 16, 20, 24, 36];

// crates/svet-render/src/gpu_world/readings.rs (added to SyncStats)
pub far_us: u64,
```

`GpuWorld::far_pending(&self) -> u64` (or `pub(crate)` + `debug::far_pending`) returns `f.pending.len() as u64` in `O(1)`. `PassTimer` tracks a `written: AtomicU32` bitmask per frame so `resolve` copies only written timestamp pairs and `read_all_ms` / `try_read_all_ms` fill `0.0` for skipped passes.

## Budgets

Against [docs/nfr.md](../../nfr.md) sections 2 (main-thread frame CPU), 3 (VRAM) and 5 (streaming/sync p99 without stutter):

- **Mirror sync & streaming lock (section 5):** `0` `17,157`-entry `HashSet` clones inside `world.store.write_lock()`, `O(1)` `PoolAlloc` page release/spare queries (replacing `O(|free|)` scans), persistent sorted `dirty_columns` + stack `tile_mips` (`-11` `Vec` allocs/tile), and 1D-binned `lights.rs` eviction (estimate: `mirror sync` flight p99 drops from `15-19 ms` to `< 4 ms` and `light place` p99 drops from `6.3 ms` to `< 1.5 ms` on Ryzen 9 5900HS).
- **Clip-record VRAM & upload bytes (section 3):** `ClipChunk::Cells` drops all palette, bit-plane and wide-payload units that `far_sun.wgsl` never reads, using `0` units for solid multi-material bricks and `1` unit (`64 B`) for mixed surface bricks (estimate: `-55%` to `-85%` clip-record pool VRAM and `belt_copies` bytes).
- **Main-thread frame self-time (section 2):** `O(1)` `far_pending()` (replacing a `133,800`-entry `HashMap` scan every flight frame), `1-2` untimed `ComputePass` scopes instead of `~18-20`, `1` post-submit `device.poll` instead of `3`, and skipped no-op `far_sun` / `counters` / `HudOverlay` buffer writes (estimate: `-1.0` to `-1.6 ms` main-thread CPU self-time per frame on Ryzen 9 5900HS).

## Risks & open questions

- **`PassTimer::resolve` on skipped passes:** Vulkan forbids `vkCmdCopyQueryPoolResults` over unwritten queries in a range. `PassTimer::resolve` must resolve only contiguous written `[2*i .. 2*j)` runs from its `written` bitmask (or zero unwritten slots on CPU readback) rather than calling `resolve_query_set(0..2*passes)` blindly.
- **File-size caps (`check-file-size.mjs`, 1,200 lines):** `apps/flythrough/src/run/frame.rs` is at `1,179` lines and `crates/svet-render/src/gpu_world/far.rs` is at `1,139` lines (`lights.rs` `1,016`, `encode.rs` `1,046`, `gpu_world/mod.rs` `1,026`). Keep `run/frame.rs` and `far.rs` net-negative or split `gpu_world/lights/ranges.rs` so every file stays comfortably under 1,200 lines before Unit G's full `far.rs` split.
- **Sequencing with [0149](0149-lossless-shader-post-and-far-raster-cuts.md):** `0149` touches `far.rs` (`uniform_quads`) and `frame/mod.rs`; `0151` starts after `0149` merges (or stacks from `0149`'s tip). `0151` has zero file overlap with [0150](0150-world-generation-and-audio-simd-throughput.md).

## What this plan does NOT do

- Evicting `MeshPool` quads outside the `far_limit` sphere or under finer resident clip levels — leave far-residency/policy changes to **Audit Unit G** (`svet-runtime` + `gpu_world/far.rs` split) so `0151` stays strictly lossless on drawn geometry.
- Moving 4-way edit invalidation, far-field policy and `svet-inspect` out of `apps/flythrough`, or replacing `.replace()` WGSL surgery with pipeline `override`s — that is **Audit Unit G** (Wave 3, immediately after `0151`).

## What this removes

- Per-frame `17,157`-entry `HashSet<ChunkCoord>` `Arc::make_mut` CoW clones under `world.store.write_lock()` and per-frame `133,800`-entry `f.held` scans in `far_fill_line`.
- `BinAlloc::free: Vec<u32>` linear `filter`/`retain` scans in `PoolAlloc`, `m.quads.clone()` in `upload_clip`, `11` heap `Vec<i32>` allocations per `tile_mips` call, and full `Packed::pack` palette/payload uploads for clip records.
- Redundant per-frame `write_far_sun` (when 0 tiles are due), `clear_buffer(baked.counters)` (outside `COUNT_STORE`), unchanged `HudOverlay` buffer writes, and duplicate post-submit `device.poll` calls.

**Knob growth:** none (`+0` flags, `+0` material rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

None yet.

## Implementation log

| Phase | State | Deviations / notes |
|---|---|---|
| Phase 1 | done | `Streamer::full_chunks()` kept returning `Arc<HashSet<ChunkCoord>>` (public API preserved); added `Streamer::full_residency_delta`, `Streamer::full_chunks_strong_count`, `ResidentFn::tracked`, `LightStoreMut::sync_residency` |
| Phase 2 | done | `debug::free_slots` returns `Vec<u32>` (previously-handed-out free slots per page bitset, ascending) instead of `&[u32]` |
| Phase 3 | done | Added `World::clips_in_window` slab-probe helper; `SyncStats::far_us` placed as 7th stage in `report::SYNC_FIELDS` (`SYNC_N = 37`); outdoor hills clip-record pool units `-75.3%` (`60,538 -> 14,925`, `2,832` solid multi-material bricks at 0 units) |
| Phase 4 | done | Extracted `gpu_world/lights/ranges.rs` and removed `gpu_world/fit.rs`; `first_sync_light_hash` verifies zero-padded binned gaps and hashes packed chunk ranges against the original pinned hash `0x5f031da4af1f6c46`; seeded flight churn `-77.7%` evicted / `-75.1%` written / `-95.6%` replaced |
| Phase 5 | done | Coalesced untimed `Frame::encode` into `<= 2` `ComputePass`es (`1` without bloom/capture); `PassTimer` written bitmask with 256 B aligned resolve runs; `PassTimer::poll_readbacks` single `device.poll`; skipped no-op `write_far_sun`, `clear_buffer(counters)` and unchanged `HudOverlay` writes (`run/frame.rs` `1,189` lines); RTX 3080 ABBA (`outdoor`, `ruins`, `cave`) and settled VRAM recorded in `docs/plans/logs/0151.md` and `docs/nfr.md` (§2, §3, §5) |

### Notes

- Phase 1: `Streamer::full_chunks()` keeps returning `Arc<HashSet<ChunkCoord>>` for public API stability; `Streamer::full_residency_delta` feeds incremental `(loaded_full, left_full)` deltas to `BakeQueue` via `ResidentFn::tracked` + `LightStoreMut::sync_residency`.
- Phase 2: `debug::free_slots` returns `Vec<u32>` (ascending previously-handed-out free slots `< hwm`) from per-page `[u64; 64]` bitsets instead of `&[u32]`.
- Phase 3: `World::clips_in_window` probes only entering slab cells when `entering <= clips.len()`. `SyncStats::far_us` sits as the 7th stage in `report::SYNC_FIELDS` (`SYNC_N = 37`).
- Phase 4: extracted `gpu_world/lights/ranges.rs` (`872` lines) and deleted unused `gpu_world/fit.rs`; `first_sync_light_hash` in `gpu_mirror_budget.rs` verifies zero-filled binned gaps and hashes packed `[start..start+len)` chunk ranges against the unchanged `FIRST_SYNC_LIGHT_HASH` (`0x5f031da4af1f6c46`).
- Phase 5: placed `poll_readbacks` on `PassTimer` (`PassTimer::poll_readbacks`) so `Frame` keeps `61 <= 62` `pub fn`s and root exports stay unchanged. `PassTimer::resolve` resolves contiguous written `[start..end)` pairs at `256 B` (`QUERY_RESOLVE_BUFFER_ALIGNMENT`) stride into packed `ReadbackRing` slots and clears the slot on partial masks. Pre-allocated `HudOverlay::last_cells` to preserve `gpu_hud`'s 1-allocation assertion. `--path` flight runs always enable `PassTimer` (measuring timed empty-pass skips + single `device.poll`); untimed `1-2` `ComputePass` coalescing is verified by `gpu_frame::untimed_encode_coalesces_compute_passes_and_timed_skips_empty_passes`. `ruins` and `cave` flight ABBA cells ran under the workstation `3301/4683 MHz` CPU cap (loaded: indicative; quiet uncapped re-read owed).

### Close triggers

- **Public API changed:** `svet-world`: `World::clips_in_window`, `Streamer::full_residency_delta`, `Streamer::full_chunks_strong_count`, `FullResidencyCursor`, `FullResidencyDelta`. `svet-render`: `BINS: [u32; 11]` (prepended `1`), `SyncStats::far_us`, `GpuWorld::far_pending`, `ResidentFn::tracked`, `LightStoreMut::sync_residency`, `PassTimer::poll_readbacks`, `HudOverlay::buffer_writes`, `debug::free_slots -> Vec<u32>`, `debug::far_pending`, `debug::compute_passes` (zero root re-exports changed, zero `Frame` `pub fn`s added).
- **Budget readings:** `docs/nfr.md` (§2, §3, §5), `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/nfr/05-streaming.md`, and `docs/plans/logs/0151.md` (ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, 1920x1080 Floor, ABBA `a8109e53` vs `e04bee86`: `update + poll + sync` p99 `-6.4%` outdoor / `-21.3%` ruins / `-4.2%` cave, max `-29.8%` outdoor / `-28.4%` ruins; `sync_us` p99 `-3.4%` outdoor / `-12.8%` ruins / `-6.2%` cave; `alloc_us` p99 `-59.7%` outdoor / `-75.2%` ruins with `far_us` split out; settled mirror live VRAM `-92.0 MB` (`-21.3%`, clip-record delta `-77.3%`) outdoor and `-209.7 MB` (`-47.6%`, clip-record delta `-94.0%`) ruins; peak RSS `-517 MB` outdoor / `-933 MB` ruins; `cave` `light_fit_steps` p99 `-93.4%` and `light_free_ranges` `-73.0%`).
- **Tip check:** `tip check exit 0 at e04bee86` (`scripts/lane.sh phase --since main`, workspace clippy with `flythrough/wasm,profiler,far-read`, `cargo fmt --all --check`, `cargo deny check`, `node scripts/ci-cheap.mjs`).
- **Close review (fresh session, 2026-12-18):** **CLOSED** at `5d401706` (merged with `main` `87a0a7cf`). All Phases 1–5 verified against Done-when criteria and ADRs (zero blocking findings). Gates on lavapipe: workspace gate `2,190/2,190` passed (`329` skipped, `1,235.8 s`), `--sole --since main` `7/7` passed, doctests `21/21` passed (`2` ignored), area soak `40/40` passed (`1,037.1 s`), clippy (`--all-targets --features flythrough/wasm,flythrough/profiler,flythrough/far-read -- -D warnings`), `cargo fmt --all --check`, `cargo deny check`, and `ci-cheap.mjs` `20/20` all green. RTX 3080 spot check on 6 touched GPU binaries: `101/101` passed. Net `loc.mjs` delta vs `main`: `+570` Rust code, `+2,103` Rust test, `+220` comment, `0` WGSL, `+0` knobs (`fit.rs` removed). Non-blocking notes: `untimed_encode_coalesces_compute_passes_and_timed_skips_empty_passes` (`17.7 s`) and `lockstep_and_threaded_bake_queue_match_delta_residency` (`13.0 s`) ran over 10 s under parallel lavapipe load; `ruins` and `cave` flight ABBA cells ran under CPU cap (quiet uncapped re-read owed).
- **Outstanding `human` phases:** none

## Followups

- **Audit Unit G (Wave 3):** promote `WorldRuntime` (4-way edit invalidation, streaming+mirror step, far-field residency/settle) into `crates/svet-runtime`, decouple `svet-inspect` and `profiler` from `flythrough` for `svet-editor`, replace `.replace()` WGSL surgery with `override`s, and split `gpu_world/far.rs`.
