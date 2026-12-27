//! The shapes' row spans against the voxel centres they contain, and the shapes' range checks.

use crate::support;

use support::*;
use svet_world::fixed::FIXED_HALF;
use svet_world::*;

fn center(i: i64) -> i64 {
    i * FIXED_ONE + FIXED_HALF
}

/// The exact set `{x in x_lo..=x_hi : contains(center(x, y, z))}` as a range, or `None` when
/// it is empty. Panics when the set has a gap.
fn contained_range(shape: &Shape, y: i64, z: i64, x_lo: i64, x_hi: i64) -> Option<(i64, i64)> {
    let xs: Vec<i64> = (x_lo..=x_hi)
        .filter(|&x| shape.contains([center(x), center(y), center(z)]))
        .collect();
    let (&first, &last) = (xs.first()?, xs.last()?);
    assert_eq!(
        xs.len() as i64,
        last - first + 1,
        "gap in {shape:?} row {y} {z}"
    );
    Some((first, last))
}

fn seeded_shape(rng: &mut SplitMix64, kind: u64) -> Shape {
    let point = |rng: &mut SplitMix64| Fixed3([0; 3].map(|_| rng.range(-64 * 256, 64 * 256)));
    let radius = |rng: &mut SplitMix64| rng.range(FIXED_ONE, 40 * FIXED_ONE);
    match kind {
        0 => Shape::Sphere {
            c: point(rng),
            r: radius(rng),
        },
        1 => {
            let c = point(rng);
            let lo = [0; 3].map(|_| radius(rng));
            let hi = [0; 3].map(|_| radius(rng));
            Shape::Box_ {
                min: Fixed3([0, 1, 2].map(|k| c.0[k] - lo[k])),
                max: Fixed3([0, 1, 2].map(|k| c.0[k] + hi[k])),
            }
        }
        _ => Shape::Capsule {
            a: point(rng),
            b: point(rng),
            r: radius(rng),
        },
    }
}

/// For 1000 seeded rows over all three shapes, the span equals the exact set of contained
/// centres in the row's window: both `None`, or the same inclusive range.
#[test]
fn row_span_equals_the_set_of_contained_centers() {
    let mut rng = SplitMix64(0x0003_0003);
    let mut spans = 0;
    for i in 0..1000 {
        let shape = seeded_shape(&mut rng, i % 3);
        // Rows within two voxels of the shape's bounds, so most meet the shape and the rest
        // pass just outside it.
        let (lo, hi) = shape.voxel_bounds().unwrap();
        let y = rng.range(lo[1] - 2, hi[1] + 2);
        let z = rng.range(lo[2] - 2, hi[2] + 2);
        // Windows from one voxel wide to wider than the shape, starting anywhere from just
        // before the shape to its far end.
        let x_lo = rng.range(lo[0] - 4, hi[0]);
        let x_hi = x_lo + rng.range(0, hi[0] - lo[0] + 8);
        let expected = contained_range(&shape, y, z, x_lo, x_hi);
        assert_eq!(
            shape.row_span(y, z, x_lo, x_hi),
            expected,
            "row {i}: {shape:?} y {y} z {z} x {x_lo}..={x_hi}"
        );
        spans += usize::from(expected.is_some());
    }
    println!("{spans} of 1000 rows hold a span");
    assert!(spans >= 300, "{spans} rows hold a span");
}

/// A centre exactly on the sphere's surface, `|256 x + 128 - cx| == h`, is inside.
#[test]
fn row_span_includes_the_sphere_boundary() {
    let c = Fixed3([128 + 17, 128, 128]);
    // x = 3: 256 * 3 + 128 - 145 = 751. x = -3: |-768 + 128 - 145| = 785.
    let sphere = |r| Shape::Sphere { c, r };
    assert_eq!(sphere(751).row_span(0, 0, -10, 10), Some((-2, 3)));
    assert_eq!(sphere(750).row_span(0, 0, -10, 10), Some((-2, 2)));
    assert_eq!(sphere(785).row_span(0, 0, -10, 10), Some((-3, 3)));
    // Centred on a voxel, radius 3 voxels: the poles at +-3 are on the surface.
    let s = Shape::Sphere {
        c: center_of_voxel([0, 0, 0]),
        r: 3 * FIXED_ONE,
    };
    assert_eq!(s.row_span(0, 0, -10, 10), Some((-3, 3)));
    assert_eq!(s.row_span(3, 0, -10, 10), Some((0, 0)));
    assert_eq!(s.row_span(3, 1, -10, 10), None);
    // The window clips.
    assert_eq!(s.row_span(0, 0, 1, 10), Some((1, 3)));
    assert_eq!(s.row_span(0, 0, 4, 10), None);
}

/// For 1000 seeded capsule rows (radius 1 to 40 voxels, ends within ±64 voxels, including
/// segments parallel to `x` and degenerate segments of length 0, and the extremes of those
/// ranges), the span equals the exact set of contained centres in the row's window.
#[test]
fn capsule_row_span_equals_the_set_of_contained_centers() {
    let mut rng = SplitMix64(0x0014_0004);
    let point = |rng: &mut SplitMix64| [0; 3].map(|_| rng.range(-64 * 256, 64 * 256));
    let (mut spans, mut parallel, mut points) = (0, 0, 0);
    for i in 0..1000 {
        let a = match i % 50 {
            // The corners of the range.
            0 => [-64 * 256; 3],
            1 => [64 * 256; 3],
            _ => point(&mut rng),
        };
        let b = match i % 6 {
            0 => a,
            1 | 2 => [rng.range(-64 * 256, 64 * 256), a[1], a[2]],
            _ => match i % 50 {
                0 => [64 * 256; 3],
                1 => [-64 * 256; 3],
                _ => point(&mut rng),
            },
        };
        let r = match i % 25 {
            0 => FIXED_ONE,
            1 => 40 * FIXED_ONE,
            _ => rng.range(FIXED_ONE, 40 * FIXED_ONE),
        };
        let shape = Shape::Capsule {
            a: Fixed3(a),
            b: Fixed3(b),
            r,
        };
        parallel += usize::from(a[1] == b[1] && a[2] == b[2] && a != b);
        points += usize::from(a == b);
        let (lo, hi) = shape.voxel_bounds().unwrap();
        let y = rng.range(lo[1] - 2, hi[1] + 2);
        let z = rng.range(lo[2] - 2, hi[2] + 2);
        let x_lo = rng.range(lo[0] - 4, hi[0]);
        let x_hi = x_lo + rng.range(0, hi[0] - lo[0] + 8);
        let expected = contained_range(&shape, y, z, x_lo, x_hi);
        assert_eq!(
            shape.row_span(y, z, x_lo, x_hi),
            expected,
            "row {i}: {shape:?} y {y} z {z} x {x_lo}..={x_hi}"
        );
        spans += usize::from(expected.is_some());
    }
    println!("{spans} of 1000 rows hold a span; {parallel} parallel to x, {points} points");
    assert!(spans >= 300, "{spans} rows hold a span");
    assert!(
        parallel >= 300 && points >= 150,
        "{parallel} parallel, {points} points"
    );
}

const LIMIT: i64 = 1 << 30;

/// The documented range: inclusive at `±2^30` fixed units on every coordinate and radius,
/// and `2^30` per axis of a capsule's `b - a`. The edit extent is lifted so the other checks
/// show on their own.
#[test]
fn shapes_are_checked_against_the_documented_range() {
    assert_eq!(WorldLimits::default(), WorldLimits::DEFAULT);
    let limits = WorldLimits {
        edit_axis_max: u32::MAX,
        ..WorldLimits::DEFAULT
    };
    let o = Fixed3([0; 3]);
    let refused = |what| Err(EditError::OutOfRange { what });

    assert_eq!(Shape::Sphere { c: o, r: LIMIT }.check(&limits), Ok(()));
    assert_eq!(
        Shape::Sphere { c: o, r: LIMIT + 1 }.check(&limits),
        refused(Field::Radius)
    );
    assert_eq!(
        Shape::Sphere { c: o, r: i64::MAX }.check(&limits),
        refused(Field::Radius)
    );
    assert_eq!(
        Shape::Sphere {
            c: Fixed3([0, LIMIT + 1, 0]),
            r: 1
        }
        .check(&limits),
        refused(Field::Coord)
    );

    let box_ = |min: [i64; 3], max: [i64; 3]| Shape::Box_ {
        min: Fixed3(min),
        max: Fixed3(max),
    };
    assert_eq!(box_([-LIMIT; 3], [LIMIT; 3]).check(&limits), Ok(()));
    assert_eq!(
        box_([0; 3], [i64::MIN, 0, 0]).check(&limits),
        refused(Field::Coord)
    );
    // A reversed box is in range; it is empty, not refused.
    assert_eq!(box_([LIMIT; 3], [-LIMIT; 3]).check(&limits), Ok(()));
    assert_eq!(box_([LIMIT; 3], [-LIMIT; 3]).voxel_bounds(), None);

    let capsule = |a: [i64; 3], b: [i64; 3], r| Shape::Capsule {
        a: Fixed3(a),
        b: Fixed3(b),
        r,
    };
    let half = LIMIT / 2;
    assert_eq!(capsule([-half; 3], [half; 3], LIMIT).check(&limits), Ok(()));
    assert_eq!(
        capsule([-LIMIT, 0, 0], [LIMIT, 0, 0], 256).check(&limits),
        refused(Field::CapsuleLength)
    );
    assert_eq!(
        capsule([0; 3], [0, 0, LIMIT + 1], 256).check(&limits),
        refused(Field::Coord)
    );
    assert_eq!(
        capsule([0; 3], [256; 3], LIMIT + 1).check(&limits),
        refused(Field::Radius)
    );

    // Under the default limits the same in-range sphere is refused for its extent.
    assert_eq!(
        Shape::Sphere { c: o, r: LIMIT }.check(&WorldLimits::DEFAULT),
        refused(Field::EditExtent)
    );
}

/// The extreme accepted capsule (ends `[-2^29; 3]` and `[2^29; 3]`, radius `2^30`): the
/// inside test and the row solver on the eight corner centres of its voxel bounds and on its
/// midpoint run without `i128` overflow (this test panics on overflow in a debug build);
/// the midpoint is inside and the corners are outside.
#[test]
fn the_extreme_accepted_capsule_does_not_overflow() {
    let half = LIMIT / 2;
    let shape = Shape::Capsule {
        a: Fixed3([-half; 3]),
        b: Fixed3([half; 3]),
        r: LIMIT,
    };
    let limits = WorldLimits {
        edit_axis_max: u32::MAX,
        ..WorldLimits::DEFAULT
    };
    assert_eq!(shape.check(&limits), Ok(()));
    let (lo, hi) = shape.voxel_bounds().unwrap();
    let check = |v: [i64; 3], inside: bool| {
        assert_eq!(shape.contains(v.map(center)), inside, "{v:?}");
        let span = shape.row_span(v[1], v[2], v[0], v[0]);
        assert_eq!(span, inside.then_some((v[0], v[0])), "{v:?}");
    };
    for i in 0..8 {
        let v = [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] });
        check(v, false);
    }
    check([0, 1, 2].map(|k| (lo[k] + hi[k]).div_euclid(2)), true);
}

/// Checks that a prefab is watertight (every air cell reaches the box exterior via 6-neighbours),
/// has a single 6-connected solid component, and rests flush at `z = 0`.
fn assert_watertight_six_connected_flush(p: &Prefab, label: &str) {
    let sz = p.size();
    assert!(
        sz[0] > 0 && sz[1] > 0 && sz[2] > 0,
        "{label}: empty prefab bounds"
    );
    let mut base_count = 0usize;
    let mut total_solid = 0usize;
    let mut first_solid: Option<[i32; 3]> = None;
    for z in 0..sz[2] as i32 {
        for y in 0..sz[1] as i32 {
            for x in 0..sz[0] as i32 {
                if p.get([x, y, z]).is_some() {
                    total_solid += 1;
                    if z == 0 {
                        base_count += 1;
                    }
                    if first_solid.is_none() {
                        first_solid = Some([x, y, z]);
                    }
                }
            }
        }
    }
    assert!(total_solid > 0, "{label}: zero solid voxels");
    assert!(
        base_count > 0,
        "{label}: does not rest flush at z = 0 (base_count = 0)"
    );

    // 6-connected BFS over solid voxels.
    let n = (sz[0] * sz[1] * sz[2]) as usize;
    let idx = |v: [i32; 3]| -> usize {
        v[0] as usize + sz[0] as usize * (v[1] as usize + sz[1] as usize * v[2] as usize)
    };
    let mut seen = vec![false; n];
    let mut q = std::collections::VecDeque::new();
    let start = first_solid.unwrap();
    seen[idx(start)] = true;
    q.push_back(start);
    let mut reached_solid = 0usize;
    while let Some(v) = q.pop_front() {
        reached_solid += 1;
        for d in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let u = [v[0] + d[0], v[1] + d[1], v[2] + d[2]];
            if (0..3).all(|k| u[k] >= 0 && u[k] < sz[k] as i32) {
                let ui = idx(u);
                if !seen[ui] && p.get(u).is_some() {
                    seen[ui] = true;
                    q.push_back(u);
                }
            }
        }
    }
    assert_eq!(
        reached_solid, total_solid,
        "{label}: solid voxels are not 6-connected ({reached_solid} of {total_solid})"
    );

    // 6-connected BFS from box-boundary air cells must reach every air cell (watertight).
    let mut air_seen = vec![false; n];
    let mut aq = std::collections::VecDeque::new();
    let mut total_air = 0usize;
    for z in 0..sz[2] as i32 {
        for y in 0..sz[1] as i32 {
            for x in 0..sz[0] as i32 {
                if p.get([x, y, z]).is_none() {
                    total_air += 1;
                    let on_edge = x == 0
                        || y == 0
                        || z == 0
                        || x + 1 == sz[0] as i32
                        || y + 1 == sz[1] as i32
                        || z + 1 == sz[2] as i32;
                    if on_edge {
                        let ui = idx([x, y, z]);
                        air_seen[ui] = true;
                        aq.push_back([x, y, z]);
                    }
                }
            }
        }
    }
    let mut reached_air = 0usize;
    while let Some(v) = aq.pop_front() {
        reached_air += 1;
        for d in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let u = [v[0] + d[0], v[1] + d[1], v[2] + d[2]];
            if (0..3).all(|k| u[k] >= 0 && u[k] < sz[k] as i32) {
                let ui = idx(u);
                if !air_seen[ui] && p.get(u).is_none() {
                    air_seen[ui] = true;
                    aq.push_back(u);
                }
            }
        }
    }
    assert_eq!(
        reached_air, total_air,
        "{label}: enclosed air pockets found ({reached_air} of {total_air} air cells reached)"
    );
}

/// Plan 0200 Phase 1: `StoneField` builds watertight, 6-connected erratic boulders,
/// horizontal-bedding outcrops and `0.22x` damped-bedding scree clasts resting flush at `z = 0`.
#[test]
fn stone_field_builds_watertight_erratic_outcrop_and_damped_scree() {
    use svet_world::shape::{StoneSpec, stone_boulder};

    let erratic_spec = StoneSpec {
        seed: 17,
        radii: [10, 8, 7],
        cuts: 6,
        strata_period: 0,
        strata_ledge_q8: 0,
        strata_weight_q8: 0,
        primary: 1,
        band: None,
    };
    let erratic = stone_boulder(&erratic_spec);
    assert_eq!(erratic.id(), stone_boulder(&erratic_spec).id());
    assert_watertight_six_connected_flush(&erratic, "erratic");

    // Angular cuts carve volume compared to an uncut rounded cobble of identical radii.
    let smooth = stone_boulder(&StoneSpec {
        cuts: 0,
        ..erratic_spec
    });
    assert_watertight_six_connected_flush(&smooth, "smooth");
    assert!(
        erratic.written_count() < smooth.written_count(),
        "planar cuts should carve facets ({} vs {})",
        erratic.written_count(),
        smooth.written_count()
    );

    // Horizontal-bedding outcrop carries distinct continuous secondary bands.
    let outcrop = stone_boulder(&StoneSpec {
        seed: 23,
        radii: [12, 10, 9],
        cuts: 3,
        strata_period: 3,
        strata_ledge_q8: 44,
        strata_weight_q8: 255,
        primary: 1,
        band: Some(2),
    });
    assert_watertight_six_connected_flush(&outcrop, "outcrop");
    let (mut out_pri, mut out_band) = (0usize, 0usize);
    outcrop.for_each_written(|_, m| {
        if m == 1 {
            out_pri += 1;
        } else if m == 2 {
            out_band += 1;
        }
    });
    assert!(
        out_band * 100 / (out_pri + out_band) >= 22,
        "outcrop bedding bands too sparse: {out_band} / {}",
        out_pri + out_band
    );

    // Damped-bedding (`0.22x` = 56/256) scree block suppresses secondary band share well below
    // full horizontal bedding so rotated blocks never read as sawn wood grain.
    let scree = stone_boulder(&StoneSpec {
        seed: 31,
        radii: [7, 6, 5],
        cuts: 5,
        strata_period: 3,
        strata_ledge_q8: 36,
        strata_weight_q8: 56,
        primary: 1,
        band: Some(2),
    });
    assert_watertight_six_connected_flush(&scree, "scree");
    let (mut sc_pri, mut sc_band) = (0usize, 0usize);
    scree.for_each_written(|_, m| {
        if m == 1 {
            sc_pri += 1;
        } else if m == 2 {
            sc_band += 1;
        }
    });
    let sc_pct = sc_band * 100 / (sc_pri + sc_band).max(1);
    assert!(
        sc_pct <= 15,
        "damped 0.22x scree band share too high ({sc_pct}%): {sc_band} / {}",
        sc_pri + sc_band
    );
}

/// Plan 0200 Phase 1: `vessel` builds hollow wavy-rimmed bowls and deterministic revolved forms;
/// `frond` builds arched pinnate blades with distinct spine and blade materials resting at `z = 0`.
#[test]
fn vessel_and_frond_builders_are_deterministic_and_well_formed() {
    use svet_world::shape::{FrondSpec, VesselRing, VesselSpec, frond, vessel};

    let rings = [
        VesselRing {
            z: 0,
            outer_q8: 2 * 256,
            inner_q8: 0,
            material: 1,
        },
        VesselRing {
            z: 3,
            outer_q8: 3 * 256,
            inner_q8: 0,
            material: 1,
        },
        VesselRing {
            z: 5,
            outer_q8: 6 * 256,
            inner_q8: 4 * 256,
            material: 2,
        },
        VesselRing {
            z: 10,
            outer_q8: 8 * 256,
            inner_q8: 6 * 256 + 128,
            material: 2,
        },
    ];
    let spec = VesselSpec {
        seed: 7,
        rings: &rings,
        wave_harmonic: 3,
        wave_amp_q8: 220,
        wave2_harmonic: 5,
        wave2_amp_q8: 120,
        rim_wave_q8: 320,
        lean_q8: [0, 0],
        cap_dimple_q8: 0,
        inner_material: Some(3),
    };
    let cup = vessel(&spec);
    assert_eq!(cup.id(), vessel(&spec).id());
    let sz = cup.size();
    // Hollow centre at upper bowl height.
    assert!(
        cup.get([sz[0] as i32 / 2, sz[1] as i32 / 2, 8]).is_none(),
        "hollow vessel centre must stay air"
    );
    let mut saw_inner = false;
    let mut saw_base = false;
    cup.for_each_written(|l, m| {
        if l[2] == 0 {
            saw_base = true;
        }
        if m == 3 {
            saw_inner = true;
        }
    });
    assert!(saw_base && saw_inner, "vessel missing base or inner lining");

    let fspec = FrondSpec {
        seed: 11,
        length: 12,
        arch_height: 6,
        tip_droop: 4,
        azimuth_256: 32,
        pinna_width: 3,
        pinna_step: 2,
        v_bank_q8: 64,
        spine_material: 4,
        blade_material: 5,
    };
    let f = frond(&fspec);
    assert_eq!(f.id(), frond(&fspec).id());
    let (mut spine, mut blade, mut at_z0) = (0usize, 0usize, 0usize);
    f.for_each_written(|l, m| {
        if l[2] == 0 {
            at_z0 += 1;
        }
        if m == 4 {
            spine += 1;
        } else if m == 5 {
            blade += 1;
        }
    });
    assert!(
        spine >= 8 && blade >= 20 && at_z0 > 0,
        "frond geometry degenerate: spine={spine}, blade={blade}, z0={at_z0}"
    );
}
