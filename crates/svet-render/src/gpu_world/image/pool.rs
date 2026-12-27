//! Coordinate-sharded distance-evicting [`ImagePool`] backing [`super::ImageHook`] (ADR-0143).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use super::{MaterialFlags, SlotImage};
use svet_world::ChunkCoord;

/// Bit mask for a signed 21-bit chunk coordinate component (`[-1_048_576, 1_048_575]`).
const FOCUS_COORD_MASK: u64 = (1u64 << 21) - 1;
const FOCUS_COORD_MIN: i32 = -(1 << 20);
const FOCUS_COORD_MAX: i32 = (1 << 20) - 1;
const FOCUS_VALID_BIT: u64 = 1u64 << 63;

pub(super) fn pack_focus(c: ChunkCoord) -> u64 {
    let [x, y, z] = c.0;
    if !(FOCUS_COORD_MIN..=FOCUS_COORD_MAX).contains(&x)
        || !(FOCUS_COORD_MIN..=FOCUS_COORD_MAX).contains(&y)
        || !(FOCUS_COORD_MIN..=FOCUS_COORD_MAX).contains(&z)
    {
        return 0;
    }
    let ux = (i64::from(x) as u64) & FOCUS_COORD_MASK;
    let uy = (i64::from(y) as u64) & FOCUS_COORD_MASK;
    let uz = (i64::from(z) as u64) & FOCUS_COORD_MASK;
    FOCUS_VALID_BIT | ux | (uy << 21) | (uz << 42)
}

pub(super) fn unpack_focus(raw: u64) -> ChunkCoord {
    if raw & FOCUS_VALID_BIT == 0 {
        return ChunkCoord([0; 3]);
    }
    let sign_extend = |bits: u64| ((bits as i32) << 11) >> 11;
    ChunkCoord([
        sign_extend(raw & FOCUS_COORD_MASK),
        sign_extend((raw >> 21) & FOCUS_COORD_MASK),
        sign_extend((raw >> 42) & FOCUS_COORD_MASK),
    ])
}

pub(super) struct PoolEntry {
    pub(super) image: SlotImage,
    pub(super) bytes: usize,
    pub(super) generation: u64,
    pub(super) live: Arc<AtomicBool>,
}

/// Coordinate-hashed mutex shards for [`super::ImageHook`] when
/// `cap >= IMAGE_POOL_SHARDS * MIN_SHARD_CAP_BYTES` (`32` shards at default `64 MiB`),
/// eliminating multi-worker single-mutex contention against render-thread `HeldImage::take()`.
pub(super) const IMAGE_POOL_SHARDS: usize = 32;
pub(super) const MIN_SHARD_CAP_BYTES: usize = 2 << 20;

/// Distance-evicting bounded pool of worker-packed [`SlotImage`]s (ADR-0143): holds at most
/// `cap` bytes of live images and evicts the farthest entries (`d2_far > d2_new`) whenever a
/// nearer chunk arrives at a full pool.
#[derive(Default)]
pub(super) struct ImagePool {
    pub(super) next_gen: u64,
    pub(super) entries: HashMap<ChunkCoord, PoolEntry>,
    pub(super) held_bytes: usize,
}

pub(super) struct PoolShard {
    pub(super) pool: Mutex<ImagePool>,
}

impl PoolShard {
    pub(super) fn lock_pool(&self) -> std::sync::MutexGuard<'_, ImagePool> {
        self.pool.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn try_lock_pool(&self) -> Option<std::sync::MutexGuard<'_, ImagePool>> {
        match self.pool.try_lock() {
            Ok(g) => Some(g),
            Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }
}

/// Evicts strictly farther entries (`d2_far > d2_new`) from `pool` until at least `need` bytes
/// are freed (or no strictly farther entries remain), returning the freed byte count.
pub(super) fn evict_farther_from_pool(
    pool: &mut ImagePool,
    focus: ChunkCoord,
    skip: ChunkCoord,
    d2_new: i64,
    need: usize,
    dropped: &mut Vec<SlotImage>,
) -> usize {
    if need == 0 || pool.entries.is_empty() {
        return 0;
    }
    // Fast single-victim linear scan (zero allocations in the 99% 1-for-1 case).
    let mut best: Option<(i64, ChunkCoord, usize)> = None;
    let mut evictable = 0usize;
    for (&c, e) in &pool.entries {
        if c == skip {
            continue;
        }
        let d2 = c.distance2(focus);
        if d2 > d2_new {
            evictable += e.bytes;
            if best.is_none_or(|b| (d2, c) > (b.0, b.1)) {
                best = Some((d2, c, e.bytes));
            }
        }
    }
    if evictable == 0 {
        return 0;
    }
    if let Some((_, far_c, far_b)) = best
        && far_b >= need
    {
        if let Some(old) = pool.entries.remove(&far_c) {
            old.live.store(false, Ordering::Relaxed);
            pool.held_bytes -= old.bytes;
            let b = old.bytes;
            dropped.push(old.image);
            return b;
        }
        return 0;
    }
    let mut candidates = Vec::new();
    for &c in pool.entries.keys() {
        if c == skip {
            continue;
        }
        let d2 = c.distance2(focus);
        if d2 > d2_new {
            candidates.push((d2, c));
        }
    }
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    let mut freed = 0usize;
    for (_, far_c) in candidates {
        if freed >= need {
            break;
        }
        if let Some(old) = pool.entries.remove(&far_c) {
            old.live.store(false, Ordering::Relaxed);
            pool.held_bytes -= old.bytes;
            freed += old.bytes;
            dropped.push(old.image);
        }
    }
    freed
}

pub(super) fn shard_index(coord: ChunkCoord, shard_count: usize) -> usize {
    if shard_count <= 1 {
        return 0;
    }
    let h = (coord.0[0] as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (coord.0[1] as u32 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (coord.0[2] as u32 as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((h ^ (h >> 30)) as usize) % shard_count
}

/// What the hook's images share: the flags they are packed under, the switch, the cap, the
/// coordinate-sharded distance-evicting [`ImagePool`]s, the live camera focus and the counters.
pub(super) struct HookShared {
    pub(super) flags: MaterialFlags,
    pub(super) workers: AtomicBool,
    pub(super) cap: usize,
    pub(super) focus: AtomicU64,
    pub(super) shards: Box<[PoolShard]>,
    pub(super) held: AtomicUsize,
    pub(super) peak: AtomicUsize,
    pub(super) made: AtomicU64,
    pub(super) refused: AtomicU64,
    pub(super) ns: AtomicU64,
}

impl HookShared {
    pub(super) fn set_focus(&self, focus: ChunkCoord) {
        self.focus.store(pack_focus(focus), Ordering::Relaxed);
    }

    pub(super) fn focus(&self) -> ChunkCoord {
        unpack_focus(self.focus.load(Ordering::Relaxed))
    }

    pub(super) fn shard_of(&self, coord: ChunkCoord) -> (usize, &PoolShard) {
        let idx = shard_index(coord, self.shards.len());
        (idx, &self.shards[idx])
    }

    /// Atomically reserves `bytes` under `self.cap`; returns `Ok(new_held)` on success or
    /// `Err(deficit)` (how many bytes must be freed) when full.
    pub(super) fn try_reserve(&self, bytes: usize) -> Result<usize, usize> {
        let mut cur = self.held.load(Ordering::Relaxed);
        loop {
            let Some(next) = cur.checked_add(bytes) else {
                return Err(bytes);
            };
            if next > self.cap {
                return Err(next - self.cap);
            }
            match self
                .held
                .compare_exchange_weak(cur, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return Ok(next),
                Err(actual) => cur = actual,
            }
        }
    }

    /// Reserves `extra` bytes under `self.cap`, evicting strictly farther entries (`d2 > d2_new`)
    /// from `pool` first and peer shards via non-blocking `try_lock` if needed.
    #[allow(
        clippy::too_many_arguments,
        reason = "shard index, pool guard, focus, coord, distance, deficit and drop sink are distinct"
    )]
    pub(super) fn reserve_or_evict(
        &self,
        shard_idx: usize,
        pool: &mut ImagePool,
        focus: ChunkCoord,
        coord: ChunkCoord,
        d2_new: i64,
        extra: usize,
        dropped: &mut Vec<SlotImage>,
    ) -> Option<usize> {
        let need = match self.try_reserve(extra) {
            Ok(h) => return Some(h),
            Err(need) => need,
        };
        if self.shards.len() == 1 {
            let avail: usize = pool
                .entries
                .iter()
                .filter(|&(&c, _)| c != coord && c.distance2(focus) > d2_new)
                .map(|(_, e)| e.bytes)
                .sum();
            if avail < need {
                return None;
            }
        }
        let mut freed = evict_farther_from_pool(pool, focus, coord, d2_new, need, dropped);
        if freed > 0 {
            self.held.fetch_sub(freed, Ordering::Relaxed);
        }
        if self.shards.len() > 1 && freed < need {
            let n = self.shards.len();
            for step in 1..n {
                if freed >= need {
                    break;
                }
                let peer = &self.shards[(shard_idx + step) % n];
                if let Some(mut p) = peer.try_lock_pool() {
                    let got = evict_farther_from_pool(
                        &mut p,
                        focus,
                        coord,
                        d2_new,
                        need - freed,
                        dropped,
                    );
                    if got > 0 {
                        self.held.fetch_sub(got, Ordering::Relaxed);
                        freed += got;
                    }
                }
            }
        }
        self.try_reserve(extra).ok()
    }
}
