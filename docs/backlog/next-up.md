# Backlog: Next up

Entries from [`../backlog.md`](../backlog.md) whose pick-up condition is met and that are not yet claimed by an open plan. Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## A read-only chunk handle: the last write path past the world's writer (Plan 0132 close, 2026-12-05)

ADR-0106 moved every edit entry point onto `WorldWriter`, leaving one path past it: `ChunkStore::get` hands `&World` callers an `Arc<RwLock<Chunk>>`, where `.write()` + public `Chunk::set_brick` mutates voxels without advancing any reader's `ChangeCursor` (`gpu_mirror_schedule`'s `a_brick_written_outside_the_feed_fails_naming_it` exploits this deliberately). **What it takes:** `get` returning a read guard or read-only handle across the mirror (`svet-render/src/bake/held.rs`), `apps/flythrough/examples/world_budget.rs` and spatial queries, with the test's planted write gated behind `test-support`. **Pick up:** immediately after Plans `0189`–`0191` merge ([Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) followup).

## Colour from a picture, one colour per voxel by world position (Archreon, 2026-12-01)

A material row names a small tileable palette/image and each voxel's colour is sampled once by integer world position and face axis (one flat colour per voxel — never sub-voxel face textures), joining neighbouring cubes seamlessly on castle stone, bark and soil as a fourth colour layer on top of Plan 0112's three. **Pick up:** Rich-form look trial on castle masonry and grown tree bark.

## Giant mushrooms: a fungal region kind (owner, 2026-12-02)

Content over Plan 0122's grower requiring no new engine mechanism: a `Revolved` envelope with a slender stalk and broad low cap, a gill-coloured underside material row, optional night-blooming emissive spots, sizes from shrubs to `20–40 m` landmarks, and a rare sixth region kind through `PlantSurface::mix` (`ADR-0101`) on spore-dusted soil. **Pick up:** short standalone world-content plan now that [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md) closed.

## Depth of field and motion blur, as a photo and trailer mode (owner, 2026-11-29)

Render settings off in every gameplay profile (`ADR-0076`), enabled strictly for photo mode and offline camera-path takes: depth of field from the hit depth buffer (`focus_distance`, `aperture`) and motion blur from FSR 2's motion vectors. Gather thin-lens circle-of-confusion in linear HDR before tone mapping so [Plan 0173](../plans/0173-opaque-metallic-and-ggx-specular-shading.md) specular glints and glass highlights hold crisp bokeh discs, with optional reticle autofocus and smooth `--path` rack-focus keyframes for `--take` prop close-ups (`~/Work/svet-live-archive/owner-stills/references/ref-neushade-frostpunchdev-2026-12-25-f4.jpg`). **Pick up:** ready now ([Plan 0146](../plans/done/0146-a-video-showcase-offline-path-takes.md) closed).

## Multi-layer interior material anatomy in grown trees and masonry (owner, 2026-12-25)

Grown trunks (`svet_world::grow`) and procedural masonry (`apps/castle`, `apps/ruins`, `apps/notre-dame`) currently fill solid cross-sections with one `MaterialId`, so carves and `svet-physics` fractures expose a flat monochrome interior (`voxel.tsx.md` `@cory_wasnt_here` / `@BennettWaisbren` comparison). Author distinct shell-vs-core layers (`1`-voxel bark skin over pale sapwood and darker heartwood rings in `svet_world::grow`; dressed ashlar facing over rubble-core fill and embedded timber joists in masonry stamps) with zero storage changes, pairing each layer's `Material::debris` row so cuts and fractures reveal internal structure and spray matching wood-chip or mortar rubble. **Pick up:** ready now ([Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md) and [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) closed; pairs with [Plan 0188](../plans/0188-whorled-conifer-grammar-and-trunk-collars.md) or Physics 2).
