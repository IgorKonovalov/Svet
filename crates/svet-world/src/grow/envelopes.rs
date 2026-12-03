//! Envelopes for large crowns: [`Revolved`] (a solid of revolution from a radius table),
//! [`Union`] (any of its parts) and [`Shell`] (an envelope less a scaled copy of itself).
//! Every test is an integer comparison in `i128`.

use super::{Envelope, rel};
use crate::fixed::{FIXED_HALF, FIXED_ONE, Fixed3};

/// A solid of revolution about the vertical axis through voxel `base`'s centre: from that
/// centre up `height` voxels, its radius at height `z` the table `radii` read at
/// `z * (n - 1) / height` and interpolated linearly between entries (`n` the table's length,
/// the entries at even steps from the base to the top). Tiers, columns, umbrellas and
/// teardrops are tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revolved {
    /// The voxel whose centre is the axis's foot.
    pub base: [i32; 3],
    /// From the base up, in voxels.
    pub height: u32,
    /// Radii in voxels, the first at the base and the last at the top; at least two.
    pub radii: Vec<u16>,
}

impl Revolved {
    /// The radius at fixed-point height `dz` over the base, times `h * FIXED_ONE` (`h` the
    /// height in fixed point): exact, so the caller compares without dividing.
    fn radius_scaled(&self, dz: i64) -> i128 {
        let h = i128::from(self.height) * i128::from(FIXED_ONE);
        let k = (self.radii.len() - 1) as i128;
        let num = i128::from(dz) * k;
        let seg = (num / h).min(k - 1).max(0);
        let rem = num - seg * h;
        let r0 = i128::from(self.radii[seg as usize]);
        let r1 = i128::from(self.radii[seg as usize + 1]);
        (r0 * (h - rem) + r1 * rem) * i128::from(FIXED_ONE)
    }
}

impl Envelope for Revolved {
    fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let r = i32::from(self.radii.iter().copied().max().unwrap_or(0));
        (
            [self.base[0] - r, self.base[1] - r, self.base[2]],
            [
                self.base[0] + r,
                self.base[1] + r,
                self.base[2] + self.height as i32,
            ],
        )
    }

    /// Over the base, under the top, and `|xy|^2 h^2 <= (r(z) h)^2`.
    fn contains(&self, p: Fixed3) -> bool {
        if self.radii.len() < 2 || self.height == 0 {
            return false;
        }
        let d = rel(p, self.base);
        let h = i64::from(self.height) * FIXED_ONE;
        if d[2] < 0 || d[2] > h {
            return false;
        }
        let xy = i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2);
        let r = self.radius_scaled(d[2]);
        xy * i128::from(h).pow(2) <= r * r
    }
}

/// Any of its parts: a lobed crown.
pub struct Union(pub Vec<Box<dyn Envelope>>);

impl Envelope for Union {
    fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for e in &self.0 {
            let (a, b) = e.bounds();
            for k in 0..3 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(b[k]);
            }
        }
        (lo, hi)
    }

    fn contains(&self, p: Fixed3) -> bool {
        self.0.iter().any(|e| e.contains(p))
    }
}

/// `outer` less its core: the copy of `outer` scaled by `core / 256` about the centre of
/// `outer`'s bounds. A point `p` lies in the core when `outer` holds `c + (p - c) 256 / core`
/// (rounded toward zero per axis), so the points of a crown sit in its outer shell. A `core`
/// of 0 is no core.
pub struct Shell<E> {
    /// The envelope.
    pub outer: E,
    /// The core's scale, in 256ths of `outer`; 0 is no core.
    pub core: u16,
}

impl<E: Envelope> Shell<E> {
    /// The centre of `outer`'s bounds in fixed point.
    fn centre(&self) -> [i64; 3] {
        let (lo, hi) = self.outer.bounds();
        [0, 1, 2].map(|k| (i64::from(lo[k]) + i64::from(hi[k])) * FIXED_ONE / 2 + FIXED_HALF)
    }
}

impl<E: Envelope> Envelope for Shell<E> {
    fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        self.outer.bounds()
    }

    fn contains(&self, p: Fixed3) -> bool {
        if !self.outer.contains(p) {
            return false;
        }
        if self.core == 0 {
            return true;
        }
        let c = self.centre();
        let q = [0, 1, 2].map(|k| {
            let d = i128::from(p.0[k] - c[k]) * 256 / i128::from(self.core);
            c[k] + d as i64
        });
        !self.outer.contains(Fixed3(q))
    }
}
