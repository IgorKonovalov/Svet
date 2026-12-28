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
    AIR, Anchors, CellChange, CellCoord, ChunkExtent, CoarseGrid, EditError, EditOp, MaterialId,
    Mode, Op, PrefabRegistry, Rot, UniformSource, VoxelCoord, World, find_unsupported,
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

/// Native `flythrough_logic::DigLogic` and its `flythrough-logic.wasm` component agree bit-for-bit
/// on unified world-vs-body `Host::raycast` / `Host::raycast_body` and wire kind `13`
/// `Op::CarveBody` (Plan 0195 Phase 3).
#[test]
fn flythrough_component_equals_native_on_unified_body_raycast_and_carve_body() {
    use flythrough_logic::{DigInput, DigLogic};
    use svet_world::{FIXED_ONE, Fixed3};

    let drive_dig = |logic: Box<dyn Logic>| -> (Server, Vec<Event>) {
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
        let mut events = Vec::new();

        // Tick 0: Dig aimed directly at the off-grid body (hits raycast_body before world wall).
        let dig_body = DigInput::Dig {
            origin: Fixed3([2 * FIXED_ONE, 12 * FIXED_ONE, 12 * FIXED_ONE]),
            dir: [FIXED_ONE, 0, 0],
            radius: 3 * FIXED_ONE,
        };
        client.send_input(dig_body.encode());
        let r0 = server.tick();
        assert_eq!(r0.logic_error, None, "{r0:?}");
        events.extend(client.poll());

        // Tick 1: Dig aimed away from the body into the floor (hits world raycast -> Op::Edit).
        let dig_world = DigInput::Dig {
            origin: Fixed3([40 * FIXED_ONE, 40 * FIXED_ONE, 20 * FIXED_ONE]),
            dir: [0, 0, -FIXED_ONE],
            radius: 3 * FIXED_ONE,
        };
        client.send_input(dig_world.encode());
        let r1 = server.tick();
        assert_eq!(r1.logic_error, None, "{r1:?}");
        events.extend(client.poll());

        (server, events)
    };

    let wasm_logic = WasmLogic::load(&guest("flythrough-logic"), &WasmConfig::default())
        .expect("flythrough-logic component loads");
    let (native, native_events) = drive_dig(Box::<DigLogic>::default());
    let (wasm, wasm_events) = drive_dig(Box::new(wasm_logic));

    assert!(
        wasm.ops()
            .entries()
            .iter()
            .any(|e| matches!(e.op(), Some(Op::CarveBody { body_id: 1, .. }))),
        "Wasm DigLogic must emit Op::CarveBody when body is closer than terrain"
    );
    assert!(
        wasm.ops()
            .entries()
            .iter()
            .any(|e| matches!(e.op(), Some(Op::Edit(_)))),
        "Wasm DigLogic must emit Op::Edit when world terrain is struck"
    );
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm.inputs().encode(), native.inputs().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(wasm.world().voxel_hash(), native.world().voxel_hash());
}

/// Deterministic dynamics mock for `equality.rs`: carves detached cells out of `WorldWriter`,
/// tracks one falling upper body, and smashes through the lower wooden span on tick 2, returning
/// `BodyStepResult::{crushed, touched, aabb}` so `TickHost::apply_seq` updates `CoarseGrid` and
/// `DigLogic` cascades secondary `Op::Detach` on the broken lower span's halves (Plan 0197).
struct CascadeMockDynamics {
    next_id: u32,
    upper_body: Option<u32>,
    fall_ticks: u32,
    lower_crater: ([i32; 3], [i32; 3]),
}

impl svet_world::Dynamics for CascadeMockDynamics {
    fn on_world_edit(&mut self, _aabb: (VoxelCoord, VoxelCoord)) {}

    fn spawn_body(
        &mut self,
        _writer: &mut svet_world::WorldWriter,
        _prefabs: &PrefabRegistry,
        _prefab: u64,
        _kind: u8,
        _pose: (svet_world::Fixed3, [i32; 4]),
        _vel: (svet_world::Fixed3, [i32; 3]),
    ) -> Result<svet_world::SpawnBodyResult, EditError> {
        Ok(svet_world::SpawnBodyResult::default())
    }

    fn detach(
        &mut self,
        writer: &mut svet_world::WorldWriter,
        cells: &[CellCoord],
        _kind: u8,
    ) -> Result<svet_world::DetachResult, EditError> {
        use svet_world::{BRICK_EDGE, FIXED_ONE, Fixed3, Mode};
        let mut counts = std::collections::BTreeMap::<MaterialId, u32>::new();
        let mut touched = std::collections::BTreeSet::new();
        let mut aabb: Option<(VoxelCoord, VoxelCoord)> = None;
        for &c in cells {
            let lo = c.min_voxel().0;
            let hi = lo.map(|v| v + BRICK_EDGE);
            let op = EditOp::box_(
                Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
                Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
                Mode::Carve,
            );
            let r = writer.apply(&op)?;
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
        Ok(svet_world::DetachResult {
            body_id: id,
            detached: counts.into_iter().collect(),
            touched: touched.into_iter().collect(),
            aabb,
        })
    }

    fn body_step(
        &mut self,
        writer: &mut svet_world::WorldWriter,
        _ticks: u16,
    ) -> Result<svet_world::BodyStepResult, EditError> {
        use svet_world::{FIXED_ONE, Fixed3, Mode};
        if self.upper_body.is_none() {
            return Ok(svet_world::BodyStepResult::default());
        }
        self.fall_ticks += 1;
        if self.fall_ticks == 2 {
            let (lo, hi) = self.lower_crater;
            let r = writer.apply(&EditOp::box_(
                Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
                Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
                Mode::Carve,
            ))?;
            return Ok(svet_world::BodyStepResult {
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
        Ok(svet_world::BodyStepResult {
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
        _writer: &mut svet_world::WorldWriter,
        body_id: u32,
    ) -> Result<svet_world::SettleResult, EditError> {
        Ok(svet_world::SettleResult {
            body_id,
            ..Default::default()
        })
    }

    fn carve_body(
        &mut self,
        _writer: &mut svet_world::WorldWriter,
        body_id: u32,
        _shape: svet_world::Shape,
        _ragged_seed: u32,
    ) -> Result<svet_world::CarveBodyResult, EditError> {
        Ok(svet_world::CarveBodyResult {
            body_id,
            ..Default::default()
        })
    }
}

fn cascade_box_op(lo: [i32; 3], hi: [i32; 3], mode: Mode) -> EditOp {
    use svet_world::{FIXED_ONE, Fixed3};
    EditOp::box_(
        Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
        mode,
    )
}

fn drive_two_tier_cascade(logic: Box<dyn Logic>) -> (Server, Vec<Event>) {
    use flythrough_logic::DigInput;
    use svet_world::{FIXED_ONE, Fixed3, Material, MaterialTable};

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
    // Ground floor z = 0..8, left cliff castle x = 0..48, upper bridge x = 48..96 + right tower
    // x = 96..120, and lower wooden span z = 24..32 on central pillar x = 104..112.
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
    server.set_support(svet_world::SupportSettings::DEFAULT, &[]);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    let mut events = Vec::new();

    let dig = DigInput::Dig {
        origin: Fixed3([108 * FIXED_ONE, 32 * FIXED_ONE, 40 * FIXED_ONE]),
        dir: [0, 0, FIXED_ONE],
        radius: 3 * FIXED_ONE,
    };
    client.send_input(dig.encode());
    for _ in 0..4 {
        let r = server.tick();
        assert_eq!(r.logic_error, None, "{r:?}");
        events.extend(client.poll());
    }
    assert_eq!(*server.coarse(), CoarseGrid::build(server.world()));
    (server, events)
}

fn drive_tree_felling_hinge(logic: Box<dyn Logic>) -> (Server, Vec<Event>) {
    use flythrough_logic::DigInput;
    use svet_world::{FIXED_ONE, Fixed3, Material, MaterialTable};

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
    let cx = 64i32;
    let cy = 64i32;
    let source = svet_world::FnSource(move |[x, y, z]: [i32; 3]| {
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
    server.set_support(svet_world::SupportSettings::DEFAULT, &[]);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    let mut events = Vec::new();

    let dig = DigInput::Dig {
        origin: Fixed3([
            i64::from(cx - 4) * FIXED_ONE,
            i64::from(cy) * FIXED_ONE,
            5 * FIXED_ONE + 128,
        ]),
        dir: [FIXED_ONE, 0, 0],
        radius: 3 * FIXED_ONE,
    };
    client.send_input(dig.encode());
    let r = server.tick();
    assert_eq!(r.logic_error, None, "{r:?}");
    events.extend(client.poll());
    (server, events)
}

/// Native `flythrough_logic::DigLogic` and `flythrough-logic.wasm` produce bit-identical ops,
/// broadcasts, coarse grids and voxel hashes on (1) a two-tier bridge-tower shear -> crush ->
/// secondary lower-span detach cascade, and (2) a `z = 5` tree-felling voxel hinge (Plan 0197
/// Phase 3).
#[test]
fn flythrough_component_equals_native_on_two_tier_shear_crush_cascade_and_tree_felling() {
    use flythrough_logic::DigLogic;

    let wasm_logic = WasmLogic::load(&guest("flythrough-logic"), &WasmConfig::default())
        .expect("flythrough-logic component loads");
    let (native, native_events) = drive_two_tier_cascade(Box::<DigLogic>::default());
    let (wasm, wasm_events) = drive_two_tier_cascade(Box::new(wasm_logic));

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
    assert!(
        detach_count >= 3,
        "expected upper tower detach + secondary lower-span broken halves detach, got {detach_count}"
    );
    assert!(step_count >= 2, "expected BodyStep ticks, got {step_count}");
    assert_eq!(wasm.ops().encode(), native.ops().encode());
    assert_eq!(wasm.inputs().encode(), native.inputs().encode());
    assert_eq!(wasm_events, native_events);
    assert_eq!(wasm.world().voxel_hash(), native.world().voxel_hash());

    let wasm_logic = WasmLogic::load(&guest("flythrough-logic"), &WasmConfig::default())
        .expect("flythrough-logic component loads");
    let (native_t, native_t_events) = drive_tree_felling_hinge(Box::<DigLogic>::default());
    let (wasm_t, wasm_t_events) = drive_tree_felling_hinge(Box::new(wasm_logic));

    assert!(
        wasm_t
            .ops()
            .entries()
            .iter()
            .any(|e| matches!(e.op(), Some(Op::Detach { kind: 0, .. }))),
        "felled tree hinge must emit wood Prop (kind = 0) Op::Detach"
    );
    assert_eq!(wasm_t.ops().encode(), native_t.ops().encode());
    assert_eq!(wasm_t.inputs().encode(), native_t.inputs().encode());
    assert_eq!(wasm_t_events, native_t_events);
    assert_eq!(wasm_t.world().voxel_hash(), native_t.world().voxel_hash());
}
