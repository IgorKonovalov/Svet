//! The entity pool's bookkeeping on the CPU (ADR-0060): frees by handle into a coalescing free
//! list, claims per shared volume, generation-tagged handles, and the allocator as a function
//! of its calls. No device.

use std::sync::Arc;

use svet_entity::{Alternate, EntitySet, Model, Part, Pose, Variant};
use svet_render::internals::{EntityInstances, RangeAlloc, VolumePool};
use svet_render::{EntityMirror, EntityUploadError, entities::FreedBytes, settings::BuildSettings};
use svet_world::{Material, MaterialId, MaterialTable, Prefab};

/// The walker's part sizes in model voxels and their volume bytes (Plan 0062's log).
const TORSO: [u32; 3] = [8, 6, 12];
const HEAD: [u32; 3] = [6, 6, 6];
const LEG: [u32; 3] = [3, 3, 8];
const TORSO_BYTES: u64 = 1928;
const HEAD_BYTES: u64 = 1640;
const LEG_BYTES: u64 = 1208;
const CUBE_BYTES: u64 = 5680;
const WALKER_BYTES: u64 = TORSO_BYTES + HEAD_BYTES + LEG_BYTES;

/// A table of air and two rows, and the two rows' ids.
fn table() -> (MaterialTable, MaterialId, MaterialId) {
    let mut t = MaterialTable::new();
    let a = t.push(Material::named("a"));
    let b = t.push(Material::named("b"));
    (t, a, b)
}

/// A prefab of `size` filled with `m`, voxel `mark` (x fastest) set to `other` when given:
/// the mark makes a prefab of the same size with another id.
fn block(size: [u32; 3], m: MaterialId, mark: Option<(usize, MaterialId)>) -> Arc<Prefab> {
    let mut v = vec![m; (size[0] * size[1] * size[2]) as usize];
    if let Some((i, o)) = mark {
        v[i] = o;
    }
    Arc::new(Prefab::new(size, v, None))
}

fn model(parts: &[Arc<Prefab>]) -> Arc<Model> {
    let parts = parts
        .iter()
        .map(|v| Part {
            volume: v.clone(),
            parent: None,
            pivot: [0; 3],
            detail: 1,
            coarse: 1,
        })
        .collect();
    Arc::new(Model::new(parts).expect("parts"))
}

/// The walker's shape: torso, head, two legs sharing one prefab; the torso marked by `mark`.
fn walker(m: MaterialId, torso_mark: Option<(usize, MaterialId)>) -> Arc<Model> {
    let leg = block(LEG, m, None);
    model(&[
        block(TORSO, m, torso_mark),
        block(HEAD, m, None),
        leg.clone(),
        leg,
    ])
}

#[test]
fn the_part_sizes_are_the_plans() {
    let (_, a, _) = table();
    for (size, bytes) in [
        (TORSO, TORSO_BYTES),
        (HEAD, HEAD_BYTES),
        (LEG, LEG_BYTES),
        ([16; 3], CUBE_BYTES),
    ] {
        assert_eq!(
            EntityMirror::volume_bytes(&block(size, a, None)),
            bytes,
            "{size:?}"
        );
    }
}

/// Phase 1 done-when 1: models A (torso, head, leg) and B (A's leg and a 16-voxel cube) take
/// 10 456 B; freeing A leaves 6888 B (the leg stays, claimed by B); freeing B leaves 0 and one
/// free range of the whole pool.
#[test]
fn a_freed_model_returns_its_bytes_and_a_shared_volume_stays() {
    let (t, m, _) = table();
    let leg = block(LEG, m, None);
    let a = model(&[block(TORSO, m, None), block(HEAD, m, None), leg.clone()]);
    let b = model(&[leg, block([16; 3], m, None)]);
    let mut pool = VolumePool::new(BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    let ha = pool.upload(&a, &t).expect("room").handle;
    let hb = pool.upload(&b, &t).expect("room").handle;
    assert_eq!(pool.used_bytes(), 10_456);
    assert_eq!(
        pool.free_model(ha),
        Ok(FreedBytes(TORSO_BYTES + HEAD_BYTES))
    );
    assert_eq!(pool.used_bytes(), 6888);
    assert_eq!(pool.free_model(hb), Ok(FreedBytes(LEG_BYTES + CUBE_BYTES)));
    assert_eq!(pool.used_bytes(), 0);
    let words = (BuildSettings::DEFAULT_ENTITY_POOL_BYTES / 4) as u32;
    assert_eq!(
        pool.free_list().ranges().collect::<Vec<_>>(),
        vec![(0, words)]
    );
}

/// Phase 1 done-when 2: 1000 reloads, each a walker whose torso prefab differs from every
/// cycle before's, uploaded and then the cycle before's model freed: the pool's use is the
/// walker's 4776 B after every cycle, and 4776 + 1928 B between the upload and the free.
#[test]
fn reload_n_times_keeps_the_pool_bounded() {
    let (t, m, o) = table();
    let torso_voxels = (TORSO[0] * TORSO[1] * TORSO[2]) as usize;
    let mut pool = VolumePool::new(BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    let mut live = pool.upload(&walker(m, None), &t).expect("room").handle;
    assert_eq!(pool.used_bytes(), WALKER_BYTES);
    for c in 0..1000usize {
        // Voxel c % 576 marked, with the other row past the first 576 cycles: a new torso id
        // each cycle.
        let mark = (c % torso_voxels, if c < torso_voxels { o } else { 0 });
        let next = pool.upload(&walker(m, Some(mark)), &t).expect("room");
        assert_eq!(next.writes.len(), 1, "cycle {c}: only the torso is new");
        assert_eq!(pool.used_bytes(), WALKER_BYTES + TORSO_BYTES, "cycle {c}");
        assert_eq!(pool.free_model(live), Ok(FreedBytes(TORSO_BYTES)));
        assert_eq!(pool.used_bytes(), WALKER_BYTES, "cycle {c}");
        live = next.handle;
    }
}

/// Phase 1 done-when 3: a freed handle is `UnknownModel` to a second free; the next upload
/// reuses its slot under another generation, so the two handles differ; an entity listed under
/// the stale handle is counted over and draws nothing.
#[test]
fn a_stale_handle_is_refused_and_a_reused_index_differs() {
    let (t, m, _) = table();
    let w = walker(m, None);
    let mut pool = VolumePool::new(BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    let old = pool.upload(&w, &t).expect("room").handle;
    let mut set = EntitySet::new();
    let id = set.insert(w.clone(), Pose::rest(&w)).expect("fits");
    let mut inst = EntityInstances::new();
    inst.set_entities(&pool, &set, &[(id, old)]);
    assert_eq!((inst.entities_drawn(), inst.parts_drawn()), (1, 4));

    assert_eq!(pool.free_model(old), Ok(FreedBytes(WALKER_BYTES)));
    assert_eq!(pool.free_model(old), Err(EntityUploadError::UnknownModel));
    let new = pool.upload(&w, &t).expect("room").handle;
    assert_ne!(new, old);
    assert_eq!(pool.part_words(old), None);
    assert!(pool.part_words(new).is_some());

    inst.set_entities(&pool, &set, &[(id, old)]);
    assert_eq!(
        (
            inst.entities_drawn(),
            inst.parts_drawn(),
            inst.entities_over_cap()
        ),
        (0, 0, 1)
    );
    assert!(inst.instance_words().is_empty());
}

/// A small deterministic generator: splitmix64.
struct Mix(u64);

impl Mix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// The volume sizes the sequence draws from, in words: a one-voxel part, the walker's leg, head
/// and torso, a 16-voxel cube and a 64-voxel cube.
const SIZES: [u32; 6] = [
    1140 / 4,
    1208 / 4,
    1640 / 4,
    1928 / 4,
    5680 / 4,
    296_992 / 4,
];

/// The starts a fresh default-sized allocator gives a seeded sequence of 10 000 calls: an
/// alloc of a drawn size (two calls in three), or a free of a drawn live range; `None` for a refusal.
fn run(seed: u64) -> Vec<Option<u32>> {
    let mut a = RangeAlloc::new((BuildSettings::DEFAULT_ENTITY_POOL_BYTES / 4) as u32);
    let mut r = Mix(seed);
    let mut live: Vec<(u32, u32)> = Vec::new();
    let mut out = Vec::with_capacity(10_000);
    for _ in 0..10_000 {
        if !live.is_empty() && r.next().is_multiple_of(3) {
            let (s, l) = live.swap_remove((r.next() % live.len() as u64) as usize);
            a.free(s, l);
            out.push(Some(s));
        } else {
            let len = SIZES[(r.next() % SIZES.len() as u64) as usize];
            let got = a.alloc(len);
            if let Some(s) = got {
                live.push((s, len));
            }
            out.push(got);
        }
    }
    out
}

/// Phase 1 done-when 4: two allocators fed the same seeded calls give the same start at every
/// step; and a free of `b` then `a` after `alloc a, b, c` leaves one range of `a + b` at
/// `a`'s start, which the next `alloc(a + b)` takes.
#[test]
fn the_allocator_is_a_function_of_its_calls() {
    let one = run(0x0078);
    assert_eq!(one, run(0x0078));
    assert!(
        one.iter().any(|s| s.is_none()),
        "the sequence reaches a refusal"
    );

    let (la, lb, lc) = (SIZES[0], SIZES[3], SIZES[4]);
    let mut x = RangeAlloc::new(la + lb + lc);
    let a = x.alloc(la).expect("room");
    let b = x.alloc(lb).expect("room");
    let c = x.alloc(lc).expect("room");
    assert_eq!((a, b, c), (0, la, la + lb));
    x.free(b, lb);
    x.free(a, la);
    assert_eq!(x.ranges().collect::<Vec<_>>(), vec![(a, la + lb)]);
    assert_eq!(x.alloc(la + lb), Some(a));
    assert_eq!(x.free_total(), 0);
}

/// Phase 1 done-when 5: a pool of four 16-voxel cubes, full, its first and third freed,
/// refuses a model of two new cubes (needed in one range) naming 11 360 B free and 5680 B in
/// the largest hole; a one-cube model lands at the pool's first word.
#[test]
fn a_fragmented_pool_names_its_largest_hole() {
    let (t, m, o) = table();
    let cube = |i: usize| block([16; 3], m, Some((i, o)));
    let mut pool = VolumePool::new(4 * CUBE_BYTES);
    let h: Vec<_> = (0..4)
        .map(|i| pool.upload(&model(&[cube(i)]), &t).expect("room").handle)
        .collect();
    assert_eq!(pool.free_bytes(), 0);
    pool.free_model(h[0]).expect("live");
    pool.free_model(h[2]).expect("live");
    let two = model(&[cube(10), cube(11)]);
    assert_eq!(
        pool.upload(&two, &t).err(),
        Some(EntityUploadError::PoolFull {
            needed: 2 * CUBE_BYTES,
            free: 2 * CUBE_BYTES,
            largest: CUBE_BYTES,
        })
    );
    assert_eq!(pool.used_bytes(), 2 * CUBE_BYTES, "nothing changed");
    let one = pool.upload(&model(&[cube(12)]), &t).expect("room").handle;
    assert_eq!(pool.part_words(one), Some(vec![0]));
}

/// Phase 1 done-when 6: after `clear` the pool holds nothing and every earlier handle is
/// `UnknownModel`.
#[test]
fn clear_frees_everything_and_every_handle() {
    let (t, m, o) = table();
    let mut pool = VolumePool::new(BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    let handles: Vec<_> = (0..5)
        .map(|i| {
            let w = walker(m, Some((i, o)));
            pool.upload(&w, &t).expect("room").handle
        })
        .collect();
    assert_eq!(pool.used_bytes(), WALKER_BYTES + 4 * TORSO_BYTES);
    pool.clear();
    assert_eq!(pool.used_bytes(), 0);
    assert_eq!(
        pool.largest_free_bytes(),
        BuildSettings::DEFAULT_ENTITY_POOL_BYTES
    );
    for h in handles {
        assert_eq!(pool.free_model(h), Err(EntityUploadError::UnknownModel));
        assert_eq!(pool.part_words(h), None);
    }
}

/// Plan 0085 Phase 2: remapping variants append 1024 B palettes only to volumes whose base
/// palette they touch, alternate volumes upload once, base-only models never alias remapped
/// volumes, and `free_model` reclaims every base, alternate and palette byte back to one range.
#[test]
fn variant_palettes_and_alternates_upload_and_reclaim_cleanly() {
    let mut t = MaterialTable::new();
    let shell = t.push(Material::named("shell"));
    let eye = t.push(Material::named("eye"));
    let charred = t.push(Material::named("charred"));
    let dull = t.push(Material::named("dull"));

    let torso = block(TORSO, shell, None);
    let head = block(HEAD, eye, None);
    let leg = block(LEG, shell, None);
    let stump = block([2, 2, 2], shell, None);
    let stump_bytes = EntityMirror::volume_bytes(&stump);

    let mut v_damaged = Variant {
        hidden: 1 << 2,
        remap: vec![(shell, charred)],
        ..Variant::default()
    };
    v_damaged.volume[3] = 1; // swap second leg to stump

    let v_dead = Variant {
        remap: vec![(eye, dull), (shell, charred)],
        ..Variant::default()
    };
    let mut v_dead_sorted = v_dead;
    v_dead_sorted.remap.sort_by_key(|&(from, _)| from);

    let base_parts = vec![
        Part {
            volume: torso.clone(),
            parent: None,
            pivot: [0; 3],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: head.clone(),
            parent: None,
            pivot: [0; 3],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: leg.clone(),
            parent: None,
            pivot: [0; 3],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: leg.clone(),
            parent: None,
            pivot: [0; 3],
            detail: 1,
            coarse: 1,
        },
    ];
    let base_model = Arc::new(Model::new(base_parts.clone()).unwrap());
    let var_model = Arc::new(
        Model::new(base_parts)
            .unwrap()
            .with_variants(
                vec![Alternate {
                    volume: stump,
                    pivot: [0; 3],
                }],
                vec![v_damaged, v_dead_sorted],
            )
            .unwrap(),
    );

    let mut pool = VolumePool::new(BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    let h_var = pool.upload(&var_model, &t).expect("room").handle;
    // torso, leg and stump each contain `shell` (same remapped palette in v1 & v2 -> +1 palette
    // each = +1024 B each, deduped across v1 and v2!); head contains only `eye` (remapped in v2
    // only -> +1 palette = +1024 B). Total = WALKER_BYTES + stump_bytes + 4 * 1024 B.
    let expected_var_bytes = WALKER_BYTES + stump_bytes + 4 * 1024;
    assert_eq!(pool.used_bytes(), expected_var_bytes);

    // Base-only model does not alias remapped volumes (separate key with extra_hash == 0).
    let h_base = pool.upload(&base_model, &t).expect("room").handle;
    assert_eq!(pool.used_bytes(), expected_var_bytes + WALKER_BYTES);

    assert_eq!(pool.free_model(h_var), Ok(FreedBytes(expected_var_bytes)));
    assert_eq!(pool.used_bytes(), WALKER_BYTES);
    assert_eq!(pool.free_model(h_base), Ok(FreedBytes(WALKER_BYTES)));
    assert_eq!(pool.used_bytes(), 0);
    let words = (BuildSettings::DEFAULT_ENTITY_POOL_BYTES / 4) as u32;
    assert_eq!(
        pool.free_list().ranges().collect::<Vec<_>>(),
        vec![(0, words)]
    );
}
