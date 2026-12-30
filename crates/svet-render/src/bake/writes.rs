//! Write lists (ADR-0083): the store's buffer writes as the bake half makes them, applied by the
//! render half once a frame, whole or not at all, under a byte cap.
//!
//! A **unit** is the writes that must land in one frame together: a block's words with its table
//! word, a fade's shown words with the block they show, an eviction's table word with its
//! summaries. A list holds whole units. Lists are applied in the order they were made, so a later
//! write of a word always lands after an earlier one. An edit's list (a dig's sky-stale marks,
//! its held and provisional blocks) is never carried: it is applied in the frame it reaches the
//! render half, and every list made before it goes with it, whatever the frame's cap. A unit
//! over the maker's cap (a window move's header and tables) is a list of its own, `whole`: it
//! waits its turn like a landing's, and the frame it reaches the front applies it alone, whatever
//! its size, carrying nothing made before it past the cap (ADR-0083).

use std::collections::VecDeque;

/// One buffer write into the pool: its byte offset, its bytes, and its kind ([`super::W_POOL`]
/// and its neighbours) for the step's byte tally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Write {
    pub(crate) offset: u64,
    pub(crate) data: Vec<u8>,
    pub(crate) kind: usize,
    /// The chunk whose fade stamp `data` holds, and where ([`Landing`]).
    pub(crate) landing: Option<Landing>,
}

/// A block write's fade stamp (`FADE_AT`, ADR-0108): its chunk, the word's index into the
/// write's data (in words), and what the render half does with it ([`Stamp`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Landing {
    pub(crate) chunk: [i32; 3],
    pub(crate) at: usize,
    pub(crate) stamp: Stamp,
}

/// What [`Lists::apply`] does at a write's [`Landing`] word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stamp {
    /// A block that starts a fade in the light pass: the render half writes the frame its list
    /// is applied in, plus one, there, so the fade starts at the frame the block is first read,
    /// and reports the word for the bake half's copy.
    Start,
    /// Another write of a block's words (a shown block, a dig's stale marks): it carries the
    /// bake half's copy of the word, which is stale until the word written reaches it, so the
    /// render half writes its own word there until then, at the place it stamped.
    Keep,
    /// A block placed with no fade, or a fade's end: written as made, and the render half
    /// forgets the chunk's stamp.
    End,
}

/// A stamp the render half wrote: the chunk, its block's first word and the word.
pub(crate) type Stamped = ([i32; 3], u64, u32);

/// Ordered writes the render half applies whole in one frame.
#[derive(Clone, Debug, Default)]
pub(crate) struct WriteList {
    /// The newest message's frame the bake half had read when it made the list
    /// ([`super::FrameMessage::frame`]).
    pub(crate) frame: u64,
    pub(crate) writes: Vec<Write>,
    pub(crate) bytes: usize,
    /// An edit's list: never carried; the lists made before it are applied with it.
    pub(crate) edit: bool,
    /// A unit over the maker's cap sent as a list of its own ([`ListMaker::force`]): applied in
    /// order, alone in a frame when it is over the frame's cap.
    pub(crate) whole: bool,
}

impl WriteList {
    pub(crate) fn is_empty(&self) -> bool {
        self.writes.is_empty()
    }
}

/// Where the render half's writes go: the queue and the pool in the frame, a recorder in a test.
pub(crate) trait Applier {
    fn write(&mut self, offset: u64, data: &[u8], kind: usize);
}

/// A [`WriteList`] over the frame's cap: refused at its making, never split.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OverCap {
    pub(crate) bytes: usize,
    pub(crate) cap: usize,
}

/// The bake half's list maker: units appended whole, a list closed when the next unit would
/// take it over the cap, and the lists given in the order they were made. With no cap
/// (lockstep's default) a step makes one list, or up to three around an edit.
#[derive(Debug, Default)]
pub(crate) struct ListMaker {
    pub(crate) cap: Option<usize>,
    /// The message's frame the lists are named by ([`WriteList::frame`]).
    pub(crate) frame: u64,
    /// The unit being written ([`ListMaker::seal`] closes it).
    unit: Vec<Write>,
    unit_bytes: usize,
    /// The open list: the landings', or the edit's while [`ListMaker::editing`] (one list,
    /// whatever its size).
    current: WriteList,
    pub(crate) done: Vec<WriteList>,
    /// Whether writes go to an edit's list or to the landings'. A unit sealed after it changes
    /// closes the open list first, so the edit's list sits between the landings made before
    /// and after it.
    pub(crate) editing: bool,
    /// Units over the cap the maker refused (a block larger than a frame's cap, a window move's
    /// tables), kept for the caller: [`ListMaker::force`] sends each as a list of its own.
    pub(crate) refused: Vec<Vec<Write>>,
}

impl ListMaker {
    pub(crate) fn new(cap: Option<usize>, frame: u64) -> Self {
        Self {
            cap,
            frame,
            ..Self::default()
        }
    }

    /// Appends one write to the open unit.
    pub(crate) fn push(&mut self, w: Write) {
        self.unit_bytes += w.data.len();
        self.unit.push(w);
    }

    /// Closes the open unit: an edit's joins the edit's list; a landing's joins the current list,
    /// which is closed first if the unit would take it over the cap. A unit alone over the cap
    /// is refused ([`OverCap`]) and kept in [`ListMaker::refused`]; never split.
    pub(crate) fn seal(&mut self) -> Result<(), OverCap> {
        if self.unit.is_empty() {
            return Ok(());
        }
        let bytes = std::mem::take(&mut self.unit_bytes);
        let unit = std::mem::take(&mut self.unit);
        if self.editing != self.current.edit {
            self.close();
        }
        if !self.editing
            && let Some(cap) = self.cap
        {
            if bytes > cap {
                self.refused.push(unit);
                return Err(OverCap { bytes, cap });
            }
            if self.current.bytes + bytes > cap {
                self.close();
            }
        }
        self.current.bytes += bytes;
        self.current.writes.extend(unit);
        Ok(())
    }

    /// Sends the refused units whole, each as a list of its own in its place in the order (the
    /// store's books already hold them, so they cannot drop), flagged [`WriteList::whole`].
    pub(crate) fn force(&mut self) {
        for unit in std::mem::take(&mut self.refused) {
            self.close();
            self.current.bytes = unit.iter().map(|w| w.data.len()).sum::<usize>();
            self.current.writes = unit;
            self.current.edit = false;
            self.current.whole = true;
            self.close();
        }
    }

    fn close(&mut self) {
        if !self.current.is_empty() {
            let mut l = std::mem::take(&mut self.current);
            l.frame = self.frame;
            self.done.push(l);
        }
        self.current.edit = self.editing;
    }

    /// The step's lists in the order made: the landings before an edit, the edit's (flagged),
    /// the landings after, a whole unit's in its place.
    pub(crate) fn finish(&mut self) -> Vec<WriteList> {
        // An unsealed unit is a caller's slip; it is sealed whole here rather than lost.
        if self.seal().is_err() {
            self.force();
        }
        self.close();
        self.editing = false;
        self.current.edit = false;
        std::mem::take(&mut self.done)
    }
}

/// The render half's lists waiting to apply, in the order they were made.
#[derive(Debug, Default)]
pub(crate) struct Lists {
    /// Bytes a frame applies at most; `None` applies every list the frame it arrives.
    pub(crate) cap: Option<usize>,
    pub(crate) waiting: VecDeque<WriteList>,
    /// The bytes the last [`Lists::apply`] applied over its cap: an edit's list and the lists
    /// made before it go whatever the cap, and so does a front list over it applied alone (0
    /// within it).
    pub(crate) over: usize,
    /// The stamps written that the bake half's copy may not hold yet, by chunk: the block's
    /// first word, the word, and the message's frame that carried it to the bake half (`None`:
    /// not sent yet).
    pub(crate) unconfirmed: std::collections::HashMap<[i32; 3], (u64, u32, Option<u64>)>,
    /// The newest message's frame a list applied so far was made from ([`WriteList::frame`]).
    pub(crate) newest: u64,
    /// Every [`Lists::apply`] so far, summed, and what waits after the last (a reading; the
    /// caller takes a frame's share of the sums as the difference across its call).
    pub(crate) applied: ListsApplied,
}

/// The write lists `Lists::apply` applied, summed over its calls, and the lists waiting after
/// the last call (a reading, `crate::LightStore::bake_lists_applied`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListsApplied {
    /// The store's writes, one a block, table word or summary.
    pub writes: u64,
    /// The applier's calls (`queue.write_buffer` in the frame) they were applied in.
    pub calls: u64,
    /// The bytes those calls wrote.
    pub bytes: u64,
    /// The lists applied, and of them the units over the maker's cap sent whole, and the
    /// largest of those in bytes.
    pub lists: u64,
    /// Of the lists, the units over the maker's cap sent whole.
    pub whole: u64,
    /// The largest unit sent whole, in bytes.
    pub whole_max: u64,
    /// The calls to `Lists::apply`: one a frame with the bake thread on.
    pub frames: u64,
    /// Lists applied in a later frame than the first they could have been, summed a frame
    /// (a list waiting three frames counts three).
    pub carried: u64,
    /// The lists and bytes waiting after the last call, and the most bytes waiting after any.
    pub waiting_lists: u64,
    /// The bytes waiting after the last call.
    pub waiting_bytes: u64,
    /// The most bytes waiting after any call.
    pub waiting_max: u64,
}

impl Lists {
    /// Takes a step's lists, in the order given, whatever their size: a list over the frame's cap
    /// (a whole unit's, or any list under a cap set below the maker's) applies alone in a frame.
    pub(crate) fn take(&mut self, lists: Vec<WriteList>) {
        self.waiting.extend(lists);
    }

    /// Applies whole lists in order: every list up to and with the last edit's list waiting,
    /// whatever the cap; then the front list, whatever its size, when the frame has applied none;
    /// then lists while the next fits in what the cap leaves. `frame` is the shader's frame of
    /// the frame applying them: a [`Stamp::Start`] word reads `frame + 1`. Returns the bytes
    /// applied and the stamps written; [`Lists::over`] reads the bytes past the cap.
    pub(crate) fn apply(&mut self, frame: u64, out: &mut dyn Applier) -> (usize, Vec<Stamped>) {
        let mut bytes = 0usize;
        let mut landed = Vec::new();
        // The lists that go whatever the cap: up to and with the last edit's.
        let mut forced = self
            .waiting
            .iter()
            .rposition(|l| l.edit)
            .map_or(0, |k| k + 1);
        let mut first = true;
        while let Some(l) = self.waiting.front() {
            let fits = forced > 0 || first || self.cap.is_none_or(|cap| bytes + l.bytes <= cap);
            if !fits {
                break;
            }
            forced = forced.saturating_sub(1);
            first = false;
            let l = self.waiting.pop_front().expect("front above");
            bytes += l.bytes;
            self.newest = self.newest.max(l.frame);
            // The bake half had read the words sent up to the list's message.
            self.unconfirmed
                .retain(|_, (_, _, sent)| sent.is_none_or(|f| f > l.frame));
            let a = &mut self.applied;
            a.writes += l.writes.len() as u64;
            a.bytes += l.bytes as u64;
            a.lists += 1;
            if l.whole {
                a.whole += 1;
                a.whole_max = a.whole_max.max(l.bytes as u64);
            }
            a.calls += apply_list(l, frame, out, &mut landed, &mut self.unconfirmed);
        }
        self.over = self.cap.map_or(0, |cap| bytes.saturating_sub(cap));
        let a = &mut self.applied;
        a.frames += 1;
        a.carried += self.waiting.len() as u64;
        a.waiting_lists = self.waiting.len() as u64;
        a.waiting_bytes = self.waiting.iter().map(|l| l.bytes as u64).sum();
        a.waiting_max = a.waiting_max.max(a.waiting_bytes);
        (bytes, landed)
    }

    /// The stamps not sent to the bake half, for the message of `frame`
    /// ([`super::FrameMessage::landed`]).
    pub(crate) fn report(&mut self, frame: u64) -> Vec<Stamped> {
        let mut out = Vec::new();
        for (c, (first, w, sent)) in &mut self.unconfirmed {
            if sent.is_none() {
                *sent = Some(frame);
                out.push((*c, *first, *w));
            }
        }
        out.sort_unstable();
        out
    }

    /// Every word written is in the bake half's copy (lockstep: the step takes them at apply).
    pub(crate) fn confirm_all(&mut self) {
        self.unconfirmed.clear();
    }
}

fn apply_list(
    l: WriteList,
    frame: u64,
    out: &mut dyn Applier,
    landed: &mut Vec<Stamped>,
    unconfirmed: &mut std::collections::HashMap<[i32; 3], (u64, u32, Option<u64>)>,
) -> u64 {
    let mut calls = 0;
    // The shader's frame is a wrapping `u32` (`Params.frame`). A stamp of 0 reads as no fade:
    // the list applied at frame `u32::MAX` is stamped 1, a fade one frame shorter.
    let word = (frame as u32).wrapping_add(1).max(1);
    for mut w in l.writes {
        if let Some(Landing { chunk, at, stamp }) = w.landing {
            // A stamped write is a block's words from its first.
            let first = w.offset / 4;
            let put = match stamp {
                Stamp::Start => {
                    landed.push((chunk, first, word));
                    unconfirmed.insert(chunk, (first, word, None));
                    Some(word)
                }
                Stamp::Keep => unconfirmed
                    .get(&chunk)
                    .filter(|u| u.0 == first)
                    .map(|u| u.1),
                Stamp::End => {
                    unconfirmed.remove(&chunk);
                    None
                }
            };
            if let Some(v) = put
                && let Some(d) = w.data.get_mut(at * 4..at * 4 + 4)
            {
                d.copy_from_slice(&v.to_le_bytes());
            }
        }
        out.write(w.offset, &w.data, w.kind);
        calls += 1;
    }
    calls
}

#[derive(Default)]
struct PoolHeadInner {
    words: [u32; 13],
    /// Chunk-table indices (`0..table_len`) whose GPU word currently carries [`super::TABLE_FADING`].
    fading_slots: std::collections::HashSet<u32>,
}

/// CPU mirror of the light store's 13-word header (`STORE_ORIGIN`, `STORE_SIZE`, `STORE_FLAGS`)
/// and active [`super::TABLE_FADING`] chunk-table entries as currently applied to `baked.pool`,
/// so `Params` supplies `StoreHead` as a uniform (Plan 0149 Phase 2) and
/// `Frame::temporal_pipeline` dispatches `STORE_FADING = false` whenever zero blocks are fading
/// (Plan 0110 Phase 1).
pub(crate) struct PoolHead {
    inner: std::sync::Mutex<PoolHeadInner>,
    /// Byte offset just past the chunk table (`(STORE_TABLE + table_len) * 4`); writes at or
    /// past this offset touch only block payloads or parent summaries and skip the lock.
    table_end_byte: std::sync::atomic::AtomicU64,
    has_fading: std::sync::atomic::AtomicBool,
}

impl Default for PoolHead {
    fn default() -> Self {
        Self {
            inner: std::sync::Mutex::new(PoolHeadInner::default()),
            table_end_byte: std::sync::atomic::AtomicU64::new(super::STORE_TABLE * 4),
            has_fading: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl PoolHead {
    const HEAD_BYTES: u64 = 13 * 4;
    const TABLE_START_BYTE: u64 = super::STORE_TABLE * 4;

    /// Resets the mirrored header and fading set when a fresh zeroed pool buffer is created.
    pub(crate) fn clear(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.words = [0; 13];
        inner.fading_slots.clear();
        self.table_end_byte
            .store(Self::TABLE_START_BYTE, std::sync::atomic::Ordering::Release);
        self.has_fading
            .store(false, std::sync::atomic::Ordering::Release);
    }

    /// Whether any chunk-table word currently in `baked.pool` carries [`super::TABLE_FADING`].
    pub(crate) fn has_fading(&self) -> bool {
        self.has_fading.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Mirrors any bytes of a pool write overlapping the 13-word header (`0..52`) or the chunk
    /// table (`STORE_TABLE * 4 .. table_end_byte`).
    pub(crate) fn mirror(&self, offset: u64, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let table_end = self
            .table_end_byte
            .load(std::sync::atomic::Ordering::Acquire);
        if offset >= table_end {
            return;
        }
        let end = offset + data.len() as u64;
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if offset < Self::HEAD_BYTES {
            let head_end = end.min(Self::HEAD_BYTES);
            let dst = bytemuck::cast_slice_mut::<u32, u8>(&mut inner.words);
            dst[offset as usize..head_end as usize]
                .copy_from_slice(&data[..(head_end - offset) as usize]);
        }
        let table_words = u64::from(inner.words[8])
            .saturating_mul(u64::from(inner.words[9]))
            .saturating_mul(u64::from(inner.words[10]));
        let new_table_end = Self::TABLE_START_BYTE.saturating_add(table_words.saturating_mul(4));
        self.table_end_byte
            .store(new_table_end, std::sync::atomic::Ordering::Release);

        let lo = offset.max(Self::TABLE_START_BYTE);
        let hi = end.min(new_table_end);
        if lo < hi {
            if offset <= Self::TABLE_START_BYTE && end >= new_table_end {
                inner.fading_slots.clear();
            }
            // Round to aligned 4-byte chunk-table words inside `[lo, hi)`.
            let first_word_byte =
                (lo - Self::TABLE_START_BYTE).div_ceil(4) * 4 + Self::TABLE_START_BYTE;
            let last_word_byte = ((hi - Self::TABLE_START_BYTE) / 4) * 4 + Self::TABLE_START_BYTE;
            if first_word_byte < last_word_byte {
                let start_idx = ((first_word_byte - Self::TABLE_START_BYTE) / 4) as u32;
                let bytes =
                    &data[(first_word_byte - offset) as usize..(last_word_byte - offset) as usize];
                for (i, chunk) in bytes.chunks_exact(4).enumerate() {
                    let word = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                    let idx = start_idx + i as u32;
                    if word & super::TABLE_FADING != 0 {
                        inner.fading_slots.insert(idx);
                    } else {
                        inner.fading_slots.remove(&idx);
                    }
                }
            }
        } else if new_table_end < table_end {
            inner
                .fading_slots
                .retain(|&idx| u64::from(idx) < table_words);
        }
        self.has_fading.store(
            !inner.fading_slots.is_empty(),
            std::sync::atomic::Ordering::Release,
        );
    }

    /// `(store_origin, store_size)` for `Params`: `origin` in `xyz` with cell shift (`2` or `3`)
    /// in `w`, and `size` in `xyz` (`w = 0`).
    pub(crate) fn params_words(&self) -> ([i32; 4], [i32; 4]) {
        let w = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .words;
        let shift = if (w[super::STORE_FLAGS as usize] & 2) != 0 {
            2
        } else {
            3
        };
        (
            [w[4] as i32, w[5] as i32, w[6] as i32, shift],
            [w[8] as i32, w[9] as i32, w[10] as i32, 0],
        )
    }
}

/// The frame's applier: `wgpu` writes into the pool, tallied as the step's `render` share.
pub(crate) struct PoolApplier<'a> {
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) pool: &'a wgpu::Buffer,
    pub(crate) head: &'a PoolHead,
}

impl Applier for PoolApplier<'_> {
    fn write(&mut self, offset: u64, data: &[u8], kind: usize) {
        self.head.mirror(offset, data);
        super::write(self.queue, self.pool, offset, data, kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `PoolHead` mirrors full header, `rewindow` (offset 12) and `STORE_FLAGS` (offset 48)
    /// writes into `Params::store_origin` and `Params::store_size`, ignoring writes past word 12.
    #[test]
    fn pool_head_mirrors_header_and_flags_writes() {
        let head = PoolHead::default();
        assert_eq!(head.params_words(), ([0, 0, 0, 3], [0, 0, 0, 0]));
        let mut hdr = [0u32; 16];
        hdr[4] = (-2i32) as u32;
        hdr[5] = 3;
        hdr[6] = (-1i32) as u32;
        hdr[8] = 5;
        hdr[9] = 6;
        hdr[10] = 7;
        hdr[12] = 2; // cell shift 2 (4-voxel cells)
        head.mirror(0, bytemuck::cast_slice(&hdr));
        assert_eq!(head.params_words(), ([-2, 3, -1, 2], [5, 6, 7, 0]));
        // Partial rewindow write starting at offset 12 (word 3) updates origin/size/flags.
        hdr[4] = 10;
        hdr[12] = 0; // cell shift 3 (8-voxel bricks)
        head.mirror(12, bytemuck::cast_slice(&hdr[3..]));
        assert_eq!(head.params_words(), ([10, 3, -1, 3], [5, 6, 7, 0]));
        // Single-word flags update at STORE_FLAGS * 4 = 48.
        let flags = 2u32;
        head.mirror(crate::bake::STORE_FLAGS * 4, bytemuck::bytes_of(&flags));
        assert_eq!(head.params_words(), ([10, 3, -1, 2], [5, 6, 7, 0]));
        // Write past header is ignored for params_words; clear resets to zero / shift 3.
        head.mirror(52, &[0xFF; 16]);
        assert_eq!(head.params_words(), ([10, 3, -1, 2], [5, 6, 7, 0]));
        head.clear();
        assert_eq!(head.params_words(), ([0, 0, 0, 3], [0, 0, 0, 0]));
        assert!(!head.has_fading());
    }

    /// `PoolHead::has_fading` mirrors `TABLE_FADING` bits across reset, single-slot table writes,
    /// `end_fade`, rewindow and clear (Plan 0110 Phase 1).
    #[test]
    fn pool_head_tracks_table_fading_writes() {
        let head = PoolHead::default();
        assert!(!head.has_fading());
        let table_start = crate::bake::STORE_TABLE as usize;
        let mut reset_hdr = vec![0u32; table_start + 8];
        reset_hdr[8] = 2;
        reset_hdr[9] = 2;
        reset_hdr[10] = 2;
        head.mirror(0, bytemuck::cast_slice(&reset_hdr));
        assert!(!head.has_fading());

        // Single-word table writes set and clear `TABLE_FADING`.
        let fading_w = 1024u32 | crate::bake::TABLE_FADING;
        let steady_w = 1024u32;
        head.mirror((table_start as u64 + 2) * 4, bytemuck::bytes_of(&fading_w));
        assert!(head.has_fading());
        head.mirror((table_start as u64 + 5) * 4, bytemuck::bytes_of(&fading_w));
        assert!(head.has_fading());
        // Clearing one slot leaves the other active.
        head.mirror((table_start as u64 + 2) * 4, bytemuck::bytes_of(&steady_w));
        assert!(head.has_fading());
        // Block payload write past the chunk table does not alter fading state.
        head.mirror((table_start as u64 + 16) * 4, bytemuck::bytes_of(&fading_w));
        assert!(head.has_fading());
        // Clearing the last fading slot returns to steady state.
        head.mirror((table_start as u64 + 5) * 4, bytemuck::bytes_of(&0u32));
        assert!(!head.has_fading());

        // Rewindow write at offset 12 carrying a fading block enables `has_fading`, and a
        // subsequent clean rewindow clears it.
        let mut rewin = reset_hdr.clone();
        rewin[table_start + 3] = fading_w;
        head.mirror(12, bytemuck::cast_slice(&rewin[3..]));
        assert!(head.has_fading());
        rewin[table_start + 3] = steady_w;
        head.mirror(12, bytemuck::cast_slice(&rewin[3..]));
        assert!(!head.has_fading());
    }

    /// Records every write with the frame it was applied in.
    #[derive(Default)]
    struct Recorder {
        frame: u64,
        log: Vec<(u64, u64, usize)>,
    }

    impl Applier for Recorder {
        fn write(&mut self, offset: u64, data: &[u8], _kind: usize) {
            self.log.push((self.frame, offset, data.len()));
        }
    }

    /// A landing as the store makes it: a block's words, then its table word.
    fn landing(m: &mut ListMaker, block_at: u64, block_bytes: usize, table_at: u64) {
        m.push(Write {
            offset: block_at,
            data: vec![0; block_bytes],
            kind: 0,
            landing: None,
        });
        m.push(Write {
            offset: table_at,
            data: vec![0; 4],
            kind: 1,
            landing: None,
        });
        m.seal().expect("under the cap");
    }

    /// Done when (1) of Plan 0099 Phase 2: three lists of about 40 KiB under a 64 KiB cap apply
    /// one a frame over three frames, in order; no frame holds a block's words without its
    /// table word; a single unit over the cap is refused at its making, not split. A list over
    /// the frame's cap is taken at the render half's door and applied alone, in a frame of its
    /// own.
    #[test]
    fn a_landing_is_applied_whole_or_not_at_all() {
        const KIB: usize = 1024;
        let cap = 64 * KIB;
        let mut m = ListMaker::new(Some(cap), 1);
        // Three landings of 40 KiB with their table words: each its own list under 64 KiB.
        for (k, at) in [(0u64, 100_000u64), (1, 200_000), (2, 300_000)] {
            landing(&mut m, at, 40 * KIB - 4, 16 + k * 4);
        }
        let lists = m.finish();
        assert_eq!(lists.len(), 3);
        assert!(lists.iter().all(|l| l.bytes == 40 * KIB && !l.edit));
        let mut q = Lists {
            cap: Some(cap),
            ..Lists::default()
        };
        q.take(lists);
        let mut rec = Recorder::default();
        for frame in 1..=4 {
            rec.frame = frame;
            let (bytes, _) = q.apply(frame, &mut rec);
            assert!(bytes <= cap, "frame {frame} applied {bytes} bytes");
        }
        // One list a frame, in order: block then its table word, in the same frame.
        let expect = [
            (1, 100_000, 40 * KIB - 4),
            (1, 16, 4),
            (2, 200_000, 40 * KIB - 4),
            (2, 20, 4),
            (3, 300_000, 40 * KIB - 4),
            (3, 24, 4),
        ];
        assert_eq!(rec.log, expect.map(|(f, o, n)| (f as u64, o as u64, n)));
        for f in 1..=3u64 {
            let blocks = rec.log.iter().filter(|e| e.0 == f && e.2 > 4).count();
            let tables = rec.log.iter().filter(|e| e.0 == f && e.2 == 4).count();
            assert_eq!(blocks, tables, "frame {f}: a block without its table word");
        }
        // A single unit over the cap is refused when it is made, not split across lists.
        let mut m = ListMaker::new(Some(cap), 2);
        m.push(Write {
            offset: 0,
            data: vec![0; 70 * KIB],
            kind: 0,
            landing: None,
        });
        assert_eq!(
            m.seal(),
            Err(OverCap {
                bytes: 70 * KIB,
                cap
            })
        );
        assert!(m.finish().is_empty());
        // A 70 KiB landing list is taken at the render half's door; it applies alone in frame
        // 5, 6 KiB over the cap, and the 10 KiB list behind it waits to frame 6.
        let list = |offset: u64, bytes: usize| WriteList {
            frame: 3,
            writes: vec![Write {
                offset,
                data: vec![0; bytes],
                kind: 0,
                landing: None,
            }],
            bytes,
            edit: false,
            whole: false,
        };
        q.take(vec![list(500_000, 70 * KIB), list(600_000, 10 * KIB)]);
        rec.frame = 5;
        let (bytes, _) = q.apply(5, &mut rec);
        assert_eq!((bytes, q.over, q.waiting.len()), (70 * KIB, 6 * KIB, 1));
        rec.frame = 6;
        let (bytes, _) = q.apply(6, &mut rec);
        assert_eq!((bytes, q.over, q.waiting.len()), (10 * KIB, 0, 0));
        assert_eq!(
            rec.log[6..],
            [(5, 500_000, 70 * KIB), (6, 600_000, 10 * KIB)]
        );
    }

    /// Done when (1) of Plan 0111 Phase 6e': a whole list of 1.5 times the cap, taken behind two
    /// landing lists under it and ahead of a third: frame 1 applies the two (none over the
    /// cap), frame 2 the whole list alone, frame 3 the third. The reading counts the lists, the
    /// whole one, the bytes waiting after each frame and the lists carried.
    #[test]
    fn a_whole_list_over_the_cap_applies_alone_in_its_turn() {
        let cap = 1000;
        let block = |offset: u64, bytes: usize| words_at(offset, &vec![7; bytes / 4], 0);
        let mut m = ListMaker::new(Some(cap), 4);
        for (at, bytes) in [(10_000, 400), (20_000, 400)] {
            m.push(block(at, bytes));
            m.seal().expect("under the cap");
        }
        m.push(block(30_000, 1500));
        assert_eq!(m.seal(), Err(OverCap { bytes: 1500, cap }));
        m.force();
        m.push(block(40_000, 400));
        m.seal().expect("under the cap");
        let lists = m.finish();
        let shape: Vec<(bool, bool, usize)> =
            lists.iter().map(|l| (l.edit, l.whole, l.bytes)).collect();
        assert_eq!(
            shape,
            [
                (false, false, 800),
                (false, true, 1500),
                (false, false, 400)
            ],
            "the two landings share a list; the whole unit is its own, not an edit's"
        );
        // Lists as the render half takes them: the landings one a list.
        let mut q = Lists {
            cap: Some(cap),
            ..Lists::default()
        };
        let mut split = lists.into_iter();
        let first = split.next().expect("the landings' list");
        for w in first.writes {
            q.take(vec![WriteList {
                frame: 4,
                bytes: w.data.len(),
                writes: vec![w],
                edit: false,
                whole: false,
            }]);
        }
        q.take(split.collect());
        let mut rec = Recorder::default();
        let mut frames = Vec::new();
        for frame in 1..=3 {
            rec.frame = frame;
            let (bytes, _) = q.apply(frame, &mut rec);
            frames.push((bytes, q.over, q.applied.waiting_bytes));
        }
        assert_eq!(
            frames,
            [(800, 0, 1900), (1500, 500, 400), (400, 0, 0)],
            "(bytes applied, over the cap, waiting) by frame"
        );
        assert_eq!(
            rec.log,
            [
                (1, 10_000, 400),
                (1, 20_000, 400),
                (2, 30_000, 1500),
                (3, 40_000, 400)
            ]
        );
        let a = q.applied;
        assert_eq!(
            (
                a.lists,
                a.whole,
                a.whole_max,
                a.frames,
                a.carried,
                a.waiting_max
            ),
            (4, 1, 1500, 3, 3, 1900),
            "two waiting after frame 1 and one after frame 2 make 3 carried"
        );
    }

    /// Done when (9) of Plan 0099 Phase 2: a first block whose list was made at frame 5 and
    /// applied at frame 7 holds 8 at its landing word; the word is reported for the bake half's
    /// copy, which a later refinement keeps.
    #[test]
    fn a_first_blocks_landing_word_is_the_frame_it_is_applied_in() {
        let mut m = ListMaker::new(None, 5);
        m.push(Write {
            offset: 400,
            // Word 2 is the landing word, made at frame 5 as 6.
            data: [0u32, 0, 6, 0]
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect(),
            kind: 0,
            landing: Some(Landing {
                chunk: [1, 2, 3],
                at: 2,
                stamp: Stamp::Start,
            }),
        });
        m.seal().expect("no cap");
        let mut q = Lists::default();
        q.take(m.finish());
        struct Words(Vec<u32>);
        impl Applier for Words {
            fn write(&mut self, _offset: u64, data: &[u8], _kind: usize) {
                self.0 = bytemuck::pod_collect_to_vec(data);
            }
        }
        let mut w = Words(Vec::new());
        // Made at frame 5, first applied at frame 7 (the render half did not apply at 5 or 6).
        let (_, landed) = q.apply(7, &mut w);
        assert_eq!(w.0, vec![0, 0, 8, 0]);
        assert_eq!(landed, vec![([1, 2, 3], 100, 8)]);
        // A refinement keeps its block's word: its write carries no landing mark, so the word
        // the bake half copied from the patched block (8) is what it writes at frame 9.
        let mut m = ListMaker::new(None, 9);
        m.push(Write {
            offset: 400,
            data: [0u32, 0, 8, 1]
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect(),
            kind: 0,
            landing: None,
        });
        m.seal().expect("no cap");
        q.take(m.finish());
        let (_, landed) = q.apply(9, &mut w);
        assert_eq!(w.0[2], 8);
        assert!(landed.is_empty());
    }

    /// A byte-addressed pool the writes land in, in the order applied.
    #[derive(Default)]
    struct Pool(Vec<u8>);

    impl Applier for Pool {
        fn write(&mut self, offset: u64, data: &[u8], _kind: usize) {
            let at = offset as usize;
            if self.0.len() < at + data.len() {
                self.0.resize(at + data.len(), 0);
            }
            self.0[at..at + data.len()].copy_from_slice(data);
        }
    }

    impl Pool {
        fn word(&self, at: u64) -> u32 {
            let at = at as usize;
            u32::from_le_bytes(self.0[at..at + 4].try_into().expect("4 bytes"))
        }
    }

    /// A write of `words` at byte `offset`.
    fn words_at(offset: u64, words: &[u32], kind: usize) -> Write {
        Write {
            offset,
            data: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
            kind,
            landing: None,
        }
    }

    /// One unit's list made from message `frame`: a landing's, or an edit's when `edit`.
    fn made(frame: u64, edit: bool, unit: Vec<Write>) -> Vec<WriteList> {
        let mut m = ListMaker::new(Some(1 << 20), frame);
        m.editing = edit;
        for w in unit {
            m.push(w);
        }
        m.seal().expect("under the maker's cap");
        m.finish()
    }

    /// A list of `bytes` with no writes: what the cap counts.
    fn sized(frame: u64, bytes: usize, edit: bool) -> WriteList {
        WriteList {
            frame,
            writes: vec![],
            bytes,
            edit,
            whole: false,
        }
    }

    /// The edit's list and the two landings made before it apply in its frame whatever the cap
    /// (660 bytes over a cap of 100); the landing made after it waits.
    #[test]
    fn an_edit_list_is_never_carried() {
        let cap = 100;
        let mut q = Lists {
            cap: Some(cap),
            ..Lists::default()
        };
        q.take(vec![sized(1, 80, false), sized(1, 80, false)]);
        q.take(vec![sized(2, 500, true), sized(2, 80, false)]);
        let mut rec = Recorder::default();
        let (bytes, _) = q.apply(2, &mut rec);
        assert_eq!(bytes, 660, "the two landings ahead and the edit's 500");
        assert_eq!(q.over, 560);
        assert_eq!(q.waiting.len(), 1, "none behind it");
        let (bytes, _) = q.apply(3, &mut rec);
        assert_eq!(bytes, 80);
        assert_eq!(q.over, 0);
    }

    /// Done when (1) of Plan 0099 Phase 3c (the recording applier). A fade's show of a chunk's
    /// place made from message 5 and an edit's held block at the same place made from message
    /// 6, taken in one frame under a cap that fits neither: the place holds the edit's block.
    /// A landing (block at P, table word to P) from message 5 and the edit's block at Q with
    /// its table word: the table reads Q. 2 MiB of landings ahead of the edit under a 1 MiB
    /// cap: all applied in that frame, 1 MiB over; two landings made after the edit wait.
    #[test]
    fn an_edits_list_lands_after_the_writes_made_before_it() {
        const P: u64 = 4096;
        const Q: u64 = 8192;
        const TABLE: u64 = 64;
        let shown = [7u32; 16];
        let held = [9u32; 16];
        let mut q = Lists {
            cap: Some(68),
            ..Lists::default()
        };
        q.take(made(5, false, vec![words_at(P, &shown, 0)]));
        q.take(made(6, true, vec![words_at(P, &held, 0)]));
        let mut pool = Pool::default();
        q.apply(7, &mut pool);
        assert!(q.waiting.is_empty(), "both in the edit's frame");
        assert_eq!(pool.word(P), 9, "the place holds the edit's block");
        assert_eq!(pool.word(P + 60), 9);

        // A landing pointing the table at P, then the edit's block at Q pointing it at Q.
        let mut q = Lists {
            cap: Some(68),
            ..Lists::default()
        };
        let p_word = u32::try_from(P / 4).expect("small");
        let q_word = u32::try_from(Q / 4).expect("small");
        q.take(made(
            5,
            false,
            vec![words_at(P, &shown, 0), words_at(TABLE, &[p_word], 1)],
        ));
        q.take(made(
            6,
            true,
            vec![words_at(Q, &held, 0), words_at(TABLE, &[q_word], 1)],
        ));
        let mut pool = Pool::default();
        q.apply(7, &mut pool);
        assert!(q.waiting.is_empty());
        assert_eq!(pool.word(TABLE), q_word, "the table reads the edit's place");
        assert_eq!(pool.word(Q), 9);

        // 2 MiB of landings ahead of a 512-byte edit under a 1 MiB cap.
        const MIB: usize = 1 << 20;
        let mut q = Lists {
            cap: Some(MIB),
            ..Lists::default()
        };
        let landing = (2 * MIB - 512) / 4;
        q.take((0..4).map(|_| sized(5, landing, false)).collect());
        q.take(vec![sized(6, 512, true)]);
        q.take(vec![sized(7, 100, false)]);
        q.take(vec![sized(8, 100, false)]);
        let mut rec = Recorder::default();
        let (bytes, _) = q.apply(8, &mut rec);
        assert_eq!(bytes, 2 * MIB, "every list up to and with the edit's");
        assert_eq!(q.over, MIB, "1 MiB over the cap");
        assert_eq!(q.waiting.len(), 2, "the landings made after the edit wait");
        let (bytes, _) = q.apply(9, &mut rec);
        assert_eq!((bytes, q.over), (200, 0), "and apply in the next frame");
    }

    /// Done when (2) of Plan 0099 Phase 3c. A table write made before the box, the edit's write
    /// of the same word, a landing after: three lists in that order, the word the edit's. A
    /// unit over the maker's cap after them is sent whole as a list of its own, in its place.
    #[test]
    fn a_steps_lists_keep_the_order_they_were_made() {
        const TABLE: u64 = 64;
        let mut m = ListMaker::new(Some(256), 3);
        m.push(words_at(TABLE, &[1], 1));
        m.seal().expect("under");
        m.editing = true;
        m.push(words_at(TABLE, &[2], 1));
        m.push(words_at(1024, &[2; 8], 0));
        m.seal().expect("an edit's");
        m.editing = false;
        m.push(words_at(2048, &[3; 8], 0));
        m.seal().expect("under");
        m.push(words_at(4096, &[4; 128], 0));
        assert!(m.seal().is_err(), "512 bytes over the 256 cap");
        m.force();
        let lists = m.finish();
        let shape: Vec<(bool, bool, usize)> =
            lists.iter().map(|l| (l.edit, l.whole, l.bytes)).collect();
        assert_eq!(
            shape,
            [
                (false, false, 4),
                (true, false, 36),
                (false, false, 32),
                (false, true, 512)
            ],
            "the order made, the unit over the cap whole in its place"
        );
        let mut q = Lists {
            cap: Some(256),
            ..Lists::default()
        };
        q.take(lists);
        let mut pool = Pool::default();
        let (bytes, _) = q.apply(3, &mut pool);
        assert_eq!(
            bytes, 72,
            "up to the edit's, and the landing after it under the cap"
        );
        assert_eq!(pool.word(TABLE), 2, "the edit's word over the earlier one");
        assert_eq!(pool.word(2048), 3);
        let (bytes, _) = q.apply(4, &mut pool);
        assert_eq!(
            (bytes, q.over),
            (512, 256),
            "the whole unit alone the next frame"
        );
        assert_eq!(pool.word(4096), 4);
    }

    /// Done when (9) of Plan 0099 Phase 3a: a first block's list made from message 5 and a
    /// fade's `show` of that chunk made from message 6 (which carries the bake half's copy of
    /// the word, stale until the word written reaches it), applied in frames 8 and 9: the
    /// landing word reads 9 after each. A list made after the bake half had the word (message
    /// 10 or later, the word sent with message 9) is written as made.
    #[test]
    fn a_fade_ahead_of_its_landing_list_keeps_the_applied_word() {
        const C: [i32; 3] = [4, 0, -1];
        const AT: usize = 1;
        let block = |head: u32, stamp: Stamp| Write {
            offset: 800,
            data: [7u32, head, 7]
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect(),
            kind: 0,
            landing: Some(Landing {
                chunk: C,
                at: AT,
                stamp,
            }),
        };
        let word = |p: &Pool| p.word(804);
        let list = |frame: u64, w: Write| {
            let mut m = ListMaker::new(Some(1 << 20), frame);
            m.push(w);
            m.seal().expect("under the cap");
            m.finish()
        };
        let mut q = Lists {
            cap: Some(1 << 20),
            ..Lists::default()
        };
        // Made from message 5 (the first block, the bake half's guess 6) and 6 (the fade's
        // show, the copy's word still 6).
        q.take(list(5, block(6, Stamp::Start)));
        q.take(list(6, block(6, Stamp::Keep)));
        let mut pool = Pool::default();
        // Frame 8 applies the first; the frame cap lets the second wait to frame 9.
        q.cap = Some(12);
        let (_, landed) = q.apply(8, &mut pool);
        assert_eq!(landed, vec![(C, 200, 9)]);
        assert_eq!(word(&pool), 9, "after frame 8");
        // Frame 9's message carries the word to the bake half; the show made from message 6
        // is applied in frame 9 and keeps 9.
        assert_eq!(q.report(9), vec![(C, 200, 9)]);
        let (_, landed) = q.apply(9, &mut pool);
        assert!(landed.is_empty());
        assert_eq!(word(&pool), 9, "after frame 9");
        // A list made from message 10 read the word: what it carries is written as made.
        q.take(list(10, block(9, Stamp::Keep)));
        q.apply(10, &mut pool);
        assert_eq!(word(&pool), 9);
        assert!(q.unconfirmed.is_empty(), "the word is the bake half's");
        q.take(list(11, block(3, Stamp::Keep)));
        q.apply(11, &mut pool);
        assert_eq!(word(&pool), 3, "a later list's word is the bake half's own");
    }
}
