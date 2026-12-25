//! The pool's bookkeeping (ADR-0060, ADR-0068): which words each volume takes, which models
//! claim it, per-(variant, part) volume/palette resolution, and the model table behind the
//! handles. No device: [`super::EntityMirror`] writes what an upload returns.
//!
//! A volume is keyed by `(prefab_id, extra_palettes_hash)` (`0` when no variant remaps any
//! material in the volume) and claimed once by each model holding it; it is freed when its
//! last claimant is, into a [`RangeAlloc`] of the pool's words. A volume never moves. A
//! model's new volumes take one range, laid in part then alternate order. A handle is a slot
//! in the model table and the slot's generation, bumped at each free, so a freed handle
//! matches nothing.

use std::collections::{BTreeSet, HashMap};

use svet_entity::Model;
use svet_world::hash::Fnv1a;
use svet_world::{AIR, MaterialId, MaterialTable, Prefab};

use super::alloc::RangeAlloc;
use super::{EntityUploadError, PALETTE, POOL_WORD, VOLUME_HEADER_WORDS};

/// A model uploaded to an [`super::EntityMirror`]: a slot in its model table (the low 16
/// bits) and the slot's generation (the high 16). Opaque: a handle comes from an upload, and
/// once its model is freed it names nothing, even after the slot is reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelHandle(u32);

impl ModelHandle {
    fn new(slot: u16, generation: u16) -> Self {
        Self(u32::from(slot) | u32::from(generation) << 16)
    }

    fn slot(self) -> usize {
        (self.0 & 0xffff) as usize
    }

    fn generation(self) -> u16 {
        (self.0 >> 16) as u16
    }
}

/// The bytes a free returned to the pool: the volumes no other model claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreedBytes(pub u64);

/// One volume's place in the pool: its first word in the mirror's buffer and its size in
/// model voxels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Volume {
    pub(crate) word: u32,
    pub(crate) size: [u32; 3],
}

/// Pre-resolved per-(variant, part) GPU volume entry for an uploaded model (ADR-0068).
#[derive(Clone, Copy, Debug)]
pub(crate) struct VariantPart {
    /// Pool volume to trace (base part volume, or swapped alternate volume).
    pub(crate) volume: Volume,
    /// 4-bit palette slot (`0` = base palette, `1..=15` = appended variant palette).
    pub(crate) variant_slot: u8,
    /// True when hidden in this variant (`INSTANCE_HIDDEN` bit 31 of word 28).
    pub(crate) hidden: bool,
    /// Local pivot shift `(alt.pivot - part.pivot) / 256.0` in model voxels (`[0.0; 3]` when
    /// unswapped or sharing the base pivot).
    pub(crate) pivot_delta: [f32; 3],
}

/// An uploaded model's claimed pool keys and flat `[variant * part_count + part]` lookup table.
#[derive(Clone, Debug)]
pub(crate) struct UploadedModel {
    /// Unique `(prefab_id, palette_hash)` keys claimed once by this model (base + alternates).
    claimed: Vec<(u64, u64)>,
    part_count: usize,
    variant_count: usize,
    table: Vec<VariantPart>,
}

impl UploadedModel {
    pub(crate) fn part_count(&self) -> usize {
        self.part_count
    }

    pub(crate) fn variant_count(&self) -> usize {
        self.variant_count
    }

    pub(crate) fn part(&self, variant: usize, part: usize) -> VariantPart {
        self.table[variant * self.part_count + part]
    }
}

/// A volume in the pool and the models claiming it.
#[derive(Clone, Copy, Debug)]
struct Claimed {
    volume: Volume,
    /// Its words (including any appended variant palettes), from `volume.word - POOL_WORD`.
    len: u32,
    claims: u32,
}

/// A slot of the model table: its generation, and the uploaded model while it holds one.
#[derive(Clone, Debug, Default)]
struct ModelSlot {
    generation: u16,
    uploaded: Option<UploadedModel>,
}

/// What an upload asks the mirror to write: `(word, words)`, each new volume at its first
/// word in the mirror's buffer.
pub struct PoolUpload {
    /// The handle the model is uploaded under.
    pub handle: ModelHandle,
    /// Each new volume's first word in the mirror's buffer and its words.
    pub writes: Vec<(u32, Vec<u32>)>,
}

/// The pool's bookkeeping: the volumes, their claims, the free list and the model table.
#[derive(Clone, Debug)]
pub struct VolumePool {
    alloc: RangeAlloc,
    /// Looked up by `(prefab_id, extra_palettes_hash)`, never iterated: no decision depends on a
    /// hash order.
    volumes: HashMap<(u64, u64), Claimed>,
    models: Vec<ModelSlot>,
    /// The model table's free slots; the lowest is reused first.
    free_slots: BTreeSet<u16>,
}

/// Per-distinct-prefab prepared upload data across all variants of one model.
struct PreparedPrefab {
    prefab_id: u64,
    vol_key: (u64, u64),
    /// Per variant `0..variant_count`, the 4-bit `variant_slot` inside this volume record.
    slots: Vec<u8>,
    words: Option<Vec<u32>>,
}

impl VolumePool {
    /// An empty pool of `pool_bytes` (rounded down to whole words).
    pub fn new(pool_bytes: u64) -> Self {
        let words = u32::try_from(pool_bytes / 4).expect("an entity pool under 16 GiB");
        Self {
            alloc: RangeAlloc::new(words),
            volumes: HashMap::new(),
            models: Vec::new(),
            free_slots: BTreeSet::new(),
        }
    }

    /// The pool's bytes.
    pub fn total_bytes(&self) -> u64 {
        u64::from(self.alloc.total()) * 4
    }

    /// The bytes the live volumes take.
    pub fn used_bytes(&self) -> u64 {
        u64::from(self.alloc.total() - self.alloc.free_total()) * 4
    }

    /// The free bytes, over every hole.
    pub fn free_bytes(&self) -> u64 {
        u64::from(self.alloc.free_total()) * 4
    }

    /// The largest hole's bytes: the most one upload's new volumes can take.
    pub fn largest_free_bytes(&self) -> u64 {
        u64::from(self.alloc.largest()) * 4
    }

    /// The free list.
    pub fn free_list(&self) -> &RangeAlloc {
        &self.alloc
    }

    /// The uploaded model `handle` names; `None` for a handle freed or not this pool's.
    pub(crate) fn model(&self, handle: ModelHandle) -> Option<&UploadedModel> {
        let s = self.models.get(handle.slot())?;
        if s.generation != handle.generation() {
            return None;
        }
        s.uploaded.as_ref()
    }

    /// Each base part's first word in the pool (0 is the pool's first word) of the model
    /// `handle` names; `None` for a handle freed or not this pool's.
    pub fn part_words(&self, handle: ModelHandle) -> Option<Vec<u32>> {
        let um = self.model(handle)?;
        Some(
            (0..um.part_count)
                .map(|k| um.part(0, k).volume.word - POOL_WORD as u32)
                .collect(),
        )
    }

    /// Claims each base part and alternate volume of `model` (with any remapped variant palettes
    /// appended after each touched volume's base palette, ADR-0068), laying the volumes not yet
    /// in the pool into one range, first fit from the lowest word. Every material (including
    /// variant remap targets) must have a row in `table`. On a refusal nothing changes.
    pub fn upload(
        &mut self,
        model: &Model,
        table: &MaterialTable,
    ) -> Result<PoolUpload, EntityUploadError> {
        for var in model.variants() {
            for &(_, to) in &var.remap {
                if table.get(to).is_none() {
                    return Err(EntityUploadError::UnknownMaterial {
                        part: 0,
                        material: to,
                    });
                }
            }
        }
        let prepared = self.prepare_prefabs(model, table)?;
        let slot = match self.free_slots.first() {
            Some(&s) => s,
            None => {
                u16::try_from(self.models.len()).map_err(|_| EntityUploadError::TooManyModels)?
            }
        };
        let needed: usize = prepared
            .iter()
            .filter_map(|p| p.words.as_ref().map(Vec::len))
            .sum();
        let mut at = if needed == 0 {
            0
        } else {
            let refused = EntityUploadError::PoolFull {
                needed: (needed * 4) as u64,
                free: self.free_bytes(),
                largest: self.largest_free_bytes(),
            };
            let n = u32::try_from(needed).map_err(|_| refused)?;
            self.alloc.alloc(n).ok_or(refused)?
        };
        let mut writes = Vec::new();
        for p in &prepared {
            if let Some(words) = &p.words {
                let len = words.len() as u32;
                let volume = Volume {
                    word: POOL_WORD as u32 + at,
                    size: [words[0], words[1], words[2]],
                };
                self.volumes.insert(
                    p.vol_key,
                    Claimed {
                        volume,
                        len,
                        claims: 0,
                    },
                );
                writes.push((volume.word, words.clone()));
                at += len;
            }
        }
        let mut claimed: Vec<(u64, u64)> = Vec::with_capacity(prepared.len());
        for p in &prepared {
            if !claimed.contains(&p.vol_key) {
                self.volumes
                    .get_mut(&p.vol_key)
                    .expect("claimed or laid above")
                    .claims += 1;
                claimed.push(p.vol_key);
            }
        }
        let uploaded = self.build_uploaded_model(model, &prepared, claimed);
        if usize::from(slot) == self.models.len() {
            self.models.push(ModelSlot::default());
        }
        self.free_slots.remove(&slot);
        let s = &mut self.models[usize::from(slot)];
        s.uploaded = Some(uploaded);
        Ok(PoolUpload {
            handle: ModelHandle::new(slot, s.generation),
            writes,
        })
    }

    /// Collects every distinct prefab referenced by `model`'s parts and alternates, appends
    /// variant `256`-word palettes for any variant whose remap touches that prefab's palette,
    /// and skips building upload buffers for `(prefab_id, palette_hash)` records already pooled.
    fn prepare_prefabs(
        &self,
        model: &Model,
        table: &MaterialTable,
    ) -> Result<Vec<PreparedPrefab>, EntityUploadError> {
        let mut unique: Vec<(&Prefab, usize)> = Vec::new();
        for (part, p) in model.parts().iter().enumerate() {
            let id = p.volume.id();
            if !unique.iter().any(|(u, _)| u.id() == id) {
                unique.push((&p.volume, part));
            }
        }
        for (ai, alt) in model.alternates().iter().enumerate() {
            let id = alt.volume.id();
            if !unique.iter().any(|(u, _)| u.id() == id) {
                let first_part = model
                    .variants()
                    .iter()
                    .find_map(|v| v.volume.iter().position(|&k| usize::from(k) == ai + 1))
                    .unwrap_or(0);
                unique.push((&alt.volume, first_part));
            }
        }
        let variant_count = model.variant_count();
        let has_any_remap = model.variants().iter().any(|v| !v.remap.is_empty());
        let mut out = Vec::with_capacity(unique.len());
        for (prefab, part_idx) in unique {
            let prefab_id = prefab.id();
            if !has_any_remap {
                let vol_key = (prefab_id, 0);
                let words = if self.volumes.contains_key(&vol_key) {
                    None
                } else {
                    Some(volume_words_and_palette(prefab, table, part_idx)?.0)
                };
                out.push(PreparedPrefab {
                    prefab_id,
                    vol_key,
                    slots: vec![0; variant_count],
                    words,
                });
                continue;
            }
            let (mut words, base_palette) = volume_words_and_palette(prefab, table, part_idx)?;
            let mut extra_palettes: Vec<Vec<u32>> = Vec::new();
            let mut slots = vec![0u8; variant_count];
            for (v, slot_out) in slots.iter_mut().enumerate().skip(1) {
                let v_u8 = v as u8;
                let changed = base_palette
                    .iter()
                    .any(|&m| model.remap_material(v_u8, m) != m);
                if !changed {
                    continue;
                }
                let mut pal = vec![0u32; PALETTE];
                for (k, &m) in base_palette.iter().enumerate() {
                    pal[k] = u32::from(model.remap_material(v_u8, m));
                }
                if let Some(idx) = extra_palettes.iter().position(|e| *e == pal) {
                    *slot_out = (idx + 1) as u8;
                } else {
                    extra_palettes.push(pal);
                    *slot_out = extra_palettes.len() as u8;
                }
            }
            let extra_hash = if extra_palettes.is_empty() {
                0
            } else {
                let mut h = Fnv1a::default();
                h.write(&(extra_palettes.len() as u32).to_le_bytes());
                for pal in &extra_palettes {
                    for &entry in pal {
                        h.write(&entry.to_le_bytes());
                    }
                }
                h.finish().max(1)
            };
            let vol_key = (prefab_id, extra_hash);
            let upload_words = if self.volumes.contains_key(&vol_key) {
                None
            } else {
                for pal in extra_palettes {
                    words.extend_from_slice(&pal);
                }
                Some(words)
            };
            out.push(PreparedPrefab {
                prefab_id,
                vol_key,
                slots,
                words: upload_words,
            });
        }
        Ok(out)
    }

    fn build_uploaded_model(
        &self,
        model: &Model,
        prepared: &[PreparedPrefab],
        claimed: Vec<(u64, u64)>,
    ) -> UploadedModel {
        let part_count = model.parts().len();
        let variant_count = model.variant_count();
        let mut table = Vec::with_capacity(variant_count * part_count);
        for v in 0..variant_count {
            let v_u8 = v as u8;
            for (p, base_part) in model.parts().iter().enumerate() {
                let hidden = model.part_hidden(p, v_u8);
                let prefab_id = model.part_volume(p, v_u8).id();
                let prep = prepared
                    .iter()
                    .find(|x| x.prefab_id == prefab_id)
                    .expect("prepared above");
                let volume = self.volumes[&prep.vol_key].volume;
                let active_pivot = model.part_pivot(p, v_u8);
                let pivot_delta =
                    [0, 1, 2].map(|a| (active_pivot[a] - base_part.pivot[a]) as f32 / 256.0);
                table.push(VariantPart {
                    volume,
                    variant_slot: prep.slots[v],
                    hidden,
                    pivot_delta,
                });
            }
        }
        UploadedModel {
            claimed,
            part_count,
            variant_count,
            table,
        }
    }

    /// Drops the model's claim on each of its volumes (base parts, alternates and appended
    /// variant palettes); a volume nobody claims returns its words to the free list. The handle
    /// names nothing after.
    pub fn free_model(&mut self, handle: ModelHandle) -> Result<FreedBytes, EntityUploadError> {
        if self.model(handle).is_none() {
            return Err(EntityUploadError::UnknownModel);
        }
        let slot = handle.slot();
        let s = &mut self.models[slot];
        let uploaded = s.uploaded.take().expect("checked above");
        s.generation = s.generation.wrapping_add(1);
        self.free_slots.insert(slot as u16);
        let mut freed = 0u64;
        for key in uploaded.claimed {
            let c = self
                .volumes
                .get_mut(&key)
                .expect("a claimed volume is in the pool");
            c.claims -= 1;
            if c.claims == 0 {
                let c = self.volumes.remove(&key).expect("present");
                self.alloc.free(c.volume.word - POOL_WORD as u32, c.len);
                freed += u64::from(c.len) * 4;
            }
        }
        Ok(FreedBytes(freed))
    }

    /// Frees every model: the pool is one free range and every handle names nothing.
    pub fn clear(&mut self) {
        self.alloc = RangeAlloc::new(self.alloc.total());
        self.volumes.clear();
        for (i, s) in self.models.iter_mut().enumerate() {
            if s.uploaded.take().is_some() {
                s.generation = s.generation.wrapping_add(1);
            }
            self.free_slots.insert(i as u16);
        }
    }
}

/// Words per non-empty `4^3` block: 2 occupancy words (64 bits) + 16 palette-byte words (64 B).
pub(crate) const BLOCK_WORDS: usize = 18;

/// Exact byte footprint [`volume_words_and_palette`] allocates for `prefab` with base palette
/// only (empty `4^3` blocks take 0 B).
pub(crate) fn volume_bytes(prefab: &Prefab) -> u64 {
    let size = prefab.size();
    let blocks = size.map(|s| s.div_ceil(4));
    let nb = (blocks[0] * blocks[1] * blocks[2]) as usize;
    let blk_words = nb.div_ceil(32);
    let mut non_empty = 0usize;
    for bz in 0..blocks[2] {
        let z0 = bz * 4;
        let z1 = (z0 + 4).min(size[2]);
        for by in 0..blocks[1] {
            let y0 = by * 4;
            let y1 = (y0 + 4).min(size[1]);
            for bx in 0..blocks[0] {
                let x0 = bx * 4;
                let x1 = (x0 + 4).min(size[0]);
                let mut any = false;
                'scan: for z in z0..z1 {
                    for y in y0..y1 {
                        for x in x0..x1 {
                            if prefab.get([x as i32, y as i32, z as i32]).unwrap_or(AIR) != AIR {
                                any = true;
                                break 'scan;
                            }
                        }
                    }
                }
                if any {
                    non_empty += 1;
                }
            }
        }
    }
    let words = VOLUME_HEADER_WORDS + 2 * blk_words + non_empty * BLOCK_WORDS + PALETTE;
    (words * 4) as u64
}

/// The words of `prefab` as a sparse `4^3`-block pool volume plus its base palette rows, or the
/// part's refusal (ADR-0127).
///
/// Layout from `vol`:
/// - `w[0..3]`: volume size `[x, y, z]` in model voxels
/// - `w[3]`: `blk` word offset (`nb.div_ceil(32)` presence-bit words, one bit per `4^3` block)
/// - `w[4]`: `pfx` word offset (`nb.div_ceil(32)` prefix popcount words for `blk`)
/// - `w[5]`: `bdata` word offset (`non_empty * BLOCK_WORDS` sparse `4^3` block records)
/// - `w[6]`: `pal` word offset (`PALETTE` material id words; variant palettes follow every
///   `PALETTE` words when a model's variants remap materials in this volume, ADR-0068)
/// - `w[7]`: `non_empty` block count
pub(crate) fn volume_words_and_palette(
    prefab: &Prefab,
    table: &MaterialTable,
    part: usize,
) -> Result<(Vec<u32>, Vec<MaterialId>), EntityUploadError> {
    let size = prefab.size();
    let blocks = size.map(|s| s.div_ceil(4));
    let nb = (blocks[0] * blocks[1] * blocks[2]) as usize;
    let blk_words = nb.div_ceil(32);

    let mut blk = vec![0u32; blk_words];
    let mut palette: Vec<MaterialId> = Vec::new();
    let mut bdata: Vec<u32> = Vec::new();
    let mut non_empty = 0u32;

    for bz in 0..blocks[2] {
        let z0 = bz * 4;
        let z1 = (z0 + 4).min(size[2]);
        for by in 0..blocks[1] {
            let y0 = by * 4;
            let y1 = (y0 + 4).min(size[1]);
            for bx in 0..blocks[0] {
                let x0 = bx * 4;
                let x1 = (x0 + 4).min(size[0]);
                let mut rec = [0u32; BLOCK_WORDS];
                let mut any = false;
                for z in z0..z1 {
                    let lz = (z - z0) as usize;
                    for y in y0..y1 {
                        let ly = (y - y0) as usize;
                        for x in x0..x1 {
                            let m = prefab.get([x as i32, y as i32, z as i32]).unwrap_or(AIR);
                            if m == AIR {
                                continue;
                            }
                            if table.get(m).is_none() {
                                return Err(EntityUploadError::UnknownMaterial {
                                    part,
                                    material: m,
                                });
                            }
                            let k = match palette.iter().position(|&p| p == m) {
                                Some(k) => k,
                                None => {
                                    if palette.len() == PALETTE - 1 {
                                        return Err(EntityUploadError::Palette { part });
                                    }
                                    palette.push(m);
                                    palette.len() - 1
                                }
                            };
                            let lx = (x - x0) as usize;
                            let local = lx | (ly << 2) | (lz << 4);
                            rec[local >> 5] |= 1u32 << (local & 31);
                            rec[2 + (local >> 2)] |= (k as u32) << (8 * (local & 3));
                            any = true;
                        }
                    }
                }
                if any {
                    let b_idx = (bx + blocks[0] * (by + blocks[1] * bz)) as usize;
                    blk[b_idx >> 5] |= 1u32 << (b_idx & 31);
                    bdata.extend_from_slice(&rec);
                    non_empty += 1;
                }
            }
        }
    }

    let mut pfx = vec![0u32; blk_words];
    let mut running = 0u32;
    for (slot, &word) in pfx.iter_mut().zip(&blk) {
        *slot = running;
        running += word.count_ones();
    }

    let blk_off = VOLUME_HEADER_WORDS;
    let pfx_off = blk_off + blk_words;
    let bdata_off = pfx_off + blk_words;
    let pal_off = bdata_off + bdata.len();

    let mut w = Vec::with_capacity(pal_off + PALETTE);
    w.extend_from_slice(&[
        size[0],
        size[1],
        size[2],
        blk_off as u32,
        pfx_off as u32,
        bdata_off as u32,
        pal_off as u32,
        non_empty,
    ]);
    w.extend_from_slice(&blk);
    w.extend_from_slice(&pfx);
    w.extend_from_slice(&bdata);
    let pal_start = w.len();
    w.resize(pal_start + PALETTE, 0);
    for (k, m) in palette.iter().enumerate() {
        w[pal_start + k] = u32::from(*m);
    }
    Ok((w, palette))
}
