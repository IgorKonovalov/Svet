# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0218.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0110](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) | Post-M10 shader math hot paths and f16 | approved 12-25 | M7/M10, ADR-0088 (proposed). Post-M10 Look: `override TABLE_FADING`, `f32` algebra & capability `SHADER_F16` (`>= 5%` RTX). +0 knobs. |
| [0174](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) | Sub-voxel foliage fringes, hanging vines and crown wind | approved 12-19 | M10, ADR-0129 (proposed). After 0127: 3D leaf tufts, hanging vines, crown wind & `Rich` dapple. +1 flag. |
| [0214](0214-showcase-cavern-translucent-emission-and-cave-water.md) | Showcase cavern, translucent emission and cave water | draft 12-30 | M10. Beer-Lambert `TRANSLUCENT` self-emission, `sky_vis`-gated cave water & integer pale-limestone Showcase Cavern 2.0. +0 knobs. |
| [0215](0215-diegetic-spatial-audio-foley-and-cc0-thunder.md) | Diegetic spatial audio, foley and CC0 thunder | draft 12-30 | M6/M10, ADR-0151 (proposed). Hydrophone filter, consumer thunder PCM + CC0 clips, portal ambience, footsteps & contact foley. +0 knobs. |
| [0216](0216-read-only-chunk-handle-and-streaming-clip-retention.md) | Read-only chunk handle and streaming clip retention | draft 12-30 | M2/M10, ADR-0152 (proposed). `ChunkHandle` read-only `ChunkStore::get`, monotonic `ChangeFeed` batching & post-upload `ClipChunk` drop. +0 knobs. |
| [0217](0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md) | Orographic cloud seas, skirt shadows and cirrus | draft 12-30 | M10, ADR-0030/ADR-0142. `skirt_rings` valley cloud seas & ridge uplift, `cloud_bsm` + `>4 km` skirt shadows, `sky_aerial` haze & cirrus. +0 knobs. |
<!-- roster:end -->

## Sequence

Current post-`v0.104.0` order as of 2026-12-30 (closed plans live in [`done/`](done/)). Active approved and drafted work runs across three disjoint tracks; plans sharing WGSL shaders, `RenderSettings` or the GPU perf lock serialize on the GPU track while CPU streaming and audio tracks run concurrently:

1. **Look, Atmosphere & Sub-Voxel (GPU track — serialize on shaders, `RenderSettings` & GPU lock):**
   - Approved [`0174`](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) (3D canopy leaf fringes, hanging vines, crown wind & `Rich` dapple over [`0127`](done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)'s `2.5 cm` toroidal pool, [ADR-0129](../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)).
   - Drafted M10 visual slices: [`0214`](0214-showcase-cavern-translucent-emission-and-cave-water.md) (Beer-Lambert `TRANSLUCENT` self-emission, `sky_vis`-gated cave water & pale-limestone Showcase Cavern 2.0) and [`0217`](0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md) (Clouds 2: `skirt_rings` orographic valley cloud seas, `cloud_bsm` + `> 4 km` skirt shadows, `sky_aerial` cloud haze & wind-sheared cirrus).
   - Tail shader pass once M10 Look settles: approved [`0110`](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) (`override TABLE_FADING`, `f32` hot-path algebra & capability `SHADER_F16` evaluation, [ADR-0088](../adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md), `+0` knobs).
2. **Headless CPU World & Streaming (parallel with GPU track):**
   - Drafted [`0216`](0216-read-only-chunk-handle-and-streaming-clip-retention.md) (read-only `ChunkHandle` on `ChunkStore::get`, monotonic `ChangeFeed` pull batching & post-upload CPU `ClipChunk` drop, [ADR-0152](../adrs/0152-read-only-chunk-handles-batched-change-feed-and-ephemeral-clip-cells.md)).
3. **Spatial Audio & Foley (parallel with GPU track):**
   - Drafted [`0215`](0215-diegetic-spatial-audio-foley-and-cc0-thunder.md) (submerged hydrophone filter, portal/surf/bioacoustic emitters, material footsteps, `ContactEvent`/`EditResult` foley & CC0 sample-based thunder, [ADR-0151](../adrs/0151-diegetic-spatial-audio-submerged-hydrophone-filter-and-consumer-thunder-samples.md)).

## Conventions

- One plan per milestone slice, numbered when drafted, never reserved ahead.
- A row carries at most two sentences of live constraint. What landed and why belongs in the
  plan file.
- A closed plan leaves this file; `done/` records it.
- One sequence, replaced when the order changes. The next free number is a number.
- The file stays under 2,000 words (owner, 2026-12-04).
