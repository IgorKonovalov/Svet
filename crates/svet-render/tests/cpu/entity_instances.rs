//! The instance table on the CPU (Plan 0078 Phase 3): stable runs of slots per entity, a
//! generation per slot, compaction when no run fits, ghost leaves for one write after a
//! removal, and `EntitySet::replace` keeping an entity's slots. No device.

use std::sync::Arc;

use svet_entity::{
    Alternate, EntityId, EntitySet, Model, Part, PartPose, Pose, PoseError, Quat, Socket, Variant,
};
use svet_render::internals::{EntityInstances, VolumePool};
use svet_render::{ModelHandle, settings::BuildSettings};
use svet_world::{Fixed3, Material, MaterialId, MaterialTable, Prefab};

/// A leaf's count word carries this bit when its entity moved, or for a ghost.
const LEAF_MOVED: u32 = 1 << 31;

fn table() -> (MaterialTable, MaterialId, MaterialId) {
    let mut t = MaterialTable::new();
    let a = t.push(Material::named("a"));
    let b = t.push(Material::named("b"));
    (t, a, b)
}

/// A model of `n` root parts, each a one-voxel cube of `m`.
fn parts(n: usize, m: MaterialId) -> Arc<Model> {
    let one = Arc::new(Prefab::new([1; 3], vec![m], None));
    let p = |_| Part {
        volume: one.clone(),
        parent: None,
        pivot: [128; 3],
        detail: 1,
        coarse: 1,
    };
    Arc::new(Model::new((0..n).map(p).collect()).expect("parts"))
}

/// The pool, the set and the instances, with each entity's handle.
struct Rig {
    t: MaterialTable,
    pool: VolumePool,
    set: EntitySet,
    inst: EntityInstances,
    list: Vec<(EntityId, ModelHandle)>,
}

impl Rig {
    fn new() -> Self {
        Self {
            t: table().0,
            pool: VolumePool::new(BuildSettings::DEFAULT_ENTITY_POOL_BYTES),
            set: EntitySet::new(),
            inst: EntityInstances::new(),
            list: Vec::new(),
        }
    }

    /// Places `model` at `x` voxels along x, listed last.
    fn place(&mut self, model: &Arc<Model>, x: i64) -> EntityId {
        let h = self.pool.upload(model, &self.t).expect("room").handle;
        let pose = Pose {
            root: Fixed3([x * 256, 0, 0]),
            ..Pose::rest(model)
        };
        let id = self.set.insert(model.clone(), pose).expect("fits");
        self.list.push((id, h));
        id
    }

    fn remove(&mut self, id: EntityId) {
        self.set.remove(id);
        self.list.retain(|&(e, _)| e != id);
    }

    fn write(&mut self) {
        self.inst.set_entities(&self.pool, &self.set, &self.list);
    }

    fn run(&self, id: EntityId) -> (u16, u16) {
        self.inst.run_of(id).expect("a run")
    }

    /// The generations of `id`'s slots.
    fn generations(&self, id: EntityId) -> Vec<u32> {
        let (first, n) = self.run(id);
        (first..first + n)
            .map(|s| self.inst.generation(usize::from(s)))
            .collect()
    }
}

/// Phase 3 done-when 1: three four-part entities take slots 0..4, 4..8, 8..12; removing the
/// first leaves the others where they were with their generations; the next four-part entity
/// takes 0..4 at generation 1, and a two-part entity after it 12..14.
#[test]
fn an_entity_keeps_its_slots_when_another_is_removed() {
    let mut r = Rig::new();
    let four = parts(4, 1);
    let ids: Vec<_> = (0..3).map(|i| r.place(&four, i * 10)).collect();
    r.write();
    assert_eq!(
        ids.iter().map(|&id| r.run(id)).collect::<Vec<_>>(),
        vec![(0, 4), (4, 4), (8, 4)]
    );
    r.remove(ids[0]);
    r.write();
    assert_eq!(r.inst.run_of(ids[0]), None);
    assert_eq!((r.run(ids[1]), r.run(ids[2])), ((4, 4), (8, 4)));
    assert_eq!(r.generations(ids[1]), vec![0; 4]);
    assert_eq!(r.generations(ids[2]), vec![0; 4]);
    let next = r.place(&four, 40);
    r.write();
    assert_eq!(r.run(next), (0, 4));
    assert_eq!(r.generations(next), vec![1; 4]);
    let two = r.place(&parts(2, 1), 50);
    r.write();
    assert_eq!(r.run(two), (12, 2));
    assert_eq!(r.generations(two), vec![0; 2]);
    assert_eq!(r.inst.entities_drawn(), 4);
}

/// Plan 0077 Phase 6 (ADR-0074, updated in Plan 0172 for 2048 slots): the marks words follow
/// the runs. Two entities of 4 and 2 parts, the second marked: each slot's owner word is its
/// run's first slot with the live bit (2048); the second's slots carry the outline bit (4096),
/// the tint 0.35 as 89 from bit 13 and the colour's bytes; a free slot's words are 0. Removing
/// the first and adding a 3-part entity in its place moves no mark; clearing the marks leaves
/// the owners alone.
#[test]
fn the_marks_follow_the_runs() {
    let mut r = Rig::new();
    let a = r.place(&parts(4, 1), 0);
    let b = r.place(&parts(2, 1), 10);
    let mark = svet_render::Mark {
        color: [0.35, 0.65, 1.0],
        outline: true,
        tint: 0.35,
    };
    r.inst.set_marks(&[(b, mark)]);
    r.write();
    let words = |r: &Rig, s: usize| {
        let w = r.inst.mark_words();
        [w[2 * s], w[2 * s + 1]]
    };
    let marked = [4 | 2048 | 4096 | 89 << 13, 89 | 166 << 8 | 255 << 16];
    assert_eq!(r.inst.mark_words().len(), 4096);
    for s in 0..4 {
        assert_eq!(words(&r, s), [2048, 0], "slot {s}");
    }
    for s in 4..6 {
        assert_eq!(words(&r, s), marked, "slot {s}");
    }
    assert_eq!(words(&r, 6), [0, 0]);
    r.remove(a);
    let c = r.place(&parts(3, 1), 20);
    r.write();
    assert_eq!(r.run(c), (0, 3));
    assert_eq!(words(&r, 0), [2048, 0]);
    assert_eq!(words(&r, 3), [0, 0]);
    assert_eq!((words(&r, 4), words(&r, 5)), (marked, marked));
    r.inst.set_marks(&[]);
    assert_eq!((words(&r, 4), words(&r, 5)), ([4 | 2048, 0], [4 | 2048, 0]));
}

/// Phase 3 done-when 2: 256 entities alternating 4 and 12 parts fill the 2048 slots; the 128
/// four-part ones leave and a sixteen-part entity comes in the same write, so 512 slots are
/// free in runs of 4: the table compacts. Nothing is over, every twelve-part entity's run moved
/// and each of its slots' generations is one above its old slot's, the sixteen-part entity is
/// drawn, and 129 entities hold 1552 slots.
#[test]
fn a_full_table_compacts_and_bumps_generations() {
    let mut r = Rig::new();
    let (four, twelve) = (parts(4, 1), parts(12, 1));
    let ids: Vec<_> = (0..256)
        .map(|i| r.place(if i % 2 == 0 { &four } else { &twelve }, i * 10))
        .collect();
    r.write();
    assert_eq!(r.inst.parts_drawn(), 2048);
    assert_eq!(r.inst.entities_over_cap(), 0);
    let before: Vec<_> = ids
        .iter()
        .skip(1)
        .step_by(2)
        .map(|&id| (r.run(id), r.generations(id)))
        .collect();
    for &id in ids.iter().step_by(2) {
        r.remove(id);
    }
    let sixteen = r.place(&parts(16, 1), 3000);
    r.write();
    assert_eq!(r.inst.entities_over_cap(), 0);
    assert_eq!((r.inst.entities_drawn(), r.inst.parts_drawn()), (129, 1552));
    for (&id, (run, gens)) in ids.iter().skip(1).step_by(2).zip(&before) {
        assert_ne!(r.run(id), *run, "{id:?} moved");
        let rose: Vec<u32> = gens.iter().map(|g| g + 1).collect();
        assert_eq!(r.generations(id), rose, "{id:?}");
    }
    assert_eq!(r.run(sixteen), (1536, 16));
    assert_eq!(r.inst.instance_words().len(), 1552 * 32);
}

/// Phase 3 done-when 3: `replace` with a model of the same part count keeps the entity's id,
/// and the instances keep its run and its generations; with another part count the run is
/// allocated again and the generations bump. An unknown entity and a pose of the wrong part
/// count are refused.
#[test]
fn replace_keeps_the_entity_and_its_slots() {
    let mut r = Rig::new();
    let (_, a, b) = table();
    let id = r.place(&parts(4, a), 0);
    let other = r.place(&parts(3, a), 20);
    r.write();
    assert_eq!((r.run(id), r.generations(id)), ((0, 4), vec![0; 4]));

    let same = parts(4, b);
    let h = r.pool.upload(&same, &r.t).expect("room").handle;
    let pose = r.set.get(id).expect("placed").1.clone();
    r.set.replace(id, same.clone(), pose.clone()).expect("fits");
    assert_eq!(r.set.len(), 2);
    r.list[0] = (id, h);
    r.write();
    assert_eq!((r.run(id), r.generations(id)), ((0, 4), vec![0; 4]));
    assert_eq!(r.inst.entities_drawn(), 2);

    let fewer = parts(2, b);
    let h = r.pool.upload(&fewer, &r.t).expect("room").handle;
    r.set
        .replace(id, fewer.clone(), Pose::rest(&fewer))
        .expect("fits");
    r.list[0] = (id, h);
    r.write();
    assert_eq!((r.run(id), r.generations(id)), ((0, 2), vec![1; 2]));
    assert_eq!(r.run(other), (4, 3), "the other entity stays");

    let ghost = EntityId(99);
    assert_eq!(
        r.set.replace(ghost, same.clone(), pose.clone()),
        Err(PoseError::UnknownEntity { entity: ghost })
    );
    assert_eq!(
        r.set.replace(id, same, Pose::rest(&fewer)),
        Err(PoseError::PartCount {
            expected: 4,
            got: 2
        })
    );
}

/// Phase 3 done-when 5: the write after a removal holds the live entities' leaves and one
/// more, a ghost over the removed entity's last box with no part and `LEAF_MOVED` set; the
/// write after that holds no ghost.
#[test]
fn a_removed_entity_leaves_a_ghost_leaf_once() {
    let mut r = Rig::new();
    let four = parts(4, 1);
    let ids: Vec<_> = (0..3).map(|i| r.place(&four, i * 10)).collect();
    r.write();
    r.write();
    let gone_box = r
        .inst
        .leaves()
        .find(|&(_, first, _)| first == 4)
        .expect("the second entity's leaf")
        .0;
    r.remove(ids[1]);
    r.write();
    let leaves: Vec<_> = r.inst.leaves().collect();
    assert_eq!(leaves.len(), 3, "two live and a ghost");
    assert_eq!(r.inst.entities_drawn(), 2);
    let ghosts: Vec<_> = leaves.iter().filter(|l| l.2 & !LEAF_MOVED == 0).collect();
    assert_eq!(ghosts.len(), 1);
    assert_eq!((ghosts[0].0, ghosts[0].2), (gone_box, LEAF_MOVED));
    assert!(r.inst.walks());
    // The header's leaf count and the tree's node count: three leaves, five nodes.
    let words = r.inst.tree_words();
    let header = words.len() - 8;
    assert_eq!(&words[header..header + 3], &[3, 5, 8]);

    r.write();
    assert_eq!(r.inst.leaves().count(), 2, "the ghost is gone");
    for id in [ids[0], ids[2]] {
        r.remove(id);
    }
    r.write();
    assert_eq!(r.inst.parts_drawn(), 0);
    assert!(r.inst.walks(), "the last two leave ghosts");
    r.write();
    assert!(!r.inst.walks());
}

/// Plan 0163 Phase 2: quantized per-part world AABBs pack into words 29..32 with +0 B buffer
/// growth, strictly bound each part's world box while skipping separated parts, and a socketed
/// child entity's GPU instance tracks parent limb rotation with `INSTANCE_MOVED`.
#[test]
fn quantized_part_aabbs_and_socketed_child_instances() {
    let mut r = Rig::new();
    // 28-part model spread across a 3D grid so parts occupy small sub-boxes inside the leaf AABB.
    let one = Arc::new(Prefab::new([2, 2, 2], vec![1; 8], None));
    let mut ps = Vec::with_capacity(28);
    for i in 0..28u8 {
        ps.push(Part {
            volume: one.clone(),
            parent: (i > 0).then_some(0),
            pivot: [256; 3],
            detail: 1,
            coarse: 1,
        });
    }
    let model = Arc::new(Model::new(ps).expect("28 parts"));
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([40 * 256, 40 * 256, 20 * 256]);
    for (i, pp) in pose.parts.iter_mut().enumerate().skip(1) {
        pp.t = [
            ((i as i32 % 4) * 8 - 12) * 256,
            (((i as i32 / 4) % 4) * 8 - 12) * 256,
            (i as i32 / 16) * 8 * 256,
        ];
    }
    let h_parent = r.pool.upload(&model, &r.t).expect("room").handle;
    let parent = r.set.insert(model.clone(), pose.clone()).expect("fits");
    r.list.push((parent, h_parent));

    // Socketed child entity attached to part 27 of the 28-part parent.
    let child_model = parts(1, 2);
    let h_child = r.pool.upload(&child_model, &r.t).expect("room").handle;
    let child = r
        .set
        .insert(child_model.clone(), Pose::rest(&child_model))
        .expect("fits");
    r.set
        .set_socket(
            child,
            Some(Socket {
                parent,
                part: 27,
                local: PartPose {
                    t: [4 * 256, 0, 0],
                    q: Quat::IDENTITY,
                    ..PartPose::default()
                },
            }),
        )
        .expect("socket");
    r.list.push((child, h_child));

    r.write();
    assert_eq!(r.inst.entities_drawn(), 2);
    assert_eq!(r.inst.parts_drawn(), 29);

    let (first, count) = r.run(parent);
    assert_eq!(count, 28);
    let leaf_box = r
        .inst
        .leaves()
        .find(|&(_, f, _)| f == u32::from(first))
        .expect("parent leaf")
        .0;
    let leaf_ext = [0, 1, 2].map(|a| (leaf_box[1][a] - leaf_box[0][a]) * (1.0 / 65535.0));
    let words = r.inst.instance_words();
    let display = svet_render::DisplayPose::of(&model, r.set.get(parent).unwrap().1).unwrap();
    let mut volume_ratio_sum = 0.0f32;
    let leaf_vol = (leaf_box[1][0] - leaf_box[0][0])
        * (leaf_box[1][1] - leaf_box[0][1])
        * (leaf_box[1][2] - leaf_box[0][2]);
    for k in 0..28usize {
        let base = (usize::from(first) + k) * 32;
        let packed_sz = words[base + 28];
        assert_eq!(
            [
                packed_sz & 0xFF,
                (packed_sz >> 8) & 0xFF,
                (packed_sz >> 16) & 0xFF
            ],
            [2, 2, 2]
        );
        let p2w = display.part_to_world(k).unwrap();
        let mut plo = [0.0f32; 3];
        let mut phi = [0.0f32; 3];
        for a in 0..3 {
            let w = words[base + 29 + a];
            plo[a] = leaf_box[0][a] + leaf_ext[a] * (w & 0xFFFF) as f32;
            phi[a] = leaf_box[0][a] + leaf_ext[a] * (w >> 16) as f32;
        }
        // Decoded AABB strictly contains all 8 corners of the part's world box.
        for c in 0..8 {
            let pt = [0, 1, 2].map(|a| if (c >> a) & 1 == 1 { 2.0f32 } else { 0.0 });
            for a in 0..3 {
                let w = p2w[a][3] + p2w[a][0] * pt[0] + p2w[a][1] * pt[1] + p2w[a][2] * pt[2];
                assert!(
                    plo[a] <= w && w <= phi[a],
                    "part {k} axis {a}: {w} not in [{}, {}]",
                    plo[a],
                    phi[a]
                );
            }
        }
        volume_ratio_sum += (phi[0] - plo[0]) * (phi[1] - plo[1]) * (phi[2] - plo[2]) / leaf_vol;
    }
    // Each 2x2x2 part occupies a tiny fraction of the spread leaf box.
    assert!(
        volume_ratio_sum / 28.0 < 0.05,
        "average part volume ratio too loose: {}",
        volume_ratio_sum / 28.0
    );

    // Rotate parent part 27 by 90 degrees about z: child entity moves automatically and sets INSTANCE_MOVED.
    let (c_first, _) = r.run(child);
    let child_base = usize::from(c_first) * 32;
    let before_t = [
        f32::from_bits(words[child_base + 3]),
        f32::from_bits(words[child_base + 7]),
        f32::from_bits(words[child_base + 11]),
    ];
    pose.parts[27].q = Quat([11585, 0, 0, 11585]);
    r.set.set_pose(parent, pose).expect("fits");
    r.write();
    let words2 = r.inst.instance_words();
    assert_ne!(
        words2[child_base + 26] & 1,
        0,
        "socketed child marked moved"
    );
    let after_t = [
        f32::from_bits(words2[child_base + 3]),
        f32::from_bits(words2[child_base + 7]),
        f32::from_bits(words2[child_base + 11]),
    ];
    assert_ne!(
        before_t, after_t,
        "socketed child transform moved with parent limb"
    );
}

/// Plan 0082 Phase 2: changing only `PartPose::s` marks `INSTANCE_MOVED` and `LEAF_MOVED`
/// (and updates word 27 shadow scale and quantized part AABBs) while keeping `INSTANCE_WORDS = 32`
/// and unchanged mirror bytes; a subsequent identical write clears `INSTANCE_MOVED`.
#[test]
fn scale_only_change_sets_instance_moved_and_updates_shadow_scale() {
    let mut r = Rig::new();
    let vol = Arc::new(Prefab::new([2; 3], vec![1; 8], None));
    let model = Arc::new(
        Model::new(vec![
            Part {
                volume: vol.clone(),
                parent: None,
                pivot: [256; 3],
                detail: 4,
                coarse: 1,
            },
            Part {
                volume: vol,
                parent: Some(0),
                pivot: [256; 3],
                detail: 4,
                coarse: 1,
            },
        ])
        .expect("2-part model"),
    );
    let h = r.pool.upload(&model, &r.t).expect("room").handle;
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([20 * 256, 30 * 256, 10 * 256]);
    pose.parts[1].t = [4 * 256, 0, 0];
    let id = r.set.insert(model.clone(), pose.clone()).expect("fits");
    r.list.push((id, h));

    r.write();
    let (first, count) = r.run(id);
    assert_eq!(count, 2);
    let b0 = usize::from(first) * 32;
    let b1 = usize::from(first + 1) * 32;
    assert!(!r.inst.entities_moved(), "first frame is fresh, not moved");
    assert_eq!(f32::from_bits(r.inst.instance_words()[b0 + 27]), 0.25);

    // Change ONLY part 0's scale: part 0 and child part 1 (whose pivot moves with parent scale)
    // must both mark INSTANCE_MOVED, and word 27 shrinks by min(s) / 256 = 64 / 256 = 0.25 -> 0.0625.
    pose.parts[0].s = [384, 384, 64];
    r.set.set_pose(id, pose.clone()).expect("fits");
    r.write();
    assert!(
        r.inst.entities_moved(),
        "scale-only edit must mark entities_moved"
    );
    let w = r.inst.instance_words();
    assert_ne!(w[b0 + 26] & 1, 0, "part 0 marked INSTANCE_MOVED");
    assert_ne!(
        w[b1 + 26] & 1,
        0,
        "child part 1 pivot moved with parent scale"
    );
    assert!((f32::from_bits(w[b0 + 27]) - 0.0625).abs() < 1e-6);
    assert!((f32::from_bits(w[b1 + 27]) - 0.25).abs() < 1e-6);

    // Repeating the same pose clears INSTANCE_MOVED.
    r.write();
    assert!(
        !r.inst.entities_moved(),
        "stationary scaled frame clears moved"
    );
    let w2 = r.inst.instance_words();
    assert_eq!(w2[b0 + 26] & 1, 0);
    assert_eq!(w2[b1 + 26] & 1, 0);
}

/// Plan 0085 Phase 2: word 28 packs `vol.size` (`bits 0..24`), `variant_slot` (`bits 24..28`) and
/// `INSTANCE_HIDDEN` (`bit 31`) while leaving word 26 and `INSTANCE_WORDS = 32` intact; variant
/// switches set `INSTANCE_MOVED` for one frame (hide, swap, or remap-only), update swapped
/// dimensions/AABBs, and remove hidden parts from the leaf box on the following stationary frame.
#[test]
fn variant_word28_packing_and_one_frame_moved_flag() {
    const HIDDEN_BIT: u32 = 1 << 31;
    let mut t = MaterialTable::new();
    let mat_a = t.push(Material::named("a"));
    let mat_b = t.push(Material::named("b"));
    let mat_c = t.push(Material::named("c"));

    let base_vol_0 = Arc::new(Prefab::new([2, 2, 2], vec![mat_a; 8], None));
    let base_vol_1 = Arc::new(Prefab::new([4, 4, 4], vec![mat_b; 64], None));
    let alt_vol = Arc::new(Prefab::new([6, 2, 4], vec![mat_a; 48], None));

    let mut v_hide_swap = Variant {
        hidden: 1 << 1, // hide part 1
        remap: vec![(mat_a, mat_c)],
        ..Variant::default()
    };
    v_hide_swap.volume[0] = 1; // swap part 0 to alt_vol (6x2x4, shifted pivot)

    let v_remap_only = Variant {
        remap: vec![(mat_a, mat_c)],
        ..Variant::default()
    };

    let model = Arc::new(
        Model::new(vec![
            Part {
                volume: base_vol_0,
                parent: None,
                pivot: [256; 3],
                detail: 1,
                coarse: 1,
            },
            Part {
                volume: base_vol_1,
                parent: Some(0),
                pivot: [512; 3],
                detail: 1,
                coarse: 1,
            },
        ])
        .unwrap()
        .with_variants(
            vec![Alternate {
                volume: alt_vol,
                pivot: [3 * 256, 256, 2 * 256],
            }],
            vec![v_hide_swap, v_remap_only],
        )
        .unwrap(),
    );

    let mut pool = VolumePool::new(BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    let h = pool.upload(&model, &t).unwrap().handle;
    let mut set = EntitySet::new();
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([20 * 256, 20 * 256, 10 * 256]);
    pose.parts[1].t = [20 * 256, 0, 0]; // part 1 sits far along +x
    let id = set.insert(model.clone(), pose).unwrap();

    let mut inst = EntityInstances::new();
    inst.set_entities(&pool, &set, &[(id, h)]);
    let (first, count) = inst.run_of(id).unwrap();
    assert_eq!(count, 2);
    let b0 = usize::from(first) * 32;
    let b1 = usize::from(first + 1) * 32;
    let w = inst.instance_words();
    assert_eq!(w[b0 + 28], 2 | (2 << 8) | (2 << 16));
    assert_eq!(w[b1 + 28], 4 | (4 << 8) | (4 << 16));
    assert!(!inst.entities_moved());
    let base_leaf_max_x = inst.leaves().next().unwrap().0[1][0];
    assert!(base_leaf_max_x > 40.0, "base leaf includes part 1 at +20");

    // Switch to variant 1 (part 0 swapped to 6x2x4 + remapped slot 1, part 1 hidden):
    // Both parts must mark INSTANCE_MOVED for this one frame, while leaf box still covers
    // part 1's previous-frame box for shadow invalidation.
    set.set_variant(id, 1).unwrap();
    inst.set_entities(&pool, &set, &[(id, h)]);
    assert!(inst.entities_moved());
    let w1 = inst.instance_words();
    assert_ne!(w1[b0 + 26] & 1, 0, "swapped/remapped part 0 moved");
    assert_ne!(w1[b1 + 26] & 1, 0, "newly hidden part 1 moved");
    assert_eq!(w1[b0 + 28] & 0xFF, 6);
    assert_eq!((w1[b0 + 28] >> 8) & 0xFF, 2);
    assert_eq!((w1[b0 + 28] >> 16) & 0xFF, 4);
    assert_eq!((w1[b0 + 28] >> 24) & 0xF, 1, "variant_slot == 1");
    assert_eq!(w1[b0 + 28] & HIDDEN_BIT, 0);
    assert_ne!(w1[b1 + 28] & HIDDEN_BIT, 0, "part 1 INSTANCE_HIDDEN set");
    assert_eq!(&w1[b1 + 29..b1 + 32], &[0x0000_FFFF; 3]);

    // Next stationary frame clears INSTANCE_MOVED and drops hidden part 1 from leaf box.
    inst.set_entities(&pool, &set, &[(id, h)]);
    assert!(!inst.entities_moved());
    let w2 = inst.instance_words();
    assert_eq!(w2[b0 + 26] & 1, 0);
    assert_eq!(w2[b1 + 26] & 1, 0);
    let shrunk_max_x = inst.leaves().next().unwrap().0[1][0];
    assert!(
        shrunk_max_x < 25.0,
        "hidden part 1 should leave entity leaf box: {shrunk_max_x}"
    );

    // Switch to variant 2 via set_variants + DisplayPose::of (remap-only on part 0, unhide part 1).
    let display = svet_render::DisplayPose::of(&model, set.get(id).unwrap().1).unwrap();
    inst.set_variants(&[(id, 2)]);
    inst.write(&pool, std::iter::once((id, h, Some(&display))));
    assert!(inst.entities_moved());
    let w3 = inst.instance_words();
    assert_eq!(w3[b0 + 28] & 0x00FF_FFFF, 2 | (2 << 8) | (2 << 16));
    assert_eq!((w3[b0 + 28] >> 24) & 0xF, 1, "remapped slot 1");
    assert_eq!(w3[b1 + 28] & HIDDEN_BIT, 0, "part 1 unhidden");
    assert_eq!((w3[b1 + 28] >> 24) & 0xF, 0, "part 1 untouched -> slot 0");
    assert_ne!(w3[b0 + 26] & 1, 0);
    assert_ne!(w3[b1 + 26] & 1, 0);
    // Stationary again clears INSTANCE_MOVED.
    inst.write(&pool, std::iter::once((id, h, Some(&display))));
    assert!(!inst.entities_moved());
}
