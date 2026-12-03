//! Regions (ADR-0101): a partition of the plane into cells around seeded sites, one site per
//! cell of a square lattice, jittered inside its cell, found after an optional integer domain
//! warp.
//!
//! **A site** is a lattice cell, its position (the cell's minimum corner plus a hashed offset
//! inside the jitter's span) and a hash. The engine gives a site no kind: the consumer maps the
//! hash, or its own fields read at the position, to whatever it calls a region.
//!
//! **A sample** of column `p` warps it to `q` (two [`ValueNoise`] fields, each offsetting one
//! axis by up to the warp's amplitude), then finds the nearest and the second-nearest sites to
//! `q` among the 5 x 5 cells about `q`'s cell, and `q`'s distance to the bisector between
//! them, `(|q - s2|^2 - |q - s1|^2) / (2 |s2 - s1|)` in whole voxels, the denominator by
//! [`isqrt`]. With the jitter at most the cell, the nearest site lies within `sqrt(2)` cells
//! of `q` and the second within `sqrt(1.5^2 + 1)` (about 1.80) cells, while every site three
//! cells out or more is at least 2 cells away: the 5 x 5 cells hold both. Ties go to the lower
//! `(cy, cx)`. Every value is an integer function of the seed and the column, so any chunk
//! asks in any order on any thread and gets the same answer.

use crate::fixed::isqrt;
use crate::hash::{ValueNoise, hash3, mix64};

/// A region map's parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regions {
    /// The seed of the sites and the warp.
    pub seed: u64,
    /// The lattice's cell edge in voxels (at least 2).
    pub cell: u32,
    /// The span a site is jittered over inside its cell, in 256ths of the cell (at most 256:
    /// anywhere in it), centred in the cell.
    pub jitter: u16,
    /// The warp: the noise's cell as a power of two, and the largest offset per axis in
    /// voxels. The search runs about the warped column, so any amplitude keeps it exact.
    pub warp: Option<(u32, i32)>,
}

/// One region's site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    /// The lattice cell holding the site.
    pub cell: [i32; 2],
    /// The site's column, in voxels.
    pub at: [i32; 2],
    /// The site's hash, for the consumer to map to a region.
    pub hash: u64,
}

/// A column's two nearest sites and its distance to the border between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RegionSample {
    /// The nearest site.
    pub site: Site,
    /// The second-nearest site.
    pub next: Site,
    /// The warped column's distance to the bisector of `site` and `next`, in voxels, rounded
    /// down: 0 on the border.
    pub edge: i32,
}

impl RegionSample {
    /// The site a column at this sample takes inside a dithered border of half-width `band`:
    /// `next` with probability `(band - edge) / (2 band)` when `edge < band` (by `h`, the
    /// caller's hash of the column), `site` otherwise. On the border each side is equally
    /// likely; at `band` and beyond, the nearest always.
    pub fn blend(&self, band: u32, h: u64) -> &Site {
        let edge = u64::try_from(self.edge.max(0)).unwrap_or(0);
        let band = u64::from(band);
        if band == 0 || edge >= band {
            return &self.site;
        }
        if h % (2 * band) < band - edge {
            &self.next
        } else {
            &self.site
        }
    }
}

const SITE_SALT: u64 = 0x2E61_0000_0000_0001;
const WARP_SALT: u64 = 0x2E61_0000_0000_0002;

impl Regions {
    /// The site of lattice cell `c`.
    pub fn site(&self, c: [i32; 2]) -> Site {
        let h = hash3(mix64(self.seed ^ SITE_SALT), [c[0], c[1], 0]);
        let cell = i64::from(self.cell.max(2));
        let span = (cell * i64::from(self.jitter.min(256)) / 256).max(1);
        let pad = (cell - span) / 2;
        let off = [h & 0xFFFF_FFFF, h >> 32].map(|v| pad + (v % span as u64) as i64);
        Site {
            cell: c,
            at: [0, 1].map(|k| (i64::from(c[k]) * cell + off[k]) as i32),
            hash: h,
        }
    }

    /// Column `xy` after the warp.
    pub fn warped(&self, xy: [i32; 2]) -> [i32; 2] {
        let Some((log2, amp)) = self.warp else {
            return xy;
        };
        let s = mix64(self.seed ^ WARP_SALT);
        let field = |k: u64| ValueNoise::new(s ^ k, log2).sample([xy[0], xy[1], 0]);
        [0, 1].map(|k| xy[k] + (field(k as u64) * i64::from(amp) / 32768) as i32)
    }

    /// The lattice cell holding voxel column `q`.
    pub fn cell_of(&self, q: [i32; 2]) -> [i32; 2] {
        let cell = i64::from(self.cell.max(2));
        q.map(|v| i64::from(v).div_euclid(cell) as i32)
    }

    /// Column `xy`'s sample (module docs).
    pub fn sample(&self, xy: [i32; 2]) -> RegionSample {
        let q = self.warped(xy);
        let c = self.cell_of(q);
        let mut best: [Option<(i64, Site)>; 2] = [None, None];
        for dy in -2..=2 {
            for dx in -2..=2 {
                let s = self.site([c[0] + dx, c[1] + dy]);
                let d = dist2(q, s.at);
                // Cells are visited by (cy, cx) ascending, so a strict `<` keeps ties on the
                // lower cell.
                if best[0].is_none_or(|b| d < b.0) {
                    best[1] = best[0];
                    best[0] = Some((d, s));
                } else if best[1].is_none_or(|b| d < b.0) {
                    best[1] = Some((d, s));
                }
            }
        }
        let [Some((d1, site)), Some((d2, next))] = best else {
            unreachable!("25 cells hold two sites")
        };
        RegionSample {
            site,
            next,
            edge: bisector(d1, d2, site.at, next.at),
        }
    }
}

fn dist2(a: [i32; 2], b: [i32; 2]) -> i64 {
    (0..2)
        .map(|k| (i64::from(a[k]) - i64::from(b[k])).pow(2))
        .sum()
}

/// `(d2 - d1) / (2 |s2 - s1|)` rounded down, `|s2 - s1|` by [`isqrt`] (at least 1).
pub fn bisector(d1: i64, d2: i64, s1: [i32; 2], s2: [i32; 2]) -> i32 {
    let gap = (isqrt(dist2(s1, s2) as u128) as i64).max(1);
    ((d2 - d1).div_euclid(2 * gap)).min(i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests;
