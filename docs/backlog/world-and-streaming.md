# Backlog: World, streaming and structures

World generation, physics slices 2–6, far-field range, biome and persistence entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0084`, `0154`, `0159`, `0160`, `0161`, `0166`, `0172`). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Full-stack engine physics slices 2–6 (`ADR-0127`, owner, 2026-12-19)

Follow-on plans on the Physics track after [Plan 0172](../plans/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) ([ADR-0127](../adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)):
1. **Physics 2 — Local `Prop` carving, chunk persistence, seeded fracture and GPU micro-rubble:** `Op::CarveBody` in local body space (splitting disconnected components into child `Prop`s), host-chunk disk spill for sleeping `Prop`s, seeded impact plane fracture + powder spill on `Debris`, and Tier 3 WGSL compute micro-rubble chips colliding against `mirror.wgsl`.
2. **Physics 3 — Structural overhang stress and voxel-fine detachment:** Material tensile/shear load capacity on the coarse grid (overhangs and cantilevers fail under their own weight) plus bounded seed-voxel `Detach` so felling notches cut tree trunks cleanly without lifting 0.8 m floor bricks.
3. **Physics 4 — Two-way `svet-sim` character coupling and swept CCD projectiles:** Characters push waking bodies, inherit linear/angular surface velocity when riding moving or rotating bodies, carry/throw `Prop`s via spring/weld constraints, and fire fast swept-box/ray CCD projectiles without tunneling.
4. **Physics 5 — Joints, mechanisms and `svet-entity` ragdolls:** Fixed-point distance/rope, ball-socket, hinge (angle limits + motor), slider/prismatic and breakable constraints, plus clip-to-ragdoll handoff over `svet-entity` rigs.
5. **Physics 6 — Cellular materials and rigid-body fluid buoyancy:** [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) active-brick `Powder`, `Liquid`, `Decay` and reaction pair step coupled with Archimedes submerged-brick buoyancy and linear/angular fluid drag on `svet-physics` bodies.
**Pick up:** sequentially after `Plan 0172` closes, parallel on CPU lanes after `v0.99.0` Look Polish (`0153`–`0157`).

## Sparse far-detail records and analytical far cliff strata (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`packages/core/src/core/world/far-terrain.ts`): (a) pre-culled sparse 8-byte detail records per far tile to preserve thin 1–2 voxel landmark silhouettes at kilometre distances beyond standard coarse mips; (b) analytical world-space strata in the far shader that automatically fade contrast toward the mean bed colour as band width drops below 1 pixel. ([Plan 0160](../plans/0160-stamped-castle-far-field-and-shared-prefabs.md) covers castle coarse-mip composition out to 1 km; pick this up if >1 km range drops thin spires or far canyon strata alias.)

## A range past 1 km: pixel-footprint clip octaves beyond level 3 (owner, 2026-12-02, 2026-12-08)

Consolidates "A range past 1 km" and "A horizon past 2 km": sizing each clip level's radius to pixel footprint (~17 clip chunks at 1080p vs 22 today) keeps per-octave cost constant so 4 levels reach `~1.5–2 km`, 5 levels `~4.5 km`, and 6 levels `~6 km` (seeing `1.5 km`-relief mountains whole, Plan 0123 Phase 8b). Requires an ADR amending `ADR-0028`, widening `CLIP_LEVELS` (`3 -> 4..6`), `hit_info` level bits and `level_columns`, plus evicting `MeshPool` quads outside `far_limit` or under resident finer chunks (`Plan 0152` followup) to stay inside `docs/nfr.md` §3's VRAM budget.
**Pick up:** after [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md)'s mountain window judges whether 1 km horizontal reach is too short.

## The far field's cut readings (owner, 2026-12-09)

Three optional reading rigs deferred from Plan 0033's shortened path (`docs/plans/logs/0033.md`): per-chunk ring-edge fade vs MSAA 4x on the far prepass, per-level ground/fallback pixel exit summary, and 5-arm low-sun far-forest cost table.
**Pick up:** only if a future far-field window calls out ring-edge stepping or far-forest cost.

## Biomes beyond the planting (owner, 2026-12-02)

Extensions on top of `svet_world::regions` (`ADR-0101`, Plan 0122): per-region terrain relief shaping, climate fields biasing ruin/structure site placement (`apps/ruins` sites migrated onto `Regions`), and per-region-kind Voronoi size weights (so alpine/snow regions span wider territories than rare groves).
**Pick up:** when the owner asks for multi-biome world variety beyond [Plan 0159](../plans/0159-one-forest-grown-trees-and-foliage-normals.md) and [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md).

## Rivers and lakes by drainage at generation (owner, 2026-12-02)

Consumer-side integer drainage simulation over a coarse tiled height grid (with fixed border conditions so chunks generate in any order) producing downhill riverbeds, lakes and waterfalls, and feeding per-column liquid flow vectors into `Water 2` ([Plan 0034](../plans/0034-water-surface-waves-reflection-refraction-underwater-fog.md) followup). No hydrology rules in `crates/svet-world` beyond an optional generic coarse-grid drainage helper.
**Pick up:** alongside `Water 2` after `Plan 0034` Water 1 (the ruins lake) lands.

## Two-stage world source helper and hot-reloaded terrain parameters (2026-11-19, 2026-12-02)

What remains after Plan 0123 shipped `svet_world::Curve`: a generic shape-then-slope-decorate `WorldSource` helper and a hot-reloadable terrain-parameters text file in `apps/flythrough` (or `svet-editor`) for rapid live relief tuning without recompiling Rust.
**Pick up:** alongside [Plan 0164](../plans/0164-editor-idle-throttle-and-worldgen-overlays.md)'s worldgen overlays or [Plan 0166](../plans/0166-mountains-with-kilometre-relief.md) if live curve editing speeds tuning.

## Versioned saves and logs, migrated on load (2026-10-20)

`persist.rs` and `wire.rs` currently reject spill and op-log files from older format versions. Add pure, deterministic per-version migration functions in `svet-world` tested against committed binary vectors.
**Pick up:** before `voxel-roguelite` ships player saves or replays that must survive engine upgrades.
