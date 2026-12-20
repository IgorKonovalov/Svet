//! Multi-body physics world: `BodyKind::{Prop, Debris}`, `128`-body sleeping `Debris` LRU
//! eviction, broadphase, persistent manifolds, connected-island sleeping and proxy snapshots
//! (ADR-0127).

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use svet_world::hash::Fnv1a;
use svet_world::{FIXED_ONE, Fixed3, MaterialTable, Prefab, VoxelCoord, World};

use crate::broadphase::{aabb_overlaps, find_pairs};
use crate::island::{evaluate_islands_and_sleep, wake_connected_aabbs};
use crate::manifold::{
    Manifold, WorldBox, generate_body_body_manifolds, generate_world_manifolds,
    warm_start_manifolds,
};
use crate::proxy::PropProxy;
use crate::shape::BodyShape;
use crate::solver::{
    RigidBody, SolverSettings, SolverStats, apply_gravity_and_damping, solve_manifolds,
};
use crate::{BodyId, BodyKind};

/// Maximum sleeping [`BodyKind::Debris`] bodies kept off-grid before the oldest sleeping
/// debris is queued for `Settle` back into `svet-world` (ADR-0127).
pub const MAX_SLEEPING_DEBRIS: usize = 128;

/// Multi-body deterministic fixed-point rigid-body world.
#[derive(Clone, Debug)]
pub struct BodyWorld {
    bodies: Vec<RigidBody>,
    aabbs: Vec<([i64; 3], [i64; 3])>,
    manifolds: Vec<Manifold>,
    settings: SolverSettings,
    next_id: u32,
    awake_count: usize,
    debris_lru: VecDeque<BodyId>,
    pending_settle: Vec<BodyId>,
    prefabs: BTreeMap<BodyId, Arc<Prefab>>,
}

impl Default for BodyWorld {
    fn default() -> Self {
        Self::new(SolverSettings::default())
    }
}

impl BodyWorld {
    /// Creates an empty physics world with `settings`.
    pub fn new(settings: SolverSettings) -> Self {
        Self {
            bodies: Vec::new(),
            aabbs: Vec::new(),
            manifolds: Vec::new(),
            settings,
            next_id: 1,
            awake_count: 0,
            debris_lru: VecDeque::new(),
            pending_settle: Vec::new(),
            prefabs: BTreeMap::new(),
        }
    }

    /// Current solver settings.
    pub fn settings(&self) -> &SolverSettings {
        &self.settings
    }

    /// Spawns a new rigid body from `prefab` at world COM position `pos` and `rot_q30`.
    /// Returns `None` if `prefab` has no non-air voxels.
    pub fn spawn(
        &mut self,
        kind: BodyKind,
        prefab: Arc<Prefab>,
        materials: &MaterialTable,
        pos: Fixed3,
        rot_q30: [i32; 4],
    ) -> Option<BodyId> {
        let id = BodyId(self.next_id);
        self.next_id = self.next_id.checked_add(1)?;
        self.spawn_with_id(
            id,
            kind,
            prefab,
            materials,
            (pos, rot_q30),
            (Fixed3([0; 3]), [0; 3]),
        )
        .then_some(id)
    }

    /// Spawns a body with an explicit `id`, `pose = (pos, rot_q30)` and `vel = (lin_vel, ang_vel)`
    /// (for replay and `Op::SpawnBody`). Returns `false` if `prefab` is empty or `id` exists.
    pub fn spawn_with_id(
        &mut self,
        id: BodyId,
        kind: BodyKind,
        prefab: Arc<Prefab>,
        materials: &MaterialTable,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> bool {
        if self.index_of(id).is_some() {
            return false;
        }
        let Some(shape) = BodyShape::from_prefab(&prefab, materials) else {
            return false;
        };
        let mut body = RigidBody::from_shape(id, kind, prefab.id(), &shape, pose.0, pose.1);
        body.lin_vel = vel.0;
        body.ang_vel = vel.1;
        let aabb = body.world_aabb();
        let insert_at = self.bodies.binary_search_by_key(&id, |b| b.id).unwrap_err();
        self.bodies.insert(insert_at, body);
        self.aabbs.insert(insert_at, aabb);
        self.prefabs.insert(id, prefab);
        self.next_id = self.next_id.max(id.0.saturating_add(1));
        self.awake_count += 1;
        true
    }

    /// Removes body `id`, returning it and its source prefab if present.
    pub fn remove(&mut self, id: BodyId) -> Option<(RigidBody, Arc<Prefab>)> {
        let idx = self.index_of(id)?;
        let body = self.bodies.remove(idx);
        self.aabbs.remove(idx);
        if !body.sleeping {
            self.awake_count = self.awake_count.saturating_sub(1);
        }
        self.debris_lru.retain(|&bid| bid != id);
        self.pending_settle.retain(|&bid| bid != id);
        self.manifolds
            .retain(|m| m.body_a != Some(id) && m.body_b != id);
        let prefab = self.prefabs.remove(&id)?;
        Some((body, prefab))
    }

    /// All bodies in ascending [`BodyId`] order.
    pub fn bodies(&self) -> &[RigidBody] {
        &self.bodies
    }

    /// Looks up body `id`.
    pub fn get(&self, id: BodyId) -> Option<&RigidBody> {
        self.index_of(id).map(|i| &self.bodies[i])
    }

    /// Mutable lookup of body `id`.
    pub fn get_mut(&mut self, id: BodyId) -> Option<&mut RigidBody> {
        self.index_of(id).map(|i| &mut self.bodies[i])
    }

    /// Source prefab backing body `id`.
    pub fn prefab_of(&self, id: BodyId) -> Option<&Arc<Prefab>> {
        self.prefabs.get(&id)
    }

    /// Active contact manifolds from the most recent tick.
    pub fn manifolds(&self) -> &[Manifold] {
        &self.manifolds
    }

    /// Sleeping [`BodyKind::Debris`] bodies currently tracked in the bounded LRU ring.
    pub fn sleeping_debris_count(&self) -> usize {
        self.debris_lru.len()
    }

    /// Sleeping [`BodyKind::Debris`] bodies evicted from the 128-body LRU ring and queued for
    /// `Settle`.
    pub fn pending_settle(&self) -> &[BodyId] {
        &self.pending_settle
    }

    /// Drains and returns the bodies queued for `Settle` in eviction order.
    pub fn take_pending_settle(&mut self) -> Vec<BodyId> {
        std::mem::take(&mut self.pending_settle)
    }

    /// Number of awake bodies.
    pub fn awake_count(&self) -> usize {
        self.awake_count
    }

    /// Wakes every body whose AABB overlaps the inclusive voxel edit box `[lo, hi]` (expanded by
    /// one voxel) and transitively wakes any sleeping stack supported on them.
    pub fn wake_region(&mut self, lo: VoxelCoord, hi: VoxelCoord) {
        let flo = lo.0.map(|v| i64::from(v) * FIXED_ONE - FIXED_ONE);
        let fhi = hi.0.map(|v| i64::from(v + 1) * FIXED_ONE + FIXED_ONE);
        self.wake_aabb_fixed(flo, fhi);
    }

    /// Wakes every body whose AABB overlaps `[lo, hi]` (`Fixed3`) and transitively wakes any
    /// sleeping bodies resting against them.
    pub fn wake_aabb_fixed(&mut self, lo: [i64; 3], hi: [i64; 3]) {
        let mut seeds = Vec::new();
        for (i, &(blo, bhi)) in self.aabbs.iter().enumerate() {
            if self.bodies[i].sleeping && aabb_overlaps(lo, hi, blo, bhi, 0) {
                seeds.push(i);
            }
        }
        if seeds.is_empty() {
            return;
        }
        wake_connected_aabbs(&mut self.bodies, &self.aabbs, &seeds);
        self.sync_awake_and_lru();
    }

    /// Forces body `id` awake (and any sleeping stack resting on it).
    pub fn wake_body(&mut self, id: BodyId) {
        let Some(idx) = self.index_of(id) else {
            return;
        };
        if !self.bodies[idx].sleeping {
            return;
        }
        wake_connected_aabbs(&mut self.bodies, &self.aabbs, &[idx]);
        self.sync_awake_and_lru();
    }

    /// Advances all awake bodies by one fixed-point physics tick against `world` and peer bodies.
    /// When every body is asleep, performs zero broadphase or contact work (`0` active islands,
    /// `0` contacts solved).
    pub fn step(&mut self, world: &World) -> SolverStats {
        if self.awake_count == 0 {
            return SolverStats::default();
        }

        // 1. Apply gravity/damping to awake bodies and refresh their cached AABBs.
        let mut rots = Vec::with_capacity(self.bodies.len());
        let mut active_bodies = 0usize;
        for (i, b) in self.bodies.iter_mut().enumerate() {
            if !b.sleeping {
                active_bodies += 1;
                apply_gravity_and_damping(b, &self.settings);
                self.aabbs[i] = b.world_aabb();
            }
            rots.push(b.rotation_matrix());
        }

        // 2. Broadphase pairs (ID-ordered; skips sleep-vs-sleep).
        let mut bp_pairs = Vec::new();
        find_pairs(&self.bodies, &self.aabbs, &mut bp_pairs);

        // 3. Narrowphase: body-body manifolds (waking sleeping bodies touched by awake ones)
        //    and world manifolds for awake bodies.
        let mut next_manifolds = Vec::new();
        let mut woke_any = false;
        let mut wake_seeds = Vec::new();
        for &(ia, ib) in &bp_pairs {
            let before = next_manifolds.len();
            generate_body_body_manifolds(
                &self.bodies[ia],
                &rots[ia],
                &self.bodies[ib],
                &rots[ib],
                &mut next_manifolds,
            );
            if next_manifolds.len() > before {
                if self.bodies[ia].sleeping {
                    wake_seeds.push(ia);
                    woke_any = true;
                }
                if self.bodies[ib].sleeping {
                    wake_seeds.push(ib);
                    woke_any = true;
                }
            }
        }
        if woke_any {
            wake_connected_aabbs(&mut self.bodies, &self.aabbs, &wake_seeds);
            for (i, b) in self.bodies.iter_mut().enumerate() {
                if !b.sleeping && wake_seeds.contains(&i) {
                    apply_gravity_and_damping(b, &self.settings);
                }
            }
            self.sync_awake_and_lru();
            active_bodies = self.awake_count;
            // Re-run body-body pairs for newly woken stack neighbors.
            bp_pairs.clear();
            find_pairs(&self.bodies, &self.aabbs, &mut bp_pairs);
            next_manifolds.clear();
            for &(ia, ib) in &bp_pairs {
                generate_body_body_manifolds(
                    &self.bodies[ia],
                    &rots[ia],
                    &self.bodies[ib],
                    &rots[ib],
                    &mut next_manifolds,
                );
            }
        }

        let mut world_scratch: Vec<WorldBox> = Vec::new();
        for (i, b) in self.bodies.iter().enumerate() {
            if b.sleeping {
                continue;
            }
            generate_world_manifolds(world, b, &rots[i], &mut world_scratch, &mut next_manifolds);
        }

        // Canonicalize manifold order for deterministic Sequential Impulses.
        next_manifolds.sort_by_key(|m| (m.body_a.map_or(0, |id| id.0), m.body_b.0, m.normal));
        warm_start_manifolds(&self.manifolds, &mut next_manifolds);

        let pairs: Vec<(Option<usize>, usize)> = next_manifolds
            .iter()
            .map(|m| {
                let ia = m.body_a.and_then(|id| self.index_of(id));
                let ib = self.index_of(m.body_b).expect("manifold body_b exists");
                (ia, ib)
            })
            .collect();

        // 4. Solve velocity + split-impulse position constraints and integrate poses.
        let contacts_solved = solve_manifolds(
            &mut self.bodies,
            &mut next_manifolds,
            &pairs,
            &self.settings,
        );

        // Refresh AABBs for awake bodies after pose integration.
        for (i, b) in self.bodies.iter().enumerate() {
            if !b.sleeping {
                self.aabbs[i] = b.world_aabb();
            }
        }

        // 5. Connected-island sleeping and 128-body Debris LRU eviction.
        let (active_islands, newly_slept) = evaluate_islands_and_sleep(
            &mut self.bodies,
            &mut self.aabbs,
            &next_manifolds,
            &pairs,
            &self.settings,
        );
        for id in newly_slept {
            if let Some(b) = self.get(id)
                && b.kind == BodyKind::Debris
            {
                self.debris_lru.retain(|&bid| bid != id);
                self.debris_lru.push_back(id);
            }
        }
        while self.debris_lru.len() > MAX_SLEEPING_DEBRIS {
            if let Some(evicted) = self.debris_lru.pop_front()
                && self
                    .get(evicted)
                    .is_some_and(|b| b.kind == BodyKind::Debris && b.sleeping)
            {
                self.pending_settle.push(evicted);
            }
        }
        self.sync_awake_and_lru();

        // Retain warm-start cache only for manifolds involving at least one awake body.
        next_manifolds.retain(|m| {
            let a_awake = m
                .body_a
                .and_then(|id| self.get(id))
                .is_some_and(|b| !b.sleeping);
            let b_awake = self.get(m.body_b).is_some_and(|b| !b.sleeping);
            a_awake || b_awake
        });
        self.manifolds = next_manifolds;

        SolverStats {
            active_bodies,
            active_islands,
            contacts_solved,
        }
    }

    /// Builds a [`PropProxy`] snapshot of all currently sleeping [`BodyKind::Prop`] bodies.
    pub fn prop_proxy(&self) -> PropProxy {
        PropProxy::from_bodies(&self.bodies)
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
        h.finish()
    }

    fn index_of(&self, id: BodyId) -> Option<usize> {
        self.bodies.binary_search_by_key(&id, |b| b.id).ok()
    }

    fn sync_awake_and_lru(&mut self) {
        self.awake_count = self.bodies.iter().filter(|b| !b.sleeping).count();
        let bodies = &self.bodies;
        self.debris_lru.retain(|&id| {
            bodies
                .binary_search_by_key(&id, |b| b.id)
                .ok()
                .is_some_and(|i| bodies[i].sleeping && bodies[i].kind == BodyKind::Debris)
        });
    }
}
