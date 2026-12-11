//! The outdoor hills' planted content (ADR-0091): the classic trees placed by the scatter
//! through `svet_world::plant::PlantedSource` come out the same in any chunk order.

use std::collections::HashMap;

use flythrough::outdoor::{BARK, FOREST, LEAF, OutdoorSource};
use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity, Woods};
use svet_world::decorate::chunk_hash;
use svet_world::plant::Planting;
use svet_world::plant::z_turn;
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, ChunkExtent, MaterialId, VoxelCoord, WorldSource, layout::Chunk,
};

#[path = "support/fixtures.rs"]
mod fixtures;
#[path = "support/grown_set.rs"]
mod grown_set;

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
    let plant = plants
        .iter()
        .find(|p| p.item as usize == fi)
        .expect("a fir is planted");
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
    let mut checked = 0;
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

/// The chunk hashes of the 4 x 4 x 2 block over the forest spawn under the grown form's
/// first woods, pinned at the stack base (07ef8cba) and again for the caverns of Plan 0135
/// Phase 2's rock-band fix, which moved no voxel over any column's cave line: Plan 0116's
/// grown planting, re-pinned for the ground clump at roughness 0 (Plan 0115 Phase 4's pick),
/// which moves the 16 chunks that hold a clump.
const FIRST_WOODS: [([i32; 3], u64); 32] = [
    ([-2, 8, 8], 0x62d3_a66e_2727_9e25),
    ([-2, 8, 9], 0xa926_4e80_4367_1396),
    ([-2, 9, 8], 0xaaaa_208f_52db_b703),
    ([-2, 9, 9], 0x62d5_a3ab_dce9_48bf),
    ([-2, 10, 8], 0x331b_c81a_dd0a_82d1),
    ([-2, 10, 9], 0xa31e_8c8c_1cbc_f738),
    ([-2, 11, 8], 0xdc58_f86e_a18f_bd74),
    ([-2, 11, 9], 0xb1ab_e60c_fbbe_22ff),
    ([-1, 8, 8], 0xca79_ea2e_aa94_67fc),
    ([-1, 8, 9], 0x04ae_e790_f3a6_586b),
    ([-1, 9, 8], 0x2c07_c579_a079_bdd6),
    ([-1, 9, 9], 0x1714_f7ed_f732_8f46),
    ([-1, 10, 8], 0x2425_01f6_543c_b7ec),
    ([-1, 10, 9], 0x3437_b32e_af26_916d),
    ([-1, 11, 8], 0x78fb_5a7d_f187_6a67),
    ([-1, 11, 9], 0xbe8a_23c0_4dc5_d4e4),
    ([0, 8, 8], 0x7365_a441_4ff0_585d),
    ([0, 8, 9], 0xcd22_fdf8_0fd9_549a),
    ([0, 9, 8], 0x8d95_8e9c_2f93_fe22),
    ([0, 9, 9], 0x168d_7ce0_60b6_9279),
    ([0, 10, 8], 0xe610_ffb7_a084_ad0b),
    ([0, 10, 9], 0xae79_20ab_9f8c_a278),
    ([0, 11, 8], 0xe2b8_838c_6ce0_2b4c),
    ([0, 11, 9], 0xe861_b7cd_555d_2611),
    ([1, 8, 8], 0xf1ba_171d_79fd_5b8d),
    ([1, 8, 9], 0x7ead_35f0_812e_3cb6),
    ([1, 9, 8], 0x68d9_4ff9_5a51_621b),
    ([1, 9, 9], 0x10ed_8ae4_d3f2_74a5),
    ([1, 10, 8], 0xfb6b_7360_1cc7_30ba),
    ([1, 10, 9], 0xb2e4_92a7_430c_9769),
    ([1, 11, 8], 0x823d_91f9_86a5_9595),
    ([1, 11, 9], 0x6df3_3b66_0a67_1061),
];

/// `--woods first` is Plan 0116's grown planting byte for byte: every chunk of the block
/// over the forest spawn hashes to its value at the stack base.
#[test]
fn the_first_woods_are_plan_0116s() {
    let source = ForestSource::woods(
        OutdoorSource::new(1),
        TreeDensity::Forest,
        Woods::First,
        4,
        Vec::new(),
    );
    let ext = forest_block(&source);
    let got = generate(&source, &ext.coords());
    assert_eq!(got.len(), FIRST_WOODS.len());
    for (c, h) in FIRST_WOODS {
        assert_eq!(got[&ChunkCoord(c)], h, "chunk {c:?}");
    }
}

/// The grown items' skeletons, rasterised sparse and dense, give equal prefabs: Plan 0116's
/// 26 items at seed 1 (16 trees, 6 shrubs, 4 logs).
#[test]
fn sparse_rasterize_is_the_dense_one() {
    use flythrough::trees::grown::{LOG_VARIANTS, SHRUB, TREES, log_skeleton, species_skeleton};
    use svet_world::grow::{rasterize, rasterize_dense};
    let mut n = 0;
    let mut check = |skel: &svet_world::grow::Skeleton, tips| {
        let sparse = rasterize(skel, BARK, tips);
        let dense = rasterize_dense(skel, BARK, tips);
        assert_eq!(sparse.prefab.id(), dense.prefab.id());
        assert_eq!(sparse.root, dense.root);
        n += 1;
    };
    for (i, sp) in TREES.iter().enumerate() {
        for v in 0..sp.variants {
            let (s, t) = species_skeleton(1, sp, i, v);
            check(&s, t);
        }
    }
    for v in 0..SHRUB.variants {
        let (s, t) = species_skeleton(1, &SHRUB, 3, v);
        check(&s, t);
    }
    for v in 0..LOG_VARIANTS {
        check(&log_skeleton(1, v), None);
    }
    assert_eq!(n, 26);
}

/// The far copies of Plan 0116's 26 grown items at seed 1, tile by tile, equal the cube
/// build's at levels 1 to 3.
#[test]
fn tiled_far_copies_are_the_cube_ones() {
    use flythrough::trees::FAR_RULE;
    let (trees, shrubs, logs) = flythrough::trees::grown::build(1, 4);
    let items: Vec<_> = trees.iter().chain(&shrubs).chain(&logs).collect();
    assert_eq!(items.len(), 26);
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
        .with_far_copies([1u8, 2, 3].map(|l| {
            item.far_copy(l, Rot::IDENTITY)
                .map(|c| c.turned_copy(l, rot))
        }));
    if item.rest {
        copy = copy.resting();
    }
    if let Some(d) = item.footing {
        copy = copy.with_footing(d);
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
    use flythrough::outdoor::{GRASS, NEEDLES, SOIL};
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
    let terrain =
        |m: MaterialId| [GRASS, SOIL, flythrough::cave::ROCK].contains(&m) || m >= NEEDLES;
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

mod reading {
    //! Readings run by hand under the perf lock (Plan 0116's readings log):
    //! `cargo nextest run -p flythrough --test planted --run-ignored only -E 'test(=reading::<name>)' --no-capture`.

    /// Plan 0122 Phase 8a: the poses for the stills and for 8b at seed 1. Each kind's core
    /// column ([`core_column`] from the forest spawn) with its `--eye` 600 voxels over the
    /// ground, facing north pitched 45 degrees down; the `grove` and `edge` spawns' columns and
    /// their distances from the forest spawn; and the high pose: the point on a 256-voxel grid
    /// within 4 km of the forest spawn with the most kinds whose nearest core lies within 3000
    /// voxels (300 m), the nearest to the forest spawn on a tie, facing the mean of those cores.
    #[test]
    #[ignore = "reading"]
    fn the_poses() {
        use flythrough::outdoor::{FOREST, Spawn};
        use flythrough::trees::biomes::{KINDS, core_column, regions};
        let hills = OutdoorSource::new(1);
        let map = regions(1);
        let dist = |a: [i32; 2], b: [i32; 2]| {
            ((0..2)
                .map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2))
                .sum::<f64>())
            .sqrt()
        };
        for k in &KINDS {
            let c = core_column(&map, k.kind, FOREST).expect("a core");
            let z = hills.height(c[0], c[1]) + 600;
            println!(
                "core {}: {c:?}, {:.0} voxels from the forest spawn, --eye {},{},{z},90,-45",
                k.name,
                dist(c, FOREST),
                c[0],
                c[1]
            );
        }
        for s in [Spawn::Grove, Spawn::Edge] {
            let c = hills.region_spawn(s).expect("a spawn");
            println!(
                "spawn {}: {c:?}, {:.0} voxels from the forest spawn",
                s.name(),
                dist(c, FOREST)
            );
        }
        // The best point so far: its kinds in reach, its distance, the point and the cores.
        type Pose = (usize, f64, [i32; 2], Vec<[i32; 2]>);
        let mut best: Option<Pose> = None;
        for gy in -16..=16 {
            for gx in -16..=16 {
                let p = [FOREST[0] + 256 * gx, FOREST[1] + 256 * gy];
                let cores: Vec<[i32; 2]> = KINDS
                    .iter()
                    .filter_map(|k| core_column(&map, k.kind, p))
                    .filter(|&c| dist(c, p) <= 3000.0)
                    .collect();
                let d = dist(p, FOREST);
                let better = best
                    .as_ref()
                    .is_none_or(|b| cores.len() > b.0 || (cores.len() == b.0 && d < b.1));
                if better {
                    best = Some((cores.len(), d, p, cores));
                }
            }
        }
        let (n, d, p, cores) = best.expect("a pose");
        let m =
            [0, 1].map(|k| cores.iter().map(|c| f64::from(c[k])).sum::<f64>() / cores.len() as f64);
        let yaw = (m[1] - f64::from(p[1]))
            .atan2(m[0] - f64::from(p[0]))
            .to_degrees()
            .round();
        let z = hills.height(p[0], p[1]) + 600;
        println!(
            "high pose: {p:?}, {d:.0} voxels from the forest spawn, {n} kinds' cores within 3000: {cores:?}; --eye {},{},{z},{yaw},-45",
            p[0], p[1]
        );
    }

    use std::time::Instant;

    use flythrough::outdoor::OutdoorSource;
    use flythrough::outdoor::vines::vined;
    use flythrough::trees::{
        ForestSource, ForestSurface, LEAF_FILL, TREE_CELL_LOG2, TreeDensity, axis_excluded,
        tree_box,
    };
    use svet_world::hash::hash3;
    use svet_world::scatter::ScatterMemo;
    use svet_world::{
        ChunkCoord, WorldSource, layout::Chunk, scatter::Scatter, scatter::ScatterLayer,
    };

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
        let bytes =
            |v: &[svet_world::plant::Item]| v.iter().map(|i| i.prefab.bytes()).sum::<usize>();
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

    /// Plan 0122 Phase 4: the build of every variant under `--woods sizes` (every species with
    /// its clusters, Plan 0116's rows) on 1 and 4 threads (median of 3).
    #[test]
    #[ignore = "reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn sizes_load() {
        for threads in [4, 1] {
            let mut t: Vec<f64> = (0..3)
                .map(|_| {
                    let start = Instant::now();
                    let built = flythrough::trees::grown::build_classes(1, threads, true);
                    let ms = start.elapsed().as_secs_f64() * 1e3;
                    std::hint::black_box(built);
                    ms
                })
                .collect();
            t.sort_by(f64::total_cmp);
            println!(
                "sizes build on {threads} threads: median {:.1} ms (min {:.1}, max {:.1})",
                t[1], t[0], t[2]
            );
        }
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
                            .filter(|b| !matches!(b, svet_world::layout::Brick::Uniform(_)))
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
        use svet_world::{lod::ClipCoord, lod::MipRule};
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
                        if fill == svet_world::lod::ClipFill::Cells {
                            full += out
                                .bricks()
                                .iter()
                                .filter(|b| !matches!(b, svet_world::layout::Brick::Uniform(_)))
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
            let items = svet_world::plant::Planting::items(source.planted().planting());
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

    /// The process's peak resident set in KiB (`VmHWM`), reset to the current resident set
    /// first when `reset` (`/proc/self/clear_refs`, Linux).
    fn peak_kib(reset: bool) -> u64 {
        if reset {
            std::fs::write("/proc/self/clear_refs", "5").expect("reset the peak");
        }
        let status = std::fs::read_to_string("/proc/self/status").expect("proc status");
        status
            .lines()
            .find_map(|l| l.strip_prefix("VmHWM:"))
            .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
            .expect("VmHWM")
    }

    /// The stored bytes of `items`: the base prefabs, the other z turns' prefabs and the far
    /// copies (every level and turn), each stored prefab counted once (a turn read as a view
    /// of its base stores nothing).
    fn stored(items: &[svet_world::plant::Item]) -> [usize; 3] {
        use std::collections::HashSet;
        use svet_world::plant::z_turn;
        let mut out = [0usize; 3];
        let mut seen: HashSet<*const svet_world::Prefab> = HashSet::new();
        for item in items {
            seen.insert(std::sync::Arc::as_ptr(&item.prefab));
            out[0] += item.prefab.bytes();
            for k in 1..4u8 {
                let p = item.turned(z_turn(k)).0.prefab;
                if seen.insert(std::sync::Arc::as_ptr(&p)) {
                    out[1] += p.bytes();
                }
            }
            for level in 1..=3u8 {
                for k in 0..4u8 {
                    if let Some(c) = item.far_copy(level, z_turn(k))
                        && seen.insert(std::sync::Arc::as_ptr(&c.cells))
                    {
                        out[2] += c.cells.bytes();
                    }
                }
            }
        }
        out
    }

    /// Plan 0122 Phases 1 and 4: per row (the shrub, the small broadleaf and every species),
    /// the build time of one variant with its clusters (median of 4 seeds, one thread), the
    /// build's peak resident set over the start and its stored bytes; and the stored bytes of
    /// the `first` and `sizes` tables.
    #[test]
    #[ignore = "reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn class_builds() {
        use flythrough::trees::grown::{SHRUB, TREES, grow_species};
        use flythrough::trees::species::{ROWS, clusters, grow};
        type Build = Box<dyn Fn(u64) -> svet_world::plant::Item>;
        let mut classes: Vec<(String, Build)> = vec![
            ("shrub".into(), Box::new(|s| grow_species(s, &SHRUB, 3, 0))),
            (
                "small (broadleaf)".into(),
                Box::new(|s| grow_species(s, &TREES[0], 0, 0)),
            ),
        ];
        for (i, row) in ROWS.iter().enumerate() {
            classes.push((
                row.name.into(),
                Box::new(move |s| grow(s, i, 0, &clusters(s, i))),
            ));
        }
        for (name, build) in classes {
            let mut ms = Vec::new();
            let mut peak = Vec::new();
            let mut bytes = Vec::new();
            for seed in 1..5u64 {
                let base = peak_kib(true);
                let start = Instant::now();
                let item = build(seed);
                ms.push(start.elapsed().as_secs_f64() * 1e3);
                peak.push(peak_kib(false).saturating_sub(base));
                bytes.push(stored(std::slice::from_ref(&item)));
                std::hint::black_box(item);
            }
            ms.sort_by(f64::total_cmp);
            peak.sort_unstable();
            bytes.sort_unstable();
            println!(
                "{name}: build median {:.1} ms (min {:.1}, max {:.1}); peak RSS over the start median {} KiB (max {}); stored per variant (base, turns, far) median {:?}",
                (ms[1] + ms[2]) / 2.0,
                ms[0],
                ms[3],
                (peak[1] + peak[2]) / 2,
                peak[3],
                bytes[1],
            );
        }
        for (name, classes) in [("first", false), ("sizes", true)] {
            let b = flythrough::trees::grown::build_classes(1, 4, classes);
            let all: Vec<svet_world::plant::Item> = [b.trees, b.shrubs, b.logs, b.tall, b.giants]
                .into_iter()
                .flatten()
                .collect();
            let [base, turns, far] = stored(&all);
            println!(
                "{name}: {} items, stored base {base} B, turns {turns} B, far {far} B, total {} B",
                all.len(),
                base + turns + far
            );
        }
    }

    /// The giants under `--woods sizes` nearest the forest spawn: anchor, height and the
    /// distance, for the stills' and the window's poses (no timing).
    #[test]
    #[ignore = "reading"]
    fn giant_poses() {
        use flythrough::trees::Woods;
        use svet_world::plant::Planting;
        let source = ForestSource::woods(
            OutdoorSource::new(1),
            TreeDensity::Forest,
            Woods::Sizes,
            4,
            Vec::new(),
        );
        let items = source.planted().planting().items();
        let [fx, fy] = flythrough::outdoor::FOREST;
        let mut giants: Vec<_> = source
            .placements()
            .iter()
            .filter(|p| items[p.variant].prefab.size()[2] > 300)
            .map(|p| {
                let d2 = i64::from(p.axis[0] - fx).pow(2) + i64::from(p.axis[1] - fy).pow(2);
                (d2, p.axis, p.base, items[p.variant].prefab.size())
            })
            .collect();
        giants.sort_unstable();
        println!("{} giants in the forest box", giants.len());
        for (d2, axis, base, size) in giants.iter().take(6) {
            println!(
                "giant at {axis:?} base {base} box {size:?}, {} voxels from the forest spawn",
                (*d2 as f64).sqrt() as i64
            );
        }
    }

    /// Plan 0122 Phase 3: chunk generation over the 8 x 8 surface chunks about the giant
    /// nearest the forest spawn (median of 64, one thread), `sizes` against the bare hills and
    /// `first`; and coarse generation per clip chunk about it at levels 1 to 3 (16, 4 and 1
    /// clip chunks, median of 3 passes), the same three.
    #[test]
    #[ignore = "reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn giant_costs() {
        use flythrough::trees::{FAR_RULE, Woods};
        use svet_world::lod::ClipCoord;
        let hills = OutdoorSource::new(1);
        let first = ForestSource::woods(hills, TreeDensity::Forest, Woods::First, 4, Vec::new());
        let sizes = ForestSource::woods(hills, TreeDensity::Forest, Woods::Sizes, 4, Vec::new());
        let g = [-5i32, 1059, 562];
        let cz = (hills.height(g[0], g[1]) - 16).div_euclid(64);
        let near: Vec<ChunkCoord> = (-4..4)
            .flat_map(|y| (-4..4).map(move |x| (x, y)))
            .map(|(x, y)| ChunkCoord([g[0].div_euclid(64) + x, g[1].div_euclid(64) + y, cz]))
            .collect();
        let sources: [(&str, &dyn WorldSource); 3] =
            [("bare", &hills), ("first", &first), ("sizes", &sizes)];
        for (name, s) in sources {
            println!("near {name}: median {:.3} ms a chunk", median_ms(s, &near));
        }
        for (level, n) in [(1u8, 4i32), (2, 2), (3, 1)] {
            let span = 64 << level;
            let c = [
                g[0].div_euclid(span),
                g[1].div_euclid(span),
                hills.height(g[0], g[1]).div_euclid(span),
            ];
            let ats: Vec<ClipCoord> = (0..n)
                .flat_map(|y| (0..n).map(move |x| (x, y)))
                .map(|(x, y)| ClipCoord::new(level, [c[0] - n / 2 + x, c[1] - n / 2 + y, c[2]]))
                .collect();
            for (name, s) in sources {
                let mut t: Vec<f64> = (0..3)
                    .map(|_| {
                        let start = Instant::now();
                        for at in &ats {
                            let mut out = Chunk::default();
                            std::hint::black_box(s.coarse_chunk(*at, FAR_RULE, &mut out));
                        }
                        start.elapsed().as_secs_f64() * 1e3 / ats.len() as f64
                    })
                    .collect();
                t.sort_by(f64::total_cmp);
                println!(
                    "level {level} {name}: median {:.2} ms a clip chunk over {}",
                    t[1],
                    ats.len()
                );
            }
        }
    }
    /// A core column of the region kind `kind` nearest the forest spawn on seed 1's map: the
    /// first column on rings of 32 voxels about its nearest site whose sample is the site's
    /// and lies at least the band from its border.
    pub(crate) fn core_of(kind: flythrough::trees::biomes::Kind) -> [i32; 2] {
        use flythrough::trees::biomes::{BAND, nearest_site, regions};
        let map = regions(1);
        let site = nearest_site(&map, kind, flythrough::outdoor::FOREST).expect("a site");
        for r in 0..64i32 {
            for i in -r..=r {
                for p in [[i, -r], [i, r], [-r, i], [r, i]] {
                    let xy = [site.at[0] + 32 * p[0], site.at[1] + 32 * p[1]];
                    let s = map.sample(xy);
                    if s.site.cell == site.cell && s.edge >= BAND as i32 {
                        return xy;
                    }
                }
            }
        }
        panic!("no core column")
    }

    /// Plan 0122 Phase 6: under `--woods biomes` at seed 1, chunk generation (median of the 64
    /// surface chunks, 8 x 8, about each place, one thread) in a giant grove's core (the
    /// `grove` spawn), a conifer stand's core, a glade's core and across the grove-glade border
    /// (the `edge` spawn), against the bare hills there and the hills with the kinds' ground
    /// rows alone; and coarse generation per clip chunk at levels 1 to 3 (16, 4 and 1 clip
    /// chunks about each place, median of 3 passes).
    #[test]
    #[ignore = "reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn biome_costs() {
        use flythrough::outdoor::Spawn;
        use flythrough::trees::biomes::Kind;
        use flythrough::trees::{FAR_RULE, Woods};
        use svet_world::lod::ClipCoord;
        let hills = OutdoorSource::new(1);
        let start = Instant::now();
        let biomes = ForestSource::woods(hills, TreeDensity::Forest, Woods::Biomes, 4, Vec::new());
        println!(
            "biomes source built in {:.1} ms on 4 threads",
            start.elapsed().as_secs_f64() * 1e3
        );
        let places = [
            ("grove", hills.region_spawn(Spawn::Grove).expect("grove")),
            ("conifer stand", core_of(Kind::ConiferStand)),
            ("glade", core_of(Kind::Glade)),
            ("edge", hills.region_spawn(Spawn::Edge).expect("edge")),
        ];
        // The hills with the kinds' ground rows alone: what the per-column region read costs.
        let ground = hills.with_regions(flythrough::trees::biomes::regions(1));
        let sources: [(&str, &dyn WorldSource); 3] =
            [("bare", &hills), ("ground", &ground), ("biomes", &biomes)];
        for (place, g) in places {
            let z = hills.height(g[0], g[1]);
            let cz = (z - 16).div_euclid(64);
            let near: Vec<ChunkCoord> = (-4..4)
                .flat_map(|y| (-4..4).map(move |x| (x, y)))
                .map(|(x, y)| ChunkCoord([g[0].div_euclid(64) + x, g[1].div_euclid(64) + y, cz]))
                .collect();
            for (name, s) in sources {
                println!(
                    "{place} {g:?} near {name}: median {:.3} ms a chunk",
                    median_ms(s, &near)
                );
            }
            for (level, n) in [(1u8, 4i32), (2, 2), (3, 1)] {
                let span = 64 << level;
                let c = [
                    g[0].div_euclid(span),
                    g[1].div_euclid(span),
                    z.div_euclid(span),
                ];
                let ats: Vec<ClipCoord> = (0..n)
                    .flat_map(|y| (0..n).map(move |x| (x, y)))
                    .map(|(x, y)| ClipCoord::new(level, [c[0] - n / 2 + x, c[1] - n / 2 + y, c[2]]))
                    .collect();
                for (name, s) in sources {
                    let mut t: Vec<f64> = (0..3)
                        .map(|_| {
                            let start = Instant::now();
                            for at in &ats {
                                let mut out = Chunk::default();
                                std::hint::black_box(s.coarse_chunk(*at, FAR_RULE, &mut out));
                            }
                            start.elapsed().as_secs_f64() * 1e3 / ats.len() as f64
                        })
                        .collect();
                    t.sort_by(f64::total_cmp);
                    println!(
                        "{place} level {level} {name}: median {:.2} ms a clip chunk over {}",
                        t[1],
                        ats.len()
                    );
                }
            }
        }
    }
}

#[path = "planted/parts.rs"]
mod parts;

/// The material of world voxel `v` in `chunk` (which holds it).
fn at(chunk: &Chunk, v: [i32; 3]) -> MaterialId {
    let v = VoxelCoord(v);
    chunk.brick(v.brick_slot()).get(v.index_in_brick())
}
