//! Pull-evaluated `5 cm` Notre-Dame de Paris Gothic masonry and Ile de la Cite site
//! (`ADR-0132`, `Plan 0177`).
//!
//! Every voxel and coarse clip cell is a pure integer function of its coordinate (`0.05 m`
//! voxel edge, `20` voxels = `1.00 m`, zero floating point, zero wall clock, zero `RandomState`
//! iteration). `NotreDameSource` evaluates `chunk`, `column`, `halo`, `coarse_chunk`,
//! `coarse_halo` and `water_tint` directly on stream workers without pre-materializing the
//! multi-billion-voxel cathedral at startup.

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

pub mod island;
pub mod shots;

pub use island::{
    BANK_MAX_Z, GRAND_BRAS_WIDTH, GroundKind, LOWER_QUAY_Z, PARVIS_Z, PETIT_BRAS_WIDTH,
    QUAY_PARAPET_Z, SEINE_BED_MIN_Z, SEINE_WATER_Z, SUBSURFACE_UNIFORM_Z, SiteColumn, bank_quay_y,
    island_envelope_y, island_y_bounds, site_column, water_tint_corner,
};
pub use shots::{SHOT_NAMES, Shot, shot};

use svet_assets::MaterialFile;
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, MaterialTable, WorldSource,
    decorate::Halo, layout::Brick, layout::CHUNK_BRICKS, layout::Chunk, layout::brick_of_slot,
    lod::ClipCoord, lod::ClipFill, lod::MipRule,
};

/// Metric voxel edge of the Notre-Dame scene in meters (`5 cm` = `1 / 20 m`), as a rational
/// integer constant (`VOXEL_PER_METER = 20`) inside `notre-dame`.
pub const VOXELS_PER_METER: i32 = 20;

/// Vertical relief span in `5 cm` voxels across the far-field urban basin (`40 m` = `800` voxels),
/// used for key-light far-field view sweeps.
pub const TOP_SPAN: i32 = 800;

/// Built-in `.rig` material definitions for Notre-Dame and Ile de la Cite.
pub const MATERIALS: &str = include_str!("../assets/materials.txt");

/// Canonical row names in [`MATERIALS`] order.
pub const ROW_NAMES: [&str; 8] = [
    "nd-ashlar",
    "nd-trim",
    "nd-plinth",
    "nd-cobble",
    "nd-quay",
    "nd-slate",
    "nd-park",
    "nd-water",
];

/// Parses [`MATERIALS`] into a [`MaterialFile`].
pub fn material_file() -> MaterialFile {
    MaterialFile::parse(MATERIALS).unwrap_or_else(|e| panic!("notre-dame materials: {e}"))
}

/// Builds a standalone [`MaterialTable`] containing `AIR` followed by [`ROW_NAMES`].
pub fn materials() -> MaterialTable {
    material_file().table()
}

/// Resolved [`MaterialId`] handles for [`NotreDameSource`] inside a [`MaterialTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    pub ashlar: MaterialId,
    pub trim: MaterialId,
    pub plinth: MaterialId,
    pub cobble: MaterialId,
    pub quay: MaterialId,
    pub slate: MaterialId,
    pub park: MaterialId,
    pub water: MaterialId,
}

impl Rows {
    /// Resolves every row of [`ROW_NAMES`] by name in `table`.
    pub fn from_table(table: &MaterialTable) -> Result<Self, String> {
        let find = |name: &str| -> Result<MaterialId, String> {
            (1..table.len())
                .map(|i| i as MaterialId)
                .find(|&id| table.get(id).is_some_and(|m| m.name == name))
                .ok_or_else(|| format!("notre-dame: missing material row `{name}`"))
        };
        Ok(Self {
            ashlar: find("nd-ashlar")?,
            trim: find("nd-trim")?,
            plinth: find("nd-plinth")?,
            cobble: find("nd-cobble")?,
            quay: find("nd-quay")?,
            slate: find("nd-slate")?,
            park: find("nd-park")?,
            water: find("nd-water")?,
        })
    }
}

#[cfg(test)]
thread_local! {
    static CHUNK_CALL_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn note_chunk_call() {
    CHUNK_CALL_COUNT.with(|c| c.set(c.get() + 1));
}

/// Pull-evaluated `5 cm` Notre-Dame de Paris and Ile de la Cite [`WorldSource`].
#[derive(Clone, Copy, Debug)]
pub struct NotreDameSource {
    pub seed: u64,
    pub rows: Rows,
}

impl NotreDameSource {
    /// Creates a [`NotreDameSource`] writing `rows`.
    pub fn new(seed: u64, rows: Rows) -> Self {
        Self { seed, rows }
    }

    /// Creates a standalone [`NotreDameSource`] over [`materials`].
    pub fn standalone(seed: u64) -> Self {
        let rows = Rows::from_table(&materials()).unwrap_or_else(|e| panic!("{e}"));
        Self::new(seed, rows)
    }

    /// Named viewpoint `name` ([`SHOT_NAMES`]).
    pub fn shot(&self, name: &str) -> Option<Shot> {
        shots::shot(name)
    }

    /// Evaluates the exact `5 cm` voxel at `p = [x, y, z]`.
    #[inline]
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        site_column(p[0], p[1]).material_at(p[0], p[1], p[2], &self.rows)
    }

    fn site_brick(&self, b: [i32; 3], cols: &[SiteColumn; 64]) -> Brick {
        let b_top = b[2] + BRICK_EDGE - 1;
        let mut min_ground = i32::MAX;
        let mut max_ground = i32::MIN;
        let mut max_solid = i32::MIN;
        let mut all_water = true;
        let mut any_bridge_or_bldg = false;

        for c in cols {
            min_ground = min_ground.min(c.ground_z);
            max_ground = max_ground.max(c.ground_z);
            max_solid = max_solid.max(c.max_solid_z());
            if c.water_z <= c.ground_z {
                all_water = false;
            }
            if c.bridge_hi_z > c.bridge_lo_z || c.bldg_roof_z > c.ground_z {
                any_bridge_or_bldg = true;
            }
        }

        if b[2] > max_solid {
            return Brick::Uniform(AIR);
        }
        if b_top < min_ground - 16 && !any_bridge_or_bldg {
            let uniform_mat = if all_water {
                self.rows.quay
            } else {
                self.rows.plinth
            };
            // Only emit uniform subsurface when all 64 columns agree on deep material class.
            if all_water || cols.iter().all(|c| c.ground_kind != GroundKind::Quay) {
                return Brick::Uniform(uniform_mat);
            }
        }
        if all_water && !any_bridge_or_bldg && b[2] >= max_ground && b_top < SEINE_WATER_Z {
            return Brick::Uniform(self.rows.water);
        }

        Brick::from_fn(|l| {
            let col = &cols[(l[0] + BRICK_EDGE * l[1]) as usize];
            col.material_at(b[0] + l[0], b[1] + l[1], b[2] + l[2], &self.rows)
        })
    }

    fn far_columns(&self, min_cell_xy: [i32; 2], dim: [i32; 2], e: i32) -> Vec<SiteColumn> {
        let off = e / 2 - 1;
        let mut out = Vec::with_capacity((dim[0] * dim[1]) as usize);
        for cy in 0..dim[1] {
            let vy = (min_cell_xy[1] + cy) * e + off;
            for cx in 0..dim[0] {
                let vx = (min_cell_xy[0] + cx) * e + off;
                out.push(site_column(vx, vy));
            }
        }
        out
    }

    fn far_brick(&self, cols: &[SiteColumn; 64], cz0: i32, e: i32) -> Brick {
        let z_first = cz0 * e;
        let z_last_end = (cz0 + BRICK_EDGE) * e;
        let mut min_ground = i32::MAX;
        let mut max_solid = i32::MIN;
        let mut any_quay = false;
        let mut any_bridge = false;

        for c in cols {
            min_ground = min_ground.min(c.ground_z);
            max_solid = max_solid.max(c.max_solid_z());
            any_quay |= c.ground_kind == GroundKind::Quay || c.water_z > c.ground_z;
            any_bridge |= c.bridge_hi_z > c.bridge_lo_z;
        }

        if z_first > max_solid {
            return Brick::Uniform(AIR);
        }
        if z_last_end <= min_ground - 16 && !any_quay && !any_bridge {
            return Brick::Uniform(self.rows.plinth);
        }

        Brick::from_fn(|l| {
            let col = &cols[(l[0] + BRICK_EDGE * l[1]) as usize];
            col.coarse_at(cz0 + l[2], e, &self.rows)
        })
    }
}

const _: () = assert!(BRICK_EDGE == 8, "bricks are 8 x 8 x 8");

impl WorldSource for NotreDameSource {
    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        let [cx, cy] = chunk_xy;
        [
            water_tint_corner(cx, cy),
            water_tint_corner(cx + 1, cy),
            water_tint_corner(cx, cy + 1),
            water_tint_corner(cx + 1, cy + 1),
        ]
    }

    fn direct_column(&self) -> bool {
        true
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        let col = site_column(xy[0], xy[1]);
        for (slot, zz) in out.iter_mut().zip(z) {
            *slot = col.material_at(xy[0], xy[1], zz, &self.rows);
        }
    }

    fn halo(&self, out: &mut Halo) {
        let min = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return;
        }
        let far = [min[0] + size[0] - 1, min[1] + size[1] - 1];
        let (z_lo, z_hi) = island::site_z_band(min[0], far[0], min[1], far[1]);
        let top = min[2] + size[2] - 1;
        if min[2] > z_hi {
            out.fill(AIR);
            return;
        }
        if top < z_lo {
            out.fill(self.rows.plinth);
            return;
        }
        let w = size[0];
        let mut cols = Vec::with_capacity((size[0] * size[1]) as usize);
        for y in min[1]..min[1] + size[1] {
            for x in min[0]..min[0] + size[0] {
                cols.push(site_column(x, y));
            }
        }
        let rows = self.rows;
        out.fill_with(|p| {
            let col = &cols[(p[0] - min[0] + w * (p[1] - min[1])) as usize];
            col.material_at(p[0], p[1], p[2], &rows)
        });
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = at.cell_edge();
        let cmin = at.chunk.0.map(|c| c * CHUNK_EDGE);
        let z_first = cmin[2] * e;
        let z_last_end = (cmin[2] + CHUNK_EDGE) * e;
        let x_lo = cmin[0] * e;
        let x_hi = (cmin[0] + CHUNK_EDGE) * e - 1;
        let y_lo = cmin[1] * e;
        let y_hi = (cmin[1] + CHUNK_EDGE) * e - 1;
        let (band_lo, band_hi) = island::site_z_band(x_lo, x_hi, y_lo, y_hi);
        if z_first > band_hi {
            return ClipFill::Uniform(AIR);
        }
        if z_last_end < band_lo {
            return ClipFill::Uniform(self.rows.plinth);
        }

        let cols = self.far_columns([cmin[0], cmin[1]], [CHUNK_EDGE; 2], e);
        let mut min_ground = i32::MAX;
        let mut max_solid = i32::MIN;
        let mut any_quay = false;
        let mut any_bridge = false;
        for c in &cols {
            min_ground = min_ground.min(c.ground_z);
            max_solid = max_solid.max(c.max_solid_z());
            any_quay |= c.ground_kind == GroundKind::Quay || c.water_z > c.ground_z;
            any_bridge |= c.bridge_hi_z > c.bridge_lo_z;
        }
        if z_first > max_solid {
            return ClipFill::Uniform(AIR);
        }
        if z_last_end <= min_ground - 16 && !any_quay && !any_bridge {
            return ClipFill::Uniform(self.rows.plinth);
        }

        let edge = CHUNK_EDGE as usize;
        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let ox = (bc[0] * BRICK_EDGE) as usize;
            let oy = (bc[1] * BRICK_EDGE) as usize;
            let under: [SiteColumn; 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(ox + lx) + edge * (oy + ly)]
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
        let rows = self.rows;
        let mut one = Some(cols[0].coarse_at(min[2], e, &rows));
        out.fill_with(|c| {
            let col = &cols[(c[0] - min[0] + w * (c[1] - min[1])) as usize];
            let m = col.coarse_at(c[2], e, &rows);
            one = one.filter(|&o| o == m);
            m
        });
        match one {
            Some(m) => ClipFill::Uniform(m),
            None => ClipFill::Cells,
        }
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        #[cfg(test)]
        note_chunk_call();

        let base = coord.min_voxel().0;
        let far = [base[0] + CHUNK_EDGE - 1, base[1] + CHUNK_EDGE - 1];
        let top = base[2] + CHUNK_EDGE - 1;
        let (band_lo, band_hi) = island::site_z_band(base[0], far[0], base[1], far[1]);
        if base[2] > band_hi {
            for slot in 0..CHUNK_BRICKS {
                out.set_brick(slot, Brick::Uniform(AIR));
            }
            return;
        }
        if top < band_lo {
            for slot in 0..CHUNK_BRICKS {
                out.set_brick(slot, Brick::Uniform(self.rows.plinth));
            }
            return;
        }

        let edge = CHUNK_EDGE as usize;
        let mut cols = Vec::with_capacity(edge * edge);
        let mut max_solid = i32::MIN;
        for dy in 0..CHUNK_EDGE {
            for dx in 0..CHUNK_EDGE {
                let c = site_column(base[0] + dx, base[1] + dy);
                max_solid = max_solid.max(c.max_solid_z());
                cols.push(c);
            }
        }
        if base[2] > max_solid {
            for slot in 0..CHUNK_BRICKS {
                out.set_brick(slot, Brick::Uniform(AIR));
            }
            return;
        }

        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let ox = (bc[0] * BRICK_EDGE) as usize;
            let oy = (bc[1] * BRICK_EDGE) as usize;
            let under: [SiteColumn; 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(ox + lx) + edge * (oy + ly)]
            });
            let b = [0, 1, 2].map(|k| base[k] + bc[k] * BRICK_EDGE);
            out.set_brick(slot, self.site_brick(b, &under));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_world::VoxelCoord;

    /// Phase 1: `NotreDameSource` evaluates Ile de la Cite, Parvis cobblestones, both Seine
    /// arms, all four arched bridges and Left/Right Bank Parisian Mansard blocks with exact
    /// agreement across `chunk`, `column`, `halo` and shared `water_tint` chunk corners.
    #[test]
    fn site_basin_agrees_across_chunk_column_halo_and_water_tint() {
        let src = NotreDameSource::standalone(1);
        let rows = src.rows;

        // Parvis cobblestone plaza and central ashlar axis inlay west of the cathedral threshold.
        assert_eq!(src.material([-600, 40, PARVIS_Z - 1]), rows.cobble);
        assert_eq!(src.material([-600, 0, PARVIS_Z - 1]), rows.ashlar);
        assert_eq!(src.material([-600, 40, PARVIS_Z]), AIR);

        // Cathedral ashlar podium at `z = 0`.
        assert_eq!(src.material([400, 0, -1]), rows.ashlar);
        assert_eq!(src.material([400, 0, 0]), AIR);

        // Petit Bras (south Seine arm) and Grand Bras (north Seine arm) hold optical liquid water.
        assert_eq!(src.material([0, -1360, SEINE_WATER_Z - 1]), rows.water);
        assert_eq!(src.material([0, -1360, SEINE_WATER_Z]), AIR);
        assert_eq!(src.material([0, 2600, SEINE_WATER_Z - 1]), rows.water);
        assert_eq!(src.material([0, 2600, SEINE_WATER_Z]), AIR);

        // All four historic bridges carry cobblestone roadways over open river arches.
        for (bx, by) in [(-1760, -1420), (-460, -1360), (-540, 2400), (3040, -1200)] {
            let col = site_column(bx, by);
            assert!(
                col.bridge_hi_z > PARVIS_Z && col.bridge_lo_z > SEINE_WATER_Z + 12,
                "bridge arch at ({bx}, {by}) leaves open river airway: {col:?}"
            );
            assert_eq!(src.material([bx, by, col.bridge_hi_z - 1]), rows.cobble);
            assert_eq!(src.material([bx, by, SEINE_WATER_Z + 4]), AIR);
            assert_eq!(src.material([bx, by, SEINE_WATER_Z - 4]), rows.water);
        }

        // chunk(), column() and halo() match material() voxel-for-voxel across a river-quay boundary chunk.
        let coord = ChunkCoord([-8, -16, -2]);
        let mut chunk = Chunk::uniform(AIR);
        src.chunk(coord, &mut chunk);
        let base = coord.min_voxel().0;
        let mut halo = Halo::with_box(VoxelCoord(base), [16, 16, 16]);
        src.halo(&mut halo);
        let mut col_buf = [AIR; 16];
        for dy in (0..16).step_by(3) {
            for dx in (0..16).step_by(3) {
                src.column(
                    [base[0] + dx, base[1] + dy],
                    base[2]..base[2] + 16,
                    &mut col_buf,
                );
                for dz in 0..16 {
                    let p = [base[0] + dx, base[1] + dy, base[2] + dz];
                    let m = src.material(p);
                    let slot = svet_world::layout::brick_slot([dx / 8, dy / 8, dz / 8]);
                    let vi = ((dx % 8) + 8 * (dy % 8) + 64 * (dz % 8)) as usize;
                    assert_eq!(chunk.brick(slot).get(vi), m, "chunk mismatch at {p:?}");
                    assert_eq!(halo.get(VoxelCoord(p)), m, "halo mismatch at {p:?}");
                    assert_eq!(col_buf[dz as usize], m, "column mismatch at {p:?}");
                }
            }
        }

        // Shared `water_tint` corner agreement across river and island chunks.
        for cy in -32..=-12 {
            for cx in -12..=12 {
                let cur = src.water_tint([cx, cy]);
                let east = src.water_tint([cx + 1, cy]);
                let north = src.water_tint([cx, cy + 1]);
                assert_eq!(cur[1], east[0], "east corner mismatch at ({cx}, {cy})");
                assert_eq!(
                    cur[3], east[2],
                    "east-north corner mismatch at ({cx}, {cy})"
                );
                assert_eq!(cur[2], north[0], "north corner mismatch at ({cx}, {cy})");
                assert_eq!(
                    cur[3], north[1],
                    "north-east corner mismatch at ({cx}, {cy})"
                );
            }
        }
    }

    /// Phase 1 Done-when: `NotreDameSource::coarse_chunk` fills clip levels `1..3` across the
    /// `1.024 km` (`[-10_240, +10_240]` voxel) Ile de la Cite span without calling `chunk`,
    /// preserving river water, Parvis cobble, island quays, bridges and Left/Right Bank roofs.
    #[test]
    fn coarse_chunk_fills_clip_levels_1_to_3_across_1km_without_calling_chunk() {
        CHUNK_CALL_COUNT.with(|c| c.set(0));
        let src = NotreDameSource::standalone(1);
        let rows = src.rows;
        let mut out = Chunk::uniform(AIR);

        let mut saw_water = [false; 3];
        let mut saw_cobble = [false; 3];
        let mut saw_quay = [false; 3];
        let mut saw_bank_slate = [false; 3];

        for level in 1..=3u8 {
            let e = 1i32 << level;
            let span = CHUNK_EDGE * e;
            // Sample clip chunks spanning `-10,240..+10,240` voxels (`1.024 km`) across Parvis,
            // Petit Bras, Grand Bras, eastern prow and both Parisian riverbanks.
            let sample_voxels = [
                [-600, 0, PARVIS_Z - e],          // Parvis cobble
                [-460, -1360, SEINE_WATER_Z - e], // Petit Bras Seine + Pont au Double
                [0, 2600, SEINE_WATER_Z - e],     // Grand Bras Seine
                [-9600, -3200, 320],              // Far south-west Left Bank Mansard blocks
                [8800, 4200, 320],                // Far north-east Right Bank Mansard blocks
                [3400, 120, PARVIS_Z - e],        // Square Jean-XXIII eastern island tip
                [0, 0, 1200],                     // High sky (Uniform AIR early-out)
                [0, 0, -600],                     // Deep bedrock (Uniform plinth early-out)
            ];
            for vp in sample_voxels {
                let cc = vp.map(|v| v.div_euclid(span));
                let fill = src.coarse_chunk(ClipCoord::new(level, cc), MipRule::AnySolid, &mut out);
                let idx = (level - 1) as usize;
                match fill {
                    ClipFill::Unsupported => panic!("coarse_chunk must be supported"),
                    ClipFill::Uniform(m) => {
                        saw_water[idx] |= m == rows.water;
                        saw_cobble[idx] |= m == rows.cobble;
                        saw_quay[idx] |= m == rows.quay;
                        saw_bank_slate[idx] |= m == rows.slate;
                    }
                    ClipFill::Cells => {
                        for b in out.bricks() {
                            match b {
                                &Brick::Uniform(m) => {
                                    saw_water[idx] |= m == rows.water;
                                    saw_cobble[idx] |= m == rows.cobble;
                                    saw_quay[idx] |= m == rows.quay;
                                    saw_bank_slate[idx] |= m == rows.slate;
                                }
                                Brick::Full(_) => {
                                    for i in 0..512 {
                                        let m = b.get(i);
                                        saw_water[idx] |= m == rows.water;
                                        saw_cobble[idx] |= m == rows.cobble;
                                        saw_quay[idx] |= m == rows.quay;
                                        saw_bank_slate[idx] |= m == rows.slate;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let calls = CHUNK_CALL_COUNT.with(std::cell::Cell::get);
        assert_eq!(calls, 0, "coarse_chunk must never call chunk()");
        for level in 1..=3 {
            let idx = level - 1;
            assert!(saw_water[idx], "clip L{level} missing Seine water");
            assert!(
                saw_cobble[idx],
                "clip L{level} missing Parvis/street cobble"
            );
            assert!(saw_quay[idx], "clip L{level} missing Seine quay masonry");
            assert!(
                saw_bank_slate[idx],
                "clip L{level} missing Paris bank slate roofs"
            );
        }
    }
}
