//! The outdoor hills' planted content (ADR-0091): the classic trees placed by the scatter
//! through `svet_world::PlantedSource` come out the same in any chunk order.

use std::collections::HashMap;

use flythrough::outdoor::{BARK, FOREST, LEAF, OutdoorSource};
use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity};
use svet_world::Planting;
use svet_world::decorate::chunk_hash;
use svet_world::plant::z_turn;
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

/// The chunks `coords` of `source` built ascending, descending and on 4 threads give equal
/// hashes per chunk.
fn same_in_any_order(source: &ForestSource, coords: &[ChunkCoord]) {
    assert_eq!(coords.len(), 32);
    let up = generate(source, coords);
    let mut rev = coords.to_vec();
    rev.reverse();
    assert_eq!(generate(source, &rev), up, "descending");
    let threaded: HashMap<ChunkCoord, u64> = std::thread::scope(|s| {
        let handles: Vec<_> = coords
            .chunks(coords.len().div_ceil(4))
            .map(|part| s.spawn(|| generate(source, part)))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a generation thread"))
            .collect()
    });
    assert_eq!(threaded, up, "4 threads");
}

/// The hills with classic trees at `forest` over 4 x 4 x 2 chunks, built ascending,
/// descending and on 4 threads, give equal hashes per chunk, and each chunk equals a
/// brute-force stamp of every tree into one array over the hills' own chunks.
#[test]
fn planting_is_the_same_in_any_chunk_order() {
    let source = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
    let ext = forest_block(&source);
    let coords = ext.coords();
    same_in_any_order(&source, &coords);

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

/// The repo's fixture tree (`assets/plants/fir.vox`: a 2 x 2 trunk 22 voxels tall in palette
/// index 1 and three tiers of discs in index 2, 15 x 15 x 32, written for this repo by a
/// script, Plan 0116's readings log) as an item: index 1 bark, 2 leaf, the rest unwritten;
/// anchored at the trunk's base.
fn fir() -> svet_world::Item {
    use svet_assets::{Slot, VoxFile, VoxMap};
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/plants/fir.vox"
    ))
    .expect("the fixture is in the repo");
    let file = VoxFile::parse(&bytes).expect("the fixture parses");
    let mut map = VoxMap::new();
    map.set(0, Slot::Skip)
        .set(1, Slot::Material(BARK))
        .set(2, Slot::Material(LEAF));
    let prefab = map
        .to_prefab(&file.models[0])
        .expect("every index is mapped");
    svet_world::Item::new(std::sync::Arc::new(prefab), [7, 7, 0], 8)
}

/// The fixture `.vox` tree loads to a prefab, joins the grown form's tree layer, is planted in
/// the block over the forest spawn, and the block is the same in any chunk order.
#[test]
fn a_vox_tree_plants_like_a_grown_one() {
    let f = fir();
    assert_eq!(f.prefab.size(), [15, 15, 32]);
    assert_eq!(f.prefab.get([7, 7, 0]), Some(BARK));
    let source = ForestSource::grown(OutdoorSource::new(1), TreeDensity::Forest, 4, vec![f]);
    let fir_index = source.planted().planting().items().len();
    let fir_index = (0..fir_index)
        .find(|&i| *source.planted().planting().items()[i].prefab == *fir().prefab)
        .expect("the fir is in the table");
    let ext = forest_block(&source);
    let lo = ext.min.min_voxel().0;
    let hi = ext.max.min_voxel().0;
    let firs = source
        .placements()
        .iter()
        .filter(|t| t.variant == fir_index && (0..2).all(|k| (lo[k]..hi[k]).contains(&t.axis[k])))
        .count();
    assert!(firs > 0, "no fir in the block");
    same_in_any_order(&source, &ext.coords());
}

/// Plan 0116 Phase 5 bar 2: the fixture `.vox` tree's far copies are built from its prefab
/// under the far rule, and a planted fir's level-2 copy appears in its clip chunk at the
/// snapped cells: every cell of it no other plant's copy reaches holds the copy's material.
#[test]
fn a_consumer_prefab_has_far_copies() {
    use flythrough::trees::FAR_RULE;
    use svet_world::{ClipCoord, ClipFill, FarCopy, Rot};
    let source = ForestSource::grown(OutdoorSource::new(1), TreeDensity::Forest, 4, vec![fir()]);
    let items = source.planted().planting().items();
    let fi = (0..items.len())
        .find(|&i| *items[i].prefab == *fir().prefab)
        .expect("the fir is in the table");
    let f = &items[fi];
    let built = FarCopy::build(&f.prefab, f.anchor, FAR_RULE);
    for level in 1..=3u8 {
        assert_eq!(
            f.far_copy(level, Rot::IDENTITY),
            built[usize::from(level - 1)]
        );
    }
    let [lo, hi] = flythrough::trees::tree_box();
    let plants = source.planted().plants(lo, hi);
    let plant = plants
        .iter()
        .find(|p| p.item as usize == fi)
        .expect("a fir is planted");
    let copy = f.far_copy(2, plant.rot).expect("a level-2 copy");
    let [clo, chi] = copy.cell_box(2, plant.at.0);
    let at = ClipCoord::of_chunk(2, plant.at.chunk());
    let mut out = Chunk::default();
    assert_eq!(
        source.coarse_chunk(at, svet_world::MipRule::Half, &mut out),
        ClipFill::Cells
    );
    let others: Vec<[[i32; 3]; 2]> = plants
        .iter()
        .filter(|p| *p != plant)
        .filter_map(|p| {
            Some(
                items[p.item as usize]
                    .far_copy(2, p.rot)?
                    .cell_box(2, p.at.0),
            )
        })
        .collect();
    let base = at.chunk.0.map(|v| v * 64);
    let mut checked = 0;
    for z in clo[2]..=chi[2] {
        for y in clo[1]..=chi[1] {
            for x in clo[0]..=chi[0] {
                let c = [x, y, z];
                let Some(m) = copy.cells.get([0, 1, 2].map(|k| c[k] - clo[k])) else {
                    continue;
                };
                let l = [0, 1, 2].map(|k| c[k] - base[k]);
                let shared = others
                    .iter()
                    .any(|[a, b]| (0..3).all(|k| a[k] <= c[k] && c[k] <= b[k]));
                if shared || l.iter().any(|v| !(0..64).contains(v)) {
                    continue;
                }
                checked += 1;
                assert_eq!(at_cell(&out, l), m, "cell {c:?}");
            }
        }
    }
    assert!(checked > 10, "{checked} cells of the fir's copy checked");
}

/// The cell `l` (local to its clip chunk) of `chunk`.
fn at_cell(chunk: &Chunk, l: [i32; 3]) -> MaterialId {
    chunk
        .brick(svet_world::brick_slot(l.map(|v| v / 8)))
        .get(svet_world::index_in_brick(l.map(|v| v % 8)))
}

/// The grown form with its three layers (trees, shrubs, logs) is the same in any chunk order
/// over the block, and the block holds roots, shrubs and a log.
#[test]
fn the_grown_layers_are_the_same_in_any_order() {
    let source = ForestSource::grown(OutdoorSource::new(1), TreeDensity::Forest, 4, Vec::new());
    let items = source.planted().planting().items();
    let ext = forest_block(&source);
    same_in_any_order(&source, &ext.coords());
    let n = |f: &dyn Fn(&svet_world::Item) -> bool| {
        source
            .placements()
            .iter()
            .filter(|t| f(&items[t.variant]))
            .count()
    };
    assert!(n(&|i| i.drape.is_some()) > 100, "rooted trees");
    assert!(n(&|i| i.prefab.size()[2] < 20) > 100, "shrubs and growth");
    // Every log lies along a way whose ground varies by at most `LOG_FLAT` voxels (how many
    // logs the hills hold is `reading::logs_per_box`, not asserted).
    let surface = source.planted().planting().scatter().surface();
    let [lo, hi] = flythrough::trees::tree_box();
    for p in source.planted().plants(lo, hi) {
        if items[p.item as usize].rest {
            let k = (0..4).find(|&k| z_turn(k) == p.rot).expect("a z turn");
            assert!(surface.log_lies_flat([p.at.0[0], p.at.0[1]], k), "{p:?}");
        }
    }
}

/// On the hills, every root drape of the grown form's root-bearing rows over the forest box's
/// central 1024 x 1024 voxels is laid on the ground read independently from the hills'
/// columns: each laid column's fill starts at or under its ground and ends at most the drape's
/// thickest fill over it. Zero exceptions.
#[test]
fn hill_roots_never_float() {
    use svet_world::plant::{ColumnReader, DRAPE_WINDOW, drape::lay};
    let hills = OutdoorSource::new(1);
    let source = ForestSource::grown(hills, TreeDensity::Forest, 4, Vec::new());
    let items = source.planted().planting().items();
    let [fx, fy] = FOREST;
    let mut reader = ColumnReader::new(&hills);
    let (mut columns, mut violations) = (0u64, 0u64);
    let mut buf = vec![AIR; (2 * DRAPE_WINDOW + 1) as usize];
    for t in source.placements() {
        let Some(d) = &items[t.variant].drape else {
            continue;
        };
        if (t.axis[0] - fx).abs() > 512 || (t.axis[1] - fy).abs() > 512 {
            continue;
        }
        let at = svet_world::VoxelCoord([t.axis[0], t.axis[1], t.base]);
        let plant = source
            .planted()
            .plants(t.axis, [t.axis[0] + 1, t.axis[1] + 1])
            .into_iter()
            .find(|p| p.at == at)
            .expect("the placement's plant");
        let laid = lay(d, at, plant.rot, &mut reader, &|m| m != AIR);
        let t_max = d.max_thickness();
        for (&c, &(_, lo, hi)) in &laid.columns {
            columns += 1;
            let z0 = at.0[2] - DRAPE_WINDOW;
            hills.column(c, z0..z0 + buf.len() as i32, &mut buf);
            let g = buf.iter().rposition(|&m| m != AIR).map(|i| z0 + i as i32);
            match g {
                Some(g) if lo <= g && hi < g + t_max => {}
                _ => violations += 1,
            }
        }
    }
    assert!(columns > 10_000, "{columns} root columns");
    assert_eq!(violations, 0);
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

    /// Load time of every grown variant on 1 and 4 threads (median of 5), and the item
    /// table's prefab bytes.
    #[test]
    #[ignore = "reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn grown_load() {
        for threads in [1, 4] {
            let mut t: Vec<f64> = (0..5)
                .map(|_| {
                    let start = Instant::now();
                    let built = flythrough::trees::grown::build(1, threads);
                    let ms = start.elapsed().as_secs_f64() * 1e3;
                    std::hint::black_box(built);
                    ms
                })
                .collect();
            t.sort_by(f64::total_cmp);
            println!(
                "grown build on {threads} threads: median {:.1} ms (min {:.1}, max {:.1})",
                t[2], t[0], t[4]
            );
        }
        let (trees, shrubs, logs) = flythrough::trees::grown::build(1, 4);
        let bytes = |v: &[svet_world::Item]| v.iter().map(|i| i.prefab.bytes()).sum::<usize>();
        println!(
            "items: {} trees {} B, {} shrubs {} B, {} logs {} B",
            trees.len(),
            bytes(&trees),
            shrubs.len(),
            bytes(&shrubs),
            logs.len(),
            bytes(&logs)
        );
    }

    /// Chunk generation, classic against grown at `forest` (median of 64 surface chunks
    /// around the forest spawn), and the `Full` bricks over the 16 x 16 x 3 chunks there.
    #[test]
    #[ignore = "reading"]
    fn grown_cost() {
        let hills = OutdoorSource::new(1);
        let classic = ForestSource::new(hills, TreeDensity::Forest, LEAF_FILL);
        let grown = ForestSource::grown(hills, TreeDensity::Forest, 4, Vec::new());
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
        let _ = median_ms(&hills, &coords[..4]);
        let bare = median_ms(&hills, &coords);
        let c = median_ms(&classic, &coords);
        let g = median_ms(&grown, &coords);
        println!(
            "median ms over 64 chunks: bare {bare:.3}, classic {c:.3} ({:.2}x), grown {g:.3} ({:.2}x)",
            c / bare,
            g / bare
        );
        let full = |s: &dyn WorldSource| {
            let mut n = 0usize;
            let cz = hills.height(fx, fy).div_euclid(64);
            for z in cz - 1..=cz + 1 {
                for y in -8..8 {
                    for x in -8..8 {
                        let mut chunk = Chunk::default();
                        s.chunk(
                            ChunkCoord([fx.div_euclid(64) + x, fy.div_euclid(64) + y, z]),
                            &mut chunk,
                        );
                        n += chunk
                            .bricks()
                            .iter()
                            .filter(|b| !matches!(b, svet_world::Brick::Uniform(_)))
                            .count();
                    }
                }
            }
            n
        };
        println!(
            "Full bricks over 16 x 16 x 3 chunks: bare {}, classic {}, grown {}",
            full(&hills),
            full(&classic),
            full(&grown)
        );
    }

    /// Phase 5's reading: coarse generation per clip chunk at levels 1 to 3 (median over the
    /// surface clip chunks of a square around a forested column, one thread) for the bare
    /// hills, the classic forest and the grown forest, and their `Full` bricks per surface clip
    /// chunk (mean).
    #[test]
    #[ignore = "reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn far_cost() {
        use svet_world::{ClipCoord, MipRule};
        let hills = OutdoorSource::new(1);
        let classic = ForestSource::new(hills, TreeDensity::Forest, LEAF_FILL);
        let grown = ForestSource::grown(hills, TreeDensity::Forest, 4, Vec::new());
        let [cx, cy] = [768, -768];
        for level in 1..=3u8 {
            let span = 64 << level;
            let n: i32 = [4, 2, 1][usize::from(level - 1)];
            let mut ats = Vec::new();
            for j in 0..n {
                for i in 0..n {
                    let x = cx + (i - n / 2) * span;
                    let y = cy + (j - n / 2) * span;
                    let z = hills.height(x, y).div_euclid(span);
                    ats.push(ClipCoord::new(
                        level,
                        [x.div_euclid(span), y.div_euclid(span), z],
                    ));
                }
            }
            let read = |s: &dyn WorldSource| {
                let mut ms = Vec::new();
                let mut full = 0usize;
                for _ in 0..3 {
                    for &at in &ats {
                        let mut out = Chunk::default();
                        let t = Instant::now();
                        let fill = s.coarse_chunk(at, MipRule::Half, &mut out);
                        ms.push(t.elapsed().as_secs_f64() * 1e3);
                        if fill == svet_world::ClipFill::Cells {
                            full += out
                                .bricks()
                                .iter()
                                .filter(|b| !matches!(b, svet_world::Brick::Uniform(_)))
                                .count();
                        }
                    }
                }
                ms.sort_by(f64::total_cmp);
                (ms[ms.len() / 2], full as f64 / (3 * ats.len()) as f64)
            };
            let (b, bf) = read(&hills);
            let (c, cf) = read(&classic);
            let (g, gf) = read(&grown);
            println!(
                "level {level}, {} clip chunks: median ms bare {b:.2}, classic {c:.2}, grown \
                 {g:.2}; Full bricks per clip chunk bare {bf:.0}, classic {cf:.0}, grown {gf:.0}",
                ats.len()
            );
        }
    }

    /// The logs the grown form plants over the forest box at seed 1, per density, by turn,
    /// and the share of the box's 64-voxel cells whose centre column has a flat way.
    #[test]
    #[ignore = "reading"]
    fn logs_per_box() {
        use flythrough::trees::LOG_FLAT;
        let hills = OutdoorSource::new(1);
        let [lo, hi] = tree_box();
        for density in [TreeDensity::Sparse, TreeDensity::Forest] {
            let source = ForestSource::grown(hills, density, 4, Vec::new());
            let items = svet_world::Planting::items(source.planted().planting());
            let mut turns = [0usize; 4];
            for p in source.planted().plants(lo, hi) {
                let inside = (0..2).all(|k| (lo[k]..hi[k]).contains(&p.at.0[k]));
                if inside && items[p.item as usize].rest {
                    let k = (0..4).find(|&k| svet_world::plant::z_turn(k) == p.rot);
                    turns[usize::from(k.expect("a z turn"))] += 1;
                }
            }
            let n: usize = turns.iter().sum();
            println!("{density:?}: {n} logs over the box (by z turn {turns:?})");
        }
        let surface = ForestSurface::grown(hills, [0, 0, 1]);
        let (mut n, mut ok) = (0, 0);
        for y in (lo[1]..hi[1]).step_by(64) {
            for x in (lo[0]..hi[0]).step_by(64) {
                n += 1;
                ok += usize::from((0..4).any(|k| surface.log_lies_flat([x + 32, y + 32], k)));
            }
        }
        println!("cells with a way flat within {LOG_FLAT}: {ok} of {n}");
    }
}

/// The material of world voxel `v` in `chunk` (which holds it).
fn at(chunk: &Chunk, v: [i32; 3]) -> MaterialId {
    let v = VoxelCoord(v);
    chunk.brick(v.brick_slot()).get(v.index_in_brick())
}
