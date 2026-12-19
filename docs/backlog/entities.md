# Backlog: Entities

Entity AI navigation entries from [`../backlog.md`](../backlog.md) not yet claimed by open plans (`0082`, `0085`, `0146`, `0162`, `0163`, `0168`). Crowd rasterisation (`> 64` entities) lives in [`../backlog-archive.md`](../backlog-archive.md#hundreds-or-thousands-of-entities).

## Pathfinding over the coarse grid and the walkable map (2026-11-18, updated 2026-12-19)

The engine provides `CharacterController`, `SurfaceMover`, `probe_ahead`, `CoarseGrid` and incremental `0.8 m` `WalkableMap` cells (`svet-world`, `svet-sim`), but creatures only wander locally (`Plan 0079`). **What it takes:** deterministic integer-cost A* / jump-point search over `WalkableMap` cells (and climbable 3D surface faces for crawlers using contact-normal connectivity) with agent-size clearance classes (`1x2`, `2x2`), jump/drop links, optional destructible-wall breach costs (Enshrouded-style digging/breaking through thin obstacles), string-pulled waypoints, incremental path invalidation on `EditResult` region notifications, and a bounded per-tick node budget (paired with a graph-representation ADR).
**Pick up:** when `voxel-roguelite` needs creatures that hunt, investigate sound or flee.
