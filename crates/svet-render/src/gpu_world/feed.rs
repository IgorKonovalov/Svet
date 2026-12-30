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
//! Two passes run as resumable slices of at most `pull_max` chunks a sync: the lookup of the
//! chunks a window move brought in (nearest the focus first), and, after a pull reports
//! `removals_lost`, the check of every chunk the mirror holds against the world (farthest
//! first). The pending set is held by place, so a focus change re-keys nothing. A sync with
//! neither a byte nor a time budget pulls until the feed is read and runs each pass to its
//! end: it uploads everything, so it learns of everything.
//!
//! Chunks outside the window are not kept from the feed: a window move looks its entering
//! chunks up in the world, as before.

use super::*;
use svet_world::layout::{Bricks as Changed, ChangeCursor, Changes, ChunkState};

/// Every brick slot of a chunk: a chunk queued whole.
pub(super) const WHOLE: [u64; 8] = [u64::MAX; 8];

/// The mirror's place in the feed and its sliced passes.
#[derive(Default)]
pub(super) struct FeedReader {
    pub(super) cursor: ChangeCursor,
    /// Reusable pull buffer avoiding per-sync `Vec<Change>` allocations (ADR-0152).
    pulled: Changes,
    /// Reusable scratch buffer for sorting pulled `Gone` coordinates.
    gone: Vec<ChunkCoord>,
    /// Reusable scratch buffer for batched `note_changes` coordinates.
    noted: Vec<ChunkCoord>,
    /// Resident chunks observed outside the mirror window (either pulled while outside the
    /// window or left behind when the window moved over a pre-populated or wider-residency
    /// world). Stays empty when the window encloses streamed residency so window moves pay O(1)
    /// entering work instead of sorting `W^3` empty coordinates (ADR-0143).
    pub(super) outside_resident: HashSet<ChunkCoord, svet_world::hash::ChunkBuildHasher>,
    /// Resident chunks that crossed from `outside_resident` into the window and await lookup;
    /// nearest the focus last when `entering_sorted` is the focus.
    pub(super) entering: Vec<ChunkCoord>,
    entering_sorted: Option<ChunkCoord>,
    /// The held-set check after `removals_lost`.
    pub(super) held: HeldCheck,
}

/// A resumable check of the chunks a reader holds against the world, at most `max` a step,
/// farthest from the focus first.
#[derive(Debug, Default)]
pub(super) struct HeldCheck {
    /// Nearest first: a step pops from the end.
    list: Vec<ChunkCoord>,
    /// Set when another `removals_lost` fires while `list` is still draining, so the active
    /// sliced pass finishes instead of re-sorting `O(held)` chunks every sync (ADR-0152).
    restart_owed: bool,
}

impl HeldCheck {
    /// Starts a check of `held` (repeats allowed), replacing any check in progress.
    pub(super) fn start(&mut self, held: impl IntoIterator<Item = ChunkCoord>, focus: ChunkCoord) {
        let mut list: Vec<ChunkCoord> = held.into_iter().collect();
        list.sort_unstable_by_key(|c| (c.distance2(focus), c.0));
        list.dedup();
        self.list = list;
        self.restart_owed = false;
    }

    /// Notes `removals_lost`: starts immediately when idle, or schedules one follow-up pass
    /// once the active slice finishes.
    pub(super) fn note_lost(
        &mut self,
        held: impl IntoIterator<Item = ChunkCoord>,
        focus: ChunkCoord,
    ) {
        if self.list.is_empty() {
            self.start(held, focus);
        } else {
            self.restart_owed = true;
        }
    }

    /// Takes and clears `restart_owed` once the active pass has drained.
    pub(super) fn take_restart_owed(&mut self) -> bool {
        self.list.is_empty() && std::mem::replace(&mut self.restart_owed, false)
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
        // The three parts each run inside a scope nested in `mirror sync: pull changes`.
        {
            profiling::scope!("mirror sync: pull");
            let mut pulled = std::mem::take(&mut self.feed.pulled);
            let mut gone = std::mem::take(&mut self.feed.gone);
            let mut noted = std::mem::take(&mut self.feed.noted);
            noted.clear();
            let mut more = true;
            while more {
                world.changes_into(&mut self.feed.cursor, max, &mut pulled);
                st.pulled_changes += pulled.entries.len() as u64;
                if pulled.removals_lost {
                    st.removals_lost += 1;
                    let focus = self.window.focus;
                    if self.feed.held.left() == 0 {
                        let held = self
                            .recs
                            .mirrored
                            .keys()
                            .copied()
                            .chain(self.window.pending.iter());
                        self.feed.held.note_lost(held.collect::<Vec<_>>(), focus);
                    } else {
                        self.feed.held.note_lost(std::iter::empty(), focus);
                    }
                    if !self.feed.outside_resident.is_empty() {
                        self.feed
                            .outside_resident
                            .retain(|&c| world.store().contains(c) || world.lod(c).is_some());
                    }
                }
                // A pull's removals are dropped in coordinate order, not the feed's: the order of
                // the freed slots and records, which later allocations follow, is then the same
                // whichever order the stream's workers finished in. Evictions already dropped by
                // `GpuWorld::apply_events` hold neither a record nor a pending entry and skip
                // sorting/dropping completely.
                gone.clear();
                for e in &pulled.entries {
                    match e.state {
                        ChunkState::Gone => {
                            if !self.feed.outside_resident.is_empty() {
                                self.feed.outside_resident.remove(&e.chunk);
                            }
                            if self.recs.mirrored.contains_key(&e.chunk)
                                || self.window.pending.contains(e.chunk)
                            {
                                gone.push(e.chunk);
                            }
                        }
                        _ => {
                            if self.take_change_quiet(e.chunk, e.state, e.bricks) {
                                noted.push(e.chunk);
                            }
                        }
                    }
                }
                if !gone.is_empty() {
                    if !noted.is_empty() {
                        self.note_changes(&noted);
                        noted.clear();
                    }
                    gone.sort_unstable();
                    for &c in &gone {
                        self.drop_chunk(c);
                    }
                }
                more = pulled.more;
                if !drain {
                    break;
                }
            }
            if !noted.is_empty() {
                self.note_changes(&noted);
                noted.clear();
            }
            pulled.entries.clear();
            gone.clear();
            self.feed.pulled = pulled;
            self.feed.gone = gone;
            self.feed.noted = noted;
            st.unread_changes = if more {
                world.unread(&self.feed.cursor) as u64
            } else {
                0
            };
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
            if self.feed.held.take_restart_owed() {
                let held = self
                    .recs
                    .mirrored
                    .keys()
                    .copied()
                    .chain(self.window.pending.iter());
                self.feed
                    .held
                    .start(held.collect::<Vec<_>>(), self.window.focus);
            }
        }
    }

    /// One pulled `Full` or `Lod` entry: queued when inside the window (returning `true` when it
    /// newly entered `pending` so `pull_changes` batches `note_changes`), or tracked in
    /// `outside_resident` when outside so a later window move finds it in O(resident outside)
    /// instead of scanning `W^3` window slabs (ADR-0143).
    fn take_change_quiet(&mut self, c: ChunkCoord, state: ChunkState, bricks: Changed) -> bool {
        match state {
            ChunkState::Gone => false,
            ChunkState::Full | ChunkState::Lod if self.in_window(c) => {
                if !self.feed.outside_resident.is_empty() {
                    self.feed.outside_resident.remove(&c);
                }
                self.forget_size(c);
                let mask = match bricks {
                    Changed::Union(u) => u,
                    Changed::WholeChunk => WHOLE,
                };
                self.enqueue_bricks_quiet(c, mask)
            }
            ChunkState::Full | ChunkState::Lod => {
                self.feed.outside_resident.insert(c);
                false
            }
        }
    }

    /// Intersects `outside_resident` with the new window `new` after a window move (ADR-0143):
    /// O(1) no-op when `outside_resident` is empty (the common case when the mirror window
    /// encloses streamed residency). Any still-queued `entering` coordinates that moved back
    /// outside `new` return to `outside_resident` if still resident in `world`.
    pub(super) fn collect_entering(&mut self, world: &World, new: ChunkExtent) {
        if !self.feed.entering.is_empty() {
            let mut kept = Vec::new();
            for c in self.feed.entering.drain(..) {
                if new.contains(c) {
                    kept.push(c);
                } else if world.store().contains(c) || world.lod(c).is_some() {
                    self.feed.outside_resident.insert(c);
                }
            }
            self.feed.entering = kept;
            self.feed.entering_sorted = None;
        }
        if self.feed.outside_resident.is_empty() {
            return;
        }
        let mut entered = Vec::new();
        self.feed.outside_resident.retain(|&c| {
            if new.contains(c) {
                entered.push(c);
                false
            } else {
                true
            }
        });
        if !entered.is_empty() {
            self.feed.entering.extend(entered);
            self.feed.entering_sorted = None;
        }
    }

    /// Looks up at most `n` entering chunks, nearest the focus first, and queues each the
    /// world holds that the mirror neither holds nor queues.
    fn enter(&mut self, world: &World, n: usize, st: &mut SyncStats) {
        if self.feed.entering.is_empty() {
            return;
        }
        let f = self.window.focus;
        if self.feed.entering_sorted != Some(f) {
            let mut list = std::mem::take(&mut self.feed.entering);
            list.retain(|&c| self.in_window(c));
            list.sort_unstable_by_key(|c| std::cmp::Reverse((c.distance2(f), c.0)));
            list.dedup();
            self.feed.entering = list;
            self.feed.entering_sorted = Some(f);
        }
        for _ in 0..n {
            let Some(c) = self.feed.entering.pop() else {
                break;
            };
            st.entering_looked_up += 1;
            if !self.in_window(c)
                || self.recs.mirrored.contains_key(&c)
                || self.window.pending.contains(c)
            {
                continue;
            }
            if world.store().contains(c) || world.lod(c).is_some() {
                self.enqueue(c);
            }
        }
    }

    /// Takes the slot images among `events`' prepared results, holding each until its chunk's
    /// upload, then drops the chunks `events` evicted, with their images, at once, and takes
    /// the far field's clip chunks (`GpuWorld::set_far`): the workers' meshes, the loads and
    /// patches queued, the evictions freed. The chunks `events`
    /// loaded and demoted reach the mirror through the world's change feed at the next `sync`,
    /// and so do the evictions of a caller that passes no events: their `Gone` entries drop
    /// what is still held, and nothing once it was dropped here.
    pub fn apply_events(&mut self, events: &StreamEvents) {
        self.take_images(&events.prepared);
        for &c in &events.evicted {
            if !self.feed.outside_resident.is_empty() {
                self.feed.outside_resident.remove(&c);
            }
            self.drop_chunk(c);
        }
        self.take_clip_events(events);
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
        self.liquid_near.remove(&coord);
        self.drop_lights(coord);
        self.free_record(rec);
        if self.in_window(coord) {
            let i = crate::debug::table_index(self, coord);
            let t = self.window.table[i as usize];
            if t != ABSENT && t & RECORD_MASK == rec {
                self.window.table[i as usize] = ABSENT;
                self.window.table_changed.push(i);
                if let Some(far) = self.far.as_mut() {
                    far.restore_check
                        .insert(svet_world::lod::ClipCoord::new(1, coord.0.map(|v| v >> 1)));
                }
            }
        }
    }

    /// Frees record `rec`'s slots to their pages' free bitsets (releasing any emptied page in
    /// O(1) bitset work) and returns the record to the free list with its words zeroed.
    pub(super) fn free_record(&mut self, rec: u32) {
        let base = rec as usize * RECORD_WORDS;
        for i in base + ENTRY_WORD..base + RECORD_WORDS {
            let e = self.recs.entries[i];
            if e & FULL_BIT == 0 {
                continue;
            }
            self.pool.free_slot(e & UNIT_MASK);
        }
        self.recs.entries[base..base + RECORD_WORDS].fill(0);
        self.recs.free.push(rec);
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

    /// Back-to-back `removals_lost` signals while a sliced `HeldCheck` is mid-pass do not
    /// discard the in-progress slice; once the active slice finishes, `take_restart_owed`
    /// triggers one follow-up pass that drops removals made during the first pass.
    #[test]
    fn repeated_lost_removals_coalesce_without_resetting_active_slice() {
        let focus = ChunkCoord([0; 3]);
        let initial: Vec<ChunkCoord> = (0..20).map(|x| ChunkCoord([x, 0, 0])).collect();
        let mut live: HashSet<ChunkCoord> = initial.iter().copied().collect();
        let mut held = live.clone();

        let mut check = HeldCheck::default();
        live.remove(&ChunkCoord([19, 0, 0]));
        check.note_lost(held.iter().copied(), focus);
        assert_eq!(check.left(), 20);

        // Step 1 visits the 5 farthest (`15..=19`), dropping `19`.
        for c in check.step(5, |c| live.contains(&c)) {
            held.remove(&c);
        }
        assert_eq!(check.left(), 15);
        assert!(!held.contains(&ChunkCoord([19, 0, 0])));

        // Another removal (`18`, already visited in pass 1!) is lost while pass 1 is mid-flight.
        live.remove(&ChunkCoord([18, 0, 0]));
        check.note_lost(std::iter::empty(), focus);
        assert_eq!(check.left(), 15, "active slice must not restart mid-pass");

        while check.left() > 0 {
            for c in check.step(5, |c| live.contains(&c)) {
                held.remove(&c);
            }
        }
        assert!(check.take_restart_owed(), "one follow-up pass is owed");
        check.start(held.iter().copied(), focus);
        while check.left() > 0 {
            for c in check.step(5, |c| live.contains(&c)) {
                held.remove(&c);
            }
        }
        assert!(!check.take_restart_owed());
        assert_eq!(held, live);
    }
}
