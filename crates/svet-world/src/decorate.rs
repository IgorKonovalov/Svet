//! Decoration: a seeded pass that rewrites each generated chunk's voxels by rules over the
//! inner source's voxels around them, the rules supplied by the consumer.
//!
//! [`DecoratedSource`] wraps a [`WorldSource`] as [`crate::StampedSource`] does. For each chunk
//! it asks the inner source for the chunk grown by a halo of the rule's reach on every side
//! ([`WorldSource::halo`]), then calls [`Decoration::decide`] for every voxel of the chunk with
//! a [`Neighbourhood`] that reads the inner voxels within that reach. The pass is pull-style:
//! a chunk reads only the inner source's voxels, never the pass's output in another chunk, so
//! a chunk's result is the same in any generation order and on any thread. [`order_check`]
//! asserts that for a consumer's own rules.

use std::collections::BTreeMap;

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::coords::{
    BRICK_EDGE, BRICK_VOXELS, CHUNK_BRICKS, CHUNK_EDGE, ChunkCoord, ChunkExtent, VoxelCoord,
    brick_of_slot, index_in_brick,
};
use crate::hash::{Fnv1a, ValueNoise, hash3, mix64};
use crate::material::{AIR, MaterialId};
use crate::raycast::Face;
use crate::source::WorldSource;

/// The largest reach a rule may declare, in voxels.
pub const MAX_REACH: u8 = 16;

/// A box of voxels, x-fastest: a chunk grown by a margin on every side
/// ([`Halo::around`]), or any box a test or a hand-built neighbourhood needs
/// ([`Halo::with_box`]). A fresh halo is all air.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Halo {
    min: [i32; 3],
    size: [i32; 3],
    voxels: Vec<MaterialId>,
}

impl Halo {
    /// Chunk `coord` grown by `margin` voxels on every side, all air.
    pub fn around(coord: ChunkCoord, margin: u8) -> Self {
        let m = i32::from(margin);
        let min = coord.min_voxel().0.map(|c| c - m);
        Self::with_box(VoxelCoord(min), [CHUNK_EDGE + 2 * m; 3])
    }

    /// The box from `min` spanning `size` voxels on each axis, all air.
    pub fn with_box(min: VoxelCoord, size: [i32; 3]) -> Self {
        assert!(
            size.iter().all(|&s| s >= 0),
            "a halo's size is not negative"
        );
        let n = size.iter().map(|&s| s as usize).product();
        Self {
            min: min.0,
            size,
            voxels: vec![AIR; n],
        }
    }

    /// The box's minimum voxel.
    pub fn min(&self) -> VoxelCoord {
        VoxelCoord(self.min)
    }

    /// Voxels along each axis.
    pub fn size(&self) -> [i32; 3] {
        self.size
    }

    pub fn contains(&self, v: VoxelCoord) -> bool {
        (0..3).all(|k| v.0[k] >= self.min[k] && v.0[k] - self.min[k] < self.size[k])
    }

    fn index(&self, v: [i32; 3]) -> usize {
        let l = [0, 1, 2].map(|k| (v[k] - self.min[k]) as usize);
        let s = self.size.map(|s| s as usize);
        l[0] + s[0] * (l[1] + s[1] * l[2])
    }

    /// The material at `v`. Panics when `v` is outside the box.
    pub fn get(&self, v: VoxelCoord) -> MaterialId {
        assert!(self.contains(v), "{v:?} is outside the halo");
        self.voxels[self.index(v.0)]
    }

    /// Sets the material at `v`. Panics when `v` is outside the box.
    pub fn set(&mut self, v: VoxelCoord, m: MaterialId) {
        assert!(self.contains(v), "{v:?} is outside the halo");
        let i = self.index(v.0);
        self.voxels[i] = m;
    }

    /// Every voxel of the box from `f` of its world coordinate, x-fastest.
    pub fn fill_with(&mut self, mut f: impl FnMut([i32; 3]) -> MaterialId) {
        let mut i = 0;
        for z in 0..self.size[2] {
            for y in 0..self.size[1] {
                for x in 0..self.size[0] {
                    self.voxels[i] = f([self.min[0] + x, self.min[1] + y, self.min[2] + z]);
                    i += 1;
                }
            }
        }
    }

    /// Every voxel of the box set to `m`.
    pub fn fill(&mut self, m: MaterialId) {
        self.voxels.fill(m);
    }

    /// Copies the voxels of `chunk`, generated at `coord`, that lie inside the box.
    pub fn copy_chunk(&mut self, coord: ChunkCoord, chunk: &Chunk) {
        let cmin = coord.min_voxel().0;
        let hi_box = [0, 1, 2].map(|k| self.min[k] + self.size[k]);
        let mut decoded = [AIR; BRICK_VOXELS];
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let bmin = [0, 1, 2].map(|k| cmin[k] + b[k] * BRICK_EDGE);
            let lo = [0, 1, 2].map(|k| bmin[k].max(self.min[k]));
            let hi = [0, 1, 2].map(|k| (bmin[k] + BRICK_EDGE).min(hi_box[k]));
            if (0..3).any(|k| lo[k] >= hi[k]) {
                continue;
            }
            let brick = chunk.brick(slot);
            if let Brick::Full(_) = brick {
                brick.decode(&mut decoded);
            }
            for z in lo[2]..hi[2] {
                for y in lo[1]..hi[1] {
                    let row = self.index([lo[0], y, z]);
                    for x in lo[0]..hi[0] {
                        let m = match brick {
                            Brick::Uniform(m) => *m,
                            Brick::Full(_) => {
                                decoded[index_in_brick([x - bmin[0], y - bmin[1], z - bmin[2]])]
                            }
                        };
                        self.voxels[row + (x - lo[0]) as usize] = m;
                    }
                }
            }
        }
    }
}

/// What a rule sees at one voxel: the inner source's voxels within the rule's reach, the
/// pass's seed and the voxel itself. Every read is integer; a read past the reach panics,
/// because the halo holds only the reach and a rule reading further would see voxels that
/// differ by which chunk is generating.
#[derive(Clone, Copy, Debug)]
pub struct Neighbourhood<'a> {
    halo: &'a Halo,
    reach: i32,
    seed: u64,
    at: [i32; 3],
    /// Index of `at` in the halo.
    centre: usize,
}

impl<'a> Neighbourhood<'a> {
    /// The neighbourhood of `at` over `halo`, reading up to `reach` voxels away on each axis.
    /// Panics when the box of `at` grown by `reach` is not inside the halo.
    pub fn new(halo: &'a Halo, reach: u8, seed: u64, at: VoxelCoord) -> Self {
        let r = i32::from(reach);
        let lo = VoxelCoord(at.0.map(|c| c - r));
        let hi = VoxelCoord(at.0.map(|c| c + r));
        assert!(
            halo.contains(lo) && halo.contains(hi),
            "the reach {reach} of {at:?} leaves the halo"
        );
        Self::within(halo, r, seed, at.0)
    }

    /// [`Neighbourhood::new`] for a caller that has placed `at` at least `reach` inside the
    /// halo.
    fn within(halo: &'a Halo, reach: i32, seed: u64, at: [i32; 3]) -> Self {
        Self {
            halo,
            reach,
            seed,
            at,
            centre: halo.index(at),
        }
    }

    /// The voxel being decided.
    pub fn at(&self) -> VoxelCoord {
        VoxelCoord(self.at)
    }

    /// The inner material of the voxel being decided.
    pub fn material(&self) -> MaterialId {
        self.halo.voxels[self.centre]
    }

    /// The inner material at offset `d` from the voxel. Panics when any component of `d` is
    /// past the reach.
    pub fn get(&self, d: [i32; 3]) -> MaterialId {
        assert!(
            d.iter().all(|c| c.abs() <= self.reach),
            "offset {d:?} is past the reach {}",
            self.reach
        );
        let s = self.halo.size;
        let off = d[0] as isize + s[0] as isize * (d[1] as isize + s[1] as isize * d[2] as isize);
        self.halo.voxels[(self.centre as isize + off) as usize]
    }

    /// Whether the voxel across `face` is air.
    pub fn exposed(&self, face: Face) -> bool {
        self.get(face_offset(face)) == AIR
    }

    /// A hash of the pass's seed, `salt` and the voxel: the same at this voxel in every chunk
    /// order, independent between salts.
    pub fn hash(&self, salt: u64) -> u64 {
        hash3(self.seed ^ mix64(salt), self.at)
    }

    /// Whether the `max` voxels straight above (`+z` 1 to `max`) are all air.
    pub fn sky_above(&self, max: u8) -> bool {
        (1..=i32::from(max)).all(|k| self.get([0, 0, k]) == AIR)
    }

    /// Whether the voxel is the lip of a ledge toward `face`: it is not air, and the voxel
    /// across `face` and the one below that are air. Meant for the four side faces.
    pub fn lip(&self, face: Face) -> bool {
        let d = face_offset(face);
        self.material() != AIR && self.get(d) == AIR && self.get([d[0], d[1], d[2] - 1]) == AIR
    }

    /// The distance down to the first voxel below that is not air, `1..=within`, or `None`
    /// when the `within` voxels below are all air.
    pub fn below_solid(&self, within: u8) -> Option<u8> {
        (1..=within).find(|&k| self.get([0, 0, -i32::from(k)]) != AIR)
    }

    /// `noise` sampled at the voxel.
    pub fn noise(&self, noise: &ValueNoise) -> i64 {
        noise.sample(self.at)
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
/// voxels within [`Decoration::REACH`]), the pass's seed and the voxel: no state that one call
/// leaves for another, no clock, no unseeded randomness. And it returns the voxel's own
/// material when every voxel within its reach is that material (no contrast, no decoration):
/// the pass relies on it to skip every brick whose neighbourhood is one material without
/// calling `decide`. [`order_check`] catches a rule that depends on generation order.
pub trait Decoration: Sync {
    /// Voxels the rule reads on each axis around the decided voxel, `1..=MAX_REACH`.
    const REACH: u8;

    /// Set only by [`NoPass`]: the pass is skipped.
    #[doc(hidden)]
    const PASS_THROUGH: bool = false;

    /// The material of voxel `v` (equal to `n.at()`) after the pass.
    fn decide(&self, n: &Neighbourhood<'_>, v: VoxelCoord) -> MaterialId;
}

/// The absent second pass of a [`DecoratedSource`] built without [`DecoratedSource::then`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoPass;

impl Decoration for NoPass {
    const REACH: u8 = 0;
    const PASS_THROUGH: bool = true;

    fn decide(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }
}

/// A source whose chunks are `inner`'s with one or two rule passes applied to every voxel:
/// generation-time decoration. Pass 1 reads the inner source; pass 2, when present, reads
/// pass 1's output. A chunk reads the inner source over the chunk grown by both reaches
/// ([`WorldSource::halo`]), evaluates pass 1 over the chunk grown by pass 2's reach, and
/// writes only its own voxels.
///
/// A brick (or, for pass 1, a brick-lattice tile of the grown chunk) whose box grown by the
/// pass's reach is one material in what the pass reads is that material, without a call to
/// `decide` (the rule's contract).
///
/// The far field's coarse path is not decorated: `coarse_chunk` answers
/// [`crate::ClipFill::Unsupported`].
#[derive(Clone, Debug)]
pub struct DecoratedSource<S, R, R2 = NoPass> {
    inner: S,
    first: R,
    second: R2,
    seed: u64,
}

impl<S, R: Decoration> DecoratedSource<S, R> {
    /// `inner` decorated by `rule` under `seed`. A reach outside `1..=MAX_REACH` fails to
    /// compile.
    pub fn new(inner: S, rule: R, seed: u64) -> Self {
        const {
            assert!(
                R::REACH >= 1 && R::REACH <= MAX_REACH,
                "a rule's reach is 1..=16 voxels"
            );
        }
        Self {
            inner,
            first: rule,
            second: NoPass,
            seed,
        }
    }

    /// This source with `rule` as a second pass over the first pass's output. The second
    /// pass's [`Neighbourhood::hash`] is seeded by `mix64(seed)`, so the passes' hashes are
    /// independent. A reach outside `1..=MAX_REACH` fails to compile.
    pub fn then<R2: Decoration>(self, rule: R2) -> DecoratedSource<S, R, R2> {
        const {
            assert!(
                R2::REACH >= 1 && R2::REACH <= MAX_REACH,
                "a rule's reach is 1..=16 voxels"
            );
        }
        DecoratedSource {
            inner: self.inner,
            first: self.first,
            second: rule,
            seed: self.seed,
        }
    }
}

impl<S, R: Decoration, R2: Decoration> DecoratedSource<S, R, R2> {
    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn rule(&self) -> &R {
        &self.first
    }

    pub fn second(&self) -> &R2 {
        &self.second
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The margin of inner voxels read around each chunk: the sum of the passes' reaches.
    pub fn halo_margin(&self) -> u8 {
        R::REACH + R2::REACH
    }
}

impl<S: WorldSource, R: Decoration, R2: Decoration> WorldSource for DecoratedSource<S, R, R2> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let margin = self.halo_margin();
        let mut inner = Halo::around(coord, margin);
        self.inner.halo(coord, margin, &mut inner);
        if R2::PASS_THROUGH {
            write_chunk(&inner, &self.first, R::REACH, self.seed, coord, out);
        } else {
            let mut mid = Halo::around(coord, R2::REACH);
            decide_into(&inner, &self.first, R::REACH, self.seed, &mut mid);
            write_chunk(&mid, &self.second, R2::REACH, mix64(self.seed), coord, out);
        }
    }
}

/// Per 8³ cell of the world's brick lattice that meets a halo, the one material of the
/// cell's voxels inside the halo, or [`Cells::MIXED`].
struct Cells<'a> {
    halo: &'a Halo,
    /// The first cell along each axis.
    min: [i32; 3],
    size: [i32; 3],
    material: Vec<u32>,
}

impl<'a> Cells<'a> {
    const MIXED: u32 = u32::MAX;

    fn new(halo: &'a Halo) -> Self {
        let lo = halo.min.map(|c| c.div_euclid(BRICK_EDGE));
        let hi = [0, 1, 2].map(|k| (halo.min[k] + halo.size[k] - 1).div_euclid(BRICK_EDGE));
        let size = [0, 1, 2].map(|k| hi[k] - lo[k] + 1);
        let mut material = Vec::with_capacity(size.iter().map(|&s| s as usize).product());
        for cz in lo[2]..=hi[2] {
            for cy in lo[1]..=hi[1] {
                for cx in lo[0]..=hi[0] {
                    let c = [cx, cy, cz];
                    let a = c.map(|v| v * BRICK_EDGE);
                    let b = a.map(|v| v + BRICK_EDGE);
                    material.push(match uniform_scan(halo, a, b) {
                        Some(m) => u32::from(m),
                        None => Self::MIXED,
                    });
                }
            }
        }
        Self {
            halo,
            min: lo,
            size,
            material,
        }
    }

    /// The one material of the halo's voxels in `[lo, hi)`, which lies inside the halo, or
    /// `None` when they differ. The cells answer it when they agree; else the box is read.
    fn uniform(&self, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
        let clo = lo.map(|c| c.div_euclid(BRICK_EDGE));
        let chi = hi.map(|c| (c - 1).div_euclid(BRICK_EDGE));
        let mut first = None;
        let mut agree = true;
        'cells: for cz in clo[2]..=chi[2] {
            for cy in clo[1]..=chi[1] {
                for cx in clo[0]..=chi[0] {
                    let l = [cx - self.min[0], cy - self.min[1], cz - self.min[2]];
                    let i = l[0] + self.size[0] * (l[1] + self.size[1] * l[2]);
                    let m = self.material[i as usize];
                    if m == Self::MIXED || first.is_some_and(|f| f != m) {
                        agree = false;
                        break 'cells;
                    }
                    first = Some(m);
                }
            }
        }
        if agree {
            // A cell is never MIXED here, and every id came from a MaterialId.
            return first.map(|m| m as MaterialId);
        }
        uniform_scan(self.halo, lo, hi)
    }
}

/// The one material of `halo`'s voxels in `[lo, hi)` clipped to the halo, or `None` when they
/// differ. Stops at the first voxel that differs.
fn uniform_scan(halo: &Halo, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
    let lo = [0, 1, 2].map(|k| lo[k].max(halo.min[k]));
    let hi = [0, 1, 2].map(|k| hi[k].min(halo.min[k] + halo.size[k]));
    let first = halo.voxels[halo.index(lo)];
    for z in lo[2]..hi[2] {
        for y in lo[1]..hi[1] {
            let row = halo.index([lo[0], y, z]);
            let n = (hi[0] - lo[0]) as usize;
            if halo.voxels[row..row + n].iter().any(|&m| m != first) {
                return None;
            }
        }
    }
    Some(first)
}

/// `rule` over every voxel of `out`'s box, reading `read`, in tiles of the brick lattice: a
/// tile whose box grown by `reach` is one material in `read` is filled with it.
fn decide_into<R: Decoration>(read: &Halo, rule: &R, reach: u8, seed: u64, out: &mut Halo) {
    let cells = Cells::new(read);
    let r = i32::from(reach);
    let lo = out.min.map(|c| c.div_euclid(BRICK_EDGE));
    let hi = [0, 1, 2].map(|k| (out.min[k] + out.size[k] - 1).div_euclid(BRICK_EDGE));
    for cz in lo[2]..=hi[2] {
        for cy in lo[1]..=hi[1] {
            for cx in lo[0]..=hi[0] {
                let tile = [cx, cy, cz].map(|v| v * BRICK_EDGE);
                let a = [0, 1, 2].map(|k| tile[k].max(out.min[k]));
                let b = [0, 1, 2].map(|k| (tile[k] + BRICK_EDGE).min(out.min[k] + out.size[k]));
                let uniform = cells.uniform(a.map(|c| c - r), b.map(|c| c + r));
                for z in a[2]..b[2] {
                    for y in a[1]..b[1] {
                        for x in a[0]..b[0] {
                            let v = [x, y, z];
                            let m = match uniform {
                                Some(m) => m,
                                None => rule.decide(
                                    &Neighbourhood::within(read, r, seed, v),
                                    VoxelCoord(v),
                                ),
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

/// `rule` over every voxel of chunk `coord`, reading `read`, written into `out`: a brick whose
/// box grown by `reach` is one material in `read` is that material's `Uniform` brick.
fn write_chunk<R: Decoration>(
    read: &Halo,
    rule: &R,
    reach: u8,
    seed: u64,
    coord: ChunkCoord,
    out: &mut Chunk,
) {
    let cells = Cells::new(read);
    let r = i32::from(reach);
    let base = coord.min_voxel().0;
    for slot in 0..CHUNK_BRICKS {
        let b = brick_of_slot(slot);
        let lo = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
        let brick = match cells.uniform(lo.map(|c| c - r), lo.map(|c| c + BRICK_EDGE + r)) {
            Some(m) => Brick::Uniform(m),
            None => Brick::from_fn(|l| {
                let v = [0, 1, 2].map(|k| lo[k] + l[k]);
                rule.decide(&Neighbourhood::within(read, r, seed, v), VoxelCoord(v))
            }),
        };
        out.set_brick(slot, brick);
    }
}

/// FNV-1a 64 over a chunk's voxels: bricks in slot order, voxels x-fastest as little-endian
/// `u16`, a `Uniform` brick as its 512 expanded values, so representation never moves it.
pub fn chunk_hash(chunk: &Chunk) -> u64 {
    let mut h = Fnv1a::default();
    for b in chunk.bricks() {
        for i in 0..BRICK_VOXELS {
            h.write(&b.get(i).to_le_bytes());
        }
    }
    h.finish()
}

/// The generation order in which [`order_check`] found a chunk differing from the ascending one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Descending,
    Threaded,
}

/// A chunk whose [`chunk_hash`] differs between the ascending order and `order`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderMismatch {
    pub chunk: ChunkCoord,
    pub order: Order,
    pub ascending: u64,
    pub other: u64,
}

impl std::fmt::Display for OrderMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "chunk {:?} hashes {:#018x} ascending and {:#018x} {:?}",
            self.chunk.0, self.ascending, self.other, self.order
        )
    }
}

impl std::error::Error for OrderMismatch {}

/// Generates every chunk of `extent` from `source` ascending, descending and on `threads`
/// threads (at least one), and compares the chunks' [`chunk_hash`]es. Returns the first
/// mismatch in ascending chunk order, descending checked before threaded. A consumer runs it
/// on its own rules; a pure rule always passes.
pub fn order_check<S: WorldSource + Sync + ?Sized>(
    extent: ChunkExtent,
    source: &S,
    threads: usize,
) -> Result<(), OrderMismatch> {
    let coords = extent.coords();
    let gen_hash = |c: ChunkCoord| {
        let mut chunk = Chunk::default();
        source.chunk(c, &mut chunk);
        chunk_hash(&chunk)
    };
    let ascending: Vec<(ChunkCoord, u64)> = coords.iter().map(|&c| (c, gen_hash(c))).collect();
    let descending: BTreeMap<ChunkCoord, u64> =
        coords.iter().rev().map(|&c| (c, gen_hash(c))).collect();
    let threads = threads.clamp(1, coords.len().max(1));
    let mut threaded = BTreeMap::new();
    // Each thread hashes disjoint chunks; the hashes are compared by coordinate.
    // determinism: results independent of thread order, asserted by
    // tests/decorate.rs::decoration_is_the_same_in_any_chunk_order
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|t| {
                let coords = &coords;
                let gen_hash = &gen_hash;
                s.spawn(move || {
                    coords
                        .iter()
                        .skip(t)
                        .step_by(threads)
                        .map(|&c| (c, gen_hash(c)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for w in workers {
            threaded.extend(w.join().expect("an order-check worker panicked"));
        }
    });
    for (order, other) in [
        (Order::Descending, &descending),
        (Order::Threaded, &threaded),
    ] {
        for &(chunk, a) in &ascending {
            let o = other[&chunk];
            if o != a {
                return Err(OrderMismatch {
                    chunk,
                    order,
                    ascending: a,
                    other: o,
                });
            }
        }
    }
    Ok(())
}
