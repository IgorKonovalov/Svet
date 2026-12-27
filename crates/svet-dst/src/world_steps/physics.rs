//! Plan 0195 Phase 3 DST scenarios: seeded `Op::CarveBody` (smooth + ragged), brittle
//! `Material::strength` impact fracture during `Op::BodyStep`, `Op::Settle`, and `.vxp`
//! `PagedProps` paging across `Server`, `OwnedClient`, `SharedClient` and `LogFile` replay.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use svet_physics::{BodyId, BodyKind, BodyWorld, PagedProps, QUAT_Q30_IDENTITY, SolverSettings};
use svet_world::hash::{Fnv1a, SplitMix64};
use svet_world::persist::{PersistConfig, SpillError, SpillIo};
use svet_world::{
    AIR, ChunkCoord, ChunkExtent, FIXED_ONE, Fixed3, FnSource, InputLog, LogFile, Material,
    MaterialFlags, MaterialId, MaterialTable, Op, OpLog, OpResult, Prefab, PrefabRegistry, Shape,
    World,
};

use super::verify_physics_replay_and_net;
use crate::invariants;

/// Summary of one Plan 0195 carve/fracture/step DST run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarveFractureRun {
    /// Scenario seed.
    pub seed: u64,
    /// Total ops applied.
    pub ops: usize,
    /// `Op::CarveBody` ops that removed at least one voxel.
    pub carves: usize,
    /// Impact fractures triggered during `Op::BodyStep`.
    pub fractures: usize,
    /// Total `RubbleBurst`s drained across carving and fracture.
    pub rubble_bursts: usize,
    /// Sleeping `Prop`s paged out to `.vxp` and restored bit-identically.
    pub paged_restored: usize,
    /// Final world voxel hash.
    pub voxel_hash: u64,
    /// Final `BodyWorld::state_hash()`.
    pub body_hash: u64,
    /// Combined hash over voxel hash, body hash and encoded `LogFile`.
    pub combined_hash: u64,
}

#[derive(Default)]
struct DstSpill(Mutex<BTreeMap<PathBuf, Vec<u8>>>);

impl SpillIo for DstSpill {
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), SpillError> {
        self.0
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }
    fn read(&self, path: &Path) -> Result<Vec<u8>, SpillError> {
        self.0
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or(SpillError::Io)
    }
    fn remove(&self, path: &Path) {
        self.0.lock().unwrap().remove(path);
    }
}

fn add_u32(map: &mut BTreeMap<MaterialId, u64>, counts: &[(MaterialId, u32)]) {
    for &(m, n) in counts {
        *map.entry(m).or_insert(0) += u64::from(n);
    }
}

fn make_arena(seed: u64) -> (ChunkExtent, MaterialTable, PrefabRegistry, [u64; 2]) {
    let mut table = MaterialTable::new();
    let _bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3000,
        strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let rubble = table.push(Material {
        density: 1800,
        friction: 160,
        restitution: 15,
        strength: 250,
        ..Material::named("rubble_core")
    });
    let ashlar = table.push(Material {
        density: 2200,
        friction: 160,
        restitution: 20,
        strength: 250,
        debris: rubble,
        ..Material::named("ashlar")
    });
    let wood = table.push(Material {
        density: 800,
        friction: 150,
        restitution: 30,
        strength: 2_400,
        ..Material::named("oak")
    });

    let mut prefabs = PrefabRegistry::new();
    let beam = Arc::new(Prefab::from_fn([16, 4, 4], |_| Some(wood)));
    let masonry = Arc::new(Prefab::from_fn([12, 12, 12], |[x, y, z]| {
        let shell = !(2..10).contains(&x) || !(2..10).contains(&y) || !(2..10).contains(&z);
        Some(if shell { ashlar } else { rubble })
    }));
    let pid_beam = prefabs.register(beam).expect("beam registers");
    let pid_masonry = prefabs.register(masonry).expect("masonry registers");
    let _ = seed;
    (
        ChunkExtent::new([0, 0, 0], [1, 1, 2]),
        table,
        prefabs,
        [pid_beam, pid_masonry],
    )
}

fn build_world(extent: ChunkExtent, table: &MaterialTable) -> World {
    World::generate_with_threads(
        extent,
        &FnSource(|[_, _, z]: [i32; 3]| if z < 8 { 1 } else { AIR }),
        table,
        1,
    )
}

/// Runs one seeded carve/fracture/step/paging DST scenario: spawns a wooden beam `Prop` and a
/// brittle `12^3` masonry block dropped from `8 m`, carves the beam in half (smooth or ragged),
/// steps until the masonry shatters on bedrock and settles, verifies exact per-material voxel
/// conservation across every op (world + live bodies + carved removed + RubbleBursts + Settle),
/// checks `LogFile` byte replay + `OwnedClient`/`SharedClient` sync with `0` `Desync`, and
/// verifies `.vxp` `PagedProps` round-trip bit-equality on sleeping props.
pub fn run_carve_fracture_seed(seed: u64) -> Result<CarveFractureRun, String> {
    let (extent, table, prefabs, [pid_beam, pid_masonry]) = make_arena(seed);
    let make_world = || build_world(extent, &table);
    let mut rng = SplitMix64(seed ^ 0x0195_cafe_babe_0003);

    let beam_x = (14 + rng.range(0, 6)) * FIXED_ONE;
    let beam_y = (14 + rng.range(0, 6)) * FIXED_ONE;
    let masonry_x = (42 + rng.range(0, 8)) * FIXED_ONE;
    let masonry_y = (42 + rng.range(0, 8)) * FIXED_ONE;
    let ragged_seed = if seed & 1 == 0 {
        0
    } else {
        (seed as u32) * 17 + 3
    };

    let mut ops: Vec<Op> = Vec::new();
    // 1. Spawn wooden beam Prop near floor.
    ops.push(Op::SpawnBody {
        prefab: pid_beam,
        kind: 0,
        pos: Fixed3([beam_x, beam_y, 12 * FIXED_ONE]),
        rot_q30: QUAT_Q30_IDENTITY,
        lin_vel: Fixed3([0; 3]),
        ang_vel: [0; 3],
    });
    // 2. Spawn brittle 12^3 masonry block at 8 m above floor (z = 8 + 80 + 6 = 94).
    ops.push(Op::SpawnBody {
        prefab: pid_masonry,
        kind: 0,
        pos: Fixed3([masonry_x, masonry_y, (8 + 80 + 6) * FIXED_ONE]),
        rot_q30: QUAT_Q30_IDENTITY,
        lin_vel: Fixed3([0; 3]),
        ang_vel: [0; 3],
    });
    // 3. Step 10 ticks so the beam lands, then carve the middle of the beam (body 1).
    for _ in 0..10 {
        ops.push(Op::BodyStep { ticks: 1 });
    }
    ops.push(Op::CarveBody {
        body_id: 1,
        shape: Shape::Sphere {
            c: Fixed3([beam_x, beam_y, 10 * FIXED_ONE]),
            r: 3 * FIXED_ONE,
        },
        ragged_seed,
    });
    // 4. Step 82 more ticks so the 8 m masonry drop impacts bedrock (~tick 72), fractures, and tumbles.
    for _ in 0..82 {
        ops.push(Op::BodyStep { ticks: 1 });
    }

    let (mut direct_writer, _res) = make_world().into_writer();
    let mut direct_bw = BodyWorld::new(SolverSettings::default());
    let mut op_log = OpLog::new();
    let mut carves = 0usize;
    let mut fractures = 0usize;
    let mut rubble_bursts = 0usize;

    for (tick, op) in ops.iter().enumerate() {
        let before_world = invariants::world_voxel_census(direct_writer.world());
        let before_bodies = direct_bw.voxel_census();
        let res = op
            .apply_with_dynamics(&mut direct_writer, &prefabs, Some(&mut direct_bw))
            .map_err(|e| format!("seed {seed} tick {tick} op failed: {e}"))?;
        op_log.push(tick as u64, op.clone());

        let after_world = invariants::world_voxel_census(direct_writer.world());
        let after_bodies = direct_bw.voxel_census();
        let bursts = direct_bw.drain_rubble_bursts();
        rubble_bursts += bursts.len();
        let events = direct_bw.drain_contact_events();
        fractures += events.iter().filter(|e| e.fractured).count();

        let mut lost_map: BTreeMap<MaterialId, u64> = BTreeMap::new();
        for b in &bursts {
            add_u32(&mut lost_map, &b.counts);
        }
        match &res {
            OpResult::SpawnBody(r) => {
                invariants::physics_census_conserved(
                    &before_world,
                    &before_bodies,
                    &after_world,
                    &after_bodies,
                    &r.voxels,
                    &[],
                )?;
            }
            OpResult::CarveBody(r) => {
                if !r.removed.is_empty() {
                    carves += 1;
                }
                add_u32(&mut lost_map, &r.removed);
                let lost: Vec<(MaterialId, u32)> =
                    lost_map.into_iter().map(|(m, n)| (m, n as u32)).collect();
                invariants::physics_census_conserved(
                    &before_world,
                    &before_bodies,
                    &after_world,
                    &after_bodies,
                    &[],
                    &lost,
                )?;
            }
            OpResult::BodyStep(_) => {
                let lost: Vec<(MaterialId, u32)> =
                    lost_map.into_iter().map(|(m, n)| (m, n as u32)).collect();
                invariants::physics_census_conserved(
                    &before_world,
                    &before_bodies,
                    &after_world,
                    &after_bodies,
                    &[],
                    &lost,
                )?;
            }
            OpResult::Settle(r) => {
                invariants::physics_census_conserved(
                    &before_world,
                    &before_bodies,
                    &after_world,
                    &after_bodies,
                    &r.gained,
                    &r.lost,
                )?;
            }
            _ => {}
        }
    }

    let direct_voxel_hash = direct_writer.world().voxel_hash();
    let direct_body_hash = direct_bw.state_hash();
    let encoded = verify_physics_replay_and_net(
        seed,
        extent,
        &prefabs,
        &ops,
        op_log,
        (direct_voxel_hash, direct_body_hash),
        &make_world,
    )?;

    let paged_restored = verify_vxp_prop_round_trip(seed, &mut direct_bw, direct_writer.world())?;

    let mut h = Fnv1a::default();
    h.write(&direct_voxel_hash.to_le_bytes());
    h.write(&direct_body_hash.to_le_bytes());
    h.write(&encoded);
    let _ = (InputLog::new(), LogFile::decode);
    Ok(CarveFractureRun {
        seed,
        ops: ops.len(),
        carves,
        fractures,
        rubble_bursts,
        paged_restored,
        voxel_hash: direct_voxel_hash,
        body_hash: direct_body_hash,
        combined_hash: h.finish(),
    })
}

fn verify_vxp_prop_round_trip(
    seed: u64,
    bw: &mut BodyWorld,
    world: &World,
) -> Result<usize, String> {
    for _ in 0..120 {
        bw.step(world);
        if bw.awake_count() == 0 {
            break;
        }
    }
    let pre_page_hash = bw.state_hash();
    let spill = Arc::new(DstSpill::default());
    let cfg = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(PathBuf::from("dst-vxp")),
        world_key: seed,
    };
    let mut paged = PagedProps::with_io(cfg.clone(), spill.clone());
    let prop_chunks: Vec<ChunkCoord> = bw
        .bodies()
        .iter()
        .filter(|b| b.kind == BodyKind::Prop && b.sleeping)
        .map(|b| {
            ChunkCoord(
                b.pos
                    .0
                    .map(|v| (v.div_euclid(FIXED_ONE) as i32).div_euclid(64)),
            )
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut paged_out = 0usize;
    let mut settle_ids: Vec<BodyId> = Vec::new();
    for cc in &prop_chunks {
        let (n, debris) = bw
            .page_out_chunk(*cc, &mut paged)
            .map_err(|e| format!("seed {seed} page_out failed: {e}"))?;
        paged_out += n;
        settle_ids.extend(debris);
    }
    let mut fresh_paged = PagedProps::with_io(cfg, spill);
    let mut paged_restored = 0usize;
    let mats = world.materials();
    for cc in &prop_chunks {
        paged_restored += bw
            .page_in_chunk(*cc, &mats, &mut fresh_paged)
            .map_err(|e| format!("seed {seed} page_in failed: {e}"))?;
    }
    if paged_out != paged_restored {
        return Err(format!(
            "seed {seed}: paged out {paged_out} props but restored {paged_restored}"
        ));
    }
    if settle_ids.is_empty() && bw.state_hash() != pre_page_hash {
        return Err(format!(
            "seed {seed}: state_hash differed after .vxp page round-trip"
        ));
    }
    Ok(paged_restored)
}
