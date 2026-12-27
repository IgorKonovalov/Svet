//! The fly-through's logic, native and as a component (ADR-0010): the same save re-simulates
//! to the same world through either, and the same bench applies the same ops. Needs the
//! `wasm` feature and the component `scripts/build-guests.sh` builds.

use std::path::PathBuf;
use std::sync::Arc;

use flythrough::cave::CaveSource;
use flythrough::logic::{BENCH_CARVES, DigInput, DigLogic, MAX_DETACH_CELLS, MAX_PARTITION_CELLS};
use flythrough::{LogicChoice, Mode as Replay, cave_materials, replay_file_with};
use svet_net::{Client, Event, Logic, Server, mem_pair};
use svet_world::*;

use flythrough::test_support::vectors;
use vectors::dig_inputs;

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

/// `target/guests/flythrough-logic.wasm` under the workspace root, loaded. Panics, naming the
/// script, when the component has not been built: a missing component fails the test rather
/// than skipping it.
fn component() -> Box<dyn Logic> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(flythrough::DEFAULT_COMPONENT);
    assert!(
        path.is_file(),
        "{} is missing: run scripts/build-guests.sh first",
        path.display()
    );
    LogicChoice::Wasm(path)
        .load()
        .expect("the flythrough-logic component loads")
}

/// A server on a fresh cave running `logic`, fed `ticks` of inputs by one shared client;
/// returns the server and every event the client received.
fn drive(logic: Box<dyn Logic>, ticks: &[Vec<DigInput>]) -> (Server, Vec<Event>) {
    let (writer, _) = generate().into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, logic, SEED);
    assert_eq!(server.init_error(), None);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    let mut events = Vec::new();
    for batch in ticks {
        for input in batch {
            client.send_input(input.encode());
        }
        let report = server.tick();
        assert_eq!(report.logic_error, None);
        events.extend(client.poll());
    }
    (server, events)
}

#[test]
fn twenty_digs_replay_to_the_same_hash_natively_and_as_a_component() {
    let ticks: Vec<Vec<DigInput>> = dig_inputs().chunks(4).map(<[_]>::to_vec).collect();
    let (native, native_events) = drive(Box::new(DigLogic::default()), &ticks);
    assert_eq!(native.ops().len(), 20);
    let live = native.world().voxel_hash();
    assert_ne!(live, generate().voxel_hash());

    // The live session through the component requests the same ops.
    let (wasm, wasm_events) = drive(component(), &ticks);
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(wasm.world().voxel_hash(), live);

    let file = LogFile {
        seed: SEED,
        source_version: CaveSource::new(SEED, extent()).version(),
        extent: extent(),
        ops: native.ops().clone(),
        inputs: native.inputs().clone(),
        prefabs: PrefabRegistry::new(),
        materials: Vec::new(),
    };
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("component-digs.log");
    let mut f = std::fs::File::create(&path).unwrap();
    file.write_to(&mut f).unwrap();

    let (_, by_native) = replay_file_with(
        &path,
        Replay::Inputs,
        extent(),
        Box::new(DigLogic::default()),
    )
    .unwrap();
    let (_, by_component) = replay_file_with(&path, Replay::Inputs, extent(), component()).unwrap();
    assert_eq!(by_native, live);
    assert_eq!(by_component, live);
}

#[test]
fn a_bench_applies_the_same_ops_natively_and_as_a_component() {
    let ticks = vec![vec![DigInput::Bench {
        origin: [128, 128, 128],
        seed: 9,
    }]];
    let (native, native_events) = drive(Box::new(DigLogic::default()), &ticks);
    let (wasm, wasm_events) = drive(component(), &ticks);
    assert_eq!(native.ops().len(), BENCH_CARVES);
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(wasm.world().voxel_hash(), native.world().voxel_hash());
}

/// A host that carves for any edit, reports one region after it, and answers detach,
/// body-step and settle with the results it holds, of whatever kind.
struct Answers {
    detach: OpResult,
    step: OpResult,
    settle: OpResult,
}

impl svet_net::Host for Answers {
    fn apply(&mut self, op: Op) -> Result<OpResult, EditError> {
        Ok(match op {
            Op::Detach { .. } => self.detach.clone(),
            Op::BodyStep { .. } => self.step.clone(),
            Op::Settle { .. } => self.settle.clone(),
            _ => OpResult::Edit(EditResult {
                changed_from: vec![(3, 1)],
                touched: Vec::new(),
                aabb: Some((VoxelCoord([0; 3]), VoxelCoord([7; 3]))),
                skipped: 0,
            }),
        })
    }

    fn material_at(&self, _v: VoxelCoord) -> Option<MaterialId> {
        None
    }

    fn raycast(&self, _origin: Fixed3, _dir: [i64; 3], _max: i64) -> Option<Hit> {
        None
    }

    fn count_in_box(&self, _lo: VoxelCoord, _hi: VoxelCoord) -> Vec<(MaterialId, u64)> {
        Vec::new()
    }

    fn unsupported(&self, _changed: &[CellCoord]) -> Vec<Region> {
        vec![Region {
            cells: vec![CellCoord([0, 0, 1])],
            counts: vec![(3, 512)],
            aabb: (VoxelCoord([0, 0, 8]), VoxelCoord([7, 7, 15])),
        }]
    }
}

/// As a component, a detach or settle answered with a result of the wrong kind is refused in
/// the logic's lines, as natively, and the component does not trap.
#[test]
fn the_component_refuses_a_result_of_the_wrong_kind_without_trapping() {
    let dig = DigInput::Dig {
        origin: Fixed3([0; 3]),
        dir: [256, 0, 0],
        radius: FIXED_ONE,
    };
    let input = svet_net::ClientInput {
        client: 0,
        bytes: dig.encode(),
    };

    let mut host = Answers {
        detach: OpResult::Pile(PileResult::default()),
        step: OpResult::Pile(PileResult::default()),
        settle: OpResult::Pile(PileResult::default()),
    };
    let mut logic = component();
    logic.init(&mut host, 0);
    assert_eq!(logic.take_error(), None);
    let out = logic.tick(&mut host, 0, std::slice::from_ref(&input));
    assert_eq!(logic.take_error(), None, "the component trapped");
    let lines: Vec<String> = String::from_utf8(out.broadcast)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        [
            "op 0 carved",
            "region 1 3:512",
            "op 1 detached",
            "detach refused: the host answered a detach with a pile result"
        ]
    );

    let mut host = Answers {
        detach: OpResult::Detach(DetachResult {
            body_id: 7,
            detached: vec![(3, 512)],
            ..DetachResult::default()
        }),
        step: OpResult::BodyStep(BodyStepResult {
            active_bodies: 0,
            pending_settle: vec![7],
            ..BodyStepResult::default()
        }),
        settle: OpResult::Pile(PileResult::default()),
    };
    let mut logic = component();
    logic.init(&mut host, 0);
    assert_eq!(logic.take_error(), None);
    let _ = logic.tick(&mut host, 0, &[input]);
    assert_eq!(logic.take_error(), None);
    let out = logic.tick(&mut host, 1, &[]);
    assert_eq!(logic.take_error(), None, "the component trapped");
    let lines: Vec<String> = String::from_utf8(out.broadcast)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        [
            "op 0 stepped",
            "op 1 settled",
            "settle refused: the host answered a settle with a pile result"
        ]
    );
}

#[test]
fn a_beach_dig_floods_at_sea_level_identically_natively_and_as_a_component() {
    let source = atoll::AtollSource::standalone(1);
    let rows = source.rows;
    let mid_q = [
        (source.atoll.sandbars[0].a[0] + source.atoll.sandbars[0].b[0]) / 2,
        (source.atoll.sandbars[0].a[1] + source.atoll.sandbars[0].b[1]) / 2,
    ];
    let bar_xy = source.atoll.unwarped_xy(mid_q);
    let bc = [
        bar_xy[0].div_euclid(CHUNK_EDGE),
        bar_xy[1].div_euclid(CHUNK_EDGE),
    ];
    let ext = ChunkExtent::new([bc[0] - 1, bc[1] - 1, -1], [bc[0] + 2, bc[1] + 2, 1]);
    let base_world = || World::generate(ext, &source, &atoll::materials());

    let ticks = vec![
        vec![DigInput::SeaLevel {
            z: atoll::SEA_LEVEL_Z,
            water: rows.water,
        }],
        vec![DigInput::Dig {
            origin: Fixed3([
                i64::from(bar_xy[0]) * FIXED_ONE + FIXED_ONE / 2,
                i64::from(bar_xy[1]) * FIXED_ONE + FIXED_ONE / 2,
                16 * FIXED_ONE,
            ]),
            dir: [0, 0, -FIXED_ONE],
            radius: 12 * FIXED_ONE,
        }],
    ];

    let run_with = |logic: Box<dyn Logic>| {
        let (writer, _) = base_world().into_writer();
        let world = Arc::clone(writer.world());
        let mut server = Server::new(writer, logic, 1);
        assert_eq!(server.init_error(), None);
        let (near, far) = mem_pair();
        server.attach(far);
        let mut client = Client::shared(world, near);
        let mut events = Vec::new();
        for batch in &ticks {
            for input in batch {
                client.send_input(input.encode());
            }
            let report = server.tick();
            assert_eq!(report.logic_error, None);
            events.extend(client.poll());
        }
        (server, events)
    };

    let (native, native_events) = run_with(Box::<DigLogic>::default());
    let (wasm, wasm_events) = run_with(component());
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(wasm.world().voxel_hash(), native.world().voxel_hash());
    for z in -4..=atoll::SEA_LEVEL_Z {
        assert_eq!(
            native.world().material_at([bar_xy[0], bar_xy[1], z]),
            Some(rows.water),
            "beach pit voxel z={z} must flood with water"
        );
    }
    for z in (atoll::SEA_LEVEL_Z + 1)..=4 {
        assert_eq!(
            native.world().material_at([bar_xy[0], bar_xy[1], z]),
            Some(AIR),
            "beach pit voxel z={z} above SEA_LEVEL_Z must remain AIR"
        );
    }
}

/// An unsupported region between `MAX_DETACH_CELLS + 1` and `MAX_PARTITION_CELLS` partitions
/// into bounded `Op::Detach` rigid sub-bodies (ADR-0139), while a mega-structure region above
/// `MAX_PARTITION_CELLS` falls back to `Op::Remove`, identically across native and Wasm.
#[test]
fn the_component_partitions_oversized_region_and_falls_back_past_mega_cap() {
    struct OversizedHost {
        n_cells: usize,
        ops: Vec<Op>,
    }

    impl svet_net::Host for OversizedHost {
        fn apply(&mut self, op: Op) -> Result<OpResult, EditError> {
            let res = match &op {
                Op::Remove { cells, .. } => {
                    if cells.len() > svet_world::WorldLimits::DEFAULT.region_cells_max as usize {
                        return Err(EditError::OutOfRange {
                            what: svet_world::Field::RegionCells,
                        });
                    }
                    OpResult::Remove(RemoveResult::default())
                }
                Op::Detach { .. } => OpResult::Detach(DetachResult {
                    body_id: (self.ops.len() + 1) as u32,
                    ..Default::default()
                }),
                _ => OpResult::Edit(EditResult {
                    changed_from: vec![(3, 1)],
                    touched: Vec::new(),
                    aabb: Some((VoxelCoord([0; 3]), VoxelCoord([7; 3]))),
                    skipped: 0,
                }),
            };
            self.ops.push(op);
            Ok(res)
        }

        fn material_at(&self, _v: VoxelCoord) -> Option<MaterialId> {
            None
        }

        fn raycast(&self, _origin: Fixed3, _dir: [i64; 3], _max: i64) -> Option<Hit> {
            None
        }

        fn count_in_box(&self, _lo: VoxelCoord, _hi: VoxelCoord) -> Vec<(MaterialId, u64)> {
            Vec::new()
        }

        fn unsupported(&self, _changed: &[CellCoord]) -> Vec<Region> {
            let n = self.n_cells;
            let cells = (0..n)
                .map(|i| CellCoord([(i % 8) as i32, ((i / 8) % 8) as i32, 1 + (i / 64) as i32]))
                .collect();
            vec![Region {
                cells,
                counts: vec![(3, (n as u32) * 512)],
                aabb: (VoxelCoord([0, 0, 8]), VoxelCoord([63, 63, 15])),
            }]
        }
    }

    let dig = DigInput::Dig {
        origin: Fixed3([0; 3]),
        dir: [256, 0, 0],
        radius: FIXED_ONE,
    };
    let input = svet_net::ClientInput {
        client: 0,
        bytes: dig.encode(),
    };

    let run = |n_cells: usize, mut logic: Box<dyn Logic>| -> (Vec<Op>, Vec<String>) {
        let mut host = OversizedHost {
            n_cells,
            ops: Vec::new(),
        };
        logic.init(&mut host, 0);
        assert_eq!(logic.take_error(), None);
        let out = logic.tick(&mut host, 0, std::slice::from_ref(&input));
        assert_eq!(logic.take_error(), None, "the logic trapped");
        let lines = String::from_utf8(out.broadcast)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        (host.ops, lines)
    };

    // 1. `MAX_DETACH_CELLS + 1` (49 cells) partitions into 2 bounded `Op::Detach` sub-bodies.
    let (native_ops, native_lines) = run(MAX_DETACH_CELLS + 1, Box::<DigLogic>::default());
    let (wasm_ops, wasm_lines) = run(MAX_DETACH_CELLS + 1, component());
    assert_eq!(wasm_ops, native_ops);
    assert_eq!(wasm_lines, native_lines);
    assert_eq!(wasm_ops.len(), 3, "carve + 2 partitioned Detach ops");
    assert!(
        matches!(
            wasm_ops.as_slice(),
            [Op::Edit(_), Op::Detach { cells: a, .. }, Op::Detach { cells: b, .. }]
                if a.len() <= MAX_DETACH_CELLS
                    && b.len() <= MAX_DETACH_CELLS
                    && a.len() + b.len() == MAX_DETACH_CELLS + 1
        ),
        "expected carve followed by 2 bounded Detach sub-bodies, got {wasm_ops:?}"
    );

    // 2. `MAX_PARTITION_CELLS + 1` falls back to chunked `Op::Remove` (`<= region_cells_max`).
    let max_remove = svet_world::WorldLimits::DEFAULT.region_cells_max as usize;
    let (native_ops, native_lines) = run(MAX_PARTITION_CELLS + 1, Box::<DigLogic>::default());
    let (wasm_ops, wasm_lines) = run(MAX_PARTITION_CELLS + 1, component());
    assert_eq!(wasm_ops, native_ops);
    assert_eq!(wasm_lines, native_lines);
    assert!(matches!(wasm_ops.first(), Some(Op::Edit(_))));
    let remove_ops = &wasm_ops[1..];
    assert_eq!(
        remove_ops.len(),
        (MAX_PARTITION_CELLS + 1).div_ceil(max_remove),
        "expected chunked Op::Remove ops past MAX_PARTITION_CELLS, got {wasm_ops:?}"
    );
    let mut total_removed_cells = 0usize;
    for op in remove_ops {
        let Op::Remove { cells, .. } = op else {
            panic!("expected Op::Remove chunk, got {op:?}");
        };
        assert!(
            cells.len() <= max_remove,
            "Op::Remove chunk {} exceeded WorldLimits::DEFAULT.region_cells_max ({max_remove})",
            cells.len()
        );
        total_removed_cells += cells.len();
    }
    assert_eq!(total_removed_cells, MAX_PARTITION_CELLS + 1);
}
