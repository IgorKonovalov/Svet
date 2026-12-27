//! The pool's allocator (bins, pages and their live counts), the records it hands out, and
//! the fit a sync's selection replays before anything is written.

use super::*;

/// Per-page free-slot bitset: 64 words x 64 bits = 4,096 slots (matches `PAGE_UNITS`), with a
/// 64-bit word summary for O(1) lowest-free-slot lookup and O(1) free/release.
#[derive(Clone, Debug)]
pub(super) struct PageFree {
    /// Bit `w` is set iff `words[w] != 0`.
    non_empty: u64,
    /// Bit `b` of `words[w]` is set iff slot `64 * w + b` is free.
    words: [u64; 64],
    /// Highest slot index ever handed out on this page + 1 (for `debug::free_slots`).
    hwm: u16,
}

impl PageFree {
    fn empty() -> Self {
        Self {
            non_empty: 0,
            words: [0; 64],
            hwm: 0,
        }
    }

    /// Marks slots `0..slots` free and resets the high-water mark.
    fn init_full(&mut self, slots: u32) {
        debug_assert!((1..=PAGE_UNITS).contains(&slots));
        let full_words = (slots / 64) as usize;
        let rem = slots % 64;
        self.words[..full_words].fill(u64::MAX);
        if full_words < 64 {
            self.words[full_words] = if rem > 0 { (1u64 << rem) - 1 } else { 0 };
            if full_words + 1 < 64 {
                self.words[full_words + 1..].fill(0);
            }
        }
        let active = full_words + usize::from(rem > 0);
        self.non_empty = if active == 64 {
            u64::MAX
        } else {
            (1u64 << active) - 1
        };
        self.hwm = 0;
    }

    /// Pops the lowest free slot index on this page in O(1).
    fn alloc_lowest(&mut self) -> Option<u32> {
        if self.non_empty == 0 {
            return None;
        }
        let w = self.non_empty.trailing_zeros() as usize;
        let b = self.words[w].trailing_zeros();
        self.words[w] &= !(1u64 << b);
        if self.words[w] == 0 {
            self.non_empty &= !(1u64 << w);
        }
        let slot = (w as u32) * 64 + b;
        self.hwm = self.hwm.max(slot as u16 + 1);
        Some(slot)
    }

    /// Pops up to `max_count` contiguous free slots starting at the lowest free slot on this
    /// page in O(1), returning `(first_slot, taken_count)` (at least 1 when non-empty).
    fn alloc_run(&mut self, max_count: u32) -> Option<(u32, u32)> {
        debug_assert!(max_count > 0);
        if self.non_empty == 0 {
            return None;
        }
        let w = self.non_empty.trailing_zeros() as usize;
        let word = self.words[w];
        let b = word.trailing_zeros();
        let shifted = word >> b;
        let avail_run = (!shifted).trailing_zeros();
        let run = avail_run.min(max_count);
        let mask = if run == 64 {
            u64::MAX
        } else {
            ((1u64 << run) - 1) << b
        };
        self.words[w] &= !mask;
        if self.words[w] == 0 {
            self.non_empty &= !(1u64 << w);
        }
        let first = (w as u32) * 64 + b;
        self.hwm = self.hwm.max((first + run) as u16);
        Some((first, run))
    }

    /// Marks `slot` free in O(1).
    fn free_slot(&mut self, slot: u32) {
        let w = (slot / 64) as usize;
        let b = slot % 64;
        debug_assert_eq!(self.words[w] & (1u64 << b), 0, "double free of slot {slot}");
        self.words[w] |= 1u64 << b;
        self.non_empty |= 1u64 << w;
    }

    fn is_full(&self) -> bool {
        self.non_empty == 0
    }

    fn clear(&mut self) {
        self.non_empty = 0;
        self.hwm = 0;
    }

    /// Appends the unit addresses of every freed slot (`slot < hwm`) on `page` for bin size
    /// `bin_units`, in ascending order.
    fn collect_freed(&self, page: u32, bin_units: u32, out: &mut Vec<u32>) {
        let limit = u32::from(self.hwm);
        if limit == 0 || self.non_empty == 0 {
            return;
        }
        let page_base = page * PAGE_UNITS;
        let mut active = self.non_empty;
        while active != 0 {
            let w = active.trailing_zeros() as usize;
            active &= active - 1;
            let base = (w as u32) * 64;
            if base >= limit {
                break;
            }
            let mut bits = self.words[w];
            if base + 64 > limit {
                bits &= (1u64 << (limit - base)) - 1;
            }
            while bits != 0 {
                let b = bits.trailing_zeros();
                bits &= bits - 1;
                out.push(page_base + (base + b) * bin_units);
            }
        }
    }
}

/// Hierarchical 3-level `u64` bitset of page indices (`l0` -> `l1` -> `l2`), covering up to
/// `64^3 = 262,144` pages (64 GiB) with O(1) insert, remove, lowest-page lookup and pop, and
/// ascending set-bit iteration (ADR-0143).
#[derive(Clone, Debug, Default)]
pub(super) struct PageBitset {
    /// Bit `g` is set iff `l1[g] != 0`.
    l0: u64,
    /// Bit `o` of `l1[g]` is set iff `l2[g * 64 + o] != 0`.
    l1: Vec<u64>,
    /// Bit `b` of `l2[w]` is set iff page `w * 64 + b` is present.
    l2: Vec<u64>,
    len: usize,
}

impl PageBitset {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Inserts `page`; returns true if it was newly added.
    pub(super) fn insert(&mut self, page: u32) -> bool {
        let w = (page / 64) as usize;
        let b = page % 64;
        let g = w / 64;
        let o = w % 64;
        debug_assert!(g < 64, "page index {page} exceeds 3-level u64 bitset");
        if w >= self.l2.len() {
            self.l2.resize(w + 1, 0);
        }
        if g >= self.l1.len() {
            self.l1.resize(g + 1, 0);
        }
        let bit = 1u64 << b;
        if self.l2[w] & bit != 0 {
            return false;
        }
        self.l2[w] |= bit;
        self.l1[g] |= 1u64 << o;
        self.l0 |= 1u64 << g;
        self.len += 1;
        true
    }

    /// Removes `page`; returns true if it was present.
    pub(super) fn remove(&mut self, page: u32) -> bool {
        let w = (page / 64) as usize;
        let b = page % 64;
        if w >= self.l2.len() {
            return false;
        }
        let bit = 1u64 << b;
        if self.l2[w] & bit == 0 {
            return false;
        }
        self.l2[w] &= !bit;
        if self.l2[w] == 0 {
            let g = w / 64;
            let o = w % 64;
            self.l1[g] &= !(1u64 << o);
            if self.l1[g] == 0 {
                self.l0 &= !(1u64 << g);
            }
        }
        self.len -= 1;
        true
    }

    /// The lowest set page index in O(1), or `None` when empty.
    pub(super) fn first(&self) -> Option<u32> {
        if self.l0 == 0 {
            return None;
        }
        let g = self.l0.trailing_zeros() as usize;
        let o = self.l1[g].trailing_zeros() as usize;
        let w = g * 64 + o;
        let b = self.l2[w].trailing_zeros();
        Some((w as u32) * 64 + b)
    }

    /// Removes and returns the lowest set page index in O(1).
    pub(super) fn pop_first(&mut self) -> Option<u32> {
        if self.l0 == 0 {
            return None;
        }
        let g = self.l0.trailing_zeros() as usize;
        let o = self.l1[g].trailing_zeros() as usize;
        let w = g * 64 + o;
        let b = self.l2[w].trailing_zeros();
        self.l2[w] &= !(1u64 << b);
        if self.l2[w] == 0 {
            self.l1[g] &= !(1u64 << o);
            if self.l1[g] == 0 {
                self.l0 &= !(1u64 << g);
            }
        }
        self.len -= 1;
        Some((w as u32) * 64 + b)
    }

    #[cfg(test)]
    pub(super) fn contains(&self, page: u32) -> bool {
        let w = (page / 64) as usize;
        let b = page % 64;
        self.l2.get(w).is_some_and(|&word| word & (1u64 << b) != 0)
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Every set page index, ascending, visiting only non-zero words.
    pub(super) fn iter(&self) -> PageBitsetIter<'_> {
        PageBitsetIter {
            set: self,
            l0: self.l0,
            g: 0,
            l1: 0,
            w: 0,
            l2: 0,
        }
    }
}

/// Ascending iterator over set pages of a [`PageBitset`].
pub(super) struct PageBitsetIter<'a> {
    set: &'a PageBitset,
    l0: u64,
    g: usize,
    l1: u64,
    w: usize,
    l2: u64,
}

impl Iterator for PageBitsetIter<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        while self.l2 == 0 {
            while self.l1 == 0 {
                if self.l0 == 0 {
                    return None;
                }
                self.g = self.l0.trailing_zeros() as usize;
                self.l0 &= self.l0 - 1;
                self.l1 = self.set.l1[self.g];
            }
            let o = self.l1.trailing_zeros() as usize;
            self.l1 &= self.l1 - 1;
            self.w = self.g * 64 + o;
            self.l2 = self.set.l2[self.w];
        }
        let b = self.l2.trailing_zeros();
        self.l2 &= self.l2 - 1;
        Some((self.w as u32) * 64 + b)
    }
}

/// The pool's pages and the allocator of each bin.
pub(super) struct PoolAlloc {
    /// The device's layout and the reservation: `reserved_units` and `reserved_records`.
    pub(super) layout: ShardLayout,
    /// The allocator of each bin.
    pub(super) bins: [BinAlloc; BIN_COUNT],
    /// The bin of every page handed out, `None` while it is free, its live slots, and its
    /// per-page free-slot bitset.
    pub(super) page_bin: Vec<Option<u8>>,
    pub(super) page_live: Vec<u16>,
    pub(super) page_free: Vec<PageFree>,
    /// Pages handed out whose live slots fell to zero, taken lowest first by any bin.
    pub(super) free_pages: PageBitset,
    /// The next page never handed out: the pool's high-water mark in pages.
    pub(super) next_page: u32,
    /// Reusable [`Fit`] scratch state kept across syncs to avoid per-chunk `HashMap` churn.
    pub(super) fit: Fit,
    /// Reusable `(first_unit, run_slots)` scratch buffer for [`PoolAlloc::alloc_runs`].
    pub(super) batch_runs: Vec<(u32, u32)>,
}

impl PoolAlloc {
    pub(super) fn new(layout: ShardLayout) -> Self {
        Self {
            layout,
            bins: Default::default(),
            page_bin: Vec::new(),
            page_live: Vec::new(),
            page_free: Vec::new(),
            free_pages: PageBitset::new(),
            next_page: 0,
            fit: Fit::default(),
            batch_runs: Vec::new(),
        }
    }
}

/// The chunk records: each mirrored chunk's, the CPU copy of their entries, and the free ones.
pub(super) struct Records {
    pub(super) mirrored: HashMap<ChunkCoord, Mirrored>,
    /// CPU copy of every reserved record's entries, `reserved_records * RECORD_WORDS`, zeroed
    /// at creation (untouched pages cost no RAM until a record is written).
    pub(super) entries: Vec<u32>,
    pub(super) free: Vec<u32>,
    pub(super) next: u32,
}

impl Records {
    pub(super) fn new(reserved: u32) -> Self {
        Self {
            mirrored: HashMap::new(),
            entries: vec![0; reserved as usize * RECORD_WORDS],
            free: Vec::new(),
            next: 0,
        }
    }

    /// Sets the brick bits of the record at word `base` from its entries; true when they are
    /// all clear.
    pub(super) fn write_bits(&mut self, base: usize) -> bool {
        let (bits, rest) = self.entries[base..base + RECORD_WORDS].split_at_mut(ENTRY_WORD);
        for (w, entries) in bits.iter_mut().zip(rest.chunks_exact(32)) {
            *w = entries
                .iter()
                .enumerate()
                .fold(0, |acc, (j, &e)| acc | u32::from(e != 0) << j);
        }
        bits.iter().all(|&w| w == 0)
    }
}

/// The slot allocator of one bin: owned pages and the bitset of non-full pages.
#[derive(Debug, Default)]
pub(super) struct BinAlloc {
    /// Slots of this bin holding a brick.
    pub(super) live: u32,
    /// Pages currently owned by this bin (full and non-full).
    pub(super) pages: u32,
    /// Owned pages of this bin with at least one free slot, allocated lowest page first.
    pub(super) non_full: PageBitset,
}

impl BinAlloc {
    /// Slots this bin can hand out without a new page, in O(1).
    pub(super) fn available(&self, k: usize) -> u64 {
        u64::from(self.pages) * u64::from(slots_per_page(k)) - u64::from(self.live)
    }
}

/// One bin's occupancy ([`GpuWorld::bin_stats`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BinStats {
    /// Units per slot.
    pub units: u32,
    /// Slots holding a brick.
    pub live: u32,
    /// Slots handed out to no brick: the free list and the rest of the cursor's page.
    pub spare: u64,
    /// Pages of this bin.
    pub pages: u32,
}

/// What the mirror keeps for a mirrored chunk besides its record entries.
pub(super) struct Mirrored {
    pub(super) record: u32,
    /// A LOD record, from the chunk's mips.
    pub(super) lod: bool,
    /// Whether a brick uploaded into this record has held a material with emission: its
    /// bricks are then scanned for light samples whenever they or a neighbour change.
    pub(super) emits: bool,
}

/// The pool and records as a sync's selection leaves them, replayed chunk by chunk in the
/// order `upload` places them. A chunk changing tier first frees its old record's slots:
/// credited to their bin's spare slots, or, for a page those frees empty, as a free page less
/// the page's spare slots. Then its new slots take spare slots of their bin, then free pages,
/// then pages never handed out. No free is credited before the chunk that makes it. Once a
/// bin has taken spare slots (its free list or cursor), a later free of that bin is credited
/// as a slot, never as an emptied page: the allocator hands just-freed slots back first, so an
/// earlier allocation may sit on the page. A brick that moves bins inside a record frees its
/// old slot after taking its new one; that free is never credited.
#[derive(Default)]
pub(super) struct Fit {
    /// Spare slots of each bin.
    pub(super) avail: [u64; BIN_COUNT],
    pub(super) free_pages: u64,
    /// Pages past the pages handed out.
    pub(super) fresh: u64,
    pub(super) records: u64,
    /// Slots the placed chunks free, per page.
    pub(super) freed: HashMap<u32, u32>,
    /// Reusable per-call scratch map for `frees` in [`Fit::place_in`].
    local: HashMap<u32, u32>,
    /// Whether each bin has taken spare slots.
    pub(super) took: [bool; BIN_COUNT],
}

impl Fit {
    #[cfg(test)]
    pub(super) fn from_parts(pool: &PoolAlloc, recs: &Records) -> Self {
        let mut fit = Self::default();
        fit.reset(pool, recs);
        fit
    }

    /// Resets the fit state to match `pool` and `recs`, retaining `freed`/`local` capacities.
    pub(super) fn reset(&mut self, pool: &PoolAlloc, recs: &Records) {
        self.avail = std::array::from_fn(|k| pool.bins[k].available(k));
        self.free_pages = pool.free_pages.len() as u64;
        self.fresh = 0;
        self.records = recs.mirrored.len() as u64;
        self.freed.clear();
        self.local.clear();
        self.took = [false; BIN_COUNT];
    }

    /// Fast single-chunk fit check when `frees` is `None` (no tier-change frees): checks
    /// record capacity and per-bin pages directly without resetting `freed`/`local` maps.
    pub(super) fn check_new_only(
        pool: &PoolAlloc,
        recs: &Records,
        new: [u64; BIN_COUNT],
        new_record: bool,
    ) -> Result<(), GpuWorldError> {
        let reserved = u64::from(pool.layout.reserved_records);
        let records = recs.mirrored.len() as u64;
        if new_record && records + 1 > reserved {
            return Err(GpuWorldError::RecordsTooLarge {
                needed: (records + 1) * RECORD_BYTES,
                limit: reserved * RECORD_BYTES,
            });
        }
        let mut free_pages = pool.free_pages.len() as u64;
        let mut fresh = 0u64;
        for (k, &n) in new.iter().enumerate() {
            if n == 0 {
                continue;
            }
            let avail = pool.bins[k].available(k);
            if n <= avail {
                continue;
            }
            let rest = n - avail;
            let per = u64::from(slots_per_page(k));
            let pages = rest.div_ceil(per);
            let take_free = pages.min(free_pages);
            free_pages -= take_free;
            fresh += pages - take_free;
        }
        let need = u64::from(pool.next_page) + fresh;
        let limit = u64::from(pool.layout.reserved_pages());
        if need > limit {
            return Err(GpuWorldError::PoolTooLarge {
                needed: need * PAGE_BYTES,
                limit: limit * PAGE_BYTES,
            });
        }
        Ok(())
    }

    /// Places one chunk: `frees` (the record of a tier change's old record), `new` slots of
    /// each bin, and a new record when `new_record`. Changes nothing when the chunk does not
    /// fit, and returns what it would have needed.
    pub(super) fn place(
        &mut self,
        gw: &GpuWorld,
        frees: Option<u32>,
        new: [u64; BIN_COUNT],
        new_record: bool,
    ) -> Result<(), GpuWorldError> {
        self.place_in(&gw.pool, &gw.recs, frees, new, new_record)
    }

    pub(super) fn place_in(
        &mut self,
        pool: &PoolAlloc,
        recs: &Records,
        frees: Option<u32>,
        new: [u64; BIN_COUNT],
        new_record: bool,
    ) -> Result<(), GpuWorldError> {
        let reserved = u64::from(pool.layout.reserved_records);
        if new_record && self.records + 1 > reserved {
            return Err(GpuWorldError::RecordsTooLarge {
                needed: (self.records + 1) * RECORD_BYTES,
                limit: reserved * RECORD_BYTES,
            });
        }
        let (mut avail, mut free_pages, mut fresh) = (self.avail, self.free_pages, self.fresh);
        let mut took = self.took;
        if let Some(rec) = frees {
            self.local.clear();
            let base = rec as usize * RECORD_WORDS;
            for &e in &recs.entries[base + ENTRY_WORD..base + RECORD_WORDS] {
                if e & FULL_BIT == 0 {
                    continue;
                }
                let p = (e & UNIT_MASK) / PAGE_UNITS;
                let k = pool.page_bin[p as usize].expect("a live slot's page has a bin") as usize;
                let f = self.local.entry(p).or_insert(0);
                *f += 1;
                let total = *f + self.freed.get(&p).copied().unwrap_or(0);
                if !self.took[k] && u32::from(pool.page_live[p as usize]) == total {
                    // The page empties: its spare slots, and the ones credited from it so
                    // far, leave the bin; the page becomes free for any bin.
                    let credited = total - 1;
                    avail[k] =
                        avail[k].saturating_sub(pool.spare_in_page(k, p) + u64::from(credited));
                    free_pages += 1;
                } else {
                    avail[k] += 1;
                }
            }
        }
        for (k, &n) in new.iter().enumerate() {
            let take = n.min(avail[k]);
            avail[k] -= take;
            took[k] |= take > 0;
            let mut rest = n - take;
            let per = u64::from(slots_per_page(k));
            while rest > 0 {
                if free_pages > 0 {
                    free_pages -= 1;
                } else {
                    fresh += 1;
                }
                let used = rest.min(per);
                avail[k] += per - used;
                rest -= used;
            }
        }
        let need = u64::from(pool.next_page) + fresh;
        let limit = u64::from(pool.layout.reserved_pages());
        if need > limit {
            return Err(GpuWorldError::PoolTooLarge {
                needed: need * PAGE_BYTES,
                limit: limit * PAGE_BYTES,
            });
        }
        (self.avail, self.free_pages, self.fresh, self.took) = (avail, free_pages, fresh, took);
        if frees.is_some() {
            for (p, n) in self.local.drain() {
                *self.freed.entry(p).or_insert(0) += n;
            }
        }
        self.records += u64::from(new_record);
        Ok(())
    }
}

impl PoolAlloc {
    /// Spare slots of bin `k` in page `p`, in O(1).
    pub(super) fn spare_in_page(&self, k: usize, p: u32) -> u64 {
        debug_assert_eq!(self.page_bin[p as usize], Some(k as u8));
        u64::from(slots_per_page(k) - u32::from(self.page_live[p as usize]))
    }

    /// Returns the slot at unit `u` to its page's free bitset, or releases its page when it held
    /// the page's last live slot.
    pub(super) fn free_slot(&mut self, u: u32) {
        let p = u / PAGE_UNITS;
        let k = self.page_bin[p as usize].expect("a live slot's page has a bin") as usize;
        if self.unlive(u) {
            self.release_page(p);
            return;
        }
        let offset = u % PAGE_UNITS;
        debug_assert_eq!(offset % BINS[k], 0);
        let slot = offset / BINS[k];
        let pf = &mut self.page_free[p as usize];
        let was_full = pf.is_full();
        pf.free_slot(slot);
        if was_full {
            self.bins[k].non_full.insert(p);
        }
    }

    /// Takes the slot at unit `u` off its page's and its bin's live counts; true when the page
    /// holds no live slot after it.
    pub(super) fn unlive(&mut self, u: u32) -> bool {
        let p = (u / PAGE_UNITS) as usize;
        let k = self.page_bin[p].expect("a live slot's page has a bin") as usize;
        self.page_live[p] -= 1;
        self.bins[k].live -= 1;
        self.page_live[p] == 0
    }

    /// Frees page `p`, which holds no live slot, in O(1) bitset work.
    pub(super) fn release_page(&mut self, p: u32) {
        let k = self.page_bin[p as usize]
            .take()
            .expect("a page released once") as usize;
        debug_assert_eq!(self.page_live[p as usize], 0);
        self.bins[k].pages -= 1;
        self.bins[k].non_full.remove(p);
        self.page_free[p as usize].clear();
        self.free_pages.insert(p);
    }

    /// Claims a page for bin `k`: the lowest free page, of any former bin, else the next page
    /// never handed out, failing with `PoolTooLarge` when that one lies past the reservation.
    pub(super) fn take_page(&mut self, k: usize) -> Result<u32, GpuWorldError> {
        let page = match self.free_pages.pop_first() {
            Some(page) => page,
            None => {
                let limit = self.layout.reserved_pages();
                if self.next_page + 1 > limit {
                    return Err(GpuWorldError::PoolTooLarge {
                        needed: u64::from(self.next_page + 1) * PAGE_BYTES,
                        limit: u64::from(limit) * PAGE_BYTES,
                    });
                }
                self.page_bin.push(None);
                self.page_live.push(0);
                self.page_free.push(PageFree::empty());
                self.next_page += 1;
                self.next_page - 1
            }
        };
        self.page_bin[page as usize] = Some(k as u8);
        self.page_live[page as usize] = 0;
        self.page_free[page as usize].init_full(slots_per_page(k));
        self.bins[k].pages += 1;
        self.bins[k].non_full.insert(page);
        Ok(page)
    }

    /// One slot of bin `k`, lowest non-full page and lowest free slot first.
    pub(super) fn alloc(&mut self, k: usize) -> Result<u32, GpuWorldError> {
        let page = match self.bins[k].non_full.first() {
            Some(p) => p,
            None => self.take_page(k)?,
        };
        let pf = &mut self.page_free[page as usize];
        let slot = pf.alloc_lowest().expect("non_full page has a free slot");
        if pf.is_full() {
            self.bins[k].non_full.remove(page);
        }
        self.page_live[page as usize] += 1;
        self.bins[k].live += 1;
        Ok(page * PAGE_UNITS + slot * BINS[k])
    }

    /// Allocates `count` slots of bin `k` as coalesced contiguous `(first_unit, run_slots)` runs
    /// into `runs` (cleared first), lowest non-full page and lowest free slot first (ADR-0143).
    /// Expanding each run `(u0, n)` to `[u0, u0 + BINS[k], ..., u0 + (n - 1) * BINS[k]]` yields
    /// the exact sequence of `count` calls to [`PoolAlloc::alloc`].
    pub(super) fn alloc_runs(
        &mut self,
        k: usize,
        count: usize,
        runs: &mut Vec<(u32, u32)>,
    ) -> Result<(), GpuWorldError> {
        runs.clear();
        if count == 0 {
            return Ok(());
        }
        let bin_units = BINS[k];
        let mut rem = count as u32;
        while rem > 0 {
            let page = match self.bins[k].non_full.first() {
                Some(p) => p,
                None => self.take_page(k)?,
            };
            let page_base = page * PAGE_UNITS;
            let pf = &mut self.page_free[page as usize];
            let mut page_taken = 0u32;
            while rem > 0 {
                let Some((first_slot, run)) = pf.alloc_run(rem) else {
                    break;
                };
                let first_unit = page_base + first_slot * bin_units;
                if let Some((prev_u, prev_n)) = runs.last_mut()
                    && *prev_u + *prev_n * bin_units == first_unit
                {
                    *prev_n += run;
                } else {
                    runs.push((first_unit, run));
                }
                page_taken += run;
                rem -= run;
            }
            if pf.is_full() {
                self.bins[k].non_full.remove(page);
            }
            self.page_live[page as usize] += page_taken as u16;
            self.bins[k].live += page_taken;
        }
        Ok(())
    }

    /// Allocates `count` slots of bin `k` into `out` (cleared first), lowest non-full page and
    /// lowest free slot first, extracting contiguous slot runs per `u64` bitset word (ADR-0143).
    /// Produces the exact sequence of `count` calls to [`PoolAlloc::alloc`].
    #[cfg(test)]
    pub(super) fn alloc_batch(
        &mut self,
        k: usize,
        count: usize,
        out: &mut Vec<u32>,
    ) -> Result<(), GpuWorldError> {
        let mut runs = Vec::new();
        self.alloc_runs(k, count, &mut runs)?;
        out.clear();
        out.reserve(count);
        let bin_units = BINS[k];
        for (first_unit, run) in runs {
            let mut u = first_unit;
            for _ in 0..run {
                out.push(u);
                u += bin_units;
            }
        }
        Ok(())
    }

    /// Freed slots (`slot < hwm`) of bin `k`, ascending by unit (`debug::free_slots`).
    pub(super) fn free_slots(&self, k: usize) -> Vec<u32> {
        let mut out = Vec::new();
        let b = BINS[k];
        for p in self.bins[k].non_full.iter() {
            self.page_free[p as usize].collect_freed(p, b, &mut out);
        }
        out
    }

    /// The bin of the page holding unit `u`, `None` for a free or never-issued page.
    pub(super) fn bin_of_unit(&self, u: u32) -> Option<usize> {
        self.page_bin
            .get((u / PAGE_UNITS) as usize)
            .copied()
            .flatten()
            .map(usize::from)
    }
}

impl Records {
    /// A free record, or the next never-used one of the reservation. `limit` is the
    /// reservation's records; `sync` checks it before uploading, so the error here is a backstop.
    pub(super) fn alloc(&mut self, limit: u32) -> Result<u32, GpuWorldError> {
        if let Some(r) = self.free.pop() {
            return Ok(r);
        }
        if self.next >= limit {
            return Err(GpuWorldError::RecordsTooLarge {
                needed: (u64::from(self.next) + 1) * RECORD_BYTES,
                limit: u64::from(limit) * RECORD_BYTES,
            });
        }
        self.next += 1;
        Ok(self.next - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_layout(pages: u32, records: u32) -> ShardLayout {
        ShardLayout {
            units_per_shard: pages.max(1) * PAGE_UNITS,
            record_capacity: records,
            reserved_units: pages * PAGE_UNITS,
            reserved_records: records,
        }
    }

    /// `PageFree` handles every bin's slot capacity and the 4,096-slot maximum (1-unit bin),
    /// allocating strictly lowest slot first and tracking fullness accurately.
    #[test]
    fn page_free_covers_all_capacities_up_to_4096() {
        let mut caps: Vec<u32> = (0..BIN_COUNT).map(slots_per_page).collect();
        caps.push(PAGE_UNITS);
        for cap in caps {
            let mut pf = PageFree::empty();
            pf.init_full(cap);
            assert!(!pf.is_full());
            for expected in 0..cap {
                assert_eq!(pf.alloc_lowest(), Some(expected), "cap={cap}");
            }
            assert!(pf.is_full(), "cap={cap}");
            assert_eq!(pf.alloc_lowest(), None, "cap={cap}");

            // Free out-of-order holes and assert lowest-first reuse.
            let holes = [cap - 1, cap / 2, 0];
            for &h in &holes {
                pf.free_slot(h);
            }
            assert!(!pf.is_full());
            let mut sorted = holes;
            sorted.sort_unstable();
            for h in sorted {
                assert_eq!(pf.alloc_lowest(), Some(h));
            }
            assert!(pf.is_full());
        }
    }

    /// `spare_in_page`, `alloc`, `free_slot` and `release_page` keep exact O(1) counts and
    /// release emptied pages to `free_pages` for reuse by any bin.
    #[test]
    fn spare_in_page_alloc_free_and_release_page_invariants() {
        let mut pool = PoolAlloc::new(test_layout(8, 32));
        let k2 = bin_of(2);
        let k3 = bin_of(3);
        let cap2 = slots_per_page(k2);
        let cap3 = slots_per_page(k3);

        // Fill page 0 completely with bin 2 and spill 5 slots onto page 1.
        let mut p0 = Vec::new();
        for i in 0..cap2 {
            let u = pool.alloc(k2).unwrap();
            assert_eq!(u, i * BINS[k2]);
            p0.push(u);
        }
        assert_eq!(pool.spare_in_page(k2, 0), 0);
        assert!(!pool.bins[k2].non_full.contains(0));
        assert_eq!(pool.bins[k2].available(k2), 0);

        let mut p1 = Vec::new();
        for i in 0..5u32 {
            let u = pool.alloc(k2).unwrap();
            assert_eq!(u, PAGE_UNITS + i * BINS[k2]);
            p1.push(u);
        }
        assert_eq!(pool.spare_in_page(k2, 1), u64::from(cap2 - 5));
        assert_eq!(pool.bins[k2].available(k2), u64::from(cap2 - 5));
        assert_eq!(pool.bins[k2].pages, 2);

        // Freeing every slot of page 0 releases page 0 to `free_pages` in O(1) bitset work.
        for &u in &p0 {
            pool.free_slot(u);
        }
        assert_eq!(pool.page_bin[0], None);
        assert_eq!(pool.page_live[0], 0);
        assert!(pool.free_pages.contains(0));
        assert_eq!(pool.bins[k2].pages, 1);
        assert_eq!(pool.bins[k2].available(k2), u64::from(cap2 - 5));

        // Another bin claims the released lowest page (page 0) first.
        let u3 = pool.alloc(k3).unwrap();
        assert_eq!(u3, 0);
        assert_eq!(pool.page_bin[0], Some(k3 as u8));
        assert_eq!(pool.spare_in_page(k3, 0), u64::from(cap3 - 1));
        assert!(pool.free_pages.is_empty());

        // Freeing the remaining slots of page 1 releases page 1 too.
        for &u in &p1 {
            pool.free_slot(u);
        }
        assert_eq!(pool.bins[k2].pages, 0);
        assert_eq!(pool.bins[k2].live, 0);
        assert_eq!(pool.bins[k2].available(k2), 0);
        assert!(pool.free_pages.contains(1));
    }

    /// Freshly uploaded chunks receive strictly contiguous ascending slots within the lowest
    /// non-full page, and freeing a block of slots in an earlier page refills those slots
    /// contiguously before allocating from higher pages.
    #[test]
    fn contiguous_within_page_slot_assignment_on_fresh_and_reused_pages() {
        let mut pool = PoolAlloc::new(test_layout(8, 32));
        let k = bin_of(3);
        let b = BINS[k];
        let cap = slots_per_page(k);

        // Allocate two full pages plus 100 slots on page 2.
        let mut all = Vec::new();
        for _ in 0..(2 * cap + 100) {
            all.push(pool.alloc(k).unwrap());
        }
        // Page 0: strictly contiguous 0, b, 2b, ...
        for (i, &u) in all[..cap as usize].iter().enumerate() {
            assert_eq!(u, i as u32 * b);
        }
        // Page 1: strictly contiguous PAGE_UNITS + 0, + b, ...
        for (i, &u) in all[cap as usize..(2 * cap) as usize].iter().enumerate() {
            assert_eq!(u, PAGE_UNITS + i as u32 * b);
        }

        // Free a contiguous chunk of 64 slots in page 0 (out of order) and 32 in page 1.
        for s in (100..164u32).rev() {
            pool.free_slot(s * b);
        }
        for s in (20..52u32).rev() {
            pool.free_slot(PAGE_UNITS + s * b);
        }

        // Next 64 allocations must refill page 0 slots 100..164 in strictly ascending order,
        // then next 32 refill page 1 slots 20..52 in strictly ascending order, then page 2
        // continues at slot 100.
        for s in 100..164u32 {
            assert_eq!(pool.alloc(k).unwrap(), s * b);
        }
        for s in 20..52u32 {
            assert_eq!(pool.alloc(k).unwrap(), PAGE_UNITS + s * b);
        }
        assert_eq!(pool.alloc(k).unwrap(), 2 * PAGE_UNITS + 100 * b);
    }

    /// `Fit::place` predictions match actual `PoolAlloc` execution under mixed-bin tier-change
    /// churn: freeing records across multiple bins that empty some pages while leaving others
    /// partially live, followed by mixed-bin allocations.
    #[test]
    fn fit_place_matches_pool_alloc_under_mixed_bin_tier_change_churn() {
        let layout = test_layout(6, 16);
        let mut pool = PoolAlloc::new(layout);
        let mut recs = Records::new(layout.reserved_records);

        let k2 = bin_of(2);
        let k3 = bin_of(3);
        let k6 = bin_of(6);

        // Build 3 records holding mixed-bin slots:
        // rec 0: fills an entire bin-6 page (`slots_per_page(k6)`) split across 2 records (rec 0 + rec 1)
        // plus bin-2 and bin-3 slots.
        let populate_rec =
            |pool: &mut PoolAlloc, recs: &mut Records, counts: &[(usize, usize)]| -> u32 {
                let rec = recs.alloc(layout.reserved_records).unwrap();
                let base = rec as usize * RECORD_WORDS + ENTRY_WORD;
                let mut idx = 0;
                for &(k, n) in counts {
                    for _ in 0..n {
                        let u = pool.alloc(k).unwrap();
                        recs.entries[base + idx] = FULL_BIT | u;
                        idx += 1;
                    }
                }
                recs.mirrored.insert(
                    ChunkCoord([rec as i32, 0, 0]),
                    Mirrored {
                        record: rec,
                        lod: false,
                        emits: false,
                    },
                );
                rec
            };

        let cap6 = slots_per_page(k6) as usize;
        let half6 = cap6 / 2;
        let rec0 = populate_rec(&mut pool, &mut recs, &[(k6, half6), (k2, 200)]);
        let rec1 = populate_rec(&mut pool, &mut recs, &[(k6, cap6 - half6), (k3, 150)]);
        let _rec2 = populate_rec(&mut pool, &mut recs, &[(k2, 100), (k3, 50)]);

        // Replay tier changes of rec0 and rec1 through `Fit::place_in`:
        // 1) rec0 frees its k6 (half page) and k2 (200 slots), allocates 80 k3 slots.
        // 2) rec1 frees the other half of the k6 page (emptying it -> +1 free page!) and 150 k3,
        //    allocates a whole page + 10 of k2 (consuming the freed page!).
        let mut fit = Fit::from_parts(&pool, &recs);
        let mut req0 = [0u64; BIN_COUNT];
        req0[k3] = 80;
        fit.place_in(&pool, &recs, Some(rec0), req0, false)
            .expect("rec0 fits");

        let mut req1 = [0u64; BIN_COUNT];
        req1[k2] = u64::from(slots_per_page(k2)) + 10;
        fit.place_in(&pool, &recs, Some(rec1), req1, false)
            .expect("rec1 fits using emptied k6 page");

        // Now execute the exact same frees + allocs on `PoolAlloc` and verify it succeeds and
        // matches `Fit`'s final page and availability invariants.
        let free_rec_slots = |pool: &mut PoolAlloc, recs: &mut Records, rec: u32| {
            let base = rec as usize * RECORD_WORDS;
            for i in base + ENTRY_WORD..base + RECORD_WORDS {
                let e = recs.entries[i];
                if e & FULL_BIT != 0 {
                    pool.free_slot(e & UNIT_MASK);
                }
            }
            recs.entries[base..base + RECORD_WORDS].fill(0);
        };

        free_rec_slots(&mut pool, &mut recs, rec0);
        for _ in 0..80 {
            pool.alloc(k3).expect("rec0 allocs fit");
        }
        free_rec_slots(&mut pool, &mut recs, rec1);
        for _ in 0..req1[k2] {
            pool.alloc(k2).expect("rec1 allocs fit");
        }

        // `k6`'s page emptied completely (never took from k6 before emptying), so Fit and PoolAlloc
        // agree on exact `next_page`, `free_pages`, and per-bin `available`.
        assert_eq!(pool.bins[k6].pages, 0);
        assert_eq!(pool.bins[k6].available(k6), fit.avail[k6]);
        assert_eq!(pool.bins[k2].available(k2), fit.avail[k2]);
        assert_eq!(pool.bins[k3].available(k3), fit.avail[k3]);
        assert_eq!(pool.free_pages.len() as u64, fit.free_pages);
        assert!(
            u64::from(pool.next_page) <= u64::from(layout.reserved_pages()),
            "actual pages stay within Fit's budget"
        );

        // Exceeding the remaining pages must be rejected by `Fit::place_in` without mutating state.
        let before = (fit.avail, fit.free_pages, fit.fresh);
        let mut huge = [0u64; BIN_COUNT];
        huge[k6] = u64::from(slots_per_page(k6)) * 10;
        assert!(matches!(
            fit.place_in(&pool, &recs, None, huge, false),
            Err(GpuWorldError::PoolTooLarge { .. })
        ));
        assert_eq!((fit.avail, fit.free_pages, fit.fresh), before);
    }

    /// `PageBitset` matches `BTreeSet<u32>` over seeded insert, remove, first, pop_first and
    /// ascending iteration sequences spanning `0..16_384` pages (all three hierarchy levels).
    #[test]
    fn page_bitset_matches_btreeset_across_all_levels() {
        let mut z = 0x0204_0001_u64;
        let mut next = |n: u64| {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            svet_world::hash::mix64(z) % n
        };
        let mut bits = PageBitset::new();
        let mut tree = BTreeSet::new();
        // Exercise boundary pages around 64-word and 4096-word transitions.
        for p in [0u32, 1, 63, 64, 4095, 4096, 8191, 8192, 16383] {
            assert_eq!(bits.insert(p), tree.insert(p));
        }
        for step in 0..4_000 {
            let p = next(16_384) as u32;
            match next(5) {
                0 | 1 => assert_eq!(bits.insert(p), tree.insert(p), "step {step} insert {p}"),
                2 => assert_eq!(bits.remove(p), tree.remove(&p), "step {step} remove {p}"),
                3 => assert_eq!(bits.pop_first(), tree.pop_first(), "step {step} pop_first"),
                _ => {
                    assert_eq!(bits.first(), tree.first().copied(), "step {step} first");
                    assert_eq!(bits.contains(p), tree.contains(&p), "step {step} contains");
                }
            }
            assert_eq!(bits.len(), tree.len(), "step {step} len");
            assert_eq!(bits.is_empty(), tree.is_empty(), "step {step} is_empty");
        }
        assert_eq!(
            bits.iter().collect::<Vec<_>>(),
            tree.iter().copied().collect::<Vec<_>>()
        );
        while let Some(p) = bits.pop_first() {
            assert_eq!(Some(p), tree.pop_first());
        }
        assert!(bits.is_empty() && tree.is_empty());
    }

    /// `PoolAlloc::alloc_batch` returns the exact unit sequence and leaves the exact pool state
    /// as repeated single-slot `PoolAlloc::alloc` calls across fragmented pages and page wraps.
    #[test]
    fn alloc_batch_matches_single_alloc_under_fragmented_churn() {
        let layout = test_layout(16, 64);
        let mut single = PoolAlloc::new(layout);
        let mut batched = PoolAlloc::new(layout);
        let mut z = 0x0204_0002_u64;
        let mut next = |n: u64| {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            svet_world::hash::mix64(z) % n
        };
        let mut live: [Vec<u32>; BIN_COUNT] = Default::default();
        let mut buf = Vec::new();
        for round in 0..80 {
            let k = next(BIN_COUNT as u64) as usize;
            let n = (1 + next(90)) as usize;
            let mut want = Vec::with_capacity(n);
            for _ in 0..n {
                want.push(single.alloc(k).expect("single alloc"));
            }
            batched.alloc_batch(k, n, &mut buf).expect("batched alloc");
            assert_eq!(buf, want, "round {round} bin {k} count {n}");
            live[k].extend_from_slice(&want);
            // Randomly free ~half of this bin's slots to create holes and emptied pages.
            let fk = next(BIN_COUNT as u64) as usize;
            let drop_n = live[fk].len() / 2;
            for _ in 0..drop_n {
                let idx = next(live[fk].len() as u64) as usize;
                let u = live[fk].swap_remove(idx);
                single.free_slot(u);
                batched.free_slot(u);
            }
            assert_eq!(single.next_page, batched.next_page, "round {round}");
            assert_eq!(
                single.free_pages.iter().collect::<Vec<_>>(),
                batched.free_pages.iter().collect::<Vec<_>>(),
                "round {round} free_pages"
            );
            for b in 0..BIN_COUNT {
                assert_eq!(single.bins[b].live, batched.bins[b].live);
                assert_eq!(single.bins[b].pages, batched.bins[b].pages);
                assert_eq!(single.free_slots(b), batched.free_slots(b));
            }
        }
    }
}
