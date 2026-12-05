# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0136.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0033](0033-far-field-clipmap-to-a-kilometre.md) | The far field: a clipmap of three coarse chunk levels to about 1 km | approved | M10, ADR-0028, ADR-0095 (proposed). World half on main 12-01; brief 0 (march vs raster) when 0132 merges, beside 0129; later briefs after 0129 (owner 12-04). |
| [0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md) | Liquid surfaces: analytic waves, traced reflection and refraction, absorption under the surface | approved | M10, ADR-0029 (proposed). Re-read 2026-11-17 (the reflected hit reads 0086's baked sky). After Plan 0033. |
| [0035](0035-aerial-perspective-and-volumetric-clouds-with-cloud-shadows.md) | Aerial perspective over the near and far field, and volumetric clouds that shadow the ground | in-progress | M10, ADR-0030 (proposed). Brief 5 set passed by the owner 12-05: 5f, part review, merge, 5g on main. Clouds after 0127. |
| [0036](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) | Weather: rain, snow, wind, wet surfaces and snow cover, lightning | approved | M10, ADR-0031 (proposed). Re-read 2026-11-17, questions answered. After Plan 0037. |
| [0037](0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) | The night sky: stars, the moon's phases, sky bodies, an aurora that lights the ground, a night tint | approved | M10, ADR-0032 (proposed). Re-read 2026-11-17: the night's light through `E_sky` (Phase 7 rewritten). After Plan 0035, before 0036. |
| [0073](0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) | A settings menu and a settings file for the fly-through and the tester | approved | ADR-0058. Apps only. After 0069, 0071 and 0080; amended 2026-11-16 (owner). |
| [0076](0076-a-key-help-overlay-for-the-fly-through-from-the-key-table.md) | A key help overlay for the fly-through: `F1` (readings move to `Enter`), written from the key tables, modes live, 80 x 45 | superseded | Apps only, no ADR. Folded into 0080 (owner, 2026-11-16). |
| [0081](0081-a-surface-detail-layer-blades-caps-and-pebbles-marched-above-styled-faces-swayed-by-wind.md) | A surface detail layer: blades, caps and pebbles marched above styled faces, lit as hits, faded by size on screen | dropped 12-03 | Owner: blades looked bad; tag `archive/plan-0081`; grass as voxels is 0127. |
| [0082](0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md) | Squash and stretch: a scale per axis per part in the pose and the clips, a slime in the library with a bounce | approved | M6, ADR-0064 (proposed). Approved 2026-11-16. After 0063, the clip chore, 0078 and 0079 P1-3. |
| [0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) | Staged structures: stages from a `.vox`'s layers, a stamp with a write policy and a region, a reveal over ticks, a demolish | approved | M7, ADR-0067. Approved 2026-11-16. After Plan 0083 closes. |
| [0085](0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) | Entity variants (hide, swap, remap) from the `.rig`, a clip that holds, a posed entity stamped into the world | approved | M6, ADR-0068, ADR-0069 (proposed). Approved 2026-11-16. After 0063, the chore, 0078 and 0082. |
| [0090](0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md) | The pop counter: fixed scenes on lavapipe count the pixels that break each light rule, by source; a baseline that only falls | approved | Cross-cutting, ADR-0076 (proposed). After 0092; does not hold 0081. |
| [0092](0092-wgsl-hot-reload-in-the-fly-through-an-mtime-poll-pipelines-rebuilt-and-the-old-ones-kept-on-an-error.md) | WGSL hot reload in the fly-through: an mtime poll, pipelines rebuilt from disk, the old kept on an error | approved | M7, no ADR. After 0091 in its lane, before 0090 (owner). |
| [0103](0103-a-pipeline-cache-for-the-renderer-bytes-the-consumer-keeps.md) | A pipeline cache for the renderer: the driver's cache through wgpu in an engine envelope, bytes the consumer keeps | draft, parked 12-02 | ADR-0087 (proposed). Parked: the driver's cache already warms a second start (logs/0103.md). |
| [0110](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) | The math hot paths, measured then cut: shader math and f16 by adapter | approved 11-27 | ADR-0088. After M10 (0033-0037) and 0091 (owner). P2 the owner's clock sweep; keep at >= 5 % on RENOIR. |
| [0114](0114-the-ruins-demo-world-canyons-a-lake-and-overgrown-ruins-in-apps.md) | The ruins demo world: canyons, a lake and overgrown ruins, a generic scene in `apps/` | approved 12-01 | M10, `apps/ruins`. P1-4 on main with 0121 (v0.90.0); P4's residency owed. P5 next. |
| [0115](0115-vegetation-forms-clumps-vines-and-flowers-as-voxels-with-a-rich-detail-form.md) | Vegetation forms: clumps, vines and flowers as world voxels, with a rich form of sub-voxel leaves and strands | approved 12-01 | M10, ADR-0090. P1-2 on main with 0121 (v0.90.0); vines off by default (`--vines`). P3 next. |
| [0116](0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md) | Planted content: a spaced scatter of any prefab, grown trees with roots and fallen logs, far copies | approved 12-01 | M10, ADR-0091. P1-6 on main; 3b roots' cost (Q1); 6 far, 6b, 7, 8 wait on 0033. |
| [0118](0118-the-inspector-app-beside-the-fly-through-and-the-window-trimmed-to-a-glance-row.md) | The inspector app beside the fly-through over a loopback line protocol, and the window trimmed to a glance row | approved 12-01 | M7, ADR-0093. Refreshed after 0091; owner Qs 5-7 answered 12-01. |
| [0120](0120-the-castle-rebuilt-under-the-sun-a-gothic-church-lit-from-above-and-a-crusader-fortress.md) | The castle rebuilt under the sun: a Gothic church lit through self-lit glass in a crusader fortress, on the hills | approved 12-01 | M7, no ADR. `apps/castle`. World lane after 0114 P1-2. |
| [0123](0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md) | Terrain primitives: gradient noise and a curve, erosion in `apps/`, the canyon, then mountains | approved 12-02 | M10, ADR-0102, 0110. Part A on main 12-05; Part B after 0033's render half and 0035 5a. |
| [0127](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) | Tall grass and flowers as voxels: 10 cm blades against 5 cm cosmetic voxels near the camera, wind, variety | approved 12-03 | M10. Look track after 0115 P3-5; both arms (Q2 a). |
| [0129](0129-an-engine-runtime-layer-out-of-the-testbed-the-streaming-radius-the-queue-step-the-start-up-stages-and-the-entity-pool.md) | An engine runtime layer out of the testbed: `svet-runtime` | approved 12-03 | ADR-0107 (proposed), on ADR-0106. Once ADR-0106 is accepted. |
| [0131](0131-the-landing-fade-in-the-light-pass-a-landing-is-one-write-and-the-fades-stage-goes.md) | The landing fade in the light pass: a landing is one write, and the `fades` stage goes | approved 12-03 | ADR-0108 (proposed). Beside 0129; P2 after 0133 P6. |
| [0132](0132-the-worlds-writer-and-a-change-cursor-per-reader-sustained-fast-flight-without-a-pile-up.md) | The world's writer and a change cursor per reader: fast flight without a pile-up | approved | ADR-0106 (proposed). After 0126/0128/0130; 0129 waits on it; before 0033's render half via 0129. |
| [0133](0133-the-removals-the-light-history-the-field-look-the-unread-gpu-work-and-the-bake-slice-as-three-numbers.md) | The removals: the light history, the field look, unread GPU work, the bake slice, exposure limits | approved 12-04 | ADR-0109 (proposed). Before 0131 P2; P7 after the exposure chore. |
| [0134](0134-the-far-key-horizons-lift-on-stepped-walls.md) | The far key horizon's lift on stepped walls | approved 12-05 | Chore-sized, no ADR. Black lines on stepped canyon walls under `KeyFar::Column`; merges before 0133 P1's control set. |
| [0135](0135-generation-that-keeps-up-with-fast-flight.md) | Generation that keeps up with fast flight | approved 12-05 | ADR-0111 (proposed). After 0132 merges, beside 0129; does not move 0033. P1 a reading that picks P2's arm. |
<!-- roster:end -->

## Sequence

The current order, as of 2026-12-05. A new sequence replaces this one; the earlier ones and the
reasons an order changed are in `git log -p` on this file (the last full set is at `56022a4a`).
The look track takes the GPU lock and the owner's windows, so it runs one plan at a time; the
others are mostly headless and run beside it.

1. **Now:** 0132 (its wide move, now that 0124 has closed) and 0133.
2. **Next:** 0131 (its Phase 2 after 0133's Phase 6), beside 0129. **After 0132 closes:** 0129. 0033's brief 0 (march
   against raster) starts when 0132 merges, beside 0129. 0135 (fast flight's generation) runs
   on its own lane beside 0129 once 0132 merges; it moves no date of 0033, and its readings
   yield the perf lock to brief 0's (placed 2026-12-05).
3. **Look track (serial, M10):** 0035's brief 5 set (5f, the part review, the merge; 5g on
   main, 2026-12-05) → 0033's render half (the briefs brief 0's pick
   keeps, after 0129; the plan is rewritten once after that pick, owner 2026-12-04) → 0034 →
   0115 Phases 3 to 5 → 0127 → 0035's cloud phases → 0037 → 0036 → 0110.
4. **World lane beside it:** 0114 Phases 5 and 6 → 0123 (Phases 1 to 3 from main, Part B after
   0033's render half and 0035 brief 5a). 0116's Phases 6, 6b, 7 and 8 wait on 0033's render
   half. 0120 may start; it serialises with 0114's later phases on the fly-through's setup.
5. **Tools lane, apps only:** 0118, with 0073 beside it (0118's owner question 1) → 0092 → 0090.
6. **Entities:** 0082 → 0085; 0084 after 0085, or beside it when only one other lane is open.

Parked: 0103. Owed a draft: the removal plan of the engine review of 2026-12-04
([`../reviews/2026-12-04-overcomplication-engine.md`](../reviews/2026-12-04-overcomplication-engine.md),
questions 1, 2, 4 and 7); its slot is the owner's at the draft. Chores go between phases on
whichever lane is idle.

## Conventions

- One plan per milestone slice, numbered when drafted, never reserved ahead.
- A row carries at most two sentences of live constraint. What landed and why belongs in the
  plan file.
- A closed plan leaves this file; `done/` records it.
- One sequence, replaced when the order changes. The next free number is a number.
- The file stays under 2,000 words (owner, 2026-12-04).
