//! A demo world on the engine: a seeded canyon of terraced cliffs with lakes, every voxel an
//! integer function of the seed and the voxel coordinate. The engine sees a
//! [`svet_world::WorldSource`], voxels and material rows; the world's rules live here.
//!
//! [`RuinsSource`] is the source; [`materials`] the demo's own table (air, then its rows);
//! [`preview`] draws a source's height, slope and a material slice as images without a GPU;
//! [`RuinsSource::shot`] names the cameras a viewer starts at.

pub mod canyon;
pub mod preview;

pub use canyon::{Canyon, Column, Columns, Lake, ROW_NAMES, Rows};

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
}

impl RuinsSource {
    pub fn new(seed: u64, rows: Rows) -> Self {
        Self {
            canyon: Canyon::new(seed),
            rows,
        }
    }

    /// The source over the demo's own table ([`materials`]).
    pub fn standalone(seed: u64) -> Self {
        let rows = Rows::from_table(&materials()).unwrap_or_else(|e| panic!("{e}"));
        Self::new(seed, rows)
    }

    pub fn seed(&self) -> u64 {
        self.canyon.seed
    }

    /// The material of voxel `p`.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        self.canyon.column(p[0], p[1]).material(p[2], &self.rows)
    }

    /// The shot named `name` ([`SHOT_NAMES`]), placed by the first lake site
    /// ([`Canyon::first_lake`]); `None` for another name or a seed without a lake near the
    /// origin.
    pub fn shot(&self, name: &str) -> Option<Shot> {
        let name = SHOT_NAMES.into_iter().find(|&n| n == name)?;
        let lake = self.canyon.first_lake()?;
        let [cx, cy] = lake.centre;
        let centre = [cx, cy, lake.level];
        let surface = |x: i32, y: i32| self.canyon.column(x, y).surface();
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

    /// The brick with minimum voxel `b`, the columns under it in `cols` (x fastest).
    fn brick(&self, b: [i32; 3], cols: &[Column; 64]) -> Brick {
        let top = b[2] + BRICK_EDGE - 1;
        let (low, high) = cols.iter().fold((i32::MAX, i32::MIN), |(lo, hi), c| {
            (lo.min(c.ground - canyon::SAND_DEPTH), hi.max(c.surface()))
        });
        if b[2] > high {
            return Brick::Uniform(AIR);
        }
        if top <= low {
            return Brick::Uniform(self.rows.stone);
        }
        Brick::from_fn(|l| {
            cols[(l[0] + BRICK_EDGE * l[1]) as usize].material(b[2] + l[2], &self.rows)
        })
    }
}

const _: () = assert!(BRICK_EDGE == 8, "a brick's columns are 8 x 8");

impl WorldSource for RuinsSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        let mut columns = Columns::new(&self.canyon);
        let edge = CHUNK_EDGE as usize;
        let cols: Vec<Column> = (0..edge * edge)
            .map(|i| columns.column(base[0] + (i % edge) as i32, base[1] + (i / edge) as i32))
            .collect();
        for slot in 0..CHUNK_BRICKS {
            let bc = brick_of_slot(slot);
            let o = [0, 1].map(|k| (bc[k] * BRICK_EDGE) as usize);
            let under: [Column; 64] = std::array::from_fn(|i| {
                let (lx, ly) = (i % 8, i / 8);
                cols[(o[0] + lx) + edge * (o[1] + ly)]
            });
            let b = [0, 1, 2].map(|k| base[k] + bc[k] * BRICK_EDGE);
            out.set_brick(slot, self.brick(b, &under));
        }
    }
}
