//! A demo world on the engine: a seeded tropical coral atoll, white-sand motu archipelago,
//! weathered 3D karst limestone sea-stacks, submerged reef arches and sea-caves, leaning
//! coconut palms, underwater coral outcrops, a shallow turquoise carbonate lagoon (`1–5 m`),
//! barrier-reef drop-off and `1 km` open cobalt pelagic ocean (`20–40 m`), every voxel an
//! integer function of the seed and the coordinate (`Plan 0183`).

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

pub mod bathymetry;
pub mod corals;
pub mod flora;
pub mod karst;
#[cfg(any(test, feature = "test-support"))]
pub mod preview;
pub mod shots;

pub use bathymetry::{
    Atoll, BathymetryColumn, CORAL_ROWS, MAX_MOTU_Z, MIN_BED_Z, Motu, PELAGIC_FAST_R,
    PELAGIC_MAX_Z, REEF_ROCK_THRESHOLD, ROW_NAMES, ReefPass, Rows, SAND_DEPTH, SEA_LEVEL_Z,
    Sandbar,
};
pub use karst::{Karst, KarstVoxel, MAX_KARST_Z, MIN_KARST_Z, OffshorePeak, ReefArch, SeaStack};

#[cfg(any(test, feature = "test-support"))]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use svet_assets::MaterialFile;
use svet_world::decorate::Halo;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Layer, PlantedSource, Scattered};
use svet_world::scatter::PlantSurface;
use svet_world::{AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, MaterialTable, WorldSource};

/// The tropical atoll demo's material file, in the `.rig` line grammar.
pub const MATERIALS: &str = include_str!("../assets/materials.txt");

/// Named camera shots supported by `--source beach --shot <name>`.
pub const SHOT_NAMES: [&str; 4] = ["shore", "lagoon", "reef", "overlook"];

/// Scatter layer indices in [`shared_layers`].
pub const LAYER_PALMS: u8 = 0;
pub const LAYER_SCRUB: u8 = 1;
pub const LAYER_TALL_CORALS: u8 = 2;
pub const LAYER_LOW_CORALS: u8 = 3;
pub const LAYER_SHORE: u8 = 4;

const LAYER_CACHE_LIMIT: usize = 8;

type LayersCacheEntry = ((u64, Rows), Arc<[Layer]>);
static LAYERS_CACHE: Mutex<Vec<LayersCacheEntry>> = Mutex::new(Vec::new());

/// A named camera pose on the atoll: the eye voxel and the target voxel it looks toward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub name: &'static str,
    pub eye: [i32; 3],
    pub target: [i32; 3],
}

/// [`MATERIALS`] parsed into a [`MaterialFile`].
pub fn material_file() -> MaterialFile {
    MaterialFile::parse(MATERIALS).unwrap_or_else(|e| panic!("atoll materials: {e}"))
}

/// Standalone [`MaterialTable`] holding `AIR` followed by [`ROW_NAMES`].
pub fn materials() -> MaterialTable {
    material_file().table()
}

#[cfg(any(test, feature = "test-support"))]
static CHUNK_CALLS: AtomicUsize = AtomicUsize::new(0);

/// Base pull-evaluated tropical atoll [`WorldSource`] combining integer [`Atoll`] bathymetry
/// and bounded 3D [`Karst`] sea-stacks, headlands, submerged reef arches and sea-caves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtollSource {
    pub atoll: Atoll,
    pub karst: Karst,
    pub rows: Rows,
}

impl AtollSource {
    pub fn new(seed: u64, rows: Rows) -> Self {
        let atoll = Atoll::new(seed);
        let karst = Karst::new(&atoll);
        Self { atoll, karst, rows }
    }

    /// Standalone [`AtollSource`] over [`materials()`].
    pub fn standalone(seed: u64) -> Self {
        let rows = Rows::from_table(&materials()).unwrap_or_else(|e| panic!("{e}"));
        Self::new(seed, rows)
    }

    pub const fn seed(&self) -> u64 {
        self.atoll.seed
    }

    /// Voxel material at `p` (bathymetry + 3D karst overhangs/arches/caves).
    #[inline]
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        let base = self.atoll.column(p[0], p[1]).material(p[2], &self.rows);
        self.karst.resolve(p, base, &self.rows)
    }

    /// Highest solid terrain or karst voxel `z` at `(x, y)`.
    #[inline]
    pub fn solid_top(&self, x: i32, y: i32) -> i32 {
        let bed = self.atoll.column(x, y).bed_z;
        self.karst.solid_top(x, y, bed, &self.rows)
    }

    /// Resets the test-only `WorldSource::chunk` invocation counter.
    #[cfg(any(test, feature = "test-support"))]
    pub fn reset_chunk_calls() {
        CHUNK_CALLS.store(0, Ordering::Relaxed);
    }

    /// Returns the number of `WorldSource::chunk` invocations since [`Self::reset_chunk_calls`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn chunk_calls() -> usize {
        CHUNK_CALLS.load(Ordering::Relaxed)
    }

    /// Resolves named camera shot `name` (`shore|lagoon|reef|overlook`) on this seed's atoll.
    pub fn shot(&self, name: &str) -> Option<Shot> {
        shots::resolve(self, name)
    }

    /// Conservative `(z_min, z_max_solid)` over `lo_xy..=hi_xy` including any intersecting 3D
    /// karst headlands or offshore peaks.
    #[inline]
    pub fn band(&self, lo_xy: [i32; 2], hi_xy: [i32; 2]) -> (i32, i32) {
        let (mut z_lo, mut z_hi) = self.atoll.band(lo_xy, hi_xy);
        if let Some((k_lo, k_hi)) = self.karst.z_band_xy(lo_xy, hi_xy) {
            z_lo = z_lo.min(k_lo);
            z_hi = z_hi.max(k_hi);
        }
        (z_lo, z_hi)
    }

    fn brick(&self, b: [i32; 3], cols: &[BathymetryColumn; 64], has_karst: bool) -> Brick {
        let b_z = b[2];
        let top = b_z + BRICK_EDGE - 1;
        let b_hi = [b[0] + BRICK_EDGE - 1, b[1] + BRICK_EDGE - 1, top];
        let brick_karst = has_karst && self.karst.meets_box(b, b_hi);
        let (low_bed, high_bed, high_surf) = cols
            .iter()
            .fold((i32::MAX, i32::MIN, i32::MIN), |(lo, hi_b, hi_s), c| {
                (lo.min(c.bed_z), hi_b.max(c.bed_z), hi_s.max(c.surface()))
            });
        if !brick_karst {
            if b_z > high_surf {
                return Brick::Uniform(AIR);
            }
            if top <= SEA_LEVEL_Z && b_z > high_bed {
                return Brick::Uniform(self.rows.water);
            }
            if top <= low_bed - SAND_DEPTH {
                return Brick::Uniform(self.rows.limestone);
            }
            return Brick::from_fn(|l| {
                cols[(l[0] + BRICK_EDGE * l[1]) as usize].material(b_z + l[2], &self.rows)
            });
        }
        Brick::from_fn(|l| {
            let base = cols[(l[0] + BRICK_EDGE * l[1]) as usize].material(b_z + l[2], &self.rows);
            self.karst
                .resolve([b[0] + l[0], b[1] + l[1], b_z + l[2]], base, &self.rows)
        })
    }

    fn far_columns(
        &self,
        min: [i32; 2],
        dim: [i32; 2],
        e: i32,
    ) -> Vec<(BathymetryColumn, [i32; 2])> {
        let off = e / 2 - 1;
        let mut out = Vec::with_capacity((dim[0] * dim[1]) as usize);
        for cy in 0..dim[1] {
            let vy = (min[1] + cy) * e + off;
            for cx in 0..dim[0] {
                let vx = (min[0] + cx) * e + off;
                out.push((self.atoll.column(vx, vy), [vx, vy]));
            }
        }
        out
    }

    #[inline]
    fn far_cell(&self, col: &BathymetryColumn, xy: [i32; 2], cz: i32, e: i32) -> MaterialId {
        let zl = cz * e;
        let base = col.material(col.coarse_z(zl, e), &self.rows);
        let zt = zl + e / 2 - 1;
        self.karst.resolve([xy[0], xy[1], zt], base, &self.rows)
    }

    fn far_brick(
        &self,
        cols: &[(BathymetryColumn, [i32; 2]); 64],
        cz0: i32,
        e: i32,
        has_karst: bool,
    ) -> Brick {
        let zl_first = cz0 * e;
        let zl_last = (cz0 + BRICK_EDGE - 1) * e;
        let brick_karst = if has_karst {
            let xy_lo = cols[0].1;
            let xy_hi = cols[63].1;
            self.karst.meets_box(
                [xy_lo[0], xy_lo[1], zl_first],
                [xy_hi[0], xy_hi[1], zl_last + e - 1],
            )
        } else {
            false
        };
        let (low_bed, high_bed, high_surf) = cols.iter().fold(
            (i32::MAX, i32::MIN, i32::MIN),
            |(lo, hi_b, hi_s), (c, _)| (lo.min(c.bed_z), hi_b.max(c.bed_z), hi_s.max(c.surface())),
        );
        if !brick_karst {
            if zl_first > high_surf {
                return Brick::Uniform(AIR);
            }
            if zl_last <= SEA_LEVEL_Z && zl_first > high_bed {
                return Brick::Uniform(self.rows.water);
            }
            if zl_last + e - 1 <= low_bed - SAND_DEPTH {
                return Brick::Uniform(self.rows.limestone);
            }
            return Brick::from_fn(|l| {
                let (c, _) = &cols[(l[0] + BRICK_EDGE * l[1]) as usize];
                c.material(c.coarse_z((cz0 + l[2]) * e, e), &self.rows)
            });
        }
        Brick::from_fn(|l| {
            let (c, xy) = &cols[(l[0] + BRICK_EDGE * l[1]) as usize];
            self.far_cell(c, *xy, cz0 + l[2], e)
        })
    }
}

fn surface_water_brick(water: MaterialId) -> Brick {
    Brick::from_fn(|l| if l[2] == 0 { water } else { AIR })
}

const _: () = assert!(BRICK_EDGE == 8, "a brick's columns are 8 x 8");

impl WorldSource for AtollSource {
    fn macro_surface(&self, xy: [i32; 2], _cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        let col = self.atoll.column(xy[0], xy[1]);
        let solid_z = self.karst.solid_top(xy[0], xy[1], col.bed_z, &self.rows);
        let base_mat = col.material(solid_z, &self.rows);
        let material = if solid_z > col.bed_z {
            self.karst
                .resolve([xy[0], xy[1], solid_z], base_mat, &self.rows)
        } else {
            base_mat
        };
        let liquid = (solid_z < SEA_LEVEL_Z).then_some((SEA_LEVEL_Z, self.rows.water));
        Some(svet_world::MacroSurface {
            solid_z,
            material,
            liquid,
        })
    }

    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        let [cx, cy] = chunk_xy;
        [
            self.atoll.water_tint_corner(cx, cy),
            self.atoll.water_tint_corner(cx + 1, cy),
            self.atoll.water_tint_corner(cx, cy + 1),
            self.atoll.water_tint_corner(cx + 1, cy + 1),
        ]
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = at.cell_edge();
        let off = e / 2 - 1;
        let cmin = at.chunk.0.map(|c| c * CHUNK_EDGE);
        let zl_first = cmin[2] * e;
        let zl_last = (cmin[2] + CHUNK_EDGE - 1) * e;
        let foot_lo = [cmin[0] * e + off, cmin[1] * e + off];
        let foot_hi = [
            (cmin[0] + CHUNK_EDGE - 1) * e + off,
            (cmin[1] + CHUNK_EDGE - 1) * e + off,
        ];
        let has_karst = self.karst.meets_box(
            [foot_lo[0], foot_lo[1], zl_first],
            [foot_hi[0], foot_hi[1], zl_last + e - 1],
        );
        let (z_low, z_high) = self.atoll.band(foot_lo, foot_hi);
        if !has_karst {
            if zl_first > z_high.max(SEA_LEVEL_Z) {
                return ClipFill::Uniform(AIR);
            }
            if zl_last <= SEA_LEVEL_Z && zl_first > z_high {
                return ClipFill::Uniform(self.rows.water);
            }
            if zl_last + e - 1 <= z_low - SAND_DEPTH {
                return ClipFill::Uniform(self.rows.limestone);
            }
            if cmin[2] == 0 && z_high < SEA_LEVEL_Z {
                let surf = surface_water_brick(self.rows.water);
                for slot in 0..CHUNK_BRICKS {
                    let b = if brick_of_slot(slot)[2] == 0 {
                        surf.clone()
                    } else {
                        Brick::Uniform(AIR)
                    };
                    out.set_brick(slot, b);
                }
                return ClipFill::Cells;
            }
        }

        let cols = self.far_columns([cmin[0], cmin[1]], [CHUNK_EDGE; 2], e);
        if !has_karst {
            let (low_bed, high_bed, high_surf) = cols.iter().fold(
                (i32::MAX, i32::MIN, i32::MIN),
                |(lo, hi_b, hi_s), (c, _)| {
                    (lo.min(c.bed_z), hi_b.max(c.bed_z), hi_s.max(c.surface()))
                },
            );
            if zl_first > high_surf {
                return ClipFill::Uniform(AIR);
            }
            if zl_last <= SEA_LEVEL_Z && zl_first > high_bed {
                return ClipFill::Uniform(self.rows.water);
            }
            if zl_last + e - 1 <= low_bed - SAND_DEPTH {
                return ClipFill::Uniform(self.rows.limestone);
            }
        }

        let edge = CHUNK_EDGE as usize;
        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let o = [0, 1].map(|k| (bc[k] * BRICK_EDGE) as usize);
            let under: [(BathymetryColumn, [i32; 2]); 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(o[0] + lx) + edge * (o[1] + ly)]
            });
            out.set_brick(
                slot,
                self.far_brick(&under, cmin[2] + bc[2] * BRICK_EDGE, e, has_karst),
            );
        }
        ClipFill::Cells
    }

    fn coarse_halo(&self, at: ClipCoord, _rule: MipRule, out: &mut Halo) -> ClipFill {
        let e = at.cell_edge();
        let min = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return ClipFill::Cells;
        }
        let cols = self.far_columns([min[0], min[1]], [size[0], size[1]], e);
        let w = size[0];
        let mut one = Some(self.far_cell(&cols[0].0, cols[0].1, min[2], e));
        out.fill_with(|c| {
            let (col, xy) = &cols[(c[0] - min[0] + w * (c[1] - min[1])) as usize];
            let m = self.far_cell(col, *xy, c[2], e);
            one = one.filter(|&o| o == m);
            m
        });
        match one {
            Some(m) => ClipFill::Uniform(m),
            None => ClipFill::Cells,
        }
    }

    fn halo(&self, out: &mut Halo) {
        let min = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return;
        }
        let far = [min[0] + size[0] - 1, min[1] + size[1] - 1];
        let top = min[2] + size[2] - 1;
        let has_karst = self.karst.meets_box(min, [far[0], far[1], top]);
        let (z_low, z_high) = self.atoll.band([min[0], min[1]], far);
        if !has_karst {
            if min[2] > z_high.max(SEA_LEVEL_Z) {
                out.fill(AIR);
                return;
            }
            if top <= SEA_LEVEL_Z && min[2] > z_high {
                out.fill(self.rows.water);
                return;
            }
            if top <= z_low - SAND_DEPTH {
                out.fill(self.rows.limestone);
                return;
            }
        }
        let w = size[0] as usize;
        let h = size[1] as usize;
        let mut cols = Vec::with_capacity(w * h);
        for dy in 0..size[1] {
            for dx in 0..size[0] {
                cols.push(self.atoll.column(min[0] + dx, min[1] + dy));
            }
        }
        out.fill_with(|p| {
            let col = &cols[(p[0] - min[0]) as usize + w * (p[1] - min[1]) as usize];
            let base = col.material(p[2], &self.rows);
            if has_karst {
                self.karst.resolve(p, base, &self.rows)
            } else {
                base
            }
        });
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        let col = self.atoll.column(xy[0], xy[1]);
        let has_karst = self.karst.meets_xy(xy, xy);
        for (slot, zz) in out.iter_mut().zip(z) {
            let base = col.material(zz, &self.rows);
            *slot = if has_karst {
                self.karst.resolve([xy[0], xy[1], zz], base, &self.rows)
            } else {
                base
            };
        }
    }

    fn direct_column(&self) -> bool {
        true
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        #[cfg(any(test, feature = "test-support"))]
        CHUNK_CALLS.fetch_add(1, Ordering::Relaxed);

        let base = coord.min_voxel().0;
        let far = [base[0] + CHUNK_EDGE - 1, base[1] + CHUNK_EDGE - 1];
        let top = base[2] + CHUNK_EDGE - 1;
        let has_karst = self.karst.meets_box(base, [far[0], far[1], top]);
        let (z_low, z_high) = self.atoll.band([base[0], base[1]], far);
        if !has_karst {
            let fill = if base[2] > z_high.max(SEA_LEVEL_Z) {
                Some(AIR)
            } else if top <= SEA_LEVEL_Z && base[2] > z_high {
                Some(self.rows.water)
            } else if top <= z_low - SAND_DEPTH {
                Some(self.rows.limestone)
            } else {
                None
            };
            if let Some(m) = fill {
                for slot in 0..CHUNK_BRICKS {
                    out.set_brick(slot, Brick::Uniform(m));
                }
                return;
            }
            if base[2] == 0 && z_high < SEA_LEVEL_Z {
                let surf = surface_water_brick(self.rows.water);
                for slot in 0..CHUNK_BRICKS {
                    let b = if brick_of_slot(slot)[2] == 0 {
                        surf.clone()
                    } else {
                        Brick::Uniform(AIR)
                    };
                    out.set_brick(slot, b);
                }
                return;
            }
        }

        let edge = CHUNK_EDGE as usize;
        let cols: Vec<BathymetryColumn> = (0..edge * edge)
            .map(|i| {
                self.atoll
                    .column(base[0] + (i % edge) as i32, base[1] + (i / edge) as i32)
            })
            .collect();
        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let o = [0, 1].map(|k| (bc[k] * BRICK_EDGE) as usize);
            let under: [BathymetryColumn; 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(o[0] + lx) + edge * (o[1] + ly)]
            });
            let b = [0, 1, 2].map(|k| base[k] + bc[k] * BRICK_EDGE);
            out.set_brick(slot, self.brick(b, &under, has_karst));
        }
    }
}

/// Builds and caches the four [`Layer`]s (`palms`, `scrub`, `tall_corals`, `low_corals`) shared
/// as `(Arc<Prefab>, Rot)` items for `(seed, rows)`.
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
    let palms = flora::build_coconut_palms(seed, rows);
    let scrub = flora::build_littoral_scrubs(seed, rows);
    let tall_corals = corals::build_tall_corals(seed, rows);
    let low_corals = corals::build_low_corals(seed, rows);
    let shore = flora::build_shore_boulders_and_driftwood(seed, rows);
    let built: Arc<[Layer]> = Arc::from(vec![
        Layer {
            cell_log2: 5,
            radius: 66,
            cross: Vec::new(),
            items: palms,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: 5,
            radius: 34,
            cross: vec![(LAYER_PALMS, 20)],
            items: scrub,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: 5,
            radius: 42,
            cross: Vec::new(),
            items: tall_corals,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: 4,
            radius: 24,
            cross: vec![(LAYER_TALL_CORALS, 20)],
            items: low_corals,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: 5,
            radius: 44,
            cross: vec![(LAYER_PALMS, 22), (LAYER_SCRUB, 18)],
            items: shore,
            mixes: Vec::new(),
        },
    ]);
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

/// [`PlantSurface`] placing palms and littoral scrub strictly on dry land (`z > SEA_LEVEL_Z`)
/// and staghorn, table, brain coral and reef boulders strictly submerged (`z < SEA_LEVEL_Z - 4`),
/// clear of camera shot eyes and foreground sightlines.
#[derive(Clone, Debug)]
pub struct AtollSurface {
    pub source: AtollSource,
    shot_eyes: [[i32; 2]; 4],
    shore_corridor: ([i32; 2], [i32; 2]),
    reef_corridor: ([i32; 2], [i32; 2]),
}

impl AtollSurface {
    pub fn new(source: AtollSource) -> Self {
        let shots = SHOT_NAMES.map(|n| source.shot(n).expect("all 4 shots resolve"));
        let shore = shots[0];
        let sdx = shore.target[0] - shore.eye[0];
        let sdy = shore.target[1] - shore.eye[1];
        let shore_end = [shore.eye[0] + sdx / 6, shore.eye[1] + sdy / 6];
        let reef = shots[2];
        Self {
            source,
            shot_eyes: shots.map(|s| [s.eye[0], s.eye[1]]),
            shore_corridor: ([shore.eye[0], shore.eye[1]], shore_end),
            reef_corridor: ([reef.eye[0], reef.eye[1]], [reef.target[0], reef.target[1]]),
        }
    }

    fn near_any_eye(&self, xy: [i32; 2], r: i32) -> bool {
        let r2 = i64::from(r) * i64::from(r);
        self.shot_eyes.iter().any(|e| {
            let dx = i64::from(xy[0] - e[0]);
            let dy = i64::from(xy[1] - e[1]);
            dx * dx + dy * dy <= r2
        })
    }
}

impl PlantSurface for AtollSurface {
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        let [x, y] = xy;
        let d2 = i128::from(x) * i128::from(x) + i128::from(y) * i128::from(y);
        if d2 >= i128::from(4_150) * i128::from(4_150) {
            return None;
        }
        let col = self.source.atoll.column(x, y);
        let top = self
            .source
            .karst
            .solid_top(x, y, col.bed_z, &self.source.rows);

        match layer {
            LAYER_PALMS => {
                // Dry sandy motu berms only (`z >= 5`, off steep karst cliffs & shot sightline
                // center so towering `18–28 m` palms frame `shore` from the left beach flank).
                if !(5..=46).contains(&top) || top != col.bed_z {
                    return None;
                }
                if self.near_any_eye(xy, 64) {
                    return None;
                }
                let (seg_d, _) =
                    bathymetry::segment_distance(xy, self.shore_corridor.0, self.shore_corridor.1);
                if seg_d < 56 {
                    return None;
                }
                // Keep every column of the flared basal root buttress dry (`z > SEA_LEVEL_Z + 2`)
                // and reasonably level (`<= 6` voxels slope across `+-4` voxels).
                let (mut lo, mut hi) = (top, top);
                for [ox, oy] in [[-4, 0], [4, 0], [0, -4], [0, 4]] {
                    let g = self.source.solid_top(x + ox, y + oy);
                    lo = lo.min(g);
                    hi = hi.max(g);
                }
                if lo <= SEA_LEVEL_Z + 2 || hi - lo > 6 {
                    return None;
                }
                Some((top, 62_000))
            }
            LAYER_SCRUB => {
                // Lush `1.5–3.5 m` coastal littoral scrub hedge along dry dune berms (`top >= 6`,
                // leaving the clean white-sand foreshore open, `ref-0.jpg`/`ref-4.jpg`).
                if !(6..=46).contains(&top) || top != col.bed_z || self.near_any_eye(xy, 56) {
                    return None;
                }
                let (seg_d, _) =
                    bathymetry::segment_distance(xy, self.shore_corridor.0, self.shore_corridor.1);
                if seg_d < 64 {
                    return None;
                }
                let (mut lo, mut hi) = (top, top);
                for [ox, oy] in [[-4, 0], [4, 0], [0, -4], [0, 4]] {
                    let g = self.source.solid_top(x + ox, y + oy);
                    lo = lo.min(g);
                    hi = hi.max(g);
                }
                if lo <= SEA_LEVEL_Z + 3 || hi - lo > 7 {
                    return None;
                }
                Some((top, 52_000))
            }
            LAYER_TALL_CORALS => {
                // Submerged staghorn & reef bommies: `top <= -26` so even `20`-voxel tall antlers
                // stay strictly below `SEA_LEVEL_Z - 4` (`z <= -5`), never in caves or eye paths.
                let arch_c = self.source.karst.arch.center;
                let adx = i64::from(x - arch_c[0]);
                let ady = i64::from(y - arch_c[1]);
                let near_arch = adx * adx + ady * ady <= 95 * 95;
                if !(-135..=-26).contains(&top) || (col.reef_weight < 55 && !near_arch) {
                    return None;
                }
                if self.near_any_eye(xy, 14) {
                    return None;
                }
                let (arch_d, _) =
                    bathymetry::segment_distance(xy, self.reef_corridor.0, self.reef_corridor.1);
                if arch_d < 14 {
                    return None;
                }
                // Do not plant inside a karst overhang/arch roof where antlers could pierce rock.
                if self.source.karst.meets_xy(xy, xy)
                    && (top + 1..=top + corals::MAX_TALL_CORAL_H).any(|zz| {
                        matches!(
                            self.source.karst.voxel([x, y, zz], &self.source.rows),
                            KarstVoxel::Solid(_)
                        )
                    })
                {
                    return None;
                }
                let base_w = if near_arch {
                    col.reef_weight.max(190)
                } else {
                    col.reef_weight
                };
                let density = (u16::from(base_w) * 240).max(22_000);
                Some((top, density))
            }
            LAYER_LOW_CORALS => {
                // Submerged table & brain corals / barrel sponges: `top <= -18` so `12`-voxel
                // plates and domes stay strictly at `z < SEA_LEVEL_Z - 4` (`z <= -5`).
                let arch_c = self.source.karst.arch.center;
                let adx = i64::from(x - arch_c[0]);
                let ady = i64::from(y - arch_c[1]);
                let near_arch = adx * adx + ady * ady <= 95 * 95;
                if !(-150..=-18).contains(&top) || (col.reef_weight < 35 && !near_arch) {
                    return None;
                }
                if self.near_any_eye(xy, 12) {
                    return None;
                }
                let (arch_d, _) =
                    bathymetry::segment_distance(xy, self.reef_corridor.0, self.reef_corridor.1);
                if arch_d < 10 {
                    return None;
                }
                if self.source.karst.meets_xy(xy, xy)
                    && (top + 1..=top + corals::MAX_LOW_CORAL_H).any(|zz| {
                        matches!(
                            self.source.karst.voxel([x, y, zz], &self.source.rows),
                            KarstVoxel::Solid(_)
                        )
                    })
                {
                    return None;
                }
                let base_w = if near_arch {
                    col.reef_weight.max(210)
                } else {
                    col.reef_weight
                };
                let density = (u16::from(base_w) * 250).max(24_000);
                Some((top, density))
            }
            LAYER_SHORE => {
                // Dry motu beach berm strictly above `SEA_LEVEL_Z` (`top in 4..=16`) for coastal
                // shore boulders and resting bleached driftwood logs (`0` floating or submerged).
                if !(4..=16).contains(&top) || top != col.bed_z || self.near_any_eye(xy, 54) {
                    return None;
                }
                let (seg_d, _) =
                    bathymetry::segment_distance(xy, self.shore_corridor.0, self.shore_corridor.1);
                if seg_d < 44 {
                    return None;
                }
                let (mut lo, mut hi) = (top, top);
                for [ox, oy] in [[-10, 0], [10, 0], [0, -10], [0, 10]] {
                    let g = self.source.solid_top(x + ox, y + oy);
                    lo = lo.min(g);
                    hi = hi.max(g);
                }
                if lo <= SEA_LEVEL_Z + 1 || hi - lo > 4 {
                    return None;
                }
                Some((top, 46_000))
            }
            _ => None,
        }
    }

    fn is_ground(&self, m: MaterialId) -> bool {
        m != AIR && m != self.source.rows.water
    }
}

/// Builds the [`Scattered`] planting over `source`.
pub fn planting(source: AtollSource) -> Scattered<AtollSurface> {
    let layers = shared_layers(source.seed(), &source.rows);
    Scattered::new(source.seed(), layers.to_vec(), AtollSurface::new(source))
        .expect("every cross radius names an earlier layer")
}

/// Inner [`PlantedSource`] before `O(1)` pelagic/sky/bedrock early-out bounding.
pub type InnerPlanted = PlantedSource<AtollSource, Scattered<AtollSurface>>;

/// Complete tropical atoll [`WorldSource`]: bathymetry + 3D karst + shared `(Arc<Prefab>, Rot)`
/// coconut palms, littoral scrub and submerged corals with `O(1)` pelagic ocean early-out.
#[derive(Clone, Debug)]
pub struct PlantedAtoll {
    base: AtollSource,
    planted: InnerPlanted,
    reach_xy: i32,
    reach_up: i32,
}

/// Wraps `source` in its deterministic palm, scrub and coral [`PlantedSource`].
pub fn planted(source: AtollSource) -> PlantedAtoll {
    let layers = shared_layers(source.seed(), &source.rows);
    let mut reach_xy = 0i32;
    let mut reach_up = 0i32;
    for item in layers.iter().flat_map(|l| &l.items) {
        reach_xy = reach_xy.max(item.reach() + 8);
        reach_up = reach_up.max(item.prefab.size()[2] as i32 - item.anchor[2] + 8);
    }
    PlantedAtoll {
        base: source,
        planted: PlantedSource::new(source, planting(source)),
        reach_xy,
        reach_up,
    }
}

impl PlantedAtoll {
    pub const fn base(&self) -> &AtollSource {
        &self.base
    }

    pub const fn inner(&self) -> &InnerPlanted {
        &self.planted
    }

    /// Returns `Some(material)` when the inclusive voxel box `lo..=hi` lies wholly in pelagic
    /// sky, pelagic sub-surface water, or deep subsea limestone outside all plants and karst.
    #[inline]
    pub fn bound_voxels(&self, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
        let foot_lo = [lo[0] - self.reach_xy, lo[1] - self.reach_xy];
        let foot_hi = [hi[0] + self.reach_xy, hi[1] + self.reach_xy];
        let (z_low, z_high) = self.base.band(foot_lo, foot_hi);
        let has_plants = box_within_radius(foot_lo, foot_hi, 4_150 + self.reach_xy);
        let top_cap = if has_plants {
            z_high.max(SEA_LEVEL_Z) + self.reach_up
        } else {
            z_high.max(SEA_LEVEL_Z)
        };
        if lo[2] > top_cap {
            return Some(AIR);
        }
        let has_karst = self.base.karst.meets_box(lo, hi);
        if !has_karst && !has_plants && hi[2] <= SEA_LEVEL_Z && lo[2] > z_high {
            return Some(self.base.rows.water);
        }
        if !has_karst && hi[2] <= z_low - SAND_DEPTH - 2 {
            return Some(self.base.rows.limestone);
        }
        None
    }

    #[inline]
    fn bound_clip(&self, at: ClipCoord) -> Option<MaterialId> {
        let e = at.cell_edge();
        let cmin = at.chunk.0.map(|c| c * CHUNK_EDGE);
        let vlo = [cmin[0] * e, cmin[1] * e, cmin[2] * e];
        let vhi = [
            (cmin[0] + CHUNK_EDGE) * e - 1,
            (cmin[1] + CHUNK_EDGE) * e - 1,
            (cmin[2] + CHUNK_EDGE) * e - 1,
        ];
        // Note: at `cmin[2] == -1`, `vhi[2] == -1 <= SEA_LEVEL_Z (0)` and `zl_last == -e <= 0`,
        // so pelagic water clip chunks below `cmin[2] == 0` early-out identically to `AtollSource`.
        self.bound_voxels(vlo, vhi)
    }
}

fn box_within_radius(lo: [i32; 2], hi: [i32; 2], r: i32) -> bool {
    let near = |a: i32, b: i32| -> i128 {
        if a <= 0 && b >= 0 {
            0
        } else {
            i128::from(a.unsigned_abs().min(b.unsigned_abs()))
        }
    };
    let dx = near(lo[0], hi[0]);
    let dy = near(lo[1], hi[1]);
    let rr = i128::from(r);
    dx * dx + dy * dy <= rr * rr
}

impl WorldSource for PlantedAtoll {
    fn macro_surface(&self, xy: [i32; 2], cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        self.base.macro_surface(xy, cell_voxels)
    }

    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.base.water_tint(chunk_xy)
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
            None => self.planted.chunk(coord, out),
        }
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        match self.bound_clip(at) {
            Some(m) => ClipFill::Uniform(m),
            None => {
                if at.chunk.0[2] == 0 {
                    let e = at.cell_edge();
                    let lo = [
                        at.chunk.0[0] * CHUNK_EDGE * e - self.reach_xy,
                        at.chunk.0[1] * CHUNK_EDGE * e - self.reach_xy,
                    ];
                    let hi = [
                        (at.chunk.0[0] + 1) * CHUNK_EDGE * e + self.reach_xy,
                        (at.chunk.0[1] + 1) * CHUNK_EDGE * e + self.reach_xy,
                    ];
                    if !box_within_radius(lo, hi, 4_150 + self.reach_xy) {
                        return self.base.coarse_chunk(at, rule, out);
                    }
                }
                self.planted.coarse_chunk(at, rule, out)
            }
        }
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        if !box_within_radius(
            [xy[0] - self.reach_xy, xy[1] - self.reach_xy],
            [xy[0] + self.reach_xy, xy[1] + self.reach_xy],
            4_150 + self.reach_xy,
        ) {
            self.base.column(xy, z, out);
        } else {
            self.planted.column(xy, z, out);
        }
    }

    fn direct_column(&self) -> bool {
        self.planted.direct_column()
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
            None => self.planted.halo(out),
        }
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        let e = at.cell_edge();
        let lo = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return ClipFill::Cells;
        }
        let vlo = lo.map(|c| c * e);
        let vhi = [0, 1, 2].map(|k| (lo[k] + size[k]) * e - 1);
        match self.bound_voxels(vlo, vhi) {
            Some(m) => {
                out.fill(m);
                ClipFill::Uniform(m)
            }
            None => self.planted.coarse_halo(at, rule, out),
        }
    }
}
