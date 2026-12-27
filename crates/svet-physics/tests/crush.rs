//! Momentum-conserving `RigidBody`-into-world impact crushing (ADR-0139, Plan 0197 Phase 2).

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_physics::{BodyId, BodyKind, BodyWorld, QUAT_Q30_IDENTITY, SolverSettings};
use svet_world::{
    AIR, ChunkExtent, Dynamics, EditOp, FIXED_ONE, Fixed3, Material, MaterialFlags, MaterialId,
    MaterialTable, Mode, Prefab, UniformSource, World, WorldWriter,
};

struct Mats {
    table: MaterialTable,
    bedrock: MaterialId,
    tower_stone: MaterialId,
    foundation_stone: MaterialId,
    roof_wood: MaterialId,
    weak_bridge: MaterialId,
}

fn crush_materials() -> Mats {
    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3_000,
        strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let tower_stone = table.push(Material {
        density: 2_600,
        friction: 170,
        restitution: 20,
        strength: 1_800,
        ..Material::named("tower stone")
    });
    let foundation_stone = table.push(Material {
        density: 2_600,
        friction: 170,
        restitution: 20,
        strength: 2_600,
        ..Material::named("foundation stone")
    });
    let roof_wood = table.push(Material {
        density: 650,
        friction: 150,
        restitution: 25,
        strength: 220,
        ..Material::named("roof wood")
    });
    let weak_bridge = table.push(Material {
        density: 1_400,
        friction: 160,
        restitution: 20,
        strength: 350,
        ..Material::named("weak bridge")
    });
    Mats {
        table,
        bedrock,
        tower_stone,
        foundation_stone,
        roof_wood,
        weak_bridge,
    }
}

fn box_op(lo: [i32; 3], hi: [i32; 3], mode: Mode) -> EditOp {
    EditOp::box_(
        Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
        mode,
    )
}

fn make_arena(mats: &Mats) -> WorldWriter {
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 3]);
    let (mut writer, _res) =
        World::generate(extent, &UniformSource(AIR), &mats.table).into_writer();
    // Indestructible bedrock floor z = 0..4.
    writer
        .apply(&box_op([0, 0, 0], [64, 64, 4], Mode::Fill(mats.bedrock)))
        .unwrap();
    writer
}

fn spawn_tower_block(bw: &mut BodyWorld, mats: &Mats, drop_above_z: i32) -> BodyId {
    let block = Arc::new(Prefab::from_fn([16, 16, 16], |_| Some(mats.tower_stone)));
    // Bottom face at `drop_above_z` -> COM at `drop_above_z + 8`.
    let pos = Fixed3([
        32 * FIXED_ONE,
        32 * FIXED_ONE,
        i64::from(drop_above_z + 8) * FIXED_ONE,
    ]);
    bw.spawn(BodyKind::Debris, block, &mats.table, pos, QUAT_Q30_IDENTITY)
        .expect("block spawns")
}

/// Drops a heavy `16^3` stone tower block (`density = 2600`, `strength = 1800`) `10 m` (`100`
/// voxels) onto a horizontal target layer at `z = target_z0..target_z1` and verifies plow-through,
/// retained downward speed `>= 55 %`, and `100 %` voxel conservation between `BodyStepResult` and
/// `drain_rubble_bursts`.
fn assert_smashes_through(
    mats: &Mats,
    target_mat: MaterialId,
    target_z0: i32,
    target_z1: i32,
    label: &str,
) {
    let mut writer = make_arena(mats);
    writer
        .apply(&box_op(
            [8, 8, target_z0],
            [56, 56, target_z1],
            Mode::Fill(target_mat),
        ))
        .unwrap();
    let roof_before: u32 = writer
        .world()
        .count_in_box([8, 8, target_z0], [55, 55, target_z1 - 1])
        .unwrap()
        .into_iter()
        .find(|&(m, _)| m == target_mat)
        .map_or(0, |(_, n)| n as u32);

    let mut bw = BodyWorld::new(SolverSettings::default());
    // 10 m = 100 voxels clear drop from block bottom to target top `target_z1`.
    let id = spawn_tower_block(&mut bw, mats, target_z1 + 100);

    let mut pre_impact_speed = 0i64;
    let mut post_clear_speed = 0i64;
    let mut total_crushed: BTreeMap<MaterialId, u32> = BTreeMap::new();
    let mut total_bursts: BTreeMap<MaterialId, u32> = BTreeMap::new();
    let mut crush_ticks = 0u32;
    let mut passed_below = false;

    for _tick in 0..115 {
        let vz_before = bw.get(id).map_or(0, |b| b.lin_vel.0[2]);
        let step = bw.body_step(&mut writer, 1).unwrap();
        let bursts = bw.drain_rubble_bursts();

        // Per-tick exact equality between `BodyStepResult::crushed` and `drain_rubble_bursts`.
        let mut tick_bursts: BTreeMap<MaterialId, u32> = BTreeMap::new();
        for b in &bursts {
            for &(m, n) in &b.counts {
                *tick_bursts.entry(m).or_insert(0) += n;
                *total_bursts.entry(m).or_insert(0) += n;
            }
        }
        let tick_bursts_vec: Vec<(MaterialId, u32)> = tick_bursts.into_iter().collect();
        assert_eq!(
            step.crushed, tick_bursts_vec,
            "{label}: BodyStepResult::crushed must equal drain_rubble_bursts counts"
        );

        if !step.crushed.is_empty() {
            if crush_ticks == 0 {
                pre_impact_speed = -vz_before;
            }
            crush_ticks += 1;
            assert!(
                !step.touched.is_empty(),
                "{label}: touched chunks populated"
            );
            assert!(step.aabb.is_some(), "{label}: aabb populated");
            for &(m, n) in &step.crushed {
                *total_crushed.entry(m).or_insert(0) += n;
            }
            let vz_after = bw.get(id).map_or(0, |b| b.lin_vel.0[2]);
            post_clear_speed = -vz_after;
        }

        if let Some(b) = bw.get(id)
            && b.pos.0[2] < i64::from(target_z0) * FIXED_ONE
        {
            passed_below = true;
            break;
        }
    }

    assert!(crush_ticks >= 1, "{label}: expected impact crush");
    assert!(
        passed_below,
        "{label}: heavy tower block must smash straight through the target (crush_ticks={crush_ticks}, pre={pre_impact_speed}, post={post_clear_speed}, final_z={:?}, final_vz={:?}, crushed={total_crushed:?})",
        bw.get(id).map(|b| b.pos.0[2] / FIXED_ONE),
        bw.get(id).map(|b| b.lin_vel.0[2]),
    );
    assert!(
        pre_impact_speed > 400,
        "{label}: pre_impact_speed={pre_impact_speed}"
    );
    assert!(
        post_clear_speed * 100 >= pre_impact_speed * 55,
        "{label}: must retain >= 55% downward speed (pre={pre_impact_speed}, post={post_clear_speed}, {:.1}%)",
        post_clear_speed as f64 * 100.0 / pre_impact_speed as f64
    );

    let roof_after: u32 = writer
        .world()
        .count_in_box([8, 8, target_z0], [55, 55, target_z1 - 1])
        .unwrap()
        .into_iter()
        .find(|&(m, _)| m == target_mat)
        .map_or(0, |(_, n)| n as u32);
    let removed_from_world = roof_before - roof_after;
    let reported_crushed = total_crushed.get(&target_mat).copied().unwrap_or(0);
    assert!(
        removed_from_world >= 256,
        "{label}: hole must span block footprint"
    );
    assert_eq!(
        reported_crushed, removed_from_world,
        "{label}: BodyStepResult::crushed must conserve 100% of removed voxels"
    );
    assert_eq!(
        total_bursts, total_crushed,
        "{label}: drain_rubble_bursts must conserve 100% of crushed voxels"
    );
}

#[test]
fn heavy_stone_tower_block_smashes_through_wooden_roof_and_weak_bridge_conserving_momentum() {
    let mats = crush_materials();
    // 2-voxel wooden roof (strength = 220) at z = 24..26.
    assert_smashes_through(&mats, mats.roof_wood, 24, 26, "2-voxel wooden roof");
    // 4-voxel weak lower bridge (strength = 350) at z = 24..28.
    assert_smashes_through(&mats, mats.weak_bridge, 24, 28, "4-voxel weak lower bridge");
}

#[test]
fn indestructible_bedrock_and_strong_foundation_stone_crush_zero_voxels() {
    let mats = crush_materials();

    // 1. Drop 10 m straight onto INDESTRUCTIBLE bedrock (z = 0..4) -> 0 crushed.
    let mut writer = make_arena(&mats);
    let hash_before = writer.world().voxel_hash();
    let mut bw = BodyWorld::new(SolverSettings::default());
    let _id = spawn_tower_block(&mut bw, &mats, 4 + 100);
    for _ in 0..105 {
        let step = bw.body_step(&mut writer, 1).unwrap();
        assert!(
            step.crushed.is_empty(),
            "INDESTRUCTIBLE bedrock must crush 0 voxels"
        );
        assert!(step.touched.is_empty());
        assert!(step.aabb.is_none());
    }
    assert_eq!(writer.world().voxel_hash(), hash_before);

    // 2. Drop 10 m onto thick strength = 2600 foundation stone (z = 4..16) -> 0 crushed.
    let mut writer = make_arena(&mats);
    writer
        .apply(&box_op(
            [8, 8, 4],
            [56, 56, 16],
            Mode::Fill(mats.foundation_stone),
        ))
        .unwrap();
    let hash_before = writer.world().voxel_hash();
    let mut bw = BodyWorld::new(SolverSettings::default());
    let _id = spawn_tower_block(&mut bw, &mats, 16 + 100);
    for _ in 0..105 {
        let step = bw.body_step(&mut writer, 1).unwrap();
        assert!(
            step.crushed.is_empty(),
            "thick strength=2600 foundation stone must crush 0 voxels"
        );
        assert!(step.touched.is_empty());
        assert!(step.aabb.is_none());
    }
    assert_eq!(writer.world().voxel_hash(), hash_before);
}

#[test]
fn partitioned_tree_sub_bodies_share_coherent_lateral_toppling_ang_vel() {
    use svet_world::{CellCoord, VoxelCoord};

    let mats = crush_materials();
    let mut writer = make_arena(&mats);
    // Trunk at x=24..40, y=24..40, z=8..56, left crown at x=8..24, z=48..80, right crown at
    // x=40..56, z=48..80.
    writer
        .apply(&box_op(
            [24, 24, 8],
            [40, 40, 56],
            Mode::Fill(mats.roof_wood),
        ))
        .unwrap();
    writer
        .apply(&box_op(
            [8, 24, 48],
            [24, 40, 80],
            Mode::Fill(mats.roof_wood),
        ))
        .unwrap();
    writer
        .apply(&box_op(
            [40, 24, 48],
            [56, 40, 80],
            Mode::Fill(mats.roof_wood),
        ))
        .unwrap();

    let mut bw = BodyWorld::new(SolverSettings::default());
    // Record the base felling cut at z = 4..8.
    bw.on_world_edit((VoxelCoord([24, 24, 4]), VoxelCoord([39, 39, 7])));

    let trunk_cells: Vec<CellCoord> = (3..5)
        .flat_map(|cx| (3..5).flat_map(move |cy| (1..7).map(move |cz| CellCoord([cx, cy, cz]))))
        .collect();
    let left_crown: Vec<CellCoord> = (1..3)
        .flat_map(|cx| (3..5).flat_map(move |cy| (6..10).map(move |cz| CellCoord([cx, cy, cz]))))
        .collect();
    let right_crown: Vec<CellCoord> = (5..7)
        .flat_map(|cx| (3..5).flat_map(move |cy| (6..10).map(move |cz| CellCoord([cx, cy, cz]))))
        .collect();

    let d_trunk = bw.detach(&mut writer, &trunk_cells, 0).unwrap();
    let d_left = bw.detach(&mut writer, &left_crown, 0).unwrap();
    let d_right = bw.detach(&mut writer, &right_crown, 0).unwrap();

    let b_trunk = bw.get(BodyId(d_trunk.body_id)).unwrap();
    let b_left = bw.get(BodyId(d_left.body_id)).unwrap();
    let b_right = bw.get(BodyId(d_right.body_id)).unwrap();

    // All three partitioned sub-bodies must receive identical non-zero lateral toppling `ang_vel`
    // and coherent horizontal velocity in the same direction (higher crown faster than trunk).
    assert_ne!(
        b_trunk.ang_vel, [0; 3],
        "felled trunk must topple laterally"
    );
    assert_eq!(b_left.ang_vel, b_trunk.ang_vel);
    assert_eq!(b_right.ang_vel, b_trunk.ang_vel);
    let h_dot_left = i128::from(b_left.lin_vel.0[0]) * i128::from(b_trunk.lin_vel.0[0])
        + i128::from(b_left.lin_vel.0[1]) * i128::from(b_trunk.lin_vel.0[1]);
    let h_dot_right = i128::from(b_right.lin_vel.0[0]) * i128::from(b_trunk.lin_vel.0[0])
        + i128::from(b_right.lin_vel.0[1]) * i128::from(b_trunk.lin_vel.0[1]);
    assert!(
        h_dot_left > 0 && h_dot_right > 0,
        "crown halves must sway in the same horizontal direction as the trunk: trunk={:?} left={:?} right={:?}",
        b_trunk.lin_vel,
        b_left.lin_vel,
        b_right.lin_vel
    );
}
