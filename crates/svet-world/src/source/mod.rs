//! World sources: pure functions from a chunk coordinate to that chunk's voxels, and a wrapper
//! that writes prefabs over another source's chunks.

mod stamped;

pub use stamped::StampedSource;

use std::ops::Range;

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::clip::{ClipCoord, ClipFill};
use crate::coords::{BRICK_EDGE, CHUNK_BRICKS, CHUNK_EDGE, ChunkCoord, VoxelCoord, brick_of_slot};
use crate::decorate::Halo;
use crate::material::MaterialId;
use crate::mips::MipRule;

/// Single-column macro surface description for the 2.5D toroidal heightfield far skirt
/// (`ADR-0142`, `Plan 0202`): pure integer, zero floating point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacroSurface {
    /// Top solid voxel `z` (inclusive).
    pub solid_z: i32,
    /// Exposed solid material at `solid_z` (`!= AIR`).
    pub material: MaterialId,
    /// Optional `(liquid_top_z, liquid_mat)` when liquid sits above `solid_z`
    /// (`liquid_top_z > solid_z` and `liquid_mat != AIR`).
    pub liquid: Option<(i32, MaterialId)>,
}

/// Produces the voxels of one chunk. Implementations must be pure functions of `coord` (and
/// their own fields, such as a seed), because chunks are generated in parallel in any order.
///
/// `out` arrives as all air.
pub trait WorldSource {
    /// Writes chunk `coord`'s voxels into `out`.
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk);

    /// The far field's coarse path (ADR-0028): the 64³ cells of clip chunk `at`, each
    /// `2^at.level` voxels on an edge, reduced under `rule` or approximated as the source sees
    /// fit. Answers [`ClipFill::Cells`] with the cells written into `out` (x-fastest, laid out
    /// as a chunk's voxels), [`ClipFill::Uniform`] when the whole clip chunk is one material
    /// (`out` is then ignored), or [`ClipFill::Unsupported`], the default: a source that
    /// answers it has no far field. Pure in `at` and `rule`, as [`WorldSource::chunk`] is.
    ///
    /// `out` arrives as all air.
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

    /// The voxels of `out`'s box, written into `out`, which arrives as all air
    /// ([`Halo::with_box`]). A decoration pass reads its neighbourhoods from it. Pure in the
    /// box, and every voxel equals what [`WorldSource::chunk`] gives for the chunk holding it.
    ///
    /// The default generates every chunk the box meets (27 for a box that grows a chunk by 1
    /// to 64 voxels on every side) and copies the box out of them: correct for any source,
    /// and that many chunk generations per call, so a decorated source over it pays about
    /// that many times its plain generation per chunk. A source that can answer its voxels
    /// directly should override it, evaluating only the box ([`FnSource`] and
    /// [`UniformSource`] do).
    fn halo(&self, out: &mut Halo) {
        let (lo, hi) = chunks_met(out);
        for cz in lo[2]..=hi[2] {
            for cy in lo[1]..=hi[1] {
                for cx in lo[0]..=hi[0] {
                    let c = ChunkCoord([cx, cy, cz]);
                    let mut chunk = Chunk::default();
                    self.chunk(c, &mut chunk);
                    out.copy_chunk(c, &chunk);
                }
            }
        }
    }

    /// The coarse cells of `out`'s box on the grid of `at.level`, written into `out`, which
    /// arrives as all air over that box in cell units (a cell's coordinate is its clip
    /// chunk's coordinate times 64 plus its place in it; `at.chunk` is the clip chunk the
    /// box was grown from). A decoration pass reads its coarse neighbourhoods from it.
    /// Answers [`ClipFill::Unsupported`] when the source has no coarse path,
    /// [`ClipFill::Uniform`] when every cell of the box is that material (`out` is then
    /// ignored), else [`ClipFill::Cells`]. Pure in the box, `at.level` and `rule`.
    ///
    /// The default asks [`WorldSource::coarse_chunk`] of every clip chunk the box meets and
    /// copies the box out of them; a cell equals the coarse path's. A source whose coarse path
    /// can answer a cell directly should override it, evaluating only the box.
    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        default_coarse_halo(self, at, rule, out)
    }

    /// Four-corner water tint (`[c00, c10, c01, c11]`, each `[r, g, b, clarity]` in `0..=255`)
    /// for chunk column `chunk_xy` (covering world XY `[cx * 64, (cx + 1) * 64)` ×
    /// `[cy * 64, (cy + 1) * 64)`), bilinearly interpolated across the chunk in `liquid.wgsl`
    /// (ADR-0029). Pure function of `chunk_xy`, untouched by edits; shared corners between
    /// adjacent chunks must agree (`c10` of `[cx, cy]` equals `c00` of `[cx + 1, cy]`, etc.).
    ///
    /// Defaults to neutral `[[255; 4]; 4]`.
    fn water_tint(&self, _chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        [[255; 4]; 4]
    }

    /// Pure integer single-column macro surface for the Tier 2 toroidal heightfield far skirt
    /// (`ADR-0142`, `Plan 0202`). Returns `None` by default so bounded and indoor worlds allocate
    /// `0 B` of skirt textures and record `0` skirt dispatches.
    ///
    /// `xy` is the world voxel column coordinate and `cell_voxels` is the ring's cell edge in
    /// voxels. Pure in `xy` and `cell_voxels`.
    fn macro_surface(&self, _xy: [i32; 2], _cell_voxels: i32) -> Option<MacroSurface> {
        None
    }
}

/// The trait's default [`WorldSource::coarse_halo`] implementation: asks
/// [`WorldSource::coarse_chunk`] of every clip chunk `out`'s box meets.
pub(crate) fn default_coarse_halo<S: WorldSource + ?Sized>(
    source: &S,
    at: ClipCoord,
    rule: MipRule,
    out: &mut Halo,
) -> ClipFill {
    let (lo, hi) = chunks_met(out);
    let mut one = None;
    let mut mixed = false;
    for cz in lo[2]..=hi[2] {
        for cy in lo[1]..=hi[1] {
            for cx in lo[0]..=hi[0] {
                let c = ChunkCoord([cx, cy, cz]);
                let mut cells = Chunk::default();
                let fill = source.coarse_chunk(ClipCoord::new(at.level, c), rule, &mut cells);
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

/// The first and last chunk along each axis that `halo`'s box meets.
fn chunks_met(halo: &Halo) -> ([i32; 3], [i32; 3]) {
    let min = halo.min().0;
    let size = halo.size();
    (
        min.map(|c| c.div_euclid(CHUNK_EDGE)),
        [0, 1, 2].map(|k| (min[k] + size[k] - 1).div_euclid(CHUNK_EDGE)),
    )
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

    fn halo(&self, out: &mut Halo) {
        out.fill(self.0);
    }

    fn coarse_halo(&self, _at: ClipCoord, _rule: MipRule, out: &mut Halo) -> ClipFill {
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
    fn halo(&self, out: &mut Halo) {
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
    fn coarse_halo(&self, at: ClipCoord, _rule: MipRule, out: &mut Halo) -> ClipFill {
        let edge = at.cell_edge();
        out.fill_with(|c| (self.0)(c.map(|v| v * edge + edge / 2)));
        ClipFill::Cells
    }
}
