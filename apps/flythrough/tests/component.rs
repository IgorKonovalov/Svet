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

#[derive(Clone, Copy)]
struct MockBody {
    id: u32,
    lo: [i64; 3],
    hi: [i64; 3],
    mat: u16,
    left: u32,
}

struct MockBodyDynamics {
    body: Option<MockBody>,
}

impl Dynamics for MockBodyDynamics {
    fn on_world_edit(&mut self, _aabb: (VoxelCoord, VoxelCoord)) {}

    fn spawn_body(
        &mut self,
        _writer: &mut WorldWriter,
        _prefabs: &PrefabRegistry,
        _prefab: u64,
        _kind: u8,
        pose: (Fixed3, [i32; 4]),
        _vel: (Fixed3, [i32; 3]),
    ) -> Result<SpawnBodyResult, EditError> {
        let c = pose.0.0;
        let lo = [
            c[0] - 2 * FIXED_ONE,
            c[1] - 2 * FIXED_ONE,
            c[2] - 2 * FIXED_ONE,
        ];
        let hi = [
            c[0] + 2 * FIXED_ONE,
            c[1] + 2 * FIXED_ONE,
            c[2] + 2 * FIXED_ONE,
        ];
        self.body = Some(MockBody {
            id: 1,
            lo,
            hi,
            mat: 3,
            left: 64,
        });
        Ok(SpawnBodyResult {
            body_id: 1,
            voxels: vec![(3, 64)],
        })
    }

    fn detach(
        &mut self,
        _writer: &mut WorldWriter,
        _cells: &[CellCoord],
        _kind: u8,
    ) -> Result<DetachResult, EditError> {
        Ok(DetachResult::default())
    }

    fn body_step(
        &mut self,
        _writer: &mut WorldWriter,
        _ticks: u16,
    ) -> Result<BodyStepResult, EditError> {
        Ok(BodyStepResult {
            active_bodies: u32::from(self.body.is_some()),
            active_islands: u32::from(self.body.is_some()),
            contacts_solved: 0,
            state_hash: self.body.map_or(0, |b| u64::from(b.left)),
            pending_settle: Vec::new(),
            ..Default::default()
        })
    }

    fn settle(
        &mut self,
        _writer: &mut WorldWriter,
        body_id: u32,
    ) -> Result<SettleResult, EditError> {
        if self.body.is_some_and(|b| b.id == body_id) {
            self.body = None;
            Ok(SettleResult {
                body_id,
                ..Default::default()
            })
        } else {
            Err(EditError::UnknownBody(body_id))
        }
    }

    fn carve_body(
        &mut self,
        _writer: &mut WorldWriter,
        body_id: u32,
        _shape: Shape,
        _ragged_seed: u32,
    ) -> Result<CarveBodyResult, EditError> {
        let Some(b) = self.body else {
            return Err(EditError::UnknownBody(body_id));
        };
        if b.id != body_id {
            return Err(EditError::UnknownBody(body_id));
        }
        let removed = b.left.min(16);
        let rem = b.left - removed;
        let survived = rem > 4;
        if survived {
            self.body = Some(MockBody { left: rem, ..b });
        } else {
            self.body = None;
        }
        Ok(CarveBodyResult {
            body_id,
            removed: vec![(b.mat, removed)],
            spawned: Vec::new(),
            survived,
            world_aabb: (
                b.lo.map(|v| (v / FIXED_ONE) as i32),
                b.hi.map(|v| (v / FIXED_ONE) as i32),
            ),
        })
    }

    fn raycast_body(
        &self,
        origin: Fixed3,
        dir: [i64; 3],
        max: i64,
    ) -> (Option<svet_world::log::BodyHit>, u64) {
        let Some(b) = self.body else {
            return (None, 1);
        };
        if dir[0] <= 0
            || origin.0[1] < b.lo[1]
            || origin.0[1] > b.hi[1]
            || origin.0[2] < b.lo[2]
            || origin.0[2] > b.hi[2]
        {
            return (None, 1);
        }
        let t = ((b.lo[0] - origin.0[0]) * FIXED_ONE / dir[0]).max(0);
        if t > max {
            return (None, 1);
        }
        (
            Some(svet_world::log::BodyHit {
                body_id: b.id,
                t_fixed: t,
                local_voxel: [0, 2, 2],
                normal: [-(1 << 30), 0, 0],
                material: b.mat,
            }),
            2,
        )
    }
}

/// Native `DigLogic` and `flythrough-logic.wasm` agree bit-for-bit on unified world-vs-body
/// `Host::raycast` / `Host::raycast_body` and wire kind `13` `Op::CarveBody` (`Plan 0195`
/// Phase 3, relocated from `svet-script-wasm` in `Plan 0220` Phase 3).
#[test]
fn flythrough_component_equals_native_on_unified_body_raycast_and_carve_body() {
    let drive_dig = |logic: Box<dyn Logic>| -> (Server, Vec<Event>) {
        let mut table = MaterialTable::new();
        let rock = table.push(Material::named("rock"));
        let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
        let (mut writer, _) = World::generate(extent, &UniformSource(AIR), &table).into_writer();
        writer
            .apply(&EditOp::box_(
                Fixed3([0, 0, 0]),
                Fixed3([64 * FIXED_ONE, 64 * FIXED_ONE, 8 * FIXED_ONE]),
                Mode::Fill(rock),
            ))
            .unwrap();
        let world = Arc::clone(writer.world());
        let dyn_box = Box::new(MockBodyDynamics {
            body: Some(MockBody {
                id: 1,
                lo: [10 * FIXED_ONE, 10 * FIXED_ONE, 10 * FIXED_ONE],
                hi: [14 * FIXED_ONE, 14 * FIXED_ONE, 14 * FIXED_ONE],
                mat: 3,
                left: 64,
            }),
        });
        let mut server = Server::new(writer, logic, 7).with_dynamics(dyn_box);
        let (near, far) = mem_pair();
        server.attach(far);
        let mut client = Client::shared(world, near);
        let mut events = Vec::new();

        client.send_input(
            DigInput::Dig {
                origin: Fixed3([2 * FIXED_ONE, 12 * FIXED_ONE, 12 * FIXED_ONE]),
                dir: [FIXED_ONE, 0, 0],
                radius: 3 * FIXED_ONE,
            }
            .encode(),
        );
        let r0 = server.tick();
        assert_eq!(r0.logic_error, None, "{r0:?}");
        events.extend(client.poll());

        client.send_input(
            DigInput::Dig {
                origin: Fixed3([40 * FIXED_ONE, 40 * FIXED_ONE, 20 * FIXED_ONE]),
                dir: [0, 0, -FIXED_ONE],
                radius: 3 * FIXED_ONE,
            }
            .encode(),
        );
        let r1 = server.tick();
        assert_eq!(r1.logic_error, None, "{r1:?}");
        events.extend(client.poll());
        (server, events)
    };

    let (native, native_events) = drive_dig(Box::<DigLogic>::default());
    let (wasm, wasm_events) = drive_dig(component());
    assert!(
        wasm.ops()
            .entries()
            .iter()
            .any(|e| matches!(e.op(), Some(Op::CarveBody { body_id: 1, .. })))
    );
    assert!(
        wasm.ops()
            .entries()
            .iter()
            .any(|e| matches!(e.op(), Some(Op::Edit(_))))
    );
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm.inputs().encode(), native.inputs().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(wasm.world().voxel_hash(), native.world().voxel_hash());
}

struct CascadeMockDynamics {
    next_id: u32,
    upper_body: Option<u32>,
    fall_ticks: u32,
    lower_crater: ([i32; 3], [i32; 3]),
}

impl Dynamics for CascadeMockDynamics {
    fn on_world_edit(&mut self, _aabb: (VoxelCoord, VoxelCoord)) {}

    fn spawn_body(
        &mut self,
        _writer: &mut WorldWriter,
        _prefabs: &PrefabRegistry,
        _prefab: u64,
        _kind: u8,
        _pose: (Fixed3, [i32; 4]),
        _vel: (Fixed3, [i32; 3]),
    ) -> Result<SpawnBodyResult, EditError> {
        Ok(SpawnBodyResult::default())
    }

    fn detach(
        &mut self,
        writer: &mut WorldWriter,
        cells: &[CellCoord],
        _kind: u8,
    ) -> Result<DetachResult, EditError> {
        let mut counts = std::collections::BTreeMap::<MaterialId, u32>::new();
        let mut touched = std::collections::BTreeSet::new();
        let mut aabb: Option<(VoxelCoord, VoxelCoord)> = None;
        for &c in cells {
            let lo = c.min_voxel().0;
            let hi = lo.map(|v| v + BRICK_EDGE);
            let r = writer.apply(&EditOp::box_(
                Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
                Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
                Mode::Carve,
            ))?;
            for (m, n) in r.changed_from {
                *counts.entry(m).or_insert(0) += n;
            }
            touched.extend(r.touched);
            if let Some((rlo, rhi)) = r.aabb {
                aabb = Some(match aabb {
                    None => (rlo, rhi),
                    Some((alo, ahi)) => (
                        VoxelCoord([0, 1, 2].map(|k| alo.0[k].min(rlo.0[k]))),
                        VoxelCoord([0, 1, 2].map(|k| ahi.0[k].max(rhi.0[k]))),
                    ),
                });
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        if self.upper_body.is_none() {
            self.upper_body = Some(id);
        }
        Ok(DetachResult {
            body_id: id,
            detached: counts.into_iter().collect(),
            touched: touched.into_iter().collect(),
            aabb,
        })
    }

    fn body_step(
        &mut self,
        writer: &mut WorldWriter,
        _ticks: u16,
    ) -> Result<BodyStepResult, EditError> {
        if self.upper_body.is_none() {
            return Ok(BodyStepResult::default());
        }
        self.fall_ticks += 1;
        if self.fall_ticks == 2 {
            let (lo, hi) = self.lower_crater;
            let r = writer.apply(&EditOp::box_(
                Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
                Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
                Mode::Carve,
            ))?;
            return Ok(BodyStepResult {
                active_bodies: 1,
                active_islands: 1,
                contacts_solved: 4,
                state_hash: 0x0197_0003_0000_0002,
                pending_settle: Vec::new(),
                crushed: r.changed_from,
                touched: r.touched,
                aabb: r.aabb,
            });
        }
        let active = u32::from(self.fall_ticks < 4);
        Ok(BodyStepResult {
            active_bodies: active,
            active_islands: active,
            contacts_solved: 0,
            state_hash: u64::from(self.fall_ticks),
            pending_settle: Vec::new(),
            ..Default::default()
        })
    }

    fn settle(
        &mut self,
        _writer: &mut WorldWriter,
        body_id: u32,
    ) -> Result<SettleResult, EditError> {
        Ok(SettleResult {
            body_id,
            ..Default::default()
        })
    }

    fn carve_body(
        &mut self,
        _writer: &mut WorldWriter,
        body_id: u32,
        _shape: Shape,
        _ragged_seed: u32,
    ) -> Result<CarveBodyResult, EditError> {
        Ok(CarveBodyResult {
            body_id,
            ..Default::default()
        })
    }
}

fn cascade_box_op(lo: [i32; 3], hi: [i32; 3], mode: Mode) -> EditOp {
    EditOp::box_(
        Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
        mode,
    )
}

fn drive_two_tier_cascade(logic: Box<dyn Logic>) -> (Server, Vec<Event>) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2450,
        compressive_strength: 2600,
        tensile_strength: 190,
        ..Material::named("castle stone")
    });
    let wood = table.push(Material {
        density: 650,
        compressive_strength: 220,
        tensile_strength: 300,
        ..Material::named("roof wood")
    });
    let extent = ChunkExtent::new([0, 0, 0], [3, 1, 2]);
    let (mut writer, _) = World::generate(extent, &UniformSource(AIR), &table).into_writer();
    writer
        .apply(&cascade_box_op([0, 0, 0], [192, 64, 8], Mode::Fill(stone)))
        .unwrap();
    writer
        .apply(&cascade_box_op([0, 16, 8], [48, 48, 88], Mode::Fill(stone)))
        .unwrap();
    writer
        .apply(&cascade_box_op(
            [48, 24, 64],
            [96, 40, 72],
            Mode::Fill(stone),
        ))
        .unwrap();
    writer
        .apply(&cascade_box_op(
            [96, 16, 48],
            [120, 48, 88],
            Mode::Fill(stone),
        ))
        .unwrap();
    writer
        .apply(&cascade_box_op(
            [104, 24, 8],
            [112, 40, 24],
            Mode::Fill(wood),
        ))
        .unwrap();
    writer
        .apply(&cascade_box_op(
            [80, 24, 24],
            [136, 40, 32],
            Mode::Fill(wood),
        ))
        .unwrap();

    let world = Arc::clone(writer.world());
    let dyn_box = Box::new(CascadeMockDynamics {
        next_id: 1,
        upper_body: None,
        fall_ticks: 0,
        lower_crater: ([96, 24, 24], [120, 40, 32]),
    });
    let mut server = Server::new(writer, logic, 11).with_dynamics(dyn_box);
    server.set_support(SupportSettings::DEFAULT, &[]);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    let mut events = Vec::new();
    client.send_input(
        DigInput::Dig {
            origin: Fixed3([108 * FIXED_ONE, 32 * FIXED_ONE, 40 * FIXED_ONE]),
            dir: [0, 0, FIXED_ONE],
            radius: 3 * FIXED_ONE,
        }
        .encode(),
    );
    for _ in 0..4 {
        let r = server.tick();
        assert_eq!(r.logic_error, None, "{r:?}");
        events.extend(client.poll());
    }
    assert_eq!(*server.coarse(), CoarseGrid::build(server.world()));
    (server, events)
}

fn drive_tree_felling_hinge(logic: Box<dyn Logic>) -> (Server, Vec<Event>) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2450,
        compressive_strength: 2600,
        tensile_strength: 190,
        ..Material::named("castle stone")
    });
    let wood = table.push(Material {
        density: 720,
        compressive_strength: 1100,
        tensile_strength: 1600,
        ..Material::named("wood heartwood")
    });
    let leaf = table.push(Material {
        density: 320,
        compressive_strength: 200,
        tensile_strength: 150,
        ..Material::named("oak leaf 1")
    });
    let extent = ChunkExtent::new([0, 0, 0], [2, 2, 4]);
    let (cx, cy) = (64i32, 64i32);
    let source = FnSource(move |[x, y, z]: [i32; 3]| {
        if z < 2 {
            return stone;
        }
        let r2 = (x - cx) * (x - cx) + (y - cy) * (y - cy);
        if (2..210).contains(&z) && r2 <= 36 {
            return wood;
        }
        if (180..220).contains(&z) && r2 <= 14 * 14 {
            return leaf;
        }
        AIR
    });
    let (mut writer, _) = World::generate_with_threads(extent, &source, &table, 1).into_writer();
    writer
        .apply(&cascade_box_op(
            [cx - 6, cy - 6, 4],
            [cx, cy + 7, 7],
            Mode::Carve,
        ))
        .unwrap();

    let world = Arc::clone(writer.world());
    let dyn_box = Box::new(CascadeMockDynamics {
        next_id: 1,
        upper_body: None,
        fall_ticks: 0,
        lower_crater: ([0; 3], [0; 3]),
    });
    let mut server = Server::new(writer, logic, 19).with_dynamics(dyn_box);
    server.set_support(SupportSettings::DEFAULT, &[]);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    let mut events = Vec::new();
    client.send_input(
        DigInput::Dig {
            origin: Fixed3([
                i64::from(cx - 4) * FIXED_ONE,
                i64::from(cy) * FIXED_ONE,
                5 * FIXED_ONE + 128,
            ]),
            dir: [FIXED_ONE, 0, 0],
            radius: 3 * FIXED_ONE,
        }
        .encode(),
    );
    let r = server.tick();
    assert_eq!(r.logic_error, None, "{r:?}");
    events.extend(client.poll());
    (server, events)
}

/// Native `DigLogic` and `flythrough-logic.wasm` produce bit-identical ops, broadcasts, coarse
/// grids and voxel hashes on (1) a two-tier bridge-tower shear -> crush -> secondary lower-span
/// detach cascade, and (2) a `z = 5` tree-felling voxel hinge (`Plan 0197` Phase 3, relocated
/// from `svet-script-wasm` in `Plan 0220` Phase 3).
#[test]
fn flythrough_component_equals_native_on_two_tier_shear_crush_cascade_and_tree_felling() {
    let (native, native_events) = drive_two_tier_cascade(Box::<DigLogic>::default());
    let (wasm, wasm_events) = drive_two_tier_cascade(component());
    let detach_count = wasm
        .ops()
        .entries()
        .iter()
        .filter(|e| matches!(e.op(), Some(Op::Detach { .. })))
        .count();
    let step_count = wasm
        .ops()
        .entries()
        .iter()
        .filter(|e| matches!(e.op(), Some(Op::BodyStep { .. })))
        .count();
    assert!(detach_count >= 3, "got {detach_count}");
    assert!(step_count >= 2, "got {step_count}");
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm.inputs().encode(), native.inputs().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(wasm.world().voxel_hash(), native.world().voxel_hash());

    let (native_t, native_t_events) = drive_tree_felling_hinge(Box::<DigLogic>::default());
    let (wasm_t, wasm_t_events) = drive_tree_felling_hinge(component());
    assert!(
        wasm_t
            .ops()
            .entries()
            .iter()
            .any(|e| matches!(e.op(), Some(Op::Detach { kind: 0, .. })))
    );
    assert_eq!(wasm_t.ops().encode(), native_t.ops().encode());
    assert_eq!(wasm_t.inputs().encode(), native_t.inputs().encode());
    assert_eq!(wasm_t_events, native_t_events);
    assert_eq!(wasm_t.world().voxel_hash(), native_t.world().voxel_hash());
}
