# Backlog: Next up

Entries from [`../backlog.md`](../backlog.md) whose pick-up condition is met and that are not yet claimed by an open plan. Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## A second round of lean reviews, after the open lanes land (owner, 2026-12-05)

"It feels that there is a lot more to cut. We need to keep engine and development lean." Now that the Look Polish and cleanup wave (`0153`–`0158` and `0168`) has closed, fresh reviewers that wrote none of the code audit three areas against the Dec 4 and Dec 17 reviews: mechanisms/knobs/tests nobody reads, build time and `target/` footprint per lane, and documentation/log length — each producing numbered owner questions with recommended answers and net line deltas. **Pick up:** ready now.

## A read-only chunk handle: the last write path past the world's writer (Plan 0132 close, 2026-12-05)

ADR-0106 moved every edit entry point onto `WorldWriter`, leaving one path past it: `ChunkStore::get` hands `&World` callers an `Arc<RwLock<Chunk>>`, where `.write()` + public `Chunk::set_brick` mutates voxels without advancing any reader's `ChangeCursor` (`gpu_mirror_schedule`'s `a_brick_written_outside_the_feed_fails_naming_it` exploits this deliberately). **What it takes:** `get` returning a read guard or read-only handle across the mirror, bake thread and spatial queries, with the test's planted write gated behind `test-support`. **Pick up:** with the next plan changing `svet-world` reader signatures.

## Colour from a picture, one colour per voxel by world position (Archreon, 2026-12-01)

A material row names a small tileable palette/image and each voxel's colour is sampled once by integer world position and face axis (one flat colour per voxel — never sub-voxel face textures), joining neighbouring cubes seamlessly on castle stone, bark and soil as a fourth colour layer on top of Plan 0112's three. **Pick up:** Rich-form look trial on castle masonry and grown tree bark.

## Giant mushrooms: a fungal region kind (owner, 2026-12-02)

Content over Plan 0122's grower requiring no new engine mechanism: a `Revolved` envelope with a slender stalk and broad low cap, a gill-coloured underside material row, optional night-blooming emissive spots, sizes from shrubs to `20–40 m` landmarks, and a rare sixth region kind through `PlantSurface::mix` (`ADR-0101`) on spore-dusted soil. **Pick up:** short standalone world-content plan now that [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md) closed.

## Mid-distance far cells read as cubes on the plateau after the fill (owner, window 0139a, 2026-12-13)

After a 2 km jump and fast flight (`owner-stills/plan-0139/0139a-far-cubes.png`), mid-distance plateau terrain showed single `40 cm` (level 2) or stand-in `80 cm` (level 3) cells as visible cubes ("acceptable if not an easy fix"). **What it takes:** re-shoot the pose with far levels colour-coded now that [Plan 0156](../plans/done/0156-unified-3d-sun-walk-and-static-normals.md) and [Plan 0161](../plans/done/0161-view-ordered-streaming-and-atomic-parent-hold.md) have closed; if settled level-2 `40 cm` cells still read blocky past `256 m`, trial wider far-normal smoothing or a farther level-1 handoff.

## Depth of field and motion blur, as a photo and trailer mode (owner, 2026-11-29)

Render settings off in every gameplay profile (`ADR-0076`), enabled strictly for photo mode and offline camera-path takes: depth of field from the hit depth buffer (`focus_distance`, `aperture`) and motion blur from FSR 2's motion vectors. Gather thin-lens circle-of-confusion in linear HDR before tone mapping so [Plan 0173](../plans/0173-opaque-metallic-and-ggx-specular-shading.md) specular glints and glass highlights hold crisp bokeh discs, with optional reticle autofocus and smooth `--path` rack-focus keyframes for `--take` prop close-ups (`~/Work/svet-live-archive/owner-stills/references/ref-neushade-frostpunchdev-2026-12-25-f4.jpg`). **Pick up:** ready now ([Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md) closed).
