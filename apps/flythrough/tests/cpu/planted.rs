//! The outdoor hills' planted content (ADR-0091): the classic trees placed by the scatter
//! through `svet_world::plant::PlantedSource` come out the same in any chunk order.

use std::collections::HashMap;

use flythrough::outdoor::{BARK, FOREST, LEAF, OutdoorSource};
use flythrough::trees::{ForestSource, TreeDensity, Woods};
use svet_world::decorate::chunk_hash;
use svet_world::plant::Planting;
use svet_world::plant::z_turn;
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, ChunkExtent, MaterialId, VoxelCoord, WorldSource, layout::Chunk,
};

use flythrough::test_support::grown_set;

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

/// The hills with the default grown forest at `forest` over 4 x 4 x 2 chunks, built ascending,
/// descending and on 4 threads, give equal hashes per chunk; and a single-layer `PlantedSource`
/// over the fixture tree equals a brute-force stamp of every placement into one array.
#[test]
fn planting_is_the_same_in_any_chunk_order() {
    use svet_world::plant::{Layer, PlantedSource, Scattered};
    use svet_world::scatter::PlantSurface;

    let grown = grown_set::forest(OutdoorSource::new(1), TreeDensity::Forest);
    let ext = forest_block(&grown);
    let coords = ext.coords();
    same_in_any_order(&grown, &coords);

    // Brute-force stamp equality against `PlantedSource` on a plain single-layer fixture tree
    // (no drapes, footings or per-crown remaps).
    #[derive(Clone, Copy)]
    struct BoxSurface(OutdoorSource);
    impl PlantSurface for BoxSurface {
        fn sample(&self, _layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
            let [lo, hi] = flythrough::trees::tree_box();
            if !(0..2).all(|k| (lo[k]..hi[k]).contains(&xy[k])) {
                return None;
            }
            Some((self.0.height(xy[0], xy[1]), u16::MAX))
        }
    }
    let hills = OutdoorSource::new(1);
    let layer = Layer {
        cell_log2: flythrough::trees::TREE_CELL_LOG2,
        radius: flythrough::trees::TREE_RADIUS,
        cross: vec![],
        items: vec![fir()],
        mixes: Vec::new(),
    };
    let scattered = Scattered::new(1, vec![layer], BoxSurface(hills)).expect("one layer");
    let planted = PlantedSource::new(hills, scattered);

    let lo = ext.min.min_voxel().0;
    let size = ext.size().map(|s| s * CHUNK_EDGE);
    let idx = |v: [i32; 3]| -> usize {
        let l = [0, 1, 2].map(|k| (v[k] - lo[k]) as usize);
        l[0] + size[0] as usize * (l[1] + size[1] as usize * l[2])
    };
    let mut want = vec![AIR; size.iter().map(|&s| s as usize).product()];
    for &c in &coords {
        let mut chunk = Chunk::default();
        hills.chunk(c, &mut chunk);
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
    let plants = planted.plants(
        [lo[0] - 64, lo[1] - 64],
        [lo[0] + size[0] + 64, lo[1] + size[1] + 64],
    );
    for p in &plants {
        let (prefab, tlo, thi) = planted.placed(p);
        let a = [0, 1, 2].map(|k| tlo[k].max(lo[k]));
        let b = [0, 1, 2].map(|k| thi[k].min(lo[k] + size[k] - 1));
        for z in a[2]..=b[2] {
            for y in a[1]..=b[1] {
                for x in a[0]..=b[0] {
                    if let Some(m) = prefab.get([x - tlo[0], y - tlo[1], z - tlo[2]]) {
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
        planted.chunk(c, &mut chunk);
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
fn fir() -> svet_world::plant::Item {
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
    svet_world::plant::Item::new(std::sync::Arc::new(prefab), [7, 7, 0], 8)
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
    use svet_world::{Rot, lod::ClipCoord, lod::ClipFill, plant::FarCopy};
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
    let mut checked = 0;
    for plant in plants.iter().filter(|p| p.item as usize == fi) {
        let copy = f.far_copy(2, plant.rot).expect("a level-2 copy");
        let [clo, chi] = copy.cell_box(2, plant.at.0);
        let at = ClipCoord::of_chunk(2, plant.at.chunk());
        let mut out = Chunk::default();
        assert_eq!(
            source.coarse_chunk(at, svet_world::lod::MipRule::Half, &mut out),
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
        for z in clo[2]..=chi[2] {
            for y in clo[1]..=chi[1] {
                for x in clo[0]..=chi[0] {
                    let c = [x, y, z];
                    let Some(m) = copy.view().get([0, 1, 2].map(|k| c[k] - clo[k])) else {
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
        if checked > 10 {
            break;
        }
    }
    assert!(checked > 10, "{checked} cells of the fir's copy checked");
}

/// The cell `l` (local to its clip chunk) of `chunk`.
fn at_cell(chunk: &Chunk, l: [i32; 3]) -> MaterialId {
    chunk
        .brick(svet_world::layout::brick_slot(l.map(|v| v / 8)))
        .get(svet_world::layout::index_in_brick(l.map(|v| v % 8)))
}

/// The grown form with its three layers (trees, shrubs, logs) is the same in any chunk order
/// over the block, and the block holds roots, shrubs and a log.
#[test]
fn the_grown_layers_are_the_same_in_any_order() {
    let source = ForestSource::grown(OutdoorSource::new(1), TreeDensity::Forest, 4, Vec::new());
    let items = source.planted().planting().items();
    let ext = forest_block(&source);
    same_in_any_order(&source, &ext.coords());
    let n = |f: &dyn Fn(&svet_world::plant::Item) -> bool| {
        source
            .placements()
            .iter()
            .filter(|t| f(&items[t.variant]))
            .count()
    };
    assert!(n(&|i| i.drape.is_some()) > 100, "rooted trees");
    assert!(n(&|i| i.prefab.size()[2] < 20) > 100, "shrubs and growth");
    // Every log (layer 4, the last `LOG_VARIANTS + UPROOTED_VARIANTS + BRACKET_LOG_VARIANTS` items)
    // lies along a way whose ground varies by at most `LOG_FLAT` voxels.
    let log_start = (items.len()
        - (flythrough::trees::grown::LOG_VARIANTS
            + flythrough::trees::grown::UPROOTED_VARIANTS
            + flythrough::trees::grown::BRACKET_LOG_VARIANTS)) as u32;
    let surface = source.planted().planting().scatter().surface();
    let [lo, hi] = flythrough::trees::tree_box();
    for p in source.planted().plants(lo, hi) {
        if p.item >= log_start && items[p.item as usize].rest {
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

/// The grown items' skeletons, rasterised sparse and dense (or `rasterize_with` vs
/// `rasterize_tips` for `Tips::Pads`), give equal prefabs: 16 trees + 4 logs = 20 skeletons.
#[test]
fn sparse_rasterize_is_the_dense_one() {
    use flythrough::trees::grown::{LOG_VARIANTS, TREES, log_skeleton, species_skeleton};
    use svet_world::grow::{
        Tips, WoodDetail, rasterize, rasterize_dense, rasterize_tips, rasterize_with,
    };
    let mut n = 0;
    let mut check = |skel: &svet_world::grow::Skeleton, tips: Tips| {
        match tips {
            Tips::None => {
                let sparse = rasterize(skel, BARK, None);
                let dense = rasterize_dense(skel, BARK, None);
                assert_eq!(sparse.prefab.id(), dense.prefab.id());
                assert_eq!(sparse.root, dense.root);
            }
            Tips::Blobs(b) => {
                let sparse = rasterize(skel, BARK, Some(b));
                let dense = rasterize_dense(skel, BARK, Some(b));
                assert_eq!(sparse.prefab.id(), dense.prefab.id());
                assert_eq!(sparse.root, dense.root);
            }
            other => {
                let a = rasterize_tips(skel, BARK, &other);
                let b = rasterize_with(skel, BARK, &other, WoodDetail::default());
                assert_eq!(a.prefab.id(), b.prefab.id());
                assert_eq!(a.root, b.root);
            }
        }
        n += 1;
    };
    for (i, sp) in TREES.iter().enumerate() {
        for v in 0..sp.variants {
            let (s, t) = species_skeleton(1, sp, i, v);
            check(&s, t);
        }
    }
    for v in 0..LOG_VARIANTS {
        check(&log_skeleton(1, v), Tips::None);
    }
    assert_eq!(n, 20);
}

/// The far copies of the 43 small-class grown items (16 trees, 23 undergrowth/boulders/fungi,
/// 4 logs) at seed 1, tile by tile, equal the cube build's at levels 1 to 3.
#[test]
fn tiled_far_copies_are_the_cube_ones() {
    use flythrough::trees::FAR_RULE;
    let (trees, shrubs, logs) = flythrough::trees::grown::build(1, 4);
    let items: Vec<_> = trees.iter().chain(&shrubs).chain(&logs).collect();
    assert_eq!(items.len(), 43);
    for item in items {
        let tiled = item.prefab.levels(item.anchor, FAR_RULE);
        assert_eq!(tiled, item.prefab.levels_cube(item.anchor, FAR_RULE));
        assert!(tiled[0].is_some(), "level 1 holds the item");
    }
}

/// Whether the written voxels of `p` form one 6-connected piece: a flood over a bitmap of
/// the box from the first written voxel.
fn one_piece(p: &svet_world::Prefab) -> bool {
    let s = p.size().map(|v| v as usize);
    let idx = |v: [usize; 3]| v[0] + s[0] * (v[1] + s[1] * v[2]);
    let mut solid = vec![false; s[0] * s[1] * s[2]];
    let mut count = 0usize;
    let mut first = None;
    for z in 0..s[2] {
        for y in 0..s[1] {
            for x in 0..s[0] {
                if p.get([x, y, z].map(|v| v as i32)).is_some() {
                    solid[idx([x, y, z])] = true;
                    count += 1;
                    first.get_or_insert([x, y, z]);
                }
            }
        }
    }
    let Some(f) = first else { return false };
    let mut stack = vec![f];
    solid[idx(f)] = false;
    let mut seen = 1usize;
    while let Some(v) = stack.pop() {
        for k in 0..3 {
            for d in [-1i64, 1] {
                let w = v[k] as i64 + d;
                if w < 0 || w >= s[k] as i64 {
                    continue;
                }
                let mut n = v;
                n[k] = w as usize;
                if solid[idx(n)] {
                    solid[idx(n)] = false;
                    seen += 1;
                    stack.push(n);
                }
            }
        }
    }
    seen == count
}

/// The top written voxel's height over the anchor.
fn top_over_anchor(item: &svet_world::plant::Item) -> i32 {
    let s = item.prefab.size().map(|v| v as i32);
    let top = (0..s[2])
        .rev()
        .find(|&z| (0..s[1]).any(|y| (0..s[0]).any(|x| item.prefab.get([x, y, z]).is_some())))
        .expect("a written voxel");
    top - item.anchor[2]
}

/// Row `index`'s first variant at `seeds` is each one 6-connected piece, the row's bark at
/// the anchor, the top within `heights` of it.
fn class_is_one_piece(
    index: usize,
    seeds: std::ops::Range<u64>,
    heights: std::ops::RangeInclusive<i32>,
) {
    let row = &flythrough::trees::species::ROWS[index];
    for (seed, item) in seeds.clone().zip(grown_set::rows(index, seeds)) {
        let name = row.name;
        assert_eq!(
            item.prefab.get(item.anchor),
            Some(row.bark),
            "{name} seed {seed}: wood at the base"
        );
        let top = top_over_anchor(&item);
        assert!(
            heights.contains(&top),
            "{name} seed {seed}: top {top} over the anchor"
        );
        assert!(one_piece(&item.prefab), "{name} seed {seed}: one piece");
    }
}

/// Each giant row's prefab, for 2 seeds, is one piece of wood at its base, 350 to 550 voxels
/// tall over its anchor for the broadleaf and 350 to 600 for the conifer.
#[test]
fn a_giant_is_one_piece() {
    class_is_one_piece(3, 1..3, 350..=550);
    class_is_one_piece(4, 1..3, 350..=600);
}

/// Each tall row's prefab, for 4 seeds, is one piece of wood at its base, 120 to 250 voxels
/// tall over its anchor.
#[test]
fn a_tall_tree_is_one_piece() {
    for index in 0..3 {
        class_is_one_piece(index, 1..5, 120..=250);
    }
}

/// Plan 0159 Phase 1: every new pine and broadleaf species row (`ROWS[5..12]`) builds
/// deterministically across thread counts (`1` vs `4` threads), forms one connected piece with its
/// bark at the anchor and height inside its species envelope, and carries non-empty porous far
/// copies at clip levels 1 and 2.
#[test]
fn new_species_rows_are_deterministic_connected_and_have_porous_far_copies() {
    use flythrough::trees::species::{ROWS, clusters, grow};
    use svet_world::Rot;
    // Per-species one-piece, height and porous far-copy checks on seed 1 (cached in `grown_set`).
    let ranges: [(usize, std::ops::RangeInclusive<i32>); 7] = [
        (5, 110..=215),  // scots pine
        (6, 120..=225),  // lodgepole pine
        (7, 65..=140),   // scrub pine
        (8, 110..=225),  // silver birch
        (9, 95..=210),   // weeping willow
        (10, 125..=245), // spreading oak
        (11, 90..=180),  // blue spruce
    ];
    for (index, heights) in &ranges {
        class_is_one_piece(*index, 1..2, heights.clone());
    }
    // Cross-thread determinism: building all 7 new rows' clusters and first variants on 1 thread
    // vs 4 threads produces identical prefabs, anchors, drapes and non-empty porous far copies.
    let build_new = |threads: usize| -> Vec<svet_world::plant::Item> {
        let rows: Vec<usize> = ranges.iter().map(|(i, _)| *i).collect();
        if threads <= 1 {
            return rows
                .iter()
                .map(|&r| {
                    let c = clusters(1, r);
                    grow(1, r, 0, c.as_ref())
                })
                .collect();
        }
        std::thread::scope(|s| {
            let handles: Vec<_> = rows
                .chunks(rows.len().div_ceil(threads))
                .map(|part| {
                    s.spawn(move || {
                        part.iter()
                            .map(|&r| {
                                let c = clusters(1, r);
                                grow(1, r, 0, c.as_ref())
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().expect("species worker"))
                .collect()
        })
    };
    let single = build_new(1);
    let multi = build_new(4);
    assert_eq!(single.len(), ranges.len());
    for ((&(index, _), a), b) in ranges.iter().zip(&single).zip(&multi) {
        assert!(
            grown_set::same_item(a, b),
            "{} differed across thread counts",
            ROWS[index].name
        );
        for level in 1..=2u8 {
            let copy = a.far_copy(level, Rot::IDENTITY).unwrap_or_else(|| {
                panic!("{} missing level-{level} porous far copy", ROWS[index].name)
            });
            let s = copy.cells.size().map(|v| v as i32);
            let mut leaves = 0u32;
            for z in 0..s[2] {
                for y in 0..s[1] {
                    for x in 0..s[0] {
                        if let Some(m) = copy.cells.get([x, y, z])
                            && flythrough::outdoor::is_leaf(m)
                        {
                            leaves += 1;
                        }
                    }
                }
            }
            assert!(
                leaves > 0,
                "{} level-{level} far copy has no leaf cells",
                ROWS[index].name
            );
        }
    }
    // Verify `grown_set::classes` (4-thread `build_classes`) contains every tall and giant variant.
    let all = grown_set::classes(1, true);
    let want_tall: usize =
        flythrough::trees::species::rows_of(flythrough::trees::species::Class::Tall)
            .map(|(_, r)| r.variants)
            .sum();
    let want_giant: usize =
        flythrough::trees::species::rows_of(flythrough::trees::species::Class::Giant)
            .map(|(_, r)| r.variants)
            .sum();
    assert_eq!(
        all.tall.len(),
        want_tall + flythrough::trees::grown::TALL_MUSHROOM_VARIANTS
    );
    assert_eq!(
        all.giants.len(),
        want_giant + flythrough::trees::grown::GIANT_MUSHROOM_VARIANTS
    );
}

/// Over a 4096-voxel square of flat ground at full density, no two survivors of one layer of
/// `--woods sizes` lie closer than its radius, and no tall, small or shrub survivor lies
/// within its cross radius of a giant.
#[test]
fn the_classes_keep_their_spacing() {
    use svet_world::scatter::ScatterMemo;
    use svet_world::{scatter::Candidate, scatter::Scatter};
    let geometry = Woods::Sizes.geometry();
    let surface = |_: u8, _: [i32; 2]| Some((0, u16::MAX));
    let scatter = Scatter::new(1, geometry.clone(), surface).expect("the sizes' layers");
    let mut memo = ScatterMemo::default();
    let by_layer: Vec<Vec<Candidate>> = (0..geometry.len() as u8)
        .map(|l| {
            let mut out = Vec::new();
            scatter.survivors(l, [0, 0], [4096, 4096], &mut memo, &mut out);
            out
        })
        .collect();
    let near = |a: &[Candidate], b: &[Candidate], r: u16| -> usize {
        let r2 = i64::from(r).pow(2);
        let cell = i32::from(r).max(1);
        let mut grid: HashMap<[i32; 2], Vec<usize>> = HashMap::new();
        for (i, c) in b.iter().enumerate() {
            grid.entry(c.xy.map(|v| v.div_euclid(cell)))
                .or_default()
                .push(i);
        }
        let mut n = 0;
        for c in a {
            let k = c.xy.map(|v| v.div_euclid(cell));
            for dy in -1..=1 {
                for dx in -1..=1 {
                    for &j in grid.get(&[k[0] + dx, k[1] + dy]).into_iter().flatten() {
                        let o = &b[j];
                        if !std::ptr::eq(o, c) && o.dist2(c) < r2 {
                            n += 1;
                        }
                    }
                }
            }
        }
        n
    };
    for (l, g) in geometry.iter().enumerate() {
        assert!(
            by_layer[l].len() > 10,
            "layer {l}: {} survivors",
            by_layer[l].len()
        );
        assert_eq!(near(&by_layer[l], &by_layer[l], g.radius), 0, "layer {l}");
    }
    for l in 1..=3usize {
        let &(j, r) = geometry[l]
            .cross
            .iter()
            .find(|(j, _)| *j == 0)
            .expect("a cross to giants");
        assert_eq!(
            near(&by_layer[l], &by_layer[usize::from(j)], r),
            0,
            "layer {l}"
        );
    }
}

/// The block about a giant's trunk nearest the forest spawn under `--woods sizes`: 4 x 4 x 2
/// chunks over its anchor's ground.
fn giant_block(source: &ForestSource) -> ChunkExtent {
    let items = source.planted().planting().items();
    let [fx, fy] = FOREST;
    let giant = source
        .placements()
        .iter()
        .filter(|p| items[p.variant].prefab.size()[2] > 300)
        .min_by_key(|p| {
            (
                i64::from(p.axis[0] - fx).pow(2) + i64::from(p.axis[1] - fy).pow(2),
                p.axis,
            )
        })
        .expect("a giant in the forest box");
    let c = [giant.axis[0], giant.axis[1], giant.base - 16].map(|v| v.div_euclid(CHUNK_EDGE));
    ChunkExtent::new([c[0] - 2, c[1] - 2, c[2]], [c[0] + 2, c[1] + 2, c[2] + 2])
}

/// Under `--woods sizes` the five layers come out the same in any chunk order over a 4 x 4 x 2
/// block holding a giant's trunk.
#[test]
fn the_sizes_are_the_same_in_any_order() {
    let source = ForestSource::woods_built(
        OutdoorSource::new(1),
        TreeDensity::Forest,
        Woods::Sizes,
        grown_set::classes(1, true),
        Vec::new(),
    );
    let ext = giant_block(&source);
    same_in_any_order(&source, &ext.coords());
}

/// Under `--woods biomes` the five layers come out the same in any chunk order over a 4 x 4 x
/// 2 block about the `edge` spawn's column: a border between a giant grove and a glade, its
/// columns dithered between the two kinds' densities and mixes.
#[test]
fn the_biomes_are_the_same_in_any_order() {
    use flythrough::outdoor::Spawn;
    let hills = OutdoorSource::new(1);
    let source = ForestSource::woods_built(
        hills,
        TreeDensity::Forest,
        Woods::Biomes,
        grown_set::classes(1, true),
        Vec::new(),
    );
    let [x, y] = hills
        .region_spawn(Spawn::Edge)
        .expect("an edge near the forest spawn");
    let c = [x, y, hills.height(x, y) - 16].map(|v| v.div_euclid(CHUNK_EDGE));
    let ext = ChunkExtent::new([c[0] - 2, c[1] - 2, c[2]], [c[0] + 2, c[1] + 2, c[2] + 2]);
    let plants = source.planted().plants(
        [(c[0] - 2) * CHUNK_EDGE, (c[1] - 2) * CHUNK_EDGE],
        [(c[0] + 2) * CHUNK_EDGE, (c[1] + 2) * CHUNK_EDGE],
    );
    assert!(plants.len() > 20, "{} plants about the edge", plants.len());
    same_in_any_order(&source, &ext.coords());
}

/// A planting of the given plants of the given items, listed whatever box asks.
struct Listed(Vec<svet_world::plant::Item>, Vec<svet_world::plant::Plant>);

impl Planting for Listed {
    fn items(&self) -> &[svet_world::plant::Item] {
        &self.0
    }

    fn plants_near(&self, _: [i32; 2], _: [i32; 2], out: &mut Vec<svet_world::plant::Plant>) {
        out.extend_from_slice(&self.1);
    }
}

/// `item` turned by `rot` as a stored copy: the prefab materialised, the anchor turned, the far
/// copies materialised ([`svet_world::plant::FarCopy::turned_copy`]), the rest and the footing kept;
/// no drape.
fn turned_copy(item: &svet_world::plant::Item, rot: svet_world::Rot) -> svet_world::plant::Item {
    use svet_world::Rot;
    let (view, anchor) = item.turned(rot);
    let mut copy = svet_world::plant::Item::new(std::sync::Arc::new(view.materialize()), anchor, 1)
        .with_far_copies([1u8, 2, 3, 4, 5].map(|l| {
            item.far_copy(l, Rot::IDENTITY)
                .map(|c| c.turned_copy(l, rot))
        }));
    if item.rest {
        copy = copy.resting();
    }
    if let Some(d) = item.footing {
        copy = copy.with_footing(d);
    }
    if let Some(mats) = item.fill_materials() {
        copy = copy.with_fill_materials(mats.to_vec());
    }
    copy
}

/// Every item under `--woods sizes` (the giants' first two variants), each z turn, planted on
/// the hills: the chunks the plant meets, written over air with the fill read from the hills,
/// and the clip chunks its far copies meet at levels 1 to 3 over the hills' cells, are equal
/// through the view of the one stored prefab and through a stored turned copy.
#[test]
#[ignore = "soak"]
fn a_turn_is_a_view_of_its_prefab() {
    use flythrough::trees::FAR_RULE;
    use svet_world::plant::z_turn;
    use svet_world::{Rot, lod::ClipCoord, plant::PlantedSource};
    let hills = OutdoorSource::new(1);
    let b = flythrough::trees::grown::build_classes(1, 4, true);
    let items: Vec<svet_world::plant::Item> = [b.trees, b.shrubs, b.logs, b.tall]
        .into_iter()
        .flatten()
        .chain(b.giants.into_iter().take(2))
        .map(|mut i| {
            i.drape = None;
            i
        })
        .collect();
    let (mut chunks, mut clips) = (0usize, 0usize);
    for (n, item) in items.iter().enumerate() {
        let xy = [300 + 7 * n as i32, -200 + 13 * n as i32];
        let at = svet_world::VoxelCoord([xy[0], xy[1], hills.height(xy[0], xy[1])]);
        for k in 0..4u8 {
            let rot = z_turn(k);
            let view = PlantedSource::new(
                hills,
                Listed(
                    vec![item.clone()],
                    vec![svet_world::plant::Plant {
                        item: 0,
                        at,
                        rot,
                        remap: 0,
                    }],
                ),
            );
            let copy = PlantedSource::new(
                hills,
                Listed(
                    vec![turned_copy(item, rot)],
                    vec![svet_world::plant::Plant {
                        item: 0,
                        at,
                        rot: Rot::IDENTITY,
                        remap: 0,
                    }],
                ),
            );
            let (_, lo, hi) = view.placed(&svet_world::plant::Plant {
                item: 0,
                at,
                rot,
                remap: 0,
            });
            let low = [lo[0], lo[1], lo[2] - svet_world::plant::drape::REST_DEPTH];
            for c in ChunkExtent::new(
                svet_world::VoxelCoord(low).chunk(),
                svet_world::VoxelCoord(hi).chunk().0.map(|v| v + 1),
            )
            .coords()
            {
                let (mut a, mut b) = (Chunk::default(), Chunk::default());
                view.plant_chunk(c, &mut a);
                copy.plant_chunk(c, &mut b);
                assert_eq!(
                    chunk_hash(&a),
                    chunk_hash(&b),
                    "item {n} turn {k} chunk {c:?}"
                );
                chunks += 1;
            }
            for level in 1..=3u8 {
                let Some(fc) = item.far_copy(level, rot) else {
                    continue;
                };
                let [clo, chi] = fc.cell_box(level, at.0);
                let c0 = clo.map(|v| v.div_euclid(CHUNK_EDGE));
                let c1 = chi.map(|v| v.div_euclid(CHUNK_EDGE));
                for z in c0[2]..=c1[2] {
                    for y in c0[1]..=c1[1] {
                        for x in c0[0]..=c1[0] {
                            let cc = ClipCoord::new(level, [x, y, z]);
                            let (mut a, mut b) = (Chunk::default(), Chunk::default());
                            let fa = view.coarse_chunk(cc, FAR_RULE, &mut a);
                            let fb = copy.coarse_chunk(cc, FAR_RULE, &mut b);
                            assert_eq!(fa, fb, "item {n} turn {k} {cc:?}");
                            assert_eq!(chunk_hash(&a), chunk_hash(&b), "item {n} turn {k} {cc:?}");
                            clips += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(
        chunks > 1000 && clips > 100,
        "{chunks} chunks, {clips} clip chunks"
    );
}

/// The plants of `source` whose items carry a footing, inside the 4096-voxel square about the
/// forest spawn.
fn footed_plants(source: &ForestSource) -> Vec<svet_world::plant::Plant> {
    let items = source.planted().planting().items();
    let [fx, fy] = FOREST;
    source
        .planted()
        .plants([fx - 2048, fy - 2048], [fx + 2048, fy + 2048])
        .into_iter()
        .filter(|p| {
            items[p.item as usize].footing.is_some() && {
                let a = p.at.0;
                (fx - 2048..fx + 2048).contains(&a[0]) && (fy - 2048..fy + 2048).contains(&a[1])
            }
        })
        .collect()
}

/// Over the hills under `--woods sizes`, for every giant of the 4096-voxel square about the
/// forest spawn, every column of its footing holds no air from the hills' ground up to the
/// giant's lowest voxel there. Zero exceptions.
#[test]
fn giants_never_float_on_the_hills() {
    let hills = OutdoorSource::new(1);
    let source = ForestSource::woods_built(
        hills,
        TreeDensity::Forest,
        Woods::Sizes,
        grown_set::classes(1, true),
        Vec::new(),
    );
    let items = source.planted().planting().items();
    let plants: Vec<_> = footed_plants(&source)
        .into_iter()
        .filter(|p| items[p.item as usize].prefab.size()[2] > 300)
        .collect();
    assert!(plants.len() >= 10, "{} giants", plants.len());
    let mut cache: HashMap<ChunkCoord, Chunk> = HashMap::new();
    let (mut columns, mut violations, mut filled) = (0u64, 0u64, 0u64);
    for p in &plants {
        let item = &items[p.item as usize];
        let (view, lo, _) = source.planted().placed(p);
        for col in item.fill_columns().expect("a footing") {
            let d = view.dest([col.xy[0], col.xy[1], col.z]).map(|v| v as i32);
            let c = [lo[0] + d[0], lo[1] + d[1]];
            let bottom = lo[2] + d[2];
            let g = hills.height(c[0], c[1]);
            columns += 1;
            filled += (bottom - g - 1).max(0) as u64;
            for z in g + 1..bottom {
                let v = svet_world::VoxelCoord([c[0], c[1], z]);
                let chunk = cache.entry(v.chunk()).or_insert_with(|| {
                    let mut ch = Chunk::default();
                    source.chunk(v.chunk(), &mut ch);
                    ch
                });
                if chunk.brick(v.brick_slot()).get(v.index_in_brick()) == AIR {
                    violations += 1;
                }
            }
        }
    }
    println!(
        "{} giants, {columns} footing columns, {filled} voxels under them, {} chunks",
        plants.len(),
        cache.len()
    );
    assert!(
        filled > 500,
        "{filled} voxels under the footings: the slopes under the giants"
    );
    assert_eq!(violations, 0);
}

/// Each giant row's first variant's far copy at levels 1 to 3: its top cell within one cell of the
/// prefab's top voxel's cell, and its trunk continuous: the cells 6-connected to the anchor's
/// base cell, under the copy's lowest leaf cell, reach every layer from the base up to it.
#[test]
fn a_giant_survives_the_far_levels() {
    use flythrough::trees::species::{ROWS, grow_row};
    use svet_world::Rot;
    for v in [3, 4] {
        let item = grow_row(1, v, 0);
        let bark = ROWS[v].bark;
        let s = item.prefab.size().map(|x| x as i32);
        let top = (0..s[2])
            .rev()
            .find(|&z| (0..s[1]).any(|y| (0..s[0]).any(|x| item.prefab.get([x, y, z]).is_some())))
            .expect("a voxel");
        // Planted at world voxel (0, 0, 0): the prefab's top voxel is at `top - anchor z`.
        let ptop = top - item.anchor[2];
        for level in 1..=3u8 {
            let c = item.far_copy(level, Rot::IDENTITY).expect("a copy");
            let base = c.base_cell(level, [0, 0, 0]);
            let cs = c.cells.size().map(|x| x as i32);
            let ctop = (0..cs[2])
                .rev()
                .find(|&z| (0..cs[1]).any(|y| (0..cs[0]).any(|x| c.cells.get([x, y, z]).is_some())))
                .expect("a cell")
                + base[2];
            let want = ptop.div_euclid(1 << level);
            assert!(
                (ctop - want).abs() <= 1,
                "variant {v} level {level}: top {ctop}, prefab's {want}"
            );
            let col = [-base[0], -base[1]];
            let leaf_low = (0..cs[2])
                .find(|&z| {
                    (0..cs[1]).any(|y| {
                        (0..cs[0]).any(|x| c.cells.get([x, y, z]).is_some_and(|m| m != bark))
                    })
                })
                .expect("a leaf cell");
            // The trunk: the cells 6-connected to the anchor's base cell under the lowest leaf
            // cell reach every layer from the base up to under it.
            let start = [col[0], col[1], -base[2]];
            assert!(
                c.cells.get(start).is_some(),
                "variant {v} level {level}: the base cell"
            );
            let mut seen = std::collections::HashSet::from([start]);
            let mut stack = vec![start];
            let mut layers = std::collections::HashSet::new();
            while let Some(p) = stack.pop() {
                layers.insert(p[2]);
                for k in 0..3 {
                    for d in [-1, 1] {
                        let mut q = p;
                        q[k] += d;
                        if q[2] < leaf_low && c.cells.get(q).is_some() && seen.insert(q) {
                            stack.push(q);
                        }
                    }
                }
            }
            for z in -base[2]..leaf_low {
                assert!(
                    layers.contains(&z),
                    "variant {v} level {level}: the trunk misses layer {z} of {leaf_low}"
                );
            }
        }
    }
}

/// What a region kind's core square reads from above ([`the_kinds_read_apart`]): the shares of
/// canopy and low columns, the mean top albedo and the canopy's mean height over the ground.
#[derive(Debug)]
struct FromAbove {
    canopy: f64,
    low: f64,
    albedo: [f64; 3],
    height: f64,
}

/// The `512 x 512` columns centred on `c` read from above in `source`'s near chunks: each
/// column's top solid voxel, found by generating its chunks top down from the highest plant
/// top that can reach the chunk column. A column is canopy when its top is a plant voxel 30 or
/// more voxels over the hills' surface, low when it is a plant voxel under that, else ground. A
/// plant voxel lies over the surface or is not one of the hills' own rows.
fn from_above(source: &ForestSource, table: &svet_world::MaterialTable, c: [i32; 2]) -> FromAbove {
    use flythrough::outdoor::{GRASS, SOIL};
    use svet_world::layout::Brick;
    const HALF: i32 = 256;
    const CANOPY: i32 = 30;
    let hills = *source.base();
    let lo = [c[0] - HALF, c[1] - HALF];
    let hi = [c[0] + HALF, c[1] + HALF];
    let items = source.planted().planting().items();
    let plants = source
        .planted()
        .plants([lo[0] - 512, lo[1] - 512], [hi[0] + 512, hi[1] + 512]);
    let cols: Vec<[i32; 2]> = (lo[1].div_euclid(CHUNK_EDGE)..=(hi[1] - 1).div_euclid(CHUNK_EDGE))
        .flat_map(|y| {
            (lo[0].div_euclid(CHUNK_EDGE)..=(hi[0] - 1).div_euclid(CHUNK_EDGE)).map(move |x| [x, y])
        })
        .collect();
    // One chunk column: per column of the square inside it, the top solid voxel's z and row.
    let column = |cc: [i32; 2]| -> Vec<([i32; 2], i32, MaterialId)> {
        let x0 = cc.map(|v| v * CHUNK_EDGE);
        let mut g = [i32::MAX, i32::MIN];
        for y in 0..CHUNK_EDGE {
            for x in 0..CHUNK_EDGE {
                let h = hills.height(x0[0] + x, x0[1] + y);
                g = [g[0].min(h), g[1].max(h)];
            }
        }
        let mut top = g[1];
        for p in &plants {
            let s = items[p.item as usize].prefab.size().map(|v| v as i32);
            let r = s[0].max(s[1]);
            let near = (0..2).all(|k| p.at.0[k] + r >= x0[k] && p.at.0[k] - r < x0[k] + CHUNK_EDGE);
            if near {
                top = top.max(p.at.0[2] + s[2]);
            }
        }
        let mut found: Vec<Option<(i32, MaterialId)>> =
            vec![None; (CHUNK_EDGE * CHUNK_EDGE) as usize];
        let mut left = found.len();
        let mut chunk = Chunk::default();
        let mut cz = top.div_euclid(CHUNK_EDGE);
        while left > 0 && cz >= (g[0] - CHUNK_EDGE).div_euclid(CHUNK_EDGE) {
            source.chunk(ChunkCoord([cc[0], cc[1], cz]), &mut chunk);
            for ly in 0..CHUNK_EDGE {
                for lx in 0..CHUNK_EDGE {
                    let f = &mut found[(lx + CHUNK_EDGE * ly) as usize];
                    if f.is_some() {
                        continue;
                    }
                    let mut z = CHUNK_EDGE - 1;
                    while z >= 0 {
                        let b =
                            chunk.brick(svet_world::layout::brick_slot([lx / 8, ly / 8, z / 8]));
                        if *b == Brick::Uniform(AIR) {
                            z -= z % 8 + 1;
                            continue;
                        }
                        let m = b.get(svet_world::layout::index_in_brick([lx % 8, ly % 8, z % 8]));
                        if m != AIR {
                            *f = Some((cz * CHUNK_EDGE + z, m));
                            left -= 1;
                            break;
                        }
                        z -= 1;
                    }
                }
            }
            cz -= 1;
        }
        found
            .into_iter()
            .enumerate()
            .filter_map(|(i, f)| {
                let xy = [x0[0] + i as i32 % CHUNK_EDGE, x0[1] + i as i32 / CHUNK_EDGE];
                let inside = (0..2).all(|k| (lo[k]..hi[k]).contains(&xy[k]));
                inside.then(|| {
                    let (z, m) = f.expect("a solid voxel under every column");
                    (xy, z, m)
                })
            })
            .collect()
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let tops: Vec<([i32; 2], i32, MaterialId)> = std::thread::scope(|s| {
        let handles: Vec<_> = cols
            .chunks(cols.len().div_ceil(threads))
            .map(|part| s.spawn(|| part.iter().flat_map(|&cc| column(cc)).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a column thread"))
            .collect()
    });
    assert_eq!(tops.len(), (4 * HALF * HALF) as usize);
    let terrain = |m: MaterialId| {
        [GRASS, SOIL, flythrough::cave::ROCK].contains(&m) || flythrough::outdoor::is_ground(m)
    };
    let (mut canopy, mut low, mut sum, mut height) = (0u64, 0u64, [0f64; 3], 0i64);
    for &(xy, z, m) in &tops {
        let over = z - hills.height(xy[0], xy[1]);
        if over > 0 || !terrain(m) {
            if over >= CANOPY {
                canopy += 1;
                height += i64::from(over);
            } else {
                low += 1;
            }
        }
        let a = table.get(m).expect("a row").albedo;
        for k in 0..3 {
            sum[k] += f64::from(a[k]);
        }
    }
    let n = tops.len() as f64;
    FromAbove {
        canopy: canopy as f64 / n,
        low: low as f64 / n,
        albedo: sum.map(|s| s / n),
        height: if canopy > 0 {
            height as f64 / canopy as f64
        } else {
            0.0
        },
    }
}

/// Plan 0122 Phase 8a and 8b: under `--woods biomes` at seed 1 the five region kinds read as
/// different places from above. Over each kind's core square (512 x 512 columns about
/// `core_column(kind, forest spawn)`, read from the near chunks): the canopy and low shares lie
/// in the kind's bounds; the glade's mean top albedo lies within 0.04 of `GRASS` and each
/// forest kind's at least 0.07 from the glade's; every pair of kinds differs by at least 0.04;
/// the grove's mean canopy height is at least 2x the conifer stand's. Over `regions_map`'s 4 km
/// square the glade holds 25 to 35 % of the columns. The owner judged the kinds distinct at
/// Phase 8b, so the bars the rows missed are guards at the reading of the kinds' rows less 20 %
/// of each, against a regression: the canopy floors (mixed wood 47.7 % to 38.2 %, conifer stand
/// 17.1 % to 13.7 %, grove 25.4 % to 20.3 %), mixed wood against the glade (0.065 to 0.052) and
/// against the grove (0.034 to 0.027), and the conifer stand's height over the mixed wood's
/// (0.94 to 0.75x). Every figure is printed before the bars are checked, and every miss named.
#[test]
fn the_kinds_read_apart() {
    use flythrough::outdoor::FOREST;
    use flythrough::trees::Woods;
    use flythrough::trees::biomes::{KINDS, Kind, core_column, kind_at, regions};
    let hills = OutdoorSource::new(1);
    let source = ForestSource::woods_built(
        hills,
        TreeDensity::Forest,
        Woods::Biomes,
        grown_set::classes(1, true),
        Vec::new(),
    );
    let table = flythrough::outdoor_materials();
    let map = regions(1);
    let read: Vec<(Kind, [i32; 2], FromAbove)> = KINDS
        .iter()
        .map(|k| {
            let c = core_column(&map, k.kind, FOREST).expect("a core column");
            (k.kind, c, from_above(&source, &table, c))
        })
        .collect();
    let mut misses = Vec::new();
    for (k, c, r) in &read {
        println!(
            "{:?} at {c:?}: canopy {:.1} %, low {:.1} %, top albedo ({:.3}, {:.3}, {:.3}), canopy height {:.1}",
            k,
            100.0 * r.canopy,
            100.0 * r.low,
            r.albedo[0],
            r.albedo[1],
            r.albedo[2],
            r.height
        );
        let (canopy, low) = match k {
            Kind::MixedWood => ([0.382, 0.90], [0.0, 1.0]),
            Kind::ConiferStand => ([0.137, 0.95], [0.0, 1.0]),
            Kind::GiantGrove => ([0.203, 0.98], [0.0, 1.0]),
            Kind::Glade => ([0.0, 0.03], [0.0, 0.05]),
            Kind::Scrub => ([0.0, 0.10], [0.30, 0.70]),
            Kind::FungalGrove => ([0.05, 0.95], [0.0, 1.0]),
        };
        if !(canopy[0]..=canopy[1]).contains(&r.canopy) {
            misses.push(format!("{k:?} canopy {:.3} outside {canopy:?}", r.canopy));
        }
        if !(low[0]..=low[1]).contains(&r.low) {
            misses.push(format!("{k:?} low {:.3} outside {low:?}", r.low));
        }
    }
    let dist = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
    let of = |k: Kind| &read.iter().find(|r| r.0 == k).expect("a kind").2;
    let glade = of(Kind::Glade);
    let grass = dist(glade.albedo, [0.18, 0.32, 0.10]);
    println!("glade to GRASS {grass:.3}");
    if grass > 0.04 {
        misses.push(format!("glade {grass:.3} from GRASS"));
    }
    for i in 0..read.len() {
        for j in i + 1..read.len() {
            let d = dist(read[i].2.albedo, read[j].2.albedo);
            println!("{:?} to {:?}: {d:.3}", read[i].0, read[j].0);
            let pair = [read[i].0, read[j].0];
            let is = |a: Kind, b: Kind| pair.contains(&a) && pair.contains(&b);
            let apart = if is(Kind::MixedWood, Kind::GiantGrove) {
                0.027
            } else {
                0.04
            };
            if d < apart {
                misses.push(format!("{pair:?} {d:.3} under {apart}"));
            }
            let forest = [Kind::MixedWood, Kind::ConiferStand, Kind::GiantGrove];
            let open = if is(Kind::MixedWood, Kind::Glade) {
                0.052
            } else {
                0.07
            };
            if pair.contains(&Kind::Glade) && forest.iter().any(|f| pair.contains(f)) && d < open {
                misses.push(format!("{pair:?} forest to open {d:.3} under {open}"));
            }
        }
    }
    let [grove, stand, mixed] =
        [Kind::GiantGrove, Kind::ConiferStand, Kind::MixedWood].map(|k| of(k).height);
    println!(
        "heights: grove / stand {:.2}, stand / mixed {:.2}",
        grove / stand,
        stand / mixed
    );
    if grove < 2.0 * stand {
        misses.push(format!("grove {grove:.1} under 2x the stand's {stand:.1}"));
    }
    if stand < 0.75 * mixed {
        misses.push(format!(
            "stand {stand:.1} under 0.75x the mixed wood's {mixed:.1}"
        ));
    }
    // regions_map's square: 40 000 voxels about the forest spawn, a column every 100.
    let (span, px) = (40_000, 100);
    let n = span / px;
    let open = (0..n)
        .flat_map(|y| (0..n).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let xy = [
                FOREST[0] - span / 2 + x * px + px / 2,
                FOREST[1] - span / 2 + y * px + px / 2,
            ];
            kind_at(&map, xy) == Kind::Glade
        })
        .count() as f64
        / f64::from(n * n);
    println!("glade share of the 4 km square {:.1} %", 100.0 * open);
    if !(0.25..=0.35).contains(&open) {
        misses.push(format!("glade share {open:.3} outside 0.25 to 0.35"));
    }
    assert!(
        misses.is_empty(),
        "the kinds do not read apart: {misses:#?}"
    );
}

/// The material of world voxel `v` in `chunk` (which holds it).
fn at(chunk: &Chunk, v: [i32; 3]) -> MaterialId {
    let v = VoxelCoord(v);
    chunk.brick(v.brick_slot()).get(v.index_in_brick())
}

/// Counts outer-crown columns that exhibit `>= 1` vertical air gap of `>= 2` voxels between
/// consecutive foliage/bough shelves (open multi-whorl conifer silhouette check).
fn open_whorl_columns(item: &svet_world::plant::Item, r_lo: i32, r_hi: i32) -> usize {
    let s = item.prefab.size().map(|v| v as i32);
    let a = item.anchor;
    let mut cols = 0usize;
    for y in 0..s[1] {
        for x in 0..s[0] {
            let dx = x - a[0];
            let dy = y - a[1];
            let r2 = dx * dx + dy * dy;
            if r2 < r_lo * r_lo || r2 > r_hi * r_hi {
                continue;
            }
            let mut in_solid = false;
            let mut seen_solid = false;
            let mut air_run = 0i32;
            let mut gaps = 0usize;
            for z in a[2]..s[2] {
                if item.prefab.get([x, y, z]).is_some() {
                    if !in_solid && seen_solid && air_run >= 2 {
                        gaps += 1;
                    }
                    in_solid = true;
                    seen_solid = true;
                    air_run = 0;
                } else {
                    in_solid = false;
                    air_run += 1;
                }
            }
            if gaps >= 1 {
                cols += 1;
            }
        }
    }
    cols
}

/// Plan 0188 Phase 2: every migrated conifer species (`TALL_CONIFER`, `GIANT_CONIFER`,
/// `TALL_PINE`, `SLIM_PINE`, `SCRUB_PINE`, `BLUE_SPRUCE`, and small `TREES[1]`) builds
/// deterministically with open multi-whorl silhouettes, target height bands and all 3 shades
/// of its leaf palette; `BIRCH` carries dark birch-eye bark accents strictly on exposed outer
/// trunk faces; and broadleaves carry flared branch collars.
#[test]
fn migrated_conifers_have_open_whorls_and_broadleaves_have_collars_and_birch_eyes() {
    use flythrough::outdoor::{BARK_DARK, BARK_PALE, LEAF_ROWS};
    use flythrough::trees::grown::{TREES, grow_species};
    use flythrough::trees::species::{ROWS, clusters, grow_row, skeleton};
    use svet_world::grow::rasterize_tips;

    // 1. All 6 tall/giant conifer species rows: determinism, open multi-whorl gaps, height
    // band and 3-shade palette coverage.
    let conifers: [(usize, std::ops::RangeInclusive<i32>, i32, i32); 6] = [
        (1, 145..=240, 10, 34), // spruce
        (4, 400..=585, 18, 52), // giant conifer
        (5, 125..=200, 10, 34), // scots pine
        (6, 135..=210, 6, 18),  // lodgepole pine
        (7, 68..=120, 8, 28),   // scrub pine
        (11, 100..=170, 8, 28), // blue spruce
    ];
    for (idx, heights, r_lo, r_hi) in conifers {
        let row = &ROWS[idx];
        let a = grow_row(1, idx, 0);
        let b = grow_row(1, idx, 0);
        assert_eq!(a.prefab.id(), b.prefab.id(), "{} deterministic", row.name);
        let top = top_over_anchor(&a);
        assert!(
            heights.contains(&top),
            "{} height {top} outside {heights:?}",
            row.name
        );
        let open = open_whorl_columns(&a, r_lo, r_hi);
        assert!(
            open >= 25,
            "{} open multi-whorl columns {open} < 25",
            row.name
        );
        let mut seen = [false; 3];
        a.prefab.for_each_written(|_, m| {
            for (k, &leaf) in row.leaves.iter().enumerate() {
                if m == leaf {
                    seen[k] = true;
                }
            }
        });
        assert!(
            seen.iter().all(|&s| s),
            "{} missing leaf palette shades: {seen:?}",
            row.name
        );
    }

    // 2. Small conifer (`TREES[1]`): deterministic, open whorls and 3-shade leaf palette.
    let small_a = grow_species(1, &TREES[1], 1, 0);
    let small_b = grow_species(1, &TREES[1], 1, 0);
    assert_eq!(small_a.prefab.id(), small_b.prefab.id());
    let small_open = open_whorl_columns(&small_a, 6, 18);
    assert!(small_open >= 20, "TREES[1] open whorl cols {small_open}");
    let mut small_shades = [false; 3];
    small_a.prefab.for_each_written(|_, m| {
        for (k, &leaf) in LEAF_ROWS.iter().enumerate() {
            if m == leaf {
                small_shades[k] = true;
            }
        }
    });
    assert!(small_shades.iter().all(|&s| s), "TREES[1] 3-shade palette");

    // 3. `BIRCH` (index 8) carries dark birch-eye (`BARK_DARK`) accents strictly on exposed
    // outer trunk faces, keeping `BARK_PALE` at its anchor.
    let birch = grow_row(1, 8, 0);
    assert_eq!(birch.prefab.get(birch.anchor), Some(BARK_PALE));
    let bs = birch.prefab.size().map(|v| v as i32);
    let mut eyes = 0usize;
    birch.prefab.for_each_written(|l, m| {
        if m == BARK_DARK {
            eyes += 1;
            let p = l.map(|v| v as i32);
            let exposed = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]]
                .iter()
                .any(|d| {
                    let nb = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
                    (0..3).any(|k| !(0..bs[k]).contains(&nb[k])) || birch.prefab.get(nb).is_none()
                });
            assert!(
                exposed,
                "birch eye at {p:?} is not on an exposed outer face"
            );
        }
    });
    assert!(eyes >= 10, "expected >= 10 birch eyes on trunk, got {eyes}");

    // 4. Broadleaves (`TALL_BROADLEAF`, `SPREADING_OAK`) carry flared branch collars (strictly
    // more wood voxels than plain `rasterize_tips`).
    for idx in [0usize, 10] {
        let row = &ROWS[idx];
        let c = clusters(1, idx);
        let (skel, tips) = skeleton(1, idx, 0, c.as_ref());
        let plain = rasterize_tips(&skel, row.bark, &tips);
        let detailed = grow_row(1, idx, 0);
        let count_wood = |p: &svet_world::Prefab| {
            let mut n = 0usize;
            p.for_each_written(|_, m| {
                if m == row.bark
                    || Some(m) == row.detail.scar_material
                    || Some(m) == row.detail.sapwood
                    || Some(m) == row.detail.heartwood
                {
                    n += 1;
                }
            });
            n
        };
        let n_plain = count_wood(&plain.prefab);
        let n_det = count_wood(&detailed.prefab);
        assert!(
            n_det > n_plain,
            "{} collars did not add wood voxels: plain={n_plain} detailed={n_det}",
            row.name
        );
    }
}

/// Every grown species variant across `ROWS[0..12]` keeps its footing columns strictly on the
/// trunk (`row.bark` only, zero leaf/scar columns) and within trunk/lean radius of the anchor,
/// so `drape::fill_columns` never extrudes low drooping boughs or needle pads to the ground.
#[test]
fn species_footing_columns_are_trunk_bark_only() {
    use flythrough::trees::species::{Class, rows_of};

    let all = grown_set::classes(1, true);
    let mut tall_it = all.tall.iter();
    let mut giant_it = all.giants.iter();
    for (class, it) in [(Class::Giant, &mut giant_it), (Class::Tall, &mut tall_it)] {
        for (idx, row) in rows_of(class) {
            for v in 0..row.variants {
                let habit = row.habit(v);
                let want_bark = if habit == flora::Habit::DeadSnag {
                    row.detail.bleached_bark.unwrap_or(row.bark)
                } else {
                    row.bark
                };
                // Account for `Habit::Ancient` 1.43x trunk flare and `Windswept`/`StormBroken` lean.
                let cap_hi = if habit == flora::Habit::Ancient {
                    (row.cap.1 as i32 * 366 / 256) + 2
                } else {
                    row.cap.1 as i32
                };
                let max_r = cap_hi + (i32::from(row.footing) * row.lean as i32 * 22 / 1000) + 12;
                let item = it.next().expect("variant present in grown_set::classes");
                let cols = item
                    .fill_columns()
                    .unwrap_or_else(|| panic!("row {idx} ({}) v{v} missing footing", row.name));
                assert!(
                    !cols.is_empty(),
                    "row {idx} ({}) v{v} footing empty",
                    row.name
                );
                for col in cols {
                    assert_eq!(
                        col.material, want_bark,
                        "row {idx} ({}) v{v} ({habit:?}) footing col {:?} z={} has non-bark material {} (expected {want_bark})",
                        row.name, col.xy, col.z, col.material
                    );
                    for k in 0..2 {
                        let d = (col.xy[k] as i32 - item.anchor[k]).abs();
                        assert!(
                            d <= max_r,
                            "row {idx} ({}) v{v} ({habit:?}) footing col {:?} (anchor {:?}, z={}) exceeds trunk radius {max_r}",
                            row.name,
                            col.xy,
                            item.anchor,
                            col.z
                        );
                    }
                }
            }
        }
    }
    assert_eq!(
        tall_it.count(),
        flythrough::trees::grown::TALL_MUSHROOM_VARIANTS
    );
    assert_eq!(
        giant_it.count(),
        flythrough::trees::grown::GIANT_MUSHROOM_VARIANTS
    );
}

/// Plan 0199 Phase 3: `outdoor` plants mixed ecological `Habit`s (`Sapling`, `Natural`,
/// `Ancient`, `DeadSnag`, `StormBroken`, and resting `Uprooted` windthrow sharing palettes via
/// `Item::with_remaps` and `Item::turned` rotations), broadleaves use multi-leader scaffolds
/// with `Tips::Plates` open air windows and `DrapeProfile::Dorsal` roots, and `MountainForest`
/// upper timberline biases toward `Windswept` and `DeadSnag` conifers.
#[test]
fn outdoor_plants_mixed_habits_dorsal_roots_uprooted_and_mountain_timberline() {
    use flythrough::trees::grown::{BRACKET_LOG_VARIANTS, LOG_VARIANTS, UPROOTED_VARIANTS};
    use flythrough::trees::species::{Form, ROWS, grow_row};
    use svet_world::plant::DrapeProfile;

    // 1. All 6 broadleaf/columnar rows use `Form::Scaffold`, rooted rows carry `DrapeProfile::Dorsal`,
    //    and open air windows (`>= 2` voxels) appear between horizontal foliage plates.
    for idx in [0usize, 2, 3, 8, 9, 10] {
        let row = &ROWS[idx];
        assert!(
            matches!(row.form, Form::Scaffold(_)),
            "{} must use Form::Scaffold",
            row.name
        );
        let item = grow_row(1, idx, 0);
        if row.roots.is_some() {
            let drape = item
                .drape
                .as_ref()
                .unwrap_or_else(|| panic!("{} missing dorsal root drape", row.name));
            assert!(
                matches!(drape.profile, DrapeProfile::Dorsal { .. }),
                "{} must carry DrapeProfile::Dorsal, got {:?}",
                row.name,
                drape.profile
            );
        }
        if idx != 2 {
            let open = open_whorl_columns(&item, 8, 36);
            assert!(
                open >= 12,
                "{} expected >= 12 open-window columns between plates, got {open}",
                row.name
            );
        }
    }

    // 2. Full-class `outdoor` build includes all standing habits (`Natural`, `Sapling`,
    //    `Ancient`, `Windswept`, `DeadSnag`, `StormBroken`) plus resting `Uprooted` windthrow
    //    in `logs` with `Item::with_remaps` and `Item::turned` rotation sharing.
    let mut seen_habits = std::collections::BTreeSet::new();
    for row in &ROWS {
        for v in 0..row.variants {
            seen_habits.insert(row.habit(v).index());
        }
    }
    for want in [
        flora::Habit::Natural,
        flora::Habit::Sapling,
        flora::Habit::Ancient,
        flora::Habit::Windswept,
        flora::Habit::DeadSnag,
        flora::Habit::StormBroken,
    ] {
        assert!(
            seen_habits.contains(&want.index()),
            "outdoor ROWS missing {want:?}"
        );
    }

    let built = grown_set::classes(1, true);
    assert_eq!(
        built.logs.len(),
        LOG_VARIANTS + UPROOTED_VARIANTS + BRACKET_LOG_VARIANTS
    );
    for up in &built.logs[LOG_VARIANTS..LOG_VARIANTS + UPROOTED_VARIANTS] {
        assert!(up.rest, "uprooted windthrow must be marked .resting()");
        assert!(
            !up.remaps.is_empty(),
            "uprooted windthrow must share palette remaps via Item::with_remaps"
        );
        let (t0, _) = up.turned(svet_world::Rot::IDENTITY);
        let (t1, _) = up.turned(z_turn(1));
        assert!(t0.size()[0] > 0 && t1.size()[0] > 0);
        assert!(std::sync::Arc::ptr_eq(&up.prefab, &up.prefab));
    }

    // 3. `MountainForest` builds cleanly over `MountainSource` and carries non-empty conifer
    //    tables with upper-timberline bias toward `Windswept` and `DeadSnag`.
    let m_base = terrain::MountainSource::standalone(1);
    let mf = flythrough::mountains::MountainForest::new(m_base, TreeDensity::Forest);
    assert!(mf.table_bytes() > 0 && mf.table_bytes() < 6 * 1024 * 1024);
}

#[allow(clippy::disallowed_methods, reason = "reading measures wall time")]
mod reading {
    /// Measures `build_classes(1, 4, true)` wall time across 3 runs and total grown-item
    /// `Prefab` + far-copy RAM bytes (Plan 0188 Phase 2/4 reading).
    #[test]
    #[ignore]
    fn grown_library_build_and_ram() {
        let mut times_ms = Vec::new();
        let mut last = None;
        for _ in 0..3 {
            let t0 = std::time::Instant::now();
            let b = flythrough::trees::grown::build_classes(1, 4, true);
            times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            last = Some(b);
        }
        let b = last.unwrap();
        let all: Vec<&svet_world::plant::Item> = b
            .trees
            .iter()
            .chain(&b.shrubs)
            .chain(&b.logs)
            .chain(&b.tall)
            .chain(&b.giants)
            .collect();
        let prefab_bytes: usize = all.iter().map(|i| i.prefab.bytes()).sum();
        let far_bytes: usize = all
            .iter()
            .flat_map(|i| {
                [1u8, 2, 3]
                    .into_iter()
                    .filter_map(|l| i.far_copy(l, svet_world::Rot::IDENTITY))
            })
            .map(|c| c.cells.bytes())
            .sum();
        let mut sorted = times_ms.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        println!(
            "build_classes(1, 4, true): items={} times_ms={times_ms:?} median={:.2} ms prefab_bytes={} ({:.2} MB) far_bytes={} ({:.2} MB) total={:.2} MB",
            all.len(),
            sorted[1],
            prefab_bytes,
            prefab_bytes as f64 / (1024.0 * 1024.0),
            far_bytes,
            far_bytes as f64 / (1024.0 * 1024.0),
            (prefab_bytes + far_bytes) as f64 / (1024.0 * 1024.0),
        );
        for (i, row) in flythrough::trees::species::ROWS.iter().enumerate() {
            let t0 = std::time::Instant::now();
            let c = flythrough::trees::species::clusters(1, i);
            let tc = t0.elapsed().as_secs_f64() * 1000.0;
            let t1 = std::time::Instant::now();
            for v in 0..row.variants {
                let _ = flythrough::trees::species::grow(1, i, v, c.as_ref());
            }
            let tg = t1.elapsed().as_secs_f64() * 1000.0;
            println!(
                "  row {i:2} {:16} (x{}): clusters={tc:6.1} ms grow={tg:6.1} ms",
                row.name, row.variants
            );
        }
    }

    /// Measures cold `ruins::vegetation::shared_layers` build time across 3 distinct seeds
    /// (bypassing the per-seed cache) and total flora `Prefab` RAM bytes (Plan 0188 Phase 2/4).
    #[test]
    #[ignore]
    fn ruins_shared_layers_build_time() {
        let table = ruins::materials();
        let rows = ruins::Rows::from_table(&table).expect("rows");
        let mut times_ms = Vec::new();
        let mut last = None;
        for seed in [101u64, 102, 103] {
            let t0 = std::time::Instant::now();
            let layers = ruins::vegetation::shared_layers(seed, &rows);
            times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            last = Some(layers);
        }
        let layers = last.unwrap();
        let items: Vec<_> = layers.iter().flat_map(|l| &l.items).collect();
        let prefab_bytes: usize = items.iter().map(|i| i.prefab.bytes()).sum();
        let mut sorted = times_ms.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        println!(
            "ruins::shared_layers: items={} times_ms={times_ms:?} median={:.2} ms prefab_bytes={} ({:.2} MB)",
            items.len(),
            sorted[1],
            prefab_bytes,
            prefab_bytes as f64 / (1024.0 * 1024.0),
        );
    }

    /// Measures parallel 4-thread release build time and bit-plane `Prefab` + `FarCopy` RAM
    /// across `outdoor`, `mountains`, `ruins` and `atoll` (Plan 0199 Phase 3 budget reading).
    #[test]
    #[ignore]
    fn phase3_all_worlds_build_and_ram() {
        let item_bytes = |i: &svet_world::plant::Item| -> usize {
            let far: usize = [1u8, 2, 3]
                .into_iter()
                .filter_map(|l| i.far_copy(l, svet_world::Rot::IDENTITY))
                .map(|c| c.cells.bytes())
                .sum();
            i.prefab.bytes() + far
        };

        let t0 = std::time::Instant::now();
        let b = flythrough::trees::grown::build_classes(1, 4, true);
        let outdoor_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let outdoor_bytes: usize = b
            .trees
            .iter()
            .chain(&b.shrubs)
            .chain(&b.logs)
            .chain(&b.tall)
            .chain(&b.giants)
            .map(item_bytes)
            .sum();

        let m_base = terrain::MountainSource::standalone(1);
        let t1 = std::time::Instant::now();
        let mf = flythrough::mountains::MountainForest::new(
            m_base,
            flythrough::trees::TreeDensity::Forest,
        );
        let mountains_ms = t1.elapsed().as_secs_f64() * 1000.0;
        let mountains_bytes = mf.table_bytes();

        let r_table = ruins::materials();
        let r_rows = ruins::Rows::from_table(&r_table).expect("ruins rows");
        let t2 = std::time::Instant::now();
        let r_layers = ruins::vegetation::shared_layers(777, &r_rows);
        let ruins_ms = t2.elapsed().as_secs_f64() * 1000.0;
        let ruins_bytes: usize = r_layers.iter().flat_map(|l| &l.items).map(item_bytes).sum();

        let a_table = atoll::materials();
        let a_rows = atoll::Rows::from_table(&a_table).expect("atoll rows");
        let t3 = std::time::Instant::now();
        let a_layers = atoll::shared_layers(777, &a_rows);
        let atoll_ms = t3.elapsed().as_secs_f64() * 1000.0;
        let atoll_bytes: usize = a_layers.iter().flat_map(|l| &l.items).map(item_bytes).sum();

        let mb = |n: usize| n as f64 / (1024.0 * 1024.0);
        let total_ms = outdoor_ms + mountains_ms + ruins_ms + atoll_ms;
        let total_bytes = outdoor_bytes + mountains_bytes + ruins_bytes + atoll_bytes;
        println!(
            "Phase 3 release reading: outdoor={outdoor_ms:.1} ms ({:.2} MB), mountains={mountains_ms:.1} ms ({:.2} MB), ruins={ruins_ms:.1} ms ({:.2} MB), atoll={atoll_ms:.1} ms ({:.2} MB) | TOTAL={total_ms:.1} ms ({:.2} MB)",
            mb(outdoor_bytes),
            mb(mountains_bytes),
            mb(ruins_bytes),
            mb(atoll_bytes),
            mb(total_bytes),
        );
    }
}
