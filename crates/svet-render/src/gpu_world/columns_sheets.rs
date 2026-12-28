//! Per-chunk opaque top-height sheets (`Sheet`) built from full chunks and level-1 mip bricks.

use svet_world::layout::Brick;

use super::{COLUMN_CELL, COLUMN_CELLS, SHEET_CELLS, SHEET_NONE, Sheet};

/// A full chunk's sheet from its 512 bricks under the opaque and translucent flags, as
/// [`super::ColumnMap::set_sheet`] makes it at the upload; `None` when no voxel is opaque.
pub(in crate::gpu_world) fn full_sheet(
    bricks: &[Brick],
    flags: &super::super::slot::MaterialFlags,
) -> Option<Sheet> {
    sheet_of(8, 1, |i| &bricks[i], flags)
}

/// Like [`full_sheet`], also recording the `MaterialId` of the highest opaque cell per map
/// cell (used on liquid worlds for far-field lakebed and cliff-reflection material lookups).
pub(super) fn full_sheet_with_mat(
    bricks: &[Brick],
    flags: &super::super::slot::MaterialFlags,
) -> Option<(Sheet, Box<[u16; SHEET_CELLS]>)> {
    let mut out: Option<(Sheet, Box<[u16; SHEET_CELLS]>)> = None;
    for by in 0..8usize {
        for bx in 0..8usize {
            let mut covered = 0u64;
            for bz in (0..8usize).rev() {
                if covered == u64::MAX {
                    break;
                }
                let b = &bricks[bx + 8 * (by + 8 * bz)];
                if let Brick::Uniform(m) = b {
                    if !flags.opaque[usize::from(*m)] {
                        continue;
                    }
                    let (sheet, mats) = out.get_or_insert_with(|| {
                        (
                            Box::new([SHEET_NONE; SHEET_CELLS]),
                            Box::new([0u16; SHEET_CELLS]),
                        )
                    });
                    let t = (bz * 8 + 7) as u8;
                    for dy in 0..4usize {
                        let row = (by * 4 + dy) * COLUMN_CELLS as usize + bx * 4;
                        for dx in 0..4usize {
                            let k = row + dx;
                            if sheet[k] == SHEET_NONE || sheet[k] < t {
                                sheet[k] = t;
                                mats[k] = *m;
                            }
                        }
                    }
                    break;
                }
                let l = opaque_layers(b, &flags.opaque, |p| flags.glass_of(p));
                for z in (0..8usize).rev() {
                    let mut new = l[z] & !covered;
                    if new == 0 {
                        continue;
                    }
                    covered |= new;
                    let (sheet, mats) = out.get_or_insert_with(|| {
                        (
                            Box::new([SHEET_NONE; SHEET_CELLS]),
                            Box::new([0u16; SHEET_CELLS]),
                        )
                    });
                    let t = (bz * 8 + z) as u8;
                    while new != 0 {
                        let bit = new.trailing_zeros() as usize;
                        new &= new - 1;
                        let (x, y) = (bx * 8 + bit % 8, by * 8 + bit / 8);
                        let (mx, my) = (x as i32 / COLUMN_CELL, y as i32 / COLUMN_CELL);
                        let k = (mx + COLUMN_CELLS * my) as usize;
                        if sheet[k] == SHEET_NONE || sheet[k] < t {
                            sheet[k] = t;
                            mats[k] = b.get(bit + 64 * z);
                        }
                    }
                }
            }
        }
    }
    out
}

/// A chunk's sheet from `e`^3 bricks of `cell`-voxel cells (`e` 8 and `cell` 1 for a full
/// chunk, 4 and 2 for level 1's mips); `None` when no voxel is opaque. A cell of `cell` voxels
/// counts as solid up to its top voxel.
pub(super) fn sheet_of<'a>(
    e: usize,
    cell: i32,
    bricks: impl Fn(usize) -> &'a Brick,
    flags: &super::super::slot::MaterialFlags,
) -> Option<Sheet> {
    let mut sheet: Option<Sheet> = None;
    let span = (8 * cell / COLUMN_CELL) as usize;
    for by in 0..e {
        for bx in 0..e {
            // The brick column's cells already topped, bit x + 8 y.
            let mut covered = 0u64;
            for bz in (0..e).rev() {
                if covered == u64::MAX {
                    break;
                }
                let b = bricks(bx + e * (by + e * bz));
                if let Brick::Uniform(m) = b {
                    if !flags.opaque[usize::from(*m)] {
                        continue;
                    }
                    let s = sheet.get_or_insert_with(|| Box::new([SHEET_NONE; SHEET_CELLS]));
                    let t = (((bz * 8 + 7) as i32 + 1) * cell - 1) as u8;
                    for dy in 0..span {
                        let row = (by * span + dy) * COLUMN_CELLS as usize + bx * span;
                        for dx in 0..span {
                            let k = row + dx;
                            if s[k] == SHEET_NONE || s[k] < t {
                                s[k] = t;
                            }
                        }
                    }
                    break;
                }
                let l = opaque_layers(b, &flags.opaque, |p| flags.glass_of(p));
                for z in (0..8).rev() {
                    let mut new = l[z] & !covered;
                    if new == 0 {
                        continue;
                    }
                    covered |= new;
                    let s = sheet.get_or_insert_with(|| Box::new([SHEET_NONE; SHEET_CELLS]));
                    let top = (((bz * 8 + z) as i32 + 1) * cell - 1) as u8;
                    while new != 0 {
                        let bit = new.trailing_zeros() as usize;
                        new &= new - 1;
                        let (x, y) = (bx * 8 + bit % 8, by * 8 + bit / 8);
                        // Brick cell x spans voxels x cell..(x + 1) cell, inside one map cell.
                        let (mx, my) =
                            (x as i32 * cell / COLUMN_CELL, y as i32 * cell / COLUMN_CELL);
                        let k = (mx + COLUMN_CELLS * my) as usize;
                        if s[k] == SHEET_NONE || s[k] < top {
                            s[k] = top;
                        }
                    }
                }
            }
        }
    }
    sheet
}

/// A brick's opaque layers: a uniform brick's whole or nothing by `opaque`, a full brick's
/// packed mask less its translucent voxels (`glass`).
fn opaque_layers(
    b: &Brick,
    opaque: &[bool],
    glass: impl Fn(&svet_world::packed::Packed) -> [u64; 8],
) -> [u64; 8] {
    match b {
        Brick::Uniform(m) => {
            if opaque[usize::from(*m)] {
                [u64::MAX; 8]
            } else {
                [0; 8]
            }
        }
        Brick::Full(p) => {
            let g = glass(p);
            let m = p.mask();
            [0, 1, 2, 3, 4, 5, 6, 7].map(|z| m[z] & !g[z])
        }
    }
}
