//! The porous rule's fixed vector (ADR-0114): a 32³ cube kept at 96 of 256 by a seeded hash,
//! reduced under `MipRule::Porous`, and the solid cells per level with an FNV-1a hash of the
//! three levels' bytes. The path is integer (the hash, the counts, the majority), so the same
//! constants hold on every platform; CI asserts them on its Linux and Windows arms.

use svet_world::lod::{MipRule, cube_levels};
use svet_world::*;

/// The cube `clip.rs`'s share test reduces.
fn sample() -> Vec<MaterialId> {
    (0..32 * 32 * 32)
        .map(|i| {
            let p = [i % 32, i / 32 % 32, i / 1024];
            if svet_world::hash::hash3(0x5A17, p) % 256 < 96 {
                4
            } else {
                AIR
            }
        })
        .collect()
}

/// FNV-1a over the levels' materials as little-endian bytes.
fn fnv(levels: &[Vec<MaterialId>; 3]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in levels.iter().flatten().flat_map(|m| m.to_le_bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The sample reduces to 1480, 181 and 20 solid cells, the bytes to the pinned hash.
#[test]
fn the_porous_vector_holds() {
    let levels = cube_levels(&sample(), 32, MipRule::Porous);
    let counts = levels
        .each_ref()
        .map(|l| l.iter().filter(|&&m| m != AIR).count());
    assert_eq!(counts, [1480, 181, 20]);
    assert_eq!(fnv(&levels), 0xd86e_f0f2_429d_58a1, "{:#x}", fnv(&levels));
}
