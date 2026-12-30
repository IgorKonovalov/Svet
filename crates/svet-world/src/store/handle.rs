//! Read-only [`ChunkHandle`] and batched [`StoreWriteGuard`] for [`crate::layout::ChunkStore`]
//! (ADR-0152).

use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::chunk::Chunk;
use crate::coords::ChunkCoord;
use crate::store::{ChangeFeed, ChunkMap, ChunkState, read, write};

/// Read-only handle to a resident [`Chunk`] returned by [`crate::layout::ChunkStore::get`]
/// (ADR-0152).
///
/// Clones share the underlying chunk allocation without exposing `.write()` outside
/// `svet-world`, so `&World` callers can cache handles across frames without bypassing
/// [`crate::WorldWriter`].
///
/// ```compile_fail
/// use svet_world::*;
///
/// fn bypass(world: &World) {
///     let chunk = world.store().get(ChunkCoord([0, 0, 0])).unwrap();
///     let _guard = chunk.write();
/// }
/// ```
#[derive(Clone, Debug)]
pub struct ChunkHandle(pub(crate) Arc<RwLock<Chunk>>);

impl ChunkHandle {
    /// Shared read guard over the chunk, recovering if another thread panicked.
    pub fn read(&self) -> RwLockReadGuard<'_, Chunk> {
        read(&self.0)
    }

    /// Whether `self` and `other` point to the same underlying chunk allocation.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Strong reference count of the underlying `Arc` (`1` once evicted and held nowhere else).
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.0)
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "in-crate write path paired with ChunkHandle::read (ADR-0152); exercised in store::tests"
        )
    )]
    pub(crate) fn write(&self) -> RwLockWriteGuard<'_, Chunk> {
        write(&self.0)
    }

    /// Acquires an untracked write guard bypassing [`crate::WorldWriter`] and
    /// `ChangeFeed`, strictly for fault-injection tests (`feature = "test-support"`).
    ///
    #[cfg_attr(not(feature = "test-support"), doc = "```compile_fail")]
    #[cfg_attr(feature = "test-support", doc = "```")]
    /// use svet_world::{ChunkCoord, World};
    ///
    /// fn plant(world: &World) {
    ///     if let Some(chunk) = world.store().get(ChunkCoord([0, 0, 0])) {
    ///         let _guard = chunk.write_untracked();
    ///     }
    /// }
    /// ```
    #[cfg(feature = "test-support")]
    pub fn write_untracked(&self) -> RwLockWriteGuard<'_, Chunk> {
        write(&self.0)
    }
}

/// The store map under its write lock; see [`crate::layout::ChunkStore::write_lock`].
pub struct StoreWriteGuard<'a> {
    pub(super) map: Option<RwLockWriteGuard<'a, ChunkMap>>,
    pub(super) feed: &'a ChangeFeed,
    pub(super) ops: Vec<(ChunkCoord, ChunkState)>,
    pub(super) external_bumps: u64,
}

impl StoreWriteGuard<'_> {
    fn map_ref(&self) -> &ChunkMap {
        self.map.as_ref().expect("live store write guard")
    }

    fn map_mut(&mut self) -> &mut ChunkMap {
        self.map.as_mut().expect("live store write guard")
    }

    /// Inserts or replaces the chunk at `coord` and queues its `Full` change entry for post-lock
    /// batch commit (ADR-0152).
    pub fn insert(&mut self, coord: ChunkCoord, chunk: Arc<RwLock<Chunk>>) {
        self.map_mut().insert(coord, chunk);
        self.ops.push((coord, ChunkState::Full));
    }

    /// Removes the chunk at `coord` and queues its `Gone` change entry for post-lock batch commit.
    pub fn remove(&mut self, coord: ChunkCoord) -> Option<Arc<RwLock<Chunk>>> {
        let chunk = self.map_mut().remove(&coord);
        if chunk.is_some() {
            self.ops.push((coord, ChunkState::Gone));
        }
        chunk
    }

    /// Takes the chunk at `coord` out of the map for a demotion: its change index entry stays
    /// `Full` until its mips arrive (`Lod`) or the streamer drops it (`Gone`), so a reader keeps
    /// the full chunk it holds meanwhile.
    pub(crate) fn take(&mut self, coord: ChunkCoord) -> Option<Arc<RwLock<Chunk>>> {
        let removed = self.map_mut().remove(&coord);
        if removed.is_some() {
            self.external_bumps += 1;
        }
        removed
    }

    /// Releases `chunks.write()` and returns the accumulated feed ops without acquiring
    /// `Mutex<Feed>` yet, so `Streamer::commit_residency` can fold LOD updates into the same batch.
    pub(crate) fn finish_map(mut self) -> (Vec<(ChunkCoord, ChunkState)>, u64) {
        drop(self.map.take());
        let bumps = std::mem::replace(&mut self.external_bumps, 0);
        (std::mem::take(&mut self.ops), bumps)
    }

    /// Whether the map holds chunk `coord`.
    #[cfg_attr(
        not(feature = "test-support"),
        expect(
            dead_code,
            reason = "no writer in this crate reads through the guard; tests do"
        )
    )]
    pub fn contains(&self, coord: ChunkCoord) -> bool {
        self.map_ref().contains_key(&coord)
    }

    /// The chunk at `coord`, if the map holds it.
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        expect(
            dead_code,
            reason = "no writer in this crate reads through the guard; tests do"
        )
    )]
    pub fn get(&self, coord: ChunkCoord) -> Option<Arc<RwLock<Chunk>>> {
        self.map_ref().get(&coord).cloned()
    }
}

impl Drop for StoreWriteGuard<'_> {
    fn drop(&mut self) {
        // Always release `chunks.write()` before acquiring `Mutex<Feed>` (ADR-0152).
        drop(self.map.take());
        if !self.ops.is_empty() || self.external_bumps > 0 {
            self.feed.apply_batch(&self.ops, self.external_bumps);
        }
    }
}
