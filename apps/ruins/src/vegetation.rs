//! The vegetation: the demo's free-standing growth, planted by the engine's scatter (ADR-0091)
//! under the overgrowth, which hangs the vines ([`crate::overgrowth`]).
//!
//! Two layers over [`RuinsSurface`]: **clumps** (the engine's [`blob`]s of the foliage row,
//! [`CLUMP_RADII`]) and, kept [`PATCH_CROSS`] from them, **flower patches** (its
//! [`sprinkle`]s of the flower row, [`PATCHES`]). A candidate stands on an open top where the
//! moss field grows ([`Moss::grows`]): the canyon's floors and ledges, and a ruin's roof. Its
//! **seat** is the highest top under its layer's footprint (every column any of the layer's
//! items writes, around the candidate's column), so no item is set into the ground or a wall;
//! a footprint over water, or whose tops differ by more than [`MAX_SEAT`], plants nothing.
//! Under that seat Plan 0116's ground rule closes the gap: a clump's foot (its lowest
//! [`CLUMP_FOOTING`] layers) and every flower are filled down to the rock or sand under them
//! ([`svet_world::plant::Item::with_footing`], [`svet_world::plant::Item::resting`]).
//!
//! [`Stack`] is the planted canyon with the overgrowth over it: the moss, the stain, the
//! tufts and the vines read the plants as solid, so none grows into one. [`Vegetated`] is that
//! stack behind the far field's bound ([`Bounded`]): a clip chunk of sky or of deep rock is
//! answered before a layer runs.

use std::sync::Arc;

use svet_world::decorate::{DecoratedSource, Decoration, Halo, Reads};
use svet_world::hash::mix64;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Item, Layer, PlantedSource, Scattered, drape::DRAPE_WINDOW};
use svet_world::prefab::build::{blob, sprinkle};
use svet_world::scatter::PlantSurface;
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, MaterialId, Prefab, Rot, UniformSource, WorldSource,
};

use crate::overgrowth::{Moss, Stain, overgrown_over};
use crate::{MAX_HEIGHT, Rows, RuinsSource, canyon};

/// The clumps' layer: cells of `2^5` = 32 voxels.
pub const CLUMP_CELL_LOG2: u8 = 5;
/// No two clumps closer than this, in voxels.
pub const CLUMP_RADIUS: u16 = 40;
/// The clumps' radii, one item each (roughness [`CLUMP_ROUGHNESS`]).
pub const CLUMP_RADII: [[u32; 3]; 3] = [[3, 3, 2], [4, 4, 3], [5, 5, 3]];
/// The clumps' roughness ([`blob`]).
pub const CLUMP_ROUGHNESS: u8 = 48;
/// A clump's foot: its columns whose lowest voxel lies in its lowest this many layers are
/// filled down to the ground.
pub const CLUMP_FOOTING: u8 = 2;
/// The patches' layer: cells of 32 voxels.
pub const PATCH_CELL_LOG2: u8 = 5;
/// No two patches closer than this, in voxels.
pub const PATCH_RADIUS: u16 = 28;
/// No patch closer than this to a clump, in voxels.
pub const PATCH_CROSS: u16 = 16;
/// The patches: extent and flower count, one item each.
pub const PATCHES: [([u32; 2], u32); 2] = [([9, 9], 14), ([12, 12], 24)];
/// The most the tops under a footprint may differ, in voxels.
pub const MAX_SEAT: i32 = 6;
/// The layers' density where they grow: every candidate passes.
pub const DENSITY: u16 = 65535;
/// The far copies' rule.
pub const FAR_RULE: MipRule = MipRule::Half;

/// The clumps' layer index.
pub const CLUMPS: u8 = 0;
/// The patches' layer index.
pub const FLOWERS: u8 = 1;

const ITEM_SALT: u64 = 0x5E6E_0000_0000_0000;

/// The planted canyon: the scatter's plants over the ruins.
pub type Planted = PlantedSource<RuinsSource, Scattered<RuinsSurface>>;

/// The planted canyon under the overgrowth: every layer run for every chunk.
pub type Stack = DecoratedSource<Planted, Moss, Stain>;

/// The demo world with its vegetation: [`Stack`] behind the far field's bound.
pub type Vegetated = Bounded<Stack>;

/// `source` with its vegetation and its overgrowth, seeded by its own seed.
pub fn vegetated(source: RuinsSource) -> Vegetated {
    let (seed, rows) = (source.seed(), source.rows);
    let stack = overgrown_over(PlantedSource::new(source, planting(source)), seed, rows);
    Bounded::new(source, stack)
}

/// What a clip chunk's box grows by at one clip level before it is held against the canyon's
/// band ([`Bounded::bound`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Growth {
    /// The overgrowth's read around the chunk, in cells: the two passes' read boxes summed,
    /// each bound scaled as the decoration scales it (`max(1, voxels >> level)`, 0 staying 0).
    lo: [i32; 3],
    hi: [i32; 3],
    /// How far in x and y, in voxels, a column lies that can move a plant whose far copy
    /// reaches the read box: the cell either side the planted source lists its plants over,
    /// an item's box to its anchor and the anchor's footprint to its seat.
    across: i32,
    /// The voxels a far copy reaches over its plant's anchor, and under it.
    up: i32,
    down: i32,
}

impl Growth {
    /// Full-detail (level 0) growth around a voxel box: the overgrowth's full-detail inner box
    /// offsets (both passes' reads and anchor extents) plus the plants' reach.
    fn level0(source: &RuinsSource, layers: &[Layer]) -> Self {
        let (min, size) = overgrown_over(UniformSource(AIR), source.seed(), source.rows)
            .inner_box(ChunkCoord([0, 0, 0]));
        let mut g = Growth {
            lo: min.0,
            hi: [0, 1, 2].map(|k| min.0[k] + size[k] - CHUNK_EDGE),
            ..Growth::default()
        };
        let mut widest = 0;
        for item in layers.iter().flat_map(|l| &l.items) {
            let s = item.prefab.size().map(|v| v as i32);
            widest = widest.max(s[0]).max(s[1]);
            g.up = g.up.max(s[2] - 1 - item.anchor[2]);
            g.down = g.down.max(item.anchor[2].max(0));
            if let Some(d) = &item.drape {
                widest = widest.max(d.reach());
                g.up = g.up.max(DRAPE_WINDOW + d.max_thickness());
                g.down = g.down.max(DRAPE_WINDOW + d.sink.max(0));
            }
        }
        g.across = 2 + 2 * widest;
        g
    }

    fn of(level: u8, layers: &[Layer]) -> Self {
        let e = 1i32 << level;
        let cells = |c: i8| {
            let m = i32::from(c.unsigned_abs());
            let m = if m == 0 { 0 } else { (m >> level).max(1) };
            if c < 0 { -m } else { m }
        };
        let sum = |a: [i8; 3], b: [i8; 3]| [0, 1, 2].map(|k| cells(a[k]) + cells(b[k]));
        let (r1, r2): (Reads, Reads) = (Moss::READS, Stain::READS);
        let mut g = Growth {
            lo: sum(r1.lo, r2.lo),
            hi: sum(r1.hi, r2.hi),
            ..Growth::default()
        };
        let mut widest = 0;
        for item in layers.iter().flat_map(|l| &l.items) {
            let s = item.prefab.size().map(|v| v as i32);
            widest = widest.max(s[0]).max(s[1]);
            // The copy's lowest cell is its anchor's less its origin, rounded down to a cell.
            if let Some(c) = item.far_copy(level, Rot::IDENTITY) {
                g.up = g.up.max(c.size()[2] as i32 * e - c.origin[2]);
                g.down = g.down.max(c.origin[2] + e - 1);
            }
        }
        g.across = 2 * e + 2 * widest;
        g
    }
}

/// `stack`, a source stacked on `source`'s canyon and ruins under [`layers`], with the band
/// bound in front of it: [`Bounded::bound_voxels`] answers full-detail chunks and halos of sky
/// or deep rock, [`Bounded::bound`] answers clip chunks and coarse halos, and `stack` is asked
/// for every box that meets the canyon's band.
#[derive(Clone, Debug)]
pub struct Bounded<S> {
    source: RuinsSource,
    stack: S,
    /// Full-detail (level 0) growth for `chunk` and `halo`.
    growth0: Growth,
    /// Clip levels 1 to 3.
    growth: [Growth; 3],
}

impl<S> Bounded<S> {
    /// `stack` behind the bound of `source`, whose seed and rows the stack's layers have.
    pub fn new(source: RuinsSource, stack: S) -> Self {
        let layers = layers(source.seed(), &source.rows);
        Self {
            source,
            stack,
            growth0: Growth::level0(&source, &layers),
            growth: [1, 2, 3].map(|n| Growth::of(n, &layers)),
        }
    }

    /// The stack with no bound: what [`Bounded::bound`] and [`Bounded::bound_voxels`] are
    /// tested against.
    pub fn stack(&self) -> &S {
        &self.stack
    }

    /// The one material of the inclusive voxel box `box_lo..=box_hi` at full detail (level 0),
    /// when the box grown by the overgrowth's inner box lies wholly over or under the canyon's
    /// band over the box's columns and those a plant near it is seated on.
    pub fn bound_voxels(&self, box_lo: [i32; 3], box_hi: [i32; 3]) -> Option<MaterialId> {
        let g = &self.growth0;
        let lo = [0, 1, 2].map(|k| box_lo[k] + g.lo[k]);
        let hi = [0, 1, 2].map(|k| box_hi[k] + g.hi[k]);
        let foot = (
            [0, 1].map(|k| lo[k] - g.across),
            [0, 1].map(|k| hi[k] + g.across),
        );
        let canyon = &self.source.canyon;
        let (z_low, z_high) = canyon.band(foot.0, foot.1);
        if lo[2] > z_high + MAX_HEIGHT + 1 + g.up {
            return Some(AIR);
        }
        if hi[2] <= z_low - canyon::SAND_DEPTH
            && hi[2] < z_low - 1 - g.down
            && hi[2] < canyon.rock_floor(foot.0, foot.1)
        {
            return Some(self.source.rows.stone);
        }
        None
    }

    /// The one material of the inclusive cell box `cell_lo..=cell_hi` at clip `level`.
    fn bound_cells(&self, level: u8, cell_lo: [i32; 3], cell_hi: [i32; 3]) -> Option<MaterialId> {
        let g = self.growth.get(usize::from(level).checked_sub(1)?)?;
        let e = 1i32 << level;
        let lo = [0, 1, 2].map(|k| cell_lo[k] + g.lo[k]);
        let hi = [0, 1, 2].map(|k| cell_hi[k] + g.hi[k]);
        let foot = (
            [0, 1].map(|k| lo[k] * e - g.across),
            [0, 1].map(|k| (hi[k] + 1) * e - 1 + g.across),
        );
        let canyon = &self.source.canyon;
        let (z_low, z_high) = canyon.band(foot.0, foot.1);
        // A plant's anchor is its seat, a top of the band or of a structure on it.
        if lo[2] * e > z_high + MAX_HEIGHT + 1 + g.up {
            return Some(AIR);
        }
        let top = (hi[2] + 1) * e - 1;
        let test = hi[2] * e + e / 2 - 1;
        if test <= z_low - e.max(canyon::SAND_DEPTH)
            && top < z_low - 1 - g.down
            && test < canyon.rock_floor(foot.0, foot.1)
        {
            return Some(self.source.rows.stone);
        }
        None
    }

    /// The one material of clip chunk `at`, when its box of cells, grown by the overgrowth's
    /// read, lies wholly over or under the canyon's band ([`crate::canyon::Canyon::band`]
    /// over the box's columns and those a plant near it is seated on); `None` inside the
    /// band or at a level the far field has not.
    ///
    /// **Air:** the lowest voxel of the grown box is over the band's top by [`MAX_HEIGHT`]
    /// (the tallest structure) and the tallest far copy on the highest seat. No cell's test
    /// voxel is ground, water or structure there, no copy's box meets the grown box, so the
    /// planted source's coarse halo is `Uniform(AIR)` and the overgrowth answers it as given.
    /// **Stone:** the grown box's highest cells are under the band's bottom as
    /// [`RuinsSource`]'s own coarse path asks of its chunk (neither the top solid cell, the
    /// sand nor a bed's row reaches them) and its highest voxel is under the lowest copy on
    /// the lowest seat.
    pub fn bound(&self, at: ClipCoord) -> Option<MaterialId> {
        let cmin = at.chunk.0.map(|c| c * CHUNK_EDGE);
        let cmax = cmin.map(|c| c + CHUNK_EDGE - 1);
        self.bound_cells(at.level, cmin, cmax)
    }
}

impl<S: WorldSource> WorldSource for Bounded<S> {
    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.stack.water_tint(chunk_xy)
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let lo = coord.min_voxel().0;
        let hi = lo.map(|c| c + CHUNK_EDGE - 1);
        match self.bound_voxels(lo, hi) {
            Some(m) => {
                for slot in 0..CHUNK_BRICKS {
                    out.set_brick(slot, Brick::Uniform(m));
                }
            }
            None => self.stack.chunk(coord, out),
        }
    }

    /// [`Bounded::bound`]'s material with the stack not asked, else the stack's answer.
    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        match self.bound(at) {
            Some(m) => ClipFill::Uniform(m),
            None => self.stack.coarse_chunk(at, rule, out),
        }
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        self.stack.column(xy, z, out);
    }

    fn direct_column(&self) -> bool {
        self.stack.direct_column()
    }

    fn halo(&self, out: &mut Halo) {
        let lo = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return;
        }
        let hi = [0, 1, 2].map(|k| lo[k] + size[k] - 1);
        match self.bound_voxels(lo, hi) {
            Some(m) => out.fill(m),
            None => self.stack.halo(out),
        }
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        let lo = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return ClipFill::Cells;
        }
        let hi = [0, 1, 2].map(|k| lo[k] + size[k] - 1);
        match self.bound_cells(at.level, lo, hi) {
            Some(m) => {
                out.fill(m);
                ClipFill::Uniform(m)
            }
            None => self.stack.coarse_halo(at, rule, out),
        }
    }
}

/// The scatter's planting over `source`: [`layers`] on [`RuinsSurface`].
pub fn planting(source: RuinsSource) -> Scattered<RuinsSurface> {
    let layers = layers(source.seed(), &source.rows);
    let surface = RuinsSurface::new(source, &layers);
    Scattered::new(source.seed(), layers, surface).expect("the patches' cross radius is earlier")
}

/// The seed of item `i` of `layer`.
fn item_seed(seed: u64, layer: u8, i: usize) -> u64 {
    mix64(seed ^ ITEM_SALT ^ (u64::from(layer) << 8) ^ i as u64)
}

/// The lowest local z a voxel of `p` lies at.
fn lowest(p: &Prefab) -> i32 {
    let s = p.size().map(|v| v as i32);
    (0..s[2])
        .find(|&z| (0..s[1]).any(|y| (0..s[0]).any(|x| p.get([x, y, z]).is_some())))
        .unwrap_or(0)
}

/// The two layers of `seed` over `rows`: clumps, then flower patches. Every item is anchored
/// on its footprint's centre column, one voxel under its lowest voxel, so it stands on the
/// seat.
pub fn layers(seed: u64, rows: &Rows) -> Vec<Layer> {
    let anchored = |p: Prefab| {
        let s = p.size().map(|v| v as i32);
        let z = lowest(&p) - 1;
        (Arc::new(p), [s[0] / 2, s[1] / 2, z])
    };
    let clumps = CLUMP_RADII
        .iter()
        .enumerate()
        .map(|(i, &r)| {
            let p = blob(item_seed(seed, CLUMPS, i), r, CLUMP_ROUGHNESS, rows.foliage);
            let (p, a) = anchored(p);
            Item::new(p, a, 1)
                .with_footing(CLUMP_FOOTING)
                .with_far(FAR_RULE)
        })
        .collect();
    let patches = PATCHES
        .iter()
        .enumerate()
        .map(|(i, &(extent, count))| {
            let p = sprinkle(item_seed(seed, FLOWERS, i), extent, count, rows.flower);
            let (p, a) = anchored(p);
            Item::new(p, a, 1).resting().with_far(FAR_RULE)
        })
        .collect();
    vec![
        Layer {
            cell_log2: CLUMP_CELL_LOG2,
            radius: CLUMP_RADIUS,
            cross: vec![],
            items: clumps,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: PATCH_CELL_LOG2,
            radius: PATCH_RADIUS,
            cross: vec![(CLUMPS, PATCH_CROSS)],
            items: patches,
            mixes: Vec::new(),
        },
    ]
}

/// Where the demo's vegetation grows: open tops the moss field covers, seated over the
/// highest top under the layer's footprint (the module's doc).
#[derive(Clone, Debug)]
pub struct RuinsSurface {
    source: RuinsSource,
    moss: Moss,
    /// Per layer, every column its items write, as offsets from the anchor's column.
    footprints: Vec<Vec<[i32; 2]>>,
}

impl RuinsSurface {
    /// The surface of `source` for `layers` (the footprints are theirs).
    pub fn new(source: RuinsSource, layers: &[Layer]) -> Self {
        let footprints = layers
            .iter()
            .map(|l| {
                let mut cols = Vec::new();
                for item in &l.items {
                    let s = item.prefab.size().map(|v| v as i32);
                    for y in 0..s[1] {
                        for x in 0..s[0] {
                            if (0..s[2]).any(|z| item.prefab.get([x, y, z]).is_some()) {
                                cols.push([x - item.anchor[0], y - item.anchor[1]]);
                            }
                        }
                    }
                }
                cols.sort_unstable();
                cols.dedup();
                cols
            })
            .collect();
        Self {
            source,
            moss: Moss::new(source.seed(), source.rows),
            footprints,
        }
    }

    /// The top voxel of column `(x, y)` that is not air (a structure's or the surface's), and
    /// whether that voxel is water.
    pub fn top(&self, x: i32, y: i32) -> (i32, bool) {
        let src = &self.source;
        src.with_site(x, y, |site| {
            let col = site.column(&src.canyon, x, y);
            let surface = col.surface();
            let ruin = site
                .ruin_top(x, y)
                .and_then(|t| (surface + 1..=t).rev().find(|&z| site.ruin([x, y, z])));
            match ruin {
                Some(z) if z > surface => (z, false),
                _ => (surface, col.water > col.ground),
            }
        })
    }

    /// The seat of a candidate of `layer` at column `xy`: the highest top under the layer's
    /// footprint, or `None` over water or where the tops differ by more than [`MAX_SEAT`].
    pub fn seat(&self, layer: u8, xy: [i32; 2]) -> Option<i32> {
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for d in &self.footprints[usize::from(layer)] {
            let (t, wet) = self.top(xy[0] + d[0], xy[1] + d[1]);
            if wet {
                return None;
            }
            lo = lo.min(t);
            hi = hi.max(t);
            if hi - lo > MAX_SEAT {
                return None;
            }
        }
        Some(hi)
    }
}

impl PlantSurface for RuinsSurface {
    /// A candidate stands where its column's top is dry and the moss field grows there, on
    /// its [`RuinsSurface::seat`].
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        let (t, wet) = self.top(xy[0], xy[1]);
        if wet || !self.moss.grows([xy[0], xy[1], t]) {
            return None;
        }
        Some((self.seat(layer, xy)?, DENSITY))
    }

    /// Rock or sand: a fill never rests on water.
    fn is_ground(&self, m: MaterialId) -> bool {
        self.source.rows.is_rock(m) || m == self.source.rows.sand
    }

    /// Unturned: the footprints are the items' own.
    fn turn(&self, _layer: u8, _at: [i32; 3], _picked: u8) -> Option<u8> {
        Some(0)
    }
}
