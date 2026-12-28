# ADR-0142: Five-level 3D far clipmap and a 4-20 km toroidal 2.5D heightfield skirt

> **Status:** accepted
> **Date:** 2026-12-26
> **Related plan(s):** [Plan 0201](../plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md), [Plan 0202](../plans/done/0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md), [Plan 0203](../plans/done/0203-nepal-himalayas-public-domain-dem-world.md); amends [ADR-0028](0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md) and extends [ADR-0095](0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md)

## Context

[ADR-0028](0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md) and [ADR-0095](0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md) cap the far field at `CLIP_LEVELS = 3` (`20`, `40` and `80 cm` cells at `10 cm` voxels; `10`, `20` and `40 cm` at `5 cm`) over uniform `r_clip = 22` balls (`44,473` clip chunks per level). That reaches `1.024 km` (`10,240` voxels) at `10 cm` and `512 m` at `5 cm`, reserving `654.5 MB` of `docs/nfr.md` §3's `0.72 GB` far-field VRAM budget (`69.0 M` `MeshPool` quads = `552.0 MB`, plus `3` layers of `1504^2` `level_columns` and `level_store`).

Two real-scale horizons outgrow that `1.024 km` / `512 m` cutoff:
1. **Mid-to-far 3D porous geometry (`0.5..4.1 km` at `10 cm`, `0.25..2.05 km` at `5 cm`):** [Plan 0166](../plans/done/0166-mountains-with-kilometre-relief.md)'s `1.5 km` alpine mountains, [Plan 0177](../plans/done/0177-notre-dame-5-cm-site-and-gothic-masonry.md)'s `5 cm` Notre-Dame West Tower panorama across the Seine basin, and stamped/planted landmarks still exhibit true 3D cliff faces, arches, bridges and porous tree crowns out to `2–4 km`. However, naively raising `CLIP_LEVELS` from `3` to `5` at uniform `r_clip = 22` without evicting covered draws inflates reserved far VRAM to `~1.09 GB`, breaching `0.72 GB` by `+365 MB`.
2. **Macro mountain and basin horizons (`4..20 km`):** Real-world `1:1` Himalayan valleys ([Plan 0203](../plans/done/0203-nepal-himalayas-public-domain-dem-world.md), `3.8–8.5 km` ASL across `12–20 km` sightlines) and wide alpine/coastal vistas require uninterrupted `20 km` summit walls, cloud shadows ([Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md)) and `0..32 km` Hillaire aerial perspective ([ADR-0026](0026-atmosphere-from-hillaire-luts-built-on-the-gpu-at-runtime.md)). Beyond `4.1 km` (`1 px >= 4.1 m` at 1080p), caves, overhangs and porous branches subtend `< 1 px`, so 3D `64^3` voxel bricks buy no visible parallax while multiplying memory and worker generation cost.

## Decision

We extend outdoor view distance from `1 km` to `20 km` with a **two-tier multi-kilometre far horizon**, amending [ADR-0028](0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md) while holding `docs/nfr.md` §3's `0.72 GB` far VRAM cap and `16.6 ms` discrete GPU frame budget ([ADR-0136](0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)) with `+0` settings knobs:

1. **Tier 1 (`0.5..4.1 km` at `10 cm`, `0.25..2.05 km` at `5 cm`) — 5-level 3D porous voxel clipmap inside `0.72 GB`:** We widen `CLIP_LEVELS` and `MIP_LEVELS` from `3` to `5` (`1.6 m` L4 and `3.2 m` L5 cells at `10 cm`; `80 cm` and `1.6 m` at `5 cm`; `Profile::Portable` stays at `2` levels), widen `hit_info` and `far_record` level fields to `3` bits, and support sub-brick `4^3` (L4) and `2^3` (L5) `ClipChunk::patch` edit overlays. Inner rings (`L1..L4`) shrink from `r_clip = 22` to pixel-footprint `r_clip = 17` (`~1.03` internal px/cell at 1080p FSR 2 scale `2`, `-53.7 %` ball chunks per inner ring) while coarsest `L5` keeps `r_clip = 22` (`far_limit = 40,960` voxels = `4.096 km` at `10 cm`, `2.048 km` at `5 cm`), and `MeshPool` releases quad allocations for chunks strictly outside `far_limit` or wholly covered inside `raster.switch_t[k - 1]` by already-mirrored finer-level chunks (re-uploading on demand only if a finer chunk evicts before its parent).
2. **Tier 2 (`4..20 km`, `2..20 km` at `5 cm`) — camera-centered 2.5D toroidal heightfield far skirt:** `WorldSource` gains an optional pure integer `macro_surface(xy, cell_voxels) -> Option<MacroSurface>` query (`None` by default so caves and bounded rooms allocate `0 B` and run `0` passes). For sources answering `Some`, `svet-render` maintains four nested camera-centered toroidal `320^2` `Rg32Uint` height-and-material rings (`~16`, `32`, `64` and `128 m` steps reaching `>= 20.4 km` radius in `3.13 MiB < 4 MiB` VRAM), updated incrementally along scrolled slab strips, and composites a planetary-curved WGSL skirt behind `L5` (`< 0.30 ms` on discrete baseline GPUs) shaded with macro heightfield normals, 6-tap heightfield sun self-shadowing, `E_sky` skylight, Beer-Lambert deep water where `liquid` exceeds `solid_z`, `0..32 km` `sky_aerial` transmittance/inscatter, and [Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md)'s `512^2` Beer Shadow Map once landed.

## Consequences

### Positive
- **True `20 km` horizons with near-to-far 3D continuity:** Preserves true 3D voxel overhangs, bridges, cathedral spires, porous tree crowns and full-detail edit overlays out to `4.096 km` (`2.048 km` at `5 cm`), then hands off seamlessly across a `256 m` overlap band to `20 km` curved massifs and water basins.
- **Fits existing VRAM and frame budgets (`+0` knobs):** Pixel-footprint `r_clip = 17` on `L1..L4` plus `MeshPool` covered/far-limit eviction holds 5-level far VRAM at `~643–679 MB <= 0.72 GB`, while Tier 2 adds `< 4 MiB` VRAM and `< 0.30 ms` GPU time (`0 B` / `0.00 ms` indoors).
- **Unified atmosphere, water and cloud shadows:** Distant `4..20 km` ridges and lakes reuse the existing `32^3` `0..32 km` `sky_aerial` LUT, `ADR-0029` Beer-Lambert optical absorption, and `Plan 0187`'s `cloud_bsm` without a separate distant-sky lighting model.

### Negative
- **No 3D overhangs or edit overlays beyond `4.1 km` (`2.05 km` at `5 cm`):** Tier 2 represents single-valued solid + liquid elevation columns; arches, caves and runtime voxel edits past `far_limit` appear only once the camera flies within `4.1 km`.
- **Re-upload on rare finer-chunk holes:** Releasing `MeshPool` draws beneath fully mirrored finer rings means an abrupt multi-kilometre teleport re-streams coarsest stand-in quads first (`ADR-0116` order), already covered by `FarState`'s coarsest-first queue.
- **Wider `hit_info` flag packing:** Widening `HIT_LEVEL_SHIFT` from `2` to `3` bits shifts world-only `HIT_REFRACTED` and `HIT_UNDER_LIQUID` to bits `10..11` of `hit_info.w` (`bits 12..15` remain free; entity 12-bit instance packing is untouched).

## Alternatives considered

### Alternative A: Extend 3D porous voxel clipmap rings to `CLIP_LEVELS = 7..8` (`12.8..25.6 m` cells to `20 km`)
Adding three more `64^3` 3D clip rings out to `16–32 km` keeps one representation everywhere, but adds `~96–140 MB` of extra `level_columns` and `level_store` layers, consumes thousands of `chunk_records` and `MeshPool` draw calls, and burns CPU worker threads evaluating 3D `coarse_chunk` bricks across `400 km^2` where overhangs and canopy gaps subtend `< 0.2–0.5 px`. Rejected because 2.5D toroidal rings cover `4..20 km` in `< 4 MiB` and `< 0.30 ms`.

### Alternative B: View-frustum variable-LOD octree or quadtree streaming
Replacing toroidal fixed-radius clip rings with a camera-frustum-adaptive octree/quadtree concentrates subdivisions inside the view cone, but breaks toroidal O(1) modulo table addressing (`far_field.wgsl`), causes heavy chunk/mesh churn on rapid `180 deg` camera turns, and sacrifices steady-state zero-allocation `MeshPool` and `level_columns` bounds ([ADR-0013](0013-mirror-reserves-its-vram-budget-up-front.md)). Rejected in favour of deterministic camera-centered toroidal rings in both Tier 1 and Tier 2.

### Alternative C: Hand off to a 2.5D heightfield immediately at `1.024 km` (`CLIP_LEVELS = 3`)
Keeping `CLIP_LEVELS = 3` and starting the 2.5D skirt at `1.024 km` (`512 m` at `5 cm`) avoids widening `CLIP_LEVELS`, but flattens `512 m..2 km` Parisian river bridges, Haussmannian courtyards and spire silhouettes in `apps/notre-dame` as well as `1–4 km` 3D alpine cliff overhangs, karst arches and porous conifer ridges where cells still subtend `1–3 px`. Rejected because 5 clip levels with `r_clip = 17` inner sizing fit inside the existing `0.72 GB` budget.

## Outcome

Accepted 2026-12-28 across Plans 0201–0203 (`5a482584f` / `1b27df8c9`): Tier 1 (`CLIP_LEVELS = 5`, `r_clip = 17` on `L1..L4`, `22` on `L5`, covered + past-`far_limit` `MeshPool` eviction) holds reserved far VRAM at `647.0–647.2 MB <= 0.72 GB` (`-7.7 MB` vs 3-level `main`, `refused = [0, 0, 0]`); Tier 2 (`4 x 320^2 Rg32Uint` toroidal `FarSkirt` in `3.125 MiB` + lazy `3.955 MiB` output, `0 B` indoors) renders `4..20 km` curved massifs and oceans in `0.046–0.047 ms` on `mountains`/`ruins` (`0.42–0.74 ms` on `nepal`'s `5.2 km` relief under a single global `max_z` cone, with per-sector horizon culling queued as a follow-up) inside `7.54–16.52 ms <= 16.6 ms` Floor across `outdoor`, `ruins`, `notre-dame`, `mountains`, `beach` and `nepal`.
