//! Counts over a world's chunks: the bricks by kind, the RAM a chunk holds and a hash of
//! chunks' voxels.

use svet_world::hash::Fnv1a;
use svet_world::{
    ChunkCoord, World, layout::BRICK_VOXELS, layout::Brick, layout::Chunk, lod::ChunkMips,
};

/// FNV-1a 64 over the voxels of the resident chunks `coords`, in the given order: each as its
/// coordinate (three little-endian `i32`), then its bricks in slot order with voxels x-fastest
/// as little-endian `u16`, a `Uniform` brick expanded. `None` if one is not resident.
pub fn chunks_hash(world: &World, coords: &[ChunkCoord]) -> Option<u64> {
    let mut h = Fnv1a::default();
    for c in coords {
        for v in c.0 {
            h.write(&v.to_le_bytes());
        }
        let chunk = world.store().get(*c)?;
        let chunk = chunk
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for b in chunk.bricks() {
            for i in 0..BRICK_VOXELS {
                h.write(&b.get(i).to_le_bytes());
            }
        }
    }
    Some(h.finish())
}

/// RAM a resident full chunk holds: its slot array and the class boxes of its `Full` bricks.
pub fn chunk_ram(chunk: &Chunk) -> u64 {
    let payload: usize = chunk.bricks().iter().map(Brick::payload_bytes).sum();
    (size_of::<Chunk>() + payload) as u64
}

/// RAM a LOD-only chunk holds: its 73 mip-brick slots and the class boxes of its `Full` ones.
pub fn mips_ram(mips: &ChunkMips) -> u64 {
    let slots: usize = svet_world::lod::MIP_BRICKS.iter().sum();
    let payload: usize = (1..=svet_world::lod::MIP_LEVELS)
        .flat_map(|n| mips.level(n))
        .map(Brick::payload_bytes)
        .sum();
    (size_of::<ChunkMips>() + slots * size_of::<Brick>() + payload) as u64
}
