//! Reusable `PhysicsScratch` (including `ConstitutiveScratch`) buffers, capacity diagnostics,
//! capacity-preserving `Clone` and read-only state hashing / census queries on [`BodyWorld`]
//! (ADR-0127, ADR-0144, Plan 0219 Phases 1–2).

use std::collections::{BTreeMap, VecDeque};

use svet_world::hash::Fnv1a;
use svet_world::{Fixed3, MaterialId};

use crate::buckle::BuckleCandidate;
use crate::dynamics::prefab_voxel_counts;
use crate::island::IslandScratch;
use crate::manifold::Manifold;
use crate::manifold::world_boxes::NarrowphaseScratch;
use crate::proxy::PropProxy;
use crate::solver::SolverScratch;
use crate::world::BodyWorld;
use crate::{BodyId, BodyKind};

/// Flat world-crush manifold hit sorted by `((body_b, dir_key), manifold_idx)`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RawCrushHit {
    pub key: (BodyId, u8),
    pub manifold_idx: usize,
    pub j_m: i128,
    pub m_pos: [i128; 3],
    pub normal: [i64; 3],
}

/// Flat world-crush candidate referencing `crush_manifold_indices[idx_start..idx_end]`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FlatCrushCandidate {
    pub body_id: BodyId,
    pub idx_start: usize,
    pub idx_end: usize,
    pub pos: Fixed3,
    pub normal: [i64; 3],
    pub j_stop: i128,
}

/// Flat impact-fracture candidate (`0` `BTreeMap` node allocations).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FractureCandidate {
    pub body_id: BodyId,
    pub event_idx: usize,
    pub pos: Fixed3,
    pub normal: [i64; 3],
    pub normal_impulse: i64,
    pub threshold: i128,
}

/// Flat per-slender-body contact summary referencing `buckle_projs[proj_start..proj_end]`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FlatContactSummary {
    pub body_id: BodyId,
    pub total_jn: i128,
    pub overburden_jn: i128,
    pub pos_weighted: [i128; 3],
    pub contact_count: u32,
    pub proj_start: usize,
    pub proj_end: usize,
}

/// Reusable flat sorted scratch buffers replacing per-tick `BTreeMap` and `Vec` allocations
/// across `crush.rs`, `fracture.rs` and `buckle.rs` (Plan 0219 Phase 2).
#[derive(Debug, Default)]
pub(crate) struct ConstitutiveScratch {
    pub(crate) crush_hits: Vec<RawCrushHit>,
    pub(crate) crush_manifold_indices: Vec<usize>,
    pub(crate) crush_candidates: Vec<FlatCrushCandidate>,
    pub(crate) fracture_candidates: Vec<FractureCandidate>,
    pub(crate) buckle_contacts: Vec<FlatContactSummary>,
    pub(crate) buckle_projs: Vec<(BodyId, i64)>,
    pub(crate) buckle_candidates: Vec<BuckleCandidate>,
}

impl Clone for ConstitutiveScratch {
    fn clone(&self) -> Self {
        Self {
            crush_hits: Vec::with_capacity(self.crush_hits.capacity()),
            crush_manifold_indices: Vec::with_capacity(self.crush_manifold_indices.capacity()),
            crush_candidates: Vec::with_capacity(self.crush_candidates.capacity()),
            fracture_candidates: Vec::with_capacity(self.fracture_candidates.capacity()),
            buckle_contacts: Vec::with_capacity(self.buckle_contacts.capacity()),
            buckle_projs: Vec::with_capacity(self.buckle_projs.capacity()),
            buckle_candidates: Vec::with_capacity(self.buckle_candidates.capacity()),
        }
    }
}

impl ConstitutiveScratch {
    pub(crate) fn allocated_bytes(&self) -> usize {
        self.crush_hits.capacity() * size_of::<RawCrushHit>()
            + self.crush_manifold_indices.capacity() * size_of::<usize>()
            + self.crush_candidates.capacity() * size_of::<FlatCrushCandidate>()
            + self.fracture_candidates.capacity() * size_of::<FractureCandidate>()
            + self.buckle_contacts.capacity() * size_of::<FlatContactSummary>()
            + self.buckle_projs.capacity() * size_of::<(BodyId, i64)>()
            + self.buckle_candidates.capacity() * size_of::<BuckleCandidate>()
    }
}

/// Reusable per-tick working buffers on [`BodyWorld`] so steady colliding steps perform `0`
/// heap allocations after warm-up (Plan 0219).
#[derive(Debug, Default)]
pub(crate) struct PhysicsScratch {
    pub(crate) narrow: NarrowphaseScratch,
    pub(crate) constitutive: ConstitutiveScratch,
    pub(crate) awake_order: Vec<usize>,
    pub(crate) bp_pairs: Vec<(usize, usize)>,
    pub(crate) next_manifolds: Vec<Manifold>,
    pub(crate) wake_seeds: Vec<usize>,
    pub(crate) wake_queue: VecDeque<usize>,
    pub(crate) woke_mask: Vec<u64>,
    pub(crate) woken_indices: Vec<usize>,
    pub(crate) active_pairs: Vec<(Option<usize>, usize)>,
    pub(crate) solver: SolverScratch,
    pub(crate) island: IslandScratch,
    pub(crate) last_wake_candidates: usize,
    pub(crate) force_full_wake_rebuild: bool,
}

impl Clone for PhysicsScratch {
    fn clone(&self) -> Self {
        Self {
            narrow: self.narrow.clone(),
            constitutive: self.constitutive.clone(),
            awake_order: Vec::with_capacity(self.awake_order.capacity()),
            bp_pairs: Vec::with_capacity(self.bp_pairs.capacity()),
            next_manifolds: Vec::with_capacity(self.next_manifolds.capacity()),
            wake_seeds: Vec::with_capacity(self.wake_seeds.capacity()),
            wake_queue: VecDeque::with_capacity(self.wake_queue.capacity()),
            woke_mask: Vec::with_capacity(self.woke_mask.capacity()),
            woken_indices: Vec::with_capacity(self.woken_indices.capacity()),
            active_pairs: Vec::with_capacity(self.active_pairs.capacity()),
            solver: self.solver.clone(),
            island: self.island.clone(),
            last_wake_candidates: self.last_wake_candidates,
            force_full_wake_rebuild: self.force_full_wake_rebuild,
        }
    }
}

fn clone_preserving_capacity<T: Clone>(src: &Vec<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(src.capacity());
    out.extend_from_slice(src);
    out
}

impl Clone for BodyWorld {
    fn clone(&self) -> Self {
        Self {
            bodies: self.bodies.clone(),
            aabbs: self.aabbs.clone(),
            hydro: self.hydro.clone(),
            fracture_cooldown: self.fracture_cooldown.clone(),
            waves: self.waves.clone(),
            water_impulses: clone_preserving_capacity(&self.water_impulses),
            rubble_bursts: clone_preserving_capacity(&self.rubble_bursts),
            contact_events: clone_preserving_capacity(&self.contact_events),
            manifolds: clone_preserving_capacity(&self.manifolds),
            settings: self.settings,
            next_id: self.next_id,
            awake_count: self.awake_count,
            awake_indices: clone_preserving_capacity(&self.awake_indices),
            sleep_x: clone_preserving_capacity(&self.sleep_x),
            sleep_prefix_max_x: clone_preserving_capacity(&self.sleep_prefix_max_x),
            sleep_dirty: self.sleep_dirty,
            debris_lru: self.debris_lru.clone(),
            pending_settle: self.pending_settle.clone(),
            prefabs: self.prefabs.clone(),
            last_world_edit_aabb: self.last_world_edit_aabb,
            scratch: self.scratch.clone(),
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
            + self.scratch.constitutive.allocated_bytes()
            + self.scratch.awake_order.capacity() * size_of::<usize>()
            + self.scratch.bp_pairs.capacity() * size_of::<(usize, usize)>()
            + self.scratch.next_manifolds.capacity() * size_of::<Manifold>()
            + self.scratch.wake_seeds.capacity() * size_of::<usize>()
            + self.scratch.wake_queue.capacity() * size_of::<usize>()
            + self.scratch.woke_mask.capacity() * size_of::<u64>()
            + self.scratch.woken_indices.capacity() * size_of::<usize>()
            + self.scratch.active_pairs.capacity() * size_of::<(Option<usize>, usize)>()
            + self.scratch.solver.allocated_bytes()
            + self.scratch.island.allocated_bytes()
    }

    /// Resets all [`PhysicsScratch`] buffers to `0` capacity, for equivalence tests comparing
    /// warm-reused scratch against cold per-tick scratch.
    #[doc(hidden)]
    pub fn reset_physics_scratch(&mut self) {
        let force_compound = self.scratch.narrow.force_compound_path;
        let force_wake = self.scratch.force_full_wake_rebuild;
        self.scratch = PhysicsScratch::default();
        self.scratch.narrow.force_compound_path = force_compound;
        self.scratch.force_full_wake_rebuild = force_wake;
    }

    /// Forces 1-box bodies through the general multi-box narrowphase path, for equivalence tests.
    #[doc(hidden)]
    pub fn set_force_compound_narrowphase(&mut self, force: bool) {
        self.scratch.narrow.force_compound_path = force;
    }

    /// Forces full `bp_pairs` manifold regeneration on wake instead of incremental woken-pair
    /// manifold generation, for Phase 2 equivalence tests.
    #[doc(hidden)]
    pub fn set_force_full_wake_manifold_rebuild(&mut self, force: bool) {
        self.scratch.force_full_wake_rebuild = force;
    }

    /// Number of `sleep_x` interval candidates inspected by the most recent wake operation.
    #[doc(hidden)]
    pub fn last_wake_candidates_inspected(&self) -> usize {
        self.scratch.last_wake_candidates
    }

    /// Pre-sizes `PhysicsScratch` and ping-pong manifold storage proportionally to `awake` on
    /// warm-up so subsequent colliding ticks never cross power-of-two capacity boundaries.
    pub(crate) fn ensure_step_capacity(&mut self) {
        fn reserve_to<T>(v: &mut Vec<T>, min_cap: usize) {
            if v.capacity() < min_cap {
                v.reserve_exact(min_cap - v.len());
            }
        }
        let n_awake = self.awake_indices.len();
        if n_awake == 0 {
            return;
        }
        let has_compound = self
            .awake_indices
            .iter()
            .any(|&i| self.bodies[i].boxes.len() > 1);
        let manifold_cap = if has_compound {
            (n_awake * 29 / 8).max(24)
        } else {
            (n_awake * 2).max(24)
        };
        let pair_cap = if has_compound {
            (n_awake * 9 / 2).max(32)
        } else {
            (n_awake * 3).max(32)
        };
        let point_cap = if has_compound {
            (n_awake * 47 / 4).max(48)
        } else {
            (n_awake * 6).max(48)
        };

        reserve_to(&mut self.manifolds, manifold_cap);
        reserve_to(&mut self.scratch.next_manifolds, manifold_cap);
        reserve_to(&mut self.scratch.active_pairs, manifold_cap);
        reserve_to(&mut self.scratch.bp_pairs, pair_cap);
        reserve_to(&mut self.scratch.awake_order, n_awake);
        self.scratch
            .solver
            .ensure_capacity(n_awake, manifold_cap, point_cap);

        let ns = &mut self.scratch.narrow;
        reserve_to(&mut ns.world_boxes, 8);
        reserve_to(&mut ns.raw_world, 16);
        reserve_to(&mut ns.local_boxes, 8);
        reserve_to(&mut ns.obbs_a, 8);
        reserve_to(&mut ns.obbs_b, 8);
        reserve_to(&mut ns.groups, 8);
        reserve_to(&mut ns.tagged_pts, 16);
        reserve_to(&mut ns.group_pts, 16);
        reserve_to(&mut ns.unique_pts, 16);

        let cs = &mut self.scratch.constitutive;
        reserve_to(&mut cs.buckle_contacts, 8);
        reserve_to(&mut cs.buckle_projs, 64);
    }

    /// Rebuilds the cached awake index list and sleeping X-interval table whenever sleep state
    /// or body membership changed.
    pub(crate) fn rebuild_active_cache(&mut self) {
        self.awake_indices.clear();
        self.sleep_x.clear();
        for (i, b) in self.bodies.iter().enumerate() {
            if b.sleeping {
                let (lo, hi) = self.aabbs[i];
                self.sleep_x.push((lo[0], hi[0], i));
            } else {
                self.awake_indices.push(i);
            }
        }
        self.awake_count = self.awake_indices.len();
        self.sleep_x
            .sort_unstable_by_key(|&(min_x, _, i)| (min_x, self.bodies[i].id));
        self.sleep_prefix_max_x.clear();
        self.sleep_prefix_max_x.reserve(self.sleep_x.len());
        let mut running = i64::MIN;
        for &(_, max_x, _) in &self.sleep_x {
            running = running.max(max_x);
            self.sleep_prefix_max_x.push(running);
        }
        self.sleep_dirty = false;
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
