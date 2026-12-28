//! Fixed-point OBB-vs-OBB / OBB-vs-world SAT narrowphase and 4-point Sutherland-Hodgman
//! contact manifold generation (ADR-0127).

use svet_world::fixed::isqrt;
use svet_world::layout::{Brick, brick_slot};
use svet_world::{AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, FIXED_ONE, Fixed3, MaterialId, World};

use crate::BodyId;
use crate::shape::{
    LocalBox, Mat3Q30, Q30_ONE, Q30_SHIFT, cross64, div_round, dot64, greedy_merge_mask_8,
    normalize_vec_q30, rotate_q30, shr_round,
};

/// Oriented bounding box in world `Fixed3` coordinates with `Q30` orthonormal axes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Obb {
    /// Center in world `1/256` voxel coordinates.
    pub center: [i64; 3],
    /// Local `+X, +Y, +Z` axes in world space, each unit length at [`Q30_ONE`].
    pub axes: [[i64; 3]; 3],
    /// Half-extents along each local axis, in `1/256` voxel.
    pub half: [i64; 3],
}

impl Obb {
    /// Transforms a body's [`LocalBox`] into world space.
    pub(crate) fn from_local(pos: Fixed3, rot: &Mat3Q30, b: LocalBox) -> Self {
        let off = rotate_q30(rot, b.center.map(i64::from));
        let center = [pos.0[0] + off[0], pos.0[1] + off[1], pos.0[2] + off[2]];
        let axes = [
            [rot[0][0], rot[1][0], rot[2][0]],
            [rot[0][1], rot[1][1], rot[2][1]],
            [rot[0][2], rot[1][2], rot[2][2]],
        ];
        Self {
            center,
            axes,
            half: b.half.map(i64::from),
        }
    }

    /// Axis-aligned world box `[min, max]` in `Fixed3`.
    pub(crate) fn from_aabb(min: [i64; 3], max: [i64; 3]) -> Self {
        let half = [0, 1, 2].map(|k| (max[k] - min[k]) / 2);
        let center = [0, 1, 2].map(|k| min[k] + half[k]);
        Self {
            center,
            axes: [[Q30_ONE, 0, 0], [0, Q30_ONE, 0], [0, 0, Q30_ONE]],
            half,
        }
    }

    /// Tight world-space AABB `[min, max]` in `Fixed3`.
    pub(crate) fn world_aabb(&self) -> ([i64; 3], [i64; 3]) {
        let mut ext = [0i64; 3];
        for (r, ext_r) in ext.iter_mut().enumerate() {
            let s = i128::from(self.axes[0][r].abs()) * i128::from(self.half[0])
                + i128::from(self.axes[1][r].abs()) * i128::from(self.half[1])
                + i128::from(self.axes[2][r].abs()) * i128::from(self.half[2]);
            *ext_r = ((s + i128::from(Q30_ONE) - 1) >> Q30_SHIFT) as i64;
        }
        (
            [0, 1, 2].map(|k| self.center[k] - ext[k]),
            [0, 1, 2].map(|k| self.center[k] + ext[k]),
        )
    }

    /// Projected half-extent of this OBB onto unit axis `axis` (`Q30`), in `Fixed3`.
    #[inline]
    fn project_radius(&self, axis: [i64; 3]) -> i64 {
        let mut acc = 0i128;
        for k in 0..3 {
            let d = shr_round(dot64(self.axes[k], axis).abs(), Q30_SHIFT);
            acc += d * i128::from(self.half[k]);
        }
        shr_round(acc, Q30_SHIFT) as i64
    }
}

/// One contact point inside a [`Manifold`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactPoint {
    /// World-space contact position in `1/256` voxel.
    pub point: Fixed3,
    /// Penetration depth in `1/256` voxel (`>= 0`).
    pub penetration: i64,
    /// Stable feature identifier matching impulses across ticks for warm-starting.
    pub feature_id: u64,
    /// Accumulated normal impulse (`Q16 * mass * Fixed3 / tick`).
    pub normal_impulse: i128,
    /// Accumulated tangential friction impulses along the contact tangent basis `(t1, t2)`.
    pub tangent_impulse: [i128; 2],
}

impl Default for ContactPoint {
    fn default() -> Self {
        Self {
            point: Fixed3([0; 3]),
            penetration: 0,
            feature_id: 0,
            normal_impulse: 0,
            tangent_impulse: [0; 2],
        }
    }
}

/// Persistent up-to-4-point contact manifold between two bodies (or static world `None` and
/// dynamic body `B`). The normal always points from `body_a` toward `body_b`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifold {
    /// First body, or `None` when colliding with the static voxel world.
    pub body_a: Option<BodyId>,
    /// Second body (always dynamic).
    pub body_b: BodyId,
    /// Unit contact normal pointing from A toward B, in `Q30`.
    pub normal: [i64; 3],
    /// Combined Coulomb friction in `1/256` units (`0..=255`).
    pub friction: u8,
    /// Combined restitution in `1/256` units (`0..=255`).
    pub restitution: u8,
    /// Series effective hardness `2 * H_a * H_b / (H_a + H_b)` for Hertzian yield clamping.
    pub(crate) eff_hardness: u16,
    /// Minimum compressive yield strength of the two colliding surfaces (`0` = indestructible).
    pub(crate) yield_strength: u16,
    /// Contact points (`0..self.len` are active).
    pub points: [ContactPoint; 4],
    /// Number of active contact points (`0..=4`).
    pub len: usize,
}

impl Manifold {
    /// Active contact points slice.
    pub fn active_points(&self) -> &[ContactPoint] {
        &self.points[..self.len]
    }

    /// Mutable active contact points slice.
    pub fn active_points_mut(&mut self) -> &mut [ContactPoint] {
        &mut self.points[..self.len]
    }
}

/// Surface material properties carried by merged static world boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SurfaceProps {
    pub friction: u8,
    pub restitution: u8,
    pub hardness: u16,
    pub yield_strength: u16,
}

/// World solid box merged from `svet-world` bricks with its physics surface properties.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WorldBox {
    /// Minimum corner in `Fixed3`.
    pub min: [i64; 3],
    /// Maximum corner in `Fixed3`.
    pub max: [i64; 3],
    /// Combined surface mechanics of the merged world box.
    pub surface: SurfaceProps,
}

type RawWorldBox = ([i32; 3], [i32; 3], SurfaceProps);

/// Extracts greedy-merged solid boxes from `world` overlapping `[lo, hi]` (`Fixed3`), merged
/// across brick boundaries for smooth face sliding.
pub(crate) fn collect_world_boxes(
    world: &World,
    lo: [i64; 3],
    hi: [i64; 3],
    out: &mut Vec<WorldBox>,
) {
    out.clear();
    if (0..3).any(|k| lo[k] >= hi[k]) {
        return;
    }
    let store = world.store();
    let resident = store.len();
    if resident == 0 {
        return;
    }
    let one = FIXED_ONE;
    let vlo = lo.map(|v| v.div_euclid(one).saturating_sub(1));
    let vhi = hi.map(|v| v.saturating_sub(1).div_euclid(one).saturating_add(1));
    let ce = i64::from(CHUNK_EDGE);
    let be = i64::from(BRICK_EDGE);
    let clo = vlo.map(|v| v.div_euclid(ce).max(i64::from(i32::MIN)));
    let chi = vhi.map(|v| v.div_euclid(ce).min(i64::from(i32::MAX)));
    if (0..3).any(|k| clo[k] > chi[k]) {
        return;
    }
    let materials = world.materials();

    let mut raw: Vec<RawWorldBox> = Vec::new();
    let mat_props = |m: MaterialId| -> SurfaceProps {
        let yield_strength = if materials.is_indestructible(m) {
            0
        } else {
            materials
                .get(m)
                .map_or(1000, |r| r.compressive_strength)
                .max(1)
        };
        let (friction, restitution, hardness) = materials.get(m).map_or((128, 12, 200), |r| {
            (r.friction, r.restitution, r.hardness.max(1))
        });
        SurfaceProps {
            friction,
            restitution,
            hardness,
            yield_strength,
        }
    };

    let mut visit_chunk = |cc: ChunkCoord| {
        let Some(chunk_arc) = store.get(cc) else {
            return;
        };
        let chunk = chunk_arc.read().unwrap_or_else(|e| e.into_inner());
        let cv = cc.0.map(|v| i64::from(v) * ce);
        let blo = [0, 1, 2].map(|k| ((vlo[k] - cv[k]).div_euclid(be)).clamp(0, 7));
        let bhi = [0, 1, 2].map(|k| ((vhi[k] - cv[k]).div_euclid(be)).clamp(0, 7));
        for bz in blo[2]..=bhi[2] {
            for by in blo[1]..=bhi[1] {
                for bx in blo[0]..=bhi[0] {
                    let slot = brick_slot([bx as i32, by as i32, bz as i32]);
                    let bv = [cv[0] + bx * be, cv[1] + by * be, cv[2] + bz * be];
                    match chunk.brick(slot) {
                        Brick::Uniform(AIR) => {}
                        Brick::Uniform(m) if materials.is_liquid(*m) => {}
                        Brick::Uniform(m) => {
                            let bmin = [0, 1, 2].map(|k| bv[k].max(vlo[k]) as i32);
                            let bmax = [0, 1, 2].map(|k| (bv[k] + be).min(vhi[k] + 1) as i32);
                            if (0..3).all(|k| bmin[k] < bmax[k]) {
                                raw.push((bmin, bmax, mat_props(*m)));
                            }
                        }
                        full @ Brick::Full(_) => {
                            extract_full_brick(
                                full, bv, vlo, vhi, &materials, &mat_props, &mut raw,
                            );
                        }
                    }
                }
            }
        }
    };

    let volume = (0..3).fold(1u128, |acc, k| {
        acc.saturating_mul((i128::from(chi[k]) - i128::from(clo[k]) + 1) as u128)
    });
    if volume > 256 && volume > resident as u128 {
        for cc in store.coords() {
            let c = cc.0.map(i64::from);
            if (0..3).any(|k| c[k] < clo[k] || c[k] > chi[k]) {
                continue;
            }
            visit_chunk(cc);
        }
    } else {
        for cx in clo[0]..=chi[0] {
            for cy in clo[1]..=chi[1] {
                for cz in clo[2]..=chi[2] {
                    visit_chunk(ChunkCoord([cx as i32, cy as i32, cz as i32]));
                }
            }
        }
    }

    merge_world_boxes_i32(&mut raw);
    for (bmin, bmax, surface) in raw {
        out.push(WorldBox {
            min: bmin.map(|v| i64::from(v) * one),
            max: bmax.map(|v| i64::from(v) * one),
            surface,
        });
    }
}

/// Extracts greedy-merged solid sub-boxes from one `Brick::Full` inside `[vlo, vhi]`.
fn extract_full_brick(
    full: &Brick,
    bv: [i64; 3],
    vlo: [i64; 3],
    vhi: [i64; 3],
    materials: &svet_world::MaterialTable,
    mat_props: &impl Fn(MaterialId) -> SurfaceProps,
    raw: &mut Vec<RawWorldBox>,
) {
    let be = i64::from(BRICK_EDGE);
    let elo = [0, 1, 2].map(|k| (vlo[k].max(bv[k]) - bv[k]) as u8);
    let ehi = [0, 1, 2].map(|k| (vhi[k].min(bv[k] + be - 1) - bv[k]) as u8);
    let mut mask = [0u8; 64];
    let (mut fric_sum, mut rest_sum, mut hard_sum, mut ys_sum, mut ys_cnt, mut count) =
        (0u32, 0u32, 0u64, 0u64, 0u32, 0u32);
    full.for_each_solid_in(elo, ehi, |i, m| {
        if materials.is_liquid(m) {
            return;
        }
        let (lx, ly, lz) = (i % 8, (i / 8) % 8, i / 64);
        mask[lz * 8 + ly] |= 1u8 << lx;
        let sp = mat_props(m);
        fric_sum += u32::from(sp.friction);
        rest_sum += u32::from(sp.restitution);
        hard_sum += u64::from(sp.hardness);
        if sp.yield_strength > 0 {
            ys_sum += u64::from(sp.yield_strength);
            ys_cnt += 1;
        }
        count += 1;
    });
    if count == 0 {
        return;
    }
    let surface = SurfaceProps {
        friction: (fric_sum / count) as u8,
        restitution: (rest_sum / count) as u8,
        hardness: (hard_sum / u64::from(count)).clamp(1, u64::from(u16::MAX)) as u16,
        yield_strength: if ys_cnt > 0 {
            (ys_sum / u64::from(ys_cnt)).clamp(1, u64::from(u16::MAX)) as u16
        } else {
            0
        },
    };
    let mut local_boxes = Vec::new();
    greedy_merge_mask_8(&mut mask, [0, 0, 0], &mut local_boxes);
    for [lo, hi] in local_boxes {
        raw.push((
            [0, 1, 2].map(|k| (bv[k] + i64::from(lo[k])) as i32),
            [0, 1, 2].map(|k| (bv[k] + i64::from(hi[k])) as i32),
            surface,
        ));
    }
}

/// Merges adjacent world boxes with matching surface properties along X, Y, Z.
fn merge_world_boxes_i32(boxes: &mut Vec<RawWorldBox>) {
    if boxes.len() <= 1 {
        return;
    }
    let mut changed = true;
    while changed {
        changed = false;
        for axis in 0..3usize {
            let (a1, a2) = ((axis + 1) % 3, (axis + 2) % 3);
            boxes.sort_unstable_by_key(|b| (b.2, b.0[a1], b.1[a1], b.0[a2], b.1[a2], b.0[axis]));
            let mut write = 0usize;
            for read in 0..boxes.len() {
                let cur = boxes[read];
                if write > 0 {
                    let prev = &mut boxes[write - 1];
                    if prev.2 == cur.2
                        && prev.0[a1] == cur.0[a1]
                        && prev.1[a1] == cur.1[a1]
                        && prev.0[a2] == cur.0[a2]
                        && prev.1[a2] == cur.1[a2]
                        && prev.1[axis] == cur.0[axis]
                    {
                        prev.1[axis] = cur.1[axis];
                        changed = true;
                        continue;
                    }
                }
                boxes[write] = cur;
                write += 1;
            }
            boxes.truncate(write);
        }
    }
}

/// Raw SAT output before manifold grouping and warm-start matching.
#[derive(Clone, Debug)]
pub(crate) struct RawContact {
    pub normal: [i64; 3],
    pub points: [ContactPoint; 4],
    pub len: usize,
}

/// Tests two OBBs with 15-axis fixed-point SAT and clips up to 4 contact points.
/// The returned normal points from `a` toward `b`.
pub(crate) fn sat_obb_obb(a: &Obb, b: &Obb, tag: u64) -> Option<RawContact> {
    let d = [
        b.center[0] - a.center[0],
        b.center[1] - a.center[1],
        b.center[2] - a.center[2],
    ];
    let mut abs_r = [[0i128; 3]; 3];
    for (row, &axis_a) in abs_r.iter_mut().zip(a.axes.iter()) {
        for (cell, &axis_b) in row.iter_mut().zip(b.axes.iter()) {
            *cell = shr_round(dot64(axis_a, axis_b).abs(), Q30_SHIFT);
        }
    }

    let mut best_face_pen = i64::MAX;
    let mut best_face_axis = 0usize;
    let mut best_face_n = [0i64; 3];

    for (i, (&axis, row)) in a.axes.iter().zip(abs_r.iter()).enumerate() {
        let proj = shr_round(dot64(d, axis), Q30_SHIFT) as i64;
        let rb = shr_round(
            row[0] * i128::from(b.half[0])
                + row[1] * i128::from(b.half[1])
                + row[2] * i128::from(b.half[2]),
            Q30_SHIFT,
        ) as i64;
        let pen = a.half[i] + rb - proj.abs();
        if pen < 0 {
            return None;
        }
        if pen < best_face_pen {
            best_face_pen = pen;
            best_face_axis = i;
            best_face_n = if proj < 0 { axis.map(|c| -c) } else { axis };
        }
    }

    for (j, &axis) in b.axes.iter().enumerate() {
        let proj = shr_round(dot64(d, axis), Q30_SHIFT) as i64;
        let ra = shr_round(
            abs_r[0][j] * i128::from(a.half[0])
                + abs_r[1][j] * i128::from(a.half[1])
                + abs_r[2][j] * i128::from(a.half[2]),
            Q30_SHIFT,
        ) as i64;
        let pen = ra + b.half[j] - proj.abs();
        if pen < 0 {
            return None;
        }
        if pen < best_face_pen {
            best_face_pen = pen;
            best_face_axis = 3 + j;
            best_face_n = if proj < 0 { axis.map(|c| -c) } else { axis };
        }
    }

    let (best_edge_pen, best_edge_axis, best_edge_n) = sat_edge_axes(a, b, d, best_face_pen)?;

    let use_edge = best_edge_pen < i64::MAX
        && i128::from(best_edge_pen) * 100 + 200 < i128::from(best_face_pen) * 95;
    if use_edge {
        let i = (best_edge_axis - 6) / 3;
        let j = (best_edge_axis - 6) % 3;
        let pt = edge_edge_contact(a, b, i, j, best_edge_n, best_edge_pen, tag);
        let mut points = [ContactPoint::default(); 4];
        points[0] = pt;
        return Some(RawContact {
            normal: best_edge_n,
            points,
            len: 1,
        });
    }

    let (points, len) = clip_face_manifold(a, b, best_face_axis, best_face_n, tag);
    if len == 0 {
        return None;
    }
    Some(RawContact {
        normal: best_face_n,
        points,
        len,
    })
}

/// Tests the 9 edge-edge SAT cross axes, rejecting separated pairs before normalizing.
fn sat_edge_axes(
    a: &Obb,
    b: &Obb,
    d: [i64; 3],
    best_face_pen: i64,
) -> Option<(i64, usize, [i64; 3])> {
    let mut best_edge_pen = i64::MAX;
    let mut best_edge_axis = 0usize;
    let mut best_edge_n = [0i64; 3];
    let min_cross = i128::from(Q30_ONE / 64);
    let min_cross2 = min_cross * min_cross;
    let need_edge_pen = best_face_pen > 2;
    let dot_u = |ax: [i64; 3], v: [i128; 3]| -> i128 {
        i128::from(ax[0]) * v[0] + i128::from(ax[1]) * v[1] + i128::from(ax[2]) * v[2]
    };
    for i in 0..3usize {
        for j in 0..3usize {
            let raw = cross64(a.axes[i], b.axes[j]).map(|c| shr_round(c, Q30_SHIFT));
            let len2 = raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2];
            if len2 < min_cross2 {
                continue;
            }
            let dist_u = dot_u(d, raw).abs();
            let mut ra_u = 0i128;
            let mut rb_u = 0i128;
            for k in 0..3 {
                if k != i {
                    ra_u +=
                        shr_round(dot_u(a.axes[k], raw).abs(), Q30_SHIFT) * i128::from(a.half[k]);
                }
                if k != j {
                    rb_u +=
                        shr_round(dot_u(b.axes[k], raw).abs(), Q30_SHIFT) * i128::from(b.half[k]);
                }
            }
            if dist_u > ra_u + rb_u + i128::from(Q30_ONE) {
                return None;
            }
            if !need_edge_pen && dist_u + i128::from(Q30_ONE) < ra_u + rb_u {
                continue;
            }
            let Some(axis) = normalize_vec_q30(raw) else {
                continue;
            };
            let proj = shr_round(dot64(d, axis), Q30_SHIFT) as i64;
            let pen = a.project_radius(axis) + b.project_radius(axis) - proj.abs();
            if pen < 0 {
                return None;
            }
            if need_edge_pen && pen < best_edge_pen {
                best_edge_pen = pen;
                best_edge_axis = 6 + i * 3 + j;
                best_edge_n = if proj < 0 { axis.map(|c| -c) } else { axis };
            }
        }
    }
    Some((best_edge_pen, best_edge_axis, best_edge_n))
}

/// Computes the single closest-point contact between supporting edges `a.axes[i]` and `b.axes[j]`.
fn edge_edge_contact(
    a: &Obb,
    b: &Obb,
    i: usize,
    j: usize,
    normal: [i64; 3],
    pen: i64,
    tag: u64,
) -> ContactPoint {
    let support_mid = |obb: &Obb, edge_idx: usize, dir: [i64; 3]| -> [i64; 3] {
        let mut p = obb.center;
        for k in 0..3 {
            if k == edge_idx {
                continue;
            }
            let sign = if dot64(obb.axes[k], dir) >= 0 { 1 } else { -1 };
            for (c, pc) in p.iter_mut().enumerate() {
                *pc += sign
                    * shr_round(
                        i128::from(obb.axes[k][c]) * i128::from(obb.half[k]),
                        Q30_SHIFT,
                    ) as i64;
            }
        }
        p
    };
    let pa = support_mid(a, i, normal);
    let pb = support_mid(b, j, normal.map(|c| -c));
    let da = a.axes[i];
    let db = b.axes[j];
    let ha = a.half[i];
    let hb = b.half[j];
    let r = [pa[0] - pb[0], pa[1] - pb[1], pa[2] - pb[2]];
    let b_dot = shr_round(dot64(da, db), Q30_SHIFT);
    let c_dot = shr_round(dot64(da, r), Q30_SHIFT);
    let f_dot = shr_round(dot64(db, r), Q30_SHIFT);
    let one = i128::from(Q30_ONE);
    let denom = one * one - b_dot * b_dot;
    let (s, t) = if denom > 0 {
        let mut s =
            div_round(b_dot * f_dot - one * c_dot, denom).clamp(-i128::from(ha), i128::from(ha));
        let t_raw = div_round(b_dot * s + one * f_dot, one);
        let t = t_raw.clamp(-i128::from(hb), i128::from(hb));
        if t != t_raw {
            s = div_round(b_dot * t - one * c_dot, one).clamp(-i128::from(ha), i128::from(ha));
        }
        (s, t)
    } else {
        (0, 0)
    };
    let ca = [0, 1, 2].map(|k| pa[k] + shr_round(s * i128::from(da[k]), Q30_SHIFT) as i64);
    let cb = [0, 1, 2].map(|k| pb[k] + shr_round(t * i128::from(db[k]), Q30_SHIFT) as i64);
    let mid = [0, 1, 2].map(|k| (ca[k] + cb[k]) / 2);
    ContactPoint {
        point: Fixed3(mid),
        penetration: pen.max(0),
        feature_id: (tag << 16) | (1u64 << 15) | ((i as u64) << 4) | (j as u64),
        normal_impulse: 0,
        tangent_impulse: [0; 2],
    }
}

/// Vertex tagged with its clip feature id during Sutherland-Hodgman polygon clipping.
#[derive(Clone, Copy)]
struct ClipVert {
    p: [i64; 3],
    id: u32,
}

/// Clips the incident OBB face against the 4 side planes of the reference OBB face, keeping up
/// to 4 maximal-spread penetrating contact points.
fn clip_face_manifold(
    a: &Obb,
    b: &Obb,
    best_axis: usize,
    normal: [i64; 3],
    tag: u64,
) -> ([ContactPoint; 4], usize) {
    let (ref_obb, inc_obb, ref_idx, ref_n) = if best_axis < 3 {
        (a, b, best_axis, normal)
    } else {
        (b, a, best_axis - 3, normal.map(|c| -c))
    };

    let s1 = (ref_idx + 1) % 3;
    let s2 = (ref_idx + 2) % 3;
    let ref_c = [0, 1, 2].map(|k| {
        ref_obb.center[k]
            + shr_round(
                i128::from(ref_n[k]) * i128::from(ref_obb.half[ref_idx]),
                Q30_SHIFT,
            ) as i64
    });

    // Find the incident face most anti-parallel to ref_n.
    let mut inc_idx = 0usize;
    let mut max_abs = -1i64;
    let mut inc_sign = 1i64;
    for k in 0..3 {
        let d = shr_round(dot64(inc_obb.axes[k], ref_n), Q30_SHIFT) as i64;
        if d.abs() > max_abs {
            max_abs = d.abs();
            inc_idx = k;
            inc_sign = if d > 0 { -1 } else { 1 };
        }
    }
    let inc_c = [0, 1, 2].map(|k| {
        inc_obb.center[k]
            + inc_sign
                * shr_round(
                    i128::from(inc_obb.axes[inc_idx][k]) * i128::from(inc_obb.half[inc_idx]),
                    Q30_SHIFT,
                ) as i64
    });
    let ia1 = (inc_idx + 1) % 3;
    let ia2 = (inc_idx + 2) % 3;
    let e1 = [0, 1, 2].map(|k| {
        shr_round(
            i128::from(inc_obb.axes[ia1][k]) * i128::from(inc_obb.half[ia1]),
            Q30_SHIFT,
        ) as i64
    });
    let e2 = [0, 1, 2].map(|k| {
        shr_round(
            i128::from(inc_obb.axes[ia2][k]) * i128::from(inc_obb.half[ia2]),
            Q30_SHIFT,
        ) as i64
    });

    let signs: [(i64, i64, u32); 4] = [(-1, -1, 0), (1, -1, 1), (1, 1, 2), (-1, 1, 3)];
    let mut poly = [ClipVert { p: [0; 3], id: 0 }; 8];
    let mut n_verts = 4usize;
    for (idx, &(sx, sy, vid)) in signs.iter().enumerate() {
        poly[idx] = ClipVert {
            p: [0, 1, 2].map(|k| inc_c[k] + sx * e1[k] + sy * e2[k]),
            id: (inc_idx as u32) << 4 | vid,
        };
    }

    // Clip against the 4 side planes of the reference face.
    let planes: [([i64; 3], i64, u32); 4] = [
        (ref_obb.axes[s1], ref_obb.half[s1], 1),
        (ref_obb.axes[s1].map(|c| -c), ref_obb.half[s1], 2),
        (ref_obb.axes[s2], ref_obb.half[s2], 3),
        (ref_obb.axes[s2].map(|c| -c), ref_obb.half[s2], 4),
    ];
    let mut scratch = [ClipVert { p: [0; 3], id: 0 }; 8];
    for (plane_n, plane_d, plane_tag) in planes {
        n_verts = clip_polygon_plane(
            &poly[..n_verts],
            ref_c,
            plane_n,
            plane_d,
            plane_tag,
            &mut scratch,
        );
        if n_verts == 0 {
            return ([ContactPoint::default(); 4], 0);
        }
        poly[..n_verts].copy_from_slice(&scratch[..n_verts]);
    }

    // Filter vertices behind (or within 1 fixed unit of) the reference face plane.
    let mut cands = [ContactPoint::default(); 8];
    let mut n_cands = 0usize;
    for v in &poly[..n_verts] {
        let diff = [ref_c[0] - v.p[0], ref_c[1] - v.p[1], ref_c[2] - v.p[2]];
        let pen = shr_round(dot64(diff, ref_n), Q30_SHIFT) as i64;
        if pen >= -1 {
            let clamped = pen.max(0);
            // Place contact point halfway into the overlap along ref_n.
            let half_pen = clamped / 2;
            let pt = [0, 1, 2].map(|k| {
                v.p[k] + shr_round(i128::from(ref_n[k]) * i128::from(half_pen), Q30_SHIFT) as i64
            });
            cands[n_cands] = ContactPoint {
                point: Fixed3(pt),
                penetration: clamped,
                feature_id: (tag << 20) | ((best_axis as u64) << 12) | u64::from(v.id),
                normal_impulse: 0,
                tangent_impulse: [0; 2],
            };
            n_cands += 1;
        }
    }

    reduce_contacts(&cands[..n_cands], normal)
}

/// Clips `input` against `dot(p - origin, plane_n) <= plane_d` (Sutherland-Hodgman).
fn clip_polygon_plane(
    input: &[ClipVert],
    origin: [i64; 3],
    plane_n: [i64; 3],
    plane_d: i64,
    plane_tag: u32,
    out: &mut [ClipVert; 8],
) -> usize {
    let mut count = 0usize;
    let n = input.len();
    if n == 0 {
        return 0;
    }
    let dist_of = |p: [i64; 3]| -> i64 {
        let rel = [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
        shr_round(dot64(rel, plane_n), Q30_SHIFT) as i64 - plane_d
    };
    let mut a = input[n - 1];
    let mut da = dist_of(a.p);
    for &b in input {
        let db = dist_of(b.p);
        let a_in = da <= 0;
        let b_in = db <= 0;
        if a_in && b_in {
            if count < 8 {
                out[count] = b;
                count += 1;
            }
        } else if a_in != b_in {
            let denom = i128::from(db) - i128::from(da);
            let p = if denom != 0 {
                let num = -i128::from(da);
                let (num, denom) = if denom < 0 {
                    (-num, -denom)
                } else {
                    (num, denom)
                };
                [0, 1, 2].map(|k| {
                    a.p[k]
                        + div_round((i128::from(b.p[k]) - i128::from(a.p[k])) * num, denom) as i64
                })
            } else {
                a.p
            };
            let id = ((a.id & 0xFF) << 4) | plane_tag;
            if count < 8 {
                out[count] = ClipVert { p, id };
                count += 1;
            }
            if b_in && count < 8 {
                out[count] = b;
                count += 1;
            }
        }
        a = b;
        da = db;
    }
    count
}

/// Reduces an arbitrary slice of candidate contact points to at most 4 well-spread points
/// maximizing contact support area around the deepest penetration.
pub(crate) fn reduce_contacts(
    cands: &[ContactPoint],
    normal: [i64; 3],
) -> ([ContactPoint; 4], usize) {
    let mut out = [ContactPoint::default(); 4];
    if cands.is_empty() {
        return (out, 0);
    }
    // Zero-allocation stack path for the common <= 8 clipped-face candidates.
    let mut stack_buf = [ContactPoint::default(); 8];
    let mut heap_buf: Vec<ContactPoint> = Vec::new();
    let unique: &[ContactPoint] = if cands.len() <= 8 {
        let mut ulen = 0usize;
        for &c in cands {
            if let Some(existing) = stack_buf[..ulen]
                .iter_mut()
                .find(|u| dist2(u.point.0, c.point.0) <= 4)
            {
                if c.penetration > existing.penetration {
                    *existing = c;
                }
            } else {
                stack_buf[ulen] = c;
                ulen += 1;
            }
        }
        &stack_buf[..ulen]
    } else {
        heap_buf.reserve(cands.len());
        for &c in cands {
            if let Some(existing) = heap_buf
                .iter_mut()
                .find(|u| dist2(u.point.0, c.point.0) <= 4)
            {
                if c.penetration > existing.penetration {
                    *existing = c;
                }
            } else {
                heap_buf.push(c);
            }
        }
        &heap_buf[..]
    };
    if unique.len() <= 4 {
        for (i, c) in unique.iter().enumerate() {
            out[i] = *c;
        }
        return (out, unique.len());
    }

    // 1. Deepest point (deterministic tie-break by coordinates).
    let i0 = (0..unique.len())
        .max_by_key(|&i| (unique[i].penetration, unique[i].point.0))
        .unwrap();
    // 2. Farthest point from i0.
    let i1 = (0..unique.len())
        .filter(|&i| i != i0)
        .max_by_key(|&i| {
            (
                dist2(unique[i].point.0, unique[i0].point.0),
                unique[i].point.0,
            )
        })
        .unwrap();
    // 3. Point maximizing signed triangle area with (i0, i1) projected onto normal.
    let signed_area = |a: [i64; 3], b: [i64; 3], c: [i64; 3]| -> i128 {
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cr = cross64(ab, ac);
        shr_round(
            cr[0] * i128::from(normal[0])
                + cr[1] * i128::from(normal[1])
                + cr[2] * i128::from(normal[2]),
            Q30_SHIFT,
        )
    };
    let i2 = (0..unique.len())
        .filter(|&i| i != i0 && i != i1)
        .max_by_key(|&i| {
            (
                signed_area(unique[i0].point.0, unique[i1].point.0, unique[i].point.0).abs(),
                unique[i].point.0,
            )
        })
        .unwrap();
    let area012 = signed_area(unique[i0].point.0, unique[i1].point.0, unique[i2].point.0);
    // 4. Point maximizing quad area on the opposite side of triangle (i0, i1, i2).
    let quad_score = |p: [i64; 3]| -> i128 {
        let a = signed_area(unique[i0].point.0, unique[i1].point.0, p);
        let b = signed_area(unique[i1].point.0, unique[i2].point.0, p);
        let c = signed_area(unique[i2].point.0, unique[i0].point.0, p);
        if area012 >= 0 {
            (-a).max(0) + (-b).max(0) + (-c).max(0)
        } else {
            a.max(0) + b.max(0) + c.max(0)
        }
    };
    let i3 = (0..unique.len())
        .filter(|&i| i != i0 && i != i1 && i != i2)
        .max_by_key(|&i| {
            (
                quad_score(unique[i].point.0),
                dist2(unique[i].point.0, unique[i0].point.0),
                unique[i].point.0,
            )
        })
        .unwrap();

    out[0] = unique[i0];
    out[1] = unique[i1];
    out[2] = unique[i2];
    out[3] = unique[i3];
    (out, 4)
}

/// Squared Euclidean distance between two `Fixed3` points in `u128`.
#[inline]
pub(crate) fn dist2(a: [i64; 3], b: [i64; 3]) -> u128 {
    let dx = (a[0] - b[0]).unsigned_abs() as u128;
    let dy = (a[1] - b[1]).unsigned_abs() as u128;
    let dz = (a[2] - b[2]).unsigned_abs() as u128;
    dx * dx + dy * dy + dz * dz
}

/// Combines two surface friction values via integer geometric mean (`0..=255`).
#[inline]
pub(crate) fn combine_friction(a: u8, b: u8) -> u8 {
    isqrt(u128::from(a) * u128::from(b)) as u8
}

/// Combines two surface restitutions by series hardness compliance (ADR-0144):
/// `(e_a * H_b + e_b * H_a) / (H_a + H_b)`.
#[inline]
pub(crate) fn combine_restitution(e_a: u8, h_a: u16, e_b: u8, h_b: u16) -> u8 {
    let ha = u32::from(h_a).max(1);
    let hb = u32::from(h_b).max(1);
    ((u32::from(e_a) * hb + u32::from(e_b) * ha) / (ha + hb)).min(255) as u8
}

/// Series effective contact hardness `2 * H_a * H_b / (H_a + H_b)` for Hertzian yield checks.
#[inline]
pub(crate) fn effective_hardness(h_a: u16, h_b: u16) -> u16 {
    let ha = u32::from(h_a).max(1);
    let hb = u32::from(h_b).max(1);
    ((2 * ha * hb) / (ha + hb)).clamp(1, u32::from(u16::MAX)) as u16
}

/// Minimum compressive yield capacity of two contacting surfaces (`0` = both indestructible).
#[inline]
pub(crate) fn combine_yield(a: u16, b: u16) -> u16 {
    match (a, b) {
        (0, y) | (y, 0) => y,
        (x, y) => x.min(y),
    }
}

/// Transfers warm-start impulses from `prev` manifolds into `next` manifolds by matching
/// `(body_a, body_b)` (using binary search on sorted `prev`) and `feature_id` (falling back
/// to nearest contact point within `1/8` voxel).
pub(crate) fn warm_start_manifolds(prev: &[Manifold], next: &mut [Manifold]) {
    const MATCH_DIST2: u128 = 32 * 32; // 1/8 voxel
    if prev.is_empty() {
        return;
    }
    let pair_key = |m: &Manifold| (m.body_a.map_or(0, |id| id.0), m.body_b.0);
    for m in next.iter_mut() {
        let key = pair_key(m);
        let start = prev.partition_point(|old| pair_key(old) < key);
        if start >= prev.len() || pair_key(&prev[start]) != key {
            continue;
        }
        let mut end = start + 1;
        while end < prev.len() && pair_key(&prev[end]) == key {
            end += 1;
        }
        let slice = &prev[start..end];
        let normal = m.normal;
        for p in m.active_points_mut() {
            let mut matched: Option<(i128, [i128; 2])> = None;
            let mut best_d2 = MATCH_DIST2 + 1;
            for old in slice {
                let ndot = shr_round(dot64(old.normal, normal), Q30_SHIFT);
                if ndot < (Q30_ONE * 240 / 256) as i128 {
                    continue;
                }
                for op in old.active_points() {
                    if op.feature_id == p.feature_id && op.feature_id != 0 {
                        matched = Some((op.normal_impulse, op.tangent_impulse));
                        best_d2 = 0;
                        break;
                    }
                    let d2 = dist2(op.point.0, p.point.0);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        matched = Some((op.normal_impulse, op.tangent_impulse));
                    }
                }
                if best_d2 == 0 {
                    break;
                }
            }
            if let Some((jn, jt)) = matched {
                p.normal_impulse = jn;
                p.tangent_impulse = jt;
            }
        }
    }
}

/// Generates world-vs-body manifolds for one dynamic body, merging coplanar world-box hits
/// into at most 4 points per distinct contact normal direction.
pub(crate) fn generate_world_manifolds(
    world: &World,
    body: &crate::solver::RigidBody,
    rot: &Mat3Q30,
    world_scratch: &mut Vec<WorldBox>,
    out: &mut Vec<Manifold>,
) {
    if body.boxes.is_empty() {
        return;
    }
    let mut total_min = [i64::MAX; 3];
    let mut total_max = [i64::MIN; 3];
    let mut obbs: Vec<(Obb, [i64; 3], [i64; 3])> = Vec::with_capacity(body.boxes.len());
    for &lb in &body.boxes {
        let obb = Obb::from_local(body.pos, rot, lb);
        let (lo, hi) = obb.world_aabb();
        for k in 0..3 {
            total_min[k] = total_min[k].min(lo[k]);
            total_max[k] = total_max[k].max(hi[k]);
        }
        obbs.push((obb, lo, hi));
    }
    collect_world_boxes(world, total_min, total_max, world_scratch);
    if world_scratch.is_empty() {
        return;
    }

    // Group raw contacts by similar normal direction.
    struct Group {
        normal: [i64; 3],
        friction: u8,
        restitution: u8,
        eff_hardness: u16,
        yield_strength: u16,
        points: Vec<ContactPoint>,
    }
    let mut groups: Vec<Group> = Vec::new();
    let cos_thresh = i128::from(Q30_ONE) * 252 / 256;

    for (bi, (obb, olo, ohi)) in obbs.iter().enumerate() {
        for (wi, wb) in world_scratch.iter().enumerate() {
            if (0..3).any(|k| ohi[k] < wb.min[k] || olo[k] > wb.max[k]) {
                continue;
            }
            let wobb = Obb::from_aabb(wb.min, wb.max);
            let tag = ((bi as u64) << 12) ^ (wi as u64 + 1);
            let Some(raw) = sat_obb_obb(&wobb, obb, tag) else {
                continue;
            };
            let sp = wb.surface;
            let fric = combine_friction(sp.friction, body.friction);
            let rest =
                combine_restitution(sp.restitution, sp.hardness, body.restitution, body.hardness);
            let eff_h = effective_hardness(sp.hardness, body.hardness);
            let ys = combine_yield(sp.yield_strength, body.fracture_strength);
            if let Some(g) = groups
                .iter_mut()
                .find(|g| shr_round(dot64(g.normal, raw.normal), Q30_SHIFT) >= cos_thresh)
            {
                g.points.extend_from_slice(&raw.points[..raw.len]);
            } else {
                groups.push(Group {
                    normal: raw.normal,
                    friction: fric,
                    restitution: rest,
                    eff_hardness: eff_h,
                    yield_strength: ys,
                    points: raw.points[..raw.len].to_vec(),
                });
            }
        }
    }

    for g in groups {
        let (points, len) = reduce_contacts(&g.points, g.normal);
        if len > 0 {
            out.push(Manifold {
                body_a: None,
                body_b: body.id,
                normal: g.normal,
                friction: g.friction,
                restitution: g.restitution,
                eff_hardness: g.eff_hardness,
                yield_strength: g.yield_strength,
                points,
                len,
            });
        }
    }
}

/// Generates compound OBB-vs-OBB contact manifolds between two bodies (`body_a.id < body_b.id`),
/// grouping coplanar sub-box hits into at most 4 points per distinct contact normal direction.
pub(crate) fn generate_body_body_manifolds(
    body_a: &crate::solver::RigidBody,
    rot_a: &Mat3Q30,
    body_b: &crate::solver::RigidBody,
    rot_b: &Mat3Q30,
    out: &mut Vec<Manifold>,
) {
    if body_a.boxes.is_empty() || body_b.boxes.is_empty() {
        return;
    }
    let eff_hardness = effective_hardness(body_a.hardness, body_b.hardness);
    let yield_strength = combine_yield(body_a.fracture_strength, body_b.fracture_strength);
    // Zero-allocation fast path when both bodies are single-box (cuboids, crates, slabs).
    if body_a.boxes.len() == 1 && body_b.boxes.len() == 1 {
        let oa = Obb::from_local(body_a.pos, rot_a, body_a.boxes[0]);
        let ob = Obb::from_local(body_b.pos, rot_b, body_b.boxes[0]);
        if let Some(raw) = sat_obb_obb(&oa, &ob, 1) {
            out.push(Manifold {
                body_a: Some(body_a.id),
                body_b: body_b.id,
                normal: raw.normal,
                friction: combine_friction(body_a.friction, body_b.friction),
                restitution: combine_restitution(
                    body_a.restitution,
                    body_a.hardness,
                    body_b.restitution,
                    body_b.hardness,
                ),
                eff_hardness,
                yield_strength,
                points: raw.points,
                len: raw.len,
            });
        }
        return;
    }
    let obbs_a: Vec<(Obb, [i64; 3], [i64; 3])> = body_a
        .boxes
        .iter()
        .map(|&lb| {
            let obb = Obb::from_local(body_a.pos, rot_a, lb);
            let (lo, hi) = obb.world_aabb();
            (obb, lo, hi)
        })
        .collect();
    let obbs_b: Vec<(Obb, [i64; 3], [i64; 3])> = body_b
        .boxes
        .iter()
        .map(|&lb| {
            let obb = Obb::from_local(body_b.pos, rot_b, lb);
            let (lo, hi) = obb.world_aabb();
            (obb, lo, hi)
        })
        .collect();

    struct Group {
        normal: [i64; 3],
        points: Vec<ContactPoint>,
    }
    let mut groups: Vec<Group> = Vec::new();
    let cos_thresh = i128::from(Q30_ONE) * 252 / 256;

    for (ai, (oa, alo, ahi)) in obbs_a.iter().enumerate() {
        for (bi, (ob, blo, bhi)) in obbs_b.iter().enumerate() {
            if (0..3).any(|k| ahi[k] < blo[k] || alo[k] > bhi[k]) {
                continue;
            }
            let tag = ((ai as u64) << 12) | (bi as u64 + 1);
            let Some(raw) = sat_obb_obb(oa, ob, tag) else {
                continue;
            };
            if let Some(g) = groups
                .iter_mut()
                .find(|g| shr_round(dot64(g.normal, raw.normal), Q30_SHIFT) >= cos_thresh)
            {
                g.points.extend_from_slice(&raw.points[..raw.len]);
            } else {
                groups.push(Group {
                    normal: raw.normal,
                    points: raw.points[..raw.len].to_vec(),
                });
            }
        }
    }

    let friction = combine_friction(body_a.friction, body_b.friction);
    let restitution = combine_restitution(
        body_a.restitution,
        body_a.hardness,
        body_b.restitution,
        body_b.hardness,
    );
    for g in groups {
        let (points, len) = reduce_contacts(&g.points, g.normal);
        if len > 0 {
            out.push(Manifold {
                body_a: Some(body_a.id),
                body_b: body_b.id,
                normal: g.normal,
                friction,
                restitution,
                eff_hardness,
                yield_strength,
                points,
                len,
            });
        }
    }
}
