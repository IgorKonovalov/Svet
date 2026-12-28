//! Plan 0194 Phase 2: interior material anatomy tests across trees, logs, castle and ruins.

use flythrough::outdoor::BARK;
use svet_world::{AIR, ChunkExtent, MaterialId, VoxelCoord};

const SIX_DIRS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

fn material_row<'a>(
    t: &'a svet_world::MaterialTable,
    name: &str,
) -> (MaterialId, &'a svet_world::Material) {
    (1..t.len())
        .find_map(|i| {
            t.get(i as MaterialId)
                .filter(|m| m.name == name)
                .map(|m| (i as MaterialId, m))
        })
        .unwrap_or_else(|| panic!("missing row `{name}`"))
}

/// Plan 0194 Phase 2: named `debris "<row name>"` resolves across composed tables (`outdoor`,
/// `outdoor --castle`, `cave --castle`, `ruins`), every wood/bark/masonry row carries realistic
/// physical properties (`rubble_core < ashlar`, `sapwood < heartwood`, non-`AIR` `debris`), and
/// carving grown oak/pine trunks or inspecting `grow_log` ends returns `(bark, sapwood, heartwood)`.
#[test]
fn interior_anatomy_materials_and_wood_rings() {
    use flythrough::materials::{
        BUILT_IN, CASTLE_ROWS, OUTDOOR_ROWS, Selection, append_named, with_castle_rows,
    };
    use flythrough::outdoor::{CONIFER_HEARTWOOD, CONIFER_SAPWOOD, HEARTWOOD, SAPWOOD};
    use flythrough::trees::species;
    use svet_assets::MaterialFile;
    use svet_world::{EditOp, FIXED_ONE, Mode, Rot, UniformSource, World, center_of_voxel};

    let file = with_castle_rows(MaterialFile::parse(BUILT_IN).expect("flythrough materials"));
    let outdoor_t = Selection::cave_and(&OUTDOOR_ROWS, true)
        .compose(&file)
        .unwrap();
    let oc_names: Vec<&str> = OUTDOOR_ROWS.iter().chain(&CASTLE_ROWS).copied().collect();
    let outdoor_castle_t = Selection::cave_and(&oc_names, true).compose(&file).unwrap();
    let cave_castle_t = Selection::cave_and(&CASTLE_ROWS, true)
        .compose(&file)
        .unwrap();
    let mut ruins_t = Selection::cave_and(&[], true).compose(&file).unwrap();
    append_named(&mut ruins_t, &ruins::material_file(), ruins::ROW_NAMES);

    let weaker = |a: &svet_world::Material, b: &svet_world::Material| {
        a.compressive_strength < b.compressive_strength && a.tensile_strength < b.tensile_strength
    };
    let self_debris = |t: &svet_world::MaterialTable, names: &[&str]| {
        for &name in names {
            let (id, m) = material_row(t, name);
            assert!(
                m.density > 0
                    && m.compressive_strength > 0
                    && m.tensile_strength > 0
                    && m.debris == id,
                "{name}"
            );
        }
    };
    let wood_names = [
        "bark",
        "bark dark",
        "bark pale",
        "bark grey",
        "bark red",
        "wood sapwood",
        "wood heartwood",
        "wood conifer sapwood",
        "wood conifer heartwood",
    ];
    for t in [&outdoor_t, &outdoor_castle_t] {
        self_debris(t, &wood_names);
        assert!(weaker(
            material_row(t, "wood sapwood").1,
            material_row(t, "wood heartwood").1
        ));
        assert!(weaker(
            material_row(t, "wood conifer sapwood").1,
            material_row(t, "wood conifer heartwood").1
        ));
    }
    let masonry = [
        "castle stone",
        "castle trim",
        "castle limestone",
        "castle limestone pale",
        "castle limestone ochre",
        "castle basalt",
    ];
    for t in [&cave_castle_t, &outdoor_castle_t] {
        let (rid, rubble) = material_row(t, "castle rubble");
        assert!(
            rubble.density > 0
                && rubble.compressive_strength > 0
                && rubble.tensile_strength > 0
                && rubble.debris == rid
        );
        for name in masonry {
            let (_, m) = material_row(t, name);
            assert!(
                m.density > 0 && weaker(rubble, m) && m.debris == rid,
                "{name}"
            );
        }
        self_debris(t, &["castle slate", "castle wood", "castle palm bark"]);
    }
    let ((rc_id, rc), (_, st)) = (
        material_row(&ruins_t, "rubble-core"),
        material_row(&ruins_t, "stone"),
    );
    let ((sap_id, sap), (heart_id, heart)) = (
        material_row(&ruins_t, "sapwood"),
        material_row(&ruins_t, "heartwood"),
    );
    assert!(rc.density > 0 && weaker(rc, st) && st.debris == rc_id && rc.debris == rc_id);
    assert!(
        sap.density > 0 && weaker(sap, heart) && sap.debris == sap_id && heart.debris == heart_id
    );

    for (idx, wb, ws, wh) in [
        (10usize, flythrough::outdoor::BARK_DARK, SAPWOOD, HEARTWOOD),
        (
            5usize,
            flythrough::outdoor::BARK_RED,
            CONIFER_SAPWOOD,
            CONIFER_HEARTWOOD,
        ),
    ] {
        let item = species::grow_row(1, idx, 0);
        assert!(
            item.fill_columns()
                .unwrap()
                .iter()
                .all(|c| c.material != ws && c.material != wh)
        );
        let (mut writer, _) = World::generate(
            ChunkExtent::new([0; 3], [4; 3]),
            &UniformSource(AIR),
            &outdoor_t,
        )
        .into_writer();
        let orig = VoxelCoord([
            128 - item.anchor[0],
            128 - item.anchor[1],
            32 - item.anchor[2],
        ]);
        writer.stamp(&item.prefab, orig, Rot::IDENTITY).unwrap();
        let res = writer
            .apply(&EditOp::sphere(
                center_of_voxel([128, 128, 56]),
                8 * FIXED_ONE,
                Mode::Carve,
            ))
            .unwrap();
        let has = |m: MaterialId| res.changed_from.iter().any(|&(id, n)| id == m && n > 0);
        assert!(
            has(wb) && has(ws) && has(wh),
            "row {idx}: {:?}",
            res.changed_from
        );
    }
}

/// Plan 0194 Phase 2: every `grow_log` variant exposes `(bark, sapwood, heartwood)` rings on its
/// sawn cut butt face.
#[test]
fn interior_anatomy_log_cut_ends() {
    use flythrough::outdoor::{HEARTWOOD, SAPWOOD};
    use flythrough::trees::grown;

    for v in 0..grown::LOG_VARIANTS {
        let log = grown::grow_log(1, v);
        let s = log.prefab.size().map(|x| x as i32);
        let min_x = (0..s[0])
            .find(|&x| (0..s[2]).any(|z| (0..s[1]).any(|y| log.prefab.get([x, y, z]).is_some())))
            .expect("log voxels");
        let (mut hb, mut hs, mut hh) = (false, false, false);
        for x in min_x..=(min_x + 2).min(s[0] - 1) {
            for z in 0..s[2] {
                for y in 0..s[1] {
                    if x > 0 && log.prefab.get([x - 1, y, z]).is_some() {
                        continue;
                    }
                    match log.prefab.get([x, y, z]) {
                        Some(m) if m == BARK => hb = true,
                        Some(m) if m == SAPWOOD => hs = true,
                        Some(m) if m == HEARTWOOD => hh = true,
                        _ => {}
                    }
                }
            }
        }
        assert!(
            hb && hs && hh,
            "grow_log {v} cut butt face: b={hb} s={hs} h={hh}"
        );
    }
}

/// Plan 0194 Phase 2: carving `4` voxels deep into `castle` (`Crusader`, `Hall`, `church`) and
/// `ruins` (`wall >= 5`) walls returns both outer facing stone and inner rubble-core with ragged
/// stepped teeth, and untouched exteriors keep `0` exposed rubble-core leaks.
#[test]
fn interior_anatomy_castle_and_ruins_breaches() {
    use flythrough::materials::{BUILT_IN, CASTLE_ROWS, Selection, append_named, with_castle_rows};
    use svet_assets::MaterialFile;
    use svet_world::{EditOp, FIXED_ONE, Mode, Prefab, Rot, UniformSource, World, center_of_voxel};

    let file = with_castle_rows(MaterialFile::parse(BUILT_IN).expect("flythrough materials"));
    let cave_castle_t = Selection::cave_and(&CASTLE_ROWS, true)
        .compose(&file)
        .expect("cave --castle");
    let mut ruins_t = Selection::cave_and(&[], true)
        .compose(&file)
        .expect("ruins base");
    append_named(&mut ruins_t, &ruins::material_file(), ruins::ROW_NAMES);
    let rubble_m = castle::material(castle::RUBBLE_CORE);
    let make_w = |pf: &Prefab, orig: [i32; 3], max_c: i32, tbl: &svet_world::MaterialTable| {
        let (mut w, _) = World::generate(
            ChunkExtent::new([0; 3], [max_c; 3]),
            &UniformSource(AIR),
            tbl,
        )
        .into_writer();
        w.stamp(pf, VoxelCoord(orig), Rot::IDENTITY).unwrap();
        w
    };
    let check_breach = |pf: &Prefab,
                        orig: [i32; 3],
                        center: [i32; 3],
                        max_c: i32,
                        tbl: &svet_world::MaterialTable,
                        outers: &[MaterialId],
                        core: MaterialId,
                        label: &str| {
        let (mut wr, mut ws) = (make_w(pf, orig, max_c, tbl), make_w(pf, orig, max_c, tbl));
        let smooth = EditOp::sphere(center_of_voxel(center), 4 * FIXED_ONE, Mode::Carve);
        let (rs, rr) = (
            ws.apply(&smooth).unwrap(),
            wr.apply(&smooth.with_ragged(7)).unwrap(),
        );
        assert!(
            rr.changed_from
                .iter()
                .any(|&(m, n)| n > 0 && outers.contains(&m))
                && rr.changed_from.iter().any(|&(m, n)| m == core && n > 0),
            "{label}: {:?}",
            rr.changed_from
        );
        assert_ne!(rr.changed_from, rs.changed_from, "{label} ragged teeth");
    };
    for (fortress, probe, want_outer) in [
        (
            castle::Fortress::Crusader,
            [-160, 100, 40],
            castle::material(castle::LIMESTONE),
        ),
        (
            castle::Fortress::Hall,
            [60, 150, 40],
            castle::material(castle::STONE),
        ),
        (
            castle::Fortress::Hall,
            [142, 325, 40],
            castle::material(castle::STONE),
        ),
    ] {
        let idx = castle::indices_in(fortress, probe.map(|c| c - 16), probe.map(|c| c + 16));
        let vox: Vec<MaterialId> = idx
            .iter()
            .map(|&i| {
                if i == 0 || i == castle::EXPLICIT_AIR {
                    AIR
                } else {
                    castle::material(i)
                }
            })
            .collect();
        let pf = Prefab::new([32, 32, 32], vox, None);
        let outers = [
            want_outer,
            castle::material(castle::LIMESTONE_PALE),
            castle::material(castle::LIMESTONE_OCHRE),
            castle::material(castle::BASALT),
        ];
        check_breach(
            &pf,
            [48; 3],
            [64; 3],
            2,
            &cave_castle_t,
            &outers,
            rubble_m,
            "castle",
        );
    }

    let r_rows = ruins::Rows::from_table(&ruins_t).expect("ruins rows");
    let ruin_wall = ruins::Structure {
        kind: ruins::Kind::Wall,
        min: [20, 20],
        size: [40, 5],
        base: 10,
        height: 40,
        wall: 5,
        bay: 30,
        collapse: 96,
        seed: 7,
    };
    let mut ruin_vox = vec![AIR; 64 * 64 * 64];
    for z in 0..64i32 {
        for y in 0..64i32 {
            for x in 0..64i32 {
                if let Some(m) = ruin_wall.material(x, y, z, r_rows.stone, r_rows.rubble_core) {
                    ruin_vox[(x + 64 * (y + 64 * z)) as usize] = m;
                }
            }
        }
    }
    let ruin_core = ruin_vox
        .iter()
        .filter(|&&m| m == r_rows.rubble_core)
        .count();
    let ruin_leaks = (11..63i32)
        .flat_map(|z| (1..63i32).flat_map(move |y| (1..63i32).map(move |x| [x, y, z])))
        .filter(|&[x, y, z]| ruin_vox[(x + 64 * (y + 64 * z)) as usize] == r_rows.rubble_core)
        .filter(|&[x, y, z]| {
            SIX_DIRS.iter().any(|d| {
                z + d[2] > ruin_wall.base
                    && ruin_vox[(x + d[0] + 64 * (y + d[1] + 64 * (z + d[2]))) as usize] == AIR
            })
        })
        .count();
    assert!(
        ruin_core > 0 && ruin_leaks == 0,
        "ruins core={ruin_core} leaks={ruin_leaks}"
    );
    let ruin_pf = Prefab::new([64, 64, 64], ruin_vox, None);
    check_breach(
        &ruin_pf,
        [0; 3],
        [22, 20, 20],
        1,
        &ruins_t,
        &[r_rows.stone],
        r_rows.rubble_core,
        "ruins",
    );
}

/// Plan 0194 Phase 2: full above-ground `Fortress::Hall` and `Fortress::Crusader` scan
/// confirms `0` exposed `RUBBLE_CORE` voxels adjacent to air, water or stained glass.
#[test]
fn interior_anatomy_castle_exterior_zero_leaks() {
    let is_open = |i: u8| {
        i == 0 || i == castle::EXPLICIT_AIR || i == castle::WATER || castle::GLASSES.contains(&i)
    };
    for (fortress, lo, hi, z_lo, z_hi) in [
        (castle::Fortress::Hall, [0, 0, 0], [600, 600, 450], 0, 450),
        (
            castle::Fortress::Crusader,
            [-186, -186, 0],
            [786, 786, 200],
            0,
            199,
        ),
        (
            castle::Fortress::Crusader,
            [120, 180, 100],
            [220, 420, 368],
            100,
            368,
        ),
    ] {
        let sz = [0, 1, 2].map(|k| (hi[k] - lo[k]) as usize);
        let at = |p: [i32; 3]| {
            let [x, y, z] = [0, 1, 2].map(|k| (p[k] - lo[k]) as usize);
            x + sz[0] * (y + sz[1] * z)
        };
        let mut grid = vec![0u8; sz[0] * sz[1] * sz[2]];
        let mut cores = Vec::<[i32; 3]>::new();
        let vox = castle::fortress_vox_tiles_where(fortress, 4, |t| {
            !t.dungeon() && (0..3).all(|k| t.lo[k] < hi[k] && t.lo[k] + t.size[k] as i32 > lo[k])
        });
        for p in vox.placements() {
            let m = &vox.models[p.model];
            let o = p.min_corner(m.size).0;
            for &[vx, vy, vz, idx] in &m.voxels {
                let q = [
                    o[0] + i32::from(vx),
                    o[1] + i32::from(vy),
                    o[2] + i32::from(vz),
                ];
                if (0..3).all(|k| (lo[k]..hi[k]).contains(&q[k])) {
                    grid[at(q)] = idx;
                    if idx == castle::RUBBLE_CORE {
                        cores.push(q);
                    }
                }
            }
        }
        let leaks: Vec<[i32; 3]> = cores
            .iter()
            .copied()
            .filter(|&[qx, qy, qz]| {
                qz > z_lo
                    && qz < z_hi
                    && (lo[0] + 1..hi[0] - 1).contains(&qx)
                    && (lo[1] + 1..hi[1] - 1).contains(&qy)
            })
            .filter(|&q| {
                SIX_DIRS.iter().any(|d| {
                    let n = [q[0] + d[0], q[1] + d[1], q[2] + d[2]];
                    is_open(if (0..3).all(|k| (lo[k]..hi[k]).contains(&n[k])) {
                        grid[at(n)]
                    } else {
                        0
                    })
                })
            })
            .collect();
        assert!(
            cores.len() > 1_000 && leaks.is_empty(),
            "{fortress:?} [{lo:?}..{hi:?}] core={} leaks={} sample={:?}",
            cores.len(),
            leaks.len(),
            &leaks[..leaks.len().min(12)]
        );
    }
}
