//! Light-sample buffer range allocator (Plan 0151 Phase 4): quarter-step size bins with
//! `O(log F)` Best-Fit lookup and 1D buffer-offset sliding-window eviction over `d > d2` chunks.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use svet_world::ChunkCoord;

use super::super::SyncStats;

/// Quarter-step size bin for `n` samples inside a buffer of `samples` slots: exact for `n <= 8`,
/// quarter-steps between consecutive powers of two above that, clamped to `samples` when
/// `n <= samples` so a chunk that fits the buffer never rounds past it.
pub(super) fn bin_len(n: u32, samples: u32) -> u32 {
    if n == 0 || n > samples {
        return n;
    }
    if n <= 4 {
        return n;
    }
    let p = 1u32 << (31 - (n - 1).leading_zeros());
    let step = p >> 2;
    n.div_ceil(step).saturating_mul(step).min(samples)
}

/// A range released or forgotten from [`Ranges`]: `start` and reserved `cap` (what is freed and
/// zeroed in the buffer), and exact written `len` (what is subtracted from live samples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Released {
    pub(super) start: u32,
    pub(super) len: u32,
    pub(super) cap: u32,
}

/// Outcome of [`Ranges::place`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlaceOutcome {
    /// Placed at buffer offset `start`.
    Placed(u32),
    /// Refused: no free run or contiguous `d > d2` window holds the binned reservation.
    /// `any_far` is false when zero placed chunks lie strictly beyond `d2`.
    Refused { any_far: bool },
}

#[derive(Clone, Copy)]
struct HeldRange {
    start: u32,
    len: u32,
    cap: u32,
    power: f32,
}

/// Ranking key for minimal contiguous 1D eviction windows (lower is better): fewest evicted
/// chunks, farthest nearest-victim (`Reverse(min_d2)`), fewest evicted reserved samples (absorbs
/// adjacent free gaps), farthest max-victim (`Reverse(max_d2)`), highest start (`Reverse(start)`).
type WindowKey = (usize, Reverse<i64>, u64, Reverse<i64>, Reverse<u32>);

/// The light-sample buffer's ranges: free runs below `high` indexed by start (for `O(log F)`
/// neighbour coalescing) and by `(len, start)` (for `O(log F)` Best-Fit), each placed chunk's
/// exact sample span, binned reservation and power, and placed plus forgotten-not-yet-freed spans
/// ordered by buffer offset (`by_start`, `None` marking a pending-free barrier) for 1D
/// sliding-window eviction without per-focus distance-index rebuilds.
#[derive(Clone)]
pub(in crate::gpu_world) struct Ranges {
    samples: u32,
    free_by_start: BTreeMap<u32, u32>,
    free_by_len: BTreeSet<(u32, u32)>,
    free_samples: u64,
    high: u32,
    held: HashMap<ChunkCoord, HeldRange>,
    by_start: BTreeMap<u32, (u32, Option<ChunkCoord>)>,
    seg_buf: Vec<(u32, u32, ChunkCoord, i64)>,
    /// Linear-scan Best-Fit and 1D window selection over `free_by_start` and `held`: the
    /// reference the indexed paths are tested against.
    #[cfg(test)]
    pub(super) linear: bool,
}

impl Ranges {
    /// No range placed in a buffer of `samples` samples.
    pub(super) fn new(samples: u32) -> Self {
        Self {
            samples,
            free_by_start: BTreeMap::new(),
            free_by_len: BTreeSet::new(),
            free_samples: 0,
            high: 0,
            held: HashMap::new(),
            by_start: BTreeMap::new(),
            seg_buf: Vec::new(),
            #[cfg(test)]
            linear: false,
        }
    }

    /// `coord`'s exact written sample range, start and length.
    pub(super) fn get(&self, coord: ChunkCoord) -> Option<(u32, u32)> {
        self.held.get(&coord).map(|h| (h.start, h.len))
    }

    /// Sets placed chunk `coord`'s power.
    pub(super) fn set_power(&mut self, coord: ChunkCoord, power: f32) {
        if let Some(h) = self.held.get_mut(&coord) {
            h.power = power;
        }
    }

    /// Free ranges below the high-water mark.
    pub(in crate::gpu_world) fn free_count(&self) -> usize {
        self.free_by_start.len()
    }

    /// The samples of the free ranges below the high-water mark.
    pub(in crate::gpu_world) fn free_samples(&self) -> u64 {
        self.free_samples
    }

    /// The longest free range below the high-water mark, 0 with none.
    pub(in crate::gpu_world) fn longest_free(&self) -> u32 {
        self.free_by_len.last().map_or(0, |&(len, _)| len)
    }

    fn put(&mut self, start: u32, len: u32) {
        self.free_by_start.insert(start, len);
        self.free_by_len.insert((len, start));
        self.free_samples += u64::from(len);
    }

    fn take(&mut self, start: u32, len: u32) {
        self.free_by_start.remove(&start);
        self.free_by_len.remove(&(len, start));
        self.free_samples -= u64::from(len);
    }

    fn free_before(&self, start: u32) -> Option<(u32, u32)> {
        self.free_by_start
            .range(..start)
            .next_back()
            .map(|(&s, &l)| (s, l))
            .filter(|&(s, l)| s + l == start)
    }

    /// The samples from 0 to the high-water mark.
    pub(in crate::gpu_world) fn high(&self) -> u32 {
        self.high
    }

    /// Whether `n` samples (at their quarter-step binned reservation) could be placed without an
    /// eviction: a free range holds them, or the samples above the high-water mark do. No samples
    /// always fit.
    pub(super) fn fits(&self, n: u32) -> bool {
        if n == 0 {
            return true;
        }
        let cap = bin_len(n, self.samples);
        self.longest_free() >= cap
            || u64::from(self.high) + u64::from(cap) <= u64::from(self.samples)
    }

    /// Places `n` samples of `coord` (reserving `bin_len(n, samples)` slots), which holds no
    /// range, at squared chunk distance `d2` from `focus`: the tightest Best-Fit free run (lowest
    /// start on tie), else headroom above `high`. When neither fits, a single pass over `by_start`
    /// finds the minimal contiguous 1D sliding window of `d > d2` placed ranges (absorbing
    /// adjacent free runs and headroom) whose release opens `>= cap` samples. Evicts nothing when
    /// no such window exists.
    pub(super) fn place(
        &mut self,
        coord: ChunkCoord,
        n: u32,
        d2: i64,
        focus: ChunkCoord,
        evicted: &mut Vec<(ChunkCoord, Released)>,
        st: &mut SyncStats,
    ) -> PlaceOutcome {
        debug_assert!(!self.held.contains_key(&coord));
        let cap = bin_len(n, self.samples);
        if let Some(start) = self.alloc(cap, &mut st.light_fit_steps) {
            return PlaceOutcome::Placed(self.hold(coord, start, n, cap));
        }
        if cap > self.samples {
            let any_far = self.held.keys().any(|c| c.distance2(focus) > d2);
            return PlaceOutcome::Refused { any_far };
        }
        let (victims, any_far) =
            self.find_eviction_window(cap, focus, d2, &mut st.light_victim_steps);
        let Some(victims) = victims else {
            return PlaceOutcome::Refused { any_far };
        };
        for v in victims {
            let r = self.release(v).expect("a victim holds a range");
            evicted.push((v, r));
        }
        let start = self
            .alloc(cap, &mut st.light_fit_steps)
            .expect("the evicted 1D window freed a contiguous span >= cap");
        PlaceOutcome::Placed(self.hold(coord, start, n, cap))
    }

    fn hold(&mut self, coord: ChunkCoord, start: u32, len: u32, cap: u32) -> u32 {
        self.held.insert(
            coord,
            HeldRange {
                start,
                len,
                cap,
                power: 0.0,
            },
        );
        if cap > 0 {
            self.by_start.insert(start, (cap, Some(coord)));
        }
        start
    }

    fn find_eviction_window(
        &mut self,
        cap: u32,
        focus: ChunkCoord,
        d2: i64,
        steps: &mut u64,
    ) -> (Option<Vec<ChunkCoord>>, bool) {
        let mut best_key: Option<WindowKey> = None;
        let mut best_victims: Vec<ChunkCoord> = Vec::new();
        let mut any_far = false;
        let mut seg_start = 0u32;
        let mut seg = std::mem::take(&mut self.seg_buf);
        seg.clear();

        #[cfg(test)]
        if self.linear {
            let mut entries: Vec<(u32, u32, Option<ChunkCoord>)> = self
                .held
                .iter()
                .filter(|(_, h)| h.cap > 0)
                .map(|(&c, h)| (h.start, h.cap, Some(c)))
                .chain(
                    self.by_start
                        .iter()
                        .filter(|(_, (_, entry))| entry.is_none())
                        .map(|(&s, &(l, _))| (s, l, None)),
                )
                .collect();
            entries.sort_unstable_by_key(|&(s, _, _)| s);
            for (start, len, entry) in entries {
                *steps += 1;
                let far = entry.and_then(|c| {
                    let dist2 = c.distance2(focus);
                    (dist2 > d2).then_some((c, dist2))
                });
                if let Some((c, dist2)) = far {
                    any_far = true;
                    seg.push((start, len, c, dist2));
                } else {
                    eval_segment(
                        &seg,
                        seg_start,
                        start,
                        cap,
                        &mut best_key,
                        &mut best_victims,
                    );
                    seg.clear();
                    seg_start = start + len;
                }
            }
            eval_segment(
                &seg,
                seg_start,
                self.samples,
                cap,
                &mut best_key,
                &mut best_victims,
            );
            seg.clear();
            self.seg_buf = seg;
            return (best_key.map(|_| best_victims), any_far);
        }

        for (&start, &(len, entry)) in &self.by_start {
            *steps += 1;
            let far = entry.and_then(|c| {
                let dist2 = c.distance2(focus);
                (dist2 > d2).then_some((c, dist2))
            });
            if let Some((c, dist2)) = far {
                any_far = true;
                seg.push((start, len, c, dist2));
            } else {
                eval_segment(
                    &seg,
                    seg_start,
                    start,
                    cap,
                    &mut best_key,
                    &mut best_victims,
                );
                seg.clear();
                seg_start = start + len;
            }
        }
        eval_segment(
            &seg,
            seg_start,
            self.samples,
            cap,
            &mut best_key,
            &mut best_victims,
        );
        seg.clear();
        self.seg_buf = seg;
        (best_key.map(|_| best_victims), any_far)
    }

    /// Removes `coord`'s range from the placed chunks without freeing its span yet: the span
    /// stays in `by_start` as an un-evictable barrier (`None`) until [`Ranges::free_range`]
    /// returns it, so a `place` call before that flush cannot assume it is free.
    pub(super) fn forget(&mut self, coord: ChunkCoord) -> Option<Released> {
        let h = self.held.remove(&coord)?;
        if h.cap > 0 {
            self.by_start.insert(h.start, (h.cap, None));
        }
        Some(Released {
            start: h.start,
            len: h.len,
            cap: h.cap,
        })
    }

    /// Removes `coord`'s range from the placed chunks and frees its reserved span.
    pub(super) fn release(&mut self, coord: ChunkCoord) -> Option<Released> {
        let r = self.forget(coord)?;
        self.free_range((r.start, r.cap));
        Some(r)
    }

    /// Best-Fit allocation of `cap` slots: smallest free run `>= cap` (lowest start on tie), else
    /// headroom above `high`; `None` when no run holds `cap`.
    pub(super) fn alloc(&mut self, cap: u32, steps: &mut u64) -> Option<u32> {
        if cap == 0 {
            return Some(self.high);
        }
        #[cfg(test)]
        let fit = if self.linear {
            *steps += self.free_by_start.len() as u64;
            self.free_by_start
                .iter()
                .filter(|&(_, &l)| l >= cap)
                .min_by_key(|&(&s, &l)| (l, s))
                .map(|(&s, &l)| (s, l))
        } else {
            *steps += 1;
            self.free_by_len
                .range((cap, 0)..)
                .next()
                .map(|&(l, s)| (s, l))
        };
        #[cfg(not(test))]
        let fit = {
            *steps += 1;
            self.free_by_len
                .range((cap, 0)..)
                .next()
                .map(|&(l, s)| (s, l))
        };
        if let Some((start, len)) = fit {
            self.take(start, len);
            if len > cap {
                self.put(start + cap, len - cap);
            }
            return Some(start);
        }
        let start = self.high;
        if u64::from(start) + u64::from(cap) > u64::from(self.samples) {
            return None;
        }
        self.high += cap;
        Some(start)
    }

    /// Returns a reserved range `(start, cap)` to the free ranges, merged with its neighbours; a
    /// free range reaching the high-water mark lowers it instead.
    pub(super) fn free_range(&mut self, (mut start, mut len): (u32, u32)) {
        if len == 0 {
            return;
        }
        let removed = self.by_start.remove(&start);
        debug_assert_eq!(removed, Some((len, None)));
        if let Some((s, l)) = self.free_before(start) {
            self.take(s, l);
            start = s;
            len += l;
        }
        if let Some(&l) = self.free_by_start.get(&(start + len)) {
            self.take(start + len, l);
            len += l;
        }
        if start + len == self.high {
            self.high = start;
        } else {
            self.put(start, len);
        }
    }

    /// Placed chunk coordinates.
    pub(super) fn placed_coords(&self) -> impl Iterator<Item = ChunkCoord> + '_ {
        self.held.keys().copied()
    }

    /// The placed chunks: coordinate, start, exact written length and power.
    pub(super) fn placed_power(&self) -> impl Iterator<Item = (ChunkCoord, u32, u32, f32)> + '_ {
        self.held.iter().map(|(c, h)| (*c, h.start, h.len, h.power))
    }

    /// Placed chunks with `(start, len, cap)`, for tests.
    #[cfg(test)]
    pub(super) fn placed_ranges(&self) -> impl Iterator<Item = (ChunkCoord, (u32, u32, u32))> + '_ {
        self.held.iter().map(|(c, h)| (*c, (h.start, h.len, h.cap)))
    }

    /// The free ranges by start, for tests.
    #[cfg(test)]
    pub(super) fn free_ranges(&self) -> Vec<(u32, u32)> {
        self.free_by_start.iter().map(|(&s, &l)| (s, l)).collect()
    }

    /// Forgotten spans awaiting `free_range`, ordered by start, for tests.
    #[cfg(test)]
    pub(super) fn pending_free_ranges(&self) -> Vec<(u32, u32)> {
        self.by_start
            .iter()
            .filter(|(_, (_, entry))| entry.is_none())
            .map(|(&s, &(l, _))| (s, l))
            .collect()
    }
}

/// Evaluates every minimal contiguous eviction window `[l..=r]` inside barrier-free segment `seg`
/// (`[seg_start..seg_end)`) that opens at least `cap` contiguous samples.
fn eval_segment(
    seg: &[(u32, u32, ChunkCoord, i64)],
    seg_start: u32,
    seg_end: u32,
    cap: u32,
    best_key: &mut Option<WindowKey>,
    best_victims: &mut Vec<ChunkCoord>,
) {
    if seg.is_empty() || seg_end - seg_start < cap {
        return;
    }
    let mut l = 0usize;
    let mut evicted_caps = 0u64;
    for r in 0..seg.len() {
        evicted_caps += u64::from(seg[r].1);
        let end = if r + 1 == seg.len() {
            seg_end
        } else {
            seg[r + 1].0
        };
        let start_l = if l == 0 {
            seg_start
        } else {
            seg[l - 1].0 + seg[l - 1].1
        };
        if end - start_l < cap {
            continue;
        }
        while l < r {
            let next_start = seg[l].0 + seg[l].1;
            if end - next_start >= cap {
                evicted_caps -= u64::from(seg[l].1);
                l += 1;
            } else {
                break;
            }
        }
        let count = r - l + 1;
        let win_start = if l == 0 {
            seg_start
        } else {
            seg[l - 1].0 + seg[l - 1].1
        };
        let (mut min_d2, mut max_d2) = (i64::MAX, i64::MIN);
        for &(_, _, _, d) in &seg[l..=r] {
            min_d2 = min_d2.min(d);
            max_d2 = max_d2.max(d);
        }
        let key: WindowKey = (
            count,
            Reverse(min_d2),
            evicted_caps,
            Reverse(max_d2),
            Reverse(win_start),
        );
        if best_key.is_none_or(|bk| key < bk) {
            *best_key = Some(key);
            best_victims.clear();
            best_victims.extend(seg[l..=r].iter().map(|&(_, _, c, _)| c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::churn::Churn;
    use super::*;

    fn farthest_first(
        mut r: Ranges,
        n: u32,
        d2: i64,
        focus: ChunkCoord,
    ) -> (Option<u32>, Vec<ChunkCoord>) {
        let cap = bin_len(n, u32::MAX);
        let (mut steps, mut victims) = (0, Vec::new());
        loop {
            if let Some(start) = r.alloc(cap, &mut steps) {
                return (Some(start), victims);
            }
            let Some(v) = r
                .placed_coords()
                .map(|c| (c.distance2(focus), c.0, c))
                .filter(|&(d, _, _)| d > d2)
                .max()
                .map(|(_, _, c)| c)
            else {
                return (None, victims);
            };
            r.release(v);
            victims.push(v);
        }
    }

    /// Plan 0151 Phase 4: quarter-step binning, Best-Fit reuse (smallest fitting free run, lowest
    /// start on tie), and zero per-focus rebuild steps when a placement fits without eviction.
    #[test]
    fn quarter_step_bins_best_fit_and_unit_focus_steps() {
        assert_eq!(bin_len(0, 1000), 0);
        for n in 1..=8 {
            assert_eq!(bin_len(n, 1000), n);
        }
        assert_eq!(bin_len(9, 1000), 10);
        assert_eq!(bin_len(56, 1000), 56);
        assert_eq!(bin_len(60, 1000), 64);
        assert_eq!(bin_len(256, 1000), 256);
        assert_eq!(bin_len(6797, 1 << 20), 7168);
        assert_eq!(bin_len(8192, 1 << 20), 8192);
        assert_eq!(bin_len(97, 100), 100);
        assert_eq!(bin_len(101, 100), 101);

        let mut r = Ranges::new(1024);
        let mut st = SyncStats::default();
        let mut ev = Vec::new();
        let f = ChunkCoord([0; 3]);
        let c0 = ChunkCoord([1, 0, 0]);
        let c1 = ChunkCoord([2, 0, 0]);
        let c2 = ChunkCoord([3, 0, 0]);
        let c3 = ChunkCoord([4, 0, 0]);
        r.place(c0, 256, 1, f, &mut ev, &mut st);
        r.place(c1, 64, 4, f, &mut ev, &mut st);
        r.place(c2, 64, 9, f, &mut ev, &mut st);
        r.place(c3, 64, 16, f, &mut ev, &mut st);
        r.release(c0); // free [0..256)
        r.release(c2); // free [320..384)
        let incoming = ChunkCoord([5, 0, 0]);
        assert_eq!(
            r.place(incoming, 60, 25, f, &mut ev, &mut st),
            PlaceOutcome::Placed(320)
        );
        assert_eq!(r.get(incoming), Some((320, 60)));

        let mut r2 = Ranges::new(100_000);
        for i in 0..200 {
            r2.place(
                ChunkCoord([i, 0, 0]),
                64,
                i64::from(i * i),
                f,
                &mut ev,
                &mut st,
            );
        }
        let mut step_st = SyncStats::default();
        let moved_focus = ChunkCoord([1, 0, 0]);
        assert!(matches!(
            r2.place(
                ChunkCoord([201, 0, 0]),
                64,
                40_000,
                moved_focus,
                &mut ev,
                &mut step_st
            ),
            PlaceOutcome::Placed(_)
        ));
        assert_eq!(step_st.light_fit_steps, 1);
        assert_eq!(step_st.light_victim_steps, 0);
    }

    /// Plan 0151 Phase 4: a large incoming emitter chunk evicts a minimal contiguous 1D span of
    /// `d > d2` ranges rather than scattered far chunks.
    #[test]
    fn large_incoming_chunk_evicts_minimal_contiguous_1d_span() {
        let focus = ChunkCoord([0; 3]);
        const SAMPLES: u32 = 8_192;
        let mut r = Ranges::new(SAMPLES);
        let mut st = SyncStats::default();
        let mut ev = Vec::new();
        let barriers = [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
            [1, 1, 0],
            [-1, 1, 0],
            [1, -1, 0],
            [-1, -1, 0],
            [1, 0, 1],
            [-1, 0, 1],
        ];
        for (k, &b) in barriers.iter().enumerate() {
            let far = ChunkCoord([30 + k as i32, 0, 0]);
            assert!(matches!(
                r.place(far, 256, far.distance2(focus), focus, &mut ev, &mut st),
                PlaceOutcome::Placed(_)
            ));
            let bar = ChunkCoord(b);
            assert!(matches!(
                r.place(bar, 256, bar.distance2(focus), focus, &mut ev, &mut st),
                PlaceOutcome::Placed(_)
            ));
        }
        let pair_a = ChunkCoord([10, 0, 0]);
        let pair_b = ChunkCoord([11, 0, 0]);
        assert_eq!(
            r.place(pair_a, 1024, 100, focus, &mut ev, &mut st),
            PlaceOutcome::Placed(6_144)
        );
        assert_eq!(
            r.place(pair_b, 1024, 121, focus, &mut ev, &mut st),
            PlaceOutcome::Placed(7_168)
        );
        assert!(ev.is_empty());

        let incoming = ChunkCoord([2, 0, 0]);
        let (want, oracle) = farthest_first(r.clone(), 2048, 4, focus);
        assert_eq!(want, Some(6_144));
        assert_eq!(oracle.len(), 14);

        let out = r.place(incoming, 2048, 4, focus, &mut ev, &mut st);
        assert_eq!(out, PlaceOutcome::Placed(6_144));
        let victims: Vec<ChunkCoord> = ev.iter().map(|&(c, _)| c).collect();
        assert_eq!(victims, vec![pair_a, pair_b]);
        assert!(victims.iter().all(|c| c.distance2(focus) > 4));
        for k in 0..12i32 {
            assert!(r.get(ChunkCoord([30 + k, 0, 0])).is_some());
        }
    }

    /// Unbinned First-Fit + 3D farthest-first reference model for seeded flight churn comparison.
    struct LegacyRanges {
        samples: u32,
        free: BTreeMap<u32, u32>,
        high: u32,
        held: HashMap<ChunkCoord, (u32, u32)>,
    }

    impl LegacyRanges {
        fn new(samples: u32) -> Self {
            Self {
                samples,
                free: BTreeMap::new(),
                high: 0,
                held: HashMap::new(),
            }
        }

        fn alloc(&mut self, n: u32) -> Option<u32> {
            let fit = self
                .free
                .iter()
                .find(|&(_, &l)| l >= n)
                .map(|(&s, &l)| (s, l));
            if let Some((start, len)) = fit {
                self.free.remove(&start);
                if len > n {
                    self.free.insert(start + n, len - n);
                }
                return Some(start);
            }
            if u64::from(self.high) + u64::from(n) > u64::from(self.samples) {
                return None;
            }
            let s = self.high;
            self.high += n;
            Some(s)
        }

        fn release(&mut self, c: ChunkCoord) -> Option<(u32, u32)> {
            let (mut start, mut len) = self.held.remove(&c)?;
            if let Some((&s, &l)) = self.free.range(..start).next_back()
                && s + l == start
            {
                self.free.remove(&s);
                start = s;
                len += l;
            }
            if let Some(&l) = self.free.get(&(start + len)) {
                self.free.remove(&(start + len));
                len += l;
            }
            if start + len == self.high {
                self.high = start;
            } else {
                self.free.insert(start, len);
            }
            Some((start, len))
        }

        fn place(
            &mut self,
            c: ChunkCoord,
            n: u32,
            d2: i64,
            focus: ChunkCoord,
            evicted: &mut Vec<ChunkCoord>,
        ) -> Option<u32> {
            if let Some(s) = self.alloc(n) {
                self.held.insert(c, (s, n));
                return Some(s);
            }
            let mut far: Vec<_> = self
                .held
                .keys()
                .map(|k| (k.distance2(focus), k.0, *k))
                .filter(|&(d, _, _)| d > d2)
                .collect();
            far.sort_unstable_by(|a, b| b.cmp(a));
            if let Some(&(_, _, v)) = far.iter().take(64).find(|&&(_, _, k)| {
                let (s, l) = self.held[&k];
                let (st, before) = self
                    .free
                    .range(..s)
                    .next_back()
                    .filter(|&(&bs, &bl)| bs + bl == s)
                    .map_or((s, 0), |(&bs, &bl)| (bs, bl));
                let after = self.free.get(&(s + l)).copied().unwrap_or(0);
                let run = u64::from(before) + u64::from(l) + u64::from(after);
                let run = if u64::from(st) + run == u64::from(self.high) {
                    run + u64::from(self.samples - self.high)
                } else {
                    run
                };
                run >= u64::from(n)
            }) {
                self.release(v);
                evicted.push(v);
            }
            loop {
                if let Some(s) = self.alloc(n) {
                    self.held.insert(c, (s, n));
                    return Some(s);
                }
                let v = self
                    .held
                    .keys()
                    .map(|k| (k.distance2(focus), k.0, *k))
                    .filter(|&(d, _, _)| d > d2)
                    .max()
                    .map(|(_, _, k)| k)?;
                self.release(v);
                evicted.push(v);
            }
        }
    }

    /// Plan 0151 Phase 4: on a seeded flight with moving focus and mixed emitter chunk sizes under
    /// buffer pressure, quarter-step binned Best-Fit + 1D sliding-window eviction cuts
    /// `light_evicted`, `light_chunks_written` and `light_replaced` by >= 50%.
    #[test]
    fn seeded_flight_cuts_eviction_churn_by_over_half() {
        const BUF: u32 = 40_000;
        const RADIUS: i64 = 4;
        let mut seed = 0xD1B5_4A32_D192_ED03u64;
        let mut rand = move |m: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % m
        };
        let mut world_sizes: HashMap<ChunkCoord, u32> = HashMap::new();
        for x in -5..55 {
            for y in -1..=1 {
                for z in -5..=5 {
                    if rand(3) == 0 {
                        continue;
                    }
                    let n = if rand(10) == 0 {
                        2000 + rand(2097) as u32
                    } else {
                        150 + rand(500) as u32
                    };
                    world_sizes.insert(ChunkCoord([x, y, z]), n);
                }
            }
        }

        let mut leg = LegacyRanges::new(BUF);
        let mut leg_churn = Churn::default();
        let mut leg_st = SyncStats::default();
        let (mut leg_evicted, mut leg_written) = (0u64, 0u64);
        for step in 0..200i32 {
            let sync = (step + 1) as u64;
            let focus = ChunkCoord([step / 4, 0, 0]);
            let far: Vec<ChunkCoord> = leg
                .held
                .keys()
                .copied()
                .filter(|c| c.distance2(focus) > (RADIUS + 1) * (RADIUS + 1))
                .collect();
            for c in far {
                leg.release(c);
            }
            let mut wanted: Vec<(i64, ChunkCoord, u32)> = world_sizes
                .iter()
                .filter(|(c, _)| {
                    c.distance2(focus) <= RADIUS * RADIUS && !leg.held.contains_key(*c)
                })
                .map(|(&c, &n)| (c.distance2(focus), c, n))
                .collect();
            wanted.sort_unstable_by_key(|&(d2, c, _)| (d2, c.0));
            let mut budget = 16_384u64;
            for (d2, c, n) in wanted {
                if budget == 0 {
                    break;
                }
                let mut ev = Vec::new();
                let placed = leg.place(c, n, d2, focus, &mut ev).is_some();
                for v in &ev {
                    leg_churn.evicted(*v, sync);
                }
                if placed {
                    leg_written += 1;
                    leg_churn.written(c, sync, false, &mut leg_st);
                    budget = budget.saturating_sub(u64::from(n));
                }
                leg_evicted += ev.len() as u64;
            }
        }

        let mut cur = Ranges::new(BUF);
        let mut cur_churn = Churn::default();
        let mut st = SyncStats::default();
        let (mut cur_evicted, mut cur_written) = (0u64, 0u64);
        for step in 0..200i32 {
            let sync = (step + 1) as u64;
            let focus = ChunkCoord([step / 4, 0, 0]);
            let far: Vec<ChunkCoord> = cur
                .placed_coords()
                .filter(|c| c.distance2(focus) > (RADIUS + 1) * (RADIUS + 1))
                .collect();
            for c in far {
                cur.release(c);
            }
            let mut wanted: Vec<(i64, ChunkCoord, u32)> = world_sizes
                .iter()
                .filter(|(c, _)| c.distance2(focus) <= RADIUS * RADIUS && cur.get(**c).is_none())
                .map(|(&c, &n)| (c.distance2(focus), c, n))
                .collect();
            wanted.sort_unstable_by_key(|&(d2, c, _)| (d2, c.0));
            let mut budget = 16_384u64;
            for (d2, c, n) in wanted {
                if budget == 0 {
                    break;
                }
                let mut ev = Vec::new();
                let placed = matches!(
                    cur.place(c, n, d2, focus, &mut ev, &mut st),
                    PlaceOutcome::Placed(_)
                );
                for (v, _) in &ev {
                    cur_churn.evicted(*v, sync);
                }
                if placed {
                    cur_written += 1;
                    cur_churn.written(c, sync, false, &mut st);
                    budget = budget.saturating_sub(u64::from(n));
                }
                cur_evicted += ev.len() as u64;
            }
        }

        println!(
            "flight churn: legacy evicted={leg_evicted} written={leg_written} replaced={}; \
             phase4 evicted={cur_evicted} written={cur_written} replaced={}",
            leg_st.light_replaced, st.light_replaced,
        );
        assert!(leg_evicted > 100 && leg_st.light_replaced > 100);
        assert!(cur_evicted * 2 <= leg_evicted);
        assert!(cur_written * 2 <= leg_written);
        assert!(st.light_replaced * 2 <= leg_st.light_replaced);
    }
}
