//! The castle's palette against its material file, and its stages against the whole.

use castle::{EXPLICIT_AIR, Stage, Tile};

/// Done-when 1 (Plan 0120 Phase 2): every index a part declares it can write is air or maps
/// to a row of the castle's file, and every row of the file is the row of some declared index:
/// the file lists no dead row. Read over the parts' declarations, without building the castle.
#[test]
fn every_index_maps_to_a_row_and_every_row_is_used() {
    let file = castle::material_file();
    let declared = castle::declared_indices();
    assert!(!declared.contains(&0), "0 is air and is not declared");
    let mut used = Vec::new();
    for &i in &declared {
        if i == EXPLICIT_AIR {
            assert_eq!(
                castle::row_name(i),
                None,
                "the dungeon's written air has no row"
            );
            continue;
        }
        let name = castle::row_name(i).unwrap_or_else(|| panic!("index {i} maps to no row"));
        assert!(
            file.row(name).is_some(),
            "index {i}'s row `{name}` is not in the file"
        );
        used.push(name);
    }
    for row in &file.rows {
        assert!(
            used.contains(&row.name.as_str()),
            "the file's row `{}` is no declared index's row",
            row.name
        );
    }
    // The file's rows are the names, in their order.
    let names: Vec<&str> = file.rows.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, castle::ROW_NAMES);
    // In a table whose castle stone row is 20, each index takes its row's id, and an index
    // with no row is air.
    for i in 0..=255u8 {
        let want = castle::row_of(i).map_or(svet_world::AIR, |r| 20 + r as svet_world::MaterialId);
        assert_eq!(castle::material_from(20, i), want, "index {i}");
    }
}

/// The castle-local voxels of `file`'s models, each with its index and, when `staged`, its
/// model's stage, sorted.
fn voxels(file: &svet_assets::VoxFile) -> Vec<([i32; 3], u8, Option<Stage>)> {
    let stages = castle::model_stages(file);
    let mut out = Vec::new();
    for (p, stage) in file.placements().iter().zip(&stages) {
        let m = &file.models[p.model];
        let lo = p.min_corner(m.size).0;
        for v in &m.voxels {
            let at = [0, 1, 2].map(|k| lo[k] + i32::from(v[k]));
            out.push((at, v[3], *stage));
        }
    }
    out.sort_unstable();
    out
}

/// Done-when 2 (Plan 0120 Phase 2), over the church's tiles: the staged file lists each voxel
/// of the whole tiles once, with the same index, on one stage's layer; so the sum of
/// `index_counts` over the stages equals the whole's, and no voxel is in two stages.
#[test]
fn the_stages_partition_the_castle() {
    // The keep, its west tower and spire: castle-local u 250..500, v 180..404, w 0..400.
    let church = |t: &Tile| {
        let hi = [0, 1, 2].map(|k| t.lo[k] + t.size[k] as i32);
        t.lo[0] < 500 && 250 < hi[0] && t.lo[1] < 404 && 180 < hi[1] && t.lo[2] >= 0
    };
    let staged = castle::castle_vox_where(4, church);
    let whole = castle::castle_vox_tiles_where(4, church);
    let names: Vec<&str> = staged.layers.values().map(|l| l.name.as_str()).collect();
    assert_eq!(
        names,
        Stage::ALL.map(Stage::name),
        "one layer per stage, in order"
    );
    assert!(whole.layers.is_empty());

    let s = voxels(&staged);
    let w = voxels(&whole);
    assert!(
        s.iter().all(|(_, _, st)| st.is_some()),
        "every model on a stage's layer"
    );
    // No voxel twice: sorted by place, no two neighbours share one.
    assert!(
        s.windows(2).all(|p| p[0].0 != p[1].0),
        "a voxel in two stages"
    );
    let strip = |v: &[([i32; 3], u8, Option<Stage>)]| -> Vec<([i32; 3], u8)> {
        v.iter().map(|&(a, i, _)| (a, i)).collect()
    };
    assert_eq!(strip(&s), strip(&w), "the stages' voxels are the whole's");

    let mut sum = [0u64; 256];
    for stage in Stage::ALL {
        for (_, i, _) in s.iter().filter(|v| v.2 == Some(stage)) {
            sum[usize::from(*i)] += 1;
        }
    }
    assert_eq!(sum, castle::index_counts(&whole));
    assert_eq!(castle::index_counts(&staged), castle::index_counts(&whole));
    // Every stage but the plinth (below the floor) holds voxels in the church.
    for stage in &Stage::ALL[1..] {
        assert!(s.iter().any(|(_, _, st)| st == &Some(*stage)), "{stage:?}");
    }
}
