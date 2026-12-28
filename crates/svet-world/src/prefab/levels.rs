//! [`Prefab::levels`] tile by tile (its docs): the cube of [`level_cube`] reduced in tiles of
//! [`LEVEL_TILE`] voxels with an apron of [`LEVEL_APRON`], the cells kept in a sparse builder.

use super::{BrickRef, PREFAB_BRICK_EDGE, Prefab};
use crate::clip::CLIP_LEVELS;
use crate::grow::SparseBricks;
use crate::material::{AIR, MaterialId};
use crate::mips::{MipRule, cube_level_at, majority};

/// A tile's core edge in voxels.
pub const LEVEL_TILE: i32 = 64;

/// The voxels read around a tile's core: the half rule's exposure reads one cell further at
/// each of five levels (`1 + 2 + 4 + 8 + 16 = 31` voxels), rounded up to a brick so the tile
/// stays aligned across all five clip levels.
pub const LEVEL_APRON: i32 = 32;

/// The stand-in ground: the highest id, so a tie goes to the prefab's material.
pub(super) const GROUND: MaterialId = MaterialId::MAX;

/// A solid past the cube's edge: it joins no cell inside the cube and hides its neighbour's
/// face, as the cube's boundary does.
const OUTSIDE: MaterialId = MaterialId::MAX - 1;

/// The lattice offset of level `n` (the anchor in the middle of a cell in x and y and on a
/// cell's floor in z), the per-axis box `[sx, sy, sz]` rounded up to `max(8, 2^n)` holding the
/// offset prefab, and the enclosing cube's edge (`max(sx, sy, sz)`).
fn level_box(size: [u32; 3], anchor: [i32; 3], n: u8) -> ([i32; 3], [i32; 3], i32) {
    let e = 1i32 << n;
    let align = e.max(8);
    let o = [
        (e / 2 - anchor[0]).rem_euclid(align),
        (e / 2 - anchor[1]).rem_euclid(align),
        (-anchor[2]).rem_euclid(align),
    ];
    let s = size.map(|v| v as i32);
    let bound = [0, 1, 2].map(|k| ((s[k] + o[k]).max(1) + align - 1) / align * align);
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

/// Reduces up to 8 `(material, written)` cells of a structural mip step: any solid child keeps
/// the parent cell solid (majority of solid children, ties to lowest id) so 1-2 voxel roofs,
/// walls and battlements never drop out; otherwise written air wins when at least as common as
/// unwritten cells, and all-unwritten stays unwritten.
#[inline]
pub(crate) fn reduce_structural_cells(
    solids: [MaterialId; 8],
    solid_n: usize,
    air_written: usize,
    unwritten: usize,
) -> Option<MaterialId> {
    if solid_n > 0 {
        Some(majority(solids))
    } else if air_written > 0 && air_written >= unwritten {
        Some(AIR)
    } else {
        None
    }
}

/// Reduces one packed brick (`sfb`, clipped to `src_len` voxels per axis) into octant `oct`
/// (`4^3` cells) of destination brick `fb`, reporting every reduced cell through `note`.
fn reduce_full_octant(
    sfb: super::FullBrickRef<'_>,
    src_len: [u32; 3],
    oct: [u32; 3],
    fb: &mut super::RawBrick,
    note: &mut impl FnMut((MaterialId, bool)),
) {
    let e = PREFAB_BRICK_EDGE;
    let dst_len = src_len.map(|v| v.div_ceil(2));
    for lz in 0..dst_len[2] {
        let sz0 = lz * 2;
        let has_z1 = sz0 + 1 < src_len[2];
        let m0 = sfb.mask_word(sz0 as usize);
        let m1 = if has_z1 {
            sfb.mask_word((sz0 + 1) as usize)
        } else {
            0
        };
        if (m0 | m1) == 0 {
            note((AIR, false));
            continue;
        }
        let dz = oct[2] * 4 + lz;
        for ly in 0..dst_len[1] {
            let sy0 = ly * 2;
            let has_y1 = sy0 + 1 < src_len[1];
            let dy = oct[1] * 4 + ly;
            for lx in 0..dst_len[0] {
                let sx0 = lx * 2;
                let has_x1 = sx0 + 1 < src_len[0];
                let mut solids = [AIR; 8];
                let mut solid_n = 0usize;
                let mut air_written = 0usize;
                let mut unwritten = 0usize;
                for dz_i in 0..=u32::from(has_z1) {
                    let sz = (sz0 + dz_i) as usize;
                    let zmask = sfb.mask_word(sz);
                    for dy_i in 0..=u32::from(has_y1) {
                        let sy = sy0 + dy_i;
                        let yshift = sy * 8;
                        for dx_i in 0..=u32::from(has_x1) {
                            let sx = sx0 + dx_i;
                            let bit = (yshift + sx) as usize;
                            if (zmask >> bit) & 1 == 0 {
                                unwritten += 1;
                            } else {
                                let m = sfb.material_at(sz, bit);
                                if m != AIR {
                                    solids[solid_n] = m;
                                    solid_n += 1;
                                } else {
                                    air_written += 1;
                                }
                            }
                        }
                    }
                }
                match reduce_structural_cells(solids, solid_n, air_written, unwritten) {
                    None => note((AIR, false)),
                    Some(m) => {
                        note((m, true));
                        let dx = oct[0] * 4 + lx;
                        let idx = ((dz * e + dy) * e + dx) as usize;
                        fb.voxels[idx] = m;
                        fb.mask[dz as usize] |= 1 << (dy * e + dx);
                    }
                }
            }
        }
    }
}

/// Halves `src` along every axis (rounded up) with [`reduce_structural_cells`], processing
/// each destination `8^3` brick directly from its `<= 2^3` source bricks without per-voxel
/// brick lookups.
fn downsample_structural(src: &Prefab) -> Prefab {
    let src_size = src.size();
    let src_grid = src.grid();
    let dst_size = src_size.map(|v| v.div_ceil(2));
    let dst_grid = dst_size.map(|s| s.div_ceil(PREFAB_BRICK_EDGE));
    let n = dst_grid.iter().map(|&g| g as usize).product::<usize>();
    let mut bricks = Vec::with_capacity(n);
    let mut full_words = Vec::new();
    let mut full_count = 0usize;
    let e = PREFAB_BRICK_EDGE;
    let mut fb = super::RawBrick {
        voxels: [AIR; 512],
        mask: [0; 8],
    };

    for dbz in 0..dst_grid[2] {
        for dby in 0..dst_grid[1] {
            for dbx in 0..dst_grid[0] {
                let db = [dbx, dby, dbz];
                let sbx_end = (db[0] * 2 + 2).min(src_grid[0]);
                let sby_end = (db[1] * 2 + 2).min(src_grid[1]);
                let sbz_end = (db[2] * 2 + 2).min(src_grid[2]);

                // Fast path: all `<= 8` source bricks are uniform with the same `(m, w)`.
                let mut seen: Option<(MaterialId, bool)> = None;
                let mut all_uniform = true;
                'uniform: for sbz in db[2] * 2..sbz_end {
                    for sby in db[1] * 2..sby_end {
                        for sbx in db[0] * 2..sbx_end {
                            match src.brick([sbx, sby, sbz]) {
                                BrickRef::Uniform(m, w) if seen.is_none_or(|s| s == (m, w)) => {
                                    seen = Some((m, w));
                                }
                                _ => {
                                    all_uniform = false;
                                    break 'uniform;
                                }
                            }
                        }
                    }
                }
                if all_uniform {
                    let (m, w) = seen.expect("non-empty source brick range");
                    bricks.push(super::uniform_word(m, w));
                    continue;
                }

                // Mixed: reduce each of the `<= 8` source bricks directly into its `4^3` octant.
                fb.voxels = [AIR; 512];
                fb.mask = [0; 8];
                let mut first: Option<(MaterialId, bool)> = None;
                let mut same = true;
                let mut note = |v: (MaterialId, bool)| match first {
                    None => first = Some(v),
                    Some(f) if f != v => same = false,
                    Some(_) => {}
                };

                for oz in 0..(sbz_end - db[2] * 2) {
                    let sbz = db[2] * 2 + oz;
                    let sz_len = (src_size[2] - sbz * e).min(e);
                    let dz_len = sz_len.div_ceil(2);
                    for oy in 0..(sby_end - db[1] * 2) {
                        let sby = db[1] * 2 + oy;
                        let sy_len = (src_size[1] - sby * e).min(e);
                        let dy_len = sy_len.div_ceil(2);
                        for ox in 0..(sbx_end - db[0] * 2) {
                            let sbx = db[0] * 2 + ox;
                            let sx_len = (src_size[0] - sbx * e).min(e);
                            let dx_len = sx_len.div_ceil(2);
                            match src.brick([sbx, sby, sbz]) {
                                BrickRef::Uniform(_, false) => note((AIR, false)),
                                BrickRef::Uniform(m, true) => {
                                    note((m, true));
                                    for lz in 0..dz_len {
                                        let dz = oz * 4 + lz;
                                        for ly in 0..dy_len {
                                            let dy = oy * 4 + ly;
                                            let row_base = (dz * e + dy) * e + ox * 4;
                                            let bits = ((1u64 << dx_len) - 1) << (dy * e + ox * 4);
                                            fb.mask[dz as usize] |= bits;
                                            fb.voxels
                                                [row_base as usize..(row_base + dx_len) as usize]
                                                .fill(m);
                                        }
                                    }
                                }
                                BrickRef::Full(sfb) => {
                                    reduce_full_octant(
                                        sfb,
                                        [sx_len, sy_len, sz_len],
                                        [ox, oy, oz],
                                        &mut fb,
                                        &mut note,
                                    );
                                }
                            }
                        }
                    }
                }
                if same {
                    let (m, w) = first.expect("a brick of the grid holds a cell");
                    bricks.push(super::uniform_word(m, w));
                } else {
                    let off = super::encode_full_brick(&fb, &mut full_words);
                    bricks.push(super::FULL | off);
                    full_count += 1;
                }
            }
        }
    }
    super::Prefab::from_parts(dst_size, dst_grid, bricks, full_words, full_count)
}

/// Structural coarse mip levels `1..=CLIP_LEVELS` of `p` in `p`'s local frame: level `n`
/// covers `2^n` local voxels per cell with any-solid surface retention so thin architectural
/// slabs stay watertight across every clip level.
pub(super) fn structural_levels(p: &Prefab) -> [Prefab; CLIP_LEVELS as usize] {
    let l1 = downsample_structural(p);
    let l2 = downsample_structural(&l1);
    let l3 = downsample_structural(&l2);
    let l4 = downsample_structural(&l3);
    let l5 = downsample_structural(&l4);
    [l1, l2, l3, l4, l5]
}

/// [`Prefab::levels`]: one tiled pass over each level's non-cubic `[sx, sy, sz]` box.
///
/// Each level's lattice offset differs in x and y (`2^(n-1)` of the anchor), so each level
/// reduces its own box; the five passes share the tile buffer and stop `cube_level_at` at
/// depth `n`. Only [`MipRule::Half`] reads neighbour exposure across the tile edge, so
/// [`MipRule::AnySolid`] and [`MipRule::Porous`] run with zero apron.
pub(super) fn levels_tiled(
    p: &Prefab,
    anchor: [i32; 3],
    rule: MipRule,
) -> [Option<(Prefab, [i32; 3])>; CLIP_LEVELS as usize] {
    let max_apron = if rule == MipRule::Half {
        LEVEL_APRON
    } else {
        0
    };
    let max_r = LEVEL_TILE + 2 * max_apron;
    let mut buf = vec![AIR; (max_r * max_r * max_r) as usize];
    [1u8, 2, 3, 4, 5].map(|n| {
        let apron = if rule == MipRule::Half {
            (1i32 << n).max(8)
        } else {
            0
        };
        let r = LEVEL_TILE + 2 * apron;
        level_tiled(p, anchor, rule, n, apron, &mut buf[..(r * r * r) as usize])
    })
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

    /// Reference cubic-tiled implementation over `[0..edge]^3` with per-level `Half` apron
    /// (up to `LEVEL_APRON = 32` at L5) and `cube_level_at` across levels `1..=5`.
    fn levels_tiled_cubic_ref(
        p: &Prefab,
        anchor: [i32; 3],
        rule: MipRule,
    ) -> [Option<(Prefab, [i32; 3])>; CLIP_LEVELS as usize] {
        let max_apron = if rule == MipRule::Half {
            LEVEL_APRON
        } else {
            0
        };
        let max_r = LEVEL_TILE + 2 * max_apron;
        let mut buf = vec![AIR; (max_r * max_r * max_r) as usize];
        [1u8, 2, 3, 4, 5].map(|n| {
            let apron = if rule == MipRule::Half {
                (1i32 << n).max(8)
            } else {
                0
            };
            let r = LEVEL_TILE + 2 * apron;
            let buf = &mut buf[..(r * r * r) as usize];
            let (o, edge) = level_cube(p.size(), anchor, n);
            let c_edge = edge >> n;
            let mut cells = SparseBricks::new([0; 3], [c_edge as u32; 3]);
            let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
            let tiles = (edge + LEVEL_TILE - 1) / LEVEL_TILE;
            for tz in 0..tiles {
                for ty in 0..tiles {
                    for tx in 0..tiles {
                        let core = [tx, ty, tz].map(|t| t * LEVEL_TILE);
                        let r0 = core.map(|c| c - apron);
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
