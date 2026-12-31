//! The walking skeleton of the host (ADR-0010): one logic, native and as a component, driven
//! by the same inputs through `Server`, gives the same op-log bytes and the same world, for
//! every op kind and the support query.

use crate::support;

use std::sync::Arc;

use support::guest;
use svet_net::test_logic::*;
use svet_net::*;
use svet_script_wasm::{ANSWER_REFUSED, WasmConfig, WasmLogic, decode_answer, encode_answer};
use svet_world::{
    Anchors, CellChange, CoarseGrid, EditError, Mode, Op, PrefabRegistry, Rot, VoxelCoord,
    find_unsupported,
};

/// The world hash of `EchoLogic`'s run on `seeded_carves(0xEC40, 100)`, ten a tick, from
/// `solid3_world()`: the inputs of `svet-net`'s `EchoLogic` test.
const ECHO_HASH: u64 = 0x8f7d_4016_15d9_5c4d;

/// Ten ticks of ten inputs, each a wire-encoded 1 m carve at a seeded centre, sent by one
/// shared client; returns the server and every event the client received.
fn drive(logic: Box<dyn Logic>) -> (Server, Vec<Event>) {
    let (writer, _) = solid3_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, logic, 0);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    let carves = seeded_carves(0xEC40, 100);
    let mut events = Vec::new();
    for (tick, batch) in carves.chunks(10).enumerate() {
        for op in batch {
            client.send_input(op_bytes(*op));
        }
        let report = server.tick();
        assert_eq!(
            (report.tick, report.applied, report.refused, report.inputs),
            (tick as u64, 10, 0, 10)
        );
        events.extend(client.poll());
    }
    (server, events)
}

fn echo_component() -> WasmLogic {
    WasmLogic::load(&guest("echo"), &WasmConfig::default()).expect("the echo component loads")
}

#[test]
fn echo_component_equals_native_echo_logic() {
    let (native, native_events) = drive(Box::new(EchoLogic));
    let (wasm, wasm_events) = drive(Box::new(echo_component()));

    assert_eq!(native.ops().len(), 100);
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm.inputs().encode(), native.inputs().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(native.world().voxel_hash(), ECHO_HASH);
    assert_eq!(wasm.world().voxel_hash(), ECHO_HASH);

    // Re-simulating the component's session through the component reproduces it.
    let (fresh_writer, _) = solid3_world().into_writer();
    let fresh = Arc::clone(fresh_writer.world());
    let ops = Server::resimulate(
        fresh_writer,
        Box::new(echo_component()),
        0,
        &PrefabRegistry::new(),
        wasm.ops(),
        wasm.inputs(),
        u64::MAX,
    )
    .unwrap();
    assert_eq!(ops.encode(), native.ops().encode());
    assert_eq!(fresh.voxel_hash(), ECHO_HASH);
}

/// The slab session's ops as inputs, one tick each, with a support query about pillar A's
/// cells after its carve, then a stamp of an id nobody registered; returns the server and
/// every event the client received.
fn drive_kinds(logic: Box<dyn Logic>) -> (Server, Vec<Event>) {
    let (writer, _) = slab_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, logic, 0);
    let id = server.register_prefab(slab_vault()).unwrap();
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    let pillar = box_voxels(PILLAR_A.0, PILLAR_A.1, Mode::Carve);
    let mut events = Vec::new();
    let mut ticks: Vec<Vec<Vec<u8>>> = slab_session(id)
        .into_iter()
        .map(|op| vec![op_bytes(op)])
        .collect();
    let aabb = Some((
        VoxelCoord(PILLAR_A.0),
        VoxelCoord(PILLAR_A.1.map(|v| v - 1)),
    ));
    ticks[1].push(query_bytes(&cells_in(aabb)));
    ticks.push(vec![op_bytes(Op::Stamp {
        prefab: id ^ 1,
        origin: VoxelCoord([0, 0, 64]),
        rot: Rot::IDENTITY,
        policy: svet_world::StampPolicy::Overwrite,
        region: None,
    })]);
    assert_eq!(ticks[1][0], op_bytes(pillar));
    for inputs in ticks {
        for bytes in inputs {
            client.send_input(bytes);
        }
        let report = server.tick();
        assert_eq!(report.logic_error, None, "{report:?}");
        events.extend(client.poll());
    }
    (server, events)
}

/// The echo logic hosted as a component and linked natively stamp, carve, drop, remove and
/// ask the support query alike, and a stamp of an unknown id is refused without a trap.
#[test]
fn echo_component_equals_native_echo_logic_on_every_kind() {
    let (native, native_events) = drive_kinds(Box::new(EchoLogic));
    let (wasm, wasm_events) = drive_kinds(Box::new(echo_component()));

    assert_eq!(native.ops().len(), 8);
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm.inputs().encode(), native.inputs().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(native.world().voxel_hash(), SLAB_SESSION_HASH);
    assert_eq!(wasm.world().voxel_hash(), SLAB_SESSION_HASH);

    // Tick 1's broadcast: the carve applied, then the one region the query found, slab A's
    // 9 cells and its rock.
    let broadcasts: Vec<&Vec<u8>> = wasm_events
        .iter()
        .filter_map(|e| match e {
            Event::Logic { bytes, .. } => Some(bytes),
            _ => None,
        })
        .collect();
    assert_eq!(broadcasts.len(), 9);
    let tick1 = broadcasts[1];
    assert_eq!(&tick1[..2], &[ECHO_APPLIED, ECHO_REGIONS]);
    let mut r = svet_world::wire::Reader::new(&tick1[2..]);
    let regions = decode_regions(&mut r).unwrap();
    assert!(r.is_empty());
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0].cells, slab_cells(2, 5));
    assert_eq!(regions[0].counts, [(SLAB_ROCK, 4608)]);
    assert_eq!(
        regions[0].aabb,
        (VoxelCoord([64, 16, 40]), VoxelCoord([87, 39, 47]))
    );
    // The same query straight on a world in that state.
    let (mut direct_w, _) = slab_world().into_writer();
    let direct = std::sync::Arc::clone(direct_w.world());
    let mut ops = slab_session(slab_vault().id());
    ops.truncate(2);
    let reg = {
        let mut reg = PrefabRegistry::new();
        reg.register(slab_vault()).unwrap();
        reg
    };
    let mut changes = Vec::new();
    let mut grid = CoarseGrid::build(&direct);
    for op in &ops {
        let r = op.apply(&mut direct_w, &reg).unwrap();
        changes = grid.update_aabb(&direct, r.aabb());
    }
    let changed: Vec<CellChange> = changes;
    let expected = find_unsupported(
        &direct,
        &grid,
        &svet_world::SupportSettings::DEFAULT,
        &Anchors::default(),
        &changed.iter().map(|c| c.cell()).collect::<Vec<_>>(),
    );
    assert_eq!(regions, expected);

    // The unknown stamp: refused with its id, answered with tag 1, no trap.
    assert_eq!(broadcasts[8], &vec![ECHO_REFUSED]);
    let unknown = slab_vault().id() ^ 1;
    assert!(wasm_events.iter().any(|e| matches!(
        e,
        Event::Refused { error: EditError::UnknownPrefab(u), .. } if *u == unknown
    )));
    let answer = encode_answer(&Err(EditError::UnknownPrefab(unknown)));
    assert_eq!(answer[0], ANSWER_REFUSED);
    assert_eq!(
        decode_answer(&answer),
        Ok(Some(Err(EditError::UnknownPrefab(unknown))))
    );

    // Re-simulating through the component, with the save's table, reproduces it.
    let (fresh_writer, _) = slab_world().into_writer();
    let fresh = Arc::clone(fresh_writer.world());
    let table = wasm.prefabs().subset(wasm.ops().prefab_ids());
    let ops = Server::resimulate(
        fresh_writer,
        Box::new(echo_component()),
        0,
        &table,
        wasm.ops(),
        wasm.inputs(),
        u64::MAX,
    )
    .unwrap();
    assert_eq!(ops.encode(), native.ops().encode());
    assert_eq!(fresh.voxel_hash(), SLAB_SESSION_HASH);
}

/// Deterministic mock rigid-body dynamics for testing unified `Host::raycast` vs
/// `Host::raycast_body` and `Op::CarveBody` parity between native `DigLogic` and its
/// `flythrough-logic.wasm` component without adding a `svet-physics` crate dependency.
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

impl svet_world::Dynamics for MockBodyDynamics {
    fn on_world_edit(&mut self, _aabb: (VoxelCoord, VoxelCoord)) {}

    fn spawn_body(
        &mut self,
        _writer: &mut svet_world::WorldWriter,
        _prefabs: &PrefabRegistry,
        _prefab: u64,
        _kind: u8,
        pose: (svet_world::Fixed3, [i32; 4]),
        _vel: (svet_world::Fixed3, [i32; 3]),
    ) -> Result<svet_world::SpawnBodyResult, EditError> {
        let f = svet_world::FIXED_ONE;
        let c = pose.0.0;
        let lo = [c[0] - 2 * f, c[1] - 2 * f, c[2] - 2 * f];
        let hi = [c[0] + 2 * f, c[1] + 2 * f, c[2] + 2 * f];
        self.body = Some(MockBody {
            id: 1,
            lo,
            hi,
            mat: 3,
            left: 64,
        });
        Ok(svet_world::SpawnBodyResult {
            body_id: 1,
            voxels: vec![(3, 64)],
        })
    }

    fn detach(
        &mut self,
        _writer: &mut svet_world::WorldWriter,
        _cells: &[svet_world::CellCoord],
        _kind: u8,
    ) -> Result<svet_world::DetachResult, EditError> {
        Ok(svet_world::DetachResult::default())
    }

    fn body_step(
        &mut self,
        _writer: &mut svet_world::WorldWriter,
        _ticks: u16,
    ) -> Result<svet_world::BodyStepResult, EditError> {
        Ok(svet_world::BodyStepResult {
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
        _writer: &mut svet_world::WorldWriter,
        body_id: u32,
    ) -> Result<svet_world::SettleResult, EditError> {
        if self.body.is_some_and(|b| b.id == body_id) {
            self.body = None;
            Ok(svet_world::SettleResult {
                body_id,
                ..Default::default()
            })
        } else {
            Err(EditError::UnknownBody(body_id))
        }
    }

    fn carve_body(
        &mut self,
        _writer: &mut svet_world::WorldWriter,
        body_id: u32,
        _shape: svet_world::Shape,
        _ragged_seed: u32,
    ) -> Result<svet_world::CarveBodyResult, EditError> {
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
        Ok(svet_world::CarveBodyResult {
            body_id,
            removed: vec![(b.mat, removed)],
            spawned: Vec::new(),
            survived,
            world_aabb: (
                b.lo.map(|v| (v / svet_world::FIXED_ONE) as i32),
                b.hi.map(|v| (v / svet_world::FIXED_ONE) as i32),
            ),
        })
    }

    fn raycast_body(
        &self,
        origin: svet_world::Fixed3,
        dir: [i64; 3],
        max: i64,
    ) -> (Option<svet_world::log::BodyHit>, u64) {
        let Some(b) = self.body else {
            return (None, 1);
        };
        if dir[0] <= 0 {
            return (None, 1);
        }
        if origin.0[1] < b.lo[1]
            || origin.0[1] > b.hi[1]
            || origin.0[2] < b.lo[2]
            || origin.0[2] > b.hi[2]
        {
            return (None, 1);
        }
        let t = ((b.lo[0] - origin.0[0]) * svet_world::FIXED_ONE / dir[0]).max(0);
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

/// Native `BenchLogic` and its standalone `bench.wasm` component produce bit-identical ops,
/// broadcasts and voxel hashes across 100 deterministic sphere carves (`Plan 0220` Phase 3).
#[test]
fn bench_component_equals_native_on_hundred_carves() {
    #[path = "../../guests/bench/src/logic.rs"]
    mod bench_logic;
    use bench_logic::{BENCH_CARVES, BenchInput, BenchLogic};

    let drive_bench = |logic: Box<dyn Logic>| -> (Server, Vec<Event>) {
        let (writer, _) = solid3_world().into_writer();
        let world = Arc::clone(writer.world());
        let mut server = Server::new(writer, logic, 7);
        let (near, far) = mem_pair();
        server.attach(far);
        let mut client = Client::shared(world, near);
        client.send_input(
            BenchInput {
                origin: [32, 32, 32],
                seed: 9,
            }
            .encode(),
        );
        let r = server.tick();
        assert_eq!(r.logic_error, None, "{r:?}");
        let events = client.poll();
        (server, events)
    };

    let wasm_logic =
        WasmLogic::load(&guest("bench"), &WasmConfig::default()).expect("bench component loads");
    let (native, native_events) = drive_bench(Box::<BenchLogic>::default());
    let (wasm, wasm_events) = drive_bench(Box::new(wasm_logic));

    assert!(
        native.ops().len() >= 80 && native.ops().len() <= BENCH_CARVES,
        "got {} applied carves",
        native.ops().len()
    );
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm.inputs().encode(), native.inputs().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(wasm.world().voxel_hash(), native.world().voxel_hash());
}

/// Standalone `EchoLogic` and `echo.wasm` round-trip wire kind `13` (`Op::CarveBody`) identically
/// against a mock rigid-body `Dynamics` host without depending on `apps/*`.
#[test]
fn echo_component_equals_native_on_carve_body_op() {
    use svet_world::{FIXED_ONE, Fixed3, Shape};

    let drive_carve_body = |logic: Box<dyn Logic>| -> (Server, Vec<Event>) {
        let (writer, _) = slab_world().into_writer();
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
        let op = Op::CarveBody {
            body_id: 1,
            shape: Shape::Sphere {
                c: Fixed3([10 * FIXED_ONE, 12 * FIXED_ONE, 12 * FIXED_ONE]),
                r: 3 * FIXED_ONE,
            },
            ragged_seed: 17,
        };
        client.send_input(op_bytes(op));
        let r = server.tick();
        assert_eq!(r.logic_error, None, "{r:?}");
        let events = client.poll();
        (server, events)
    };

    let (native, native_events) = drive_carve_body(Box::new(EchoLogic));
    let (wasm, wasm_events) = drive_carve_body(Box::new(echo_component()));
    assert!(
        wasm.ops()
            .entries()
            .iter()
            .any(|e| matches!(e.op(), Some(Op::CarveBody { body_id: 1, .. }))),
        "echo component must round-trip Op::CarveBody"
    );
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm_events, native_events);
}
