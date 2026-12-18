# Backlog: Entities

Entity placement, surface locomotion, pathfinding and crowd-scaling entries from [`../backlog.md`](../backlog.md). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Entities in a tester scene (owner, 2026-12-15)

Entities in a tester scene: the woods' spiders were judged creepy and misplaced (owner,
2026-12-15); bring entities back placed on the ground in view, or one far away.

## The spiders' movement is sporadic, not smooth (owner, window 0133, 2026-12-12)

The owner, in Plan 0133's Phase 5 window (`--source outdoor --time 15:00 --entities 4
--entities-walk on`, the RTX): "the spiders' movement is very sporadic, not smooth at all".
Plan 0133 touched no entity code (its log, "The spiders' sun shadow": the diff over the
fly-through's entities, `svet-entity`, the renderer's entities and `entity.wgsl` is empty), so
it is on main. Unread, none attributed: the mover's tick against the frame (a fixed step drawn
without `DisplayPose::between`, or the blend fed the wrong pair of ticks), the surface mover's
dwell and turn on a slope's voxel steps, the clip's step against the body's speed, a frame
time that jumps (the window ran at about 50 fps). Not compared in motion against an earlier
build. **What it takes:** a headless reading of one spider's drawn position per frame on the
hills (step sizes, repeats, reversals) beside its tick positions, then the cut it names.
Named again in Plan 0140's window (2026-12-13), with the owner's direction: "we need to ease and
smooth the surface that it crawls": the cut is in the surface mover's path over voxel steps (an
eased, smoothed support surface), not only in the drawn pose's blend.
**Pick up:** after the batch of Plans 0136, 0137, 0139 and 0140 (the owner's pause), as its own plan.

## The spider's mover tick costs twice the guess (attributed, 2026-12-17)

Read 2026-11-18 (`docs/nfr.md` section 8): 64 spiders cost 2.84 ms a tick on the showcase (+3.07 ms
frame CPU vs +1.5 guessed). Attributed by [the deep code audit](../reviews/2026-12-17-deep-audit.md)
(section 1.4.4): `SurfaceMover::tick` lacks `CharacterController`'s `Boxes` scratch cache (running
192 to 448 heap `Vec<SolidBox>` collections + `store.get()` lock cycles a tick) and re-runs
`solid_gradient` (`2,197` voxels) even when stationary or in the same voxel; `Walkers::step`
(`placed.rs:586-595`) runs 128 14-part pose evaluations before `Some(_) => continue` drops them;
and `DisplayPose` inverts two `PartXform` matrices to re-extract `Quat`s already in `PartFrame.q`.
**Pick up:** taken by Unit B (`Boxes` cache, stationary/voxel gradient cache, early `continue` in
`Walkers::step`, direct `PartFrame` blend).
## Pathfinding over the coarse grid and the walkable map

Parked 2026-11-18 (Plan 0079: a seeded wander, no pathfinding). The engine has the movers,
`probe_ahead`, the coarse grid and the per-brick walkable map (0.8 m cells); a creature that goes
somewhere needs a path over them. **What it takes:** a search over the walkable cells (for a
crawler, over faces: the gradient and the contact normals say which are climbable), integer costs
so the server's path is the same on every platform, a string-pull to waypoints the mover's heading
can follow, invalidation when an edit changes a cell (M3's region notifications), a budget per
tick. A plan and an ADR (the graph: cells, faces or both). **Pick up when** the first consumer
asks for a creature that hunts or flees.

## Hundreds or thousands of entities

Parked 2026-11-16 (owner): "minecraft can have thousands of entities." Today `MAX_ENTITIES` 64, `MAX_ENTITY_PARTS` 512; the
cost is the trace (64 walkers +3.4 to 4.4 ms on the RTX, +32 to 34 on the Radeon). The owner's
direction: trace only the near ones, merge the crowded ones (distance tiers, clusters
re-voxelised together, shadow rays on the near tier only; the server's query stays exact). On
the CPU side a per-chunk entity list and an LRU of models in the pool. **Thousands** means
rasterised entities, which reverses ADR-0050: an ADR and a spike. **Pick up:** when a consumer
needs more than 64 on screen.

## The built-in walker and its scripted circle go, now the tester archive ships the library

Parked 2026-11-18 (Plan 0079's Decision 5); re-read 2026-12-15. `apps/flythrough/src/entities/walker.rs`
and `Walkers::walk_pose` (its `f32` circle) exist only for a run with no entities library. The
tester archive is no longer one: `scripts/package-tester.sh` packs `assets/entities/` (the
release workflow greps `flythrough --library` for the spider). **Still owed:** the removal itself. `library::builtin`,
the circle and the `with_walker` rows go, and the tests that stand on the built-in walker move
to the library's `walker` rig: `grep -rn "with_walker\|walker::\|Pick::Builtin\|Source::Builtin\|walk_pose" apps crates`
names the sites, too many files for a release chore. **Pick up:** its own chore, any time; what
is left to decide is what a run with no library folder does (refuse `--entities`, or place
nothing and say so).
