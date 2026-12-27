//! The writes: the mirror's buffers, the staged runs of slots, records and table entries,
//! and the staging belt they are copied through (ADR-0022).

use super::*;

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
        let align = wgpu::BufferSize::new(wgpu::COPY_BUFFER_ALIGNMENT).expect("non-zero");
        let slice = self.belt.allocate(size, align);
        self.allocs += 1;
        let chunk = slice.buffer();
        if !self.chunks.contains(chunk) {
            self.chunks.push(chunk.clone());
        }
        enc.copy_buffer_to_buffer(chunk, slice.offset(), target, offset, size.get());
        slice
            .get_mapped_range_mut()
            .expect("a fresh belt slice is mapped")
            .copy_from_slice(bytes);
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
    /// bin's staged run, first writing the run out if `u` does not extend it, it is full, or
    /// `u` starts a shard.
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
        let boundary = u.is_multiple_of(self.pool.layout.units_per_shard);
        if len > 0 && (u != start + len || len >= STAGE_UNITS || boundary) {
            self.flush_stage(k, enc, st);
        }
        let (start, run) = &mut self.up.stage[k];
        if run.is_empty() {
            *start = u;
        }
        run.extend_from_slice(words);
    }

    /// Writes bin `k`'s staged run into its pool shard, and empties it.
    pub(super) fn flush_stage(
        &mut self,
        k: usize,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        let (start, run) = &mut self.up.stage[k];
        if run.is_empty() {
            return;
        }
        let ups = self.pool.layout.units_per_shard;
        let shard = (*start / ups) as usize;
        self.up.belt.write(
            enc,
            &self.up.shards[shard],
            u64::from(*start % ups) * UNIT_BYTES,
            bytemuck::cast_slice(run),
        );
        st.writes += 1;
        run.clear();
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
