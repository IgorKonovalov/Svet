//! The far quad pool's ranges, apart from its buffers (ADR-0116): best fit from the free
//! ranges by size, a release merging with its free neighbours.

use super::*;

/// The quads range bin `b` holds.
pub(super) const fn bin_quads(b: usize) -> u32 {
    let steps = QUAD_BIN_STEPS as u32;
    (QUAD_BIN_MIN << (b / QUAD_BIN_STEPS)) / steps * (steps + (b % QUAD_BIN_STEPS) as u32)
}

/// The pool's ranges, apart from its buffers: a range is a bin's [`bin_quads`], taken best
/// fit from the free ranges, which merge with their free neighbours at a release; the cursor
/// is the highest end ever handed out. No range moves; never grown.
#[derive(Debug)]
pub(super) struct QuadRanges {
    pub(super) capacity: u32,
    pub(super) top: u32,
    /// The free ranges by start, their quads; no two adjacent.
    pub(super) free: BTreeMap<u32, u32>,
    /// The same ranges by quads, then start: the best fit's index.
    pub(super) by_size: BTreeSet<(u32, u32)>,
    pub(super) live: u64,
}

impl QuadRanges {
    pub(super) fn new(capacity: u32) -> Self {
        let capacity = capacity.min(pool::MOST_POOL_QUADS as u32);
        let mut r = Self {
            capacity,
            top: 0,
            free: BTreeMap::new(),
            by_size: BTreeSet::new(),
            live: 0,
        };
        r.insert_free(0, capacity);
        r
    }

    /// The smallest bin whose range holds `n` quads, none past the largest.
    pub(super) fn bin(n: u32) -> Option<usize> {
        // The doubling `o` whose first range `base` is at most `n` (or the first): `n` under
        // `2 base` needs `s` quarters of `base` past it, 4 of them being the next doubling's.
        let o = (n.max(QUAD_BIN_MIN) / QUAD_BIN_MIN).ilog2() as usize;
        let base = QUAD_BIN_MIN << o;
        let s = (u64::from(n) * QUAD_BIN_STEPS as u64).div_ceil(u64::from(base));
        let b = QUAD_BIN_STEPS * o + s.saturating_sub(QUAD_BIN_STEPS as u64) as usize;
        (b < QUAD_BINS).then_some(b)
    }

    pub(super) fn insert_free(&mut self, first: u32, n: u32) {
        if n > 0 {
            self.free.insert(first, n);
            self.by_size.insert((n, first));
        }
    }

    pub(super) fn remove_free(&mut self, first: u32) -> u32 {
        let n = self.free.remove(&first).expect("a free range");
        self.by_size.remove(&(n, first));
        n
    }

    /// A range of `n` quads (its bin's): the smallest free range that holds it, the lowest of
    /// equals, its rest staying free; none when no free range holds it.
    pub(super) fn alloc(&mut self, n: u32) -> Option<u32> {
        let size = bin_quads(Self::bin(n)?);
        let &(len, first) = self.by_size.range((size, 0)..).next()?;
        self.remove_free(first);
        self.insert_free(first + size, len - size);
        self.top = self.top.max(first + size);
        self.live += u64::from(n);
        Some(first)
    }

    /// Frees the range at `first` that [`QuadRanges::alloc`] gave for `n` quads, merged with
    /// the free ranges either side of it.
    pub(super) fn release(&mut self, first: u32, n: u32) {
        let size = bin_quads(Self::bin(n).expect("an allocated range has a bin"));
        let (mut start, mut len) = (first, size);
        if let Some((&p, &pl)) = self.free.range(..first).next_back()
            && p + pl == first
        {
            self.remove_free(p);
            start = p;
            len += pl;
        }
        if self.free.contains_key(&(first + size)) {
            len += self.remove_free(first + size);
        }
        self.insert_free(start, len);
        self.live -= u64::from(n);
    }

    /// [`FarStats::pool_free`]: the free quads under the cursor by the largest bin whose range
    /// a free range holds (the smallest bin for one under it).
    pub(super) fn free_by_bin(&self) -> Vec<[u64; 2]> {
        let mut by = BTreeMap::<u32, u64>::new();
        for (&first, &n) in &self.free {
            let n = n.min(self.top.saturating_sub(first));
            if n == 0 {
                continue;
            }
            let b = (0..QUAD_BINS)
                .rev()
                .find(|&b| bin_quads(b) <= n)
                .unwrap_or(0);
            *by.entry(bin_quads(b)).or_default() += u64::from(n);
        }
        by.into_iter().map(|(r, q)| [u64::from(r), q]).collect()
    }
}
