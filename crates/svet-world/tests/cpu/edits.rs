//! Edit ops over every shape and mode: exact counts, touched chunks, brick collapse, refusals.

use crate::support;

use support::*;
use svet_world::layout::{BRICK_VOXELS, Brick, CHUNK_BRICKS};
use svet_world::*;

fn sphere10(mode: Mode) -> EditOp {
    EditOp::sphere(center_of_voxel([0, 0, 0]), 10 * FIXED_ONE, mode)
}

#[test]
fn generated_solid_world_is_all_uniform() {
    let world = solid3_world();
    assert_eq!(
        world.stats(),
        WorldStats {
            chunks: 64,
            uniform_bricks: 32_768,
            full_bricks: 0
        }
    );
    for c in world.store().coords() {
        let chunk = world.store().get(c).unwrap();
        let chunk = chunk.read().unwrap();
        assert!(chunk.bricks().iter().all(|b| *b == Brick::Uniform(3)));
    }
}

#[test]
fn sphere_carve_reports_exact_counts_and_touched_chunks() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let r = writer.apply(&sphere10(Mode::Carve)).unwrap();
    assert_eq!(r.changed_from, [(3, 4169)]);

    let mut expected = Vec::new();
    for x in [-1, 0] {
        for y in [-1, 0] {
            for z in [-1, 0] {
                expected.push(ChunkCoord([x, y, z]));
            }
        }
    }
    expected.sort();
    assert_eq!(r.touched, expected);
    assert_eq!(
        r.aabb,
        Some((VoxelCoord([-10, -10, -10]), VoxelCoord([10, 10, 10])))
    );
}

#[test]
fn sphere_carve_leaves_the_boundary_and_expands_only_entered_bricks() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    writer.apply(&sphere10(Mode::Carve)).unwrap();
    assert_eq!(world.material_at([0, 0, 10]), Some(0));
    assert_eq!(world.material_at([5, 5, 7]), Some(0));
    assert_eq!(world.material_at([0, 0, 11]), Some(3));
    assert_eq!(world.material_at([6, 6, 6]), Some(3));
    assert_eq!(world.stats().full_bricks, 32);
    assert_eq!(world.stats().uniform_bricks, 32_768 - 32);
}

#[test]
fn repeating_a_carve_changes_nothing() {
    let (mut writer, _residency) = solid3_world().into_writer();
    writer.apply(&sphere10(Mode::Carve)).unwrap();
    let again = writer.apply(&sphere10(Mode::Carve)).unwrap();
    assert!(again.changed_from.is_empty());
    assert!(again.touched.is_empty());
    assert_eq!(again.aabb, None);
}

#[test]
fn a_brick_carved_to_air_collapses() {
    // Fixed [0, 2048)^3 holds exactly the centres of voxels [0, 8)^3.
    let carve_brick = |writer: &mut WorldWriter| {
        let r = writer
            .apply(&EditOp::box_(
                Fixed3([0; 3]),
                Fixed3([8 * FIXED_ONE; 3]),
                Mode::Carve,
            ))
            .unwrap();
        r.changed_from.iter().map(|&(_, c)| c).sum::<u32>()
    };

    // Fresh solid world: the brick expands, empties, and collapses back to Uniform(0).
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    assert_eq!(carve_brick(&mut writer), 512);
    assert_eq!(world.stats().full_bricks, 0);
    let chunk = world.store().get(ChunkCoord([0, 0, 0])).unwrap();
    assert_eq!(*chunk.read().unwrap().brick(0), Brick::Uniform(0));

    // After the sphere the brick is Full; emptying it collapses it and the count drops by one.
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    writer.apply(&sphere10(Mode::Carve)).unwrap();
    assert_eq!(world.stats().full_bricks, 32);
    // The sphere emptied the 480 voxels of the brick with x^2 + y^2 + z^2 <= 100; the box
    // carves the other 32.
    assert_eq!(carve_brick(&mut writer), 32);
    assert_eq!(world.stats().full_bricks, 31);
    let chunk = world.store().get(ChunkCoord([0, 0, 0])).unwrap();
    assert_eq!(*chunk.read().unwrap().brick(0), Brick::Uniform(0));
}

#[test]
fn box_carve_counts_the_centers_in_the_half_open_box() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let r = writer
        .apply(&EditOp::box_(
            Fixed3([0, 0, 0]),
            Fixed3([1024, 1280, 1536]),
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(r.changed_from, [(3, 120)]);
    assert_eq!(r.aabb, Some((VoxelCoord([0, 0, 0]), VoxelCoord([3, 4, 5]))));
}

#[test]
fn capsule_carve_reports_exact_counts() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let r = writer
        .apply(&EditOp::capsule(
            center_of_voxel([0, 0, 0]),
            center_of_voxel([10, 0, 0]),
            3 * FIXED_ONE,
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(r.changed_from, [(3, 413)]);
    assert_eq!(
        r.aabb,
        Some((VoxelCoord([-3, -3, -3]), VoxelCoord([13, 3, 3])))
    );
    assert_eq!(world.material_at([13, 0, 0]), Some(0));
    assert_eq!(world.material_at([14, 0, 0]), Some(3));
    assert_eq!(world.material_at([5, 3, 0]), Some(0));
    assert_eq!(world.material_at([5, 3, 1]), Some(3));
}

/// `x >= 0` is material 4 (indestructible), `x < 0` is material 3.
fn split_world() -> World {
    World::generate(
        test_extent(),
        &FnSource(|v: [i32; 3]| if v[0] >= 0 { 4 } else { 3 }),
        &test_table(),
    )
}

#[test]
fn carve_leaves_indestructible_voxels() {
    let (mut writer, _residency) = split_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let r = writer.apply(&sphere10(Mode::Carve)).unwrap();
    assert_eq!(r.changed_from, [(3, 1926)]);
    assert_eq!(world.material_at([0, 0, 0]), Some(4));
    assert_eq!(world.material_at([-1, 0, 0]), Some(0));
    assert_eq!(
        r.aabb,
        Some((VoxelCoord([-10, -9, -9]), VoxelCoord([-1, 9, 9])))
    );
}

#[test]
fn replace_ignores_the_indestructible_flag() {
    let (mut writer, _residency) = split_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let r = writer
        .apply(&sphere10(Mode::Replace { from: 4, to: 5 }))
        .unwrap();
    assert_eq!(r.changed_from, [(4, 2243)]);
    assert_eq!(world.material_at([0, 0, 0]), Some(5));
    assert_eq!(world.material_at([-1, 0, 0]), Some(3));
    assert_eq!(world.material_at([11, 0, 0]), Some(4));
}

#[test]
fn fill_writes_only_air() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    writer.apply(&sphere10(Mode::Carve)).unwrap();
    // Fixed [-256, 512) holds the centres of voxels -1..=1.
    let cube = EditOp::box_(Fixed3([-256; 3]), Fixed3([512; 3]), Mode::Fill(2));
    let r = writer.apply(&cube).unwrap();
    assert_eq!(r.changed_from, [(0, 27)]);
    assert_eq!(world.material_at([1, 1, 1]), Some(2));
    assert_eq!(world.material_at([2, 0, 0]), Some(0));

    let again = writer.apply(&cube).unwrap();
    assert!(again.changed_from.is_empty());
    assert!(again.touched.is_empty());

    // A larger fill reaches the rock and the filled cube, and writes only the remaining air.
    let r = writer
        .apply(&EditOp::sphere(
            center_of_voxel([0, 0, 0]),
            12 * FIXED_ONE,
            Mode::Fill(1),
        ))
        .unwrap();
    assert_eq!(r.changed_from, [(0, 4169 - 27)]);
    assert_eq!(world.material_at([0, 0, 0]), Some(2));
    assert_eq!(world.material_at([0, 0, 10]), Some(1));
    assert_eq!(world.material_at([0, 0, 11]), Some(3));
}

#[test]
fn an_op_reaching_a_non_resident_chunk_changes_nothing() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    writer.apply(&sphere10(Mode::Carve)).unwrap();
    let before = world_hash(&world);
    let stats = world.stats();

    let op = EditOp::sphere(center_of_voxel([127, 0, 0]), 10 * FIXED_ONE, Mode::Carve);
    assert_eq!(
        writer.apply(&op),
        Err(EditError::NotResident(ChunkCoord([2, -1, -1])))
    );
    assert_eq!(world_hash(&world), before);
    assert_eq!(world.stats(), stats);
    assert_eq!(world.material_at([127, 0, 0]), Some(3));
}

#[test]
fn a_shape_whose_bounds_but_no_center_reach_a_missing_chunk_succeeds() {
    // The sphere's bounding box reaches x = 128 (chunk 2), but only its pole voxel [128, 0, 0]
    // would lie there; at radius 10 voxels minus one fixed unit that pole falls outside.
    let (mut writer, _residency) = solid3_world().into_writer();
    let op = EditOp::sphere(
        center_of_voxel([118, 0, 0]),
        10 * FIXED_ONE - 1,
        Mode::Carve,
    );
    let r = writer.apply(&op).unwrap();
    assert_eq!(r.aabb.unwrap().1, VoxelCoord([127, 9, 9]));
}

/// Every shape and mode, with one op that fails on a non-resident chunk.
fn mixed_ops() -> Vec<EditOp> {
    let c = center_of_voxel;
    vec![
        EditOp::sphere(c([3, -5, 7]), 9 * FIXED_ONE + 40, Mode::Carve),
        EditOp::box_(
            Fixed3([-2000, -900, 300]),
            Fixed3([1500, 2600, 4100]),
            Mode::Fill(2),
        ),
        EditOp::capsule(
            c([-20, -3, 1]),
            c([17, 9, -12]),
            4 * FIXED_ONE + 99,
            Mode::Replace { from: 1, to: 5 },
        ),
        EditOp::capsule(c([30, 30, 30]), c([-31, 20, 2]), 2 * FIXED_ONE, Mode::Carve),
        EditOp::sphere(c([120, 0, 0]), 12 * FIXED_ONE, Mode::Carve),
        EditOp::box_(
            Fixed3([-8000, -8000, -8000]),
            Fixed3([-3000, -2500, -1000]),
            Mode::Replace { from: 4, to: 3 },
        ),
        EditOp::sphere(c([0, 0, 0]), 14 * FIXED_ONE, Mode::Fill(1)),
        EditOp::capsule(
            c([-60, 60, -60]),
            c([60, -60, 60]),
            3 * FIXED_ONE + 128,
            Mode::Carve,
        ),
    ]
}

#[test]
fn results_do_not_depend_on_generation_thread_count() {
    let source = FnSource(|v: [i32; 3]| {
        let [x, y, z] = v;
        (x.div_euclid(5) + y.div_euclid(7) + z.div_euclid(3)).rem_euclid(6) as MaterialId
    });
    let run = |threads| {
        let (mut writer, _residency) =
            World::generate_with_threads(test_extent(), &source, &test_table(), threads)
                .into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let results: Vec<_> = mixed_ops().iter().map(|op| writer.apply(op)).collect();
        (results, world_hash(&world))
    };
    let (one, h1) = run(1);
    let (sixteen, h16) = run(16);
    assert_eq!(one, sixteen);
    assert_eq!(h1, h16);
    // The list exercises every mode and the failure path.
    assert_eq!(one[4], Err(EditError::NotResident(ChunkCoord([2, -1, -1]))));
    assert!(
        one.iter()
            .filter(|r| matches!(r, Ok(r) if !r.changed_from.is_empty()))
            .count()
            >= 6
    );
}

#[test]
fn tool_along_ray_carves_a_capsule_to_the_hit_face() {
    let mut writer = carved_writer();
    let world = std::sync::Arc::clone(writer.world());
    let origin = center_of_voxel([0, 0, 0]);
    let op = EditOp::tool_along_ray(
        &world,
        origin,
        [0, 0, 256],
        100 * 256,
        2 * FIXED_ONE,
        Mode::Carve,
    );
    assert_eq!(
        op.shape,
        Shape::Capsule {
            a: origin,
            b: Fixed3([128, 128, 2816]),
            r: 512
        }
    );
    let r = writer.apply(&op).unwrap();
    assert_eq!(r.changed_from, [(3, 26)]);
    assert_eq!(r.aabb.unwrap().0.0[2], 10);
    assert_eq!(r.aabb.unwrap().1.0[2], 12);
}

#[test]
fn tool_along_ray_without_a_hit_ends_at_max_t() {
    let mut writer = carved_writer();
    let world = std::sync::Arc::clone(writer.world());
    let origin = center_of_voxel([0, 0, 0]);
    let op = EditOp::tool_along_ray(
        &world,
        origin,
        [0, 0, 256],
        5 * 256,
        2 * FIXED_ONE,
        Mode::Carve,
    );
    assert_eq!(
        op.shape,
        Shape::Capsule {
            a: origin,
            b: Fixed3([128, 128, 128 + 5 * 256]),
            r: 512
        }
    );
    assert_eq!(writer.apply(&op).unwrap().changed_from, []);
}

/// One op of the oracle run: shape and mode cycle with `i`, sizes and positions come from
/// `rng`. Every eighth op from 7 sits within 8 voxels of the world's +x, -y or +z face with a
/// radius of at least 10 voxels, so it reaches a non-resident chunk.
fn seeded_op(i: usize, rng: &mut SplitMix64) -> EditOp {
    let near_edge = i % 40 == 7;
    let mut c = [0; 3].map(|_| rng.range(-100, 100) * FIXED_ONE + rng.range(-128, 127));
    if near_edge {
        let axis = (i / 40) % 3;
        let side = if axis == 1 { -1 } else { 1 };
        c[axis] = side * rng.range(120, 127) * FIXED_ONE + rng.range(-128, 127);
    }
    let size = |rng: &mut SplitMix64| {
        if near_edge {
            rng.range(10 * FIXED_ONE, 12 * FIXED_ONE)
        } else {
            rng.range(FIXED_ONE, 12 * FIXED_ONE)
        }
    };
    let mode = match (i / 3) % 3 {
        0 => Mode::Carve,
        1 => Mode::Fill(rng.range(1, 5) as MaterialId),
        _ => Mode::Replace {
            from: rng.range(0, 5) as MaterialId,
            to: rng.range(0, 5) as MaterialId,
        },
    };
    match i % 3 {
        0 => EditOp::sphere(Fixed3(c), size(rng), mode),
        1 => {
            let lo = [0; 3].map(|_| size(rng));
            let hi = [0; 3].map(|_| size(rng));
            EditOp::box_(
                Fixed3([0, 1, 2].map(|k| c[k] - lo[k])),
                Fixed3([0, 1, 2].map(|k| c[k] + hi[k])),
                mode,
            )
        }
        _ => {
            let d = [0; 3].map(|_| rng.range(-12 * FIXED_ONE, 12 * FIXED_ONE));
            let r = size(rng);
            EditOp::capsule(Fixed3(c), Fixed3([0, 1, 2].map(|k| c[k] + d[k])), r, mode)
        }
    }
}

/// Runs the oracle's 200 seeded ops (seed `0x0003_0001`, [`seeded_op`]) in sequence on
/// `world`: each result or error, and every voxel in the op's bounds afterwards, equals what
/// the brute-force reference says. Returns how many ops changed a voxel and how many failed on
/// a non-resident chunk.
/// Every brick of the `touched` chunks holds the bytes `Brick::from_voxels` gives its
/// decoded voxels: the canonical form, so equal voxels are equal bricks.
fn assert_canonical(world: &World, touched: &[ChunkCoord], op: usize) {
    for &c in touched {
        let chunk = world.store().get(c).expect("touched chunks are resident");
        let chunk = chunk.read().unwrap();
        for (slot, b) in chunk.bricks().iter().enumerate() {
            let mut v = Box::new([AIR; BRICK_VOXELS]);
            b.decode(&mut v);
            assert_eq!(*b, Brick::from_voxels(v), "op {op}: {c:?} slot {slot}");
        }
    }
}

fn run_seeded_ops_against_the_reference(writer: &mut WorldWriter) -> (usize, usize) {
    let world = std::sync::Arc::clone(writer.world());
    let mut rng = SplitMix64(0x0003_0001);
    let mut changed = 0;
    let mut failed = 0;
    for i in 0..200 {
        let op = seeded_op(i, &mut rng);
        let expected = reference_apply(&world, &op);
        assert_eq!(writer.apply(&op), expected.result, "op {i}: {op:?}");
        if let Some((lo, hi)) = expected.bounds {
            assert!(
                materials_in(&world, lo, hi) == expected.after,
                "op {i}: voxels differ from the reference after {op:?}"
            );
        }
        if let Ok(r) = &expected.result {
            assert_canonical(&world, &r.touched, i);
        }
        match &expected.result {
            Ok(r) if !r.changed_from.is_empty() => changed += 1,
            Ok(_) => {}
            Err(_) => failed += 1,
        }
    }
    (changed, failed)
}

/// 200 seeded ops of every shape and mode on a world where every brick is `Full` and all six
/// materials occur: `WorldWriter::apply` returns exactly what the brute-force reference says, and
/// leaves every voxel in the op's bounds as the reference says.
#[test]
fn apply_matches_the_reference_over_seeded_ops() {
    let world = World::generate(
        test_extent(),
        &FnSource(|v: [i32; 3]| (hash::hash3(0x0003_0001, v) % 6) as MaterialId),
        &test_table(),
    );
    let (changed, failed) = run_seeded_ops_against_the_reference(&mut world.into_writer().0);
    println!("{changed} of 200 ops changed voxels; {failed} failed on a non-resident chunk");
    assert!(changed >= 150, "{changed} ops changed voxels");
    assert!(failed >= 5, "{failed} ops reached a non-resident chunk");
}

/// The same 200 seeded ops on two worlds of `Uniform` bricks only, the edit bench's cubes
/// world and the solid material-3 world, so the ops expand, write and collapse uniform
/// bricks: every result, error and voxel equals the reference.
#[test]
fn apply_matches_the_reference_on_uniform_worlds() {
    for (name, world) in [("cubes", cubes_world()), ("solid", solid3_world())] {
        let (mut writer, _residency) = world.into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let stats = world.stats();
        assert_eq!(
            stats.full_bricks, 0,
            "{name}: a Full brick before the first op"
        );
        assert_eq!(stats.uniform_bricks, 64 * CHUNK_BRICKS, "{name}");
        let (changed, failed) = run_seeded_ops_against_the_reference(&mut writer);
        println!(
            "{name}: {changed} of 200 ops changed voxels; {failed} failed on a non-resident chunk"
        );
        assert!(
            failed >= 5,
            "{name}: {failed} ops reached a non-resident chunk"
        );
        assert!(
            world.stats().full_bricks > 0,
            "{name}: no brick was expanded"
        );
    }
}

/// A carve over bricks that hold only indestructible materials, `Full` ones (4 and a second
/// indestructible row 6 in a checkerboard) and `Uniform` ones (all 4), writes nothing: no
/// result, no change feed entry, no edited flag, no voxel or representation change.
#[test]
fn carving_only_indestructible_bricks_writes_nothing() {
    let mut table = test_table();
    let mut m6 = Material::named("m6");
    m6.flags = MaterialFlags::INDESTRUCTIBLE;
    assert_eq!(table.push(m6), 6);
    let (mut writer, _residency) = World::generate(
        test_extent(),
        &FnSource(|v: [i32; 3]| {
            let [x, y, z] = v;
            match (x >= 0, (x + y + z).rem_euclid(2)) {
                (false, 0) => 4,
                (false, _) => 6,
                (true, _) => 4,
            }
        }),
        &table,
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut cursor = svet_world::layout::ChangeCursor::new();
    while world.changes(&mut cursor, usize::MAX).more {}
    let before = world_hash(&world);
    let stats = world.stats();
    assert!(stats.full_bricks > 0 && stats.uniform_bricks > 0);

    let r = writer.apply(&sphere10(Mode::Carve)).unwrap();
    assert_eq!(r, EditResult::default());
    assert_eq!(world.changes(&mut cursor, usize::MAX), Default::default());
    for c in world.store().coords() {
        let chunk = world.store().get(c).unwrap();
        let chunk = chunk.read().unwrap();
        assert!(!chunk.is_edited(), "{c:?}");
    }
    assert_eq!(world_hash(&world), before);
    assert_eq!(world.stats(), stats);
}

/// Voxels whose ids have no table row (6, 7 and 8 against a six-row table) are carved and
/// counted like any other: 60 seeded carves and replaces of every shape match the reference,
/// and the results count ids beyond the table.
#[test]
fn ids_beyond_the_table_are_counted_like_the_reference() {
    let (mut writer, _residency) = World::generate(
        test_extent(),
        &FnSource(|v: [i32; 3]| (hash::hash3(0x0003_0004, v) % 9) as MaterialId),
        &test_table(),
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    assert_eq!(world.materials().len(), 6);
    let mut rng = SplitMix64(0x0003_0004);
    let mut beyond = 0;
    for i in 0..60 {
        let c = [0; 3].map(|_| rng.range(-60, 60) * FIXED_ONE + rng.range(-128, 127));
        let r = rng.range(FIXED_ONE, 10 * FIXED_ONE);
        let mode = if i % 2 == 0 {
            Mode::Carve
        } else {
            Mode::Replace {
                from: rng.range(6, 8) as MaterialId,
                to: rng.range(0, 5) as MaterialId,
            }
        };
        let op = match i % 3 {
            0 => EditOp::sphere(Fixed3(c), r, mode),
            1 => EditOp::box_(Fixed3(c.map(|v| v - r)), Fixed3(c.map(|v| v + r)), mode),
            _ => EditOp::capsule(Fixed3(c), Fixed3(c.map(|v| v + 3 * r)), r / 2 + 1, mode),
        };
        let expected = reference_apply(&world, &op);
        let got = writer.apply(&op);
        assert_eq!(got, expected.result, "op {i}: {op:?}");
        if let Some((lo, hi)) = expected.bounds {
            assert!(
                materials_in(&world, lo, hi) == expected.after,
                "op {i}: voxels differ from the reference after {op:?}"
            );
        }
        let r = got.unwrap();
        beyond += r.changed_from.iter().filter(|(m, _)| *m >= 6).count();
    }
    assert!(beyond >= 30, "{beyond} counts of ids beyond the table");
}

/// 2000 seeded ops on the cubes source over chunks `[-1, 1)^3`, mixing carve, fill of
/// materials 1 to 3 and replace between them, so palette entries are inserted and removed at
/// every position. After every op the result equals the reference's (`changed_from`, `aabb`,
/// `touched`), the voxels in its bounds equal the reference's, and every brick of the touched
/// chunks is canonical.
#[test]
fn the_planar_kernel_matches_the_reference_over_2000_mixed_ops() {
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([-1, -1, -1], [1, 1, 1]),
        &CubesSource,
        &test_table(),
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut rng = SplitMix64(0x0021_0004);
    let mut changed = 0;
    for i in 0..2000 {
        let c = [0; 3].map(|_| rng.range(-60, 59) * FIXED_ONE + rng.range(-128, 127));
        let r = rng.range(FIXED_ONE, 7 * FIXED_ONE);
        let m = |rng: &mut SplitMix64| rng.range(1, 3) as MaterialId;
        let mode = match rng.range(0, 3) {
            0 => Mode::Carve,
            1 => Mode::Fill(m(&mut rng)),
            _ => Mode::Replace {
                from: m(&mut rng),
                to: m(&mut rng),
            },
        };
        let op = if rng.range(0, 3) == 0 {
            let h = [0; 3].map(|_| rng.range(0, 6 * FIXED_ONE));
            EditOp::box_(
                Fixed3([0, 1, 2].map(|k| c[k] - h[k])),
                Fixed3([0, 1, 2].map(|k| c[k] + h[k])),
                mode,
            )
        } else {
            EditOp::sphere(Fixed3(c), r, mode)
        };
        let expected = reference_apply(&world, &op);
        assert_eq!(writer.apply(&op), expected.result, "op {i}: {op:?}");
        if let Some((lo, hi)) = expected.bounds {
            assert!(
                materials_in(&world, lo, hi) == expected.after,
                "op {i}: voxels differ from the reference after {op:?}"
            );
        }
        if let Ok(r) = &expected.result {
            assert_canonical(&world, &r.touched, i);
            changed += usize::from(!r.changed_from.is_empty());
        }
    }
    let st = world.packed_stats();
    println!("{changed} of 2000 ops changed voxels; {st:?}");
    assert!(changed >= 1000, "{changed} ops changed voxels");
    assert!(
        st.class_changes > 0 && st.entries_removed > 0 && st.renames > 0,
        "{st:?}"
    );
}

/// The brick at slot 0 of a one-chunk world, and its palette.
fn brick0(world: &World) -> (Option<svet_world::packed::PackedClass>, Vec<MaterialId>) {
    let chunk = world.store().get(ChunkCoord([0, 0, 0])).unwrap();
    let chunk = chunk.read().unwrap();
    let b = chunk.brick(0);
    let palette = match b {
        Brick::Full(p) => p.palette(),
        Brick::Uniform(m) => vec![*m],
    };
    (b.class(), palette)
}

/// The voxel box `lo..=hi` as an op.
fn voxel_box(lo: [i32; 3], hi: [i32; 3], mode: Mode) -> EditOp {
    EditOp::box_(
        Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE + FIXED_ONE - 1)),
        mode,
    )
}

/// A fill inserts a palette entry and grows the class, a replace whose `from` voxels all lie
/// in the shape renames the entry with no plane written, and a carve of every voxel of an
/// entry removes it and shrinks the class.
#[test]
fn entries_are_inserted_renamed_and_removed() {
    let mut table = MaterialTable::new();
    for i in 1..=7u16 {
        table.push(Material::named(format!("m{i}")));
    }
    // Brick 0: layers z 0..4 of material 3, the rest air.
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| {
            if v.iter().all(|&c| c < 8) && v[2] < 4 {
                3
            } else {
                AIR
            }
        }),
        &table,
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    assert_eq!(
        brick0(&world),
        (Some(svet_world::packed::PackedClass::Mask), vec![3])
    );

    // Fill 7 into layer 4: 64 air voxels.
    let r = writer
        .apply(&voxel_box([0, 0, 4], [7, 7, 4], Mode::Fill(7)))
        .unwrap();
    assert_eq!(r.changed_from, [(AIR, 64)]);
    assert_eq!(
        brick0(&world),
        (Some(svet_world::packed::PackedClass::Plane1), vec![3, 7])
    );
    let s0 = world.packed_stats();
    assert_eq!(s0.class_changes, 1);

    // Replace 3 by 2 over the whole brick: a rename, the palette [2, 7].
    let r = writer
        .apply(&voxel_box(
            [0, 0, 0],
            [7, 7, 7],
            Mode::Replace { from: 3, to: 2 },
        ))
        .unwrap();
    assert_eq!(r.changed_from, [(3, 256)]);
    assert_eq!(
        brick0(&world),
        (Some(svet_world::packed::PackedClass::Plane1), vec![2, 7])
    );
    let s1 = world.packed_stats();
    assert_eq!(s1.renames - s0.renames, 1);
    assert_eq!(s1.class_changes, s0.class_changes);

    // Carve every 7: the entry goes and the brick is mask-only again.
    let r = writer
        .apply(&voxel_box([0, 0, 4], [7, 7, 4], Mode::Carve))
        .unwrap();
    assert_eq!(r.changed_from, [(7, 64)]);
    assert_eq!(
        brick0(&world),
        (Some(svet_world::packed::PackedClass::Mask), vec![2])
    );
    let s2 = world.packed_stats();
    assert_eq!(s2.entries_removed - s1.entries_removed, 1);
    assert_eq!(s2.class_changes - s1.class_changes, 1);
}

/// A sphere of radius `i64::MAX` is refused before any arithmetic, in every build profile,
/// and the world is unchanged.
#[test]
fn an_out_of_range_radius_is_refused_and_changes_nothing() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let before = world_hash(&world);
    assert_eq!(
        writer.apply(&EditOp::sphere(Fixed3([0; 3]), i64::MAX, Mode::Carve)),
        Err(EditError::OutOfRange {
            what: Field::Radius
        })
    );
    assert_eq!(
        writer.apply(&EditOp::sphere(Fixed3([0; 3]), i64::MIN, Mode::Carve)),
        Err(EditError::OutOfRange {
            what: Field::Radius
        })
    );
    assert_eq!(
        writer.apply(&EditOp::capsule(
            Fixed3([0; 3]),
            Fixed3([256, 0, i64::MAX]),
            256,
            Mode::Carve
        )),
        Err(EditError::OutOfRange { what: Field::Coord })
    );
    assert_eq!(
        writer.apply(&EditOp::box_(
            Fixed3([0; 3]),
            Fixed3([i64::MIN, 0, 0]),
            Mode::Fill(2)
        )),
        Err(EditError::OutOfRange { what: Field::Coord })
    );
    // In range, but its voxel bounds span 2^23 + 1 voxels per axis.
    assert_eq!(
        writer.apply(&EditOp::sphere(Fixed3([0; 3]), 1 << 30, Mode::Carve)),
        Err(EditError::OutOfRange {
            what: Field::EditExtent
        })
    );
    assert_eq!(world_hash(&world), before);
}

/// An edit spanning `edit_axis_max` (1 024) voxels on an axis passes the check and reaches
/// the residency walk; one voxel more is refused before it.
#[test]
fn the_edit_extent_is_checked_before_the_residency_walk() {
    let (mut writer, _residency) = World::new(&test_table()).into_writer();
    let box_ = |x: i64| {
        EditOp::box_(
            Fixed3([0; 3]),
            Fixed3([x, 1024 * 256, 1024 * 256]),
            Mode::Carve,
        )
    };
    assert!(
        matches!(
            writer.apply(&box_(1024 * 256)),
            Err(EditError::NotResident(_))
        ),
        "{:?}",
        writer.apply(&box_(1024 * 256))
    );
    assert_eq!(
        writer.apply(&box_(1025 * 256)),
        Err(EditError::OutOfRange {
            what: Field::EditExtent
        })
    );
}

/// A reversed box within range is not refused: it holds no centre and changes nothing.
#[test]
fn a_reversed_box_in_range_is_an_empty_edit() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let before = world_hash(&world);
    let r = writer
        .apply(&EditOp::box_(
            Fixed3([10 * 256; 3]),
            Fixed3([-10 * 256; 3]),
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(r, EditResult::default());
    assert_eq!(world_hash(&world), before);
}

/// The edit bench's `worst` ops: 100 radius-10 carves at distinct seeded voxels within ±100
/// of the origin, on a solid world over chunks `[-2, 2)^3`.
fn worst_ops() -> Vec<EditOp> {
    let mut out: Vec<[i32; 3]> = Vec::new();
    let mut state = 0x5EED_0004u64;
    while out.len() < 100 {
        let v = [0; 3].map(|_| {
            state = svet_world::hash::mix64(state);
            (state % 201) as i32 - 100
        });
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out.into_iter()
        .map(|v| EditOp::sphere(center_of_voxel(v), 10 * FIXED_ONE, Mode::Carve))
        .collect()
}

/// Every brick-edit of the `worst` ops that reaches the row write, in op order, with its 64
/// row spans: the count and the hash of the spans are pinned, so a change to how the op path
/// solves or clips spans that moves a single row shows here.
#[test]
fn the_worst_ops_capture_the_pinned_row_spans() {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([-2, -2, -2], [2, 2, 2]),
        &UniformSource(rock),
        &table,
    )
    .into_writer();
    let mut captured = Vec::new();
    for op in worst_ops() {
        writer.apply_capturing(&op, &mut captured).unwrap();
    }
    let mut h = Fnv1a::default();
    for edit in &captured {
        for &(x0, x1) in &edit.spans {
            h.write(&[x0, x1]);
        }
    }
    assert_eq!(
        (captured.len(), h.0),
        (2721, 0x7a19_1902_796c_af86),
        "captured {} brick-edits, spans hash {:#018x}",
        captured.len(),
        h.0
    );
}

/// The diagonal capsule of the span-allocation test: from voxel centre `(4, 4, 4)` along
/// `(577, 577, 577)` (999.4 voxels), radius 2, carved through solid rock over chunks
/// `[0, 10)^3`.
fn long_diagonal() -> (WorldWriter, EditOp) {
    let (writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [10, 10, 10]),
        &UniformSource(3),
        &test_table(),
    )
    .into_writer();
    let a = center_of_voxel([4, 4, 4]);
    let b = Fixed3(a.0.map(|v| v + 577 * FIXED_ONE));
    (writer, EditOp::capsule(a, b, 2 * FIXED_ONE, Mode::Carve))
}

/// Brick rows `(by, bz)` of `lo..=hi` that the capsule from `a` to `b` (voxel units) of
/// radius `r` can reach, counted loosely: those whose `y` and `z` ranges, widened by `r + 1`,
/// the segment crosses at a common parameter. Every brick row the capsule meets is counted.
fn brick_rows_near(a: [f64; 3], b: [f64; 3], r: f64, lo: [i32; 3], hi: [i32; 3]) -> usize {
    let span = |k: usize, v0: f64, v1: f64| -> Option<(f64, f64)> {
        let d = b[k] - a[k];
        if d == 0.0 {
            return (a[k] >= v0 && a[k] <= v1).then_some((0.0, 1.0));
        }
        let (t0, t1) = ((v0 - a[k]) / d, (v1 - a[k]) / d);
        Some((t0.min(t1).max(0.0), t0.max(t1).min(1.0)))
    };
    let mut n = 0;
    for bz in lo[2].div_euclid(8)..=hi[2].div_euclid(8) {
        for by in lo[1].div_euclid(8)..=hi[1].div_euclid(8) {
            let w = r + 1.0;
            let ty = span(1, f64::from(by * 8) - w, f64::from(by * 8 + 8) + w);
            let tz = span(2, f64::from(bz * 8) - w, f64::from(bz * 8 + 8) + w);
            if let (Some((y0, y1)), Some((z0, z1))) = (ty, tz)
                && y0.max(z0) <= y1.min(z1)
            {
                n += 1;
            }
        }
    }
    n
}

/// A capsule of length 999.4 voxels and radius 2 along the space diagonal through solid
/// rock: its voxel bounds span `582 x 582` rows `(y, z)`, and it allocates spans only for the
/// brick rows it reaches, 64 each. The result is the one the whole-bounds allocation gave
/// (pinned from it).
#[test]
fn a_long_diagonal_capsule_allocates_spans_only_for_the_brick_rows_it_reaches() {
    let (mut writer, op) = long_diagonal();
    let world = std::sync::Arc::clone(writer.world());
    let (lo, hi) = op.shape.voxel_bounds().unwrap();
    let rows = (hi[1] - lo[1] + 1) * (hi[2] - lo[2] + 1);
    assert_eq!(rows, 582 * 582);
    let (r, entries) = writer.apply_counting_spans(&op).unwrap();
    let near = brick_rows_near(
        [4.5; 3],
        [581.5; 3],
        2.0,
        lo.map(|v| v as i32),
        hi.map(|v| v as i32),
    );
    println!("{entries} span entries for {near} reachable brick rows; {rows} rows in the bounds");
    assert!(entries <= 64 * near, "{entries} entries, {near} brick rows");
    assert!(
        entries * 16 < rows as usize,
        "{entries} entries of {rows} rows"
    );

    assert_eq!(r.changed_from, [(3, 10996)]);
    assert_eq!(r.touched.len(), 64);
    assert_eq!(
        r.aabb,
        Some((VoxelCoord([2, 2, 2]), VoxelCoord([583, 583, 583])))
    );
    let mut h = 0u64;
    for c in &r.touched {
        h = svet_world::hash::mix64(
            h ^ (c.0[0] as u64) ^ ((c.0[1] as u64) << 21) ^ ((c.0[2] as u64) << 42),
        );
    }
    assert_eq!(h, 0xac65_8493_f64b_99ea);
    assert_eq!(world.voxel_hash(), 0x2b8d_1391_b1a8_0d45);
}

/// Two carves on one chunk between two pulls give a reader one chunk to upload: the change
/// feed (`World::changes`) holds the chunk once, and its bricks are the union of what each
/// carve changes alone on a fresh world, so the one upload carries both.
#[test]
fn two_carves_on_one_chunk_upload_once() {
    use svet_world::layout::{Bricks, ChangeCursor, ChunkState};
    let at = |v: [i32; 3]| EditOp::sphere(center_of_voxel(v), 5 * FIXED_ONE, Mode::Carve);
    let carves = [at([20, 20, 20]), at([30, 24, 20])];
    let fresh = || {
        let (writer, _residency) = solid3_world().into_writer();
        let mut cursor = ChangeCursor::new();
        while writer.world().changes(&mut cursor, usize::MAX).more {}
        (writer, cursor)
    };
    let one = ChunkCoord([0, 0, 0]);
    let slots = |bricks: Bricks| -> Vec<usize> {
        let Bricks::Union(mask) = bricks else {
            panic!("an edit's change names its bricks: {bricks:?}");
        };
        (0..mask.len() * 64)
            .filter(|&s| mask[s / 64] & (1 << (s % 64)) != 0)
            .collect()
    };

    let mut union = Vec::new();
    for op in &carves {
        let (mut alone, mut cursor) = fresh();
        let r = alone.apply(op).unwrap();
        assert_eq!(r.touched, [one], "each carve stays in chunk 0");
        let ch = alone.world().changes(&mut cursor, usize::MAX);
        assert_eq!(ch.entries.len(), 1, "{ch:?}");
        union.extend(slots(ch.entries[0].bricks));
    }
    union.sort_unstable();
    let distinct = union.len();
    union.dedup();
    assert!(distinct > union.len(), "the carves share a brick");

    let (mut writer, mut cursor) = fresh();
    for op in &carves {
        writer.apply(op).unwrap();
    }
    let ch = writer.world().changes(&mut cursor, usize::MAX);
    assert_eq!(ch.entries.len(), 1, "one pull holds the chunk once: {ch:?}");
    assert!(!ch.more && !ch.removals_lost, "{ch:?}");
    let e = ch.entries[0];
    assert_eq!((e.chunk, e.state), (one, ChunkState::Full));
    assert_eq!(
        slots(e.bricks),
        union,
        "the one upload carries both carves' bricks"
    );
    assert_eq!(
        writer.world().changes(&mut cursor, usize::MAX),
        Default::default()
    );
}

/// Plan 0170 Phase 1: appending 12 runtime palette rows assigns sequential `MaterialId`s without
/// mutating existing rows, rejects any batch past `MAX_MATERIALS` atomically, and round-trips
/// bit-identically through `LogFile` save and replay.
#[test]
fn append_materials_assigns_sequential_ids_enforces_cap_and_replays_bit_identically() {
    let base_world = solid3_world();
    let initial_len = base_world.materials().len();
    assert_eq!(initial_len, 6);
    let initial_rows = base_world.materials().rows().to_vec();

    let (mut writer, _residency) = base_world.into_writer();
    let world = std::sync::Arc::clone(writer.world());

    let batch: Vec<Material> = (0..12)
        .map(|i| Material {
            albedo: [
                (i as f32 + 1.0) / 13.0,
                1.0 - (i as f32) / 15.0,
                ((i * 3) % 11) as f32 / 11.0,
            ],
            roughness: 0.25 + 0.05 * i as f32,
            emission: if i == 3 { [0.0, 2.5, 0.5] } else { [0.0; 3] },
            hardness: 150 + i as u16 * 25,
            flags: if i == 7 {
                MaterialFlags::TRANSLUCENT
            } else {
                MaterialFlags::empty()
            },
            acoustic: [0.1, 0.2, 0.0],
            payload: 1000 + i as u64,
            opacity: if i == 7 { 0.5 } else { 1.0 },
            liquid: None,
            ..Material::named(format!("vox_palette_{i}"))
        })
        .collect();

    let ids = writer
        .append_materials(&batch)
        .expect("12 rows fit under MAX_MATERIALS");
    let expected_ids: Vec<MaterialId> = (0..12).map(|i| (initial_len + i) as MaterialId).collect();
    assert_eq!(ids, expected_ids);
    assert_eq!(world.materials().len(), initial_len + 12);
    assert_eq!(&world.materials().rows()[..initial_len], &initial_rows[..]);
    assert_eq!(&world.materials().rows()[initial_len..], &batch[..]);
    assert_eq!(world.appended_materials(), batch);

    // Stamp a prefab using newly appended emissive + glass + albedo rows and log it.
    let mut voxels = vec![AIR; 4 * 4 * 4];
    for (idx, v) in voxels.iter_mut().enumerate() {
        *v = ids[idx % ids.len()];
    }
    let prefab = std::sync::Arc::new(Prefab::new([4, 4, 4], voxels, None));
    let mut prefabs = PrefabRegistry::new();
    let pid = prefabs.register(std::sync::Arc::clone(&prefab)).unwrap();
    let stamp_op = Op::Stamp {
        prefab: pid,
        origin: VoxelCoord([10, 10, 10]),
        rot: Rot::IDENTITY,
        policy: StampPolicy::Overwrite,
        region: None,
    };
    let live_res = stamp_op
        .apply(&mut writer, &prefabs)
        .expect("stamp applies");
    assert_eq!(live_res.as_edit().unwrap().changed_from, [(3, 64)]);

    let mut ops = OpLog::new();
    ops.push(1, stamp_op);
    let save = LogFile {
        seed: 7,
        source_version: 1,
        extent: world.extent(),
        ops,
        inputs: InputLog::new(),
        prefabs: prefabs.subset([pid]),
        materials: world.appended_materials(),
    };
    let encoded = save.encode();
    let decoded = LogFile::decode(&encoded).expect("format 4 log file decodes");
    assert_eq!(decoded, save);
    assert_eq!(decoded.materials, batch);

    // Replay onto a fresh world: materials, voxels, and edit results match bit-for-bit.
    let (mut replay_writer, _residency) = solid3_world().into_writer();
    let replayed = std::sync::Arc::clone(replay_writer.world());
    let replay_results = replay_writer
        .replay_file(&decoded)
        .expect("replay_file succeeds");
    assert_eq!(replay_results, vec![Ok(live_res)]);
    assert_eq!(replayed.voxel_hash(), world.voxel_hash());
    assert_eq!(replayed.materials().rows(), world.materials().rows());
    assert_eq!(replayed.appended_materials(), world.appended_materials());

    // Capacity boundary: reject a batch crossing MAX_MATERIALS atomically without partial mutation.
    let remaining = MAX_MATERIALS - world.materials().len();
    let too_many: Vec<Material> = (0..remaining + 1)
        .map(|i| Material::named(format!("overflow_{i}")))
        .collect();
    let before_len = world.materials().len();
    assert_eq!(
        writer.append_materials(&too_many),
        Err(EditError::MaterialCapacity {
            current: before_len as u32,
            requested: (remaining + 1) as u32,
            limit: MAX_MATERIALS as u32,
        })
    );
    assert_eq!(
        world.materials().len(),
        before_len,
        "refused append must not mutate the table"
    );

    // Exact fill to MAX_MATERIALS succeeds, and one more row fails atomically.
    let fill: Vec<Material> = (0..remaining)
        .map(|i| Material::named(format!("fill_{i}")))
        .collect();
    let fill_ids = writer
        .append_materials(&fill)
        .expect("exact fill to MAX_MATERIALS succeeds");
    assert_eq!(fill_ids.len(), remaining);
    assert_eq!(world.materials().len(), MAX_MATERIALS);
    assert_eq!(
        writer.append_materials(&[Material::named("one_past")]),
        Err(EditError::MaterialCapacity {
            current: MAX_MATERIALS as u32,
            requested: 1,
            limit: MAX_MATERIALS as u32,
        })
    );
    assert_eq!(world.materials().len(), MAX_MATERIALS);
}

/// Plan 0034 Fix 3: `Mode::Carve` spares `LIQUID`, floods underwater cavities and shoreline
/// dike breaches up to the local liquid surface height, and caps oversized dry caverns
/// deterministically at `MAX_HYDROSTATIC_FLOOD`.
#[test]
fn liquid_carve_spares_water_and_floods_cavities_deterministically() {
    let mut table = MaterialTable::new();
    let sand = table.push(Material::named("sand"));
    let water = table.push(Material::liquid("water", LiquidOptics::default()));
    assert!(table.has_liquid());

    // 1. Open water carve changes 0 voxels; underwater lakebed carve floods with water and
    // reports `(sand, N)` without double-counting `AIR`.
    let (mut writer, _res) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[_, _, z]: [i32; 3]| {
            if z < 10 {
                sand
            } else if z < 26 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let before_open = world.voxel_hash();
    let open = writer
        .apply(&voxel_box([12, 12, 14], [15, 15, 20], Mode::Carve))
        .unwrap();
    assert_eq!(open, EditResult::default());
    assert_eq!(world.voxel_hash(), before_open);

    let bed = writer
        .apply(&voxel_box([12, 12, 7], [15, 15, 9], Mode::Carve))
        .unwrap();
    assert_eq!(bed.changed_from, [(sand, 4 * 4 * 3)]);
    assert_eq!(bed.touched, [ChunkCoord([0, 0, 0])]);
    for z in 7..=9 {
        for y in 12..=15 {
            for x in 12..=15 {
                assert_eq!(world.material_at([x, y, z]), Some(water), "{x},{y},{z}");
            }
        }
    }

    // 2. Shoreline dike breach into a dry pit: z <= water_z floods; z > water_z stays dry AIR.
    let (mut writer, _res) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if x < 16 {
                if z < 10 {
                    sand
                } else if z <= 17 {
                    water
                } else {
                    AIR
                }
            } else if x <= 17 {
                if z < 24 { sand } else { AIR }
            } else if (18..=25).contains(&x) && (16..=23).contains(&y) {
                if z < 12 { sand } else { AIR }
            } else if z < 24 {
                sand
            } else {
                AIR
            }
        }),
        &table,
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let breach = writer
        .apply(&voxel_box([16, 18, 15], [17, 19, 20], Mode::Carve))
        .unwrap();
    assert_eq!(breach.changed_from, [(AIR, 384), (sand, 24)]);
    assert_eq!(
        breach.aabb,
        Some((VoxelCoord([16, 16, 12]), VoxelCoord([25, 23, 20])))
    );
    for z in 15..=20 {
        for y in 18..=19 {
            for x in 16..=17 {
                let want = if z <= 17 { water } else { AIR };
                assert_eq!(world.material_at([x, y, z]), Some(want), "dike {x},{y},{z}");
            }
        }
    }
    for z in 12..=23 {
        for y in 16..=23 {
            for x in 18..=25 {
                let want = if z <= 17 { water } else { AIR };
                assert_eq!(world.material_at([x, y, z]), Some(want), "pit {x},{y},{z}");
            }
        }
    }

    // 3. Deterministic cap at MAX_HYDROSTATIC_FLOOD on an oversized dry cavern spanning two chunks.
    let make_cavern = || {
        World::generate(
            ChunkExtent::new([0, 0, 0], [2, 1, 1]),
            &FnSource(move |[x, y, z]: [i32; 3]| {
                if x < 60 {
                    if z <= 40 { water } else { AIR }
                } else if x == 60 {
                    sand
                } else if (61..124).contains(&x) && (4..60).contains(&y) && (4..40).contains(&z) {
                    AIR
                } else {
                    sand
                }
            }),
            &table,
        )
    };
    let op = voxel_box([60, 20, 20], [60, 21, 21], Mode::Carve);
    let (mut w1, _r1) = make_cavern().into_writer();
    let (mut w2, _r2) = make_cavern().into_writer();
    let r1 = w1.apply(&op).unwrap();
    let r2 = w2.apply(&op).unwrap();
    assert_eq!(r1, r2, "capped hydrostatic flood must be deterministic");
    assert_eq!(w1.world().voxel_hash(), w2.world().voxel_hash());
    let air_flooded = r1
        .changed_from
        .iter()
        .find(|&&(m, _)| m == AIR)
        .map_or(0, |&(_, n)| n);
    let sand_carved = r1
        .changed_from
        .iter()
        .find(|&&(m, _)| m == sand)
        .map_or(0, |&(_, n)| n);
    assert_eq!(sand_carved, 4);
    assert_eq!(
        (air_flooded + sand_carved) as usize,
        MAX_HYDROSTATIC_FLOOD,
        "total flooded voxels capped at MAX_HYDROSTATIC_FLOOD"
    );
    assert_eq!(r1.touched, [ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0])]);
}

/// `Mode::Fill` with a solid displaces `LIQUID` (tallying displaced liquid under
/// `changed_from`), and `support`/`drop_region` treat `LIQUID` as non-supporting.
#[test]
fn liquid_fill_displaces_water_and_collapse_drops_through_it() {
    let mut table = MaterialTable::new();
    let sand = table.push(Material::named("sand"));
    let rock = table.push(Material::named("rock"));
    let water = table.push(Material::liquid("water", LiquidOptics::default()));

    let (mut writer, _res) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 {
                sand
            } else if (16..24).contains(&x) && (16..24).contains(&y) && (24..32).contains(&z) {
                rock
            } else if z < 24 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());

    let fill = writer
        .apply(&voxel_box([4, 4, 22], [7, 7, 25], Mode::Fill(rock)))
        .unwrap();
    // z = 22, 23 are water (32 voxels); z = 24, 25 are AIR (32 voxels).
    assert_eq!(fill.changed_from, [(AIR, 32), (water, 32)]);
    for z in 22..=25 {
        for y in 4..=7 {
            for x in 4..=7 {
                assert_eq!(world.material_at([x, y, z]), Some(rock), "{x},{y},{z}");
            }
        }
    }

    let grid = CoarseGrid::build(&world);
    let slab = CellCoord([2, 2, 3]);
    let regions = find_unsupported(
        &world,
        &grid,
        &SupportSettings::DEFAULT,
        &Anchors::default(),
        &[slab],
    );
    assert_eq!(regions.len(), 1, "slab over water must be unsupported");
    assert_eq!(regions[0].cells, [slab]);
    assert_eq!(regions[0].counts, [(rock, 512)]);

    let drop_res = writer.drop_region(&[slab], 64).unwrap();
    assert_eq!(
        drop_res.dropped, 16,
        "slab falls through 16 voxels of water"
    );
    assert_eq!(drop_res.moved, [(rock, 512)]);
    assert_eq!(world.material_at([18, 18, 28]), Some(AIR));
    assert_eq!(world.material_at([18, 18, 12]), Some(rock));
    assert_eq!(world.material_at([10, 10, 12]), Some(water));
}

/// Plan 0194 Phase 1: `EditOp::sphere(..., Mode::Carve).with_ragged(7)` leaves deterministic
/// `1..=2`-voxel stepped masonry teeth strictly inside the outer `2`-voxel boundary annulus,
/// carves the entire inner core `d <= r - 2`, returns exact `EditResult` per-material counts
/// matching the voxel diff, and works across `Sphere`, `Box_` and `Capsule`.
#[test]
fn ragged_carve_leaves_stepped_boundary_teeth_and_exact_edit_result() {
    let table = test_table();
    // Stratified wall world: material 1 on z even, material 2 on z odd, material 3 on x >= 32.
    let make_world = || {
        World::generate(
            ChunkExtent::new([0, 0, 0], [1, 1, 1]),
            &FnSource(|[x, _, z]: [i32; 3]| {
                if x >= 32 {
                    3
                } else if z & 1 == 0 {
                    1
                } else {
                    2
                }
            }),
            &table,
        )
    };

    let c = center_of_voxel([32, 32, 32]);
    let r = 8 * FIXED_ONE;
    let smooth = EditOp::sphere(c, r, Mode::Carve);
    let ragged7 = smooth.with_ragged(7);
    let ragged9 = smooth.with_ragged(9);

    let (mut w_smooth, _rs) = make_world().into_writer();
    let (mut w_a, _ra) = make_world().into_writer();
    let (mut w_b, _rb) = make_world().into_writer();
    let (mut w_other, _ro) = make_world().into_writer();

    let before_snap: Vec<MaterialId> = (0..64 * 64 * 64i32)
        .map(|i| {
            let x = i % 64;
            let y = (i / 64) % 64;
            let z = i / (64 * 64);
            w_a.world().material_at([x, y, z]).unwrap()
        })
        .collect();

    let res_smooth = w_smooth.apply(&smooth).unwrap();
    let res_a = w_a.apply(&ragged7).unwrap();
    let res_b = w_b.apply(&ragged7).unwrap();
    let res_other = w_other.apply(&ragged9).unwrap();

    // Determinism and seed sensitivity.
    assert_eq!(res_a, res_b);
    assert_eq!(w_a.world().voxel_hash(), w_b.world().voxel_hash());
    assert_ne!(w_a.world().voxel_hash(), w_smooth.world().voxel_hash());
    assert_ne!(w_a.world().voxel_hash(), w_other.world().voxel_hash());
    assert_ne!(res_a.changed_from, res_other.changed_from);

    // Exact voxel-diff verification against `EditResult::changed_from` and `aabb`, plus
    // annulus/teeth checks: every voxel with `d <= r - 2` is carved, zero voxels with `d > r`
    // are carved, and both 1-voxel (`r - 1 < d <= r`) and 2-voxel (`r - 2 < d <= r - 1`)
    // protruding masonry teeth remain uncut inside the boundary shell.
    let mut diff_counts = std::collections::BTreeMap::<MaterialId, u32>::new();
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    let (mut teeth_1, mut teeth_2, mut outer_carved, mut inner_core) = (0u32, 0u32, 0u32, 0u32);
    let r_fp = i128::from(r);
    let r1_fp = i128::from(r - FIXED_ONE);
    let r2_fp = i128::from(r - 2 * FIXED_ONE);
    for z in 0..64i32 {
        for y in 0..64i32 {
            for x in 0..64i32 {
                let idx = x as usize + 64 * (y as usize + 64 * z as usize);
                let before = before_snap[idx];
                let after = w_a.world().material_at([x, y, z]).unwrap();
                let dx = i128::from(center_of_voxel([x, y, z]).0[0] - c.0[0]);
                let dy = i128::from(center_of_voxel([x, y, z]).0[1] - c.0[1]);
                let dz = i128::from(center_of_voxel([x, y, z]).0[2] - c.0[2]);
                let d2 = dx * dx + dy * dy + dz * dz;
                if after != before {
                    assert_eq!(after, AIR);
                    assert!(d2 <= r_fp * r_fp, "ragged carved outside smooth sphere");
                    if d2 > r1_fp * r1_fp {
                        outer_carved += 1;
                    }
                    *diff_counts.entry(before).or_default() += 1;
                    for (k, v) in [x, y, z].into_iter().enumerate() {
                        lo[k] = lo[k].min(v);
                        hi[k] = hi[k].max(v);
                    }
                } else if d2 <= r2_fp * r2_fp {
                    panic!("inner core voxel ({x},{y},{z}) was not carved");
                } else if d2 <= r1_fp * r1_fp {
                    teeth_2 += 1;
                } else if d2 <= r_fp * r_fp {
                    teeth_1 += 1;
                }
                if d2 <= r2_fp * r2_fp {
                    inner_core += 1;
                }
            }
        }
    }
    let expected: Vec<(MaterialId, u32)> = diff_counts.into_iter().collect();
    assert_eq!(res_a.changed_from, expected);
    assert_eq!(res_a.aabb, Some((VoxelCoord(lo), VoxelCoord(hi))));
    let smooth_total: u32 = res_smooth.changed_from.iter().map(|&(_, n)| n).sum();
    let ragged_total: u32 = res_a.changed_from.iter().map(|&(_, n)| n).sum();
    assert!(inner_core > 0);
    assert!(
        outer_carved > 0,
        "some outer-shell blocks must carve cleanly to r"
    );
    assert!(teeth_1 > 0, "expected 1-voxel stepped boundary teeth");
    assert!(teeth_2 > 0, "expected 2-voxel stepped boundary teeth");
    assert!(
        ragged_total < smooth_total && ragged_total > inner_core,
        "ragged total {ragged_total} should lie strictly between inner core {inner_core} and smooth {smooth_total}"
    );

    // Box and Capsule ragged carves also stay strict subsets of their smooth shapes and
    // leave boundary teeth.
    let box_op = voxel_box([16, 16, 16], [28, 28, 28], Mode::Carve);
    let cap_op = EditOp::capsule(
        center_of_voxel([16, 40, 32]),
        center_of_voxel([44, 40, 32]),
        5 * FIXED_ONE,
        Mode::Carve,
    );
    for op in [box_op, cap_op] {
        let (mut ws, _) = make_world().into_writer();
        let (mut wr, _) = make_world().into_writer();
        let rs = ws.apply(&op).unwrap();
        let rr = wr.apply(&op.with_ragged(11)).unwrap();
        let ns: u32 = rs.changed_from.iter().map(|&(_, n)| n).sum();
        let nr: u32 = rr.changed_from.iter().map(|&(_, n)| n).sum();
        assert!(nr > 0 && nr < ns, "expected ragged {nr} < smooth {ns}");
    }
}
