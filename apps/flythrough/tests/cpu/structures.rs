//! Plan 0083 Phases 4 and 6: the structures library with no device. The library's scan and
//! rows, the chapel's files in step, and the chapel placed ahead of the spawn by `--vox`'s
//! path and as ops.

use std::collections::BTreeMap;
use std::path::PathBuf;

use flythrough::cave::CaveSource;
use flythrough::structures::{self, CHAPEL_GLASS, CHAPEL_LAMP, VoxArg};
use flythrough::{cave_materials, with_emissive_ore};
use svet_assets::{VoxFile, encode};
use svet_world::{ChunkExtent, MaterialId, VoxelCoord, World};

fn chapel_dir() -> PathBuf {
    PathBuf::from(structures::LIBRARY).join("chapel")
}

/// Phase 6 done-when 1: the scan of the committed library gives the chapel, then the castle;
/// the chapel adds the 6 referenced palette rows the README states (Plan 0191 Phase 4) and the
/// castle none (its rows come from the material file when the table has none). In a scratch
/// library a second file of the same palette adds no row, a directory without its `.vox` is a
/// note, and a file that does not parse is an entry in error with its reason.
#[test]
fn the_library_lists_every_structure() {
    let base = flythrough::entities::library::with_entity_materials(&cave_materials());
    let dir = PathBuf::from(structures::LIBRARY);
    let mut table = base.clone();
    assert_eq!(structures::add_library_rows(&dir, None, &mut table), [6]);
    for n in flythrough::materials::CASTLE_ROWS {
        assert!(table.rows().iter().any(|m| m.name == n), "{n}");
    }
    let readme = std::fs::read_to_string(dir.join("README.md")).expect("reads");
    assert!(
        readme.contains("rows +6"),
        "the README states the chapel's rows"
    );
    let lib = structures::Library::load(&dir, &table, &base);
    let names: Vec<&str> = lib.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["chapel", structures::CASTLE_NAME]);
    let rows: Vec<usize> = lib.entries.iter().map(|e| e.rows).collect();
    assert_eq!(rows, [6, 0]);
    let chapel = lib.entries[0].scene().expect("the chapel loads");
    assert_eq!((chapel.placements.len(), chapel.size()), (4, [48, 32, 40]));
    assert!(lib.entries[1].building() && lib.entries[1].error().is_none());
    assert!(lib.notes.is_empty(), "{:?}", lib.notes);

    let scratch = std::env::temp_dir().join(format!("svet-structures-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let bytes = std::fs::read(chapel_dir().join("chapel.vox")).expect("reads");
    for (name, content) in [("a", &bytes[..]), ("b", &bytes[..]), ("d", b"not a vox")] {
        std::fs::create_dir_all(scratch.join(name)).unwrap();
        std::fs::write(scratch.join(name).join(format!("{name}.vox")), content).unwrap();
    }
    std::fs::create_dir_all(scratch.join("c")).unwrap();
    let mut table = base.clone();
    assert_eq!(
        structures::add_library_rows(&scratch, None, &mut table),
        [6, 0, 0]
    );
    let lib = structures::Library::load(&scratch, &table, &base);
    let names: Vec<&str> = lib.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["a", "b", "d", "castle"]);
    let rows: Vec<usize> = lib.entries.iter().map(|e| e.rows).collect();
    assert_eq!(rows, [6, 0, 0, 0]);
    let err = lib.entries[2].error().expect("d is in error");
    assert!(err.contains("d.vox"), "{err}");
    assert_eq!(lib.notes, ["structures: c/ holds no c.vox"]);
    let _ = std::fs::remove_dir_all(&scratch);
}

/// `chapel.vox` is `chapel.voxtext` with its materials, layers and mirror added
/// (`structures::chapel_vox`). `SVET_BLESS_CHAPEL=1` writes it.
#[test]
fn the_chapel_assets_are_in_step() {
    let text = std::fs::read_to_string(chapel_dir().join("chapel.voxtext")).expect("reads");
    let file = structures::chapel_vox(&text).expect("builds");
    let bytes = encode(&file);
    let path = chapel_dir().join("chapel.vox");
    if std::env::var_os("SVET_BLESS_CHAPEL").is_some() {
        std::fs::write(&path, &bytes).expect("writes chapel.vox");
    }
    let committed = std::fs::read(&path).expect("chapel.vox reads");
    assert!(
        committed == bytes,
        "chapel.vox is not chapel.voxtext's: SVET_BLESS_CHAPEL=1 writes it"
    );
    let back = VoxFile::parse(&committed).expect("parses");
    assert_eq!(back, file);
    assert_eq!(back.reflected.len(), 1, "one reflected frame");
    assert!(
        back.layers
            .values()
            .any(|l| l.name == "scaffold" && l.hidden)
    );
}

/// `--vox`'s value: a path, an optional corner and an optional scale.
#[test]
fn the_vox_flag_parses() {
    let a = VoxArg::parse("a/b.vox@1,-2,3*2").unwrap();
    assert_eq!(
        (a.path, a.at, a.scale),
        (PathBuf::from("a/b.vox"), Some([1, -2, 3]), 2)
    );
    let a = VoxArg::parse("c.vox").unwrap();
    assert_eq!((a.at, a.scale), (None, 1));
    assert!(VoxArg::parse("c.vox*5").unwrap_err().contains("1..=4"));
    assert!(VoxArg::parse("c.vox@1,2").is_err());
}

/// Done-when 4: `--vox` of the chapel generates a world whose voxel hash equals a pinned value
/// (integer only, so on every CI arm), with the glass row translucent and the lamp row
/// emissive; the chapel's voxels in the world, counted per row, match the `.vox`'s per-index
/// counts over its placed models (the nave and the tower once, the transept twice through its
/// mirror, the hidden scaffold not at all).
#[test]
fn the_chapel_stands_at_the_spawn() {
    let file = structures::read(&chapel_dir().join("chapel.vox")).expect("reads");
    let mut table = with_emissive_ore(&cave_materials());
    let base = table.len();
    let added = structures::add_rows(&file, &mut table);
    assert_eq!(added, 6, "a row per referenced palette entry");
    let scene = structures::scene(&file, &table, 1).expect("loads");
    let cave = CaveSource::unbounded(1);
    let offset = structures::offset(&scene, cave.spawn(), None);
    let source = structures::source(cave, &scene, offset, true);
    let (lo, hi) = scene.bounds;
    let lo = [0, 1, 2].map(|k| lo[k] + offset[k]);
    let hi = [0, 1, 2].map(|k| hi[k] + offset[k]);
    let m = structures::CLEAR_MARGIN;
    let extent = ChunkExtent::new(
        [0, 1, 2].map(|k| (lo[k] - m).div_euclid(64)),
        [0, 1, 2].map(|k| (hi[k] + m).div_euclid(64) + 1),
    );
    let world = World::generate(extent, &source, &table);

    let row = |i: u8| {
        let name = svet_assets::palette_row(&file, i, 0.0).name;
        let id = table.rows().iter().position(|m| m.name == name).unwrap();
        id as MaterialId
    };
    assert!(usize::from(row(1)) >= base);
    assert!(table.is_translucent(row(CHAPEL_GLASS)));
    let lamp = table.get(row(CHAPEL_LAMP)).unwrap();
    assert!(lamp.emission.iter().all(|&e| e > 0.0), "{lamp:?}");

    // The .vox's counts per index over the placed models, by name.
    let times: BTreeMap<&str, u64> = [("nave", 1), ("transept", 2), ("tower", 1), ("scaffold", 0)]
        .into_iter()
        .collect();
    let mut want: BTreeMap<MaterialId, u64> = BTreeMap::new();
    for (k, model) in file.models.iter().enumerate() {
        let name = file.names[&(2 + 2 * k as u32)].as_str();
        for v in &model.voxels {
            *want.entry(row(v[3])).or_default() += times[name];
        }
    }
    let mut got: BTreeMap<MaterialId, u64> = BTreeMap::new();
    for z in lo[2]..=hi[2] {
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let m = world.material_at(VoxelCoord([x, y, z])).expect("resident");
                if usize::from(m) >= base {
                    *got.entry(m).or_default() += 1;
                }
            }
        }
    }
    want.retain(|_, n| *n > 0);
    assert_eq!(got, want);
    // The box's margin is air: a voxel 5 beyond the box's low x side at mid height.
    let mid = [lo[0] - 5, (lo[1] + hi[1]) / 2, (lo[2] + hi[2]) / 2];
    assert_eq!(world.material_at(VoxelCoord(mid)), Some(svet_world::AIR));
    assert_eq!(world.voxel_hash(), 0x62cc_2a8f_36d6_eaaf, "pinned on Linux");
}

/// `--vox-op`'s path against `--vox`'s: the chapel as ops (a stamp of written air over the
/// box, then a stamp per placement) on the plain cave equals the chapel through the cave's
/// source, voxel for voxel.
#[test]
fn the_chapel_as_ops_equals_the_chapel_from_the_source() {
    let file = structures::read(&chapel_dir().join("chapel.vox")).expect("reads");
    let mut table = with_emissive_ore(&cave_materials());
    structures::add_rows(&file, &mut table);
    let scene = structures::scene(&file, &table, 1).expect("loads");
    let cave = CaveSource::unbounded(1);
    let offset = structures::offset(&scene, cave.spawn(), None);
    let (lo, hi) = structures::clear_box(&scene, offset, 0).expect("a box");
    let extent = ChunkExtent::new(
        lo.map(|v| v.div_euclid(64)),
        hi.map(|v| v.div_euclid(64) + 1),
    );
    let sourced = World::generate(
        extent,
        &structures::source(cave, &scene, offset, true),
        &table,
    );
    let (mut opped, _) = World::generate(extent, &cave, &table).into_writer();
    let v = structures::ops(&scene, offset, 0, true);
    assert_eq!(v.ops.len(), 1 + scene.placements.len());
    let mut registry = svet_world::PrefabRegistry::new();
    for p in &v.prefabs {
        registry.register(p.clone()).expect("registers");
    }
    for op in &v.ops {
        op.apply(&mut opped, &registry).expect("applies");
    }
    let opped = opped.world();
    assert_eq!(opped.store().pending_placements(), 0);
    assert_eq!(opped.voxel_hash(), sourced.voxel_hash());
}

/// Plan 0084 Phase 3: `chapel.vox` exposes 3 ordered construction stages (`nave`, `transepts`,
/// `tower`, skipping hidden `scaffold`); a multi-tick staged build with an intermediate wall
/// carve and rubble placement preserves both through later `IntoAir` stages and replays from
/// `LogFile` to an identical world hash.
#[test]
fn staged_chapel_build_preserves_intermediate_carve_and_replays() {
    use svet_net::{NoLogic, Server};
    use svet_world::{
        AIR, EditOp, FIXED_ONE, Fixed3, InputLog, LogFile, Mode, Op, PrefabRegistry, UniformSource,
    };

    let file = structures::read(&chapel_dir().join("chapel.vox")).expect("reads");
    let mut table = with_emissive_ore(&cave_materials());
    structures::add_rows(&file, &mut table);
    let scene = std::sync::Arc::new(structures::scene(&file, &table, 1).expect("loads"));
    let stage_names: Vec<&str> = scene.stages.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(stage_names, ["nave", "transepts", "tower"]);

    let extent = ChunkExtent::new([-1, -1, 0], [2, 2, 1]);
    let make_world = || World::generate(extent, &UniformSource(AIR), &table);

    let (writer, _res) = make_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut server = Server::new(writer, Box::new(NoLogic), 7);
    for p in &scene.prefabs {
        server.register_prefab(p.clone()).expect("registers");
    }

    let offset = [24, 24, 8];
    let mut staged = structures::StagedStructure {
        name: "chapel".into(),
        scene: std::sync::Arc::clone(&scene),
        offset,
        quarters: 0,
        built_stages: 0,
        foundation: None,
    };

    // Tick 1: build stage 0 (`nave`) via `next_stage_ops` (`IntoAir`).
    let (idx0, name0, ops0) = staged.next_stage_ops().expect("stage 0");
    assert_eq!((idx0, name0.as_str()), (0, "nave"));
    for op in ops0 {
        server.submit(op);
    }
    server.tick();

    // Pick a solid voxel in the nave wall and carve a 3x3x3 hole in it, plus fill a rock
    // obstacle inside the north transept's future footprint (`stage 1`).
    let nave_placements = scene.stage_placed_at(0, offset, 0);
    let (_, nave_origin, _) = nave_placements[0];
    let carve_center = [
        nave_origin.0[0] + 10,
        nave_origin.0[1],
        nave_origin.0[2] + 6,
    ];
    assert_ne!(world.material_at(VoxelCoord(carve_center)), Some(AIR));

    let transept_placements = scene.stage_placed_at(1, offset, 0);
    let (tp, torig, trot) = &transept_placements[0];
    let mut rock_spot = None;
    let turned = svet_world::prefab::Turned::new(tp.clone(), *trot);
    turned.for_each_written(|l, m| {
        if m != AIR && rock_spot.is_none() {
            rock_spot = Some([
                torig.0[0] + l[0] as i32,
                torig.0[1] + l[1] as i32,
                torig.0[2] + l[2] as i32,
            ]);
        }
    });
    let rock_spot = rock_spot.expect("transept has a solid voxel");
    assert_eq!(world.material_at(VoxelCoord(rock_spot)), Some(AIR));

    // Tick 2: intermediate wall carve + player rock block in stage 1's footprint.
    server.submit(Op::Edit(EditOp::box_(
        Fixed3(carve_center.map(|v| i64::from(v - 1) * FIXED_ONE)),
        Fixed3(carve_center.map(|v| i64::from(v + 2) * FIXED_ONE)),
        Mode::Carve,
    )));
    server.submit(Op::Edit(EditOp::box_(
        Fixed3(rock_spot.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(rock_spot.map(|v| i64::from(v + 1) * FIXED_ONE)),
        Mode::Fill(1),
    )));
    server.tick();
    assert_eq!(world.material_at(VoxelCoord(carve_center)), Some(AIR));
    assert_eq!(world.material_at(VoxelCoord(rock_spot)), Some(1));

    // Ticks 3+: reveal stage 1 (`transepts`) slab-by-slab via `IntoAir`, then stage 2 (`tower`).
    let (idx1, name1, batches1) = staged.reveal_next_stage_ops(4).expect("stage 1");
    assert_eq!((idx1, name1.as_str()), (1, "transepts"));
    assert!(batches1.len() >= 3);
    for batch in batches1 {
        for op in batch {
            server.submit(op);
        }
        server.tick();
    }
    let (idx2, name2, batches2) = staged.reveal_next_stage_ops(8).expect("stage 2");
    assert_eq!((idx2, name2.as_str()), (2, "tower"));
    for batch in batches2 {
        for op in batch {
            server.submit(op);
        }
        server.tick();
    }
    assert!(staged.next_stage_ops().is_none());

    // Both the carved nave wall hole and the player-placed rock in the transept survived!
    assert_eq!(
        world.material_at(VoxelCoord(carve_center)),
        Some(AIR),
        "carved nave hole must survive later IntoAir stages"
    );
    assert_eq!(
        world.material_at(VoxelCoord(rock_spot)),
        Some(1),
        "player rock inside later stage footprint must not be overwritten by IntoAir"
    );

    // Save `OpLog` into a `LogFile`, round-trip bytes, and replay to an identical world hash.
    let mut reg = PrefabRegistry::new();
    for p in &scene.prefabs {
        reg.register(p.clone()).unwrap();
    }
    let save = LogFile {
        seed: 7,
        source_version: 1,
        extent,
        ops: server.ops().clone(),
        inputs: InputLog::new(),
        prefabs: reg.subset(server.ops().prefab_ids()),
        materials: Vec::new(),
    };
    let decoded = LogFile::decode(&save.encode()).expect("LogFile round-trips wire kind 11");
    let (mut replay_writer, _r) = make_world().into_writer();
    let results = decoded.replay(&mut replay_writer, None);
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(replay_writer.world().voxel_hash(), world.voxel_hash());
}

/// Plan 0084 Phase 3: `foundation_op` fills air beneath overhang footprints on a sloped
/// hillside down to terrain using `StampPolicy::IntoAir`, without overwriting rock or filling
/// columns outside the structure's footprint.
#[test]
fn foundation_fills_air_beneath_hillside_overhang_without_overwriting_rock() {
    use svet_world::{AIR, FnSource, Op, PrefabRegistry, StampPolicy};

    let file = structures::read(&chapel_dir().join("chapel.vox")).expect("reads");
    let mut table = with_emissive_ore(&cave_materials());
    structures::add_rows(&file, &mut table);
    let scene = structures::scene(&file, &table, 1).expect("loads");

    // Sloped hillside: rock (`1`) rises to z = 20 on the left (x <= 16) and drops down to
    // z = 10 on the right (x >= 26), leaving an air overhang beneath the chapel's east end.
    let hill = FnSource(|[x, _, z]: [i32; 3]| {
        let surface = (20 - (x - 16).clamp(0, 10)).max(10);
        if z < surface { 1 } else { AIR }
    });
    let extent = ChunkExtent::new([0, 0, 0], [2, 2, 1]);
    let (mut writer, _res) = World::generate(extent, &hill, &table).into_writer();
    let world = std::sync::Arc::clone(writer.world());

    let (lo, _) = scene.bounds;
    // Place chapel minimum corner at [8, 8, 20]: west side sits on z=20 rock, east side
    // overhangs up to 10 voxels of air down to z=10 terrain.
    let offset = [8 - lo[0], 8 - lo[1], 20 - lo[2]];
    let (f_prefab, f_op) =
        structures::foundation_op(&world, &scene, offset, 0, 1).expect("overhang needs foundation");
    assert!(matches!(
        f_op,
        Op::Stamp {
            policy: StampPolicy::IntoAir,
            ..
        }
    ));

    let mut reg = PrefabRegistry::new();
    reg.register(f_prefab.clone()).unwrap();
    let res = f_op.apply(&mut writer, &reg).expect("foundation applies");
    let edit = res.as_edit().expect("edit result");
    assert_eq!(
        edit.changed_from.len(),
        1,
        "IntoAir foundation must only replace AIR"
    );
    assert_eq!(edit.changed_from[0].0, AIR);
    assert!(edit.changed_from[0].1 > 0);

    // Every hillside rock voxel beneath the slope surface is untouched (material 1).
    for x in 0..64 {
        let surface = (20 - (x - 16).clamp(0, 10)).max(10);
        for y in 0..64 {
            for z in 0..surface {
                assert_eq!(
                    world.material_at(VoxelCoord([x, y, z])),
                    Some(1),
                    "rock at [{x},{y},{z}] must not be overwritten"
                );
            }
        }
    }

    // Air directly beneath the overhanging east end of the nave (x=40, y=24, z=10..20) is filled.
    for z in 10..20 {
        assert_ne!(
            world.material_at(VoxelCoord([40, 24, z])),
            Some(AIR),
            "overhang column at z={z} must be grounded by foundation"
        );
    }
    // Air outside the chapel's cross-shaped footprint (corner [48, 8, 15]) stays AIR.
    assert_eq!(world.material_at(VoxelCoord([48, 8, 15])), Some(AIR));
}

/// Plan 0084 pre-close audit: `foundation_op` fills only base-footprint columns (`col_z ==
/// min_base_z`, strictly at `z < min_base_z`) so upper-stage eaves and open arches (`col_z >
/// min_base_z`) never receive stone curtains beneath them.
#[test]
fn foundation_skips_upper_overhangs_and_arches_while_grounding_base_columns() {
    use svet_assets::{Stage, VoxScene};
    use svet_world::{AIR, FnSource, Material, Prefab, PrefabRegistry, Rot};

    let mut table = cave_materials();
    let stone = table.push(Material::named("masonry"));
    // Two 4x4x8 piers separated by a 4-voxel open archway (x = 6..10), topped by a 16x8x4
    // roof that spans the archway and overhangs the piers by 2 voxels on all sides.
    let pier = std::sync::Arc::new(Prefab::uniform([4, 4, 8], stone));
    let roof = std::sync::Arc::new(Prefab::uniform([16, 8, 4], stone));
    let scene = VoxScene {
        prefabs: vec![pier, roof],
        placements: vec![
            (0, VoxelCoord([2, 2, 0]), Rot::IDENTITY),
            (0, VoxelCoord([10, 2, 0]), Rot::IDENTITY),
            (1, VoxelCoord([0, 0, 8]), Rot::IDENTITY),
        ],
        layers: Vec::new(),
        stages: vec![
            Stage {
                name: "piers".into(),
                placements: vec![0, 1],
            },
            Stage {
                name: "roof".into(),
                placements: vec![2],
            },
        ],
        bounds: ([0, 0, 0], [15, 7, 11]),
    };

    // Stepped hillside: west pier sits on terrain (`z < 16` for `x < 26`), east pier overhangs
    // air down to `z = 10` (`z < 10` for `x >= 26`).
    let hill = FnSource(|[x, _, z]: [i32; 3]| {
        if z < if x < 26 { 16 } else { 10 } {
            1
        } else {
            AIR
        }
    });
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let (mut writer, _res) = World::generate(extent, &hill, &table).into_writer();
    let world = std::sync::Arc::clone(writer.world());

    let offset = [20, 20, 16];
    let (f_prefab, f_op) =
        structures::foundation_op(&world, &scene, offset, 0, stone).expect("east pier needs fill");
    let mut reg = PrefabRegistry::new();
    reg.register(f_prefab).unwrap();
    let edit = f_op
        .apply(&mut writer, &reg)
        .expect("foundation applies")
        .edit_result();
    let (lo, hi) = edit.aabb.expect("foundation wrote voxels");
    assert!(
        hi.0[2] < offset[2],
        "foundation must stay strictly below min_base_z ({}), got hi={hi:?}",
        offset[2]
    );
    assert_eq!(lo, VoxelCoord([30, 22, 10]));
    assert_eq!(hi, VoxelCoord([33, 25, 15]));

    // East base pier columns (`x=30..34, y=22..26`) are filled down to terrain (`z=10..16`).
    for x in 30..34 {
        for y in 22..26 {
            for z in 10..16 {
                assert_eq!(
                    world.material_at(VoxelCoord([x, y, z])),
                    Some(stone),
                    "east base pier column [{x},{y},{z}] must be grounded"
                );
            }
        }
    }
    // Open archway between the piers (`x=26..30, y=22..26`) receives ZERO stone curtain voxels.
    for x in 26..30 {
        for y in 22..26 {
            for z in 10..24 {
                assert_eq!(
                    world.material_at(VoxelCoord([x, y, z])),
                    Some(AIR),
                    "open archway [{x},{y},{z}] must remain AIR"
                );
            }
        }
    }
    // Overhanging roof eaves (`x=34..36` east overhang, `y=20..22` south overhang) stay AIR.
    for z in 10..24 {
        assert_eq!(world.material_at(VoxelCoord([34, 23, z])), Some(AIR));
        assert_eq!(world.material_at(VoxelCoord([31, 20, z])), Some(AIR));
    }
}

/// Plan 0084 Phase 3: top-down `demolish` erases upper stages before lower stages (zero
/// floating upper stages) and triggers `find_unsupported` collapse/detach into rigid `Debris`
/// bodies on player-built blocks resting on the demolished structure.
#[test]
fn demolish_triggers_find_unsupported_collapse_and_detach() {
    use svet_assets::{Stage, VoxScene};
    use svet_net::{Event, NoLogic, Server};
    use svet_world::{AIR, EditOp, FIXED_ONE, Fixed3, FnSource, Mode, Op, OpResult, StampPolicy};

    // Build a 2-stage structure: stage 0 = 4x4x8 stone column base (z=0..8), stage 1 = 8x8x8
    // heavy masonry cap resting directly on top of stage 0 (z=8..16).
    let mut table = cave_materials();
    let stone = table.push(svet_world::Material::named("masonry"));
    let base_prefab = std::sync::Arc::new(svet_world::Prefab::uniform([4, 4, 8], stone));
    let cap_prefab = std::sync::Arc::new(svet_world::Prefab::uniform([8, 8, 8], stone));
    let scene = std::sync::Arc::new(VoxScene {
        prefabs: vec![base_prefab.clone(), cap_prefab.clone()],
        placements: vec![
            (0, VoxelCoord([2, 2, 0]), svet_world::Rot::IDENTITY),
            (1, VoxelCoord([0, 0, 8]), svet_world::Rot::IDENTITY),
        ],
        layers: Vec::new(),
        stages: vec![
            Stage {
                name: "base".into(),
                placements: vec![0],
            },
            Stage {
                name: "cap".into(),
                placements: vec![1],
            },
        ],
        bounds: ([0, 0, 0], [7, 7, 15]),
    });

    let ground = FnSource(|[_, _, z]: [i32; 3]| if z < 8 { 1 } else { AIR });
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let (writer, _res) = World::generate(extent, &ground, &table).into_writer();
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(svet_physics::BodyWorld::default()));
    let mut server = Server::new(writer, Box::new(NoLogic), 1).with_dynamics(Box::new(
        flythrough::entities::bodies::SharedDynamics(std::sync::Arc::clone(&bodies)),
    ));
    server.set_support(svet_world::SupportSettings::default(), &[]);
    let (near, far) = svet_net::mem_pair();
    server.attach(far);
    let mut client = svet_net::Client::shared(std::sync::Arc::clone(server.world()), near);
    for p in &scene.prefabs {
        server.register_prefab(p.clone()).unwrap();
    }

    let mut staged = structures::StagedStructure {
        name: "tower".into(),
        scene,
        offset: [24, 24, 8],
        quarters: 0,
        built_stages: 0,
        foundation: None,
    };
    // Build both stages.
    while let Some((_, _, ops)) = staged.next_stage_ops() {
        for op in ops {
            server.submit(op);
        }
        server.tick();
        let _ = client.poll();
    }
    assert_eq!(
        server.world().material_at(VoxelCoord([24, 24, 20])),
        Some(stone)
    );

    // Place a player-built 8x8x8 rock block resting on top of the tower cap (`z = 24..32`, 1
    // coarse cell <= MAX_DETACH_CELLS). `StampPolicy::Erase` preserves rock, so top-down
    // demolition of `cap` severs the roof block's support and detaches it cleanly!
    server.submit(Op::Edit(EditOp::box_(
        Fixed3([24 * FIXED_ONE, 24 * FIXED_ONE, 24 * FIXED_ONE]),
        Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 32 * FIXED_ONE]),
        Mode::Fill(1),
    )));
    server.tick();
    let _ = client.poll();

    let batches = staged.demolish_ops(2);
    let mut detached_bodies = 0usize;
    for batch in batches {
        for op in batch {
            server.submit(op);
        }
        server.tick();
        let events = client.poll();
        let mut erase_aabbs = Vec::new();
        for ev in events {
            if let Event::Applied {
                op:
                    Op::Stamp {
                        policy: StampPolicy::Erase,
                        ..
                    },
                result: OpResult::Edit(r),
                ..
            } = ev
                && r.changed_from.iter().any(|&(m, n)| m != AIR && n > 0)
                && let Some(aabb) = r.aabb
            {
                erase_aabbs.push(aabb);
            }
        }
        let collapse = structures::collapse_after_erases(
            server.world(),
            server.coarse(),
            &erase_aabbs,
            true,
            1,
        );
        if !collapse.is_empty() {
            for cop in collapse {
                server.submit(cop);
            }
            server.tick();
            for cev in client.poll() {
                if let Event::Applied {
                    result: OpResult::Detach(d),
                    ..
                } = cev
                    && d.body_id != 0
                {
                    detached_bodies += 1;
                }
            }
        }
    }
    assert!(
        detached_bodies >= 1,
        "top-down demolish must trigger find_unsupported + Op::Detach on the unsupported roof block"
    );
    let awake_before = bodies.lock().unwrap().awake_count();
    assert!(
        awake_before >= 1,
        "detached roof block must be awake in BodyWorld"
    );
    server.submit(Op::BodyStep { ticks: 4 });
    server.tick();
    assert!(
        !bodies.lock().unwrap().bodies().is_empty(),
        "detached body stepped cleanly under dynamics"
    );
}

/// Plan 0084 Run 6: `StagedStructure::demolish_ops` tears down all built stages AND any
/// foundation in one unified strictly top-down (`z_max -> z_min`) sequence — spire/tower
/// first, transepts and nave in the middle, and foundation strictly LAST — and scales the
/// slab height smoothly (`eff_slab <= 8`) on tall structures so demolition finishes in
/// `<= 90` ticks.
#[test]
fn demolish_tears_down_all_stages_and_foundation_strictly_top_down() {
    use svet_assets::{Stage, VoxScene};
    use svet_world::{AIR, FnSource, Op, Prefab, Rot, StampPolicy};

    let mut table = cave_materials();
    let stone = table.push(svet_world::Material::named("masonry"));
    // Multi-stage church:
    //   stage 0 (`nave`):      z = 0..12  (world z = 12..24)
    //   stage 1 (`transepts`): z = 4..16  (world z = 16..28, overlapping nave)
    //   stage 2 (`tower`):     z = 12..32 (world z = 24..44)
    let nave = std::sync::Arc::new(Prefab::uniform([12, 8, 12], stone));
    let transept = std::sync::Arc::new(Prefab::uniform([6, 14, 12], stone));
    let tower = std::sync::Arc::new(Prefab::uniform([6, 6, 20], stone));
    let scene = std::sync::Arc::new(VoxScene {
        prefabs: vec![nave.clone(), transept.clone(), tower.clone()],
        placements: vec![
            (0, VoxelCoord([0, 3, 0]), Rot::IDENTITY),
            (1, VoxelCoord([3, 0, 4]), Rot::IDENTITY),
            (2, VoxelCoord([3, 4, 12]), Rot::IDENTITY),
        ],
        layers: Vec::new(),
        stages: vec![
            Stage {
                name: "nave".into(),
                placements: vec![0],
            },
            Stage {
                name: "transepts".into(),
                placements: vec![1],
            },
            Stage {
                name: "tower".into(),
                placements: vec![2],
            },
        ],
        bounds: ([0, 0, 0], [11, 13, 31]),
    });

    // Stepped hillside so `foundation_op` creates a foundation at world `z = 8..12`.
    let hill = FnSource(|[x, _, z]: [i32; 3]| {
        if z < if x < 26 { 12 } else { 8 } {
            1
        } else {
            AIR
        }
    });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &hill, &table);
    let offset = [20, 20, 12];
    let (fp, fop) = structures::foundation_op(&world, &scene, offset, 0, stone)
        .expect("hillside overhang must produce a foundation");
    let foundation_id = fp.id();
    let foundation_origin = match fop {
        Op::Stamp { origin, .. } => origin,
        _ => unreachable!(),
    };

    let mut staged = structures::StagedStructure {
        name: "chapel".into(),
        scene: scene.clone(),
        offset,
        quarters: 0,
        built_stages: 3,
        foundation: Some((fp, foundation_origin)),
    };
    let batches = staged.demolish_ops(2);
    assert!(!batches.is_empty());
    assert_eq!(staged.built_stages, 0);
    assert!(staged.foundation.is_none());

    let mut prev_z_lo = i32::MAX;
    let mut first_z_hi = None;
    let mut last_z_lo = None;
    let mut max_stage_batch = 0usize;
    let mut min_foundation_batch = usize::MAX;
    for (b_idx, batch) in batches.iter().enumerate() {
        assert!(!batch.is_empty());
        let mut b_lo = i32::MAX;
        let mut b_hi = i32::MIN;
        for op in batch {
            let Op::Stamp {
                prefab,
                origin,
                policy,
                region: Some((rlo, rhi)),
                ..
            } = *op
            else {
                panic!("expected Erase stamp with region, got {op:?}");
            };
            assert_eq!(policy, StampPolicy::Erase);
            let w_lo = origin.0[2] + rlo[2];
            let w_hi = origin.0[2] + rhi[2];
            assert!(w_lo <= w_hi);
            b_lo = b_lo.min(w_lo);
            b_hi = b_hi.max(w_hi);
            if prefab == foundation_id {
                min_foundation_batch = min_foundation_batch.min(b_idx);
            } else {
                max_stage_batch = max_stage_batch.max(b_idx);
            }
        }
        assert!(
            b_hi < prev_z_lo,
            "batch {b_idx} [{b_lo}..={b_hi}] must sit strictly below previous batch z_lo {prev_z_lo}"
        );
        prev_z_lo = b_lo;
        first_z_hi.get_or_insert(b_hi);
        last_z_lo = Some(b_lo);
    }
    assert_eq!(first_z_hi, Some(43), "demolish must start at tower z_max");
    assert_eq!(
        last_z_lo,
        Some(8),
        "demolish must finish at foundation z_min"
    );
    assert!(
        max_stage_batch < min_foundation_batch,
        "all structure stages (last batch {max_stage_batch}) must finish erasing before foundation starts (batch {min_foundation_batch})"
    );

    // Tall 240-voxel spire with default `REVEAL_SLAB = 1` automatically scales `eff_slab = 3`
    // so demolition completes in 80 ticks (`<= 90`) strictly top-down.
    let tall = std::sync::Arc::new(Prefab::uniform([4, 4, 240], stone));
    let tall_scene = std::sync::Arc::new(VoxScene {
        prefabs: vec![tall],
        placements: vec![(0, VoxelCoord([0, 0, 0]), Rot::IDENTITY)],
        layers: Vec::new(),
        stages: vec![Stage {
            name: "spire".into(),
            placements: vec![0],
        }],
        bounds: ([0, 0, 0], [3, 3, 239]),
    });
    let mut tall_staged = structures::StagedStructure {
        name: "spire".into(),
        scene: tall_scene,
        offset: [0, 0, 10],
        quarters: 0,
        built_stages: 1,
        foundation: None,
    };
    let tall_batches = tall_staged.demolish_ops(structures::REVEAL_SLAB);
    assert_eq!(tall_batches.len(), 80);
}

/// Helper: creates a server + shared client + `BodyWorld` over a flat ground at `z < 8`.
fn make_flat_server(
    extent: ChunkExtent,
    table: &svet_world::MaterialTable,
    seed: u64,
) -> (
    svet_net::Server,
    svet_net::Client,
    std::sync::Arc<std::sync::Mutex<svet_physics::BodyWorld>>,
) {
    let ground =
        svet_world::FnSource(|[_, _, z]: [i32; 3]| if z < 8 { 1 } else { svet_world::AIR });
    let (writer, _) = World::generate(extent, &ground, table).into_writer();
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(svet_physics::BodyWorld::default()));
    let mut server = svet_net::Server::new(writer, Box::new(svet_net::NoLogic), seed)
        .with_dynamics(Box::new(flythrough::entities::bodies::SharedDynamics(
            std::sync::Arc::clone(&bodies),
        )));
    server.set_support(svet_world::SupportSettings::default(), &[]);
    let (near, far) = svet_net::mem_pair();
    server.attach(far);
    let client = svet_net::Client::shared(std::sync::Arc::clone(server.world()), near);
    (server, client, bodies)
}

/// Helper: extracts non-air `Erase` stamp AABBs from polled client events.
fn collect_erase_aabbs(events: Vec<svet_net::Event>) -> Vec<(VoxelCoord, VoxelCoord)> {
    use svet_net::Event;
    use svet_world::{AIR, Op, OpResult, StampPolicy};
    events
        .into_iter()
        .filter_map(|ev| match ev {
            Event::Applied {
                op:
                    Op::Stamp {
                        policy: StampPolicy::Erase,
                        ..
                    },
                result: OpResult::Edit(r),
                ..
            } if r.changed_from.iter().any(|&(m, n)| m != AIR && n > 0) => r.aabb,
            _ => None,
        })
        .collect()
}

fn assert_small_undercut_detaches(
    table: &svet_world::MaterialTable,
    stone: svet_world::MaterialId,
) {
    use svet_world::{Op, Prefab, Rot, StampPolicy};
    let (mut server, mut client, bodies) =
        make_flat_server(ChunkExtent::new([0, 0, 0], [1, 1, 1]), table, 1);
    let pier = std::sync::Arc::new(Prefab::uniform([8, 8, 8], stone));
    let cap = std::sync::Arc::new(Prefab::uniform([16, 16, 8], stone));
    server.register_prefab(pier.clone()).unwrap();
    server.register_prefab(cap.clone()).unwrap();
    for (p, origin) in [(&pier, [16, 16, 8]), (&cap, [16, 16, 16])] {
        server.submit(Op::Stamp {
            prefab: p.id(),
            origin: VoxelCoord(origin),
            rot: Rot::IDENTITY,
            policy: StampPolicy::Overwrite,
            region: None,
        });
    }
    server.tick();
    let _ = client.poll();
    server.submit(Op::Stamp {
        prefab: pier.id(),
        origin: VoxelCoord([16, 16, 8]),
        rot: Rot::IDENTITY,
        policy: StampPolicy::Erase,
        region: None,
    });
    server.tick();
    let aabbs = collect_erase_aabbs(client.poll());
    let ops = structures::collapse_after_erases(server.world(), server.coarse(), &aabbs, true, 1);
    assert_eq!(ops.len(), 1);
    assert!(
        matches!(ops[0], Op::Detach { ref cells, kind: 1 } if cells.len() == 4),
        "4-cell cap must emit Op::Detach, got {:?}",
        ops[0]
    );
    for op in ops {
        server.submit(op);
    }
    server.tick();
    let _ = client.poll();
    assert_eq!(bodies.lock().unwrap().bodies().len(), 1);
}

fn assert_oversized_undercut_removes(
    table: &svet_world::MaterialTable,
    stone: svet_world::MaterialId,
) {
    use svet_world::{Op, Prefab, Rot, StampPolicy};
    let (mut server, mut client, bodies) =
        make_flat_server(ChunkExtent::new([0, 0, 0], [2, 2, 1]), table, 2);
    let pier = std::sync::Arc::new(Prefab::uniform([8, 8, 8], stone));
    let mega = std::sync::Arc::new(Prefab::uniform([80, 80, 16], stone));
    server.register_prefab(pier.clone()).unwrap();
    server.register_prefab(mega.clone()).unwrap();
    for (p, origin) in [(&pier, [16, 16, 8]), (&mega, [16, 16, 16])] {
        server.submit(Op::Stamp {
            prefab: p.id(),
            origin: VoxelCoord(origin),
            rot: Rot::IDENTITY,
            policy: StampPolicy::Overwrite,
            region: None,
        });
    }
    server.tick();
    let _ = client.poll();
    server.submit(Op::Stamp {
        prefab: pier.id(),
        origin: VoxelCoord([16, 16, 8]),
        rot: Rot::IDENTITY,
        policy: StampPolicy::Erase,
        region: None,
    });
    server.tick();
    let aabbs = collect_erase_aabbs(client.poll());

    let t0 = flythrough::now();
    let ops = structures::collapse_after_erases(server.world(), server.coarse(), &aabbs, true, 1);
    assert!(
        !ops.is_empty(),
        "undercut 200-cell slab must trigger collapse"
    );
    for op in &ops {
        assert!(
            matches!(op, Op::Remove { cells, .. } if cells.len() == 200),
            "oversized 200-cell region must fall back to Op::Remove, got {op:?}"
        );
    }
    for op in ops {
        server.submit(op);
    }
    server.tick();
    let _ = client.poll();
    let remove_ms = (flythrough::now() - t0).as_secs_f64() * 1e3;
    assert!(
        bodies.lock().unwrap().bodies().is_empty(),
        "oversized undercut must spawn 0 giant rigid bodies"
    );
    let remove_budget_ms = if cfg!(debug_assertions) { 100.0 } else { 20.0 };
    assert!(
        remove_ms < remove_budget_ms,
        "200-cell Op::Remove fallback took {remove_ms:.2} ms (budget < {remove_budget_ms:.0} ms)"
    );
    println!("reading: 200-cell Op::Remove fallback = {remove_ms:.2} ms");
}

fn assert_large_cathedral_demolish_fast(
    table: &svet_world::MaterialTable,
    stone: svet_world::MaterialId,
) {
    use svet_assets::{Stage, VoxScene};
    use svet_world::grow::SparseBricks;
    use svet_world::{EditOp, FIXED_ONE, Fixed3, Mode, Op, Prefab, Rot};

    let hollow_shell = |size: [u32; 3], wall: i32| -> std::sync::Arc<Prefab> {
        let mut sb = SparseBricks::new([0; 3], size);
        let [sx, sy, sz] = size.map(|v| v as i32);
        for z in 0..sz {
            for y in 0..sy {
                for x in 0..sx {
                    let on_wall = x < wall || x >= sx - wall || y < wall || y >= sy - wall;
                    if on_wall || z < 2 || z >= sz - 2 {
                        sb.set([x, y, z], stone);
                    }
                }
            }
        }
        std::sync::Arc::new(sb.prefab([0; 3], size))
    };

    let scene = std::sync::Arc::new(VoxScene {
        prefabs: vec![
            hollow_shell([128, 128, 80], 2),
            hollow_shell([96, 96, 48], 2),
            hollow_shell([32, 32, 32], 2),
        ],
        placements: vec![
            (0, VoxelCoord([0, 0, 0]), Rot::IDENTITY),
            (1, VoxelCoord([16, 16, 80]), Rot::IDENTITY),
            (2, VoxelCoord([48, 48, 128]), Rot::IDENTITY),
        ],
        layers: Vec::new(),
        stages: vec![
            Stage {
                name: "nave".into(),
                placements: vec![0],
            },
            Stage {
                name: "upper".into(),
                placements: vec![1],
            },
            Stage {
                name: "spire".into(),
                placements: vec![2],
            },
        ],
        bounds: ([0, 0, 0], [127, 127, 159]),
    });

    let (mut server, mut client, bodies) =
        make_flat_server(ChunkExtent::new([0, 0, 0], [3, 3, 3]), table, 3);
    for p in &scene.prefabs {
        server.register_prefab(p.clone()).unwrap();
    }
    let mut staged = structures::StagedStructure {
        name: "cathedral".into(),
        scene,
        offset: [16, 16, 8],
        quarters: 0,
        built_stages: 0,
        foundation: None,
    };
    while let Some((_, _, ops)) = staged.next_stage_ops() {
        for op in ops {
            server.submit(op);
        }
        server.tick();
        let _ = client.poll();
    }
    // Place a player rock block on the spire roof (`z = 168..176`) plus an undercut rock
    // lintel perched atop the nave wall (`z = 88..96`), both <= MAX_DETACH_CELLS.
    for (lo, hi) in [([72, 72, 168], [80, 80, 176]), ([16, 64, 88], [32, 72, 96])] {
        server.submit(Op::Edit(EditOp::box_(
            Fixed3(lo.map(|c| c * FIXED_ONE)),
            Fixed3(hi.map(|c| c * FIXED_ONE)),
            Mode::Fill(1),
        )));
    }
    server.tick();
    let _ = client.poll();

    let batches = staged.demolish_ops(structures::REVEAL_SLAB);
    assert_eq!(batches.len(), 80, "160-voxel cathedral scales to 80 slabs");
    let (mut max_tick_ms, mut total_ms, mut detached_count) = (0.0f64, 0.0f64, 0usize);
    for batch in batches {
        let t0 = flythrough::now();
        for op in batch {
            server.submit(op);
        }
        server.tick();
        let aabbs = collect_erase_aabbs(client.poll());
        for cop in
            structures::collapse_after_erases(server.world(), server.coarse(), &aabbs, true, 1)
        {
            if let Op::Detach { ref cells, .. } = cop {
                assert!(
                    cells.len() <= structures::MAX_DETACH_CELLS,
                    "detached body {} cells exceeds MAX_DETACH_CELLS",
                    cells.len()
                );
                detached_count += 1;
            }
            server.submit(cop);
        }
        if bodies.lock().unwrap().awake_count() > 0 {
            server.submit(Op::BodyStep { ticks: 1 });
        }
        let dt = (flythrough::now() - t0).as_secs_f64() * 1e3;
        max_tick_ms = max_tick_ms.max(dt);
        total_ms += dt;
    }
    server.tick();
    let _ = client.poll();
    assert!(
        detached_count >= 2,
        "both roof block and undercut nave lintel must detach (got {detached_count})"
    );
    let tick_budget_ms = if cfg!(debug_assertions) { 25.0 } else { 4.0 };
    assert!(
        max_tick_ms < tick_budget_ms,
        "cathedral demolish max tick {max_tick_ms:.2} ms exceeds {tick_budget_ms:.0} ms"
    );
    println!(
        "reading: 128x128x160 cathedral 80-tick demolish: total={total_ms:.2} ms, max_tick={max_tick_ms:.2} ms, detached={detached_count}"
    );
}

/// Plan 0084 Run 6:
/// (a) small undercut cap (`<= MAX_DETACH_CELLS`) emits `Op::Detach` into `BodyWorld`,
/// (b) oversized (`200`-cell > `MAX_DETACH_CELLS`) unsupported superstructure falls back to
///     `Op::Remove` with `0` giant rigid bodies spawned in `BodyWorld`, and
/// (c) top-down `demolish` of a large `128 x 128 x 160` hollow cathedral/tower + roof block
///     + undercut lintel runs fast per tick with zero oversized rigid bodies.
#[test]
fn oversized_undercut_collapse_falls_back_to_remove_and_large_demolish_stays_fast() {
    let mut table = cave_materials();
    let stone = table.push(svet_world::Material::named("masonry"));
    assert_small_undercut_detaches(&table, stone);
    assert_oversized_undercut_removes(&table, stone);
    assert_large_cathedral_demolish_fast(&table, stone);
}
