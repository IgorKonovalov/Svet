//! Dry-land tropical flora [`Prefab`] builders (`z > SEA_LEVEL_Z` only): majestic `18–28 m`
//! (`180–280` voxels tall) curved leaning coconut palms (`Cocos nucifera`) with flared
//! `4–6`-voxel sandy root buttresses, sturdy `2–3`-voxel ringed trunks, lush `8–11 m` 3-whorl
//! 3D drooping pinnate frond crowns and crown-preserving level `1..3` [`FarCopy`] mips
//! (`ADR-0091`), plus lush `1.5–3.5 m` littoral coastal scrub borders (`Plan 0183` Phases 2 & 4).
//!
//! Pure integer math throughout (`0` floats).

use std::sync::Arc;

use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::{FarCopy, Item};
use svet_world::{MaterialId, Prefab};

use crate::bathymetry::{Rows, dir_q12};

/// Number of majestic leaning coconut palm variants shared via `(Arc<Prefab>, Rot)`.
pub const PALM_VARIANTS: usize = 8;
/// Number of lush `1.5–3.5 m` coastal littoral scrub variants shared via `(Arc<Prefab>, Rot)`.
pub const SCRUB_VARIANTS: usize = 6;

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
    root_seed: u64,
}

impl PalmSpec {
    fn of(seed: u64, variant: usize) -> Self {
        let s = mix64(seed ^ PALM_SALT ^ (variant as u64));
        let pick = |k: i32, lo: i32, hi: i32| -> i32 {
            lo + (hash3(s, [k, 0, 0]) % ((hi - lo + 1) as u64)) as i32
        };
        // Majestic `18.2–27.8 m` (`182–278` voxels) tall tropical palm silhouettes with natural
        // canopy tiering (`ref-0.jpg`, `ref-1.jpg`, `ref-4.jpg`).
        const HEIGHTS: [i32; PALM_VARIANTS] = [184, 198, 212, 226, 240, 254, 266, 274];
        const LEANS: [i32; PALM_VARIANTS] = [62, 42, 76, 48, 84, 38, 68, 52];
        const FROND_LENS: [i32; PALM_VARIANTS] = [44, 46, 48, 50, 52, 54, 49, 55];

        let idx = variant % PALM_VARIANTS;
        let trunk_h = HEIGHTS[idx] + pick(0, 0, 5);
        let lean_mag = LEANS[idx] + pick(1, 0, 7);
        let lean_ang = (pick(2, 0, 63) as u8) & 63;
        let d = dir_q12(lean_ang);
        let lean_x = ((i64::from(d[0]) * i64::from(lean_mag)) >> 12) as i32;
        let lean_y = ((i64::from(d[1]) * i64::from(lean_mag)) >> 12) as i32;
        Self {
            trunk_h,
            lean_x,
            lean_y,
            fronds: 18 + (variant % 4),
            frond_len: FROND_LENS[idx] + pick(3, 0, 2),
            az_offset: (pick(4, 0, 63) as u8) & 63,
            root_seed: s,
        }
    }

    /// Integer catenary/quadratic trunk centerline offset `[dx, dy]` at height `z` (`0..=trunk_h`):
    /// sweeps outward smoothly from the flared sandy root buttress and arcs gracefully upward
    /// toward the crown (`u(t) = (3*t*H - t^2) / (2*H^2)`).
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

/// Builds all [`PALM_VARIANTS`] majestic leaning coconut palm [`Item`]s with crown-preserving
/// level `1..3` [`FarCopy`] mips.
pub fn build_coconut_palms(seed: u64, rows: &Rows) -> Vec<Item> {
    (0..PALM_VARIANTS)
        .map(|v| build_coconut_palm(seed, v, rows))
        .collect()
}

/// Builds one majestic leaning coconut palm variant (`18–28 m` tall) with a flared `4–6`-voxel
/// sandy root buttress, sturdy `2–3`-voxel ringed curved `palm-bark` trunk, clustered coconuts
/// under the crownshaft, three interleaved whorls of lush arching drooping pinnate
/// `frond-sun`/`frond-shade` fronds (`8–11 m` crown span), and strong level `1..3` [`FarCopy`]
/// mips.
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
    // Anchor sits at `local z = 2` (20 cm into dry sand at `top >= 5`), so the flared root
    // buttress seats cleanly into sloped beach dunes while keeping `plo[2] >= 3 > SEA_LEVEL_Z`.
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
    let crown_r = spec.frond_len + 15;
    let lo_x = (-7).min(spec.lean_x - crown_r);
    let hi_x = 7.max(spec.lean_x + crown_r);
    let lo_y = (-7).min(spec.lean_y - crown_r);
    let hi_y = 7.max(spec.lean_y + crown_r);

    let c_lox = lo_x.div_euclid(scale) - 1;
    let c_hix = hi_x.div_euclid(scale) + 1;
    let c_loy = lo_y.div_euclid(scale) - 1;
    let c_hiy = hi_y.div_euclid(scale) + 1;
    let dim_x = (c_hix - c_lox + 1).max(3) as usize;
    let dim_y = (c_hiy - c_loy + 1).max(3) as usize;
    let top_z = spec.trunk_h + 26;
    let dim_z = (top_z.div_euclid(scale) + 2).max(4) as usize;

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

    // 1. Curved leaning trunk (`z = 0..=trunk_h`) with flared `4–6`-voxel sandy root buttress
    //    at the base (`z < 18`) and sturdy `2–3`-voxel ringed trunk up to the crownshaft.
    let z_step = (scale / 2).max(1);
    let mut z = 0;
    while z <= spec.trunk_h {
        let [tx, ty] = spec.trunk_offset(z);
        if scale == 1 {
            // Subtle horizontal bark leaf-scar rings every 5 voxels along the curved trunk.
            let ring_bump = i32::from(z >= 18 && z < spec.trunk_h - 10 && (z % 5 == 0));
            let r2_max = if z < 4 {
                27 // ~5.2 voxel flared root buttress
            } else if z < 8 {
                20 // ~4.5 voxel flare
            } else if z < 13 {
                14 // ~3.7 voxel lower bole
            } else if z < 19 {
                10 // ~3.2 voxel transition
            } else if z < spec.trunk_h / 3 {
                8 + ring_bump // ~2.8–3.0 voxel sturdy lower trunk
            } else if z < (spec.trunk_h * 2) / 3 {
                5 + ring_bump // ~2.2–2.4 voxel mid trunk
            } else if z < spec.trunk_h - 8 {
                4 + ring_bump // ~2.0–2.2 voxel upper trunk (never a 1-voxel stick!)
            } else {
                5 // swollen crownshaft collar
            };
            let span = if r2_max >= 20 {
                5
            } else if r2_max >= 10 {
                4
            } else if r2_max >= 5 {
                3
            } else {
                2
            };
            for dy in -span..=span {
                for dx in -span..=span {
                    // Organic root-buttress fluting in the bottom 12 voxels (`ref-0.jpg`/`ref-1.jpg`).
                    let flute = if z < 12 {
                        (((hash3(spec.root_seed, [dx, dy, z / 3]) & 3) as i32) - 1) * 2
                    } else {
                        0
                    };
                    if dx * dx + dy * dy <= r2_max + flute {
                        put_cell(tx + dx, ty + dy, z, rows.palm_bark, true);
                    }
                }
            }
        } else {
            let cx = div_round(tx, scale);
            let cy = div_round(ty, scale);
            let cz = z / scale;
            put_cell(cx, cy, cz, rows.palm_bark, true);
            // Keep sturdy base buttress & lower trunk visible at L1 (`20 cm` cells).
            if scale == 2 && z < spec.trunk_h / 2 {
                put_cell(cx + 1, cy, cz, rows.palm_bark, false);
                put_cell(cx, cy + 1, cz, rows.palm_bark, false);
            }
        }
        z += z_step;
    }

    let apex = spec.trunk_offset(spec.trunk_h);
    let apex_z = spec.trunk_h;

    // Crownshaft & clustered coconuts tucked right under the frond crown.
    if scale == 1 {
        for dz in -5i32..=4 {
            let mat = if dz >= 1 {
                rows.frond_shade
            } else {
                rows.palm_bark
            };
            let r2 = if dz.abs() <= 2 { 6 } else { 4 };
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    if dx * dx + dy * dy <= r2 {
                        put_cell(apex[0] + dx, apex[1] + dy, apex_z + dz, mat, true);
                    }
                }
            }
        }
        // 6 distinct coconut drupes hanging beneath the lower frond bases.
        for c in 0..6u8 {
            let cd = dir_q12(spec.az_offset.wrapping_add(c * 10 + 3));
            let cx = apex[0] + (((i64::from(cd[0]) * 3) + 2048) >> 12) as i32;
            let cy = apex[1] + (((i64::from(cd[1]) * 3) + 2048) >> 12) as i32;
            for dz in -4..=-2 {
                for dy in 0..=1 {
                    for dx in 0..=1 {
                        put_cell(cx + dx, cy + dy, apex_z + dz, rows.palm_bark, true);
                    }
                }
            }
        }
    }

    // 2. Three interleaved whorls of lush arching drooping pinnate fronds (`8–11 m` span).
    rasterize_palm_fronds(spec, scale, apex, apex_z, rows, &mut put_cell);

    let prefab = Prefab::from_fn([dim_x as u32, dim_y as u32, dim_z as u32], |l| {
        grid[l[0] as usize + dim_x * (l[1] as usize + dim_y * l[2] as usize)]
    });
    let anchor_z = if scale == 1 { 2 } else { 0 };
    let anchor = [-c_lox, -c_loy, anchor_z];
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
    // Preserve full lush crown silhouettes across L1, L2 AND L3 (`scale = 8`)!
    for f in 0..spec.fronds {
        let whorl = f % 3; // 0 = upper sunlit plume, 1 = wide arching mid, 2 = drooping lower skirt
        let ang = spec.az_offset.wrapping_add(((f * 64) / spec.fronds) as u8) & 63;
        let dir = dir_q12(ang);
        let perp = [-dir[1], dir[0]];
        let (len, rise_q8, droop_div, z_off) = match whorl {
            0 => (spec.frond_len - 7, 255, 58, 3),
            1 => (spec.frond_len + 2, 152, 46, 1),
            _ => (spec.frond_len, 62, 36, -1),
        };

        let s_step = (scale / 2).max(1);
        let mut s = 1;
        while s <= len {
            let rx = apex[0] + (((i64::from(dir[0]) * i64::from(s)) + 2048) >> 12) as i32;
            let ry = apex[1] + (((i64::from(dir[1]) * i64::from(s)) + 2048) >> 12) as i32;
            let rz = apex_z + z_off + ((s * rise_q8) >> 8) - (s * s) / droop_div;
            let rib_mat = if whorl == 0 || (whorl == 1 && s < (len * 3) / 4) {
                rows.frond_sun
            } else {
                rows.frond_shade
            };
            let cx = div_round(rx, scale);
            let cy = div_round(ry, scale);
            let cz = (rz.max(4)) / scale;
            put_cell(cx, cy, cz, rib_mat, true);
            // Thicker basal petiole/rachis near crownshaft (`scale == 1`).
            if scale == 1 && s <= len / 3 {
                put_cell(cx, cy, (rz - 1).max(4), rows.frond_shade, false);
            }

            // Pinnate V-folded drooping leaflets along both sides of the arching rachis.
            // Keep broad leaflet volume through L2 (`scale <= 4`) and crown bulk at L3 (`scale == 8`).
            let do_leaflets = if scale == 1 {
                s >= 5 && s < len && (s % 2 == 0)
            } else if scale <= 4 {
                s >= 6 && s < len
            } else {
                s >= 10 && s <= (len * 4) / 5 && (f % 2 == 0)
            };
            if do_leaflets {
                let env = (s.min(len - s) * 2).min(len);
                let max_leaf = if whorl == 0 { 11 } else { 14 };
                let leaf_len = ((env * max_leaf) / len.max(1)).clamp(3, max_leaf);
                let leaf_mat = if whorl == 0 {
                    rows.frond_sun
                } else if whorl == 1 {
                    if s < (len * 2) / 3 {
                        rows.frond_sun
                    } else {
                        rows.frond_shade
                    }
                } else {
                    rows.frond_shade
                };
                for side in [-1i32, 1] {
                    let mut w = scale.max(1);
                    while w <= leaf_len {
                        let lx = rx
                            + (((i64::from(perp[0] * side) * i64::from(w)) + 2048) >> 12) as i32
                            + (((i64::from(dir[0]) * i64::from((w * 3) / 5)) + 2048) >> 12) as i32;
                        let ly = ry
                            + (((i64::from(perp[1] * side) * i64::from(w)) + 2048) >> 12) as i32
                            + (((i64::from(dir[1]) * i64::from((w * 3) / 5)) + 2048) >> 12) as i32;
                        let lz = (rz - (w * 3) / 5 - (w * w) / 22).max(4);
                        let m = if w > (leaf_len * 2) / 3 && whorl != 0 {
                            rows.frond_shade
                        } else {
                            leaf_mat
                        };
                        let lcx = div_round(lx, scale);
                        let lcy = div_round(ly, scale);
                        let lcz = lz / scale;
                        put_cell(lcx, lcy, lcz, m, false);
                        // Subtle 1-voxel vertical droop thickness on mid-leaflets for lush volume.
                        if scale == 1 && w >= 3 && w <= leaf_len - 2 {
                            put_cell(lcx, lcy, (lz - 1).max(4), rows.frond_shade, false);
                        }
                        w += scale.max(1);
                    }
                }
            }
            s += s_step;
        }
    }
}

/// Builds all [`SCRUB_VARIANTS`] lush `1.5–3.5 m` coastal littoral scrub [`Item`]s with level
/// `1..3` mips.
pub fn build_littoral_scrubs(seed: u64, rows: &Rows) -> Vec<Item> {
    (0..SCRUB_VARIANTS)
        .map(|v| build_littoral_scrub(seed, v, rows))
        .collect()
}

/// Builds one lush `1.5–3.4 m` (`15–34` voxels tall, `26–44` voxels wide) multi-lobed coastal
/// *Scaevola* / sea-grape / beach-pandanus littoral shrub thicket with woody stems and layered
/// foliage lobes (`ref-0.jpg`, `ref-4.jpg`).
pub fn build_littoral_scrub(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ SCRUB_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| -> i32 {
        lo + (hash3(s, [k, 0, 0]) % ((hi - lo + 1) as u64)) as i32
    };

    const HEIGHTS: [i32; SCRUB_VARIANTS] = [15, 18, 21, 24, 28, 32];
    const HALF_WS: [i32; SCRUB_VARIANTS] = [17, 19, 21, 23, 25, 26];
    let idx = variant % SCRUB_VARIANTS;
    let h = HEIGHTS[idx];
    let half_w = HALF_WS[idx];
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = (h + 3) as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];

    // 7 low broad overlapping coastal foliage domes forming a spreading natural hedge border
    // (`ref-0.jpg`, `ref-4.jpg`) rather than tall blocky cones.
    let lobes: [[i32; 4]; 7] = [
        [0, 0, (half_w * 6) / 10, h],
        [
            pick(1, -half_w / 2, -half_w / 4),
            pick(2, -half_w / 3, half_w / 3),
            (half_w * 5) / 10,
            (h * 4) / 5,
        ],
        [
            pick(3, half_w / 4, half_w / 2),
            pick(4, -half_w / 3, half_w / 3),
            (half_w * 5) / 10,
            (h * 3) / 4,
        ],
        [
            pick(5, -half_w / 3, half_w / 3),
            pick(6, half_w / 4, half_w / 2),
            (half_w * 5) / 11,
            (h * 7) / 10,
        ],
        [
            pick(7, -half_w / 3, half_w / 3),
            pick(8, -half_w / 2, -half_w / 4),
            (half_w * 5) / 11,
            (h * 7) / 10,
        ],
        [
            pick(9, -half_w / 2, -half_w / 5),
            pick(10, -half_w / 2, -half_w / 5),
            (half_w * 4) / 10,
            (h * 3) / 5,
        ],
        [
            pick(11, half_w / 5, half_w / 2),
            pick(12, half_w / 5, half_w / 2),
            (half_w * 4) / 10,
            (h * 3) / 5,
        ],
    ];

    for &[cx, cy, r_xy, lh] in &lobes {
        let r_xy = r_xy.max(5);
        let hz = lh.max(6);
        for z in 0..=lh {
            for dy in -r_xy - 1..=r_xy + 1 {
                for dx in -r_xy - 1..=r_xy + 1 {
                    let gx = cx + dx;
                    let gy = cy + dy;
                    if gx.abs() > half_w || gy.abs() > half_w {
                        continue;
                    }
                    // Fine 1-voxel organic leaf-edge breakup so coastal thickets read feathery
                    // rather than blocky 2x2 lumps.
                    let jitter = ((hash3(s, [gx, gy, z]) & 95) as i32) - 34;
                    let q = (dx * dx * 256) / (r_xy * r_xy)
                        + (dy * dy * 256) / (r_xy * r_xy)
                        + (z * z * 256) / (hz * hz);
                    if q + jitter <= 252 {
                        let mat = if z <= 2 && gx.abs() + gy.abs() <= 4 {
                            rows.palm_bark
                        } else if z >= lh - 3 && ((hash3(s, [gy, gx, z + 7]) & 3) != 0) {
                            rows.frond_sun
                        } else if z <= lh / 3 && ((hash3(s, [gx, gy, z + 3]) & 1) == 0) {
                            rows.frond_shade
                        } else {
                            rows.scrub
                        };
                        let cell_idx = (half_w + gx) as usize
                            + dim_xy * ((half_w + gy) as usize + dim_xy * (z as usize));
                        cells[cell_idx] = Some(mat);
                    }
                }
            }
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    // Embedded `anchor[2] = 2` (20 cm into dry sand at `top >= 6`) so zero bases float on beach
    // slopes while keeping `plo[2] >= 4 > SEA_LEVEL_Z`.
    Item::new(Arc::new(prefab), [half_w, half_w, 2], 3).with_far(MipRule::AnySolid)
}
