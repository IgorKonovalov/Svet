# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0141.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md) | Liquid surfaces: analytic waves, traced reflection and refraction, absorption under the surface | approved | M10, ADR-0029 (proposed). Re-read 2026-11-17 (the reflected hit reads 0086's baked sky). After Plan 0033. |
| [0035](0035-aerial-perspective-and-volumetric-clouds-with-cloud-shadows.md) | Aerial perspective over the near and far field, and volumetric clouds that shadow the ground | in-progress | M10, ADR-0030 (proposed). Brief 5 set passed by the owner 12-05: 5f, part review, merge, 5g on main. Clouds after 0127. |
| [0036](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) | Weather: rain, snow, wind, wet surfaces and snow cover, lightning | approved | M10, ADR-0031 (proposed). Re-read 2026-11-17, questions answered. After Plan 0037. |
| [0037](0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) | The night sky: stars, the moon's phases, sky bodies, an aurora that lights the ground, a night tint | approved | M10, ADR-0032 (proposed). Re-read 2026-11-17: the night's light through `E_sky` (Phase 7 rewritten). After Plan 0035, before 0036. |
| [0073](0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) | A settings file for the fly-through and the tester (the menu withdrawn) | approved | ADR-0058. Apps only. Amended 2026-12-11: Phases 1, 2 and 4 stay; the editor of 0138 draws the fields. |
| [0082](0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md) | Squash and stretch: a scale per axis per part in the pose and the clips, a slime in the library with a bounce | approved | M6, ADR-0064 (proposed). Approved 2026-11-16. After 0063, the clip chore, 0078 and 0079 P1-3. |
| [0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) | Staged structures: stages from a `.vox`'s layers, a stamp with a write policy and a region, a reveal over ticks, a demolish | approved | M7, ADR-0067. Approved 2026-11-16. After Plan 0083 closes. |
| [0085](0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) | Entity variants (hide, swap, remap) from the `.rig`, a clip that holds, a posed entity stamped into the world | approved | M6, ADR-0068, ADR-0069 (proposed). Approved 2026-11-16. After 0063, the chore, 0078 and 0082. |
| [0090](0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md) | The pop counter: fixed scenes on lavapipe count the pixels that break each light rule, by source; a baseline that only falls | approved | Cross-cutting, ADR-0076 (proposed). Does not hold 0081. |
| [0103](0103-a-pipeline-cache-for-the-renderer-bytes-the-consumer-keeps.md) | A pipeline cache for the renderer: the driver's cache through wgpu in an engine envelope, bytes the consumer keeps | draft, parked 12-02 | ADR-0087 (proposed). Parked: the driver's cache already warms a second start (logs/0103.md). |
| [0110](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) | The math hot paths, measured then cut: shader math and f16 by adapter | approved 11-27 | ADR-0088. After M10 (0033-0037) and 0091 (owner). P2 the owner's clock sweep; keep at >= 5 % on RENOIR. |
| [0116](0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md) | Planted content: a spaced scatter of any prefab, grown trees with roots and fallen logs, far copies | approved 12-01 | M10, ADR-0091. P1-6 on main; 3b roots' cost (Q1); 6 far, 6b, 7, 8 wait on 0033. |
| [0123](0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md) | Terrain primitives: gradient noise and a curve, erosion in `apps/`, the canyon, then mountains | approved 12-02 | M10, ADR-0102, 0110. Part A on main 12-05; Part B after 0033's render half and 0035 5a. |
| [0127](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) | Tall grass and flowers as voxels: 10 cm blades against 5 cm cosmetic voxels near the camera, wind, variety | approved 12-03 | M10. Look track; 0115 closed 12-08. Both arms (Q2 a). |
| [0131](0131-the-landing-fade-in-the-light-pass-a-landing-is-one-write-and-the-fades-stage-goes.md) | The landing fade in the light pass: a landing is one write, and the `fades` stage goes | approved 12-03 | ADR-0108 (proposed). P2 after 0133 P6. |
| [0133](0133-the-removals-the-light-history-the-field-look-the-unread-gpu-work-and-the-bake-slice-as-three-numbers.md) | The removals: the light history, the field look, unread GPU work, the bake slice, exposure limits | approved 12-04 | ADR-0109 (proposed). After 0033 merges (owner); P7 after the exposure chore. |
| [0136](0136-full-resolution-lighting-and-the-filter-cut.md) | Full-resolution lighting and the filter cut | in-progress 12-09 | ADR-0113 (proposed). On main's 0033 (takes its bars 2 and 6, answer 21). P3 done on answer 3 (the far at most today's; bar 6 to 0137); P4's window is next. |
| [0137](0137-prefiltered-surface-cells-porous-far-copies-what-leaves.md) | Prefiltered surface cells in the near band, porous far copies for crowns, and what each store lets go | approved 12-11 | M10, ADR-0114 (proposed). P1 and P4 beside 0136 and 0133; the render phases after 0136 merges and 0133 P6. |
| [0138](0138-one-editor-window-around-the-fly-through.md) | One editor window around the fly-through | approved 12-11 | M7, ADR-0115 (proposed). Its lane starts from branch `plan-0118` with main merged. Beside 0137. |
| [0139](0139-far-field-fills-fast-with-a-stable-stand-in.md) | Far field fills fast with a stable stand-in | approved 12-12 | M10, ADR-0116 (proposed). Owner's finding, window 0136. Beside the look track; its window after 0136's. |
| [0140](0140-entities-cast-sun-shadows-under-the-default-key.md) | Entities cast sun shadows under the default key | approved 12-12 | M6, ADR-0117 (proposed). Owner's finding, window 0133. After 0133 closes; removes `KeyFar::Ray`. |
<!-- roster:end -->

## Sequence

The current order, as of 2026-12-07. A new sequence replaces this one; the earlier ones and the
reasons an order changed are in `git log -p` on this file (the last full set is at `56022a4a`).
The look track takes the GPU lock and the owner's windows, so it runs one plan at a time; the
others are mostly headless and run beside it.

1. **Now:** 0133 runs once 0033 merges (owner, 2026-12-07). 0033 closed 2026-12-11 (ADR-0028,
   0095 and 0112 accepted). 0132 closed 2026-12-05 (ADR-0106 accepted).
2. **Next:** 0131 (its Phase 2 after 0133's Phase 6, so after 0033). 0129 closed 2026-12-05 (ADR-0107
   accepted). 0135 closed 2026-12-06
   (a partial win; ADR-0111 accepted).
3. **Look track (serial, M10):** 0137 (approved 12-11; the owner's first pick after 0033; its window after
   0136's) → 0034 →
   0127 → 0035's cloud phases → 0037 → 0036 → 0110 (0115 closed 2026-12-08).
4. **World lane beside it:** 0139 (approved 12-12, the far field's fill) → 0123 (Part B, 0033's render half now closed; 0114
   closed 2026-12-08). 0116's Phases 6, 6b, 7 and 8 can start, 0033's render half closed. 0120 closed
   2026-12-09.
5. **Tools lane, apps only:** 0138 (replaces 0118, abandoned 2026-12-11), with 0073's file half beside it → 0090.
6. **Entities:** 0140 (approved 12-12; after 0133 closes, one window) beside 0082 → 0085; 0084 after 0085, or beside it when only one other lane is open.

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
