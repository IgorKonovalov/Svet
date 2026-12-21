//! The outdoor testbed's grown forest (ADR-0091): multi-species trees, shrubs and logs grown
//! once per seed by space colonisation ([`grown`], [`species`]) and planted at generation time
//! across layered scatter grids ([`woods`], [`biomes`]). Every value is an integer function of
//! the seed and the cell or voxel coordinate, so chunks generate in any order on any thread
//! with identical bytes.
//!
//! **The placement** ([`ForestSource`]): layered `svet_world::scatter` over [`tree_box`] (or
//! the whole hills under `--woods biomes`). No axis lies within [`MOUTH_CLEAR`] voxels of
//! [`MOUTH`], within [`PATH_CLEAR`] of the xy segment from the `outside` spawn's column to the
//! mouth, or within [`FOREST_CLEAR`] of [`FOREST`], widened per layer by [`Woods::clearances`].
//! A chunk is the hills' with every plant whose box meets it written over them by
//! `svet_world::plant::PlantedSource`, in its order (a later plant winning where two overlap).
//!
//! **The far field** (ADR-0028, ADR-0091): `svet_world::plant::PlantedSource` writes each
//! plant's far copy over the hills' coarse cells. A tree's, shrub's and log's copies are built
//! from its prefab under [`CANOPY_RULE`], the porous rule at every level (ADR-0114): a crown
//! keeps its share of leaf to gap at each level.

use std::collections::HashMap;

use svet_world::hash::hash3;
use svet_world::plant::z_turn;
use svet_world::{
    CHUNK_EDGE, ChunkCoord, MaterialId, WorldSource, decorate::Halo, layout::Chunk, lod::ClipCoord,
    lod::ClipFill, lod::MipRule, plant::Item, plant::PlantedSource, plant::Scattered,
    prefab::Turned, regions::Regions, scatter::PlantSurface,
};

use crate::outdoor::{FOREST, LEAF_ROWS, MOUTH, OUTSIDE_RUN, OutdoorSource, Spawn};

pub mod biomes;
pub mod grown;
pub mod species;
pub mod woods;

pub use woods::Woods;

/// The small-tree scatter cell's edge in voxels, `2^TREE_CELL_LOG2`.
pub const TREE_CELL_LOG2: u8 = 5;
pub const TREE_CELL: i32 = 1 << TREE_CELL_LOG2;
/// No two small trees' axes closer than this, in voxels.
pub const TREE_RADIUS: u16 = 30;
/// [`TreeDensity::Sparse`]'s density.
pub const SPARSE_DENSITY: u16 = 2816;
/// The forest box's edge in voxels, square in xy ([`tree_box`]).
pub const TREE_BOX_EDGE: i32 = 3072;
/// No tree's axis within this many voxels of [`MOUTH`].
pub const MOUTH_CLEAR: i64 = 150;
/// No tree's axis within this many voxels of the xy segment from the `outside` spawn's
/// column to [`MOUTH`].
pub const PATH_CLEAR: i64 = 60;
/// No tree's axis within this many voxels of [`FOREST`].
pub const FOREST_CLEAR: i64 = 10;

const VARIANT_SALT: u64 = 0x7EE5_0000_0000_0002;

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

    /// [`TreeDensity::source_words`] under `woods`, in the flags' words: the default
    /// (`Woods::Sizes`) keeps the short form, and any other mode appends `woods NAME`.
    pub fn source_words_in(self, woods: Woods) -> &'static str {
        match (woods, self) {
            (Woods::Biomes, Self::Sparse) => "outdoor, trees sparse, woods biomes",
            (Woods::Biomes, Self::Forest) => "outdoor, trees forest, woods biomes",
            (Woods::First, Self::Sparse) => "outdoor, trees sparse, woods first",
            (Woods::First, Self::Forest) => "outdoor, trees forest, woods first",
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

/// Variant `v`'s leaf row for `seed`: one of [`LEAF_ROWS`] by a hash of the seed and `v`.
pub fn leaf_row(seed: u64, v: usize) -> MaterialId {
    let h = hash3(seed ^ VARIANT_SALT, [v as i32, 1, 0]);
    LEAF_ROWS[(h % LEAF_ROWS.len() as u64) as usize]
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

/// One plant stood in the world.
#[derive(Clone, Debug)]
pub struct Placement {
    /// The variant's index in the planting table.
    pub variant: usize,
    /// The axis column and the base: the surface height there.
    pub axis: [i32; 2],
    pub base: i32,
    /// The variant's leaf row ([`leaf_row`]).
    pub leaf: MaterialId,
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

/// The rule a tree's, shrub's and log's far copies are reduced under: [`MipRule::Porous`],
/// the crown's share of leaf to gap kept at every level (ADR-0114, Plan 0142's pick). The
/// ground growth's copies and a consumer's extra items stay under [`FAR_RULE`].
pub const CANOPY_RULE: MipRule = MipRule::Porous;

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
    /// Optional inclusive xy exclusion box `(lo_xy, hi_xy)` with per-layer horizontal crown
    /// and drape reach margins, keeping overhanging trees clear of a stamped site (`--castle`).
    exclude_box: Option<([i32; 2], [i32; 2], [i32; 5])>,
}

/// Exact maximum horizontal reach (from anchor to outer crown or root drape voxel, across any
/// 90-degree z rotation) of all items in `layer`.
fn layer_reach(layer: &svet_world::plant::Layer) -> i32 {
    layer
        .items
        .iter()
        .map(|it| {
            let s = it.prefab.size().map(|v| v as i32);
            let a = it.anchor;
            let rx = a[0].max(s[0] - 1 - a[0]).max(0);
            let ry = a[1].max(s[1] - 1 - a[1]).max(0);
            let rd = it.drape.as_ref().map_or(0, |d| d.reach());
            rx.max(ry).max(rd)
        })
        .max()
        .unwrap_or(0)
}

/// How far the ground under a log's axis may vary, in voxels.
pub const LOG_FLAT: i32 = 2;

impl ForestSurface {
    /// The grown forest's three layers at `densities` (`--woods first`).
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
            exclude_box: None,
        }
    }

    /// Excludes every plant axis whose layer's horizontal reach meets inclusive xy box
    /// `(lo_xy, hi_xy)`.
    pub fn with_exclude_box(mut self, lo_xy: [i32; 2], hi_xy: [i32; 2], reaches: [i32; 5]) -> Self {
        self.exclude_box = Some((lo_xy, hi_xy, reaches));
        self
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
        if let Some((elo, ehi, reaches)) = self.exclude_box {
            let r = reaches.get(usize::from(layer)).copied().unwrap_or(0);
            if (elo[0] - r..=ehi[0] + r).contains(&xy[0])
                && (elo[1] - r..=ehi[1] + r).contains(&xy[1])
            {
                return None;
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

/// The forest's planted source: the hills with layered grown trees, shrubs and logs.
pub type Planted = PlantedSource<OutdoorSource, Scattered<ForestSurface>>;

/// [`OutdoorSource`] with the trees of a density stood on it.
#[derive(Clone, Debug)]
pub struct ForestSource {
    base: OutdoorSource,
    planted: Planted,
    placements: Vec<Placement>,
    /// Per chunk a placement's box meets, the indices of every such placement, ascending.
    by_chunk: HashMap<ChunkCoord, Vec<u32>>,
}

impl ForestSource {
    /// `base`'s hills with the default grown forest (`Woods::Sizes`, 4 build threads) at
    /// `density`.
    pub fn new(base: OutdoorSource, density: TreeDensity) -> Self {
        Self::woods(base, density, Woods::default(), 4, Vec::new())
    }

    /// `base`'s hills with the grown form's three layers (`Woods::First`) at `density`, the
    /// variants built on up to `threads` threads ([`grown::build`]; the result does not depend
    /// on the count), `extra` joining the tree layer (a consumer's own trees, `.vox` or built).
    /// Every item's far copies are built from its prefab, the grown ones under [`CANOPY_RULE`]
    /// on the build's threads, an extra item's under [`FAR_RULE`] here, on this thread.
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
        Self::woods_excluding(base, density, woods, threads, extra, None)
    }

    /// [`ForestSource::woods`] keeping every plant's crown and root drape clear of inclusive
    /// xy box `exclude_xy` when given (used under `--castle`).
    pub fn woods_excluding(
        base: OutdoorSource,
        density: TreeDensity,
        woods: Woods,
        threads: usize,
        extra: Vec<Item>,
        exclude_xy: Option<([i32; 2], [i32; 2])>,
    ) -> Self {
        let built = grown::build_classes(base.seed, threads, woods.has_classes());
        Self::woods_built_excluding(base, density, woods, built, extra, exclude_xy)
    }

    /// [`ForestSource::woods`] over `built`, the items [`grown::build_classes`] gives for
    /// `base`'s seed with `woods.has_classes()` (a set read back from a cache, say); a set
    /// built for another seed or class choice gives another forest.
    pub fn woods_built(
        base: OutdoorSource,
        density: TreeDensity,
        woods: Woods,
        built: grown::Built,
        extra: Vec<Item>,
    ) -> Self {
        Self::woods_built_excluding(base, density, woods, built, extra, None)
    }

    /// [`ForestSource::woods_built`] keeping every plant's crown and root drape clear of
    /// inclusive xy box `exclude_xy` when given.
    pub fn woods_built_excluding(
        base: OutdoorSource,
        density: TreeDensity,
        woods: Woods,
        mut built: grown::Built,
        extra: Vec<Item>,
        exclude_xy: Option<([i32; 2], [i32; 2])>,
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
        let mut surface = ForestSurface::woods(base, woods.densities(density), woods);
        if let Some((lo_xy, hi_xy)) = exclude_xy {
            let mut reaches = [0i32; 5];
            for (i, layer) in layers.iter().enumerate().take(reaches.len()) {
                reaches[i] = layer_reach(layer);
            }
            surface = surface.with_exclude_box(lo_xy, hi_xy, reaches);
        }
        let scattered =
            Scattered::new(seed, layers, surface).expect("cross radii to earlier layers");
        Self::from_planted(base, PlantedSource::new(base, scattered))
    }

    /// The source over `planted`, its plants over [`tree_box`] listed as placements.
    fn from_planted(base: OutdoorSource, planted: Planted) -> Self {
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
                Placement {
                    variant,
                    axis: [a[0], a[1]],
                    base: a[2],
                    leaf: leaf_row(seed, variant),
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
        }
    }

    pub fn base(&self) -> &OutdoorSource {
        &self.base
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

    /// Seed 1's small-tree leaf draws take every row of [`LEAF_ROWS`].
    #[test]
    fn the_variants_take_every_leaf_row() {
        let rows: Vec<MaterialId> = (0..16).map(|v| leaf_row(1, v)).collect();
        for m in LEAF_ROWS {
            assert!(rows.contains(&m), "{rows:?}");
        }
    }
}
