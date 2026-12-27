//! Fixed-point Archimedes buoyancy at `C_b`, quadratic hydrodynamic drag, hydrostatic sleep and
//! `WaterImpulse` tests (Plan 0184 Phase 1, ADR-0135).

use std::sync::Arc;

use svet_physics::{
    ANG_ONE, BodyKind, BodyWorld, DEFAULT_LIQUID_DENSITY, Q30_ONE, QUAT_Q30_IDENTITY,
    SolverSettings, quat_q30_from_axis_angle,
};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, LiquidOptics, Material, MaterialFlags,
    MaterialId, MaterialTable, Mode, Op, Prefab, PrefabRegistry, World,
};

const WATER_SURF_VOX: i32 = 24;
const FLOOR_VOX: i32 = 4;

fn basin_materials(
    water_density: u16,
) -> (
    MaterialTable,
    MaterialId,
    MaterialId,
    MaterialId,
    MaterialId,
) {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        density: 2600,
        friction: 150,
        restitution: 20,
        ..Material::named("rock")
    });
    let wood = table.push(Material {
        density: 600,
        friction: 140,
        restitution: 25,
        ..Material::named("wood")
    });
    let neutral = table.push(Material {
        density: 1000,
        friction: 128,
        restitution: 20,
        ..Material::named("neutral")
    });
    let mut water_mat = Material::liquid("water", LiquidOptics::default());
    water_mat.density = water_density;
    let water = table.push(water_mat);
    (table, rock, wood, neutral, water)
}

fn basin_world(table: &MaterialTable, rock: MaterialId, water: MaterialId) -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < FLOOR_VOX || !(2..62).contains(&x) || !(2..62).contains(&y) {
                if z < WATER_SURF_VOX + 6 { rock } else { AIR }
            } else if z < WATER_SURF_VOX {
                water
            } else {
                AIR
            }
        }),
        table,
    )
}

#[test]
fn liquid_defaults_to_1000_falls_back_on_zero_and_generates_zero_solid_contacts() {
    let default_water = Material::liquid("water", LiquidOptics::default());
    assert_eq!(default_water.density, DEFAULT_LIQUID_DENSITY);
    assert_eq!(DEFAULT_LIQUID_DENSITY, 1000);
    assert!(default_water.flags.contains(MaterialFlags::LIQUID));
    assert!(default_water.flags.contains(MaterialFlags::TRANSLUCENT));

    // Verify `density == 0` on a `.materials` LIQUID row falls back to 1000 kg/m^3 in hydro.rs
    // and world SAT generates 0 solid contact manifolds against LIQUID bricks.
    let (table, rock, wood, _neutral, water) = basin_materials(0);
    assert_eq!(table.get(water).unwrap().density, 0);
    let world = basin_world(&table, rock, water);

    let crate_prefab = Arc::new(Prefab::new([10, 10, 10], vec![wood; 1000], None));
    let mut bw = BodyWorld::new(SolverSettings::default());
    let id = bw
        .spawn(
            BodyKind::Prop,
            crate_prefab,
            &world.materials(),
            Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 23 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();

    for _ in 0..300 {
        let stats = bw.step(&world);
        assert_eq!(
            stats.contacts_solved, 0,
            "world SAT must generate 0 solid contacts against LIQUID"
        );
        assert!(bw.manifolds().is_empty());
        if bw.get(id).unwrap().sleeping {
            break;
        }
    }

    let body = bw.get(id).unwrap();
    assert!(
        body.sleeping,
        "crate in fallback-1000 water must settle to sleep"
    );
    // 10^3 wood (600) in fallback-1000 water settles at 60% draft: bottom = z_surf - 6 voxels.
    let z_surf_f = i64::from(WATER_SURF_VOX) * FIXED_ONE;
    let bottom_z = body.pos.0[2] - 5 * FIXED_ONE;
    let draft_pct = ((z_surf_f - bottom_z) as f64 / (10 * FIXED_ONE) as f64) * 100.0;
    assert!(
        (draft_pct - 60.0).abs() <= 1.5,
        "zero-density LIQUID fallback expected 60.0% +- 1.5% draft, got {draft_pct:.2}%"
    );
}

#[test]
fn wooden_crate_decelerates_settles_to_60_pct_draft_sleeps_and_wakes_on_carve_flood() {
    let (table, rock, wood, _neutral, water) = basin_materials(1000);
    // Build a basin at z < 24 with an adjacent raised reservoir behind a 2-voxel stone dam
    // (`x in 46..58, y in 24..40, z in 24..30`) so carving the dam triggers hydrostatic_flood
    // directly across the sleeping floating crate!
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < FLOOR_VOX || !(2..62).contains(&x) || !(2..62).contains(&y) {
                if z < 34 { rock } else { AIR }
            } else if (44..=45).contains(&x) && (20..=44).contains(&y) && (24..30).contains(&z) {
                rock
            } else if ((46..62).contains(&x) && (20..44).contains(&y) && (24..29).contains(&z))
                || (x >= 46 && (y == 20 || y == 43) && (24..30).contains(&z))
            {
                if (46..61).contains(&x) && (21..43).contains(&y) && (24..29).contains(&z) {
                    water
                } else {
                    rock
                }
            } else if z < WATER_SURF_VOX {
                water
            } else {
                AIR
            }
        }),
        &table,
    );

    let crate_prefab = Arc::new(Prefab::new([10, 10, 10], vec![wood; 1000], None));
    let mut bw = BodyWorld::new(SolverSettings::default());
    // 1.0 m above z = 24 water at default 0.1 m/voxel = 10 voxels above water:
    // bottom at z = 34 -> center at z = 39. Placed near the dam (`x = 38, y = 32`).
    let start_z = (WATER_SURF_VOX as i64 + 10 + 5) * FIXED_ONE;
    let id = bw
        .spawn(
            BodyKind::Prop,
            crate_prefab,
            &world.materials(),
            Fixed3([38 * FIXED_ONE, 32 * FIXED_ONE, start_z]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();

    let z_surf_f = i64::from(WATER_SURF_VOX) * FIXED_ONE;
    let mut entry_speed_down: Option<i64> = None;
    let mut decelerated_after_entry = false;
    let mut slept_at_tick: Option<usize> = None;

    for tick in 1..=300 {
        let stats = bw.step(&world);
        let b = bw.get(id).unwrap();
        let bottom_z = b.pos.0[2] - 5 * FIXED_ONE;
        if bottom_z < z_surf_f {
            let down = -b.lin_vel.0[2];
            match entry_speed_down {
                None => entry_speed_down = Some(down),
                Some(v0) if down < v0 - 20 => decelerated_after_entry = true,
                _ => {}
            }
        }
        if b.sleeping {
            slept_at_tick = Some(tick);
            // Step one more tick to confirm 0 active islands when hydrostatically asleep.
            let idle_stats = bw.step(&world);
            assert_eq!(idle_stats.active_islands, 0);
            assert_eq!(idle_stats.active_bodies, 0);
            assert_eq!(stats.contacts_solved, 0);
            break;
        }
    }

    assert!(
        entry_speed_down.unwrap_or(0) > 150,
        "crate must enter water with downward free-fall speed"
    );
    assert!(
        decelerated_after_entry,
        "crate must decelerate smoothly on water entry"
    );
    let slept_tick = slept_at_tick.expect("crate must enter hydrostatic sleep within 300 ticks");
    assert!(slept_tick <= 300);
    assert_eq!(bw.awake_count(), 0);

    let b = bw.get(id).unwrap();
    let bottom_z = b.pos.0[2] - 5 * FIXED_ONE;
    let draft_pct = ((z_surf_f - bottom_z) as f64 / (10 * FIXED_ONE) as f64) * 100.0;
    assert!(
        (draft_pct - 60.0).abs() <= 1.5,
        "expected 60.0% +- 1.5% draft, got {draft_pct:.2}% (slept at tick {slept_tick})"
    );

    // Entry splash impulses were emitted and are outside OpLog / state_hash (+0 wire bytes).
    let hash_before_drain = bw.state_hash();
    let impulses = bw.drain_water_impulses();
    assert_eq!(bw.state_hash(), hash_before_drain);
    assert!(
        impulses
            .iter()
            .any(|imp| imp.body_id == id && imp.dv_sub > 0),
        "expected positive entry splash WaterImpulse, got {impulses:?}"
    );
    assert!(bw.drain_water_impulses().is_empty());

    // Carve a breach in the dam (`x in 44..46, y in 30..35, z in 24..29`) so hydrostatic flood
    // spills liquid across the sleeping crate's AABB and wakes it in 1 tick!
    let (mut writer, _res) = world.into_writer();
    let prefabs = PrefabRegistry::new();
    let carve = Op::Edit(EditOp::box_(
        Fixed3([43 * FIXED_ONE, 29 * FIXED_ONE, 24 * FIXED_ONE]),
        Fixed3([47 * FIXED_ONE, 36 * FIXED_ONE, 29 * FIXED_ONE]),
        Mode::Carve,
    ));
    let op_res = carve
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut bw))
        .expect("dam carve applies");
    let aabb = op_res.aabb().expect("carve + flood changed voxels");
    assert!(
        aabb.0.0[0] <= 38,
        "hydrostatic flood from breached reservoir must reach the floating crate's region"
    );
    assert_eq!(
        bw.awake_count(),
        1,
        "overlapping Mode::Carve flood must wake sleeping floating crate immediately"
    );
    let wake_stats = bw.step(writer.world());
    assert_eq!(wake_stats.active_islands, 1);
}

#[test]
fn tilted_plank_self_rights_and_upright_post_capsizes_via_cb_torque() {
    let (table, rock, wood, _neutral, water) = basin_materials(1000);
    let world = basin_world(&table, rock, water);

    // 1. 45-deg tilted 16 x 8 x 2 wooden plank (600 kg/m^3) self-rights to < 2 deg.
    let plank = Arc::new(Prefab::new([16, 8, 2], vec![wood; 256], None));
    let mut bw_plank = BodyWorld::new(SolverSettings::default());
    // 45 deg = pi / 4 ≈ 0.785398 rad -> 0.785398 * 65536 = 51472 in Q16.
    let rot_45 = quat_q30_from_axis_angle([0, 1, 0], 51_472);
    let pid = bw_plank
        .spawn(
            BodyKind::Prop,
            plank,
            &world.materials(),
            Fixed3([
                32 * FIXED_ONE,
                32 * FIXED_ONE,
                (WATER_SURF_VOX as i64 + 3) * FIXED_ONE,
            ]),
            rot_45,
        )
        .unwrap();

    for _ in 0..320 {
        bw_plank.step(&world);
        if bw_plank.get(pid).unwrap().sleeping {
            break;
        }
    }
    let pb = bw_plank.get(pid).unwrap();
    let p_rot = pb.rotation_matrix();
    // Local +Z axis in world space is column 2: `[p_rot[0][2], p_rot[1][2], p_rot[2][2]]` in Q30.
    // `< 2 deg` from upright means `cos(theta) > cos(2 deg) = 0.9993908`.
    let cos_plank = p_rot[2][2] as f64 / Q30_ONE as f64;
    let angle_plank_deg = cos_plank.clamp(-1.0, 1.0).acos().to_degrees();
    assert!(
        angle_plank_deg < 2.0,
        "45-deg 16x8x2 plank must self-right to < 2 deg, got {angle_plank_deg:.3} deg"
    );

    // 2. Upright 4 x 4 x 16 wooden post (600 kg/m^3, 2-deg off exact unstable symmetry) capsizes
    //    onto its broad side (`|local_z . world_z|` near 0, i.e. ~90 deg from upright).
    let post = Arc::new(Prefab::new([4, 4, 16], vec![wood; 256], None));
    let mut bw_post = BodyWorld::new(SolverSettings::default());
    // 2 deg = 0.0349 rad -> 2288 in Q16.
    let rot_upright = quat_q30_from_axis_angle([0, 1, 0], (ANG_ONE as i32) * 35 / 1000);
    let uid = bw_post
        .spawn(
            BodyKind::Prop,
            post,
            &world.materials(),
            Fixed3([
                32 * FIXED_ONE,
                32 * FIXED_ONE,
                (WATER_SURF_VOX as i64 - 1) * FIXED_ONE,
            ]),
            rot_upright,
        )
        .unwrap();

    for _ in 0..400 {
        bw_post.step(&world);
        if bw_post.get(uid).unwrap().sleeping {
            break;
        }
    }
    let ub = bw_post.get(uid).unwrap();
    let u_rot = ub.rotation_matrix();
    let abs_cos_post = (u_rot[2][2] as f64 / Q30_ONE as f64).abs();
    let tilt_from_horizontal_deg = abs_cos_post.clamp(0.0, 1.0).asin().to_degrees();
    assert!(
        tilt_from_horizontal_deg < 3.0,
        "upright 4x4x16 post must capsize onto its broad side (< 3 deg from horizontal), got {tilt_from_horizontal_deg:.2} deg"
    );
}

#[test]
fn neutrally_buoyant_submerged_body_drifts_at_most_4_fixed_units_over_120_ticks() {
    let (table, rock, _wood, neutral, water) = basin_materials(1000);
    let world = basin_world(&table, rock, water);

    let cube = Arc::new(Prefab::new([6, 6, 6], vec![neutral; 216], None));
    // Disable sleeping (`sleep_ticks = u16::MAX`) so all 120 ticks actively evaluate hydro math!
    let mut bw = BodyWorld::new(SolverSettings {
        sleep_ticks: u16::MAX,
        ..SolverSettings::default()
    });
    let start = Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 14 * FIXED_ONE]);
    let rot = quat_q30_from_axis_angle([1, 2, 3], 19_000);
    let id = bw
        .spawn(BodyKind::Prop, cube, &world.materials(), start, rot)
        .unwrap();

    for _ in 0..120 {
        bw.step(&world);
    }
    let end = bw.get(id).unwrap().pos;
    let drift = [0, 1, 2]
        .into_iter()
        .map(|k| (end.0[k] - start.0[k]).abs())
        .max()
        .unwrap();
    assert!(
        drift <= 4,
        "submerged 1000 kg/m^3 body must drift <= 4 Fixed3 units over 120 ticks, drifted {drift} (start={start:?}, end={end:?})"
    );
}

#[test]
fn stone_boulder_sinks_at_terminal_speed_under_35_pct_of_120_tick_free_fall_and_emits_wake() {
    let (table, rock, wood, _neutral, water) = basin_materials(1000);

    // Tall deep water column (3 chunks tall = 192 voxels, water z in 4..160) vs dry vacuum column.
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 3]);
    let wet_world = World::generate(
        extent,
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < 4 || !(2..62).contains(&x) || !(2..62).contains(&y) {
                if z < 170 { rock } else { AIR }
            } else if z < 160 {
                water
            } else {
                AIR
            }
        }),
        &table,
    );
    let mut dry_table = MaterialTable::new();
    let dry_rock = dry_table.push(Material {
        density: 2600,
        ..Material::named("rock")
    });
    let dry_world = World::generate(extent, &FnSource(|[_x, _y, _z]: [i32; 3]| AIR), &dry_table);

    let boulder_wet = Arc::new(Prefab::new([6, 6, 6], vec![rock; 216], None));
    let boulder_dry = Arc::new(Prefab::new([6, 6, 6], vec![dry_rock; 216], None));

    let mut bw_dry = BodyWorld::new(SolverSettings::default());
    let dry_id = bw_dry
        .spawn(
            BodyKind::Prop,
            boulder_dry,
            &dry_world.materials(),
            Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 250 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    for _ in 0..120 {
        bw_dry.step(&dry_world);
    }
    let free_fall_speed = (-bw_dry.get(dry_id).unwrap().lin_vel.0[2]).max(1);

    let mut bw_wet = BodyWorld::new(SolverSettings::default());
    let wet_id = bw_wet
        .spawn(
            BodyKind::Prop,
            boulder_wet,
            &wet_world.materials(),
            Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 56 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    let mut max_sink_speed = 0i64;
    let mut landed = false;
    for _ in 0..300 {
        let stats = bw_wet.step(&wet_world);
        let b = bw_wet.get(wet_id).unwrap();
        max_sink_speed = max_sink_speed.max(-b.lin_vel.0[2]);
        if stats.contacts_solved > 0 && b.pos.0[2] <= 8 * FIXED_ONE {
            landed = true;
            break;
        }
    }
    assert!(
        landed,
        "2600 kg/m^3 boulder must sink onto the solid lakebed"
    );
    let ratio = max_sink_speed as f64 / free_fall_speed as f64;
    assert!(
        ratio < 0.35,
        "boulder terminal sink speed ({max_sink_speed}) must be < 35% of 120-tick free-fall ({free_fall_speed}), ratio={ratio:.3}"
    );

    // Verify surface-straddling lateral motion emits wake WaterImpulse events at +0 wire bytes.
    let raft = Arc::new(Prefab::new([8, 8, 4], vec![wood; 256], None));
    let raft_id = bw_wet
        .spawn(
            BodyKind::Prop,
            raft,
            &wet_world.materials(),
            Fixed3([20 * FIXED_ONE, 32 * FIXED_ONE, 160 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    let _ = bw_wet.drain_water_impulses();
    // Give lateral velocity via spawn_with_id on a fresh BodyWorld to test pure bow wake.
    let mut bw_wake = BodyWorld::new(SolverSettings::default());
    let raft2 = Arc::new(Prefab::new([8, 8, 4], vec![wood; 256], None));
    assert!(bw_wake.spawn_with_id(
        raft_id,
        BodyKind::Prop,
        raft2,
        &wet_world.materials(),
        (
            Fixed3([20 * FIXED_ONE, 32 * FIXED_ONE, 160 * FIXED_ONE]),
            QUAT_Q30_IDENTITY
        ),
        (Fixed3([48, 0, 0]), [0; 3]),
    ));
    for _ in 0..8 {
        bw_wake.step(&wet_world);
    }
    let wakes = bw_wake.drain_water_impulses();
    assert!(
        wakes.iter().any(|w| w.vel_xy[0] > 0),
        "surface-straddling lateral motion must emit bow-wake WaterImpulse, got {wakes:?}"
    );
}

#[test]
fn forward_tossed_crate_retains_progressive_horizontal_momentum_across_entry() {
    let (table, rock, wood, _neutral, water) = basin_materials(1000);
    // Wide 2-chunk basin (`x in 2..126`) so a forward-tossed crate glides cleanly without hitting
    // the far wall.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < FLOOR_VOX || !(2..126).contains(&x) || !(2..62).contains(&y) {
                if z < WATER_SURF_VOX + 6 { rock } else { AIR }
            } else if z < WATER_SURF_VOX {
                water
            } else {
                AIR
            }
        }),
        &table,
    );

    let crate_prefab = Arc::new(Prefab::new([10, 10, 10], vec![wood; 1000], None));
    let mut bw = BodyWorld::new(SolverSettings::default());
    let cid = svet_physics::BodyId(1);
    let start_z = (WATER_SURF_VOX as i64 + 10 + 5) * FIXED_ONE;
    assert!(bw.spawn_with_id(
        cid,
        BodyKind::Prop,
        crate_prefab,
        &world.materials(),
        (
            Fixed3([24 * FIXED_ONE, 32 * FIXED_ONE, start_z]),
            QUAT_Q30_IDENTITY
        ),
        (Fixed3([128, 0, -24]), [0; 3]),
    ));

    let z_surf_f = i64::from(WATER_SURF_VOX) * FIXED_ONE;
    let mut pre_contact_vx: Option<i64> = None;
    let mut contact_x: Option<i64> = None;
    let mut entry_ticks = 0usize;
    let mut min_entry_vx = i64::MAX;

    for _ in 0..320 {
        let before = bw.get(cid).unwrap();
        let bottom_before = before.pos.0[2] - 5 * FIXED_ONE;
        if contact_x.is_none() && bottom_before >= z_surf_f {
            pre_contact_vx = Some(before.lin_vel.0[0]);
        }
        bw.step(&world);
        let b = bw.get(cid).unwrap();
        let bottom_z = b.pos.0[2] - 5 * FIXED_ONE;
        if bottom_z < z_surf_f {
            if contact_x.is_none() {
                contact_x = Some(b.pos.0[0]);
            }
            let sub_depth = z_surf_f - bottom_z;
            if sub_depth < (35 * FIXED_ONE) / 10 {
                entry_ticks += 1;
                min_entry_vx = min_entry_vx.min(b.lin_vel.0[0]);
            }
        }
        if b.sleeping {
            break;
        }
    }

    let v0 = pre_contact_vx.expect("crate must start above water");
    let x0 = contact_x.expect("crate must enter water");
    assert!(
        entry_ticks >= 2,
        "expected >= 2 initial entry ticks at phi_sub < 0.35, got {entry_ticks}"
    );
    assert!(
        min_entry_vx * 2 >= v0,
        "forward-tossed crate must retain >= 50% of pre-contact v_xy ({v0}) across initial entry (phi_sub < 0.35), dropped to {min_entry_vx}"
    );

    let b = bw.get(cid).unwrap();
    let downrange = b.pos.0[0] - x0;
    assert!(
        downrange >= 10 * FIXED_ONE,
        "crate must carry meaningful forward momentum downrange (>= 1.0 m) after water entry, got {:.2} m",
        downrange as f64 / (10.0 * FIXED_ONE as f64)
    );
    let impulses = bw.drain_water_impulses();
    assert!(
        impulses
            .iter()
            .any(|imp| imp.body_id == cid && imp.dv_sub > 0),
        "forward-tossed crate must emit splash WaterImpulse"
    );
}

#[test]
fn nearby_boulder_splash_wakes_heaves_pitches_and_pushes_sleeping_floating_crate() {
    let (table, rock, wood, _neutral, water) = basin_materials(1000);
    // 2-chunk basin (`x in 2..126, y in 2..62`) with deep water (`z in 4..24`).
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < FLOOR_VOX || !(2..126).contains(&x) || !(2..62).contains(&y) {
                if z < WATER_SURF_VOX + 6 { rock } else { AIR }
            } else if z < WATER_SURF_VOX {
                water
            } else {
                AIR
            }
        }),
        &table,
    );

    let crate_prefab = Arc::new(Prefab::new([10, 10, 10], vec![wood; 1000], None));
    let mut bw = BodyWorld::new(SolverSettings::default());
    // Place the floating wooden crate at `x = 76` (`7.6 m`) and settle it into hydrostatic sleep.
    let crate_id = bw
        .spawn(
            BodyKind::Prop,
            crate_prefab,
            &world.materials(),
            Fixed3([
                76 * FIXED_ONE,
                32 * FIXED_ONE,
                (WATER_SURF_VOX as i64 - 1) * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    for _ in 0..300 {
        bw.step(&world);
        if bw.get(crate_id).unwrap().sleeping {
            break;
        }
    }
    let rest_crate = bw.get(crate_id).unwrap().clone();
    assert!(
        rest_crate.sleeping,
        "floating wooden crate must be hydrostatically asleep before boulder drop"
    );
    let _ = bw.drain_water_impulses();

    // Drop a `2600 kg/m^3` rounded `10^3` stone boulder `4.0 m` (`40` voxels) away at `x = 36`
    // with downward entry speed (`-128` Fixed3/tick = `-3.0 m/s`).
    let boulder_prefab = Arc::new(Prefab::from_fn([10, 10, 10], |[x, y, z]| {
        let dx = x as i32 * 2 - 9;
        let dy = y as i32 * 2 - 9;
        let dz = z as i32 * 2 - 9;
        (dx * dx + dy * dy + dz * dz <= 85).then_some(rock)
    }));
    let boulder_id = svet_physics::BodyId(2);
    assert!(bw.spawn_with_id(
        boulder_id,
        BodyKind::Prop,
        boulder_prefab,
        &world.materials(),
        (
            Fixed3([
                36 * FIXED_ONE,
                32 * FIXED_ONE,
                (WATER_SURF_VOX as i64 + 6) * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        ),
        (Fixed3([0, 0, -128]), [0; 3]),
    ));

    let mut woke_at_tick: Option<usize> = None;
    let mut max_heave_z: i64 = 0;
    let mut max_pitch_deg: f64 = 0.0;
    let mut max_radial_push: i64 = 0;
    let mut reslept_at_tick: Option<usize> = None;

    for tick in 1..=480 {
        bw.step(&world);
        let c = bw.get(crate_id).unwrap();
        if woke_at_tick.is_none() && !c.sleeping {
            woke_at_tick = Some(tick);
        }
        if woke_at_tick.is_some() {
            max_heave_z = max_heave_z.max((c.pos.0[2] - rest_crate.pos.0[2]).abs());
            max_radial_push = max_radial_push.max(c.pos.0[0] - rest_crate.pos.0[0]);
            let rot = c.rotation_matrix();
            let cos_z = (rot[2][2] as f64 / Q30_ONE as f64).clamp(-1.0, 1.0);
            max_pitch_deg = max_pitch_deg.max(cos_z.acos().to_degrees());
            if reslept_at_tick.is_none() && c.sleeping {
                reslept_at_tick = Some(tick);
                break;
            }
        }
    }

    let wake_tick =
        woke_at_tick.expect("expanding boulder splash wave must wake sleeping crate 4.0 m away");
    assert!(
        (10..=100).contains(&wake_tick),
        "crate 4.0 m away should wake as the radial wavefront arrives, got tick {wake_tick}"
    );
    assert!(
        max_heave_z >= FIXED_ONE / 2,
        "wave packet must visibly heave crate (>= 0.5 vox), got {max_heave_z} Fixed3"
    );
    assert!(
        max_pitch_deg >= 2.0,
        "wave packet must visibly pitch crate (>= 2.0 deg), got {max_pitch_deg:.2} deg"
    );
    assert!(
        max_radial_push >= 2 * FIXED_ONE,
        "wave packet must push crate radially away from splash (>= 2 vox), got {max_radial_push} Fixed3"
    );
    assert!(
        reslept_at_tick.is_some(),
        "crate must re-settle to hydrostatic sleep after wave passes (final pos={:?}, vel={:?})",
        bw.get(crate_id).unwrap().pos,
        bw.get(crate_id).unwrap().lin_vel
    );
}
