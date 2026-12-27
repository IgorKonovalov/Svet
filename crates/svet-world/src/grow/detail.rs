//! Conifer foliage sprays ([`NeedlePads`], [`PineTufts`]) and optional wood rasterisation
//! detail ([`WoodDetail`]: branch-collar junction geometry and exposed outer trunk bark scars /
//! birch eyes).

use std::collections::VecDeque;

use crate::fixed::{FIXED_ONE, isqrt};
use crate::hash::{hash3, mix64};
use crate::material::{AIR, MaterialId};

use super::{Skeleton, SparseBricks, dot, voxel_of};

const PAD_NOISE_SALT: u64 = 0x9AD5_0000_0000_0001;
const PAD_SHADE_SALT: u64 = 0x9AD5_0000_0000_0003;
const TUFT_NOISE_SALT: u64 = 0x70F7_0000_0000_0001;
const TUFT_SHADE_SALT: u64 = 0x70F7_0000_0000_0002;
const SCAR_SALT: u64 = 0x5CA2_0000_0000_0001;

/// Tapered feathery conifer needle sprays stamped along boughs and tips ([`super::Tips::Pads`]).
///
/// Upward vertical apical leader tips receive a slender 1-voxel pointed needle spire rather
/// than a wide horizontal disc. `palette` follows `[mid, sunlit_tip, shaded_underside]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeedlePads {
    /// Seed mixed with each node index for feathery silhouette jitter and shade picks.
    pub seed: u64,
    /// Horizontal spray reach, in voxels.
    pub radius_xy: u32,
    /// Flat shelf height, in voxels (`1..=3` typical; `0` counts as `1`).
    pub thickness_z: u32,
    /// Edge feather drop at the outer rim on horizontal/drooping boughs, in voxels.
    pub droop_outer: i8,
    /// Deterministic feathery needle silhouette jitter (`0..=255`).
    pub roughness: u8,
    /// Three-shade leaf rows (`[mid, bright_sun_tip, dark_shade_underside]`).
    pub palette: [MaterialId; 3],
}

/// Billowing, layered upturned pine-needle tuft clouds stamped at live scaffold tips above
/// `min_z` ([`super::Tips::Tufts`]): flattish shaded underside with dark shade needles and a
/// ruffled, bristling upturned top dome in mid/sunlit shades.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PineTufts {
    /// Seed mixed with each tip's node index for ruffled silhouette jitter and shade picks.
    pub seed: u64,
    /// Horizontal tuft cloud radius, in voxels.
    pub radius_xy: u32,
    /// Vertical cloud thickness, in voxels (`2..=6` typical; `0` counts as `1`).
    pub thickness_z: u32,
    /// Deterministic silhouette & bristling top-tuft roughness (`0..=255`).
    pub roughness: u8,
    /// Minimum local z above skeleton root that carries foliage; tips strictly below this stay
    /// bare dead bark stubs (`i32::MIN` = foliage on all tips).
    pub min_z: i32,
    /// Three-shade leaf rows (`[mid, bright_sun_tip, dark_shade_underside]`).
    pub palette: [MaterialId; 3],
}

/// Optional bark and concentric interior wood detail for [`super::rasterize_with`]:
/// branch-collar junction flares, exposed outer trunk bark scars / birch eyes, and concentric
/// sapwood / heartwood rings (Plan 0194 Phase 1).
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
    /// Optional pale sapwood annulus inside the `1..=2`-voxel outer bark skin.
    pub sapwood: Option<MaterialId>,
    /// Optional darker heartwood core inside `rad * heart_q8 / 256`.
    pub heartwood: Option<MaterialId>,
    /// Heartwood radius ratio in `1/256`ths of local segment radius (e.g. `128` or `136`).
    pub heart_q8: u8,
    /// Leave terminal root and tip capsule cut faces un-barked (for fallen logs).
    pub open_ends: bool,
    /// Leave terminal tip cut faces un-barked while keeping the trunk root barked (for
    /// standing `DeadSnag` / `StormBroken` trees with slope footings).
    pub open_tip_ends: bool,
    /// Seed for deterministic outer trunk scars.
    pub seed: u64,
}

impl WoodDetail {
    /// Whether concentric sapwood/heartwood layering is active.
    #[inline]
    pub(super) const fn has_rings(self) -> bool {
        self.sapwood.is_some() || (self.heartwood.is_some() && self.heart_q8 > 0)
    }
}

/// Classifies a wood voxel inside a segment of local radius `rad` (`r(t) * den`, with
/// `vox = FIXED_ONE * den`) into `(material, layer_rank)` (`1` = bark, `2` = sapwood,
/// `3` = heartwood). Scales bark thickness to `2` voxels when `rad >= 4 * vox` so outer
/// `2^3` cells stay bark-dominant across `MipRule::Porous` levels `1..=3`.
#[inline]
pub(super) fn classify_wood(
    wood: MaterialId,
    detail: WoodDetail,
    d2: i128,
    rad: i128,
    vox: i128,
    cap_bark: bool,
) -> (MaterialId, u8) {
    if cap_bark || !detail.has_rings() {
        return (wood, 1);
    }
    let bark_w = if rad >= 4 * vox { 2 * vox } else { vox };
    let inner_r = rad - bark_w;
    if inner_r <= 0 || d2 >= inner_r * inner_r {
        return (wood, 1);
    }
    if let Some(heart) = detail.heartwood
        && detail.heart_q8 > 0
    {
        let mut heart_r = rad * i128::from(detail.heart_q8) / 256;
        if detail.sapwood.is_some() {
            // Keep a concentric sapwood ring inside the bark skin even on medium (`r = 3..=4`) limbs.
            heart_r = heart_r.min(inner_r - 3 * vox / 4);
        } else {
            heart_r = heart_r.min(inner_r);
        }
        if heart_r > 0 && d2 < heart_r * heart_r {
            return (heart, 3);
        }
    }
    match detail.sapwood {
        Some(sap) => (sap, 2),
        None => (wood, 1),
    }
}

/// One foliage pad, spire or tuft built for a single skeleton node.
pub(super) struct PadStamp {
    pub(super) lo: [i32; 3],
    pub(super) size: [u32; 3],
    pub(super) voxels: Vec<([i32; 3], MaterialId)>,
}

/// Reusable scratch buffers for [`build_needle_pad`] and [`build_pine_tuft`] so building
/// hundreds of conifer sprays performs zero per-stamp scratch allocations.
#[derive(Default)]
pub(super) struct PadScratch {
    col_spans: Vec<(i32, i32, i32, i32, i32)>,
    col_grid: Vec<(i32, i32, i32, bool)>,
    reach2: Vec<bool>,
    q2: VecDeque<[i32; 2]>,
}

/// Fast deterministic 2D integer bilinear value noise in `[-256, 256]` on cell size `2`.
fn noise2d_q8(seed: u64, x: i32, y: i32) -> i64 {
    let cx = x.div_euclid(2);
    let cy = y.div_euclid(2);
    let fx = i64::from(x.rem_euclid(2));
    let fy = i64::from(y.rem_euclid(2));
    let sample = |gx: i32, gy: i32| -> i64 {
        let h = hash3(seed, [gx, gy, 0]);
        ((h & 0x1FF) as i64) - 256
    };
    let v00 = sample(cx, cy);
    let v10 = sample(cx + 1, cy);
    let v01 = sample(cx, cy + 1);
    let v11 = sample(cx + 1, cy + 1);
    let a = v00 + (v10 - v00) * fx / 2;
    let b = v01 + (v11 - v01) * fx / 2;
    a + (b - a) * fy / 2
}

/// Compile-time exact table of `isqrt(((256 - d2) * 256) as u128) as i64` for `d2 in 0..=256`.
const PROFILE_SQRT_Q8: [i64; 257] = {
    let mut t = [0i64; 257];
    let mut d = 0usize;
    while d <= 256 {
        let v = (256 - d) * 256;
        let mut r = 0usize;
        while (r + 1) * (r + 1) <= v {
            r += 1;
        }
        t[d] = r as i64;
        d += 1;
    }
    t
};

/// Picks a volumetric 3-shade pine-needle color (`[mid, bright_sun_tip, dark_shade_underside]`)
/// across a plump 3D tuft column `z_lo..=z_hi` so thick billowing clouds read with sunlit
/// upper domes, rich mid-green volume and deep shaded undersides from side and ground views.
#[inline]
fn pick_tuft_shade(
    shade_seed: u64,
    w: [i32; 3],
    z: i32,
    z_lo: i32,
    z_hi: i32,
    outer_q8: i32,
    palette: [MaterialId; 3],
) -> MaterialId {
    let span = (z_hi - z_lo).max(1);
    let rel_q8 = (z - z_lo) * 256 / span;
    if (z == z_hi && outer_q8 >= 144) || (span >= 3 && rel_q8 >= 184 && outer_q8 >= 152) {
        return palette[1];
    }
    let top_possible = z == z_hi || (span >= 3 && rel_q8 >= 184);
    if !top_possible {
        if (z == z_lo && z_hi > z_lo && outer_q8 <= 228)
            || (span >= 3 && rel_q8 <= 76 && outer_q8 <= 200)
        {
            return palette[2];
        }
        if !(z == z_lo && z_hi > z_lo)
            && !(span >= 3 && rel_q8 <= 76)
            && rel_q8 > 108
            && rel_q8 < 148
        {
            return palette[0];
        }
    }
    let j = (hash3(shade_seed, w) & 15) as i32;
    let top_sun = (z == z_hi && (outer_q8 >= 144 || j < 8))
        || (span >= 3 && rel_q8 >= 184 && (outer_q8 >= 152 || j < 6));
    let low_shade = (z == z_lo && z_hi > z_lo && (outer_q8 <= 228 || j < 11))
        || (span >= 3 && rel_q8 <= 76 && (outer_q8 <= 200 || j < 8));
    if top_sun {
        palette[1]
    } else if low_shade {
        palette[2]
    } else if rel_q8 >= 148 && j < 3 {
        palette[1]
    } else if rel_q8 <= 108 && j >= 13 {
        palette[2]
    } else {
        palette[0]
    }
}
/// Picks a volumetric needle shade from `[mid, bright_sun_tip, dark_shade_underside]` for
/// local voxel `(x, y, z)` within column span `z_lo..=z_hi`.
#[inline]
fn pick_needle_shade(
    shade_seed: u64,
    w: [i32; 3],
    z: i32,
    z_lo: i32,
    z_hi: i32,
    outer_q8: i32,
    palette: [MaterialId; 3],
) -> MaterialId {
    if z == z_hi && outer_q8 >= 112 {
        return palette[1];
    }
    if z != z_hi && z == z_lo && z_hi > z_lo && outer_q8 <= 216 {
        return palette[2];
    }
    let j = (hash3(shade_seed, w) & 7) as i32;
    if z == z_hi && (outer_q8 >= 112 || j < 4) {
        palette[1]
    } else if z == z_lo && z_hi > z_lo && (outer_q8 <= 216 || j < 5) {
        palette[2]
    } else if j == 0 {
        palette[1]
    } else if j == 7 {
        palette[2]
    } else {
        palette[0]
    }
}

/// Builds a slender, 6-connected pointed 1-voxel apical needle spire rooted at `tip`, replacing
/// any flat top disc on a conifer leader.
fn build_apical_spire(tip: [i32; 3], tip_index: u32, pads: NeedlePads) -> PadStamp {
    let s = mix64(pads.seed ^ PAD_NOISE_SALT ^ u64::from(tip_index));
    let spire_h = (pads.thickness_z.max(1) as i32 + 1).clamp(3, 5);
    let mut voxels: Vec<([i32; 3], MaterialId)> = Vec::with_capacity(40);
    let mut push = |dx: i32, dy: i32, dz: i32, mat: MaterialId| {
        voxels.push(([tip[0] + dx, tip[1] + dy, tip[2] + dz], mat));
    };
    // Tapered feathery needle collar wrapping the top 3 voxels of the leader (`z = -3..=0`),
    // narrowing through a bristled cross (`z = 1`) into a 1x1 sunlit pointed needle tip.
    for dz in -3..=0 {
        let base_mat = if dz <= -2 {
            pads.palette[2]
        } else {
            pads.palette[0]
        };
        push(0, 0, dz, base_mat);
        for (k, [dx, dy]) in [[1, 0], [-1, 0], [0, 1], [0, -1]].into_iter().enumerate() {
            let m = if dz == 0 && ((s >> k) & 1) == 1 {
                pads.palette[1]
            } else {
                base_mat
            };
            push(dx, dy, dz, m);
        }
        if dz <= -2 {
            for (k, [dx, dy]) in [[1, 1], [-1, 1], [1, -1], [-1, -1]].into_iter().enumerate() {
                if ((s >> (16 + k + (dz + 3) as usize * 4)) & 1) == 1 {
                    push(dx, dy, dz, pads.palette[0]);
                }
            }
        }
    }
    push(0, 0, 1, pads.palette[1]);
    for (k, [dx, dy]) in [[1, 0], [-1, 0], [0, 1], [0, -1]].into_iter().enumerate() {
        if ((s >> (8 + k)) & 1) == 1 {
            push(dx, dy, 1, pads.palette[0]);
        }
    }
    for dz in 2..=spire_h {
        push(0, 0, dz, pads.palette[1]);
    }
    let mut w_lo = [i32::MAX; 3];
    let mut w_hi = [i32::MIN; 3];
    for &(w, _) in &voxels {
        for k in 0..3 {
            w_lo[k] = w_lo[k].min(w[k]);
            w_hi[k] = w_hi[k].max(w[k]);
        }
    }
    if voxels.is_empty() {
        return PadStamp {
            lo: tip,
            size: [0, 0, 0],
            voxels,
        };
    }

    PadStamp {
        lo: w_lo,
        size: [0, 1, 2].map(|k| (w_hi[k] - w_lo[k] + 1) as u32),
        voxels,
    }
}

/// Runs an exact 2D vertical-interval-overlap BFS from `[0, 0]` over `sc.col_spans` (`(x, y,
/// z_lo, z_hi, outer_q8)`), emitting the exact 6-connected 3D voxel component with volumetric
/// 3-shade `(world_voxel, material)` entries. Since every column is a contiguous Z run, two
/// 4-adjacent columns are 6-connected in 3D iff their `[z_lo, z_hi]` intervals overlap.
fn extrude_columns_3d(
    tip: [i32; 3],
    shade_seed: u64,
    palette: [MaterialId; 3],
    volumetric_tuft: bool,
    sc: &mut PadScratch,
) -> PadStamp {
    if sc.col_spans.is_empty() {
        return PadStamp {
            lo: tip,
            size: [0, 0, 0],
            voxels: Vec::new(),
        };
    }
    let mut b_lo = [0i32; 2];
    let mut b_hi = [0i32; 2];
    for &(x, y, _, _, _) in &sc.col_spans {
        b_lo = [b_lo[0].min(x), b_lo[1].min(y)];
        b_hi = [b_hi[0].max(x), b_hi[1].max(y)];
    }

    let sx = (b_hi[0] - b_lo[0] + 1) as usize;
    let sy = (b_hi[1] - b_lo[1] + 1) as usize;
    let area = sx * sy;
    let idx2 = |x: i32, y: i32| (x - b_lo[0]) as usize + sx * (y - b_lo[1]) as usize;

    sc.col_grid.clear();
    sc.col_grid.resize(area, (0, -1, 0, false));
    for &(x, y, z_lo, z_hi, outer_q8) in &sc.col_spans {
        sc.col_grid[idx2(x, y)] = (z_lo, z_hi, outer_q8, true);
    }

    sc.reach2.clear();
    sc.reach2.resize(area, false);
    sc.q2.clear();
    let origin_i = idx2(0, 0);
    if sc.col_grid[origin_i].3 {
        sc.reach2[origin_i] = true;
        sc.q2.push_back([0, 0]);
    }

    let uniform_mat = (palette[0] == palette[1] && palette[0] == palette[2]).then_some(palette[0]);
    let mut voxels = Vec::with_capacity(sc.col_spans.len() * 4);
    let mut w_lo = [i32::MAX; 3];
    let mut w_hi = [i32::MIN; 3];

    while let Some([x, y]) = sc.q2.pop_front() {
        let (z_lo, z_hi, outer_q8, _) = sc.col_grid[idx2(x, y)];
        let wx = tip[0] + x;
        let wy = tip[1] + y;
        w_lo[0] = w_lo[0].min(wx);
        w_hi[0] = w_hi[0].max(wx);
        w_lo[1] = w_lo[1].min(wy);
        w_hi[1] = w_hi[1].max(wy);
        w_lo[2] = w_lo[2].min(tip[2] + z_lo);
        w_hi[2] = w_hi[2].max(tip[2] + z_hi);
        for z in z_lo..=z_hi {
            let w = [wx, wy, tip[2] + z];
            let mat = match uniform_mat {
                Some(m) => m,
                None if volumetric_tuft => {
                    pick_tuft_shade(shade_seed, w, z, z_lo, z_hi, outer_q8, palette)
                }
                None => pick_needle_shade(shade_seed, w, z, z_lo, z_hi, outer_q8, palette),
            };
            voxels.push((w, mat));
        }
        for [nx, ny] in [[x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]] {
            if (b_lo[0]..=b_hi[0]).contains(&nx) && (b_lo[1]..=b_hi[1]).contains(&ny) {
                let ni = idx2(nx, ny);
                if !sc.reach2[ni] {
                    let (nz_lo, nz_hi, _, present) = sc.col_grid[ni];
                    if present && z_lo <= nz_hi && nz_lo <= z_hi {
                        sc.reach2[ni] = true;
                        sc.q2.push_back([nx, ny]);
                    }
                }
            }
        }
    }

    if voxels.is_empty() {
        return PadStamp {
            lo: tip,
            size: [0, 0, 0],
            voxels,
        };
    }

    PadStamp {
        lo: w_lo,
        size: [0, 1, 2].map(|k| (w_hi[k] - w_lo[k] + 1) as u32),
        voxels,
    }
}

/// Builds a 6-connected feathery tapered conifer needle spray centred on `tip` and oriented
/// along incoming branch direction `d` (fixed point). Upward vertical apical leader tips
/// receive a slender 1-voxel pointed needle spire.
pub(super) fn build_needle_pad(
    tip: [i32; 3],
    d: [i64; 3],
    tip_index: u32,
    pads: NeedlePads,
    sc: &mut PadScratch,
) -> PadStamp {
    let len_xy = isqrt((i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2)) as u128) as i64;
    if len_xy == 0 || (d[2] > 0 && d[2] > 2 * len_xy) {
        return build_apical_spire(tip, tip_index, pads);
    }

    let r_xy = i64::from(pads.radius_xy.max(1));
    let ux = d[0] * FIXED_ONE / len_xy;
    let uy = d[1] * FIXED_ONE / len_xy;
    let ascending = d[2] * 3 > len_xy;
    let shift = (r_xy / 4) as i32;
    let cx = (ux * i64::from(shift) / FIXED_ONE) as i32;
    let cy = (uy * i64::from(shift) / FIXED_ONE) as i32;

    let r_along_fp = r_xy * FIXED_ONE;
    let r_across_base = if r_xy <= 1 {
        1
    } else {
        (r_xy * 82 / 100).max(2)
    };
    let r_across_fp = r_across_base * FIXED_ONE;
    let rough = i64::from(pads.roughness);
    let half_xy = (r_xy + (r_xy * rough / 256) + i64::from(shift) + 2) as i32;
    let noise_seed = mix64(pads.seed ^ PAD_NOISE_SALT ^ u64::from(tip_index));
    let shade_seed = mix64(pads.seed ^ PAD_SHADE_SALT ^ u64::from(tip_index));
    let thick = pads.thickness_z.max(1) as i32;

    sc.col_spans.clear();
    for dy in -half_xy..=half_xy {
        for dx in -half_xy..=half_xy {
            let rx = i64::from(dx - cx);
            let ry = i64::from(dy - cy);
            let along = rx * ux + ry * uy; // fixed-point along branch
            let across = -rx * uy + ry * ux; // fixed-point across branch
            let origin = dx == 0 && dy == 0;

            // Taper width smoothly toward the outer leading tip (`along > 0`) so sprays read
            // as pointed feathery conifer fronds rather than circular discs.
            let local_across = if along > 0 {
                let taper = (r_along_fp - along * 62 / 100).max(r_along_fp / 4);
                (r_across_fp * taper / r_along_fp).max(FIXED_ONE * 3 / 4)
            } else {
                r_across_fp
            };
            // Normalized squared distance in Q8 (`256` = nominal ellipse rim), exact in `i64`.
            let na = (along * 16 / r_along_fp.max(1)).clamp(-4096, 4096);
            let nb = (across * 16 / local_across.max(1)).clamp(-4096, 4096);
            let dist2_q8 = na * na + nb * nb;
            if !origin && dist2_q8 > 256 + rough + 32 {
                continue;
            }
            let inside = if origin || dist2_q8 <= (256 - rough).max(0) {
                true
            } else {
                let n = noise2d_q8(noise_seed, dx, dy) * rough / 256;
                dist2_q8 <= 256 + n
            };
            if !inside {
                continue;
            }
            let frac = dist2_q8.clamp(0, 256) as i32;
            let outer_q8 = if along > 0 {
                (frac + ((along * 96 / r_along_fp.max(1)) as i32)).clamp(0, 256)
            } else {
                frac
            };
            let drop = if ascending {
                // Upward apical shoots tilt subtly skyward at their outer leading tip.
                if along > r_along_fp / 2 && thick >= 2 {
                    -1
                } else {
                    0
                }
            } else {
                (i32::from(pads.droop_outer) * frac) / 256
            };
            let col_thick = if frac > 184 && thick > 1 {
                thick - 1
            } else {
                thick
            };
            let mut z_hi = (thick - 1) - drop;
            let mut z_lo = z_hi - (col_thick - 1);
            if ascending {
                // Keep upward apical fronds compact (`<= thick + 1` total Z span).
                z_hi = z_hi.min(thick);
                z_lo = z_lo.max(0);
            }
            if origin {
                z_lo = z_lo.min(0);
                z_hi = z_hi.max(0);
            }
            sc.col_spans.push((dx, dy, z_lo, z_hi, outer_q8));
        }
    }

    extrude_columns_3d(tip, shade_seed, pads.palette, false, sc)
}

/// One overlapping 3D ellipsoid sub-puff inside [`build_pine_tuft`].
struct SubPuff {
    along_fp: i64,
    across_fp: i64,
    pz: i32,
    rxy_fp: i64,
    belly_fp: i64,
    dome_fp: i64,
}

/// Builds 1 puff for tiny `r_xy == 1`, 3 billowing 3D puffs for compact pinyons (`r_xy <= 3`),
/// or 4 overlapping 3D cumulus puffs for mature/giant pines with `rz ~ 0.72..0.82 * rxy`
/// (plump volumetric pine-needle clouds: never 3:1 flat pancakes, never tall vertical eggs).
fn pine_tuft_puffs(
    noise_seed: u64,
    r_xy: i64,
    thick: i64,
    climb_q8: i64,
) -> ([SubPuff; 4], usize, i32) {
    let r_fp = r_xy * FIXED_ONE;
    let jx = (((noise_seed >> 8) & 31) as i64 - 15) * r_fp / 144;
    let jy = (((noise_seed >> 16) & 31) as i64 - 15) * r_fp / 144;
    let side_flip = if ((noise_seed >> 24) & 1) == 0 {
        1i64
    } else {
        -1i64
    };
    let belly_base = (thick * 34 * FIXED_ONE / 100).max(if thick >= 3 { FIXED_ONE } else { 0 });
    let dome_base = (thick * 66 * FIXED_ONE / 100).max(FIXED_ONE);
    let lift1 = ((thick * climb_q8 / 760).max(1)) as i32;
    let lift2 = ((thick * (climb_q8 + 40) / 600).max(1)) as i32;
    let lift3 = ((thick * (climb_q8 + 80) / 480).max(2)) as i32;

    let mut puffs: [SubPuff; 4] = [
        SubPuff {
            along_fp: 0,
            across_fp: 0,
            pz: 0,
            rxy_fp: if r_xy <= 2 {
                r_fp
            } else {
                (r_fp * 78 / 100).max(2 * FIXED_ONE)
            },
            belly_fp: belly_base,
            dome_fp: dome_base,
        },
        SubPuff {
            along_fp: r_fp * 36 / 100 + jx / 2,
            across_fp: -side_flip * (r_fp * 32 / 100) + jy / 2,
            pz: lift1,
            rxy_fp: (r_fp * 72 / 100).max(2 * FIXED_ONE),
            belly_fp: (belly_base * 88 / 100).max(FIXED_ONE / 2),
            dome_fp: (dome_base * 92 / 100).max(FIXED_ONE),
        },
        SubPuff {
            along_fp: r_fp * 38 / 100 - jx / 2,
            across_fp: side_flip * (r_fp * 32 / 100) - jy / 2,
            pz: lift2,
            rxy_fp: (r_fp * 70 / 100).max(2 * FIXED_ONE),
            belly_fp: (belly_base * 85 / 100).max(FIXED_ONE / 2),
            dome_fp: (dome_base * 94 / 100).max(FIXED_ONE),
        },
        SubPuff {
            along_fp: r_fp * 18 / 100 + jy / 2,
            across_fp: side_flip * (r_fp * 12 / 100) + jx / 2,
            pz: lift3,
            rxy_fp: (r_fp * 62 / 100).max(2 * FIXED_ONE),
            belly_fp: (belly_base * 76 / 100).max(FIXED_ONE / 2),
            dome_fp: (dome_base * 92 / 100).max(FIXED_ONE),
        },
    ];
    let n_puffs = if r_xy <= 1 {
        puffs[0].rxy_fp = r_fp;
        1usize
    } else if r_xy <= 3 {
        3usize
    } else {
        4usize
    };
    (puffs, n_puffs, lift1)
}

/// Builds a 6-connected plump 3D billowing multi-puff pine-needle cloud centred on `tip` and
/// reaching diagonally upward along incoming shoot vector `d`: `3..=4` overlapping offset 3D
/// ellipsoid sub-puffs with rounded shaded undersides, scalloped lobes and bristling upturned
/// sunlit candle crests, never a flat horizontal disc.
pub(super) fn build_pine_tuft(
    tip: [i32; 3],
    d: [i64; 3],
    tip_index: u32,
    tufts: PineTufts,
    sc: &mut PadScratch,
) -> PadStamp {
    let noise_seed = mix64(tufts.seed ^ TUFT_NOISE_SALT ^ u64::from(tip_index));
    let shade_seed = mix64(tufts.seed ^ TUFT_SHADE_SALT ^ u64::from(tip_index));
    let len_xy = isqrt((i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2)) as u128) as i64;
    let (ux, uy, climb_q8) = if len_xy == 0 {
        let dir = super::conifer::dir256((noise_seed & 0xFF) as i32);
        (dir[0] * FIXED_ONE / 4096, dir[1] * FIXED_ONE / 4096, 208i64)
    } else {
        let c = (d[2].max(0) * 168 / len_xy).clamp(72, 224);
        (d[0] * FIXED_ONE / len_xy, d[1] * FIXED_ONE / len_xy, c)
    };

    let r_xy = i64::from(tufts.radius_xy.max(1));
    let thick = i64::from(tufts.thickness_z.max(1));
    let rough = i64::from(tufts.roughness);
    let min_z_rel = if tufts.min_z == i32::MIN {
        i32::MIN
    } else {
        tufts.min_z.saturating_sub(tip[2]).min(0)
    };

    let (puffs, n_puffs, lift1) = pine_tuft_puffs(noise_seed, r_xy, thick, climb_q8);

    let puff_bounds: [i64; 4] = puffs.each_ref().map(|p| (p.rxy_fp.max(1) * 23) / 16 + 1);
    let max_d2_q8 = 256 + rough;
    let half_xy = (r_xy * 7 / 5 + (r_xy * rough / 256) + 2) as i32;
    sc.col_spans.clear();
    for dy in -half_xy..=half_xy {
        let base_along = i64::from(dy) * uy;
        let base_across = i64::from(dy) * ux;
        for dx in -half_xy..=half_xy {
            let along = i64::from(dx) * ux + base_along;
            let across = -i64::from(dx) * uy + base_across;
            let origin = dx == 0 && dy == 0;
            let mut n_val_cache: Option<i64> = None;

            let mut col_zlo = i32::MAX;
            let mut col_zhi = i32::MIN;
            let mut best_d2 = 256i64;

            for (pi, puff) in puffs[..n_puffs].iter().enumerate() {
                let da_fp = along - puff.along_fp;
                let db_fp = across - puff.across_fp;
                let keep_origin = origin && puff.pz == 0;
                if !keep_origin && (da_fp.abs() > puff_bounds[pi] || db_fp.abs() > puff_bounds[pi])
                {
                    continue;
                }
                let r_div = puff.rxy_fp.max(1);
                let da = da_fp * 16 / r_div;
                let db = db_fp * 16 / r_div;
                if da.abs() > 32 || db.abs() > 32 {
                    continue;
                }
                let dist2_q8 = da * da + db * db;
                if !keep_origin && dist2_q8 > max_d2_q8 {
                    continue;
                }
                let n_val = *n_val_cache
                    .get_or_insert_with(|| noise2d_q8(noise_seed, dx, dy) * rough / 256);
                let eff_d2 = (dist2_q8 - n_val).max(0);
                if !keep_origin && eff_d2 > 256 {
                    continue;
                }
                let clamped_d2 = eff_d2.clamp(0, 256);
                best_d2 = best_d2.min(clamped_d2);
                // Exact integer ellipsoid profile `sqrt(1 - r^2)` in Q8 (`0..=256`) so sides
                // stay plump and rounded in 3D rather than flattening into a thin disc.
                let profile_q8 = PROFILE_SQRT_Q8[clamped_d2 as usize];
                let down = ((puff.belly_fp * profile_q8) / (256 * FIXED_ONE)) as i32;
                let up = ((puff.dome_fp * profile_q8 + 128 * FIXED_ONE) / (256 * FIXED_ONE)) as i32;
                col_zlo = col_zlo.min(puff.pz - down);
                col_zhi = col_zhi.max(puff.pz + up.max(0));
            }

            if col_zlo > col_zhi {
                continue;
            }
            // Spiky upturned pine-needle shoot bristles across the multi-domed crown top.
            if thick >= 2 && best_d2 < 216 {
                let h_top = hash3(shade_seed, [tip[0] + dx, tip[1] + dy, tip[2]]);
                let b = (h_top & 7) as i32;
                if b < 2 {
                    col_zhi += 1 + i32::from(thick >= 8 && b == 0 && best_d2 < 128);
                } else if b == 7 && col_zhi > col_zlo + 1 {
                    col_zhi -= 1;
                }
            }
            if origin {
                col_zlo = col_zlo.min(0);
                col_zhi = col_zhi.max(0);
            }
            if col_zhi < min_z_rel {
                continue;
            }
            col_zlo = col_zlo.max(min_z_rel);
            let outer_q8 = (best_d2 as i32 + if col_zhi > lift1 { 56 } else { 0 }).clamp(0, 256);
            sc.col_spans.push((dx, dy, col_zlo, col_zhi, outer_q8));
        }
    }

    extrude_columns_3d(tip, shade_seed, tufts.palette, true, sc)
}

/// Identifies the monopodial leader chain from the root (`0`) up to the highest-Z node so
/// continuous bough-coat foliage stamps clothe primary/secondary boughs without wrapping the
/// bare lower trunk.
pub(super) fn leader_nodes(skel: &Skeleton) -> Vec<bool> {
    let mut is_leader = vec![false; skel.nodes.len()];
    if skel.nodes.is_empty() {
        return is_leader;
    }
    let apex = skel
        .nodes
        .iter()
        .enumerate()
        .max_by_key(|(_, n)| n.pos.0[2])
        .map_or(0, |(i, _)| i);
    let mut cur = Some(apex as u32);
    while let Some(i) = cur {
        is_leader[i as usize] = true;
        cur = skel.nodes[i as usize].parent;
    }
    is_leader
}

/// Stamps tapered feathery [`NeedlePads`] across a conifer skeleton: full sprays on every tip
/// (with pointed 1-voxel spires on vertical apical leader tips) plus continuous bough-coat
/// sprays along intermediate non-leader bough segments so boughs read as lush feathery fronds
/// rather than bare sticks with detached tip discs.
pub(super) fn stamp_needle_pads(
    skel: &Skeleton,
    kids: &[u32],
    pads: NeedlePads,
    out: &mut Vec<PadStamp>,
) {
    let mut sc = PadScratch::default();
    let is_leader = leader_nodes(skel);
    let root_r = skel
        .nodes
        .first()
        .map_or(FIXED_ONE, |n| n.radius.max(FIXED_ONE));
    let multi_node = skel.nodes.len() > 2;

    for (i, (node, &k)) in skel.nodes.iter().zip(kids).enumerate() {
        let Some(p) = node.parent else {
            continue;
        };
        let parent = &skel.nodes[p as usize];
        let d = [0, 1, 2].map(|j| node.pos.0[j] - parent.pos.0[j]);
        if k == 0 {
            out.push(build_needle_pad(
                voxel_of(node.pos),
                d,
                i as u32,
                pads,
                &mut sc,
            ));
            continue;
        }
        if !multi_node || is_leader[i] {
            continue;
        }
        // Intermediate non-leader bough segment: clothe continuously with slightly narrower
        // feathery sprays from inner-mid bough to the tip so no bare flagpole segments show.
        let coat_r = if is_leader[p as usize] {
            // Segment 1 right off the trunk: clothe mid/upper boughs close to the trunk while
            // letting thick lowest bough collars remain subtly shadowed inside the skirt.
            if node.radius * 3 <= root_r * 2 {
                (pads.radius_xy * 2 / 3).max(2)
            } else {
                continue;
            }
        } else {
            (pads.radius_xy * 4 / 5).max(2)
        };
        let coat_pads = NeedlePads {
            radius_xy: coat_r,
            ..pads
        };
        out.push(build_needle_pad(
            voxel_of(node.pos),
            d,
            (i as u32).wrapping_mul(2) ^ 0x1000,
            coat_pads,
            &mut sc,
        ));
        // Fill midpoints of longer bough segments (`>= 5` voxels) so there are zero bare gaps.
        let seg_xy2 = i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2);
        if !is_leader[p as usize] && seg_xy2 >= i128::from(5 * FIXED_ONE).pow(2) {
            let mid = [0, 1, 2].map(|j| (parent.pos.0[j] + node.pos.0[j]) / 2);
            let mid_vox = mid.map(|c| c.div_euclid(FIXED_ONE) as i32);
            out.push(build_needle_pad(
                mid_vox,
                d,
                (i as u32).wrapping_mul(2) ^ 0x2001,
                coat_pads,
                &mut sc,
            ));
        }
    }
}

/// Stamps billowing 3D [`PineTufts`] at live scaffold tips, outer sub-limb nodes and upper-
/// crown leaders strictly at or above `root_z + tufts.min_z`. Lower/mid-crown trunks and inner
/// scaffold limbs emerging from the trunk remain visibly exposed warm crooked bark (`ref-2`),
/// while dense overlapping upper clouds completely envelop the upper third of the leaders and
/// lower dead stubs stay strictly bare bark.
pub(super) fn stamp_pine_tufts(
    skel: &Skeleton,
    kids: &[u32],
    tufts: PineTufts,
    out: &mut Vec<PadStamp>,
) {
    let mut sc = PadScratch::default();
    let root_z = skel.nodes.first().map_or(0, |n| voxel_of(n.pos)[2]);
    let min_world_z = if tufts.min_z == i32::MIN {
        i32::MIN
    } else {
        root_z.saturating_add(tufts.min_z)
    };
    let world_tufts = PineTufts {
        min_z: min_world_z,
        ..tufts
    };
    let is_trunk = trunk_nodes(skel);
    let is_leader = leader_nodes(skel);
    let max_z = skel
        .nodes
        .iter()
        .map(|n| voxel_of(n.pos)[2])
        .max()
        .unwrap_or(root_z);
    let crown_floor = min_world_z.max(root_z);
    let crown_h = max_z.saturating_sub(crown_floor).max(0);
    let upper_veil_z = crown_floor.saturating_add(crown_h * 30 / 100);
    let leader_veil_z = crown_floor.saturating_add(crown_h * 42 / 100);
    let r_xy = i64::from(tufts.radius_xy.max(1));
    let coat_min_d2 = i128::from((r_xy * 3 / 4).max(3) * FIXED_ONE).pow(2);
    let mid_min_d2 = i128::from((r_xy * 2).max(7) * FIXED_ONE).pow(2);

    for (i, (node, &k)) in skel.nodes.iter().zip(kids).enumerate() {
        let Some(p) = node.parent else {
            continue;
        };
        let tip = voxel_of(node.pos);
        if tip[2] < min_world_z {
            continue;
        }
        let parent = &skel.nodes[p as usize];
        let d = [0, 1, 2].map(|j| node.pos.0[j] - parent.pos.0[j]);
        if k == 0 {
            out.push(build_pine_tuft(tip, d, i as u32, world_tufts, &mut sc));
            continue;
        }
        let on_spine = is_trunk[i] || is_leader[i];
        let p_spine = is_trunk[p as usize] || is_leader[p as usize];
        // Expose warm crooked lower/mid trunk and inner scaffold bough elbows, while clothing
        // the upper ~42% of the live crown so zero bare flagpole cuts through the upper crown.
        if (on_spine && tip[2] < leader_veil_z) || (p_spine && !on_spine && tip[2] < upper_veil_z) {
            continue;
        }
        let seg_d2 = dot(d, d);
        if !on_spine && seg_d2 < coat_min_d2 {
            continue;
        }
        let coat_tufts = if on_spine {
            world_tufts
        } else {
            PineTufts {
                radius_xy: (tufts.radius_xy * 4 / 5).max(2),
                thickness_z: (tufts.thickness_z * 4 / 5).max(2),
                ..world_tufts
            }
        };
        out.push(build_pine_tuft(
            tip,
            d,
            (i as u32).wrapping_mul(2) ^ 0x3000,
            coat_tufts,
            &mut sc,
        ));
        if seg_d2 >= mid_min_d2 {
            let mid = [0, 1, 2].map(|j| (parent.pos.0[j] + node.pos.0[j]) / 2);
            let mid_vox = mid.map(|c| c.div_euclid(FIXED_ONE) as i32);
            if mid_vox[2] >= min_world_z && (!on_spine || mid_vox[2] >= leader_veil_z) {
                out.push(build_pine_tuft(
                    mid_vox,
                    d,
                    (i as u32).wrapping_mul(2) ^ 0x4001,
                    coat_tufts,
                    &mut sc,
                ));
            }
        }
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
