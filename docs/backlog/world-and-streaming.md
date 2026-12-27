# Backlog: World, streaming and structures

World generation, physics slices 4–6, far-detail, biome and persistence entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0184`, `0194`, `0195`, `0196`, `0197`, `0199`, `0200`, `0201`, `0202`, `0203`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Full-stack engine physics slices 4–6 (`ADR-0127`, owner, 2026-12-19)

Follow-on plans on the Physics track after [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) and open [Plans 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md)–[0197](../plans/done/0197-structural-cantilever-shear-and-cascading-world-crush.md) ([ADR-0127](../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)):
1. **Physics 4 — Two-way `svet-sim` character coupling and swept CCD projectiles:** Characters push waking bodies, inherit linear/angular surface velocity when riding moving or rotating bodies, carry/throw `Prop`s via spring/weld constraints, and fire fast swept-box/ray CCD projectiles without tunneling.
2. **Physics 5 — Joints, mechanisms and `svet-entity` ragdolls:** Fixed-point distance/rope, ball-socket, hinge (angle limits + motor), slider/prismatic and breakable constraints, plus clip-to-ragdoll handoff over `svet-entity` rigs.
3. **Physics 6 — Cellular materials (`ADR-0094`):** [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) active-brick `Powder`, `Liquid`, `Decay` and reaction pair step (rigid-body `LIQUID` Archimedes buoyancy at `C_b` and quadratic hydrodynamic drag are claimed by [Plan 0184](../plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) / [ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)). Keep sparse scheduled/timed world events separate from the active-brick cellular scan (`luanti-org/luanti` ABM vs `NodeTimer` lesson, [`../references/anti-patterns.md`](../references/anti-patterns.md)).
**Pick up:** Physics 4 is next sequentially after [Plans 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md)–[0197](../plans/done/0197-structural-cantilever-shear-and-cascading-world-crush.md).

## Audio consumer foley over `svet-physics` `ContactEvent`s (owner, 2026-12-19, updated 2026-12-25)

[Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md) exposes `BodyWorld::drain_contact_events` (`ContactEvent { pos, normal_impulse, tangent_speed, mat_a, mat_b, fractured }`) outside wire hashes. Wire a procedural or sample-driven foley consumer over `svet-audio` (`ADR-0006`, material acoustic triples) for impact thuds, sliding scrapes, rolling clatter and brittle fracture cracks.
**Pick up:** when `voxel-roguelite` or `flythrough` hooks physics foley into `svet-audio` after [Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md) lands.

## Sub-voxel detail (5 cm and 2.5 cm) on off-grid physics props (owner, 2026-12-19)

`svet_entity::Part::detail` ([ADR-0078](../adrs/0078-an-entity-part-has-a-grain-a-detail-finer-than-a-world-voxel-or-a-coarse-factor-of-world-voxels-per-model-voxel.md)) already raycasts and traces `2x` (`5 cm`) and `4x` (`2.5 cm`) volumes in `entity.wgsl`, whereas [Plan 0172](../plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)'s `RigidBody` assumes `1` body voxel = `1` world voxel (`10 cm`). Carry `detail: u8` (`1, 2, 4`) on `BodyKind::Prop` (scaling `LocalBox` extents by `FIXED_ONE / detail` in OBB SAT and inertia) so physical tools, weapons, lanterns, doors and clutter run at `2.5–5 cm` fidelity inside a `10 cm` world with zero shader changes.
**Pick up:** Physics 2 (`Op::CarveBody` / prop persistence), or earlier if sub-voxel authoring covers props.

## 3D spline stamps for tunnels, roads and riverbeds (owner, 2026-12-19)

`StampedSource` places discrete 24-rotated `Prefab` boxes, whereas peer engines (Voxel Plugin 2.0, Enshrouded) author winding caves, dungeon corridors, roads, walls and river channels as continuous 3D splines across streaming chunks. Add a deterministic fixed-point piecewise cubic/Catmull-Rom 3D spline primitive (per-point radius, cross-section profile and carve/fill/surface-replace policy) decomposed into segment AABBs inside `StampedSource`'s flat BVH so disjoint chunks pay zero cost.
**Pick up:** when `voxel-roguelite` dungeon corridors, `apps/ruins` paths or `Water 2` riverbeds need continuous spline carving or stamping.

## Compacted world save checkpoints and format-version migration (owner, 2026-10-20, updated 2026-12-27)

`persist.rs` writes one process-cache spill file per evicted chunk (`"not a save format"`) and rejects older format versions, while `LogFile` replays every op from tick 0 (`10,000` carves = `61 ms`), which will not scale to multi-hour campaigns once `ADR-0094` cellular ticks and `ADR-0127` `BodyStep` ops accumulate. Add an atomic, `zstd`-compressed checkpoint archive behind a thin pluggable chunk-KV persistence trait packing dirty chunks (`Packed` bricks), sleeping `svet-physics` `Prop` state, `MaterialTable` rows and the op-log tail cursor (`tick`), paired with explicit per-chunk format versions and lazy on-load deterministic migration functions (`luanti-org/luanti` `LBM` lesson, avoiding stop-the-world upgrades; [`../references/anti-patterns.md`](../references/anti-patterns.md)) tested against committed binary vectors.
**Pick up:** before `voxel-roguelite` or `svet-editor` ships persistent multi-session world saves across engine upgrades.

## Sparse far-detail records and analytical far cliff strata (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`packages/core/src/core/world/far-terrain.ts`): (a) pre-culled sparse 8-byte detail records per far tile to preserve thin 1–2 voxel landmark silhouettes at kilometre distances beyond standard coarse mips; (b) analytical world-space strata in the far shader that automatically fade contrast toward the mean bed colour as band width drops below 1 pixel. ([Plan 0160](../plans/done/0160-stamped-castle-far-field-and-shared-prefabs.md) covers castle coarse-mip composition out to 1 km; pick this up if [Plan 0201](../plans/0201-five-level-far-clipmap-and-mesh-pool-eviction.md)'s `4.1 km` clip levels drop thin spires or far canyon strata alias.)

## Biomes beyond the planting (owner, 2026-12-02)

Extensions on top of `svet_world::regions` (`ADR-0101`, Plan 0122): per-region terrain relief shaping, climate fields biasing ruin/structure site placement (`apps/ruins` sites migrated onto `Regions`), and per-region-kind Voronoi size weights (so alpine/snow regions span wider territories than rare groves).
**Pick up:** when the owner asks for multi-biome world variety beyond [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md) and [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md).

## Rivers and lakes by drainage at generation (owner, 2026-12-02)

Consumer-side integer drainage simulation over a coarse tiled height grid (with fixed border conditions so chunks generate in any order) producing downhill riverbeds, lakes and waterfalls, and feeding per-column liquid flow vectors into `Water 2` ([Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) followup). No hydrology rules in `crates/svet-world` beyond an optional generic coarse-grid drainage helper.
**Pick up:** alongside `Water 2` ([Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md) closed).

## Two-stage world source helper and declarative biome/ecotone recipes (2026-11-19, 2026-12-02, 2026-12-22)

What remains after Plan 0123 shipped `svet_world::Curve`: a generic shape-then-slope-decorate `WorldSource` helper and hot-reloadable declarative biome/ecotone recipe files (terrain curves, moisture/slope/waterline masks, flora/boulder/snag scatter tables, material palettes) evaluated deterministically in integer math. Lets both humans in `svet-editor` and agentic pipelines iterate on rich procedural environments against headless stills without recompiling Rust (`roadmap.md` two-workflow goal; zero AI-generated meshes or textures).
**Pick up:** ready now ([Plan 0164](../plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md) closed) or alongside [Plan 0166](../plans/done/0166-mountains-with-kilometre-relief.md) when live relief and biome tuning speeds iteration.

## Shared rotated bough and foliage-cluster bricks (CLAS analog, owner, 2026-12-23)

[Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) compresses `Prefab` `FullBrick`s with palette bit-planes (`90.08 MB -> ~8–11 MB` for 80 grown items). If future multi-biome flora tables still grow past `~50–90 MB` RAM after [Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md), compose crowns from shared rotated `8^3`/`16^3` bough and foliage-cluster `Arc<Prefab>` bricks (CLAS analog on Plan 0160's brick sharing, [`../references/massive-dynamic-foliage-and-partitioned-bvh.md`](../references/massive-dynamic-foliage-and-partitioned-bvh.md)).
**Pick up:** only if future biome flora tables grow past `~50–90 MB` RAM after Plans `0191` and `0188`.

## Moisture-zoned sub-voxel wildflower carpets (owner, 2026-12-22)

[Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md) claims the `10 cm` world-voxel undergrowth tiers (woody bushes, fronded ferns, sedge/tussock plumes and cushions) plus shoreline boulders and driftwood. Once [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) and [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) lock `ADR-0129`'s GPU sub-brick grain and pool budget, zone the short `2.5–5 cm` sub-voxel turf and 5-hue wildflowers into contiguous moisture- and shore-proximity meadow carpets matching `Plan 0200`'s `10 cm` understory masks.
**Pick up:** follow-on after [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md), [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) and [Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md).

## High-contrast macro geological landmarks: sheer valleys, sea arches and colossal caverns (owner, 2026-12-23)

Visual reference (`@jj3maj` *Infinite* 3-month progress shots, `2026-12-22`): landscapes read as monumental when calm flat planes contrast sharply against abrupt vertical features. While [Plan 0183](../plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md) (`--source beach`) already builds 3D karst limestone sea-stacks, coastal headlands and submerged reef arches, build deterministic integer macro-feature recipes in `apps/terrain` and inland demo worlds for Yosemite-scale sheer river valley cuts, basalt sea/lake stacks, terraced plateaus and cathedral-scale glow-vine megacaverns, pairing with [Plans 0201](../plans/0201-five-level-far-clipmap-and-mesh-pool-eviction.md)–[0202](../plans/0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md) and `Water 2`.
**Pick up:** after [Plan 0166](../plans/done/0166-mountains-with-kilometre-relief.md) and [Plan 0183](../plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md) when expanding `apps/terrain` and inland/subterranean biomes.

## Morrowind Vvardenfell-inspired underground giant-mushroom megacavern showcase (owner, 2026-12-27, session 3 Run 4)

Reference (`~/Work/svet-live-archive/owner-stills/plan-0200/run4-morrowind-vvardenfell-ref.jpg`, *Morrowind* Vvardenfell / Telvanni silhouette & Blackreach subterranean scale): alongside [Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md)'s open-air `FungalGrove` `Regions` biome, build a dedicated underground fungal megacavern showcase (`--source` or cavern region) inside a vast `40–80 m`-high subterranean stone vault with dark subterranean pools, terraced rocky/mossy buttress mounds, widely spaced crooked S-curved `25–45 m` gilled Telvanni-scale giant mushrooms with satellite shelf caps in earthy umber/ochre/olive-slate tones, subtle underside gill bioluminescence (`bake::Store`) and drifting froxel spore mist ([Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md), [Plan 0182](../plans/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md) subterranean `WeatherZone`s).
**Pick up:** after [Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md) closes, either paired with [Plan 0167](../plans/0167-endless-crystal-cave-and-hue-keeping-tone-map.md) / [Plan 0182](../plans/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md) or as its own underground showcase scene.

## Pre-collapse structural creep, dust-trickle warnings and `svet-audio` rock-groan / timber-creak synthesis (owner, 2026-12-27)

Once [Plan 0205](../plans/0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md) exposes `LoadCell::utilization_permille` (`750..999` near-limit stress band vs `>= 1000` instant failure) and shoring-post load relief, add deterministic multi-second structural creep on `850..999 permille` cavern roofs and overloaded beams alongside positional `svet-audio` procedural rock-groaning / timber-creaking cues and warning dust/pebble `RubbleBurst` trickles ([Plan 0196](../plans/0196-gpu-micro-rubble-litter-and-contact-events.md)). Gives human players and AI agents clear sensory feedback that an undermined mine ceiling or arch is about to cave in—and a few tense seconds to stamp timber shoring supports (`Op::Edit` / `Op::Stamp`) to pick up tributary roof load and arrest the collapse.
**Pick up:** follow-on slice after [Plan 0196](../plans/0196-gpu-micro-rubble-litter-and-contact-events.md) and [Plan 0205](../plans/0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md) close.
