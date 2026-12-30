//! The world's one writer and its residency handle (ADR-0106).
//!
//! [`World::into_writer`] moves a world behind an `Arc` and hands back two handles to it, each
//! the only one of its kind: the [`WorldWriter`], which every edit goes through (an op, a stamp,
//! a collapse, a log's replay), and the [`Residency`], which the streamer inserts, evicts and
//! changes tiers through ([`crate::Streamer::poll`]; not [`crate::stream::Residency`], the radii it streams). Neither is `Clone`, and both take
//! `&mut self` to write, so the writes of one world are ordered by whoever owns the handles:
//! the edits by the op order of the writer's owner (ADR-0007's server), residency by the
//! owner's `poll` calls. Every reader holds the `Arc<World>` ([`WorldWriter::world`]) and
//! learns of the writes through its own [`crate::layout::ChangeCursor`].

use std::sync::Arc;

use crate::collapse::{DropResult, PileResult, RemoveResult};
use crate::edit::{EditError, EditOp, EditResult};
use crate::log::{Dynamics, LogFile, OpLog, OpResult};
use crate::material::{Material, MaterialId};
use crate::prefab::{Prefab, PrefabRegistry, Rot};
use crate::stamp::StampPolicy;
use crate::{CellCoord, VoxelCoord, World};

/// The one writer of a world's voxels: every edit entry point, on `&mut self`. Made with its
/// [`Residency`] by [`World::into_writer`].
///
/// ```
/// use svet_world::*;
/// let (mut writer, _residency) = World::new(&MaterialTable::new()).into_writer();
/// let world = std::sync::Arc::clone(writer.world());
/// let op = EditOp::sphere(Fixed3([0; 3]), FIXED_ONE, Mode::Carve);
/// // No chunk is resident: the op is refused and changes nothing.
/// assert!(writer.apply(&op).is_err());
/// assert_eq!(world.store().len(), 0);
/// ```
///
/// A reader cannot edit: the edit entry points are the writer's alone, and
/// [`ChunkStore::get`](crate::layout::ChunkStore::get) hands out a read-only [`crate::ChunkHandle`]
/// (ADR-0152), so neither applying an op on `&World` nor calling `.write()` on a fetched chunk
/// compiles.
///
/// ```compile_fail,E0624
/// use svet_world::*;
/// let (writer, _residency) = World::new(&MaterialTable::new()).into_writer();
/// let world: std::sync::Arc<World> = std::sync::Arc::clone(writer.world());
/// let op = EditOp::sphere(Fixed3([0; 3]), FIXED_ONE, Mode::Carve);
/// let _ = world.apply(&op);
/// ```
#[derive(Debug)]
pub struct WorldWriter {
    world: Arc<World>,
}

/// The one writer of a world's residency: the streamer's inserts, evictions and tier changes
/// go through it ([`crate::Streamer::poll`], [`crate::Streamer::wait_idle`]). Made with its
/// [`WorldWriter`] by [`World::into_writer`].
#[derive(Debug)]
pub struct Residency {
    world: Arc<World>,
}

impl World {
    /// Moves the world behind an `Arc` and returns its writer and its residency handle, the
    /// only ones it will have. Readers clone [`WorldWriter::world`].
    pub fn into_writer(self) -> (WorldWriter, Residency) {
        let world = Arc::new(self);
        (
            WorldWriter {
                world: Arc::clone(&world),
            },
            Residency { world },
        )
    }
}

impl Residency {
    /// The world this handle writes the residency of.
    pub fn world(&self) -> &Arc<World> {
        &self.world
    }
}

impl WorldWriter {
    /// The world this writer edits, for readers to share.
    pub fn world(&self) -> &Arc<World> {
        &self.world
    }

    /// Applies `op` and reports what changed. Fails, changing nothing, when a parameter of the
    /// shape lies outside the world's [`WorldLimits`](crate::WorldLimits)
    /// ([`EditError::OutOfRange`]: coordinates, radius, capsule length, or voxel bounds wider
    /// than `edit_axis_max`) or the shape reaches a chunk that is not resident.
    pub fn apply(&mut self, op: &EditOp) -> Result<EditResult, EditError> {
        self.world.apply(op)
    }

    /// Writes `prefab` turned by `rot`, with the rotated volume's minimum corner at `origin`,
    /// and reports what changed. Every masked voxel is written whatever the material flags.
    /// The resident chunks the box meets are written now and reported; the rest the prefab
    /// writes into are kept as one pending placement, written when the streamer inserts each
    /// (ADR-0066), and not reported.
    ///
    /// Refused with `OutOfRange`, changing nothing, under the world's limits like the other op
    /// kinds: `EditExtent` when the prefab spans more than `edit_axis_max` voxels on an axis
    /// (checked before it is turned; a turn permutes the axes), `Coord` when the rotated
    /// volume's minimum or maximum corner lies past `coord_max`.
    pub fn stamp(
        &mut self,
        prefab: &Prefab,
        origin: impl Into<VoxelCoord>,
        rot: Rot,
    ) -> Result<EditResult, EditError> {
        self.world.stamp(prefab, origin, rot)
    }

    /// [`WorldWriter::stamp`] with an explicit [`StampPolicy`] and an optional inclusive voxel
    /// sub-box `region` in the prefab's rotated local frame (ADR-0067).
    pub fn stamp_with(
        &mut self,
        prefab: &Prefab,
        origin: impl Into<VoxelCoord>,
        rot: Rot,
        policy: StampPolicy,
        region: Option<([i32; 3], [i32; 3])>,
    ) -> Result<EditResult, EditError> {
        self.world.stamp_with(prefab, origin, rot, policy, region)
    }

    /// Moves the solid voxels of `cells`' bricks straight down, as one rigid piece, by the
    /// smallest air gap under the region's columns, at most `max_drop`:
    /// [`WorldWriter::drop_region_through`] with a yield threshold of 0, which crushes nothing.
    ///
    /// Per voxel column of the footprint, the gap is the run of air below the column's lowest
    /// region voxel down to the first solid voxel, capped at `max_drop`. A column whose region
    /// voxels are split by a solid voxel outside the region is also scanned below each upper
    /// run, the region's own voxels counting as free (they move too), so no landed voxel ever
    /// overwrites a solid voxel outside the region. Every solid voxel moves, an `INDESTRUCTIBLE`
    /// one included: a rigid move destroys nothing. Fails with `NotResident`, changing nothing,
    /// when a cell's chunk, or a voxel a scan reaches, is not resident.
    ///
    /// The op moves every solid voxel of the named cells' bricks, including voxels that were
    /// not part of the region the caller had in mind. A caller dropping a piece tick by tick
    /// names its cells again on every call: after a drop by a multiple of `BRICK_EDGE` the
    /// piece's voxels lie in its cells shifted down by `dropped / BRICK_EDGE`; after any other
    /// drop they straddle two cell layers, and the caller re-derives the cells (for example from
    /// a [`crate::CoarseGrid`] updated with [`DropResult::edit_result`]).
    ///
    /// Refused with `OutOfRange { what: RegionCells }`, changing nothing, when `cells` holds
    /// more than the world's `region_cells_max`.
    pub fn drop_region(
        &mut self,
        cells: &[CellCoord],
        max_drop: i32,
    ) -> Result<DropResult, EditError> {
        self.world.drop_region(cells, max_drop)
    }

    /// [`WorldWriter::drop_region`] through the voxels that yield (ADR-0016): a solid voxel outside
    /// the region yields when its cell held fewer than `yield_below` solid voxels when the op
    /// started and its material is not `INDESTRUCTIBLE`.
    ///
    /// The gap scan passes through a yielding voxel as if it were air, and stops at a voxel of
    /// a cell at or above the threshold, at an `INDESTRUCTIBLE` voxel and at a chunk that is not
    /// resident, as [`WorldWriter::drop_region`] does. Once the drop `dropped` is known, every
    /// yielding voxel in the span a region run swept (in each column of the footprint, from
    /// each run's lowest voxel down by `dropped`) is crushed: it becomes air, or the landed
    /// region overwrites it. The crushed voxels are [`DropResult::crushed`], and `touched` and
    /// `aabb` include them. A drop crushes at most `dropped` voxels per run.
    ///
    /// `yield_below == 0` yields nothing and is exactly [`WorldWriter::drop_region`]. With
    /// `yield_below` equal to the support query's `solid_min`, the drop agrees with the query:
    /// a cell the query calls load-free does not stop it.
    pub fn drop_region_through(
        &mut self,
        cells: &[CellCoord],
        max_drop: i32,
        yield_below: u16,
    ) -> Result<DropResult, EditError> {
        self.world.drop_region_through(cells, max_drop, yield_below)
    }

    /// Carves every solid voxel of `cells`' bricks and piles a fraction of the carved volume as
    /// rubble of material `rubble`, column by column, on the first solid voxel below each.
    ///
    /// As `Mode::Carve` does, the carve spares voxels of an `INDESTRUCTIBLE` material: they stay
    /// in place, are not in `removed` and do not count toward a column's `n`, and they are solid
    /// to the rubble scan and the rubble run. The voxel columns of the footprint are taken in a
    /// fixed order (cell stacks ascending by `(cx, cy)`, then local `y`, then local `x`), and one
    /// integer accumulator runs across them: a column with `n` carved voxels adds
    /// `n * fraction.0`, takes `h` = the accumulator's whole multiples of `fraction.1`, and
    /// keeps the remainder for the next column (`h` is 0 when `fraction.1 == 0` or `rubble` is
    /// air). The region so piles `floor(N * fraction.0 / fraction.1)` voxels for `N` carved,
    /// less only what finds no ground or no air. The scan goes down from the column's lowest
    /// carved voxel through air to the first solid voxel within `max_depth`; `h` rubble voxels
    /// are written upward from it, fewer where the air above it (after the carve) runs out. A
    /// column with no solid voxel within `max_depth` loses its `h`; the remainder still
    /// carries. Fails with `NotResident`, changing nothing, when a cell's chunk, or a
    /// voxel a scan reaches, is not resident, and with `OutOfRange { what: RegionCells }`
    /// when `cells` holds more than the world's `region_cells_max`.
    pub fn remove_region(
        &mut self,
        cells: &[CellCoord],
        rubble: MaterialId,
        fraction: (u32, u32),
        max_depth: i32,
    ) -> Result<RemoveResult, EditError> {
        self.world.remove_region(cells, rubble, fraction, max_depth)
    }

    /// Spreads `count` rubble voxels of material `rubble` over the footprint columns of
    /// `cells`, on top of what the cells hold: [`WorldWriter::remove_region`]'s rubble stage without
    /// its carve.
    ///
    /// The `C` voxel columns of the footprint that hold a solid voxel of the named cells are
    /// taken in `remove_region`'s order (cell stacks ascending by `(cx, cy)`, then local `y`,
    /// then local `x`), each of weight 1 with the fraction `(count, C)`: one integer
    /// accumulator adds `count` per column and the column takes `h` = the accumulator's whole
    /// multiples of `C`, so the columns pile `count` voxels in all, less only what finds no
    /// ground or no air. Each column scans down from the top voxel of its stack's highest named
    /// cell, through air, to the first solid voxel within `max_depth`, and writes `h` rubble
    /// voxels upward into air from the voxel above it. A column with no solid voxel within
    /// `max_depth` loses its `h`; the remainder still carries. `count == 0`, or `rubble` air,
    /// places nothing. Fails with `NotResident`, changing nothing, when a cell's chunk, or a
    /// voxel a scan reaches, is not resident, and with `OutOfRange { what: RegionCells }` when
    /// `cells` holds more than the world's `region_cells_max`.
    pub fn pile_rubble(
        &mut self,
        cells: &[CellCoord],
        rubble: MaterialId,
        count: u32,
        max_depth: i32,
    ) -> Result<PileResult, EditError> {
        self.world.pile_rubble(cells, rubble, count, max_depth)
    }

    /// Appends `rows` to the world's material table up to [`MAX_MATERIALS`](crate::MAX_MATERIALS),
    /// assigning sequential [`MaterialId`]s without mutating existing rows (ADR-0125).
    /// Fails atomically with [`EditError::MaterialCapacity`] if `len + rows.len() > MAX_MATERIALS`.
    pub fn append_materials(&mut self, rows: &[Material]) -> Result<Vec<MaterialId>, EditError> {
        self.world.append_materials(rows)
    }

    /// Applies the log's op entries in `seq` order, resolving stamps in `prefabs`, and
    /// returns each result, in that order. Boundaries are skipped and have no result.
    pub fn replay(
        &mut self,
        log: &OpLog,
        prefabs: &PrefabRegistry,
    ) -> Vec<Result<OpResult, EditError>> {
        self.world.replay(log, prefabs)
    }

    /// [`WorldWriter::replay`] with a [`Dynamics`] handler attached so physics ops (`SpawnBody`,
    /// `Detach`, `BodyStep`, `Settle`) apply and world edits wake resting bodies.
    pub fn replay_with_dynamics(
        &mut self,
        log: &OpLog,
        prefabs: &PrefabRegistry,
        dynamics: &mut dyn Dynamics,
    ) -> Vec<Result<OpResult, EditError>> {
        let mut entries: Vec<(u32, &crate::log::Op)> = log
            .entries()
            .iter()
            .filter_map(|e| e.op().map(|op| (e.seq(), op)))
            .collect();
        entries.sort_by_key(|(seq, _)| *seq);
        let mut results = Vec::with_capacity(entries.len());
        for (_, op) in entries {
            results.push(op.apply_with_dynamics(self, prefabs, Some(dynamics)));
        }
        results
    }

    /// Appends `file.materials` to the world's material table, then replays `file.ops` against
    /// `file.prefabs` (ADR-0125). Fails before applying any op if appending the materials would
    /// exceed [`MAX_MATERIALS`](crate::MAX_MATERIALS).
    pub fn replay_file(
        &mut self,
        file: &LogFile,
    ) -> Result<Vec<Result<OpResult, EditError>>, EditError> {
        self.append_materials(&file.materials)?;
        Ok(self.replay(&file.ops, &file.prefabs))
    }

    /// Appends `file.materials` to the world's material table, then replays `file.ops` against
    /// `file.prefabs` with a [`Dynamics`] handler attached so physics ops apply and world edits
    /// wake resting bodies (ADR-0125, ADR-0127). Fails before applying any op if appending the
    /// materials would exceed [`MAX_MATERIALS`](crate::MAX_MATERIALS).
    pub fn replay_file_with_dynamics(
        &mut self,
        file: &LogFile,
        dynamics: &mut dyn Dynamics,
    ) -> Result<Vec<Result<OpResult, EditError>>, EditError> {
        self.append_materials(&file.materials)?;
        Ok(self.replay_with_dynamics(&file.ops, &file.prefabs, dynamics))
    }
}

/// The decoded reference forms of the collapse ops, which the native paths are tested
/// against. Feature `bench-internals`.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
impl WorldWriter {
    /// [`WorldWriter::apply`] and the row-span entries the op allocated: the rows inside its
    /// bounds of each brick row of its bounds that it reached (at most 64 per brick row), all
    /// of the bounds' for a sphere. For the span-allocation test.
    pub fn apply_counting_spans(&mut self, op: &EditOp) -> Result<(EditResult, usize), EditError> {
        self.world.apply_counting_spans(op)
    }

    /// [`WorldWriter::apply`], and every brick-edit that reaches the row write pushed onto
    /// `out` in op order: the brick before the op and its row spans. For the kernel bench.
    pub fn apply_capturing(
        &mut self,
        op: &EditOp,
        out: &mut Vec<crate::edit::CapturedBrickEdit>,
    ) -> Result<EditResult, EditError> {
        self.world.apply_capturing(op, out)
    }

    /// [`WorldWriter::drop_region`] composed over decoded voxels, written id by id: the
    /// reference the native path is tested against.
    pub fn drop_region_decoded(
        &mut self,
        cells: &[CellCoord],
        max_drop: i32,
    ) -> Result<DropResult, EditError> {
        self.world.drop_region_decoded(cells, max_drop)
    }

    /// [`WorldWriter::drop_region_through`] over decoded voxels.
    pub fn drop_region_through_decoded(
        &mut self,
        cells: &[CellCoord],
        max_drop: i32,
        yield_below: u16,
    ) -> Result<DropResult, EditError> {
        self.world
            .drop_region_through_decoded(cells, max_drop, yield_below)
    }

    /// [`WorldWriter::remove_region`] over decoded voxels.
    pub fn remove_region_decoded(
        &mut self,
        cells: &[CellCoord],
        rubble: MaterialId,
        fraction: (u32, u32),
        max_depth: i32,
    ) -> Result<RemoveResult, EditError> {
        self.world
            .remove_region_decoded(cells, rubble, fraction, max_depth)
    }

    /// [`WorldWriter::pile_rubble`] over decoded voxels.
    pub fn pile_rubble_decoded(
        &mut self,
        cells: &[CellCoord],
        rubble: MaterialId,
        count: u32,
        max_depth: i32,
    ) -> Result<PileResult, EditError> {
        self.world
            .pile_rubble_decoded(cells, rubble, count, max_depth)
    }
}

/// The edit bench's staged form. Feature `edit-stages`.
#[cfg(feature = "edit-stages")]
#[doc(hidden)]
impl WorldWriter {
    /// [`WorldWriter::apply`] with each stage's wall time added to `stages`.
    pub fn apply_staged(
        &mut self,
        op: &EditOp,
        stages: &mut crate::edit::EditStages,
    ) -> Result<EditResult, EditError> {
        self.world.apply_staged(op, stages)
    }
}
