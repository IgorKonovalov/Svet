//! A demo world on the engine: a seeded canyon of terraced cliffs with lakes and ruins, every
//! voxel an integer function of the seed and the voxel coordinate. The engine sees a
//! [`svet_world::WorldSource`], voxels and material rows; the world's rules live here.
//!
//! [`canyon`] is the terrain and its lakes, [`ruins`] a structure's voxel rule, [`sites`] what
//! each region of the site lattice holds and the ground its structures flatten.
//! [`RuinsSource`] is the source; [`materials`] the demo's own table (air, then its rows);
//! [`preview`] draws a source's height, slope and a material slice as images without a GPU;
//! [`RuinsSource::shot`] names the cameras a viewer starts at.

pub mod canyon;
pub mod preview;
pub mod ruins;
pub mod sites;

pub use canyon::{Canyon, Column, Columns, Lake, ROW_NAMES, Rows};
pub use ruins::{Kind, Structure};
pub use sites::{MAX_WADE, Site, Sites};

use svet_assets::MaterialFile;
use svet_world::{
    AIR, BRICK_EDGE, Brick, CHUNK_BRICKS, CHUNK_EDGE, Chunk, ChunkCoord, MaterialId, MaterialTable,
    WorldSource, brick_of_slot,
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

    /// The brick with minimum voxel `b`, the columns under it in `cols` (x fastest), the
    /// structures of `site` that reach it in `ruins`.
    fn brick(&self, b: [i32; 3], cols: &[Column; 64], site: &Site, ruins: &[usize]) -> Brick {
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
            return Brick::Uniform(self.rows.stone);
        }
        Brick::from_fn(|l| {
            let p = [b[0] + l[0], b[1] + l[1], b[2] + l[2]];
            if ruins
                .iter()
                .any(|&i| site.structures[i].solid(p[0], p[1], p[2]))
            {
                return self.rows.stone;
            }
            cols[(l[0] + BRICK_EDGE * l[1]) as usize].material(p[2], &self.rows)
        })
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
