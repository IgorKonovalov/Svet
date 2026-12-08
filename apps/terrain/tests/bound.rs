//! The column bound brackets every column of a footprint from the footprint's center column
//! alone, on the steepest chunks of the eroded hills and of the eroded canyon's rotated octaves.

use terrain::bound::{CHUNK, ColumnBound};
use terrain::relief::hills_height;
use terrain::{CANYON_ROTATED, Erosion, HILLS, HILLS_SHIFT, Octave, fbm2, hills_seed};

const SEED: u64 = 1;
/// The window: 2,048 x 2,048 columns from here, 32 x 32 chunks.
const ORIGIN: i32 = -1024;
const CHUNKS: i32 = 32;

/// Every chunk's lowest corner in the window.
fn chunks() -> impl Iterator<Item = [i32; 2]> {
    (0..CHUNKS * CHUNKS).map(|k| [ORIGIN + CHUNK * (k % CHUNKS), ORIGIN + CHUNK * (k / CHUNKS)])
}

#[test]
fn the_bound_brackets_every_column() {
    brackets(&HILLS, HILLS_SHIFT);
    brackets(&CANYON_ROTATED, 15);
}

/// The bound of `octaves` (of the hills' seed) under erosion 3 brackets every column of the 64
/// steepest footprints of the window.
fn brackets(octaves: &[Octave], shift: u32) {
    let e = Erosion::hills(hills_seed(SEED), 3);
    let base = |p| fbm2(hills_seed(SEED), octaves, shift, p);
    let mut eroder = e.over(base);
    let bound = ColumnBound::new(octaves, shift, Some(&e));
    // Each chunk's steepness: the largest eroded gradient on every 8th column.
    let mut steep: Vec<(i64, [i32; 2])> = chunks()
        .map(|o| {
            let s = (0..64)
                .map(|k| {
                    let g = eroder.eroded([o[0] + 8 * (k % 8), o[1] + 8 * (k / 8)]).grad;
                    g[0].abs().max(g[1].abs())
                })
                .max()
                .unwrap_or(0);
            (s, o)
        })
        .collect();
    steep.sort_unstable_by(|a, b| b.cmp(a));
    for &(_, o) in &steep[..64] {
        let (lo, hi) = bound.footprint(base(ColumnBound::center(o)).height, None);
        for k in 0..CHUNK * CHUNK {
            let p = [o[0] + k % CHUNK, o[1] + k / CHUNK];
            let z = (eroder.eroded(p).height >> 16) as i32;
            assert!(
                (lo..=hi).contains(&z),
                "chunk {o:?} column {p:?}: {z} outside [{lo}, {hi}]"
            );
        }
    }
}

mod reading {
    use super::*;

    /// The bound's mean `hi - lo` over the window's footprints, with and without erosion 3, and
    /// the mean exact height span, from every 4th column.
    #[test]
    #[ignore = "reading"]
    fn bound_band() {
        let base = |p| hills_height(SEED, None, p);
        for strength in [None, Some(3)] {
            let e = strength.map(|s| Erosion::hills(hills_seed(SEED), s));
            let bound = ColumnBound::new(&HILLS, HILLS_SHIFT, e.as_ref());
            let mut eroder = e.as_ref().map(|e| e.over(base));
            let (mut band, mut span) = (0i64, 0i64);
            for o in chunks() {
                let (lo, hi) = bound.footprint(base(ColumnBound::center(o)).height, None);
                band += i64::from(hi - lo);
                let z: Vec<i64> = (0..256)
                    .map(|k| {
                        let p = [o[0] + 4 * (k % 16), o[1] + 4 * (k / 16)];
                        eroder
                            .as_mut()
                            .map_or_else(|| base(p), |e| e.eroded(p))
                            .height
                            >> 16
                    })
                    .collect();
                span += z.iter().max().unwrap_or(&0) - z.iter().min().unwrap_or(&0);
            }
            let n = i64::from(CHUNKS * CHUNKS);
            println!(
                "erosion {strength:?}: slope limit {} Q16, mean hi - lo {:.1} voxels, mean sampled span {:.1}",
                bound.slope,
                band as f64 / n as f64,
                span as f64 / n as f64
            );
        }
    }
}
