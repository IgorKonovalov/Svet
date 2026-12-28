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
    AIR, ChunkCoord, ChunkExtent, FIXED_ONE, Fixed3, FnSource, Material, MaterialFlags, MaterialId,
    MaterialTable, Op, OpLog, OpResult, Prefab, PrefabRegistry, Shape, World,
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

fn make_arena() -> (ChunkExtent, MaterialTable, PrefabRegistry, [u64; 2]) {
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
    let beam = Arc::new(Prefab::from_fn([16, 4, 4], |_| Some(wood)));
    let masonry = Arc::new(Prefab::from_fn([12, 12, 12], |[x, y, z]| {
        let shell = !(2..10).contains(&x) || !(2..10).contains(&y) || !(2..10).contains(&z);
        Some(if shell { ashlar } else { rubble })
    }));
    let pid_beam = prefabs.register(beam).expect("beam registers");
    let pid_masonry = prefabs.register(masonry).expect("masonry registers");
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
    let (extent, table, prefabs, [pid_beam, pid_masonry]) = make_arena();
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

/// Summary of one Plan 0197 Phase 3 shear + world-crush + cascading-collapse DST run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShearCrushCascadeRun {
    /// Scenario seed.
    pub seed: u64,
    /// Number of shear seam cuts triggered via `Host::overstressed`.
    pub shears: usize,
    /// Number of `Op::BodyStep` ticks that crushed static world voxels (`!crushed.is_empty()`).
    pub crushes: usize,
    /// Total `Op::Detach` ops applied (primary sheared upper block + cascading lower-span halves).
    pub detaches: usize,
    /// Final world voxel hash.
    pub voxel_hash: u64,
    /// Final `BodyWorld::state_hash()`.
    pub body_hash: u64,
    /// Combined deterministic hash over voxel hash, body hash and encoded `LogFile`.
    pub combined_hash: u64,
}

/// Minimal deterministic cascade logic exercising `Host::overstressed`, `Op::Edit(seam)`,
/// `Op::Detach`, `Op::BodyStep`, and `step.aabb -> Host::unsupported` secondary detachment
/// inside `svet_net::Server`.
struct CascadeDstLogic {
    pier_cut: svet_world::EditOp,
    bodies_live: u32,
    shears: usize,
    crushes: usize,
    detaches: usize,
}

impl svet_net::Logic for CascadeDstLogic {
    fn init(&mut self, _host: &mut dyn svet_net::Host, _seed: u64) {}

    fn tick(
        &mut self,
        host: &mut dyn svet_net::Host,
        tick: u64,
        _inputs: &[svet_net::ClientInput],
    ) -> svet_net::TickOutput {
        if tick == 0 {
            if let Ok(r) = host.apply(Op::Edit(self.pier_cut)) {
                self.run_collapse(host, r.aabb());
            }
            return svet_net::TickOutput::default();
        }
        if self.bodies_live > 0
            && let Ok(OpResult::BodyStep(step)) = host.apply(Op::BodyStep { ticks: 1 })
        {
            if !step.crushed.is_empty() {
                self.crushes += 1;
            }
            if step.aabb.is_some() {
                self.run_collapse(host, step.aabb);
            }
        }
        svet_net::TickOutput::default()
    }
}

impl CascadeDstLogic {
    fn run_collapse(
        &mut self,
        host: &mut dyn svet_net::Host,
        aabb: Option<(svet_world::VoxelCoord, svet_world::VoxelCoord)>,
    ) {
        let changed = svet_net::cells_in(aabb);
        if changed.is_empty() {
            return;
        }
        for region in host.unsupported(&changed) {
            if let Ok(OpResult::Detach(d)) = host.apply(Op::Detach {
                cells: region.cells,
                kind: 1,
            }) && d.body_id != 0
            {
                self.bodies_live += 1;
                self.detaches += 1;
            }
        }
        for failure in host.overstressed(&changed) {
            if host.apply(Op::Edit(failure.seam)).is_ok() {
                self.shears += 1;
                let kind = u8::from(!failure.wood_prop);
                if let Ok(OpResult::Detach(d)) = host.apply(Op::Detach {
                    cells: failure.cells,
                    kind,
                }) && d.body_id != 0
                {
                    self.bodies_live += 1;
                    self.detaches += 1;
                }
            }
        }
    }
}

struct SharedBw(Arc<Mutex<BodyWorld>>);

impl svet_world::Dynamics for SharedBw {
    fn on_world_edit(&mut self, aabb: (svet_world::VoxelCoord, svet_world::VoxelCoord)) {
        self.0.lock().unwrap().on_world_edit(aabb);
    }
    fn spawn_body(
        &mut self,
        w: &mut svet_world::WorldWriter,
        p: &PrefabRegistry,
        prefab: u64,
        kind: u8,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> Result<svet_world::SpawnBodyResult, svet_world::EditError> {
        self.0
            .lock()
            .unwrap()
            .spawn_body(w, p, prefab, kind, pose, vel)
    }
    fn detach(
        &mut self,
        w: &mut svet_world::WorldWriter,
        cells: &[svet_world::CellCoord],
        kind: u8,
    ) -> Result<svet_world::DetachResult, svet_world::EditError> {
        self.0.lock().unwrap().detach(w, cells, kind)
    }
    fn body_step(
        &mut self,
        w: &mut svet_world::WorldWriter,
        ticks: u16,
    ) -> Result<svet_world::BodyStepResult, svet_world::EditError> {
        self.0.lock().unwrap().body_step(w, ticks)
    }
    fn settle(
        &mut self,
        w: &mut svet_world::WorldWriter,
        body_id: u32,
    ) -> Result<svet_world::SettleResult, svet_world::EditError> {
        self.0.lock().unwrap().settle(w, body_id)
    }
    fn carve_body(
        &mut self,
        w: &mut svet_world::WorldWriter,
        body_id: u32,
        shape: Shape,
        ragged_seed: u32,
    ) -> Result<svet_world::CarveBodyResult, svet_world::EditError> {
        self.0
            .lock()
            .unwrap()
            .carve_body(w, body_id, shape, ragged_seed)
    }
}

struct TrackedCascadeLogic {
    inner: CascadeDstLogic,
    out: Arc<Mutex<(usize, usize, usize)>>,
}

impl svet_net::Logic for TrackedCascadeLogic {
    fn init(&mut self, host: &mut dyn svet_net::Host, seed: u64) {
        self.inner.init(host, seed);
    }
    fn tick(
        &mut self,
        host: &mut dyn svet_net::Host,
        tick: u64,
        inputs: &[svet_net::ClientInput],
    ) -> svet_net::TickOutput {
        let res = self.inner.tick(host, tick, inputs);
        *self.out.lock().unwrap() = (self.inner.shears, self.inner.crushes, self.inner.detaches);
        res
    }
}

/// Runs one seeded Plan 0197 shear + world-crush + cascading secondary detachment + replay DST
/// scenario through `svet_net::Server` + real `BodyWorld` + `OwnedClient`/`SharedClient` +
/// `LogFile` byte replay, asserting `0` `Desync` errors and `CoarseGrid::build(&world) ==
/// *server.coarse()` after every tick.
pub fn run_shear_crush_cascade_seed(seed: u64) -> Result<ShearCrushCascadeRun, String> {
    use svet_world::{CoarseGrid, EditOp, Mode};

    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3_000,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let stone = table.push(Material {
        density: 2_600,
        friction: 170,
        restitution: 20,
        compressive_strength: 1_800,
        tensile_strength: 180,
        ..Material::named("tower stone")
    });
    let wood = table.push(Material {
        density: 650,
        friction: 150,
        restitution: 20,
        compressive_strength: 220,
        tensile_strength: 300,
        ..Material::named("roof wood")
    });

    let mut rng = SplitMix64(seed ^ 0x0197_0003_cafe_babe);
    let y_shift = (rng.range(0, 1) * 8) as i32; // 0 or 8 voxels along y
    let extra_h = (rng.range(0, 1) * 8) as i32; // 0 or 8 voxels extra drop height
    let extent = ChunkExtent::new([0, 0, 0], [3, 1, 3]);

    let box_op = |lo: [i32; 3], hi: [i32; 3], mode: Mode| {
        EditOp::box_(
            Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
            Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
            mode,
        )
    };
    let bz = 128 + extra_h;
    let make_world = || -> World {
        World::generate_with_threads(
            extent,
            &FnSource(|[x, y, z]: [i32; 3]| {
                let y_mid = (16 + y_shift..32 + y_shift).contains(&y);
                let y_span = (24 + y_shift..32 + y_shift).contains(&y);
                // Lower 2-voxel wooden deck across x = 64..128, 1 cell wide in y directly under
                // the upper bridge+tower (`128` voxels/cell >= solid_min=64).
                if (64..128).contains(&x) && y_span && (24..26).contains(&z) {
                    return wood;
                }
                // Central 1-cell wooden pillar x = 88..96, y = 24+y_shift..32+y_shift, z = 8..24
                // supporting the deck so when the falling stone tower smashes through the deck
                // near x = 80..104, the severed outer wing(s) detach in a secondary collapse.
                if (88..96).contains(&x) && y_span && (8..24).contains(&z) {
                    return wood;
                }
                // Heavy upper right stone tower block + removable pier resting on the wooden deck
                // (`x = 88..104, z = 26..bz+24`, anchored to bedrock through the wooden deck +
                // pillar at `z = 8..26` until `pier_cut` severs `z = 26..bz-8`).
                if (88..104).contains(&x) && y_mid && (26..bz + 24).contains(&z) {
                    return stone;
                }
                // Upper stone bridge x = 48..88 (5 cells), y = 24+y_shift..32+y_shift, z = bz..bz+8.
                if (48..88).contains(&x) && y_span && (bz..bz + 8).contains(&z) {
                    return stone;
                }
                // Left cliff wall x = 0..48, y = 16+y_shift..40+y_shift, z = 8..168.
                if (0..48).contains(&x)
                    && (16 + y_shift..40 + y_shift).contains(&y)
                    && (8..168).contains(&z)
                {
                    return stone;
                }
                // Bedrock floor z = 0..8.
                if (0..8).contains(&z) {
                    return bedrock;
                }
                AIR
            }),
            &table,
            1,
        )
    };

    let pier_cut = box_op(
        [88, 16 + y_shift, 26],
        [104, 32 + y_shift, bz - 8],
        Mode::Carve,
    );

    let bw_shared = Arc::new(Mutex::new(BodyWorld::new(SolverSettings::default())));
    let logic_stats = Arc::new(Mutex::new((0usize, 0usize, 0usize)));

    let (writer, _) = make_world().into_writer();
    let mut server = svet_net::Server::new(
        writer,
        Box::new(TrackedCascadeLogic {
            inner: CascadeDstLogic {
                pier_cut,
                bodies_live: 0,
                shears: 0,
                crushes: 0,
                detaches: 0,
            },
            out: Arc::clone(&logic_stats),
        }),
        seed,
    )
    .with_dynamics(Box::new(SharedBw(Arc::clone(&bw_shared))));
    server.set_support(svet_world::SupportSettings::DEFAULT, &[]);

    for t in 0..115 {
        let rep = server.tick();
        if rep.logic_error.is_some() {
            return Err(format!(
                "seed {seed} tick {t} logic error: {:?}",
                rep.logic_error
            ));
        }
        if *server.coarse() != CoarseGrid::build(server.world()) {
            return Err(format!(
                "seed {seed} tick {t}: Server::coarse drifted from CoarseGrid::build"
            ));
        }
    }

    let (shears, crushes, detaches) = *logic_stats.lock().unwrap();
    let voxel_hash = server.world().voxel_hash();
    let body_hash = bw_shared.lock().unwrap().state_hash();

    // Extract applied ops and verify LogFile byte replay + OwnedClient/SharedClient sync (0 Desync).
    let ops: Vec<Op> = server
        .ops()
        .entries()
        .iter()
        .filter_map(|e| e.op().cloned())
        .collect();
    let op_log = server.ops().clone();
    let prefabs = PrefabRegistry::new();
    let encoded = verify_physics_replay_and_net(
        seed,
        extent,
        &prefabs,
        &ops,
        op_log,
        (voxel_hash, body_hash),
        &make_world,
    )?;

    let mut h = Fnv1a::default();
    h.write(&voxel_hash.to_le_bytes());
    h.write(&body_hash.to_le_bytes());
    h.write(&encoded);
    Ok(ShearCrushCascadeRun {
        seed,
        shears,
        crushes,
        detaches,
        voxel_hash,
        body_hash,
        combined_hash: h.finish(),
    })
}
