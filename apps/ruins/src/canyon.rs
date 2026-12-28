//! The canyon: a basin eroded once from the seed and sampled by its columns, with a lake at
//! some regions' sites. Every value is an integer function of the seed and the voxel
//! coordinate, so chunks generate in any order on any thread with identical bytes.
//!
//! A [`terrain::Basin`] of [`CARVED_CELL`]-voxel cells centred on the first lake site is eroded
//! once from the seed (ADR-0110). A column's raw height is the bilinear read at the column
//! warped by up to [`WARP`] voxels, plus two fine octaves; over the square's last sixteenth it
//! blends into the plain plateau ([`BASE_Z`] plus the octaves of [`terrain::CANYON_ROTATED`]),
//! which answers alone beyond. Inside a lake's disc the raw height is pulled down to the
//! lake's bowl (under the level out to half the radius, over it beyond), and in the berm ring
//! around it raised to the lake's level, so the water is held on every side. The ground is that
//! height; stone within [`ROCK_SKIN`] of the lowest ground its 64-voxel tile can reach takes
//! the row of its bed (the basin's per-seed [`terrain::Beds`]), deeper stone stays `stone`.
//!
//! The lakes are sites on a lattice of [`REGION`]-voxel regions (ADR-0091's pattern for
//! non-local decisions): a region's site, its kind, centre and radius are a hash of the seed
//! and the region, and a lake's whole influence (disc and berm) lies inside its own region,
//! so a column consults its own region's site alone. A chunk lies inside one region
//! (`REGION` is a multiple of the chunk edge).

use svet_world::hash::{ValueNoise, hash3};
use svet_world::{AIR, CHUNK_EDGE, MaterialId, MaterialTable};
use terrain::fbm::Octave;
use terrain::{Basin, BasinSpec, CANYON, CANYON_ROTATED, Warp, fbm2};

/// The raw surface's mean height in voxels.
pub const BASE_Z: i32 = 600;
const SHIFT: u32 = 15;
/// A lake's level is a multiple of this (3 m), and a structure's ground steps by it.
pub const RISER: i32 = 30;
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
/// Soft-slope talus scree skin depth, voxels (at most [`SAND_DEPTH`] so deep-stone bounds hold).
pub const TALUS_DEPTH: i32 = 3;
const _: () = assert!(
    TALUS_DEPTH <= SAND_DEPTH,
    "talus skin stays within SAND_DEPTH of the surface"
);
/// Regional integer stratigraphic dip along +x and +y, divided by `1 << DIP_SHIFT`
/// (2/64 east, 1/64 north: ~2 deg Colorado Plateau bedding dip).
pub const DIP_X: i64 = 2;
pub const DIP_Y: i64 = 1;
pub const DIP_SHIFT: u32 = 6;
/// Elevation above which massive hard beds favor Kaibab/Coconino cream-buff caprock.
const CAPROCK_Z: i32 = BASE_Z - 260;
/// The site hash's salt, so the sites do not repeat the terrain's noise.
const SITE_SALT: u64 = 0x5172_0000_0000_0000;
/// The terrain noise's salt.
const TERRAIN_SALT: u64 = 0x7E44_0000_0000_0000;
/// The shore noise's salt.
const SHORE_SALT: u64 = 0x5409_0000_0000_0000;

/// The basin's cell edge, voxels (2 m).
pub const CARVED_CELL: i32 = 20;
/// The basin's trunk floor under [`BASE_Z`], voxels (120 m).
pub const CARVED_DEPTH: i32 = 1200;
/// The most a column's sample moves either way, voxels.
pub const WARP: i32 = 50;
/// The warp's noise cell (256 voxels).
const WARP_CELL: u32 = 8;
/// The fine octaves over the basin, at the canyon's shift.
const FINE: [Octave; 2] = [
    Octave {
        cell_log2: 7,
        amplitude: 6,
        rotated: true,
    },
    Octave {
        cell_log2: 5,
        amplitude: 3,
        rotated: true,
    },
];
/// The fine octaves' largest excursion either way, voxels.
pub const FINE_AMP: i32 = 9;
/// A column is sand where the four cells it reads span at most this on lower benches, voxels.
const SAND_SPAN: i32 = 6;
/// Canyon-floor alluvial wash elevation ceiling and slope span: flat/gently rolling canyon
/// floors under this height take cohesive warm desert sand instead of exposing dipped beds.
const FLOOR_WASH_Z: i64 = (BASE_Z - CARVED_DEPTH + 200) as i64;
const FLOOR_WASH_SPAN: i32 = 26;
/// A dry soft-bed column below [`CAPROCK_Z`] takes a talus scree skin where its four cells
/// span at most this (recessed shale benches and debris aprons, leaving flat plateau tops bare
/// caprock).
const TALUS_SPAN: i32 = 34;
/// Horizontal margin around a 64-voxel tile in [`Canyon::rock_floor`], covering adjacent sheer
/// cliff drops across tile boundaries up to clip level 3's 8-voxel cell step.
const ROCK_TILE_PAD: i32 = 16;
/// A column's beds are not sharpened where the four cells it reads span at most
/// this (the plateau, the floors and soft shale benches), voxels.
const FLAT_SPAN: i32 = 22;
/// They are sharpened in full where the span is at least this (a hard bed's cliff wall), and in
/// proportion between.
const STEEP_SPAN: i32 = 50;
/// The stone under the surface that shows its bed's row, voxels.
pub const ROCK_SKIN: i32 = 48;
/// The rock rows a bed may show ([`Rows::rock`]).
pub const ROCK_ROWS: usize = 6;
const ROCK_RED: usize = 0;
const ROCK_ORANGE: usize = 1;
const ROCK_BUFF: usize = 2;
const ROCK_CREAM: usize = 3;
const ROCK_MAROON: usize = 4;
const ROCK_TAN: usize = 5;
/// The fine octaves' salt.
const FINE_SALT: u64 = 0xF14E_0000_0000_0000;
/// The warp's salt.
const WARP_SALT: u64 = 0x3A40_0000_0000_0000;

/// The octaves' largest excursion either way, voxels.
const RELIEF: i32 =
    (((CANYON[0].amplitude + CANYON[1].amplitude + CANYON[2].amplitude + CANYON[3].amplitude)
        * 32768)
        >> SHIFT) as i32;
/// A quarter of the 16 rim directions a lake's level is sampled along, times 1024; the rest
/// are these turned by 90, 180 and 270 degrees.
const RIM: [[i64; 2]; 4] = [[1024, 0], [946, 392], [724, 724], [392, 946]];

/// The names of the demo's rows, in the order of its material file.
pub const ROW_NAMES: [&str; 19] = [
    "stone",
    "sand",
    "moss",
    "stain",
    "foliage",
    "water",
    "rock-red",
    "rock-orange",
    "rock-buff",
    "rock-cream",
    "rock-maroon",
    "rock-tan",
    "flower",
    "bark",
    "pine",
    "reed",
    "rubble-core",
    "sapwood",
    "heartwood",
];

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
    /// The beds' rows, the [`ROCK_ROWS`] names of [`ROW_NAMES`] after `water`.
    pub rock: [MaterialId; ROCK_ROWS],
    /// The flower patches' row ([`crate::vegetation`]).
    pub flower: MaterialId,
    /// Canyon tree and shrub bark ([`crate::vegetation`]).
    pub bark: MaterialId,
    /// Pinyon pine needle foliage ([`crate::vegetation`]).
    pub pine: MaterialId,
    /// Lakeside reed/rush stalks and agave blades ([`crate::vegetation`]).
    pub reed: MaterialId,
    /// Mortar-bound sandstone rubble core inside ruin walls (Plan 0194).
    pub rubble_core: MaterialId,
    /// Pale sapwood ring inside canyon trees (Plan 0194).
    pub sapwood: MaterialId,
    /// Darker heartwood core inside canyon trees (Plan 0194).
    pub heartwood: MaterialId,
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
            rock: {
                let mut rock = [AIR; ROCK_ROWS];
                for (r, name) in rock.iter_mut().zip(&ROW_NAMES[6..6 + ROCK_ROWS]) {
                    *r = id(name)?;
                }
                rock
            },
            flower: id("flower")?,
            bark: id("bark")?,
            pine: id("pine")?,
            reed: id("reed")?,
            rubble_core: id("rubble-core")?,
            sapwood: id("sapwood")?,
            heartwood: id("heartwood")?,
        })
    }

    /// Whether `m` is rock: `stone` or a bed's row.
    pub fn is_rock(&self, m: MaterialId) -> bool {
        m == self.stone || self.rock.contains(&m)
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
/// the column is dry), whether its top [`SAND_DEPTH`] voxels are sand, and whether its top
/// [`TALUS_DEPTH`] voxels are soft-slope talus scree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub ground: i32,
    pub water: i32,
    pub sand: bool,
    pub talus: bool,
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
            } else if self.talus && z > self.ground - TALUS_DEPTH {
                rows.rock[ROCK_TAN]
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
        self.material(self.coarse_z(zl, e), rows)
    }

    /// The voxel [`Column::coarse`] reads for the cell of `e` voxels from `zl`.
    pub fn coarse_z(&self, zl: i32, e: i32) -> i32 {
        let zt = zl + e / 2 - 1;
        if zt <= self.ground && self.ground < zt + e {
            self.ground
        } else {
            zt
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

/// The thickest of `b`'s beds, voxels: the most a bed's sharpening lifts a height.
fn thickest(b: &Basin) -> i32 {
    b.beds()
        .beds()
        .iter()
        .map(|bed| bed.thickness)
        .max()
        .unwrap_or(0)
}

type LakeCacheEntry = (u64, u32, [i32; 2], Option<Lake>);

thread_local! {
    /// The last basin this thread read, by its seed and size, so a column skips the lock.
    static BASIN: std::cell::Cell<Option<(u64, u32, &'static Basin)>> =
        const { std::cell::Cell::new(None) };
    /// Direct-mapped 8x8 region lake cache (`(seed, cells, region, lake)`) so filling a wide
    /// `256 x 256` far-field water-tint grid never recomputes lake rim elevations or structure
    /// sites per chunk corner.
    static LAKE_CACHE: std::cell::RefCell<[Option<LakeCacheEntry>; 64]> =
        const { std::cell::RefCell::new([None; 64]) };
}

/// The canyon of `seed`, unbounded, on a basin of `cells` cells a side.
#[derive(Clone, Copy, Debug)]
pub struct Canyon {
    pub seed: u64,
    pub cells: u32,
}

impl Canyon {
    /// The demo's basin, 2,048 m a side.
    pub const CELLS: u32 = 1024;

    /// The canyon of `seed` on the demo's basin.
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            cells: Self::CELLS,
        }
    }

    /// The lowest and highest raw heights any column reaches: the basin's, the plain
    /// plateau's and the fine octaves', a lake's bowl under them and a bed's lift over them.
    pub fn z_range(&self) -> (i32, i32) {
        let b = self.basin();
        let (lo, hi) = b.extent();
        (
            lo.min(BASE_Z - RELIEF) - FINE_AMP - LAKE_DEPTH as i32 - RISER,
            hi.max(BASE_Z + RELIEF) + FINE_AMP + thickest(b),
        )
    }

    /// The basin the canyon samples, built on its first read and shared after.
    pub fn basin(&self) -> &'static Basin {
        if let Some((s, c, b)) = BASIN.get()
            && s == self.seed
            && c == self.cells
        {
            return b;
        }
        let b = terrain::basin::shared(&self.basin_spec(self.cells), ROCK_ROWS as u8);
        BASIN.set(Some((self.seed, self.cells, b)));
        b
    }

    /// The basin of `cells` a side centred on the first lake site's centre (or the origin).
    pub fn basin_spec(&self, cells: u32) -> BasinSpec {
        let center = (0..=16)
            .find_map(|ring: i32| {
                (-ring..=ring)
                    .flat_map(|y| (-ring..=ring).map(move |x| [x, y]))
                    .filter(|r| r[0].abs() == ring || r[1].abs() == ring)
                    .find_map(|r| self.lake_site(r))
            })
            .map_or([0, 0], |(c, _)| c);
        let half = (cells as i32 - 1) * CARVED_CELL / 2;
        BasinSpec {
            seed: self.seed,
            cells: cells as usize,
            cell: CARVED_CELL,
            origin: [center[0] - half, center[1] - half],
            base_z: BASE_Z,
            plateau: &CANYON_ROTATED,
            plateau_seed: self.seed ^ TERRAIN_SALT,
            depth: CARVED_DEPTH,
        }
    }

    /// The voxels over which a basin of `cells` blends into the plain plateau: the
    /// square's last sixteenth (128 m at the demo's size).
    fn blend(cells: u32) -> i32 {
        cells as i32 * CARVED_CELL / 16
    }

    /// The raw height at `p` on `b` and whether the column is sand or soft-slope talus: the
    /// plain plateau outside the square, the warped bilinear read plus the fine octaves inside,
    /// the two blended over [`Canyon::blend`].
    fn carved(&self, b: &Basin, p: [i32; 2]) -> (i64, bool, bool) {
        let w = b.weight(p, Self::blend(b.spec().cells as u32));
        let plain = || i64::from(b.spec().plain(p));
        if w == 0 {
            return (plain(), false, false);
        }
        let (q, _) = Warp {
            seed: self.seed ^ WARP_SALT,
            cell_log2: WARP_CELL,
            amount: WARP,
        }
        .warp2(p);
        let (h, span) = b.sample(q);
        let fine = fbm2(self.seed ^ FINE_SALT, &FINE, SHIFT, p).height >> 16;
        let base = (h >> 8) as i32;
        // Sharpened on the basin height before adding fine detail, and only where the ground
        // is steep: a hard bed held at its top over a flat plateau would read as one level
        // lid, and fine detail stays un-amplified along cliff lips.
        let t = (span - FLAT_SPAN).clamp(0, STEEP_SPAN - FLAT_SPAN);
        let sharpened = base + (b.beds().sharpen(base) - base) * t / (STEEP_SPAN - FLAT_SPAN);
        let inner = i64::from(sharpened) + fine;
        let raw = if w == 65536 {
            inner
        } else {
            (inner * w + plain() * (65536 - w)) >> 16
        };
        let sand = w == 65536
            && ((raw <= FLOOR_WASH_Z && span <= FLOOR_WASH_SPAN)
                || (raw <= FLOOR_WASH_Z + 160 && span <= SAND_SPAN));
        let talus = w == 65536
            && !sand
            && raw < i64::from(CAPROCK_Z)
            && span <= TALUS_SPAN
            && !b.beds().at(Self::dip_z(p[0], p[1], raw as i32)).hard;
        (raw, sand, talus)
    }

    /// The lowest and highest ground and surface of any column in the voxel rectangle
    /// `min..=max`: the basin's mips over the cells the rectangle's warped samples reach,
    /// widened by the fine octaves and the plain plateau where it blends, and by the lakes of
    /// the regions it meets.
    pub fn band(&self, min: [i32; 2], max: [i32; 2]) -> (i32, i32) {
        let (mut lo, mut hi) = self.dry_band(min, max);
        let (r0, r1) = (region_of(min[0], min[1]), region_of(max[0], max[1]));
        for ry in r0[1]..=r1[1] {
            for rx in r0[0]..=r1[0] {
                if let Some(l) = self.lake([rx, ry]) {
                    let reach = l.radius + BERM;
                    let meets = (0..2)
                        .all(|k| min[k] <= l.center[k] + reach && max[k] >= l.center[k] - reach);
                    if meets {
                        lo = lo.min(l.level - LAKE_DEPTH as i32);
                        hi = hi.max(l.level);
                    }
                }
            }
        }
        (lo, hi)
    }

    /// [`Canyon::band`] before the lakes.
    fn dry_band(&self, min: [i32; 2], max: [i32; 2]) -> (i32, i32) {
        let b = self.basin();
        let blend = Self::blend(b.spec().cells as u32);
        let plain = (BASE_Z - RELIEF, BASE_Z + RELIEF);
        let full = |p: [i32; 2]| b.weight(p, blend) == 65536;
        let inner = [min, max, [min[0], max[1]], [max[0], min[1]]];
        let far = (b.spec().cells as i32 - 1) * CARVED_CELL;
        let o = b.spec().origin;
        let outside = (0..2).any(|k| max[k] < o[k] || min[k] > o[k] + far);
        if outside {
            return plain;
        }
        let (blo, bhi) = b.range(min.map(|v| v - WARP), max.map(|v| v + WARP));
        // The cliffs lift a height by under its bed's thickness.
        let (mut lo, mut hi) = (blo - FINE_AMP, bhi + FINE_AMP + thickest(b));
        // The weight falls monotonically toward the edge, so the rectangle stays at full
        // weight when its corners do and the square's edge does not cross it.
        if !inner.iter().all(|&p| full(p)) {
            (lo, hi) = (lo.min(plain.0), hi.max(plain.1));
        }
        (lo, hi)
    }

    /// The lowest stone of the 64-voxel tiles over the voxel rectangle `min..=max` that shows
    /// its bed's row: [`ROCK_SKIN`] under the lowest ground (including lake bowls and sheer
    /// adjacent cliff drops) reachable within [`ROCK_TILE_PAD`] voxels of those tiles.
    pub fn rock_floor(&self, min: [i32; 2], max: [i32; 2]) -> i32 {
        let tile = |v: i32, up: bool| {
            v.div_euclid(CHUNK_EDGE) * CHUNK_EDGE + i32::from(up) * (CHUNK_EDGE - 1)
        };
        self.band(
            min.map(|v| tile(v, false) - ROCK_TILE_PAD),
            max.map(|v| tile(v, true) + ROCK_TILE_PAD),
        )
        .0 - ROCK_SKIN
    }

    /// Voxel `z` shifted by the gentle regional integer stratigraphic dip at `(x, y)`.
    #[inline]
    pub fn dip_z(x: i32, y: i32, z: i32) -> i32 {
        z + (((i64::from(x) * DIP_X + i64::from(y) * DIP_Y) >> DIP_SHIFT) as i32)
    }

    /// The stratigraphic rock row at dipped height `dip_z` inside the rock skin: Grand Canyon
    /// elevation-stratified bed mapping plus thin-bed shale/sandstone sub-lamination.
    #[inline]
    pub(crate) fn rock_at_dip_z(beds: &terrain::Beds, dip_z: i32, rows: &Rows) -> MaterialId {
        let (bed, off) = beds.at_with_offset(dip_z);
        let primary = if dip_z >= CAPROCK_Z {
            if bed.hard {
                const CAP_HARD: [usize; 6] = [
                    ROCK_CREAM,
                    ROCK_CREAM,
                    ROCK_BUFF,
                    ROCK_BUFF,
                    ROCK_CREAM,
                    ROCK_ORANGE,
                ];
                CAP_HARD[usize::from(bed.row) % 6]
            } else {
                const CAP_SOFT: [usize; 6] = [
                    ROCK_BUFF,
                    ROCK_TAN,
                    ROCK_MAROON,
                    ROCK_BUFF,
                    ROCK_TAN,
                    ROCK_RED,
                ];
                CAP_SOFT[usize::from(bed.row) % 6]
            }
        } else if bed.hard {
            const WALL_HARD: [usize; 6] = [
                ROCK_RED,
                ROCK_ORANGE,
                ROCK_BUFF,
                ROCK_RED,
                ROCK_MAROON,
                ROCK_ORANGE,
            ];
            WALL_HARD[usize::from(bed.row) % 6]
        } else {
            const WALL_SOFT: [usize; 6] = [
                ROCK_MAROON,
                ROCK_TAN,
                ROCK_MAROON,
                ROCK_RED,
                ROCK_TAN,
                ROCK_MAROON,
            ];
            WALL_SOFT[usize::from(bed.row) % 6]
        };

        // Thin-bed sub-lamination (4-8 voxel bands so clip levels stay continuous and most
        // interior bricks remain uniform): crisp 8-voxel companion stringers every 48 voxels
        // in soft shale benches, and 4-voxel bedding-plane parting seams at hard-cliff contacts
        // and mid-cliff on massive hard beds.
        let row = if !bed.hard {
            if (off % 48) < 8 {
                const SOFT_ALT: [usize; 6] = [
                    ROCK_MAROON,
                    ROCK_RED,
                    ROCK_TAN,
                    ROCK_BUFF,
                    ROCK_RED,
                    ROCK_MAROON,
                ];
                SOFT_ALT[primary]
            } else {
                primary
            }
        } else if off < 4 || (bed.thickness >= 120 && (80..84).contains(&off)) {
            const HARD_SEAM: [usize; 6] = [
                ROCK_MAROON,
                ROCK_RED,
                ROCK_TAN,
                ROCK_BUFF,
                ROCK_RED,
                ROCK_MAROON,
            ];
            HARD_SEAM[primary]
        } else {
            primary
        };
        rows.rock[row]
    }

    /// Stratigraphic rock material for a stone voxel inside the rock skin at `(x, y, z)`.
    #[inline]
    pub(crate) fn rock_in_skin(
        beds: &terrain::Beds,
        x: i32,
        y: i32,
        z: i32,
        rows: &Rows,
    ) -> MaterialId {
        Self::rock_at_dip_z(beds, Self::dip_z(x, y, z), rows)
    }

    /// The row voxel `(x, y, z)` of stone takes in a column whose [`Canyon::rock_floor`] is
    /// `floor`: deep stone below `floor` stays `stone`; inside the rock skin, applies gentle
    /// regional integer dip and thin-bed sub-lamination.
    #[inline]
    pub fn rock_at(
        &self,
        m: MaterialId,
        x: i32,
        y: i32,
        z: i32,
        floor: i32,
        rows: &Rows,
    ) -> MaterialId {
        if m != rows.stone || z < floor {
            return m;
        }
        Self::rock_in_skin(self.basin().beds(), x, y, z, rows)
    }

    /// The row voxel `z` of stone takes at `(0, 0, z)` when its [`Canyon::rock_floor`] is
    /// `floor`.
    pub fn rock(&self, m: MaterialId, z: i32, floor: i32, rows: &Rows) -> MaterialId {
        self.rock_at(m, 0, 0, z, floor, rows)
    }

    /// The raw height of column `(x, y)` before the lakes, and whether it is sand.
    pub fn raw(&self, x: i32, y: i32) -> (i64, bool) {
        let (h, sand, _) = self.carved(self.basin(), [x, y]);
        (h, sand)
    }

    /// The lake of region `r`, if its site holds one: the centre jittered at least `MARGIN`
    /// from the region's edges, the radius in [`LAKE_RADIUS`], the level the lowest raw height
    /// of 16 points on its rim, floored to a multiple of [`RISER`].
    pub fn lake(&self, r: [i32; 2]) -> Option<Lake> {
        let (center, radius) = self.lake_site(r)?;
        let rim = RIM
            .iter()
            .flat_map(|&[a, b]| [[a, b], [-b, a], [-a, -b], [b, -a]])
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

    /// The centre and radius of region `r`'s lake, if its site holds one: a hash of the seed
    /// and the region alone, so placing the basin needs no column.
    fn lake_site(&self, r: [i32; 2]) -> Option<([i32; 2], i32)> {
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
        Some((center, radius))
    }

    /// Column `(x, y)` under `lake` using a pre-fetched `basin` (avoids per-column TLS lookup).
    #[inline]
    pub(crate) fn column_in_basin(
        &self,
        basin: &Basin,
        x: i32,
        y: i32,
        lake: Option<&Lake>,
    ) -> Column {
        let (mut raw, mut sand, mut talus) = self.carved(basin, [x, y]);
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
                talus = false;
            } else if d2 < i64::from(l.radius + BERM).pow(2) {
                raw = raw.max(lv);
            }
        }
        let ground = raw as i32;
        let water = match level {
            Some(l) if ground < l => l,
            _ => ground,
        };
        Column {
            ground,
            water,
            sand,
            talus,
        }
    }

    /// Column `(x, y)` under `lake`, the lake of its region ([`Canyon::lake`]).
    pub fn column_in(&self, x: i32, y: i32, lake: Option<&Lake>) -> Column {
        self.column_in_basin(self.basin(), x, y, lake)
    }

    /// Column `(x, y)`, its region's lake looked up.
    pub fn column(&self, x: i32, y: i32) -> Column {
        self.column_in(x, y, self.lake(region_of(x, y)).as_ref())
    }

    /// Fast single-column canyon + lake evaluation for `WorldSource::macro_surface` (`ADR-0142`):
    /// checks the O(1) lake footprint hash before consulting `LAKE_CACHE`, avoiding `SITE_CACHE`
    /// thrash across 20 km toroidal skirt rings.
    pub fn macro_column(&self, x: i32, y: i32) -> Column {
        let r = region_of(x, y);
        let lake = self.lake_site(r).and_then(|(center, radius)| {
            let d2 = i64::from(x - center[0]).pow(2) + i64::from(y - center[1]).pow(2);
            let reach = i64::from(radius + BERM);
            (d2 < reach * reach).then(|| self.lake_cached(r)).flatten()
        });
        self.column_in_basin(self.basin(), x, y, lake.as_ref())
    }

    /// Shallow-turquoise (shore) to deep-teal (basin centre) water tint `[r, g, b, clarity]`
    /// at world voxel corner `(vx, vy)` under its region's `lake`, in pure integer arithmetic
    /// so adjacent chunks sharing a corner always agree bit-for-bit (ADR-0029).
    pub fn water_tint_corner_in(&self, vx: i32, vy: i32, lake: Option<&Lake>) -> [u8; 4] {
        const SHALLOW: [i64; 4] = [180, 248, 238, 255];
        const DEEP: [i64; 4] = [52, 148, 176, 152];
        let Some(lake) = lake else {
            return [255, 255, 255, 255];
        };
        let d2 = i64::from(vx - lake.center[0]).pow(2) + i64::from(vy - lake.center[1]).pow(2);
        let r2 = i64::from(lake.radius).pow(2);
        if d2 >= r2 {
            return SHALLOW.map(|v| v as u8);
        }
        let col = self.column_in(vx, vy, Some(lake));
        let col_depth = i64::from((col.water - col.ground).clamp(0, LAKE_DEPTH as i32));
        let col_t = (col_depth * 256) / LAKE_DEPTH;
        let half_r2 = (r2 / 2).max(1);
        let rad_t = ((half_r2 - d2).max(0) * 256) / half_r2;
        let t = ((col_t * 3 + rad_t) / 4).clamp(0, 256);
        std::array::from_fn(|k| ((SHALLOW[k] * (256 - t) + DEEP[k] * t + 128) >> 8) as u8)
    }

    /// [`Canyon::lake`] backed by a small thread-local direct-mapped cache across 8x8 regions.
    pub fn lake_cached(&self, r: [i32; 2]) -> Option<Lake> {
        let slot = ((r[0].rem_euclid(8)) + 8 * (r[1].rem_euclid(8))) as usize;
        if let Some(hit) = LAKE_CACHE.with(|c| {
            c.borrow()[slot].and_then(|(s, cells, reg, lake)| {
                (s == self.seed && cells == self.cells && reg == r).then_some(lake)
            })
        }) {
            return hit;
        }
        let lake = self.lake(r);
        LAKE_CACHE.with(|c| {
            c.borrow_mut()[slot] = Some((self.seed, self.cells, r, lake));
        });
        lake
    }

    /// [`Canyon::water_tint_corner_in`] at chunk-corner lattice point `(gx, gy)`
    /// (`vx = gx * CHUNK_EDGE`, `vy = gy * CHUNK_EDGE`).
    pub fn water_tint_corner(&self, gx: i32, gy: i32) -> [u8; 4] {
        let (vx, vy) = (gx * CHUNK_EDGE, gy * CHUNK_EDGE);
        self.water_tint_corner_in(vx, vy, self.lake_cached(region_of(vx, vy)).as_ref())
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
