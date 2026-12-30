//! Mid-topple self-weight flexural shaft buckling and bridging/overburden dead-weight
//! comminution for awake slender bodies (ADR-0144, Plan 0205 Phase 3).
//!
//! All evaluation is integer-only (`i64`/`i128`) and deterministic across OSes:
//! - Falling masonry chimneys/spires develop internal transverse gravity bending stress
//!   `sigma_bend ~ rho * g * (L^2 / d) * sin(theta)` exceeding lime-mortar `tensile_strength`,
//!   splitting mid-air before `45 deg` tilt into cascading drums across staggered mortar seams.
//! - High-`sigma_t / rho` felled timber logs (`density ~ 680, sigma_t ~ 1750`) carry huge
//!   flexural safety margins and topple whole across `6 m` trenches with `0` buckles.
//! - Overburdened or bridging brittle masonry drums comminute into `<= 64`-voxel `Debris`
//!   boulders and `100 %` mass-conserved `10 cm` `RubbleBurst`s.

use std::cmp::Reverse;
use std::sync::Arc;

use svet_world::fixed::{FIXED_HALF, isqrt};
use svet_world::hash::mix64;
use svet_world::{AIR, FIXED_ONE, Fixed3, MaterialId, MaterialTable, World};

use crate::carve::{
    MIN_BODY_VOXELS, build_component_prefab, build_crumb_burst, component_world_com, inherited_vel,
    min_local_coord, ragged_block_inset, split_connected_components,
};
use crate::fracture::{ContactEvent, FRACTURE_COOLDOWN_TICKS};
use crate::manifold::Manifold;
use crate::shape::{
    BodyShape, IMPULSE_SHIFT, Q30_ONE, Q30_SHIFT, div_round, normalize_vec_q30, shr_round,
};
use crate::solver::RigidBody;
use crate::world::BodyWorld;
use crate::world::scratch::FlatContactSummary;
use crate::{BodyId, BodyKind};

/// Maximum slender-body buckles / dead-weight comminutions executed in one tick (ADR-0144).
pub(crate) const MAX_BUCKLES_PER_TICK: usize = 4;

/// Minimum major-axis voxel span eligible for flexural shaft buckling (`2.4 m` at `10 cm`).
pub(crate) const MIN_BUCKLE_SPAN: u32 = 24;

/// Maximum surviving single-axis voxel span for comminuted brittle masonry `Debris` (`6.4 m`).
pub(crate) const MAX_COMMINUTED_AXIS: u32 = 64;

/// Maximum child `Debris` bodies emitted by one buckle/comminution event (`2..=4`).
const MAX_BUCKLE_PIECES: usize = 4;

/// Half-width of the jagged mortar-course buckle seam (in `Fixed3`) routed to `RubbleBurst`.
const MORTAR_SEAM_HALF: i64 = FIXED_HALF;

/// Whether `body` exhibits brittle masonry mechanics (`sigma_c >= 4 * sigma_t`), derived strictly
/// from constitutive `Material` strengths (never material names; ADR-0144).
#[inline]
pub(crate) fn is_brittle_body(body: &RigidBody) -> bool {
    body.fracture_strength > 0
        && body.tensile_strength > 0
        && u32::from(body.fracture_strength) >= u32::from(body.tensile_strength).saturating_mul(4)
}

/// Returns `(major_axis, major_span, minor_span)` in voxels from cached `local_spans`.
#[inline]
pub(crate) fn shaft_metrics(body: &RigidBody) -> (usize, u32, u32) {
    let s = body.local_spans;
    let major_axis = if s[2] >= s[0] && s[2] >= s[1] {
        2
    } else if s[1] >= s[0] {
        1
    } else {
        0
    };
    let major_span = s[major_axis].max(1);
    let t1 = s[(major_axis + 1) % 3].max(1);
    let t2 = s[(major_axis + 2) % 3].max(1);
    (major_axis, major_span, t1.min(t2))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BuckleCandidate {
    pub body_id: BodyId,
    pub major_axis: usize,
    pub major_span: u32,
    pub stress_ratio_permille: u64,
    pub hit_pos: Fixed3,
    pub normal_impulse: i64,
}

/// Evaluates all awake slender bodies (`major_span >= MIN_BUCKLE_SPAN`) for mid-topple flexural
/// chimney buckling and bridging/overburden dead-weight comminution, executing at most
/// [`MAX_BUCKLES_PER_TICK`] deterministic mortar-course splits. Returns bodies split this tick.
pub(crate) fn evaluate_buckling_and_overburden(
    bw: &mut BodyWorld,
    world: &World,
    manifolds: &[Manifold],
) -> usize {
    let has_slender = bw.awake_indices.iter().any(|&bi| {
        let b = &bw.bodies[bi];
        !b.sleeping && b.tensile_strength > 0 && shaft_metrics(b).1 >= MIN_BUCKLE_SPAN
    });
    if !has_slender {
        return 0;
    }

    collect_body_contacts(bw, manifolds);
    let g_abs = bw.settings.gravity.abs().max(1);
    bw.scratch.constitutive.buckle_candidates.clear();

    for ai in 0..bw.awake_indices.len() {
        let idx = bw.awake_indices[ai];
        let body = &bw.bodies[idx];
        if body.sleeping
            || body.tensile_strength == 0
            || body.solid_voxels < (2 * MIN_BODY_VOXELS) as u32
            || bw.fracture_cooldown[idx] > 0
        {
            continue;
        }
        let (major_axis, major_span, minor_span) = shaft_metrics(body);
        if major_span < MIN_BUCKLE_SPAN {
            continue;
        }
        let brittle = is_brittle_body(body);
        if major_span < minor_span.saturating_mul(2)
            && !(brittle && major_span > MAX_COMMINUTED_AXIS)
        {
            continue;
        }
        let cs_ref = bw
            .scratch
            .constitutive
            .buckle_contacts
            .binary_search_by_key(&body.id, |s| s.body_id)
            .ok()
            .map(|ci| {
                let s = bw.scratch.constitutive.buckle_contacts[ci];
                (
                    s,
                    &bw.scratch.constitutive.buckle_projs[s.proj_start..s.proj_end],
                )
            });
        if let Some(cand) = evaluate_single_body(
            body, major_axis, major_span, minor_span, brittle, g_abs, cs_ref,
        ) {
            bw.scratch.constitutive.buckle_candidates.push(cand);
        }
    }

    if bw.scratch.constitutive.buckle_candidates.is_empty() {
        return 0;
    }

    bw.scratch
        .constitutive
        .buckle_candidates
        .sort_unstable_by_key(|c| (Reverse(c.stress_ratio_permille), c.body_id));
    bw.scratch
        .constitutive
        .buckle_candidates
        .truncate(MAX_BUCKLES_PER_TICK);

    let materials = world.materials();
    let n_cands = bw.scratch.constitutive.buckle_candidates.len();
    let mut buckled = 0usize;
    for ci in 0..n_cands {
        let cand = bw.scratch.constitutive.buckle_candidates[ci];
        if buckle_body(bw, &materials, cand) {
            buckled += 1;
        }
    }
    buckled
}

/// Projects active manifold contacts onto each slender awake body's local `major_axis` using
/// flat sorted scratch vectors (`0` steady-state heap allocations).
fn collect_body_contacts(bw: &mut BodyWorld, manifolds: &[Manifold]) {
    let cs = &mut bw.scratch.constitutive;
    cs.buckle_contacts.clear();
    cs.buckle_projs.clear();

    for m in manifolds {
        if m.len == 0 {
            continue;
        }
        let mut sum_jn = 0i128;
        for c in m.points.iter().take(m.len) {
            sum_jn = sum_jn.saturating_add(c.normal_impulse);
        }
        let j_unshifted = shr_round(sum_jn, IMPULSE_SHIFT).max(0);
        let is_overburden = m.body_a.is_some();
        for id in [Some(m.body_b), m.body_a].into_iter().flatten() {
            let Ok(bi) = bw.bodies.binary_search_by_key(&id, |b| b.id) else {
                continue;
            };
            let b = &bw.bodies[bi];
            if b.sleeping {
                continue;
            }
            let (ax, span, _) = shaft_metrics(b);
            if span < MIN_BUCKLE_SPAN {
                continue;
            }
            let rot = &b.rot_mat;
            let u = [rot[0][ax], rot[1][ax], rot[2][ax]];
            let slot = match cs.buckle_contacts.binary_search_by_key(&id, |s| s.body_id) {
                Ok(pos) => pos,
                Err(ins) => {
                    cs.buckle_contacts.insert(
                        ins,
                        FlatContactSummary {
                            body_id: id,
                            total_jn: 0,
                            overburden_jn: 0,
                            pos_weighted: [0; 3],
                            contact_count: 0,
                            proj_start: 0,
                            proj_end: 0,
                        },
                    );
                    ins
                }
            };
            let entry = &mut cs.buckle_contacts[slot];
            entry.total_jn = entry.total_jn.saturating_add(j_unshifted);
            if is_overburden {
                entry.overburden_jn = entry.overburden_jn.saturating_add(j_unshifted);
            }
            entry.contact_count = entry.contact_count.saturating_add(m.len as u32);
            let w_pt = (j_unshifted / (m.len as i128)).max(1);
            for c in m.points.iter().take(m.len) {
                let rel = [0, 1, 2].map(|k| c.point.0[k] - b.pos.0[k]);
                let proj_fixed = shr_round(
                    i128::from(rel[0]) * i128::from(u[0])
                        + i128::from(rel[1]) * i128::from(u[1])
                        + i128::from(rel[2]) * i128::from(u[2]),
                    Q30_SHIFT,
                ) as i64;
                let local_vox = (b.com_local[ax] + proj_fixed).div_euclid(FIXED_ONE);
                cs.buckle_projs.push((id, local_vox));
                for (k, pw) in entry.pos_weighted.iter_mut().enumerate() {
                    *pw = pw.saturating_add(i128::from(c.point.0[k]).saturating_mul(w_pt));
                }
            }
        }
    }

    cs.buckle_projs.sort_unstable();
    let mut cursor = 0usize;
    for entry in &mut cs.buckle_contacts {
        while cursor < cs.buckle_projs.len() && cs.buckle_projs[cursor].0 < entry.body_id {
            cursor += 1;
        }
        entry.proj_start = cursor;
        while cursor < cs.buckle_projs.len() && cs.buckle_projs[cursor].0 == entry.body_id {
            cursor += 1;
        }
        entry.proj_end = cursor;
    }
}

fn evaluate_single_body(
    body: &RigidBody,
    major_axis: usize,
    major_span: u32,
    minor_span: u32,
    brittle: bool,
    g_abs: i64,
    contact: Option<(FlatContactSummary, &[(BodyId, i64)])>,
) -> Option<BuckleCandidate> {
    let rho = i128::from((body.mass / i64::from(body.solid_voxels.max(1))).max(1));
    let l = i128::from(major_span);
    let d = i128::from(minor_span.max(1));
    let sigma_t = i128::from(body.tensile_strength).max(1);

    // 1. Mid-topple self-weight falling-chimney flexural bending stress (Galileo/Heyman):
    //    `sigma_bend = (rho * L^2 * sin(theta)) / (20_000 * d)` in 10 kPa units.
    //    A 30 m (300-voxel) 24x24 ashlar spire (rho=2450, sigma_t=190) buckles at ~25 deg tilt;
    //    a 30 m oak/conifer log (rho=680, sigma_t=1750) holds > 4x margin even horizontal.
    let rot = &body.rot_mat;
    let ux = i128::from(rot[0][major_axis]);
    let uy = i128::from(rot[1][major_axis]);
    let sin_theta_q30 = isqrt((ux * ux + uy * uy).unsigned_abs()) as i128;
    let flex_stress = (rho * l * l * sin_theta_q30) / (d * 20_000 * i128::from(Q30_ONE));

    // 2. Contact-bearing bridging & overburden dead-weight flexural stress.
    let mut peak_stress = flex_stress;
    let mut hit_pos = body.pos;
    let mut normal_impulse = 0i64;
    if let Some((cs, projs)) = contact
        && cs.contact_count > 0
        && !projs.is_empty()
    {
        normal_impulse = cs.total_jn.clamp(0, i128::from(i64::MAX)) as i64;
        if cs.total_jn > 0 {
            hit_pos = Fixed3(cs.pos_weighted.map(|s| div_round(s, cs.total_jn) as i64));
        }
        let c_min = projs[0].1.clamp(0, l as i64);
        let c_max = projs[projs.len() - 1].1.clamp(0, l as i64);
        let contact_span = i128::from(c_max - c_min);
        // Only treat separated multi-point supports (`contact_span >= L / 4`) as a bridged or
        // cantilevered beam; single-end base pivots are governed by `flex_stress` above.
        if contact_span * 4 >= l {
            let left_ov = i128::from(c_min);
            let right_ov = l - i128::from(c_max);
            let mut max_gap = 0i128;
            for w in projs.windows(2) {
                max_gap = max_gap.max(i128::from(w[1].1 - w[0].1));
            }
            let eff_span = left_ov.max(right_ov).max(max_gap / 2).min(l);
            let self_weight_tick = (i128::from(body.mass) * i128::from(g_abs)).max(1);
            // Amplify only by stacked body-on-body overburden (not solitary ground impacts).
            let load_mult = (1 + cs.overburden_jn / self_weight_tick).clamp(1, 8);
            let bridge_stress = (3 * rho * eff_span * eff_span * load_mult * sin_theta_q30)
                / (d * 10_000 * i128::from(Q30_ONE));
            peak_stress = peak_stress.max(bridge_stress);
        }

        // Oversized tilted/fallen brittle masonry `Debris` (`> 64` voxels, tilt >= 30 deg)
        // bearing dead-weight or overburden contacts cracks along weak mortar courses so no
        // intact leaning stone monoliths survive to sleep.
        if brittle
            && body.kind == BodyKind::Debris
            && major_span > MAX_COMMINUTED_AXIS
            && sin_theta_q30 * 2 >= i128::from(Q30_ONE)
            && peak_stress < sigma_t
        {
            peak_stress = sigma_t;
        }
    }

    if peak_stress < sigma_t {
        return None;
    }
    let ratio = ((peak_stress * 1000) / sigma_t).min(i128::from(u64::MAX)) as u64;
    Some(BuckleCandidate {
        body_id: body.id,
        major_axis,
        major_span,
        stress_ratio_permille: ratio,
        hit_pos,
        normal_impulse,
    })
}

struct BucklePartition {
    large: Vec<Vec<([u32; 3], MaterialId)>>,
    crumbs: Vec<Vec<([u32; 3], MaterialId)>>,
    seam_voxels: Vec<([u32; 3], MaterialId)>,
}

/// Partitions `prefab` along `n_pieces - 1` staggered mortar-course planes perpendicular to `ax`,
/// cropping each bucket's local bounds before connected-component BFS for speed.
fn partition_buckle_voxels(
    prefab: &svet_world::Prefab,
    materials: &MaterialTable,
    ax: usize,
    n_pieces: usize,
    seed: u64,
    seed_tooth: u32,
) -> Option<BucklePartition> {
    let (mut min_ax, mut max_ax) = (u32::MAX, 0u32);
    prefab.for_each_written(|l, mat| {
        if mat != AIR {
            min_ax = min_ax.min(l[ax]);
            max_ax = max_ax.max(l[ax]);
        }
    });
    if min_ax >= max_ax {
        return None;
    }
    let eff_len = (max_ax - min_ax + 1) as i64;
    let n_cuts = n_pieces - 1;
    let mut cuts = [0i64; 3];
    for (ci, cut_slot) in cuts.iter_mut().enumerate().take(n_cuts) {
        let jitter = (((mix64(seed ^ (ci as u64 + 1)) % 5) as i64) - 2) * FIXED_ONE;
        let base = (i64::from(min_ax) * FIXED_ONE)
            + (eff_len * FIXED_ONE * (ci as i64 + 1)) / n_pieces as i64;
        *cut_slot = base + jitter;
    }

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
    const TOOTH_BAND: i64 = FIXED_ONE + MORTAR_SEAM_HALF;

    prefab.for_each_written(|l, mat| {
        if mat == AIR {
            return;
        }
        if mat != last_mat {
            last_mat = mat;
            last_indest = materials.is_indestructible(mat);
        }
        solid_total += 1;
        let coord = i64::from(l[ax]) * FIXED_ONE + FIXED_HALF;
        let mut bucket_idx = 0usize;
        let mut in_seam = false;
        for &cut_pos in cuts.iter().take(n_cuts) {
            let base_d = coord - cut_pos;
            let d = if base_d.abs() < TOOTH_BAND {
                let tooth = (i64::from(ragged_block_inset(
                    seed_tooth,
                    2,
                    i64::from(l[0] >> 2),
                    i64::from(l[1] >> 2),
                    i64::from(l[2] >> 2),
                )) - 1)
                    * FIXED_ONE;
                base_d + tooth
            } else {
                base_d
            };
            if !last_indest && d.abs() < MORTAR_SEAM_HALF {
                in_seam = true;
                break;
            }
            if d > 0 {
                bucket_idx += 1;
            }
        }
        if in_seam {
            seam_voxels.push((l, mat));
        } else {
            buckets[bucket_idx].push((l, mat));
        }
    });

    if solid_total < 2 * MIN_BODY_VOXELS {
        return None;
    }

    let mut large: Vec<Vec<([u32; 3], MaterialId)>> = Vec::new();
    let mut crumbs: Vec<Vec<([u32; 3], MaterialId)>> = Vec::new();
    for bucket in buckets.iter().take(n_pieces) {
        if bucket.is_empty() {
            continue;
        }
        for comp in split_cropped_components(bucket) {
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
    if large.len() > MAX_BUCKLE_PIECES {
        for extra in large.drain(MAX_BUCKLE_PIECES..) {
            crumbs.push(extra);
        }
    }
    Some(BucklePartition {
        large,
        crumbs,
        seam_voxels,
    })
}

/// Crops `voxels` to their tight local AABB before 6-connected BFS so sub-drums never allocate
/// the parent shaft's full bounding volume.
fn split_cropped_components(voxels: &[([u32; 3], MaterialId)]) -> Vec<Vec<([u32; 3], MaterialId)>> {
    let mut lo = [u32::MAX; 3];
    let mut hi = [0u32; 3];
    for &(p, _) in voxels {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let size = [0, 1, 2].map(|k| hi[k] - lo[k] + 1);
    let shifted: Vec<([u32; 3], MaterialId)> = voxels
        .iter()
        .map(|&(p, m)| ([p[0] - lo[0], p[1] - lo[1], p[2] - lo[2]], m))
        .collect();
    let mut comps = split_connected_components(size, &shifted);
    for comp in &mut comps {
        for (p, _) in comp.iter_mut() {
            p[0] += lo[0];
            p[1] += lo[1];
            p[2] += lo[2];
        }
    }
    comps
}

/// Splits one buckled/overburdened slender shaft across `1..=3` staggered mortar-course planes
/// perpendicular to `major_axis`, spawning `2..=4` waking `BodyKind::Debris` drums/boulders and
/// routing mortar-seam voxels + `<= 4`-voxel crumbs to `100 %` mass-conserved `RubbleBurst`s.
fn buckle_body(bw: &mut BodyWorld, materials: &MaterialTable, cand: BuckleCandidate) -> bool {
    let bid = cand.body_id;
    let (old_pos, old_rot_q30, old_rot_mat, old_com, old_lin, old_ang, old_aabb, old_mat, prefab) = {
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
            b.dominant_material,
            p,
        )
    };

    let n_pieces: usize = if cand.major_span > 210 {
        4
    } else if cand.major_span > 128 {
        3
    } else {
        2
    };
    let seed = derive_buckle_seed(bid.0, prefab.id(), cand);
    let seed_tooth = (seed ^ 0x4255_434b) as u32;

    let Some(BucklePartition {
        large,
        mut crumbs,
        seam_voxels,
    }) = partition_buckle_voxels(
        &prefab,
        materials,
        cand.major_axis,
        n_pieces,
        seed,
        seed_tooth,
    )
    else {
        return false;
    };

    let _ = bw.remove(bid);
    let max_lin = bw.settings.max_linear_speed;
    let max_ang = bw.settings.max_angular_speed;
    let sep_speed = (FIXED_ONE / 6).min(max_lin / 4);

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
            let s = ((spin_hash >> (k * 16)) & 0x2ff) as i32 - 384;
            old_ang[k].saturating_add(s).clamp(-max_ang, max_ang)
        });
        let Some(cid) = bw.next_id.checked_add(1).map(|next| {
            let id = BodyId(bw.next_id);
            bw.next_id = next;
            id
        }) else {
            crumbs.push(piece.clone());
            continue;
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
        } else {
            crumbs.push(piece.clone());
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
            cand.hit_pos,
            seed_tooth,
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
            cand.hit_pos,
            cseed,
        ));
    }

    bw.push_contact_event(ContactEvent {
        pos: cand.hit_pos,
        normal_impulse: cand.normal_impulse,
        tangent_speed: 0,
        mat_a: old_mat,
        mat_b: old_mat,
        fractured: true,
    });

    bw.wake_aabb_fixed(
        old_aabb.0.map(|v| v.saturating_sub(FIXED_ONE)),
        old_aabb.1.map(|v| v.saturating_add(FIXED_ONE)),
    );
    bw.mark_sleep_dirty();
    true
}

fn derive_buckle_seed(body_id: u32, prefab_id: u64, cand: BuckleCandidate) -> u64 {
    let mut h = mix64(u64::from(body_id) ^ prefab_id ^ 0x4255_434b_4c45_0001);
    for c in cand.hit_pos.0 {
        h = mix64(h ^ c as u64);
    }
    mix64(h ^ cand.stress_ratio_permille ^ (cand.major_axis as u64))
}
