//! A brick-sparse voxel builder: a box's voxels written one at a time, stored only in the 8³
//! bricks a write touched, so its memory follows the bricks written rather than the box.
//! [`SparseBricks::prefab`] turns any box of it into a [`Prefab`] equal to the one a dense
//! array of the same writes gives.

use crate::material::{AIR, MaterialId};
use crate::prefab::{PREFAB_BRICK_EDGE, Prefab};

const NONE: u32 = u32::MAX;

/// One touched brick: 512 materials, x fastest, and a write bit per voxel.
#[derive(Clone)]
struct Touched {
    voxels: [MaterialId; 512],
    mask: [u64; 8],
}

/// Voxels over the box from `lo`, `grid` bricks per axis, brick `b` covering voxels
/// `lo + 8 b ..`; only the bricks written hold storage.
pub struct SparseBricks {
    lo: [i32; 3],
    grid: [u32; 3],
    /// Per brick of the grid, x fastest: its index in `bricks`, or [`NONE`].
    index: Vec<u32>,
    bricks: Vec<Touched>,
}

impl SparseBricks {
    /// An empty builder over the box of `size` voxels from `lo`.
    pub fn new(lo: [i32; 3], size: [u32; 3]) -> Self {
        let grid = size.map(|s| s.div_ceil(PREFAB_BRICK_EDGE).max(1));
        let n = grid.iter().map(|&g| g as usize).product();
        Self {
            lo,
            grid,
            index: vec![NONE; n],
            bricks: Vec::new(),
        }
    }

    /// The brick's slot in `index` and the voxel's cell in it, or `None` outside the grid.
    #[inline]
    fn locate(&self, v: [i32; 3]) -> Option<(usize, usize)> {
        let dx = v[0] - self.lo[0];
        let dy = v[1] - self.lo[1];
        let dz = v[2] - self.lo[2];
        if (dx | dy | dz) < 0 {
            return None;
        }
        let (dx, dy, dz) = (dx as u32, dy as u32, dz as u32);
        let (bx, by, bz) = (dx >> 3, dy >> 3, dz >> 3);
        if bx >= self.grid[0] || by >= self.grid[1] || bz >= self.grid[2] {
            return None;
        }
        let gx = self.grid[0] as usize;
        let gy = self.grid[1] as usize;
        let slot = bx as usize + gx * (by as usize + gy * bz as usize);
        let c = (dx & 7) as usize + (((dy & 7) as usize) << 3) + (((dz & 7) as usize) << 6);
        Some((slot, c))
    }

    /// Writes `m` at voxel `v`; a voxel outside the box is dropped.
    #[inline]
    pub fn set(&mut self, v: [i32; 3], m: MaterialId) {
        let Some((slot, c)) = self.locate(v) else {
            return;
        };
        if self.index[slot] == NONE {
            self.index[slot] = self.bricks.len() as u32;
            self.bricks.push(Touched {
                voxels: [AIR; 512],
                mask: [0; 8],
            });
        }
        let t = &mut self.bricks[self.index[slot] as usize];
        t.voxels[c] = m;
        t.mask[c / 64] |= 1 << (c % 64);
    }

    /// The material written at voxel `v`, or `None`.
    #[inline]
    pub fn get(&self, v: [i32; 3]) -> Option<MaterialId> {
        let (slot, c) = self.locate(v)?;
        let i = self.index[slot];
        if i == NONE {
            return None;
        }
        let t = &self.bricks[i as usize];
        (t.mask[c / 64] >> (c % 64) & 1 != 0).then_some(t.voxels[c])
    }

    /// Whether any brick meeting the inclusive voxel box `a..=b` was written.
    fn touched(&self, a: [i32; 3], b: [i32; 3]) -> bool {
        let mut hi = [0u32; 3];
        for k in 0..3 {
            let d = b[k] - self.lo[k];
            if d < 0 {
                return false;
            }
            hi[k] = ((d as u32) >> 3).min(self.grid[k] - 1);
        }
        let lo = [0, 1, 2].map(|k| ((a[k] - self.lo[k]).max(0) as u32) >> 3);
        let g = self.grid.map(|v| v as usize);
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    let s = x as usize + g[0] * (y as usize + g[1] * z as usize);
                    if self.index.get(s).is_some_and(|&i| i != NONE) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// The prefab of the box of `size` voxels from `from`: its voxel `l` is [`Self::get`] of
    /// `from + l`. A prefab brick that meets no written brick is one unwritten word, no voxel
    /// visited.
    pub fn prefab(&self, from: [i32; 3], size: [u32; 3]) -> Prefab {
        if from == self.lo {
            let g = self.grid;
            let gx = g[0] as usize;
            let gy = g[1] as usize;
            return Prefab::build(
                size,
                |b, _, _| {
                    if b[0] >= g[0] || b[1] >= g[1] || b[2] >= g[2] {
                        return Some((AIR, false));
                    }
                    let s = b[0] as usize + gx * (b[1] as usize + gy * b[2] as usize);
                    (self.index[s] == NONE).then_some((AIR, false))
                },
                |l| {
                    let (bx, by, bz) = (l[0] >> 3, l[1] >> 3, l[2] >> 3);
                    if bx >= g[0] || by >= g[1] || bz >= g[2] {
                        return None;
                    }
                    let s = bx as usize + gx * (by as usize + gy * bz as usize);
                    let i = self.index[s];
                    if i == NONE {
                        return None;
                    }
                    let c = (l[0] & 7) as usize
                        + (((l[1] & 7) as usize) << 3)
                        + (((l[2] & 7) as usize) << 6);
                    let t = &self.bricks[i as usize];
                    (t.mask[c >> 6] >> (c & 63) & 1 != 0).then_some(t.voxels[c])
                },
            );
        }
        Prefab::build(
            size,
            |_, lo, hi| {
                let a = [0, 1, 2].map(|k| from[k] + lo[k] as i32);
                let b = [0, 1, 2].map(|k| from[k] + hi[k] as i32);
                (!self.touched(a, b)).then_some((AIR, false))
            },
            |l| self.get([0, 1, 2].map(|k| from[k] + l[k] as i32)),
        )
    }

    /// Bytes held: the index and the touched bricks.
    pub fn bytes(&self) -> usize {
        self.index.capacity() * 4 + self.bricks.capacity() * size_of::<Touched>()
    }

    /// Bricks written.
    pub fn bricks_written(&self) -> usize {
        self.bricks.len()
    }
}
