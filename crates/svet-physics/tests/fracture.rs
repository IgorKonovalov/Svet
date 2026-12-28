//! Integration tests for Plan 0195 Phase 2: seeded impact-plane fracture
//! (`Material::compressive_strength` / `Material::tensile_strength`),
//! `2..=4`-body `Debris` splitting with `100 %` voxel conservation, per-tick fracture cap and
//! cooldown, non-authoritative `ContactEvent` telemetry outside `state_hash()`, and bit-identical
//! two-`OwnedClient` replay.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use svet_net::{Client, Event, NoLogic, Server, mem_pair};
use svet_physics::{BodyKind, BodyWorld, QUAT_Q30_IDENTITY, SolverSettings};
use svet_world::{
    AIR, BodyStepResult, CarveBodyResult, CellCoord, ChunkExtent, DetachResult, Dynamics,
    EditError, FIXED_ONE, Fixed3, FnSource, Material, MaterialFlags, MaterialId, MaterialTable, Op,
    OpResult, Prefab, PrefabRegistry, SettleResult, Shape, SpawnBodyResult, VoxelCoord, World,
    WorldWriter,
};

struct SharedBw(Arc<Mutex<BodyWorld>>);

impl Dynamics for SharedBw {
    fn on_world_edit(&mut self, aabb: (VoxelCoord, VoxelCoord)) {
        self.0.lock().unwrap().on_world_edit(aabb);
    }
    fn spawn_body(
        &mut self,
        writer: &mut WorldWriter,
        prefabs: &PrefabRegistry,
        prefab: u64,
        kind: u8,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> Result<SpawnBodyResult, EditError> {
        self.0
            .lock()
            .unwrap()
            .spawn_body(writer, prefabs, prefab, kind, pose, vel)
    }
    fn detach(
        &mut self,
        writer: &mut WorldWriter,
        cells: &[CellCoord],
        kind: u8,
    ) -> Result<DetachResult, EditError> {
        self.0.lock().unwrap().detach(writer, cells, kind)
    }
    fn body_step(
        &mut self,
        writer: &mut WorldWriter,
        ticks: u16,
    ) -> Result<BodyStepResult, EditError> {
        self.0.lock().unwrap().body_step(writer, ticks)
    }
    fn settle(
        &mut self,
        writer: &mut WorldWriter,
        body_id: u32,
    ) -> Result<SettleResult, EditError> {
        self.0.lock().unwrap().settle(writer, body_id)
    }
    fn carve_body(
        &mut self,
        writer: &mut WorldWriter,
        body_id: u32,
        shape: Shape,
        ragged_seed: u32,
    ) -> Result<CarveBodyResult, EditError> {
        self.0
            .lock()
            .unwrap()
            .carve_body(writer, body_id, shape, ragged_seed)
    }
}

fn test_materials() -> (
    MaterialTable,
    MaterialId,
    MaterialId,
    MaterialId,
    MaterialId,
) {
    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3000,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let rubble = table.push(Material {
        density: 1800,
        friction: 160,
        restitution: 15,
        compressive_strength: 250,
        tensile_strength: 80,
        ..Material::named("rubble_core")
    });
    let ashlar = table.push(Material {
        density: 2200,
        friction: 160,
        restitution: 20,
        compressive_strength: 250,
        tensile_strength: 100,
        debris: rubble,
        ..Material::named("ashlar")
    });
    let oak = table.push(Material {
        density: 800,
        friction: 150,
        restitution: 30,
        compressive_strength: 2_400,
        tensile_strength: 2_800,
        ..Material::named("oak")
    });
    (table, bedrock, ashlar, rubble, oak)
}

fn bedrock_world(table: &MaterialTable, bedrock: MaterialId) -> World {
    World::generate_with_threads(
        ChunkExtent::new([0, 0, 0], [2, 2, 2]),
        &FnSource(move |[_, _, z]: [i32; 3]| if z < 8 { bedrock } else { AIR }),
        table,
        1,
    )
}

fn masonry_block(ashlar: MaterialId, rubble: MaterialId) -> Arc<Prefab> {
    Arc::new(Prefab::from_fn([12, 12, 12], |[x, y, z]| {
        let shell = !(2..10).contains(&x) || !(2..10).contains(&y) || !(2..10).contains(&z);
        Some(if shell { ashlar } else { rubble })
    }))
}

fn count_prefab(p: &Prefab) -> BTreeMap<MaterialId, u32> {
    let mut out = BTreeMap::new();
    p.for_each_written(|_, m| {
        if m != AIR {
            *out.entry(m).or_insert(0) += 1;
        }
    });
    out
}

#[test]
fn brittle_masonry_8m_drop_fractures_conserving_voxels_while_oak_and_gentle_drop_survive() {
    let (table, bedrock, ashlar, rubble, oak) = test_materials();
    let world = bedrock_world(&table, bedrock);
    let block = masonry_block(ashlar, rubble);
    let orig = count_prefab(&block);
    assert_eq!(orig.values().sum::<u32>(), 12 * 12 * 12);

    // 1. Brittle 12^3 masonry (strength = 250) dropped from 8 m (80 voxels above z = 8 floor).
    let mut bw = BodyWorld::default();
    let start_pos = Fixed3([40 * FIXED_ONE, 40 * FIXED_ONE, (8 + 80 + 6) * FIXED_ONE]);
    bw.spawn(
        BodyKind::Prop,
        Arc::clone(&block),
        &table,
        start_pos,
        QUAT_Q30_IDENTITY,
    )
    .unwrap();

    let mut all_bursts = Vec::new();
    let mut saw_fracture_event = false;
    let mut fracture_tick = None;
    for tick in 0..160u32 {
        bw.step(&world);
        let events = bw.drain_contact_events();
        if events.iter().any(|e| e.fractured && e.normal_impulse > 0) {
            saw_fracture_event = true;
            fracture_tick.get_or_insert(tick);
        }
        all_bursts.extend(bw.drain_rubble_bursts());
        if fracture_tick.is_some() {
            break;
        }
    }

    assert!(
        saw_fracture_event,
        "brittle 12^3 masonry dropped from 8 m must fracture on impact"
    );
    assert!(
        (2..=4).contains(&bw.bodies().len()),
        "expected 2..=4 fractured Debris bodies, got {}",
        bw.bodies().len()
    );
    for b in bw.bodies() {
        assert_eq!(b.kind, BodyKind::Debris, "fractured pieces must be Debris");
        assert!(!b.sleeping, "fractured pieces must spawn awake");
    }
    assert!(
        !all_bursts.is_empty(),
        "fracture must emit seam/crumb RubbleBursts"
    );
    assert!(
        all_bursts.iter().all(|b| b.full_voxel),
        "fracture RubbleBursts must mark full_voxel = true"
    );

    // 100 % per-material voxel conservation (ashlar shell + rubble core).
    let mut total: BTreeMap<MaterialId, u32> = BTreeMap::new();
    for b in bw.bodies() {
        for (m, n) in count_prefab(bw.prefab_of(b.id).unwrap()) {
            *total.entry(m).or_insert(0) += n;
        }
    }
    for burst in &all_bursts {
        for &(m, n) in &burst.counts {
            *total.entry(m).or_insert(0) += n;
        }
    }
    assert_eq!(
        total, orig,
        "fractured Debris + RubbleBursts must conserve 100 % of per-material voxels"
    );

    // 2. Identical 8 m drop of tough oak (strength = 2_400) stays intact (0 fractures).
    let oak_block = Arc::new(Prefab::from_fn([12, 12, 12], |_| Some(oak)));
    let mut bw_oak = BodyWorld::default();
    bw_oak
        .spawn(
            BodyKind::Prop,
            oak_block,
            &table,
            start_pos,
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    let mut oak_impact = false;
    for _ in 0..160 {
        bw_oak.step(&world);
        for ev in bw_oak.drain_contact_events() {
            assert!(!ev.fractured, "tough oak must not fracture on 8 m drop");
            if ev.normal_impulse > 0 {
                oak_impact = true;
            }
        }
        assert!(bw_oak.drain_rubble_bursts().is_empty());
    }
    assert!(oak_impact, "oak block must strike the floor");
    assert_eq!(bw_oak.bodies().len(), 1, "oak block must remain intact");

    // 3. Gentle 0.5 m (5 voxels) drop of the identical brittle masonry block stays intact.
    let mut bw_low = BodyWorld::default();
    let low_pos = Fixed3([40 * FIXED_ONE, 40 * FIXED_ONE, (8 + 5 + 6) * FIXED_ONE]);
    bw_low
        .spawn(BodyKind::Prop, block, &table, low_pos, QUAT_Q30_IDENTITY)
        .unwrap();
    let mut low_impact = false;
    for _ in 0..120 {
        bw_low.step(&world);
        for ev in bw_low.drain_contact_events() {
            assert!(!ev.fractured, "gentle 0.5 m masonry drop must not fracture");
            if ev.normal_impulse > 0 {
                low_impact = true;
            }
        }
        assert!(bw_low.drain_rubble_bursts().is_empty());
    }
    assert!(low_impact, "gentle drop must strike the floor");
    assert_eq!(bw_low.bodies().len(), 1, "gentle drop must stay intact");
}

#[test]
fn per_tick_fracture_cap_and_slide_contact_events_outside_state_hash() {
    let (table, bedrock, ashlar, rubble, oak) = test_materials();
    let world = bedrock_world(&table, bedrock);
    let block = masonry_block(ashlar, rubble);

    // Drop 8 brittle masonry blocks simultaneously from 8 m on distinct X/Y columns so all 8
    // strike bedrock on the exact same tick; at most 4 may fracture in any single tick.
    let mut bw = BodyWorld::default();
    for i in 0..8i64 {
        let x = (16 + (i % 4) * 24) * FIXED_ONE;
        let y = (24 + (i / 4) * 32) * FIXED_ONE;
        let z = (8 + 80 + 6) * FIXED_ONE;
        bw.spawn(
            BodyKind::Prop,
            Arc::clone(&block),
            &table,
            Fixed3([x, y, z]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    }

    let mut max_fractures_in_one_tick = 0usize;
    let mut total_fractured_events = 0usize;
    for _ in 0..120 {
        bw.step(&world);
        let events = bw.drain_contact_events();
        let n_frac = events.iter().filter(|e| e.fractured).count();
        max_fractures_in_one_tick = max_fractures_in_one_tick.max(n_frac);
        total_fractured_events += n_frac;
    }
    assert!(
        total_fractured_events >= 4,
        "at least 4 simultaneous 8 m drops should fracture, got {total_fractured_events}"
    );
    assert!(
        max_fractures_in_one_tick <= 4,
        "per-tick fracture cap (4) exceeded: {max_fractures_in_one_tick}"
    );

    // Sliding block reports non-zero tangent_speed and draining contact events leaves state_hash unchanged.
    let mut bw_slide = BodyWorld::default();
    let oak_block = Arc::new(Prefab::from_fn([6, 6, 6], |_| Some(oak)));
    bw_slide.spawn_with_id(
        svet_physics::BodyId(1),
        BodyKind::Prop,
        oak_block,
        &table,
        (
            Fixed3([30 * FIXED_ONE, 30 * FIXED_ONE, (8 + 3) * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        ),
        (Fixed3([128, 0, -4]), [0; 3]),
    );
    let mut max_tangent = 0i32;
    let mut max_normal = 0i64;
    for _ in 0..20 {
        bw_slide.step(&world);
        let h_before = bw_slide.state_hash();
        let evs = bw_slide.drain_contact_events();
        let h_after = bw_slide.state_hash();
        assert_eq!(
            h_before, h_after,
            "ContactEvent sink must stay outside state_hash()"
        );
        for ev in evs {
            max_tangent = max_tangent.max(ev.tangent_speed);
            max_normal = max_normal.max(ev.normal_impulse);
            assert_eq!(ev.mat_a, bedrock);
            assert_eq!(ev.mat_b, oak);
        }
    }
    assert!(max_normal > 0, "expected normal impact impulse");
    assert!(max_tangent > 0, "expected sliding tangent_speed > 0");
}

#[test]
fn two_owned_clients_replay_fracture_with_bit_identical_state_hash() {
    let (table, bedrock, ashlar, rubble, _oak) = test_materials();
    let make_world = || bedrock_world(&table, bedrock);
    let block = masonry_block(ashlar, rubble);
    let mut prefabs = PrefabRegistry::new();
    let pid = prefabs.register(block).unwrap();

    let server_bw = Arc::new(Mutex::new(BodyWorld::new(SolverSettings::default())));
    let client_a_bw = Arc::new(Mutex::new(BodyWorld::new(SolverSettings::default())));
    let client_b_bw = Arc::new(Mutex::new(BodyWorld::new(SolverSettings::default())));

    let (sw, _sr) = make_world().into_writer();
    let mut server = Server::with_prefabs(sw, prefabs.clone(), Box::new(NoLogic), 0x0001_9502)
        .with_dynamics(Box::new(SharedBw(Arc::clone(&server_bw))));
    let (sa, ca) = mem_pair();
    let (sb, cb) = mem_pair();
    server.attach(sa);
    server.attach(sb);

    let mut owned_a =
        Client::owned(make_world(), ca).with_dynamics(Box::new(SharedBw(Arc::clone(&client_a_bw))));
    let mut owned_b =
        Client::owned(make_world(), cb).with_dynamics(Box::new(SharedBw(Arc::clone(&client_b_bw))));
    for (_, p) in prefabs.iter() {
        owned_a.register_prefab(Arc::clone(p)).unwrap();
        owned_b.register_prefab(Arc::clone(p)).unwrap();
    }

    // Spawn brittle 12^3 masonry at 8 m and step 140 ticks across Server + 2 OwnedClients.
    server.submit(Op::SpawnBody {
        prefab: pid,
        kind: 0,
        pos: Fixed3([40 * FIXED_ONE, 40 * FIXED_ONE, (8 + 80 + 6) * FIXED_ONE]),
        rot_q30: QUAT_Q30_IDENTITY,
        lin_vel: Fixed3([0; 3]),
        ang_vel: [0; 3],
    });
    server.tick();
    for ev in owned_a.poll().into_iter().chain(owned_b.poll()) {
        assert!(!matches!(ev, Event::Desync { .. }));
    }

    let mut step_hashes = Vec::new();
    for _ in 0..140 {
        server.submit(Op::BodyStep { ticks: 1 });
        server.tick();
        for ev in owned_a.poll().into_iter().chain(owned_b.poll()) {
            assert!(
                !matches!(ev, Event::Desync { .. }),
                "unexpected desync: {ev:?}"
            );
            if let Event::Applied {
                result: OpResult::BodyStep(bs),
                ..
            } = ev
            {
                step_hashes.push(bs.state_hash);
            }
        }
    }

    let ha = client_a_bw.lock().unwrap().state_hash();
    let hb = client_b_bw.lock().unwrap().state_hash();
    let hs = server_bw.lock().unwrap().state_hash();
    assert!(!owned_a.desynced());
    assert!(!owned_b.desynced());
    assert_eq!(
        ha, hb,
        "two OwnedClients must produce bit-identical state_hash"
    );
    assert_eq!(ha, hs, "OwnedClients must match Server state_hash");
    assert!(
        client_a_bw.lock().unwrap().bodies().len() >= 2,
        "block must have fractured in both OwnedClients"
    );
    assert!(!step_hashes.is_empty());
}
