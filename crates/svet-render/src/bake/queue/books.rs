//! The books' snapshot the bake thread publishes with each step's results (ADR-0083): what the
//! render thread's public reads ([`QueueRead`]) and the store's reads consult while the books
//! live on the bake thread. It is made on the bake thread, after the step, and swapped in by the
//! render thread when it takes the step's lists, so its answers stand as of the newest list
//! taken.

use super::reach::Blocked;
use super::*;
use crate::bake::store::note_change;
use std::collections::{HashMap, HashSet};

/// The books as of one bake step, owned.
#[derive(Debug, Default)]
pub(crate) struct Books {
    /// The message's frame the step read.
    pub(crate) frame: u64,
    pub(crate) stats: QueueStats,
    pub(crate) shells: (u64, u64),
    pub(crate) ages: (Vec<u32>, Vec<u32>),
    /// [`QueueRead::empty`] but for the mailbox: no job, fade, candidate, dig or due chunk.
    pub(crate) idle: bool,
    /// Edit boxes the books hold, not yet taken by a step.
    pub(crate) boxes: bool,
    /// No dig brick, dig job or ring-3 chunk.
    pub(crate) digs_quiet: bool,
    /// The store's blocks: first word and words, by chunk.
    pub(crate) blocks: BTreeMap<[i32; 3], (u64, u64)>,
    /// Chunks whose block is below its tier's count ([`BakeQueue::lesser`]), shared with the
    /// queue's [`BooksKeep`] while no block changes.
    pub(crate) lesser: Arc<HashSet<[i32; 3]>>,
    pub(crate) faceless: HashSet<[i32; 3]>,
    pub(crate) sealed: SealedView,
    pub(crate) blocked: BlockedView,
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
    /// The snapshot of `q` and `store` after the step that read `frame`: `lesser` from the queue's [`BooksKeep`] by the chunks changed since the
    /// last snapshot, the rest copied whole.
    pub(crate) fn of(q: &mut BakeQueue, store: &mut Store, frame: u64) -> Self {
        let lesser = {
            profiling::scope!("bake thread: books lesser");
            let mut keep = std::mem::take(&mut q.books_keep);
            keep.update(q, store);
            let lesser = keep.lesser.clone();
            q.books_keep = keep;
            lesser
        };
        Self::with(q, store, frame, lesser)
    }

    /// [`Books::of`] with `lesser` read over every block: the reference the kept one equals.
    #[cfg(test)]
    pub(crate) fn full(q: &BakeQueue, store: &Store, frame: u64) -> Self {
        Self::with(q, store, frame, Arc::new(lesser_of(q, store)))
    }

    /// The snapshot with `lesser` given.
    fn with(q: &BakeQueue, store: &Store, frame: u64, lesser: Arc<HashSet<[i32; 3]>>) -> Self {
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
        let blocks = {
            profiling::scope!("bake thread: books blocks");
            store.blocks.clone()
        };
        // Copies of the sets' tables, not sets collected again: no key is hashed.
        let (faceless, sealed, blocked) = {
            profiling::scope!("bake thread: books sets");
            (
                q.faceless.clone(),
                SealedView(q.sealed.verdicts().clone()),
                BlockedView(q.blocked.marks().clone()),
            )
        };
        Self {
            frame,
            stats: q.stats,
            shells: q.shells(),
            ages: (q.ages_first.clone(), q.ages_full.clone()),
            idle: q.lp.idle()
                && q.fades.is_empty()
                && q.shader_fades.len() == 0
                && q.counted_idle
                && q.stats.depth == 0
                && q.digs.is_empty()
                && q.reach.is_empty()
                && q.partial_due.is_empty()
                && q.provisional_due.is_empty(),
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

/// The sealed verdicts as the step left them: a copy of the queue's verdict table.
#[derive(Debug, Default)]
pub(crate) struct SealedView(HashMap<[i32; 3], (bool, u64)>);

impl SealedView {
    /// Whether `c` is held sealed ([`sealed::Sealed::holds`]).
    pub(crate) fn contains(&self, c: &[i32; 3]) -> bool {
        self.0.get(c).is_some_and(|v| v.0)
    }

    /// Verdicts held, sealed or not.
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
}

/// The blocked marks as the step left them: a copy of the queue's mark table.
#[derive(Debug, Default)]
pub(crate) struct BlockedView(ChunkMap<Blocked>);

impl BlockedView {
    /// Whether `c` holds a blocked mark.
    pub(crate) fn contains(&self, c: &[i32; 3]) -> bool {
        self.0.contains_key(c)
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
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

/// The books' `lesser` set kept across snapshots: read again only for the chunks whose block,
/// coarse mark or count changed since the last snapshot ([`Store::take_books_touched`],
/// [`BlockCounts`]), and over every block when the key it reads changed or a change list
/// overflowed. A snapshot shares the set until the next change copies it.
#[derive(Debug, Default)]
pub(crate) struct BooksKeep {
    pub(crate) lesser: Arc<HashSet<[i32; 3]>>,
    key: Option<LesserKey>,
}

impl BooksKeep {
    fn update(&mut self, q: &mut BakeQueue, store: &mut Store) {
        let key: LesserKey = (
            q.bands.map(|b| [b.focal_px, b.lo, b.hi].map(f32::to_bits)),
            q.eye_c.map(f32::to_bits),
            q.tiers,
            q.settings.brick_samples,
        );
        let stored = store.take_books_touched();
        let counted = q.block_count.take_touched();
        match (stored, counted) {
            (Some(a), Some(b)) if self.key == Some(key) => {
                if a.is_empty() && b.is_empty() {
                    return;
                }
                let set = Arc::make_mut(&mut self.lesser);
                for c in a.into_iter().chain(b) {
                    if store.blocks.contains_key(&c) && q.lesser(store, c) {
                        set.insert(c);
                    } else {
                        set.remove(&c);
                    }
                }
            }
            _ => {
                self.lesser = Arc::new(lesser_of(q, store));
                self.key = Some(key);
            }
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
                        store.blocks.insert(c, (1_000 * step, 64));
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
            assert_eq!(*books.lesser, full, "step {step}");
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
}
