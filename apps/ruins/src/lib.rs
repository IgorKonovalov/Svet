//! A demo world on the engine: a seeded canyon carved by erosion, with lakes and ruins, every
//! voxel an integer function of the seed and the voxel coordinate. The engine sees a
//! [`svet_world::WorldSource`], voxels and material rows; the world's rules live here.
//!
//! [`canyon`] is the terrain and its lakes, [`ruins`] a structure's voxel rule, [`sites`] what
//! each region of the site lattice holds and the ground its structures flatten.
//! [`RuinsSource`] is the source and [`overgrowth`] its decoration rules ([`overgrown`] wraps
//! the source in them), [`vegetation`] the clumps and flower patches its scatter plants
//! ([`vegetated`] wraps the source in them and the overgrowth); [`materials`] the demo's own table (air, then its rows);
//! `preview` draws a source's height, slope and a material slice as images without a GPU;
//! [`RuinsSource::shot`] names the cameras a viewer starts at.

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

pub mod canyon;
pub mod overgrowth;
#[cfg(any(test, feature = "test-support"))]
pub mod preview;
pub mod ruins;
pub mod sites;
pub mod vegetation;

pub use canyon::{Canyon, Column, Columns, Lake, ROW_NAMES, Rows};
pub use overgrowth::{Moss, Overgrown, Stain, overgrown, overgrown_over};
pub use ruins::{Kind, MAX_HEIGHT, Structure};
pub use sites::{MAX_WADE, Site, Sites};
pub use vegetation::{Bounded, Stack, Vegetated, vegetated};

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};

use svet_assets::MaterialFile;
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, MaterialTable, WorldSource,
    decorate::Halo, layout::Brick, layout::CHUNK_BRICKS, layout::Chunk, layout::brick_of_slot,
    lod::ClipCoord, lod::ClipFill, lod::MipRule,
};

/// Material row names that sprout `2.5 cm` broadleaf canopy fringes (`ADR-0129`, `Plan 0174`).
pub const FOLIAGE_BROAD_NAMES: [&str; 1] = ["foliage"];
/// Material row names that sprout `2.5 cm` conifer needle fringes (`ADR-0129`, `Plan 0174`).
pub const FOLIAGE_NEEDLE_NAMES: [&str; 1] = ["pine"];
/// Material row names whose exposed overhang lips hang `2.5 cm` vine/moss strands (`Plan 0174`).
pub const VINE_HOST_NAMES: [&str; 8] = [
    "moss",
    "stone",
    "rock-red",
    "rock-orange",
    "rock-buff",
    "rock-cream",
    "rock-maroon",
    "rock-tan",
];

/// The demo's material file, in the `.rig` line grammar.
pub const MATERIALS: &str = include_str!("../assets/materials.txt");

/// [`MATERIALS`] parsed.
pub fn material_file() -> MaterialFile {
    MaterialFile::parse(MATERIALS).unwrap_or_else(|e| panic!("ruins materials: {e}"))
}

/// The demo's table on its own: air, then the rows of [`MATERIALS`] in its order.
pub fn materials() -> MaterialTable {
    material_file().table()
}

/// The shots a viewer starts at, by name: over a lake's shore facing its centre, over the
/// canyon's floor looking down along it, high over a lake from afar, close to a ruin's wall,
/// and below a terrace's riser looking up at its lip.
pub const SHOT_NAMES: [&str; 5] = ["lake", "canyon", "overlook", "facade", "cliff"];

/// A named camera: the eye voxel and the voxel it looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub name: &'static str,
    pub eye: [i32; 3],
    pub target: [i32; 3],
}

/// Per-worker L1 LRU cache capacity for region [`Site`]s (`4 x 4` regions = `1 km x 1 km`),
/// avoiding shard mutex traffic in inner column loops.
const SITE_CACHE_LIMIT: usize = 16;
/// Shard count for the process-wide bounded `Arc<Site>` cache (power of two).
const SITE_CACHE_SHARDS: usize = 32;
/// Per-shard capacity (`32 * 256 = 8,192` regions, covering `~23 km x 23 km` of `256 m` regions
/// without thrashing across multi-kilometre far horizons and skirts).
const SITE_CACHE_SHARD_LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SiteCacheKey {
    seed: u64,
    cells: u32,
    ruins: bool,
    region: [i32; 2],
}

fn site_shard_index(key: SiteCacheKey) -> usize {
    let mut h = key.seed
        ^ u64::from(key.cells).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (u64::from(key.ruins) << 63)
        ^ u64::from(key.region[0] as u32).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ u64::from(key.region[1] as u32).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    (h as usize) & (SITE_CACHE_SHARDS - 1)
}

struct SiteShard {
    entries: HashMap<SiteCacheKey, Arc<Site>>,
    order: VecDeque<SiteCacheKey>,
}

impl SiteShard {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&self, key: &SiteCacheKey) -> Option<Arc<Site>> {
        self.entries.get(key).map(Arc::clone)
    }

    fn insert(&mut self, key: SiteCacheKey, site: Arc<Site>) -> Arc<Site> {
        if let Some(existing) = self.entries.get(&key) {
            return Arc::clone(existing);
        }
        if self.order.len() == SITE_CACHE_SHARD_LIMIT
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        self.order.push_back(key);
        self.entries.insert(key, Arc::clone(&site));
        site
    }
}

static SHARED_SITE_CACHE: LazyLock<[Mutex<SiteShard>; SITE_CACHE_SHARDS]> =
    LazyLock::new(|| std::array::from_fn(|_| Mutex::new(SiteShard::new())));

struct SiteCache {
    key: (u64, u32, bool),
    entries: Vec<([i32; 2], Arc<Site>)>,
}

thread_local! {
    static SITE_CACHE: std::cell::RefCell<SiteCache> = const {
        std::cell::RefCell::new(SiteCache {
            key: (0, 0, false),
            entries: Vec::new(),
        })
    };
}

/// The demo world of `seed`, unbounded, writing the ids of `rows`.
#[derive(Clone, Copy, Debug)]
pub struct RuinsSource {
    pub canyon: Canyon,
    pub rows: Rows,
    /// Whether the sites' structures stand (and flatten their ground); off, the bare canyon.
    pub ruins: bool,
}

impl RuinsSource {
    pub fn new(seed: u64, rows: Rows) -> Self {
        Self {
            canyon: Canyon::new(seed),
            rows,
            ruins: true,
        }
    }

    /// Returns the shared cached [`Site`] of region `r` (checking the thread-local L1 cache
    /// first, then the process-wide sharded L2 cache, computing outside locks on a miss).
    pub(crate) fn region_site(&self, r: [i32; 2]) -> Arc<Site> {
        let key = (self.canyon.seed, self.canyon.cells, self.ruins);
        let l1 = SITE_CACHE.with_borrow_mut(|cache| {
            if cache.key != key {
                cache.key = key;
                cache.entries.clear();
                return None;
            }
            if let Some(pos) = cache.entries.iter().rposition(|(reg, _)| *reg == r) {
                let last = cache.entries.len() - 1;
                if pos != last {
                    let entry = cache.entries.remove(pos);
                    cache.entries.push(entry);
                }
                return Some(Arc::clone(&cache.entries[last].1));
            }
            None
        });
        if let Some(site) = l1 {
            return site;
        }
        let shared_key = SiteCacheKey {
            seed: self.canyon.seed,
            cells: self.canyon.cells,
            ruins: self.ruins,
            region: r,
        };
        let shard = &SHARED_SITE_CACHE[site_shard_index(shared_key)];
        let site = if let Some(hit) = shard
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&shared_key)
        {
            hit
        } else {
            let mut built = self.canyon.site(r);
            if !self.ruins {
                built.structures.clear();
            }
            let built = Arc::new(built);
            shard
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(shared_key, built)
        };
        SITE_CACHE.with_borrow_mut(|cache| {
            if cache.key != key {
                cache.key = key;
                cache.entries.clear();
            }
            if let Some(pos) = cache.entries.iter().rposition(|(reg, _)| *reg == r) {
                cache.entries.remove(pos);
            } else if cache.entries.len() == SITE_CACHE_LIMIT {
                cache.entries.remove(0);
            }
            cache.entries.push((r, Arc::clone(&site)));
        });
        site
    }

    /// Runs `f` with the cached [`Site`] of region `r` on this worker thread.
    pub(crate) fn with_region_site<R>(&self, r: [i32; 2], f: impl FnOnce(&Site) -> R) -> R {
        let key = (self.canyon.seed, self.canyon.cells, self.ruins);
        let mut f = Some(f);
        if let Some(res) = SITE_CACHE.with_borrow_mut(|cache| {
            if cache.key != key {
                cache.key = key;
                cache.entries.clear();
                return None;
            }
            if let Some(pos) = cache.entries.iter().rposition(|(reg, _)| *reg == r) {
                let last = cache.entries.len() - 1;
                if pos != last {
                    let entry = cache.entries.remove(pos);
                    cache.entries.push(entry);
                }
                return Some(f.take().expect("called once")(&cache.entries[last].1));
            }
            None
        }) {
            return res;
        }
        let site = self.region_site(r);
        f.take().expect("called once")(&site)
    }

    /// Runs `f` with the cached [`Site`] of the region holding column `(x, y)` on this worker.
    pub(crate) fn with_site<R>(&self, x: i32, y: i32, f: impl FnOnce(&Site) -> R) -> R {
        self.with_region_site(canyon::region_of(x, y), f)
    }

    /// The site of the region holding column `(x, y)`; with [`RuinsSource::ruins`] off, its
    /// lake alone.
    pub fn site(&self, x: i32, y: i32) -> Site {
        self.with_site(x, y, Site::clone)
    }

    /// A column walker over this source's sites.
    pub fn sites(&self) -> Sites<'_> {
        let mut sites = Sites::new(&self.canyon);
        sites.ruins = self.ruins;
        sites
    }

    /// The source over the demo's own table ([`materials`]).
    pub fn standalone(seed: u64) -> Self {
        let rows = Rows::from_table(&materials()).unwrap_or_else(|e| panic!("{e}"));
        Self::new(seed, rows)
    }

    pub fn seed(&self) -> u64 {
        self.canyon.seed
    }

    /// The material of voxel `p`: a structure's dressed stone or interior rubble core, else
    /// the column's.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        self.with_site(p[0], p[1], |site| {
            if let Some(m) = site
                .structures
                .iter()
                .find_map(|s| s.material(p[0], p[1], p[2], self.rows.stone, self.rows.rubble_core))
            {
                return m;
            }
            let m = site
                .column(&self.canyon, p[0], p[1])
                .material(p[2], &self.rows);
            let floor = self.canyon.rock_floor([p[0], p[1]], [p[0], p[1]]);
            self.canyon.rock_at(m, p[0], p[1], p[2], floor, &self.rows)
        })
    }

    /// The shot named `name` ([`SHOT_NAMES`]), placed by the first lake site
    /// ([`Canyon::first_lake`]), which lies on the basin's floor near its middle: `lake` 15 m
    /// past its rim and 8 m over the ground, looking at its centre; `canyon` 40 m east of the
    /// rim, 15 m over the lowest column within 60 m north or south, looking 80 m on east;
    /// `overlook` from the rim 230 m south-west of the lake and 50 m over the plateau;
    /// `facade` 15 m in front of the tallest structure of the lake's site, on the side facing
    /// the lake, 6 m over the highest top within 1 m, looking at the wall's middle; `cliff` 10 m short of the
    /// nearest riser out from the lake's rim along the four axes (a rise of at least
    /// [`canyon::RISER`] from one column to the next), 3 m over the ground, looking at its lip. `None` for another name, a seed
    /// without a lake near the origin, a lake site without a structure, or no riser within
    /// 200 m.
    pub fn shot(&self, name: &str) -> Option<Shot> {
        let name = SHOT_NAMES.into_iter().find(|&n| n == name)?;
        let lake = self.canyon.first_lake()?;
        let [cx, cy] = lake.center;
        let shot = |eye, target| Shot { name, eye, target };
        let mut sites = self.sites();
        Some(match name {
            "lake" => {
                let x = cx + lake.radius + 150;
                let z = sites.top(x, cy).max(lake.level) + 80;
                shot([x, cy, z], [cx, cy, lake.level])
            }
            "canyon" => {
                let x = cx + lake.radius + 400;
                let y = (-600..=600)
                    .step_by(10)
                    .map(|d| cy + d)
                    .min_by_key(|&y| sites.top(x, y))
                    .unwrap_or(cy);
                let far = sites.top(x + 800, y);
                shot([x, y, sites.top(x, y) + 150], [x + 800, y, far])
            }
            "facade" => {
                let site = sites.site(cx, cy).clone();
                let center = |s: &Structure| [0, 1].map(|k| s.min[k] + s.size[k] / 2);
                let near = |s: &Structure| {
                    let c = center(s);
                    i64::from(c[0] - cx).pow(2) + i64::from(c[1] - cy).pow(2)
                };
                let s = site
                    .structures
                    .iter()
                    .max_by_key(|s| (s.height, -near(s)))?;
                let c = center(s);
                let to = [cx - c[0], cy - c[1]];
                // The face toward the lake: the axis it lies farther along, then its side.
                let k = usize::from(to[1].abs() > to[0].abs());
                let face = if to[k] > 0 {
                    s.min[k] + s.size[k]
                } else {
                    s.min[k] - 1
                };
                let mut eye = c;
                eye[k] = face + 150 * to[k].signum();
                let mut target = c;
                target[k] = face;
                // Over the highest top within 1 m, so a neighbour's wall does not touch it.
                let ground = (-10..=10)
                    .flat_map(|dy| (-10..=10).map(move |dx| [dx, dy]))
                    .map(|d| sites.top(eye[0] + d[0], eye[1] + d[1]))
                    .max()
                    .unwrap_or(s.base);
                let z = ground.max(s.base) + 60;
                shot(
                    [eye[0], eye[1], z],
                    [target[0], target[1], s.base + s.height / 2],
                )
            }
            "cliff" => {
                // The nearest riser out from the rim along the four axes: the first column
                // whose next one outward is a riser higher.
                let rise = |sites: &mut Sites<'_>, d: [i32; 2]| {
                    (lake.radius..lake.radius + 2000).find(|&i| {
                        let a = [cx + d[0] * i, cy + d[1] * i];
                        sites.top(a[0] + d[0], a[1] + d[1]) - sites.top(a[0], a[1]) >= canyon::RISER
                    })
                };
                let (i, d) = [[1, 0], [-1, 0], [0, 1], [0, -1]]
                    .into_iter()
                    .filter_map(|d| rise(&mut sites, d).map(|i| (i, d)))
                    .min_by_key(|&(i, _)| i)?;
                let at = |i: i32| [cx + d[0] * i, cy + d[1] * i];
                let (eye, lip) = (at(i - 100), at(i + 1));
                shot(
                    [eye[0], eye[1], sites.top(eye[0], eye[1]) + 30],
                    [lip[0], lip[1], sites.top(lip[0], lip[1])],
                )
            }
            _ => shot(
                [cx - 800, cy - 2200, canyon::BASE_Z + 500],
                [cx, cy, lake.level],
            ),
        })
    }

    /// The sites of the regions `regions` names, each built once, for a pass over a box's
    /// columns (the far path's, the halo's); with [`RuinsSource::ruins`] off, their lakes
    /// alone.
    fn far_sites(&self, regions: impl Iterator<Item = [i32; 2]>) -> Vec<Arc<Site>> {
        let mut sites: Vec<Arc<Site>> = Vec::new();
        for r in regions {
            if sites.iter().all(|s| s.region != r) {
                sites.push(self.region_site(r));
            }
        }
        sites
    }

    /// The far path's cell columns of `e`-voxel cells from cell column `min`, `dim` of them on
    /// each axis, x fastest: each the column at its test column `c * e + e / 2 - 1` and the
    /// structure that flattens it, if any (flattened rectangles do not overlap).
    pub fn far_columns(&self, min: [i32; 2], dim: [i32; 2], e: i32) -> Vec<FarColumn> {
        let test = |c: i32| c * e + e / 2 - 1;
        let corners = [0, 1].map(|k| [test(min[k]), test(min[k] + dim[k] - 1)]);
        let r0 = canyon::region_of(corners[0][0], corners[1][0]);
        let r1 = canyon::region_of(corners[0][1], corners[1][1]);
        let sites =
            self.far_sites((r0[1]..=r1[1]).flat_map(|y| (r0[0]..=r1[0]).map(move |x| [x, y])));
        let basin = self.canyon.basin();
        let mut out = Vec::with_capacity((dim[0] * dim[1]) as usize);
        let mut floors = Floors::default();
        for cy in 0..dim[1] {
            for cx in 0..dim[0] {
                let t = [test(min[0] + cx), test(min[1] + cy)];
                let r = canyon::region_of(t[0], t[1]);
                let site = sites
                    .iter()
                    .find(|s| s.region == r)
                    .expect("every region of the box is built");
                out.push(FarColumn {
                    test: t,
                    column: site.column_in_basin(&self.canyon, basin, t[0], t[1]),
                    ruin: site
                        .structures
                        .iter()
                        .find(|s| s.flattens(t[0], t[1]))
                        .copied(),
                    rock: floors.at(&self.canyon, t),
                });
            }
        }
        out
    }

    /// The voxel columns from `(min[0], min[1])`, `size[0] x size[1]` of them, x fastest, as
    /// [`FarColumn`]s whose test column is the column itself.
    fn far_columns_at(&self, min: [i32; 3], size: [i32; 3]) -> Vec<FarColumn> {
        let r0 = canyon::region_of(min[0], min[1]);
        let r1 = canyon::region_of(min[0] + size[0] - 1, min[1] + size[1] - 1);
        let sites =
            self.far_sites((r0[1]..=r1[1]).flat_map(|y| (r0[0]..=r1[0]).map(move |x| [x, y])));
        let basin = self.canyon.basin();
        let mut out = Vec::with_capacity((size[0] * size[1]) as usize);
        let mut floors = Floors::default();
        for y in min[1]..min[1] + size[1] {
            for x in min[0]..min[0] + size[0] {
                let r = canyon::region_of(x, y);
                let site = sites
                    .iter()
                    .find(|s| s.region == r)
                    .expect("every region of the box is built");
                out.push(FarColumn {
                    test: [x, y],
                    column: site.column_in_basin(&self.canyon, basin, x, y),
                    ruin: site.structures.iter().find(|s| s.flattens(x, y)).copied(),
                    rock: floors.at(&self.canyon, [x, y]),
                });
            }
        }
        out
    }

    /// The far path's cell at cell height `cz` (cells of `e` voxels) over `col`: stone where
    /// the column's structure holds the test voxel, else [`Column::coarse`] with stratigraphic
    /// dip and sub-lamination at the test voxel.
    pub fn far_cell(&self, col: &FarColumn, cz: i32, e: i32) -> MaterialId {
        self.far_cell_with_beds(col, cz, e, self.canyon.basin().beds())
    }

    #[inline]
    fn far_cell_with_beds(
        &self,
        col: &FarColumn,
        cz: i32,
        e: i32,
        beds: &terrain::Beds,
    ) -> MaterialId {
        let zl = cz * e;
        if let Some(s) = &col.ruin
            && s.solid(col.test[0], col.test[1], zl + e / 2 - 1)
        {
            return self.rows.stone;
        }
        let z = col.column.coarse_z(zl, e);
        let m = col.column.material(z, &self.rows);
        if m == self.rows.stone && z >= col.rock {
            Canyon::rock_in_skin(beds, col.test[0], col.test[1], z, &self.rows)
        } else {
            m
        }
    }

    /// The coarse brick of 8³ cells of `e` voxels whose lowest cell height is `cz0`, its cell
    /// columns `cols` (x fastest): air when every cell's test voxel is over every column's
    /// surface and structure, stone when every cell lies under every column's top solid cell
    /// and sand, else [`RuinsSource::far_cell`] per cell.
    fn far_brick(&self, cols: &[FarColumn; 64], cz0: i32, e: i32, beds: &terrain::Beds) -> Brick {
        let (low, high) = cols.iter().fold((i32::MAX, i32::MIN), |(lo, hi), c| {
            let top = c.ruin.map_or(i32::MIN, |s| s.top());
            (lo.min(c.column.ground), hi.max(c.column.surface()).max(top))
        });
        let off = e / 2 - 1;
        if cz0 * e + off > high {
            return Brick::Uniform(AIR);
        }
        let rock = cols.iter().map(|c| c.rock).min().unwrap_or(i32::MAX);
        let top = (cz0 + BRICK_EDGE - 1) * e + off;
        if top <= low - e.max(canyon::SAND_DEPTH) && top < rock {
            return Brick::Uniform(self.rows.stone);
        }
        Brick::from_fn(|l| {
            self.far_cell_with_beds(
                &cols[(l[0] + BRICK_EDGE * l[1]) as usize],
                cz0 + l[2],
                e,
                beds,
            )
        })
    }

    /// The brick with minimum voxel `b`, the columns under it in `cols` (x fastest), the
    /// structures of `site` that reach it in `ruins`, and the chunk's precomputed rock LUT.
    fn brick(
        &self,
        b: [i32; 3],
        cols: &[Column; 64],
        site: &Site,
        ruins: &[usize],
        lut: RockLut<'_>,
    ) -> Brick {
        let top = b[2] + BRICK_EDGE - 1;
        let (low, mut high) = cols.iter().fold((i32::MAX, i32::MIN), |(lo, hi), c| {
            (lo.min(c.ground - canyon::SAND_DEPTH), hi.max(c.surface()))
        });
        for &i in ruins {
            high = high.max(site.structures[i].top());
        }
        if b[2] > high {
            return Brick::Uniform(AIR);
        }
        if top <= low {
            if top < lut.floor {
                return Brick::Uniform(self.rows.stone);
            }
            if b[2] >= lut.floor {
                // DIP_X, DIP_Y >= 0, so the brick's dipped z range is bracketed by its min/max
                // corners (at most 9 values across an 8^3 brick).
                let i0 = (Canyon::dip_z(b[0], b[1], b[2]) - lut.dip_lo) as usize;
                let i1 = (Canyon::dip_z(b[0] + BRICK_EDGE - 1, b[1] + BRICK_EDGE - 1, top)
                    - lut.dip_lo) as usize;
                let first = lut.rows[i0];
                if lut.rows[i0 + 1..=i1].iter().all(|&m| m == first) {
                    return Brick::Uniform(first);
                }
                if ruins.is_empty() {
                    // Solid subsurface brick with no ruins: read directly from the precomputed
                    // rock LUT without per-voxel ruin or column checks.
                    let xy0 = Canyon::dip_z(b[0], b[1], 0);
                    let xy1 = Canyon::dip_z(b[0] + BRICK_EDGE - 1, b[1] + BRICK_EDGE - 1, 0);
                    if xy0 == xy1 {
                        let base_i = (b[2] + xy0 - lut.dip_lo) as usize;
                        return Brick::from_fn(|l| lut.rows[base_i + l[2] as usize]);
                    }
                    let mut xys = [0usize; 64];
                    for ly in 0..BRICK_EDGE {
                        for lx in 0..BRICK_EDGE {
                            xys[(lx + BRICK_EDGE * ly) as usize] =
                                (Canyon::dip_z(b[0] + lx, b[1] + ly, b[2]) - lut.dip_lo) as usize;
                        }
                    }
                    return Brick::from_fn(|l| {
                        lut.rows[xys[(l[0] + BRICK_EDGE * l[1]) as usize] + l[2] as usize]
                    });
                }
            }
        }
        Brick::from_fn(|l| {
            let p = [b[0] + l[0], b[1] + l[1], b[2] + l[2]];
            if let Some(m) = ruins.iter().find_map(|&i| {
                site.structures[i].material(
                    p[0],
                    p[1],
                    p[2],
                    self.rows.stone,
                    self.rows.rubble_core,
                )
            }) {
                return m;
            }
            let m = cols[(l[0] + BRICK_EDGE * l[1]) as usize].material(p[2], &self.rows);
            if m == self.rows.stone && p[2] >= lut.floor {
                lut.rows[(Canyon::dip_z(p[0], p[1], p[2]) - lut.dip_lo) as usize]
            } else {
                m
            }
        })
    }
}

/// Precomputed stratigraphic rock rows over a chunk's dipped-z span.
#[derive(Clone, Copy)]
struct RockLut<'a> {
    floor: i32,
    dip_lo: i32,
    rows: &'a [MaterialId],
}

/// One cell column of the far path ([`RuinsSource::far_columns`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FarColumn {
    /// The test column: the voxel column every cell over it is sampled at.
    pub test: [i32; 2],
    /// The canyon's column there, flattened under its structure.
    pub column: Column,
    /// The structure whose flattened rectangle holds the test column.
    pub ruin: Option<Structure>,
    /// The test column's [`Canyon::rock_floor`].
    pub rock: i32,
}

/// [`Canyon::rock_floor`] by 64-voxel tile, the last tile kept: a pass over a box's columns
/// row by row asks one tile many times running.
#[derive(Default)]
struct Floors(Option<([i32; 2], i32)>);

impl Floors {
    fn at(&mut self, canyon: &Canyon, p: [i32; 2]) -> i32 {
        let tile = p.map(|v| v.div_euclid(CHUNK_EDGE));
        match self.0 {
            Some((t, f)) if t == tile => f,
            _ => {
                let f = canyon.rock_floor(p, p);
                self.0 = Some((tile, f));
                f
            }
        }
    }
}

/// Whether the cube of `edge` voxels from `min` meets structure `s`'s box: its flattened
/// rectangle from its lowest voxel to its top.
fn meets(s: &Structure, min: [i32; 3], edge: i32) -> bool {
    let (lo, hi) = s.flat_rect();
    min[0] < hi[0]
        && min[0] + edge > lo[0]
        && min[1] < hi[1]
        && min[1] + edge > lo[1]
        && min[2] + edge > s.base
        && min[2] <= s.top()
}

const _: () = assert!(BRICK_EDGE == 8, "a brick's columns are 8 x 8");

impl WorldSource for RuinsSource {
    fn macro_surface(&self, xy: [i32; 2], _cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        let col = self.canyon.macro_column(xy[0], xy[1]);
        let base_mat = col.material(col.ground, &self.rows);
        let material = if base_mat == self.rows.stone {
            Canyon::rock_in_skin(
                self.canyon.basin().beds(),
                xy[0],
                xy[1],
                col.ground,
                &self.rows,
            )
        } else {
            base_mat
        };
        let liquid = (col.water > col.ground).then_some((col.water, self.rows.water));
        Some(svet_world::MacroSurface {
            solid_z: col.ground,
            material,
            liquid,
        })
    }

    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        let [cx, cy] = chunk_xy;
        [
            self.canyon.water_tint_corner(cx, cy),
            self.canyon.water_tint_corner(cx + 1, cy),
            self.canyon.water_tint_corner(cx, cy + 1),
            self.canyon.water_tint_corner(cx + 1, cy + 1),
        ]
    }

    /// The far field's coarse path, centre-sampled: every cell is [`RuinsSource::far_cell`]
    /// at its test voxel `lo + e / 2 - 1` on each axis (lo its minimum voxel, `e` its edge).
    /// `Uniform(AIR)` with no column read when the lowest cells' test voxels are over the top
    /// of [`Canyon::z_range`] plus [`MAX_HEIGHT`] (no ground, water or structure reaches
    /// there), `Uniform(stone)` when the highest cells' lie that far under its bottom that
    /// neither the top solid cell nor the sand reaches them; else the 64 x 64 cell columns read
    /// once and each brick bounded as [`RuinsSource::far_brick`] does, the same bounds over
    /// the whole clip chunk answering one material. The rule is not read.
    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = at.cell_edge();
        let off = e / 2 - 1;
        let cmin = at.chunk.0.map(|c| c * CHUNK_EDGE);
        let z_first = cmin[2] * e + off;
        let z_last = (cmin[2] + CHUNK_EDGE - 1) * e + off;
        let deep = e.max(canyon::SAND_DEPTH);
        let test = |c: i32| c * e + off;
        let foot = (
            [test(cmin[0]), test(cmin[1])],
            [
                test(cmin[0] + CHUNK_EDGE - 1),
                test(cmin[1] + CHUNK_EDGE - 1),
            ],
        );
        let (z_low, z_high) = self.canyon.band(foot.0, foot.1);
        if z_first > z_high + MAX_HEIGHT {
            return ClipFill::Uniform(AIR);
        }
        if z_last <= z_low - deep && z_last < self.canyon.rock_floor(foot.0, foot.1) {
            return ClipFill::Uniform(self.rows.stone);
        }
        let cols = self.far_columns([cmin[0], cmin[1]], [CHUNK_EDGE; 2], e);
        let (low, high) = cols.iter().fold((i32::MAX, i32::MIN), |(lo, hi), c| {
            let top = c.ruin.map_or(i32::MIN, |s| s.top());
            (lo.min(c.column.ground), hi.max(c.column.surface()).max(top))
        });
        if z_first > high {
            return ClipFill::Uniform(AIR);
        }
        let rock = cols.iter().map(|c| c.rock).min().unwrap_or(i32::MAX);
        if z_last <= low - deep && z_last < rock {
            return ClipFill::Uniform(self.rows.stone);
        }
        let beds = self.canyon.basin().beds();
        let edge = CHUNK_EDGE as usize;
        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let o = [0, 1].map(|k| (bc[k] * BRICK_EDGE) as usize);
            let under: [FarColumn; 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(o[0] + lx) + edge * (o[1] + ly)]
            });
            out.set_brick(
                slot,
                self.far_brick(&under, cmin[2] + bc[2] * BRICK_EDGE, e, beds),
            );
        }
        ClipFill::Cells
    }

    /// Direct: the box's cell columns read once ([`RuinsSource::far_columns`]), then every
    /// cell [`RuinsSource::far_cell`], so each is [`WorldSource::coarse_chunk`]'s. `Uniform`
    /// when every cell of the box is one material.
    fn coarse_halo(&self, at: ClipCoord, _rule: MipRule, out: &mut Halo) -> ClipFill {
        let e = at.cell_edge();
        let min = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return ClipFill::Cells;
        }
        let cols = self.far_columns([min[0], min[1]], [size[0], size[1]], e);
        let beds = self.canyon.basin().beds();
        let w = size[0];
        let mut one = Some(self.far_cell_with_beds(&cols[0], min[2], e, beds));
        out.fill_with(|c| {
            let col = &cols[(c[0] - min[0] + w * (c[1] - min[1])) as usize];
            let m = self.far_cell_with_beds(col, c[2], e, beds);
            one = one.filter(|&o| o == m);
            m
        });
        match one {
            Some(m) => ClipFill::Uniform(m),
            None => ClipFill::Cells,
        }
    }

    /// Direct: the box's columns read once (each flattened under, and holding, the one
    /// structure whose flattened rectangle covers it, if any; the sites of the regions the box
    /// meets built once), then every voxel the column's material or the structure's stone, as
    /// [`WorldSource::chunk`] gives it.
    fn halo(&self, out: &mut Halo) {
        let min = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return;
        }
        let far = [min[0] + size[0] - 1, min[1] + size[1] - 1];
        let (z_low, z_high) = self.canyon.band([min[0], min[1]], far);
        let top = min[2] + size[2] - 1;
        if min[2] > z_high + MAX_HEIGHT {
            out.fill(AIR);
            return;
        }
        if top <= z_low - canyon::SAND_DEPTH && top < self.canyon.rock_floor([min[0], min[1]], far)
        {
            out.fill(self.rows.stone);
            return;
        }
        let cols = self.far_columns_at(min, size);
        let beds = self.canyon.basin().beds();
        let w = size[0];
        let rows = self.rows;
        // Precompute the stratigraphic rock row over this halo's dipped-z span so the inner
        // voxel loop avoids per-voxel modulo division.
        let dip_lo = Canyon::dip_z(min[0], min[1], min[2]);
        let dip_hi = Canyon::dip_z(far[0], far[1], top);
        let span = (dip_hi - dip_lo + 1) as usize;
        let rock_lut: Vec<MaterialId> = (0..span)
            .map(|i| Canyon::rock_at_dip_z(beds, dip_lo + i as i32, &rows))
            .collect();
        out.fill_with(|p| {
            let c = &cols[(p[0] - min[0] + w * (p[1] - min[1])) as usize];
            if let Some(m) = c
                .ruin
                .and_then(|s| s.material(p[0], p[1], p[2], rows.stone, rows.rubble_core))
            {
                return m;
            }
            let m = c.column.material(p[2], &rows);
            if m == rows.stone && p[2] >= c.rock {
                rock_lut[(Canyon::dip_z(p[0], p[1], p[2]) - dip_lo) as usize]
            } else {
                m
            }
        });
    }

    /// Direct: the column's site and ground read once, then every voxel as
    /// [`RuinsSource::material`] gives it.
    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        let [x, y] = xy;
        let floor = self.canyon.rock_floor(xy, xy);
        let beds = self.canyon.basin().beds();
        self.with_site(x, y, |site| {
            let col = site.column(&self.canyon, x, y);
            for (m, zz) in out.iter_mut().zip(z) {
                *m = if let Some(rm) = site
                    .structures
                    .iter()
                    .find_map(|s| s.material(x, y, zz, self.rows.stone, self.rows.rubble_core))
                {
                    rm
                } else {
                    let base = col.material(zz, &self.rows);
                    if base == self.rows.stone && zz >= floor {
                        Canyon::rock_in_skin(beds, x, y, zz, &self.rows)
                    } else {
                        base
                    }
                };
            }
        });
    }

    fn direct_column(&self) -> bool {
        true
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        let far = [base[0] + CHUNK_EDGE - 1, base[1] + CHUNK_EDGE - 1];
        let (z_low, z_high) = self.canyon.band([base[0], base[1]], far);
        let rock = self.canyon.rock_floor([base[0], base[1]], far);
        let top = base[2] + CHUNK_EDGE - 1;
        let fill = if base[2] > z_high + MAX_HEIGHT {
            Some(AIR)
        } else if top <= z_low - canyon::SAND_DEPTH && top < rock {
            Some(self.rows.stone)
        } else {
            None
        };
        if let Some(m) = fill {
            for slot in 0..CHUNK_BRICKS {
                out.set_brick(slot, Brick::Uniform(m));
            }
            return;
        }
        let basin = self.canyon.basin();
        let beds = basin.beds();
        // Precompute stratigraphic rock rows over this chunk's dipped-z span (<= 68 entries).
        let dip_lo = Canyon::dip_z(base[0], base[1], base[2]);
        let dip_hi = Canyon::dip_z(far[0], far[1], top);
        let span = (dip_hi - dip_lo + 1) as usize;
        let mut rock_lut = [self.rows.stone; 96];
        for (i, slot) in rock_lut[..span].iter_mut().enumerate() {
            *slot = Canyon::rock_at_dip_z(beds, dip_lo + i as i32, &self.rows);
        }
        let lut = RockLut {
            floor: rock,
            dip_lo,
            rows: &rock_lut[..span],
        };
        // A chunk lies inside one region (`canyon::REGION` is a multiple of its edge).
        self.with_site(base[0], base[1], |site| {
            let edge = CHUNK_EDGE as usize;
            let cols: Vec<Column> = (0..edge * edge)
                .map(|i| {
                    let (x, y) = (base[0] + (i % edge) as i32, base[1] + (i / edge) as i32);
                    site.column_in_basin(&self.canyon, basin, x, y)
                })
                .collect();
            let near: Vec<usize> = (0..site.structures.len())
                .filter(|&i| meets(&site.structures[i], base, CHUNK_EDGE))
                .collect();
            let mut ruins = Vec::with_capacity(near.len());
            for slot in 0..CHUNK_BRICKS {
                let bc = brick_of_slot(slot);
                let o = [0, 1].map(|k| (bc[k] * BRICK_EDGE) as usize);
                let under: [Column; 64] = std::array::from_fn(|i| {
                    let (lx, ly) = (i % 8, i / 8);
                    cols[(o[0] + lx) + edge * (o[1] + ly)]
                });
                let b = [0, 1, 2].map(|k| base[k] + bc[k] * BRICK_EDGE);
                ruins.clear();
                ruins.extend(
                    near.iter()
                        .copied()
                        .filter(|&i| meets(&site.structures[i], b, BRICK_EDGE)),
                );
                out.set_brick(slot, self.brick(b, &under, site, &ruins, lut));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan 0034 Phase 2: `RuinsSource::water_tint` agrees across every shared chunk corner
    /// (east, north, diagonal and across region boundaries), grades deeper basin centres into
    /// richer teal with lower clarity than shallow shores, is deterministic across calls and
    /// propagates identically through `ruins::vegetated`.
    #[test]
    fn ruins_water_tint_agrees_across_shared_corners_and_grades_shallow_to_deep() {
        let mut src = RuinsSource::standalone(1);
        src.canyon.cells = 256;
        let veg = vegetated(src);
        let lake = src.canyon.first_lake().expect("seed 1 has a lake");
        let lc = [
            lake.center[0].div_euclid(CHUNK_EDGE),
            lake.center[1].div_euclid(CHUNK_EDGE),
        ];

        // Shared corner agreement across a 9 x 9 chunk patch covering the lake and its shore,
        // plus a region boundary (`cx = 39` -> `cx = 40`).
        for [cx, cy] in (-4..=4)
            .flat_map(|dy| (-4..=4).map(move |dx| [lc[0] + dx, lc[1] + dy]))
            .chain([[39, 0], [39, 39], [-1, 0], [0, -1]])
        {
            let cur = src.water_tint([cx, cy]);
            assert_eq!(
                cur,
                src.water_tint([cx, cy]),
                "deterministic at ({cx}, {cy})"
            );
            assert_eq!(
                veg.water_tint([cx, cy]),
                cur,
                "vegetated forwards water_tint"
            );
            let east = src.water_tint([cx + 1, cy]);
            let north = src.water_tint([cx, cy + 1]);
            let diag = src.water_tint([cx + 1, cy + 1]);
            assert_eq!(cur[1], east[0], "east-south corner at ({cx}, {cy})");
            assert_eq!(cur[3], east[2], "east-north corner at ({cx}, {cy})");
            assert_eq!(cur[2], north[0], "north-west corner at ({cx}, {cy})");
            assert_eq!(cur[3], north[1], "north-east corner at ({cx}, {cy})");
            assert_eq!(cur[3], diag[0], "diagonal corner at ({cx}, {cy})");
        }

        // Centre corner is deeper teal (lower red/green/clarity) than a shore/rim corner.
        let center_tint = src.water_tint(lc)[0];
        let rim_cx = (lake.center[0] + lake.radius).div_euclid(CHUNK_EDGE);
        let rim_tint = src.water_tint([rim_cx, lc[1]])[1];
        assert!(
            center_tint[0] < rim_tint[0]
                && center_tint[1] < rim_tint[1]
                && center_tint[3] < rim_tint[3],
            "expected deep centre {center_tint:?} darker/lower-clarity than shore {rim_tint:?}"
        );
        // Pin deterministic lake centre corner values across runs and platforms.
        let mut again = RuinsSource::standalone(1);
        again.canyon.cells = 256;
        assert_eq!(again.water_tint(lc), src.water_tint(lc));
    }

    /// Plan 0202 Phase 1: `RuinsSource::macro_surface` returns deterministic canyon + lake
    /// columns, forwards identically through `ruins::vegetated` (`Bounded<Stack<...>>`), and
    /// does not touch `SITE_CACHE`.
    #[test]
    fn ruins_macro_surface_forwards_through_vegetated_without_site_cache_thrash() {
        let mut src = RuinsSource::standalone(1);
        src.canyon.cells = 256;
        let veg = vegetated(src);
        let lake = src.canyon.first_lake().expect("seed 1 has a lake");

        // Clear SITE_CACHE then sample across 64 distinct regions spanning +-20 km.
        SITE_CACHE.with_borrow_mut(|c| c.entries.clear());
        let lake_ms = veg
            .macro_surface(lake.center, 160)
            .expect("vegetated forwards Some(MacroSurface)");
        assert_eq!(src.macro_surface(lake.center, 160), Some(lake_ms));
        assert_eq!(
            lake_ms.liquid,
            Some((lake.level, src.rows.water)),
            "lake centre must report LIQUID water"
        );
        for ry in -4..4 {
            for rx in -4..4 {
                let p = [rx * canyon::REGION + 500, ry * canyon::REGION + 500];
                let ms = veg.macro_surface(p, 1280).expect("Some(MacroSurface)");
                assert_ne!(ms.material, AIR);
                assert_eq!(src.macro_surface(p, 1280), Some(ms));
            }
        }
        let cached = SITE_CACHE.with_borrow(|c| c.entries.len());
        assert_eq!(
            cached, 0,
            "macro_surface must not populate or thrash SITE_CACHE"
        );
    }

    #[test]
    fn shared_site_cache_reuses_sites_across_threads_and_keys() {
        let mut src = RuinsSource::standalone(42);
        src.canyon.cells = 256;
        let regions: Vec<[i32; 2]> = (-4..4).flat_map(|y| (-4..4).map(move |x| [x, y])).collect();
        // Populate 64 regions (> SITE_CACHE_LIMIT = 16) on this thread.
        let first: Vec<Arc<Site>> = regions.iter().map(|&r| src.region_site(r)).collect();

        // Another worker thread must hit the shared L2 cache (identical Arc pointers) without
        // recomputing, even after L1 eviction.
        let second = std::thread::spawn(move || {
            regions
                .iter()
                .map(|&r| src.region_site(r))
                .collect::<Vec<_>>()
        })
        .join()
        .expect("worker thread");
        for (a, b) in first.iter().zip(second.iter()) {
            assert!(
                Arc::ptr_eq(a, b),
                "expected shared Arc<Site> across threads"
            );
        }

        // Key isolation: `ruins = false` must not alias `ruins = true` and must match direct
        // `canyon.site(r)` with structures cleared.
        let mut bare = src;
        bare.ruins = false;
        let r0 = [0, 0];
        let with_ruins = src.region_site(r0);
        let without_ruins = bare.region_site(r0);
        assert!(!Arc::ptr_eq(&with_ruins, &without_ruins));
        assert!(without_ruins.structures.is_empty());
        assert_eq!(with_ruins.as_ref(), &src.canyon.site(r0));
    }
}
