//! The canyon: a heightfield of value-noise octaves, carved by a winding channel where a
//! low-frequency noise crosses zero, terraced into cliffs, with a lake at some regions' sites.
//! Every value is an integer function of the seed and the voxel coordinate, so chunks
//! generate in any order on any thread with identical bytes.
//!
//! A column's raw height is `BASE_Z + (sum A_k n_k) >> SHIFT - carve`, `n_k` the value noise
//! of the octaves in [`OCTAVES`], `carve` the channel's depth there ([`Canyon::channel`]).
//! Inside a lake's disc the raw height is pulled down to the lake's bowl (under the level
//! out to half the radius, over it beyond), and in the berm
//! ring around it raised to the lake's level, so the water is held on every side. The ground
//! is the raw height floored to a multiple of [`RISER`]: two neighbouring columns differ by 0
//! or by at least one riser, and a steep slope reads as a cliff of stacked risers.
//!
//! The lakes are sites on a lattice of [`REGION`]-voxel regions (ADR-0091's pattern for
//! non-local decisions): a region's site, its kind, centre and radius are a hash of the seed
//! and the region, and a lake's whole influence (disc and berm) lies inside its own region,
//! so a column consults its own region's site alone. A chunk lies inside one region
//! (`REGION` is a multiple of the chunk edge).

use svet_world::hash::{ValueNoise, hash3};
use svet_world::{AIR, CHUNK_EDGE, MaterialId, MaterialTable};

/// The raw surface's mean height in voxels.
pub const BASE_Z: i32 = 600;
/// The terrain octaves' cell sizes, as powers of two: 2048, 512, 128 and 32 voxels.
const OCTAVES: [u32; 4] = [11, 9, 7, 5];
/// The octaves' amplitudes before the shift.
const AMPLITUDE: [i64; 4] = [180, 80, 30, 10];
const SHIFT: u32 = 15;
/// The terrace step: the ground is a multiple of it, so every riser is at least this tall
/// (3 m).
pub const RISER: i32 = 30;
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

/// The lowest raw height any column reaches: every octave at its minimum, the channel's full
/// depth and a lake's bowl under it. The preview's grey scale starts here.
pub const Z_LOW: i32 = BASE_Z
    - (((AMPLITUDE[0] + AMPLITUDE[1] + AMPLITUDE[2] + AMPLITUDE[3]) * 32768) >> SHIFT) as i32
    - CANYON_DEPTH as i32
    - LAKE_DEPTH as i32
    - RISER;
/// The highest raw height any column reaches. The preview's grey scale ends here.
pub const Z_HIGH: i32 = BASE_Z
    + (((AMPLITUDE[0] + AMPLITUDE[1] + AMPLITUDE[2] + AMPLITUDE[3]) * 32768) >> SHIFT) as i32;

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

/// The canyon of `seed`, unbounded.
#[derive(Clone, Copy, Debug)]
pub struct Canyon {
    pub seed: u64,
}

impl Canyon {
    pub fn new(seed: u64) -> Self {
        Self { seed }
    }

    fn octaves(&self) -> [ValueNoise; 4] {
        OCTAVES.map(|k| ValueNoise::new(self.seed ^ TERRAIN_SALT, k))
    }

    /// The channel's carve at column `(x, y)` in voxels, and whether the column lies on its
    /// flat floor: the depth rises linearly from the channel's edge to [`CANYON_DEPTH`] at half
    /// its half-width and stays there.
    pub fn channel(&self, x: i32, y: i32) -> (i64, bool) {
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

    /// The raw height of column `(x, y)` before the lakes and the terracing, and whether it
    /// lies on the channel's floor.
    pub fn raw(&self, x: i32, y: i32) -> (i64, bool) {
        let n = self.octaves();
        let sum: i64 = (0..4).map(|k| AMPLITUDE[k] * n[k].sample([x, y, 0])).sum();
        let (carve, floor) = self.channel(x, y);
        (i64::from(BASE_Z) + (sum >> SHIFT) - carve, floor)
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
        let ground = terrace(raw);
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
