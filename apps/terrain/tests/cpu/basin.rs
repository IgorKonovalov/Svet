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
    assert_eq!(one.hash(), 0x0788_322d_e7e4_927b);
    assert_eq!(two.hash(), 0x40ec_8dc5_71a2_27af);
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
