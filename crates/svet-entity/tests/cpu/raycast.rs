//! The entity ray query on hand-checked poses, and against a float reference on a tilted part.

use std::sync::Arc;

use svet_entity::{
    Alternate, EntityId, EntitySet, MAX_ALTERNATES, MAX_PARTS, MAX_VARIANTS, Model, ModelError,
    Part, PartPose, Pose, PoseError, Quat, SCALE_MAX, SCALE_MIN, SCALE_ONE, Socket, Variant,
};
use svet_world::{Face, Fixed3, MaterialId, Prefab};

const STONE: MaterialId = 3;
/// A half turn about y, `w, x, y, z` in Q14.
const Y180: Quat = Quat([0, 0, 16384, 0]);

fn solid(edge: u32) -> Arc<Prefab> {
    let n = (edge * edge * edge) as usize;
    Arc::new(Prefab::new([edge; 3], vec![STONE; n], None))
}

/// A part of a solid cube of `edge` model voxels, its pivot at the centre.
fn cube_part(edge: u32, detail: u8, parent: Option<u8>) -> Part {
    Part {
        volume: solid(edge),
        parent,
        pivot: [edge as i32 * 128; 3],
        detail,
        coarse: 1,
    }
}

/// `model` placed with its root (the pivot of a root part) at voxel (104, 54, 104), so an
/// 8-world-voxel cube about it has its minimum corner at (100, 50, 100).
fn placed(model: Model, part_q: Quat) -> (EntitySet, Arc<Model>) {
    let model = Arc::new(model);
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([104 * 256, 54 * 256, 104 * 256]);
    pose.parts[0].q = part_q;
    let mut set = EntitySet::new();
    set.insert(model.clone(), pose).unwrap();
    (set, model)
}

/// (90.5, 54.25, 104.25) in 1/256 voxel.
const ORIGIN: Fixed3 = Fixed3([90 * 256 + 128, 54 * 256 + 64, 104 * 256 + 64]);
const PLUS_X: [i64; 3] = [256, 0, 0];
/// 9.5 voxels.
const NINE_AND_A_HALF: i64 = 9 * 256 + 128;

#[test]
fn a_ray_names_the_part_voxel_and_face() {
    let (set, _) = placed(
        Model::new(vec![cube_part(8, 1, None)]).unwrap(),
        Quat::IDENTITY,
    );
    let hit = set.raycast(ORIGIN, PLUS_X, 64 * 256).unwrap();
    assert_eq!(hit.part, 0);
    assert_eq!(hit.voxel, [0, 4, 4]);
    assert_eq!(hit.face, Some(Face::NegX));
    assert_eq!(hit.material, STONE);
    assert_eq!(hit.t, NINE_AND_A_HALF);
}

#[test]
fn a_half_turn_maps_the_hit_to_the_far_voxel() {
    let (set, _) = placed(Model::new(vec![cube_part(8, 1, None)]).unwrap(), Y180);
    let hit = set.raycast(ORIGIN, PLUS_X, 64 * 256).unwrap();
    assert_eq!(hit.part, 0);
    assert_eq!(hit.voxel, [7, 4, 3]);
    assert_eq!(hit.face, Some(Face::PosX));
    assert_eq!(hit.material, STONE);
    assert_eq!(hit.t, NINE_AND_A_HALF);
}

#[test]
fn detail_two_halves_the_voxel() {
    let (set, _) = placed(
        Model::new(vec![cube_part(16, 2, None)]).unwrap(),
        Quat::IDENTITY,
    );
    let hit = set.raycast(ORIGIN, PLUS_X, 64 * 256).unwrap();
    assert_eq!(hit.voxel, [0, 8, 8]);
    assert_eq!(hit.face, Some(Face::NegX));
    assert_eq!(hit.t, NINE_AND_A_HALF);
}

#[test]
fn a_child_follows_its_parent() {
    let model = Model::new(vec![cube_part(8, 1, None), cube_part(4, 1, Some(0))]).unwrap();
    let child_pivot = model.parts()[1].pivot;
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([104 * 256, 54 * 256, 104 * 256]);
    // The child's pivot 8 voxels along +x from the parent's.
    pose.parts[1] = PartPose {
        t: [8 * 256, 0, 0],
        q: Quat::IDENTITY,
        ..PartPose::default()
    };
    let parent_pivot = pose.part_point(&model, 0, model.parts()[0].pivot).unwrap();
    assert_eq!(parent_pivot, pose.root);
    assert_eq!(
        pose.part_point(&model, 1, child_pivot).unwrap(),
        Fixed3([112 * 256, 54 * 256, 104 * 256])
    );
    pose.parts[0].q = Y180;
    assert_eq!(
        pose.part_point(&model, 0, model.parts()[0].pivot).unwrap(),
        parent_pivot
    );
    assert_eq!(
        pose.part_point(&model, 1, child_pivot).unwrap(),
        Fixed3([96 * 256, 54 * 256, 104 * 256])
    );
    // A point one voxel along the child's +x lands one voxel along world -x.
    let ahead = [child_pivot[0] + 256, child_pivot[1], child_pivot[2]];
    assert_eq!(
        pose.part_point(&model, 1, ahead).unwrap(),
        Fixed3([95 * 256, 54 * 256, 104 * 256])
    );
}

/// SplitMix64: the seeded stream the ray tests draw from.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in `[-1, 1)`.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }
}

/// The parameter where the ray `o + d * t / 256` (1/256 voxel) enters the box `[0, 8)^3` in the
/// space of a cube turned `angle` about z through its centre at `c`, by slabs in `f64`.
fn float_entry(o: [f64; 3], d: [f64; 3], c: [f64; 3], angle: f64) -> Option<f64> {
    let (s, co) = angle.sin_cos();
    // R^T v for R a turn about z.
    let back = |v: [f64; 3]| [co * v[0] + s * v[1], -s * v[0] + co * v[1], v[2]];
    let rel = back([0, 1, 2].map(|k| (o[k] - c[k]) / 256.0));
    let lo = rel.map(|x| x + 4.0);
    // Voxels per unit of t: the world point is (o + d * t / 256) / 256.
    let ld = back(d.map(|x| x / 65536.0));
    let (mut enter, mut exit) = (0.0f64, f64::INFINITY);
    for k in 0..3 {
        if ld[k] == 0.0 {
            if !(0.0..8.0).contains(&lo[k]) {
                return None;
            }
            continue;
        }
        let a = (0.0 - lo[k]) / ld[k];
        let b = (8.0 - lo[k]) / ld[k];
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    (enter < exit).then_some(enter)
}

#[test]
fn a_tilted_part_agrees_with_the_float_reference() {
    // 45 degrees about z: cos and sin of 22.5 degrees in Q14.
    let q = Quat([15137, 0, 0, 6270]);
    let (set, _) = placed(Model::new(vec![cube_part(8, 1, None)]).unwrap(), q);
    let center = [104.0 * 256.0, 54.0 * 256.0, 104.0 * 256.0];
    let max_t = 64 * 256;
    let mut rng = Rng(0x0062_0005);
    let (mut both, mut disagree, mut worst) = (0, 0, 0.0f64);
    for _ in 0..256 {
        // From a shell 16 to 24 voxels out, toward a point within 6 voxels of the centre.
        let mut dir = [rng.unit(), rng.unit(), rng.unit()];
        let len = dir.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
        let r = 16.0 + 8.0 * (rng.unit() + 1.0) / 2.0;
        dir = dir.map(|x| x / len * r);
        let o = [0, 1, 2].map(|k| (center[k] + dir[k] * 256.0).round());
        let aim = [0, 1, 2].map(|k| center[k] + 6.0 * 256.0 * rng.unit());
        let to = [0, 1, 2].map(|k| aim[k] - o[k]);
        let n = to.iter().map(|x| x * x).sum::<f64>().sqrt();
        let d = to.map(|x| (x / n * 256.0).round());
        let origin = Fixed3(o.map(|x| x as i64));
        let di = d.map(|x| x as i64);
        let int = set.raycast(origin, di, max_t);
        let flt =
            float_entry(o, d, center, std::f64::consts::FRAC_PI_4).filter(|&t| t <= max_t as f64);
        match (int, flt) {
            (Some(h), Some(t)) => {
                both += 1;
                // Distance in voxels: t * |d| / 256 / 256.
                let dlen = d.iter().map(|x| x * x).sum::<f64>().sqrt();
                let err = (h.t as f64 - t).abs() * dlen / 256.0 / 256.0;
                worst = worst.max(err);
                assert!(err <= 1.0 / 64.0, "ray {origin:?} {di:?}: {} vs {t}", h.t);
            }
            (None, None) => {}
            _ => disagree += 1,
        }
    }
    println!("hits both {both}, disagree {disagree}, worst {worst:.6} voxel");
    assert!(both >= 64, "too few hits to judge: {both}");
    assert!(disagree <= 2, "{disagree} rays disagree on hit or miss");
}

#[test]
fn a_ray_past_max_t_or_beside_the_box_hits_nothing() {
    let (set, _) = placed(
        Model::new(vec![cube_part(8, 1, None)]).unwrap(),
        Quat::IDENTITY,
    );
    assert!(set.raycast(ORIGIN, PLUS_X, NINE_AND_A_HALF - 1).is_none());
    assert_eq!(
        set.raycast(ORIGIN, PLUS_X, NINE_AND_A_HALF).map(|h| h.t),
        Some(NINE_AND_A_HALF)
    );
    assert!(set.raycast(ORIGIN, PLUS_X, -1).is_none());
    // Half a voxel above the cube's top face at y = 58, and pointing away from it.
    let above = Fixed3([ORIGIN.0[0], 58 * 256 + 128, ORIGIN.0[2]]);
    assert!(set.raycast(above, PLUS_X, 64 * 256).is_none());
    assert!(set.raycast(ORIGIN, [-256, 0, 0], 64 * 256).is_none());
    // An empty set.
    assert!(EntitySet::new().raycast(ORIGIN, PLUS_X, 64 * 256).is_none());
}

#[test]
fn model_new_refuses_a_cycle_a_thirty_third_part_and_an_oversized_volume() {
    assert_eq!(MAX_PARTS, 32);
    assert_eq!(
        Model::new(vec![cube_part(8, 1, Some(0))]),
        Err(ModelError::ParentCycle { part: 0, parent: 0 })
    );
    assert_eq!(
        Model::new(vec![
            cube_part(4, 1, None),
            cube_part(4, 1, Some(2)),
            cube_part(4, 1, Some(1))
        ]),
        Err(ModelError::ParentCycle { part: 1, parent: 2 })
    );
    let thirty_three = (0..33).map(|_| cube_part(2, 1, None)).collect();
    assert_eq!(
        Model::new(thirty_three),
        Err(ModelError::TooManyParts { count: 33 })
    );
    let thirty_two: Vec<Part> = (0..32).map(|_| cube_part(2, 1, None)).collect();
    assert!(Model::new(thirty_two).is_ok());
    let long = Arc::new(Prefab::new([65, 1, 1], vec![STONE; 65], None));
    let part = Part {
        volume: long,
        parent: None,
        pivot: [0; 3],
        detail: 1,
        coarse: 1,
    };
    assert_eq!(
        Model::new(vec![part]),
        Err(ModelError::OversizedVolume {
            part: 0,
            size: [65, 1, 1]
        })
    );
    assert!(Model::new(vec![cube_part(64, 4, None)]).is_ok());
}

/// Plan 0078 Phase 3: `replace` swaps the model and the pose under the same id, and the ray
/// query reads the new model at once (a 4-voxel cube's near face at x 102, not the 8-voxel
/// cube's at 100); an unknown entity and a pose of the wrong part count are refused, the
/// entity unchanged.
#[test]
fn replace_keeps_the_id_and_refuses_what_does_not_fit() {
    use svet_entity::{EntityId, PoseError};

    let (mut set, eight) = placed(
        Model::new(vec![cube_part(8, 1, None)]).unwrap(),
        Quat::IDENTITY,
    );
    let id = set.iter().next().unwrap().0;
    assert_eq!(
        set.raycast(ORIGIN, PLUS_X, 20 * 256).unwrap().t,
        NINE_AND_A_HALF
    );
    let four = Arc::new(Model::new(vec![cube_part(4, 1, None)]).unwrap());
    let pose = set.get(id).unwrap().1.clone();
    set.replace(id, four.clone(), pose.clone()).unwrap();
    assert_eq!(set.len(), 1);
    assert!(Arc::ptr_eq(set.get(id).unwrap().0, &four));
    let hit = set.raycast(ORIGIN, PLUS_X, 20 * 256).unwrap();
    assert_eq!((hit.entity, hit.t), (id, NINE_AND_A_HALF + 2 * 256));

    let ghost = EntityId(id.0 + 1);
    assert_eq!(
        set.replace(ghost, eight.clone(), pose.clone()),
        Err(PoseError::UnknownEntity { entity: ghost })
    );
    let two = Arc::new(Model::new(vec![cube_part(4, 1, None), cube_part(2, 1, Some(0))]).unwrap());
    assert_eq!(
        set.replace(id, two, pose),
        Err(PoseError::PartCount {
            expected: 2,
            got: 1
        })
    );
    assert!(Arc::ptr_eq(set.get(id).unwrap().0, &four), "unchanged");
}

/// Plan 0083 Phase 7b done-when 1: a one-part 2 x 2 x 2 volume of `STONE` at `coarse` 10, its
/// pivot at its corner and its root at the origin, spans 20 world voxels a side: rays along +x
/// hit its -x face at t 5 in the voxel their height names and miss above it, its far corner is
/// the world point (20, 20, 20), its reach is the fine part's radius ten times over, and its id
/// is not the fine part's. `Model::new` refuses a coarse factor of 0 or 17, and one over 1 at a
/// detail over 1.
#[test]
fn a_coarse_part_spans_k_world_voxels_a_voxel() {
    let part = |detail: u8, coarse: u8| Part {
        volume: Arc::new(Prefab::new([2; 3], vec![STONE; 8], None)),
        parent: None,
        pivot: [0; 3],
        detail,
        coarse,
    };
    let model = Arc::new(Model::new(vec![part(1, 10)]).unwrap());
    let mut set = EntitySet::new();
    set.insert(model.clone(), Pose::rest(&model)).unwrap();
    let v = |c: [i64; 3]| Fixed3(c.map(|x| x * 256));

    let hit = set.raycast(v([-5, 5, 5]), PLUS_X, 64 * 256).unwrap();
    assert_eq!(
        (hit.t, hit.voxel, hit.face, hit.material),
        (5 * 256, [0, 0, 0], Some(Face::NegX), STONE)
    );
    let hit = set.raycast(v([-5, 15, 15]), PLUS_X, 64 * 256).unwrap();
    assert_eq!(
        (hit.t, hit.voxel, hit.face),
        (5 * 256, [0, 1, 1], Some(Face::NegX))
    );
    assert!(set.raycast(v([-5, 25, 5]), PLUS_X, 64 * 256).is_none());

    let pose = Pose::rest(&model);
    assert_eq!(pose.part_point(&model, 0, [512; 3]), Some(v([20; 3])));

    let fine = Model::new(vec![part(1, 1)]).unwrap();
    assert_eq!(model.reach(0) - 256, 10 * (fine.reach(0) - 256));
    assert_ne!(model.id(), fine.id());

    for (detail, coarse) in [(1, 0), (1, 17), (2, 2)] {
        assert_eq!(
            Model::new(vec![part(detail, coarse)]),
            Err(ModelError::BadCoarse {
                part: 0,
                coarse,
                detail
            })
        );
    }
}

/// Out-of-domain origins, directions, or entity roots return `None` without `i128` overflow.
#[test]
fn out_of_domain_origins_and_dirs_return_none_without_overflow() {
    let (mut set, model) = placed(
        Model::new(vec![cube_part(8, 1, None)]).unwrap(),
        Quat::IDENTITY,
    );
    let past_origin = i64::from(i32::MAX) * 256 + 1;
    let below_origin = i64::from(i32::MIN) * 256 - 1;
    for origin in [
        Fixed3([i64::MAX, 0, 0]),
        Fixed3([i64::MIN, i64::MAX, i64::MIN]),
        Fixed3([past_origin, 54 * 256, 104 * 256]),
        Fixed3([below_origin, 54 * 256, 104 * 256]),
    ] {
        assert_eq!(set.raycast(origin, PLUS_X, i64::MAX), None, "{origin:?}");
    }
    for dir in [
        [1i64 << 40, 0, 0],
        [-(1i64 << 40), 0, 0],
        [i64::MAX, i64::MIN, 0],
    ] {
        assert_eq!(set.raycast(ORIGIN, dir, i64::MAX), None, "{dir:?}");
    }

    // An entity placed outside the i32 voxel range is skipped cleanly instead of overflowing.
    let mut far_pose = Pose::rest(&model);
    far_pose.root = Fixed3([i64::MAX, 0, 0]);
    set.insert(model, far_pose).unwrap();
    let hit = set.raycast(ORIGIN, PLUS_X, 64 * 256).unwrap();
    assert_eq!(hit.t, NINE_AND_A_HALF);
}

/// Plan 0163 Phase 1: `EntitySet::set_socket` refuses self-loops, cycles and depths > 4 with
/// `PoseError::SocketCycle`, refuses unknown entities and out-of-range parent parts, keeps the set
/// unchanged on refusal, and detaches cleanly on `None`, `remove`, and shrinking `replace`.
#[test]
fn set_socket_enforces_acyclic_depth_bound_and_lifecycle() {
    let one = Arc::new(Model::new(vec![cube_part(4, 1, None)]).unwrap());
    let two = Arc::new(Model::new(vec![cube_part(4, 1, None), cube_part(4, 1, Some(0))]).unwrap());
    let mut set = EntitySet::new();
    let ids: Vec<EntityId> = (0..6)
        .map(|i| {
            let mut p = Pose::rest(&one);
            p.root = Fixed3([i * 20 * 256, 0, 0]);
            set.insert(one.clone(), p).unwrap()
        })
        .collect();
    let [a, b, c, d, e, f] = [ids[0], ids[1], ids[2], ids[3], ids[4], ids[5]];
    let sock = |parent: EntityId, part: u8| Socket {
        parent,
        part,
        local: PartPose {
            t: [4 * 256, 0, 0],
            q: Quat::IDENTITY,
            ..PartPose::default()
        },
    };

    // Self-loop refused.
    assert_eq!(
        set.set_socket(a, Some(sock(a, 0))),
        Err(PoseError::SocketCycle)
    );
    assert_eq!(set.socket(a), None);

    // Unknown entity / parent and out-of-range part refused.
    let ghost = EntityId(99);
    assert_eq!(
        set.set_socket(ghost, Some(sock(a, 0))),
        Err(PoseError::UnknownEntity { entity: ghost })
    );
    assert_eq!(
        set.set_socket(a, Some(sock(ghost, 0))),
        Err(PoseError::UnknownEntity { entity: ghost })
    );
    assert_eq!(
        set.set_socket(b, Some(sock(a, 1))),
        Err(PoseError::PartCount {
            expected: 1,
            got: 2
        })
    );

    // Build a valid depth-4 chain: e -> d -> c -> b -> a.
    set.set_socket(b, Some(sock(a, 0))).unwrap();
    // 2-cycle refused: a -> b.
    assert_eq!(
        set.set_socket(a, Some(sock(b, 0))),
        Err(PoseError::SocketCycle)
    );
    set.set_socket(c, Some(sock(b, 0))).unwrap();
    // 3-cycle refused: a -> c.
    assert_eq!(
        set.set_socket(a, Some(sock(c, 0))),
        Err(PoseError::SocketCycle)
    );
    set.set_socket(d, Some(sock(c, 0))).unwrap();
    set.set_socket(e, Some(sock(d, 0))).unwrap();
    // Depth 5 refused: f -> e.
    assert_eq!(
        set.set_socket(f, Some(sock(e, 0))),
        Err(PoseError::SocketCycle)
    );
    assert_eq!(set.socket(f), None);
    // Moving `a` propagates through all 4 socket hops to `e`.
    let mut pa = Pose::rest(&one);
    pa.root = Fixed3([100 * 256, 0, 0]);
    set.set_pose(a, pa).unwrap();
    assert_eq!(set.get(e).unwrap().1.root, Fixed3([116 * 256, 0, 0]));

    // Grafting a depth-2 subtree onto a depth-2 parent (total depth 5) is refused,
    // while grafting onto a depth-1 parent (total depth 4) succeeds.
    set.set_socket(d, None).unwrap(); // now chains are c -> b -> a (height 2) and e -> d (height 1)
    assert_eq!(set.socket(d), None);
    set.set_socket(f, Some(sock(e, 0))).unwrap(); // f -> e -> d (height 2)
    assert_eq!(
        set.set_socket(d, Some(sock(c, 0))),
        Err(PoseError::SocketCycle),
        "grafting height-2 subtree at depth 2 would reach depth 5"
    );
    set.set_socket(d, Some(sock(b, 0))).unwrap(); // f -> e -> d -> b -> a (depth 4)
    assert_eq!(set.get(f).unwrap().1.root, Fixed3([116 * 256, 0, 0]));

    // Removing a parent detaches its direct child cleanly.
    set.remove(e).unwrap();
    assert_eq!(set.socket(f), None);
    assert_eq!(set.get(f).unwrap().1.root, Fixed3([116 * 256, 0, 0]));

    // Replacing a parent with fewer parts detaches children on removed parts.
    set.replace(a, two.clone(), Pose::rest(&two)).unwrap();
    set.set_socket(b, Some(sock(a, 1))).unwrap();
    assert_eq!(set.socket(b), Some(sock(a, 1)));
    set.replace(a, one.clone(), Pose::rest(&one)).unwrap();
    assert_eq!(set.socket(b), None);
}

/// Plan 0163 Phase 1: per-part world AABBs in `ComposedPose` contain every part voxel and never
/// falsely reject a ray in `EntitySet::raycast`, across 32 rotated parts of mixed detail and
/// coarse grain.
#[test]
fn per_part_aabb_culling_matches_unculled_single_part_raycasts() {
    let mut parts = Vec::with_capacity(32);
    for i in 0..32u8 {
        let detail = [1, 2, 4][usize::from(i) % 3];
        let coarse = if detail == 1 && i % 5 == 0 { 3 } else { 1 };
        let edge = 4 + u32::from(i % 4) * 2;
        parts.push(Part {
            volume: solid(edge),
            parent: (i > 0).then_some(i / 2),
            pivot: [(edge as i32) * 128 + i32::from(i) * 17; 3],
            detail,
            coarse,
        });
    }
    let model = Arc::new(Model::new(parts).unwrap());
    let mut rng = Rng(0x0163_AABB);
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([200 * 256, -40 * 256, 80 * 256]);
    pose.root_q = Quat([15137, 2000, -3000, 5000]).normalized();
    for (i, pp) in pose.parts.iter_mut().enumerate() {
        pp.t = [
            ((i as i32 % 4) - 2) * 5 * 256,
            (((i as i32 / 4) % 4) - 2) * 5 * 256,
            (i as i32 / 16) * 6 * 256,
        ];
        pp.q = Quat([
            (rng.unit() * 16384.0) as i16,
            (rng.unit() * 16384.0) as i16,
            (rng.unit() * 16384.0) as i16,
            (rng.unit() * 16384.0) as i16,
        ])
        .normalized();
    }
    let composed = pose.compose(&model).unwrap();
    assert_eq!(composed.part_aabb(32), None);
    for (k, p) in model.parts().iter().enumerate() {
        let [lo, hi] = composed.part_aabb(k).unwrap();
        let sz = p.volume.size();
        for corner in 0..8 {
            let local = [0, 1, 2].map(|a| {
                if (corner >> a) & 1 == 1 {
                    sz[a] as i32 * 256
                } else {
                    0
                }
            });
            let w = composed.part_point(k, local).unwrap();
            for a in 0..3 {
                assert!(
                    lo.0[a] <= w.0[a] && w.0[a] < hi.0[a],
                    "part {k} corner {corner} axis {a}: {} not in [{}, {})",
                    w.0[a],
                    lo.0[a],
                    hi.0[a]
                );
            }
        }
    }

    // Build both the 32-part entity and 32 standalone 1-part entities at identical world frames.
    let mut multi = EntitySet::new();
    multi.insert(model.clone(), pose.clone()).unwrap();
    let mut singles = EntitySet::new();
    for (k, p) in model.parts().iter().enumerate() {
        let mut sp = p.clone();
        sp.parent = None;
        let sm = Arc::new(Model::new(vec![sp]).unwrap());
        let mut solo = Pose::rest(&sm);
        // Place the single-part entity at the exact composed frame of part k via a chain pose.
        let mut chain = vec![k];
        while let Some(par) = model.parts()[*chain.last().unwrap()].parent {
            chain.push(usize::from(par));
        }
        let mut cur_q = pose.root_q.normalized();
        let mut cur_p = pose.root.0;
        for &idx in chain.iter().rev() {
            let off = cur_q.rotate_vector(pose.parts[idx].t.map(i64::from));
            cur_p = [0, 1, 2].map(|a| cur_p[a] + off[a]);
            cur_q = cur_q * pose.parts[idx].q;
        }
        solo.root = Fixed3(cur_p);
        solo.root_q = cur_q;
        singles.insert(sm, solo).unwrap();
    }

    let mut hit_count = 0usize;
    for _ in 0..512 {
        let o = [0, 1, 2].map(|a| pose.root.0[a] + (rng.unit() * 40.0 * 256.0) as i64);
        let aim = [0, 1, 2].map(|a| pose.root.0[a] + (rng.unit() * 20.0 * 256.0) as i64);
        let dir = [0, 1, 2].map(|a| aim[a] - o[a]);
        let hm = multi.raycast(Fixed3(o), dir, 1024);
        let hs = singles.raycast(Fixed3(o), dir, 1024);
        match (hm, hs) {
            (Some(a), Some(b)) => {
                hit_count += 1;
                assert_eq!(
                    (a.part, a.voxel, a.face, a.t),
                    (b.entity.0 as u8, b.voxel, b.face, b.t)
                );
            }
            (None, None) => {}
            other => panic!("culled vs standalone mismatch: {other:?}"),
        }
    }
    assert!(hit_count >= 128, "expected >= 128 hits, got {hit_count}");
}

/// Plan 0082 Phase 1: exact scaled hit distances and faces on fine (`detail = 2`) and coarse
/// (`coarse = 2`) parts under non-uniform `PartPose::s`.
#[test]
fn scaled_fine_and_coarse_parts_hit_at_exact_distances_and_faces() {
    // Fine part: 16^3 cube at detail 2, pivot at center (8 model voxels -> 4 world voxels half-extent).
    // Scaled by (0.5, 2.0, 0.25) -> world half-extents (2, 8, 1) around root (104, 54, 104):
    // x in [102, 106), y in [46, 62), z in [103, 105).
    let fine = Arc::new(Model::new(vec![cube_part(16, 2, None)]).unwrap());
    let mut pose = Pose::rest(&fine);
    pose.root = Fixed3([104 * 256, 54 * 256, 104 * 256]);
    pose.parts[0].s = [128, 512, 64];
    let mut set = EntitySet::new();
    set.insert(fine.clone(), pose.clone()).unwrap();

    // +X ray from x = 90.5 hits x = 102 at t = 11.5 voxels, voxel x = 0, face NegX.
    let hx = set.raycast(ORIGIN, PLUS_X, 64 * 256).unwrap();
    assert_eq!(hx.t, 11 * 256 + 128);
    assert_eq!(hx.face, Some(Face::NegX));
    assert_eq!(hx.voxel[0], 0);
    // +Y ray from y = 40 hits y = 46 at t = 6 voxels, face NegY.
    let hy = set
        .raycast(
            Fixed3([104 * 256 + 16, 40 * 256, 104 * 256 + 16]),
            [0, 256, 0],
            64 * 256,
        )
        .unwrap();
    assert_eq!(hy.t, 6 * 256);
    assert_eq!(hy.face, Some(Face::NegY));
    assert_eq!(hy.voxel[1], 0);
    // -Z ray from z = 110 hits z = 105 at t = 5 voxels, face PosZ, voxel z = 15.
    let hz = set
        .raycast(
            Fixed3([104 * 256 + 16, 54 * 256 + 16, 110 * 256]),
            [0, 0, -256],
            64 * 256,
        )
        .unwrap();
    assert_eq!(hz.t, 5 * 256);
    assert_eq!(hz.face, Some(Face::PosZ));
    assert_eq!(hz.voxel[2], 15);
    // Ray at z = 105.25 misses the squashed slab.
    assert!(
        set.raycast(
            Fixed3([90 * 256, 54 * 256, 105 * 256 + 64]),
            PLUS_X,
            64 * 256
        )
        .is_none()
    );

    // Coarse part: 4^3 cube at coarse = 2, pivot at corner [0; 3], root at origin.
    // Scaled by (1.5, 0.5, 3.0) = [384, 128, 768]:
    // 1 model voxel = (3, 1, 6) world voxels -> box is [0, 12) x [0, 4) x [0, 24).
    let coarse = Arc::new(
        Model::new(vec![Part {
            volume: solid(4),
            parent: None,
            pivot: [0; 3],
            detail: 1,
            coarse: 2,
        }])
        .unwrap(),
    );
    let mut cpose = Pose::rest(&coarse);
    cpose.parts[0].s = [384, 128, 768];
    let mut cset = EntitySet::new();
    cset.insert(coarse.clone(), cpose.clone()).unwrap();

    // Far corner via part_point: (12, 4, 24).
    assert_eq!(
        cpose.part_point(&coarse, 0, [4 * 256; 3]),
        Some(Fixed3([12 * 256, 4 * 256, 24 * 256]))
    );
    // Ray along -X from x = 20 at (y = 2.5, z = 15.0) hits x = 12 at t = 8,
    // voxel (3, 2, 2) (since y=2.5/1=2, z=15/6=2), face PosX.
    let ch = cset
        .raycast(
            Fixed3([20 * 256, 2 * 256 + 128, 15 * 256]),
            [-256, 0, 0],
            64 * 256,
        )
        .unwrap();
    assert_eq!(
        (ch.t, ch.voxel, ch.face),
        (8 * 256, [3, 2, 2], Some(Face::PosX))
    );
    // Ray along +Z at y = 4.5 misses (top of coarse scaled box is y = 4).
    assert!(
        cset.raycast(
            Fixed3([6 * 256, 4 * 256 + 128, -5 * 256]),
            [0, 0, 256],
            64 * 256
        )
        .is_none()
    );
}

/// Plan 0082 Phase 1 (ADR-0064): a parent part's non-uniform scale moves its child part's pivot
/// and its socketed child entity's root in the parent's frame without scaling or shearing the
/// child's own voxel volume.
#[test]
fn parent_scale_moves_child_pivot_and_socket_without_shearing_child_shape() {
    let model =
        Arc::new(Model::new(vec![cube_part(4, 1, None), cube_part(4, 1, Some(0))]).unwrap());
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([100 * 256, 50 * 256, 20 * 256]);
    // Rotate parent 90 degrees about Z: parent +x -> world +y, parent +y -> world -x, parent +z -> world +z.
    let z90 = Quat([11585, 0, 0, 11585]);
    pose.parts[0].q = z90;
    // Scale parent by (2.0, 0.5, 1.5) in its own frame.
    pose.parts[0].s = [512, 128, 384];
    // Child pivot offset (4, 6, 2) in parent's frame -> scaled (8, 3, 3) -> rotated by z90 -> (-3, 8, 3).
    pose.parts[1].t = [4 * 256, 6 * 256, 2 * 256];
    // Child turned 45 deg about x, kept at SCALE_ONE: must not shear!
    pose.parts[1].q = Quat([15137, 6270, 0, 0]);

    let composed = pose.compose(&model).unwrap();
    let child_pivot = composed.part_point(1, model.parts()[1].pivot).unwrap();
    assert_eq!(
        child_pivot,
        Fixed3([97 * 256, 58 * 256, 23 * 256]),
        "child pivot scaled in parent frame then rotated by parent"
    );

    // Child's own voxel volume stays unscaled and unsheared across all three axes (including the
    // YZ plane where parent [512, 128, 384] would shear under full affine inheritance).
    let axis_vec = |off: [i32; 3]| {
        let p = composed
            .part_point(
                1,
                [
                    model.parts()[1].pivot[0] + off[0],
                    model.parts()[1].pivot[1] + off[1],
                    model.parts()[1].pivot[2] + off[2],
                ],
            )
            .unwrap();
        [
            (p.0[0] - child_pivot.0[0]) as f64 / 256.0,
            (p.0[1] - child_pivot.0[1]) as f64 / 256.0,
            (p.0[2] - child_pivot.0[2]) as f64 / 256.0,
        ]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let vx = axis_vec([2 * 256, 0, 0]);
    let vy = axis_vec([0, 2 * 256, 0]);
    let vz = axis_vec([0, 0, 2 * 256]);
    for (name, v) in [("+x", vx), ("+y", vy), ("+z", vz)] {
        let len = dot(v, v).sqrt();
        assert!(
            (len - 2.0).abs() < 0.01,
            "child {name} edge length {len}, expected 2.0"
        );
    }
    for (pair, a, b) in [("x.y", vx, vy), ("x.z", vx, vz), ("y.z", vy, vz)] {
        let d = dot(a, b);
        assert!(
            d.abs() < 0.01,
            "child axes {pair} must remain mutually orthogonal (dot {d})"
        );
    }

    // Socketed child entity attached to parent part 0 at local.t = (-4, 6, 2):
    // scaled by (2.0, 0.5, 1.5) -> (-8, 3, 3) -> rotated by z90 -> (-3, -8, 3) -> world (97, 42, 23),
    // clear of part 1 at (97, 58, 23), and its own volume stays unscaled (half-extent 2).
    let sock_model = Arc::new(Model::new(vec![cube_part(4, 1, None)]).unwrap());
    let mut set = EntitySet::new();
    let parent_id = set.insert(model.clone(), pose.clone()).unwrap();
    let child_id = set
        .insert(sock_model.clone(), Pose::rest(&sock_model))
        .unwrap();
    set.set_socket(
        child_id,
        Some(Socket {
            parent: parent_id,
            part: 0,
            local: PartPose {
                t: [-4 * 256, 6 * 256, 2 * 256],
                q: Quat::IDENTITY,
                s: [SCALE_ONE; 3],
            },
        }),
    )
    .unwrap();
    let sock_root = set.get(child_id).unwrap().1.root;
    assert_eq!(sock_root, Fixed3([97 * 256, 42 * 256, 23 * 256]));
    // Ray along +Z hitting the socketed child cube at z = 23 - 2 = 21 (unscaled half-extent 2,
    // NOT parent's 1.5x!).
    let hit = set
        .raycast(
            Fixed3([97 * 256 + 16, 42 * 256 + 16, 10 * 256]),
            [0, 0, 256],
            32 * 256,
        )
        .unwrap();
    assert_eq!(hit.entity, child_id);
    assert_eq!(hit.t, 11 * 256);
    assert_eq!(hit.face, Some(Face::NegZ));
}

/// Plan 0082 Phase 1: `Pose::check`, `compose`, `insert`, `set_pose`, `replace` and `set_socket`
/// reject scales outside `SCALE_MIN..=SCALE_MAX` with `PoseError::ScaleOutOfRange`.
#[test]
fn out_of_range_scales_are_rejected_with_scale_out_of_range() {
    let model =
        Arc::new(Model::new(vec![cube_part(4, 1, None), cube_part(4, 1, Some(0))]).unwrap());
    let mut set = EntitySet::new();
    let id = set.insert(model.clone(), Pose::rest(&model)).unwrap();
    let child = set.insert(model.clone(), Pose::rest(&model)).unwrap();

    for bad in [
        [0, SCALE_ONE, SCALE_ONE],
        [SCALE_MIN - 1, SCALE_ONE, SCALE_ONE],
        [SCALE_ONE, SCALE_MAX + 1, SCALE_ONE],
        [SCALE_ONE, SCALE_ONE, u16::MAX],
    ] {
        let mut p = Pose::rest(&model);
        p.parts[1].s = bad;
        let err = PoseError::ScaleOutOfRange {
            part: 1,
            scale: bad,
        };
        assert_eq!(p.check(&model), Err(err));
        assert!(p.compose(&model).is_none());
        assert_eq!(set.insert(model.clone(), p.clone()), Err(err));
        assert_eq!(set.set_pose(id, p.clone()), Err(err));
        assert_eq!(set.replace(id, model.clone(), p), Err(err));
        assert_eq!(
            set.set_socket(
                child,
                Some(Socket {
                    parent: id,
                    part: 0,
                    local: PartPose {
                        t: [0; 3],
                        q: Quat::IDENTITY,
                        s: bad,
                    },
                }),
            ),
            Err(PoseError::ScaleOutOfRange {
                part: 0,
                scale: bad,
            })
        );
    }

    // Boundary scales [SCALE_MIN; 3] and [SCALE_MAX; 3] are accepted.
    for ok in [[SCALE_MIN; 3], [SCALE_MAX; 3]] {
        let mut p = Pose::rest(&model);
        p.parts[0].s = ok;
        assert!(p.check(&model).is_ok());
        set.set_pose(id, p).unwrap();
    }
}

/// Plan 0082 Phase 1: conservative `part_aabb` strictly contains every rotated voxel corner
/// across `[SCALE_MIN, SCALE_MAX]` and `Part.coarse`, and culled raycasts match standalone parts.
#[test]
fn scaled_rotated_part_aabbs_contain_all_corners_and_match_standalone_raycasts() {
    let mut parts = Vec::with_capacity(16);
    for i in 0..16u8 {
        let detail = [1, 2, 4][usize::from(i) % 3];
        let coarse = if detail == 1 && i % 4 == 0 { 3 } else { 1 };
        let edge = 4 + u32::from(i % 4) * 2;
        parts.push(Part {
            volume: solid(edge),
            parent: (i > 0).then_some(i / 2),
            pivot: [(edge as i32) * 128 + i32::from(i) * 19; 3],
            detail,
            coarse,
        });
    }
    let model = Arc::new(Model::new(parts).unwrap());
    let mut rng = Rng(0x0082_AABB);
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([150 * 256, -30 * 256, 60 * 256]);
    pose.root_q = Quat([15137, 2500, -3500, 4500]).normalized();
    let scales: [[u16; 3]; 8] = [
        [SCALE_MIN, SCALE_MIN, SCALE_MIN],
        [SCALE_MAX, SCALE_MAX, SCALE_MAX],
        [SCALE_MIN, SCALE_MAX, SCALE_ONE],
        [SCALE_MAX, SCALE_MIN, 512],
        [128, 768, 384],
        [96, 900, 64],
        [1024, 256, 128],
        [333, 667, 199],
    ];
    for (i, pp) in pose.parts.iter_mut().enumerate() {
        pp.t = [
            ((i as i32 % 4) - 2) * 4 * 256,
            (((i as i32 / 4) % 4) - 2) * 4 * 256,
            (i as i32 / 8) * 5 * 256,
        ];
        pp.q = Quat([
            (rng.unit() * 16384.0) as i16,
            (rng.unit() * 16384.0) as i16,
            (rng.unit() * 16384.0) as i16,
            (rng.unit() * 16384.0) as i16,
        ])
        .normalized();
        pp.s = scales[i % scales.len()];
    }

    let composed = pose.compose(&model).unwrap();
    for (k, p) in model.parts().iter().enumerate() {
        let [lo, hi] = composed.part_aabb(k).unwrap();
        let sz = p.volume.size();
        for corner in 0..8 {
            let local = [0, 1, 2].map(|a| {
                if (corner >> a) & 1 == 1 {
                    sz[a] as i32 * 256
                } else {
                    0
                }
            });
            let w = composed.part_point(k, local).unwrap();
            for a in 0..3 {
                assert!(
                    lo.0[a] <= w.0[a] && w.0[a] < hi.0[a],
                    "part {k} scale {:?} corner {corner} axis {a}: {} not in [{}, {})",
                    pose.parts[k].s,
                    w.0[a],
                    lo.0[a],
                    hi.0[a]
                );
            }
        }
    }

    // Build equivalent standalone 1-part entities at the exact composed frames and scales.
    let mut multi = EntitySet::new();
    multi.insert(model.clone(), pose.clone()).unwrap();
    let mut singles = EntitySet::new();
    for (k, p) in model.parts().iter().enumerate() {
        let mut sp = p.clone();
        sp.parent = None;
        let sm = Arc::new(Model::new(vec![sp]).unwrap());
        let mut solo = Pose::rest(&sm);
        solo.root = composed.part_point(k, p.pivot).unwrap();
        let mut chain = vec![k];
        while let Some(par) = model.parts()[*chain.last().unwrap()].parent {
            chain.push(usize::from(par));
        }
        let mut cur_q = pose.root_q.normalized();
        for &idx in chain.iter().rev() {
            cur_q = cur_q * pose.parts[idx].q;
        }
        solo.root_q = cur_q;
        solo.parts[0].s = pose.parts[k].s;
        singles.insert(sm, solo).unwrap();
    }

    let mut hits = 0usize;
    for _ in 0..1024 {
        let o = [0, 1, 2].map(|a| pose.root.0[a] + (rng.unit() * 64.0 * 256.0) as i64);
        let aim = [0, 1, 2].map(|a| pose.root.0[a] + (rng.unit() * 24.0 * 256.0) as i64);
        let dir = [0, 1, 2].map(|a| aim[a] - o[a]);
        let hm = multi.raycast(Fixed3(o), dir, 1024);
        let hs = singles.raycast(Fixed3(o), dir, 1024);
        match (hm, hs) {
            (Some(a), Some(b)) => {
                hits += 1;
                assert_eq!(
                    (a.part, a.voxel, a.face, a.t),
                    (b.entity.0 as u8, b.voxel, b.face, b.t)
                );
            }
            (None, None) => {}
            other => panic!("scaled culled vs standalone mismatch: {other:?}"),
        }
    }
    assert!(hits >= 128, "expected >= 128 hits, got {hits}");
}

/// Plan 0082 Phase 1: scaled raycasts at the worst-case `i128` domain corners (`i32::MIN`/`MAX`
/// voxel origins, `dir` just under `2^40`, `coarse = 16`, `detail = 4`, `s = SCALE_MAX` and
/// `SCALE_MIN`, tilted) complete without `i128` overflow.
#[test]
fn scaled_raycast_at_domain_corners_never_overflows_i128() {
    let coarse_model = Arc::new(
        Model::new(vec![Part {
            volume: solid(64),
            parent: None,
            pivot: [32 * 256; 3],
            detail: 1,
            coarse: 16,
        }])
        .unwrap(),
    );
    let fine_model = Arc::new(
        Model::new(vec![Part {
            volume: solid(64),
            parent: None,
            pivot: [32 * 256; 3],
            detail: 4,
            coarse: 1,
        }])
        .unwrap(),
    );
    let tilt = Quat([15137, 4000, -3000, 6270]).normalized();
    let max_dir = (1i64 << 40) - 1;
    let far_pos = i64::from(i32::MAX - 20_000) * 256;
    let far_neg = i64::from(i32::MIN + 20_000) * 256;

    for (model, scale) in [
        (coarse_model.clone(), [SCALE_MAX; 3]),
        (coarse_model, [SCALE_MIN, SCALE_MAX, 512]),
        (fine_model.clone(), [SCALE_MAX; 3]),
        (fine_model, [SCALE_MIN, 768, SCALE_MAX]),
    ] {
        let mut pose = Pose::rest(&model);
        pose.root = Fixed3([far_pos, far_neg, far_pos]);
        pose.root_q = tilt;
        pose.parts[0].s = scale;
        let mut set = EntitySet::new();
        set.insert(model, pose).unwrap();

        // Ray from opposite domain corner across the whole i32 voxel span with near-2^40 dir.
        let origin = Fixed3([far_neg, far_pos, far_neg]);
        let _ = set.raycast(origin, [max_dir, -max_dir, max_dir], i64::MAX);

        // Ray aimed directly at the entity from just outside it with maximum-magnitude dir.
        let near = Fixed3([far_pos - 10_000 * 256, far_neg, far_pos]);
        let hit = set.raycast(near, [max_dir, 0, 0], i64::MAX);
        assert!(
            hit.is_some(),
            "expected hit at domain corner for scale {scale:?}"
        );
    }
}

/// Plan 0085 Phase 1: `Model::with_variants` validation, base variant `0` id preservation, hidden
/// parts across `0..32` (including parts 16..31), alternate volume swaps with larger/smaller
/// dimensions and distinct pivots (updating per-part and entity AABBs), and sorted material remaps
/// in `EntitySet::raycast`.
#[test]
fn variants_hide_swap_different_sizes_and_remap_materials_in_raycast() {
    // 1. Base model with 32 parts: parts 0..32 along +x spaced 10 voxels apart so each is hit
    // independently, including parts >= 16 (testing u32 hidden mask).
    let mut parts = Vec::with_capacity(MAX_PARTS);
    for i in 0..MAX_PARTS {
        parts.push(Part {
            volume: Arc::new(Prefab::new(
                [4, 4, 4],
                vec![if i % 2 == 0 { STONE } else { STONE + 1 }; 64],
                None,
            )),
            parent: if i == 0 { None } else { Some(0) },
            pivot: [2 * 256; 3],
            detail: 1,
            coarse: 1,
        });
    }
    let base_only = Model::new(parts.clone()).unwrap();
    let base_id = base_only.id();
    // Empty variants leave Model::id() bit-identical.
    let empty_var = base_only.clone().with_variants(vec![], vec![]).unwrap();
    assert_eq!(empty_var.id(), base_id);

    // Larger alternate volume (12 x 4 x 4, pivot at [6*256, 2*256, 2*256]) and smaller stump
    // (2 x 2 x 2, pivot at [256, 256, 256]), with distinct materials.
    const ALT_MAT: MaterialId = 9;
    const CHARRED: MaterialId = 12;
    const DULL: MaterialId = 15;
    let wide_alt = Alternate {
        volume: Arc::new(Prefab::new([12, 4, 4], vec![ALT_MAT; 12 * 4 * 4], None)),
        pivot: [6 * 256, 2 * 256, 2 * 256],
    };
    let stump_alt = Alternate {
        volume: Arc::new(Prefab::new([2, 2, 2], vec![STONE; 8], None)),
        pivot: [256, 256, 256],
    };

    let mut v1 = Variant {
        hidden: (1u32 << 1) | (1u32 << 25) | (1u32 << 31),
        ..Variant::default()
    };
    v1.volume[2] = 1; // swap part 2 (4^3) to wide_alt (12x4x4) -> extends outside base AABB!
    v1.volume[3] = 2; // swap part 3 (4^3) to stump_alt (2x2x2) -> shrinks inside base AABB!
    v1.remap = vec![(STONE, CHARRED), (ALT_MAT, DULL)];

    let model = Arc::new(
        base_only
            .with_variants(vec![wide_alt, stump_alt], vec![v1])
            .unwrap(),
    );
    assert_ne!(model.id(), base_id);
    assert_eq!(model.variant_count(), 2);

    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([100 * 256, 50 * 256, 50 * 256]);
    for i in 1..MAX_PARTS {
        pose.parts[i].t = [0, i as i32 * 10 * 256, 0];
    }
    let mut set = EntitySet::new();
    let id = set.insert(model.clone(), pose).unwrap();
    assert_eq!(set.variant(id), Some(0));

    // Helper: cast +X ray into part `k`'s center along Y/Z from x = 80.
    let cast_part = |set: &EntitySet, k: usize| {
        let y = (50 + k as i64 * 10) * 256 + 64;
        set.raycast(Fixed3([80 * 256, y, 50 * 256 + 64]), PLUS_X, 40 * 256)
    };

    // Variant 0 (base): every part 0..32 hits at x = 98 (t = 18 voxels).
    for k in [0, 1, 2, 3, 25, 31] {
        let h = cast_part(&set, k).unwrap();
        assert_eq!((h.part, h.t), (k as u8, 18 * 256), "base part {k}");
    }

    // Switch to variant 1:
    set.set_variant(id, 1).unwrap();
    assert_eq!(set.variant(id), Some(1));

    // Hidden parts (1, 25, 31) vanish from raycast (including high bits >= 16!).
    for k in [1, 25, 31] {
        assert_eq!(cast_part(&set, k), None, "part {k} should be hidden");
    }
    // Part 0 is visible and remapped from STONE -> CHARRED.
    let h0 = cast_part(&set, 0).unwrap();
    assert_eq!((h0.part, h0.t, h0.material), (0, 18 * 256, CHARRED));

    // Part 2 swapped to wide_alt (12x4x4, half-extent 6 -> near face at x = 94, t = 14 voxels!),
    // which is OUTSIDE the base 4^3 part's AABB [98, 102)! Verifies part_aabb_of uses alt size.
    let h2 = cast_part(&set, 2).unwrap();
    assert_eq!((h2.part, h2.t, h2.material), (2, 14 * 256, DULL));
    // Also verify a ray grazing the extended wing of wide_alt (at x = 95) along +Z hits part 2!
    let wing = set
        .raycast(
            Fixed3([95 * 256, 70 * 256 + 64, 40 * 256]),
            [0, 0, 256],
            20 * 256,
        )
        .unwrap();
    assert_eq!((wing.part, wing.material), (2, DULL));

    // Part 3 swapped to stump_alt (2x2x2, half-extent 1 -> near face at x = 99, t = 19 voxels),
    // remapped STONE -> CHARRED.
    let h3 = cast_part(&set, 3).unwrap();
    assert_eq!((h3.part, h3.t, h3.material), (3, 19 * 256, CHARRED));

    // Entity bounds shrank when part 31 (topmost at y = 50 + 310 = 360) was hidden!
    let (_, hi_v1) = set.bounds(id).unwrap();
    assert!(
        hi_v1.0[1] < (50 + 305) * 256,
        "hidden part 31 should leave entity bounds: {hi_v1:?}"
    );

    // Out-of-range variant and unknown entity are refused cleanly without mutating state.
    assert_eq!(
        set.set_variant(id, 2),
        Err(PoseError::UnknownVariant {
            variant: 2,
            count: 2
        })
    );
    assert_eq!(set.variant(id), Some(1));
    assert_eq!(
        set.set_variant(EntityId(99), 0),
        Err(PoseError::UnknownEntity {
            entity: EntityId(99)
        })
    );

    // Switching back to variant 0 restores base hits and bounds.
    set.set_variant(id, 0).unwrap();
    assert_eq!(cast_part(&set, 31).unwrap().part, 31);
    assert_eq!(cast_part(&set, 2).unwrap().t, 18 * 256);
    assert_eq!(cast_part(&set, 0).unwrap().material, STONE);

    // All-hidden variant produces no hits and finite empty bounds at root.
    let single = Arc::new(
        Model::new(vec![cube_part(4, 1, None)])
            .unwrap()
            .with_variants(
                vec![],
                vec![Variant {
                    hidden: 1,
                    ..Variant::default()
                }],
            )
            .unwrap(),
    );
    let mut s2 = EntitySet::new();
    let e2 = s2.insert(single.clone(), Pose::rest(&single)).unwrap();
    s2.set_variant(e2, 1).unwrap();
    assert!(
        s2.raycast(Fixed3([-10 * 256, 0, 0]), PLUS_X, 32 * 256)
            .is_none()
    );
    assert_eq!(s2.bounds(e2), Some((Fixed3([0; 3]), Fixed3([0; 3]))));
}

/// Plan 0085 Phase 1: `Model::with_variants` refuses cap overflows, oversized alternates,
/// out-of-range parts/alternates, unsorted/duplicate remaps, and air remaps.
#[test]
fn model_with_variants_validates_caps_and_recipes() {
    let base = || Model::new(vec![cube_part(4, 1, None), cube_part(4, 1, Some(0))]).unwrap();
    let alt = || Alternate {
        volume: solid(2),
        pivot: [256; 3],
    };

    assert_eq!(
        base().with_variants(vec![alt(); MAX_ALTERNATES + 1], vec![]),
        Err(ModelError::TooManyAlternates {
            count: MAX_ALTERNATES + 1
        })
    );
    assert_eq!(
        base().with_variants(
            vec![Alternate {
                volume: Arc::new(Prefab::new([65, 1, 1], vec![STONE; 65], None)),
                pivot: [0; 3],
            }],
            vec![]
        ),
        Err(ModelError::OversizedAlternate {
            alternate: 0,
            size: [65, 1, 1]
        })
    );
    assert_eq!(
        base().with_variants(vec![], vec![Variant::default(); MAX_VARIANTS]),
        Err(ModelError::TooManyVariants {
            count: MAX_VARIANTS
        })
    );
    // Max allowed (15 non-base variants, 16 alternates) succeeds.
    assert!(
        base()
            .with_variants(
                vec![alt(); MAX_ALTERNATES],
                vec![Variant::default(); MAX_VARIANTS - 1]
            )
            .is_ok()
    );
    assert_eq!(
        base().with_variants(
            vec![],
            vec![Variant {
                hidden: 1 << 2,
                ..Variant::default()
            }]
        ),
        Err(ModelError::VariantUnknownPart {
            variant: 1,
            part: 2
        })
    );
    let mut bad_swap_part = Variant::default();
    bad_swap_part.volume[2] = 1;
    assert_eq!(
        base().with_variants(vec![alt()], vec![bad_swap_part]),
        Err(ModelError::VariantUnknownPart {
            variant: 1,
            part: 2
        })
    );
    let mut bad_swap_alt = Variant::default();
    bad_swap_alt.volume[1] = 2;
    assert_eq!(
        base().with_variants(vec![alt()], vec![bad_swap_alt]),
        Err(ModelError::VariantUnknownAlternate {
            variant: 1,
            part: 1,
            alternate: 2
        })
    );
    assert_eq!(
        base().with_variants(
            vec![],
            vec![Variant {
                remap: vec![(5, 6), (3, 4)],
                ..Variant::default()
            }]
        ),
        Err(ModelError::UnsortedRemap { variant: 1 })
    );
    assert_eq!(
        base().with_variants(
            vec![],
            vec![Variant {
                remap: vec![(3, 4), (3, 5)],
                ..Variant::default()
            }]
        ),
        Err(ModelError::UnsortedRemap { variant: 1 })
    );
    assert_eq!(
        base().with_variants(
            vec![],
            vec![Variant {
                remap: vec![(0, 3)],
                ..Variant::default()
            }]
        ),
        Err(ModelError::AirRemap { variant: 1 })
    );
    assert_eq!(
        base().with_variants(
            vec![],
            vec![Variant {
                remap: vec![(3, 0)],
                ..Variant::default()
            }]
        ),
        Err(ModelError::AirRemap { variant: 1 })
    );
}
