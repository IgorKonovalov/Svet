//! The basin's bars (ADR-0110): one seed and size give one set of bytes on any thread, and
//! every cell drains to an outlet and keeps its bed's talus.

use terrain::{Basin, BasinSpec, CANYON_ROTATED};

/// A 128-cell basin of `seed`, 2 m cells, 120 m deep, centred on the origin.
fn spec(seed: u64) -> BasinSpec {
    BasinSpec {
        seed,
        cells: 128,
        cell: 20,
        origin: [-1270, -1270],
        base_z: 600,
        plateau: &CANYON_ROTATED,
        plateau_seed: seed ^ 0x7E44_0000_0000_0000,
        depth: 1200,
    }
}

#[test]
fn the_basin_is_pinned() {
    let one = Basin::build(&spec(1), 6);
    let two = Basin::build(&spec(2), 6);
    println!("seed 1 {:#018x}, seed 2 {:#018x}", one.hash(), two.hash());
    assert_eq!(one.hash(), 0x67d0_9b88_fd39_278c);
    assert_eq!(two.hash(), 0x8f1d_7b78_b511_25c5);
    // Four builders racing, each on its own thread, and four callers of the shared store.
    let racing: Vec<(u64, u64)> = std::thread::scope(|s| {
        let runs: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let shared = terrain::basin::shared(&spec(1), 6).hash();
                    (Basin::build(&spec(1), 6).hash(), shared)
                })
            })
            .collect();
        runs.into_iter()
            .map(|r| r.join().expect("a builder"))
            .collect()
    });
    assert_eq!(racing, vec![(one.hash(), one.hash()); 4]);
}

#[test]
fn every_cell_drains() {
    for seed in [1, 2] {
        let b = Basin::build(&spec(seed), 6);
        let n = b.spec().cells;
        let recv = b.receivers();
        let mut longest = 0;
        for k in 0..n * n {
            let mut at = k;
            let mut steps = 0;
            while !b.is_outlet(at % n, at / n) {
                at = recv[at] as usize;
                steps += 1;
                assert!(steps <= n * n, "seed {seed}: cell {k} loops");
            }
            longest = longest.max(steps);
        }
        let mut tightest = i32::MAX;
        for j in 1..n - 1 {
            for i in 1..n - 1 {
                let h = b.height(i, j);
                for (dx, dy) in [
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (0, -1),
                    (1, 1),
                    (1, -1),
                    (-1, 1),
                    (-1, -1),
                ] {
                    let (x, y) = ((i as isize + dx) as usize, (j as isize + dy) as usize);
                    let room = b.height(x, y) + b.talus_rise(h, dx != 0 && dy != 0) - h;
                    assert!(
                        room >= 0,
                        "seed {seed}: ({i}, {j}) over ({x}, {y}) by {}",
                        -room
                    );
                    tightest = tightest.min(room);
                }
            }
        }
        let [i, j0, j1] = b.exit();
        assert!(
            j1 > j0 && b.is_outlet(i, j0),
            "seed {seed}: the exit {:?}",
            b.exit()
        );
        println!("seed {seed}: the longest route {longest} cells, the least talus room {tightest}");
        assert_eq!(tightest, 0, "seed {seed}: some cell stands at its talus");
    }
}

#[test]
fn sharpen_is_monotone_and_bounded_per_bed() {
    for seed in 1..=8u64 {
        let beds = terrain::Beds::draw(seed, 6);
        let period = beds.period();
        assert!(period > 0, "seed {seed}: non-empty period");
        let lo = -2 * period;
        let hi = 2 * period;
        let mut prev = beds.sharpen(lo);
        for z in lo..=hi {
            let (bed, off) = beds.at_with_offset(z);
            assert_eq!(bed, beds.at(z), "seed {seed} z={z}");
            assert!(
                (0..bed.thickness).contains(&off),
                "seed {seed} z={z}: offset {off} outside 0..{}",
                bed.thickness
            );
            let foot = z - off;
            let top = foot + bed.thickness;
            let s = beds.sharpen(z);
            assert!(
                s >= prev,
                "seed {seed} z={z}: sharpen not monotone ({s} < {prev})"
            );
            assert!(
                z <= s && s <= top,
                "seed {seed} z={z}: sharpen {s} outside [{z}, {top}]"
            );
            if off == 0 {
                assert_eq!(s, foot, "seed {seed} z={z}: not fixed at bed foot");
            }
            if !bed.hard {
                assert_eq!(s, z, "seed {seed} z={z}: soft bed shifted");
            } else if off == bed.thickness - 1 {
                assert_eq!(s, top, "seed {seed} z={z}: hard bed top not reached");
            }
            prev = s;
        }
    }
}

mod reading {
    use super::*;

    #[test]
    #[ignore = "a reading: 1024-cell basin build time"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a reading times the basin build wall clock"
    )]
    fn build_1024() {
        let mut s = spec(1);
        s.cells = 1024;
        s.origin = [-10_230, -10_230];
        let t = std::time::Instant::now();
        let b = Basin::build(&s, 6);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        println!(
            "basin 1024 (seed 1): {ms:.1} ms, bytes {}, hash {:#018x}",
            b.bytes(),
            b.hash()
        );
    }
}
