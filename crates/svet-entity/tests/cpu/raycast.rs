//! The entity ray query on hand-checked poses, and against a float reference on a tilted part.

use std::sync::Arc;

use svet_entity::{
    EntityId, EntitySet, MAX_PARTS, Model, ModelError, Part, PartPose, Pose, PoseError, Quat,
    Socket,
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
