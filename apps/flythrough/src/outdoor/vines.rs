//! Vines under the hills' lips: the testbed's anchor rule for the engine's decoration pass
//! ([`DecoratedSource`], ADR-0097), hanging the engine's seeded strands
//! ([`svet_world::prefab::build::strand`]) where a ledge or an overhang has a drop under it.
//!
//! A **hanging point** is an air voxel `T` with air under it and an earth voxel ([`GRASS`] or
//! [`SOIL`], the surface's top [`super::SOIL_DEPTH`] + 1 voxels: no cavern wall, which is
//! rock) `L` beside it across a side face: `L` is a lip toward `T`
//! ([`svet_world::decorate::Neighborhood::lip`]). Of a vertical face's lips only the top one hangs a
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
//! [`VINE_REACH`]. The pass seeks the anchors from the hanging points: the rule declares the
//! tops as its sites ([`Decoration::SITE_OFFSETS`]), and its site test is the hanging point's
//! own (air at `T` and the two voxels under it, the hash, a top lip beside it), which every
//! vine's top passes. The rule never changes a voxel's material ([`Decoration::decide`] returns
//! it) and the coarse grid runs no anchors, so [`Vined`] answers the far field from the inner
//! source's coarse path directly, cell for cell what the decorated coarse path would give.

use std::sync::Arc;

use svet_world::hash::{hash3, mix64};
use svet_world::prefab::build::{blob, sprinkle, strand};
use svet_world::{
    AIR, ChunkCoord, MaterialId, Prefab, PrefabRegistry, Rot, VoxelCoord, WorldSource,
    decorate::DecoratedSource, decorate::Decoration, decorate::Halo, decorate::Neighborhood,
    decorate::Present, decorate::Reads, decorate::Turns, layout::Chunk, lod::ClipCoord,
    lod::ClipFill, lod::MipRule,
};

use super::{GRASS, LEAF, LEAF_2, LEAF_3, SOIL};

/// The vines' row: the trees' first leaf row.
pub const VINE: MaterialId = LEAF;
/// The shortest drop that hangs a vine, in voxels (a riser of at least this).
pub const VINE_MIN: u32 = 3;
/// The longest vine, in voxels: a longer drop hangs one this long.
pub const VINE_MAX: u32 = 16;
/// A vine steps sideways at most once in this many voxels.
pub const VINE_DRIFT: u8 = 2;
/// Strands per length, hashed at the hanging point.
pub const VINE_VARIANTS: usize = 4;
/// One hanging point in this many hangs a vine, hashed.
pub const VINE_ODDS: u64 = 4;
/// The rule's reach: a strand's box is `VINE_MAX` tall and `2m + 1 <= ACROSS + 1` wide
/// over its anchor, and the rule reads one voxel under it and, beside and over its top, up to
/// `VINE_MAX` over the anchor.
pub const VINE_REACH: u8 = VINE_MAX as u8;

/// The widest strand's box less one, `2m` at `m = (VINE_MAX - 1) / VINE_DRIFT`: the rule's
/// read box across.
const ACROSS: i8 = 2 * ((VINE_MAX - 1) / VINE_DRIFT as u32) as i8;

const LENGTHS: usize = (VINE_MAX - VINE_MIN + 1) as usize;
/// The tops of the strands of every length, from [`VINE_MIN`]: the rule's sites.
const TOPS: [[i8; 3]; LENGTHS] = {
    let mut t = [[0; 3]; LENGTHS];
    let mut i = 0;
    while i < LENGTHS {
        let top = Vines::top(VINE_MIN + i as u32);
        // A top is at most (ACROSS / 2, ACROSS / 2, VINE_MAX - 1), inside VINE_REACH.
        t[i] = [top[0] as i8, top[1] as i8, top[2] as i8];
        i += 1;
    }
    t
};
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
    /// These vines with the presence pre-test off ([`DecoratedSource::without_pretest`]): the
    /// same chunks, for the tests of [`Vines`]' `skips`.
    pub fn without_pretest(self) -> Self {
        Vined(self.0.without_pretest())
    }

    /// These vines with their anchors searched at every voxel
    /// ([`DecoratedSource::without_sites`]): the same chunks, for the tests of [`Vines`]' sites.
    pub fn without_sites(self) -> Self {
        Vined(self.0.without_sites())
    }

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

/// Whether a side of the voxel at offset `t` is the top lip of a face of earth: the voxel
/// beside it is grass or soil, and the face does not continue up (that voxel's upper
/// neighbour solid while `t`'s is air).
fn top_lip(n: &Neighborhood<'_>, t: [i32; 3]) -> bool {
    SIDES.iter().any(|&[dx, dy]| {
        let l = [t[0] - dx, t[1] - dy, t[2]];
        ground(n.get(l))
            && !(n.get([l[0], l[1], l[2] + 1]) != AIR && n.get([t[0], t[1], t[2] + 1]) == AIR)
    })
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

    /// The longest strand of drift `m`: the largest `h <= VINE_MAX` with `(h - 1) / VINE_DRIFT
    /// == m`.
    fn last_of_drift(m: i32) -> u32 {
        ((m as u32 + 1) * u32::from(VINE_DRIFT)).min(VINE_MAX)
    }

    /// The top of a strand of length `h` relative to its anchor: `(m, m, h - 1)`.
    pub const fn top(h: u32) -> [i32; 3] {
        let m = ((h - 1) / VINE_DRIFT as u32) as i32;
        [m, m, h as i32 - 1]
    }

    /// The strand (its id) anchored at `n`'s voxel with its top at `t` (an offset), length
    /// `h`, when `t` is a hanging point whose vine is that long and hangs (the module's doc),
    /// given that the column under `t` is a drop of `h`: `t` and the `h - 1` voxels under it
    /// air, and the voxel under those solid unless `h` is [`VINE_MAX`].
    fn hang(&self, n: &Neighborhood<'_>, h: u32, t: [i32; 3]) -> Option<u64> {
        let v = n.at().0;
        let world_t = [0, 1, 2].map(|k| v[k] + t[k]);
        let hash = hash3(self.seed ^ VINE_SALT, world_t);
        if !hash.is_multiple_of(VINE_ODDS) {
            return None;
        }
        if !top_lip(n, t) {
            return None;
        }
        let i = (h - VINE_MIN) as usize;
        let k = ((hash >> 32) % VINE_VARIANTS as u64) as usize;
        let (id, cells) = &self.strands[i][k];
        cells.iter().all(|&c| n.get(c) == AIR).then_some(*id)
    }
}

impl Decoration for Vines {
    const REACH: u8 = VINE_REACH;
    /// One voxel under a strand's bottom and beside its top; across, the strand's box
    /// (`2m + 1 <= ACROSS + 1` wide, its cells read to see they are air); up, the top
    /// (`h - 1`) and the voxel over it.
    const READS: Reads = Reads::new([-1, -1, -1], [ACROSS, ACROSS, VINE_REACH as i8]);
    const TURNS: Turns = Turns::None;
    /// A vine's top over its anchor, for every length.
    const SITE_OFFSETS: &'static [[i8; 3]] = &TOPS;
    /// The top, the two voxels under it, its sides and the voxels over those.
    const SITE_READS: Reads = Reads::new([-1, -1, -2], [1, 1, 1]);

    /// No vine hangs without air for its top and grass or soil for its lip.
    fn skips(&self, present: Present) -> bool {
        !present.has(AIR) || !(present.has(GRASS) || present.has(SOIL))
    }

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }

    /// A hanging point that hangs a vine of at least [`VINE_MIN`]: air at the voxel and the
    /// two under it, a top lip beside it, and the hash; the cheapest reads first.
    fn site(&self, n: &Neighborhood<'_>) -> bool {
        n.material() == AIR
            && n.get([0, 0, -1]) == AIR
            && n.get([0, 0, -2]) == AIR
            && top_lip(n, [0, 0, 0])
            && hash3(self.seed ^ VINE_SALT, n.at().0).is_multiple_of(VINE_ODDS)
    }

    /// The strand whose minimum corner is `v`, trying each length's top offset
    /// ([`Vines::top`]) from the shortest. The cheapest test runs first: lengths that share a
    /// drift `m` share the column `(m, m)` over `v`, read once for the voxel under it and its
    /// air run up, so a length whose column is no drop of it is passed over before the hash.
    fn anchors(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        let mut column = None;
        for h in VINE_MIN..=VINE_MAX {
            let t = Self::top(h);
            let m = t[0];
            let (floor, run) = match column {
                Some((cm, floor, run)) if cm == m => (floor, run),
                _ => {
                    let floor = n.get([m, m, -1]) != AIR;
                    // The air run is read only where some length of this drift can use it.
                    let last = Self::last_of_drift(m);
                    let run = if floor || last == VINE_MAX {
                        (0..last as i32)
                            .take_while(|&z| n.get([m, m, z]) == AIR)
                            .count() as u32
                    } else {
                        0
                    };
                    column = Some((m, floor, run));
                    (floor, run)
                }
            };
            if (h < VINE_MAX && !floor) || run < h {
                continue;
            }
            if let Some(id) = self.hang(n, h, t) {
                return Some((id, Rot::default()));
            }
        }
        None
    }
}

/// The free-standing growth for the scatter (ADR-0091) to place, not placed here: a clump
/// ([`blob`] of radii (6, 6, 4), roughness 0, [`LEAF_2`]) and a patch ([`sprinkle`] of 24 over
/// 12 by 12, [`LEAF_3`]; the outdoor rows have no flower row yet), seeded by `seed`.
pub fn items(seed: u64) -> [Arc<Prefab>; 2] {
    let s = mix64(seed ^ ITEM_SALT);
    [
        Arc::new(blob(s, [6, 6, 4], 0, LEAF_2)),
        Arc::new(sprinkle(s ^ 1, [12, 12], 24, LEAF_3)),
    ]
}
