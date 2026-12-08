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
//! [`Vegetated`] is the planted canyon with the overgrowth over it: the moss, the stain, the
//! tufts and the vines read the plants as solid, so none grows into one.

use std::cell::RefCell;
use std::sync::Arc;

use svet_world::decorate::DecoratedSource;
use svet_world::hash::mix64;
use svet_world::lod::MipRule;
use svet_world::plant::{Item, Layer, PlantedSource, Scattered};
use svet_world::prefab::build::{blob, sprinkle};
use svet_world::scatter::PlantSurface;
use svet_world::{MaterialId, Prefab};

use crate::overgrowth::{Moss, Stain, overgrown_over};
use crate::sites::Site;
use crate::{Rows, RuinsSource};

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

/// The demo world with its vegetation: the planted canyon under the overgrowth.
pub type Vegetated = DecoratedSource<Planted, Moss, Stain>;

/// `source` with its vegetation and its overgrowth, seeded by its own seed.
pub fn vegetated(source: RuinsSource) -> Vegetated {
    let (seed, rows) = (source.seed(), source.rows);
    overgrown_over(PlantedSource::new(source, planting(source)), seed, rows)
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

thread_local! {
    /// The last site this thread read, by the seed, the ruins flag and the region, so a
    /// footprint's columns build their region's site once.
    static SITE: RefCell<Option<(u64, bool, Site)>> = const { RefCell::new(None) };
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
        let region = crate::canyon::region_of(x, y);
        SITE.with_borrow_mut(|memo| {
            let fresh = memo.as_ref().is_some_and(|(s, r, site)| {
                *s == src.seed() && *r == src.ruins && site.region == region
            });
            if !fresh {
                *memo = Some((src.seed(), src.ruins, src.site(x, y)));
            }
            let site = &memo.as_ref().expect("set above").2;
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
