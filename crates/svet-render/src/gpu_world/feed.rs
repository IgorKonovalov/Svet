//! The mirror's reader of the world's change feed (ADR-0106), and the passes that keep it off
//! the world's walks.
//!
//! Each sync pulls at most [`GpuWorldConfig::pull_max`] entries through the mirror's own
//! [`ChangeCursor`]: a `Full` or `Lod` entry of a chunk inside the window enters the pending
//! set at its distance (once; its changed bricks join the ones it waits with), a `Gone` entry
//! drops the chunk's record and its pending entry (a no-op for an eviction
//! [`GpuWorld::apply_events`] already dropped). A new mirror's cursor starts before every
//! entry, so its first pulls are the world's resident chunks and nothing walks the store.
//!
//! Three passes run as resumable slices of at most `pull_max` chunks a sync: the pending set's
//! re-key after a focus change (nearest the old focus first), the lookup of the chunks a window
//! move brought in (nearest the focus first), and, after a pull reports `removals_lost`, the
//! check of every chunk the mirror holds against the world (farthest first). A sync with
//! neither a byte nor a time budget pulls until the feed is read and runs each pass to its
//! end: it uploads everything, so it learns of everything.
//!
//! Chunks outside the window are not kept from the feed: a window move looks its entering
//! chunks up in the world, as before.

use super::*;
use svet_world::layout::{Bricks as Changed, ChangeCursor, ChunkState};

/// Every brick slot of a chunk: a chunk queued whole.
pub(super) const WHOLE: [u64; 8] = [u64::MAX; 8];

/// The mirror's place in the feed and its sliced passes.
#[derive(Default)]
pub(super) struct FeedReader {
    pub(super) cursor: ChangeCursor,
    /// Chunks of the window's entering slabs not yet looked up; nearest the focus last once
    /// `entering_sorted`.
    pub(super) entering: Vec<ChunkCoord>,
    entering_sorted: bool,
    /// The held-set check after `removals_lost`.
    pub(super) held: HeldCheck,
}

/// A resumable check of the chunks a reader holds against the world, at most `max` a step,
/// farthest from the focus first.
#[derive(Debug, Default)]
pub(super) struct HeldCheck {
    /// Nearest first: a step pops from the end.
    list: Vec<ChunkCoord>,
}

impl HeldCheck {
    /// Starts a check of `held` (repeats allowed), replacing any check in progress.
    pub(super) fn start(&mut self, held: impl IntoIterator<Item = ChunkCoord>, focus: ChunkCoord) {
        let mut list: Vec<ChunkCoord> = held.into_iter().collect();
        list.sort_unstable_by_key(|c| (c.distance2(focus), c.0));
        list.dedup();
        self.list = list;
    }

    /// Checks at most `max` chunks, farthest first: those `holds` refuses come back, to be
    /// dropped.
    pub(super) fn step(
        &mut self,
        max: usize,
        mut holds: impl FnMut(ChunkCoord) -> bool,
    ) -> Vec<ChunkCoord> {
        let n = max.min(self.list.len());
        let from = self.list.len() - n;
        let out = self.list[from..]
            .iter()
            .rev()
            .copied()
            .filter(|&c| !holds(c));
        let out = out.collect();
        self.list.truncate(from);
        out
    }

    /// Chunks left to check.
    pub(super) fn left(&self) -> usize {
        self.list.len()
    }
}

impl GpuWorld {
    /// Whether this sync has neither a byte nor a time budget: it reads the feed to its end.
    fn unbudgeted(&self) -> bool {
        self.cfg.sync_budget_bytes == u64::MAX && self.cfg.sync_budget_time.is_none()
    }

    /// Pulls the world's changes and runs the sliced passes; fills `st`'s feed counts.
    pub(super) fn pull_changes(&mut self, world: &World, st: &mut SyncStats) {
        let drain = self.unbudgeted();
        let max = self.cfg.pull_max.max(1);
        let slice = if drain { usize::MAX } else { max };
        // The four parts each run inside a scope nested in `mirror sync: pull changes`.
        {
            profiling::scope!("mirror sync: pull");
            let mut more = true;
            while more {
                let changes = world.changes(&mut self.feed.cursor, max);
                st.pulled_changes += changes.entries.len() as u64;
                if changes.removals_lost {
                    st.removals_lost += 1;
                    let held = self
                        .recs
                        .mirrored
                        .keys()
                        .chain(self.window.pending_d2.keys());
                    self.feed
                        .held
                        .start(held.copied().collect::<Vec<_>>(), self.window.focus);
                }
                // A pull's removals are dropped in coordinate order, not the feed's: the order of
                // the freed slots and records, which later allocations follow, is then the same
                // whichever order the stream's workers finished in.
                let mut gone = Vec::new();
                for e in &changes.entries {
                    match e.state {
                        ChunkState::Gone => gone.push(e.chunk),
                        _ => self.take_change(e.chunk, e.state, e.bricks),
                    }
                }
                gone.sort_unstable();
                for c in gone {
                    self.drop_chunk(c);
                }
                more = changes.more;
                if !drain {
                    break;
                }
            }
            st.unread_changes = if more {
                world.unread(&self.feed.cursor) as u64
            } else {
                0
            };
        }
        {
            profiling::scope!("mirror sync: rekey");
            self.rekey(slice);
        }
        {
            profiling::scope!("mirror sync: enter");
            self.enter(world, slice, st);
        }
        if self.feed.held.left() > 0 {
            profiling::scope!("mirror sync: held check");
            let gone = self.feed.held.step(slice, |c| {
                world.store().contains(c) || world.lod(c).is_some()
            });
            for c in gone {
                self.drop_chunk(c);
            }
        }
    }

    /// One pulled `Full` or `Lod` entry: queued when inside the window.
    fn take_change(&mut self, c: ChunkCoord, state: ChunkState, bricks: Changed) {
        match state {
            ChunkState::Gone => {}
            ChunkState::Full | ChunkState::Lod if self.in_window(c) => {
                self.forget_size(c);
                let mask = match bricks {
                    Changed::Union(u) => u,
                    Changed::WholeChunk => WHOLE,
                };
                self.enqueue_bricks(c, mask);
            }
            ChunkState::Full | ChunkState::Lod => {}
        }
    }

    /// Re-keys at most `n` chunks queued under an older focus, nearest it first.
    fn rekey(&mut self, n: usize) {
        for _ in 0..n {
            let Some((_, c)) = self.window.rekey.pop_first() else {
                break;
            };
            self.enqueue_keyed(c);
        }
    }

    /// A window move brought in `coords`: they wait for a lookup.
    pub(super) fn note_entering(&mut self, coords: Vec<ChunkCoord>) {
        self.feed.entering.extend(coords);
        self.feed.entering_sorted = false;
    }

    /// The focus moved: the entering chunks are ordered again before the next lookup.
    pub(super) fn focus_moved(&mut self) {
        self.feed.entering_sorted = false;
    }

    /// Looks up at most `n` entering chunks, nearest the focus first, and queues each the
    /// world holds that the mirror neither holds nor queues.
    fn enter(&mut self, world: &World, n: usize, st: &mut SyncStats) {
        if self.feed.entering.is_empty() {
            return;
        }
        if !self.feed.entering_sorted {
            let mut list = std::mem::take(&mut self.feed.entering);
            list.retain(|&c| self.in_window(c));
            let f = self.window.focus;
            list.sort_unstable_by_key(|c| std::cmp::Reverse((c.distance2(f), c.0)));
            list.dedup();
            self.feed.entering = list;
            self.feed.entering_sorted = true;
        }
        for _ in 0..n {
            let Some(c) = self.feed.entering.pop() else {
                break;
            };
            st.entering_looked_up += 1;
            if !self.in_window(c)
                || self.recs.mirrored.contains_key(&c)
                || self.window.pending_d2.contains_key(&c)
            {
                continue;
            }
            if world.store().contains(c) || world.lod(c).is_some() {
                self.enqueue(c);
            }
        }
    }

    /// Takes the slot images among `events`' prepared results ([`GpuWorld::take_images`]),
    /// then drops the chunks `events` evicted, with their images, at once. The chunks `events`
    /// loaded and demoted reach the mirror through the world's change feed at the next `sync`,
    /// and so do the evictions of a caller that passes no events: their `Gone` entries drop
    /// what is still held, and nothing once it was dropped here.
    pub fn apply_events(&mut self, events: &StreamEvents) {
        self.take_images(&events.prepared);
        for &c in &events.evicted {
            self.drop_chunk(c);
        }
    }

    /// Forgets `coord`: its slots and record go to the free lists and its table entry is
    /// cleared on the next sync.
    pub(super) fn drop_chunk(&mut self, coord: ChunkCoord) {
        self.unqueue(coord);
        self.drop_record(coord);
    }

    /// Frees `coord`'s record and slots and clears its table entry, leaving it queued.
    pub(super) fn drop_record(&mut self, coord: ChunkCoord) {
        let Some(Mirrored { record: rec, .. }) = self.recs.mirrored.remove(&coord) else {
            return;
        };
        self.note_change(coord);
        self.columns.remove(coord);
        if let Some(slots) = self
            .field
            .band
            .as_mut()
            .and_then(|b| b.slots.remove(&coord))
        {
            for &u in slots.iter().filter(|&&u| u != ABSENT) {
                self.field
                    .band
                    .as_mut()
                    .expect("held above")
                    .items
                    .remove(&u);
                self.pool.free_slot(u);
            }
        }
        if self.field.band.is_some() {
            self.field.shells.insert(coord);
        }
        self.drop_lights(coord);
        let base = rec as usize * RECORD_WORDS;
        let mut slots = Vec::new();
        let mut emptied = Vec::new();
        for i in base + ENTRY_WORD..base + RECORD_WORDS {
            let e = self.recs.entries[i];
            if e & FULL_BIT == 0 {
                continue;
            }
            let u = e & UNIT_MASK;
            if self.pool.unlive(u) {
                emptied.push(u / PAGE_UNITS);
            }
            slots.push(u);
        }
        self.recs.entries[base..base + RECORD_WORDS].fill(0);
        for p in emptied {
            self.pool.release_page(p);
        }
        // Slots of a released page are not listed. The rest are pushed highest first, so the
        // next allocations pop them in ascending order and the chunk that reuses them is
        // written in long runs.
        slots.retain(|u| self.pool.page_bin[(u / PAGE_UNITS) as usize].is_some());
        slots.sort_unstable_by(|a, b| b.cmp(a));
        for u in slots {
            let k = self.pool.page_bin[(u / PAGE_UNITS) as usize].expect("held above") as usize;
            self.pool.bins[k].free.push(u);
        }
        self.recs.free.push(rec);
        if self.in_window(coord) {
            let i = crate::debug::table_index(self, coord);
            let t = self.window.table[i as usize];
            if t != ABSENT && t & RECORD_MASK == rec {
                self.window.table[i as usize] = ABSENT;
                self.window.table_changed.push(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_world::layout::{Chunk, FeedCaps};
    use svet_world::{AIR, MaterialTable};

    /// After a `Gone` cap overflow a reader that held every chunk gets `removals_lost`; the
    /// held-set check over what it holds visits at most `max` chunks a step, farthest first,
    /// and ends with nothing held that the world does not hold.
    #[test]
    fn the_held_check_after_lost_removals_is_sliced_and_ends_with_the_world() {
        let world = World::new(&MaterialTable::new()).with_feed_caps(FeedCaps { gone: 4, ring: 4 });
        let coords: Vec<ChunkCoord> = (0..40).map(|x| ChunkCoord([x, x % 3, 0])).collect();
        for &c in &coords {
            world.store().insert(c, Chunk::uniform(AIR));
        }
        let mut cursor = ChangeCursor::new();
        let first = world.changes(&mut cursor, usize::MAX);
        assert_eq!(first.entries.len(), 40);
        let mut held: HashSet<ChunkCoord> = first.entries.iter().map(|e| e.chunk).collect();
        // Every third chunk leaves: 14 removals past a cap of 4.
        for c in coords.iter().step_by(3) {
            world.store().remove(*c);
        }
        let pulled = world.changes(&mut cursor, 2);
        assert!(
            pulled.removals_lost,
            "the cap trimmed removals the cursor had not read"
        );
        assert_eq!(pulled.entries.len(), 2);
        for e in &pulled.entries {
            held.remove(&e.chunk);
        }
        let focus = ChunkCoord([0; 3]);
        let mut check = HeldCheck::default();
        check.start(held.iter().copied(), focus);
        let max = 7;
        let mut steps = 0;
        let mut last_d2 = i64::MAX;
        while check.left() > 0 {
            let before = check.left();
            let mut visited = Vec::new();
            let gone = check.step(max, |c| {
                visited.push(c);
                world.store().contains(c)
            });
            assert!(
                before - check.left() <= max,
                "step {steps} visited {}",
                before - check.left()
            );
            assert_eq!(visited.len(), before - check.left());
            for c in &visited {
                let d2 = c.distance2(focus);
                assert!(
                    d2 <= last_d2,
                    "farthest first: {c:?} at {d2} after {last_d2}"
                );
                last_d2 = d2;
            }
            for c in gone {
                held.remove(&c);
            }
            steps += 1;
        }
        assert_eq!(
            steps,
            38usize.div_ceil(max),
            "the 38 held chunks in steps of {max}"
        );
        let resident: HashSet<ChunkCoord> = world.store().coords().into_iter().collect();
        assert_eq!(held, resident);
        assert_eq!(resident.len(), 26);
    }
}
