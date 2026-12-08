//! A fixed-point remap through `(in, out)` knots (ADR-0102): piecewise linear or monotone
//! cubic, optionally repeating with a period and a rise, returning its slope with its value
//! and bounding its output over an input interval.
//!
//! **Arithmetic.** A segment is evaluated exactly in `i128` and floored once, so a curve
//! passes through its knots exactly, and every segment's integer values are monotone: both
//! kinds are monotone between adjacent knots (the cubic's tangents keep it so), and the floor
//! of a monotone function is monotone. [`Curve::range`] rests on that: an interval's extremes
//! lie at its ends or on a knot inside it.

/// How a curve joins its knots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    /// Straight segments; the slope jumps at a knot.
    Linear,
    /// A cubic Hermite through the knots with Fritsch-Carlson tangents: C1, and monotone on
    /// every segment, so it never overshoots its knots.
    Smooth,
}

/// Why a curve cannot be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveError {
    /// Fewer than two knots.
    TooFewKnots,
    /// Knot `k`'s input is not above knot `k - 1`'s.
    NotIncreasing(usize),
    /// The knots span [`Curve::MAX_SPAN`] inputs or more, or a repeating curve's period is
    /// not above the knots' span or is [`Curve::MAX_SPAN`] or more.
    Span,
}

impl std::fmt::Display for CurveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooFewKnots => write!(f, "a curve needs at least two knots"),
            Self::NotIncreasing(k) => write!(f, "knot {k}'s input is not above the last one's"),
            Self::Span => write!(
                f,
                "the knots must span under {} inputs, and a repeat's period must exceed their span",
                Curve::MAX_SPAN
            ),
        }
    }
}

impl std::error::Error for CurveError {}

/// A remap of `i32` inputs to `i32` outputs through knots.
///
/// Outside its knots a curve holds the end knots' outputs with slope zero, unless it repeats:
/// a repeating curve with `(period, rise)` satisfies `eval(x + period) = eval(x) + rise`
/// everywhere, joining its last knot to the first knot's image `(x0 + period, y0 + rise)`.
///
/// ```
/// use svet_world::curve::{Curve, CurveKind};
/// let c = Curve::new(vec![(0, 0), (10, 2), (14, 14)], CurveKind::Smooth, Some((16, 16)))?;
/// assert_eq!(c.eval(10).0, 2);
/// assert_eq!(c.eval(10 + 32).0, 2 + 32);
/// assert_eq!(c.range(0, 16), (0, 16));
/// # Ok::<(), svet_world::curve::CurveError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Curve {
    knots: Vec<(i32, i32)>,
    /// Each knot's tangent, Q16 output units per input unit (zero at a held end).
    tangents: Vec<i64>,
    kind: CurveKind,
    repeat: Option<(i32, i32)>,
}

/// One in Q16.
const ONE: i128 = 1 << 16;

/// A segment from `(x, y)` over `len` inputs, rising by `rise`, with Q16 end tangents `m`.
#[derive(Clone, Copy)]
struct Segment {
    x: i64,
    y: i64,
    len: i64,
    rise: i64,
    m: [i64; 2],
}

impl Curve {
    /// The bound on the knots' input span and on a period: segments under `2^24` keep the
    /// cubic's exact numerator under `2^126`.
    pub const MAX_SPAN: i64 = 1 << 24;

    /// A curve through `knots` (inputs strictly increasing), optionally repeating with
    /// `(period, rise)`; the period must exceed the knots' span.
    ///
    /// # Errors
    /// [`CurveError`] when the knots or the repeat are out of shape.
    pub fn new(
        knots: Vec<(i32, i32)>,
        kind: CurveKind,
        repeat: Option<(i32, i32)>,
    ) -> Result<Self, CurveError> {
        if knots.len() < 2 {
            return Err(CurveError::TooFewKnots);
        }
        if let Some(k) = (1..knots.len()).find(|&k| knots[k].0 <= knots[k - 1].0) {
            return Err(CurveError::NotIncreasing(k));
        }
        let span = i64::from(knots[knots.len() - 1].0) - i64::from(knots[0].0);
        let period_ok = repeat.is_none_or(|(p, _)| i64::from(p) > span);
        if span >= Self::MAX_SPAN
            || !period_ok
            || repeat.is_some_and(|(p, _)| i64::from(p) >= Self::MAX_SPAN)
        {
            return Err(CurveError::Span);
        }
        let mut curve = Self {
            tangents: vec![0; knots.len()],
            knots,
            kind,
            repeat,
        };
        if kind == CurveKind::Smooth {
            curve.tangents = (0..curve.knots.len()).map(|k| curve.tangent(k)).collect();
        }
        Ok(curve)
    }

    /// The knots, in input order.
    pub fn knots(&self) -> &[(i32, i32)] {
        &self.knots
    }

    /// The `(period, rise)` of a repeating curve.
    pub fn repeat(&self) -> Option<(i32, i32)> {
        self.repeat
    }

    /// The segments a period holds: between knots, and for a repeating curve the one from
    /// the last knot to the first knot's image.
    fn segments(&self) -> usize {
        self.knots.len() - usize::from(self.repeat.is_none())
    }

    /// Segment `k`, with zero tangents (the caller fills them).
    fn segment(&self, k: usize) -> Segment {
        let n = self.knots.len();
        let (x, y) = self.knots[k];
        let (xb, yb) = if k + 1 < n {
            (
                i64::from(self.knots[k + 1].0),
                i64::from(self.knots[k + 1].1),
            )
        } else {
            let (p, r) = self.repeat.unwrap_or((0, 0));
            let (x0, y0) = self.knots[0];
            (i64::from(x0) + i64::from(p), i64::from(y0) + i64::from(r))
        };
        let (x, y) = (i64::from(x), i64::from(y));
        Segment {
            x,
            y,
            len: xb - x,
            rise: yb - y,
            m: [0, 0],
        }
    }

    /// Knot `k`'s Fritsch-Carlson tangent, Q16: zero at a held end, at a local extremum or
    /// beside a flat segment; otherwise the mean of the two secants, limited to three times
    /// the smaller one. That limit keeps each segment's `(m_k / d, m_k+1 / d)` inside
    /// Fritsch and Carlson's square `[0, 3]^2`, where the cubic is monotone. Truncated toward
    /// zero, so the Q16 tangent stays inside the square too.
    fn tangent(&self, k: usize) -> i64 {
        let n = self.segments();
        let before = match (k, self.repeat) {
            (0, None) => return 0,
            (0, Some(_)) => self.segment(n - 1),
            _ => self.segment(k - 1),
        };
        if k == n {
            return 0;
        }
        let after = self.segment(k);
        let (a, la) = (i128::from(before.rise), i128::from(before.len));
        let (b, lb) = (i128::from(after.rise), i128::from(after.len));
        if a == 0 || b == 0 || (a < 0) != (b < 0) {
            return 0;
        }
        let mean = (a.abs() * lb + b.abs() * la) * ONE / (2 * la * lb);
        let limit = 3 * (a.abs() * ONE / la).min(b.abs() * ONE / lb);
        (mean.min(limit) * a.signum()) as i64
    }

    /// The value at `x` and the slope there, Q16 output units per input unit. At a knot the
    /// slope is the segment's to its right; a held end's slope is zero. A repeating curve's
    /// value saturates at the `i32` range.
    pub fn eval(&self, x: i32) -> (i32, i64) {
        let x0 = i64::from(self.knots[0].0);
        let (x, lift) = match self.repeat {
            Some((p, r)) => {
                let m = (i64::from(x) - x0).div_euclid(i64::from(p));
                (i64::from(x) - m * i64::from(p), m * i64::from(r))
            }
            None => {
                let last = self.knots[self.knots.len() - 1];
                if i64::from(x) < x0 {
                    return (self.knots[0].1, 0);
                }
                if x >= last.0 {
                    return (last.1, 0);
                }
                (i64::from(x), 0)
            }
        };
        // The segment holding x: the last knot at or below it.
        let k = self.knots.partition_point(|&(kx, _)| i64::from(kx) <= x) - 1;
        let mut seg = self.segment(k);
        seg.m = [self.tangents[k], self.tangents[(k + 1) % self.knots.len()]];
        let (v, slope) = self.on(seg, x - seg.x);
        (saturate(v + lift), slope)
    }

    /// The value and Q16 slope `s` inputs into `seg`, `0 <= s < seg.len`.
    fn on(&self, seg: Segment, s: i64) -> (i64, i64) {
        let (s, l, d) = (i128::from(s), i128::from(seg.len), i128::from(seg.rise));
        match self.kind {
            CurveKind::Linear => {
                let v = seg.y + (d * s).div_euclid(l) as i64;
                (v, (d * ONE).div_euclid(l) as i64)
            }
            CurveKind::Smooth => {
                // The Hermite basis over the common denominator l^3 (value Q16 more):
                // y = y_a + [d (3 s^2 l - 2 s^3) + l m_a (s^3 - 2 s^2 l + s l^2) / 2^16
                //            + l m_b (s^3 - s^2 l) / 2^16] / l^3.
                let [ma, mb] = seg.m.map(|m| l * i128::from(m));
                let (s2, s3, l2) = (s * s, s * s * s, l * l);
                let num = d * ONE * (3 * s2 * l - 2 * s3)
                    + ma * (s3 - 2 * s2 * l + s * l2)
                    + mb * (s3 - s2 * l);
                // Exact, then floored once: between two integer knots the floor stays between them.
                let v = seg.y + num.div_euclid(l2 * l * ONE) as i64;
                let dnum = d * ONE * (6 * s * l - 6 * s2)
                    + ma * (3 * s2 - 4 * s * l + l2)
                    + mb * (3 * s2 - 2 * s * l);
                (v, dnum.div_euclid(l2 * l) as i64)
            }
        }
    }

    /// The exact minimum and maximum of `eval` over the integers from `lo` to `hi` (either
    /// order): the ends' values and every knot (or knot image) strictly between them, since
    /// the values are monotone between adjacent knots.
    pub fn range(&self, lo: i32, hi: i32) -> (i32, i32) {
        let (lo, hi) = (lo.min(hi), lo.max(hi));
        let (a, b) = (self.eval(lo).0, self.eval(hi).0);
        let (mut min, mut max) = (a.min(b), a.max(b));
        let mut take = |v: i32| {
            min = min.min(v);
            max = max.max(v);
        };
        for &(kx, ky) in &self.knots {
            match self.repeat {
                None => {
                    if lo < kx && kx < hi {
                        take(ky);
                    }
                }
                Some((p, r)) => {
                    // The images kx + m p inside (lo, hi); y = ky + m r is extreme at the
                    // first and the last m.
                    let (p, kx) = (i64::from(p), i64::from(kx));
                    let first = (i64::from(lo) - kx).div_euclid(p) + 1;
                    let last = (i64::from(hi) - kx - 1).div_euclid(p);
                    for m in [first, last] {
                        if first <= last {
                            take(saturate(i64::from(ky) + m * i64::from(r)));
                        }
                    }
                }
            }
        }
        (min, max)
    }
}

/// `v` clamped to the `i32` range.
fn saturate(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::{Fnv1a, SplitMix64};

    /// Curve `i` of the seeded set: 2 to 12 knots 64 to 512 inputs apart, each segment's
    /// output step at most its length (slopes up to 1); even `i / 2` monotone (non-decreasing
    /// outputs), odd free; every third repeating with a gap of 64 to 512 inputs and a rise
    /// keeping the wrap segment's slope under 1 (non-negative for the monotone ones).
    fn seeded(i: usize, kind: CurveKind) -> (Curve, bool) {
        let mut rng = SplitMix64(0x0123_0100 + i as u64);
        let monotone = (i / 2).is_multiple_of(2);
        let n = rng.range(2, 12) as usize;
        let mut knots = vec![(rng.range(-5000, 5000) as i32, rng.range(-5000, 5000) as i32)];
        for _ in 1..n {
            let (x, y) = knots[knots.len() - 1];
            let len = rng.range(64, 512);
            let lo = if monotone { 0 } else { -len };
            knots.push((x + len as i32, y + rng.range(lo, len) as i32));
        }
        let repeat = i.is_multiple_of(3).then(|| {
            let gap = rng.range(64, 512);
            let span = knots[n - 1].0 - knots[0].0;
            let lo = if monotone { 0 } else { -gap };
            let wrap = rng.range(lo, gap) as i32;
            (span + gap as i32, knots[n - 1].1 - knots[0].1 + wrap)
        });
        (
            Curve::new(knots, kind, repeat).expect("seeded curve"),
            monotone,
        )
    }

    fn each_seeded(mut f: impl FnMut(&Curve, bool)) {
        for kind in [CurveKind::Linear, CurveKind::Smooth] {
            for i in 0..1000 {
                let (c, monotone) = seeded(i, kind);
                f(&c, monotone);
            }
        }
    }

    #[test]
    fn a_curve_passes_through_its_knots() {
        each_seeded(|c, _| {
            for &(x, y) in c.knots() {
                assert_eq!(c.eval(x).0, y, "{c:?} at knot {x}");
            }
        });
    }

    #[test]
    fn a_smooth_curve_does_not_overshoot() {
        let mut checked = 0;
        each_seeded(|c, monotone| {
            if !monotone || c.kind != CurveKind::Smooth {
                return;
            }
            for w in c.knots().windows(2) {
                let (lo, hi) = (w[0].1.min(w[1].1), w[0].1.max(w[1].1));
                for x in w[0].0..=w[1].0 {
                    let v = c.eval(x).0;
                    assert!(
                        (lo..=hi).contains(&v),
                        "{c:?} at {x}: {v} outside {lo}..={hi}"
                    );
                    checked += 1;
                }
            }
        });
        assert!(checked > 100_000, "{checked} evaluations");
    }

    #[test]
    fn the_curve_slope_is_the_derivative() {
        each_seeded(|c, _| {
            let first = c.knots()[0].0;
            let last = c.knots()[c.knots().len() - 1].0;
            match c.kind {
                CurveKind::Smooth => {
                    for x in first..=last {
                        let slope = c.eval(x).1;
                        let diff = i64::from(c.eval(x + 4).0 - c.eval(x - 4).0) << 16;
                        // Within 1 output unit per input unit plus the flooring 2 / 8, as
                        // `8 * slope` against the difference over 8 inputs, Q16.
                        assert!(
                            (8 * slope - diff).abs() <= 10 << 16,
                            "{c:?} at {x}: slope {slope} against the difference {}",
                            diff / 8
                        );
                    }
                }
                CurveKind::Linear => {
                    let q16 = |w: &[(i32, i32)]| {
                        (i64::from(w[1].1 - w[0].1) << 16).div_euclid(i64::from(w[1].0 - w[0].0))
                    };
                    for (k, w) in c.knots().windows(3).enumerate() {
                        let x = w[1].0;
                        let (left, right) = (c.eval(x - 1).1, c.eval(x).1);
                        assert_eq!(left, q16(&w[..2]), "{c:?} left of knot {}", k + 1);
                        assert_eq!(right, q16(&w[1..]), "{c:?} right of knot {}", k + 1);
                        // The kink: different secants give different slopes either side.
                        let crossed = i64::from(w[1].1 - w[0].1) * i64::from(w[2].0 - w[1].0)
                            != i64::from(w[2].1 - w[1].1) * i64::from(w[1].0 - w[0].0);
                        if crossed && left == right {
                            panic!("{c:?}: no kink at knot {} (Q16 slopes tie)", k + 1);
                        }
                    }
                }
            }
        });
    }

    #[test]
    fn a_curve_bounds_its_interval() {
        let mut rng = SplitMix64(0x0123_0200);
        for j in 0..10_000 {
            let kind = [CurveKind::Linear, CurveKind::Smooth][j % 2];
            let (c, _) = seeded(rng.range(0, 999) as usize, kind);
            let first = c.knots()[0].0;
            let last = c.knots()[c.knots().len() - 1].0;
            let lo = rng.range(i64::from(first) - 600, i64::from(last) + 600) as i32;
            let hi = lo + rng.range(0, 1024) as i32;
            let values = (lo..=hi).map(|x| c.eval(x).0);
            let expected = (values.clone().min().unwrap_or(0), values.max().unwrap_or(0));
            assert_eq!(c.range(lo, hi), expected, "{c:?} over {lo}..={hi}");
            assert_eq!(c.range(hi, lo), expected, "{c:?} over {hi}..={lo} reversed");
        }
    }

    #[test]
    fn curve_is_pinned() {
        let curves = [
            Curve::new(
                vec![(-100, -50), (0, 0), (40, 300), (200, 310)],
                CurveKind::Linear,
                None,
            ),
            Curve::new(
                vec![(-100, -50), (0, 0), (40, 300), (200, 310)],
                CurveKind::Smooth,
                None,
            ),
            Curve::new(
                vec![(0, 0), (10, 2), (14, 14)],
                CurveKind::Smooth,
                Some((16, 16)),
            ),
        ];
        let mut f = Fnv1a::default();
        for c in curves {
            let c = c.expect("pinned curve");
            for x in (-300..300).step_by(3) {
                let (v, s) = c.eval(x);
                f.write(&v.to_le_bytes());
                f.write(&s.to_le_bytes());
            }
        }
        assert_eq!(f.finish(), 0xdcfb_8545_c34c_d86c);
    }

    #[test]
    fn a_bad_curve_is_refused() {
        let k = vec![(0, 0), (10, 5)];
        assert_eq!(
            Curve::new(vec![(0, 0)], CurveKind::Linear, None),
            Err(CurveError::TooFewKnots)
        );
        assert_eq!(
            Curve::new(vec![(0, 0), (5, 1), (5, 2)], CurveKind::Smooth, None),
            Err(CurveError::NotIncreasing(2))
        );
        assert_eq!(
            Curve::new(k.clone(), CurveKind::Linear, Some((10, 5))),
            Err(CurveError::Span)
        );
        assert!(Curve::new(k, CurveKind::Linear, Some((11, 5))).is_ok());
    }
}
