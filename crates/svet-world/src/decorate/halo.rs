//! The box of voxels a decoration pass reads and writes: [`Halo`].

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::coords::{
    BRICK_EDGE, BRICK_VOXELS, CHUNK_BRICKS, CHUNK_EDGE, ChunkCoord, VoxelCoord, brick_of_slot,
    index_in_brick,
};
use crate::material::{AIR, MaterialId};

/// A box of voxels, x-fastest: a chunk grown by a margin on every side
/// ([`Halo::around`]), or any box a test or a hand-built neighbourhood needs
/// ([`Halo::with_box`]). A fresh halo is all air.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Halo {
    pub(super) min: [i32; 3],
    pub(super) size: [i32; 3],
    pub(super) voxels: Vec<MaterialId>,
}

impl Halo {
    /// Chunk `coord` grown by `margin` voxels on every side, all air.
    pub fn around(coord: ChunkCoord, margin: u8) -> Self {
        let m = i32::from(margin);
        let min = coord.min_voxel().0.map(|c| c - m);
        Self::with_box(VoxelCoord(min), [CHUNK_EDGE + 2 * m; 3])
    }

    /// The box from `min` spanning `size` voxels on each axis, all air.
    pub fn with_box(min: VoxelCoord, size: [i32; 3]) -> Self {
        assert!(
            size.iter().all(|&s| s >= 0),
            "a halo's size is not negative"
        );
        let n = size.iter().map(|&s| s as usize).product();
        Self {
            min: min.0,
            size,
            voxels: vec![AIR; n],
        }
    }

    /// The box's minimum voxel.
    pub fn min(&self) -> VoxelCoord {
        VoxelCoord(self.min)
    }

    /// Voxels along each axis.
    pub fn size(&self) -> [i32; 3] {
        self.size
    }

    /// Whether voxel `v` lies inside the box.
    pub fn contains(&self, v: VoxelCoord) -> bool {
        (0..3).all(|k| v.0[k] >= self.min[k] && v.0[k] - self.min[k] < self.size[k])
    }

    pub(super) fn index(&self, v: [i32; 3]) -> usize {
        let l = [0, 1, 2].map(|k| (v[k] - self.min[k]) as usize);
        let s = self.size.map(|s| s as usize);
        l[0] + s[0] * (l[1] + s[1] * l[2])
    }

    /// The material at `v`. Panics when `v` is outside the box.
    pub fn get(&self, v: VoxelCoord) -> MaterialId {
        assert!(self.contains(v), "{v:?} is outside the halo");
        self.voxels[self.index(v.0)]
    }

    /// Sets the material at `v`. Panics when `v` is outside the box.
    pub fn set(&mut self, v: VoxelCoord, m: MaterialId) {
        assert!(self.contains(v), "{v:?} is outside the halo");
        let i = self.index(v.0);
        self.voxels[i] = m;
    }

    /// Every voxel of the box from `f` of its world coordinate, x-fastest.
    pub fn fill_with(&mut self, mut f: impl FnMut([i32; 3]) -> MaterialId) {
        let mut i = 0;
        for z in 0..self.size[2] {
            for y in 0..self.size[1] {
                for x in 0..self.size[0] {
                    self.voxels[i] = f([self.min[0] + x, self.min[1] + y, self.min[2] + z]);
                    i += 1;
                }
            }
        }
    }

    /// Every voxel of the box set to `m`.
    pub fn fill(&mut self, m: MaterialId) {
        self.voxels.fill(m);
    }

    /// Copies the voxels of `chunk`, generated at `coord`, that lie inside the box.
    pub fn copy_chunk(&mut self, coord: ChunkCoord, chunk: &Chunk) {
        let cmin = coord.min_voxel().0;
        let hi_box = [0, 1, 2].map(|k| self.min[k] + self.size[k]);
        let mut decoded = [AIR; BRICK_VOXELS];
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let bmin = [0, 1, 2].map(|k| cmin[k] + b[k] * BRICK_EDGE);
            let lo = [0, 1, 2].map(|k| bmin[k].max(self.min[k]));
            let hi = [0, 1, 2].map(|k| (bmin[k] + BRICK_EDGE).min(hi_box[k]));
            if (0..3).any(|k| lo[k] >= hi[k]) {
                continue;
            }
            let brick = chunk.brick(slot);
            if let Brick::Full(_) = brick {
                brick.decode(&mut decoded);
            }
            for z in lo[2]..hi[2] {
                for y in lo[1]..hi[1] {
                    let row = self.index([lo[0], y, z]);
                    for x in lo[0]..hi[0] {
                        let m = match brick {
                            Brick::Uniform(m) => *m,
                            Brick::Full(_) => {
                                decoded[index_in_brick([x - bmin[0], y - bmin[1], z - bmin[2]])]
                            }
                        };
                        self.voxels[row + (x - lo[0]) as usize] = m;
                    }
                }
            }
        }
    }
}
