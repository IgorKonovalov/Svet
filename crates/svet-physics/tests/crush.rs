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
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let tower_stone = table.push(Material {
        density: 2_600,
        friction: 170,
        restitution: 20,
        compressive_strength: 1_800,
        tensile_strength: 180,
        ..Material::named("tower stone")
    });
    let foundation_stone = table.push(Material {
        density: 2_600,
        friction: 170,
        restitution: 20,
        compressive_strength: 2_600,
        tensile_strength: 190,
        ..Material::named("foundation stone")
    });
    let roof_wood = table.push(Material {
        density: 650,
        friction: 150,
        restitution: 25,
        compressive_strength: 220,
        tensile_strength: 300,
        ..Material::named("roof wood")
    });
    let weak_bridge = table.push(Material {
        density: 1_400,
        friction: 160,
        restitution: 20,
        compressive_strength: 350,
        tensile_strength: 120,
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

fn build_30m_tree_world() -> World {
    use svet_world::FnSource;

    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3_000,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let bark = table.push(Material {
        density: 650,
        friction: 160,
        restitution: 20,
        compressive_strength: 280,
        tensile_strength: 340,
        ..Material::named("bark")
    });
    let heartwood = table.push(Material {
        density: 780,
        friction: 160,
        restitution: 20,
        compressive_strength: 340,
        tensile_strength: 420,
        ..Material::named("heartwood")
    });
    let leaves = table.push(Material {
        density: 220,
        friction: 140,
        restitution: 15,
        compressive_strength: 80,
        tensile_strength: 60,
        ..Material::named("leaves")
    });
    let extent = ChunkExtent::new([0, 0, 0], [4, 4, 6]);
    World::generate_with_threads(
        extent,
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 {
                return bedrock;
            }
            let dx = x - 128;
            let dy = y - 128;
            let r2 = dx * dx + dy * dy;
            if (8..224).contains(&z) && r2 <= 36 {
                return if r2 >= 25 { bark } else { heartwood };
            }
            if ((196..204).contains(&z) && dy.abs() <= 3 && dx.abs() <= 56)
                || ((216..224).contains(&z) && dx.abs() <= 3 && dy.abs() <= 56)
                || ((224..308).contains(&z) && r2 <= 16)
            {
                return bark;
            }
            let outer_tufts = (200..216).contains(&z)
                && dy.abs() <= 8
                && ((58..74).contains(&x) || (182..198).contains(&x))
                && (x + y + z) % 2 == 0;
            let inner_canopy =
                (220..244).contains(&z) && dx.abs() <= 24 && dy.abs() <= 24 && (x + y + z) % 3 != 0;
            if outer_tufts || inner_canopy {
                return leaves;
            }
            AIR
        }),
        &table,
        1,
    )
}

/// Plan 0197 Phase 5: chopping a 2/3-diameter felling notch at the base of a 30 m (300-voxel tall,
/// 140-voxel crown wide) multi-bough wooden tree detaches the ENTIRE tree above the stump as ONE
/// single `BodyKind::Prop` rigid body pivoting about its stump fulcrum (`lin_vel = omega x (com -
/// hinge)`), leaves the rooted stump intact, leaves `0` floating boughs/leaves anywhere above the
/// cut (`z > z_hinge`), and rotates smoothly sideways over 60 ticks under gravity.
#[test]
fn felled_30m_multi_bough_tree_detaches_single_prop_pivots_on_stump_with_zero_floating_voxels() {
    use svet_world::{Anchors, CoarseGrid, StressSettings, find_overstressed};

    let world = build_30m_tree_world();

    let (mut writer, _res) = world.into_writer();
    let mut coarse = CoarseGrid::build(writer.world());
    let mut bw = BodyWorld::new(SolverSettings::default());

    // Carve a 2/3-diameter felling notch on the -X side at z = 12..14 (`x = 120..130`), leaving
    // a thin wood hinge at `x = 131..134, z = 13` inside brick `cz = 1` (`z = 8..16`).
    let notch = box_op([120, 120, 12], [131, 136, 15], Mode::Carve);
    let notch_res = writer.apply(&notch).unwrap();
    let changes = coarse.update(writer.world(), &notch_res);
    let changed: Vec<_> = changes.iter().map(|c| c.cell()).collect();
    if let Some(aabb) = notch_res.aabb {
        bw.on_world_edit(aabb);
    }

    let failures = find_overstressed(
        writer.world(),
        &coarse,
        &StressSettings::DEFAULT,
        &Anchors::default(),
        &changed,
    );
    assert_eq!(
        failures.len(),
        1,
        "felling notch on 30 m tree must emit 1 ShearFailure"
    );
    let failure = &failures[0];
    assert!(failure.wood_prop, "felled tree must detach as wood Prop");

    // Apply fracture seam, update CoarseGrid and notify BodyWorld of hinge aabb.
    let seam_res = writer.apply(&failure.seam).unwrap();
    let _ = coarse.update(writer.world(), &seam_res);
    let seam_aabb = seam_res.aabb.expect("seam carved hinge voxels");
    bw.on_world_edit(seam_aabb);
    let z_hinge = seam_aabb.1.0[2];

    // Detach the entire 30 m tree in ONE single `Op::Detach` (`kind = 0` = `BodyKind::Prop`).
    let det = bw.detach(&mut writer, &failure.cells, 0).unwrap();
    assert_ne!(det.body_id, 0);
    assert_eq!(
        bw.bodies().len(),
        1,
        "entire 30 m tree must detach as ONE single rigid body"
    );
    let bid = BodyId(det.body_id);
    let body = bw.get(bid).unwrap();
    assert_eq!(body.kind, BodyKind::Prop);
    let psize = bw.prefab_of(bid).unwrap().size();
    assert!(
        psize[2] >= 285 && psize[0] >= 135,
        "single tree prefab must span full 30 m height and 14 m crown: {psize:?}"
    );

    // Rooted stump below the cut (`z = 8..12`) stays 100 % intact in World.
    let stump_solid: u64 = writer
        .world()
        .count_in_box([122, 122, 8], [134, 134, 11])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m != AIR)
        .map(|(_, n)| n)
        .sum();
    assert!(
        stump_solid >= 400,
        "stump must remain intact: {stump_solid}"
    );

    // ZERO floating voxels anywhere above the stump cut (`z > z_hinge`) across the entire world!
    let floating_above: u64 = writer
        .world()
        .count_in_box([0, 0, z_hinge + 1], [255, 255, 383])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m != AIR)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(
        floating_above, 0,
        "0 floating boughs/leaves/half-trunk voxels may remain above z_hinge={z_hinge}"
    );

    // Initial tipping velocity pivots smoothly toward the -X felling notch (`lin_vel = omega x r`).
    assert_ne!(body.ang_vel, [0; 3]);
    assert!(
        body.lin_vel.0[0] < 0,
        "tree COM overhangs -X notch so it must tip toward -X: lin_vel={:?} ang_vel={:?}",
        body.lin_vel,
        body.ang_vel
    );

    // Step 60 ticks under gravity: verify smooth rotation sideways around the stump fulcrum.
    let start_pos = body.pos;
    for _ in 0..60 {
        let _ = bw.body_step(&mut writer, 1).unwrap();
    }
    let after = bw.get(bid).unwrap();
    assert_ne!(
        after.rot_q30, QUAT_Q30_IDENTITY,
        "felled tree must rotate sideways under gravity"
    );
    assert!(
        after.pos.0[0] < start_pos.0[0] - 8 * FIXED_ONE,
        "tree COM must arc sideways as it tips: start={start_pos:?} after={:?}",
        after.pos
    );
    // Upright local +Z axis (`rot_mat[2][2]`) has tilted away from Q30_ONE (`1.0`).
    assert!(
        after.rotation_matrix()[2][2] < (1 << 30) - (1 << 24),
        "tree trunk must visibly lean away from vertical after 60 ticks: rot_mat_zz={}",
        after.rotation_matrix()[2][2]
    );
}

/// Plan 0197 Phase 5: severing the base of a hollow 4-pier Gothic belfry spire where a split
/// boundary brick touches the anchored lower tower wall must retain ALL 4 unanchored piers and
/// any disconnected pinnacle/filigree (`0` floating pier voxels left in `World`), while leaving
/// the anchored lower wall 100 % untouched.
#[test]
fn severed_hollow_four_pier_gothic_spire_leaves_zero_floating_pier_voxels() {
    use svet_world::{CellCoord, FnSource};

    let mats = crush_materials();
    let stone = mats.tower_stone;
    let bedrock = mats.bedrock;
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 2]);
    // Lower anchored tower wall at z = 4..18 around ring x in 16..48, y in 16..48.
    // Severed air gap at z = 18..20 inside brick cz = 2 (`z = 16..24`).
    // Four separate hollow corner piers at z = 20..56 (each 4x4 voxels in corners of [16..48]),
    // plus a disconnected side pinnacle at x=50..54, y=28..32, z=20..36 sharing cz=2!
    let world = World::generate_with_threads(
        extent,
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 4 {
                return bedrock;
            }
            let in_wall_ring = (16..48).contains(&x)
                && (16..48).contains(&y)
                && (!(20..44).contains(&x) || !(20..44).contains(&y));
            if (4..18).contains(&z) && in_wall_ring {
                return stone;
            }
            let in_pier = ((16..20).contains(&x) || (44..48).contains(&x))
                && ((16..20).contains(&y) || (44..48).contains(&y));
            if (20..56).contains(&z) && in_pier {
                return stone;
            }
            // Extra disconnected 5th pinnacle sharing the split brick layer cz = 2.
            if (50..54).contains(&x) && (28..32).contains(&y) && (20..36).contains(&z) {
                return stone;
            }
            AIR
        }),
        &mats.table,
        1,
    );
    let (mut writer, _res) = world.into_writer();
    let mut bw = BodyWorld::new(SolverSettings::default());

    let expected_lower_wall: u64 = writer
        .world()
        .count_in_box([0, 0, 4], [63, 63, 17])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m == stone)
        .map(|(_, n)| n)
        .sum();
    let expected_spire: u64 = writer
        .world()
        .count_in_box([0, 0, 20], [63, 63, 63])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m == stone)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(expected_spire, 4 * 16 * 36 + 16 * 16);

    let cells: Vec<CellCoord> = (2..7)
        .flat_map(|cx| (2..7).flat_map(move |cy| (2..7).map(move |cz| CellCoord([cx, cy, cz]))))
        .collect();
    let det = bw.detach(&mut writer, &cells, 1).unwrap();
    assert_ne!(det.body_id, 0);
    assert_eq!(det.detached, vec![(stone, expected_spire as u32)]);

    // ZERO floating pier or pinnacle voxels remain anywhere above z = 19!
    let remaining_above: u64 = writer
        .world()
        .count_in_box([0, 0, 20], [63, 63, 127])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m != AIR)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(
        remaining_above, 0,
        "all 4 hollow spire piers and side pinnacle must detach with 0 floating remnants"
    );

    // Anchored lower tower wall below the cut stays 100 % intact!
    let lower_after: u64 = writer
        .world()
        .count_in_box([0, 0, 4], [63, 63, 17])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m == stone)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(lower_after, expected_lower_wall);
}

/// Plan 0197 Phase 5: detaching a multi-part partitioned column top-down / hinge-last across a
/// split-brick stump leaves `0` standing half-trunk voxels and preserves the rooted stump intact.
#[test]
fn hinge_last_multi_part_detach_never_anchors_sibling_half_trunk() {
    use svet_world::{CellCoord, FnSource};

    let mats = crush_materials();
    let wood = mats.roof_wood;
    let bedrock = mats.bedrock;
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 2]);
    // Ground z = 0..4, stump z = 4..10, air cut z = 10..12 inside brick cz = 1 (`z = 8..16`),
    // continuous trunk z = 12..96 across x = 24..40, y = 24..40.
    let world = World::generate_with_threads(
        extent,
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 4 {
                return bedrock;
            }
            if (24..40).contains(&x)
                && (24..40).contains(&y)
                && ((4..10).contains(&z) || (12..96).contains(&z))
            {
                return wood;
            }
            AIR
        }),
        &mats.table,
        1,
    );
    let (mut writer, _res) = world.into_writer();
    let mut bw = BodyWorld::new(SolverSettings::default());

    // Detach upper sibling FIRST, then lower hinge part LAST (matching hinge-last partition).
    let upper_part: Vec<CellCoord> = (3..5)
        .flat_map(|cx| (3..5).flat_map(move |cy| (6..12).map(move |cz| CellCoord([cx, cy, cz]))))
        .collect();
    let lower_hinge_part: Vec<CellCoord> = (3..5)
        .flat_map(|cx| (3..5).flat_map(move |cy| (1..6).map(move |cz| CellCoord([cx, cy, cz]))))
        .collect();

    let d_up = bw.detach(&mut writer, &upper_part, 0).unwrap();
    let d_lo = bw.detach(&mut writer, &lower_hinge_part, 0).unwrap();
    assert_ne!(d_up.body_id, 0);
    assert_ne!(d_lo.body_id, 0);
    assert_eq!(bw.bodies().len(), 2);

    let remaining_above: u64 = writer
        .world()
        .count_in_box([24, 24, 12], [39, 39, 95])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m != AIR)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(
        remaining_above, 0,
        "hinge-last multi-part detach must leave 0 standing half-trunk voxels"
    );

    let stump_intact: u64 = writer
        .world()
        .count_in_box([24, 24, 4], [39, 39, 9])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m == wood)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(stump_intact, 16 * 16 * 6, "rooted stump must stay intact");
}

/// Plan 0197 Phase 5 (Session 4 Run 5): a `58 m` (`580`-voxel) giant tree with a wide broadleaf
/// canopy (`> 1,200` non-empty bricks) detaches as ONE intact toppling wooden rigid body when its
/// trunk base is severed, leaving `0` floating crown or trunk voxels in `World`.
#[test]
fn felled_58m_giant_tree_detaches_single_prop_with_zero_floating_crown_voxels() {
    use svet_world::{
        Anchors, CellChange, CellCoord, CoarseGrid, FnSource, SupportSettings, VoxelCoord,
    };

    let mats = crush_materials();
    let wood = mats.roof_wood;
    let bedrock = mats.bedrock;
    // 256 x 256 x 640 voxels (`4 x 4 x 10` chunks): fits a 58 m (580-voxel) giant tree cleanly.
    let extent = ChunkExtent::new([0, 0, 0], [4, 4, 10]);
    let world = World::generate_with_threads(
        extent,
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 4 {
                return bedrock;
            }
            let dx = x - 128;
            let dy = y - 128;
            // 16x16 trunk from z = 4..584 (580 voxels tall -> exceeds old 512-voxel axis cap).
            if (4..584).contains(&z) && (-8..8).contains(&dx) && (-8..8).contains(&dy) {
                return wood;
            }
            // Three wide tiered canopy plates (160x160 = 20x20 bricks each, 1 brick thick = 400
            // bricks/tier => > 1,200 non-empty bricks total across trunk + canopy).
            let in_plate = (-80..80).contains(&dx) && (-80..80).contains(&dy);
            if in_plate
                && ((432..434).contains(&z) || (480..482).contains(&z) || (528..530).contains(&z))
            {
                return wood;
            }
            AIR
        }),
        &mats.table,
        1,
    );
    let (mut writer, _res) = world.into_writer();
    let mut grid = CoarseGrid::build(writer.world());
    let mut bw = BodyWorld::new(SolverSettings::default());

    // Carve an asymmetric felling cut across the trunk base (`z = 10..14`), then sever the
    // remaining hinge so the whole 58 m giant tree detaches.
    let notch = writer
        .apply(&box_op([120, 120, 10], [136, 136, 14], Mode::Carve))
        .unwrap();
    let changed: Vec<CellCoord> = grid
        .update(writer.world(), &notch)
        .iter()
        .map(CellChange::cell)
        .collect();
    bw.on_world_edit((VoxelCoord([120, 120, 10]), VoxelCoord([127, 135, 13])));

    let (regions, _) = SupportSettings::DEFAULT.find_unsupported_or_disconnected_with_stats(
        writer.world(),
        &grid,
        &Anchors::default(),
        &changed,
    );
    assert_eq!(
        regions.len(),
        1,
        "severed 58 m giant tree must yield 1 unsupported region"
    );
    assert!(
        regions[0].cells.len() > 1200,
        "giant tree must span > 1,200 non-empty bricks (got {})",
        regions[0].cells.len()
    );
    let tree_height = regions[0].aabb.1.0[2] - regions[0].aabb.0.0[2] + 1;
    assert!(
        tree_height >= 570,
        "detached giant tree must span >= 570 voxels vertically (got {tree_height})"
    );

    let det = bw.detach(&mut writer, &regions[0].cells, 0).unwrap();
    assert_ne!(det.body_id, 0);
    assert_eq!(
        bw.bodies().len(),
        1,
        "58 m giant tree must spawn 1 intact wooden rigid body"
    );
    let body = bw.get(BodyId(det.body_id)).unwrap();
    assert_ne!(
        body.ang_vel, [0; 3],
        "felled 58 m giant tree must receive lateral toppling angular velocity"
    );

    let remaining_above: u64 = writer
        .world()
        .count_in_box([0, 0, 14], [255, 255, 639])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m != AIR)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(
        remaining_above, 0,
        "felled 58 m giant tree must leave 0 floating crown or trunk voxels in World"
    );
}

/// Plan 0197 Phase 5 (Session 4 Run 6): undermining a stone spire topped by a 4-brick
/// (`32`-voxel-high) narrow `< 64`-voxel finial needle above the detach boundary sweeps the
/// entire multi-hop needle cleanly to `0` floating sky specks (including `< 8`-voxel tips).
#[test]
fn undermined_spire_with_four_brick_tapered_finial_sweeps_to_zero_floating_voxels() {
    use svet_world::{Anchors, CellCoord, CoarseGrid, FnSource, SupportSettings};

    let mats = crush_materials();
    let stone = mats.tower_stone;
    let bedrock = mats.bedrock;
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 2]);
    // Ground z = 0..4 (bedrock), lower tower z = 4..16 (stone), load-bearing spire z = 16..48
    // (16x16 stone in cz = 2..6), plus a 4-brick (32-voxel-high, cz = 6..10) narrow tapered
    // finial needle whose bricks collectively hold 32 + 16 + 8 + 4 = 60 (< 64) stone voxels.
    let world = World::generate_with_threads(
        extent,
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 4 {
                return bedrock;
            }
            if (4..48).contains(&z) && (24..40).contains(&x) && (24..40).contains(&y) {
                return stone;
            }
            // Brick cz = 6 (z = 48..56): 2x2 column = 32 voxels (< 64).
            if (48..56).contains(&z) && (32..34).contains(&x) && (32..34).contains(&y) {
                return stone;
            }
            // Brick cz = 7 (z = 56..64): 2x1 column = 16 voxels (< 64).
            if (56..64).contains(&z) && (32..34).contains(&x) && y == 32 {
                return stone;
            }
            // Brick cz = 8 (z = 64..72): 1x1 needle = 8 voxels (< 64).
            if (64..72).contains(&z) && x == 32 && y == 32 {
                return stone;
            }
            // Brick cz = 9 (z = 72..76): 1x1 tip = 4 voxels (< 8).
            if (72..76).contains(&z) && x == 32 && y == 32 {
                return stone;
            }
            // Brick cz = 10 (z = 80..84): diagonally offset 1x1 finial tip speck = 4 voxels (< 8),
            // disconnected at voxel level from cz = 9 so `sweep_isolated_fringe_regions` must catch it.
            if (80..84).contains(&z) && x == 33 && y == 33 {
                return stone;
            }
            AIR
        }),
        &mats.table,
        1,
    );
    let (mut writer, _res) = world.into_writer();
    let mut bw = BodyWorld::new(SolverSettings::default());

    // Detach only the load-bearing spire body (cz = 2..6), simulating a shear/partition boundary
    // directly beneath the 4-brick tapered finial needle (cz = 6..10).
    let spire_cells: Vec<CellCoord> = (3..5)
        .flat_map(|cx| (3..5).flat_map(move |cy| (2..6).map(move |cz| CellCoord([cx, cy, cz]))))
        .collect();
    let det = bw.detach(&mut writer, &spire_cells, 1).unwrap();
    assert_ne!(det.body_id, 0);
    let grid = CoarseGrid::build(writer.world());

    // Post-detach multi-hop fringe sweep seeded from the newly cleared spire cells and voxel
    // regions must find both the 4-brick finial (`cz = 6..10`, 60 voxels) and the diagonally
    // offset `< 8`-voxel finial tip speck (`cz = 10`, 4 voxels).
    let (sweep_regions, _) = SupportSettings::DEFAULT.find_unsupported_or_disconnected_with_stats(
        writer.world(),
        &grid,
        &Anchors::default(),
        &spire_cells,
    );
    assert_eq!(
        sweep_regions.len(),
        2,
        "4-brick tapered finial + isolated <8-voxel tip speck must sweep as 2 unsupported regions (got {sweep_regions:?})"
    );
    assert_eq!(sweep_regions[0].counts, vec![(stone, 60)]);
    assert_eq!(
        sweep_regions[0].cells,
        vec![
            CellCoord([4, 4, 6]),
            CellCoord([4, 4, 7]),
            CellCoord([4, 4, 8]),
            CellCoord([4, 4, 9]),
        ]
    );
    assert_eq!(sweep_regions[1].counts, vec![(stone, 4)]);
    assert_eq!(sweep_regions[1].cells, vec![CellCoord([4, 4, 10])]);

    for region in &sweep_regions {
        let finial_det = bw.detach(&mut writer, &region.cells, 1).unwrap();
        assert_ne!(finial_det.body_id, 0);
    }

    let remaining_above: u64 = writer
        .world()
        .count_in_box([0, 0, 16], [63, 63, 127])
        .unwrap()
        .into_iter()
        .filter(|&(m, _)| m != AIR)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(
        remaining_above, 0,
        "0 floating finial voxels may remain in World after spire detach + multi-hop fringe sweep"
    );
}

/// Plan 0219 Phase 2: flat sorted `ConstitutiveScratch` buffers in `evaluate_world_crushes`
/// produce bit-identical crush counts, touched chunks, AABBs, world voxel hashes and body state
/// hashes against per-tick cold scratch across simultaneous multi-body roof impacts.
#[test]
fn multi_body_world_crush_reuses_constitutive_scratch_bit_identically() {
    let mats = crush_materials();
    let setup = || {
        let mut writer = make_arena(&mats);
        writer
            .apply(&box_op(
                [4, 4, 24],
                [60, 60, 26],
                Mode::Fill(mats.roof_wood),
            ))
            .unwrap();
        let mut bw = BodyWorld::new(SolverSettings::default());
        let block = Arc::new(Prefab::from_fn([12, 12, 12], |_| Some(mats.tower_stone)));
        for (x, y, z) in [(20, 24, 118), (42, 38, 120), (32, 32, 10)] {
            bw.spawn(
                BodyKind::Debris,
                Arc::clone(&block),
                &mats.table,
                Fixed3([x * FIXED_ONE, y * FIXED_ONE, z * FIXED_ONE]),
                QUAT_Q30_IDENTITY,
            )
            .unwrap();
        }
        (writer, bw)
    };

    let (mut w_warm, mut bw_warm) = setup();
    let (mut w_cold, mut bw_cold) = setup();
    let mut total_crushed = 0u32;

    for tick in 1..=95u32 {
        bw_cold.reset_physics_scratch();
        let r_warm = bw_warm.body_step(&mut w_warm, 1).unwrap();
        let r_cold = bw_cold.body_step(&mut w_cold, 1).unwrap();
        total_crushed += r_warm.crushed.iter().map(|&(_, n)| n).sum::<u32>();
        assert_eq!(r_warm, r_cold, "BodyStepResult diverged at tick {tick}");
        assert_eq!(
            bw_warm.state_hash(),
            bw_cold.state_hash(),
            "state_hash diverged at tick {tick}"
        );
    }
    assert!(total_crushed >= 128, "expected simultaneous roof crushes");
    assert_eq!(w_warm.world().voxel_hash(), w_cold.world().voxel_hash());
}
