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
            Shape::Sphere { c, r } => self.mask_sphere(c.0, r, bmin, words),
            Shape::Box_ { min, max } => self.mask_box(min.0, max.0, bmin, words),
            Shape::Capsule { a, b, r } => self.mask_capsule(a.0, b.0, r, bmin, words),
        }
    }

    fn mask_sphere(&self, c: [i64; 3], r: i64, bmin: [i64; 3], words: &mut [u64; 8]) {
        let r_mid = r - FIXED_ONE;
        let r_mid2 = r_mid * r_mid;
        let r_in = r - i64::from(self.max_inset) * FIXED_ONE;
        let r_in2 = r_in * r_in;
        for (lz, word) in words.iter_mut().enumerate() {
            let mut bits = *word;
            if bits == 0 {
                continue;
            }
            let gz = bmin[2] + lz as i64;
            let dz = center(gz) - c[2];
            let dz2 = dz * dz;
            let mut keep = bits;
            while bits != 0 {
                let bit = bits.trailing_zeros();
                bits &= bits - 1;
                let lx = i64::from(bit & 7);
                let ly = i64::from(bit >> 3);
                let gx = bmin[0] + lx;
                let gy = bmin[1] + ly;
                let dx = center(gx) - c[0];
                let dy = center(gy) - c[1];
                let d2 = dx * dx + dy * dy + dz2;
                if d2 <= r_in2 {
                    continue;
                }
                let inset = block_inset(self.seed, self.max_inset, gx, gy, gz);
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
    h ^= (cx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= (cy as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= (cz as u64).wrapping_mul(0x94d0_49bb_1331_11eb);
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
