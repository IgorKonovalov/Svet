//! Coarse level- and squared-distance-ring-bucketed upload order for the far field (ADR-0143).
//!
//! Replaces full-pending `BTreeSet<(OrderKey, ClipCoord)>` rebuilds on every focus or sun step
//! with per-level priority groups and `32` coarse squared-distance rings. Levels are classified
//! lazily coarsest-first in budgeted batches; individual rings sort lazily on first pop (`O(1)`
//! pop thereafter) and stale/evicted entries skip lazily on pop (`O(1)` `unpend`).

use super::*;

/// Priority groups per clip level in strict [`OrderKey`] order:
/// - Coarsest level (`level == levels`): `0` frustum, `1` margin, `2` caster, `5` out-of-view.
/// - Finer levels (`level < levels`): `0` frustum ring, `1` frustum fallback, `2` margin ring,
///   `3` margin fallback, `4` out-of-view ring, `5` out-of-view fallback.
const FAR_GROUPS: usize = 6;

/// Coarse squared clip-chunk distance rings per `(level, group)`.
const FAR_RINGS: usize = 32;

/// Chunks classified per budget clock check inside [`FarOrder::classify_level`].
const CLASSIFY_BATCH: usize = 64;

/// Pending count per level at or below which any near-chunk focus change re-buckets immediately
/// so small tests preserve exact per-chunk [`OrderKey`] ordering.
const SMALL_EXACT_LIMIT: usize = 512;

#[derive(Default)]
struct RingBucket {
    /// `(d2_voxels, coord)`, sorted descending once popped so `pop()` returns nearest first.
    items: Vec<(u64, ClipCoord)>,
    sorted: bool,
}

/// Per-level, coarse ring-bucketed upload scheduler replacing `BTreeSet<(OrderKey, ClipCoord)>`.
pub(super) struct FarOrder {
    level_at: [Option<OrderAt>; N_LEVELS],
    needs_rebucket: [bool; N_LEVELS],
    unclassified: [Vec<ClipCoord>; N_LEVELS],
    /// Out-of-cone coarsest-level chunks whose `sweeps_clip` caster test is deferred until
    /// higher-priority in-frustum (`0`) and turn-margin (`1`) buckets drain (ADR-0143).
    untested_casters: Vec<(u64, ClipCoord)>,
    buckets: [Vec<RingBucket>; N_LEVELS],
    /// Bit `r` is set when `buckets[l][g * FAR_RINGS + r].items` is non-empty.
    non_empty: [[u32; FAR_GROUPS]; N_LEVELS],
    radius: i32,
}

impl FarOrder {
    pub(super) fn new(radius: i32) -> Self {
        let make_level = || {
            (0..FAR_GROUPS * FAR_RINGS)
                .map(|_| RingBucket::default())
                .collect::<Vec<_>>()
        };
        Self {
            level_at: [None; N_LEVELS],
            needs_rebucket: [false; N_LEVELS],
            unclassified: Default::default(),
            untested_casters: Vec::new(),
            buckets: std::array::from_fn(|_| make_level()),
            non_empty: [[0; FAR_GROUPS]; N_LEVELS],
            radius,
        }
    }

    /// Queues a newly arrived (or released) pending clip chunk for lazy classification.
    pub(super) fn push(&mut self, at: ClipCoord) {
        let l = usize::from(at.level).saturating_sub(1);
        if l < N_LEVELS && !self.needs_rebucket[l] {
            self.unclassified[l].push(at);
        }
    }

    /// Updates ordering parameters for each active level. Marks a level for lazy re-bucketing
    /// only when its switch/view/levels changed or its clip-level focus moved (or on any near
    /// focus move while the level holds `<= 512` pending chunks).
    pub(super) fn sync_params(
        &mut self,
        focus: [i32; 3],
        switch: [u32; SWITCH_LEN],
        view: Option<StreamView>,
        levels: u8,
        pending_lens: [usize; N_LEVELS],
    ) {
        let target: OrderAt = (focus, switch, view, levels);
        for (l, &pending_len) in pending_lens
            .iter()
            .enumerate()
            .take(usize::from(levels).min(N_LEVELS))
        {
            let rebucket = match self.level_at[l] {
                None => true,
                Some((old_f, old_sw, old_v, old_lv)) => {
                    if old_sw != switch || old_lv != levels || old_v != view {
                        true
                    } else if old_f == focus {
                        false
                    } else if pending_len <= SMALL_EXACT_LIMIT {
                        true
                    } else {
                        let shift = 1i32 << (l + 1);
                        focus.map(|c| c.div_euclid(shift)) != old_f.map(|c| c.div_euclid(shift))
                    }
                }
            };
            if rebucket {
                self.level_at[l] = Some(target);
                for b in &mut self.buckets[l] {
                    b.items.clear();
                    b.sorted = false;
                }
                self.non_empty[l] = [0; FAR_GROUPS];
                self.unclassified[l].clear();
                if l + 1 == usize::from(levels) {
                    self.untested_casters.clear();
                }
                self.needs_rebucket[l] = true;
            }
        }
    }

    /// Returns the next highest-priority uploadable clip chunk across all levels, classifying
    /// coarsest-first in budgeted batches so finer levels never stall on large backlogs.
    pub(super) fn pop_next(
        &mut self,
        levels: u8,
        pending: &[HashSet<ClipCoord>; N_LEVELS],
        held_back: &HashSet<ClipCoord>,
        mut over_budget: impl FnMut() -> bool,
    ) -> Option<ClipCoord> {
        let lv = usize::from(levels).min(N_LEVELS);
        // Pass 1: in-view and caster groups (0..4), coarsest level first (ADR-0116).
        for l in (0..lv).rev() {
            if pending[l].is_empty() {
                self.clear_level_empty(l, l + 1 == lv);
                continue;
            }
            self.classify_level(l, &pending[l], held_back, &mut over_budget);
            let is_coarsest = l + 1 == lv;
            if is_coarsest {
                // Groups 0 (frustum) and 1 (margin) strictly precede casters (2), so test
                // `sweeps_clip` lazily only once groups 0 and 1 are empty.
                if let Some(at) = self.pop_group_range(l, 0..2, &pending[l], held_back) {
                    return Some(at);
                }
                if !self.unclassified[l].is_empty() && over_budget() {
                    return None;
                }
                self.classify_casters(l, &pending[l], held_back, &mut over_budget);
                if let Some(at) = self.pop_group_range(l, 2..3, &pending[l], held_back) {
                    return Some(at);
                }
                if !self.untested_casters.is_empty() && over_budget() {
                    return None;
                }
            } else {
                if let Some(at) = self.pop_group_range(l, 0..4, &pending[l], held_back) {
                    return Some(at);
                }
                if !self.unclassified[l].is_empty() && over_budget() {
                    return None;
                }
            }
        }
        // Pass 2: out-of-view groups (4..6), coarsest level first.
        for l in (0..lv).rev() {
            if pending[l].is_empty() {
                continue;
            }
            if l + 1 == lv && !self.untested_casters.is_empty() {
                self.classify_casters(l, &pending[l], held_back, &mut over_budget);
            }
            if let Some(at) = self.pop_group_range(l, 4..FAR_GROUPS, &pending[l], held_back) {
                return Some(at);
            }
        }
        None
    }

    fn clear_level_empty(&mut self, l: usize, is_coarsest: bool) {
        self.needs_rebucket[l] = false;
        self.unclassified[l].clear();
        if is_coarsest {
            self.untested_casters.clear();
        }
        if self.non_empty[l] != [0; FAR_GROUPS] {
            for b in &mut self.buckets[l] {
                b.items.clear();
                b.sorted = false;
            }
            self.non_empty[l] = [0; FAR_GROUPS];
        }
    }

    fn classify_casters(
        &mut self,
        l: usize,
        pending_l: &HashSet<ClipCoord>,
        held_back: &HashSet<ClipCoord>,
        over_budget: &mut impl FnMut() -> bool,
    ) {
        if self.untested_casters.is_empty() {
            return;
        }
        let Some((focus, _, view, _)) = self.level_at[l] else {
            return;
        };
        let level = (l + 1) as u8;
        let focus_cc = svet_world::ChunkCoord(focus);
        let level_center = focus.map(|c| c.div_euclid(1 << level));
        let r_max = self.radius.max(1) as usize;
        let ring_div = (3 * r_max * r_max / FAR_RINGS).max(1);
        let mut processed = 0usize;
        while let Some((d2, at)) = self.untested_casters.pop() {
            if !pending_l.contains(&at) || held_back.contains(&at) {
                continue;
            }
            let group = if view.is_some_and(|v| v.sweeps_clip(focus_cc, at)) {
                2
            } else {
                5
            };
            let cd2: i64 = (0..3)
                .map(|a| i64::from(at.chunk.0[a] - level_center[a]).pow(2))
                .sum();
            let ring = (cd2.max(0) as usize / ring_div).min(FAR_RINGS - 1);
            let idx = group * FAR_RINGS + ring;
            let bucket = &mut self.buckets[l][idx];
            bucket.items.push((d2, at));
            bucket.sorted = false;
            self.non_empty[l][group] |= 1u32 << ring;
            processed += 1;
            if processed.is_multiple_of(CLASSIFY_BATCH) && over_budget() {
                break;
            }
        }
    }

    fn pop_group_range(
        &mut self,
        l: usize,
        groups: std::ops::Range<usize>,
        pending_l: &HashSet<ClipCoord>,
        held_back: &HashSet<ClipCoord>,
    ) -> Option<ClipCoord> {
        for g in groups {
            while self.non_empty[l][g] != 0 {
                let r = self.non_empty[l][g].trailing_zeros() as usize;
                let idx = g * FAR_RINGS + r;
                let b = &mut self.buckets[l][idx];
                if !b.sorted {
                    b.items.sort_unstable_by(|a, b| b.cmp(a));
                    b.sorted = true;
                }
                while let Some((_, at)) = b.items.pop() {
                    if pending_l.contains(&at) && !held_back.contains(&at) {
                        if b.items.is_empty() {
                            self.non_empty[l][g] &= !(1u32 << r);
                        }
                        return Some(at);
                    }
                }
                self.non_empty[l][g] &= !(1u32 << r);
            }
        }
        None
    }

    fn classify_level(
        &mut self,
        l: usize,
        pending_l: &HashSet<ClipCoord>,
        held_back: &HashSet<ClipCoord>,
        over_budget: &mut impl FnMut() -> bool,
    ) {
        if self.needs_rebucket[l] {
            self.needs_rebucket[l] = false;
            self.unclassified[l].clear();
            self.unclassified[l].extend(pending_l.iter().copied());
        }
        if self.unclassified[l].is_empty() {
            return;
        }
        let Some((focus, switch, view, levels)) = self.level_at[l] else {
            return;
        };
        let level = (l + 1) as u8;
        let f = focus.map(|c| f64::from(c) * 64.0 + 32.0);
        let span = (64i64 << level) as f64;
        let half_diag = span * 0.5 * 3f64.sqrt();
        let start = f64::from(f32::from_bits(switch[l]));
        let fallback_d2_limit =
            (level < levels && start > half_diag).then(|| (start - half_diag).powi(2));
        let focus_cc = svet_world::ChunkCoord(focus);
        let level_center = focus.map(|c| c.div_euclid(1 << level));
        let r_max = self.radius.max(1) as usize;
        let ring_div = (3 * r_max * r_max / FAR_RINGS).max(1);
        let is_coarsest = level >= levels;

        let mut processed = 0usize;
        while let Some(at) = self.unclassified[l].pop() {
            if !pending_l.contains(&at) || held_back.contains(&at) {
                continue;
            }
            let lo = at.min_voxel();
            let d2: f64 = (0..3)
                .map(|a| (lo[a] as f64 + span * 0.5 - f[a]).powi(2))
                .sum();
            let in_frustum = view.is_none_or(|v| v.frustum_holds_clip(focus_cc, at));
            let in_cone = in_frustum || view.is_none_or(|v| v.holds_clip(focus_cc, at));
            let group = if is_coarsest {
                if !in_cone {
                    self.untested_casters.push((d2 as u64, at));
                    processed += 1;
                    if processed.is_multiple_of(CLASSIFY_BATCH) && over_budget() {
                        break;
                    }
                    continue;
                } else if in_frustum {
                    0
                } else {
                    1
                }
            } else {
                let fallback = fallback_d2_limit.is_some_and(|lim| d2 < lim);
                if !in_cone {
                    4 + usize::from(fallback)
                } else if in_frustum {
                    usize::from(fallback)
                } else {
                    2 + usize::from(fallback)
                }
            };
            let cd2: i64 = (0..3)
                .map(|a| i64::from(at.chunk.0[a] - level_center[a]).pow(2))
                .sum();
            let ring = (cd2.max(0) as usize / ring_div).min(FAR_RINGS - 1);
            let idx = group * FAR_RINGS + ring;
            let bucket = &mut self.buckets[l][idx];
            bucket.items.push((d2 as u64, at));
            bucket.sorted = false;
            self.non_empty[l][group] |= 1u32 << ring;
            processed += 1;
            if processed.is_multiple_of(CLASSIFY_BATCH) && over_budget() {
                break;
            }
        }
    }
}
