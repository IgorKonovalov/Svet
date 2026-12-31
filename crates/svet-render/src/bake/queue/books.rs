//! The books' snapshot the bake thread publishes with each step's results (ADR-0083): what the
//! render thread's public reads ([`QueueRead`]) and the store's reads consult while the books
//! live on the bake thread. It is made on the bake thread, after the step, and swapped in by the
//! render thread when it takes the step's lists, so its answers stand as of the newest list
//! taken.

use super::*;
use crate::bake::store::note_change;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

/// Persistent 2-level (`16 x 16 = 256` shards) copy-on-write `Arc` map keyed by chunk coordinate
/// (ADR-0143): cloning for a [`Books`] snapshot is a single `Arc::clone` (`O(1)`), while
/// applying `k` delta mutations copies only the touched leaf shards (`~N / 256` entries each)
/// without cloning untouched shards or rebuilding full tables.
const SHARD_TOP: usize = 16;
const SHARD_SUB: usize = 16;

type MapLeaf<V> = Option<Arc<ChunkMap<V>>>;
type MapMid<V> = Option<Arc<[MapLeaf<V>; SHARD_SUB]>>;
type SetLeaf = Option<Arc<ChunkSet>>;
type SetMid = Option<Arc<[SetLeaf; SHARD_SUB]>>;

#[inline]
fn shard_index(c: &[i32; 3]) -> (usize, usize) {
    let h = svet_world::hash::ChunkBuildHasher::default().hash_one(c);
    (
        (h as usize) & (SHARD_TOP - 1),
        ((h >> 4) as usize) & (SHARD_SUB - 1),
    )
}

#[derive(Debug)]
pub(crate) struct SharedMap<V> {
    root: Arc<[MapMid<V>; SHARD_TOP]>,
    len: usize,
}

impl<V> Clone for SharedMap<V> {
    fn clone(&self) -> Self {
        Self {
            root: Arc::clone(&self.root),
            len: self.len,
        }
    }
}

impl<V> Default for SharedMap<V> {
    fn default() -> Self {
        Self {
            root: Arc::new(std::array::from_fn(|_| None)),
            len: 0,
        }
    }
}

impl<V: Clone> SharedMap<V> {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn get(&self, c: &[i32; 3]) -> Option<&V> {
        let (t, s) = shard_index(c);
        self.root[t].as_deref()?[s].as_deref()?.get(c)
    }

    pub(crate) fn contains_key(&self, c: &[i32; 3]) -> bool {
        self.get(c).is_some()
    }

    pub(crate) fn insert(&mut self, c: [i32; 3], v: V) {
        let (t, s) = shard_index(&c);
        let top = Arc::make_mut(&mut self.root);
        let mid =
            Arc::make_mut(top[t].get_or_insert_with(|| Arc::new(std::array::from_fn(|_| None))));
        let leaf = Arc::make_mut(mid[s].get_or_insert_with(|| Arc::new(ChunkMap::default())));
        if leaf.insert(c, v).is_none() {
            self.len += 1;
        }
    }

    pub(crate) fn remove(&mut self, c: &[i32; 3]) {
        let (t, s) = shard_index(c);
        if self.root[t]
            .as_deref()
            .and_then(|m| m[s].as_deref())
            .is_none_or(|l| !l.contains_key(c))
        {
            return;
        }
        let top = Arc::make_mut(&mut self.root);
        let mid = Arc::make_mut(top[t].as_mut().expect("checked above"));
        let leaf = Arc::make_mut(mid[s].as_mut().expect("checked above"));
        if leaf.remove(c).is_some() {
            self.len -= 1;
            if leaf.is_empty() {
                mid[s] = None;
            }
        }
    }

    pub(crate) fn from_iter_map(iter: impl IntoIterator<Item = ([i32; 3], V)>) -> Self {
        let mut buckets: [Option<[Option<ChunkMap<V>>; SHARD_SUB]>; SHARD_TOP] =
            std::array::from_fn(|_| None);
        let mut len = 0usize;
        for (c, v) in iter {
            let (t, s) = shard_index(&c);
            let mid = buckets[t].get_or_insert_with(|| std::array::from_fn(|_| None));
            let leaf = mid[s].get_or_insert_with(ChunkMap::default);
            if leaf.insert(c, v).is_none() {
                len += 1;
            }
        }
        let root =
            Arc::new(buckets.map(|m| m.map(|arr| Arc::new(arr.map(|leaf| leaf.map(Arc::new))))));
        Self { root, len }
    }
}

/// Persistent 2-level (`16 x 16 = 256` shards) copy-on-write `Arc` set keyed by chunk coordinate
/// (ADR-0143).
#[derive(Clone, Debug)]
pub(crate) struct SharedSet {
    root: Arc<[SetMid; SHARD_TOP]>,
    len: usize,
}

impl Default for SharedSet {
    fn default() -> Self {
        Self {
            root: Arc::new(std::array::from_fn(|_| None)),
            len: 0,
        }
    }
}

impl SharedSet {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn contains(&self, c: &[i32; 3]) -> bool {
        let (t, s) = shard_index(c);
        self.root[t]
            .as_deref()
            .and_then(|m| m[s].as_deref())
            .is_some_and(|l| l.contains(c))
    }

    pub(crate) fn insert(&mut self, c: [i32; 3]) {
        if self.contains(&c) {
            return;
        }
        let (t, s) = shard_index(&c);
        let top = Arc::make_mut(&mut self.root);
        let mid =
            Arc::make_mut(top[t].get_or_insert_with(|| Arc::new(std::array::from_fn(|_| None))));
        let leaf = Arc::make_mut(mid[s].get_or_insert_with(|| Arc::new(ChunkSet::default())));
        if leaf.insert(c) {
            self.len += 1;
        }
    }

    pub(crate) fn remove(&mut self, c: &[i32; 3]) {
        if !self.contains(c) {
            return;
        }
        let (t, s) = shard_index(c);
        let top = Arc::make_mut(&mut self.root);
        let mid = Arc::make_mut(top[t].as_mut().expect("checked above"));
        let leaf = Arc::make_mut(mid[s].as_mut().expect("checked above"));
        if leaf.remove(c) {
            self.len -= 1;
            if leaf.is_empty() {
                mid[s] = None;
            }
        }
    }

    pub(crate) fn from_iter_set(iter: impl IntoIterator<Item = [i32; 3]>) -> Self {
        let mut buckets: [Option<[Option<ChunkSet>; SHARD_SUB]>; SHARD_TOP] =
            std::array::from_fn(|_| None);
        let mut len = 0usize;
        for c in iter {
            let (t, s) = shard_index(&c);
            let mid = buckets[t].get_or_insert_with(|| std::array::from_fn(|_| None));
            let leaf = mid[s].get_or_insert_with(ChunkSet::default);
            if leaf.insert(c) {
                len += 1;
            }
        }
        let root =
            Arc::new(buckets.map(|m| m.map(|arr| Arc::new(arr.map(|leaf| leaf.map(Arc::new))))));
        Self { root, len }
    }

    #[cfg(test)]
    pub(crate) fn to_hash_set(&self) -> HashSet<[i32; 3]> {
        let mut out = HashSet::with_capacity(self.len);
        for mid in self.root.iter().flatten() {
            for leaf in mid.iter().flatten() {
                out.extend(leaf.iter().copied());
            }
        }
        out
    }
}

/// A [`ChunkSet`] noting every chunk changed since the last [`Books`] snapshot (`None` on
/// overflow), mirroring [`BlockCounts`].
#[derive(Debug)]
pub(crate) struct TrackedSet {
    set: ChunkSet,
    touched: Option<Vec<[i32; 3]>>,
}

impl Default for TrackedSet {
    fn default() -> Self {
        Self {
            set: Default::default(),
            touched: Some(Vec::new()),
        }
    }
}

impl std::ops::Deref for TrackedSet {
    type Target = ChunkSet;

    fn deref(&self) -> &Self::Target {
        &self.set
    }
}

impl TrackedSet {
    pub(crate) fn insert(&mut self, c: [i32; 3]) -> bool {
        let inserted = self.set.insert(c);
        if inserted {
            note_change(&mut self.touched, c);
        }
        inserted
    }

    pub(crate) fn remove(&mut self, c: &[i32; 3]) -> bool {
        let removed = self.set.remove(c);
        if removed {
            note_change(&mut self.touched, *c);
        }
        removed
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&[i32; 3]) -> bool) {
        let touched = &mut self.touched;
        self.set.retain(|c| {
            let kept = keep(c);
            if !kept {
                note_change(touched, *c);
            }
            kept
        });
    }

    pub(crate) fn take_touched(&mut self) -> Option<Vec<[i32; 3]>> {
        self.touched.replace(Vec::new())
    }
}

/// The books as of one bake step, delta-shared via [`Arc`] shards (ADR-0143).
#[derive(Debug, Default)]
pub(crate) struct Books {
    /// The message's frame the step read.
    pub(crate) frame: u64,
    pub(crate) stats: QueueStats,
    pub(crate) shells: (u64, u64),
    pub(crate) ages: (Arc<Vec<u32>>, Arc<Vec<u32>>),
    /// Active bake ring `(eye, radius)` when streamed, so [`QueueRead::passed`] treats distant
    /// chunks outside the active ring as passed without stalling pre-roll.
    pub(crate) active_ring: Option<([i32; 3], i32)>,
    /// [`QueueRead::empty`] but for the mailbox: no job, fade, candidate, dig or due chunk.
    pub(crate) idle: bool,
    /// Candidate pool is non-empty and every remaining candidate is border-blocked outside the
    /// resident sphere.
    pub(crate) pool_border_blocked: bool,
    /// Edit boxes the books hold, not yet taken by a step.
    pub(crate) boxes: bool,
    /// No dig brick, dig job or ring-3 chunk.
    pub(crate) digs_quiet: bool,
    /// The store's blocks: first word and words, by chunk, shared via COW shards.
    pub(crate) blocks: SharedMap<(u64, u64)>,
    /// Chunks whose block is below its tier's count ([`BakeQueue::lesser`]), shared via COW shards.
    pub(crate) lesser: SharedSet,
    pub(crate) faceless: SharedSet,
    pub(crate) sealed: SharedSet,
    pub(crate) blocked: SharedSet,
    /// Chunks in a job, with dig bricks, in ring 3, or due a refinement or a catch-up.
    pub(crate) busy: HashSet<[i32; 3]>,
    /// Chunks whose only work is their catch-up ([`BakeQueue::only_catching_up`]).
    pub(crate) catching_up: HashSet<[i32; 3]>,
    /// The store's counts with no GPU words read ([`Store::stats`]).
    pub(crate) store_stats: StoreStats,
    /// The queue's dig trace after the step, under [`BakeQueue::trace_digs`] (a reading).
    pub(crate) dig_trace: Option<DigTrace>,
    /// The chunks whose block is the coarse pass's, under [`BakeQueue::trace_digs`] (a reading).
    pub(crate) coarse: Option<HashSet<[i32; 3]>>,
    /// The newest [`RuleHashes`] a step read on request ([`BakeQueue::ask_rule_hashes`]).
    pub(crate) rule_hashes: Option<std::sync::Arc<RuleHashes>>,
}

impl Books {
    /// The snapshot of `q` and `store` after the step that read `frame`: every large per-chunk
    /// table (`blocks`, `lesser`, `faceless`, `sealed`, `blocked`) is delta-updated inside
    /// [`BooksKeep`] and shared via `Arc` shards in `O(delta)` time (ADR-0143).
    pub(crate) fn of(q: &mut BakeQueue, store: &mut Store, frame: u64) -> Self {
        let (blocks, lesser, faceless, sealed, blocked, ages) = {
            profiling::scope!("bake thread: books lesser");
            let mut keep = std::mem::take(&mut q.books_keep);
            keep.update(q, store);
            let out = (
                keep.blocks.clone(),
                keep.lesser.clone(),
                keep.faceless.clone(),
                keep.sealed.clone(),
                keep.blocked.clone(),
                (Arc::clone(&keep.ages.0), Arc::clone(&keep.ages.1)),
            );
            q.books_keep = keep;
            out
        };
        Self::with(
            q, store, frame, blocks, lesser, faceless, sealed, blocked, ages,
        )
    }

    /// [`Books::of`] rebuilt from scratch over every table: the reference the delta-kept one equals.
    #[cfg(test)]
    pub(crate) fn full(q: &BakeQueue, store: &Store, frame: u64) -> Self {
        let blocks = SharedMap::from_iter_map(store.blocks.iter().map(|(&c, &v)| (c, v)));
        let lesser = SharedSet::from_iter_set(lesser_of(q, store));
        let faceless = SharedSet::from_iter_set(q.faceless.iter().copied());
        let sealed = SharedSet::from_iter_set(
            q.sealed
                .verdicts()
                .iter()
                .filter_map(|(&c, &(s, _))| s.then_some(c)),
        );
        let blocked = SharedSet::from_iter_set(q.blocked.marks().keys().copied());
        let ages = (
            Arc::new(q.ages_first.clone()),
            Arc::new(q.ages_full.clone()),
        );
        Self::with(
            q, store, frame, blocks, lesser, faceless, sealed, blocked, ages,
        )
    }

    /// The snapshot with its shared tables given.
    #[allow(
        clippy::too_many_arguments,
        reason = "the five delta-shared tables and ages pair are passed separately from Books::of and Books::full"
    )]
    fn with(
        q: &BakeQueue,
        store: &Store,
        frame: u64,
        blocks: SharedMap<(u64, u64)>,
        lesser: SharedSet,
        faceless: SharedSet,
        sealed: SharedSet,
        blocked: SharedSet,
        ages: (Arc<Vec<u32>>, Arc<Vec<u32>>),
    ) -> Self {
        let (busy, catching_up) = {
            profiling::scope!("bake thread: books busy");
            let jobs: HashSet<[i32; 3]> = q.lp.chunks().map(|c| c.0).collect();
            let catching_up = q
                .provisional
                .iter()
                .copied()
                .filter(|&c| q.only_catching_up(store, c, jobs.contains(&c)))
                .collect();
            let busy = jobs
                .into_iter()
                .chain(q.digs.keys().copied())
                .chain(q.reach.iter().copied())
                .chain(q.partial_due.iter().copied())
                .chain(q.provisional_due.iter().copied())
                .collect();
            (busy, catching_up)
        };
        Self {
            frame,
            stats: q.stats,
            shells: q.shells(),
            ages,
            active_ring: q.active_radius.map(|r| (q.eye, r)),
            idle: q.lp.idle()
                && q.shader_fades.len() == 0
                && q.counted_idle
                && q.stats.depth == 0
                && q.digs.is_empty()
                && q.reach.is_empty()
                && q.partial_due.is_empty()
                && q.provisional_due.is_empty(),
            pool_border_blocked: q.pool_border_blocked,
            boxes: !q.boxes.is_empty(),
            digs_quiet: q.digs.is_empty() && q.dig_open.is_empty() && q.reach.is_empty(),
            blocks,
            lesser,
            faceless,
            sealed,
            blocked,
            busy,
            catching_up,
            store_stats: store.stats(0, 0, 0),
            dig_trace: q.trace_digs.then(|| q.dig_trace()),
            coarse: q.trace_digs.then(|| store.coarse.clone()),
            rule_hashes: q.rule_hashes.clone(),
        }
    }

    /// About the bytes the snapshot holds, for the outbox's bound.
    pub(crate) fn bytes(&self) -> usize {
        let set = 12 + 8;
        std::mem::size_of::<Self>()
            + self.blocks.len() * (12 + 16 + 8)
            + (self.lesser.len()
                + self.faceless.len()
                + self.sealed.len()
                + self.blocked.len()
                + self.busy.len()
                + self.catching_up.len())
                * set
            + (self.ages.0.len() + self.ages.1.len()) * 4
    }
}

/// The chunks of `store`'s blocks below their tier's count ([`BakeQueue::lesser`]).
fn lesser_of(q: &BakeQueue, store: &Store) -> HashSet<[i32; 3]> {
    store
        .blocks
        .keys()
        .copied()
        .filter(|&c| q.lesser(store, c))
        .collect()
}

/// Each block's samples a brick direction ([`BakeQueue::block_count`]), noting every chunk a
/// change touches for the books' kept `lesser` ([`BooksKeep`]); reads go to the map.
#[derive(Debug)]
pub(crate) struct BlockCounts {
    counts: HashMap<[i32; 3], u32>,
    touched: Option<Vec<[i32; 3]>>,
}

impl Default for BlockCounts {
    fn default() -> Self {
        Self {
            counts: HashMap::new(),
            touched: Some(Vec::new()),
        }
    }
}

impl std::ops::Deref for BlockCounts {
    type Target = HashMap<[i32; 3], u32>;

    fn deref(&self) -> &Self::Target {
        &self.counts
    }
}

impl BlockCounts {
    pub(crate) fn insert(&mut self, c: [i32; 3], n: u32) -> Option<u32> {
        note_change(&mut self.touched, c);
        self.counts.insert(c, n)
    }

    pub(crate) fn remove(&mut self, c: &[i32; 3]) -> Option<u32> {
        let old = self.counts.remove(c);
        if old.is_some() {
            note_change(&mut self.touched, *c);
        }
        old
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&[i32; 3], &mut u32) -> bool) {
        let touched = &mut self.touched;
        self.counts.retain(|c, n| {
            let kept = keep(c, n);
            if !kept {
                note_change(touched, *c);
            }
            kept
        });
    }

    /// The chunks whose count changed since the last call, possibly repeated; `None` when too
    /// many went untaken to keep.
    fn take_touched(&mut self) -> Option<Vec<[i32; 3]>> {
        self.touched.replace(Vec::new())
    }
}

/// What a block's `lesser` reads besides its own count and coarse mark: the bands and the
/// camera's chunk centre they were read at (bits), the tiers, and the count without a focal
/// length.
type LesserKey = (Option<[u32; 3]>, [u32; 3], [u32; 3], u32);

/// The books' delta-maintained sharded snapshots kept across steps (ADR-0143): every large map
/// or set (`blocks`, `lesser`, `faceless`, `sealed`, `blocked`) updates only its touched entries
/// in `O(delta)` time and shares untouched `Arc` shards with published [`Books`] snapshots.
#[derive(Debug, Default)]
pub(crate) struct BooksKeep {
    pub(crate) blocks: SharedMap<(u64, u64)>,
    blocks_ready: bool,
    pub(crate) lesser: SharedSet,
    key: Option<LesserKey>,
    lesser_moved: Vec<[i32; 3]>,
    pub(crate) faceless: SharedSet,
    faceless_ready: bool,
    pub(crate) sealed: SharedSet,
    sealed_ready: bool,
    pub(crate) blocked: SharedSet,
    blocked_ready: bool,
    ages: (Arc<Vec<u32>>, Arc<Vec<u32>>),
}

impl BooksKeep {
    /// Notes an incremental band change computed by [`BakeQueue::retier`] so `lesser` updates
    /// only the `moved` chunks instead of rebuilding across all blocks on camera moves.
    pub(crate) fn note_retier(
        &mut self,
        old: (Option<Bands>, [f32; 3]),
        new: (Option<Bands>, [f32; 3]),
        tiers: [u32; 3],
        brick_samples: u32,
        moved: &[[i32; 3]],
    ) {
        let old_key: LesserKey = (
            old.0.map(|b| [b.focal_px, b.lo, b.hi].map(f32::to_bits)),
            old.1.map(f32::to_bits),
            tiers,
            brick_samples,
        );
        if self.key == Some(old_key) {
            self.key = Some((
                new.0.map(|b| [b.focal_px, b.lo, b.hi].map(f32::to_bits)),
                new.1.map(f32::to_bits),
                tiers,
                brick_samples,
            ));
            self.lesser_moved.extend_from_slice(moved);
        }
    }

    fn update(&mut self, q: &mut BakeQueue, store: &mut Store) {
        let key: LesserKey = (
            q.bands.map(|b| [b.focal_px, b.lo, b.hi].map(f32::to_bits)),
            q.eye_c.map(f32::to_bits),
            q.tiers,
            q.settings.brick_samples,
        );
        let stored = store.take_books_touched();
        let counted = q.block_count.take_touched();
        let moved = std::mem::take(&mut self.lesser_moved);

        // 1. `blocks`
        match (&stored, self.blocks_ready) {
            (Some(a), true) => {
                for &c in a {
                    match store.blocks.get(&c).copied() {
                        Some(v) => self.blocks.insert(c, v),
                        None => self.blocks.remove(&c),
                    }
                }
            }
            _ => {
                self.blocks = SharedMap::from_iter_map(store.blocks.iter().map(|(&c, &v)| (c, v)));
                self.blocks_ready = true;
            }
        }

        // 2. `lesser`
        match (stored, counted) {
            (Some(a), Some(b)) if self.key == Some(key) => {
                for c in a.into_iter().chain(b).chain(moved) {
                    if store.blocks.contains_key(&c) && q.lesser(store, c) {
                        self.lesser.insert(c);
                    } else {
                        self.lesser.remove(&c);
                    }
                }
            }
            _ => {
                self.lesser = SharedSet::from_iter_set(lesser_of(q, store));
                self.key = Some(key);
            }
        }

        // 3. `faceless`
        match (q.faceless.take_touched(), self.faceless_ready) {
            (Some(ch), true) => {
                for c in ch {
                    if q.faceless.contains(&c) {
                        self.faceless.insert(c);
                    } else {
                        self.faceless.remove(&c);
                    }
                }
            }
            _ => {
                self.faceless = SharedSet::from_iter_set(q.faceless.iter().copied());
                self.faceless_ready = true;
            }
        }

        // 4. `sealed`
        match (q.sealed.take_books_touched(), self.sealed_ready) {
            (Some(ch), true) => {
                for c in ch {
                    if q.sealed.holds(c) {
                        self.sealed.insert(c);
                    } else {
                        self.sealed.remove(&c);
                    }
                }
            }
            _ => {
                self.sealed = SharedSet::from_iter_set(
                    q.sealed
                        .verdicts()
                        .iter()
                        .filter_map(|(&c, &(s, _))| s.then_some(c)),
                );
                self.sealed_ready = true;
            }
        }

        // 5. `blocked`
        match (q.blocked.take_books_touched(), self.blocked_ready) {
            (Some(ch), true) => {
                for c in ch {
                    if q.blocked.contains_key(&c) {
                        self.blocked.insert(c);
                    } else {
                        self.blocked.remove(&c);
                    }
                }
            }
            _ => {
                self.blocked = SharedSet::from_iter_set(q.blocked.marks().keys().copied());
                self.blocked_ready = true;
            }
        }

        // 6. `ages` (only copy when entries were appended)
        if self.ages.0.len() != q.ages_first.len() {
            self.ages.0 = Arc::new(q.ages_first.clone());
        }
        if self.ages.1.len() != q.ages_full.len() {
            self.ages.1 = Arc::new(q.ages_full.clone());
        }
    }
}

impl QueueStats {
    /// `self`, a step's, after `earlier` steps taken in the same frame: the newest state, the
    /// read-back's and the submit's counts of both.
    pub(crate) fn after(self, earlier: &QueueStats) -> QueueStats {
        QueueStats {
            samples: self.samples + earlier.samples,
            ms: self.ms + earlier.ms,
            read_submits: self.read_submits + earlier.read_submits,
            submitted: self.submitted + earlier.submitted,
            submits: self.submits + earlier.submits,
            projected: if self.projected > 0.0 {
                self.projected
            } else {
                earlier.projected
            },
            open_at_draw: if self.open_at_draw > 0 {
                self.open_at_draw
            } else {
                earlier.open_at_draw
            },
            ..self
        }
    }

    /// `self` as a frame that took no step reads it: the state, no read-back or submit.
    pub(crate) fn idle(self) -> QueueStats {
        QueueStats {
            samples: 0,
            ms: 0.0,
            read_submits: 0,
            submitted: 0,
            submits: 0,
            projected: 0.0,
            open_at_draw: 0,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_world::ChunkExtent;

    /// Plan 0117 Phase 7a: over 1 000 seeded steps of block inserts and removes, coarse marks
    /// and counts changed (a block's class), the camera's chunk moved every 50 steps and the
    /// store's window moved once, the snapshot's kept `lesser` equals the one read over every
    /// block after every step, and the kept set is read again in full only when its key moved.
    #[test]
    fn the_kept_lesser_is_the_full_build_after_every_step() {
        let window = |x: i32| ChunkExtent::new([x - 6, -6, -6], [x + 6, 6, 6]);
        let mut store = Store::new(1 << 30);
        store.start_queue(window(0), crate::bake::BRICK_CELL);
        store.take_direct();
        let mut q = BakeQueue::new(BakeSettings::default(), Slice::flat(1.0));
        q.bands = Some(Bands {
            focal_px: 1_000.0,
            lo: q.far_normal[0],
            hi: q.far_normal[1],
        });
        let mut seed = 0x0117_7A00u64;
        let mut rand = move |m: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % m
        };
        let counts = [q.tiers[0], q.tiers[1], q.tiers[2], 7];
        let (mut x, mut rebuilt, mut kept, mut lesser_seen) = (0, 0u32, 0u32, 0usize);
        let mut next_addr = store.head_words.max(1_000);
        for step in 0..1_000u64 {
            if step % 50 == 49 {
                q.eye_c[0] += 64.0;
            }
            if step == 500 {
                x += 3;
                store.rewindow(window(x));
                store.take_direct();
            }
            for _ in 0..1 + rand(6) {
                let c = [
                    x + rand(11) as i32 - 5,
                    rand(11) as i32 - 5,
                    rand(11) as i32 - 5,
                ];
                match rand(5) {
                    0 | 1 => {
                        let addr = next_addr;
                        next_addr += 64;
                        if let Some((old_first, old_words)) = store.blocks.insert(c, (addr, 64)) {
                            store.block_words_sum = store.block_words_sum.saturating_sub(old_words);
                            store.release(old_first, old_words);
                        }
                        store.block_words_sum += 64;
                        store.end_words = store.end_words.max(addr + 64);
                        store.touch(c);
                        if rand(2) == 0 {
                            q.block_count.insert(c, counts[rand(4) as usize]);
                        }
                    }
                    2 => {
                        store.remove(ChunkCoord(c));
                        q.block_count.remove(&c);
                    }
                    3 => store.mark_coarse(ChunkCoord(c), rand(2) == 0),
                    _ => {
                        q.block_count.insert(c, counts[rand(4) as usize]);
                    }
                }
            }
            let key = q.books_keep.key;
            let books = Books::of(&mut q, &mut store, step);
            let full = lesser_of(&q, &store);
            assert_eq!(books.lesser.to_hash_set(), full, "step {step}");
            assert_eq!(books.blocks.len(), store.blocks.len(), "step {step} blocks");
            if q.books_keep.key == key {
                kept += 1;
            } else {
                rebuilt += 1;
            }
            lesser_seen = lesser_seen.max(full.len());
        }
        assert!(
            kept > 900 && rebuilt >= 20 && lesser_seen > 50,
            "{kept} kept, {rebuilt} rebuilt, at most {lesser_seen} lesser"
        );
    }

    mod reading {
        use super::*;

        /// Plan 0204 Phase 3 ABBA reading (CPU-only): measures `Books::of` (`bake thread snapshot`)
        /// p50/p95/p99/max across 120 realistic active-ring flight steps while the render thread
        /// holds the previous published `Arc<Books>`.
        #[test]
        #[ignore = "reading"]
        fn bake_thread_snapshot_abba_reading() {
            use crate::bake::faces::ChunkMasks;
            use crate::bake::queue::reach::{Blocked, Blocker};
            use crate::bake::seal::{SharedShells, Verdict};

            let window = ChunkExtent::new([-24, -24, -24], [25, 25, 25]);
            let mut store = Store::new(1 << 30);
            store.start_queue(window, crate::bake::BRICK_CELL);
            store.take_direct();
            let mut q = BakeQueue::new(BakeSettings::default(), Slice::flat(1.0));
            q.far_normal = [0.5, 2.0];
            let mut view = QueueView {
                eye: [32.0, 32.0, 32.0],
                forward: [1.0, 0.0, 0.0],
                resident: None,
                samples: None,
                hold: None,
                half_angle: 0.7,
                frustum: None,
                full_radius: None,
                lod_radius: None,
                focal_px: Some(1_000.0),
            };
            q.retier(&mut store, &view, [0, 0, 0]);

            let mut next_addr = store.head_words.max(1_000);
            for i in 0..16_000i32 {
                let c = [(i % 32) - 16, ((i / 32) % 32) - 16, (i / 1024) - 8];
                store.blocks.insert(c, (next_addr, 64));
                store.block_words_sum += 64;
                next_addr += 64;
                store.end_words = store.end_words.max(next_addr);
                store.touch(c);
                q.block_count
                    .insert(c, if i % 2 == 0 { q.tiers[0] } else { q.tiers[2] });
            }
            for i in 0..12_000i32 {
                q.faceless
                    .insert([((i % 32) - 16), ((i / 32) % 32) - 16, 10 + (i / 1024)]);
            }
            let shells = SharedShells::default();
            let empty_masks = ChunkMasks::of(
                &svet_world::layout::Chunk::uniform(svet_world::AIR),
                &vec![0u8; 1 << 16],
            );
            let verdicts: Vec<Verdict> = (0..32_000i32)
                .map(|i| Verdict {
                    c: [(i % 40) - 20, ((i / 40) % 40) - 20, (i / 1600) - 10],
                    sealed: i % 2 == 0,
                    seq: 1 + i as u64,
                })
                .collect();
            q.sealed.take(&PreparedMasks {
                classes: Default::default(),
                masks: empty_masks.clone(),
                dirs: 0,
                ns: 0,
                seal_ns: 0,
                verdicts,
                shells: shells.clone(),
            });
            for i in 0..2_000i32 {
                q.blocked.insert(
                    [(i % 20) - 10, ((i / 20) % 20) - 10, 20 + (i / 400)],
                    Blocked {
                        at: 1,
                        by: Blocker::Lights,
                    },
                );
            }

            // Warm up initial snapshot + keep previous published Arc alive across each step.
            let mut published = Arc::new(Books::of(&mut q, &mut store, 0));
            for w in 1..=5u64 {
                published = Arc::new(Books::of(&mut q, &mut store, w));
            }

            let mut samples_us = Vec::with_capacity(120);
            for step in 1..=120u64 {
                let seq = 100_000 + step;
                if step % 15 == 0 {
                    let cx = (step / 15) as i32;
                    view.eye[0] = (cx * 64 + 32) as f32;
                    q.retier(&mut store, &view, [cx, 0, 0]);
                }
                for k in 0..6i32 {
                    let c = [(step as i32 + k) % 16, k - 3, 0];
                    let addr = next_addr;
                    next_addr += 64;
                    if let Some((of, ow)) = store.blocks.insert(c, (addr, 64)) {
                        store.block_words_sum = store.block_words_sum.saturating_sub(ow);
                        store.release(of, ow);
                    }
                    store.block_words_sum += 64;
                    store.end_words = store.end_words.max(addr + 64);
                    store.touch(c);
                    q.block_count
                        .insert(c, q.tiers[(step as usize + k as usize) % 3]);
                }
                for k in 0..4i32 {
                    let c = [20 + (step as i32 % 4), k, 15];
                    if step % 2 == 0 {
                        q.faceless.insert(c);
                    } else {
                        q.faceless.remove(&c);
                    }
                    q.blocked.insert(
                        [c[0], c[1], 21],
                        Blocked {
                            at: step,
                            by: Blocker::Lights,
                        },
                    );
                }
                q.sealed.take(&PreparedMasks {
                    classes: Default::default(),
                    masks: empty_masks.clone(),
                    dirs: 0,
                    ns: 0,
                    seal_ns: 0,
                    verdicts: vec![Verdict {
                        c: [step as i32 % 20 - 10, 0, 0],
                        sealed: step % 2 == 1,
                        seq,
                    }],
                    shells: shells.clone(),
                });

                let t0 = crate::bake::stopwatch();
                let next = Arc::new(Books::of(&mut q, &mut store, step + 10));
                let us = crate::bake::job::seconds_since(t0) * 1e6;
                // Render thread holds `published` across the `Books::of` call, then swaps.
                std::hint::black_box(published.blocks.len());
                published = next;
                samples_us.push(us);
            }
            std::hint::black_box(published.frame);
            samples_us.sort_by(f64::total_cmp);
            let pct = |p: f64| -> f64 {
                let idx = ((samples_us.len() as f64 * p).ceil() as usize)
                    .saturating_sub(1)
                    .min(samples_us.len() - 1);
                samples_us[idx]
            };
            let mean = samples_us.iter().sum::<f64>() / samples_us.len() as f64;
            println!(
                "ABBA_SNAPSHOT p50={:.1}us p95={:.1}us p99={:.1}us max={:.1}us mean={:.1}us blocks={} sealed={} faceless={}",
                pct(0.50),
                pct(0.95),
                pct(0.99),
                samples_us[samples_us.len() - 1],
                mean,
                published.blocks.len(),
                published.sealed.len(),
                published.faceless.len(),
            );
        }
    }
}
