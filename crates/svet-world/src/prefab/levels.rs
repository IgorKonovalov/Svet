//! [`Prefab::levels`] tile by tile (its docs): the cube of [`level_cube`] reduced in tiles of
//! [`LEVEL_TILE`] voxels with an apron of [`LEVEL_APRON`], the cells kept in a sparse builder.

use super::{BrickRef, PREFAB_BRICK_EDGE, Prefab};
use crate::grow::SparseBricks;
use crate::material::{AIR, MaterialId};
use crate::mips::{MipRule, cube_level_at};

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
/// cell's floor in z), the per-axis box `[sx, sy, sz]` rounded up to 8 holding the offset
/// prefab, and the enclosing cube's edge (`max(sx, sy, sz)`).
fn level_box(size: [u32; 3], anchor: [i32; 3], n: u8) -> ([i32; 3], [i32; 3], i32) {
    let e = 1i32 << n;
    let o = [
        (e / 2 - anchor[0]).rem_euclid(8),
        (e / 2 - anchor[1]).rem_euclid(8),
        (-anchor[2]).rem_euclid(8),
    ];
    let s = size.map(|v| v as i32);
    let bound = [0, 1, 2].map(|k| ((s[k] + o[k]).max(1) + 7) / 8 * 8);
    let edge = bound[0].max(bound[1]).max(bound[2]);
    (o, bound, edge)
}

/// The lattice offset of level `n` (the anchor in the middle of a cell in x and y and on a
/// cell's floor in z) and the edge of the cube holding the offset box, a multiple of 8.
pub(super) fn level_cube(size: [u32; 3], anchor: [i32; 3], n: u8) -> ([i32; 3], i32) {
    let (o, _, edge) = level_box(size, anchor, n);
    (o, edge)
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

/// [`Prefab::levels`]: one tiled pass over each level's non-cubic `[sx, sy, sz]` box.
///
/// Each level's lattice offset differs in x and y (`2^(n-1)` of the anchor), so each level
/// reduces its own box; the three passes share the tile buffer and stop `cube_level_at` at
/// depth `n`. Only [`MipRule::Half`] reads neighbour exposure across the tile edge, so
/// [`MipRule::AnySolid`] and [`MipRule::Porous`] run with zero apron.
pub(super) fn levels_tiled(
    p: &Prefab,
    anchor: [i32; 3],
    rule: MipRule,
) -> [Option<(Prefab, [i32; 3])>; 3] {
    let apron = if rule == MipRule::Half {
        LEVEL_APRON
    } else {
        0
    };
    let r = LEVEL_TILE + 2 * apron;
    let mut buf = vec![AIR; (r * r * r) as usize];
    [1u8, 2, 3].map(|n| level_tiled(p, anchor, rule, n, apron, &mut buf))
}

fn level_tiled(
    p: &Prefab,
    anchor: [i32; 3],
    rule: MipRule,
    n: u8,
    apron: i32,
    buf: &mut [MaterialId],
) -> Option<(Prefab, [i32; 3])> {
    let (o, bound, edge) = level_box(p.size(), anchor, n);
    let r = LEVEL_TILE + 2 * apron;
    let c_bound = bound.map(|b| (b >> n) as u32);
    let mut cells = SparseBricks::new([0; 3], c_bound);
    let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
    let tiles = bound.map(|b| (b + LEVEL_TILE - 1) / LEVEL_TILE);
    for tz in 0..tiles[2] {
        for ty in 0..tiles[1] {
            for tx in 0..tiles[0] {
                let core = [tx, ty, tz].map(|t| t * LEVEL_TILE);
                let r0 = core.map(|c| c - apron);
                // The region in the prefab's frame: cube voxel c is local voxel c - o.
                let la = [0, 1, 2].map(|k| r0[k] - o[k]);
                let lb = [0, 1, 2].map(|k| la[k] + r - 1);
                if !writes_in(p, la, lb) {
                    continue;
                }
                fill_tile(p, anchor, o, edge, r0, r, buf);
                let level = cube_level_at(buf, r, rule, r0, n);
                let le = r >> n;
                let a = apron >> n;
                let c0 = core.map(|c| c >> n);
                let span = [0, 1, 2].map(|k| (LEVEL_TILE.min(bound[k] - core[k])) >> n);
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

/// Fills an `r`³ tile buffer starting at cube coordinate `r0`. Voxels outside the enclosing
/// `0..edge` cube are marked [`OUTSIDE`] so [`MipRule::Half`] matches [`Prefab::levels_cube`]'s
/// boundary exposure even along axes shorter than `edge`.
fn fill_tile(
    p: &Prefab,
    anchor: [i32; 3],
    o: [i32; 3],
    edge: i32,
    r0: [i32; 3],
    r: i32,
    buf: &mut [MaterialId],
) {
    let mut i = 0;
    for z in 0..r {
        let cz = r0[2] + z;
        let z_out = !(0..edge).contains(&cz);
        let lz = cz - o[2];
        let fallback = if lz <= anchor[2] { GROUND } else { AIR };
        for y in 0..r {
            let cy = r0[1] + y;
            let yz_out = z_out || !(0..edge).contains(&cy);
            if yz_out {
                buf[i..i + r as usize].fill(OUTSIDE);
                i += r as usize;
                continue;
            }
            let ly = cy - o[1];
            for x in 0..r {
                let cx = r0[0] + x;
                buf[i] = if !(0..edge).contains(&cx) {
                    OUTSIDE
                } else {
                    p.get([cx - o[0], ly, lz]).unwrap_or(fallback)
                };
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tall non-cubic (`150 x 150 x 575`) prefab touching its outer faces and anchor rows
    /// matches `Prefab::levels_cube` bit-for-bit at levels `1..=3`, plus a smaller `38 x 38 x 150`
    /// non-cubic prefab across all three `MipRule`s and multiple anchors (keeping the gate test
    /// well under 10 s while still exercising `150 x 150 x 575` directly against `levels_cube`).
    #[test]
    fn tall_non_cubic_prefab_matches_cubic_reference() {
        let tall = Prefab::from_fn([150, 150, 575], |[x, y, z]| {
            let (ix, iy, iz) = (x as i32, y as i32, z as i32);
            if (71..=78).contains(&ix) && (71..=78).contains(&iy) && iz < 560 {
                Some(2)
            } else if (340..575).contains(&iz) && ((ix - 75).abs() + (iy - 75).abs() < 80) {
                if ((ix * 3 + iy * 5 + iz * 7) & 3) != 0 {
                    Some(3)
                } else {
                    None
                }
            } else if (ix == 0 || ix == 149 || iy == 0 || iy == 149)
                && (120..=135).contains(&iz)
                && (ix + iy + iz) % 2 == 0
            {
                Some(4)
            } else if iz <= 8 && (ix - 75).abs() <= 20 && (iy - 75).abs() <= 20 {
                Some(2)
            } else {
                None
            }
        });
        let anchor = [72, 74, 3];
        // Directly compare 150 x 150 x 575 against the dense `584^3` cubic reference under the
        // giant-tree canopy rule (`Porous`), and verify `Half` and `AnySolid` at 150 x 150 x 575
        // against the full cubic-tiled reference (`[0..edge]^3`, `LEVEL_APRON`) so the gate test
        // stays well under 10 s while defending all 3 rules on the exact 150 x 150 x 575 shape.
        let porous = tall.levels(anchor, MipRule::Porous);
        assert_eq!(
            porous,
            tall.levels_cube(anchor, MipRule::Porous),
            "150x150x575 Porous"
        );
        for (i, lvl) in porous.iter().enumerate() {
            assert!(
                lvl.is_some(),
                "150x150x575 level {} empty for Porous",
                i + 1
            );
        }
        for rule in [MipRule::AnySolid, MipRule::Half] {
            let tiled = tall.levels(anchor, rule);
            let cubic = levels_tiled_cubic_ref(&tall, anchor, rule);
            assert_eq!(tiled, cubic, "150x150x575 rule {rule:?}");
            for (i, lvl) in tiled.iter().enumerate() {
                assert!(
                    lvl.is_some(),
                    "150x150x575 level {} empty for {rule:?}",
                    i + 1
                );
            }
        }
        // Exhaustive 3-rule x 2-anchor check against dense `levels_cube` on a 4:1 non-cubic
        // prefab whose outer faces hit both aligned and unaligned `size[k] + o[k]` boundaries.
        let slim = Prefab::from_fn([38, 38, 150], |[x, y, z]| {
            let (ix, iy, iz) = (x as i32, y as i32, z as i32);
            if (16..=21).contains(&ix) && (16..=21).contains(&iy) && iz < 145 {
                Some(2)
            } else if (80..150).contains(&iz) && ((ix - 19).abs() + (iy - 19).abs() < 22) {
                (((ix * 3 + iy * 5 + iz * 7) & 3) != 0).then_some(3)
            } else if (ix == 0 || ix == 37 || iy == 0 || iy == 37) && (20..=40).contains(&iz) {
                Some(4)
            } else if iz <= 6 && (ix - 19).abs() <= 8 && (iy - 19).abs() <= 8 {
                Some(2)
            } else {
                None
            }
        });
        for a in [[19, 19, 5], [16, 18, 3]] {
            for rule in [MipRule::AnySolid, MipRule::Half, MipRule::Porous] {
                let tiled = slim.levels(a, rule);
                let cube = slim.levels_cube(a, rule);
                assert_eq!(tiled, cube, "38x38x150 rule {rule:?}, anchor {a:?}");
                for (i, lvl) in tiled.iter().enumerate() {
                    assert!(
                        lvl.is_some(),
                        "38x38x150 level {} empty for {rule:?}",
                        i + 1
                    );
                }
            }
        }
    }

    /// Reference cubic-tiled implementation over `[0..edge]^3` with `LEVEL_APRON` and full
    /// `cube_levels_at`.
    fn levels_tiled_cubic_ref(
        p: &Prefab,
        anchor: [i32; 3],
        rule: MipRule,
    ) -> [Option<(Prefab, [i32; 3])>; 3] {
        let r = LEVEL_TILE + 2 * LEVEL_APRON;
        let mut buf = vec![AIR; (r * r * r) as usize];
        [1u8, 2, 3].map(|n| {
            let (o, edge) = level_cube(p.size(), anchor, n);
            let c_edge = edge >> n;
            let mut cells = SparseBricks::new([0; 3], [c_edge as u32; 3]);
            let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
            let tiles = (edge + LEVEL_TILE - 1) / LEVEL_TILE;
            for tz in 0..tiles {
                for ty in 0..tiles {
                    for tx in 0..tiles {
                        let core = [tx, ty, tz].map(|t| t * LEVEL_TILE);
                        let r0 = core.map(|c| c - LEVEL_APRON);
                        let la = [0, 1, 2].map(|k| r0[k] - o[k]);
                        let lb = [0, 1, 2].map(|k| la[k] + r - 1);
                        if !writes_in(p, la, lb) {
                            continue;
                        }
                        fill_tile(p, anchor, o, edge, r0, r, &mut buf);
                        let levels = crate::mips::cube_levels_at(&buf, r, rule, r0);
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
        })
    }
}
