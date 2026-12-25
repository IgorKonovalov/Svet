//! Prefabs and the 24 axis-aligned rotations.
//!
//! A [`Prefab`] is a box of voxels with one write bit per voxel: a voxel whose bit is clear is
//! left alone by a stamp. It is stored as 8³ bricks, a brick whose voxels are all the same
//! material and the same bit collapsed to one word (ADR-0066). A [`Rot`] is a signed axis
//! permutation with determinant +1. Rotating a prefab materialises a new prefab whose minimum
//! corner is again at local `(0, 0, 0)`, so a stamp's origin is always the rotated volume's
//! minimum corner. Everything here is integer arithmetic.
//!
//! A [`PrefabRegistry`] maps a prefab's content id to the prefab: a stamp op names its prefab
//! by that id, and the server, the clients and a save's header resolve it there (ADR-0014).

pub mod build;
mod levels;

pub(crate) use levels::reduce_structural_cells;
use levels::{GROUND, level_cube, levels_tiled, structural_levels};
pub use levels::{LEVEL_APRON, LEVEL_TILE};

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use crate::hash::Fnv1a;
use crate::material::{AIR, MaterialId};
use crate::mips::MipRule;
use crate::wire::{Reader, WireError};

/// One of the 24 rotations of the cube: a signed permutation matrix with determinant +1.
///
/// Row `k` of the matrix is `±e[axis[k]]`, negative when `neg[k]`, so component `k` of
/// [`Rot::apply`]'s result is `±v[axis[k]]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rot {
    axis: [u8; 3],
    neg: [bool; 3],
}

impl Default for Rot {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Rot {
    /// No rotation.
    pub const IDENTITY: Self = Self {
        axis: [0, 1, 2],
        neg: [false; 3],
    };

    /// A quarter turn about +z: `(x, y, z) -> (-y, x, z)`.
    pub const Z90: Self = Self {
        axis: [1, 0, 2],
        neg: [true, false, false],
    };

    /// The rotation whose row `k` is `±e[axis[k]]` (negative when `neg[k]`), or `None` when
    /// `axis` is not a permutation of `0, 1, 2` or the matrix is a reflection (determinant -1).
    pub fn from_rows(axis: [u8; 3], neg: [bool; 3]) -> Option<Self> {
        let mut seen = [false; 3];
        for &a in &axis {
            let slot = seen.get_mut(usize::from(a))?;
            if *slot {
                return None;
            }
            *slot = true;
        }
        let r = Self { axis, neg };
        (r.determinant() == 1).then_some(r)
    }

    /// Row `k`: the index of its non-zero entry and whether that entry is -1.
    pub fn row(self, k: usize) -> (u8, bool) {
        (self.axis[k], self.neg[k])
    }

    /// The determinant of the matrix: the permutation's parity times the product of the signs.
    /// Always +1 for a value built by this module; exposed for tests.
    pub fn determinant(self) -> i32 {
        let a = self.axis;
        // A permutation of three elements is even exactly when it is a cyclic shift.
        let even = (a[1] + 3 - a[0]) % 3 == 1 && (a[2] + 3 - a[1]) % 3 == 1;
        let mut d = if even { 1 } else { -1 };
        for &n in &self.neg {
            if n {
                d = -d;
            }
        }
        d
    }

    /// All 24 rotations, in one fixed order: axis permutations in lexicographic order, and
    /// within each, the sign patterns `neg` read as a 3-bit number (bit `k` for row `k`)
    /// ascending, keeping only those with determinant +1. The first is [`Rot::IDENTITY`].
    pub fn all() -> impl Iterator<Item = Self> {
        const PERMS: [[u8; 3]; 6] = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        PERMS.into_iter().flat_map(|axis| {
            (0u8..8).filter_map(move |bits| {
                Self::from_rows(axis, [0, 1, 2].map(|k| bits >> k & 1 != 0))
            })
        })
    }

    /// This rotation's position in [`Rot::all`], 0 to 23: the wire's rotation index.
    pub fn index(self) -> u8 {
        let i = Self::all()
            .position(|r| r == self)
            .expect("every value of Rot is one of the 24 rotations");
        i as u8
    }

    /// The rotation at position `i` of [`Rot::all`]; `None` from 24 on.
    pub fn from_index(i: u8) -> Option<Self> {
        Self::all().nth(usize::from(i))
    }

    /// The rotation that undoes this one: the transpose.
    pub fn inverse(self) -> Self {
        let mut axis = [0; 3];
        let mut neg = [false; 3];
        for k in 0..3 {
            let a = usize::from(self.axis[k]);
            axis[a] = k as u8;
            neg[a] = self.neg[k];
        }
        Self { axis, neg }
    }

    /// This rotation followed by `other`: `self.then(other).apply(v) ==
    /// other.apply(self.apply(v))`.
    pub fn then(self, other: Self) -> Self {
        let mut axis = [0; 3];
        let mut neg = [false; 3];
        for k in 0..3 {
            let a = usize::from(other.axis[k]);
            axis[k] = self.axis[a];
            neg[k] = other.neg[k] ^ self.neg[a];
        }
        Self { axis, neg }
    }

    /// The matrix times `v`. Negation wraps, so `i32::MIN` maps to itself on a negated row
    /// rather than panicking.
    pub fn apply(self, v: [i32; 3]) -> [i32; 3] {
        [0, 1, 2].map(|k| {
            let c = v[usize::from(self.axis[k])];
            if self.neg[k] { c.wrapping_neg() } else { c }
        })
    }

    /// The extent of a `size` box after this rotation (every component non-negative).
    pub fn apply_size(self, size: [u32; 3]) -> [u32; 3] {
        [0, 1, 2].map(|k| size[usize::from(self.axis[k])])
    }
}

/// A prefab brick's edge in voxels, the world's brick edge.
pub const PREFAB_BRICK_EDGE: u32 = 8;

/// Voxels in a prefab brick.
const BRICK_CELLS: usize = 512;

/// A brick word with this bit set is the index of a [`FullBrick`] in [`Prefab`]'s list.
const FULL: u32 = 1 << 31;
/// A uniform brick word with this bit set writes its material; clear, it writes nothing.
const WRITTEN: u32 = 1 << 16;

/// Class tags stored in bits `0..3` of a full brick's header word inside `Prefab::full_words`.
/// Every class places `mask: [u64; 8]` at words `1..9`, so mask reads never branch on class.
///
/// - `FB_MASK`   (1 written material):   `[hdr(m0), mask[8]]`                         =   9 words (72 B)
/// - `FB_PLANE1` (2 written materials):  `[hdr(m0,m1), mask[8], p0[8]]`                =  17 words (136 B)
/// - `FB_PLANE2` (3..=4 materials):      `[hdr(n), mask[8], p0[8], p1[8], pal[1]]`     =  26 words (208 B)
/// - `FB_PLANE4` (5..=16 materials):     `[hdr(n), mask[8], p0..p3[32], pal[4]]`       =  45 words (360 B)
/// - `FB_WIDE`   (>16 materials):        `[hdr, mask[8], voxels[128]]`                 = 137 words (1096 B)
const FB_MASK: u64 = 0;
const FB_PLANE1: u64 = 1;
const FB_PLANE2: u64 = 2;
const FB_PLANE4: u64 = 3;
const FB_WIDE: u64 = 4;

/// Uncompressed scratch brick used while assembling a [`Prefab`] before packing into
/// `full_words`. Cells outside the prefab box and masked-out cells are [`AIR`] and unwritten.
#[derive(Clone, Debug)]
pub(crate) struct RawBrick {
    pub(crate) voxels: [MaterialId; BRICK_CELLS],
    pub(crate) mask: [u64; 8],
}

/// Borrowed view of one palette-compressed non-uniform brick inside `Prefab::full_words`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FullBrickRef<'a>(&'a [u64]);

impl<'a> FullBrickRef<'a> {
    /// Write mask word for local layer `lz` (`0..8`), bit `lx + 8 * ly`.
    #[inline]
    pub(crate) fn mask_word(&self, lz: usize) -> u64 {
        self.0[1 + lz]
    }

    /// All eight write mask words.
    #[inline]
    pub(crate) fn mask(&self) -> &'a [u64] {
        &self.0[1..9]
    }

    /// Material of a written cell at layer `lz` (`0..8`) and bit `bit = lx + 8 * ly` (`0..64`).
    #[inline]
    pub(crate) fn material_at(&self, lz: usize, bit: usize) -> MaterialId {
        let h = self.0[0];
        match h & 0x7 {
            FB_MASK => ((h >> 16) & 0xFFFF) as MaterialId,
            FB_PLANE1 => {
                let idx = ((self.0[9 + lz] >> bit) & 1) as u32;
                ((h >> (16 + 16 * idx)) & 0xFFFF) as MaterialId
            }
            FB_PLANE2 => {
                let idx =
                    (((self.0[9 + lz] >> bit) & 1) | (((self.0[17 + lz] >> bit) & 1) << 1)) as u32;
                ((self.0[25] >> (16 * idx)) & 0xFFFF) as MaterialId
            }
            FB_PLANE4 => {
                let idx = (((self.0[9 + lz] >> bit) & 1)
                    | (((self.0[17 + lz] >> bit) & 1) << 1)
                    | (((self.0[25 + lz] >> bit) & 1) << 2)
                    | (((self.0[33 + lz] >> bit) & 1) << 3)) as usize;
                ((self.0[41 + idx / 4] >> (16 * (idx % 4))) & 0xFFFF) as MaterialId
            }
            _ => {
                let i = lz * 64 + bit;
                ((self.0[9 + i / 4] >> (16 * (i % 4))) & 0xFFFF) as MaterialId
            }
        }
    }

    /// `(material, written)` at brick-local `l` (each component in `0..8`).
    #[inline]
    pub(crate) fn get(&self, l: [u32; 3]) -> (MaterialId, bool) {
        let lz = l[2] as usize;
        let bit = (l[0] + PREFAB_BRICK_EDGE * l[1]) as usize;
        if (self.0[1 + lz] >> bit) & 1 == 0 {
            (AIR, false)
        } else {
            (self.material_at(lz, bit), true)
        }
    }

    /// Reads up to `len` (`1..=8`) voxels of brick row `(ly, lz)` into `out[..len]` (`AIR` where
    /// unwritten) and returns the row's low `len` write-mask bits.
    #[inline]
    fn row(&self, ly: u32, lz: u32, len: usize, out: &mut [MaterialId; 8]) -> u8 {
        let lz = lz as usize;
        let yshift = (ly * PREFAB_BRICK_EDGE) as usize;
        let row_bits = ((self.0[1 + lz] >> yshift) as u8) & (((1u16 << len) - 1) as u8);
        out[..len].fill(AIR);
        let mut bits = row_bits;
        while bits != 0 {
            let lx = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            out[lx] = self.material_at(lz, yshift + lx);
        }
        row_bits
    }

    /// Expands this packed brick back to its canonical 512-voxel + 8-mask-word form for wire
    /// encoding (`LOG_FORMAT` 3+).
    fn decode_into(&self, voxels: &mut [MaterialId; BRICK_CELLS], mask: &mut [u64; 8]) {
        mask.copy_from_slice(&self.0[1..9]);
        voxels.fill(AIR);
        for (lz, &m) in mask.iter().enumerate() {
            let mut bits = m;
            while bits != 0 {
                let b = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                voxels[lz * 64 + b] = self.material_at(lz, b);
            }
        }
    }
}

/// Packs canonical non-uniform `raw` into `out` and returns its starting word offset.
pub(crate) fn encode_full_brick(raw: &RawBrick, out: &mut Vec<u64>) -> u32 {
    let offset = u32::try_from(out.len()).expect("prefab full brick arena fits 31-bit offset");
    assert!(offset < FULL, "prefab full brick arena exceeded 2^31 words");

    let mut pal = [0u16; 17];
    let mut n = 0usize;
    'collect: for z in 0..8 {
        let mut bits = raw.mask[z];
        while bits != 0 {
            let b = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let m = raw.voxels[z * 64 + b];
            if !pal[..n].contains(&m) {
                if n == 16 {
                    n = 17;
                    break 'collect;
                }
                pal[n] = m;
                n += 1;
            }
        }
    }
    debug_assert!(n >= 1, "non-uniform brick has at least one written voxel");

    if n <= 16 {
        pal[..n].sort_unstable();
    }

    match n {
        1 => {
            out.push(FB_MASK | (u64::from(pal[0]) << 16));
            out.extend_from_slice(&raw.mask);
        }
        2 => {
            out.push(FB_PLANE1 | (u64::from(pal[0]) << 16) | (u64::from(pal[1]) << 32));
            out.extend_from_slice(&raw.mask);
            let mut p0 = [0u64; 8];
            for (z, p0z) in p0.iter_mut().enumerate() {
                let mut bits = raw.mask[z];
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if raw.voxels[z * 64 + b] == pal[1] {
                        *p0z |= 1u64 << b;
                    }
                }
            }
            out.extend_from_slice(&p0);
        }
        3..=4 => {
            out.push(FB_PLANE2 | ((n as u64) << 8));
            out.extend_from_slice(&raw.mask);
            let mut p0 = [0u64; 8];
            let mut p1 = [0u64; 8];
            for z in 0..8 {
                let mut bits = raw.mask[z];
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let m = raw.voxels[z * 64 + b];
                    let j = pal[..n].iter().position(|&x| x == m).expect("in palette");
                    if j & 1 != 0 {
                        p0[z] |= 1u64 << b;
                    }
                    if j & 2 != 0 {
                        p1[z] |= 1u64 << b;
                    }
                }
            }
            out.extend_from_slice(&p0);
            out.extend_from_slice(&p1);
            let mut pw = 0u64;
            for (j, &m) in pal[..n].iter().enumerate() {
                pw |= u64::from(m) << (16 * j);
            }
            out.push(pw);
        }
        5..=16 => {
            out.push(FB_PLANE4 | ((n as u64) << 8));
            out.extend_from_slice(&raw.mask);
            let mut planes = [[0u64; 8]; 4];
            for z in 0..8 {
                let mut bits = raw.mask[z];
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let m = raw.voxels[z * 64 + b];
                    let j = pal[..n].binary_search(&m).expect("in sorted palette");
                    for (k, plane) in planes.iter_mut().enumerate() {
                        if (j >> k) & 1 != 0 {
                            plane[z] |= 1u64 << b;
                        }
                    }
                }
            }
            for plane in &planes {
                out.extend_from_slice(plane);
            }
            let mut pwords = [0u64; 4];
            for (j, &m) in pal[..n].iter().enumerate() {
                pwords[j / 4] |= u64::from(m) << (16 * (j % 4));
            }
            out.extend_from_slice(&pwords);
        }
        _ => {
            out.push(FB_WIDE);
            out.extend_from_slice(&raw.mask);
            for chunk in 0..128 {
                let base = chunk * 4;
                let mut w = 0u64;
                for r in 0..4 {
                    let i = base + r;
                    let m = if (raw.mask[i / 64] >> (i % 64)) & 1 != 0 {
                        raw.voxels[i]
                    } else {
                        AIR
                    };
                    w |= u64::from(m) << (16 * r);
                }
                out.push(w);
            }
        }
    }
    offset
}

/// One brick of a prefab, as a stamp reads it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum BrickRef<'a> {
    /// Every cell of the brick inside the box is this material, written or not (an unwritten
    /// one is [`AIR`]).
    Uniform(MaterialId, bool),
    Full(FullBrickRef<'a>),
}

/// The index of local voxel `l` (each component under 8) in a brick.
#[inline]
fn cell_index(l: [u32; 3]) -> usize {
    (l[0] + PREFAB_BRICK_EDGE * (l[1] + PREFAB_BRICK_EDGE * l[2])) as usize
}

/// A box of voxels with a write mask, stored as 8³ bricks in a grid of `ceil(size / 8)` per
/// axis, x fastest; a brick whose voxels inside the box all hold one material and one write bit
/// is one word (ADR-0066).
///
/// The form is canonical: a brick is uniform exactly when its cells inside the box agree, a
/// masked-out voxel stores [`AIR`], and cells past the box are air and unwritten. Two prefabs
/// that write the same materials to the same cells are therefore equal, and have the same
/// [`Prefab::id`], the hash of the dense form (size, voxels, mask), so the id does not depend
/// on the storage.
#[derive(Clone, Debug)]
pub struct Prefab {
    size: [u32; 3],
    grid: [u32; 3],
    /// One word per brick: a uniform brick's material (low 16 bits) and its [`WRITTEN`] bit,
    /// or [`FULL`] and the starting word offset of its packed record in `full_words`. Shared
    /// across clones so a pending [`Turned`] stamp never copies brick buffers.
    bricks: Arc<[u32]>,
    /// Palette bit-plane packed storage for every non-uniform brick, in grid order.
    full_words: Arc<[u64]>,
    /// Number of non-uniform bricks stored in `full_words`.
    full_count: usize,
    /// [`Prefab::id`], computed on first use.
    id: OnceLock<u64>,
}

impl PartialEq for Prefab {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size
            && self.bricks == other.bricks
            && self.full_words == other.full_words
    }
}

impl Eq for Prefab {}

impl std::hash::Hash for Prefab {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.size.hash(state);
        self.bricks.hash(state);
        self.full_words.hash(state);
    }
}

/// The voxel count of `size`, or `None` when it overflows `usize`.
fn voxel_count(size: [u32; 3]) -> Option<usize> {
    size.iter()
        .try_fold(1usize, |n, &s| n.checked_mul(s as usize))
}

/// A prefab record's size, three little-endian `u32`. A dimension of zero or past `i32::MAX`
/// is [`WireError::PrefabSize`]: a zero one would count no brick and no voxel, so the other
/// two would be bounded by nothing the record holds, and no world coordinate reaches past
/// `i32::MAX`.
fn wire_size(r: &mut Reader<'_>) -> Result<[u32; 3], WireError> {
    let size = [r.u32()?, r.u32()?, r.u32()?];
    if size.iter().any(|&s| s == 0 || s > i32::MAX.unsigned_abs()) {
        return Err(WireError::PrefabSize { at: r.entry() });
    }
    Ok(size)
}

impl Prefab {
    /// The grid of a prefab of `size`: `ceil(size / 8)` bricks per axis.
    fn grid_of(size: [u32; 3]) -> [u32; 3] {
        size.map(|s| s.div_ceil(PREFAB_BRICK_EDGE))
    }

    /// Builds a prefab of `size` brick by brick, x fastest. For each brick, `hint` (its brick
    /// coordinate and the inclusive local voxel box inside the prefab it covers) may answer
    /// for every cell at once with `(material, written)`; otherwise `cell` is asked per voxel
    /// inside the box (`None` leaves the voxel unwritten).
    pub(crate) fn build(
        size: [u32; 3],
        mut hint: impl FnMut([u32; 3], [u32; 3], [u32; 3]) -> Option<(MaterialId, bool)>,
        mut cell: impl FnMut([u32; 3]) -> Option<MaterialId>,
    ) -> Self {
        let grid = Self::grid_of(size);
        let n = grid.iter().map(|&g| g as usize).product::<usize>();
        let mut bricks = Vec::with_capacity(n);
        let mut full_words = Vec::new();
        let mut full_count = 0usize;
        let e = PREFAB_BRICK_EDGE;
        let mut fb = RawBrick {
            voxels: [AIR; BRICK_CELLS],
            mask: [0; 8],
        };
        for bz in 0..grid[2] {
            for by in 0..grid[1] {
                for bx in 0..grid[0] {
                    let b = [bx, by, bz];
                    let lo = b.map(|v| v * e);
                    let hi = [0, 1, 2].map(|k| (lo[k] + e).min(size[k]) - 1);
                    if let Some((m, w)) = hint(b, lo, hi) {
                        bricks.push(uniform_word(m, w));
                        continue;
                    }
                    fb.voxels = [AIR; BRICK_CELLS];
                    fb.mask = [0; 8];
                    let mut first = None;
                    let mut same = true;
                    for z in lo[2]..=hi[2] {
                        for y in lo[1]..=hi[1] {
                            for x in lo[0]..=hi[0] {
                                let c = cell([x, y, z]);
                                let v = (c.unwrap_or(AIR), c.is_some());
                                match first {
                                    None => first = Some(v),
                                    Some(f) if f != v => same = false,
                                    Some(_) => {}
                                }
                                if let Some(m) = c {
                                    let i = cell_index([x - lo[0], y - lo[1], z - lo[2]]);
                                    fb.voxels[i] = m;
                                    fb.mask[i / 64] |= 1 << (i % 64);
                                }
                            }
                        }
                    }
                    if same {
                        let (m, w) = first.expect("a brick of the grid holds a voxel");
                        bricks.push(uniform_word(m, w));
                    } else {
                        let off = encode_full_brick(&fb, &mut full_words);
                        bricks.push(FULL | off);
                        full_count += 1;
                    }
                }
            }
        }
        Self {
            size,
            grid,
            bricks: Arc::from(bricks),
            full_words: Arc::from(full_words),
            full_count,
            id: OnceLock::new(),
        }
    }

    /// A prefab of `size` whose voxel at local `l` is `cell(l)`, `None` leaving it unwritten.
    pub fn from_fn(size: [u32; 3], cell: impl FnMut([u32; 3]) -> Option<MaterialId>) -> Self {
        Self::build(size, |_, _, _| None, cell)
    }

    /// Builds a `Prefab` from already-canonicalized brick arrays.
    pub(super) fn from_parts(
        size: [u32; 3],
        grid: [u32; 3],
        bricks: Vec<u32>,
        full_words: Vec<u64>,
        full_count: usize,
    ) -> Self {
        Self {
            size,
            grid,
            bricks: Arc::from(bricks),
            full_words: Arc::from(full_words),
            full_count,
            id: OnceLock::new(),
        }
    }

    /// Structural coarse mip levels `1..=3` in the prefab's own local frame (level `n` covers
    /// `2^n` voxels per cell, preserving 1-2 voxel roofs and battlements via any-solid
    /// coverage), for [`crate::StampedSource`]'s intersecting far-field path.
    pub(crate) fn structural_levels(&self) -> [Prefab; 3] {
        structural_levels(self)
    }

    /// The prefab's levels 1 to 3 under `rule` (ADR-0091's far copies): per level the cells as
    /// a prefab (unwritten where the rule leaves air) trimmed to its written cells, and
    /// `anchor`'s voxel in that prefab's voxel frame (cell `c` covers voxels `c * 2^level` on),
    /// or `None` where the rule leaves the level empty.
    ///
    /// Each level is reduced on its own lattice, which puts local voxel `anchor` at the middle
    /// of a cell in x and y (voxel `2^(level - 1)` of it) and on a cell's floor in z: a trunk
    /// about the anchor's column falls in one column of cells rather than split over four.
    ///
    /// The prefab is reduced standing on ground, as the world's downsample reduces it: every
    /// voxel it leaves unwritten at or under the anchor's z is a stand-in ground, every other one
    /// air, and a cell the stand-in wins is left unwritten (the world's own ground shows there).
    /// So a trunk's foot keeps its cells where the ground beside it makes them solid. The cells
    /// are [`crate::lod::cube_levels`]'s over a cube holding the box (the largest of its edges plus
    /// the lattice's offset, rounded up to 8), so exposure is read inside that cube only.
    ///
    /// **Tile by tile.** The cube is reduced in tiles of [`LEVEL_TILE`] voxels, each read with
    /// an apron of [`LEVEL_APRON`] voxels (what the half rule's exposure reads through three
    /// levels), all three levels from one pass. A voxel of the apron outside the cube is a
    /// sentinel solid: it never joins a cell inside the cube (the tiles and the cube are
    /// aligned to 8) and hides its neighbour's face, as the cube's own boundary does. A tile
    /// whose region holds no written brick of the prefab is skipped, and the cells kept go to
    /// a [`crate::grow::SparseBricks`]. So the build holds one tile and the cells kept, not the
    /// cube, and the copies equal [`Prefab::levels_cube`]'s byte for byte.
    pub fn levels(&self, anchor: [i32; 3], rule: MipRule) -> [Option<(Prefab, [i32; 3])>; 3] {
        levels_tiled(self, anchor, rule)
    }

    /// [`Prefab::levels`] through one dense cube per level (2 bytes a voxel of the cube): the
    /// reference the tiled build equals.
    pub fn levels_cube(&self, anchor: [i32; 3], rule: MipRule) -> [Option<(Prefab, [i32; 3])>; 3] {
        [1u8, 2, 3].map(|n| self.level(anchor, rule, n))
    }

    /// Level `n` of [`Prefab::levels_cube`].
    fn level(&self, anchor: [i32; 3], rule: MipRule, n: u8) -> Option<(Prefab, [i32; 3])> {
        let (o, edge) = level_cube(self.size, anchor, n);
        let idx = |c: [i32; 3], e: i32| (c[0] + e * (c[1] + e * c[2])) as usize;
        let mut l0 = vec![AIR; (edge * edge * edge) as usize];
        for z in 0..edge {
            for y in 0..edge {
                for x in 0..edge {
                    let l = [x - o[0], y - o[1], z - o[2]];
                    let m = match self.get(l) {
                        Some(m) => m,
                        None if l[2] <= anchor[2] => GROUND,
                        None => AIR,
                    };
                    l0[idx([x, y, z], edge)] = m;
                }
            }
        }
        let [l1, l2, l3] = crate::mips::cube_levels(&l0, edge, rule);
        let cells = [l1, l2, l3].into_iter().nth(usize::from(n - 1))?;
        let c_edge = edge >> n;
        let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
        for z in 0..c_edge {
            for y in 0..c_edge {
                for x in 0..c_edge {
                    if !matches!(cells[idx([x, y, z], c_edge)], AIR | GROUND) {
                        let c = [x, y, z];
                        lo = [0, 1, 2].map(|k| lo[k].min(c[k]));
                        hi = [0, 1, 2].map(|k| hi[k].max(c[k]));
                    }
                }
            }
        }
        if lo[0] > hi[0] {
            return None;
        }
        let size = [0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32);
        let p = Prefab::from_fn(size, |l| {
            let c = [0, 1, 2].map(|k| l[k] as i32 + lo[k]);
            Some(cells[idx(c, c_edge)]).filter(|&m| m != AIR && m != GROUND)
        });
        let origin = [0, 1, 2].map(|k| anchor[k] + o[k] - (lo[k] << n));
        Some((p, origin))
    }

    /// A prefab of `size` whose every voxel is `material`, written: one word a brick, no voxel
    /// visited. Stamped with [`AIR`], it clears its box.
    pub fn uniform(size: [u32; 3], material: MaterialId) -> Self {
        Self::build(size, |_, _, _| Some((material, true)), |_| Some(material))
    }

    /// A prefab of `size` from `voxels` (x fastest) and a write mask (bit `i % 64` of word
    /// `i / 64` for voxel `i`); `None` writes every voxel. A masked-out voxel's value is
    /// dropped (stored as [`AIR`]).
    ///
    /// # Panics
    ///
    /// When `voxels` does not hold exactly `sx * sy * sz` values, or `mask` does not hold
    /// exactly `voxels.len().div_ceil(64)` words, or when `sx * sy * sz` overflows `usize`.
    pub fn new(size: [u32; 3], voxels: Vec<MaterialId>, mask: Option<Vec<u64>>) -> Self {
        let n = voxel_count(size)
            .expect("prefab voxel count does not match its size: the size overflows usize");
        assert_eq!(
            voxels.len(),
            n,
            "prefab voxel count does not match its size"
        );
        if let Some(m) = &mask {
            assert_eq!(
                m.len(),
                n.div_ceil(64),
                "prefab mask length does not match its size"
            );
        }
        let s = size.map(|v| v as usize);
        Self::from_fn(size, |l| {
            let i = l[0] as usize + s[0] * (l[1] as usize + s[1] * l[2] as usize);
            let written = mask.as_ref().is_none_or(|m| m[i / 64] >> (i % 64) & 1 != 0);
            written.then(|| voxels[i])
        })
    }

    /// A cube of edge `edge` whose surface voxels are `shell` and whose interior is air,
    /// every voxel written. A fixture for tests, benches and testbeds.
    pub fn vault(edge: u32, shell: MaterialId) -> Self {
        Self::from_fn([edge; 3], |l| {
            let surface = l.iter().any(|&c| c == 0 || c + 1 == edge);
            Some(if surface { shell } else { AIR })
        })
    }

    /// Voxels along each axis.
    pub fn size(&self) -> [u32; 3] {
        self.size
    }

    /// Voxels in the box, written or not.
    pub fn len(&self) -> usize {
        voxel_count(self.size).unwrap_or(usize::MAX)
    }

    /// Whether the prefab has no voxel: some axis is 0 long.
    pub fn is_empty(&self) -> bool {
        self.size.contains(&0)
    }

    /// The brick grid: bricks per axis.
    pub fn grid(&self) -> [u32; 3] {
        self.grid
    }

    /// The bricks stored as one word and the bricks stored packed in `full_words`.
    pub fn brick_counts(&self) -> (usize, usize) {
        (self.bricks.len() - self.full_count, self.full_count)
    }

    /// Bytes the prefab holds in RAM: the struct, a word per brick and the packed full-brick
    /// arena.
    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.bricks.len() * size_of::<u32>()
            + self.full_words.len() * size_of::<u64>()
    }

    /// Whether `self` and `other` share the same underlying `Arc`-backed brick buffers.
    #[cfg(feature = "bench-internals")]
    #[doc(hidden)]
    pub fn shares_bricks(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.bricks, &other.bricks) && Arc::ptr_eq(&self.full_words, &other.full_words)
    }

    /// Brick `b` (inside the grid).
    #[inline]
    pub(crate) fn brick(&self, b: [u32; 3]) -> BrickRef<'_> {
        let i = b[0] as usize
            + self.grid[0] as usize * (b[1] as usize + self.grid[1] as usize * b[2] as usize);
        let w = self.bricks[i];
        if w & FULL != 0 {
            BrickRef::Full(FullBrickRef(&self.full_words[(w & !FULL) as usize..]))
        } else {
            BrickRef::Uniform(w as u16, w & WRITTEN != 0)
        }
    }

    /// The material and write bit of local voxel `l`, inside the box.
    #[inline]
    pub(crate) fn cell(&self, l: [u32; 3]) -> (MaterialId, bool) {
        let e = PREFAB_BRICK_EDGE;
        match self.brick(l.map(|v| v / e)) {
            BrickRef::Uniform(m, w) => (m, w),
            BrickRef::Full(f) => f.get(l.map(|v| v % e)),
        }
    }

    /// Visits every written voxel `(local, material)` brick by brick, skipping unwritten bricks
    /// and unwritten mask bits.
    pub fn for_each_written(&self, mut f: impl FnMut([u32; 3], MaterialId)) {
        let e = PREFAB_BRICK_EDGE;
        for bz in 0..self.grid[2] {
            let z0 = bz * e;
            let z1 = (z0 + e).min(self.size[2]);
            for by in 0..self.grid[1] {
                let y0 = by * e;
                let y1 = (y0 + e).min(self.size[1]);
                for bx in 0..self.grid[0] {
                    let x0 = bx * e;
                    let x1 = (x0 + e).min(self.size[0]);
                    match self.brick([bx, by, bz]) {
                        BrickRef::Uniform(_, false) => {}
                        BrickRef::Uniform(m, true) => {
                            for z in z0..z1 {
                                for y in y0..y1 {
                                    for x in x0..x1 {
                                        f([x, y, z], m);
                                    }
                                }
                            }
                        }
                        BrickRef::Full(fb) => {
                            for lz in 0..(z1 - z0) as usize {
                                let mut bits = fb.mask_word(lz);
                                while bits != 0 {
                                    let bit = bits.trailing_zeros() as usize;
                                    bits &= bits - 1;
                                    let lx = (bit & 7) as u32;
                                    let ly = (bit >> 3) as u32;
                                    f([x0 + lx, y0 + ly, z0 + lz as u32], fb.material_at(lz, bit));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// The material a stamp writes at local voxel `l`: `None` outside the box and where the
    /// mask is clear.
    pub fn get(&self, l: [i32; 3]) -> Option<MaterialId> {
        let mut u = [0u32; 3];
        for k in 0..3 {
            u[k] = u32::try_from(l[k]).ok().filter(|&c| c < self.size[k])?;
        }
        let (m, w) = self.cell(u);
        w.then_some(m)
    }

    /// Written voxels.
    pub fn written_count(&self) -> usize {
        let e = PREFAB_BRICK_EDGE;
        let mut n = 0;
        for bz in 0..self.grid[2] {
            for by in 0..self.grid[1] {
                for bx in 0..self.grid[0] {
                    let b = [bx, by, bz];
                    n += match self.brick(b) {
                        BrickRef::Uniform(_, true) => (0..3)
                            .map(|k| ((b[k] * e + e).min(self.size[k]) - b[k] * e) as usize)
                            .product(),
                        BrickRef::Uniform(_, false) => 0,
                        BrickRef::Full(f) => f.mask().iter().map(|w| w.count_ones() as usize).sum(),
                    };
                }
            }
        }
        n
    }

    /// Visits every voxel in the dense order `x + sx (y + sy z)`: a whole line along x at once
    /// when every brick it crosses is uniform with one value ([`Line::Same`]), else a row of up
    /// to eight voxels at a time ([`Line::Cells`]).
    fn rows(&self, mut f: impl FnMut(Line<'_>)) {
        let e = PREFAB_BRICK_EDGE;
        let g = self.grid.map(|v| v as usize);
        // Per brick row (by, bz), the one value of every brick along x, when they share one.
        let mut same = Vec::with_capacity(g[1] * g[2]);
        for bz in 0..self.grid[2] {
            for by in 0..self.grid[1] {
                let mut v = None;
                for bx in 0..self.grid[0] {
                    match self.brick([bx, by, bz]) {
                        BrickRef::Uniform(m, w) if v.is_none_or(|s| s == (m, w)) => {
                            v = Some((m, w));
                        }
                        _ => {
                            v = None;
                            break;
                        }
                    }
                }
                same.push(v);
            }
        }
        let mut row = [AIR; 8];
        for z in 0..self.size[2] {
            for y in 0..self.size[1] {
                if let Some((m, w)) = same[(y / e) as usize + g[1] * (z / e) as usize] {
                    f(Line::Same(m, w, self.size[0]));
                    continue;
                }
                for bx in 0..self.grid[0] {
                    let len = ((bx * e + e).min(self.size[0]) - bx * e) as usize;
                    let bits = match self.brick([bx, y / e, z / e]) {
                        BrickRef::Uniform(m, w) => {
                            row[..len].fill(m);
                            if w { ((1u16 << len) - 1) as u8 } else { 0 }
                        }
                        BrickRef::Full(fb) => fb.row(y % e, z % e, len, &mut row),
                    };
                    f(Line::Cells(&row[..len], bits));
                }
            }
        }
    }

    /// FNV-1a 64 over the dense form: the size (three little-endian `u32`), the voxels
    /// (little-endian `u16`, x fastest, [`AIR`] where the mask is clear) and the mask words
    /// (little-endian `u64`, bit `i % 64` of word `i / 64` for voxel `i`, bits past the last
    /// voxel clear). Streamed from the bricks; computed once and kept.
    pub fn id(&self) -> u64 {
        *self.id.get_or_init(|| {
            let mut h = Fnv1a::default();
            for s in self.size {
                h.write(&s.to_le_bytes());
            }
            let mut buf = [0u8; 16];
            // A run of air voxels is a run of zero bytes, each of which only multiplies the
            // state by the prime: the run is one multiplication by the prime's power.
            let mut zeros = 0u64;
            self.rows(|line| match line {
                Line::Same(AIR, _, n) => zeros += 2 * u64::from(n),
                Line::Same(m, _, n) => {
                    fnv_zeros(&mut h, std::mem::take(&mut zeros));
                    for _ in 0..n {
                        h.write(&m.to_le_bytes());
                    }
                }
                Line::Cells(row, _) if row.iter().all(|&v| v == AIR) => {
                    zeros += 2 * row.len() as u64;
                }
                Line::Cells(row, _) => {
                    fnv_zeros(&mut h, std::mem::take(&mut zeros));
                    for (k, v) in row.iter().enumerate() {
                        buf[2 * k..2 * k + 2].copy_from_slice(&v.to_le_bytes());
                    }
                    h.write(&buf[..2 * row.len()]);
                }
            });
            fnv_zeros(&mut h, zeros);
            let (mut word, mut filled) = (0u64, 0u32);
            // Appends the `len` (at most 64) low bits of `bits`, writing each full word.
            let mut push = |h: &mut Fnv1a, bits: u64, len: u32| {
                word |= bits << filled;
                if filled + len >= 64 {
                    h.write(&word.to_le_bytes());
                    let used = 64 - filled;
                    word = if used < len { bits >> used } else { 0 };
                    filled = len - used;
                } else {
                    filled += len;
                }
            };
            self.rows(|line| match line {
                Line::Same(_, w, mut n) => {
                    while n > 0 {
                        let len = n.min(64);
                        let bits = if w { u64::MAX >> (64 - len) } else { 0 };
                        push(&mut h, bits, len);
                        n -= len;
                    }
                }
                Line::Cells(row, bits) => push(&mut h, u64::from(bits), row.len() as u32),
            });
            if filled > 0 {
                h.write(&word.to_le_bytes());
            }
            h.finish()
        })
    }

    /// Bytes of [`Prefab::encode`]'s output: 12, then per brick a tag byte and 0 (unwritten),
    /// 2 (one material) or 1088 (a stored brick) bytes.
    pub fn encoded_len(&self) -> usize {
        12 + self
            .bricks
            .iter()
            .map(|&w| match w {
                w if w & FULL != 0 => 1 + 2 * BRICK_CELLS + 64,
                w if w & WRITTEN != 0 => 3,
                _ => 1,
            })
            .sum::<usize>()
    }

    /// Appends the brick form (`LOG_FORMAT` 3): the size as three little-endian `u32`, then
    /// each brick in grid order (x fastest) as a tag byte: 0 for a brick that writes nothing;
    /// 1 and a little-endian `u16` for a brick that writes one material; 2, the 512 materials
    /// as little-endian `u16` (x fastest) and the 8 mask words as little-endian `u64` for a
    /// stored brick.
    pub fn encode(&self, out: &mut Vec<u8>) {
        for s in self.size {
            out.extend_from_slice(&s.to_le_bytes());
        }
        let mut voxels = [AIR; BRICK_CELLS];
        let mut mask = [0u64; 8];
        for &w in self.bricks.iter() {
            if w & FULL != 0 {
                out.push(2);
                let f = FullBrickRef(&self.full_words[(w & !FULL) as usize..]);
                f.decode_into(&mut voxels, &mut mask);
                for v in &voxels {
                    out.extend_from_slice(&v.to_le_bytes());
                }
                for m in &mask {
                    out.extend_from_slice(&m.to_le_bytes());
                }
            } else if w & WRITTEN != 0 {
                out.push(1);
                out.extend_from_slice(&(w as u16).to_le_bytes());
            } else {
                out.push(0);
            }
        }
    }

    /// Reads a prefab as [`Prefab::encode`] writes it (`LOG_FORMAT` 3). Bytes that end inside
    /// it (or a grid of more bricks than the bytes left) are [`WireError::Truncated`], a size
    /// with a dimension of zero or past `i32::MAX` [`WireError::PrefabSize`], a brick tag past
    /// 2 [`WireError::UnknownKind`]; the value
    /// is made canonical (a stored brick that is uniform collapses, masked-out and overhanging
    /// cells become unwritten air), so a caller that knows the id checks it against
    /// [`Prefab::id`].
    pub fn decode(r: &mut Reader<'_>) -> Result<Self, WireError> {
        let size = wire_size(r)?;
        let grid = Self::grid_of(size);
        // Every brick is at least its tag byte, so a grid of more bricks than the bytes left
        // ends inside the record; with no dimension zero, that also bounds each grid axis
        // (and what `rows` allocates per brick row) by the bytes present.
        let n = grid
            .iter()
            .try_fold(1usize, |n, &g| n.checked_mul(g as usize))
            .filter(|&n| n <= r.remaining())
            .ok_or(WireError::Truncated { at: r.entry() })?;
        /// Cap decoded brick grid count (`64^3 = 262,144` bricks = `512^3` voxels) so a compact
        /// malicious record of `Uniform` bricks cannot trigger billion-step FNV hashing in `id()`.
        const MAX_DECODE_BRICKS: usize = 262_144;
        if n > MAX_DECODE_BRICKS {
            return Err(WireError::PrefabSize { at: r.entry() });
        }
        let e = PREFAB_BRICK_EDGE;
        let g0 = grid[0] as usize;
        let g1 = grid[1] as usize;
        let mut words = Vec::with_capacity(n);
        let mut full_words = Vec::new();
        let mut full_count = 0usize;
        let mut raw_brick = RawBrick {
            voxels: [AIR; BRICK_CELLS],
            mask: [0; 8],
        };
        for idx in 0..n {
            match r.u8()? {
                0 => words.push(uniform_word(AIR, false)),
                1 => words.push(uniform_word(r.u16()?, true)),
                2 => {
                    let raw = r.take(2 * BRICK_CELLS + 64)?;
                    let bx = (idx % g0) as u32;
                    let by = ((idx / g0) % g1) as u32;
                    let bz = (idx / (g0 * g1)) as u32;
                    let sx = (size[0] - bx * e).min(e);
                    let sy = (size[1] - by * e).min(e);
                    let sz = (size[2] - bz * e).min(e);
                    let mut raw_mask = [0u64; 8];
                    for (m, b) in raw_mask
                        .iter_mut()
                        .zip(raw[2 * BRICK_CELLS..].chunks_exact(8))
                    {
                        *m = u64::from_le_bytes(b.try_into().expect("chunks of 8"));
                    }
                    raw_brick.voxels = [AIR; BRICK_CELLS];
                    raw_brick.mask = [0; 8];
                    let mut first: Option<(MaterialId, bool)> = None;
                    let mut same = true;
                    for z in 0..sz {
                        let mz = raw_mask[z as usize];
                        let mut out_mask = 0u64;
                        for y in 0..sy {
                            for x in 0..sx {
                                let i = cell_index([x, y, z]);
                                let bit = (y * e + x) as usize;
                                let written = (mz >> bit) & 1 != 0;
                                let m = if written {
                                    let p = 2 * i;
                                    u16::from_le_bytes([raw[p], raw[p + 1]])
                                } else {
                                    AIR
                                };
                                let v = (m, written);
                                match first {
                                    None => first = Some(v),
                                    Some(f) if f != v => same = false,
                                    Some(_) => {}
                                }
                                if written {
                                    raw_brick.voxels[i] = m;
                                    out_mask |= 1u64 << bit;
                                }
                            }
                        }
                        raw_brick.mask[z as usize] = out_mask;
                    }
                    if same {
                        let (m, w) = first.expect("a brick of the grid holds a voxel");
                        words.push(uniform_word(m, w));
                    } else {
                        let off = encode_full_brick(&raw_brick, &mut full_words);
                        words.push(FULL | off);
                        full_count += 1;
                    }
                }
                t => return Err(WireError::UnknownKind(t)),
            }
        }
        Ok(Self {
            size,
            grid,
            bricks: Arc::from(words),
            full_words: Arc::from(full_words),
            full_count,
            id: OnceLock::new(),
        })
    }

    /// Reads a prefab in the dense form of `LOG_FORMAT` 2: the size as three little-endian
    /// `u32`, the voxels as little-endian `u16` (x fastest), the mask words as little-endian
    /// `u64`. A size whose voxels or mask would run past the bytes is
    /// [`WireError::Truncated`], one with a dimension of zero or past `i32::MAX`
    /// [`WireError::PrefabSize`]; the value is made canonical as by [`Prefab::new`].
    pub fn decode_dense(r: &mut Reader<'_>) -> Result<Self, WireError> {
        let size = wire_size(r)?;
        let truncated = WireError::Truncated { at: r.entry() };
        let n = voxel_count(size).ok_or(truncated)?;
        let raw = r.take(n.checked_mul(2).ok_or(truncated)?)?;
        let voxels = raw
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        let raw = r.take(n.div_ceil(64) * 8)?;
        let mask: Vec<u64> = raw
            .chunks_exact(8)
            .map(|b| u64::from_le_bytes(b.try_into().expect("chunks of 8")))
            .collect();
        let mut mask = mask;
        if n % 64 != 0
            && let Some(last) = mask.last_mut()
        {
            *last &= (1u64 << (n % 64)) - 1;
        }
        Ok(Self::new(size, voxels, Some(mask)))
    }

    /// This prefab turned by `rot` and moved back so its minimum corner is local
    /// `(0, 0, 0)`. Destination component `k` reads source axis `axis[k]`, mirrored across
    /// that axis when the row is negative. A destination brick whose source voxels all lie in
    /// uniform bricks of one value is one word without a voxel visited.
    pub fn rotated(&self, rot: Rot) -> Self {
        if rot == Rot::IDENTITY {
            return self.clone();
        }
        let size = rot.apply_size(self.size);
        let src = |d: [u32; 3]| {
            let mut s = [0u32; 3];
            for (k, &dk) in d.iter().enumerate() {
                let (a, neg) = rot.row(k);
                let a = usize::from(a);
                s[a] = if neg { self.size[a] - 1 - dk } else { dk };
            }
            s
        };
        let e = PREFAB_BRICK_EDGE;
        Self::build(
            size,
            |_, lo, hi| {
                // The source box the destination box reads, then every source brick it meets.
                let (a, b) = (src(lo), src(hi));
                let slo = [0, 1, 2].map(|k| a[k].min(b[k]) / e);
                let shi = [0, 1, 2].map(|k| a[k].max(b[k]) / e);
                let mut seen: Option<(MaterialId, bool)> = None;
                for z in slo[2]..=shi[2] {
                    for y in slo[1]..=shi[1] {
                        for x in slo[0]..=shi[0] {
                            match self.brick([x, y, z]) {
                                BrickRef::Uniform(m, w) if seen.is_none_or(|s| s == (m, w)) => {
                                    seen = Some((m, w));
                                }
                                _ => return None,
                            }
                        }
                    }
                }
                seen
            },
            |d| {
                let (m, w) = self.cell(src(d));
                w.then_some(m)
            },
        )
    }
}

/// A prefab read through one of the 24 rotations without a copy: its voxels are
/// [`Prefab::rotated`]'s, voxel for voxel, read from the one stored prefab.
#[derive(Clone, Debug)]
pub struct Turned {
    /// The stored prefab.
    pub prefab: Arc<Prefab>,
    /// The rotation it is read through.
    pub rot: Rot,
}

impl Turned {
    /// `prefab` read through `rot`.
    pub fn new(prefab: Arc<Prefab>, rot: Rot) -> Self {
        Self { prefab, rot }
    }

    /// The turned box's extent.
    pub fn size(&self) -> [u32; 3] {
        self.rot.apply_size(self.prefab.size)
    }

    /// The stored prefab's voxel that turned voxel `d` (inside the turned box) reads.
    #[inline]
    pub fn source(&self, d: [u32; 3]) -> [u32; 3] {
        let mut s = [0u32; 3];
        for (k, &dk) in d.iter().enumerate() {
            let (a, neg) = self.rot.row(k);
            let a = usize::from(a);
            s[a] = if neg {
                self.prefab.size[a] - 1 - dk
            } else {
                dk
            };
        }
        s
    }

    /// The turned voxel stored voxel `s` lands on.
    #[inline]
    pub fn dest(&self, s: [u32; 3]) -> [u32; 3] {
        [0, 1, 2].map(|k| {
            let (a, neg) = self.rot.row(k);
            let a = usize::from(a);
            if neg {
                self.prefab.size[a] - 1 - s[a]
            } else {
                s[a]
            }
        })
    }

    /// The material a stamp writes at turned voxel `l`: `None` outside the box and where the
    /// mask is clear.
    pub fn get(&self, l: [i32; 3]) -> Option<MaterialId> {
        let size = self.size();
        let mut d = [0u32; 3];
        for k in 0..3 {
            d[k] = u32::try_from(l[k]).ok().filter(|&c| c < size[k])?;
        }
        let (m, w) = self.prefab.cell(self.source(d));
        w.then_some(m)
    }

    /// Visits every written voxel `(turned_local, material)` by iterating the stored prefab's
    /// non-empty bricks and mapping each written voxel through [`Self::dest`].
    pub fn for_each_written(&self, mut f: impl FnMut([u32; 3], MaterialId)) {
        if self.rot == Rot::IDENTITY {
            self.prefab.for_each_written(f);
        } else {
            self.prefab.for_each_written(|s, m| f(self.dest(s), m));
        }
    }

    /// The turned prefab as its own copy ([`Prefab::rotated`]).
    pub fn materialize(&self) -> Prefab {
        self.prefab.rotated(self.rot)
    }
}

/// One step of [`Prefab::rows`]: a whole line of one material and write bit and its length,
/// or up to eight voxels of a brick row and their write bits.
enum Line<'a> {
    Same(MaterialId, bool, u32),
    Cells(&'a [MaterialId], u8),
}

/// FNV-1a 64 over `n` zero bytes: XOR with zero leaves the state, so it is the state times
/// the prime to the `n`th power, by squaring.
fn fnv_zeros(h: &mut Fnv1a, mut n: u64) {
    let mut p = 0x0000_0100_0000_01b3u64;
    while n > 0 {
        if n & 1 != 0 {
            h.0 = h.0.wrapping_mul(p);
        }
        p = p.wrapping_mul(p);
        n >>= 1;
    }
}

/// A uniform brick's word.
fn uniform_word(m: MaterialId, written: bool) -> u32 {
    if written { u32::from(m) | WRITTEN } else { 0 }
}

/// Two different prefabs with one content id: the registry keeps the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PrefabCollision {
    /// The content id both prefabs hash to.
    pub id: u64,
}

impl std::fmt::Display for PrefabCollision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "another prefab is registered under id {:#018x}", self.id)
    }
}

impl std::error::Error for PrefabCollision {}

/// Prefabs by content id ([`Prefab::id`]), ascending by id. A stamp op names its prefab by
/// id; whoever applies it resolves the id here (ADR-0014).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrefabRegistry {
    by_id: BTreeMap<u64, Arc<Prefab>>,
}

impl PrefabRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `prefab` under its id and returns the id. Registering an equal prefab again
    /// is a no-op; a different prefab with the same id is refused and the first one kept.
    pub fn register(&mut self, prefab: Arc<Prefab>) -> Result<u64, PrefabCollision> {
        let id = prefab.id();
        match self.by_id.get(&id) {
            Some(have) if **have != *prefab => Err(PrefabCollision { id }),
            Some(_) => Ok(id),
            None => {
                self.by_id.insert(id, prefab);
                Ok(id)
            }
        }
    }

    /// The prefab registered under `id`.
    pub fn get(&self, id: u64) -> Option<&Arc<Prefab>> {
        self.by_id.get(&id)
    }

    /// Whether a prefab is registered under `id`.
    pub fn contains(&self, id: u64) -> bool {
        self.by_id.contains_key(&id)
    }

    /// Every registered prefab with its id, ascending by id.
    pub fn iter(&self) -> impl Iterator<Item = (u64, &Arc<Prefab>)> {
        self.by_id.iter().map(|(&id, p)| (id, p))
    }

    /// Prefabs registered.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether no prefab is registered.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// The registered prefabs whose ids are in `ids`; ids not registered are skipped.
    pub fn subset(&self, ids: impl IntoIterator<Item = u64>) -> Self {
        let by_id = ids
            .into_iter()
            .filter_map(|id| self.by_id.get(&id).map(|p| (id, p.clone())))
            .collect();
        Self { by_id }
    }
}
