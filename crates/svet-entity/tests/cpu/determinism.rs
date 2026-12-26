//! Fixed vectors: seeded rays against a posed three-part model, and every tick of a three-part
//! clip, hash to committed constants, the same on every platform CI runs.

use std::sync::Arc;

use svet_entity::{
    Alternate, Clip, Coverage, EntityHit, EntitySet, Key, Model, Part, PartPose, Pose, Quat,
    SCALE_MAX, SCALE_MIN, SCALE_ONE, Socket, Track, Variant, bake_pose, blend, sample,
};
use svet_world::hash::Fnv1a;
use svet_world::{AIR, Face, Fixed3, MaterialId, Prefab};

/// A volume with a seeded pattern of holes and three materials, so a ray can pass between
/// voxels and the hit's material varies.
fn holed(size: [u32; 3], salt: u32) -> Arc<Prefab> {
    let mut voxels = Vec::new();
    for z in 0..size[2] {
        for y in 0..size[1] {
            for x in 0..size[0] {
                let h = (x * 7 + y * 13 + z * 31 + salt) % 5;
                voxels.push(if h == 0 { AIR } else { h as MaterialId });
            }
        }
    }
    Arc::new(Prefab::new(size, voxels, None))
}

fn model() -> Model {
    Model::new(vec![
        Part {
            volume: holed([8, 12, 6], 0),
            parent: None,
            pivot: [4 * 256, 6 * 256, 3 * 256],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: holed([8, 8, 8], 1),
            parent: Some(0),
            pivot: [4 * 256, 0, 4 * 256],
            detail: 2,
            coarse: 1,
        },
        Part {
            volume: holed([16, 4, 4], 2),
            parent: Some(0),
            pivot: [0, 2 * 256, 2 * 256],
            detail: 4,
            coarse: 1,
        },
    ])
    .unwrap()
}

fn pose(model: &Model) -> Pose {
    let mut p = Pose::rest(model);
    p.root = Fixed3([1000 * 256 + 37, -20 * 256 + 3, 517 * 256 + 201]);
    // 45 degrees about z, then 30 degrees about x.
    p.root_q = Quat([15137, 0, 0, 6270]) * Quat([15826, 4240, 0, 0]);
    p.parts[1] = PartPose {
        t: [0, 6 * 256, 0],
        // 60 degrees about y.
        q: Quat([14189, 0, 8192, 0]),
        s: [SCALE_ONE; 3],
    };
    p.parts[2] = PartPose {
        t: [4 * 256 + 77, 3 * 256, -100],
        // 90 degrees about z.
        q: Quat([11585, 0, 0, 11585]),
        s: [SCALE_ONE; 3],
    };
    p
}

/// SplitMix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in `[-span, span)`.
    fn within(&mut self, span: i64) -> i64 {
        (self.next() % (2 * span as u64)) as i64 - span
    }
}

fn face_index(f: Option<Face>) -> u8 {
    match f {
        None => 0,
        Some(Face::NegX) => 1,
        Some(Face::PosX) => 2,
        Some(Face::NegY) => 3,
        Some(Face::PosY) => 4,
        Some(Face::NegZ) => 5,
        Some(Face::PosZ) => 6,
    }
}

fn write_hit(h: &mut Fnv1a, hit: Option<EntityHit>) {
    match hit {
        None => h.write(&[0]),
        Some(e) => {
            h.write(&[1]);
            h.write(&e.entity.0.to_le_bytes());
            h.write(&[e.part]);
            h.write(&e.voxel);
            h.write(&[face_index(e.face)]);
            h.write(&e.material.to_le_bytes());
            h.write(&e.t.to_le_bytes());
        }
    }
}

/// The hit point lies on the hit voxel as `Pose::part_point` places it: within half the voxel's
/// diagonal of its centre, plus two units of rounding.
fn assert_near_the_voxel(set: &EntitySet, o: Fixed3, dir: [i64; 3], e: EntityHit) {
    let (model, pose) = set.get(e.entity).unwrap();
    let part = &model.parts()[usize::from(e.part)];
    let center = pose
        .part_point(
            model,
            usize::from(e.part),
            e.voxel.map(|c| i32::from(c) * 256 + 128),
        )
        .unwrap();
    let at = [0, 1, 2].map(|k| o.0[k] as f64 + dir[k] as f64 * e.t as f64 / 256.0);
    let dist = (0..3)
        .map(|k| (at[k] - center.0[k] as f64).powi(2))
        .sum::<f64>()
        .sqrt();
    let len = dir.iter().map(|&d| (d as f64).powi(2)).sum::<f64>().sqrt();
    // t is rounded down: up to one unit of t short of the face.
    let bound = 256.0 * 3f64.sqrt() / 2.0 / f64::from(part.detail) + 2.0 + len / 256.0;
    assert!(
        dist <= bound,
        "{e:?}: {dist} from the voxel centre, bound {bound}"
    );
}

/// The hash of 1024 rays: from points within 24 voxels of the root toward points within 8
/// voxels of it, `dir` the whole segment, `max_t` twice its length.
const ENTITY_HITS_HASH: u64 = 0xdb3d_3b37_c198_6f36;

#[test]
fn entity_hits_match_the_fixed_vectors() {
    let model = Arc::new(model());
    let pose = pose(&model);
    let root = pose.root.0;
    let mut set = EntitySet::new();
    set.insert(model, pose).unwrap();
    let mut rng = Rng(0x0062_0006);
    let mut h = Fnv1a::default();
    let mut hits = 0;
    let mut parts = [0; 3];
    for _ in 0..1024 {
        let o = root.map(|c| c + rng.within(24 * 256));
        let aim = root.map(|c| c + rng.within(8 * 256));
        let dir = [0, 1, 2].map(|k| aim[k] - o[k]);
        let hit = set.raycast(Fixed3(o), dir, 512);
        if let Some(e) = hit {
            hits += 1;
            parts[usize::from(e.part)] += 1;
            assert_near_the_voxel(&set, Fixed3(o), dir, e);
        }
        write_hit(&mut h, hit);
    }
    println!("hits {hits}, per part {parts:?}, hash {:#018x}", h.finish());
    assert!(parts.iter().all(|&n| n > 0), "every part is hit: {parts:?}");
    assert_eq!(h.finish(), ENTITY_HITS_HASH);
}

fn write_pose(h: &mut Fnv1a, p: &Pose) {
    for c in p.root.0 {
        h.write(&c.to_le_bytes());
    }
    for c in p.root_q.0 {
        h.write(&c.to_le_bytes());
    }
    for pp in &p.parts {
        for c in pp.t {
            h.write(&c.to_le_bytes());
        }
        for c in pp.q.0 {
            h.write(&c.to_le_bytes());
        }
    }
}

/// A 48-tick looped clip on the three-part model: the root part sways, part 1 turns through
/// keys whose neighbours include a negative dot product, part 2 slides and turns about two
/// axes. Keys sit at uneven ticks so the divisions round.
fn three_part_clip(model: &Model) -> Clip {
    let k = |tick, t, q| Key {
        tick,
        t,
        q,
        s: [SCALE_ONE; 3],
    };
    Clip::new(
        model,
        48,
        true,
        vec![
            Track {
                part: 0,
                keys: vec![
                    k(0, [0, 0, 0], Quat::IDENTITY),
                    k(17, [-301, 77, 5], Quat([15826, 4240, 0, 0])),
                    k(48, [0, 0, 0], Quat::IDENTITY),
                ],
            },
            Track {
                part: 1,
                keys: vec![
                    k(3, [0, 0, 0], Quat([14189, 0, 8192, 0])),
                    // 100 degrees about y, negated: dot < 0 with the key before.
                    k(25, [13, -7, 0], Quat([-10531, 0, -12551, 0])),
                    k(41, [0, 100, 0], Quat([0, 0, 0, 16384])),
                ],
            },
            Track {
                part: 2,
                keys: vec![
                    k(0, [256, 0, -256], Quat([11585, 0, 0, 11585])),
                    k(11, [-256, 3, 255], Quat([15137, 6270, 0, 0])),
                    k(29, [1, 1, 1], Quat([8192, 8192, 8192, 8192])),
                    k(47, [256, 0, -256], Quat([11585, 0, 0, 11585])),
                ],
            },
        ],
    )
    .unwrap()
}

/// The hash of the clip's poses at ticks 0 to 96 (two loops) from the posed rest of [`pose`],
/// then of each tick's pose blended at w 77 with tick 0's.
const CLIP_POSES_HASH: u64 = 0xd1aa_d34b_0a23_3d09;

#[test]
fn clip_poses_match_the_fixed_vectors() {
    let model = model();
    let rest = pose(&model);
    let clip = three_part_clip(&model);
    let mut h = Fnv1a::default();
    let first = sample(&model, &rest, &clip, 0);
    for tick in 0..=96 {
        let p = sample(&model, &rest, &clip, tick);
        write_pose(&mut h, &p);
        write_pose(&mut h, &blend(&first, &p, 77));
    }
    println!("clip hash {:#018x}", h.finish());
    assert_eq!(h.finish(), CLIP_POSES_HASH);
}

/// Plan 0163 Phase 1: a 28-part articulated model raycasts deterministically with per-part AABB
/// culling across 1024 seeded rays, hitting every part region and matching a committed hash.
const TWENTY_EIGHT_PART_HITS_HASH: u64 = 0x48a1_2468_716e_12b8;

#[test]
fn twenty_eight_part_raycast_matches_the_fixed_vectors() {
    let mut parts = Vec::with_capacity(28);
    for i in 0..28u8 {
        let parent = match i {
            0 => None,
            1..=3 => Some(i - 1),
            _ => Some(i % 4),
        };
        let detail = [1, 2, 4][usize::from(i) % 3];
        parts.push(Part {
            volume: holed([4, 4, 4], u32::from(i)),
            parent,
            pivot: [2 * 256, 2 * 256, 2 * 256],
            detail,
            coarse: 1,
        });
    }
    let model = Arc::new(Model::new(parts).unwrap());
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([300 * 256 + 19, -45 * 256 + 7, 120 * 256 + 103]);
    pose.root_q = Quat([15137, 0, 0, 6270]);
    for (i, pp) in pose.parts.iter_mut().enumerate().skip(1) {
        let ring = (i as i32) - 1;
        pp.t = [
            ((ring % 5) - 2) * 3 * 256,
            (((ring / 5) % 5) - 2) * 3 * 256,
            (ring / 9) * 3 * 256,
        ];
        pp.q = Quat([14189, (i as i16) * 197, -(i as i16) * 131, 4096]).normalized();
    }
    let root = pose.root.0;
    let mut set = EntitySet::new();
    set.insert(model, pose).unwrap();
    let mut rng = Rng(0x0163_0028);
    let mut h = Fnv1a::default();
    let mut hit_parts = [0u32; 28];
    for _ in 0..1024 {
        let o = root.map(|c| c + rng.within(24 * 256));
        let aim = root.map(|c| c + rng.within(10 * 256));
        let dir = [0, 1, 2].map(|k| aim[k] - o[k]);
        let hit = set.raycast(Fixed3(o), dir, 512);
        if let Some(e) = hit {
            hit_parts[usize::from(e.part)] += 1;
            assert_near_the_voxel(&set, Fixed3(o), dir, e);
        }
        write_hit(&mut h, hit);
    }
    let distinct = hit_parts.iter().filter(|&&n| n > 0).count();
    println!(
        "28-part distinct hit parts {distinct}, hash {:#018x}",
        h.finish()
    );
    assert!(
        distinct >= 16,
        "expected >= 16 distinct parts hit, got {distinct}"
    );
    assert_eq!(h.finish(), TWENTY_EIGHT_PART_HITS_HASH);
}

/// Plan 0163 Phase 1: a socketed child entity (and depth-2 grandchild) follows a rotating parent
/// limb in `EntitySet::raycast` with pinned cross-platform vector hashes.
const SOCKET_FOLLOW_HASH: u64 = 0x737d_13e1_aeac_34ff;

#[test]
fn socketed_child_follows_rotating_parent_limb_deterministically() {
    // Parent: torso (part 0) + rotating arm (part 1, pivot at shoulder).
    let parent_model = Arc::new(
        Model::new(vec![
            Part {
                volume: holed([6, 6, 8], 10),
                parent: None,
                pivot: [3 * 256, 3 * 256, 4 * 256],
                detail: 1,
                coarse: 1,
            },
            Part {
                volume: holed([8, 2, 2], 11),
                parent: Some(0),
                pivot: [0, 256, 256],
                detail: 1,
                coarse: 1,
            },
        ])
        .unwrap(),
    );
    // Child weapon socketed at the arm tip (+8 along parent arm's +x).
    let child_model = Arc::new(
        Model::new(vec![Part {
            volume: holed([4, 4, 4], 12),
            parent: None,
            pivot: [2 * 256, 2 * 256, 2 * 256],
            detail: 1,
            coarse: 1,
        }])
        .unwrap(),
    );
    // Grandchild charm socketed onto the child weapon (+3 along child +z).
    let charm_model = Arc::new(
        Model::new(vec![Part {
            volume: holed([4, 4, 4], 13),
            parent: None,
            pivot: [2 * 256, 2 * 256, 2 * 256],
            detail: 2,
            coarse: 1,
        }])
        .unwrap(),
    );

    let mut parent_pose = Pose::rest(&parent_model);
    parent_pose.root = Fixed3([100 * 256, 50 * 256, 40 * 256]);
    parent_pose.parts[1].t = [3 * 256, 0, 2 * 256];

    let mut set = EntitySet::new();
    let parent = set
        .insert(parent_model.clone(), parent_pose.clone())
        .unwrap();
    let child = set
        .insert(child_model.clone(), Pose::rest(&child_model))
        .unwrap();
    let charm = set
        .insert(charm_model.clone(), Pose::rest(&charm_model))
        .unwrap();

    set.set_socket(
        child,
        Some(Socket {
            parent,
            part: 1,
            local: PartPose {
                t: [10 * 256, 0, 0],
                q: Quat([15137, 0, 6270, 0]).normalized(),
                s: [SCALE_ONE; 3],
            },
        }),
    )
    .unwrap();
    set.set_socket(
        charm,
        Some(Socket {
            parent: child,
            part: 0,
            local: PartPose {
                t: [0, 0, 3 * 256],
                q: Quat([15826, 4240, 0, 0]).normalized(),
                s: [SCALE_ONE; 3],
            },
        }),
    )
    .unwrap();

    // Rotate the parent limb through four distinct poses (0, 45, 90, 180 degrees about z).
    let limb_turns = [
        Quat::IDENTITY,
        Quat([15137, 0, 0, 6270]),
        Quat([11585, 0, 0, 11585]),
        Quat([0, 0, 0, 16384]),
    ];
    let mut rng = Rng(0x0163_50C4);
    let mut h = Fnv1a::default();
    let mut child_hits = 0usize;
    let mut charm_hits = 0usize;
    for (step, &turn) in limb_turns.iter().enumerate() {
        parent_pose.parts[1].q = turn;
        set.set_pose(parent, parent_pose.clone()).unwrap();
        let (_, cp) = set.get(child).unwrap();
        let (_, gp) = set.get(charm).unwrap();
        write_pose(&mut h, cp);
        write_pose(&mut h, gp);

        // Direct ray from below toward the child's socketed root confirms exact following after
        // each limb turn (the arm sits in the xy plane; the charm sits above at +z).
        let child_root = cp.root.0;
        let probe_o = Fixed3([child_root[0], child_root[1], child_root[2] - 12 * 256]);
        let direct = set.raycast(probe_o, [0, 0, 256], 32 * 256);
        assert_eq!(
            direct.map(|e| e.entity),
            Some(child),
            "step {step}: direct ray should hit socketed child at {child_root:?}"
        );
        write_hit(&mut h, direct);

        // Seeded rays aimed across parent, child and grandchild.
        for _ in 0..128 {
            let target = match rng.next() % 3 {
                0 => parent_pose.root.0,
                1 => child_root,
                _ => gp.root.0,
            };
            let o = target.map(|c| c + rng.within(18 * 256));
            let aim = target.map(|c| c + rng.within(3 * 256));
            let dir = [0, 1, 2].map(|k| aim[k] - o[k]);
            let hit = set.raycast(Fixed3(o), dir, 512);
            if let Some(e) = hit {
                if e.entity == child {
                    child_hits += 1;
                } else if e.entity == charm {
                    charm_hits += 1;
                }
                assert_near_the_voxel(&set, Fixed3(o), dir, e);
            }
            write_hit(&mut h, hit);
        }
    }
    println!(
        "socket follow: child_hits {child_hits}, charm_hits {charm_hits}, hash {:#018x}",
        h.finish()
    );
    assert!(child_hits >= 40, "child hits {child_hits}");
    assert!(charm_hits >= 20, "charm hits {charm_hits}");
    assert_eq!(h.finish(), SOCKET_FOLLOW_HASH);
}

fn write_scaled_pose(h: &mut Fnv1a, p: &Pose) {
    write_pose(h, p);
    for pp in &p.parts {
        for c in pp.s {
            h.write(&c.to_le_bytes());
        }
    }
}

/// Plan 0082 Phase 1: pinned cross-platform raycast vector across non-uniformly scaled fine,
/// coarse, child and socketed parts.
const SCALED_ENTITY_HITS_HASH: u64 = 0x561d_05c0_35cf_8309;

#[test]
fn scaled_entity_hits_match_the_fixed_vectors() {
    let parent_model = Arc::new(
        Model::new(vec![
            Part {
                volume: holed([8, 12, 6], 20),
                parent: None,
                pivot: [4 * 256, 6 * 256, 3 * 256],
                detail: 1,
                coarse: 1,
            },
            Part {
                volume: holed([8, 8, 8], 21),
                parent: Some(0),
                pivot: [4 * 256, 0, 4 * 256],
                detail: 2,
                coarse: 1,
            },
            Part {
                volume: holed([4, 4, 4], 22),
                parent: Some(0),
                pivot: [2 * 256, 2 * 256, 2 * 256],
                detail: 1,
                coarse: 2,
            },
        ])
        .unwrap(),
    );
    let child_model = Arc::new(
        Model::new(vec![Part {
            volume: holed([4, 4, 4], 23),
            parent: None,
            pivot: [2 * 256, 2 * 256, 2 * 256],
            detail: 2,
            coarse: 1,
        }])
        .unwrap(),
    );
    let mut p = Pose::rest(&parent_model);
    p.root = Fixed3([800 * 256 + 17, -15 * 256 + 9, 410 * 256 + 113]);
    p.root_q = Quat([15137, 0, 0, 6270]) * Quat([15826, 4240, 0, 0]);
    p.parts[0].s = [384, 160, 512];
    p.parts[1] = PartPose {
        t: [0, 6 * 256, 0],
        q: Quat([14189, 0, 8192, 0]),
        s: [192, 768, 128],
    };
    p.parts[2] = PartPose {
        t: [4 * 256, -3 * 256, 2 * 256],
        q: Quat([11585, 0, 0, 11585]),
        s: [128, 384, 64],
    };
    let root = p.root.0;
    let mut set = EntitySet::new();
    let parent = set.insert(parent_model, p).unwrap();
    let child = set
        .insert(child_model.clone(), Pose::rest(&child_model))
        .unwrap();
    set.set_socket(
        child,
        Some(Socket {
            parent,
            part: 0,
            local: PartPose {
                t: [-4 * 256, 5 * 256, 3 * 256],
                q: Quat([14189, 8192, 0, 0]),
                s: [SCALE_ONE; 3],
            },
        }),
    )
    .unwrap();

    let mut rng = Rng(0x0082_0001);
    let mut h = Fnv1a::default();
    let mut parent_parts = [0u32; 3];
    let mut child_hits = 0u32;
    for _ in 0..1024 {
        let o = root.map(|c| c + rng.within(28 * 256));
        let aim = root.map(|c| c + rng.within(10 * 256));
        let dir = [0, 1, 2].map(|k| aim[k] - o[k]);
        let hit = set.raycast(Fixed3(o), dir, 512);
        if let Some(e) = hit {
            if e.entity == parent {
                parent_parts[usize::from(e.part)] += 1;
            } else {
                child_hits += 1;
            }
            let (m, pose) = set.get(e.entity).unwrap();
            let part = &m.parts()[usize::from(e.part)];
            let s = pose.parts[usize::from(e.part)].s;
            let center = pose
                .part_point(
                    m,
                    usize::from(e.part),
                    e.voxel.map(|c| i32::from(c) * 256 + 128),
                )
                .unwrap();
            let at = [0, 1, 2].map(|k| o[k] as f64 + dir[k] as f64 * e.t as f64 / 256.0);
            let dist = (0..3)
                .map(|k| (at[k] - center.0[k] as f64).powi(2))
                .sum::<f64>()
                .sqrt();
            let half_diag = (0..3)
                .map(|k| {
                    let ext = 128.0 * f64::from(part.coarse) * f64::from(s[k])
                        / (256.0 * f64::from(part.detail));
                    ext * ext
                })
                .sum::<f64>()
                .sqrt();
            let len = dir.iter().map(|&d| (d as f64).powi(2)).sum::<f64>().sqrt();
            assert!(
                dist <= half_diag + 4.0 + len / 256.0,
                "{e:?}: dist {dist} > half_diag {half_diag}"
            );
        }
        write_hit(&mut h, hit);
    }
    println!(
        "scaled hits parts {parent_parts:?} child {child_hits} hash {:#018x}",
        h.finish()
    );
    assert!(
        parent_parts.iter().all(|&n| n > 0),
        "every parent part hit: {parent_parts:?}"
    );
    assert!(child_hits > 0, "socketed child hit: {child_hits}");
    assert_eq!(h.finish(), SCALED_ENTITY_HITS_HASH);
}

/// Plan 0082 Phase 1: pinned cross-platform clip-sampling and pose-blending vector with
/// non-uniform per-axis scale keys across `[SCALE_MIN, SCALE_MAX]`.
const SCALED_CLIP_POSES_HASH: u64 = 0xaef9_91fa_9e7f_adb9;

#[test]
fn scaled_clip_poses_match_the_fixed_vectors() {
    let model = model();
    let rest = pose(&model);
    let k = |tick, t, q, s| Key { tick, t, q, s };
    let clip = Clip::new(
        &model,
        48,
        true,
        vec![
            Track {
                part: 0,
                keys: vec![
                    k(0, [0, 0, 0], Quat::IDENTITY, [320, 320, 160]),
                    k(
                        17,
                        [-100, 50, 12],
                        Quat([15826, 4240, 0, 0]),
                        [192, 192, 416],
                    ),
                    k(33, [0, 0, 0], Quat::IDENTITY, [SCALE_MAX, SCALE_MIN, 300]),
                    k(48, [0, 0, 0], Quat::IDENTITY, [320, 320, 160]),
                ],
            },
            Track {
                part: 1,
                keys: vec![
                    k(5, [0, 0, 0], Quat([14189, 0, 8192, 0]), [256, 256, 256]),
                    k(
                        29,
                        [13, -7, 0],
                        Quat([-10531, 0, -12551, 0]),
                        [128, 512, 384],
                    ),
                ],
            },
        ],
    )
    .unwrap();
    let mut h = Fnv1a::default();
    let first = sample(&model, &rest, &clip, 0);
    for tick in 0..=96 {
        let p = sample(&model, &rest, &clip, tick);
        write_scaled_pose(&mut h, &p);
        write_scaled_pose(&mut h, &blend(&first, &p, 91));
    }
    println!("scaled clip hash {:#018x}", h.finish());
    assert_eq!(h.finish(), SCALED_CLIP_POSES_HASH);
}

/// Plan 0085 Phase 1: pinned cross-platform raycast vector across variants combining hidden
/// parts, swapped alternate volumes of different dimensions/pivots, and material remaps, while
/// verifying base variant `0` leaves `ENTITY_HITS_HASH` bit-identical.
const VARIANT_ENTITY_HITS_HASH: u64 = 0x6273_31d9_e6be_651a;

#[test]
fn variant_entity_hits_match_the_fixed_vectors() {
    let base = model();
    let base_id = base.id();
    // Alternate for part 1: wider 10x6x10 volume with shifted pivot.
    let alt_head = Alternate {
        volume: holed([10, 6, 10], 77),
        pivot: [5 * 256, 256, 5 * 256],
    };
    let mut damaged = Variant {
        hidden: 1 << 2, // hide part 2
        ..Variant::default()
    };
    damaged.volume[1] = 1; // swap part 1 to alt_head
    damaged.remap = vec![(1, 11), (3, 13)];

    let charred = Variant {
        remap: vec![(1, 21), (2, 22), (4, 24)],
        ..Variant::default()
    };

    let with_vars = Arc::new(
        base.clone()
            .with_variants(vec![alt_head], vec![damaged, charred])
            .unwrap(),
    );
    assert_eq!(base.with_variants(vec![], vec![]).unwrap().id(), base_id);

    let p = pose(&with_vars);
    let root = p.root.0;
    let mut set = EntitySet::new();
    let id = set.insert(with_vars, p).unwrap();

    // Base variant 0 on a model with variants must still produce the exact committed base hash!
    let mut rng0 = Rng(0x0062_0006);
    let mut h0 = Fnv1a::default();
    for _ in 0..1024 {
        let o = root.map(|c| c + rng0.within(24 * 256));
        let aim = root.map(|c| c + rng0.within(8 * 256));
        let dir = [0, 1, 2].map(|k| aim[k] - o[k]);
        write_hit(&mut h0, set.raycast(Fixed3(o), dir, 512));
    }
    assert_eq!(
        h0.finish(),
        ENTITY_HITS_HASH,
        "variant 0 must stay bit-identical to base model"
    );

    // Variant 1 (hidden part 2, swapped part 1, remaps 1->11, 3->13) + Variant 2 (remaps).
    let mut rng = Rng(0x0085_0001);
    let mut h = Fnv1a::default();
    let mut v1_parts = [0u32; 3];
    let mut v1_remapped = 0u32;
    let mut v2_remapped = 0u32;
    for variant in [1u8, 2u8] {
        set.set_variant(id, variant).unwrap();
        for _ in 0..512 {
            let o = root.map(|c| c + rng.within(24 * 256));
            let aim = root.map(|c| c + rng.within(8 * 256));
            let dir = [0, 1, 2].map(|k| aim[k] - o[k]);
            let hit = set.raycast(Fixed3(o), dir, 512);
            if let Some(e) = hit {
                if variant == 1 {
                    v1_parts[usize::from(e.part)] += 1;
                    assert_ne!(e.part, 2, "part 2 is hidden in variant 1");
                    assert_ne!(e.material, 1, "material 1 is remapped in variant 1");
                    assert_ne!(e.material, 3, "material 3 is remapped in variant 1");
                    if e.material == 11 || e.material == 13 {
                        v1_remapped += 1;
                    }
                } else {
                    if matches!(e.material, 21 | 22 | 24) {
                        v2_remapped += 1;
                    }
                }
            }
            write_hit(&mut h, hit);
        }
    }
    println!(
        "variant hits v1_parts {v1_parts:?} v1_remapped {v1_remapped} v2_remapped {v2_remapped} hash {:#018x}",
        h.finish()
    );
    assert!(v1_parts[0] > 0 && v1_parts[1] > 0 && v1_parts[2] == 0);
    assert!(v1_remapped > 0 && v2_remapped > 0);
    assert_eq!(h.finish(), VARIANT_ENTITY_HITS_HASH);
}

/// Plan 0192 Phase 1: pinned cross-platform `Prefab::id()` vectors for `bake_pose` on a tilted,
/// non-uniformly scaled 4-part model (`detail` 1, 2, 4 + `coarse` 2) under a variant combining
/// a hidden part, a swapped alternate volume with shifted pivot, and material remaps.
const VARIANT_BAKE_HALF_ID: u64 = 0xede2_b5e7_79a2_01d5;
const VARIANT_BAKE_ANY_ID: u64 = 0xdb6b_03c0_dcc3_646e;

#[test]
fn tilted_multipart_variant_bake_matches_the_fixed_vectors() {
    let base = Model::new(vec![
        Part {
            volume: holed([8, 10, 6], 30),
            parent: None,
            pivot: [4 * 256, 5 * 256, 3 * 256],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: holed([8, 8, 8], 31),
            parent: Some(0),
            pivot: [4 * 256, 0, 4 * 256],
            detail: 2,
            coarse: 1,
        },
        Part {
            volume: holed([16, 4, 4], 32),
            parent: Some(0),
            pivot: [0, 2 * 256, 2 * 256],
            detail: 4,
            coarse: 1,
        },
        Part {
            volume: holed([4, 4, 3], 33),
            parent: Some(1),
            pivot: [2 * 256, 2 * 256, 256],
            detail: 1,
            coarse: 2,
        },
    ])
    .unwrap();

    let alt_head = Alternate {
        volume: holed([10, 6, 10], 88),
        pivot: [5 * 256, 256, 5 * 256],
    };
    let mut recipe = Variant {
        hidden: 1 << 2,
        ..Variant::default()
    };
    recipe.volume[1] = 1;
    recipe.remap = vec![(1, 11), (3, 13)];

    let model = base.with_variants(vec![alt_head], vec![recipe]).unwrap();
    let mut p = Pose::rest(&model);
    p.root = Fixed3([100 * 256 + 37, -20 * 256 + 3, 51 * 256 + 201]);
    p.root_q = Quat([15137, 0, 0, 6270]) * Quat([15826, 4240, 0, 0]);
    p.parts[0].s = [320, 224, 288];
    p.parts[1] = PartPose {
        t: [0, 6 * 256, 0],
        q: Quat([14189, 0, 8192, 0]),
        s: [256, 384, 192],
    };
    p.parts[2] = PartPose {
        t: [4 * 256 + 77, 3 * 256, -100],
        q: Quat([11585, 0, 0, 11585]),
        s: [SCALE_ONE; 3],
    };
    p.parts[3] = PartPose {
        t: [-3 * 256, 4 * 256, 2 * 256],
        q: Quat([15826, 0, 4240, 0]),
        s: [192, 256, 320],
    };

    let half = bake_pose(&model, &p, 1, Coverage::Half).unwrap();
    let any = bake_pose(&model, &p, 1, Coverage::Any).unwrap();
    println!(
        "bake half: origin {:?} size {:?} written {} id {:#018x}; any: origin {:?} size {:?} written {} id {:#018x}",
        half.origin,
        half.prefab.size(),
        half.prefab.written_count(),
        half.prefab.id(),
        any.origin,
        any.prefab.size(),
        any.prefab.written_count(),
        any.prefab.id(),
    );
    assert!(
        any.prefab.written_count() > half.prefab.written_count(),
        "Coverage::Any keeps partial boundary sub-voxels beyond Coverage::Half"
    );
    // Verify remapped materials 1->11 and 3->13 were applied throughout.
    half.prefab.for_each_written(|_, m| {
        assert!(!matches!(m, 1 | 3), "unremapped material {m}");
    });
    assert_eq!(half.prefab.id(), VARIANT_BAKE_HALF_ID);
    assert_eq!(any.prefab.id(), VARIANT_BAKE_ANY_ID);
}
