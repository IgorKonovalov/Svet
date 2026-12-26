//! Dry-land tropical flora [`Prefab`] builders (`z > SEA_LEVEL_Z` only): curved leaning
//! coconut palms (`Cocos nucifera`) with integer quadratic/catenary trunks, radiating drooping
//! pinnate frond ribs and crown-preserving level `1..3` [`FarCopy`] mips (`ADR-0091`), plus
//! bushy littoral coastal scrub (`Plan 0183 Phase 2`).
//!
//! Pure integer math throughout (`0` floats).

use std::sync::Arc;

use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::{FarCopy, Item};
use svet_world::{MaterialId, Prefab};

use crate::bathymetry::{Rows, dir_q12};

/// Number of leaning coconut palm variants shared via `(Arc<Prefab>, Rot)`.
pub const PALM_VARIANTS: usize = 6;
/// Number of coastal littoral scrub variants shared via `(Arc<Prefab>, Rot)`.
pub const SCRUB_VARIANTS: usize = 4;

const PALM_SALT: u64 = 0xC0C0_9A1B_0000_0001;
const SCRUB_SALT: u64 = 0x5C4B_7000_0000_0002;

#[derive(Clone, Copy)]
struct PalmSpec {
    trunk_h: i32,
    lean_x: i32,
    lean_y: i32,
    fronds: usize,
    frond_len: i32,
    az_offset: u8,
}

impl PalmSpec {
    fn of(seed: u64, variant: usize) -> Self {
        let s = mix64(seed ^ PALM_SALT ^ (variant as u64));
        let pick = |k: i32, lo: i32, hi: i32| -> i32 {
            lo + (hash3(s, [k, 0, 0]) % ((hi - lo + 1) as u64)) as i32
        };
        let trunk_h = 88 + (variant as i32) * 9 + pick(0, 0, 6);
        let lean_mag = 20 + (variant as i32 % 3) * 7 + pick(1, 0, 5);
        let lean_ang = (pick(2, 0, 63) as u8) & 63;
        let d = dir_q12(lean_ang);
        let lean_x = ((i64::from(d[0]) * i64::from(lean_mag)) >> 12) as i32;
        let lean_y = ((i64::from(d[1]) * i64::from(lean_mag)) >> 12) as i32;
        Self {
            trunk_h,
            lean_x,
            lean_y,
            fronds: 12 + (variant % 3),
            frond_len: 30 + (variant as i32 % 3) * 4 + pick(3, 0, 3),
            az_offset: (pick(4, 0, 63) as u8) & 63,
        }
    }

    /// Integer catenary/quadratic trunk centerline offset `[dx, dy]` at height `z` (`0..=trunk_h`):
    /// sweeps outward quickly near the lower trunk and curves more upright toward the crown
    /// (`u(t) = (3*t*H - t^2) / (2*H^2)`, monotone `0 -> 1` with `u'(0) = 1.5/H`, `u'(H) = 0.5/H`).
    #[inline]
    fn trunk_offset(&self, z: i32) -> [i32; 2] {
        let h = i64::from(self.trunk_h.max(1));
        let t = i64::from(z.clamp(0, self.trunk_h));
        let num = 3 * t * h - t * t;
        let den = 2 * h * h;
        [
            ((i64::from(self.lean_x) * num + den / 2) / den) as i32,
            ((i64::from(self.lean_y) * num + den / 2) / den) as i32,
        ]
    }
}

/// Builds all [`PALM_VARIANTS`] leaning coconut palm [`Item`]s with crown-preserving level
/// `1..3` [`FarCopy`] mips.
pub fn build_coconut_palms(seed: u64, rows: &Rows) -> Vec<Item> {
    (0..PALM_VARIANTS)
        .map(|v| build_coconut_palm(seed, v, rows))
        .collect()
}

/// Builds one leaning coconut palm variant (`8.8–14.0 m` tall) with a swollen basal bole,
/// quadratic/catenary leaning `palm-bark` trunk, coconuts under the crownshaft, two whorls of
/// arching drooping pinnate `frond-sun`/`frond-shade` ribs, and crown-preserving level `1..3`
/// [`FarCopy`] mips.
pub fn build_coconut_palm(seed: u64, variant: usize, rows: &Rows) -> Item {
    let spec = PalmSpec::of(seed, variant);
    let (prefab, anchor) = rasterize_palm(&spec, 1, rows);
    let far = [1u8, 2, 3].map(|level| {
        let e = 1i32 << level;
        let (cells, anchor_cell) = rasterize_palm(&spec, e, rows);
        Some(FarCopy::new(
            Arc::new(cells),
            anchor_cell.map(|c| c * e + e / 2),
        ))
    });
    // Note: no automatic downward footing fill past `anchor[2]`, so a palm planted at dry
    // beach `z >= SEA_LEVEL_Z + 2` never extends a footing voxel down to `z <= SEA_LEVEL_Z`.
    Item::new(Arc::new(prefab), anchor, 3).with_far_copies(far)
}

fn div_round(v: i32, scale: i32) -> i32 {
    if scale == 1 {
        v
    } else if v >= 0 {
        (v + scale / 2) / scale
    } else {
        (v - scale / 2) / scale
    }
}

/// Rasterizes `spec` at cell resolution `scale` (`1` = full 10 cm voxels, `2/4/8` = clip levels
/// `1..3` crown-preserving mips), returning `(prefab, anchor_in_cells)`.
fn rasterize_palm(spec: &PalmSpec, scale: i32, rows: &Rows) -> (Prefab, [i32; 3]) {
    let margin = spec.frond_len + 12;
    let lo_x = spec.lean_x.min(0) - margin;
    let hi_x = spec.lean_x.max(0) + margin;
    let lo_y = spec.lean_y.min(0) - margin;
    let hi_y = spec.lean_y.max(0) + margin;

    let c_lox = lo_x.div_euclid(scale) - 1;
    let c_hix = hi_x.div_euclid(scale) + 1;
    let c_loy = lo_y.div_euclid(scale) - 1;
    let c_hiy = hi_y.div_euclid(scale) + 1;
    let dim_x = (c_hix - c_lox + 1).max(3) as usize;
    let dim_y = (c_hiy - c_loy + 1).max(3) as usize;
    let dim_z = ((spec.trunk_h + 18).div_euclid(scale) + 2).max(4) as usize;

    let mut grid: Vec<Option<MaterialId>> = vec![None; dim_x * dim_y * dim_z];
    let mut put_cell = |cx: i32, cy: i32, cz: i32, m: MaterialId, overwrite: bool| {
        let lx = cx - c_lox;
        let ly = cy - c_loy;
        if lx >= 0
            && (lx as usize) < dim_x
            && ly >= 0
            && (ly as usize) < dim_y
            && cz >= 0
            && (cz as usize) < dim_z
        {
            let idx = lx as usize + dim_x * (ly as usize + dim_y * cz as usize);
            if overwrite || grid[idx].is_none() {
                grid[idx] = Some(m);
            }
        }
    };

    // 1. Curved leaning trunk (`z = 0..=trunk_h`) with swollen basal root bole near `z = 0`.
    let z_step = (scale / 2).max(1);
    let mut z = 0;
    while z <= spec.trunk_h {
        let [tx, ty] = spec.trunk_offset(z);
        if scale == 1 {
            // Radius in half-voxels: 5 at base bole (`z < 5`), 4 lower trunk, 3 mid, 2 upper.
            let r2_max = if z < 4 {
                5
            } else if z < spec.trunk_h / 3 {
                2
            } else if z < (spec.trunk_h * 3) / 4 {
                1
            } else {
                0
            };
            let span = if r2_max >= 4 { 2 } else { 1 };
            for dy in -span..=span {
                for dx in -span..=span {
                    if dx * dx + dy * dy <= r2_max {
                        put_cell(tx + dx, ty + dy, z, rows.palm_bark, true);
                    }
                }
            }
        } else {
            put_cell(
                div_round(tx, scale),
                div_round(ty, scale),
                z / scale,
                rows.palm_bark,
                true,
            );
        }
        z += z_step;
    }

    let apex = spec.trunk_offset(spec.trunk_h);
    let apex_z = spec.trunk_h;

    // Crownshaft & coconuts clustered just under the frond crown at full detail.
    if scale == 1 {
        for dz in -2..=2 {
            let mat = if dz >= 1 {
                rows.frond_shade
            } else {
                rows.palm_bark
            };
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    if dx.abs() + dy.abs() <= 1 {
                        put_cell(apex[0] + dx, apex[1] + dy, apex_z + dz, mat, true);
                    }
                }
            }
        }
    }

    // 2. Radiating arching & drooping pinnate fronds in two interleaved whorls.
    rasterize_palm_fronds(spec, scale, apex, apex_z, rows, &mut put_cell);

    let prefab = Prefab::from_fn([dim_x as u32, dim_y as u32, dim_z as u32], |l| {
        grid[l[0] as usize + dim_x * (l[1] as usize + dim_y * l[2] as usize)]
    });
    // Anchor sits at `local z = -1` (one cell below `z = 0`), so when planted on dry ground
    // `at.z >= SEA_LEVEL_Z + 1`, the lowest palm voxel lands at `at.z + 1 > SEA_LEVEL_Z`.
    let anchor = [-c_lox, -c_loy, -1];
    (prefab, anchor)
}

fn rasterize_palm_fronds(
    spec: &PalmSpec,
    scale: i32,
    apex: [i32; 2],
    apex_z: i32,
    rows: &Rows,
    put_cell: &mut impl FnMut(i32, i32, i32, MaterialId, bool),
) {
    let frond_stride = if scale >= 8 { 2 } else { 1 };
    for f in (0..spec.fronds).step_by(frond_stride) {
        let upper = f % 2 == 0;
        let ang = spec.az_offset.wrapping_add(((f * 64) / spec.fronds) as u8) & 63;
        let dir = dir_q12(ang);
        let perp = [-dir[1], dir[0]];
        let len = if upper {
            spec.frond_len - 2
        } else {
            spec.frond_len + 2
        };
        let rise_q8 = if upper { 156 } else { 68 };
        let droop_div = if upper { 44 } else { 32 };

        let s_step = (scale / 2).max(1);
        let mut s = 1;
        while s <= len {
            let rx = apex[0] + (((i64::from(dir[0]) * i64::from(s)) + 2048) >> 12) as i32;
            let ry = apex[1] + (((i64::from(dir[1]) * i64::from(s)) + 2048) >> 12) as i32;
            let rz = apex_z + 1 + ((s * rise_q8) >> 8) - (s * s) / droop_div;
            let rib_mat = if upper && s < (len * 3) / 4 {
                rows.frond_sun
            } else {
                rows.frond_shade
            };
            put_cell(
                div_round(rx, scale),
                div_round(ry, scale),
                (rz.max(2)) / scale,
                rib_mat,
                true,
            );

            // Pinnate V-folded leaflets along both sides of the arching rachis.
            if scale <= 4 && s >= 4 && s < len && (s % 2 == 0) {
                let env = (s.min(len - s) * 2).min(len);
                let leaf_len = ((env * 9) / len.max(1)).clamp(2, 9);
                let leaf_mat = if upper {
                    rows.frond_sun
                } else {
                    rows.frond_shade
                };
                for side in [-1i32, 1] {
                    let mut w = 1;
                    while w <= leaf_len {
                        let lx = rx
                            + (((i64::from(perp[0] * side) * i64::from(w)) + 2048) >> 12) as i32
                            + (((i64::from(dir[0]) * i64::from(w / 2)) + 2048) >> 12) as i32;
                        let ly = ry
                            + (((i64::from(perp[1] * side) * i64::from(w)) + 2048) >> 12) as i32
                            + (((i64::from(dir[1]) * i64::from(w / 2)) + 2048) >> 12) as i32;
                        let lz = (rz - (w + 1) / 2 - (w * w) / 24).max(2);
                        let m = if w == leaf_len && !upper {
                            rows.frond_shade
                        } else {
                            leaf_mat
                        };
                        put_cell(
                            div_round(lx, scale),
                            div_round(ly, scale),
                            lz / scale,
                            m,
                            false,
                        );
                        w += scale.max(1);
                    }
                }
            }
            s += s_step;
        }
    }
}

/// Builds all [`SCRUB_VARIANTS`] coastal littoral scrub [`Item`]s with level `1..3` mips.
pub fn build_littoral_scrubs(seed: u64, rows: &Rows) -> Vec<Item> {
    (0..SCRUB_VARIANTS)
        .map(|v| build_littoral_scrub(seed, v, rows))
        .collect()
}

/// Builds one low multi-tufted coastal *Scaevola* / beach-pandanus shrub (`5–9` voxels tall,
/// `11–17` voxels wide) with irregular asymmetric leaf lobes and `MipRule::AnySolid` mips.
pub fn build_littoral_scrub(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ SCRUB_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| -> i32 {
        lo + (hash3(s, [k, 0, 0]) % ((hi - lo + 1) as u64)) as i32
    };

    let half_w = 8;
    let h = 6 + (variant as i32 % 3);
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = (h + 2) as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];

    // 4 low asymmetric foliage mounds + radiating pandanus leaf blades so coastal scrub hugs
    // the upper dune berm organically instead of reading as smooth round balls.
    let lobes: [[i32; 4]; 4] = [
        [0, 0, 4 + pick(0, 0, 1), h],
        [pick(1, -3, -2), pick(2, -2, 2), 3 + pick(3, 0, 1), h - 1],
        [pick(4, 2, 3), pick(5, -2, 2), 3 + pick(6, 0, 1), h - 2],
        [pick(7, -2, 2), pick(8, 2, 4), 3, (h - 2).max(3)],
    ];

    for &[cx, cy, r_xy, lh] in &lobes {
        let hz = lh.max(3);
        for z in 0..=lh {
            for dy in -r_xy - 1..=r_xy + 1 {
                for dx in -r_xy - 1..=r_xy + 1 {
                    let gx = cx + dx;
                    let gy = cy + dy;
                    if gx.abs() > half_w || gy.abs() > half_w {
                        continue;
                    }
                    let jitter = ((hash3(s, [gx, gy, z]) & 127) as i32) - 36;
                    let q = (dx * dx * 256) / (r_xy * r_xy).max(1)
                        + (dy * dy * 256) / (r_xy * r_xy).max(1)
                        + (z * z * 256) / (hz * hz);
                    if q + jitter <= 248 {
                        let mat = if z == 0 && gx.abs() + gy.abs() <= 2 {
                            rows.palm_bark
                        } else if z >= lh - 1 || ((hash3(s, [gy, gx, z + 7]) & 3) == 0) {
                            rows.frond_sun
                        } else if z <= 1 && ((gx + gy) & 1 == 0) {
                            rows.frond_shade
                        } else {
                            rows.scrub
                        };
                        let idx = (half_w + gx) as usize
                            + dim_xy * ((half_w + gy) as usize + dim_xy * (z as usize));
                        cells[idx] = Some(mat);
                    }
                }
            }
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    // Anchor at `z = -1` with no downward footing fill so scrub planted on `z >= SEA_LEVEL_Z + 1`
    // writes strictly at `z >= SEA_LEVEL_Z + 2 > SEA_LEVEL_Z`.
    Item::new(Arc::new(prefab), [half_w, half_w, -1], 3).with_far(MipRule::AnySolid)
}
