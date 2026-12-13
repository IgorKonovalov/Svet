//! [`Prefab::levels`] tile by tile (its docs): the cube of [`level_cube`] reduced in tiles of
//! [`LEVEL_TILE`] voxels with an apron of [`LEVEL_APRON`], the cells kept in a sparse builder.

use super::{BrickRef, PREFAB_BRICK_EDGE, Prefab};
use crate::grow::SparseBricks;
use crate::material::{AIR, MaterialId};
use crate::mips::{MipRule, cube_levels_at};

/// A tile's core edge in voxels.
pub const LEVEL_TILE: i32 = 64;

/// The voxels read around a tile's core: the half rule's exposure reads one cell further at
/// each of three levels (1 + 2 + 4 voxels), rounded up to a brick so the tile stays aligned.
pub const LEVEL_APRON: i32 = 8;

/// The stand-in ground: the highest id, so a tie goes to the prefab's material.
pub(super) const GROUND: MaterialId = MaterialId::MAX;

/// A solid past the cube's edge: it joins no cell inside the cube and hides its neighbour's
/// face, as the cube's boundary does.
const OUTSIDE: MaterialId = MaterialId::MAX - 1;

/// The lattice offset of level `n` (the anchor in the middle of a cell in x and y and on a
/// cell's floor in z) and the edge of the cube holding the offset box, a multiple of 8.
pub(super) fn level_cube(size: [u32; 3], anchor: [i32; 3], n: u8) -> ([i32; 3], i32) {
    let e = 1i32 << n;
    let o = [
        (e / 2 - anchor[0]).rem_euclid(8),
        (e / 2 - anchor[1]).rem_euclid(8),
        (-anchor[2]).rem_euclid(8),
    ];
    let s = size.map(|v| v as i32);
    let edge = (0..3).map(|k| s[k] + o[k]).max().unwrap_or(0).max(1);
    (o, (edge + 7) / 8 * 8)
}

/// Whether any brick of `p` meeting the local inclusive box `a..=b` writes something.
fn writes_in(p: &Prefab, a: [i32; 3], b: [i32; 3]) -> bool {
    let e = PREFAB_BRICK_EDGE as i32;
    let s = p.size().map(|v| v as i32);
    let lo = [0, 1, 2].map(|k| a[k].max(0));
    let hi = [0, 1, 2].map(|k| b[k].min(s[k] - 1));
    if (0..3).any(|k| lo[k] > hi[k]) {
        return false;
    }
    for z in lo[2] / e..=hi[2] / e {
        for y in lo[1] / e..=hi[1] / e {
            for x in lo[0] / e..=hi[0] / e {
                match p.brick([x, y, z].map(|v| v as u32)) {
                    BrickRef::Uniform(_, false) => {}
                    _ => return true,
                }
            }
        }
    }
    false
}

/// [`Prefab::levels`]: one tiled pass over every level's cube.
///
/// Each level's lattice offset differs in x and y (`2^(n-1)` of the anchor), so each level
/// reduces its own cube; the three passes share the tile buffer.
pub(super) fn levels_tiled(
    p: &Prefab,
    anchor: [i32; 3],
    rule: MipRule,
) -> [Option<(Prefab, [i32; 3])>; 3] {
    let mut buf = vec![AIR; ((LEVEL_TILE + 2 * LEVEL_APRON) as usize).pow(3)];
    [1u8, 2, 3].map(|n| level_tiled(p, anchor, rule, n, &mut buf))
}

fn level_tiled(
    p: &Prefab,
    anchor: [i32; 3],
    rule: MipRule,
    n: u8,
    buf: &mut [MaterialId],
) -> Option<(Prefab, [i32; 3])> {
    let (o, edge) = level_cube(p.size(), anchor, n);
    let r = LEVEL_TILE + 2 * LEVEL_APRON;
    let c_edge = edge >> n;
    let mut cells = SparseBricks::new([0; 3], [c_edge as u32; 3]);
    let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
    let tiles = (edge + LEVEL_TILE - 1) / LEVEL_TILE;
    for tz in 0..tiles {
        for ty in 0..tiles {
            for tx in 0..tiles {
                let core = [tx, ty, tz].map(|t| t * LEVEL_TILE);
                let r0 = core.map(|c| c - LEVEL_APRON);
                // The region in the prefab's frame: cube voxel c is local voxel c - o.
                let la = [0, 1, 2].map(|k| r0[k] - o[k]);
                let lb = [0, 1, 2].map(|k| la[k] + r - 1);
                if !writes_in(p, la, lb) {
                    continue;
                }
                let mut i = 0;
                for z in 0..r {
                    for y in 0..r {
                        for x in 0..r {
                            let c = [r0[0] + x, r0[1] + y, r0[2] + z];
                            buf[i] = if c.iter().any(|&v| !(0..edge).contains(&v)) {
                                OUTSIDE
                            } else {
                                let l = [0, 1, 2].map(|k| c[k] - o[k]);
                                match p.get(l) {
                                    Some(m) => m,
                                    None if l[2] <= anchor[2] => GROUND,
                                    None => AIR,
                                }
                            };
                            i += 1;
                        }
                    }
                }
                let levels = cube_levels_at(buf, r, rule, r0);
                let level = &levels[usize::from(n - 1)];
                let le = r >> n;
                let a = LEVEL_APRON >> n;
                let c0 = core.map(|c| c >> n);
                let span = [0, 1, 2].map(|k| (LEVEL_TILE.min(edge - core[k])) >> n);
                for z in 0..span[2] {
                    for y in 0..span[1] {
                        for x in 0..span[0] {
                            let t = [a + x, a + y, a + z];
                            let m = level[(t[0] + le * (t[1] + le * t[2])) as usize];
                            if matches!(m, AIR | GROUND) {
                                continue;
                            }
                            let c = [c0[0] + x, c0[1] + y, c0[2] + z];
                            cells.set(c, m);
                            lo = [0, 1, 2].map(|k| lo[k].min(c[k]));
                            hi = [0, 1, 2].map(|k| hi[k].max(c[k]));
                        }
                    }
                }
            }
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32);
    let prefab = cells.prefab(lo, size);
    let origin = [0, 1, 2].map(|k| anchor[k] + o[k] - (lo[k] << n));
    Some((prefab, origin))
}
