# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0147.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md) | Liquid surfaces: analytic waves, traced reflection and refraction, absorption under the surface | approved | ADR-0029 (proposed). Redraft at its turn: water 1 (the ruins lake), then water 2. |
| [0036](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) | Weather: rain, snow, wind, wet surfaces and snow cover, lightning | approved | ADR-0031 (proposed). Redraft at its turn, split, after the night sky. |
| [0037](0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) | The night sky: stars, the moon's phases, sky bodies, an aurora that lights the ground, a night tint | approved | ADR-0032 (proposed). Redraft at its turn: stars first, aurora after clouds. |
| [0073](0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) | A settings file for the fly-through and the tester (the menu withdrawn) | approved | ADR-0058. Amendment owed: a rewrite to its three phases, after the settings split. |
| [0082](0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md) | Squash and stretch: a scale per axis per part in the pose and the clips, a slime in the library with a bounce | approved | ADR-0064 (proposed). Amendment owed: coarse parts, paths, no lighting flags. |
| [0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) | Staged structures: stages from a `.vox`'s layers, a stamp with a write policy and a region, a reveal, a demolish | approved | ADR-0067. Amendment owed: the one into-air stamp. After 0085a. |
| [0085](0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) | Entity variants (hide, swap, remap) from the `.rig`, a clip that holds, a posed entity stamped into the world | approved | ADR-0068, 0069 (proposed). Redraft at its turn: 0085a variants, 0085b the bake. |
| [0090](0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md) | The pop counter: fixed scenes on lavapipe count the pixels that break each light rule, by source; a baseline that only falls | approved | ADR-0076. Redraft at its turn: soak tier, bit-stable counts or retire. |
| [0110](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) | The math hot paths, measured then cut: shader math and f16 by adapter | approved 11-27 | ADR-0088. Amendment owed: ABBA ratio on the RTX, the RENOIR one batch at the close. |
| [0116](0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md) | Planted content: a scatter of any prefab, grown trees with roots and logs, far copies | in-progress | Phase 6b retired on window 0142b (ADR-0091 Alternative F not tried); closes after its branch merges. |
| [0127](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) | Tall grass and flowers as voxels: 10 cm blades against 5 cm cosmetic voxels near the camera, wind, variety | approved 12-03 | Amendment owed: cut at its spike, arm A before arm B. |
| [0143](0143-the-smoothed-sky-normal-computed-once.md) | The smoothed sky normal, computed once | approved 12-15 | M10. Amendment owed (12-17 audit): lazy hit `surface_normal`, `popcnt` stencil, drop `Walk` from `temporal`. No knob. |
| [0144](0144-far-raster-facing-draws-and-indexed-quads.md) | Far raster: facing draws and indexed quads | in-progress | M10, ADR-0095. Phase 1 done; amendment owed (12-17 audit): sign-major faces, Early-Z front-to-back ring. No knob. |
| [0145](0145-stable-light-while-the-world-loads.md) | Stable light while the world loads | in-progress | M10, ADR-0118, 0119. Phases 1, 2 done; 2b, 3 to 5 amended 12-16 on its branch. No knob. |
| [0146](0146-a-video-showcase-offline-path-takes.md) | A video showcase: offline path takes | approved 12-16 | M7, ADR-0120. Starts after 0145 merges; script `docs/showcase-script.md`, ten segments; owner answered 12-16. Knob: +1 flag. |
<!-- roster:end -->

## Sequence

The current order, as of 2026-12-17: the proposed Sequence of
[the open plans review](../reviews/2026-12-15-open-plans.md) as the owner answered it, with the
perf line of [the performance review](../reviews/2026-12-15-performance.md) and Units A to G of
[the deep code audit](../reviews/2026-12-17-deep-audit.md). A new sequence
replaces this one; the earlier ones are in `git log -p` on this file. A track holds one ready
plan and one being drafted: a plan further out is a roster row marked "redrafted at its turn"
with its text kept as notes, and an owed amendment is written one plan ahead of its track's
turn. The look track takes the GPU lock and the owner's windows, so it runs one plan at a time.

0. **Process and safety first (no GPU lock):** Unit A, the gate and test-build speed chore
   (`heavy-cpu` on `default`, lazy default-off passes, Lavapipe `PipelineCache`, `tests/support`
   `.rlib`, gate-script fixes), beside Unit B, the headless/Wasm/audio/sim safety and bug-fix
   chore; then the harness pass, the runner library and the dev chore.
1. **Now:** 0116 closes once a dev lane merges branch `plan-0116` (its Phase 3b).
2. **Look track (serial, one window each):** 0145 (the light while loading) → 0146 (the video
   showcase) → the castle's root light fixes → water 1 (0034 redrafted, the ruins lake) → 0127's
   spike → clouds 1 → the stars half of 0037 → water 2, clouds 2, the aurora and the night light,
   the weather.
3. **World lane:** Unit F, world-gen and audio SIMD throughput (`Ruins` `canyon.band` and halo
   caches, `StampedSource` delegation, `--woods sizes` parallel clusters, `ChunkMips` stack
   arrays, 8-frame HRTF convolution) → one forest (0116's Phase 8 and the backlog's entry, one
   new plan) → the stamped castle's far field → the mountains (0123's Part B, a new plan).
4. **Tools and runtime lane:** the flag-removal chore → Unit G (`WorldRuntime` 4-way edit
   invalidation and far/settle glue into `svet-runtime`, `svet-inspect` decoupled from
   `flythrough`, WGSL `override`s replacing `.replace()` surgery, after Unit E) → the settings
   split → 0073 → the editor's next round. 0090 is redrafted once the soak is green.
5. **Entities:** 0082 → 0085a (variants) → 0084 → 0085b (the bake and stamp).
6. **Perf (lossless, zero image change):** Unit C amendments on 0143 and 0144, then 0143 and
   0144 → Unit D (lossless GPU shader and post cuts + shader `NaN` guards: `temporal` sky
   early-out and lazy `key_store`, `composite` `open_cam` and `rgba16float`, `mirror`
   multiply-high shard index, `fsr2` `spd_tail` removal and `lanczos2` hoist, `atrous` and
   `bloom_threshold` `var<workgroup>` tiling) → Unit E (mirror sync, light ranges and frame CPU
   stutter: `Residency` CoW outside `write_lock`, `PoolAlloc` page bitsets, `sync_far` 1-bit
   clip masks and `far_pending()`, `lights.rs` binned 1D eviction, single `ComputePass`/`poll`)
   → 0110, amended.

The new plans named here without a number (Units D, E, F, G, the root light fixes, the clouds,
one forest, the castle's far field, the mountains, the settings split) take theirs at the draft;
until then the backlog holds each, and the clouds' notes are closed Plan 0035's cloud phases.
Chores go between phases on whichever lane is idle.

## Conventions

- One plan per milestone slice, numbered when drafted, never reserved ahead.
- A row carries at most two sentences of live constraint. What landed and why belongs in the
  plan file.
- A closed plan leaves this file; `done/` records it.
- One sequence, replaced when the order changes. The next free number is a number.
- The file stays under 2,000 words (owner, 2026-12-04).
