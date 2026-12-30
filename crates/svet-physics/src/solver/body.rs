//! Rigid-body state, solver tuning parameters and per-tick statistics (ADR-0127).

use svet_entity::Quat;
use svet_world::{FIXED_ONE, Fixed3, MaterialId};

use crate::manifold::Obb;
use crate::shape::{
    ANG_ONE, BodyShape, IMPULSE_SHIFT, INV_INERTIA_SHIFT, INV_MASS_SHIFT, LocalBox, Mat3Q30,
    Q30_SHIFT, Tensor3, quat_q30_matrix, quat_q30_to_q14, shr_round,
};
use crate::{BodyId, BodyKind};

/// Sub-unit velocity precision inside one solver step (`Fixed3 << 8` = `1/65536` voxel/tick),
/// eliminating corner-impulse quantization deadbands on multi-point manifolds.
pub(crate) const VEL_SUB_SHIFT: u32 = 8;

/// Shift reducing `inv_I * (r x dir)` from `2^72` to `2^48` so precomputed angular impulse
/// factors fit in `i64` (and inline `i32` for multi-voxel bodies) and multiply in `i128`.
pub(crate) const ANG_JACOBIAN_SHIFT: u32 = 24;

pub(crate) const NO_BODY_SLOT: u32 = u32::MAX;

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

/// Branchless round-half-away-from-zero right shift for `SHIFT in 1..=64` when
/// `|n| <= i128::MAX - (1i128 << (SHIFT - 1))`. Bit-identical to `shr_round(n, SHIFT)`.
#[inline(always)]
pub(crate) const fn shr_round_fast<const SHIFT: u32>(n: i128) -> i128 {
    let half = 1i128 << (SHIFT - 1);
    (n + half + (n >> 127)) >> SHIFT
}

/// Branchless 64-bit round-half-away-from-zero right shift for `SHIFT in 1..=62` when
/// `|n| <= i64::MAX - (1i64 << (SHIFT - 1))`. Bit-identical to `shr_round(i128::from(n), SHIFT)`.
#[inline(always)]
pub(crate) const fn shr_round_i64_fast<const SHIFT: u32>(n: i64) -> i64 {
    let half = 1i64 << (SHIFT - 1);
    (n + half + (n >> 63)) >> SHIFT
}

/// Precomputed hot velocity state (`72` bytes) for one active body during a tick.
#[derive(Clone, Debug)]
pub(crate) struct BodyWork {
    pub lin_hi: [i64; 3],
    pub pseudo_lin_hi: [i64; 3],
    pub ang: [i32; 3],
    pub pseudo_ang: [i32; 3],
}

/// Reusable `O(active)` scratch buffers for `solve_manifolds_active`.
#[derive(Debug, Default)]
pub(crate) struct SolverScratch {
    pub(crate) work: Vec<BodyWork>,
    pub(crate) inv_i: Vec<Tensor3>,
    pub(crate) prepared: Vec<PreparedManifold>,
    pub(crate) points: Vec<PreparedPoint>,
    pub(crate) ang_overflow: Vec<[[i64; 3]; 3]>,
    pub(crate) eff_overflow: Vec<[i128; 3]>,
}

impl Clone for SolverScratch {
    fn clone(&self) -> Self {
        Self {
            work: Vec::with_capacity(self.work.capacity()),
            inv_i: Vec::with_capacity(self.inv_i.capacity()),
            prepared: Vec::with_capacity(self.prepared.capacity()),
            points: Vec::with_capacity(self.points.capacity()),
            ang_overflow: Vec::with_capacity(self.ang_overflow.capacity()),
            eff_overflow: Vec::with_capacity(self.eff_overflow.capacity()),
        }
    }
}

impl SolverScratch {
    pub(crate) fn allocated_bytes(&self) -> usize {
        self.work.capacity() * size_of::<BodyWork>()
            + self.inv_i.capacity() * size_of::<Tensor3>()
            + self.prepared.capacity() * size_of::<PreparedManifold>()
            + self.points.capacity() * size_of::<PreparedPoint>()
            + self.ang_overflow.capacity() * size_of::<[[i64; 3]; 3]>()
            + self.eff_overflow.capacity() * size_of::<[i128; 3]>()
    }

    pub(crate) fn ensure_capacity(
        &mut self,
        bodies_cap: usize,
        manifolds_cap: usize,
        pts_cap: usize,
    ) {
        if self.work.capacity() < bodies_cap {
            self.work.reserve_exact(bodies_cap - self.work.len());
        }
        if self.inv_i.capacity() < bodies_cap {
            self.inv_i.reserve_exact(bodies_cap - self.inv_i.len());
        }
        if self.prepared.capacity() < manifolds_cap {
            self.prepared
                .reserve_exact(manifolds_cap - self.prepared.len());
        }
        if self.points.capacity() < pts_cap {
            self.points.reserve_exact(pts_cap - self.points.len());
        }
    }
}

/// Cache-aligned `128`-byte (`2` cache lines) per-contact-point constraint row for velocity and
/// split-impulse solves.
///
/// Inline `i32`/`i64` fields store full-precision values directly whenever within range (`99.99%`
/// of rigid bodies); featherweight single-voxel bodies exceeding `i32::MAX` spill losslessly into
/// `SolverScratch::{ang_overflow, eff_overflow}` via `i32::MIN` / negative sentinels. During
/// split-impulse position stabilization (after tangent velocity iterations finish), `eff_m[2]`
/// holds the accumulated scalar `pos_impulse`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PreparedPoint {
    pub eff_m: [i64; 3],
    pub r_a: [i32; 3],
    pub r_b: [i32; 3],
    pub ang_a: [[i32; 3]; 3],
    pub ang_b: [[i32; 3]; 3],
    pub restitution_bias: i32,
    pub pos_bias: i32,
}

impl PreparedPoint {
    #[inline]
    pub(crate) fn eff_mass(&self, ovf: &[[i128; 3]], axis: usize) -> i128 {
        if self.eff_m[0] < 0 {
            ovf[(-self.eff_m[0] - 1) as usize][axis]
        } else {
            i128::from(self.eff_m[axis])
        }
    }

    #[inline]
    pub(crate) fn pos_impulse(&self) -> i64 {
        self.eff_m[2]
    }

    #[inline]
    pub(crate) fn set_pos_impulse(&mut self, v: i64) {
        self.eff_m[2] = v;
    }

    #[inline]
    pub(crate) fn ang_a_axis(&self, ovf: &[[[i64; 3]; 3]], axis: usize) -> [i64; 3] {
        if self.ang_a[0][0] == i32::MIN {
            ovf[self.ang_a[0][1] as usize][axis]
        } else {
            self.ang_a[axis].map(i64::from)
        }
    }

    #[inline]
    pub(crate) fn ang_b_axis(&self, ovf: &[[[i64; 3]; 3]], axis: usize) -> [i64; 3] {
        if self.ang_b[0][0] == i32::MIN {
            ovf[self.ang_b[0][1] as usize][axis]
        } else {
            self.ang_b[axis].map(i64::from)
        }
    }
}

pub(crate) fn pack_ang(src: [[i64; 3]; 3], ovf: &mut Vec<[[i64; 3]; 3]>) -> [[i32; 3]; 3] {
    if src
        .iter()
        .flatten()
        .all(|&v| v > i64::from(i32::MIN) && v <= i64::from(i32::MAX))
    {
        src.map(|row| row.map(|v| v as i32))
    } else {
        let idx = ovf.len() as i32;
        ovf.push(src);
        [[i32::MIN, idx, 0], [0; 3], [0; 3]]
    }
}

pub(crate) fn pack_eff_m(src: [i128; 3], ovf: &mut Vec<[i128; 3]>) -> [i64; 3] {
    if src.iter().all(|&v| v >= 0 && v <= i128::from(i64::MAX)) {
        src.map(|v| v as i64)
    } else {
        let idx = ovf.len() as i64;
        ovf.push(src);
        [-idx - 1, 0, 0]
    }
}

/// Compact `72`-byte precomputed constraint header for one manifold.
#[derive(Clone, Debug)]
pub(crate) struct PreparedManifold {
    /// Unit `[normal, t1, t2]` in `Q30` (`[-2^30, +2^30]`).
    pub axes: [[i32; 3]; 3],
    pub inv_m_a: i64,
    pub inv_m_b: i64,
    pub manifold_idx: u32,
    pub idx_a: u32,
    pub idx_b: u32,
    pub pt_start: u32,
    pub len: u8,
    pub has_a: bool,
    pub has_b: bool,
    pub friction: u8,
}

impl PreparedManifold {
    #[inline(always)]
    pub(crate) fn slot_a(&self) -> Option<usize> {
        (self.idx_a != NO_BODY_SLOT).then_some(self.idx_a as usize)
    }

    /// Applies scalar impulse `j` along `axis` (`0 = normal, 1 = t1, 2 = t2`) to real or
    /// split-impulse pseudo velocities using precomputed Jacobians (`64x32` branchless fast path).
    #[inline(always)]
    pub(crate) fn apply_axis(
        &self,
        work: &mut [BodyWork],
        ang_ovf: &[[[i64; 3]; 3]],
        p: &PreparedPoint,
        axis: usize,
        j: i128,
        pseudo: bool,
    ) {
        let Ok(j64) = i64::try_from(j) else {
            self.apply_axis_slow(work, ang_ovf, p, axis, j, pseudo);
            return;
        };
        let ovf_a = self.has_a && (self.inv_m_a > i64::from(i32::MAX) || p.ang_a[0][0] == i32::MIN);
        let ovf_b = self.has_b && (self.inv_m_b > i64::from(i32::MAX) || p.ang_b[0][0] == i32::MIN);
        if ovf_a || ovf_b {
            self.apply_axis_slow(work, ang_ovf, p, axis, j, pseudo);
            return;
        }
        const LIN_SHIFT: u32 = INV_MASS_SHIFT + IMPULSE_SHIFT - VEL_SUB_SHIFT;
        const ANG_APPLY_SHIFT: u32 = INV_INERTIA_SHIFT - ANG_JACOBIAN_SHIFT;
        const ANG_CAP: i64 = 2 * ANG_ONE;
        let j128 = i128::from(j64);
        let dir = self.axes[axis];
        if self.has_a {
            let w = &mut work[self.idx_a as usize];
            let (lin, ang) = if pseudo {
                (&mut w.pseudo_lin_hi, &mut w.pseudo_ang)
            } else {
                (&mut w.lin_hi, &mut w.ang)
            };
            let aa = p.ang_a[axis];
            for k in 0..3 {
                let la_k = shr_round_i64_fast::<Q30_SHIFT>(self.inv_m_a * i64::from(dir[k]));
                let dv = shr_round_fast::<LIN_SHIFT>(j128 * i128::from(la_k)) as i64;
                lin[k] = lin[k].saturating_sub(dv);
                let dw = shr_round_fast::<ANG_APPLY_SHIFT>(j128 * i128::from(aa[k])) as i64;
                ang[k] = (i64::from(ang[k]) - dw).clamp(-ANG_CAP, ANG_CAP) as i32;
            }
        }
        if self.has_b {
            let w = &mut work[self.idx_b as usize];
            let (lin, ang) = if pseudo {
                (&mut w.pseudo_lin_hi, &mut w.pseudo_ang)
            } else {
                (&mut w.lin_hi, &mut w.ang)
            };
            let ab = p.ang_b[axis];
            for k in 0..3 {
                let lb_k = shr_round_i64_fast::<Q30_SHIFT>(self.inv_m_b * i64::from(dir[k]));
                let dv = shr_round_fast::<LIN_SHIFT>(j128 * i128::from(lb_k)) as i64;
                lin[k] = lin[k].saturating_add(dv);
                let dw = shr_round_fast::<ANG_APPLY_SHIFT>(j128 * i128::from(ab[k])) as i64;
                ang[k] = (i64::from(ang[k]) + dw).clamp(-ANG_CAP, ANG_CAP) as i32;
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn apply_axis_slow(
        &self,
        work: &mut [BodyWork],
        ang_ovf: &[[[i64; 3]; 3]],
        p: &PreparedPoint,
        axis: usize,
        j: i128,
        pseudo: bool,
    ) {
        let lin_shift = INV_MASS_SHIFT + IMPULSE_SHIFT - VEL_SUB_SHIFT;
        let ang_shift = INV_INERTIA_SHIFT - ANG_JACOBIAN_SHIFT;
        let ang_cap = 2 * i128::from(ANG_ONE);
        let dir = self.axes[axis];
        if let Some(ia) = self.slot_a()
            && self.has_a
        {
            let w = &mut work[ia];
            let (lin, ang) = if pseudo {
                (&mut w.pseudo_lin_hi, &mut w.pseudo_ang)
            } else {
                (&mut w.lin_hi, &mut w.ang)
            };
            let aa = p.ang_a_axis(ang_ovf, axis);
            for k in 0..3 {
                let la_k =
                    shr_round(i128::from(self.inv_m_a) * i128::from(dir[k]), Q30_SHIFT) as i64;
                let dv = shr_round(j * i128::from(la_k), lin_shift) as i64;
                lin[k] = lin[k].saturating_sub(dv);
                let dw = shr_round(j * i128::from(aa[k]), ang_shift);
                ang[k] = (i128::from(ang[k]) - dw).clamp(-ang_cap, ang_cap) as i32;
            }
        }
        if self.has_b {
            let w = &mut work[self.idx_b as usize];
            let (lin, ang) = if pseudo {
                (&mut w.pseudo_lin_hi, &mut w.pseudo_ang)
            } else {
                (&mut w.lin_hi, &mut w.ang)
            };
            let ab = p.ang_b_axis(ang_ovf, axis);
            for k in 0..3 {
                let lb_k =
                    shr_round(i128::from(self.inv_m_b) * i128::from(dir[k]), Q30_SHIFT) as i64;
                let dv = shr_round(j * i128::from(lb_k), lin_shift) as i64;
                lin[k] = lin[k].saturating_add(dv);
                let dw = shr_round(j * i128::from(ab[k]), ang_shift);
                ang[k] = (i128::from(ang[k]) + dw).clamp(-ang_cap, ang_cap) as i32;
            }
        }
    }
}
