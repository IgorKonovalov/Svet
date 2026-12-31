//! The store: its placement allocator, its buffers and its statistics.

use super::*;

/// [`Lighting::bake_pool_bytes`](crate::settings::Lighting) by default; the device's storage binding clamps it.
pub(crate) const DEFAULT_BAKE_POOL_BYTES: u64 = 256 << 20;

/// The pool before the first bake or live queue: the header's words only, which hold no block.
pub(crate) const MINIMAL_POOL_BYTES: u64 = 64;

/// Maximum addressable words and bytes in the bake store so every word offset fits inside
/// [`TABLE_FIRST`]'s 30 bits (`< 1 << 30`, Plan 0149 Phase 5).
pub(crate) const MAX_STORE_WORDS: u64 = TABLE_FIRST as u64;
pub(crate) const MAX_STORE_BYTES: u64 = MAX_STORE_WORDS * 4;

/// The store's counters, for the HUD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoreStats {
    /// Chunks holding a block.
    pub chunks: u64,
    /// Bytes of the pool in use.
    pub bytes: u64,
    /// Lighting pixels of the last encode whose cube face read no brick record value.
    pub missing: u32,
    /// Lighting pixels of the last encode whose cube face read its brick record.
    pub brick_reads: u32,
    /// Lighting pixels of the last encode whose cube face read a value in a coarse block.
    pub coarse_reads: u32,
    /// Chunks whose block is coarse.
    pub coarse_chunks: u64,
    /// Lighting pixels of the last encode with no brick value that took a value from the
    /// missing-light chain (ADR-0053; 0 under [`MissingLight::Black`]).
    pub fallback: u32,
    /// Lighting pixels of the last encode with no brick value that the chain left black (under
    /// [`MissingLight::Black`], every pixel with no value).
    pub still_black: u32,
    /// Bytes of the blocks' summaries (one record a block).
    pub summary_bytes: u64,
    /// Bytes of the parent table (both levels).
    pub parent_bytes: u64,
}

use std::collections::BTreeSet;

/// `O(log F)` coalescing best-fit free-span allocator for [`Store`] (ADR-0143):
/// keeps every free word span indexed both by start address (for `O(log F)` neighbor coalescing)
/// and by `(len, first)` (for exact best-fit allocation with lowest-address tie-breaking), plus
/// the cached sum of free words for `O(1)` [`Store::free_words`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct FreeTree {
    by_addr: BTreeMap<u64, u64>,
    by_size: BTreeSet<(u64, u64)>,
    total_words: u64,
}

impl FreeTree {
    pub(super) fn clear(&mut self) {
        self.by_addr.clear();
        self.by_size.clear();
        self.total_words = 0;
    }

    pub(super) fn total_words(&self) -> u64 {
        self.total_words
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.by_addr.is_empty()
    }

    #[cfg(test)]
    pub(super) fn iter(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.by_addr.iter().map(|(&f, &w)| (f, w))
    }

    fn insert_span(&mut self, first: u64, words: u64) {
        debug_assert!(words > 0);
        let prev = self.by_addr.insert(first, words);
        debug_assert!(prev.is_none(), "overlapping free span at {first}");
        let inserted = self.by_size.insert((words, first));
        debug_assert!(inserted, "duplicate free span ({words}, {first})");
        self.total_words += words;
    }

    fn remove_span(&mut self, first: u64, words: u64) {
        let removed_addr = self.by_addr.remove(&first);
        debug_assert_eq!(removed_addr, Some(words));
        let removed_size = self.by_size.remove(&(words, first));
        debug_assert!(removed_size);
        self.total_words -= words;
    }
}

/// A place of `words` words from `free`'s smallest place that holds it (its rest left free),
/// else at `end`, which moves past it; `None` when that would pass `capacity` words.
pub(super) fn alloc_place(
    free: &mut FreeTree,
    end: &mut u64,
    words: u64,
    capacity: u64,
) -> Option<u64> {
    if let Some(&(have, first)) = free.by_size.range((words, 0)..).next() {
        free.remove_span(first, have);
        if have > words {
            free.insert_span(first + words, have - words);
        }
        return Some(first);
    }
    if *end + words > capacity {
        return None;
    }
    let first = *end;
    *end += words;
    Some(first)
}

/// Frees `first .. first + words` into `free`, merged with the places it touches on either side;
/// a place that reaches `end` moves `end` back to its first word instead. So no two free places
/// touch and none ends at `end`.
pub(super) fn free_place(free: &mut FreeTree, end: &mut u64, mut first: u64, mut words: u64) {
    if words == 0 {
        return;
    }
    if let Some((&pf, &pw)) = free.by_addr.range(..first).next_back()
        && pf + pw == first
    {
        free.remove_span(pf, pw);
        first = pf;
        words += pw;
    }
    if let Some(&nw) = free.by_addr.get(&(first + words)) {
        free.remove_span(first + words, nw);
        words += nw;
    }
    if first + words == *end {
        *end = first;
    } else {
        free.insert_span(first, words);
    }
}

/// Where the pool's blocks lie, with a copy of every block's words for a dig's kept records and
/// its provisional blocks. The pool buffer is the render half's (ADR-0083): the store holds its
/// size and hands every write out, in a write list or as a direct write (`Store::take_direct`).
pub struct Store {
    /// The pool's size in bytes.
    pub(super) capacity: u64,
    /// Writes made outside a queue step (a one-shot bake, the queue's start, a mode's flags), in
    /// order, for the render half to write before the pool is next read.
    pub(super) direct: Vec<Write>,
    pub(super) blocks: BTreeMap<[i32; 3], (u64, u64)>,
    /// Cached sum of `blocks.values().map(|b| b.1)` for `O(1)` [`Store::stats`].
    pub(super) block_words_sum: u64,
    pub(super) words: BTreeMap<[i32; 3], Vec<u32>>,
    /// Cached sum of `words.values().map(|w| w.len() * 4)` for active-ring CPU eviction.
    pub(super) words_bytes: usize,
    /// Chunks whose current block carries a running fade (`FADE_SHAPE & 31 != 0`): keeps
    /// [`Store::table_value`] independent of evicted CPU `words` copies.
    pub(super) fading: std::collections::HashSet<[i32; 3]>,
    /// The header's and the chunk table's words.
    pub(super) head_words: u64,
    /// The first word no block holds: a block that outgrows its place moves here.
    pub(super) end_words: u64,
    /// The chunks the last bake covered; a dig re-bakes only inside them.
    pub(super) piece: Option<ChunkExtent>,
    /// The mirror window the chunk table indexes.
    pub(super) window: Option<ChunkExtent>,
    /// The brick records' cells, in voxels: 8 or 4.
    pub(super) cell: u32,
    /// Freed places, first word and words, for [`Store::alloc`]: `O(log F)` coalescing trees
    /// where no two spans touch and none ends at `end_words` ([`Store::free_place`]).
    pub(super) free: FreeTree,
    /// Chunks whose block is the live queue's coarse pass: their table word carries
    /// [`TABLE_COARSE`].
    pub(super) coarse: std::collections::HashSet<[i32; 3]>,
    /// Chunks whose block or coarse mark changed since the live queue last took them
    /// ([`Store::take_touched`]); `None` once more than [`CHANGES_MAX`] went untaken.
    pub(super) touched: Option<Vec<[i32; 3]>>,
    /// The same changes for the books' snapshot ([`Store::take_books_touched`]), and the
    /// chunks a window move dropped; `None` likewise.
    pub(super) books_touched: Option<Vec<[i32; 3]>>,
    /// The blocks' summaries as shown and the parent levels over them (ADR-0053).
    pub(super) light: LightSummaries,
    /// The parent table's shape over the window.
    pub(super) parents: Option<ParentTable>,
    /// What a cube face with no brick value reads; in the flags word.
    pub(super) missing: MissingLight,
    /// Milliseconds spent on summaries and parents since [`Store::take_summary_ms`], and of
    /// them in `wgpu` calls (the parents' writes).
    pub(super) summary_ms: f64,
    pub(super) summary_render_ms: f64,
    /// The live queue's write lists (ADR-0083): while set, the store's writes go into it, a
    /// unit at a time, and the render half applies them ([`Lists`]); `None` writes to
    /// [`Store::direct`] (a one-shot bake, a bake file's load).
    pub(crate) out: Option<ListMaker>,
    /// Nesting of [`Store::begin_unit`]: the writes inside the outermost pair are one unit.
    pub(super) unit_depth: u32,
    /// The blocks the light pass fades from (ADR-0108), by the chunk whose block names the
    /// first in its `FADE_FROM`: that block, then the one it was fading from when the chunk's
    /// block landed on it (two links at most). Their places are held out of the free list
    /// until the fade ends ([`Store::end_fade`]), a block that keeps neither is put, or the
    /// chunk goes.
    pub(super) kept: BTreeMap<[i32; 3], Vec<Kept>>,
    /// Chunks that took their first block as a whole dig's provisional block (Plan 0105 F2):
    /// [`Store::summarize`] marks their summary [`SKY_STALE`] until their job's block lands
    /// (the queue removes them there), so the light pass reads no sky from a summary made of
    /// held and guess records. Through every rewrite in between: [`Store::put`] (a second box's
    /// provisional block) and [`Store::mark_sky_stale`] both summarise.
    pub(super) held_whole: std::collections::BTreeSet<[i32; 3]>,
}

/// The chunks of `held` a move of the store's window from `old` to `window` drops: those outside
/// `window`, or every one when the size changes (the store empties).
pub(crate) fn dropped_by_move(
    old: Option<ChunkExtent>,
    window: ChunkExtent,
    held: impl Iterator<Item = [i32; 3]>,
) -> Vec<[i32; 3]> {
    let size = window.size();
    if old.map(|w| w.size()) != Some(size) {
        return held.collect();
    }
    let inside = |c: &[i32; 3]| (0..3).all(|k| (0..size[k]).contains(&(c[k] - window.min.0[k])));
    held.filter(|c| !inside(c)).collect()
}

/// A block kept in the pool for a running fade: its place (first word and words) and the
/// bake half's copy of its words.
pub(crate) struct Kept {
    pub(crate) place: (u64, u64),
    pub(crate) words: Vec<u32>,
}

/// What a block put fading ([`Store::put_fading`]) fades from.
pub(crate) enum FadeFrom {
    /// The chunk's block before it, whose copy is `words`. `linked`: that block's own fade
    /// runs, so the block it fades from stays kept too and the light pass reads two links.
    Block { words: Vec<u32>, linked: bool },
    /// The missing-light chain's record, read before the block's summary joined the chain (a
    /// first block).
    Chain { record: [u32; BRICK_WORDS] },
}

impl Store {
    /// The flags word: the cell bit and the missing-light mode.
    pub(super) fn flags(&self) -> u32 {
        (if self.cell == 4 { FLAG_CELL4 } else { 0 }) | self.missing.bits() << FLAG_MISSING_SHIFT
    }

    /// What a cube face with no brick value reads.
    pub fn missing_light(&self) -> MissingLight {
        self.missing
    }

    /// Sets what a cube face with no brick value reads (the flags word follows at once).
    pub(crate) fn set_missing_light(&mut self, mode: MissingLight) {
        self.missing = mode;
        let flags = self.flags();
        self.emit(STORE_FLAGS * 4, bytemuck::bytes_of(&flags), W_TABLE, None);
    }

    /// Sets the mode without writing the flags word: a new pool's header carries it from its
    /// first reset.
    pub(crate) fn keep_missing_light(&mut self, mode: MissingLight) {
        self.missing = mode;
    }

    /// The summaries and parents the CPU keeps.
    pub fn light(&self) -> &LightSummaries {
        &self.light
    }

    /// The milliseconds spent on summaries and parents since the last call, and of them in
    /// `wgpu` calls.
    pub(crate) fn take_summary_ms(&mut self) -> (f64, f64) {
        (
            std::mem::take(&mut self.summary_ms),
            std::mem::take(&mut self.summary_render_ms),
        )
    }

    /// Writes `data` at byte `offset` of the pool: at once, or into the write list.
    fn emit(&mut self, offset: u64, data: &[u8], kind: usize, landing: Option<Landing>) {
        match self.out.as_mut() {
            None => self.direct.push(Write {
                offset,
                data: data.to_vec(),
                kind,
                landing: None,
            }),
            Some(m) => {
                m.push(Write {
                    offset,
                    data: data.to_vec(),
                    kind,
                    landing,
                });
                if self.unit_depth == 0 {
                    Self::seal(m);
                }
            }
        }
    }

    fn seal(m: &mut ListMaker) {
        if m.seal().is_err() {
            // A unit over the frame's cap: the books hold it, so it goes whole, never carried.
            m.force();
        }
    }

    /// Opens a unit: the writes until the matching [`Store::end_unit`] land in one frame.
    pub(crate) fn begin_unit(&mut self) {
        self.unit_depth += 1;
    }

    /// Closes the unit [`Store::begin_unit`] opened.
    pub(crate) fn end_unit(&mut self) {
        self.unit_depth = self.unit_depth.saturating_sub(1);
        if self.unit_depth == 0
            && let Some(m) = self.out.as_mut()
        {
            Self::seal(m);
        }
    }

    /// The fade stamp's mark of a block write into a list ([`Landing`]).
    fn landing_mark(&self, coord: [i32; 3], stamp: Stamp) -> Option<Landing> {
        self.out.is_some().then_some(Landing {
            chunk: coord,
            at: FADE_AT as usize,
            stamp,
        })
    }

    /// Sets the fade stamp of `c`'s block at `first` in the store's copy to what the render
    /// half wrote at apply; a kept block's copy takes its own.
    pub(crate) fn landed(&mut self, c: [i32; 3], first: u64, word: u32) {
        let copy = if self.blocks.get(&c).is_some_and(|b| b.0 == first) {
            self.words.get_mut(&c)
        } else {
            let kept = self.kept.get_mut(&c);
            kept.and_then(|k| k.iter_mut().find(|k| k.place.0 == first))
                .map(|k| &mut k.words)
        };
        if let Some(v) = copy.and_then(|w| w.get_mut(FADE_AT as usize)) {
            *v = word;
        }
    }

    /// Frees the places `c`'s block fades from, if any is kept.
    fn free_kept(&mut self, c: &[i32; 3]) {
        for k in self.kept.remove(c).unwrap_or_default() {
            self.free_place(k.place.0, k.place.1);
        }
    }

    /// The bytes of the places kept for running fades.
    pub(crate) fn kept_bytes(&self) -> u64 {
        self.kept.values().flatten().map(|k| k.place.1).sum::<u64>() * 4
    }

    /// The places kept for `c`'s fade, the block it fades from first.
    #[cfg(test)]
    pub(crate) fn kept_places(&self, c: &[i32; 3]) -> Vec<(u64, u64)> {
        let kept = self.kept.get(c);
        kept.map_or_else(Vec::new, |k| k.iter().map(|k| k.place).collect())
    }

    /// Ends the light pass's fade of `c`'s block: the places it fades from are freed, and with
    /// `clear` the stamp and the shape are written 0 in the pool and the copy (two words) and
    /// the table word loses [`TABLE_FADING`], so the block reads as one put with no fade: a
    /// tap stops at the table word, whatever the shader's frame, and the copy's stamp of 0 is
    /// not a list waiting to be applied.
    pub(crate) fn end_fade(&mut self, c: [i32; 3], clear: bool) {
        self.free_kept(&c);
        let Some(&(first, _)) = self.blocks.get(&c).filter(|_| clear) else {
            return;
        };
        self.fading.remove(&c);
        const _: () = assert!(FADE_SHAPE == FADE_AT + 1);
        if let Some(w) = self
            .words
            .get_mut(&c)
            .and_then(|w| w.get_mut(FADE_AT as usize..=FADE_SHAPE as usize))
        {
            w.fill(0);
        }
        let mark = self.landing_mark(c, Stamp::End);
        let at = (first + FADE_AT) * 4;
        self.emit(at, bytemuck::cast_slice(&[0u32; 2]), W_POOL, mark);
        let coord = ChunkCoord(c);
        self.emit(
            self.table_word(coord) * 4,
            bytemuck::bytes_of(&self.table_value(coord, first)),
            W_TABLE,
            None,
        );
    }

    /// The chunks whose block's copy holds a fade stamp, or fades from a kept place.
    pub(crate) fn stamped_chunks(&self) -> Vec<[i32; 3]> {
        self.words
            .iter()
            .filter(|(c, w)| {
                w.get(FADE_AT as usize).is_some_and(|&a| a != 0) || self.kept.contains_key(*c)
            })
            .map(|(c, _)| *c)
            .collect()
    }

    /// Sets `c`'s summary to `block`'s (`None`: no block) and writes the parent records above
    /// it that changed.
    pub(super) fn set_summary(&mut self, c: [i32; 3], summary: Option<[u32; BRICK_WORDS]>) {
        let Some(writes) = self.light.set(c, summary) else {
            return;
        };
        let Some(table) = self.parents else {
            return;
        };
        for (level, p, rec) in writes {
            if let Some(w) = table.word(level, p) {
                self.emit(w * 4, bytemuck::cast_slice(&rec), W_SUMMARY, None);
            }
        }
    }

    /// Writes `block`'s summary into its words and records it: the parents follow.
    pub(super) fn summarize(&mut self, c: [i32; 3], block: &mut [u32]) {
        profiling::scope!("light queue: summaries");
        let (t, calls_at) = (stopwatch(), calls().ms);
        let s = self.write_summary(c, block);
        self.set_summary(c, s);
        self.summary_ms += seconds_since(t) * 1e3;
        self.summary_render_ms += calls().ms - calls_at;
    }

    /// Writes `block`'s summary into its words and returns it; the chain's copy and the
    /// parents are left as they are.
    fn write_summary(&self, c: [i32; 3], block: &mut [u32]) -> Option<[u32; BRICK_WORDS]> {
        let record = record_words(self.cell);
        let s = block_summary(block, record);
        let at = SUMMARY_AT as usize;
        block[at..at + BRICK_WORDS].copy_from_slice(&s.unwrap_or_default());
        // A whole dig's provisional or ring-1-only block holds unbaked untouched bricks: clear
        // VIS_BAKED and SKY_STALE on its summary so untouched faces keep the no-record prior
        // (level 1/2 or horizon) instead of reading the dug bricks' summary or dropping to live
        // sky rays, and do not push a partial summary into the parent chain.
        if self.held_whole.contains(&c) {
            block[at + VIS_WORD + 1] &= !(VIS_BAKED | SKY_STALE);
            return None;
        }
        // A block whose cells hold a dig's stale visibilities: its summary waits for the bake too
        // (the no-record prior does not read it).
        if any_cell_stale(block, record) {
            mark_summary_stale(block);
        }
        s
    }

    /// Notes that `c`'s block or its coarse mark changed.
    pub(super) fn touch(&mut self, c: [i32; 3]) {
        note_change(&mut self.touched, c);
        note_change(&mut self.books_touched, c);
    }

    /// The chunks whose block or coarse mark changed since the last call, for the books'
    /// snapshot; `None` when too many went untaken to keep.
    pub(crate) fn take_books_touched(&mut self) -> Option<Vec<[i32; 3]>> {
        self.books_touched.replace(Vec::new())
    }

    /// The chunks whose block or coarse mark changed since the last call, possibly repeated;
    /// `None` when too many went untaken to keep.
    pub(crate) fn take_touched(&mut self) -> Option<Vec<[i32; 3]>> {
        self.touched.replace(Vec::new())
    }

    /// An empty store over a pool of `bytes` (clamped to a 4-byte multiple `<= MAX_STORE_BYTES`
    /// so every word offset stays below `1 << 30`).
    pub(crate) fn new(bytes: u64) -> Self {
        let capacity = (bytes & !3).min(MAX_STORE_BYTES);
        Self {
            capacity,
            direct: Vec::new(),
            blocks: BTreeMap::new(),
            block_words_sum: 0,
            words: BTreeMap::new(),
            words_bytes: 0,
            fading: Default::default(),
            head_words: 0,
            end_words: 0,
            piece: None,
            window: None,
            cell: BRICK_CELL,
            free: FreeTree::default(),
            coarse: Default::default(),
            touched: Some(Vec::new()),
            books_touched: Some(Vec::new()),
            light: LightSummaries::default(),
            parents: None,
            missing: MissingLight::default(),
            summary_ms: 0.0,
            summary_render_ms: 0.0,
            out: None,
            unit_depth: 0,
            kept: BTreeMap::new(),
            held_whole: std::collections::BTreeSet::new(),
        }
    }

    /// Bytes currently held by CPU block copies (`Store::words`).
    pub fn words_bytes(&self) -> usize {
        self.words_bytes
    }

    /// Removes and returns `c`'s CPU block copy, updating [`Store::words_bytes`].
    pub(crate) fn take_words(&mut self, c: &[i32; 3]) -> Option<Vec<u32>> {
        let w = self.words.remove(c)?;
        self.words_bytes = self.words_bytes.saturating_sub(w.len() * 4);
        Some(w)
    }

    /// Inserts `block` as `c`'s CPU block copy, updating [`Store::words_bytes`].
    fn set_words(&mut self, c: [i32; 3], block: Vec<u32>) {
        self.words_bytes += block.len() * 4;
        if let Some(old) = self.words.insert(c, block) {
            self.words_bytes = self.words_bytes.saturating_sub(old.len() * 4);
        }
    }

    /// Evicts farthest non-fading CPU block copies (`Store::words`) until `words_bytes` is at or
    /// below 90% of `cap_bytes`, keeping GPU blocks in `Store::blocks` intact (ADR-0143).
    pub(crate) fn evict_words_to_cap(
        &mut self,
        eye: [i32; 3],
        cap_bytes: usize,
        keep: impl Fn(&[i32; 3]) -> bool,
    ) -> usize {
        if self.words_bytes <= cap_bytes {
            return 0;
        }
        let target = cap_bytes / 10 * 9;
        let mut candidates: Vec<(i64, [i32; 3])> = self
            .words
            .keys()
            .filter(|c| !self.fading.contains(*c) && !self.kept.contains_key(*c) && !keep(c))
            .map(|&c| {
                let d2: i64 = (0..3).map(|k| i64::from(c[k] - eye[k]).pow(2)).sum();
                (d2, c)
            })
            .collect();
        candidates.sort_unstable();
        let mut evicted = 0usize;
        while self.words_bytes > target {
            let Some((_, c)) = candidates.pop() else {
                break;
            };
            if self.take_words(&c).is_some() {
                evicted += 1;
            }
        }
        evicted
    }

    /// The pool's size in bytes.
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    /// The writes made outside a queue step since the last call, in order: the render half
    /// writes them into the pool before it is next read.
    pub(crate) fn take_direct(&mut self) -> Vec<Write> {
        std::mem::take(&mut self.direct)
    }

    /// The counters, the header's (`missing`, `brick_reads`, `coarse_reads`) as the caller read
    /// them.
    pub fn stats(&self, missing: u32, brick_reads: u32, coarse_reads: u32) -> StoreStats {
        StoreStats {
            chunks: self.blocks.len() as u64,
            bytes: (self.head_words + self.block_words_sum) * 4 + self.kept_bytes(),
            missing,
            brick_reads,
            coarse_reads,
            coarse_chunks: self.coarse.len() as u64,
            fallback: 0,
            still_black: 0,
            summary_bytes: self.blocks.len() as u64 * BRICK_WORDS as u64 * 4,
            parent_bytes: self.parents.map_or(0, |t| t.words() * 4),
        }
    }

    /// Whether `coord`'s block is the live queue's coarse pass.
    pub fn is_coarse(&self, coord: ChunkCoord) -> bool {
        self.coarse.contains(&coord.0)
    }

    /// Marks `coord`'s next [`Store::put`] as coarse or not; the table word follows at the put.
    pub(super) fn mark_coarse(&mut self, coord: ChunkCoord, coarse: bool) {
        self.touch(coord.0);
        if coarse {
            self.coarse.insert(coord.0);
        } else {
            self.coarse.remove(&coord.0);
        }
    }

    /// The chunk table's word for `coord`'s block at `first`: the first word, flagged
    /// [`TABLE_COARSE`] where the block is coarse and [`TABLE_FADING`] where its copy's shape
    /// holds frames (a fade put and not ended: [`Store::end_fade`] writes the shape 0).
    pub(super) fn table_value(&self, coord: ChunkCoord, first: u64) -> u32 {
        let coarse = self.coarse.contains(&coord.0);
        let fading = self.fading.contains(&coord.0)
            || self
                .words
                .get(&coord.0)
                .and_then(|w| w.get(FADE_SHAPE as usize))
                .is_some_and(|s| s & 31 != 0);
        debug_assert!(
            first <= u64::from(TABLE_FIRST),
            "store word offset {first} exceeds TABLE_FIRST"
        );
        first as u32 | if coarse { TABLE_COARSE } else { 0 } | if fading { TABLE_FADING } else { 0 }
    }

    /// The brick records' cell in voxels.
    pub fn brick_cell(&self) -> u32 {
        self.cell
    }

    /// Sets the header's flags word for brick records of cells of `cell` voxels.
    pub(super) fn set_cell(&mut self, cell: u32) {
        self.cell = cell;
        let flags = self.flags();
        self.emit(STORE_FLAGS * 4, bytemuck::bytes_of(&flags), W_TABLE, None);
    }

    /// `coord`'s block: its first word and its words.
    pub fn block(&self, coord: ChunkCoord) -> Option<(u64, u64)> {
        self.blocks.get(&coord.0).copied()
    }

    /// The pool's words no block holds and no job has been handed: its freed places and the
    /// room past the last block. With no job open, this plus [`StoreStats::bytes`]' words is the
    /// pool's size.
    pub fn free_words(&self) -> u64 {
        self.free.total_words() + self.capacity / 4 - self.end_words
    }

    /// `coord`'s block as its words, the directory first, from the store's own copy.
    pub fn block_words(&self, coord: ChunkCoord) -> Option<&[u32]> {
        self.words.get(&coord.0).map(Vec::as_slice)
    }

    /// The chunks the last bake or load covered.
    pub fn piece(&self) -> Option<ChunkExtent> {
        self.piece
    }

    /// Empties the store for `window`'s chunk table: the header written, no block.
    pub(super) fn reset(&mut self, window: ChunkExtent) {
        let size = window.size();
        let parents = ParentTable::of(window);
        let mut header = vec![0u32; (parents.first + parents.words()) as usize];
        for k in 0..3 {
            header[4 + k] = window.min.0[k] as u32;
            header[8 + k] = size[k] as u32;
        }
        header[STORE_FLAGS as usize] = self.flags();
        self.emit(0, bytemuck::cast_slice(&header), W_TABLE, None);
        self.blocks.clear();
        self.block_words_sum = 0;
        self.words.clear();
        self.words_bytes = 0;
        self.fading.clear();
        self.light.clear();
        self.parents = Some(parents);
        self.head_words = header.len() as u64;
        self.end_words = self.head_words;
        self.piece = None;
        self.window = Some(window);
        self.free.clear();
        self.kept.clear();
        self.coarse.clear();
        self.held_whole.clear();
        // Every chunk may have changed: the queue reads them all again.
        self.touched = None;
        self.books_touched = None;
    }

    /// Empties the store for `window` for the live queue: blocks with brick records of cells of
    /// `cell` voxels, the piece the window.
    pub(crate) fn start_queue(&mut self, window: ChunkExtent, cell: u32) {
        self.reset(window);
        self.set_cell(cell);
        self.piece = Some(window);
    }

    /// Follows the mirror's window: blocks of chunks outside `window` are dropped and their places
    /// freed, the header's origin moves and the chunk table is written again. A window of another
    /// size empties the store (the table's words change), keeping its flags. The chunks dropped.
    pub(crate) fn rewindow(&mut self, window: ChunkExtent) -> Vec<[i32; 3]> {
        // The header, the chunk table and the parents move in one frame.
        self.begin_unit();
        let dropped = self.rewindow_unit(window);
        self.end_unit();
        dropped
    }

    fn rewindow_unit(&mut self, window: ChunkExtent) -> Vec<[i32; 3]> {
        if self.window == Some(window) {
            return Vec::new();
        }
        let size = window.size();
        let dropped = dropped_by_move(self.window, window, self.blocks.keys().copied());
        if self.window.map(|w| w.size()) != Some(size) {
            let cell = self.cell;
            self.reset(window);
            self.set_cell(cell);
            return dropped;
        }
        for c in &dropped {
            if let Some((first, words)) = self.blocks.remove(c) {
                self.block_words_sum -= words;
                self.free_place(first, words);
                note_change(&mut self.touched, *c);
                note_change(&mut self.books_touched, *c);
            }
            self.free_kept(c);
            self.take_words(c);
            self.fading.remove(c);
            self.coarse.remove(c);
        }
        self.window = Some(window);
        // The parent table is world-aligned: a move re-bins no chunk, only its index moves, so
        // the whole table is written again with the chunk table.
        let t = stopwatch();
        let header = {
            profiling::scope!("light queue: summaries");
            self.light.drop_chunks(&dropped);
            let parents = ParentTable::of(window);
            self.parents = Some(parents);
            let mut header = vec![0u32; parents.first as usize];
            for k in 0..3 {
                header[4 + k] = window.min.0[k] as u32;
                header[8 + k] = size[k] as u32;
            }
            header[STORE_FLAGS as usize] = self.flags();
            for (c, (first, _)) in &self.blocks {
                header[self.table_word(ChunkCoord(*c)) as usize] =
                    self.table_value(ChunkCoord(*c), *first);
            }
            header.extend(self.light.table_words(&parents));
            header
        };
        self.summary_ms += seconds_since(t) * 1e3;
        // Words 0 to 2 are unused; the frame's counters are a buffer of their own.
        self.emit(12, bytemuck::cast_slice(&header[3..]), W_TABLE, None);
        dropped
    }

    /// A place of `words` words: the smallest freed place that holds it (its rest freed again),
    /// else past the last block.
    pub(crate) fn alloc(&mut self, words: u64) -> Result<u64, BakeError> {
        let capacity = self.capacity;
        alloc_place(&mut self.free, &mut self.end_words, words, capacity / 4).ok_or(
            BakeError::PoolFull {
                needed: (self.end_words + words) * 4,
                capacity,
            },
        )
    }

    /// Frees a place [`Store::alloc`] handed out that no block took, or one a block left.
    pub(crate) fn release(&mut self, first: u64, words: u64) {
        self.free_place(first, words);
    }

    /// Frees `first .. first + words`, merged with the freed places it touches on either side, so
    /// a long run of loads and evictions leaves few large places rather than many small ones. A
    /// place that reaches `end_words` moves that end back to its first word instead.
    pub(super) fn free_place(&mut self, first: u64, words: u64) {
        free_place(&mut self.free, &mut self.end_words, first, words);
    }

    /// Marks `slots`' records of `coord`'s block [`SKY_STALE`] in the store's copy and the
    /// pool (a dig's ring, ADR-0070), and its summary record ([`mark_summary_stale`]: a dig
    /// job is queued for the chunk); a chunk with no block or no baked visibility there is
    /// left as it is.
    pub(super) fn mark_sky_stale(&mut self, coord: ChunkCoord, slots: &[u16], record: usize) {
        let Some(&(first, _)) = self.blocks.get(&coord.0) else {
            return;
        };
        let Some(block) = self.words.get_mut(&coord.0) else {
            return;
        };
        let cells = mark_sky_stale(block, slots, record);
        if !cells && !block_summary_baked(block) {
            return;
        }
        let mut shown = block.clone();
        self.begin_unit();
        self.summarize(coord.0, &mut shown);
        mark_summary_stale(&mut shown);
        let at = SUMMARY_AT as usize + VIS_WORD + 1;
        if let Some(block) = self.words.get_mut(&coord.0) {
            block[at] = shown[at];
        }
        let mark = self.landing_mark(coord.0, Stamp::Keep);
        self.emit(first * 4, bytemuck::cast_slice(&shown), W_POOL, mark);
        self.end_unit();
    }

    /// The chunk table's word for `coord`.
    pub(super) fn table_word(&self, coord: ChunkCoord) -> u64 {
        let window = self.window.expect("a reset store");
        let size = window.size();
        let w = [0, 1, 2].map(|k| i64::from(coord.0[k]) - i64::from(window.min.0[k]));
        let index = w[0] + i64::from(size[0]) * (w[1] + i64::from(size[1]) * w[2]);
        STORE_TABLE + index as u64
    }

    /// Writes `block` as `coord`'s at `first`, and points the chunk table at it. A place kept
    /// for the block it replaces is freed: the new block names none.
    pub(super) fn put(&mut self, coord: ChunkCoord, first: u64, block: Vec<u32>) {
        self.put_stamped(coord, first, block, None);
    }

    /// [`Store::put`] of a block the light pass fades (ADR-0108) over `shape` (`FADE_SHAPE`)
    /// from `from`: the chunk's block before it, of the same layout, whose place is kept, not
    /// freed, and named in the new block's `FADE_FROM`; or the chain's record, written into
    /// its `FADE_CHAIN`. The render half stamps `FADE_AT`.
    pub(super) fn put_fading(
        &mut self,
        coord: ChunkCoord,
        first: u64,
        block: Vec<u32>,
        shape: u32,
        from: FadeFrom,
    ) {
        self.put_stamped(coord, first, block, Some((shape, from)));
    }

    /// Writes `shown`, what the light pass shows of `coord`'s fading block, at the block's
    /// place as a block with no fade, and frees the places it faded from: the block a dig's
    /// job fades from where the light pass would read a third link (ADR-0108). The chain's
    /// copy of the summary and the parents are left for the put that follows in the unit.
    pub(super) fn flatten(&mut self, coord: ChunkCoord, shown: &mut [u32]) {
        let Some(&(first, _)) = self.blocks.get(&coord.0) else {
            return;
        };
        if let Some(w) = shown.get_mut(FADE_AT as usize..BLOCK_HEAD_WORDS as usize) {
            w.fill(0);
        }
        self.write_summary(coord.0, shown);
        self.free_kept(&coord.0);
        self.fading.remove(&coord.0);
        let mark = self.landing_mark(coord.0, Stamp::End);
        self.emit(first * 4, bytemuck::cast_slice(shown), W_POOL, mark);
        if let Some(w) = self.words.get_mut(&coord.0) {
            w.copy_from_slice(shown);
        }
    }

    fn put_stamped(
        &mut self,
        coord: ChunkCoord,
        first: u64,
        mut block: Vec<u32>,
        fade: Option<(u32, FadeFrom)>,
    ) {
        self.begin_unit();
        // A block put over its own place has no other block to fade from.
        let old = self.blocks.get(&coord.0).copied().filter(|f| f.0 != first);
        let mut head = [0u32; (BLOCK_HEAD_WORDS - FADE_AT) as usize];
        let mut stamp = Stamp::End;
        let mut older = self.kept.remove(&coord.0).unwrap_or_default();
        match (fade, old) {
            (Some((shape, FadeFrom::Block { words, linked })), Some(place)) => {
                (head[1], head[2]) = (shape, place.0 as u32);
                stamp = Stamp::Start;
                // Two links at most: the block kept beneath a linked one stays, any other goes.
                let keep = usize::from(linked).min(older.len());
                let mut kept = vec![Kept { place, words }];
                kept.extend(older.drain(..keep));
                self.kept.insert(coord.0, kept);
            }
            (Some((shape, FadeFrom::Chain { record })), None) => {
                head[1] = shape;
                head[3..].copy_from_slice(&record);
                stamp = Stamp::Start;
            }
            _ => {}
        }
        for k in older {
            self.free_place(k.place.0, k.place.1);
        }
        if let Some(w) = block.get_mut(FADE_AT as usize..BLOCK_HEAD_WORDS as usize) {
            w.copy_from_slice(&head);
        }
        self.summarize(coord.0, &mut block);
        let mark = self.landing_mark(coord.0, stamp);
        self.emit(first * 4, bytemuck::cast_slice(&block), W_POOL, mark);
        let len = block.len() as u64;
        self.end_words = self.end_words.max(first + len);
        if let Some((_, old_len)) = self.blocks.insert(coord.0, (first, len)) {
            self.block_words_sum -= old_len;
        }
        self.block_words_sum += len;
        if block.get(FADE_SHAPE as usize).is_some_and(|s| s & 31 != 0) {
            self.fading.insert(coord.0);
        } else {
            self.fading.remove(&coord.0);
        }
        // The table word reads the fading flag ([`Store::table_value`]).
        self.set_words(coord.0, block);
        self.emit(
            self.table_word(coord) * 4,
            bytemuck::bytes_of(&self.table_value(coord, first)),
            W_TABLE,
            None,
        );
        self.touch(coord.0);
        self.end_unit();
    }

    /// Drops `coord`'s block, its place freed: the chunk table reads none.
    pub(crate) fn remove(&mut self, coord: ChunkCoord) {
        if let Some((first, words)) = self.blocks.remove(&coord.0) {
            self.block_words_sum -= words;
            self.begin_unit();
            self.touch(coord.0);
            self.free_place(first, words);
            self.free_kept(&coord.0);
            self.take_words(&coord.0);
            self.fading.remove(&coord.0);
            self.coarse.remove(&coord.0);
            self.held_whole.remove(&coord.0);
            self.emit(
                self.table_word(coord) * 4,
                bytemuck::bytes_of(&0u32),
                W_TABLE,
                None,
            );
            let (t, calls_at) = (stopwatch(), calls().ms);
            {
                profiling::scope!("light queue: summaries");
                self.set_summary(coord.0, None);
            }
            self.summary_ms += seconds_since(t) * 1e3;
            self.summary_render_ms += calls().ms - calls_at;
            self.end_unit();
        }
    }

    /// Where a block of `words` for `coord` goes: its old place when it fits, else at `end`,
    /// which moves past it.
    pub(super) fn place(
        &self,
        coord: ChunkCoord,
        words: u64,
        end: &mut u64,
    ) -> Result<u64, BakeError> {
        if let Some(&(first, old)) = self.blocks.get(&coord.0)
            && words <= old
        {
            return Ok(first);
        }
        let capacity = self.capacity;
        if (*end + words) * 4 > capacity {
            return Err(BakeError::PoolFull {
                needed: (*end + words) * 4,
                capacity,
            });
        }
        let first = *end;
        *end += words;
        Ok(first)
    }
}

/// Pushes `c` to a change list, which becomes `None` past [`CHANGES_MAX`] untaken changes.
pub(crate) fn note_change(list: &mut Option<Vec<[i32; 3]>>, c: [i32; 3]) {
    if let Some(t) = list.as_mut() {
        if t.len() >= CHANGES_MAX {
            *list = None;
        } else {
            t.push(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Done when (1) of Plan 0111 Phase 6e': a move of a 51-chunk cube window, written through a
    /// list maker at the bake thread's 1 MiB cap, is one list, `whole` and not an edit's, of the
    /// header from word 3, the chunk table (51^3 words) and both parent levels (27^3 and 14^3
    /// records of `BRICK_WORDS`): 1 517 444 bytes.
    #[test]
    fn a_window_move_is_one_whole_list_over_the_cap() {
        let cube = |x: i32| ChunkExtent::new([x, -25, -25], [x + 51, 26, 26]);
        let mut s = Store::new(1 << 30);
        s.start_queue(cube(-25), BRICK_CELL);
        assert!(
            !s.take_direct().is_empty(),
            "the reset's header, written at once"
        );
        s.out = Some(ListMaker::new(Some(THREAD_LIST_CAP), 1));
        assert!(
            s.rewindow(cube(-24)).is_empty(),
            "an empty store drops nothing"
        );
        let lists = s.out.take().expect("the maker").finish();
        let words = (STORE_TABLE - 3) + 51 * 51 * 51 + (27 * 27 * 27 + 14 * 14 * 14) * 11;
        assert_eq!(words * 4, 1_517_444);
        let shape: Vec<(bool, bool, usize, usize)> = lists
            .iter()
            .map(|l| (l.edit, l.whole, l.bytes, l.writes.len()))
            .collect();
        assert_eq!(shape, [(false, true, 1_517_444, 1)]);
        assert!(lists[0].bytes > THREAD_LIST_CAP, "over the maker's cap");
        assert_eq!(lists[0].writes[0].offset, 12, "from word 3");
    }

    /// Three neighbouring places freed in any order merge into one, which a place of their sum
    /// takes back at its first word; the pool's end is untouched while a block lies past them,
    /// and moves back over them once that block is freed too.
    #[test]
    fn freed_neighbors_merge_and_their_sum_reuses_them() {
        for order in [[0, 1, 2], [2, 0, 1], [1, 2, 0], [2, 1, 0]] {
            let (mut free, mut end) = (FreeTree::default(), 100u64);
            let places: Vec<u64> = [10, 20, 30, 5]
                .iter()
                .map(|&w| alloc_place(&mut free, &mut end, w, 1000).expect("room"))
                .collect();
            assert_eq!(places, [100, 110, 130, 160]);
            assert_eq!(end, 165);
            let sizes = [10, 20, 30];
            for i in order {
                free_place(&mut free, &mut end, places[i], sizes[i]);
            }
            assert_eq!(
                free.iter().collect::<Vec<_>>(),
                [(100, 60)],
                "order {order:?}"
            );
            assert_eq!(end, 165);
            assert_eq!(alloc_place(&mut free, &mut end, 60, 1000), Some(100));
            assert!(free.is_empty());
            for i in order {
                free_place(&mut free, &mut end, places[i], sizes[i]);
            }
            free_place(&mut free, &mut end, places[3], 5);
            assert!(free.is_empty(), "the tail folds into the end");
            assert_eq!(end, 100);
        }
        // Without the merge the 60 would not fit under a capacity of 165 words.
        let (mut free, mut end) = (FreeTree::default(), 165u64);
        for (f, w) in [(100, 10), (130, 30), (110, 20)] {
            free_place(&mut free, &mut end, f, w);
        }
        assert_eq!(alloc_place(&mut free, &mut end, 60, 165), Some(100));
        assert_eq!(alloc_place(&mut free, &mut end, 1, 165), None, "full");
    }

    /// Plan 0204 Phase 3 (ADR-0143): random alloc/free sequences through `FreeTree` coalesce back
    /// to `[0, pool_words)` with 0 leaked words, maintaining exact best-fit parity and tree
    /// invariants at every step.
    #[test]
    fn random_store_alloc_free_coalesces_to_zero_leaked_words() {
        const POOL_WORDS: u64 = 1_000_000;
        let mut free = FreeTree::default();
        let mut end = 0u64;
        let mut live: Vec<(u64, u64)> = Vec::new();
        let mut live_words = 0u64;
        let mut seed = 0x0204_0301_u64;
        let mut next = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            seed >> 33
        };
        for step in 0..20_000usize {
            let do_alloc = live.is_empty() || (next() % 100 < 58 && live.len() < 2_500);
            if do_alloc {
                let words = 16 + (next() % 512);
                if let Some(first) = alloc_place(&mut free, &mut end, words, POOL_WORDS) {
                    live.push((first, words));
                    live_words += words;
                }
            } else {
                let idx = (next() as usize) % live.len();
                let (first, words) = live.swap_remove(idx);
                free_place(&mut free, &mut end, first, words);
                live_words -= words;
            }
            if step % 500 == 0 {
                assert_eq!(free.by_addr.len(), free.by_size.len());
                assert_eq!(
                    live_words + free.total_words() + (POOL_WORDS - end),
                    POOL_WORDS
                );
                let mut prev_end = None;
                for (&f, &w) in &free.by_addr {
                    assert!(w > 0 && f + w < end);
                    if let Some(pe) = prev_end {
                        assert!(pe < f, "adjacent spans not coalesced at {pe}..{f}");
                    }
                    prev_end = Some(f + w);
                }
            }
        }
        // Free every remaining allocation in shuffled order.
        while !live.is_empty() {
            let idx = (next() as usize) % live.len();
            let (first, words) = live.swap_remove(idx);
            free_place(&mut free, &mut end, first, words);
            live_words -= words;
        }
        assert_eq!(live_words, 0);
        assert!(free.is_empty(), "all spans coalesced back into end");
        assert_eq!(free.total_words(), 0);
        assert_eq!(
            end, 0,
            "pool returned to [0, pool_words) with 0 leaked words"
        );
        assert_eq!(
            alloc_place(&mut free, &mut end, POOL_WORDS, POOL_WORDS),
            Some(0)
        );
    }

    /// Plan 0149 Phase 5: `Store` caps word offsets below `1 << 30` (`4 GiB`) so `TABLE_FIRST`'s
    /// 30-bit word offset never wraps into `TABLE_COARSE` / `TABLE_FADING`.
    #[test]
    fn store_caps_capacity_below_table_first_30_bit_limit() {
        for asked in [1u64 << 32, (1u64 << 32) + 4096, u64::MAX] {
            let s = Store::new(asked);
            assert_eq!(s.capacity(), MAX_STORE_BYTES, "asked={asked}");
            assert!(s.capacity() < (1u64 << 32));
            let words = s.capacity() / 4;
            assert!(words < (1u64 << 30));
            assert_eq!(words, u64::from(TABLE_FIRST));
            let (mut free, mut end) = (FreeTree::default(), words - 16);
            let first = alloc_place(&mut free, &mut end, 16, words).expect("fits at top");
            assert!(first < (1u64 << 30));
            assert_eq!(
                u64::from(s.table_value(ChunkCoord([0, 0, 0]), first) & TABLE_FIRST),
                first
            );
            assert_eq!(
                alloc_place(&mut free, &mut end, 1, words),
                None,
                "refuses allocation past 30-bit TABLE_FIRST cap"
            );
        }
    }
}
