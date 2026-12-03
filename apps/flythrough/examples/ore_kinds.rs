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
//! `--beacon-pose N` prints instead the level's beacon poses (Plan 0126 Phase 2): the level
//! under three kinds generated whole, its beacon peaks nearest the spawn
//! (`flythrough::beacons`), and for each with air near it the most level direction out from
//! the light's air voxel that stays in air for [`CLEAR`] voxels; from 10 m out along it,
//! looking back, the first hits of a grid of rays over the view by kind. It prints the first
//! `N` whose view holds a dim, an ordinary and a beacon vein, as `BEACON_POSE` and
//! `BEACON_FAR_POSE` (10 m out, and 40 m or 2 m short of the line's end when it is shorter,
//! at least [`CLEAR_MIN`]), and the scan's time from the spawn.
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

/// Voxels of air a beacon pose's line looks for from the light out: the far pose at 400 and 20
/// more; [`CLEAR_MIN`] at least, the far pose then 20 short of the line's end.
const CLEAR: f32 = 420.0;
const CLEAR_MIN: f32 = 300.0;

/// The voxels of air from `from` along unit `d` before the first other voxel, up to `max`, in
/// half-voxel steps.
fn clear_run(world: &svet_world::World, from: [f32; 3], d: [f32; 3], max: f32) -> f32 {
    let mut t = 0.0;
    while t < max {
        let p = [0, 1, 2].map(|k| (from[k] + d[k] * t).floor() as i32);
        if world.material_at(p) != Some(AIR) {
            return t;
        }
        t += 0.5;
    }
    max
}

/// The first hits of a 64 x 36 grid of rays over a 70-degree view from `eye` facing yaw and
/// pitch (degrees), as counts of dim, ore and beacon (`kinds`' ids) and the rest.
fn view_kinds(
    world: &svet_world::World,
    kinds: &OreKinds,
    eye: [f32; 3],
    yaw: f32,
    pitch: f32,
) -> [u32; 4] {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = pitch.to_radians().sin_cos();
    let f = [cp * cy, cp * sy, sp];
    let r = {
        let r = [f[1], -f[0], 0.0];
        let n = (r[0] * r[0] + r[1] * r[1]).sqrt();
        [r[0] / n, r[1] / n, 0.0]
    };
    let u = [
        r[1] * f[2] - r[2] * f[1],
        r[2] * f[0] - r[0] * f[2],
        r[0] * f[1] - r[1] * f[0],
    ];
    let th = 35f32.to_radians().tan();
    let tw = th * 16.0 / 9.0;
    let mut out = [0u32; 4];
    for j in 0..36 {
        for i in 0..64 {
            let a = ((i as f32 + 0.5) / 64.0 * 2.0 - 1.0) * tw;
            let b = (1.0 - (j as f32 + 0.5) / 36.0 * 2.0) * th;
            let d = [0, 1, 2].map(|k| f[k] + r[k] * a + u[k] * b);
            let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let d = d.map(|c| c / n);
            let t = clear_run(world, eye, d, 600.0);
            let p = [0, 1, 2].map(|k| (eye[k] + d[k] * t).floor() as i32);
            let m = world.material_at(p).unwrap_or(AIR);
            let k = kinds.ids.iter().position(|&id| id == m).unwrap_or(3);
            out[k] += 1;
        }
    }
    out
}

/// The `--beacon-pose` reading (see the header).
#[allow(
    clippy::disallowed_methods,
    reason = "a reading timing the beacon scan; the scan itself reads no clock"
)]
fn print_beacon_poses(n: usize) {
    use flythrough::beacons::{AIR_SEARCH, Beacons, SCAN_RADIUS, light_near};
    let table = flythrough::with_emissive_ore(&flythrough::with_ore_kind_rows(
        &flythrough::cave_materials(),
    ));
    let kinds = OreKinds::three(&table).expect("the rows are appended");
    let source =
        CaveSource::new(1, ChunkExtent::new([0, 0, 0], LEVEL_CHUNKS)).with_ore_kinds(kinds);
    let world = svet_world::World::generate(source.extent, &source, &table);
    let spawn = source.spawn().0;
    let scan = Beacons::new(1, kinds, 2).expect("three kinds");
    let mut best = f64::INFINITY;
    let mut listed = Vec::new();
    for _ in 0..5 {
        let t = std::time::Instant::now();
        listed = scan.scan(&world, spawn);
        best = best.min(t.elapsed().as_secs_f64() * 1e3);
    }
    let lattice = scan.peaks_near(spawn, SCAN_RADIUS).len();
    println!(
        "level: kinds ids {:?}; the scan from the spawn {spawn:?}: {lattice} beacon peaks within \
         {SCAN_RADIUS} voxels, kept {:?}, best of 5 {best:.2} ms",
        kinds.ids,
        listed.iter().map(|b| (b.peak, b.light)).collect::<Vec<_>>()
    );
    let mut found = 0;
    for q in scan.peaks_near(spawn, 2560) {
        if found == n {
            break;
        }
        let v = scan.voxel_of(q);
        if world.material_at(v) != Some(scan.beacon()) {
            continue;
        }
        let Some(l) = light_near(&world, v, scan.beacon(), AIR_SEARCH) else {
            continue;
        };
        // Directions out of the light's voxel, most level first.
        let mut dirs: Vec<(f32, [f32; 3])> = Vec::new();
        for yi in 0..72 {
            for pi in -6..=6 {
                let (yaw, pitch) = (yi as f32 * 5.0, pi as f32 * 5.0);
                let (sy, cy) = yaw.to_radians().sin_cos();
                let (sp, cp) = pitch.to_radians().sin_cos();
                dirs.push((pitch.abs(), [cp * cy, cp * sy, sp]));
            }
        }
        dirs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, d) in dirs {
            let run = clear_run(&world, l, d, CLEAR);
            if run < CLEAR_MIN {
                continue;
            }
            let at = |m: f32| [0, 1, 2].map(|k| l[k] + d[k] * m);
            let yaw = (-d[1]).atan2(-d[0]).to_degrees().rem_euclid(360.0);
            let pitch = (-d[2]).asin().to_degrees();
            let near = at(100.0);
            // The view back at the light, turned up to 30 degrees aside and 10 up or down
            // while the beacon stays in it, taking the turn whose rarest kind is seen most.
            let mut pick: Option<(u32, f32, f32, [u32; 4])> = None;
            for dy in [0.0f32, -10.0, 10.0, -20.0, 20.0, -30.0, 30.0] {
                for dp in [0.0f32, -10.0, 10.0] {
                    let (y, p) = (yaw + dy, pitch + dp);
                    let seen = view_kinds(&world, &kinds, near, y, p);
                    if seen[2] == 0 {
                        if dy == 0.0 && dp == 0.0 {
                            break;
                        }
                        continue;
                    }
                    let rare = seen[..3].iter().copied().min().unwrap_or(0);
                    if pick.is_none_or(|b| rare > b.0) {
                        pick = Some((rare, y, p, seen));
                    }
                }
            }
            let Some((rare, yaw, pitch, seen)) = pick else {
                continue;
            };
            if rare == 0 {
                continue;
            }
            let far = at(run - 20.0);
            let dist: f64 = (0..3)
                .map(|k| f64::from(v[k] - spawn[k]).powi(2))
                .sum::<f64>()
                .sqrt();
            println!(
                "beacon peak {q:?} voxel {v:?} light {l:?} ({dist:.0} voxels from the spawn), \
                 clear {run:.0}: near [{:.1}, {:.1}, {:.1}] far [{:.1}, {:.1}, {:.1}] yaw {yaw:.1} pitch \
                 {pitch:.1}; the near view's rays hit dim {} ore {} beacon {} other {}",
                near[0],
                near[1],
                near[2],
                far[0],
                far[1],
                far[2],
                seen[0],
                seen[1],
                seen[2],
                seen[3]
            );
            found += 1;
            break;
        }
    }
}

fn main() {
    let mut beacon_pose = 0usize;
    let mut scene = "both".to_owned();
    let mut samples = 20_000usize;
    let mut cost = 0usize;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match (a.as_str(), args.next()) {
            ("--scene", Some(v)) => scene = v,
            ("--samples", Some(v)) => samples = v.parse().expect("--samples takes a count"),
            ("--cost", Some(v)) => cost = v.parse().expect("--cost takes a pass count"),
            ("--beacon-pose", Some(v)) => {
                beacon_pose = v.parse().expect("--beacon-pose takes a count");
            }
            _ => {
                eprintln!(
                    "ore_kinds [--scene goldens|level|both] [--samples N] [--cost PASSES] \
                     [--beacon-pose N]"
                );
                std::process::exit(2);
            }
        }
    }
    if beacon_pose > 0 {
        print_beacon_poses(beacon_pose);
        return;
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
