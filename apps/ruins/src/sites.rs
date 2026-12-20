//! The sites: what each [`REGION`]-voxel region of the lattice holds, a hash of the seed and
//! the region (ADR-0091's pattern for non-local decisions). A region may hold a lake
//! ([`Canyon::lake`]) and a cluster of ruins: up to [`MAX_CANDIDATES`] structures, each a hash
//! of the seed, the region and its index, placed around a jittered cluster centre and kept
//! only when it passes the placement rules in index order:
//!
//! - its flattened rectangle ([`Structure::flat_rect`]) lies inside its region, so a column
//!   reads its own region's site alone, as the lakes do;
//! - it stands on one floor or ledge: the canyon's ground at its four corners and its centre
//!   spans at most [`MAX_STEP`] risers, and its base is the ground at its centre;
//! - it keeps [`SPACING`] voxels from every structure kept before it;
//! - by a lake: it stays out of the lake's inner half (the bowl under the level), and when its
//!   base is under the level it lies inside the lake's disc with the water over its base at
//!   most [`MAX_WADE`]; otherwise it is dry.
//!
//! A kept structure flattens the ground under its rectangle to its base, the ground at its
//! centre. Inside a lake's disc a
//! flattened column under the level fills with water to it; elsewhere it is dry.

use crate::canyon::{Canyon, Column, Lake, REGION, RISER, region_of};
use crate::ruins::{Kind, STORY, Structure};
use svet_world::hash::{SplitMix64, hash3};

/// The deepest water a ruin stands in at its base, in voxels (1 m).
pub const MAX_WADE: i32 = 10;
/// The most structures a region's cluster tries.
pub const MAX_CANDIDATES: u64 = 8;
/// A region holds a ruin cluster when its ruin hash's low byte is under this (of 256).
const RUIN_SHARE: u64 = 192;
/// The cluster's half-extent around its centre, in voxels: structures' centres fall inside.
pub const CLUSTER: i32 = 400;
/// The free voxels kept between two structures' flattened rectangles.
pub const SPACING: i32 = 16;
/// The most risers a structure's footprint spans before it is flattened.
pub const MAX_STEP: i32 = 2;
/// The ruins' salt.
const RUIN_SALT: u64 = 0x2B14_0000_0000_0000;

/// What one region holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub region: [i32; 2],
    pub lake: Option<Lake>,
    /// The kept structures, in index order.
    pub structures: Vec<Structure>,
}

impl Site {
    /// Column `(x, y)` of this site's region, flattened under its structures, using a
    /// pre-fetched `basin` to avoid per-column TLS lookups.
    #[inline]
    pub(crate) fn column_in_basin(
        &self,
        canyon: &Canyon,
        basin: &terrain::Basin,
        x: i32,
        y: i32,
    ) -> Column {
        let c = canyon.column_in_basin(basin, x, y, self.lake.as_ref());
        match self.structures.iter().find(|s| s.flattens(x, y)) {
            Some(s) => {
                let wet = self
                    .lake
                    .filter(|l| in_disc(l, x, y, l.radius) && s.base < l.level);
                Column {
                    ground: s.base,
                    water: wet.map_or(s.base, |l| l.level),
                    sand: false,
                    talus: false,
                }
            }
            None => c,
        }
    }

    /// Column `(x, y)` of this site's region, flattened under its structures.
    pub fn column(&self, canyon: &Canyon, x: i32, y: i32) -> Column {
        self.column_in_basin(canyon, canyon.basin(), x, y)
    }

    /// Whether a structure holds voxel `p`.
    pub fn ruin(&self, p: [i32; 3]) -> bool {
        self.structures.iter().any(|s| s.solid(p[0], p[1], p[2]))
    }

    /// The highest voxel's z a structure can reach over column `(x, y)`, if one flattens it.
    pub fn ruin_top(&self, x: i32, y: i32) -> Option<i32> {
        self.structures
            .iter()
            .filter(|s| s.flattens(x, y))
            .map(Structure::top)
            .max()
    }
}

/// Whether column `(x, y)` lies within `r` of `lake`'s centre.
fn in_disc(lake: &Lake, x: i32, y: i32, r: i32) -> bool {
    let d = [x - lake.center[0], y - lake.center[1]].map(i64::from);
    d[0] * d[0] + d[1] * d[1] < i64::from(r).pow(2)
}

/// Whether the rectangle `[lo, hi)` comes within `r` of `lake`'s centre.
fn rect_meets_disc(lake: &Lake, lo: [i32; 2], hi: [i32; 2], r: i32) -> bool {
    let near = [0, 1].map(|k| lake.center[k].clamp(lo[k], hi[k] - 1));
    in_disc(lake, near[0], near[1], r)
}

/// Whether the rectangle `[lo, hi)` lies inside `lake`'s disc of radius `r`.
fn rect_in_disc(lake: &Lake, lo: [i32; 2], hi: [i32; 2], r: i32) -> bool {
    [lo[0], hi[0] - 1]
        .into_iter()
        .flat_map(|x| [lo[1], hi[1] - 1].map(|y| (x, y)))
        .all(|(x, y)| in_disc(lake, x, y, r))
}

/// Candidate parameters drawn from `rng`, the footprint centred on `center`, before
/// placement: everything but the base. `seed` is the structure's own hash.
fn candidate(rng: &mut SplitMix64, seed: u64, center: [i32; 2]) -> Structure {
    let mut range = |lo: i32, hi: i32| rng.range(i64::from(lo), i64::from(hi)) as i32;
    let kind = match range(0, 7) {
        0..=4 => Kind::Block,
        5 => Kind::Tower,
        _ => Kind::Wall,
    };
    // Sizes skewed small: `lo` plus the span times the product of two uniform fractions.
    let mut skew = |lo: i32, hi: i32| {
        let span = hi - lo;
        lo + range(0, span) * range(0, span) / span.max(1)
    };
    let (size, height, wall, bay) = match kind {
        Kind::Block => {
            let size = [skew(40, 300), skew(40, 300)];
            let stories = range(1, 4);
            let bay = [20, 24, 30][range(0, 2) as usize];
            (size, stories * STORY, 3, bay)
        }
        Kind::Tower => {
            let side = range(40, 80);
            let size = [side, side + range(-4, 4)];
            (size, range(3, 6) * STORY, 3, 20)
        }
        Kind::Wall => {
            let len = skew(80, 400);
            let thick = range(3, 5);
            let size = if range(0, 1) == 0 {
                [len, thick]
            } else {
                [thick, len]
            };
            (size, range(60, 120), thick, [30, 40][range(0, 1) as usize])
        }
    };
    Structure {
        kind,
        min: [0, 1].map(|k| center[k] - size[k] / 2),
        size,
        base: 0,
        height,
        wall,
        bay,
        collapse: range(0, 255) as u32,
        seed,
    }
}

impl Canyon {
    /// The site of region `r`: its lake and its kept structures.
    pub fn site(&self, r: [i32; 2]) -> Site {
        let lake = self.lake(r);
        let mut structures: Vec<Structure> = Vec::new();
        let h = hash3(self.seed ^ RUIN_SALT, [r[0], r[1], 0]);
        if h & 0xff < RUIN_SHARE {
            let origin = r.map(|v| v * REGION);
            let mut rng = SplitMix64(h);
            rng.next_u64();
            let cluster = [0, 1].map(|k| {
                origin[k] + REGION / 2 + rng.range(-i64::from(CLUSTER), i64::from(CLUSTER)) as i32
            });
            for i in 0..MAX_CANDIDATES {
                let seed = hash3(self.seed ^ RUIN_SALT, [r[0], r[1], 1 + i as i32]);
                let mut rng = SplitMix64(seed);
                let center = [0, 1].map(|k| {
                    cluster[k] + rng.range(-i64::from(CLUSTER), i64::from(CLUSTER)) as i32
                });
                let mut s = candidate(&mut rng, seed, center);
                if let Some(base) = self.place(&s, r, lake.as_ref(), &structures) {
                    s.base = base;
                    structures.push(s);
                }
            }
        }
        Site {
            region: r,
            lake,
            structures,
        }
    }

    /// The base of `s` in region `r` beside `kept` and `lake`, or `None` when a placement rule
    /// refuses it (see the module documentation).
    fn place(
        &self,
        s: &Structure,
        r: [i32; 2],
        lake: Option<&Lake>,
        kept: &[Structure],
    ) -> Option<i32> {
        let (lo, hi) = s.flat_rect();
        if region_of(lo[0], lo[1]) != r || region_of(hi[0] - 1, hi[1] - 1) != r {
            return None;
        }
        let clear = kept.iter().all(|k| {
            let (klo, khi) = k.flat_rect();
            (0..2).any(|a| lo[a] >= khi[a] + SPACING || klo[a] >= hi[a] + SPACING)
        });
        if !clear {
            return None;
        }
        let ground = |x: i32, y: i32| self.column_in(x, y, lake).ground;
        let center = [0, 1].map(|k| s.min[k] + s.size[k] / 2);
        let base = ground(center[0], center[1]);
        let corners = [
            ground(lo[0], lo[1]),
            ground(hi[0] - 1, lo[1]),
            ground(lo[0], hi[1] - 1),
            ground(hi[0] - 1, hi[1] - 1),
            base,
        ];
        let span = corners.iter().max()? - corners.iter().min()?;
        if span > MAX_STEP * RISER {
            return None;
        }
        if let Some(l) = lake {
            if rect_meets_disc(l, lo, hi, l.radius / 2) {
                return None;
            }
            // Under the level beside the water, a structure wades: inside the disc, shallow.
            let beside = rect_meets_disc(l, lo, hi, l.radius + crate::canyon::BERM);
            let deep = l.level - base > MAX_WADE || !rect_in_disc(l, lo, hi, l.radius);
            if base < l.level && beside && deep {
                return None;
            }
        }
        Some(base)
    }
}

/// [`Site::column`] with the last region's site kept, for callers walking many columns.
#[derive(Clone, Debug)]
pub struct Sites<'a> {
    pub canyon: &'a Canyon,
    /// Whether the structures stand; off, every site keeps its lake alone.
    pub ruins: bool,
    site: Option<Site>,
}

impl<'a> Sites<'a> {
    pub fn new(canyon: &'a Canyon) -> Self {
        Self {
            canyon,
            ruins: true,
            site: None,
        }
    }

    /// The site of the region holding column `(x, y)`.
    pub fn site(&mut self, x: i32, y: i32) -> &Site {
        let r = region_of(x, y);
        if self.site.as_ref().is_none_or(|s| s.region != r) {
            let mut site = self.canyon.site(r);
            if !self.ruins {
                site.structures.clear();
            }
            self.site = Some(site);
        }
        self.site.as_ref().expect("set above")
    }

    /// Column `(x, y)`, flattened under its region's structures.
    pub fn column(&mut self, x: i32, y: i32) -> Column {
        let canyon = self.canyon;
        self.site(x, y).column(canyon, x, y)
    }

    /// The top voxel of column `(x, y)` that is not air: a structure's or the surface's.
    pub fn top(&mut self, x: i32, y: i32) -> i32 {
        let canyon = self.canyon;
        let site = self.site(x, y);
        let surface = site.column(canyon, x, y).surface();
        let ruin = site
            .ruin_top(x, y)
            .and_then(|t| (surface + 1..=t).rev().find(|&z| site.ruin([x, y, z])));
        ruin.map_or(surface, |z| z.max(surface))
    }
}
