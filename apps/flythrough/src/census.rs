//! Counts over a world's chunks: the bricks by kind, the RAM a chunk holds and a hash of
//! chunks' voxels.

use svet_world::hash::Fnv1a;
use svet_world::{
    ChunkCoord, World, layout::BRICK_VOXELS, layout::Brick, layout::Chunk, lod::ChunkMips,
};

/// The 27-counts of the 512 voxels of brick `slot` of the chunk at the centre of `around`
/// (the 27 chunks around it, index `(dx + 1) + 3 (dy + 1) + 9 (dz + 1)`, `None` read as air),
/// voxel order `x + 8 y + 64 z`, and the brick's surface (its solid voxels with an air face
/// neighbour, bit `i % 64` of word `i / 64`); `None` when the brick and its 26 neighbours are
/// all uniform and all solid or all air (every count 27 or 0, no surface).
pub fn brick_counts(
    around: &[Option<&Chunk>; 27],
    slot: usize,
) -> Option<([u8; BRICK_VOXELS], [u64; 8])> {
    let l = svet_world::layout::brick_of_slot(slot);
    // The 27 bricks around, as their solid bits; `kinds` says whether all are one uniform kind.
    let mut bits = [[0u64; 8]; 27];
    let (mut any_solid, mut any_air, mut any_full) = (false, false, false);
    for (k, out) in bits.iter_mut().enumerate() {
        let d = [k as i32 % 3 - 1, (k as i32 / 3) % 3 - 1, k as i32 / 9 - 1];
        let b = [0, 1, 2].map(|a| l[a] + d[a]);
        let cd = b.map(|v| v.div_euclid(8));
        let ci = ((cd[0] + 1) + 3 * (cd[1] + 1) + 9 * (cd[2] + 1)) as usize;
        let brick =
            around[ci].map(|c| c.brick(svet_world::layout::brick_slot(b.map(|v| v.rem_euclid(8)))));
        match brick {
            None | Some(Brick::Uniform(svet_world::AIR)) => any_air = true,
            Some(Brick::Uniform(_)) => {
                any_solid = true;
                *out = [u64::MAX; 8];
            }
            Some(b @ Brick::Full(_)) => {
                any_full = true;
                *out = b.solid_bits();
            }
        }
    }
    if !any_full && !(any_solid && any_air) {
        return None;
    }
    // The occupancy of the brick and a one-voxel shell, 10^3, cell c at voxel c - 1.
    let mut occ = [0u8; 1000];
    for z in 0..10i32 {
        for y in 0..10i32 {
            for x in 0..10i32 {
                let v = [x - 1, y - 1, z - 1];
                let d = v.map(|c| c.div_euclid(8));
                let k = ((d[0] + 1) + 3 * (d[1] + 1) + 9 * (d[2] + 1)) as usize;
                let lv = v.map(|c| c.rem_euclid(8));
                let on = (bits[k][lv[2] as usize] >> (lv[0] + 8 * lv[1])) & 1;
                occ[(x + 10 * (y + 10 * z)) as usize] = on as u8;
            }
        }
    }
    // Separable box sums: along x (8 x 10 x 10), y (8 x 8 x 10), z (8 x 8 x 8).
    let mut sx = [0u8; 800];
    for z in 0..10 {
        for y in 0..10 {
            for x in 0..8 {
                let i = x + 10 * (y + 10 * z);
                sx[x + 8 * (y + 10 * z)] = occ[i] + occ[i + 1] + occ[i + 2];
            }
        }
    }
    let mut sy = [0u8; 640];
    for z in 0..10 {
        for y in 0..8 {
            for x in 0..8 {
                let i = x + 8 * (y + 10 * z);
                sy[x + 8 * (y + 8 * z)] = sx[i] + sx[i + 8] + sx[i + 16];
            }
        }
    }
    let mut out = [0u8; BRICK_VOXELS];
    let mut surface = [0u64; 8];
    for (i, c) in out.iter_mut().enumerate() {
        *c = sy[i] + sy[i + 64] + sy[i + 128];
        let (x, y, z) = (i % 8 + 1, (i / 8) % 8 + 1, i / 64 + 1);
        let at = |x: usize, y: usize, z: usize| occ[x + 10 * (y + 10 * z)];
        if at(x, y, z) == 1
            && (at(x - 1, y, z)
                & at(x + 1, y, z)
                & at(x, y - 1, z)
                & at(x, y + 1, z)
                & at(x, y, z - 1)
                & at(x, y, z + 1))
                == 0
        {
            surface[i / 64] |= 1 << (i % 64);
        }
    }
    Some((out, surface))
}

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
