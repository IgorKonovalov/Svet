//! The vegetation: the demo's free-standing growth, planted by the engine's scatter (ADR-0091)
//! under the overgrowth, which hangs the vines ([`crate::overgrowth`]).
//!
//! Layers over [`RuinsSurface`]:
//! - **trees** ([`TREES`]): stunted Colorado pinyon pines (`bark` + `pine`) and twisted canyon
//!   junipers (`bark` + `foliage`) grown deterministically via `svet_world::grow` (`3.0-6.5 m`,
//!   `<= 70` voxels tall), sparsely scattered on dry natural canyon benches where [`Moss::grows`]
//!   holds, kept off ruin roofs and outside a [`RUIN_HALO`] + crown-reach buffer around every
//!   `Structure::flat_rect` across region borders, and clear of named shot sightlines.
//! - **clumps** ([`CLUMPS`]): the engine's [`blob`]s of the foliage row ([`CLUMP_RADII`]), kept
//!   clear of tree trunks.
//! - **flower patches** ([`FLOWERS`]): [`sprinkle`]s of the flower row ([`PATCHES`]), kept
//!   [`PATCH_CROSS`] from clumps and clear of tree trunks.
//!
//! Every candidate's **seat** is the highest top under its seating footprint (the rotated
//! trunk-foot columns for trees; every written column for clumps and flowers), rejecting wet
//! columns or slopes steeper than the layer's seat limit (`TREE_MAX_SEAT` or `MAX_SEAT`). Under
//! that seat, `Item::with_footing` or `Item::resting` fills the foot down to the rock or sand.
//! Tree crowns begin strictly above `anchor[2] + TREE_FOOTING`, so tree footing columns carry
//! `bark` only.
//!
//! [`Stack`] is the planted canyon with the overgrowth over it: the moss, the stain, the tufts
//! and the vines read the plants as solid, so none grows into one. [`Vegetated`] is that stack
//! behind the far field's bound ([`Bounded`]): a clip chunk of sky or of deep rock is answered
//! before a layer runs.

use std::sync::{Arc, Mutex};

use svet_world::decorate::{DecoratedSource, Decoration, Halo, Reads};
use svet_world::fixed::{FIXED_HALF, FIXED_ONE};
use svet_world::grow::{
    Ellipsoid, Envelope, GrowSettings, Pipe, Revolved, Shell, TipBlobs, Union, colonize, rasterize,
};
use svet_world::hash::{hash3, mix64};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Item, Layer, PlantedSource, Scattered, drape::DRAPE_WINDOW};
use svet_world::prefab::build::{blob, sprinkle};
use svet_world::scatter::PlantSurface;
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, MaterialId, Prefab, Rot, UniformSource, WorldSource,
};

use crate::overgrowth::{Moss, Stain, overgrown_over};
use crate::{MAX_HEIGHT, Rows, RuinsSource, SHOT_NAMES, canyon};

/// The tree layer: cells of `2^6` = 64 voxels (6.4 m).
pub const TREE_CELL_LOG2: u8 = 6;
/// Minimum spacing between canyon trees, in voxels (15.2 m).
pub const TREE_RADIUS: u16 = 152;
/// Tree footing depth, in voxels: only `bark` trunk-foot columns fall inside this band.
pub const TREE_FOOTING: u8 = 8;
/// Maximum terrain height span across a tree's trunk-foot footprint, in voxels (0.5 m).
pub const TREE_MAX_SEAT: i32 = 5;
/// Minimum buffer outside every `Structure::flat_rect`, in voxels (4.8 m), before adding crown
/// reach.
pub const RUIN_HALO: i32 = 48;
/// Number of grown canyon tree variants (4 pinyon pines + 4 twisted junipers).
pub const TREE_VARIANTS: usize = 8;
/// Minimum distance from a clump to a tree trunk centre, in voxels.
pub const CLUMP_TREE_CROSS: u16 = 24;
/// Minimum distance from a flower patch to a tree trunk centre, in voxels.
pub const PATCH_TREE_CROSS: u16 = 22;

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
/// The most the tops under a clump or flower footprint may differ, in voxels.
pub const MAX_SEAT: i32 = 6;
/// The layers' density where they grow: every candidate passes.
pub const DENSITY: u16 = 65535;
/// The far copies' rule.
pub const FAR_RULE: MipRule = MipRule::Half;

/// The canyon trees' layer index.
pub const TREES: u8 = 0;
/// The clumps' layer index.
pub const CLUMPS: u8 = 1;
/// The patches' layer index.
pub const FLOWERS: u8 = 2;

const ITEM_SALT: u64 = 0x5E6E_0000_0000_0000;
const PINYON_SALT: u64 = 0x5E6E_0100_0000_0001;
const JUNIPER_SALT: u64 = 0x5E6E_0200_0000_0001;

/// Maximum cached `(seed, rows)` layer tables held concurrently.
const LAYER_CACHE_LIMIT: usize = 8;

/// Clear radius around each named shot eye before adding tree crown reach, in voxels.
const SHOT_EYE_CLEAR: i32 = 36;
/// Foreground sightline half-width for `facade` and `cliff` before adding tree crown reach.
const FOREGROUND_CORRIDOR: i32 = 24;
/// Foreground sightline half-width for `lake` and `canyon` before adding tree crown reach.
const NEAR_CORRIDOR: i32 = 20;
/// Foreground sightline length for `lake` and `canyon`, in voxels (15 m).
const NEAR_CORRIDOR_LEN: i64 = 150;
/// Horizontal lake-shore buffer where dry benches still belong to riparian reeds rather than
/// trees, in voxels.
const LAKE_TREE_BUFFER: i32 = 60;
/// Vertical clearance above `lake.level` required for a tree inside `lake.radius + LAKE_TREE_BUFFER`.
const LAKE_TREE_MIN_Z: i32 = 14;

/// cos and sin of `k` sixteenths of a turn, in thousandths.
const COS16: [i32; 16] = [
    1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383, 0, 383, 707, 924,
];

fn dir16(k: u64) -> [i32; 2] {
    let k = (k % 16) as usize;
    [COS16[k], COS16[(k + 12) % 16]]
}

type LayersCacheEntry = ((u64, Rows), Arc<[Layer]>);

static LAYERS_CACHE: Mutex<Vec<LayersCacheEntry>> = Mutex::new(Vec::new());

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
        let layers = shared_layers(source.seed(), &source.rows);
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

/// The scatter's planting over `source`: [`shared_layers`] on [`RuinsSurface`].
pub fn planting(source: RuinsSource) -> Scattered<RuinsSurface> {
    let layers = shared_layers(source.seed(), &source.rows);
    let surface = RuinsSurface::new(source, &layers);
    Scattered::new(source.seed(), layers.to_vec(), surface)
        .expect("every cross radius names an earlier layer")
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

/// Wraps a grown tree prefab into an [`Item`] anchored one voxel below its lowest voxel on the
/// root column, pre-warming footing and far-copy caches.
fn tree_item(prefab: Prefab, root: [i32; 3], weight: u16) -> Item {
    let z = lowest(&prefab) - 1;
    let item = Item::new(Arc::new(prefab), [root[0], root[1], z], weight)
        .with_footing(TREE_FOOTING)
        .with_far(FAR_RULE);
    let _ = item.fill_columns();
    let _ = item.far_fill_columns();
    item
}

/// Grows one stunted Colorado pinyon pine variant (`44-62` voxels tall): visible leaning `bark`
/// trunk and boughs under irregular scalloped `Revolved` + offset-bough needle tiers (`pine`).
fn grow_pinyon(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ PINYON_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    // Stagger heights cleanly across the 4 variants (44..=63 voxels tall including tip blobs).
    let target_top = 44 + (variant as i32 * 5) + pick(0, 0, 4);
    let from = pick(1, 14, 18);
    let radius = pick(2, 14, 19);
    let lean_mag = pick(3, 3, 7);
    let d = dir16(h(4));
    let ox = d[0] * lean_mag / 1000;
    let oy = d[1] * lean_mag / 1000;

    // 3-4 irregular scalloped bough shelves tapering to a slightly domed pinyon crown.
    let tiers = 3 + (variant % 2) as i32;
    let mut radii = Vec::with_capacity((tiers * 3 + 2) as usize);
    for t in 0..tiers {
        let w = radius * (tiers - t + 1) / (tiers + 1);
        let wide = (w + pick(10 + t, -1, 1)).max(4);
        let pinch = (wide * 52 / 100).max(3);
        radii.push(wide as u16);
        radii.push((wide * 82 / 100).max(3) as u16);
        radii.push(pinch as u16);
    }
    radii.push(3);
    radii.push(0);

    let rev_h = (target_top - from).max(20) as u32;
    let main_crown: Box<dyn Envelope> = Box::new(Shell {
        outer: Revolved {
            base: [ox, oy, from],
            height: rev_h,
            radii,
        },
        core: 88,
    });

    // Add 2 asymmetric protruding horizontal bough pads to break rotational cone symmetry.
    let mut parts: Vec<Box<dyn Envelope>> = vec![main_crown];
    for b in 0..2 {
        let bd = dir16(h(20 + b) + (b as u64) * 7);
        let reach = radius * (5 + b) / 10;
        let bz = from + (rev_h as i32) * (1 + b) / 3 + pick(30 + b, -2, 2);
        let br = (radius * 45 / 100).clamp(6, 9) as u32;
        parts.push(Box::new(Ellipsoid {
            center: [ox + bd[0] * reach / 1000, oy + bd[1] * reach / 1000, bz],
            radii: [br, br, 4],
        }));
    }
    let env = Union(parts);

    // Slight wind-charactered horizontal pull and gentle upward lift.
    let tropism = [
        i64::from(d[0]) * FIXED_ONE / 12_000,
        i64::from(d[1]) * FIXED_ONE / 12_000,
        i64::from(pick(5, 50, 140)) * FIXED_ONE / 1024,
    ];
    let params = GrowSettings {
        root: [0, 0, 0],
        points: 380,
        influence: 14,
        kill: 4,
        step: 2 * FIXED_ONE,
        rounds: 150,
        tropism,
    };
    let mut skel = colonize(s, &env, params);
    skel.radii(Pipe { tip: FIXED_HALF });
    let cap = i64::from(pick(6, 448, 560));
    skel.cap_root(cap);

    let tips = TipBlobs {
        seed: s,
        radii: [4, 4, 2],
        roughness: 50,
        material: rows.pine,
    };
    let g = rasterize(&skel, rows.bark, Some(tips));
    tree_item(g.prefab, g.root, 3)
}

/// Grows one twisted Utah / canyon juniper variant (`30-46` voxels tall): strongly leaning
/// gnarled `bark` trunk splitting into asymmetric multi-lobed `foliage` pads.
fn grow_juniper(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ JUNIPER_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    // Compact gnarled canyon height (30..=46 voxels including tip blobs).
    let target_top = 29 + (variant as i32 * 3) + pick(0, 0, 4);
    let from = pick(1, 13, 15);
    let radius = pick(2, 13, 18);
    let lean_mag = pick(3, 5, 10);
    let d = dir16(h(4));
    let ox = d[0] * lean_mag / 1000;
    let oy = d[1] * lean_mag / 1000;

    // 3-4 staggered asymmetric lobes: wider flattened juniper pads at uneven heights.
    let lobe_count = 3 + (variant % 2);
    let span = (target_top - from).max(12);
    let mut lobes: Vec<Box<dyn Envelope>> = Vec::with_capacity(lobe_count + 1);
    for i in 0..lobe_count {
        let a = dir16((i as u64) * 16 / (lobe_count as u64) + (h(10 + i as i32) & 3));
        let ring = radius * pick(20 + i as i32, 35, 58) / 100;
        let rz = pick(30 + i as i32, 4, 6);
        let cz =
            (from + rz + (span - 2 * rz).max(2) * (i as i32) / (lobe_count as i32)).max(from + rz);
        let rx = (radius * pick(40 + i as i32, 48, 66) / 100).clamp(6, 11) as u32;
        let ry = (radius * pick(50 + i as i32, 46, 64) / 100).clamp(6, 11) as u32;
        lobes.push(Box::new(Ellipsoid {
            center: [ox + a[0] * ring / 1000, oy + a[1] * ring / 1000, cz],
            radii: [rx, ry, rz as u32],
        }));
    }
    // High wind-offset crown cap lobe.
    lobes.push(Box::new(Ellipsoid {
        center: [ox, oy, (target_top - 4).max(from + 5)],
        radii: [
            (radius * 52 / 100).clamp(6, 10) as u32,
            (radius * 46 / 100).clamp(5, 9) as u32,
            4,
        ],
    }));

    let env = Shell {
        outer: Union(lobes),
        core: 84,
    };

    // Stronger horizontal wind twist and low/flattening z-tropism for gnarled limbs.
    let tropism = [
        i64::from(d[0]) * FIXED_ONE / 7_500,
        i64::from(d[1]) * FIXED_ONE / 7_500,
        i64::from(pick(5, -70, 50)) * FIXED_ONE / 1024,
    ];
    let params = GrowSettings {
        root: [0, 0, 0],
        points: 290,
        influence: 13,
        kill: 4,
        step: 2 * FIXED_ONE,
        rounds: 140,
        tropism,
    };
    let mut skel = colonize(s, &env, params);
    skel.radii(Pipe { tip: FIXED_HALF });
    let cap = i64::from(pick(6, 384, 512));
    skel.cap_root(cap);

    let blob_radii = if variant.is_multiple_of(2) {
        [3, 3, 2]
    } else {
        [4, 3, 2]
    };
    let tips = TipBlobs {
        seed: s,
        radii: blob_radii,
        roughness: 56,
        material: rows.foliage,
    };
    let g = rasterize(&skel, rows.bark, Some(tips));
    tree_item(g.prefab, g.root, 2)
}

/// Builds the scatter layers of `seed` over `rows` without caching.
fn build_layers(seed: u64, rows: &Rows) -> Arc<[Layer]> {
    let anchored = |p: Prefab| {
        let s = p.size().map(|v| v as i32);
        let z = lowest(&p) - 1;
        (Arc::new(p), [s[0] / 2, s[1] / 2, z])
    };
    let mut trees = Vec::with_capacity(TREE_VARIANTS);
    for v in 0..4 {
        trees.push(grow_pinyon(seed, v, rows));
    }
    for v in 0..4 {
        trees.push(grow_juniper(seed, v, rows));
    }
    let clumps = CLUMP_RADII
        .iter()
        .enumerate()
        .map(|(i, &r)| {
            let p = blob(item_seed(seed, CLUMPS, i), r, CLUMP_ROUGHNESS, rows.foliage);
            let (p, a) = anchored(p);
            let item = Item::new(p, a, 1)
                .with_footing(CLUMP_FOOTING)
                .with_far(FAR_RULE);
            let _ = item.fill_columns();
            item
        })
        .collect();
    let patches = PATCHES
        .iter()
        .enumerate()
        .map(|(i, &(extent, count))| {
            let p = sprinkle(item_seed(seed, FLOWERS, i), extent, count, rows.flower);
            let (p, a) = anchored(p);
            let item = Item::new(p, a, 1).resting().with_far(FAR_RULE);
            let _ = item.fill_columns();
            item
        })
        .collect();
    Arc::from(vec![
        Layer {
            cell_log2: TREE_CELL_LOG2,
            radius: TREE_RADIUS,
            cross: vec![],
            items: trees,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: CLUMP_CELL_LOG2,
            radius: CLUMP_RADIUS,
            cross: vec![(TREES, CLUMP_TREE_CROSS)],
            items: clumps,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: PATCH_CELL_LOG2,
            radius: PATCH_RADIUS,
            cross: vec![(TREES, PATCH_TREE_CROSS), (CLUMPS, PATCH_CROSS)],
            items: patches,
            mixes: Vec::new(),
        },
    ])
}

/// The cached layers of `seed` over `rows`: built once per `(seed, rows)` and shared by
/// [`planting`] and [`Bounded::new`].
pub fn shared_layers(seed: u64, rows: &Rows) -> Arc<[Layer]> {
    let key = (seed, *rows);
    {
        let mut cache = LAYERS_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(pos) = cache.iter().rposition(|(k, _)| *k == key) {
            let last = cache.len() - 1;
            if pos != last {
                let entry = cache.remove(pos);
                cache.push(entry);
            }
            return Arc::clone(&cache[last].1);
        }
    }
    let built = build_layers(seed, rows);
    let mut cache = LAYERS_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, existing)) = cache.iter().find(|(k, _)| *k == key) {
        return Arc::clone(existing);
    }
    if cache.len() >= LAYER_CACHE_LIMIT {
        cache.remove(0);
    }
    cache.push((key, Arc::clone(&built)));
    built
}

/// The scatter layers of `seed` over `rows`: trees, clumps, then flower patches.
pub fn layers(seed: u64, rows: &Rows) -> Vec<Layer> {
    shared_layers(seed, rows).to_vec()
}

/// A 2D exclusion shape around named camera shots and foreground sightlines (pure integer).
#[derive(Clone, Copy, Debug)]
enum ClearZone {
    Circle {
        center: [i32; 2],
        radius2: i64,
    },
    Capsule {
        a: [i32; 2],
        b: [i32; 2],
        radius2: i64,
    },
}

impl ClearZone {
    fn contains(&self, p: [i32; 2]) -> bool {
        match *self {
            Self::Circle { center, radius2 } => {
                let dx = i64::from(p[0] - center[0]);
                let dy = i64::from(p[1] - center[1]);
                dx * dx + dy * dy <= radius2
            }
            Self::Capsule { a, b, radius2 } => {
                let wx = i64::from(p[0] - a[0]);
                let wy = i64::from(p[1] - a[1]);
                let dx = i64::from(b[0] - a[0]);
                let dy = i64::from(b[1] - a[1]);
                let dd = i128::from(dx) * i128::from(dx) + i128::from(dy) * i128::from(dy);
                let wd = i128::from(wx) * i128::from(dx) + i128::from(wy) * i128::from(dy);
                let ww = i128::from(wx) * i128::from(wx) + i128::from(wy) * i128::from(wy);
                let r2 = i128::from(radius2);
                if wd <= 0 || dd == 0 {
                    ww <= r2
                } else if wd >= dd {
                    let ex = i128::from(wx - dx);
                    let ey = i128::from(wy - dy);
                    ex * ex + ey * ey <= r2
                } else {
                    ww * dd - wd * wd <= r2 * dd
                }
            }
        }
    }
}

/// Integer square root (`floor(sqrt(n))`) for 2D corridor clamping without floating point.
fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << (128 - n.leading_zeros()).div_ceil(2);
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Builds deterministic tree-clearance zones around all named shots and foreground sightlines.
fn shot_clear_zones(source: &RuinsSource, tree_reach: i32) -> Vec<ClearZone> {
    let mut zones = Vec::new();
    let eye_r = i64::from(SHOT_EYE_CLEAR + tree_reach);
    let fg_r = i64::from(FOREGROUND_CORRIDOR + tree_reach);
    let near_r = i64::from(NEAR_CORRIDOR + tree_reach);
    for name in SHOT_NAMES {
        let Some(shot) = source.shot(name) else {
            continue;
        };
        let eye = [shot.eye[0], shot.eye[1]];
        let target = [shot.target[0], shot.target[1]];
        zones.push(ClearZone::Circle {
            center: eye,
            radius2: eye_r * eye_r,
        });
        match name {
            "facade" | "cliff" => {
                zones.push(ClearZone::Capsule {
                    a: eye,
                    b: target,
                    radius2: fg_r * fg_r,
                });
            }
            "lake" | "canyon" => {
                let dx = i64::from(target[0] - eye[0]);
                let dy = i64::from(target[1] - eye[1]);
                let d2 = (dx * dx + dy * dy) as u128;
                let len = isqrt_u128(d2) as i64;
                if len > 0 {
                    let step = len.min(NEAR_CORRIDOR_LEN);
                    let end = [
                        eye[0] + (dx * step / len) as i32,
                        eye[1] + (dy * step / len) as i32,
                    ];
                    zones.push(ClearZone::Capsule {
                        a: eye,
                        b: end,
                        radius2: near_r * near_r,
                    });
                }
            }
            _ => {}
        }
    }
    zones
}

/// Rotated trunk-foot columns (under all 4 z-turns) for a layer's footing items.
fn trunk_footprint(layer: &Layer) -> Vec<[i32; 2]> {
    let mut cols = vec![[0, 0]];
    for item in &layer.items {
        if let Some(fill) = item.fill_columns() {
            for col in fill {
                let dx = col.xy[0] as i32 - item.anchor[0];
                let dy = col.xy[1] as i32 - item.anchor[1];
                cols.extend([[dx, dy], [-dy, dx], [-dx, -dy], [dy, -dx]]);
            }
        }
    }
    cols.sort_unstable();
    cols.dedup();
    cols
}

/// Every written column of a layer's items, relative to each item's anchor.
fn full_footprint(layer: &Layer) -> Vec<[i32; 2]> {
    let mut cols = Vec::new();
    for item in &layer.items {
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
}

/// Where the demo's vegetation grows: open tops the moss field covers, seated over the
/// highest top under the layer's footprint (the module's doc).
#[derive(Clone, Debug)]
pub struct RuinsSurface {
    source: RuinsSource,
    moss: Moss,
    /// Per layer, the seating columns relative to the anchor's column.
    footprints: Vec<Vec<[i32; 2]>>,
    /// Tree exclusion halo outside every `Structure::flat_rect`: `RUIN_HALO + tree_reach`.
    tree_ruin_halo: i32,
    /// Shot-eye and foreground sightline exclusions for `TREES`.
    tree_clear: Vec<ClearZone>,
}

impl RuinsSurface {
    /// The surface of `source` for `layers` (the footprints and reach are theirs).
    pub fn new(source: RuinsSource, layers: &[Layer]) -> Self {
        let tree_reach = layers
            .get(usize::from(TREES))
            .map_or(0, |l| l.items.iter().map(Item::reach).max().unwrap_or(0));
        let footprints = layers
            .iter()
            .enumerate()
            .map(|(idx, l)| {
                if idx == usize::from(TREES) {
                    trunk_footprint(l)
                } else {
                    full_footprint(l)
                }
            })
            .collect();
        let tree_clear = shot_clear_zones(&source, tree_reach);
        Self {
            source,
            moss: Moss::new(source.seed(), source.rows),
            footprints,
            tree_ruin_halo: RUIN_HALO + tree_reach,
            tree_clear,
        }
    }

    /// The top voxel of column `(x, y)` that is not air (a structure's or the surface's),
    /// whether that voxel is water, and whether it belongs to a structure.
    fn top_info(&self, x: i32, y: i32) -> (i32, bool, bool) {
        let src = &self.source;
        src.with_site(x, y, |site| {
            let col = site.column(&src.canyon, x, y);
            let surface = col.surface();
            let ruin = site
                .ruin_top(x, y)
                .and_then(|t| (surface + 1..=t).rev().find(|&z| site.ruin([x, y, z])));
            match ruin {
                Some(z) if z > surface => (z, false, true),
                _ => (surface, col.water > col.ground, false),
            }
        })
    }

    /// The top voxel of column `(x, y)` that is not air (a structure's or the surface's), and
    /// whether that voxel is water.
    pub fn top(&self, x: i32, y: i32) -> (i32, bool) {
        let (z, wet, _) = self.top_info(x, y);
        (z, wet)
    }

    /// Whether column `xy` lies within `halo` voxels (Chebyshev/axis-aligned) of any
    /// structure's `flat_rect()`, checking across region borders via `with_region_site`.
    fn near_ruin(&self, xy: [i32; 2], halo: i32) -> bool {
        let r0 = canyon::region_of(xy[0] - halo, xy[1] - halo);
        let r1 = canyon::region_of(xy[0] + halo, xy[1] + halo);
        for ry in r0[1]..=r1[1] {
            for rx in r0[0]..=r1[0] {
                let hit = self.source.with_region_site([rx, ry], |site| {
                    site.structures.iter().any(|s| {
                        let (lo, hi) = s.flat_rect();
                        xy[0] >= lo[0] - halo
                            && xy[0] < hi[0] + halo
                            && xy[1] >= lo[1] - halo
                            && xy[1] < hi[1] + halo
                    })
                });
                if hit {
                    return true;
                }
            }
        }
        false
    }

    /// Whether column `xy` at height `z` sits on a lake's immediate wet shoreline strip that
    /// belongs to open beach and riparian reeds rather than canyon trees.
    fn on_lake_shore_strip(&self, xy: [i32; 2], z: i32) -> bool {
        self.source.with_site(xy[0], xy[1], |site| {
            let Some(lake) = site.lake else {
                return false;
            };
            let dx = i64::from(xy[0] - lake.center[0]);
            let dy = i64::from(xy[1] - lake.center[1]);
            let reach = i64::from(lake.radius + LAKE_TREE_BUFFER);
            dx * dx + dy * dy <= reach * reach && z < lake.level + LAKE_TREE_MIN_Z
        })
    }

    /// The seat of a candidate of `layer` at column `xy`: the highest top under the layer's
    /// footprint, or `None` over water, on a ruin (for `TREES`), or where the tops differ by
    /// more than the layer's seat limit.
    pub fn seat(&self, layer: u8, xy: [i32; 2]) -> Option<i32> {
        let max_seat = if layer == TREES {
            TREE_MAX_SEAT
        } else {
            MAX_SEAT
        };
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for d in &self.footprints[usize::from(layer)] {
            let (t, wet, on_ruin) = self.top_info(xy[0] + d[0], xy[1] + d[1]);
            if wet || (layer == TREES && on_ruin) {
                return None;
            }
            lo = lo.min(t);
            hi = hi.max(t);
            if hi - lo > max_seat {
                return None;
            }
        }
        Some(hi)
    }
}

impl PlantSurface for RuinsSurface {
    /// A candidate stands where its column's top is dry and the moss field grows there, on
    /// its [`RuinsSurface::seat`]. Trees additionally stay off ruin roofs, outside
    /// `RUIN_HALO + crown_reach` of every structure, off immediate lake shore strips, and
    /// clear of named shot eyes and foreground sightlines.
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        let (t, wet, on_ruin) = self.top_info(xy[0], xy[1]);
        if wet || !self.moss.grows([xy[0], xy[1], t]) {
            return None;
        }
        if layer == TREES
            && (on_ruin
                || self.on_lake_shore_strip(xy, t)
                || self.tree_clear.iter().any(|z| z.contains(xy))
                || self.near_ruin(xy, self.tree_ruin_halo))
        {
            return None;
        }
        Some((self.seat(layer, xy)?, DENSITY))
    }

    /// Rock or sand: a fill never rests on water.
    fn is_ground(&self, m: MaterialId) -> bool {
        self.source.rows.is_rock(m) || m == self.source.rows.sand
    }

    /// Trees rotate across all 4 quarter turns about z; clumps and flower patches stay
    /// unturned.
    fn turn(&self, layer: u8, _at: [i32; 3], picked: u8) -> Option<u8> {
        if layer == TREES {
            Some(picked)
        } else {
            Some(0)
        }
    }
}
