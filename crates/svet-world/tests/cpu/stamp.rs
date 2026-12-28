//! Prefabs and stamping: rotations, content ids, runtime and generation-time stamps vs edit ops.

use crate::support;

use std::collections::HashSet;
use std::sync::Arc;

use support::*;
use svet_world::*;

/// The tripod: material 5 at (0,0,0), (1,0,0), (2,0,0), (0,1,0), (0,0,1), (0,0,2), (0,0,3),
/// masked to those seven voxels, size (3, 2, 4). Arms of lengths 2, 1 and 3 along x, y and z
/// give it no rotational symmetry.
fn tripod() -> Prefab {
    let size = [3u32, 2, 4];
    let solid = [
        [0, 0, 0],
        [1, 0, 0],
        [2, 0, 0],
        [0, 1, 0],
        [0, 0, 1],
        [0, 0, 2],
        [0, 0, 3],
    ];
    let n = 3 * 2 * 4;
    let mut voxels = vec![AIR; n];
    let mut mask = vec![0u64; 1];
    for p in solid {
        let i = (p[0] + 3 * (p[1] + 2 * p[2])) as usize;
        voxels[i] = 5;
        mask[0] |= 1 << i;
    }
    Prefab::new(size, voxels, Some(mask))
}

/// Every written voxel of `p` as (local, material), x fastest.
fn written(p: &Prefab) -> Vec<([i32; 3], MaterialId)> {
    let s = p.size().map(|v| v as i32);
    let mut out = Vec::new();
    for z in 0..s[2] {
        for y in 0..s[1] {
            for x in 0..s[0] {
                if let Some(m) = p.get([x, y, z]) {
                    out.push(([x, y, z], m));
                }
            }
        }
    }
    out
}

#[test]
fn prefab_get_follows_the_mask_and_id_follows_the_contents() {
    let t = tripod();
    assert_eq!(t.size(), [3, 2, 4]);
    assert_eq!(t.get([0, 0, 0]), Some(5));
    assert_eq!(t.get([0, 0, 3]), Some(5));
    assert_eq!(t.get([1, 1, 0]), None, "mask clear");
    assert_eq!(t.get([3, 0, 0]), None, "outside the box");
    assert_eq!(t.get([-1, 0, 0]), None, "outside the box");
    assert_eq!(t.written_count(), 7);
    assert_eq!(tripod().id(), t.id());

    // A `None` mask writes every voxel and equals the explicit all-ones mask.
    let all = Prefab::new([2, 2, 2], vec![7; 8], None);
    assert_eq!(all.get([1, 1, 1]), Some(7));
    assert_eq!(all.written_count(), 8);
    assert_eq!(
        all.id(),
        Prefab::new([2, 2, 2], vec![7; 8], Some(vec![0xff])).id()
    );

    // Contents that differ in one voxel, or in one mask bit, have different ids.
    let mut v = vec![7; 8];
    v[3] = 6;
    assert_ne!(Prefab::new([2, 2, 2], v, None).id(), all.id());
    assert_ne!(
        Prefab::new([2, 2, 2], vec![7; 8], Some(vec![0x7f])).id(),
        all.id()
    );
}

#[test]
fn rot_has_24_distinct_proper_rotations_closed_under_composition() {
    let all: Vec<Rot> = Rot::all().collect();
    assert_eq!(all.len(), 24);
    assert_eq!(all.iter().copied().collect::<HashSet<_>>().len(), 24);
    assert_eq!(all[0], Rot::IDENTITY);
    let set: HashSet<Rot> = all.iter().copied().collect();
    for &r in &all {
        assert_eq!(r.determinant(), 1, "{r:?}");
        assert_eq!(r.then(r.inverse()), Rot::IDENTITY, "{r:?}");
        assert_eq!(r.inverse().then(r), Rot::IDENTITY, "{r:?}");
        for &o in &all {
            let p = r.then(o);
            assert!(set.contains(&p), "{r:?} then {o:?}");
            let v = [1, 20, 300];
            assert_eq!(p.apply(v), o.apply(r.apply(v)));
        }
    }
    // Same order on every call.
    assert_eq!(Rot::all().collect::<Vec<_>>(), all);

    assert_eq!(Rot::Z90.apply([1, 2, 3]), [-2, 1, 3]);
    assert_eq!(Rot::IDENTITY.apply([1, 2, 3]), [1, 2, 3]);
    assert_eq!(Rot::Z90.then(Rot::Z90).apply([1, 2, 3]), [-1, -2, 3]);
    assert_eq!(Rot::from_rows([1, 0, 2], [false; 3]), None, "a reflection");
    assert_eq!(
        Rot::from_rows([0, 0, 2], [false; 3]),
        None,
        "not a permutation"
    );
    assert_eq!(
        Rot::from_rows([1, 0, 2], [true, false, false]),
        Some(Rot::Z90)
    );
}

#[test]
fn tripod_rotations_are_all_distinct_and_z90_lands_where_expected() {
    let t = tripod();
    let ids: HashSet<u64> = Rot::all().map(|r| t.rotated(r).id()).collect();
    assert_eq!(ids.len(), 24);

    let z = t.rotated(Rot::Z90);
    assert_eq!(z.size(), [2, 3, 4]);
    assert_eq!(
        written(&z),
        vec![
            ([0, 0, 0], 5),
            ([1, 0, 0], 5),
            ([1, 1, 0], 5),
            ([1, 2, 0], 5),
            ([1, 0, 1], 5),
            ([1, 0, 2], 5),
            ([1, 0, 3], 5),
        ]
    );
    assert_eq!(t.rotated(Rot::IDENTITY), t);
    for r in Rot::all() {
        assert_eq!(t.rotated(r).rotated(r.inverse()), t, "{r:?}");
    }
}

#[test]
fn vault_is_a_shell_around_air() {
    let v = Prefab::vault(16, 4);
    assert_eq!(v.size(), [16, 16, 16]);
    assert_eq!(v.written_count(), 4096);
    let w = written(&v);
    assert_eq!(w.iter().filter(|(_, m)| *m == 4).count(), 1352);
    assert_eq!(w.iter().filter(|(_, m)| *m == AIR).count(), 2744);
    assert_eq!(v.get([0, 5, 5]), Some(4));
    assert_eq!(v.get([15, 15, 15]), Some(4));
    assert_eq!(v.get([1, 1, 1]), Some(AIR));
}

#[test]
fn vault_stamp_into_solid_rock_reports_exact_counts() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let vault = Prefab::vault(16, 4);
    let r = writer.stamp(&vault, [8, 8, 8], Rot::IDENTITY).unwrap();
    assert_eq!(r.changed_from, [(3, 4096)]);
    assert_eq!(r.touched, [ChunkCoord([0, 0, 0])]);
    assert_eq!(
        r.aabb,
        Some((VoxelCoord([8, 8, 8]), VoxelCoord([23, 23, 23])))
    );

    // The vault's own 16³ box (inclusive bounds 8..=23).
    assert_eq!(
        world.count_in_box([8, 8, 8], [23, 23, 23]).unwrap(),
        [(0, 2744), (4, 1352)]
    );
    // The box with inclusive upper corner 24 also holds the 17³ - 16³ = 817 rock voxels of
    // the layer just outside the vault.
    assert_eq!(
        world.count_in_box([8, 8, 8], [24, 24, 24]).unwrap(),
        [(0, 2744), (3, 817), (4, 1352)]
    );
    assert_eq!(world.material_at([8, 8, 8]), Some(4));
    assert_eq!(world.material_at([15, 15, 15]), Some(0));
    assert_eq!(world.material_at([23, 23, 23]), Some(4));
    assert_eq!(world.material_at([24, 8, 8]), Some(3));

    // Stamping the same prefab again changes nothing.
    let again = writer.stamp(&vault, [8, 8, 8], Rot::IDENTITY).unwrap();
    assert_eq!(again.changed_from, []);
    assert_eq!(again.touched, Vec::<ChunkCoord>::new());
    assert_eq!(again.aabb, None);
}

#[test]
fn stamp_writes_over_indestructible_and_collapses_uniform_bricks() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    writer
        .stamp(&Prefab::vault(16, 4), [8, 8, 8], Rot::IDENTITY)
        .unwrap();
    // A solid 16³ block of rock over the vault restores the solid world, shell included.
    let rock = Prefab::new([16; 3], vec![3; 4096], None);
    let r = writer.stamp(&rock, [8, 8, 8], Rot::IDENTITY).unwrap();
    assert_eq!(r.changed_from, [(0, 2744), (4, 1352)]);
    assert_eq!(world.voxel_hash(), solid3_world().voxel_hash());
    assert_eq!(
        world.stats(),
        solid3_world().stats(),
        "bricks collapsed back"
    );
}

#[test]
fn rotated_tripod_stamp_writes_only_the_masked_voxels() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let r = writer.stamp(&tripod(), [100, 100, 100], Rot::Z90).unwrap();
    assert_eq!(r.changed_from, [(3, 7)]);
    assert_eq!(world.material_at([101, 102, 100]), Some(5));
    assert_eq!(world.material_at([100, 100, 100]), Some(5));
    assert_eq!(world.material_at([101, 100, 103]), Some(5));
    assert_eq!(
        world.material_at([100, 101, 100]),
        Some(3),
        "unmasked, untouched"
    );
    assert_eq!(
        r.aabb,
        Some((VoxelCoord([100, 100, 100]), VoxelCoord([101, 102, 103])))
    );
}

/// A stamp that reaches chunks outside a finite generated extent writes the resident ones
/// now and drops the out-of-extent chunks rather than leaking pending placements
/// (Plan 0084 Phase 1).
#[test]
fn stamp_outside_the_extent_writes_the_resident_part_and_drops_out_of_extent() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    // x 120..=135 and y -8..=7 meet chunks [1, -1, 0], [1, 0, 0] (resident) and
    // [2, -1, 0], [2, 0, 0] (outside finite test_extent).
    let r = writer
        .stamp(&Prefab::vault(16, 4), [120, -8, 0], Rot::IDENTITY)
        .unwrap();
    assert_eq!(r.touched, [ChunkCoord([1, -1, 0]), ChunkCoord([1, 0, 0])]);
    // The resident half, x 120..=127: its shell (material 4) replaces rock and its inside
    // (air) replaces rock: all 8 x 16 x 16 voxels change.
    assert_eq!(r.changed_from, [(3, 8 * 16 * 16)]);
    assert_eq!(
        world.store().pending_placements(),
        0,
        "out-of-extent chunks on a finite generated world must not be retained as pending"
    );
    assert_eq!(world.material_at([120, -8, 0]), Some(4));
    assert_eq!(world.material_at([121, -7, 1]), Some(AIR));
}

/// A stamp takes the world's limits like the other op kinds: an origin (or the far corner)
/// past `coord_max` and a prefab wider than `edit_axis_max` are refused, changing nothing.
#[test]
fn stamps_past_the_limits_are_refused_and_change_nothing() {
    let refused = |what| Err(EditError::OutOfRange { what });
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let before = world.voxel_hash();
    // `coord_max` is 2^30 fixed units, 2^22 voxels.
    let edge = 1 << 22;
    assert_eq!(
        writer.stamp(&Prefab::vault(16, 4), [edge + 1, 0, 0], Rot::IDENTITY),
        refused(Field::Coord)
    );
    assert_eq!(
        writer.stamp(&Prefab::vault(16, 4), [0, 0, -edge - 1], Rot::IDENTITY),
        refused(Field::Coord)
    );
    // The origin is in range; the far corner, 15 voxels on, is not.
    assert_eq!(
        writer.stamp(&Prefab::vault(16, 4), [edge - 8, 0, 0], Rot::IDENTITY),
        refused(Field::Coord)
    );
    assert_eq!(world.voxel_hash(), before);

    let (mut narrow_writer, _residency) = solid3_world()
        .with_limits(WorldLimits {
            edit_axis_max: 15,
            ..WorldLimits::DEFAULT
        })
        .into_writer();
    let narrow = std::sync::Arc::clone(narrow_writer.world());
    let before = narrow.voxel_hash();
    assert_eq!(Prefab::vault(16, 4).size(), [16, 16, 16]);
    assert_eq!(
        narrow_writer.stamp(&Prefab::vault(16, 4), [0, 0, 0], Rot::IDENTITY),
        refused(Field::EditExtent)
    );
    assert_eq!(narrow.voxel_hash(), before);
    // At the limit the stamp runs.
    let (mut at_writer, _residency) = solid3_world()
        .with_limits(WorldLimits {
            edit_axis_max: 16,
            ..WorldLimits::DEFAULT
        })
        .into_writer();
    assert!(
        at_writer
            .stamp(&Prefab::vault(16, 4), [0, 0, 0], Rot::IDENTITY)
            .is_ok()
    );
}

fn vault_at(origin: [i32; 3], rot: Rot) -> (Arc<Prefab>, VoxelCoord, Rot) {
    (Arc::new(Prefab::vault(16, 4)), VoxelCoord(origin), rot)
}

#[test]
fn a_generated_placement_equals_the_runtime_stamp() {
    let (mut runtime_writer, _residency) = solid3_world().into_writer();
    let runtime = std::sync::Arc::clone(runtime_writer.world());
    runtime_writer
        .stamp(&Prefab::vault(16, 4), [8, 8, 8], Rot::IDENTITY)
        .unwrap();

    // One chunk: compared as chunk [0, 0, 0], the only chunk the vault touches.
    let source = StampedSource::new(UniformSource(3), vec![vault_at([8, 8, 8], Rot::IDENTITY)]);
    let one = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &source,
        &test_table(),
    );
    let c0 = [ChunkCoord([0, 0, 0])];
    assert_eq!(chunks_hash(&one, &c0), chunks_hash(&runtime, &c0));
    assert_eq!(one.material_at([8, 8, 8]), Some(4));
    assert_eq!(one.material_at([15, 15, 15]), Some(0));
    assert_eq!(
        one.count_in_box([0, 0, 0], [63, 63, 63]).unwrap(),
        [(0, 2744), (3, 262_144 - 4096), (4, 1352)]
    );

    // The whole test extent: the full world hash.
    let all = World::generate(test_extent(), &source, &test_table());
    assert_eq!(all.voxel_hash(), runtime.voxel_hash());
}

#[test]
fn a_placement_straddling_two_chunks_generates_like_the_runtime_stamp() {
    let extent = ChunkExtent::new([0, 0, 0], [2, 1, 1]);
    let (mut runtime_writer, _residency) =
        World::generate(extent, &UniformSource(3), &test_table()).into_writer();
    let runtime = std::sync::Arc::clone(runtime_writer.world());
    let r = runtime_writer
        .stamp(&Prefab::vault(16, 4), [56, 8, 8], Rot::IDENTITY)
        .unwrap();
    assert_eq!(r.touched, [ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0])]);
    assert_eq!(r.changed_from, [(3, 4096)]);

    let source = StampedSource::new(UniformSource(3), vec![vault_at([56, 8, 8], Rot::IDENTITY)]);
    let generated = World::generate(extent, &source, &test_table());
    assert_eq!(generated.voxel_hash(), runtime.voxel_hash());
    assert_eq!(generated.material_at([63, 8, 8]), Some(4));
    assert_eq!(generated.material_at([64, 9, 9]), Some(0));
    assert_eq!(generated.material_at([71, 8, 8]), Some(4));
    assert_eq!(generated.material_at([72, 8, 8]), Some(3));
}

#[test]
fn generation_with_placements_does_not_depend_on_the_thread_count() {
    let extent = ChunkExtent::new([-1, -1, -1], [2, 2, 1]);
    let placements = vec![
        vault_at([56, 8, 8], Rot::IDENTITY),
        vault_at([-8, -8, -8], Rot::Z90),
        (Arc::new(tripod()), VoxelCoord([63, 63, -2]), Rot::Z90),
        (
            Arc::new(tripod()),
            VoxelCoord([-1, 62, 60]),
            Rot::Z90.inverse(),
        ),
        // Reaches past the extent on +x and -y: clipped.
        vault_at([120, -70, 0], Rot::IDENTITY),
    ];
    let source = StampedSource::new(cave_like_source(), placements.clone());
    let one = World::generate_with_threads(extent, &source, &test_table(), 1);
    let seven = World::generate_with_threads(extent, &source, &test_table(), 7);
    assert_eq!(one.voxel_hash(), seven.voxel_hash());
    // Blessed on Linux; the stamp is integer-only, so every CI platform must reproduce it.
    assert_eq!(
        one.voxel_hash(),
        0x7ee7_eeb7_0956_d069,
        "stamped world hash"
    );

    // And it equals the base world with each placement stamped in order, where the stamp
    // fits inside the extent.
    let (mut runtime_writer, _residency) =
        World::generate(extent, &cave_like_source(), &test_table()).into_writer();
    let runtime = std::sync::Arc::clone(runtime_writer.world());
    for (p, origin, rot) in &placements[..4] {
        runtime_writer.stamp(p, *origin, *rot).unwrap();
    }
    let clipped = StampedSource::new(cave_like_source(), placements[..4].to_vec());
    assert_eq!(
        World::generate_with_threads(extent, &clipped, &test_table(), 3).voxel_hash(),
        runtime.voxel_hash()
    );
    // The fifth placement only writes inside the extent.
    assert_eq!(one.material_at([120, -64, 0]), Some(4));
    assert_eq!(one.material_at([127, -55, 0]), Some(4));
}

#[test]
fn later_placements_win_where_they_overlap() {
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let t = (Arc::new(tripod()), VoxelCoord([8, 8, 8]), Rot::IDENTITY);
    let six = (
        Arc::new(Prefab::new([1, 1, 1], vec![6], None)),
        VoxelCoord([8, 8, 8]),
        Rot::IDENTITY,
    );
    let w = World::generate(
        extent,
        &StampedSource::new(UniformSource(3), vec![t.clone(), six.clone()]),
        &test_table(),
    );
    assert_eq!(w.material_at([8, 8, 8]), Some(6));
    assert_eq!(w.material_at([9, 8, 8]), Some(5));
    let w = World::generate(
        extent,
        &StampedSource::new(UniformSource(3), vec![six, t]),
        &test_table(),
    );
    assert_eq!(w.material_at([8, 8, 8]), Some(5));
}

#[test]
fn rot_apply_is_total_at_the_i32_extremes() {
    for r in Rot::all() {
        let v = r.apply([i32::MIN, i32::MAX, 0]);
        // A signed permutation: each component is one input component, negated or not,
        // and i32::MIN negates to itself.
        for c in v {
            assert!(
                [i32::MIN, i32::MAX, -i32::MAX, 0].contains(&c),
                "{r:?} {v:?}"
            );
        }
    }
}

/// What a box edit in `mode` turns `old` into.
fn edit_target(mode: Mode, old: MaterialId, table: &MaterialTable) -> MaterialId {
    match mode {
        Mode::Carve if old != AIR && !table.is_indestructible(old) => AIR,
        Mode::Fill(m) if old == AIR => m,
        Mode::Replace { from, to } if old == from => to,
        _ => old,
    }
}

/// The cave-like world with two vaults stamped in, so material 4 (indestructible) is present.
fn vaulted_cave() -> WorldWriter {
    let (mut w_writer, _residency) =
        World::generate(test_extent(), &cave_like_source(), &test_table()).into_writer();
    w_writer
        .stamp(&Prefab::vault(16, 4), [-20, -20, -20], Rot::IDENTITY)
        .unwrap();
    w_writer
        .stamp(&Prefab::vault(16, 4), [30, 2, -5], Rot::IDENTITY)
        .unwrap();
    w_writer
}

#[test]
#[ignore = "soak"]
fn stamp_tally_agrees_with_apply_on_random_boxes() {
    let mut rng = SplitMix64(0x1234_5678);
    let modes = [
        Mode::Carve,
        Mode::Fill(5),
        Mode::Replace { from: 1, to: 2 },
        Mode::Replace { from: 4, to: 0 },
    ];
    for i in 0..120 {
        let (mut a_writer, _residency) = (vaulted_cave(), ());
        let a = std::sync::Arc::clone(a_writer.world());
        let (mut b_writer, _residency) = (vaulted_cave(), ());
        let b = std::sync::Arc::clone(b_writer.world());
        let lo = [0; 3].map(|_| rng.range(-128, 100) as i32);
        let size = [0; 3].map(|_| rng.range(1, 40) as u32);
        let hi = [0, 1, 2].map(|k| (lo[k] + size[k] as i32 - 1).min(127));
        let size = [0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32);
        let mode = modes[i % modes.len()];
        let masked_all = i % 2 == 0;
        // Each cell holds the box edit's target of the old material; the mask covers every
        // cell on even cases, and the changed cells plus a random third on odd ones.
        let mut voxels = Vec::new();
        let n = (size[0] * size[1] * size[2]) as usize;
        let mut mask = vec![0u64; n.div_ceil(64)];
        let mut idx = 0;
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    let old = b.material_at([x, y, z]).unwrap();
                    let new = edit_target(mode, old, &b.materials());
                    voxels.push(new);
                    if masked_all || new != old || rng.next_u64().is_multiple_of(3) {
                        mask[idx / 64] |= 1 << (idx % 64);
                    }
                    idx += 1;
                }
            }
        }
        let prefab = Prefab::new(size, voxels, Some(mask));
        let fx = |v: i32| i64::from(v) * FIXED_ONE;
        let ra = a_writer
            .apply(&EditOp::box_(
                Fixed3(lo.map(fx)),
                Fixed3(hi.map(|v| fx(v + 1))),
                mode,
            ))
            .unwrap();
        let rb = b_writer.stamp(&prefab, lo, Rot::IDENTITY).unwrap();
        assert_eq!(ra, rb, "case {i} {lo:?}..={hi:?} {mode:?}");
        assert_eq!(a.voxel_hash(), b.voxel_hash(), "case {i}");
        assert_eq!(a.stats(), b.stats(), "case {i}");
    }
}

#[test]
fn the_vault_stamp_equals_a_carve_then_a_replace() {
    let one = FIXED_ONE;
    let (mut a_writer, _residency) = solid3_world().into_writer();
    let a = std::sync::Arc::clone(a_writer.world());
    let carve = a_writer
        .apply(&EditOp::box_(
            Fixed3([9 * one; 3]),
            Fixed3([23 * one; 3]),
            Mode::Carve,
        ))
        .unwrap();
    let replace = a_writer
        .apply(&EditOp::box_(
            Fixed3([8 * one; 3]),
            Fixed3([24 * one; 3]),
            Mode::Replace { from: 3, to: 4 },
        ))
        .unwrap();
    assert_eq!(carve.changed_from, [(3, 2744)]);
    assert_eq!(replace.changed_from, [(3, 1352)]);
    let (mut b_writer, _residency) = solid3_world().into_writer();
    let b = std::sync::Arc::clone(b_writer.world());
    let stamp = b_writer
        .stamp(&Prefab::vault(16, 4), [8, 8, 8], Rot::IDENTITY)
        .unwrap();
    assert_eq!(stamp.changed_from, [(3, 4096)]);
    assert_eq!(stamp.touched, replace.touched);
    assert_eq!(stamp.aabb, replace.aabb);
    assert_eq!(a.voxel_hash(), b.voxel_hash());
}

#[test]
fn a_rotated_stamp_equals_the_identity_stamp_of_the_rotated_prefab() {
    let voxels = (0..3 * 5 * 7).map(|i| (i % 6) as MaterialId).collect();
    let q = Prefab::new([3, 5, 7], voxels, None);
    for r in Rot::all() {
        let (mut a_writer, _residency) = (vaulted_cave(), ());
        let a = std::sync::Arc::clone(a_writer.world());
        let (mut b_writer, _residency) = (vaulted_cave(), ());
        let b = std::sync::Arc::clone(b_writer.world());
        let ra = a_writer.stamp(&q, [60, -3, 1], r).unwrap();
        let rb = b_writer
            .stamp(&q.rotated(r), [60, -3, 1], Rot::IDENTITY)
            .unwrap();
        assert_eq!(ra, rb, "{r:?}");
        assert_eq!(a.voxel_hash(), b.voxel_hash(), "{r:?}");
    }
}

/// A 64³ prefab of three bands: z under 16 all rock and written, z 16 to 31 unwritten, above
/// a mix of air and materials 1 to 3 by position with a mask by position.
fn mixed64_banded() -> Prefab {
    Prefab::from_fn([64; 3], |[x, y, z]| {
        if z < 16 {
            Some(1)
        } else if z < 32 {
            None
        } else {
            ((x + 2 * y + 3 * z) % 7 != 0).then_some(((x * 3 + y * 5 + z * 7) % 4) as MaterialId)
        }
    })
}

/// Plan 0083 Phase 3 done-when 1: the 16³ vault's id and a 64³ mixed prefab's id equal their
/// values pinned from the dense form before the brick storage (the dense `Prefab::new` of the
/// same voxels and mask), so content ids, the save's table and the stamp vector are unchanged.
#[test]
fn ids_do_not_change_with_the_storage() {
    assert_eq!(Prefab::vault(16, 4).id(), 0x9fd1_757b_6f4c_eb45);
    let p = mixed64_banded();
    assert_eq!(p.id(), 0x674a_239a_2135_492f);
    // The dense constructor of the same content builds the same value.
    let n = 64 * 64 * 64;
    let mut voxels = vec![AIR; n];
    let mut mask = vec![0u64; n / 64];
    for z in 0..64 {
        for y in 0..64 {
            for x in 0..64 {
                if let Some(m) = p.get([x, y, z]) {
                    let i = (x + 64 * (y + 64 * z)) as usize;
                    voxels[i] = m;
                    mask[i / 64] |= 1 << (i % 64);
                }
            }
        }
    }
    let dense = Prefab::new([64; 3], voxels, Some(mask));
    assert_eq!(dense, p);
    assert_eq!(dense.id(), p.id());
    // Sizes that leave partial bricks: ids of single voxels and odd boxes still hash the
    // dense bytes (a 1-voxel prefab: size, one u16, one mask word).
    let one = Prefab::new([1, 1, 1], vec![7], None);
    let mut bytes = Vec::new();
    for s in [1u32, 1, 1] {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    bytes.extend_from_slice(&7u16.to_le_bytes());
    bytes.extend_from_slice(&1u64.to_le_bytes());
    assert_eq!(one.id(), fnv(&bytes));
}

fn fnv(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Plan 0083 Phase 3 done-when 2 (updated in Plan 0191 Phase 1 for palette bit-planes): a 64³
/// all-rock prefab is 512 one-word bricks, under 4 KB; with one odd voxel per brick it is 512
/// two-material `Plane1` bricks (~512 x 136 B); `get` agrees with the dense form on 10 000 seeded
/// coordinates of a seeded 24³ prefab under every `Rot`.
#[test]
fn a_uniform_brick_is_one_word() {
    let rock = Prefab::new([64; 3], vec![1; 64 * 64 * 64], None);
    assert_eq!(rock.brick_counts(), (512, 0));
    assert!(rock.bytes() < 4096, "{} B", rock.bytes());
    let odd = Prefab::from_fn([64; 3], |l| {
        Some(if l.iter().all(|v| v % 8 == 3) { 2 } else { 1 })
    });
    assert_eq!(odd.brick_counts(), (0, 512));
    let b = odd.bytes();
    assert!(
        (512 * 136..512 * 136 + 4096).contains(&b),
        "{b} B against 512 x 136 = 69 632"
    );

    // A seeded 24³ prefab, dense, against its brick form turned by every rotation.
    let size = [24u32, 24, 24];
    let mut seed = 0x0083_0003u64;
    let mut next = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as u32
    };
    let n = 24 * 24 * 24;
    let mut voxels = vec![AIR; n];
    let mut mask = vec![0u64; n.div_ceil(64)];
    for i in 0..n {
        let r = next();
        // A third of the box uniform rock, the rest seeded.
        let z = i / (24 * 24);
        let (m, w) = if z < 8 {
            (1, true)
        } else {
            ((r % 5) as MaterialId, r % 3 != 0)
        };
        if w {
            voxels[i] = m;
            mask[i / 64] |= 1 << (i % 64);
        }
    }
    let p = Prefab::new(size, voxels.clone(), Some(mask.clone()));
    for rot in Rot::all() {
        let r = p.rotated(rot);
        assert_eq!(r.size(), rot.apply_size(size));
        // The dense rotation: destination voxel d reads the source voxel `rot` maps onto it.
        let rs = r.size().map(|v| v as i32);
        for _ in 0..10_000 {
            let d = [
                next() % rs[0] as u32,
                next() % rs[1] as u32,
                next() % rs[2] as u32,
            ]
            .map(|v| v as i32);
            // Source voxel: invert the turn about the box.
            let mut s = [0i32; 3];
            for (k, &dk) in d.iter().enumerate() {
                let (a, neg) = rot.row(k);
                s[usize::from(a)] = if neg { 23 - dk } else { dk };
            }
            let i = (s[0] + 24 * (s[1] + 24 * s[2])) as usize;
            let want = (mask[i / 64] >> (i % 64) & 1 != 0).then_some(voxels[i]);
            assert_eq!(r.get(d), want, "{rot:?} at {d:?}");
        }
        assert_eq!(r.written_count(), p.written_count());
        assert_eq!(r.rotated(rot.inverse()), p, "{rot:?} then back");
    }
}

/// Plan 0083 Phase 5 done-when 3: the chapel-sized scene placed through `StampedSource` and
/// stamped as ops on a resident world hash equal once both are fully resident (Plan 0008's
/// vault test at scene scale): three prefabs, one placed twice turned, one reaching across
/// chunk corners, over a cave-like base.
#[test]
fn the_source_path_and_the_op_path_agree() {
    let nave = Arc::new(Prefab::from_fn([40, 16, 24], |[x, y, z]| {
        let wall = !(2..38).contains(&x) || !(2..14).contains(&y) || z == 0 || z >= 22;
        if wall {
            Some(if (x + z) % 9 == 0 { 2 } else { 1 })
        } else {
            Some(AIR)
        }
    }));
    let wing = Arc::new(Prefab::from_fn([10, 8, 18], |[x, y, z]| {
        ((x + 2 * y + 3 * z) % 4 != 0).then_some(5)
    }));
    let tower = Arc::new(Prefab::vault(8, 4));
    let placements = vec![
        (nave.clone(), VoxelCoord([44, 50, 40]), Rot::IDENTITY),
        (wing.clone(), VoxelCoord([59, 66, 40]), Rot::IDENTITY),
        (
            wing.clone(),
            VoxelCoord([59, 42, 40]),
            Rot::from_index(9).unwrap(),
        ),
        (tower.clone(), VoxelCoord([36, 54, 40]), Rot::Z90),
    ];
    let extent = ChunkExtent::new([0, 0, 0], [2, 2, 2]);
    let source = StampedSource::new(cave_like_source(), placements.clone());
    let generated = World::generate(extent, &source, &test_table());
    let (mut stamped_writer, _residency) =
        World::generate(extent, &cave_like_source(), &test_table()).into_writer();
    let stamped = std::sync::Arc::clone(stamped_writer.world());
    for (p, o, r) in &placements {
        stamped_writer.stamp(p, *o, *r).unwrap();
    }
    assert_eq!(stamped.store().pending_placements(), 0);
    assert_eq!(generated.voxel_hash(), stamped.voxel_hash());
}

/// Plan 0083 Phase 6 done-when 2: a uniform prefab the size of the castle's cleared box is one
/// written air word a brick, under 2 MB; stamped over the corner of a solid one-chunk world it
/// leaves every voxel of the overlap air and counts the rock it replaced; two constructions
/// give one id.
#[test]
fn a_uniform_prefab_is_written_air_one_word_a_brick() {
    let size = [620, 620, 510];
    let air = Prefab::uniform(size, AIR);
    assert_eq!(air.grid(), [78, 78, 64]);
    assert_eq!(air.brick_counts(), (78 * 78 * 64, 0));
    assert!(air.bytes() < 2 << 20, "{} B", air.bytes());
    assert_eq!(air.written_count(), 196_044_000);
    assert_eq!(air.get([0, 0, 0]), Some(AIR));
    assert_eq!(air.get([619, 619, 509]), Some(AIR));

    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(3),
        &test_table(),
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    // The box from (32, 32, 32): its overlap with the one chunk is 32³.
    let r = writer.stamp(&air, [32, 32, 32], Rot::IDENTITY).unwrap();
    assert_eq!(r.changed_from, [(3, 32 * 32 * 32)]);
    assert_eq!(r.touched, [ChunkCoord([0, 0, 0])]);
    assert_eq!(
        world.count_in_box([32, 32, 32], [63, 63, 63]).unwrap(),
        [(AIR, 32 * 32 * 32)]
    );
    assert_eq!(world.material_at([31, 32, 32]), Some(3));

    let again = Prefab::uniform(size, AIR);
    assert_eq!(again.id(), air.id());
    assert_ne!(
        Prefab::uniform([8; 3], AIR).id(),
        Prefab::uniform([8; 3], 3).id()
    );
    // The id streamed by whole lines and runs of air is the dense bytes' hash.
    for (size, m) in [([13u32, 9, 17], AIR), ([13, 9, 17], 5), ([70, 3, 2], AIR)] {
        let n: u32 = size.iter().product();
        let mut bytes = Vec::new();
        for s in size {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        for _ in 0..n {
            bytes.extend_from_slice(&m.to_le_bytes());
        }
        let mut words = vec![u64::MAX; n.div_ceil(64) as usize];
        if !n.is_multiple_of(64) {
            *words.last_mut().unwrap() = (1u64 << (n % 64)) - 1;
        }
        for w in words {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        assert_eq!(Prefab::uniform(size, m).id(), fnv(&bytes), "{size:?} {m}");
    }
}

/// Plan 0148 Phase 1: a pending stamp across an unloaded chunk appears in `Tier::LodOnly` mips
/// without consuming the pending placement, and on promotion to `Tier::Full` calls
/// `note_edits(&placed)` so the edit overlay patches covering `ClipChunk`s.
#[test]
fn pending_stamp_appears_in_lod_mips_and_patches_clip_overlay_on_full_promotion() {
    use svet_world::lod::{ClipCoord, ClipResidency, MipRule};
    use svet_world::persist::PersistConfig;
    use svet_world::stream::{Residency, Tier};

    for keep_cap in [svet_world::stream::DEFAULT_KEEP_CAP_BYTES, 0] {
        let (mut writer, mut res) = World::new(&test_table()).into_writer();
        let world = Arc::clone(writer.world());
        let cfg = StreamConfig {
            residency: Residency {
                r_full: 0,
                r_lod: 2,
                hysteresis: 0,
                clip: Some(ClipResidency {
                    levels: 1,
                    r_clip: 3,
                    r_clip_inner: None,
                    hysteresis: 0,
                    rule: MipRule::AnySolid,
                }),
            },
            workers: 2,
            persist: PersistConfig::default(),
        };
        let mut s = Streamer::new(Arc::new(UniformSource(3)), cfg);
        s.set_keep_cap_bytes(keep_cap);

        // Stamp a 16³ solid block of material 5 into unloaded chunk `[2, 0, 0]`.
        let block = Prefab::uniform([16, 16, 16], 5);
        let r = writer.stamp(&block, [128, 0, 0], Rot::IDENTITY).unwrap();
        assert!(r.touched.is_empty());
        assert_eq!(world.store().pending_placements(), 1);
        assert_eq!(world.store().placement_writes(), 0);

        // Focus at `[0, 0, 0]`: `[2, 0, 0]` loads at `Tier::LodOnly` (d2 = 4 <= r_lod^2).
        let target = ChunkCoord([2, 0, 0]);
        let clip_at = ClipCoord::of_chunk(1, target);
        s.update(&[VoxelCoord([0, 0, 0])]);
        s.wait_idle(&mut res);

        assert_eq!(s.tier(target), Some(Tier::LodOnly));
        let lod = world.lod(target).expect("target loaded as LodOnly");
        assert_eq!(
            lod.cell(1, [0, 0, 0]),
            5,
            "keep_cap={keep_cap}: stamped lod"
        );
        assert_eq!(
            lod.cell(1, [7, 7, 7]),
            5,
            "keep_cap={keep_cap}: stamped lod"
        );
        assert_eq!(
            lod.cell(1, [8, 0, 0]),
            3,
            "keep_cap={keep_cap}: rock outside"
        );
        assert_eq!(
            world.store().pending_placements(),
            1,
            "keep_cap={keep_cap}: pending stamp not consumed by LodOnly load"
        );
        assert_eq!(world.store().placement_writes(), 0);

        // Promote `[2, 0, 0]` to `Tier::Full`: pending stamp lands, marks edited, and
        // `note_edits(&placed)` patches the covering clip chunk through the overlay.
        s.update(&[VoxelCoord([128, 0, 0])]);
        let ev = s.wait_idle(&mut res);

        assert_eq!(s.tier(target), Some(Tier::Full));
        assert_eq!(world.store().pending_placements(), 0);
        assert_eq!(world.store().placement_writes(), 1);
        assert_eq!(world.material_at([128, 0, 0]), Some(5));
        assert_eq!(world.material_at([143, 15, 15]), Some(5));
        assert_eq!(world.material_at([144, 0, 0]), Some(3));
        assert!(
            ev.clip_patched.contains(&clip_at) || s.stats().overlay_entries >= 1,
            "keep_cap={keep_cap}: overlay should patch covering clip chunk"
        );
        let clip = world.clip(clip_at).expect("clip chunk resident");
        assert_eq!(
            clip.cell([0, 0, 0]),
            5,
            "keep_cap={keep_cap}: clip chunk reflects pending stamp"
        );
        assert_eq!(clip.cell([7, 7, 7]), 5);
        assert_eq!(clip.cell([8, 0, 0]), 3);

        // Fly past `r_full` so `[2, 0, 0]` demotes and its clip chunk reloads with overlay.
        s.update(&[VoxelCoord([1024, 0, 0])]);
        s.wait_idle(&mut res);
        s.update(&[VoxelCoord([0, 0, 0])]);
        s.wait_idle(&mut res);
        let clip_after = world.clip(clip_at).expect("clip chunk resident again");
        assert_eq!(
            clip_after.cell([0, 0, 0]),
            5,
            "keep_cap={keep_cap}: overlay survives eviction and reload"
        );
    }
}

/// Plan 0160 Phase 1: `StampedSource` with 1,000 rotated placements of one 64³ full-brick
/// prefab shares the single `Arc<Prefab>` and allocates `< 2 MiB` beyond it, while reading
/// turned voxels bit-identical to `Prefab::rotated`.
#[test]
fn stamped_source_shares_arc_prefab_across_thousand_rotated_placements() {
    let prefab = Arc::new(Prefab::from_fn([64; 3], |[x, y, z]| {
        if x % 8 == 1 && y % 8 == 2 && z % 8 == 3 {
            Some(5)
        } else if x == 0 && y < 4 && z < 6 {
            Some(4)
        } else {
            Some(2)
        }
    }));
    assert_eq!(prefab.brick_counts(), (0, 512));
    assert!(
        prefab.bytes() > 64_000 && prefab.bytes() < 80_000,
        "one 64^3 2-to-3 material full-brick prefab is ~70 KiB packed: {} B",
        prefab.bytes()
    );

    let placements: Vec<_> = (0..1000i32)
        .map(|i| {
            let origin = VoxelCoord([i * 64, (i % 10) * 64, 0]);
            let rot = Rot::from_index((i % 24) as u8).expect("valid rot");
            (Arc::clone(&prefab), origin, rot)
        })
        .collect();
    let source = StampedSource::new(UniformSource(AIR), placements);

    assert_eq!(
        Arc::strong_count(&prefab),
        1001,
        "every placement holds a reference to the single Arc<Prefab>"
    );
    let overhead = source.placement_overhead_bytes();
    assert!(
        overhead < 2 * 1024 * 1024,
        "1,000 rotated placements overhead {overhead} B must be < 2 MiB"
    );

    // Spot-check rotated chunks across distinct non-identity rotations against `Prefab::rotated`.
    for i in [0i32, 1, 5, 13, 23, 999] {
        let rot = Rot::from_index((i % 24) as u8).expect("valid rot");
        let coord = ChunkCoord([i, i % 10, 0]);
        let mut got = svet_world::layout::Chunk::default();
        source.chunk(coord, &mut got);
        let mat = prefab.rotated(rot);
        for local in [[0, 0, 0], [1, 2, 3], [63, 0, 0], [0, 63, 63], [62, 61, 60]] {
            let want = mat.get(local).unwrap_or(AIR);
            let v = VoxelCoord([
                coord.0[0] * 64 + local[0],
                coord.0[1] * 64 + local[1],
                coord.0[2] * 64 + local[2],
            ]);
            let actual = got.brick(v.brick_slot()).get(v.index_in_brick());
            assert_eq!(actual, want, "placement {i} ({rot:?}) at local {local:?}");
        }
    }
}

/// Plan 0160 Phase 1: `WorldWriter::stamp` and `Op::Stamp` past residency keep `Turned`
/// placements without materialising rotated copies or cloning brick buffers, and apply them
/// bit-identically when the unloaded chunks stream in.
#[test]
fn stamp_and_op_past_residency_store_turned_without_cloning_bricks() {
    use svet_world::persist::PersistConfig;
    use svet_world::stream::Residency;

    let prefab = Arc::new(Prefab::from_fn([10, 12, 14], |[x, y, z]| {
        if x == 0 || y == 0 || z == 0 {
            Some(4)
        } else if x == 9 && y == 11 && z >= 7 {
            Some(5)
        } else {
            None
        }
    }));
    let mut registry = PrefabRegistry::new();
    let id = registry.register(Arc::clone(&prefab)).unwrap();
    let count_before = Arc::strong_count(&prefab);

    let (mut writer, mut res) = World::new(&test_table()).into_writer();
    let world = Arc::clone(writer.world());

    let rot_a = Rot::Z90;
    let origin_a = VoxelCoord([10, 12, 14]);
    let r_a = writer.stamp(&prefab, origin_a, rot_a).unwrap();
    assert!(r_a.touched.is_empty());

    let rot_b = Rot::from_index(13).expect("valid rot");
    let origin_b = VoxelCoord([80, 10, 10]);
    let op = Op::Stamp {
        prefab: id,
        origin: origin_b,
        rot: rot_b,
        policy: StampPolicy::Overwrite,
        region: None,
    };
    let r_b = op.apply(&mut writer, &registry).unwrap();
    assert!(r_b.as_edit().unwrap().touched.is_empty());

    let views = world.pending_placement_views();
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].1, rot_a);
    assert_eq!(views[0].0.size(), prefab.size(), "unrotated prefab stored");
    assert!(
        views[0].0.shares_bricks(&prefab),
        "WorldWriter::stamp must share brick buffers without cloning"
    );

    assert_eq!(views[1].1, rot_b);
    assert_eq!(views[1].0.size(), prefab.size(), "unrotated prefab stored");
    assert!(
        Arc::ptr_eq(&views[1].0, &prefab),
        "Op::Stamp must reuse the registry's Arc<Prefab>"
    );
    assert!(views[1].0.shares_bricks(&prefab));
    assert_eq!(
        Arc::strong_count(&prefab),
        count_before + 2,
        "one ref in views[1] and one in pending placement"
    );
    drop(views);

    // Stream both chunks in and verify every voxel matches the materialised rotated prefab.
    let cfg = StreamConfig {
        residency: Residency {
            r_full: 2,
            r_lod: 2,
            hysteresis: 0,
            clip: None,
        },
        workers: 2,
        persist: PersistConfig::default(),
    };
    let mut streamer = Streamer::new(Arc::new(UniformSource(3)), cfg);
    streamer.update(&[origin_a, origin_b]);
    streamer.wait_idle(&mut res);
    assert_eq!(world.store().pending_placements(), 0);

    for (origin, rot) in [(origin_a, rot_a), (origin_b, rot_b)] {
        let want = prefab.rotated(rot);
        let ws = want.size().map(|v| v as i32);
        for z in 0..ws[2] {
            for y in 0..ws[1] {
                for x in 0..ws[0] {
                    let w = [origin.0[0] + x, origin.0[1] + y, origin.0[2] + z];
                    assert_eq!(
                        world.material_at(w),
                        Some(want.get([x, y, z]).unwrap_or(3)),
                        "pending stamp ({rot:?}) at {w:?}"
                    );
                }
            }
        }
    }
}

/// Plan 0160 Phase 2: a 1-voxel solid roof slab over an enclosed air room, a thin curtain
/// wall with 1-voxel crenellations, and a narrow spire pinnacle stay solid with zero sky
/// holes across clip levels 1, 2 and 3 (including rotated / unaligned origins), while calling
/// `base.chunk` zero times.
#[test]
fn thin_roof_and_battlements_stay_solid_across_clip_levels() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use svet_world::decorate::Halo;
    use svet_world::layout::Chunk;
    use svet_world::lod::{ClipChunk, ClipCoord, ClipFill, MipRule, PlaneBoxSource};

    struct CountedPlane {
        inner: PlaneBoxSource,
        chunk_calls: AtomicUsize,
    }
    impl WorldSource for CountedPlane {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            self.chunk_calls.fetch_add(1, Ordering::Relaxed);
            self.inner.chunk(coord, out);
        }
        fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
            self.inner.coarse_chunk(at, rule, out)
        }
        fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
            self.inner.coarse_halo(at, rule, out)
        }
    }

    // 32 x 32 x 16 enclosed room: 1-voxel roof slab (z == 15) and walls (material 4),
    // explicit written AIR interior (1..31, 1..31, 1..15), floor at z == 0.
    let room = Arc::new(Prefab::from_fn([32, 32, 16], |[x, y, z]| {
        if z == 15 || z == 0 || x == 0 || x == 31 || y == 0 || y == 31 {
            Some(4)
        } else {
            Some(AIR)
        }
    }));

    // Curtain wall (48 x 2 x 24) with 1-voxel merlon battlements on top (z == 22..24) and a
    // thin 2x2 -> 1x1 spire pinnacle at x == 0..4.
    let wall = Arc::new(Prefab::from_fn([48, 4, 32], |[x, y, z]| {
        if x < 4 && y < 4 {
            // Narrow spire tapering to a 1x1 pinnacle at z == 28..32.
            let solid = if z < 20 {
                true
            } else if z < 28 {
                (1..3).contains(&x) && (1..3).contains(&y)
            } else {
                x == 1 && y == 1
            };
            solid.then_some(6)
        } else if y < 2 && z < 20 {
            Some(5)
        } else if y == 0 && (20..22).contains(&z) && (x % 4 < 2) {
            // 1-voxel-thick merlons.
            Some(5)
        } else {
            None
        }
    }));

    // Unaligned odd origins and non-identity rotation on the wall.
    let room_origin = [13i32, 17, 5];
    let wall_origin = [71i32, 19, 3];
    let wall_rot = Rot::Z90;
    let source = StampedSource::new(
        CountedPlane {
            inner: PlaneBoxSource::new(1),
            chunk_calls: AtomicUsize::new(0),
        },
        vec![
            (Arc::clone(&room), VoxelCoord(room_origin), Rot::IDENTITY),
            (Arc::clone(&wall), VoxelCoord(wall_origin), wall_rot),
        ],
    );

    let sample_world = |level: u8, w: [i32; 3]| -> MaterialId {
        let e = 1i32 << level;
        let g = w.map(|v| v.div_euclid(e));
        let at = ClipCoord::new(level, g.map(|v| v.div_euclid(64)));
        let local = g.map(|v| v.rem_euclid(64));
        let mut out = Chunk::default();
        match source.coarse_chunk(at, MipRule::Half, &mut out) {
            ClipFill::Uniform(m) => m,
            ClipFill::Cells => ClipChunk::Cells(Box::new(out)).cell(local),
            ClipFill::Unsupported => panic!("{at:?}: unsupported"),
        }
    };

    for level in 1..=3u8 {
        source.base().chunk_calls.store(0, Ordering::Relaxed);

        // Every column of the 1-voxel roof slab must be solid material 4 (zero sky holes).
        let roof_z = room_origin[2] + 15;
        for y in room_origin[1]..room_origin[1] + 32 {
            for x in room_origin[0]..room_origin[0] + 32 {
                let m = sample_world(level, [x, y, roof_z]);
                assert_eq!(
                    m, 4,
                    "level {level}: 1-voxel roof sky hole at ({x}, {y}, {roof_z})"
                );
            }
        }

        // Every column along the rotated curtain wall (`Rot::Z90` maps +x to +y, so length 48
        // runs along y at x = wall_origin[0] + 2..4) and spire pinnacle stays solid.
        let wall_x = wall_origin[0] + 3;
        for dy in 4..48 {
            let m = sample_world(level, [wall_x, wall_origin[1] + dy, wall_origin[2] + 19]);
            assert_ne!(
                m, AIR,
                "level {level}: curtain wall hole at dy={dy} (x={wall_x})"
            );
        }
        // Merlon peaks (every 4 voxels along y away from the spire at dy < 4, at z = wall_origin[2] + 21).
        for dy in (8..48).step_by(4) {
            let m = sample_world(level, [wall_x, wall_origin[1] + dy, wall_origin[2] + 21]);
            assert_eq!(m, 5, "level {level}: merlon dropped at dy={dy}");
        }
        // Spire pinnacle tip (local [1, 1, 31] under Z90 -> dest [4-1-1, 1, 31] = [2, 1, 31]).
        let tip = [wall_origin[0] + 2, wall_origin[1] + 1, wall_origin[2] + 31];
        assert_eq!(
            sample_world(level, tip),
            6,
            "level {level}: spire pinnacle dropped at {tip:?}"
        );

        assert_eq!(
            source.base().chunk_calls.load(Ordering::Relaxed),
            0,
            "level {level}: coarse_chunk must call base.chunk 0 times"
        );

        // `coarse_halo` agrees with `coarse_chunk` and calls `base.chunk` 0 times.
        let at = ClipCoord::new(level, [0, 0, 0]);
        let mut halo = Halo::with_box(VoxelCoord([0, 0, 0]), [24, 24, 16]);
        let fill = source.coarse_halo(at, MipRule::Half, &mut halo);
        assert_eq!(fill, ClipFill::Cells, "level {level}: coarse_halo fill");
        let mut chunk = Chunk::default();
        source.coarse_chunk(at, MipRule::Half, &mut chunk);
        let clip = ClipChunk::Cells(Box::new(chunk));
        for z in 0..16 {
            for y in 0..24 {
                for x in 0..24 {
                    assert_eq!(
                        halo.get(VoxelCoord([x, y, z])),
                        clip.cell([x, y, z]),
                        "level {level}: coarse_halo mismatch at ({x}, {y}, {z})"
                    );
                }
            }
        }
        assert_eq!(
            source.base().chunk_calls.load(Ordering::Relaxed),
            0,
            "level {level}: coarse_halo must call base.chunk 0 times"
        );
    }
}

/// Plan 0191 Phase 1: all five palette bit-plane classes (`Mask`, `Plane1`, `Plane2`, `Plane4`,
/// `Wide`) round-trip through `get`, `for_each_written`, `id`, and format-3 `encode`/`decode`,
/// including explicitly written `AIR` beside unwritten cells.
#[test]
fn packed_prefab_classes_round_trip_and_shrink_memory() {
    let base = size_of::<Prefab>() + size_of::<u32>();
    let cases: &[(usize, usize)] = &[
        (1, 72),
        (2, 136),
        (3, 208),
        (4, 208),
        (5, 360),
        (16, 360),
        (17, 1096),
        (25, 1096),
    ];
    for &(distinct, expected_payload) in cases {
        // Leave cell [7, 7, 7] unwritten so even distinct == 1 is a non-uniform brick, and start
        // material ids at `AIR` (0) so written air is exercised in every class.
        let p = Prefab::from_fn([8, 8, 8], |[x, y, z]| {
            if [x, y, z] == [7, 7, 7] {
                return None;
            }
            let idx = (x + 8 * (y + 8 * z)) as usize;
            Some((idx % distinct) as MaterialId)
        });
        assert_eq!(p.brick_counts(), (0, 1), "distinct={distinct}");
        assert_eq!(
            p.bytes(),
            base + expected_payload,
            "distinct={distinct} packed payload bytes"
        );
        let mut visited = 0usize;
        p.for_each_written(|l, m| {
            assert_ne!(l, [7, 7, 7]);
            let idx = (l[0] + 8 * (l[1] + 8 * l[2])) as usize;
            assert_eq!(m, (idx % distinct) as MaterialId);
            assert_eq!(p.get(l.map(|v| v as i32)), Some(m));
            visited += 1;
        });
        assert_eq!(visited, 511);
        assert_eq!(p.get([7, 7, 7]), None);

        // Wire round-trip through format 3 `LogFile` prefab table preserves equality and id.
        let mut wire = Vec::new();
        p.encode(&mut wire);
        assert_eq!(wire.len(), p.encoded_len());
        let mut reg = PrefabRegistry::new();
        let id = reg.register(Arc::new(p.clone())).unwrap();
        let file = LogFile {
            seed: 0,
            source_version: 1,
            extent: ChunkExtent::new([0; 3], [0; 3]),
            ops: OpLog::new(),
            inputs: InputLog::new(),
            prefabs: reg,
            materials: Vec::new(),
        };
        let decoded = LogFile::decode(&file.encode()).unwrap();
        let got = decoded.prefabs.get(id).unwrap();
        assert_eq!(got.as_ref(), &p);
        assert_eq!(got.id(), id);
    }
}

/// Plan 0191 Phase 1: `World::change_generation()` increments monotonically past the 4,096-entry
/// change-feed ring cap and on pending-placement writes.
#[test]
fn change_generation_increments_monotonically_past_feed_ring_cap() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut prev = world.change_generation();
    assert!(prev > 0);

    // Alternate carving and filling a single voxel 4,150 times so `feed.ring` saturates at 4096.
    let center = Fixed3([10 * FIXED_ONE, 10 * FIXED_ONE, 10 * FIXED_ONE]);
    let carve = EditOp::sphere(center, FIXED_ONE, Mode::Carve);
    let fill = EditOp::sphere(center, FIXED_ONE, Mode::Fill(3));
    for i in 0..4_150u32 {
        let op = if i % 2 == 0 { &carve } else { &fill };
        let r = writer.apply(op).unwrap();
        assert!(!r.touched.is_empty());
        let g = world.change_generation();
        assert!(g > prev, "iteration {i}: {g} must exceed {prev}");
        prev = g;
    }
    assert_eq!(
        world.feed_stats().ring,
        svet_world::layout::FeedCaps::DEFAULT.ring
    );

    // Pending placement outside residency also advances `change_generation()`.
    let before_pending = world.change_generation();
    writer
        .stamp(&Prefab::vault(16, 4), [120, -8, 0], Rot::IDENTITY)
        .unwrap();
    assert!(world.change_generation() > before_pending);
}

/// Plan 0084 Phase 1: `StampPolicy::IntoAir` writes only into `AIR`, preserves existing solid
/// voxels (across both uniform and mixed bricks), and reports exact `skipped` counts.
#[test]
fn stamp_policy_into_air_preserves_non_air_and_counts_skipped() {
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    // Half air (z >= 8), half rock (z < 8): brick z = 0 is Uniform(3), brick z = 1 is Uniform(AIR),
    // and we also carve/fill inside z = 8..16 to test mixed Full bricks.
    let src = FnSource(|[_, _, z]: [i32; 3]| if z < 8 { 3 } else { AIR });
    let (mut writer, _res) = World::generate(extent, &src, &test_table()).into_writer();
    let world = Arc::clone(writer.world());

    // Place a 2x2x2 rock pillar at x=2..4, y=2..4, z=8..10 inside the air brick so brick [0,0,1]
    // is a mixed Full brick.
    writer
        .apply(&EditOp::box_(
            Fixed3([2 * FIXED_ONE, 2 * FIXED_ONE, 8 * FIXED_ONE]),
            Fixed3([4 * FIXED_ONE, 4 * FIXED_ONE, 10 * FIXED_ONE]),
            Mode::Fill(5),
        ))
        .unwrap();

    // 8x8x16 solid stone prefab spanning brick [0,0,0] (Uniform rock) and [0,0,1] (Full: 8 rock
    // voxels + 504 air voxels).
    let block = Prefab::uniform([8, 8, 16], 2);
    let r = writer
        .stamp_with(&block, [0, 0, 0], Rot::IDENTITY, StampPolicy::IntoAir, None)
        .unwrap();
    assert_eq!(r.changed_from, [(AIR, 504)]);
    assert_eq!(r.skipped, 512 + 8);
    assert_eq!(r.touched, [ChunkCoord([0, 0, 0])]);
    assert_eq!(
        r.aabb,
        Some((VoxelCoord([0, 0, 8]), VoxelCoord([7, 7, 15])))
    );

    // Uniform rock brick z < 8 untouched, pillar untouched, remaining air in z 8..16 filled.
    for z in 0..16 {
        for y in 0..8 {
            for x in 0..8 {
                let want = if z < 8 {
                    3
                } else if (2..4).contains(&x) && (2..4).contains(&y) && (8..10).contains(&z) {
                    5
                } else {
                    2
                };
                assert_eq!(world.material_at([x, y, z]), Some(want), "{x},{y},{z}");
            }
        }
    }

    // Masked air voxels in a prefab (like `Prefab::vault`'s hollow interior) are also skipped
    // rather than carving existing rock under `IntoAir`.
    let (mut w2, _r2) = World::generate(extent, &UniformSource(3), &test_table()).into_writer();
    let r2 = w2
        .stamp_with(
            &Prefab::vault(16, 4),
            [8, 8, 8],
            Rot::IDENTITY,
            StampPolicy::IntoAir,
            None,
        )
        .unwrap();
    assert!(r2.changed_from.is_empty());
    assert!(r2.touched.is_empty());
    assert_eq!(r2.skipped, 16 * 16 * 16);
}

/// Plan 0084 Phase 1: `StampPolicy::Erase` clears only voxels currently holding the prefab's
/// material, preserving player-placed rock columns, already-carved air, and unmasked voxels,
/// while counting exact `skipped` voxels on both uniform and full bricks.
#[test]
fn stamp_policy_erase_clears_only_matching_prefab_voxels() {
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let (mut writer, _res) =
        World::generate(extent, &UniformSource(AIR), &test_table()).into_writer();
    let world = Arc::clone(writer.world());
    let before = world.voxel_hash();

    // Build an asymmetric 10x10x10 prefab with walls of material 2, roof of material 4,
    // masked-air door cutout, and unmasked interior.
    let house = Prefab::from_fn([10, 10, 10], |[x, y, z]| {
        if z == 9 {
            Some(4)
        } else if x == 0 || x == 9 || y == 0 || y == 9 {
            if x == 0 && (4..6).contains(&y) && z < 4 {
                Some(AIR)
            } else {
                Some(2)
            }
        } else {
            None
        }
    });
    let origin = [10, 10, 10];
    let placed = writer
        .stamp_with(&house, origin, Rot::IDENTITY, StampPolicy::IntoAir, None)
        .unwrap();
    assert_eq!(placed.skipped, 0);

    // Player replaces a 2x1x4 section of wall with rock (material 3), carves a 1x1x1 hole,
    // and builds a rock column inside the unmasked interior.
    writer
        .apply(&EditOp::box_(
            Fixed3([10 * FIXED_ONE, 10 * FIXED_ONE, 10 * FIXED_ONE]),
            Fixed3([12 * FIXED_ONE, 11 * FIXED_ONE, 14 * FIXED_ONE]),
            Mode::Replace { from: 2, to: 3 },
        ))
        .unwrap();
    writer
        .apply(&EditOp::box_(
            Fixed3([19 * FIXED_ONE, 15 * FIXED_ONE, 15 * FIXED_ONE]),
            Fixed3([20 * FIXED_ONE, 16 * FIXED_ONE, 16 * FIXED_ONE]),
            Mode::Carve,
        ))
        .unwrap();
    writer
        .apply(&EditOp::box_(
            Fixed3([15 * FIXED_ONE, 15 * FIXED_ONE, 10 * FIXED_ONE]),
            Fixed3([16 * FIXED_ONE, 16 * FIXED_ONE, 20 * FIXED_ONE]),
            Mode::Fill(3),
        ))
        .unwrap();

    // Erase the house: only voxels matching the prefab's own materials are cleared.
    let erased = writer
        .stamp_with(&house, origin, Rot::IDENTITY, StampPolicy::Erase, None)
        .unwrap();
    // 8 wall voxels replaced by rock + 1 carved hole = 9 non-matching masked voxels skipped.
    // Note: the player's interior column at z=19 sits at roof (z=9, mat 4), and Fill(3) left
    // that roof voxel as 4 (since Fill only writes AIR), so roof voxel [15,15,19] IS erased.
    assert_eq!(erased.skipped, 9);
    // Player's replaced rock wall and interior rock column survive!
    for z in 10..14 {
        assert_eq!(world.material_at([10, 10, z]), Some(3));
        assert_eq!(world.material_at([11, 10, z]), Some(3));
    }
    for z in 10..19 {
        assert_eq!(world.material_at([15, 15, z]), Some(3));
    }
    // Original prefab wall/roof voxels elsewhere are back to AIR.
    assert_eq!(world.material_at([19, 19, 10]), Some(AIR));
    assert_eq!(world.material_at([10, 10, 19]), Some(AIR));

    // Clean stamp followed immediately by Erase restores the exact pre-build world hash.
    let (mut w2, _r2) = World::generate(extent, &UniformSource(AIR), &test_table()).into_writer();
    let world2 = Arc::clone(w2.world());
    w2.stamp_with(&house, origin, Rot::Z90, StampPolicy::IntoAir, None)
        .unwrap();
    assert_ne!(world2.voxel_hash(), before);
    let e2 = w2
        .stamp_with(&house, origin, Rot::Z90, StampPolicy::Erase, None)
        .unwrap();
    assert_eq!(e2.skipped, 0);
    assert_eq!(world2.voxel_hash(), before);

    // Uniform-brick Erase mismatch skips whole brick without modifying it.
    let (mut w3, _r3) = World::generate(extent, &UniformSource(3), &test_table()).into_writer();
    let e3 = w3
        .stamp_with(
            &Prefab::uniform([8, 8, 8], 2),
            [0, 0, 0],
            Rot::IDENTITY,
            StampPolicy::Erase,
            None,
        )
        .unwrap();
    assert!(e3.touched.is_empty());
    assert_eq!(e3.skipped, 512);
}

/// Plan 0084 Phase 1: rotated `region` writes exact slab slices in the prefab's rotated local
/// frame, and combining slabs covering the rotated height equals one whole rotated stamp.
#[test]
fn stamp_rotated_region_writes_exact_slab_slices() {
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    // Asymmetric 5x7x9 prefab where every voxel has a distinct material pattern.
    let prefab = Prefab::from_fn([5, 7, 9], |[x, y, z]| {
        if (x + y + z) % 3 == 0 {
            None
        } else {
            Some(((x * 3 + y * 5 + z * 7) % 4 + 1) as MaterialId)
        }
    });
    let origin = VoxelCoord([12, 14, 16]);

    for rot in [Rot::IDENTITY, Rot::Z90, Rot::from_index(13).unwrap()] {
        let size = rot.apply_size(prefab.size()).map(|v| v as i32);

        // Reference: single whole stamp.
        let (mut w_ref, _r_ref) =
            World::generate(extent, &UniformSource(AIR), &test_table()).into_writer();
        let ref_world = Arc::clone(w_ref.world());
        w_ref
            .stamp_with(&prefab, origin, rot, StampPolicy::IntoAir, None)
            .unwrap();

        // Slab-by-slab along rotated Z using `region`.
        let (mut w_slab, _r_slab) =
            World::generate(extent, &UniformSource(AIR), &test_table()).into_writer();
        let slab_world = Arc::clone(w_slab.world());
        let mut z = 0;
        while z < size[2] {
            let z_hi = (z + 1).min(size[2] - 1);
            let region = Some(([0, 0, z], [size[0] - 1, size[1] - 1, z_hi]));
            w_slab
                .stamp_with(&prefab, origin, rot, StampPolicy::IntoAir, region)
                .unwrap();
            // No voxel above `z_hi` in rotated local frame may be written yet.
            for check_z in (z_hi + 1)..size[2] {
                for y in 0..size[1] {
                    for x in 0..size[0] {
                        assert_eq!(
                            slab_world.material_at([
                                origin.0[0] + x,
                                origin.0[1] + y,
                                origin.0[2] + check_z
                            ]),
                            Some(AIR),
                            "rot={rot:?} slab z..={z_hi} leaked into z={check_z}"
                        );
                    }
                }
            }
            z = z_hi + 1;
        }
        assert_eq!(
            slab_world.voxel_hash(),
            ref_world.voxel_hash(),
            "rot={rot:?}: slab-by-slab region stamp must match whole stamp"
        );

        // Inverted or out-of-bounds region is a no-op.
        let empty = w_slab
            .stamp_with(
                &prefab,
                origin,
                rot,
                StampPolicy::Overwrite,
                Some(([size[0], 0, 0], [size[0] + 5, 5, 5])),
            )
            .unwrap();
        assert_eq!(empty, EditResult::default());
    }
}

/// Plan 0084 Phase 2: `reveal(..., slab: 1, Axis::Z, IntoAir)` matches a single whole-stage
/// `IntoAir` stamp to a pinned cross-platform world hash, and `demolish` restores pre-build
/// world hashes while preserving player-placed rock columns.
#[test]
fn reveal_matches_whole_stage_pinned_hash_and_demolish_preserves_player_rock() {
    use svet_world::stamp::Axis;

    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    // Terrain: z < 6 is rock (material 3), z >= 6 is AIR.
    let terrain = FnSource(|[_, _, z]: [i32; 3]| if z < 6 { 3 } else { AIR });
    let make_world = || World::generate(extent, &terrain, &test_table()).into_writer();

    // Two-part stage: a stone nave (8x6x10) and a rotated side tower (4x6x14) slightly
    // embedded into z=4..6 so `IntoAir` skips the buried rock base while building above it.
    let nave = Arc::new(Prefab::from_fn([8, 6, 10], |[x, y, z]| {
        if z == 0 || z == 9 || x == 0 || x == 7 || y == 0 || y == 5 {
            Some(2)
        } else {
            None
        }
    }));
    let tower = Arc::new(Prefab::from_fn([4, 6, 14], |[x, y, z]| {
        if z == 13 {
            Some(4)
        } else if x == 0 || x == 3 || y == 0 || y == 5 {
            Some(5)
        } else {
            None
        }
    }));
    let placements = vec![
        (Arc::clone(&nave), VoxelCoord([10, 10, 4]), Rot::IDENTITY),
        (Arc::clone(&tower), VoxelCoord([18, 11, 4]), Rot::Z90),
    ];

    let mut reg = PrefabRegistry::new();
    reg.register(Arc::clone(&nave)).unwrap();
    reg.register(Arc::clone(&tower)).unwrap();

    // Reference: single whole-stage `IntoAir` stamps.
    let (mut w_ref, _r_ref) = make_world();
    let world_ref = Arc::clone(w_ref.world());
    let pre_build_hash = world_ref.voxel_hash();
    for (p, o, r) in &placements {
        w_ref
            .stamp_with(p, *o, *r, StampPolicy::IntoAir, None)
            .unwrap();
    }
    let built_hash = world_ref.voxel_hash();
    assert_ne!(built_hash, pre_build_hash);

    // Reveal slab by slab (`slab = 1`, `Axis::Z`, `IntoAir`): 14 Z slabs total (z=4..=17).
    let ops = reveal(&placements, 1, Axis::Z, StampPolicy::IntoAir);
    assert_eq!(ops.len(), 10 + 14, "nave spans 10 Z slabs, tower spans 14");

    let (mut w_rev, _r_rev) = make_world();
    let world_rev = Arc::clone(w_rev.world());
    for op in &ops {
        op.apply(&mut w_rev, &reg).unwrap();
    }
    assert_eq!(world_rev.voxel_hash(), built_hash);
    // Pinned cross-platform world hashes (FNV-1a over canonical chunks).
    const PINNED_PRE_BUILD: u64 = 0x2db1_7fb1_2ff7_e495;
    const PINNED_BUILT: u64 = 0xf2fc_2aac_d8c1_ee95;
    assert_eq!(pre_build_hash, PINNED_PRE_BUILD);
    assert_eq!(built_hash, PINNED_BUILT);

    // Also verify `Axis::X` and `Axis::Y` with thicker slabs match `built_hash`.
    for (axis, slab) in [(Axis::X, 2), (Axis::Y, 3), (Axis::Z, 4)] {
        let (mut w_ax, _r_ax) = make_world();
        for op in reveal(&placements, slab, axis, StampPolicy::IntoAir) {
            op.apply(&mut w_ax, &reg).unwrap();
        }
        assert_eq!(
            w_ax.world().voxel_hash(),
            built_hash,
            "{axis:?} slab={slab}"
        );
    }

    // Demolish clean build restores exact pre-build world hash.
    let demo_ops = demolish(&placements, 1, Axis::Z);
    assert_eq!(demo_ops.len(), ops.len());
    for op in &demo_ops {
        op.apply(&mut w_rev, &reg).unwrap();
    }
    assert_eq!(world_rev.voxel_hash(), pre_build_hash);

    // Build again, then have a player place a rock (material 3) column right through the nave
    // wall and interior; `demolish` clears the structure while preserving the player column
    // and the original terrain beneath it.
    let (mut w_col, _r_col) = make_world();
    let world_col = Arc::clone(w_col.world());
    for op in &ops {
        op.apply(&mut w_col, &reg).unwrap();
    }
    // Player replaces a column at [10, 12, 6..18] (cutting through nave wall at x=10, z=6..14
    // and rising above it) with rock (material 3).
    w_col
        .apply(&EditOp::box_(
            Fixed3([10 * FIXED_ONE, 12 * FIXED_ONE, 6 * FIXED_ONE]),
            Fixed3([11 * FIXED_ONE, 13 * FIXED_ONE, 18 * FIXED_ONE]),
            Mode::Replace { from: 2, to: 3 },
        ))
        .unwrap();
    w_col
        .apply(&EditOp::box_(
            Fixed3([10 * FIXED_ONE, 12 * FIXED_ONE, 6 * FIXED_ONE]),
            Fixed3([11 * FIXED_ONE, 13 * FIXED_ONE, 18 * FIXED_ONE]),
            Mode::Fill(3),
        ))
        .unwrap();

    // Reference world: terrain + only the player rock column (no structure).
    let (mut w_expect, _r_expect) = make_world();
    w_expect
        .apply(&EditOp::box_(
            Fixed3([10 * FIXED_ONE, 12 * FIXED_ONE, 6 * FIXED_ONE]),
            Fixed3([11 * FIXED_ONE, 13 * FIXED_ONE, 18 * FIXED_ONE]),
            Mode::Fill(3),
        ))
        .unwrap();
    let expect_with_column = w_expect.world().voxel_hash();

    for op in &demo_ops {
        op.apply(&mut w_col, &reg).unwrap();
    }
    assert_eq!(world_col.voxel_hash(), expect_with_column);
    for z in 6..18 {
        assert_eq!(world_col.material_at([10, 12, z]), Some(3));
    }
    assert_eq!(world_col.material_at([10, 10, 7]), Some(AIR));
    assert_eq!(world_col.material_at([10, 10, 5]), Some(3));
}
