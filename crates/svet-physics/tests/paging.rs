//! Integration tests for Plan 0195 Phase 3: `.vxp` sidecar prop paging on `Tier::Full`
//! leave/enter (both full eviction and `Full -> LodOnly` demotion on unedited chunks), RAM-drop
//! survival, bit-identical `Fixed3` + `Q30` pose and carved `Prefab` restore, pre-eviction
//! `Debris` settling, and `BodyWorld::raycast`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use svet_physics::{
    BodyKind, BodyWorld, PagedProps, Q30_ONE, QUAT_Q30_IDENTITY, quat_q30_from_axis_angle,
};
use svet_world::persist::{PersistConfig, SpillError, SpillIo};
use svet_world::stream::Tier;
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, ChunkExtent, FIXED_ONE, Fixed3, FnSource, Material, MaterialId,
    MaterialTable, Op, OpResult, Prefab, PrefabRegistry, Shape, StreamConfig, Streamer, VoxelCoord,
    World,
};

/// In-memory `SpillIo` double verifying exact `.vxp` file names and survival across RAM drops.
#[derive(Default)]
struct MemSpill {
    files: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
}

impl MemSpill {
    fn paths(&self) -> Vec<PathBuf> {
        self.files.lock().unwrap().keys().cloned().collect()
    }
}

impl SpillIo for MemSpill {
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), SpillError> {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>, SpillError> {
        self.files
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or(SpillError::Io)
    }

    fn remove(&self, path: &Path) {
        self.files.lock().unwrap().remove(path);
    }
}

fn flat_terrain_table() -> (MaterialTable, MaterialId, MaterialId, MaterialId) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material::named("stone"));
    let wood = table.push(Material::named("wood"));
    let brick = table.push(Material::named("brick"));
    (table, stone, wood, brick)
}

fn wait_for_focus(
    streamer: &mut Streamer,
    residency: &mut svet_world::Residency,
    focus: VoxelCoord,
) -> svet_world::StreamEvents {
    streamer.update(&[focus]);
    streamer.wait_idle(residency)
}

fn spawn_carved_prop_and_debris(
    bw: &mut BodyWorld,
    writer: &mut svet_world::WorldWriter,
    prefabs: &PrefabRegistry,
    table: &MaterialTable,
    wood: MaterialId,
    brick: MaterialId,
    rot: [i32; 4],
) -> (svet_physics::BodyId, svet_physics::BodyId) {
    let prop_prefab = Arc::new(Prefab::from_fn([10, 6, 6], |_| Some(wood)));
    let prop_id = bw
        .spawn(
            BodyKind::Prop,
            prop_prefab,
            table,
            Fixed3([24 * FIXED_ONE, 24 * FIXED_ONE, 20 * FIXED_ONE]),
            rot,
        )
        .unwrap();
    let carve_op = Op::CarveBody {
        body_id: prop_id.0,
        shape: Shape::Sphere {
            c: Fixed3([28 * FIXED_ONE, 24 * FIXED_ONE, 21 * FIXED_ONE]),
            r: 2 * FIXED_ONE,
        },
        ragged_seed: 0,
    };
    let OpResult::CarveBody(carve_res) = carve_op
        .apply_with_dynamics(writer, prefabs, Some(bw))
        .unwrap()
    else {
        panic!("expected CarveBody");
    };
    assert!(!carve_res.removed.is_empty());

    let debris_prefab = Arc::new(Prefab::from_fn([4, 4, 4], |_| Some(brick)));
    let debris_id = bw
        .spawn(
            BodyKind::Debris,
            debris_prefab,
            table,
            Fixed3([40 * FIXED_ONE, 24 * FIXED_ONE, 20 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    for _ in 0..240 {
        bw.step(writer.world());
        if bw.awake_count() == 0 {
            break;
        }
    }
    assert!(bw.get(prop_id).unwrap().sleeping);
    assert!(bw.get(debris_id).unwrap().sleeping);
    assert!(!bw.prop_proxy().is_empty());
    (prop_id, debris_id)
}

#[test]
fn unedited_chunk_pages_sleeping_prop_to_vxp_across_eviction_and_demotion_and_settles_debris() {
    let (table, stone, wood, brick) = flat_terrain_table();
    let spill_io = Arc::new(MemSpill::default());
    let spill_dir = PathBuf::from("mem-spill");
    let world_key = 0x0195_0003u64;

    let persist_cfg = PersistConfig {
        ram_cap_bytes: 0, // force immediate .vxp sidecar write through SpillIo
        spill_dir: Some(spill_dir.clone()),
        world_key,
    };

    let src = Arc::new(FnSource(
        move |[_, _, z]: [i32; 3]| {
            if z < 16 { stone } else { AIR }
        },
    ));
    let world = World::new(&table);
    let (mut writer, mut residency) = world.into_writer();
    let stream_cfg = StreamConfig {
        residency: svet_world::stream::Residency {
            r_full: 1,
            r_lod: 3,
            hysteresis: 0,
            clip: None,
        },
        workers: 1,
        persist: PersistConfig {
            ram_cap_bytes: 0,
            spill_dir: Some(spill_dir.clone()),
            world_key,
        },
    };
    let mut streamer = Streamer::new(src, stream_cfg);
    streamer.set_spill_io(spill_io.clone());

    // Load origin chunk [0, 0, 0] into Tier::Full.
    let _ = wait_for_focus(&mut streamer, &mut residency, VoxelCoord([16, 16, 0]));
    let host_cc = ChunkCoord([0, 0, 0]);
    assert!(writer.world().store().contains(host_cc));
    assert!(
        !writer
            .world()
            .store()
            .get(host_cc)
            .unwrap()
            .read()
            .unwrap()
            .is_edited(),
        "host chunk must start unedited"
    );

    let mut bw = BodyWorld::default();
    let rot = quat_q30_from_axis_angle([0, 0, 1], 28_000);
    let prefabs = PrefabRegistry::new();
    let (prop_id, debris_id) =
        spawn_carved_prop_and_debris(&mut bw, &mut writer, &prefabs, &table, wood, brick, rot);

    // Record exact pre-paging pose & carved prefab of the Prop.
    let saved_pos = bw.get(prop_id).unwrap().pos;
    let saved_rot = bw.get(prop_id).unwrap().rot_q30;
    let saved_prefab = Arc::clone(bw.prefab_of(prop_id).unwrap());

    // 1. Demote [0, 0, 0] from Tier::Full -> Tier::LodOnly (move focus 2 chunks away: within r_lod=3, past r_full=1).
    let mut paged = PagedProps::with_io(persist_cfg.clone(), spill_io.clone());
    // Page out host chunk before brick removal: sleeping Debris queues for Settle and settles cleanly.
    let (n_paged, settle_ids) = bw.page_out_chunk(host_cc, &mut paged).unwrap();
    assert_eq!(n_paged, 1, "sleeping Prop must page out");
    assert_eq!(
        settle_ids,
        vec![debris_id],
        "sleeping Debris must queue for Settle"
    );
    for bid in settle_ids {
        let OpResult::Settle(sr) = Op::Settle { body_id: bid.0 }
            .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
            .unwrap()
        else {
            panic!("expected Settle");
        };
        assert!(
            !sr.placed.is_empty(),
            "settled Debris must stamp bricks into world"
        );
    }
    assert_eq!(
        bw.bodies().len(),
        0,
        "0 live bodies after page-out + settle"
    );
    assert!(bw.prop_proxy().is_empty(), "PropProxy must be cleared");

    // Verify props_0_0_0.vxp exists on SpillIo even though we now test demotion on an unedited chunk too.
    let expected_vxp = spill_dir.join("props_0_0_0.vxp");
    assert!(
        spill_io.paths().contains(&expected_vxp),
        "expected {expected_vxp:?} in {:?}",
        spill_io.paths()
    );

    // Demote host_cc via Streamer (Full -> LodOnly).
    let ev_demote = wait_for_focus(
        &mut streamer,
        &mut residency,
        VoxelCoord([2 * CHUNK_EDGE + 16, 16, 0]),
    );
    assert!(
        ev_demote.demoted.contains(&host_cc),
        "expected host_cc demoted to LodOnly, got {:?}",
        ev_demote.demoted
    );

    // Simulate RAM drop: clear RAM cache and construct a fresh PagedProps over the same SpillIo.
    paged.clear_ram_cache();
    let mut fresh_paged = PagedProps::with_io(persist_cfg.clone(), spill_io.clone());

    // Return focus to [0, 0, 0] (LodOnly -> Full promotion) and page Prop back in.
    let ev_reload = wait_for_focus(&mut streamer, &mut residency, VoxelCoord([16, 16, 0]));
    assert!(
        ev_reload
            .loaded
            .iter()
            .any(|&(c, t)| c == host_cc && t == Tier::Full),
        "expected host_cc promoted back to Full"
    );
    let restored = bw
        .page_in_chunk(host_cc, &writer.world().materials(), &mut fresh_paged)
        .unwrap();
    assert_eq!(restored, 1);
    let b = bw.get(prop_id).unwrap();
    assert_eq!(
        b.pos, saved_pos,
        "restored Fixed3 pose must be bit-identical"
    );
    assert_eq!(
        b.rot_q30, saved_rot,
        "restored Q30 rotation must be bit-identical"
    );
    assert!(b.sleeping, "restored Prop stays asleep at zero solver cost");
    assert_eq!(
        bw.prefab_of(prop_id).unwrap().as_ref(),
        saved_prefab.as_ref(),
        "restored carved Prefab must be bit-identical"
    );
    assert!(!bw.prop_proxy().is_empty(), "PropProxy must restore");

    verify_full_eviction_on_unedited_chunk(
        &mut bw,
        &mut streamer,
        &mut residency,
        writer.world(),
        &table,
        &saved_prefab,
        rot,
        &persist_cfg,
        &spill_dir,
        spill_io,
        &mut fresh_paged,
    );
}

#[allow(
    clippy::too_many_arguments,
    reason = "test helper threads streamer, world and spill fixture"
)]
fn verify_full_eviction_on_unedited_chunk(
    bw: &mut BodyWorld,
    streamer: &mut Streamer,
    residency: &mut svet_world::Residency,
    world: &World,
    table: &MaterialTable,
    saved_prefab: &Arc<Prefab>,
    rot: [i32; 4],
    persist_cfg: &PersistConfig,
    spill_dir: &Path,
    spill_io: Arc<MemSpill>,
    fresh_paged: &mut PagedProps,
) {
    let unedited_cc = ChunkCoord([1, 0, 0]);
    assert!(
        !world
            .store()
            .get(unedited_cc)
            .unwrap()
            .read()
            .unwrap()
            .is_edited(),
        "chunk [1, 0, 0] must be completely unedited"
    );
    let p2_id = bw
        .spawn(
            BodyKind::Prop,
            Arc::clone(saved_prefab),
            table,
            Fixed3([
                i64::from(CHUNK_EDGE + 24) * FIXED_ONE,
                24 * FIXED_ONE,
                20 * FIXED_ONE,
            ]),
            rot,
        )
        .unwrap();
    for _ in 0..240 {
        bw.step(world);
        if bw.awake_count() == 0 {
            break;
        }
    }
    let p2_pos = bw.get(p2_id).unwrap().pos;
    let p2_rot = bw.get(p2_id).unwrap().rot_q30;

    let ev_evict = wait_for_focus(
        streamer,
        residency,
        VoxelCoord([7 * CHUNK_EDGE + 16, 16, 0]),
    );
    assert!(
        ev_evict.evicted.contains(&unedited_cc),
        "expected unedited chunk [1, 0, 0] fully evicted"
    );
    let (n2, _) = bw.page_out_chunk(unedited_cc, fresh_paged).unwrap();
    assert_eq!(n2, 1);
    assert!(bw.get(p2_id).is_none());
    let paths = spill_io.paths();
    let expected_unedited_vxp = spill_dir.join("props_1_0_0.vxp");
    assert!(
        paths.contains(&expected_unedited_vxp),
        "unedited chunk must still write props_1_0_0.vxp: {paths:?}"
    );
    assert!(
        !paths
            .iter()
            .any(|p| p.to_string_lossy().contains("chunk_1_0_0_")),
        "unedited chunk must NOT write a .vxs terrain spill file: {paths:?}"
    );

    let mut fresh_paged_2 = PagedProps::with_io(persist_cfg.clone(), spill_io);
    let _ = wait_for_focus(streamer, residency, VoxelCoord([CHUNK_EDGE + 16, 16, 0]));
    let restored2 = bw
        .page_in_chunk(unedited_cc, &world.materials(), &mut fresh_paged_2)
        .unwrap();
    assert_eq!(restored2, 1);
    let b2 = bw.get(p2_id).unwrap();
    assert_eq!(b2.pos, p2_pos);
    assert_eq!(b2.rot_q30, p2_rot);
    assert_eq!(bw.prefab_of(p2_id).unwrap().as_ref(), saved_prefab.as_ref());
}

#[test]
fn body_raycast_hits_rotated_prop_and_passes_through_carved_hole() {
    let (table, stone, wood, _) = flat_terrain_table();
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &svet_world::UniformSource(AIR),
        &table,
    );
    let (mut writer, _res) = world.into_writer();
    let prefabs = PrefabRegistry::new();
    let mut bw = BodyWorld::default();

    // Front wooden wall at x = 20, back stone block at x = 40.
    let front_prefab = Arc::new(Prefab::from_fn([4, 10, 10], |_| Some(wood)));
    let back_prefab = Arc::new(Prefab::from_fn([6, 10, 10], |_| Some(stone)));
    let front_id = bw
        .spawn(
            BodyKind::Prop,
            front_prefab,
            &table,
            Fixed3([20 * FIXED_ONE, 20 * FIXED_ONE, 20 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    let back_id = bw
        .spawn(
            BodyKind::Prop,
            back_prefab,
            &table,
            Fixed3([40 * FIXED_ONE, 20 * FIXED_ONE, 20 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();

    let origin = Fixed3([4 * FIXED_ONE, 20 * FIXED_ONE, 20 * FIXED_ONE]);
    let dir = [FIXED_ONE, 0, 0];
    let hit1 = bw.raycast(origin, dir, 100 * FIXED_ONE).unwrap();
    assert_eq!(hit1.body_id, front_id.0);
    assert_eq!(hit1.material, wood);
    assert_eq!(hit1.t_fixed, 14 * FIXED_ONE); // front wall spans x in [18..22], so entry at 18 - 4 = 14
    assert_eq!(hit1.normal, [-Q30_ONE, 0, 0]);

    // Carve a hole right through the center of the front wall.
    Op::CarveBody {
        body_id: front_id.0,
        shape: Shape::Sphere {
            c: Fixed3([20 * FIXED_ONE, 20 * FIXED_ONE, 20 * FIXED_ONE]),
            r: 3 * FIXED_ONE,
        },
        ragged_seed: 0,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .unwrap();

    // Now the exact same ray passes through the hole and hits the back stone block!
    let hit2 = bw.raycast(origin, dir, 100 * FIXED_ONE).unwrap();
    assert_eq!(hit2.body_id, back_id.0);
    assert_eq!(hit2.material, stone);
    assert_eq!(hit2.t_fixed, 33 * FIXED_ONE); // back block spans x in [37..43], entry at 37 - 4 = 33
}
