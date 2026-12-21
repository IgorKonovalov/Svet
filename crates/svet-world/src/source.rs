//! World sources: pure functions from a chunk coordinate to that chunk's voxels, and a wrapper
//! that writes prefabs over another source's chunks.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::clip::{CLIP_LEVELS, ClipCoord, ClipFill};
use crate::coords::{
    BRICK_EDGE, CHUNK_BRICKS, CHUNK_EDGE, ChunkCoord, VoxelCoord, brick_of_slot, brick_slot,
    index_in_brick,
};
use crate::decorate::Halo;
use crate::material::{AIR, MaterialId};
use crate::mips::MipRule;
use crate::prefab::{Prefab, Rot, Turned, reduce_structural_cells};
use crate::stamp::{Voxels, blit_turned_into, chunks_of, voxel_box};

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
        let (lo, hi) = chunks_met(out);
        let mut one = None;
        let mut mixed = false;
        for cz in lo[2]..=hi[2] {
            for cy in lo[1]..=hi[1] {
                for cx in lo[0]..=hi[0] {
                    let c = ChunkCoord([cx, cy, cz]);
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

/// Inclusive `i64` voxel box `(lo, hi)`.
type Aabb = ([i64; 3], [i64; 3]);

/// Maximum placements stored in one leaf of [`StampedSource`]'s spatial AABB tree.
const BVH_LEAF_CAP: usize = 8;

#[inline]
fn aabb_meets(a: Aabb, b: Aabb) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] && a.1[k] >= b.0[k])
}

#[inline]
fn aabb_union(a: Aabb, b: Aabb) -> Aabb {
    (
        [0, 1, 2].map(|k| a.0[k].min(b.0[k])),
        [0, 1, 2].map(|k| a.1[k].max(b.1[k])),
    )
}

#[derive(Clone, Debug)]
struct BvhNode {
    bounds: Aabb,
    kind: BvhKind,
}

#[derive(Clone, Debug)]
enum BvhKind {
    Leaf { start: usize, end: usize },
    Branch { left: usize, right: usize },
}

/// One placed prefab in [`StampedSource`], sharing the underlying `Arc<Prefab>` and lazy
/// structural coarse mip levels without materialising rotated copies.
#[derive(Clone, Debug)]
struct PlacedPrefab {
    turned: Turned,
    levels: Arc<OnceLock<[Prefab; CLIP_LEVELS as usize]>>,
    lo: [i64; 3],
    hi: [i64; 3],
}

impl PlacedPrefab {
    /// Coarse mip level `level` (`1..=CLIP_LEVELS`) of the stored prefab, built once on first
    /// coarse hit and shared by every placement referencing the same `Arc<Prefab>`.
    fn coarse_level(&self, level: u8) -> &Prefab {
        let levels = self
            .levels
            .get_or_init(|| self.turned.prefab.structural_levels());
        &levels[usize::from(level - 1)]
    }

    /// Maps an inclusive world voxel sub-box `wlo..=whi` (inside `self.lo..=self.hi`) through
    /// `self.turned` to the inclusive cell box `clo..=chi` of `coarse_level(level)`.
    #[inline]
    fn coarse_source_box(&self, level: u8, wlo: [i64; 3], whi: [i64; 3]) -> ([i64; 3], [i64; 3]) {
        let dlo = [0, 1, 2].map(|k| (wlo[k] - self.lo[k]) as u32);
        let dhi = [0, 1, 2].map(|k| (whi[k] - self.lo[k]) as u32);
        let (a, b) = (self.turned.source(dlo), self.turned.source(dhi));
        (
            [0, 1, 2].map(|k| i64::from(a[k].min(b[k]) >> level)),
            [0, 1, 2].map(|k| i64::from(a[k].max(b[k]) >> level)),
        )
    }

    /// The material written at world coarse cell `g` (level `level`, cell edge `e = 1 << level`,
    /// covering voxels `g * e .. g * e + e`), or `None` when unwritten.
    #[inline]
    fn sample_coarse(&self, lvl: &Prefab, level: u8, e: i64, g: [i64; 3]) -> Option<MaterialId> {
        let wlo = [0, 1, 2].map(|k| (g[k] * e).max(self.lo[k]));
        let whi = [0, 1, 2].map(|k| (g[k] * e + e - 1).min(self.hi[k]));
        let (clo, chi) = self.coarse_source_box(level, wlo, whi);
        if clo == chi {
            let (m, w) = lvl.cell(clo.map(|v| v as u32));
            return w.then_some(m);
        }
        let mut solids = [AIR; 8];
        let mut solid_n = 0usize;
        let mut air_written = 0usize;
        let mut unwritten = 0usize;
        for z in clo[2]..=chi[2] {
            for y in clo[1]..=chi[1] {
                for x in clo[0]..=chi[0] {
                    let (m, w) = lvl.cell([x as u32, y as u32, z as u32]);
                    if !w {
                        unwritten += 1;
                    } else if m != AIR {
                        solids[solid_n] = m;
                        solid_n += 1;
                    } else {
                        air_written += 1;
                    }
                }
            }
        }
        reduce_structural_cells(solids, solid_n, air_written, unwritten)
    }

    /// Composites this placement's level-`at.level` structural coarse cells into `out`,
    /// skipping any `8^3` coarse brick whose source cells are uniform unwritten.
    fn composite_coarse_chunk(&self, at: ClipCoord, out: &mut Chunk) {
        let level = at.level;
        let e = i64::from(at.cell_edge());
        let cbase = at.chunk.0.map(|c| i64::from(c) * i64::from(CHUNK_EDGE));
        let glo = self.lo.map(|v| v.div_euclid(e));
        let ghi = self.hi.map(|v| v.div_euclid(e));
        let alo = [0, 1, 2].map(|k| glo[k].max(cbase[k]));
        let ahi = [0, 1, 2].map(|k| ghi[k].min(cbase[k] + i64::from(CHUNK_EDGE) - 1));
        if (0..3).any(|k| alo[k] > ahi[k]) {
            return;
        }
        let lvl = self.coarse_level(level);
        let be = i64::from(BRICK_EDGE);
        let blo = [0, 1, 2].map(|k| (alo[k] - cbase[k]) / be);
        let bhi = [0, 1, 2].map(|k| (ahi[k] - cbase[k]) / be);
        for bz in blo[2]..=bhi[2] {
            for by in blo[1]..=bhi[1] {
                for bx in blo[0]..=bhi[0] {
                    let b = [bx, by, bz];
                    let bmin = [0, 1, 2].map(|k| cbase[k] + b[k] * be);
                    let elo = [0, 1, 2].map(|k| bmin[k].max(alo[k]));
                    let ehi = [0, 1, 2].map(|k| (bmin[k] + be - 1).min(ahi[k]));
                    let bwlo = [0, 1, 2].map(|k| (elo[k] * e).max(self.lo[k]));
                    let bwhi = [0, 1, 2].map(|k| (ehi[k] * e + e - 1).min(self.hi[k]));
                    let (bclo, bchi) = self.coarse_source_box(level, bwlo, bwhi);
                    let one = lvl.uniform_over([0; 3], bclo, bchi);
                    if matches!(one, Some((_, false))) {
                        continue;
                    }
                    let slot = brick_slot(b.map(|v| v as i32));
                    let whole = (0..3).all(|k| elo[k] == bmin[k] && ehi[k] == bmin[k] + be - 1);
                    if let Some((m, true)) = one {
                        if matches!(out.brick(slot), Brick::Uniform(old) if *old == m) {
                            continue;
                        }
                        if whole {
                            out.set_brick(slot, Brick::Uniform(m));
                            continue;
                        }
                        out.brick_mut(slot).modify(|cells| {
                            for gz in elo[2]..=ehi[2] {
                                for gy in elo[1]..=ehi[1] {
                                    for gx in elo[0]..=ehi[0] {
                                        let l = [
                                            (gx - bmin[0]) as i32,
                                            (gy - bmin[1]) as i32,
                                            (gz - bmin[2]) as i32,
                                        ];
                                        cells[index_in_brick(l)] = m;
                                    }
                                }
                            }
                            true
                        });
                        continue;
                    }
                    out.brick_mut(slot).modify(|cells| {
                        let mut changed = false;
                        for gz in elo[2]..=ehi[2] {
                            for gy in elo[1]..=ehi[1] {
                                for gx in elo[0]..=ehi[0] {
                                    if let Some(m) = self.sample_coarse(lvl, level, e, [gx, gy, gz])
                                    {
                                        let l = [
                                            (gx - bmin[0]) as i32,
                                            (gy - bmin[1]) as i32,
                                            (gz - bmin[2]) as i32,
                                        ];
                                        let cell = &mut cells[index_in_brick(l)];
                                        if *cell != m {
                                            *cell = m;
                                            changed = true;
                                        }
                                    }
                                }
                            }
                        }
                        changed
                    });
                }
            }
        }
    }

    /// Composites this placement's level-`at.level` structural coarse cells into `out` (`Halo`).
    fn composite_coarse_halo(&self, at: ClipCoord, out: &mut Halo) {
        let level = at.level;
        let e = i64::from(at.cell_edge());
        let cmin = out.min().0.map(i64::from);
        let size = out.size().map(i64::from);
        let glo = self.lo.map(|v| v.div_euclid(e));
        let ghi = self.hi.map(|v| v.div_euclid(e));
        let alo = [0, 1, 2].map(|k| glo[k].max(cmin[k]));
        let ahi = [0, 1, 2].map(|k| ghi[k].min(cmin[k] + size[k] - 1));
        if (0..3).any(|k| alo[k] > ahi[k]) {
            return;
        }
        let lvl = self.coarse_level(level);
        let bwlo = [0, 1, 2].map(|k| (alo[k] * e).max(self.lo[k]));
        let bwhi = [0, 1, 2].map(|k| (ahi[k] * e + e - 1).min(self.hi[k]));
        let (bclo, bchi) = self.coarse_source_box(level, bwlo, bwhi);
        if matches!(lvl.uniform_over([0; 3], bclo, bchi), Some((_, false))) {
            return;
        }
        for gz in alo[2]..=ahi[2] {
            for gy in alo[1]..=ahi[1] {
                for gx in alo[0]..=ahi[0] {
                    if let Some(m) = self.sample_coarse(lvl, level, e, [gx, gy, gz]) {
                        out.set(VoxelCoord([gx as i32, gy as i32, gz as i32]), m);
                    }
                }
            }
        }
    }
}

fn build_bvh(placed: &[PlacedPrefab]) -> (Option<Aabb>, Vec<BvhNode>, Vec<usize>) {
    if placed.is_empty() {
        return (None, Vec::new(), Vec::new());
    }
    let mut indices: Vec<usize> = (0..placed.len()).collect();
    let mut nodes = Vec::with_capacity(placed.len().div_ceil(BVH_LEAF_CAP) * 2);
    build_bvh_node(placed, &mut indices, 0, placed.len(), &mut nodes);
    let union = Some(nodes[0].bounds);
    (union, nodes, indices)
}

fn build_bvh_node(
    placed: &[PlacedPrefab],
    indices: &mut [usize],
    start: usize,
    end: usize,
    nodes: &mut Vec<BvhNode>,
) -> usize {
    let mut bounds = (placed[indices[start]].lo, placed[indices[start]].hi);
    for &i in &indices[start + 1..end] {
        bounds = aabb_union(bounds, (placed[i].lo, placed[i].hi));
    }
    let node_idx = nodes.len();
    if end - start <= BVH_LEAF_CAP {
        nodes.push(BvhNode {
            bounds,
            kind: BvhKind::Leaf { start, end },
        });
        return node_idx;
    }
    // Split along the longest axis by median box centre (overflow-free `i64` arithmetic).
    let span = [0, 1, 2].map(|k| bounds.1[k].abs_diff(bounds.0[k]));
    let axis = if span[0] >= span[1] && span[0] >= span[2] {
        0
    } else if span[1] >= span[2] {
        1
    } else {
        2
    };
    let mid = (end - start) / 2;
    indices[start..end].select_nth_unstable_by_key(mid, |&i| {
        let lo = placed[i].lo[axis];
        let hi = placed[i].hi[axis];
        (lo >> 1) + (hi >> 1) + (lo & hi & 1)
    });
    nodes.push(BvhNode {
        bounds,
        kind: BvhKind::Branch { left: 0, right: 0 },
    });
    let left = build_bvh_node(placed, indices, start, start + mid, nodes);
    let right = build_bvh_node(placed, indices, start + mid, end, nodes);
    nodes[node_idx].kind = BvhKind::Branch { left, right };
    node_idx
}

/// A source whose chunks are `base`'s with prefabs written over them: generation-time
/// placement. Each placement stores a shared `(Arc<Prefab>, Rot)` view (`Turned`) and its
/// inclusive turned voxel box without materialising rotated prefab copies; a chunk is
/// generated by `base` and then every placement whose box meets it is written into it, in
/// placement order, so a later placement wins where two overlap. Like
/// [`crate::WorldWriter::stamp`], a placement writes every masked voxel whatever the material
/// flags. A placement reaching past the generated extent is clipped by it: each chunk takes
/// only the voxels inside it.
///
/// `halo`, `column`, `direct_column`, `coarse_chunk` and `coarse_halo` test the queried box
/// against the placements' union and spatial AABB tree first, delegating directly to `base`
/// whenever no placement meets the query and composing stamped regions only where they meet.
#[derive(Clone, Debug)]
pub struct StampedSource<S> {
    base: S,
    /// Shared turned prefabs and their inclusive voxel boxes, minimum corner first.
    placed: Vec<PlacedPrefab>,
    /// Per chunk a placement's box meets, the indices into `placed` of every such placement,
    /// ascending.
    by_chunk: HashMap<ChunkCoord, Vec<usize>>,
    /// Union AABB of all placements, or `None` when empty.
    union: Option<Aabb>,
    /// Flat binary BVH over `placed`'s AABBs (`bvh_nodes[0]` spans `union`).
    bvh_nodes: Vec<BvhNode>,
    /// Placement indices reordered by leaf range in `bvh_nodes`.
    bvh_indices: Vec<usize>,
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
        let mut level_cache: HashMap<*const Prefab, Arc<OnceLock<[Prefab; CLIP_LEVELS as usize]>>> =
            HashMap::new();
        let placed: Vec<PlacedPrefab> = placements
            .into_iter()
            .filter_map(|(prefab, origin, rot)| {
                let levels = Arc::clone(level_cache.entry(Arc::as_ptr(&prefab)).or_default());
                let turned = Turned::new(prefab, rot);
                let (lo, hi) = voxel_box(origin, turned.size())?;
                Some(PlacedPrefab {
                    turned,
                    levels,
                    lo,
                    hi,
                })
            })
            .collect();
        let mut by_chunk: HashMap<ChunkCoord, Vec<usize>> = HashMap::new();
        for (i, p) in placed.iter().enumerate() {
            // A chunk past the i32 lattice is never generated.
            for c in chunks_of(p.lo, p.hi) {
                if let [Ok(x), Ok(y), Ok(z)] = c.map(i32::try_from) {
                    by_chunk.entry(ChunkCoord([x, y, z])).or_default().push(i);
                }
            }
        }
        let (union, bvh_nodes, bvh_indices) = build_bvh(&placed);
        Self {
            base,
            placed,
            by_chunk,
            union,
            bvh_nodes,
            bvh_indices,
        }
    }

    /// Heap bytes owned by `StampedSource`'s placement tables and BVH, excluding `base` and
    /// the shared `Arc<Prefab>` allocations.
    #[cfg(feature = "bench-internals")]
    #[doc(hidden)]
    pub fn placement_overhead_bytes(&self) -> usize {
        let by_chunk_vecs: usize = self
            .by_chunk
            .values()
            .map(|v| v.capacity() * size_of::<usize>())
            .sum();
        self.placed.capacity() * size_of::<PlacedPrefab>()
            + self.by_chunk.capacity() * (size_of::<ChunkCoord>() + size_of::<Vec<usize>>() + 1)
            + by_chunk_vecs
            + self.bvh_nodes.capacity() * size_of::<BvhNode>()
            + self.bvh_indices.capacity() * size_of::<usize>()
    }

    /// The source the placements are stamped over.
    pub fn base(&self) -> &S {
        &self.base
    }

    /// Placements kept: the inclusive voxel box of each rotated prefab, in placement order.
    pub fn boxes(&self) -> impl Iterator<Item = (VoxelCoord, VoxelCoord)> + '_ {
        let to =
            |v: [i64; 3]| VoxelCoord(v.map(|c| c.clamp(i32::MIN.into(), i32::MAX.into()) as i32));
        self.placed.iter().map(move |p| (to(p.lo), to(p.hi)))
    }

    /// Whether any placement AABB meets inclusive voxel box `query`.
    fn intersects(&self, query: Aabb) -> bool {
        let Some(union) = self.union else {
            return false;
        };
        if !aabb_meets(union, query) {
            return false;
        }
        self.intersects_node(0, query)
    }

    fn intersects_node(&self, node: usize, query: Aabb) -> bool {
        let n = &self.bvh_nodes[node];
        if !aabb_meets(n.bounds, query) {
            return false;
        }
        match n.kind {
            BvhKind::Leaf { start, end } => self.bvh_indices[start..end].iter().any(|&i| {
                let p = &self.placed[i];
                aabb_meets((p.lo, p.hi), query)
            }),
            BvhKind::Branch { left, right } => {
                self.intersects_node(left, query) || self.intersects_node(right, query)
            }
        }
    }

    /// Appends every placement index whose AABB meets `query`, sorted ascending (placement order).
    fn collect_hits(&self, query: Aabb, out: &mut Vec<usize>) {
        let Some(union) = self.union else {
            return;
        };
        if !aabb_meets(union, query) {
            return;
        }
        self.collect_node(0, query, out);
        out.sort_unstable();
    }

    fn collect_node(&self, node: usize, query: Aabb, out: &mut Vec<usize>) {
        let n = &self.bvh_nodes[node];
        if !aabb_meets(n.bounds, query) {
            return;
        }
        match n.kind {
            BvhKind::Leaf { start, end } => {
                for &i in &self.bvh_indices[start..end] {
                    let p = &self.placed[i];
                    if aabb_meets((p.lo, p.hi), query) {
                        out.push(i);
                    }
                }
            }
            BvhKind::Branch { left, right } => {
                self.collect_node(left, query, out);
                self.collect_node(right, query, out);
            }
        }
    }
}

impl<S: WorldSource> WorldSource for StampedSource<S> {
    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.base.water_tint(chunk_xy)
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.base.chunk(coord, out);
        for &i in self.by_chunk.get(&coord).into_iter().flatten() {
            #[cfg(test)]
            PLACEMENT_VISITS.with(|n| n.set(n.get() + 1));
            let p = &self.placed[i];
            blit_turned_into(out, coord, &p.turned, p.lo, p.hi);
        }
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = i64::from(at.cell_edge());
        let cmin = at.chunk.0.map(|c| i64::from(c) * i64::from(CHUNK_EDGE));
        let vlo = cmin.map(|c| c * e);
        let vhi = cmin.map(|c| (c + i64::from(CHUNK_EDGE)) * e - 1);
        if !self.intersects((vlo, vhi)) {
            return self.base.coarse_chunk(at, rule, out);
        }
        let fill = self.base.coarse_chunk(at, rule, out);
        if fill == ClipFill::Unsupported {
            return ClipFill::Unsupported;
        }
        let mut hits = Vec::new();
        self.collect_hits((vlo, vhi), &mut hits);
        if hits.is_empty() {
            return fill;
        }
        if let ClipFill::Uniform(m) = fill {
            *out = Chunk::uniform(m);
        }
        for i in hits {
            self.placed[i].composite_coarse_chunk(at, out);
        }
        match out.brick(0) {
            &Brick::Uniform(m) if out.bricks().iter().all(|b| *b == Brick::Uniform(m)) => {
                ClipFill::Uniform(m)
            }
            _ => ClipFill::Cells,
        }
    }

    fn column(&self, xy: [i32; 2], z: Range<i32>, out: &mut [MaterialId]) {
        self.base.column(xy, z.clone(), out);
        let len = z.len().min(out.len());
        if len == 0 {
            return;
        }
        let z0 = i64::from(z.start);
        let z1 = z0 + len as i64 - 1;
        let [x, y] = xy.map(i64::from);
        let query = ([x, y, z0], [x, y, z1]);
        if !self.intersects(query) {
            return;
        }
        let mut hits = Vec::new();
        self.collect_hits(query, &mut hits);
        for i in hits {
            let p = &self.placed[i];
            let a = z0.max(p.lo[2]);
            let b = z1.min(p.hi[2]);
            p.turned.each_written(p.lo, [x, y, a], [x, y, b], |v, m| {
                out[(v[2] - z0) as usize] = m;
                false
            });
        }
    }

    fn direct_column(&self) -> bool {
        self.base.direct_column()
    }

    fn halo(&self, out: &mut Halo) {
        let min = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return;
        }
        self.base.halo(out);
        let qlo = min.map(i64::from);
        let qhi = [0, 1, 2].map(|k| qlo[k] + i64::from(size[k]) - 1);
        let query = (qlo, qhi);
        if !self.intersects(query) {
            return;
        }
        let mut hits = Vec::new();
        self.collect_hits(query, &mut hits);
        for i in hits {
            let p = &self.placed[i];
            let a = [0, 1, 2].map(|k| qlo[k].max(p.lo[k]));
            let b = [0, 1, 2].map(|k| qhi[k].min(p.hi[k]));
            p.turned.each_written(p.lo, a, b, |v, m| {
                out.set(VoxelCoord([v[0] as i32, v[1] as i32, v[2] as i32]), m);
                false
            });
        }
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        let size = out.size();
        if size.contains(&0) {
            return self.base.coarse_halo(at, rule, out);
        }
        let e = i64::from(at.cell_edge());
        let cmin = out.min().0.map(i64::from);
        let vlo = cmin.map(|c| c * e);
        let vhi = [0, 1, 2].map(|k| (cmin[k] + i64::from(size[k])) * e - 1);
        if !self.intersects((vlo, vhi)) {
            return self.base.coarse_halo(at, rule, out);
        }
        let fill = self.base.coarse_halo(at, rule, out);
        if fill == ClipFill::Unsupported {
            return ClipFill::Unsupported;
        }
        let mut hits = Vec::new();
        self.collect_hits((vlo, vhi), &mut hits);
        if hits.is_empty() {
            return fill;
        }
        if let ClipFill::Uniform(m) = fill {
            out.fill(m);
        }
        for i in hits {
            self.placed[i].composite_coarse_halo(at, out);
        }
        let min = out.min().0;
        let first = out.get(VoxelCoord(min));
        for z in 0..size[2] {
            for y in 0..size[1] {
                for x in 0..size[0] {
                    if out.get(VoxelCoord([min[0] + x, min[1] + y, min[2] + z])) != first {
                        return ClipFill::Cells;
                    }
                }
            }
        }
        ClipFill::Uniform(first)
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

    /// Analytical base with direct `halo`, `column`, `coarse_chunk` and `coarse_halo` plus
    /// per-method call counters.
    struct CountedBase {
        inner: crate::clip::PlaneBoxSource,
        chunk_calls: std::sync::atomic::AtomicUsize,
        halo_calls: std::sync::atomic::AtomicUsize,
        column_calls: std::sync::atomic::AtomicUsize,
        coarse_chunk_calls: std::sync::atomic::AtomicUsize,
        coarse_halo_calls: std::sync::atomic::AtomicUsize,
    }

    impl CountedBase {
        fn new() -> Self {
            Self {
                inner: crate::clip::PlaneBoxSource::new(1).with_box([16, 16, 0], [48, 48, 24], 2),
                chunk_calls: std::sync::atomic::AtomicUsize::new(0),
                halo_calls: std::sync::atomic::AtomicUsize::new(0),
                column_calls: std::sync::atomic::AtomicUsize::new(0),
                coarse_chunk_calls: std::sync::atomic::AtomicUsize::new(0),
                coarse_halo_calls: std::sync::atomic::AtomicUsize::new(0),
            }
        }

        fn reset(&self) {
            use std::sync::atomic::Ordering::Relaxed;
            self.chunk_calls.store(0, Relaxed);
            self.halo_calls.store(0, Relaxed);
            self.column_calls.store(0, Relaxed);
            self.coarse_chunk_calls.store(0, Relaxed);
            self.coarse_halo_calls.store(0, Relaxed);
        }

        fn counts(&self) -> (usize, usize, usize, usize, usize) {
            use std::sync::atomic::Ordering::Relaxed;
            (
                self.chunk_calls.load(Relaxed),
                self.halo_calls.load(Relaxed),
                self.column_calls.load(Relaxed),
                self.coarse_chunk_calls.load(Relaxed),
                self.coarse_halo_calls.load(Relaxed),
            )
        }

        fn voxel(p: [i32; 3]) -> MaterialId {
            if (16..48).contains(&p[0]) && (16..48).contains(&p[1]) && (0..24).contains(&p[2]) {
                2
            } else if p[2] < 0 {
                1
            } else {
                crate::AIR
            }
        }
    }

    impl WorldSource for CountedBase {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            self.chunk_calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.inner.chunk(coord, out);
        }

        fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
            self.coarse_chunk_calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.inner.coarse_chunk(at, rule, out)
        }

        fn column(&self, xy: [i32; 2], z: Range<i32>, out: &mut [MaterialId]) {
            self.column_calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            for (o, zz) in out.iter_mut().zip(z) {
                *o = Self::voxel([xy[0], xy[1], zz]);
            }
        }

        fn direct_column(&self) -> bool {
            true
        }

        fn halo(&self, out: &mut Halo) {
            self.halo_calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            out.fill_with(Self::voxel);
        }

        fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
            self.coarse_halo_calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.inner.coarse_halo(at, rule, out)
        }
    }

    /// Reference wrapper exposing only `chunk` and `coarse_chunk` so `halo`, `column` and
    /// `coarse_halo` take the default chunk-based trait paths.
    struct DefaultPaths<'a, S>(&'a S);

    impl<S: WorldSource> WorldSource for DefaultPaths<'_, S> {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            self.0.chunk(coord, out);
        }

        fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
            self.0.coarse_chunk(at, rule, out)
        }
    }

    /// Builds an asymmetric non-uniform prefab with masked air holes so rotations and overlaps
    /// are distinguishable on every axis.
    fn asymmetric_prefab(mat_a: MaterialId, mat_b: MaterialId) -> Arc<Prefab> {
        Arc::new(Prefab::from_fn([7, 5, 6], |[x, y, z]| {
            if x == 0 || y == 0 || z == 0 {
                Some(mat_a)
            } else if x == 6 && z >= 3 {
                Some(mat_b)
            } else if x == 3 && y == 2 {
                // Masked air interior hole to verify overwrite vs unmasked pass-through.
                Some(crate::AIR)
            } else {
                None
            }
        }))
    }

    fn sample_stamped() -> StampedSource<CountedBase> {
        let a = asymmetric_prefab(4, 5);
        let b = asymmetric_prefab(6, 7);
        let rot1 = Rot::from_index(1).expect("valid rot");
        let rot5 = Rot::from_index(5).expect("valid rot");
        let rot13 = Rot::from_index(13).expect("valid rot");

        // Over 12 placements to exercise multi-level BVH splits, including overlapping rotated
        // placements across chunk edges and a wide empty gap inside the union AABB.
        let mut placements = vec![
            (Arc::clone(&a), VoxelCoord([60, 60, -2]), rot1),
            (Arc::clone(&b), VoxelCoord([62, 61, 0]), rot5),
            (Arc::clone(&a), VoxelCoord([61, 59, -1]), rot13),
            // Far cluster so the gap around chunk [4, 4, 0] sits inside `union` yet disjoint.
            (Arc::clone(&b), VoxelCoord([640, 640, 8]), rot1),
        ];
        for i in 0..10 {
            placements.push((
                Arc::clone(&a),
                VoxelCoord([1024 + i * 20, 1024 + i * 16, 4]),
                Rot::from_index((i % 24) as u8).expect("valid rot"),
            ));
        }
        StampedSource::new(CountedBase::new(), placements)
    }

    #[test]
    fn stamped_source_halo_and_column_delegate_and_match_reference() {
        let stamped = sample_stamped();
        assert!(stamped.direct_column());

        // 1. Disjoint `halo` (margin 1 -> 27 chunks for default path) outside `union` AND in
        //    the empty gap inside `union`: 1 `base.halo` call (0 `base.chunk`) vs 27 `base.chunk`.
        for disjoint_chunk in [ChunkCoord([-4, -4, 0]), ChunkCoord([4, 4, 0])] {
            stamped.base().reset();
            let mut fast = Halo::around(disjoint_chunk, 1);
            stamped.halo(&mut fast);
            let (chunks, halos, ..) = stamped.base().counts();
            assert_eq!(
                (chunks, halos),
                (0, 1),
                "disjoint halo {disjoint_chunk:?} must delegate directly (1 halo vs 27 chunks)"
            );

            stamped.base().reset();
            let mut slow = Halo::around(disjoint_chunk, 1);
            DefaultPaths(&stamped).halo(&mut slow);
            let (slow_chunks, ..) = stamped.base().counts();
            assert_eq!(slow_chunks, 27, "default halo generates 27 chunks");
            assert_eq!(fast, slow, "disjoint halo {disjoint_chunk:?} differs");
        }

        // 2. Intersecting `halo` across overlapping rotated placements matches chunk-composed default.
        let mut fast = Halo::with_box(VoxelCoord([56, 56, -6]), [18, 18, 18]);
        let mut slow = fast.clone();
        stamped.halo(&mut fast);
        DefaultPaths(&stamped).halo(&mut slow);
        assert_eq!(fast, slow, "intersecting overlapping rotated halo differs");

        // 3. Disjoint and intersecting `column` match chunk-composed default and delegate directly.
        for &(xy, disjoint) in &[
            ([-200, -200], true),
            ([280, 280], true),
            ([62, 62], false),
            ([64, 61], false),
            ([642, 642], false),
        ] {
            let z = -10..14;
            let mut fast = vec![crate::AIR; z.len()];
            let mut slow = vec![crate::AIR; z.len()];
            stamped.base().reset();
            stamped.column(xy, z.clone(), &mut fast);
            let (chunks, _, cols, ..) = stamped.base().counts();
            assert_eq!(
                (chunks, cols),
                (0, 1),
                "column {xy:?} (disjoint={disjoint}) delegates without chunk generation"
            );
            DefaultPaths(&stamped).column(xy, z, &mut slow);
            assert_eq!(fast, slow, "column {xy:?} differs");
        }
        // Empty z range is a no-op.
        let mut empty = Vec::new();
        stamped.column([62, 62], 5..5, &mut empty);
    }

    #[test]
    fn stamped_source_coarse_delegates_and_matches_downsample() {
        let stamped = sample_stamped();
        let a = asymmetric_prefab(4, 5);
        let rot1 = Rot::from_index(1).expect("valid rot");

        // `coarse_chunk` at levels 1..=3: disjoint delegates directly (0 `base.chunk` calls);
        // intersecting matches `downsample_clip` bit-for-bit on all three `MipRule`s.
        for rule in [MipRule::AnySolid, MipRule::Half, MipRule::Porous] {
            for level in 1..=3u8 {
                let far_at = ClipCoord::new(level, [-2, -2, -1]);
                stamped.base().reset();
                let mut got = Chunk::default();
                let fill = stamped.coarse_chunk(far_at, rule, &mut got);
                let (chunks, _, _, coarse_calls, _) = stamped.base().counts();
                assert_eq!(
                    (chunks, coarse_calls),
                    (0, 1),
                    "disjoint coarse_chunk {far_at:?} delegates directly"
                );
                assert_eq!(
                    fill,
                    ClipFill::Uniform(1),
                    "disjoint coarse_chunk {far_at:?}"
                );
                if level == 1 {
                    let mut ref_out = Chunk::default();
                    crate::clip::downsample_clip(far_at, rule, &stamped, &mut ref_out);
                    assert_eq!(Chunk::uniform(1), ref_out);
                }
            }

            // Inside `union` gap at level 1 (`ChunkCoord([4, 4, 0])` lies in clip `[2, 2, 0]`).
            let gap_at = ClipCoord::new(1, [2, 2, 0]);
            stamped.base().reset();
            let mut got = Chunk::default();
            let fill = stamped.coarse_chunk(gap_at, rule, &mut got);
            let (chunks, _, _, coarse_calls, _) = stamped.base().counts();
            assert_eq!(
                (chunks, coarse_calls),
                (0, 1),
                "union-gap coarse_chunk delegates directly via BVH"
            );
            assert_eq!(fill, ClipFill::Uniform(crate::AIR));

            // Intersecting level-1 clip chunk `[0, 0, 0]` (cross-chunk overlapping rotated stamps)
            // composites cached structural coarse levels with zero `base.chunk` calls.
            let hit_at = ClipCoord::new(1, [0, 0, 0]);
            stamped.base().reset();
            let mut got = Chunk::default();
            let fill = stamped.coarse_chunk(hit_at, rule, &mut got);
            assert_eq!(fill, ClipFill::Cells);
            let (chunks, _, _, coarse_calls, _) = stamped.base().counts();
            assert_eq!(
                (chunks, coarse_calls),
                (0, 1),
                "intersecting coarse_chunk {hit_at:?} {rule:?} must call base.chunk 0 times"
            );
            // Overlapping placements at `[60, 60, -2]`..`[68, 68, 6]` land at level-1 cells
            // `30..=34`: confirm the stamped cells are written over the base.
            let mut base_only = Chunk::default();
            stamped.base().coarse_chunk(hit_at, rule, &mut base_only);
            assert_ne!(
                got, base_only,
                "intersecting coarse_chunk {hit_at:?} {rule:?} must composite stamped prefabs"
            );
        }

        // Level-2 intersecting clip chunk composites from cached prefab coarse levels with 0
        // `base.chunk` calls (and 1 `base.coarse_chunk` call).
        let single_stamp = StampedSource::new(
            CountedBase::new(),
            vec![(Arc::clone(&a), VoxelCoord([10, 10, 10]), Rot::IDENTITY)],
        );
        single_stamp.base().reset();
        let at2 = ClipCoord::new(2, [0, 0, 0]);
        let mut out2 = Chunk::default();
        let fill2 = single_stamp.coarse_chunk(at2, MipRule::Half, &mut out2);
        assert_eq!(fill2, ClipFill::Cells);
        let (chunks2, _, _, coarse2, _) = single_stamp.base().counts();
        assert_eq!(
            (chunks2, coarse2),
            (0, 1),
            "level-2 intersecting clip chunk calls base.chunk 0 times"
        );

        // `coarse_halo`: disjoint delegates directly; intersecting composites directly with 0
        // `base.chunk` calls and matches chunk-composed `DefaultPaths::coarse_halo`.
        for &(at, disjoint) in &[
            (ClipCoord::new(1, [-3, -3, 0]), true),
            (ClipCoord::new(1, [0, 0, 0]), false),
        ] {
            let mut fast = Halo::around(at.chunk, 2);
            let mut slow = fast.clone();
            stamped.base().reset();
            let fa = stamped.coarse_halo(at, MipRule::Half, &mut fast);
            let (chunks, _, _, _, coarse_halos) = stamped.base().counts();
            assert_eq!(
                (chunks, coarse_halos),
                (0, 1),
                "coarse_halo {at:?} (disjoint={disjoint}) calls base.chunk 0 times and base.coarse_halo once"
            );
            let fb = DefaultPaths(&stamped).coarse_halo(at, MipRule::Half, &mut slow);
            assert_eq!(fa, fb, "coarse_halo fill {at:?}");
            assert_eq!(fast, slow, "coarse_halo cells {at:?}");
        }

        // Empty StampedSource and base without coarse path (`FnSource`).
        let empty_src = StampedSource::new(UniformSource(3), Vec::new());
        assert_eq!(
            empty_src.coarse_chunk(
                ClipCoord::new(2, [0, 0, 0]),
                MipRule::Half,
                &mut Chunk::default()
            ),
            ClipFill::Uniform(3)
        );
        let no_coarse = StampedSource::new(
            FnSource(|v: [i32; 3]| if v[2] < 0 { 1 } else { crate::AIR }),
            vec![(Arc::clone(&a), VoxelCoord([4, 4, 4]), rot1)],
        );
        assert_eq!(
            no_coarse.coarse_chunk(
                ClipCoord::new(1, [0, 0, 0]),
                MipRule::Half,
                &mut Chunk::default()
            ),
            ClipFill::Unsupported
        );
        assert_eq!(
            no_coarse.coarse_chunk(
                ClipCoord::new(1, [5, 5, 5]),
                MipRule::Half,
                &mut Chunk::default()
            ),
            ClipFill::Unsupported
        );
    }
}
