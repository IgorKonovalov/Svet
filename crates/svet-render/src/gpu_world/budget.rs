//! What a bounded world's mirror needs reserved: its bricks' slots in whole pages of their
//! bins, the field surface's band slots when it is on, and room for digging.

use std::sync::{PoisonError, RwLock};

use svet_world::{
    AIR, ChunkCoord, MaterialFlags, World, layout::Brick, layout::CHUNK_EDGE_BRICKS, layout::Chunk,
    layout::brick_of_slot, layout::brick_slot,
};

use super::*;
use crate::field::{Around, band_count, band_mask, band_slot_units};

/// The pool a bounded world's mirror needs ([`MirrorBudget::for_world`]), and the VRAM budget
/// that reserves it ([`MirrorBudget::budget_bytes`], for [`GpuWorldConfig::budget_bytes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorBudget {
    /// Pool units: every bin's slots in whole pages of that bin, plus the dig headroom.
    pub pool_units: u64,
    /// The same in bytes: what a device's storage bindings must hold.
    pub pool_bytes: u64,
}

impl MirrorBudget {
    /// `Full` bricks of headroom beyond the world's own, so digging has room: 64 Ki bricks,
    /// each at the largest slot rock takes (6 units), and with the field a band slot of the
    /// most units beside each.
    pub const HEADROOM_BRICKS: u64 = 65_536;

    /// The pool `world`'s chunks need in the mirror: each bin's `Full` bricks in whole pages of
    /// that bin, and when `field` (the field surface's band slots, `NormalMode::Contour`) each
    /// band brick's band slot and each uniform band brick's slot in pages of theirs, plus
    /// [`MirrorBudget::HEADROOM_BRICKS`]. The band reads the chunks `world` holds full; any
    /// other chunk reads as air. Reads the world only.
    pub fn for_world(world: &World, field: bool) -> Self {
        let table = world.materials();
        let translucent = |m| table.flags(m).contains(MaterialFlags::TRANSLUCENT);
        let mut bins = [0u64; BIN_COUNT];
        for c in world.store().coords() {
            let arcs: Vec<Option<std::sync::Arc<RwLock<Chunk>>>> = (0..27)
                .map(|k: i32| {
                    let d = [k % 3 - 1, (k / 3) % 3 - 1, k / 9 - 1];
                    if !field && k != 13 {
                        return None;
                    }
                    world
                        .store()
                        .get(ChunkCoord([0, 1, 2].map(|a| c.0[a] + d[a])))
                })
                .collect();
            let guards: Vec<_> = arcs
                .iter()
                .map(|a| {
                    a.as_ref()
                        .map(|a| a.read().unwrap_or_else(PoisonError::into_inner))
                })
                .collect();
            let around: [Around<'_>; 27] = std::array::from_fn(|k| match guards[k].as_deref() {
                Some(chunk) => Around::Full(chunk),
                None => Around::Air,
            });
            let Around::Full(chunk) = around[13] else {
                continue;
            };
            let kinds = if field {
                shell_kinds(&guards)
            } else {
                Vec::new()
            };
            for (i, b) in chunk.bricks().iter().enumerate() {
                if let Brick::Full(p) = b {
                    bins[bin_of(slot_units(p, translucent))] += 1;
                }
                if !field || !mixed_around(&kinds, brick_of_slot(i)) {
                    continue;
                }
                let n = band_count(&band_mask(&around, i));
                if n == 0 {
                    continue;
                }
                bins[band_bin_of(band_slot_units(n))] += 1;
                if let Brick::Uniform(m) = b {
                    bins[bin_of(2 + u32::from(translucent(*m)))] += 1;
                }
            }
        }
        let pages: u64 = bins
            .iter()
            .enumerate()
            .map(|(k, &n)| n.div_ceil(u64::from(slots_per_page(k))))
            .sum();
        let band = if field {
            u64::from(crate::field::MAX_BAND_UNITS)
        } else {
            0
        };
        let per = u64::from(BINS[bin_of(6)]) + band;
        let pool_units = pages * u64::from(PAGE_UNITS) + Self::HEADROOM_BRICKS * per;
        Self {
            pool_units,
            pool_bytes: pool_units * UNIT_BYTES,
        }
    }

    /// The smallest [`GpuWorldConfig::budget_bytes`] that reserves this pool (in whole pages) and
    /// a record for each of `record_chunks` chunks, when the device can bind them.
    pub fn budget_bytes(&self, record_chunks: u64) -> u64 {
        budget_for(self.pool_units, record_chunks)
    }
}

/// Bricks along a chunk's edge with its one-brick shell.
const SHELL: i32 = CHUNK_EDGE_BRICKS + 2;

/// Whether each brick of the centre chunk of `guards` (its 26 neighbours around it, `None`
/// read as air) and of its one-brick shell is all air (0), all solid (1) or mixed (2), at
/// `(x + 1) + SHELL (y + 1) + SHELL^2 (z + 1)` for local brick `[x, y, z]`, each in -1..=8.
fn shell_kinds(guards: &[Option<std::sync::RwLockReadGuard<'_, Chunk>>]) -> Vec<u8> {
    let mut kinds = vec![0u8; (SHELL * SHELL * SHELL) as usize];
    for (k, kind) in kinds.iter_mut().enumerate() {
        let k = k as i32;
        let l = [
            k % SHELL - 1,
            (k / SHELL) % SHELL - 1,
            k / (SHELL * SHELL) - 1,
        ];
        let cd = l.map(|v| v.div_euclid(CHUNK_EDGE_BRICKS));
        let ci = ((cd[0] + 1) + 3 * (cd[1] + 1) + 9 * (cd[2] + 1)) as usize;
        let Some(chunk) = guards[ci].as_deref() else {
            continue;
        };
        *kind = match chunk.brick(brick_slot(l.map(|v| v.rem_euclid(CHUNK_EDGE_BRICKS)))) {
            Brick::Uniform(AIR) => 0,
            Brick::Uniform(_) => 1,
            b @ Brick::Full(_) => match b.solid_bits() {
                [0, 0, 0, 0, 0, 0, 0, 0] => 0,
                m if m == [!0; 8] => 1,
                _ => 2,
            },
        };
    }
    kinds
}

/// Whether the 27 bricks around local brick `l` are not all air and not all solid: the case
/// in which `band_mask` reads them, and otherwise returns no band.
fn mixed_around(kinds: &[u8], l: [i32; 3]) -> bool {
    let at = |d: [i32; 3]| {
        let p = [0, 1, 2].map(|a| l[a] + d[a] + 1);
        kinds[(p[0] + SHELL * (p[1] + SHELL * p[2])) as usize]
    };
    let first = at([-1, -1, -1]);
    first == 2 || (0..27).any(|k| at([k % 3 - 1, (k / 3) % 3 - 1, k / 9 - 1]) != first)
}
