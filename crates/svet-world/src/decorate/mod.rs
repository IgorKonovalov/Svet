//! Decoration: a seeded pass that rewrites each generated chunk's voxels by rules over the
//! inner source's voxels around them, the rules supplied by the consumer.
//!
//! [`DecoratedSource`] wraps a [`WorldSource`] as [`crate::StampedSource`] does. For each chunk
//! it asks the inner source for the box of voxels its rules read around the chunk
//! ([`WorldSource::halo`]; [`DecoratedSource::inner_box`]), shaped per axis by what each rule
//! declares ([`Decoration::READS`], [`Decoration::ANCHORS`], [`Decoration::TURNS`]; ADR-0100),
//! then calls [`Decoration::decide`] for every voxel of the chunk with a [`Neighborhood`]
//! that reads the inner voxels within that box. The pass is pull-style: a chunk reads only the
//! inner source's voxels, never the pass's output in another chunk, so a chunk's result is the
//! same in any generation order and on any thread. [`order_check`] asserts that for a
//! consumer's own rules.
//!
//! A rule may also anchor small prefabs ([`Decoration::anchors`]) from a table given with
//! [`DecoratedSource::with_prefabs`]. A chunk evaluates the anchors of every voxel whose
//! prefab could reach it, so a prefab that crosses a chunk edge is written whole by each chunk
//! it meets, through the stamp's masked write. A rule that declares a site
//! ([`Decoration::SITE_OFFSETS`]) is sought from it instead: the pass tests the site over the
//! region its offsets cover and evaluates the anchors only where a holding site names one.

mod cells;
mod halo;
mod order;
mod sites;

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::clip::{ClipCoord, ClipFill};
use crate::coords::{
    BRICK_EDGE, BRICK_VOXELS, CHUNK_BRICKS, CHUNK_EDGE, ChunkCoord, VoxelCoord, brick_of_slot,
    index_in_brick,
};
use crate::hash::{ValueNoise, hash3, mix64};
use crate::material::{AIR, MaterialId};
use crate::mips::MipRule;
use crate::prefab::{Prefab, PrefabRegistry, Rot};
use crate::raycast::Face;
use crate::source::WorldSource;
use crate::stamp::blit_into;

use cells::Cells;
pub use halo::Halo;
pub use order::{Order, OrderMismatch, chunk_hash, order_check};

/// The largest reach a rule may declare, in voxels; also the largest extent of an anchored
/// prefab on any axis.
pub const MAX_REACH: u8 = 16;

/// The most a [`DecoratedSource`]'s box of inner voxels ([`DecoratedSource::inner_box`]) may
/// grow past the chunk on any side.
pub const MAX_HALO: u8 = 32;

/// A [`DecoratedSource`] built with a prefab table it cannot honour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecorateError {
    /// Prefab `id` is `size` voxels, over [`MAX_REACH`] on some axis (so under some rotation).
    ExtentOverReach {
        /// The prefab's content id.
        id: u64,
        /// The prefab's size in voxels.
        size: [u32; 3],
    },
    /// The box of inner voxels the passes and the table need grows `halo` voxels past the
    /// chunk on some side, over [`MAX_HALO`].
    HaloOverCap {
        /// The halo needed, in voxels.
        halo: u32,
    },
}

impl std::fmt::Display for DecorateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ExtentOverReach { id, size } => write!(
                f,
                "prefab {id:#018x} is {size:?} voxels, over the anchor extent of {MAX_REACH}"
            ),
            Self::HaloOverCap { halo } => {
                write!(f, "a halo of {halo} voxels is over the cap of {MAX_HALO}")
            }
        }
    }
}

impl std::error::Error for DecorateError {}

/// What one pass did over a chunk ([`DecoratedSource::chunk_from_halo`]): integer counts, a
/// function of the halo, the rules and the seed, like the voxels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PassCount {
    /// Tiles of the brick lattice the pass filled with one material without a call to
    /// [`Decoration::decide`] (the tile grown by the reach is that material).
    pub tiles_uniform: u64,
    /// Tiles copied through without a call to [`Decoration::decide`] because
    /// [`Decoration::skips`] said so.
    pub tiles_skipped: u64,
    /// Tiles whose every voxel called [`Decoration::decide`].
    pub tiles_decided: u64,
    /// Calls to [`Decoration::decide`].
    pub decides: u64,
    /// Voxels [`Decoration::decide`] gave a material other than the voxel's own input.
    pub changed: u64,
    /// Tiles of the search region skipped as one material: the anchor region, or for a rule
    /// with a site ([`Decoration::SITE_OFFSETS`]) the site region, tested on the site's box.
    pub anchor_tiles_uniform: u64,
    /// Tiles of the search region that [`Decoration::skips`] said anchor nothing.
    pub anchor_tiles_skipped: u64,
    /// Tiles of the search region whose every voxel called [`Decoration::anchors`], or with a
    /// site [`Decoration::site`].
    pub anchor_tiles_searched: u64,
    /// Calls to [`Decoration::site`].
    pub site_tests: u64,
    /// Sites that held.
    pub sites: u64,
    /// Calls to [`Decoration::anchors`].
    pub anchor_calls: u64,
    /// Anchors found, whether or not their prefab meets the chunk.
    pub anchors: u64,
}

/// The box of offsets a rule reads around the decided voxel ([`Decoration::READS`]):
/// `lo[k]..=hi[k]` on axis `k`, with `lo <= 0 <= hi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reads {
    /// The lowest offset read per axis, in voxels; at most 0.
    pub lo: [i8; 3],
    /// The highest offset read per axis, in voxels; at least 0.
    pub hi: [i8; 3],
}

impl Reads {
    /// `-r..=r` on every axis: what a rule of reach `r` reads unless it declares less.
    pub const fn cube(r: u8) -> Self {
        // A reach is at most MAX_REACH, checked where a rule is used.
        let r = r as i8;
        Self {
            lo: [-r; 3],
            hi: [r; 3],
        }
    }

    /// The box `lo..=hi`.
    pub const fn new(lo: [i8; 3], hi: [i8; 3]) -> Self {
        Self { lo, hi }
    }

    /// Whether `lo <= 0 <= hi` and the box lies inside the cube of `reach`, on every axis.
    pub const fn within(self, reach: u8) -> bool {
        let r = reach as i16;
        let mut k = 0;
        while k < 3 {
            let (lo, hi) = (self.lo[k] as i16, self.hi[k] as i16);
            if lo > 0 || hi < 0 || lo < -r || hi > r {
                return false;
            }
            k += 1;
        }
        true
    }

    /// Whether a site's box `site` at each of `offsets` lies inside this box, and `site`
    /// holds its voxel: a site's reads are a part of its anchor's.
    pub const fn holds_sites(self, offsets: &[[i8; 3]], site: Reads) -> bool {
        let mut i = 0;
        while i < offsets.len() {
            let mut k = 0;
            while k < 3 {
                let o = offsets[i][k] as i16;
                let (lo, hi) = (site.lo[k] as i16, site.hi[k] as i16);
                if lo > 0 || hi < 0 || o + lo < self.lo[k] as i16 || o + hi > self.hi[k] as i16 {
                    return false;
                }
                k += 1;
            }
            i += 1;
        }
        true
    }

    /// The bounds in the units of the grid of `level`: each scaled as a reach is,
    /// `sign(c) * max(1, |c| >> level)`, 0 staying 0.
    fn at_level(self, level: u8) -> ([i32; 3], [i32; 3]) {
        let scale = |c: i8| {
            let m = coarse_reach(c.unsigned_abs(), level) as i32;
            if c < 0 { -m } else { m }
        };
        (self.lo.map(scale), self.hi.map(scale))
    }
}

/// The rotations a rule's anchors may return ([`Decoration::TURNS`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turns {
    /// Any of the 24 rotations.
    Any,
    /// The four quarter turns about `z`.
    Yaw,
    /// [`Rot::IDENTITY`] only.
    None,
}

impl Turns {
    /// Whether `rot` is one of these turns.
    pub fn allows(self, rot: Rot) -> bool {
        match self {
            Turns::Any => true,
            Turns::Yaw => rot.row(2) == (2, false),
            Turns::None => rot == Rot::IDENTITY,
        }
    }

    /// The largest extent along each axis of a `size` box under any of these turns.
    pub fn extent(self, size: [u32; 3]) -> [u32; 3] {
        match self {
            Turns::Any => [size[0].max(size[1]).max(size[2]); 3],
            Turns::Yaw => {
                let xy = size[0].max(size[1]);
                [xy, xy, size[2]]
            }
            Turns::None => size,
        }
    }
}

/// The materials in a box, one bit per material id modulo 64 (bit `id & 63`), as the presence
/// pre-test sees them ([`Decoration::skips`]). A set bit may stand for any id of its class and
/// for a voxel just outside the box, so a mask holds every material of the box and maybe more:
/// a rule that skips only on an absent bit can be stopped by an extra one, never misled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Present(pub u64);

impl Present {
    /// The bit of material `m`.
    pub const fn bit(m: MaterialId) -> u64 {
        1 << (m & 63)
    }

    /// The mask of `materials`.
    pub fn of(materials: &[MaterialId]) -> Self {
        Self(materials.iter().fold(0, |a, &m| a | Self::bit(m)))
    }

    /// Whether `m` may be in the box: its bit is set.
    pub fn has(self, m: MaterialId) -> bool {
        self.0 & Self::bit(m) != 0
    }
}

/// What a decorated chunk did, per pass ([`PassCount`]; the second all zero without
/// [`DecoratedSource::then`]), and the chunk's voxels whose material differs from the inner
/// source's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PassCounts {
    /// The first pass's and the second pass's counts.
    pub passes: [PassCount; 2],
    /// Voxels whose material differs from the inner source's.
    pub changed: u64,
}

/// What a rule sees at one voxel: the inner source's voxels within the box the rule reads
/// ([`Decoration::READS`]), the pass's seed and the voxel itself. Every read is integer; a
/// read outside the box panics, because the halo holds only the boxes and a rule reading
/// further would see voxels that differ by which chunk is generating.
///
/// On the far field's coarse grid ([`WorldSource::coarse_chunk`] of a [`DecoratedSource`]) the
/// unit is one cell of `2^level` voxels: offsets, [`Neighborhood::get`] and the helpers' answers
/// count cells, each bound of the read box scales as [`Neighborhood::cells`] does, and [`Neighborhood::at`],
/// [`Neighborhood::hash`] and [`Neighborhood::noise`] take the cell's minimum voxel. A rule
/// that reads raw offsets scales its distances with [`Neighborhood::cells`]; the helpers that
/// take a distance scale it themselves.
#[derive(Clone, Copy, Debug)]
pub struct Neighborhood<'a> {
    halo: &'a Halo,
    /// The read box's offsets, inclusive, in the halo's units.
    lo: [i32; 3],
    hi: [i32; 3],
    seed: u64,
    /// The decided voxel or cell, in the halo's units.
    at: [i32; 3],
    /// 0 at full detail, the clip level on the coarse grid.
    level: u8,
    /// Index of `at` in the halo.
    center: usize,
}

impl<'a> Neighborhood<'a> {
    /// The neighbourhood of `at` over `halo`, reading up to `reach` voxels away on each axis.
    /// Panics when the box of `at` grown by `reach` is not inside the halo.
    pub fn new(halo: &'a Halo, reach: u8, seed: u64, at: VoxelCoord) -> Self {
        Self::reading(halo, Reads::cube(reach), seed, at)
    }

    /// The neighbourhood of `at` over `halo`, reading the offsets of `reads`. Panics when the
    /// box of `at` grown by `reads` is not inside the halo.
    pub fn reading(halo: &'a Halo, reads: Reads, seed: u64, at: VoxelCoord) -> Self {
        let (lo, hi) = reads.at_level(0);
        let a = VoxelCoord([0, 1, 2].map(|k| at.0[k] + lo[k]));
        let b = VoxelCoord([0, 1, 2].map(|k| at.0[k] + hi[k]));
        assert!(
            halo.contains(a) && halo.contains(b),
            "the read box {reads:?} of {at:?} leaves the halo"
        );
        Self::within(halo, (lo, hi), seed, at.0, 0)
    }

    /// [`Neighborhood::reading`] for a caller that has placed `at`'s box `lo..=hi` inside the
    /// halo, on the grid of `level` (0 is full detail).
    fn within(
        halo: &'a Halo,
        (lo, hi): ([i32; 3], [i32; 3]),
        seed: u64,
        at: [i32; 3],
        level: u8,
    ) -> Self {
        Self {
            halo,
            lo,
            hi,
            seed,
            at,
            level,
            center: halo.index(at),
        }
    }

    /// The voxel being decided; on the coarse grid, the decided cell's minimum voxel.
    pub fn at(&self) -> VoxelCoord {
        VoxelCoord(self.at.map(|c| c * (1 << self.level)))
    }

    /// 0 at full detail; on the coarse grid, the clip level, a cell being `2^level` voxels.
    pub fn level(&self) -> u8 {
        self.level
    }

    /// A distance of `voxels` in this grid's units: `voxels` at full detail, and on the coarse
    /// grid `max(1, voxels >> level)` cells (0 stays 0).
    pub fn cells(&self, voxels: u8) -> i32 {
        coarse_reach(voxels, self.level).into()
    }

    /// The inner material of the voxel being decided.
    pub fn material(&self) -> MaterialId {
        self.halo.voxels[self.center]
    }

    /// The inner material at offset `d` from the voxel. Panics when `d` is outside the rule's
    /// read box on any axis.
    pub fn get(&self, d: [i32; 3]) -> MaterialId {
        assert!(
            (0..3).all(|k| self.lo[k] <= d[k] && d[k] <= self.hi[k]),
            "offset {d:?} is outside the read box {:?}..={:?}",
            self.lo,
            self.hi
        );
        let s = self.halo.size;
        let off = d[0] as isize + s[0] as isize * (d[1] as isize + s[1] as isize * d[2] as isize);
        self.halo.voxels[(self.center as isize + off) as usize]
    }

    /// Whether the voxel across `face` is air.
    pub fn exposed(&self, face: Face) -> bool {
        self.get(face_offset(face)) == AIR
    }

    /// A hash of the pass's seed, `salt` and the voxel: the same at this voxel in every chunk
    /// order, independent between salts.
    pub fn hash(&self, salt: u64) -> u64 {
        hash3(self.seed ^ mix64(salt), self.at().0)
    }

    /// Whether the `max` voxels straight above (`+z` 1 to `max`) are all air; on the coarse
    /// grid, the [`Neighborhood::cells`] of `max` cells above.
    pub fn sky_above(&self, max: u8) -> bool {
        (1..=self.cells(max)).all(|k| self.get([0, 0, k]) == AIR)
    }

    /// Whether the voxel is the lip of a ledge toward `face`: it is not air, and the voxel
    /// across `face` and the one below that are air. Meant for the four side faces.
    pub fn lip(&self, face: Face) -> bool {
        let d = face_offset(face);
        self.material() != AIR && self.get(d) == AIR && self.get([d[0], d[1], d[2] - 1]) == AIR
    }

    /// The distance down to the first voxel below that is not air, `1..=within`, or `None`
    /// when the `within` voxels below are all air. On the coarse grid both count cells, over
    /// the [`Neighborhood::cells`] of `within`.
    pub fn below_solid(&self, within: u8) -> Option<u8> {
        let within = coarse_reach(within, self.level);
        (1..=within).find(|&k| self.get([0, 0, -i32::from(k)]) != AIR)
    }

    /// `noise` sampled at the voxel (on the coarse grid, the cell's minimum voxel).
    pub fn noise(&self, noise: &ValueNoise) -> i64 {
        noise.sample(self.at().0)
    }
}

/// `voxels` in cells of `2^level` voxels: `max(1, voxels >> level)`, 0 staying 0; `voxels` at
/// level 0.
fn coarse_reach(voxels: u8, level: u8) -> u8 {
    if voxels == 0 {
        0
    } else {
        (voxels >> level).max(1)
    }
}

/// The offset to the voxel across `face`.
fn face_offset(face: Face) -> [i32; 3] {
    match face {
        Face::NegX => [-1, 0, 0],
        Face::PosX => [1, 0, 0],
        Face::NegY => [0, -1, 0],
        Face::PosY => [0, 1, 0],
        Face::NegZ => [0, 0, -1],
        Face::PosZ => [0, 0, 1],
    }
}

/// A consumer's decoration rule.
///
/// **The contract.** [`Decoration::decide`] is a pure function of the neighbourhood (the
/// voxels of the rule's read box, [`Decoration::READS`]), the pass's seed and the voxel: no
/// state that one call leaves for another, no clock, no unseeded randomness. And it returns the
/// voxel's own material when every voxel of its read box is that material (no contrast, no
/// decoration): the pass relies on it to skip every tile whose read box is one material
/// without calling `decide`. [`order_check`] catches a rule that depends on generation order.
///
/// **The declarations** (ADR-0100) shape the box of inner voxels a chunk reads, so they are
/// the consumer's to keep true: a read outside [`Decoration::READS`] panics, and so does an
/// anchor under a rotation outside [`Decoration::TURNS`].
pub trait Decoration: Sync {
    /// Voxels the rule reads on each axis around the decided voxel, `1..=MAX_REACH`.
    const REACH: u8;

    /// The offsets the rule reads around the decided voxel, inside the cube of
    /// [`Decoration::REACH`] (checked at compile time where the rule is used); the cube by
    /// default. A rule that reads up from a top declares the box it reads, and the pass reads
    /// only that. On the coarse grid each bound scales as [`Neighborhood::cells`] does.
    const READS: Reads = Reads::cube(Self::REACH);

    /// Whether [`Decoration::anchors`] can return a prefab. A pass whose rule does not anchor
    /// is not searched and does not grow its input for the search.
    const ANCHORS: bool = true;

    /// The rotations [`Decoration::anchors`] returns. The anchor search reaches back, along
    /// each axis, the table's largest prefab extent under these turns.
    const TURNS: Turns = Turns::Any;

    /// The presence pre-test: whether a tile whose read boxes hold at most the materials of
    /// `present` is left as it is. The pass then copies the tile through without calling
    /// [`Decoration::decide`] or [`Decoration::anchors`] there.
    ///
    /// **The contract**, beside the uniform one: `true` only when, for every voxel of every
    /// tile whose read boxes' materials are among `present`, `decide` returns the voxel's own
    /// material and `anchors` returns `None`. A rule says so from what it acts on: "no air, no
    /// change". [`Present`]'s extra bits can only stop a skip. `false` by default; a source
    /// built with [`DecoratedSource::without_pretest`] never asks.
    fn skips(&self, _present: Present) -> bool {
        false
    }

    /// The offsets from an anchor to the voxels that can witness it, its sites; none by
    /// default. With sites the pass tests [`Decoration::site`] over the region they cover and
    /// calls [`Decoration::anchors`] once at every `s - o` inside the anchor region, for each
    /// holding site `s` and offset `o`, instead of at every voxel of the anchor region.
    ///
    /// **The contract:** `anchors(v)` is `Some` only if `site` holds at `v + o` for some
    /// offset `o`, so the chunks are the every-voxel search's
    /// ([`DecoratedSource::without_sites`]). Each site's box [`Decoration::SITE_READS`] at `o`
    /// lies inside [`Decoration::READS`] (checked at compile time where the rule is used).
    const SITE_OFFSETS: &'static [[i8; 3]] = &[];

    /// The offsets [`Decoration::site`] reads around the site, holding the site.
    const SITE_READS: Reads = Reads::cube(0);

    /// Whether the voxel `n.at()` is a site: a pure function of the box
    /// [`Decoration::SITE_READS`], the seed and the voxel, `false` when that box is one
    /// material, and covered by [`Decoration::skips`] as the anchors are. Every voxel is a site
    /// by default.
    fn site(&self, _n: &Neighborhood<'_>) -> bool {
        true
    }

    /// Set only by [`NoPass`]: the pass is skipped.
    #[doc(hidden)]
    const PASS_THROUGH: bool = false;

    /// The material of voxel `v` (equal to `n.at()`) after the pass.
    fn decide(&self, n: &Neighborhood<'_>, v: VoxelCoord) -> MaterialId;

    /// The prefab anchored at voxel `v` (equal to `n.at()`), if any: its id in the source's
    /// table ([`DecoratedSource::with_prefabs`]) and its rotation, one of
    /// [`Decoration::TURNS`]. The rotated prefab's minimum corner sits at `v`, and its masked
    /// voxels are written over both passes' output (neither pass reads them). Called only when
    /// the source has a table and the rule declares [`Decoration::ANCHORS`], under the same
    /// contract as [`Decoration::decide`]: a pure function, and `None` when every voxel of the
    /// read box is one material. An id missing from the table panics.
    fn anchors(&self, _n: &Neighborhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        None
    }
}

/// The absent second pass of a [`DecoratedSource`] built without [`DecoratedSource::then`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoPass;

impl Decoration for NoPass {
    const REACH: u8 = 0;
    const ANCHORS: bool = false;
    const PASS_THROUGH: bool = true;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }
}

/// A box of voxels as inclusive offsets from a chunk's minimum voxel, per axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    lo: [i32; 3],
    hi: [i32; 3],
}

impl Span {
    const CHUNK: Span = Span {
        lo: [0; 3],
        hi: [CHUNK_EDGE - 1; 3],
    };

    /// The region a pass searches for anchors of extent `e` per axis: the chunk grown on the
    /// minus side by `e - 1`, since a prefab's minimum corner sits at its anchor.
    fn anchors(e: [u8; 3]) -> Span {
        Span {
            lo: e.map(|e| 1 - i32::from(e.max(1))),
            hi: [CHUNK_EDGE - 1; 3],
        }
    }

    fn union(self, o: Span) -> Span {
        Span {
            lo: [0, 1, 2].map(|k| self.lo[k].min(o.lo[k])),
            hi: [0, 1, 2].map(|k| self.hi[k].max(o.hi[k])),
        }
    }

    /// Every voxel this span's voxels read through a box of offsets `lo..=hi`.
    fn grow(self, (lo, hi): ([i32; 3], [i32; 3])) -> Span {
        Span {
            lo: [0, 1, 2].map(|k| self.lo[k] + lo[k]),
            hi: [0, 1, 2].map(|k| self.hi[k] + hi[k]),
        }
    }

    /// The most the span reaches past the chunk on any side.
    fn growth(self) -> i32 {
        (0..3)
            .map(|k| (-self.lo[k]).max(self.hi[k] - (CHUNK_EDGE - 1)))
            .max()
            .unwrap_or(0)
    }

    /// The span around the chunk whose minimum voxel (or cell) is `origin`: its minimum and
    /// its size.
    fn at(self, origin: [i32; 3]) -> (VoxelCoord, [i32; 3]) {
        (
            VoxelCoord([0, 1, 2].map(|k| origin[k] + self.lo[k])),
            [0, 1, 2].map(|k| self.hi[k] - self.lo[k] + 1),
        )
    }
}

/// A pass's read box on its grid, its seed, the grid's level and whether it asks the rule's
/// pre-test.
struct Pass {
    lo: [i32; 3],
    hi: [i32; 3],
    seed: u64,
    level: u8,
    pretest: bool,
}

impl Pass {
    fn of<R: Decoration>(seed: u64, level: u8, pretest: bool) -> Self {
        let (lo, hi) = R::READS.at_level(level);
        Self {
            lo,
            hi,
            seed,
            level,
            pretest,
        }
    }

    /// The site's pass of rule `R` ([`Decoration::SITE_READS`]), at full detail.
    fn site<R: Decoration>(seed: u64, pretest: bool) -> Self {
        let (lo, hi) = R::SITE_READS.at_level(0);
        Self {
            lo,
            hi,
            seed,
            level: 0,
            pretest,
        }
    }

    /// Whether `rule` skips the tile `[a, b)` (not one material) by what its read boxes hold.
    fn skips<R: Decoration>(&self, rule: &R, cells: &Cells<'_>, a: [i32; 3], b: [i32; 3]) -> bool {
        if !self.pretest {
            return false;
        }
        let lo = [0, 1, 2].map(|k| a[k] + self.lo[k]);
        let hi = [0, 1, 2].map(|k| b[k] + self.hi[k]);
        rule.skips(cells.present(lo, hi))
    }

    /// The neighbourhood of `v`, whose read box the caller has placed inside `read`.
    fn at<'a>(&self, read: &'a Halo, v: [i32; 3]) -> Neighborhood<'a> {
        Neighborhood::within(read, (self.lo, self.hi), self.seed, v, self.level)
    }

    /// Whether the read boxes of `[a, b)` are one material in `cells`, and which.
    fn uniform(&self, cells: &Cells<'_>, a: [i32; 3], b: [i32; 3]) -> Option<MaterialId> {
        let lo = [0, 1, 2].map(|k| a[k] + self.lo[k]);
        let hi = [0, 1, 2].map(|k| b[k] + self.hi[k]);
        cells.uniform(lo, hi)
    }
}

/// A source whose chunks are `inner`'s with one or two rule passes applied to every voxel:
/// generation-time decoration. Pass 1 reads the inner source; pass 2, when present, reads
/// pass 1's output. A chunk reads the inner source over the box its passes need
/// ([`DecoratedSource::inner_box`], through [`WorldSource::halo`]), evaluates pass 1 over pass
/// 2's input ([`DecoratedSource::second_input_box`]), and writes only its own voxels.
///
/// The boxes, per axis (ADR-0100): pass 2's input is the chunk, with pass 2's anchor region
/// when it anchors, grown by pass 2's [`Decoration::READS`]; the inner box is that input (or
/// the chunk, without a second pass), with pass 1's anchor region when it anchors, grown by
/// pass 1's. A pass's anchor region is the chunk grown on the minus side of each axis by that
/// axis's anchor extent less one.
///
/// A brick (or, for pass 1, a brick-lattice tile of pass 2's input) whose voxels' read boxes
/// are one material in what the pass reads is that material, without a call to `decide` (the
/// rule's contract).
///
/// With a prefab table ([`DecoratedSource::with_prefabs`]) each anchoring pass's
/// [`Decoration::anchors`] is evaluated over its own input at every voxel of its anchor region,
/// and the anchored prefabs meeting the chunk are written last: pass 1's before pass 2's, each
/// in ascending `(z, y, x)` of the anchor, a later write winning where two overlap. Every
/// chunk a prefab meets finds the same anchors in the same order, so the prefab is whole
/// across chunk edges.
///
/// The far field's coarse path runs the same passes on the inner source's coarse cells
/// ([`WorldSource::coarse_chunk`] here, [`WorldSource::coarse_halo`] of the inner), without
/// anchors.
#[derive(Clone, Debug)]
pub struct DecoratedSource<S, R, R2 = NoPass> {
    inner: S,
    first: R,
    second: R2,
    seed: u64,
    prefabs: PrefabRegistry,
    /// Per pass, the anchor extent along each axis: the table's largest prefab extent under
    /// the rule's turns; zero for a pass that does not anchor, and without a table.
    extents: [[u8; 3]; 2],
    /// Whether the passes ask [`Decoration::skips`].
    pretest: bool,
    /// Whether a rule's anchors are sought from its sites ([`Decoration::SITE_OFFSETS`]).
    sites: bool,
}

impl<S, R: Decoration> DecoratedSource<S, R> {
    /// `inner` decorated by `rule` under `seed`. A reach outside `1..=MAX_REACH`, or a read
    /// box outside the reach, fails to compile.
    pub fn new(inner: S, rule: R, seed: u64) -> Self {
        const {
            assert!(
                R::REACH >= 1 && R::REACH <= MAX_REACH,
                "a rule's reach is 1..=16 voxels"
            );
            assert!(
                R::READS.within(R::REACH),
                "a rule's read box holds the voxel and lies inside its reach"
            );
            assert!(
                R::READS.holds_sites(R::SITE_OFFSETS, R::SITE_READS),
                "a rule's site boxes lie inside its read box"
            );
        }
        Self {
            inner,
            first: rule,
            second: NoPass,
            seed,
            prefabs: PrefabRegistry::new(),
            extents: [[0; 3]; 2],
            pretest: true,
            sites: true,
        }
    }

    /// This source with `rule` as a second pass over the first pass's output. The second
    /// pass's [`Neighborhood::hash`] is seeded by `mix64(seed)`, so the passes' hashes are
    /// independent. A reach outside `1..=MAX_REACH`, or a read box outside the reach, fails to
    /// compile. Called before [`DecoratedSource::with_prefabs`], which checks the box both
    /// passes need; panics on a source that already has a table.
    pub fn then<R2: Decoration>(self, rule: R2) -> DecoratedSource<S, R, R2> {
        const {
            assert!(
                R2::REACH >= 1 && R2::REACH <= MAX_REACH,
                "a rule's reach is 1..=16 voxels"
            );
            assert!(
                R2::READS.within(R2::REACH),
                "a rule's read box holds the voxel and lies inside its reach"
            );
            assert!(
                R2::READS.holds_sites(R2::SITE_OFFSETS, R2::SITE_READS),
                "a rule's site boxes lie inside its read box"
            );
        }
        assert!(
            self.prefabs.is_empty(),
            "add the second pass before the prefab table"
        );
        DecoratedSource {
            inner: self.inner,
            first: self.first,
            second: rule,
            seed: self.seed,
            prefabs: self.prefabs,
            extents: [[0; 3]; 2],
            pretest: self.pretest,
            sites: self.sites,
        }
    }
}

impl<S, R: Decoration, R2: Decoration> DecoratedSource<S, R, R2> {
    /// The source decorated.
    pub fn inner(&self) -> &S {
        &self.inner
    }

    /// The first pass's rule.
    pub fn rule(&self) -> &R {
        &self.first
    }

    /// The second pass's rule.
    pub fn second(&self) -> &R2 {
        &self.second
    }

    /// The seed the passes' hashes derive from.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// This source with the presence pre-test off: every tile that is not one material is
    /// decided and searched, whatever [`Decoration::skips`] says. The chunks are the same; the
    /// equality tests of a rule's `skips` compare the two.
    pub fn without_pretest(mut self) -> Self {
        self.pretest = false;
        self
    }

    /// This source with every rule's anchors sought at every voxel of its anchor region, its
    /// sites ([`Decoration::SITE_OFFSETS`]) unused. The chunks are the same: the oracle the
    /// equality tests of a rule's sites compare against.
    pub fn without_sites(mut self) -> Self {
        self.sites = false;
        self
    }

    /// The prefab table the rules' anchors name.
    pub fn prefabs(&self) -> &PrefabRegistry {
        &self.prefabs
    }

    /// Per pass, the anchor extent along each axis: the largest extent of a prefab in the
    /// table under the rule's [`Decoration::TURNS`]; zero for a pass that does not anchor, and
    /// without a table.
    pub fn anchor_extents(&self) -> [[u8; 3]; 2] {
        self.extents
    }

    /// This source with `prefabs` as the table the rules' [`Decoration::anchors`] name.
    /// Refuses a prefab over [`MAX_REACH`] on any axis (under some rotation, any axis), and a
    /// table whose anchor regions grow the inner box ([`DecoratedSource::inner_box`]) more
    /// than [`MAX_HALO`] past the chunk on some side.
    pub fn with_prefabs(mut self, prefabs: PrefabRegistry) -> Result<Self, DecorateError> {
        let mut extents = [[0u32; 3]; 2];
        let passes = [
            (R::TURNS, R::ANCHORS),
            (R2::TURNS, R2::ANCHORS && !R2::PASS_THROUGH),
        ];
        for (id, p) in prefabs.iter() {
            let size = p.size();
            if size.iter().any(|&s| s > u32::from(MAX_REACH)) {
                return Err(DecorateError::ExtentOverReach { id, size });
            }
            for (e, &(turns, anchors)) in extents.iter_mut().zip(&passes) {
                if anchors {
                    let t = turns.extent(size);
                    *e = [0, 1, 2].map(|k| e[k].max(t[k]));
                }
            }
        }
        self.prefabs = prefabs;
        // At most MAX_REACH, checked above.
        self.extents = extents.map(|e| e.map(|v| v as u8));
        let growth = self.spans(0).1.growth();
        if growth > i32::from(MAX_HALO) {
            return Err(DecorateError::HaloOverCap {
                halo: growth as u32,
            });
        }
        Ok(self)
    }

    /// Pass 2's input and the inner box, as spans around a chunk, on the grid of `level`
    /// (anchors only at full detail). Without a second pass the first is the chunk.
    fn spans(&self, level: u8) -> (Span, Span) {
        let with_anchors = |need: Span, pass: usize| {
            let e = self.extents[pass];
            if level == 0 && e != [0; 3] {
                need.union(Span::anchors(e))
            } else {
                need
            }
        };
        let mid = if R2::PASS_THROUGH {
            Span::CHUNK
        } else {
            with_anchors(Span::CHUNK, 1).grow(R2::READS.at_level(level))
        };
        (mid, with_anchors(mid, 0).grow(R::READS.at_level(level)))
    }

    /// The box of inner voxels chunk `coord` reads: its minimum voxel and its size.
    pub fn inner_box(&self, coord: ChunkCoord) -> (VoxelCoord, [i32; 3]) {
        self.spans(0).1.at(coord.min_voxel().0)
    }

    /// The box pass 1 decides for pass 2 to read around chunk `coord`, its minimum voxel and
    /// its size; `None` without a second pass.
    pub fn second_input_box(&self, coord: ChunkCoord) -> Option<(VoxelCoord, [i32; 3])> {
        (!R2::PASS_THROUGH).then(|| self.spans(0).0.at(coord.min_voxel().0))
    }

    /// Chunk `coord` decorated from `inner`, a halo of the inner source's voxels the caller
    /// built over at least [`DecoratedSource::inner_box`] (as [`WorldSource::chunk`] builds
    /// it), and what each pass did. Panics when `inner` does not hold that box.
    pub fn chunk_from_halo(&self, coord: ChunkCoord, inner: &Halo, out: &mut Chunk) -> PassCounts {
        let (min, size) = self.inner_box(coord);
        let max = VoxelCoord([0, 1, 2].map(|k| min.0[k] + size[k] - 1));
        assert!(
            inner.contains(min) && inner.contains(max),
            "the halo does not hold chunk {coord:?}'s inner box"
        );
        let mut counts = PassCounts::default();
        self.decorate(coord, inner, out, &mut counts.passes);
        let cmin = coord.min_voxel().0;
        let mut decoded = [AIR; BRICK_VOXELS];
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            out.brick(slot).decode(&mut decoded);
            let bmin = [0, 1, 2].map(|k| cmin[k] + b[k] * BRICK_EDGE);
            for z in 0..BRICK_EDGE {
                for y in 0..BRICK_EDGE {
                    let row = inner.index([bmin[0], bmin[1] + y, bmin[2] + z]);
                    for x in 0..BRICK_EDGE {
                        let m = decoded[index_in_brick([x, y, z])];
                        counts.changed += u64::from(m != inner.voxels[row + x as usize]);
                    }
                }
            }
        }
        counts
    }

    /// The passes over `inner` (a halo holding the inner box) into chunk `coord`.
    fn decorate(&self, coord: ChunkCoord, inner: &Halo, out: &mut Chunk, n: &mut [PassCount; 2]) {
        let [e1, e2] = self.extents;
        let inner_cells = Cells::new(inner);
        let mut found = Vec::new();
        let [n1, n2] = n;
        let pass1 = Pass::of::<R>(self.seed, 0, self.pretest);
        if R2::PASS_THROUGH {
            write_chunk(&inner_cells, &self.first, &pass1, coord, out, n1);
        } else {
            let (min, size) = self.spans(0).0.at(coord.min_voxel().0);
            let mut mid = halo::take_unfilled(min, size);
            decide_into(&inner_cells, &self.first, &pass1, &mut mid, n1);
            let mid_cells = Cells::new(&mid);
            let pass2 = Pass::of::<R2>(mix64(self.seed), 0, self.pretest);
            write_chunk(&mid_cells, &self.second, &pass2, coord, out, n2);
            if e2 != [0; 3] {
                let at = (coord, e2);
                self.search(&mid_cells, &self.second, &pass2, at, (1, &mut found), n2);
            }
        }
        if e1 != [0; 3] {
            let at = (coord, e1);
            self.search(&inner_cells, &self.first, &pass1, at, (0, &mut found), n1);
        }
        if !found.is_empty() {
            self.place(coord, found, out);
        }
    }

    /// `rule`'s anchors for chunk `coord` with anchor extents `e`: from its sites when it
    /// declares some and the source seeks them, else at every voxel of the anchor region.
    fn search<D: Decoration>(
        &self,
        cells: &Cells<'_>,
        rule: &D,
        pass: &Pass,
        at: (ChunkCoord, [u8; 3]),
        (pass_id, found): (u8, &mut Vec<Anchored>),
        count: &mut PassCount,
    ) {
        if self.sites && !D::SITE_OFFSETS.is_empty() {
            let site = Pass::site::<D>(pass.seed, self.pretest);
            sites::find_from_sites(cells, rule, (pass, &site), at, pass_id, found, count);
        } else {
            find_anchors(cells, rule, pass, at, pass_id, found, count);
        }
    }

    /// Writes the anchored prefabs of `found`, sorted, into chunk `coord`. Panics on a prefab
    /// turned by a rotation its pass's rule does not declare ([`Decoration::TURNS`]).
    fn place(&self, coord: ChunkCoord, mut found: Vec<Anchored>, out: &mut Chunk) {
        found.sort_unstable_by_key(|a| (a.pass, a.at[2], a.at[1], a.at[0]));
        let mut turned: BTreeMap<(u64, u8), Arc<Prefab>> = BTreeMap::new();
        for a in found {
            let turns = if a.pass == 0 { R::TURNS } else { R2::TURNS };
            assert!(
                turns.allows(a.rot),
                "pass {} anchored prefab {:#018x} under {:?}, outside its rule's turns {turns:?}",
                a.pass + 1,
                a.id,
                a.rot
            );
            let prefab = turned.entry((a.id, a.rot.index())).or_insert_with(|| {
                let p = self.prefabs.get(a.id).unwrap_or_else(|| {
                    panic!("anchored prefab {:#018x} is not in the table", a.id)
                });
                Arc::new(p.rotated(a.rot))
            });
            let lo = a.at.map(i64::from);
            let size = prefab.size();
            if size.contains(&0) {
                continue;
            }
            let hi = [0, 1, 2].map(|k| lo[k] + i64::from(size[k]) - 1);
            blit_into(out, coord, prefab, lo, hi);
        }
    }
}

/// An anchor a pass found: the pass (0 or 1), the anchor voxel, the prefab and its rotation.
#[derive(Clone, Copy, Debug)]
struct Anchored {
    pass: u8,
    at: [i32; 3],
    id: u64,
    rot: Rot,
}

impl<S: WorldSource, R: Decoration, R2: Decoration> WorldSource for DecoratedSource<S, R, R2> {
    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.inner.water_tint(chunk_xy)
    }

    fn macro_surface(&self, xy: [i32; 2], cell_voxels: i32) -> Option<crate::source::MacroSurface> {
        self.inner.macro_surface(xy, cell_voxels)
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let (min, size) = self.inner_box(coord);
        let mut inner = halo::take(min, size);
        self.inner.halo(&mut inner);
        self.decorate(coord, &inner, out, &mut [PassCount::default(); 2]);
    }

    /// The rules over the inner source's coarse cells ([`WorldSource::coarse_halo`]), a cell
    /// the unit and each bound of a read box scaled as [`Neighborhood::cells`] does; anchors
    /// are not run. A clip chunk whose halo the inner answers as one material is that material
    /// (the rule's contract), so is one whose decided cells are all one material, and an inner
    /// source without a coarse path has none here either.
    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        let level = at.level;
        let origin = at.chunk.min_voxel().0;
        let (mid_span, inner_span) = self.spans(level);
        let (min, size) = inner_span.at(origin);
        let mut inner = halo::take(min, size);
        match self.inner.coarse_halo(at, rule, &mut inner) {
            ClipFill::Cells => {}
            other => return other,
        }
        let inner_cells = Cells::new(&inner);
        let mut unused = PassCount::default();
        let pass1 = Pass::of::<R>(self.seed, level, self.pretest);
        if R2::PASS_THROUGH {
            write_chunk(
                &inner_cells,
                &self.first,
                &pass1,
                at.chunk,
                out,
                &mut unused,
            );
        } else {
            let (min, size) = mid_span.at(origin);
            let mut mid = halo::take_unfilled(min, size);
            decide_into(&inner_cells, &self.first, &pass1, &mut mid, &mut unused);
            let mid_cells = Cells::new(&mid);
            let pass2 = Pass::of::<R2>(mix64(self.seed), level, self.pretest);
            write_chunk(&mid_cells, &self.second, &pass2, at.chunk, out, &mut unused);
        }
        match out.brick(0) {
            &Brick::Uniform(m) if out.bricks().iter().all(|b| *b == Brick::Uniform(m)) => {
                ClipFill::Uniform(m)
            }
            _ => ClipFill::Cells,
        }
    }
}

/// `rule` over every voxel of `out`'s box, reading `cells`' halo, in tiles of the brick
/// lattice: a tile whose voxels' read boxes are one material is filled with it.
fn decide_into<R: Decoration>(
    cells: &Cells<'_>,
    rule: &R,
    pass: &Pass,
    out: &mut Halo,
    count: &mut PassCount,
) {
    let read = cells.halo;
    let lo = out.min.map(|c| c.div_euclid(BRICK_EDGE));
    let hi = [0, 1, 2].map(|k| (out.min[k] + out.size[k] - 1).div_euclid(BRICK_EDGE));
    for cz in lo[2]..=hi[2] {
        for cy in lo[1]..=hi[1] {
            for cx in lo[0]..=hi[0] {
                let tile = [cx, cy, cz].map(|v| v * BRICK_EDGE);
                let a = [0, 1, 2].map(|k| tile[k].max(out.min[k]));
                let b = [0, 1, 2].map(|k| (tile[k] + BRICK_EDGE).min(out.min[k] + out.size[k]));
                let uniform = pass.uniform(cells, a, b);
                let skipped = uniform.is_none() && pass.skips(rule, cells, a, b);
                if uniform.is_some() {
                    count.tiles_uniform += 1;
                } else if skipped {
                    count.tiles_skipped += 1;
                } else {
                    count.tiles_decided += 1;
                }
                for z in a[2]..b[2] {
                    for y in a[1]..b[1] {
                        for x in a[0]..b[0] {
                            let v = [x, y, z];
                            let m = match uniform {
                                Some(m) => m,
                                None if skipped => read.voxels[read.index(v)],
                                None => {
                                    let n = pass.at(read, v);
                                    let m = rule.decide(&n, n.at());
                                    count.decides += 1;
                                    count.changed += u64::from(m != n.material());
                                    m
                                }
                            };
                            let i = out.index(v);
                            out.voxels[i] = m;
                        }
                    }
                }
            }
        }
    }
}

/// `rule` over every voxel of chunk `coord`, reading `cells`' halo, written into `out`: a
/// brick whose voxels' read boxes are one material is that material's `Uniform` brick.
fn write_chunk<R: Decoration>(
    cells: &Cells<'_>,
    rule: &R,
    pass: &Pass,
    coord: ChunkCoord,
    out: &mut Chunk,
    count: &mut PassCount,
) {
    let read = cells.halo;
    let base = coord.min_voxel().0;
    for slot in 0..CHUNK_BRICKS {
        let b = brick_of_slot(slot);
        let lo = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
        let hi = lo.map(|c| c + BRICK_EDGE);
        let brick = match pass.uniform(cells, lo, hi) {
            Some(m) => {
                count.tiles_uniform += 1;
                Brick::Uniform(m)
            }
            None if pass.skips(rule, cells, lo, hi) => {
                count.tiles_skipped += 1;
                Brick::from_fn(|l| read.voxels[read.index([0, 1, 2].map(|k| lo[k] + l[k]))])
            }
            None => {
                count.tiles_decided += 1;
                count.decides += BRICK_VOXELS as u64;
                Brick::from_fn(|l| {
                    let v = [0, 1, 2].map(|k| lo[k] + l[k]);
                    let n = pass.at(read, v);
                    let m = rule.decide(&n, n.at());
                    count.changed += u64::from(m != n.material());
                    m
                })
            }
        };
        out.set_brick(slot, brick);
    }
}

/// `rule`'s anchors at every voxel of chunk `coord`'s anchor region for extents `e` (the
/// chunk's box grown on the minus side of each axis by `e - 1`, since a prefab's minimum
/// corner sits at its anchor), reading `cells`' halo, pushed onto `found` tagged `pass_id`. A
/// tile of the brick lattice whose voxels' read boxes are one material anchors nothing (the
/// contract).
fn find_anchors<R: Decoration>(
    cells: &Cells<'_>,
    rule: &R,
    pass: &Pass,
    (coord, e): (ChunkCoord, [u8; 3]),
    pass_id: u8,
    found: &mut Vec<Anchored>,
    count: &mut PassCount,
) {
    let read = cells.halo;
    let cmin = coord.min_voxel().0;
    let region = Span::anchors(e);
    let amin = [0, 1, 2].map(|k| cmin[k] + region.lo[k]);
    let aend = cmin.map(|c| c + CHUNK_EDGE);
    let lo = amin.map(|c| c.div_euclid(BRICK_EDGE));
    let hi = aend.map(|c| (c - 1).div_euclid(BRICK_EDGE));
    for cz in lo[2]..=hi[2] {
        for cy in lo[1]..=hi[1] {
            for cx in lo[0]..=hi[0] {
                let tile = [cx, cy, cz].map(|v| v * BRICK_EDGE);
                let a = [0, 1, 2].map(|k| tile[k].max(amin[k]));
                let b = [0, 1, 2].map(|k| (tile[k] + BRICK_EDGE).min(aend[k]));
                if pass.uniform(cells, a, b).is_some() {
                    count.anchor_tiles_uniform += 1;
                    continue;
                }
                if pass.skips(rule, cells, a, b) {
                    count.anchor_tiles_skipped += 1;
                    continue;
                }
                count.anchor_tiles_searched += 1;
                for z in a[2]..b[2] {
                    for y in a[1]..b[1] {
                        for x in a[0]..b[0] {
                            let v = [x, y, z];
                            let n = pass.at(read, v);
                            count.anchor_calls += 1;
                            if let Some((id, rot)) = rule.anchors(&n, VoxelCoord(v)) {
                                count.anchors += 1;
                                found.push(Anchored {
                                    pass: pass_id,
                                    at: v,
                                    id,
                                    rot,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}
