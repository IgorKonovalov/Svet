//! Phase 3 replay & network lockstep tests for `svet-physics`: 8 seeded 128-tick runs of
//! `SpawnBody`, `Detach`, `BodyStep` and `Settle` conserving voxel census up to
//! `SettleResult::{gained, lost}`, replaying bit-identically from `LogFile` bytes and across
//! `svet_net::mem_pair()` (`Server`, `OwnedClient`, `SharedClient`) with `0` `Desync` errors,
//! and pinning cross-platform determinism hashes (Plan 0172, `docs/nfr.md` §6).

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_net::{Client, Event, NoLogic, Server, mem_pair};
use svet_physics::{BodyWorld, SolverSettings, quat_q30_from_axis_angle};
use svet_world::hash::{Fnv1a, SplitMix64};
use svet_world::layout::BRICK_VOXELS;
use svet_world::{
    AIR, CellCoord, ChunkExtent, FIXED_ONE, Fixed3, FnSource, InputLog, LogFile, Material,
    MaterialId, MaterialTable, Op, OpLog, OpResult, Prefab, PrefabRegistry, World,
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
    // Cross-platform determinism vector pin (docs/nfr.md §6, Plan 0172 Phase 3/4, LOG_FORMAT 4).
    assert_eq!(batch_hash, 0xc658_2b30_5c3d_4c36);
}
