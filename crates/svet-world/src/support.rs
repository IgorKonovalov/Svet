//! The support query: which solid regions of the coarse grid lost their connection to an
//! anchor (ADR-0008).
//!
//! A cell is load-bearing when it holds at least `solid_min` solid voxels. Candidates are the
//! load-bearing cells among an edit's changed cells and their six neighbours, visited in
//! ascending `(x, y, z)` order. Each candidate not yet settled starts a breadth-first flood over
//! load-bearing 6-neighbours in the order -x, +x, -y, +y, -z, +z. The flood ends as supported
//! when it reaches an anchor, a cell an earlier flood settled as supported, or a cell whose
//! chunk is unknown, or when it holds more than `max_region` cells; it ends as a region when it
//! runs out of cells. A chunk is unknown when the grid or the world lacks it and it lies inside
//! the world's extent, or anywhere in a world with an empty (unbounded) extent; unknown counts
//! as anchored. A chunk outside a non-empty extent is known air: it holds nothing up, so with
//! `boundary_anchors` off a piece touching the extent's faces can come loose. Every step is a
//! fixed order over integer data, so the output is canonical. Nothing is kept between calls.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};

use crate::brick::Brick;
use crate::coarse::{CellCoord, CoarseCell, CoarseGrid};
use crate::coords::{
    BRICK_EDGE, CHUNK_BRICKS, CHUNK_EDGE_BRICKS, ChunkCoord, VoxelCoord, local_of_index,
};
use crate::material::{AIR, MaterialId, MaterialTable};
use crate::packed::PackedClass;
use crate::store::{ChunkMap, ChunkReader, World, read};
use crate::tally::Tally;

/// What holds a cell up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SupportSettings {
    /// The fewest solid voxels a load-bearing cell holds. A cell below it is neither part of a
    /// region nor a path to an anchor.
    pub solid_min: u16,
    /// The most cells a flood visits before it gives up and calls its cells supported.
    pub max_region: u32,
    /// Whether the cells on the faces of the world's extent are anchors. Off, the chunks
    /// outside a non-empty extent read as air, so the faces hold nothing up; a world with an
    /// empty extent has no faces, and every chunk it lacks stays unknown (anchored).
    pub boundary_anchors: bool,
}

impl SupportSettings {
    /// [`SupportSettings::default`] as a constant: a cell is load-bearing at 64 solid voxels
    /// (an eighth of its brick), a flood gives up past 8 192 cells, and the cells on the world
    /// extent's faces are anchors.
    pub const DEFAULT: Self = Self {
        solid_min: 64,
        max_region: 8192,
        boundary_anchors: true,
    };
}

impl Default for SupportSettings {
    /// [`SupportSettings::DEFAULT`].
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Cells the caller declares anchored, on top of the anchors every query knows (an
/// `INDESTRUCTIBLE` dominant material, the extent's faces when asked, a chunk inside the extent
/// (or anywhere, in an unbounded world) that the grid or the world lacks).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Anchors<'a> {
    /// The cells declared anchored.
    pub explicit: &'a [CellCoord],
}

/// A connected set of load-bearing cells that reaches no anchor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    /// The region's cells, ascending.
    pub cells: Vec<CellCoord>,
    /// Solid voxels of the region's bricks per material, ascending by material.
    pub counts: Vec<(MaterialId, u32)>,
    /// Inclusive bounds of the region's solid voxels. A region whose bricks hold no solid voxel
    /// (possible only with `solid_min == 0`) reports the bounds of its cells.
    pub aabb: (VoxelCoord, VoxelCoord),
}

/// A multiplicative hash for sets and maps of cell coordinates. They are only probed, never
/// iterated into an output, so the hash affects speed and not results.
#[derive(Default)]
pub(crate) struct CellHasher(u64);

impl CellHasher {
    fn mix(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for CellHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.mix(u64::from(b));
        }
    }

    fn write_i32(&mut self, i: i32) {
        self.mix(u64::from(i as u32));
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

impl std::hash::Hash for CellKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for v in self.0.0 {
            state.write_i32(v);
        }
    }
}

/// A cell coordinate hashed one `i32` per axis, with no length prefix.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellKey(pub(crate) CellCoord);

pub(crate) type CellSet = HashSet<CellKey, BuildHasherDefault<CellHasher>>;
pub(crate) type CellMap<V> = HashMap<CellKey, V, BuildHasherDefault<CellHasher>>;

/// The neighbours of `c` in flood order: -x, +x, -y, +y, -z, +z. One past the `i32` range
/// does not exist and is left out: the changed cells are the caller's (a hosted logic's
/// among them), so `c` may lie on the edge of the range.
pub(crate) fn neighbors(c: CellCoord) -> impl Iterator<Item = CellCoord> {
    (0..6).filter_map(move |i| {
        let mut n = c.0;
        let k = i / 2;
        n[k] = if i % 2 == 0 {
            n[k].checked_sub(1)?
        } else {
            n[k].checked_add(1)?
        };
        Some(CellCoord(n))
    })
}

/// A cell as the flood sees it.
#[derive(Clone, Copy)]
pub(crate) enum Seen {
    /// In a chunk the grid or the world lacks, inside the extent or in an unbounded world: an
    /// anchor.
    Unknown,
    Cell(CoarseCell),
}

/// Every cell of a chunk outside a non-empty extent: air.
static OUTSIDE: [CoarseCell; CHUNK_BRICKS] = [CoarseCell {
    solid: 0,
    dominant: AIR,
}; CHUNK_BRICKS];

/// Cell lookups with the chunk resolved once: per chunk, the grid's cells when both the grid
/// and the world hold it, `OUTSIDE` for a chunk outside a non-empty extent, `None` (unknown)
/// otherwise. When `has_liquid` is set, cells with enough solid voxels are filtered against
/// the brick so `LIQUID` voxels never count as load-bearing or anchor material.
pub(crate) struct Cells<'g> {
    grid: &'g CoarseGrid,
    world: &'g World,
    chunks: HashMap<ChunkCoord, Option<&'g [CoarseCell; CHUNK_BRICKS]>>,
    last: Option<(ChunkCoord, Option<&'g [CoarseCell; CHUNK_BRICKS]>)>,
    liquid_cache: CellMap<CoarseCell>,
}

impl<'g> Cells<'g> {
    pub(crate) fn new(world: &'g World, grid: &'g CoarseGrid) -> Self {
        Self {
            grid,
            world,
            chunks: HashMap::new(),
            last: None,
            liquid_cache: CellMap::default(),
        }
    }

    pub(crate) fn get(
        &mut self,
        c: CellCoord,
        solid_min: u16,
        mats: &MaterialTable,
        reader: &mut Option<ChunkReader<'_>>,
    ) -> Seen {
        let (chunk, slot) = c.split();
        let cells = match self.last {
            Some((k, cells)) if k == chunk => cells,
            _ => {
                let (grid, world) = (self.grid, self.world);
                let cells = *self.chunks.entry(chunk).or_insert_with(|| {
                    let e = world.extent();
                    grid.chunk(chunk)
                        .filter(|_| world.store.contains(chunk))
                        .or_else(|| (!e.is_empty() && !e.contains(chunk)).then_some(&OUTSIDE))
                });
                self.last = Some((chunk, cells));
                cells
            }
        };
        let Some(cells) = cells else {
            return Seen::Unknown;
        };
        let raw = cells[slot];
        if !mats.has_liquid() || raw.solid < solid_min {
            return Seen::Cell(raw);
        }
        if let Some(&cached) = self.liquid_cache.get(&CellKey(c)) {
            return Seen::Cell(cached);
        }
        let filtered = reader
            .as_mut()
            .and_then(|r| r.brick(c).ok())
            .map_or(raw, |brick| non_liquid_cell(brick, mats));
        self.liquid_cache.insert(CellKey(c), filtered);
        Seen::Cell(filtered)
    }
}

/// Like [`CoarseCell::of`], ignoring [`MaterialFlags::LIQUID`](crate::MaterialFlags::LIQUID)
/// voxels so water never holds structures up or counts as an anchor material.
fn non_liquid_cell(brick: &Brick, mats: &MaterialTable) -> CoarseCell {
    match brick {
        Brick::Uniform(AIR) => CoarseCell::default(),
        Brick::Uniform(m) => {
            if mats.is_liquid(*m) {
                CoarseCell::default()
            } else {
                CoarseCell {
                    solid: 512,
                    dominant: *m,
                }
            }
        }
        Brick::Full(p) => {
            let mut cell = CoarseCell::default();
            let mut best = 0;
            p.counts_under(&[u64::MAX; 8], &mut |m, n| {
                if mats.is_liquid(m) {
                    return;
                }
                cell.solid += n as u16;
                if n > best {
                    best = n;
                    cell.dominant = m;
                }
            });
            cell
        }
    }
}

/// The anchor rules that need the cell itself: an indestructible dominant material, the
/// extent's faces, the caller's list (sorted, for a binary search).
pub(crate) struct AnchorRules<'a> {
    materials: &'a MaterialTable,
    /// Inclusive cell bounds of the extent when its faces anchor.
    faces: Option<([i64; 3], [i64; 3])>,
    explicit: Vec<CellCoord>,
}

impl<'a> AnchorRules<'a> {
    pub(crate) fn new(
        world: &World,
        materials: &'a MaterialTable,
        params: &SupportSettings,
        anchors: &Anchors<'_>,
    ) -> Self {
        let e = world.extent();
        let ce = i64::from(CHUNK_EDGE_BRICKS);
        let faces = (params.boundary_anchors && !e.is_empty()).then(|| {
            (
                e.min.0.map(|v| i64::from(v) * ce),
                e.max.0.map(|v| i64::from(v) * ce - 1),
            )
        });
        let mut explicit = anchors.explicit.to_vec();
        explicit.sort_unstable();
        explicit.dedup();
        Self {
            materials,
            faces,
            explicit,
        }
    }

    pub(crate) fn holds(&self, c: CellCoord, cell: CoarseCell) -> bool {
        self.materials.is_indestructible(cell.dominant)
            || self.faces.is_some_and(|(lo, hi)| {
                (0..3).any(|k| i64::from(c.0[k]) == lo[k] || i64::from(c.0[k]) == hi[k])
            })
            || self.explicit.binary_search(&c).is_ok()
    }
}

/// The unsupported regions after an edit that changed the cells `changed` (a grid update's
/// [`CellChange::cell`](crate::CellChange::cell)s; only the cells are read, the grid holds
/// their current state). See the module documentation for the flood; regions come back in the
/// order their first cell was visited.
pub fn find_unsupported(
    world: &World,
    grid: &CoarseGrid,
    params: &SupportSettings,
    anchors: &Anchors<'_>,
    changed: &[CellCoord],
) -> Vec<Region> {
    find_unsupported_with_stats(world, grid, params, anchors, changed).0
}

/// Returns `changed` borrowed when already strictly sorted, or an owned sorted/deduplicated
/// copy so `changed.len() * 7` candidate expansion cannot be amplified by duplicate cells.
pub(crate) fn unique_cells(changed: &[CellCoord]) -> std::borrow::Cow<'_, [CellCoord]> {
    if changed.windows(2).all(|w| w[0] < w[1]) {
        return std::borrow::Cow::Borrowed(changed);
    }
    let mut unique = changed.to_vec();
    unique.sort_unstable();
    unique.dedup();
    std::borrow::Cow::Owned(unique)
}

/// [`find_unsupported`] plus the cells the query looked at: the candidates after
/// deduplication (each changed cell and its six neighbours) plus every cell a flood took on,
/// its start included. Neighbours a flood looked up and passed over (not load-bearing) are
/// not counted.
pub fn find_unsupported_with_stats(
    world: &World,
    grid: &CoarseGrid,
    params: &SupportSettings,
    anchors: &Anchors<'_>,
    changed: &[CellCoord],
) -> (Vec<Region>, u64) {
    let (regions, steps, _) =
        find_unsupported_with_stats_and_partial(world, grid, params, anchors, changed);
    (regions, steps)
}

/// Internal coarse support flood returning `(regions, steps, saw_partial)`, where `saw_partial`
/// is true whenever any candidate cell or any cell visited during a flood held strictly between
/// `1` and `511` non-liquid solid voxels (the exact condition under which voxel-level
/// 6-connectivity can differ from coarse `8^3` brick connectivity).
fn find_unsupported_with_stats_and_partial(
    world: &World,
    grid: &CoarseGrid,
    params: &SupportSettings,
    anchors: &Anchors<'_>,
    changed: &[CellCoord],
) -> (Vec<Region>, u64, bool) {
    let map: std::sync::RwLockReadGuard<'_, ChunkMap> = read(&world.store.chunks);
    let mats = read(&world.materials);
    let mut reader = mats.has_liquid().then(|| ChunkReader::new(&map));
    let mut cells = Cells::new(world, grid);
    let rules = AnchorRules::new(world, &mats, params, anchors);
    let cap = usize::try_from(params.max_region).unwrap_or(usize::MAX);

    let changed = unique_cells(changed);
    let mut candidates: Vec<CellCoord> = Vec::with_capacity(changed.len().saturating_mul(7));
    for &c in changed.as_ref() {
        candidates.push(c);
        candidates.extend(neighbors(c));
    }
    candidates.sort_unstable();
    candidates.dedup();
    let mut steps = candidates.len() as u64;
    let mut saw_partial = false;

    // Settled cells: `true` supported, `false` part of a returned region.
    let mut settled: CellMap<bool> = CellMap::default();
    let mut out = Vec::new();
    let mut flood: CellSet = CellSet::default();
    let mut order: Vec<CellCoord> = Vec::new();
    let mut queue: VecDeque<(CellCoord, CoarseCell)> = VecDeque::new();
    for start in candidates {
        if settled.contains_key(&CellKey(start)) {
            continue;
        }
        let Seen::Cell(cell) = cells.get(start, params.solid_min, &mats, &mut reader) else {
            continue;
        };
        if cell.solid > 0 && cell.solid < 512 {
            saw_partial = true;
        }
        if cell.solid < params.solid_min {
            continue;
        }
        flood.clear();
        order.clear();
        queue.clear();
        flood.insert(CellKey(start));
        order.push(start);
        queue.push_back((start, cell));
        let mut supported = false;
        'flood: while let Some((c, cell)) = queue.pop_front() {
            if cell.solid > 0 && cell.solid < 512 {
                saw_partial = true;
            }
            if rules.holds(c, cell) {
                supported = true;
                break;
            }
            for n in neighbors(c) {
                let key = CellKey(n);
                if flood.contains(&key) {
                    continue;
                }
                if settled.get(&key) == Some(&true) {
                    supported = true;
                    break 'flood;
                }
                let Seen::Cell(ncell) = cells.get(n, params.solid_min, &mats, &mut reader) else {
                    supported = true;
                    break 'flood;
                };
                if ncell.solid > 0 && ncell.solid < 512 {
                    saw_partial = true;
                }
                if ncell.solid < params.solid_min {
                    continue;
                }
                flood.insert(key);
                order.push(n);
                if order.len() > cap {
                    supported = true;
                    break 'flood;
                }
                queue.push_back((n, ncell));
            }
        }
        steps += order.len() as u64;
        for &c in &order {
            settled.insert(CellKey(c), supported);
        }
        if !supported {
            let mut region = order.clone();
            region.sort_unstable();
            let (counts, aabb) = measure(&map, &mats, &region);
            out.push(Region {
                cells: region,
                counts,
                aabb,
            });
        }
    }
    (out, steps, saw_partial)
}

/// Minimum solid voxel count for a voxel-level disconnected component (`2 x 2 x 2` = `20 cm`
/// pebble at 10 cm voxels) so stray single-voxel surface specks do not spawn rigid bodies.
const MIN_DETACH_VOXELS: u32 = 8;
/// Maximum solid voxels in one voxel-level disconnected component (`2048` full `8^3` bricks,
/// covering `60 m` giant trees and tall Gothic spires).
const MAX_DETACH_VOXELS: u32 = 1_048_576;
/// Maximum inclusive voxel span per axis of one voxel-level disconnected component (`102.4 m`,
/// matching `WorldLimits::edit_axis_max = 1024`) so hand-severed giant trees and Gothic spires
/// detach whole across split bricks.
const MAX_DETACH_AXIS: i64 = 1024;

const FACE_X0: u64 = 0x0101_0101_0101_0101;
const FACE_X7: u64 = 0x8080_8080_8080_8080;
const FACE_Y0: u64 = 0x0000_0000_0000_00FF;
const FACE_Y7: u64 = 0xFF00_0000_0000_0000;
const NOT_X0: u64 = !FACE_X0;
const NOT_X7: u64 = !FACE_X7;

#[inline]
fn mask_popcount(m: [u64; 8]) -> u32 {
    m.iter().map(|w| w.count_ones()).sum()
}

#[inline]
fn mask_any(m: [u64; 8]) -> bool {
    m.iter().any(|&w| w != 0)
}

#[inline]
fn mask_overlap(a: [u64; 8], b: [u64; 8]) -> bool {
    (0..8).any(|z| (a[z] & b[z]) != 0)
}

#[inline]
fn mask_or(a: [u64; 8], b: [u64; 8]) -> [u64; 8] {
    std::array::from_fn(|z| a[z] | b[z])
}

#[inline]
fn mask_and(a: [u64; 8], b: [u64; 8]) -> [u64; 8] {
    std::array::from_fn(|z| a[z] & b[z])
}

#[inline]
fn mask_and_not(a: [u64; 8], b: [u64; 8]) -> [u64; 8] {
    std::array::from_fn(|z| a[z] & !b[z])
}

fn first_bit_mask(m: [u64; 8]) -> Option<[u64; 8]> {
    for (z, &w) in m.iter().enumerate() {
        if w != 0 {
            let mut out = [0u64; 8];
            out[z] = 1u64 << w.trailing_zeros();
            return Some(out);
        }
    }
    None
}

fn dilate_once(m: [u64; 8]) -> [u64; 8] {
    let mut out = [0u64; 8];
    for z in 0..8 {
        let r = m[z];
        let mut next = r | ((r & NOT_X0) >> 1) | ((r & NOT_X7) << 1) | (r >> 8) | (r << 8);
        if z > 0 {
            next |= m[z - 1];
        }
        if z < 7 {
            next |= m[z + 1];
        }
        out[z] = next;
    }
    out
}

/// Bit-parallel 6-connected dilation of `seed` inside an `8^3` brick's `solid` mask.
fn flood_in_brick(seed: [u64; 8], solid: [u64; 8]) -> [u64; 8] {
    let mut reached = mask_and(seed, solid);
    if !mask_any(reached) {
        return [0; 8];
    }
    if solid == [u64::MAX; 8] {
        return [u64::MAX; 8];
    }
    loop {
        let mut changed = false;
        for z in 0..8 {
            let r = reached[z];
            let mut next = r | ((r & NOT_X0) >> 1) | ((r & NOT_X7) << 1) | (r >> 8) | (r << 8);
            if z > 0 {
                next |= reached[z - 1];
            }
            if z < 7 {
                next |= reached[z + 1];
            }
            next &= solid[z];
            if next != r {
                reached[z] = next;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    reached
}

/// Maps the boundary voxels of `m` on face `dir` (`-x, +x, -y, +y, -z, +z`) to the adjacent
/// opposite face inside the neighbouring `8^3` brick.
fn face_seed(m: [u64; 8], dir: usize) -> [u64; 8] {
    match dir {
        0 => std::array::from_fn(|z| (m[z] & FACE_X0) << 7),
        1 => std::array::from_fn(|z| (m[z] & FACE_X7) >> 7),
        2 => std::array::from_fn(|z| (m[z] & FACE_Y0) << 56),
        3 => std::array::from_fn(|z| (m[z] & FACE_Y7) >> 56),
        4 => [0, 0, 0, 0, 0, 0, 0, m[0]],
        5 => [m[7], 0, 0, 0, 0, 0, 0, 0],
        _ => unreachable!(),
    }
}

/// Neighbour of `c` in direction `dir` (`0..6`: `-x, +x, -y, +y, -z, +z`), `None` on overflow.
fn neighbor_dir(c: CellCoord, dir: usize) -> Option<CellCoord> {
    let mut n = c.0;
    let k = dir / 2;
    n[k] = if dir.is_multiple_of(2) {
        n[k].checked_sub(1)?
    } else {
        n[k].checked_add(1)?
    };
    Some(CellCoord(n))
}

/// Inclusive world-voxel bounds of non-zero mask `m` inside brick `c`.
fn mask_bounds(c: CellCoord, m: [u64; 8]) -> ([i64; 3], [i64; 3]) {
    let base = c.0.map(|v| i64::from(v) * i64::from(BRICK_EDGE));
    let mut z_lo = 8i64;
    let mut z_hi = -1i64;
    let mut or_all = 0u64;
    for (z, &w) in m.iter().enumerate() {
        if w != 0 {
            z_lo = z_lo.min(z as i64);
            z_hi = z_hi.max(z as i64);
            or_all |= w;
        }
    }
    let y_lo = i64::from(or_all.trailing_zeros() / 8);
    let y_hi = i64::from((63 - or_all.leading_zeros()) / 8);
    let mut x_bits = 0u8;
    for y in 0..8 {
        x_bits |= (or_all >> (8 * y)) as u8;
    }
    let x_lo = i64::from(x_bits.trailing_zeros());
    let x_hi = i64::from(7 - x_bits.leading_zeros());
    (
        [base[0] + x_lo, base[1] + y_lo, base[2] + z_lo],
        [base[0] + x_hi, base[1] + y_hi, base[2] + z_hi],
    )
}

/// Extracts `(detachable_solid, indestructible_anchor)` 512-bit masks of `brick`, excluding
/// `AIR` and `LIQUID` voxels from both.
fn brick_voxel_masks(brick: &Brick, mats: &MaterialTable) -> ([u64; 8], [u64; 8]) {
    match brick {
        Brick::Uniform(AIR) => ([0; 8], [0; 8]),
        Brick::Uniform(m) => {
            if mats.is_liquid(*m) {
                ([0; 8], [0; 8])
            } else if mats.is_indestructible(*m) {
                ([0; 8], [u64::MAX; 8])
            } else {
                ([u64::MAX; 8], [0; 8])
            }
        }
        Brick::Full(p) => {
            if p.class() != PackedClass::Wide {
                let pal = p.palette();
                if !pal
                    .iter()
                    .any(|&m| mats.is_liquid(m) || mats.is_indestructible(m))
                {
                    return (p.mask(), [0; 8]);
                }
            }
            let mut v = [AIR; crate::coords::BRICK_VOXELS];
            p.decode(&mut v);
            let mut solid = [0u64; 8];
            let mut anchor = [0u64; 8];
            for (idx, &m) in v.iter().enumerate() {
                if m == AIR || mats.is_liquid(m) {
                    continue;
                }
                let bit = 1u64 << (idx & 63);
                if mats.is_indestructible(m) {
                    anchor[idx >> 6] |= bit;
                } else {
                    solid[idx >> 6] |= bit;
                }
            }
            (solid, anchor)
        }
    }
}

/// Whether any reached voxel in brick `c` lies on an anchored outer voxel face of the extent.
fn voxel_extent_anchored(
    c: CellCoord,
    reached: [u64; 8],
    faces: Option<([i64; 3], [i64; 3])>,
) -> bool {
    let Some((lo, hi)) = faces else {
        return false;
    };
    let cx = i64::from(c.0[0]);
    let cy = i64::from(c.0[1]);
    let cz = i64::from(c.0[2]);
    (cx == lo[0] && reached.iter().any(|&w| (w & FACE_X0) != 0))
        || (cx == hi[0] && reached.iter().any(|&w| (w & FACE_X7) != 0))
        || (cy == lo[1] && reached.iter().any(|&w| (w & FACE_Y0) != 0))
        || (cy == hi[1] && reached.iter().any(|&w| (w & FACE_Y7) != 0))
        || (cz == lo[2] && reached[0] != 0)
        || (cz == hi[2] && reached[7] != 0)
}

/// Cached per-brick `(solid, anchor)` lookup for the voxel-level support flood. `None` marks a
/// brick in a chunk absent from `grid` or `world` while inside the extent (or in an unbounded
/// world): unknown, hence an anchor.
struct VoxelMasks<'a> {
    world: &'a World,
    grid: &'a CoarseGrid,
    mats: &'a MaterialTable,
    reader: ChunkReader<'a>,
    cache: CellMap<Option<([u64; 8], [u64; 8])>>,
}

impl<'a> VoxelMasks<'a> {
    fn new(
        world: &'a World,
        grid: &'a CoarseGrid,
        map: &'a ChunkMap,
        mats: &'a MaterialTable,
    ) -> Self {
        Self {
            world,
            grid,
            mats,
            reader: ChunkReader::new(map),
            cache: CellMap::default(),
        }
    }

    fn get(&mut self, c: CellCoord) -> Option<([u64; 8], [u64; 8])> {
        let key = CellKey(c);
        if let Some(&cached) = self.cache.get(&key) {
            return cached;
        }
        let (chunk, slot) = c.split();
        let val = if self.grid.contains(chunk) {
            if let Some(ch) = self.reader.chunk(chunk) {
                Some(brick_voxel_masks(ch.brick(slot), self.mats))
            } else {
                let e = self.world.extent();
                (!e.is_empty() && !e.contains(chunk)).then_some(([0; 8], [0; 8]))
            }
        } else {
            let e = self.world.extent();
            (!e.is_empty() && !e.contains(chunk)).then_some(([0; 8], [0; 8]))
        };
        self.cache.insert(key, val);
        val
    }
}

impl SupportSettings {
    /// Runs [`find_unsupported_with_stats`] first, sweeping attached `< solid_min` non-empty
    /// fringe bricks lacking a supported path into each coarse region (ADR-0139). When coarse
    /// brick connectivity reports no regions while touching at least one partial brick
    /// (`0 < solid < 512`), falls back to [`SupportSettings::find_disconnected_voxels_with_stats`]
    /// to detect voxel-level severing across split bricks, non-touching adjacent brick faces and
    /// small floating pieces.
    pub fn find_unsupported_or_disconnected_with_stats(
        &self,
        world: &World,
        grid: &CoarseGrid,
        anchors: &Anchors<'_>,
        changed: &[CellCoord],
    ) -> (Vec<Region>, u64) {
        let (mut regions, coarse_steps, saw_partial) =
            find_unsupported_with_stats_and_partial(world, grid, self, anchors, changed);
        if !regions.is_empty() {
            let fringe_steps =
                crate::stress::sweep_fringe_into_regions(world, grid, self, anchors, &mut regions);
            return (regions, coarse_steps.saturating_add(fringe_steps));
        }
        if !saw_partial {
            return (regions, coarse_steps);
        }
        let (mut voxel_regions, voxel_steps) =
            self.find_disconnected_voxels_with_stats(world, grid, anchors, changed);
        let fringe_steps = crate::stress::sweep_isolated_fringe_regions(
            world,
            grid,
            self,
            anchors,
            changed,
            &mut voxel_regions,
        );
        (
            voxel_regions,
            coarse_steps
                .saturating_add(voxel_steps)
                .saturating_add(fringe_steps),
        )
    }

    /// Finds 6-disconnected floating solid voxel components in `changed` and their 6-neighbours
    /// using bit-parallel `8^3` brick masks.
    ///
    /// Returns `(regions, steps)` in deterministic ascending seed order. Each returned [`Region`]
    /// holds the cells covering one disconnected component (`>= min(solid_min, 8).max(1)` solid
    /// voxels, capped at `max_region` cells, `1_048_576` voxels and `1024`-voxel axis span), its exact
    /// per-material voxel counts (excluding anchored voxels in split bricks and `LIQUID` voxels),
    /// and its tight inclusive voxel bounds.
    pub fn find_disconnected_voxels_with_stats(
        &self,
        world: &World,
        grid: &CoarseGrid,
        anchors: &Anchors<'_>,
        changed: &[CellCoord],
    ) -> (Vec<Region>, u64) {
        if changed.is_empty() {
            return (Vec::new(), 0);
        }
        let map: std::sync::RwLockReadGuard<'_, ChunkMap> = read(&world.store.chunks);
        let mats = read(&world.materials);
        let rules = AnchorRules::new(world, &mats, self, anchors);
        let mut masks = VoxelMasks::new(world, grid, &map, &mats);
        let max_cells = usize::try_from(self.max_region).unwrap_or(usize::MAX);
        let min_voxels = u32::from(self.solid_min).clamp(1, MIN_DETACH_VOXELS);

        let changed = unique_cells(changed);
        let mut candidates: Vec<CellCoord> = Vec::with_capacity(changed.len().saturating_mul(7));
        for &c in changed.as_ref() {
            candidates.push(c);
            candidates.extend(neighbors(c));
        }
        candidates.sort_unstable();
        candidates.dedup();
        let mut steps = 0u64;

        let mut settled_supported: CellMap<[u64; 8]> = CellMap::default();
        let mut settled_detached: CellMap<[u64; 8]> = CellMap::default();
        let mut out = Vec::new();
        let mut state = VoxelFloodState::default();

        for start in candidates {
            let Some((solid, anchor)) = masks.get(start) else {
                continue;
            };
            if !mask_any(solid) {
                continue;
            }
            let sup_here = settled_supported
                .get(&CellKey(start))
                .copied()
                .unwrap_or([0; 8]);
            let det_here = settled_detached
                .get(&CellKey(start))
                .copied()
                .unwrap_or([0; 8]);
            let mut rem = mask_and_not(solid, mask_or(sup_here, det_here));

            while let Some(seed) = first_bit_mask(rem) {
                let grown = flood_in_brick(seed, solid);
                let (supported, total_voxels) = state.run(
                    (start, grown, anchor),
                    max_cells,
                    &rules,
                    &mut masks,
                    &settled_supported,
                );
                steps += state.order.len() as u64;
                for &fc in &state.order {
                    let fm = state.masks[&CellKey(fc)];
                    let target = if supported {
                        &mut settled_supported
                    } else {
                        &mut settled_detached
                    };
                    target
                        .entry(CellKey(fc))
                        .and_modify(|e| *e = mask_or(*e, fm))
                        .or_insert(fm);
                    if fc == start {
                        rem = mask_and_not(rem, fm);
                    }
                }
                if !supported && total_voxels >= min_voxels {
                    let mut cells = state.order.clone();
                    cells.sort_unstable();
                    let (counts, aabb) = measure_masked(&map, &mats, &cells, &state.masks);
                    if !counts.is_empty() {
                        out.push(Region {
                            cells,
                            counts,
                            aabb,
                        });
                    }
                }
            }
        }
        (out, steps)
    }
}

/// Reusable scratch buffers for one bit-parallel voxel component BFS.
#[derive(Default)]
struct VoxelFloodState {
    masks: CellMap<[u64; 8]>,
    order: Vec<CellCoord>,
    queue: VecDeque<(CellCoord, [u64; 8])>,
}

impl VoxelFloodState {
    fn run(
        &mut self,
        (start, grown, start_anchor): (CellCoord, [u64; 8], [u64; 8]),
        max_cells: usize,
        rules: &AnchorRules<'_>,
        masks: &mut VoxelMasks<'_>,
        settled_supported: &CellMap<[u64; 8]>,
    ) -> (bool, u32) {
        self.masks.clear();
        self.order.clear();
        self.queue.clear();

        let is_anchored = |c: CellCoord, bits: [u64; 8], anchor: [u64; 8]| {
            rules.explicit.binary_search(&c).is_ok()
                || voxel_extent_anchored(c, bits, rules.faces)
                || (mask_any(anchor) && mask_overlap(dilate_once(bits), anchor))
                || settled_supported
                    .get(&CellKey(c))
                    .is_some_and(|&sup| mask_overlap(bits, sup))
        };

        let mut supported = is_anchored(start, grown, start_anchor);
        let mut total_voxels = mask_popcount(grown);
        let (mut bb_lo, mut bb_hi) = mask_bounds(start, grown);
        self.masks.insert(CellKey(start), grown);
        self.order.push(start);
        if !supported {
            if self.order.len() > max_cells || total_voxels > MAX_DETACH_VOXELS {
                supported = true;
            } else {
                self.queue.push_back((start, grown));
            }
        }

        'flood: while let Some((cur, added)) = self.queue.pop_front() {
            for dir in 0..6 {
                let incoming = face_seed(added, dir);
                if !mask_any(incoming) {
                    continue;
                }
                let Some(n) = neighbor_dir(cur, dir) else {
                    supported = true;
                    break 'flood;
                };
                let Some((n_solid, n_anchor)) = masks.get(n) else {
                    supported = true;
                    break 'flood;
                };
                if mask_overlap(incoming, n_anchor) {
                    supported = true;
                    break 'flood;
                }
                let prev = self.masks.get(&CellKey(n)).copied().unwrap_or([0; 8]);
                let fresh = mask_and_not(mask_and(incoming, n_solid), prev);
                if !mask_any(fresh) {
                    continue;
                }
                let n_grown = flood_in_brick(fresh, n_solid);
                if is_anchored(n, n_grown, n_anchor) {
                    supported = true;
                    break 'flood;
                }
                let new_bits = mask_and_not(n_grown, prev);
                if !mask_any(new_bits) {
                    continue;
                }
                total_voxels += mask_popcount(new_bits);
                let (nlo, nhi) = mask_bounds(n, new_bits);
                for k in 0..3 {
                    bb_lo[k] = bb_lo[k].min(nlo[k]);
                    bb_hi[k] = bb_hi[k].max(nhi[k]);
                }
                if prev == [0; 8] {
                    self.order.push(n);
                }
                self.masks.insert(CellKey(n), mask_or(prev, n_grown));
                if self.order.len() > max_cells
                    || total_voxels > MAX_DETACH_VOXELS
                    || (0..3).any(|k| bb_hi[k] - bb_lo[k] + 1 > MAX_DETACH_AXIS)
                {
                    supported = true;
                    break 'flood;
                }
                self.queue.push_back((n, new_bits));
            }
        }
        (supported, total_voxels)
    }
}

/// Per-material counts and inclusive voxel bounds of only the masked voxels in `cells`
/// (ascending), ignoring `AIR`, `LIQUID` and `INDESTRUCTIBLE` voxels.
fn measure_masked(
    map: &ChunkMap,
    mats: &MaterialTable,
    cells: &[CellCoord],
    masks: &CellMap<[u64; 8]>,
) -> (Vec<(MaterialId, u32)>, (VoxelCoord, VoxelCoord)) {
    let mut tally = Tally::new(mats.len());
    let be = BRICK_EDGE;
    let be64 = i64::from(be);
    let mut i = 0;
    while i < cells.len() {
        let chunk_coord = cells[i].split().0;
        let run = cells[i..]
            .iter()
            .take_while(|c| c.split().0 == chunk_coord)
            .count();
        if let Some(chunk) = map.get(&chunk_coord) {
            let chunk = read(chunk);
            for &c in &cells[i..i + run] {
                let mask = masks.get(&CellKey(c)).copied().unwrap_or([0; 8]);
                if !mask_any(mask) {
                    continue;
                }
                let min = c.0.map(|v| i64::from(v) * be64);
                match chunk.brick(c.split().1) {
                    Brick::Uniform(AIR) => {}
                    Brick::Uniform(m) => {
                        if mats.is_liquid(*m) || mats.is_indestructible(*m) {
                            continue;
                        }
                        tally.count(*m, mask_popcount(mask));
                        let (lo, hi) = mask_bounds(c, mask);
                        tally.bound(lo, hi);
                    }
                    Brick::Full(p) => {
                        let mut v = [AIR; crate::coords::BRICK_VOXELS];
                        p.decode(&mut v);
                        let (mut lo, mut hi) = ([be; 3], [-1; 3]);
                        for (idx, &m) in v.iter().enumerate() {
                            if (mask[idx >> 6] >> (idx & 63)) & 1 == 0 {
                                continue;
                            }
                            if m == AIR || mats.is_liquid(m) || mats.is_indestructible(m) {
                                continue;
                            }
                            tally.count(m, 1);
                            let l = local_of_index(idx).map(|x| x as i32);
                            lo = [0, 1, 2].map(|k| lo[k].min(l[k]));
                            hi = [0, 1, 2].map(|k| hi[k].max(l[k]));
                        }
                        if hi[0] >= 0 {
                            tally.bound(
                                [0, 1, 2].map(|k| min[k] + i64::from(lo[k])),
                                [0, 1, 2].map(|k| min[k] + i64::from(hi[k])),
                            );
                        }
                    }
                }
            }
        }
        i += run;
    }
    let aabb = tally.aabb().unwrap_or_else(|| {
        let lo = cells.iter().fold([i32::MAX; 3], |a, c| {
            [0, 1, 2].map(|k| a[k].min(c.0[k].saturating_mul(be)))
        });
        let hi = cells.iter().fold([i32::MIN; 3], |a, c| {
            [0, 1, 2].map(|k| a[k].max(c.0[k].saturating_mul(be).saturating_add(be - 1)))
        });
        (VoxelCoord(lo), VoxelCoord(hi))
    });
    (tally.changed_from(), aabb)
}

/// Per-material solid voxel counts (ascending by material) and the inclusive bounds of the
/// solid voxels of the bricks of `cells` (ascending); the cells' own bounds when no voxel is
/// solid. Bricks in chunks that are not resident count as air; `LIQUID` voxels are ignored.
pub(crate) fn measure(
    map: &ChunkMap,
    mats: &MaterialTable,
    cells: &[CellCoord],
) -> (Vec<(MaterialId, u32)>, (VoxelCoord, VoxelCoord)) {
    let has_liquid = mats.has_liquid();
    let mut tally = Tally::new(mats.len());
    let be = BRICK_EDGE;
    let be64 = i64::from(be);
    let mut i = 0;
    while i < cells.len() {
        let chunk_coord = cells[i].split().0;
        let run = cells[i..]
            .iter()
            .take_while(|c| c.split().0 == chunk_coord)
            .count();
        if let Some(chunk) = map.get(&chunk_coord) {
            let chunk = read(chunk);
            for &c in &cells[i..i + run] {
                let min = c.0.map(|v| i64::from(v) * be64);
                match chunk.brick(c.split().1) {
                    Brick::Uniform(AIR) => {}
                    Brick::Uniform(m) => {
                        if has_liquid && mats.is_liquid(*m) {
                            continue;
                        }
                        tally.count(*m, 512);
                        tally.bound(min, min.map(|v| v + be64 - 1));
                    }
                    Brick::Full(p) => {
                        let mut v = [AIR; crate::coords::BRICK_VOXELS];
                        p.decode(&mut v);
                        let (mut lo, mut hi) = ([be; 3], [-1; 3]);
                        for (idx, &m) in v.iter().enumerate() {
                            if m == AIR || (has_liquid && mats.is_liquid(m)) {
                                continue;
                            }
                            tally.count(m, 1);
                            let l = local_of_index(idx).map(|x| x as i32);
                            lo = [0, 1, 2].map(|k| lo[k].min(l[k]));
                            hi = [0, 1, 2].map(|k| hi[k].max(l[k]));
                        }
                        if hi[0] >= 0 {
                            tally.bound(
                                [0, 1, 2].map(|k| min[k] + i64::from(lo[k])),
                                [0, 1, 2].map(|k| min[k] + i64::from(hi[k])),
                            );
                        }
                    }
                }
            }
        }
        i += run;
    }
    let aabb = tally.aabb().unwrap_or_else(|| {
        let lo = cells.iter().fold([i32::MAX; 3], |a, c| {
            [0, 1, 2].map(|k| a[k].min(c.0[k].saturating_mul(be)))
        });
        let hi = cells.iter().fold([i32::MIN; 3], |a, c| {
            [0, 1, 2].map(|k| a[k].max(c.0[k].saturating_mul(be).saturating_add(be - 1)))
        });
        (VoxelCoord(lo), VoxelCoord(hi))
    });
    (tally.changed_from(), aabb)
}
