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
use crate::hash::{Fnv1a, hash3, mix64};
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
/// **The contract.** [`Decoration::decide`] is a pure function of the neighbourhood (the inner
/// voxels within [`Decoration::REACH`]), the pass's seed and the voxel: no state that one call
/// leaves for another, no clock, no unseeded randomness. And it returns the voxel's own
/// material when every voxel within its reach is that material (no contrast, no decoration).
/// [`order_check`] catches a rule that depends on generation order.
pub trait Decoration: Sync {
    /// Voxels the rule reads on each axis around the decided voxel, `1..=MAX_REACH`.
    const REACH: u8;

    /// The material of voxel `v` (equal to `n.at()`) after the pass.
    fn decide(&self, n: &Neighbourhood<'_>, v: VoxelCoord) -> MaterialId;
}

/// A source whose chunks are `inner`'s with `rule` applied to every voxel: generation-time
/// decoration. A chunk reads the inner source over the chunk grown by the rule's reach
/// ([`WorldSource::halo`]) and writes only its own voxels.
///
/// The far field's coarse path is not decorated: `coarse_chunk` answers
/// [`crate::ClipFill::Unsupported`].
#[derive(Clone, Debug)]
pub struct DecoratedSource<S, R> {
    inner: S,
    rule: R,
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
        Self { inner, rule, seed }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn rule(&self) -> &R {
        &self.rule
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The margin of inner voxels read around each chunk.
    pub fn halo_margin(&self) -> u8 {
        R::REACH
    }
}

impl<S: WorldSource, R: Decoration> WorldSource for DecoratedSource<S, R> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let margin = self.halo_margin();
        let mut halo = Halo::around(coord, margin);
        self.inner.halo(coord, margin, &mut halo);
        let base = coord.min_voxel().0;
        let reach = i32::from(R::REACH);
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let brick = Brick::from_fn(|l| {
                let v = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE + l[k]);
                let n = Neighbourhood::within(&halo, reach, self.seed, v);
                self.rule.decide(&n, VoxelCoord(v))
            });
            out.set_brick(slot, brick);
        }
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
