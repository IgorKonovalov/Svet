//! `--castle`: the generated castle goes through the `.vox` writer, the parser, the palette
//! map and `StampedSource` over the hall, and the world it makes holds the castle's parts.

use flythrough::castle::{self, IRON, ORIGIN, RUBBLE_CORE, STONE, TORCH, TRIM};
use flythrough::cave::{HallSource, ROCK};
use svet_world::{
    AIR, ChunkCoord, MaterialId, StampedSource, VoxelCoord, WorldSource, layout::BRICK_VOXELS,
    layout::Chunk,
};

/// The castle's models: one per stage of each tile that holds a voxel of it (the corona's
/// chain puts fittings in an upper tile).
const PLACEMENTS: usize = 66;

/// The castle's source the way `--castle` builds it: generated, encoded, parsed, mapped.
fn source(file: &svet_assets::VoxFile) -> StampedSource<HallSource> {
    let bytes = svet_assets::encode(file);
    let parsed = svet_assets::VoxFile::parse(&bytes).expect("the castle parses");
    assert_eq!(&parsed, file, "the castle round-trips through its bytes");
    flythrough::hall_castle_source(
        1,
        castle::castle_prefabs(&parsed).expect("every index is mapped"),
    )
}

/// The material at world voxel `p`, from the chunk holding it.
fn at(src: &impl WorldSource, p: [i32; 3]) -> MaterialId {
    let p = VoxelCoord(p);
    let mut c = Chunk::default();
    src.chunk(p.chunk(), &mut c);
    c.brick(p.brick_slot()).get(p.index_in_brick())
}

/// World voxel of castle-local `(u, v, w)`.
fn world(l: [i32; 3]) -> [i32; 3] {
    [0, 1, 2].map(|k| ORIGIN[k] + l[k])
}

/// The chunks the castle's box meets: x 2..=11, y -5..=5, z -2..=6.
fn castle_chunks() -> Vec<ChunkCoord> {
    let mut out = Vec::new();
    for z in -2..=6 {
        for y in -5..=5 {
            for x in 2..=11 {
                out.push(ChunkCoord([x, y, z]));
            }
        }
    }
    out
}

/// Voxels of `a` and `b` over `chunks`, counted in one pass.
fn count_pair(
    src: &impl WorldSource,
    chunks: &[ChunkCoord],
    a: MaterialId,
    b: MaterialId,
) -> (u64, u64) {
    let (mut na, mut nb) = (0, 0);
    for &coord in chunks {
        let mut c = Chunk::default();
        src.chunk(coord, &mut c);
        for brick in c.bricks() {
            for i in 0..BRICK_VOXELS {
                let m = brick.get(i);
                if m == a {
                    na += 1;
                } else if m == b {
                    nb += 1;
                }
            }
        }
    }
    (na, nb)
}

#[test]
fn the_castle_encodes_to_the_same_bytes_on_any_thread_count() {
    let a = svet_assets::encode(&castle::castle_vox_on(1));
    let b = svet_assets::encode(&castle::castle_vox_on(4));
    assert_eq!(a.len(), b.len());
    assert!(a == b, "the castle's bytes depend on the thread count");
    assert_eq!(svet_assets::encode(&castle::castle_vox_on(4)), b);
}

#[test]
fn the_tiles_cover_the_box_in_27_models_of_at_most_256() {
    let t = castle::tiles();
    assert_eq!(t.len(), 27);
    assert!(t.iter().all(|t| t.size.iter().all(|&s| s <= 256)));
    let total: usize = t.iter().map(castle::Tile::len).sum();
    assert_eq!(total, 600 * 600 * 550);
    assert!(t.iter().all(|t| t.len() % 64 == 0));
    assert_eq!(t.iter().filter(|t| t.dungeon()).count(), 9);
}

/// The hall's gate shot is the cave's spawn pocket.
#[test]
fn the_hall_gate_is_the_cave_spawn() {
    assert_eq!(
        castle::Site::HALL.gate_eye,
        flythrough::cave::UNBOUNDED_SPAWN.0
    );
}

/// The gate, the wall beside it (outer/inner dressed ashlar faces over the Plan 0194 rubble
/// core), the spawn's air and the rock under the floor, and every stone and rubble-core voxel
/// the generator lists land in the world with matching counts.
#[test]
#[ignore = "soak"]
fn the_castle_stands_in_the_hall_with_its_gate_facing_the_spawn() {
    let file = castle::castle_vox();
    let src = source(&file);
    let stone = castle::material(STONE);
    let rubble = castle::material(RUBBLE_CORE);
    // The gate arch's centre: 10 voxels into the wall, 3 m up.
    assert_eq!(at(&src, [132 + 60 + 10, 32, 12 + 30]), AIR);
    assert_eq!(world([70, 300, 30]), [202, 32, 42]);
    // The curtain wall 120 voxels to the side of the gate, clear of its towers (Plan 0194:
    // 2-voxel dressed ashlar faces at u = 60..62 and u = 78..80 over interior rubble core).
    assert_eq!(at(&src, world([60, 420, 30])), stone, "outer ashlar face");
    assert_eq!(at(&src, [202, 152, 42]), rubble, "interior rubble core");
    assert_eq!(at(&src, world([79, 420, 30])), stone, "inner ashlar face");
    assert_eq!(at(&src, [32, 32, 32]), AIR, "the spawn");
    assert_eq!(at(&src, [32, 32, 0]), ROCK, "under the hall floor");
    // A torch on each side of the arch.
    for v in castle::GATE_TORCH_V {
        assert_eq!(at(&src, world([44, v + 1, 41])), castle::material(TORCH));
    }
    let counts = castle::index_counts(&file);
    let listed_stone = counts[usize::from(STONE)];
    let listed_rubble = counts[usize::from(RUBBLE_CORE)];
    assert!(listed_stone > 0);
    assert!(listed_rubble > 0);
    assert_eq!(
        count_pair(&src, &castle_chunks(), stone, rubble),
        (listed_stone, listed_rubble)
    );
}

/// `--source outdoor --castle` at seed 1 (Plan 0120 Phases 1 and 6, the crusader fortress),
/// built from the tiles that meet the outer gate's threshold and the nave's centre column
/// only: the hill under every column of the fortress's box is no lower than the box's bottom
/// (the fill and the glacis meet it); under the threshold is the castle's stone row and over
/// it air; the nave's centre column is air from the floor to the vault's underside,
/// which is stone or trim; and a column 32 voxels outside the cleared box is the plain hills'
/// voxel for voxel.
#[test]
fn the_castle_stands_on_the_hill() {
    use flythrough::outdoor::OutdoorSource;
    let hills = OutdoorSource::new(1);
    let site = castle::Site::hills(|x, y| hills.height(x, y));
    let floor = site.origin[2];
    let (lo, hi) = (site.fortress.box_lo(), site.fortress.box_hi());
    for v in lo[1]..hi[1] {
        for u in lo[0]..hi[0] {
            let [x, y, _] = site.world([u, v, 0]);
            let h = hills.height(x, y);
            assert!(
                h >= floor - 100,
                "({u}, {v}): the hill at {h}, the floor at {floor}"
            );
        }
    }
    let (gu, gv) = (castle::OUTER[0], castle::GATE[1]);
    let [nu, nv] = castle::NAVE_CENTER;
    let vault = castle::vault_underside(nu, nv);
    let gate = site.tiles_meeting(site.world([gu, gv, -1]), site.world([gu + 1, gv + 1, 1]));
    let nave = site.tiles_meeting(
        site.world([nu, nv, 0]),
        site.world([nu + 1, nv + 1, vault + 1]),
    );
    let file = castle::fortress_vox_where(site.fortress, 4, |t| gate(t) || nave(t));
    let table = flythrough::outdoor_castle_materials();
    let stone = castle::stone_row(&table).expect("the castle's rows");
    let placements = castle::castle_prefabs_on(&file, &site, stone).expect("every index is mapped");
    let src = flythrough::castle_stamped(hills, &site, stone, placements);
    assert_eq!(castle::material_from(stone, STONE), stone);
    assert_eq!(
        at(&src, site.world([gu, gv, -1])),
        stone,
        "under the threshold"
    );
    assert_eq!(at(&src, site.world([gu, gv, 0])), AIR, "over the threshold");
    assert_eq!(at(&src, site.gate_eye), AIR, "the gate shot's eye");
    let [x, y, _] = site.world([nu, nv, 0]);
    let mut col = vec![0; vault as usize + 1];
    src.column([x, y], floor..floor + vault + 1, &mut col);
    assert!(col[..vault as usize].iter().all(|&m| m == AIR), "{col:?}");
    let top = col[vault as usize];
    let trim = castle::material_from(stone, TRIM);
    assert!(top == stone || top == trim, "the vault's underside: {top}");
    let ([x, _, _], _) = site.clear_box();
    let (x, y) = (x - 32, site.world([gu, gv, 0])[1]);
    let z = floor - 200..floor + 500;
    let (mut stamped, mut plain) = (vec![0; 700], vec![0; 700]);
    src.column([x, y], z.clone(), &mut stamped);
    hills.column([x, y], z, &mut plain);
    assert!(stamped == plain, "the column outside the box");
}

/// The cave's castle fits its hall (Plan 0120 Phase 6): the hall site's box over the floor
/// lies inside the hall's air before its noise on every axis, its box under the floor inside
/// the rock plinth, and no part of the hall's list comes from the crusader fortress's file.
#[test]
fn the_cave_castle_fits_the_hall() {
    use flythrough::cave::{HALL_HI, HALL_LO, PLINTH_BOTTOM};
    let site = castle::Site::HALL;
    assert_eq!(site.fortress, castle::Fortress::Hall);
    let (lo, hi) = (site.fortress.box_lo(), site.fortress.box_hi());
    let (a, b) = (site.world([lo[0], lo[1], 0]), site.world(hi));
    for k in 0..3 {
        assert!(
            HALL_LO[k] <= a[k] && b[k] <= HALL_HI[k],
            "axis {k}: {a:?}..{b:?}"
        );
    }
    assert!(site.world(lo)[2] >= PLINTH_BOTTOM, "the dungeon's bottom");
    assert_eq!(site.world([0, 0, 0])[2], HALL_LO[2], "the floor");
    let files = castle::part_files(castle::Fortress::Hall);
    assert!(
        files.iter().all(|f| !f.ends_with("fortress.rs")),
        "{files:?}"
    );
    let crusader = castle::part_files(castle::Fortress::Crusader);
    assert!(
        crusader.iter().any(|f| f.ends_with("fortress.rs")),
        "{crusader:?}"
    );
}

/// Every `.rs` source under `apps/castle/src/` is integer only.
#[test]
fn the_castle_generator_holds_no_floating_point() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../castle/src");
    let mut count = 0usize;
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).expect("apps/castle/src") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                count += 1;
                let src = std::fs::read_to_string(&path).expect("castle source");
                for t in ["f32", "f64", "mul_add"] {
                    assert!(!src.contains(t), "{} names {t}", path.display());
                }
            }
        }
    }
    assert!(
        count >= 8,
        "expected castle sources under apps/castle/src/, read {count}"
    );
}

/// Voxel probes of every part: the nave, its vault's rib, the rose window's glass, a cell's
/// bars, the stair, the crypt, the rock around the dungeon and the gate's torches; and the
/// kept prefabs' sizes and bytes.
#[test]
#[ignore = "soak"]
fn the_whole_castle_holds_its_parts() {
    let file = castle::castle_vox();
    let placements = castle::castle_prefabs(&file).expect("every index is mapped");
    // Each kept prefab has its tile's size.
    let sizes: Vec<usize> = file
        .models
        .iter()
        .map(|m| m.size.iter().map(|&s| s as usize).product())
        .collect();
    let lens: Vec<usize> = placements.iter().map(|(p, _, _)| p.len()).collect();
    assert_eq!(lens, sizes);
    let bytes = castle::prefab_bytes(placements.iter().map(|(p, _, _)| &**p));
    let dense = castle::dense_prefab_bytes(placements.iter().map(|(p, _, _)| &**p));
    let want: u64 = sizes
        .iter()
        .map(|&n| 2 * n as u64 + 8 * (n as u64).div_ceil(64))
        .sum();
    assert_eq!(dense, want);
    assert!(bytes < dense, "{bytes} B in bricks against {dense} dense");
    println!(
        "castle: {} models over the 27 tiles, {bytes} prefab bytes ({dense} dense)",
        file.models.len()
    );
    // Each model is a stage of one tile, cropped to its voxels: within a tile's 256 an axis.
    assert!(file.models.iter().all(|m| m.size.iter().all(|&s| s <= 256)));
    let src = flythrough::hall_castle_source(1, placements);
    let m = castle::material;
    let probe = |l: [i32; 3]| at(&src, world(l));
    assert_eq!(probe([230, 300, 100]), AIR, "the nave under the vault");
    let rib = castle::vault_underside(190, 300);
    assert_eq!(
        probe([190, 300, rib]),
        m(TRIM),
        "a transverse rib's crown over the nave's axis"
    );
    assert_eq!(probe([190, 300, rib - 1]), AIR, "under the rib");
    assert_eq!(
        probe([142, 310, 178]),
        m(castle::GLASS_RED),
        "the west rose's inner ring, an odd sixteenth: red"
    );
    assert_eq!(probe([350, 300, 404]), AIR, "the lantern's oculus");
    assert_eq!(
        probe([350, 270, 404]),
        m(STONE),
        "the lantern's roof by the oculus"
    );
    assert_eq!(probe([246, 437, -90]), m(IRON), "a cell's bar");
    assert_eq!(probe([247, 437, -90]), AIR, "between two bars");
    assert_eq!(probe([200, 450, -50]), AIR, "the stair's axis");
    assert_eq!(probe([185, 448, -50]), m(STONE), "a step beside it");
    assert_eq!(probe([345, 285, -80]), AIR, "the crypt's central bays");
    assert_eq!(
        probe([360, 300, -80]),
        m(STONE),
        "the crypt's middle pillar"
    );
    assert_eq!(
        probe([161, 450, -50]),
        ROCK,
        "10 voxels outside the stair's lining"
    );
    for v in castle::GATE_TORCH_V {
        assert_eq!(probe([44, v + 1, 41]), m(TORCH));
    }
}

/// Every shot of the hall's castle has its eye in air with at least 10 voxels of air along
/// each axis both ways.
#[test]
#[ignore = "soak"]
fn every_shot_has_room_around_its_eye() {
    let file = castle::castle_vox();
    let src = flythrough::hall_castle_source(1, castle::castle_prefabs(&file).unwrap());
    for shot in castle::CastleShot::ALL
        .into_iter()
        .filter(|s| s.on(castle::Fortress::Hall))
    {
        let (eye, _, _) = shot.pose();
        assert_eq!(at(&src, eye), AIR, "{shot:?}");
        for k in 0..3 {
            for d in (-10..=10).filter(|&d| d != 0) {
                let mut p = eye;
                p[k] += d;
                assert_eq!(at(&src, p), AIR, "{shot:?} at {p:?}");
            }
        }
    }
    assert_eq!(
        castle::CastleShot::Gate.pose().0,
        [32, 32, 32],
        "the gate is the spawn"
    );
}

/// Plan 0083 Phase 6 done-when 7: the castle's scene loaded under the castle's map (index 8,
/// the dungeon's written air, as air: `castle::dungeon_map`) gives the placements whose
/// prefabs, corners and turns are the ones `--castle`'s hall stamps, in order; the structures
/// library's castle map against `--castle`'s table is that map with the plinth written as
/// stone (`castle::dungeon_map_on` at a site that writes it); a castle entry before its build
/// is grey and reads `castle: building`.
#[test]
fn the_castle_loads_through_the_scene() {
    let file = castle::castle_vox();
    // The two mappings of the castle's models side by side: each is seconds in a test build.
    let (scene, hall) = std::thread::scope(|s| {
        let scene = s.spawn(|| {
            svet_assets::VoxScene::load(
                &file,
                &castle::dungeon_map(),
                svet_assets::SceneOptions::default(),
            )
        });
        let hall = castle::castle_prefabs(&file).expect("mapped");
        (scene.join().unwrap().expect("the castle loads"), hall)
    });
    // One model per stage of each tile that holds it: the plinth and the dungeon's walls under
    // all 9 dungeon tiles, and each stage above the floor in each tile that holds it.
    assert_eq!(scene.placements.len(), PLACEMENTS);
    assert_eq!(hall.len(), PLACEMENTS);
    // The layers read back by name: the stages, in stage order, each holding the placements of
    // the models the writer put on it.
    let names: Vec<&str> = scene.layers.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, castle::Stage::ALL.map(castle::Stage::name));
    let stages = castle::model_stages(&file);
    for (stage, (_, held)) in castle::Stage::ALL.into_iter().zip(&scene.layers) {
        let want: Vec<usize> = (0..stages.len())
            .filter(|&k| stages[k] == Some(stage))
            .collect();
        assert_eq!(held, &want, "{stage:?}");
    }
    for (&(i, o, r), (p, at, rot)) in scene.placements.iter().zip(&hall) {
        assert_eq!(scene.prefabs[i].id(), p.id());
        assert_eq!([0, 1, 2].map(|k| o.0[k] + ORIGIN[k]), at.0);
        assert_eq!(r, *rot);
    }
    let table = flythrough::castle_materials(&flythrough::cave_materials());
    let map = flythrough::structures::castle_map(&table).expect("the castle's rows");
    // A placed castle stands on its own plinth: the map of a site that writes it.
    let dungeon = castle::dungeon_map_on(&castle::Site::hills(|_, _| 0), castle::MATERIAL_BASE);
    for i in 0..=255u8 {
        assert_eq!(map.get(i), dungeon.get(i), "index {i}");
    }

    let base = flythrough::entities::library::with_entity_materials(&flythrough::cave_materials());
    let dir = std::path::Path::new(flythrough::structures::LIBRARY);
    let mut table = base.clone();
    flythrough::structures::add_library_rows(dir, None, &mut table);
    let mut m = flythrough::hud::Modes::new(svet_render::settings::Lighting::default(), 0.0);
    m.structures = flythrough::structures::Library::load(dir, &table, &base);
    let j = m.structures.entries.len() - 1;
    let mut row = String::new();
    flythrough::structures::words::write_item(&m, j, &mut row, 60);
    assert_eq!(row, "castle: building");
    assert!(flythrough::structures::words::gray(&m, j));
}

/// Plan 0160 Phase 3: `--source outdoor --castle` on seed 1 raises `Site::clear_box`'s ceiling
/// past the tallest rim hill + giant tree and excludes overhanging `ForestSurface` trees across
/// every layer, leaving zero floating bark or leaf voxels above or straddling `Site::clear_box`
/// at both `Sparse` and `Forest` densities.
#[test]
fn outdoor_castle_has_zero_floating_canopy_over_clear_box() {
    use flythrough::outdoor::{BARK, BARK_RED, OutdoorSource, is_leaf};
    use flythrough::trees::{ForestSource, TreeDensity, Woods};

    let hills = OutdoorSource::new(1);
    let site = castle::Site::hills(|x, y| hills.height(x, y));
    let (clo, chi) = site.clear_box();
    // Ceiling cleared at least 900 voxels above the castle floor (tallest rim hill ~+98 +
    // giant tree ~575 = ~673).
    assert!(
        chi[2] - site.origin[2] >= 900,
        "clear_box ceiling {} too low above floor {}",
        chi[2],
        site.origin[2]
    );

    let exclude = ([clo[0], clo[1]], [chi[0], chi[1]]);
    let built = flythrough::trees::grown::build_classes(1, 4, true);
    for density in [TreeDensity::Sparse, TreeDensity::Forest] {
        let forest = ForestSource::woods_built_excluding(
            hills,
            density,
            Woods::Sizes,
            built.clone(),
            Vec::new(),
            Some(exclude),
        );
        let plants = forest
            .planted()
            .plants([clo[0] - 256, clo[1] - 256], [chi[0] + 256, chi[1] + 256]);
        assert!(
            !plants.is_empty(),
            "{density:?}: surrounding hills outside the castle margin must still hold trees"
        );
        for plant in &plants {
            let (_, plo, phi) = forest.planted().placed(plant);
            let overlaps_xy =
                plo[0] <= chi[0] && phi[0] >= clo[0] && plo[1] <= chi[1] && phi[1] >= clo[1];
            assert!(
                !overlaps_xy,
                "{density:?}: plant {:?} box {plo:?}..={phi:?} overlaps castle clear_box xy {:?}..={:?}",
                plant.at.0, exclude.0, exclude.1
            );
        }

        // Verify the cleared-plus-stamped source directly above the clear box rim (`w = 600..960`)
        // holds zero bark or leaf voxels.
        let table = flythrough::outdoor_castle_materials();
        let stone = castle::stone_row(&table).expect("castle stone row");
        let src = flythrough::castle_stamped(forest, &site, stone, Vec::new());
        let z_lo = (site.origin[2] + 600).div_euclid(64);
        let z_hi = (chi[2] + 64).div_euclid(64);
        let x_edge = clo[0].div_euclid(64);
        let y_mid = ((clo[1] + chi[1]) / 2).div_euclid(64);
        for cz in z_lo..=z_hi {
            for cx in [x_edge, x_edge + 1, chi[0].div_euclid(64)] {
                let mut ch = Chunk::default();
                src.chunk(ChunkCoord([cx, y_mid, cz]), &mut ch);
                for (slot, b) in ch.bricks().iter().enumerate() {
                    let bmin = [0, 1, 2].map(|k| {
                        [cx, y_mid, cz][k] * 64 + svet_world::layout::brick_of_slot(slot)[k] * 8
                    });
                    for i in 0..BRICK_VOXELS {
                        let m = b.get(i);
                        if m == BARK || m == BARK_RED || is_leaf(m) {
                            let x = bmin[0] + (i as i32 & 7);
                            let y = bmin[1] + ((i as i32 >> 3) & 7);
                            let z = bmin[2] + (i as i32 >> 6);
                            assert!(
                                !(clo[0]..=chi[0]).contains(&x) || !(clo[1]..=chi[1]).contains(&y),
                                "{density:?}: floating tree voxel mat {m} at ({x}, {y}, {z}) over clear_box"
                            );
                        }
                    }
                }
            }
        }
    }
}
