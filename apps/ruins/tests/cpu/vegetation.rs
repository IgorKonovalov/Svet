//! The vegetation's bars: the vegetated canyon in any chunk order, every vine hung from a lip,
//! and no clump or flower patch floating.

use std::collections::HashMap;

use ruins::overgrowth::{Moss, Stain, VINE_MIN, vines};
use ruins::vegetation::{
    CLUMPS, FLOWERS, RIPARIAN, RIPARIAN_LAKE_REACH, RIPARIAN_MAX_Z, RIPARIAN_VARIANTS, RUIN_HALO,
    SCRUB, SCRUB_VARIANTS, SHORE_ROCKS, TREE_VARIANTS, TREES, shared_layers,
};
use ruins::{RuinsSource, Vegetated, vegetated};
use svet_world::decorate::{DecoratedSource, Decoration, Halo, Neighborhood, order_check};
use svet_world::hash::mix64;
use svet_world::plant::Planting;
use svet_world::{
    AIR, BRICK_EDGE, ChunkCoord, ChunkExtent, MaterialId, PrefabRegistry, VoxelCoord, WorldSource,
    layout::Chunk, layout::brick_slot, layout::index_in_brick,
};

/// Worker threads for the generation: a few, since the quick tier runs tests side by side.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().min(4))
}

/// `f` over `items` on [`threads`] threads, the results in `items`' order.
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = threads();
    let f = &f;
    let mut parts: Vec<Vec<(usize, R)>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..n)
            .map(|t| {
                s.spawn(move || {
                    items
                        .iter()
                        .enumerate()
                        .skip(t)
                        .step_by(n)
                        .map(|(i, x)| (i, f(x)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut all: Vec<(usize, R)> = parts.drain(..).flatten().collect();
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

fn generate(
    source: &(impl WorldSource + Sync),
    coords: &[ChunkCoord],
) -> HashMap<ChunkCoord, Chunk> {
    let chunks = par_map(coords, |&c| {
        let mut out = Chunk::default();
        source.chunk(c, &mut out);
        out
    });
    coords.iter().copied().zip(chunks).collect()
}

/// The voxel at `p` of the generated chunks.
fn voxel(chunks: &HashMap<ChunkCoord, Chunk>, p: [i32; 3]) -> MaterialId {
    let c = ChunkCoord(p.map(|v| v.div_euclid(64)));
    let l = p.map(|v| v.rem_euclid(64));
    chunks[&c]
        .brick(brick_slot(l.map(|v| v / BRICK_EDGE)))
        .get(index_in_brick(l.map(|v| v % BRICK_EDGE)))
}

/// The demo source of seed 1 on a test's basin, 256 cells (512 m) a side.
fn source() -> RuinsSource {
    let mut s = RuinsSource::standalone(1);
    s.canyon.cells = 256;
    s
}

/// The 4 x 4 x 2 chunks the bars run over, at seed 1: x `[1152, 1408)`, y `[832, 1088)`, z
/// `[-640, -512)`, beside the first lake on the basin's floor and lower cliff wall where
/// clumps, flower patches and vines all land.
const EXTENT: ([i32; 3], [i32; 3]) = ([18, 13, -10], [22, 17, -8]);

fn extent() -> ChunkExtent {
    ChunkExtent::new(EXTENT.0, EXTENT.1)
}

/// The extent's voxel box, inclusive.
fn voxel_box() -> ([i32; 3], [i32; 3]) {
    (EXTENT.0.map(|v| v * 64), EXTENT.1.map(|v| v * 64 - 1))
}

#[test]
fn the_vegetation_is_the_same_in_any_order() {
    let deco: Vegetated = vegetated(source());
    assert_eq!(order_check(extent(), &deco, 4), Ok(()));
}

/// Whether `l` is a lip toward `t` in `halo` (`Neighborhood::lip`'s rule, across any face of
/// `t` but its floor): `l` not air, `t` and the voxel under `t` air.
fn lip_toward(halo: &Halo, l: [i32; 3], t: [i32; 3]) -> bool {
    let get = |p: [i32; 3]| halo.get(VoxelCoord(p));
    get(l) != AIR && get(t) == AIR && get([t[0], t[1], t[2] - 1]) == AIR
}

#[test]
fn every_vine_hangs_from_a_lip() {
    // Pass 2 reads pass 1's output: the planted canyon under the moss alone, no table.
    let src = source();
    let (seed, rows) = (src.seed(), src.rows);
    let deco = vegetated(src);
    let pass1 = DecoratedSource::new(deco.stack().inner().clone(), Moss::new(seed, rows), seed);
    let stain = Stain::new(seed, rows);
    let mut table = PrefabRegistry::new();
    let strands = vines(seed, rows.foliage, &mut table);
    let length: HashMap<u64, u32> = strands
        .iter()
        .enumerate()
        .flat_map(|(i, s)| s.iter().map(move |(id, _)| (*id, VINE_MIN + i as u32)))
        .collect();
    let cells: HashMap<u64, &Vec<[i32; 3]>> = strands
        .iter()
        .flat_map(|s| s.iter().map(|(id, c)| (*id, c)))
        .collect();
    let (lo, hi) = voxel_box();
    let (rlo, rhi) = (
        Stain::READS.lo.map(i32::from),
        Stain::READS.hi.map(i32::from),
    );
    let min = VoxelCoord([0, 1, 2].map(|k| lo[k] + rlo[k]));
    let size = [0, 1, 2].map(|k| hi[k] + rhi[k] - min.0[k] + 1);
    let mut halo = Halo::with_box(min, size);
    pass1.halo(&mut halo);
    // Every anchor of the extent whose strand lies inside it, from pass 2's own rule.
    let seed2 = mix64(seed);
    let rows_z: Vec<i32> = (lo[2]..=hi[2]).collect();
    let found: Vec<Vec<([i32; 3], u64)>> = par_map(&rows_z, |&z| {
        let mut out = Vec::new();
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let v = VoxelCoord([x, y, z]);
                let n = Neighborhood::reading(&halo, Stain::READS, seed2, v);
                if let Some((id, _)) = stain.anchors(&n, v) {
                    out.push((v.0, id));
                }
            }
        }
        out
    });
    let chunks = generate(&deco, &extent().coords());
    let (mut vines_n, mut voxels, mut no_lip, mut unwritten) = (0, 0, 0, 0);
    for (v, id) in found.into_iter().flatten() {
        let top = Stain::vine_top(length[&id]);
        let m = top[0];
        let t = [0, 1, 2].map(|k| v[k] + top[k]);
        let inside = (0..3).all(|k| v[k] >= lo[k] && v[k] + 2 * m <= hi[k]) && t[2] < hi[2];
        if !inside {
            continue;
        }
        vines_n += 1;
        let faces = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1]];
        if !faces
            .iter()
            .any(|d| lip_toward(&halo, [0, 1, 2].map(|k| t[k] + d[k]), t))
        {
            no_lip += 1;
        }
        for c in cells[&id].iter() {
            voxels += 1;
            let p = [0, 1, 2].map(|k| v[k] + c[k]);
            if voxel(&chunks, p) != rows.foliage {
                unwritten += 1;
            }
        }
    }
    println!("vines {vines_n} ({voxels} voxels): no lip {no_lip}, unwritten {unwritten}");
    assert!(vines_n > 0, "the extent hangs vines");
    assert_eq!(no_lip, 0, "a vine's top beside no lip");
    assert_eq!(unwritten, 0, "a strand's voxel not foliage in the world");
}

#[test]
fn no_clump_or_patch_floats() {
    let src = source();
    let rows = src.rows;
    let layer_defs = shared_layers(src.seed(), &rows);
    let mut layer_of_item = Vec::new();
    for (li, l) in layer_defs.iter().enumerate() {
        layer_of_item.extend(std::iter::repeat_n(li, l.items.len()));
    }
    let deco = vegetated(src);
    let planted = deco.stack().inner();
    let items = planted.planting().items();
    // 8 x 8 x 5 chunks spanning the first lake's wet shore, low bank and canyon bench so all
    // five layers (`TREES`, `RIPARIAN`, `SCRUB`, `CLUMPS`, `FLOWERS`) have judged plants inside.
    let box_ext = ChunkExtent::new([17, 12, -11], [25, 20, -6]);
    let lo = box_ext.min.0.map(|v| v * 64);
    let hi = box_ext.max.0.map(|v| v * 64 - 1);
    let chunks = generate(&deco, &box_ext.coords());
    let ground = |m: MaterialId| rows.is_rock(m) || m == rows.sand || m == rows.moss;
    let mut per_layer = vec![0usize; layer_defs.len()];
    let mut listed = vec![0usize; layer_defs.len()];
    let (mut columns, mut floats) = (0, 0);
    for plant in planted.plants([lo[0], lo[1]], [hi[0] + 1, hi[1] + 1]) {
        let item = &items[plant.item as usize];
        let layer = layer_of_item[plant.item as usize];
        listed[layer] += 1;
        let (view, plo, phi) = planted.placed(&plant);
        // Only plants whose box and fill lie inside the extent are judged.
        let margin = ruins::vegetation::MAX_SEAT + 4;
        if (0..3).any(|k| plo[k] < lo[k] || phi[k] > hi[k]) || plo[2] - margin < lo[2] {
            continue;
        }
        per_layer[layer] += 1;
        let cols = item
            .fill_columns()
            .expect("every item rests or has a footing");
        for col in cols {
            columns += 1;
            let d = view.dest([col.xy[0], col.xy[1], col.z]).map(|v| v as i32);
            let p = [0, 1, 2].map(|k| plo[k] + d[k]);
            assert_eq!(voxel(&chunks, p), col.material, "the plant's lowest voxel");
            // Down through the fill to the first voxel that is not the plant's.
            let mut z = p[2] - 1;
            while z >= lo[2] && voxel(&chunks, [p[0], p[1], z]) == col.material {
                z -= 1;
            }
            if z < lo[2] || !ground(voxel(&chunks, [p[0], p[1], z])) {
                floats += 1;
            }
        }
    }
    println!(
        "meeting the extent's columns: {listed:?}; inside it, judged: {per_layer:?}: \
         {columns} footing columns, {floats} floating"
    );
    for (name, li) in [
        ("TREES", TREES),
        ("RIPARIAN", RIPARIAN),
        ("SCRUB", SCRUB),
        ("CLUMPS", CLUMPS),
        ("FLOWERS", FLOWERS),
    ] {
        assert!(
            per_layer[usize::from(li)] > 0,
            "{name} (layer {li}) must plant inside the judged box: {per_layer:?}"
        );
    }
    assert_eq!(floats, 0, "a footing column over no ground");
}

fn assert_pinyon_silhouette(
    idx: usize,
    item: &svet_world::plant::Item,
    rows: &ruins::Rows,
    h: i32,
) {
    let s = item.prefab.size();
    assert!(
        (43..=62).contains(&h),
        "pinyon {idx} written height {h} outside 43..=62"
    );
    // Verify leaning trunk (highest bark voxel shifts horizontally from anchor), open
    // scaffold silhouette (vertical air gaps >= 2 voxels) and compact 3D `PineTufts`
    // (median vertical `rows.pine` run <= 4 voxels) in outer crown columns.
    let mut top_bark = [item.anchor[0], item.anchor[1], 0];
    for z in 0..s[2] as i32 {
        for y in 0..s[1] as i32 {
            for x in 0..s[0] as i32 {
                if item.prefab.get([x, y, z]) == Some(rows.bark) && z >= top_bark[2] {
                    top_bark = [x, y, z];
                }
            }
        }
    }
    let lean2 = (top_bark[0] - item.anchor[0]).pow(2) + (top_bark[1] - item.anchor[1]).pow(2);
    assert!(
        lean2 >= 4,
        "pinyon {idx} trunk did not lean: anchor={:?} top_bark={top_bark:?}",
        item.anchor
    );
    let mut open_cols = 0usize;
    let mut pine_runs = Vec::new();
    for y in 0..s[1] as i32 {
        for x in 0..s[0] as i32 {
            let r2 = (x - item.anchor[0]).pow(2) + (y - item.anchor[1]).pow(2);
            if !(6 * 6..=18 * 18).contains(&r2) {
                continue;
            }
            let (mut in_solid, mut seen_solid, mut air_run, mut gaps) =
                (false, false, 0i32, 0usize);
            let mut pine_run = 0i32;
            for z in 0..s[2] as i32 {
                let m = item.prefab.get([x, y, z]);
                if m.is_some() {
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
                if m == Some(rows.pine) {
                    pine_run += 1;
                } else if pine_run > 0 {
                    pine_runs.push(pine_run);
                    pine_run = 0;
                }
            }
            if pine_run > 0 {
                pine_runs.push(pine_run);
            }
            if gaps >= 1 {
                open_cols += 1;
            }
        }
    }
    assert!(
        open_cols >= 15,
        "pinyon {idx} expected open multi-whorl silhouette, got {open_cols} gapped cols"
    );
    assert!(
        !pine_runs.is_empty(),
        "pinyon {idx} had no outer-crown pine runs"
    );
    pine_runs.sort_unstable();
    let median_run = pine_runs[pine_runs.len() / 2];
    assert!(
        median_run <= 4,
        "pinyon {idx} outer-crown median vertical pine run {median_run} > 4"
    );
}

#[test]
fn tree_variants_fit_heights_bark_footing_far_mips_and_cache() {
    let table = ruins::materials();
    assert_eq!(ruins::ROW_NAMES.len(), 19);
    let rows = ruins::Rows::from_table(&table).expect("all 19 ruins rows resolve");
    assert_eq!(rows.stone, 1);
    assert_eq!(rows.flower, 13);
    assert_eq!(rows.bark, 14);
    assert_eq!(rows.pine, 15);
    assert_eq!(rows.reed, 16);

    let a = shared_layers(1, &rows);
    let b = shared_layers(1, &rows);
    assert!(
        std::sync::Arc::ptr_eq(&a, &b),
        "shared_layers caches Arc<[Layer]> per (seed, rows)"
    );

    let trees = &a[usize::from(TREES)].items;
    assert_eq!(trees.len(), TREE_VARIANTS);
    let mut level3_pines = 0usize;
    for (idx, item) in trees.iter().enumerate() {
        let s = item.prefab.size();
        assert!(s[2] <= 70, "tree {idx} box height {} > 70", s[2]);
        let (mut z_lo, mut z_hi) = (i32::MAX, i32::MIN);
        let (mut has_bark, mut has_leaf, mut has_wood_core) = (false, false, false);
        let want_leaf = if idx < 4 { rows.pine } else { rows.foliage };
        let is_snag = idx == 3;
        for z in 0..s[2] as i32 {
            for y in 0..s[1] as i32 {
                for x in 0..s[0] as i32 {
                    if let Some(m) = item.prefab.get([x, y, z]) {
                        z_lo = z_lo.min(z);
                        z_hi = z_hi.max(z);
                        if m == rows.bark {
                            has_bark = true;
                        }
                        if m == want_leaf {
                            has_leaf = true;
                        }
                        if m == rows.sapwood || m == rows.heartwood {
                            has_wood_core = true;
                        }
                    }
                }
            }
        }
        let h = z_hi - z_lo + 1;
        println!(
            "tree {idx}: size={s:?} written_h={h} anchor={:?} fill_cols={} l1={} l2={} l3={}",
            item.anchor,
            item.fill_columns().map_or(0, |c| c.len()),
            item.far_copy(1, svet_world::Rot::IDENTITY).is_some(),
            item.far_copy(2, svet_world::Rot::IDENTITY).is_some(),
            item.far_copy(3, svet_world::Rot::IDENTITY).is_some(),
        );
        assert!(
            (30..=65).contains(&h),
            "tree {idx} written height {h} outside 30..=65"
        );
        if is_snag {
            assert!(
                has_bark && !has_leaf && has_wood_core,
                "pinyon snag {idx} must carry bark + exposed heartwood/sapwood with 0 needles"
            );
        } else {
            if idx < 4 {
                assert_pinyon_silhouette(idx, item, &rows, h);
            }
            assert!(has_bark && has_leaf, "tree {idx} missing bark or foliage");
        }
        let fill = item.fill_columns().expect("tree has footing");
        assert!(!fill.is_empty(), "tree {idx} footing empty");
        assert!(
            fill.iter().all(|c| c.material == rows.bark),
            "tree {idx} footing contains non-bark voxel (crown too low)"
        );
        assert!(
            item.far_copy(1, svet_world::Rot::IDENTITY).is_some(),
            "tree {idx} missing level-1 far copy"
        );
        assert!(
            item.far_copy(2, svet_world::Rot::IDENTITY).is_some(),
            "tree {idx} missing level-2 far copy"
        );
        if idx < 4 && item.far_copy(3, svet_world::Rot::IDENTITY).is_some() {
            level3_pines += 1;
        }
    }
    assert!(
        level3_pines > 0,
        "taller pinyon pines keep level-3 far copies"
    );
}

fn span_and_mats(item: &svet_world::plant::Item) -> (i32, std::collections::BTreeSet<MaterialId>) {
    let s = item.prefab.size();
    let (mut z_lo, mut z_hi) = (i32::MAX, i32::MIN);
    let mut mats = std::collections::BTreeSet::new();
    for z in 0..s[2] as i32 {
        for y in 0..s[1] as i32 {
            for x in 0..s[0] as i32 {
                if let Some(m) = item.prefab.get([x, y, z]) {
                    z_lo = z_lo.min(z);
                    z_hi = z_hi.max(z);
                    mats.insert(m);
                }
            }
        }
    }
    (z_hi - z_lo + 1, mats)
}

#[test]
fn riparian_and_scrub_variants_fit_heights_and_footing() {
    let table = ruins::materials();
    let rows = ruins::Rows::from_table(&table).expect("all 16 ruins rows resolve");
    let a = shared_layers(1, &rows);

    let riparian = &a[usize::from(RIPARIAN)].items;
    assert_eq!(riparian.len(), RIPARIAN_VARIANTS);
    for (idx, item) in riparian.iter().enumerate() {
        let (h, mats) = span_and_mats(item);
        let fill = item.fill_columns().expect("riparian item has footing");
        assert!(!fill.is_empty(), "riparian {idx} footing empty");
        println!(
            "riparian {idx}: h={h} fill_cols={} l1={} mats={mats:?}",
            fill.len(),
            item.far_copy(1, svet_world::Rot::IDENTITY).is_some()
        );
        if idx < 4 {
            assert!(
                (12..=22).contains(&h),
                "reed {idx} height {h} outside 12..=22"
            );
            assert!(mats.contains(&rows.reed), "reed {idx} missing reed voxels");
            assert!(
                mats.contains(&rows.foliage),
                "reed {idx} missing foliage blades"
            );
        } else {
            assert!(
                (16..=28).contains(&h),
                "willow shrub {idx} height {h} outside 16..=28"
            );
            assert!(
                mats.contains(&rows.bark) && mats.contains(&rows.foliage),
                "willow shrub {idx} missing bark or foliage"
            );
            assert!(
                fill.iter().all(|c| c.material == rows.bark),
                "willow shrub {idx} footing holds non-bark voxel"
            );
            assert!(
                item.far_copy(1, svet_world::Rot::IDENTITY).is_some(),
                "willow shrub {idx} missing level-1 far copy"
            );
        }
    }

    let scrub = &a[usize::from(SCRUB)].items;
    assert_eq!(scrub.len(), SCRUB_VARIANTS);
    for (idx, item) in scrub.iter().enumerate() {
        let (h, mats) = span_and_mats(item);
        let fill = item.fill_columns().expect("scrub item has footing");
        assert!(!fill.is_empty(), "scrub {idx} footing empty");
        println!("scrub {idx}: h={h} fill_cols={} mats={mats:?}", fill.len());
        if idx < 3 {
            assert!(
                (7..=16).contains(&h),
                "agave {idx} height {h} outside 7..=16"
            );
            assert!(
                mats.contains(&rows.reed) || mats.contains(&rows.foliage),
                "agave {idx} missing blade voxels"
            );
        } else {
            assert!(
                (7..=12).contains(&h),
                "sage {idx} height {h} outside 7..=12"
            );
            assert!(
                mats.contains(&rows.bark)
                    && (mats.contains(&rows.moss) || mats.contains(&rows.pine)),
                "sage {idx} missing bark or sage leaf"
            );
        }
    }
}

/// Counts `(bark, pine, reed)` voxels in the lake-ring chunks around `lake`.
fn lake_ring_flora_voxels(
    world: &Vegetated,
    lake: ruins::Lake,
    rows: ruins::Rows,
) -> (usize, usize, usize) {
    let lc = [
        lake.center[0].div_euclid(64),
        lake.center[1].div_euclid(64),
        lake.level.div_euclid(64),
    ];
    let mut coords = Vec::new();
    for dz in 0..=1i32 {
        for dy in -5..=5i32 {
            for dx in -5..=5i32 {
                if dx.abs() <= 2 && dy.abs() <= 2 {
                    continue;
                }
                coords.push(ChunkCoord([lc[0] + dx, lc[1] + dy, lc[2] + dz]));
            }
        }
    }
    let sampled: Vec<ChunkCoord> = coords.into_iter().step_by(2).collect();
    let chunks = generate(world, &sampled);
    let (mut bark_n, mut pine_n, mut reed_n) = (0usize, 0usize, 0usize);
    for c in chunks.values() {
        for b in c.bricks() {
            for i in 0..svet_world::layout::BRICK_VOXELS {
                let m = b.get(i);
                if m == rows.bark {
                    bark_n += 1;
                } else if m == rows.pine {
                    pine_n += 1;
                } else if m == rows.reed {
                    reed_n += 1;
                }
            }
        }
    }
    (bark_n, pine_n, reed_n)
}

/// Checks planting sparsity and preserved bare rock/sand tops across the wider basin around `lake`.
fn assert_canyon_open_top_sparsity(
    src: &RuinsSource,
    planted: &ruins::vegetation::Planted,
    lake: ruins::Lake,
    flora: (usize, usize, usize),
) {
    let mut sites = src.sites();
    let moss = Moss::new(src.seed(), src.rows);
    let planted_xy: Vec<[i32; 2]> = planted
        .plants(
            [lake.center[0] - 1200, lake.center[1] - 1200],
            [lake.center[0] + 1200, lake.center[1] + 1200],
        )
        .into_iter()
        .map(|p| [p.at.0[0], p.at.0[1]])
        .collect();
    let (mut dry_tops, mut unplanted_tops) = (0usize, 0usize);
    let (mut bare_before, mut bare_after) = (0usize, 0usize);
    for y in (lake.center[1] - 1200..=lake.center[1] + 1200).step_by(29) {
        for x in (lake.center[0] - 1200..=lake.center[0] + 1200).step_by(29) {
            let site = sites.site(x, y);
            if site.ruin_top(x, y).is_some() {
                continue;
            }
            let col = site.column(&src.canyon, x, y);
            if col.water > col.ground {
                continue;
            }
            dry_tops += 1;
            let near_plant = planted_xy
                .iter()
                .any(|&[px, py]| (px - x).abs() <= 4 && (py - y).abs() <= 4);
            if !near_plant {
                unplanted_tops += 1;
            }
            if !moss.grows([x, y, col.ground]) {
                bare_before += 1;
                if !near_plant {
                    bare_after += 1;
                }
            }
        }
    }
    let unplanted_pct = 100.0 * unplanted_tops as f64 / dry_tops.max(1) as f64;
    let bare_kept_pct = 100.0 * bare_after as f64 / bare_before.max(1) as f64;
    let (bark_n, pine_n, reed_n) = flora;
    println!(
        "lake-ring voxel counts: bark={bark_n} pine={pine_n} reed={reed_n}; \
         unplanted dry tops: {unplanted_tops}/{dry_tops} ({unplanted_pct:.1}%); \
         bare rock/sand preserved: {bare_after}/{bare_before} ({bare_kept_pct:.1}%)"
    );
    assert!(
        bark_n > 0 && pine_n > 0 && reed_n > 0,
        "expected bark, pine and reed voxels around the first lake: ({bark_n}, {pine_n}, {reed_n})"
    );
    assert!(
        unplanted_tops * 100 >= dry_tops * 95,
        "unplanted dry canyon tops fell below 95%: {unplanted_pct:.1}%"
    );
    assert!(
        bare_after * 100 >= bare_before * 95,
        "bare rock/sand canyon tops preserved fell below 95%: {bare_kept_pct:.1}%"
    );
}

/// Ecological census around seed 1's first lake: confirms `bark`, `pine` and `reed` voxels
/// land around the lake, zero `TREES`/`RIPARIAN`/`SCRUB` on ruin roofs or underwater,
/// `>= 35%` of the sandy shoreline stays open turquoise beach, and open canyon tops stay bare.
#[test]
fn ecological_census_around_first_lake() {
    let src = RuinsSource::standalone(1);
    let rows = src.rows;
    let world = vegetated(src);
    let planted = world.stack().inner();
    let lake = src.canyon.first_lake().expect("seed 1 has a lake");

    let layer_defs = shared_layers(src.seed(), &rows);
    let mut layer_of_item = Vec::new();
    for (li, l) in layer_defs.iter().enumerate() {
        layer_of_item.extend(std::iter::repeat_n(li as u8, l.items.len()));
    }

    let lo = [lake.center[0] - 800, lake.center[1] - 800];
    let hi = [lake.center[0] + 800, lake.center[1] + 800];
    let mut sites = src.sites();
    let mut layer_counts = [0usize; 6];
    let mut riparian_xy = Vec::new();
    let mut shore_drift_or_rock = 0usize;
    let mut fern_or_moss_rock = 0usize;
    let shore_item_base: u32 = layer_defs[..usize::from(SHORE_ROCKS)]
        .iter()
        .map(|l| l.items.len() as u32)
        .sum();
    for plant in planted.plants(lo, hi) {
        let li = layer_of_item[plant.item as usize];
        layer_counts[usize::from(li)] += 1;
        let [x, y, z] = plant.at.0;
        if li == TREES || li == RIPARIAN || li == SCRUB || li == SHORE_ROCKS {
            let site = sites.site(x, y);
            let on_ruin = site
                .ruin_top(x, y)
                .is_some_and(|t| z > site.column(&src.canyon, x, y).surface() && t >= z);
            assert!(
                !on_ruin,
                "layer {li} planted on ruin roof at {:?}",
                [x, y, z]
            );
        }
        if li == SHORE_ROCKS {
            let slot = plant.item - shore_item_base;
            let col = sites.column(x, y);
            assert!(
                col.water <= col.ground,
                "canyon shore rock/driftwood/fern submerged at {:?}",
                [x, y, z]
            );
            if slot < 4 {
                shore_drift_or_rock += 1;
                assert!(
                    (1..=RIPARIAN_MAX_Z).contains(&(z - lake.level)),
                    "ruins lake shore boulder/driftwood z={z} outside bank band above {}",
                    lake.level
                );
            } else {
                fern_or_moss_rock += 1;
            }
        }
        if li == RIPARIAN {
            let col = sites.column(x, y);
            assert!(
                col.water <= col.ground && z >= lake.level,
                "riparian plant submerged at {:?} (ground={}, water={}, lake={})",
                [x, y, z],
                col.ground,
                col.water,
                lake.level
            );
            riparian_xy.push([x, y]);
        }
    }
    println!(
        "lake-box plant counts [TREES, RIPARIAN, SCRUB, CLUMPS, FLOWERS, SHORE_ROCKS] = {layer_counts:?} (shore={shore_drift_or_rock}, pocket={fern_or_moss_rock})"
    );
    for (name, c) in [
        ("TREES", layer_counts[0]),
        ("RIPARIAN", layer_counts[1]),
        ("SCRUB", layer_counts[2]),
        ("SHORE_ROCKS", layer_counts[5]),
    ] {
        assert!(c > 0, "expected {name} plants around first lake");
    }
    assert!(
        shore_drift_or_rock > 0 && fern_or_moss_rock > 0,
        "expected both shoreline boulders/driftwood ({shore_drift_or_rock}) and fern/moss pockets ({fern_or_moss_rock})"
    );

    let reach = lake.radius + RIPARIAN_LAKE_REACH;
    let (mut shore_cols, mut open_shore_cols) = (0usize, 0usize);
    for y in (lake.center[1] - reach..=lake.center[1] + reach).step_by(8) {
        for x in (lake.center[0] - reach..=lake.center[0] + reach).step_by(8) {
            let d2 = i64::from(x - lake.center[0]).pow(2) + i64::from(y - lake.center[1]).pow(2);
            if d2 > i64::from(reach).pow(2) {
                continue;
            }
            let col = sites.column(x, y);
            if col.water > col.ground || !(0..=RIPARIAN_MAX_Z).contains(&(col.ground - lake.level))
            {
                continue;
            }
            shore_cols += 1;
            let covered = riparian_xy
                .iter()
                .any(|&[px, py]| (px - x).abs() <= 10 && (py - y).abs() <= 10);
            if !covered {
                open_shore_cols += 1;
            }
        }
    }
    let open_pct = 100.0 * open_shore_cols as f64 / shore_cols.max(1) as f64;
    println!(
        "shoreline census: {open_shore_cols}/{shore_cols} open ({open_pct:.1}% open sandy beach)"
    );
    assert!(shore_cols > 50, "expected lakeside shore band columns");
    assert!(
        open_shore_cols * 100 >= shore_cols * 35,
        "less than 35% of sandy shoreline stayed open: {open_pct:.1}%"
    );

    let flora = lake_ring_flora_voxels(&world, lake, rows);
    assert_canyon_open_top_sparsity(&src, planted, lake, flora);
}

#[test]
fn trees_respect_ruin_halo_and_never_sit_on_ruin_roofs() {
    let src = RuinsSource::standalone(1);
    let world = vegetated(src);
    let planted = world.stack().inner();
    let lake = src.canyon.first_lake().expect("seed 1 has a lake");
    let tree_items = &shared_layers(src.seed(), &src.rows)[usize::from(TREES)].items;
    let tree_reach = tree_items
        .iter()
        .map(svet_world::plant::Item::reach)
        .max()
        .unwrap_or(0);
    let halo = RUIN_HALO + tree_reach;

    let lo = [lake.center[0] - 1200, lake.center[1] - 1200];
    let hi = [lake.center[0] + 1200, lake.center[1] + 1200];
    let mut tree_count = 0usize;
    for plant in planted.plants(lo, hi) {
        if (plant.item as usize) >= TREE_VARIANTS {
            continue;
        }
        tree_count += 1;
        let xy = [plant.at.0[0], plant.at.0[1]];
        let r0 = ruins::canyon::region_of(xy[0] - halo, xy[1] - halo);
        let r1 = ruins::canyon::region_of(xy[0] + halo, xy[1] + halo);
        for ry in r0[1]..=r1[1] {
            for rx in r0[0]..=r1[0] {
                let site = src.canyon.site([rx, ry]);
                for s in &site.structures {
                    let (slo, shi) = s.flat_rect();
                    let inside = xy[0] >= slo[0] - halo
                        && xy[0] < shi[0] + halo
                        && xy[1] >= slo[1] - halo
                        && xy[1] < shi[1] + halo;
                    assert!(
                        !inside,
                        "tree at {xy:?} violates ruin halo {halo} around {:?}",
                        (slo, shi)
                    );
                }
            }
        }
    }
    println!("checked {tree_count} trees around first lake against ruin halo {halo}");
    assert!(tree_count >= 10, "expected sparse canyon trees around lake");
}

/// Verifies that the three ruins showcase flight corridors (`ruins-canyon`, `ruins-overlook`,
/// `ruins-night`, Plan 0146) stay at least 1 m clear in `AIR` along every sampled chord.
#[test]
fn showcase_ruins_corridors_stay_in_air() {
    let corridors: &[(&str, &[[i32; 3]])] = &[
        (
            "ruins-canyon",
            &[
                [2135, 1136, -500],
                [2010, 1270, -516],
                [1885, 1406, -531],
                [1700, 1300, -499],
            ],
        ),
        (
            "ruins-overlook",
            &[
                [1700, 1150, -559],
                [1525, 1075, -444],
                [1350, 1000, -329],
                [1200, 800, -279],
            ],
        ),
        (
            "ruins-night",
            &[
                [1885, 1406, -531],
                [1810, 1365, -520],
                [1745, 1330, -508],
                [1700, 1300, -499],
            ],
        ),
    ];
    let world = vegetated(RuinsSource::standalone(1));
    let mut chunks: HashMap<ChunkCoord, Chunk> = HashMap::new();
    let mut at = |p: [i32; 3]| {
        let v = VoxelCoord(p);
        let c = chunks.entry(v.chunk()).or_insert_with(|| {
            let mut c = Chunk::default();
            world.chunk(v.chunk(), &mut c);
            c
        });
        c.brick(v.brick_slot()).get(v.index_in_brick())
    };
    for &(name, pts) in corridors {
        for seg in pts.windows(2) {
            let [a, b] = [seg[0], seg[1]];
            for s in 0..=20 {
                let eye = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * s / 20);
                for k in 0..3 {
                    for d in [-10, 0, 10] {
                        let mut p = eye;
                        p[k] += d;
                        assert_eq!(at(p), AIR, "{name} seg {a:?}->{b:?} step {s}: {p:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_direct_column_is_the_chunk() {
    // The source's direct `column` (the fill under a plant reads it) equals its chunks.
    let src = source();
    let coords = extent().coords();
    let chunks = generate(&src, &coords);
    let (lo, hi) = voxel_box();
    let mut col = vec![AIR; (hi[2] - lo[2] + 1) as usize];
    let mut differ = 0;
    for y in (lo[1]..=hi[1]).step_by(7) {
        for x in (lo[0]..=hi[0]).step_by(7) {
            src.column([x, y], lo[2]..hi[2] + 1, &mut col);
            differ += (lo[2]..=hi[2])
                .zip(&col)
                .filter(|&(z, &m)| voxel(&chunks, [x, y, z]) != m)
                .count();
        }
    }
    assert!(src.direct_column());
    assert_eq!(differ, 0);
}

/// Every shot of seed 1 is placed, and its eye stands in air 1 m clear along the axes in the
/// world the fly-through streams (`vegetated`), its target off the eye.
#[test]
fn every_shot_stands_in_air() {
    let src = RuinsSource::standalone(1);
    let world = vegetated(src);
    let mut chunks: HashMap<ChunkCoord, Chunk> = HashMap::new();
    let mut at = |p: [i32; 3]| {
        let v = VoxelCoord(p);
        let c = chunks.entry(v.chunk()).or_insert_with(|| {
            let mut c = Chunk::default();
            world.chunk(v.chunk(), &mut c);
            c
        });
        c.brick(v.brick_slot()).get(v.index_in_brick())
    };
    for name in ruins::SHOT_NAMES {
        let shot = src
            .shot(name)
            .unwrap_or_else(|| panic!("no {name} shot at seed 1"));
        assert_ne!(shot.eye, shot.target, "{name}");
        for k in 0..3 {
            for d in [-10, 0, 10] {
                let mut p = shot.eye;
                p[k] += d;
                assert_eq!(at(p), AIR, "{name}'s eye {:?}: {p:?}", shot.eye);
            }
        }
    }
}

/// The demo world the fly-through streams at the picks (`vegetated` over
/// `RuinsSource::standalone(1)`, the demo's own basin), around the `facade` shot's target:
/// the first 8 chunks of the 4 x 4 x 2 window there (ascending, x fastest) that hold moss and
/// a plant (foliage or flower), each with the FNV-1a hash of its voxels.
const DEMO_VECTOR: [([i32; 3], u64); 8] = [
    ([18, 15, -10], 0x918d12902b6827b0),
    ([19, 15, -10], 0x7c4b6fed1cd41004),
    ([21, 15, -10], 0x1eccec44c10be192),
    ([18, 16, -10], 0x89e1a01de2628905),
    ([19, 16, -10], 0x896f532fb479facd),
    ([20, 16, -10], 0xf61180fc03f3a6f0),
    ([18, 17, -10], 0x0c2f2aaa97b57162),
    ([19, 17, -10], 0x585be6507fc757dd),
];

/// The picks' world is pinned: [`DEMO_VECTOR`]'s chunks hash as written, and together they
/// hold the stone, the moss, the stain, the foliage and the flowers.
#[test]
fn the_demo_vector_holds() {
    let src = RuinsSource::standalone(1);
    let rows = src.rows;
    let world = vegetated(src);
    let t = src.shot("facade").expect("seed 1 has a facade shot").target;
    let c = t.map(|v| v.div_euclid(64));
    let coords: Vec<ChunkCoord> = (-1..1)
        .flat_map(|z| {
            (-2..2)
                .flat_map(move |y| (-2..2).map(move |x| ChunkCoord([c[0] + x, c[1] + y, c[2] + z])))
        })
        .collect();
    let chunks = generate(&world, &coords);
    let mut held = std::collections::BTreeSet::new();
    let vector: Vec<([i32; 3], u64)> = coords
        .iter()
        .filter_map(|cc| {
            let chunk = &chunks[cc];
            let mut has = std::collections::BTreeSet::new();
            let mut h = svet_world::hash::Fnv1a::default();
            for b in chunk.bricks() {
                for i in 0..svet_world::layout::BRICK_VOXELS {
                    let m = b.get(i);
                    has.insert(m);
                    h.write(&m.to_le_bytes());
                }
            }
            (has.contains(&rows.moss)
                && (has.contains(&rows.foliage) || has.contains(&rows.flower)))
            .then(|| {
                held.extend(has);
                (cc.0, h.finish())
            })
        })
        .take(8)
        .collect();
    for (c, h) in &vector {
        println!("    ({c:?}, 0x{h:016x}),");
    }
    for (name, m) in [
        ("stone", rows.stone),
        ("moss", rows.moss),
        ("stain", rows.stain),
        ("foliage", rows.foliage),
        ("flower", rows.flower),
    ] {
        assert!(held.contains(&m), "no {name} in the vector's chunks");
    }
    assert_eq!(vector, DEMO_VECTOR);
}

fn hash_halo(h: &Halo) -> u64 {
    let mut fnv = svet_world::hash::Fnv1a::default();
    let min = h.min().0;
    let size = h.size();
    for z in 0..size[2] {
        for y in 0..size[1] {
            for x in 0..size[0] {
                let m = h.get(VoxelCoord([min[0] + x, min[1] + y, min[2] + z]));
                fnv.write(&m.to_le_bytes());
            }
        }
    }
    fnv.finish()
}

/// Deterministic FNV-1a hashes of `RuinsSource` and `Vegetated` over a full 3D chunk box
/// covering deep-stone, rock-skin, surface/ruin, and sky strata (`chunk`, `halo`, `column`,
/// `coarse_chunk`), pinned from commit `0a023854` (Plan 0150 Phase 1).
#[test]
fn ruins_3d_box_hashes_match_baseline() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use svet_world::lod::{ClipCoord, ClipFill, MipRule};

    struct Counted<S>(S, AtomicUsize);
    impl<S: WorldSource> WorldSource for Counted<S> {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0.chunk(coord, out);
        }
        fn halo(&self, out: &mut Halo) {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0.halo(out);
        }
    }

    let src = source();
    let world = vegetated(src);
    let zs = [-14, -8, -6, -5, -4, -2, 16];
    let mut coords = Vec::new();
    for &cz in &zs {
        for cy in 13..15 {
            for cx in 18..20 {
                coords.push(ChunkCoord([cx, cy, cz]));
            }
        }
    }
    let veg_chunks = generate(&world, &coords);
    let raw_chunks = generate(&src, &coords);

    let mut h_veg_chunk = svet_world::hash::Fnv1a::default();
    let mut h_raw_chunk = svet_world::hash::Fnv1a::default();
    for c in &coords {
        h_veg_chunk.write(&svet_world::decorate::chunk_hash(&veg_chunks[c]).to_le_bytes());
        h_raw_chunk.write(&svet_world::decorate::chunk_hash(&raw_chunks[c]).to_le_bytes());
    }

    let mut h_raw_halo = svet_world::hash::Fnv1a::default();
    let mut h_veg_halo = svet_world::hash::Fnv1a::default();
    for &cz in &[-14, -6, -5, 16] {
        let c = ChunkCoord([18, 13, cz]);
        let mut rh = Halo::around(c, 4);
        src.halo(&mut rh);
        h_raw_halo.write(&hash_halo(&rh).to_le_bytes());
        let mut vh = Halo::around(c, 4);
        world.halo(&mut vh);
        h_veg_halo.write(&hash_halo(&vh).to_le_bytes());
    }

    let mut h_col = svet_world::hash::Fnv1a::default();
    let mut col = vec![AIR; 64 * 8];
    for &(x, y) in &[(1155, 835), (1200, 900), (1250, 940)] {
        src.column([x, y], -512..0, &mut col);
        for &m in &col {
            h_col.write(&m.to_le_bytes());
        }
    }

    let mut h_coarse = svet_world::hash::Fnv1a::default();
    for level in 1..=3u8 {
        let span = 64 << level;
        let cx = 1200i32.div_euclid(span);
        let cy = 900i32.div_euclid(span);
        for cz in [-4, -1, 0, 4] {
            let at = ClipCoord::new(level, [cx, cy, cz]);
            let mut out = Chunk::default();
            match world.coarse_chunk(at, MipRule::Half, &mut out) {
                ClipFill::Uniform(m) => {
                    h_coarse.write(&[1u8]);
                    h_coarse.write(&m.to_le_bytes());
                }
                ClipFill::Cells => {
                    h_coarse.write(&[2u8]);
                    h_coarse.write(&svet_world::decorate::chunk_hash(&out).to_le_bytes());
                }
                ClipFill::Unsupported => panic!("{at:?}: unsupported"),
            }
        }
    }

    let got = [
        h_veg_chunk.finish(),
        h_raw_chunk.finish(),
        h_raw_halo.finish(),
        h_veg_halo.finish(),
        h_col.finish(),
        h_coarse.finish(),
    ];
    println!(
        "3d_box hashes: veg_chunk={:#018x} raw_chunk={:#018x} raw_halo={:#018x} \
         veg_halo={:#018x} col={:#018x} coarse={:#018x}",
        got[0], got[1], got[2], got[3], got[4], got[5]
    );
    assert_eq!(got[0], 0xbd4989b0b5477beb, "veg chunk hash");
    assert_eq!(got[1], 0x60b925aaee1d4d9d, "raw chunk hash");
    assert_eq!(got[2], 0xe5ac4b84ea454ac7, "raw halo hash");
    assert_eq!(got[3], 0xc82238d0fdc567e8, "veg halo hash");
    assert_eq!(got[4], 0x726b0a11f176e0fe, "column hash");
    assert_eq!(got[5], 0xcfac3bcefb4c8503, "coarse_chunk hash");

    // Verify level-0 Bounded early-outs skip the stack on deep-stone and sky chunks/halos.
    let counted = ruins::Bounded::new(src, Counted(world.stack().clone(), AtomicUsize::new(0)));
    for &(cz, want) in &[(-14, Some(src.rows.stone)), (16, Some(AIR)), (-5, None)] {
        let c = ChunkCoord([18, 13, cz]);
        let lo = c.min_voxel().0;
        let hi = lo.map(|v| v + 63);
        assert_eq!(counted.bound_voxels(lo, hi), want, "cz={cz}");
        let before = counted.stack().1.load(Ordering::Relaxed);
        let mut chunk = Chunk::default();
        counted.chunk(c, &mut chunk);
        let mut halo = Halo::around(c, 4);
        counted.halo(&mut halo);
        let calls = counted.stack().1.load(Ordering::Relaxed) - before;
        if want.is_some() {
            assert_eq!(calls, 0, "bounded cz={cz} must skip stack");
        } else {
            assert_eq!(calls, 2, "in-band cz={cz} delegates chunk and halo");
        }
        assert_eq!(chunk, veg_chunks[&c], "bounded chunk matches baseline");
    }
}

/// ADR-0150 / Plan 0212 Phase 3: all 6 `ruins` scatter layers have `0` items writing at `L5`
/// (`far_copy(5) == None` and `0` `RuinsSurface::sample` calls at `L5`), while `TREES` pinyons
/// and junipers (`38..58` voxels) retain `L4` far copies and sub-`3.2 m` undergrowth skips `L4`.
#[test]
fn ruins_far_copy_cutoff_skips_all_six_layers_at_l5() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use svet_world::lod::{ClipCoord, MipRule};
    use svet_world::plant::{PlantedSource, Scattered};
    use svet_world::scatter::PlantSurface;

    struct CountingSurface {
        inner: ruins::vegetation::RuinsSurface,
        calls: Arc<AtomicUsize>,
    }

    impl PlantSurface for CountingSurface {
        fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            self.inner.sample(layer, xy)
        }
    }

    let src = source();
    let layers = shared_layers(src.seed(), &src.rows);
    assert_eq!(layers.len(), 6, "expected 6 ruins scatter layers");
    let mut trees_l4 = 0usize;
    for (li, layer) in layers.iter().enumerate() {
        for (ii, item) in layer.items.iter().enumerate() {
            let max_dim = item.prefab.size().into_iter().max().unwrap_or(0);
            assert!(
                item.far_copy(5, svet_world::Rot::IDENTITY).is_none(),
                "layer {li} item {ii} (max_dim={max_dim}) must skip L5"
            );
            if li == usize::from(TREES) {
                assert!(
                    (32..64).contains(&max_dim),
                    "tree item {ii} max_dim={max_dim} expected in 32..64"
                );
                if item.far_copy(4, svet_world::Rot::IDENTITY).is_some() {
                    trees_l4 += 1;
                }
            } else if max_dim < 32 {
                assert!(
                    item.far_copy(4, svet_world::Rot::IDENTITY).is_none(),
                    "layer {li} item {ii} (max_dim={max_dim}) must skip L4"
                );
            }
        }
    }
    assert!(
        trees_l4 > 0,
        "ruins TREES (>= 32 voxels) must retain L4 far copies"
    );

    let calls = Arc::new(AtomicUsize::new(0));
    let sc = Scattered::new(
        src.seed(),
        layers.to_vec(),
        CountingSurface {
            inner: ruins::vegetation::RuinsSurface::new(src, &layers),
            calls: Arc::clone(&calls),
        },
    )
    .expect("scattered");
    let planted = PlantedSource::new(src, sc);
    let mut out = Chunk::default();
    let _ = planted.coarse_chunk(ClipCoord::new(5, [0, 0, 0]), MipRule::Half, &mut out);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        0,
        "L5 coarse_chunk must make 0 RuinsSurface::sample calls"
    );
}
