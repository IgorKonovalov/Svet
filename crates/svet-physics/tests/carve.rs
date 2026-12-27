//! Integration tests for Plan 0195 Phase 1: `Op::CarveBody` (wire kind 13), inverse-pose
//! local carving, `INDESTRUCTIBLE` preservation, 6-connected splitting into waking bodies,
//! `<= 4`-voxel crumb routing into `RubbleBurst`, and resting-rider wake-up.

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_physics::{
    BodyId, BodyKind, BodyWorld, QUAT_Q30_IDENTITY, quat_q30_from_axis_angle, rotate_q30,
};
use svet_world::fixed::FIXED_HALF;
use svet_world::{
    AIR, ChunkExtent, EditError, FIXED_ONE, Fixed3, Material, MaterialFlags, MaterialId,
    MaterialTable, Op, OpResult, Prefab, PrefabRegistry, Shape, UniformSource, World,
};

fn count_prefab(p: &Prefab) -> BTreeMap<MaterialId, u32> {
    let mut out = BTreeMap::new();
    p.for_each_written(|_, m| {
        if m != AIR {
            *out.entry(m).or_insert(0) += 1;
        }
    });
    out
}

fn add_counts(dst: &mut BTreeMap<MaterialId, u32>, src: &[(MaterialId, u32)]) {
    for &(m, n) in src {
        *dst.entry(m).or_insert(0) += n;
    }
}

fn flat_floor_world(table: &MaterialTable, floor_mat: MaterialId) -> World {
    World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 2, 2]),
        &svet_world::FnSource(move |[_, _, z]: [i32; 3]| if z < 0 { floor_mat } else { AIR }),
        table,
    )
}

#[test]
fn carving_rotated_beam_splits_two_waking_props_conserving_voxels() {
    let mut table = MaterialTable::new();
    let stone = table.push(Material::named("stone"));
    let mut bark_mat = Material::named("bark");
    bark_mat.density = 700;
    let bark = table.push(bark_mat);
    let mut heart_mat = Material::named("heartwood");
    heart_mat.density = 850;
    let heart = table.push(heart_mat);

    let world = flat_floor_world(&table, stone);
    let (mut writer, _res) = world.into_writer();
    let prefabs = PrefabRegistry::new();
    let mut bw = BodyWorld::default();

    // 30 x 6 x 6 wooden beam: bark shell around a heartwood core.
    let beam_prefab = Arc::new(Prefab::from_fn([30, 6, 6], |[x, y, z]| {
        let shell = x == 0 || x == 29 || y == 0 || y == 5 || z == 0 || z == 5;
        Some(if shell { bark } else { heart })
    }));
    let orig_counts = count_prefab(&beam_prefab);
    assert_eq!(orig_counts.values().sum::<u32>(), 30 * 6 * 6);

    // 35 deg around Z in Q16 radians: 35 * pi / 180 * 65536 = 40_035.
    let rot_35 = quat_q30_from_axis_angle([0, 0, 1], 40_035);
    let beam_pos = Fixed3([20 * FIXED_ONE, 20 * FIXED_ONE, 3 * FIXED_ONE]);
    let beam_id = bw
        .spawn(
            BodyKind::Prop,
            Arc::clone(&beam_prefab),
            &table,
            beam_pos,
            rot_35,
        )
        .unwrap();

    // Place a smaller Prop rider directly on top of one end of the beam so it rests on it.
    let rider_prefab = Arc::new(Prefab::from_fn([4, 4, 4], |_| Some(stone)));
    let rider_local = [8 * FIXED_ONE, 0, 5 * FIXED_ONE];
    let beam_rot_mat = bw.get(beam_id).unwrap().rotation_matrix();
    let rider_off = rotate_q30(&beam_rot_mat, rider_local);
    let rider_pos = Fixed3([
        beam_pos.0[0] + rider_off[0],
        beam_pos.0[1] + rider_off[1],
        beam_pos.0[2] + rider_off[2],
    ]);
    let rider_id = bw
        .spawn(
            BodyKind::Prop,
            rider_prefab,
            &table,
            rider_pos,
            QUAT_Q30_IDENTITY,
        )
        .unwrap();

    // Step until both beam and rider settle to sleep.
    for _ in 0..240 {
        bw.step(writer.world());
        if bw.awake_count() == 0 {
            break;
        }
    }
    assert!(bw.get(beam_id).unwrap().sleeping, "beam should be asleep");
    assert!(bw.get(rider_id).unwrap().sleeping, "rider should be asleep");

    // Snapshot pre-carve beam pose to independently compute exact world-space capsule removals.
    let pre = bw.get(beam_id).unwrap().clone();
    let pre_rot = pre.rotation_matrix();
    let cut_a = Fixed3([pre.pos.0[0], pre.pos.0[1] - 6 * FIXED_ONE, pre.pos.0[2]]);
    let cut_b = Fixed3([pre.pos.0[0], pre.pos.0[1] + 6 * FIXED_ONE, pre.pos.0[2]]);
    let shape = Shape::Capsule {
        a: cut_a,
        b: cut_b,
        r: 4 * FIXED_ONE,
    };

    let mut expected_removed: BTreeMap<MaterialId, u32> = BTreeMap::new();
    beam_prefab.for_each_written(|l, m| {
        if m == AIR {
            return;
        }
        let local_rel = [
            i64::from(l[0]) * FIXED_ONE + FIXED_HALF - pre.com_local[0],
            i64::from(l[1]) * FIXED_ONE + FIXED_HALF - pre.com_local[1],
            i64::from(l[2]) * FIXED_ONE + FIXED_HALF - pre.com_local[2],
        ];
        let wp = rotate_q30(&pre_rot, local_rel);
        let world_p = [
            pre.pos.0[0] + wp[0],
            pre.pos.0[1] + wp[1],
            pre.pos.0[2] + wp[2],
        ];
        if shape.contains(world_p) {
            *expected_removed.entry(m).or_insert(0) += 1;
        }
    });
    assert!(
        !expected_removed.is_empty(),
        "capsule must intersect the middle of the rotated beam"
    );

    let op = Op::CarveBody {
        body_id: beam_id.0,
        shape,
        ragged_seed: 0,
    };
    let OpResult::CarveBody(res) = op
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
        .unwrap()
    else {
        panic!("expected CarveBody result");
    };

    assert_eq!(res.body_id, beam_id.0);
    assert!(res.survived, "primary end must survive");
    assert_eq!(
        res.spawned.len(),
        1,
        "rotated beam cut in half must spawn 1 sibling Prop, got {:?}",
        res.spawned
    );
    let expected_vec: Vec<(MaterialId, u32)> = expected_removed.into_iter().collect();
    assert_eq!(
        res.removed, expected_vec,
        "carve must remove exact world-space capsule voxels"
    );

    let child_id = BodyId(res.spawned[0]);
    let end_a = bw.get(beam_id).unwrap();
    let end_b = bw.get(child_id).unwrap();
    let rider = bw.get(rider_id).unwrap();
    assert_eq!(end_a.kind, BodyKind::Prop);
    assert_eq!(end_b.kind, BodyKind::Prop);
    assert!(!end_a.sleeping, "primary end must wake");
    assert!(!end_b.sleeping, "spawned end must wake");
    assert!(!rider.sleeping, "resting rider on beam must wake");

    // 100% per-material voxel conservation: removed + child_a + child_b + burst_crumbs == original.
    let bursts = bw.drain_rubble_bursts();
    let mut total: BTreeMap<MaterialId, u32> = BTreeMap::new();
    add_counts(&mut total, &res.removed);
    for (m, n) in count_prefab(bw.prefab_of(beam_id).unwrap()) {
        *total.entry(m).or_insert(0) += n;
    }
    for (m, n) in count_prefab(bw.prefab_of(child_id).unwrap()) {
        *total.entry(m).or_insert(0) += n;
    }
    for b in &bursts {
        add_counts(&mut total, &b.counts);
    }
    assert_eq!(total, orig_counts, "100% per-material voxel conservation");

    // Stepping after carve actively simulates the woken bodies (sleep_dirty rebuilt active cache).
    let stats = bw.step(writer.world());
    assert!(
        stats.active_bodies >= 3,
        "expected >= 3 active bodies (2 beam ends + rider), got {}",
        stats.active_bodies
    );
}

#[test]
fn indestructible_voxels_are_preserved_when_carving_body() {
    let mut table = MaterialTable::new();
    let wood = table.push(Material::named("wood"));
    let mut bedrock_mat = Material::named("iron_core");
    bedrock_mat.flags = MaterialFlags::INDESTRUCTIBLE;
    let iron = table.push(bedrock_mat);

    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(AIR),
        &table,
    );
    let (mut writer, _res) = world.into_writer();
    let prefabs = PrefabRegistry::new();
    let mut bw = BodyWorld::default();

    // 12 x 6 x 6 beam with an indestructible 2 x 6 x 6 collar in the center.
    let prefab = Arc::new(Prefab::from_fn([12, 6, 6], |[x, _, _]| {
        Some(if x == 5 || x == 6 { iron } else { wood })
    }));
    let orig = count_prefab(&prefab);
    let pos = Fixed3([20 * FIXED_ONE, 20 * FIXED_ONE, 20 * FIXED_ONE]);
    let id = bw
        .spawn(BodyKind::Prop, prefab, &table, pos, QUAT_Q30_IDENTITY)
        .unwrap();

    // Carve a sphere covering the center collar and adjacent wood.
    let op = Op::CarveBody {
        body_id: id.0,
        shape: Shape::Sphere {
            c: pos,
            r: 4 * FIXED_ONE,
        },
        ragged_seed: 0,
    };
    let OpResult::CarveBody(res) = op
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
        .unwrap()
    else {
        panic!("expected CarveBody result");
    };

    assert!(res.survived);
    assert!(
        res.removed.iter().all(|&(m, _)| m != iron),
        "INDESTRUCTIBLE voxels must never be removed: {:?}",
        res.removed
    );
    assert!(
        res.removed.iter().any(|&(m, n)| m == wood && n > 0),
        "surrounding wood must still be carved"
    );

    // Every iron voxel must still exist across surviving bodies.
    let mut surviving_iron = 0u32;
    for b in bw.bodies() {
        surviving_iron += count_prefab(bw.prefab_of(b.id).unwrap())
            .get(&iron)
            .copied()
            .unwrap_or(0);
    }
    assert_eq!(surviving_iron, orig[&iron]);
}

#[test]
fn three_voxel_corner_chip_routes_strictly_to_rubble_bursts() {
    let mut table = MaterialTable::new();
    let wood = table.push(Material::named("wood"));
    let trim = table.push(Material::named("trim"));

    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(AIR),
        &table,
    );
    let (mut writer, _res) = world.into_writer();
    let prefabs = PrefabRegistry::new();
    let mut bw = BodyWorld::default();

    // 10 x 6 x 6 block where the 3 corner voxels ([0,0,0], [1,0,0], [0,1,0]) are `trim`
    // and connected to the main block only at x == 2 or y == 2 or z == 1.
    let prefab = Arc::new(Prefab::from_fn([10, 6, 6], |[x, y, z]| {
        if z == 0 && ((x <= 1 && y == 0) || (x == 0 && y == 1)) {
            Some(trim)
        } else if x <= 2 && y <= 2 && z <= 1 {
            // Thin bridge voxels separating the 3-voxel corner from the main body.
            let is_bridge = (x == 2 && y == 0 && z == 0)
                || (x == 1 && y == 1 && z == 0)
                || (x == 0 && y == 2 && z == 0)
                || (z == 1 && ((x <= 1 && y == 0) || (x == 0 && y == 1)));
            if is_bridge { Some(wood) } else { None }
        } else {
            Some(wood)
        }
    }));
    let orig = count_prefab(&prefab);
    assert_eq!(orig[&trim], 3);

    let pos = Fixed3([20 * FIXED_ONE, 20 * FIXED_ONE, 20 * FIXED_ONE]);
    let id = bw
        .spawn(BodyKind::Prop, prefab, &table, pos, QUAT_Q30_IDENTITY)
        .unwrap();
    let pre_com = bw.get(id).unwrap().com_local;

    // Carve an exact box removing only the bridge voxels, leaving the 3-voxel trim corner isolated.
    let min_world = |lx: i64, ly: i64, lz: i64| {
        Fixed3([
            pos.0[0] + lx * FIXED_ONE - pre_com[0],
            pos.0[1] + ly * FIXED_ONE - pre_com[1],
            pos.0[2] + lz * FIXED_ONE - pre_com[2],
        ])
    };
    // Carve bridge slice z = 1 over [0..=2, 0..=2] and z = 0 over x+y >= 2 inside [0..=2, 0..=2].
    let op1 = Op::CarveBody {
        body_id: id.0,
        shape: Shape::Box_ {
            min: min_world(0, 0, 1),
            max: min_world(3, 3, 2),
        },
        ragged_seed: 0,
    };
    let OpResult::CarveBody(r1) = op1
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
        .unwrap()
    else {
        panic!("expected CarveBody");
    };
    assert!(bw.drain_rubble_bursts().is_empty());

    // Now sever the remaining z=0 bridge voxels at (2,0,0), (1,1,0), (0,2,0) with a sphere
    // centered at local (2, 2, 0) of radius 2.2 voxels (reaches (2,0,0), (1,1,0), (0,2,0)
    // but misses (0,0,0), (1,0,0), (0,1,0)).
    let cur = bw.get(id).unwrap();
    let cur_pos = cur.pos;
    let cur_com = cur.com_local;
    // Note: since the main body still owns local (0,0,0), min_local stayed (0,0,0).
    let sphere_c = Fixed3([
        cur_pos.0[0] + 2 * FIXED_ONE + FIXED_HALF - cur_com[0],
        cur_pos.0[1] + 2 * FIXED_ONE + FIXED_HALF - cur_com[1],
        cur_pos.0[2] + FIXED_HALF - cur_com[2],
    ]);
    let op2 = Op::CarveBody {
        body_id: id.0,
        shape: Shape::Sphere {
            c: sphere_c,
            r: 2 * FIXED_ONE + 26,
        },
        ragged_seed: 0,
    };
    let OpResult::CarveBody(r2) = op2
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
        .unwrap()
    else {
        panic!("expected CarveBody");
    };

    assert!(r2.survived);
    assert!(
        r2.spawned.is_empty(),
        "3-voxel corner chip must spawn 0 bodies, got {:?}",
        r2.spawned
    );
    assert_eq!(bw.bodies().len(), 1);
    let bursts = bw.drain_rubble_bursts();
    assert_eq!(bursts.len(), 1, "expected 1 crumb RubbleBurst");
    assert_eq!(
        bursts[0].counts,
        vec![(trim, 3)],
        "3-voxel trim chip must route strictly to drain_rubble_bursts"
    );

    let mut total = BTreeMap::new();
    add_counts(&mut total, &r1.removed);
    add_counts(&mut total, &r2.removed);
    for (m, n) in count_prefab(bw.prefab_of(id).unwrap()) {
        *total.entry(m).or_insert(0) += n;
    }
    for b in &bursts {
        add_counts(&mut total, &b.counts);
    }
    assert_eq!(total, orig);
}

#[test]
fn unknown_body_rejected_and_spinning_split_inherits_velocity_and_ragged_subset() {
    let mut table = MaterialTable::new();
    let wood = table.push(Material::named("wood"));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(AIR),
        &table,
    );
    let (mut writer, _res) = world.into_writer();
    let prefabs = PrefabRegistry::new();
    let mut bw = BodyWorld::default();

    // Unknown body id returns EditError::UnknownBody.
    let err = Op::CarveBody {
        body_id: 999,
        shape: Shape::Sphere {
            c: Fixed3([0, 0, 0]),
            r: 2 * FIXED_ONE,
        },
        ragged_seed: 0,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .unwrap_err();
    assert_eq!(err, EditError::UnknownBody(999));

    // Spinning 20 x 4 x 4 bar split in half: child ends inherit v + w x r.
    let bar = Arc::new(Prefab::from_fn([20, 4, 4], |_| Some(wood)));
    let pos = Fixed3([20 * FIXED_ONE, 20 * FIXED_ONE, 20 * FIXED_ONE]);
    assert!(bw.spawn_with_id(
        BodyId(1),
        BodyKind::Prop,
        Arc::clone(&bar),
        &table,
        (pos, QUAT_Q30_IDENTITY),
        (Fixed3([10, 0, 0]), [0, 0, 4096]),
    ));
    let OpResult::CarveBody(res) = Op::CarveBody {
        body_id: 1,
        shape: Shape::Sphere {
            c: pos,
            r: 3 * FIXED_ONE,
        },
        ragged_seed: 0,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
    .unwrap() else {
        panic!("expected CarveBody");
    };
    assert_eq!(res.spawned.len(), 1);
    let a = bw.get(BodyId(1)).unwrap();
    let b = bw.get(BodyId(res.spawned[0])).unwrap();
    // Ends sit on opposite sides of X around COM, so w_z x r_x gives opposite Y velocities.
    assert!(
        (a.lin_vel.0[1] > 0 && b.lin_vel.0[1] < 0) || (a.lin_vel.0[1] < 0 && b.lin_vel.0[1] > 0),
        "expected opposite w x r tangential velocities: a={:?} b={:?}",
        a.lin_vel,
        b.lin_vel
    );
    assert_eq!(a.lin_vel.0[0], 10);
    assert_eq!(b.lin_vel.0[0], 10);

    // Ragged carve (ragged_seed != 0) removes a strict deterministic subset of smooth carve.
    let block = Arc::new(Prefab::from_fn([12, 12, 12], |_| Some(wood)));
    let mut bw_smooth = BodyWorld::default();
    let mut bw_ragged_a = BodyWorld::default();
    let mut bw_ragged_b = BodyWorld::default();
    let id_s = bw_smooth
        .spawn(
            BodyKind::Prop,
            Arc::clone(&block),
            &table,
            pos,
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    let id_ra = bw_ragged_a
        .spawn(
            BodyKind::Prop,
            Arc::clone(&block),
            &table,
            pos,
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    let id_rb = bw_ragged_b
        .spawn(BodyKind::Prop, block, &table, pos, QUAT_Q30_IDENTITY)
        .unwrap();
    let carve_shape = Shape::Sphere {
        c: pos,
        r: 4 * FIXED_ONE,
    };
    let OpResult::CarveBody(rs) = Op::CarveBody {
        body_id: id_s.0,
        shape: carve_shape,
        ragged_seed: 0,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw_smooth))
    .unwrap() else {
        panic!("expected CarveBody");
    };
    let OpResult::CarveBody(rra) = Op::CarveBody {
        body_id: id_ra.0,
        shape: carve_shape,
        ragged_seed: 42,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw_ragged_a))
    .unwrap() else {
        panic!("expected CarveBody");
    };
    let OpResult::CarveBody(rrb) = Op::CarveBody {
        body_id: id_rb.0,
        shape: carve_shape,
        ragged_seed: 42,
    }
    .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw_ragged_b))
    .unwrap() else {
        panic!("expected CarveBody");
    };
    assert_eq!(rra, rrb, "ragged body carve must be deterministic");
    assert_eq!(bw_ragged_a.state_hash(), bw_ragged_b.state_hash());
    assert!(
        rra.removed[0].1 < rs.removed[0].1 && rra.removed[0].1 > 0,
        "ragged carve should remove strict subset of smooth carve: ragged={} smooth={}",
        rra.removed[0].1,
        rs.removed[0].1
    );
}
