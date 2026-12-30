//! Phase 2 done-when tests for `svet-physics`: 5-high crate stacking, crossed T-beam
//! edge-on-edge contact, island sleeping, edit-box floor-carve waking, `128`-body sleeping
//! `Debris` LRU eviction (leaving `Prop`s untouched), and sleeping-`Prop` proxy occupancy
//! blocking `svet-sim::Occupancy` sweeps, `WalkableMap` cells and `svet-audio` occlusion rays
//! (Plan 0172).

use std::sync::Arc;

use svet_audio::{occlusion, occlusion_with};
use svet_physics::{
    BodyKind, BodyWorld, MAX_SLEEPING_DEBRIS, Q30_ONE, QUAT_Q30_IDENTITY, SolverSettings,
    quat_q30_from_axis_angle, quat_q30_matrix, rotate_q30,
};
use svet_sim::{Body, sweep, sweep_with_occupancy};
use svet_world::{
    AIR, CellCoord, ChunkExtent, CoarseGrid, EditOp, FIXED_ONE, Fixed3, FnSource, Material,
    MaterialTable, Mode, Prefab, VoxelCoord, WalkableMap, WalkableSettings, World,
};

fn solid_table() -> (MaterialTable, u16) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2000,
        friction: 160,
        restitution: 15,
        acoustic: [0.9, 0.0, 0.0], // blocks sound completely
        ..Material::named("stone")
    });
    (table, stone)
}

fn flat_floor_world(table: &MaterialTable, mat: u16, floor_top: i32) -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(|[_x, _y, z]: [i32; 3]| if z < floor_top { mat } else { AIR }),
        table,
    )
}

/// Plan 0172 Phase 2 done-when 1 & 2: a 5-high stack of `8^3` crates stabilizes and enters sleep
/// within `240` ticks (`0` active islands, `0` contact solves while asleep), and carving the
/// bottom crate's floor wakes the entire island on the next tick.
#[test]
fn five_high_crate_stack_sleeps_and_wakes_on_floor_carve() {
    let (table, stone) = solid_table();
    let world = flat_floor_world(&table, stone, 16);
    let (mut writer, _res) = world.into_writer();
    let crate_prefab = Arc::new(Prefab::new([8, 8, 8], vec![stone; 512], None));

    let mut bw = BodyWorld::new(SolverSettings::default());
    let mut ids = Vec::new();
    for k in 0..5i64 {
        // Place each 8^3 crate directly above the previous one (tiny 4-unit settle gap).
        let z = (16 + 4 + k * 8) * FIXED_ONE + (k + 1) * 4;
        let id = bw
            .spawn(
                BodyKind::Prop,
                Arc::clone(&crate_prefab),
                &writer.world().materials(),
                Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, z]),
                QUAT_Q30_IDENTITY,
            )
            .expect("spawn crate");
        ids.push(id);
    }

    let mut slept_at = None;
    for tick in 1..=240u32 {
        let _stats = bw.step(writer.world());
        if bw.awake_count() == 0 {
            slept_at = Some(tick);
            break;
        }
    }
    assert!(
        slept_at.is_some(),
        "5-high stack did not sleep within 240 ticks: awake={} bodies={:?}",
        bw.awake_count(),
        bw.bodies()
            .iter()
            .map(|b| (b.id, b.pos, b.lin_vel, b.ang_vel, b.sleep_ticks, b.sleeping))
            .collect::<Vec<_>>()
    );

    // Verify all 5 crates stayed stacked vertically in order and upright.
    for (k, &id) in ids.iter().enumerate() {
        let b = bw.get(id).unwrap();
        let expected_z = (16 + 4 + (k as i64) * 8) * FIXED_ONE;
        assert!(
            (b.pos.0[2] - expected_z).abs() <= FIXED_ONE / 2,
            "crate {k} z drifted: got {}, expected ~{expected_z}",
            b.pos.0[2]
        );
        let up = rotate_q30(&quat_q30_matrix(b.rot_q30), [0, 0, Q30_ONE]);
        assert!(up[2] > Q30_ONE * 99 / 100, "crate {k} tilted: up={up:?}");
    }

    // While asleep: 0 active islands, 0 contact solves.
    let idle = bw.step(writer.world());
    assert_eq!(idle.active_bodies, 0);
    assert_eq!(idle.active_islands, 0);
    assert_eq!(idle.contacts_solved, 0);

    // Carve the floor directly beneath the bottom crate and notify BodyWorld of the edit AABB.
    let carve_lo = VoxelCoord([27, 27, 8]);
    let carve_hi = VoxelCoord([37, 37, 15]);
    let edit = EditOp::box_(
        Fixed3([27 * FIXED_ONE, 27 * FIXED_ONE, 8 * FIXED_ONE]),
        Fixed3([38 * FIXED_ONE, 38 * FIXED_ONE, 16 * FIXED_ONE]),
        Mode::Carve,
    );
    let res = writer.apply(&edit).expect("carve floor");
    let (aabb_lo, aabb_hi) = res.aabb.expect("carve touched voxels");
    assert_eq!((aabb_lo, aabb_hi), (carve_lo, carve_hi));
    bw.wake_region(aabb_lo, aabb_hi);

    // The next tick wakes the entire 5-crate island and drops the stack downward.
    assert_eq!(bw.awake_count(), 5);
    let z_before = bw.get(ids[0]).unwrap().pos.0[2];
    let wake_stats = bw.step(writer.world());
    assert_eq!(wake_stats.active_bodies, 5);
    assert!(wake_stats.active_islands >= 1);
    for _ in 0..10 {
        bw.step(writer.world());
    }
    let z_after = bw.get(ids[0]).unwrap().pos.0[2];
    assert!(
        z_after < z_before - FIXED_ONE,
        "bottom crate should fall after floor carve: before={z_before} after={z_after}"
    );
}

/// Plan 0172 Phase 2 done-when 1: a crossed T-beam pair (including edge-on-edge contact)
/// stabilizes and enters sleep within `240` ticks (`0` active islands, `0` contact solves while
/// asleep).
#[test]
fn crossed_t_beam_pair_stabilizes_and_sleeps() {
    let (table, stone) = solid_table();
    let world = flat_floor_world(&table, stone, 8);
    let mut bw = BodyWorld::new(SolverSettings::default());

    // Lower beam along Y (4 x 16 x 4) resting flat on floor z = 8.
    let lower_prefab = Arc::new(Prefab::new([4, 16, 4], vec![stone; 4 * 16 * 4], None));
    let lower_id = bw
        .spawn(
            BodyKind::Prop,
            lower_prefab,
            &world.materials(),
            Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 10 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();

    // Crossed upper beam along X (16 x 4 x 4), leaning at ~18 degrees around Y so its bottom
    // face rests edge-on-edge across the lower beam's top edge while its low end meets the floor.
    let upper_prefab = Arc::new(Prefab::new([16, 4, 4], vec![stone; 16 * 4 * 4], None));
    let lean = quat_q30_from_axis_angle([0, 1, 0], 20_000);
    let upper_id = bw
        .spawn(
            BodyKind::Prop,
            upper_prefab,
            &world.materials(),
            Fixed3([37 * FIXED_ONE, 32 * FIXED_ONE, 14 * FIXED_ONE]),
            lean,
        )
        .unwrap();

    // Also spawn a symmetric flat crossed T-beam pair (16x4x4 centered atop 4x16x4).
    let sym_lower_prefab = Arc::new(Prefab::new([4, 16, 4], vec![stone; 4 * 16 * 4], None));
    let sym_upper_prefab = Arc::new(Prefab::new([16, 4, 4], vec![stone; 16 * 4 * 4], None));
    let sym_lower = bw
        .spawn(
            BodyKind::Prop,
            sym_lower_prefab,
            &world.materials(),
            Fixed3([72 * FIXED_ONE, 32 * FIXED_ONE, 10 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    let sym_upper = bw
        .spawn(
            BodyKind::Prop,
            sym_upper_prefab,
            &world.materials(),
            Fixed3([72 * FIXED_ONE, 32 * FIXED_ONE, 14 * FIXED_ONE + 8]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();

    let mut saw_body_body = false;
    let mut slept_at = None;
    for tick in 1..=240u32 {
        let _stats = bw.step(&world);
        if bw
            .manifolds()
            .iter()
            .any(|m| m.body_a == Some(lower_id) && m.body_b == upper_id && m.len > 0)
        {
            saw_body_body = true;
        }
        if bw.awake_count() == 0 {
            slept_at = Some(tick);
            break;
        }
    }
    assert!(
        saw_body_body,
        "leaning T-beam should make body-body contact with lower beam"
    );
    assert!(
        slept_at.is_some(),
        "crossed T-beam pairs did not sleep within 240 ticks: awake={}",
        bw.awake_count()
    );
    // Symmetric upper beam remains elevated atop lower beam (z ≈ 14 voxels).
    assert!(
        bw.get(sym_upper).unwrap().pos.0[2] > bw.get(sym_lower).unwrap().pos.0[2] + 3 * FIXED_ONE,
        "symmetric T-beam top bar should stay supported atop bottom bar"
    );
    let idle = bw.step(&world);
    assert_eq!(idle.active_islands, 0);
    assert_eq!(idle.contacts_solved, 0);
}

/// Plan 0172 Phase 2 done-when 3: sleeping a `129`th `Debris` body queues the oldest sleeping
/// `Debris` for `Settle` while leaving `Prop` bodies untouched.
#[test]
fn debris_lru_evicts_oldest_at_129_leaving_props_untouched() {
    let (table, stone) = solid_table();
    let world = flat_floor_world(&table, stone, 8);
    let chip = Arc::new(Prefab::new([4, 4, 4], vec![stone; 64], None));
    let settings = SolverSettings {
        sleep_ticks: 6,
        ..SolverSettings::default()
    };
    let mut bw = BodyWorld::new(settings);

    // Spawn 4 Props first (oldest IDs) and let them sleep on the floor.
    let mut prop_ids = Vec::new();
    for i in 0..4i64 {
        let id = bw
            .spawn(
                BodyKind::Prop,
                Arc::clone(&chip),
                &world.materials(),
                Fixed3([(10 + i * 8) * FIXED_ONE, 10 * FIXED_ONE, 10 * FIXED_ONE]),
                QUAT_Q30_IDENTITY,
            )
            .unwrap();
        prop_ids.push(id);
    }
    for _ in 0..30 {
        bw.step(&world);
    }
    assert_eq!(bw.awake_count(), 0);
    assert_eq!(bw.sleeping_debris_count(), 0);
    assert!(bw.pending_settle().is_empty());

    // Spawn 128 Debris bodies spaced across the floor; let the first one sleep BEFORE the rest
    // so its LRU age is strictly oldest.
    let first_debris = bw
        .spawn(
            BodyKind::Debris,
            Arc::clone(&chip),
            &world.materials(),
            Fixed3([10 * FIXED_ONE, 20 * FIXED_ONE, 10 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    for _ in 0..30 {
        bw.step(&world);
    }
    assert_eq!(bw.sleeping_debris_count(), 1);

    for k in 1..MAX_SLEEPING_DEBRIS {
        let gx = (k % 16) as i64;
        let gy = (k / 16) as i64;
        bw.spawn(
            BodyKind::Debris,
            Arc::clone(&chip),
            &world.materials(),
            Fixed3([
                (10 + gx * 7) * FIXED_ONE,
                (28 + gy * 7) * FIXED_ONE,
                10 * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    }
    for _ in 0..40 {
        bw.step(&world);
    }
    assert_eq!(bw.awake_count(), 0);
    assert_eq!(bw.sleeping_debris_count(), MAX_SLEEPING_DEBRIS);
    assert!(bw.pending_settle().is_empty());

    // Now spawn and sleep the 129th Debris body.
    bw.spawn(
        BodyKind::Debris,
        Arc::clone(&chip),
        &world.materials(),
        Fixed3([110 * FIXED_ONE, 110 * FIXED_ONE, 10 * FIXED_ONE]),
        QUAT_Q30_IDENTITY,
    )
    .unwrap();
    for _ in 0..40 {
        bw.step(&world);
    }
    assert_eq!(bw.awake_count(), 0);
    assert_eq!(bw.sleeping_debris_count(), MAX_SLEEPING_DEBRIS);
    let evicted = bw.take_pending_settle();
    assert_eq!(evicted, vec![first_debris]);
    // Every Prop remains alive, sleeping, and untouched by LRU eviction.
    for pid in prop_ids {
        let p = bw.get(pid).expect("prop untouched");
        assert!(p.sleeping);
        assert_eq!(p.kind, BodyKind::Prop);
    }
}

/// Plan 0172 Phase 2 done-when 4: a sleeping `Prop` blocks `svet-sim` `Occupancy` sweeps,
/// `WalkableMap` cells and `svet-audio` occlusion rays.
#[test]
fn sleeping_prop_blocks_sim_sweep_walkable_and_audio_occlusion() {
    let (table, stone) = solid_table();
    // Solid floor z < 8 (coarse cell z = 0 is solid floor; z = 1, 2, 3 are open air).
    let world = flat_floor_world(&table, stone, 8);
    let mut grid = CoarseGrid::build(&world);
    let mut walkable = WalkableMap::build(&grid, WalkableSettings::default());
    let prop_cell = CellCoord([4, 4, 1]); // voxels [32..40, 32..40, 8..16]
    assert!(
        walkable.is_walkable_cell(prop_cell),
        "cell above solid floor starts walkable"
    );

    // Spawn an 8^3 Prop crate occupying [32..40, 32..40, 8..16] and let it sleep.
    let crate_prefab = Arc::new(Prefab::new([8, 8, 8], vec![stone; 512], None));
    let mut bw = BodyWorld::new(SolverSettings::default());
    bw.spawn(
        BodyKind::Prop,
        crate_prefab,
        &world.materials(),
        Fixed3([36 * FIXED_ONE, 36 * FIXED_ONE, 12 * FIXED_ONE]),
        QUAT_Q30_IDENTITY,
    )
    .unwrap();
    for _ in 0..60 {
        bw.step(&world);
    }
    assert_eq!(bw.awake_count(), 0);
    let proxy = bw.prop_proxy();
    assert_eq!(proxy.len(), 1);

    // 1. WalkableMap cell flips to non-walkable once sleeping-Prop proxy cells are applied.
    let changes = grid.set_proxy_cells(&proxy.coarse_cells());
    assert!(!changes.is_empty(), "proxy cells should update CoarseGrid");
    walkable.update(&grid, &changes);
    assert!(
        !walkable.is_walkable_cell(prop_cell),
        "sleeping Prop must block WalkableMap cell"
    );

    // 2. svet-sim Occupancy sweep stops against the sleeping Prop (whereas bare world sweep passes).
    let walker = Body {
        foot: Fixed3([28 * FIXED_ONE, 36 * FIXED_ONE, 8 * FIXED_ONE]),
        radius: 2 * FIXED_ONE,
        height: 8 * FIXED_ONE,
    };
    let delta = Fixed3([16 * FIXED_ONE, 0, 0]);
    let bare = sweep(&world, &walker, delta);
    assert_eq!(bare.moved, delta);
    assert!(bare.contact.is_none());

    let blocked = sweep_with_occupancy(&world, &proxy, &walker, delta);
    assert!(
        blocked.contact.is_some() && blocked.moved.0[0] < 3 * FIXED_ONE,
        "sleeping Prop must block Occupancy sweep: {blocked:?}"
    );

    // 3. svet-audio occlusion ray is attenuated by the sleeping Prop (whereas bare ray is open).
    // Place listener and source at z = 13.5 so all 7 side probes (+-0.5 m = +-5 voxels) clear
    // the solid floor at z < 8 while the direct ray crosses the 8-voxel Prop at z in [8, 16].
    let listener = [28.0, 36.0, 13.5];
    let source = [44.0, 36.0, 13.5];
    let open_occ = occlusion(&world, &table, listener, source);
    assert!(open_occ.gain > 0.99 && open_occ.thickness_m == 0.0);

    let prop_occ = occlusion_with(&world, &table, listener, source, &mut |o, d, t, out| {
        proxy.trace_runs(o, d, t, out);
    });
    assert!(
        prop_occ.gain < 0.35 && prop_occ.thickness_m > 0.5,
        "sleeping Prop must occlude audio ray: {prop_occ:?}"
    );
}

fn setup_mixed_narrowphase_scene() -> (World, BodyWorld) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2200,
        friction: 170,
        restitution: 18,
        compressive_strength: 16_000,
        tensile_strength: 16_000,
        ..Material::named("stone")
    });
    let tile = table.push(Material {
        density: 2000,
        friction: 150,
        restitution: 22,
        compressive_strength: 16_000,
        tensile_strength: 16_000,
        ..Material::named("tile")
    });

    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 {
                if x < 32 && (x + y) % 2 == 0 {
                    tile
                } else {
                    stone
                }
            } else if z == 8 && (14..22).contains(&x) && (18..34).contains(&y) {
                tile
            } else {
                AIR
            }
        }),
        &table,
    );

    let l_beam = Arc::new(Prefab::from_fn([12, 12, 4], |[x, y, _z]| {
        Some(if x < 5 || y < 5 { stone } else { AIR })
    }));
    let u_frame = Arc::new(Prefab::from_fn([16, 12, 4], |[x, y, _z]| {
        Some(if !(4..12).contains(&x) || y < 4 {
            stone
        } else {
            AIR
        })
    }));
    let t_beam = Arc::new(Prefab::from_fn([14, 12, 4], |[x, y, _z]| {
        Some(if y < 4 || (5..9).contains(&x) {
            tile
        } else {
            AIR
        })
    }));
    let chip_6 = Arc::new(Prefab::new([6, 6, 6], vec![stone; 216], None));
    let chip_8x4 = Arc::new(Prefab::new([8, 6, 4], vec![tile; 192], None));
    let wide_slab = Arc::new(Prefab::new([14, 14, 4], vec![stone; 14 * 14 * 4], None));

    let mut base = BodyWorld::new(SolverSettings {
        sleep_ticks: 60,
        ..SolverSettings::default()
    });
    let mats = world.materials();
    let tilt_x = quat_q30_from_axis_angle([1, 0, 0], 1800);
    let tilt_y = quat_q30_from_axis_angle([0, 1, 0], -2100);
    let spawns = [
        (
            1,
            BodyKind::Prop,
            &u_frame,
            [22, 26, 10],
            -2,
            tilt_x,
            [10, -6, -4],
        ),
        (
            2,
            BodyKind::Prop,
            &l_beam,
            [24, 25, 14],
            -4,
            tilt_y,
            [-8, 6, -4],
        ),
        (
            3,
            BodyKind::Prop,
            &t_beam,
            [24, 26, 18],
            -6,
            QUAT_Q30_IDENTITY,
            [6, 4, -4],
        ),
        (
            4,
            BodyKind::Debris,
            &chip_6,
            [29, 26, 13],
            -3,
            tilt_x,
            [-12, 5, -4],
        ),
        (
            5,
            BodyKind::Prop,
            &wide_slab,
            [46, 26, 10],
            -2,
            QUAT_Q30_IDENTITY,
            [8, -4, -4],
        ),
        (
            6,
            BodyKind::Debris,
            &chip_6,
            [45, 26, 15],
            -4,
            tilt_y,
            [-6, 8, -4],
        ),
        (
            7,
            BodyKind::Debris,
            &chip_8x4,
            [46, 26, 20],
            -6,
            tilt_x,
            [5, -7, -4],
        ),
        (
            8,
            BodyKind::Debris,
            &chip_8x4,
            [51, 26, 14],
            -3,
            QUAT_Q30_IDENTITY,
            [-10, 4, -4],
        ),
    ];
    for (id, kind, p, [x, y, z], dz, rot, vel) in spawns {
        let pos = Fixed3([x * FIXED_ONE, y * FIXED_ONE, z * FIXED_ONE + dz]);
        assert!(base.spawn_with_id(
            svet_physics::BodyId(id),
            kind,
            Arc::clone(p),
            &mats,
            (pos, rot),
            (Fixed3(vel), [0; 3]),
        ));
    }
    drop(mats);
    (world, base)
}

/// Plan 0219 Phase 1 done-when: stepping a mixed cluster of multi-box compound `Prop`s (L-beam,
/// U-frame, T-beam) and 1-box `Debris` / `Prop` blocks over `Brick::Uniform` + `Brick::Full`
/// terrain produces bit-identical `Manifold` contact points, penetrations and warm-started
/// normal/tangent impulses against both cold per-tick scratch and the forced multi-box compound
/// narrowphase path, while keeping every `PhysicsScratch` vector capacity constant (`0` growth)
/// after tick 1.
#[test]
fn mixed_compound_props_and_single_box_debris_match_general_narrowphase_with_zero_scratch_growth() {
    let (world, base) = setup_mixed_narrowphase_scene();

    // Verify mix of multi-box Props and 1-box Debris/Props.
    assert!(base.get(svet_physics::BodyId(1)).unwrap().boxes.len() >= 3);
    assert!(base.get(svet_physics::BodyId(2)).unwrap().boxes.len() >= 2);
    assert!(base.get(svet_physics::BodyId(3)).unwrap().boxes.len() >= 2);
    assert_eq!(base.get(svet_physics::BodyId(4)).unwrap().boxes.len(), 1);
    assert_eq!(base.get(svet_physics::BodyId(5)).unwrap().boxes.len(), 1);
    assert_eq!(base.get(svet_physics::BodyId(6)).unwrap().boxes.len(), 1);

    let mut bw_fast_warm = base.clone();
    let mut bw_fast_cold = base.clone();
    let mut bw_compound_cold = base;
    bw_compound_cold.set_force_compound_narrowphase(true);

    // Tick 1: warm up PhysicsScratch on the fully engaged mixed cluster.
    bw_fast_cold.reset_physics_scratch();
    bw_compound_cold.reset_physics_scratch();
    let stats_1 = bw_fast_warm.step(&world);
    assert_eq!(stats_1, bw_fast_cold.step(&world));
    assert_eq!(stats_1, bw_compound_cold.step(&world));
    assert_eq!(stats_1.active_bodies, 8);
    assert!(
        bw_fast_warm.manifolds().len() >= 8,
        "tick 1 must engage world, 1-box and compound manifolds, got {}",
        bw_fast_warm.manifolds().len()
    );
    assert_eq!(bw_fast_warm.manifolds(), bw_fast_cold.manifolds());
    assert_eq!(bw_fast_warm.manifolds(), bw_compound_cold.manifolds());
    assert_eq!(bw_fast_warm.bodies(), bw_compound_cold.bodies());

    let caps_tick_1 = bw_fast_warm.physics_scratch_capacities();
    let bytes_tick_1 = bw_fast_warm.physics_scratch_bytes();
    assert!(
        bytes_tick_1 > 0 && bytes_tick_1 < 256 * 1024,
        "expected bounded warm PhysicsScratch (< 256 KiB), got {bytes_tick_1} B"
    );

    let mut saw_debris_warm_impulse = false;
    let mut saw_compound_warm_impulse = false;
    let mut saw_tangent_impulse = false;

    for tick in 2..=40u32 {
        bw_fast_cold.reset_physics_scratch();
        bw_compound_cold.reset_physics_scratch();

        let s_warm = bw_fast_warm.step(&world);
        let s_cold = bw_fast_cold.step(&world);
        let s_comp = bw_compound_cold.step(&world);

        assert_eq!(s_warm, s_cold, "SolverStats diverged at tick {tick}");
        assert_eq!(
            s_warm, s_comp,
            "1-box fast path stats diverged at tick {tick}"
        );
        assert_eq!(
            bw_fast_warm.manifolds(),
            bw_fast_cold.manifolds(),
            "warm PhysicsScratch manifolds diverged from fresh scratch at tick {tick}"
        );
        assert_eq!(
            bw_fast_warm.manifolds(),
            bw_compound_cold.manifolds(),
            "1-box fast path manifolds diverged from compound narrowphase at tick {tick}"
        );
        assert_eq!(
            bw_fast_warm.bodies(),
            bw_compound_cold.bodies(),
            "poses/velocities diverged at tick {tick}"
        );
        assert_eq!(
            bw_fast_warm.state_hash(),
            bw_compound_cold.state_hash(),
            "state_hash diverged at tick {tick}"
        );
        assert_eq!(
            bw_fast_warm.physics_scratch_capacities(),
            caps_tick_1,
            "PhysicsScratch grew capacity after tick 1 at tick {tick}: {:?} vs {:?}",
            bw_fast_warm.physics_scratch_capacities(),
            caps_tick_1
        );
        assert_eq!(bw_fast_warm.physics_scratch_bytes(), bytes_tick_1);

        for m in bw_fast_warm.manifolds() {
            for p in m.active_points() {
                if p.normal_impulse > 0 {
                    if m.body_b.0 >= 4 {
                        saw_debris_warm_impulse = true;
                    } else {
                        saw_compound_warm_impulse = true;
                    }
                }
                if p.tangent_impulse != [0, 0] {
                    saw_tangent_impulse = true;
                }
            }
        }
    }

    assert!(
        saw_debris_warm_impulse && saw_compound_warm_impulse && saw_tangent_impulse,
        "expected warm normal + tangent impulses across both 1-box Debris and compound Props"
    );
}
