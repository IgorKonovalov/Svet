//! What a bounded world's mirror needs reserved: its bricks' slots in whole pages of their
//! bins, and room for digging.

use std::sync::PoisonError;

use svet_world::{MaterialFlags, World, layout::Brick};

use super::*;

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
    /// each at the largest slot rock takes (6 units).
    pub const HEADROOM_BRICKS: u64 = 65_536;

    /// The pool `world`'s chunks need in the mirror: each bin's `Full` bricks in whole pages of
    /// that bin, plus [`MirrorBudget::HEADROOM_BRICKS`]. Reads the world only.
    pub fn for_world(world: &World) -> Self {
        let table = world.materials();
        let translucent = |m| table.flags(m).contains(MaterialFlags::TRANSLUCENT);
        let mut bins = [0u64; BIN_COUNT];
        for c in world.store().coords() {
            let Some(arc) = world.store().get(c) else {
                continue;
            };
            let chunk = arc.read().unwrap_or_else(PoisonError::into_inner);
            for b in chunk.bricks() {
                if let Brick::Full(p) = b {
                    bins[bin_of(slot_units(p, translucent))] += 1;
                }
            }
        }
        let pages: u64 = bins
            .iter()
            .enumerate()
            .map(|(k, &n)| n.div_ceil(u64::from(slots_per_page(k))))
            .sum();
        let per = u64::from(BINS[bin_of(6)]);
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
