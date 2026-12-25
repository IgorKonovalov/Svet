//! Multi-body physics world: `BodyKind::{Prop, Debris}`, `128`-body sleeping `Debris` LRU
//! eviction, broadphase, persistent manifolds, connected-island sleeping and proxy snapshots
//! (ADR-0127).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, RwLock};

use svet_world::grow::SparseBricks;
use svet_world::hash::Fnv1a;
use svet_world::layout::{Brick, Chunk};
use svet_world::{
    AIR, BRICK_EDGE, BodyStepResult, CHUNK_EDGE, CellCoord, ChunkCoord, DetachResult, Dynamics,
    EditError, EditOp, FIXED_ONE, Field, Fixed3, MaterialId, MaterialTable, Mode, Prefab,
    PrefabRegistry, Rot, SettleResult, SpawnBodyResult, VoxelCoord, World, WorldWriter,
    center_of_voxel,
};

use crate::broadphase::{SleepX, aabb_overlaps, find_pairs_active};
use crate::island::{IslandScratch, evaluate_islands_active, wake_connected_aabbs};
use crate::manifold::{
    Manifold, WorldBox, generate_body_body_manifolds, generate_world_manifolds,
    warm_start_manifolds,
};
use crate::proxy::PropProxy;
use crate::shape::{
    BodyShape, Q30_SHIFT, QUAT_Q30_IDENTITY, normalize_quat_q30, rotate_q30, shr_round,
};
use crate::solver::{
    RigidBody, SolverScratch, SolverSettings, SolverStats, apply_gravity_and_damping,
    solve_manifolds_active,
};
use crate::{BodyId, BodyKind};

/// Maximum sleeping [`BodyKind::Debris`] bodies kept off-grid before the oldest sleeping
/// debris is queued for `Settle` back into `svet-world` (ADR-0127).
pub const MAX_SLEEPING_DEBRIS: usize = 128;

/// Maximum physics ticks accepted in a single `Op::BodyStep` call so untrusted callers cannot
/// stall a tick with `u16::MAX` steps.
const MAX_BODY_STEP_TICKS: u16 = 64;

/// Maximum per-axis voxel span of a spawned or detached rigid body (matching `.vox`
/// `MAX_MODEL_EDGE` and bounded below `WorldLimits::edit_axis_max`).
const MAX_BODY_AXIS: u32 = 256;
/// Maximum bounding-box voxel volume of a spawned or detached rigid body (`128^3`, matching
/// `4096` dense `8^3` cells) so sparse far-apart detach cells cannot force huge allocations.
const MAX_BODY_BBOX_VOXELS: u64 = 128 * 128 * 128;

/// Reusable per-tick scratch buffers so `BodyWorld::step` allocates nothing in steady state.
#[derive(Clone, Debug, Default)]
struct StepScratch {
    awake_order: Vec<usize>,
    bp_pairs: Vec<(usize, usize)>,
    next_manifolds: Vec<Manifold>,
    wake_seeds: Vec<usize>,
    world_boxes: Vec<WorldBox>,
    active_pairs: Vec<(Option<usize>, usize)>,
    solver: SolverScratch,
    island: IslandScratch,
}

/// Multi-body deterministic fixed-point rigid-body world.
#[derive(Clone, Debug)]
pub struct BodyWorld {
    bodies: Vec<RigidBody>,
    aabbs: Vec<([i64; 3], [i64; 3])>,
    manifolds: Vec<Manifold>,
    settings: SolverSettings,
    next_id: u32,
    awake_count: usize,
    /// Indices into `bodies` of all currently awake bodies, strictly ascending.
    awake_indices: Vec<usize>,
    /// Sleeping body X-intervals `(min_x, max_x, body_idx)`, sorted by `(min_x, id)`.
    sleep_x: Vec<SleepX>,
    /// Running prefix maximum of `sleep_x[k].1` for `O(log S)` broadphase interval pruning.
    sleep_prefix_max_x: Vec<i64>,
    /// Set whenever bodies are inserted, removed, woken, or put to sleep.
    sleep_dirty: bool,
    debris_lru: VecDeque<BodyId>,
    pending_settle: Vec<BodyId>,
    prefabs: BTreeMap<BodyId, Arc<Prefab>>,
    scratch: StepScratch,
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
            awake_indices: Vec::new(),
            sleep_x: Vec::new(),
            sleep_prefix_max_x: Vec::new(),
            sleep_dirty: false,
            debris_lru: VecDeque::new(),
            pending_settle: Vec::new(),
            prefabs: BTreeMap::new(),
            scratch: StepScratch::default(),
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
        self.spawn_with_shape(id, kind, prefab, &shape, pose, vel)
    }

    /// Inserts a body from a precomputed [`BodyShape`] without rebuilding its boxes/inertia.
    fn spawn_with_shape(
        &mut self,
        id: BodyId,
        kind: BodyKind,
        prefab: Arc<Prefab>,
        shape: &BodyShape,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> bool {
        if self.index_of(id).is_some() {
            return false;
        }
        let mut body = RigidBody::from_shape(id, kind, prefab.id(), shape, pose.0, pose.1);
        body.lin_vel = vel.0;
        body.ang_vel = vel.1;
        let aabb = body.world_aabb();
        let insert_at = self.bodies.binary_search_by_key(&id, |b| b.id).unwrap_err();
        self.bodies.insert(insert_at, body);
        self.aabbs.insert(insert_at, aabb);
        self.prefabs.insert(id, prefab);
        self.next_id = self.next_id.max(id.0.saturating_add(1));
        self.awake_count += 1;
        self.sleep_dirty = true;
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
        self.sleep_dirty = true;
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
        let fhi = hi.0.map(|v| (i64::from(v) + 1) * FIXED_ONE + FIXED_ONE);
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

    /// Rebuilds the cached awake index list and sleeping X-interval table whenever sleep state
    /// or body membership changed.
    fn rebuild_active_cache(&mut self) {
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

    /// Advances all awake bodies by one fixed-point physics tick against `world` and peer bodies.
    /// Scales `O(active)` alongside sleeping props and performs zero broadphase or contact work
    /// when every body is asleep (`0` active islands, `0` contacts solved).
    pub fn step(&mut self, world: &World) -> SolverStats {
        if self.awake_count == 0 {
            return SolverStats::default();
        }
        if self.sleep_dirty {
            self.rebuild_active_cache();
            if self.awake_indices.is_empty() {
                return SolverStats::default();
            }
        }

        // 1. Apply gravity/damping to awake bodies and refresh their cached AABBs.
        let mut active_bodies = self.awake_indices.len();
        for &i in &self.awake_indices {
            let b = &mut self.bodies[i];
            apply_gravity_and_damping(b, &self.settings);
            self.aabbs[i] = b.world_aabb();
        }

        // 2. Broadphase pairs (`O(A log A + A log S + K)`, ID-ordered; skips sleep-vs-sleep).
        find_pairs_active(
            &self.bodies,
            &self.aabbs,
            &self.awake_indices,
            &self.sleep_x,
            &self.sleep_prefix_max_x,
            &mut self.scratch.awake_order,
            &mut self.scratch.bp_pairs,
        );

        // 3. Narrowphase: body-body manifolds (waking sleeping bodies touched by awake ones)
        //    and world manifolds for awake bodies.
        self.scratch.next_manifolds.clear();
        self.scratch.wake_seeds.clear();
        for &(ia, ib) in &self.scratch.bp_pairs {
            let before = self.scratch.next_manifolds.len();
            generate_body_body_manifolds(
                &self.bodies[ia],
                &self.bodies[ia].rot_mat,
                &self.bodies[ib],
                &self.bodies[ib].rot_mat,
                &mut self.scratch.next_manifolds,
            );
            if self.scratch.next_manifolds.len() > before {
                if self.bodies[ia].sleeping {
                    self.scratch.wake_seeds.push(ia);
                }
                if self.bodies[ib].sleeping {
                    self.scratch.wake_seeds.push(ib);
                }
            }
        }
        if !self.scratch.wake_seeds.is_empty() {
            active_bodies = self.wake_and_regenerate_body_manifolds();
        }

        for &i in &self.awake_indices {
            let b = &self.bodies[i];
            generate_world_manifolds(
                world,
                b,
                &b.rot_mat,
                &mut self.scratch.world_boxes,
                &mut self.scratch.next_manifolds,
            );
        }

        // Canonicalize manifold order for deterministic Sequential Impulses.
        self.scratch
            .next_manifolds
            .sort_by_key(|m| (m.body_a.map_or(0, |id| id.0), m.body_b.0, m.normal));
        warm_start_manifolds(&self.manifolds, &mut self.scratch.next_manifolds);

        self.scratch.active_pairs.clear();
        for m in &self.scratch.next_manifolds {
            let slot_a = m.body_a.and_then(|id| {
                self.awake_indices
                    .binary_search_by_key(&id, |&bi| self.bodies[bi].id)
                    .ok()
            });
            let slot_b = self
                .awake_indices
                .binary_search_by_key(&m.body_b, |&bi| self.bodies[bi].id)
                .expect("manifold body_b is awake");
            self.scratch.active_pairs.push((slot_a, slot_b));
        }

        // 4. Solve velocity + split-impulse position constraints and integrate poses (`O(active)`).
        let contacts_solved = solve_manifolds_active(
            &mut self.bodies,
            &self.awake_indices,
            &mut self.scratch.next_manifolds,
            &self.scratch.active_pairs,
            &self.settings,
            &mut self.scratch.solver,
        );

        // Refresh AABBs for awake bodies after pose integration.
        for &i in &self.awake_indices {
            self.aabbs[i] = self.bodies[i].world_aabb();
        }

        // 5. Connected-island sleeping (`O(active)`) and 128-body Debris LRU eviction.
        let active_islands = evaluate_islands_active(
            &mut self.bodies,
            &mut self.aabbs,
            &self.awake_indices,
            &self.scratch.next_manifolds,
            &self.scratch.active_pairs,
            &self.settings,
            &mut self.scratch.island,
        );
        if !self.scratch.island.newly_slept.is_empty() {
            self.record_newly_slept_debris();
        }

        // Retain warm-start cache only for manifolds involving at least one awake body.
        let bodies = &self.bodies;
        self.scratch.next_manifolds.retain(|m| {
            let a_awake = m.body_a.is_some_and(|id| {
                bodies
                    .binary_search_by_key(&id, |b| b.id)
                    .ok()
                    .is_some_and(|i| !bodies[i].sleeping)
            });
            let b_awake = bodies
                .binary_search_by_key(&m.body_b, |b| b.id)
                .ok()
                .is_some_and(|i| !bodies[i].sleeping);
            a_awake || b_awake
        });
        std::mem::swap(&mut self.manifolds, &mut self.scratch.next_manifolds);

        SolverStats {
            active_bodies,
            active_islands,
            contacts_solved,
        }
    }

    /// Transitively wakes sleeping stacks hit by awake bodies, applies gravity to newly woken
    /// bodies, and regenerates body-body manifolds for the expanded awake set.
    fn wake_and_regenerate_body_manifolds(&mut self) -> usize {
        let was_sleeping: Vec<bool> = self.bodies.iter().map(|b| b.sleeping).collect();
        wake_connected_aabbs(&mut self.bodies, &self.aabbs, &self.scratch.wake_seeds);
        for (i, b) in self.bodies.iter_mut().enumerate() {
            if was_sleeping[i] && !b.sleeping {
                apply_gravity_and_damping(b, &self.settings);
            }
        }
        self.sync_awake_and_lru();
        self.rebuild_active_cache();
        find_pairs_active(
            &self.bodies,
            &self.aabbs,
            &self.awake_indices,
            &self.sleep_x,
            &self.sleep_prefix_max_x,
            &mut self.scratch.awake_order,
            &mut self.scratch.bp_pairs,
        );
        self.scratch.next_manifolds.clear();
        for &(ia, ib) in &self.scratch.bp_pairs {
            generate_body_body_manifolds(
                &self.bodies[ia],
                &self.bodies[ia].rot_mat,
                &self.bodies[ib],
                &self.bodies[ib].rot_mat,
                &mut self.scratch.next_manifolds,
            );
        }
        self.awake_indices.len()
    }

    /// Pushes newly slept `Debris` bodies onto the bounded 128-body LRU ring and queues excess
    /// entries for `Settle`.
    fn record_newly_slept_debris(&mut self) {
        for i in 0..self.scratch.island.newly_slept.len() {
            let id = self.scratch.island.newly_slept[i];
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
        h.finish()
    }

    fn index_of(&self, id: BodyId) -> Option<usize> {
        self.bodies.binary_search_by_key(&id, |b| b.id).ok()
    }

    fn sync_awake_and_lru(&mut self) {
        self.awake_count = self.bodies.iter().filter(|b| !b.sleeping).count();
        self.sleep_dirty = true;
        let bodies = &self.bodies;
        self.debris_lru.retain(|&id| {
            bodies
                .binary_search_by_key(&id, |b| b.id)
                .ok()
                .is_some_and(|i| bodies[i].sleeping && bodies[i].kind == BodyKind::Debris)
        });
    }
}

/// Decodes wire `kind` (`0 = Prop`, `1 = Debris`) into [`BodyKind`].
fn decode_body_kind(kind: u8) -> Result<BodyKind, EditError> {
    match kind {
        0 => Ok(BodyKind::Prop),
        1 => Ok(BodyKind::Debris),
        _ => Err(EditError::OutOfRange { what: Field::Coord }),
    }
}

/// Counts non-air written voxels in `prefab`, sorted ascending by material, visiting only
/// written bricks/voxels.
fn prefab_voxel_counts(prefab: &Prefab) -> Vec<(MaterialId, u32)> {
    let mut map: BTreeMap<MaterialId, u32> = BTreeMap::new();
    prefab.for_each_written(|_, m| {
        if m != AIR {
            *map.entry(m).or_insert(0) += 1;
        }
    });
    map.into_iter().collect()
}

/// Rotated inclusive world voxel bounds of `prefab` placed at `(pos, rot, com_local)`.
fn settled_voxel_bounds(
    prefab: &Prefab,
    pos: Fixed3,
    rot: &crate::shape::Mat3Q30,
    com_local: [i64; 3],
) -> ([i32; 3], [i32; 3]) {
    let sz = prefab.size().map(|s| i64::from(s) * FIXED_ONE);
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for mask in 0..8usize {
        let local = [
            if mask & 1 == 0 { 0 } else { sz[0] } - com_local[0],
            if mask & 2 == 0 { 0 } else { sz[1] } - com_local[1],
            if mask & 4 == 0 { 0 } else { sz[2] } - com_local[2],
        ];
        let r = rotate_q30(rot, local);
        for k in 0..3 {
            let w = pos.0[k] + r[k];
            lo[k] = lo[k].min(w);
            hi[k] = hi[k].max(w);
        }
    }
    let vlo = lo.map(|v| v.div_euclid(FIXED_ONE) as i32);
    let vhi = hi.map(|v| (v - 1).div_euclid(FIXED_ONE).max(v.div_euclid(FIXED_ONE)) as i32);
    (vlo, vhi)
}

/// Resamples `prefab` at posed `(pos, rot, com_local)` onto resident air voxels in `[vlo..=vhi]`,
/// locking each resident chunk once rather than per voxel.
fn bake_air_clipped(
    world: &World,
    prefab: &Prefab,
    pos: Fixed3,
    rot: &crate::shape::Mat3Q30,
    com_local: [i64; 3],
    vlo: [i32; 3],
    vhi: [i32; 3],
) -> (Option<Prefab>, BTreeMap<MaterialId, u32>) {
    let size = [0, 1, 2].map(|k| (vhi[k] - vlo[k] + 1) as u32);
    let mut placed: BTreeMap<MaterialId, u32> = BTreeMap::new();
    let mut cells = SparseBricks::new(vlo, size);
    let clo = vlo.map(|v| v.div_euclid(CHUNK_EDGE));
    let chi = vhi.map(|v| v.div_euclid(CHUNK_EDGE));
    for cz in clo[2]..=chi[2] {
        for cy in clo[1]..=chi[1] {
            for cx in clo[0]..=chi[0] {
                let cc = ChunkCoord([cx, cy, cz]);
                let Some(chunk_arc) = world.store().get(cc) else {
                    continue;
                };
                let chunk = chunk_arc.read().unwrap_or_else(|e| e.into_inner());
                let cmin = [cx * CHUNK_EDGE, cy * CHUNK_EDGE, cz * CHUNK_EDGE];
                let x0 = vlo[0].max(cmin[0]);
                let x1 = vhi[0].min(cmin[0] + CHUNK_EDGE - 1);
                let y0 = vlo[1].max(cmin[1]);
                let y1 = vhi[1].min(cmin[1] + CHUNK_EDGE - 1);
                let z0 = vlo[2].max(cmin[2]);
                let z1 = vhi[2].min(cmin[2] + CHUNK_EDGE - 1);
                for vz in z0..=z1 {
                    for vy in y0..=y1 {
                        for vx in x0..=x1 {
                            let v = VoxelCoord([vx, vy, vz]);
                            if chunk.brick(v.brick_slot()).get(v.index_in_brick()) != AIR {
                                continue;
                            }
                            let p = center_of_voxel(v);
                            let rel = [p.0[0] - pos.0[0], p.0[1] - pos.0[1], p.0[2] - pos.0[2]];
                            // Transform world offset into prefab local coordinates via R^T.
                            let loc = [0, 1, 2].map(|c| {
                                let dot = i128::from(rot[0][c]) * i128::from(rel[0])
                                    + i128::from(rot[1][c]) * i128::from(rel[1])
                                    + i128::from(rot[2][c]) * i128::from(rel[2]);
                                com_local[c] + shr_round(dot, Q30_SHIFT) as i64
                            });
                            let l = loc.map(|x| x.div_euclid(FIXED_ONE) as i32);
                            if let Some(m) = prefab.get(l).filter(|&m| m != AIR) {
                                *placed.entry(m).or_insert(0) += 1;
                                cells.set([vx, vy, vz], m);
                            }
                        }
                    }
                }
            }
        }
    }
    if placed.is_empty() {
        (None, placed)
    } else {
        (Some(cells.prefab(vlo, size)), placed)
    }
}

/// Small chunk handle cache avoiding repeated `ChunkStore::get` lock acquisitions inside
/// [`retain_isolated_component_if_split`].
struct ChunkHandleCache<'a> {
    world: &'a World,
    chunks: BTreeMap<ChunkCoord, Option<Arc<RwLock<Chunk>>>>,
}

impl<'a> ChunkHandleCache<'a> {
    fn new(world: &'a World) -> Self {
        Self {
            world,
            chunks: BTreeMap::new(),
        }
    }

    fn material_at(&mut self, v: VoxelCoord) -> Option<MaterialId> {
        let cc = v.chunk();
        let entry = self
            .chunks
            .entry(cc)
            .or_insert_with(|| self.world.store().get(cc));
        let arc = entry.as_ref()?;
        let guard = arc.read().unwrap_or_else(|e| e.into_inner());
        Some(guard.brick(v.brick_slot()).get(v.index_in_brick()))
    }
}

const FACE_DIRS: [[i32; 3]; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];

/// When `cells` straddles a voxel-level cut inside a brick, restricts `voxels` to the largest
/// 6-connected floating component isolated from external solid/unknown/indestructible/extent
/// anchors so anchored rock sharing a split boundary brick is never ripped out. When all voxels
/// are isolated or all are externally connected, leaves `voxels` unchanged.
fn retain_isolated_component_if_split(
    world: &World,
    materials: &MaterialTable,
    cell_set: &BTreeSet<CellCoord>,
    voxels: &mut BTreeMap<[i32; 3], MaterialId>,
) {
    let extent = world.extent();
    let extent_faces = (!extent.is_empty()).then(|| {
        (
            extent.min.0.map(|v| v * CHUNK_EDGE),
            extent.max.0.map(|v| v * CHUNK_EDGE - 1),
        )
    });
    let mut cache = ChunkHandleCache::new(world);
    let mut anchored: BTreeSet<[i32; 3]> = BTreeSet::new();
    let mut bfs: VecDeque<[i32; 3]> = VecDeque::new();
    for &p in voxels.keys() {
        let on_extent =
            extent_faces.is_some_and(|(elo, ehi)| (0..3).any(|k| p[k] == elo[k] || p[k] == ehi[k]));
        let is_anchor = on_extent
            || FACE_DIRS.iter().any(|&[dx, dy, dz]| {
                let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                if voxels.contains_key(&q) {
                    return false;
                }
                let qc = CellCoord(q.map(|v| v.div_euclid(BRICK_EDGE)));
                if cell_set.contains(&qc) {
                    cache
                        .material_at(VoxelCoord(q))
                        .is_some_and(|m| materials.is_indestructible(m))
                } else {
                    match cache.material_at(VoxelCoord(q)) {
                        Some(m) => m != AIR && !materials.is_liquid(m),
                        None => extent.is_empty() || extent.contains(VoxelCoord(q).chunk()),
                    }
                }
            });
        if is_anchor && anchored.insert(p) {
            bfs.push_back(p);
        }
    }
    while let Some(p) = bfs.pop_front() {
        for &[dx, dy, dz] in &FACE_DIRS {
            let q = [p[0] + dx, p[1] + dy, p[2] + dz];
            if voxels.contains_key(&q) && anchored.insert(q) {
                bfs.push_back(q);
            }
        }
    }
    if anchored.is_empty() || anchored.len() == voxels.len() {
        return;
    }
    let mut visited: BTreeSet<[i32; 3]> = BTreeSet::new();
    let mut best: Vec<[i32; 3]> = Vec::new();
    let mut best_min = [i32::MAX; 3];
    for &start in voxels.keys() {
        if anchored.contains(&start) || !visited.insert(start) {
            continue;
        }
        let mut comp = vec![start];
        let mut comp_min = start;
        let mut head = 0usize;
        while head < comp.len() {
            let p = comp[head];
            head += 1;
            for &[dx, dy, dz] in &FACE_DIRS {
                let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                if !anchored.contains(&q) && voxels.contains_key(&q) && visited.insert(q) {
                    comp_min = comp_min.min(q);
                    comp.push(q);
                }
            }
        }
        if comp.len() > best.len() || (comp.len() == best.len() && comp_min < best_min) {
            best = comp;
            best_min = comp_min;
        }
    }
    let keep: BTreeSet<[i32; 3]> = best.into_iter().collect();
    voxels.retain(|p, _| keep.contains(p));
}

/// Greedily decomposes a subset of voxels inside one `8^3` brick (`base..base+8`) into disjoint
/// half-open axis-aligned boxes so split-brick detachment leaves anchored voxels untouched.
fn greedy_cell_boxes(base: [i32; 3], pts: &[[i32; 3]]) -> Vec<([i32; 3], [i32; 3])> {
    let mut grid = [[[false; 8]; 8]; 8];
    for &p in pts {
        grid[(p[2] - base[2]) as usize][(p[1] - base[1]) as usize][(p[0] - base[0]) as usize] =
            true;
    }
    let mut out = Vec::new();
    for z in 0..8usize {
        for y in 0..8usize {
            for x in 0..8usize {
                if !grid[z][y][x] {
                    continue;
                }
                let mut x1 = x + 1;
                while x1 < 8 && grid[z][y][x1] {
                    x1 += 1;
                }
                let mut y1 = y + 1;
                while y1 < 8 && (x..x1).all(|gx| grid[z][y1][gx]) {
                    y1 += 1;
                }
                let mut z1 = z + 1;
                while z1 < 8 && (y..y1).all(|gy| (x..x1).all(|gx| grid[z1][gy][gx])) {
                    z1 += 1;
                }
                for plane in &mut grid[z..z1] {
                    for row in &mut plane[y..y1] {
                        row[x..x1].fill(false);
                    }
                }
                out.push((
                    [base[0] + x as i32, base[1] + y as i32, base[2] + z as i32],
                    [
                        base[0] + x1 as i32,
                        base[1] + y1 as i32,
                        base[2] + z1 as i32,
                    ],
                ));
            }
        }
    }
    out
}

type CarvedCells = (
    Vec<(MaterialId, u32)>,
    Vec<ChunkCoord>,
    Option<(VoxelCoord, VoxelCoord)>,
);

/// Carves the selected solid voxels out of `writer` using `Mode::Replace` (preserving `LIQUID`
/// voxels and any anchored voxels sharing a split boundary brick), returning
/// `(detached_counts, touched_chunks, aabb)`.
fn carve_detached_cells(
    writer: &mut WorldWriter,
    per_cell: BTreeMap<CellCoord, BTreeMap<MaterialId, Vec<[i32; 3]>>>,
    orig_cell_counts: &BTreeMap<CellCoord, usize>,
) -> Result<CarvedCells, EditError> {
    let mut detached_map: BTreeMap<MaterialId, u32> = BTreeMap::new();
    let mut touched_set: BTreeSet<ChunkCoord> = BTreeSet::new();
    let mut aabb: Option<(VoxelCoord, VoxelCoord)> = None;
    let mut apply_replace = |writer: &mut WorldWriter,
                             lo: [i32; 3],
                             hi: [i32; 3],
                             m: MaterialId|
     -> Result<(), EditError> {
        let lo_f = Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE));
        let hi_f = Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE));
        let res = writer.apply(&EditOp::box_(
            lo_f,
            hi_f,
            Mode::Replace { from: m, to: AIR },
        ))?;
        for (old_m, n) in res.changed_from {
            *detached_map.entry(old_m).or_insert(0) += n;
        }
        touched_set.extend(res.touched);
        if let Some((rlo, rhi)) = res.aabb {
            aabb = Some(match aabb {
                None => (rlo, rhi),
                Some((alo, ahi)) => (
                    VoxelCoord([0, 1, 2].map(|k| alo.0[k].min(rlo.0[k]))),
                    VoxelCoord([0, 1, 2].map(|k| ahi.0[k].max(rhi.0[k]))),
                ),
            });
        }
        Ok(())
    };

    for (cell, mat_map) in per_cell {
        let base = cell.min_voxel().0;
        let kept_in_cell: usize = mat_map.values().map(Vec::len).sum();
        let whole = kept_in_cell == orig_cell_counts.get(&cell).copied().unwrap_or(0);
        if whole {
            let hi = base.map(|v| v + BRICK_EDGE);
            for m in mat_map.into_keys() {
                apply_replace(writer, base, hi, m)?;
            }
        } else {
            for (m, pts) in mat_map {
                for (lo, hi) in greedy_cell_boxes(base, &pts) {
                    apply_replace(writer, lo, hi, m)?;
                }
            }
        }
    }
    Ok((
        detached_map.into_iter().collect(),
        touched_set.into_iter().collect(),
        aabb,
    ))
}

type DetachVoxels = (BTreeMap<[i32; 3], MaterialId>, BTreeMap<CellCoord, usize>);

/// Collects all detachable solid voxels across `uniq` by locking each resident chunk once.
fn collect_detach_voxels(
    world: &World,
    materials: &MaterialTable,
    uniq: &[CellCoord],
) -> Result<DetachVoxels, EditError> {
    let mut by_chunk: BTreeMap<ChunkCoord, Vec<(CellCoord, usize)>> = BTreeMap::new();
    for &cell in uniq {
        let (chunk, slot) = cell.split();
        by_chunk.entry(chunk).or_default().push((cell, slot));
    }
    let mut chunk_handles = Vec::with_capacity(by_chunk.len());
    for (cc, list) in by_chunk {
        let Some(handle) = world.store().get(cc) else {
            return Err(EditError::NotResident(cc));
        };
        chunk_handles.push((handle, list));
    }
    let mut voxels: BTreeMap<[i32; 3], MaterialId> = BTreeMap::new();
    let mut orig_cell_counts: BTreeMap<CellCoord, usize> = BTreeMap::new();
    for (handle, list) in chunk_handles {
        let chunk = handle.read().unwrap_or_else(|e| e.into_inner());
        for (cell, slot) in list {
            let base = cell.min_voxel().0;
            let mut count = 0usize;
            match chunk.brick(slot) {
                Brick::Uniform(m)
                    if *m == AIR || materials.is_indestructible(*m) || materials.is_liquid(*m) => {}
                Brick::Uniform(m) => {
                    let m = *m;
                    for dz in 0..8 {
                        for dy in 0..8 {
                            for dx in 0..8 {
                                voxels.insert([base[0] + dx, base[1] + dy, base[2] + dz], m);
                            }
                        }
                    }
                    count = 512;
                }
                full @ Brick::Full(_) => {
                    full.for_each_solid_in([0, 0, 0], [7, 7, 7], |i, m| {
                        if materials.is_indestructible(m) || materials.is_liquid(m) {
                            return;
                        }
                        let dx = (i & 7) as i32;
                        let dy = ((i >> 3) & 7) as i32;
                        let dz = (i >> 6) as i32;
                        voxels.insert([base[0] + dx, base[1] + dy, base[2] + dz], m);
                        count += 1;
                    });
                }
            }
            if count > 0 {
                orig_cell_counts.insert(cell, count);
            }
        }
    }
    Ok((voxels, orig_cell_counts))
}

impl Dynamics for BodyWorld {
    fn on_world_edit(&mut self, aabb: (VoxelCoord, VoxelCoord)) {
        self.wake_region(aabb.0, aabb.1);
    }

    fn spawn_body(
        &mut self,
        writer: &mut WorldWriter,
        prefabs: &PrefabRegistry,
        prefab: u64,
        kind: u8,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> Result<SpawnBodyResult, EditError> {
        let body_kind = decode_body_kind(kind)?;
        let limits = writer.world().limits();
        if pose
            .0
            .0
            .iter()
            .any(|v| v.unsigned_abs() > limits.coord_max.unsigned_abs())
        {
            return Err(EditError::OutOfRange { what: Field::Coord });
        }
        let p = prefabs
            .get(prefab)
            .ok_or(EditError::UnknownPrefab(prefab))?;
        let axis_cap = limits.edit_axis_max.min(MAX_BODY_AXIS);
        let size = p.size();
        let bbox_voxels = u64::from(size[0])
            .saturating_mul(u64::from(size[1]))
            .saturating_mul(u64::from(size[2]));
        if size.iter().any(|&s| s == 0 || s > axis_cap) || bbox_voxels > MAX_BODY_BBOX_VOXELS {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        let voxels = prefab_voxel_counts(p);
        if voxels.is_empty() {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        let rot_q30 = normalize_quat_q30(pose.1.map(i128::from));
        let max_lin = self.settings.max_linear_speed;
        let max_ang = self.settings.max_angular_speed;
        let lin_vel = Fixed3(vel.0.0.map(|v| v.clamp(-max_lin, max_lin)));
        let ang_vel = vel.1.map(|w| w.clamp(-max_ang, max_ang));
        let id = BodyId(self.next_id);
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(EditError::OutOfRange { what: Field::Coord })?;
        let ok = {
            let materials = writer.world().materials();
            self.spawn_with_id(
                id,
                body_kind,
                Arc::clone(p),
                &materials,
                (pose.0, rot_q30),
                (lin_vel, ang_vel),
            )
        };
        if !ok {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        Ok(SpawnBodyResult {
            body_id: id.0,
            voxels,
        })
    }

    fn detach(
        &mut self,
        writer: &mut WorldWriter,
        cells: &[CellCoord],
        kind: u8,
    ) -> Result<DetachResult, EditError> {
        let body_kind = decode_body_kind(kind)?;
        let limits = writer.world().limits();
        limits.check_region(cells.len())?;
        let coord_cap = limits.coord_max.unsigned_abs();
        let i32_cell_cap = (i32::MAX / BRICK_EDGE - 1) as u32;
        for &cell in cells {
            for c in cell.0 {
                if c.unsigned_abs() > i32_cell_cap {
                    return Err(EditError::OutOfRange { what: Field::Coord });
                }
                let lo_f = i64::from(c) * i64::from(BRICK_EDGE) * FIXED_ONE;
                let hi_f = (i64::from(c) + 1) * i64::from(BRICK_EDGE) * FIXED_ONE;
                if lo_f.unsigned_abs() > coord_cap || hi_f.unsigned_abs() > coord_cap {
                    return Err(EditError::OutOfRange { what: Field::Coord });
                }
            }
        }
        if cells.is_empty() {
            return Ok(DetachResult::default());
        }
        let mut uniq: Vec<CellCoord> = cells.to_vec();
        uniq.sort_unstable();
        uniq.dedup();
        let materials = writer.world().materials();
        let (mut voxels, orig_cell_counts) =
            collect_detach_voxels(writer.world(), &materials, &uniq)?;
        if voxels.is_empty() {
            return Ok(DetachResult::default());
        }
        let cell_set: BTreeSet<CellCoord> = uniq.iter().copied().collect();
        retain_isolated_component_if_split(writer.world(), &materials, &cell_set, &mut voxels);
        drop(materials);

        let mut vlo = [i32::MAX; 3];
        let mut vhi = [i32::MIN; 3];
        let mut per_cell: BTreeMap<CellCoord, BTreeMap<MaterialId, Vec<[i32; 3]>>> =
            BTreeMap::new();
        for (&p, &m) in &voxels {
            for k in 0..3 {
                vlo[k] = vlo[k].min(p[k]);
                vhi[k] = vhi[k].max(p[k]);
            }
            let cell = CellCoord(p.map(|v| v.div_euclid(BRICK_EDGE)));
            per_cell
                .entry(cell)
                .or_default()
                .entry(m)
                .or_default()
                .push(p);
        }
        let axis_cap = i64::from(limits.edit_axis_max.min(MAX_BODY_AXIS));
        let mut size = [0u32; 3];
        for k in 0..3 {
            let span = i64::from(vhi[k]) - i64::from(vlo[k]) + 1;
            if span <= 0 || span > axis_cap {
                return Err(EditError::OutOfRange {
                    what: Field::EditExtent,
                });
            }
            size[k] = span as u32;
        }
        let bbox_voxels = u64::from(size[0])
            .saturating_mul(u64::from(size[1]))
            .saturating_mul(u64::from(size[2]));
        if bbox_voxels > MAX_BODY_BBOX_VOXELS {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        let prefab = Arc::new(Prefab::from_fn(size, |[lx, ly, lz]| {
            let p = [vlo[0] + lx as i32, vlo[1] + ly as i32, vlo[2] + lz as i32];
            voxels.get(&p).copied()
        }));

        let (detached, touched, aabb) = carve_detached_cells(writer, per_cell, &orig_cell_counts)?;

        let id = {
            let materials = writer.world().materials();
            let shape =
                BodyShape::from_prefab(&prefab, &materials).ok_or(EditError::OutOfRange {
                    what: Field::EditExtent,
                })?;
            let pos = Fixed3([0, 1, 2].map(|k| i64::from(vlo[k]) * FIXED_ONE + shape.com_local[k]));
            let id = BodyId(self.next_id);
            self.next_id = self
                .next_id
                .checked_add(1)
                .ok_or(EditError::OutOfRange { what: Field::Coord })?;
            let ok = self.spawn_with_shape(
                id,
                body_kind,
                prefab,
                &shape,
                (pos, QUAT_Q30_IDENTITY),
                (Fixed3([0; 3]), [0; 3]),
            );
            if !ok {
                return Err(EditError::OutOfRange {
                    what: Field::EditExtent,
                });
            }
            id
        };
        if let Some((alo, ahi)) = aabb {
            self.wake_region(alo, ahi);
        }
        Ok(DetachResult {
            body_id: id.0,
            detached,
            touched,
            aabb,
        })
    }

    fn body_step(
        &mut self,
        writer: &mut WorldWriter,
        ticks: u16,
    ) -> Result<BodyStepResult, EditError> {
        if ticks > MAX_BODY_STEP_TICKS {
            return Err(EditError::OutOfRange { what: Field::Coord });
        }
        let mut last = SolverStats::default();
        for _ in 0..ticks.max(1) {
            last = self.step(writer.world());
        }
        Ok(BodyStepResult {
            active_bodies: last.active_bodies as u32,
            active_islands: last.active_islands as u32,
            contacts_solved: last.contacts_solved as u32,
            state_hash: self.state_hash(),
            pending_settle: self.pending_settle.iter().map(|id| id.0).collect(),
        })
    }

    fn settle(
        &mut self,
        writer: &mut WorldWriter,
        body_id: u32,
    ) -> Result<SettleResult, EditError> {
        let bid = BodyId(body_id);
        let (pos, rot, com_local, prefab) = {
            let b = self.get(bid).ok_or(EditError::UnknownBody(body_id))?;
            let p = self
                .prefabs
                .get(&bid)
                .ok_or(EditError::UnknownBody(body_id))?;
            (b.pos, b.rotation_matrix(), b.com_local, Arc::clone(p))
        };
        let orig_counts: BTreeMap<MaterialId, u32> =
            prefab_voxel_counts(&prefab).into_iter().collect();
        let (vlo, vhi) = settled_voxel_bounds(&prefab, pos, &rot, com_local);
        let (baked, placed_map) =
            bake_air_clipped(writer.world(), &prefab, pos, &rot, com_local, vlo, vhi);
        let (touched, aabb) = if let Some(baked) = baked {
            let res = writer.stamp(&baked, VoxelCoord(vlo), Rot::IDENTITY)?;
            (res.touched, res.aabb)
        } else {
            (Vec::new(), None)
        };

        let _ = self.remove(bid);
        if let Some((alo, ahi)) = aabb {
            self.wake_region(alo, ahi);
        }

        let mut all_mats: BTreeSet<MaterialId> = orig_counts.keys().copied().collect();
        all_mats.extend(placed_map.keys().copied());
        let mut gained = Vec::new();
        let mut lost = Vec::new();
        for m in all_mats {
            let orig = orig_counts.get(&m).copied().unwrap_or(0);
            let placed = placed_map.get(&m).copied().unwrap_or(0);
            if placed > orig {
                gained.push((m, placed - orig));
            } else if orig > placed {
                lost.push((m, orig - placed));
            }
        }

        Ok(SettleResult {
            body_id,
            placed: placed_map.into_iter().collect(),
            gained,
            lost,
            touched,
            aabb,
        })
    }
}
