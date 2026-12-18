//! The order check: a decorated source's chunks hashed in three generation orders.

use std::collections::BTreeMap;

use crate::chunk::Chunk;
use crate::coords::{BRICK_VOXELS, ChunkCoord, ChunkExtent};
use crate::hash::Fnv1a;
use crate::source::WorldSource;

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
    /// Every chunk generated in descending coordinate order.
    Descending,
    /// The chunks split across threads.
    Threaded,
}

/// A chunk whose [`chunk_hash`] differs between the ascending order and `order`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderMismatch {
    /// The chunk that differs.
    pub chunk: ChunkCoord,
    /// The order it differs in.
    pub order: Order,
    /// Its hash generated in ascending order.
    pub ascending: u64,
    /// Its hash generated in `order`.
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
    // tests/cpu/decorate.rs::decoration_is_the_same_in_any_chunk_order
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
