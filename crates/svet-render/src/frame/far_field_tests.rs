//! Unit tests for the far field's haze walk, direction runs, visible chunk partitioning and
//! raster shader validation.

use super::*;

/// The haze walk's bound: from any point of the focus chunk's coarsest clip chunk (the
/// window's centre) along a seeded spread of directions, with every entry present and no
/// stop, a walk leaves the window before its cap of twice the window's edge, and with the
/// chunk it starts in absent it marks at step 0.
#[test]
fn the_haze_walk_leaves_the_window_inside_its_cap() {
    for (k, r) in [(1u8, 16), (3, 22), (3, 4)] {
        let w = 2 * r + 1;
        let span = (64u32 << k) as f32;
        let min = [-r; 3];
        let mut seed = 0x9e37_79b9_u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut most = 0;
        for _ in 0..20_000 {
            let o = [next(), next(), next()].map(|v| v * span);
            let d = [next(), next(), next()].map(|v| v * 2.0 - 1.0);
            let n = d.iter().map(|v| v * v).sum::<f32>().sqrt();
            if n < 1e-3 {
                continue;
            }
            let d = d.map(|v| v / n);
            let (marked, steps) = haze_walk(o, d, f32::MAX, (k, w, min), |_| 0);
            assert!(!marked);
            assert!(steps < 2 * w as u32, "{steps} steps of {w} along {d:?}");
            most = most.max(steps);
            let all_absent = |_| crate::gpu_world::ABSENT;
            assert_eq!(
                haze_walk(o, d, f32::MAX, (k, w, min), all_absent),
                (true, 0)
            );
        }
        assert!(
            most > w as u32,
            "a diagonal crosses more than an edge: {most}"
        );
    }
}

/// A chunk at level 1 with `n` quads in each sign-major slot (`[-X, -Y, -Z, +X, +Y, +Z]`);
/// on every axis its `-` faces' highest plane is at 110 and its `+` faces' lowest at 100.
fn chunk_of(n: [u32; 6]) -> DrawChunk {
    let mut ends = n;
    for s in 1..6 {
        ends[s] += ends[s - 1];
    }
    DrawChunk {
        first: 40,
        ends,
        plane: [110.0, 110.0, 110.0, 100.0, 100.0, 100.0],
        slot: 0,
        level: 1,
        chunk: [0; 3],
        min: [100.0; 3],
        max: [110.0; 3],
    }
}

fn runs(d: &DrawChunk, eye: [f32; 3], all: bool) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    facing_runs(d, eye, if all { u32::MAX } else { 0 }, |a, b| {
        out.push((a, b))
    });
    out
}

/// The directions drawn from an eye in sign-major run order (`slot = 3 * dir + axis`): off a
/// corner the three toward it, joined where adjacent, averaging `14 / 8 = 1.75` runs across
/// the 8 octants (down from `2.5` in axis-major order); between the two planes of an axis
/// both of its directions; a direction is kept to one cell (2 voxels at level 1) behind its
/// plane and no further; an empty direction joins its neighbours; all six are one run, and so
/// is a chunk of fewer quads than the count it is drawn whole under.
#[test]
fn the_runs_drawn_are_the_directions_toward_the_eye() {
    // Sign-major slots: 0:-X(1), 1:-Y(2), 2:-Z(3), 3:+X(4), 4:+Y(5), 5:+Z(6)
    // Ends: [1, 3, 6, 10, 15, 21]
    let d = chunk_of([1, 2, 3, 4, 5, 6]);
    assert_eq!(runs(&d, [0.0; 3], false), [(0, 6)]);
    assert_eq!(runs(&d, [200.0; 3], false), [(6, 21)]);
    assert_eq!(runs(&d, [200.0, 0.0, 0.0], false), [(1, 10)]);
    assert_eq!(
        runs(&d, [0.0, 200.0, 0.0], false),
        [(0, 1), (3, 6), (10, 15)]
    );
    assert_eq!(runs(&d, [0.0, 105.0, 0.0], false), [(0, 6), (10, 15)]);
    assert_eq!(runs(&d, [105.0; 3], false), [(0, 21)]);
    assert_eq!(runs(&d, [0.0; 3], true), [(0, 21)]);
    // One cell behind a plane: `+x` (slot 3) at 100 is kept from past 98, `-x` (slot 0) at
    // 110 to under 112.
    assert_eq!(runs(&d, [98.5, 0.0, 0.0], false), [(0, 10)]);
    assert_eq!(runs(&d, [98.0, 0.0, 0.0], false), [(0, 6)]);
    assert_eq!(runs(&d, [111.5, 200.0, 200.0], false), [(0, 1), (6, 21)]);
    assert_eq!(runs(&d, [112.0, 200.0, 200.0], false), [(6, 21)]);
    // All 8 octants: 4 octants merge to 1 run, 2 to 2 runs, 2 to 3 runs -> 14 / 8 = 1.75.
    let mut octant_runs = 0usize;
    for sx in [0.0, 200.0] {
        for sy in [0.0, 200.0] {
            for sz in [0.0, 200.0] {
                octant_runs += runs(&d, [sx, sy, sz], false).len();
            }
        }
    }
    assert_eq!(octant_runs, 14, "14 / 8 = 1.75 runs per octant");
    // Gap: slots 0:-X(1), 2:-Z(3), 5:+Z(6) -> ends [1, 1, 4, 4, 4, 10]
    let gap = chunk_of([1, 0, 3, 0, 0, 6]);
    assert_eq!(runs(&gap, [0.0; 3], false), [(0, 4)]);
    assert_eq!(runs(&gap, [200.0; 3], false), [(4, 10)]);
    let mut whole = Vec::new();
    facing_runs(&gap, [200.0; 3], 11, |a, b| whole.push((a, b)));
    assert_eq!(whole, [(0, 10)]);
    assert_eq!(runs(&chunk_of([0; 6]), [0.0; 3], true), []);
}

/// `partition_visible` puts chunks strictly inside `[start, end)` into `interior` sorted
/// front-to-back by `near` and puts boundary-crossing chunks into `boundary`.
#[test]
fn visible_chunks_split_interior_front_to_back_and_boundary() {
    let v = View {
        origin: [0.0, 0.0, 0.0],
        right: [0.0, -1.0, 0.0],
        up: [0.0, 0.0, 1.0],
        fwd: [1.0, 0.0, 0.0],
        tan_left: 1.0,
        tan_right: 1.0,
        tan_up: 1.0,
        tan_down: 1.0,
        aspect: 1.0,
        rect: [0, 0, 64, 64],
        unit_scale: 1.0,
        unit_offset: 0.0,
        jitter: [0.0, 0.0],
        ..View::default()
    };
    let far_switch = [100.0, 450.0, 900.0, f32::MAX, f32::MAX, 2000.0];
    let bounds = (
        [100.0, 400.0, 800.0, f32::MAX, f32::MAX, 2000.0],
        [450.0, 900.0, 2000.0, 2000.0, 2000.0, 2000.0],
    );
    let ru = raster_uniform(&v, [64, 64], bounds, 0.0, [-8, -8, -8], [16, 16, 16]);
    let mk = |slot: u32, x0: f32, x1: f32| DrawChunk {
        slot,
        min: [x0, -10.0, -10.0],
        max: [x1, 10.0, 10.0],
        ..chunk_of([1; 6])
    };
    let chunks = [
        mk(0, 20.0, 80.0), // wholly inside start=100 -> culled when finer_mirrored, held in boundary when not
        mk(1, 50.0, 150.0), // crosses start=100 -> boundary
        mk(2, 300.0, 350.0), // interior, near=300
        mk(3, 150.0, 200.0), // interior, near=150
        mk(4, 420.0, 500.0), // crosses end=450 -> boundary
        mk(5, 500.0, 600.0), // past end=450 -> culled
    ];
    let vis = partition_visible(
        chunks.iter().copied(),
        &ru,
        bounds,
        far_switch,
        0.0,
        3,
        |_, _| true,
    );
    let int_slots: Vec<u32> = vis.interior[0].iter().map(|d| d.slot).collect();
    let bnd_slots: Vec<u32> = vis.boundary[0].iter().map(|d| d.slot).collect();
    assert_eq!(int_slots, [3, 2], "interior sorted front-to-back by near");
    assert_eq!(
        bnd_slots,
        [1, 4],
        "boundary sorted front-to-back by near; slot 0 culled when level-0 children mirrored"
    );

    // Plan 0161 Phase 2: when a level-1 chunk's level-0 children are not all mirrored, a
    // level-1 chunk wholly inside `start[0]` stays in `boundary[0]` (`RING_CLIP = true`).
    let held = partition_visible(
        chunks.iter().copied(),
        &ru,
        bounds,
        far_switch,
        0.0,
        3,
        |k, _| k != 1,
    );
    let held_bnd: Vec<u32> = held.boundary[0].iter().map(|d| d.slot).collect();
    assert_eq!(held_bnd, [0, 1, 4], "unmirrored level-0 keeps slot 0 held");

    // Plan 0166 Phase 3: with an active dissolve band (`b1 = min(96, 0.25 * 350) = 87.5`,
    // `outer_safe = 450 - 87.5 - 32 = 330.5`), a chunk at `360..400` overlaps the outer L1->L2
    // dissolve band and moves into `boundary` so `fs_clip` runs the cell-hash dissolve.
    let dis_chunks = [mk(3, 150.0, 200.0), mk(6, 360.0, 400.0)];
    let vis_dissolve = partition_visible(
        dis_chunks.into_iter(),
        &ru,
        bounds,
        far_switch,
        64.0,
        3,
        |_, _| true,
    );
    let dis_int: Vec<u32> = vis_dissolve.interior[0].iter().map(|d| d.slot).collect();
    let dis_bnd: Vec<u32> = vis_dissolve.boundary[0].iter().map(|d| d.slot).collect();
    assert_eq!(dis_int, [3]);
    assert_eq!(dis_bnd, [6], "slot 6 overlaps outer dissolve band");
}

/// The raster pass's source parses and validates under naga.
#[test]
fn the_raster_source_validates() {
    let module = wgpu::naga::front::wgsl::parse_str(&raster_source()).expect("parses");
    wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .expect("validates");
}
