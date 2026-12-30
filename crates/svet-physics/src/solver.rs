//! Warm-started fixed-point Sequential Impulses solver with isotropic Coulomb friction,
//! restitution, `<= 16:1` mass-ratio clamping, split-impulse stabilization and sleep detection
//! (ADR-0127).

mod body;

use body::{
    ANG_JACOBIAN_SHIFT, BodyWork, NO_BODY_SLOT, PreparedManifold, PreparedPoint, VEL_SUB_SHIFT,
    pack_ang, pack_eff_m,
};
pub use body::{RigidBody, SolverSettings, SolverStats};
pub(crate) use body::{SolverScratch, shr_round_fast, shr_round_i64_fast};

use svet_world::fixed::isqrt;
use svet_world::{FIXED_ONE, Fixed3, World};

use crate::manifold::world_boxes::{NarrowphaseScratch, generate_world_manifolds};
use crate::manifold::{Manifold, warm_start_manifolds};
use crate::shape::{
    ANG_ONE, ANG_SHIFT, IMPULSE_SHIFT, INERTIA_TO_MASS_SHIFT, INV_MASS_SHIFT, Q30_ONE, Q30_SHIFT,
    Tensor3, cross64, cross128, div_round, dot64, integrate_quat_q30, mul_pow2_div_round,
    normalize_vec_q30, quat_q30_matrix, shr_round, tensor_mul_vec, world_inv_inertia,
};

/// Maximum effective solver mass ratio between two colliding dynamic bodies (Plan 0172).
const MAX_MASS_RATIO: i64 = 16;
/// Fractional precision shift for precomputed effective mass `m_eff = 2^(56 + EFF_MASS_SHIFT) / K`.
const EFF_MASS_SHIFT: u32 = 16;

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
    let mut pairs: Vec<(Option<usize>, usize)> = Vec::new();
    let mut narrow = NarrowphaseScratch::default();
    let materials = world.materials();
    for (ib, b) in bodies.iter().enumerate() {
        if b.sleeping {
            continue;
        }
        let rot = b.rotation_matrix();
        let before = next_manifolds.len();
        generate_world_manifolds(
            world,
            &materials,
            b,
            &rot,
            None,
            &mut narrow,
            &mut next_manifolds,
        );
        pairs.extend(std::iter::repeat_n(
            (None, ib),
            next_manifolds.len() - before,
        ));
    }
    drop(materials);
    warm_start_manifolds(manifolds, &mut next_manifolds);

    let active: Vec<usize> = (0..bodies.len()).collect();
    let mut solver_scratch = SolverScratch::default();
    let contacts_solved = solve_manifolds_active(
        bodies,
        &active,
        &mut next_manifolds,
        &pairs,
        settings,
        &mut solver_scratch,
    );
    for b in bodies.iter_mut() {
        if !b.sleeping {
            update_single_body_sleep(b, settings);
        }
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
    b.lin_vel
        .0
        .iter()
        .all(|&v| v.abs() <= settings.sleep_linear_threshold)
        && b.ang_vel
            .iter()
            .all(|&w| w.abs() <= settings.sleep_angular_threshold)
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
    scratch.inv_i.clear();
    scratch
        .work
        .reserve(active.len().saturating_sub(scratch.work.capacity()));
    scratch
        .inv_i
        .reserve(active.len().saturating_sub(scratch.inv_i.capacity()));
    for &bi in active {
        let b = &bodies[bi];
        let inv_i_world = if b.sleeping || b.inv_mass == 0 {
            [[0; 3]; 3]
        } else {
            world_inv_inertia(&b.rot_mat, &b.inv_inertia_local)
        };
        scratch.inv_i.push(inv_i_world);
        scratch.work.push(BodyWork {
            lin_hi: b.lin_vel.0.map(|v| v << VEL_SUB_SHIFT),
            pseudo_lin_hi: [0; 3],
            ang: b.ang_vel,
            pseudo_ang: [0; 3],
        });
    }

    scratch.prepared.clear();
    scratch.points.clear();
    scratch.ang_overflow.clear();
    scratch.eff_overflow.clear();
    let mut need_pms = 0usize;
    let mut need_pts = 0usize;
    for m in manifolds.iter() {
        if m.len > 0 {
            need_pms += 1;
            need_pts += m.len;
        }
    }
    let grow_pms = if need_pms > scratch.prepared.capacity() {
        need_pms + 8
    } else {
        need_pms
    };
    let grow_pts = if need_pts > scratch.points.capacity() {
        need_pts + 16
    } else {
        need_pts
    };
    scratch.ensure_capacity(active.len(), grow_pms, grow_pts);
    let mut contacts_solved = 0usize;
    for (manifold_idx, (m, &(slot_a, slot_b))) in
        manifolds.iter().zip(active_pairs.iter()).enumerate()
    {
        if m.len == 0 {
            continue;
        }
        contacts_solved += m.len;
        let pm = prepare_manifold(
            manifold_idx,
            bodies,
            active,
            m,
            slot_a,
            slot_b,
            settings,
            scratch,
        );
        scratch.prepared.push(pm);
    }

    // 1. Warm start from cached normal & tangent impulses.
    apply_warm_start_impulses(manifolds, scratch);

    // 2. Velocity Sequential Impulses iterations + inelastic LCP convergence.
    for _ in 0..settings.velocity_iterations {
        for pm in &scratch.prepared {
            let ps = pm.pt_start as usize;
            let pts = &scratch.points[ps..ps + usize::from(pm.len)];
            solve_velocity_manifold(
                &mut scratch.work,
                &scratch.ang_overflow,
                &scratch.eff_overflow,
                pts,
                pm,
                &mut manifolds[pm.manifold_idx as usize],
            );
        }
    }
    converge_inelastic_lcp(manifolds, scratch);

    // 3. Split-impulse position stabilization iterations (zero energy injection into lin/ang vel).
    for p in &mut scratch.points {
        p.set_pos_impulse(0);
    }
    for _ in 0..settings.position_iterations {
        for pm in &scratch.prepared {
            let ps = pm.pt_start as usize;
            let pts = &mut scratch.points[ps..ps + usize::from(pm.len)];
            solve_position_manifold(
                &mut scratch.work,
                &scratch.ang_overflow,
                &scratch.eff_overflow,
                pts,
                pm,
            );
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

/// Applies cached normal and tangent warm-start impulses onto active body velocities.
fn apply_warm_start_impulses(manifolds: &[Manifold], scratch: &mut SolverScratch) {
    for pm in &scratch.prepared {
        let m = &manifolds[pm.manifold_idx as usize];
        let ps = pm.pt_start as usize;
        let pts = &scratch.points[ps..ps + usize::from(pm.len)];
        for (pi, p) in pts.iter().enumerate() {
            let c = &m.points[pi];
            if c.normal_impulse != 0 {
                pm.apply_axis(
                    &mut scratch.work,
                    &scratch.ang_overflow,
                    p,
                    0,
                    c.normal_impulse,
                    false,
                );
            }
            if c.tangent_impulse[0] != 0 {
                pm.apply_axis(
                    &mut scratch.work,
                    &scratch.ang_overflow,
                    p,
                    1,
                    c.tangent_impulse[0],
                    false,
                );
            }
            if c.tangent_impulse[1] != 0 {
                pm.apply_axis(
                    &mut scratch.work,
                    &scratch.ang_overflow,
                    p,
                    2,
                    c.tangent_impulse[1],
                    false,
                );
            }
        }
    }
}

/// LCP complementarity convergence for inelastic multi-point impacts (ADR-0144): eliminates
/// tiny `+v_n` Gauss-Seidel overshoot (`j_n > 0 && v_n > 0`) when `restitution_bias == 0`.
fn converge_inelastic_lcp(manifolds: &mut [Manifold], scratch: &mut SolverScratch) {
    for pm in &scratch.prepared {
        let ps = pm.pt_start as usize;
        let pts = &scratch.points[ps..ps + usize::from(pm.len)];
        if pm.len <= 1 || pts.iter().any(|p| p.restitution_bias > 0) {
            continue;
        }
        let m = &mut manifolds[pm.manifold_idx as usize];
        let normal = pm.axes[0];
        let slot_a = pm.slot_a();
        let slot_b = pm.idx_b as usize;
        for _ in 0..16 {
            let mut overshoot = false;
            for (pi, p) in pts.iter().enumerate() {
                let c = &mut m.points[pi];
                let v_rel = rel_vel_work_i32(&scratch.work, slot_a, slot_b, p.r_a, p.r_b);
                let v_n = dot_axis_q30(v_rel, normal);
                if c.normal_impulse > 0 && v_n > (1 << (VEL_SUB_SHIFT - 2)) {
                    overshoot = true;
                }
                let dj = shr_round_fast::<EFF_MASS_SHIFT>(
                    i128::from(-v_n) * p.eff_mass(&scratch.eff_overflow, 0),
                );
                let new_jn = (c.normal_impulse + dj).max(0);
                let delta_jn = new_jn - c.normal_impulse;
                c.normal_impulse = new_jn;
                if delta_jn != 0 {
                    pm.apply_axis(
                        &mut scratch.work,
                        &scratch.ang_overflow,
                        p,
                        0,
                        delta_jn,
                        false,
                    );
                }
            }
            if !overshoot {
                break;
            }
        }
    }
}

/// Precomputes tangent basis, effective masses (with `<= 16:1` mass ratio clamp), and biases.
#[allow(
    clippy::too_many_arguments,
    reason = "manifold setup borrows active body slices, solver settings and scratch apart"
)]
fn prepare_manifold(
    manifold_idx: usize,
    bodies: &[RigidBody],
    active: &[usize],
    m: &Manifold,
    slot_a: Option<usize>,
    slot_b: usize,
    settings: &SolverSettings,
    scratch: &mut SolverScratch,
) -> PreparedManifold {
    let (t1, t2) = tangent_basis(m.normal);
    let body_a = slot_a.map(|sa| &bodies[active[sa]]);
    let body_b = &bodies[active[slot_b]];
    let (raw_im_a, raw_ii_a) = match (slot_a, body_a) {
        (Some(sa), Some(ba)) if !ba.sleeping => (ba.inv_mass, scratch.inv_i[sa]),
        _ => (0, [[0; 3]; 3]),
    };
    let (raw_im_b, raw_ii_b) = if !body_b.sleeping {
        (body_b.inv_mass, scratch.inv_i[slot_b])
    } else {
        (0, [[0; 3]; 3])
    };
    let (inv_m_a, inv_i_a, inv_m_b, inv_i_b) =
        clamp_mass_ratio(raw_im_a, raw_ii_a, raw_im_b, raw_ii_b);
    let axes = [m.normal, t1, t2];
    let eff_shift = (INV_MASS_SHIFT + IMPULSE_SHIFT - VEL_SUB_SHIFT + EFF_MASS_SHIFT) as i32;

    let pt_start = scratch.points.len();
    for c in m.points.iter().take(m.len) {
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

        let v_rel = rel_vel_work(&scratch.work, slot_a, slot_b, r_a, r_b);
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

        let clamp_i32 = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        scratch.points.push(PreparedPoint {
            eff_m: pack_eff_m(eff_m, &mut scratch.eff_overflow),
            r_a: r_a.map(clamp_i32),
            r_b: r_b.map(clamp_i32),
            ang_a: pack_ang(ang_a, &mut scratch.ang_overflow),
            ang_b: pack_ang(ang_b, &mut scratch.ang_overflow),
            restitution_bias: clamp_i32(restitution_bias),
            pos_bias: clamp_i32(pos_bias),
        });
    }

    let clamp_axis =
        |d: [i64; 3]| d.map(|c| c.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
    PreparedManifold {
        axes: axes.map(clamp_axis),
        inv_m_a,
        inv_m_b,
        manifold_idx: manifold_idx as u32,
        idx_a: slot_a.map_or(NO_BODY_SLOT, |s| s as u32),
        idx_b: slot_b as u32,
        pt_start: pt_start as u32,
        len: m.len as u8,
        has_a: inv_m_a > 0,
        has_b: inv_m_b > 0,
        friction: m.friction,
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
    let [ax, ay, az] = n.map(i64::abs);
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

/// Fast 64-bit relative velocity `v_b(r_b) - v_a(r_a)` for `i32` lever arms.
#[inline(always)]
fn rel_vel_work_i32(
    work: &[BodyWork],
    idx_a: Option<usize>,
    idx_b: usize,
    r_a: [i32; 3],
    r_b: [i32; 3],
) -> [i64; 3] {
    let vb = point_vel_hi_i32(work[idx_b].lin_hi, work[idx_b].ang, r_b);
    match idx_a {
        Some(ia) => {
            let va = point_vel_hi_i32(work[ia].lin_hi, work[ia].ang, r_a);
            [vb[0] - va[0], vb[1] - va[1], vb[2] - va[2]]
        }
        None => vb,
    }
}

/// Pure 64-bit point velocity when `|ang| < 2^29` (`2 * ANG_ONE = 2^17`), falling back to `i128`.
#[inline(always)]
fn point_vel_hi_i32(lin_hi: [i64; 3], ang: [i32; 3], r: [i32; 3]) -> [i64; 3] {
    const WR_SHIFT: u32 = ANG_SHIFT - VEL_SUB_SHIFT;
    if (ang[0].unsigned_abs() | ang[1].unsigned_abs() | ang[2].unsigned_abs()) < (1 << 29) {
        let [wx, wy, wz] = ang.map(i64::from);
        let [rx, ry, rz] = r.map(i64::from);
        [
            lin_hi[0] + shr_round_i64_fast::<WR_SHIFT>(wy * rz - wz * ry),
            lin_hi[1] + shr_round_i64_fast::<WR_SHIFT>(wz * rx - wx * rz),
            lin_hi[2] + shr_round_i64_fast::<WR_SHIFT>(wx * ry - wy * rx),
        ]
    } else {
        point_vel_hi(lin_hi, ang, r.map(i64::from))
    }
}

/// Pure 64-bit `shr_round(dot(v_rel, axis_q30), 30)` when `|v_rel| < 2^30`, falling back to `i128`.
#[inline(always)]
fn dot_axis_q30(v_rel: [i64; 3], axis: [i32; 3]) -> i64 {
    if (v_rel[0].unsigned_abs() | v_rel[1].unsigned_abs() | v_rel[2].unsigned_abs()) < (1 << 30) {
        let d = v_rel[0] * i64::from(axis[0])
            + v_rel[1] * i64::from(axis[1])
            + v_rel[2] * i64::from(axis[2]);
        shr_round_i64_fast::<Q30_SHIFT>(d)
    } else {
        shr_round_fast::<Q30_SHIFT>(dot64(v_rel, axis.map(i64::from))) as i64
    }
}

/// One Sequential Impulses velocity iteration over a prepared manifold.
fn solve_velocity_manifold(
    work: &mut [BodyWork],
    ang_ovf: &[[[i64; 3]; 3]],
    eff_ovf: &[[i128; 3]],
    pts: &[PreparedPoint],
    pm: &PreparedManifold,
    m: &mut Manifold,
) {
    let normal = pm.axes[0];
    let t1 = pm.axes[1];
    let t2 = pm.axes[2];
    let slot_a = pm.slot_a();
    let slot_b = pm.idx_b as usize;
    for (pi, p) in pts.iter().enumerate() {
        let c = &mut m.points[pi];

        // Normal constraint.
        let v_rel = rel_vel_work_i32(work, slot_a, slot_b, p.r_a, p.r_b);
        let v_n = dot_axis_q30(v_rel, normal);
        let dj = shr_round_fast::<EFF_MASS_SHIFT>(
            i128::from(i64::from(p.restitution_bias) - v_n) * p.eff_mass(eff_ovf, 0),
        );
        let new_jn = (c.normal_impulse + dj).max(0);
        let delta_jn = new_jn - c.normal_impulse;
        c.normal_impulse = new_jn;
        if delta_jn != 0 {
            pm.apply_axis(work, ang_ovf, p, 0, delta_jn, false);
        }

        // Isotropic Coulomb friction cone across (t1, t2).
        if c.normal_impulse <= 0 || pm.friction == 0 {
            continue;
        }
        let max_f = shr_round_fast::<8>(c.normal_impulse * i128::from(pm.friction));
        if max_f <= 0 {
            continue;
        }
        let v_rel = rel_vel_work_i32(work, slot_a, slot_b, p.r_a, p.r_b);
        let vt1 = dot_axis_q30(v_rel, t1);
        let vt2 = dot_axis_q30(v_rel, t2);
        let dj1 = shr_round_fast::<EFF_MASS_SHIFT>((-i128::from(vt1)) * p.eff_mass(eff_ovf, 1));
        let dj2 = shr_round_fast::<EFF_MASS_SHIFT>((-i128::from(vt2)) * p.eff_mass(eff_ovf, 2));
        let (new_t1, new_t2) = clamp_friction_cone(
            c.tangent_impulse[0] + dj1,
            c.tangent_impulse[1] + dj2,
            max_f,
        );
        let dt1 = new_t1 - c.tangent_impulse[0];
        let dt2 = new_t2 - c.tangent_impulse[1];
        c.tangent_impulse = [new_t1, new_t2];
        if dt1 != 0 {
            pm.apply_axis(work, ang_ovf, p, 1, dt1, false);
        }
        if dt2 != 0 {
            pm.apply_axis(work, ang_ovf, p, 2, dt2, false);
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
    let (mut sx, mut sy, mut shift) = (ax, ay, 0u32);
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
fn solve_position_manifold(
    work: &mut [BodyWork],
    ang_ovf: &[[[i64; 3]; 3]],
    eff_ovf: &[[i128; 3]],
    pts: &mut [PreparedPoint],
    pm: &PreparedManifold,
) {
    let slot_a = pm.slot_a();
    let slot_b = pm.idx_b as usize;
    let normal = pm.axes[0];
    for p in pts.iter_mut() {
        if p.pos_bias <= 0 {
            continue;
        }
        let vb = point_vel_hi_i32(work[slot_b].pseudo_lin_hi, work[slot_b].pseudo_ang, p.r_b);
        let rel = match slot_a {
            Some(ia) => {
                let va = point_vel_hi_i32(work[ia].pseudo_lin_hi, work[ia].pseudo_ang, p.r_a);
                [vb[0] - va[0], vb[1] - va[1], vb[2] - va[2]]
            }
            None => vb,
        };
        let pv_n = dot_axis_q30(rel, normal);
        let dj = shr_round_fast::<EFF_MASS_SHIFT>(
            i128::from(i64::from(p.pos_bias) - pv_n) * p.eff_mass(eff_ovf, 0),
        );
        let cur_p = p.pos_impulse();
        let new_p = (i128::from(cur_p) + dj).clamp(0, i128::from(i64::MAX)) as i64;
        let delta = i128::from(new_p) - i128::from(cur_p);
        p.set_pos_impulse(new_p);
        if delta != 0 {
            pm.apply_axis(work, ang_ovf, &*p, 0, delta, true);
        }
    }
}
