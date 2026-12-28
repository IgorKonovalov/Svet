//! 1:1 Upper Khumbu (Ama Dablam - Lhotse - Imja Tse - Imja Tsho) Nepal Himalayas public-domain
//! DEM world (`Plan 0203`, `ADR-0142`).
//!
//! Pure integer / fixed-point evaluation (`0` floats in generation paths, `0` `HashMap`, `0` wall
//! clock): bit-identical across Linux, Windows and macOS.

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

pub mod amplify;
pub mod bicubic;
pub mod dem;
pub mod glacier;
pub mod planting;
#[cfg(any(test, feature = "test-support"))]
pub mod preview;
pub mod shots;
pub mod tarns;

pub use amplify::AmplifiedColumn;
pub use bicubic::DemSample;
pub use dem::{
    DATUM_ASL_M, DEM_SIDE, DemGrid, GRID_ORIGIN_POST, KHUMBU_DEM_BYTES, OUTER_MAX_M, OUTER_MIN_M,
    POST_STEP_VOXELS, SHOT_NAMES, post_to_world_vox, world_vox_to_post_floor,
};
pub use planting::{PlantedNepal, planted};

use svet_assets::MaterialFile;
use svet_world::decorate::Halo;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MacroSurface, MaterialId, MaterialTable, WorldSource,
};
use terrain::erosion::Erosion;

/// The Nepal Himalayas demo's material file, in the `.rig` line grammar.
pub const MATERIALS: &str = include_str!("../assets/materials.txt");

/// Conservative total vertical relief span in voxels (`3,883..8,779 m` ASL -> ~`49,000` voxels).
pub const TOP_SPAN: i32 = 49_000;

/// Rock surface crust depth in voxels below which chunks are uniform deep gneiss bedrock.
pub const ROCK_SKIN_DEPTH: i32 = 48;

/// Named material rows appended for `--source nepal` (`Rows::from_table`).
pub const ROW_NAMES: [&str; 17] = [
    "khumbu-gneiss",
    "khumbu-granite",
    "khumbu-moraine",
    "khumbu-scree",
    "khumbu-snow",
    "khumbu-firn",
    "khumbu-ice",
    "khumbu-water",
    "khumbu-turf",
    "khumbu-juniper-bark",
    "khumbu-juniper-leaf",
    "khumbu-juniper-sun",
    "khumbu-rhodo-bark",
    "khumbu-rhodo-leaf",
    "khumbu-rhodo-bloom",
    "khumbu-cushion",
    "khumbu-cushion-bloom",
];

/// Material row IDs resolved from a consumer's [`MaterialTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rows {
    pub gneiss: MaterialId,
    pub granite: MaterialId,
    pub moraine: MaterialId,
    pub scree: MaterialId,
    pub snow: MaterialId,
    pub firn: MaterialId,
    pub ice: MaterialId,
    pub water: MaterialId,
    pub turf: MaterialId,
    pub juniper_bark: MaterialId,
    pub juniper_leaf: MaterialId,
    pub juniper_sun: MaterialId,
    pub rhodo_bark: MaterialId,
    pub rhodo_leaf: MaterialId,
    pub rhodo_bloom: MaterialId,
    pub cushion: MaterialId,
    pub cushion_bloom: MaterialId,
}

impl Rows {
    /// Looks up all Khumbu rows by name in `table`.
    pub fn from_table(table: &MaterialTable) -> Result<Self, String> {
        let find = |name: &str| {
            table
                .rows()
                .iter()
                .position(|m| m.name == name)
                .and_then(|i| MaterialId::try_from(i).ok())
                .ok_or_else(|| format!("nepal material row `{name}` missing from table"))
        };
        Ok(Self {
            gneiss: find("khumbu-gneiss")?,
            granite: find("khumbu-granite")?,
            moraine: find("khumbu-moraine")?,
            scree: find("khumbu-scree")?,
            snow: find("khumbu-snow")?,
            firn: find("khumbu-firn")?,
            ice: find("khumbu-ice")?,
            water: find("khumbu-water")?,
            turf: find("khumbu-turf")?,
            juniper_bark: find("khumbu-juniper-bark")?,
            juniper_leaf: find("khumbu-juniper-leaf")?,
            juniper_sun: find("khumbu-juniper-sun")?,
            rhodo_bark: find("khumbu-rhodo-bark")?,
            rhodo_leaf: find("khumbu-rhodo-leaf")?,
            rhodo_bloom: find("khumbu-rhodo-bloom")?,
            cushion: find("khumbu-cushion")?,
            cushion_bloom: find("khumbu-cushion-bloom")?,
        })
    }
}

/// [`MATERIALS`] parsed into a [`MaterialFile`].
pub fn material_file() -> MaterialFile {
    MaterialFile::parse(MATERIALS).unwrap_or_else(|e| panic!("nepal materials: {e}"))
}

/// Standalone [`MaterialTable`] holding `AIR` followed by [`ROW_NAMES`].
pub fn materials() -> MaterialTable {
    material_file().table()
}

/// A named camera pose on the Khumbu massif: eye voxel and look-at target voxel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub name: &'static str,
    pub eye: [i32; 3],
    pub target: [i32; 3],
}

/// Pull-evaluated Upper Khumbu Himalayan [`WorldSource`] driven by public-domain NASADEM_HGT v001
/// and amplified below `30 m` with fluted granite crags, hanging glaciers and turquoise tarns.
#[derive(Clone, Debug)]
pub struct NepalSource {
    pub seed: u64,
    pub dem: DemGrid,
    pub erosion: Erosion,
    pub rows: Rows,
}

impl NepalSource {
    /// Builds a [`NepalSource`] sharing the decoded Khumbu DEM tile.
    pub fn new(seed: u64, rows: Rows) -> Self {
        Self {
            seed,
            dem: DemGrid::shared(),
            erosion: amplify::build_erosion(seed),
            rows,
        }
    }

    /// Standalone [`NepalSource`] over [`materials()`].
    pub fn standalone(seed: u64) -> Self {
        let rows = Rows::from_table(&materials()).unwrap_or_else(|e| panic!("{e}"));
        Self::new(seed, rows)
    }

    /// Evaluates the raw monotonic Catmull-Rom bicubic DEM at world voxel `(x, y)`.
    #[inline]
    pub fn dem_sample(&self, x: i32, y: i32) -> DemSample {
        bicubic::sample(&self.dem, x, y)
    }

    /// Evaluates the full sub-`30 m` amplified column at world voxel `(x, y)`.
    #[inline]
    pub fn amplified_column(&self, x: i32, y: i32) -> AmplifiedColumn {
        amplify::column(self.seed, &self.dem, &self.erosion, x, y)
    }

    /// Solid surface voxel `z` at `(x, y)` (relative to [`DATUM_ASL_M`] = `4,000 m`).
    #[inline]
    pub fn height(&self, x: i32, y: i32) -> i32 {
        self.amplified_column(x, y).solid_z
    }

    /// Top non-air voxel `z` (max of solid ground and hydrostatic tarn water) at `(x, y)`.
    #[inline]
    pub fn surface_z(&self, x: i32, y: i32) -> i32 {
        self.amplified_column(x, y).top_z()
    }

    /// Conservative analytical `(z_lo, z_hi)` bounds over world voxel rectangle `lo_xy..=hi_xy`.
    #[inline]
    pub fn footprint_z_bounds(&self, lo_xy: [i32; 2], hi_xy: [i32; 2]) -> (i32, i32) {
        amplify::footprint_z_bounds(&self.dem, lo_xy, hi_xy)
    }

    /// Resolves named camera shot `name` (`tarn|amadablam|glacier|summit`) on the Khumbu massif.
    pub fn shot(&self, name: &str) -> Option<Shot> {
        shots::resolve(self, name)
    }

    /// Default camera framing (`tarn` shot).
    pub fn default_shot(&self) -> Shot {
        self.shot(SHOT_NAMES[0]).expect("tarn shot resolves")
    }

    /// Resolves voxel material at `(x, y, z)` for pre-evaluated `col`.
    #[inline]
    pub fn material_at(&self, col: &AmplifiedColumn, x: i32, y: i32, z: i32) -> MaterialId {
        amplify::material_at(self.seed, &self.rows, col, x, y, z)
    }

    fn fill_brick(&self, b: [i32; 3], cols: &[AmplifiedColumn; 64]) -> Brick {
        let bz0 = b[2];
        let bz1 = bz0 + BRICK_EDGE - 1;
        let mut lo_solid = i32::MAX;
        let mut hi_solid = i32::MIN;
        let mut hi_top = i32::MIN;
        let mut min_water = i32::MAX;
        let mut all_wet = true;
        for c in cols {
            lo_solid = lo_solid.min(c.solid_z);
            hi_solid = hi_solid.max(c.solid_z);
            hi_top = hi_top.max(c.top_z());
            if c.water_z > c.solid_z {
                min_water = min_water.min(c.water_z);
            } else {
                all_wet = false;
            }
        }
        if bz0 > hi_top {
            return Brick::Uniform(AIR);
        }
        if all_wet && bz0 > hi_solid && bz1 <= min_water {
            return Brick::Uniform(self.rows.water);
        }
        if bz1 < lo_solid - ROCK_SKIN_DEPTH {
            return Brick::Uniform(self.rows.gneiss);
        }
        Brick::from_fn(|l| {
            let col = &cols[(l[0] + BRICK_EDGE * l[1]) as usize];
            self.material_at(col, b[0] + l[0], b[1] + l[1], bz0 + l[2])
        })
    }

    fn fill_far_brick(
        &self,
        cols: &[AmplifiedColumn; 64],
        lo_xy: [i32; 2],
        cz0: i32,
        e: i32,
    ) -> Brick {
        let half = e / 2 - 1;
        let wz_lo = cz0 * e + half;
        let wz_hi = (cz0 + BRICK_EDGE - 1) * e + half;
        let mut lo_solid = i32::MAX;
        let mut hi_solid = i32::MIN;
        let mut hi_top = i32::MIN;
        let mut min_water = i32::MAX;
        let mut all_wet = true;
        for c in cols {
            lo_solid = lo_solid.min(c.solid_z);
            hi_solid = hi_solid.max(c.solid_z);
            hi_top = hi_top.max(c.top_z());
            if c.water_z > c.solid_z {
                min_water = min_water.min(c.water_z);
            } else {
                all_wet = false;
            }
        }
        if wz_lo > hi_top {
            return Brick::Uniform(AIR);
        }
        if all_wet && wz_lo > hi_solid && wz_hi <= min_water {
            return Brick::Uniform(self.rows.water);
        }
        if wz_hi < lo_solid - ROCK_SKIN_DEPTH - e {
            return Brick::Uniform(self.rows.gneiss);
        }
        Brick::from_fn(|l| {
            let tx = lo_xy[0] + l[0] * e + half;
            let ty = lo_xy[1] + l[1] * e + half;
            let tz = (cz0 + l[2]) * e + half;
            let col = &cols[(l[0] + BRICK_EDGE * l[1]) as usize];
            let sample_z = if tz <= col.solid_z && tz + e > col.solid_z {
                col.solid_z
            } else if col.water_z > col.solid_z && tz <= col.water_z && tz + e > col.water_z {
                col.water_z
            } else {
                tz
            };
            amplify::material_at_lod(self.seed, &self.rows, col, tx, ty, sample_z, e >= 8)
        })
    }
}

const _: () = assert!(BRICK_EDGE == 8, "a brick's columns are 8 x 8");

impl WorldSource for NepalSource {
    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        tarns::water_tint_chunk(self.seed, chunk_xy)
    }

    fn macro_surface(&self, xy: [i32; 2], cell_voxels: i32) -> Option<MacroSurface> {
        let (col, material) = if cell_voxels >= 160 {
            let col = amplify::macro_column(self.seed, &self.dem, xy[0], xy[1]);
            let mat = amplify::macro_material(&self.rows, &col);
            (col, mat)
        } else {
            let col = self.amplified_column(xy[0], xy[1]);
            let mat = self.material_at(&col, xy[0], xy[1], col.solid_z);
            (col, mat)
        };
        let liquid = (col.water_z > col.solid_z).then_some((col.water_z, self.rows.water));
        Some(MacroSurface {
            solid_z: col.solid_z,
            material,
            liquid,
        })
    }

    fn direct_column(&self) -> bool {
        true
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        let (fz_lo, fz_hi) = self.footprint_z_bounds(xy, xy);
        if z.start > fz_hi {
            out.fill(AIR);
            return;
        }
        if z.end <= fz_lo - ROCK_SKIN_DEPTH {
            out.fill(self.rows.gneiss);
            return;
        }
        let col = self.amplified_column(xy[0], xy[1]);
        for (slot, zz) in out.iter_mut().zip(z) {
            *slot = self.material_at(&col, xy[0], xy[1], zz);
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
        let (fz_lo, fz_hi) = self.footprint_z_bounds([min[0], min[1]], far);
        if min[2] > fz_hi {
            out.fill(AIR);
            return;
        }
        if top < fz_lo - ROCK_SKIN_DEPTH {
            out.fill(self.rows.gneiss);
            return;
        }
        let w = size[0] as usize;
        let mut cols = Vec::new();
        amplify::fill_columns(
            self.seed,
            &self.dem,
            &self.erosion,
            [min[0], min[1]],
            [size[0], size[1]],
            1,
            &mut cols,
        );
        out.fill_with(|p| {
            let col = &cols[(p[0] - min[0]) as usize + w * (p[1] - min[1]) as usize];
            self.material_at(col, p[0], p[1], p[2])
        });
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        let far = [base[0] + CHUNK_EDGE - 1, base[1] + CHUNK_EDGE - 1];
        let top = base[2] + CHUNK_EDGE - 1;
        let (fz_lo, fz_hi) = self.footprint_z_bounds([base[0], base[1]], far);
        if base[2] > fz_hi {
            *out = Chunk::uniform(AIR);
            return;
        }
        if top < fz_lo - ROCK_SKIN_DEPTH {
            *out = Chunk::uniform(self.rows.gneiss);
            return;
        }

        let edge = CHUNK_EDGE as usize;
        let mut cols = Vec::new();
        let (col_lo, col_hi) = amplify::fill_columns(
            self.seed,
            &self.dem,
            &self.erosion,
            [base[0], base[1]],
            [CHUNK_EDGE, CHUNK_EDGE],
            1,
            &mut cols,
        );
        if base[2] > col_hi {
            *out = Chunk::uniform(AIR);
            return;
        }
        if top < col_lo - ROCK_SKIN_DEPTH {
            *out = Chunk::uniform(self.rows.gneiss);
            return;
        }

        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let o = [0, 1].map(|k| (bc[k] * BRICK_EDGE) as usize);
            let under: [AmplifiedColumn; 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(o[0] + lx) + edge * (o[1] + ly)]
            });
            let b = [0, 1, 2].map(|k| base[k] + bc[k] * BRICK_EDGE);
            out.set_brick(slot, self.fill_brick(b, &under));
        }
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = at.cell_edge();
        let half = e / 2 - 1;
        let cmin = at.chunk.0.map(|c| c * CHUNK_EDGE);
        let lo = [cmin[0] * e, cmin[1] * e, cmin[2] * e];
        let span = CHUNK_EDGE * e;
        let foot_lo = [lo[0] + half, lo[1] + half];
        let foot_hi = [lo[0] + span - e + half, lo[1] + span - e + half];
        let (fz_lo, fz_hi) = self.footprint_z_bounds(foot_lo, foot_hi);
        if lo[2] + half > fz_hi {
            return ClipFill::Uniform(AIR);
        }
        if lo[2] + span - e + half < fz_lo - ROCK_SKIN_DEPTH - e {
            return ClipFill::Uniform(self.rows.gneiss);
        }

        let edge = CHUNK_EDGE as usize;
        let mut cols = Vec::new();
        let (col_lo, col_hi) = amplify::fill_columns(
            self.seed,
            &self.dem,
            &self.erosion,
            foot_lo,
            [CHUNK_EDGE, CHUNK_EDGE],
            e,
            &mut cols,
        );
        if lo[2] + half > col_hi {
            return ClipFill::Uniform(AIR);
        }
        if lo[2] + span - e + half < col_lo - ROCK_SKIN_DEPTH - e {
            return ClipFill::Uniform(self.rows.gneiss);
        }

        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let o = [0, 1].map(|k| (bc[k] * BRICK_EDGE) as usize);
            let under: [AmplifiedColumn; 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(o[0] + lx) + edge * (o[1] + ly)]
            });
            let brick_lo_xy = [
                lo[0] + bc[0] * BRICK_EDGE * e,
                lo[1] + bc[1] * BRICK_EDGE * e,
            ];
            out.set_brick(
                slot,
                self.fill_far_brick(&under, brick_lo_xy, cmin[2] + bc[2] * BRICK_EDGE, e),
            );
        }
        ClipFill::Cells
    }

    fn coarse_halo(&self, at: ClipCoord, _rule: MipRule, out: &mut Halo) -> ClipFill {
        let e = at.cell_edge();
        let half = e / 2 - 1;
        let min = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return ClipFill::Cells;
        }
        let foot_lo = [min[0] * e + half, min[1] * e + half];
        let foot_hi = [
            (min[0] + size[0] - 1) * e + half,
            (min[1] + size[1] - 1) * e + half,
        ];
        let (fz_lo, fz_hi) = self.footprint_z_bounds(foot_lo, foot_hi);
        let wz_lo = min[2] * e + half;
        let wz_hi = (min[2] + size[2] - 1) * e + half;
        if wz_lo > fz_hi {
            return ClipFill::Uniform(AIR);
        }
        if wz_hi < fz_lo - ROCK_SKIN_DEPTH - e {
            return ClipFill::Uniform(self.rows.gneiss);
        }
        let w = size[0] as usize;
        let mut cols = Vec::new();
        amplify::fill_columns(
            self.seed,
            &self.dem,
            &self.erosion,
            foot_lo,
            [size[0], size[1]],
            e,
            &mut cols,
        );
        let mut one = None;
        let mut uniform = true;
        out.fill_with(|c| {
            let col = &cols[(c[0] - min[0]) as usize + w * (c[1] - min[1]) as usize];
            let tx = c[0] * e + half;
            let ty = c[1] * e + half;
            let tz = c[2] * e + half;
            let sample_z = if tz <= col.solid_z && tz + e > col.solid_z {
                col.solid_z
            } else if col.water_z > col.solid_z && tz <= col.water_z && tz + e > col.water_z {
                col.water_z
            } else {
                tz
            };
            let m = amplify::material_at_lod(self.seed, &self.rows, col, tx, ty, sample_z, e >= 8);
            match one {
                None => one = Some(m),
                Some(o) if o != m => uniform = false,
                _ => {}
            }
            m
        });
        if uniform {
            ClipFill::Uniform(one.unwrap_or(AIR))
        } else {
            ClipFill::Cells
        }
    }
}
