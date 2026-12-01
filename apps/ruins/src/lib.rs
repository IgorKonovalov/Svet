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

pub mod canyon;
pub mod overgrowth;
pub mod preview;
pub mod ruins;
pub mod sites;

pub use canyon::{Canyon, Column, Columns, Lake, ROW_NAMES, Rows};
pub use overgrowth::{Moss, Overgrown, Stain, overgrown};
pub use ruins::{Kind, MAX_HEIGHT, Structure};
pub use sites::{MAX_WADE, Site, Sites};

use svet_assets::MaterialFile;
use svet_world::{
    AIR, BRICK_EDGE, BRICK_VOXELS, Brick, CHUNK_BRICKS, CHUNK_EDGE, Chunk, ChunkCoord, ClipCoord,
    ClipFill, Halo, MaterialId, MaterialTable, MipRule, WorldSource, brick_of_slot, index_in_brick,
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
        site.column(&self.canyon, p[0], p[1])
            .material(p[2], &self.rows)
    }

    /// The shot named `name` ([`SHOT_NAMES`]), placed by the first lake site
    /// ([`Canyon::first_lake`]); `None` for another name or a seed without a lake near the
    /// origin.
    pub fn shot(&self, name: &str) -> Option<Shot> {
        let name = SHOT_NAMES.into_iter().find(|&n| n == name)?;
        let lake = self.canyon.first_lake()?;
        let [cx, cy] = lake.centre;
        let centre = [cx, cy, lake.level];
        let surface = |x: i32, y: i32| self.sites().top(x, y);
        let shot = |eye, target| Shot { name, eye, target };
        Some(match name {
            "lake" => {
                let x = cx + lake.radius + 150;
                shot([x, cy, surface(x, cy).max(lake.level) + 80], centre)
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
                    None => shot([cx - 300, cy - 300, lake.level + 250], centre),
                }
            }
            _ => shot([cx - 1500, cy - 1500, lake.level + 700], centre),
        })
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
        col.column.coarse(zl, e, &self.rows)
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
        if (cz0 + BRICK_EDGE - 1) * e + off <= low - e.max(canyon::SAND_DEPTH) {
            return Brick::Uniform(self.rows.stone);
        }
        Brick::from_fn(|l| self.far_cell(&cols[(l[0] + BRICK_EDGE * l[1]) as usize], cz0 + l[2], e))
    }

    /// The brick with minimum voxel `b`, the columns under it in `cols` (x fastest), the
    /// structures of `site` that reach it in `ruins`.
    fn brick(&self, b: [i32; 3], cols: &[Column; 64], site: &Site, ruins: &[usize]) -> Brick {
        let mut v = [AIR; BRICK_VOXELS];
        match self.brick_voxels(b, cols, site, ruins, &mut v) {
            Some(m) => Brick::Uniform(m),
            None => Brick::from_fn(|l| v[index_in_brick(l)]),
        }
    }

    /// [`RuinsSource::brick`] without the encoding: the one material when the brick is all air
    /// over every column and structure or all stone under every column's sand, else `None`
    /// with its voxels written into `v` in brick order (they may still agree).
    fn brick_voxels(
        &self,
        b: [i32; 3],
        cols: &[Column; 64],
        site: &Site,
        ruins: &[usize],
        v: &mut [MaterialId; BRICK_VOXELS],
    ) -> Option<MaterialId> {
        let top = b[2] + BRICK_EDGE - 1;
        let (low, mut high) = cols.iter().fold((i32::MAX, i32::MIN), |(lo, hi), c| {
            (lo.min(c.ground - canyon::SAND_DEPTH), hi.max(c.surface()))
        });
        for &i in ruins {
            high = high.max(site.structures[i].top());
        }
        if b[2] > high {
            return Some(AIR);
        }
        if top <= low {
            return Some(self.rows.stone);
        }
        let mut i = 0;
        for lz in 0..BRICK_EDGE {
            let z = b[2] + lz;
            for ly in 0..BRICK_EDGE {
                for lx in 0..BRICK_EDGE {
                    let (x, y) = (b[0] + lx, b[1] + ly);
                    v[i] = if ruins.iter().any(|&r| site.structures[r].solid(x, y, z)) {
                        self.rows.stone
                    } else {
                        cols[(lx + BRICK_EDGE * ly) as usize].material(z, &self.rows)
                    };
                    i += 1;
                }
            }
        }
        None
    }

    /// The 64 columns of the brick column from `(x, y)` in `site` (x fastest).
    fn brick_columns(&self, site: &Site, x: i32, y: i32) -> [Column; 64] {
        std::array::from_fn(|i| {
            let (lx, ly) = ((i % 8) as i32, (i / 8) as i32);
            site.column(&self.canyon, x + lx, y + ly)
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
    /// `Uniform(AIR)` with no column read when the lowest cells' test voxels are over
    /// [`canyon::Z_HIGH`] plus [`MAX_HEIGHT`] (no ground, water or structure reaches there),
    /// `Uniform(stone)` when the highest cells' lie that far under [`canyon::Z_LOW`] that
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
        if z_first > canyon::Z_HIGH + MAX_HEIGHT {
            return ClipFill::Uniform(AIR);
        }
        if z_last <= canyon::Z_LOW - deep {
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
        if z_last <= low - deep {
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
    fn coarse_halo(&self, at: ClipCoord, _margin: u8, _rule: MipRule, out: &mut Halo) -> ClipFill {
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

    /// Direct: the bricks of the 8³ lattice that meet the box, each built as
    /// [`WorldSource::chunk`] builds it (a brick lies inside one region, its 64 columns read
    /// once for its whole column of bricks), written without the encoding; the sites of the
    /// regions the box meets built once.
    fn halo(&self, _coord: ChunkCoord, _margin: u8, out: &mut Halo) {
        let min = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return;
        }
        let lo = min.map(|c| c.div_euclid(BRICK_EDGE) * BRICK_EDGE);
        let hi = [0, 1, 2].map(|k| (min[k] + size[k] - 1).div_euclid(BRICK_EDGE) * BRICK_EDGE);
        let n = [0, 1, 2].map(|k| (hi[k] - lo[k] + BRICK_EDGE) as usize);
        let r0 = canyon::region_of(lo[0], lo[1]);
        let r1 = canyon::region_of(hi[0], hi[1]);
        let sites =
            self.far_sites((r0[1]..=r1[1]).flat_map(|y| (r0[0]..=r1[0]).map(move |x| [x, y])));
        let e = BRICK_EDGE as usize;
        let mut cover = vec![AIR; n[0] * n[1] * n[2]];
        let mut v = [AIR; BRICK_VOXELS];
        let mut ruins = Vec::new();
        for by in (0..n[1]).step_by(e) {
            for bx in (0..n[0]).step_by(e) {
                let (x, y) = (lo[0] + bx as i32, lo[1] + by as i32);
                let r = canyon::region_of(x, y);
                let site = sites
                    .iter()
                    .find(|s| s.region == r)
                    .expect("every region of the box is built");
                let cols = self.brick_columns(site, x, y);
                for bz in (0..n[2]).step_by(e) {
                    let b = [x, y, lo[2] + bz as i32];
                    ruins.clear();
                    ruins.extend(
                        (0..site.structures.len())
                            .filter(|&i| meets(&site.structures[i], b, BRICK_EDGE)),
                    );
                    let one = self.brick_voxels(b, &cols, site, &ruins, &mut v);
                    for lz in 0..e {
                        for ly in 0..e {
                            let row = bx + n[0] * (by + ly + n[1] * (bz + lz));
                            let dst = &mut cover[row..row + e];
                            match one {
                                Some(m) => dst.fill(m),
                                None => {
                                    let src = e * (ly + e * lz);
                                    dst.copy_from_slice(&v[src..src + e]);
                                }
                            }
                        }
                    }
                }
            }
        }
        out.fill_with(|p| {
            let l = [0, 1, 2].map(|k| (p[k] - lo[k]) as usize);
            cover[l[0] + n[0] * (l[1] + n[1] * l[2])]
        });
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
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
            out.set_brick(slot, self.brick(b, &under, &site, &ruins));
        }
    }
}
