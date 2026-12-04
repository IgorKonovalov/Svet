//! Fractal sums of noise octaves: a height and its gradient at a column, integer throughout.
//!
//! An octave is a noise of cell `2^cell_log2` weighted by `amplitude`; a sum of octaves is
//! shifted down by `shift`, so the height is `(sum_k A_k n_k) >> shift` voxels. Every octave
//! here shares one seed, as the fly-through's outdoor hills do.

use svet_world::hash::ValueNoise;
use svet_world::noise::GradientNoise;

/// One octave: its noise's cell and its weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Octave {
    /// `1 << cell_log2` voxels between lattice points.
    pub cell_log2: u32,
    /// The weight of the octave's noise units in the sum.
    pub amplitude: i64,
}

/// The fly-through's outdoor hills: cells 512, 128 and 32 at amplitudes 140, 50 and 10, about
/// +-20 m after [`HILLS_SHIFT`].
pub const HILLS: [Octave; 3] = [
    Octave {
        cell_log2: 9,
        amplitude: 140,
    },
    Octave {
        cell_log2: 7,
        amplitude: 50,
    },
    Octave {
        cell_log2: 5,
        amplitude: 10,
    },
];

/// The hills' shift from the octave sum to voxels.
pub const HILLS_SHIFT: u32 = 15;

/// The seed the hills' octaves share, from the world's seed (the fly-through's outdoor salt).
pub const fn hills_seed(seed: u64) -> u64 {
    seed ^ 0x0D00_0000_0000_0000
}

/// A height and its gradient at a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Height2 {
    /// The height, Q16 voxels.
    pub height: i64,
    /// `[d/dx, d/dy]` of the height, Q16 voxels per voxel.
    pub grad: [i64; 2],
}

/// The gradient-noise sum of `octaves` (all of `seed`) at column `p`, shifted by `shift`, with
/// its analytic gradient: the octaves' gradients weighted and shifted alike.
pub fn fbm2(seed: u64, octaves: &[Octave], shift: u32, p: [i32; 2]) -> Height2 {
    let mut sum = 0i64;
    let mut grad = [0i64; 2];
    for o in octaves {
        let s = GradientNoise::new(seed, o.cell_log2).sample2(p);
        sum += o.amplitude * i64::from(s.value);
        for (g, sg) in grad.iter_mut().zip(s.grad) {
            *g += o.amplitude * sg;
        }
    }
    Height2 {
        height: (sum << 16) >> shift,
        grad: grad.map(|g| g >> shift),
    }
}

/// The value-noise sum of `octaves` (all of `seed`) at column `p` (`z = 0`), shifted by
/// `shift`: the height alone, Q16 voxels. Value noise has no usable derivative.
pub fn value_fbm2(seed: u64, octaves: &[Octave], shift: u32, p: [i32; 2]) -> i64 {
    let sum: i64 = octaves
        .iter()
        .map(|o| o.amplitude * ValueNoise::new(seed, o.cell_log2).sample([p[0], p[1], 0]))
        .sum();
    (sum << 16) >> shift
}
