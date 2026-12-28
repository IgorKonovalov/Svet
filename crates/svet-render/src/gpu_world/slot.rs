//! What a record's bricks become: the bricks a write covers and each brick's slot words.

use super::*;

/// What the upload reads of each material, from the table at the first sync, and the GPU
/// rows written from it.
pub(crate) struct MaterialFlags {
    /// Whether each material is `TRANSLUCENT`.
    pub(super) translucent: Vec<bool>,
    /// Whether each material is `LIQUID`.
    pub(super) liquid: Vec<bool>,
    /// Whether each material has non-zero emission.
    pub(super) emissive: Vec<bool>,
    /// Each material's emitted luminance.
    pub(super) emit_lum: Vec<f32>,
    /// Whether each material is opaque (neither air nor `TRANSLUCENT`).
    pub(super) opaque: Vec<bool>,
    /// Each material's coefficient of restitution in `1/256` units (`Material::restitution`).
    pub(super) restitution: Vec<u8>,
    /// Each material's Coulomb friction in `1/256` units (`Material::friction`).
    pub(super) friction: Vec<u8>,
    /// Whether any material row in the table carries [`svet_world::MaterialFlags::LIQUID`].
    pub(super) has_liquid: bool,
    /// Whether the rows are written, how many are on the GPU (`mirror_bytes`), and how many rows
    /// have been ingested into the flag tables above (`flags_read`).
    pub(super) written: bool,
    pub(super) rows: u64,
    pub(super) flags_read: usize,
    /// Rows written in place of the world's table's at the first sync, from
    /// [`GpuWorld::rewrite_materials`] before it.
    pub(super) rows_from: Option<MaterialTable>,
    /// A hash of the translucent, emissive and opaque bits, set by [`MaterialFlags::read`]:
    /// the flags a [`SlotImage`] was packed under, compared with the mirror's.
    pub(super) key: u64,
}

impl MaterialFlags {
    /// `p`'s translucent voxels, one bit a voxel in the mask's layout.
    pub(super) fn glass_of(&self, p: &Packed) -> [u64; 8] {
        let translucent = |m: MaterialId| self.translucent[usize::from(m)];
        let mut glass = [0u64; 8];
        if materials_of(p, translucent) {
            match (p.entry_matches(), p.wide_ids()) {
                (Some(entries), _) => {
                    for (m, w) in entries {
                        if translucent(m) {
                            for z in 0..8 {
                                glass[z] |= w[z];
                            }
                        }
                    }
                }
                (None, Some(ids)) => {
                    for (i, &m) in ids.iter().enumerate() {
                        if m != AIR && translucent(m) {
                            glass[i / 64] |= 1 << (i % 64);
                        }
                    }
                }
                (None, None) => unreachable!("a packed brick is planar or wide"),
            }
        }
        glass
    }

    /// Whether `p`'s palette holds a translucent material that is not `LIQUID` (stained glass).
    pub(super) fn has_non_liquid_translucent(&self, p: &Packed) -> bool {
        materials_of(p, |m| {
            let i = usize::from(m);
            self.translucent[i] && !self.liquid[i]
        })
    }

    /// Whether brick `b` holds any `LIQUID` voxel.
    pub(super) fn brick_has_liquid(&self, b: &Brick) -> bool {
        if !self.has_liquid {
            return false;
        }
        match b {
            Brick::Uniform(m) => self.liquid[usize::from(*m)],
            Brick::Full(p) => materials_of(p, |m| self.liquid[usize::from(m)]),
        }
    }

    pub(crate) fn new() -> Self {
        Self {
            translucent: vec![false; 1 << 16],
            liquid: vec![false; 1 << 16],
            emissive: vec![false; 1 << 16],
            emit_lum: vec![0.0; 1 << 16],
            opaque: vec![false; 1 << 16],
            restitution: vec![25; 1 << 16],
            friction: vec![128; 1 << 16],
            has_liquid: false,
            written: false,
            rows: 0,
            flags_read: 0,
            rows_from: None,
            key: Self::key_of(&[], &[], &[], &[]),
        }
    }

    /// The key of four flag vectors: each id's four bits, folded in id order, the ids past
    /// the shortest's end read as clear.
    fn key_of(translucent: &[bool], liquid: &[bool], emissive: &[bool], opaque: &[bool]) -> u64 {
        let n = translucent
            .len()
            .max(liquid.len())
            .max(emissive.len())
            .max(opaque.len());
        let bit = |v: &[bool], i: usize| u64::from(v.get(i).copied().unwrap_or(false));
        (0..n).fold(0x0107_0002_u64, |h, i| {
            let b = bit(translucent, i)
                | bit(emissive, i) << 1
                | bit(opaque, i) << 2
                | bit(liquid, i) << 3;
            if b == 0 {
                h
            } else {
                svet_world::hash::mix64(h ^ (i as u64) << 4 ^ b)
            }
        })
    }

    /// The flags of every row of `table`.
    pub(crate) fn read(&mut self, table: &MaterialTable) {
        self.flags_read = 0;
        self.sync_flags(table);
    }

    /// Incrementally ingests flags for any rows appended to `table` past `self.flags_read`
    /// (ADR-0125), updating `self.key` only when the row count grew.
    pub(super) fn sync_flags(&mut self, table: &MaterialTable) {
        let rows = table.rows();
        if self.flags_read >= rows.len() {
            return;
        }
        for (id, m) in rows.iter().enumerate().skip(self.flags_read) {
            self.translucent[id] = m.is_translucent();
            self.liquid[id] = m.is_liquid();
            self.emissive[id] = m.emission.iter().any(|&e| e > 0.0);
            self.emit_lum[id] =
                0.2126 * m.emission[0] + 0.7152 * m.emission[1] + 0.0722 * m.emission[2];
            self.opaque[id] = id != usize::from(AIR) && !m.is_translucent();
            self.restitution[id] = m.restitution;
            self.friction[id] = m.friction;
            if m.is_liquid() {
                self.has_liquid = true;
            }
        }
        self.flags_read = rows.len();
        self.key = Self::key_of(
            &self.translucent,
            &self.liquid,
            &self.emissive,
            &self.opaque,
        );
    }
}

/// Stack bitset of bricks an upload writes (at most [`CHUNK_BRICKS`] = 512 bits).
#[derive(Clone, Copy, Debug)]
pub(super) struct UploadSet([u64; CHUNK_BRICKS / 64]);

impl UploadSet {
    /// Builds the bitset directly from `bricks` and `every` with zero heap allocation.
    pub(super) fn from_bricks(bricks: &Bricks<'_>, every: bool) -> Self {
        match bricks {
            Bricks::Chunk(_, mask) => {
                if every {
                    Self([u64::MAX; CHUNK_BRICKS / 64])
                } else {
                    Self(*mask)
                }
            }
            Bricks::Mips(_) => Self::all_n(bricks.len()),
        }
    }

    fn all_n(len: usize) -> Self {
        debug_assert!(len <= CHUNK_BRICKS);
        let mut mask = [0u64; CHUNK_BRICKS / 64];
        let full = len / 64;
        for w in &mut mask[..full] {
            *w = u64::MAX;
        }
        let rem = len % 64;
        if rem > 0 {
            mask[full] = (1u64 << rem) - 1;
        }
        Self(mask)
    }

    /// The brick indices set, ascending.
    pub(super) fn iter(self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(w, mut bits)| {
            std::iter::from_fn(move || {
                (bits != 0).then(|| {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    w * 64 + b
                })
            })
        })
    }
}

/// Which of `len` bricks an upload writes: all when `every`, else the changed ones.
#[cfg(test)]
pub(super) fn upload_set(len: usize, every: bool, is_dirty: impl Fn(usize) -> bool) -> UploadSet {
    if every {
        return UploadSet::all_n(len);
    }
    let mut mask = [0u64; CHUNK_BRICKS / 64];
    for i in 0..len {
        if is_dirty(i) {
            mask[i / 64] |= 1u64 << (i % 64);
        }
    }
    UploadSet(mask)
}

/// The bricks one record is written from, read in place.
pub(super) enum Bricks<'a> {
    /// A full chunk's 512 bricks and the bricks the feed named changed since its upload (bit
    /// `s` of word `s / 64` is slot `s`).
    Chunk(&'a svet_world::layout::Chunk, [u64; 8]),
    /// A LOD record's mip-bricks, level 1 first; every one counts as changed.
    Mips(&'a ChunkMips),
}

impl<'a> Bricks<'a> {
    /// A LOD record's bricks: the chunk's mips.
    pub(super) fn is_lod(&self) -> bool {
        matches!(self, Self::Mips(_))
    }

    pub(super) fn len(&self) -> usize {
        match self {
            Self::Chunk(..) => CHUNK_BRICKS,
            Self::Mips(m) => (1..=MIP_LEVELS).map(|n| m.level(n).len()).sum(),
        }
    }

    /// Entry `i`'s brick: a chunk's brick `i`, or the mip-brick at record entry `i`, each
    /// level starting at its `LOD_LEVEL_ENTRY`.
    pub(super) fn get(&self, i: usize) -> &'a Brick {
        match self {
            Self::Chunk(ch, _) => &ch.bricks()[i],
            Self::Mips(m) => {
                let k = LOD_LEVEL_ENTRY.iter().rposition(|&e| e <= i).unwrap_or(0);
                &m.level(k + 1)[i - LOD_LEVEL_ENTRY[k]]
            }
        }
    }

    /// Whether entry `i` changed since the record's upload.
    pub(super) fn is_dirty(&self, i: usize) -> bool {
        match self {
            Self::Chunk(_, mask) => mask[i / 64] >> (i % 64) & 1 != 0,
            Self::Mips(_) => true,
        }
    }
}

/// A set of a chunk's brick slots (0..[`CHUNK_BRICKS`]), one bit a slot, visited in ascending
/// slot order. The order matters: [`GpuWorld::note_lights`] runs over it, and a chunk's light
/// lists, so the order of its samples in the light-sample buffer, follow it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RescanSet([u64; CHUNK_BRICKS / 64]);

impl RescanSet {
    pub(super) fn insert(&mut self, slot: usize) {
        self.0[slot / 64] |= 1 << (slot % 64);
    }

    /// The slots held, ascending.
    pub(super) fn iter(self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(w, mut bits)| {
            std::iter::from_fn(move || {
                (bits != 0).then(|| {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    w * 64 + b
                })
            })
        })
    }
}

/// Whether a material of `p` satisfies `f`: its palette entries, or a `Wide` brick's ids.
pub(super) fn materials_of(p: &Packed, f: impl Fn(MaterialId) -> bool) -> bool {
    match p.words() {
        Some(w) => w[8 + 8 * p.class().planes()..].iter().any(|&q| {
            (0..4).any(|j| {
                let m = (q >> (16 * j)) as MaterialId;
                m != AIR && f(m)
            })
        }),
        None => p
            .wide_ids()
            .is_some_and(|ids| ids.iter().any(|&m| m != AIR && f(m))),
    }
}

/// [`GpuWorld::need`]'s count over the bricks `set` names: per brick, its slot, counted new
/// unless the bin of the slot it held (`old`, its record entry; `bin_of_unit`) is the same.
/// Returns the new slots of each bin and the slot bytes written.
pub(super) fn need_of(
    mats: &MaterialFlags,
    bricks: &Bricks<'_>,
    set: UploadSet,
    old: impl Fn(usize) -> u32,
    bin_of_unit: impl Fn(u32) -> Option<usize>,
) -> ([u64; BIN_COUNT], u64) {
    let mut new = [0u64; BIN_COUNT];
    let mut bytes = 0;
    for i in set.iter() {
        let old = old(i);
        let units = match bricks.get(i) {
            Brick::Full(p) => mats.slot_units(p),
            Brick::Uniform(_) => continue,
        };
        let k = bin_of(units);
        bytes += u64::from(BINS[k]) * UNIT_BYTES;
        if old & FULL_BIT == 0 || bin_of_unit(old & UNIT_MASK) != Some(k) {
            new[k] += 1;
        }
    }
    (new, bytes)
}

impl GpuWorld {
    /// What uploading `bricks` into record `rec` (`None`: a new record) takes: the new slots
    /// of each bin (a brick keeps its slot only when its bin is unchanged) and the slot bytes
    /// written, over the bricks [`UploadSet::from_bricks`] names. Reads only; `sync` calls it
    /// to select a chunk and again, under the chunk's read lock, as the upload's backstop.
    pub(super) fn need(&self, bricks: &Bricks<'_>, rec: Option<u32>) -> ([u64; BIN_COUNT], u64) {
        let set = UploadSet::from_bricks(bricks, rec.is_none());
        need_of(
            &self.mats,
            bricks,
            set,
            |i| {
                rec.map_or(0, |r| {
                    self.recs.entries[r as usize * RECORD_WORDS + ENTRY_WORD + i]
                })
            },
            |u| crate::debug::bin_of_unit(self, u),
        )
    }

    /// Writes one chunk's record: `bricks` into its entries (512 voxel bricks, or a LOD
    /// record's 73 mip-bricks): every brick when `coord` had no record before this call, else
    /// the changed ones; then, for a record allocated here, its table entry. `image`, the
    /// chunk's slot image for a new full record ([`GpuWorld::usable_image`]),
    /// gives each brick's entry and words in place of packing them, and the record's emissive
    /// flag and light lists (taken out of it) in place of scanning the bricks.
    pub(super) fn upload_record(
        &mut self,
        coord: ChunkCoord,
        bricks: Bricks<'_>,
        mut image: Option<&mut SlotImage>,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<(), GpuWorldError> {
        let lod = bricks.is_lod();
        let (rec, kept_emits, new) = match self.recs.mirrored.remove(&coord) {
            Some(m) => (m.record, m.emits, false),
            None => (
                self.recs.alloc(self.pool.layout.reserved_records)?,
                false,
                true,
            ),
        };
        let base = rec as usize * RECORD_WORDS;
        if new && image.is_none() {
            self.recs.entries[base..base + RECORD_WORDS].fill(0);
        }
        let every = new;
        // The record has held an emissive material while mirrored: without one no brick of it
        // has an emitter.
        let left = self.lap(Stage::LightPlace);
        let emits = !lod && {
            profiling::scope!("mirror sync: place lights");
            match &image {
                Some(img) => img.emits,
                None => {
                    kept_emits
                        || (0..bricks.len()).any(|i| {
                            (every || bricks.is_dirty(i))
                                && matches!(bricks.get(i), Brick::Full(p) if self.mats.emits(p))
                        })
                }
            }
        };
        self.lap(left);
        st.light_fresh_records += u64::from(every && emits);
        let mut rescan = RescanSet::default();
        if !emits && !lod {
            self.drop_lights(coord);
        }
        if every && let Some(l) = self.lights.chunks.get_mut(&coord) {
            // The emitter bit of the chunk's light note may change; the walks and the
            // ready answers read no lists of a placed, clean chunk.
            if l.clear_bricks() {
                self.lights.noted.push(coord);
            }
        }
        let mut result = Ok(());
        debug_assert!(image.is_none() || (every && !lod));
        match image.as_deref() {
            Some(img) => {
                profiling::scope!("mirror sync: write bricks");
                result = self.upload_image_bricks(img, base, &bricks, enc, st);
                if result.is_err() {
                    self.recs.entries[base..base + RECORD_WORDS].fill(0);
                }
            }
            None => {
                let set = {
                    profiling::scope!("mirror sync: upload set");
                    UploadSet::from_bricks(&bricks, every)
                };
                profiling::scope!("mirror sync: write bricks");
                for i in set.iter() {
                    let at = base + ENTRY_WORD + i;
                    result = self.upload_brick(at, bricks.get(i), enc, st);
                    if result.is_err() {
                        break;
                    }
                    if emits {
                        rescan.insert(i);
                        st.rescan_inserts += 1;
                        let b = brick_of_slot(i);
                        for k in 0..3 {
                            for dir in [-1, 1] {
                                let mut n = b;
                                n[k] += dir;
                                if (0..CHUNK_EDGE_BRICKS).contains(&n[k]) {
                                    rescan.insert(brick_slot(n));
                                    st.rescan_inserts += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        if !lod {
            // A written brick changes its own exposed voxels and those of its neighbours'
            // faces toward it.
            let left = self.lap(Stage::LightNote);
            {
                profiling::scope!("mirror sync: note lit bricks");
                match image.as_deref_mut() {
                    Some(img) => {
                        let lists = std::mem::take(&mut img.lights);
                        #[cfg(debug_assertions)]
                        {
                            let scanned: Vec<_> = (0..bricks.len())
                                .filter_map(|i| {
                                    let found = self.mats.scan(coord, i, |s| bricks.get(s))?;
                                    (!found.is_empty()).then_some((i as u16, found))
                                })
                                .collect();
                            assert_eq!(lists, scanned, "{coord:?}: the image's light lists");
                        }
                        self.take_lights(coord, lists);
                    }
                    None => self.note_lights(coord, rescan, &bricks, st),
                }
            }
            self.lap(left);
            if self.lights.chunks.contains_key(&coord) {
                self.lights.dirty.insert(coord);
                self.lights.touch(coord);
            }
        }
        if self.mats.has_liquid {
            let chunk_has_liquid = match image.as_deref() {
                Some(img) => {
                    #[cfg(debug_assertions)]
                    {
                        let scanned =
                            (0..bricks.len()).any(|i| self.mats.brick_has_liquid(bricks.get(i)));
                        assert_eq!(img.has_liquid, scanned, "{coord:?}: the image's has_liquid");
                    }
                    img.has_liquid
                }
                None => {
                    let mut found = false;
                    for i in 0..bricks.len() {
                        self.liquid_brick_scans += 1;
                        if self.mats.brick_has_liquid(bricks.get(i)) {
                            found = true;
                            break;
                        }
                    }
                    found
                }
            };
            if chunk_has_liquid {
                self.liquid_near.insert(coord);
            } else {
                self.liquid_near.remove(&coord);
            }
        }
        let precomputed_empty = image.as_deref().map(|img| img.empty);
        self.record_entries(coord, rec, lod, emits, new, precomputed_empty, enc, st);
        result?;
        st.chunks += 1;
        self.unqueue(coord);
        Ok(())
    }

    /// The tail of a record's write: its bits, its change note and mirrored entry, its
    /// entries staged, and its table entry for a record allocated here or one whose entry
    /// differs.
    #[allow(
        clippy::too_many_arguments,
        reason = "the record's place and what its upload found"
    )]
    fn record_entries(
        &mut self,
        coord: ChunkCoord,
        rec: u32,
        lod: bool,
        emits: bool,
        new: bool,
        precomputed_empty: Option<bool>,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        profiling::scope!("mirror sync: record entries");
        let base = rec as usize * RECORD_WORDS;
        let empty = match precomputed_empty {
            Some(empty) => {
                #[cfg(debug_assertions)]
                {
                    let prev_bits: [u32; BITS_WORDS] = self.recs.entries[base..base + ENTRY_WORD]
                        .try_into()
                        .expect("bits slice");
                    let computed_empty = self.recs.write_bits(base);
                    assert_eq!(prev_bits, self.recs.entries[base..base + ENTRY_WORD]);
                    assert_eq!(empty, computed_empty);
                }
                empty
            }
            None => self.recs.write_bits(base),
        };
        self.note_change(coord);
        self.recs.mirrored.insert(
            coord,
            Mirrored {
                record: rec,
                lod,
                emits,
            },
        );
        self.stage_record(rec, enc, st);
        st.bytes += RECORD_BYTES;
        // A re-synced record can turn empty or stop being so: its table entry follows it.
        let t = crate::debug::table_index(self, coord) as usize;
        let want = rec | if lod { LOD_BIT } else { 0 } | if empty { EMPTY_BIT } else { 0 };
        let was_absent = self.window.table[t] == ABSENT;
        if new || self.window.table[t] != want {
            self.window.table[t] = want;
            self.window.table_changed.push(t as u32);
        }
        if was_absent
            && want != ABSENT
            && let Some(far) = self.far.as_mut()
        {
            far.evict_check
                .insert(svet_world::lod::ClipCoord::new(1, coord.0.map(|v| v >> 1)));
        }
    }

    /// Writes `brick` into record word `i`, a brick entry: a `Full` brick as its slot, staged
    /// from its packed words ([`GpuWorld::fill_slot`]); a uniform one as its material. A brick
    /// whose slot changes bin takes a slot of the new bin, then returns the old one.
    pub(super) fn upload_brick(
        &mut self,
        i: usize,
        brick: &Brick,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<(), GpuWorldError> {
        let old = self.recs.entries[i];
        let old_unit = (old & FULL_BIT != 0).then_some(old & UNIT_MASK);
        let mut words = std::mem::take(&mut self.up.slot_words);
        let packed = {
            profiling::scope!("mirror sync: pack slot");
            self.mats.pack_brick(brick, &mut words)
        };
        let BrickWords::Slot { bin: k, .. } = packed else {
            self.up.slot_words = words;
            if let Some(u) = old_unit {
                self.pool.free_slot(u);
            }
            self.recs.entries[i] = packed.entry();
            return Ok(());
        };
        st.packed_bricks += 1;
        let u = match old_unit {
            Some(u) if crate::debug::bin_of_unit(self, u) == Some(k) => u,
            _ => match self.pool.alloc(k) {
                Ok(u) => {
                    if let Some(o) = old_unit {
                        self.pool.free_slot(o);
                    }
                    u
                }
                Err(e) => {
                    self.up.slot_words = words;
                    return Err(e);
                }
            },
        };
        self.stage(k, u, &words, enc, st);
        st.bytes += (words.len() * 4) as u64;
        self.recs.entries[i] = packed.entry() | u;
        self.up.slot_words = words;
        st.bricks += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1000 seeded insert sequences over slots 0..512, each of 1 to 64 bricks and their face
    /// neighbours inside the chunk (the upload's pattern), with repeats: the dense set visits
    /// the slots a `BTreeSet<usize>` visits, in its order.
    #[test]
    fn the_dense_rescan_set_visits_the_btree_order() {
        let mut z = 0x0070_0003_u64;
        let mut next = |n: u64| {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            svet_world::hash::mix64(z) % n
        };
        for case in 0..1000 {
            let mut dense = RescanSet::default();
            let mut tree = BTreeSet::new();
            let bricks = 1 + next(64);
            for _ in 0..bricks {
                // A quarter of the bricks repeat an earlier slot's neighbourhood.
                let i = next(CHUNK_BRICKS as u64) as usize;
                let i = if next(4) == 0 { i % 8 } else { i };
                dense.insert(i);
                tree.insert(i);
                let b = brick_of_slot(i);
                for k in 0..3 {
                    for dir in [-1, 1] {
                        let mut n = b;
                        n[k] += dir;
                        if (0..CHUNK_EDGE_BRICKS).contains(&n[k]) {
                            dense.insert(brick_slot(n));
                            tree.insert(brick_slot(n));
                        }
                    }
                }
            }
            let got: Vec<usize> = dense.iter().collect();
            let want: Vec<usize> = tree.into_iter().collect();
            assert_eq!(got, want, "case {case}");
        }
        let mut edges = RescanSet::default();
        for i in [511, 0, 63, 64, 448, 0] {
            edges.insert(i);
        }
        assert_eq!(edges.iter().collect::<Vec<_>>(), [0, 63, 64, 448, 511]);
    }
}
