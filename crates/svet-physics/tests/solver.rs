//! Phase 1 done-when tests for `svet-physics`: greedy brick-boxes, world SAT 4-point
//! manifolds, ramp tumbling/sliding/settling, and center-of-mass ledge tipping (Plan 0172).

use svet_physics::{
    BodyId, BodyKind, BodyShape, Manifold, Q30_ONE, QUAT_Q30_IDENTITY, RigidBody, SolverSettings,
    quat_q30_from_axis_angle, quat_q30_matrix, rotate_q30, step_world_bodies,
};
use svet_world::{
    AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, Material, MaterialTable, Prefab, World,
};

fn ramp_table() -> (MaterialTable, u16, u16) {
    let mut table = MaterialTable::new();
    let ramp = table.push(Material {
        density: 2000,
        friction: 40, // ~0.16 (< tan 30 deg ≈ 0.577) for smooth sliding down the 30-deg ramp
        restitution: 20,
        ..Material::named("ramp")
    });
    let floor = table.push(Material {
        density: 2000,
        friction: 160, // ~0.625 on flat landing floor so the cuboid brakes and sleeps quickly
        restitution: 15,
        ..Material::named("floor")
    });
    (table, ramp, floor)
}

#[test]
fn greedy_brick_boxes_and_heterogeneous_com() {
    let mut table = MaterialTable::new();
    let light = table.push(Material {
        density: 1000,
        ..Material::named("light")
    });
    let heavy = table.push(Material {
        density: 3000,
        ..Material::named("heavy")
    });

    // Solid 16x8x4 cuboid spans two 8^3 bricks along X, merges into 1 exact LocalBox.
    let cuboid = Prefab::new([16, 8, 4], vec![light; 16 * 8 * 4], None);
    let shape = BodyShape::from_prefab(&cuboid, &table).expect("non-empty");
    assert_eq!(shape.boxes.len(), 1);
    assert_eq!(
        shape.com_local,
        [8 * FIXED_ONE, 4 * FIXED_ONE, 2 * FIXED_ONE]
    );
    assert_eq!(shape.boxes[0].center, [0, 0, 0]);
    assert_eq!(shape.boxes[0].half, [8 * 256, 4 * 256, 2 * 256]);
    assert_eq!(shape.mass, 512 * 1000);

    // L-shape (two joined bars) decomposes into 2 boxes.
    let l_shape = Prefab::from_fn([8, 8, 4], |[x, y, _z]| {
        if x < 4 || y < 4 {
            Some(light)
        } else {
            Some(AIR)
        }
    });
    let l_body = BodyShape::from_prefab(&l_shape, &table).expect("non-empty");
    assert_eq!(l_body.boxes.len(), 2);

    // Heavy left half (density 3000) vs light right half (density 1000): COM shifts to x = 2.5?
    // Left half [0..4] center = 2, mass 3; right half [4..8] center = 6, mass 1 -> (6+6)/4 = 3.0.
    let weighted = Prefab::from_fn([8, 4, 4], |[x, _y, _z]| {
        Some(if x < 4 { heavy } else { light })
    });
    let w_shape = BodyShape::from_prefab(&weighted, &table).expect("non-empty");
    assert_eq!(w_shape.com_local[0], 3 * FIXED_ONE);
    assert_eq!(w_shape.com_local[1], 2 * FIXED_ONE);
    assert_eq!(w_shape.com_local[2], 2 * FIXED_ONE);
}

/// Plan 0172 Phase 1 done-when 1: a tilted `16x8x4` cuboid dropped onto a 30-degree voxel ramp
/// tumbles, slides, settles flat on a 4-point face manifold with penetration `<= 4` (`1/64`
/// voxel) and sleeps within `180` ticks.
#[test]
fn tilted_cuboid_on_30_degree_ramp_tumbles_slides_and_sleeps_flat() {
    let (table, ramp, floor) = ramp_table();
    // 30-degree ramp for x >= 12 rising at slope 4/7 (atan(4/7) = 29.74 deg),
    // feeding onto a flat landing floor z < 2 for x < 12.
    let world = World::generate(
        ChunkExtent::new([-1, -1, 0], [1, 1, 1]),
        &FnSource(|[x, _y, z]: [i32; 3]| {
            if x >= 12 {
                let floor_z = 2 + (x - 12) * 4 / 7;
                if z < floor_z { ramp } else { AIR }
            } else if z < 2 {
                floor
            } else {
                AIR
            }
        }),
        &table,
    );

    let prefab = Prefab::new([16, 8, 4], vec![ramp; 16 * 8 * 4], None);
    let shape = BodyShape::from_prefab(&prefab, &table).expect("non-empty");
    // Drop tilted ~12 degrees around Y (mismatched against the 30-degree ramp) onto the ramp.
    let init_rot = quat_q30_from_axis_angle([0, 1, 0], -13_500);
    let init_pos = Fixed3([32 * FIXED_ONE, 16 * FIXED_ONE, 18 * FIXED_ONE]);
    let mut bodies = vec![RigidBody::from_shape(
        BodyId(1),
        BodyKind::Prop,
        prefab.id(),
        &shape,
        init_pos,
        init_rot,
    )];
    let mut manifolds: Vec<Manifold> = Vec::new();
    let settings = SolverSettings::default();

    let mut max_ang_speed = 0i32;
    let mut sleep_tick = None;
    let mut settled_manifolds: Vec<Manifold> = Vec::new();

    for tick in 1..=180u32 {
        let _stats = step_world_bodies(&world, &mut bodies, &mut manifolds, &settings);
        let b = &bodies[0];
        let wmax = b.ang_vel.iter().map(|w| w.abs()).max().unwrap_or(0);
        max_ang_speed = max_ang_speed.max(wmax);
        if b.sleeping && sleep_tick.is_none() {
            sleep_tick = Some(tick);
            settled_manifolds = manifolds.clone();
            break;
        }
    }

    let b = &bodies[0];
    assert!(
        sleep_tick.is_some(),
        "cuboid did not sleep within 180 ticks: pos={:?} vel={:?} ang={:?} sleep_ticks={}",
        b.pos,
        b.lin_vel,
        b.ang_vel,
        b.sleep_ticks
    );
    // Verify it tumbled (significant angular velocity during descent).
    assert!(
        max_ang_speed > 1000,
        "expected tumble angular speed > 1000 Q16, got {max_ang_speed}"
    );
    // Verify it slid down the ramp (horizontal displacement > 6 voxels along -X).
    let slid_x = init_pos.0[0] - b.pos.0[0];
    assert!(
        slid_x > 6 * FIXED_ONE,
        "expected slide > 6 voxels down ramp, got {} fixed units (final pos={:?})",
        slid_x,
        b.pos
    );
    // Verify it settled flat on the floor (local +Z axis aligned with world +Z).
    let rot = quat_q30_matrix(b.rot_q30);
    let up = rotate_q30(&rot, [0, 0, Q30_ONE]);
    assert!(
        up[2].abs() > Q30_ONE * 995 / 1000,
        "expected cuboid to settle flat, up={up:?} pos={:?}",
        b.pos
    );
    // Verify 4-point face manifold with penetration <= 4 (1/64 voxel).
    let face_manifold = settled_manifolds
        .iter()
        .find(|m| m.normal[2] > Q30_ONE * 99 / 100 && m.len == 4)
        .unwrap_or_else(|| {
            panic!("expected 4-point upward face manifold at rest, got {settled_manifolds:?}")
        });
    for p in face_manifold.active_points() {
        assert!(
            p.penetration <= 4,
            "expected penetration <= 4 (1/64 voxel), got {}",
            p.penetration
        );
    }
}

/// Plan 0172 Phase 1 done-when 2: an overhanging cuboid tips off a ledge if and only if its
/// center of mass overhangs the edge.
#[test]
fn overhanging_cuboid_tips_iff_com_overhangs_edge() {
    let (table, _ramp, rock) = ramp_table();
    // Ledge: solid for x < 16 and z < 16, open drop for x >= 16.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(
            |[x, _y, z]: [i32; 3]| {
                if x < 16 && z < 16 { rock } else { AIR }
            },
        ),
        &table,
    );
    let prefab = Prefab::new([16, 8, 4], vec![rock; 16 * 8 * 4], None);
    let shape = BodyShape::from_prefab(&prefab, &table).expect("non-empty");
    let settings = SolverSettings::default();

    // Case 1: COM 0.5 voxel INSIDE the ledge edge (x = 15.5 voxels; 7.5 voxels overhang).
    let inside_pos = Fixed3([16 * FIXED_ONE - 128, 16 * FIXED_ONE, 18 * FIXED_ONE]);
    let mut inside = vec![RigidBody::from_shape(
        BodyId(1),
        BodyKind::Prop,
        prefab.id(),
        &shape,
        inside_pos,
        QUAT_Q30_IDENTITY,
    )];
    let mut manifolds = Vec::new();
    for _ in 0..180 {
        step_world_bodies(&world, &mut inside, &mut manifolds, &settings);
    }
    let up_in = rotate_q30(&quat_q30_matrix(inside[0].rot_q30), [0, 0, Q30_ONE]);
    assert!(
        inside[0].sleeping && inside[0].pos.0[2] >= 17 * FIXED_ONE && up_in[2] > Q30_ONE * 99 / 100,
        "COM inside ledge should remain flat and sleep: pos={:?} up={up_in:?} sleeping={}",
        inside[0].pos,
        inside[0].sleeping
    );

    // Case 2: COM 0.5 voxel OUTSIDE the ledge edge (x = 16.5 voxels; 8.5 voxels overhang).
    let outside_pos = Fixed3([16 * FIXED_ONE + 128, 16 * FIXED_ONE, 18 * FIXED_ONE]);
    let mut outside = vec![RigidBody::from_shape(
        BodyId(2),
        BodyKind::Prop,
        prefab.id(),
        &shape,
        outside_pos,
        QUAT_Q30_IDENTITY,
    )];
    let mut manifolds = Vec::new();
    for _ in 0..180 {
        step_world_bodies(&world, &mut outside, &mut manifolds, &settings);
    }
    assert!(
        outside[0].pos.0[2] < 12 * FIXED_ONE && outside[0].pos.0[0] > 18 * FIXED_ONE,
        "COM outside ledge should tip and fall off: pos={:?} rot={:?}",
        outside[0].pos,
        outside[0].rot_q30
    );
}

/// Plan 0219 Phase 1: a multi-box hollow frame (`4` sub-boxes spanning `Brick::Full` patterned
/// floor tiles, producing `> 12` coplanar contact candidates per tick) reduces cleanly to a
/// maximal-spread 4-point support manifold and settles alongside a 1-box block via
/// `step_world_bodies`.
#[test]
fn compound_frame_over_patterned_full_bricks_reduces_to_four_spread_contacts() {
    let (table, stone, mortar) = ramp_table();
    // Alternating stone/mortar tiles force `Brick::Full` extraction and > 8 coplanar contacts.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 {
                if (x + y) % 2 == 0 { stone } else { mortar }
            } else {
                AIR
            }
        }),
        &table,
    );

    let frame = Prefab::from_fn([20, 20, 4], |[x, y, _z]| {
        let border = !(4..16).contains(&x) || !(4..16).contains(&y);
        Some(if border { mortar } else { AIR })
    });
    let frame_shape = BodyShape::from_prefab(&frame, &table).expect("frame shape");
    assert!(
        frame_shape.boxes.len() >= 4,
        "hollow frame must decompose into >= 4 sub-boxes"
    );

    let cube = Prefab::new([6, 6, 6], vec![mortar; 216], None);
    let cube_shape = BodyShape::from_prefab(&cube, &table).expect("cube shape");
    assert_eq!(cube_shape.boxes.len(), 1);

    let mut bodies = vec![
        RigidBody::from_shape(
            BodyId(1),
            BodyKind::Prop,
            frame.id(),
            &frame_shape,
            Fixed3([24 * FIXED_ONE, 24 * FIXED_ONE, 10 * FIXED_ONE + 4]),
            QUAT_Q30_IDENTITY,
        ),
        RigidBody::from_shape(
            BodyId(2),
            BodyKind::Debris,
            cube.id(),
            &cube_shape,
            Fixed3([48 * FIXED_ONE, 24 * FIXED_ONE, 11 * FIXED_ONE + 4]),
            QUAT_Q30_IDENTITY,
        ),
    ];
    let mut manifolds = Vec::new();
    let settings = SolverSettings::default();
    let mut saw_four_point_frame = false;

    for _ in 0..120 {
        step_world_bodies(&world, &mut bodies, &mut manifolds, &settings);
        if let Some(m) = manifolds
            .iter()
            .find(|m| m.body_b == BodyId(1) && m.len == 4)
        {
            saw_four_point_frame = true;
            let pts = m.active_points();
            let mut min_x = i64::MAX;
            let mut max_x = i64::MIN;
            let mut min_y = i64::MAX;
            let mut max_y = i64::MIN;
            for p in pts {
                min_x = min_x.min(p.point.0[0]);
                max_x = max_x.max(p.point.0[0]);
                min_y = min_y.min(p.point.0[1]);
                max_y = max_y.max(p.point.0[1]);
            }
            assert!(
                max_x - min_x >= 12 * FIXED_ONE && max_y - min_y >= 12 * FIXED_ONE,
                "4-point reduced support must span outer frame corners: {pts:?}"
            );
        }
        if bodies.iter().all(|b| b.sleeping) {
            break;
        }
    }
    assert!(
        saw_four_point_frame,
        "hollow frame must produce a 4-point reduced manifold"
    );
    assert!(
        bodies.iter().all(|b| b.sleeping),
        "frame and 1-box block must both settle to sleep"
    );
}
