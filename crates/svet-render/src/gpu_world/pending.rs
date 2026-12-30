//! Pending-chunk set and squared-distance ring buckets (`ADR-0143`), replacing per-frame
//! full-table `BinaryHeap` rebuilds with O(1) insert/remove on steady frames, O(1) lowest-shell
//! lookup via a 2-level `u64` bitset, and lazy per-shell sorting only for shells `select` visits.

use super::*;

/// Chunks per axis of a [`PendingSet`] cell.
const CELL: i32 = 4;

/// A set of chunks held by place: a 64-bit mask per 4-chunk cell (each axis `>> 2`), bit
/// `x + 4 y + 16 z` of the chunk's place in its cell, and a count. A chunk's insert and
/// removal touch one mask; nothing in it depends on a focus, so a focus change costs nothing.
#[derive(Debug, Default)]
pub(super) struct PendingSet {
    pub(super) cells: HashMap<[i32; 3], u64, svet_world::hash::ChunkBuildHasher>,
    len: usize,
}

impl PendingSet {
    fn place(c: ChunkCoord) -> ([i32; 3], u64) {
        let r = c.0.map(|v| v & (CELL - 1));
        let bit = r[0] + CELL * (r[1] + CELL * r[2]);
        (c.0.map(|v| v >> 2), 1 << bit)
    }

    /// The chunk of `cell` at bit `bit`.
    fn chunk(cell: [i32; 3], bit: u32) -> ChunkCoord {
        let b = bit as i32;
        let r = [b % CELL, (b / CELL) % CELL, b / (CELL * CELL)];
        ChunkCoord([0, 1, 2].map(|k| cell[k] * CELL + r[k]))
    }

    /// Adds `c`; false when it was in already.
    pub(super) fn insert(&mut self, c: ChunkCoord) -> bool {
        let (cell, bit) = Self::place(c);
        let m = self.cells.entry(cell).or_default();
        let new = *m & bit == 0;
        *m |= bit;
        self.len += usize::from(new);
        new
    }

    /// Takes `c` out; false when it was not in.
    pub(super) fn remove(&mut self, c: ChunkCoord) -> bool {
        let (cell, bit) = Self::place(c);
        let Some(m) = self.cells.get_mut(&cell) else {
            return false;
        };
        if *m & bit == 0 {
            return false;
        }
        *m &= !bit;
        if *m == 0 {
            self.cells.remove(&cell);
        }
        self.len -= 1;
        true
    }

    pub(super) fn contains(&self, c: ChunkCoord) -> bool {
        let (cell, bit) = Self::place(c);
        self.cells.get(&cell).is_some_and(|m| m & bit != 0)
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    /// Every chunk, in no order.
    pub(super) fn iter(&self) -> impl Iterator<Item = ChunkCoord> + '_ {
        self.cells.iter().flat_map(|(&cell, &m)| {
            let mut m = m;
            std::iter::from_fn(move || {
                (m != 0).then(|| {
                    let bit = m.trailing_zeros();
                    m &= m - 1;
                    Self::chunk(cell, bit)
                })
            })
        })
    }

    /// Appends every pending chunk outside `new` to `out`, testing whole 4x4x4 cells in O(1)
    /// so interior cells skip all 64 chunks in six integer comparisons (ADR-0143).
    pub(super) fn collect_outside(&self, new: ChunkExtent, out: &mut Vec<ChunkCoord>) {
        for (&cell, &mask) in &self.cells {
            let lo = cell.map(|v| v * CELL);
            let hi = lo.map(|v| v + CELL - 1);
            if (0..3).all(|k| lo[k] >= new.min.0[k] && hi[k] < new.max.0[k]) {
                continue;
            }
            let fully_out = (0..3).any(|k| hi[k] < new.min.0[k] || lo[k] >= new.max.0[k]);
            let mut m = mask;
            while m != 0 {
                let bit = m.trailing_zeros() as i32;
                m &= m - 1;
                let c = ChunkCoord([
                    lo[0] + (bit & 3),
                    lo[1] + ((bit >> 2) & 3),
                    lo[2] + (bit >> 4),
                ]);
                if fully_out || !new.contains(c) {
                    out.push(c);
                }
            }
        }
    }
}

/// Maximum squared chunk distance indexed directly in [`RingPending::rings`]; covers every
/// streaming `Follow` window up to side `104` (`r_lod <= 50`). Coordinates with `d2 >=
/// RING_DIRECT_CAP` (e.g. a distant focus on a `Fixed` window) fall into `overflow`.
const RING_DIRECT_CAP: usize = 8192;
/// `u64` words covering [`RING_DIRECT_CAP`] direct rings (`8192 / 64 = 128`).
const RING_L1_WORDS: usize = RING_DIRECT_CAP / 64;

/// Squared-distance ring buckets around a focus chunk (ADR-0143), with O(1) insert/remove on
/// steady frames, O(1) lowest-non-empty-ring lookup via a 2-level `u64` bitset, and lazy
/// per-ring sorting only for shells `select` actually visits.
#[derive(Debug)]
pub(crate) struct RingPending {
    focus: Option<ChunkCoord>,
    /// Direct buckets indexed by squared chunk distance `d2 < RING_DIRECT_CAP`.
    pub(crate) rings: Vec<Vec<ChunkCoord>>,
    /// Live [`PendingSet`] count in each direct ring.
    live: Vec<u32>,
    /// Bit `r % 64` of `dirty[r / 64]` is set iff `rings[r]` needs retain/sort/dedup.
    dirty: [u64; RING_L1_WORDS],
    /// Bit `r % 64` of `non_empty_l1[r / 64]` is set iff `live[r] > 0`.
    non_empty_l1: [u64; RING_L1_WORDS],
    /// Bit `w % 64` of `non_empty_l0[w / 64]` is set iff `non_empty_l1[w] != 0`.
    non_empty_l0: [u64; 2],
    /// Lowest direct shell that may be non-empty.
    pub(crate) cursor_d2: usize,
    /// Chunks at `d2 >= RING_DIRECT_CAP`, sorted lazily only if direct shells are exhausted.
    overflow: Vec<(i64, ChunkCoord)>,
    overflow_live: u32,
    overflow_dirty: bool,
}

impl Default for RingPending {
    fn default() -> Self {
        Self {
            focus: None,
            rings: Vec::new(),
            live: Vec::new(),
            dirty: [0; RING_L1_WORDS],
            non_empty_l1: [0; RING_L1_WORDS],
            non_empty_l0: [0; 2],
            cursor_d2: RING_DIRECT_CAP,
            overflow: Vec::new(),
            overflow_live: 0,
            overflow_dirty: false,
        }
    }
}

impl RingPending {
    /// Marks the buckets stale so the next `ensure_focus` re-buckets from `PendingSet`.
    pub(super) fn invalidate(&mut self) {
        self.focus = None;
    }

    fn clear_buckets(&mut self) {
        for g in 0..2 {
            let mut m0 = self.non_empty_l0[g];
            while m0 != 0 {
                let o = m0.trailing_zeros() as usize;
                m0 &= m0 - 1;
                let w = g * 64 + o;
                let mut m1 = self.non_empty_l1[w];
                self.non_empty_l1[w] = 0;
                self.dirty[w] = 0;
                while m1 != 0 {
                    let b = m1.trailing_zeros() as usize;
                    m1 &= m1 - 1;
                    let r = w * 64 + b;
                    self.rings[r].clear();
                    self.live[r] = 0;
                }
            }
            self.non_empty_l0[g] = 0;
        }
        self.cursor_d2 = RING_DIRECT_CAP;
        self.overflow.clear();
        self.overflow_live = 0;
        self.overflow_dirty = false;
    }

    fn push_for_focus(&mut self, c: ChunkCoord, focus: ChunkCoord) {
        let d2 = c.distance2(focus);
        if d2 >= 0 && (d2 as usize) < RING_DIRECT_CAP {
            let r = d2 as usize;
            if r >= self.rings.len() {
                self.rings.resize_with(r + 1, Vec::new);
                self.live.resize(r + 1, 0);
            }
            self.rings[r].push(c);
            self.live[r] += 1;
            let w = r / 64;
            let b = r % 64;
            self.non_empty_l1[w] |= 1u64 << b;
            self.non_empty_l0[w / 64] |= 1u64 << (w % 64);
            self.dirty[w] |= 1u64 << b;
            if r < self.cursor_d2 {
                self.cursor_d2 = r;
            }
        } else {
            self.overflow.push((d2, c));
            self.overflow_live += 1;
            self.overflow_dirty = true;
        }
    }

    /// Updates buckets in O(1) when `c` was newly inserted into `PendingSet` at `focus`.
    pub(super) fn on_insert(&mut self, c: ChunkCoord, focus: ChunkCoord) {
        if self.focus == Some(focus) {
            self.push_for_focus(c, focus);
        } else {
            self.focus = None;
        }
    }

    /// Updates buckets in O(1) when `c` was removed from `PendingSet` at `focus`.
    pub(super) fn on_remove(&mut self, c: ChunkCoord, focus: ChunkCoord) {
        if self.focus != Some(focus) {
            self.focus = None;
            return;
        }
        let d2 = c.distance2(focus);
        if d2 >= 0 && (d2 as usize) < RING_DIRECT_CAP {
            let r = d2 as usize;
            debug_assert!(r < self.live.len() && self.live[r] > 0);
            self.live[r] -= 1;
            let w = r / 64;
            let b = r % 64;
            if self.live[r] == 0 {
                self.rings[r].clear();
                self.non_empty_l1[w] &= !(1u64 << b);
                if self.non_empty_l1[w] == 0 {
                    self.non_empty_l0[w / 64] &= !(1u64 << (w % 64));
                }
                self.dirty[w] &= !(1u64 << b);
            } else {
                self.dirty[w] |= 1u64 << b;
            }
        } else {
            debug_assert!(self.overflow_live > 0);
            self.overflow_live -= 1;
            if self.overflow_live == 0 {
                self.overflow.clear();
                self.overflow_dirty = false;
            } else {
                self.overflow_dirty = true;
            }
        }
    }

    /// Ensures buckets are keyed to `focus`: O(1) no-op when unchanged, single linear re-bucket
    /// over `set`'s 4x4x4 cells when `focus` moved.
    pub(super) fn ensure_focus(&mut self, set: &PendingSet, focus: ChunkCoord) {
        if self.focus == Some(focus) {
            return;
        }
        self.clear_buckets();
        self.focus = Some(focus);
        let [fx, fy, fz] = focus.0;
        for (&cell, &mask) in &set.cells {
            let bx = cell[0] * CELL;
            let by = cell[1] * CELL;
            let bz = cell[2] * CELL;
            let dx0 = i64::from(bx) - i64::from(fx);
            let dy0 = i64::from(by) - i64::from(fy);
            let dz0 = i64::from(bz) - i64::from(fz);
            let mut m = mask;
            while m != 0 {
                let bit = m.trailing_zeros() as i32;
                m &= m - 1;
                let rx = bit & 3;
                let ry = (bit >> 2) & 3;
                let rz = bit >> 4;
                let c = ChunkCoord([bx + rx, by + ry, bz + rz]);
                let dx = dx0 + i64::from(rx);
                let dy = dy0 + i64::from(ry);
                let dz = dz0 + i64::from(rz);
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 >= 0 && (d2 as usize) < RING_DIRECT_CAP {
                    let r = d2 as usize;
                    if r >= self.rings.len() {
                        self.rings.resize_with(r + 1, Vec::new);
                        self.live.resize(r + 1, 0);
                    }
                    self.rings[r].push(c);
                    self.live[r] += 1;
                    let w = r / 64;
                    let b = r % 64;
                    self.non_empty_l1[w] |= 1u64 << b;
                    self.non_empty_l0[w / 64] |= 1u64 << (w % 64);
                    self.dirty[w] |= 1u64 << b;
                    if r < self.cursor_d2 {
                        self.cursor_d2 = r;
                    }
                } else {
                    self.overflow.push((d2, c));
                    self.overflow_live += 1;
                    self.overflow_dirty = true;
                }
            }
        }
    }

    /// Lowest direct ring `r >= from_d2` with at least one live chunk, in O(1).
    fn next_ring_from(&self, from_d2: usize) -> Option<usize> {
        if from_d2 >= RING_DIRECT_CAP {
            return None;
        }
        let mut w = from_d2 / 64;
        let bit = from_d2 % 64;
        let first = self.non_empty_l1[w] & (!0u64 << bit);
        if first != 0 {
            return Some(w * 64 + first.trailing_zeros() as usize);
        }
        w += 1;
        let mut g = w / 64;
        let mut o = w % 64;
        while g < 2 {
            let masked = self.non_empty_l0[g] & (!0u64 << o);
            if masked != 0 {
                let wo = masked.trailing_zeros() as usize;
                let rw = g * 64 + wo;
                return Some(rw * 64 + self.non_empty_l1[rw].trailing_zeros() as usize);
            }
            g += 1;
            o = 0;
        }
        None
    }

    /// Starts an ascending `(distance2(focus), coord)` walk from the lowest non-empty shell.
    pub(super) fn start_walk(&mut self, set: &PendingSet, focus: ChunkCoord) -> RingCursor {
        self.ensure_focus(set, focus);
        self.cursor_d2 = self.next_ring_from(0).unwrap_or(RING_DIRECT_CAP);
        RingCursor {
            ring_d2: self.cursor_d2,
            idx: 0,
            in_overflow: false,
        }
    }
}

/// Cursor walking [`RingPending`] in `(distance2(focus), coord)` order while lazily cleaning
/// and sorting only the shells visited.
pub(super) struct RingCursor {
    ring_d2: usize,
    idx: usize,
    in_overflow: bool,
}

impl RingCursor {
    pub(super) fn next(&mut self, rings: &mut RingPending, set: &PendingSet) -> Option<ChunkCoord> {
        if !self.in_overflow {
            loop {
                if self.idx == 0 {
                    let Some(r) = rings.next_ring_from(self.ring_d2) else {
                        self.in_overflow = true;
                        self.idx = 0;
                        break;
                    };
                    self.ring_d2 = r;
                    let w = r / 64;
                    let b = r % 64;
                    if rings.dirty[w] & (1u64 << b) != 0 {
                        let bucket = &mut rings.rings[r];
                        bucket.retain(|&c| set.contains(c));
                        bucket.sort_unstable();
                        bucket.dedup();
                        rings.dirty[w] &= !(1u64 << b);
                        debug_assert_eq!(bucket.len(), rings.live[r] as usize);
                    }
                }
                let bucket = &rings.rings[self.ring_d2];
                if self.idx < bucket.len() {
                    let c = bucket[self.idx];
                    self.idx += 1;
                    return Some(c);
                }
                self.ring_d2 += 1;
                self.idx = 0;
            }
        }
        if rings.overflow_live == 0 {
            return None;
        }
        if rings.overflow_dirty {
            rings.overflow.retain(|&(_, c)| set.contains(c));
            rings.overflow.sort_unstable();
            rings.overflow.dedup();
            rings.overflow_dirty = false;
            debug_assert_eq!(rings.overflow.len(), rings.overflow_live as usize);
        }
        if self.idx < rings.overflow.len() {
            let c = rings.overflow[self.idx].1;
            self.idx += 1;
            return Some(c);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A seeded set of waiting chunks in a 21-chunk cube around the origin (negative
    /// coordinates among them), walked from eight foci in turn with chunks queued and unqueued
    /// between: each walk yields exactly the set sorted by `(distance2, coord)`, and the count
    /// and membership follow every insert and removal.
    #[test]
    fn the_walk_by_place_yields_the_set_nearest_first() {
        let mut z = 0x0132_007b_u64;
        let mut next = |n: u64| {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            svet_world::hash::mix64(z) % n
        };
        let coord =
            |next: &mut dyn FnMut(u64) -> u64| ChunkCoord([0; 3].map(|_| next(21) as i32 - 10));
        let mut set = PendingSet::default();
        let mut want = BTreeSet::new();
        let mut rings = RingPending::default();
        let mut cur_focus = ChunkCoord([0; 3]);
        let mut negative = 0;
        for round in 0..8 {
            for _ in 0..600 {
                let c = coord(&mut next);
                if next(3) == 0 {
                    let removed = set.remove(c);
                    if removed {
                        rings.on_remove(c, cur_focus);
                    }
                    assert_eq!(removed, want.remove(&c), "round {round}: remove {c:?}");
                } else {
                    let inserted = set.insert(c);
                    if inserted {
                        rings.on_insert(c, cur_focus);
                    }
                    assert_eq!(inserted, want.insert(c), "round {round}: insert {c:?}");
                }
            }
            assert_eq!(set.len(), want.len(), "round {round}");
            let mut listed: Vec<ChunkCoord> = set.iter().collect();
            listed.sort_unstable();
            assert_eq!(
                listed,
                want.iter().copied().collect::<Vec<_>>(),
                "round {round}"
            );
            cur_focus = coord(&mut next);
            let mut sorted: Vec<(i64, ChunkCoord)> =
                want.iter().map(|&c| (c.distance2(cur_focus), c)).collect();
            sorted.sort_unstable();
            let mut cursor = rings.start_walk(&set, cur_focus);
            let got: Vec<ChunkCoord> =
                std::iter::from_fn(|| cursor.next(&mut rings, &set)).collect();
            let sorted: Vec<ChunkCoord> = sorted.into_iter().map(|(_, c)| c).collect();
            assert_eq!(got, sorted, "round {round}, focus {cur_focus:?}");
            negative += want.iter().filter(|c| c.0.iter().any(|&v| v < 0)).count();
            assert!(want.iter().all(|&c| set.contains(c)), "round {round}");
        }
        assert!(negative > 0, "no negative coordinate drawn");
        // A walk stopped early starts again from the nearest, including distant overflow foci.
        for focus in [ChunkCoord([-3, 2, -7]), ChunkCoord([200, -150, 90])] {
            let mut cursor = rings.start_walk(&set, focus);
            let first = cursor.next(&mut rings, &set);
            cursor.next(&mut rings, &set);
            let mut cursor2 = rings.start_walk(&set, focus);
            assert_eq!(cursor2.next(&mut rings, &set), first);
            let mut expected: Vec<(i64, ChunkCoord)> =
                want.iter().map(|&c| (c.distance2(focus), c)).collect();
            expected.sort_unstable();
            let mut cursor3 = rings.start_walk(&set, focus);
            let got: Vec<ChunkCoord> =
                std::iter::from_fn(|| cursor3.next(&mut rings, &set)).collect();
            let expected: Vec<ChunkCoord> = expected.into_iter().map(|(_, c)| c).collect();
            assert_eq!(got, expected, "focus {focus:?}");
        }
    }
}
