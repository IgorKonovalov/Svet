//! Phase 2 verification of Notre-Dame bespoke `.vox` sculptures, `16` verdigris-copper
//! *flèche* apostles/evangelists, chimera gallery gargoyles, Cavaillé-Coll Grand Organ,
//! choir stalls, high altar *Pietà*, and candlelit chandeliers/votives (`ADR-0132`,
//! `Plan 0179 Phase 2`).

use std::collections::BTreeSet;
use std::sync::Arc;

use notre_dame::{
    NotreDameSource, RAW_PREFAB_ASSETS, materials,
    plan::{APSE_CY, CROSSING_MID_X},
    shot,
};
use svet_assets::VoxFile;
use svet_world::{AIR, MAX_MATERIALS, Prefab, Rot, VoxelCoord};

fn unique_ptrs(placements: &[(Arc<Prefab>, VoxelCoord, Rot)]) -> usize {
    let set: BTreeSet<usize> = placements
        .iter()
        .map(|(p, _, _)| Arc::as_ptr(p) as usize)
        .collect();
    set.len()
}

#[test]
fn vox_prefabs_under_5_mib_shared_arc_reuse_under_16_mib_ram_and_shots_in_air() {
    // 1. Committed `.vox` assets total strictly `< 5 MiB` and every file parses cleanly.
    let mut total_vox_bytes = 0usize;
    for (name, bytes) in RAW_PREFAB_ASSETS {
        assert!(!bytes.is_empty(), "prefab asset `{name}` must not be empty");
        let parsed = VoxFile::parse(bytes)
            .unwrap_or_else(|e| panic!("prefab asset `{name}` failed VoxFile::parse: {e}"));
        assert!(
            !parsed.models.is_empty() && !parsed.models[0].voxels.is_empty(),
            "prefab asset `{name}` has no voxels"
        );
        total_vox_bytes += bytes.len();
    }
    assert!(
        total_vox_bytes < 5 * 1024 * 1024,
        "total committed .vox prefab bytes ({total_vox_bytes} B) exceeded 5 MiB budget"
    );

    // 2. Material table stays `<= 238` (`<= 256`, `<= MAX_MATERIALS`).
    let table = materials();
    assert!(
        table.len() <= 238 && table.len() <= MAX_MATERIALS,
        "material count {} exceeds Plan 0224 238-row ceiling",
        table.len()
    );

    // 3. Shared `Arc<Prefab>` reuse across repeated sculptures & furnishings + `< 16 MiB` RAM.
    let src = NotreDameSource::standalone(1);
    let m = src.sculpture_manifest();

    assert_eq!(m.portal_tympana.len(), 3);
    assert_eq!(unique_ptrs(&m.portal_tympana), 2);

    assert_eq!(m.gallery_of_kings.len(), 28);
    assert_eq!(
        unique_ptrs(&m.gallery_of_kings),
        2,
        "28 Galerie des Rois statues must reuse shared Arc<Prefab>s"
    );

    assert_eq!(m.fleche_apostles.len(), 16);
    assert_eq!(
        unique_ptrs(&m.fleche_apostles),
        2,
        "16 fleche apostles/evangelists must reuse shared Arc<Prefab>s"
    );

    assert_eq!(m.chimeras.len(), 14);
    assert_eq!(
        unique_ptrs(&m.chimeras),
        2,
        "14 Chimera Gallery gargoyles/stryx must reuse shared Arc<Prefab>s"
    );

    assert_eq!(m.organ.len(), 1);
    assert_eq!(m.choir_stalls.len(), 10);
    assert_eq!(
        unique_ptrs(&m.choir_stalls),
        1,
        "10 choir stalls must share 1 Arc<Prefab> with Rot"
    );
    assert_eq!(m.high_altar.len(), 3);
    assert_eq!(
        unique_ptrs(&m.high_altar),
        2,
        "High Altar Pieta + 2 kneeling royal statues share 2 unique Arc<Prefab>s"
    );
    assert_eq!(m.chandeliers.len(), 24);
    assert_eq!(
        unique_ptrs(&m.chandeliers),
        1,
        "24 side-arcade candlelit chandeliers must share 1 Arc<Prefab>"
    );
    assert_eq!(m.votives.len(), 6);
    assert_eq!(
        unique_ptrs(&m.votives),
        1,
        "6 votive stands must share 1 Arc<Prefab>"
    );
    assert_eq!(m.pulpit.len(), 1);
    assert_eq!(m.crossing_altar.len(), 1);
    assert_eq!(m.pillar_statues.len(), 2);
    assert_eq!(m.charlemagne.len(), 1);

    let runtime_ram = m.library.total_ram_bytes();
    println!(
        "notre-dame budgets: rows={}/238 (<=256), total_vox_bytes={total_vox_bytes} B (<5 MiB), prefab_ram={runtime_ram} B (<16 MiB)",
        table.len()
    );
    assert!(
        runtime_ram > 0 && runtime_ram < 16 * 1024 * 1024,
        "runtime Prefab RAM ({runtime_ram} B) must be < 16 MiB"
    );

    // 4. Phase 2 & 3 shots (`organ`, `chimeras`, `chimera-roof`, `colonnade`, `east-apse`, `choir`) resolve in AIR.
    for name in [
        "organ",
        "chimeras",
        "chimera-roof",
        "colonnade",
        "east-apse",
        "choir",
    ] {
        let s = shot(name).unwrap_or_else(|| panic!("missing shot `{name}`"));
        assert_eq!(
            src.material(s.eye),
            AIR,
            "shot `{name}` eye {:?} sits inside solid voxel",
            s.eye
        );
    }
}

#[test]
fn fleche_16_statues_carry_metallic_verdigris_and_choir_candles_emit_warm_light() {
    let table = materials();
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;
    let m = src.sculpture_manifest();

    // 1. Verdigris rows are genuine metallic conductors (`metallic >= 0.80`), and all `16`
    // *fleche* apostle/evangelist placements stamp verdigris-copper voxels in world space.
    let verd = table.get(rows.verdigris).expect("nd-verdigris row");
    let verd_dark = table
        .get(rows.verdigris_dark)
        .expect("nd-verdigris-dark row");
    assert!(
        verd.metallic >= 0.80 && verd_dark.metallic >= 0.80,
        "verdigris rows must be metallic (got {}, {})",
        verd.metallic,
        verd_dark.metallic
    );
    for (idx, (prefab, origin, rot)) in m.fleche_apostles.iter().enumerate() {
        let sz = rot.apply_size(prefab.size());
        let mut verd_hits = 0usize;
        for dz in (0..sz[2] as i32).step_by(2) {
            for dy in (0..sz[1] as i32).step_by(2) {
                for dx in (0..sz[0] as i32).step_by(2) {
                    let mat = src.material([origin.0[0] + dx, origin.0[1] + dy, origin.0[2] + dz]);
                    if mat == rows.verdigris || mat == rows.verdigris_dark {
                        verd_hits += 1;
                    }
                }
            }
        }
        assert!(
            verd_hits >= 20,
            "fleche statue #{idx} at {:?} missing metallic verdigris voxels (hits={verd_hits})",
            origin.0
        );
        // Verify statue stands on the crossing spire pedestal zone around (1416, 0).
        assert!((origin.0[0] - CROSSING_MID_X).abs() < 80);
    }

    // 2. Cavaille-Coll organ carries metallic tin-lead show pipes and sits below the West Rose.
    let pipe_row = table.get(rows.organ_pipe).expect("nd-organ-pipe row");
    assert!(pipe_row.metallic >= 0.90);
    let mut organ_pipes = 0usize;
    for y in (-100..=100).step_by(4) {
        for z in (260..370).step_by(4) {
            for x in (80..100).step_by(2) {
                if src.material([x, y, z]) == rows.organ_pipe {
                    organ_pipes += 1;
                }
            }
        }
    }
    assert!(
        organ_pipes >= 20,
        "Cavaille-Coll organ missing metallic show pipes (hits={organ_pipes})"
    );

    // 3. Emissive wax-flame rows (`nd-candle-flame`) have warm golden emission (`R > G > B > 0`)
    // and illuminate the Choir via suspended chandeliers, votive racks and High Altar candles.
    let flame = table.get(rows.candle_flame).expect("nd-candle-flame row");
    assert!(
        flame.emission[0] > 8.0
            && flame.emission[0] > flame.emission[1]
            && flame.emission[1] > flame.emission[2]
            && flame.emission[2] > 0.0,
        "nd-candle-flame must emit warm golden light (got {:?})",
        flame.emission
    );

    let count_flames = |placements: &[(Arc<Prefab>, VoxelCoord, Rot)]| -> usize {
        let mut flames = 0usize;
        for (prefab, origin, rot) in placements {
            let sz = rot.apply_size(prefab.size());
            for dz in 0..sz[2] as i32 {
                for dy in 0..sz[1] as i32 {
                    for dx in 0..sz[0] as i32 {
                        if src.material([origin.0[0] + dx, origin.0[1] + dy, origin.0[2] + dz])
                            == rows.candle_flame
                        {
                            flames += 1;
                        }
                    }
                }
            }
        }
        flames
    };

    let chandelier_flames = count_flames(&m.chandeliers);
    let votive_flames = count_flames(&m.votives);
    let altar_flames = count_flames(&m.high_altar);
    assert!(
        chandelier_flames >= 96,
        "12 chandeliers should carry >= 96 candle flame voxels (got {chandelier_flames})"
    );
    assert!(
        votive_flames >= 36,
        "6 votive stands should carry >= 36 candle flame voxels (got {votive_flames})"
    );
    assert!(
        altar_flames >= 12,
        "High Altar candlesticks should carry >= 12 candle flame voxels (got {altar_flames})"
    );

    // Verify white marble Pieta and carved oak choir stalls stand inside the Choir/Apse sanctuary.
    let mut marble_hits = 0usize;
    for x in (2140..2204).step_by(4) {
        for y in (APSE_CY - 40..=APSE_CY + 40).step_by(4) {
            for z in (12..68).step_by(4) {
                if src.material([x, y, z]) == rows.marble {
                    marble_hits += 1;
                }
            }
        }
    }
    assert!(
        marble_hits >= 40,
        "High Altar & marble Pieta missing in Apse sanctuary (hits={marble_hits})"
    );
}

/// Plan 0222 Phase 2 Done-when (b) and (c):
/// - Top SE *flèche* Apostle (`(sx, sy) = (1, -1)`, `z = 938`, St. Thomas) is rotated `180 deg`
///   inward relative to the two lower SE Apostles (`z = 914` and `z = 890`).
/// - *Le Stryge* stands on a moulded foliate stone pedestal at the North Tower gallery corner,
///   framed in the forward view of `--shot chimera-roof` standing in `AIR`.
#[test]
fn st_thomas_turns_180_deg_toward_fleche_and_le_stryge_stands_on_north_tower_pedestal() {
    use notre_dame::facade::{CHIMERA_EAST_OVERLOOK_YS, CHIMERA_PEDESTAL_TOP_Z};
    use notre_dame::sculptures::{rot_90, rot_180, rot_270};

    let src = NotreDameSource::standalone(1);
    let rows = src.rows;
    let m = src.sculpture_manifest();

    // (b) Locate the 3 SE-ridge Apostles (`x > CROSSING_MID_X, y < 0`, `z in {938, 914, 890}`)
    // and the top NW-ridge Apostle (`x < CROSSING_MID_X, y > 0, z = 938`, facing NW).
    let find_se_apostle = |target_z: i32| {
        m.fleche_apostles
            .iter()
            .find(|(_, o, _)| o.0[0] > CROSSING_MID_X && o.0[1] < 0 && o.0[2] == target_z)
            .unwrap_or_else(|| panic!("missing SE apostle at z={target_z}"))
    };
    let (_, st_origin, st_rot) = find_se_apostle(938);
    let (_, _mid_origin, mid_rot) = find_se_apostle(914);
    let (_, _low_origin, low_rot) = find_se_apostle(890);
    let (_, nw_origin, nw_rot) = m
        .fleche_apostles
        .iter()
        .find(|(_, o, _)| o.0[0] < CROSSING_MID_X && o.0[1] > 0 && o.0[2] == 938)
        .expect("missing top NW apostle at z=938");

    assert_eq!(*mid_rot, rot_270(), "middle SE apostle faces outward SE");
    assert_eq!(*low_rot, rot_270(), "lower SE apostle faces outward SE");
    assert_eq!(*nw_rot, rot_90(), "top NW apostle faces outward NW");
    assert_eq!(
        *st_rot,
        rot_90(),
        "top SE apostle (St. Thomas) must turn 180 deg inward (NW) toward the fleche"
    );

    // Above all lower apostles and lead ridges (`z in 962..984`, `dz in 24..46`), verify in
    // evaluated 5 cm world voxels that St. Thomas on the SE ridge faces NW (matching `nw_origin`
    // voxel-for-voxel and differing asymmetrically from 180-deg outward SE `(15 - dx, 15 - dy)`):
    let verd_kind = |m: u16| -> u8 {
        if m == rows.verdigris {
            1
        } else if m == rows.verdigris_dark {
            2
        } else {
            0
        }
    };
    let mut nw_matches = 0usize;
    let mut outward_se_diffs = 0usize;
    for dz in 24..46 {
        for dy in 0..16 {
            for dx in 0..16 {
                let st_v =
                    verd_kind(src.material([st_origin.0[0] + dx, st_origin.0[1] + dy, 938 + dz]));
                let nw_v =
                    verd_kind(src.material([nw_origin.0[0] + dx, nw_origin.0[1] + dy, 938 + dz]));
                let outward_se_v = verd_kind(src.material([
                    nw_origin.0[0] + (15 - dx),
                    nw_origin.0[1] + (15 - dy),
                    938 + dz,
                ]));
                assert_eq!(
                    st_v, nw_v,
                    "St. Thomas copper voxel must face inward NW toward spire at ({dx},{dy},{dz})"
                );
                nw_matches += 1;
                if st_v != outward_se_v {
                    outward_se_diffs += 1;
                }
            }
        }
    }
    assert!(
        nw_matches > 3000 && outward_se_diffs >= 400,
        "St. Thomas 180-deg turn must produce asymmetric front/back flip (diffs={outward_se_diffs})"
    );

    // (c) *Le Stryge* stands on a moulded foliate stone pedestal at the North Tower east gallery
    // corner (`y = 106`), framed by `--shot chimera-roof` in `AIR`.
    let stryge_y0 = CHIMERA_EAST_OVERLOOK_YS[0] - 8;
    let has_corner_stryge = m.chimeras.iter().any(|(p, o, r)| {
        Arc::ptr_eq(p, &m.library.chimera_stryx)
            && o.0 == [83, stryge_y0, CHIMERA_PEDESTAL_TOP_Z]
            && *r == rot_180()
    });
    assert!(
        has_corner_stryge,
        "Le Stryge missing at North Tower east gallery overlook corner"
    );

    // Pedestal beneath Le Stryge (`x in [84, 102), y in [100, 112), z in [942, 954)`):
    let mut trim_vox = 0usize;
    let mut patina_vox = 0usize;
    for z in 942..CHIMERA_PEDESTAL_TOP_Z {
        for y in 100..112 {
            for x in 84..102 {
                let pm = src.material([x, y, z]);
                if pm == rows.trim {
                    trim_vox += 1;
                } else if pm == rows.soffit_patina {
                    patina_vox += 1;
                }
            }
        }
    }
    assert!(
        trim_vox > 800 && patina_vox > 20,
        "moulded foliate pedestal missing beneath Le Stryge (trim={trim_vox}, patina={patina_vox})"
    );

    // Stamped Le Stryge limestone voxels sit directly above the pedestal (`z >= 954`):
    let stryge_vox = (954..986)
        .flat_map(|z| (99..113).flat_map(move |y| (84..104).map(move |x| [x, y, z])))
        .filter(|&p| rows.is_stone(src.material(p)))
        .count();
    assert!(
        stryge_vox > 400,
        "Le Stryge statue voxels missing above North Tower pedestal (got {stryge_vox})"
    );

    // `--shot chimera-roof` stands in open AIR and looks east-southeast across Le Stryge toward
    // the West Nave Gable and crossing fleche:
    let s = shot("chimera-roof").expect("chimera-roof shot exists");
    assert_eq!(src.material(s.eye), AIR);
    let view = [
        s.target[0] - s.eye[0],
        s.target[1] - s.eye[1],
        s.target[2] - s.eye[2],
    ];
    let to_stryge = [92 - s.eye[0], 106 - s.eye[1], 966 - s.eye[2]];
    let dot = i64::from(view[0]) * i64::from(to_stryge[0])
        + i64::from(view[1]) * i64::from(to_stryge[1])
        + i64::from(view[2]) * i64::from(to_stryge[2]);
    assert!(
        dot > 0,
        "--shot chimera-roof must face forward across Le Stryge"
    );
}

/// Plan 0223 Phase 2 Done-when (a) and (b):
/// - (a) Axial horizontal rays looking due west along `y in [-24, 24], z in [6, 188]` from
///   `x = 240` hit dark-oak portal *tambour* / Organ Tribune Loft masonry (`0` open `AIR`
///   tunnel to `x < 0` sky).
/// - (b) `24` chandeliers (`14` Nave + `10` Choir) hang inside the side-arcade arches
///   (`|two_dy| in [248, 288]`) with `0` chandelier voxels inside the central nave corridor
///   `|two_dy| < 210`.
#[test]
fn organ_loft_portal_tambours_and_24_side_arcade_chandeliers_clear_nave_axis() {
    use notre_dame::plan::{
        CHOIR_END_X, CHOIR_START_X, NAVE_END_X, NAVE_START_X, centerline_y, two_dy,
    };

    let src = NotreDameSource::standalone(1);
    let rows = src.rows;
    let m = src.sculpture_manifest();

    // (a) Axial horizontal rays looking due west from `x = 240` along `y in [-24, 24], z in [6, 188]`:
    let is_tambour_or_loft = |mat: u16| -> bool {
        mat == rows.choir_oak
            || mat == rows.oak_timber
            || mat == rows.oak_beam
            || mat == rows.oak_plank
            || mat == rows.organ_pipe
            || mat == rows.gilt
            || mat == rows.iron
            || rows.is_stone(mat)
    };
    let mut oak_hits = 0usize;
    let mut loft_stone_hits = 0usize;
    for z in 6..=188 {
        for y in -24..=24 {
            let mut hit = None;
            for x in (40..=240).rev() {
                let mat = src.material([x, y, z]);
                if mat != AIR {
                    hit = Some((x, mat));
                    break;
                }
            }
            let (hx, hmat) = hit.unwrap_or_else(|| {
                panic!("open AIR sky tunnel looking west along y={y}, z={z} from x=240")
            });
            assert!(
                hx >= 40 && is_tambour_or_loft(hmat),
                "west ray at (y={y}, z={z}) hit unexpected material {hmat} at x={hx}"
            );
            if hmat == rows.choir_oak || hmat == rows.oak_timber || hmat == rows.oak_beam {
                oak_hits += 1;
            } else if rows.is_stone(hmat) {
                loft_stone_hits += 1;
            }
        }
    }
    assert!(
        oak_hits >= 5_000 && loft_stone_hits >= 500,
        "west elevation must combine dark-oak tambour/balustrade ({oak_hits}) and vaulted stone organ loft ({loft_stone_hits})"
    );
    assert_eq!(src.material([30, 52, 15]), rows.gilt);
    assert_eq!(src.material([31, 52, 15]), rows.iron);
    assert_eq!(src.material([30, 52, 25]), rows.choir_oak);

    // (b) `24` chandeliers (`14` Nave + `10` Choir) inside side-arcade arches (`|two_dy| in [248, 288]`),
    // with `0` chandelier voxels in the central nave/choir corridor `|two_dy| < 210`.
    assert_eq!(m.chandeliers.len(), 24);
    assert_eq!(unique_ptrs(&m.chandeliers), 1);
    let mut nave_chandeliers = 0usize;
    let mut choir_chandeliers = 0usize;
    for (prefab, origin, rot) in &m.chandeliers {
        let sz = rot.apply_size(prefab.size());
        let cx = origin.0[0] + sz[0] as i32 / 2;
        if (NAVE_START_X..NAVE_END_X).contains(&cx) {
            nave_chandeliers += 1;
        } else if (CHOIR_START_X..CHOIR_END_X).contains(&cx) {
            choir_chandeliers += 1;
        }
        let mut solid_vox = 0usize;
        for dz in 0..sz[2] as i32 {
            for dy in 0..sz[1] as i32 {
                for dx in 0..sz[0] as i32 {
                    let p = [origin.0[0] + dx, origin.0[1] + dy, origin.0[2] + dz];
                    let mat = src.material(p);
                    if mat == rows.bronze
                        || mat == rows.gilt
                        || mat == rows.wax
                        || mat == rows.candle_flame
                    {
                        solid_vox += 1;
                        let tdy_abs = two_dy(p[0], p[1]).abs();
                        assert!(
                            (248..=288).contains(&tdy_abs),
                            "chandelier voxel at {p:?} escaped side-arcade arch band [248, 288]: |two_dy|={tdy_abs}"
                        );
                    }
                }
            }
        }
        assert!(
            solid_vox >= 800,
            "chandelier at {:?} missing bronze/gilt/candle voxels ({solid_vox})",
            origin.0
        );
    }
    assert_eq!((nave_chandeliers, choir_chandeliers), (14, 10));

    for x in (NAVE_START_X..CHOIR_END_X).step_by(7) {
        if (1276..1556).contains(&x) {
            continue;
        }
        let cy = centerline_y(x);
        for dy in (-104..=103).step_by(8) {
            let y = cy + dy;
            assert!(two_dy(x, y).abs() < 210);
            for z in (128..224).step_by(8) {
                let mat = src.material([x, y, z]);
                assert!(
                    mat != rows.bronze
                        && mat != rows.wax
                        && mat != rows.candle_flame
                        && mat != rows.gilt,
                    "chandelier voxel ({mat}) intruded into central corridor at ({x}, {y}, {z})"
                );
            }
        }
    }
}

/// Plan 0223 Phase 2 Done-when (c):
/// South-pier Lacordaire pulpit, stepped Crossing Sanctuary platform (`z = 0..18`) + bronze
/// Touret crossing altar, SE-pier *Vierge du Pilier*, SW-pier St. Denis, north/south polychrome
/// *clôture du chœur*, kneeling Louis XIII & Louis XIV beside the *Pietà*, and side-chapel
/// `nd-iron` grilles are all stamped within `< 5 MiB` `.vox` and `< 16 MiB` `Prefab` RAM.
#[test]
fn lacordaire_pulpit_crossing_sanctuary_touret_altar_choir_screen_and_chapel_grilles() {
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // (c.1) South-pier carved-oak Lacordaire pulpit (`x in [858, 894), y in [-152, -96), z in [0, 142)`):
    let mut pulpit_oak = 0usize;
    let mut pulpit_gilt = 0usize;
    for z in (0..142).step_by(2) {
        for y in (-150..-96).step_by(2) {
            for x in (860..892).step_by(2) {
                let mat = src.material([x, y, z]);
                if mat == rows.choir_oak || mat == rows.oak_timber || mat == rows.oak_plank {
                    pulpit_oak += 1;
                } else if mat == rows.gilt {
                    pulpit_gilt += 1;
                }
            }
        }
    }
    assert!(
        pulpit_oak >= 2_000 && pulpit_gilt >= 40,
        "Lacordaire pulpit missing carved oak ({pulpit_oak}) or gilt accents ({pulpit_gilt})"
    );

    // (c.2) Stepped Crossing Sanctuary platform (`z = 0..18`) + bronze Touret crossing altar:
    assert_ne!(src.material([1302, 0, 5]), AIR, "step 1 at z=5");
    assert_eq!(src.material([1302, 0, 6]), AIR, "step 1 tread air at z=6");
    assert_ne!(src.material([1314, 0, 11]), AIR, "step 2 at z=11");
    assert_eq!(src.material([1314, 0, 12]), AIR, "step 2 tread air at z=12");
    assert_ne!(
        src.material([1380, 0, 17]),
        AIR,
        "top sanctuary deck at z=17"
    );
    assert_eq!(
        src.material([1380, 0, 18]),
        AIR,
        "top sanctuary air at z=18"
    );
    assert_eq!(
        src.material([1297, 0, 5]),
        rows.marble_black,
        "black marble step nosing"
    );

    let mut touret_bronze = 0usize;
    let mut touret_gilt = 0usize;
    for z in 18..40 {
        for y in (-26..26).step_by(2) {
            for x in (1437..1467).step_by(2) {
                let mat = src.material([x, y, z]);
                if mat == rows.bronze {
                    touret_bronze += 1;
                } else if mat == rows.gilt {
                    touret_gilt += 1;
                }
            }
        }
    }
    assert!(
        touret_bronze >= 1_000 && touret_gilt >= 60,
        "Touret crossing altar missing bronze ({touret_bronze}) or gilt bas-reliefs ({touret_gilt})"
    );

    // (c.3) SE-pier Vierge du Pilier (`[1524..1540, -126..-110, 0..74)`) & SW-pier St. Denis (`[1292..1308, ...]`):
    for (label, x0) in [("Vierge du Pilier (SE)", 1524), ("St. Denis (SW)", 1292)] {
        let mut marble_vox = 0usize;
        let mut gilt_vox = 0usize;
        for z in 28..74 {
            for y in -126..-110 {
                for x in x0..x0 + 16 {
                    let mat = src.material([x, y, z]);
                    if mat == rows.marble {
                        marble_vox += 1;
                    } else if mat == rows.gilt {
                        gilt_vox += 1;
                    }
                }
            }
        }
        assert!(
            marble_vox >= 800 && gilt_vox >= 20,
            "{label} missing sculpted marble ({marble_vox}) or gilt attributes ({gilt_vox})"
        );
    }

    assert_choir_screen_royal_statues_and_chapel_grilles(&src);
}

fn assert_choir_screen_royal_statues_and_chapel_grilles(src: &NotreDameSource) {
    use notre_dame::{chapels, plan::centerline_y};
    let rows = src.rows;

    // (c.4) North and South 14th-century polychrome Choir Screen (`cloture du choeur`):
    for (side, sign) in [("North", 1), ("South", -1)] {
        let mut blue_vox = 0usize;
        let mut relief_vox = 0usize;
        let mut gilt_vox = 0usize;
        for x in 1580i32..1990 {
            if (x - 1670).abs() <= 16 || (x - 1784).abs() <= 16 || (x - 1898).abs() <= 16 {
                continue;
            }
            let cy = centerline_y(x);
            for d in 127..=138 {
                let y = cy + if sign > 0 { d } else { -d - 1 };
                for z in (22..88).step_by(2) {
                    let mat = src.material([x, y, z]);
                    if mat == rows.polychrome_blue {
                        blue_vox += 1;
                    } else if mat == rows.marble || mat == rows.velvet {
                        relief_vox += 1;
                    } else if mat == rows.gilt {
                        gilt_vox += 1;
                    }
                }
            }
        }
        assert!(
            blue_vox >= 400 && relief_vox >= 400 && gilt_vox >= 100,
            "{side} cloture du choeur missing polychrome blue ({blue_vox}), sculpted reliefs ({relief_vox}) or gilt ({gilt_vox})"
        );
    }

    // (c.5) Kneeling Louis XIII (North) & Louis XIV (South) flanking Coustou's Pieta + gilded cross:
    for (monarch, y_lo, y_hi) in [
        ("Louis XIV (South)", APSE_CY - 82, APSE_CY - 58),
        ("Louis XIII (North)", APSE_CY + 58, APSE_CY + 82),
    ] {
        let mut king_marble = 0usize;
        let mut king_gilt = 0usize;
        for z in 20..64 {
            for y in y_lo..y_hi {
                for x in 2142..2170 {
                    let mat = src.material([x, y, z]);
                    if mat == rows.marble {
                        king_marble += 1;
                    } else if mat == rows.gilt {
                        king_gilt += 1;
                    }
                }
            }
        }
        assert!(
            king_marble >= 1_500 && king_gilt >= 30,
            "{monarch} missing kneeling marble figure ({king_marble}) or gilded crown ({king_gilt})"
        );
    }
    let cross_gilt = (92..130)
        .filter(|&z| src.material([2136 + 65, APSE_CY, z]) == rows.gilt)
        .count();
    assert!(
        cross_gilt >= 30,
        "gilded sanctuary cross missing behind Coustou's Pieta ({cross_gilt})"
    );

    // (c.6) Side-chapel wrought-iron (`nd-iron`) grilles across Nave, Choir and Chevet chapels:
    for c in chapels().iter().step_by(4) {
        let [dx, dy] = c.door_center;
        let mut iron_vox = 0usize;
        for z in 64..86 {
            for oy in -6..=6 {
                for ox in -6..=6 {
                    if src.material([dx + ox, dy + oy, z]) == rows.iron {
                        iron_vox += 1;
                    }
                }
            }
        }
        assert!(
            iron_vox >= 15,
            "chapel {} ({:?}) missing wrought-iron overdoor/side grille (iron={iron_vox})",
            c.index,
            c.group
        );
    }
}

fn assert_prefab_6_face_connected(name: &str, prefab: &Prefab) {
    let [sx, sy, sz] = prefab.size().map(|v| v as usize);
    let idx = |x: usize, y: usize, z: usize| x + sx * (y + sy * z);
    let mut solid = vec![false; sx * sy * sz];
    let mut total = 0usize;
    let mut first = None;
    for z in 0..sz {
        for y in 0..sy {
            for x in 0..sx {
                if prefab
                    .get([x as i32, y as i32, z as i32])
                    .is_some_and(|m| m != AIR)
                {
                    solid[idx(x, y, z)] = true;
                    total += 1;
                    if first.is_none() {
                        first = Some([x as i32, y as i32, z as i32]);
                    }
                }
            }
        }
    }
    let start = first.unwrap_or_else(|| panic!("{name} prefab has 0 solid voxels"));
    let mut seen = vec![false; sx * sy * sz];
    let mut q = std::collections::VecDeque::new();
    seen[idx(start[0] as usize, start[1] as usize, start[2] as usize)] = true;
    q.push_back(start);
    let mut reached = 0usize;
    let dirs = [
        [-1, 0, 0],
        [1, 0, 0],
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
    ];
    while let Some([x, y, z]) = q.pop_front() {
        reached += 1;
        let mut deg = 0usize;
        for [dx, dy, dz] in dirs {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if nx >= 0
                && ny >= 0
                && nz >= 0
                && (nx as usize) < sx
                && (ny as usize) < sy
                && (nz as usize) < sz
                && solid[idx(nx as usize, ny as usize, nz as usize)]
            {
                deg += 1;
                let ni = idx(nx as usize, ny as usize, nz as usize);
                if !seen[ni] {
                    seen[ni] = true;
                    q.push_back([nx, ny, nz]);
                }
            }
        }
        assert!(
            deg >= 2,
            "{name} has a 1-voxel protrusion tip (deg6={deg}) at [{x}, {y}, {z}]"
        );
    }
    assert_eq!(
        reached,
        total,
        "{name} has {} disconnected or corner/edge-only floating voxel(s)",
        total - reached
    );
}

#[test]
fn chimera_sculptures_are_6_face_connected_and_uplights_respect_2050k_chromaticity() {
    let table = materials();
    assert_eq!(
        table.len(),
        238,
        "standalone Notre-Dame table must hold 238 <= 256 rows"
    );
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;
    let lib = &src.sculpture_manifest().library;

    // QA Fix D: 0 isolated, corner-only, edge-only or 1-voxel tips on chimera sculptures.
    assert_prefab_6_face_connected("chimera_stryx", &lib.chimera_stryx);
    assert_prefab_6_face_connected("chimera_gargoyle", &lib.chimera_gargoyle);

    // Plan 0224 Phase 3 Done-when (a): 2050 K golden-amber linear chromaticity.
    for (label, id) in [
        ("nd-candle-flame", rows.candle_flame),
        ("nd-uplight-amber", rows.uplight_amber),
    ] {
        let e = table.get(id).expect(label).emission;
        let gr = e[1] / e[0];
        let br = e[2] / e[0];
        assert!(
            (0.48..=0.60).contains(&gr) && (0.14..=0.22).contains(&br),
            "{label} emission {e:?} outside 2050 K golden-amber chromaticity (G/R={gr:.3}, B/R={br:.3})"
        );
    }
    let flood_e = table
        .get(rows.facade_flood)
        .expect("nd-facade-flood")
        .emission;
    assert!(
        flood_e[0] > 40.0
            && (0.50..=0.64).contains(&(flood_e[1] / flood_e[0]))
            && (0.16..=0.24).contains(&(flood_e[2] / flood_e[0])),
        "nd-facade-flood emission {flood_e:?} outside 2200 K Parisian floodlight band"
    );

    // Verify recessed interior `nd-uplight-amber` pucks and exterior `nd-facade-flood` troughs
    // each expose an upward `+z` air face so `bake::Store` illuminates shafts, vaults & masonry.
    for p in [
        [440, 122, 175],
        [440, 122, 238],
        [440, 122, 376],
        [440, 121, 487],
        [506, 136, 241],
        [506, 122, 433],
    ] {
        assert_eq!(src.material(p), rows.uplight_amber, "uplight at {p:?}");
        assert_eq!(
            src.material([p[0], p[1], p[2] + 1]),
            AIR,
            "uplight {p:?} buried"
        );
    }
    for p in [
        [3, notre_dame::plan::SOUTH_TOWER_Y_LO + 13, 241],
        [8, 28, 339],
        [1416, 43, 975],
        [1416, 32, 1155],
    ] {
        assert_eq!(src.material(p), rows.facade_flood, "flood at {p:?}");
        assert_eq!(
            src.material([p[0], p[1], p[2] + 1]),
            AIR,
            "flood {p:?} buried"
        );
    }
}
