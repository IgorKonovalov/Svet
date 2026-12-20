//! Sleeping-`Prop` proxy occupancy overlays for `CoarseGrid`, `WalkableMap`, `svet-sim`
//! sweeps and `svet-audio` ray occlusion (ADR-0127).

use std::collections::BTreeMap;

use svet_sim::Occupancy;
use svet_world::{AIR, BRICK_EDGE, CellCoord, CoarseCell, FIXED_ONE, Fixed3, MaterialId, Run};

use crate::broadphase::aabb_overlaps;
use crate::manifold::Obb;
use crate::shape::{Q30_SHIFT, div_round, dot64, shr_round};
use crate::solver::RigidBody;
use crate::{BodyId, BodyKind};

/// One oriented solid box belonging to a sleeping `Prop`.
#[derive(Clone, Copy, Debug)]
struct ProxyBox {
    obb: Obb,
    aabb_lo: [i64; 3],
    aabb_hi: [i64; 3],
    material: MaterialId,
}

/// Snapshot of sleeping [`BodyKind::Prop`] boxes ready to overlay on `CoarseGrid`,
/// `svet-sim::Occupancy` sweeps and `svet-audio::occlusion_with` rays.
#[derive(Clone, Debug, Default)]
pub struct PropProxy {
    /// Boxes sorted by `(BodyId, local_box_index)` for deterministic queries.
    boxes: Vec<(BodyId, ProxyBox)>,
}

impl PropProxy {
    /// Builds a proxy snapshot from all currently sleeping [`BodyKind::Prop`] bodies in `bodies`.
    pub fn from_bodies(bodies: &[RigidBody]) -> Self {
        let mut boxes = Vec::new();
        for b in bodies {
            if b.kind != BodyKind::Prop || !b.sleeping || b.dominant_material == AIR {
                continue;
            }
            let rot = b.rotation_matrix();
            for &lb in &b.boxes {
                let obb = Obb::from_local(b.pos, &rot, lb);
                let (aabb_lo, aabb_hi) = obb.world_aabb();
                boxes.push((
                    b.id,
                    ProxyBox {
                        obb,
                        aabb_lo,
                        aabb_hi,
                        material: b.dominant_material,
                    },
                ));
            }
        }
        boxes.sort_unstable_by_key(|&(id, _)| id);
        Self { boxes }
    }

    /// Number of sleeping-prop boxes held by this proxy.
    pub fn len(&self) -> usize {
        self.boxes.len()
    }

    /// Whether no sleeping `Prop` boxes are present.
    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    /// Computes coarse-grid proxy cells (`8^3` brick solid counts and dominant material) for
    /// all sleeping `Prop`s, suitable for [`svet_world::CoarseGrid::set_proxy_cells`].
    pub fn coarse_cells(&self) -> Vec<(CellCoord, CoarseCell)> {
        let mut map: BTreeMap<CellCoord, (u16, MaterialId)> = BTreeMap::new();
        let half_vox = FIXED_ONE / 2;
        let be = BRICK_EDGE;

        for &(_, pb) in &self.boxes {
            let vlo = pb.aabb_lo.map(|v| v.div_euclid(FIXED_ONE) as i32);
            let vhi = pb.aabb_hi.map(|v| (v - 1).div_euclid(FIXED_ONE) as i32);
            for vz in vlo[2]..=vhi[2] {
                for vy in vlo[1]..=vhi[1] {
                    for vx in vlo[0]..=vhi[0] {
                        let center = [
                            i64::from(vx) * FIXED_ONE + half_vox,
                            i64::from(vy) * FIXED_ONE + half_vox,
                            i64::from(vz) * FIXED_ONE + half_vox,
                        ];
                        if !obb_contains_point(&pb.obb, center) {
                            continue;
                        }
                        let cell =
                            CellCoord([vx.div_euclid(be), vy.div_euclid(be), vz.div_euclid(be)]);
                        map.entry(cell)
                            .and_modify(|(cnt, dom)| {
                                *cnt = cnt.saturating_add(1).min(512);
                                if pb.material < *dom {
                                    *dom = pb.material;
                                }
                            })
                            .or_insert((1, pb.material));
                    }
                }
            }
        }

        map.into_iter()
            .map(|(coord, (solid, dominant))| (coord, CoarseCell { solid, dominant }))
            .collect()
    }

    /// Traces fixed-point ray `origin + dir * t / FIXED_ONE` (`0 <= t <= max_t`) against every
    /// sleeping `Prop` OBB and appends intersected solid [`Run`]s to `out`.
    pub fn trace_runs(&self, origin: Fixed3, dir: [i64; 3], max_t: i64, out: &mut Vec<Run>) {
        if max_t <= 0 || self.boxes.is_empty() {
            return;
        }
        let end = [0, 1, 2].map(|k| {
            origin.0[k]
                + div_round(
                    i128::from(dir[k]) * i128::from(max_t),
                    i128::from(FIXED_ONE),
                ) as i64
        });
        let rlo = [0, 1, 2].map(|k| origin.0[k].min(end[k]));
        let rhi = [0, 1, 2].map(|k| origin.0[k].max(end[k]));

        for &(_, pb) in &self.boxes {
            if !aabb_overlaps(rlo, rhi, pb.aabb_lo, pb.aabb_hi, 0) {
                continue;
            }
            if let Some((t0, t1)) = ray_obb_interval(&pb.obb, origin.0, dir, max_t) {
                out.push(Run {
                    material: pb.material,
                    t0,
                    t1,
                });
            }
        }
    }
}

impl Occupancy for PropProxy {
    fn collect_boxes(
        &self,
        lo: [i64; 3],
        hi: [i64; 3],
        out: &mut Vec<([i64; 3], [i64; 3], MaterialId)>,
    ) {
        for &(_, pb) in &self.boxes {
            if aabb_overlaps(lo, hi, pb.aabb_lo, pb.aabb_hi, 0) {
                out.push((pb.aabb_lo, pb.aabb_hi, pb.material));
            }
        }
    }
}

/// Whether world-space `Fixed3` point `p` lies inside `obb`.
#[inline]
fn obb_contains_point(obb: &Obb, p: [i64; 3]) -> bool {
    let rel = [
        p[0] - obb.center[0],
        p[1] - obb.center[1],
        p[2] - obb.center[2],
    ];
    for k in 0..3 {
        let d = shr_round(dot64(rel, obb.axes[k]), Q30_SHIFT) as i64;
        if d.abs() > obb.half[k] {
            return false;
        }
    }
    true
}

/// Exact integer slab intersection of ray `origin + dir * t / 256` (`0 <= t <= max_t`) with `obb`.
fn ray_obb_interval(obb: &Obb, origin: [i64; 3], dir: [i64; 3], max_t: i64) -> Option<(i64, i64)> {
    let rel = [
        origin[0] - obb.center[0],
        origin[1] - obb.center[1],
        origin[2] - obb.center[2],
    ];
    let mut t_min = 0i64;
    let mut t_max = max_t;
    let scale = i128::from(FIXED_ONE);

    for k in 0..3 {
        let o_k = shr_round(dot64(rel, obb.axes[k]), Q30_SHIFT);
        let d_k = shr_round(dot64(dir, obb.axes[k]), Q30_SHIFT);
        let h_k = i128::from(obb.half[k]);
        if d_k == 0 {
            if o_k.abs() > h_k {
                return None;
            }
            continue;
        }
        let n0 = (-h_k - o_k) * scale;
        let n1 = (h_k - o_k) * scale;
        let (t0, t1) = if d_k > 0 {
            (n0.div_euclid(d_k), (n1 + d_k - 1).div_euclid(d_k))
        } else {
            let ad = -d_k;
            ((-n1).div_euclid(ad), (-n0 + ad - 1).div_euclid(ad))
        };
        t_min = t_min.max(t0.clamp(0, i128::from(max_t)) as i64);
        t_max = t_max.min(t1.clamp(0, i128::from(max_t)) as i64);
        if t_max <= t_min {
            return None;
        }
    }
    Some((t_min, t_max))
}
