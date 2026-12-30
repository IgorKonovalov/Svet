//! Reusable `PhysicsScratch` buffers, capacity diagnostics and read-only state hashing /
//! census queries on [`BodyWorld`] (ADR-0127, Plan 0219 Phase 1).

use std::collections::{BTreeMap, VecDeque};

use svet_world::MaterialId;
use svet_world::hash::Fnv1a;

use crate::BodyKind;
use crate::dynamics::prefab_voxel_counts;
use crate::island::IslandScratch;
use crate::manifold::Manifold;
use crate::manifold::world_boxes::NarrowphaseScratch;
use crate::proxy::PropProxy;
use crate::solver::SolverScratch;
use crate::world::BodyWorld;

/// Reusable per-tick working buffers on [`BodyWorld`] so steady colliding steps perform `0`
/// heap allocations after warm-up (Plan 0219).
#[derive(Debug, Default)]
pub(crate) struct PhysicsScratch {
    pub(crate) narrow: NarrowphaseScratch,
    pub(crate) awake_order: Vec<usize>,
    pub(crate) bp_pairs: Vec<(usize, usize)>,
    pub(crate) next_manifolds: Vec<Manifold>,
    pub(crate) wake_seeds: Vec<usize>,
    pub(crate) wake_queue: VecDeque<usize>,
    pub(crate) woke_mask: Vec<u64>,
    pub(crate) active_pairs: Vec<(Option<usize>, usize)>,
    pub(crate) solver: SolverScratch,
    pub(crate) island: IslandScratch,
}

impl Clone for PhysicsScratch {
    fn clone(&self) -> Self {
        Self {
            narrow: self.narrow.clone(),
            awake_order: Vec::with_capacity(self.awake_order.capacity()),
            bp_pairs: Vec::with_capacity(self.bp_pairs.capacity()),
            next_manifolds: Vec::with_capacity(self.next_manifolds.capacity()),
            wake_seeds: Vec::with_capacity(self.wake_seeds.capacity()),
            wake_queue: VecDeque::with_capacity(self.wake_queue.capacity()),
            woke_mask: Vec::with_capacity(self.woke_mask.capacity()),
            active_pairs: Vec::with_capacity(self.active_pairs.capacity()),
            solver: self.solver.clone(),
            island: self.island.clone(),
        }
    }
}

impl BodyWorld {
    /// Capacities of all reusable [`PhysicsScratch`] vectors, for `0`-growth integration tests.
    #[doc(hidden)]
    pub fn physics_scratch_capacities(&self) -> [usize; 16] {
        let n = self.scratch.narrow.capacities();
        [
            n[0],
            n[1],
            n[2],
            n[3],
            n[4],
            n[5],
            n[6],
            n[7],
            n[8],
            self.scratch.awake_order.capacity(),
            self.scratch.bp_pairs.capacity(),
            self.scratch.next_manifolds.capacity(),
            self.scratch.wake_seeds.capacity(),
            self.scratch.wake_queue.capacity(),
            self.scratch.woke_mask.capacity(),
            self.scratch.active_pairs.capacity(),
        ]
    }

    /// Total heap capacity in bytes currently retained inside [`PhysicsScratch`].
    #[doc(hidden)]
    pub fn physics_scratch_bytes(&self) -> usize {
        self.scratch.narrow.allocated_bytes()
            + self.scratch.awake_order.capacity() * size_of::<usize>()
            + self.scratch.bp_pairs.capacity() * size_of::<(usize, usize)>()
            + self.scratch.next_manifolds.capacity() * size_of::<Manifold>()
            + self.scratch.wake_seeds.capacity() * size_of::<usize>()
            + self.scratch.wake_queue.capacity() * size_of::<usize>()
            + self.scratch.woke_mask.capacity() * size_of::<u64>()
            + self.scratch.active_pairs.capacity() * size_of::<(Option<usize>, usize)>()
            + self.scratch.solver.allocated_bytes()
            + self.scratch.island.allocated_bytes()
    }

    /// Resets all [`PhysicsScratch`] buffers to `0` capacity, for equivalence tests comparing
    /// warm-reused scratch against cold per-tick scratch.
    #[doc(hidden)]
    pub fn reset_physics_scratch(&mut self) {
        let force = self.scratch.narrow.force_compound_path;
        self.scratch = PhysicsScratch::default();
        self.scratch.narrow.force_compound_path = force;
    }

    /// Forces 1-box bodies through the general multi-box narrowphase path, for equivalence tests.
    #[doc(hidden)]
    pub fn set_force_compound_narrowphase(&mut self, force: bool) {
        self.scratch.narrow.force_compound_path = force;
    }

    /// Builds a [`PropProxy`] snapshot of all currently sleeping [`BodyKind::Prop`] bodies.
    pub fn prop_proxy(&self) -> PropProxy {
        PropProxy::from_bodies(&self.bodies)
    }

    /// Total solid voxels carried across all live rigid bodies, keyed by material.
    pub fn voxel_census(&self) -> BTreeMap<MaterialId, u64> {
        let mut counts = BTreeMap::new();
        for p in self.prefabs.values() {
            for (m, n) in prefab_voxel_counts(p) {
                *counts.entry(m).or_insert(0) += u64::from(n);
            }
        }
        counts
    }

    /// Deterministic FNV-1a hash of the entire rigid-body state (bodies, poses, velocities,
    /// sleep flags, debris LRU and pending-settle queue).
    pub fn state_hash(&self) -> u64 {
        let mut h = Fnv1a::default();
        h.write(&(self.bodies.len() as u64).to_le_bytes());
        for b in &self.bodies {
            h.write(&b.id.0.to_le_bytes());
            h.write(&[match b.kind {
                BodyKind::Prop => 0,
                BodyKind::Debris => 1,
            }]);
            h.write(&b.prefab_id.to_le_bytes());
            for c in b.pos.0 {
                h.write(&c.to_le_bytes());
            }
            for q in b.rot_q30 {
                h.write(&q.to_le_bytes());
            }
            for v in b.lin_vel.0 {
                h.write(&v.to_le_bytes());
            }
            for w in b.ang_vel {
                h.write(&w.to_le_bytes());
            }
            h.write(&[u8::from(b.sleeping)]);
            h.write(&b.sleep_ticks.to_le_bytes());
        }
        h.write(&(self.debris_lru.len() as u64).to_le_bytes());
        for &id in &self.debris_lru {
            h.write(&id.0.to_le_bytes());
        }
        h.write(&(self.pending_settle.len() as u64).to_le_bytes());
        for &id in &self.pending_settle {
            h.write(&id.0.to_le_bytes());
        }
        if self
            .hydro
            .iter()
            .any(|hs| hs.in_liquid || hs.lin_rem_q8 != [0; 3] || hs.ang_rem_q8 != [0; 3])
        {
            h.write(&0x4859_4452_4f31_u64.to_le_bytes());
            for hs in &self.hydro {
                h.write(&[u8::from(hs.in_liquid), u8::from(hs.hydro_calm)]);
                for r in hs.lin_rem_q8 {
                    h.write(&r.to_le_bytes());
                }
                for r in hs.ang_rem_q8 {
                    h.write(&r.to_le_bytes());
                }
            }
        }
        if self.fracture_cooldown.iter().any(|&c| c > 0) {
            h.write(&0x4652_4143_5f43_4431_u64.to_le_bytes());
            for &c in &self.fracture_cooldown {
                h.write(&[c]);
            }
        }
        self.waves.hash_into(&mut h);
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use svet_world::Fixed3;

    use crate::carve::RubbleBurst;
    use crate::solver::SolverSettings;
    use crate::world::{BodyWorld, MAX_RUBBLE_BURSTS};

    #[test]
    fn rubble_bursts_capped_without_draining() {
        let mut bw = BodyWorld::new(SolverSettings::default());
        for i in 0..4200u32 {
            bw.push_rubble_burst(RubbleBurst {
                pos: Fixed3([0; 3]),
                base_vel: Fixed3([0; 3]),
                radius_fixed: 0,
                full_voxel: false,
                seed: i,
                counts: vec![(1, 1)],
            });
        }
        let drained = bw.drain_rubble_bursts();
        assert_eq!(drained.len(), MAX_RUBBLE_BURSTS);
        assert!(bw.drain_rubble_bursts().is_empty());
    }
}
