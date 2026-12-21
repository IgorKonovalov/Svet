# ADR-0122: Direct sun shadows are a unified 3D hierarchical walk with sun-invariant prefiltered normals

> **Status:** accepted, 2026-12-20
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0156](../plans/done/0156-unified-3d-sun-walk-and-static-normals.md), [Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md)

## Context

Under ADR-0079, ADR-0084 and ADR-0112, direct sun visibility is split across a 2D heightfield horizon walk inside `r_full` (`KeyFar::Column` over `column_map`) and a 4-layer `Rgba32Uint` sun-term tile cache (`near_store` + `level_store`, ~178 MiB VRAM and ~3,915 lines across `far_sun.rs`, `far_sun.wgsl`, `sun_term.wgsl` and `gpu_world/columns.rs`) that bundles both prefiltered surface normals (to prevent sub-pixel normal aliasing) and 2D sun-horizon shadow fractions.

The 2026-12-19 near-far lighting architecture review ([`2026-12-19-near-far-lighting-architecture.md`](../reviews/2026-12-19-near-far-lighting-architecture.md)) proved this 2D split fails structurally on non-heightfield 3D worlds:
1. **No overhangs, arches, tree canopies or roofed windows:** Any hit beneath a higher voxel in its 2D column (`p.z < top`, such as a giant trunk under its own crown, a natural rock arch, a canyon overhang, or a stained-glass church nave under a roof) reads `0.0` sun visibility forever, blocking both natural forest light and Plan 0155's indoor window sun patches and haze shafts.
2. **Stateful cache invalidation lag and seams:** Coupling sun shadows into the prefiltered normal cache forces sun-direction tile invalidations, `FAR_WALK` pipeline variants (even at night when the sun is down), load-time shadow lag, lake shadow strips, and near-to-far parity mismatches across `switch_t[0]`.
3. **3D clip occupancy is already resident on the GPU:** After Plan 0151 Phase 3, `GpuWorld` already mirrors compact 1-bit `64 B` opaque clip masks (`13–24 MiB` total across `level 1..3` out to 1 km) in the brick pool alongside level-0 bricks.

## Decision

We decouple prefiltered far-surface normals from direct sun shadows, and evaluate direct sun visibility with one stateless 3D hierarchical ray walk across near bricks and clip levels `1..3`:

- **Unified 1-ray center-of-disc 3D sun walk (`level 0 -> 1 -> 2 -> 3`):** In `light.wgsl`, every sun-facing pixel traces one deterministic center-of-disc ray (`FSR 2` 8-phase jitter anti-aliased) through level-0 bricks inside the near window (escalating to `8^3` coarse brick-occupancy steps after a short contact distance) and continuing seamlessly through `level 1..3`'s 1-bit clip masks out to the 1 km horizon, honouring `walk.saw_translucent` (`ADR-0121`) and `STYLE_ABSORB` porous foliage without 2D heightfield clamping.
- **Portable-only half-resolution visibility fallback:** If the Plan 0156 Phase 1 RADV RENOIR reading exceeds `33.3 ms` at full resolution on `Portable` (`720p`), `Portable` traces sun visibility at half internal resolution and upsamples visibility with a depth-and-normal bilateral filter while keeping albedo, normals, sky and emissives at full render resolution.
- **Static sun-invariant prefiltered normals:** Footprint-filtered far normals become purely geometric (invariant to sun movement, computed once on chunk/clip arrival or analytically from 3D occupancy masks), retiring `near_store`, `SunTerms` sun-angle invalidation, `FAR_WALK`, `KeyFar::Column`, `KeyFar::Baked`, `KeyFarMix`, `KeyCover`, and `FarSunStep`.

## Consequences

### Positive
- Exact 3D direct sun shadows under tree crowns, arches, canyon overhangs, bridges and stained-glass church roofs, with seamless near-to-far parity across `switch_t[0]` and zero stateful sun-cache invalidation lag.
- Reclaims an estimated `80–136 MiB` of `SunTerms` VRAM, deletes `~1,800–2,500` lines of Rust and WGSL cache/horizon machinery, and retires 5 `Lighting` fields plus the `FAR_WALK` hit-pipeline arm.
- Unblocks Plan 0155 Phases 2–3 (stained-glass floor projections and shadowed indoor light shafts) natively with zero heightfield workarounds.

### Negative
- Replaces an `O(1)` cached `level_store` texel read on far sunlit pixels with a bounded hierarchical 3D DDA walk (`<= 4.0 ms` RTX Floor Lighting budget; `Portable` protected by early coarse-brick escalation and the half-res bilateral visibility fallback).
- Deterministic center-of-disc 1-ray shadows produce crisp voxel/cell shadow boundaries (anti-aliased by FSR 2); soft distance penumbrae are deferred to a future `High`/`Rich` screen-space pass only if live windows request them.

## Alternatives considered

### Alternative A: Patch `sun_term` and enable `KeyCover::Ray` inside `switch_t[0]`
Keep the 2D `column_map` and `SunTerms` cache while casting short 3D cover rays under `column_map` tops inside `r_full`. Rejected because it preserves all `~178 MiB` and `~3,915 LOC` of 2D shadow-cache machinery, leaves far fluted cliffs and arches 2D-clamped, and re-introduces a visible brightness flip across `switch_t[0]` where near trunks get 3D cover rays and level-1 trunks read 2D columns.

### Alternative B: 4-cascade 3D voxel opacity clipmap replacing both `sun_term` and `LightStore`
Build a global `128^3–256^3 x 4` 3D opacity/visibility texture cascade for cone-traced soft sun shadows, sky occlusion and volumetric shafts. Rejected because it adds `64–256 MiB` of 3D textures and sync uploads, requires multi-plan rewrites, and risks 1–2 voxel thin-wall light leaks in dark underground caves (`voxel-roguelite`'s primary requirement) compared to `LightStore`'s face-directional baked records (`ADR-0046`, `ADR-0070`).

## Outcome

- **2026-12-20 (Plan 0156 close):** Accepted. Phase 1 picked `32`-voxel coarse-brick escalation (`SUN_3D_ESCALATE_T = 32.0`) and triggered the `Portable`-only half-resolution bilateral sun-visibility fallback (`sun_half.wgsl`, `LIGHTING2_SUN_HALF_RES`, `+0` knobs) after RADV RENOIR `Portable` missed `<= 33.3 ms` at full res (`34.45 / 35.07 ms`), bringing settled `Portable` wall p50 to `26.32 ms` forest / `23.61 ms` ruins. Static far normals pack into `Rg32Uint` `level_store` (`STORE_AXIS_M = 15.0`) with `0` dispatches across sun turns, retiring `near_store`, `FAR_WALK`, `bake::bake_key_of`, `Penumbra`, `KeyFar`, `KeyFarMix`, `KeyCover`, `Lighting::key_step` and `4` CLI flags (`-97.81 MiB` `GpuWorld` VRAM Floor/High, `-80.96 MiB` Portable). Supersedes ADR-0079, ADR-0084 and ADR-0112.
