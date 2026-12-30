# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0225.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0110](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) | Post-M10 shader math hot paths and f16 | approved 12-25 | M7/M10, ADR-0088 (proposed). Post-M10 Look: `override TABLE_FADING`, `f32` algebra & capability `SHADER_F16` (`>= 5%` RTX). +0 knobs. |
| [0174](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) | Sub-voxel foliage fringes, hanging vines and crown wind | approved 12-19 | M10, ADR-0129 (proposed). After 0127: 3D leaf tufts, hanging vines, crown wind & `Rich` dapple. +1 flag. |
| [0214](0214-showcase-cavern-translucent-emission-and-cave-water.md) | Showcase cavern, translucent emission and cave water | approved 12-30 | M10. Beer-Lambert `TRANSLUCENT` self-emission, `sky_vis`-gated cave water & integer pale-limestone Showcase Cavern 2.0. +0 knobs. |
| [0215](0215-diegetic-spatial-audio-foley-and-cc0-thunder.md) | Diegetic spatial audio, foley and CC0 thunder | approved 12-30 | M6/M10, ADR-0151 (proposed). Hydrophone filter, consumer thunder PCM + CC0 clips, portal ambience, footsteps & contact foley. +0 knobs. |
| [0216](0216-read-only-chunk-handle-and-streaming-clip-retention.md) | Read-only chunk handle and streaming clip retention | approved 12-30 | M2/M10, ADR-0152 (proposed). `ChunkHandle` read-only `ChunkStore::get`, monotonic `ChangeFeed` batching & post-upload `ClipChunk` drop. +0 knobs. |
| [0217](0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md) | Orographic cloud seas, skirt shadows and cirrus | approved 12-30 | M10, ADR-0030/ADR-0142. `skirt_rings` valley cloud seas & ridge uplift, `cloud_bsm` + `>4 km` skirt shadows, `sky_aerial` haze & cirrus. +0 knobs. |
| [0218](0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md) | Subvoxel pool race, froxel rest and coalesced passes | approved 12-30 | M4/M7/M10. After 0174 & 0110: race-free subvoxel pool, frozen rest froxels, 2-timestamp `PassTimer` coalescing & slimmed WGSL passes. +0 knobs. |
| [0219](0219-zero-alloc-physics-narrowphase-and-indexed-wake.md) | Zero-alloc physics narrowphase and indexed wake | approved 12-30 | M8, ADR-0127/ADR-0144. Zero-alloc `PhysicsScratch` narrowphase/constitutive buffers, 1-box fast path & `sleep_x` incremental wake (`< 1.5 ms`). +0 knobs. |
| [0220](0220-small-residency-settle-device-lost-and-knob-cleanup.md) | Small-residency settle, device-lost and knob cleanup | approved 12-30 | M4/M7. `r_full`-clamped settle + `BakeQueue` pool sync, `wgpu` device-lost/readback recovery, `LightHooks`/`mark_colors`/CLI cuts & `backlog.md` gate. -1 row, -8..12 flags. |
| [0221](0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md) | Lavapipe gate consolidation and post-v0.104 NFR sweep | approved 12-30 | M4/M7/M10. After 0218 & 0220: shared-`Frame` `gpu_*` suites, `< 10 s` gate trims + soak clear (`gate < 1,140 s`), `heavy-cpu` refresh & quiet NFR sweep. +0 knobs. |
| [0222](0222-notre-dame-facade-relief-ashlar-and-site.md) | Notre-Dame facade relief, ashlar and site | draft 12-30 | M10, ADR-0132. Coursed Lutetian ashlar, `9.6 m` West Rose, tower Grande Galerie arcades, 1850 Sacristy, Square Jean-XXIII & Haussmann facades. +0 knobs. |
| [0223](0223-notre-dame-gothic-elevation-checkerboard-nave-and-sanctuary.md) | Notre-Dame Gothic elevation, checkerboard nave and sanctuary | draft 12-30 | M10, ADR-0132. After 0222: marble checkerboard nave (`0` chairs), 3-shaft colonnettes, tribune railings, organ tambour & side-arcade chandeliers. +0 knobs. |
| [0224](0224-notre-dame-glass-optics-day-bounce-and-uplights.md) | Notre-Dame glass optics, day bounce and uplights | draft 12-30 | M10, ADR-0131/ADR-0132. After 0223 & 0220: dielectric exterior glass, de-banded blonde vault bounce, `2050 K` pier/tribune/facade uplights & stills. +0 knobs. |
<!-- roster:end -->

## Sequence

Current post-`v0.104.0` order as of 2026-12-30 (closed plans live in [`done/`](done/)). Active approved lanes [`0174`](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) and [`0110`](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) finish first, followed immediately by the owner-approved **`v0.104.0` Lean & Speed Wave** ([`2026-12-30-v0104-deep-audit.md`](../reviews/2026-12-30-v0104-deep-audit.md) §5: P0/P1 WGSL `NaN`/`select()`, decoder/Wasm/Reverb bounds & `1,200`-line file-split chores + Plans [`0218`](0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md)–[`0221`](0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md)) ahead of M10 visual/world/audio drafts [`0214`](0214-showcase-cavern-translucent-emission-and-cave-water.md)–[`0217`](0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md). Plans sharing WGSL shaders, `RenderSettings` or the GPU perf lock serialize on the GPU track while headless CPU and audio tracks run concurrently:

1. **In-Flight Approved GPU Lanes (`0174`, `0110`):**
   - [`0174`](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) (3D canopy leaf fringes, hanging vines, crown wind & `Rich` dapple over [`0127`](done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)'s `2.5 cm` toroidal pool, [ADR-0129](../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)) and [`0110`](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) (`override TABLE_FADING`, `f32` hot-path algebra & capability `SHADER_F16`, [ADR-0088](../adrs/0088-half-precision-shader-math-from-one-source-built-per-adapter.md)).
2. **`v0.104.0` Lean & Speed Wave (`0218`–`0221` + §5.1 P0/P1 chores, ahead of `0214`–`0217`):**
   - **CPU Physics track (parallel with GPU lanes):** [`0219`](0219-zero-alloc-physics-narrowphase-and-indexed-wake.md) (`svet-physics` zero-alloc `PhysicsScratch` narrowphase/constitutive buffers, 1-box fast path & `sleep_x`-indexed incremental wake, `+0` knobs).
   - **GPU / App / Lean track (right after `0174` and `0110`):** [`0218`](0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md) (race-free `subvoxel_fill` pool, `Frame::new` `VolumetricQuality::Off` + frozen rest froxels, 2-timestamp `PassTimer` coalescing & slimmed WGSL modules) and [`0220`](0220-small-residency-settle-device-lost-and-knob-cleanup.md) (`r_full`-clamped pre-roll/settle + active-ring `BakeQueue` sync, `wgpu` device-lost/readback recovery, `LightHooks`/`mark_colors`/CLI pruning, Wasm guest decoupling & `backlog.md` word gate, `-1` setting, `-8..12` flags), followed by [`0221`](0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md) (shared-`Frame` `gpu_*` consolidation, `< 10 s` gate trims + `0`-red soak clear restoring lavapipe `gate < 1,140 s`, and quiet exclusive RTX/Ryzen NFR sweep).
3. **M10 Visual, Streaming, Notre-Dame & Audio Track (`0214`–`0217`, `0222`–`0224`, after Lean & Speed Wave):**
   - **Headless CPU World, Streaming & Pre-2019 Notre-Dame Masonry (parallel with GPU lanes):** [`0216`](0216-read-only-chunk-handle-and-streaming-clip-retention.md) (read-only `ChunkHandle` on `ChunkStore::get`, monotonic `ChangeFeed` pull batching & post-upload CPU `ClipChunk` drop, [ADR-0152](../adrs/0152-read-only-chunk-handles-batched-change-feed-and-ephemeral-clip-cells.md)), [`0222`](0222-notre-dame-facade-relief-ashlar-and-site.md) (coursed Lutetian ashlar, `9.6 m` West Rose, tower *Grande Galerie* double-lancet colonnades, St. Thomas *flèche* turn, 1850 Sacristy, Square Jean-XXIII & Haussmann facades, [`2026-12-30-notre-dame-pre-fire-audit.md`](../reviews/2026-12-30-notre-dame-pre-fire-audit.md)) -> [`0223`](0223-notre-dame-gothic-elevation-checkerboard-nave-and-sanctuary.md) (open marble checkerboard nave with `0` chairs, 3-shaft colonnettes, tribune `garde-corps`, organ loft/*tambours*, `24` side-arcade chandeliers, Lacordaire pulpit & Crossing/Choir sanctuary).
   - **GPU Look, Lighting & Atmosphere:** [`0214`](0214-showcase-cavern-translucent-emission-and-cave-water.md) (Beer-Lambert `TRANSLUCENT` self-emission, `sky_vis`-gated cave water & Showcase Cavern 2.0), [`0217`](0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md) (Clouds 2: `skirt_rings` valley cloud seas, `cloud_bsm` + `> 4 km` skirt shadows, `sky_aerial` haze & cirrus), and [`0224`](0224-notre-dame-glass-optics-day-bounce-and-uplights.md) (after `0223`: dielectric exterior stained-glass optics, de-banded blonde daytime `33 m` vault bounce, shielded `2050 K` pier/tribune/facade architectural uplights & refreshed Notre-Dame stills).
   - **Spatial Audio & Foley (parallel):** [`0215`](0215-diegetic-spatial-audio-foley-and-cc0-thunder.md) (submerged hydrophone filter, portal/surf/bioacoustic emitters, material footsteps, `ContactEvent`/`EditResult` foley & CC0 sample-based thunder, [ADR-0151](../adrs/0151-diegetic-spatial-audio-submerged-hydrophone-filter-and-consumer-thunder-samples.md)).

## Conventions

- One plan per milestone slice, numbered when drafted, never reserved ahead.
- A row carries at most two sentences of live constraint. What landed and why belongs in the
  plan file.
- A closed plan leaves this file; `done/` records it.
- One sequence, replaced when the order changes. The next free number is a number.
- The file stays under 2,000 words (owner, 2026-12-04).
