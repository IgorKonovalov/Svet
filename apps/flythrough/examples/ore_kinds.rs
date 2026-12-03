//! The ore kinds' readings (`flythrough::cave::OreKinds`): how the vein rule splits the cave's
//! ore into dim, ore and beacon veins, beside the two rules it was chosen over, and how far an
//! air voxel lies from the nearest beacon.
//!
//! `cargo run --release -p flythrough --example ore_kinds -- [--scene goldens|level|both]
//! [--samples N]`. `goldens` is seed 7 over `[0, 6)^3` chunks (the goldens' cave), `level` the
//! default level (seed 1 over `cave::LEVEL_CHUNKS`). Per scene it prints:
//! - the veins (26-connected ore components) per kind under the climb (`OreKinds`), the veins
//!   holding more than one kind, and the ore voxels;
//! - the share of ore voxels in a vein holding two kinds or more, under the climb and under
//!   the rules read before it: the cell's dominant corner (the peak rule), a smooth kind field
//!   (value noise at cell 64, its value as the draw), a kind per 64-voxel cell (the cell's hash
//!   as the draw) and the cell's highest lattice corner, each at the default shares;
//! - the mean and 90th-percentile distance from an air voxel to the nearest beacon voxel at
//!   beacon shares 2.5 % and 5 %, over `--samples` air voxels drawn from a fixed seed (20 000
//!   by default).
//!
//! `--cost PASSES` prints only the generation cost instead: the goldens' chunks on one thread
//! under one kind and under three, the best of `PASSES`, in nanoseconds per brick.
//!
//! Prints lines and asserts nothing.

use std::collections::HashMap;

use flythrough::cave::{CaveSource, LEVEL_CHUNKS, OreKinds, kind_draw};
use svet_world::hash::{SplitMix64, ValueNoise};
use svet_world::layout::{CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::{AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, ChunkExtent, WorldSource};

/// A cell's codes: neither air nor ore, air, ore; [`VISITED`] marks an ore voxel a vein holds.
const OTHER: u8 = 0;
const AIR_CODE: u8 = 1;
const ORE_CODE: u8 = 2;
const VISITED: u8 = 3;

/// The kinds a rule gives, as `OreKinds::of_draw` indices: dim, ore, beacon.
const KINDS: OreKinds = OreKinds {
    ids: [0, 1, 2],
    shares: OreKinds::THREE_SHARES,
};

/// The beacon shares the distance reading compares: 2.5 % and 5 % of veins.
const BEACON_SHARES: [u16; 2] = [1638, 3277];

/// The rules [`read`] compares; see its `draws`.
const RULES: usize = 5;

/// The voxels of a bounded cave, as codes, `x` fastest.
struct Grid {
    n: [usize; 3],
    cells: Vec<u8>,
}

impl Grid {
    fn index(&self, p: [i32; 3]) -> usize {
        p[0] as usize + self.n[0] * (p[1] as usize + self.n[1] * p[2] as usize)
    }

    fn at(&self, p: [i32; 3]) -> Option<u8> {
        (0..3)
            .all(|k| p[k] >= 0 && (p[k] as usize) < self.n[k])
            .then(|| self.cells[self.index(p)])
    }
}

/// `source`'s voxels over its extent (from the origin), generated chunk by chunk, a z layer of
/// chunks per thread.
fn generate(source: &CaveSource) -> Grid {
    let chunks = source.extent.max.0.map(|c| c as usize);
    let edge = CHUNK_EDGE as usize;
    let n = chunks.map(|c| c * edge);
    let mut cells = vec![OTHER; n[0] * n[1] * n[2]];
    let layer = n[0] * n[1] * edge;
    std::thread::scope(|s| {
        for (cz, slab) in cells.chunks_mut(layer).enumerate() {
            s.spawn(move || {
                let mut ch = Chunk::default();
                for cy in 0..chunks[1] {
                    for cx in 0..chunks[0] {
                        let c = [cx, cy, cz].map(|v| v as i32);
                        source.chunk(ChunkCoord(c), &mut ch);
                        for slot in 0..CHUNK_BRICKS {
                            let b = brick_of_slot(slot);
                            let brick = ch.brick(slot);
                            let edge_b = BRICK_EDGE as usize;
                            for i in 0..edge_b * edge_b * edge_b {
                                let l = [i % edge_b, i / edge_b % edge_b, i / (edge_b * edge_b)];
                                let m = brick.get(i);
                                let code = if m == AIR {
                                    AIR_CODE
                                } else if m == flythrough::cave::ORE {
                                    ORE_CODE
                                } else {
                                    OTHER
                                };
                                let x = cx * edge + b[0] as usize * edge_b + l[0];
                                let y = cy * edge + b[1] as usize * edge_b + l[1];
                                let z = b[2] as usize * edge_b + l[2];
                                slab[x + n[0] * (y + n[1] * z)] = code;
                            }
                        }
                    }
                }
            });
        }
    });
    Grid { n, cells }
}

/// The index of the corner of `p`'s cell whose weighted term in `noise`'s interpolation is
/// the largest, ties to the lowest index; `corners` are the cell's lattice values. The peak
/// rule the climb replaced, read as a before.
fn peak_corner(noise: &ValueNoise, corners: &[i64; 8], p: [i32; 3]) -> usize {
    let cell = 1i64 << noise.cell_log2;
    let f = p.map(|v| i64::from(v) & (cell - 1));
    let mut best = (0, i64::MIN);
    for (i, &c) in corners.iter().enumerate() {
        let mut w = 1i64;
        for (k, &fk) in f.iter().enumerate() {
            w *= if i >> k & 1 == 1 { fk } else { cell - fk };
        }
        if c * w > best.1 {
            best = (i, c * w);
        }
    }
    best.0
}

/// One scene's readings.
fn read(name: &str, source: CaveSource, samples: usize) {
    let mut grid = generate(&source);
    println!(
        "{name}: seed {}, {:?} chunks",
        source.seed, source.extent.max.0
    );
    let smooth = ValueNoise::new(source.seed ^ 0x5300_7400_0000_0126, 6);
    let on = source.ore_noise();
    // The rules' draws for an ore voxel: the climbed peak's hash (`OreKinds`), and the rules
    // read before it: the dominant corner's hash (the peak rule), the smooth field, the
    // cell's hash, and the cell's highest corner's hash.
    let draws = |p: [i32; 3]| -> [u16; RULES] {
        let cell = on.cell_of(p);
        let corners = on.corners(cell);
        let corner = |i: usize| [0, 1, 2].map(|k| cell[k] + (i >> k & 1) as i32);
        let top = (0..8)
            .max_by_key(|&i| (corners[i], -(i as i64)))
            .unwrap_or(0);
        [
            kind_draw(source.seed, source.ore_peak(p)),
            kind_draw(source.seed, corner(peak_corner(&on, &corners, p))),
            (smooth.sample(p) + 32768).clamp(0, 65535) as u16,
            kind_draw(source.seed ^ 0xC0A5_0000_0000_0126, p.map(|v| v >> 6)),
            kind_draw(source.seed, corner(top)),
        ]
    };

    let mut veins = [0u64; 3];
    let mut mixed_veins = 0u64;
    let mut ore = 0u64;
    let mut in_mixed = [0u64; RULES];
    let mut beacons: [Vec<[i32; 3]>; 2] = [Vec::new(), Vec::new()];
    let mut stack = Vec::new();
    let n = grid.n.map(|v| v as i32);
    for z in 0..n[2] {
        for y in 0..n[1] {
            for x in 0..n[0] {
                let start = [x, y, z];
                if grid.cells[grid.index(start)] != ORE_CODE {
                    continue;
                }
                // One vein: its size and, per rule, which kinds it holds.
                let i = grid.index(start);
                grid.cells[i] = VISITED;
                stack.push(start);
                let mut size = 0u64;
                let mut held = [[false; 3]; RULES];
                while let Some(p) = stack.pop() {
                    size += 1;
                    let d = draws(p);
                    for (rule, &draw) in d.iter().enumerate() {
                        held[rule][usize::from(KINDS.of_draw(draw))] = true;
                    }
                    for (k, &share) in BEACON_SHARES.iter().enumerate() {
                        if d[0] < share {
                            beacons[k].push(p);
                        }
                    }
                    for dz in -1..=1 {
                        for dy in -1..=1 {
                            for dx in -1..=1 {
                                let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                                if grid.at(q) == Some(ORE_CODE) {
                                    let j = grid.index(q);
                                    grid.cells[j] = VISITED;
                                    stack.push(q);
                                }
                            }
                        }
                    }
                }
                ore += size;
                for rule in 0..RULES {
                    if held[rule].iter().filter(|&&h| h).count() > 1 {
                        in_mixed[rule] += size;
                    }
                }
                match held[0].iter().position(|&h| h) {
                    Some(k) if held[0].iter().filter(|&&h| h).count() == 1 => veins[k] += 1,
                    _ => mixed_veins += 1,
                }
            }
        }
    }
    let pct = |a: u64| 100.0 * a as f64 / ore.max(1) as f64;
    println!(
        "{name}: {ore} ore voxels in {} veins: dim {}, ore {}, beacon {}, mixed {}",
        veins.iter().sum::<u64>() + mixed_veins,
        veins[0],
        veins[1],
        veins[2],
        mixed_veins
    );
    println!(
        "{name}: ore voxels in a mixed vein: climb {:.2} % ({}); before: peak rule {:.2} % \
         ({}), smooth field at cell 64 {:.2} % ({}), kind per 64-voxel cell {:.2} % ({}), the \
         cell's highest corner {:.2} % ({})",
        pct(in_mixed[0]),
        in_mixed[0],
        pct(in_mixed[1]),
        in_mixed[1],
        pct(in_mixed[2]),
        in_mixed[2],
        pct(in_mixed[3]),
        in_mixed[3],
        pct(in_mixed[4]),
        in_mixed[4]
    );

    print_distances(name, &grid, &beacons, samples);
}

/// The distance reading: `samples` air voxels of `grid` drawn from a fixed seed, and the
/// nearest of each beacon list.
fn print_distances(name: &str, grid: &Grid, beacons: &[Vec<[i32; 3]>; 2], samples: usize) {
    let n = grid.n.map(|v| v as i32);
    // Air voxels drawn from a fixed seed, and the nearest beacon voxel of each.
    let mut rng = SplitMix64(0x0126_A1A5);
    let total = grid.cells.len() as u64;
    let mut air = Vec::with_capacity(samples);
    let mut tries = 0u64;
    while air.len() < samples && tries < 1000 * samples as u64 {
        tries += 1;
        let i = (rng.next_u64() % total) as usize;
        if grid.cells[i] == AIR_CODE {
            let (nx, ny) = (grid.n[0], grid.n[1]);
            air.push([i % nx, i / nx % ny, i / (nx * ny)].map(|v| v as i32));
        }
    }
    for (k, list) in beacons.iter().enumerate() {
        let share = f64::from(BEACON_SHARES[k]) / 655.36;
        let Some(mut d) = nearest_distances(list, &air, n) else {
            println!("{name}: beacon share {share:.1} %: no beacon voxel");
            continue;
        };
        d.sort_by(f64::total_cmp);
        let mean = d.iter().sum::<f64>() / d.len() as f64;
        let p90 = d[(d.len() * 9 / 10).min(d.len() - 1)];
        println!(
            "{name}: beacon share {share:.1} %: {} beacon voxels; from {} air voxels to the \
             nearest, mean {:.1} m, p90 {:.1} m, max {:.1} m",
            list.len(),
            d.len(),
            mean * 0.1,
            p90 * 0.1,
            d[d.len() - 1] * 0.1
        );
    }
}

/// Edge of the buckets the nearest-beacon search scans, in voxels.
const BUCKET: i32 = 16;

/// The distance in voxels from each of `from` to the nearest of `to`, scanning buckets in
/// growing shells until the shell lies past the best found; `None` when `to` is empty.
fn nearest_distances(to: &[[i32; 3]], from: &[[i32; 3]], n: [i32; 3]) -> Option<Vec<f64>> {
    if to.is_empty() {
        return None;
    }
    let mut buckets: HashMap<[i32; 3], Vec<[i32; 3]>> = HashMap::new();
    for &p in to {
        buckets.entry(p.map(|v| v / BUCKET)).or_default().push(p);
    }
    let reach = n.iter().max().copied().unwrap_or(0) / BUCKET + 1;
    let out = from
        .iter()
        .map(|&a| {
            let c = a.map(|v| v / BUCKET);
            let mut best = i64::MAX;
            for r in 0..=reach {
                // Every voxel of a bucket in shell `r` lies at least `(r - 1) * BUCKET` away.
                let floor = i64::from((r - 1).max(0) * BUCKET);
                if floor * floor > best {
                    break;
                }
                for dz in -r..=r {
                    for dy in -r..=r {
                        for dx in -r..=r {
                            if dx.abs().max(dy.abs()).max(dz.abs()) != r {
                                continue;
                            }
                            let Some(list) = buckets.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) else {
                                continue;
                            };
                            for b in list {
                                let d2: i64 = (0..3).map(|k| i64::from(b[k] - a[k]).pow(2)).sum();
                                best = best.min(d2);
                            }
                        }
                    }
                }
            }
            (best as f64).sqrt()
        })
        .collect();
    Some(out)
}

/// The cost reading: `source`'s chunks generated on one thread under one kind and under three,
/// the best of `reps` passes each, in nanoseconds per brick (every brick of the extent, the
/// uniform ones taken from their corners included).
#[allow(
    clippy::disallowed_methods,
    reason = "a reading timing generation; the cave itself reads no clock"
)]
fn print_brick_cost(name: &str, source: CaveSource, reps: usize) {
    let three = OreKinds {
        ids: [5, flythrough::cave::ORE, 6],
        shares: OreKinds::THREE_SHARES,
    };
    let chunks = source.extent.max.0;
    let bricks = chunks.iter().map(|&c| c as u64).product::<u64>() * CHUNK_BRICKS as u64;
    let mut ch = Chunk::default();
    let mut best = |s: CaveSource| -> f64 {
        (0..reps)
            .map(|_| {
                let t = std::time::Instant::now();
                for z in 0..chunks[2] {
                    for y in 0..chunks[1] {
                        for x in 0..chunks[0] {
                            s.chunk(ChunkCoord([x, y, z]), &mut ch);
                        }
                    }
                }
                std::hint::black_box(&ch);
                t.elapsed().as_nanos() as f64 / bricks as f64
            })
            .fold(f64::INFINITY, f64::min)
    };
    let one = best(source);
    let kinds = best(source.with_ore_kinds(three));
    println!(
        "{name}: brick generation, one thread, best of {reps}: one kind {one:.0} ns/brick, \
         three kinds {kinds:.0} ns/brick ({bricks} bricks)"
    );
}

fn main() {
    let mut scene = "both".to_owned();
    let mut samples = 20_000usize;
    let mut cost = 0usize;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match (a.as_str(), args.next()) {
            ("--scene", Some(v)) => scene = v,
            ("--samples", Some(v)) => samples = v.parse().expect("--samples takes a count"),
            ("--cost", Some(v)) => cost = v.parse().expect("--cost takes a pass count"),
            _ => {
                eprintln!("ore_kinds [--scene goldens|level|both] [--samples N] [--cost PASSES]");
                std::process::exit(2);
            }
        }
    }
    if cost > 0 {
        print_brick_cost(
            "goldens",
            CaveSource::new(7, ChunkExtent::new([0, 0, 0], [6, 6, 6])),
            cost,
        );
        return;
    }
    if scene == "goldens" || scene == "both" {
        read(
            "goldens",
            CaveSource::new(7, ChunkExtent::new([0, 0, 0], [6, 6, 6])),
            samples,
        );
    }
    if scene == "level" || scene == "both" {
        read(
            "level",
            CaveSource::new(1, ChunkExtent::new([0, 0, 0], LEVEL_CHUNKS)),
            samples,
        );
    }
}
