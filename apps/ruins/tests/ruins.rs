//! The ruins' bars: nothing a structure keeps floats, and no structure stands in water deeper
//! than `MAX_WADE`.

use std::collections::VecDeque;

use ruins::canyon::{BERM, CanyonShape, region_of};
use ruins::{MAX_WADE, RuinsSource, Site, Structure, materials};
use svet_world::hash::Fnv1a;
use svet_world::{
    AIR, Anchors, BRICK_EDGE, CHUNK_EDGE, CellChange, CellCoord, ChunkCoord, ChunkExtent,
    CoarseCell, CoarseGrid, SupportSettings, VoxelCoord, World, find_unsupported,
    layout::BRICK_VOXELS, layout::CHUNK_BRICKS,
};

/// The sites of the regions within `rings` of region `(0, 0)`, ring by ring.
fn sites(source: &RuinsSource, rings: i32) -> Vec<Site> {
    (0..=rings)
        .flat_map(|ring| {
            (-ring..=ring)
                .flat_map(move |y| (-ring..=ring).map(move |x| [x, y]))
                .filter(move |r| r[0].abs() == ring || r[1].abs() == ring)
        })
        .map(|r| source.canyon.site(r))
        .collect()
}

/// Whether rectangle `[lo, hi)` lies inside rectangle `[wlo, whi)`.
fn inside(lo: [i32; 2], hi: [i32; 2], wlo: [i32; 2], whi: [i32; 2]) -> bool {
    (0..2).all(|k| lo[k] >= wlo[k] && hi[k] <= whi[k])
}

/// Whether rectangles `[lo, hi)` and `[wlo, whi)` overlap.
fn overlap(lo: [i32; 2], hi: [i32; 2], wlo: [i32; 2], whi: [i32; 2]) -> bool {
    (0..2).all(|k| lo[k] < whi[k] && wlo[k] < hi[k])
}

/// The first 4 x 4 chunk window (by site, then structure pair) that holds two structures
/// whole and cuts none: its minimum chunk's x and y and the structures it holds.
fn two_ruin_window(source: &RuinsSource) -> ([i32; 2], Vec<Structure>) {
    let w = 4 * CHUNK_EDGE;
    for site in sites(source, 4) {
        let s = &site.structures;
        for i in 0..s.len() {
            for j in i + 1..s.len() {
                let (a, b) = (s[i].flat_rect(), s[j].flat_rect());
                let lo = [0, 1].map(|k| a.0[k].min(b.0[k]));
                let hi = [0, 1].map(|k| a.1[k].max(b.1[k]));
                let c = lo.map(|v| v.div_euclid(CHUNK_EDGE));
                let wlo = c.map(|v| v * CHUNK_EDGE);
                let whi = wlo.map(|v| v + w);
                if !inside(lo, hi, wlo, whi) || region_of(wlo[0], wlo[1]) != site.region {
                    continue;
                }
                if region_of(whi[0] - 1, whi[1] - 1) != site.region {
                    continue;
                }
                let touched: Vec<Structure> = s
                    .iter()
                    .filter(|t| {
                        let (tlo, thi) = t.flat_rect();
                        overlap(tlo, thi, wlo, whi)
                    })
                    .copied()
                    .collect();
                if touched.iter().all(|t| {
                    let (tlo, thi) = t.flat_rect();
                    inside(tlo, thi, wlo, whi)
                }) {
                    return (c, touched);
                }
            }
        }
    }
    panic!("no 4 x 4 chunk window near the origin holds two whole structures");
}

#[test]
fn no_ruin_voxel_floats() {
    // 1 km a side, so the window near the origin lies inside the basin.
    let carved = CanyonShape::Carved { cells: 512 };
    for shape in [CanyonShape::Terraced, CanyonShape::ERODED, carved] {
        let mut source = RuinsSource::standalone(1);
        source.canyon.shape = shape;
        floats_none(&source);
    }
}

/// The first two-ruin window's structures stand on the ground: no ruin voxel lies in a region
/// the support query finds unsupported, and every one is reached from its base.
fn floats_none(source: &RuinsSource) {
    let source = *source;
    let (c, held) = two_ruin_window(&source);
    assert!(held.len() >= 2, "{held:?}");
    let low = held.iter().map(|s| s.base).min().expect("two") - BRICK_EDGE;
    let cz = low.div_euclid(CHUNK_EDGE);
    let extent = ChunkExtent::new([c[0], c[1], cz], [c[0] + 4, c[1] + 4, cz + 4]);
    let world = World::generate(extent, &source, &materials());
    let grid = CoarseGrid::build(&world);
    // Every cell that holds a voxel, as a change from empty: the query floods from all of
    // them. The bottom layer of cells is the ground's anchor.
    let mut changed = Vec::new();
    let mut anchors = Vec::new();
    for chunk in extent.coords() {
        for slot in 0..CHUNK_BRICKS {
            let cell = grid.cell(chunk, slot).expect("built");
            let coord = CellCoord::from(chunk, slot);
            if coord.0[2] == cz * (CHUNK_EDGE / BRICK_EDGE) {
                anchors.push(coord);
            }
            if cell.solid > 0 {
                changed.push(CellChange {
                    chunk,
                    slot: slot as u16,
                    before: CoarseCell::default(),
                    after: cell,
                });
            }
        }
    }
    let params = SupportSettings {
        solid_min: 1,
        max_region: u32::MAX,
        boundary_anchors: false,
    };
    let regions = find_unsupported(
        &world,
        &grid,
        &params,
        &Anchors { explicit: &anchors },
        &changed.iter().map(|c| c.cell()).collect::<Vec<_>>(),
    );
    let site = source.site(c[0] * CHUNK_EDGE, c[1] * CHUNK_EDGE);
    let mut floating = 0u64;
    for r in &regions {
        for cell in &r.cells {
            let (chunk, slot) = cell.split();
            let b = svet_world::layout::brick_of_slot(slot);
            let base = [0, 1, 2].map(|k| chunk.min_voxel().0[k] + b[k] * BRICK_EDGE);
            for i in 0..BRICK_VOXELS as i32 {
                let p = [base[0] + i % 8, base[1] + (i / 8) % 8, base[2] + i / 64];
                floating += u64::from(site.ruin(p));
            }
        }
    }
    let ruin_voxels = voxel_flood(&world, &held, (cz + 4) * CHUNK_EDGE - 1);
    println!(
        "{:?}: window chunks {:?}, {} structures {:?}, {} regions, {} ruin voxels checked by voxel",
        source.canyon.shape,
        extent,
        held.len(),
        held.iter()
            .map(|s| (s.kind, s.size, s.height))
            .collect::<Vec<_>>(),
        regions.len(),
        ruin_voxels
    );
    assert_eq!(
        floating, 0,
        "ruin voxels in unsupported regions: {regions:?}"
    );
}

/// FNV-1a over one chunk's voxels, bricks in slot order, x-fastest, little-endian `u16`.
fn chunk_hash(source: &RuinsSource, c: [i32; 3]) -> u64 {
    use svet_world::WorldSource;
    let mut chunk = svet_world::layout::Chunk::default();
    source.chunk(ChunkCoord(c), &mut chunk);
    let mut h = Fnv1a::default();
    for b in chunk.bricks() {
        for i in 0..BRICK_VOXELS {
            h.write(&b.get(i).to_le_bytes());
        }
    }
    h.finish()
}

/// The first 8 chunks of the two-ruin window's 4 x 4 x 4 (ascending, x fastest) whose box
/// meets a held structure's box, and their hashes at seed 1.
const RUIN_VECTOR: [([i32; 3], u64); 8] = [
    ([20, 16, 8], 0x07c601e851762065),
    ([20, 17, 8], 0xc2c0d933afb200e4),
    ([20, 16, 9], 0x2135ef863170c4ec),
    ([20, 17, 9], 0xea07c967ab7396e4),
    ([19, 18, 9], 0x950e37656719df94),
    ([20, 18, 9], 0x042b9fbfc96282b4),
    ([19, 19, 9], 0xef5c9e6d53882664),
    ([20, 19, 9], 0xa112ec9f37909f95),
];

#[test]
fn the_ruins_vector_holds() {
    let source = RuinsSource::standalone(1);
    let (c, held) = two_ruin_window(&source);
    let cz = held
        .iter()
        .map(|s| s.base + 1)
        .min()
        .expect("two")
        .div_euclid(CHUNK_EDGE);
    let meets = |p: [i32; 3]| {
        let lo = p.map(|v| v * CHUNK_EDGE);
        held.iter().any(|s| {
            let (flo, fhi) = s.flat_rect();
            overlap(
                flo,
                fhi,
                [lo[0], lo[1]],
                [lo[0] + CHUNK_EDGE, lo[1] + CHUNK_EDGE],
            ) && s.base < lo[2] + CHUNK_EDGE
                && s.top() >= lo[2]
        })
    };
    let vector: Vec<([i32; 3], u64)> = (0..4)
        .flat_map(|z| (0..4).flat_map(move |y| (0..4).map(move |x| [c[0] + x, c[1] + y, cz + z])))
        .filter(|&p| meets(p))
        .take(8)
        .map(|p| (p, chunk_hash(&source, p)))
        .collect();
    assert_eq!(vector.len(), 8);
    for (c, h) in &vector {
        println!("    ({c:?}, 0x{h:016x}),");
    }
    assert_eq!(vector, RUIN_VECTOR);
}

/// Every voxel of each of `held` up to `z_max` reached from the ground at its base through
/// the world's solid voxels (water excluded) inside its flattened rectangle; the count of
/// voxels checked. Panics on the first one not reached.
fn voxel_flood(world: &World, held: &[Structure], z_max: i32) -> u64 {
    let water = ruins::Rows::from_table(&materials()).expect("rows").water;
    let mut checked = 0;
    for s in held {
        let (lo, hi) = s.flat_rect();
        let z0 = s.base;
        let z1 = s.top().min(z_max);
        let dim = [hi[0] - lo[0], hi[1] - lo[1], z1 - z0 + 1];
        let index = |p: [i32; 3]| {
            ((p[0] - lo[0]) + dim[0] * ((p[1] - lo[1]) + dim[1] * (p[2] - z0))) as usize
        };
        let within = |p: [i32; 3]| {
            p[0] >= lo[0]
                && p[0] < hi[0]
                && p[1] >= lo[1]
                && p[1] < hi[1]
                && p[2] >= z0
                && p[2] <= z1
        };
        let solid = |p: [i32; 3]| {
            world
                .material_at(VoxelCoord(p))
                .is_some_and(|m| m != AIR && m != water)
        };
        let mut seen = vec![false; (dim[0] * dim[1] * dim[2]) as usize];
        let mut queue = VecDeque::new();
        for y in lo[1]..hi[1] {
            for x in lo[0]..hi[0] {
                let p = [x, y, z0];
                assert!(solid(p), "the flattened ground at {p:?}");
                seen[index(p)] = true;
                queue.push_back(p);
            }
        }
        while let Some(p) = queue.pop_front() {
            for d in [
                [1, 0, 0],
                [-1, 0, 0],
                [0, 1, 0],
                [0, -1, 0],
                [0, 0, 1],
                [0, 0, -1],
            ] {
                let n = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
                if within(n) && !seen[index(n)] && solid(n) {
                    seen[index(n)] = true;
                    queue.push_back(n);
                }
            }
        }
        for z in z0 + 1..=z1 {
            for y in lo[1]..hi[1] {
                for x in lo[0]..hi[0] {
                    if s.solid(x, y, z) {
                        checked += 1;
                        assert!(
                            seen[index([x, y, z])],
                            "{s:?}: voxel {:?} floats",
                            [x, y, z]
                        );
                    }
                }
            }
        }
    }
    checked
}

#[test]
fn no_ruin_stands_in_deep_water() {
    let source = RuinsSource::standalone(1);
    let (mut structures, mut wading, mut near) = (0u32, 0u32, 0u32);
    for site in sites(&source, 3) {
        for s in &site.structures {
            structures += 1;
            let (lo, hi) = s.flat_rect();
            assert_eq!(region_of(lo[0], lo[1]), site.region);
            assert_eq!(region_of(hi[0] - 1, hi[1] - 1), site.region);
            let Some(l) = site.lake else { continue };
            // The water over the base by the lake's geometry alone: the level inside the disc.
            let d2 = |x: i32, y: i32| {
                [x - l.center[0], y - l.center[1]]
                    .map(i64::from)
                    .iter()
                    .map(|v| v * v)
                    .sum::<i64>()
            };
            let r2 = i64::from(l.radius).pow(2);
            let near_lake = (lo[0]..hi[0])
                .flat_map(|x| (lo[1]..hi[1]).map(move |y| (x, y)))
                .any(|(x, y)| d2(x, y) < i64::from(l.radius + BERM).pow(2));
            if !near_lake {
                continue;
            }
            near += 1;
            let mut deepest = 0;
            for x in lo[0]..hi[0] {
                for y in lo[1]..hi[1] {
                    let oracle = if d2(x, y) < r2 {
                        (l.level - s.base).max(0)
                    } else {
                        0
                    };
                    let c = site.column(&source.canyon, x, y);
                    assert_eq!(c.ground, s.base, "{s:?} at {x} {y}");
                    assert_eq!(c.water - c.ground, oracle, "{s:?} at {x} {y}");
                    assert!(oracle <= MAX_WADE, "{s:?}: {oracle} deep at {x} {y}");
                    deepest = deepest.max(oracle);
                }
            }
            wading += u32::from(deepest > 0);
        }
    }
    println!("{structures} structures, {near} by a lake, {wading} wading");
    assert!(structures > 0);
}

/// Readings run by hand: `--run-ignored only -E 'test(=reading::<name>)'`.
mod reading {
    use super::*;

    /// The kept structures per site near the origin.
    #[test]
    #[ignore = "a reading: the sites near the origin"]
    fn survey() {
        let source = RuinsSource::standalone(1);
        for site in sites(&source, 3) {
            println!(
                "region {:?} lake {:?}: {} structures",
                site.region,
                site.lake.map(|l| (l.center, l.radius, l.level)),
                site.structures.len()
            );
            for s in &site.structures {
                println!(
                    "  {:?} min {:?} size {:?} base {} height {} bay {} collapse {}",
                    s.kind, s.min, s.size, s.base, s.height, s.bay, s.collapse
                );
            }
        }
    }

    /// Generation time per chunk and the share of mixed bricks over the chunks of the first
    /// site with the most structures (rings 0 to 2) of the terraced canyon, on one thread: for
    /// each shape, the ruins off, on, and on and overgrown.
    #[test]
    #[ignore = "a reading: generation time and mixed bricks, by shape, ruins and overgrowth"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a reading times the generation's wall"
    )]
    fn generation() {
        use svet_world::{WorldSource, layout::Brick, layout::Chunk};
        let source = RuinsSource::standalone(1);
        let site = sites(&source, 2)
            .into_iter()
            .max_by_key(|s| s.structures.len())
            .expect("sites");
        let lo = [0, 1].map(|k| {
            site.structures
                .iter()
                .map(|s| s.flat_rect().0[k])
                .min()
                .unwrap()
        });
        let hi = [0, 1].map(|k| {
            site.structures
                .iter()
                .map(|s| s.flat_rect().1[k])
                .max()
                .unwrap()
        });
        let zlo = site.structures.iter().map(|s| s.base).min().unwrap() - 2 * CHUNK_EDGE;
        let zhi = site.structures.iter().map(|s| s.top()).max().unwrap();
        let min = [lo[0], lo[1], zlo].map(|v| v.div_euclid(CHUNK_EDGE));
        let max = [hi[0], hi[1], zhi].map(|v| v.div_euclid(CHUNK_EDGE) + 1);
        let extent = ChunkExtent::new(min, max);
        let coords = extent.coords();
        println!(
            "site {:?}: {} structures; extent {:?}, {} chunks",
            site.region,
            site.structures.len(),
            extent,
            coords.len()
        );
        for shape in [
            CanyonShape::Terraced,
            CanyonShape::ERODED,
            CanyonShape::CARVED,
        ] {
            let canyon = ruins::Canyon {
                shape,
                ..source.canyon
            };
            // The basin is built before the clock starts.
            let _ = canyon.basin();
            let mut columns = ruins::Columns::new(&canyon);
            let t = std::time::Instant::now();
            let mut sum = 0i64;
            for y in lo[1]..lo[1] + 256 {
                for x in lo[0]..lo[0] + 256 {
                    sum += i64::from(columns.column(x, y).ground);
                }
            }
            let ns = t.elapsed().as_secs_f64() * 1e9 / 65536.0;
            println!("canyon {}: {ns:.1} ns a column ({sum})", shape.name());
            for (ruins, deco) in [(false, false), (true, false), (true, true)] {
                let mut s = source;
                s.ruins = ruins;
                s.canyon.shape = shape;
                let decorated = ruins::overgrown(s);
                let mut chunk = Chunk::default();
                let (mut full, mut total) = (0u64, 0u64);
                let t = std::time::Instant::now();
                for &c in &coords {
                    if deco {
                        decorated.chunk(c, &mut chunk);
                    } else {
                        s.chunk(c, &mut chunk);
                    }
                    for b in chunk.bricks() {
                        total += 1;
                        full += u64::from(matches!(b, Brick::Full(_)));
                    }
                }
                let ms = t.elapsed().as_secs_f64() * 1e3;
                println!(
                    "canyon {} ruins {ruins} overgrown {deco}: {:.3} ms a chunk ({:.1} ms total), mixed bricks {full} of {total} ({:.3} %)",
                    shape.name(),
                    ms / coords.len() as f64,
                    ms,
                    100.0 * full as f64 / total as f64
                );
            }
        }
    }
}
