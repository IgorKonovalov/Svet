//! The overgrowth: the demo's rules for the engine's decoration pass ([`DecoratedSource`],
//! ADR-0097), so moss, spills, stains and tufts follow the canyon's and the ruins' shapes.
//!
//! - **Pass 1, [`Moss`]** (reads the canyon): a stone or sand voxel with [`SKY`] voxels of air
//!   straight above (an open top) becomes moss where the moss field ([`Moss::grows`], a
//!   [`ValueNoise`] over [`FIELD_CELL_LOG2`] cells) is over [`THRESHOLD`]. An air voxel
//!   beside a mossed top that is a lip (the voxel across and the one below that are air)
//!   becomes moss down to a hashed 1 to [`SPILL_MAX`] voxels from the lip's height: the
//!   spill.
//! - **Pass 2, [`Stain`]** (reads pass 1): a stone voxel with air across a side face becomes
//!   stain when moss lies within a hashed [`STAIN`] voxels above it in its column, through
//!   stone or sand only.
//! - **Anchors** (pass 1, full detail only): on one mossed top in [`TUFT_ODDS`], hashed, a
//!   foliage tuft ([`tufts`]) stands over it, the top under the footprint's minimum corner,
//!   when the voxels under its footprint are stone or sand and its box is air.
//! - **Vines** (pass 2's anchors, full detail only): a strand of the engine's
//!   ([`svet_world::prefab::build::strand`], [`vines`]) hangs from a **hanging point**: an air
//!   voxel `T` with air under it and, across a side face, a rock or moss voxel `L` that is a
//!   lip toward `T` (the top one of a face: not where the voxel over `L` is solid and the one
//!   over `T` air), or a rock or moss voxel straight over it (a ceiling: an arch, a lintel, an
//!   overhang). The drop is the air run from `T` down; a point with a drop of at least
//!   [`VINE_MIN`] hangs a vine on one in [`VINE_ODDS`] (hashed at `T`), `min(VINE_MAX, drop)`
//!   long, one of [`VINE_VARIANTS`] strands of that length, when every voxel of it is air.
//!
//! Every distance is in the [`Neighborhood`]'s units through [`Neighborhood::cells`], so the
//! same rules answer the far field's coarse grid, where a cell is the unit and the reach
//! shrinks to `max(1, REACH >> level)` cells; every offset a rule reads stays within it.
//! A rule's hash and the field take the decided voxel (on the coarse grid, the cell's minimum
//! voxel), or for a spill the lip's, so a lip's spill length is the same wherever it is read.

use std::sync::Arc;

use svet_world::hash::{ValueNoise, hash3, mix64};
use svet_world::prefab::build::strand;
use svet_world::{
    AIR, MaterialId, Prefab, PrefabRegistry, Rot, VoxelCoord, decorate::DecoratedSource,
    decorate::Decoration, decorate::Neighborhood, decorate::Present, decorate::Reads,
    decorate::Turns,
};

use crate::{Rows, RuinsSource};

/// The air an open top has straight above it, in voxels.
pub const SKY: u8 = 4;
/// The moss field's cell, as a power of two: 64 voxels (6.4 m), grouping sparse arid desert
/// scrub into natural pockets tucked onto rim terraces and talus seams.
pub const FIELD_CELL_LOG2: u32 = 6;
/// An open top is desert scrub where the field is over this (the field spans `-32768..=32767`);
/// leaves ~85-90% of open tops (and ~90-93% of visible canyon surface) as bare rock and sand.
pub const THRESHOLD: i64 = 6_500;
/// The longest spill under a mossed lip, in voxels; a lip's is 1 to this, hashed.
pub const SPILL_MAX: u8 = 3;
/// A stain's depth under moss in voxels, inclusive; a column's is hashed in it.
pub const STAIN: [u8; 2] = [3, 10];
/// One mossed top in this many anchors a desert scrub tuft, hashed.
pub const TUFT_ODDS: u64 = 32;
/// The tufts' radii: a tuft of radius `r` is `2r + 1` voxels across and `r + 1` tall.
pub const TUFT_RADII: [u32; 3] = [1, 2, 3];

/// The shortest drop that hangs a vine, in voxels.
pub const VINE_MIN: u32 = 3;
/// The longest vine, in voxels: pass 2's reach, as the strand's top and the voxel over it are
/// read from its anchor.
pub const VINE_MAX: u32 = STAIN[1] as u32;
/// A vine steps sideways at most once in this many voxels.
pub const VINE_DRIFT: u8 = 3;
/// Strands per length, hashed at the hanging point.
pub const VINE_VARIANTS: usize = 4;
/// One hanging point in this many hangs a sparse desert creeper vine, hashed.
pub const VINE_ODDS: u64 = 48;

/// Pass 1's reach: a spill reads its lip up to `SPILL_MAX - 1` above and the lip's sky over
/// that; a tuft reads its footprint up to its width.
const MOSS_REACH: u8 = SPILL_MAX - 1 + SKY;
const _: () = assert!(
    MOSS_REACH as u32 >= 2 * TUFT_RADII[2],
    "a tuft's footprint is in reach"
);

const FIELD_SALT: u64 = 0x0F1E_0000_0000_0000;
const SPILL_SALT: u64 = 0x5B11_0000_0000_0000;
const STAIN_SALT: u64 = 0x57A1_0000_0000_0000;
const TUFT_SALT: u64 = 0x70F7_0000_0000_0000;
const VINE_SALT: u64 = 0x7144_E000_0000_0000;
const STRAND_SALT: u64 = 0x57A4_0000_0000_0000;
/// Vine lengths, [`VINE_MIN`] to [`VINE_MAX`].
const LENGTHS: usize = (VINE_MAX - VINE_MIN + 1) as usize;
/// The widest strand's sideways steps: its box is `2 * DRIFT_MAX + 1` across.
const DRIFT_MAX: i8 = ((VINE_MAX - 1) / VINE_DRIFT as u32) as i8;
/// Each vine length's top offset from its anchor ([`Stain::vine_top`]), for
/// [`Decoration::SITE_OFFSETS`].
const VINE_TOPS: [[i8; 3]; LENGTHS] = {
    let mut t = [[0i8; 3]; LENGTHS];
    let mut i = 0;
    while i < LENGTHS {
        let h = VINE_MIN + i as u32;
        let m = ((h - 1) / VINE_DRIFT as u32) as i8;
        t[i] = [m, m, (h - 1) as i8];
        i += 1;
    }
    t
};

/// The four side faces' offsets.
const SIDES: [[i32; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

/// The demo world with its overgrowth: [`Moss`], then [`Stain`], with the [`tufts`] and the
/// [`vines`].
pub type Overgrown = DecoratedSource<RuinsSource, Moss, Stain>;

/// `source` with its overgrowth, seeded by its own seed.
pub fn overgrown(source: RuinsSource) -> Overgrown {
    let (seed, rows) = (source.seed(), source.rows);
    overgrown_over(source, seed, rows)
}

/// `inner`, a source over the demo's `rows`, with the overgrowth of `seed`: the passes and
/// the table of the [`tufts`] and the [`vines`].
pub fn overgrown_over<S>(inner: S, seed: u64, rows: Rows) -> DecoratedSource<S, Moss, Stain> {
    let (mut table, _) = tufts(rows.foliage);
    vines(seed, rows.foliage, &mut table);
    DecoratedSource::new(inner, Moss::new(seed, rows), seed)
        .then(Stain::new(seed, rows))
        .with_prefabs(table)
        .unwrap_or_else(|e| panic!("the tufts and the vines fit the pass: {e}"))
}

/// The strand of length `VINE_MIN + i` and variant `k` of `seed`, of `foliage`.
fn vine_strand(seed: u64, i: usize, k: usize, foliage: MaterialId) -> Prefab {
    let h = VINE_MIN + i as u32;
    let s = mix64(seed ^ STRAND_SALT ^ ((i as u64) << 8) ^ k as u64);
    strand(s, h, VINE_DRIFT, foliage)
}

/// The vines of `seed` in `foliage`, registered into `table`: per length from [`VINE_MIN`]
/// and variant, the strand's id and its written voxels as offsets from its minimum corner.
pub fn vines(seed: u64, foliage: MaterialId, table: &mut PrefabRegistry) -> Strands {
    (0..LENGTHS)
        .map(|i| {
            std::array::from_fn(|k| {
                let p = vine_strand(seed, i, k, foliage);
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
        .collect()
}

/// Per vine length from [`VINE_MIN`] and variant, the strand's id and its written voxels as
/// offsets from its minimum corner ([`vines`]).
pub type Strands = Vec<[(u64, Vec<[i32; 3]>); VINE_VARIANTS]>;

/// The tuft prefabs, one per [`TUFT_RADII`] entry, of `foliage`: a half ellipsoid of radius
/// `r` across and `r + 1` tall, its flat side down, the footprint's minimum corner at the
/// prefab's. Returns the table and the ids in [`TUFT_RADII`]'s order.
pub fn tufts(foliage: MaterialId) -> (PrefabRegistry, [u64; 3]) {
    let mut table = PrefabRegistry::new();
    let ids = TUFT_RADII.map(|r| {
        let d = 2 * r + 1;
        let (r, h) = (i64::from(r), i64::from(r) + 1);
        let prefab = Prefab::from_fn([d, d, h as u32], |l| {
            let [x, y, z] = l.map(i64::from);
            let (dx, dy) = (x - r, y - r);
            // (dx / r)^2 + (dy / r)^2 + (z / h)^2 <= 1, scaled by r^2 h^2.
            let inside = (dx * dx + dy * dy) * h * h + z * z * r * r <= r * r * h * h;
            inside.then_some(foliage)
        });
        table
            .register(Arc::new(prefab))
            .unwrap_or_else(|e| panic!("a tuft's id collides: {e:?}"))
    });
    (table, ids)
}

/// Whether `m` is ground the overgrowth grows on: rock or sand.
fn ground(rows: &Rows, m: MaterialId) -> bool {
    rows.is_rock(m) || m == rows.sand
}

/// Whether `present` holds a rock row.
fn has_rock(rows: &Rows, present: Present) -> bool {
    present.has(rows.stone) || rows.rock.iter().any(|&r| present.has(r))
}

/// Pass 1: moss on open tops, spills under mossed lips, tufts anchored on mossed tops.
#[derive(Clone, Copy, Debug)]
pub struct Moss {
    rows: Rows,
    seed: u64,
    field: ValueNoise,
    /// The [`tufts`]' ids, in [`TUFT_RADII`]'s order.
    tufts: [u64; 3],
}

impl Moss {
    pub fn new(seed: u64, rows: Rows) -> Self {
        Self {
            rows,
            seed,
            field: ValueNoise::new(seed ^ FIELD_SALT, FIELD_CELL_LOG2),
            tufts: tufts(rows.foliage).1,
        }
    }

    /// The moss field at voxel `p`.
    pub fn field(&self, p: [i32; 3]) -> i64 {
        self.field.sample(p)
    }

    /// Whether an open top at voxel `p` is moss: the field over [`THRESHOLD`].
    pub fn grows(&self, p: [i32; 3]) -> bool {
        self.field(p) > THRESHOLD
    }

    /// The spill's length under a lip at voxel `p`, 1 to [`SPILL_MAX`] voxels.
    pub fn spill_len(&self, p: [i32; 3]) -> u8 {
        1 + (hash3(self.seed ^ SPILL_SALT, p) % u64::from(SPILL_MAX)) as u8
    }

    /// Whether the neighbourhood's voxel at offset `d` is an open top that grows moss: ground,
    /// its [`SKY`] (in the grid's units) above air, the field over the threshold.
    fn mossed(&self, n: &Neighborhood<'_>, d: [i32; 3]) -> bool {
        if !ground(&self.rows, n.get(d)) {
            return false;
        }
        if !(1..=n.cells(SKY)).all(|k| n.get([d[0], d[1], d[2] + k]) == AIR) {
            return false;
        }
        self.grows(voxel_at(n, d))
    }

    /// Whether the air voxel of `n` hangs in a spill: for some side, the voxel back across it
    /// `k` up is a mossed lip (air from here up to the lip's height, and under here when
    /// `k` is 0) whose spill is longer than `k`.
    fn spill(&self, n: &Neighborhood<'_>) -> bool {
        let reach = n.cells(SPILL_MAX);
        let below_air = n.get([0, 0, -1]) == AIR;
        SIDES.iter().any(|&[dx, dy]| {
            for k in 0..reach {
                if k > 0 && n.get([0, 0, k]) != AIR {
                    return false;
                }
                // A lip at height k has air across it (here, k up) and under that (k - 1).
                let lip = [-dx, -dy, k];
                if (k > 0 || below_air) && self.mossed(n, lip) {
                    return k < n.cells(self.spill_len(voxel_at(n, lip)));
                }
            }
            false
        })
    }
}

/// The voxel at offset `d` of `n` (on the coarse grid, that cell's minimum voxel).
fn voxel_at(n: &Neighborhood<'_>, d: [i32; 3]) -> [i32; 3] {
    let at = n.at().0;
    let unit = 1 << n.level();
    [0, 1, 2].map(|k| at[k] + d[k] * unit)
}

impl Decoration for Moss {
    const REACH: u8 = MOSS_REACH;
    const MAX_COARSE_LEVEL: u8 = 3;
    /// One voxel under a top and beside a spill; up, a lip's sky over its spill; across, a
    /// tuft's footprint (`2 * 3 + 1` wide from its corner).
    const READS: Reads = Reads::new([-1, -1, -1], [6, 6, MOSS_REACH as i8]);
    const TURNS: Turns = Turns::None;
    /// A tuft's anchor sits at the air voxel directly over a mossed top.
    const SITE_OFFSETS: &'static [[i8; 3]] = &[[0, 0, 0]];
    /// The air anchor voxel and the ground voxel directly beneath it.
    const SITE_READS: Reads = Reads::new([0, 0, -1], [0, 0, 0]);

    /// No moss, spill or tuft without air over ground, and stone or sand for the ground.
    fn skips(&self, present: Present) -> bool {
        !present.has(AIR) || !(has_rock(&self.rows, present) || present.has(self.rows.sand))
    }

    /// Surface air voxel over ground passing the tuft odds hash.
    fn site(&self, n: &Neighborhood<'_>) -> bool {
        n.material() == AIR
            && ground(&self.rows, n.get([0, 0, -1]))
            && hash3(self.seed ^ TUFT_SALT, n.at().0).is_multiple_of(TUFT_ODDS)
    }

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        if ground(&self.rows, m) {
            if self.mossed(n, [0, 0, 0]) {
                return self.rows.moss;
            }
        } else if m == AIR && self.spill(n) {
            return self.rows.moss;
        }
        m
    }

    /// A tuft stands at an air voxel over a mossed top on one in [`TUFT_ODDS`], hashed, its
    /// radius hashed, when its footprint's floor is ground and its box air.
    fn anchors(&self, n: &Neighborhood<'_>, v: VoxelCoord) -> Option<(u64, Rot)> {
        if n.material() != AIR || !self.mossed(n, [0, 0, -1]) {
            return None;
        }
        let h = hash3(self.seed ^ TUFT_SALT, v.0);
        if !h.is_multiple_of(TUFT_ODDS) {
            return None;
        }
        let i = ((h >> 32) % TUFT_RADII.len() as u64) as usize;
        let r = TUFT_RADII[i] as i32;
        let d = 2 * r + 1;
        for y in 0..d {
            for x in 0..d {
                if !ground(&self.rows, n.get([x, y, -1])) {
                    return None;
                }
                if (0..=r).any(|z| n.get([x, y, z]) != AIR) {
                    return None;
                }
            }
        }
        Some((self.tufts[i], Rot::default()))
    }
}

/// Pass 2: stain on rock faces under moss, vines anchored under lips and ceilings.
#[derive(Clone, Debug)]
pub struct Stain {
    rows: Rows,
    seed: u64,
    /// The [`vines`]' strands.
    strands: Strands,
}

impl Stain {
    pub fn new(seed: u64, rows: Rows) -> Self {
        let strands = vines(seed, rows.foliage, &mut PrefabRegistry::new());
        Self {
            rows,
            seed,
            strands,
        }
    }

    /// The top of a strand of length `h` relative to its anchor: `(m, m, h - 1)`, `m` its
    /// sideways steps.
    pub fn vine_top(h: u32) -> [i32; 3] {
        let m = ((h - 1) / u32::from(VINE_DRIFT)) as i32;
        [m, m, h as i32 - 1]
    }

    /// The longest strand of drift `m`: the largest `h <= VINE_MAX` with `(h - 1) /
    /// VINE_DRIFT == m`.
    fn last_of_drift(m: i32) -> u32 {
        ((m as u32 + 1) * u32::from(VINE_DRIFT)).min(VINE_MAX)
    }

    /// Whether `m` holds a vine: rock or moss.
    fn holds(&self, m: MaterialId) -> bool {
        self.rows.is_rock(m) || m == self.rows.moss
    }

    /// Whether offset `t` of `n` is a hanging point's top by its holds alone (the module's
    /// doc): a ceiling over it, or a lip beside it that is a face's top one. The air at and
    /// under `t` is the caller's.
    pub fn hangs_from(&self, n: &Neighborhood<'_>, t: [i32; 3]) -> bool {
        let over_t = n.get([t[0], t[1], t[2] + 1]);
        self.holds(over_t)
            || SIDES.iter().any(|&[dx, dy]| {
                let l = [t[0] - dx, t[1] - dy, t[2]];
                self.holds(n.get(l)) && !(n.get([l[0], l[1], l[2] + 1]) != AIR && over_t == AIR)
            })
    }

    /// The strand (its id) anchored at `n`'s voxel with its top at `t`, length `h`, when `t`
    /// hangs a vine that long (the module's doc), given that the column under `t` is a drop
    /// of `h`.
    fn hang(&self, n: &Neighborhood<'_>, h: u32, t: [i32; 3]) -> Option<u64> {
        let v = n.at().0;
        let world_t = [0, 1, 2].map(|k| v[k] + t[k]);
        let hash = hash3(self.seed ^ VINE_SALT, world_t);
        if !hash.is_multiple_of(VINE_ODDS) || !self.hangs_from(n, t) {
            return None;
        }
        let i = (h - VINE_MIN) as usize;
        let k = ((hash >> 32) % VINE_VARIANTS as u64) as usize;
        let (id, cells) = &self.strands[i][k];
        cells.iter().all(|&c| n.get(c) == AIR).then_some(*id)
    }

    /// The stain's depth under moss in column `(x, y)`, in [`STAIN`].
    pub fn depth(&self, x: i32, y: i32) -> u8 {
        let span = u64::from(STAIN[1] - STAIN[0] + 1);
        STAIN[0] + (hash3(self.seed ^ STAIN_SALT, [x, y, 0]) % span) as u8
    }
}

impl Decoration for Stain {
    const REACH: u8 = STAIN[1];
    const MAX_COARSE_LEVEL: u8 = 3;
    /// The four sides and the column up to the deepest stain; a vine's box from one voxel
    /// under and beside its anchor up to the voxel over its top ([`VINE_MAX`]) and across
    /// its widest strand.
    const READS: Reads = Reads::new([-1, -1, -1], [2 * DRIFT_MAX, 2 * DRIFT_MAX, STAIN[1] as i8]);
    const TURNS: Turns = Turns::None;
    /// A vine's top offset from its anchor, for every length in `VINE_MIN..=VINE_MAX`.
    const SITE_OFFSETS: &'static [[i8; 3]] = &VINE_TOPS;
    /// The hanging point, two air voxels beneath it (`VINE_MIN == 3`), its side holds and the
    /// voxels directly above them; stays inside [`Stain::READS`] for every offset in `VINE_TOPS`.
    const SITE_READS: Reads = Reads::new([-1, -1, -2], [1, 1, 1]);

    /// No stain or vine without air beside or under rock or moss.
    fn skips(&self, present: Present) -> bool {
        !(present.has(AIR) && (has_rock(&self.rows, present) || present.has(self.rows.moss)))
    }

    /// Hanging point for a vine of at least [`VINE_MIN`]: air down 3 voxels, passing the vine
    /// odds hash, beside a holding lip or beneath a holding ceiling.
    fn site(&self, n: &Neighborhood<'_>) -> bool {
        n.material() == AIR
            && n.get([0, 0, -1]) == AIR
            && n.get([0, 0, -2]) == AIR
            && hash3(self.seed ^ VINE_SALT, n.at().0).is_multiple_of(VINE_ODDS)
            && self.hangs_from(n, [0, 0, 0])
    }

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        if !self.rows.is_rock(m) || !SIDES.iter().any(|&[x, y]| n.get([x, y, 0]) == AIR) {
            return m;
        }
        let at = n.at().0;
        let depth = n.cells(self.depth(at[0], at[1]));
        for k in 1..=depth {
            let above = n.get([0, 0, k]);
            if above == self.rows.moss {
                return self.rows.stain;
            }
            if !ground(&self.rows, above) {
                return m;
            }
        }
        m
    }

    /// The strand whose minimum corner is `v`, trying each length's top offset
    /// ([`Stain::vine_top`]) from the shortest. Lengths that share a drift `m` share the
    /// column `(m, m)` over `v`, read once for the voxel under it and its air run up, so a
    /// length whose column is no drop of it is passed over before the hash.
    fn anchors(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        let mut column = None;
        for h in VINE_MIN..=VINE_MAX {
            let t = Self::vine_top(h);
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
