//! Series-compliance inelastic restitution, Hertzian compressive-yield bounce clamping, and
//! striker-vs-target `hardness`-gated impact indentation (ADR-0144, Plan 0205 Phase 2).

use std::sync::Arc;

use svet_physics::{BodyKind, BodyWorld, QUAT_Q30_IDENTITY, SolverSettings};
use svet_world::{
    AIR, ChunkExtent, Dynamics, EditOp, FIXED_ONE, Fixed3, Material, MaterialFlags, MaterialId,
    MaterialTable, Mode, Prefab, UniformSource, World, WorldWriter,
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
