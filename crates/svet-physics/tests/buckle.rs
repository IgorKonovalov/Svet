//! Mid-topple self-weight chimney buckling, progressive dead-weight masonry comminution, and
//! intact felled-tree trench bridging (ADR-0144, Plan 0205 Phase 3).

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_physics::{
    BodyId, BodyKind, BodyWorld, Q30_ONE, SolverSettings, quat_q30_from_axis_angle,
};
use svet_world::{
    AIR, ChunkExtent, Dynamics, EditOp, FIXED_ONE, Fixed3, Material, MaterialFlags, MaterialId,
    MaterialTable, Mode, Prefab, UniformSource, World,
};

struct BuckleMats {
    table: MaterialTable,
    bedrock: MaterialId,
    ashlar: MaterialId,
    rubble_core: MaterialId,
    curtain_stone: MaterialId,
    tree_wood: MaterialId,
}

fn mats() -> BuckleMats {
    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3_000,
        hardness: 1_200,
        friction: 190,
        restitution: 6,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let rubble_core = table.push(Material {
        density: 2_250,
        hardness: 420,
        friction: 185,
        restitution: 4,
        compressive_strength: 1_800,
        tensile_strength: 140,
        ..Material::named("rubble core")
    });
    let ashlar = table.push(Material {
        density: 2_450,
        hardness: 600,
        friction: 175,
        restitution: 8,
        compressive_strength: 2_600,
        tensile_strength: 190,
        debris: rubble_core,
        ..Material::named("ashlar")
    });
    let curtain_stone = table.push(Material {
        density: 2_400,
        hardness: 520,
        friction: 175,
        restitution: 8,
        compressive_strength: 900,
        tensile_strength: 140,
        debris: rubble_core,
        ..Material::named("curtain wall")
    });
    let tree_wood = table.push(Material {
        density: 680,
        hardness: 200,
        friction: 165,
        restitution: 22,
        compressive_strength: 1_300,
        tensile_strength: 1_750,
        ..Material::named("conifer oak")
    });
    BuckleMats {
        table,
        bedrock,
        ashlar,
        rubble_core,
        curtain_stone,
        tree_wood,
    }
}

fn box_op(lo: [i32; 3], hi: [i32; 3], mode: Mode) -> EditOp {
    EditOp::box_(
        Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
        mode,
    )
}

fn count_prefab(p: &Prefab) -> BTreeMap<MaterialId, u64> {
    let mut out = BTreeMap::new();
    p.for_each_written(|_, m| {
        if m != AIR {
            *out.entry(m).or_insert(0) += 1;
        }
    });
    out
}

/// Builds a `30 m` (`300`-voxel-tall, `24 x 24`) hollow masonry spire with an ashlar exterior
/// shell (`3` voxels thick) and rubble-core inner lining (`2` voxels thick).
fn build_30m_spire(ashlar: MaterialId, rubble: MaterialId) -> Arc<Prefab> {
    Arc::new(Prefab::from_fn([24, 24, 300], |[x, y, _z]| {
        let edge = x.min(23 - x).min(y).min(23 - y);
        if edge < 3 {
            Some(ashlar)
        } else if edge < 5 {
            Some(rubble)
        } else {
            None
        }
    }))
}

/// Builds a `30 m` (`300`-voxel-tall) felled conifer/oak tree (`12 x 12` trunk with crown).
fn build_30m_tree(wood: MaterialId) -> Arc<Prefab> {
    Arc::new(Prefab::from_fn([16, 16, 300], |[x, y, z]| {
        let in_trunk = (2..14).contains(&x) && (2..14).contains(&y);
        let in_crown = (230..290).contains(&z) && (0..16).contains(&x) && (0..16).contains(&y);
        (in_trunk || in_crown).then_some(wood)
    }))
}

#[test]
fn severed_30m_stone_spire_buckles_mid_fall_and_comminutes_to_small_debris_conserving_voxels() {
    let m = mats();
    // 7 x 3 x 6 chunks -> 448 x 192 x 384 voxels, plenty of room for a 300-voxel tipping spire.
    let extent = ChunkExtent::new([0, 0, 0], [7, 3, 6]);
    let (mut writer, _) = World::generate(extent, &UniformSource(AIR), &m.table).into_writer();
    writer
        .apply(&box_op([0, 0, 0], [448, 192, 8], Mode::Fill(m.bedrock)))
        .unwrap();
    // Low destructible masonry curtain wall across the spire's fall path (`x = 180..204, z = 8..40`).
    writer
        .apply(&box_op(
            [180, 40, 8],
            [204, 152, 40],
            Mode::Fill(m.curtain_stone),
        ))
        .unwrap();

    let world_curtain_before: u64 = writer
        .world()
        .count_in_box([180, 40, 8], [203, 151, 39])
        .unwrap()
        .into_iter()
        .find(|&(mat, _)| mat == m.curtain_stone)
        .map_or(0, |(_, n)| n);

    let spire = build_30m_spire(m.ashlar, m.rubble_core);
    let spire_orig = count_prefab(&spire);
    let mut bw = BodyWorld::new(SolverSettings::default());
    // Spawn leaning ~8 deg toward `+X` (`angle = 9000` in Q16 rad ≈ 7.9 deg, well below 45 deg)
    // with its base seated cleanly at bedrock `z = 8` (`150 * cos(8 deg) + 12 * sin(8 deg) ≈ 150`,
    // COM at `z = 159`) so it pivots and buckles mid-fall from self-weight flexural bending.
    let spire_rot = quat_q30_from_axis_angle([0, Q30_ONE, 0], 9_000);
    let spire_id = BodyId(1);
    assert!(
        bw.spawn_with_id(
            spire_id,
            BodyKind::Debris,
            spire,
            &m.table,
            (
                Fixed3([120 * FIXED_ONE, 96 * FIXED_ONE, 159 * FIXED_ONE]),
                spire_rot,
            ),
            (Fixed3([24, 0, 0]), [0, 420, 0]),
        ),
        "30 m spire spawns"
    );

    let mut buckle_tick: Option<u32> = None;
    let mut cos_tilt_before_buckle = Q30_ONE;
    let mut drums_at_buckle = 0usize;
    let mut total_rubble: BTreeMap<MaterialId, u64> = BTreeMap::new();
    let mut total_crushed_world: BTreeMap<MaterialId, u64> = BTreeMap::new();

    for tick in 0..520u32 {
        if buckle_tick.is_none()
            && let Some(b) = bw.get(spire_id)
        {
            cos_tilt_before_buckle = b.rotation_matrix()[2][2].abs();
        }
        let step = bw.body_step(&mut writer, 1).unwrap();
        for &(mat, n) in &step.crushed {
            *total_crushed_world.entry(mat).or_insert(0) += u64::from(n);
        }
        for burst in bw.drain_rubble_bursts() {
            for &(mat, n) in &burst.counts {
                *total_rubble.entry(mat).or_insert(0) += u64::from(n);
            }
        }
        if buckle_tick.is_none() && bw.get(spire_id).is_none() {
            buckle_tick = Some(tick);
            drums_at_buckle = bw.bodies().len();
        }
        if buckle_tick.is_some() && tick > 180 && bw.bodies().iter().all(|b| b.sleeping) {
            break;
        }
    }

    let b_tick = buckle_tick.expect("30 m stone spire must buckle mid-fall");
    // cos(45 deg) = 0.7071 -> Q30_ONE * 707 / 1000.
    let cos_45 = Q30_ONE * 707 / 1000;
    assert!(
        cos_tilt_before_buckle > cos_45,
        "spire must buckle before 45 deg tilt (tick={b_tick}, cos_tilt={cos_tilt_before_buckle} <= cos_45={cos_45})"
    );
    assert!(
        drums_at_buckle >= 3,
        "spire must buckle mid-air into >= 3 cascading drums, got {drums_at_buckle}"
    );

    // Every surviving resting Debris body must have all 3 local axes <= 64 voxels (`0` leaning
    // monoliths), and all bodies must be Debris.
    let mut max_surviving_axis = 0u32;
    let mut surviving_debris: BTreeMap<MaterialId, u64> = BTreeMap::new();
    for b in bw.bodies() {
        assert_eq!(b.kind, BodyKind::Debris);
        let p = bw.prefab_of(b.id).expect("prefab exists");
        let max_s = p.size().into_iter().max().unwrap_or(0);
        max_surviving_axis = max_surviving_axis.max(max_s);
        assert!(
            max_s <= 64,
            "resting Debris {:?} exceeds 64-voxel axis cap: size={:?} sleeping={}",
            b.id,
            p.size(),
            b.sleeping
        );
        for (mat, n) in count_prefab(p) {
            *surviving_debris.entry(mat).or_insert(0) += n;
        }
    }
    assert!(
        max_surviving_axis > 0 && max_surviving_axis <= 64,
        "expected comminuted boulders <= 64 voxels, got max_axis={max_surviving_axis}"
    );

    // Verify 100 % per-material voxel conservation across surviving_debris + rubble_bursts
    // (minus crushed curtain-wall voxels which already entered rubble_bursts from world!).
    let world_curtain_after: u64 = writer
        .world()
        .count_in_box([180, 40, 8], [203, 151, 39])
        .unwrap()
        .into_iter()
        .find(|&(mat, _)| mat == m.curtain_stone)
        .map_or(0, |(_, n)| n);
    let expected_curtain_crushed = world_curtain_before - world_curtain_after;
    assert_eq!(
        total_crushed_world
            .get(&m.curtain_stone)
            .copied()
            .unwrap_or(0),
        expected_curtain_crushed,
        "crushed curtain-wall count must match world delta"
    );

    let spire_vox_total: u64 = spire_orig.values().sum();
    let debris_vox_total: u64 = surviving_debris.values().sum();
    let rubble_vox_total: u64 = total_rubble
        .iter()
        .filter(|&(&mat, _)| mat != m.curtain_stone)
        .map(|(_, &n)| n)
        .sum();
    // Surviving physical Debris masonry blocks plus 60% settled surface talus of RubbleBursts
    // must keep 70-80%+ of collapsed spire volume visibly present as solid 3D mass (`0` vanished
    // towers; Plan 0205 Phase 5).
    let visible_3d_mass_pct =
        ((debris_vox_total + (rubble_vox_total * 3) / 5) * 100) / spire_vox_total;
    assert!(
        debris_vox_total * 100 >= spire_vox_total * 45,
        "surviving Debris masonry blocks must retain >= 45% of spire volume ({debris_vox_total}/{spire_vox_total})"
    );
    assert!(
        visible_3d_mass_pct >= 70,
        "surviving Debris + 60% settled talus must retain >= 70% visible 3D mass, got {visible_3d_mass_pct}% (debris={debris_vox_total}, rubble={rubble_vox_total}, orig={spire_vox_total})"
    );

    let mut expected_total = spire_orig;
    if expected_curtain_crushed > 0 {
        *expected_total.entry(m.curtain_stone).or_insert(0) += expected_curtain_crushed;
    }
    let mut actual_total = surviving_debris;
    for (mat, n) in &total_rubble {
        *actual_total.entry(*mat).or_insert(0) += *n;
    }
    assert_eq!(
        actual_total, expected_total,
        "100% of per-material voxels must be conserved across surviving_debris + rubble_bursts"
    );
}

#[test]
fn felled_30m_tree_topples_whole_across_6m_trench_with_zero_buckles() {
    let m = mats();
    let extent = ChunkExtent::new([0, 0, 0], [7, 3, 6]);
    let (mut writer, _) = World::generate(extent, &UniformSource(AIR), &m.table).into_writer();
    // Bedrock floor z = 0..24 with a 6 m (`60`-voxel-wide) trench at x = 220..280 down to z = 4.
    writer
        .apply(&box_op([0, 0, 0], [448, 192, 24], Mode::Fill(m.bedrock)))
        .unwrap();
    writer
        .apply(&box_op([220, 0, 4], [280, 192, 24], Mode::Carve))
        .unwrap();

    let tree = build_30m_tree(m.tree_wood);
    let tree_prefab_id = tree.id();
    let tree_orig = count_prefab(&tree);
    let mut bw = BodyWorld::new(SolverSettings::default());
    // Spawn leaning ~25 deg toward `+X` (`angle = 28_600` in Q16 rad ≈ 25 deg) at `x = 180` so
    // it topples cleanly onto both banks (`x ≈ 40..340`) bridging the `6 m` (`x = 220..280`) trench.
    let tree_rot = quat_q30_from_axis_angle([0, Q30_ONE, 0], 28_600);
    let tree_id = BodyId(1);
    assert!(
        bw.spawn_with_id(
            tree_id,
            BodyKind::Prop,
            tree,
            &m.table,
            (
                Fixed3([180 * FIXED_ONE, 96 * FIXED_ONE, 174 * FIXED_ONE]),
                tree_rot,
            ),
            (Fixed3([24, 0, 0]), [0, 480, 0]),
        ),
        "30 m tree spawns"
    );

    for _ in 0..640u32 {
        bw.body_step(&mut writer, 1).unwrap();
        assert!(
            bw.drain_rubble_bursts().is_empty(),
            "felled 30 m tree must emit 0 RubbleBursts (0 buckles/fractures)"
        );
        for ev in bw.drain_contact_events() {
            assert!(
                !ev.fractured,
                "felled 30 m tree must never fracture or buckle"
            );
        }
        if bw.get(tree_id).is_some_and(|b| b.sleeping) {
            break;
        }
    }

    assert_eq!(
        bw.bodies().len(),
        1,
        "felled 30 m tree must stay one intact Prop log"
    );
    let b = bw
        .get(tree_id)
        .expect("original tree BodyId survives intact");
    assert_eq!(b.kind, BodyKind::Prop);
    assert_eq!(b.prefab_id, tree_prefab_id);
    assert!(
        b.sleeping,
        "felled 30 m tree must come to rest bridging the trench"
    );
    let (lo, hi) = b.world_aabb();
    assert!(
        lo[0] < 220 * FIXED_ONE && hi[0] > 280 * FIXED_ONE,
        "intact 30 m tree must bridge across the 6 m (x=220..280) trench, got x={}..{}",
        lo[0] / FIXED_ONE,
        hi[0] / FIXED_ONE
    );
    assert_eq!(count_prefab(bw.prefab_of(tree_id).unwrap()), tree_orig);
}
