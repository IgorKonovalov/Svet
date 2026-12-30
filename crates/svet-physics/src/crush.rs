//! Momentum-conserving `RigidBody`-into-world impact crushing (ADR-0139, Plan 0197 Phase 2).
//!
//! When an awake rigid body strikes destructible static world voxels (`body_a == None`) with
//! solved `normal_impulse` exceeding the struck surface's `Material::compressive_strength *
//! contact_area`,
//! up to [`MAX_CRUSHES_PER_TICK`] craters are carved deterministically through [`WorldWriter`],
//! excess post-fracture momentum `(J_stop - J_break)` is refunded onto the body's velocity,
//! conserved [`RubbleBurst`]s are emitted, and the modified world extent is returned for
//! [`BodyStepResult::edit_result`](svet_world::OpResult::edit_result).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use svet_world::fixed::FIXED_HALF;
use svet_world::hash::mix64;
use svet_world::{
    AIR, ChunkCoord, EditOp, FIXED_ONE, Fixed3, MaterialId, MaterialTable, Mode, VoxelCoord, World,
    WorldWriter,
};

use crate::carve::RubbleBurst;
use crate::fracture::ContactEvent;
use crate::manifold::Manifold;
use crate::shape::{
    ANG_SHIFT, IMPULSE_SHIFT, INV_INERTIA_SHIFT, Q30_SHIFT, div_round, shr_round, tensor_mul_vec,
    world_inv_inertia,
};
use crate::world::BodyWorld;
use crate::world::scratch::{FlatCrushCandidate, RawCrushHit};

/// Maximum static world impact craters carved in a single physics tick (ADR-0139).
pub(crate) const MAX_CRUSHES_PER_TICK: usize = 4;

/// Stress multiplier converting `sum(column_strength) * FIXED_ONE` into the unshifted
/// `mass * Fixed3 / tick` impulse threshold `J_break`. Calibrated so a `16^3` stone block
/// (`density = 2600`) dropped `10 m` smashes cleanly through `strength = 220..350` wooden roofs
/// and weak lower bridges retaining `>= 55 %` pre-impact speed, while resting static loads and
/// `strength = 2600` foundation stone crush `0` voxels.
const CRUSH_STRESS_SCALE: i128 = 64;

/// Maximum half-span in voxels of one world-crush crater along each transverse axis (`<= 32`
/// voxels wide) so oversized compound bodies never carve unbounded trenches in one tick.
const MAX_CRATER_HALF_SPAN: i32 = 16;

/// Depth in voxels sampled into the struck static surface along `-normal`.
const CRATER_SAMPLE_DEPTH: i32 = 4;

/// Aggregated static world edits performed by [`evaluate_world_crushes`] across one or more
/// physics ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct WorldCrushOutcome {
    pub(crate) crushed: BTreeMap<MaterialId, u32>,
    pub(crate) touched: BTreeSet<ChunkCoord>,
    pub(crate) aabb: Option<(VoxelCoord, VoxelCoord)>,
}

pub(crate) type CrushParts = (
    Vec<(MaterialId, u32)>,
    Vec<ChunkCoord>,
    Option<(VoxelCoord, VoxelCoord)>,
);

impl WorldCrushOutcome {
    pub(crate) fn merge_edit(
        &mut self,
        changed_from: &[(MaterialId, u32)],
        touched: &[ChunkCoord],
        aabb: Option<(VoxelCoord, VoxelCoord)>,
    ) {
        for &(m, n) in changed_from {
            *self.crushed.entry(m).or_insert(0) += n;
        }
        self.touched.extend(touched.iter().copied());
        if let Some((lo, hi)) = aabb {
            self.aabb = Some(match self.aabb {
                None => (lo, hi),
                Some((alo, ahi)) => (
                    VoxelCoord([0, 1, 2].map(|k| alo.0[k].min(lo.0[k]))),
                    VoxelCoord([0, 1, 2].map(|k| ahi.0[k].max(hi.0[k]))),
                ),
            });
        }
    }

    pub(crate) fn merge_other(&mut self, other: Self) {
        for (m, n) in other.crushed {
            *self.crushed.entry(m).or_insert(0) += n;
        }
        self.touched.extend(other.touched);
        if let Some((lo, hi)) = other.aabb {
            self.aabb = Some(match self.aabb {
                None => (lo, hi),
                Some((alo, ahi)) => (
                    VoxelCoord([0, 1, 2].map(|k| alo.0[k].min(lo.0[k]))),
                    VoxelCoord([0, 1, 2].map(|k| ahi.0[k].max(hi.0[k]))),
                ),
            });
        }
    }

    pub(crate) fn into_parts(self) -> CrushParts {
        (
            self.crushed.into_iter().collect(),
            self.touched.into_iter().collect(),
            self.aabb,
        )
    }
}

/// Inspects solved world manifolds (`body_a == None`) for impacts exceeding static voxel
/// `Material::compressive_strength * contact_area`, carves up to [`MAX_CRUSHES_PER_TICK`] ragged craters in
/// `writer`, refunds excess post-fracture momentum `(J_stop - J_break)` onto the impacting body,
/// clears crushed manifolds so the body does not falsely self-shatter or warm-start off broken
/// voxels, and emits conserved [`RubbleBurst`]s.
#[inline(never)]
pub(crate) fn evaluate_world_crushes(
    bw: &mut BodyWorld,
    writer: &mut WorldWriter,
    manifolds: &mut [Manifold],
) -> WorldCrushOutcome {
    let mut outcome = WorldCrushOutcome::default();
    if manifolds.is_empty() {
        return outcome;
    }

    // Fast pre-filter: minimum hardness-adjusted breakable strength across all non-air rows
    // (single pass over a tiny material table; skips all gentle resting/bouncing manifolds).
    let min_strength = {
        let mats = writer.world().materials();
        let mut ms = u16::MAX;
        for m in mats.rows().iter().skip(1) {
            if !m.flags.contains(svet_world::MaterialFlags::INDESTRUCTIBLE)
                && !m.is_liquid()
                && m.compressive_strength > 0
            {
                ms = ms.min(m.compressive_strength);
            }
        }
        if ms == u16::MAX { 1000 } else { ms }
    };
    let fast_floor = i128::from(FIXED_ONE) * i128::from(min_strength) * CRUSH_STRESS_SCALE;

    // Aggregate world contact manifolds by `(body_b, dominant_face_dir)` in reusable flat sorted
    // scratch (`0` steady-state heap allocations; identical accumulation sequence to BTreeMap).
    let cs = &mut bw.scratch.constitutive;
    cs.crush_hits.clear();
    cs.crush_manifold_indices.clear();
    cs.crush_candidates.clear();

    for (idx, m) in manifolds.iter().enumerate() {
        if m.body_a.is_some() || m.len == 0 {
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
        let j_m = shr_round(sum_jn, IMPULSE_SHIFT);
        if j_m <= 0 {
            continue;
        }
        let axis = (0..3).max_by_key(|&k| m.normal[k].abs()).unwrap_or(2);
        let dir_key = (axis as u8) * 2 + u8::from(m.normal[axis] >= 0);
        let n_pts = m.len as i128;
        let m_pos = pos_sum.map(|s| div_round(s, n_pts));
        cs.crush_hits.push(RawCrushHit {
            key: (m.body_b, dir_key),
            manifold_idx: idx,
            j_m,
            m_pos,
            normal: m.normal,
        });
    }

    if cs.crush_hits.is_empty() {
        return outcome;
    }

    cs.crush_hits
        .sort_unstable_by_key(|h| (h.key, h.manifold_idx));

    let mut run_start = 0usize;
    while run_start < cs.crush_hits.len() {
        let key = cs.crush_hits[run_start].key;
        let idx_start = cs.crush_manifold_indices.len();
        let mut j_stop = 0i128;
        let mut pos_weighted = [0i128; 3];
        let mut normal_weighted = [0i128; 3];
        let mut cursor = run_start;
        while cursor < cs.crush_hits.len() && cs.crush_hits[cursor].key == key {
            let h = cs.crush_hits[cursor];
            cs.crush_manifold_indices.push(h.manifold_idx);
            j_stop = j_stop.saturating_add(h.j_m);
            for k in 0..3 {
                pos_weighted[k] = pos_weighted[k].saturating_add(h.m_pos[k].saturating_mul(h.j_m));
                normal_weighted[k] = normal_weighted[k]
                    .saturating_add(i128::from(h.normal[k]).saturating_mul(h.j_m));
            }
            cursor += 1;
        }
        let idx_end = cs.crush_manifold_indices.len();
        run_start = cursor;

        if j_stop <= fast_floor {
            continue;
        }
        let cand = FlatCrushCandidate {
            body_id: key.0,
            idx_start,
            idx_end,
            pos: Fixed3(pos_weighted.map(|s| div_round(s, j_stop) as i64)),
            normal: normal_weighted.map(|s| div_round(s, j_stop) as i64),
            j_stop,
        };
        if let Some(prev) = cs
            .crush_candidates
            .last_mut()
            .filter(|prev| prev.body_id == key.0)
        {
            if j_stop > prev.j_stop {
                *prev = cand;
            }
        } else {
            cs.crush_candidates.push(cand);
        }
    }

    if cs.crush_candidates.is_empty() {
        return outcome;
    }

    cs.crush_candidates
        .sort_unstable_by_key(|c| (Reverse(c.j_stop), c.body_id));

    let n_cands = bw.scratch.constitutive.crush_candidates.len();
    let mut crushes = 0usize;
    for ci in 0..n_cands {
        if crushes >= MAX_CRUSHES_PER_TICK {
            break;
        }
        let cand = bw.scratch.constitutive.crush_candidates[ci];
        if apply_world_crush(bw, writer, manifolds, cand, &mut outcome) {
            crushes += 1;
        }
    }
    outcome
}

fn apply_world_crush(
    bw: &mut BodyWorld,
    writer: &mut WorldWriter,
    manifolds: &mut [Manifold],
    cand: FlatCrushCandidate,
    outcome: &mut WorldCrushOutcome,
) -> bool {
    let (body_aabb, body_pos, body_mass, body_inv_i, body_rot, body_mat, body_hardness) = {
        let Some(b) = bw.get(cand.body_id) else {
            return false;
        };
        if b.mass <= 0 || b.inv_mass <= 0 {
            return false;
        }
        (
            b.world_aabb(),
            b.pos,
            b.mass,
            b.inv_inertia_local,
            b.rotation_matrix(),
            b.dominant_material,
            b.hardness.max(1),
        )
    };

    // Dominant normal axis (world -> body). Static voxels lie along `-normal`.
    let axis = (0..3).max_by_key(|&k| cand.normal[k].abs()).unwrap_or(2);
    let sign = if cand.normal[axis] >= 0 { 1i32 } else { -1i32 };

    // Build tight impact footprint `[lo..hi)` (half-open voxels) across the body's struck face,
    // starting 2 voxels back along `+normal` so deep fast-impact penetration still finds the true
    // outermost struck surface layer.
    let mut sample_lo = [0i32; 3];
    let mut sample_hi = [0i32; 3];
    for k in 0..3 {
        if k == axis {
            let edge_fixed = cand.pos.0[k] - i64::from(sign) * FIXED_HALF;
            let edge_vox = edge_fixed.div_euclid(FIXED_ONE) as i32;
            if sign > 0 {
                sample_hi[k] = edge_vox + 3;
                sample_lo[k] = edge_vox + 1 - CRATER_SAMPLE_DEPTH;
            } else {
                sample_lo[k] = edge_vox - 2;
                sample_hi[k] = edge_vox + CRATER_SAMPLE_DEPTH;
            }
        } else {
            let center_vox = cand.pos.0[k].div_euclid(FIXED_ONE) as i32;
            let blo = body_aabb.0[k].div_euclid(FIXED_ONE) as i32;
            let bhi = ((body_aabb.1[k] - 1).div_euclid(FIXED_ONE) as i32).max(blo) + 1;
            sample_lo[k] = blo.max(center_vox - MAX_CRATER_HALF_SPAN);
            sample_hi[k] = bhi
                .min(center_vox + MAX_CRATER_HALF_SPAN)
                .max(sample_lo[k] + 1);
        }
    }

    // Measure struck surface columns' `Material::compressive_strength` and `hardness`; reject
    // indestructible surfaces and soft strikers (`2 * H_striker < H_target`) that cannot indent
    // a harder surface (ADR-0144).
    let scan = {
        let world = writer.world();
        let mats = world.materials();
        scan_crush_footprint(world, &mats, sample_lo, sample_hi, axis, sign)
    };
    if scan.breakable_voxels == 0
        || scan.indestructible_voxels * 2 > scan.breakable_voxels
        || u32::from(body_hardness) * 2 < u32::from(scan.avg_hardness)
    {
        return false;
    }

    // When the target is harder than the striker (within the `2x` hardness gate), indentation
    // resistance scales up by `H_target / H_striker`; harder strikers indent at the target's
    // baseline `compressive_strength` without double-discounting soft materials (ADR-0144).
    let eff_target_h = scan.avg_hardness.max(body_hardness).max(1);
    let j_break = div_round(
        scan.col_strength_sum
            .saturating_mul(i128::from(FIXED_ONE))
            .saturating_mul(CRUSH_STRESS_SCALE)
            .saturating_mul(i128::from(eff_target_h)),
        i128::from(body_hardness),
    )
    .max(1);
    if cand.j_stop <= j_break {
        return false;
    }

    // Build a 5-voxel-deep ragged box (`min_span = 5` -> `max_inset = 1` in `RaggedMask`) aligned
    // to `scan.outer_vox`: transverse axes padded by 2 voxels (1-voxel clearance + 1-voxel ragged
    // rim so the falling body never snags on its own crater rim) and normal axis spanning
    // `[outer - 3 .. outer + 2)` (for `sign > 0`) so 3 full inner layers starting at `outer_vox`
    // clear 100% cleanly.
    let mut carve_lo = sample_lo;
    let mut carve_hi = sample_hi;
    for k in 0..3 {
        if k == axis {
            if sign > 0 {
                carve_hi[k] = scan.outer_vox + 2;
                carve_lo[k] = scan.outer_vox - 3;
            } else {
                carve_lo[k] = scan.outer_vox - 1;
                carve_hi[k] = scan.outer_vox + 4;
            }
        } else {
            carve_lo[k] = sample_lo[k] - 2;
            carve_hi[k] = sample_hi[k] + 2;
        }
    }
    let seed = crush_seed(cand.body_id.0, carve_lo, carve_hi, cand.j_stop);
    let op = EditOp::box_(
        Fixed3(carve_lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(carve_hi.map(|v| i64::from(v) * FIXED_ONE)),
        Mode::Carve,
    )
    .with_ragged(seed);

    let Ok(res) = writer.apply(&op) else {
        return false;
    };
    if res.changed_from.is_empty() {
        return false;
    }

    // Refund excess post-fracture impulse `(J_stop - J_break)` back onto the impacting body
    // along `-normal` so heavy falling towers plow through weaker roofs conserving momentum.
    let j_refund = cand.j_stop - j_break;
    let dv_mag = div_round(j_refund, i128::from(body_mass));
    let dv = [0, 1, 2].map(|k| {
        -shr_round(dv_mag.saturating_mul(i128::from(cand.normal[k])), Q30_SHIFT)
            .clamp(i128::from(i64::MIN / 2), i128::from(i64::MAX / 2)) as i64
    });

    // Angular velocity refund for off-center corner impacts: `-I^-1 * (r x (J_refund * n))`.
    let r = [0, 1, 2].map(|k| cand.pos.0[k] - body_pos.0[k]);
    let j_vec = [0, 1, 2].map(|k| {
        -shr_round(
            j_refund.saturating_mul(i128::from(cand.normal[k])),
            Q30_SHIFT,
        )
    });
    let tau = [
        i128::from(r[1]) * j_vec[2] - i128::from(r[2]) * j_vec[1],
        i128::from(r[2]) * j_vec[0] - i128::from(r[0]) * j_vec[2],
        i128::from(r[0]) * j_vec[1] - i128::from(r[1]) * j_vec[0],
    ];
    let inv_i_world = world_inv_inertia(&body_rot, &body_inv_i);
    let raw_dw = tensor_mul_vec(&inv_i_world, tau);
    let ang_shift = INV_INERTIA_SHIFT - ANG_SHIFT;
    let d_ang = raw_dw.map(|c| {
        shr_round(c, ang_shift).clamp(i128::from(i32::MIN / 2), i128::from(i32::MAX / 2)) as i32
    });

    bw.apply_crush_refund(cand.body_id, dv, d_ang);

    // Clear every crushed manifold in this contact group so post-solve body fracture does not
    // shatter the falling block against a roof that just yielded, and warm-start does not replay
    // stale impulse next tick.
    for ii in cand.idx_start..cand.idx_end {
        let idx = bw.scratch.constitutive.crush_manifold_indices[ii];
        manifolds[idx].len = 0;
    }

    emit_crush_feedback(
        bw,
        cand,
        &res,
        dv,
        seed,
        j_break,
        scan.dominant_mat,
        body_mat,
    );
    outcome.merge_edit(&res.changed_from, &res.touched, res.aabb);
    true
}

#[allow(
    clippy::too_many_arguments,
    reason = "records conserved rubble burst, contact telemetry and wake region from one crush"
)]
fn emit_crush_feedback(
    bw: &mut BodyWorld,
    cand: FlatCrushCandidate,
    res: &svet_world::EditResult,
    dv: [i64; 3],
    seed: u32,
    j_break: i128,
    dominant_mat: MaterialId,
    body_mat: MaterialId,
) {
    let burst_pos = res.aabb.map_or(cand.pos, |(alo, ahi)| {
        Fixed3([0, 1, 2].map(|k| {
            div_round(
                (i128::from(alo.0[k]) + i128::from(ahi.0[k]) + 1) * i128::from(FIXED_ONE),
                2,
            ) as i64
        }))
    });
    let burst_vel = Fixed3(dv.map(|v| v / 2));
    let span = res.aabb.map_or(2 * FIXED_ONE, |(alo, ahi)| {
        let max_d = (0..3)
            .map(|k| i64::from(ahi.0[k] - alo.0[k] + 1))
            .max()
            .unwrap_or(2);
        (max_d * FIXED_HALF).min(i64::from(i32::MAX))
    }) as i32;
    bw.push_rubble_burst(RubbleBurst {
        pos: burst_pos,
        base_vel: burst_vel,
        radius_fixed: span,
        full_voxel: true,
        seed,
        counts: res.changed_from.clone(),
    });

    bw.push_contact_event(ContactEvent {
        pos: cand.pos,
        normal_impulse: j_break.clamp(0, i128::from(i64::MAX)) as i64,
        tangent_speed: 0,
        mat_a: dominant_mat,
        mat_b: body_mat,
        fractured: true,
    });

    if let Some((alo, ahi)) = res.aabb {
        bw.wake_region(alo, ahi);
    }
}

struct FootprintScan {
    breakable_voxels: u32,
    indestructible_voxels: u32,
    col_strength_sum: i128,
    avg_hardness: u16,
    dominant_mat: MaterialId,
    outer_vox: i32,
}

fn scan_crush_footprint(
    world: &World,
    mats: &MaterialTable,
    lo: [i32; 3],
    hi: [i32; 3],
    axis: usize,
    sign: i32,
) -> FootprintScan {
    let t1 = (axis + 1) % 3;
    let t2 = (axis + 2) % 3;
    let mut breakable_voxels = 0u32;
    let mut indestructible_voxels = 0u32;
    let mut col_strength_sum = 0i128;
    let mut col_hardness_sum = 0u64;
    let mut col_count = 0u32;
    let mut dominant_mat = AIR;
    let mut outer_vox = if sign > 0 { i32::MIN } else { i32::MAX };

    for v2 in lo[t2]..hi[t2] {
        for v1 in lo[t1]..hi[t1] {
            let mut col_first: Option<MaterialId> = None;
            let mut n = if sign > 0 { hi[axis] - 1 } else { lo[axis] };
            for _ in lo[axis]..hi[axis] {
                let mut p = [0i32; 3];
                p[axis] = n;
                p[t1] = v1;
                p[t2] = v2;
                if let Some(m) = world.material_at(VoxelCoord(p))
                    && m != AIR
                    && !mats.is_liquid(m)
                {
                    if mats.is_indestructible(m) {
                        indestructible_voxels += 1;
                    } else {
                        breakable_voxels += 1;
                        if sign > 0 {
                            outer_vox = outer_vox.max(n);
                        } else {
                            outer_vox = outer_vox.min(n);
                        }
                        if col_first.is_none() {
                            col_first = Some(m);
                        }
                    }
                }
                n -= sign;
            }
            if let Some(m) = col_first {
                let row = mats.get(m);
                let s = row.map_or(1000u16, |r| r.compressive_strength).max(1);
                let h = row.map_or(200u16, |r| r.hardness).max(1);
                col_strength_sum = col_strength_sum.saturating_add(i128::from(s));
                col_hardness_sum += u64::from(h);
                col_count += 1;
                if dominant_mat == AIR {
                    dominant_mat = m;
                }
            }
        }
    }

    let avg_hardness = if col_count > 0 {
        (col_hardness_sum / u64::from(col_count)).clamp(1, u64::from(u16::MAX)) as u16
    } else {
        200
    };

    FootprintScan {
        breakable_voxels,
        indestructible_voxels,
        col_strength_sum,
        avg_hardness,
        dominant_mat,
        outer_vox,
    }
}

fn crush_seed(body_id: u32, lo: [i32; 3], hi: [i32; 3], j_stop: i128) -> u32 {
    let mut h = mix64(u64::from(body_id) ^ 0xC805_0197_0000_0002);
    for v in lo.into_iter().chain(hi) {
        h = mix64(h ^ u64::from(v as u32));
    }
    h = mix64(h ^ (j_stop as u64));
    (h as u32).max(1)
}
