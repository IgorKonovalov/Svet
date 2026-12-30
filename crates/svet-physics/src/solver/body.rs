//! Rigid-body state, solver tuning parameters and per-tick statistics (ADR-0127).

use svet_entity::Quat;
use svet_world::{FIXED_ONE, Fixed3, MaterialId};

use crate::manifold::Obb;
use crate::shape::{
    ANG_ONE, BodyShape, LocalBox, Mat3Q30, Tensor3, quat_q30_matrix, quat_q30_to_q14,
};
use crate::{BodyId, BodyKind};

/// One dynamic rigid body simulated in fixed point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RigidBody {
    /// Unique identifier of this body.
    pub id: BodyId,
    /// Lifecycle class: persistent off-grid [`BodyKind::Prop`] or LRU-settled [`BodyKind::Debris`].
    pub kind: BodyKind,
    /// World-space position of the center of mass, in `1/256` voxel.
    pub pos: Fixed3,
    /// Orientation quaternion in `Q30` (`[w, x, y, z]`), rounded to `Q14` for rendering.
    pub rot_q30: [i32; 4],
    /// Linear velocity in `1/256` voxel per tick.
    pub lin_vel: Fixed3,
    /// Angular velocity in `Q16` radians per tick (`65536 = 1 rad/tick`).
    pub ang_vel: [i32; 3],
    /// Greedy-merged solid sub-boxes relative to the center of mass.
    pub boxes: Vec<LocalBox>,
    /// Center of mass relative to the source prefab's minimum corner `(0, 0, 0)`, in `1/256` voxel.
    pub com_local: [i64; 3],
    /// Total integer mass.
    pub mass: i64,
    /// Inverse mass scaled by `2^48` (`0` for static/kinematic).
    pub inv_mass: i64,
    /// Local-space inverse inertia tensor scaled by `2^72 / (mass * fixed^2)`.
    pub inv_inertia_local: Tensor3,
    /// Bounding sphere radius around center of mass, in `1/256` voxel.
    pub bound_radius: i64,
    /// Surface friction in `1/256` units (`0..=255`).
    pub friction: u8,
    /// Surface restitution in `1/256` units (`0..=255`).
    pub restitution: u8,
    /// Dominant solid material of the source prefab, used by proxy occupancy overlays.
    pub dominant_material: MaterialId,
    /// Content id of the prefab backing this body.
    pub prefab_id: u64,
    /// Whether this body is asleep (`0` solver cost).
    pub sleeping: bool,
    /// Consecutive ticks below sleep velocity thresholds.
    pub sleep_ticks: u16,
    /// Cached `Q30` rotation matrix corresponding to `rot_q30` (updated on spawn and integration).
    pub(crate) rot_mat: Mat3Q30,
    /// Cached mass-weighted `Material::compressive_strength` across breakable voxels (`0` =
    /// unbreakable).
    pub(crate) fracture_strength: u16,
    /// Cached mass-weighted `Material::tensile_strength` across breakable voxels (`0` =
    /// unbreakable).
    pub(crate) tensile_strength: u16,
    /// Cached mass-weighted surface `Material::hardness` (`1..=65535`).
    pub(crate) hardness: u16,
    /// Cached cross-section area in voxels (`cbrt(solid_voxels^2)`).
    pub(crate) cross_section_voxels: u32,
    /// Cached solid voxel count of this body's prefab.
    pub(crate) solid_voxels: u32,
    /// Cached tight local solid spans `[sx, sy, sz]` in voxels.
    pub(crate) local_spans: [u32; 3],
}

impl RigidBody {
    /// Constructs a rigid body from a precomputed [`BodyShape`].
    pub fn from_shape(
        id: BodyId,
        kind: BodyKind,
        prefab_id: u64,
        shape: &BodyShape,
        pos: Fixed3,
        rot_q30: [i32; 4],
    ) -> Self {
        Self {
            id,
            kind,
            pos,
            rot_q30,
            lin_vel: Fixed3([0; 3]),
            ang_vel: [0; 3],
            boxes: shape.boxes.clone(),
            com_local: shape.com_local,
            mass: shape.mass,
            inv_mass: shape.inv_mass,
            inv_inertia_local: shape.inv_inertia_local,
            bound_radius: shape.bound_radius,
            friction: shape.friction,
            restitution: shape.restitution,
            dominant_material: shape.dominant_material,
            prefab_id,
            sleeping: false,
            sleep_ticks: 0,
            rot_mat: quat_q30_matrix(rot_q30),
            fracture_strength: shape.fracture_strength,
            tensile_strength: shape.tensile_strength,
            hardness: shape.hardness,
            cross_section_voxels: shape.cross_section_voxels,
            solid_voxels: shape.solid_voxels,
            local_spans: shape.local_spans,
        }
    }

    /// Rounded `Q14` quaternion suitable for `svet_entity::Pose`.
    pub fn quat_q14(&self) -> Quat {
        quat_q30_to_q14(self.rot_q30)
    }

    /// Current `Q30` rotation matrix (`R`).
    #[inline]
    pub fn rotation_matrix(&self) -> Mat3Q30 {
        self.rot_mat
    }

    /// Tight world-space AABB `[min, max]` in `Fixed3`.
    pub fn world_aabb(&self) -> ([i64; 3], [i64; 3]) {
        if self.boxes.is_empty() {
            return (self.pos.0, self.pos.0);
        }
        let rot = &self.rot_mat;
        if self.boxes.len() == 1 {
            return Obb::from_local(self.pos, rot, self.boxes[0]).world_aabb();
        }
        let mut lo = [i64::MAX; 3];
        let mut hi = [i64::MIN; 3];
        for &lb in &self.boxes {
            let (blo, bhi) = Obb::from_local(self.pos, rot, lb).world_aabb();
            for k in 0..3 {
                lo[k] = lo[k].min(blo[k]);
                hi[k] = hi[k].max(bhi[k]);
            }
        }
        (lo, hi)
    }

    /// Wakes a sleeping body and resets its sleep counter.
    pub fn wake(&mut self) {
        self.sleeping = false;
        self.sleep_ticks = 0;
    }
}

/// Tuning parameters of the fixed-point Sequential Impulses solver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolverSettings {
    /// Vertical (`Z`) acceleration per tick in `1/256` voxel/tick^2 (negative = downward).
    pub gravity: i64,
    /// Velocity Sequential Impulses iterations per tick.
    pub velocity_iterations: u32,
    /// Split-impulse position stabilization iterations per tick.
    pub position_iterations: u32,
    /// Linear damping per tick in `1/1024` units.
    pub linear_damping: u16,
    /// Angular damping per tick in `1/1024` units.
    pub angular_damping: u16,
    /// Maximum linear velocity component per tick (`1/256` voxel/tick).
    pub max_linear_speed: i64,
    /// Maximum angular velocity component per tick (`Q16` rad/tick).
    pub max_angular_speed: i32,
    /// Minimum approaching speed (`1/256` voxel/tick) before restitution applies.
    pub restitution_threshold: i64,
    /// Allowed penetration slop (`1/256` voxel) before split-impulse correction pushes back.
    pub allowed_slop: i64,
    /// Split-impulse correction factor in `1/256` units (`102` ~ 0.4).
    pub position_baumgarte: u16,
    /// Maximum linear speed component (`1/256` voxel/tick) counted as calm for sleeping.
    pub sleep_linear_threshold: i64,
    /// Maximum angular speed component (`Q16` rad/tick) counted as calm for sleeping.
    pub sleep_angular_threshold: i32,
    /// Consecutive calm ticks required before entering sleep.
    pub sleep_ticks: u16,
}

impl Default for SolverSettings {
    fn default() -> Self {
        Self {
            gravity: -8,
            velocity_iterations: 10,
            position_iterations: 4,
            linear_damping: 1,
            angular_damping: 4,
            max_linear_speed: 16 * FIXED_ONE,
            max_angular_speed: ANG_ONE as i32,
            restitution_threshold: 24,
            allowed_slop: 1,
            position_baumgarte: 128,
            sleep_linear_threshold: 4,
            sleep_angular_threshold: 256,
            sleep_ticks: 10,
        }
    }
}

/// Work performed during one physics tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SolverStats {
    /// Active (awake) bodies stepped this tick.
    pub active_bodies: usize,
    /// Active islands solved this tick.
    pub active_islands: usize,
    /// Contact points solved this tick (`0` when all bodies sleep).
    pub contacts_solved: usize,
}
