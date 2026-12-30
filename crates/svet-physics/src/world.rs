//! Multi-body physics world: `BodyKind::{Prop, Debris}`, `128`-body sleeping `Debris` LRU
//! eviction, broadphase, persistent manifolds, connected-island sleeping and proxy snapshots
//! (ADR-0127).

pub(crate) mod scratch;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use svet_world::log::BodyHit;
use svet_world::persist::SpillError;
use svet_world::{
    ChunkCoord, FIXED_ONE, Fixed3, MaterialTable, Prefab, VoxelCoord, World, WorldWriter,
};

use crate::broadphase::{
    SleepX, aabb_overlaps, find_pairs_active, find_woken_pairs, sleep_x_window,
};
use crate::buckle::evaluate_buckling_and_overburden;
use crate::carve::RubbleBurst;
use crate::crush::{WorldCrushOutcome, evaluate_world_crushes};
use crate::fracture::{ContactEvent, MAX_CONTACT_EVENTS, evaluate_contacts_and_fracture};
use crate::hydro::{HydroBodyState, WaterImpulse, WavePacketRing, step_body_hydro};
use crate::island::{evaluate_islands_active, wake_connected_aabbs};
use crate::manifold::world_boxes::generate_world_manifolds_in_store;
use crate::manifold::{Manifold, generate_body_body_manifolds, warm_start_manifolds};
use crate::paging::{PagedProps, page_in_chunk_in_world, page_out_chunk_in_world};
use crate::raycast::raycast_bodies;
use crate::shape::BodyShape;
use crate::solver::{
    RigidBody, SolverSettings, SolverStats, apply_gravity_and_damping, solve_manifolds_active,
};
use crate::world::scratch::PhysicsScratch;
use crate::{BodyId, BodyKind};

/// Maximum sleeping [`BodyKind::Debris`] bodies kept off-grid before the oldest sleeping
/// debris is queued for `Settle` back into `svet-world` (ADR-0127).
pub const MAX_SLEEPING_DEBRIS: usize = 128;

/// Maximum physics ticks accepted in a single `Op::BodyStep` call so untrusted callers cannot
/// stall a tick with `u16::MAX` steps.
pub(crate) const MAX_BODY_STEP_TICKS: u16 = 64;

/// Maximum per-axis voxel span of a spawned or detached rigid body (`72.0 m` at `10 cm`,
/// bounded below `WorldLimits::edit_axis_max`) so `60 m` giant felled trees and Gothic spires
/// topple whole as one sparse rigid body without dense `w * d * h` allocations (ADR-0139).
pub(crate) const MAX_BODY_AXIS: u32 = 720;
/// Maximum non-empty `8^3` source cells detached into a single rigid body (`3072` sparse bricks).
pub(crate) const MAX_BODY_BRICKS: usize = 3072;
/// Maximum solid voxel count of a spawned or detached rigid body (`3072` full `8^3` bricks =
/// `1,572,864` solid voxels) so sparse `720`-axis giant trees and spires stay bounded in RAM/SAT.
pub(crate) const MAX_BODY_SOLID_VOXELS: usize = MAX_BODY_BRICKS * 512;

/// Maximum buffered [`RubbleBurst`]s kept before dropping new bursts when unread.
pub(crate) const MAX_RUBBLE_BURSTS: usize = 4096;

/// Multi-body deterministic fixed-point rigid-body world.
#[derive(Debug)]
pub struct BodyWorld {
    pub(crate) bodies: Vec<RigidBody>,
    pub(crate) aabbs: Vec<([i64; 3], [i64; 3])>,
    pub(crate) hydro: Vec<HydroBodyState>,
    pub(crate) fracture_cooldown: Vec<u8>,
    pub(crate) waves: WavePacketRing,
    pub(crate) water_impulses: Vec<WaterImpulse>,
    pub(crate) rubble_bursts: Vec<RubbleBurst>,
    pub(crate) contact_events: Vec<ContactEvent>,
    pub(crate) manifolds: Vec<Manifold>,
    pub(crate) settings: SolverSettings,
    pub(crate) next_id: u32,
    pub(crate) awake_count: usize,
    /// Indices into `bodies` of all currently awake bodies, strictly ascending.
    pub(crate) awake_indices: Vec<usize>,
    /// Sleeping body X-intervals `(min_x, max_x, body_idx)`, sorted by `(min_x, id)`.
    pub(crate) sleep_x: Vec<SleepX>,
    /// Running prefix maximum of `sleep_x[k].1` for `O(log S)` broadphase interval pruning.
    pub(crate) sleep_prefix_max_x: Vec<i64>,
    /// Set whenever bodies are inserted, removed, woken, or put to sleep.
    pub(crate) sleep_dirty: bool,
    pub(crate) debris_lru: VecDeque<BodyId>,
    pub(crate) pending_settle: Vec<BodyId>,
    pub(crate) prefabs: BTreeMap<BodyId, Arc<Prefab>>,
    /// Inclusive voxel bounds of the most recent world edit (`Dynamics::on_world_edit`), used as
    /// the deterministic hinge fulcrum when computing lateral toppling velocity on subsequent
    /// `Op::Detach` sub-bodies (ADR-0139).
    pub(crate) last_world_edit_aabb: Option<(VoxelCoord, VoxelCoord)>,
    pub(crate) scratch: PhysicsScratch,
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
            hydro: Vec::new(),
            fracture_cooldown: Vec::new(),
            waves: WavePacketRing::default(),
            water_impulses: Vec::new(),
            rubble_bursts: Vec::new(),
            contact_events: Vec::new(),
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
            last_world_edit_aabb: None,
            scratch: PhysicsScratch::default(),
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
    pub(crate) fn spawn_with_shape(
        &mut self,
        id: BodyId,
        kind: BodyKind,
        prefab: Arc<Prefab>,
        shape: &BodyShape,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> bool {
        let Err(insert_at) = self.bodies.binary_search_by_key(&id, |b| b.id) else {
            return false;
        };
        let mut body = RigidBody::from_shape(id, kind, prefab.id(), shape, pose.0, pose.1);
        body.lin_vel = vel.0;
        body.ang_vel = vel.1;
        let aabb = body.world_aabb();
        self.bodies.insert(insert_at, body);
        self.aabbs.insert(insert_at, aabb);
        self.hydro.insert(insert_at, HydroBodyState::default());
        self.fracture_cooldown.insert(insert_at, 0);
        self.prefabs.insert(id, prefab);
        self.next_id = self.next_id.max(id.0.saturating_add(1));
        self.awake_count += 1;
        self.sleep_dirty = true;
        true
    }

    /// Inserts a sleeping body directly (for `.vxp` sidecar prop paging restore) at zero solver
    /// cost, preserving its exact `Fixed3` + `Q30` pose.
    pub(crate) fn spawn_sleeping_with_shape(
        &mut self,
        id: BodyId,
        kind: BodyKind,
        prefab: Arc<Prefab>,
        shape: &BodyShape,
        pose: (Fixed3, [i32; 4]),
    ) -> bool {
        let Err(insert_at) = self.bodies.binary_search_by_key(&id, |b| b.id) else {
            return false;
        };
        let mut body = RigidBody::from_shape(id, kind, prefab.id(), shape, pose.0, pose.1);
        body.sleeping = true;
        body.sleep_ticks = self.settings.sleep_ticks;
        let aabb = body.world_aabb();
        self.bodies.insert(insert_at, body);
        self.aabbs.insert(insert_at, aabb);
        self.hydro.insert(insert_at, HydroBodyState::default());
        self.fracture_cooldown.insert(insert_at, 0);
        self.prefabs.insert(id, prefab);
        self.next_id = self.next_id.max(id.0.saturating_add(1));
        self.sync_awake_and_lru();
        true
    }

    /// Removes body `id`, returning it and its source prefab if present.
    pub fn remove(&mut self, id: BodyId) -> Option<(RigidBody, Arc<Prefab>)> {
        let idx = self.index_of(id)?;
        let body = self.bodies.remove(idx);
        self.aabbs.remove(idx);
        self.hydro.remove(idx);
        self.fracture_cooldown.remove(idx);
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

    /// Cached world AABBs parallel to [`Self::bodies`].
    pub(crate) fn aabbs(&self) -> &[([i64; 3], [i64; 3])] {
        &self.aabbs
    }

    /// Raycasts all off-grid rigid bodies along `origin + dir * t / 256`, `0 <= t <= max_t`
    /// (ADR-0137).
    pub fn raycast(&self, origin: Fixed3, dir: [i64; 3], max_t: i64) -> Option<BodyHit> {
        raycast_bodies(self, origin, dir, max_t).0
    }

    /// [`Self::raycast`] plus deterministic integer step count for Wasm fuel accounting.
    pub fn raycast_with_steps(
        &self,
        origin: Fixed3,
        dir: [i64; 3],
        max_t: i64,
    ) -> (Option<BodyHit>, u64) {
        raycast_bodies(self, origin, dir, max_t)
    }

    /// Pages out all sleeping [`BodyKind::Prop`] bodies hosted in `coord` into `paged` (`.vxp`
    /// sidecar) and queues sleeping [`BodyKind::Debris`] hosted in `coord` into
    /// [`Self::pending_settle`], returning `(paged_props_count, settle_debris_ids)` (ADR-0137).
    pub fn page_out_chunk(
        &mut self,
        coord: ChunkCoord,
        paged: &mut PagedProps,
    ) -> Result<(usize, Vec<BodyId>), SpillError> {
        page_out_chunk_in_world(self, coord, paged)
    }

    /// Restores any paged sleeping [`BodyKind::Prop`] bodies hosted in `coord` from `paged`
    /// back into this physics world with bit-identical pose and prefab (ADR-0137).
    pub fn page_in_chunk(
        &mut self,
        coord: ChunkCoord,
        materials: &MaterialTable,
        paged: &mut PagedProps,
    ) -> Result<usize, SpillError> {
        page_in_chunk_in_world(self, coord, materials, paged)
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

    /// Drains and returns non-authoritative surface splash and wake [`WaterImpulse`] events
    /// emitted since the previous drain (`+0` wire bytes, outside [`Self::state_hash`]).
    pub fn drain_water_impulses(&mut self) -> Vec<WaterImpulse> {
        std::mem::take(&mut self.water_impulses)
    }

    /// Drains and returns non-authoritative Tier 3 micro-rubble [`RubbleBurst`] events emitted
    /// by body carving or impact fracture since the previous drain (`+0` wire bytes, outside
    /// [`Self::state_hash`]; ADR-0137, ADR-0138).
    pub fn drain_rubble_bursts(&mut self) -> Vec<RubbleBurst> {
        std::mem::take(&mut self.rubble_bursts)
    }

    /// Drains and returns non-authoritative impact/slide [`ContactEvent`] records emitted during
    /// [`Self::step`] since the previous drain (`+0` wire bytes, outside [`Self::state_hash`];
    /// ADR-0137).
    pub fn drain_contact_events(&mut self) -> Vec<ContactEvent> {
        std::mem::take(&mut self.contact_events)
    }

    /// Appends one non-authoritative [`RubbleBurst`] to the per-tick sink.
    pub(crate) fn push_rubble_burst(&mut self, burst: RubbleBurst) {
        if self.rubble_bursts.len() < MAX_RUBBLE_BURSTS {
            self.rubble_bursts.push(burst);
        }
    }

    /// Appends one non-authoritative [`ContactEvent`], reserving `MAX_CONTACT_EVENTS` once so
    /// steady colliding steps never reallocate the telemetry buffer.
    pub(crate) fn push_contact_event(&mut self, ev: ContactEvent) {
        if self.contact_events.len() < MAX_CONTACT_EVENTS {
            if self.contact_events.capacity() < MAX_CONTACT_EVENTS {
                self.contact_events
                    .reserve_exact(MAX_CONTACT_EVENTS - self.contact_events.len());
            }
            self.contact_events.push(ev);
        }
    }

    /// Sets the fracture cooldown ticks for body `id`.
    pub(crate) fn set_fracture_cooldown(&mut self, id: BodyId, ticks: u8) {
        if let Some(idx) = self.index_of(id) {
            self.fracture_cooldown[idx] = ticks;
        }
    }

    /// Replaces body `id`'s shape, prefab, COM position and linear velocity in place, wakes it,
    /// clears stale manifolds and marks `sleep_dirty`.
    pub(crate) fn replace_body_in_place(
        &mut self,
        id: BodyId,
        prefab: Arc<Prefab>,
        shape: &BodyShape,
        pos: Fixed3,
        lin_vel: Fixed3,
    ) {
        let Some(idx) = self.index_of(id) else {
            return;
        };
        let b = &mut self.bodies[idx];
        b.pos = pos;
        b.lin_vel = lin_vel;
        b.boxes = shape.boxes.clone();
        b.com_local = shape.com_local;
        b.mass = shape.mass;
        b.inv_mass = shape.inv_mass;
        b.inv_inertia_local = shape.inv_inertia_local;
        b.bound_radius = shape.bound_radius;
        b.friction = shape.friction;
        b.restitution = shape.restitution;
        b.dominant_material = shape.dominant_material;
        b.prefab_id = prefab.id();
        b.fracture_strength = shape.fracture_strength;
        b.tensile_strength = shape.tensile_strength;
        b.hardness = shape.hardness;
        b.cross_section_voxels = shape.cross_section_voxels;
        b.solid_voxels = shape.solid_voxels;
        b.local_spans = shape.local_spans;
        b.sleeping = false;
        b.sleep_ticks = 0;
        self.aabbs[idx] = b.world_aabb();
        self.hydro[idx] = HydroBodyState::default();
        self.fracture_cooldown[idx] = 0;
        self.prefabs.insert(id, prefab);
        self.manifolds
            .retain(|m| m.body_a != Some(id) && m.body_b != id);
        self.debris_lru.retain(|&bid| bid != id);
        self.pending_settle.retain(|&bid| bid != id);
        self.sync_awake_and_lru();
    }

    /// Refunds post-fracture linear/angular velocity delta `(dv, d_ang)` onto body `id` after
    /// static world impact crushing (ADR-0139), waking it and refreshing its AABB.
    pub(crate) fn apply_crush_refund(&mut self, id: BodyId, dv: [i64; 3], d_ang: [i32; 3]) {
        let Some(idx) = self.index_of(id) else {
            return;
        };
        let max_lin = self.settings.max_linear_speed;
        let max_ang = self.settings.max_angular_speed;
        let b = &mut self.bodies[idx];
        for (k, &dvk) in dv.iter().enumerate() {
            b.lin_vel.0[k] = b.lin_vel.0[k].saturating_add(dvk).clamp(-max_lin, max_lin);
        }
        for (k, &dwk) in d_ang.iter().enumerate() {
            b.ang_vel[k] = b.ang_vel[k].saturating_add(dwk).clamp(-max_ang, max_ang);
        }
        b.sleeping = false;
        b.sleep_ticks = 0;
        self.aabbs[idx] = b.world_aabb();
        self.sleep_dirty = true;
    }

    /// Marks the sleeping interval cache dirty so the next step rebuilds it.
    pub(crate) fn mark_sleep_dirty(&mut self) {
        self.sleep_dirty = true;
    }

    #[cfg(test)]
    pub(crate) fn force_sleep_for_test(&mut self, id: BodyId) {
        if let Some(idx) = self.index_of(id) {
            self.bodies[idx].sleeping = true;
            self.bodies[idx].sleep_ticks = self.settings.sleep_ticks;
            self.bodies[idx].lin_vel = Fixed3([0; 3]);
            self.bodies[idx].ang_vel = [0; 3];
            self.sync_awake_and_lru();
            self.rebuild_active_cache();
        }
    }

    #[cfg(test)]
    pub(crate) fn is_sleep_dirty(&self) -> bool {
        self.sleep_dirty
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
    /// sleeping bodies resting against them via `sleep_x` / `sleep_prefix_max_x`.
    pub fn wake_aabb_fixed(&mut self, lo: [i64; 3], hi: [i64; 3]) {
        if self.sleep_dirty {
            self.rebuild_active_cache();
        }
        self.scratch.wake_seeds.clear();
        let mut inspected = 0usize;
        for &(_, smax_x, i) in sleep_x_window(&self.sleep_x, &self.sleep_prefix_max_x, lo[0], hi[0])
        {
            if smax_x < lo[0] || !self.bodies[i].sleeping {
                continue;
            }
            inspected += 1;
            let (blo, bhi) = self.aabbs[i];
            if aabb_overlaps(lo, hi, blo, bhi, 0) {
                self.scratch.wake_seeds.push(i);
            }
        }
        if self.scratch.wake_seeds.is_empty() {
            self.scratch.last_wake_candidates = inspected;
            return;
        }
        self.scratch.last_wake_candidates = inspected + self.run_indexed_wake();
        self.sync_awake_and_lru();
    }

    /// Forces body `id` awake (and any sleeping stack resting on it).
    pub fn wake_body(&mut self, id: BodyId) {
        let Some(idx) = self.index_of(id) else {
            return;
        };
        if !self.bodies[idx].sleeping {
            self.scratch.last_wake_candidates = 0;
            return;
        }
        self.scratch.wake_seeds.clear();
        self.scratch.wake_seeds.push(idx);
        self.scratch.last_wake_candidates = self.run_indexed_wake();
        self.sync_awake_and_lru();
    }

    /// Runs `wake_connected_aabbs` over `self.scratch.wake_seeds` with a fresh `sleep_x` index.
    fn run_indexed_wake(&mut self) -> usize {
        if self.sleep_dirty {
            self.rebuild_active_cache();
        }
        wake_connected_aabbs(
            &mut self.bodies,
            &mut self.hydro,
            &self.aabbs,
            &self.sleep_x,
            &self.sleep_prefix_max_x,
            &self.scratch.wake_seeds,
            &mut self.scratch.wake_queue,
            &mut self.scratch.woke_mask,
            &mut self.scratch.woken_indices,
        )
    }

    /// Advances active radial wave packets by one tick and wakes sleeping floating bodies whose
    /// waterplane is crossed by a wave above threshold.
    fn advance_wave_packets(&mut self) {
        self.waves.advance();
        self.scratch.wake_seeds.clear();
        self.waves.collect_wake_seeds(
            &self.bodies,
            &self.hydro,
            &self.aabbs,
            &mut self.scratch.wake_seeds,
        );
        if !self.scratch.wake_seeds.is_empty() {
            self.scratch.last_wake_candidates = self.run_indexed_wake();
            self.sync_awake_and_lru();
        }
    }

    /// Advances all awake bodies by one fixed-point physics tick against `world` and peer bodies.
    /// Scales `O(active)` alongside sleeping props and performs zero broadphase or contact work
    /// when every body is asleep (`0` active islands, `0` contacts solved).
    pub fn step(&mut self, world: &World) -> SolverStats {
        self.step_inner(world, None).0
    }

    /// [`Self::step`] with a [`WorldWriter`] enabling momentum-conserving impact crushing of
    /// overloaded static world voxels (ADR-0139).
    pub(crate) fn step_with_writer(
        &mut self,
        writer: &mut WorldWriter,
    ) -> (SolverStats, WorldCrushOutcome) {
        let world = Arc::clone(writer.world());
        self.step_inner(&world, Some(writer))
    }

    fn step_inner(
        &mut self,
        world: &World,
        writer: Option<&mut WorldWriter>,
    ) -> (SolverStats, WorldCrushOutcome) {
        if self.awake_count == 0 && !self.waves.has_active() {
            return (SolverStats::default(), WorldCrushOutcome::default());
        }
        let has_liquid = world.materials().has_liquid();
        if has_liquid && self.waves.has_active() {
            self.advance_wave_packets();
        }
        if self.awake_count == 0 {
            return (SolverStats::default(), WorldCrushOutcome::default());
        }
        if self.sleep_dirty {
            self.rebuild_active_cache();
            if self.awake_indices.is_empty() {
                return (SolverStats::default(), WorldCrushOutcome::default());
            }
        }
        self.ensure_step_capacity();

        // 1. Decrement fracture cooldowns, apply gravity/damping/hydrodynamics and refresh AABBs.
        self.apply_forces_and_cooldowns(world, has_liquid);

        // 2 & 3. Broadphase + narrowphase + transitive wake + warm-start manifold preparation.
        let active_bodies = self.prepare_step_manifolds(world, has_liquid);

        // 4. Solve velocity + split-impulse position constraints and integrate poses (`O(active)`).
        let contacts_solved = solve_manifolds_active(
            &mut self.bodies,
            &self.awake_indices,
            &mut self.scratch.next_manifolds,
            &self.scratch.active_pairs,
            &self.settings,
            &mut self.scratch.solver,
        );

        // Refresh AABBs for awake bodies after pose integration (and reconcile sub-unit residuals
        // on contact-clamped axes in liquid worlds).
        if has_liquid {
            for &i in &self.awake_indices {
                self.hydro[i].reconcile_post_solve(&self.bodies[i]);
                self.aabbs[i] = self.bodies[i].world_aabb();
            }
        } else {
            for &i in &self.awake_indices {
                self.aabbs[i] = self.bodies[i].world_aabb();
            }
        }

        // 4a. Evaluate overloaded body-vs-world impacts for momentum-conserving terrain crushing
        //     before body self-fracture (ADR-0139).
        let crush_outcome = if let Some(w) = writer {
            let mut solved = std::mem::take(&mut self.scratch.next_manifolds);
            let out = evaluate_world_crushes(self, w, &mut solved);
            self.scratch.next_manifolds = solved;
            out
        } else {
            WorldCrushOutcome::default()
        };

        // 4b. Emit ContactEvent telemetry and fracture over-stressed brittle bodies (capped per
        //     tick; ADR-0137).
        if let Some(stats) = self.run_post_solve_fracture(world, contacts_solved) {
            return (stats, crush_outcome);
        }

        // 5. Connected-island sleeping (`O(active)`) and 128-body Debris LRU eviction.
        let active_islands = evaluate_islands_active(
            &mut self.bodies,
            &mut self.hydro,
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
            m.len > 0 && (a_awake || b_awake)
        });
        let target_cap = self.scratch.next_manifolds.capacity();
        self.manifolds.clear();
        if self.manifolds.capacity() < target_cap {
            self.manifolds.reserve_exact(target_cap);
        }
        std::mem::swap(&mut self.manifolds, &mut self.scratch.next_manifolds);

        (
            SolverStats {
                active_bodies,
                active_islands,
                contacts_solved,
            },
            crush_outcome,
        )
    }

    /// Runs broadphase, body-body narrowphase (transitively waking touched sleeping stacks),
    /// world narrowphase, canonical sorting, warm-starting and active-slot mapping.
    fn prepare_step_manifolds(&mut self, world: &World, has_liquid: bool) -> usize {
        find_pairs_active(
            &self.bodies,
            &self.aabbs,
            &self.awake_indices,
            &self.sleep_x,
            &self.sleep_prefix_max_x,
            &mut self.scratch.awake_order,
            &mut self.scratch.bp_pairs,
        );

        let mut active_bodies = self.awake_indices.len();
        self.scratch.next_manifolds.clear();
        self.scratch.wake_seeds.clear();
        for p in 0..self.scratch.bp_pairs.len() {
            let (ia, ib) = self.scratch.bp_pairs[p];
            let before = self.scratch.next_manifolds.len();
            generate_body_body_manifolds(
                &self.bodies[ia],
                &self.bodies[ia].rot_mat,
                &self.bodies[ib],
                &self.bodies[ib].rot_mat,
                &mut self.scratch.narrow,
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
            active_bodies = self.wake_and_regenerate_body_manifolds(world, has_liquid);
        }

        {
            let store = world.store();
            let materials = world.materials();
            for &i in &self.awake_indices {
                let b = &self.bodies[i];
                generate_world_manifolds_in_store(
                    store,
                    &materials,
                    b,
                    &b.rot_mat,
                    Some(self.aabbs[i]),
                    &mut self.scratch.narrow,
                    &mut self.scratch.next_manifolds,
                );
            }
        }

        self.scratch
            .next_manifolds
            .sort_unstable_by_key(|m| (m.body_a.map_or(0, |id| id.0), m.body_b.0, m.normal));
        warm_start_manifolds(&self.manifolds, &mut self.scratch.next_manifolds);

        self.scratch.active_pairs.clear();
        for m in &mut self.scratch.next_manifolds {
            let slot_a = m.body_a.and_then(|id| {
                self.awake_indices
                    .binary_search_by_key(&id, |&bi| self.bodies[bi].id)
                    .ok()
            });
            if let Ok(slot_b) = self
                .awake_indices
                .binary_search_by_key(&m.body_b, |&bi| self.bodies[bi].id)
            {
                self.scratch.active_pairs.push((slot_a, slot_b));
            } else {
                m.len = 0;
                self.scratch.active_pairs.push((None, 0));
            }
        }
        active_bodies
    }

    /// Decrements fracture cooldowns, integrates external forces (gravity, damping, liquid
    /// buoyancy/drag) for awake bodies and refreshes their cached world AABBs.
    fn apply_forces_and_cooldowns(&mut self, world: &World, has_liquid: bool) -> usize {
        for &i in &self.awake_indices {
            if self.fracture_cooldown[i] > 0 {
                self.fracture_cooldown[i] -= 1;
            }
        }
        if has_liquid {
            for &i in &self.awake_indices {
                step_body_hydro(
                    world,
                    &mut self.bodies[i],
                    &mut self.hydro[i],
                    &self.settings,
                    &mut self.waves,
                    &mut self.water_impulses,
                );
                self.aabbs[i] = self.bodies[i].world_aabb();
            }
        } else {
            for &i in &self.awake_indices {
                let b = &mut self.bodies[i];
                apply_gravity_and_damping(b, &self.settings);
                self.aabbs[i] = b.world_aabb();
            }
        }
        self.awake_indices.len()
    }

    /// Emits `ContactEvent`s and runs capped impact fracture plus mid-topple flexural shaft
    /// buckling and bridging/overburden comminution (ADR-0137, ADR-0144); returns
    /// `Some(SolverStats)` to finish the tick early when at least one body split.
    #[inline(never)]
    fn run_post_solve_fracture(
        &mut self,
        world: &World,
        contacts_solved: usize,
    ) -> Option<SolverStats> {
        let solved = std::mem::take(&mut self.scratch.next_manifolds);
        let fractured = evaluate_contacts_and_fracture(self, world, &solved);
        let buckled = evaluate_buckling_and_overburden(self, world, &solved);
        self.scratch.next_manifolds = solved;
        if fractured == 0 && buckled == 0 {
            return None;
        }
        let bodies = &self.bodies;
        self.scratch.next_manifolds.retain(|m| {
            let a_ok = m
                .body_a
                .is_none_or(|id| bodies.binary_search_by_key(&id, |b| b.id).is_ok());
            let b_ok = bodies.binary_search_by_key(&m.body_b, |b| b.id).is_ok();
            a_ok && b_ok
        });
        let target_cap = self.scratch.next_manifolds.capacity();
        self.manifolds.clear();
        if self.manifolds.capacity() < target_cap {
            self.manifolds.reserve_exact(target_cap);
        }
        std::mem::swap(&mut self.manifolds, &mut self.scratch.next_manifolds);
        self.rebuild_active_cache();
        Some(SolverStats {
            active_bodies: self.awake_indices.len(),
            active_islands: usize::from(!self.awake_indices.is_empty()),
            contacts_solved,
        })
    }

    /// Transitively wakes sleeping stacks hit by awake bodies via `sleep_x`, applies gravity
    /// (and hydrodynamics on liquid worlds) to newly woken bodies, and appends body-body
    /// manifolds incrementally for newly woken pairs (`W x W` and `W x S_1`).
    #[inline(never)]
    fn wake_and_regenerate_body_manifolds(&mut self, world: &World, has_liquid: bool) -> usize {
        self.scratch.last_wake_candidates = self.run_indexed_wake();
        for wi in 0..self.scratch.woken_indices.len() {
            let i = self.scratch.woken_indices[wi];
            if has_liquid {
                step_body_hydro(
                    world,
                    &mut self.bodies[i],
                    &mut self.hydro[i],
                    &self.settings,
                    &mut self.waves,
                    &mut self.water_impulses,
                );
            } else {
                apply_gravity_and_damping(&mut self.bodies[i], &self.settings);
            }
        }
        self.sync_awake_and_lru();
        self.rebuild_active_cache();

        if self.scratch.force_full_wake_rebuild {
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
        } else {
            find_woken_pairs(
                &self.bodies,
                &self.aabbs,
                &self.scratch.woken_indices,
                &self.sleep_x,
                &self.sleep_prefix_max_x,
                &mut self.scratch.awake_order,
                &mut self.scratch.bp_pairs,
            );
        }
        for p in 0..self.scratch.bp_pairs.len() {
            let (ia, ib) = self.scratch.bp_pairs[p];
            generate_body_body_manifolds(
                &self.bodies[ia],
                &self.bodies[ia].rot_mat,
                &self.bodies[ib],
                &self.bodies[ib].rot_mat,
                &mut self.scratch.narrow,
                &mut self.scratch.next_manifolds,
            );
        }
        self.awake_indices.len()
    }

    /// Pushes newly slept `Debris` bodies onto the bounded 128-body LRU ring and queues excess
    /// entries for `Settle`.
    #[inline(never)]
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

    pub(crate) fn index_of(&self, id: BodyId) -> Option<usize> {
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
