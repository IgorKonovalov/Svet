# Backlog: World, streaming and structures

World generation, physics slices 3–6, far-field range, biome and persistence entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0084`, `0166`, `0183`, `0184`, `0188`, `0192`, `0194`, `0195`, `0196`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Full-stack engine physics slices 3–6 (`ADR-0127`, owner, 2026-12-19)

Follow-on plans on the Physics track after [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md), [Plan 0195](../plans/0195-off-grid-prop-carving-fracture-and-paging.md) and [Plan 0196](../plans/0196-gpu-micro-rubble-litter-and-contact-events.md) ([ADR-0127](../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)):
1. **Physics 3 — Structural overhang stress, cascading impact collapse and voxel-fine detachment:** Edit-triggered integer load-flow and cantilever-moment check on the `0.8 m` `CoarseGrid` (distinguishing `45 deg` compressive masonry corbel/arch cones from horizontal tensile cantilevers so intact vaults and arches never self-collapse at spawn, while blowing out one pier snaps an overloaded bridge neck at its abutment, `@idobbins` `2134041894451900683` reference), momentum-conserving world crushing when a heavy falling `RigidBody`'s world-contact `normal_impulse` exceeds static brick `Material::strength` (so falling towers plow through weaker roofs and lower bridges instead of stopping dead on `inv_mass = 0` terrain), plus bounded seed-voxel `Detach` so felling notches cut tree trunks cleanly without lifting 0.8 m floor bricks.
2. **Physics 4 — Two-way `svet-sim` character coupling and swept CCD projectiles:** Characters push waking bodies, inherit linear/angular surface velocity when riding moving or rotating bodies, carry/throw `Prop`s via spring/weld constraints, and fire fast swept-box/ray CCD projectiles without tunneling.
3. **Physics 5 — Joints, mechanisms and `svet-entity` ragdolls:** Fixed-point distance/rope, ball-socket, hinge (angle limits + motor), slider/prismatic and breakable constraints, plus clip-to-ragdoll handoff over `svet-entity` rigs.
4. **Physics 6 — Cellular materials (`ADR-0094`):** [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) active-brick `Powder`, `Liquid`, `Decay` and reaction pair step (rigid-body `LIQUID` Archimedes buoyancy at `C_b` and quadratic hydrodynamic drag are claimed by [Plan 0184](../plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) / [ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)).
**Pick up:** Physics 3 is next sequentially after [Plan 0195](../plans/0195-off-grid-prop-carving-fracture-and-paging.md) and [Plan 0196](../plans/0196-gpu-micro-rubble-litter-and-contact-events.md).

## Audio consumer foley over `svet-physics` `ContactEvent`s (owner, 2026-12-19, updated 2026-12-25)

[Plan 0195](../plans/0195-off-grid-prop-carving-fracture-and-paging.md) exposes `BodyWorld::drain_contact_events` (`ContactEvent { pos, normal_impulse, tangent_speed, mat_a, mat_b, fractured }`) outside wire hashes. Wire a procedural or sample-driven foley consumer over `svet-audio` (`ADR-0006`, material acoustic triples) for impact thuds, sliding scrapes, rolling clatter and brittle fracture cracks.
**Pick up:** when `voxel-roguelite` or `flythrough` hooks physics foley into `svet-audio` after [Plan 0195](../plans/0195-off-grid-prop-carving-fracture-and-paging.md) lands.

## Sub-voxel detail (5 cm and 2.5 cm) on off-grid physics props (owner, 2026-12-19)

`svet_entity::Part::detail` ([ADR-0078](../adrs/0078-an-entity-part-has-a-grain-a-detail-finer-than-a-world-voxel-or-a-coarse-factor-of-world-voxels-per-model-voxel.md)) already raycasts and traces `2x` (`5 cm`) and `4x` (`2.5 cm`) volumes in `entity.wgsl`, whereas [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)'s `RigidBody` assumes `1` body voxel = `1` world voxel (`10 cm`). Carry `detail: u8` (`1, 2, 4`) on `BodyKind::Prop` (scaling `LocalBox` extents by `FIXED_ONE / detail` in OBB SAT and inertia) so physical tools, weapons, lanterns, doors and clutter run at `2.5–5 cm` fidelity inside a `10 cm` world with zero shader changes.
**Pick up:** Physics 2 (`Op::CarveBody` / prop persistence), or earlier if sub-voxel authoring covers props.

## 3D spline stamps for tunnels, roads and riverbeds (owner, 2026-12-19)

`StampedSource` places discrete 24-rotated `Prefab` boxes, whereas peer engines (Voxel Plugin 2.0, Enshrouded) author winding caves, dungeon corridors, roads, walls and river channels as continuous 3D splines across streaming chunks. Add a deterministic fixed-point piecewise cubic/Catmull-Rom 3D spline primitive (per-point radius, cross-section profile and carve/fill/surface-replace policy) decomposed into segment AABBs inside `StampedSource`'s flat BVH so disjoint chunks pay zero cost.
**Pick up:** when `voxel-roguelite` dungeon corridors, `apps/ruins` paths or `Water 2` riverbeds need continuous spline carving or stamping.

## Compacted world save checkpoints and format-version migration (owner, 2026-10-20, updated 2026-12-19)

`persist.rs` writes one process-cache spill file per evicted chunk (`"not a save format"`) and rejects older format versions, while `LogFile` replays every op from tick 0 (`10,000` carves = `61 ms`), which will not scale to multi-hour campaigns once `ADR-0094` cellular ticks and `ADR-0127` `BodyStep` ops accumulate. Add an atomic, compressed checkpoint archive packing dirty chunks (`Packed` bricks), sleeping `svet-physics` `Prop` state, `MaterialTable` rows and the op-log tail cursor (`tick`), paired with pure deterministic per-version migration functions in `svet-world` tested against committed binary vectors.
**Pick up:** before `voxel-roguelite` or `svet-editor` ships persistent multi-session world saves across engine upgrades.

## Sparse far-detail records and analytical far cliff strata (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`packages/core/src/core/world/far-terrain.ts`): (a) pre-culled sparse 8-byte detail records per far tile to preserve thin 1–2 voxel landmark silhouettes at kilometre distances beyond standard coarse mips; (b) analytical world-space strata in the far shader that automatically fade contrast toward the mean bed colour as band width drops below 1 pixel. ([Plan 0160](../plans/done/0160-stamped-castle-far-field-and-shared-prefabs.md) covers castle coarse-mip composition out to 1 km; pick this up if >1 km range drops thin spires or far canyon strata alias.)

## A range past 1 km: two-tier horizon — 3D clip octaves (`2–6 km`) and curved 2.5D heightfield far skirt (`3–20+ km`) (owner, 2026-12-02, updated 2026-12-23)

Two-tier strategy so horizons scale from `1 km` to `20+ km` without paying 3D voxel memory or meshing cost where overhangs are sub-pixel:
- **Tier 1 (`~2–6 km`, 3D voxel clip octaves):** Size each clip level's radius to pixel footprint (`~17` clip chunks at 1080p vs `22` today) so per-octave cost stays flat: 4 levels reach `~1.7–2.2 km`, 5 levels `~3.5–4.5 km`, and 6 levels `~6–9 km` (preserving true 3D overhangs, sea arches, cliff faces and stamped landmarks). Requires an ADR amending [ADR-0028](../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md), widening `CLIP_LEVELS` (`3 -> 4..6`), `hit_info` level bits and `level_columns`, plus evicting `MeshPool` quads outside `far_limit` or under resident finer chunks to stay inside `docs/nfr.md` §3 VRAM.
- **Tier 2 (`~3–20+ km`, curved 2.5D nested heightfield far skirt):** Past the outermost 3D clip ring (`~2–4 km`), hand off distant mountain ranges, coastlines and mega-canyons to a camera-centered toroidal nested 2D height + surface-albedo/normal clipmap (e.g. `4–5` rings of `256^2` from `~8 m` to `~128 m`/texel, `< 4 MiB` VRAM, `< 0.3 ms` raster/heightfield-march) fed lazily by an optional coarse surface-height + material hook on `WorldSource` (`None` / zero cost for caves), applying planetary curvature matching `sky_atmosphere.wgsl`, `sky_aerial.wgsl` `0..32 km` haze and [Plan 0187](../plans/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md)'s Beer Shadow Map ([ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md)).
**Pick up:** Tier 1 after [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md)'s mountain window (or [Plan 0177](../plans/0177-notre-dame-5-cm-site-and-gothic-masonry.md)'s `5 cm` `69 m` West Tower panorama); Tier 2 once Tier 1 (`2–6 km`) closes.

## Biomes beyond the planting (owner, 2026-12-02)

Extensions on top of `svet_world::regions` (`ADR-0101`, Plan 0122): per-region terrain relief shaping, climate fields biasing ruin/structure site placement (`apps/ruins` sites migrated onto `Regions`), and per-region-kind Voronoi size weights (so alpine/snow regions span wider territories than rare groves).
**Pick up:** when the owner asks for multi-biome world variety beyond [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md) and [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md).

## Rivers and lakes by drainage at generation (owner, 2026-12-02)

Consumer-side integer drainage simulation over a coarse tiled height grid (with fixed border conditions so chunks generate in any order) producing downhill riverbeds, lakes and waterfalls, and feeding per-column liquid flow vectors into `Water 2` ([Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) followup). No hydrology rules in `crates/svet-world` beyond an optional generic coarse-grid drainage helper.
**Pick up:** alongside `Water 2` ([Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) closed).

## Two-stage world source helper and declarative biome/ecotone recipes (2026-11-19, 2026-12-02, 2026-12-22)

What remains after Plan 0123 shipped `svet_world::Curve`: a generic shape-then-slope-decorate `WorldSource` helper and hot-reloadable declarative biome/ecotone recipe files (terrain curves, moisture/slope/waterline masks, flora/boulder/snag scatter tables, material palettes) evaluated deterministically in integer math. Lets both humans in `svet-editor` and agentic pipelines iterate on rich procedural environments against headless stills without recompiling Rust (`roadmap.md` two-workflow goal; zero AI-generated meshes or textures).
**Pick up:** ready now ([Plan 0164](../plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md) closed) or alongside [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) when live relief and biome tuning speeds iteration.

## Shared rotated bough and foliage-cluster bricks (CLAS analog, owner, 2026-12-23)

[Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) compresses `Prefab` `FullBrick`s with palette bit-planes (`90.08 MB -> ~8–11 MB` for 80 grown items). If future multi-biome flora tables still grow past `~50–90 MB` RAM after [Plan 0188](../plans/0188-whorled-conifer-grammar-and-trunk-collars.md), compose crowns from shared rotated `8^3`/`16^3` bough and foliage-cluster `Arc<Prefab>` bricks (CLAS analog on Plan 0160's brick sharing, [`../references/massive-dynamic-foliage-and-partitioned-bvh.md`](../references/massive-dynamic-foliage-and-partitioned-bvh.md)).
**Pick up:** only if future biome flora tables grow past `~50–90 MB` RAM after Plans `0191` and `0188`.

## Shoreline ecotone, moss-capped boulders, driftwood and dead standing snags (owner, 2026-12-22)

Visual reference (`@ivan_vii` procedural alpine lake shots & `~/Work/svet-live-archive/owner-stills/references/ref-alpine-glacial-lake-cirrus-2026-12-22.jpg`, `2026-12-22`): wet sand/gravel and rounded river-cobble shoreline belts, partially submerged waterline boulders coated with upward-facing moss (`normal.z` + wet-zone exposure), bleached fallen driftwood logs, and thin barkless dead standing snags mixed into living woods. Express these as deterministic integer placement and top-face decoration rules driven by water-distance, slope and `ADR-0101` regions (including a bare-branch snag form in `svet_world::grow`), showcased in an alpine/forest lake valley pairing [Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) water, [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md) woods and [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) mountains.
**Pick up:** alongside or right after [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) and [Plan 0188](../plans/0188-whorled-conifer-grammar-and-trunk-collars.md).

## Multi-tier woodland undergrowth and moisture-zoned meadow patches (owner, 2026-12-22)

[Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) builds near-camera sub-voxel meadow grass and 5-hue wildflowers, while natural mountain-lake clearings (`2026-12-22` reference) layer four distinct height tiers: short turf, contiguous macro wildflower carpets, taller clumping sedge/reed seed plumes, and broad woodland ferns plus waist-high woody shrubs. Extend `ADR-0129`'s sub-brick archetypes and `10 cm` shrub scatter with height-stratified fern/plume/bush forms zoned into large contiguous patches by deterministic moisture and shore-proximity masks instead of uniform noise.
**Pick up:** follow-on after [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) and [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) lock the sub-voxel grain and pool budget.

## High-contrast macro geological landmarks: sheer valleys, sea arches and colossal caverns (owner, 2026-12-23)

Visual reference (`@jj3maj` *Infinite* 3-month progress shots, `2026-12-22`): landscapes read as monumental when calm flat planes contrast sharply against abrupt vertical features. While open [Plan 0183](../plans/0183-tropical-atoll-coral-lagoon-and-open-ocean.md) (`--source beach`) already builds 3D karst limestone sea-stacks, coastal headlands and submerged reef arches, build deterministic integer macro-feature recipes in `apps/terrain` and inland demo worlds for Yosemite-scale sheer river valley cuts, basalt sea/lake stacks, terraced plateaus and cathedral-scale glow-vine megacaverns, pairing with `A range past 1 km` and `Water 2`.
**Pick up:** after [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) and [Plan 0183](../plans/0183-tropical-atoll-coral-lagoon-and-open-ocean.md) when expanding `apps/terrain` and inland/subterranean biomes.
