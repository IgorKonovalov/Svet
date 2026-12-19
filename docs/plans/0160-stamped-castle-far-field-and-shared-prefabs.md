# 0160: Stamped castle far field and shared prefabs

> **Status:** approved, 2026-12-19
> **Created:** 2026-12-19
> **Milestone:** M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0028, ADR-0066, ADR-0091, ADR-0095
> **Runs:** World lane #2, after Plan 0159 (Phases 1–2 are CPU-only in `svet-world` and can run without the GPU lock)

## TL;DR

Eliminate per-placement rotated `Prefab` cloning in `svet_world::StampedSource` and `WorldWriter::stamp` by indexing shared `Arc<Prefab>` + `Rot` directly, implement coarse clip-level composition (`coarse_chunk` and `coarse_halo`) across intersecting `StampedSource` placements using precomputed prefab mip levels (preserving thin 1–2 voxel castle battlements and roofs via any-solid surface coverage), and turn `--far-field on` back on for `--castle` and `svet-tester`'s `castle-sun` scene.

## Context & decision

Plan 0150 Phase 2 added a BVH fast path to `StampedSource` (`crates/svet-world/src/source.rs:325-342`) that delegates disjoint `coarse_chunk` queries to `self.base`, while intersecting castle clip chunks still fall back (`Args::coarse_path` disables `--far-field` under `--castle` and `--vox`, leaving flat haze behind `castle-skyline.webp` and keeping `castle-sun` out of `Scene::TESTER`). Meanwhile `StampedSource::new` (`source.rs:357`) and `WorldWriter::stamp` (`stamp.rs:447`) still materialise rotated `Prefab` copies per placement. Sharing `(Arc<Prefab>, Rot)` with lazy per-`(PrefabId, Rot)` coarse mip levels solves both memory scaling and instant `O(cells)` intersecting far-field composition in `svet-world`.

- **Rejected:** downsampling 8–512 full `64^3` castle chunks at runtime for intersecting clip chunks (stalls `streaming the far ground` by seconds).
- **Rejected:** majority-of-8 mip downsampling on thin architectural slabs (drops 1–2 voxel castle roofs and crenellations at levels `1..3`; surface/any-solid structural mip rules keep silhouettes watertight).

## Implementation phases

### Phase 1: Shared `(Arc<Prefab>, Rot)` placements in `StampedSource` and `WorldWriter::stamp`
- **Owner skill:** dev
- **What:** Store `(Arc<Prefab>, Rot)` on `StampedSource` placements and `World` pending placements instead of cloning rotated `Prefab` buffers per placement, mapping coordinates through `Rot::inverse()` on read while keeping chunk output bit-identical.
- **Files touched:** `crates/svet-world/src/source.rs`, `crates/svet-world/src/stamp.rs`, `crates/svet-world/src/prefab.rs`, `crates/svet-world/tests/stamp.rs`
- **Done when:** `StampedSource` with `1,000` rotated placements of one `64^3` prefab allocates `< 2 MiB` beyond the single `Arc<Prefab>` (`crates/svet-world/tests/stamp.rs`, `< 2 s`), `WorldWriter::stamp` past residency stores `Arc<Prefab>` without cloning brick buffers, and all existing `stamp` and `castle_vector` hashes remain bit-identical.

### Phase 2: Intersecting `StampedSource::coarse_chunk` and thin-roof silhouette preservation
- **Owner skill:** dev
- **What:** Implement `StampedSource::coarse_chunk` and `coarse_halo` for placement-intersecting clip boxes by compositing cached coarse prefab levels over `self.base.coarse_chunk`, preserving 1–2 voxel architectural roofs and crenellations across levels `1..3`.
- **Files touched:** `crates/svet-world/src/source.rs`, `crates/svet-world/src/prefab/levels.rs`, `crates/svet-world/src/mips.rs`, `crates/svet-world/tests/stamp.rs`, `apps/flythrough/tests/far_field_source.rs`
- **Done when:** A 1-voxel solid roof slab over an enclosed room and the castle's curtain wall / spire battlements remain solid with zero sky holes at clip levels `1`, `2` and `3` (`crates/svet-world/tests/stamp.rs`, `< 2 s`), and `StampedSource::coarse_chunk` over the 66-placement fortress calls `self.base.chunk` `0` times (`far_field_source.rs`, `< 4 s`).

### Phase 3: Enable `--far-field` under `--castle` / `--vox` and restore `castle-sun` to `svet-tester`
- **Owner skill:** dev
- **What:** Enable `Args::coarse_path` for `--castle` and `--vox` over coarse-capable base sources, restore `castle-sun` to `Scene::TESTER`, update `castle-skyline` in `docs/images/shots.json` with `--far-field on`, and verify in `gpu_far_field` and one live Linux check.
- **Files touched:** `apps/flythrough/src/cli/parse.rs`, `apps/flythrough/src/scene.rs`, `apps/tester/src/`, `apps/flythrough/tests/gpu_far_field.rs`, `docs/images/shots.json`, `docs/images/castle-skyline.webp`, `docs/plans/logs/0160.md`
- **Done when:** `flythrough --source outdoor --castle --far-field on` fills all three clip levels (`gpu_far_field` asserts nonzero level-1..3 hits past the fortress on lavapipe, `< 9 s`), `Scene::TESTER` includes `castle-sun` with air-path tests green (`< 3 s`), and `castle-skyline.webp` shows 1 km hills past the castle (`shoot-images.mjs --only castle-skyline`).

### Phase 4: Owner window on `castle-skyline` and `castle-sun` far field
- **Owner skill:** human
- **What:** Inspect the `castle-skyline` rehearsal sheet and fly `--source outdoor --castle` (`skyline`, `approach`, `ward`) in a live Linux window verifying castle battlements and distant 1 km hills.
- **Files touched:** `docs/plans/logs/0160.md`
- **Done when:** The owner confirms the hills past the castle fill smoothly with intact fortress silhouettes and approves `castle-skyline.webp`.

## Data shapes

```rust
// illustrative: shared placement entry in crates/svet-world/src/source.rs
struct PlacedPrefab {
    prefab: Arc<Prefab>,
    levels: [Prefab; CLIP_LEVELS as usize], // shared per unique (PrefabId, Rot)
    rot: Rot,
    lo: [i64; 3],
    hi: [i64; 3],
}
```

## Budgets

- **`docs/nfr.md` §3 Memory & §7 Startup:** Sharing `(Arc<Prefab>, Rot)` cuts multi-placement prefab RAM to `O(unique_prefabs)`, and intersecting `coarse_chunk` keeps `--source outdoor --castle --far-field on` first-frame wait within `1.5x` bare outdoor hills (`docs/plans/logs/0160.md`).

## Risks & open questions

- **`ClearedSource` under `--castle`:** `ClearedSource` carves an air box before `StampedSource` stamps the castle; implement `ClearedSource::coarse_chunk` alongside `StampedSource::coarse_chunk` so terrain inside the castle courtyard is cleared at clip levels `1..3` too!

## What this plan does NOT do

- Does not add fourth/fifth clip levels beyond 1 km (`docs/backlog/world-and-streaming.md`).
- Does not add runtime staged reveal/demolish ops (that is Plan 0084).

## What this removes

- Removes per-placement rotated `Prefab` buffer duplication in `StampedSource` and `World::stamp`, and removes the `ClipFill::Unsupported` `--far-field` disable hack for `--castle` and `--vox`.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Shared `(Arc<Prefab>, Rot)` placements in `StampedSource` and `WorldWriter::stamp` | dev | not started |
| 2: Intersecting `StampedSource::coarse_chunk` and thin-roof silhouette preservation | dev | not started |
| 3: Enable `--far-field` under `--castle` / `--vox` and restore `castle-sun` to `svet-tester` | dev | not started |
| 4: Owner window on `castle-skyline` and `castle-sun` far field | human | not started |

### Notes

### Close triggers

- **Public API changed:** `ClearedSource` / `StampedSource` implement `coarse_chunk` over intersecting boxes
- **Budget readings:** `docs/nfr.md` §3 RAM and §7 `--castle --far-field on` start/fill timings on RTX 3080
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 4

## Followups
