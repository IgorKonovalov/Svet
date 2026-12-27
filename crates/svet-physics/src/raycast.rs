//! Exact fixed-point raycast against off-grid rigid bodies (`BodyWorld::raycast`,
//! `Host::raycast_body`; ADR-0137, Plan 0195 Phase 3).

use svet_world::log::BodyHit;
use svet_world::{AIR, FIXED_ONE, Fixed3};

use crate::shape::{Q30_ONE, Q30_SHIFT, rotate_q30, shr_round};
use crate::world::BodyWorld;

/// Raycasts every live rigid body in `bw` along `origin + dir * t / 256`, `0 <= t <= max_t`.
/// Uses AABB broadphase pruning followed by exact inverse-pose integer 3D DDA inside candidate
/// body prefabs. Returns `(closest_hit, deterministic_step_count)`.
pub(crate) fn raycast_bodies(
    bw: &BodyWorld,
    origin: Fixed3,
    dir: [i64; 3],
    max_t: i64,
) -> (Option<BodyHit>, u64) {
    if max_t < 0 || dir == [0, 0, 0] || bw.bodies().is_empty() {
        return (None, 0);
    }
    let bodies = bw.bodies();
    let aabbs = bw.aabbs();
    let mut steps = 0u64;

    // 1. Broadphase slab filter across all live body AABBs.
    let mut candidates: Vec<(i64, usize)> = Vec::new();
    for (idx, &(lo, hi)) in aabbs.iter().enumerate() {
        steps = steps.saturating_add(1);
        if let Some(t_enter) = ray_aabb_enter(origin.0, dir, lo, hi, max_t) {
            candidates.push((t_enter, idx));
        }
    }
    if candidates.is_empty() {
        return (None, steps);
    }
    candidates.sort_unstable_by_key(|&(t_enter, idx)| (t_enter, bodies[idx].id));

    // 2. Inverse-pose local voxel DDA in near-to-far order with early-out.
    let mut best: Option<BodyHit> = None;
    let mut best_t = max_t;
    for (t_enter, idx) in candidates {
        if t_enter > best_t {
            break;
        }
        let body = &bodies[idx];
        let Some(prefab) = bw.prefab_of(body.id) else {
            continue;
        };
        let (hit, dda_steps) = raycast_single_body(body, prefab, origin, dir, best_t);
        steps = steps.saturating_add(dda_steps);
        if let Some(h) = hit {
            let better = match best {
                None => true,
                Some(prev) => {
                    h.t_fixed < prev.t_fixed
                        || (h.t_fixed == prev.t_fixed && h.body_id < prev.body_id)
                }
            };
            if better {
                best_t = h.t_fixed;
                best = Some(h);
            }
        }
    }
    (best, steps)
}

/// Conservative integer slab test returning a lower-bound `t_enter >= 0` when the ray
/// `origin + dir * t / 256` (`0 <= t <= max_t`) intersects `[lo, hi]`.
fn ray_aabb_enter(
    origin: [i64; 3],
    dir: [i64; 3],
    lo: [i64; 3],
    hi: [i64; 3],
    max_t: i64,
) -> Option<i64> {
    let mut t_min: i128 = 0;
    let mut t_max: i128 = i128::from(max_t);
    for k in 0..3 {
        let o = i128::from(origin[k]);
        let d = i128::from(dir[k]);
        let bmin = i128::from(lo[k]);
        let bmax = i128::from(hi[k]);
        if d == 0 {
            if o < bmin || o > bmax {
                return None;
            }
            continue;
        }
        let (axis_min, axis_max) = if d > 0 {
            let a = (bmin - o) * i128::from(FIXED_ONE);
            let b = (bmax - o) * i128::from(FIXED_ONE);
            (a.div_euclid(d), (b + d - 1).div_euclid(d))
        } else {
            let ad = -d;
            let a = (o - bmax) * i128::from(FIXED_ONE);
            let b = (o - bmin) * i128::from(FIXED_ONE);
            (a.div_euclid(ad), (b + ad - 1).div_euclid(ad))
        };
        t_min = t_min.max(axis_min);
        t_max = t_max.min(axis_max);
        if t_min > t_max {
            return None;
        }
    }
    Some(t_min.clamp(0, i128::from(max_t)) as i64)
}

/// Exact rational local-space 3D DDA inside one body's [`svet_world::Prefab`].
fn raycast_single_body(
    body: &crate::solver::RigidBody,
    prefab: &svet_world::Prefab,
    origin: Fixed3,
    dir: [i64; 3],
    max_t: i64,
) -> (Option<BodyHit>, u64) {
    let rot = &body.rot_mat;
    let rel = [
        origin.0[0] - body.pos.0[0],
        origin.0[1] - body.pos.0[1],
        origin.0[2] - body.pos.0[2],
    ];
    let local_o = [0, 1, 2].map(|c| {
        let dot = i128::from(rot[0][c]) * i128::from(rel[0])
            + i128::from(rot[1][c]) * i128::from(rel[1])
            + i128::from(rot[2][c]) * i128::from(rel[2]);
        body.com_local[c] + shr_round(dot, Q30_SHIFT) as i64
    });
    let local_d = [0, 1, 2].map(|c| {
        let dot = i128::from(rot[0][c]) * i128::from(dir[0])
            + i128::from(rot[1][c]) * i128::from(dir[1])
            + i128::from(rot[2][c]) * i128::from(dir[2]);
        shr_round(dot, Q30_SHIFT) as i64
    });
    if local_d == [0, 0, 0] {
        return (None, 1);
    }

    let size = prefab.size();
    let Some(entry) = local_box_entry(local_o, local_d, size, max_t) else {
        return (None, 1);
    };
    let (mut cur_num, mut cur_den, mut cur_face) = (entry.num, entry.den, entry.face);

    // Determine initial voxel inside [0..size).
    let mut v = [0i32; 3];
    for k in 0..3 {
        let lim = size[k] as i32;
        if let Some((ax, sign)) = cur_face
            && ax == k
        {
            v[k] = if sign < 0 { 0 } else { lim - 1 };
            continue;
        }
        let coord_num = i128::from(local_o[k]) * cur_den * i128::from(FIXED_ONE)
            + i128::from(local_d[k]) * cur_num;
        let denom = cur_den * i128::from(FIXED_ONE) * i128::from(FIXED_ONE);
        let mut cell = coord_num.div_euclid(denom) as i32;
        if local_d[k] < 0 && coord_num.rem_euclid(denom) == 0 && cell == lim {
            cell -= 1;
        }
        v[k] = cell.clamp(0, lim - 1);
    }

    let max_steps = u64::from(size[0])
        .saturating_add(u64::from(size[1]))
        .saturating_add(u64::from(size[2]))
        .saturating_add(4);
    let mut steps = 0u64;

    while steps < max_steps {
        steps += 1;
        let t_fixed = cur_num.div_euclid(cur_den) as i64;
        if t_fixed > max_t {
            break;
        }
        if let Some(mat) = prefab.get(v)
            && mat != AIR
        {
            let n_local = match cur_face {
                Some((ax, sign)) => {
                    let mut n = [0i64; 3];
                    n[ax] = sign * Q30_ONE;
                    n
                }
                None => dominant_axis_normal(local_d),
            };
            let normal = rotate_q30(rot, n_local);
            return (
                Some(BodyHit {
                    body_id: body.id.0,
                    t_fixed: t_fixed.max(0),
                    local_voxel: v,
                    normal,
                    material: mat,
                }),
                steps,
            );
        }

        // Advance to the nearest next voxel boundary plane across axes with non-zero local_d.
        let mut next: Option<(usize, i32, i64, i128, i128)> = None;
        for k in 0..3 {
            let d = i128::from(local_d[k]);
            if d == 0 {
                continue;
            }
            let (step, face_sign, num, den) = if d > 0 {
                let plane = (i128::from(v[k]) + 1) * i128::from(FIXED_ONE);
                (
                    1i32,
                    -1i64,
                    (plane - i128::from(local_o[k])) * i128::from(FIXED_ONE),
                    d,
                )
            } else {
                let plane = i128::from(v[k]) * i128::from(FIXED_ONE);
                (
                    -1i32,
                    1i64,
                    (i128::from(local_o[k]) - plane) * i128::from(FIXED_ONE),
                    -d,
                )
            };
            let take = match next {
                None => true,
                Some((_, _, _, bn, bd)) => num * bd < bn * den,
            };
            if take {
                next = Some((k, step, face_sign, num, den));
            }
        }
        let Some((ax, step, face_sign, n_num, n_den)) = next else {
            break;
        };
        v[ax] += step;
        if v[ax] < 0 || v[ax] >= size[ax] as i32 {
            break;
        }
        cur_num = n_num.max(0);
        cur_den = n_den;
        cur_face = Some((ax, face_sign));
    }

    (None, steps)
}

struct BoxEntry {
    num: i128,
    den: i128,
    face: Option<(usize, i64)>,
}

/// Exact rational entry of ray `local_o + local_d * t / 256` against `[0..size[k]*256]`
/// clamped to `[0..=max_t]`.
fn local_box_entry(
    local_o: [i64; 3],
    local_d: [i64; 3],
    size: [u32; 3],
    max_t: i64,
) -> Option<BoxEntry> {
    let mut en_num = 0i128;
    let mut en_den = 1i128;
    let mut ex_num = i128::from(max_t);
    let mut ex_den = 1i128;
    let mut face: Option<(usize, i64)> = None;

    for k in 0..3 {
        let o = i128::from(local_o[k]);
        let d = i128::from(local_d[k]);
        let hi = i128::from(size[k]) * i128::from(FIXED_ONE);
        if d == 0 {
            if o < 0 || o >= hi {
                return None;
            }
            continue;
        }
        let (cn, cd, sign, xn, xd) = if d > 0 {
            (
                -o * i128::from(FIXED_ONE),
                d,
                -1i64,
                (hi - o) * i128::from(FIXED_ONE),
                d,
            )
        } else {
            let ad = -d;
            (
                (o - hi) * i128::from(FIXED_ONE),
                ad,
                1i64,
                o * i128::from(FIXED_ONE),
                ad,
            )
        };
        if cn * en_den > en_num * cd {
            en_num = cn;
            en_den = cd;
            face = Some((k, sign));
        }
        if xn * ex_den < ex_num * xd {
            ex_num = xn;
            ex_den = xd;
        }
        if en_num * ex_den > ex_num * en_den {
            return None;
        }
    }
    if en_num < 0 {
        en_num = 0;
        en_den = 1;
        face = None;
    }
    Some(BoxEntry {
        num: en_num,
        den: en_den,
        face,
    })
}

fn dominant_axis_normal(local_d: [i64; 3]) -> [i64; 3] {
    let ax = local_d[0].abs();
    let ay = local_d[1].abs();
    let az = local_d[2].abs();
    if ax >= ay && ax >= az {
        [if local_d[0] >= 0 { -Q30_ONE } else { Q30_ONE }, 0, 0]
    } else if ay >= az {
        [0, if local_d[1] >= 0 { -Q30_ONE } else { Q30_ONE }, 0]
    } else {
        [0, 0, if local_d[2] >= 0 { -Q30_ONE } else { Q30_ONE }]
    }
}
