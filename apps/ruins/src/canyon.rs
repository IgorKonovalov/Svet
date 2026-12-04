//! The canyon: a heightfield of noise octaves, carved by a winding channel where a
//! low-frequency noise crosses zero, terraced into cliffs, with a lake at some regions' sites.
//! Every value is an integer function of the seed and the voxel coordinate, so chunks
//! generate in any order on any thread with identical bytes.
//!
//! A column's raw height is `BASE_Z + (sum A_k n_k) >> SHIFT - carve`, `n_k` the noise of the
//! octaves in [`terrain::CANYON`], `carve` the channel's depth there ([`Canyon::channel`]).
//! [`CanyonShape`] picks the field: `Terraced` draws value noise; `Eroded` draws gradient noise
//! (its own field, its hills and channel elsewhere), every octave after the first rotated
//! ([`terrain::CANYON_ROTATED`]), and adds [`terrain::Erosion::hills`] to that base.
//! Inside a lake's disc the raw height is pulled down to the lake's bowl (under the level
//! out to half the radius, over it beyond), and in the berm
//! ring around it raised to the lake's level, so the water is held on every side. `Terraced`'s
//! ground is the raw height floored to a multiple of [`RISER`]: two neighbouring columns
//! differ by 0 or by at least one riser, and a steep slope reads as a cliff of stacked risers.
//! `Eroded`'s ground is the raw height through a repeating curve of period and rise `RISER`, a
//! flat tread then a riser [`RISER_RUN`] raw voxels wide: monotone and fixed on every multiple
//! of `RISER`, so a lake's level (a multiple) holds its water as the floor does.
//!
//! The lakes are sites on a lattice of [`REGION`]-voxel regions (ADR-0091's pattern for
//! non-local decisions): a region's site, its kind, centre and radius are a hash of the seed
//! and the region, and a lake's whole influence (disc and berm) lies inside its own region,
//! so a column consults its own region's site alone. A chunk lies inside one region
//! (`REGION` is a multiple of the chunk edge).

use std::cell::RefCell;
use std::sync::LazyLock;

use svet_world::curve::{Curve, CurveKind};
use svet_world::hash::{ValueNoise, hash3};
use svet_world::noise::GradientNoise;
use svet_world::{AIR, CHUNK_EDGE, MaterialId, MaterialTable};
use terrain::{CANYON, CANYON_ROTATED, Erosion, Height2, Pivots, fbm2, value_fbm2};

/// The raw surface's mean height in voxels.
pub const BASE_Z: i32 = 600;
const SHIFT: u32 = 15;
/// The terrace step: `Terraced`'s ground is a multiple of it, so every riser is at least this
/// tall (3 m).
pub const RISER: i32 = 30;
/// The raw height an `Eroded` riser spans of each [`RISER`]; the tread takes the rest.
pub const RISER_RUN: i32 = 6;
/// How an `Eroded` riser joins its treads.
const RISER_KIND: CurveKind = CurveKind::Linear;
/// The most pivots a thread's eroded store holds before it is cleared (about 0.3 MB).
const STORE_CAP: usize = 4096;
/// The channel noise's cell, as a power of two (2048 voxels); a second octave of a quarter of
/// its amplitude at a quarter of its cell bends it.
const CHANNEL_CELL: u32 = 11;
/// The channel is where the channel noise's magnitude is under this, in noise units.
const CHANNEL_HALF_WIDTH: i64 = 3000;
/// The channel's depth at its floor, in voxels (25 m).
pub const CANYON_DEPTH: i64 = 250;
/// The site lattice's region edge in voxels (256 m); a multiple of the chunk edge.
pub const REGION: i32 = 2560;
/// A region holds a lake when its site hash's low byte is under this (of 256).
const LAKE_SHARE: u64 = 128;
/// A lake's radius range in voxels, inclusive.
pub const LAKE_RADIUS: [i32; 2] = [200, 500];
/// The ring outside a lake's disc raised to its level, in voxels.
pub const BERM: i32 = 40;
/// The lake's bowl at its centre, under its level, in voxels.
pub const LAKE_DEPTH: i64 = 60;
/// The bowl's rise from its centre to the rim, in voxels: past [`LAKE_DEPTH`], so the bowl
/// crosses the level at half the radius and the shore beyond follows the terrain.
const LAKE_RISE: i64 = 4 * LAKE_DEPTH;
/// The shore noise's amplitude on the bowl's rise, in voxels: the shoreline wanders by
/// about a fifth of the radius either way.
const SHORE: i64 = 160;
/// A lake's centre keeps this far from its region's edges, so its disc and berm stay inside.
const MARGIN: i32 = LAKE_RADIUS[1] + BERM + 1;
/// The sand over the canyon's floor and a lake's bed, in voxels.
pub const SAND_DEPTH: i32 = 4;
/// The site hash's salt, so the sites do not repeat the terrain's noise.
const SITE_SALT: u64 = 0x5172_0000_0000_0000;
/// The terrain noise's salt.
const TERRAIN_SALT: u64 = 0x7E44_0000_0000_0000;
/// The shore noise's salt.
const SHORE_SALT: u64 = 0x5409_0000_0000_0000;
/// The channel noise's salt.
const CHANNEL_SALT: u64 = 0xCA40_0000_0000_0000;

/// The octaves' largest excursion either way, voxels.
const RELIEF: i32 = (((CANYON[0].amplitude
    + CANYON[1].amplitude
    + CANYON[2].amplitude
    + CANYON[3].amplitude)
    * 32768)
    >> SHIFT) as i32;
/// `Terraced`'s lowest raw height: every octave at its minimum, the channel's full depth and a
/// lake's bowl under it. [`Canyon::z_low`] is the shape's.
pub const Z_LOW: i32 = BASE_Z - RELIEF - CANYON_DEPTH as i32 - LAKE_DEPTH as i32 - RISER;
/// `Terraced`'s highest raw height. [`Canyon::z_high`] is the shape's.
pub const Z_HIGH: i32 = BASE_Z + RELIEF;

/// The 16 rim directions a lake's level is sampled along, times 1024.
const RIM: [[i64; 2]; 16] = [
    [1024, 0],
    [946, 392],
    [724, 724],
    [392, 946],
    [0, 1024],
    [-392, 946],
    [-724, 724],
    [-946, 392],
    [-1024, 0],
    [-946, -392],
    [-724, -724],
    [-392, -946],
    [0, -1024],
    [392, -946],
    [724, -724],
    [946, -392],
];

/// The names of the demo's rows, in the order of its material file.
pub const ROW_NAMES: [&str; 6] = ["stone", "sand", "moss", "stain", "foliage", "water"];

/// The ids of the demo's rows in a scene's table, found by name, so a scene may put its own
/// rows first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    pub stone: MaterialId,
    pub sand: MaterialId,
    pub moss: MaterialId,
    pub stain: MaterialId,
    pub foliage: MaterialId,
    pub water: MaterialId,
}

impl Rows {
    /// The rows of `table` named as [`ROW_NAMES`]; an error names the first missing.
    pub fn from_table(table: &MaterialTable) -> Result<Rows, String> {
        let id = |name: &str| {
            table
                .rows()
                .iter()
                .position(|m| m.name == name)
                .and_then(|i| MaterialId::try_from(i).ok())
                .ok_or_else(|| format!("ruins: the table has no row `{name}`"))
        };
        Ok(Rows {
            stone: id("stone")?,
            sand: id("sand")?,
            moss: id("moss")?,
            stain: id("stain")?,
            foliage: id("foliage")?,
            water: id("water")?,
        })
    }
}

/// A lake site: its centre column, its radius and its level (the top water voxel's z).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lake {
    pub center: [i32; 2],
    pub radius: i32,
    pub level: i32,
}

/// One column of the canyon: the top solid voxel's z, the top water voxel's z (`ground` when
/// the column is dry) and whether its top [`SAND_DEPTH`] voxels are sand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub ground: i32,
    pub water: i32,
    pub sand: bool,
}

impl Column {
    /// The top voxel that is not air: the water's when the column is wet.
    pub fn surface(&self) -> i32 {
        self.water.max(self.ground)
    }

    /// The canyon's material of voxel `z` of this column.
    pub fn material(&self, z: i32, rows: &Rows) -> MaterialId {
        if z <= self.ground {
            if self.sand && z > self.ground - SAND_DEPTH {
                rows.sand
            } else {
                rows.stone
            }
        } else if z <= self.water {
            rows.water
        } else {
            AIR
        }
    }

    /// The far field's coarse cell of `e` voxels on an edge whose lowest voxel is `zl`,
    /// centre-sampled at its test voxel `zt = zl + e / 2 - 1`: air over the surface, water
    /// over the ground up to the water's top, and under the ground the test voxel's material,
    /// except that the top solid cell (the ground's top voxel in `[zt, zt + e)`) takes the
    /// ground's top voxel's, so a sandy floor reads sand at every level.
    pub fn coarse(&self, zl: i32, e: i32, rows: &Rows) -> MaterialId {
        let zt = zl + e / 2 - 1;
        if zt <= self.ground && self.ground < zt + e {
            self.material(self.ground, rows)
        } else {
            self.material(zt, rows)
        }
    }
}

/// `v` floored to a multiple of [`RISER`].
pub fn terrace(v: i64) -> i32 {
    (v.div_euclid(i64::from(RISER)) * i64::from(RISER)) as i32
}

/// The region holding column `(x, y)`.
pub fn region_of(x: i32, y: i32) -> [i32; 2] {
    [x.div_euclid(REGION), y.div_euclid(REGION)]
}

const _: () = assert!(REGION % CHUNK_EDGE == 0, "a chunk lies inside one region");

/// `Eroded`'s terraces: a tread to `RISER - RISER_RUN`, then the riser to the next multiple.
static TERRACES: LazyLock<Curve> = LazyLock::new(|| {
    Curve::new(
        vec![(0, 0), (RISER - RISER_RUN, 0)],
        RISER_KIND,
        Some((RISER, RISER)),
    )
    .unwrap_or_else(|e| panic!("the canyon's terraces: {e}"))
});

/// The canyon's field and how its ground steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CanyonShape {
    /// Value-noise octaves, the ground floored to a multiple of [`RISER`].
    #[default]
    Terraced,
    /// Gradient-noise octaves eroded at `strength` (1 to 3), stepped through a curve.
    Eroded { strength: i64 },
}

impl CanyonShape {
    /// `Eroded` at the strength the fly-through's `--canyon eroded` draws.
    pub const ERODED: Self = Self::Eroded { strength: 2 };

    /// The name `--canyon` takes.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Terraced => "terraced",
            Self::Eroded { .. } => "eroded",
        }
    }
}

/// A thread's eroded pivots, for the filter of `tag` (the seed and the strength).
struct Store {
    tag: (u64, i64),
    erosion: Erosion,
    pivots: Pivots,
}

thread_local! {
    /// A column function has no walker to carry an eroder, so each thread keeps one store. A
    /// pivot is a pure function of the seed, the strength and its cell, so the store changes
    /// no result; it is replaced when the tag differs and cleared past [`STORE_CAP`].
    static STORE: RefCell<Option<Store>> = const { RefCell::new(None) };
}

/// The canyon of `seed`, unbounded.
#[derive(Clone, Copy, Debug)]
pub struct Canyon {
    pub seed: u64,
    pub shape: CanyonShape,
}

impl Canyon {
    /// The `Terraced` canyon of `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            shape: CanyonShape::Terraced,
        }
    }

    /// The erosion's widening of the raw height's range, voxels.
    fn widening(&self) -> i32 {
        match self.shape {
            CanyonShape::Terraced => 0,
            CanyonShape::Eroded { strength } => {
                (Erosion::hills(self.seed, strength).max_delta() >> 16) as i32
            }
        }
    }

    /// The lowest raw height any column of this shape reaches ([`Z_LOW`], widened by the
    /// erosion's largest change).
    pub fn z_low(&self) -> i32 {
        Z_LOW - self.widening()
    }

    /// The highest raw height any column of this shape reaches.
    pub fn z_high(&self) -> i32 {
        Z_HIGH + self.widening()
    }

    /// The channel's carve at column `(x, y)` in voxels, and whether the column lies on its
    /// flat floor: the depth rises linearly from the channel's edge to [`CANYON_DEPTH`] at half
    /// its half-width and stays there.
    pub fn channel(&self, x: i32, y: i32) -> (i64, bool) {
        if self.shape != CanyonShape::Terraced {
            let (carve, floor) = self.eroded_channel([x, y]);
            return (carve.height >> 16, floor);
        }
        let a = ValueNoise::new(self.seed ^ CHANNEL_SALT, CHANNEL_CELL);
        let b = ValueNoise::new(self.seed ^ CHANNEL_SALT ^ 1, CHANNEL_CELL - 2);
        let c = a.sample([x, y, 0]) + b.sample([x, y, 0]) / 4;
        let t = CHANNEL_HALF_WIDTH - c.abs();
        if t <= 0 {
            return (0, false);
        }
        let half = CHANNEL_HALF_WIDTH / 2;
        (CANYON_DEPTH * t.min(half) / half, t >= half)
    }

    /// [`Canyon::channel`]'s rule on two gradient-noise octaves: the carve in Q16 voxels with
    /// its gradient by the chain rule (zero outside the channel and on its floor).
    fn eroded_channel(&self, p: [i32; 2]) -> (Height2, bool) {
        let a = GradientNoise::new(self.seed ^ CHANNEL_SALT, CHANNEL_CELL).sample2(p);
        let b = GradientNoise::new(self.seed ^ CHANNEL_SALT ^ 1, CHANNEL_CELL - 2).sample2(p);
        let c = i64::from(a.value) + i64::from(b.value) / 4;
        let t = CHANNEL_HALF_WIDTH - c.abs();
        let half = CHANNEL_HALF_WIDTH / 2;
        let flat = |height| Height2 {
            height,
            grad: [0; 2],
        };
        if t <= 0 {
            return (flat(0), false);
        }
        if t >= half {
            return (flat(CANYON_DEPTH << 16), true);
        }
        // d(carve)/dp = DEPTH / half * dt/dp, and dt/dp = -sign(c) dc/dp.
        let grad = std::array::from_fn(|i| {
            -c.signum() * CANYON_DEPTH * (a.grad[i] + b.grad[i] / 4) / half
        });
        let height = (CANYON_DEPTH * t << 16) / half;
        (Height2 { height, grad }, false)
    }

    /// `Eroded`'s base at `p`: [`BASE_Z`] plus the rotated octaves less the channel's carve,
    /// Q16 voxels with its gradient, and whether `p` lies on the channel's floor.
    fn eroded_base(&self, p: [i32; 2]) -> (Height2, bool) {
        let h = fbm2(self.seed ^ TERRAIN_SALT, &CANYON_ROTATED, SHIFT, p);
        let (carve, floor) = self.eroded_channel(p);
        let base = Height2 {
            height: (i64::from(BASE_Z) << 16) + h.height - carve.height,
            grad: [0, 1].map(|i| h.grad[i] - carve.grad[i]),
        };
        (base, floor)
    }

    /// The raw height of column `(x, y)` before the lakes and the terracing, and whether it
    /// lies on the channel's floor.
    pub fn raw(&self, x: i32, y: i32) -> (i64, bool) {
        let strength = match self.shape {
            CanyonShape::Terraced => {
                let sum = value_fbm2(self.seed ^ TERRAIN_SALT, &CANYON, SHIFT, [x, y]) >> 16;
                let (carve, floor) = self.channel(x, y);
                return (i64::from(BASE_Z) + sum - carve, floor);
            }
            CanyonShape::Eroded { strength } => strength,
        };
        let (base, floor) = self.eroded_base([x, y]);
        let delta = STORE.with_borrow_mut(|store| {
            let tag = (self.seed, strength);
            if store.as_ref().is_none_or(|s| s.tag != tag) {
                *store = Some(Store {
                    tag,
                    erosion: Erosion::hills(self.seed, strength),
                    pivots: Pivots::default(),
                });
            }
            let s = store.as_mut().expect("the store was just set");
            if s.pivots.len() > STORE_CAP {
                s.pivots.clear();
            }
            // The base never reads the store, so the closure does not re-enter it.
            s.erosion
                .over_with(|q| self.eroded_base(q).0, &mut s.pivots)
                .delta([x, y])
        });
        ((base.height + delta.height) >> 16, floor)
    }

    /// The ground of raw height `raw`: floored to a multiple of [`RISER`], or through the
    /// eroded shape's terraces.
    fn ground(&self, raw: i64) -> i32 {
        match self.shape {
            CanyonShape::Terraced => terrace(raw),
            CanyonShape::Eroded { .. } => TERRACES.eval(raw as i32).0,
        }
    }

    /// The lake of region `r`, if its site holds one: the centre jittered at least `MARGIN`
    /// from the region's edges, the radius in [`LAKE_RADIUS`], the level the lowest raw height
    /// of 16 points on its rim, terraced.
    pub fn lake(&self, r: [i32; 2]) -> Option<Lake> {
        let h = hash3(self.seed ^ SITE_SALT, [r[0], r[1], 0]);
        if h & 0xff >= LAKE_SHARE {
            return None;
        }
        let span = (REGION - 2 * MARGIN) as u64;
        let jitter = |bits: u64| MARGIN + ((bits & 0xffff) % span) as i32;
        let center = [
            r[0] * REGION + jitter(h >> 8),
            r[1] * REGION + jitter(h >> 24),
        ];
        let radius =
            LAKE_RADIUS[0] + ((h >> 40) % (LAKE_RADIUS[1] - LAKE_RADIUS[0] + 1) as u64) as i32;
        let rim = RIM
            .iter()
            .map(|d| {
                let p = [0, 1].map(|k| center[k] + (d[k] * i64::from(radius) / 1024) as i32);
                self.raw(p[0], p[1]).0
            })
            .min()
            .unwrap_or(i64::from(BASE_Z));
        Some(Lake {
            center,
            radius,
            level: terrace(rim),
        })
    }

    /// Column `(x, y)` under `lake`, the lake of its region ([`Canyon::lake`]).
    pub fn column_in(&self, x: i32, y: i32, lake: Option<&Lake>) -> Column {
        let (mut raw, mut sand) = self.raw(x, y);
        let mut level = None;
        if let Some(l) = lake {
            let d2 = (0..2)
                .map(|k| i64::from([x, y][k] - l.center[k]).pow(2))
                .sum::<i64>();
            let r2 = i64::from(l.radius).pow(2);
            let lv = i64::from(l.level);
            if d2 < r2 {
                // The shore noise grows with the distance, so the centre keeps its depth.
                let shore = ValueNoise::new(self.seed ^ SHORE_SALT, 6).sample([x, y, 0]);
                let bowl = lv - LAKE_DEPTH + (LAKE_RISE + ((SHORE * shore) >> 15)) * d2 / r2;
                raw = raw.min(bowl);
                level = Some(l.level);
                sand = true;
            } else if d2 < i64::from(l.radius + BERM).pow(2) {
                raw = raw.max(lv);
            }
        }
        let ground = self.ground(raw);
        let water = match level {
            Some(l) if ground < l => l,
            _ => ground,
        };
        Column {
            ground,
            water,
            sand,
        }
    }

    /// Column `(x, y)`, its region's lake looked up.
    pub fn column(&self, x: i32, y: i32) -> Column {
        self.column_in(x, y, self.lake(region_of(x, y)).as_ref())
    }

    /// The first lake site from region `(0, 0)` outward, ring by ring (each ring's regions by
    /// `y`, then `x`), within 16 rings.
    pub fn first_lake(&self) -> Option<Lake> {
        (0..=16).find_map(|ring: i32| {
            (-ring..=ring)
                .flat_map(|y| (-ring..=ring).map(move |x| [x, y]))
                .filter(|r| r[0].abs() == ring || r[1].abs() == ring)
                .find_map(|r| self.lake(r))
        })
    }
}

/// [`Canyon::column`] with the last region's lake kept, for callers walking many columns.
#[derive(Clone, Debug)]
pub struct Columns<'a> {
    canyon: &'a Canyon,
    region: Option<([i32; 2], Option<Lake>)>,
}

impl<'a> Columns<'a> {
    pub fn new(canyon: &'a Canyon) -> Self {
        Self {
            canyon,
            region: None,
        }
    }

    pub fn column(&mut self, x: i32, y: i32) -> Column {
        let r = region_of(x, y);
        let lake = match self.region {
            Some((at, lake)) if at == r => lake,
            _ => {
                let lake = self.canyon.lake(r);
                self.region = Some((r, lake));
                lake
            }
        };
        self.canyon.column_in(x, y, lake.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_world::hash::SplitMix64;

    /// Column `(x, y)` of `canyon` read with an empty store.
    fn fresh(canyon: &Canyon, x: i32, y: i32) -> Column {
        STORE.with_borrow_mut(|s| *s = None);
        canyon.column(x, y)
    }

    #[test]
    fn the_eroded_canyon_keeps_its_band() {
        for strength in [1, 3] {
            let canyon = Canyon {
                seed: 1,
                shape: CanyonShape::Eroded { strength },
            };
            let max = Erosion::hills(1, strength).max_delta() >> 16;
            assert_eq!(max, 12 * strength);
            let (lo, hi) = (canyon.z_low(), canyon.z_high());
            let mut columns = Columns::new(&canyon);
            let mut worst = 0;
            for k in 0..256 * 256 {
                let (x, y) = (k % 256 - 128, k / 256 - 128);
                let base = canyon.eroded_base([x, y]).0.height >> 16;
                let d = (canyon.raw(x, y).0 - base).abs();
                assert!(d <= max, "strength {strength} ({x}, {y}): {d} over {max}");
                worst = worst.max(d);
                let g = columns.column(x, y).ground;
                assert!((lo..=hi).contains(&g), "({x}, {y}): {g} outside [{lo}, {hi}]");
            }
            println!("strength {strength}: |eroded - base| at most {worst} of {max}");
            assert!(2 * worst > max, "strength {strength}: {worst} of {max}");
        }
    }

    #[test]
    fn the_pivot_store_changes_no_column() {
        let one = Canyon {
            seed: 1,
            shape: CanyonShape::ERODED,
        };
        let two = Canyon { seed: 2, ..one };
        let mut rng = SplitMix64(0x0123_0004);
        let at: Vec<[i32; 2]> = (0..1024)
            .map(|_| [0; 2].map(|_| rng.range(-100_000, 100_000) as i32))
            .collect();
        STORE.with_borrow_mut(|s| *s = None);
        // Far apart, so the store fills past its cap and clears along the way.
        let (mut cleared, mut last) = (0, 0);
        let stored: Vec<Column> = at
            .iter()
            .map(|p| {
                let c = one.column(p[0], p[1]);
                let n = STORE.with_borrow(|s| s.as_ref().map_or(0, |s| s.pivots.len()));
                cleared += usize::from(n < last);
                last = n;
                c
            })
            .collect();
        assert!(cleared > 0, "the store never passed its cap");
        for (p, c) in at.iter().zip(&stored) {
            assert_eq!(*c, fresh(&one, p[0], p[1]), "{p:?}");
        }
        // Two seeds alternately on one thread: the tag keeps each seed's pivots its own.
        let alone: Vec<Column> = at[..256].iter().map(|p| fresh(&two, p[0], p[1])).collect();
        for (k, p) in at[..256].iter().enumerate() {
            assert_eq!(one.column(p[0], p[1]), stored[k], "seed 1 at {p:?}");
            assert_eq!(two.column(p[0], p[1]), alone[k], "seed 2 at {p:?}");
        }
        println!("the store cleared {cleared} times over 1,024 columns");
    }
}
