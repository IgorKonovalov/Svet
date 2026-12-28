//! The far field's unit tests: the quad pool's bins, ranges and capacity, the index buffer, the
//! uniform chunk's six quads, the side rule and the upload order's key.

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

/// The pool refuses a capacity whose indexed draw's base vertex, four times a quad, would
/// pass `i32::MAX`, whatever the binding holds; under that the binding and the asked
/// capacity hold it.
#[test]
fn the_pool_holds_four_times_its_quads_under_i32_max() {
    let most = pool_capacity(u32::MAX, u64::MAX);
    assert!(4 * u64::from(most) <= i32::MAX as u64, "{most}");
    assert!(4 * (u64::from(most) + 1) > i32::MAX as u64, "{most}");
    assert_eq!(pool_capacity(most + 1, u64::MAX), most);
    assert_eq!(pool_capacity(1000, u64::MAX), 1000);
    assert_eq!(pool_capacity(1000, 800), 100);
}

/// The index buffer holds `6 n` indices for a run of `n` quads after a larger run is written:
/// it grows to the largest run and keeps it, and each quad's six indices are `0 1 2 0 2 3`
/// past its first corner.
#[test]
fn the_index_buffer_holds_a_run_after_a_larger_one() {
    let mut held = QuadIndices::default();
    let big = held.grow(100).expect("the first run grows it");
    assert_eq!(big.len(), 600);
    assert_eq!(held.grow(10), None);
    assert_eq!(held.grow(100), None);
    assert_eq!(held.quads, 100);
    assert_eq!(&big[..12], &[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
    assert_eq!(&big[594..], &[396, 397, 398, 396, 398, 399]);
    let bigger = held.grow(101).expect("a larger run grows it");
    assert_eq!((bigger.len(), &bigger[..600]), (606, &big[..]));
}

/// The pool's allocator caps its capacity at `i32::MAX / 4` quads and refuses any allocation
/// that would push a quad index past it, so `4 * (first + from)` never wraps `i32`
/// `base_vertex`.
#[test]
fn the_pool_alloc_refuses_allocations_past_i32_max_over_4() {
    let cap = i32::MAX as u32 / 4;
    let mut r = QuadRanges::new(u32::MAX);
    assert_eq!(r.capacity, cap);
    let big = bin_quads(QUAD_BINS - 1);
    let mut count = 0u32;
    while let Some(first) = r.alloc(big) {
        assert!(i32::try_from(4 * u64::from(first + big - 1)).is_ok());
        assert!(u64::from(first) + u64::from(big) <= u64::from(cap));
        count += 1;
    }
    assert_eq!(count, cap / big);
    // Fill the remainder down to the smallest bin; every accepted allocation fits under `i32::MAX / 4`.
    while let Some(first) = r.alloc(QUAD_BIN_MIN) {
        assert!(i32::try_from(4 * u64::from(first + QUAD_BIN_MIN - 1)).is_ok());
        assert!(u64::from(first) + u64::from(QUAD_BIN_MIN) <= u64::from(cap));
    }
    assert!(cap - r.top < QUAD_BIN_MIN);
    assert_eq!(r.alloc(1), None, "refused past i32::MAX / 4");
}

/// A uniform solid chunk's fixed quads: one a face in sign-major run order
/// `[-X, -Y, -Z, +X, +Y, +Z]`, each over its whole side of the chunk (cell 0 toward minus, 63
/// toward plus, 64 by 64 cells) and of the chunk's material, so together they bound the chunk.
#[test]
fn a_uniform_chunks_quads_are_its_six_sides() {
    let quads = uniform_quads(7);
    for (slot, q) in quads.iter().enumerate() {
        let (axis, dir) = (slot % 3, slot / 3);
        let face = (2 * axis + dir) as u32;
        assert_eq!((q[0] >> 18) & 7, face);
        let c = [q[0] & 63, (q[0] >> 6) & 63, (q[0] >> 12) & 63];
        let mut want = [0; 3];
        want[axis] = if dir == 1 { 63 } else { 0 };
        assert_eq!(c, want, "slot {slot} (face {face})");
        assert_eq!(((q[0] >> 21) & 63, (q[1] >> 16) & 63), (63, 63));
        assert_eq!(q[1] & 0xFFFF, 7);
        assert_eq!(quad_bounds(&[*q])[1][axis] - quad_bounds(&[*q])[0][axis], 0);
    }
    assert_eq!(quad_bounds(&quads), [[0; 3], [64; 3]]);
}

/// A uniform solid chunk's fixed quads come in sign-major run order, one a direction: the run
/// slots never descend, the six ends partition the range one quad each, and each direction's
/// plane is its side of the chunk.
#[test]
fn a_uniform_chunks_quads_ascend_by_face() {
    let quads = uniform_quads(7);
    assert!(quads.windows(2).all(|w| {
        crate::far_mesh::run_slot(((w[0][0] >> 18) & 7) as usize)
            <= crate::far_mesh::run_slot(((w[1][0] >> 18) & 7) as usize)
    }));
    let (ends, plane) = directions(&quads);
    assert_eq!(ends, [1, 2, 3, 4, 5, 6]);
    assert_eq!(plane, [0, 0, 0, 64, 64, 64]);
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

/// A xorshift step of `seed`, in [0, 1).
fn uniform(seed: &mut u64) -> f64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

/// The live ranges of a pool under test, by start, their quads: each alloc is checked against
/// them, so no range handed out overlaps a live one or passes the capacity.
#[derive(Default)]
struct Live(BTreeMap<u32, u32>);

impl Live {
    fn take(&mut self, r: &QuadRanges, first: u32, n: u32) {
        let size = bin_quads(QuadRanges::bin(n).expect("a bin"));
        assert!(
            u64::from(first) + u64::from(size) <= u64::from(r.capacity),
            "{first} + {size} past the capacity"
        );
        if let Some((&p, &pn)) = self.0.range(..=first).next_back() {
            assert!(
                p + pn <= first,
                "{first} overlaps the live range at {p} of {pn}"
            );
        }
        if let Some((&q, _)) = self.0.range(first..).next() {
            assert!(
                first + size <= q,
                "{first} of {size} overlaps the live range at {q}"
            );
        }
        self.0.insert(first, size);
    }
}

/// A pool filled with a seeded spread of meshes (8 to 40 000 quads, log-uniform) to its first
/// refusal, then every range released in a seeded order, is one free range of the pool's
/// capacity, exact; no range handed out overlapped a live one.
#[test]
fn a_released_pool_is_one_free_range() {
    const CAPACITY: u32 = 4_000_000;
    let mut r = QuadRanges::new(CAPACITY);
    let mut live = Live::default();
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut held = Vec::new();
    loop {
        let n = (8.0 * 5000f64.powf(uniform(&mut seed))) as u32;
        let Some(first) = r.alloc(n) else {
            break;
        };
        live.take(&r, first, n);
        held.push((first, n));
    }
    assert!(held.len() > 100, "{} ranges", held.len());
    for i in (1..held.len()).rev() {
        let j = (uniform(&mut seed) * (i + 1) as f64) as usize;
        held.swap(i, j);
    }
    for &(first, n) in &held {
        r.release(first, n);
    }
    assert_eq!(r.live, 0);
    assert_eq!(r.free, BTreeMap::from([(0, CAPACITY)]));
    assert_eq!(r.by_size, BTreeSet::from([(CAPACITY, 0)]));
}

/// A pool filled with ranges of the smallest bin, all released, serves meshes of 40 000
/// quads: exactly the capacity over their range, rounded down (a free list a bin serves none:
/// its freed ranges are the smallest bin's); no range handed out overlapped a live one.
#[test]
fn a_released_pool_serves_another_size() {
    const CAPACITY: u32 = 1_000_000;
    let mut r = QuadRanges::new(CAPACITY);
    let mut live = Live::default();
    let mut held = Vec::new();
    while let Some(first) = r.alloc(QUAD_BIN_MIN) {
        live.take(&r, first, QUAD_BIN_MIN);
        held.push(first);
    }
    assert_eq!(held.len() as u32, CAPACITY / QUAD_BIN_MIN);
    for &first in &held {
        r.release(first, QUAD_BIN_MIN);
    }
    let mut live = Live::default();
    let mut served = 0;
    while let Some(first) = r.alloc(40_000) {
        live.take(&r, first, 40_000);
        served += 1;
    }
    assert_eq!(served, CAPACITY / range_quads(40_000).expect("a bin"));
}

/// The upload order's key (ADR-0116), around focus chunk (0, 0, 0) looking along +x with a
/// cone of 60 degrees, three levels drawn: a chunk in view sorts before one out of view
/// whatever their levels; in view the coarsest level first; the coarsest level nearest first
/// with no fallback term, where a finer level's chunk inside its start sorts after its ring;
/// and with no view every chunk is in view. With two levels drawn, level 2 is the coarsest.
#[test]
fn the_upload_order_is_in_view_then_coarsest_then_ring() {
    let view = StreamView::new([16384, 0, 0], 8192);
    let switch = [192.0f32, 480.0, 960.0, f32::MAX, f32::MAX, 2560.0].map(f32::to_bits);
    let at: OrderAt = ([0; 3], switch, Some(view), 3);
    let key = |level, chunk: [i32; 3], at| order_key(ClipCoord::new(level, chunk), at);
    // Ahead: level 3's chunk at the focus (inside its start) and four chunks out; level 1's
    // at the focus and eight out. Behind: the same mirrored in x.
    let (near3, far3) = (key(3, [0, 0, 0], at), key(3, [4, 0, 0], at));
    let (near1, far1) = (key(1, [0, 0, 0], at), key(1, [8, 0, 0], at));
    let (back3, back1) = (key(3, [-5, 0, 0], at), key(1, [-9, 0, 0], at));
    assert_eq!(
        (near3.0, far3.0, near1.0, far1.0),
        (false, false, false, false)
    );
    assert_eq!((back3.0, back1.0), (true, true));
    assert_eq!(
        (near3.2, far3.2, near3.3, far3.3),
        (0, 0, false, false),
        "no margin or fallback at the coarsest"
    );
    assert_eq!((near1.3, far1.3), (true, false));
    let mut order = [back1, far1, near1, back3, far3, near3];
    order.sort();
    assert_eq!(order, [near3, far3, far1, near1, back3, back1]);

    // A sweep toward -x of 4096 voxels (ADR-0119): the coarsest level's chunk behind is a
    // caster, after the coarsest in view and before level 1's; level 1's behind stays out.
    let swept: OrderAt = (
        [0; 3],
        switch,
        Some(view.with_sweep([-16384, 0, 0], 4096)),
        3,
    );
    let (cast3, out1) = (key(3, [-5, 0, 0], swept), key(1, [-9, 0, 0], swept));
    assert_eq!((cast3.0, cast3.2, out1.0), (false, 2, true));
    let mut order = [
        out1,
        key(1, [8, 0, 0], swept),
        cast3,
        key(3, [4, 0, 0], swept),
    ];
    order.sort();
    assert_eq!(order, [far3, cast3, far1, back1]);
    assert_eq!(key(3, [-5, 0, 0], swept).4, back3.4);

    // Exact frustum inside the widened cone (Plan 0161): frustum chunks (band 0) sort before
    // turn-margin chunks (band 1), both before casters (band 2).
    let q = |v: f64| (v * 16384.0).round() as i32;
    let t = (25.0_f64.to_radians()).tan();
    let inv = 1.0 / (1.0 + t * t).sqrt();
    let frust = view.with_frustum([
        [q(t * inv), q(inv), 0],
        [q(t * inv), q(-inv), 0],
        [q(t * inv), 0, q(inv)],
        [q(t * inv), 0, q(-inv)],
    ]);
    let frust_at: OrderAt = ([0; 3], switch, Some(frust), 3);
    let in_frust = key(3, [4, 0, 0], frust_at);
    let in_margin = key(3, [4, 4, 0], frust_at);
    assert_eq!((in_frust.0, in_frust.2), (false, 0));
    assert_eq!((in_margin.0, in_margin.2), (false, 1));
    assert!(in_frust < in_margin);

    let none: OrderAt = ([0; 3], switch, None, 3);
    assert!(!key(3, [-5, 0, 0], none).0 && !key(1, [-9, 0, 0], none).0);
    let two: OrderAt = ([0; 3], switch, Some(view), 2);
    assert!(!key(2, [0, 0, 0], two).3, "level 2 is the coarsest of two");
    assert!(key(2, [0, 0, 0], at).3, "and a fallback under level 3");
}

/// Plan 0201 Phase 2: `clip_past_far_limit` flags L5 chunks strictly beyond `far_limit`
/// (`40,960` voxels) while keeping chunks crossing `far_limit`; `clip_inside_finer_ring`
/// flags chunks strictly inside the conservative raster start while preserving chunks that
/// overlap the inter-level dissolve band; and 5-level far VRAM reservation stays `<= 680 MB`.
#[test]
fn eviction_bounds_and_five_level_far_vram_budget() {
    let focus = [0, 0, 0];
    let switch = [864.0, 1856.0, 3712.0, 7424.0, 14848.0, 40960.0];

    // L5 chunk at x = 21 starts at 21 * 2048 = 43,008 -> nearest from focus box [0, 64] is
    // 43,008 - 64 = 42,944 > 40,960 -> strictly past far_limit.
    assert!(sync::clip_past_far_limit(
        ClipCoord::new(5, [21, 0, 0]),
        focus,
        &switch
    ));
    // L5 chunk at x = 19 spans [38,912, 40,960] -> nearest < 40,960 -> inside far_limit.
    assert!(!sync::clip_past_far_limit(
        ClipCoord::new(5, [19, 0, 0]),
        focus,
        &switch
    ));

    // Inner chunks strictly inside conservative raster_start are eligible for covered eviction,
    // while chunks overlapping the dissolve band `[raster_start, switch[k - 1]]` are never
    // suppressed.
    assert!(sync::clip_inside_finer_ring(
        ClipCoord::new(1, [0, 0, 0]),
        focus,
        &switch,
        5
    ));
    assert!(!sync::clip_inside_finer_ring(
        ClipCoord::new(1, [5, 0, 0]),
        focus,
        &switch,
        5
    ));
    assert!(sync::clip_inside_finer_ring(
        ClipCoord::new(2, [0, 0, 0]),
        focus,
        &switch,
        5
    ));
    assert!(sync::clip_inside_finer_ring(
        ClipCoord::new(5, [0, 0, 0]),
        focus,
        &switch,
        5
    ));
    assert!(!sync::clip_inside_finer_ring(
        ClipCoord::new(5, [7, 0, 0]),
        focus,
        &switch,
        5
    ));

    // 5-level reserved far VRAM at clip_window = 23 (W = 47, 1504^2 columns/store) and 60 M
    // MeshPool quads stays <= 680 MB (<= 0.72 GB, docs/nfr.md §3).
    let w = 2 * 23 + 1; // 47
    let side = (w * columns::COLUMN_CELLS) as u32; // 1504
    let col_bytes = columns::mip_bytes(side, side) * N_LEVELS as u64;
    let store_base = u64::from(side) * u64::from(side) * 8 * N_LEVELS as u64;
    let store_mips =
        (u64::from(side / 2) * u64::from(side / 2) + u64::from(side / 4) * u64::from(side / 4)) * 8;
    let table_bytes =
        (N_LEVELS as u64 * (w as u64).pow(3) + N_LEVELS as u64 * (w as u64).pow(2)) * 4;
    let chunks_bytes = N_LEVELS as u64 * (w as u64).pow(3) * CHUNK_ENTRY_BYTES;
    let pool_bytes = 60_000_000u64 * QUAD_BYTES;
    let total = col_bytes + store_base + store_mips + table_bytes + chunks_bytes + pool_bytes;
    let total_mb = total as f64 / 1_000_000.0;
    assert!(
        total <= 680_000_000,
        "reserved 5-level far VRAM {total_mb:.1} MB exceeds 680 MB cap"
    );
}
