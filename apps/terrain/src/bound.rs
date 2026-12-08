//! The column-height bound over a chunk's footprint, from one column: the base's slope limit
//! from published constants ([`GradientNoise::MAX_SLOPE`]), the erosion's largest change
//! ([`Erosion::max_delta`]) and a curve's exact range ([`Curve::range`]), never a sampled
//! maximum. A source answers a chunk whose voxels lie wholly outside `[lo, hi]` without
//! computing its columns.

use svet_world::curve::Curve;
use svet_world::noise::GradientNoise;

use crate::erosion::Erosion;
use crate::fbm::Octave;

/// A chunk's footprint edge, voxels.
pub const CHUNK: i32 = 64;

/// The distance from a footprint's center column (its origin plus 32 on each axis) to its
/// farthest column, `32 sqrt(2)` rounded up, voxels.
pub const RADIUS: i64 = 46;

/// The bound of an [`fbm2`](crate::fbm2) height (no damping, no warp), optionally eroded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnBound {
    /// The base's slope limit, Q16 voxels per voxel: each octave's
    /// `amplitude * MAX_SLOPE / cell` (5/4 of it rotated), shifted, rounded up.
    pub slope: i64,
    /// The fixed-point floors' slack: each octave's value is within a few noise units of the
    /// exact noise, at the two columns compared, plus a unit of the Q16 height's own floor.
    pub slack: i64,
    /// The erosion's largest change, Q16 voxels (0 without erosion).
    pub erosion: i64,
}

impl ColumnBound {
    /// The bound of the sum of `octaves` shifted by `shift`, eroded by `erosion` if given.
    pub fn new(octaves: &[Octave], shift: u32, erosion: Option<&Erosion>) -> Self {
        let up = |num: i64, log2: u32| (num + (1 << log2) - 1) >> log2;
        Self {
            // A rotated octave reads a lattice of four times the cell, 5 voxels a voxel.
            slope: octaves
                .iter()
                .map(|o| {
                    let (k, cell_log2) = if o.rotated {
                        (5, o.cell_log2 + 2)
                    } else {
                        (1, o.cell_log2)
                    };
                    up(
                        (k * o.amplitude * GradientNoise::MAX_SLOPE) << 16,
                        cell_log2 + shift,
                    )
                })
                .sum(),
            slack: octaves
                .iter()
                .map(|o| up((8 * o.amplitude) << 16, shift))
                .sum::<i64>()
                + 2,
            erosion: erosion.map_or(0, Erosion::max_delta),
        }
    }

    /// The center column of the footprint whose lowest corner is `origin`.
    pub const fn center(origin: [i32; 2]) -> [i32; 2] {
        [origin[0] + CHUNK / 2, origin[1] + CHUNK / 2]
    }

    /// The `[lo, hi]` voxel heights (each column's `height >> 16`) over the footprint whose
    /// center column's base height is `center` (Q16 voxels, uneroded), through `curve` if given.
    pub fn footprint(&self, center: i64, curve: Option<&Curve>) -> (i32, i32) {
        let reach = self.slope * RADIUS + self.slack + self.erosion;
        let (lo, hi) = (
            ((center - reach) >> 16) as i32,
            ((center + reach) >> 16) as i32,
        );
        curve.map_or((lo, hi), |c| c.range(lo, hi))
    }
}
