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
use crate::log::{OpLog, OpResult};
use crate::material::MaterialId;
use crate::prefab::{Prefab, PrefabRegistry, Rot};
use crate::{CellCoord, VoxelCoord, World};

/// The one writer of a world's voxels: every edit entry point, on `&mut self`. Made with its
/// [`Residency`] by [`World::into_writer`].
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

    /// Applies `op` and reports what changed: [`World::apply`]'s contract.
    pub fn apply(&mut self, op: &EditOp) -> Result<EditResult, EditError> {
        self.world.apply(op)
    }

    /// Writes `prefab` turned by `rot` with its minimum corner at `origin`: [`World::stamp`]'s
    /// contract.
    pub fn stamp(
        &mut self,
        prefab: &Prefab,
        origin: impl Into<VoxelCoord>,
        rot: Rot,
    ) -> Result<EditResult, EditError> {
        self.world.stamp(prefab, origin, rot)
    }

    /// Drops the region `cells` names: [`World::drop_region`]'s contract.
    pub fn drop_region(
        &mut self,
        cells: &[CellCoord],
        max_drop: i32,
    ) -> Result<DropResult, EditError> {
        self.world.drop_region(cells, max_drop)
    }

    /// Drops the region through the voxels that yield: [`World::drop_region_through`]'s
    /// contract.
    pub fn drop_region_through(
        &mut self,
        cells: &[CellCoord],
        max_drop: i32,
        yield_below: u16,
    ) -> Result<DropResult, EditError> {
        self.world.drop_region_through(cells, max_drop, yield_below)
    }

    /// Carves the region and piles a fraction of it as rubble: [`World::remove_region`]'s
    /// contract.
    pub fn remove_region(
        &mut self,
        cells: &[CellCoord],
        rubble: MaterialId,
        fraction: (u32, u32),
        max_depth: i32,
    ) -> Result<RemoveResult, EditError> {
        self.world.remove_region(cells, rubble, fraction, max_depth)
    }

    /// Piles `count` rubble voxels over the cells' columns: [`World::pile_rubble`]'s contract.
    pub fn pile_rubble(
        &mut self,
        cells: &[CellCoord],
        rubble: MaterialId,
        count: u32,
        max_depth: i32,
    ) -> Result<PileResult, EditError> {
        self.world.pile_rubble(cells, rubble, count, max_depth)
    }

    /// Applies the log's op entries in `seq` order: [`World::replay`]'s contract.
    pub fn replay(
        &mut self,
        log: &OpLog,
        prefabs: &PrefabRegistry,
    ) -> Vec<Result<OpResult, EditError>> {
        self.world.replay(log, prefabs)
    }
}

/// The decoded reference forms of the collapse ops, which the native paths are tested
/// against. Feature `bench-internals`.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
impl WorldWriter {
    /// [`World::drop_region_decoded`].
    pub fn drop_region_decoded(
        &mut self,
        cells: &[CellCoord],
        max_drop: i32,
    ) -> Result<DropResult, EditError> {
        self.world.drop_region_decoded(cells, max_drop)
    }

    /// [`World::drop_region_through_decoded`].
    pub fn drop_region_through_decoded(
        &mut self,
        cells: &[CellCoord],
        max_drop: i32,
        yield_below: u16,
    ) -> Result<DropResult, EditError> {
        self.world
            .drop_region_through_decoded(cells, max_drop, yield_below)
    }

    /// [`World::remove_region_decoded`].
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

    /// [`World::pile_rubble_decoded`].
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
