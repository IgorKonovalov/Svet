//! Plan 0200 CPU integration tests: moisture-/region-zoned undergrowth, moss-capped boulders
//! and woodland fungi in `outdoor`, alpine cushions/scree/glacial-lake shoreline boulders and
//! bleached driftwood in `MountainSource`, and combined `apps/flora` RAM/build budget checks.

use flythrough::mountains::MountainForest;
use flythrough::outdoor::{FOREST, MOSS, OutdoorSource};
use flythrough::test_support::grown_set;
use flythrough::trees::biomes::{Kind, core_column, regions};
use flythrough::trees::grown::UNDERGROWTH_COUNT;
use flythrough::trees::{ForestSource, TreeDensity, Woods};
use svet_world::plant::Item;
use svet_world::prefab::Rot;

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
