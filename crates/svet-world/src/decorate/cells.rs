//! A halo summarised per 8³ cell of the world's brick lattice: the one material of each cell
//! and a mask of the materials in it, so a pass can skip a tile whose read box is one material,
//! or holds none of what its rule acts on, without reading its voxels.

use crate::coords::BRICK_EDGE;
use crate::material::MaterialId;

use super::{Halo, Present};

/// Per 8³ cell of the world's brick lattice that meets a halo, the one material of the
/// cell's voxels inside the halo, or [`Cells::MIXED`], and the [`Present`] mask of them.
pub(super) struct Cells<'a> {
    pub(super) halo: &'a Halo,
    /// The first cell along each axis.
    min: [i32; 3],
    size: [i32; 3],
    material: Vec<u32>,
    present: Vec<u64>,
}

impl<'a> Cells<'a> {
    const MIXED: u32 = u32::MAX;

    pub(super) fn new(halo: &'a Halo) -> Self {
        let lo = halo.min.map(|c| c.div_euclid(BRICK_EDGE));
        let hi = [0, 1, 2].map(|k| (halo.min[k] + halo.size[k] - 1).div_euclid(BRICK_EDGE));
        let size = [0, 1, 2].map(|k| hi[k] - lo[k] + 1);
        let n = size.iter().map(|&s| s as usize).product();
        let mut material = Vec::with_capacity(n);
        let mut present = Vec::with_capacity(n);
        for cz in lo[2]..=hi[2] {
            for cy in lo[1]..=hi[1] {
                for cx in lo[0]..=hi[0] {
                    let c = [cx, cy, cz];
                    let a = c.map(|v| v * BRICK_EDGE);
                    let b = a.map(|v| v + BRICK_EDGE);
                    let (one, mask) = summary(halo, a, b);
                    material.push(match one {
                        Some(m) => u32::from(m),
                        None => Self::MIXED,
                    });
                    present.push(mask);
                }
            }
        }
        Self {
            halo,
            min: lo,
            size,
            material,
            present,
        }
    }

    /// The one material of the halo's voxels in `[lo, hi)`, which lies inside the halo, or
    /// `None` when they differ. The cells answer it when they agree; else the box is read.
    pub(super) fn uniform(&self, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
        let clo = lo.map(|c| c.div_euclid(BRICK_EDGE));
        let chi = hi.map(|c| (c - 1).div_euclid(BRICK_EDGE));
        let mut first = None;
        let mut agree = true;
        'cells: for cz in clo[2]..=chi[2] {
            for cy in clo[1]..=chi[1] {
                for cx in clo[0]..=chi[0] {
                    let m = self.material[self.cell([cx, cy, cz])];
                    if m == Self::MIXED || first.is_some_and(|f| f != m) {
                        agree = false;
                        break 'cells;
                    }
                    first = Some(m);
                }
            }
        }
        if agree {
            // A cell is never MIXED here, and every id came from a MaterialId.
            return first.map(|m| m as MaterialId);
        }
        uniform_scan(self.halo, lo, hi)
    }

    /// The materials of the cells `[lo, hi)` meets, which lie inside the halo: every material
    /// of the box, and maybe more (a cell's voxels outside the box).
    pub(super) fn present(&self, lo: [i32; 3], hi: [i32; 3]) -> Present {
        let clo = lo.map(|c| c.div_euclid(BRICK_EDGE));
        let chi = hi.map(|c| (c - 1).div_euclid(BRICK_EDGE));
        let mut mask = 0;
        for cz in clo[2]..=chi[2] {
            for cy in clo[1]..=chi[1] {
                for cx in clo[0]..=chi[0] {
                    mask |= self.present[self.cell([cx, cy, cz])];
                }
            }
        }
        Present(mask)
    }

    /// The index of cell `c` (in cells of the world's lattice).
    fn cell(&self, c: [i32; 3]) -> usize {
        let l = [0, 1, 2].map(|k| c[k] - self.min[k]);
        (l[0] + self.size[0] * (l[1] + self.size[1] * l[2])) as usize
    }
}

/// The one material of `halo`'s voxels in `[lo, hi)` clipped to the halo, or `None` when they
/// differ, and the [`Present`] mask of them.
fn summary(halo: &Halo, lo: [i32; 3], hi: [i32; 3]) -> (Option<MaterialId>, u64) {
    let lo = [0, 1, 2].map(|k| lo[k].max(halo.min[k]));
    let hi = [0, 1, 2].map(|k| hi[k].min(halo.min[k] + halo.size[k]));
    let first = halo.voxels[halo.index(lo)];
    let mut mask = 0;
    let mut same = true;
    for z in lo[2]..hi[2] {
        for y in lo[1]..hi[1] {
            let row = halo.index([lo[0], y, z]);
            let n = (hi[0] - lo[0]) as usize;
            for &m in &halo.voxels[row..row + n] {
                mask |= Present::bit(m);
                same &= m == first;
            }
        }
    }
    (same.then_some(first), mask)
}

/// The one material of `halo`'s voxels in `[lo, hi)` clipped to the halo, or `None` when they
/// differ. Stops at the first voxel that differs.
fn uniform_scan(halo: &Halo, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
    let lo = [0, 1, 2].map(|k| lo[k].max(halo.min[k]));
    let hi = [0, 1, 2].map(|k| hi[k].min(halo.min[k] + halo.size[k]));
    let first = halo.voxels[halo.index(lo)];
    for z in lo[2]..hi[2] {
        for y in lo[1]..hi[1] {
            let row = halo.index([lo[0], y, z]);
            let n = (hi[0] - lo[0]) as usize;
            if halo.voxels[row..row + n].iter().any(|&m| m != first) {
                return None;
            }
        }
    }
    Some(first)
}
