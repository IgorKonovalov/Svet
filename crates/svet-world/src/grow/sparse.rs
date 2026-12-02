//! A brick-sparse voxel builder: a box's voxels written one at a time, stored only in the 8³
//! bricks a write touched, so its memory follows the bricks written rather than the box.
//! [`SparseBricks::prefab`] turns any box of it into a [`Prefab`] equal to the one a dense
//! array of the same writes gives.

use crate::material::{AIR, MaterialId};
use crate::prefab::{PREFAB_BRICK_EDGE, Prefab};

const E: i32 = PREFAB_BRICK_EDGE as i32;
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
        let mut b = [0usize; 3];
        let mut c = 0usize;
        let mut stride = 1usize;
        for k in 0..3 {
            let d = v[k] - self.lo[k];
            if d < 0 {
                return None;
            }
            let bk = (d / E) as u32;
            if bk >= self.grid[k] {
                return None;
            }
            b[k] = bk as usize;
            c += (d % E) as usize * stride;
            stride *= E as usize;
        }
        let g = self.grid.map(|v| v as usize);
        Some((b[0] + g[0] * (b[1] + g[1] * b[2]), c))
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
        let lo = [0, 1, 2].map(|k| ((a[k] - self.lo[k]).max(0) / E) as u32);
        let hi = [0, 1, 2].map(|k| {
            let d = b[k] - self.lo[k];
            if d < 0 {
                None
            } else {
                Some(((d / E) as u32).min(self.grid[k] - 1))
            }
        });
        let Some(hi) = hi.into_iter().collect::<Option<Vec<_>>>() else {
            return false;
        };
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
