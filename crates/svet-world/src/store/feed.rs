//! The change feed (ADR-0106): a change index with one entry per resident chunk, an edits-only
//! ring of brick masks, and the pull that a reader's [`ChangeCursor`] makes.
//!
//! Every write takes the next world-wide generation and moves the written chunk's one index
//! entry to it, so the entries a reader has not read number at most the resident chunks plus
//! the kept `Gone` entries, however fast the world changes. An edit also appends one ring entry
//! per changed chunk with the bricks it changed; a reader that keeps up gets their union, one
//! that the ring passed gets "whole chunk". Readers' state lives in their cursors, never here.
//!
//! Nothing that hashes or replays a world reads the feed: it is a mechanism, and its
//! generations follow the writers' order, which the op order and the streamer's caller-thread
//! poll fix.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::coords::{CHUNK_BRICKS, ChunkCoord};
use crate::store::lock;

/// Words of a chunk's brick mask: bit `s` of word `s / 64` is slot `s`.
const MASK_WORDS: usize = CHUNK_BRICKS / 64;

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

/// What a pull ([`crate::World::changes`]) returns.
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
    /// 4096 `Gone` entries and 4096 ring entries (ADR-0106).
    pub const DEFAULT: Self = Self {
        gone: 4096,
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
    /// Index entries, `Gone` ones included.
    pub entries: usize,
    /// `Gone` entries kept.
    pub gone: usize,
    /// Edit ring entries kept.
    pub ring: usize,
    /// Bytes held by the index and the ring, estimated from their lengths and capacities: a
    /// B-tree element counted at 3/2 of its size for its nodes' slack, a hash map slot at its
    /// size plus its control byte.
    pub bytes: usize,
}

/// One chunk's entry.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// The generation of its latest change: its key in the index.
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
    /// The index: generation to chunk, one key per slot.
    order: BTreeMap<u64, ChunkCoord>,
    slots: HashMap<ChunkCoord, Slot>,
    /// The `Gone` entries' generations, oldest first.
    gone: BTreeSet<u64>,
    /// The newest trimmed `Gone` generation.
    trimmed: u64,
    ring: VecDeque<RingEntry>,
}

impl Feed {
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
            self.order.remove(&slot.generation);
        }
        if slot.state == ChunkState::Gone {
            self.gone.remove(&slot.generation);
        }
        slot.generation = g;
        slot.state = state;
        self.order.insert(g, c);
        slot
    }

    /// `c` became resident at `state` (inserted, promoted or demoted).
    fn resident(&mut self, c: ChunkCoord, state: ChunkState) {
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
    }

    /// `c` left residency; nothing if the feed never saw it resident.
    fn gone(&mut self, c: ChunkCoord) {
        if !self
            .slots
            .get(&c)
            .is_some_and(|s| s.state != ChunkState::Gone)
        {
            return;
        }
        let g = self.bump(c, ChunkState::Gone).generation;
        self.gone.insert(g);
        self.trim_gone();
    }

    fn trim_gone(&mut self) {
        while self.gone.len() > self.caps.gone {
            let Some(g) = self.gone.pop_first() else {
                break;
            };
            if let Some(c) = self.order.remove(&g) {
                self.slots.remove(&c);
            }
            self.trimmed = g;
        }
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

    fn pull(&self, cursor: &mut ChangeCursor, max: usize) -> Changes {
        let from = cursor.generation;
        let mut out = Changes::default();
        if from == 0 {
            // A cursor that has read nothing holds nothing a trimmed removal could concern.
            cursor.lost_upto = self.trimmed;
        } else if from < self.trimmed && cursor.lost_upto < self.trimmed {
            cursor.lost_upto = self.trimmed;
            out.removals_lost = true;
        }
        // Chunks that read as a brick union, by their index in `entries`.
        let mut unions: HashMap<ChunkCoord, usize> = HashMap::new();
        for (&g, &c) in self.order.range(from + 1..).take(max) {
            let s = &self.slots[&c];
            let whole = s.state != ChunkState::Full || s.whole_after > from;
            if !whole {
                unions.insert(c, out.entries.len());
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
        if !unions.is_empty() {
            // The ring past `from`, once: each edit ORs into its chunk's union.
            let start = self.ring.partition_point(|e| e.generation <= from);
            for e in self.ring.range(start..) {
                if let Some(&i) = unions.get(&e.chunk)
                    && let Bricks::Union(u) = &mut out.entries[i].bricks
                {
                    for (w, b) in u.iter_mut().zip(e.bricks) {
                        *w |= b;
                    }
                }
            }
        }
        out.more = self.order.range(cursor.generation + 1..).next().is_some();
        out
    }

    fn stats(&self) -> FeedStats {
        use std::mem::size_of;
        let order = self.order.len() * size_of::<(u64, ChunkCoord)>() * 3 / 2;
        let gone = self.gone.len() * size_of::<u64>() * 3 / 2;
        let slots = self.slots.capacity() * (size_of::<(ChunkCoord, Slot)>() + 1);
        let ring = self.ring.capacity() * size_of::<RingEntry>();
        FeedStats {
            entries: self.order.len(),
            gone: self.gone.len(),
            ring: self.ring.len(),
            bytes: order + gone + slots + ring,
        }
    }
}

/// The change index and the edit ring under one mutex, taken innermost: after the store
/// map's lock, the pending stamps' and a chunk's.
#[derive(Debug, Default)]
pub(crate) struct ChangeFeed {
    feed: Mutex<Feed>,
    /// Lock-free monotonic mutation counter bumped on every residency change, chunk edit,
    /// and pending-placement write.
    generation: AtomicU64,
    /// A planted bug for the simulation tests' mutant: a chunk that leaves residency keeps
    /// its index entry ([`crate::World::plant_skip_gone`]).
    #[cfg(feature = "test-support")]
    pub(crate) skip_gone: std::sync::atomic::AtomicBool,
}

impl ChangeFeed {
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) fn bump_external(&self) {
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn resident(&self, c: ChunkCoord, state: ChunkState) {
        lock(&self.feed).resident(c, state);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn edited(&self, c: ChunkCoord, bricks: [u64; MASK_WORDS]) {
        lock(&self.feed).edited(c, bricks);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn gone(&self, c: ChunkCoord) {
        #[cfg(feature = "test-support")]
        if self.skip_gone.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        lock(&self.feed).gone(c);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn pull(&self, cursor: &mut ChangeCursor, max: usize) -> Changes {
        lock(&self.feed).pull(cursor, max)
    }

    pub(crate) fn unread(&self, cursor: &ChangeCursor) -> usize {
        lock(&self.feed)
            .order
            .range(cursor.generation + 1..)
            .count()
    }

    pub(crate) fn set_caps(&self, caps: FeedCaps) {
        let mut f = lock(&self.feed);
        f.caps = caps;
        f.trim_gone();
        f.trim_ring();
    }

    pub(crate) fn stats(&self) -> FeedStats {
        lock(&self.feed).stats()
    }
}
