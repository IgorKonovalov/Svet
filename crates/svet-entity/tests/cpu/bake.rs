//! CPU unit and property tests for `svet_entity::bake_pose` (Plan 0192 Phase 1, ADR-0069).

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_entity::{
    Alternate, Baked, Coverage, EntityBakeError, EntitySet, Model, Part, PartPose, Pose, PoseError,
    Quat, SCALE_MAX, SCALE_ONE, Variant, bake_pose,
};
use svet_world::{
    AIR, ChunkExtent, Fixed3, Material, MaterialId, MaterialTable, Prefab, Rot, UniformSource,
    VoxelCoord, World,
};

fn solid_prefab(size: [u32; 3], mat: MaterialId) -> Arc<Prefab> {
    let n = (size[0] * size[1] * size[2]) as usize;
    Arc::new(Prefab::new(size, vec![mat; n], None))
}

/// Patterned `detail = 1` volume with holes inside and solid corners so every outer face
/// touches the bounding box.
fn patterned_prefab(size: [u32; 3]) -> Arc<Prefab> {
    Arc::new(Prefab::from_fn(size, |[x, y, z]| {
        let corner = (x == 0 || x + 1 == size[0])
            && (y == 0 || y + 1 == size[1])
            && (z == 0 || z + 1 == size[2]);
        if corner {
            return Some(1);
        }
        let h = (x * 11 + y * 17 + z * 29) % 5;
        if h == 0 { None } else { Some(h as MaterialId) }
    }))
}

#[test]
fn axis_aligned_detail_one_cube_bakes_to_identical_prefab_id() {
    for vol in [solid_prefab([8, 8, 8], 3), patterned_prefab([8, 10, 6])] {
        let size = vol.size();
        let pivot = size.map(|s| (s as i32) * 128);
        let model = Model::new(vec![Part {
            volume: vol.clone(),
            parent: None,
            pivot,
            detail: 1,
            coarse: 1,
        }])
        .unwrap();

        let target_origin = [100, -50, 25];
        let mut pose = Pose::rest(&model);
        pose.root = Fixed3([
            i64::from(target_origin[0]) * 256 + i64::from(pivot[0]),
            i64::from(target_origin[1]) * 256 + i64::from(pivot[1]),
            i64::from(target_origin[2]) * 256 + i64::from(pivot[2]),
        ]);

        for rule in [Coverage::Half, Coverage::Any] {
            let baked = bake_pose(&model, &pose, 0, rule).unwrap();
            assert_eq!(baked.origin, VoxelCoord(target_origin));
            assert_eq!(baked.prefab.size(), size);
            assert_eq!(baked.prefab.id(), vol.id());
        }
    }
}

/// Independent `f64` reference resampler: composes the part hierarchy in pure `f64`
/// (normalizing quaternions in `f64`, moving child pivots by `R_parent * (s_parent * t_child)`
/// without scaling child shapes per ADR-0064), samples `detail^3` `f64` sub-centers per world
/// voxel, applies `Coverage`, and resolves part overlaps in ascending part order.
fn f64_quat_norm(q: Quat) -> [f64; 4] {
    let raw = q.0.map(f64::from);
    let n2: f64 = raw.iter().map(|c| c * c).sum();
    if n2 == 0.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let inv = 1.0 / n2.sqrt();
    raw.map(|c| c * inv)
}

fn f64_quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let [aw, ax, ay, az] = a;
    let [bw, bx, by, bz] = b;
    let p = [
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
    ];
    let n = p.iter().map(|c| c * c).sum::<f64>().sqrt();
    p.map(|c| c / n)
}

fn f64_quat_mat(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [w, x, y, z] = q;
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

fn f64_reference_bake(
    model: &Model,
    pose: &Pose,
    variant: u8,
    rule: Coverage,
    scan_lo: [i32; 3],
    scan_hi: [i32; 3],
) -> BTreeMap<[i32; 3], MaterialId> {
    #[derive(Clone, Copy)]
    struct FrameF64 {
        pivot: [f64; 3],
        q: [f64; 4],
        m: [[f64; 3]; 3],
        s: [f64; 3],
    }

    let root_q = f64_quat_norm(pose.root_q);
    let root = FrameF64 {
        pivot: pose.root.0.map(|c| c as f64 / 256.0),
        q: root_q,
        m: f64_quat_mat(root_q),
        s: [1.0; 3],
    };

    let mut frames = Vec::with_capacity(model.parts().len());
    for (part, pp) in model.parts().iter().zip(&pose.parts) {
        let parent = match part.parent {
            Some(idx) => frames[usize::from(idx)],
            None => root,
        };
        let scaled_t = [0, 1, 2].map(|k| (f64::from(pp.t[k]) / 256.0) * parent.s[k]);
        let rot_t = [0, 1, 2].map(|r| (0..3).map(|c| parent.m[r][c] * scaled_t[c]).sum::<f64>());
        let pivot = [0, 1, 2].map(|k| parent.pivot[k] + rot_t[k]);
        let q = f64_quat_mul(parent.q, f64_quat_norm(pp.q));
        frames.push(FrameF64 {
            pivot,
            q,
            m: f64_quat_mat(q),
            s: pp.s.map(|c| f64::from(c) / 256.0),
        });
    }

    let mut out = BTreeMap::new();
    for (i, part) in model.parts().iter().enumerate() {
        if model.part_hidden(i, variant) {
            continue;
        }
        let f = frames[i];
        let vol = model.part_volume(i, variant);
        let size = vol.size();
        let local_pivot = model.part_pivot(i, variant).map(|c| f64::from(c) / 256.0);
        let sub = usize::from(part.detail);
        let threshold = match rule {
            Coverage::Half => (sub * sub * sub).div_ceil(2),
            Coverage::Any => 1,
        };
        let inv_sub = 1.0 / (sub as f64);
        let model_scale = f64::from(part.coarse) / f64::from(part.detail);

        for wz in scan_lo[2]..=scan_hi[2] {
            for wy in scan_lo[1]..=scan_hi[1] {
                for wx in scan_lo[0]..=scan_hi[0] {
                    let w = [wx, wy, wz];
                    if out.contains_key(&w) {
                        continue;
                    }
                    let mut hits = Vec::new();
                    for sz in 0..sub {
                        for sy in 0..sub {
                            for sx in 0..sub {
                                let wp = [
                                    wx as f64 + (sx as f64 + 0.5) * inv_sub,
                                    wy as f64 + (sy as f64 + 0.5) * inv_sub,
                                    wz as f64 + (sz as f64 + 0.5) * inv_sub,
                                ];
                                let rel = [0, 1, 2].map(|k| wp[k] - f.pivot[k]);
                                let back = [0, 1, 2]
                                    .map(|c| (0..3).map(|r| f.m[r][c] * rel[r]).sum::<f64>());
                                let local = [0, 1, 2]
                                    .map(|k| local_pivot[k] + back[k] / (model_scale * f.s[k]));
                                if (0..3).all(|k| local[k] >= 0.0 && local[k] < f64::from(size[k]))
                                {
                                    let lv = local.map(|c| c.floor() as i32);
                                    if let Some(m) = vol.get(lv)
                                        && m != AIR
                                    {
                                        hits.push(model.remap_material(variant, m));
                                    }
                                }
                            }
                        }
                    }
                    if hits.len() >= threshold {
                        hits.sort_unstable();
                        let mut best = hits[0];
                        let mut best_n = 0usize;
                        let mut k = 0;
                        while k < hits.len() {
                            let m = hits[k];
                            let mut j = k + 1;
                            while j < hits.len() && hits[j] == m {
                                j += 1;
                            }
                            if j - k > best_n {
                                best = m;
                                best_n = j - k;
                            }
                            k = j;
                        }
                        out.insert(w, best);
                    }
                }
            }
        }
    }
    out
}

fn baked_cells(b: &Baked) -> BTreeMap<[i32; 3], MaterialId> {
    let mut map = BTreeMap::new();
    b.prefab.for_each_written(|[lx, ly, lz], m| {
        map.insert(
            [
                b.origin.0[0] + lx as i32,
                b.origin.0[1] + ly as i32,
                b.origin.0[2] + lz as i32,
            ],
            m,
        );
    });
    map
}

#[test]
fn detail_two_coarse_two_and_part_scales_agree_within_two_percent_of_f64_reference() {
    let rotations = [
        Quat([15137, 0, 0, 6270]),
        Quat([14189, 5120, -4096, 4800]).normalized(),
        Quat([12800, -6400, 5800, 5200]).normalized(),
    ];

    struct Case {
        size: [u32; 3],
        detail: u8,
        coarse: u8,
        scale: [u16; 3],
        label: &'static str,
    }

    let single_cases = [
        Case {
            size: [16, 12, 10],
            detail: 2,
            coarse: 1,
            scale: [SCALE_ONE; 3],
            label: "detail=2",
        },
        Case {
            size: [24, 20, 16],
            detail: 4,
            coarse: 1,
            scale: [SCALE_ONE; 3],
            label: "detail=4",
        },
        Case {
            size: [6, 5, 4],
            detail: 1,
            coarse: 2,
            scale: [SCALE_ONE; 3],
            label: "coarse=2",
        },
        Case {
            size: [14, 12, 10],
            detail: 2,
            coarse: 1,
            scale: [384, 192, 320],
            label: "detail=2 non-uniform scale",
        },
        Case {
            size: [5, 4, 4],
            detail: 1,
            coarse: 2,
            scale: [320, 224, 288],
            label: "coarse=2 non-uniform scale",
        },
        Case {
            size: [10, 10, 8],
            detail: 1,
            coarse: 1,
            scale: [192, 384, 256],
            label: "detail=1 non-uniform scale",
        },
    ];

    for c in &single_cases {
        let model = Model::new(vec![Part {
            volume: solid_prefab(c.size, 4),
            parent: None,
            pivot: c.size.map(|s| (s as i32) * 128),
            detail: c.detail,
            coarse: c.coarse,
        }])
        .unwrap();

        for (ri, &q) in rotations.iter().enumerate() {
            let mut pose = Pose::rest(&model);
            pose.root = Fixed3([10 * 256 + 73, -6 * 256 + 19, 14 * 256 + 141]);
            pose.root_q = q;
            pose.parts[0].s = c.scale;

            let baked = bake_pose(&model, &pose, 0, Coverage::Half).unwrap();
            let int_map = baked_cells(&baked);
            let scan_lo = baked.origin.0.map(|v| v - 1);
            let scan_hi = [0, 1, 2].map(|k| baked.origin.0[k] + baked.prefab.size()[k] as i32);
            let ref_map = f64_reference_bake(&model, &pose, 0, Coverage::Half, scan_lo, scan_hi);

            let mut sym_diff = 0usize;
            for (k, &v) in &int_map {
                if ref_map.get(k) != Some(&v) {
                    sym_diff += 1;
                }
            }
            for k in ref_map.keys() {
                if !int_map.contains_key(k) {
                    sym_diff += 1;
                }
            }
            let denom = ref_map.len().max(1) as f64;
            let diff_ratio = sym_diff as f64 / denom;
            let count_err = (int_map.len() as f64 - ref_map.len() as f64).abs() / denom;
            assert!(
                diff_ratio <= 0.02,
                "{} rot {ri}: integer vs f64 reference cell diff {:.4} % > 2 % ({sym_diff} / {})",
                c.label,
                diff_ratio * 100.0,
                ref_map.len()
            );
            assert!(
                count_err <= 0.02,
                "{} rot {ri}: integer count {} vs f64 reference count {} ({:.4} % > 2 %)",
                c.label,
                int_map.len(),
                ref_map.len(),
                count_err * 100.0
            );
        }
    }

    // Two-part parent + child hierarchy where parent has non-uniform scale moving child pivot
    // without scaling child shape (ADR-0064).
    let hier = Model::new(vec![
        Part {
            volume: solid_prefab([12, 10, 8], 2),
            parent: None,
            pivot: [6 * 256, 5 * 256, 4 * 256],
            detail: 2,
            coarse: 1,
        },
        Part {
            volume: solid_prefab([4, 4, 4], 5),
            parent: Some(0),
            pivot: [2 * 256, 2 * 256, 2 * 256],
            detail: 1,
            coarse: 2,
        },
    ])
    .unwrap();
    let mut pose = Pose::rest(&hier);
    pose.root = Fixed3([20 * 256 + 51, 15 * 256 + 9, 8 * 256 + 200]);
    pose.root_q = Quat([14189, 5120, -4096, 4800]).normalized();
    pose.parts[0].s = [384, 192, 320];
    pose.parts[1] = PartPose {
        t: [8 * 256, 0, 0],
        q: Quat([15137, 0, 6270, 0]).normalized(),
        s: [192, 256, 320],
    };
    let baked = bake_pose(&hier, &pose, 0, Coverage::Half).unwrap();
    let int_map = baked_cells(&baked);
    let scan_lo = baked.origin.0.map(|c| c - 1);
    let scan_hi = [0, 1, 2].map(|k| baked.origin.0[k] + baked.prefab.size()[k] as i32);
    let ref_map = f64_reference_bake(&hier, &pose, 0, Coverage::Half, scan_lo, scan_hi);
    let sym_diff = int_map
        .iter()
        .filter(|(k, v)| ref_map.get(*k) != Some(*v))
        .count()
        + ref_map.keys().filter(|k| !int_map.contains_key(*k)).count();
    let diff_ratio = sym_diff as f64 / ref_map.len() as f64;
    assert!(
        diff_ratio <= 0.02,
        "parent/child scaled hierarchy diff {:.4} % > 2 %",
        diff_ratio * 100.0
    );
}

#[test]
fn coverage_any_preserves_subvoxel_sheet_that_coverage_half_drops() {
    // A 1-model-voxel-thick sheet at detail = 4 (`0.25` world voxel thick) covers 16 of the 64
    // sub-centers in each world voxel (`< 32` required by `Coverage::Half`, `>= 1` for `Any`).
    let sheet = Model::new(vec![Part {
        volume: solid_prefab([12, 12, 1], 7),
        parent: None,
        pivot: [0, 0, 0],
        detail: 4,
        coarse: 1,
    }])
    .unwrap();
    let pose = Pose::rest(&sheet);
    assert_eq!(
        bake_pose(&sheet, &pose, 0, Coverage::Half),
        Err(EntityBakeError::Empty)
    );
    let any = bake_pose(&sheet, &pose, 0, Coverage::Any).unwrap();
    assert_eq!(any.origin, VoxelCoord([0, 0, 0]));
    assert_eq!(any.prefab.size(), [3, 3, 1]);
    assert_eq!(any.prefab.written_count(), 9);
}

#[test]
fn hidden_parts_swaps_remaps_and_ascending_part_overlap_precedence() {
    // Three 6x4x4 boxes stepped by +3 along X so part 0 covers x in 0..6 (mat 1),
    // part 1 covers x in 3..9 (mat 2, overlapping 3..6 with part 0), and
    // part 2 covers x in 6..12 (mat 3, overlapping 6..9 with part 1).
    let base_model = Model::new(vec![
        Part {
            volume: solid_prefab([6, 4, 4], 1),
            parent: None,
            pivot: [0, 0, 0],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: solid_prefab([6, 4, 4], 2),
            parent: Some(0),
            pivot: [0, 0, 0],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: solid_prefab([6, 4, 4], 3),
            parent: Some(0),
            pivot: [0, 0, 0],
            detail: 1,
            coarse: 1,
        },
    ])
    .unwrap();

    // Alternate for part 2: taller 2x4x6 pillar shifted -2 in local z via pivot [0, 0, 2*256].
    let alt_pillar = Alternate {
        volume: solid_prefab([2, 4, 6], 3),
        pivot: [0, 0, 2 * 256],
    };
    let mut v1 = Variant {
        hidden: 1 << 0,
        ..Variant::default()
    };
    v1.volume[2] = 1;
    v1.remap = vec![(2, 12), (3, 13)];

    let v2_all_hidden = Variant {
        hidden: 0b111,
        ..Variant::default()
    };

    let model = Arc::new(
        base_model
            .with_variants(vec![alt_pillar], vec![v1, v2_all_hidden])
            .unwrap(),
    );
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([10 * 256, 20 * 256, 30 * 256]);
    pose.parts[1].t = [3 * 256, 0, 0];
    pose.parts[2].t = [6 * 256, 0, 0];

    // Variant 0: ascending part order precedence (part 0 beats part 1 on x=3..6, part 1 beats
    // part 2 on x=6..9) matches `EntitySet::raycast` from outside.
    let b0 = bake_pose(&model, &pose, 0, Coverage::Half).unwrap();
    assert_eq!(b0.origin, VoxelCoord([10, 20, 30]));
    assert_eq!(b0.prefab.size(), [12, 4, 4]);
    for x in 0..12 {
        let want = if x < 6 {
            1
        } else if x < 9 {
            2
        } else {
            3
        };
        assert_eq!(b0.prefab.get([x, 1, 1]), Some(want), "x={x}");
    }

    // Stamp b0 into a headless World and check raycast parity with `EntitySet::raycast`.
    let mut table = MaterialTable::new();
    for i in 1..=15 {
        table.push(Material::named(format!("m{i}")));
    }
    let (mut writer, _res) = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 2]),
        &UniformSource(AIR),
        &table,
    )
    .into_writer();
    writer.stamp(&b0.prefab, b0.origin, Rot::IDENTITY).unwrap();
    let mut set = EntitySet::new();
    set.insert(model.clone(), pose.clone()).unwrap();
    for x in 10..22 {
        let ray_o = Fixed3([x * 256 + 128, 15 * 256 + 128, 32 * 256 + 128]);
        let dir = [0, 256, 0];
        let wh = writer
            .world()
            .raycast(ray_o, dir, 32 * 256)
            .unwrap()
            .unwrap();
        let eh = set.raycast(ray_o, dir, 32 * 256).unwrap();
        assert_eq!(wh.material, eh.material, "column x={x}");
        assert_eq!(wh.t, eh.t, "column x={x}");
    }

    // Variant 1: part 0 hidden (revealing part 1 remapped 2->12 across x=3..9), part 2 swapped
    // to alt_pillar (x=6..8, z=-2..4 relative to root, remapped 3->13, yielding to part 1 on
    // their overlap z=0..4 and protruding alone on z=-2..0!).
    let b1 = bake_pose(&model, &pose, 1, Coverage::Half).unwrap();
    assert_eq!(b1.origin, VoxelCoord([13, 20, 28]));
    assert_eq!(b1.prefab.size(), [6, 4, 6]);
    // At z = 30 (local z = 2), x = 13..19 (local x = 0..6) is all part 1's remapped material 12.
    for lx in 0..6 {
        assert_eq!(b1.prefab.get([lx, 1, 2]), Some(12), "lx={lx}");
    }
    // Below part 1 at z = 28..30 (local z = 0..2), swapped part 2 protrudes at x = 16..18
    // (local x = 3..5) with remapped material 13, while local x = 0..3 is unwritten (`None`).
    assert_eq!(b1.prefab.get([0, 1, 0]), None);
    assert_eq!(b1.prefab.get([3, 1, 0]), Some(13));
    assert_eq!(b1.prefab.get([4, 1, 1]), Some(13));

    // Variant 2: all parts hidden -> Empty.
    assert_eq!(
        bake_pose(&model, &pose, 2, Coverage::Half),
        Err(EntityBakeError::Empty)
    );
}

#[test]
fn extents_over_256_return_too_large_and_exact_256_succeeds() {
    // Exact 256 world voxels (`64 * coarse 4 = 256`) succeeds despite conservative AABB margin.
    let exact_256 = Model::new(vec![Part {
        volume: solid_prefab([64, 1, 1], 1),
        parent: None,
        pivot: [0, 0, 0],
        detail: 1,
        coarse: 4,
    }])
    .unwrap();
    let ok = bake_pose(&exact_256, &Pose::rest(&exact_256), 0, Coverage::Half).unwrap();
    assert_eq!(ok.prefab.size(), [256, 4, 4]);

    // 320 world voxels (`64 * coarse 5 = 320 > 256`) -> TooLarge.
    let coarse_over = Model::new(vec![Part {
        volume: solid_prefab([64, 1, 1], 1),
        parent: None,
        pivot: [0, 0, 0],
        detail: 1,
        coarse: 5,
    }])
    .unwrap();
    assert_eq!(
        bake_pose(&coarse_over, &Pose::rest(&coarse_over), 0, Coverage::Half),
        Err(EntityBakeError::TooLarge)
    );

    // Scale pushing 64 * coarse 2 * (520 / 256) = 260 > 256 -> TooLarge; scale 1024 at coarse 1
    // (`64 * 4 = 256`) -> Ok.
    let scale_256 = Model::new(vec![Part {
        volume: solid_prefab([64, 1, 1], 1),
        parent: None,
        pivot: [0, 0, 0],
        detail: 1,
        coarse: 1,
    }])
    .unwrap();
    let mut p_256 = Pose::rest(&scale_256);
    p_256.parts[0].s = [SCALE_MAX, SCALE_ONE, SCALE_ONE];
    assert_eq!(
        bake_pose(&scale_256, &p_256, 0, Coverage::Half)
            .unwrap()
            .prefab
            .size(),
        [256, 1, 1]
    );

    let scale_over = Model::new(vec![Part {
        volume: solid_prefab([64, 1, 1], 1),
        parent: None,
        pivot: [0, 0, 0],
        detail: 1,
        coarse: 2,
    }])
    .unwrap();
    let mut p_over = Pose::rest(&scale_over);
    p_over.parts[0].s = [520, SCALE_ONE, SCALE_ONE];
    assert_eq!(
        bake_pose(&scale_over, &p_over, 0, Coverage::Half),
        Err(EntityBakeError::TooLarge)
    );

    // Two small 4^3 parts separated across 256 vs 257 vs 500_000 world voxels.
    let pair = Model::new(vec![
        Part {
            volume: solid_prefab([4, 4, 4], 1),
            parent: None,
            pivot: [0, 0, 0],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: solid_prefab([4, 4, 4], 2),
            parent: None,
            pivot: [0, 0, 0],
            detail: 1,
            coarse: 1,
        },
    ])
    .unwrap();
    let mut p_fit = Pose::rest(&pair);
    p_fit.parts[1].t = [252 * 256, 0, 0]; // x in 0..4 and 252..256 -> span 256
    assert_eq!(
        bake_pose(&pair, &p_fit, 0, Coverage::Half)
            .unwrap()
            .prefab
            .size()[0],
        256
    );
    let mut p_257 = Pose::rest(&pair);
    p_257.parts[1].t = [253 * 256, 0, 0]; // x in 0..4 and 253..257 -> span 257 > 256
    assert_eq!(
        bake_pose(&pair, &p_257, 0, Coverage::Half),
        Err(EntityBakeError::TooLarge)
    );
    let mut p_huge = Pose::rest(&pair);
    p_huge.parts[1].t = [500_000 * 256, 0, 0];
    assert_eq!(
        bake_pose(&pair, &p_huge, 0, Coverage::Half),
        Err(EntityBakeError::TooLarge)
    );

    // Invalid pose / variant / domain errors.
    let mut bad_parts = Pose::rest(&pair);
    bad_parts.parts.pop();
    assert_eq!(
        bake_pose(&pair, &bad_parts, 0, Coverage::Half),
        Err(EntityBakeError::Pose(PoseError::PartCount {
            expected: 2,
            got: 1,
        }))
    );
    assert_eq!(
        bake_pose(&pair, &Pose::rest(&pair), 1, Coverage::Half),
        Err(EntityBakeError::Pose(PoseError::UnknownVariant {
            variant: 1,
            count: 1,
        }))
    );
    let mut out_of_domain = Pose::rest(&pair);
    out_of_domain.root = Fixed3([i64::MAX, 0, 0]);
    assert_eq!(
        bake_pose(&pair, &out_of_domain, 0, Coverage::Half),
        Err(EntityBakeError::OutOfBounds)
    );
}

#[test]
fn sparse_canvas_bakes_negative_origin_across_brick_boundaries() {
    // Conservative `union_hi - union_lo + 1 >= 320 > DENSE_SPAN_CAP = 288` triggers
    // `Backing::Sparse`, while the 10 solid model voxels (`x in 0..5` and `x in 8..13`, leaving
    // a 15-world-voxel air gap across unallocated `8^3` bricks) at a negative `Fixed3` root
    // (`[-37, -11, -10]` world voxels, crossing `-8` brick boundaries on every axis) span
    // `[65, 5, 5]` solid world voxels (`<= 256`) and round-trip exact voxel coordinates and
    // materials through `div_euclid(8)` / `rem_euclid(8)`.
    let sparse_vol = Arc::new(Prefab::from_fn([64, 1, 1], |[x, _, _]| match x {
        0..5 => Some((x + 1) as MaterialId),
        8..13 => Some((x - 8 + 6) as MaterialId),
        _ => None,
    }));
    assert_eq!(sparse_vol.written_count(), 10);
    let sparse_ok = Model::new(vec![
        Part {
            volume: sparse_vol,
            parent: None,
            pivot: [0, 0, 0],
            detail: 1,
            coarse: 5,
        },
        Part {
            volume: solid_prefab([1, 1, 1], 99),
            parent: Some(0),
            pivot: [0, 0, 0],
            detail: 1,
            coarse: 1,
        },
    ])
    .unwrap();
    let mut p_sparse = Pose::rest(&sparse_ok);
    p_sparse.root = Fixed3([-37 * 256, -11 * 256, -10 * 256]);
    // Overlap part 0 at `[-35, -9, -8]` (`div_euclid(8) = [-5, -2, -1]`, `rem_euclid(8) = [5, 7, 0]`)
    // so `Canvas::is_filled` is also exercised on `Backing::Sparse` (part 0 keeps material 1).
    p_sparse.parts[1].t = [2 * 256, 2 * 256, 2 * 256];
    let baked = bake_pose(&sparse_ok, &p_sparse, 0, Coverage::Half).unwrap();
    assert_eq!(baked.origin, VoxelCoord([-37, -11, -10]));
    assert_eq!(baked.prefab.size(), [65, 5, 5]);
    assert_eq!(baked.prefab.written_count(), 10 * 5 * 5 * 5);
    for lz in 0..5i32 {
        for ly in 0..5i32 {
            for lx in 0..65i32 {
                let want = match lx / 5 {
                    mv @ 0..5 => Some((mv + 1) as MaterialId),
                    mv @ 8..13 => Some((mv - 8 + 6) as MaterialId),
                    _ => None,
                };
                let wx = baked.origin.0[0] + lx;
                let wy = baked.origin.0[1] + ly;
                let wz = baked.origin.0[2] + lz;
                assert_eq!(
                    baked.prefab.get([lx, ly, lz]),
                    want,
                    "sparse cell world=[{wx}, {wy}, {wz}] brick={:?} local={:?}",
                    [wx, wy, wz].map(|c| c.div_euclid(8)),
                    [wx, wy, wz].map(|c| c.rem_euclid(8)),
                );
            }
        }
    }
}
