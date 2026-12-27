//! [`WorldHost`]: a [`Host`] straight on a world's writer, answering every query from its
//! world, so a logic can be driven without a server. The queries live in [`WorldView`], which
//! the server's tick host answers through too.

use svet_world::{
    Anchors, CellCoord, CoarseGrid, Dynamics, EditError, Fixed3, Hit, MaterialId, Op, OpResult,
    PrefabRegistry, Region, ShearFailure, StressSettings, SupportSettings, VoxelCoord, World,
    WorldWriter, find_overstressed_with_stats, find_unsupported_with_stats,
};

use crate::logic::Host;
use crate::server::max_changed_cells;

/// What the support query reads besides the world: the coarse grid, the parameters and the
/// explicit anchors.
#[derive(Clone, Copy, Debug)]
struct SupportView<'a> {
    grid: &'a CoarseGrid,
    params: &'a SupportSettings,
    anchors: &'a [CellCoord],
    /// When true (a `Dynamics` handler supporting split-brick `Op::Detach` is attached),
    /// `unsupported` falls back to bit-parallel voxel 6-connectivity when coarse brick
    /// connectivity misses a severed piece across partial bricks.
    voxel_fallback: bool,
}

/// The read side of a host on a world: the queries, from the world, the support view and the
/// prefabs. [`WorldHost`] answers through one, and so does the server's tick host.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WorldView<'a> {
    world: &'a World,
    support: Option<SupportView<'a>>,
}

impl<'a> WorldView<'a> {
    /// The queries on `world`, the support query on `support` when given.
    pub(crate) fn new(
        world: &'a World,
        support: Option<(&'a CoarseGrid, &'a SupportSettings, &'a [CellCoord], bool)>,
    ) -> Self {
        Self {
            world,
            support: support.map(|(grid, params, anchors, voxel_fallback)| SupportView {
                grid,
                params,
                anchors,
                voxel_fallback,
            }),
        }
    }

    pub(crate) fn material_at(&self, v: VoxelCoord) -> Option<MaterialId> {
        self.world.material_at(v)
    }

    /// A ray the world refuses as out of range reads as no hit.
    pub(crate) fn raycast(&self, origin: Fixed3, dir: [i64; 3], max: i64) -> Option<Hit> {
        self.world.raycast(origin, dir, max).ok().flatten()
    }

    pub(crate) fn raycast_with_steps(
        &self,
        origin: Fixed3,
        dir: [i64; 3],
        max: i64,
    ) -> (Option<Hit>, u64) {
        self.world
            .raycast_with_stats(origin, dir, max)
            .unwrap_or((None, 0))
    }

    /// A box the world refuses as out of range reads as an empty count.
    pub(crate) fn count_in_box(&self, lo: VoxelCoord, hi: VoxelCoord) -> Vec<(MaterialId, u64)> {
        self.world.count_in_box(lo, hi).unwrap_or_default()
    }

    /// No regions and 0 steps without a support view. A `changed` list longer than one
    /// in-range edit can change (see [`max_changed_cells`]) reads as no regions, and the query
    /// does not run.
    pub(crate) fn unsupported_with_steps(&self, changed: &[CellCoord]) -> (Vec<Region>, u64) {
        let Some(s) = self.support else {
            return (Vec::new(), 0);
        };
        if changed.len() as u64 > max_changed_cells(self.world) {
            return (Vec::new(), 0);
        }
        let anchors = Anchors {
            explicit: s.anchors,
        };
        if s.voxel_fallback {
            s.params
                .find_unsupported_or_disconnected_with_stats(self.world, s.grid, &anchors, changed)
        } else {
            find_unsupported_with_stats(self.world, s.grid, s.params, &anchors, changed)
        }
    }

    /// Overloaded cantilever abutments and partial-brick voxel hinges triggered by editing
    /// `changed` (`svet_world::find_overstressed_with_stats`, ADR-0139).
    pub(crate) fn overstressed_with_steps(
        &self,
        changed: &[CellCoord],
    ) -> (Vec<ShearFailure>, u64) {
        let Some(s) = self.support else {
            return (Vec::new(), 0);
        };
        if changed.len() as u64 > max_changed_cells(self.world) {
            return (Vec::new(), 0);
        }
        let anchors = Anchors {
            explicit: s.anchors,
        };
        let stress = StressSettings {
            support: *s.params,
            ..StressSettings::DEFAULT
        };
        find_overstressed_with_stats(self.world, s.grid, &stress, &anchors, changed)
    }
}

/// A [`Host`] on a world's writer. `apply` applies the op through the writer with the host's
/// prefabs (none unless [`WorldHost::with_prefabs`]) and keeps no log and no grid current. The
/// support query runs only with [`WorldHost::with_support`]; without it `unsupported` reads no
/// regions.
pub struct WorldHost<'a> {
    writer: &'a mut WorldWriter,
    prefabs: Option<&'a PrefabRegistry>,
    support: Option<SupportView<'a>>,
    dynamics: Option<&'a mut dyn Dynamics>,
}

impl std::fmt::Debug for WorldHost<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorldHost")
            .field("writer", &self.writer)
            .field("has_prefabs", &self.prefabs.is_some())
            .field("has_support", &self.support.is_some())
            .field("has_dynamics", &self.dynamics.is_some())
            .finish()
    }
}

impl<'a> WorldHost<'a> {
    /// A host on `writer`'s world with no prefabs and no support query.
    pub fn new(writer: &'a mut WorldWriter) -> Self {
        Self {
            writer,
            prefabs: None,
            support: None,
            dynamics: None,
        }
    }

    /// The same host, delegating rigid-body ops (`SpawnBody`, `Detach`, `BodyStep`, `Settle`)
    /// to `dynamics`.
    pub fn with_dynamics(self, dynamics: &'a mut dyn Dynamics) -> Self {
        Self {
            dynamics: Some(dynamics),
            ..self
        }
    }

    /// The same host, applying `Stamp` ops from `prefabs`.
    pub fn with_prefabs(self, prefabs: &'a PrefabRegistry) -> Self {
        Self {
            prefabs: Some(prefabs),
            ..self
        }
    }

    /// The same host, answering the support query from `grid` with `params` and the explicit
    /// `anchors`. The grid is read as it stands: the caller keeps it current.
    pub fn with_support(
        self,
        grid: &'a CoarseGrid,
        params: &'a SupportSettings,
        anchors: &'a [CellCoord],
    ) -> Self {
        let voxel_fallback = self.dynamics.is_some();
        Self {
            support: Some(SupportView {
                grid,
                params,
                anchors,
                voxel_fallback,
            }),
            ..self
        }
    }

    /// The world this host answers from.
    pub fn world(&self) -> &World {
        self.writer.world()
    }

    fn view(&self) -> WorldView<'_> {
        let support = self.support.map(|s| SupportView {
            voxel_fallback: self.dynamics.is_some(),
            ..s
        });
        WorldView {
            world: self.writer.world(),
            support,
        }
    }
}

impl Host for WorldHost<'_> {
    fn apply(&mut self, op: Op) -> Result<OpResult, EditError> {
        let empty = PrefabRegistry::new();
        let prefabs = self.prefabs.unwrap_or(&empty);
        let dyn_ref = self.dynamics.as_deref_mut();
        op.apply_with_dynamics(self.writer, prefabs, dyn_ref)
    }

    fn material_at(&self, v: VoxelCoord) -> Option<MaterialId> {
        self.view().material_at(v)
    }

    fn raycast(&self, origin: Fixed3, dir: [i64; 3], max: i64) -> Option<Hit> {
        self.view().raycast(origin, dir, max)
    }

    fn raycast_with_steps(&self, origin: Fixed3, dir: [i64; 3], max: i64) -> (Option<Hit>, u64) {
        self.view().raycast_with_steps(origin, dir, max)
    }

    fn raycast_body(
        &self,
        origin: Fixed3,
        dir: [i64; 3],
        max: i64,
    ) -> Option<svet_world::log::BodyHit> {
        self.raycast_body_with_steps(origin, dir, max).0
    }

    fn raycast_body_with_steps(
        &self,
        origin: Fixed3,
        dir: [i64; 3],
        max: i64,
    ) -> (Option<svet_world::log::BodyHit>, u64) {
        if self
            .writer
            .world()
            .limits()
            .check_ray(origin, dir, max)
            .is_err()
        {
            return (None, 0);
        }
        self.dynamics
            .as_deref()
            .map_or((None, 0), |d| d.raycast_body(origin, dir, max))
    }

    fn count_in_box(&self, lo: VoxelCoord, hi: VoxelCoord) -> Vec<(MaterialId, u64)> {
        self.view().count_in_box(lo, hi)
    }

    fn unsupported(&self, changed: &[CellCoord]) -> Vec<Region> {
        self.unsupported_with_steps(changed).0
    }

    fn unsupported_with_steps(&self, changed: &[CellCoord]) -> (Vec<Region>, u64) {
        self.view().unsupported_with_steps(changed)
    }

    fn overstressed(&self, changed: &[CellCoord]) -> Vec<ShearFailure> {
        self.overstressed_with_steps(changed).0
    }

    fn overstressed_with_steps(&self, changed: &[CellCoord]) -> (Vec<ShearFailure>, u64) {
        self.view().overstressed_with_steps(changed)
    }
}
