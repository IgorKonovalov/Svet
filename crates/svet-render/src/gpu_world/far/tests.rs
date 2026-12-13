//! The far field's unit tests: the quad pool's bins, the uniform chunk's six quads and the
//! side rule.

use super::*;

/// Every quad count up to the largest bin takes the smallest bin whose range holds it, and
/// that range is at most a quarter over it (8 quads at the smallest bins); past the largest
/// bin there is none.
#[test]
fn a_quad_range_is_the_smallest_bin_that_holds_it() {
    assert_eq!(
        (0..9).map(bin_quads).collect::<Vec<_>>(),
        [8, 10, 12, 14, 16, 20, 24, 28, 32]
    );
    let last = bin_quads(QUAD_BINS - 1);
    assert_eq!(last, 7_340_032);
    let mut ns: Vec<u32> = (1..=1 << 16).collect();
    ns.extend((0..QUAD_BINS).flat_map(|b| {
        let q = bin_quads(b);
        [q - 1, q, q + 1]
    }));
    for n in ns.into_iter().filter(|&n| n <= last) {
        let b = QuadRanges::bin(n).unwrap_or_else(|| panic!("{n} has a bin"));
        let size = bin_quads(b);
        assert!(size >= n, "{n}: bin {b} holds {size}");
        assert!(
            b == 0 || bin_quads(b - 1) < n,
            "{n}: bin {b} is not the smallest"
        );
        assert!(4 * u64::from(size) <= 5 * u64::from(n) + 32, "{n}: {size}");
    }
    assert_eq!(QuadRanges::bin(last + 1), None);
    assert_eq!(QuadRanges::bin(u32::MAX), None);
}

/// A uniform solid chunk's fixed quads: one a face, each over its whole side of the chunk
/// (cell 0 toward minus, 63 toward plus, 64 by 64 cells) and of the chunk's material, so
/// together they bound the chunk.
#[test]
fn a_uniform_chunks_quads_are_its_six_sides() {
    let quads = uniform_quads(7);
    for (face, q) in quads.iter().enumerate() {
        assert_eq!((q[0] >> 18) & 7, face as u32);
        let c = [q[0] & 63, (q[0] >> 6) & 63, (q[0] >> 12) & 63];
        let mut want = [0; 3];
        want[face / 2] = if face % 2 == 1 { 63 } else { 0 };
        assert_eq!(c, want, "face {face}");
        assert_eq!(((q[0] >> 21) & 63, (q[1] >> 16) & 63), (63, 63));
        assert_eq!(q[1] & 0xFFFF, 7);
        assert_eq!(
            quad_bounds(&[*q])[1][face / 2] - quad_bounds(&[*q])[0][face / 2],
            0
        );
    }
    assert_eq!(quad_bounds(&quads), [[0; 3], [64; 3]]);
}

/// A side shows toward `Cells`, uniform air and a uniform translucent chunk; not toward an
/// absent or a uniform solid one.
#[test]
fn a_side_shows_toward_cells_and_air_only() {
    assert!(shows_a_side(5));
    assert!(shows_a_side(5 | EMPTY_BIT));
    assert!(shows_a_side(EMPTY_BIT));
    assert!(shows_a_side(CLIP_UNIFORM_BIT | EMPTY_BIT | 9));
    assert!(!shows_a_side(CLIP_UNIFORM_BIT | 9));
    assert!(!shows_a_side(ABSENT));
}

/// A pool filled with a seeded spread of meshes (8 to 40 000 quads, log-uniform) refuses
/// only a range past its capacity, and by then holds live at least four fifths of what its
/// ranges took. Released ranges serve the same counts again without moving the cursor, and
/// the live count goes back to zero.
#[test]
fn the_quad_pool_fills_to_its_capacity_within_a_quarter() {
    const CAPACITY: u32 = 4_000_000;
    let mut r = QuadRanges::new(CAPACITY);
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut held = Vec::new();
    let refused = loop {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let t = (seed >> 11) as f64 / (1u64 << 53) as f64;
        let n = (8.0 * 5000f64.powf(t)) as u32;
        match r.alloc(n) {
            Some(first) => held.push((first, n)),
            None => break n,
        }
    };
    let size = bin_quads(QuadRanges::bin(refused).expect("a bin"));
    assert!(r.top + size > CAPACITY, "refused {refused} with room");
    let live: u64 = held.iter().map(|&(_, n)| u64::from(n)).sum();
    assert_eq!(r.live, live);
    assert!(5 * live >= 4 * u64::from(r.top), "live {live} of {}", r.top);
    let top = r.top;
    for &(first, n) in &held {
        r.release(first, n);
    }
    assert_eq!(r.live, 0);
    for &(_, n) in held.iter().rev() {
        assert!(r.alloc(n).is_some(), "{n}");
    }
    assert_eq!(r.top, top);
}
