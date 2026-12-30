//! Fixed-point OBB-vs-OBB / OBB-vs-world SAT narrowphase and 4-point Sutherland-Hodgman
//! contact manifold generation (ADR-0127).

pub(crate) mod world_boxes;

use svet_world::Fixed3;
use svet_world::fixed::isqrt;

use crate::BodyId;
use crate::manifold::world_boxes::{GroupMeta, NarrowphaseScratch};
use crate::shape::{
    LocalBox, Mat3Q30, Q30_ONE, Q30_SHIFT, cross64, div_round, dot64, normalize_vec_q30,
    rotate_q30, shr_round,
};
use crate::solver::shr_round_fast;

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
        let off = if b.center == [0, 0, 0] {
            [0, 0, 0]
        } else {
            rotate_q30(rot, b.center.map(i64::from))
        };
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
            let d = shr_round_fast::<Q30_SHIFT>(dot64(self.axes[k], axis).abs());
            acc += d * i128::from(self.half[k]);
        }
        shr_round_fast::<Q30_SHIFT>(acc) as i64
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
            *cell = shr_round_fast::<Q30_SHIFT>(dot64(axis_a, axis_b).abs());
        }
    }

    let mut best_face_pen = i64::MAX;
    let mut best_face_axis = 0usize;
    let mut best_face_n = [0i64; 3];

    for (i, (&axis, row)) in a.axes.iter().zip(abs_r.iter()).enumerate() {
        let proj = shr_round_fast::<Q30_SHIFT>(dot64(d, axis)) as i64;
        let rb = shr_round_fast::<Q30_SHIFT>(
            row[0] * i128::from(b.half[0])
                + row[1] * i128::from(b.half[1])
                + row[2] * i128::from(b.half[2]),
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
        let proj = shr_round_fast::<Q30_SHIFT>(dot64(d, axis)) as i64;
        let ra = shr_round_fast::<Q30_SHIFT>(
            abs_r[0][j] * i128::from(a.half[0])
                + abs_r[1][j] * i128::from(a.half[1])
                + abs_r[2][j] * i128::from(a.half[2]),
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
    let q30_hi = i128::from(Q30_ONE + 8);
    let q30_hi2 = q30_hi * q30_hi;
    let max_coord = d[0]
        .abs()
        .max(d[1].abs())
        .max(d[2].abs())
        .max(a.half[0])
        .max(a.half[1])
        .max(a.half[2])
        .max(b.half[0])
        .max(b.half[1])
        .max(b.half[2]);
    let can_prune_deep = max_coord < (1 << 26);
    let deep_floor = (i128::from(best_face_pen) + 16) * q30_hi;
    let dot_u = |ax: [i64; 3], v: [i128; 3]| -> i128 {
        i128::from(ax[0]) * v[0] + i128::from(ax[1]) * v[1] + i128::from(ax[2]) * v[2]
    };
    for i in 0..3usize {
        for j in 0..3usize {
            let raw = cross64(a.axes[i], b.axes[j]).map(shr_round_fast::<Q30_SHIFT>);
            let len2 = raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2];
            if len2 < min_cross2 {
                continue;
            }
            let dist_u = dot_u(d, raw).abs();
            let mut ra_u = 0i128;
            let mut rb_u = 0i128;
            for k in 0..3 {
                if k != i {
                    ra_u += shr_round_fast::<Q30_SHIFT>(dot_u(a.axes[k], raw).abs())
                        * i128::from(a.half[k]);
                }
                if k != j {
                    rb_u += shr_round_fast::<Q30_SHIFT>(dot_u(b.axes[k], raw).abs())
                        * i128::from(b.half[k]);
                }
            }
            if dist_u > ra_u + rb_u + i128::from(Q30_ONE) {
                return None;
            }
            if !need_edge_pen && dist_u + i128::from(Q30_ONE) < ra_u + rb_u {
                continue;
            }
            if can_prune_deep && len2 <= q30_hi2 && ra_u + rb_u - dist_u > deep_floor {
                continue;
            }
            let Some(axis) = normalize_vec_q30(raw) else {
                continue;
            };
            let proj = shr_round_fast::<Q30_SHIFT>(dot64(d, axis)) as i64;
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

    reduce_contacts_8(&cands[..n_cands], normal)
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
        shr_round_fast::<Q30_SHIFT>(dot64(rel, plane_n)) as i64 - plane_d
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

/// Reduces up to 8 clipped-face contact points strictly on the stack.
fn reduce_contacts_8(cands: &[ContactPoint], normal: [i64; 3]) -> ([ContactPoint; 4], usize) {
    if cands.is_empty() {
        return ([ContactPoint::default(); 4], 0);
    }
    let mut stack_buf = [ContactPoint::default(); 8];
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
    select_spread_four(&stack_buf[..ulen], normal)
}

/// Reduces an arbitrary slice of candidate contact points to at most 4 well-spread points
/// maximizing contact support area around the deepest penetration, reusing `unique_scratch`
/// when `cands.len() > 8` (`0` steady-state heap allocations).
pub(crate) fn reduce_contacts_with_scratch(
    cands: &[ContactPoint],
    normal: [i64; 3],
    unique_scratch: &mut Vec<ContactPoint>,
) -> ([ContactPoint; 4], usize) {
    if cands.is_empty() {
        return ([ContactPoint::default(); 4], 0);
    }
    if cands.len() <= 8 {
        return reduce_contacts_8(cands, normal);
    }
    unique_scratch.clear();
    for &c in cands {
        if let Some(existing) = unique_scratch
            .iter_mut()
            .find(|u| dist2(u.point.0, c.point.0) <= 4)
        {
            if c.penetration > existing.penetration {
                *existing = c;
            }
        } else {
            unique_scratch.push(c);
        }
    }
    select_spread_four(unique_scratch, normal)
}

fn select_spread_four(unique: &[ContactPoint], normal: [i64; 3]) -> ([ContactPoint; 4], usize) {
    let mut out = [ContactPoint::default(); 4];
    if unique.len() <= 4 {
        for (i, c) in unique.iter().enumerate() {
            out[i] = *c;
        }
        return (out, unique.len());
    }

    // 1. Deepest point (deterministic tie-break by coordinates).
    let Some(i0) = (0..unique.len()).max_by_key(|&i| (unique[i].penetration, unique[i].point.0))
    else {
        return (out, 0);
    };
    // 2. Farthest point from i0.
    let Some(i1) = (0..unique.len()).filter(|&i| i != i0).max_by_key(|&i| {
        (
            dist2(unique[i].point.0, unique[i0].point.0),
            unique[i].point.0,
        )
    }) else {
        return (out, 0);
    };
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
    let Some(i2) = (0..unique.len())
        .filter(|&i| i != i0 && i != i1)
        .max_by_key(|&i| {
            (
                signed_area(unique[i0].point.0, unique[i1].point.0, unique[i].point.0).abs(),
                unique[i].point.0,
            )
        })
    else {
        return (out, 0);
    };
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
    let Some(i3) = (0..unique.len())
        .filter(|&i| i != i0 && i != i1 && i != i2)
        .max_by_key(|&i| {
            (
                quad_score(unique[i].point.0),
                dist2(unique[i].point.0, unique[i0].point.0),
                unique[i].point.0,
            )
        })
    else {
        return (out, 0);
    };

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

/// Generates compound OBB-vs-OBB contact manifolds between two bodies (`body_a.id < body_b.id`),
/// grouping coplanar sub-box hits into at most 4 points per distinct contact normal direction
/// using `scratch` (`0` steady-state heap allocations).
pub(crate) fn generate_body_body_manifolds(
    body_a: &crate::solver::RigidBody,
    rot_a: &Mat3Q30,
    body_b: &crate::solver::RigidBody,
    rot_b: &Mat3Q30,
    scratch: &mut NarrowphaseScratch,
    out: &mut Vec<Manifold>,
) {
    if body_a.boxes.is_empty() || body_b.boxes.is_empty() {
        return;
    }
    let eff_hardness = effective_hardness(body_a.hardness, body_b.hardness);
    let yield_strength = combine_yield(body_a.fracture_strength, body_b.fracture_strength);
    let friction = combine_friction(body_a.friction, body_b.friction);
    let restitution = combine_restitution(
        body_a.restitution,
        body_a.hardness,
        body_b.restitution,
        body_b.hardness,
    );
    let single_a = body_a.boxes.len() == 1 && !scratch.force_compound_path;
    let single_b = body_b.boxes.len() == 1 && !scratch.force_compound_path;

    // Inline stack fast path when both bodies are 1-box shapes (`Debris` chips, cuboids, crates).
    if single_a && single_b {
        let oa = Obb::from_local(body_a.pos, rot_a, body_a.boxes[0]);
        let ob = Obb::from_local(body_b.pos, rot_b, body_b.boxes[0]);
        if let Some(raw) = sat_obb_obb(&oa, &ob, 1) {
            let (points, len) = reduce_contacts_with_scratch(
                &raw.points[..raw.len],
                raw.normal,
                &mut scratch.unique_pts,
            );
            if len > 0 {
                out.push(Manifold {
                    body_a: Some(body_a.id),
                    body_b: body_b.id,
                    normal: raw.normal,
                    friction,
                    restitution,
                    eff_hardness,
                    yield_strength,
                    points,
                    len,
                });
            }
        }
        return;
    }

    let mut stack_a = [(Obb::from_aabb([0; 3], [0; 3]), [0i64; 3], [0i64; 3]); 1];
    let slice_a: &[(Obb, [i64; 3], [i64; 3])] = if single_a {
        let obb = Obb::from_local(body_a.pos, rot_a, body_a.boxes[0]);
        let (lo, hi) = obb.world_aabb();
        stack_a[0] = (obb, lo, hi);
        &stack_a
    } else {
        scratch.obbs_a.clear();
        for &lb in &body_a.boxes {
            let obb = Obb::from_local(body_a.pos, rot_a, lb);
            let (lo, hi) = obb.world_aabb();
            scratch.obbs_a.push((obb, lo, hi));
        }
        &scratch.obbs_a
    };

    let mut stack_b = [(Obb::from_aabb([0; 3], [0; 3]), [0i64; 3], [0i64; 3]); 1];
    let slice_b: &[(Obb, [i64; 3], [i64; 3])] = if single_b {
        let obb = Obb::from_local(body_b.pos, rot_b, body_b.boxes[0]);
        let (lo, hi) = obb.world_aabb();
        stack_b[0] = (obb, lo, hi);
        &stack_b
    } else {
        scratch.obbs_b.clear();
        for &lb in &body_b.boxes {
            let obb = Obb::from_local(body_b.pos, rot_b, lb);
            let (lo, hi) = obb.world_aabb();
            scratch.obbs_b.push((obb, lo, hi));
        }
        &scratch.obbs_b
    };

    scratch.groups.clear();
    scratch.tagged_pts.clear();
    let cos_thresh = i128::from(Q30_ONE) * 252 / 256;

    for (ai, (oa, alo, ahi)) in slice_a.iter().enumerate() {
        for (bi, (ob, blo, bhi)) in slice_b.iter().enumerate() {
            if (0..3).any(|k| ahi[k] < blo[k] || alo[k] > bhi[k]) {
                continue;
            }
            let tag = ((ai as u64) << 12) | (bi as u64 + 1);
            let Some(raw) = sat_obb_obb(oa, ob, tag) else {
                continue;
            };
            let gi = if let Some(pos) = scratch
                .groups
                .iter()
                .position(|g| shr_round(dot64(g.normal, raw.normal), Q30_SHIFT) >= cos_thresh)
            {
                pos
            } else {
                let idx = scratch.groups.len();
                scratch.groups.push(GroupMeta {
                    normal: raw.normal,
                    friction,
                    restitution,
                    eff_hardness,
                    yield_strength,
                });
                idx
            };
            for &pt in &raw.points[..raw.len] {
                scratch.tagged_pts.push((gi as u32, pt));
            }
        }
    }

    for gi in 0..scratch.groups.len() {
        let normal = scratch.groups[gi].normal;
        scratch.group_pts.clear();
        for &(tag_gi, pt) in &scratch.tagged_pts {
            if tag_gi as usize == gi {
                scratch.group_pts.push(pt);
            }
        }
        let (points, len) =
            reduce_contacts_with_scratch(&scratch.group_pts, normal, &mut scratch.unique_pts);
        if len > 0 {
            out.push(Manifold {
                body_a: Some(body_a.id),
                body_b: body_b.id,
                normal,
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
