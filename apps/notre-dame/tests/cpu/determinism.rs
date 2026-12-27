//! Cross-thread `1`-worker vs `4`-worker determinism verification and canonical 64-bit hash
//! pin for `NotreDameSource` near chunks (`chunk`) and coarse clip levels `1..3`
//! (`coarse_chunk`, `Plan 0177 Phase 4`).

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
        let guard = arc.read().expect("chunk lock unpoisoned");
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

    // 1. Direct `World::generate_with_threads` (`1` vs `4` threads) + `generate_clip` (`1..=3`)
    // across a representative slice spanning West Rose, Nave sexpartite vaults, flying buttresses
    // and Petit Bras Seine water.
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
        near_1, 0x1fb8_c0e9_d14e_ac12,
        "pinned near chunk hash drifted"
    );
    assert_eq!(
        clip_1, 0x9d1d_b96a_6e89_2682,
        "pinned clip L1..3 hash drifted"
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
                    hysteresis: 1,
                    rule: MipRule::AnySolid,
                }),
            },
            workers,
            persist: PersistConfig::default(),
        };
        let mut streamer = Streamer::new(Arc::new(src), cfg);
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
