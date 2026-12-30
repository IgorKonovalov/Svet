//! Phase 3 replay & network lockstep tests for `svet-physics`: 8 seeded 128-tick runs of
//! `SpawnBody`, `Detach`, `BodyStep` and `Settle` conserving voxel census up to
//! `SettleResult::{gained, lost}`, replaying bit-identically from `LogFile` bytes and across
//! `svet_net::mem_pair()` (`Server`, `OwnedClient`, `SharedClient`) with `0` `Desync` errors,
//! and pinning cross-platform determinism hashes (Plan 0172, `docs/nfr.md` §6).

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_net::{Client, Event, NoLogic, Server, mem_pair};
use svet_physics::{
    BodyId, BodyWorld, Q30_ONE, QUAT_Q30_IDENTITY, SolverSettings, quat_q30_from_axis_angle,
};
use svet_world::hash::{Fnv1a, SplitMix64};
use svet_world::layout::BRICK_VOXELS;
use svet_world::{
    AIR, CellCoord, ChunkExtent, EditError, FIXED_ONE, Field, Fixed3, FnSource, InputLog, LogFile,
    Material, MaterialFlags, MaterialId, MaterialTable, Op, OpLog, OpResult, Prefab,
    PrefabRegistry, UniformSource, VoxelCoord, World,
};

fn world_census(world: &World) -> BTreeMap<MaterialId, u64> {
    let mut counts = BTreeMap::new();
    let mut buf = [AIR; BRICK_VOXELS];
    for c in world.store().coords() {
        let Some(chunk) = world.store().get(c) else {
            continue;
        };
        let chunk = chunk.read().unwrap_or_else(|e| e.into_inner());
        for brick in chunk.bricks() {
            brick.decode(&mut buf);
            for &m in &buf {
                if m != AIR {
                    *counts.entry(m).or_insert(0) += 1;
                }
            }
        }
    }
    counts
}

fn check_conservation(
    before_w: &BTreeMap<MaterialId, u64>,
    before_b: &BTreeMap<MaterialId, u64>,
    after_w: &BTreeMap<MaterialId, u64>,
    after_b: &BTreeMap<MaterialId, u64>,
    added: &[(MaterialId, u32)],
    removed: &[(MaterialId, u32)],
) {
    let mut exp: BTreeMap<MaterialId, i128> = BTreeMap::new();
    for (&m, &n) in before_w {
        *exp.entry(m).or_insert(0) += i128::from(n);
    }
    for (&m, &n) in before_b {
        *exp.entry(m).or_insert(0) += i128::from(n);
    }
    for &(m, n) in added {
        *exp.entry(m).or_insert(0) += i128::from(n);
    }
    for &(m, n) in removed {
        *exp.entry(m).or_insert(0) -= i128::from(n);
    }
    exp.retain(|_, v| *v != 0);

    let mut act: BTreeMap<MaterialId, i128> = BTreeMap::new();
    for (&m, &n) in after_w {
        *act.entry(m).or_insert(0) += i128::from(n);
    }
    for (&m, &n) in after_b {
        *act.entry(m).or_insert(0) += i128::from(n);
    }
    act.retain(|_, v| *v != 0);
    assert_eq!(act, exp, "voxel census conservation violated");
}

fn generate_seed_ops(seed: u64, pids: [u64; 2]) -> Vec<Op> {
    let mut rng = SplitMix64(seed ^ 0x1234_5678_9abc_def0);
    let mut ops = Vec::new();
    let mut next_id = 1u32;
    let mut live = Vec::new();
    let detach_cells = [CellCoord([1, 1, 1]), CellCoord([5, 5, 1])];
    let mut d_idx = 0usize;

    for tick in 0..128usize {
        if tick == 0 || (tick % 20 == 0 && live.len() < 6) {
            let pid = pids[(rng.next_u64() as usize) % pids.len()];
            let kind = (rng.next_u64() & 1) as u8;
            let x = rng.range(18, 46) * FIXED_ONE;
            let y = rng.range(18, 46) * FIXED_ONE;
            let z = rng.range(18, 32) * FIXED_ONE;
            let angle = rng.range(-15_000, 15_000) as i32;
            let rot_q30 = quat_q30_from_axis_angle([0, 1, 0], angle);
            ops.push(Op::SpawnBody {
                prefab: pid,
                kind,
                pos: Fixed3([x, y, z]),
                rot_q30,
                lin_vel: Fixed3([rng.range(-12, 12), rng.range(-12, 12), 0]),
                ang_vel: [0, 0, 0],
            });
            live.push(next_id);
            next_id += 1;
        }
        if (tick == 12 || tick == 52) && d_idx < detach_cells.len() {
            ops.push(Op::Detach {
                cells: vec![detach_cells[d_idx]],
                kind: 1,
            });
            d_idx += 1;
            live.push(next_id);
            next_id += 1;
        }
        ops.push(Op::BodyStep { ticks: 1 });
        if tick > 32 && tick % 28 == 0 && !live.is_empty() {
            let idx = (rng.next_u64() as usize) % live.len();
            let bid = live.remove(idx);
            ops.push(Op::Settle { body_id: bid });
        }
    }
    ops
}

fn verify_net_sync(
    seed: u64,
    make_world: &impl Fn() -> World,
    prefabs: &PrefabRegistry,
    ops: &[Op],
    voxel_hash: u64,
) {
    let (sw, _sr) = make_world().into_writer();
    let mut server = Server::with_prefabs(sw, prefabs.clone(), Box::new(NoLogic), seed)
        .with_dynamics(Box::new(BodyWorld::new(SolverSettings::default())));
    let (s_own, c_own) = mem_pair();
    let (s_shr, c_shr) = mem_pair();
    server.attach(s_own);
    server.attach(s_shr);
    let mut owned = Client::owned(make_world(), c_own)
        .with_dynamics(Box::new(BodyWorld::new(SolverSettings::default())));
    for (_, p) in prefabs.iter() {
        owned.register_prefab(Arc::clone(p)).unwrap();
    }
    let mut shared = Client::shared(Arc::clone(server.world()), c_shr);
    let mut applied_shared = 0usize;
    for op in ops {
        server.submit(op.clone());
        server.tick();
        for ev in owned.poll() {
            assert!(
                !matches!(ev, Event::Desync { .. }),
                "seed {seed} unexpected Desync: {ev:?}"
            );
        }
        for ev in shared.poll() {
            if matches!(ev, Event::Applied { .. }) {
                applied_shared += 1;
            }
        }
    }
    assert!(!owned.desynced());
    assert!(applied_shared > 128);
    assert_eq!(server.world().voxel_hash(), voxel_hash);
    assert_eq!(owned.world().voxel_hash(), voxel_hash);
}

fn run_seed(seed: u64) -> (u64, u64, u64) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2000,
        friction: 140,
        restitution: 20,
        ..Material::named("stone")
    });
    let wood = table.push(Material {
        density: 900,
        friction: 150,
        restitution: 30,
        ..Material::named("wood")
    });
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let make_world = || {
        let mut rng = SplitMix64(seed ^ 0x7265_706c_6179);
        let shift = (rng.range(0, 2) as i32) * 8;
        World::generate_with_threads(
            extent,
            &FnSource(|[x, y, z]: [i32; 3]| {
                if z < 8 {
                    stone
                } else if z < 16
                    && ((x >= 8 + shift && x < 16 + shift && (8..16).contains(&y))
                        || ((40..48).contains(&x) && (40..48).contains(&y)))
                {
                    wood
                } else {
                    AIR
                }
            }),
            &table,
            1,
        )
    };

    let mut prefabs = PrefabRegistry::new();
    let p1 = Arc::new(Prefab::new([4, 4, 4], vec![wood; 64], None));
    let p2 = Arc::new(Prefab::new([8, 4, 4], vec![stone; 128], None));
    let pids = [prefabs.register(p1).unwrap(), prefabs.register(p2).unwrap()];
    let ops = generate_seed_ops(seed, pids);

    // 1. Direct run checking per-op voxel census conservation.
    let (mut writer, _r) = make_world().into_writer();
    let mut bw = BodyWorld::new(SolverSettings::default());
    let mut log = OpLog::new();
    for (i, op) in ops.iter().enumerate() {
        let bw_before = bw.voxel_census();
        let w_before = world_census(writer.world());
        let Ok(res) = op.apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw)) else {
            continue;
        };
        log.push(i as u64, op.clone());
        let bw_after = bw.voxel_census();
        let w_after = world_census(writer.world());
        match &res {
            OpResult::SpawnBody(s) => {
                check_conservation(&w_before, &bw_before, &w_after, &bw_after, &s.voxels, &[]);
            }
            OpResult::Detach(_) | OpResult::BodyStep(_) => {
                check_conservation(&w_before, &bw_before, &w_after, &bw_after, &[], &[]);
            }
            OpResult::Settle(s) => {
                check_conservation(
                    &w_before, &bw_before, &w_after, &bw_after, &s.gained, &s.lost,
                );
            }
            _ => {}
        }
    }
    let voxel_hash = writer.world().voxel_hash();
    let body_hash = bw.state_hash();

    // 2. LogFile byte round-trip + bit-identical replay.
    let file = LogFile {
        seed,
        source_version: 1,
        extent,
        prefabs: prefabs.subset(log.prefab_ids()),
        ops: log,
        inputs: InputLog::new(),
        materials: Vec::new(),
    };
    let bytes = file.encode();
    let decoded = LogFile::decode(&bytes).expect("LogFile decodes");
    let (mut rw, _rr) = make_world().into_writer();
    let mut rbw = BodyWorld::new(SolverSettings::default());
    for res in decoded.replay(&mut rw, Some(&mut rbw)) {
        res.expect("replayed op succeeds");
    }
    assert_eq!(rw.world().voxel_hash(), voxel_hash);
    assert_eq!(rbw.state_hash(), body_hash);

    // 3. svet_net::mem_pair() lockstep replication (Server + OwnedClient + SharedClient).
    verify_net_sync(seed, &make_world, &prefabs, &ops, voxel_hash);

    let mut h = Fnv1a::default();
    h.write(&voxel_hash.to_le_bytes());
    h.write(&body_hash.to_le_bytes());
    h.write(&bytes);
    (voxel_hash, body_hash, h.finish())
}

#[test]
fn eight_seeded_runs_replay_and_sync_bit_identically() {
    let mut batch = Fnv1a::default();
    for seed in 1u64..=8 {
        let (_vh, _bh, ch) = run_seed(seed);
        batch.write(&ch.to_le_bytes());
    }
    let batch_hash = batch.finish();
    // Cross-platform determinism vector pin (docs/nfr.md §6, Plan 0172 Phase 3/4, updated for
    // Plan 0205 Phase 2 series-compliance restitution and yield clamping).
    assert_eq!(batch_hash, 0x641f_79d0_b4fb_89af);
}

/// Detaching a shoreline cell containing both solid rock/wood and `MaterialFlags::LIQUID`
/// voxels (with adjacent liquid outside the cell) must preserve every liquid voxel, never
/// trigger hydrostatic flooding into `DetachResult::detached`, and conserve the voxel census
/// voxel-for-voxel across every material.
#[test]
fn detach_conserves_liquid_and_solid_voxel_census() {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2000,
        ..Material::named("stone")
    });
    let wood = table.push(Material {
        density: 900,
        ..Material::named("wood")
    });
    let water = table.push(Material {
        flags: MaterialFlags::LIQUID,
        density: 1000,
        ..Material::named("water")
    });

    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    // Cell (1, 1, 1) covers voxels [8..16, 8..16, 8..16]. Fill z=8..12 with water across the
    // shoreline (x=4..20, y=4..20), except a pier of stone (z=8..11, x=10..14, y=10..14) and
    // wood (z=11..14, x=10..14, y=10..14) inside cell (1, 1, 1).
    let world = World::generate_with_threads(
        extent,
        &FnSource(|[x, y, z]: [i32; 3]| {
            if (10..14).contains(&x) && (10..14).contains(&y) {
                if (8..11).contains(&z) {
                    return stone;
                }
                if (11..14).contains(&z) {
                    return wood;
                }
            }
            if (4..20).contains(&x) && (4..20).contains(&y) && (8..12).contains(&z) {
                return water;
            }
            AIR
        }),
        &table,
        1,
    );

    let (mut writer, _r) = world.into_writer();
    let mut bw = BodyWorld::new(SolverSettings::default());
    let prefabs = PrefabRegistry::new();

    let w_before = world_census(writer.world());
    let bw_before = bw.voxel_census();
    let water_before = w_before.get(&water).copied().unwrap_or(0);
    assert!(water_before > 0);

    let res = Op::Detach {
        cells: vec![CellCoord([1, 1, 1])],
        kind: 1,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .expect("detach succeeds");

    let OpResult::Detach(det) = res else {
        panic!("expected OpResult::Detach, got {res:?}");
    };
    assert_ne!(det.body_id, 0);
    assert_eq!(det.detached, vec![(stone, 48), (wood, 48)]);

    let w_after = world_census(writer.world());
    let bw_after = bw.voxel_census();
    // Liquid is untouched both inside the detached cell and in the surrounding lake.
    assert_eq!(w_after.get(&water).copied().unwrap_or(0), water_before);
    assert_eq!(
        writer.world().material_at(VoxelCoord([8, 8, 8])),
        Some(water)
    );
    assert_eq!(
        writer.world().material_at(VoxelCoord([10, 10, 8])),
        Some(AIR)
    );
    // Exact per-material voxel conservation across world + bodies.
    check_conservation(&w_before, &bw_before, &w_after, &bw_after, &[], &[]);
    assert_eq!(bw_after.get(&stone).copied(), Some(48));
    assert_eq!(bw_after.get(&wood).copied(), Some(48));
    assert_eq!(bw_after.get(&water), None);
}

/// Hostile wire inputs on `Op::SpawnBody` and `Op::Detach` must return `EditError::OutOfRange`
/// or normalize/clamp deterministically with zero panics, overflows or huge allocations.
#[test]
fn hostile_wire_inputs_are_refused_or_clamped_safely() {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2000,
        ..Material::named("stone")
    });
    // 17 chunks along X (voxels 0..1088) so two resident cells span > edit_axis_max (1024).
    let extent = ChunkExtent::new([0, 0, 0], [17, 1, 1]);
    let world = World::generate_with_threads(extent, &UniformSource(stone), &table, 1);
    let (mut writer, _r) = world.into_writer();
    let mut bw = BodyWorld::new(SolverSettings::default());
    let mut prefabs = PrefabRegistry::new();
    let pid = prefabs
        .register(Arc::new(Prefab::new([4, 4, 4], vec![stone; 64], None)))
        .unwrap();

    // 1. Extreme SpawnBody positions rejected with Field::Coord.
    for bad_pos in [
        Fixed3([i64::MAX, 0, 0]),
        Fixed3([0, i64::MIN, 0]),
        Fixed3([0, 0, (1i64 << 30) + 1]),
    ] {
        let err = Op::SpawnBody {
            prefab: pid,
            kind: 0,
            pos: bad_pos,
            rot_q30: QUAT_Q30_IDENTITY,
            lin_vel: Fixed3([0; 3]),
            ang_vel: [0; 3],
        }
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
        .unwrap_err();
        assert_eq!(err, EditError::OutOfRange { what: Field::Coord });
    }
    assert!(bw.bodies().is_empty());

    // 2. Extreme SpawnBody velocities + zero quaternion clamped/normalized safely and step cleanly.
    let res = Op::SpawnBody {
        prefab: pid,
        kind: 0,
        pos: Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 32 * FIXED_ONE]),
        rot_q30: [0, 0, 0, 0],
        lin_vel: Fixed3([i64::MAX, i64::MIN, i64::MAX]),
        ang_vel: [i32::MAX, i32::MIN, i32::MAX],
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .expect("clamped spawn succeeds");
    let OpResult::SpawnBody(s1) = res else {
        panic!("expected SpawnBody");
    };
    let b1 = bw.get(BodyId(s1.body_id)).expect("body exists");
    assert_eq!(b1.rot_q30, QUAT_Q30_IDENTITY);
    let max_lin = bw.settings().max_linear_speed;
    let max_ang = bw.settings().max_angular_speed;
    assert_eq!(b1.lin_vel, Fixed3([max_lin, -max_lin, max_lin]));
    assert_eq!(b1.ang_vel, [max_ang, -max_ang, max_ang]);

    // 3. Extreme non-unit quaternion normalizes cleanly to unit Q30 length.
    let res2 = Op::SpawnBody {
        prefab: pid,
        kind: 1,
        pos: Fixed3([100 * FIXED_ONE, 32 * FIXED_ONE, 32 * FIXED_ONE]),
        rot_q30: [i32::MIN, i32::MAX, i32::MIN, i32::MAX],
        lin_vel: Fixed3([0; 3]),
        ang_vel: [0; 3],
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .expect("extreme quat spawn succeeds");
    let OpResult::SpawnBody(s2) = res2 else {
        panic!("expected SpawnBody");
    };
    let b2 = bw.get(BodyId(s2.body_id)).expect("body 2 exists");
    let q_norm2: i128 = b2
        .rot_q30
        .iter()
        .map(|&c| i128::from(c) * i128::from(c))
        .sum();
    let unit2 = i128::from(Q30_ONE) * i128::from(Q30_ONE);
    assert!(
        (q_norm2 - unit2).abs() < (unit2 >> 20),
        "normalized quat not unit: {q_norm2} vs {unit2}"
    );
    Op::BodyStep { ticks: 4 }
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
        .expect("stepping clamped bodies succeeds");

    // 4. Detach with > 4096 cells rejected before touching the world.
    let before_hash = writer.world().voxel_hash();
    let too_many = vec![CellCoord([0, 0, 0]); 4097];
    let err = Op::Detach {
        cells: too_many,
        kind: 1,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .unwrap_err();
    assert_eq!(
        err,
        EditError::OutOfRange {
            what: Field::RegionCells
        }
    );

    // 5. Detach with out-of-range cell coordinates rejected with Field::Coord.
    for bad_cell in [CellCoord([i32::MAX, 0, 0]), CellCoord([i32::MIN, 0, 0])] {
        let err = Op::Detach {
            cells: vec![bad_cell],
            kind: 1,
        }
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
        .unwrap_err();
        assert_eq!(err, EditError::OutOfRange { what: Field::Coord });
    }

    // 6. Detach with two far-apart resident cells (span 1088 > edit_axis_max) rejected cleanly.
    let err = Op::Detach {
        cells: vec![CellCoord([0, 0, 0]), CellCoord([135, 0, 0])],
        kind: 1,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .unwrap_err();
    assert_eq!(
        err,
        EditError::OutOfRange {
            what: Field::EditExtent
        }
    );
    assert_eq!(writer.world().voxel_hash(), before_hash);
}

/// Detaching a severed rock top whose lowest layer shares an `8^3` brick with an anchored stump
/// (plus `LIQUID` water in the air gap inside that same brick) must extract ONLY the isolated
/// floating top into the rigid body, leave the anchored stump and water completely untouched,
/// conserve voxel census voxel-for-voxel, and let the detached piece fall onto the stump.
#[test]
fn detach_split_brick_preserves_anchored_stump_and_liquid_and_conserves_census() {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2000,
        friction: 140,
        restitution: 20,
        ..Material::named("stone")
    });
    let water = table.push(Material {
        flags: MaterialFlags::LIQUID,
        density: 1000,
        ..Material::named("water")
    });
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    // Floor z=0..8, anchored stump [32..40, 32..40, 8..26], water in the gap z=26..30,
    // severed top [32..40, 32..40, 30..44]. Cell (4, 4, 3) (z=24..32) holds ALL THREE:
    // stump (z=24..26 = 128 stone), water (z=26..30 = 256 water), floating top (z=30..32 = 128 stone).
    let world = World::generate_with_threads(
        extent,
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < 8 {
                stone
            } else if (32..40).contains(&x) && (32..40).contains(&y) {
                if (8..26).contains(&z) || (30..44).contains(&z) {
                    stone
                } else if (26..30).contains(&z) {
                    water
                } else {
                    AIR
                }
            } else {
                AIR
            }
        }),
        &table,
        1,
    );
    let (mut writer, _r) = world.into_writer();
    let mut bw = BodyWorld::new(SolverSettings::default());
    let prefabs = PrefabRegistry::new();

    let w_before = world_census(writer.world());
    let bw_before = bw.voxel_census();
    let res = Op::Detach {
        cells: vec![
            CellCoord([4, 4, 3]),
            CellCoord([4, 4, 4]),
            CellCoord([4, 4, 5]),
        ],
        kind: 1,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .expect("split-brick detach succeeds");
    let OpResult::Detach(det) = res else {
        panic!("expected Detach, got {res:?}");
    };
    // Floating top is 8 * 8 * 14 = 896 stone voxels; anchored stump (z=24..26) and water stay!
    assert_ne!(det.body_id, 0);
    assert_eq!(det.detached, vec![(stone, 896)]);
    assert_eq!(
        writer
            .world()
            .count_in_box([32, 32, 30], [39, 39, 43])
            .unwrap(),
        vec![(AIR, 896)]
    );
    assert_eq!(
        writer
            .world()
            .count_in_box([32, 32, 24], [39, 39, 25])
            .unwrap(),
        vec![(stone, 128)],
        "anchored stump inside split brick must stay intact"
    );
    assert_eq!(
        writer
            .world()
            .count_in_box([32, 32, 26], [39, 39, 29])
            .unwrap(),
        vec![(water, 256)],
        "liquid inside split brick must stay intact"
    );
    let w_after = world_census(writer.world());
    let bw_after = bw.voxel_census();
    check_conservation(&w_before, &bw_before, &w_after, &bw_after, &[], &[]);
    assert_eq!(bw_after.get(&stone), Some(&896));
    assert_eq!(bw_after.get(&water), None);

    // Stepping gravity drops the detached body downward through the water onto the stump.
    let bid = BodyId(det.body_id);
    let start_z = bw.get(bid).unwrap().pos.0[2];
    for _ in 0..80 {
        bw.step(writer.world());
    }
    let end_z = bw.get(bid).unwrap().pos.0[2];
    assert!(
        end_z < start_z - 2 * FIXED_ONE,
        "detached body should fall onto stump: start_z={start_z} end_z={end_z}"
    );
}

/// Plan 0191 Phase 2: format-5 `LogFile` round-trips appended custom-density/friction/restitution
/// materials alongside `SpawnBody`/`BodyStep`/`Settle`, and replays bit-identically via both
/// `LogFile::replay` and `WorldWriter::replay_file_with_dynamics`.
#[test]
fn format_5_custom_physics_materials_round_trip_and_replay_via_both_entry_points() {
    let make_base = || {
        let mut table = MaterialTable::new();
        let floor = table.push(Material {
            density: 2500,
            friction: 180,
            restitution: 10,
            ..Material::named("floor")
        });
        let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
        World::generate(
            extent,
            &FnSource(move |[_, _, z]: [i32; 3]| if z < 8 { floor } else { AIR }),
            &table,
        )
    };

    let heavy = Material {
        density: 7800,
        friction: 220,
        restitution: 95,
        compressive_strength: 5000,
        tensile_strength: 4500,
        debris: 1,
        ..Material::named("iron")
    };
    let (mut writer, _r) = make_base().into_writer();
    let ids = writer
        .append_materials(std::slice::from_ref(&heavy))
        .unwrap();
    let iron = ids[0];
    assert_eq!(iron, 2);

    let prop = Arc::new(Prefab::uniform([4, 4, 4], iron));
    let mut prefabs = PrefabRegistry::new();
    let pid = prefabs.register(prop).unwrap();

    let mut bw = BodyWorld::new(SolverSettings::default());
    let mut log = OpLog::new();
    let ops = [
        Op::SpawnBody {
            prefab: pid,
            kind: 0,
            pos: Fixed3([24 * FIXED_ONE, 24 * FIXED_ONE, 14 * FIXED_ONE]),
            rot_q30: QUAT_Q30_IDENTITY,
            lin_vel: Fixed3([120, 0, 0]),
            ang_vel: [0, 2048, 0],
        },
        Op::BodyStep { ticks: 20 },
        Op::Settle { body_id: 1 },
    ];
    for (tick, op) in ops.iter().enumerate() {
        log.push(tick as u64, op.clone());
        op.apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
            .expect("live op succeeds");
    }
    let live_voxel_hash = writer.world().voxel_hash();
    let live_body_hash = bw.state_hash();

    let file = LogFile {
        seed: 99,
        source_version: 1,
        extent: ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        prefabs: prefabs.subset(log.prefab_ids()),
        ops: log,
        inputs: InputLog::new(),
        materials: writer.world().appended_materials(),
    };
    let bytes = file.encode();
    let decoded = LogFile::decode(&bytes).expect("format-5 file decodes");
    assert_eq!(decoded.materials, vec![heavy.clone()]);

    // Replay entry point 1: `LogFile::replay`.
    let (mut w1, _r1) = make_base().into_writer();
    let mut bw1 = BodyWorld::new(SolverSettings::default());
    for res in decoded.replay(&mut w1, Some(&mut bw1)) {
        res.expect("LogFile::replay op succeeds");
    }
    assert_eq!(w1.world().materials().get(iron), Some(&heavy));
    assert_eq!(w1.world().voxel_hash(), live_voxel_hash);
    assert_eq!(bw1.state_hash(), live_body_hash);

    // Replay entry point 2: `WorldWriter::replay_file_with_dynamics`.
    let (mut w2, _r2) = make_base().into_writer();
    let mut bw2 = BodyWorld::new(SolverSettings::default());
    let results2 = w2
        .replay_file_with_dynamics(&decoded, &mut bw2)
        .expect("replay_file_with_dynamics appends materials");
    for res in results2 {
        res.expect("replay_file_with_dynamics op succeeds");
    }
    assert_eq!(w2.world().materials().get(iron), Some(&heavy));
    assert_eq!(w2.world().voxel_hash(), live_voxel_hash);
    assert_eq!(bw2.state_hash(), live_body_hash);
}

/// Plan 0191 Phase 3: M3 boundary fixes (`integrate_quat_q30` at `i32::MAX`, `wake_region` at
/// `i32::MAX`, and `OpResult::Settle::edit_result().changed_from` invariant).
#[test]
fn boundary_fixes_quat_overflow_wake_region_max_and_settle_changed_from() {
    // 1. Extreme `ang_vel` at `i32::MAX` substeps cleanly without `i128` overflow and stays unit.
    let q = svet_physics::integrate_quat_q30(QUAT_Q30_IDENTITY, [i32::MAX, -i32::MAX, 0]);
    let norm2: i128 = q.iter().map(|&c| i128::from(c) * i128::from(c)).sum();
    let one2 = i128::from(svet_physics::Q30_ONE) * i128::from(svet_physics::Q30_ONE);
    assert!(
        (norm2 - one2).abs() < (one2 / 1_000_000),
        "integrated extreme quat not unit: q={q:?} norm2={norm2}"
    );

    // 2. `wake_region` at `i32::MAX` does not overflow `v + 1` in `i32`.
    let mut bw = BodyWorld::new(SolverSettings::default());
    bw.wake_region(
        VoxelCoord([0, 0, 0]),
        VoxelCoord([i32::MAX, i32::MAX, i32::MAX]),
    );

    // 3. `OpResult::Settle::edit_result()` populates `changed_from = [(AIR, total_placed)]`.
    let settle_res = OpResult::Settle(svet_world::SettleResult {
        body_id: 1,
        placed: vec![(2, 10), (3, 5)],
        gained: vec![],
        lost: vec![],
        touched: vec![svet_world::ChunkCoord([0, 0, 0])],
        aabb: Some((VoxelCoord([0, 0, 0]), VoxelCoord([3, 3, 3]))),
    });
    let er = settle_res.edit_result();
    assert_eq!(er.changed_from, vec![(AIR, 15)]);
    assert_eq!(er.touched, vec![svet_world::ChunkCoord([0, 0, 0])]);
    assert!(er.aabb.is_some());
}

#[derive(Default)]
struct ReplaySpill(std::sync::Mutex<BTreeMap<std::path::PathBuf, Vec<u8>>>);

impl svet_world::persist::SpillIo for ReplaySpill {
    fn write(
        &self,
        path: &std::path::Path,
        bytes: &[u8],
    ) -> Result<(), svet_world::persist::SpillError> {
        self.0
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn read(&self, path: &std::path::Path) -> Result<Vec<u8>, svet_world::persist::SpillError> {
        self.0
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or(svet_world::persist::SpillError::Io)
    }

    fn remove(&self, path: &std::path::Path) {
        self.0.lock().unwrap().remove(path);
    }
}

fn build_carve_fracture_scenario() -> (ChunkExtent, MaterialTable, PrefabRegistry, Vec<Op>) {
    let mut table = MaterialTable::new();
    let _bedrock = table.push(Material {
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
    let wood = table.push(Material {
        density: 800,
        friction: 150,
        restitution: 30,
        compressive_strength: 2_400,
        tensile_strength: 2_800,
        ..Material::named("oak")
    });

    let mut prefabs = PrefabRegistry::new();
    let beam = Arc::new(Prefab::from_fn([20, 4, 4], |_| Some(wood)));
    let masonry = Arc::new(Prefab::from_fn([12, 12, 12], |[x, y, z]| {
        let shell = !(2..10).contains(&x) || !(2..10).contains(&y) || !(2..10).contains(&z);
        Some(if shell { ashlar } else { rubble })
    }));
    let pid_beam = prefabs.register(beam).unwrap();
    let pid_masonry = prefabs.register(masonry).unwrap();

    let rot_beam = quat_q30_from_axis_angle([0, 0, 1], 40_035); // ~35 deg around Z
    let mut ops = vec![
        Op::SpawnBody {
            prefab: pid_beam,
            kind: 0,
            pos: Fixed3([18 * FIXED_ONE, 18 * FIXED_ONE, 11 * FIXED_ONE]),
            rot_q30: rot_beam,
            lin_vel: Fixed3([0; 3]),
            ang_vel: [0; 3],
        },
        Op::SpawnBody {
            prefab: pid_masonry,
            kind: 0,
            pos: Fixed3([44 * FIXED_ONE, 44 * FIXED_ONE, (8 + 80 + 6) * FIXED_ONE]),
            rot_q30: QUAT_Q30_IDENTITY,
            lin_vel: Fixed3([0; 3]),
            ang_vel: [0; 3],
        },
    ];
    for _ in 0..8 {
        ops.push(Op::BodyStep { ticks: 1 });
    }
    // Smooth carve splitting the rotated beam in half, followed by a ragged bite on one end.
    ops.push(Op::CarveBody {
        body_id: 1,
        shape: svet_world::Shape::Sphere {
            c: Fixed3([18 * FIXED_ONE, 18 * FIXED_ONE, 10 * FIXED_ONE]),
            r: 3 * FIXED_ONE,
        },
        ragged_seed: 0,
    });
    ops.push(Op::CarveBody {
        body_id: 1,
        shape: svet_world::Shape::Sphere {
            c: Fixed3([12 * FIXED_ONE, 14 * FIXED_ONE, 10 * FIXED_ONE]),
            r: 3 * FIXED_ONE,
        },
        ragged_seed: 0x0195_0005,
    });
    for _ in 0..160 {
        ops.push(Op::BodyStep { ticks: 1 });
    }
    (ChunkExtent::new([0, 0, 0], [1, 1, 2]), table, prefabs, ops)
}

fn verify_replay_vxp_round_trip(bw: &mut BodyWorld, world: &World) -> (u64, Vec<u8>) {
    for _ in 0..160 {
        bw.step(world);
        if bw.awake_count() == 0 {
            break;
        }
    }
    let pre_page_hash = bw.state_hash();
    let spill = Arc::new(ReplaySpill::default());
    let cfg = svet_world::persist::PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(std::path::PathBuf::from("replay-vxp")),
        world_key: 0x0195_0005,
    };
    let mut paged = svet_physics::PagedProps::with_io(cfg.clone(), spill.clone());
    let host_cc = svet_world::ChunkCoord([0, 0, 0]);
    let (n_paged, debris_to_settle) = bw.page_out_chunk(host_cc, &mut paged).unwrap();
    assert!(
        n_paged >= 2,
        "expected >= 2 sleeping split beam Props paged out, got {n_paged}"
    );
    let vxp_bytes = spill
        .0
        .lock()
        .unwrap()
        .get(&std::path::PathBuf::from("replay-vxp/props_0_0_0.vxp"))
        .expect(".vxp sidecar written")
        .clone();
    let mut fresh_paged = svet_physics::PagedProps::with_io(cfg, spill);
    let restored = bw
        .page_in_chunk(host_cc, &world.materials(), &mut fresh_paged)
        .unwrap();
    assert_eq!(restored, n_paged);
    if debris_to_settle.is_empty() {
        assert_eq!(bw.state_hash(), pre_page_hash);
    }
    (bw.state_hash(), vxp_bytes)
}

/// Plan 0195 Phase 5: cross-platform deterministic replay pin for `Op::CarveBody` (smooth +
/// ragged), seeded constitutive impact-plane fracture, `LogFile` byte round-trip,
/// `svet_net::mem_pair()` lockstep (`Server` + `OwnedClient` + `SharedClient`), and `.vxp`
/// `PagedProps` sidecar paging (`docs/nfr.md` §6, ADR-0137).
#[test]
fn carve_fracture_and_vxp_paging_replay_and_sync_bit_identically() {
    let (extent, table, prefabs, ops) = build_carve_fracture_scenario();
    let make_world = || {
        World::generate_with_threads(
            extent,
            &FnSource(|[_, _, z]: [i32; 3]| if z < 8 { 1 } else { AIR }),
            &table,
            1,
        )
    };

    // 1. Direct execution verifying exact per-op voxel conservation (world + bodies + carved + bursts).
    let (mut writer, _r) = make_world().into_writer();
    let mut bw = BodyWorld::new(SolverSettings::default());
    let mut log = OpLog::new();
    let mut saw_split = false;
    let mut saw_fracture = false;
    let mut total_bursts = 0usize;
    for (i, op) in ops.iter().enumerate() {
        let w_before = world_census(writer.world());
        let bw_before = bw.voxel_census();
        let res = op
            .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
            .expect("op succeeds");
        log.push(i as u64, op.clone());
        let w_after = world_census(writer.world());
        let bw_after = bw.voxel_census();
        let bursts = bw.drain_rubble_bursts();
        total_bursts += bursts.len();
        let events = bw.drain_contact_events();
        if events.iter().any(|e| e.fractured) {
            saw_fracture = true;
        }
        let mut lost: BTreeMap<MaterialId, u32> = BTreeMap::new();
        for b in &bursts {
            for &(m, n) in &b.counts {
                *lost.entry(m).or_insert(0) += n;
            }
        }
        match &res {
            OpResult::SpawnBody(s) => {
                check_conservation(&w_before, &bw_before, &w_after, &bw_after, &s.voxels, &[]);
            }
            OpResult::CarveBody(c) => {
                if !c.spawned.is_empty() {
                    saw_split = true;
                }
                for &(m, n) in &c.removed {
                    *lost.entry(m).or_insert(0) += n;
                }
                let lost_vec: Vec<(MaterialId, u32)> = lost.into_iter().collect();
                check_conservation(&w_before, &bw_before, &w_after, &bw_after, &[], &lost_vec);
            }
            OpResult::BodyStep(_) => {
                let lost_vec: Vec<(MaterialId, u32)> = lost.into_iter().collect();
                check_conservation(&w_before, &bw_before, &w_after, &bw_after, &[], &lost_vec);
            }
            _ => {}
        }
    }
    assert!(saw_split, "beam carve must split into child Prop");
    assert!(saw_fracture, "8 m masonry drop must fracture on impact");
    assert!(total_bursts > 0, "expected RubbleBurst emissions");
    let voxel_hash = writer.world().voxel_hash();
    let body_hash = bw.state_hash();

    // 2. LogFile byte round-trip + bit-identical replay.
    let file = LogFile {
        seed: 0x0195_0005,
        source_version: 1,
        extent,
        prefabs: prefabs.subset(log.prefab_ids()),
        ops: log,
        inputs: InputLog::new(),
        materials: Vec::new(),
    };
    let bytes = file.encode();
    let decoded = LogFile::decode(&bytes).expect("LogFile decodes");
    let (mut rw, _rr) = make_world().into_writer();
    let mut rbw = BodyWorld::new(SolverSettings::default());
    for res in decoded.replay(&mut rw, Some(&mut rbw)) {
        res.expect("replayed op succeeds");
    }
    assert_eq!(rw.world().voxel_hash(), voxel_hash);
    assert_eq!(rbw.state_hash(), body_hash);

    // 3. svet_net::mem_pair() lockstep replication (Server + OwnedClient + SharedClient).
    verify_net_sync(0x0195_0005, &make_world, &prefabs, &ops, voxel_hash);

    // 4. .vxp sidecar paging round-trip on sleeping carved Props; hash .vxp bytes too.
    let (post_page_hash, vxp_bytes) = verify_replay_vxp_round_trip(&mut bw, writer.world());

    let mut h = Fnv1a::default();
    h.write(&voxel_hash.to_le_bytes());
    h.write(&body_hash.to_le_bytes());
    h.write(&post_page_hash.to_le_bytes());
    h.write(&bytes);
    h.write(&vxp_bytes);
    let pin = h.finish();
    // Cross-platform determinism vector pin (docs/nfr.md §6, Plan 0195 Phase 5, ADR-0137,
    // updated for Plan 0205 Phase 2 series-compliance restitution and yield clamping).
    assert_eq!(pin, 0x7f72_7588_c27f_38e0);
}

fn build_shear_cascade_world(extent: ChunkExtent, table: &MaterialTable) -> World {
    let (bedrock, stone, wood) = (1, 2, 3);
    World::generate_with_threads(
        extent,
        &FnSource(move |[x, y, z]: [i32; 3]| {
            let y_mid = (16..32).contains(&y);
            let y_span = (24..32).contains(&y);
            let is_wood = ((64..128).contains(&x) && y_span && (24..26).contains(&z))
                || ((88..96).contains(&x) && y_span && (8..24).contains(&z));
            let is_stone = ((88..104).contains(&x) && y_mid && (26..152).contains(&z))
                || ((48..88).contains(&x) && y_span && (128..136).contains(&z))
                || ((0..48).contains(&x) && (16..40).contains(&y) && (8..168).contains(&z));
            if is_wood {
                wood
            } else if is_stone {
                stone
            } else if (0..8).contains(&z) {
                bedrock
            } else {
                AIR
            }
        }),
        table,
        1,
    )
}

fn build_shear_cascade_table() -> MaterialTable {
    let mut table = MaterialTable::new();
    table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3_000,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    table.push(Material {
        density: 2_600,
        friction: 170,
        restitution: 20,
        compressive_strength: 1_800,
        tensile_strength: 180,
        ..Material::named("tower stone")
    });
    table.push(Material {
        density: 650,
        friction: 150,
        restitution: 20,
        compressive_strength: 220,
        tensile_strength: 300,
        ..Material::named("roof wood")
    });
    table
}

/// Plan 0197 Phase 5: cross-platform deterministic replay pin for cantilever-shear seam +
/// `Op::Detach`, momentum-conserving `RigidBody`-into-world impact crushing, `LogFile` byte
/// round-trip and `svet_net::mem_pair()` lockstep (`docs/nfr.md` §6, ADR-0139).
#[test]
fn shear_crush_and_cascade_replay_and_sync_bit_identically() {
    use svet_world::{Anchors, CoarseGrid, EditOp, Mode, StressSettings, find_overstressed};

    let table = build_shear_cascade_table();
    let extent = ChunkExtent::new([0, 0, 0], [3, 1, 3]);
    let make_world = || build_shear_cascade_world(extent, &table);

    struct Run {
        writer: svet_world::WorldWriter,
        coarse: CoarseGrid,
        bw: BodyWorld,
        prefabs: PrefabRegistry,
        log: OpLog,
        ops: Vec<Op>,
        tick: u64,
    }
    impl Run {
        fn apply(&mut self, op: Op) -> OpResult {
            let res = op
                .apply_with_dynamics(&mut self.writer, &self.prefabs, Some(&mut self.bw))
                .unwrap();
            let _ = self.coarse.update(self.writer.world(), &res.edit_result());
            self.log.push(self.tick, op.clone());
            self.ops.push(op);
            self.tick += 1;
            res
        }
    }

    let (writer, _r) = make_world().into_writer();
    let coarse = CoarseGrid::build(writer.world());
    let mut run = Run {
        writer,
        coarse,
        bw: BodyWorld::new(SolverSettings::default()),
        prefabs: PrefabRegistry::new(),
        log: OpLog::new(),
        ops: Vec::new(),
        tick: 0,
    };

    let cut = Op::Edit(EditOp::box_(
        Fixed3([88 * FIXED_ONE, 16 * FIXED_ONE, 26 * FIXED_ONE]),
        Fixed3([104 * FIXED_ONE, 32 * FIXED_ONE, 120 * FIXED_ONE]),
        Mode::Carve,
    ));
    let cut_res = run.apply(cut);
    let changed = svet_net::cells_in(cut_res.aabb());
    let failures = find_overstressed(
        run.writer.world(),
        &run.coarse,
        &StressSettings::DEFAULT,
        &Anchors::default(),
        &changed,
    );
    assert!(!failures.is_empty(), "pier cut must trigger abutment shear");
    for f in &failures {
        run.apply(Op::Edit(f.seam));
        run.apply(Op::Detach {
            cells: f.cells.clone(),
            kind: u8::from(!f.wood_prop),
        });
    }

    let (mut crushes, mut secondary_detaches) = (0usize, 0usize);
    for _ in 0..130 {
        if let OpResult::BodyStep(bs) = run.apply(Op::BodyStep { ticks: 1 }) {
            crushes += usize::from(!bs.crushed.is_empty());
            if let Some(aabb) = bs.aabb {
                let c = svet_net::cells_in(Some(aabb));
                let (regs, _) = svet_world::SupportSettings::DEFAULT
                    .find_unsupported_or_disconnected_with_stats(
                        run.writer.world(),
                        &run.coarse,
                        &Anchors::default(),
                        &c,
                    );
                for r in regs {
                    run.apply(Op::Detach {
                        cells: r.cells,
                        kind: 1,
                    });
                    secondary_detaches += 1;
                }
            }
        }
    }
    assert!(crushes >= 1 && secondary_detaches >= 1);

    let (voxel_hash, body_hash) = (run.writer.world().voxel_hash(), run.bw.state_hash());
    let bytes = LogFile {
        seed: 0x0197_0005,
        source_version: 1,
        extent,
        prefabs: run.prefabs.subset(run.log.prefab_ids()),
        ops: run.log,
        inputs: InputLog::new(),
        materials: Vec::new(),
    }
    .encode();
    let decoded = LogFile::decode(&bytes).expect("LogFile decodes");
    let (mut rw, _rr) = make_world().into_writer();
    let mut rbw = BodyWorld::new(SolverSettings::default());
    for res in decoded.replay(&mut rw, Some(&mut rbw)) {
        res.expect("replayed op succeeds");
    }
    assert_eq!(rw.world().voxel_hash(), voxel_hash);
    assert_eq!(rbw.state_hash(), body_hash);
    verify_net_sync(0x0197_0005, &make_world, &run.prefabs, &run.ops, voxel_hash);

    let mut h = Fnv1a::default();
    h.write(&voxel_hash.to_le_bytes());
    h.write(&body_hash.to_le_bytes());
    h.write(&bytes);
    let pin = h.finish();
    // Cross-platform determinism vector pin (docs/nfr.md §6, Plan 0197 Phase 5, ADR-0139,
    // updated for Plan 0205 Phase 5 masonry boulder preservation and fracture cooldown tuning).
    assert_eq!(pin, 0x10f5_a496_5fb5_5b35);
}

/// Plan 0219 Phase 2: combined world crush, impact fracture, flexural spire buckling and
/// `sleep_x`-indexed stack waking produce bit-identical `voxel_hash()` and `state_hash()`
/// between warm `PhysicsScratch` + incremental wake and per-tick cold scratch + full wake rebuild.
#[test]
fn constitutive_crush_fracture_buckle_and_indexed_wake_match_cold_scratch() {
    use svet_physics::BodyKind;
    use svet_world::{Dynamics, EditOp, Mode};

    let mut table = build_shear_cascade_table();
    let brittle = table.push(Material {
        density: 2_300,
        friction: 170,
        restitution: 12,
        compressive_strength: 240,
        tensile_strength: 60,
        ..Material::named("brittle ashlar")
    });
    let extent = ChunkExtent::new([0, 0, 0], [3, 2, 4]);
    let make_scene = || {
        let (mut writer, _) =
            World::generate_with_threads(extent, &UniformSource(AIR), &table, 1).into_writer();
        writer
            .apply(&EditOp::box_(
                Fixed3([0, 0, 0]),
                Fixed3([192 * FIXED_ONE, 128 * FIXED_ONE, 8 * FIXED_ONE]),
                Mode::Fill(1),
            ))
            .unwrap();
        writer
            .apply(&EditOp::box_(
                Fixed3([16 * FIXED_ONE, 16 * FIXED_ONE, 24 * FIXED_ONE]),
                Fixed3([56 * FIXED_ONE, 56 * FIXED_ONE, 26 * FIXED_ONE]),
                Mode::Fill(3),
            ))
            .unwrap();

        let mut bw = BodyWorld::new(SolverSettings {
            sleep_ticks: 6,
            ..SolverSettings::default()
        });
        let crate_6 = Arc::new(Prefab::new([6, 6, 6], vec![2; 216], None));
        for k in 0..3i64 {
            bw.spawn(
                BodyKind::Prop,
                Arc::clone(&crate_6),
                &table,
                Fixed3([96 * FIXED_ONE, 48 * FIXED_ONE, (11 + k * 6) * FIXED_ONE + 2]),
                QUAT_Q30_IDENTITY,
            )
            .unwrap();
        }
        for _ in 0..40 {
            bw.step(writer.world());
        }
        assert_eq!(bw.awake_count(), 0);

        // 1. Heavy stone block smashing wooden roof (crush).
        let heavy = Arc::new(Prefab::new([12, 12, 12], vec![2; 1728], None));
        bw.spawn(
            BodyKind::Debris,
            heavy,
            &table,
            Fixed3([36 * FIXED_ONE, 36 * FIXED_ONE, 118 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
        // 2. Brittle block dropping onto sleeping 3-crate stack (wake + fracture).
        let brittle_blk = Arc::new(Prefab::new([10, 10, 10], vec![brittle; 1000], None));
        bw.spawn(
            BodyKind::Prop,
            brittle_blk,
            &table,
            Fixed3([96 * FIXED_ONE, 48 * FIXED_ONE, 106 * FIXED_ONE]),
            quat_q30_from_axis_angle([1, 0, 0], 1800),
        )
        .unwrap();
        // 3. Leaning slender brittle column (buckle).
        let column = Arc::new(Prefab::new([6, 6, 72], vec![brittle; 6 * 6 * 72], None));
        bw.spawn(
            BodyKind::Debris,
            column,
            &table,
            Fixed3([140 * FIXED_ONE, 64 * FIXED_ONE, 46 * FIXED_ONE]),
            quat_q30_from_axis_angle([0, Q30_ONE, 0], 26_000),
        )
        .unwrap();
        (writer, bw)
    };

    let (mut w_warm, mut bw_warm) = make_scene();
    let (mut w_cold, mut bw_cold) = make_scene();
    bw_cold.set_force_compound_narrowphase(true);
    bw_cold.set_force_full_wake_manifold_rebuild(true);

    let mut saw_crush = false;
    let mut saw_rubble = false;
    for tick in 1..=95u32 {
        bw_cold.reset_physics_scratch();
        let r_warm = bw_warm.body_step(&mut w_warm, 1).unwrap();
        let r_cold = bw_cold.body_step(&mut w_cold, 1).unwrap();
        saw_crush |= !r_warm.crushed.is_empty();
        let b_warm = bw_warm.drain_rubble_bursts();
        let b_cold = bw_cold.drain_rubble_bursts();
        saw_rubble |= !b_warm.is_empty();
        assert_eq!(r_warm, r_cold, "BodyStepResult diverged at tick {tick}");
        assert_eq!(b_warm, b_cold, "RubbleBursts diverged at tick {tick}");
        assert_eq!(
            bw_warm.state_hash(),
            bw_cold.state_hash(),
            "state_hash diverged at tick {tick}"
        );
    }
    assert!(saw_crush && saw_rubble);
    assert_eq!(w_warm.world().voxel_hash(), w_cold.world().voxel_hash());
}
