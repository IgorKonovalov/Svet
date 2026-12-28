//! Warm-started fixed-point Sequential Impulses solver with isotropic Coulomb friction,
//! restitution, `<= 16:1` mass-ratio clamping, split-impulse stabilization and sleep detection
//! (ADR-0127).

use svet_entity::Quat;
use svet_world::fixed::isqrt;
use svet_world::{FIXED_ONE, Fixed3, MaterialId, World};

use crate::manifold::{Manifold, Obb, WorldBox, generate_world_manifolds, warm_start_manifolds};
use crate::shape::{
    ANG_ONE, ANG_SHIFT, BodyShape, IMPULSE_SHIFT, INERTIA_TO_MASS_SHIFT, INV_INERTIA_SHIFT,
    INV_MASS_SHIFT, LocalBox, Mat3Q30, Q30_ONE, Q30_SHIFT, Tensor3, cross64, cross128, div_round,
    dot64, integrate_quat_q30, mul_pow2_div_round, normalize_vec_q30, quat_q30_matrix,
    quat_q30_to_q14, shr_round, tensor_mul_vec, world_inv_inertia,
};
use crate::{BodyId, BodyKind};

/// Maximum effective solver mass ratio between two colliding dynamic bodies (Plan 0172).
const MAX_MASS_RATIO: i64 = 16;
/// Sub-unit velocity precision inside one solver step (`Fixed3 << 8` = `1/65536` voxel/tick),
/// eliminating corner-impulse quantization deadbands on multi-point manifolds.
const VEL_SUB_SHIFT: u32 = 8;
/// Fractional precision shift for precomputed effective mass `m_eff = 2^(56 + EFF_MASS_SHIFT) / K`.
const EFF_MASS_SHIFT: u32 = 16;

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
    /// Vertical (`Z`) acceleration per tick in `1/256` voxel/tick² (negative = downward).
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
    /// Split-impulse correction factor in `1/256` units (`102` ≈ 0.4).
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

/// Precomputed solver state for one active body during a tick.
#[derive(Clone, Debug)]
pub(crate) struct BodyWork {
    pub inv_i_world: Tensor3,
    pub lin_hi: [i64; 3],
    pub ang: [i32; 3],
    pub pseudo_lin_hi: [i64; 3],
    pub pseudo_ang: [i32; 3],
}

/// Reusable `O(active)` scratch buffers for [`solve_manifolds_active`].
#[derive(Clone, Debug, Default)]
pub(crate) struct SolverScratch {
    work: Vec<BodyWork>,
    prepared: Vec<PreparedManifold>,
}

/// Shift reducing `inv_I * (r x dir)` from `2^72` to `2^48` so precomputed angular impulse
/// factors fit in `i64` and multiply cleanly with `delta_j` in `i128`.
const ANG_JACOBIAN_SHIFT: u32 = 24;

/// Precomputed per-contact-point constraint row for velocity and split-impulse solves.
#[derive(Clone, Copy, Debug)]
struct PreparedPoint {
    r_a: [i64; 3],
    r_b: [i64; 3],
    /// Precomputed `inv_i_a * (r_a x axis) >> 24` for `[normal, t1, t2]`.
    ang_a: [[i64; 3]; 3],
    /// Precomputed `inv_i_b * (r_b x axis) >> 24` for `[normal, t1, t2]`.
    ang_b: [[i64; 3]; 3],
    /// Precomputed effective mass `round(2^(56 + 16) / k)` for `[normal, t1, t2]`.
    eff_m: [i128; 3],
    restitution_bias: i64,
    pos_bias: i64,
    pos_impulse: i128,
}

/// Precomputed constraint data for one manifold.
#[derive(Clone, Debug)]
struct PreparedManifold {
    manifold_idx: usize,
    idx_a: Option<usize>,
    idx_b: usize,
    /// Unit `[normal, t1, t2]` in `Q30`.
    axes: [[i64; 3]; 3],
    /// Precomputed `(inv_m_a * axis) >> 30` for `[normal, t1, t2]`.
    lin_a: [[i64; 3]; 3],
    /// Precomputed `(inv_m_b * axis) >> 30` for `[normal, t1, t2]`.
    lin_b: [[i64; 3]; 3],
    has_a: bool,
    has_b: bool,
    friction: u8,
    points: [PreparedPoint; 4],
    len: usize,
}

impl PreparedManifold {
    /// Applies scalar impulse `j` along `axis` (`0 = normal, 1 = t1, 2 = t2`) to real or
    /// split-impulse pseudo velocities using precomputed Jacobians.
    #[inline]
    fn apply_axis(&self, work: &mut [BodyWork], pi: usize, axis: usize, j: i128, pseudo: bool) {
        let lin_shift = INV_MASS_SHIFT + IMPULSE_SHIFT - VEL_SUB_SHIFT;
        let ang_shift = INV_INERTIA_SHIFT - ANG_JACOBIAN_SHIFT;
        let ang_cap = 2 * i128::from(ANG_ONE);
        let p = &self.points[pi];
        if let Some(ia) = self.idx_a
            && self.has_a
        {
            let w = &mut work[ia];
            let (lin, ang) = if pseudo {
                (&mut w.pseudo_lin_hi, &mut w.pseudo_ang)
            } else {
                (&mut w.lin_hi, &mut w.ang)
            };
            let la = self.lin_a[axis];
            let aa = p.ang_a[axis];
            for k in 0..3 {
                let dv = shr_round(j * i128::from(la[k]), lin_shift) as i64;
                lin[k] = lin[k].saturating_sub(dv);
                let dw = shr_round(j * i128::from(aa[k]), ang_shift);
                ang[k] = (i128::from(ang[k]) - dw).clamp(-ang_cap, ang_cap) as i32;
            }
        }
        if self.has_b {
            let w = &mut work[self.idx_b];
            let (lin, ang) = if pseudo {
                (&mut w.pseudo_lin_hi, &mut w.pseudo_ang)
            } else {
                (&mut w.lin_hi, &mut w.ang)
            };
            let lb = self.lin_b[axis];
            let ab = p.ang_b[axis];
            for k in 0..3 {
                let dv = shr_round(j * i128::from(lb[k]), lin_shift) as i64;
                lin[k] = lin[k].saturating_add(dv);
                let dw = shr_round(j * i128::from(ab[k]), ang_shift);
                ang[k] = (i128::from(ang[k]) + dw).clamp(-ang_cap, ang_cap) as i32;
            }
        }
    }
}

/// Steps a slice of independent bodies against `world` only (Phase 1 entry point).
pub fn step_world_bodies(
    world: &World,
    bodies: &mut [RigidBody],
    manifolds: &mut Vec<Manifold>,
    settings: &SolverSettings,
) -> SolverStats {
    let mut active_bodies = 0usize;
    for b in bodies.iter_mut() {
        if b.sleeping {
            continue;
        }
        active_bodies += 1;
        apply_gravity_and_damping(b, settings);
    }
    if active_bodies == 0 {
        return SolverStats::default();
    }

    let mut next_manifolds = Vec::new();
    let mut world_scratch: Vec<WorldBox> = Vec::new();
    for b in bodies.iter() {
        if b.sleeping {
            continue;
        }
        let rot = b.rotation_matrix();
        generate_world_manifolds(world, b, &rot, &mut world_scratch, &mut next_manifolds);
    }
    warm_start_manifolds(manifolds, &mut next_manifolds);

    let pairs: Vec<(Option<usize>, usize)> = next_manifolds
        .iter()
        .map(|m| {
            let ib = bodies.iter().position(|b| b.id == m.body_b).unwrap();
            (None, ib)
        })
        .collect();

    let contacts_solved = solve_manifolds(bodies, &mut next_manifolds, &pairs, settings);
    for b in bodies.iter_mut() {
        if b.sleeping {
            continue;
        }
        update_single_body_sleep(b, settings);
    }
    *manifolds = next_manifolds;

    SolverStats {
        active_bodies,
        active_islands: active_bodies,
        contacts_solved,
    }
}

/// Applies gravity, linear/angular damping and velocity clamps to one awake body.
pub(crate) fn apply_gravity_and_damping(b: &mut RigidBody, settings: &SolverSettings) {
    b.lin_vel.0[2] = b.lin_vel.0[2].saturating_add(settings.gravity);
    let lin_keep = i128::from(1024u16.saturating_sub(settings.linear_damping));
    let ang_keep = i64::from(1024u16.saturating_sub(settings.angular_damping));
    for k in 0..3 {
        // Round moving velocities unbiasedly so fixed-point damping does not bias gravity;
        // truncate calm velocities toward zero so residual resting motion dies out cleanly.
        let raw_lv = i128::from(b.lin_vel.0[k]) * lin_keep;
        let lv = if b.lin_vel.0[k].abs() > settings.sleep_linear_threshold {
            shr_round(raw_lv, 10)
        } else {
            raw_lv / 1024
        };
        b.lin_vel.0[k] = lv.clamp(
            -i128::from(settings.max_linear_speed),
            i128::from(settings.max_linear_speed),
        ) as i64;
        let av = (i64::from(b.ang_vel[k]) * ang_keep) / 1024;
        b.ang_vel[k] = av.clamp(
            -i64::from(settings.max_angular_speed),
            i64::from(settings.max_angular_speed),
        ) as i32;
    }
}

/// Updates one body's calm tick counter and puts it to sleep once calm for `settings.sleep_ticks`.
fn update_single_body_sleep(b: &mut RigidBody, settings: &SolverSettings) {
    if is_body_calm(b, settings) {
        b.sleep_ticks = b.sleep_ticks.saturating_add(1);
        if b.sleep_ticks >= settings.sleep_ticks {
            b.sleeping = true;
            b.lin_vel = Fixed3([0; 3]);
            b.ang_vel = [0; 3];
        }
    } else {
        b.sleep_ticks = 0;
    }
}

/// Whether `b`'s linear and angular speeds are within sleep thresholds.
#[inline]
pub(crate) fn is_body_calm(b: &RigidBody, settings: &SolverSettings) -> bool {
    let lin_ok = b
        .lin_vel
        .0
        .iter()
        .all(|&v| v.abs() <= settings.sleep_linear_threshold);
    let ang_ok = b
        .ang_vel
        .iter()
        .all(|&w| w.abs() <= settings.sleep_angular_threshold);
    lin_ok && ang_ok
}

/// Solves velocity constraints, warm-starting, split-impulse position stabilization and
/// integrates positions/orientations for all awake bodies. Returns total contact points solved.
pub(crate) fn solve_manifolds(
    bodies: &mut [RigidBody],
    manifolds: &mut [Manifold],
    pairs: &[(Option<usize>, usize)],
    settings: &SolverSettings,
) -> usize {
    let active: Vec<usize> = (0..bodies.len()).collect();
    let mut scratch = SolverScratch::default();
    solve_manifolds_active(bodies, &active, manifolds, pairs, settings, &mut scratch)
}

/// `O(active)` solver entry point: `active` lists indices into `bodies`, and `active_pairs`
/// indexes `0..active.len()`. Sleeping bodies are never touched.
pub(crate) fn solve_manifolds_active(
    bodies: &mut [RigidBody],
    active: &[usize],
    manifolds: &mut [Manifold],
    active_pairs: &[(Option<usize>, usize)],
    settings: &SolverSettings,
    scratch: &mut SolverScratch,
) -> usize {
    scratch.work.clear();
    scratch
        .work
        .reserve(active.len().saturating_sub(scratch.work.capacity()));
    for &bi in active {
        let b = &bodies[bi];
        let inv_i_world = if b.sleeping || b.inv_mass == 0 {
            [[0; 3]; 3]
        } else {
            world_inv_inertia(&b.rot_mat, &b.inv_inertia_local)
        };
        scratch.work.push(BodyWork {
            inv_i_world,
            lin_hi: b.lin_vel.0.map(|v| v << VEL_SUB_SHIFT),
            ang: b.ang_vel,
            pseudo_lin_hi: [0; 3],
            pseudo_ang: [0; 3],
        });
    }

    scratch.prepared.clear();
    let mut contacts_solved = 0usize;
    for (manifold_idx, (m, &(slot_a, slot_b))) in
        manifolds.iter().zip(active_pairs.iter()).enumerate()
    {
        if m.len == 0 {
            continue;
        }
        contacts_solved += m.len;
        scratch.prepared.push(prepare_manifold(
            manifold_idx,
            bodies,
            active,
            &scratch.work,
            m,
            slot_a,
            slot_b,
            settings,
        ));
    }

    // 1. Warm start from cached normal & tangent impulses.
    for pm in &scratch.prepared {
        let m = &manifolds[pm.manifold_idx];
        for pi in 0..pm.len {
            let c = &m.points[pi];
            if c.normal_impulse != 0 {
                pm.apply_axis(&mut scratch.work, pi, 0, c.normal_impulse, false);
            }
            if c.tangent_impulse[0] != 0 {
                pm.apply_axis(&mut scratch.work, pi, 1, c.tangent_impulse[0], false);
            }
            if c.tangent_impulse[1] != 0 {
                pm.apply_axis(&mut scratch.work, pi, 2, c.tangent_impulse[1], false);
            }
        }
    }

    // 2. Velocity Sequential Impulses iterations.
    for _ in 0..settings.velocity_iterations {
        for pm in &scratch.prepared {
            solve_velocity_manifold(&mut scratch.work, pm, &mut manifolds[pm.manifold_idx]);
        }
    }
    // 2b. LCP complementarity convergence for inelastic multi-point impacts (ADR-0144): when
    // `restitution_bias == 0`, multi-corner Gauss-Seidel can leave a tiny `+v_n` overshoot on
    // high-speed flat impacts (`j_n > 0 && v_n > 0`). Converge normal impulses cleanly to zero.
    for pm in &scratch.prepared {
        if pm.len <= 1 || (0..pm.len).any(|pi| pm.points[pi].restitution_bias > 0) {
            continue;
        }
        let m = &mut manifolds[pm.manifold_idx];
        for _ in 0..16 {
            let mut overshoot = false;
            for pi in 0..pm.len {
                let p = &pm.points[pi];
                let c = &mut m.points[pi];
                let v_rel = rel_vel_work(&scratch.work, pm.idx_a, pm.idx_b, p.r_a, p.r_b);
                let v_n = shr_round(dot64(v_rel, pm.axes[0]), Q30_SHIFT) as i64;
                if c.normal_impulse > 0 && v_n > (1 << (VEL_SUB_SHIFT - 2)) {
                    overshoot = true;
                }
                let dj = shr_round(i128::from(-v_n) * p.eff_m[0], EFF_MASS_SHIFT);
                let new_jn = (c.normal_impulse + dj).max(0);
                let delta_jn = new_jn - c.normal_impulse;
                c.normal_impulse = new_jn;
                if delta_jn != 0 {
                    pm.apply_axis(&mut scratch.work, pi, 0, delta_jn, false);
                }
            }
            if !overshoot {
                break;
            }
        }
    }

    // 3. Split-impulse position stabilization iterations (zero energy injection into lin/ang vel).
    for _ in 0..settings.position_iterations {
        for pm in &mut scratch.prepared {
            solve_position_manifold(&mut scratch.work, pm);
        }
    }

    // 4. Write solved velocities back and integrate positions/orientations (refreshing rot_mat).
    for (&bi, w) in active.iter().zip(scratch.work.iter()) {
        let b = &mut bodies[bi];
        if b.sleeping {
            continue;
        }
        for k in 0..3 {
            b.lin_vel.0[k] = shr_round(i128::from(w.lin_hi[k]), VEL_SUB_SHIFT) as i64;
            let step = shr_round(
                i128::from(w.lin_hi[k]) + i128::from(w.pseudo_lin_hi[k]),
                VEL_SUB_SHIFT,
            ) as i64;
            b.pos.0[k] = b.pos.0[k].saturating_add(step);
        }
        b.ang_vel = w.ang;
        let total_ang = [0, 1, 2].map(|k| {
            i64::from(w.ang[k])
                .saturating_add(i64::from(w.pseudo_ang[k]))
                .clamp(-2 * ANG_ONE, 2 * ANG_ONE) as i32
        });
        b.rot_q30 = integrate_quat_q30(b.rot_q30, total_ang);
        b.rot_mat = quat_q30_matrix(b.rot_q30);
    }

    contacts_solved
}

/// Precomputes tangent basis, effective masses (with `<= 16:1` mass ratio clamp), and biases.
#[allow(
    clippy::too_many_arguments,
    reason = "manifold setup borrows active body slices, inertia work and solver settings apart"
)]
fn prepare_manifold(
    manifold_idx: usize,
    bodies: &[RigidBody],
    active: &[usize],
    work: &[BodyWork],
    m: &Manifold,
    slot_a: Option<usize>,
    slot_b: usize,
    settings: &SolverSettings,
) -> PreparedManifold {
    let (t1, t2) = tangent_basis(m.normal);
    let body_a = slot_a.map(|sa| &bodies[active[sa]]);
    let body_b = &bodies[active[slot_b]];
    let (raw_im_a, raw_ii_a) = match (slot_a, body_a) {
        (Some(sa), Some(ba)) if !ba.sleeping => (ba.inv_mass, work[sa].inv_i_world),
        _ => (0, [[0; 3]; 3]),
    };
    let (raw_im_b, raw_ii_b) = if !body_b.sleeping {
        (body_b.inv_mass, work[slot_b].inv_i_world)
    } else {
        (0, [[0; 3]; 3])
    };
    let (inv_m_a, inv_i_a, inv_m_b, inv_i_b) =
        clamp_mass_ratio(raw_im_a, raw_ii_a, raw_im_b, raw_ii_b);
    let axes = [m.normal, t1, t2];
    let lin_vec = |inv_m: i64, dir: [i64; 3]| -> [i64; 3] {
        if inv_m == 0 {
            return [0; 3];
        }
        [0, 1, 2].map(|k| shr_round(i128::from(inv_m) * i128::from(dir[k]), Q30_SHIFT) as i64)
    };
    let lin_a = axes.map(|d| lin_vec(inv_m_a, d));
    let lin_b = axes.map(|d| lin_vec(inv_m_b, d));
    let eff_shift = (INV_MASS_SHIFT + IMPULSE_SHIFT - VEL_SUB_SHIFT + EFF_MASS_SHIFT) as i32;

    let dummy = PreparedPoint {
        r_a: [0; 3],
        r_b: [0; 3],
        ang_a: [[0; 3]; 3],
        ang_b: [[0; 3]; 3],
        eff_m: [0; 3],
        restitution_bias: 0,
        pos_bias: 0,
        pos_impulse: 0,
    };
    let mut points = [dummy, dummy, dummy, dummy];
    for (pt_slot, c) in points.iter_mut().zip(m.points.iter()).take(m.len) {
        let r_a = match body_a {
            Some(ba) => [0, 1, 2].map(|k| c.point.0[k] - ba.pos.0[k]),
            None => [0; 3],
        };
        let r_b = [0, 1, 2].map(|k| c.point.0[k] - body_b.pos.0[k]);
        let mut ang_a = [[0i64; 3]; 3];
        let mut ang_b = [[0i64; 3]; 3];
        let mut eff_m = [0i128; 3];
        for axis_i in 0..3 {
            let (k_val, aa, ab) =
                eff_inv_mass_and_ang(inv_m_a, &inv_i_a, r_a, inv_m_b, &inv_i_b, r_b, axes[axis_i]);
            ang_a[axis_i] = aa;
            ang_b[axis_i] = ab;
            eff_m[axis_i] = mul_pow2_div_round(1, eff_shift, k_val);
        }

        let v_rel = rel_vel_work(work, slot_a, slot_b, r_a, r_b);
        let v_n = shr_round(dot64(v_rel, m.normal), Q30_SHIFT) as i64;
        let rest_thresh_hi = settings.restitution_threshold << VEL_SUB_SHIFT;
        // Clamp elastic restitution to zero when Hertzian normal impact stress reaches
        // compressive yield so falling masonry thuds dead without bouncing (ADR-0144).
        let yielded = if m.yield_strength > 0 && v_n < -rest_thresh_hi {
            let v_abs = (-i128::from(v_n)) >> VEL_SUB_SHIFT;
            let (eff_mass, area) = match body_a {
                Some(ba) => (
                    i128::from(ba.mass.min(body_b.mass)),
                    i128::from(
                        ba.cross_section_voxels
                            .min(body_b.cross_section_voxels)
                            .max(1),
                    ),
                ),
                None => (
                    i128::from(body_b.mass),
                    i128::from(body_b.cross_section_voxels.max(1)),
                ),
            };
            let stress_hertz =
                ((eff_mass / area) * v_abs * i128::from(m.eff_hardness.max(1))) / (256 * 200);
            stress_hertz >= i128::from(m.yield_strength) * 12
        } else {
            false
        };
        let restitution_bias = if v_n < -rest_thresh_hi && !yielded && m.restitution > 0 {
            shr_round((-i128::from(v_n)) * i128::from(m.restitution), 8) as i64
        } else {
            0
        };
        let excess = (c.penetration - settings.allowed_slop).max(0);
        let pos_bias = (shr_round(
            (i128::from(excess) << VEL_SUB_SHIFT) * i128::from(settings.position_baumgarte),
            8,
        ) as i64)
            .min((FIXED_ONE / 2) << VEL_SUB_SHIFT);

        *pt_slot = PreparedPoint {
            r_a,
            r_b,
            ang_a,
            ang_b,
            eff_m,
            restitution_bias,
            pos_bias,
            pos_impulse: 0,
        };
    }

    PreparedManifold {
        manifold_idx,
        idx_a: slot_a,
        idx_b: slot_b,
        axes,
        lin_a,
        lin_b,
        has_a: inv_m_a > 0,
        has_b: inv_m_b > 0,
        friction: m.friction,
        points,
        len: m.len,
    }
}

/// Clamps dynamic-dynamic effective solver inverse-mass ratio to `<= 16:1`, scaling the lighter
/// body's effective inverse inertia by the same ratio so heavy-on-light stacks stay well-conditioned.
fn clamp_mass_ratio(
    im_a: i64,
    ii_a: Tensor3,
    im_b: i64,
    ii_b: Tensor3,
) -> (i64, Tensor3, i64, Tensor3) {
    if im_a <= 0 || im_b <= 0 {
        return (im_a, ii_a, im_b, ii_b);
    }
    let cap_a = im_b.saturating_mul(MAX_MASS_RATIO);
    if im_a > cap_a {
        let scaled_ii = scale_tensor(ii_a, i128::from(cap_a), i128::from(im_a));
        return (cap_a, scaled_ii, im_b, ii_b);
    }
    let cap_b = im_a.saturating_mul(MAX_MASS_RATIO);
    if im_b > cap_b {
        let scaled_ii = scale_tensor(ii_b, i128::from(cap_b), i128::from(im_b));
        return (im_a, ii_a, cap_b, scaled_ii);
    }
    (im_a, ii_a, im_b, ii_b)
}

/// Scales every entry of `t` by `num / den`.
fn scale_tensor(t: Tensor3, num: i128, den: i128) -> Tensor3 {
    let mut out = [[0i128; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            // Shift down if needed to prevent i128 overflow on extreme tensors.
            let mut v = t[r][c];
            let mut shift = 0u32;
            while v.unsigned_abs() > (1u128 << 62) {
                v >>= 1;
                shift += 1;
            }
            out[r][c] = div_round(v * num, den) << shift;
        }
    }
    out
}

/// Deterministic orthonormal tangent basis `(t1, t2)` perpendicular to unit normal `n` (`Q30`).
fn tangent_basis(n: [i64; 3]) -> ([i64; 3], [i64; 3]) {
    let ax = n[0].abs();
    let ay = n[1].abs();
    let az = n[2].abs();
    let basis = if ax <= ay && ax <= az {
        [Q30_ONE, 0, 0]
    } else if ay <= az {
        [0, Q30_ONE, 0]
    } else {
        [0, 0, Q30_ONE]
    };
    let t1_raw = cross64(n, basis).map(|c| shr_round(c, Q30_SHIFT));
    let t1 = normalize_vec_q30(t1_raw).unwrap_or([Q30_ONE, 0, 0]);
    let t2_raw = cross64(n, t1).map(|c| shr_round(c, Q30_SHIFT));
    let t2 = normalize_vec_q30(t2_raw).unwrap_or([0, Q30_ONE, 0]);
    (t1, t2)
}

/// Effective inverse mass `K = inv_m_a + inv_m_b + ang_a + ang_b` at scale `2^48 / mass`,
/// together with precomputed angular impulse factors `inv_I * (r x dir) >> 24` for both bodies.
fn eff_inv_mass_and_ang(
    inv_m_a: i64,
    inv_i_a: &Tensor3,
    r_a: [i64; 3],
    inv_m_b: i64,
    inv_i_b: &Tensor3,
    r_b: [i64; 3],
    dir: [i64; 3],
) -> (i128, [i64; 3], [i64; 3]) {
    let body_term = |inv_i: &Tensor3, r: [i64; 3]| -> (i128, [i64; 3]) {
        let rn = cross64(r, dir).map(|c| shr_round(c, Q30_SHIFT));
        let i_rn = tensor_mul_vec(inv_i, rn);
        let i_rn_x_r = cross128(i_rn, r.map(i128::from));
        let proj = i_rn_x_r[0] * i128::from(dir[0])
            + i_rn_x_r[1] * i128::from(dir[1])
            + i_rn_x_r[2] * i128::from(dir[2]);
        let k_ang = shr_round(proj, Q30_SHIFT + INERTIA_TO_MASS_SHIFT).max(0);
        let ang_j = [0, 1, 2].map(|c| {
            shr_round(i_rn[c], ANG_JACOBIAN_SHIFT).clamp(i128::from(i64::MIN), i128::from(i64::MAX))
                as i64
        });
        (k_ang, ang_j)
    };
    let mut k = i128::from(inv_m_a) + i128::from(inv_m_b);
    let ang_a = if inv_m_a > 0 {
        let (ka, aa) = body_term(inv_i_a, r_a);
        k += ka;
        aa
    } else {
        [0; 3]
    };
    let ang_b = if inv_m_b > 0 {
        let (kb, ab) = body_term(inv_i_b, r_b);
        k += kb;
        ab
    } else {
        [0; 3]
    };
    (k.max(1), ang_a, ang_b)
}

/// Relative velocity `v_b(r_b) - v_a(r_a)` at contact point in `Fixed3 << VEL_SUB_SHIFT / tick`.
#[inline]
fn rel_vel_work(
    work: &[BodyWork],
    idx_a: Option<usize>,
    idx_b: usize,
    r_a: [i64; 3],
    r_b: [i64; 3],
) -> [i64; 3] {
    let vb = point_vel_hi(work[idx_b].lin_hi, work[idx_b].ang, r_b);
    let va = match idx_a {
        Some(ia) => point_vel_hi(work[ia].lin_hi, work[ia].ang, r_a),
        None => [0; 3],
    };
    [vb[0] - va[0], vb[1] - va[1], vb[2] - va[2]]
}

/// Velocity of a point at lever arm `r` (`Fixed3`) in `Fixed3 << VEL_SUB_SHIFT / tick`.
#[inline]
fn point_vel_hi(lin_hi: [i64; 3], ang: [i32; 3], r: [i64; 3]) -> [i64; 3] {
    let wr = cross64(ang.map(i64::from), r);
    let wr_shift = ANG_SHIFT - VEL_SUB_SHIFT;
    [
        lin_hi[0] + shr_round(wr[0], wr_shift) as i64,
        lin_hi[1] + shr_round(wr[1], wr_shift) as i64,
        lin_hi[2] + shr_round(wr[2], wr_shift) as i64,
    ]
}

/// One Sequential Impulses velocity iteration over a prepared manifold.
fn solve_velocity_manifold(work: &mut [BodyWork], pm: &PreparedManifold, m: &mut Manifold) {
    for pi in 0..pm.len {
        let p = &pm.points[pi];
        let c = &mut m.points[pi];

        // Normal constraint.
        let v_rel = rel_vel_work(work, pm.idx_a, pm.idx_b, p.r_a, p.r_b);
        let v_n = shr_round(dot64(v_rel, pm.axes[0]), Q30_SHIFT) as i64;
        let dj = shr_round(
            i128::from(p.restitution_bias - v_n) * p.eff_m[0],
            EFF_MASS_SHIFT,
        );
        let new_jn = (c.normal_impulse + dj).max(0);
        let delta_jn = new_jn - c.normal_impulse;
        c.normal_impulse = new_jn;
        if delta_jn != 0 {
            pm.apply_axis(work, pi, 0, delta_jn, false);
        }

        // Isotropic Coulomb friction cone across (t1, t2).
        let max_f = shr_round(c.normal_impulse * i128::from(pm.friction), 8);
        if max_f <= 0 {
            continue;
        }
        let v_rel = rel_vel_work(work, pm.idx_a, pm.idx_b, p.r_a, p.r_b);
        let vt1 = shr_round(dot64(v_rel, pm.axes[1]), Q30_SHIFT) as i64;
        let vt2 = shr_round(dot64(v_rel, pm.axes[2]), Q30_SHIFT) as i64;
        let dj1 = shr_round((-i128::from(vt1)) * p.eff_m[1], EFF_MASS_SHIFT);
        let dj2 = shr_round((-i128::from(vt2)) * p.eff_m[2], EFF_MASS_SHIFT);
        let (new_t1, new_t2) = clamp_friction_cone(
            c.tangent_impulse[0] + dj1,
            c.tangent_impulse[1] + dj2,
            max_f,
        );
        let dt1 = new_t1 - c.tangent_impulse[0];
        let dt2 = new_t2 - c.tangent_impulse[1];
        c.tangent_impulse = [new_t1, new_t2];
        if dt1 != 0 {
            pm.apply_axis(work, pi, 1, dt1, false);
        }
        if dt2 != 0 {
            pm.apply_axis(work, pi, 2, dt2, false);
        }
    }
}

/// Clamps `(tx, ty)` into the circular Coulomb friction cone of radius `max_f` without overflow.
fn clamp_friction_cone(tx: i128, ty: i128, max_f: i128) -> (i128, i128) {
    if max_f <= 0 {
        return (0, 0);
    }
    let ax = tx.unsigned_abs();
    let ay = ty.unsigned_abs();
    let limit = max_f.unsigned_abs();
    // Fast-path: L1 norm <= limit guarantees L2 norm <= limit without isqrt.
    if ax.saturating_add(ay) <= limit {
        return (tx, ty);
    }
    let mut sx = ax;
    let mut sy = ay;
    let mut shift = 0u32;
    while sx >= (1u128 << 62) || sy >= (1u128 << 62) {
        sx >>= 1;
        sy >>= 1;
        shift += 1;
    }
    let mag = isqrt(sx * sx + sy * sy) << shift;
    if mag <= limit || mag == 0 {
        return (tx, ty);
    }
    let scale_axis = |v: i128| -> i128 {
        let mut num = v.unsigned_abs();
        let mut den = mag;
        let mut lim = limit;
        while num >= (1u128 << 62) && lim >= (1u128 << 62) {
            num >>= 1;
            den >>= 1;
        }
        let mut s = 0u32;
        while num.saturating_mul(lim) == u128::MAX || (num != 0 && lim > u128::MAX / num) {
            lim >>= 1;
            den >>= 1;
            s += 1;
            if s > 64 {
                break;
            }
        }
        let q = (num * lim).checked_div(den).unwrap_or(0);
        if v < 0 { -(q as i128) } else { q as i128 }
    };
    (scale_axis(tx), scale_axis(ty))
}

/// One split-impulse pseudo-velocity iteration over a prepared manifold.
fn solve_position_manifold(work: &mut [BodyWork], pm: &mut PreparedManifold) {
    for pi in 0..pm.len {
        let p = &pm.points[pi];
        if p.pos_bias <= 0 {
            continue;
        }
        let vb = point_vel_hi(
            work[pm.idx_b].pseudo_lin_hi,
            work[pm.idx_b].pseudo_ang,
            p.r_b,
        );
        let va = match pm.idx_a {
            Some(ia) => point_vel_hi(work[ia].pseudo_lin_hi, work[ia].pseudo_ang, p.r_a),
            None => [0; 3],
        };
        let rel = [vb[0] - va[0], vb[1] - va[1], vb[2] - va[2]];
        let pv_n = shr_round(dot64(rel, pm.axes[0]), Q30_SHIFT) as i64;
        let dj = shr_round(i128::from(p.pos_bias - pv_n) * p.eff_m[0], EFF_MASS_SHIFT);
        let new_p = (p.pos_impulse + dj).max(0);
        let delta = new_p - p.pos_impulse;
        pm.points[pi].pos_impulse = new_p;
        if delta != 0 {
            pm.apply_axis(work, pi, 0, delta, true);
        }
    }
}
