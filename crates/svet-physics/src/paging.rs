//! Host-chunk `.vxp` sidecar paging for sleeping [`BodyKind::Prop`] bodies and pre-eviction
//! settling for sleeping [`BodyKind::Debris`] bodies on `Tier::Full` transitions (ADR-0137,
//! Plan 0195 Phase 3).
//!
//! Layout of `props_{x}_{y}_{z}.vxp` (little-endian, reusing bit-plane [`Prefab::encode`]):
//!
//! ```text
//! magic      8 B   "VXEPROP\0"
//! version    u32   VXP_VERSION (= 1)
//! world_key  u64   caller-supplied world key
//! coord      3 x i32 (ChunkCoord)
//! count      u32   number of prop records
//! records    count x {
//!     body_id     u32
//!     pos         3 x i64 (Fixed3)
//!     rot_q30     4 x i32 ([i32; 4])
//!     prefab_len  u32
//!     prefab      prefab_len bytes (Prefab::encode)
//! }
//! trailer    u64   FNV-1a 64 over every byte before it
//! ```

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use svet_world::hash::Fnv1a;
use svet_world::persist::{PersistConfig, SpillError, SpillIo, StdIo};
use svet_world::wire::Reader;
use svet_world::{CHUNK_EDGE, ChunkCoord, FIXED_ONE, Fixed3, MaterialTable, Prefab};

use crate::shape::BodyShape;
use crate::world::BodyWorld;
use crate::{BodyId, BodyKind};

/// Magic header of `.vxp` prop sidecar spill files (ADR-0137).
const MAGIC: &[u8; 8] = b"VXEPROP\0";
/// Format version of `.vxp` sidecar files.
pub(crate) const VXP_VERSION: u32 = 1;
/// Fixed header size: magic (8) + version (4) + world_key (8) + coord (12) + count (4).
const HEADER_BYTES: usize = 8 + 4 + 8 + 12 + 4;

/// One sleeping `Prop` snapshot stored in RAM or in a `.vxp` sidecar file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PagedPropRecord {
    pub body_id: u32,
    pub pos: Fixed3,
    pub rot_q30: [i32; 4],
    pub prefab: Arc<Prefab>,
}

/// Sidecar path `props_{x}_{y}_{z}.vxp` inside `dir` for host chunk `coord`.
pub(crate) fn prop_spill_path(dir: &Path, coord: ChunkCoord) -> PathBuf {
    let [x, y, z] = coord.0;
    dir.join(format!("props_{x}_{y}_{z}.vxp"))
}

/// Host chunk coordinate owning world COM `pos`.
#[inline]
pub(crate) fn host_chunk_of(pos: Fixed3) -> ChunkCoord {
    ChunkCoord(
        pos.0
            .map(|v| (v.div_euclid(FIXED_ONE) as i32).div_euclid(CHUNK_EDGE)),
    )
}

/// Encodes all sleeping `Prop` records hosted by `coord` into `.vxp` sidecar bytes.
pub(crate) fn encode_props_spill(
    coord: ChunkCoord,
    records: &[PagedPropRecord],
    world_key: u64,
) -> Result<Vec<u8>, SpillError> {
    let mut out = Vec::with_capacity(HEADER_BYTES + records.len() * 128 + 8);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VXP_VERSION.to_le_bytes());
    out.extend_from_slice(&world_key.to_le_bytes());
    for c in coord.0 {
        out.extend_from_slice(&c.to_le_bytes());
    }
    let count = u32::try_from(records.len()).map_err(|_| SpillError::Corrupt)?;
    out.extend_from_slice(&count.to_le_bytes());
    let mut prefab_buf = Vec::new();
    for rec in records {
        out.extend_from_slice(&rec.body_id.to_le_bytes());
        for c in rec.pos.0 {
            out.extend_from_slice(&c.to_le_bytes());
        }
        for q in rec.rot_q30 {
            out.extend_from_slice(&q.to_le_bytes());
        }
        prefab_buf.clear();
        rec.prefab.encode(&mut prefab_buf);
        let len = u32::try_from(prefab_buf.len()).map_err(|_| SpillError::Corrupt)?;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&prefab_buf);
    }
    let mut h = Fnv1a::default();
    h.write(&out);
    out.extend_from_slice(&h.finish().to_le_bytes());
    Ok(out)
}

/// Decodes `.vxp` sidecar bytes written under `world_key`, verifying magic, version, world key,
/// FNV-1a trailer and every embedded bit-plane [`Prefab`].
pub(crate) fn decode_props_spill(
    bytes: &[u8],
    world_key: u64,
) -> Result<(ChunkCoord, Vec<PagedPropRecord>), SpillError> {
    if bytes.len() < HEADER_BYTES + 8 {
        return Err(SpillError::Corrupt);
    }
    let (body, trailer) = bytes.split_at(bytes.len() - 8);
    let mut h = Fnv1a::default();
    h.write(body);
    if h.finish().to_le_bytes() != trailer {
        return Err(SpillError::Corrupt);
    }
    if &body[..8] != MAGIC {
        return Err(SpillError::Corrupt);
    }
    let mut r = Reader::new(&body[8..]);
    let version = r.u32().map_err(|_| SpillError::Corrupt)?;
    if version != VXP_VERSION {
        return Err(SpillError::Version);
    }
    let key = r.u64().map_err(|_| SpillError::Corrupt)?;
    if key != world_key {
        return Err(SpillError::WorldMismatch);
    }
    let coord = ChunkCoord(r.i32x3().map_err(|_| SpillError::Corrupt)?);
    let count = r.u32().map_err(|_| SpillError::Corrupt)? as usize;
    // Minimum per-record fixed bytes = 4 + 24 + 16 + 4 = 48 B.
    if count.saturating_mul(48) > r.remaining() {
        return Err(SpillError::Corrupt);
    }
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        let body_id = r.u32().map_err(|_| SpillError::Corrupt)?;
        let pos = r.fixed3().map_err(|_| SpillError::Corrupt)?;
        let rot_q30 = [
            r.i32().map_err(|_| SpillError::Corrupt)?,
            r.i32().map_err(|_| SpillError::Corrupt)?,
            r.i32().map_err(|_| SpillError::Corrupt)?,
            r.i32().map_err(|_| SpillError::Corrupt)?,
        ];
        let prefab_len = r.u32().map_err(|_| SpillError::Corrupt)? as usize;
        let prefab_bytes = r.take(prefab_len).map_err(|_| SpillError::Corrupt)?;
        let mut pr = Reader::new(prefab_bytes);
        let prefab = Prefab::decode(&mut pr).map_err(|_| SpillError::Corrupt)?;
        if !pr.is_empty() {
            return Err(SpillError::Corrupt);
        }
        records.push(PagedPropRecord {
            body_id,
            pos,
            rot_q30,
            prefab: Arc::new(prefab),
        });
    }
    if !r.is_empty() {
        return Err(SpillError::Corrupt);
    }
    Ok((coord, records))
}

struct RamEntry {
    seq: u64,
    bytes: u64,
    records: Vec<PagedPropRecord>,
}

/// Paged sleeping-`Prop` store backed by bounded RAM and [`SpillIo`] `.vxp` sidecar files
/// (written regardless of `chunk.is_edited()`; ADR-0137).
pub struct PagedProps {
    config: PersistConfig,
    io: Arc<dyn SpillIo>,
    ram: BTreeMap<ChunkCoord, RamEntry>,
    by_seq: VecDeque<(u64, ChunkCoord)>,
    spilled: BTreeSet<ChunkCoord>,
    ram_bytes: u64,
    next_seq: u64,
}

impl std::fmt::Debug for PagedProps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PagedProps")
            .field("config", &self.config)
            .field("ram_chunks", &self.ram.len())
            .field("spilled_chunks", &self.spilled.len())
            .field("ram_bytes", &self.ram_bytes)
            .finish()
    }
}

impl Default for PagedProps {
    fn default() -> Self {
        Self::new(PersistConfig::default())
    }
}

impl PagedProps {
    /// Creates a paged-prop store using standard filesystem [`StdIo`].
    pub fn new(config: PersistConfig) -> Self {
        Self::with_io(config, Arc::new(StdIo))
    }

    /// Creates a paged-prop store using a custom [`SpillIo`] backend (e.g., simulated disk).
    pub fn with_io(config: PersistConfig, io: Arc<dyn SpillIo>) -> Self {
        Self {
            config,
            io,
            ram: BTreeMap::new(),
            by_seq: VecDeque::new(),
            spilled: BTreeSet::new(),
            ram_bytes: 0,
            next_seq: 0,
        }
    }

    /// Active persistence configuration.
    pub fn config(&self) -> &PersistConfig {
        &self.config
    }

    /// Approximate bytes of paged props currently held in RAM.
    pub fn ram_bytes(&self) -> u64 {
        self.ram_bytes
    }

    /// Number of host chunks currently holding paged props in RAM.
    pub fn ram_chunks(&self) -> usize {
        self.ram.len()
    }

    /// Number of host chunks known to have spilled `.vxp` sidecar files.
    pub fn spilled_chunks(&self) -> usize {
        self.spilled.len()
    }

    /// Path of `coord`'s `.vxp` sidecar file when `spill_dir` is configured.
    pub fn spill_path(&self, coord: ChunkCoord) -> Option<PathBuf> {
        self.config
            .spill_dir
            .as_deref()
            .map(|dir| prop_spill_path(dir, coord))
    }

    /// Flushes every RAM-held chunk entry out to `spill_dir` via [`SpillIo`] and clears RAM.
    /// Does nothing if `spill_dir` is `None`.
    pub fn flush_to_spill(&mut self) -> Result<usize, SpillError> {
        let Some(dir) = self.config.spill_dir.clone() else {
            return Ok(0);
        };
        let coords: Vec<ChunkCoord> = self.ram.keys().copied().collect();
        let mut flushed = 0usize;
        for coord in coords {
            if let Some(entry) = self.ram.remove(&coord) {
                self.ram_bytes = self.ram_bytes.saturating_sub(entry.bytes);
                let bytes = encode_props_spill(coord, &entry.records, self.config.world_key)?;
                let path = prop_spill_path(&dir, coord);
                self.io.write(&path, &bytes)?;
                self.spilled.insert(coord);
                flushed += 1;
            }
        }
        self.by_seq.clear();
        Ok(flushed)
    }

    /// Drops all in-RAM cached entries (retaining spilled `.vxp` sidecar files on `SpillIo`).
    pub fn clear_ram_cache(&mut self) {
        self.ram.clear();
        self.by_seq.clear();
        self.ram_bytes = 0;
    }

    fn store_chunk(
        &mut self,
        coord: ChunkCoord,
        mut records: Vec<PagedPropRecord>,
    ) -> Result<(), SpillError> {
        if records.is_empty() {
            return Ok(());
        }
        // Merge with any existing paged records for `coord` (RAM or spilled) by body_id.
        let existing = self.take_chunk(coord)?;
        if !existing.is_empty() {
            let mut merged: BTreeMap<u32, PagedPropRecord> =
                existing.into_iter().map(|r| (r.body_id, r)).collect();
            for r in records {
                merged.insert(r.body_id, r);
            }
            records = merged.into_values().collect();
        } else {
            records.sort_unstable_by_key(|r| r.body_id);
        }

        let entry_bytes: u64 = records
            .iter()
            .map(|r| 64u64.saturating_add(r.prefab.encoded_len() as u64))
            .sum();

        // When spill_dir is configured and this entry immediately exceeds ram_cap_bytes
        // (including ram_cap_bytes == 0), spill directly to props_{x}_{y}_{z}.vxp.
        if let Some(dir) = self.config.spill_dir.as_deref()
            && entry_bytes > self.config.ram_cap_bytes
        {
            let bytes = encode_props_spill(coord, &records, self.config.world_key)?;
            let path = prop_spill_path(dir, coord);
            self.io.write(&path, &bytes)?;
            self.spilled.insert(coord);
            return Ok(());
        }

        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.ram.insert(
            coord,
            RamEntry {
                seq,
                bytes: entry_bytes,
                records,
            },
        );
        self.by_seq.push_back((seq, coord));
        self.ram_bytes = self.ram_bytes.saturating_add(entry_bytes);
        self.enforce_ram_cap()
    }

    fn enforce_ram_cap(&mut self) -> Result<(), SpillError> {
        let Some(dir) = self.config.spill_dir.clone() else {
            return Ok(());
        };
        while self.ram_bytes > self.config.ram_cap_bytes {
            let Some((seq, coord)) = self.by_seq.pop_front() else {
                break;
            };
            let matches = self.ram.get(&coord).is_some_and(|e| e.seq == seq);
            if !matches {
                continue;
            }
            if let Some(entry) = self.ram.remove(&coord) {
                self.ram_bytes = self.ram_bytes.saturating_sub(entry.bytes);
                let bytes = encode_props_spill(coord, &entry.records, self.config.world_key)?;
                let path = prop_spill_path(&dir, coord);
                self.io.write(&path, &bytes)?;
                self.spilled.insert(coord);
            }
        }
        Ok(())
    }

    fn take_chunk(&mut self, coord: ChunkCoord) -> Result<Vec<PagedPropRecord>, SpillError> {
        if let Some(entry) = self.ram.remove(&coord) {
            self.ram_bytes = self.ram_bytes.saturating_sub(entry.bytes);
            return Ok(entry.records);
        }
        let Some(dir) = self.config.spill_dir.as_deref() else {
            return Ok(Vec::new());
        };
        let path = prop_spill_path(dir, coord);
        let was_tracked = self.spilled.remove(&coord);
        match self.io.read(&path) {
            Ok(bytes) => {
                let (decoded_coord, records) = decode_props_spill(&bytes, self.config.world_key)?;
                if decoded_coord != coord {
                    return Err(SpillError::Corrupt);
                }
                self.io.remove(&path);
                Ok(records)
            }
            Err(SpillError::Io) if !was_tracked => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}

/// Pages out all sleeping `Prop`s hosted in `coord` into `paged` (removing them from `bw` and
/// clearing their `PropProxy` entries) and queues sleeping `Debris` hosted in `coord` into
/// `pending_settle`, returning `(paged_prop_count, settle_debris_ids)`.
pub(crate) fn page_out_chunk_in_world(
    bw: &mut BodyWorld,
    coord: ChunkCoord,
    paged: &mut PagedProps,
) -> Result<(usize, Vec<BodyId>), SpillError> {
    let mut prop_ids = Vec::new();
    let mut records = Vec::new();
    let mut debris_ids = Vec::new();

    for b in bw.bodies() {
        if !b.sleeping || host_chunk_of(b.pos) != coord {
            continue;
        }
        match b.kind {
            BodyKind::Prop => {
                if let Some(prefab) = bw.prefab_of(b.id) {
                    prop_ids.push(b.id);
                    records.push(PagedPropRecord {
                        body_id: b.id.0,
                        pos: b.pos,
                        rot_q30: b.rot_q30,
                        prefab: Arc::clone(prefab),
                    });
                }
            }
            BodyKind::Debris => {
                debris_ids.push(b.id);
            }
        }
    }

    for &id in &debris_ids {
        if !bw.pending_settle.contains(&id) {
            bw.pending_settle.push(id);
        }
    }

    let count = records.len();
    if count > 0 {
        // Persist before removing from BodyWorld so a SpillIo failure never loses props.
        paged.store_chunk(coord, records)?;
        for id in prop_ids {
            let _ = bw.remove(id);
        }
    }
    Ok((count, debris_ids))
}

/// Restores any paged sleeping `Prop`s hosted by `coord` back into `bw` with bit-identical
/// `Fixed3` + `Q30` pose and carved `Prefab`, returning how many props were restored.
pub(crate) fn page_in_chunk_in_world(
    bw: &mut BodyWorld,
    coord: ChunkCoord,
    materials: &MaterialTable,
    paged: &mut PagedProps,
) -> Result<usize, SpillError> {
    let records = paged.take_chunk(coord)?;
    if records.is_empty() {
        return Ok(0);
    }
    let mut restored = 0usize;
    for rec in records {
        let Some(shape) = BodyShape::from_prefab(&rec.prefab, materials) else {
            continue;
        };
        let id = if bw.get(BodyId(rec.body_id)).is_none() {
            BodyId(rec.body_id)
        } else {
            let next = BodyId(bw.next_id);
            bw.next_id = bw.next_id.saturating_add(1);
            next
        };
        if bw.spawn_sleeping_with_shape(
            id,
            BodyKind::Prop,
            rec.prefab,
            &shape,
            (rec.pos, rec.rot_q30),
        ) {
            restored += 1;
        }
    }
    Ok(restored)
}
