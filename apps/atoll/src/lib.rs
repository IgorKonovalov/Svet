//! A demo world on the engine: a seeded tropical coral atoll, white-sand motu archipelago,
//! shallow turquoise carbonate lagoon (`1–5 m`), barrier-reef drop-off and `1 km` open cobalt
//! pelagic ocean (`20–40 m`), every voxel an integer function of the seed and the coordinate.

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

pub mod bathymetry;
#[cfg(any(test, feature = "test-support"))]
pub mod preview;

pub use bathymetry::{
    Atoll, BathymetryColumn, CORAL_ROWS, MAX_MOTU_Z, MIN_BED_Z, Motu, PELAGIC_FAST_R,
    PELAGIC_MAX_Z, REEF_ROCK_THRESHOLD, ROW_NAMES, ReefPass, Rows, SAND_DEPTH, SEA_LEVEL_Z,
    Sandbar,
};

#[cfg(any(test, feature = "test-support"))]
use std::sync::atomic::{AtomicUsize, Ordering};

use svet_assets::MaterialFile;
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, MaterialTable, WorldSource,
    decorate::Halo,
    layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot},
    lod::{ClipCoord, ClipFill, MipRule},
};

/// The tropical atoll demo's material file, in the `.rig` line grammar.
pub const MATERIALS: &str = include_str!("../assets/materials.txt");

/// Named camera shots supported by `--source beach --shot <name>`.
pub const SHOT_NAMES: [&str; 4] = ["shore", "lagoon", "reef", "overlook"];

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

/// Base pull-evaluated tropical atoll [`WorldSource`] (`Plan 0183`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtollSource {
    pub atoll: Atoll,
    pub rows: Rows,
}

impl AtollSource {
    pub fn new(seed: u64, rows: Rows) -> Self {
        Self {
            atoll: Atoll::new(seed),
            rows,
        }
    }

    /// Standalone [`AtollSource`] over [`materials()`].
    pub fn standalone(seed: u64) -> Self {
        let rows = Rows::from_table(&materials()).unwrap_or_else(|e| panic!("{e}"));
        Self::new(seed, rows)
    }

    pub const fn seed(&self) -> u64 {
        self.atoll.seed
    }

    /// Voxel material at `p`.
    #[inline]
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        self.atoll.column(p[0], p[1]).material(p[2], &self.rows)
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
        let name = SHOT_NAMES.into_iter().find(|&n| n == name)?;
        let mk = |eye, target| Shot { name, eye, target };
        Some(match name {
            "shore" => {
                let spit = self.atoll.unwarped_xy(self.atoll.motus[0].b);
                let out = self.atoll.unwarped_xy(self.atoll.reef_pass.b);
                let z = self.atoll.column(spit[0], spit[1]).surface() + 22;
                mk([spit[0], spit[1], z], [out[0], out[1], SEA_LEVEL_Z - 4])
            }
            "lagoon" => {
                let mid_q = [
                    (self.atoll.sandbars[0].a[0] + self.atoll.sandbars[0].b[0]) / 2,
                    (self.atoll.sandbars[0].a[1] + self.atoll.sandbars[0].b[1]) / 2,
                ];
                let bar = self.atoll.unwarped_xy(mid_q);
                let motu = self.atoll.unwarped_xy(self.atoll.motus[0].a);
                let z = self.atoll.column(bar[0], bar[1]).surface() + 18;
                mk([bar[0], bar[1], z], [motu[0], motu[1], SEA_LEVEL_Z + 12])
            }
            "reef" => {
                let mid_q = [
                    (self.atoll.reef_pass.a[0] + self.atoll.reef_pass.b[0]) / 2,
                    (self.atoll.reef_pass.a[1] + self.atoll.reef_pass.b[1]) / 2,
                ];
                let eye_xy = self.atoll.unwarped_xy(mid_q);
                let out_xy = self.atoll.unwarped_xy(self.atoll.reef_pass.b);
                let dx = (out_xy[0] - eye_xy[0]).clamp(-60, 60);
                let dy = (out_xy[1] - eye_xy[1]).clamp(-60, 60);
                let bed = self.atoll.column(eye_xy[0], eye_xy[1]).bed_z;
                let eye_z = (bed + 15).clamp(-36, SEA_LEVEL_Z - 18);
                mk(
                    [eye_xy[0], eye_xy[1], eye_z],
                    [eye_xy[0] + dx, eye_xy[1] + dy, SEA_LEVEL_Z + 8],
                )
            }
            _ => {
                let head = self.atoll.unwarped_xy(self.atoll.motus[0].a);
                let lag = self.atoll.unwarped_xy(self.atoll.sandbars[0].b);
                let z = self.atoll.column(head[0], head[1]).surface() + 145;
                mk([head[0], head[1], z], [lag[0], lag[1], SEA_LEVEL_Z])
            }
        })
    }

    fn brick(&self, b_z: i32, cols: &[BathymetryColumn; 64]) -> Brick {
        let top = b_z + BRICK_EDGE - 1;
        let (low_bed, high_bed, high_surf) = cols
            .iter()
            .fold((i32::MAX, i32::MIN, i32::MIN), |(lo, hi_b, hi_s), c| {
                (lo.min(c.bed_z), hi_b.max(c.bed_z), hi_s.max(c.surface()))
            });
        if b_z > high_surf {
            return Brick::Uniform(AIR);
        }
        if top <= SEA_LEVEL_Z && b_z > high_bed {
            return Brick::Uniform(self.rows.water);
        }
        if top <= low_bed - SAND_DEPTH {
            return Brick::Uniform(self.rows.limestone);
        }
        Brick::from_fn(|l| {
            cols[(l[0] + BRICK_EDGE * l[1]) as usize].material(b_z + l[2], &self.rows)
        })
    }

    fn far_columns(&self, min: [i32; 2], dim: [i32; 2], e: i32) -> Vec<BathymetryColumn> {
        let off = e / 2 - 1;
        let mut out = Vec::with_capacity((dim[0] * dim[1]) as usize);
        for cy in 0..dim[1] {
            let vy = (min[1] + cy) * e + off;
            for cx in 0..dim[0] {
                let vx = (min[0] + cx) * e + off;
                out.push(self.atoll.column(vx, vy));
            }
        }
        out
    }

    #[inline]
    fn far_cell(&self, col: &BathymetryColumn, cz: i32, e: i32) -> MaterialId {
        col.material(col.coarse_z(cz * e, e), &self.rows)
    }

    fn far_brick(&self, cols: &[BathymetryColumn; 64], cz0: i32, e: i32) -> Brick {
        let zl_first = cz0 * e;
        let zl_last = (cz0 + BRICK_EDGE - 1) * e;
        let (low_bed, high_bed, high_surf) = cols
            .iter()
            .fold((i32::MAX, i32::MIN, i32::MIN), |(lo, hi_b, hi_s), c| {
                (lo.min(c.bed_z), hi_b.max(c.bed_z), hi_s.max(c.surface()))
            });
        if zl_first > high_surf {
            return Brick::Uniform(AIR);
        }
        if zl_last <= SEA_LEVEL_Z && zl_first > high_bed {
            return Brick::Uniform(self.rows.water);
        }
        if zl_last + e - 1 <= low_bed - SAND_DEPTH {
            return Brick::Uniform(self.rows.limestone);
        }
        Brick::from_fn(|l| self.far_cell(&cols[(l[0] + BRICK_EDGE * l[1]) as usize], cz0 + l[2], e))
    }
}

const _: () = assert!(BRICK_EDGE == 8, "a brick's columns are 8 x 8");

impl WorldSource for AtollSource {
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
        let (z_low, z_high) = self.atoll.band(foot_lo, foot_hi);
        if zl_first > z_high.max(SEA_LEVEL_Z) {
            return ClipFill::Uniform(AIR);
        }
        if zl_last <= SEA_LEVEL_Z && zl_first > z_high {
            return ClipFill::Uniform(self.rows.water);
        }
        if zl_last + e - 1 <= z_low - SAND_DEPTH {
            return ClipFill::Uniform(self.rows.limestone);
        }

        let cols = self.far_columns([cmin[0], cmin[1]], [CHUNK_EDGE; 2], e);
        let (low_bed, high_bed, high_surf) = cols
            .iter()
            .fold((i32::MAX, i32::MIN, i32::MIN), |(lo, hi_b, hi_s), c| {
                (lo.min(c.bed_z), hi_b.max(c.bed_z), hi_s.max(c.surface()))
            });
        if zl_first > high_surf {
            return ClipFill::Uniform(AIR);
        }
        if zl_last <= SEA_LEVEL_Z && zl_first > high_bed {
            return ClipFill::Uniform(self.rows.water);
        }
        if zl_last + e - 1 <= low_bed - SAND_DEPTH {
            return ClipFill::Uniform(self.rows.limestone);
        }

        let edge = CHUNK_EDGE as usize;
        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let o = [0, 1].map(|k| (bc[k] * BRICK_EDGE) as usize);
            let under: [BathymetryColumn; 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(o[0] + lx) + edge * (o[1] + ly)]
            });
            out.set_brick(
                slot,
                self.far_brick(&under, cmin[2] + bc[2] * BRICK_EDGE, e),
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
        let mut one = Some(self.far_cell(&cols[0], min[2], e));
        out.fill_with(|c| {
            let col = &cols[(c[0] - min[0] + w * (c[1] - min[1])) as usize];
            let m = self.far_cell(col, c[2], e);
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
        let (z_low, z_high) = self.atoll.band([min[0], min[1]], far);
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
            col.material(p[2], &self.rows)
        });
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        let col = self.atoll.column(xy[0], xy[1]);
        for (slot, zz) in out.iter_mut().zip(z) {
            *slot = col.material(zz, &self.rows);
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
        let (z_low, z_high) = self.atoll.band([base[0], base[1]], far);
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
            out.set_brick(slot, self.brick(base[2] + bc[2] * BRICK_EDGE, &under));
        }
    }
}
