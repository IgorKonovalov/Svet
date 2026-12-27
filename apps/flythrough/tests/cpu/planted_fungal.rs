//! Plan 0200 CPU integration tests: moisture-/region-zoned undergrowth, moss-capped boulders
//! and woodland fungi in `outdoor`, alpine cushions/scree/glacial-lake shoreline boulders and
//! bleached driftwood in `MountainSource`, and combined `apps/flora` RAM/build budget checks.

use flythrough::mountains::MountainForest;
use flythrough::outdoor::{
    FOREST, FUNGUS_BRACKET, FUNGUS_CAP_RED, FUNGUS_CAP_VIOLET, FUNGUS_CORAL, FUNGUS_GILL,
    FUNGUS_GLOW, FUNGUS_STALK, GRASS, MOSS, MYCELIUM, OutdoorSource,
};
use flythrough::test_support::grown_set;
use flythrough::trees::biomes::{BAND, Kind, core_column, kind_at, kind_of_hash, regions};
use flythrough::trees::grown::UNDERGROWTH_COUNT;
use flythrough::trees::{FAR_RULE, ForestSource, TreeDensity, Woods};
use svet_world::layout::Chunk;
use svet_world::lod::{ClipCoord, ClipFill};
use svet_world::plant::{Item, Planting};
use svet_world::prefab::Rot;
use svet_world::{BRICK_EDGE, CHUNK_EDGE, ChunkCoord, WorldSource};

fn item_bytes(items: &[Item]) -> usize {
    items
        .iter()
        .map(|i| {
            let far: usize = [1u8, 2, 3]
                .into_iter()
                .filter_map(|l| i.far_copy(l, Rot::IDENTITY))
                .map(|c| c.cells.bytes())
                .sum();
            i.prefab.bytes() + far
        })
        .sum()
}

/// Plan 0200 Phase 2: `outdoor` zones ferns, woodland fungi and moss-capped boulders
/// (`normal.z > 0` top-face moss) into shaded/damp stands (`GiantGrove`, `ConiferStand`) and
/// tussock plumes/woody bushes into open clearings (`Glade`, `Scrub`) with cross-layer
/// trunk/boulder exclusion.
#[test]
fn outdoor_zones_undergrowth_mossy_boulders_and_fungi_with_cross_layer_exclusion() {
    let built = grown_set::classes(1, true);
    let giant_end = built.giants.len() as u32;
    let tall_end = giant_end + built.tall.len() as u32;
    let small_end = tall_end + built.trees.len() as u32;
    let under_start = small_end;
    let under_end = under_start + UNDERGROWTH_COUNT as u32;

    // Verify mossy boulders (slots 11..13) carry top-face moss strictly where `z + 1` is air.
    for slot in 11..13 {
        let p = &built.shrubs[slot].prefab;
        let mut moss_vox = 0usize;
        p.for_each_written(|l, m| {
            if m == MOSS {
                moss_vox += 1;
                let v = l.map(|c| c as i32);
                assert!(
                    p.get([v[0], v[1], v[2] + 1]).is_none(),
                    "outdoor mossy boulder slot {slot} moss at {v:?} must sit on normal.z > 0"
                );
            }
        });
        assert!(moss_vox >= 20, "mossy boulder slot {slot} missing top moss");
    }

    let source = ForestSource::woods_built(
        OutdoorSource::new(1),
        TreeDensity::Forest,
        Woods::Biomes,
        built,
        Vec::new(),
    );
    let map = regions(1);
    let planted = source.planted();

    // 1. Shaded damp stand (`GiantGrove`): ferns (6..9), mossy boulders (11..13) & fungi (15..18);
    //    zero dry tussocks (3..6) or woody bushes (0..3).
    let grove_c = core_column(&map, Kind::GiantGrove, FOREST).expect("giant grove core");
    let grove_plants = planted.plants(
        [grove_c[0] - 256, grove_c[1] - 256],
        [grove_c[0] + 256, grove_c[1] + 256],
    );
    let (mut ferns, mut mossy, mut fungi, mut open_in_grove) = (0usize, 0, 0, 0);
    let mut trunks = Vec::new();
    let mut under_pts = Vec::new();
    for p in &grove_plants {
        if p.item < small_end {
            trunks.push((p.item, p.at.0));
        } else if (under_start..under_end).contains(&p.item) {
            let slot = (p.item - under_start) as usize;
            under_pts.push(p.at.0);
            match slot {
                0..6 => open_in_grove += 1,
                6..9 => ferns += 1,
                11..13 => mossy += 1,
                15..18 => fungi += 1,
                _ => {}
            }
        }
    }
    assert!(
        ferns > 0 && mossy > 0 && fungi > 0,
        "GiantGrove missing damp understory: ferns={ferns} mossy={mossy} fungi={fungi}"
    );
    assert_eq!(
        open_in_grove, 0,
        "GiantGrove should not plant open-clearing bushes/tussocks"
    );

    // Cross-layer exclusion: every undergrowth/boulder/fungus stays >= 14 voxels from small trunks,
    // >= 20 from tall trunks, and >= 30 from giant trunks.
    for u in &under_pts {
        for &(ti, tv) in &trunks {
            let dx = i64::from(u[0] - tv[0]);
            let dy = i64::from(u[1] - tv[1]);
            let d2 = dx * dx + dy * dy;
            let min_r: i64 = if ti < giant_end {
                30
            } else if ti < tall_end {
                20
            } else {
                14
            };
            assert!(
                d2 >= min_r * min_r,
                "undergrowth at {u:?} violated cross-layer radius {min_r} against trunk {ti} at {tv:?}"
            );
        }
    }

    // 2. Open clearing (`Scrub` & `Glade`): tussock plumes (3..6) and woody bushes (0..3),
    //    zero shade ferns/mossy boulders/woodland fungi.
    for kind in [Kind::Scrub, Kind::Glade] {
        let c = core_column(&map, kind, FOREST).expect("clearing core");
        let plants = planted.plants([c[0] - 256, c[1] - 256], [c[0] + 256, c[1] + 256]);
        let (mut bushes, mut tussocks, mut shade_in_clearing) = (0usize, 0, 0);
        for p in &plants {
            if (under_start..under_end).contains(&p.item) {
                match (p.item - under_start) as usize {
                    0..3 => bushes += 1,
                    3..6 => tussocks += 1,
                    6..9 | 11..13 | 15..18 => shade_in_clearing += 1,
                    _ => {}
                }
            }
        }
        assert!(
            bushes + tussocks > 0,
            "{kind:?} missing open-clearing bushes/tussocks"
        );
        assert_eq!(
            shade_in_clearing, 0,
            "{kind:?} clearing must not plant shade ferns/mossy boulders/fungi"
        );
    }
}

/// Plan 0200 Phase 2: `MountainForest` plants alpine cushions, damped-bedding (`0.22x`) talus
/// scree, and glacial-lake shoreline boulders + resting bleached driftwood logs strictly inside
/// `LAKE_SHORE_MIN_Z..=LAKE_SHORE_MAX_Z` with `0` floating voxels.
#[test]
fn mountain_shore_boulders_driftwood_cushions_and_scree_respect_elevation_bands() {
    let base = terrain::MountainSource::standalone(1);
    let forest = MountainForest::new(base.clone(), TreeDensity::Forest);
    let items = forest.items();
    // Layer item offsets: 12 tall conifers, 5 scrub conifers, 8 ground (3 cushions + 3 scree +
    // 2 erratics), 6 lake shore (3 shore boulders + 3 resting bleached driftwood).
    assert_eq!(items.len(), 31);
    let ground_start = 17u32;
    let shore_start = 25u32;

    // Every ground & shore item must be marked `.resting()` with local base at `z = 0`.
    for (idx, item) in items.iter().enumerate().skip(ground_start as usize) {
        assert!(item.rest, "mountain ground/shore item {idx} must rest");
        assert_eq!(
            item.anchor[2], 0,
            "mountain ground/shore item {idx} anchor z must be 0"
        );
    }

    let plants = forest.plants_in([-3_600, -3_600], [3_600, 3_600]);
    let (mut cushions, mut scree, mut shore_rocks, mut shore_drift) = (0usize, 0, 0, 0);
    for p in &plants {
        let z = p.at.0[2];
        if (ground_start..shore_start).contains(&p.item) {
            let slot = p.item - ground_start;
            if slot < 3 {
                cushions += 1;
                assert!(
                    (terrain::ALPINE_CUSHION_MIN_Z..=terrain::ALPINE_CUSHION_MAX_Z).contains(&z),
                    "alpine cushion at z={z} outside band"
                );
            } else {
                scree += 1;
                assert!(
                    (terrain::SCREE_MIN_Z..=terrain::SCREE_MAX_Z).contains(&z),
                    "mountain scree/boulder at z={z} outside band"
                );
            }
        } else if p.item >= shore_start {
            let slot = p.item - shore_start;
            if slot < 3 {
                shore_rocks += 1;
            } else {
                shore_drift += 1;
            }
            assert!(
                (terrain::LAKE_SHORE_MIN_Z..=terrain::LAKE_SHORE_MAX_Z).contains(&z),
                "mountain shore boulder/driftwood at z={z} outside glacial shore band {}..={}",
                terrain::LAKE_SHORE_MIN_Z,
                terrain::LAKE_SHORE_MAX_Z
            );
            // Verify solid terrain directly beneath the anchor (0 floating voxels).
            let col = base.column(p.at.0[0], p.at.0[1]);
            assert_eq!(col.terrain, z, "shore item not seated on terrain");
            assert!(col.terrain > terrain::MOUNTAIN_LAKE_LEVEL);
        }
    }
    assert!(
        cushions > 0 && scree > 0 && shore_rocks > 0 && shore_drift > 0,
        "mountain planting counts: cushions={cushions} scree={scree} shore_rocks={shore_rocks} shore_drift={shore_drift}"
    );
}

/// Plan 0200 Phase 2 RAM cap check (`<= 40 MB` combined bit-plane `Prefab` + `FarCopy` RAM
/// across `outdoor`, `mountains`, `ruins` and `atoll`).
#[test]
fn combined_four_world_flora_tables_fit_under_40_mb_ram() {
    let built = grown_set::classes(1, true);
    let outdoor_bytes = item_bytes(&built.giants)
        + item_bytes(&built.tall)
        + item_bytes(&built.trees)
        + item_bytes(&built.shrubs)
        + item_bytes(&built.logs);

    let mtn = MountainForest::new(terrain::MountainSource::standalone(1), TreeDensity::Forest);
    let mtn_bytes = mtn.table_bytes();

    let r_src = ruins::RuinsSource::standalone(1);
    let r_layers = ruins::vegetation::shared_layers(1, &r_src.rows);
    let ruins_bytes: usize = r_layers.iter().map(|l| item_bytes(&l.items)).sum();

    let a_src = atoll::AtollSource::standalone(1);
    let a_layers = atoll::shared_layers(1, &a_src.rows);
    let atoll_bytes: usize = a_layers.iter().map(|l| item_bytes(&l.items)).sum();

    let total = outdoor_bytes + mtn_bytes + ruins_bytes + atoll_bytes;
    println!(
        "4-world flora RAM: outdoor={:.2} MB, mountains={:.2} MB, ruins={:.2} MB, atoll={:.2} MB, total={:.2} MB / 40.00 MB",
        outdoor_bytes as f64 / 1_048_576.0,
        mtn_bytes as f64 / 1_048_576.0,
        ruins_bytes as f64 / 1_048_576.0,
        atoll_bytes as f64 / 1_048_576.0,
        total as f64 / 1_048_576.0,
    );
    assert!(
        total <= 40 * 1_048_576,
        "combined 4-world flora RAM {:.2} MB exceeds 40 MB cap",
        total as f64 / 1_048_576.0
    );
}

/// Plan 0200 Phase 3: sixth `Regions` kind (`FungalGrove`) covers `5..=12 %` of sites across a
/// `16 x 16`-site scan on `seed = 1` with dithered `RegionSample::blend` borders, plants
/// `200+`-voxel gilled giant mushrooms with distinct cap/gill/stalk + sparse emissive spots,
/// glowing floor fungi, bracket-dressed snags & logs, and spore-dusted `MYCELIUM` ground with
/// near-to-far `coarse_chunk` + `FarCopy` colour parity without bare-grass seams.
#[test]
fn fungal_grove_site_share_borders_giant_mushrooms_and_coarse_parity() {
    let map = regions(1);
    let mut total_sites = 0usize;
    let mut fungal_sites = 0usize;
    for y in -8..8 {
        for x in -8..8 {
            total_sites += 1;
            if kind_of_hash(map.site([x, y]).hash) == Kind::FungalGrove {
                fungal_sites += 1;
            }
        }
    }
    let pct = (fungal_sites as f64) * 100.0 / (total_sites as f64);
    println!("FungalGrove 16x16 site scan (seed=1): {fungal_sites}/{total_sites} ({pct:.2}%)");
    assert!(
        (5.0..=12.0).contains(&pct),
        "FungalGrove site share {pct:.2}% ({fungal_sites}/{total_sites}) outside 5..=12%"
    );

    // Verify dithered `RegionSample::blend` borders transition between FungalGrove and neighbour.
    let core = core_column(&map, Kind::FungalGrove, FOREST).expect("FungalGrove core on seed 1");
    assert_eq!(kind_at(&map, core), Kind::FungalGrove);
    let mut border_fungal = 0usize;
    let mut border_other = 0usize;
    for step in (0..4_800).step_by(24) {
        let xy = [core[0] + step, core[1]];
        let s = map.sample(xy);
        let a = kind_of_hash(s.site.hash);
        let b = kind_of_hash(s.next.hash);
        if s.edge < BAND as i32 && (a == Kind::FungalGrove) != (b == Kind::FungalGrove) {
            if kind_at(&map, xy) == Kind::FungalGrove {
                border_fungal += 1;
            } else {
                border_other += 1;
            }
        }
    }
    assert!(
        border_fungal > 0 && border_other > 0,
        "FungalGrove border must dither via RegionSample::blend (fungal={border_fungal}, other={border_other})"
    );

    // Inspect planted `FungalGrove` on `seed = 1`.
    let built = grown_set::classes(1, true);
    let source = ForestSource::woods_built(
        OutdoorSource::new(1),
        TreeDensity::Forest,
        Woods::Biomes,
        built,
        Vec::new(),
    );
    let planted = source.planted();
    let items = planted.planting().items();
    let plants = planted.plants(
        [core[0] - 1280, core[1] - 1280],
        [core[0] + 1280, core[1] + 1280],
    );

    // Plan 0200 Phase 5 (Vvardenfell retune): verify giant-mushroom & glowing-floor-cluster
    // densities are cut to <= 0.45x of Phase 3 (`65535` giants, `30462` effective glow floor)
    // and cap materials are earthy Vvardenfell tones (not saturated neon violet).
    let fg_row = flythrough::trees::biomes::row(Kind::FungalGrove);
    assert!(
        u32::from(fg_row.densities[0]) <= (65535u32 * 45) / 100,
        "FungalGrove giant density {} exceeds 0.45x prior 65535",
        fg_row.densities[0]
    );
    let under_sum: u32 = fg_row.undergrowth.iter().map(|&w| u32::from(w)).sum();
    let eff_glow_floor =
        (u32::from(fg_row.densities[3]) * u32::from(fg_row.undergrowth[7])) / under_sum.max(1);
    assert!(
        eff_glow_floor <= (30462 * 45) / 100,
        "FungalGrove effective glowing-floor density {eff_glow_floor} exceeds 0.45x prior 30462"
    );
    let table = flythrough::outdoor_materials();
    for cap_id in [
        FUNGUS_CAP_VIOLET,
        FUNGUS_CAP_RED,
        FUNGUS_BRACKET,
        FUNGUS_CORAL,
    ] {
        let a = table.get(cap_id).expect("fungal cap row").albedo;
        assert!(
            a[2] <= a[0].max(a[1]),
            "fungal cap row {cap_id} should be earthy (blue {:.3} <= max(r,g))",
            a[2]
        );
    }

    let mut giant_mush = 0usize;
    let mut sample_giant_at: Option<([i32; 3], i64)> = None;
    let mut saw_bracket_wood = false;
    let mut saw_glow_understory = false;
    for p in &plants {
        let xy = [p.at.0[0], p.at.0[1]];
        if kind_at(&map, xy) != Kind::FungalGrove {
            continue;
        }
        let it = &items[p.item as usize];
        let h = it.prefab.size()[2];
        let (mut cap, mut gill, mut stalk, mut glow, mut bracket) = (0usize, 0, 0, 0, 0);
        it.prefab.for_each_written(|_, m| {
            if m == FUNGUS_CAP_VIOLET || m == FUNGUS_CAP_RED {
                cap += 1;
            } else if m == FUNGUS_GILL {
                gill += 1;
            } else if m == FUNGUS_STALK {
                stalk += 1;
            } else if m == FUNGUS_GLOW {
                glow += 1;
            } else if m == FUNGUS_BRACKET {
                bracket += 1;
            }
        });
        if h >= 200 && cap > 0 && gill > 0 && stalk > 0 && glow > 0 {
            giant_mush += 1;
            let s = map.sample(xy);
            if s.edge >= BAND as i32 {
                let d2 = i64::from(xy[0] - core[0]).pow(2) + i64::from(xy[1] - core[1]).pow(2);
                if sample_giant_at.is_none_or(|(_, best)| d2 < best) {
                    sample_giant_at = Some((p.at.0, d2));
                }
            }
            for lvl in 1..=3 {
                assert!(
                    it.far_copy(lvl, p.rot).is_some(),
                    "giant mushroom missing L{lvl} FarCopy"
                );
            }
        }
        if bracket > 0 {
            saw_bracket_wood = true;
        }
        if h < 40 && glow > 0 {
            saw_glow_understory = true;
        }
    }
    let (anchor, _) =
        sample_giant_at.expect("at least one interior 200+ voxel giant mushroom in FungalGrove");
    println!(
        "FungalGrove core={core:?}, sample giant mushroom at {anchor:?} (total giants={giant_mush})"
    );
    assert!(giant_mush >= 1);
    assert!(
        saw_bracket_wood,
        "FungalGrove missing bracket-dressed snags/logs"
    );
    assert!(
        saw_glow_understory,
        "FungalGrove missing glowing floor fungi"
    );

    assert_fungal_coarse_parity(&source, anchor);
}

/// Checks interior `FungalGrove` near chunk and level-1 `coarse_chunk` carry spore-dusted
/// `MYCELIUM` ground (0 bare `GRASS` seams) and `FarCopy` mushroom cap cells.
fn assert_fungal_coarse_parity(source: &ForestSource, anchor: [i32; 3]) {
    let mut near_grass = 0usize;
    let mut near_mycelium = 0usize;
    let cc = ChunkCoord([
        anchor[0].div_euclid(CHUNK_EDGE),
        anchor[1].div_euclid(CHUNK_EDGE),
        anchor[2].div_euclid(CHUNK_EDGE),
    ]);
    let mut chunk = Chunk::default();
    source.chunk(cc, &mut chunk);
    for brick in chunk.bricks() {
        for i in 0..(BRICK_EDGE * BRICK_EDGE * BRICK_EDGE) as usize {
            let m = brick.get(i);
            if m == GRASS {
                near_grass += 1;
            } else if m == MYCELIUM {
                near_mycelium += 1;
            }
        }
    }
    assert_eq!(
        near_grass, 0,
        "FungalGrove interior near chunk leaked bare GRASS"
    );
    assert!(near_mycelium > 100, "FungalGrove missing MYCELIUM floor");

    let span = 2 * CHUNK_EDGE;
    let clip_at = ClipCoord::new(
        1,
        [
            anchor[0].div_euclid(span),
            anchor[1].div_euclid(span),
            anchor[2].div_euclid(span),
        ],
    );
    let mut clip = Chunk::default();
    assert_eq!(
        source.coarse_chunk(clip_at, FAR_RULE, &mut clip),
        ClipFill::Cells
    );
    let (mut far_grass, mut far_mycelium, mut far_cap) = (0usize, 0, 0);
    for brick in clip.bricks() {
        for i in 0..(BRICK_EDGE * BRICK_EDGE * BRICK_EDGE) as usize {
            let m = brick.get(i);
            if m == GRASS {
                far_grass += 1;
            } else if m == MYCELIUM || m == MOSS {
                far_mycelium += 1;
            } else if m == FUNGUS_CAP_VIOLET
                || m == FUNGUS_CAP_RED
                || m == FUNGUS_BRACKET
                || m == FUNGUS_CORAL
                || m == FUNGUS_STALK
            {
                far_cap += 1;
            }
        }
    }
    assert_eq!(
        far_grass, 0,
        "FungalGrove coarse_chunk leaked bare GRASS seam"
    );
    assert!(
        far_mycelium > 50 && far_cap > 10,
        "FungalGrove coarse_chunk missing mycelium/cap parity: myc={far_mycelium} cap={far_cap}"
    );
}

#[allow(clippy::disallowed_methods, reason = "reading measures wall time")]
mod reading {
    use super::*;
    use flythrough::trees::biomes::edge_column;

    /// Measures median near-chunk generation cost across 64 surface chunks for bare
    /// `OutdoorSource` vs `--woods biomes` (`GiantGrove`, `ConiferStand`, `Glade`, `FungalGrove`
    /// cores and `grove-glade` border; NFR §5 `<= 2.0x` bare hills).
    #[test]
    #[ignore]
    fn biomes_near_chunk_gen_vs_bare_hills() {
        let hills = OutdoorSource::new(1);
        let built = grown_set::classes(1, true);
        let biomes =
            ForestSource::woods_built(hills, TreeDensity::Forest, Woods::Biomes, built, Vec::new());
        let map = regions(1);
        let sites: Vec<(&str, [i32; 2])> = vec![
            (
                "grove_core",
                core_column(&map, Kind::GiantGrove, FOREST).expect("grove"),
            ),
            (
                "conifer_core",
                core_column(&map, Kind::ConiferStand, FOREST).expect("conifer"),
            ),
            (
                "glade_core",
                core_column(&map, Kind::Glade, FOREST).expect("glade"),
            ),
            (
                "fungal_core",
                core_column(&map, Kind::FungalGrove, FOREST).expect("fungal"),
            ),
            ("grove_glade_edge", edge_column(&map, FOREST).expect("edge")),
        ];

        for (label, xy) in sites {
            let mut coords = Vec::with_capacity(64);
            let cx0 = xy[0].div_euclid(CHUNK_EDGE) - 4;
            let cy0 = xy[1].div_euclid(CHUNK_EDGE) - 4;
            for dy in 0..8 {
                for dx in 0..8 {
                    let wx = (cx0 + dx) * CHUNK_EDGE + 32;
                    let wy = (cy0 + dy) * CHUNK_EDGE + 32;
                    let cz = (hills.height(wx, wy) - 16).div_euclid(CHUNK_EDGE);
                    coords.push(ChunkCoord([cx0 + dx, cy0 + dy, cz]));
                }
            }
            let measure = |src: &dyn WorldSource| -> f64 {
                let mut times = Vec::with_capacity(coords.len());
                let mut ch = Chunk::default();
                for &c in &coords {
                    let t0 = std::time::Instant::now();
                    src.chunk(c, &mut ch);
                    times.push(t0.elapsed().as_secs_f64() * 1000.0);
                }
                times.sort_by(|a, b| a.total_cmp(b));
                times[times.len() / 2]
            };
            // Warmup + interleaved bare/biomes/biomes/bare pairs.
            let _ = measure(&hills);
            let _ = measure(&biomes);
            let b1 = measure(&hills);
            let f1 = measure(&biomes);
            let f2 = measure(&biomes);
            let b2 = measure(&hills);
            let bare_ms = 0.5 * (b1 + b2);
            let bio_ms = 0.5 * (f1 + f2);
            println!(
                "biomes_near_chunk_gen [{label:16}]: bare={bare_ms:.3} ms, biomes={bio_ms:.3} ms, ratio={:.2}x",
                bio_ms / bare_ms.max(1e-6)
            );
        }
    }
}
