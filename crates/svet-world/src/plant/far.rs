//! Far copies (ADR-0091): what [`super::PlantedSource`] writes into the far field's clip chunks.
//!
//! **A far copy** of an item at clip level `n` is a prefab of cells, each `2^n` voxels on an
//! edge: built from the item's prefab under a [`MipRule`] ([`FarCopy::build`]), or supplied by
//! the consumer (a canopy's envelope as solid leaf). Its `origin` is the anchor's voxel in the
//! copy's voxel frame (cell `c` covers voxels `c * 2^n` on).
//!
//! **Placing.** A plant anchored at world voxel `a` puts the copy's cell `[0, 0, 0]` at the
//! world cell of voxel `a - origin`, rounded to the nearest cell in x and y and down in z: the
//! copy sits within half a cell of the plant in xy and sinks by less than a cell, never rises.
//! The copy is turned with the plant (the quarter turns are built once).
//!
//! **Drapes** are laid at level 1 only, on the inner source's level-1 cells: the skeleton
//! halved, each node's thickness halved (at least one cell). At levels 2 and 3 a drape is
//! thinner than a cell, and no drape cell is written.

use std::sync::Arc;

use super::drape::Drape;
use super::rotate_local;
use crate::chunk::Chunk;
use crate::clip::{ClipCoord, ClipFill};
use crate::coords::ChunkCoord;
use crate::grow::Skeleton;
use crate::mips::MipRule;
use crate::prefab::{Prefab, Rot};
use crate::source::WorldSource;

/// One level's far copy of an item (module docs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FarCopy {
    pub cells: Arc<Prefab>,
    /// The anchor's voxel in the copy's voxel frame.
    pub origin: [i32; 3],
}

impl FarCopy {
    /// Levels 1 to 3 of `prefab` anchored at local voxel `anchor`, under `rule`
    /// ([`Prefab::levels`]); `None` where the rule leaves a level empty.
    pub fn build(prefab: &Prefab, anchor: [i32; 3], rule: MipRule) -> [Option<FarCopy>; 3] {
        prefab.levels(anchor, rule).map(|l| {
            l.map(|(p, origin)| FarCopy {
                cells: Arc::new(p),
                origin,
            })
        })
    }

    /// This level-`level` copy under `rot`: its cells turned, its origin with them.
    pub fn turned(&self, level: u8, rot: Rot) -> FarCopy {
        let e = 1u32 << level;
        let size = self.cells.size().map(|v| v * e);
        FarCopy {
            cells: Arc::new(self.cells.rotated(rot)),
            origin: rotate_local(rot, size, self.origin),
        }
    }

    /// The world cell (level `level`) of the copy's cell `[0, 0, 0]` for a plant anchored at
    /// world voxel `at`: rounded in x and y, down in z.
    pub fn base_cell(&self, level: u8, at: [i32; 3]) -> [i32; 3] {
        let e = 1i32 << level;
        let d = [0, 1, 2].map(|k| at[k] - self.origin[k]);
        [
            (d[0] + e / 2).div_euclid(e),
            (d[1] + e / 2).div_euclid(e),
            d[2].div_euclid(e),
        ]
    }

    /// The inclusive cell box the copy covers for a plant anchored at `at`.
    pub fn cell_box(&self, level: u8, at: [i32; 3]) -> [[i32; 3]; 2] {
        let lo = self.base_cell(level, at);
        let s = self.cells.size().map(|v| v as i32);
        [lo, [0, 1, 2].map(|k| lo[k] + s[k] - 1)]
    }
}

/// `d` laid on level-1 cells: every node's position and radius halved, the sink halved
/// (rounded up), so a node keeps at least one cell of thickness.
pub fn level_one_drape(d: &Drape) -> Drape {
    let mut nodes = d.skeleton.nodes.clone();
    for n in &mut nodes {
        n.pos.0 = n.pos.0.map(|v| v.div_euclid(2));
        n.radius /= 2;
    }
    Drape {
        skeleton: Skeleton {
            nodes,
            end: d.skeleton.end,
            rounds: d.skeleton.rounds,
        },
        material: d.material,
        sink: (d.sink + 1) / 2,
    }
}

/// A source whose voxels are `inner`'s level-1 cells: its chunk `c` is clip chunk `(1, c)`
/// (a one-material answer written out; no coarse path, nothing). The far drapes read their
/// ground from it through a [`super::ColumnReader`].
pub struct LevelOne<'a, S> {
    pub inner: &'a S,
    pub rule: MipRule,
}

impl<S: WorldSource> WorldSource for LevelOne<'_, S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        if let ClipFill::Uniform(m) =
            self.inner
                .coarse_chunk(ClipCoord::new(1, coord), self.rule, out)
        {
            *out = Chunk::uniform(m);
        }
    }
}

#[cfg(test)]
mod tests;
