//! Cross-thread `1`-worker vs `4`-worker determinism verification and canonical 64-bit hash
//! pins for `NotreDameSource` near chunks (`chunk`) and coarse clip levels `1..3`
//! (`coarse_chunk`) across site/masonry, *"La Foret"* oak carpentry, metallic lead roof,
//! dormer lucarnes and the `96 m` crossing *fleche* (`Plan 0177 Phase 4`, `Plan 0178 Phase 4`).

use std::sync::Arc;

use notre_dame::{NotreDameSource, materials};
use svet_world::{
    ChunkExtent, StreamConfig, Streamer, VoxelCoord, World,
    layout::{Brick, CHUNK_BRICKS, Chunk},
    lod::{ClipChunk, ClipResidency, MipRule},
    persist::PersistConfig,
    stream::Residency,
};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[inline]
fn mix_u64(mut h: u64, v: u64) -> u64 {
    for b in v.to_le_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

fn hash_chunk(mut h: u64, chunk: &Chunk) -> u64 {
    for slot in 0..CHUNK_BRICKS {
        match chunk.brick(slot) {
            &Brick::Uniform(m) => {
                h = mix_u64(h, 0x0100_0000 | u64::from(m));
            }
            Brick::Full(packed) => {
                h = mix_u64(h, 0x0200_0000);
                for i in 0..512 {
                    h = mix_u64(h, u64::from(packed.get(i)));
                }
            }
        }
    }
    h
}

fn hash_world_store_and_clips(world: &World) -> (u64, u64) {
    let mut near_h = FNV_OFFSET;
    for coord in world.store().coords() {
        for c in coord.0 {
            near_h = mix_u64(near_h, c as i64 as u64);
        }
        let arc = world.store().get(coord).expect("coord came from coords()");
        let guard = arc.read();
        near_h = hash_chunk(near_h, &guard);
    }

    let mut clip_h = FNV_OFFSET;
    for at in world.clip_coords() {
        clip_h = mix_u64(clip_h, u64::from(at.level));
        for c in at.chunk.0 {
            clip_h = mix_u64(clip_h, c as i64 as u64);
        }
        let arc = world.clip(at).expect("clip coord came from clip_coords()");
        match arc.as_ref() {
            &ClipChunk::Uniform(m) => {
                clip_h = mix_u64(clip_h, 0x1100_0000 | u64::from(m));
            }
            &ClipChunk::Uploaded { non_empty } => {
                clip_h = mix_u64(clip_h, 0x3300_0000 | u64::from(non_empty));
            }
            ClipChunk::Cells(chunk) => {
                clip_h = mix_u64(clip_h, 0x2200_0000);
                clip_h = hash_chunk(clip_h, chunk);
            }
        }
    }
    (near_h, clip_h)
}

#[test]
fn one_thread_and_four_thread_chunk_and_clip_hashes_match_and_pin_vector() {
    let src = NotreDameSource::standalone(1);
    let table = materials();
    assert!(
        table.len() <= 238,
        "Plan 0224 budget requires <= 238 total rows <= 256 (got {})",
        table.len()
    );
    let total_vox_bytes: usize = notre_dame::RAW_PREFAB_ASSETS
        .iter()
        .map(|(_, b)| b.len())
        .sum();
    assert!(
        total_vox_bytes < 5 * 1024 * 1024,
        "committed .vox bytes ({total_vox_bytes}) must stay < 5 MiB"
    );
    assert!(
        src.sculpture_manifest().library.total_ram_bytes() < 16 * 1024 * 1024,
        "runtime Prefab RAM must stay < 16 MiB"
    );

    // 1. Direct `World::generate_with_threads` (`1` vs `4` threads) + `generate_clip` (`1..=3`)
    // across West Rose, Nave sexpartite vaults, flying buttresses and Petit Bras Seine water.
    let near_ext = ChunkExtent::new([-1, -2, -2], [3, 3, 11]);
    let clip_ext = ChunkExtent::new([-2, -2, -1], [2, 2, 2]);

    let build_direct = |threads: usize| -> (u64, u64) {
        let w = World::generate_with_threads(near_ext, &src, &table, threads).with_voxel_size(0.05);
        for level in 1..=3u8 {
            w.generate_clip(level, clip_ext, MipRule::AnySolid, &src, threads);
        }
        hash_world_store_and_clips(&w)
    };

    let (near_1, clip_1) = build_direct(1);
    let (near_4, clip_4) = build_direct(4);
    assert_eq!(
        near_1, near_4,
        "1-thread vs 4-thread near chunk hash mismatch"
    );
    assert_eq!(
        clip_1, clip_4,
        "1-thread vs 4-thread clip L1..3 hash mismatch"
    );
    assert_eq!(
        (near_1, clip_1),
        (0x9877_d1e7_5953_e564, 0x27f3_2aa6_a8a2_ac9b),
        "pinned near/clip L1..3 hash drifted: near={near_1:#018x}, clip={clip_1:#018x}"
    );

    // 2. Live multi-worker `Streamer` (`workers: 1` vs `workers: 4`) streaming near `5 cm` chunks
    // AND coarse clip levels `1..3` simultaneously around `(480, 0, 120)`.
    let build_streamed = |workers: usize| -> (u64, u64) {
        let (writer, mut residency) = World::new(&table).with_voxel_size(0.05).into_writer();
        let world = Arc::clone(writer.world());
        let cfg = StreamConfig {
            residency: Residency {
                r_full: 2,
                r_lod: 2,
                hysteresis: 1,
                clip: Some(ClipResidency {
                    levels: 3,
                    r_clip: 2,
                    r_clip_inner: None,
                    hysteresis: 1,
                    rule: MipRule::AnySolid,
                }),
            },
            workers,
            persist: PersistConfig::default(),
        };
        let mut streamer = Streamer::new(Arc::new(src.clone()), cfg);
        let focus = VoxelCoord([480, 0, 120]);
        streamer.update(&[focus]);
        let _ = streamer.wait_idle(&mut residency);
        hash_world_store_and_clips(&world)
    };

    let (s_near_1, s_clip_1) = build_streamed(1);
    let (s_near_4, s_clip_4) = build_streamed(4);
    assert_eq!(
        s_near_1, s_near_4,
        "Streamer 1-worker vs 4-worker near chunk hash mismatch"
    );
    assert_eq!(
        s_clip_1, s_clip_4,
        "Streamer 1-worker vs 4-worker clip L1..3 hash mismatch"
    );
}

#[test]
fn one_thread_and_four_thread_carpentry_roof_and_fleche_hashes_match_and_pin() {
    let src = NotreDameSource::standalone(1);
    let table = materials();

    // Superstructure slice (`Plan 0178 Phase 4`): `1`-thread vs `4`-thread hashes across
    // *"La Foret"* oak carpentry + catwalk + dormer lucarnes + metallic lead roof (`[7,-2,10]..[8,2,14]`)
    // AND the `96 m` crossing *fleche* (`[22,-1,13]..[23,1,31]` near + L1..3 coarse spire).
    let attic_ext = ChunkExtent::new([7, -2, 10], [8, 2, 14]);
    let fleche_ext = ChunkExtent::new([22, -1, 13], [23, 1, 31]);
    let build_super = |threads: usize| -> (u64, u64, u64) {
        let w_attic =
            World::generate_with_threads(attic_ext, &src, &table, threads).with_voxel_size(0.05);
        let (attic_h, _) = hash_world_store_and_clips(&w_attic);

        let w_fleche =
            World::generate_with_threads(fleche_ext, &src, &table, threads).with_voxel_size(0.05);
        w_fleche.generate_clip(
            1,
            ChunkExtent::new([11, -1, 6], [12, 1, 16]),
            MipRule::AnySolid,
            &src,
            threads,
        );
        w_fleche.generate_clip(
            2,
            ChunkExtent::new([5, -1, 3], [6, 1, 8]),
            MipRule::AnySolid,
            &src,
            threads,
        );
        w_fleche.generate_clip(
            3,
            ChunkExtent::new([2, -1, 1], [3, 1, 4]),
            MipRule::AnySolid,
            &src,
            threads,
        );
        let (fleche_near_h, fleche_clip_h) = hash_world_store_and_clips(&w_fleche);
        (attic_h, fleche_near_h, fleche_clip_h)
    };

    let (attic_1, fl_near_1, fl_clip_1) = build_super(1);
    let (attic_4, fl_near_4, fl_clip_4) = build_super(4);
    assert_eq!(
        attic_1, attic_4,
        "1-thread vs 4-thread carpentry/roof hash mismatch"
    );
    assert_eq!(
        fl_near_1, fl_near_4,
        "1-thread vs 4-thread fleche near hash mismatch"
    );
    assert_eq!(
        fl_clip_1, fl_clip_4,
        "1-thread vs 4-thread fleche clip L1..3 hash mismatch"
    );
    assert_eq!(
        (attic_1, fl_near_1, fl_clip_1),
        (
            0xd084_a4d0_d636_0258,
            0xc631_5947_67f8_8ece,
            0xb6b4_b3ab_1b2b_11a4
        ),
        "pinned super hash drifted: attic={attic_1:#018x}, fl_near={fl_near_1:#018x}, fl_clip={fl_clip_1:#018x}"
    );
}

/// Plan 0223 Phase 3 Done-when:
/// `1`-thread vs `4`-thread deterministic generation and canonical hash pin across the
/// South-pier Lacordaire Pulpit + side-arcade chandeliers, stepped Crossing Sanctuary +
/// Touret bronze altar + *Vierge du Pilier* / St. Denis, and 14th-century polychrome Choir
/// Screen + kneeling Louis XIII & Louis XIV + High Altar *Pietà* & gilded cross.
#[test]
fn one_thread_and_four_thread_sanctuary_pulpit_and_choir_screen_hashes_match_and_pin() {
    let src = NotreDameSource::standalone(1);
    let table = materials();

    let pulpit_ext = ChunkExtent::new([13, -3, -1], [15, 3, 3]);
    let crossing_ext = ChunkExtent::new([20, -3, -1], [25, 3, 2]);
    let choir_apse_ext = ChunkExtent::new([25, -2, -1], [35, 3, 3]);

    let build = |threads: usize| -> (u64, u64, u64, u64) {
        let w_pulpit =
            World::generate_with_threads(pulpit_ext, &src, &table, threads).with_voxel_size(0.05);
        let (pulpit_h, _) = hash_world_store_and_clips(&w_pulpit);

        let w_cross =
            World::generate_with_threads(crossing_ext, &src, &table, threads).with_voxel_size(0.05);
        let (cross_h, _) = hash_world_store_and_clips(&w_cross);

        let w_choir = World::generate_with_threads(choir_apse_ext, &src, &table, threads)
            .with_voxel_size(0.05);
        w_choir.generate_clip(
            1,
            ChunkExtent::new([10, -2, -1], [18, 2, 2]),
            MipRule::AnySolid,
            &src,
            threads,
        );
        w_choir.generate_clip(
            2,
            ChunkExtent::new([5, -1, -1], [9, 1, 1]),
            MipRule::AnySolid,
            &src,
            threads,
        );
        let (choir_h, choir_clip_h) = hash_world_store_and_clips(&w_choir);
        (pulpit_h, cross_h, choir_h, choir_clip_h)
    };

    let h1 = build(1);
    let h4 = build(4);
    assert_eq!(
        h1, h4,
        "1-thread vs 4-thread pulpit/crossing/choir hash mismatch: 1T={h1:#x?}, 4T={h4:#x?}"
    );
    assert_eq!(
        h1,
        (
            0x2e5f_8486_328b_b523,
            0x9695_b75f_ceb2_9bf4,
            0x50ad_751c_1841_3b85,
            0x6a08_5821_f0a5_aaf6,
        ),
        "pinned pulpit/crossing/choir hash drifted: {h1:#018x?}"
    );
}

/// Plan 0201 Phase 3: `NotreDameSource` evaluates continuous Seine water
/// (`SEINE_WATER_Z = -110`), quays and Left/Right Bank Parisian massing out to `+-42,000`
/// `5 cm` voxels (`2.1 km`) across `column`, `chunk` and `coarse_chunk` (`1..=5`).
#[test]
fn paris_basin_21km_seine_quays_and_five_level_coarse_consistency() {
    use notre_dame::{
        PARVIS_Z, QUAY_PARAPET_Z, SEINE_WATER_Z, bank_quay_y, island_y_bounds, site_column,
    };
    use svet_world::WorldSource;
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // Open Seine river channel extends continuously west (`-42,000`) and east past Ile
    // Saint-Louis (`+24,000`, `+42,000`), bordered by stone quay parapets and Parisian bank
    // Mansard blocks across the full `+-42,000` (`2.1 km`) basin.
    for x in [-42_000, -24_000, 24_000, 42_000] {
        assert!(
            island_y_bounds(x).is_none(),
            "open Seine channel expected at x={x}"
        );
        let (y_left, y_right) = bank_quay_y(x);
        assert!(y_right - y_left >= 4_000, "Seine channel width at x={x}");

        let river = site_column(x, (y_left + y_right) / 2);
        assert_eq!(river.water_z, SEINE_WATER_Z, "Seine water_z at x={x}");
        assert!(
            river.ground_z < SEINE_WATER_Z,
            "Seine bed below water at x={x}"
        );
        assert_eq!(
            src.material([x, (y_left + y_right) / 2, SEINE_WATER_Z - 1]),
            rows.water
        );
        assert_eq!(
            src.material([x, (y_left + y_right) / 2, SEINE_WATER_Z]),
            svet_world::AIR
        );

        // Quay parapets border both Left and Right Banks.
        assert_eq!(site_column(x, y_left - 4).ground_z, QUAY_PARAPET_Z);
        assert_eq!(site_column(x, y_right + 4).ground_z, QUAY_PARAPET_Z);

        // Left Bank (`y <= -40,000`) and Right Bank (`y >= +40,000`) hold Parisian courtyard blocks.
        let mut saw_left_bldg = false;
        let mut saw_right_bldg = false;
        for dy in (0..1_200).step_by(80) {
            for dx in (0..1_200).step_by(80) {
                let lc = site_column(x + dx, -40_000 - dy);
                if lc.bldg_roof_z > PARVIS_Z + 300 {
                    saw_left_bldg = true;
                }
                let rc = site_column(x + dx, 40_000 + dy);
                if rc.bldg_roof_z > PARVIS_Z + 300 {
                    saw_right_bldg = true;
                }
            }
        }
        assert!(
            saw_left_bldg,
            "Left Bank Parisian massing missing near x={x}"
        );
        assert!(
            saw_right_bldg,
            "Right Bank Parisian massing missing near x={x}"
        );
    }

    // `coarse_chunk` fills clip levels `1..=5` across the `+-42,000` span with Seine water,
    // quays and bank roofs.
    let find_roof = |x0: i32, y0: i32| -> [i32; 3] {
        for dy in (0..1_200).step_by(32) {
            for dx in (0..1_200).step_by(32) {
                let c = site_column(x0 + dx, y0 + dy);
                if c.bldg_roof_z > PARVIS_Z + 300 {
                    return [x0 + dx, y0 + dy, c.bldg_roof_z - 8];
                }
            }
        }
        panic!("no Parisian roof near ({x0}, {y0})");
    };
    let left_roof = find_roof(-36_000, -36_000);
    let right_roof = find_roof(36_000, 36_000);
    let mut out = svet_world::layout::Chunk::uniform(svet_world::AIR);
    for level in 1..=svet_world::lod::CLIP_LEVELS {
        let e = 1i32 << level;
        let span = svet_world::CHUNK_EDGE * e;
        let mut saw_water = false;
        let mut saw_slate = false;
        for vp in [
            [-40_000, 500, SEINE_WATER_Z - e],
            [40_000, 500, SEINE_WATER_Z - e],
            left_roof,
            right_roof,
        ] {
            let cc = vp.map(|v| v.div_euclid(span));
            let fill = src.coarse_chunk(
                svet_world::lod::ClipCoord::new(level, cc),
                MipRule::AnySolid,
                &mut out,
            );
            match fill {
                svet_world::lod::ClipFill::Uniform(m) => {
                    saw_water |= m == rows.water;
                    saw_slate |= m == rows.slate;
                }
                svet_world::lod::ClipFill::Cells => {
                    for b in out.bricks() {
                        match b {
                            &svet_world::layout::Brick::Uniform(m) => {
                                saw_water |= m == rows.water;
                                saw_slate |= m == rows.slate;
                            }
                            svet_world::layout::Brick::Full(_) => {
                                for i in 0..512 {
                                    let m = b.get(i);
                                    saw_water |= m == rows.water;
                                    saw_slate |= m == rows.slate;
                                }
                            }
                        }
                    }
                }
                svet_world::lod::ClipFill::Unsupported => panic!("coarse_chunk unsupported"),
            }
        }
        assert!(saw_water, "L{level} missing 2.1 km Seine water");
        assert!(saw_slate, "L{level} missing 2.1 km Paris bank slate roofs");
    }
}
