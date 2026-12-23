# Backlog: World, streaming and structures

World generation, physics slices 2–6, far-field range, biome and persistence entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0084`, `0166`, `0172`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Grand Canyon ruins: calmer sun-bleached reds and sparse rim pines (owner, 2026-12-20)

Reviewing Plan 0154's `1920x1080` Grand Canyon hero stills (`owner-stills/plan-0154/hero_{canyon_1630,overlook_1715,lake_1000}.png`), the redwall/supai red bands still read too saturated ("red is too red, can be calmer") and sparse small pines scattered on flat rim terraces and upper benches would strengthen real-world scale against `ref-grand-canyon-{3,4}`.
**Pick up:** desaturate/dusty-shift the `rock-*` red rows in `apps/ruins/assets/materials.txt` before [Plan 0157](../plans/done/0157-readme-redesign-and-post-polish-still-refresh.md)'s gallery reshoot, and scatter small rim pines using [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md)'s pine variants.

## Full-stack engine physics slices 2–6 (`ADR-0127`, owner, 2026-12-19)

Follow-on plans on the Physics track after [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) ([ADR-0127](../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)):
1. **Physics 2 — Local `Prop` carving, chunk persistence, seeded fracture and GPU micro-rubble:** `Op::CarveBody` in local body space (splitting disconnected components into child `Prop`s), host-chunk disk spill for sleeping `Prop`s, seeded impact plane fracture + powder spill on `Debris`, and Tier 3 WGSL compute micro-rubble chips colliding against `mirror.wgsl`.
2. **Physics 3 — Structural overhang stress and voxel-fine detachment:** Material tensile/shear load capacity on the coarse grid (overhangs and cantilevers fail under their own weight) plus bounded seed-voxel `Detach` so felling notches cut tree trunks cleanly without lifting 0.8 m floor bricks.
3. **Physics 4 — Two-way `svet-sim` character coupling and swept CCD projectiles:** Characters push waking bodies, inherit linear/angular surface velocity when riding moving or rotating bodies, carry/throw `Prop`s via spring/weld constraints, and fire fast swept-box/ray CCD projectiles without tunneling.
4. **Physics 5 — Joints, mechanisms and `svet-entity` ragdolls:** Fixed-point distance/rope, ball-socket, hinge (angle limits + motor), slider/prismatic and breakable constraints, plus clip-to-ragdoll handoff over `svet-entity` rigs.
5. **Physics 6 — Cellular materials (`ADR-0094`):** [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) active-brick `Powder`, `Liquid`, `Decay` and reaction pair step (rigid-body `LIQUID` Archimedes buoyancy at `C_b` and quadratic hydrodynamic drag are claimed ahead of Physics 2–5 by [Plan 0184](../plans/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) / [ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)).
**Pick up:** sequentially after `Plan 0172` closes, parallel on CPU lanes after `v0.99.0` Look Polish (`0153`–`0157`).

## Physics-to-audio contact, scrape and fracture event sink (owner, 2026-12-19)

`svet-audio` models voxel ray occlusion and room reverb while [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) solves rigid-body impulses, but neither emits material-pair contact telemetry for Teardown-style procedural impact, slide/scrape, roll and fracture foley (or Tier 3 GPU spark/dust bursts). Expose a non-authoritative per-tick buffer of `ContactEvent { pos: Fixed3, normal_impulse, tangent_speed, mat_a: MaterialId, mat_b: MaterialId, kind }` drained after `BodyWorld::step` outside wire hashes.
**Pick up:** fold into Physics 2 right after `Plan 0172` lands, or wire when `voxel-roguelite` hooks physics foley into `svet-audio`.

## Sub-voxel detail (5 cm and 2.5 cm) on off-grid physics props (owner, 2026-12-19)

`svet_entity::Part::detail` ([ADR-0078](../adrs/0078-an-entity-part-has-a-grain-a-detail-finer-than-a-world-voxel-or-a-coarse-factor-of-world-voxels-per-model-voxel.md)) already raycasts and traces `2x` (`5 cm`) and `4x` (`2.5 cm`) volumes in `entity.wgsl`, whereas [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)'s `RigidBody` assumes `1` body voxel = `1` world voxel (`10 cm`). Carry `detail: u8` (`1, 2, 4`) on `BodyKind::Prop` (scaling `LocalBox` extents by `FIXED_ONE / detail` in OBB SAT and inertia) so physical tools, weapons, lanterns, doors and clutter run at `2.5–5 cm` fidelity inside a `10 cm` world with zero shader changes.
**Pick up:** Physics 2 (`Op::CarveBody` / prop persistence) after `Plan 0172`, or earlier if sub-voxel authoring covers props.

## 3D spline stamps for tunnels, roads and riverbeds (owner, 2026-12-19)

`StampedSource` places discrete 24-rotated `Prefab` boxes, whereas peer engines (Voxel Plugin 2.0, Enshrouded) author winding caves, dungeon corridors, roads, walls and river channels as continuous 3D splines across streaming chunks. Add a deterministic fixed-point piecewise cubic/Catmull-Rom 3D spline primitive (per-point radius, cross-section profile and carve/fill/surface-replace policy) decomposed into segment AABBs inside `StampedSource`'s flat BVH so disjoint chunks pay zero cost.
**Pick up:** when `voxel-roguelite` dungeon corridors, `apps/ruins` paths or `Water 2` riverbeds need continuous spline carving or stamping.

## Compacted world save snapshots and op-log checkpoints (owner, 2026-12-19)

`persist.rs` writes one process-cache spill file per evicted chunk (`"not a save format"`), while `LogFile` replays every op from tick 0 (`10,000` carves = `61 ms`), which will not scale to multi-hour campaigns once `ADR-0094` cellular ticks and `ADR-0127` `BodyStep` ops accumulate. Add an atomic, compressed checkpoint archive packing dirty chunks (`Packed` bricks), sleeping `svet-physics` `Prop` state, `MaterialTable` rows and the op-log tail cursor (`tick`), paired with the version migration entry below.
**Pick up:** before `voxel-roguelite` or `svet-editor` ships persistent multi-session world saves.

## Sparse far-detail records and analytical far cliff strata (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`packages/core/src/core/world/far-terrain.ts`): (a) pre-culled sparse 8-byte detail records per far tile to preserve thin 1–2 voxel landmark silhouettes at kilometre distances beyond standard coarse mips; (b) analytical world-space strata in the far shader that automatically fade contrast toward the mean bed colour as band width drops below 1 pixel. ([Plan 0160](../plans/done/0160-stamped-castle-far-field-and-shared-prefabs.md) covers castle coarse-mip composition out to 1 km; pick this up if >1 km range drops thin spires or far canyon strata alias.)

## A range past 1 km: two-tier horizon — 3D clip octaves (`2–6 km`) and curved 2.5D heightfield far skirt (`3–20+ km`) (owner, 2026-12-02, updated 2026-12-23)

Two-tier strategy so horizons scale from `1 km` to `20+ km` without paying 3D voxel memory or meshing cost where overhangs are sub-pixel:
- **Tier 1 (`~2–6 km`, 3D voxel clip octaves):** Size each clip level's radius to pixel footprint (`~17` clip chunks at 1080p vs `22` today) so per-octave cost stays flat: 4 levels reach `~1.7–2.2 km`, 5 levels `~3.5–4.5 km`, and 6 levels `~6–9 km` (preserving true 3D overhangs, sea arches, cliff faces and stamped landmarks). Requires an ADR amending [ADR-0028](../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md), widening `CLIP_LEVELS` (`3 -> 4..6`), `hit_info` level bits and `level_columns`, plus evicting `MeshPool` quads outside `far_limit` or under resident finer chunks (`Plan 0152` followup) to stay inside `docs/nfr.md` §3 VRAM.
- **Tier 2 (`~3–20+ km`, curved 2.5D nested heightfield far skirt):** Past the outermost 3D clip ring (`~2–4 km`), hand off distant mountain ranges, coastlines and mega-canyons to a camera-centered toroidal nested 2D height + surface-albedo/normal clipmap (e.g. `4–5` rings of `256^2` from `~8 m` to `~128 m`/texel, `< 4 MiB` VRAM, `< 0.3 ms` raster/heightfield-march) fed lazily by an optional coarse surface-height + material hook on `WorldSource` (`None` / zero cost for caves). Apply planetary curvature drop matching `sky_atmosphere.wgsl`'s `bottom_radius` (`~7.8 m` at `10 km`, `~31 m` at `20 km`), plug straight into `sky_aerial.wgsl`'s existing `0..32 km` volume, overlap/depth-blend cleanly with the outer 3D clip ring edge, and shade with coarse heightfield sun self-shadowing × Clouds 1's Beer Shadow Map ([ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md)) + `E_sky` ambient so moving cloud shadows sweep across `10–20 km` mountain ranges.
**Pick up:** Tier 1 after [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md)'s mountain window (or [Plan 0177](../plans/0177-notre-dame-5-cm-site-and-gothic-masonry.md)'s `5 cm` `69 m` West Tower Paris panorama, which runs on `3` clip levels = `512 m` radius / `1.024 km` Île de la Cité span first per [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md)); Tier 2 once Tier 1 (`2–6 km`) closes and we want `10–20+ km` alpine/coastal panoramas under Clouds 1.

## The far field's cut readings (owner, 2026-12-09)

Three optional reading rigs deferred from Plan 0033's shortened path (`docs/plans/logs/0033.md`): per-chunk ring-edge fade vs MSAA 4x on the far prepass, per-level ground/fallback pixel exit summary, and 5-arm low-sun far-forest cost table.
**Pick up:** only if a future far-field window calls out ring-edge stepping or far-forest cost.

## Biomes beyond the planting (owner, 2026-12-02)

Extensions on top of `svet_world::regions` (`ADR-0101`, Plan 0122): per-region terrain relief shaping, climate fields biasing ruin/structure site placement (`apps/ruins` sites migrated onto `Regions`), and per-region-kind Voronoi size weights (so alpine/snow regions span wider territories than rare groves).
**Pick up:** when the owner asks for multi-biome world variety beyond [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md) and [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md).

## Rivers and lakes by drainage at generation (owner, 2026-12-02)

Consumer-side integer drainage simulation over a coarse tiled height grid (with fixed border conditions so chunks generate in any order) producing downhill riverbeds, lakes and waterfalls, and feeding per-column liquid flow vectors into `Water 2` ([Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) followup). No hydrology rules in `crates/svet-world` beyond an optional generic coarse-grid drainage helper.
**Pick up:** alongside `Water 2` after `Plan 0034` Water 1 (the ruins lake) lands.

## Two-stage world source helper and declarative biome/ecotone recipes (2026-11-19, 2026-12-02, 2026-12-22)

What remains after Plan 0123 shipped `svet_world::Curve`: a generic shape-then-slope-decorate `WorldSource` helper and hot-reloadable declarative biome/ecotone recipe files (terrain curves, moisture/slope/waterline masks, flora/boulder/snag scatter tables, material palettes) evaluated deterministically in integer math. Lets both humans in `svet-editor` and agentic pipelines iterate on rich procedural environments against headless stills without recompiling Rust (`roadmap.md` two-workflow goal; zero AI-generated meshes or textures).
**Pick up:** alongside [Plan 0164](../plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md)'s worldgen overlays or [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) when live relief and biome tuning speeds iteration.

## Versioned saves and logs, migrated on load (2026-10-20)

`persist.rs` and `wire.rs` currently reject spill and op-log files from older format versions. Add pure, deterministic per-version migration functions in `svet-world` tested against committed binary vectors.
**Pick up:** before `voxel-roguelite` ships player saves or replays that must survive engine upgrades.

## Grown tree trunk detail: branch collars and bark scars (owner, 2026-12-21)

[Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md)'s multi-species grown trees model trunks and limbs cleanly at `10 cm`, while close-range junctions can read stark where branches meet the trunk. Thickening branch bases slightly at the parent junction (branch collars) and adding subtle healed branch-scar / birch-eye bark accents inside `svet-world`'s tree grower (reference: `corporateshark/lightweightvk_ai` `79b3cee`) enriches close-up woods with zero shader cost.
**Pick up:** next grown-forest look polish pass or alongside `5 cm` tree variants.

## Dedicated pine and conifer tree generation grammar (owner, 2026-12-22, updated 2026-12-23)

In the [Plan 0185](../plans/done/0185-canyon-pinyon-pines-junipers-reeds-and-scrub.md) Phase 3 canyon window (`--source ruins --shot lake`), overall canyon greenery passed, while the pine variants (`apps/ruins` pinyon pines and [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md)'s forest pines, both grown via space-colonisation `Crown` envelopes and round tip blobs in `svet_world::grow`) still read like rounded broadleaf crowns rather than recognizable pine trees. Add a dedicated deterministic conifer growth mode (`whorled` radial branch tiers along a monopodial or wind-bent leader, slight downward bough sweep with visible trunk/sky gaps between whorls so snow caps individual bough shelves as in `ref-winter-scene-kevin356-2026-12-22-f2.jpg`, flat needle-pad / tufted fascicle sprays instead of spherical tip blobs, and narrow spire-crowned subalpine spruce/fir silhouettes matching `~/Work/svet-live-archive/owner-stills/references/ref-alpine-glacial-lake-cirrus-2026-12-22.jpg`) usable across `apps/flythrough` (`outdoor`), `apps/ruins`, `apps/castle` and [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) timberlines; also consider composing multi-species crowns from shared rotated `8^3`/`16^3` bough and foliage-cluster `Arc<Prefab>` bricks (CLAS analog on `Plan 0160`'s brick sharing, [`../references/massive-dynamic-foliage-and-partitioned-bvh.md`](../references/massive-dynamic-foliage-and-partitioned-bvh.md)) so growing flora libraries stay well under the current `~90 MB` 80-item RAM footprint.
**Pick up:** next vegetation / forest polish plan (or alongside [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) / [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) subalpine conifers).

## Shoreline ecotone, moss-capped boulders, driftwood and dead standing snags (owner, 2026-12-22)

Visual reference (`@ivan_vii` procedural alpine lake shots & `~/Work/svet-live-archive/owner-stills/references/ref-alpine-glacial-lake-cirrus-2026-12-22.jpg`, `2026-12-22`): natural forest lakes read convincing because of ecological transitions rather than uniform scatter — wet sand/gravel and rounded river-cobble shoreline belts, partially submerged waterline boulders coated with upward-facing moss (`normal.z` + wet-zone exposure), bleached fallen driftwood logs, and thin barkless dead standing snags mixed into living woods. Express these as deterministic integer placement and top-face decoration rules driven by water-distance, slope and `ADR-0101` regions (including a bare-branch snag form in `svet_world::grow`), showcased in an alpine/forest lake valley pairing [Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) water, [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md) woods and [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) mountains.
**Pick up:** alongside or right after [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) and the dedicated conifer grammar pass.

## Multi-tier woodland undergrowth and moisture-zoned meadow patches (owner, 2026-12-22)

[Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) builds near-camera sub-voxel meadow grass and 5-hue wildflowers, while natural mountain-lake clearings (`2026-12-22` reference) layer four distinct height tiers: short turf, contiguous macro wildflower carpets, taller clumping sedge/reed seed plumes, and broad woodland ferns plus waist-high woody shrubs. Extend `ADR-0129`'s sub-brick archetypes and `10 cm` shrub scatter with height-stratified fern/plume/bush forms zoned into large contiguous patches by deterministic moisture and shore-proximity masks instead of uniform noise.
**Pick up:** follow-on after [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) and [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) lock the sub-voxel grain and pool budget.

## High-contrast macro geological landmarks: sheer valleys, sea arches and colossal caverns (owner, 2026-12-23)

Visual reference (`@jj3maj` *Infinite* 3-month progress shots, `2026-12-22`): landscapes read as monumental when calm flat planes (turquoise river channels, wide coastal bays, alpine lakes) contrast sharply against abrupt vertical features — Yosemite-scale river valley walls framed by cave overhangs, basalt sea stacks and arches, isolated coastal peaks, terraced canyon plateaus, and cathedral-scale glow-vine caverns — rather than uniform rolling fBm hills. Build deterministic integer macro-feature recipes (3D overhang/arch carves, coastal cliff/stack masks, sheer valley cuts and monumental cavern chambers) in `apps/terrain` and demo worlds, pairing with `A range past 1 km` (`3–5+ km` haze-separated peaks) and `Water 2`.
**Pick up:** alongside [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) or when expanding `apps/terrain` and showcase biomes beyond rolling hills and the ruins canyon.
