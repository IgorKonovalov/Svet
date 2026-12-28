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

pub mod bays;
pub mod buttresses;
pub mod carpentry;
pub mod chapels;
pub mod facade;
pub mod fleche;
pub mod furnishings;
pub mod glass;
pub mod island;
pub mod piers;
pub mod plan;
pub mod roof;
pub mod sculptures;
pub mod shots;
pub mod tracery;
pub mod vaults;

pub use chapels::{CHAPEL_COUNT, ChapelGroup, ChapelSpec, chapels};
pub use glass::{GLASS_ROW_COUNT, RoseKind, RosePlate};
pub use island::{
    BANK_MAX_Z, GRAND_BRAS_WIDTH, GroundKind, LOWER_QUAY_Z, PARVIS_Z, PETIT_BRAS_WIDTH,
    QUAY_PARAPET_Z, SEINE_BED_MIN_Z, SEINE_WATER_Z, SUBSURFACE_UNIFORM_Z, SiteColumn, bank_quay_y,
    island_envelope_y, island_y_bounds, site_column, water_tint_corner,
};
pub use plan::{
    APSE_CX, APSE_CY, BAYS, BaySpec, BayZone, INTERIOR_LENGTH_VOXELS, NAVE_CLEAR_SPAN,
    NORTH_TOWER_WIDTH, SOUTH_TOWER_WIDTH, centerline_y,
};
pub use sculptures::{PrefabLibrary, RAW_PREFAB_ASSETS, SculptureManifest};
pub use shots::{SHOT_NAMES, Shot, shot};

use std::collections::BTreeSet;
use std::sync::Arc;

use svet_assets::MaterialFile;
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, MaterialTable, StampedSource, WorldSource,
    decorate::Halo, layout::Brick, layout::CHUNK_BRICKS, layout::Chunk, layout::brick_slot,
    lod::ClipCoord, lod::ClipFill, lod::MipRule,
};

/// Metric voxel edge of the Notre-Dame scene in meters (`5 cm` = `1 / 20 m`), as a rational
/// integer constant (`VOXELS_PER_METER = 20`) inside `notre-dame`.
pub const VOXELS_PER_METER: i32 = 20;

/// Vertical relief span in `5 cm` voxels across the cathedral and `96 m` crossing *fleche*
/// (`96.0 m` = `1,920` voxels), driving key-light far-field view sweeps.
pub const TOP_SPAN: i32 = 1920;

/// Built-in `.rig` material definitions for Notre-Dame and Ile de la Cite.
pub const MATERIALS: &str = include_str!("../assets/materials.txt");

/// Canonical named non-glass row names in [`MATERIALS`] order (`192` contiguous
/// `nd-glass-000`..`nd-glass-191` `TRANSLUCENT` stained-glass rows sit between `nd-lead-came`
/// and the Phase 2 sculpture/furnishing rows).
pub const ROW_NAMES: [&str; 33] = [
    "nd-ashlar",
    "nd-trim",
    "nd-plinth",
    "nd-cobble",
    "nd-quay",
    "nd-slate",
    "nd-park",
    "nd-water",
    "nd-oak-beam",
    "nd-oak-timber",
    "nd-oak-plank",
    "nd-lead-plate",
    "nd-lead-batten",
    "nd-lead-crest",
    "nd-gilt",
    "nd-lead-came",
    "nd-verdigris",
    "nd-verdigris-dark",
    "nd-bronze",
    "nd-organ-pipe",
    "nd-choir-oak",
    "nd-marble",
    "nd-wax",
    "nd-candle-flame",
    "nd-velvet",
    "nd-bark",
    "nd-bark-dark",
    "nd-leaf-1",
    "nd-leaf-2",
    "nd-leaf-3",
    "nd-willow-1",
    "nd-willow-2",
    "nd-willow-3",
];

/// Parses [`MATERIALS`] into a [`MaterialFile`].
pub fn material_file() -> MaterialFile {
    MaterialFile::parse(MATERIALS).unwrap_or_else(|e| panic!("notre-dame materials: {e}"))
}

/// Builds a standalone [`MaterialTable`] containing `AIR` followed by every row in [`MATERIALS`].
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
    pub oak_beam: MaterialId,
    pub oak_timber: MaterialId,
    pub oak_plank: MaterialId,
    pub lead_plate: MaterialId,
    pub lead_batten: MaterialId,
    pub lead_crest: MaterialId,
    pub gilt: MaterialId,
    pub lead_came: MaterialId,
    pub verdigris: MaterialId,
    pub verdigris_dark: MaterialId,
    pub bronze: MaterialId,
    pub organ_pipe: MaterialId,
    pub choir_oak: MaterialId,
    pub marble: MaterialId,
    pub wax: MaterialId,
    pub candle_flame: MaterialId,
    pub velvet: MaterialId,
    pub bark: MaterialId,
    pub bark_dark: MaterialId,
    pub leaf_1: MaterialId,
    pub leaf_2: MaterialId,
    pub leaf_3: MaterialId,
    pub willow_1: MaterialId,
    pub willow_2: MaterialId,
    pub willow_3: MaterialId,
    /// First [`MaterialId`] of `192` contiguous `TRANSLUCENT` stained-glass rows (`nd-glass-000`..`nd-glass-191`).
    pub glass_base: MaterialId,
}

impl Rows {
    /// Returns the [`MaterialId`] for stained-glass palette index `idx` (`0..192`).
    #[inline]
    pub const fn glass(self, idx: u8) -> MaterialId {
        self.glass_base + idx as MaterialId
    }

    /// Resolves every row of [`ROW_NAMES`] and all `192` contiguous `nd-glass-NNN` rows in `table`.
    pub fn from_table(table: &MaterialTable) -> Result<Self, String> {
        let find = |name: &str| -> Result<MaterialId, String> {
            (1..table.len())
                .map(|i| i as MaterialId)
                .find(|&id| table.get(id).is_some_and(|m| m.name == name))
                .ok_or_else(|| format!("notre-dame: missing material row `{name}`"))
        };
        let glass_base = find("nd-glass-000")?;
        for idx in 1..GLASS_ROW_COUNT {
            let expected = format!("nd-glass-{idx:03}");
            let id = glass_base + idx as MaterialId;
            let got = table.get(id).map(|m| m.name.as_str());
            if got != Some(expected.as_str()) {
                return Err(format!(
                    "notre-dame: stained-glass rows must be contiguous (`{expected}` expected at id {id}, found {got:?})"
                ));
            }
        }
        Ok(Self {
            ashlar: find("nd-ashlar")?,
            trim: find("nd-trim")?,
            plinth: find("nd-plinth")?,
            cobble: find("nd-cobble")?,
            quay: find("nd-quay")?,
            slate: find("nd-slate")?,
            park: find("nd-park")?,
            water: find("nd-water")?,
            oak_beam: find("nd-oak-beam")?,
            oak_timber: find("nd-oak-timber")?,
            oak_plank: find("nd-oak-plank")?,
            lead_plate: find("nd-lead-plate")?,
            lead_batten: find("nd-lead-batten")?,
            lead_crest: find("nd-lead-crest")?,
            gilt: find("nd-gilt")?,
            lead_came: find("nd-lead-came")?,
            verdigris: find("nd-verdigris")?,
            verdigris_dark: find("nd-verdigris-dark")?,
            bronze: find("nd-bronze")?,
            organ_pipe: find("nd-organ-pipe")?,
            choir_oak: find("nd-choir-oak")?,
            marble: find("nd-marble")?,
            wax: find("nd-wax")?,
            candle_flame: find("nd-candle-flame")?,
            velvet: find("nd-velvet")?,
            bark: find("nd-bark")?,
            bark_dark: find("nd-bark-dark")?,
            leaf_1: find("nd-leaf-1")?,
            leaf_2: find("nd-leaf-2")?,
            leaf_3: find("nd-leaf-3")?,
            willow_1: find("nd-willow-1")?,
            willow_2: find("nd-willow-2")?,
            willow_3: find("nd-willow-3")?,
            glass_base,
        })
    }
}

/// Per-chunk brick early-out counters returned by [`NotreDameSource::chunk_with_stats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChunkStats {
    /// Bricks (`0..=512`) emitted directly as `Brick::Uniform` in O(1) without per-voxel CSG.
    pub early_out_bricks: u32,
    /// Bricks (`0..=512`) whose canonical representation in `Chunk` is `Brick::Uniform`.
    pub uniform_bricks: u32,
    /// Total bricks in the chunk (`512`).
    pub total_bricks: u32,
}

impl ChunkStats {
    pub const fn all_early_out() -> Self {
        Self {
            early_out_bricks: CHUNK_BRICKS as u32,
            uniform_bricks: CHUNK_BRICKS as u32,
            total_bricks: CHUNK_BRICKS as u32,
        }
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

/// Pure parametric pull-evaluated base source beneath [`StampedSource`].
#[derive(Clone, Copy, Debug)]
struct NotreDameBase {
    rows: Rows,
}

/// Pull-evaluated `5 cm` Notre-Dame de Paris and Ile de la Cite [`WorldSource`], composing the
/// parametric Gothic shell, stained glass and island basin with shared `(Arc<Prefab>, Rot)`
/// `.vox` sculptures and liturgical furnishings via [`StampedSource`] (`ADR-0132`).
#[derive(Clone, Debug)]
pub struct NotreDameSource {
    pub seed: u64,
    pub rows: Rows,
    stamped: Arc<StampedSource<NotreDameBase>>,
    manifest: Arc<SculptureManifest>,
    stamped_chunks: Arc<BTreeSet<ChunkCoord>>,
}

#[derive(Clone, Copy)]
struct BrickColSummary {
    min_ground: i32,
    max_ground: i32,
    max_solid: i32,
    all_water: bool,
    any_quay: bool,
    any_bridge_or_bldg: bool,
}

impl BrickColSummary {
    #[inline]
    fn from_cols(cols: &[SiteColumn; 64]) -> Self {
        let mut s = Self {
            min_ground: i32::MAX,
            max_ground: i32::MIN,
            max_solid: i32::MIN,
            all_water: true,
            any_quay: false,
            any_bridge_or_bldg: false,
        };
        for c in cols {
            s.min_ground = s.min_ground.min(c.ground_z);
            s.max_ground = s.max_ground.max(c.ground_z);
            s.max_solid = s.max_solid.max(c.max_solid_z());
            if c.water_z <= c.ground_z {
                s.all_water = false;
            }
            s.any_quay |= c.ground_kind == GroundKind::Quay;
            if c.bridge_hi_z > c.bridge_lo_z || c.bldg_roof_z > c.ground_z {
                s.any_bridge_or_bldg = true;
            }
        }
        s
    }
}

#[derive(Clone, Copy)]
struct FarColSummary {
    min_ground: i32,
    max_solid: i32,
    any_quay: bool,
    any_bridge: bool,
}

impl FarColSummary {
    #[inline]
    fn from_cols(cols: &[(SiteColumn, [i32; 2]); 64]) -> Self {
        let mut s = Self {
            min_ground: i32::MAX,
            max_solid: i32::MIN,
            any_quay: false,
            any_bridge: false,
        };
        for (c, _) in cols {
            s.min_ground = s.min_ground.min(c.ground_z);
            s.max_solid = s.max_solid.max(c.max_solid_z());
            s.any_quay |= c.ground_kind == GroundKind::Quay || c.water_z > c.ground_z;
            s.any_bridge |= c.bridge_hi_z > c.bridge_lo_z;
        }
        s
    }
}

impl NotreDameSource {
    /// Creates a [`NotreDameSource`] writing `rows` with all bespoke `.vox` sculptures,
    /// liturgical furnishings and grown Ile de la Cite broadleaf/willow trees stamped via
    /// shared `(Arc<Prefab>, Rot)` placements.
    pub fn new(seed: u64, rows: Rows) -> Self {
        let manifest = Arc::new(sculptures::manifest(&rows));
        let mut placements = manifest.all_placements();
        placements.extend(island::park_and_quay_tree_placements(seed, &rows));
        let mut stamped_chunks = BTreeSet::new();
        for (prefab, origin, rot) in &placements {
            let sz = rot.apply_size(prefab.size());
            if sz.contains(&0) {
                continue;
            }
            let clo = origin.0.map(|v| v.div_euclid(CHUNK_EDGE));
            let chi = [0, 1, 2].map(|k| (origin.0[k] + sz[k] as i32 - 1).div_euclid(CHUNK_EDGE));
            for cz in clo[2]..=chi[2] {
                for cy in clo[1]..=chi[1] {
                    for cx in clo[0]..=chi[0] {
                        stamped_chunks.insert(ChunkCoord([cx, cy, cz]));
                    }
                }
            }
        }
        let stamped = Arc::new(StampedSource::new(NotreDameBase { rows }, placements));
        Self {
            seed,
            rows,
            stamped,
            manifest,
            stamped_chunks: Arc::new(stamped_chunks),
        }
    }

    /// Creates a standalone [`NotreDameSource`] over [`materials`].
    pub fn standalone(seed: u64) -> Self {
        let rows = Rows::from_table(&materials()).unwrap_or_else(|e| panic!("{e}"));
        Self::new(seed, rows)
    }

    /// Returns the categorized sculpture & furnishing placement manifest for inspection/testing.
    pub fn sculpture_manifest(&self) -> &SculptureManifest {
        &self.manifest
    }

    /// Named viewpoint `name` ([`SHOT_NAMES`]).
    pub fn shot(&self, name: &str) -> Option<Shot> {
        shots::shot(name)
    }

    /// Evaluates the exact `5 cm` voxel at `p = [x, y, z]` (including stamped sculptures and
    /// furnishings).
    #[inline]
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        let mut out = [AIR; 1];
        self.stamped.column([p[0], p[1]], p[2]..p[2] + 1, &mut out);
        out[0]
    }

    /// Evaluates `coord` into `out` and reports O(1) `Brick::Uniform` early-out counts.
    pub fn chunk_with_stats(&self, coord: ChunkCoord, out: &mut Chunk) -> ChunkStats {
        let base = NotreDameBase { rows: self.rows };
        if !self.stamped_chunks.contains(&coord) {
            return base.chunk_with_stats(coord, out);
        }
        self.stamped.chunk(coord, out);
        let uniform = out
            .bricks()
            .iter()
            .filter(|b| matches!(b, Brick::Uniform(_)))
            .count() as u32;
        ChunkStats {
            early_out_bricks: uniform,
            uniform_bricks: uniform,
            total_bricks: CHUNK_BRICKS as u32,
        }
    }
}

impl NotreDameBase {
    #[inline]
    fn coarse_cell(&self, col: &SiteColumn, vx: i32, vy: i32, cz: i32, e: i32) -> MaterialId {
        let zc = cz * e + e / 2 - 1;
        let pad = e / 2;
        if let Some(m) = bays::cathedral_at(vx, vy, zc, pad, &self.rows)
            && m != AIR
        {
            return m;
        }
        col.coarse_at(cz, e, &self.rows)
    }

    fn eval_brick(
        &self,
        b: [i32; 3],
        cols: &[SiteColumn; 64],
        sum: BrickColSummary,
        cath_mask: (bays::ZBandMask, bool),
    ) -> (Brick, bool) {
        let b_top = b[2] + BRICK_EDGE - 1;
        let touches_cath_above = cath_mask.0.intersects(bays::band_mask(b[2], b_top));
        let touches_cath_floor = cath_mask.1 && b[2] <= -1 && b_top >= -4;

        if b[2] > sum.max_solid && !touches_cath_above {
            return (Brick::Uniform(AIR), true);
        }
        if !sum.any_bridge_or_bldg && !touches_cath_above && !touches_cath_floor {
            if sum.all_water && b_top < sum.min_ground - 16 && b[2] >= SUBSURFACE_UNIFORM_Z {
                return (Brick::Uniform(self.rows.quay), true);
            }
            if !sum.all_water && !sum.any_quay && b_top <= sum.min_ground - 5 {
                return (Brick::Uniform(self.rows.plinth), true);
            }
            if sum.all_water && b[2] >= sum.max_ground && b_top < SEINE_WATER_Z {
                return (Brick::Uniform(self.rows.water), true);
            }
        }

        let check_cath = touches_cath_above || touches_cath_floor;
        let brick = Brick::from_fn(|l| {
            let x = b[0] + l[0];
            let y = b[1] + l[1];
            let z = b[2] + l[2];
            if check_cath && let Some(m) = bays::cathedral_at(x, y, z, 0, &self.rows) {
                return m;
            }
            let col = &cols[(l[0] + BRICK_EDGE * l[1]) as usize];
            col.material_at(x, y, z, &self.rows)
        });
        (brick, false)
    }

    /// Evaluates `coord` into `out` and reports O(1) `Brick::Uniform` early-out counts
    /// with zero heap allocations on stream workers.
    pub fn chunk_with_stats(&self, coord: ChunkCoord, out: &mut Chunk) -> ChunkStats {
        let base = coord.min_voxel().0;
        let far = [base[0] + CHUNK_EDGE - 1, base[1] + CHUNK_EDGE - 1];
        let top = base[2] + CHUNK_EDGE - 1;
        let (band_lo, band_hi) = island::site_z_band(base[0], far[0], base[1], far[1]);
        if base[2] > band_hi {
            for slot in 0..CHUNK_BRICKS {
                out.set_brick(slot, Brick::Uniform(AIR));
            }
            return ChunkStats::all_early_out();
        }
        if top < band_lo {
            for slot in 0..CHUNK_BRICKS {
                out.set_brick(slot, Brick::Uniform(self.rows.plinth));
            }
            return ChunkStats::all_early_out();
        }

        let mut stats = ChunkStats {
            early_out_bricks: 0,
            uniform_bricks: 0,
            total_bricks: CHUNK_BRICKS as u32,
        };
        for by in 0..8 {
            let y0 = base[1] + by * BRICK_EDGE;
            for bx in 0..8 {
                let x0 = base[0] + bx * BRICK_EDGE;
                let cm = bays::cathedral_z_bands_for_xy_box(
                    x0,
                    x0 + BRICK_EDGE - 1,
                    y0,
                    y0 + BRICK_EDGE - 1,
                    0,
                );
                let under: [SiteColumn; 64] =
                    std::array::from_fn(|i| site_column(x0 + (i as i32 % 8), y0 + (i as i32 / 8)));
                let sum = BrickColSummary::from_cols(&under);
                for bz in 0..8 {
                    let b = [x0, y0, base[2] + bz * BRICK_EDGE];
                    let (brick, early) = self.eval_brick(b, &under, sum, cm);
                    if early {
                        stats.early_out_bricks += 1;
                    }
                    if matches!(brick, Brick::Uniform(_)) {
                        stats.uniform_bricks += 1;
                    }
                    out.set_brick(brick_slot([bx, by, bz]), brick);
                }
            }
        }
        stats
    }

    fn far_columns(
        &self,
        min_cell_xy: [i32; 2],
        dim: [i32; 2],
        e: i32,
    ) -> Vec<(SiteColumn, [i32; 2])> {
        let off = e / 2 - 1;
        let mut out = Vec::with_capacity((dim[0] * dim[1]) as usize);
        for cy in 0..dim[1] {
            let vy = (min_cell_xy[1] + cy) * e + off;
            for cx in 0..dim[0] {
                let vx = (min_cell_xy[0] + cx) * e + off;
                out.push((site_column(vx, vy), [vx, vy]));
            }
        }
        out
    }

    fn far_brick(
        &self,
        cols: &[(SiteColumn, [i32; 2]); 64],
        sum: FarColSummary,
        cz0: i32,
        e: i32,
        cath_z_mask: bays::ZBandMask,
    ) -> Brick {
        let z_first = cz0 * e;
        let z_last_end = (cz0 + BRICK_EDGE) * e;
        let touches_cath = cath_z_mask.intersects(bays::band_mask(z_first, z_last_end));
        if z_first > sum.max_solid && !touches_cath {
            return Brick::Uniform(AIR);
        }
        if z_last_end <= sum.min_ground - 16 && !sum.any_quay && !sum.any_bridge && !touches_cath {
            return Brick::Uniform(self.rows.plinth);
        }

        Brick::from_fn(|l| {
            let (col, [vx, vy]) = &cols[(l[0] + BRICK_EDGE * l[1]) as usize];
            if touches_cath {
                self.coarse_cell(col, *vx, *vy, cz0 + l[2], e)
            } else {
                col.coarse_at(cz0 + l[2], e, &self.rows)
            }
        })
    }
}

const _: () = assert!(BRICK_EDGE == 8, "bricks are 8 x 8 x 8");

impl WorldSource for NotreDameSource {
    fn macro_surface(&self, xy: [i32; 2], _cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        Some(site_column(xy[0], xy[1]).macro_surface(&self.rows))
    }

    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.stamped.water_tint(chunk_xy)
    }

    fn direct_column(&self) -> bool {
        self.stamped.direct_column()
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        self.stamped.column(xy, z, out);
    }

    fn halo(&self, out: &mut Halo) {
        self.stamped.halo(out);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.stamped.coarse_chunk(at, rule, out)
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        self.stamped.coarse_halo(at, rule, out)
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.stamped.chunk(coord, out);
    }
}

impl WorldSource for NotreDameBase {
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
        let (cath_mask, cath_floor) =
            bays::cathedral_z_bands_for_xy_box(xy[0], xy[0], xy[1], xy[1], 0);
        let check_cath = !cath_mask.is_empty() || cath_floor;
        for (slot, zz) in out.iter_mut().zip(z) {
            if check_cath && let Some(m) = bays::cathedral_at(xy[0], xy[1], zz, 0, &self.rows) {
                *slot = m;
            } else {
                *slot = col.material_at(xy[0], xy[1], zz, &self.rows);
            }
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
        let (cath_mask, cath_floor) =
            bays::cathedral_z_bands_for_xy_box(min[0], far[0], min[1], far[1], 0);
        let check_cath = cath_mask.intersects(bays::band_mask(min[2], top))
            || (cath_floor && min[2] < 0 && top >= -4);
        let w = size[0];
        let mut cols = Vec::with_capacity((size[0] * size[1]) as usize);
        for y in min[1]..min[1] + size[1] {
            for x in min[0]..min[0] + size[0] {
                cols.push(site_column(x, y));
            }
        }
        let rows = self.rows;
        out.fill_with(|p| {
            if check_cath && let Some(m) = bays::cathedral_at(p[0], p[1], p[2], 0, &rows) {
                return m;
            }
            let col = &cols[(p[0] - min[0] + w * (p[1] - min[1])) as usize];
            col.material_at(p[0], p[1], p[2], &rows)
        });
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = at.cell_edge();
        let pad = e / 2;
        let off = e / 2 - 1;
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

        let (chunk_cath_mask, _) = bays::cathedral_z_bands_for_xy_box(x_lo, x_hi, y_lo, y_hi, pad);
        let chunk_touches_cath = chunk_cath_mask.intersects(bays::band_mask(z_first, z_last_end));
        let span = BRICK_EDGE * e;
        let mut uniform_first: Option<MaterialId> = None;
        let mut all_uniform = true;

        for by in 0..8 {
            let cy0 = cmin[1] + by * BRICK_EDGE;
            let by0 = cy0 * e;
            for bx in 0..8 {
                let cx0 = cmin[0] + bx * BRICK_EDGE;
                let bx0 = cx0 * e;
                let cm = if chunk_touches_cath {
                    bays::cathedral_z_bands_for_xy_box(
                        bx0,
                        bx0 + span - 1,
                        by0,
                        by0 + span - 1,
                        pad,
                    )
                    .0
                } else {
                    bays::ZBandMask::EMPTY
                };
                let under: [(SiteColumn, [i32; 2]); 64] = std::array::from_fn(|i| {
                    let vx = (cx0 + (i as i32 % 8)) * e + off;
                    let vy = (cy0 + (i as i32 / 8)) * e + off;
                    (site_column(vx, vy), [vx, vy])
                });
                let sum = FarColSummary::from_cols(&under);
                for bz in 0..8 {
                    let brick = self.far_brick(&under, sum, cmin[2] + bz * BRICK_EDGE, e, cm);
                    match brick {
                        Brick::Uniform(m) if all_uniform => match uniform_first {
                            None => uniform_first = Some(m),
                            Some(prev) if prev != m => all_uniform = false,
                            Some(_) => {}
                        },
                        _ => all_uniform = false,
                    }
                    out.set_brick(brick_slot([bx, by, bz]), brick);
                }
            }
        }
        match uniform_first.filter(|_| all_uniform) {
            Some(m) => ClipFill::Uniform(m),
            None => ClipFill::Cells,
        }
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
        let mut one = Some(self.coarse_cell(&cols[0].0, cols[0].1[0], cols[0].1[1], min[2], e));
        out.fill_with(|c| {
            let (col, [vx, vy]) = &cols[(c[0] - min[0] + w * (c[1] - min[1])) as usize];
            let m = self.coarse_cell(col, *vx, *vy, c[2], e);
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

        let _ = self.chunk_with_stats(coord, out);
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

        // Cathedral interior checker floor at `z = -1` and open nave air at `z = 0`.
        let nave_floor = src.material([400, 0, -1]);
        assert!(nave_floor == rows.ashlar || nave_floor == rows.trim);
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

        // chunk(), column() and halo() match material() voxel-for-voxel across river-quay
        // boundary (`cz = -2`) and deep subsurface (`cz = -5`, below `SUBSURFACE_UNIFORM_Z`) chunks.
        for coord in [ChunkCoord([-8, -16, -2]), ChunkCoord([-8, -16, -5])] {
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
            let sample_voxels = [
                [-600, 0, PARVIS_Z - e],
                [-460, -1360, SEINE_WATER_Z - e],
                [0, 2600, SEINE_WATER_Z - e],
                [-9600, -3200, 320],
                [8800, 4200, 320],
                [3400, 120, PARVIS_Z - e],
                [0, 0, 1500],
                [0, 0, -600],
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

    /// Plan 0202 Phase 1: `NotreDameSource::macro_surface` is deterministic and matches `L5`
    /// `coarse_chunk` elevations across Seine `LIQUID` channels and Parisian Left/Right Bank
    /// blocks within half an `L5` cell (`<= 16` voxels).
    #[test]
    fn macro_surface_matches_l5_coarse_chunk_on_banks_and_seine() {
        let src = NotreDameSource::standalone(1);
        let e: i32 = 32; // L5 cell edge (1.6 m at 5 cm voxels)
        let half = e / 2 - 1;
        let mut saw_land = false;
        let mut saw_seine = false;

        // Columns outside the cathedral footprint: Seine mid-channel (east & west), Left Bank,
        // Right Bank, and 15 km outer Paris basin.
        let samples: [[i32; 2]; 6] = [
            [-4_000, -1_500],   // Petit Bras Seine water
            [8_000, 1_800],     // Grand Bras Seine water
            [25_000, 0],        // Open eastern Seine
            [-5_000, -4_000],   // Left Bank urban block / street
            [6_000, 6_000],     // Right Bank urban block / street
            [300_000, 200_000], // 15 km outer Paris basin
        ];
        for [sx, sy] in samples {
            let cx_global = sx.div_euclid(e);
            let cy_global = sy.div_euclid(e);
            let vx = cx_global * e + half;
            let vy = cy_global * e + half;
            let ms = src
                .macro_surface([vx, vy], 320)
                .expect("NotreDameSource returns Some(MacroSurface)");
            assert_eq!(src.macro_surface([vx, vy], 320), Some(ms));
            assert_ne!(ms.material, AIR);

            let top_z = ms.liquid.map_or(ms.solid_z, |(lz, _)| lz.max(ms.solid_z));
            let chunk_x = cx_global.div_euclid(CHUNK_EDGE);
            let chunk_y = cy_global.div_euclid(CHUNK_EDGE);
            let lx = cx_global.rem_euclid(CHUNK_EDGE);
            let ly = cy_global.rem_euclid(CHUNK_EDGE);
            let cz_global = top_z.div_euclid(e);
            let chunk_z = cz_global.div_euclid(CHUNK_EDGE);

            let mut highest_non_air = i32::MIN;
            let mut highest_mat = AIR;
            for dz in -1..=1 {
                let at = ClipCoord::new(5, [chunk_x, chunk_y, chunk_z + dz]);
                let mut chunk = Chunk::default();
                let fill = src.coarse_chunk(at, MipRule::Half, &mut chunk);
                let clip = match fill {
                    ClipFill::Cells => svet_world::lod::ClipChunk::Cells(Box::new(chunk)),
                    ClipFill::Uniform(m) => svet_world::lod::ClipChunk::Uniform(m),
                    ClipFill::Unsupported => panic!("L5 must be supported"),
                };
                for lz in 0..CHUNK_EDGE {
                    let m = clip.cell([lx, ly, lz]);
                    if m != AIR {
                        let cell_top = ((chunk_z + dz) * CHUNK_EDGE + lz + 1) * e - 1;
                        if cell_top > highest_non_air {
                            highest_non_air = cell_top;
                            highest_mat = m;
                        }
                    }
                }
            }
            assert!(
                (top_z - highest_non_air).abs() <= e / 2,
                "at ({vx},{vy}): macro top_z={top_z}, L5 highest={highest_non_air}"
            );
            if let Some((lz, lm)) = ms.liquid {
                assert_eq!(lm, src.rows.water);
                assert_eq!(lz, SEINE_WATER_Z - 1);
                assert_eq!(highest_mat, src.rows.water);
                saw_seine = true;
            } else {
                saw_land = true;
            }
        }
        assert!(saw_land && saw_seine, "land={saw_land}, seine={saw_seine}");
    }
}
