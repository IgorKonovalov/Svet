//! The mirror's GPU contract: the pool's units, pages and bins, the record words and entry
//! bits, a slot's units by class, and the shard layout the budget reserves.

use super::*;

/// Bytes of one unit of the pool: one 64-byte line, the opaque mask of a brick.
pub const UNIT_BYTES: u64 = 64;
/// `u32` words of one unit.
pub const UNIT_WORDS: usize = 16;
/// Units per page: the unit the pool is reserved and handed out in, and the unit
/// `units_per_shard` is a multiple of. 256 KiB.
pub const PAGE_UNITS: u32 = 4096;
/// The slot sizes, in units, that pages are binned by; a brick's slot takes the smallest that
/// holds it. Bin `1` (`64 B`) holds 1-bit opaque masks for clip records (Plan 0151 Phase 3).
pub const BINS: [u32; 11] = [1, 2, 3, 4, 6, 8, 12, 16, 20, 24, 36];
/// How many bins there are.
pub const BIN_COUNT: usize = BINS.len();
/// Storage buffers the pool is sharded over: every frame shader binds all four.
pub(crate) const MAX_SHARDS: u32 = 4;
/// Storage buffers the frame's passes bind besides the pool shards: records, table,
/// materials, light samples and the emission scale, plus the face store the hit pass reads
/// for a translucent face's reflected light (ADR-0047), and the entity mirror (ADR-0050).
pub(crate) const OTHER_STORAGE_BUFFERS: u32 = 7;
/// The header unit's words: the palette (16 `u16`), the two translucent words (one bit per
/// 2^3 block), then words 10 to 15 held at 0.
pub(crate) const HEADER_PALETTE_WORD: usize = 0;
/// The first of the header's two translucent words (one bit per 2^3 block).
pub const HEADER_TRANSLUCENT_WORD: usize = 8;

/// `u32` words of brick bits at the head of a chunk record: bit `b` of word `b / 32` is set
/// when record entry `b` is not uniform air.
pub const BITS_WORDS: usize = CHUNK_BRICKS / 32;
/// The record word of brick entry 0.
pub const ENTRY_WORD: usize = BITS_WORDS;
/// `u32` words of one chunk record: the brick bits, then 512 brick entries.
pub const RECORD_WORDS: usize = ENTRY_WORD + CHUNK_BRICKS;
/// Bytes of one chunk record.
pub const RECORD_BYTES: u64 = (RECORD_WORDS * 4) as u64;
/// Bytes one page of the pool reserves.
pub const PAGE_BYTES: u64 = PAGE_UNITS as u64 * UNIT_BYTES;
/// Bytes a reservation sets aside for placeholders before it counts pages: four one-unit
/// shards, so the buffers never exceed the budget.
pub const PLACEHOLDER_BYTES: u64 = MAX_SHARDS as u64 * UNIT_BYTES;
/// The default budget of the pool and records: the world line of `nfr.md` §3, 3 GiB.
pub(crate) const DEFAULT_BUDGET_BYTES: u64 = 3 << 30;
/// Chunk table entry of a chunk with no record.
pub const ABSENT: u32 = u32::MAX;
/// Chunk record entry bit: set, the entry names a slot (its class and first unit); clear,
/// the low bits are a uniform brick's material.
pub const FULL_BIT: u32 = 1 << 31;
/// Brick entry bit: the brick holds a `TRANSLUCENT` voxel (a uniform brick's material is one).
/// The opaque walk reads it from the entry it loads anyway, so the translucent walk runs only
/// for a ray that passed such a brick. A planar `Full` brick with it carries a translucent
/// unit.
pub const TRANSLUCENT_BIT: u32 = 1 << 29;
/// Brick entry bit (ADR-0029, Plan 0034): set alongside [`TRANSLUCENT_BIT`] when every
/// translucent voxel in the brick is [`svet_world::MaterialFlags::LIQUID`] (zero non-liquid
/// stained glass). Shadow and sky walks skip `translucent_transmit_dist` when only liquid-only
/// bricks were crossed.
pub(crate) const LIQUID_ONLY_BIT: u32 = 1 << 30;
/// The material of a uniform brick's entry.
pub(crate) const MATERIAL_MASK: u32 = 0xFFFF;
/// Where a `Full` entry's class lies: bits 26..29, [`class_code`].
pub const CLASS_SHIFT: u32 = 26;
/// The mask of a `Full` entry's class after [`CLASS_SHIFT`].
pub const CLASS_MASK: u32 = 7;
/// The first unit of the slot in a `Full` entry: 26 bits, 4 GiB of units.
pub const UNIT_MASK: u32 = (1 << CLASS_SHIFT) - 1;
/// The class code of a `Wide` brick: 16 units of raw ids, no palette.
pub const CLASS_WIDE: u32 = 5;
/// Chunk table entry bit: the record is a LOD record.
pub const LOD_BIT: u32 = 1 << 30;
/// Chunk table entry bit: every entry of the record is uniform air, so its brick bits are
/// all clear. Kept equal to the record's bits on every write of the record.
pub const EMPTY_BIT: u32 = 1 << 29;
/// The record index in a chunk table entry that is not `ABSENT`.
pub const RECORD_MASK: u32 = EMPTY_BIT - 1;
/// First entry of each mip level in a LOD record, level 1 first.
pub const LOD_LEVEL_ENTRY: [usize; MIP_LEVELS] = [0, 64, 72, 73, 74];
/// `f32`s per material row: `[albedo.rgb, roughness]`, `[emission.rgb, flags]`,
/// `[metallic, ior, opacity, wave_scale]`, `[absorption_m.rgb, scattering_m]`
/// (ADR-0125, ADR-0029, ADR-0128).
pub const MATERIAL_FLOATS: usize = 16;
/// The entry code of packed class `c`: 1 to 4 for 0, 1, 2 and 4 planes, [`CLASS_WIDE`].
pub fn class_code(c: PackedClass) -> u32 {
    match c {
        PackedClass::Mask => 1,
        PackedClass::Plane1 => 2,
        PackedClass::Plane2 => 3,
        PackedClass::Plane4 => 4,
        PackedClass::Wide => CLASS_WIDE,
    }
}

/// Units of a slot's payload after its mask and header, by entry class code: its planes, or
/// 16 units of raw ids.
pub fn payload_units(code: u32) -> u32 {
    match code {
        // Class 1 has no payload.
        2 => 1,
        3 => 2,
        4 => 4,
        CLASS_WIDE => 16,
        _ => 0,
    }
}

/// The units of the slot of `p` (module docs): mask, header, payload, and a translucent unit
/// for a planar brick holding a voxel of a material `translucent` names.
pub fn slot_units(p: &Packed, translucent: impl Fn(MaterialId) -> bool) -> u32 {
    let code = class_code(p.class());
    let t = code != CLASS_WIDE && materials_of(p, translucent);
    2 + payload_units(code) + u32::from(t)
}

/// The bin index of a slot of `units` units.
pub fn bin_of(units: u32) -> usize {
    BINS.iter()
        .position(|&b| b >= units)
        .expect("a slot fits the largest bin")
}

/// Slots of bin `k` one page holds.
pub fn slots_per_page(k: usize) -> u32 {
    PAGE_UNITS / BINS[k]
}

/// The smallest budget whose split reserves at least `units` pool units (rounded up to whole
/// pages) and a record for each of `window_chunks` chunks, when the device can bind them.
pub fn budget_for(units: u64, window_chunks: u64) -> u64 {
    window_chunks * RECORD_BYTES
        + units.div_ceil(u64::from(PAGE_UNITS)) * PAGE_BYTES
        + PLACEHOLDER_BYTES
}

/// How the pool is split over storage buffers on a device, and what a budget reserves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShardLayout {
    /// The largest multiple of `PAGE_UNITS` whose bytes fit one binding and one buffer, at
    /// most `max_shard_units` rounded down to a page.
    pub units_per_shard: u32,
    /// Chunk records the one record buffer can hold:
    /// `min(max_storage_buffer_binding_size, max_buffer_size) / RECORD_BYTES`.
    pub record_capacity: u32,
    /// Pool units reserved, a whole number of pages, at most [`ShardLayout::capacity`] and at
    /// most what an entry's 26-bit unit index addresses.
    pub reserved_units: u32,
    /// Chunk records reserved, at most `record_capacity`.
    pub reserved_records: u32,
}

impl ShardLayout {
    /// The layout `limits` allow, reserving all of it. Reads only the limits, never the
    /// backend or vendor.
    pub fn from_limits(limits: &wgpu::Limits, max_shard_units: Option<u32>) -> Self {
        let bytes = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        let page = u64::from(PAGE_UNITS);
        let mut units = bytes / UNIT_BYTES;
        if let Some(cap) = max_shard_units {
            units = units.min(u64::from(cap));
        }
        let units_per_shard = ((units / page) * page).clamp(page, u64::from(UNIT_MASK) + 1) as u32;
        let record_capacity = (bytes / RECORD_BYTES).min(u64::from(u32::MAX)) as u32;
        let capacity = u64::from(units_per_shard) * u64::from(MAX_SHARDS);
        Self {
            units_per_shard,
            record_capacity,
            reserved_units: capacity.min(u64::from(UNIT_MASK) + 1) as u32,
            reserved_records: record_capacity,
        }
    }

    /// Units the pool can hold over its [`MAX_SHARDS`] shards.
    pub fn capacity(&self) -> u64 {
        u64::from(self.units_per_shard) * u64::from(MAX_SHARDS)
    }

    /// This layout reserving `budget_bytes`: past [`PLACEHOLDER_BYTES`], a record for each of
    /// `window_chunks` chunks, at most `record_capacity` and at most what the budget holds;
    /// then whole pages ([`PAGE_BYTES`] each) in what is left, at most the reservation's cap.
    /// The reserved bytes never exceed the budget unless it is smaller than one record and the
    /// placeholders.
    pub fn with_budget(self, budget_bytes: u64, window_chunks: u64) -> Self {
        let budget = budget_bytes.saturating_sub(PLACEHOLDER_BYTES);
        let records = window_chunks
            .min(u64::from(self.record_capacity))
            .min(budget / RECORD_BYTES)
            .max(1);
        let rest = budget.saturating_sub(records * RECORD_BYTES);
        let page = u64::from(PAGE_UNITS);
        let units = (rest / PAGE_BYTES * page).min(u64::from(self.reserved_units));
        Self {
            reserved_units: units as u32,
            reserved_records: records as u32,
            ..self
        }
    }

    /// Pages reserved.
    pub fn reserved_pages(&self) -> u32 {
        self.reserved_units / PAGE_UNITS
    }

    /// Packed `(mult, shift)` magic word for division-free `unit / units_per_shard` in WGSL
    /// (`((unit >> 12) * (magic & 0xFFFF)) >> (magic >> 16)`): exact for every 26-bit pool unit
    /// `0 <= unit < 2^26` and every valid `units_per_shard` (Plan 0149 Phase 3).
    pub(crate) fn shard_magic(&self) -> u32 {
        shard_magic(self.units_per_shard)
    }

    /// Bytes of the buffers this layout reserves: the pool shards (a placeholder unit for a
    /// shard holding none) and the records.
    pub fn reserved_bytes(&self) -> u64 {
        let ups = u64::from(self.units_per_shard);
        let units = u64::from(self.reserved_units);
        let shards: u64 = (0..u64::from(MAX_SHARDS))
            .map(|k| shard_units(units, ups, k).max(1) * UNIT_BYTES)
            .sum();
        shards + u64::from(self.reserved_records) * RECORD_BYTES
    }
}

/// Packed `(mult, shift)` magic word for division-free `unit / units_per_shard` in WGSL:
/// `pages = units_per_shard / PAGE_UNITS` in `1..=16384`, `l = floor(log2(pages))`,
/// `shift = 15 + l` in `15..=29`, and `mult = ceil(2^shift / pages)` in `1..=32768`.
/// Since `p = unit >> 12 < 2^14`, `p * mult < 2^29 < 2^32` (no `u32` overflow) and
/// `p * (mult * pages - 2^shift) < 2^14 * 2^(l + 1) = 2^shift`, so `(p * mult) >> shift == p / pages`
/// for every 26-bit pool unit.
pub(crate) fn shard_magic(units_per_shard: u32) -> u32 {
    debug_assert!(units_per_shard >= PAGE_UNITS && units_per_shard.is_multiple_of(PAGE_UNITS));
    let pages = units_per_shard / PAGE_UNITS;
    debug_assert!((1..=(UNIT_MASK + 1) / PAGE_UNITS).contains(&pages));
    let l = u32::BITS - 1 - pages.leading_zeros();
    let shift = 15 + l;
    let mult = (1u64 << shift).div_ceil(u64::from(pages));
    debug_assert!(mult <= u64::from(u16::MAX));
    (mult as u32) | (shift << 16)
}

/// Evaluates the WGSL division-free shard lookup using the packed [`shard_magic`] word.
#[cfg(test)]
pub(crate) fn shard_index_fast(unit: u32, word: u32, units_per_shard: u32, magic: u32) -> [u32; 2] {
    let mult = magic & 0xFFFF;
    let shift = magic >> 16;
    let shard = ((unit >> 12) * mult) >> shift;
    [
        shard,
        (unit - shard * units_per_shard) * (UNIT_WORDS as u32) + word,
    ]
}

/// The units shard `k` holds of `units` reserved, shards filling in order at `ups` each.
pub(super) fn shard_units(units: u64, ups: u64, k: u64) -> u64 {
    units.saturating_sub(k * ups).min(ups)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan 0149 Phase 3: exhaustively verify `shard_index_fast` against `unit / units_per_shard`
    /// across every valid `ShardLayout` `units_per_shard` (`1..=16384` pages) and every reachable
    /// page across shard counts `1..=4`.
    #[test]
    fn shard_magic_matches_division_across_all_valid_layouts() {
        let max_pages = (UNIT_MASK + 1) / PAGE_UNITS;
        assert_eq!(max_pages, 16_384);
        for pages_per_shard in 1..=max_pages {
            let ups = pages_per_shard * PAGE_UNITS;
            let magic = shard_magic(ups);
            let mult = magic & 0xFFFF;
            let shift = magic >> 16;
            assert!(
                (15..=29).contains(&shift),
                "pages={pages_per_shard}: shift={shift}"
            );
            let limit_pages = (pages_per_shard * MAX_SHARDS).min(max_pages);
            // Every page in 0..limit_pages: `unit >> 12` is constant within a 4096-unit page.
            for page in 0..limit_pages {
                let prod = page
                    .checked_mul(mult)
                    .expect("page * mult must not overflow u32");
                let shard = prod >> shift;
                let want_shard = page / pages_per_shard;
                assert_eq!(
                    shard, want_shard,
                    "pages_per_shard={pages_per_shard}, page={page}, magic={magic:#x}"
                );
            }
            // Also exercise full `shard_index_fast` (unit + word offset) at every shard boundary
            // for shard counts 1..=4.
            for shard_count in 1..=MAX_SHARDS {
                let cap_pages = (pages_per_shard * shard_count).min(max_pages);
                let sample_pages = [
                    0,
                    pages_per_shard.saturating_sub(1),
                    pages_per_shard,
                    cap_pages.saturating_sub(1),
                ];
                for &page in &sample_pages {
                    if page >= cap_pages {
                        continue;
                    }
                    for &off in &[0u32, 1, PAGE_UNITS / 2, PAGE_UNITS - 1] {
                        let unit = page * PAGE_UNITS + off;
                        let word = (off + page) & 15;
                        let got = shard_index_fast(unit, word, ups, magic);
                        let want = [unit / ups, (unit % ups) * (UNIT_WORDS as u32) + word];
                        assert_eq!(
                            got, want,
                            "ups={ups} shard_count={shard_count} unit={unit} word={word}"
                        );
                    }
                }
            }
        }
    }
}
