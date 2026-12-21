# 0160: Stamped castle far field and shared prefabs

> **Status:** in-progress, 2026-12-21
> **Created:** 2026-12-19
> **Milestone:** M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0028, ADR-0066, ADR-0091, ADR-0095
> **Runs:** World lane #2, after Plan 0159 (Phases 1–2 are CPU-only in `svet-world` and can run without the GPU lock)

## TL;DR

Eliminate per-placement rotated `Prefab` cloning in `svet_world::StampedSource` and `WorldWriter::stamp` by indexing shared `Arc<Prefab>` + `Rot` directly, implement coarse clip-level composition (`coarse_chunk` and `coarse_halo`) across intersecting `StampedSource` placements using precomputed prefab mip levels (preserving thin 1–2 voxel castle battlements and roofs via any-solid surface coverage), and turn `--far-field on` back on for `--castle` and `svet-tester`'s `castle-sun` scene.

## Context & decision

Plan 0150 Phase 2 added a BVH fast path to `StampedSource::coarse_chunk` (`crates/svet-world/src/source.rs:475-511`) that delegates disjoint queries to `self.base`, while intersecting castle clip chunks still fall back to full-chunk generation (`Args::coarse_path` disables `--far-field` under `--castle` and `--vox`, leaving flat haze behind `castle-skyline.webp` and keeping `castle-sun` out of `Scene::TESTER` in `apps/flythrough/src/path.rs:117`). Meanwhile `StampedSource::new` (`source.rs:357`) and `World::stamp` (`stamp.rs:466,507`, via `WorldWriter::stamp` in `writer.rs:101`) still materialise rotated `Prefab` copies per placement even though `prefab::Turned` (`prefab.rs:857`) and `stamp::Voxels` (`stamp.rs:172-238`) already read `(Arc<Prefab>, Rot)` views directly. Sharing `Turned` placements (with `Arc`-backed `Prefab` brick slices) and lazy coarse prefab mip levels solves both memory scaling and instant `O(cells)` intersecting far-field composition in `svet-world`.

- **Rejected:** downsampling 8–512 full `64^3` castle chunks at runtime for intersecting clip chunks (stalls `streaming the far ground` by seconds).
- **Rejected:** majority-of-8 mip downsampling on thin architectural slabs (drops 1–2 voxel castle roofs and crenellations at levels `1..3`; surface/any-solid structural mip rules keep silhouettes watertight).

## Implementation phases

### Phase 1: Shared `Turned` (`(Arc<Prefab>, Rot)`) placements in `StampedSource` and `WorldWriter::stamp`
- **Owner skill:** dev
- **What:** Store `prefab::Turned` (`(Arc<Prefab>, Rot)`) on `StampedSource` placements and `World` pending placements (with `Arc`-shared `Prefab` brick buffers) instead of materialising rotated `Prefab` copies per placement, blitting through `stamp::Voxels` while keeping chunk output bit-identical.
- **Files touched:** `crates/svet-world/src/source.rs`, `crates/svet-world/src/stamp.rs`, `crates/svet-world/src/prefab.rs`, `crates/svet-world/src/writer.rs`, `crates/svet-world/src/log.rs`, `crates/svet-world/tests/cpu/stamp.rs`
- **Done when:** `StampedSource` with `1,000` rotated placements of one `64^3` prefab allocates `< 2 MiB` beyond the single `Arc<Prefab>` (`crates/svet-world/tests/cpu/stamp.rs`, `< 2 s`), `WorldWriter::stamp` and `Op::Stamp` past residency store `Turned` without materialising rotated copies or cloning brick buffers, and all existing `stamp`, `castle_vector` and `castle_outdoor_vector` hashes (`apps/flythrough/tests/cpu/determinism.rs`) remain bit-identical.

### Phase 2: Intersecting `StampedSource` / `ClearedSource` coarse path and thin-roof silhouettes
- **Owner skill:** dev
- **What:** Implement `StampedSource` and `ClearedSource` `coarse_chunk` and `coarse_halo` for intersecting clip boxes by compositing cached coarse prefab levels over `base.coarse_chunk` without calling `base.chunk`, preserving 1–2 voxel architectural roofs and crenellations across levels `1..3`.
- **Files touched:** `crates/svet-world/src/source.rs`, `crates/svet-world/src/prefab.rs`, `crates/svet-world/src/prefab/levels.rs`, `crates/svet-world/src/mips.rs`, `crates/svet-world/tests/cpu/stamp.rs`, `apps/flythrough/src/structures/mod.rs`, `apps/flythrough/tests/cpu/far_field_source.rs`
- **Done when:** A 1-voxel solid roof slab over an enclosed room and the castle's curtain wall / spire battlements remain solid with zero sky holes at clip levels `1`, `2` and `3` (`crates/svet-world/tests/cpu/stamp.rs`, `< 2 s`), `ClearedSource::coarse_chunk` clears its banked air box and writes its stone `fill` box at levels `1..3`, and `StampedSource::coarse_chunk` over the 66-placement fortress calls `base.chunk` `0` times (`apps/flythrough/tests/cpu/far_field_source.rs`, `< 4 s`).

### Phase 3: Clear overhanging castle trees, enable `--far-field` under `--castle` / `--vox`, and restore `castle-sun`
- **Owner skill:** dev
- **What:** Raise the outdoor castle clear ceiling and exclude overhanging `ForestSurface` trees around `Site::hills`, enable `Args::coarse_path` for `--castle` and `--vox` over coarse-capable bases, restore `CastleSun` to `Scene::TESTER`, and refresh `castle-skyline` (`seed: 1`, `--settle-far`).
- **Files touched:** `apps/castle/src/lib.rs`, `apps/flythrough/src/trees.rs`, `apps/flythrough/src/setup.rs`, `apps/flythrough/src/cli/parse.rs`, `apps/flythrough/src/cli/tests.rs`, `apps/flythrough/src/path.rs`, `apps/flythrough/tests/cpu/castle.rs`, `apps/flythrough/tests/cpu/path.rs`, `apps/flythrough/tests/gpu_far_field.rs`, `apps/tester/tests/cpu/run.rs`, `docs/images/shots.json`, `docs/images/castle-skyline.webp`, `docs/plans/logs/0160.md`
- **Done when:** `--source outdoor --castle` on `seed 1` leaves zero floating canopy voxels above or straddling `Site::clear_box` (`apps/flythrough/tests/cpu/castle.rs`, `< 3 s`, keeping `castle_outdoor_vector` unchanged), `flythrough --source outdoor --castle --far-field on` fills all three clip levels (`gpu_far_field` asserts nonzero level-1..3 hits past the fortress on lavapipe, `< 9 s`), `Scene::TESTER` (`apps/flythrough/src/path.rs`) includes `castle-sun` (`7` scenes) with path and tester menu tests green (`< 3 s`), and `castle-skyline.webp` (`seed: 1`, `--settle-far`) shows 1 km hills past the castle (`shoot-images.mjs --only castle-skyline`, plus `--check` on `castle` / `castle-portal`).

### Phase 4: Owner window on `castle-skyline` and `castle-sun` far field
- **Owner skill:** human
- **What:** Inspect the `castle-skyline` rehearsal sheet and fly `--source outdoor --castle` (`skyline`, `approach`, `ward`) in a live Linux window verifying castle battlements, clean tree borders around the glacis, and distant 1 km hills.
- **Files touched:** `docs/plans/logs/0160.md`
- **Done when:** The owner confirms the hills past the castle fill smoothly with intact fortress silhouettes and approves `castle-skyline.webp`.

## Data shapes

```rust
// illustrative: shared placement entry in crates/svet-world/src/source.rs
struct PlacedPrefab {
    turned: Turned, // (Arc<Prefab>, Rot)
    levels: Arc<[Option<Prefab>; CLIP_LEVELS as usize]>, // cached per unique Prefab::id()
    lo: [i64; 3],
    hi: [i64; 3],
}
```

## Budgets

- **`docs/nfr.md` §3 Memory & §7 Startup:** Sharing `(Arc<Prefab>, Rot)` cuts multi-placement prefab RAM to `O(unique_prefabs)`, and intersecting `coarse_chunk` keeps `--source outdoor --castle --far-field on` first-frame wait within `1.5x` bare outdoor hills (`docs/plans/logs/0160.md`).

## Risks & open questions

- **`ClearedSource` under `--castle` and `Plan 0159` giant trees:** `ClearedSource` (`apps/flythrough/src/structures/mod.rs:171`) carves a banked air box (`Site::clear_box` up to `w = 649`, `CLEAR_BANK = 100`) and fills a stone plinth box before `StampedSource` stamps the castle, while `ForestSource` plants `575`-voxel giant trees (`~170`-voxel crown reach) *under* `ClearedSource` on rim hills up to `w = +98` (`98 + 575 = 673 > 649`), leaving floating canopy tops or sliced overhanging limbs (`docs/backlog/world-and-streaming.md`, 2026-12-21). Phase 2 implements `ClearedSource::{coarse_chunk, coarse_halo}` for clip levels `1..3`, and Phase 3 both raises the clear ceiling past the tallest hill + giant tree and excludes tree axes from `ForestSurface` within the castle clear box plus per-layer crown reach when `--castle` is active.

## What this plan does NOT do

- Does not add fourth/fifth clip levels beyond 1 km (`docs/backlog/world-and-streaming.md`).
- Does not add runtime staged reveal/demolish ops (that is Plan 0084).

## What this removes

- Removes per-placement rotated `Prefab` buffer duplication in `StampedSource` and `World::stamp`, and removes the `ClipFill::Unsupported` `--far-field` disable hack for `--castle` and `--vox`.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-21 | architect | 1–3 | Pre-lane drift check: updated `tests/cpu/` and `Scene::TESTER` (`apps/flythrough/src/path.rs`) paths, noted existing `prefab::Turned` / `stamp::Voxels`, placed `ClearedSource` coarse path in `apps/flythrough/src/structures/mod.rs`, and added castle clear-ceiling + `ForestSurface` tree-overhang exclusion so `seed: 1` `castle-skyline` has zero floating canopy fragments. |
| 2026-12-21 | owner | 3–4 | Window passed far-field castle hills, borders and `castle-skyline.webp`; route `--path castle-sun` through the church entrance down the nave to the altar and up toward the stained glass, and give open-sky tester scenes golden-hour sunrise/sunset times (`castle-sun` sunrise/sunset, `ruins` sunset, `outdoor` low `10°` sun, keeping `woods` as the one daylight scene). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Shared `Turned` (`(Arc<Prefab>, Rot)`) placements in `StampedSource` and `WorldWriter::stamp` | dev | done |
| 2: Intersecting `StampedSource` / `ClearedSource` coarse path and thin-roof silhouettes | dev | done |
| 3: Clear overhanging castle trees, enable `--far-field` under `--castle` / `--vox`, and restore `castle-sun` | dev | done |
| 4: Owner window on `castle-skyline` and `castle-sun` far field | human | done |

### Notes

- Post-Window 2 polish (`2d2b6bfa`): routed `CASTLE_SUN_KEYS` smoothly through the inner gate and church west portal entrance down the nave to the altar and rising up through `CastleShot::Nave` toward the backlit west rose stained-glass window (`48.5 s`), set golden-hour `--time 16:45` on `Scene::CastleSun` and `Scene::Ruins` (keeping `Outdoor` `--sun 10,180` and `Woods` `--sun 35,215` daylight), and updated `docs/flythrough.md`.
- Pre-merge CI chore (`e6532449`): enabled `naga` `"hlsl-out"` in `Cargo.toml` for macOS `pipeline_times` example builds and synchronised `crates/svet-world/tests/cpu/persist.rs`'s 3-way race test with `wait_idle` on reload turns + an `after_stream` barrier.

### Close triggers

- **Public API changed:** `ClearedSource` / `StampedSource` implement `coarse_chunk` and `coarse_halo` over intersecting boxes; `Site::CLEAR_CEILING_EXTRA` and `ForestSource::woods_excluding` / `ForestSource::woods_built_excluding` exclude overhanging castle trees; `Scene::TESTER` restored to 7 scenes (`castle-sun` included, golden-hour `--time 16:45` on `CastleSun` and `Ruins`, church-interior `CASTLE_SUN` route)
- **Budget readings:** `docs/nfr.md` §3 RAM (`1,000` rotated `64^3` placements `< 2 MiB` overhead beyond `559,176 B` shared `Arc<Prefab>`, `castle: placed in 0 ms`) and §7 `--source outdoor --castle --far-field on` on RTX 3080 Laptop (`1280x720` Floor, exclusive lock, load1 `4.95..5.80`): `streaming the far ground` `422 ms` (bare castle) / `400 ms` (sparse castle) vs `453 ms` bare outdoor (`0.93x` / `0.88x`); pre-roll first-frame `2.40 s` / `2.99 s` vs `6.24 s` (`0.38x` / `0.48x`); `--settle-far` first-frame `15.78 s` bare castle vs `12.22 s` bare outdoor (`1.29x <= 1.5x`)
- **Tip check:** exit 0 at `e6532449` (`ci-cheap.mjs` `22/22`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --features flythrough/profiler,flythrough/far-read -- -D warnings`, `cargo check --examples -p svet-render`, `svet-world` `persist::`, `flythrough` `path` `29/29` including `the_castle_sun_path_flies_in_air` `6.735 s`, `svet-tester` `16/16`, `structure_tests` `10/10`, `test-changed --profile quick` `1851/1853` + both transient-timeout tests green on rerun; `gpu_far_field` `22/22` RTX + `6.99 s` lavapipe, `shoot-images.mjs --check` `3/3`)
- **Outstanding `human` phases:** none (Phase 4 passed Window 2)

## Followups
