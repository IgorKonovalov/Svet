//! World sources: pure functions from a chunk coordinate to that chunk's voxels, and a wrapper
//! that writes prefabs over another source's chunks.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::clip::{ClipCoord, ClipFill};
use crate::coords::{BRICK_EDGE, CHUNK_BRICKS, CHUNK_EDGE, ChunkCoord, VoxelCoord, brick_of_slot};
use crate::decorate::Halo;
use crate::material::MaterialId;
use crate::mips::MipRule;
use crate::prefab::{Prefab, Rot};
use crate::stamp::{blit_into, chunks_of, voxel_box};

/// Produces the voxels of one chunk. Implementations must be pure functions of `coord` (and
/// their own fields, such as a seed), because chunks are generated in parallel in any order.
///
/// `out` arrives as all air with every slot dirty.
pub trait WorldSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk);

    /// The far field's coarse path (ADR-0028): the 64³ cells of clip chunk `at`, each
    /// `2^at.level` voxels on an edge, reduced under `rule` or approximated as the source sees
    /// fit. Answers [`ClipFill::Cells`] with the cells written into `out` (x-fastest, laid out
    /// as a chunk's voxels), [`ClipFill::Uniform`] when the whole clip chunk is one material
    /// (`out` is then ignored), or [`ClipFill::Unsupported`], the default: a source that
    /// answers it has no far field. Pure in `at` and `rule`, as [`WorldSource::chunk`] is.
    ///
    /// `out` arrives as all air with every slot dirty.
    fn coarse_chunk(&self, _at: ClipCoord, _rule: MipRule, _out: &mut Chunk) -> ClipFill {
        ClipFill::Unsupported
    }

    /// The materials of column `xy` over `z` (lowest first) written into `out`, which is
    /// `z.len()` long. Pure, and every voxel equals what [`WorldSource::chunk`] gives for the
    /// chunk holding it.
    ///
    /// The default generates every chunk the column crosses and reads the column out of
    /// them: correct for any source, and a chunk generation or two per call. A source that
    /// can answer a voxel directly should override it and [`WorldSource::direct_column`]
    /// ([`FnSource`] and [`UniformSource`] do); a caller reading many columns of a source
    /// without it generates each chunk once and reads the columns from that instead
    /// (`plant::ColumnReader`).
    fn column(&self, xy: [i32; 2], z: Range<i32>, out: &mut [MaterialId]) {
        let mut have: Option<(ChunkCoord, Chunk)> = None;
        for (i, zz) in z.enumerate() {
            let v = VoxelCoord([xy[0], xy[1], zz]);
            let c = v.chunk();
            if have.as_ref().is_none_or(|(h, _)| *h != c) {
                let mut chunk = Chunk::default();
                self.chunk(c, &mut chunk);
                have = Some((c, chunk));
            }
            let (_, chunk) = have.as_ref().expect("generated above");
            out[i] = chunk.brick(v.brick_slot()).get(v.index_in_brick());
        }
    }

    /// Whether [`WorldSource::column`] answers without generating chunks. The default is
    /// `false`.
    fn direct_column(&self) -> bool {
        false
    }

    /// The voxels of chunk `coord` grown by `margin` voxels on every side, written into
    /// `out`, which arrives as all air over exactly that box ([`Halo::around`]). A
    /// decoration pass reads its neighbourhoods from it. Pure in `coord` and `margin`, and
    /// every voxel equals what [`WorldSource::chunk`] gives for the chunk holding it.
    ///
    /// The default generates every chunk the box meets (27 for a margin of 1 to 64) and
    /// copies the box out of them: correct for any source, and 27 chunk generations per
    /// call, so a decorated source over it pays about that many times its plain generation
    /// per chunk. A source that can answer its voxels directly should override it, evaluating
    /// only the box ([`FnSource`] and [`UniformSource`] do).
    fn halo(&self, coord: ChunkCoord, margin: u8, out: &mut Halo) {
        let m = i32::from(margin);
        let base = coord.0;
        // Chunks the box [64 c - m, 64 c + 64 + m) meets on each axis.
        let span = (m + CHUNK_EDGE - 1) / CHUNK_EDGE;
        for dz in -span..=span {
            for dy in -span..=span {
                for dx in -span..=span {
                    let c = ChunkCoord([base[0] + dx, base[1] + dy, base[2] + dz]);
                    let mut chunk = Chunk::default();
                    self.chunk(c, &mut chunk);
                    out.copy_chunk(c, &chunk);
                }
            }
        }
    }

    /// The coarse cells of clip chunk `at` grown by `margin` cells on every side, written into
    /// `out`, which arrives as all air over exactly that box in cell units
    /// ([`Halo::around`] of `at.chunk`: a cell's coordinate is its clip chunk's coordinate
    /// times 64 plus its place in it). A decoration pass reads its coarse neighbourhoods from
    /// it. Answers [`ClipFill::Unsupported`] when the source has no coarse path,
    /// [`ClipFill::Uniform`] when every cell of the box is that material (`out` is then
    /// ignored), else [`ClipFill::Cells`]. Pure in `at`, `margin` and `rule`.
    ///
    /// The default asks [`WorldSource::coarse_chunk`] of every clip chunk the box meets (27
    /// for a margin of 1 to 64) and copies the box out of them; a cell equals the coarse path's.
    /// A source whose coarse path can answer a cell directly should override it, evaluating
    /// only the box.
    fn coarse_halo(&self, at: ClipCoord, margin: u8, rule: MipRule, out: &mut Halo) -> ClipFill {
        let span = (i32::from(margin) + CHUNK_EDGE - 1) / CHUNK_EDGE;
        let mut one = None;
        let mut mixed = false;
        for dz in -span..=span {
            for dy in -span..=span {
                for dx in -span..=span {
                    let c = ChunkCoord([0, 1, 2].map(|k| at.chunk.0[k] + [dx, dy, dz][k]));
                    let mut cells = Chunk::default();
                    let fill = self.coarse_chunk(ClipCoord::new(at.level, c), rule, &mut cells);
                    match fill {
                        ClipFill::Unsupported => return ClipFill::Unsupported,
                        ClipFill::Uniform(m) => {
                            mixed |= one.is_some_and(|o| o != m);
                            one = Some(m);
                            out.copy_chunk(c, &Chunk::uniform(m));
                        }
                        ClipFill::Cells => {
                            mixed = true;
                            out.copy_chunk(c, &cells);
                        }
                    }
                }
            }
        }
        match one {
            Some(m) if !mixed => ClipFill::Uniform(m),
            _ => ClipFill::Cells,
        }
    }
}

/// Every voxel is one material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UniformSource(pub MaterialId);

impl WorldSource for UniformSource {
    fn chunk(&self, _coord: ChunkCoord, out: &mut Chunk) {
        for slot in 0..CHUNK_BRICKS {
            out.set_brick(slot, Brick::Uniform(self.0));
        }
    }

    fn coarse_chunk(&self, _at: ClipCoord, _rule: MipRule, _out: &mut Chunk) -> ClipFill {
        ClipFill::Uniform(self.0)
    }

    fn column(&self, _xy: [i32; 2], _z: Range<i32>, out: &mut [MaterialId]) {
        out.fill(self.0);
    }

    fn direct_column(&self) -> bool {
        true
    }

    fn halo(&self, _coord: ChunkCoord, _margin: u8, out: &mut Halo) {
        out.fill(self.0);
    }

    fn coarse_halo(&self, _at: ClipCoord, _margin: u8, _rule: MipRule, out: &mut Halo) -> ClipFill {
        out.fill(self.0);
        ClipFill::Uniform(self.0)
    }
}

/// A source evaluated per voxel: the voxel at world coordinate `v` is `self.0(v)`. Each brick
/// is built by [`Brick::from_fn`], so a brick whose 512 values agree is stored `Uniform`.
///
/// ```
/// use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, VoxelCoord, World};
/// let table: MaterialTable = [Material::named("rock")].into_iter().collect();
/// let floor = FnSource(|v: [i32; 3]| if v[2] < 4 { 1 } else { AIR });
/// let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &floor, &table);
/// assert_eq!(world.material_at(VoxelCoord([5, 5, 3])), Some(1));
/// assert_eq!(world.material_at(VoxelCoord([5, 5, 4])), Some(AIR));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FnSource<F>(pub F);

impl<F: Fn([i32; 3]) -> MaterialId> WorldSource for FnSource<F> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            out.set_brick(
                slot,
                Brick::from_fn(|l| (self.0)([0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE + l[k]))),
            );
        }
    }

    /// The function at every voxel of the box: no chunk is generated.
    fn halo(&self, _coord: ChunkCoord, _margin: u8, out: &mut Halo) {
        out.fill_with(&self.0);
    }

    /// The function at every voxel of the column: no chunk is generated.
    fn column(&self, xy: [i32; 2], z: Range<i32>, out: &mut [MaterialId]) {
        for (o, zz) in out.iter_mut().zip(z) {
            *o = (self.0)([xy[0], xy[1], zz]);
        }
    }

    fn direct_column(&self) -> bool {
        true
    }

    /// Centre-sampled: each cell is the function at its centre voxel, `cell * 2^level +
    /// 2^(level - 1)`, whatever `rule`. [`FnSource`]'s own `coarse_chunk` stays
    /// [`ClipFill::Unsupported`]; this is what a wrapper reads.
    fn coarse_halo(&self, at: ClipCoord, _margin: u8, _rule: MipRule, out: &mut Halo) -> ClipFill {
        let edge = at.cell_edge();
        out.fill_with(|c| (self.0)(c.map(|v| v * edge + edge / 2)));
        ClipFill::Cells
    }
}

/// A source whose chunks are `base`'s with prefabs written over them: generation-time
/// placement. Each prefab is rotated once, at construction, and keeps its voxel box; a chunk
/// is generated by `base` and then every placement whose box meets it is written into it, in
/// placement order, so a later placement wins where two overlap. Like
/// [`crate::World::stamp`], a placement writes every masked voxel whatever the material
/// flags. A placement reaching past the generated extent is clipped by it: each chunk takes
/// only the voxels inside it.
#[derive(Clone, Debug)]
pub struct StampedSource<S> {
    base: S,
    /// Rotated prefab and its inclusive voxel box, minimum corner first.
    placed: Vec<(Prefab, [i64; 3], [i64; 3])>,
    /// Per chunk a placement's box meets, the indices into `placed` of every such placement,
    /// ascending.
    by_chunk: HashMap<ChunkCoord, Vec<usize>>,
}

#[cfg(test)]
thread_local! {
    /// Placements [`StampedSource`]'s `chunk` has visited on this thread.
    static PLACEMENT_VISITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

impl<S> StampedSource<S> {
    /// `base` with `placements` written over it, each as (prefab, minimum corner of the
    /// rotated prefab, rotation). Empty prefabs are dropped.
    pub fn new(base: S, placements: Vec<(Arc<Prefab>, VoxelCoord, Rot)>) -> Self {
        let placed: Vec<_> = placements
            .into_iter()
            .filter_map(|(prefab, origin, rot)| {
                let p = prefab.rotated(rot);
                let (lo, hi) = voxel_box(origin, p.size())?;
                Some((p, lo, hi))
            })
            .collect();
        let mut by_chunk: HashMap<ChunkCoord, Vec<usize>> = HashMap::new();
        for (i, (_, lo, hi)) in placed.iter().enumerate() {
            // A chunk past the i32 lattice is never generated.
            for c in chunks_of(*lo, *hi) {
                if let [Ok(x), Ok(y), Ok(z)] = c.map(i32::try_from) {
                    by_chunk.entry(ChunkCoord([x, y, z])).or_default().push(i);
                }
            }
        }
        Self {
            base,
            placed,
            by_chunk,
        }
    }

    pub fn base(&self) -> &S {
        &self.base
    }

    /// Placements kept: the inclusive voxel box of each rotated prefab, in placement order.
    pub fn boxes(&self) -> impl Iterator<Item = (VoxelCoord, VoxelCoord)> + '_ {
        let to =
            |v: [i64; 3]| VoxelCoord(v.map(|c| c.clamp(i32::MIN.into(), i32::MAX.into()) as i32));
        self.placed
            .iter()
            .map(move |(_, lo, hi)| (to(*lo), to(*hi)))
    }
}

impl<S: WorldSource> WorldSource for StampedSource<S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.base.chunk(coord, out);
        for &i in self.by_chunk.get(&coord).into_iter().flatten() {
            #[cfg(test)]
            PLACEMENT_VISITS.with(|n| n.set(n.get() + 1));
            let (p, lo, hi) = &self.placed[i];
            blit_into(out, coord, p, *lo, *hi);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 27 placements, one in each chunk of a 3 x 3 x 3 block: a chunk visits only the one
    /// whose box meets it, and a chunk outside the block visits none.
    #[test]
    fn a_chunk_visits_only_the_placements_that_meet_it() {
        let vault = Arc::new(Prefab::vault(8, 2));
        let mut placements = Vec::new();
        for x in 0..3 {
            for y in 0..3 {
                for z in 0..3 {
                    let origin = VoxelCoord([x * 64 + 20, y * 64 + 20, z * 64 + 20]);
                    placements.push((Arc::clone(&vault), origin, Rot::IDENTITY));
                }
            }
        }
        let source = StampedSource::new(UniformSource(0), placements);
        let visits = |c: [i32; 3]| {
            let before = PLACEMENT_VISITS.with(std::cell::Cell::get);
            source.chunk(ChunkCoord(c), &mut Chunk::default());
            PLACEMENT_VISITS.with(std::cell::Cell::get) - before
        };
        assert_eq!(visits([5, 5, 5]), 0, "a chunk that meets no placement");
        assert_eq!(visits([-1, 0, 0]), 0);
        assert_eq!(visits([1, 1, 1]), 1);
        assert_eq!(visits([2, 0, 1]), 1);
        let mut chunk = Chunk::default();
        source.chunk(ChunkCoord([1, 1, 1]), &mut chunk);
        assert_ne!(chunk, Chunk::default(), "the vault was written");
    }
}
