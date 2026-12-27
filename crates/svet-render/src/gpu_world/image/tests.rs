use super::*;
use svet_world::{Material, MaterialFlags as RowFlags, layout::Chunk};

/// Materials 1 to 24 by `(id - 1) mod 4`: emissive opaque, opaque, translucent, emissive
/// translucent; 0 is air.
fn table() -> MaterialTable {
    let mut t = MaterialTable::new();
    for id in 1..=24u16 {
        let mut m = Material::named(format!("m{id}"));
        let kind = (id - 1) % 4;
        if kind == 0 || kind == 3 {
            m.emission = [1.0, 0.5, 0.25];
        }
        if kind >= 2 {
            m.flags = RowFlags::TRANSLUCENT;
        }
        assert_eq!(t.push(m), id);
    }
    t
}

/// A seeded brick: one of the uniform kinds (air, opaque, translucent, emissive), or a `Full`
/// brick of 1 to 24 materials as noise over air, sometimes through a slab of one material
/// (runs of solid voxels, emitters buried inside), as `Brick::from_fn` encodes it.
fn brick(next: &mut impl FnMut(u64) -> u64) -> Brick {
    match next(8) {
        0 | 4 => return Brick::Uniform(AIR),
        1 => return Brick::Uniform(2 + 4 * next(6) as MaterialId),
        2 => return Brick::Uniform(3 + 4 * next(6) as MaterialId),
        3 => return Brick::Uniform(1 + 4 * next(6) as MaterialId),
        _ => {}
    }
    let n = match next(5) {
        0 => 1,
        1 => 2,
        2 => 3 + next(2) as usize,
        3 => 5 + next(12) as usize,
        _ => 17 + next(8) as usize,
    };
    let mut ids: Vec<MaterialId> = (1..=24).collect();
    for i in 0..n {
        let j = i + next((24 - i) as u64) as usize;
        ids.swap(i, j);
    }
    let mats = &ids[..n];
    let air = next(4);
    let slab = next(3) == 0;
    let (axis, cut) = (next(3) as usize, 1 + next(7) as i32);
    // Every material appears at least once, so the class follows from `n`.
    let mut first = 0usize;
    Brick::from_fn(|l| {
        if first < n {
            first += 1;
            return mats[first - 1];
        }
        if slab && l[axis] < cut {
            return mats[0];
        }
        if next(4) < air {
            AIR
        } else {
            mats[next(n as u64) as usize]
        }
    })
}

/// 64 seeded chunks, each brick of them [`brick`]: each brick's image words equal
/// `fill_slot`'s output padded to its bin, its bin equals `bin_of(slot_units)`, its entry the
/// upload's entry less the unit; the image's per-bin counts and bytes equal [`need_of`]'s for
/// a new record with no band; its emitter lists equal [`scan_emitters`]' per brick, slot by
/// slot. Between them the chunks hold every packed class, uniform air, opaque and translucent
/// bricks, bricks with a translucent voxel, and exposed emitters on brick faces and inside.
#[test]
fn an_image_holds_the_inline_paths_words_sizes_and_emitters() {
    let table = table();
    let mut flags = MaterialFlags::new();
    flags.read(&table);
    let mut z = 0x0107_0002_u64;
    let mut next = |n: u64| {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        svet_world::hash::mix64(z) % n
    };
    let mut classes = [0u32; 5];
    let (mut uni_air, mut uni_opaque, mut uni_glass, mut glassy) = (0, 0, 0, 0);
    let (mut on_face, mut inside, mut emitter_chunks) = (0, 0, 0);
    for c in 0..64 {
        let coord = ChunkCoord([0, 1, 2].map(|_| next(64) as i32 - 32));
        let mut chunk = Chunk::uniform(AIR);
        for i in 0..CHUNK_BRICKS {
            chunk.set_brick(i, brick(&mut next));
        }
        let image = SlotImage::of(coord, &chunk, &flags);
        assert_eq!(image.key, flags.key);

        let mut word_at = image.bin_word_ranges;
        let mut slot_at = image.bin_slot_ranges;
        let mut want = Vec::new();
        let mut emits = false;
        for (i, b) in chunk.bricks().iter().enumerate() {
            match b {
                Brick::Full(p) => {
                    let flag = flags.fill_slot(p, &mut want);
                    let k = bin_of(slot_units(p, |m| table.is_translucent(m)));
                    assert_eq!(usize::from(image.bins[i]), k, "chunk {c} brick {i} bin");
                    want.resize(BINS[k] as usize * UNIT_WORDS, u32::MAX);
                    let off = word_at[k] as usize;
                    let got = &image.words[off..off + want.len()];
                    assert_eq!(got, &want[..], "chunk {c} brick {i} words");
                    word_at[k] += want.len() as u32;
                    assert_eq!(
                        image.bin_slots[usize::from(slot_at[k])],
                        i as u16,
                        "chunk {c} brick {i} bin_slots"
                    );
                    slot_at[k] += 1;
                    assert_eq!(
                        image.entries[i],
                        FULL_BIT | flag | class_code(p.class()) << CLASS_SHIFT,
                        "chunk {c} brick {i} entry"
                    );
                    assert_ne!(image.brick_bits[i / 32] & (1u32 << (i % 32)), 0);
                    classes[class_code(p.class()) as usize - 1] += 1;
                    glassy += usize::from(flag != 0);
                    emits |= materials_of(p, |m| table.rows()[usize::from(m)].emission[0] > 0.0);
                }
                Brick::Uniform(m) => {
                    assert_eq!(image.bins[i], NO_BIN, "chunk {c} brick {i} bin");
                    let glass = table.is_translucent(*m);
                    let want = u32::from(*m) | if glass { TRANSLUCENT_BIT } else { 0 };
                    assert_eq!(image.entries[i], want, "chunk {c} brick {i} entry");
                    assert_eq!(
                        image.brick_bits[i / 32] & (1u32 << (i % 32)) != 0,
                        want != 0
                    );
                    match (*m == AIR, glass) {
                        (true, _) => uni_air += 1,
                        (false, true) => uni_glass += 1,
                        (false, false) => uni_opaque += 1,
                    }
                }
            }
        }
        for k in 0..BIN_COUNT {
            assert_eq!(
                word_at[k],
                image.bin_word_ranges[k + 1],
                "chunk {c} bin {k}: exact word span"
            );
            assert_eq!(
                slot_at[k],
                image.bin_slot_ranges[k + 1],
                "chunk {c} bin {k}: exact slot span"
            );
        }

        let bricks = Bricks::Chunk(&chunk, [0; 8]);
        let need = need_of(
            &flags,
            &bricks,
            upload_set(CHUNK_BRICKS, true, |_| false),
            |_| 0,
            |_| None,
        );
        assert_eq!((image.new, image.bytes), need, "chunk {c} need");

        assert_eq!(image.emits, emits, "chunk {c} emits");
        let want_liquid = chunk.bricks().iter().any(|b| flags.brick_has_liquid(b));
        assert_eq!(image.has_liquid, want_liquid, "chunk {c} has_liquid");
        let mut lists = Vec::new();
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let neighbor = |k: usize, dir: i32| {
                let mut n = b;
                n[k] += dir;
                (0..CHUNK_EDGE_BRICKS)
                    .contains(&n[k])
                    .then(|| chunk.brick(brick_slot(n)))
            };
            let found = scan_emitters(
                coord,
                slot,
                chunk.brick(slot),
                &flags.emissive,
                &flags.opaque,
                neighbor,
            );
            if let Some(found) = found.filter(|f| !f.is_empty()) {
                for s in &found {
                    let l = s.voxel.map(|v| v.rem_euclid(BRICK_EDGE));
                    if l.iter().any(|&v| v == 0 || v == BRICK_EDGE - 1) {
                        on_face += 1;
                    } else {
                        inside += 1;
                    }
                }
                lists.push((slot as u16, found));
            }
        }
        emitter_chunks += usize::from(!lists.is_empty());
        assert_eq!(image.lights, lists, "chunk {c} emitters");
    }
    assert!(classes.iter().all(|&n| n > 0), "classes {classes:?}");
    assert!(
        uni_air > 0 && uni_opaque > 0 && uni_glass > 0 && glassy > 0,
        "uniform air {uni_air}, opaque {uni_opaque}, translucent {uni_glass}; {glassy} glassy"
    );
    assert!(
        emitter_chunks == 64 && on_face > 0 && inside > 0,
        "{emitter_chunks} chunks with emitters, {on_face} on brick faces, {inside} inside"
    );
}

/// The key follows the flags: a table that differs in one row's translucency keys apart.
#[test]
fn the_key_names_the_flags() {
    let a = table();
    let mut rows: Vec<Material> = a.rows()[1..].to_vec();
    rows[4].flags = RowFlags::TRANSLUCENT;
    let b: MaterialTable = rows.into_iter().collect();
    assert_eq!(b.len(), a.len());
    let (mut fa, mut fb, mut fa2) = (
        MaterialFlags::new(),
        MaterialFlags::new(),
        MaterialFlags::new(),
    );
    fa.read(&a);
    fa2.read(&a);
    fb.read(&b);
    assert_eq!(fa.key, fa2.key);
    assert_ne!(fa.key, fb.key);
    assert_ne!(fa.key, MaterialFlags::new().key);
}

/// The hook counts the bytes of its images alive and makes none past its cap: with a cap of
/// one image's bytes, the first chunk's image is made, the second chunk's refused while the
/// first is held, and made once the first is dropped; under `Inline` it makes none and
/// counts nothing.
#[test]
fn the_hook_makes_no_image_past_the_cap() {
    let table = table();
    let mut next = {
        let mut z = 0x0107_0003_u64;
        move |n: u64| {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            svet_world::hash::mix64(z) % n
        }
    };
    let chunks: Vec<Chunk> = (0..2)
        .map(|_| {
            let mut c = Chunk::uniform(AIR);
            for slot in 0..CHUNK_BRICKS {
                c.set_brick(slot, brick(&mut next));
            }
            c
        })
        .collect();
    let (a, b) = (ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0]));
    let mut flags = MaterialFlags::new();
    flags.read(&table);
    let one = SlotImage::of(a, &chunks[0], &flags).held_bytes();
    let other = SlotImage::of(b, &chunks[1], &flags).held_bytes();
    assert!(
        other <= one,
        "the second image fits the cap alone ({other} > {one})"
    );

    let off = ImageHook::new(&table, Packing::Inline, one);
    assert!(off.make(a, &chunks[0]).is_none(), "inline makes no image");
    assert_eq!(off.stats(), ImageHookStats::default());

    let hook = ImageHook::new(&table, Packing::Workers, one);
    let first = hook.make(a, &chunks[0]).expect("the first image fits");
    first.with_image(|img| assert_eq!(img, Some(&SlotImage::of(a, &chunks[0], &flags))));
    let s = hook.stats();
    assert_eq!((s.made, s.refused, s.held_bytes), (1, 0, one as u64));
    assert!(
        hook.make(b, &chunks[1]).is_none(),
        "past the cap: none made"
    );
    let s = hook.stats();
    assert_eq!((s.made, s.refused, s.held_bytes), (1, 1, one as u64));
    drop(first);
    assert_eq!(
        hook.stats().held_bytes,
        0,
        "a dropped image releases its bytes"
    );
    let second = hook
        .make(b, &chunks[1])
        .expect("made once the first is dropped");
    let s = hook.stats();
    assert_eq!(
        (s.made, s.refused, s.held_bytes, s.peak_bytes),
        (2, 1, other as u64, one as u64)
    );
    drop(second);
    hook.set_packing(Packing::Inline);
    assert!(
        hook.make(a, &chunks[0]).is_none(),
        "switched off: none made"
    );
    assert_eq!(hook.stats().made, 2);
}

/// The packing has one switch, the workers' hook: a `ChunkWork` made with no hook named packs
/// on the workers (ADR-0089's default), so a consumer who installs it gets the images; the
/// switch to `Inline` through `ChunkWork::images` stops them, and an image made before the
/// switch reads unwanted, which is what the mirror drops it by (`take_images`, `prune_images`).
#[test]
fn the_chunk_work_packs_on_the_workers_by_default_and_its_hook_is_the_one_switch() {
    use svet_world::stream::ChunkPrep as _;
    let table = table();
    let mut next = {
        let mut z = 0x1201_0002_u64;
        move |n: u64| {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            svet_world::hash::mix64(z) % n
        }
    };
    let mut chunk = Chunk::uniform(AIR);
    for slot in 0..CHUNK_BRICKS {
        chunk.set_brick(slot, brick(&mut next));
    }
    let c = ChunkCoord([0, 0, 0]);
    let image_of = |p: svet_world::stream::Prepared| {
        let p =
            p.0.downcast::<crate::bake::ChunkPrepared>()
                .unwrap_or_else(|_| panic!("ChunkWork hands back a ChunkPrepared"));
        p.image.lock().expect("unpoisoned").take()
    };

    let work = crate::bake::ChunkWork::new(&table);
    assert_eq!(work.images().packing(), Packing::Workers);
    let made = image_of(work.prepare(c, &chunk)).expect("the default packs on the workers");
    let mut flags = MaterialFlags::new();
    flags.read(&table);
    made.with_image(|img| assert_eq!(img, Some(&SlotImage::of(c, &chunk, &flags))));
    assert!(made.wanted(), "made under Workers");

    let switch = work.images().clone();
    switch.set_packing(Packing::Inline);
    assert_eq!(
        work.images().packing(),
        Packing::Inline,
        "clones share the switch"
    );
    assert!(
        !made.wanted(),
        "an image of a hook switched to Inline is not used"
    );
    assert!(
        image_of(work.prepare(c, &chunk)).is_none(),
        "switched to Inline: no image made"
    );
    assert_eq!(work.images().stats().made, 1);
}

/// The highest opaque voxel's local `z` in each 2 x 2 column of `chunk`, voxel by voxel: the
/// oracle of an image's column sheet.
fn sheet_by_voxels(chunk: &Chunk, opaque: impl Fn(MaterialId) -> bool) -> Option<Vec<u8>> {
    let mut sheet = vec![0xFFu8; super::super::columns::SHEET_CELLS];
    let mut any = false;
    for x in 0..64 {
        for y in 0..64 {
            for z in 0..64 {
                let b = (x / 8) + 8 * ((y / 8) + 8 * (z / 8));
                let l = [x % 8, y % 8, z % 8].map(|v| v as i32);
                let m = chunk.brick(b).get(svet_world::layout::index_in_brick(l));
                if opaque(m) {
                    any = true;
                    let k = x / 2 + 32 * (y / 2);
                    if sheet[k] == 0xFF || sheet[k] < z as u8 {
                        sheet[k] = z as u8;
                    }
                }
            }
        }
    }
    any.then_some(sheet)
}

/// An image carries its chunk's column sheet, the one the upload would read from the bricks:
/// a floor of opaque material 2 below local `z` 3 with a pillar of it at voxel (5, 7) up to
/// `z` 20 and a translucent (material 3) slab at `z` 30 over the rest reads 2 in every cell
/// but cell (2, 3) (index 98), which reads 20; an all-air chunk has none; and 16 seeded
/// chunks of [`brick`] read the voxel-by-voxel oracle's sheet.
#[test]
fn an_image_carries_the_column_sheet_of_its_bricks() {
    let table = table();
    let mut flags = MaterialFlags::new();
    flags.read(&table);
    let mut chunk = Chunk::uniform(AIR);
    for i in 0..CHUNK_BRICKS {
        let b = brick_of_slot(i);
        chunk.set_brick(
            i,
            Brick::from_fn(|l| {
                let v = [0, 1, 2].map(|a| b[a] * 8 + l[a]);
                if v[2] < 3 || (v[0] == 5 && v[1] == 7 && v[2] <= 20) {
                    2
                } else if v[2] == 30 {
                    3
                } else {
                    AIR
                }
            }),
        );
    }
    let image = SlotImage::of(ChunkCoord([0, 0, 0]), &chunk, &flags);
    let sheet = image.sheet.as_ref().expect("a floor is opaque");
    for (k, &t) in sheet.iter().enumerate() {
        assert_eq!(t, if k == 98 { 20 } else { 2 }, "cell {k}");
    }
    let air = SlotImage::of(ChunkCoord([0, 0, 0]), &Chunk::uniform(AIR), &flags);
    assert_eq!(air.sheet, None);

    let mut z = 0x0117_0003_u64;
    let mut next = |n: u64| {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        svet_world::hash::mix64(z) % n
    };
    for c in 0..16 {
        let mut chunk = Chunk::uniform(AIR);
        for i in 0..CHUNK_BRICKS {
            chunk.set_brick(i, brick(&mut next));
        }
        let image = SlotImage::of(ChunkCoord([c, 0, 0]), &chunk, &flags);
        let want = sheet_by_voxels(&chunk, |m| m != AIR && !table.is_translucent(m));
        assert_eq!(image.sheet.map(|s| s.to_vec()), want, "chunk {c}");
    }
}

/// Plan 0204 Phase 2 (ADR-0143): inserting `32` near-camera (`d2 <= 4`) images into a full
/// `ImagePool` evicts the `32` farthest entries with `0` near-camera refusals and keeps
/// `held_bytes <= cap` and `peak_bytes <= cap` at every step.
#[test]
fn full_image_pool_evicts_32_farthest_entries_for_near_camera_chunks() {
    let table = table();
    let mut z = 0x0204_0002_u64;
    let mut next = |n: u64| {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        svet_world::hash::mix64(z) % n
    };
    let mut template = Chunk::uniform(AIR);
    for slot in 0..CHUNK_BRICKS {
        template.set_brick(slot, brick(&mut next));
    }
    let mut flags = MaterialFlags::new();
    flags.read(&table);
    let one = SlotImage::of(ChunkCoord([0, 0, 0]), &template, &flags).held_bytes();
    const POOL_SLOTS: usize = 64;
    let cap = POOL_SLOTS * one;

    let hook = ImageHook::new(&table, Packing::Workers, cap);
    hook.set_focus(ChunkCoord([0, 0, 0]));

    // Fill the pool completely with 64 distant chunks at strictly increasing distances
    // (`x = 5..69`, `d2` in `25..=4624`).
    let mut distant: Vec<(ChunkCoord, HeldImage)> = Vec::with_capacity(POOL_SLOTS);
    for i in 0..POOL_SLOTS {
        let coord = ChunkCoord([5 + i as i32, 0, 0]);
        let h = hook
            .make(coord, &template)
            .expect("distant image fits before cap");
        distant.push((coord, h));
    }
    let st_full = hook.stats();
    assert_eq!(st_full.held_bytes, cap as u64);
    assert_eq!(st_full.refused, 0);

    // An even farther chunk (`x = 100`, `d2 = 10_000`) is refused without evicting anything.
    assert!(hook.make(ChunkCoord([100, 0, 0]), &template).is_none());
    let refused_before_near = hook.stats().refused;
    assert_eq!(refused_before_near, 1);

    // Collect 32 near-camera coords with `d2 <= 4`.
    let mut near_coords = Vec::new();
    for x in -2..=2 {
        for y in -2..=2 {
            for z in -2..=2 {
                if x * x + y * y + z * z <= 4 && near_coords.len() < 32 {
                    near_coords.push(ChunkCoord([x, y, z]));
                }
            }
        }
    }
    assert_eq!(near_coords.len(), 32);

    let mut near_held = Vec::with_capacity(32);
    for coord in near_coords {
        let h = hook
            .make(coord, &template)
            .unwrap_or_else(|| panic!("near-camera chunk {coord:?} must evict farthest"));
        let st = hook.stats();
        assert!(
            st.held_bytes <= cap as u64 && st.peak_bytes <= cap as u64,
            "pool exceeded cap: {st:?} > {cap}"
        );
        near_held.push(h);
    }
    assert_eq!(
        hook.stats().refused,
        refused_before_near,
        "0 near-camera refusals"
    );
    // Closer 32 distant entries (`x = 5..37`) remain live; farthest 32 (`x = 37..69`) evicted.
    for (i, (coord, h)) in distant.iter().enumerate() {
        if i < 32 {
            assert!(h.is_live(), "closer distant entry {i} ({coord:?}) kept");
        } else {
            assert!(
                !h.is_live(),
                "farthest distant entry {i} ({coord:?}) evicted"
            );
        }
    }
    assert!(near_held.iter().all(HeldImage::is_live));
    drop(near_held);
    drop(distant);
    assert_eq!(hook.stats().held_bytes, 0);
}

/// Plan 0204 (ADR-0143): at production caps (`>= 64 MiB`), [`ImageHook`] partitions its pool
/// across `32` coordinate-hashed mutex shards (`cap / 32` each), enforces `held_bytes <= cap`
/// and `peak_bytes <= cap` under concurrent workers, and evicts farthest-in-shard entries for
/// near-camera chunks with 0 near-camera refusals.
#[test]
fn sharded_image_pool_enforces_cap_and_evicts_farthest_per_shard() {
    let table = table();
    let mut z = 0x0204_0004_u64;
    let mut next = |n: u64| {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        svet_world::hash::mix64(z) % n
    };
    let mut template = Chunk::uniform(AIR);
    for slot in 0..CHUNK_BRICKS {
        template.set_brick(slot, brick(&mut next));
    }
    let cap = DEFAULT_IMAGE_CAP_BYTES; // 64 MiB -> 32 shards of 2 MiB each
    let hook = ImageHook::new(&table, Packing::Workers, cap);
    assert_eq!(hook.shard_count(), IMAGE_POOL_SHARDS);
    hook.set_focus(ChunkCoord([0, 0, 0]));

    // Saturate shards with distant chunks (`d2 >= 100`), then verify near-camera chunks
    // (`d2 <= 4`) always evict farthest-in-shard with 0 refusals and held_bytes <= cap.
    let mut distant = Vec::new();
    for x in 10..42i32 {
        for y in 0..16i32 {
            if let Some(h) = hook.make(ChunkCoord([x, y, 0]), &template) {
                distant.push(h);
            }
        }
    }
    let st_after_far = hook.stats();
    assert!(st_after_far.held_bytes <= cap as u64);
    assert!(st_after_far.peak_bytes <= cap as u64);
    let refused_before_near = st_after_far.refused;

    let mut near = Vec::new();
    for x in -2..=2 {
        for y in -2..=2 {
            for z in -2..=2 {
                if x * x + y * y + z * z <= 4 {
                    let h = hook
                        .make(ChunkCoord([x, y, z]), &template)
                        .expect("near chunk evicts farthest-in-shard");
                    near.push(h);
                }
            }
        }
    }
    assert_eq!(hook.stats().refused, refused_before_near);
    assert!(hook.stats().held_bytes <= cap as u64);
    assert!(hook.stats().peak_bytes <= cap as u64);
    for h in &mut near {
        assert!(h.take().is_some(), "near chunk image remains live");
    }
    drop(near);
    drop(distant);
    assert_eq!(hook.stats().held_bytes, 0);
}
