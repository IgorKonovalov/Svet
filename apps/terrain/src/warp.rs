//! Domain warp: two gradient noises offset a column before a height function reads it, and the
//! chain rule carries the height's gradient back through the offset.

use svet_world::noise::GradientNoise;

use crate::fbm::Height2;

/// The second noise's seed salt, so the two offsets are independent.
const SALT_Y: u64 = 0x5A17_0000_0000_0001;

/// A warp of up to `amount` voxels a column, along noise of `1 << cell_log2` voxel cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Warp {
    /// The offsets' seed.
    pub seed: u64,
    /// The offsets' noise cell, `1 << cell_log2` voxels.
    pub cell_log2: u32,
    /// The largest offset on either axis, voxels.
    pub amount: i32,
}

impl Warp {
    /// Column `p` moved by the two noises, and the move's Jacobian, Q16: `jacobian[i][j]` is
    /// `d(warped_i)/d(p_j)`. The offset is floored to a whole voxel, so the warped field steps
    /// by at most its slope at the voxel scale; the Jacobian is the unfloored offset's.
    pub fn warp2(&self, p: [i32; 2]) -> ([i32; 2], [[i64; 2]; 2]) {
        let n = [self.seed, self.seed ^ SALT_Y]
            .map(|s| GradientNoise::new(s, self.cell_log2).sample2(p));
        let a = i64::from(self.amount);
        // |value| <= 32768, so the offset stays within `amount`.
        let q =
            std::array::from_fn(|i| p[i].wrapping_add(((i64::from(n[i].value) * a) >> 15) as i32));
        let jacobian = std::array::from_fn(|i| {
            std::array::from_fn(|j| i64::from(i == j) * (1 << 16) + ((n[i].grad[j] * a) >> 15))
        });
        (q, jacobian)
    }

    /// `height` read at the warped column, its gradient carried back to `p` by the Jacobian's
    /// transpose.
    pub fn height(&self, p: [i32; 2], height: impl Fn([i32; 2]) -> Height2) -> Height2 {
        let (q, j) = self.warp2(p);
        let h = height(q);
        Height2 {
            height: h.height,
            grad: std::array::from_fn(|k| (h.grad[0] * j[0][k] + h.grad[1] * j[1][k]) >> 16),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_warp_stays_within_its_amount_and_carries_its_jacobian() {
        let w = Warp {
            seed: 9,
            cell_log2: 7,
            amount: 40,
        };
        for k in 0..4096 {
            let p = [(k % 64) * 13 - 400, (k / 64) * 11 - 300];
            let (q, j) = w.warp2(p);
            assert!(
                (q[0] - p[0]).abs() <= 40 && (q[1] - p[1]).abs() <= 40,
                "{p:?} -> {q:?}"
            );
            // The offset's central difference over +-4, against the Jacobian (Q16), within
            // the offset's whole-voxel floor (2 / 8 of a voxel) and the noise's truncation.
            for (axis, step) in [[4, 0], [0, 4]].into_iter().enumerate() {
                let a = w.warp2([p[0] + step[0], p[1] + step[1]]).0;
                let b = w.warp2([p[0] - step[0], p[1] - step[1]]).0;
                for i in 0..2 {
                    let cd = i64::from(a[i] - b[i]) << 13;
                    assert!((j[i][axis] - cd).abs() <= 1 << 15, "{p:?} d{i}/d{axis}");
                }
            }
        }
    }
}
