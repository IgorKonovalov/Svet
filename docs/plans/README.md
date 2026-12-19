# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0156.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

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
| [0127](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) | Tall grass and flowers as voxels: 10 cm blades against 5 cm cosmetic voxels near the camera, wind, variety | approved 12-03 | Amendment owed: cut at its spike, arm A before arm B. |
| [0146](0146-a-video-showcase-offline-path-takes.md) | A video showcase: offline path takes | approved 12-16 | M7, ADR-0120. Starts after the Look Polish wave (`v0.99.0`); script `docs/showcase-script.md`. Knob: +1 flag. |
| [0153](0153-canyon-shadows-far-sky-and-profile-parity.md) | Canyon shadows, far-cliff sky and profile parity | approved 12-19 | M9, Look Polish wave (`v0.99.0`). Spike-first `F4` parity, `sun_term` tall-wall shadows, `level_columns` far sky. +0 knobs. |
| [0154](0154-grand-canyon-strata-relief-and-haze-depth.md) | Grand Canyon strata, relief and haze depth | approved 12-19 | M9, Look Polish wave (`v0.99.0`). CPU Phases 1–2 parallel with 0153; GPU sheet/window after 0153 merges. +0 knobs. |
| [0155](0155-castle-daylight-glass-haze-shafts-and-interior-light.md) | Castle daylight glass, haze shafts and interior light | approved 12-19 | M9, ADR-0121 (proposed), Look Polish (`v0.99.0`). After 0153: daylight glass, shadowed haze shafts, `castle_sun_nave` fireflies. +0 knobs. |
<!-- roster:end -->

## Sequence

The current order, as of 2026-12-17 (owner: finish what is in progress now, then address all
findings of [the deep code audit](../reviews/2026-12-17-deep-audit.md) before starting later
plans; after the audit, resume [the open plans sequence](../reviews/2026-12-15-open-plans.md) and
[the performance review](../reviews/2026-12-15-performance.md)). A new sequence replaces this
one; the earlier ones are in `git log -p` on this file. A track holds one ready plan and one
being drafted: a plan further out is a roster row marked "redrafted at its turn" with its text
kept as notes, and an owed amendment is written one plan ahead of its track's turn. The look
track takes the GPU lock and the owner's windows, so it runs one plan at a time.

1. **Finish what is currently in progress (no mid-lane detours):**
   - the process chores already in flight (soak-green, harness, runner library, dev chore).
2. **Next, before any unstarted feature or showcase plan — the [2026-12-17 deep audit](../reviews/2026-12-17-deep-audit.md) (Units A to G) and [tests/processes review](../reviews/2026-12-17-tests-and-processes.md):**
   - **Wave 1 (no GPU lock, parallel):** [`0147`](done/0147-gate-and-test-build-speed.md) (Unit A: gate and test-build speed — **closed 2026-12-18**, along with the CPU-test-binary consolidation and `backlog.md` split chores) beside [`0148`](done/0148-headless-wasm-audio-sim-and-shell-fixes.md) (Unit B: headless, Wasm, audio, sim, shell and editor bug and safety fixes — **closed 2026-12-18**).
   - **Wave 2 (GPU perf lane + parallel CPU throughput lane):**
     - **GPU perf (serial on the GPU lock):** [`0143`](done/0143-the-smoothed-sky-normal-computed-once.md)
       (Unit C: lazy `hit` `surface_normal`, 6x `countOneBits` + C2 cross-brick `gradient27_normal`,
       `Walk`/`ENTITY_WGSL` dropped from `temporal` — **closed 2026-12-18**) →
       [`0149`](done/0149-lossless-shader-post-and-far-raster-cuts.md) (Unit D: lossless GPU shader,
       post and far-raster Early-Z/front-to-back/sign-major cuts + shader `NaN` guards — **closed
       2026-12-18**) →
       [`0151`](done/0151-mirror-sync-light-ranges-and-frame-cpu.md) (Unit E: mirror sync,
       `PoolAlloc` page bitsets, `sync_far` 1-bit clip masks and `far_pending()`, `lights.rs`
       binned 1D eviction, `Residency` CoW outside `write_lock`, single `ComputePass`/`poll` —
       **closed 2026-12-18**).
     - **CPU throughput (no GPU lock, parallel with GPU perf):**
       [`0150`](done/0150-world-generation-and-audio-simd-throughput.md) (Unit F: `Ruins`
       `canyon.band` and halo/site caches, `StampedSource` delegation, `--woods sizes` parallel
       clusters, `ChunkMips` stack arrays, 8-frame SIMD HRTF convolution — **closed 2026-12-18**).
   - **Wave 3 (architecture boundary — all 7 audit units A–G complete):**
     [`0152`](done/0152-runtime-boundary-editor-decoupling-and-shader-overrides.md) (Unit G:
     `svet-runtime` 4-way edit invalidation, stream/far/settle parts and `inspect`/`profiler`,
     `svet-editor` decoupled from `flythrough`, WGSL `override`s replacing `.replace()` surgery,
     `gpu_world/far.rs` and `frame/pipelines.rs` split — **closed 2026-12-19**).
3. **After `v0.98.0` (all seven audit units A–G closed) — Look Polish wave (`v0.99.0`), then showcase, feature and tool tracks:**
   - **Look Polish wave (`v0.99.0`, serial on GPU lock / windows, CPU terrain in parallel):**
     [`0153`](0153-canyon-shadows-far-sky-and-profile-parity.md) (approved 12-19: canyon shadows,
     `sun_term` tall-wall fix, `level_columns` far-cliff sky occlusion and `F4` five-profile parity) +
     [`0154`](0154-grand-canyon-strata-relief-and-haze-depth.md) (approved 12-19: Grand Canyon
     strata, stepped cliff/talus relief, warm rock palette and shared `HAZE_PEAK` pick; CPU Phases
     1–2 run in parallel with `0153`, GPU sheet/window after `0153` merges) →
     [`0155`](0155-castle-daylight-glass-haze-shafts-and-interior-light.md) (approved 12-19,
     ADR-0121 proposed: daylight-transmitting stained glass, shadowed aerial haze shafts, dawn vault
     blotches and `castle_sun_nave_golden` unbaked-interior sky-ray fireflies).
   - **Showcase and remaining look track (serial, one window each):** `0146` (the video showcase) →
     water 1 (`0034` redrafted, the ruins lake) → `0127`'s spike → clouds 1 → the stars half of
     `0037` → water 2, clouds 2, the aurora and the night light, the weather.
   - **World lane:** one forest (`0116`'s Phase 8 and the backlog's entry, one new plan) → the
     stamped castle's far field → the mountains (`0123`'s Part B, a new plan).
   - **Tools lane:** the flag-removal chore → the settings split → `0073` → the editor's next
     round. `0090` is redrafted once the soak is green.
   - **Entities and remaining perf:** `0082` → `0085a` (variants) → `0084` → `0085b` (the bake
     and stamp); `0110`, amended.

The new plans named here without a number (the root light fixes, the clouds,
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
