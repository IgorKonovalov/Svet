# 0150: World generation and audio SIMD throughput

> **Status:** done (2026-12-18)
> **Milestone:** M10 — Engine polish & audit Wave 2
> **ADRs:** ADR-0003, ADR-0017, ADR-0041, ADR-0097, ADR-0110
> **Runs:** Wave 2 CPU throughput lane (zero GPU lock), after [0148](0148-headless-wasm-audio-sim-and-shell-fixes.md) merges; in parallel with [0143](../0143-the-smoothed-sky-normal-computed-once.md) and [0149](../0149-lossless-shader-post-and-far-raster-cuts.md).

## Goal

Remove wasted chunk/halo/column evaluations, thread-stalling crown initialization, cubic empty-space
mip sweeps, per-brick heap allocations and scalar audio FIR loops identified in section 1.4 of the
[2026-12-17 deep audit](../../reviews/2026-12-17-deep-audit.md) (and tracked in
[world-and-streaming.md](../../backlog/world-and-streaming.md)). Every world and prefab cut preserves
bit-identical voxels, adds zero knobs and runs without the GPU lock.

## Phases

### Phase 1 — `Ruins` band early-outs, `Halo`/`Site` caches, Z-culled drape and `SITE_OFFSETS`

**Owner skill:** `dev`

**What:** Extend `Bounded` (`apps/ruins/src/vegetation.rs`) with level-0 `canyon.band` early-outs on `chunk` and `halo`, and add the same band skip to `RuinsSource::halo`. Reuse thread-local `Halo` buffers in `DecoratedSource` (splitting `decorate/halo.rs` so `decorate/mod.rs` stays `< 1,200` lines), cache `(cx, cy) -> Option<Site>` per worker, Z-cull `PlantedSource::plant_into` before `drape::lay_in`, and declare `SITE_OFFSETS` on `Moss` and `Stain`.

**Done when:**
- Deterministic seed hashes over a full `Ruins` 3D chunk box (`chunk`, `halo`, `column` and `coarse_chunk` across air, surface, cave and deep-stone strata) match pre-change output bit-for-bit.
- `PassCount` tests on `Moss` and `Stain` verify `with_sites(true)` produces identical decidings and anchored tufts/vines while cutting `anchor_calls` to holding surface/hanging sites.
- `crates/svet-world/src/decorate/mod.rs` and every touched file pass `check-file-size.mjs` (`<= 1,200` lines).

### Phase 2 — `StampedSource` fast-path delegation outside placed AABBs

**Owner skill:** `dev`

**What:** Add union and spatial AABB bounds over placed stamps on `StampedSource` (`crates/svet-world/src/source.rs`) so `coarse_chunk`, `coarse_halo`, `halo`, `column` and `direct_column` delegate directly to `self.base` whenever the queried chunk, halo box or `(x, y)` column is disjoint from all placements, falling back to stamped composition only on intersecting regions.

**Done when:**
- Unit tests in `svet-world` assert `StampedSource` returns bit-identical `chunk`, `halo`, `column`, `coarse_chunk` and `coarse_halo` answers both inside and outside overlapping and rotated placements, while counting `self.base.chunk` calls to prove disjoint `halo` (1 call vs 27), `column` and `coarse_chunk` delegate directly.

### Phase 3 — Parallel tree clusters, non-cubic prefab mips, stack `ChunkMips` and castle build

**Owner skill:** `dev`

**What:** Pre-build distinct species crown clusters in parallel before variant jobs in `apps/flythrough/src/trees/grown.rs`. Tile `levels_tiled` (`crates/svet-world/src/prefab/levels.rs`) over non-cubic `[sx, sy, sz]` bounds and run only `1..=n` reductions per level `n` (preserving each level's `2^(n-1)` XY lattice offset). Use a stack `[MaterialId; 512]` buffer in `ChunkMips::pack` (`mips.rs`), flatten `tile_voxels` columns in `apps/castle/src/tiles.rs`, and skip `castle_source`'s `.vox` encode/parse round-trip when `--castle-out` is `None`.

**Done when:**
- `far_copies_match_the_downsample` and a tall non-cubic (`150 x 150 x 575`) prefab test assert bit-identical `Prefab` far copies at levels `1..=3` against the cubic reference.
- `ChunkMips::from_chunk` allocates zero `Box<[MaterialId; 512]>` buffers on uniform chunks, `apps/castle` tile tests stay bit-identical, and `castle_source` maps `&VoxFile` directly unless `--castle-out` is passed.

### Phase 4 — 8-frame SIMD HRTF convolution, two-slice echo rings and NFR readings

**Owner skill:** `dev`

**What:** Tile `convolve` (`crates/svet-audio/src/mixer/spatializer.rs`) across 8 output frames (`[f32; 8]` SIMD accumulators) and convolve left/right ear HRIR taps in one pass over the input window. Replace `.chain(...)` ring iterators in `write_echo` and `render_tap` (`mixer/render.rs`) with two contiguous slice loops, and record `Ruins`, `--woods sizes`, `--castle` and `svet-audio` benchmarks.

**Done when:**
- `convolve_matches_a_naive_f64_convolution` and `svet-audio` mixer/tap unit tests pass within `1e-5` relative error against `f64`, with zero allocations on the render callback path.
- Before/after CPU wall-time and throughput readings for `Ruins` chunk/residency streaming ([docs/nfr.md](../../nfr.md) section 5), `--woods sizes` and `--castle` startup ([docs/nfr.md](../../nfr.md) section 7), and the 32-voice `svet-audio` static/turning mixer bench ([docs/nfr.md](../../nfr.md) section 9) are recorded in `docs/plans/logs/0150.md`.

## Data shapes

No public API breaks. `Moss` and `Stain` (`apps/ruins/src/overgrowth.rs`) define existing trait constants `Decoration::SITE_OFFSETS`, `Decoration::SITE_READS` and `Decoration::site`; `StampedSource<S>` (`crates/svet-world/src/source.rs`) implements the existing optional `WorldSource` methods (`halo`, `column`, `direct_column`, `coarse_chunk`, `coarse_halo`) and keeps an internal placement AABB index.

## Budgets

Against [docs/nfr.md](../../nfr.md) sections 5 (streaming/generation), 7 (startup/content build) and 9 (audio callback):

- **`Ruins` and `StampedSource` streaming (section 5):** sky and deep-rock `Ruins` chunks/halos skip 2-pass `Halo` allocation + canyon/scatter evaluation in `O(1)` via `canyon.band`; disjoint `StampedSource` regions drop `27x` `halo` chunk amplification and unlock `coarse_chunk` far-field fast paths (estimate: `2x-4x` faster `Ruins` residency drain and stamped-world far-field fill on Ryzen 9 5900HS).
- **`--woods sizes`, `--castle` and `ChunkMips` (section 7):** zero `OnceLock` worker stalls on giant-tree species, `~13x` fewer `levels_tiled` tiles on `150x150x575` giant trees (`584^3 -> 160x160x584`) plus `50%` fewer inner mip reductions, `0` heap allocations on uniform `ChunkMips` bricks (down from `73` `Box` allocs/chunk), `1` flat buffer instead of `65,536` `Vec`s per castle tile, and no unused `.vox` encode/parse round-trip at `--castle` startup.
- **`svet-audio` mixer callback (section 9, `< 1.0 ms` per 256-frame block at 48 kHz for 32 HRTF voices):** 8-frame x dual-ear FIR register reuse cuts input loads `8x-16x`, and two-slice ring loops vectorize `write_echo` and `render_tap` (estimate: `3x-5x` faster `spatializer::convolve` on Ryzen 9 5900HS).

## Risks & open questions

- **`levels_tiled` per-level XY lattice offset:** In `crates/svet-world/src/prefab/levels.rs`, level `n`'s downsample offset is `2^(n-1) - anchor` mod 8 in X and Y (`1, 2, 4` for `n = 1, 2, 3`). Keep each level's exact `o` offset so `far_copies_match_the_downsample` stays bit-identical; cut cost via non-cubic `[sx, sy, sz]` tile bounds and stopping `cube_levels_at` at depth `n` instead of sharing a single `o` across all three levels.
- **`decorate/mod.rs` line cap (`1,182 / 1,200` lines):** Extract `Halo` and thread-local buffer pooling into `crates/svet-world/src/decorate/halo.rs` in Phase 1 before adding cache plumbing.
- **Overlap with [0148](0148-headless-wasm-audio-sim-and-shell-fixes.md):** `0148` edits `svet-world`, `svet-audio` and `apps/flythrough/src/setup.rs`; `0150` starts strictly after `0148` merges into `main`.

## What this plan does NOT do

- `Residency::update` CoW cloning outside `Streamer`'s `write_lock` or `GpuWorld` mirror upload changes — those belong to **Audit Unit E** (and **Unit G** for `svet-runtime` wiring).
- Stamped-castle coarse far-field downsampling inside intersecting castle tiles — that remains the dedicated stamped-castle far-field plan on the World track.

## What this removes

- Unconditional 73-brick `Box::new([AIR; BRICK_VOXELS])` heap allocations in `ChunkMips::pack` for uniform mip bricks.
- `65,536` per-column `Vec<&Part>` heap allocations per `256x256` tile in `apps/castle/src/tiles.rs`.
- Unrequested in-memory `.vox` encode + parse round-trip in `apps/flythrough/src/setup.rs` (`castle_source`) when `--castle-out` is `None`.
- Wasted level-2/3 mip reductions during `n = 1` and `n = 2` sweeps in `crates/svet-world/src/prefab/levels.rs`.

**Knob growth:** none (`+0` flags, `+0` material rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

None yet.

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `Ruins` band early-outs, `Halo`/`Site` caches, Z-culled drape and `SITE_OFFSETS` | dev | done |
| 2: `StampedSource` fast-path delegation outside placed AABBs | dev | done |
| 3: Parallel tree clusters, non-cubic prefab mips, stack `ChunkMips` and castle build | dev | done |
| 4: 8-frame SIMD HRTF convolution, two-slice echo rings and NFR readings | dev | done |

### Notes

- Phase 3: the crate's mip builders are `ChunkMips::build` and `ChunkMips::build_with` (not `from_chunk`); both short-circuit uniform chunks and `mips::pack` uses a reused stack `[MaterialId; 512]` buffer with `Brick::encode` (zero `Box` allocations in `mips.rs`).
- Phase 4: `crates/svet-audio/tests/cpu/output_hash.rs` Linux bit-exact hash updated from `0x0d8b_e480_6834_b873` to `0x0750_363b_3d59_beba` due to sequential tap summation order in 8-frame SIMD convolution; cross-platform stretch energies stay within `1e-8` relative and probe samples within `3e-7` absolute of the pre-change pins.

### Close triggers

- Public API changed: no (`Moss`/`Stain` implement existing `Decoration` site methods; `StampedSource` implements existing optional `WorldSource` methods).
- Budget readings: recorded in [logs/0150.md](../logs/0150.md) (ASUS ROG GA503QS, Ryzen 9 5900HS, exclusive perf lock, CPU-capped at `3301 / 4683 MHz`).
- Outstanding human phases: none.

### Close review (2026-12-18, fresh session)

- Verdict: **CLOSED** (zero blocking findings).
- Gates (`16eeca55`, Ryzen 9 5900HS, CPU-capped `3301 / 4683 MHz`, lavapipe Mesa 26.2.5): workspace `--profile gate` **2,160/2,160** passed (`329` skipped, `1995.9 s` nextest wall); `--sole --since main` **0** sole tests in reach; `--workspace --doc` **20/20** passed (`2` ignored); area soak **3/3** passed (`stamp_tally_agrees_with_apply_on_random_boxes`, `no_fortress_voxel_floats`, `giant_far_copies_match_the_downsample`, `55.3 s`); `clippy --workspace --all-targets --features flythrough/wasm,flythrough/profiler,flythrough/far-read -- -D warnings` clean; `cargo fmt --all --check` clean; `ci-cheap.mjs` **20/20** passed; `cargo deny` `bans`/`licenses`/`sources` ok (`advisories` flagged 3 pre-existing `wasmtime 50.0.4` advisories in `main`'s untouched `Cargo.lock`).
- `loc.mjs` net delta vs `main`: `+714` Rust code, `+686` Rust test, `+101` comments, `+0` WGSL, `+0` knobs.

## Followups

- **Stamped castle far field (World track):** coarse `StampedSource` mip synthesis for chunks that *do* intersect placed prefabs (building on Phase 2's disjoint fast path).
