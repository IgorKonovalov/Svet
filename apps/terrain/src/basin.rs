//! A bounded basin eroded once from the seed (ADR-0110): an integer heightfield over a square
//! of cells, cut by water and held up by rock, then read-only. A column samples it
//! ([`Basin::sample`]) and adds its own detail.
//!
//! **The build.** The plateau ([`BasinSpec::plateau`]) rises gently away from a trunk wash
//! that winds west to east through the square. Three levels, coarse to fine (cells of 4, 2
//! and 1 times [`BasinSpec::cell`]), run [`PASSES`] passes each; a level starts from the
//! plateau at its own cells less the cut the level before made, read bilinearly, so the
//! plateau keeps its fine detail where the water did not reach. A pass:
//! - **the trunk** is lowered toward its floor over the first two thirds of the passes, so
//!   the side canyons grow with it. Its east end on the square's edge is the one pinned exit;
//!   the rest of the trunk erodes like any cell, so it is no dike;
//! - **the flood:** a priority flood from the outlets (the exit and the square's edge) in
//!   buckets of one voxel of filled height, each bucket first in first out: a fixed order
//!   that routes every pit to an outlet. A cell's receiver is chosen when it is taken: the
//!   steepest descent among the neighbours taken before it, the slope weighted by a fixed hash
//!   of the pair (0.55 to 1.45) so the grid's eight directions do not show as straight
//!   reaches; on a flat, its lowest such neighbour;
//! - **the area** a cell drains, summed down the receivers, upstream first;
//! - **the incision** (stream power, implicit; Braun and Willett 2013), downstream first:
//!   `h = (h + f h_r) / (1 + f)` with `f = K b (sqrt(A) - sqrt(A_head)) / d`, `A` the area
//!   and `A_head` [`HEAD`], both in cells of the level, `d` 1 or `sqrt 2` cells and `b` the
//!   bed's erodibility, one `i64` division. With the area's exponent one half a cell's size
//!   cancels out of `f`, so a pass is about the same time at every level, and the head in
//!   cells lets each level cut channels of its own scale. The routing is refreshed once in
//!   [`ROUTE_EVERY`] passes;
//! - **the talus:** two sweeps, forward and back, in which no cell may stand over a
//!   neighbour by more than its bed's rise ([`Beds`]: hard beds 77 degrees, soft 38).
//!
//! After the last pass a cell no channel reached may not top the median of its eight
//! neighbours by over half a metre (twice), then the talus is relaxed to a fixed point on
//! whole voxels, so every cell but an outlet keeps it exactly.
//!
//! Heights are `i32` in 1/256 voxel while building, `sqrt` is `isqrt` and every product is
//! `i64`: no float, no clock and one thread, so a seed and a size give one set of bytes.
//! Kept: `i16` voxels a cell and the lowest and highest mips of every power-of-two block,
//! [`Basin::bytes_for`] of at most 4 bytes a cell.

use std::collections::VecDeque;
use std::sync::Mutex;

use svet_world::hash::{Fnv1a, SplitMix64, mix64};
use svet_world::noise::GradientNoise;

use crate::fbm::{Octave, fbm2};

/// What a basin is made from; equal specs build equal bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BasinSpec {
    /// The seed the trunk's meander, the beds and the jitter draw from.
    pub seed: u64,
    /// Cells a side at the finest level, a power of two and at least 16.
    pub cells: usize,
    /// A finest cell's edge, voxels.
    pub cell: i32,
    /// The voxel column of cell `(0, 0)`; cell `(i, j)` lies at `origin + (i, j) * cell`.
    pub origin: [i32; 2],
    /// The plateau's mean height, voxels.
    pub base_z: i32,
    /// The plateau's octaves, of `plateau_seed`, shifted by 15 ([`fbm2`]).
    pub plateau: &'static [Octave],
    /// The plateau octaves' seed.
    pub plateau_seed: u64,
    /// The trunk's floor under `base_z`, voxels.
    pub depth: i32,
}

/// A pass floods and sums the areas afresh once in this many; between, the water keeps the
/// last routes, which the heights' small change per pass leaves nearly right.
const ROUTE_EVERY: usize = 4;
/// Passes per level, coarse to fine.
pub const PASSES: [usize; 3] = [100, 30, 8];
/// The stream power's `K` with the time step, Q16.
const K: i64 = 2000;
/// A hard and a soft bed's erodibility, Q8 (0.28 and 1.72: strong cliff-bench contrast).
const ERODIBILITY: [i64; 2] = [72, 440];
/// The area a gully's head drains, in cells of the level: a coarse level channels only the
/// larger catchments, and each finer level adds the gullies of its own scale.
const HEAD: i64 = 200;
/// Massive cliff-forming hard beds (caprock, redwall-scale), stepped ledge hard beds
/// (Supai-scale) and recessed soft shale slope-formers, thickness range in voxels.
const HARD_MASSIVE: (i64, i64) = (110, 210);
const HARD_LEDGE: (i64, i64) = (50, 105);
const SOFT: (i64, i64) = (45, 145);
/// A hard and a soft bed's talus rise per unit of run, Q8 (4.5, 77 degrees; 0.78, 38 degrees).
const TALUS: [i64; 2] = [1152, 200];
/// The trunk's half-width, voxels.
const TRUNK_HALF: i32 = 300;
/// The trunk's fall eastward, voxels per 1,000 voxels.
const TRUNK_FALL: i32 = 4;
/// The plateau's rise away from the trunk, voxels per 1,000 voxels, and its most.
const RIM_RISE: [i32; 2] = [12, 60];
/// The meander's octaves: cell (log2) and amplitude, voxels at 1,024 cells a side (scaled
/// with the square, so the trunk crosses any size).
const MEANDER: [(u32, i64); 2] = [(13, 1300), (12, 550)];
/// How much steeper a hard bed stands in [`Beds::sharpen`] than the height it is given.
pub const CLIFF: i32 = 5;
/// The most a needle tops its neighbours' median, voxels.
const NEEDLE: i32 = 5;
/// `1 / sqrt(2)`, Q16.
const INV_SQRT2: i64 = 46_341;
/// The eight neighbours, the diagonals last.
const NB: [(isize, isize); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

/// One bed of rock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bed {
    /// Voxels.
    pub thickness: i32,
    /// A cliff former (erodes slowly, stands steep) or a slope former.
    pub hard: bool,
    /// Which of the consumer's rock rows it shows.
    pub row: u8,
}

/// The beds, bottom up from z = 0 and repeating: drawn per seed, hard and soft alternating,
/// no two neighbours of one thickness or one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beds {
    beds: Vec<Bed>,
    period: i32,
    /// Bed index by `z mod period`.
    index: Vec<u8>,
    /// Each bed's foot, `0..period`.
    feet: Vec<i32>,
}

impl Beds {
    /// The beds of `seed` over `rows` rock rows (at least 2).
    pub fn draw(seed: u64, rows: u8) -> Self {
        let mut rng = SplitMix64(mix64(seed ^ 0xBED5_0000_0000_0000));
        let count = rng.range(12, 16) as usize;
        let first_hard = rng.next_u64() & 1 == 0;
        let first_massive = rng.next_u64() & 1 == 0;
        let mut hard_index = 0usize;
        let mut beds: Vec<Bed> = Vec::with_capacity(count);
        for i in 0..count {
            let hard = (i % 2 == 0) == first_hard;
            let (lo, hi) = if hard {
                let massive = hard_index.is_multiple_of(2) == first_massive;
                hard_index += 1;
                if massive { HARD_MASSIVE } else { HARD_LEDGE }
            } else {
                SOFT
            };
            let prev = beds.last().copied();
            let mut thickness = rng.range(lo, hi) as i32;
            while prev.is_some_and(|p| (p.thickness - thickness).abs() < 5) {
                thickness = rng.range(lo, hi) as i32;
            }
            let mut row = rng.range(0, i64::from(rows) - 1) as u8;
            while prev.is_some_and(|p| p.row == row) || (i + 1 == count && beds[0].row == row) {
                row = rng.range(0, i64::from(rows) - 1) as u8;
            }
            beds.push(Bed {
                thickness,
                hard,
                row,
            });
        }
        let period = beds.iter().map(|b| b.thickness).sum();
        let index = beds
            .iter()
            .enumerate()
            .flat_map(|(i, b)| std::iter::repeat_n(i as u8, b.thickness as usize))
            .collect();
        let feet = beds
            .iter()
            .scan(0, |foot, b| {
                let at = *foot;
                *foot += b.thickness;
                Some(at)
            })
            .collect();
        Self {
            beds,
            period,
            index,
            feet,
        }
    }

    /// `z` through the beds' cliffs: in a hard bed the ground climbs [`CLIFF`] times as fast
    /// as `z` from the bed's foot, then holds at its top, a cliff and the bench over it; a soft
    /// bed is left as it is. Monotone, fixed on every bed's foot, and `z <= sharpen(z) <= ` the
    /// top of `z`'s bed.
    pub fn sharpen(&self, z: i32) -> i32 {
        let r = z.rem_euclid(self.period);
        let i = usize::from(self.index[r as usize]);
        let bed = self.beds[i];
        if !bed.hard {
            return z;
        }
        let foot = z - r + self.feet[i];
        foot + ((z - foot) * CLIFF).min(bed.thickness)
    }

    /// The bed holding voxel height `z`.
    pub fn at(&self, z: i32) -> Bed {
        self.beds[usize::from(self.index[z.rem_euclid(self.period) as usize])]
    }

    /// The bed holding voxel height `z`, and `z`'s offset from that bed's foot
    /// (`0..bed.thickness`).
    pub fn at_with_offset(&self, z: i32) -> (Bed, i32) {
        let r = z.rem_euclid(self.period);
        let i = usize::from(self.index[r as usize]);
        (self.beds[i], r - self.feet[i])
    }

    /// The beds of one period, bottom up.
    pub fn beds(&self) -> &[Bed] {
        &self.beds
    }

    /// Their summed thickness.
    pub fn period(&self) -> i32 {
        self.period
    }
}

/// The built basin: heights and their mips, read-only.
#[derive(Debug)]
pub struct Basin {
    spec: BasinSpec,
    beds: Beds,
    /// `cells * cells`, row `j` after row `j - 1`, voxels.
    heights: Vec<i16>,
    /// Level `k` (from 1): the lowest and the highest height of every `2^k` block.
    mips: Vec<[Vec<i16>; 2]>,
    /// Cells on the exit: `[i, j0, j1]`, the east column's rows `j0..j1`.
    exit: [usize; 3],
}

/// One level's working grid.
struct Grid<'a> {
    spec: &'a BasinSpec,
    beds: &'a Beds,
    n: usize,
    /// The cell's edge, voxels.
    c: i32,
    h: Vec<i32>,
    outlet: Vec<bool>,
    /// The trunk's floor (Q8 voxels) on a trunk cell, else `i32::MAX`.
    trunk: Vec<i32>,
    fill: Vec<i32>,
    recv: Vec<u32>,
    area: Vec<u32>,
    order: Vec<u32>,
    taken: Vec<bool>,
    seen: Vec<bool>,
    buckets: Vec<Vec<u32>>,
    /// Hard or soft by `z mod period`.
    hard: Vec<bool>,
    /// A fixed hash byte per cell and direction, the receiver's slope weight.
    jitter: Vec<u8>,
}

impl BasinSpec {
    /// The trunk's centre line `y` at column `x`, voxels.
    fn meander(&self, x: i32) -> i32 {
        let sum: i64 = MEANDER
            .iter()
            .enumerate()
            .map(|(k, &(cell, amp))| {
                let n = GradientNoise::new(self.seed ^ (0x7A0C_0000_0000_0000 + k as u64), cell)
                    .sample2([x, 0]);
                i64::from(n.value) * amp * self.cells as i64 / 1024
            })
            .sum();
        self.center()[1] + (sum >> 15) as i32
    }

    /// The square's centre column.
    pub fn center(&self) -> [i32; 2] {
        let half = (self.cells as i32 - 1) * self.cell / 2;
        [self.origin[0] + half, self.origin[1] + half]
    }

    /// The plain plateau at `p`, voxels.
    pub fn plain(&self, p: [i32; 2]) -> i32 {
        self.base_z + (fbm2(self.plateau_seed, self.plateau, 15, p).height >> 16) as i32
    }

    /// The trunk's floor at column `x`, voxels.
    fn floor(&self, x: i32) -> i32 {
        self.base_z - self.depth - (x - self.center()[0]) * TRUNK_FALL / 1000
    }
}

impl<'a> Grid<'a> {
    /// The level of `n` cells of `c` voxels: the plateau, the trunk and the outlets.
    fn new(spec: &'a BasinSpec, beds: &'a Beds, n: usize, c: i32) -> Self {
        let mut h = vec![0; n * n];
        let mut trunk = vec![i32::MAX; n * n];
        let mut outlet = vec![false; n * n];
        for i in 0..n {
            let x = spec.origin[0] + i as i32 * c;
            let yc = spec.meander(x);
            for j in 0..n {
                let k = i + n * j;
                let p = [x, spec.origin[1] + j as i32 * c];
                let off = (p[1] - yc).abs();
                let rise = (off * RIM_RISE[0] / 1000).min(RIM_RISE[1]);
                h[k] = (spec.plain(p) + rise) << 8;
                let edge = i == 0 || j == 0 || i == n - 1 || j == n - 1;
                // The trunk's one exit is its east end; its west end stays plateau.
                if off < TRUNK_HALF && !(edge && i != n - 1) {
                    trunk[k] = spec.floor(x) << 8;
                }
                outlet[k] = edge;
            }
        }
        let period = beds.period();
        let hard = (0..period).map(|z| beds.at(z).hard).collect();
        let salt = mix64(spec.seed ^ 0x0B5A_0000_0000_0000);
        let jitter = (0..8 * n * n)
            .map(|q| (mix64(salt ^ q as u64) >> 56) as u8)
            .collect();
        Self {
            spec,
            beds,
            n,
            c,
            h,
            outlet,
            trunk,
            fill: vec![0; n * n],
            recv: vec![0; n * n],
            area: vec![0; n * n],
            order: Vec::with_capacity(n * n),
            taken: vec![false; n * n],
            seen: vec![false; n * n],
            buckets: Vec::new(),
            hard,
            jitter,
        }
    }

    fn is_hard(&self, q8: i32) -> bool {
        self.hard[(q8 >> 8).rem_euclid(self.beds.period()) as usize]
    }

    /// The neighbours of `k` in [`NB`]'s order, `None` past the square's edge. Every cell but
    /// an edge cell is inside, so it takes the offsets alone.
    #[inline]
    fn around(&self, k: usize) -> [Option<usize>; 8] {
        if self.outlet[k] {
            return NB.map(|d| self.step(k, d));
        }
        let n = self.n as isize;
        NB.map(|(dx, dy)| Some((k as isize + dx + n * dy) as usize))
    }

    /// The neighbour of `k` along `d`, if inside.
    fn step(&self, k: usize, d: (isize, isize)) -> Option<usize> {
        let (i, j) = ((k % self.n) as isize + d.0, (k / self.n) as isize + d.1);
        let n = self.n as isize;
        (i >= 0 && j >= 0 && i < n && j < n).then(|| (i + n * j) as usize)
    }

    /// Lowers the trunk toward its floor, `done` Q16 of the way.
    fn cut_trunk(&mut self, done: i64) {
        let depth = i64::from(self.spec.depth) << 8;
        let lift = ((depth * (65536 - done)) >> 16) as i32;
        for k in 0..self.h.len() {
            if self.trunk[k] != i32::MAX {
                self.h[k] = self.h[k].min(self.trunk[k] + lift);
            }
        }
    }

    /// The flood, the receivers and the order (see the module documentation).
    fn flood(&mut self) {
        let lo = self.h.iter().copied().min().unwrap_or(0) >> 8;
        let hi = self.h.iter().copied().max().unwrap_or(0) >> 8;
        let span = (hi - lo + 1) as usize;
        if self.buckets.len() < span {
            self.buckets.resize_with(span, Vec::new);
        }
        self.order.clear();
        self.taken.fill(false);
        self.seen.copy_from_slice(&self.outlet);
        for k in 0..self.h.len() {
            if self.outlet[k] {
                self.fill[k] = self.h[k];
                self.buckets[((self.h[k] >> 8) - lo) as usize].push(k as u32);
            }
        }
        for b in 0..span {
            let mut at = 0;
            while at < self.buckets[b].len() {
                let k = self.buckets[b][at] as usize;
                at += 1;
                self.taken[k] = true;
                self.order.push(k as u32);
                let mut best = (0i64, k);
                let mut lowest = (i32::MAX, k);
                for (d, m) in self.around(k).into_iter().enumerate() {
                    let Some(m) = m else { continue };
                    if self.taken[m] {
                        let w = 140 + i64::from(self.jitter[8 * k + d]) * 230 / 255;
                        let s = i64::from(self.fill[k] - self.fill[m])
                            * w
                            * if d < 4 { 65536 } else { INV_SQRT2 };
                        if s > best.0 {
                            best = (s, m);
                        }
                        if self.fill[m] < lowest.0 {
                            lowest = (self.fill[m], m);
                        }
                    } else if !self.seen[m] {
                        self.seen[m] = true;
                        self.fill[m] = self.h[m].max(self.fill[k]);
                        self.buckets[((self.fill[m] >> 8) - lo) as usize].push(m as u32);
                    }
                }
                self.recv[k] = if self.outlet[k] {
                    k
                } else if best.1 != k {
                    best.1
                } else {
                    lowest.1
                } as u32;
            }
            self.buckets[b].clear();
        }
    }

    /// One pass at `done` Q16 of the trunk's cut; `route` floods and sums the areas afresh,
    /// else the last pass's receivers, order and areas are kept.
    fn pass(&mut self, done: i64, route: bool) {
        self.cut_trunk(done);
        if route {
            self.flood();
            self.area.fill(1);
            for &k in self.order.iter().rev() {
                let r = self.recv[k as usize];
                if r != k {
                    self.area[r as usize] += self.area[k as usize];
                }
            }
        }
        // sqrt(A) - sqrt(A_head) over the cell's edge, in cells, Q8.
        let head = ((HEAD * 65536) as u64).isqrt() as i64;
        for at in 0..self.order.len() {
            let k = self.order[at] as usize;
            let r = self.recv[k] as usize;
            if r == k {
                continue;
            }
            if i64::from(self.area[k]) <= HEAD {
                continue;
            }
            let s = (u64::from(self.area[k]) << 16).isqrt() as i64 - head;
            let b = ERODIBILITY[usize::from(!self.is_hard(self.h[k]))];
            let mut f = (K * b * s) >> 16;
            if k % self.n != r % self.n && k / self.n != r / self.n {
                f = (f * INV_SQRT2) >> 16;
            }
            let num = i64::from(self.h[k]) * 65536 + f * i64::from(self.h[r]);
            let den = 65536 + f;
            self.h[k] = (num + den / 2).div_euclid(den) as i32;
        }
        for sweep in 0..2 {
            for q in 0..self.h.len() {
                let k = if sweep == 0 { q } else { self.h.len() - 1 - q };
                if !self.outlet[k] {
                    let limit = self.talus_limit(k, self.h[k], 8);
                    self.h[k] = self.h[k].min(limit);
                }
            }
        }
    }

    /// The highest `k` may stand by its neighbours at its height `z` (`frac` fractional bits).
    fn talus_limit(&self, k: usize, z: i32, frac: u32) -> i32 {
        let hard = self.hard[(z >> frac).rem_euclid(self.beds.period()) as usize];
        let rise = (TALUS[usize::from(!hard)] * i64::from(self.c)) << frac >> 8;
        let diag = (rise * 92_682) >> 16;
        let mut limit = i32::MAX;
        for (d, m) in self.around(k).into_iter().enumerate() {
            if let Some(m) = m {
                limit = limit.min(self.h[m] + if d < 4 { rise } else { diag } as i32);
            }
        }
        limit
    }

    /// The cut so far at cell `(i, j)`: the plateau less the height, Q8.
    fn cut(&self, start: &[i32]) -> Vec<i32> {
        start.iter().zip(&self.h).map(|(s, h)| s - h).collect()
    }
}

/// `v`'s bilinear read at `(i, j)` in cells of a grid `n` a side, `num / den` of a cell past.
fn bilinear(v: &[i32], n: usize, p: [i64; 2], den: i64) -> i32 {
    let at = |a: i64, b: i64| {
        let (a, b) = (a.clamp(0, n as i64 - 1), b.clamp(0, n as i64 - 1));
        i64::from(v[a as usize + n * b as usize])
    };
    let (i, j) = (p[0].div_euclid(den), p[1].div_euclid(den));
    let (fx, fy) = (p[0].rem_euclid(den), p[1].rem_euclid(den));
    let top = at(i, j) * (den - fx) + at(i + 1, j) * fx;
    let bot = at(i, j + 1) * (den - fx) + at(i + 1, j + 1) * fx;
    ((top * (den - fy) + bot * fy) / (den * den)) as i32
}

impl Basin {
    /// Builds the basin of `spec` (one thread, a fixed order).
    pub fn build(spec: &BasinSpec, rock_rows: u8) -> Self {
        assert!(
            spec.cells >= 16 && spec.cells.is_power_of_two(),
            "a basin is a power of two cells a side, 16 or more"
        );
        let beds = Beds::draw(spec.seed, rock_rows);
        let total: usize = PASSES.iter().sum();
        let mut pass = 0;
        let mut cut: Option<(Vec<i32>, usize)> = None;
        let mut last = None;
        for (level, &passes) in PASSES.iter().enumerate() {
            let scale = 1 << (2 - level);
            let n = spec.cells / scale;
            let mut grid = Grid::new(spec, &beds, n, spec.cell * scale as i32);
            let start = grid.h.clone();
            if let Some((cut, m)) = &cut {
                for k in 0..n * n {
                    let p = [(k % n) as i64, (k / n) as i64];
                    grid.h[k] -= bilinear(cut, *m, p, 2);
                }
            }
            for p in 0..passes {
                let done = (pass as i64 * 3 * 65536 / (2 * total as i64)).min(65536);
                grid.pass(done, p % ROUTE_EVERY == 0);
                pass += 1;
            }
            cut = Some((grid.cut(&start), n));
            last = Some(grid);
        }
        let mut grid = last.expect("three levels");
        // Needles, then the talus on whole voxels.
        for _ in 0..2 {
            let old = grid.h.clone();
            for k in 0..old.len() {
                if !grid.outlet[k] {
                    let mut nb = grid.around(k).map(|m| m.map_or(0, |m| old[m]));
                    nb.sort_unstable();
                    grid.h[k] = grid.h[k].min((nb[3] + nb[4]) / 2 + (NEEDLE << 8));
                }
            }
        }
        for h in &mut grid.h {
            *h = (*h + 128) >> 8;
        }
        let n = grid.n;
        let mut queued = vec![true; n * n];
        let mut queue: VecDeque<usize> = (0..n * n).collect();
        while let Some(k) = queue.pop_front() {
            queued[k] = false;
            if grid.outlet[k] {
                continue;
            }
            let mut lowered = false;
            loop {
                let limit = grid.talus_limit(k, grid.h[k], 0);
                if grid.h[k] <= limit {
                    break;
                }
                grid.h[k] = limit;
                lowered = true;
            }
            if lowered {
                for &d in &NB {
                    if let Some(m) = grid.step(k, d)
                        && !queued[m]
                    {
                        queued[m] = true;
                        queue.push_back(m);
                    }
                }
            }
        }
        let heights: Vec<i16> = grid
            .h
            .iter()
            .map(|&h| h.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
            .collect();
        let exit = {
            let i = n - 1;
            let rows: Vec<usize> = (0..n)
                .filter(|&j| grid.trunk[i + n * j] != i32::MAX)
                .collect();
            [
                i,
                rows.first().copied().unwrap_or(0),
                rows.last().map_or(0, |r| r + 1),
            ]
        };
        let mips = mips(&heights, n);
        Self {
            spec: *spec,
            beds,
            heights,
            mips,
            exit,
        }
    }

    /// The bytes a basin of `cells` a side holds: its heights and mips.
    pub const fn bytes_for(cells: usize) -> usize {
        let mut bytes = 2 * cells * cells;
        let mut side = cells / 2;
        while side > 0 {
            bytes += 4 * side * side;
            side /= 2;
        }
        bytes
    }

    /// The bytes this basin holds.
    pub fn bytes(&self) -> usize {
        2 * self.heights.len() + self.mips.iter().map(|m| 4 * m[0].len()).sum::<usize>()
    }

    /// FNV-1a over the heights, little-endian.
    pub fn hash(&self) -> u64 {
        let mut h = Fnv1a::default();
        for v in &self.heights {
            h.write(&v.to_le_bytes());
        }
        h.finish()
    }

    /// What it was built from.
    pub fn spec(&self) -> &BasinSpec {
        &self.spec
    }

    /// Its beds.
    pub fn beds(&self) -> &Beds {
        &self.beds
    }

    /// Cell `(i, j)`'s height, voxels.
    pub fn height(&self, i: usize, j: usize) -> i32 {
        i32::from(self.heights[i + self.spec.cells * j])
    }

    /// Whether cell `(i, j)` is an outlet: on the square's edge (the exit among them).
    pub fn is_outlet(&self, i: usize, j: usize) -> bool {
        let n = self.spec.cells;
        i == 0 || j == 0 || i == n - 1 || j == n - 1
    }

    /// The exit's cells: column `[0]`, rows `[1]..[2]`.
    pub fn exit(&self) -> [usize; 3] {
        self.exit
    }

    /// The most a cell at height `z` may stand over an edge (`diag` false) or corner
    /// neighbour, voxels.
    pub fn talus_rise(&self, z: i32, diag: bool) -> i32 {
        let rise = (TALUS[usize::from(!self.beds.at(z).hard)] * i64::from(self.spec.cell)) >> 8;
        (if diag { (rise * 92_682) >> 16 } else { rise }) as i32
    }

    /// Every cell's receiver on the kept heights, by the build's flood.
    pub fn receivers(&self) -> Vec<u32> {
        let mut grid = Grid::new(&self.spec, &self.beds, self.spec.cells, self.spec.cell);
        grid.h = self.heights.iter().map(|&h| i32::from(h) << 8).collect();
        grid.flood();
        grid.recv
    }

    /// The bilinear read at voxel column `p` (clamped to the square): Q8 voxels, and the
    /// span of the four cells it reads, voxels.
    pub fn sample(&self, p: [i32; 2]) -> (i64, i32) {
        let n = self.spec.cells as i64;
        let c = i64::from(self.spec.cell);
        let rel = [0, 1]
            .map(|k| (i64::from(p[k]) - i64::from(self.spec.origin[k])).clamp(0, (n - 1) * c));
        let (i, j) = (rel[0] / c, rel[1] / c);
        let (fx, fy) = (rel[0] - i * c, rel[1] - j * c);
        let at =
            |a: i64, b: i64| i64::from(self.heights[(a.min(n - 1) + n * b.min(n - 1)) as usize]);
        let q = [at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)];
        let top = q[0] * (c - fx) + q[1] * fx;
        let bot = q[2] * (c - fx) + q[3] * fx;
        let v = ((top * (c - fy) + bot * fy) << 8) / (c * c);
        let span = q.iter().max().unwrap_or(&0) - q.iter().min().unwrap_or(&0);
        (v, span as i32)
    }

    /// The basin's weight at `p`, Q16: 65536 inside, falling linearly to 0 over the
    /// square's last `blend` voxels, 0 beyond.
    pub fn weight(&self, p: [i32; 2], blend: i32) -> i64 {
        let far = (i64::from(self.spec.cells as i32 - 1)) * i64::from(self.spec.cell);
        let d = [0, 1]
            .map(|k| {
                let r = i64::from(p[k]) - i64::from(self.spec.origin[k]);
                r.min(far - r)
            })
            .into_iter()
            .min()
            .unwrap_or(0);
        (d.max(0) * 65536 / i64::from(blend.max(1))).min(65536)
    }

    /// The lowest and highest height of the cells a bilinear read anywhere in the voxel
    /// rectangle `min..=max` takes, from the mips (exact for the cells, so never a lie).
    pub fn range(&self, min: [i32; 2], max: [i32; 2]) -> (i32, i32) {
        let n = self.spec.cells as i64;
        let c = i64::from(self.spec.cell);
        let cell = |v: i32, k: usize| {
            ((i64::from(v) - i64::from(self.spec.origin[k])).clamp(0, (n - 1) * c) / c) as usize
        };
        let lo = [cell(min[0], 0), cell(min[1], 1)];
        let hi = [0, 1].map(|k| (cell(max[k], k) + 1).min(n as usize - 1));
        let mut level = 0;
        while (hi[0] >> level) - (lo[0] >> level) > 3 || (hi[1] >> level) - (lo[1] >> level) > 3 {
            level += 1;
        }
        let mut out = (i32::MAX, i32::MIN);
        for j in lo[1] >> level..=hi[1] >> level {
            for i in lo[0] >> level..=hi[0] >> level {
                let (a, b) = if level == 0 {
                    let h = self.height(i, j);
                    (h, h)
                } else {
                    let m = &self.mips[level - 1];
                    let side = self.spec.cells >> level;
                    (i32::from(m[0][i + side * j]), i32::from(m[1][i + side * j]))
                };
                out = (out.0.min(a), out.1.max(b));
            }
        }
        out
    }

    /// The lowest and highest height of every cell.
    pub fn extent(&self) -> (i32, i32) {
        let top = self.mips.last().expect("a basin has mips");
        (i32::from(top[0][0]), i32::from(top[1][0]))
    }
}

/// The lowest and highest mips of `heights` (`n` a side, a power of two).
fn mips(heights: &[i16], n: usize) -> Vec<[Vec<i16>; 2]> {
    let mut out: Vec<[Vec<i16>; 2]> = Vec::new();
    let mut side = n;
    while side > 1 {
        let half = side / 2;
        let (lo_prev, hi_prev): (&[i16], &[i16]) = match out.last() {
            Some(m) => (&m[0], &m[1]),
            None => (heights, heights),
        };
        let mut lo = vec![0; half * half];
        let mut hi = vec![0; half * half];
        for j in 0..half {
            for i in 0..half {
                let at = |v: &[i16], a: usize, b: usize| v[(2 * i + a) + side * (2 * j + b)];
                let q = [(0, 0), (1, 0), (0, 1), (1, 1)];
                lo[i + half * j] = q.iter().map(|&(a, b)| at(lo_prev, a, b)).min().unwrap_or(0);
                hi[i + half * j] = q.iter().map(|&(a, b)| at(hi_prev, a, b)).max().unwrap_or(0);
            }
        }
        out.push([lo, hi]);
        side = half;
    }
    out
}

/// The basins built so far in this process, one per spec, each kept for the process's life.
static SHARED: Mutex<Vec<(BasinSpec, u8, &'static Basin)>> = Mutex::new(Vec::new());

/// The basin of `spec`, built on the first call (under a lock, so racing callers wait for one
/// build) and shared read-only after.
pub fn shared(spec: &BasinSpec, rock_rows: u8) -> &'static Basin {
    let mut held = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, b)) = held.iter().find(|(s, r, _)| s == spec && *r == rock_rows) {
        return b;
    }
    let b: &'static Basin = Box::leak(Box::new(Basin::build(spec, rock_rows)));
    held.push((*spec, rock_rows, b));
    b
}
