//! Per-tick [`Host`] implementation (`TickHost`) and support/broadcast helpers extracted from
//! `server.rs` (ADR-0007, ADR-0137).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use svet_world::log::BodyHit;
use svet_world::{
    BRICK_EDGE, CellCoord, CoarseGrid, Dynamics, EditError, Fixed3, Hit, MaterialId, Op, OpLog,
    OpResult, PrefabRegistry, Region, ShearFailure, SupportSettings, VoxelCoord, World,
    WorldWriter,
};

use crate::channel::Channel;
use crate::logic::Host;
use crate::message::{Message, encode_applied, encode_refused};
use crate::world_host::WorldView;

/// The support query's configuration: its parameters and the explicit anchors, ascending.
#[derive(Clone, Debug)]
pub(super) struct Support {
    pub(super) params: SupportSettings,
    pub(super) anchors: Vec<CellCoord>,
}

impl Default for Support {
    fn default() -> Self {
        Self {
            params: SupportSettings::DEFAULT,
            anchors: Vec::new(),
        }
    }
}

/// The host a logic sees during [`crate::Logic::init`] and [`crate::Logic::tick`].
pub(super) struct TickHost<'a> {
    pub(super) writer: &'a mut WorldWriter,
    pub(super) prefabs: &'a PrefabRegistry,
    pub(super) coarse: &'a mut CoarseGrid,
    pub(super) coarse_voxel_arrays_read: &'a mut u64,
    pub(super) support: &'a Support,
    pub(super) dynamics: Option<&'a mut (dyn Dynamics + 'static)>,
    pub(super) ops: &'a mut OpLog,
    pub(super) clients: &'a [Box<dyn Channel + Send + Sync>],
    pub(super) next_seq: &'a AtomicU32,
    pub(super) tick: u64,
    pub(super) applied: u32,
    pub(super) refused: u32,
    pub(super) seq_spent: bool,
}

impl TickHost<'_> {
    /// Whether the op log takes an entry under `seq`: it ascends past the last one. It does
    /// not once the seq counter has wrapped, which is recorded in `seq_spent` so the caller
    /// reports it (`Server::tick` panics, `Server::resimulate` returns `ResimError::SeqSpace`)
    /// instead of the log's own assertion firing mid-tick.
    pub(super) fn takes(&mut self, seq: u32) -> bool {
        let fits = self.ops.entries().last().is_none_or(|e| seq > e.seq());
        self.seq_spent |= !fits;
        fits
    }

    /// Applies `op` under `seq`, keeps the coarse grid current, logs the op when it applied,
    /// and announces the outcome.
    pub(super) fn apply_seq(&mut self, seq: u32, op: Op) -> Result<OpResult, EditError> {
        let dyn_ref = self.dynamics.as_deref_mut();
        let result = op.apply_with_dynamics(self.writer, self.prefabs, dyn_ref);
        match &result {
            Ok(r) => {
                let (_, stats) = self
                    .coarse
                    .update_with_stats(self.writer.world(), &r.edit_result());
                *self.coarse_voxel_arrays_read += stats.voxel_arrays_read;
                self.applied += 1;
            }
            Err(_) => self.refused += 1,
        }
        if !self.clients.is_empty() {
            let bytes = match &result {
                Ok(r) => encode_applied(self.tick, seq, &op, r),
                Err(e) => encode_refused(self.tick, seq, &op, e),
            };
            send_all(self.clients, bytes);
        }
        if result.is_ok() && self.takes(seq) {
            self.ops.record(self.tick, seq, op);
        }
        result
    }

    fn view(&self) -> WorldView<'_> {
        WorldView::new(
            self.writer.world(),
            Some((
                self.coarse,
                &self.support.params,
                &self.support.anchors,
                self.dynamics.is_some(),
            )),
        )
    }
}

impl Host for TickHost<'_> {
    fn apply(&mut self, op: Op) -> Result<OpResult, EditError> {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        self.apply_seq(seq, op)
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

    fn raycast_body(&self, origin: Fixed3, dir: [i64; 3], max: i64) -> Option<BodyHit> {
        self.raycast_body_with_steps(origin, dir, max).0
    }

    fn raycast_body_with_steps(
        &self,
        origin: Fixed3,
        dir: [i64; 3],
        max: i64,
    ) -> (Option<BodyHit>, u64) {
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
        self.view().unsupported_with_steps(changed).0
    }

    fn unsupported_with_steps(&self, changed: &[CellCoord]) -> (Vec<Region>, u64) {
        self.view().unsupported_with_steps(changed)
    }

    fn overstressed(&self, changed: &[CellCoord]) -> Vec<ShearFailure> {
        self.view().overstressed_with_steps(changed).0
    }

    fn overstressed_with_steps(&self, changed: &[CellCoord]) -> (Vec<ShearFailure>, u64) {
        self.view().overstressed_with_steps(changed)
    }
}

/// The most cells one edit within `world`'s limits can change: its voxel bounds span at most
/// `edit_axis_max` voxels per axis, so at most `edit_axis_max / BRICK_EDGE + 1` cells per axis
/// (129³ = 2 146 689 at the defaults).
pub fn max_changed_cells(world: &World) -> u64 {
    let per_axis = u64::from(world.limits().edit_axis_max / BRICK_EDGE.unsigned_abs()) + 1;
    per_axis.saturating_mul(per_axis).saturating_mul(per_axis)
}

pub(super) fn broadcast(clients: &[Box<dyn Channel + Send + Sync>], msg: &Message) {
    if clients.is_empty() {
        return;
    }
    send_all(clients, msg.encode());
}

/// One encode, shared: every client's queue holds the same allocation.
pub(super) fn send_all(clients: &[Box<dyn Channel + Send + Sync>], bytes: Vec<u8>) {
    let bytes: Arc<[u8]> = bytes.into();
    for c in clients {
        c.send(Arc::clone(&bytes));
    }
}
