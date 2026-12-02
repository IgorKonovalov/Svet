//! Vines under the hills' lips: the testbed's anchor rule for the engine's decoration pass
//! ([`DecoratedSource`], ADR-0097), hanging the engine's seeded strands
//! ([`svet_world::prefab::build::strand`]) where a ledge or an overhang has a drop under it.
//!
//! A **hanging point** is an air voxel `T` with air under it and an earth voxel ([`GRASS`] or
//! [`SOIL`], the surface's top [`super::SOIL_DEPTH`] + 1 voxels: no cavern wall, which is
//! rock) `L` beside it across a side face: `L` is a lip toward `T`
//! ([`svet_world::Neighbourhood::lip`]). Of a vertical face's lips only the top one hangs a
//! vine: `T` qualifies unless the voxel over `L` is solid and the voxel over `T` air (the face
//! continues up). The drop is the air run from `T` down, `T` included; a point with a
//! drop of at least [`VINE_MIN`] hangs a vine on one in [`VINE_ODDS`] (hashed at `T`), of
//! length `min(VINE_MAX, drop)`, one of [`VINE_VARIANTS`] strands of that length (hashed),
//! when every voxel of the strand is air.
//!
//! A strand of length `h` has its top at local `(m, m, h - 1)`, `m = (h - 1) / VINE_DRIFT`
//! ([`svet_world::prefab::build::strand`]), and an anchored prefab's minimum corner sits at
//! its anchor, so the rule at voxel `v` tries each length `h` with `T = v + (m, m, h - 1)`:
//! a point has one length, so it is found from exactly one `v`. Every offset read stays in
//! [`VINE_REACH`]. The rule never changes a voxel's material ([`Decoration::decide`] returns
//! it) and the coarse grid runs no anchors, so [`Vined`] answers the far field from the inner
//! source's coarse path directly, cell for cell what the decorated coarse path would give.

use std::sync::Arc;

use svet_world::hash::{hash3, mix64};
use svet_world::prefab::build::{blob, sprinkle, strand};
use svet_world::{
    AIR, Chunk, ChunkCoord, ClipCoord, ClipFill, DecoratedSource, Decoration, Halo, MaterialId,
    MipRule, Neighbourhood, Prefab, PrefabRegistry, Reads, Rot, Turns, VoxelCoord, WorldSource,
};

use super::{GRASS, LEAF, LEAF_2, LEAF_3, SOIL};

/// The vines' row: the trees' first leaf row.
pub const VINE: MaterialId = LEAF;
/// The shortest drop that hangs a vine, in voxels (a riser of at least this).
pub const VINE_MIN: u32 = 3;
/// The longest vine, in voxels: a longer drop hangs one this long.
pub const VINE_MAX: u32 = 16;
/// A vine steps sideways at most once in this many voxels.
pub const VINE_DRIFT: u8 = 3;
/// Strands per length, hashed at the hanging point.
pub const VINE_VARIANTS: usize = 4;
/// One hanging point in this many hangs a vine, hashed.
pub const VINE_ODDS: u64 = 4;
/// The rule's reach: a strand's box is `VINE_MAX` tall and `2m + 1 <= 11` wide over its
/// anchor, and the rule reads one voxel under it and, beside and over its top, up to
/// `VINE_MAX` over the anchor.
pub const VINE_REACH: u8 = VINE_MAX as u8;

const LENGTHS: usize = (VINE_MAX - VINE_MIN + 1) as usize;
const VINE_SALT: u64 = 0x7144_E000_0000_0000;
const STRAND_SALT: u64 = 0x57A4_0000_0000_0000;
const ITEM_SALT: u64 = 0x17E4_0000_0000_0000;

/// The four side faces' offsets.
const SIDES: [[i32; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

/// The hills (or any source over the outdoor rows) with vines under their lips: full-detail
/// chunks through the decoration pass, the coarse path the inner source's own.
#[derive(Clone, Debug)]
pub struct Vined<S>(DecoratedSource<S, Vines>);

/// `inner` with [`Vines`] seeded by `seed`.
pub fn vined<S: WorldSource>(inner: S, seed: u64) -> Vined<S> {
    let (vines, table) = Vines::new(seed);
    let pass = DecoratedSource::new(inner, vines, seed)
        .with_prefabs(table)
        .unwrap_or_else(|e| panic!("the vines fit the pass: {e}"));
    Vined(pass)
}

impl<S> Vined<S> {
    /// The decoration pass: its inner source, rule, prefab table and margin.
    pub fn pass(&self) -> &DecoratedSource<S, Vines> {
        &self.0
    }
}

impl<S: WorldSource> WorldSource for Vined<S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.0.chunk(coord, out);
    }

    fn halo(&self, out: &mut Halo) {
        self.0.halo(out);
    }

    /// The inner source's: the vines decide no cell and anchor nothing on the coarse grid.
    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.0.inner().coarse_chunk(at, rule, out)
    }

    /// The inner source's, as [`Vined`]'s `coarse_chunk`.
    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        self.0.inner().coarse_halo(at, rule, out)
    }
}

/// Whether `m` is earth a vine hangs from.
fn ground(m: MaterialId) -> bool {
    m == GRASS || m == SOIL
}

/// The strand of length `VINE_MIN + i` and variant `k` of `seed`.
fn vine_strand(seed: u64, i: usize, k: usize) -> Prefab {
    let h = VINE_MIN + i as u32;
    let s = mix64(seed ^ STRAND_SALT ^ ((i as u64) << 8) ^ k as u64);
    strand(s, h, VINE_DRIFT, VINE)
}

/// The anchor rule: a strand under a hanging point (the module's doc).
#[derive(Clone, Debug)]
pub struct Vines {
    seed: u64,
    /// Per length from [`VINE_MIN`] and variant, the strand's id and its written voxels as
    /// offsets from its minimum corner.
    strands: Vec<[(u64, Vec<[i32; 3]>); VINE_VARIANTS]>,
}

impl Vines {
    /// The rule of `seed` and the table of its strands.
    pub fn new(seed: u64) -> (Self, PrefabRegistry) {
        let mut table = PrefabRegistry::new();
        let strands = (0..LENGTHS)
            .map(|i| {
                std::array::from_fn(|k| {
                    let p = vine_strand(seed, i, k);
                    let s = p.size().map(|v| v as i32);
                    let mut cells = Vec::new();
                    for z in 0..s[2] {
                        for y in 0..s[1] {
                            for x in 0..s[0] {
                                if p.get([x, y, z]).is_some() {
                                    cells.push([x, y, z]);
                                }
                            }
                        }
                    }
                    let id = table
                        .register(Arc::new(p))
                        .unwrap_or_else(|e| panic!("a vine's id collides: {e:?}"));
                    (id, cells)
                })
            })
            .collect();
        (Self { seed, strands }, table)
    }

    /// The top of a strand of length `h` relative to its anchor: `(m, m, h - 1)`.
    pub fn top(h: u32) -> [i32; 3] {
        let m = ((h - 1) / u32::from(VINE_DRIFT)) as i32;
        [m, m, h as i32 - 1]
    }

    /// The strand (its id) anchored at `n`'s voxel with its top at `t` (an offset), length
    /// `h`, when `t` is a hanging point whose vine is that long and hangs (the module's doc).
    fn hang(&self, n: &Neighbourhood<'_>, h: u32, t: [i32; 3]) -> Option<u64> {
        let at = |dz: i32| n.get([t[0], t[1], t[2] - dz]);
        if at(0) != AIR || at(1) != AIR {
            return None;
        }
        let v = n.at().0;
        let world_t = [0, 1, 2].map(|k| v[k] + t[k]);
        let hash = hash3(self.seed ^ VINE_SALT, world_t);
        if !hash.is_multiple_of(VINE_ODDS) {
            return None;
        }
        let lip = SIDES.iter().any(|&[dx, dy]| {
            let l = [t[0] - dx, t[1] - dy, t[2]];
            ground(n.get(l))
                && !(n.get([l[0], l[1], l[2] + 1]) != AIR && n.get([t[0], t[1], t[2] + 1]) == AIR)
        });
        if !lip {
            return None;
        }
        let h = h as i32;
        if (2..h).any(|k| at(k) != AIR) {
            return None;
        }
        if h < VINE_MAX as i32 && at(h) == AIR {
            return None;
        }
        let i = (h as u32 - VINE_MIN) as usize;
        let k = ((hash >> 32) % VINE_VARIANTS as u64) as usize;
        let (id, cells) = &self.strands[i][k];
        cells.iter().all(|&c| n.get(c) == AIR).then_some(*id)
    }
}

impl Decoration for Vines {
    const REACH: u8 = VINE_REACH;
    /// One voxel under a strand's bottom and beside its top; across, the strand's box
    /// (`2m + 1 <= 11` wide, its cells read to see they are air); up, the top (`h - 1`) and
    /// the voxel over it.
    const READS: Reads = Reads::new([-1, -1, -1], [10, 10, VINE_REACH as i8]);
    const TURNS: Turns = Turns::None;

    fn decide(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }

    /// The strand whose minimum corner is `v`, trying each length's top offset
    /// ([`Vines::top`]) from the shortest.
    fn anchors(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        (VINE_MIN..=VINE_MAX)
            .find_map(|h| self.hang(n, h, Self::top(h)))
            .map(|id| (id, Rot::default()))
    }
}

/// The free-standing growth for the scatter (ADR-0091) to place, not placed here: a clump
/// ([`blob`] of radii (6, 6, 4), roughness 48, [`LEAF_2`]) and a patch ([`sprinkle`] of 24 over
/// 12 by 12, [`LEAF_3`]; the outdoor rows have no flower row yet), seeded by `seed`.
pub fn items(seed: u64) -> [Arc<Prefab>; 2] {
    let s = mix64(seed ^ ITEM_SALT);
    [
        Arc::new(blob(s, [6, 6, 4], 48, LEAF_2)),
        Arc::new(sprinkle(s ^ 1, [12, 12], 24, LEAF_3)),
    ]
}
