//! Series-compliance inelastic restitution, Hertzian compressive-yield bounce clamping, and
//! striker-vs-target `hardness`-gated impact indentation (ADR-0144, Plan 0205 Phase 2).

use std::sync::Arc;

use svet_physics::{
    BodyId, BodyKind, BodyWorld, QUAT_Q30_IDENTITY, SolverSettings, quat_q30_from_axis_angle,
};
use svet_world::{
    AIR, ChunkExtent, Dynamics, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialFlags,
    MaterialId, MaterialTable, Mode, Prefab, UniformSource, VoxelCoord, World, WorldWriter,
};

struct ConstitutiveMats {
    table: MaterialTable,
    bedrock: MaterialId,
    earth: MaterialId,
    ashlar: MaterialId,
    limestone: MaterialId,
    oak: MaterialId,
    elastic_ball: MaterialId,
    iron_striker: MaterialId,
    earth_clod: MaterialId,
}

fn mats() -> ConstitutiveMats {
    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3_000,
        hardness: 1_200,
        friction: 180,
        restitution: 8,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let earth = table.push(Material {
        density: 1_650,
        hardness: 45,
        friction: 205,
        restitution: 0,
        compressive_strength: 450,
        tensile_strength: 50,
        ..Material::named("packed earth")
    });
    let ashlar = table.push(Material {
        density: 2_450,
        hardness: 600,
        friction: 170,
        restitution: 8,
        compressive_strength: 2_600,
        tensile_strength: 190,
        ..Material::named("ashlar")
    });
    let limestone = table.push(Material {
        density: 2_250,
        hardness: 520,
        friction: 165,
        restitution: 8,
        compressive_strength: 1_100,
        tensile_strength: 120,
        ..Material::named("limestone")
    });
    let oak = table.push(Material {
        density: 720,
        hardness: 210,
        friction: 150,
        restitution: 24,
        compressive_strength: 1_300,
        tensile_strength: 1_800,
        ..Material::named("oak")
    });
    let elastic_ball = table.push(Material {
        density: 1_000,
        hardness: 40,
        friction: 160,
        restitution: 210,
        compressive_strength: 1_000,
        tensile_strength: 1_000,
        ..Material::named("elastic rubber")
    });
    let iron_striker = table.push(Material {
        density: 7_500,
        hardness: 1_100,
        friction: 160,
        restitution: 12,
        compressive_strength: 6_500,
        tensile_strength: 4_500,
        ..Material::named("wrought iron")
    });
    // Equal-mass soft earth clod matching the 8^3 iron striker mass via a larger 14x14x10 block
    // or matched density so impact momentum is identical while hardness stays soft (45).
    let earth_clod = table.push(Material {
        density: 7_500,
        hardness: 45,
        friction: 200,
        restitution: 0,
        compressive_strength: 2_600,
        tensile_strength: 2_600,
        ..Material::named("dense soft clod")
    });
    ConstitutiveMats {
        table,
        bedrock,
        earth,
        ashlar,
        limestone,
        oak,
        elastic_ball,
        iron_striker,
        earth_clod,
    }
}

fn box_op(lo: [i32; 3], hi: [i32; 3], mode: Mode) -> EditOp {
    EditOp::box_(
        Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
        mode,
    )
}

fn floor_arena(m: &ConstitutiveMats, floor_mat: MaterialId, floor_top: i32) -> WorldWriter {
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 3]);
    let (mut writer, _) = World::generate(extent, &UniformSource(AIR), &m.table).into_writer();
    writer
        .apply(&box_op([0, 0, 0], [64, 64, 4], Mode::Fill(m.bedrock)))
        .unwrap();
    writer
        .apply(&box_op(
            [0, 0, 4],
            [64, 64, floor_top],
            Mode::Fill(floor_mat),
        ))
        .unwrap();
    writer
}

fn cube_prefab(edge: u32, mat: MaterialId) -> Arc<Prefab> {
    Arc::new(Prefab::from_fn([edge, edge, edge], |_| Some(mat)))
}

fn sphere_prefab(diam: u32, mat: MaterialId) -> Arc<Prefab> {
    let c = diam as i32;
    let r2 = c * c;
    Arc::new(Prefab::from_fn([diam, diam, diam], |[x, y, z]| {
        let dx = 2 * x as i32 + 1 - c;
        let dy = 2 * y as i32 + 1 - c;
        let dz = 2 * z as i32 + 1 - c;
        (dx * dx + dy * dy + dz * dz <= r2).then_some(mat)
    }))
}

struct DropTrace {
    impact_tick: Option<u32>,
    sleep_tick: Option<u32>,
    max_post_impact_vz: i64,
    max_rebound_height_fixed: i64,
}

fn trace_drop(
    writer: &mut WorldWriter,
    m: &ConstitutiveMats,
    kind: BodyKind,
    prefab: Arc<Prefab>,
    floor_top: i32,
    drop_voxels: i32,
    max_ticks: u32,
) -> DropTrace {
    let mut bw = BodyWorld::new(SolverSettings::default());
    let half_z = i64::from(prefab.size()[2]) * FIXED_ONE / 2;
    let rest_com_z = i64::from(floor_top) * FIXED_ONE + half_z;
    let start_z = rest_com_z + i64::from(drop_voxels) * FIXED_ONE;
    let id = bw
        .spawn(
            kind,
            prefab,
            &m.table,
            Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, start_z]),
            QUAT_Q30_IDENTITY,
        )
        .expect("body spawns");

    let mut impact_tick = None;
    let mut sleep_tick = None;
    let mut max_post_impact_vz = i64::MIN;
    let mut max_z_after_impact = i64::MIN;
    let mut prev_vz = 0i64;

    for tick in 0..max_ticks {
        bw.body_step(writer, 1).unwrap();
        let Some(b) = bw.get(id) else {
            break;
        };
        let vz = b.lin_vel.0[2];
        if impact_tick.is_none() && vz > prev_vz {
            impact_tick = Some(tick);
        }
        if impact_tick.is_some() {
            max_post_impact_vz = max_post_impact_vz.max(vz);
            max_z_after_impact = max_z_after_impact.max(b.pos.0[2]);
            if b.sleeping && sleep_tick.is_none() {
                sleep_tick = Some(tick);
                break;
            }
        }
        prev_vz = vz;
    }

    DropTrace {
        impact_tick,
        sleep_tick,
        max_post_impact_vz,
        max_rebound_height_fixed: (max_z_after_impact - rest_com_z).max(0),
    }
}

#[test]
fn ashlar_drops_dead_on_earth_and_yielding_masonry_while_elastic_rebounds_and_oak_clatters() {
    let m = mats();
    let floor_top = 12;
    let drop_voxels = 50; // 5.0 m

    // 1a. Ashlar block (hardness = 600, restitution = 8) onto packed earth (H = 45, e = 0):
    // 0 upward rebound and sleeping within 12 ticks of impact.
    let mut earth_writer = floor_arena(&m, m.earth, floor_top);
    let earth_trace = trace_drop(
        &mut earth_writer,
        &m,
        BodyKind::Debris,
        cube_prefab(6, m.ashlar),
        floor_top,
        drop_voxels,
        140,
    );
    let imp = earth_trace.impact_tick.expect("ashlar hits packed earth");
    let slp = earth_trace.sleep_tick.expect("ashlar sleeps on earth");
    assert!(
        earth_trace.max_post_impact_vz <= 0,
        "ashlar on packed earth must produce 0 upward rebound (max_vz={})",
        earth_trace.max_post_impact_vz
    );
    assert!(
        slp - imp <= 12,
        "ashlar on packed earth must sleep within 12 ticks of impact (delta={})",
        slp - imp
    );

    // 1b. Ashlar block onto yielding masonry floor (H = 600, e = 8, sigma_c = 2600):
    // Hertzian compressive-yield clamp zeroes restitution -> 0 upward rebound, sleeps <= 12 ticks.
    let mut stone_writer = floor_arena(&m, m.ashlar, floor_top);
    let stone_trace = trace_drop(
        &mut stone_writer,
        &m,
        BodyKind::Debris,
        cube_prefab(6, m.ashlar),
        floor_top,
        drop_voxels,
        140,
    );
    let s_imp = stone_trace.impact_tick.expect("ashlar hits ashlar floor");
    let s_slp = stone_trace
        .sleep_tick
        .expect("ashlar sleeps on yielding masonry");
    assert!(
        stone_trace.max_post_impact_vz <= 0,
        "ashlar on yielding masonry must produce 0 upward rebound (max_vz={})",
        stone_trace.max_post_impact_vz
    );
    assert!(
        s_slp - s_imp <= 12,
        "ashlar on yielding masonry must sleep within 12 ticks of impact (delta={})",
        s_slp - s_imp
    );

    // 2. Soft elastic sphere (H = 40, e = 210) dropped 5 m onto the same ashlar floor:
    // series hardness compliance routes deformation into the soft sphere -> rebounds >= 55% height.
    let mut ball_writer = floor_arena(&m, m.ashlar, floor_top);
    let ball_trace = trace_drop(
        &mut ball_writer,
        &m,
        BodyKind::Prop,
        sphere_prefab(8, m.elastic_ball),
        floor_top,
        drop_voxels,
        180,
    );
    let drop_fixed = i64::from(drop_voxels) * FIXED_ONE;
    assert!(
        ball_trace.max_rebound_height_fixed * 100 >= drop_fixed * 55,
        "soft elastic sphere must rebound >= 55% of drop height (rebound={} / drop={})",
        ball_trace.max_rebound_height_fixed,
        drop_fixed
    );

    // 3. Small oak prop (H = 210, e = 24) dropped 5 m onto the same ashlar floor:
    // clatters once (< 10% drop height) before sleeping.
    let mut oak_writer = floor_arena(&m, m.ashlar, floor_top);
    let oak_trace = trace_drop(
        &mut oak_writer,
        &m,
        BodyKind::Prop,
        cube_prefab(4, m.oak),
        floor_top,
        drop_voxels,
        160,
    );
    assert!(
        oak_trace.sleep_tick.is_some(),
        "small oak prop must settle and sleep"
    );
    assert!(
        oak_trace.max_post_impact_vz > 0,
        "small oak prop should clatter once off rigid ashlar (max_vz={})",
        oak_trace.max_post_impact_vz
    );
    assert!(
        oak_trace.max_rebound_height_fixed * 100 < drop_fixed * 10,
        "small oak prop clatter must stay < 10% drop height (rebound={} / drop={})",
        oak_trace.max_rebound_height_fixed,
        drop_fixed
    );
}

#[test]
fn hardness_gates_impact_indentation_between_hard_striker_and_soft_earth_clod() {
    let m = mats();
    let floor_top = 16;
    let drop_voxels = 100; // 10.0 m

    // 1. Iron striker (hardness = 1100 >= 950) dropped 10 m onto limestone (hardness = 520 <= 550)
    // and oak (hardness = 210 <= 550) carves an impact crater in both.
    for (target_mat, label) in [(m.limestone, "limestone"), (m.oak, "wood")] {
        let mut writer = floor_arena(&m, target_mat, floor_top);
        let before = writer
            .world()
            .count_in_box([0, 0, 4], [63, 63, floor_top - 1])
            .unwrap()
            .into_iter()
            .find(|&(id, _)| id == target_mat)
            .map_or(0, |(_, n)| n as u32);
        let mut bw = BodyWorld::new(SolverSettings::default());
        let striker = cube_prefab(10, m.iron_striker);
        bw.spawn(
            BodyKind::Debris,
            striker,
            &m.table,
            Fixed3([
                32 * FIXED_ONE,
                32 * FIXED_ONE,
                i64::from(floor_top + drop_voxels + 5) * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();

        let mut crushed_total = 0u32;
        for _ in 0..120 {
            let step = bw.body_step(&mut writer, 1).unwrap();
            for &(mat, n) in &step.crushed {
                if mat == target_mat {
                    crushed_total += n;
                }
            }
        }
        let after = writer
            .world()
            .count_in_box([0, 0, 4], [63, 63, floor_top - 1])
            .unwrap()
            .into_iter()
            .find(|&(id, _)| id == target_mat)
            .map_or(0, |(_, n)| n as u32);
        assert!(
            crushed_total >= 32,
            "hard iron striker dropped 10 m onto {label} must carve an impact crater (crushed={crushed_total})"
        );
        assert_eq!(
            before - after,
            crushed_total,
            "crushed {label} voxels must match world removal"
        );
    }

    // 2. Equal-mass soft earth clod (hardness = 45) dropped 10 m onto ashlar (hardness = 600):
    // hardness gate forbids a soft striker from gouging hard ashlar -> 0 ashlar voxels carved.
    let mut ashlar_writer = floor_arena(&m, m.ashlar, floor_top);
    let hash_before = ashlar_writer.world().voxel_hash();
    let mut bw = BodyWorld::new(SolverSettings::default());
    let clod = cube_prefab(10, m.earth_clod);
    bw.spawn(
        BodyKind::Debris,
        clod,
        &m.table,
        Fixed3([
            32 * FIXED_ONE,
            32 * FIXED_ONE,
            i64::from(floor_top + drop_voxels + 5) * FIXED_ONE,
        ]),
        QUAT_Q30_IDENTITY,
    )
    .unwrap();
    for _ in 0..120 {
        let step = bw.body_step(&mut ashlar_writer, 1).unwrap();
        assert!(
            step.crushed.is_empty(),
            "soft earth clod (H=45) must carve 0 ashlar (H=600) voxels, got {:?}",
            step.crushed
        );
    }
    assert_eq!(
        ashlar_writer.world().voxel_hash(),
        hash_before,
        "ashlar floor must remain completely untouched by equal-mass soft earth clod"
    );
}

fn build_512_sleeping_props_and_four_stack() -> (World, BodyWorld, [BodyId; 4], Arc<Prefab>) {
    let m = mats();
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [29, 3, 1]),
        &FnSource(move |[_x, _y, z]: [i32; 3]| if z < 8 { m.bedrock } else { AIR }),
        &m.table,
    );
    let prop_4 = Arc::new(Prefab::new([4, 4, 4], vec![m.ashlar; 64], None));
    let stack_6 = Arc::new(Prefab::new([6, 6, 6], vec![m.oak; 216], None));

    let mut bw = BodyWorld::new(SolverSettings {
        sleep_ticks: 6,
        ..SolverSettings::default()
    });
    // Spawn 512 non-overlapping sleeping Props across 256 X columns x 2 Y rows.
    for k in 0..512i64 {
        let col = k / 2;
        let row = k % 2;
        let x = (12 + col * 7) * FIXED_ONE;
        let y = (20 + row * 120) * FIXED_ONE;
        bw.spawn(
            BodyKind::Prop,
            Arc::clone(&prop_4),
            &m.table,
            Fixed3([x, y, 10 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .expect("prop spawns");
    }
    // Spawn a 4-body vertical sleeping stack at (x = 640, y = 80).
    let mut stack_ids = [BodyId(0); 4];
    for (layer, slot) in stack_ids.iter_mut().enumerate() {
        let z = (11 + (layer as i64) * 6) * FIXED_ONE + (layer as i64 + 1) * 2;
        *slot = bw
            .spawn(
                BodyKind::Prop,
                Arc::clone(&stack_6),
                &m.table,
                Fixed3([640 * FIXED_ONE, 80 * FIXED_ONE, z]),
                QUAT_Q30_IDENTITY,
            )
            .expect("stack body spawns");
    }
    for _ in 0..80 {
        bw.step(&world);
        if bw.awake_count() == 0 {
            break;
        }
    }
    assert_eq!(bw.bodies().len(), 516);
    assert_eq!(bw.awake_count(), 0, "all 516 bodies must settle to sleep");
    (world, bw, stack_ids, stack_6)
}

/// Plan 0219 Phase 2 done-when (a): waking a 4-body stack inside a `BodyWorld` containing `512`
/// non-overlapping sleeping props inspects `< 32` sleeping X-interval candidates (vs `2,064`
/// full-scan checks) across `wake_body`, `wake_region`, and contact-triggered wake, waking the
/// exact 4-body transitive island while leaving all 512 non-overlapping props asleep.
#[test]
fn waking_four_body_stack_amid_512_sleeping_props_inspects_under_32_candidates() {
    let (world, base, stack_ids, stack_6) = build_512_sleeping_props_and_four_stack();

    // 1. Direct bottom-body wake (`wake_body`).
    let mut bw_direct = base.clone();
    bw_direct.wake_body(stack_ids[0]);
    let cands_body = bw_direct.last_wake_candidates_inspected();
    assert!(
        cands_body > 0 && cands_body < 32,
        "wake_body must inspect < 32 sleep_x candidates (vs 2,064 full scan), got {cands_body}"
    );
    let awake_direct: Vec<BodyId> = bw_direct
        .bodies()
        .iter()
        .filter(|b| !b.sleeping)
        .map(|b| b.id)
        .collect();
    assert_eq!(awake_direct, stack_ids);

    // 2. Floor edit-box wake (`wake_region`).
    let mut bw_region = base.clone();
    bw_region.wake_region(VoxelCoord([637, 77, 6]), VoxelCoord([642, 82, 7]));
    let cands_region = bw_region.last_wake_candidates_inspected();
    assert!(
        cands_region > 0 && cands_region < 32,
        "wake_region must inspect < 32 sleep_x candidates (vs 2,064 full scan), got {cands_region}"
    );
    let awake_region: Vec<BodyId> = bw_region
        .bodies()
        .iter()
        .filter(|b| !b.sleeping)
        .map(|b| b.id)
        .collect();
    assert_eq!(awake_region, stack_ids);

    // 3. Falling striker hitting the top of the 4-body stack during `step`.
    let mut bw_hit = base;
    let striker = bw_hit
        .spawn_with_id(
            BodyId(900),
            BodyKind::Debris,
            stack_6,
            &world.materials(),
            (
                Fixed3([640 * FIXED_ONE, 80 * FIXED_ONE, 36 * FIXED_ONE]),
                quat_q30_from_axis_angle([0, 1, 0], 1400),
            ),
            (Fixed3([0, 0, -48]), [0; 3]),
        )
        .then_some(BodyId(900))
        .unwrap();
    let mut woke_on_impact = false;
    for _ in 0..12 {
        bw_hit.step(&world);
        if bw_hit.awake_count() == 5 {
            woke_on_impact = true;
            let cands_hit = bw_hit.last_wake_candidates_inspected();
            assert!(
                cands_hit > 0 && cands_hit < 32,
                "contact wake must inspect < 32 sleep_x candidates, got {cands_hit}"
            );
            break;
        }
    }
    assert!(woke_on_impact, "striker must wake the entire 4-body stack");
    let mut expected = stack_ids.to_vec();
    expected.push(striker);
    let awake_hit: Vec<BodyId> = bw_hit
        .bodies()
        .iter()
        .filter(|b| !b.sleeping)
        .map(|b| b.id)
        .collect();
    assert_eq!(awake_hit, expected);
}

/// Plan 0219 Phase 2 done-when (b): incremental woken-pair manifold generation produces the
/// exact same sorted `manifolds` slice (to the `Fixed3` unit and `BodyId` order) and body state
/// as a full `bp_pairs` rebuild across staggered multi-stack wake events amid 512 sleeping props.
#[test]
fn incremental_woken_pair_manifolds_match_full_bp_pairs_rebuild_to_the_bit() {
    let (world, mut base, _stack_ids, stack_6) = build_512_sleeping_props_and_four_stack();
    let mats = world.materials();
    let oak = mats.rows().iter().position(|r| r.name == "oak").unwrap() as u16;
    let l_beam = Arc::new(Prefab::from_fn([10, 10, 4], |[x, y, _z]| {
        Some(if x < 4 || y < 4 { oak } else { AIR })
    }));

    // Add a second sleeping 3-body compound L-beam + crate stack at (x = 664, y = 80).
    for k in 0..3i64 {
        let p = if k == 1 {
            Arc::clone(&l_beam)
        } else {
            Arc::clone(&stack_6)
        };
        base.spawn(
            BodyKind::Prop,
            p,
            &mats,
            Fixed3([
                664 * FIXED_ONE,
                80 * FIXED_ONE,
                (11 + k * 6) * FIXED_ONE + 2,
            ]),
            QUAT_Q30_IDENTITY,
        )
        .unwrap();
    }
    drop(mats);
    for _ in 0..80 {
        base.step(&world);
        if base.awake_count() == 0 {
            break;
        }
    }
    assert_eq!(base.awake_count(), 0);

    // Spawn 2 already-colliding awake floor bodies plus 2 staggered strikers hitting the 2 stacks.
    let mats = world.materials();
    let tilt = quat_q30_from_axis_angle([1, 0, 0], 1900);
    for (id, pos, vel) in [
        (
            910,
            Fixed3([620 * FIXED_ONE, 80 * FIXED_ONE, 11 * FIXED_ONE]),
            Fixed3([14, 0, -4]),
        ),
        (
            911,
            Fixed3([626 * FIXED_ONE, 80 * FIXED_ONE, 11 * FIXED_ONE]),
            Fixed3([-10, 6, -4]),
        ),
        (
            912,
            Fixed3([640 * FIXED_ONE, 80 * FIXED_ONE, 37 * FIXED_ONE]),
            Fixed3([4, -3, -36]),
        ),
        (
            913,
            Fixed3([664 * FIXED_ONE, 80 * FIXED_ONE, 40 * FIXED_ONE]),
            Fixed3([-5, 4, -18]),
        ),
    ] {
        assert!(base.spawn_with_id(
            BodyId(id),
            BodyKind::Debris,
            Arc::clone(&stack_6),
            &mats,
            (pos, tilt),
            (vel, [0; 3]),
        ));
    }
    drop(mats);

    let mut bw_inc = base.clone();
    let mut bw_full = base;
    bw_full.set_force_full_wake_manifold_rebuild(true);

    let mut wake_transitions = 0usize;
    let mut prev_awake = bw_inc.awake_count();
    for tick in 1..=48u32 {
        let s_inc = bw_inc.step(&world);
        let s_full = bw_full.step(&world);
        if bw_inc.awake_count() > prev_awake {
            wake_transitions += 1;
        }
        prev_awake = bw_inc.awake_count();

        assert_eq!(s_inc, s_full, "SolverStats diverged at tick {tick}");
        assert_eq!(
            bw_inc.manifolds(),
            bw_full.manifolds(),
            "incremental woken-pair manifolds diverged from full bp_pairs rebuild at tick {tick}"
        );
        assert_eq!(
            bw_inc.bodies(),
            bw_full.bodies(),
            "bodies diverged at tick {tick}"
        );
        assert_eq!(
            bw_inc.state_hash(),
            bw_full.state_hash(),
            "state_hash diverged at tick {tick}"
        );
    }
    assert!(
        wake_transitions >= 2,
        "expected >= 2 distinct stack wake events, got {wake_transitions}"
    );
}
