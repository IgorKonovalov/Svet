//! Deterministic staggered running-bond masonry teeth for ragged boundary edits
//! (Plan 0194 Phase 1).
//!
//! When [`EditOp::ragged_seed`](super::EditOp::ragged_seed) is non-zero, voxels strictly inside
//! the inner core (`d <= r - max_inset`) stay untouched at zero per-voxel cost while voxels in
//! the outer `1..=2`-voxel boundary annulus are filtered against a staggered `2`-voxel-course
//! spatial hash. Every masked voxel is a strict subset of the analytic [`Shape`], so bounds,
//! residency and planar bitmask tallies stay exact.

use crate::fixed::{FIXED_ONE, Fixed3, center};
use crate::hash::mix64;
use crate::shape::{Coverage, Shape, segment_dist2};

const RAGGED_SALT: u64 = 0x5241_4747_4544_0001;
const HASH_X: u64 = 0x9e37_79b9_7f4a_7c15;
const HASH_Y: u64 = 0xbf58_476d_1ce4_e5b9;
const HASH_Z: u64 = 0x94d0_49bb_1331_11eb;

#[inline]
fn inset_from_hash(h: u64, max_inset: u8) -> u8 {
    let b = (mix64(h) & 15) as u8;
    if max_inset <= 1 {
        u8::from(b >= 8)
    } else if b < 6 {
        0
    } else if b < 11 {
        1
    } else {
        2
    }
}

/// Branchless bitmasks `(keep0, keep1)` across brick-local `x in 0..8` for one staggered
/// `(cy, cz)` row: bits in `keep0` have `block_inset == 0`, bits in `keep1` have
/// `block_inset == 1` (random hash outcomes never branch).
#[inline]
fn row_insets(h_y: u64, cx0: i64, odd: bool, max_inset: u8) -> (u8, u8) {
    let (lut0, lut1): (u16, u16) = if max_inset <= 1 {
        (0x00ff, 0xff00)
    } else {
        (0x003f, 0x07c0)
    };
    let (mut keep0, mut keep1) = (0u8, 0u8);
    let mut step = |i: i64, m: u8| {
        let b = (mix64(h_y ^ ((cx0 + i) as u64).wrapping_mul(HASH_X)) & 15) as u32;
        keep0 |= m & 0u8.wrapping_sub(((lut0 >> b) & 1) as u8);
        keep1 |= m & 0u8.wrapping_sub(((lut1 >> b) & 1) as u8);
    };
    if odd {
        step(0, 0x01);
        step(1, 0x06);
        step(2, 0x18);
        step(3, 0x60);
        step(4, 0x80);
    } else {
        step(0, 0x03);
        step(1, 0x0c);
        step(2, 0x30);
        step(3, 0xc0);
    }
    (keep0, keep1)
}

/// Bitmask of `lx in 0..8` whose squared `x` distance `dx2[lx] <= rem`.
#[inline]
fn dx2_le_mask(dx2: &[i64; 8], rem: i64) -> u8 {
    let mut m = 0u8;
    for (lx, &d) in dx2.iter().enumerate() {
        m |= u8::from(d <= rem) << lx;
    }
    m
}

/// Precomputed boundary-annulus mask parameters for one ragged [`EditOp`](super::EditOp).
#[derive(Clone, Copy)]
pub(super) struct RaggedMask {
    shape: Shape,
    inner: Shape,
    seed: u32,
    max_inset: u8,
}

impl RaggedMask {
    /// Builds a ragged mask when `seed != 0` and `shape` is wide enough to host at least a
    /// `1`-voxel boundary tooth band; returns `None` otherwise so smooth or tiny edits pay
    /// zero overhead.
    pub(super) fn new(shape: Shape, seed: u32) -> Option<Self> {
        if seed == 0 {
            return None;
        }
        let max_inset: u8 = match shape {
            Shape::Sphere { r, .. } | Shape::Capsule { r, .. } => {
                if r >= 3 * FIXED_ONE {
                    2
                } else if r >= 2 * FIXED_ONE {
                    1
                } else {
                    0
                }
            }
            Shape::Box_ { min, max } => {
                let min_span = (0..3).map(|k| max.0[k] - min.0[k]).min().unwrap_or(0);
                if min_span >= 6 * FIXED_ONE {
                    2
                } else if min_span >= 4 * FIXED_ONE {
                    1
                } else {
                    0
                }
            }
        };
        if max_inset == 0 {
            return None;
        }
        let band = i64::from(max_inset) * FIXED_ONE;
        let inner = match shape {
            Shape::Sphere { c, r } => Shape::Sphere { c, r: r - band },
            Shape::Box_ { min, max } => Shape::Box_ {
                min: Fixed3(min.0.map(|v| v + band)),
                max: Fixed3(max.0.map(|v| v - band)),
            },
            Shape::Capsule { a, b, r } => Shape::Capsule { a, b, r: r - band },
        };
        Some(Self {
            shape,
            inner,
            seed,
            max_inset,
        })
    }

    /// True when every voxel centre in `elo..=ehi` lies inside the inner core (no voxel in the
    /// brick lies in the ragged boundary band).
    #[inline]
    pub(super) fn brick_inside(&self, elo: [i64; 3], ehi: [i64; 3]) -> bool {
        self.inner.coverage(elo.map(center), ehi.map(center)) == Coverage::Inside
    }

    /// Clears bits in `words` that belong to protruding staggered masonry teeth in the outer
    /// `1..=2`-voxel boundary annulus of `self.shape`.
    pub(super) fn mask_brick(
        &self,
        bmin: [i64; 3],
        elo: [i64; 3],
        ehi: [i64; 3],
        words: &mut [u64; 8],
    ) {
        if self.brick_inside(elo, ehi) {
            return;
        }
        match self.shape {
            Shape::Sphere { c, r } => self.mask_sphere(c.0, r, bmin, elo, ehi, words),
            Shape::Box_ { min, max } => self.mask_box(min.0, max.0, bmin, words),
            Shape::Capsule { a, b, r } => self.mask_capsule(a.0, b.0, r, bmin, words),
        }
    }

    fn mask_sphere(
        &self,
        c: [i64; 3],
        r: i64,
        bmin: [i64; 3],
        _elo: [i64; 3],
        _ehi: [i64; 3],
        words: &mut [u64; 8],
    ) {
        let r_mid = r - FIXED_ONE;
        let r_mid2 = r_mid * r_mid;
        let r_in = r - i64::from(self.max_inset) * FIXED_ONE;
        let r_in2 = r_in * r_in;
        let dx0 = center(bmin[0]) - c[0];
        let dx7 = dx0 + 7 * FIXED_ONE;
        let max_dx2 = dx0.abs().max(dx7.abs()).pow(2);
        let dx2_arr = std::array::from_fn::<_, 8, _>(|lx| {
            let dx = dx0 + lx as i64 * FIXED_ONE;
            dx * dx
        });
        let base_seed = u64::from(self.seed) ^ RAGGED_SALT;
        // Cache `(keep0, keep1)` row bitmasks per `(cz, cy)` staggered block row (at most 5
        // rows per `cz` slice) so 2x2x2-grouped voxels reuse one branchless hash pass.
        let mut cached_cz = i64::MIN;
        let mut h_z = 0u64;
        let mut stagger = 0i64;
        let mut odd_x = false;
        let mut cx0 = 0i64;
        let mut cy0 = 0i64;
        let mut cached_rows = 0u8;
        let mut row_masks = [(0u8, 0u8); 5];

        for (lz, word) in words.iter_mut().enumerate() {
            let w = *word;
            if w == 0 {
                continue;
            }
            let gz = bmin[2] + lz as i64;
            let dz = center(gz) - c[2];
            let dz2 = dz * dz;
            let rem_in_z = r_in2 - dz2;
            let rem_mid_z = r_mid2 - dz2;
            let cz = gz >> 1;
            if cz != cached_cz {
                cached_cz = cz;
                stagger = cz & 1;
                odd_x = ((bmin[0] + stagger) & 1) != 0;
                cx0 = (bmin[0] + stagger) >> 1;
                cy0 = (bmin[1] + stagger) >> 1;
                h_z = base_seed ^ (cz as u64).wrapping_mul(HASH_Z);
                cached_rows = 0;
            }
            let mut keep_word = w;
            for ly in 0..8usize {
                let row = ((w >> (ly * 8)) & 0xff) as u8;
                if row == 0 {
                    continue;
                }
                let gy = bmin[1] + ly as i64;
                let dy = center(gy) - c[1];
                let dy2 = dy * dy;
                let rem_in = rem_in_z - dy2;
                if max_dx2 <= rem_in {
                    continue;
                }
                let inner_row = if rem_in < 0 {
                    0
                } else {
                    dx2_le_mask(&dx2_arr, rem_in)
                };
                let annulus = row & !inner_row;
                if annulus == 0 {
                    continue;
                }
                let cy = (gy + stagger) >> 1;
                let iy = (cy - cy0) as usize;
                if (cached_rows >> iy) & 1 == 0 {
                    let h_y = h_z ^ (cy as u64).wrapping_mul(HASH_Y);
                    row_masks[iy] = row_insets(h_y, cx0, odd_x, self.max_inset);
                    cached_rows |= 1 << iy;
                }
                let (keep0, keep1) = row_masks[iy];
                let keep_mid = if (annulus & keep1) != 0 {
                    let rem_mid = rem_mid_z - dy2;
                    if rem_mid < 0 {
                        0
                    } else {
                        keep1 & dx2_le_mask(&dx2_arr, rem_mid)
                    }
                } else {
                    0
                };
                let clear = annulus & !(keep0 | keep_mid);
                if clear != 0 {
                    keep_word &= !(u64::from(clear) << (ly * 8));
                }
            }
            *word = keep_word;
        }
    }

    fn mask_box(&self, min: [i64; 3], max: [i64; 3], bmin: [i64; 3], words: &mut [u64; 8]) {
        let band = i64::from(self.max_inset) * FIXED_ONE;
        for (lz, word) in words.iter_mut().enumerate() {
            let mut bits = *word;
            if bits == 0 {
                continue;
            }
            let gz = bmin[2] + lz as i64;
            let cz = center(gz);
            let dz_face = (cz - min[2]).min(max[2] - 1 - cz);
            let mut keep = bits;
            while bits != 0 {
                let bit = bits.trailing_zeros();
                bits &= bits - 1;
                let gx = bmin[0] + i64::from(bit & 7);
                let gy = bmin[1] + i64::from(bit >> 3);
                let cx = center(gx);
                let cy = center(gy);
                let dx_face = (cx - min[0]).min(max[0] - 1 - cx);
                let dy_face = (cy - min[1]).min(max[1] - 1 - cy);
                let dist_face = dx_face.min(dy_face).min(dz_face);
                if dist_face >= band {
                    continue;
                }
                let inset = block_inset(self.seed, self.max_inset, gx, gy, gz);
                if dist_face < i64::from(inset) * FIXED_ONE {
                    keep &= !(1u64 << bit);
                }
            }
            *word = keep;
        }
    }

    fn mask_capsule(&self, a: [i64; 3], b: [i64; 3], r: i64, bmin: [i64; 3], words: &mut [u64; 8]) {
        let r_mid = i128::from(r - FIXED_ONE);
        let r_mid2 = r_mid * r_mid;
        let r_in = i128::from(r - i64::from(self.max_inset) * FIXED_ONE);
        let r_in2 = r_in * r_in;
        for (lz, word) in words.iter_mut().enumerate() {
            let mut bits = *word;
            if bits == 0 {
                continue;
            }
            let gz = bmin[2] + lz as i64;
            let cz = center(gz);
            let mut keep = bits;
            while bits != 0 {
                let bit = bits.trailing_zeros();
                bits &= bits - 1;
                let gx = bmin[0] + i64::from(bit & 7);
                let gy = bmin[1] + i64::from(bit >> 3);
                let (num, den) = segment_dist2([center(gx), center(gy), cz], a, b);
                if num <= r_in2 * den {
                    continue;
                }
                let inset = block_inset(self.seed, self.max_inset, gx, gy, gz);
                let carved = match inset {
                    0 => true,
                    1 => num <= r_mid2 * den,
                    _ => false,
                };
                if !carved {
                    keep &= !(1u64 << bit);
                }
            }
            *word = keep;
        }
    }
}

/// Deterministic staggered running-bond masonry tooth inset (`0..=max_inset` voxels) for world
/// voxel `(gx, gy, gz)`. Courses are `2` voxels tall along `z`, staggered by `1` voxel along
/// `x` and `y` on odd courses so vertical and horizontal breach rims step in crisp `2`-voxel
/// ashlar blocks.
#[inline]
pub(super) fn block_inset(seed: u32, max_inset: u8, gx: i64, gy: i64, gz: i64) -> u8 {
    let cz = gz >> 1;
    let stagger = cz & 1;
    let cx = (gx + stagger) >> 1;
    let cy = (gy + stagger) >> 1;
    let mut h = u64::from(seed) ^ RAGGED_SALT;
    h ^= (cx as u64).wrapping_mul(HASH_X);
    h ^= (cy as u64).wrapping_mul(HASH_Y);
    h ^= (cz as u64).wrapping_mul(HASH_Z);
    inset_from_hash(h, max_inset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask_sphere_scalar(
        seed: u32,
        max_inset: u8,
        c: [i64; 3],
        r: i64,
        bmin: [i64; 3],
        words: &mut [u64; 8],
    ) {
        let r_mid = r - FIXED_ONE;
        let r_mid2 = r_mid * r_mid;
        let r_in = r - i64::from(max_inset) * FIXED_ONE;
        let r_in2 = r_in * r_in;
        for (lz, word) in words.iter_mut().enumerate() {
            let mut bits = *word;
            let gz = bmin[2] + lz as i64;
            let dz = center(gz) - c[2];
            let dz2 = dz * dz;
            let mut keep = bits;
            while bits != 0 {
                let bit = bits.trailing_zeros();
                bits &= bits - 1;
                let gx = bmin[0] + i64::from(bit & 7);
                let gy = bmin[1] + i64::from(bit >> 3);
                let dx = center(gx) - c[0];
                let dy = center(gy) - c[1];
                let d2 = dx * dx + dy * dy + dz2;
                if d2 <= r_in2 {
                    continue;
                }
                let inset = block_inset(seed, max_inset, gx, gy, gz);
                let carved = match inset {
                    0 => true,
                    1 => d2 <= r_mid2,
                    _ => false,
                };
                if !carved {
                    keep &= !(1u64 << bit);
                }
            }
            *word = keep;
        }
    }

    #[test]
    fn fast_mask_sphere_matches_scalar_reference_bit_for_bit() {
        for &(seed, r, c) in &[
            (1u32, 2 * FIXED_ONE, [128i64, 128, 128]),
            (7, 3 * FIXED_ONE, [-300, 17, 511]),
            (
                42,
                10 * FIXED_ONE,
                [-100 * FIXED_ONE + 73, 50 * FIXED_ONE - 19, 128],
            ),
            (999, 10 * FIXED_ONE + 111, [0, -1, -255]),
        ] {
            let mask = RaggedMask::new(Shape::Sphere { c: Fixed3(c), r }, seed).unwrap();
            let lo = c.map(|v| (v - r).div_euclid(FIXED_ONE) - 1);
            let hi = c.map(|v| (v + r).div_euclid(FIXED_ONE) + 1);
            for bz in lo[2].div_euclid(8)..=hi[2].div_euclid(8) {
                for by in lo[1].div_euclid(8)..=hi[1].div_euclid(8) {
                    for bx in lo[0].div_euclid(8)..=hi[0].div_euclid(8) {
                        let bmin = [bx * 8, by * 8, bz * 8];
                        let mut initial = [0u64; 8];
                        let r2 = r * r;
                        for (lz, word) in initial.iter_mut().enumerate() {
                            let dz = center(bmin[2] + lz as i64) - c[2];
                            for ly in 0..8 {
                                let dy = center(bmin[1] + ly as i64) - c[1];
                                for lx in 0..8 {
                                    let dx = center(bmin[0] + lx as i64) - c[0];
                                    if dx * dx + dy * dy + dz * dz <= r2 {
                                        *word |= 1u64 << (lx + 8 * ly);
                                    }
                                }
                            }
                        }
                        let mut fast = initial;
                        let mut slow = initial;
                        let ehi = [bmin[0] + 7, bmin[1] + 7, bmin[2] + 7];
                        mask.mask_sphere(c, r, bmin, bmin, ehi, &mut fast);
                        mask_sphere_scalar(seed, mask.max_inset, c, r, bmin, &mut slow);
                        assert_eq!(fast, slow, "seed={seed} r={r} c={c:?} bmin={bmin:?}");
                    }
                }
            }
        }
    }
}
