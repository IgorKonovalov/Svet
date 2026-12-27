//! Deterministic seeded impact-plane fracture (`Material::strength`) and non-authoritative
//! [`ContactEvent`] telemetry (ADR-0137, Plan 0195 Phase 2).

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;

use svet_world::fixed::{FIXED_HALF, isqrt};
use svet_world::hash::mix64;
use svet_world::{AIR, FIXED_ONE, Fixed3, MaterialId, MaterialTable, VoxelCoord, World};

use crate::carve::{
    MIN_BODY_VOXELS, build_component_prefab, build_crumb_burst, component_world_com, inherited_vel,
    min_local_coord, ragged_block_inset, split_connected_components,
};
use crate::manifold::Manifold;
use crate::shape::{
    ANG_SHIFT, BodyShape, IMPULSE_SHIFT, Mat3Q30, Q30_ONE, Q30_SHIFT, cross64, div_round, dot64,
    normalize_vec_q30, rotate_q30, shr_round, shr_round_i64,
};
use crate::solver::RigidBody;
use crate::world::BodyWorld;
use crate::{BodyId, BodyKind};

/// Maximum brittle fractures triggered in a single physics tick (prevents runaway cascades).
pub(crate) const MAX_FRACTURES_PER_TICK: usize = 4;

/// Ticks after a body fractures during which newly spawned fragments cannot fracture again.
pub(crate) const FRACTURE_COOLDOWN_TICKS: u8 = 4;

/// Maximum child `Debris` bodies emitted by a single fracture event (`2..=4`).
const MAX_FRACTURE_PIECES: usize = 4;

/// Multiplier converting `cross_section_voxels * FIXED_ONE * Material::strength` into the
/// unshifted `mass * Fixed3 / tick` impact-impulse threshold. Calibrated so a `12^3` brittle
/// masonry block (`strength = 250`) shatters cleanly on an `8 m` drop while surviving a `0.5 m`
/// drop and tough oak (`strength = 2400`) stays intact from `8 m`.
const FRACTURE_STRESS_SCALE: i128 = 80;

/// Half-width of the jagged fracture seam (in `Fixed3`) routed to `RubbleBurst`.
const SEAM_HALF_WIDTH: i64 = FIXED_HALF;

/// Maximum buffered [`ContactEvent`]s kept before oldest-drain cap when unread.
const MAX_CONTACT_EVENTS: usize = 4096;

/// 16-entry `(cos, sin)` lookup table in `Q30` covering `0..2pi` in `22.5 deg` steps.
const ANGLE_COS_SIN_Q30: [(i64, i64); 16] = [
    (1_073_741_824, 0),
    (992_008_094, 410_903_207),
    (759_250_125, 759_250_125),
    (410_903_207, 992_008_094),
    (0, 1_073_741_824),
    (-410_903_207, 992_008_094),
    (-759_250_125, 759_250_125),
    (-992_008_094, 410_903_207),
    (-1_073_741_824, 0),
    (-992_008_094, -410_903_207),
    (-759_250_125, -759_250_125),
    (-410_903_207, -992_008_094),
    (0, -1_073_741_824),
    (410_903_207, -992_008_094),
    (759_250_125, -759_250_125),
    (992_008_094, -410_903_207),
];

/// Non-authoritative impact/slide contact telemetry emitted during [`BodyWorld::step`]
/// (`+0` wire bytes, excluded from [`BodyWorld::state_hash`]; ADR-0137).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactEvent {
    /// World-space contact centroid in `1/256` voxel.
    pub pos: Fixed3,
    /// Summed normal impulse across the manifold in `mass * Fixed3 / tick`.
    pub normal_impulse: i64,
    /// Tangential slip speed at the contact point in `1/256` voxel per tick.
    pub tangent_speed: i32,
    /// Material of body A (or struck static world voxel when `body_a` is world).
    pub mat_a: MaterialId,
    /// Dominant material of body B.
    pub mat_b: MaterialId,
    /// `true` when this contact triggered a brittle fracture on this tick.
    pub fractured: bool,
}

#[derive(Clone, Copy, Debug)]
struct FractureCandidate {
    body_id: BodyId,
    event_idx: usize,
    pos: Fixed3,
    normal: [i64; 3],
    normal_impulse: i64,
    threshold: i128,
}

/// Evaluates solved active manifolds from the current tick: records non-authoritative
/// [`ContactEvent`]s, identifies bodies whose peak `normal_impulse` exceeds their
/// `Material::strength` stress threshold, and executes up to [`MAX_FRACTURES_PER_TICK`]
/// deterministic staggered-tooth impact-plane fractures. Returns the number of bodies fractured.
pub(crate) fn evaluate_contacts_and_fracture(
    bw: &mut BodyWorld,
    world: &World,
    manifolds: &[Manifold],
) -> usize {
    if manifolds.is_empty() {
        return 0;
    }

    let base_event = bw.contact_events.len();
    let mut best_by_body: BTreeMap<BodyId, FractureCandidate> = BTreeMap::new();

    for m in manifolds {
        if m.len == 0 {
            continue;
        }
        let mut sum_jn: i128 = 0;
        let mut pos_sum = [0i128; 3];
        for c in m.points.iter().take(m.len) {
            sum_jn = sum_jn.saturating_add(c.normal_impulse);
            for (k, sum_k) in pos_sum.iter_mut().enumerate() {
                *sum_k += i128::from(c.point.0[k]);
            }
        }
        let n_pts = m.len as i128;
        let pos = Fixed3(pos_sum.map(|s| div_round(s, n_pts) as i64));
        let jn_i64 = shr_round(sum_jn, IMPULSE_SHIFT).clamp(0, i128::from(i64::MAX)) as i64;

        let Some(body_b) = bw.get(m.body_b) else {
            continue;
        };
        let body_a = m.body_a.and_then(|id| bw.get(id));
        let tangent_speed = contact_tangent_speed(body_a, body_b, pos, m.normal);
        if jn_i64 == 0 && tangent_speed == 0 {
            continue;
        }

        let mat_a = match body_a {
            Some(ba) => ba.dominant_material,
            None => sample_world_contact_material(world, pos, m.normal),
        };
        let mat_b = body_b.dominant_material;

        let event_idx = bw.contact_events.len();
        if bw.contact_events.len() < MAX_CONTACT_EVENTS {
            bw.contact_events.push(ContactEvent {
                pos,
                normal_impulse: jn_i64,
                tangent_speed,
                mat_a,
                mat_b,
                fractured: false,
            });
        }

        if jn_i64 <= 0 {
            continue;
        }

        // Check body B and (if dynamic) body A against their strength stress threshold.
        consider_fracture_candidate(
            bw,
            m.body_b,
            event_idx,
            pos,
            m.normal,
            jn_i64,
            &mut best_by_body,
        );
        if let Some(id_a) = m.body_a {
            let neg_n = m.normal.map(|v| -v);
            consider_fracture_candidate(bw, id_a, event_idx, pos, neg_n, jn_i64, &mut best_by_body);
        }
    }

    if best_by_body.is_empty() {
        return 0;
    }

    let mut candidates: Vec<FractureCandidate> = best_by_body.into_values().collect();
    candidates.sort_by_key(|c| (Reverse(c.normal_impulse), c.body_id));
    candidates.truncate(MAX_FRACTURES_PER_TICK);

    let materials = world.materials();
    let mut fractured_count = 0usize;
    for cand in candidates {
        if fracture_body(bw, &materials, cand) {
            fractured_count += 1;
            if cand.event_idx >= base_event && cand.event_idx < bw.contact_events.len() {
                bw.contact_events[cand.event_idx].fractured = true;
            }
        }
    }
    fractured_count
}

fn consider_fracture_candidate(
    bw: &BodyWorld,
    id: BodyId,
    event_idx: usize,
    pos: Fixed3,
    normal: [i64; 3],
    jn_i64: i64,
    best_by_body: &mut BTreeMap<BodyId, FractureCandidate>,
) {
    let Some(idx) = bw.index_of(id) else {
        return;
    };
    if bw.fracture_cooldown_at(idx) > 0 {
        return;
    }
    let body = &bw.bodies()[idx];
    let Some(threshold) = fracture_impulse_threshold(body) else {
        return;
    };
    if i128::from(jn_i64) <= threshold {
        return;
    }
    let replace = best_by_body
        .get(&id)
        .is_none_or(|prev| jn_i64 > prev.normal_impulse);
    if replace {
        best_by_body.insert(
            id,
            FractureCandidate {
                body_id: id,
                event_idx,
                pos,
                normal,
                normal_impulse: jn_i64,
                threshold,
            },
        );
    }
}

/// Unshifted `normal_impulse` threshold (`mass * Fixed3 / tick`) required to fracture `body`,
/// or `None` if `body` is unbreakable or too small.
#[inline]
fn fracture_impulse_threshold(body: &RigidBody) -> Option<i128> {
    if body.fracture_strength == 0 || body.cross_section_voxels == 0 || body.boxes.is_empty() {
        return None;
    }
    Some(
        i128::from(body.cross_section_voxels)
            * i128::from(FIXED_ONE)
            * i128::from(body.fracture_strength)
            * FRACTURE_STRESS_SCALE,
    )
}

/// Tangential slip speed (`|v_rel - (v_rel . n) n|`) in `1/256` voxel/tick.
fn contact_tangent_speed(
    body_a: Option<&RigidBody>,
    body_b: &RigidBody,
    pos: Fixed3,
    normal: [i64; 3],
) -> i32 {
    let pt_vel = |b: &RigidBody| -> [i64; 3] {
        let r = [0, 1, 2].map(|k| pos.0[k] - b.pos.0[k]);
        let wr = cross64(b.ang_vel.map(i64::from), r);
        [0, 1, 2].map(|k| b.lin_vel.0[k].saturating_add(shr_round(wr[k], ANG_SHIFT) as i64))
    };
    let vb = pt_vel(body_b);
    let va = body_a.map_or([0; 3], pt_vel);
    let vrel = [vb[0] - va[0], vb[1] - va[1], vb[2] - va[2]];
    let vn = shr_round(dot64(vrel, normal), Q30_SHIFT);
    let vt = [0, 1, 2].map(|k| {
        let proj = shr_round(vn * i128::from(normal[k]), Q30_SHIFT);
        i128::from(vrel[k]) - proj
    });
    let speed2 = (vt[0] * vt[0] + vt[1] * vt[1] + vt[2] * vt[2]).unsigned_abs();
    isqrt(speed2).min(i32::MAX as u128) as i32
}

fn sample_world_contact_material(world: &World, pos: Fixed3, normal: [i64; 3]) -> MaterialId {
    // Contact normal points from static world (A) into dynamic body (B), so step half a voxel
    // opposite `normal` into the struck world surface.
    for step in [FIXED_HALF, FIXED_ONE] {
        let p = [0, 1, 2].map(|k| {
            let off = shr_round(i128::from(normal[k]) * i128::from(step), Q30_SHIFT) as i64;
            (pos.0[k] - off).div_euclid(FIXED_ONE) as i32
        });
        if let Some(m) = world.material_at(VoxelCoord(p))
            && m != AIR
        {
            return m;
        }
    }
    AIR
}

struct FracturePartition {
    large: Vec<Vec<([u32; 3], MaterialId)>>,
    crumbs: Vec<Vec<([u32; 3], MaterialId)>>,
    seam_voxels: Vec<([u32; 3], MaterialId)>,
}

/// Partitions `prefab` voxels along 1–2 seeded staggered-tooth planes into `2..=4` large
/// 6-connected pieces, `1..=4`-voxel crumbs and fracture-seam voxels.
#[allow(
    clippy::too_many_arguments,
    reason = "partition scans prefab against plane origin, normals, seeds and material flags"
)]
fn partition_fracture_voxels(
    prefab: &svet_world::Prefab,
    materials: &MaterialTable,
    plane_origin: [i64; 3],
    p1: [i64; 3],
    p2_opt: Option<[i64; 3]>,
    seed1: u32,
    seed2: u32,
) -> Option<FracturePartition> {
    let mut buckets: [Vec<([u32; 3], MaterialId)>; 4] = [
        Vec::with_capacity(256),
        Vec::with_capacity(256),
        Vec::with_capacity(256),
        Vec::with_capacity(256),
    ];
    let mut seam_voxels: Vec<([u32; 3], MaterialId)> = Vec::with_capacity(256);
    let mut solid_total = 0usize;
    let mut last_mat = AIR;
    let mut last_indest = false;
    let psize = prefab.size();
    let fast_dot = psize[0] <= 4096
        && psize[1] <= 4096
        && psize[2] <= 4096
        && plane_origin.iter().all(|&c| c.abs() <= 4096 * FIXED_ONE);
    // `tooth` lies in `{-FIXED_ONE, 0, +FIXED_ONE}`, so whenever `|base_d| >= FIXED_ONE +
    // SEAM_HALF_WIDTH`, the voxel can neither fall inside the seam nor change plane sign.
    const TOOTH_BAND: i64 = FIXED_ONE + SEAM_HALF_WIDTH;

    prefab.for_each_written(|l, mat| {
        if mat == AIR {
            return;
        }
        if mat != last_mat {
            last_mat = mat;
            last_indest = materials.is_indestructible(mat);
        }
        solid_total += 1;
        let p = [
            i64::from(l[0]) * FIXED_ONE + FIXED_HALF - plane_origin[0],
            i64::from(l[1]) * FIXED_ONE + FIXED_HALF - plane_origin[1],
            i64::from(l[2]) * FIXED_ONE + FIXED_HALF - plane_origin[2],
        ];
        let base_d1 = if fast_dot {
            shr_round_i64(p[0] * p1[0] + p[1] * p1[1] + p[2] * p1[2], Q30_SHIFT)
        } else {
            shr_round(dot64(p, p1), Q30_SHIFT) as i64
        };
        let d1 = if base_d1.abs() < TOOTH_BAND {
            let tooth1 = (i64::from(ragged_block_inset(
                seed1,
                2,
                i64::from(l[0]),
                i64::from(l[1]),
                i64::from(l[2]),
            )) - 1)
                * FIXED_ONE;
            base_d1 + tooth1
        } else {
            base_d1
        };
        if !last_indest && d1.abs() < SEAM_HALF_WIDTH {
            seam_voxels.push((l, mat));
            return;
        }
        let mut q = usize::from(d1 > 0);
        if let Some(p2) = p2_opt {
            let base_d2 = if fast_dot {
                shr_round_i64(p[0] * p2[0] + p[1] * p2[1] + p[2] * p2[2], Q30_SHIFT)
            } else {
                shr_round(dot64(p, p2), Q30_SHIFT) as i64
            };
            let d2 = if base_d2.abs() < TOOTH_BAND {
                let tooth2 = (i64::from(ragged_block_inset(
                    seed2,
                    2,
                    i64::from(l[0]),
                    i64::from(l[1]),
                    i64::from(l[2]),
                )) - 1)
                    * FIXED_ONE;
                base_d2 + tooth2
            } else {
                base_d2
            };
            if !last_indest && d2.abs() < SEAM_HALF_WIDTH {
                seam_voxels.push((l, mat));
                return;
            }
            if d2 > 0 {
                q |= 2;
            }
        }
        buckets[q].push((l, mat));
    });

    if solid_total < 2 * MIN_BODY_VOXELS {
        return None;
    }

    let size = prefab.size();
    let mut large: Vec<Vec<([u32; 3], MaterialId)>> = Vec::new();
    let mut crumbs: Vec<Vec<([u32; 3], MaterialId)>> = Vec::new();
    for bucket in &buckets {
        if bucket.is_empty() {
            continue;
        }
        for comp in split_connected_components(size, bucket) {
            if comp.len() >= MIN_BODY_VOXELS {
                large.push(comp);
            } else if !comp.is_empty() {
                crumbs.push(comp);
            }
        }
    }
    if large.len() < 2 {
        return None;
    }
    large.sort_by_key(|c| (Reverse(c.len()), min_local_coord(c)));
    if large.len() > MAX_FRACTURE_PIECES {
        for extra in large.drain(MAX_FRACTURE_PIECES..) {
            crumbs.push(extra);
        }
    }
    Some(FracturePartition {
        large,
        crumbs,
        seam_voxels,
    })
}

/// Splits one over-stressed body along 1–2 seeded staggered-tooth cleavage planes passing near
/// the impact/COM axis, spawning `2..=4` waking `BodyKind::Debris` chunks with a `4`-tick
/// cooldown and routing seam + `<= 4`-voxel crumbs to `RubbleBurst`.
fn fracture_body(bw: &mut BodyWorld, materials: &MaterialTable, cand: FractureCandidate) -> bool {
    let bid = cand.body_id;
    let (old_pos, old_rot_q30, old_rot_mat, old_com, old_lin, old_ang, old_aabb, prefab) = {
        let Some(b) = bw.get(bid) else {
            return false;
        };
        let Some(p) = bw.prefab_of(bid).map(Arc::clone) else {
            return false;
        };
        (
            b.pos,
            b.rot_q30,
            b.rotation_matrix(),
            b.com_local,
            b.lin_vel,
            b.ang_vel,
            b.world_aabb(),
            p,
        )
    };

    let seed = derive_fracture_seed(bid.0, prefab.id(), cand);
    let local_hit = world_to_local(old_pos, &old_rot_mat, old_com, cand.pos);
    let local_n = world_dir_to_local(&old_rot_mat, cand.normal);
    let plane_origin = [0, 1, 2]
        .map(|k| div_round(3 * i128::from(old_com[k]) + i128::from(local_hit[k]), 4) as i64);

    let (p1, p2_opt) = fracture_plane_normals(local_n, seed, cand.normal_impulse, cand.threshold);
    let seed1 = (seed ^ 0x51a7_0001) as u32;
    let seed2 = ((seed >> 32) ^ 0x9b3e_0002) as u32;

    let Some(FracturePartition {
        large,
        mut crumbs,
        seam_voxels,
    }) = partition_fracture_voxels(&prefab, materials, plane_origin, p1, p2_opt, seed1, seed2)
    else {
        return false;
    };

    let _ = bw.remove(bid);
    let max_lin = bw.settings.max_linear_speed;
    let max_ang = bw.settings.max_angular_speed;
    let sep_speed = (FIXED_ONE / 4).min(max_lin / 4);

    for (pi, piece) in large.iter().enumerate() {
        let (pmin, pprefab) = build_component_prefab(piece);
        let Some(pshape) = BodyShape::from_shifted_voxels(pprefab.size(), pmin, piece, materials)
        else {
            crumbs.push(piece.clone());
            continue;
        };
        let (ppos, pr) =
            component_world_com(old_pos, &old_rot_mat, old_com, pmin, pshape.com_local);
        let mut pvel = inherited_vel(old_lin, old_ang, pr, max_lin);
        if let Some(dir) = normalize_vec_q30(pr.map(i128::from)) {
            for (k, &dk) in dir.iter().enumerate() {
                let dv = shr_round(i128::from(dk) * i128::from(sep_speed), Q30_SHIFT) as i64;
                pvel.0[k] = pvel.0[k].saturating_add(dv).clamp(-max_lin, max_lin);
            }
        }
        let spin_hash = mix64(seed ^ (pi as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let pang = [0, 1, 2].map(|k| {
            let s = ((spin_hash >> (k * 16)) & 0x3ff) as i32 - 512;
            old_ang[k].saturating_add(s).clamp(-max_ang, max_ang)
        });
        let Some(cid) = bw.next_id.checked_add(1).map(|next| {
            let id = BodyId(bw.next_id);
            bw.next_id = next;
            id
        }) else {
            break;
        };
        if bw.spawn_with_shape(
            cid,
            BodyKind::Debris,
            pprefab,
            &pshape,
            (ppos, old_rot_q30),
            (pvel, pang),
        ) {
            bw.set_fracture_cooldown(cid, FRACTURE_COOLDOWN_TICKS);
        }
    }

    if !seam_voxels.is_empty() {
        bw.push_rubble_burst(build_crumb_burst(
            old_pos,
            &old_rot_mat,
            old_com,
            old_lin,
            old_ang,
            max_lin,
            &seam_voxels,
            true,
            cand.pos,
            seed1,
        ));
    }
    for (ci, crumb) in crumbs.iter().enumerate() {
        let cseed = mix64(seed ^ (ci as u64 + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9)) as u32;
        bw.push_rubble_burst(build_crumb_burst(
            old_pos,
            &old_rot_mat,
            old_com,
            old_lin,
            old_ang,
            max_lin,
            crumb,
            true,
            cand.pos,
            cseed,
        ));
    }

    bw.wake_aabb_fixed(
        old_aabb.0.map(|v| v.saturating_sub(FIXED_ONE)),
        old_aabb.1.map(|v| v.saturating_add(FIXED_ONE)),
    );
    bw.mark_sleep_dirty();
    true
}

fn derive_fracture_seed(body_id: u32, prefab_id: u64, cand: FractureCandidate) -> u64 {
    let mut h = mix64(u64::from(body_id) ^ prefab_id ^ 0x4652_4143_5455_5245);
    for c in cand.pos.0 {
        h = mix64(h ^ c as u64);
    }
    for n in cand.normal {
        h = mix64(h ^ n as u64);
    }
    mix64(h ^ cand.normal_impulse as u64)
}

fn world_to_local(
    pos: Fixed3,
    rot_mat: &Mat3Q30,
    com_local: [i64; 3],
    world_p: Fixed3,
) -> [i64; 3] {
    let rel = [
        world_p.0[0] - pos.0[0],
        world_p.0[1] - pos.0[1],
        world_p.0[2] - pos.0[2],
    ];
    [0, 1, 2].map(|c| {
        let dot = i128::from(rot_mat[0][c]) * i128::from(rel[0])
            + i128::from(rot_mat[1][c]) * i128::from(rel[1])
            + i128::from(rot_mat[2][c]) * i128::from(rel[2]);
        com_local[c] + shr_round(dot, Q30_SHIFT) as i64
    })
}

fn world_dir_to_local(rot_mat: &Mat3Q30, dir: [i64; 3]) -> [i64; 3] {
    let raw = [0, 1, 2].map(|c| {
        i128::from(rot_mat[0][c]) * i128::from(dir[0])
            + i128::from(rot_mat[1][c]) * i128::from(dir[1])
            + i128::from(rot_mat[2][c]) * i128::from(dir[2])
    });
    normalize_vec_q30(raw).unwrap_or([0, 0, Q30_ONE])
}

/// Builds 1 or 2 seeded cleavage plane normals roughly perpendicular to impact normal `local_n`
/// (with a slight diagonal tilt so fractures shear cleanly through masonry blocks into 2..=4 pieces).
fn fracture_plane_normals(
    local_n: [i64; 3],
    seed: u64,
    normal_impulse: i64,
    threshold: i128,
) -> ([i64; 3], Option<[i64; 3]>) {
    let basis = if local_n[0].abs() <= local_n[1].abs() && local_n[0].abs() <= local_n[2].abs() {
        [Q30_ONE, 0, 0]
    } else if local_n[1].abs() <= local_n[2].abs() {
        [0, Q30_ONE, 0]
    } else {
        [0, 0, Q30_ONE]
    };
    let u_raw = cross64(local_n, basis).map(|c| shr_round(c, Q30_SHIFT));
    let u = normalize_vec_q30(u_raw).unwrap_or([Q30_ONE, 0, 0]);
    let v_raw = cross64(local_n, u).map(|c| shr_round(c, Q30_SHIFT));
    let v = normalize_vec_q30(v_raw).unwrap_or([0, Q30_ONE, 0]);

    let (c1, s1) = ANGLE_COS_SIN_Q30[(seed & 15) as usize];
    let tilt1 = Q30_ONE / 5; // ~11 deg tilt toward impact normal
    let p1_raw = [0, 1, 2].map(|k| {
        shr_round(
            i128::from(c1) * i128::from(u[k])
                + i128::from(s1) * i128::from(v[k])
                + i128::from(tilt1) * i128::from(local_n[k]),
            Q30_SHIFT,
        )
    });
    let p1 = normalize_vec_q30(p1_raw).unwrap_or(u);

    // Stronger impacts (>= 1.2x threshold) add a second orthogonal cleavage plane -> 3..=4 chunks.
    let use_second = i128::from(normal_impulse) * 5 >= threshold * 6;
    let p2 = use_second.then(|| {
        let idx2 = (((seed & 15) + 4 + ((seed >> 8) & 1)) & 15) as usize;
        let (c2, s2) = ANGLE_COS_SIN_Q30[idx2];
        let tilt2 = -Q30_ONE / 5;
        let p2_raw = [0, 1, 2].map(|k| {
            shr_round(
                i128::from(c2) * i128::from(u[k])
                    + i128::from(s2) * i128::from(v[k])
                    + i128::from(tilt2) * i128::from(local_n[k]),
                Q30_SHIFT,
            )
        });
        normalize_vec_q30(p2_raw).unwrap_or(v)
    });
    (p1, p2)
}

// Keep `rotate_q30` imported cleanly if needed by future extensions.
const _: fn(&Mat3Q30, [i64; 3]) -> [i64; 3] = rotate_q30;
