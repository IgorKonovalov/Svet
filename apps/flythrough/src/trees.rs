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
//! written over them by `svet_world::plant::PlantedSource`, in its order (a later tree winning where
//! two overlap); the list here ([`ForestSource::placements`]) is that order over the box.
//!
//! **The far field** (ADR-0028, ADR-0091): `svet_world::plant::PlantedSource` writes each plant's far
//! copy over the hills' coarse cells. A classic tree's copies are supplied: under
//! [`FarCanopy::Envelope`] (the default) its envelope, the trunk as [`BARK`] and every voxel of
//! the canopy's sphere as its leaf row, reduced under [`FAR_RULE`]; under [`FarCanopy::Voxels`]
//! its own voxels as the leaf fill keeps them, built the same way. A grown plant's copies are
//! built from its prefab.

use std::collections::HashMap;
use std::sync::Arc;

use svet_world::hash::hash3;
use svet_world::plant::{Layer, z_turn};
use svet_world::{
    CHUNK_EDGE, ChunkCoord, MaterialId, Prefab, WorldSource, decorate::Halo, layout::Chunk,
    lod::ClipCoord, lod::ClipFill, lod::MipRule, plant::FarCopy, plant::Item, plant::PlantedSource,
    plant::Scattered, prefab::Turned, regions::Regions, scatter::PlantSurface,
};

use crate::outdoor::{BARK, FOREST, LEAF_ROWS, MOUTH, OUTSIDE_RUN, OutdoorSource, Spawn};

pub mod biomes;
pub mod grown;
pub mod species;
pub mod woods;

pub use woods::Woods;

/// The scatter cell's edge in voxels, `2^TREE_CELL_LOG2`.
pub const TREE_CELL_LOG2: u8 = 5;
pub const TREE_CELL: i32 = 1 << TREE_CELL_LOG2;
/// No two trees' axes closer than this, in voxels.
pub const TREE_RADIUS: u16 = 30;
/// The trees built per seed.
pub const TREE_VARIANTS: usize = 16;
/// [`TreeDensity::Sparse`]'s density.
pub const SPARSE_DENSITY: u16 = 2816;
/// The leaf fill: a canopy voxel is kept when its hash's low byte is under this.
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

    /// [`TreeDensity::source_words`] under `form` and `woods`, in the flags' words: the grown
    /// form adds `tree form grown`, and a `--woods` other than `first` adds itself
    /// (`outdoor, trees forest, tree form grown, woods sizes`).
    pub fn source_words_in(self, form: TreeForm, woods: Woods) -> &'static str {
        match (form, woods, self) {
            (TreeForm::Grown, Woods::First, Self::Sparse) => {
                "outdoor, trees sparse, tree form grown"
            }
            (TreeForm::Grown, Woods::First, Self::Forest) => {
                "outdoor, trees forest, tree form grown"
            }
            (TreeForm::Grown, Woods::Sizes, Self::Sparse) => {
                "outdoor, trees sparse, tree form grown, woods sizes"
            }
            (TreeForm::Grown, Woods::Sizes, Self::Forest) => {
                "outdoor, trees forest, tree form grown, woods sizes"
            }
            (TreeForm::Grown, Woods::Biomes, Self::Sparse) => {
                "outdoor, trees sparse, tree form grown, woods biomes"
            }
            (TreeForm::Grown, Woods::Biomes, Self::Forest) => {
                "outdoor, trees forest, tree form grown, woods biomes"
            }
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
    pub fn canopy_center(self) -> [i32; 3] {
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
        let c = self.canopy_center();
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
    axis_excluded_by(a, 0)
}

/// [`axis_excluded`] with every clearance widened by `extra` voxels: a trunk `extra` voxels in
/// radius keeps its whole foot out.
pub fn axis_excluded_by(a: [i32; 2], extra: i64) -> bool {
    let d2 = |p: [i32; 2]| -> i64 { (0..2).map(|k| i64::from(a[k] - p[k]).pow(2)).sum() };
    let mouth = MOUTH_CLEAR + extra;
    let forest = FOREST_CLEAR + extra;
    if d2(MOUTH) <= mouth * mouth || d2(FOREST) <= forest * forest {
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
    let path = PATH_CLEAR + extra;
    let r2 = path * path;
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
    /// The rotated variant (a view of the stored prefab) and its inclusive voxel box.
    prefab: Turned,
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
}

/// The rule a tree's far copies are reduced under: the far field's residency's default.
pub const FAR_RULE: MipRule = MipRule::Half;

/// What a classic tree's far copies ([`svet_world::plant::FarCopy`]) are reduced from, under
/// [`FAR_RULE`]: a canopy that is either solid or the one the near world shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FarCanopy {
    /// Every voxel of the canopy's sphere is leaf: the canopy's envelope, as solid at every
    /// clip level whatever the leaf fill. Supplied copies.
    #[default]
    Envelope,
    /// The canopy's voxels as the leaf fill keeps them: copies built from the near prefab,
    /// under which a sparse canopy thins with each level.
    Voxels,
    /// The canopy's voxels reduced under [`MipRule::Porous`] in place of [`FAR_RULE`]: the
    /// crown keeps its share of leaf to gap at every level (ADR-0114). The grown form's items
    /// take the same rule.
    Porous,
    /// Level 1 as [`FarCanopy::Envelope`] builds it (the grown form's under [`FAR_RULE`]),
    /// levels 2 and 3 as [`FarCanopy::Porous`]: the porous copies where they cost the far
    /// field's quad pool least.
    PorousFar,
}

impl FarCanopy {
    pub const ALL: [Self; 4] = [Self::Envelope, Self::Voxels, Self::Porous, Self::PorousFar];

    pub fn name(self) -> &'static str {
        match self {
            Self::Envelope => "envelope",
            Self::Voxels => "voxels",
            Self::Porous => "porous",
            Self::PorousFar => "porous-far",
        }
    }

    /// `item` (its copies built under [`FAR_RULE`]) with its far copies under this arm: levels 2
    /// and 3 (all three under [`FarCanopy::Porous`]) rebuilt under [`MipRule::Porous`]; the
    /// envelope and voxel arms leave it as built.
    pub fn grown(self, item: Item) -> Item {
        let keep = match self {
            Self::Envelope | Self::Voxels => return item,
            Self::Porous => 0,
            Self::PorousFar => 1,
        };
        let mut copies = FarCopy::build(&item.prefab, item.anchor, MipRule::Porous);
        for (k, c) in copies.iter_mut().enumerate().take(keep) {
            *c = item.far_copy(k as u8 + 1, svet_world::Rot::IDENTITY);
        }
        item.with_far_copies(copies)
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
    densities: [u16; 5],
    /// The layer holding logs, if any.
    logs: Option<u8>,
    /// Per layer, voxels the exclusions widen by (a big trunk's radius).
    clear: [i64; 5],
    /// Under `--woods biomes`: the region map (every column's densities and mix its kind's,
    /// the forest box no bound) and the grove and edge spawns' columns, kept clear as the
    /// forest spawn is.
    biomes: Option<(Regions, [Option<[i32; 2]>; 2])>,
}

/// How far the ground under a log's axis may vary, in voxels.
pub const LOG_FLAT: i32 = 2;

impl ForestSurface {
    /// One layer of `density`: the classic trees.
    pub fn new(base: OutdoorSource, density: u16) -> Self {
        Self {
            base,
            densities: [density, 0, 0, 0, 0],
            logs: None,
            clear: [0; 5],
            biomes: None,
        }
    }

    /// The grown form's three layers at `densities` (`--woods first`).
    pub fn grown(base: OutdoorSource, densities: [u16; 3]) -> Self {
        let [t, s, l] = densities;
        Self::woods(base, [t, s, l, 0, 0], Woods::First)
    }

    /// The grown form's layers under `woods` at `densities`.
    pub fn woods(base: OutdoorSource, densities: [u16; 5], woods: Woods) -> Self {
        let biomes = (woods == Woods::Biomes).then(|| {
            let spawns = [Spawn::Grove, Spawn::Edge].map(|s| base.region_spawn(s));
            (biomes::regions(base.seed), spawns)
        });
        Self {
            base,
            densities,
            logs: Some(woods.log_layer()),
            clear: woods.clearances(),
            biomes,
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
        let extra = self.clear.get(usize::from(layer)).copied().unwrap_or(0);
        let mut d = self.densities.get(usize::from(layer)).copied().unwrap_or(0);
        match &self.biomes {
            None => {
                let [lo, hi] = tree_box();
                if !(0..2).all(|k| (lo[k]..hi[k]).contains(&xy[k])) {
                    return None;
                }
            }
            Some((map, spawns)) => {
                let r = (FOREST_CLEAR + extra).pow(2);
                let near = |p: [i32; 2]| -> bool {
                    (0..2).map(|k| i64::from(xy[k] - p[k]).pow(2)).sum::<i64>() <= r
                };
                if spawns.iter().flatten().any(|&p| near(p)) {
                    return None;
                }
                let kind = biomes::row(biomes::kind_at(map, xy));
                let k = kind.densities.get(usize::from(layer)).copied().unwrap_or(0);
                d = (u32::from(d) * u32::from(k) / 65535) as u16;
            }
        }
        if axis_excluded_by(xy, extra) {
            return None;
        }
        let h = self.base.height(xy[0], xy[1]);
        if self.logs == Some(layer) && d > 0 && !(0..4).any(|k| self.log_lies_flat(xy, k)) {
            d = 0;
        }
        Some((h, d))
    }

    /// Under `--woods biomes`, the column's region kind ([`biomes::kind_at`]), in
    /// [`biomes::KINDS`]' order; else 0.
    fn mix(&self, _layer: u8, xy: [i32; 2]) -> u8 {
        self.biomes
            .as_ref()
            .map_or(0, |(map, _)| biomes::kind_at(map, xy) as u8)
    }

    fn turn(&self, layer: u8, at: [i32; 3], picked: u8) -> Option<u8> {
        if self.logs != Some(layer) {
            return Some(picked);
        }
        (0..4)
            .map(|i| (picked + i) % 4)
            .find(|&k| self.log_lies_flat([at[0], at[1]], k))
    }
}

/// The classic variants as items: each anchored at its axis column's base voxel, its far
/// copies under `canopy`.
fn classic_items(seed: u64, leaf_fill: u32, canopy: FarCanopy) -> Vec<Item> {
    (0..TREE_VARIANTS)
        .map(|v| classic_item(seed, v, leaf_fill, canopy))
        .collect()
}

/// Classic variant `v` as an item, as [`classic_items`] builds it.
fn classic_item(seed: u64, v: usize, leaf_fill: u32, canopy: FarCanopy) -> Item {
    let shape = variant_shape(seed, v);
    let leaf = leaf_row(seed, v);
    let p = build_tree(shape, seed ^ v as u64, leaf_fill, leaf);
    let [ax, ay] = shape.axis();
    let anchor = [ax, ay, TRUNK_SINK];
    let item = Item::new(Arc::new(p), anchor, 1);
    match canopy {
        FarCanopy::Voxels => item.with_far(FAR_RULE),
        FarCanopy::Porous => item.with_far(MipRule::Porous),
        FarCanopy::Envelope | FarCanopy::PorousFar => {
            let env = envelope(shape, item.prefab.size(), leaf);
            let mut copies = FarCopy::build(&env, anchor, FAR_RULE);
            if canopy == FarCanopy::PorousFar {
                let porous = FarCopy::build(&item.prefab, anchor, MipRule::Porous);
                copies[1..].clone_from_slice(&porous[1..]);
            }
            item.with_far_copies(copies)
        }
    }
}

/// A classic tree's envelope in its prefab's frame (`size`): the trunk as [`BARK`] and every
/// voxel of the canopy's sphere as `leaf`.
pub fn envelope(shape: TreeShape, size: [u32; 3], leaf: MaterialId) -> Prefab {
    Prefab::from_fn(size, |l| {
        let l = l.map(|v| v as i32);
        if shape.is_trunk(l) {
            Some(BARK)
        } else if shape.in_canopy(l) {
            Some(leaf)
        } else {
            None
        }
    })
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
    /// The classic form's density, leaf fill and far canopy, or `None` under the grown form.
    classic: Option<(TreeDensity, u32, FarCanopy)>,
}

impl ForestSource {
    /// `base`'s hills with the trees of `density` at `leaf_fill`, the variants and the
    /// scatter drawn from `base`'s seed.
    /// The far copies are the envelope's ([`FarCanopy::Envelope`]).
    pub fn new(base: OutdoorSource, density: TreeDensity, leaf_fill: u32) -> Self {
        Self::classic(base, density, leaf_fill, FarCanopy::Envelope)
    }

    fn classic(
        base: OutdoorSource,
        density: TreeDensity,
        leaf_fill: u32,
        canopy: FarCanopy,
    ) -> Self {
        let seed = base.seed;
        let layer = Layer {
            cell_log2: TREE_CELL_LOG2,
            radius: TREE_RADIUS,
            cross: vec![],
            items: classic_items(seed, leaf_fill, canopy),
            mixes: Vec::new(),
        };
        let surface = ForestSurface::new(base, density.density());
        let scattered =
            Scattered::new(seed, vec![layer], surface).expect("one layer with no cross radius");
        let mut s = Self::from_planted(base, PlantedSource::new(base, scattered), true);
        s.classic = Some((density, leaf_fill, canopy));
        s
    }

    /// `base`'s hills with the grown form's three layers at `density`, the variants built on
    /// up to `threads` threads ([`grown::build`]; the result does not depend on the count),
    /// `extra` joining the tree layer (a consumer's own trees, `.vox` or built). Every item's
    /// far copies are built from its prefab under [`FAR_RULE`] (an extra item's here, on this
    /// thread; the grown ones on the build's threads).
    pub fn grown(
        base: OutdoorSource,
        density: TreeDensity,
        threads: usize,
        extra: Vec<Item>,
    ) -> Self {
        Self::woods(base, density, Woods::First, threads, extra)
    }

    /// [`ForestSource::grown`] with the layers of `woods` ([`woods`]); `extra` joins Plan
    /// 0116's tree layer.
    pub fn woods(
        base: OutdoorSource,
        density: TreeDensity,
        woods: Woods,
        threads: usize,
        extra: Vec<Item>,
    ) -> Self {
        Self::woods_under(base, density, woods, threads, extra, FarCanopy::Envelope)
    }

    /// [`ForestSource::woods`] with every grown tree, shrub and log's far copies under
    /// `canopy` ([`FarCanopy::grown`]; `extra`'s stay under [`FAR_RULE`]).
    pub fn woods_under(
        base: OutdoorSource,
        density: TreeDensity,
        woods: Woods,
        threads: usize,
        extra: Vec<Item>,
        canopy: FarCanopy,
    ) -> Self {
        let mut built = grown::build_classes(base.seed, threads, woods.has_classes());
        if !matches!(canopy, FarCanopy::Envelope | FarCanopy::Voxels) {
            for v in [
                &mut built.trees,
                &mut built.shrubs,
                &mut built.logs,
                &mut built.tall,
                &mut built.giants,
            ] {
                *v = std::mem::take(v)
                    .into_iter()
                    .map(|i| canopy.grown(i))
                    .collect();
            }
        }
        Self::woods_built(base, density, woods, built, extra)
    }

    /// [`ForestSource::woods`] over `built`, the items [`grown::build_classes`] gives for
    /// `base`'s seed with `woods.has_classes()` (a set read back from a cache, say); a set
    /// built for another seed or class choice gives another forest.
    pub fn woods_built(
        base: OutdoorSource,
        density: TreeDensity,
        woods: Woods,
        mut built: grown::Built,
        extra: Vec<Item>,
    ) -> Self {
        let seed = base.seed;
        let base = if woods == Woods::Biomes {
            base.with_regions(biomes::regions(seed))
        } else {
            base
        };
        if woods.has_classes() {
            built.trees = grown::remap_small(seed, built.trees);
        }
        built
            .trees
            .extend(extra.into_iter().map(|i| i.with_far(FAR_RULE)));
        let layers = woods.layers(built, grown::growth_items(seed));
        let surface = ForestSurface::woods(base, woods.densities(density), woods);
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
            classic: None,
        }
    }

    /// This source with the classic trees' far copies from `c` (the variants rebuilt when `c`
    /// is not theirs already); the grown form keeps its own (its rule is
    /// [`ForestSource::woods_under`]'s).
    pub fn with_far_canopy(self, c: FarCanopy) -> Self {
        match self.classic {
            Some((density, fill, was)) if was != c => Self::classic(self.base, density, fill, c),
            _ => self,
        }
    }

    pub fn far_canopy(&self) -> FarCanopy {
        self.classic.map_or(FarCanopy::Voxels, |c| c.2)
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

impl WorldSource for ForestSource {
    /// The planted source's chunk; under the profiler its scope holds the hills' own
    /// (`source: hills chunk`), so the planting (stamping, drape, footing) is the difference.
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        profiling::scope!("source: planted chunk");
        self.planted.chunk(coord, out);
    }

    /// Direct: the planted source's halo (the hills' own, then every tree whose box meets
    /// it).
    fn halo(&self, out: &mut Halo) {
        self.planted.halo(out);
    }

    /// The planted source's: the hills' coarse path, then every plant's far copy over it.
    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        profiling::scope!("source: planted clip chunk");
        self.planted.coarse_chunk(at, rule, out)
    }

    /// The planted source's, direct: the hills' coarse halo, then the far copies over it.
    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        self.planted.coarse_halo(at, rule, out)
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
        let row = g
            .start_modes(Default::default())
            .banner(Default::default())
            .expect("at the start");
        assert!(
            row.replace('\n', ", ")
                .contains("source outdoor, trees forest, tree form grown,"),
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

    /// The porous-far arm's copies: level 1 the envelope arm's, levels 2 and 3 the porous arm's.
    #[test]
    fn porous_far_takes_the_envelope_near_and_the_porous_rule_past() {
        // Variant 0 alone, each arm built once: the claim compares no other variant.
        let [porous_far, envelope, porous] =
            [FarCanopy::PorousFar, FarCanopy::Envelope, FarCanopy::Porous]
                .map(|canopy| classic_item(7, 0, LEAF_FILL, canopy));
        let at = |item: &Item, level| {
            item.far_copy(level, svet_world::Rot::IDENTITY)
                .map(|c| (c.origin, c.cells.size(), c.cells.id()))
        };
        assert_eq!(at(&porous_far, 1), at(&envelope, 1));
        for level in [2, 3] {
            assert_eq!(at(&porous_far, level), at(&porous, level));
        }
        assert_ne!(at(&porous_far, 2), at(&envelope, 2));
    }
}
