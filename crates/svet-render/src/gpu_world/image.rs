//! A full chunk's *slot image*: what the mirror writes of the chunk into a new record, made
//! without the mirror (ADR-0056). Per brick its entry word less the slot's unit, per `Full`
//! brick its slot words padded to its bin, the per-bin counts and bytes a new record takes, and
//! the chunk's exposed emitters. The per-brick packing here ([`MaterialFlags::pack_brick`] and
//! the functions under it) is the one the mirror's own upload calls, so an image's words are
//! the upload's words by construction.

use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// A brick's bin in [`SlotImage::bins`] when it takes no slot (a uniform brick).
pub(super) const NO_BIN: u8 = u8::MAX;

/// One clip-record brick's opacity classification for `far_sun.wgsl`'s `record_cell_solid`.
pub(crate) enum ClipBrickMask {
    /// Every cell is air or translucent (`0` pool units, record entry `0`).
    AllEmpty,
    /// Every cell is opaque (`0` pool units, non-zero uniform sentinel `1`).
    AllOpaque,
    /// Mixed opaque/empty brick (`1` pool unit of 16 `u32` mask words = `64 B`).
    Mask([u32; UNIT_WORDS]),
}

/// What [`MaterialFlags::pack_brick`] made of a brick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BrickWords {
    /// No slot: the brick's record entry is this word (its material and translucent bit).
    Uniform(u32),
    /// A slot of bin `bin`, its words in the caller's buffer padded to the bin; the entry is
    /// `FULL_BIT | flag | code << CLASS_SHIFT` and the slot's first unit.
    Slot { flag: u32, code: u32, bin: usize },
}

impl BrickWords {
    /// The record entry without the slot's unit.
    pub(super) fn entry(self) -> u32 {
        match self {
            Self::Uniform(e) => e,
            Self::Slot { flag, code, .. } => FULL_BIT | flag | code << CLASS_SHIFT,
        }
    }
}

impl MaterialFlags {
    /// The units of `p`'s slot ([`slot_units`]): mask, header, payload, and a translucent unit
    /// for a planar brick holding a translucent voxel.
    pub(super) fn slot_units(&self, p: &Packed) -> u32 {
        slot_units(p, |m| self.translucent[usize::from(m)])
    }

    /// Whether `p`'s palette holds a material with non-zero emission: the bricks a record's
    /// emitter scan visits.
    pub(super) fn emits(&self, p: &Packed) -> bool {
        materials_of(p, |m| self.emissive[usize::from(m)])
    }

    /// The record entry of a uniform brick of `m` that takes no slot.
    pub(super) fn uniform_entry(&self, m: MaterialId) -> u32 {
        let i = usize::from(m);
        u32::from(m)
            | if self.translucent[i] {
                TRANSLUCENT_BIT
            } else {
                0
            }
            | if self.translucent[i] && self.liquid[i] {
                LIQUID_ONLY_BIT
            } else {
                0
            }
    }

    /// The exposed emitters of brick `slot` of a full chunk `coord` ([`scan_emitters`]),
    /// `bricks(i)` the chunk's brick at slot `i`: `None` for a brick that is not `Full` or
    /// whose palette holds no emissive material.
    pub(super) fn scan<'a>(
        &self,
        coord: ChunkCoord,
        slot: usize,
        bricks: impl Fn(usize) -> &'a Brick,
    ) -> Option<Vec<LightSample>> {
        let b = brick_of_slot(slot);
        let neighbor = |k: usize, dir: i32| {
            let mut n = b;
            n[k] += dir;
            (0..CHUNK_EDGE_BRICKS)
                .contains(&n[k])
                .then(|| bricks(brick_slot(n)))
        };
        scan_emitters(
            coord,
            slot,
            bricks(slot),
            &self.emissive,
            &self.opaque,
            neighbor,
        )
    }

    /// Extracts only the 512-bit opaque mask (or 0-unit all-empty / all-opaque sentinel) needed
    /// by `far_sun.wgsl`'s `record_cell_solid` for a clip chunk brick (Plan 0151 Phase 3).
    pub(crate) fn clip_brick_mask(&self, brick: &Brick) -> ClipBrickMask {
        match brick {
            Brick::Uniform(m) => {
                if self.opaque[usize::from(*m)] {
                    ClipBrickMask::AllOpaque
                } else {
                    ClipBrickMask::AllEmpty
                }
            }
            Brick::Full(p) => {
                let glass = self.glass_of(p);
                let mask = p.mask();
                let mut words = [0u32; UNIT_WORDS];
                let mut all_zero = true;
                let mut all_one = true;
                for z in 0..8 {
                    let opaque = mask[z] & !glass[z];
                    all_zero &= opaque == 0;
                    all_one &= opaque == u64::MAX;
                    words[2 * z] = opaque as u32;
                    words[2 * z + 1] = (opaque >> 32) as u32;
                }
                if all_zero {
                    ClipBrickMask::AllEmpty
                } else if all_one {
                    ClipBrickMask::AllOpaque
                } else {
                    ClipBrickMask::Mask(words)
                }
            }
        }
    }

    /// Packs `brick` into `out`: a `Full` brick as its slot ([`MaterialFlags::fill_slot`]), a
    /// uniform one as its entry alone. A slot's words are padded with `u32::MAX` to its bin,
    /// padding no reader reads.
    pub(super) fn pack_brick(&self, brick: &Brick, out: &mut Vec<u32>) -> BrickWords {
        let (flag, code) = match brick {
            Brick::Full(p) => (self.fill_slot(p, out), class_code(p.class())),
            Brick::Uniform(m) => return BrickWords::Uniform(self.uniform_entry(*m)),
        };
        let bin = bin_of((out.len() / UNIT_WORDS) as u32);
        out.resize(BINS[bin] as usize * UNIT_WORDS, u32::MAX);
        BrickWords::Slot { flag, code, bin }
    }

    /// Fills `out` with the CPU units of `p`'s slot (module docs of the mirror): the opaque
    /// mask (the packed mask less the translucent voxels), the header, the planes or raw ids
    /// copied from the packed words, and the translucent unit of a planar brick holding a
    /// translucent voxel. Returns `TRANSLUCENT_BIT` when the brick holds a translucent voxel,
    /// else 0.
    pub(super) fn fill_slot(&self, p: &Packed, out: &mut Vec<u32>) -> u32 {
        out.clear();
        out.resize(2 * UNIT_WORDS, 0);
        let glass = self.glass_of(p);
        let code = class_code(p.class());
        let mask = p.mask();
        for z in 0..8 {
            let opaque = mask[z] & !glass[z];
            out[2 * z] = opaque as u32;
            out[2 * z + 1] = (opaque >> 32) as u32;
        }
        let header = UNIT_WORDS;
        for (z, &w) in glass.iter().enumerate() {
            let mut bits = w;
            while bits != 0 {
                let b = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let (x, y) = (b % 8, b / 8);
                let block = x / 2 + 4 * (y / 2) + 16 * (z / 2);
                out[header + HEADER_TRANSLUCENT_WORD + block / 32] |= 1 << (block % 32);
            }
        }
        match p.words() {
            Some(w) => {
                let planes = p.class().planes();
                for (q, &pal) in w[8 + 8 * planes..].iter().enumerate() {
                    out[header + HEADER_PALETTE_WORD + 2 * q] = pal as u32;
                    out[header + HEADER_PALETTE_WORD + 2 * q + 1] = (pal >> 32) as u32;
                }
                for &plane in &w[8..8 + 8 * planes] {
                    out.extend([plane as u32, (plane >> 32) as u32]);
                }
                if glass != [0; 8] {
                    for g in glass {
                        out.extend([g as u32, (g >> 32) as u32]);
                    }
                }
            }
            None => {
                let ids = p.wide_ids().expect("a packed brick is planar or wide");
                out.extend(
                    ids.chunks_exact(2)
                        .map(|v| u32::from(v[0]) | u32::from(v[1]) << 16),
                );
            }
        }
        debug_assert_eq!(
            out.len(),
            2 * UNIT_WORDS
                + payload_units(code) as usize * UNIT_WORDS
                + usize::from(glass != [0; 8] && code != CLASS_WIDE) * UNIT_WORDS
        );
        if glass != [0; 8] {
            TRANSLUCENT_BIT
                | if self.has_liquid && !self.has_non_liquid_translucent(p) {
                    LIQUID_ONLY_BIT
                } else {
                    0
                }
        } else {
            0
        }
    }
}

/// A full chunk's slot image (module docs): everything a new record of the chunk takes from
/// the chunk, made by [`SlotImage::of`] with no mirror and no device.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SlotImage {
    /// [`MaterialFlags::key`] of the flags it was packed under.
    pub(super) key: u64,
    /// Per brick slot its record entry without the slot's unit ([`BrickWords::entry`]).
    pub(super) entries: Box<[u32; CHUNK_BRICKS]>,
    /// Precomputed record brick-presence bits (`entries[slot] != 0`, ADR-0143).
    pub(super) brick_bits: [u32; BITS_WORDS],
    /// Whether every entry is uniform air (`brick_bits == [0; BITS_WORDS]`).
    pub(super) empty: bool,
    /// Per brick slot its slot's bin, [`NO_BIN`] for a uniform brick.
    pub(super) bins: Box<[u8; CHUNK_BRICKS]>,
    /// Brick slot indices grouped by bin `0..BIN_COUNT`, ascending within each bin.
    pub(super) bin_slots: Vec<u16>,
    /// Start index in `bin_slots` for each bin `k`, plus sentinel `bin_slots.len()`.
    pub(super) bin_slot_ranges: [u16; BIN_COUNT + 1],
    /// Each `Full` brick's slot words padded to its bin, grouped contiguously by bin
    /// `0..BIN_COUNT` in ascending brick slot order within each bin (ADR-0143).
    pub(super) words: Vec<u32>,
    /// Start word offset in `words` for each bin `k`, plus sentinel `words.len()`.
    pub(super) bin_word_ranges: [u32; BIN_COUNT + 1],
    /// What [`need_of`] gives a new record: new slots per bin, and slot bytes.
    pub(super) new: [u64; BIN_COUNT],
    pub(super) bytes: u64,
    /// Whether a brick's palette holds an emissive material ([`MaterialFlags::emits`]).
    pub(super) emits: bool,
    /// Whether any brick in the chunk holds a `LIQUID` voxel (precomputed on stream workers so
    /// `upload_record` performs zero render-thread 512-brick liquid scans, ADR-0143).
    pub(super) has_liquid: bool,
    /// The exposed emitters of each brick that has any, by ascending brick slot; empty when
    /// not `emits`.
    pub(super) lights: Vec<(u16, Vec<LightSample>)>,
    /// The chunk's column sheet ([`super::columns::full_sheet`]), taken out at the upload in
    /// place of reading the bricks again; `None` when no voxel is opaque.
    pub(super) sheet: Option<super::columns::Sheet>,
}

impl SlotImage {
    /// The image of full chunk `chunk` at `coord` under `flags`.
    pub(super) fn of(
        coord: ChunkCoord,
        chunk: &svet_world::layout::Chunk,
        flags: &MaterialFlags,
    ) -> Self {
        let bricks = chunk.bricks();
        let mut entries = Box::new([0u32; CHUNK_BRICKS]);
        let mut brick_bits = [0u32; BITS_WORDS];
        let mut bins = Box::new([NO_BIN; CHUNK_BRICKS]);
        let mut per_bin_words: [Vec<u32>; BIN_COUNT] = Default::default();
        let mut per_bin_slots: [Vec<u16>; BIN_COUNT] = Default::default();
        let mut new = [0u64; BIN_COUNT];
        let mut bytes = 0;
        let mut emits = false;
        let mut has_liquid = false;
        let mut buf = Vec::new();
        for (i, brick) in bricks.iter().enumerate() {
            let packed = flags.pack_brick(brick, &mut buf);
            let entry = packed.entry();
            entries[i] = entry;
            if entry != 0 {
                brick_bits[i / 32] |= 1u32 << (i % 32);
            }
            if let BrickWords::Slot { bin, .. } = packed {
                bins[i] = bin as u8;
                new[bin] += 1;
                bytes += u64::from(BINS[bin]) * UNIT_BYTES;
                per_bin_slots[bin].push(i as u16);
                per_bin_words[bin].extend_from_slice(&buf);
            }
            emits |= matches!(brick, Brick::Full(p) if flags.emits(p));
            if !has_liquid && flags.brick_has_liquid(brick) {
                has_liquid = true;
            }
        }
        let total_slots: usize = per_bin_slots.iter().map(Vec::len).sum();
        let total_words: usize = per_bin_words.iter().map(Vec::len).sum();
        let mut bin_slots = Vec::with_capacity(total_slots);
        let mut bin_slot_ranges = [0u16; BIN_COUNT + 1];
        let mut words = Vec::with_capacity(total_words);
        let mut bin_word_ranges = [0u32; BIN_COUNT + 1];
        for k in 0..BIN_COUNT {
            bin_slot_ranges[k] = bin_slots.len() as u16;
            bin_slots.extend_from_slice(&per_bin_slots[k]);
            bin_word_ranges[k] = words.len() as u32;
            words.extend_from_slice(&per_bin_words[k]);
        }
        bin_slot_ranges[BIN_COUNT] = bin_slots.len() as u16;
        bin_word_ranges[BIN_COUNT] = words.len() as u32;
        let empty = brick_bits.iter().all(|&w| w == 0);
        let lights = if emits {
            (0..CHUNK_BRICKS)
                .filter_map(|i| {
                    let found = flags.scan(coord, i, |s| &bricks[s])?;
                    (!found.is_empty()).then_some((i as u16, found))
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            key: flags.key,
            entries,
            brick_bits,
            empty,
            bins,
            bin_slots,
            bin_slot_ranges,
            words,
            bin_word_ranges,
            new,
            bytes,
            emits,
            has_liquid,
            lights,
            sheet: super::columns::full_sheet(bricks, flags),
        }
    }

    /// The bytes the image holds while it waits for the mirror: its words, its entries, bins,
    /// slot indices, and its samples.
    pub(crate) fn held_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.words.capacity() * 4
            + self.bin_slots.capacity() * 2
            + CHUNK_BRICKS * 5
            + self
                .sheet
                .as_ref()
                .map_or(0, |_| super::columns::SHEET_CELLS)
            + self.lights.capacity() * std::mem::size_of::<(u16, Vec<LightSample>)>()
            + self
                .lights
                .iter()
                .map(|(_, l)| l.capacity() * std::mem::size_of::<LightSample>())
                .sum::<usize>()
    }
}

/// Where a new full record's slot words are packed (ADR-0056): on the render thread at the
/// upload (`Inline`), or on the stream workers into a `SlotImage` the upload copies
/// (`Workers`, the default). The mirror's bytes are the same under either.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Packing {
    /// Packed on the render thread at the upload.
    Inline,
    #[default]
    /// Packed on the stream workers into a `SlotImage` the upload copies.
    Workers,
}

impl Packing {
    /// `inline` or `workers`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Workers => "workers",
        }
    }

    /// The packing [`Packing::name`] names.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "inline" => Some(Self::Inline),
            "workers" => Some(Self::Workers),
            _ => None,
        }
    }

    /// The other packing.
    pub fn next(self) -> Self {
        match self {
            Self::Inline => Self::Workers,
            Self::Workers => Self::Inline,
        }
    }
}

/// The bytes of slot images alive at once ([`ImageHook`]'s default cap): about 1 300 images
/// at ADR-0056's average of 50 KB, or 127 at the worst.
pub(crate) const DEFAULT_IMAGE_CAP_BYTES: usize = 64 << 20;

/// What the hook's images share: the flags they are packed under, the switch, the cap and the
/// counters.
struct HookShared {
    flags: MaterialFlags,
    workers: AtomicBool,
    cap: usize,
    held: AtomicUsize,
    peak: AtomicUsize,
    made: AtomicU64,
    refused: AtomicU64,
    ns: AtomicU64,
}

/// The stream workers' half of [`Packing::Workers`] (ADR-0056), a part of
/// [`crate::bake::ChunkWork`]: under `Workers` it makes each full chunk's `SlotImage` under the
/// flags of the table it was made with, while the bytes of the images alive (made and not yet
/// dropped by the mirror) stay within its cap; under `Inline` it makes none. Clones share the
/// switch, the cap and the counters.
#[derive(Clone)]
pub struct ImageHook(Arc<HookShared>);

/// What an [`ImageHook`] has done: images made and refused by the cap, the bytes held now and
/// at most, and the nanoseconds spent making the images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageHookStats {
    /// Images made.
    pub made: u64,
    /// Images the cap refused.
    pub refused: u64,
    /// The bytes of images held now.
    pub held_bytes: u64,
    /// The most bytes of images held at once.
    pub peak_bytes: u64,
    /// The nanoseconds spent making the images.
    pub ns: u64,
}

/// The cap a hook takes by default.
impl ImageHook {
    /// The bytes of slot images alive at once ([`ImageHook`]'s default cap): about 1 300 images
    /// at ADR-0056's average of 50 KB, or 127 at the worst.
    pub const DEFAULT_IMAGE_CAP_BYTES: usize = DEFAULT_IMAGE_CAP_BYTES;
}

impl ImageHook {
    /// A hook packing under `table`'s flags, its switch at `packing`, holding at most `cap`
    /// bytes of images alive (`DEFAULT_IMAGE_CAP_BYTES`).
    pub fn new(table: &MaterialTable, packing: Packing, cap: usize) -> Self {
        let mut flags = MaterialFlags::new();
        flags.read(table);
        Self(Arc::new(HookShared {
            flags,
            workers: AtomicBool::new(packing == Packing::Workers),
            cap,
            held: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            made: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            ns: AtomicU64::new(0),
        }))
    }

    /// Switches the hook from the next chunk on; under `Inline` the mirror drops the images
    /// it holds from this hook at its next sync.
    pub fn set_packing(&self, packing: Packing) {
        self.0
            .workers
            .store(packing == Packing::Workers, Ordering::Relaxed);
    }

    /// Where the hook packs new full records now.
    pub fn packing(&self) -> Packing {
        if self.0.workers.load(Ordering::Relaxed) {
            Packing::Workers
        } else {
            Packing::Inline
        }
    }

    /// The hook's counters, read now.
    pub fn stats(&self) -> ImageHookStats {
        let s = &self.0;
        ImageHookStats {
            made: s.made.load(Ordering::Relaxed),
            refused: s.refused.load(Ordering::Relaxed),
            held_bytes: s.held.load(Ordering::Relaxed) as u64,
            peak_bytes: s.peak.load(Ordering::Relaxed) as u64,
            ns: s.ns.load(Ordering::Relaxed),
        }
    }

    /// `chunk`'s image at `coord`, or `None` under `Inline` or when it would take the bytes
    /// alive past the cap (counted refused). The time is taken here, on the worker.
    pub(crate) fn make(
        &self,
        coord: ChunkCoord,
        chunk: &svet_world::layout::Chunk,
    ) -> Option<HeldImage> {
        let s = &self.0;
        if !s.workers.load(Ordering::Relaxed) {
            return None;
        }
        if s.held.load(Ordering::Relaxed) >= s.cap {
            s.refused.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let t = stopwatch();
        let image = SlotImage::of(coord, chunk, &s.flags);
        let ns = stopwatch().duration_since(t).as_nanos() as u64;
        let bytes = image.held_bytes();
        let before = s.held.fetch_add(bytes, Ordering::Relaxed);
        if before + bytes > s.cap {
            s.held.fetch_sub(bytes, Ordering::Relaxed);
            s.refused.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        s.peak.fetch_max(before + bytes, Ordering::Relaxed);
        s.made.fetch_add(1, Ordering::Relaxed);
        s.ns.fetch_add(ns, Ordering::Relaxed);
        Some(HeldImage {
            image,
            cap: HeldCap {
                bytes,
                hook: self.0.clone(),
            },
        })
    }
}

/// Cap-accounting guard for a live [`HeldImage`]: releases `bytes` from its hook on drop,
/// letting the [`SlotImage`] buffers move to a background dropper without delaying the cap.
struct HeldCap {
    bytes: usize,
    hook: Arc<HookShared>,
}

impl Drop for HeldCap {
    fn drop(&mut self) {
        self.hook.held.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

/// A slot image alive: its bytes count against its hook's cap until it is dropped or sent to
/// the background dropper ([`Images::defer_drop`]).
pub(crate) struct HeldImage {
    pub(super) image: SlotImage,
    cap: HeldCap,
}

impl HeldImage {
    /// Whether the hook that made it still packs on the workers: the mirror uses no image of
    /// a hook switched to [`Packing::Inline`].
    fn wanted(&self) -> bool {
        self.cap.hook.workers.load(Ordering::Relaxed)
    }
}

/// The images handed to the mirror, each waiting by coordinate for its chunk's upload, its
/// eviction or its leaving the window.
#[derive(Default)]
pub(super) struct Images {
    pub(super) held: HashMap<ChunkCoord, HeldImage>,
    /// Distinct hooks whose images live in `held` (usually one), checked in O(1) by
    /// `prune_images` to skip full-map scans when no hook switched to `Inline`.
    hooks: Vec<Arc<HookShared>>,
    /// Set whenever `take_images` adds an entry or the window moves; cleared after `prune_images`.
    pub(super) needs_prune: bool,
    /// Consumed `SlotImage`s queued during a sync and handed off in one batch per sync to the
    /// background dropper thread so `Stage::Alloc` pays neither cross-thread `free()` nor
    /// per-image channel wakeups.
    pending_drops: Vec<SlotImage>,
    /// Bounded channel to a background thread that frees consumed worker-allocated `SlotImage`
    /// batches off the render thread.
    drop_tx: Option<std::sync::mpsc::SyncSender<Vec<SlotImage>>>,
}

impl Images {
    /// Releases `h`'s hook cap immediately and queues its heap buffers for batched background
    /// drop ([`Images::flush_drops`]).
    pub(super) fn defer_drop(&mut self, h: HeldImage) {
        let HeldImage { image, cap } = h;
        drop(cap);
        self.pending_drops.push(image);
    }

    /// Hands any queued consumed `SlotImage`s to the background dropper thread in a single
    /// non-blocking send; falls back to inline drop if the channel is full.
    pub(super) fn flush_drops(&mut self) {
        if self.pending_drops.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.pending_drops);
        let tx = self.drop_tx.get_or_insert_with(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<SlotImage>>(64);
            let _ = std::thread::Builder::new()
                .name("svet-image-drop".into())
                .spawn(move || {
                    for imgs in rx {
                        drop(imgs);
                    }
                });
            tx
        });
        let _ = tx.try_send(batch);
    }
}

impl GpuWorld {
    /// Takes the images among the stream workers' results ([`crate::bake::ChunkWork`]) to wait for
    /// their chunks' uploads; an image whose hook was switched to [`Packing::Inline`] since it
    /// was made is dropped here. A chunk's newer image replaces an older one.
    pub(crate) fn take_images(&mut self, prepared: &[(ChunkCoord, svet_world::stream::Prepared)]) {
        for (c, p) in prepared {
            let Ok(p) = p.0.clone().downcast::<crate::bake::ChunkPrepared>() else {
                continue;
            };
            let image = p
                .image
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(image) = image
                && image.wanted()
            {
                if !self
                    .images
                    .hooks
                    .iter()
                    .any(|h| Arc::ptr_eq(h, &image.cap.hook))
                {
                    self.images.hooks.push(image.cap.hook.clone());
                }
                if !self.window.initialized || !self.in_window(*c) {
                    self.images.needs_prune = true;
                }
                self.images.held.insert(*c, image);
            }
        }
    }

    /// Drops the images of chunks outside the window, which no upload takes, and those of a
    /// hook switched to [`Packing::Inline`] ([`ImageHook::set_packing`]).
    pub(super) fn prune_images(&mut self) {
        if self.images.held.is_empty() {
            self.images.needs_prune = false;
            return;
        }
        let any_disabled = self
            .images
            .hooks
            .iter()
            .any(|h| !h.workers.load(Ordering::Relaxed));
        if !self.images.needs_prune && !any_disabled {
            return;
        }
        self.images.needs_prune = false;
        let w = self.window();
        let mut drop_keys = Vec::new();
        for (&c, h) in &self.images.held {
            if !(w.contains(c) && h.wanted()) {
                drop_keys.push(c);
            }
        }
        for c in drop_keys {
            if let Some(h) = self.images.held.remove(&c) {
                self.images.defer_drop(h);
            }
        }
        if self.images.held.is_empty() {
            self.images.hooks.clear();
        }
        self.images.flush_drops();
    }

    /// Selection's size of a new full record of `coord` from its held image, read with no
    /// lock: its new slots per bin and slot bytes, when the image was packed under the
    /// mirror's flags. Whether the chunk was edited since is the
    /// backstop's check ([`GpuWorld::usable_image`]), which then sizes it inline.
    pub(super) fn image_need(&self, coord: ChunkCoord) -> Option<([u64; BIN_COUNT], u64)> {
        let h = self.images.held.get(&coord)?;
        (h.image.key == self.mats.key).then_some((h.image.new, h.image.bytes))
    }

    /// Whether `coord`'s held image may stand in for a new full record of `chunk` (ADR-0056,
    /// Plan 0107's four conditions; the caller checked that no full record of the chunk exists,
    /// and holds its read lock): packed under the mirror's flags, and the chunk never edited. A refused image is dropped and counted by its reason; a usable
    /// one stays held until [`GpuWorld::take_image`], so a deferred chunk keeps it.
    pub(super) fn usable_image(
        &mut self,
        coord: ChunkCoord,
        chunk: &svet_world::layout::Chunk,
        st: &mut SyncStats,
    ) -> bool {
        let Some(h) = self.images.held.get(&coord) else {
            return false;
        };
        let refused = if h.image.key != self.mats.key {
            &mut st.images_other_flags
        } else if chunk.is_edited() {
            &mut st.images_edited
        } else {
            return true;
        };
        *refused += 1;
        if let Some(h) = self.images.held.remove(&coord) {
            self.images.defer_drop(h);
        }
        false
    }

    /// Takes `coord`'s image, which [`GpuWorld::usable_image`] passed, for its upload.
    pub(super) fn take_image(
        &mut self,
        coord: ChunkCoord,
        st: &mut SyncStats,
    ) -> Option<HeldImage> {
        let h = self.images.held.remove(&coord)?;
        st.images_used += 1;
        Some(h)
    }

    /// Writes every brick of a new full record from `img` into `self.recs.entries` starting at
    /// `base`, using contiguous-run batch allocation ([`PoolAlloc::alloc_runs`]) and bulk
    /// per-run staging ([`GpuWorld::stage_run`]) whenever at most one bin needs a new page
    /// (preserving exact per-brick page-taking order, ADR-0143).
    pub(super) fn upload_image_bricks(
        &mut self,
        img: &SlotImage,
        base: usize,
        bricks: &Bricks<'_>,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<(), GpuWorldError> {
        self.recs.entries[base..base + ENTRY_WORD].copy_from_slice(&img.brick_bits);
        self.recs.entries[base + ENTRY_WORD..base + RECORD_WORDS].copy_from_slice(&*img.entries);
        #[cfg(debug_assertions)]
        {
            let mut word_at = img.bin_word_ranges;
            for slot in 0..CHUNK_BRICKS {
                let mut inline = Vec::new();
                let packed = self.mats.pack_brick(bricks.get(slot), &mut inline);
                assert_eq!(packed.entry(), img.entries[slot], "brick {slot}: entry");
                let bin = img.bins[slot];
                if bin != NO_BIN {
                    let k = usize::from(bin);
                    let n = BINS[k] as usize * UNIT_WORDS;
                    let off = word_at[k] as usize;
                    assert_eq!(&img.words[off..off + n], &inline[..], "brick {slot}: words");
                    word_at[k] += n as u32;
                }
            }
        }
        #[cfg(not(debug_assertions))]
        let _ = bricks;

        let bins_needing_page = img
            .new
            .iter()
            .enumerate()
            .filter(|&(k, &n)| n > 0 && n > self.pool.bins[k].available(k))
            .count();
        if bins_needing_page <= 1 {
            let mut runs = std::mem::take(&mut self.pool.batch_runs);
            for (k, &count) in img.new.iter().enumerate() {
                if count == 0 {
                    continue;
                }
                if let Err(e) = self.pool.alloc_runs(k, count as usize, &mut runs) {
                    self.pool.batch_runs = runs;
                    return Err(e);
                }
                let bin_units = BINS[k];
                let slot_words = bin_units as usize * UNIT_WORDS;
                let slots = &img.bin_slots
                    [usize::from(img.bin_slot_ranges[k])..usize::from(img.bin_slot_ranges[k + 1])];
                let mut slot_i = 0usize;
                let mut word_off = img.bin_word_ranges[k] as usize;
                let entries = &mut self.recs.entries[base + ENTRY_WORD..base + RECORD_WORDS];
                for &(first_unit, run_slots) in &runs {
                    let n = run_slots as usize;
                    let mut u = first_unit;
                    for &brick_slot in &slots[slot_i..slot_i + n] {
                        entries[usize::from(brick_slot)] |= u;
                        u += bin_units;
                    }
                    slot_i += n;
                }
                for &(first_unit, run_slots) in &runs {
                    let run_words = run_slots as usize * slot_words;
                    let slice = &img.words[word_off..word_off + run_words];
                    word_off += run_words;
                    self.stage_run(k, first_unit, slice, enc, st);
                }
                st.bytes += count * u64::from(bin_units) * UNIT_BYTES;
                st.bricks += count;
            }
            self.pool.batch_runs = runs;
            return Ok(());
        }

        // Fallback when >= 2 bins simultaneously require new pages in the same chunk: allocate
        // in ascending brick slot order so page-taking order stays bit-identical to inline.
        let mut word_at = img.bin_word_ranges;
        for slot in 0..CHUNK_BRICKS {
            let bin = img.bins[slot];
            if bin == NO_BIN {
                continue;
            }
            let k = usize::from(bin);
            let n = BINS[k] as usize * UNIT_WORDS;
            let off = word_at[k] as usize;
            word_at[k] += n as u32;
            let u = self.pool.alloc(k)?;
            self.stage(k, u, &img.words[off..off + n], enc, st);
            st.bytes += (n * 4) as u64;
            self.recs.entries[base + ENTRY_WORD + slot] |= u;
            st.bricks += 1;
        }
        Ok(())
    }
}

/// A bench's way in (not API): makes the images of full chunks under `table`'s flags and
/// returns each one's `SlotImage::held_bytes`.
pub fn slot_image_maker(
    table: &MaterialTable,
) -> impl Fn(ChunkCoord, &svet_world::layout::Chunk) -> usize {
    let mut flags = MaterialFlags::new();
    flags.read(table);
    move |coord, chunk| SlotImage::of(coord, chunk, &flags).held_bytes()
}

#[cfg(test)]
mod tests;
