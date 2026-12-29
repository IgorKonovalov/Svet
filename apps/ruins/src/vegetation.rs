//! The vegetation: the demo's free-standing growth, planted by the engine's scatter (ADR-0091)
//! under the overgrowth, which hangs the vines ([`crate::overgrowth`]).
//!
//! Five layers over [`RuinsSurface`]:
//! - **trees** ([`TREES`]): stunted Colorado pinyon pines (`bark` + `pine`) and twisted canyon
//!   junipers (`bark` + `foliage`) grown deterministically via `svet_world::grow` (`3.0-6.5 m`,
//!   `<= 70` voxels tall), sparsely scattered on dry natural canyon benches where [`Moss::grows`]
//!   holds, kept off ruin roofs and outside [`RUIN_HALO`] + crown reach around every
//!   `Structure::flat_rect` across region borders, and clear of named shot sightlines.
//! - **riparian** ([`RIPARIAN`]): discontinuous `ValueNoise`-modulated lakeside stands (`>= 35%`
//!   open sandy beach) on dry natural shores `0..=18` voxels above `lake.level` within `10 m`
//!   past `lake.radius`: multi-stalk `reed` rushes (`1.2-2.2 m`) at the wet sand edge (`0..=5`)
//!   blending into airy grown multi-stemmed willow/tamarisk shrubs (`1.6-2.8 m`) on low banks
//!   (`6..=18`) via `Layer::mixes`.
//! - **scrub** ([`SCRUB`]): spiky agave/yucca rosettes (`0.7-1.6 m`) and compact grown desert
//!   sagebrush (`0.7-1.2 m`) along dry natural outer margins of [`Moss`] pockets (`0` on ruins).
//! - **clumps** ([`CLUMPS`]): low foliage [`blob`] pillows ([`CLUMP_RADII`]) on canyon benches
//!   and ruin ledges, cross-spaced off the taller layers.
//! - **flower patches** ([`FLOWERS`]): [`sprinkle`] blooms ([`PATCHES`]), cross-spaced off all
//!   earlier layers.
//!
//! [`Stack`] is the planted canyon with the overgrowth over it. [`Vegetated`] is that stack
//! behind the far field's bound ([`Bounded`]): a clip chunk of sky or deep rock is answered
//! before any layer runs.

mod plants;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use svet_world::decorate::{DecoratedSource, Decoration, Halo};
use svet_world::hash::{ValueNoise, mix64};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk};
use svet_world::lod::{CLIP_LEVELS, ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Item, Layer, PlantedSource, Scattered, drape::DRAPE_WINDOW};
use svet_world::prefab::build::{blob, sprinkle};
use svet_world::scatter::PlantSurface;
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, MaterialId, Prefab, Rot, UniformSource, WorldSource,
};

use crate::overgrowth::{Moss, Stain, THRESHOLD as MOSS_THRESHOLD, overgrown_over};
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

/// The riparian shoreline layer: cells of `2^4` = 16 voxels (1.6 m).
pub const RIPARIAN_CELL_LOG2: u8 = 4;
/// Minimum spacing between riparian plants, in voxels (2.4 m).
pub const RIPARIAN_RADIUS: u16 = 24;
/// Riparian cross-spacing off canyon trees, in voxels.
pub const RIPARIAN_TREE_CROSS: u16 = 28;
/// Horizontal reach past `lake.radius` where riparian stands may grow, in voxels (10 m).
pub const RIPARIAN_LAKE_REACH: i32 = 100;
/// Maximum height above `lake.level` for riparian plants, in voxels (1.8 m).
pub const RIPARIAN_MAX_Z: i32 = 18;
/// Height above `lake.level` up to which pure wet-edge reeds dominate, in voxels (0.6 m).
pub const RIPARIAN_REED_Z: i32 = 6;
/// Height above `lake.level` up to which reeds and shrubs blend before bank shrubs take over.
pub const RIPARIAN_BLEND_Z: i32 = 11;
/// Maximum terrain span across a riparian plant's base footprint, in voxels.
pub const RIPARIAN_MAX_SEAT: i32 = 5;
/// Riparian stand noise cell (`2^7` = 128 voxels = 12.8 m stands, >= 35% open beach).
pub const RIPARIAN_STAND_CELL_LOG2: u32 = 7;
/// Threshold on the shoreline stand `ValueNoise` (`-32768..=32767`); `> 2_800` leaves > 55%
/// of the sandy shore open turquoise beach with discontinuous lush clusters.
pub const RIPARIAN_STAND_THRESHOLD: i64 = 2_800;
/// Number of riparian variants (4 reed/rush clumps + 4 multi-stemmed willow/tamarisk shrubs).
pub const RIPARIAN_VARIANTS: usize = 8;

/// The dry-margin desert scrub layer: cells of `2^5` = 32 voxels (3.2 m).
pub const SCRUB_CELL_LOG2: u8 = 5;
/// Minimum spacing between desert scrub plants, in voxels (3.8 m).
pub const SCRUB_RADIUS: u16 = 38;
/// Scrub cross-spacing off trees and riparian stands, in voxels.
pub const SCRUB_TREE_CROSS: u16 = 28;
pub const SCRUB_RIPARIAN_CROSS: u16 = 18;
/// Maximum terrain span across a scrub plant's base footprint, in voxels.
pub const SCRUB_MAX_SEAT: i32 = 5;
/// Dry outer-margin moss-field band for scrub (straddles `MOSS_THRESHOLD = 6_500`).
pub const SCRUB_FIELD_MIN: i64 = MOSS_THRESHOLD - 1_800;
pub const SCRUB_FIELD_MAX: i64 = MOSS_THRESHOLD + 4_500;
/// Number of desert scrub variants (3 spiky agave/yucca rosettes + 3 desert sagebrush).
pub const SCRUB_VARIANTS: usize = 6;
/// Clearance outside every `Structure::flat_rect` for riparian and scrub plants, in voxels.
pub const LOW_RUIN_HALO: i32 = 12;

/// Minimum distance from a clump to earlier layers, in voxels.
pub const CLUMP_TREE_CROSS: u16 = 24;
pub const CLUMP_RIPARIAN_CROSS: u16 = 16;
pub const CLUMP_SCRUB_CROSS: u16 = 16;
/// Minimum distance from a flower patch to earlier layers, in voxels.
pub const PATCH_TREE_CROSS: u16 = 22;
pub const PATCH_RIPARIAN_CROSS: u16 = 14;
pub const PATCH_SCRUB_CROSS: u16 = 14;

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
/// The lakeside riparian reeds and shrubs layer index.
pub const RIPARIAN: u8 = 1;
/// The dry-margin desert scrub (agave/yucca and sagebrush) layer index.
pub const SCRUB: u8 = 2;
/// The clumps' layer index.
pub const CLUMPS: u8 = 3;
/// The patches' layer index.
pub const FLOWERS: u8 = 4;
/// Canyon boulders, lake/wash bleached driftwood and shaded damp fern pockets (Plan 0200).
pub const SHORE_ROCKS: u8 = 5;
/// Number of variants in [`SHORE_ROCKS`] (`2` shore boulders, `2` driftwood, `2` mossy boulders, `2` ferns).
pub const SHORE_ROCK_VARIANTS: usize = 8;

const ITEM_SALT: u64 = 0x5E6E_0000_0000_0000;
const RIPARIAN_STAND_SALT: u64 = 0x5E6E_0700_0000_0001;

/// Maximum cached `(seed, rows)` layer tables held concurrently.
const LAYER_CACHE_LIMIT: usize = 8;

/// Clear radius around each named shot eye before adding item reach, in voxels.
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
    lo: [i32; 3],
    hi: [i32; 3],
    across: i32,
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
        let add = |acc: [i32; 3], b: [i8; 3]| [0, 1, 2].map(|k| acc[k] + cells(b[k]));
        let (mut lo, mut hi) = ([0; 3], [0; 3]);
        if level <= Moss::MAX_COARSE_LEVEL {
            lo = add(lo, Moss::READS.lo);
            hi = add(hi, Moss::READS.hi);
        }
        if level <= Stain::MAX_COARSE_LEVEL {
            lo = add(lo, Stain::READS.lo);
            hi = add(hi, Stain::READS.hi);
        }
        let mut g = Growth {
            lo,
            hi,
            ..Growth::default()
        };
        let mut widest = 0;
        for item in layers.iter().flat_map(|l| &l.items) {
            let has_drape = level == 1 && item.drape.is_some();
            if let Some(c) = item.far_copy(level, Rot::IDENTITY) {
                let s = item.prefab.size().map(|v| v as i32);
                widest = widest.max(s[0]).max(s[1]);
                g.up = g.up.max(c.size()[2] as i32 * e - c.origin[2]);
                g.down = g.down.max(c.origin[2] + e - 1);
            } else if has_drape {
                let s = item.prefab.size().map(|v| v as i32);
                widest = widest.max(s[0]).max(s[1]);
            }
        }
        g.across = if widest > 0 { 2 * e + 2 * widest } else { 0 };
        g
    }
}

/// `stack`, a source stacked on `source`'s canyon and ruins under [`layers`], with the band
/// bound in front of it.
#[derive(Clone, Debug)]
pub struct Bounded<S> {
    source: RuinsSource,
    stack: S,
    growth0: Growth,
    growth: [Growth; CLIP_LEVELS as usize],
}

impl<S> Bounded<S> {
    /// `stack` behind the bound of `source`, whose seed and rows the stack's layers have.
    pub fn new(source: RuinsSource, stack: S) -> Self {
        let layers = shared_layers(source.seed(), &source.rows);
        Self {
            source,
            stack,
            growth0: Growth::level0(&source, &layers),
            growth: std::array::from_fn(|i| Growth::of((i + 1) as u8, &layers)),
        }
    }

    /// The stack with no bound: what [`Bounded::bound`] and [`Bounded::bound_voxels`] are
    /// tested against.
    pub fn stack(&self) -> &S {
        &self.stack
    }

    /// The one material of the inclusive voxel box `box_lo..=box_hi` at full detail (level 0),
    /// when the grown box lies wholly over or under the canyon's band.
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

    /// The one material of clip chunk `at`, when its grown box lies wholly over or under the
    /// canyon's band.
    pub fn bound(&self, at: ClipCoord) -> Option<MaterialId> {
        let cmin = at.chunk.0.map(|c| c * CHUNK_EDGE);
        let cmax = cmin.map(|c| c + CHUNK_EDGE - 1);
        self.bound_cells(at.level, cmin, cmax)
    }
}

impl<S: WorldSource> WorldSource for Bounded<S> {
    fn macro_surface(&self, xy: [i32; 2], cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        self.stack.macro_surface(xy, cell_voxels)
    }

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

/// Builds all five scatter layers of `seed` over `rows` without caching.
fn build_layers(seed: u64, rows: &Rows) -> Arc<[Layer]> {
    #[derive(Clone, Copy)]
    enum GrowJob {
        Pinyon(usize),
        Juniper(usize),
        Willow(usize),
        Sage(usize),
    }

    // Schedule heaviest grown items first so no tall pinyon becomes a tail straggler, then
    // place each result back at its canonical layer/variant slot.
    let jobs = [
        (3usize, GrowJob::Pinyon(3)),
        (2, GrowJob::Pinyon(2)),
        (1, GrowJob::Pinyon(1)),
        (0, GrowJob::Pinyon(0)),
        (7, GrowJob::Juniper(3)),
        (6, GrowJob::Juniper(2)),
        (5, GrowJob::Juniper(1)),
        (4, GrowJob::Juniper(0)),
        (11, GrowJob::Willow(3)),
        (10, GrowJob::Willow(2)),
        (9, GrowJob::Willow(1)),
        (8, GrowJob::Willow(0)),
        (14, GrowJob::Sage(2)),
        (13, GrowJob::Sage(1)),
        (12, GrowJob::Sage(0)),
    ];
    let run_job = |job: GrowJob| match job {
        GrowJob::Pinyon(v) => plants::grow_pinyon(seed, v, rows),
        GrowJob::Juniper(v) => plants::grow_juniper(seed, v, rows),
        GrowJob::Willow(v) => plants::grow_riparian_shrub(seed, v, rows),
        GrowJob::Sage(v) => plants::grow_sagebrush(seed, v, rows),
    };
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .clamp(1, 8);
    let mut grown: Vec<Option<Item>> = vec![None; jobs.len()];
    let next = AtomicUsize::new(0);
    // determinism: results independent of thread order, asserted by tests/cpu/vegetation.rs::the_vegetation_is_the_same_in_any_order
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let next = &next;
                s.spawn(move || {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(slot, job)) = jobs.get(i) else {
                            break;
                        };
                        out.push((slot, run_job(job)));
                    }
                    out
                })
            })
            .collect();
        for h in handles {
            for (slot, item) in h.join().expect("flora grow worker panicked") {
                grown[slot] = Some(item);
            }
        }
    });
    let mut grown = grown.into_iter().map(|i| i.expect("every grow job built"));

    let anchored = |p: Prefab| {
        let s = p.size().map(|v| v as i32);
        let z = plants::lowest(&p) - 1;
        (Arc::new(p), [s[0] / 2, s[1] / 2, z])
    };
    let trees: Vec<Item> = grown.by_ref().take(TREE_VARIANTS).collect();

    let mut riparian: Vec<Item> = (0..4)
        .map(|v| plants::build_reed_clump(seed, v, rows))
        .collect();
    riparian.extend(grown.by_ref().take(4));
    let riparian_mixes = vec![
        vec![3, 3, 3, 3, 0, 0, 0, 0],
        vec![2, 2, 2, 2, 3, 3, 3, 3],
        vec![0, 0, 0, 0, 3, 3, 3, 3],
    ];

    let mut scrub: Vec<Item> = (0..3).map(|v| plants::build_agave(seed, v, rows)).collect();
    scrub.extend(grown);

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
            cell_log2: RIPARIAN_CELL_LOG2,
            radius: RIPARIAN_RADIUS,
            cross: vec![(TREES, RIPARIAN_TREE_CROSS)],
            items: riparian,
            mixes: riparian_mixes,
        },
        Layer {
            cell_log2: SCRUB_CELL_LOG2,
            radius: SCRUB_RADIUS,
            cross: vec![(TREES, SCRUB_TREE_CROSS), (RIPARIAN, SCRUB_RIPARIAN_CROSS)],
            items: scrub,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: CLUMP_CELL_LOG2,
            radius: CLUMP_RADIUS,
            cross: vec![
                (TREES, CLUMP_TREE_CROSS),
                (RIPARIAN, CLUMP_RIPARIAN_CROSS),
                (SCRUB, CLUMP_SCRUB_CROSS),
            ],
            items: clumps,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: PATCH_CELL_LOG2,
            radius: PATCH_RADIUS,
            cross: vec![
                (TREES, PATCH_TREE_CROSS),
                (RIPARIAN, PATCH_RIPARIAN_CROSS),
                (SCRUB, PATCH_SCRUB_CROSS),
                (CLUMPS, PATCH_CROSS),
            ],
            items: patches,
            mixes: Vec::new(),
        },
        plants::build_shore_rocks_layer(seed, rows),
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

/// The five scatter layers of `seed` over `rows`: trees, riparian, scrub, clumps, then flowers.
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

/// Builds deterministic exclusion zones around all named shots: `(tree_clear, eye_clear)`.
fn shot_clear_zones(source: &RuinsSource, tree_reach: i32) -> (Vec<ClearZone>, Vec<ClearZone>) {
    let mut tree_zones = Vec::new();
    let mut eye_zones = Vec::new();
    let eye_r = i64::from(SHOT_EYE_CLEAR + tree_reach);
    let low_eye_r = i64::from(24);
    let fg_r = i64::from(FOREGROUND_CORRIDOR + tree_reach);
    let near_r = i64::from(NEAR_CORRIDOR + tree_reach);
    for name in SHOT_NAMES {
        let Some(shot) = source.shot(name) else {
            continue;
        };
        let eye = [shot.eye[0], shot.eye[1]];
        let target = [shot.target[0], shot.target[1]];
        tree_zones.push(ClearZone::Circle {
            center: eye,
            radius2: eye_r * eye_r,
        });
        eye_zones.push(ClearZone::Circle {
            center: eye,
            radius2: low_eye_r * low_eye_r,
        });
        match name {
            "facade" | "cliff" => {
                tree_zones.push(ClearZone::Capsule {
                    a: eye,
                    b: target,
                    radius2: fg_r * fg_r,
                });
            }
            "lake" | "canyon" => {
                let dx = i64::from(target[0] - eye[0]);
                let dy = i64::from(target[1] - eye[1]);
                let len = isqrt_u128((dx * dx + dy * dy) as u128) as i64;
                if len > 0 {
                    let step = len.min(NEAR_CORRIDOR_LEN);
                    let end = [
                        eye[0] + (dx * step / len) as i32,
                        eye[1] + (dy * step / len) as i32,
                    ];
                    tree_zones.push(ClearZone::Capsule {
                        a: eye,
                        b: end,
                        radius2: near_r * near_r,
                    });
                }
            }
            _ => {}
        }
    }
    (tree_zones, eye_zones)
}

/// Rotated base-footing columns (under all 4 z-turns) for a layer's footing items.
fn base_footprint(layer: &Layer) -> Vec<[i32; 2]> {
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

/// Where the demo's vegetation grows across all five ecological layers.
#[derive(Clone, Debug)]
pub struct RuinsSurface {
    source: RuinsSource,
    moss: Moss,
    riparian_stand: ValueNoise,
    footprints: Vec<Vec<[i32; 2]>>,
    tree_ruin_halo: i32,
    tree_clear: Vec<ClearZone>,
    eye_clear: Vec<ClearZone>,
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
                if idx == usize::from(TREES)
                    || idx == usize::from(RIPARIAN)
                    || idx == usize::from(SCRUB)
                {
                    base_footprint(l)
                } else {
                    full_footprint(l)
                }
            })
            .collect();
        let (tree_clear, eye_clear) = shot_clear_zones(&source, tree_reach);
        Self {
            source,
            moss: Moss::new(source.seed(), source.rows),
            riparian_stand: ValueNoise::new(
                source.seed() ^ RIPARIAN_STAND_SALT,
                RIPARIAN_STAND_CELL_LOG2,
            ),
            footprints,
            tree_ruin_halo: RUIN_HALO + tree_reach,
            tree_clear,
            eye_clear,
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

    /// The top voxel of column `(x, y)` that is not air, and whether that voxel is water.
    pub fn top(&self, x: i32, y: i32) -> (i32, bool) {
        let (z, wet, _) = self.top_info(x, y);
        (z, wet)
    }

    /// Whether column `xy` lies within `halo` voxels of any structure's `flat_rect()`, checking
    /// across region borders via `with_region_site`.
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

    /// The lake of column `xy`'s region when `xy` lies within `lake.radius + reach` of its centre.
    fn lake_within(&self, xy: [i32; 2], reach: i32) -> Option<canyon::Lake> {
        self.source.with_site(xy[0], xy[1], |site| {
            let lake = site.lake?;
            let dx = i64::from(xy[0] - lake.center[0]);
            let dy = i64::from(xy[1] - lake.center[1]);
            let r = i64::from(lake.radius + reach);
            (dx * dx + dy * dy <= r * r).then_some(lake)
        })
    }

    /// Whether column `xy` at height `z` sits in a `ValueNoise`-modulated riparian stand on dry
    /// lakeside ground `0..=RIPARIAN_MAX_Z` above `lake.level` within `RIPARIAN_LAKE_REACH`
    /// past `lake.radius`.
    fn riparian_height(&self, xy: [i32; 2], z: i32) -> Option<i32> {
        let lake = self.lake_within(xy, RIPARIAN_LAKE_REACH)?;
        let dz = z - lake.level;
        if !(0..=RIPARIAN_MAX_Z).contains(&dz) {
            return None;
        }
        if self.riparian_stand.sample([xy[0], xy[1], 0]) <= RIPARIAN_STAND_THRESHOLD {
            return None;
        }
        Some(dz)
    }

    /// The seat of a candidate of `layer` at column `xy`: the highest top under the layer's
    /// footprint, rejecting water, ruin roofs (for `TREES`/`RIPARIAN`/`SCRUB`), or slopes
    /// steeper than the layer's seat limit.
    pub fn seat(&self, layer: u8, xy: [i32; 2]) -> Option<i32> {
        let natural_only =
            layer == TREES || layer == RIPARIAN || layer == SCRUB || layer == SHORE_ROCKS;
        let max_seat = match layer {
            TREES => TREE_MAX_SEAT,
            RIPARIAN => RIPARIAN_MAX_SEAT,
            SCRUB => SCRUB_MAX_SEAT,
            _ => MAX_SEAT,
        };
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for d in &self.footprints[usize::from(layer)] {
            let (t, wet, on_ruin) = self.top_info(xy[0] + d[0], xy[1] + d[1]);
            if wet || (natural_only && on_ruin) {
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
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        let (t, wet, on_ruin) = self.top_info(xy[0], xy[1]);
        if wet {
            return None;
        }
        match layer {
            TREES => {
                if on_ruin
                    || !self.moss.grows([xy[0], xy[1], t])
                    || self
                        .lake_within(xy, LAKE_TREE_BUFFER)
                        .is_some_and(|l| t < l.level + LAKE_TREE_MIN_Z)
                    || self.tree_clear.iter().any(|z| z.contains(xy))
                    || self.near_ruin(xy, self.tree_ruin_halo)
                {
                    return None;
                }
            }
            RIPARIAN => {
                if on_ruin
                    || self.riparian_height(xy, t).is_none()
                    || self.eye_clear.iter().any(|z| z.contains(xy))
                    || self.near_ruin(xy, LOW_RUIN_HALO)
                {
                    return None;
                }
                let seat = self.seat(layer, xy)?;
                let lake = self.lake_within(xy, RIPARIAN_LAKE_REACH)?;
                if seat < lake.level || seat > lake.level + RIPARIAN_MAX_Z {
                    return None;
                }
                return Some((seat, DENSITY));
            }
            SCRUB => {
                let f = self.moss.field([xy[0], xy[1], t]);
                if on_ruin
                    || !(SCRUB_FIELD_MIN..=SCRUB_FIELD_MAX).contains(&f)
                    || self
                        .lake_within(xy, RIPARIAN_LAKE_REACH)
                        .is_some_and(|l| t <= l.level + RIPARIAN_REED_Z)
                    || self.eye_clear.iter().any(|z| z.contains(xy))
                    || self.near_ruin(xy, LOW_RUIN_HALO)
                {
                    return None;
                }
            }
            SHORE_ROCKS => {
                if on_ruin
                    || self.eye_clear.iter().any(|z| z.contains(xy))
                    || self.near_ruin(xy, LOW_RUIN_HALO)
                {
                    return None;
                }
                let on_lake_shore = self
                    .lake_within(xy, RIPARIAN_LAKE_REACH + 24)
                    .is_some_and(|l| (1..=RIPARIAN_MAX_Z).contains(&(t - l.level)));
                let in_fern_pocket = !on_lake_shore && self.moss.grows([xy[0], xy[1], t]);
                if !on_lake_shore && !in_fern_pocket {
                    return None;
                }
                let seat = self.seat(layer, xy)?;
                if on_lake_shore {
                    let lake = self.lake_within(xy, RIPARIAN_LAKE_REACH + 24)?;
                    if !(1..=RIPARIAN_MAX_Z).contains(&(seat - lake.level)) {
                        return None;
                    }
                }
                return Some((seat, 42_000));
            }
            _ => {
                if !self.moss.grows([xy[0], xy[1], t]) {
                    return None;
                }
            }
        }
        Some((self.seat(layer, xy)?, DENSITY))
    }

    /// Rock or sand: a fill never rests on water.
    fn is_ground(&self, m: MaterialId) -> bool {
        self.source.rows.is_rock(m) || m == self.source.rows.sand
    }

    /// Trees, riparian plants and desert scrub rotate across all 4 quarter turns about z;
    /// clumps and flower patches stay unturned.
    fn turn(&self, layer: u8, _at: [i32; 3], picked: u8) -> Option<u8> {
        if layer == TREES || layer == RIPARIAN || layer == SCRUB || layer == SHORE_ROCKS {
            Some(picked)
        } else {
            Some(0)
        }
    }

    fn mix(&self, layer: u8, xy: [i32; 2]) -> u8 {
        if layer == SHORE_ROCKS {
            let (t, _, _) = self.top_info(xy[0], xy[1]);
            let on_shore = self
                .lake_within(xy, RIPARIAN_LAKE_REACH + 24)
                .is_some_and(|l| (1..=RIPARIAN_MAX_Z).contains(&(t - l.level)));
            return u8::from(!on_shore);
        }
        if layer != RIPARIAN {
            return 0;
        }
        let (t, _, _) = self.top_info(xy[0], xy[1]);
        let Some(lake) = self.lake_within(xy, RIPARIAN_LAKE_REACH) else {
            return 0;
        };
        let dz = t - lake.level;
        if dz <= RIPARIAN_REED_Z {
            0
        } else if dz <= RIPARIAN_BLEND_Z {
            1
        } else {
            2
        }
    }
}
