//! The change feed (ADR-0106, ADR-0152): a monotonic contiguous generation ring with one live
//! slot per tracked chunk, an edits-only ring of brick masks, and the zero-allocation pull that
//! a reader's [`ChangeCursor`] makes.
//!
//! Every write takes the next world-wide generation, updates the written chunk's slot in place
//! and appends `(generation, coord)` to the contiguous monotonic ring, so residency batches
//! pay zero tree-node allocations and zero pointer-chasing removals. Older superseded pairs in
//! the monotonic ring are skipped in `O(1)` slot checks on pull, popped from the front as
//! older chunks trim, and compacted in place whenever the ring exceeds twice the tracked chunk
//! bound. An edit also appends one brick-mask ring entry per changed chunk; a reader that keeps
//! up gets their union, one that the ring passed gets "whole chunk". Readers' state lives in
//! their cursors, never here.
//!
//! Nothing that hashes or replays a world reads the feed: it is a mechanism, and its
//! generations follow the writers' order, which the op order and the streamer's caller-thread
//! poll fix.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::coords::{CHUNK_BRICKS, ChunkCoord};
use crate::hash::ChunkBuildHasher;
use crate::store::lock;

/// Words of a chunk's brick mask: bit `s` of word `s / 64` is slot `s`.
const MASK_WORDS: usize = CHUNK_BRICKS / 64;

/// Minimum compaction floor so tiny empty worlds do not compact on every second edit.
const MIN_COMPACT_FLOOR: usize = 64;

/// What a chunk is at its entry's generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChunkState {
    /// Resident at full detail, in the store.
    Full,
    /// LOD-only: the world holds its mips ([`crate::World::lod`]).
    Lod,
    /// Resident at neither tier.
    Gone,
}

/// The bricks of a chunk that changed since the reader's cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bricks {
    /// Only the slots set here (bit `s` of word `s / 64` is slot `s`): every change since the
    /// cursor was an edit the ring still holds.
    Union([u64; MASK_WORDS]),
    /// The whole chunk: it was inserted or changed tier since the cursor, the ring overwrote an
    /// edit the cursor had not read, or its state is not `Full`.
    WholeChunk,
}

/// One chunk's latest change past a cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    /// The chunk.
    pub chunk: ChunkCoord,
    /// Its state at the change.
    pub state: ChunkState,
    /// The bricks that changed since the cursor.
    pub bricks: Bricks,
}

/// What a pull ([`crate::World::changes`], [`crate::World::changes_into`]) returns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// At most the pull's `max` entries, in generation order, at most one per chunk.
    pub entries: Vec<Change>,
    /// Entries remain past the cursor.
    pub more: bool,
    /// The index trimmed a `Gone` entry this cursor had not read: the reader may still hold a
    /// chunk the world removed, and checks what it holds against the world. Reported once per
    /// trim the cursor fell behind.
    pub removals_lost: bool,
}

/// A reader's place in the change index: reader state, never world state. A new cursor starts
/// before every entry, so its first pulls are the whole resident set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChangeCursor {
    /// The newest generation read.
    generation: u64,
    /// The newest trimmed generation already reported as `removals_lost`, or known not to
    /// concern this cursor.
    lost_upto: u64,
}

impl ChangeCursor {
    /// A cursor before every entry.
    pub fn new() -> Self {
        Self::default()
    }

    /// The newest generation this cursor has read; 0 before its first entry.
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// The feed's two bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeedCaps {
    /// `Gone` entries kept; past it the oldest are trimmed and cursors older than the newest
    /// trimmed one get `removals_lost`.
    pub gone: usize,
    /// Edit ring entries kept; past it the oldest are overwritten and their chunks come out
    /// whole for cursors that had not read them.
    pub ring: usize,
}

impl FeedCaps {
    /// 8192 `Gone` entries and 4096 ring entries (ADR-0106, ADR-0152).
    pub const DEFAULT: Self = Self {
        gone: 8192,
        ring: 4096,
    };
}

impl Default for FeedCaps {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The feed's size: a census, read under the index's lock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FeedStats {
    /// Live tracked index entries, `Gone` ones included.
    pub entries: usize,
    /// Live `Gone` entries kept.
    pub gone: usize,
    /// Edit ring entries kept.
    pub ring: usize,
    /// Bytes held by the contiguous generation/gone rings, the slot map and the edit ring.
    pub bytes: usize,
}

/// One chunk's latest state in the feed.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// The generation of its latest change.
    generation: u64,
    /// A cursor older than this reads the chunk whole: the newest of its latest residency
    /// change (insert, tier change) and of its edits the ring overwrote.
    whole_after: u64,
    state: ChunkState,
}

/// One edit ring entry: the bricks an op changed in one chunk.
#[derive(Clone, Copy, Debug)]
struct RingEntry {
    generation: u64,
    chunk: ChunkCoord,
    bricks: [u64; MASK_WORDS],
}

#[derive(Debug, Default)]
struct Feed {
    generation: u64,
    caps: FeedCaps,
    /// Contiguous monotonic `(generation, coord, state)` ring (ADR-0152, `24 B` per entry). An
    /// entry `&(g, c, _)` is live iff `self.slots.get(&c).is_some_and(|s| s.generation == g)`.
    order: VecDeque<(u64, ChunkCoord, ChunkState)>,
    /// Superseded or trimmed entries currently sitting in `self.order` (`order.len() - slots.len()`).
    dead_in_order: usize,
    slots: HashMap<ChunkCoord, Slot, ChunkBuildHasher>,
    /// Monotonic `(generation, coord)` FIFO of chunks entering `ChunkState::Gone`.
    gone: VecDeque<(u64, ChunkCoord)>,
    /// Count of slots in `self.slots` currently in `ChunkState::Gone`.
    live_gone: usize,
    /// The newest trimmed `Gone` generation.
    trimmed: u64,
    ring: VecDeque<RingEntry>,
    /// Reused per-pull mapping from `ChunkCoord` to index in `Changes::entries` for
    /// `Bricks::Union` accumulation (`0` `HashMap` allocations after warm-up).
    union_scratch: HashMap<ChunkCoord, usize, ChunkBuildHasher>,
}

impl Feed {
    fn max_tracked_chunks(&self) -> usize {
        self.slots.len().max(self.caps.gone).max(MIN_COMPACT_FLOOR)
    }

    fn trim_order_front(&mut self) {
        while let Some(&(g, c, _)) = self.order.front() {
            if self.slots.get(&c).is_some_and(|s| s.generation == g) {
                break;
            }
            self.order.pop_front();
            self.dead_in_order -= 1;
        }
    }

    fn maybe_compact_order(&mut self) {
        if self.order.len() > 2 * self.max_tracked_chunks() {
            let slots = &self.slots;
            self.order
                .retain(|&(g, c, _)| slots.get(&c).is_some_and(|s| s.generation == g));
            self.dead_in_order = 0;
        }
    }

    /// Moves `c`'s entry to the next generation in state `state` and returns its slot; makes
    /// one, read whole by every cursor, if `c` has none.
    fn bump(&mut self, c: ChunkCoord, state: ChunkState) -> &mut Slot {
        self.generation += 1;
        let g = self.generation;
        let slot = self.slots.entry(c).or_insert(Slot {
            generation: 0,
            whole_after: g,
            state,
        });
        if slot.generation != 0 {
            self.dead_in_order += 1;
            if slot.state == ChunkState::Gone && state != ChunkState::Gone {
                self.live_gone -= 1;
            }
        }
        slot.generation = g;
        slot.state = state;
        self.order.push_back((g, c, state));
        slot
    }

    fn resident_no_compact(&mut self, c: ChunkCoord, state: ChunkState) {
        let slot = self.bump(c, state);
        // Generations only grow, so the slot's own is the newest it has seen.
        slot.whole_after = slot.generation;
    }

    /// An op changed `bricks` of resident chunk `c`.
    fn edited(&mut self, c: ChunkCoord, bricks: [u64; MASK_WORDS]) {
        let generation = self.bump(c, ChunkState::Full).generation;
        self.ring.push_back(RingEntry {
            generation,
            chunk: c,
            bricks,
        });
        self.trim_ring();
        self.trim_order_front();
        self.maybe_compact_order();
    }

    fn gone_no_trim(&mut self, c: ChunkCoord) -> bool {
        if !self
            .slots
            .get(&c)
            .is_some_and(|s| s.state != ChunkState::Gone)
        {
            return false;
        }
        let g = self.bump(c, ChunkState::Gone).generation;
        self.gone.push_back((g, c));
        self.live_gone += 1;
        true
    }

    fn trim_gone(&mut self) {
        while self.live_gone > self.caps.gone {
            let Some((g, c)) = self.gone.pop_front() else {
                break;
            };
            if self
                .slots
                .get(&c)
                .is_some_and(|s| s.state == ChunkState::Gone && s.generation == g)
            {
                self.slots.remove(&c);
                self.live_gone -= 1;
                self.dead_in_order += 1;
                self.trimmed = g;
            }
        }
        while let Some(&(g, c)) = self.gone.front() {
            if self
                .slots
                .get(&c)
                .is_some_and(|s| s.state == ChunkState::Gone && s.generation == g)
            {
                break;
            }
            self.gone.pop_front();
        }
        if self.gone.len() > 2 * self.live_gone.max(MIN_COMPACT_FLOOR) {
            let slots = &self.slots;
            self.gone.retain(|&(g, c)| {
                slots
                    .get(&c)
                    .is_some_and(|s| s.state == ChunkState::Gone && s.generation == g)
            });
        }
        self.trim_order_front();
        self.maybe_compact_order();
    }

    fn trim_ring(&mut self) {
        while self.ring.len() > self.caps.ring {
            let Some(e) = self.ring.pop_front() else {
                break;
            };
            if let Some(s) = self.slots.get_mut(&e.chunk) {
                s.whole_after = s.whole_after.max(e.generation);
            }
        }
    }

    fn pull_into(&mut self, cursor: &mut ChangeCursor, max: usize, out: &mut Changes) {
        let from = cursor.generation;
        out.entries.clear();
        out.more = false;
        out.removals_lost = false;
        if from == 0 {
            // A cursor that has read nothing holds nothing a trimmed removal could concern.
            cursor.lost_upto = self.trimmed;
        } else if from < self.trimmed && cursor.lost_upto < self.trimmed {
            cursor.lost_upto = self.trimmed;
            out.removals_lost = true;
        }
        self.union_scratch.clear();
        let mut idx = self.order.partition_point(|&(g, _, _)| g <= from);
        if self.dead_in_order == 0 && self.ring.is_empty() {
            let avail = self.order.len() - idx;
            let take = avail.min(max);
            out.entries.reserve(take);
            for &(g, c, state) in self.order.range(idx..idx + take) {
                out.entries.push(Change {
                    chunk: c,
                    state,
                    bricks: Bricks::WholeChunk,
                });
                cursor.generation = g;
            }
            out.more = avail > take;
            return;
        }
        while idx < self.order.len() && out.entries.len() < max {
            let (g, c, _) = self.order[idx];
            idx += 1;
            let Some(s) = self.slots.get(&c).filter(|s| s.generation == g) else {
                continue;
            };
            let whole = s.state != ChunkState::Full || s.whole_after > from;
            if !whole {
                self.union_scratch.insert(c, out.entries.len());
            }
            out.entries.push(Change {
                chunk: c,
                state: s.state,
                bricks: if whole {
                    Bricks::WholeChunk
                } else {
                    Bricks::Union([0; MASK_WORDS])
                },
            });
            cursor.generation = g;
        }
        if !self.union_scratch.is_empty() {
            // The ring past `from`, once: each edit ORs into its chunk's union.
            let start = self.ring.partition_point(|e| e.generation <= from);
            for e in self.ring.range(start..) {
                if let Some(&i) = self.union_scratch.get(&e.chunk)
                    && let Bricks::Union(u) = &mut out.entries[i].bricks
                {
                    for (w, b) in u.iter_mut().zip(e.bricks) {
                        *w |= b;
                    }
                }
            }
        }
        while idx < self.order.len() {
            let (g, c, _) = self.order[idx];
            if self.slots.get(&c).is_some_and(|s| s.generation == g) {
                out.more = true;
                break;
            }
            idx += 1;
        }
    }

    fn unread(&self, cursor: &ChangeCursor) -> usize {
        let start = self
            .order
            .partition_point(|&(g, _, _)| g <= cursor.generation);
        if self.dead_in_order == 0 {
            return self.order.len() - start;
        }
        self.order
            .range(start..)
            .filter(|&&(g, c, _)| self.slots.get(&c).is_some_and(|s| s.generation == g))
            .count()
    }

    fn stats(&self) -> FeedStats {
        use std::mem::size_of;
        let order = self.order.capacity() * size_of::<(u64, ChunkCoord, ChunkState)>();
        let gone = self.gone.capacity() * size_of::<(u64, ChunkCoord)>();
        let slots = self.slots.capacity() * (size_of::<(ChunkCoord, Slot)>() + 1);
        let ring = self.ring.capacity() * size_of::<RingEntry>();
        FeedStats {
            entries: self.slots.len(),
            gone: self.live_gone,
            ring: self.ring.len(),
            bytes: order + gone + slots + ring,
        }
    }
}

/// The change index and the edit ring under one mutex, taken after releasing `ChunkStore::chunks`
/// on residency batches and innermost on per-chunk edits (ADR-0106, ADR-0152).
#[derive(Debug, Default)]
pub(crate) struct ChangeFeed {
    feed: Mutex<Feed>,
    /// Lock-free monotonic mutation counter bumped on every residency change, chunk edit,
    /// and pending-placement write.
    generation: AtomicU64,
    /// Total `Mutex<Feed>` acquisitions over the feed's life, for batch-contention verification.
    #[cfg(any(test, feature = "bench-internals"))]
    lock_acquisitions: AtomicU64,
    /// A planted bug for the simulation tests' mutant: a chunk that leaves residency keeps
    /// its index entry ([`crate::World::plant_skip_gone`]).
    #[cfg(feature = "test-support")]
    pub(crate) skip_gone: std::sync::atomic::AtomicBool,
}

impl ChangeFeed {
    fn lock_feed(&self) -> std::sync::MutexGuard<'_, Feed> {
        #[cfg(any(test, feature = "bench-internals"))]
        self.lock_acquisitions.fetch_add(1, Ordering::Relaxed);
        lock(&self.feed)
    }

    #[cfg(any(test, feature = "bench-internals"))]
    pub(crate) fn lock_count(&self) -> u64 {
        self.lock_acquisitions.load(Ordering::Relaxed)
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) fn bump_external(&self) {
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn bump_external_by(&self, n: u64) {
        if n > 0 {
            self.generation.fetch_add(n, Ordering::Release);
        }
    }

    pub(crate) fn edited(&self, c: ChunkCoord, bricks: [u64; MASK_WORDS]) {
        self.lock_feed().edited(c, bricks);
        self.generation.fetch_add(1, Ordering::Release);
    }

    /// Commits a post-lock sequence of residency transitions (`Full`, `Lod`, `Gone`) under a
    /// single `Mutex<Feed>` acquisition (ADR-0152).
    pub(crate) fn apply_batch(&self, ops: &[(ChunkCoord, ChunkState)], external_bumps: u64) {
        if ops.is_empty() {
            self.bump_external_by(external_bumps);
            return;
        }
        #[cfg(feature = "test-support")]
        let skip_gone = self.skip_gone.load(std::sync::atomic::Ordering::Relaxed);
        #[cfg(not(feature = "test-support"))]
        let skip_gone = false;
        let mut bumped = external_bumps;
        {
            let mut f = self.lock_feed();
            let mut any_gone = false;
            for &(c, state) in ops {
                match state {
                    ChunkState::Full | ChunkState::Lod => {
                        f.resident_no_compact(c, state);
                        bumped += 1;
                    }
                    ChunkState::Gone => {
                        if !skip_gone {
                            any_gone |= f.gone_no_trim(c);
                            bumped += 1;
                        }
                    }
                }
            }
            if any_gone {
                f.trim_gone();
            } else {
                f.trim_order_front();
                f.maybe_compact_order();
            }
        }
        if bumped > 0 {
            self.generation.fetch_add(bumped, Ordering::Release);
        }
    }

    pub(crate) fn pull(&self, cursor: &mut ChangeCursor, max: usize) -> Changes {
        let mut out = Changes::default();
        self.pull_into(cursor, max, &mut out);
        out
    }

    pub(crate) fn pull_into(&self, cursor: &mut ChangeCursor, max: usize, out: &mut Changes) {
        self.lock_feed().pull_into(cursor, max, out);
    }

    pub(crate) fn unread(&self, cursor: &ChangeCursor) -> usize {
        self.lock_feed().unread(cursor)
    }

    pub(crate) fn set_caps(&self, caps: FeedCaps) {
        let mut f = self.lock_feed();
        f.caps = caps;
        f.trim_gone();
        f.trim_ring();
    }

    pub(crate) fn stats(&self) -> FeedStats {
        self.lock_feed().stats()
    }
}
