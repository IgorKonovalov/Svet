//! An erosion filter on a height and its gradient: branching gullies and ridges, each column
//! computed alone, integer throughout.
//!
//! Implemented from the published description in runevision's "Fast and Gorgeous Erosion
//! Filter" (March 2026); no code from it or its ports is used. Per octave, every cell of a square
//! lattice holds one pivot, jittered inside the cell. Each pivot carries stripes, a cosine wave
//! that varies along the contour, so its crests run downhill: alternating ridges and gullies, a
//! ridge through the pivot. A column blends the stripes of the pivots around it, weighted by a
//! falloff with distance. The stripes fade out where the ground is flat. An octave's slope is
//! added to the slope the next, finer octave reads, so the finer gullies branch off the coarser
//! ones at an angle.
//!
//! The choices the description leaves open, as made here:
//! - A pivot lies in the central half of its cell on each axis. The falloff is
//!   `(R^2 - d^2)^3` with `R` 1.25 cells (`R^2 - d^2` floored to 1/4096 of a cell squared), so the 3 x 3 cells around a column hold every pivot
//!   that reaches it, its own cell's pivot always does, and the weight has two continuous
//!   derivatives. The stripes' wavelength is one cell.
//! - The stripes' direction and the fade are read once a pivot, at the pivot: from the base
//!   slope there plus the slope of the octaves before. Constant over a pivot's reach, they make
//!   the returned gradient the exact derivative of the returned change.
//! - The fade is `1 - (1 - s)^2` of the slope `s` over [`Erosion::full_slope`], clamped to 1,
//!   toward a zero change.
//! - The cosine is a Taylor polynomial on a quarter period, Q30.

use std::borrow::BorrowMut;
use std::collections::HashMap;

use svet_world::hash::hash3;

use crate::fbm::Height2;

const ONE: i64 = 1 << 16;

/// One octave of the filter: its pivot lattice and the height of its stripes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErosionOctave {
    /// `1 << cell_log2` voxels between pivots, and the stripes' wavelength; in `2..=14`.
    pub cell_log2: u32,
    /// The stripes' half-height, voxels: the octave changes a column by at most this.
    pub amplitude: i64,
}

/// The filter's parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Erosion {
    /// The pivots' seed.
    pub seed: u64,
    /// The octaves, coarse to fine.
    pub octaves: Vec<ErosionOctave>,
    /// The slope at which the stripes stand at their full height, Q16 voxels per voxel.
    pub full_slope: i64,
}

impl Erosion {
    /// The filter for the fly-through's hills at `strength` 1, 2 or 3: pivots every 256 and
    /// 128 voxels, stripes of 0.8 and 0.4 m times the strength, full height from a
    /// slope of 1 in 4.
    ///
    /// # Panics
    /// If `strength` is outside `1..=3`.
    pub fn hills(seed: u64, strength: i64) -> Self {
        assert!(
            (1..=3).contains(&strength),
            "Erosion::hills: strength in 1..=3"
        );
        let octaves = [(8, 8), (7, 4)]
            .map(|(cell_log2, a)| ErosionOctave {
                cell_log2,
                amplitude: a * strength,
            })
            .to_vec();
        Self {
            seed: seed ^ 0xE205_1000_0000_0000,
            octaves,
            full_slope: ONE / 4,
        }
    }

    /// The largest change the filter makes to any column, Q16 voxels: the sum of its octaves'
    /// amplitudes.
    pub fn max_delta(&self) -> i64 {
        self.octaves.iter().map(|o| o.amplitude << 16).sum()
    }

    /// The filter over the height function `base`, with an empty store of pivots.
    ///
    /// # Panics
    /// If an octave's `cell_log2` is outside `2..=14`.
    pub fn over<F: Fn([i32; 2]) -> Height2>(&self, base: F) -> Eroder<'_, F> {
        self.over_with(base, Pivots::default())
    }

    /// The filter over `base`, its pivots kept in `pivots` (owned, or a `&mut` that outlives
    /// the eroder). A store must only ever see one filter over one base: a pivot is a function
    /// of both, and the store does not know them.
    ///
    /// # Panics
    /// If an octave's `cell_log2` is outside `2..=14`.
    pub fn over_with<F: Fn([i32; 2]) -> Height2, P: BorrowMut<Pivots>>(
        &self,
        base: F,
        pivots: P,
    ) -> Eroder<'_, F, P> {
        for o in &self.octaves {
            assert!(
                (2..=14).contains(&o.cell_log2),
                "Erosion: cell_log2 in 2..=14"
            );
        }
        Eroder {
            erosion: self,
            base,
            pivots,
        }
    }
}

/// The pivots an [`Eroder`] has computed: a map by octave and cell, and per octave the 3 x 3
/// around the last column's cell, so a run of columns in one cell (a chunk's, in every octave)
/// fetches them once. A pivot is a pure function of the filter, the base and its cell, so a
/// store only saves work.
#[derive(Clone, Debug, Default)]
pub struct Pivots {
    map: HashMap<(usize, [i32; 2]), Pivot>,
    held: Vec<Option<([i32; 2], [Pivot; 9])>>,
}

impl Pivots {
    /// The pivots in the map.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether the map holds no pivot.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Forgets every pivot.
    pub fn clear(&mut self) {
        self.map.clear();
        self.held.clear();
    }
}

/// A pivot, as its stripes need it.
#[derive(Clone, Copy, Debug)]
struct Pivot {
    /// Its column.
    at: [i64; 2],
    /// The unit contour direction (across the downhill one), Q16.
    dir: [i64; 2],
    /// The fade, Q16 in `0..=ONE`.
    fade: i64,
}

/// The filter applied over one height function. Pivots are kept in a [`Pivots`] store as they
/// are read, so a run of nearby columns (a chunk, an image) computes each pivot once.
pub struct Eroder<'a, F, P = Pivots> {
    erosion: &'a Erosion,
    base: F,
    pivots: P,
}

impl<F: Fn([i32; 2]) -> Height2, P: BorrowMut<Pivots>> Eroder<'_, F, P> {
    /// The filter's change at column `p`: Q16 voxels, and its gradient, Q16 voxels per voxel.
    pub fn delta(&mut self, p: [i32; 2]) -> Height2 {
        self.delta_below(self.erosion.octaves.len(), p)
    }

    /// The base height at `p` with the filter's change added.
    pub fn eroded(&mut self, p: [i32; 2]) -> Height2 {
        let (b, d) = ((self.base)(p), self.delta(p));
        Height2 {
            height: b.height + d.height,
            grad: [b.grad[0] + d.grad[0], b.grad[1] + d.grad[1]],
        }
    }

    /// The change of the octaves before `k`.
    fn delta_below(&mut self, k: usize, p: [i32; 2]) -> Height2 {
        let mut sum = Height2 {
            height: 0,
            grad: [0; 2],
        };
        for j in 0..k {
            let d = self.octave(j, p);
            sum.height += d.height;
            sum.grad[0] += d.grad[0];
            sum.grad[1] += d.grad[1];
        }
        sum
    }

    /// The pivot of octave `k`'s cell `cell`, from the cache or computed.
    fn pivot(&mut self, k: usize, cell: [i32; 2]) -> Pivot {
        if let Some(p) = self.pivots.borrow().map.get(&(k, cell)) {
            return *p;
        }
        let s = self.erosion.octaves[k].cell_log2;
        let h = hash3(self.erosion.seed, [cell[0], cell[1], k as i32]);
        // A quarter cell plus up to half a cell, on each axis.
        let jitter = |bits: u64| (1i64 << (s - 2)) + (((bits & 0xFFFF) as i64) << (s - 1) >> 16);
        let at = [
            (i64::from(cell[0]) << s) + jitter(h),
            (i64::from(cell[1]) << s) + jitter(h >> 16),
        ];
        let q = at.map(|v| v as i32);
        let below = self.delta_below(k, q);
        let base = (self.base)(q);
        let g = [base.grad[0] + below.grad[0], base.grad[1] + below.grad[1]];
        let len = (g[0] * g[0] + g[1] * g[1]).isqrt();
        let pivot = if len == 0 {
            Pivot {
                at,
                dir: [0; 2],
                fade: 0,
            }
        } else {
            let s = ((len << 16) / self.erosion.full_slope).min(ONE);
            Pivot {
                at,
                dir: [(-g[1] << 16) / len, (g[0] << 16) / len],
                fade: ONE - (((ONE - s) * (ONE - s)) >> 16),
            }
        };
        self.pivots.borrow_mut().map.insert((k, cell), pivot);
        pivot
    }

    /// The 3 x 3 pivots around octave `k`'s cell `cell`, row by row from its lower corner.
    fn near(&mut self, k: usize, cell: [i32; 2]) -> [Pivot; 9] {
        if let Some(Some((c, near))) = self.pivots.borrow().held.get(k)
            && *c == cell
        {
            return *near;
        }
        let mut near = [Pivot {
            at: [0; 2],
            dir: [0; 2],
            fade: 0,
        }; 9];
        for (n, pv) in (0i32..).zip(near.iter_mut()) {
            *pv = self.pivot(k, [cell[0] + n % 3 - 1, cell[1] + n / 3 - 1]);
        }
        let held = &mut self.pivots.borrow_mut().held;
        if held.len() <= k {
            held.resize(k + 1, None);
        }
        held[k] = Some((cell, near));
        near
    }

    /// Octave `k`'s change at `p`: the falloff-weighted mean of its pivots' faded stripes, times
    /// its amplitude, and that mean's exact gradient by the quotient rule.
    fn octave(&mut self, k: usize, p: [i32; 2]) -> Height2 {
        let o = self.erosion.octaves[k];
        let s = o.cell_log2;
        // R^2 = (5/4 cell)^2, exact since the cell is at least 4.
        let r2 = (25i64 << (2 * s)) >> 4;
        let cell = [p[0] >> s, p[1] >> s];
        let (mut w_sum, mut v_sum) = (0i64, 0i64);
        let (mut w_grad, mut v_grad) = ([0i64; 2], [0i64; 2]);
        for pv in self.near(k, cell) {
            let d = [i64::from(p[0]) - pv.at[0], i64::from(p[1]) - pv.at[1]];
            let e = r2 - (d[0] * d[0] + d[1] * d[1]);
            if e <= 0 {
                continue;
            }
            // The weight e'^3, `e'` the reach in units of cell^2 / 4096 (at most 6,400, so
            // `e'^3` is under 2^38 and every sum below fits `i64`), and its gradient
            // `-6 e'^2 d 4096 / cell^2`, unfloored.
            let e = (e << 12) >> (2 * s);
            let w = e * e * e;
            // The phase along the contour, Q16 wavelengths.
            let u = d[0] * pv.dir[0] + d[1] * pv.dir[1];
            let (cos, slope) = wave((u >> s).rem_euclid(ONE));
            let v = (pv.fade * cos) >> 16;
            // d(v)/dp: the fade times the wave's slope per wavelength, along dir, per voxel.
            let vs = (pv.fade * slope) >> 16;
            for i in 0..2 {
                let wg = ((-6 * e * e * d[i]) << 12) >> (2 * s);
                w_grad[i] += wg;
                v_grad[i] += wg * v + ((w * ((vs * pv.dir[i]) >> 16)) >> s);
            }
            w_sum += w;
            v_sum += w * v;
        }
        // The pivot of p's own cell always reaches it, so w_sum > 0.
        let mean = v_sum.div_euclid(w_sum);
        let grad: [i64; 2] =
            std::array::from_fn(|i| (v_grad[i] - mean * w_grad[i]).div_euclid(w_sum));
        Height2 {
            height: o.amplitude * mean,
            grad: grad.map(|g| o.amplitude * g),
        }
    }
}

/// `2 pi` in Q14.
const TWO_PI_Q14: i64 = 102_944;
/// 1 in Q30.
const ONE_Q30: i64 = 1 << 30;

/// The cosine of the phase `t` (Q16 wavelengths in `0..ONE`) and its slope per wavelength,
/// `-2 pi sin`, both Q16. Folded onto a quarter period and evaluated as Taylor polynomials
/// through `z^10` and `z^11`, whose error there is under `5e-7`.
fn wave(t: i64) -> (i64, i64) {
    // cos is even about 0 and 1/2 wavelengths, sin odd: fold to [0, 1/4].
    let (x, sin_sign) = if t <= ONE / 2 { (t, 1) } else { (ONE - t, -1) };
    let (y, cos_sign) = if x <= ONE / 4 {
        (x, 1)
    } else {
        (ONE / 2 - x, -1)
    };
    let z = y * TWO_PI_Q14; // Q30 radians, at most pi / 2
    let w = (z * z) >> 30;
    let horner = |divisors: [i64; 5]| {
        divisors
            .iter()
            .fold(ONE_Q30, |acc, &d| ONE_Q30 - ((w * acc) >> 30) / d)
    };
    let cos = horner([90, 56, 30, 12, 2]);
    let sin = (z * horner([110, 72, 42, 20, 6])) >> 30;
    (
        cos_sign * (cos >> 14),
        -sin_sign * ((sin * TWO_PI_Q14) >> 28),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wave_is_a_cosine() {
        for t in (0..ONE).step_by(97) {
            let a = t as f64 / ONE as f64 * std::f64::consts::TAU;
            let (c, s) = wave(t);
            assert!((c as f64 / ONE as f64 - a.cos()).abs() < 1e-4, "cos at {t}");
            let want = -std::f64::consts::TAU * a.sin();
            assert!((s as f64 / ONE as f64 - want).abs() < 1e-3, "slope at {t}");
        }
    }
}
