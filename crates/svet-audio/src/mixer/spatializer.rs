//! Spatialisation: the HRTF's FIR pair with a crossfade between measurements, the
//! constant-power pan, and the listener's frame.

use std::sync::Arc;

use crate::hrtf::Hrtf;
use crate::reverb::flush;
use crate::{BLOCK, Listener, cross, dot, normalize_or};

/// One source as the [`Spatializer`] places it, borrowed from a voice or a bus.
pub(super) struct Placement<'a> {
    /// HRTF path: the last `taps - 1` inputs, oldest first.
    pub history: &'a mut [f32],
    /// HRTF path: the measurement the last block was filtered with.
    pub dir: &'a mut usize,
    /// Panning path: left and right gain as smoothed so far.
    pub pan: &'a mut [f32; 2],
    /// Whether the source has rendered; a fresh one starts at its direction instead of fading
    /// to it.
    pub started: bool,
}

/// Places voices and buses alike in the listener's frame: through the two FIRs of the
/// measurement nearest to a direction, crossfading when that measurement changes, or, without
/// an HRTF, by a constant-power pan. Holds the scratch the FIRs run in, sized once.
pub(super) struct Spatializer {
    hrtf: Option<Arc<Hrtf>>,
    /// The FIR input of one source: its history, then this block.
    input: Vec<f32>,
    /// The old and new FIR outputs of one source for a crossfade, per ear.
    wet: [[Vec<f32>; 2]; 2],
}

impl Spatializer {
    pub fn new(hrtf: Option<Arc<Hrtf>>) -> Self {
        let taps = hrtf.as_ref().map_or(1, |h| h.taps());
        Self {
            hrtf,
            input: vec![0.0; taps - 1 + BLOCK],
            wet: std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; BLOCK])),
        }
    }

    pub fn hrtf(&self) -> Option<&Arc<Hrtf>> {
        self.hrtf.as_ref()
    }

    /// Frames a FIR rings for after its input stops: `taps - 1`, 0 when panning.
    pub fn ring_frames(&self) -> usize {
        self.hrtf.as_ref().map_or(0, |h| h.taps() - 1)
    }

    /// Adds `block`, heard from unit direction `dir` in the listener's frame at `d` metres, to
    /// interleaved `out`, moving `at` on. On the HRTF path a changed nearest measurement
    /// crossfades ([`spatialize`]); on the panning path the gains of [`pan_gains`] move through
    /// the one-pole of step `k`.
    pub fn render(
        &mut self,
        at: Placement<'_>,
        dir: [f32; 3],
        d: f32,
        k: f32,
        block: &[f32],
        out: &mut [f32],
    ) {
        match &self.hrtf {
            Some(hrtf) => {
                let to = hrtf.nearest(dir);
                if !at.started {
                    *at.dir = to;
                }
                let from = *at.dir;
                *at.dir = to;
                let scratch = (&mut self.input, &mut self.wet);
                spatialize(hrtf, at.history, block, from, to, scratch, out);
            }
            None => {
                let target = pan_gains(dir, d);
                if !at.started {
                    *at.pan = target;
                }
                pan(at.pan, target, k, block, out);
            }
        }
    }
}

/// Filters `block` through measurement `to`'s two FIRs, continuing from `history` (the last
/// `taps - 1` inputs, updated here), and adds the result to interleaved `out`. When `from`
/// differs from `to` the block is filtered with both and crossfaded from old to new along
/// [`crossfade_weight`]. `scratch` is the mixer's FIR input buffer and its two pairs of ear
/// outputs.
fn spatialize(
    hrtf: &Hrtf,
    history: &mut [f32],
    block: &[f32],
    from: usize,
    to: usize,
    scratch: (&mut Vec<f32>, &mut [[Vec<f32>; 2]; 2]),
    out: &mut [f32],
) {
    let n = block.len();
    let taps = hrtf.taps();
    let (input, wet) = scratch;
    let input = &mut input[..taps - 1 + n];
    input[..taps - 1].copy_from_slice(history);
    input[taps - 1..].copy_from_slice(block);
    let [new, old] = wet;
    let [new_l, new_r] = new;
    convolve_stereo(
        input,
        hrtf.reversed(to, 0),
        hrtf.reversed(to, 1),
        &mut new_l[..n],
        &mut new_r[..n],
    );
    if from == to {
        for (f, (&l, &r)) in out
            .chunks_exact_mut(2)
            .zip(new_l[..n].iter().zip(&new_r[..n]))
        {
            f[0] += l;
            f[1] += r;
        }
    } else {
        let [old_l, old_r] = old;
        convolve_stereo(
            input,
            hrtf.reversed(from, 0),
            hrtf.reversed(from, 1),
            &mut old_l[..n],
            &mut old_r[..n],
        );
        if n == BLOCK {
            for (i, (f, &w)) in out.chunks_exact_mut(2).zip(&CROSSFADE_256).enumerate() {
                f[0] += old_l[i] + (new_l[i] - old_l[i]) * w;
                f[1] += old_r[i] + (new_r[i] - old_r[i]) * w;
            }
        } else {
            for (i, f) in out.chunks_exact_mut(2).enumerate() {
                let w = crossfade_weight(i, n);
                f[0] += old_l[i] + (new_l[i] - old_l[i]) * w;
                f[1] += old_r[i] + (new_r[i] - old_r[i]) * w;
            }
        }
    }
    history.copy_from_slice(&input[n..]);
}

/// Adds `block` to interleaved `out` through left and right gains `gains`, which move toward
/// `target` through the one-pole of step `k` every sample.
fn pan(gains: &mut [f32; 2], target: [f32; 2], k: f32, block: &[f32], out: &mut [f32]) {
    let [mut gl, mut gr] = *gains;
    for (f, &s) in out.chunks_exact_mut(2).zip(block) {
        gl += (target[0] - gl) * k;
        gr += (target[1] - gr) * k;
        f[0] += s * gl;
        f[1] += s * gr;
    }
    *gains = [flush(gl), flush(gr)];
}

/// Compile-time `cos(x)` on `[0, pi]` accurate to full `f64` precision (10-term Taylor series
/// on `[0, pi/2]` via `cos(pi - u) = -cos(u)`).
const fn cos_f64(x: f64) -> f64 {
    let half_pi = std::f64::consts::FRAC_PI_2;
    let (u, sign) = if x > half_pi {
        (std::f64::consts::PI - x, -1.0)
    } else {
        (x, 1.0)
    };
    let u2 = u * u;
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut k = 1;
    while k <= 10 {
        let denom = ((2 * k - 1) * (2 * k)) as f64;
        term = -term * u2 / denom;
        sum += term;
        k += 1;
    }
    sign * sum
}

/// Precomputed raised-cosine crossfade weights for the standard 256-frame audio block,
/// matching `0.5 - 0.5 * (PI * (i + 1) / 257.0).cos()` with zero runtime `cos()` calls.
pub(crate) const CROSSFADE_256: [f32; BLOCK] = {
    let mut lut = [0.0f32; BLOCK];
    let mut i = 0;
    while i < BLOCK {
        let angle = std::f64::consts::PI * (i + 1) as f64 / (BLOCK + 1) as f64;
        lut[i] = (0.5 - 0.5 * cos_f64(angle)) as f32;
        i += 1;
    }
    lut
};

/// Weight of the new filter at frame `i` of an `n`-frame crossfade: a raised cosine from
/// `0.5 - 0.5 cos(pi / (n + 1))` up to `0.5 + 0.5 cos(pi / (n + 1))`, symmetric about the
/// block's middle. Its slope is near zero at both ends, so a crossfade that follows another
/// in the next block (a source whose nearest direction changes every block) joins it without
/// a kink; a linear ramp changes slope by `(new - old) / n` at every block boundary.
fn crossfade_weight(i: usize, n: usize) -> f32 {
    let x = (i + 1) as f32 / (n + 1) as f32;
    0.5 - 0.5 * (std::f32::consts::PI * x).cos()
}

/// Output frames tiled together in [`convolve`] and [`convolve_stereo`]: eight lanes map to
/// two 128-bit SSE registers or one 256-bit AVX register with no horizontal reduction per frame.
const LANES: usize = 8;

/// `out[n] = sum_j h_reversed[j] * input[n + j]`: a causal FIR over `input`, which holds
/// `h_reversed.len() - 1` samples of history before the block. Tiled across [`LANES`] output
/// frames per tap so each filter coefficient broadcasts once across 8 contiguous input samples.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "dual-ear path uses convolve_stereo; tested directly against f64"
    )
)]
fn convolve(input: &[f32], h_reversed: &[f32], out: &mut [f32]) {
    let taps = h_reversed.len();
    if taps == 0 {
        out.fill(0.0);
        return;
    }
    let n = out.len();
    debug_assert!(input.len() >= n + taps - 1);
    if input.len() < n + taps - 1 {
        out.fill(0.0);
        return;
    }
    let full = n / LANES * LANES;
    for base in (0..full).step_by(LANES) {
        let win = &input[base..base + taps + LANES - 1];
        let mut acc = [0.0f32; LANES];
        for (j, &h) in h_reversed.iter().enumerate() {
            let xs = &win[j..j + LANES];
            for (a, &x) in acc.iter_mut().zip(xs) {
                *a += x * h;
            }
        }
        out[base..base + LANES].copy_from_slice(&acc);
    }
    for (i, y) in out[full..].iter_mut().enumerate() {
        let win = &input[full + i..full + i + taps];
        let mut sum = 0.0f32;
        for (&x, &h) in win.iter().zip(h_reversed) {
            sum += x * h;
        }
        *y = sum;
    }
}

/// Dual-ear causal FIR over one shared `input` window: writes `out_l` from `h_left` and
/// `out_r` from `h_right` in one pass over `input`, tiled [`LANES`] output frames at a time.
fn convolve_stereo(
    input: &[f32],
    h_left: &[f32],
    h_right: &[f32],
    out_l: &mut [f32],
    out_r: &mut [f32],
) {
    let taps = h_left.len();
    debug_assert_eq!(h_right.len(), taps);
    let n = out_l.len();
    debug_assert_eq!(out_r.len(), n);
    if taps == 0 || h_right.len() != taps || out_r.len() != n {
        out_l.fill(0.0);
        out_r.fill(0.0);
        return;
    }
    debug_assert!(input.len() >= n + taps - 1);
    if input.len() < n + taps - 1 {
        out_l.fill(0.0);
        out_r.fill(0.0);
        return;
    }
    let full = n / LANES * LANES;
    for base in (0..full).step_by(LANES) {
        let win = &input[base..base + taps + LANES - 1];
        let mut acc_l = [0.0f32; LANES];
        let mut acc_r = [0.0f32; LANES];
        for (j, (&hl, &hr)) in h_left.iter().zip(h_right).enumerate() {
            let xs = &win[j..j + LANES];
            for ((al, ar), &x) in acc_l.iter_mut().zip(&mut acc_r).zip(xs) {
                *al += x * hl;
                *ar += x * hr;
            }
        }
        out_l[base..base + LANES].copy_from_slice(&acc_l);
        out_r[base..base + LANES].copy_from_slice(&acc_r);
    }
    for i in full..n {
        let win = &input[i..i + taps];
        let (mut sum_l, mut sum_r) = (0.0f32, 0.0f32);
        for (&x, (&hl, &hr)) in win.iter().zip(h_left.iter().zip(h_right)) {
            sum_l += x * hl;
            sum_r += x * hr;
        }
        out_l[i] = sum_l;
        out_r[i] = sum_r;
    }
}

/// The listener's axes, for turning world offsets into its frame: x front, y left, z up.
pub(super) struct ListenerFrame {
    front: [f32; 3],
    left: [f32; 3],
    up: [f32; 3],
}

impl ListenerFrame {
    pub(super) fn new(l: &Listener) -> Self {
        let front = normalize_or(l.forward, [1.0, 0.0, 0.0]);
        let right = normalize_or(cross(front, l.up), [0.0, -1.0, 0.0]);
        let up = cross(right, front);
        Self {
            front,
            left: right.map(|c| -c),
            up,
        }
    }

    pub(super) fn local(&self, v: [f32; 3]) -> [f32; 3] {
        [dot(v, self.front), dot(v, self.left), dot(v, self.up)]
    }
}

/// Constant-power pan gains for unit direction `dir` in the listener's frame (`cos`, `sin` of
/// an angle from 0 at hard left to pi/2 at hard right); centre for a source at the listener.
fn pan_gains(dir: [f32; 3], d: f32) -> [f32; 2] {
    let right = if d > 1e-6 {
        (-dir[1]).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let theta = (right + 1.0) * std::f32::consts::FRAC_PI_4;
    [theta.cos(), theta.sin()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A seeded SplitMix64 stream of `f32` in [-1, 1).
    fn noise(seed: u64, count: usize) -> Vec<f32> {
        let mut s = seed;
        (0..count)
            .map(|_| {
                s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = s;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                z ^= z >> 31;
                (z >> 40) as f32 / (1u64 << 23) as f32 - 1.0
            })
            .collect()
    }

    /// Relative to the sum of the products' magnitudes, the scale a dot product's rounding
    /// error is bounded by: a random signed filter cancels to near zero at some samples, where
    /// an error relative to the output itself measures the cancellation, not the sum's order.
    #[test]
    fn convolve_matches_a_naive_f64_convolution() {
        const TAPS: usize = 128;
        let h = noise(0x0006_0001, TAPS);
        let input = noise(0x0006_0002, TAPS - 1 + BLOCK);
        let mut out = vec![0.0f32; BLOCK];
        convolve(&input, &h, &mut out);
        let mut worst = 0.0f64;
        for (n, &y) in out.iter().enumerate() {
            let products = (0..TAPS).map(|j| f64::from(h[j]) * f64::from(input[n + j]));
            let want: f64 = products.clone().sum();
            let scale: f64 = products.map(f64::abs).sum();
            let rel = (f64::from(y) - want).abs() / scale;
            assert!(
                rel < 1e-5,
                "out[{n}] = {y}, naive f64 {want} over magnitude {scale}: relative error {rel}"
            );
            worst = worst.max(rel);
        }
        println!("convolve against f64, {TAPS} taps x {BLOCK}: worst relative error {worst:e}");
    }

    /// Dual-ear 8-frame tiled convolution matches both naive `f64` (within `1e-5` relative error)
    /// and single-ear [`convolve`] bit-for-bit across aligned (`256`) and tail (`253`, `7`) block
    /// sizes and odd/even tap counts.
    #[test]
    fn convolve_stereo_matches_f64_and_single_ear_across_tails() {
        for (taps, frames) in [(128usize, BLOCK), (127, 253), (17, 7)] {
            let hl = noise(0x0150_0001 ^ taps as u64, taps);
            let hr = noise(0x0150_0002 ^ frames as u64, taps);
            let input = noise(0x0150_0003 ^ (taps + frames) as u64, taps - 1 + frames);
            let mut out_l = vec![0.0f32; frames];
            let mut out_r = vec![0.0f32; frames];
            let mut ref_l = vec![0.0f32; frames];
            let mut ref_r = vec![0.0f32; frames];
            convolve_stereo(&input, &hl, &hr, &mut out_l, &mut out_r);
            convolve(&input, &hl, &mut ref_l);
            convolve(&input, &hr, &mut ref_r);
            assert_eq!(
                out_l, ref_l,
                "left ear mismatch ({taps} taps, {frames} frames)"
            );
            assert_eq!(
                out_r, ref_r,
                "right ear mismatch ({taps} taps, {frames} frames)"
            );
            for (ear, (h, out)) in [(&hl, &out_l), (&hr, &out_r)].into_iter().enumerate() {
                for (n, &y) in out.iter().enumerate() {
                    let products = (0..taps).map(|j| f64::from(h[j]) * f64::from(input[n + j]));
                    let want: f64 = products.clone().sum();
                    let scale: f64 = products.map(f64::abs).sum();
                    let rel = (f64::from(y) - want).abs() / scale;
                    assert!(
                        rel < 1e-5,
                        "ear {ear} ({taps} taps, {frames} frames) out[{n}]={y} vs {want}: rel {rel}"
                    );
                }
            }
        }
    }

    /// Plan 0148 Phase 3: `CROSSFADE_256[i]` matches `0.5 - 0.5 * (PI * (i + 1) / 257.0).cos()`
    /// (both exact `f64` and `crossfade_weight(i, BLOCK)`) within `1e-7` for every `i in 0..256`.
    #[test]
    fn crossfade_256_lut_matches_raised_cosine_within_1e_7() {
        for (i, &got) in CROSSFADE_256.iter().enumerate() {
            let exact = (0.5
                - 0.5 * (std::f64::consts::PI * (i + 1) as f64 / (BLOCK + 1) as f64).cos())
                as f32;
            let diff_exact = (got - exact).abs();
            assert!(
                diff_exact <= 1e-7,
                "CROSSFADE_256[{i}] = {got}, exact {exact}, diff {diff_exact:e}",
            );
            let scalar = crossfade_weight(i, BLOCK);
            let diff_scalar = (got - scalar).abs();
            assert!(
                diff_scalar <= 1e-7,
                "CROSSFADE_256[{i}] = {got}, scalar {scalar}, diff {diff_scalar:e}",
            );
        }
    }
}
