# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0175.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md) | Liquid surfaces: analytic waves, traced reflection and refraction, absorption under the surface | approved | ADR-0029 (proposed). Redraft at its turn: Water 1 (ruins lake + 4-corner tints), then Water 2 (flow). |
| [0036](0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) | Weather: rain, snow, wind, wet surfaces and snow cover, lightning | approved | ADR-0031 (proposed). Redraft at its turn, split, with humidity haze driver, after the night sky. |
| [0037](0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) | The night sky: stars, the moon's phases, sky bodies, an aurora that lights the ground, a night tint | approved | ADR-0032 (proposed). Redraft at its turn: stars first, aurora after clouds. |
| [0073](0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) | A settings file for the fly-through and the tester (the menu withdrawn) | approved | ADR-0058. Rewrite to 3 phases + `tree` join & consumer example, after Plan 0158. |
| [0082](0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md) | Squash and stretch: a scale per axis per part in the pose and the clips, a slime in the library with a bounce | approved | ADR-0064 (proposed). Amendment owed: coarse parts, paths, `rig.rs` split, sun shadows. |
| [0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) | Staged structures: stages from a `.vox`'s layers, a stamp with a write policy and a region, a reveal, a demolish | approved | ADR-0067. Amendment owed: one `IntoAir` stamp. After 0085a. |
| [0085](0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) | Entity variants (hide, swap, remap) from the `.rig`, a clip that holds, a posed entity stamped into the world | approved | ADR-0068, 0069 (proposed). Redraft at its turn: 0085a variants (`MirrorPool::queue` drop), 0085b bake. |
| [0090](0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md) | The pop counter: fixed scenes on lavapipe count the pixels that break each light rule, by source; a baseline that only falls | approved | ADR-0076. Redraft after 0165: soak tier, bit-stable counts or retire. |
| [0110](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) | The math hot paths, measured then cut: shader math and f16 by adapter | approved 11-27 | ADR-0088. Amendment owed: RTX ABBA ratio + landing-fade `override` tap, RENOIR one batch at close. |
| [0127](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) | Sub-voxel meadow grass, wildflowers, wind and bending | approved 12-19 | M10, ADR-0129 (proposed). After 0158: toroidal GPU sub-brick ring (`5 cm` vs `2.5 cm`), wind & entity bend. +2 flags. |
| [0146](0146-a-video-showcase-offline-path-takes.md) | A video showcase: offline path takes | approved 12-16 | M7, ADR-0120. After Look Polish (`v0.99.0`); includes frame-0 exposure seed & ground entities. +1 flag. |
| [0153](0153-canyon-shadows-far-sky-and-profile-parity.md) | Canyon shadows, far-cliff sky and profile parity | approved 12-19 | M9, Look Polish (`v0.99.0`). Closing in `plan-0153`. +0 knobs. |
| [0154](0154-grand-canyon-strata-relief-and-haze-depth.md) | Grand Canyon strata, relief and haze depth | approved 12-19 | M9, Look Polish (`v0.99.0`). Phases 1–2 done in `plan-0154`; GPU Phases 3–5 after 0153 merges. +0 knobs. |
| [0155](0155-castle-daylight-glass-haze-shafts-and-interior-light.md) | Castle daylight glass, haze shafts and interior light | approved 12-19 | M9, ADR-0121 (proposed). Phase 1 beside 0156 Phase 1; Phases 2–6 after 0156 merges. +0 knobs. |
| [0156](0156-unified-3d-sun-walk-and-static-normals.md) | Unified 3D sun walk and static normals | approved 12-19 | M10, ADR-0122 (proposed). Spike beside 0155 Phase 1; retires `SunTerms` & `KeyFar` before 0155 Phase 2. -5 fields. |
| [0157](0157-readme-redesign-and-post-polish-still-refresh.md) | README redesign and post-polish still refresh | approved 12-19 | M7/M9. After 0153–0156 merge, ahead of `v0.99.0` and 0146. +0 knobs. |
| [0158](0158-settings-split-and-expired-arm-removal.md) | Settings split and expired-arm removal | approved 12-19 | M7, Tools lane after 2026-12-22 (ahead of 0073). Removes `EntityLight::Own` & Dec-22 arms. -14+ rows. |
| [0159](0159-one-forest-grown-trees-and-foliage-normals.md) | One forest: pines, tree species, foliage normals | approved 12-19 | M10, World lane #1 (window after 0156). Pines/birch/willow/oak, grown default, drops `Classic`. -1+ flag. |
| [0160](0160-stamped-castle-far-field-and-shared-prefabs.md) | Stamped castle far field and shared prefabs | approved 12-19 | M7/M10, World lane #2 after 0159. Shared `(Arc<Prefab>, Rot)` & `--castle --far-field on`. +0 knobs. |
| [0161](0161-view-ordered-streaming-and-atomic-parent-hold.md) | View-ordered streaming and atomic parent-hold | approved 12-19 | M1/M10, Streaming lane after 0156. View-ordered `Tier::Full`, level-1 parent-hold, `30 m/s` flight. +0 knobs. |
| [0162](0162-smooth-spider-crawl-support-surface.md) | Smooth spider crawl support surface | approved 12-19 | M3/M6, Entities lane. Fixed-point eased `SurfaceMover` over 10 cm risers. +0 knobs. |
| [0163](0163-rigs-over-16-parts-and-entity-sockets.md) | Rigs over 16 parts and entity sockets | approved 12-19 | M6, ADR-0123 (proposed). Per-part AABB culling (`MAX_PARTS = 32`) & fixed-point sockets. +0 knobs. |
| [0164](0164-editor-idle-throttle-and-worldgen-overlays.md) | Editor idle throttle and worldgen overlays | approved 12-19 | M7, Tools lane. `1 Hz` settled throttle, `egui` GPU timer, warm rehearsals, A/B & contour views. +0 knobs. |
| [0165](0165-fresh-hole-dig-landing-and-bake-parity.md) | Fresh-hole dig landing and bake parity | approved 12-19 | M2, Soak lane. Fixes `fresh_hole` B dig-5 flash & `[2, 0, 0]` dirty-neighbour bake parity. +0 knobs. |
| [0166](0166-mountains-with-kilometre-relief.md) | Mountains with kilometre relief | approved 12-19 | M10, World lane #3 after 0160. `1.5 km` relief on 3 clip levels; decides `erosion.rs`/`bound.rs`. +0 knobs. |
| [0167](0167-endless-crystal-cave-and-hue-keeping-tone-map.md) | Endless crystal cave and hue-keeping tone map | approved 12-19 | M2/M7, Look/Demo lane after 0146. `--source crystals` stress scene & hue-keeping shoulder. +0 knobs. |
| [0168](0168-dead-rigs-walker-and-doc-gate-cleanup.md) | Dead rigs, walker and doc-gate cleanup | approved 12-19 | M1–M10, Idle CPU lane anytime. Removes `CRISP`, builtin walker, uncited readings; caps `nfr.md`. -5+ flags. |
| [0169](0169-editor-smoothness-rmb-focus-hud-and-inspector.md) | Editor smoothness, RMB focus, HUD and inspector | approved 12-19 | M7, ADR-0124 (proposed). Tools lane after 0164: RMB-fly, settled resize, HUD pills, sliders & hierarchy. +0 knobs. |
| [0170](0170-live-vox-import-and-3d-ghost-placement.md) | Live vox import and 3D ghost placement | approved 12-19 | M6/M7, ADR-0125 (proposed). After 0169: 4096-row runtime materials, `.vox` browser/drag-drop & 3D ghost stamp/prop. +0 knobs. |
| [0171](0171-in-editor-performance-profiler-tab-and-tracy-support.md) | In-editor performance profiler tab and Tracy support | approved 12-19 | M7, ADR-0126 (proposed). After 0169: 240f stacked graph, spike freeze, mini-timeline, scope tree & `profiler-tracy`. +0 knobs. |
| [0172](0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) | Fixed-point rigid-body solver and sparse body pool | approved 12-19 | M8, ADR-0127 (proposed). Physics #1 after Look Polish: `svet-physics` SAT/SI solver, `Prop`/`Debris` & `512`-body sparse pool. +0 knobs. |
| [0173](0173-opaque-metallic-and-ggx-specular-shading.md) | Opaque metallic and GGX specular shading | approved 12-19 | M2/M10, ADR-0128 (proposed). After 0158: `Material::metallic`, light-pass `spec` target & `Rich` glossy ray. +0 knobs. |
| [0174](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) | Sub-voxel foliage fringes, hanging vines and crown wind | approved 12-19 | M10, ADR-0129 (proposed). After 0127 & 0159: 3D leaf tufts, hanging vines, crown wind & `Rich` dapple. +1 flag. |
<!-- roster:end -->

## Sequence

Current order as of 2026-12-19 (following completion of all seven [2026-12-17 deep audit](../reviews/2026-12-17-deep-audit.md) units `0143` and `0147`–`0152`, the [near-far lighting review](../reviews/2026-12-19-near-far-lighting-architecture.md) answers `1a–5a`, and the `2026-12-19` backlog sweep). The look track serializes on the GPU lock and owner windows; CPU-only phases and idle cleanup chores run in parallel without the GPU lock.

1. **Look Polish & `v0.99.0` wave (serial on GPU lock / windows, CPU terrain parallel):**
   - Close [`0153`](0153-canyon-shadows-far-sky-and-profile-parity.md) (`plan-0153` closing now) → finish [`0154`](0154-grand-canyon-strata-relief-and-haze-depth.md) Phases 3–5 (Phases 1–2 done in `plan-0154`).
   - Run [`0156`](0156-unified-3d-sun-walk-and-static-normals.md) Phase 1 spike ([ADR-0122](../adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md)) beside [`0155`](0155-castle-daylight-glass-haze-shafts-and-interior-light.md) Phase 1 spike → land `0156` Phases 2–5 (unified 3D sun walk + `SunTerms` retirement) → finish `0155` Phases 2–6 (daylight stained glass, shadowed haze shafts, `castle_sun_nave_golden` fireflies).
   - [`0157`](0157-readme-redesign-and-post-polish-still-refresh.md) (post-polish `shots.json` re-shoot and Bonsai/Voxelize `README.md` redesign for `v0.99.0`).
2. **Idle CPU / Hygiene & Soak lanes (run in parallel with Look Polish without windows):**
   - [`0168`](0168-dead-rigs-walker-and-doc-gate-cleanup.md) (`CRISP`/field-look dead readers, builtin walker removal, standing `bake list` pool, uncited reading-test pruning, `check-determinism.mjs` castle glob/`mul_add`, `flythrough.md` `--help` trim, `nfr.md` word-cap gate).
   - [`0165`](0165-fresh-hole-dig-landing-and-bake-parity.md) (`fresh_hole` B dig-5 flash & dug-chunk neighbour bake parity, turning the weekly soak 100% green).
3. **Showcase & remaining Look track (serial, one window each):**
   - [`0146`](0146-a-video-showcase-offline-path-takes.md) (offline showcase video takes) → [`0173`](0173-opaque-metallic-and-ggx-specular-shading.md) (opaque metallic & GGX specular, [ADR-0128](../adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md)) → [`0167`](0167-endless-crystal-cave-and-hue-keeping-tone-map.md) (`--source crystals` & hue-keeping tone map) → Water 1 (`0034` redrafted, ruins lake + 4-corner tints) → [`0127`](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) (sub-voxel meadow grass, wildflowers, wind & entity bending, [ADR-0129](../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)) → [`0174`](0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) (sub-voxel foliage fringes, hanging vines & crown wind, after `0159`) → Clouds 1 (from closed `0035`'s cloud notes) → Stars half of `0037` → Water 2, Clouds 2, Aurora/night light, Weather (`0036`).
4. **World & Streaming tracks:**
   - [`0159`](0159-one-forest-grown-trees-and-foliage-normals.md) (One forest: `TreeForm::Grown` default, `Classic` removed, foliage normals) → [`0160`](0160-stamped-castle-far-field-and-shared-prefabs.md) (shared rotated prefabs & `--castle --far-field on`) → [`0161`](0161-view-ordered-streaming-and-atomic-parent-hold.md) (view-ordered `Tier::Full`, atomic level-1 parent-hold, `30 m/s` flight) → [`0166`](0166-mountains-with-kilometre-relief.md) (`1.5 km` mountains).
5. **Tools & Editor track:**
   - [`0158`](0158-settings-split-and-expired-arm-removal.md) (after `2026-12-22`: expire unpicked arms & split debug levers, freeing ~15+ settings caps) → [`0073`](0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md) (`settings.toml` + `tree` join) → [`0164`](0164-editor-idle-throttle-and-worldgen-overlays.md) (`svet-editor` idle throttle, warm rehearsals & worldgen overlays) → [`0169`](0169-editor-smoothness-rmb-focus-hud-and-inspector.md) (RMB-fly, UV-cropped splitter resize, embedded HUD pills, sliders/dropdowns & live hierarchy, [ADR-0124](../adrs/0124-editor-viewport-interaction-is-rmb-fly-with-uv-cropped-resize-and-embedded-hud-suppression.md)) → [`0170`](0170-live-vox-import-and-3d-ghost-placement.md) (live `.vox` import & 3D ghost stamp/prop, [ADR-0125](../adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md)) → [`0171`](0171-in-editor-performance-profiler-tab-and-tracy-support.md) (built-in `Profiler` dock tab & `profiler-tracy`, [ADR-0126](../adrs/0126-svet-editor-hosts-an-in-process-frame-profiler-tab-beside-profiler-tracy.md)); [`0090`](0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md) redrafted after `0165`.
6. **Entities & remaining GPU math perf:**
   - [`0162`](0162-smooth-spider-crawl-support-surface.md) (smooth `SurfaceMover` crawl) → [`0163`](0163-rigs-over-16-parts-and-entity-sockets.md) (`MAX_PARTS = 32` & sockets, [ADR-0123](../adrs/0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md)) → [`0082`](0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md) → `0085a` → [`0084`](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md) → `0085b`; [`0110`](0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md) amended.
7. **Full-Stack Physics track (headless CPU parallel after Look Polish `v0.99.0`, ahead of late M10 weather/clouds):**
   - [`0172`](0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) (Physics 1: `svet-physics` compound brick-box SAT/SI solver, `Prop`/`Debris` LRU & `512`-body sparse pool, [ADR-0127](../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)) → Physics 2–6 in [`backlog/world-and-streaming.md`](../backlog/world-and-streaming.md) (local `Prop` carving, fracture & WGSL micro-rubble; structural stress & voxel-fine `Detach`; character coupling & CCD projectiles; joints & ragdolls; [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) cellular fluids & buoyancy).

## Conventions

- One plan per milestone slice, numbered when drafted, never reserved ahead.
- A row carries at most two sentences of live constraint. What landed and why belongs in the
  plan file.
- A closed plan leaves this file; `done/` records it.
- One sequence, replaced when the order changes. The next free number is a number.
- The file stays under 2,000 words (owner, 2026-12-04).
