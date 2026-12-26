//! Saves and replay: a log file of the determinism vector replays to the vector's hash, and a
//! session of `Dig` inputs through `DigLogic` rebuilds to the same world from its ops and
//! from its inputs.

use std::path::PathBuf;
use std::sync::Arc;
use svet_world::log::LogEntry;
use svet_world::wire::WireError;

use flythrough::cave::{CaveSource, OreKinds};
use flythrough::logic::{BENCH_CARVES, DigInput, DigLogic};
use flythrough::{Mode as Replay, ReplayError, cave_materials, replay_file, with_ore_kind_rows};
use svet_net::{Client, Event, Server, mem_pair};
use svet_world::hash::Fnv1a;
use svet_world::*;

use flythrough::test_support::{fixtures, vectors};
use vectors::{dig_inputs, hash_result, vector_ops};

const SEED: u64 = 0x5EED_0001;

fn extent() -> ChunkExtent {
    ChunkExtent::new([0, 0, 0], [4, 4, 4])
}

fn generate() -> World {
    World::generate(
        extent(),
        &CaveSource::new(SEED, extent()),
        &cave_materials(),
    )
}

fn temp_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn write(file: &LogFile, name: &str) -> PathBuf {
    let path = temp_path(name);
    let mut f = std::fs::File::create(&path).unwrap();
    file.write_to(&mut f).unwrap();
    path
}

fn file_of(ops: OpLog, inputs: InputLog) -> LogFile {
    LogFile {
        seed: SEED,
        source_version: CaveSource::new(SEED, extent()).version(),
        extent: extent(),
        ops,
        inputs,
        prefabs: PrefabRegistry::new(),
        materials: Vec::new(),
    }
}

#[test]
fn the_determinism_vector_replays_from_a_log_file_to_its_hash() {
    let (mut direct_writer, _residency) = generate().into_writer();
    let direct = std::sync::Arc::clone(direct_writer.world());
    let before = direct.voxel_hash();
    let ops = vector_ops(&direct);
    let mut log = OpLog::new();
    for (tick, op) in ops.iter().enumerate() {
        log.push(tick as u64, *op);
    }
    let mut lh = Fnv1a::default();
    lh.write(&log.encode());
    assert_eq!(lh.finish(), 0x5ac8_737d_db0f_ccec, "the copied ops drifted");
    let results: Vec<_> = ops.iter().map(|op| direct_writer.apply(op)).collect();

    let path = write(&file_of(log, InputLog::new()), "vector.log");
    let (world, hash) = replay_file(&path, Replay::Ops, extent()).unwrap();
    assert_eq!(hash, world.voxel_hash());
    assert_eq!(hash, direct.voxel_hash());

    // The vector's own hash: voxels before, every result, voxels after (from the replay).
    let mut h = Fnv1a::default();
    h.write(&before.to_le_bytes());
    for r in &results {
        hash_result(&mut h, r);
    }
    h.write(&hash.to_le_bytes());
    assert_eq!(h.finish(), 0x2b6b_6a0d_1f9b_8d75);
}

#[test]
fn twenty_digs_rebuild_to_the_same_hash_from_ops_and_from_inputs() {
    let (writer, _) = generate().into_writer();
    let world = Arc::clone(writer.world());
    let fresh_hash = world.voxel_hash();
    let mut server = Server::new(writer, Box::new(DigLogic::default()), SEED);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world.clone(), near);
    let mut applied = 0;
    for tick in dig_inputs().chunks(4) {
        for input in tick {
            client.send_input(input.encode());
        }
        server.tick();
        for e in client.poll() {
            if let Event::Applied { result, .. } = e {
                assert!(!result.edit_result().changed_from.is_empty(), "{result:?}");
                applied += 1;
            }
        }
    }
    assert_eq!(applied, 20);
    assert_eq!(server.ops().len(), 20);
    assert_eq!(server.inputs().len(), 20);
    let live = world.voxel_hash();
    assert_ne!(live, fresh_hash);

    let path = write(
        &file_of(server.ops().clone(), server.inputs().clone()),
        "digs.log",
    );
    let (_, by_ops) = replay_file(&path, Replay::Ops, extent()).unwrap();
    let (_, by_inputs) = replay_file(&path, Replay::Inputs, extent()).unwrap();
    assert_eq!(by_ops, live);
    assert_eq!(by_inputs, live);
}

/// A save of a cave version other than one kind (1) and three (2) is refused: version 3 (a
/// save at a non-default `--beacon-share`) by its cause, any other naming the known versions.
#[test]
fn a_save_of_another_cave_version_is_refused() {
    assert_eq!(flythrough::KNOWN_VERSIONS, [1, 2]);
    for (version, text) in [
        (
            3,
            "saved with cave version 3: a save at a non-default --beacon-share, which does not \
             replay (this build replays 1 and 2)",
        ),
        (4, "saved with cave version 4, this build reads 1 and 2"),
    ] {
        let mut file = file_of(OpLog::new(), InputLog::new());
        file.source_version = version;
        let path = write(&file, &format!("version-{version}.log"));
        match replay_file(&path, Replay::Ops, extent()) {
            Err(e @ ReplayError::SourceVersion { file }) if file == version => {
                assert_eq!(e.to_string(), text);
            }
            r => panic!("{:?}", r.map(|(_, h)| h)),
        }
    }
}

/// Twenty digs on the cave of `kinds` with `table`, saved: the save and the live world's hash.
fn dig_session(kinds: OreKinds, table: &MaterialTable, name: &str) -> (PathBuf, u64) {
    let source = CaveSource::new(SEED, extent()).with_ore_kinds(kinds);
    let (writer, _) = World::generate(extent(), &source, table).into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, Box::new(DigLogic::default()), SEED);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world.clone(), near);
    for tick in dig_inputs().chunks(4) {
        for input in tick {
            client.send_input(input.encode());
        }
        server.tick();
        let _ = client.poll();
    }
    assert_eq!(server.ops().len(), 20);
    let file = LogFile {
        source_version: source.version(),
        ..file_of(server.ops().clone(), server.inputs().clone())
    };
    (write(&file, name), world.voxel_hash())
}

/// The three-kind session's world hash after [`dig_session`]. Blessed on Linux x86_64,
/// asserted on every arm.
const THREE_KIND_SESSION_HASH: u64 = 0x73b5_8039_9397_9483;

/// The one-kind session's world hash after [`dig_session`]: the hash the same session read
/// before the ore had kinds (read on `3560f27a`).
const ONE_KIND_SESSION_HASH: u64 = 0xa164_fc4a_de74_103f;

/// A session on the cave's default three kinds saves as version 2 and replays, from its ops and
/// from its inputs, to the live hash; the same session on one kind saves as version 1 and
/// replays to the hash it had before the kinds.
#[test]
fn a_three_kind_save_replays_and_a_one_kind_save_replays_as_before() {
    let three_table = with_ore_kind_rows(&cave_materials());
    let three = OreKinds::three(&three_table).expect("the kinds' rows");
    let (path, live) = dig_session(three, &three_table, "three-kinds.log");
    assert_eq!(flythrough::read_log_file(&path).unwrap().source_version, 2);
    assert_eq!(live, THREE_KIND_SESSION_HASH);
    assert_ne!(live, ONE_KIND_SESSION_HASH, "the kinds relabel some ore");
    assert_eq!(replay_file(&path, Replay::Ops, extent()).unwrap().1, live);
    assert_eq!(
        replay_file(&path, Replay::Inputs, extent()).unwrap().1,
        live
    );

    let (path, live) = dig_session(OreKinds::ONE, &cave_materials(), "one-kind.log");
    assert_eq!(flythrough::read_log_file(&path).unwrap().source_version, 1);
    assert_eq!(live, ONE_KIND_SESSION_HASH);
    assert_eq!(
        replay_file(&path, Replay::Inputs, extent()).unwrap().1,
        live
    );
}

/// A save over another extent than the one the caller replays is refused before anything is
/// generated, so a corrupt header cannot ask for an unbounded world.
#[test]
fn a_save_of_another_extent_is_refused() {
    let mut file = file_of(OpLog::new(), InputLog::new());
    file.extent = ChunkExtent::new([-1, -1, -1], [1, 1, 1]);
    let path = write(&file, "extent.log");
    for mode in [Replay::Ops, Replay::Inputs] {
        match replay_file(&path, mode, extent()) {
            Err(e @ ReplayError::Extent { file }) => {
                assert_eq!(file, ChunkExtent::new([-1, -1, -1], [1, 1, 1]));
                assert_eq!(
                    e.to_string(),
                    "saved over chunks [-1, -1, -1]..[1, 1, 1], not the level's extent"
                );
            }
            r => panic!("{mode:?}: {:?}", r.map(|(_, h)| h)),
        }
    }
}

#[test]
fn inputs_round_trip_and_a_bench_applies_its_carves() {
    let inputs = [
        DigInput::Dig {
            origin: Fixed3([1, -2, 3]),
            dir: [256, -7, 0],
            radius: 5 * FIXED_ONE,
        },
        DigInput::Fill {
            origin: Fixed3([4, 5, -6]),
            dir: [0, 0, -256],
            radius: 3 * FIXED_ONE,
            material: 1,
        },
        DigInput::Bench {
            origin: [128, 128, 128],
            seed: 9,
        },
    ];
    let sizes: Vec<usize> = inputs.iter().map(|i| i.encode().len()).collect();
    assert_eq!(sizes, [57, 59, 33]);
    for i in inputs {
        assert_eq!(DigInput::decode(&i.encode()), Ok(i));
    }

    let (writer, _) = generate().into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, Box::new(DigLogic::default()), SEED);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    client.send_input(inputs[2].encode());
    let report = server.tick();
    assert_eq!(
        (report.applied + report.refused) as usize,
        BENCH_CARVES,
        "{report:?}"
    );
    let events = client.poll();
    let Some(Event::Logic { bytes, .. }) = events.last() else {
        panic!("{events:?}");
    };
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert_eq!(text.lines().count(), BENCH_CARVES);
    assert!(
        text.lines()
            .enumerate()
            .all(|(i, l)| l == format!("op {i} bench")),
        "{text}"
    );
}

/// The level's extent, as `--level` generates it.
fn level_extent() -> ChunkExtent {
    ChunkExtent::new([0, 0, 0], flythrough::cave::LEVEL_CHUNKS)
}

/// The seed of `--level --seed 1`.
const LEVEL_SEED: u64 = 1;

fn level() -> World {
    World::generate(
        level_extent(),
        &CaveSource::new(LEVEL_SEED, level_extent()),
        &cave_materials(),
    )
}

/// The centre of a chamber the session digs in solid rock 100 voxels above and 32 along -x
/// of the level's spawn: the box of 56 voxels around it holds rock and ore only.
const CHAMBER: [i32; 3] = [608, 640, 352];

/// The scripted session, one entry per tick, as the fly-through's keys would send it:
///
/// - tick 0: a dig from inside the rock at [`CHAMBER`], a sphere of radius 40;
/// - tick 1: `P`, the vault stamped where the ray along +y meets the chamber's wall;
/// - ticks 2 and 3: a ledge and the dig under it: a fill of radius 16 where the ray up meets
///   the ceiling (z = 393), then a dig of radius 22 from 10 voxels above that point, inside
///   the rock, which takes the blob's upper part and leaves its lower cap hanging free;
/// - ticks 4 to 23: 20 ticks of falling;
/// - tick 24: `R`;
/// - ticks 25 and 26: the same on the -x wall (entered at x = 568), the second dig;
/// - ticks 27 to 31: 5 ticks.
fn session_ticks() -> Vec<Vec<DigInput>> {
    let k = center_of_voxel(CHAMBER);
    let up = [0, 0, FIXED_ONE];
    let west = [-FIXED_ONE, 0, 0];
    let fill = |dir| DigInput::Fill {
        origin: k,
        dir,
        radius: 16 * FIXED_ONE,
        material: flythrough::cave::ROCK,
    };
    let cut = |origin, dir| DigInput::Dig {
        origin,
        dir,
        radius: 22 * FIXED_ONE,
    };
    let mut ticks = vec![
        vec![DigInput::Dig {
            origin: k,
            dir: up,
            radius: 40 * FIXED_ONE,
        }],
        vec![DigInput::Stamp {
            origin: k,
            dir: [0, FIXED_ONE, 0],
            prefab: flythrough::cave::vault().id(),
        }],
        vec![fill(up)],
        vec![cut(Fixed3([k.0[0], k.0[1], 403 * FIXED_ONE]), up)],
    ];
    ticks.extend((0..20).map(|_| Vec::new()));
    ticks.push(vec![DigInput::Crumble]);
    ticks.push(vec![fill(west)]);
    ticks.push(vec![cut(Fixed3([558 * FIXED_ONE, k.0[1], k.0[2]]), west)]);
    ticks.extend((0..5).map(|_| Vec::new()));
    ticks
}

/// The session on a fresh level through `logic`, on a server set up as the fly-through's
/// (the vault registered, the default support), with the log file `--save` writes, and the
/// logic's broadcast lines by tick.
fn run_session(logic: Box<dyn svet_net::Logic>) -> (World, LogFile, Vec<(usize, String)>) {
    let (writer, _) = level().into_writer();
    let world = Arc::clone(writer.world());
    let mut prefabs = PrefabRegistry::new();
    prefabs
        .register(Arc::new(flythrough::cave::vault()))
        .unwrap();
    let mut server = Server::with_prefabs(writer, prefabs, logic, LEVEL_SEED)
        .with_dynamics(Box::new(svet_physics::BodyWorld::default()));
    server.set_support(SupportSettings::default(), &[]);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world.clone(), near);
    let mut lines = Vec::new();
    for (tick, inputs) in session_ticks().iter().enumerate() {
        for input in inputs {
            client.send_input(input.encode());
        }
        let report = server.tick();
        assert_eq!(report.logic_error, None, "tick {tick}");
        for e in client.poll() {
            if let Event::Logic { bytes, .. } = e {
                for l in String::from_utf8(bytes).unwrap().lines() {
                    lines.push((tick, l.to_owned()));
                }
            }
        }
    }
    let file = LogFile {
        seed: LEVEL_SEED,
        source_version: CaveSource::new(LEVEL_SEED, level_extent()).version(),
        extent: level_extent(),
        ops: server.ops().clone(),
        inputs: server.inputs().clone(),
        prefabs: server.prefabs().subset(server.ops().prefab_ids()),
        materials: Vec::new(),
    };
    drop(server);
    drop(client);
    let world = Arc::into_inner(world).expect("the server and client are dropped");
    (world, file, lines)
}

/// The source the session runs through: the logic, the server, the world, the cave and its
/// material table.
const SESSION_SOURCES: &[&str] = &[
    "apps/flythrough/logic/src",
    "apps/flythrough/src/brick_halo.rs",
    "apps/flythrough/src/cave.rs",
    "apps/flythrough/src/scene.rs",
    "crates/svet-net/src",
    "crates/svet-physics/src",
    "crates/svet-world/src",
];

/// [`run_session`]'s save through `DigLogic`, from the disk cache (`support/fixtures.rs`):
/// keyed by the session's inputs, the level's seed, extent and cave version, and
/// [`SESSION_SOURCES`]; a save that does not decode is recorded again.
fn cached_session_file() -> LogFile {
    let mut h = Fnv1a::default();
    for (tick, inputs) in session_ticks().iter().enumerate() {
        h.write(&(tick as u64).to_le_bytes());
        for input in inputs {
            let bytes = input.encode();
            h.write(&(bytes.len() as u64).to_le_bytes());
            h.write(&bytes);
        }
    }
    h.write(&LEVEL_SEED.to_le_bytes());
    h.write(&u64::from(CaveSource::new(LEVEL_SEED, level_extent()).version()).to_le_bytes());
    for c in [level_extent().min.0, level_extent().max.0].concat() {
        h.write(&c.to_le_bytes());
    }
    h.write(&fixtures::source_key(SESSION_SOURCES).to_le_bytes());
    fixtures::cached(
        "replay-session",
        h.finish(),
        |f: &LogFile| f.encode(),
        |b| LogFile::decode(b).ok(),
        || run_session(Box::new(DigLogic::default())).1,
    )
}

/// The world hash after the scripted session on the seed-1 level. Blessed on Linux x86_64,
/// asserted on every arm.
const SESSION_HASH: u64 = 0x2efa_f35e_e5c8_d82d;

/// A session with a `P` stamp, a ledge that detaches as a rigid body, `Crumble` and a ledge
/// removed with rubble: every edit is an op in the log, and the save replays to the same world
/// from its ops and from its inputs.
#[test]
#[ignore = "soak"]
fn a_stamp_and_a_collapse_replay_from_the_save() {
    let (world, file, lines) = run_session(Box::new(DigLogic::default()));
    let live = world.voxel_hash();
    let at = |tick: usize| -> Vec<&str> {
        lines
            .iter()
            .filter(|(t, _)| *t == tick)
            .map(|(_, l)| l.as_str())
            .collect()
    };
    assert_eq!(at(0), ["op 0 carved"]);
    assert_eq!(at(1), ["op 0 stamped"]);
    assert_eq!(at(3), ["op 0 carved", "region 8 1:1248", "op 1 detached"]);
    assert!(at(4).contains(&"op 0 stepped"));
    assert!(at(24).contains(&"collapse: remove unsupported regions with rubble"));
    assert!(at(26).iter().any(|l| l.contains("region 12 1:1602")));

    // Every edit is in the log: five edits, the stamp, the detach, body steps and the removal.
    let kinds =
        file.ops
            .entries()
            .iter()
            .filter_map(LogEntry::op)
            .fold([0usize; 6], |mut n, op| {
                n[match op {
                    Op::Edit(_) => 0,
                    Op::Stamp { .. } => 1,
                    Op::Detach { .. } => 2,
                    Op::Remove { .. } => 3,
                    Op::BodyStep { .. } => 4,
                    _ => 5,
                }] += 1;
                n
            });
    assert_eq!(kinds[0], 5);
    assert_eq!(kinds[1], 1);
    assert_eq!(kinds[2], 1);
    assert_eq!(kinds[3], 1);
    assert!(kinds[4] >= 1);
    assert_eq!(kinds[5], 0);
    // The header carries the vault the stamp names: its 12-byte size, then 8 stored bricks of
    // 1089 encoded bytes each (a tag, 512 `u16` materials and 8 mask words), plus the 4-byte
    // materials count (LOG_FORMAT 4).
    assert_eq!(file.prefabs.len(), 1);
    assert_eq!(file.header_len(), 60 + 4 + 8 + 8_724 + 4);

    let path = write(&file, "session.log");
    let (_, by_ops) = replay_file(&path, Replay::Ops, level_extent()).unwrap();
    let (_, by_inputs) = replay_file(&path, Replay::Inputs, level_extent()).unwrap();
    assert_eq!(by_ops, live);
    assert_eq!(by_inputs, live);
    println!("session hash {live:#018x}");
    assert_eq!(live, SESSION_HASH);
}

/// The same session through the logic component: the same save, byte for byte.
#[cfg(feature = "wasm")]
#[test]
fn the_session_through_the_component_saves_the_same_bytes() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(flythrough::DEFAULT_COMPONENT);
    assert!(
        path.is_file(),
        "{} is missing: run scripts/build-guests.sh first",
        path.display()
    );
    let component = flythrough::LogicChoice::Wasm(path)
        .load()
        .expect("the flythrough-logic component loads");
    let (world, file, lines) = run_session(component);
    let (native_world, native_file, native_lines) = run_session(Box::new(DigLogic::default()));
    assert_eq!(file.encode(), native_file.encode());
    assert_eq!(lines, native_lines);
    assert_eq!(world.voxel_hash(), native_world.voxel_hash());
    assert_eq!(world.voxel_hash(), SESSION_HASH);
}

fn keep_scene(stone: svet_world::MaterialId) -> std::sync::Arc<svet_assets::VoxScene> {
    use svet_assets::{Stage, VoxScene};
    use svet_world::{Prefab, Rot, VoxelCoord};

    // `base` spans z = 12..24 (clearing coarse cell cz = 2 cleanly when demolished), with
    // `cap` resting above it at z = 24..30 (cz = 3).
    let base = std::sync::Arc::new(Prefab::uniform([6, 6, 12], stone));
    let cap = std::sync::Arc::new(Prefab::uniform([8, 8, 6], stone));
    std::sync::Arc::new(VoxScene {
        prefabs: vec![base, cap],
        placements: vec![
            (0, VoxelCoord([1, 1, 0]), Rot::IDENTITY),
            (1, VoxelCoord([0, 0, 12]), Rot::IDENTITY),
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
        bounds: ([0, 0, 0], [7, 7, 17]),
    })
}

fn demolish_and_collapse(
    server: &mut svet_net::Server,
    client: &mut svet_net::Client,
    batches: impl IntoIterator<Item = Vec<svet_world::Op>>,
) -> usize {
    use flythrough::structures::collapse_after_erases;
    use svet_net::Event;
    use svet_world::{Op, OpResult, StampPolicy};

    let mut detached = 0usize;
    for batch in batches {
        for op in batch {
            server.submit(op);
        }
        server.tick();
        let mut erase_aabbs = Vec::new();
        for ev in client.poll() {
            if let Event::Applied {
                op:
                    Op::Stamp {
                        policy: StampPolicy::Erase,
                        ..
                    },
                result: OpResult::Edit(r),
                ..
            } = ev
                && let Some(aabb) = r.aabb
            {
                erase_aabbs.push(aabb);
            }
        }
        for cop in collapse_after_erases(server.world(), server.coarse(), &erase_aabbs, true, 1) {
            server.submit(cop);
        }
        server.tick();
        for ev in client.poll() {
            if let Event::Applied {
                result: OpResult::Detach(d),
                ..
            } = ev
                && d.body_id != 0
            {
                detached += 1;
            }
        }
    }
    detached
}

/// Plan 0084 Phase 3: a multi-tick staged build using `reveal` (`StampPolicy::IntoAir` +
/// wire kind `11` slab `region`), an intermediate wall carve, a hillside `foundation` stamp,
/// and `demolish` (`Erase` + `Op::Detach` + `Op::BodyStep`) round-trips through `LogFile` and
/// replays to the exact live world hash and rigid-body state hash.
#[test]
fn staged_build_carve_foundation_and_demolish_replays_identically() {
    use flythrough::structures::{StagedStructure, foundation_op};
    use svet_net::{NoLogic, Server};
    use svet_world::{
        AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, InputLog, LogFile, Mode, Op,
        PrefabRegistry, VoxelCoord, World,
    };

    let mut table = flythrough::cave_materials();
    let stone = table.push(svet_world::Material::named("masonry"));
    let scene = keep_scene(stone);

    // Stepped hillside: z < 12 for x < 28, z < 8 for x >= 28 -> east half of base overhangs air.
    let hill = FnSource(|[x, _, z]: [i32; 3]| {
        if z < if x < 28 { 12 } else { 8 } {
            1
        } else {
            AIR
        }
    });
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let make_world = || World::generate(extent, &hill, &table);

    let (writer, _r) = make_world().into_writer();
    let live_world = std::sync::Arc::clone(writer.world());
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(svet_physics::BodyWorld::default()));
    let mut server = Server::new(writer, Box::new(NoLogic), 9).with_dynamics(Box::new(
        flythrough::entities::bodies::SharedDynamics(std::sync::Arc::clone(&bodies)),
    ));
    server.set_support(svet_world::SupportSettings::default(), &[]);
    let (near, far) = svet_net::mem_pair();
    server.attach(far);
    let mut client = svet_net::Client::shared(std::sync::Arc::clone(server.world()), near);

    let mut reg = PrefabRegistry::new();
    for p in &scene.prefabs {
        server.register_prefab(p.clone()).unwrap();
        reg.register(p.clone()).unwrap();
    }

    let offset = [24, 24, 12];
    let (fp, fop) = foundation_op(&live_world, &scene, offset, 0, stone).expect("foundation");
    let forig = match fop {
        Op::Stamp { origin, .. } => origin,
        _ => unreachable!(),
    };
    server.register_prefab(fp.clone()).unwrap();
    reg.register(fp.clone()).unwrap();
    server.submit(fop);
    server.tick();
    let _ = client.poll();
    // Foundation only grounds base-footprint columns (z = 8..12) and never builds a skirt
    // beneath the overhanging cap rim at x = 31.
    assert_eq!(live_world.material_at(VoxelCoord([31, 27, 10])), Some(AIR));
    assert_eq!(
        live_world.material_at(VoxelCoord([29, 27, 10])),
        Some(stone)
    );

    let mut staged = StagedStructure {
        name: "keep".into(),
        scene,
        offset,
        quarters: 0,
        built_stages: 0,
        foundation: Some((fp, forig)),
    };
    let run_batches =
        |batches: Vec<Vec<Op>>, server: &mut Server, client: &mut svet_net::Client| {
            for batch in batches {
                for op in batch {
                    server.submit(op);
                }
                server.tick();
                let _ = client.poll();
            }
        };
    // Stage 0 via reveal (slab = 2), intermediate wall carve, then stage 1 via reveal.
    run_batches(
        staged.reveal_next_stage_ops(2).unwrap().2,
        &mut server,
        &mut client,
    );
    server.submit(Op::Edit(EditOp::box_(
        Fixed3([26 * FIXED_ONE, 26 * FIXED_ONE, 14 * FIXED_ONE]),
        Fixed3([28 * FIXED_ONE, 28 * FIXED_ONE, 16 * FIXED_ONE]),
        Mode::Carve,
    )));
    server.tick();
    let _ = client.poll();
    run_batches(
        staged.reveal_next_stage_ops(2).unwrap().2,
        &mut server,
        &mut client,
    );
    assert_eq!(live_world.material_at(VoxelCoord([26, 26, 14])), Some(AIR));

    // Place a player rock block (`8x8x8`, 2 coarse cells <= MAX_DETACH_CELLS) resting on top
    // of the keep's roof (`z = 30..38`), preserved by `StampPolicy::Erase` so top-down
    // demolition detaches it cleanly via `Op::Detach` + `Op::BodyStep`.
    server.submit(Op::Edit(EditOp::box_(
        Fixed3([24 * FIXED_ONE, 24 * FIXED_ONE, 30 * FIXED_ONE]),
        Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 38 * FIXED_ONE]),
        Mode::Fill(1),
    )));
    server.tick();
    let _ = client.poll();

    // Demolish the entire keep top-down (`cap` -> `base` -> `foundation` last); erasing the
    // roof and upper base beneath the player rock block triggers `Op::Detach`.
    let detached_bodies = demolish_and_collapse(&mut server, &mut client, staged.demolish_ops(2));
    assert!(
        detached_bodies >= 1,
        "top-down demolish must detach the unsupported player roof block"
    );
    server.submit(Op::BodyStep { ticks: 4 });
    server.tick();
    let _ = client.poll();

    assert!(
        !bodies.lock().unwrap().bodies().is_empty(),
        "live BodyWorld must hold detached debris before comparing hashes"
    );
    let live_hash = live_world.voxel_hash();
    let live_body_hash = bodies.lock().unwrap().state_hash();

    let save = LogFile {
        seed: 9,
        source_version: 1,
        extent,
        ops: server.ops().clone(),
        inputs: InputLog::new(),
        prefabs: reg.subset(server.ops().prefab_ids()),
        materials: Vec::new(),
    };
    let decoded = LogFile::decode(&save.encode()).expect("LogFile with kind 11 decodes");
    let (mut replay_w, _rr) = make_world().into_writer();
    let mut replay_bodies = svet_physics::BodyWorld::default();
    let results = decoded.replay(&mut replay_w, Some(&mut replay_bodies));
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert!(
        !replay_bodies.bodies().is_empty(),
        "replayed BodyWorld must hold the same detached debris"
    );
    assert_eq!(replay_w.world().voxel_hash(), live_hash);
    assert_eq!(replay_bodies.state_hash(), live_body_hash);
}

/// `--save`'s write: the save lands whole and leaves no `.tmp` beside it; a copy cut inside
/// an op entry is refused at that entry's start, and the entries before the cut decode and
/// replay onto the level.
#[test]
fn a_save_leaves_no_tmp_and_a_cut_save_keeps_its_whole_entries() {
    let file = cached_session_file();
    let dir = temp_path("save-durable");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.log");
    flythrough::write_log_file(&path, &file).unwrap();
    let names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, [std::ffi::OsString::from("session.log")]);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(LogFile::decode(&bytes).unwrap(), file);

    let head = file.header_len();
    let mut starts = vec![head];
    for e in file.ops.entries() {
        let mut b = Vec::new();
        e.encode(&mut b);
        starts.push(starts.last().unwrap() + b.len());
    }
    let n = file.ops.entries().len();
    assert!(n >= 3, "{n} op entries");
    let k = n / 2;
    let cut = starts[k] + 5;
    assert_eq!(
        LogFile::decode(&bytes[..cut]),
        Err(WireError::Truncated { at: starts[k] })
    );
    let kept = OpLog::decode(&bytes[head..starts[k]]).unwrap();
    assert_eq!(kept.entries(), &file.ops.entries()[..k]);
    let mut bw = svet_physics::BodyWorld::default();
    let results = level()
        .into_writer()
        .0
        .replay_with_dynamics(&kept, &file.prefabs, &mut bw);
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan 0192 Phase 2: baking a posed `dead` spider (`death` clip at end tick `36`, `Playback::ended`)
/// onto a solid rock floor with a raised rock step stamps only air cells via `StampPolicy::IntoAir`
/// (wire kind `11`, `EditResult::skipped > 0`, floor rock untouched), exposes `entity: into the world`
/// over `svet-inspect`, and replays from `LogFile` to an identical world hash.
#[test]
fn dead_spider_into_air_world_stamp_preserves_floor_and_replays_identically() {
    use std::path::Path;

    use flythrough::cave::ROCK;
    use flythrough::entities::library;
    use flythrough::hud::menu::start_state;
    use flythrough::inspect::{Session, Sink};
    use flythrough::showcase_materials;
    use flythrough::toggles::Act;
    use flythrough::viewer::{Viewer, placed};
    use svet_entity::{Coverage, Playback, bake_pose, sample};
    use svet_net::{Client, Event, NoLogic, Server, mem_pair};
    use svet_world::{
        AIR, ChunkExtent, FnSource, InputLog, LogFile, Op, OpResult, PrefabRegistry, Rot,
        StampPolicy, VoxelCoord, World,
    };

    // Check `svet-inspect` `act\tentity: into the world` (and canonical `entity into the world`)
    // gating and dispatch (+0 CLI flags).
    let args = flythrough::cli::parse_args_from(Vec::<String>::new()).expect("parses");
    let (m, v) = start_state(&args);
    let mut host = Sink::new(m, v);
    let mut sess = Session::default();
    let mut reply = Vec::new();
    sess.handle("act\tentity: into the world", &mut host, &mut reply);
    assert_eq!(
        reply,
        ["err\t2\tentity into the world: needs a placed entity"]
    );
    host.view.placed = true;
    reply.clear();
    sess.handle("act\tentity: into the world", &mut host, &mut reply);
    assert_eq!(reply, ["ok\tentity into the world"]);
    reply.clear();
    sess.handle("act\tentity into the world", &mut host, &mut reply);
    assert_eq!(reply, ["ok\tentity into the world"]);
    assert_eq!(host.acts, [Act::EntityIntoWorld, Act::EntityIntoWorld]);

    let table = library::with_entity_materials(&showcase_materials());
    let rig_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/entities/spider/spider.rig");
    let mut viewer = Viewer::open(&rig_path, Some("death".into())).expect("spider.rig opens");
    assert_eq!(viewer.build_pending(&table), None, "spider.rig builds");
    let loaded = viewer.loaded.expect("spider loaded");

    let (_, death_clip) = loaded
        .clips
        .iter()
        .find(|(n, _)| n == "death")
        .expect("spider has death clip");
    let end_tick = u64::from(death_clip.length());
    let pb = Playback {
        clip: Arc::clone(death_clip),
        start_tick: 0,
        rate: 256,
    };
    assert!(pb.ended(end_tick));
    let dead_idx = loaded
        .variant_index("dead")
        .expect("spider has dead variant");
    assert_eq!(dead_idx, 2);

    // Solid rock floor (`z < 12`) with a raised rock outcrop (`[28..38, 28..38, 12..16]`) under
    // the collapsed spider so `IntoAir` skips rock cells while filling air cells.
    let is_rock = |[x, y, z]: [i32; 3]| {
        z < 12 || ((28..38).contains(&x) && (28..38).contains(&y) && (12..16).contains(&z))
    };
    let floor = FnSource(|p: [i32; 3]| if is_rock(p) { ROCK } else { AIR });
    let extent = ChunkExtent::new([0, 0, 0], [2, 2, 1]);
    let make_world = || World::generate(extent, &floor, &table);

    let death_end = sample(&loaded.model, &loaded.rest, death_clip, end_tick);
    let pose = placed(&death_end, [32.0, 32.0, 11.0], 0.35);
    let baked = bake_pose(&loaded.model, &pose, dead_idx, Coverage::Half).expect("spider bakes");
    assert!(baked.prefab.written_count() > 200);

    let (writer, _res) = make_world().into_writer();
    let live_world = Arc::clone(writer.world());
    let before_hash = live_world.voxel_hash();
    let mut server = Server::new(writer, Box::new(NoLogic), 192);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(Arc::clone(server.world()), near);

    let prefab = Arc::new(baked.prefab);
    let prefab_id = prefab.id();
    server.register_prefab(prefab.clone()).unwrap();
    client.register_prefab(prefab.clone()).unwrap();

    let op = Op::Stamp {
        prefab: prefab_id,
        origin: baked.origin,
        rot: Rot::IDENTITY,
        policy: StampPolicy::IntoAir,
        region: None,
    };
    server.submit(op);
    server.tick();
    let events = client.poll();
    let [
        Event::Applied {
            result: OpResult::Edit(r),
            ..
        },
    ] = &events[..]
    else {
        panic!("expected applied IntoAir stamp, got {events:?}");
    };
    assert!(
        r.skipped > 0,
        "IntoAir stamp intersecting floor/outcrop must skip rock cells: {r:?}"
    );
    assert_eq!(
        r.changed_from.len(),
        1,
        "IntoAir stamp must only replace AIR: {:?}",
        r.changed_from
    );
    assert_eq!(r.changed_from[0].0, AIR);
    assert!(r.changed_from[0].1 > 100);
    assert_eq!(
        r.changed_from[0].1 as usize + r.skipped as usize,
        prefab.written_count(),
        "every masked voxel is either written into air or skipped over rock"
    );

    // Confirm wire kind 11 (`OP_STAMP_POLICY`) in the encoded op entry (`12 B` tick+seq header,
    // then kind byte `11`).
    let mut raw_entry = Vec::new();
    server.ops().entries()[0].encode(&mut raw_entry);
    assert_eq!(
        raw_entry[12], 11,
        "IntoAir stamp must encode as wire kind 11"
    );

    // Verify every generated rock voxel in the stamp's neighborhood stayed untouched `ROCK`.
    let sz = prefab.size().map(|s| s as i32);
    for z in (baked.origin.0[2] - 1)..=(baked.origin.0[2] + sz[2]) {
        for y in (baked.origin.0[1] - 1)..=(baked.origin.0[1] + sz[1]) {
            for x in (baked.origin.0[0] - 1)..=(baked.origin.0[0] + sz[0]) {
                if is_rock([x, y, z]) {
                    assert_eq!(
                        live_world.material_at(VoxelCoord([x, y, z])),
                        Some(ROCK),
                        "rock voxel [{x}, {y}, {z}] overwritten"
                    );
                }
            }
        }
    }

    let live_hash = live_world.voxel_hash();
    assert_ne!(live_hash, before_hash);

    // Round-trip through `LogFile` bytes and verify identical replay world hash.
    let mut reg = PrefabRegistry::new();
    reg.register(prefab).unwrap();
    let save = LogFile {
        seed: 192,
        source_version: 1,
        extent,
        ops: server.ops().clone(),
        inputs: InputLog::new(),
        prefabs: reg.subset(server.ops().prefab_ids()),
        materials: live_world.appended_materials(),
    };
    let decoded = LogFile::decode(&save.encode()).expect("LogFile with spider corpse decodes");
    let (mut replay_w, _r2) = make_world().into_writer();
    let results = decoded.replay(&mut replay_w, None);
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(replay_w.world().voxel_hash(), live_hash);
}

mod reading {
    use std::path::Path;

    use flythrough::cave::ROCK;
    use flythrough::entities::library;
    use flythrough::now;
    use flythrough::showcase_materials;
    use flythrough::viewer::{Viewer, placed};
    use svet_entity::{Coverage, bake_pose, sample};
    use svet_world::{AIR, ChunkExtent, FnSource, Rot, StampPolicy, World};

    /// Plan 0192 Phase 2 budget reading (`docs/nfr.md` §4 Edits & §3 Save size): release timing
    /// for 14-part posed `dead` spider (`death` clip end tick `36`) `svet_entity::bake_pose` +
    /// `WorldWriter::stamp_with(..., StampPolicy::IntoAir, None)` plus RAM and wire `Prefab`
    /// sizes.
    #[test]
    #[ignore]
    fn spider_bake_and_stamp_release() {
        let table = library::with_entity_materials(&showcase_materials());
        let rig_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/entities/spider/spider.rig");
        let mut viewer = Viewer::open(&rig_path, Some("death".into())).expect("spider.rig opens");
        assert_eq!(viewer.build_pending(&table), None);
        let loaded = viewer.loaded.expect("spider loaded");
        assert_eq!(loaded.model.parts().len(), 14);
        let (_, death_clip) = loaded
            .clips
            .iter()
            .find(|(n, _)| n == "death")
            .expect("death clip");
        let end_tick = u64::from(death_clip.length());
        let dead_idx = loaded.variant_index("dead").expect("dead variant");
        let death_end = sample(&loaded.model, &loaded.rest, death_clip, end_tick);
        let pose = placed(&death_end, [32.0, 32.0, 11.0], 0.35);

        let is_rock = |[x, y, z]: [i32; 3]| {
            z < 12 || ((28..38).contains(&x) && (28..38).contains(&y) && (12..16).contains(&z))
        };
        let floor = FnSource(|p: [i32; 3]| if is_rock(p) { ROCK } else { AIR });
        let extent = ChunkExtent::new([0, 0, 0], [2, 2, 1]);

        const WARMUP: usize = 3;
        const RUNS: usize = 25;
        let mut worlds: Vec<_> = (0..(WARMUP + RUNS))
            .map(|_| World::generate(extent, &floor, &table).into_writer().0)
            .collect();

        let mut bake_ms = Vec::with_capacity(RUNS);
        let mut stamp_ms = Vec::with_capacity(RUNS);
        let mut total_ms = Vec::with_capacity(RUNS);
        let mut last_baked = None;
        let mut last_res = None;

        for (i, writer) in worlds.iter_mut().enumerate() {
            let t0 = now();
            let baked = bake_pose(&loaded.model, &pose, dead_idx, Coverage::Half).unwrap();
            let t1 = now();
            let res = writer
                .stamp_with(
                    &baked.prefab,
                    baked.origin,
                    Rot::IDENTITY,
                    StampPolicy::IntoAir,
                    None,
                )
                .unwrap();
            let t2 = now();
            if i >= WARMUP {
                bake_ms.push((t1 - t0).as_secs_f64() * 1000.0);
                stamp_ms.push((t2 - t1).as_secs_f64() * 1000.0);
                total_ms.push((t2 - t0).as_secs_f64() * 1000.0);
            }
            last_baked = Some(baked);
            last_res = Some(res);
        }

        bake_ms.sort_by(f64::total_cmp);
        stamp_ms.sort_by(f64::total_cmp);
        total_ms.sort_by(f64::total_cmp);
        let p50 = |v: &[f64]| v[v.len() / 2];
        let p95 = |v: &[f64]| v[(v.len() * 95) / 100];

        let baked = last_baked.unwrap();
        let res = last_res.unwrap();
        let mut wire = Vec::new();
        baked.prefab.encode(&mut wire);
        assert_eq!(wire.len(), baked.prefab.encoded_len());

        println!(
            "spider_bake_and_stamp_release: parts=14 size={:?} solid_voxels={} brick_counts={:?} \
             ram_bytes={} encoded_bytes={} into_air_written={} into_air_skipped={} \
             bake_p50_ms={:.3} bake_p95_ms={:.3} stamp_p50_ms={:.3} stamp_p95_ms={:.3} \
             total_p50_ms={:.3} total_p95_ms={:.3}",
            baked.prefab.size(),
            baked.prefab.written_count(),
            baked.prefab.brick_counts(),
            baked.prefab.bytes(),
            baked.prefab.encoded_len(),
            res.changed_from
                .iter()
                .map(|&(_, n)| u64::from(n))
                .sum::<u64>(),
            res.skipped,
            p50(&bake_ms),
            p95(&bake_ms),
            p50(&stamp_ms),
            p95(&stamp_ms),
            p50(&total_ms),
            p95(&total_ms),
        );
        assert!(
            p50(&total_ms) < 5.0,
            "14-part spider bake + IntoAir stamp p50 {:.3} ms exceeded 5.0 ms target",
            p50(&total_ms)
        );
    }
}
