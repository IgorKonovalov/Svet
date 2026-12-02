//! The outdoor hills' planted content (ADR-0091): the classic trees placed by the scatter
//! through `svet_world::PlantedSource` come out the same in any chunk order.

use std::collections::HashMap;

use flythrough::outdoor::{FOREST, OutdoorSource};
use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity};
use svet_world::decorate::chunk_hash;
use svet_world::{
    AIR, CHUNK_EDGE, Chunk, ChunkCoord, ChunkExtent, MaterialId, VoxelCoord, WorldSource,
};

/// The 4 x 4 x 2 chunks over the forest spawn's ground: the lower layer holds the ground, the
/// upper the crowns.
fn forest_block(source: &ForestSource) -> ChunkExtent {
    let [fx, fy] = FOREST;
    let g = source.base().height(fx, fy);
    let c = [fx, fy, g - 16].map(|v| v.div_euclid(CHUNK_EDGE));
    ChunkExtent::new([c[0] - 2, c[1] - 2, c[2]], [c[0] + 2, c[1] + 2, c[2] + 2])
}

fn generate(source: &ForestSource, coords: &[ChunkCoord]) -> HashMap<ChunkCoord, u64> {
    coords
        .iter()
        .map(|&c| {
            let mut chunk = Chunk::default();
            source.chunk(c, &mut chunk);
            (c, chunk_hash(&chunk))
        })
        .collect()
}

/// The hills with classic trees at `forest` over 4 x 4 x 2 chunks, built ascending,
/// descending and on 4 threads, give equal hashes per chunk, and each chunk equals a
/// brute-force stamp of every tree into one array over the hills' own chunks.
#[test]
fn planting_is_the_same_in_any_chunk_order() {
    let source = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
    let ext = forest_block(&source);
    let coords = ext.coords();
    assert_eq!(coords.len(), 32);
    let up = generate(&source, &coords);
    let mut rev = coords.clone();
    rev.reverse();
    assert_eq!(generate(&source, &rev), up, "descending");
    let threaded: HashMap<ChunkCoord, u64> = std::thread::scope(|s| {
        let handles: Vec<_> = coords
            .chunks(coords.len().div_ceil(4))
            .map(|part| s.spawn(|| generate(&source, part)))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a generation thread"))
            .collect()
    });
    assert_eq!(threaded, up, "4 threads");

    // The brute force: the hills' chunks, then every tree in the list's order.
    let lo = ext.min.min_voxel().0;
    let size = ext.size().map(|s| s * CHUNK_EDGE);
    let idx = |v: [i32; 3]| -> usize {
        let l = [0, 1, 2].map(|k| (v[k] - lo[k]) as usize);
        l[0] + size[0] as usize * (l[1] + size[1] as usize * l[2])
    };
    let mut want = vec![AIR; size.iter().map(|&s| s as usize).product()];
    for &c in &coords {
        let mut chunk = Chunk::default();
        source.base().chunk(c, &mut chunk);
        let b = c.min_voxel().0;
        for z in 0..CHUNK_EDGE {
            for y in 0..CHUNK_EDGE {
                for x in 0..CHUNK_EDGE {
                    let v = [b[0] + x, b[1] + y, b[2] + z];
                    want[idx(v)] = at(&chunk, v);
                }
            }
        }
    }
    let mut stamped = 0u64;
    for t in source.placements() {
        let [tlo, thi] = t.bounds();
        let a = [0, 1, 2].map(|k| tlo[k].max(lo[k]));
        let b = [0, 1, 2].map(|k| thi[k].min(lo[k] + size[k] - 1));
        for z in a[2]..=b[2] {
            for y in a[1]..=b[1] {
                for x in a[0]..=b[0] {
                    if let Some(m) = t.local([x - tlo[0], y - tlo[1], z - tlo[2]]) {
                        want[idx([x, y, z])] = m;
                        stamped += 1;
                    }
                }
            }
        }
    }
    assert!(stamped > 10_000, "{stamped} tree voxels in the block");
    for &c in &coords {
        let mut chunk = Chunk::default();
        source.chunk(c, &mut chunk);
        let b = c.min_voxel().0;
        let mut differ = 0u64;
        for z in 0..CHUNK_EDGE {
            for y in 0..CHUNK_EDGE {
                for x in 0..CHUNK_EDGE {
                    let v = [b[0] + x, b[1] + y, b[2] + z];
                    let m: MaterialId = at(&chunk, v);
                    differ += u64::from(m != want[idx(v)]);
                }
            }
        }
        assert_eq!(differ, 0, "chunk {c:?} against the brute-force stamp");
    }
}

mod reading {
    //! Readings run by hand under the perf lock (Plan 0116's readings log):
    //! `cargo nextest run -p flythrough --test planted --run-ignored only -E 'test(=reading::<name>)' --no-capture`.

    use std::time::Instant;

    use flythrough::outdoor::OutdoorSource;
    use flythrough::outdoor::vines::vined;
    use flythrough::trees::{
        ForestSource, ForestSurface, LEAF_FILL, TREE_CELL_LOG2, TreeDensity, axis_excluded,
        tree_box,
    };
    use svet_world::hash::hash3;
    use svet_world::scatter::ScatterMemo;
    use svet_world::{Chunk, ChunkCoord, Scatter, ScatterLayer, WorldSource};

    /// The old placement's tree count over `tree_box`: one candidate per 48-voxel cell, kept
    /// when its hash's low byte is under `keep`, its axis at `8 + bits mod 32` in the cell.
    fn old_count(seed: u64, keep: u64) -> usize {
        let [lo, hi] = tree_box();
        let mut n = 0;
        for cy in (lo[1]..hi[1]).step_by(48) {
            for cx in (lo[0]..hi[0]).step_by(48) {
                let h = hash3(seed ^ 0x7EE5_0000_0000_0001, [cx, cy, 0]);
                if h & 255 >= keep {
                    continue;
                }
                let axis = [
                    cx + 8 + ((h >> 14) & 31) as i32,
                    cy + 8 + ((h >> 19) & 31) as i32,
                ];
                n += usize::from(!axis_excluded(axis));
            }
        }
        n
    }

    fn new_count(seed: u64, cell_log2: u8, radius: u16, density: u16) -> usize {
        let layer = ScatterLayer {
            cell_log2,
            radius,
            cross: vec![],
        };
        let s = Scatter::new(
            seed,
            vec![layer],
            ForestSurface::new(OutdoorSource::new(seed), density),
        )
        .expect("one layer");
        let [lo, hi] = tree_box();
        let mut out = Vec::new();
        s.survivors(0, lo, hi, &mut ScatterMemo::default(), &mut out);
        out.len()
    }

    /// Tree counts over `tree_box`, seed 1: the old placement at sparse and forest, the
    /// scatter over a sweep of radii and cells at full density, and the chosen sparse density.
    #[test]
    #[ignore = "reading"]
    fn tree_counts() {
        println!(
            "old: sparse {} forest {}",
            old_count(1, 24),
            old_count(1, 240)
        );
        for cell in [3u8, 4, 5] {
            for r in [24u16, 26, 28, 30, 32, 36, 40] {
                println!(
                    "cell {} radius {r}: {}",
                    1 << cell,
                    new_count(1, cell, r, u16::MAX)
                );
            }
        }
        for d in [2048u16, 2560, 2816, 3072] {
            println!(
                "cell {} radius {} density {d}: {}",
                1 << TREE_CELL_LOG2,
                flythrough::trees::TREE_RADIUS,
                new_count(1, TREE_CELL_LOG2, flythrough::trees::TREE_RADIUS, d)
            );
        }
        let f = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
        let s = ForestSource::new(OutdoorSource::new(1), TreeDensity::Sparse, LEAF_FILL);
        println!(
            "placements: forest {} sparse {}",
            f.placements().len(),
            s.placements().len()
        );
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn median_ms(source: &dyn WorldSource, coords: &[ChunkCoord]) -> f64 {
        let mut t: Vec<f64> = coords
            .iter()
            .map(|&c| {
                let mut chunk = Chunk::default();
                let start = Instant::now();
                source.chunk(c, &mut chunk);
                start.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        t.sort_by(f64::total_cmp);
        t[t.len() / 2]
    }

    /// Chunk generation, median of 64 surface chunks around the forest spawn: the bare hills,
    /// the forest (classic trees, scatter), and each under the vines' decoration pass.
    #[test]
    #[ignore = "reading"]
    fn chunk_cost() {
        let hills = OutdoorSource::new(1);
        let forest = ForestSource::new(hills, TreeDensity::Forest, LEAF_FILL);
        let [fx, fy] = flythrough::outdoor::FOREST;
        let mut coords = Vec::new();
        for dy in -4..4 {
            for dx in -4..4 {
                let x = fx + dx * 64 + 32;
                let y = fy + dy * 64 + 32;
                let g = hills.height(x, y);
                coords.push(ChunkCoord([
                    x.div_euclid(64),
                    y.div_euclid(64),
                    g.div_euclid(64),
                ]));
            }
        }
        // Warm the caches once.
        let _ = median_ms(&hills, &coords[..4]);
        let bare = median_ms(&hills, &coords);
        let planted = median_ms(&forest, &coords);
        let vined_bare = median_ms(&vined(hills, 1), &coords);
        let vined_forest = median_ms(&vined(forest.clone(), 1), &coords);
        println!(
            "median ms over 64 chunks: bare {bare:.3}, forest {planted:.3} ({:.2}x), vined bare {vined_bare:.3} ({:.2}x), vined forest {vined_forest:.3} ({:.2}x)",
            planted / bare,
            vined_bare / bare,
            vined_forest / bare
        );
    }
}

/// The material of world voxel `v` in `chunk` (which holds it).
fn at(chunk: &Chunk, v: [i32; 3]) -> MaterialId {
    let v = VoxelCoord(v);
    chunk.brick(v.brick_slot()).get(v.index_in_brick())
}
