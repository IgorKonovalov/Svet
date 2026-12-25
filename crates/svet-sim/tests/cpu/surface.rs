//! The surface mover's contracts: rounding convex and concave edges, falling when the
//! surface is dug away, landing, depenetration, and the probe ahead. `run_surface` asserts the
//! sphere never overlaps the world after any tick.

use crate::support;

use support::*;
use svet_sim::arc::shortest_arc;
use svet_sim::*;
use svet_world::fixed::isqrt;
use svet_world::*;

fn mover() -> SurfaceMover {
    SurfaceMover::new(surface_params())
}

/// Ticks (counting from 1) whose event is `e`.
fn ticks_of(steps: &[SurfaceStep], e: SurfaceEvent) -> Vec<u32> {
    (1..)
        .zip(steps)
        .filter(|(_, s)| s.r.event == Some(e))
        .map(|(t, _)| t)
        .collect()
}

/// The runs of equal normal, in order: `(normal, first tick, length)`.
fn normal_runs(steps: &[SurfaceStep]) -> Vec<([i64; 3], u32, u32)> {
    let mut runs: Vec<([i64; 3], u32, u32)> = Vec::new();
    for (t, s) in (1..).zip(steps) {
        match runs.last_mut() {
            Some((n, _, len)) if *n == s.s.normal => *len += 1,
            _ => runs.push((s.s.normal, t, 1)),
        }
    }
    runs
}

/// The runs of an axis normal, in order: `(normal, length)`.
fn axis_runs(steps: &[SurfaceStep]) -> Vec<([i64; 3], u32)> {
    normal_runs(steps)
        .into_iter()
        .filter(|(n, _, _)| n.iter().filter(|c| **c != 0).count() == 1)
        .map(|(n, _, len)| (n, len))
        .collect()
}

/// Carves the voxel box `[lo, hi)`.
fn carve(writer: &mut WorldWriter, lo: [i64; 3], hi: [i64; 3]) {
    writer
        .apply(&EditOp::box_(
            Fixed3(lo.map(|v| v * 256)),
            Fixed3(hi.map(|v| v * 256)),
            Mode::Carve,
        ))
        .expect("the carve applies");
}

/// The walking skeleton: a crawler on the cube rounds its four edges in the xz plane, one
/// lap and a half in 400 ticks, never leaving the plane `y = 24` and never letting go.
#[test]
fn a_crawler_rounds_the_cube() {
    let world = cube();
    let mut st = SurfaceState::new(Fixed3([6144, 6144, 8448]), [0, 0, 256], [256, 0, 0]);
    let steps = run_surface(&world, &mover(), &mut st, 400, crawl(64));
    // Between the axis runs the normal is diagonal: the edges being rounded.
    let runs = axis_runs(&steps);
    let normals: Vec<_> = runs.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        normals[..5],
        [
            [0, 0, 256],
            [256, 0, 0],
            [0, 0, -256],
            [-256, 0, 0],
            [0, 0, 256]
        ]
    );
    assert!(runs[1..5].iter().all(|(_, len)| *len >= 40), "{runs:?}");
    assert!(
        steps
            .iter()
            .all(|s| s.s.center.0[1] == 6144 && s.s.attached)
    );
    eprintln!("convex ticks {:?}", ticks_of(&steps, SurfaceEvent::Convex));
}

/// A crawler walking into F2's wall takes the wall's normal, climbs it, rounds its top and
/// comes down the far side onto the floor.
#[test]
fn a_crawler_climbs_the_wall_it_runs_into() {
    let world = f2();
    let mut st = SurfaceState::new(Fixed3([2560, 2560, 256]), [0, 0, 256], [256, 0, 0]);
    let steps = run_surface(&world, &mover(), &mut st, 600, crawl(64));
    let concave = ticks_of(&steps, SurfaceEvent::Concave);
    // Tick 36's sweep ends touching the wall having spent its delta, which reports no contact;
    // tick 37's sweep is stopped at once.
    assert_eq!(concave[0], 37);
    let at = |t: u32| &steps[t as usize - 1].s;
    assert_eq!(at(37).normal, [-256, 0, 0]);
    assert_eq!(at(37).forward, [0, 0, 256]);
    // The event tick slides the rest of its move up the wall: 100 moving ticks, 37 to 136.
    assert_eq!(at(37 + 99).center, Fixed3([4864, 2560, 6656]));
    let runs = normal_runs(&steps);
    let top = runs
        .iter()
        .position(|(n, t, len)| *n == [0, 0, 256] && *t > 37 && *len >= 4)
        .expect("the wall's top");
    assert!(runs[top + 1..].iter().any(|(n, _, _)| *n == [256, 0, 0]));
    let end = at(600);
    assert_eq!(end.normal, [0, 0, 256]);
    assert_eq!(end.center.0[2], 256);
    assert!(end.center.0[0] > 22 * 256 + 256 && end.attached);
}

/// A crawler under the cube follows its ceiling up one voxel when the bottom layer is dug,
/// then falls to the floor when the whole cube goes, and lands.
#[test]
fn a_crawler_falls_when_its_ceiling_is_dug_away() {
    let (mut writer, _residency) = cube_over_floor().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let m = mover();
    let mut st = SurfaceState::new(Fixed3([6144, 6144, 3840]), [0, 0, -256], [256, 0, 0]);
    carve(&mut writer, [16, 16, 16], [32, 32, 17]);
    let one = run_surface(&world, &m, &mut st, 1, crawl(0));
    assert_eq!(st.center, Fixed3([6144, 6144, 4096]));
    assert!(st.attached && st.normal == [0, 0, -256]);
    assert_eq!(one[0].r.event, None);
    carve(&mut writer, [16, 16, 17], [32, 32, 32]);
    let steps = run_surface(&world, &m, &mut st, 30, crawl(0));
    assert_eq!(steps[0].r.event, Some(SurfaceEvent::Detached));
    // Falling ticks count from the detach, which falls too: after `k` the body has dropped
    // `8 k (k + 1)`; 21 drop 3696 and 22 reach the floor's 3840.
    assert_eq!(steps[20].s.center.0[2], 4096 - 3696);
    assert_eq!(steps[21].r.event, Some(SurfaceEvent::Landed(352)));
    let landed = &steps[21].s;
    assert!(landed.attached && landed.normal == [0, 0, 256]);
    assert_eq!(landed.center, Fixed3([6144, 6144, 256]));
    assert!(steps[22..].iter().all(|s| s.s.center == landed.center));
}

/// A body started inside solid is lifted by the first free candidate, or stays embedded.
#[test]
fn a_crawler_never_overlaps_solid() {
    let world = cube();
    let m = mover();
    // Half a voxel into the top face: the first candidate, one voxel up, is free.
    let mut st = SurfaceState::new(Fixed3([6144, 6144, 8320]), [0, 0, 256], [256, 0, 0]);
    let r = m.tick(&world, &mut st, &SurfaceInput::default());
    assert_eq!(r.lifted, Fixed3([0, 0, 256]));
    assert!(!r.embedded && !sphere_overlaps(&world, &m.sphere(st.center.0)));
    // At the cube's centre no candidate within two radii is free.
    let mut st = SurfaceState::new(Fixed3([6144, 6144, 6144]), [0, 0, 256], [256, 0, 0]);
    let r = m.tick(&world, &mut st, &crawl(64)(1));
    assert!(r.embedded);
    assert_eq!(r.moved, Fixed3::default());
    assert_eq!(st.center, Fixed3([6144, 6144, 6144]));
}

#[test]
fn the_probe_reads_the_wall_and_the_drop() {
    let (fwd, up) = ([256, 0, 0], [0, 0, 256]);
    let a = probe_ahead(&f2(), Fixed3([2688, 2688, 128]), fwd, up, 3840, 2560);
    assert_eq!(
        a,
        Ahead {
            wall: Some(2432),
            floor: Some(128)
        }
    );
    let pit = f5();
    let from = Fixed3([11648, 13952, 128]);
    let a = probe_ahead(&pit, from, fwd, up, 2048, 2560);
    assert_eq!(
        a,
        Ahead {
            wall: None,
            floor: Some(2176)
        }
    );
    let a = probe_ahead(&pit, from, fwd, up, 2048, 2048);
    assert_eq!(
        a,
        Ahead {
            wall: None,
            floor: None
        }
    );
}

/// The committed vector of direction pairs `svet-entity`'s `Quat::shortest_arc` shares: 56
/// seeded pairs and eight special ones (equal, antiparallel, axis, zero).
fn arc_pairs() -> Vec<([i64; 3], [i64; 3])> {
    let mut s = 0x0079_A5C0u64;
    let mut next = || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((s >> 33) % 513) as i64 - 256
    };
    let mut out: Vec<_> = (0..56)
        .map(|_| ([next(), next(), next()], [next(), next(), next()]))
        .collect();
    out.extend([
        ([0, 0, 256], [0, 0, 256]),
        ([0, 0, 256], [0, 0, -256]),
        ([181, 0, 181], [-181, 0, -181]),
        ([0, 0, 256], [256, 0, 0]),
        ([-256, 0, 0], [0, 256, 0]),
        ([3, -7, 11], [-3, 7, -11]),
        ([0, 0, 0], [0, 0, 256]),
        ([1 << 30, 5, 0], [0, 1 << 28, 3]),
    ]);
    out
}

#[test]
fn the_sim_and_entity_arcs_agree() {
    let mut h = svet_world::hash::Fnv1a::default();
    for (a, b) in arc_pairs() {
        for c in shortest_arc(a, b) {
            h.write(&c.to_le_bytes());
        }
    }
    // The same constant is pinned in `svet-entity`'s `tests/quat.rs`.
    assert_eq!(
        h.finish(),
        0x08ab_b932_e90a_e5ce,
        "arc hash {:#018x}",
        h.finish()
    );
}

/// A one-voxel crawler on F6's one-voxel staircase leans with the slope: resting on the tread
/// at x = 70 its contact normal is the tread's `(0, 0, 256)`, while its smoothed normal (the
/// gradient `(-6, 0, 6)` at `half` 1) is the staircase's 45 degrees. With `smooth` off the
/// smoothed normal is the contact normal.
#[test]
fn a_crawler_on_the_staircase_leans_with_it() {
    let world = f6();
    let params = SurfaceSettings {
        radius: 128,
        attach_reach: 512,
        smooth: true,
        ..surface_params()
    };
    // Over the tread at x = 70 (its top at z = 10 voxels), a little clear of it; one tick
    // attaches it.
    let start = SurfaceState::new(Fixed3([18048, 2688, 2760]), [0, 0, 256], [256, 0, 0]);
    let mut on = start;
    SurfaceMover::new(params).tick(&world, &mut on, &SurfaceInput::default());
    assert!(on.attached, "{on:?}");
    assert_eq!(on.normal, [0, 0, 256], "{on:?}");
    let s = on.smooth_normal;
    assert!(
        (s[0] + 181).abs() <= 3 && s[1] == 0 && (s[2] - 181).abs() <= 3,
        "{s:?}"
    );
    let mut off = start;
    SurfaceMover::new(SurfaceSettings {
        smooth: false,
        ..params
    })
    .tick(&world, &mut off, &SurfaceInput::default());
    assert!(off.attached, "{off:?}");
    assert_eq!(off.smooth_normal, off.normal);
}

/// A crawler of six voxels' radius (1536 fixed units, 1.5 voxels of reach, 64 units a tick:
/// 15 voxels a second at 60 Hz) on a ramp stepped one voxel at a time in both x and y
/// (solid iff `z < (2x + y) / 5`), its edges and corners grazed at every step: set off in
/// eight headings 45 degrees apart from the ramp's middle, each crawls straight on for 5 s
/// and covers at least 10 voxels in every second, never stopping for a tick. A crawler that
/// stopped against a box it grazed, or in the crease between two steps, turned on the spot.
#[test]
fn a_crawler_on_a_stepped_ramp_keeps_moving() {
    let world = world(|[x, y, z]| z < (2 * x + y).div_euclid(5));
    let params = SurfaceSettings {
        radius: 1536,
        attach_reach: 384,
        speed_max: 64,
        gravity: -16,
        max_fall: 1024,
        smooth: true,
    };
    let m = SurfaceMover::new(params);
    let headings: [[i64; 3]; 8] = [
        [256, 0, 0],
        [181, 181, 0],
        [0, 256, 0],
        [-181, 181, 0],
        [-256, 0, 0],
        [-181, -181, 0],
        [0, -256, 0],
        [181, -181, 0],
    ];
    for f in headings {
        // Over the ramp at (0, 0), a voxel clear of it; the first tick attaches it.
        let mut st = SurfaceState::new(Fixed3([0, 0, 1536 + 256]), [0, 0, 256], f);
        let steps = run_surface(&world, &m, &mut st, 300, crawl(64));
        let still = (1..)
            .zip(&steps)
            .find(|(_, s)| s.r.moved == Fixed3::default());
        assert_eq!(
            still.map(|(t, _)| t),
            None,
            "heading {f:?}: still at a tick"
        );
        for (k, second) in steps.chunks(60).enumerate() {
            let a = second[0].s.center.0;
            let b = second[59].s.center.0;
            let d = isqrt((0..3).map(|i| ((b[i] - a[i]) as i128).pow(2) as u128).sum()) as i64;
            assert!(d >= 10 * 256, "heading {f:?}: second {k} covered {d} units");
            assert!(second.iter().all(|s| s.s.attached), "heading {f:?}: let go");
        }
    }
}

/// Grazing a side wall at 5 degrees while walking on a floor slides along the wall and stays
/// attached to the floor instead of flipping `normal` onto the wall.
#[test]
fn a_five_degree_side_wall_graze_stays_on_the_floor() {
    let w = world(|[_, y, z]| z < 0 || y >= 20);
    let m = mover();
    // Touching floor (z = 0) and wall (y = 20), forward angled ~4.9 degrees into the wall.
    let mut st = SurfaceState::new(Fixed3([2560, 5120 - 256, 256]), [0, 0, 256], [255, 22, 0]);
    let steps = run_surface(&w, &m, &mut st, 60, crawl(64));
    for (t, s) in (1..).zip(&steps) {
        assert!(s.s.attached, "tick {t}: detached");
        assert_eq!(
            s.s.normal,
            [0, 0, 256],
            "tick {t}: flipped off floor onto {:?}",
            s.s.normal
        );
        assert_eq!(
            s.r.event, None,
            "tick {t}: unexpected event {:?}",
            s.r.event
        );
    }
    assert!(
        st.center.0[0] >= 2560 + 60 * 50,
        "slid along the wall: x = {}",
        st.center.0[0]
    );
}

/// In a 90-degree concave crease (floor + wall or floor + two walls), normals settle cleanly
/// instead of ping-ponging across consecutive ticks.
#[test]
fn a_ninety_degree_concave_crease_does_not_ping_pong_normals() {
    let cases = [
        (
            "floor-wall-wall corner",
            world(|[x, y, z]| z < 0 || x >= 20 || y >= 20),
            [4608, 4608, 256],
            [181, 181, 0],
        ),
        (
            "floor-wall 45 deg",
            world(|[x, _, z]| z < 0 || x >= 20),
            [4864, 2560, 256],
            [181, 181, 0],
        ),
        (
            "floor-wall 5 deg graze",
            world(|[x, _, z]| z < 0 || x >= 20),
            [4864, 2560, 256],
            [22, 255, 0],
        ),
    ];
    let m = mover();
    for (label, w, start, fwd) in cases {
        let mut st = SurfaceState::new(Fixed3(start), [0, 0, 256], fwd);
        let steps = run_surface(&w, &m, &mut st, 120, crawl(64));
        assert!(steps.iter().all(|s| s.s.attached), "{label}: detached");
        for t in 2..steps.len() {
            let (n0, n1, n2) = (
                steps[t - 2].s.normal,
                steps[t - 1].s.normal,
                steps[t].s.normal,
            );
            assert!(
                !(n0 == n2 && n1 != n2),
                "{label} tick {}: ping-pong {n0:?} -> {n1:?} -> {n2:?}",
                t + 1
            );
        }
    }
}

/// A flat surface walk collects its solid boxes once per tick, and `SmoothCache` invalidates
/// immediately when a world edit changes voxels around a stationary body.
#[test]
fn a_surface_tick_collects_once_and_invalidates_smooth_cache_on_edit() {
    let (mut writer, _residency) = f1().into_writer();
    let w = std::sync::Arc::clone(writer.world());
    let m = SurfaceMover::new(SurfaceSettings {
        smooth: true,
        ..surface_params()
    });
    let mut st = SurfaceState::new(Fixed3([2560, 2560, 256]), [0, 0, 256], [256, 0, 0]);
    let before = SurfaceMover::box_collections();
    let steps = run_surface(&w, &m, &mut st, 60, crawl(64));
    assert_eq!(steps.len(), 60);
    assert_eq!(SurfaceMover::box_collections() - before, 60);

    // Stationary on the flat floor: smoothed normal is +z.
    m.tick(&w, &mut st, &SurfaceInput::default());
    assert_eq!(st.smooth_normal, [0, 0, 256]);
    // Carve a notch on the +x side right next to the contact point (keeping the voxel under
    // the centre solid so the body stays in the exact same contact voxel).
    let cx = st.center.0[0].div_euclid(256);
    let cy = st.center.0[1].div_euclid(256);
    carve(&mut writer, [cx + 1, cy - 2, -2], [cx + 3, cy + 3, 0]);
    m.tick(&w, &mut st, &SurfaceInput::default());
    assert!(
        st.smooth_normal[0] > 0,
        "cached gradient must invalidate after edit: {:?}",
        st.smooth_normal
    );
}

/// Angle in degrees between two integer vectors, for test diagnostics only.
fn angle_deg(a: [i64; 3], b: [i64; 3]) -> f64 {
    let dot: f64 = (0..3).map(|k| a[k] as f64 * b[k] as f64).sum();
    let la = (0..3).map(|k| (a[k] as f64).powi(2)).sum::<f64>().sqrt();
    let lb = (0..3).map(|k| (b[k] as f64).powi(2)).sum::<f64>().sqrt();
    if la == 0.0 || lb == 0.0 {
        return 0.0;
    }
    (dot / (la * lb)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Spider-root contact point `center - normal * radius / |normal|`, matching `Mover::root`.
fn contact_root(center: [i64; 3], normal: [i64; 3], radius: i64) -> [i64; 3] {
    let len = (isqrt((0..3).map(|k| (normal[k] * normal[k]) as u128).sum()) as i64).max(1);
    [0, 1, 2].map(|k| center[k] - normal[k] * radius / len)
}

/// Summary metrics for one 300-tick surface crawl trajectory.
struct CrawlMetrics {
    hist: [u32; 6], // [0, 1..32, 32..60, 60..68, 68..128, >=128]
    center_dwell: u32,
    center_reversals: u32,
    root_dwell: u32,
    root_reversals: u32,
    max_dz: i64,
    max_ddz: i64,
    max_root_dz: i64,
    max_root_ddz: i64,
    max_normal_deg: f64,
    max_smooth_deg: f64,
    normal_jumps_gt5: u32,
    smooth_jumps_gt5: u32,
    concave: u32,
    convex: u32,
    detached: u32,
    min_fwd_step: i64,
    max_fwd_step: i64,
    min_root_fwd: i64,
    max_root_fwd: i64,
}

fn measure_crawl(
    steps: &[SurfaceStep],
    init: SurfaceState,
    radius: i64,
    heading: [i64; 3],
) -> CrawlMetrics {
    let h_len = (isqrt((0..3).map(|k| (heading[k] * heading[k]) as u128).sum()) as i64).max(1);
    let mut m = CrawlMetrics {
        hist: [0; 6],
        center_dwell: 0,
        center_reversals: 0,
        root_dwell: 0,
        root_reversals: 0,
        max_dz: 0,
        max_ddz: 0,
        max_root_dz: 0,
        max_root_ddz: 0,
        max_normal_deg: 0.0,
        max_smooth_deg: 0.0,
        normal_jumps_gt5: 0,
        smooth_jumps_gt5: 0,
        concave: 0,
        convex: 0,
        detached: 0,
        min_fwd_step: i64::MAX,
        max_fwd_step: i64::MIN,
        min_root_fwd: i64::MAX,
        max_root_fwd: i64::MIN,
    };
    let mut prev_state = init;
    let mut prev_root = contact_root(init.center.0, init.normal, radius);
    let mut prev_dz: Option<i64> = None;
    let mut prev_root_dz: Option<i64> = None;
    for st in steps {
        let mv = st.r.moved.0;
        let len = isqrt((0..3).map(|k| (mv[k] * mv[k]) as u128).sum()) as i64;
        let bucket = match len {
            0 => 0,
            1..=31 => 1,
            32..=59 => 2,
            60..=67 => 3,
            68..=127 => 4,
            _ => 5,
        };
        m.hist[bucket] += 1;
        let fwd = (mv[0] * heading[0] + mv[1] * heading[1]) / h_len;
        m.min_fwd_step = m.min_fwd_step.min(fwd);
        m.max_fwd_step = m.max_fwd_step.max(fwd);
        if fwd <= 0 {
            m.center_dwell += 1;
        }
        if fwd < 0 {
            m.center_reversals += 1;
        }
        let dz = mv[2];
        m.max_dz = m.max_dz.max(dz.abs());
        if let Some(pdz) = prev_dz {
            m.max_ddz = m.max_ddz.max((dz - pdz).abs());
        }
        prev_dz = Some(dz);

        let cur_root = contact_root(st.s.center.0, st.s.normal, radius);
        let r_mv = [0, 1, 2].map(|k| cur_root[k] - prev_root[k]);
        let r_fwd = (r_mv[0] * heading[0] + r_mv[1] * heading[1]) / h_len;
        m.min_root_fwd = m.min_root_fwd.min(r_fwd);
        m.max_root_fwd = m.max_root_fwd.max(r_fwd);
        if r_fwd <= 0 {
            m.root_dwell += 1;
        }
        if r_fwd < 0 {
            m.root_reversals += 1;
        }
        let rdz = r_mv[2];
        m.max_root_dz = m.max_root_dz.max(rdz.abs());
        if let Some(prdz) = prev_root_dz {
            m.max_root_ddz = m.max_root_ddz.max((rdz - prdz).abs());
        }
        prev_root_dz = Some(rdz);
        prev_root = cur_root;

        let ndeg = angle_deg(prev_state.normal, st.s.normal);
        let sdeg = angle_deg(prev_state.smooth_normal, st.s.smooth_normal);
        m.max_normal_deg = m.max_normal_deg.max(ndeg);
        m.max_smooth_deg = m.max_smooth_deg.max(sdeg);
        if ndeg > 5.0 {
            m.normal_jumps_gt5 += 1;
        }
        if sdeg > 5.0 {
            m.smooth_jumps_gt5 += 1;
        }
        match st.r.event {
            Some(SurfaceEvent::Concave) => m.concave += 1,
            Some(SurfaceEvent::Convex) => m.convex += 1,
            Some(SurfaceEvent::Detached) => m.detached += 1,
            _ => {}
        }
        prev_state = st.s;
    }
    m
}

/// Plan 0162 Phase 1: deterministic 300-tick headless crawl trace on sloped staircases and
/// terraced hills, quantifying step-size histogram, dwell/reversal ticks, vertical jerk and
/// single-tick angular snaps.
#[test]
fn sloped_hills_crawl_trace_records_baseline_jerk() {
    let stair_1in3 = world(|[x, _, z]| z < x.div_euclid(3));
    let terraced_hill = world(|[x, y, z]| z < (2 * x + y).div_euclid(5));
    let spider_params = SurfaceSettings {
        radius: 1536,
        attach_reach: 384,
        speed_max: 64,
        gravity: -16,
        max_fall: 1024,
        smooth: true,
    };
    let cases: [(&str, &World, [i64; 3], [i64; 3]); 4] = [
        (
            "stair-1in3 uphill +x",
            &stair_1in3,
            [-12800, 0, -4096],
            [256, 0, 0],
        ),
        (
            "stair-1in3 downhill -x",
            &stair_1in3,
            [12800, 0, 4352],
            [-256, 0, 0],
        ),
        (
            "terraced-hill uphill",
            &terraced_hill,
            [-10240, -5120, -4864],
            [256, 0, 0],
        ),
        (
            "terraced-hill diag",
            &terraced_hill,
            [-7680, -7680, -4352],
            [181, 181, 0],
        ),
    ];
    let m = SurfaceMover::new(spider_params);
    for (label, w, start_xy_hint, fwd) in cases {
        // Place sphere center clear above the local surface, then let 4 settle ticks attach it.
        let top_hit = w
            .raycast(
                Fixed3([start_xy_hint[0], start_xy_hint[1], 100 * 256]),
                [0, 0, -256],
                200 * 256,
            )
            .expect("resident")
            .expect("surface voxel");
        let surface_z = 100 * 256 - top_hit.t;
        let start = Fixed3([
            start_xy_hint[0],
            start_xy_hint[1],
            surface_z + spider_params.radius + 128,
        ]);
        let mut st = SurfaceState::new(start, [0, 0, 256], fwd);
        // Settle onto the surface before starting the 300-tick measurement window.
        let _ = run_surface(w, &m, &mut st, 4, |_| SurfaceInput::default());
        assert!(st.attached, "{label}: failed to attach");
        let init = st;
        let steps = run_surface(w, &m, &mut st, 300, crawl(64));
        assert!(
            steps.iter().all(|s| s.s.attached),
            "{label}: detached during 300-tick slope crawl"
        );
        let met = measure_crawl(&steps, init, spider_params.radius, fwd);
        eprintln!(
            "TRACE [{label}] hist[0,1-31,32-59,60-67,68-127,128+]={:?} \
             center_dwell={} center_rev={} fwd=[{},{}] \
             root_dwell={} root_rev={} root_fwd=[{},{}] \
             max_dz={} max_ddz={} max_root_dz={} max_root_ddz={} \
             max_n_deg={:.2} (gt5={}) max_sn_deg={:.2} (gt5={}) \
             events(concave={},convex={},det={})",
            met.hist,
            met.center_dwell,
            met.center_reversals,
            met.min_fwd_step,
            met.max_fwd_step,
            met.root_dwell,
            met.root_reversals,
            met.min_root_fwd,
            met.max_root_fwd,
            met.max_dz,
            met.max_ddz,
            met.max_root_dz,
            met.max_root_ddz,
            met.max_normal_deg,
            met.normal_jumps_gt5,
            met.max_smooth_deg,
            met.smooth_jumps_gt5,
            met.concave,
            met.convex,
            met.detached,
        );
        // Deterministic replay check on the same 300 ticks.
        let mut st2 = init;
        let steps2 = run_surface(w, &m, &mut st2, 300, crawl(64));
        assert_eq!(st2, st, "{label}: non-deterministic final state");
        assert_eq!(steps2.len(), 300);
    }
}

/// Plan 0162 Phase 2: on a 1-in-3 voxel staircase slope (uphill and downhill, 300 ticks each),
/// `SurfaceMover` advances monotonically every tick (0 dwell/reversal ticks on both sphere center
/// and contact root), cuts peak single-tick normal rotation and vertical jerk by >= 60% against
/// the Phase 1 baseline with zero solid-voxel penetration, and hashes to a cross-platform
/// constant.
#[test]
fn a_crawler_glides_smoothly_on_one_in_three_staircase() {
    use svet_world::hash::Fnv1a;

    let stair_1in3 = world(|[x, _, z]| z < x.div_euclid(3));
    let params = SurfaceSettings {
        radius: 1536,
        attach_reach: 384,
        speed_max: 64,
        gravity: -16,
        max_fall: 1024,
        smooth: true,
    };
    let m = SurfaceMover::new(params);
    // Phase 1 baselines recorded in `docs/plans/logs/0162.md`:
    //   uphill:   max_n_deg = 28.49, center max_ddz = 23, root max_ddz = 264
    //   downhill: max_n_deg = 28.45, center max_ddz = 26, root max_ddz = 265
    let runs = [
        ("uphill", -12800i64, [256i64, 0, 0], 28.49f64, 23i64, 264i64),
        ("downhill", 12800, [-256, 0, 0], 28.45, 26, 265),
    ];
    let mut h = Fnv1a::default();
    for (label, start_x, fwd, base_n_deg, base_ddz, base_root_ddz) in runs {
        let hit = stair_1in3
            .raycast(Fixed3([start_x, 0, 100 * 256]), [0, 0, -256], 200 * 256)
            .expect("resident")
            .expect("surface");
        let surface_z = 100 * 256 - hit.t;
        let mut st = SurfaceState::new(
            Fixed3([start_x, 0, surface_z + params.radius + 128]),
            [0, 0, 256],
            fwd,
        );
        let _ = run_surface(&stair_1in3, &m, &mut st, 4, |_| SurfaceInput::default());
        assert!(st.attached, "{label}: failed to attach");
        let init = st;
        let steps = run_surface(&stair_1in3, &m, &mut st, 300, crawl(64));
        assert!(
            steps.iter().all(|s| s.s.attached),
            "{label}: detached on 1-in-3 staircase"
        );
        let met = measure_crawl(&steps, init, params.radius, fwd);
        assert_eq!(met.center_dwell, 0, "{label}: center dwell ticks");
        assert_eq!(met.center_reversals, 0, "{label}: center reversals");
        assert_eq!(met.root_dwell, 0, "{label}: contact root dwell ticks");
        assert_eq!(met.root_reversals, 0, "{label}: contact root reversals");
        // >= 60% reduction (<= 40% of baseline) on normal rotation and vertical jerk.
        assert!(
            met.max_normal_deg <= base_n_deg * 0.40,
            "{label}: max_normal_deg {:.2} not <= 40% of {base_n_deg}",
            met.max_normal_deg
        );
        assert!(
            met.max_ddz * 100 <= base_ddz * 40,
            "{label}: center max_ddz {} not <= 40% of {base_ddz}",
            met.max_ddz
        );
        assert!(
            met.max_root_ddz * 100 <= base_root_ddz * 40,
            "{label}: root max_ddz {} not <= 40% of {base_root_ddz}",
            met.max_root_ddz
        );
        for s in &steps {
            for v in
                s.s.center
                    .0
                    .iter()
                    .chain(&s.s.normal)
                    .chain(&s.s.smooth_normal)
                    .chain(&s.s.forward)
                    .chain(&s.r.moved.0)
            {
                h.write(&v.to_le_bytes());
            }
        }
    }
    assert_eq!(
        h.finish(),
        0x53e5_4c2f_1e08_b322,
        "stair_1in3 trajectory hash {:#018x}",
        h.finish()
    );
}

/// Plan 0162 Phase 2 risk guard: support easing handles 2-voxel risers smoothly while true
/// 90-degree cliff drops still wrap tightly around the ledge onto the vertical face without
/// detaching or hovering.
#[test]
fn a_crawler_eases_two_voxel_terraces_and_wraps_ninety_degree_cliffs() {
    let params = SurfaceSettings {
        radius: 1536,
        attach_reach: 384,
        speed_max: 64,
        gravity: -16,
        max_fall: 1024,
        smooth: true,
    };
    let m = SurfaceMover::new(params);

    // 2-voxel risers at 1-in-3 overall slope (`z < 2 * (x / 6)`).
    let two_vox = world(|[x, _, z]| z < 2 * x.div_euclid(6));
    let hit = two_vox
        .raycast(Fixed3([-12800, 0, 100 * 256]), [0, 0, -256], 200 * 256)
        .expect("resident")
        .expect("surface");
    let mut st = SurfaceState::new(
        Fixed3([-12800, 0, 100 * 256 - hit.t + params.radius + 128]),
        [0, 0, 256],
        [256, 0, 0],
    );
    let _ = run_surface(&two_vox, &m, &mut st, 4, |_| SurfaceInput::default());
    let init = st;
    let steps = run_surface(&two_vox, &m, &mut st, 300, crawl(64));
    assert!(
        steps.iter().all(|s| s.s.attached),
        "detached on 2-vox terrace"
    );
    let met = measure_crawl(&steps, init, params.radius, [256, 0, 0]);
    eprintln!(
        "TWO_VOX_TERRACE center_dwell={} root_dwell={} root_rev={} max_n_deg={:.2} max_ddz={} max_root_ddz={}",
        met.center_dwell,
        met.root_dwell,
        met.root_reversals,
        met.max_normal_deg,
        met.max_ddz,
        met.max_root_ddz
    );
    assert_eq!(met.center_dwell, 0);
    assert_eq!(met.root_dwell, 0);
    assert_eq!(met.root_reversals, 0);
    assert!(met.max_normal_deg < 5.0, "{:.2}", met.max_normal_deg);

    // True 90-degree cliff drop: solid block `x < 0, z < 0` dropping vertically along `x = 0`.
    let cliff = world(|[x, _, z]| x < 0 && z < 0);
    let mut cst = SurfaceState::new(Fixed3([-4096, 0, params.radius]), [0, 0, 256], [256, 0, 0]);
    let csteps = run_surface(&cliff, &m, &mut cst, 260, crawl(64));
    assert!(
        csteps.iter().all(|s| s.s.attached),
        "spider detached rounding 90-degree cliff edge"
    );
    assert!(
        csteps
            .iter()
            .any(|s| s.s.normal[0] >= 240 && s.s.normal[2].abs() <= 40),
        "spider failed to wrap onto vertical cliff wall; final normal {:?}",
        cst.normal
    );
    // Also verify a 1-voxel smooth crawler rounds the cube cleanly.
    let cube_m = SurfaceMover::new(SurfaceSettings {
        smooth: true,
        ..surface_params()
    });
    let mut cube_st = SurfaceState::new(Fixed3([6144, 6144, 8448]), [0, 0, 256], [256, 0, 0]);
    let cube_steps = run_surface(&cube(), &cube_m, &mut cube_st, 400, crawl(64));
    assert!(
        cube_steps.iter().all(|s| s.s.attached),
        "smooth 1-voxel crawler detached on cube"
    );
    let runs = axis_runs(&cube_steps);
    let normals: Vec<_> = runs.iter().map(|(n, _)| *n).collect();
    assert!(
        normals.contains(&[256, 0, 0]) && normals.contains(&[0, 0, -256]),
        "smooth 1-voxel crawler did not round cube faces: {normals:?}"
    );
}

/// Plan 0191 Phase 3: `SurfaceMover`'s `SmoothCache` uses lock-free `world.change_generation()`
/// and still invalidates cached smoothed normals after `> 4,100` world edits (past the 4,096-entry
/// change-feed ring cap).
#[test]
fn smooth_cache_invalidates_after_4100_edits() {
    let base = world(|[_, _, z]| z < 0);
    let (mut writer, _r) = base.into_writer();
    let w = std::sync::Arc::clone(writer.world());
    let mover = SurfaceMover::new(SurfaceSettings {
        smooth: true,
        ..surface_params()
    });
    let mut state = SurfaceState::new(
        Fixed3([8 * FIXED_ONE, 8 * FIXED_ONE, surface_params().radius]),
        [0, 0, 256],
        [256, 0, 0],
    );
    // Warm up the cache on a flat floor: smooth_normal is pure +Z ([0, 0, 256]).
    for _ in 0..4 {
        mover.tick(&w, &mut state, &SurfaceInput::default());
    }
    assert_eq!(state.smooth_normal, [0, 0, 256]);

    // Saturate the 4,096-entry change feed ring with 4,120 edits away from the mover.
    let far_center = Fixed3([-30 * FIXED_ONE, -30 * FIXED_ONE, -10 * FIXED_ONE]);
    let carve = EditOp::sphere(far_center, FIXED_ONE, Mode::Carve);
    let fill = EditOp::sphere(far_center, FIXED_ONE, Mode::Fill(1));
    for i in 0..4_120u32 {
        writer
            .apply(if i % 2 == 0 { &carve } else { &fill })
            .unwrap();
    }
    assert_eq!(
        w.feed_stats().ring,
        svet_world::layout::FeedCaps::DEFAULT.ring
    );

    // Re-sample once with the saturated ring, then carve a deep step next to the mover's contact
    // voxel so `solid_gradient` tilts strongly in +X.
    mover.tick(&w, &mut state, &SurfaceInput::default());
    assert_eq!(state.smooth_normal, [0, 0, 256]);
    writer
        .apply(&EditOp::box_(
            Fixed3([9 * FIXED_ONE, 4 * FIXED_ONE, -6 * FIXED_ONE]),
            Fixed3([14 * FIXED_ONE, 12 * FIXED_ONE, 0]),
            Mode::Carve,
        ))
        .unwrap();
    // Run several ticks so support easing converges toward the newly carved gradient.
    for _ in 0..16 {
        mover.tick(&w, &mut state, &SurfaceInput::default());
    }
    assert!(
        state.smooth_normal[0] > 20,
        "SmoothCache failed to invalidate past 4,096 edits: smooth_normal={:?}",
        state.smooth_normal
    );
}
