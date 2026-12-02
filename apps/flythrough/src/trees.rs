//! The outdoor testbed's trees: [`TREE_VARIANTS`] trees built once per seed as masked
//! prefabs, stood at generation time on the scatter cells of a fixed forest box around the
//! mouth and the forest spawn. Every value is an integer function of the seed and the cell or
//! voxel coordinate, so chunks generate in any order on any thread with identical bytes.
//!
//! **A tree** ([`build_tree`]) of a [`TreeShape`] is a trunk of [`BARK`], the voxels with
//! `dx^2 + dy^2 <= rt^2` about its axis column from [`TRUNK_SINK`] voxels under its base to
//! `base + height - 1`, and a canopy of one of [`LEAF_ROWS`] (the variant's, [`leaf_row`]), the
//! voxels with `dx^2 + dy^2 + dz^2 <= rc^2` about `(axis, base + height)` that an integer hash
//! keeps with probability `leaf_fill / 256`.
//! Bark wins over leaf. Every other voxel of its box is left unwritten, so the world around a
//! tree stays as it was. The prefab's frame puts the axis column at `(rc, rc)` and the base at
//! z = [`TRUNK_SINK`], so a quarter turn about z keeps the axis where it was.
//!
//! **The placement** ([`ForestSource`]): one layer of `svet_world`'s scatter (ADR-0091) over
//! cells of [`TREE_CELL`] voxels, spaced [`TREE_RADIUS`] voxels apart, its density
//! [`TreeDensity::density`] inside [`tree_box`] and none outside. No axis lies within
//! [`MOUTH_CLEAR`] voxels of [`MOUTH`], within [`PATH_CLEAR`] of the xy segment from the
//! `outside` spawn's column to the mouth, or within [`FOREST_CLEAR`] of [`FOREST`]. A survivor
//! plants one of the variants by weight (all equal), in one of four z turns, its base the
//! surface height of its axis column. A chunk is the hills' with every tree whose box meets it
//! written over them by `svet_world::PlantedSource`, in its order (a later tree winning where
//! two overlap); the list here ([`ForestSource::placements`]) is that order over the box.
//!
//! **The far field** (ADR-0028): under the canopy's envelope ([`FarCanopy::Envelope`], the
//! default) every cell that meets a tree's box takes the envelope's material at its test
//! voxel ([`FarTrees::Sampled`], the default), and no full chunk is generated; the
//! [`FarTrees::Exact`] arm instead reduces it from that tree's chunks at full detail with the
//! canopy solid. Under [`FarCanopy::Voxels`] the cells are always that reduction, with the
//! canopy as the leaf fill keeps it.

use std::collections::HashMap;
use std::sync::Arc;

use svet_world::hash::hash3;
use svet_world::plant::{Layer, z_turn};
use svet_world::{
    BRICK_EDGE, Brick, CHUNK_BRICKS, CHUNK_EDGE, Chunk, ChunkCoord, ChunkMips, ClipCoord, ClipFill,
    Halo, Item, MaterialId, MipRule, PlantSurface, PlantedSource, Prefab, Scattered, WorldSource,
    brick_of_slot, brick_slot, index_in_brick,
};

use crate::outdoor::{BARK, FOREST, LEAF_ROWS, MOUTH, OUTSIDE_RUN, OutdoorSource};

pub mod grown;

/// The scatter cell's edge in voxels, `2^TREE_CELL_LOG2`.
pub const TREE_CELL_LOG2: u8 = 5;
pub const TREE_CELL: i32 = 1 << TREE_CELL_LOG2;
/// No two trees' axes closer than this, in voxels.
pub const TREE_RADIUS: u16 = 30;
/// The trees built per seed.
pub const TREE_VARIANTS: usize = 16;
/// [`TreeDensity::Sparse`]'s density.
pub const SPARSE_DENSITY: u16 = 2816;
/// `--leaf-fill` by default: a canopy voxel is kept when its hash's low byte is under this.
pub const LEAF_FILL: u32 = 64;
/// The trunk reaches this many voxels under the base, so no tree floats on a slope.
pub const TRUNK_SINK: i32 = 12;
/// The forest box's edge in voxels, square in xy ([`tree_box`]).
pub const TREE_BOX_EDGE: i32 = 3072;
/// No tree's axis within this many voxels of [`MOUTH`]: the largest canopy radius is 29, so
/// no bark or leaf voxel lies within 121.
pub const MOUTH_CLEAR: i64 = 150;
/// No tree's axis within this many voxels of the xy segment from the `outside` spawn's
/// column to [`MOUTH`].
pub const PATH_CLEAR: i64 = 60;
/// No tree's axis within this many voxels of [`FOREST`].
pub const FOREST_CLEAR: i64 = 10;
/// The largest canopy radius a [`TreeShape`] draws.
pub const MAX_CANOPY: i32 = 29;

const VARIANT_SALT: u64 = 0x7EE5_0000_0000_0002;
const LEAF_SALT: u64 = 0x7EE5_0000_0000_0003;

/// `--trees`: the scatter's density.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TreeDensity {
    /// Bare hills.
    None,
    /// About a tenth of the forest's trees; the outdoor source's default.
    #[default]
    Sparse,
    /// About one tree per 48 x 48 voxels.
    Forest,
}

impl TreeDensity {
    pub const ALL: [Self; 3] = [Self::None, Self::Sparse, Self::Forest];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sparse => "sparse",
            Self::Forest => "forest",
        }
    }

    /// The banner's source text for the outdoor hills with these trees: `outdoor, trees forest`.
    pub fn source_words(self) -> &'static str {
        match self {
            Self::None => "outdoor, trees none",
            Self::Sparse => "outdoor, trees sparse",
            Self::Forest => "outdoor, trees forest",
        }
    }

    /// [`TreeDensity::source_words`] under `form`: the grown form names itself in place of
    /// `trees` (`outdoor, grown forest`), so the banner's row keeps its width.
    pub fn source_words_in(self, form: TreeForm) -> &'static str {
        match (form, self) {
            (TreeForm::Grown, Self::Sparse) => "outdoor, grown sparse",
            (TreeForm::Grown, Self::Forest) => "outdoor, grown forest",
            _ => self.source_words(),
        }
    }

    /// The grown form's densities (of 65535) of its three layers: trees, shrubs, logs.
    pub fn grown_densities(self) -> [u16; 3] {
        match self {
            Self::None => [0; 3],
            Self::Sparse => [SPARSE_DENSITY, 8192, 2048],
            Self::Forest => [u16::MAX, 32768, 8192],
        }
    }

    /// The scatter's density (of 65535) inside [`tree_box`].
    pub fn density(self) -> u16 {
        match self {
            Self::None => 0,
            Self::Sparse => SPARSE_DENSITY,
            Self::Forest => u16::MAX,
        }
    }

    /// The next density in [`TreeDensity::ALL`], back to the first after the last.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&d| d == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// `--tree-form`: the trees' prefabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TreeForm {
    /// A trunk and a hashed sphere of leaves per variant ([`build_tree`]), one layer.
    #[default]
    Classic,
    /// Grown by space colonisation ([`grown`]): broadleaf, conifer and bare trees, shrubs and
    /// logs in three layers, roots on the broadleaf and bare trees.
    Grown,
}

impl TreeForm {
    pub const ALL: [Self; 2] = [Self::Classic, Self::Grown];

    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Grown => "grown",
        }
    }
}

/// A tree's proportions in voxels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeShape {
    /// 2 or 3.
    pub trunk_r: i32,
    /// 50 to 89: the trunk's voxels from the base up.
    pub height: i32,
    /// 18 to 29.
    pub canopy_r: i32,
}

impl TreeShape {
    /// The shape drawn from the bits of `h`.
    pub fn from_hash(h: u64) -> Self {
        Self {
            trunk_r: 2 + (h & 1) as i32,
            height: 50 + ((h >> 1) % 40) as i32,
            canopy_r: 18 + ((h >> 8) % 12) as i32,
        }
    }

    /// The prefab's box: `2 rc + 1` square, from [`TRUNK_SINK`] under the base to the
    /// canopy's top.
    pub fn size(self) -> [u32; 3] {
        let e = (2 * self.canopy_r + 1) as u32;
        [e, e, (TRUNK_SINK + self.height + self.canopy_r + 1) as u32]
    }

    /// The axis column's local xy, `(rc, rc)`.
    pub fn axis(self) -> [i32; 2] {
        [self.canopy_r; 2]
    }

    /// The canopy's centre in the prefab's frame.
    pub fn canopy_centre(self) -> [i32; 3] {
        [self.canopy_r, self.canopy_r, TRUNK_SINK + self.height]
    }

    /// Whether local voxel `l` is trunk.
    pub fn is_trunk(self, l: [i32; 3]) -> bool {
        let [dx, dy] = [l[0] - self.canopy_r, l[1] - self.canopy_r].map(i64::from);
        let rt = i64::from(self.trunk_r);
        dx * dx + dy * dy <= rt * rt && (0..TRUNK_SINK + self.height).contains(&l[2])
    }

    /// Whether local voxel `l` lies in the canopy's sphere.
    pub fn in_canopy(self, l: [i32; 3]) -> bool {
        let c = self.canopy_centre();
        let d: i64 = (0..3).map(|k| i64::from(l[k] - c[k]).pow(2)).sum();
        d <= i64::from(self.canopy_r).pow(2)
    }
}

/// The tree of `shape` as a masked prefab: [`BARK`] on the trunk, `leaf` on the canopy
/// voxels whose hash of `(leaf_seed, local voxel)` has its low byte under `leaf_fill` (256
/// keeps every one), nothing written elsewhere.
pub fn build_tree(shape: TreeShape, leaf_seed: u64, leaf_fill: u32, leaf: MaterialId) -> Prefab {
    let size = shape.size();
    let n = size.iter().map(|&s| s as usize).product::<usize>();
    let mut voxels = vec![svet_world::AIR; n];
    let mut mask = vec![0u64; n.div_ceil(64)];
    let mut i = 0usize;
    for z in 0..size[2] as i32 {
        for y in 0..size[1] as i32 {
            for x in 0..size[0] as i32 {
                let l = [x, y, z];
                let m = if shape.is_trunk(l) {
                    Some(BARK)
                } else if shape.in_canopy(l)
                    && (hash3(leaf_seed ^ LEAF_SALT, l) & 255) < u64::from(leaf_fill)
                {
                    Some(leaf)
                } else {
                    None
                };
                if let Some(m) = m {
                    voxels[i] = m;
                    mask[i / 64] |= 1 << (i % 64);
                }
                i += 1;
            }
        }
    }
    Prefab::new(size, voxels, Some(mask))
}

/// Variant `v`'s leaf row for `seed`: one of [`LEAF_ROWS`] by a hash of the seed and `v`.
pub fn leaf_row(seed: u64, v: usize) -> MaterialId {
    let h = hash3(seed ^ VARIANT_SALT, [v as i32, 1, 0]);
    LEAF_ROWS[(h % LEAF_ROWS.len() as u64) as usize]
}

/// Variant `v`'s shape for `seed`.
pub fn variant_shape(seed: u64, v: usize) -> TreeShape {
    TreeShape::from_hash(hash3(seed ^ VARIANT_SALT, [v as i32, 0, 0]))
}

/// The forest box's xy corners, inclusive minimum and exclusive maximum: [`TREE_BOX_EDGE`]
/// square, centred between [`MOUTH`] and [`FOREST`].
pub fn tree_box() -> [[i32; 2]; 2] {
    let c = [0, 1].map(|k| (MOUTH[k] + FOREST[k]) / 2);
    let h = TREE_BOX_EDGE / 2;
    [[c[0] - h, c[1] - h], [c[0] + h, c[1] + h]]
}

/// Whether a tree's axis at column `a` is kept out: near [`MOUTH`], the path from the
/// `outside` spawn to it, or [`FOREST`].
pub fn axis_excluded(a: [i32; 2]) -> bool {
    let d2 = |p: [i32; 2]| -> i64 { (0..2).map(|k| i64::from(a[k] - p[k]).pow(2)).sum() };
    if d2(MOUTH) <= MOUTH_CLEAR * MOUTH_CLEAR || d2(FOREST) <= FOREST_CLEAR * FOREST_CLEAR {
        return true;
    }
    // The segment from the outside spawn's column to the mouth, compared exactly.
    let s = [MOUTH[0] - OUTSIDE_RUN, MOUTH[1]].map(i64::from);
    let e = MOUTH.map(i64::from);
    let p = a.map(i64::from);
    let d = [e[0] - s[0], e[1] - s[1]];
    let w = [p[0] - s[0], p[1] - s[1]];
    let dd = d[0] * d[0] + d[1] * d[1];
    let wd = w[0] * d[0] + w[1] * d[1];
    let ww = w[0] * w[0] + w[1] * w[1];
    let r2 = PATH_CLEAR * PATH_CLEAR;
    if wd <= 0 {
        ww <= r2
    } else if wd >= dd {
        d2(MOUTH) <= r2
    } else {
        i128::from(ww) * i128::from(dd) - i128::from(wd).pow(2) <= i128::from(r2 * dd)
    }
}

/// One tree stood in the world.
#[derive(Clone, Debug)]
pub struct Placement {
    /// The variant's index and shape.
    pub variant: usize,
    pub shape: TreeShape,
    /// The axis column and the base: the surface height there.
    pub axis: [i32; 2],
    pub base: i32,
    /// The variant's leaf row ([`leaf_row`]).
    pub leaf: MaterialId,
    /// A classic tree: its envelope is [`TreeShape`]'s. A grown plant's `shape` is its box's
    /// (no trunk, the canopy radius half its width) and its envelope is its prefab.
    pub classic: bool,
    /// The rotated variant and its inclusive voxel box.
    prefab: Arc<Prefab>,
    lo: [i32; 3],
    hi: [i32; 3],
}

impl Placement {
    /// The tree's inclusive voxel box: its minimum and maximum corners.
    pub fn bounds(&self) -> [[i32; 3]; 2] {
        [self.lo, self.hi]
    }

    /// The turned prefab's voxel at `l` in the box's frame, `None` where it writes nothing.
    pub fn local(&self, l: [i32; 3]) -> Option<MaterialId> {
        self.prefab.get(l)
    }

    /// The tree's voxel at `l` in its box's frame, `None` where it writes nothing: the
    /// prefab's, or under `envelope` its trunk as [`BARK`] and every voxel of its canopy's
    /// sphere as its leaf row. The trunk and the sphere are round about the axis column, the
    /// box's centre in xy, so the quarter turns leave the envelope as it is.
    fn voxel(&self, l: [i32; 3], envelope: bool) -> Option<MaterialId> {
        if !envelope || !self.classic {
            self.prefab.get(l)
        } else if self.shape.is_trunk(l) {
            Some(BARK)
        } else if self.shape.in_canopy(l) {
            Some(self.leaf)
        } else {
            None
        }
    }

    /// The envelope's material at world voxel `p` ([`Placement::voxel`] under `envelope`),
    /// `None` outside the tree's box or where the envelope writes nothing.
    fn envelope_at(&self, p: [i32; 3]) -> Option<MaterialId> {
        if (0..3).any(|k| p[k] < self.lo[k] || p[k] > self.hi[k]) {
            return None;
        }
        self.voxel([0, 1, 2].map(|k| p[k] - self.lo[k]), true)
    }

    /// Whether the voxel box `lo..lo + edge` (half-open) meets the tree's box.
    fn meets(&self, lo: [i32; 3], edge: i32) -> bool {
        (0..3).all(|k| self.lo[k] < lo[k] + edge && lo[k] <= self.hi[k])
    }
}

/// How the far field's coarse path ([`ForestSource`]'s `coarse_chunk`) reduces a tree: the
/// residency's rule over the tree's full-detail voxels in both, the chunk's ground included,
/// over a canopy that is either solid or the one the near world shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FarCanopy {
    /// Every voxel of the canopy's sphere is leaf: the canopy's envelope, as solid at every
    /// clip level whatever the leaf fill.
    #[default]
    Envelope,
    /// The canopy's voxels as the leaf fill keeps them: the exact downsample of the near
    /// world, under which a sparse canopy thins with each level.
    Voxels,
}

impl FarCanopy {
    pub const ALL: [Self; 2] = [Self::Envelope, Self::Voxels];

    pub fn name(self) -> &'static str {
        match self {
            Self::Envelope => "envelope",
            Self::Voxels => "voxels",
        }
    }
}

/// How the coarse path finds the cells that meet a tree's box under [`FarCanopy::Envelope`].
/// Under [`FarCanopy::Voxels`] it is always [`FarTrees::Exact`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FarTrees {
    /// The residency's rule over the tree's full chunks, generated with their trees: the
    /// exact downsample ([`svet_world::downsample_clip`]).
    Exact,
    /// The point sample, the default: a cell takes the envelope forest's material at its test
    /// voxel (`lo + e / 2 - 1` on each axis, the hills' coarse path's) where a tree's envelope
    /// writes it, the last placement winning, and keeps the hills' cell elsewhere. No full
    /// chunk is generated.
    #[default]
    Sampled,
}

impl FarTrees {
    pub const ALL: [Self; 2] = [Self::Exact, Self::Sampled];

    pub fn name(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Sampled => "sampled",
        }
    }
}

/// The trees' [`PlantSurface`]: the hills' height at the column and the density inside
/// [`tree_box`], no candidate outside it or where [`axis_excluded`].
/// Under the grown form, layer 2 holds the logs, and a log lies only where the ground under its
/// axis is flat: the hills' height at the anchor's column and the [`grown::LOG_LENGTH`] columns
/// along the log's way (one of the four z turns, `+x` turned) vary by at most [`LOG_FLAT`]
/// voxels. The log layer's density is 0 where no turn is flat, and [`PlantSurface::turn`] lays
/// a survivor along the first flat turn from the picked one. The fill under a resting item
/// closes the gap across the axis.
#[derive(Clone, Copy, Debug)]
pub struct ForestSurface {
    base: OutdoorSource,
    /// Per layer; a layer past the list has none.
    densities: [u16; 3],
    /// Layer 2 holds logs.
    logs: bool,
}

/// How far the ground under a log's axis may vary, in voxels.
pub const LOG_FLAT: i32 = 2;

/// The log layer.
const LOG_LAYER: u8 = 2;

impl ForestSurface {
    /// One layer of `density`: the classic trees.
    pub fn new(base: OutdoorSource, density: u16) -> Self {
        Self {
            base,
            densities: [density, 0, 0],
            logs: false,
        }
    }

    /// The grown form's three layers at `densities`.
    pub fn grown(base: OutdoorSource, densities: [u16; 3]) -> Self {
        Self {
            base,
            densities,
            logs: true,
        }
    }

    /// Whether the ground under a log anchored on column `xy` and turned `k` quarter turns
    /// about z stays within [`LOG_FLAT`] voxels along its axis.
    pub fn log_lies_flat(&self, xy: [i32; 2], k: u8) -> bool {
        let d = z_turn(k).apply([1, 0, 0]);
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for t in 0..=grown::LOG_LENGTH {
            let h = self.base.height(xy[0] + t * d[0], xy[1] + t * d[1]);
            lo = lo.min(h);
            hi = hi.max(h);
        }
        hi - lo <= LOG_FLAT
    }
}

impl PlantSurface for ForestSurface {
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        let [lo, hi] = tree_box();
        let inside = (0..2).all(|k| (lo[k]..hi[k]).contains(&xy[k]));
        if !inside || axis_excluded(xy) {
            return None;
        }
        let h = self.base.height(xy[0], xy[1]);
        let mut d = self.densities.get(usize::from(layer)).copied().unwrap_or(0);
        if self.logs && layer == LOG_LAYER && d > 0 && !(0..4).any(|k| self.log_lies_flat(xy, k)) {
            d = 0;
        }
        Some((h, d))
    }

    fn turn(&self, layer: u8, at: [i32; 3], picked: u8) -> Option<u8> {
        if !(self.logs && layer == LOG_LAYER) {
            return Some(picked);
        }
        (0..4)
            .map(|i| (picked + i) % 4)
            .find(|&k| self.log_lies_flat([at[0], at[1]], k))
    }
}

/// The classic variants as items: each anchored at its axis column's base voxel.
fn classic_items(seed: u64, leaf_fill: u32) -> Vec<Item> {
    (0..TREE_VARIANTS)
        .map(|v| {
            let shape = variant_shape(seed, v);
            let p = build_tree(shape, seed ^ v as u64, leaf_fill, leaf_row(seed, v));
            let [ax, ay] = shape.axis();
            Item::new(Arc::new(p), [ax, ay, TRUNK_SINK], 1)
        })
        .collect()
}

/// The forest's planted source: the hills with one scatter layer of the classic variants.
pub type Planted = PlantedSource<OutdoorSource, Scattered<ForestSurface>>;

/// [`OutdoorSource`] with the trees of a density stood on it.
#[derive(Clone, Debug)]
pub struct ForestSource {
    base: OutdoorSource,
    planted: Planted,
    placements: Vec<Placement>,
    /// Per chunk a placement's box meets, the indices of every such placement, ascending.
    by_chunk: HashMap<ChunkCoord, Vec<u32>>,
    far_canopy: FarCanopy,
    far_trees: FarTrees,
}

impl ForestSource {
    /// `base`'s hills with the trees of `density` at `leaf_fill`, the variants and the
    /// scatter drawn from `base`'s seed.
    pub fn new(base: OutdoorSource, density: TreeDensity, leaf_fill: u32) -> Self {
        let seed = base.seed;
        let layer = Layer {
            cell_log2: TREE_CELL_LOG2,
            radius: TREE_RADIUS,
            cross: vec![],
            items: classic_items(seed, leaf_fill),
        };
        let surface = ForestSurface::new(base, density.density());
        let scattered =
            Scattered::new(seed, vec![layer], surface).expect("one layer with no cross radius");
        Self::from_planted(base, PlantedSource::new(base, scattered), true)
    }

    /// `base`'s hills with the grown form's three layers at `density`, the variants built on
    /// up to `threads` threads ([`grown::build`]; the result does not depend on the count),
    /// `extra` joining the tree layer (a consumer's own trees, `.vox` or built).
    pub fn grown(
        base: OutdoorSource,
        density: TreeDensity,
        threads: usize,
        extra: Vec<Item>,
    ) -> Self {
        let seed = base.seed;
        let (mut trees, shrubs, logs) = grown::build(seed, threads);
        trees.extend(extra);
        let layers = grown::layers(trees, shrubs, logs, grown::growth_items(seed));
        let surface = ForestSurface::grown(base, density.grown_densities());
        let scattered =
            Scattered::new(seed, layers, surface).expect("cross radii to earlier layers");
        Self::from_planted(base, PlantedSource::new(base, scattered), false)
    }

    /// The source over `planted`, its plants over [`tree_box`] listed as placements.
    fn from_planted(base: OutdoorSource, planted: Planted, classic: bool) -> Self {
        let seed = base.seed;
        let [lo, hi] = tree_box();
        let r = 64;
        let placements: Vec<Placement> = planted
            .plants([lo[0] - r, lo[1] - r], [hi[0] + r, hi[1] + r])
            .into_iter()
            .map(|plant| {
                let variant = plant.item as usize;
                let (prefab, lo, hi) = planted.placed(&plant);
                let a = plant.at.0;
                let s = prefab.size().map(|v| v as i32);
                let shape = if classic {
                    variant_shape(seed, variant)
                } else {
                    TreeShape {
                        trunk_r: 0,
                        height: s[2],
                        canopy_r: s[0].max(s[1]) / 2,
                    }
                };
                Placement {
                    variant,
                    shape,
                    axis: [a[0], a[1]],
                    base: a[2],
                    leaf: leaf_row(seed, variant),
                    classic,
                    prefab,
                    lo,
                    hi,
                }
            })
            .collect();
        let mut by_chunk: HashMap<ChunkCoord, Vec<u32>> = HashMap::new();
        for (i, p) in placements.iter().enumerate() {
            let [c0, c1] = [p.lo, p.hi].map(|v| v.map(|c| c.div_euclid(CHUNK_EDGE)));
            for z in c0[2]..=c1[2] {
                for y in c0[1]..=c1[1] {
                    for x in c0[0]..=c1[0] {
                        by_chunk
                            .entry(ChunkCoord([x, y, z]))
                            .or_default()
                            .push(i as u32);
                    }
                }
            }
        }
        Self {
            base,
            planted,
            placements,
            by_chunk,
            far_canopy: FarCanopy::default(),
            far_trees: FarTrees::default(),
        }
    }

    /// This source with the coarse path's canopy rule `c`.
    pub fn with_far_canopy(mut self, c: FarCanopy) -> Self {
        self.far_canopy = c;
        self
    }

    pub fn far_canopy(&self) -> FarCanopy {
        self.far_canopy
    }

    /// This source with the coarse path's tree arm `t` (read under [`FarCanopy::Envelope`]
    /// only).
    pub fn with_far_trees(mut self, t: FarTrees) -> Self {
        self.far_trees = t;
        self
    }

    pub fn far_trees(&self) -> FarTrees {
        self.far_trees
    }

    pub fn base(&self) -> &OutdoorSource {
        &self.base
    }

    /// Whether the trees are the classic form's.
    pub fn is_classic(&self) -> bool {
        self.placements.first().is_none_or(|p| p.classic)
    }

    /// The planted source [`WorldSource::chunk`] delegates to.
    pub fn planted(&self) -> &Planted {
        &self.planted
    }

    /// The trees, in the order a chunk writes them.
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }

    /// The material of voxel `p`: the last placement that writes it, else the hills'.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        let c = ChunkCoord(p.map(|v| v.div_euclid(CHUNK_EDGE)));
        for &i in self.by_chunk.get(&c).into_iter().flatten().rev() {
            let t = &self.placements[i as usize];
            if let Some(m) = t.prefab.get([0, 1, 2].map(|k| p[k] - t.lo[k])) {
                return m;
            }
        }
        self.base.material(p)
    }
}

impl ForestSource {
    /// Writes the trees whose boxes meet chunk `coord` over `out`, the hills' chunk there, in
    /// placement order; under `envelope` each as [`Placement::voxel`]'s envelope.
    fn stamp(&self, coord: ChunkCoord, out: &mut Chunk, envelope: bool) {
        let Some(list) = self.by_chunk.get(&coord) else {
            return;
        };
        let base = coord.min_voxel().0;
        for slot in 0..CHUNK_BRICKS {
            let s = brick_of_slot(slot);
            let blo = [0, 1, 2].map(|k| base[k] + s[k] * BRICK_EDGE);
            let bhi = blo.map(|v| v + BRICK_EDGE - 1);
            let mut meets = list
                .iter()
                .map(|&i| &self.placements[i as usize])
                .filter(|t| t.meets(blo, BRICK_EDGE));
            let Some(first) = meets.next() else {
                continue;
            };
            let mut brick = out.brick(slot).clone();
            brick.modify(|v| {
                for t in std::iter::once(first).chain(meets) {
                    let a = [0, 1, 2].map(|k| t.lo[k].max(blo[k]));
                    let b = [0, 1, 2].map(|k| t.hi[k].min(bhi[k]));
                    for z in a[2]..=b[2] {
                        for y in a[1]..=b[1] {
                            for x in a[0]..=b[0] {
                                let l = [x - t.lo[0], y - t.lo[1], z - t.lo[2]];
                                if let Some(m) = t.voxel(l, envelope) {
                                    v[index_in_brick([x - blo[0], y - blo[1], z - blo[2]])] = m;
                                }
                            }
                        }
                    }
                }
            });
            out.set_brick(slot, brick);
        }
    }
}

/// A step of [`ForestSource::coarse_chunk_marked`], reported to its `mark` as the step ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoarseStep {
    /// The hills' coarse path over the whole clip chunk.
    Hills,
    /// One full chunk a tree's box meets generated with its trees.
    Generate,
    /// That full chunk's mips built.
    Mips,
    /// The cells meeting a tree's box copied from those mips.
    Copy,
    /// Under [`FarTrees::Sampled`], every cell meeting a tree's box point-sampled.
    Sample,
}

impl CoarseStep {
    pub const ALL: [Self; 5] = [
        Self::Hills,
        Self::Generate,
        Self::Mips,
        Self::Copy,
        Self::Sample,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Hills => "hills",
            Self::Generate => "generate",
            Self::Mips => "mips",
            Self::Copy => "copy",
            Self::Sample => "sample",
        }
    }
}

impl ForestSource {
    /// The coarse path ([`WorldSource::coarse_chunk`]), calling `mark` as each
    /// [`CoarseStep`] ends, so a caller can time the steps (this source reads no clock).
    pub fn coarse_chunk_marked(
        &self,
        at: ClipCoord,
        rule: MipRule,
        out: &mut Chunk,
        mark: &mut dyn FnMut(CoarseStep),
    ) -> ClipFill {
        let fulls: Vec<ChunkCoord> = at
            .full_chunks()
            .coords()
            .into_iter()
            .filter(|c| self.by_chunk.contains_key(c))
            .collect();
        let hills = self.base.coarse_chunk(at, rule, out);
        mark(CoarseStep::Hills);
        if fulls.is_empty() {
            return hills;
        }
        if let ClipFill::Uniform(m) = hills {
            for slot in 0..CHUNK_BRICKS {
                out.set_brick(slot, Brick::Uniform(m));
            }
        }
        let envelope = self.far_canopy == FarCanopy::Envelope;
        if envelope && self.far_trees == FarTrees::Sampled {
            self.sample_trees(at, &fulls, out);
            mark(CoarseStep::Sample);
            return ClipFill::Cells;
        }
        let level = usize::from(at.level);
        let ce = at.cell_edge();
        // Mip-bricks along a full chunk's edge at this level, and the full chunk's first brick
        // in the clip chunk's cells.
        let e = 8 >> at.level;
        let ext = at.full_chunks();
        for full in fulls {
            let mut chunk = Chunk::default();
            self.base.chunk(full, &mut chunk);
            self.stamp(full, &mut chunk, envelope);
            mark(CoarseStep::Generate);
            let mips = ChunkMips::build_with(&chunk, rule);
            mark(CoarseStep::Mips);
            let trees: Vec<&Placement> = self.by_chunk[&full]
                .iter()
                .map(|&i| &self.placements[i as usize])
                .collect();
            let fmin = full.min_voxel().0;
            let sub = [0, 1, 2].map(|k| (full.0[k] - ext.min.0[k]) * e);
            for i in 0..(e * e * e) {
                let b = [i % e, i / e % e, i / (e * e)];
                let blo = [0, 1, 2].map(|k| fmin[k] + b[k] * BRICK_EDGE * ce);
                if !trees.iter().any(|t| t.meets(blo, BRICK_EDGE * ce)) {
                    continue;
                }
                let slot = brick_slot([0, 1, 2].map(|k| sub[k] + b[k]));
                let old = out.brick(slot).clone();
                let brick = Brick::from_fn(|l| {
                    let lo = [0, 1, 2].map(|k| blo[k] + l[k] * ce);
                    if trees.iter().any(|t| t.meets(lo, ce)) {
                        mips.cell(level, [0, 1, 2].map(|k| b[k] * BRICK_EDGE + l[k]))
                    } else {
                        old.get(index_in_brick(l))
                    }
                });
                out.set_brick(slot, brick);
            }
            mark(CoarseStep::Copy);
        }
        ClipFill::Cells
    }

    /// [`FarTrees::Sampled`] over clip chunk `at`, whose hills' cells `out` holds brick by
    /// brick: every cell whose test voxel a tree's envelope writes (a tree of the full chunks
    /// `fulls`) takes that material, the last placement winning.
    fn sample_trees(&self, at: ClipCoord, fulls: &[ChunkCoord], out: &mut Chunk) {
        let lo = at.min_voxel().map(|v| v as i32);
        let span = at.span() as i32;
        let mut idx: Vec<u32> = fulls
            .iter()
            .flat_map(|c| self.by_chunk[c].iter().copied())
            .collect();
        idx.sort_unstable();
        idx.dedup();
        let trees: Vec<&Placement> = idx
            .iter()
            .map(|&i| &self.placements[i as usize])
            .filter(|t| t.meets(lo, span))
            .collect();
        let ce = at.cell_edge();
        for slot in 0..CHUNK_BRICKS {
            let s = brick_of_slot(slot);
            let blo = [0, 1, 2].map(|k| lo[k] + s[k] * BRICK_EDGE * ce);
            let here: Vec<&Placement> = trees
                .iter()
                .copied()
                .filter(|t| t.meets(blo, BRICK_EDGE * ce))
                .collect();
            if here.is_empty() {
                continue;
            }
            let old = out.brick(slot).clone();
            let brick = Brick::from_fn(|l| {
                let test = [0, 1, 2].map(|k| blo[k] + l[k] * ce + ce / 2 - 1);
                here.iter()
                    .rev()
                    .find_map(|t| t.envelope_at(test))
                    .unwrap_or_else(|| old.get(index_in_brick(l)))
            });
            out.set_brick(slot, brick);
        }
    }
}

impl WorldSource for ForestSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.planted.chunk(coord, out);
    }

    /// Direct: the planted source's halo (the hills' own, then every tree whose box meets
    /// it). `coarse_halo` stays the default: a tree's coarse cells come from its full chunks'
    /// mips ([`ForestSource`]'s `coarse_chunk`), which no column read gives.
    fn halo(&self, coord: ChunkCoord, margin: u8, out: &mut Halo) {
        self.planted.halo(coord, margin, out);
    }

    /// The hills' coarse path, then over every full chunk a tree's box meets: that chunk
    /// generated with its trees (under [`FarCanopy::Envelope`] their envelopes), its mips
    /// built under `rule`, and the cells that meet a tree's box written from them. A tree's
    /// cells are so the chunk-by-chunk downsample of its world ([`svet_world::downsample_clip`]),
    /// and a clip chunk a tree's box reaches is never one material. Under the envelope and
    /// [`FarTrees::Sampled`], the cells are [`FarTrees::Sampled`]'s point sample instead.
    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.coarse_chunk_marked(at, rule, out, &mut |_| {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `--tree-form grown` parses, and the banner's source names the form in place of `trees`;
    /// an unknown form is refused.
    #[test]
    fn the_tree_form_parses_and_shows() {
        use crate::cli::parse_args_from;
        use crate::test_support::argv;
        let a = [
            "--source",
            "outdoor",
            "--trees",
            "forest",
            "--tree-form",
            "grown",
        ];
        let g = parse_args_from(argv(&a)).expect("parses");
        assert_eq!(g.outdoor.tree_form(), TreeForm::Grown);
        let row = g.start_modes(0.0).banner(0.0).expect("at the start");
        assert!(
            row.replace('\n', ", ")
                .contains("source outdoor, grown forest,"),
            "{row}"
        );
        assert!(parse_args_from(argv(&["--tree-form", "palm"])).is_err());
    }

    /// The density cycles none, sparse, forest and back.
    #[test]
    fn the_density_cycles_and_keeps() {
        let mut d = TreeDensity::None;
        let mut seen = Vec::new();
        for _ in 0..3 {
            d = d.next();
            seen.push(d.name());
        }
        assert_eq!(seen, ["sparse", "forest", "none"]);
        assert_eq!(
            TreeDensity::ALL.map(TreeDensity::density),
            [0, SPARSE_DENSITY, 65535]
        );
    }

    /// Seed 1's variants take every leaf row, and a variant's tree is leaved in its own row
    /// alone.
    #[test]
    fn the_variants_take_every_leaf_row() {
        let rows: Vec<MaterialId> = (0..TREE_VARIANTS).map(|v| leaf_row(1, v)).collect();
        for m in LEAF_ROWS {
            assert!(rows.contains(&m), "{rows:?}");
        }
        for v in [0, 1, 2] {
            let p = build_tree(variant_shape(1, v), 1 ^ v as u64, LEAF_FILL, leaf_row(1, v));
            let [sx, sy, sz] = p.size().map(|s| s as i32);
            let mut leaves = 0;
            for z in 0..sz {
                for y in 0..sy {
                    for x in 0..sx {
                        match p.get([x, y, z]) {
                            Some(m) if m == BARK => {}
                            Some(m) => {
                                assert_eq!(m, leaf_row(1, v));
                                leaves += 1;
                            }
                            None => {}
                        }
                    }
                }
            }
            assert!(leaves > 0);
        }
    }

    /// A quarter turn about z keeps the axis column at `(rc, rc)`: the trunk's bark lies on
    /// the same local column in every rotation.
    #[test]
    fn a_turn_keeps_the_axis() {
        let shape = TreeShape {
            trunk_r: 2,
            height: 50,
            canopy_r: 18,
        };
        let p = build_tree(shape, 1, LEAF_FILL, crate::outdoor::LEAF);
        for k in 0..4 {
            let r = p.rotated(z_turn(k));
            assert_eq!(r.size(), p.size());
            for z in 0..TRUNK_SINK + shape.height {
                assert_eq!(r.get([18, 18, z]), Some(BARK), "turn {k}, z {z}");
            }
        }
    }
}
