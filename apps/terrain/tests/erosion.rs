//! The erosion filter on the gradient hills: pinned, inside its band at every column, and its
//! returned gradient the derivative of its returned change.

use svet_world::hash::Fnv1a;
use terrain::relief::hills_height;
use terrain::{Erosion, Height2, hills_seed};

const SEED: u64 = 1;

fn erosion(strength: i64) -> Erosion {
    Erosion::hills(hills_seed(SEED), strength)
}

/// The filter's change over the `n x n` columns from `origin`, row by row.
fn deltas(e: &Erosion, origin: [i32; 2], n: i32) -> Vec<Height2> {
    let mut eroder = e.over(|p| hills_height(SEED, None, p));
    (0..n * n)
        .map(|k| eroder.delta([origin[0] + k % n, origin[1] + k / n]))
        .collect()
}

#[test]
fn erosion_is_pinned() {
    let e = erosion(2);
    let mut eroder = e.over(|p| hills_height(SEED, None, p));
    let mut f = Fnv1a::default();
    for y in -20..20 {
        for x in -20..20 {
            let h = eroder.eroded([x, y]);
            f.write(&h.height.to_le_bytes());
            f.write(&h.grad[0].to_le_bytes());
            f.write(&h.grad[1].to_le_bytes());
        }
    }
    assert_eq!(f.finish(), 0x77c6_6698_3c91_165b);
}

#[test]
fn erosion_stays_in_its_band() {
    for strength in [1, 3] {
        let e = erosion(strength);
        let max = e.max_delta();
        assert_eq!(max, (12 * strength) << 16);
        let d = deltas(&e, [-256, -256], 512);
        let worst = d.iter().map(|h| h.height.abs()).max().unwrap_or(0);
        assert!(worst <= max, "strength {strength}: |delta| {worst} > {max}");
        // The band is used: the stripes reach past half of it somewhere.
        assert!(
            2 * worst > max,
            "strength {strength}: |delta| at most {worst} of {max}"
        );
    }
}

#[test]
fn the_erosion_gradient_is_the_derivative() {
    const N: i32 = 512;
    const H: i32 = 2;
    let e = erosion(3);
    // The window with an H-column border, for the central differences.
    let m = N + 2 * H;
    let d = deltas(&e, [-256 - H, -256 - H], m);
    let at = |x: i32, y: i32| d[(x + H + m * (y + H)) as usize];
    let largest = (0..N * N)
        .map(|k| {
            at(k % N, k / N)
                .grad
                .map(i64::abs)
                .into_iter()
                .max()
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0);
    assert!(largest > 1 << 15, "the stripes' slope is used: {largest}");
    // 2H g against h(p + H) - h(p - H): 2 % of the largest slope, plus 0.25 Q16 units a voxel
    // of flooring. Over +-4 the stencil's own truncation used 98 % of this tolerance.
    let span = i64::from(2 * H);
    let tolerance = span * largest / 50 + span / 4;
    let mut worst = 0;
    for y in 0..N {
        for x in 0..N {
            let g = at(x, y).grad;
            let cd = [
                at(x + H, y).height - at(x - H, y).height,
                at(x, y + H).height - at(x, y - H).height,
            ];
            for i in 0..2 {
                let err = (i64::from(2 * H) * g[i] - cd[i]).abs();
                worst = worst.max(err);
                assert!(
                    err <= tolerance,
                    "({x}, {y}) axis {i}: {span} g {} vs {} (tolerance {tolerance})",
                    span * g[i],
                    cd[i]
                );
            }
        }
    }
    println!("largest slope {largest} Q16, worst {span} x error {worst}, tolerance {tolerance}");
}
