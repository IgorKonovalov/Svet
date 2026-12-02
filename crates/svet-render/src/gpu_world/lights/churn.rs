//! The light placement's churn counts ([`SyncStats`]' `light_replaced`, `light_rewritten`,
//! `light_first`, `light_free_samples`, `light_longest_free` and `light_refused_free`): what a
//! written chunk was before its write, and whether a refusal had the samples free but no run
//! long enough. Counting only: nothing here changes a placement.

use super::*;

/// The syncs an eviction is remembered for: a chunk written within this many syncs of its
/// eviction counts as replaced.
pub(in crate::gpu_world) const CHURN_SYNCS: u64 = 8;

/// The chunks evicted in the last [`CHURN_SYNCS`] syncs, with the sync each was evicted at.
#[derive(Default)]
pub(in crate::gpu_world) struct Churn {
    evicted: HashMap<ChunkCoord, u64>,
}

impl Churn {
    /// Notes `c` evicted at `sync`.
    pub(in crate::gpu_world) fn evicted(&mut self, c: ChunkCoord, sync: u64) {
        self.evicted.insert(c, sync);
    }

    /// Counts `c` written at `sync`: replaced when it was evicted fewer than [`CHURN_SYNCS`]
    /// syncs ago (the eviction is then forgotten), else rewritten when it held a range before
    /// the write (`held`, a dirty placed chunk), else first.
    pub(in crate::gpu_world) fn written(
        &mut self,
        c: ChunkCoord,
        sync: u64,
        held: bool,
        st: &mut SyncStats,
    ) {
        match self.evicted.remove(&c) {
            Some(at) if sync - at < CHURN_SYNCS => st.light_replaced += 1,
            _ if held => st.light_rewritten += 1,
            _ => st.light_first += 1,
        }
    }

    /// Counts a refusal of `n` samples in `light_refused_free` when the free ranges below the
    /// high-water mark held at least `n` samples between them.
    pub(in crate::gpu_world) fn refused(&self, n: u32, r: &Ranges, st: &mut SyncStats) {
        if r.free_samples() >= u64::from(n) {
            st.light_refused_free += 1;
        }
    }

    /// The sync's end: the free samples and the longest free run into `st`, and the evictions
    /// older than the window forgotten.
    pub(in crate::gpu_world) fn end_sync(&mut self, sync: u64, r: &Ranges, st: &mut SyncStats) {
        st.light_free_samples = r.free_samples();
        st.light_longest_free = u64::from(r.longest_free());
        self.evicted.retain(|_, at| sync - *at < CHURN_SYNCS);
    }

    /// Evictions remembered.
    #[cfg(test)]
    pub(in crate::gpu_world) fn len(&self) -> usize {
        self.evicted.len()
    }
}
