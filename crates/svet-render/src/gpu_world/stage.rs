//! The writes: the mirror's buffers, the staged runs of slots, records and table entries,
//! and the staging belt they are copied through (ADR-0022).

use super::*;

/// What one `sync` did.
///
/// The `*_us` fields split the sync's wall time on the render thread by stage, in
/// microseconds, read on the wall clock: every moment between the sync's start and its return
/// is in exactly one of `select_us`, `size_us`, `light_us`, `copy_us`, `alloc_us`
/// and `far_us`, so they sum to the sync's wall. `select_us`: the window's moves, the feed's pull
/// and the walk of the pending set; `size_us`: `need`, a chunk's solid masks and slot sizes,
/// at selection and again as the upload's backstop;
/// `light_us`: `light_place_us` plus `light_note_us`; `copy_us`: the records' and table's runs
/// and the staging-belt copies; `alloc_us`: the upload's brick loop (each brick's slot words
/// packed, its slot allocated and staged, the emitter rescan set filled), the
/// chunk locks, the allocator's fit and frees, and each record's entries and table entry;
/// `far_us`: the far field's scroll, free entries, clip uploads, meshing and column flushes.
/// The clock is read per pass, chunk or record, never per brick (`clock_reads`).
/// `lock_us` is the part of `select_us` and `alloc_us` spent acquiring chunk locks, the one
/// wait on other threads (a worker or the bake reading the chunk).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncStats {
    /// The window's moves, the feed's pull and the pending set's walk, in microseconds.
    pub select_us: u64,
    /// Change feed entries this sync pulled.
    pub pulled_changes: u64,
    /// Change feed entries left past the mirror's cursor after the sync's pull.
    pub unread_changes: u64,
    /// Pulls that reported `removals_lost`: each starts the held-set check.
    pub removals_lost: u64,
    /// Chunks of the window's entering slabs looked up in the world.
    pub entering_looked_up: u64,
    /// Sizing chunks' solid masks and slots, in microseconds.
    pub size_us: u64,
    /// The light-sample work, `light_place_us` plus `light_note_us`, in microseconds.
    pub light_us: u64,
    /// The per-sync part of `light_us`: the light-sample ranges' release, rebuild and writes,
    /// the dropped ranges' flush, and each record's emissive check.
    pub light_place_us: u64,
    /// The per-chunk part of `light_us`: the exposed emitters of the bricks in each written
    /// record's rescan set.
    pub light_note_us: u64,
    /// The records', table's and staging belt's copies, in microseconds.
    pub copy_us: u64,
    /// The upload's brick loop, chunk locks, allocator and record entries, in microseconds.
    pub alloc_us: u64,
    /// The far field's scroll, free entries, clip uploads, meshing and column flushes, in microseconds.
    pub far_us: u64,
    /// The part of `select_us` and `alloc_us` spent acquiring chunk locks, in microseconds.
    pub lock_us: u64,
    /// The stage clock's span, from its first read to its last: the time the stages split.
    /// Each stage is truncated to whole microseconds on its own, so the seven stages
    /// (`light_us` holds two) sum to at most this and less than 7 us under it.
    pub span_us: u64,
    /// Bricks inserted into the written records' emitter rescan sets, repeats counted: a
    /// written brick and each of its face neighbours inside the chunk, in a record that emits.
    pub rescan_inserts: u64,
    /// Reads of the stage clock in this sync.
    pub clock_reads: u64,
    /// Slots whose words this sync packed from a brick on the render thread: a `Full` brick's
    /// slot.
    pub packed_bricks: u64,
    /// `Full` bricks scanned for exposed emissive voxels, and light samples written.
    pub light_bricks: u64,
    /// Light samples written.
    pub light_samples: u64,
    /// Ranges evicted to fit a nearer chunk, chunks left without a range because nothing
    /// farther could be evicted, and the syncs the oldest chunk inside the light radius has
    /// waited for its range.
    pub light_evicted: u64,
    /// Chunks left without a range because nothing farther could be evicted.
    pub light_refused: u64,
    /// The syncs the oldest chunk inside the light radius has waited for its range.
    pub light_oldest_wait: u64,
    /// Of `light_bricks`, those whose palette holds an emissive material: the bricks decoded
    /// and scanned voxel by voxel.
    pub light_emitter_bricks: u64,
    /// Records that emit written with every brick (a chunk new to the mirror): each of their
    /// emitter bricks is scanned.
    pub light_fresh_records: u64,
    /// Chunks whose samples were written into a range of the light-sample buffer.
    pub light_chunks_written: u64,
    /// The placement's search steps: the first fit's (index nodes and free ranges visited),
    /// and the victims' (index reads, plus the placed chunks re-indexed when the focus moved
    /// since the index was built).
    pub light_fit_steps: u64,
    /// The victims' search steps (index reads and re-indexed placed chunks).
    pub light_victim_steps: u64,
    /// Free ranges of the light-sample buffer below its high-water mark after the sync.
    pub light_free_ranges: u64,
    /// Of `light_chunks_written`: chunks evicted in the last 8 syncs, dirty placed chunks, the rest.
    pub light_replaced: u64,
    /// Of `light_chunks_written`: dirty placed chunks.
    pub light_rewritten: u64,
    /// Of `light_chunks_written`: chunks placed for the first time.
    pub light_first: u64,
    /// Free samples below the high-water mark after the sync, and the longest free range.
    pub light_free_samples: u64,
    /// The longest free range below the high-water mark after the sync, in samples.
    pub light_longest_free: u64,
    /// Refusals while the free samples below the high-water mark held the refused count.
    pub light_refused_free: u64,
    /// The live light samples plus the thinned counts of the walk's wanted chunks left unplaced.
    pub light_demand: u64,
    /// Bytes copied into the mirror's buffers.
    pub bytes: u64,
    /// `Full` bricks written.
    pub bricks: u64,
    /// Chunks whose record was written.
    pub chunks: u64,
    /// Chunks examined: the pending chunks looked at, uploaded or not.
    pub chunks_visited: u64,
    /// Staged runs written: one belt copy command each.
    pub writes: u64,
    /// Slices the staging belt allocated in this sync: one `allocate` call each.
    pub belt_copies: u64,
    /// Chunks still waiting for an upload after this sync.
    pub pending_chunks: u64,
    /// Chunks selected this sync but deferred for space; they stay pending. 0 when everything
    /// fit.
    pub deferred_chunks: u64,
    /// Chunks selected this sync but left for the next because the sync's time budget
    /// ([`GpuWorldConfig::sync_budget_time`]) was spent; they stay pending, nearest first.
    /// Pending chunks selection did not reach once the budget was spent are not counted.
    pub time_deferred_chunks: u64,
    /// Pending chunks selection sized this sync, and those it took a kept size for instead:
    /// a chunk sized and not uploaded keeps its size until it uploads or changes.
    pub sized_chunks: u64,
    /// Pending chunks that took a kept size instead of being sized.
    pub kept_sizes: u64,
    /// Column-map tiles written ([`GpuWorld::column_map`]).
    pub column_tiles: u64,
    /// New full records written from a stream worker's slot image ([`Packing::Workers`]),
    /// and the images dropped at their upload instead: the chunk edited since, or the image
    /// packed under other material flags.
    pub images_used: u64,
    /// Images dropped at their upload because the chunk was edited since.
    pub images_edited: u64,
    /// Images dropped at their upload because they were packed under other material flags.
    pub images_other_flags: u64,
}

/// Most units `sync` stages on the CPU before writing a run: 2 MiB.
pub(super) const STAGE_UNITS: u32 = 8 * PAGE_UNITS;
/// Most records staged before writing a run: 4 MiB.
pub(super) const STAGE_RECORDS: u32 = 2048;
/// Changed table entries closer than this many entries are written in one run.
pub(super) const TABLE_GAP: u32 = 64;
/// Bytes of one staging-belt chunk (ADR-0022): above a 2 MiB sync budget plus a frame's
/// records, so a budgeted sync normally fills one chunk.
pub const BELT_CHUNK_BYTES: u64 = 4 << 20;
/// Chunks the belt keeps across syncs. A sync that leaves it holding more (an unbudgeted
/// first sync of a large world) replaces it with an empty one, so the chunks of that burst
/// are released once their copies complete.
pub const BELT_KEEP_CHUNKS: usize = 3;

/// Maximum words buffered across deferred runs before forcing a belt flush on unbudgeted
/// multi-chunk syncs (16 MiB, well above a 2 MiB budgeted frame).
const DEFERRED_WORDS_CAP: usize = 4 << 20;

/// One contiguous staged pool run deferred until `Stage::Copy` (`flush_all_stages`) via a
/// zero-copy `Vec<u32>` handoff so `Stage::Alloc` never calls `belt.write` mid-allocation and
/// `Stage::Copy` coalesces adjacent runs directly into one staging-belt slice (ADR-0143).
#[derive(Debug)]
pub(super) struct DeferredRun {
    pub(super) shard: u32,
    pub(super) start: u32,
    pub(super) words: Vec<u32>,
}

/// The mirror's buffers and the staged runs written into them through the belt.
pub(super) struct Uploader {
    /// One buffer per shard, created at its reserved size; a shard holding no reserved unit
    /// is a one-unit placeholder.
    pub(super) shards: Vec<wgpu::Buffer>,
    pub(super) records: wgpu::Buffer,
    pub(super) table: wgpu::Buffer,
    pub(super) materials: wgpu::Buffer,
    pub(super) belt: Belt,
    /// Per bin, the run of consecutive pool units staged for one write: its first unit and
    /// its words. A fresh chunk's bricks interleave bins but take consecutive slots of each,
    /// so each bin's run stays long. Kept across syncs so staging allocates only while it
    /// first grows.
    pub(super) stage: [(u32, Vec<u32>); BIN_COUNT],
    /// End unit of the shard holding each bin's current staged run (avoids per-brick division).
    pub(super) stage_shard_end: [u32; BIN_COUNT],
    /// Completed pool runs moved out of `stage` in O(1) and flushed/coalesced in `Stage::Copy`.
    pub(super) deferred_runs: Vec<DeferredRun>,
    pub(super) deferred_words: usize,
    /// Recycled `Vec<u32>` buffers returned from `deferred_runs` to avoid heap churn.
    pub(super) free_vecs: Vec<Vec<u32>>,
    /// One slot's words as `upload_brick` builds them.
    pub(super) slot_words: Vec<u32>,
    /// The run of consecutive records staged for one write.
    pub(super) rec_start: u32,
    pub(super) rec_stage: Vec<u32>,
    pub(super) bytes_written: u64,
    /// Monotonic ring of uploaded chunk XY columns so `WaterWave` refreshes bathymetry only for
    /// columns overlapping the 76.8 m wave ring instead of rescanning 512 x 512 on every upload.
    pub(super) chunk_xy_ring: [(u64, [i32; 2]); 128],
    pub(super) chunk_xy_seq: u64,
}

impl Uploader {
    /// Records an uploaded chunk's XY column in the monotonic ring, deduplicating consecutive
    /// vertically stacked chunks in the same column.
    pub(super) fn note_chunk_xy(&mut self, xy: [i32; 2]) {
        if self.chunk_xy_seq > 0 {
            let last_idx = ((self.chunk_xy_seq - 1) as usize) % self.chunk_xy_ring.len();
            if self.chunk_xy_ring[last_idx].1 == xy {
                return;
            }
        }
        let seq = self.chunk_xy_seq;
        let idx = (seq as usize) % self.chunk_xy_ring.len();
        self.chunk_xy_ring[idx] = (seq + 1, xy);
        self.chunk_xy_seq = seq + 1;
    }

    /// Returns `(current_seq, Some(columns))` for chunk XY columns uploaded since `since_seq`, or
    /// `(current_seq, None)` when more than 128 distinct columns arrived since `since_seq`.
    pub(super) fn chunk_xy_since(&self, since_seq: u64) -> (u64, Option<Vec<[i32; 2]>>) {
        let now = self.chunk_xy_seq;
        if now <= since_seq {
            return (now, Some(Vec::new()));
        }
        let delta = now - since_seq;
        if delta > self.chunk_xy_ring.len() as u64 {
            return (now, None);
        }
        let mut out = Vec::with_capacity(delta as usize);
        for s in since_seq..now {
            let idx = (s as usize) % self.chunk_xy_ring.len();
            out.push(self.chunk_xy_ring[idx].1);
        }
        (now, Some(out))
    }

    /// The buffers of `layout`'s reservation beside the chunk `table`, one material row.
    pub(super) fn new(device: &wgpu::Device, layout: ShardLayout, table: wgpu::Buffer) -> Self {
        let ups = u64::from(layout.units_per_shard);
        let reserved = u64::from(layout.reserved_units);
        Self {
            shards: (0..u64::from(MAX_SHARDS))
                .map(|k| GpuWorld::create_pool(device, shard_units(reserved, ups, k) as u32))
                .collect(),
            records: GpuWorld::create_records(device, layout.reserved_records),
            table,
            materials: GpuWorld::create_materials(device, svet_world::MAX_MATERIALS),
            belt: Belt::new(device),
            stage: Default::default(),
            stage_shard_end: [0; BIN_COUNT],
            deferred_runs: Vec::new(),
            deferred_words: 0,
            free_vecs: Vec::new(),
            slot_words: Vec::new(),
            rec_start: 0,
            rec_stage: Vec::new(),
            bytes_written: 0,
            chunk_xy_ring: [(0, [0, 0]); 128],
            chunk_xy_seq: 0,
        }
    }
}

/// The mirror's staging belt: `wgpu`'s mapped chunks sub-allocated per staged run, each run
/// copied to its destination by a command recorded into the sync's encoder (ADR-0022).
pub(super) struct Belt {
    pub(super) device: wgpu::Device,
    pub(super) belt: wgpu::util::StagingBelt,
    /// Every chunk buffer the current belt has handed out a slice of: the belt never drops a
    /// chunk, so this is its chunk count, active, closed, in flight and free.
    pub(super) chunks: Vec<wgpu::Buffer>,
    /// Times the belt was replaced for holding more than [`BELT_KEEP_CHUNKS`].
    pub(super) trims: u64,
    /// Slices the belt has allocated over the mirror's life, one per `allocate` call
    /// ([`SyncStats::belt_copies`] is a sync's share).
    pub(super) allocs: u64,
}

const COPY_ALIGN: wgpu::BufferSize = match wgpu::BufferSize::new(wgpu::COPY_BUFFER_ALIGNMENT) {
    Some(v) => v,
    None => unreachable!(),
};

impl Belt {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        Self {
            device: device.clone(),
            belt: wgpu::util::StagingBelt::new(device.clone(), BELT_CHUNK_BYTES),
            chunks: Vec::new(),
            trims: 0,
            allocs: 0,
        }
    }

    /// Copies `bytes` into a belt slice and records the slice's copy to `target` at `offset`.
    /// `offset` and the length are multiples of `COPY_BUFFER_ALIGNMENT`, as every mirror run
    /// is (whole `u32` words).
    pub(super) fn write(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        target: &wgpu::Buffer,
        offset: u64,
        bytes: &[u8],
    ) {
        profiling::scope!("staging belt: write");
        let Some(size) = wgpu::BufferSize::new(bytes.len() as u64) else {
            return;
        };
        let slice = self.belt.allocate(size, COPY_ALIGN);
        self.allocs += 1;
        let chunk = slice.buffer().clone();
        if !self.chunks.contains(&chunk) {
            self.chunks.push(chunk.clone());
        }
        let Ok(mut view) = slice.get_mapped_range_mut() else {
            return;
        };
        view.copy_from_slice(bytes);
        drop(view);
        enc.copy_buffer_to_buffer(&chunk, slice.offset(), target, offset, size.get());
    }

    /// Allocates one contiguous belt slice of `total_bytes` and copies each `words` run directly
    /// into it in order, recording one `copy_buffer_to_buffer` command (zero intermediate merge).
    pub(super) fn write_runs(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        target: &wgpu::Buffer,
        offset: u64,
        total_bytes: u64,
        runs: &[DeferredRun],
    ) {
        profiling::scope!("staging belt: write");
        let Some(size) = wgpu::BufferSize::new(total_bytes) else {
            return;
        };
        let slice = self.belt.allocate(size, COPY_ALIGN);
        self.allocs += 1;
        let chunk = slice.buffer().clone();
        if !self.chunks.contains(&chunk) {
            self.chunks.push(chunk.clone());
        }
        let Ok(mut view) = slice.get_mapped_range_mut() else {
            return;
        };
        let mut at = 0usize;
        for r in runs {
            let bytes: &[u8] = bytemuck::cast_slice(&r.words);
            let end = at + bytes.len();
            view.slice(at..end).copy_from_slice(bytes);
            at = end;
        }
        drop(view);
        enc.copy_buffer_to_buffer(&chunk, slice.offset(), target, offset, size.get());
    }

    /// Closes the chunks written since the last call; they are re-mapped for the belt once
    /// `enc`'s submission completes and the device is polled. Then, past
    /// [`BELT_KEEP_CHUNKS`], replaces the belt: the old one's free chunks drop now and its
    /// in-flight ones when their copies complete.
    pub(super) fn finish(&mut self, enc: &wgpu::CommandEncoder) {
        profiling::scope!("staging belt: finish");
        self.belt.finish_and_recall_on_submit(enc);
        if self.chunks.len() > BELT_KEEP_CHUNKS {
            self.belt = wgpu::util::StagingBelt::new(self.device.clone(), BELT_CHUNK_BYTES);
            self.chunks.clear();
            self.trims += 1;
        }
    }
}

/// The GPU rows of `rows`, [`MATERIAL_FLOATS`] each:
/// - `[0..4]`: `albedo.rgb`, `roughness`
/// - `[4..8]`: `emission.rgb`, `flags` as bits
/// - `[8..12]`: `metallic` (ADR-0128), `ior`, `opacity`, `wave_scale`
/// - `[12..16]`: `absorption_m.rgb`, `scattering_m` (all zero for non-liquid rows)
pub(super) fn material_rows_slice(rows: &[svet_world::Material]) -> Vec<[f32; MATERIAL_FLOATS]> {
    rows.iter()
        .map(|m| {
            let (ior, wave_scale, abs, scat) = if m.is_liquid() {
                let opt = m.liquid.unwrap_or_default();
                (opt.ior, opt.wave_scale, opt.absorption_m, opt.scattering_m)
            } else {
                (0.0, 0.0, [0.0; 3], 0.0)
            };
            let roughness = if m.roughness.is_finite() {
                m.roughness.clamp(0.0, 1.0)
            } else {
                1.0
            };
            let metallic = if m.metallic.is_finite() {
                m.metallic.clamp(0.0, 1.0)
            } else {
                0.0
            };
            [
                m.albedo[0],
                m.albedo[1],
                m.albedo[2],
                roughness,
                m.emission[0],
                m.emission[1],
                m.emission[2],
                f32::from_bits(m.flags.0),
                metallic,
                ior,
                m.opacity,
                wave_scale,
                abs[0],
                abs[1],
                abs[2],
                scat,
            ]
        })
        .collect()
}

/// The GPU rows of `table`, [`MATERIAL_FLOATS`] each.
pub(super) fn material_rows(table: &MaterialTable) -> Vec<[f32; MATERIAL_FLOATS]> {
    material_rows_slice(table.rows())
}

impl GpuWorld {
    pub(super) fn storage_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            // A zero-sized binding is invalid.
            size: size.max(4),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        })
    }

    pub(super) fn create_pool(device: &wgpu::Device, units: u32) -> wgpu::Buffer {
        Self::storage_buffer(device, "brick_pool", u64::from(units.max(1)) * UNIT_BYTES)
    }

    pub(super) fn create_records(device: &wgpu::Device, records: u32) -> wgpu::Buffer {
        Self::storage_buffer(
            device,
            "chunk_records",
            u64::from(records.max(1)) * RECORD_BYTES,
        )
    }

    pub(super) fn create_materials(device: &wgpu::Device, rows: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("materials"),
            size: (rows.max(1) * MATERIAL_FLOATS * 4) as u64,
            // COPY_SRC for readback, as the mirror's other storage buffers.
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        })
    }

    /// Appends the slot at unit `u` of bin `k`, whose words are `words` (whole units), to the
    /// bin's staged run, queuing the previous run for `Stage::Copy` if `u` does not extend it,
    /// it is full, or `u` starts a shard.
    pub(super) fn stage(
        &mut self,
        k: usize,
        u: u32,
        words: &[u32],
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        profiling::scope!("mirror sync: stage slot");
        let (start, run) = &self.up.stage[k];
        let len = (run.len() / UNIT_WORDS) as u32;
        if len > 0 && (u != start + len || len >= STAGE_UNITS || u >= self.up.stage_shard_end[k]) {
            self.defer_stage(k, enc, st);
        }
        let ups = self.pool.layout.units_per_shard;
        let (start, run) = &mut self.up.stage[k];
        if run.is_empty() {
            *start = u;
            self.up.stage_shard_end[k] = (u / ups + 1) * ups;
        }
        run.extend_from_slice(words);
    }

    /// Appends a contiguous run of pool units (starting at `u`) of bin `k` into
    /// `self.up.stage[k]` in bulk, queuing completed runs for `Stage::Copy` across
    /// `STAGE_UNITS` or shard boundaries (ADR-0143).
    pub(super) fn stage_run(
        &mut self,
        k: usize,
        mut u: u32,
        mut words: &[u32],
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        let ups = self.pool.layout.units_per_shard;
        let bin_units = BINS[k];
        while !words.is_empty() {
            let (start, run) = &self.up.stage[k];
            let len = (run.len() / UNIT_WORDS) as u32;
            if len > 0
                && (u != start + len || len >= STAGE_UNITS || u >= self.up.stage_shard_end[k])
            {
                self.defer_stage(k, enc, st);
            }
            let (start, run) = &mut self.up.stage[k];
            if run.is_empty() {
                *start = u;
                self.up.stage_shard_end[k] = (u / ups + 1) * ups;
            }
            let cur_len = (run.len() / UNIT_WORDS) as u32;
            let cap_stage = STAGE_UNITS.saturating_sub(cur_len);
            let cap_shard = self.up.stage_shard_end[k].saturating_sub(u);
            let total_units = (words.len() / UNIT_WORDS) as u32;
            let max_units = cap_stage.min(cap_shard);
            // Round down to whole slots when splitting mid-run (at least one slot).
            let take_units = if total_units <= max_units {
                total_units
            } else {
                (max_units / bin_units).max(1) * bin_units
            };
            let take_words = take_units as usize * UNIT_WORDS;
            run.extend_from_slice(&words[..take_words]);
            words = &words[take_words..];
            u += take_units;
            if !words.is_empty() {
                self.defer_stage(k, enc, st);
            }
        }
    }

    /// Moves bin `k`'s staged run into the deferred-copy queue in O(1) (zero-copy `Vec` swap)
    /// so `Stage::Alloc` avoids mid-upload `belt.write` calls; flushes early only if an
    /// unbudgeted sync exceeds [`DEFERRED_WORDS_CAP`].
    fn defer_stage(&mut self, k: usize, enc: &mut wgpu::CommandEncoder, st: &mut SyncStats) {
        if self.up.stage[k].1.is_empty() {
            return;
        }
        if self.up.deferred_words + self.up.stage[k].1.len() > DEFERRED_WORDS_CAP {
            self.flush_deferred_stages(enc, st);
        }
        let ups = self.pool.layout.units_per_shard;
        let recycled = self.up.free_vecs.pop().unwrap_or_default();
        let (start, run) = &mut self.up.stage[k];
        let start_u = *start;
        *start = 0;
        let words = std::mem::replace(run, recycled);
        self.up.deferred_words += words.len();
        self.up.deferred_runs.push(DeferredRun {
            shard: start_u / ups,
            start: start_u,
            words,
        });
    }

    /// Flushes all per-bin staged runs and deferred runs in `Stage::Copy`, sorting and
    /// coalescing strictly adjacent runs within each shard directly into minimal staging-belt
    /// copies (ADR-0143).
    pub(super) fn flush_all_stages(&mut self, enc: &mut wgpu::CommandEncoder, st: &mut SyncStats) {
        let ups = self.pool.layout.units_per_shard;
        for k in 0..BIN_COUNT {
            if self.up.stage[k].1.is_empty() {
                continue;
            }
            if self.up.deferred_runs.is_empty() {
                let (start, run) = &mut self.up.stage[k];
                let start_u = *start;
                self.up.belt.write(
                    enc,
                    &self.up.shards[(start_u / ups) as usize],
                    u64::from(start_u % ups) * UNIT_BYTES,
                    bytemuck::cast_slice(run),
                );
                st.writes += 1;
                run.clear();
            } else {
                let recycled = self.up.free_vecs.pop().unwrap_or_default();
                let (start, run) = &mut self.up.stage[k];
                let start_u = *start;
                *start = 0;
                let words = std::mem::replace(run, recycled);
                self.up.deferred_words += words.len();
                self.up.deferred_runs.push(DeferredRun {
                    shard: start_u / ups,
                    start: start_u,
                    words,
                });
            }
        }
        self.flush_deferred_stages(enc, st);
    }

    /// Coalesces and writes `self.up.deferred_runs` directly into the staging belt, recycling
    /// run buffers back into `free_vecs`.
    fn flush_deferred_stages(&mut self, enc: &mut wgpu::CommandEncoder, st: &mut SyncStats) {
        if self.up.deferred_runs.is_empty() {
            return;
        }
        let ups = self.pool.layout.units_per_shard;
        let max_words = STAGE_UNITS as usize * UNIT_WORDS;
        let mut runs = std::mem::take(&mut self.up.deferred_runs);
        runs.sort_by_key(|r| (r.shard, r.start));
        let mut i = 0;
        while i < runs.len() {
            let first_shard = runs[i].shard;
            let first_start = runs[i].start;
            let mut end_unit = first_start + (runs[i].words.len() / UNIT_WORDS) as u32;
            let mut total_words = runs[i].words.len();
            let mut j = i + 1;
            while j < runs.len() {
                let next = &runs[j];
                if next.shard == first_shard
                    && next.start == end_unit
                    && total_words + next.words.len() <= max_words
                {
                    end_unit += (next.words.len() / UNIT_WORDS) as u32;
                    total_words += next.words.len();
                    j += 1;
                } else {
                    break;
                }
            }
            let shard = first_shard as usize;
            let dst_off = u64::from(first_start % ups) * UNIT_BYTES;
            if j == i + 1 {
                self.up.belt.write(
                    enc,
                    &self.up.shards[shard],
                    dst_off,
                    bytemuck::cast_slice(&runs[i].words),
                );
            } else {
                self.up.belt.write_runs(
                    enc,
                    &self.up.shards[shard],
                    dst_off,
                    (total_words * 4) as u64,
                    &runs[i..j],
                );
            }
            st.writes += 1;
            i = j;
        }
        for mut r in runs.drain(..) {
            r.words.clear();
            if self.up.free_vecs.len() < 256 {
                self.up.free_vecs.push(r.words);
            }
        }
        self.up.deferred_runs = runs;
        self.up.deferred_words = 0;
    }

    /// Appends record `rec`'s CPU entries to the staged run of records.
    pub(super) fn stage_record(
        &mut self,
        rec: u32,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        let left = self.lap(Stage::Copy);
        profiling::scope!("mirror sync: belt copies");
        let len = (self.up.rec_stage.len() / RECORD_WORDS) as u32;
        if len > 0 && (rec != self.up.rec_start + len || len >= STAGE_RECORDS) {
            self.flush_records(enc, st);
        }
        if self.up.rec_stage.is_empty() {
            self.up.rec_start = rec;
        }
        let base = rec as usize * RECORD_WORDS;
        self.up
            .rec_stage
            .extend_from_slice(&self.recs.entries[base..base + RECORD_WORDS]);
        self.lap(left);
    }

    pub(super) fn flush_records(&mut self, enc: &mut wgpu::CommandEncoder, st: &mut SyncStats) {
        if self.up.rec_stage.is_empty() {
            return;
        }
        self.up.belt.write(
            enc,
            &self.up.records,
            u64::from(self.up.rec_start) * RECORD_BYTES,
            bytemuck::cast_slice(&self.up.rec_stage),
        );
        st.writes += 1;
        self.up.rec_stage.clear();
    }

    /// Writes the changed table entries in runs; entries closer than `TABLE_GAP` share a run.
    pub(super) fn flush_table(&mut self, enc: &mut wgpu::CommandEncoder, st: &mut SyncStats) {
        if self.window.table_changed.is_empty() {
            return;
        }
        let mut idx = std::mem::take(&mut self.window.table_changed);
        idx.sort_unstable();
        idx.dedup();
        let mut start = idx[0];
        let mut end = idx[0];
        for &i in &idx[1..] {
            if i - end > TABLE_GAP {
                self.write_table_run(start, end, enc, st);
                start = i;
            }
            end = i;
        }
        self.write_table_run(start, end, enc, st);
        idx.clear();
        self.window.table_changed = idx;
    }

    pub(super) fn write_table_run(
        &mut self,
        start: u32,
        end: u32,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        let run = &self.window.table[start as usize..=end as usize];
        self.up.belt.write(
            enc,
            &self.up.table,
            u64::from(start) * 4,
            bytemuck::cast_slice(run),
        );
        st.writes += 1;
        st.bytes += run.len() as u64 * 4;
    }

    /// Uploads the world's material rows into the pre-allocated [`svet_world::MAX_MATERIALS`]
    /// slab without reallocating the buffer (ADR-0125): writes `0..len` on the first sync and
    /// incrementally writes only newly appended rows `written_rows..len` on later syncs.
    pub(super) fn write_materials(
        &mut self,
        table: &MaterialTable,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        let total = table.len();
        assert!(
            total <= svet_world::MAX_MATERIALS,
            "material table has {total} rows, exceeding MAX_MATERIALS ({})",
            svet_world::MAX_MATERIALS
        );
        let start = if self.mats.written {
            self.mats.rows as usize
        } else {
            0
        };
        if start >= total && self.mats.written {
            return;
        }
        let rows = material_rows_slice(&table.rows()[start..total]);
        if table.rows()[start..total]
            .iter()
            .any(svet_world::Material::is_liquid)
        {
            self.mats.has_liquid = true;
        }
        for (offset, m) in table.rows()[start..total].iter().enumerate() {
            let id = start + offset;
            self.mats.restitution[id] = m.restitution;
            self.mats.friction[id] = m.friction;
        }
        self.mats.rows = total as u64;
        self.mats.written = true;
        if rows.is_empty() {
            return;
        }
        let row_bytes = (MATERIAL_FLOATS * 4) as u64;
        let offset = start as u64 * row_bytes;
        let bytes: &[u8] = bytemuck::cast_slice(&rows);
        self.up.belt.write(enc, &self.up.materials, offset, bytes);
        st.writes += 1;
        st.bytes += bytes.len() as u64;
    }

    /// Records [`GpuWorld::sync`] into a fresh command encoder on this mirror's device and
    /// submits it on this mirror's queue in one call (`ADR-0105`, `Plan 0226` Phase 2).
    pub fn sync_and_submit(&mut self, world: &World) -> Result<SyncStats, GpuWorldError> {
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mirror sync"),
            });
        let res = self.sync(world, &mut enc);
        self.queue.submit([enc.finish()]);
        res
    }

    /// Debug-asserts that every non-empty [`GpuWorld::sync`] command encoder has been passed to
    /// `queue.submit` (or [`GpuWorld::sync_and_submit`]) before dispatching GPU light bakes.
    #[cfg(debug_assertions)]
    pub(crate) fn assert_syncs_submitted(&mut self) {
        use std::sync::atomic::Ordering;
        self.pending_sync_submits
            .retain(|done| !done.load(Ordering::Acquire));
        if self.pending_sync_submits.is_empty() {
            return;
        }
        if self
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .is_err()
        {
            self.pending_sync_submits.clear();
            return;
        }
        self.pending_sync_submits
            .retain(|done| !done.load(Ordering::Acquire));
        if self.pending_sync_submits.is_empty() {
            return;
        }
        if debug_device_is_lost(&self.device) {
            self.pending_sync_submits.clear();
            return;
        }
        self.pending_sync_submits
            .retain(|done| !done.load(Ordering::Acquire));
        assert!(
            self.pending_sync_submits.is_empty(),
            "GpuWorld::sync recorded staged mirror writes into an unsubmitted CommandEncoder; \
             pass it to queue.submit([enc.finish()]) or call GpuWorld::sync_and_submit before \
             baking"
        );
    }
}

#[cfg(debug_assertions)]
fn debug_device_is_lost(device: &wgpu::Device) -> bool {
    let probe = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sync submit health probe"),
        size: 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    probe.map_async(wgpu::MapMode::Read, .., move |r| {
        let _ = tx.send(r.is_ok());
    });
    if device.poll(wgpu::PollType::wait_indefinitely()).is_err() {
        return true;
    }
    let ok = rx.recv().unwrap_or(false);
    if ok {
        probe.unmap();
    }
    !ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liquid_optics_pack_into_existing_sixteen_float_row() {
        assert_eq!(MATERIAL_FLOATS, 16);
        let optics = svet_world::LiquidOptics {
            absorption_m: [0.45, 0.06, 0.02],
            scattering_m: 0.04,
            ior: 1.333,
            wave_scale: 0.8,
        };
        let rock = svet_world::Material::named("rock");
        let water = svet_world::Material {
            opacity: 0.75,
            ..svet_world::Material::liquid("water", optics)
        };
        let gold = svet_world::Material {
            roughness: 0.2,
            metallic: 1.0,
            ..svet_world::Material::named("gold")
        };
        let packed = material_rows_slice(&[rock, water, gold]);
        assert_eq!(packed[0][8..16], [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(
            packed[1][7].to_bits(),
            (svet_world::MaterialFlags::TRANSLUCENT | svet_world::MaterialFlags::LIQUID).0
        );
        // [2].x = metallic (ADR-0128); [2].y = ior; [2].z = opacity; [2].w = wave_scale.
        assert_eq!(packed[1][8], 0.0);
        assert_eq!(packed[1][9], 1.333);
        assert_eq!(packed[1][10], 0.75);
        assert_eq!(packed[1][11], 0.8);
        // [3].xyz = absorption_m; [3].w = scattering_m.
        assert_eq!(packed[1][12..16], [0.45, 0.06, 0.02, 0.04]);
        assert_eq!(packed[2][3], 0.2);
        assert_eq!(packed[2][8], 1.0);
    }
}
