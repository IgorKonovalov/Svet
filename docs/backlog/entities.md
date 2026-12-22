# Backlog: Entities

Entity AI navigation entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0082`, `0085`, `0146`). Crowd rasterisation (`> 64` entities) lives in [`../backlog-archive.md`](../backlog-archive.md#hundreds-or-thousands-of-entities).

## Pathfinding over the coarse grid and the walkable map (2026-11-18, updated 2026-12-19)

The engine provides `CharacterController`, `SurfaceMover`, `probe_ahead`, `CoarseGrid` and incremental `0.8 m` `WalkableMap` cells (`svet-world`, `svet-sim`), but creatures only wander locally (`Plan 0079`). **What it takes:** deterministic integer-cost A* / jump-point search over `WalkableMap` cells (and climbable 3D surface faces for crawlers using contact-normal connectivity) with agent-size clearance classes (`1x2`, `2x2`), jump/drop links, optional destructible-wall breach costs (Enshrouded-style digging/breaking through thin obstacles), string-pulled waypoints, incremental path invalidation on `EditResult` region notifications, and a bounded per-tick node budget (paired with a graph-representation ADR).
**Pick up:** when `voxel-roguelite` needs creatures that hunt, investigate sound or flee.

## Declarative clip state graphs and fixed-point blend trees in `svet-entity` (owner, 2026-12-22)

From the `2026-12-22` `Arakuma-Studio/JasperEngine` teardown (Animator state graphs & blend trees): `apps/flythrough/src/entities/mover.rs` currently hand-codes a two-clip (`walk` <-> `idle`) 8-tick crossfade, forcing each consumer to re-implement locomotion transitions and upper/lower-body action layering. Add a deterministic fixed-point animation state graph and 1D/2D parameter blend tree (`speed`, `turn_rate`, `airborne`, per-part subtree masks over [ADR-0123](../adrs/0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md)'s 32-part rigs) in headless `svet-entity`, authored in plain text (`.rig`) and inspectable in `svet-editor`.
**Pick up:** after [Plan 0082](../plans/0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md) and [Plan 0085](../plans/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md) when creatures or player rigs gain multi-state locomotion and combat actions.
