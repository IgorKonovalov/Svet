//! Integer gradient noise with analytic derivatives (ADR-0102).
//!
//! [`GradientNoise`] is Perlin-style noise on a power-of-two lattice: every lattice point holds
//! a gradient picked by [`crate::hash::hash3`], a point's value blends the corners'
//! dot products with the quintic fade `6t^5 - 15t^4 + 10t^3`, and the same arithmetic gives
//! the exact gradient of that blend. Everything is integer, so a seed gives the same values and
//! gradients on every platform.
//!
//! **Units.** A value is in `-32767..=32767`, the units of [`crate::hash::ValueNoise`]. A
//! gradient is Q16 noise units per voxel. The fraction inside a cell is Q16, the gradient
//! table Q14, the corner dot products Q30, and the blends Q46 before the final scale.

use crate::hash::hash3;

/// The 16 lattice gradients, unit vectors at multiples of 22.5 degrees in Q14:
/// `16384 = 1`, `15137 = cos 22.5`, `11585 = cos 45`, `6270 = cos 67.5`, each rounded to the
/// nearest unit. The longest entry, `(15137, 6270)`, is `1.0000116` long.
const GRADIENTS_2D: [[i64; 2]; 16] = [
    [16384, 0],
    [15137, 6270],
    [11585, 11585],
    [6270, 15137],
    [0, 16384],
    [-6270, 15137],
    [-11585, 11585],
    [-15137, 6270],
    [-16384, 0],
    [-15137, -6270],
    [-11585, -11585],
    [-6270, -15137],
    [0, -16384],
    [6270, -15137],
    [11585, -11585],
    [15137, -6270],
];

/// Perlin's 12 cube-edge gradients in Q14, each `sqrt(2)` long: `(+-1, +-1, 0)` and its
/// rotations.
const GRADIENTS_3D: [[i64; 3]; 12] = [
    [16384, 16384, 0],
    [-16384, 16384, 0],
    [16384, -16384, 0],
    [-16384, -16384, 0],
    [16384, 0, 16384],
    [-16384, 0, 16384],
    [16384, 0, -16384],
    [-16384, 0, -16384],
    [0, 16384, 16384],
    [0, -16384, 16384],
    [0, 16384, -16384],
    [0, -16384, -16384],
];

/// One in Q16.
const ONE: i64 = 1 << 16;

/// The 2D noise's scale from the blend's units to noise units. With unit gradients and the
/// quintic fade the blend's magnitude is at most `sqrt(2) / 2`, reached at a cell's center
/// when all four gradients point at it, so `32767 / (sqrt(2) / 2) = 46339.5` maps that bound to
/// the value range. One less leaves room for the Q14 table's `1.0000116` and the fade's floor.
const SCALE_2D: i64 = 46_338;

/// The 3D noise's scale, as [`SCALE_2D`]. A corner's dot product is at most `sqrt(2)` times
/// its distance, and the fade-weighted mean of the eight distances is at most `sqrt(3) / 2`
/// anywhere in the cell (per axis `(1 - u) t^2 + u (1 - t)^2 <= 1/4` while `u = fade(t)` lies
/// between `t` and `1/2`), so the blend is at most `sqrt(6) / 2 = 1.2247` and
/// `32767 / 1.2247 = 26754.6`; one less for the fade's floor. The edge gradients are exact
/// in Q14. The bound is not reached, so the 3D range used is narrower than 2D's.
const SCALE_3D: i64 = 26_753;

/// A sample of 2D gradient noise: the value and its gradient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample2 {
    /// The value, in `-32767..=32767`.
    pub value: i32,
    /// `[d/dx, d/dy]` of the value, Q16 noise units per voxel.
    pub grad: [i64; 2],
}

/// A sample of 3D gradient noise: the value and its gradient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample3 {
    /// The value, in `-32767..=32767`.
    pub value: i32,
    /// `[d/dx, d/dy, d/dz]` of the value, Q16 noise units per voxel.
    pub grad: [i64; 3],
}

/// Gradient noise of `seed` with `1 << cell_log2` voxels between lattice points.
///
/// ```
/// use svet_world::noise::GradientNoise;
/// let n = GradientNoise::new(7, 5);
/// // Zero on every lattice point, whatever its gradient.
/// assert_eq!(n.sample2([64, -96]).value, 0);
/// let s = n.sample2([70, -90]);
/// assert_eq!(n.interpolate2(&n.corners2(n.cell_of2([70, -90])), [70, -90]), s);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GradientNoise {
    /// The seed of the lattice gradients.
    pub seed: u64,
    /// `cell == 1 << cell_log2` voxels between lattice points, in `1..=20`.
    pub cell_log2: u32,
}

impl GradientNoise {
    /// The bound on a 2D sample's gradient magnitude, in noise units per cell (a gradient in
    /// Q16 per voxel is at most `MAX_SLOPE * 65536 >> cell_log2` long).
    ///
    /// **Derivation.** In cell units `t` the blend is `n = (1 - v) a0 + v a1` with
    /// `a0 = (1 - u) d00 + u d10`, `a1 = (1 - u) d01 + u d11`, `u = fade(tx)`, `v = fade(ty)`
    /// and `dij` the dot product of corner `ij`'s gradient with the offset to it. Its gradient
    /// is `A + B`:
    /// - `A` is the bilinear blend of the four corner gradients, a convex combination of
    ///   vectors of length at most `1.0000116`, so `|A| <= 1.0000116`.
    /// - `B = (u' X, v' Y)`, `X = (1 - v)(d10 - d00) + v (d11 - d01)` and `Y` likewise along
    ///   `y`. `|d10 - d00|` is at most the sum of the two corners' distances, so `|X|` is at
    ///   most the `v`-blend of those sums on the two rows, and `|Y|` the same along `y`. The
    ///   fade's slope `u' = 30 t^2 (1 - t)^2` is at most `1.875`, at `t = 1/2`. Over the cell
    ///   the bound `sqrt((u' |X|)^2 + (v' |Y|)^2)` peaks at the center, where both distance
    ///   sums are `sqrt(2)` and it is `1.875 * sqrt(2) * sqrt(2) = 3.75` (a 401 x 401 scan
    ///   of the bound over the cell finds no larger value).
    ///
    /// So `|A + B| <= 4.75` cell units per cell, `4.75 * SCALE_2D = 220,106` noise units, and
    /// `SCALE_2D / 128` more covers the table's excess and the fixed-point floors: about 6.7x
    /// the value range, under `2^18`.
    pub const MAX_SLOPE: i64 = (19 * SCALE_2D + 3) / 4 + SCALE_2D / 128;

    /// Noise of `seed` with `1 << cell_log2` voxels between lattice points.
    ///
    /// # Panics
    /// If `cell_log2` is outside `1..=20`.
    pub const fn new(seed: u64, cell_log2: u32) -> Self {
        assert!(
            cell_log2 >= 1 && cell_log2 <= 20,
            "GradientNoise: cell_log2 must be in 1..=20"
        );
        Self { seed, cell_log2 }
    }

    /// The lattice cell holding column `p`.
    pub const fn cell_of2(&self, p: [i32; 2]) -> [i32; 2] {
        [p[0] >> self.cell_log2, p[1] >> self.cell_log2]
    }

    /// The gradient index (into the 16-direction table) of lattice point `c`.
    pub const fn lattice2(&self, c: [i32; 2]) -> u8 {
        (hash3(self.seed, [c[0], c[1], 0]) >> 60) as u8
    }

    /// The gradient indices of the four corners around `cell`, corner `i` at offset
    /// `(i & 1, i >> 1)`.
    pub fn corners2(&self, cell: [i32; 2]) -> [u8; 4] {
        std::array::from_fn(|i| {
            self.lattice2([
                cell[0].wrapping_add((i & 1) as i32),
                cell[1].wrapping_add((i >> 1) as i32),
            ])
        })
    }

    /// The value and gradient at column `p`.
    pub fn sample2(&self, p: [i32; 2]) -> Sample2 {
        self.interpolate2(&self.corners2(self.cell_of2(p)), p)
    }

    /// The sample at `p` from the corners of the cell holding it; equal to `sample2(p)`. Lets a
    /// caller evaluating many columns of one cell hash its corners once.
    pub fn interpolate2(&self, corners: &[u8; 4], p: [i32; 2]) -> Sample2 {
        let s = self.cell_log2;
        let mask = (1i64 << s) - 1;
        // The fraction inside the cell, Q16 in 0..65536.
        let t = p.map(|v| ((i64::from(v) & mask) << 16) >> s);
        let g = corners.map(|i| GRADIENTS_2D[usize::from(i & 15)]);
        // Corner i's dot product with the offset from it, Q30.
        let d: [i64; 4] = std::array::from_fn(|i| {
            let ox = t[0] - ONE * (i & 1) as i64;
            let oy = t[1] - ONE * (i >> 1) as i64;
            ox * g[i][0] + oy * g[i][1]
        });
        let (u, du) = (fade(t[0]), fade_slope(t[0]));
        let (v, dv) = (fade(t[1]), fade_slope(t[1]));
        let lerp = |a: i64, b: i64, w: i64| a * (ONE - w) + b * w;
        // The two rows blended along x, Q30.
        let a0 = lerp(d[0], d[1], u) >> 16;
        let a1 = lerp(d[2], d[3], u) >> 16;
        // The value, Q46.
        let n = lerp(a0, a1, v);
        // d(row)/dtx, Q30: the blended gradients' x plus the fade's slope times the step.
        let a0x = lerp(g[0][0], g[1][0], u) + ((du * (d[1] - d[0])) >> 16);
        let a1x = lerp(g[2][0], g[3][0], u) + ((du * (d[3] - d[2])) >> 16);
        let nx = lerp(a0x, a1x, v);
        // d/dty, Q46: the rows' y gradients blended, plus the fade's slope times a1 - a0.
        let ny = lerp(lerp(g[0][1], g[1][1], u), lerp(g[2][1], g[3][1], u), v) + dv * (a1 - a0);
        // Q46 to Q32 first, so the scale's product stays inside i64.
        let value = ((n >> 14) * SCALE_2D) >> 32;
        // Q32 per cell to Q16 per voxel.
        let per_voxel = |q46: i64| ((q46 >> 14) * SCALE_2D) >> (16 + s);
        Sample2 {
            value: value as i32,
            grad: [per_voxel(nx), per_voxel(ny)],
        }
    }

    /// The gradient index (into the 12 edge vectors) of lattice point `c`: the hash's high
    /// 32 bits scaled to `0..12`.
    const fn lattice3(&self, c: [i32; 3]) -> usize {
        (((hash3(self.seed, c) >> 32) * 12) >> 32) as usize
    }

    /// The value and gradient at voxel `p`. Corner `i` of the cell sits at offset
    /// `(i & 1, (i >> 1) & 1, i >> 2)`; the blend runs along x, then y, then z.
    pub fn sample3(&self, p: [i32; 3]) -> Sample3 {
        let s = self.cell_log2;
        let mask = (1i64 << s) - 1;
        let cell = p.map(|v| v >> s);
        let t = p.map(|v| ((i64::from(v) & mask) << 16) >> s);
        let off = |i: usize, k: usize| ((i >> k) & 1) as i64;
        let g: [[i64; 3]; 8] = std::array::from_fn(|i| {
            GRADIENTS_3D[self.lattice3(std::array::from_fn(|k| {
                cell[k].wrapping_add(off(i, k) as i32)
            }))]
        });
        // Corner i's dot product with the offset from it, Q30.
        let d: [i64; 8] =
            std::array::from_fn(|i| (0..3).map(|k| (t[k] - ONE * off(i, k)) * g[i][k]).sum());
        let f = t.map(fade);
        let df = t.map(fade_slope);
        // A Q30 blend of a and b by the Q16 weight w, back to Q30.
        let lerp = |a: i64, b: i64, w: i64| (a * (ONE - w) + b * w) >> 16;
        // The four x rows (row j at y = j & 1, z = j >> 1) and the two y planes, Q30, with
        // each one's partial derivatives per cell along x, y and z, Q30.
        let row = |j: usize| {
            let (a, b) = (2 * j, 2 * j + 1);
            let v = lerp(d[a], d[b], f[0]);
            let dx = lerp(g[a][0] << 16, g[b][0] << 16, f[0]) + ((df[0] * (d[b] - d[a])) >> 16);
            let dy = lerp(g[a][1] << 16, g[b][1] << 16, f[0]);
            let dz = lerp(g[a][2] << 16, g[b][2] << 16, f[0]);
            [v, dx, dy, dz]
        };
        let rows: [[i64; 4]; 4] = std::array::from_fn(row);
        let plane = |k: usize| {
            let (a, b) = (rows[2 * k], rows[2 * k + 1]);
            let mut q: [i64; 4] = std::array::from_fn(|c| lerp(a[c], b[c], f[1]));
            q[2] += (df[1] * (b[0] - a[0])) >> 16;
            q
        };
        let (p0, p1) = (plane(0), plane(1));
        let mut n: [i64; 4] = std::array::from_fn(|c| lerp(p0[c], p1[c], f[2]));
        n[3] += (df[2] * (p1[0] - p0[0])) >> 16;
        // Q30 to Q16 noise units, and Q30 per cell to Q16 per voxel.
        let value = (n[0] * SCALE_3D) >> 30;
        let per_voxel = |q30: i64| (q30 * SCALE_3D) >> (14 + s);
        Sample3 {
            value: value as i32,
            grad: [per_voxel(n[1]), per_voxel(n[2]), per_voxel(n[3])],
        }
    }
}

/// The quintic fade `t^3 (6t^2 - 15t + 10)` of a Q16 fraction, Q16. `t^3` is kept to Q32
/// (exact to `2^-32`) and the quadratic to Q16, so the product is within one unit of the
/// exact fade: shifting `t^2` to Q16 first would leave `t^3` a few units at small `t`, and the
/// fade steps of about ten units there would show as steps of several noise units in the value.
/// No intermediate exceeds `2^52`.
const fn fade(t: i64) -> i64 {
    let t2 = t * t; // Q32, at most 2^32
    let t3 = (t2 * t) >> 16; // Q32
    let quad = (6 * t2 - 15 * t * ONE + 10 * ONE * ONE) >> 16; // Q16, in 1..=10 units of 1
    (t3 * quad) >> 32
}

/// The fade's derivative `30 t^2 (1 - t)^2` of a Q16 fraction, Q16 (at most `1.875`). The
/// factor `t (1 - t)` is kept to Q24 so its square, Q48, stays under `2^45`.
const fn fade_slope(t: i64) -> i64 {
    let a = (t * (ONE - t)) >> 8; // Q24, at most 2^22
    (30 * a * a) >> 32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::{Fnv1a, SplitMix64, ValueNoise};

    #[test]
    fn gradient_noise_is_pinned() {
        let mut f = Fnv1a::default();
        for cell_log2 in [3, 10] {
            let n = GradientNoise::new(0x5EED, cell_log2);
            for x in -20..20 {
                for y in -20..20 {
                    let s = n.sample2([x, y]);
                    f.write(&s.value.to_le_bytes());
                    f.write(&s.grad[0].to_le_bytes());
                    f.write(&s.grad[1].to_le_bytes());
                }
            }
        }
        assert_eq!(f.finish(), 0xbe52_1983_5cab_0722);
    }

    #[test]
    fn the_gradient_is_the_derivative() {
        let n = GradientNoise::new(0x0123, 10);
        let mut rng = SplitMix64(0x0123_0001);
        for _ in 0..100_000 {
            let p = [0, 1].map(|_| rng.range(-1 << 22, 1 << 22) as i32);
            let s = n.sample2(p);
            for k in 0..2 {
                let at = |d: i32| {
                    let mut q = p;
                    q[k] += d;
                    i64::from(n.sample2(q).value)
                };
                // `8 * grad` against the difference over 8 voxels, both Q16: within one noise
                // unit per voxel.
                let diff = (at(4) - at(-4)) << 16;
                assert!(
                    (8 * s.grad[k] - diff).abs() <= 8 * ONE,
                    "at {p:?} axis {k}: grad {} against the difference {}",
                    s.grad[k],
                    diff / 8
                );
            }
        }
    }

    #[test]
    fn gradient_noise_3d_is_pinned() {
        let mut f = Fnv1a::default();
        for cell_log2 in [3, 10] {
            let n = GradientNoise::new(0x5EED, cell_log2);
            for x in -10..10 {
                for y in -10..10 {
                    for z in -10..10 {
                        let s = n.sample3([x, y, z]);
                        f.write(&s.value.to_le_bytes());
                        for g in s.grad {
                            f.write(&g.to_le_bytes());
                        }
                    }
                }
            }
        }
        assert_eq!(f.finish(), 0x0fdc_c279_1556_53fa);
    }

    #[test]
    fn the_3d_gradient_is_the_derivative() {
        let n = GradientNoise::new(0x0123, 10);
        let mut rng = SplitMix64(0x0123_0006);
        for _ in 0..100_000 {
            let p = [0, 1, 2].map(|_| rng.range(-1 << 22, 1 << 22) as i32);
            let s = n.sample3(p);
            assert!(s.value.abs() <= 32767, "value {} at {p:?}", s.value);
            for k in 0..3 {
                let at = |d: i32| {
                    let mut q = p;
                    q[k] += d;
                    i64::from(n.sample3(q).value)
                };
                // As the 2D test: `8 * grad` against the difference over 8 voxels, Q16.
                let diff = (at(4) - at(-4)) << 16;
                assert!(
                    (8 * s.grad[k] - diff).abs() <= 8 * ONE,
                    "at {p:?} axis {k}: grad {} against the difference {}",
                    s.grad[k],
                    diff / 8
                );
            }
        }
    }

    /// Along a line through `x = 0` at `CELL` across, the largest change between adjacent
    /// samples of `slope` straddling the lattice line `x = 0` (the pair `(-1, 0)`), and the
    /// largest change over the pairs whose stencils `x - 1 ..= x + 2` lie in one cell.
    fn across_and_inside(slope: impl Fn(i32) -> i64) -> (i64, i64) {
        const CELL: i32 = 1 << 11;
        let change = |x: i32| (slope(x + 1) - slope(x)).abs();
        let inside = (-CELL + 1..CELL - 2)
            .filter(|&x| x + 2 <= 0 || x > 0)
            .map(change)
            .max()
            .unwrap_or(0);
        (change(-1), inside)
    }

    /// 64 lines at cell `2^11`, half along x and half along y, each crossing a seeded lattice
    /// line; whether every line's change across stays within 2x its largest change inside,
    /// for the slope `slope(p, axis)` taken along the line.
    fn smooth_across_the_lattice(slope: impl Fn([i32; 2], usize) -> i64) -> bool {
        let mut rng = SplitMix64(0x0123_0003);
        (0..64).all(|line| {
            let axis = line % 2;
            let lattice = (rng.range(-512, 512) as i32) << 11;
            let other = rng.range(-1 << 20, 1 << 20) as i32;
            let at = |x: i32| {
                let mut p = [other; 2];
                p[axis] = lattice + x;
                p
            };
            let (across, inside) = across_and_inside(|x| slope(at(x), axis));
            across <= 2 * inside
        })
    }

    #[test]
    fn no_crease_at_the_lattice() {
        let n = GradientNoise::new(0x0123, 11);
        // Both components move along a line: the one along it, then the one across it.
        for axis_component in 0..2 {
            assert!(
                smooth_across_the_lattice(|p, axis| {
                    let k = if axis_component == 0 { axis } else { 1 - axis };
                    n.sample2(p).grad[k]
                }),
                "the gradient's component {axis_component} along the line creases at a lattice line"
            );
        }
        // The bite: value noise's central-difference slope is constant along an axis inside a
        // cell and jumps at the lattice line.
        let v = ValueNoise::new(0x0123, 11);
        assert!(
            !smooth_across_the_lattice(|p, axis| {
                let at = |d: i32| {
                    let mut q = [p[0], p[1], 0];
                    q[axis] += d;
                    v.sample(q)
                };
                at(1) - at(-1)
            }),
            "value noise's slope did not crease at any lattice line"
        );
    }

    #[test]
    fn the_value_and_slope_stay_in_bounds() {
        let n = GradientNoise::new(0x0123, 5);
        let mut rng = SplitMix64(0x0123_0004);
        let mut largest = 0;
        // Magnitude per cell, squared: |grad|^2 * cell^2 / 2^32 against MAX_SLOPE^2.
        let bound = i128::from(GradientNoise::MAX_SLOPE).pow(2) << 32;
        for _ in 0..1_000_000 {
            let p = [0, 1].map(|_| rng.range(-1 << 24, 1 << 24) as i32);
            let s = n.sample2(p);
            assert!(s.value.abs() <= 32767, "value {} at {p:?}", s.value);
            largest = largest.max(s.value.abs());
            let g2 = s.grad.map(|g| i128::from(g).pow(2));
            assert!(
                (g2[0] + g2[1]) << 10 <= bound,
                "gradient {:?} at {p:?} over MAX_SLOPE",
                s.grad
            );
        }
        assert!(largest >= 16384, "the largest value seen is {largest}");
    }

    /// Readings, run by hand: `--run-ignored only -E 'test(=noise::tests::reading::range_and_slope)'`.
    mod reading {
        use super::*;

        /// The largest `|value|` and gradient magnitude per cell over 10^6 seeded samples at
        /// cells `2^5` and `2^10`, against 32767 and `MAX_SLOPE`.
        #[test]
        #[ignore = "reading"]
        fn range_and_slope() {
            for cell_log2 in [5u32, 10] {
                let n = GradientNoise::new(0x0123, cell_log2);
                let mut rng = SplitMix64(0x0123_0005);
                let (mut value, mut slope2) = (0i32, 0i128);
                for _ in 0..1_000_000 {
                    let p = [0, 1].map(|_| rng.range(-1 << 24, 1 << 24) as i32);
                    let s = n.sample2(p);
                    value = value.max(s.value.abs());
                    let g2 = s.grad.map(|g| i128::from(g).pow(2));
                    slope2 = slope2.max(((g2[0] + g2[1]) << (2 * cell_log2)) >> 32);
                }
                println!(
                    "cell 2^{cell_log2}: largest |value| {value} of 32767, largest slope {} \
                     of MAX_SLOPE {} noise units per cell",
                    slope2.isqrt(),
                    GradientNoise::MAX_SLOPE
                );
                let value3 = (0..1_000_000)
                    .map(|_| {
                        let p = [0, 1, 2].map(|_| rng.range(-1 << 24, 1 << 24) as i32);
                        n.sample3(p).value.abs()
                    })
                    .max()
                    .unwrap_or(0);
                println!("cell 2^{cell_log2}, 3D: largest |value| {value3} of 32767");
            }
        }
    }
}
