//! Flat/terraced conifer needle-pad sprays ([`NeedlePads`]) and optional wood rasterisation
//! detail ([`WoodDetail`]: branch-collar junction geometry and exposed outer trunk bark scars /
//! birch eyes).

use std::collections::VecDeque;

use crate::fixed::{FIXED_ONE, isqrt};
use crate::hash::{ValueNoise, hash3, mix64};
use crate::material::{AIR, MaterialId};

use super::{Skeleton, SparseBricks, dot};

const PAD_NOISE_SALT: u64 = 0x9AD5_0000_0000_0001;
const PAD_MAT_SALT: u64 = 0x9AD5_0000_0000_0002;
const SCAR_SALT: u64 = 0x5CA2_0000_0000_0001;

/// Flat/terraced conifer needle-pad sprays stamped at every skeleton tip ([`super::Tips::Pads`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeedlePads {
    /// Seed mixed with each tip's node index for tufted silhouette jitter and shade picks.
    pub seed: u64,
    /// Horizontal spray reach, in voxels.
    pub radius_xy: u32,
    /// Flat shelf height, in voxels (`1..=3` typical; `0` counts as `1`).
    pub thickness_z: u32,
    /// Edge feather drop at the outer rim, in voxels (positive drops down).
    pub droop_outer: i8,
    /// Deterministic tufted needle silhouette jitter (`0..=255`).
    pub roughness: u8,
    /// Three-shade leaf rows picked per bough/pad hash.
    pub palette: [MaterialId; 3],
}

/// Optional bark detail for [`super::rasterize_with`]: branch-collar junction flares and
/// deterministic bark-scar / birch-eye accents on exposed outer trunk faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WoodDetail {
    /// Branch-junction radius boost in `1/256`ths (`0` = off, e.g. `96` = `+37.5%`).
    pub collar_flare_q8: u16,
    /// Distance along the child limb over which the collar tapers out, in voxels.
    pub collar_span: u8,
    /// Optional bark-scar / birch-eye accent material written on exposed outer trunk faces.
    pub scar_material: Option<MaterialId>,
    /// Exposed outer trunk face scar frequency in `1/256`ths (`0` = off).
    pub scar_density_q8: u8,
    /// Seed for deterministic outer trunk scars.
    pub seed: u64,
}

/// One flat/terraced needle pad built for a single skeleton tip.
pub(super) struct PadStamp {
    pub(super) lo: [i32; 3],
    pub(super) size: [u32; 3],
    pub(super) material: MaterialId,
    pub(super) voxels: Vec<[i32; 3]>,
}

/// Reusable scratch buffers for [`build_needle_pad`] so building hundreds of conifer needle
/// pads performs zero per-pad heap allocations.
#[derive(Default)]
pub(super) struct PadScratch {
    raw2d: Vec<bool>,
    frac2d: Vec<i32>,
    reach2d: Vec<bool>,
    q2: VecDeque<[i32; 2]>,
    cols: Vec<(i32, i32, i32)>,
    col_spans: Vec<(i32, i32, i32, i32)>,
    grid3: Vec<bool>,
    reach3: Vec<bool>,
    q3: VecDeque<[i32; 3]>,
}

/// Builds a 6-connected flat/terraced needle pad centred on `tip` and oriented along the
/// incoming branch direction `d` (fixed point). Vertical apical leader tips receive a compact
/// symmetrical spire tuft so conifer crowns taper cleanly to a point.
pub(super) fn build_needle_pad(
    tip: [i32; 3],
    d: [i64; 3],
    tip_index: u32,
    pads: NeedlePads,
    sc: &mut PadScratch,
) -> PadStamp {
    let len_xy = isqrt((i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2)) as u128) as i64;
    let apical = len_xy == 0 || d[2].abs() > 2 * len_xy;
    let base_r = pads.radius_xy.max(1);
    let r_xy = if apical {
        (base_r / 2).clamp(1, base_r) as i64
    } else {
        i64::from(base_r)
    };
    let (ux, uy) = if apical {
        (FIXED_ONE, 0)
    } else {
        (d[0] * FIXED_ONE / len_xy, d[1] * FIXED_ONE / len_xy)
    };
    let shift = if apical { 0i32 } else { (r_xy / 4) as i32 };
    let cx = (ux * i64::from(shift) / FIXED_ONE) as i32;
    let cy = (uy * i64::from(shift) / FIXED_ONE) as i32;

    let r_along = r_xy;
    let r_across = if apical {
        r_xy
    } else {
        (r_xy * 85 / 100).max(1)
    };
    let rough = i128::from(pads.roughness);
    let max_r = r_xy + (r_xy * i64::from(pads.roughness) / 256) + 2;
    let half_xy = (max_r + i64::from(shift)) as i32;
    let dim_xy = (2 * half_xy + 1) as usize;
    let area2d = dim_xy * dim_xy;

    let cell_log2 = (r_xy as u32).ilog2().saturating_sub(1).clamp(1, 3);
    let noise = ValueNoise::new(
        mix64(pads.seed ^ PAD_NOISE_SALT ^ u64::from(tip_index)),
        cell_log2,
    );
    let ra2 = i128::from(r_along * FIXED_ONE).pow(2);
    let rb2 = i128::from(r_across * FIXED_ONE).pow(2);
    let prod = ra2 * rb2;
    let max_lhs = (256 + rough) * prod;
    let min_lhs = (256 - rough) * prod;

    // 2D organic tufted horizontal footprint, then 4-connected BFS from `(0, 0)`.
    sc.raw2d.clear();
    sc.raw2d.resize(area2d, false);
    sc.frac2d.clear();
    sc.frac2d.resize(area2d, 0);
    let idx2 = |x: i32, y: i32| (x + half_xy) as usize + dim_xy * (y + half_xy) as usize;
    for dy in -half_xy..=half_xy {
        for dx in -half_xy..=half_xy {
            let rx = i64::from(dx - cx);
            let ry = i64::from(dy - cy);
            let along = i128::from(rx * ux + ry * uy);
            let across = i128::from(-rx * uy + ry * ux);
            let lhs = 256 * (along * along * rb2 + across * across * ra2);
            let origin = dx == 0 && dy == 0;
            if !origin && lhs > max_lhs {
                continue;
            }
            let inside = if origin || lhs <= min_lhs {
                true
            } else {
                let n = (i128::from(noise.sample([dx, dy, 0])) * rough) >> 15;
                lhs <= (256 + n) * prod
            };
            if inside {
                let i = idx2(dx, dy);
                sc.raw2d[i] = true;
                let ratio2 = (lhs * 256 / prod.max(1)) as u128;
                sc.frac2d[i] = (isqrt(ratio2) as i32).clamp(0, 256);
            }
        }
    }

    sc.reach2d.clear();
    sc.reach2d.resize(area2d, false);
    sc.q2.clear();
    sc.q2.push_back([0i32, 0i32]);
    sc.reach2d[idx2(0, 0)] = true;
    sc.cols.clear();
    while let Some([x, y]) = sc.q2.pop_front() {
        sc.cols.push((x, y, sc.frac2d[idx2(x, y)]));
        for [nx, ny] in [[x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]] {
            if nx.abs() <= half_xy && ny.abs() <= half_xy {
                let ni = idx2(nx, ny);
                if sc.raw2d[ni] && !sc.reach2d[ni] {
                    sc.reach2d[ni] = true;
                    sc.q2.push_back([nx, ny]);
                }
            }
        }
    }

    extrude_pad_3d(tip, apical, tip_index, pads, sc)
}

/// Extrudes the 4-connected 2D footprint in `sc.cols` into a flat/terraced 6-connected 3D
/// needle pad rooted at `tip`.
fn extrude_pad_3d(
    tip: [i32; 3],
    apical: bool,
    tip_index: u32,
    pads: NeedlePads,
    sc: &mut PadScratch,
) -> PadStamp {
    let thick = pads.thickness_z.max(1) as i32;
    let mut b_lo = [0i32; 3];
    let mut b_hi = [0i32; 3];
    sc.col_spans.clear();
    for &(x, y, frac) in &sc.cols {
        let drop = if apical {
            0
        } else {
            (i32::from(pads.droop_outer) * frac) / 256
        };
        let col_thick = if frac > 196 && thick > 1 {
            thick - 1
        } else {
            thick
        };
        let mut z_hi = (thick - 1) - drop;
        let mut z_lo = z_hi - (col_thick - 1);
        if x == 0 && y == 0 {
            z_lo = z_lo.min(0);
            z_hi = z_hi.max(0);
        }
        b_lo = [b_lo[0].min(x), b_lo[1].min(y), b_lo[2].min(z_lo)];
        b_hi = [b_hi[0].max(x), b_hi[1].max(y), b_hi[2].max(z_hi)];
        sc.col_spans.push((x, y, z_lo, z_hi));
    }

    let sz = [0, 1, 2].map(|k| (b_hi[k] - b_lo[k] + 1) as usize);
    let vol3 = sz[0] * sz[1] * sz[2];
    let idx3 = |x: i32, y: i32, z: i32| {
        (x - b_lo[0]) as usize + sz[0] * ((y - b_lo[1]) as usize + sz[1] * (z - b_lo[2]) as usize)
    };
    sc.grid3.clear();
    sc.grid3.resize(vol3, false);
    for &(x, y, z_lo, z_hi) in &sc.col_spans {
        for z in z_lo..=z_hi {
            sc.grid3[idx3(x, y, z)] = true;
        }
    }
    sc.reach3.clear();
    sc.reach3.resize(vol3, false);
    sc.q3.clear();
    sc.q3.push_back([0i32, 0, 0]);
    sc.reach3[idx3(0, 0, 0)] = true;
    let mut voxels = Vec::with_capacity(sc.cols.len() * thick as usize);
    let mut w_lo = [i32::MAX; 3];
    let mut w_hi = [i32::MIN; 3];
    while let Some([x, y, z]) = sc.q3.pop_front() {
        let w = [tip[0] + x, tip[1] + y, tip[2] + z];
        for k in 0..3 {
            w_lo[k] = w_lo[k].min(w[k]);
            w_hi[k] = w_hi[k].max(w[k]);
        }
        voxels.push(w);
        for [nx, ny, nz] in [
            [x + 1, y, z],
            [x - 1, y, z],
            [x, y + 1, z],
            [x, y - 1, z],
            [x, y, z + 1],
            [x, y, z - 1],
        ] {
            if (b_lo[0]..=b_hi[0]).contains(&nx)
                && (b_lo[1]..=b_hi[1]).contains(&ny)
                && (b_lo[2]..=b_hi[2]).contains(&nz)
            {
                let ni = idx3(nx, ny, nz);
                if sc.grid3[ni] && !sc.reach3[ni] {
                    sc.reach3[ni] = true;
                    sc.q3.push_back([nx, ny, nz]);
                }
            }
        }
    }

    let mat = pads.palette
        [(hash3(mix64(pads.seed ^ PAD_MAT_SALT), [tip_index as i32, 0, 0]) % 3) as usize];
    PadStamp {
        lo: w_lo,
        size: [0, 1, 2].map(|k| (w_hi[k] - w_lo[k] + 1) as u32),
        material: mat,
        voxels,
    }
}

/// Whether the branching angle between incoming parent edge `dp` and outgoing child edge `dc`
/// strictly exceeds `30 deg` (`cos^2(30 deg) = 3 / 4`, exact in `i128`).
pub(super) fn angle_gt_30_deg(dp: [i64; 3], dc: [i64; 3]) -> bool {
    let dp2 = dot(dp, dp);
    let dc2 = dot(dc, dc);
    if dp2 == 0 || dc2 == 0 {
        return false;
    }
    let dp_dc = dot(dp, dc);
    dp_dc <= 0 || 4 * dp_dc * dp_dc < 3 * dp2 * dc2
}

/// Per-node trunk classification for exposed outer trunk scars: root and any stout, mostly
/// vertical continuation from a trunk node (`radius >= root_radius / 2`, `|dz| * 2 >= |dxy|`).
pub(super) fn trunk_nodes(skel: &Skeleton) -> Vec<bool> {
    let mut is_trunk = vec![false; skel.nodes.len()];
    if skel.nodes.is_empty() {
        return is_trunk;
    }
    is_trunk[0] = true;
    let root_r = skel.nodes[0].radius.max(FIXED_ONE);
    for i in 1..skel.nodes.len() {
        let Some(p) = skel.nodes[i].parent else {
            continue;
        };
        if !is_trunk[p as usize] {
            continue;
        }
        let d = [0, 1, 2].map(|k| skel.nodes[i].pos.0[k] - skel.nodes[p as usize].pos.0[k]);
        let dxy = isqrt((i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2)) as u128) as i64;
        if d[2] > 0 && d[2] * 2 >= dxy && skel.nodes[i].radius.max(FIXED_ONE) * 2 >= root_r {
            is_trunk[i] = true;
        }
    }
    is_trunk
}

/// Writes deterministic bark scars / birch eyes strictly onto exposed outer horizontal trunk
/// faces in `cells`, skipping `AIR`, `wood`, and bottom overhang voxels whose column floor is
/// unwritten (so `drape::fill_columns` never extrudes a scar stripe down slopes).
pub(super) fn apply_trunk_scars(
    cells: &mut SparseBricks,
    wood: MaterialId,
    trunk_voxels: &mut Vec<[i32; 3]>,
    detail: WoodDetail,
) {
    let Some(scar_mat) = detail.scar_material else {
        return;
    };
    if scar_mat == AIR || scar_mat == wood || detail.scar_density_q8 == 0 || trunk_voxels.is_empty()
    {
        return;
    }
    trunk_voxels.sort_unstable();
    trunk_voxels.dedup();
    let is_exposed = |cells: &SparseBricks, v: [i32; 3]| -> bool {
        cells.get(v) == Some(wood)
            && cells.get([v[0], v[1], v[2] - 1]).is_some()
            && [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]]
                .iter()
                .any(|d| cells.get([v[0] + d[0], v[1] + d[1], v[2] + d[2]]).is_none())
    };
    let s = mix64(detail.seed ^ SCAR_SALT);
    let mut writes: Vec<[i32; 3]> = Vec::new();
    for &v in trunk_voxels.iter() {
        if !is_exposed(cells, v) {
            continue;
        }
        let h = hash3(s, v);
        if (h & 0xFF) < u64::from(detail.scar_density_q8) {
            writes.push(v);
            // Horizontal birch-eye lenticel: extend one voxel along the exposed tangent on half
            // of scars, only when that tangent voxel is also an exposed outer trunk face.
            if ((h >> 8) & 1) == 1 {
                let x_open = cells.get([v[0] + 1, v[1], v[2]]).is_none()
                    || cells.get([v[0] - 1, v[1], v[2]]).is_none();
                let cand = if x_open {
                    [v[0], v[1] + 1, v[2]]
                } else {
                    [v[0] + 1, v[1], v[2]]
                };
                if trunk_voxels.binary_search(&cand).is_ok() && is_exposed(cells, cand) {
                    writes.push(cand);
                }
            }
        }
    }
    for v in writes {
        cells.set(v, scar_mat);
    }
}
