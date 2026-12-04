//! A demo world on the engine: a seeded canyon of terraced cliffs with lakes and ruins, every
//! voxel an integer function of the seed and the voxel coordinate. The engine sees a
//! [`svet_world::WorldSource`], voxels and material rows; the world's rules live here.
//!
//! [`canyon`] is the terrain and its lakes, [`ruins`] a structure's voxel rule, [`sites`] what
//! each region of the site lattice holds and the ground its structures flatten.
//! [`RuinsSource`] is the source and [`overgrowth`] its decoration rules ([`overgrown`] wraps
//! the source in them); [`materials`] the demo's own table (air, then its rows);
//! [`preview`] draws a source's height, slope and a material slice as images without a GPU;
//! [`RuinsSource::shot`] names the cameras a viewer starts at.

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

pub mod canyon;
pub mod overgrowth;
pub mod preview;
pub mod ruins;
pub mod sites;

pub use canyon::{Canyon, CanyonShape, Column, Columns, Lake, ROW_NAMES, Rows};
pub use overgrowth::{Moss, Overgrown, Stain, overgrown};
pub use ruins::{Kind, MAX_HEIGHT, Structure};
pub use sites::{MAX_WADE, Site, Sites};

use svet_assets::MaterialFile;
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, MaterialTable, WorldSource,
    decorate::Halo, layout::Brick, layout::CHUNK_BRICKS, layout::Chunk, layout::brick_of_slot,
    lod::ClipCoord, lod::ClipFill, lod::MipRule,
};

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
/// canyon's floor looking down along it, and high over a lake from afar.
pub const SHOT_NAMES: [&str; 3] = ["lake", "canyon", "overlook"];

/// A named camera: the eye voxel and the voxel it looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub name: &'static str,
    pub eye: [i32; 3],
    pub target: [i32; 3],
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

    /// The site of the region holding column `(x, y)`; with [`RuinsSource::ruins`] off, its
    /// lake alone.
    pub fn site(&self, x: i32, y: i32) -> Site {
        self.sites().site(x, y).clone()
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

    /// The material of voxel `p`: a structure's stone, else the column's.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        let site = self.site(p[0], p[1]);
        if site.ruin(p) {
            return self.rows.stone;
        }
        let m = site
            .column(&self.canyon, p[0], p[1])
            .material(p[2], &self.rows);
        let floor = self.canyon.rock_floor([p[0], p[1]], [p[0], p[1]]);
        self.canyon.rock(m, p[2], floor, &self.rows)
    }

    /// The shot named `name` ([`SHOT_NAMES`]), placed by the first lake site
    /// ([`Canyon::first_lake`]); `None` for another name or a seed without a lake near the
    /// origin.
    pub fn shot(&self, name: &str) -> Option<Shot> {
        let name = SHOT_NAMES.into_iter().find(|&n| n == name)?;
        let lake = self.canyon.first_lake()?;
        let [cx, cy] = lake.center;
        let center = [cx, cy, lake.level];
        let surface = |x: i32, y: i32| self.sites().top(x, y);
        let shot = |eye, target| Shot { name, eye, target };
        if let CanyonShape::Carved { .. } = self.canyon.shape {
            return Some(self.carved_shot(name, &lake, shot));
        }
        Some(match name {
            "lake" => {
                let x = cx + lake.radius + 150;
                shot([x, cy, surface(x, cy).max(lake.level) + 80], center)
            }
            "canyon" => {
                // The first column on the channel's floor along +x from the lake, dry.
                let floor = (0..2 * canyon::REGION / 4)
                    .map(|i| [cx + lake.radius + canyon::BERM + 4 * i, cy])
                    .find(|&[x, y]| {
                        let c = self.canyon.column(x, y);
                        self.canyon.channel(x, y).1 && c.water == c.ground
                    });
                match floor {
                    Some([x, y]) => {
                        let g = surface(x, y);
                        shot([x - 300, y - 300, g + 250], [x, y, g])
                    }
                    None => shot([cx - 300, cy - 300, lake.level + 250], center),
                }
            }
            _ => shot([cx - 1500, cy - 1500, lake.level + 700], center),
        })
    }

    /// [`RuinsSource::shot`] on a `Carved` canyon, whose first lake lies on the basin's floor
    /// near its middle: `lake` as on the other shapes; `canyon` 40 m east of the lake's rim,
    /// 15 m over the lowest column within 60 m north or south, looking 80 m on east;
    /// `overlook` from the rim 230 m south-west of the lake and 50 m over the plateau.
    fn carved_shot(
        &self,
        name: &'static str,
        lake: &Lake,
        shot: impl Fn([i32; 3], [i32; 3]) -> Shot,
    ) -> Shot {
        let [cx, cy] = lake.center;
        let mut sites = self.sites();
        match name {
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
            _ => shot(
                [cx - 800, cy - 2200, canyon::BASE_Z + 500],
                [cx, cy, lake.level],
            ),
        }
    }

    /// The sites of the regions `regions` names, each built once, for a pass over a box's
    /// columns (the far path's, the halo's); with [`RuinsSource::ruins`] off, their lakes
    /// alone.
    fn far_sites(&self, regions: impl Iterator<Item = [i32; 2]>) -> Vec<Site> {
        let mut sites: Vec<Site> = Vec::new();
        for r in regions {
            if sites.iter().all(|s| s.region != r) {
                let mut site = self.canyon.site(r);
                if !self.ruins {
                    site.structures.clear();
                }
                sites.push(site);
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
                    column: site.column(&self.canyon, t[0], t[1]),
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
                    column: site.column(&self.canyon, x, y),
                    ruin: site.structures.iter().find(|s| s.flattens(x, y)).copied(),
                    rock: floors.at(&self.canyon, [x, y]),
                });
            }
        }
        out
    }

    /// The far path's cell at cell height `cz` (cells of `e` voxels) over `col`: stone where
    /// the column's structure holds the test voxel, else [`Column::coarse`].
    pub fn far_cell(&self, col: &FarColumn, cz: i32, e: i32) -> MaterialId {
        let zl = cz * e;
        if let Some(s) = &col.ruin
            && s.solid(col.test[0], col.test[1], zl + e / 2 - 1)
        {
            return self.rows.stone;
        }
        let m = col.column.coarse(zl, e, &self.rows);
        self.canyon
            .rock(m, col.column.coarse_z(zl, e), col.rock, &self.rows)
    }

    /// The coarse brick of 8³ cells of `e` voxels whose lowest cell height is `cz0`, its cell
    /// columns `cols` (x fastest): air when every cell's test voxel is over every column's
    /// surface and structure, stone when every cell lies under every column's top solid cell
    /// and sand, else [`RuinsSource::far_cell`] per cell.
    fn far_brick(&self, cols: &[FarColumn; 64], cz0: i32, e: i32) -> Brick {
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
        Brick::from_fn(|l| self.far_cell(&cols[(l[0] + BRICK_EDGE * l[1]) as usize], cz0 + l[2], e))
    }

    /// The brick with minimum voxel `b`, the columns under it in `cols` (x fastest), the
    /// structures of `site` that reach it in `ruins`.
    fn brick(
        &self,
        b: [i32; 3],
        cols: &[Column; 64],
        site: &Site,
        ruins: &[usize],
        rock: i32,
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
            let at = |z| self.canyon.rock(self.rows.stone, z, rock, &self.rows);
            if top < rock || at(b[2]) == at(top) {
                return Brick::Uniform(at(top));
            }
        }
        Brick::from_fn(|l| {
            let p = [b[0] + l[0], b[1] + l[1], b[2] + l[2]];
            if ruins
                .iter()
                .any(|&i| site.structures[i].solid(p[0], p[1], p[2]))
            {
                return self.rows.stone;
            }
            let m = cols[(l[0] + BRICK_EDGE * l[1]) as usize].material(p[2], &self.rows);
            self.canyon.rock(m, p[2], rock, &self.rows)
        })
    }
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
                self.far_brick(&under, cmin[2] + bc[2] * BRICK_EDGE, e),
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
        let cols = self.far_columns_at(min, size);
        let w = size[0];
        let rows = self.rows;
        out.fill_with(|p| {
            let c = &cols[(p[0] - min[0] + w * (p[1] - min[1])) as usize];
            match &c.ruin {
                Some(s) if s.solid(p[0], p[1], p[2]) => rows.stone,
                _ => self
                    .canyon
                    .rock(c.column.material(p[2], &rows), p[2], c.rock, &rows),
            }
        });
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
        // A chunk lies inside one region (`canyon::REGION` is a multiple of its edge).
        let site = self.site(base[0], base[1]);
        let edge = CHUNK_EDGE as usize;
        let cols: Vec<Column> = (0..edge * edge)
            .map(|i| {
                let (x, y) = (base[0] + (i % edge) as i32, base[1] + (i / edge) as i32);
                site.column(&self.canyon, x, y)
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
            out.set_brick(slot, self.brick(b, &under, &site, &ruins, rock));
        }
    }
}
