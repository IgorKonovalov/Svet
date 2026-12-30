# Backlog: Next up

Entries from [`../backlog.md`](../backlog.md) whose pick-up condition is met and that are not yet claimed by an open plan. Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Colour from a picture, one colour per voxel by world position (Archreon, 2026-12-01)

A material row names a small tileable palette/image and each voxel's colour is sampled once by integer world position and face axis (one flat colour per voxel — never sub-voxel face textures), joining neighbouring cubes seamlessly on castle stone, bark and soil as a fourth colour layer on top of Plan 0112's three. **Pick up:** Rich-form look trial on castle masonry and grown tree bark.

## Depth of field and motion blur, as a photo and trailer mode (owner, 2026-11-29)

Render settings off in every gameplay profile (`ADR-0076`), enabled strictly for photo mode and offline camera-path takes: depth of field from the hit depth buffer (`focus_distance`, `aperture`) and motion blur from FSR 2's motion vectors. Gather thin-lens circle-of-confusion in linear HDR before tone mapping so [Plan 0173](../plans/done/0173-opaque-metallic-and-ggx-specular-shading.md) specular glints and glass highlights hold crisp bokeh discs, with optional reticle autofocus and smooth `--path` rack-focus keyframes for `--take` prop close-ups (`~/Work/svet-live-archive/owner-stills/references/ref-neushade-frostpunchdev-2026-12-25-f4.jpg`). **Pick up:** ready now ([Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md) closed).
