//! The outdoor and forest sources' far-field coarse path (ADR-0028) against the exact
//! downsample of their full-detail generation (each full chunk's mips in place, as
//! `svet_world::downsample_clip` writes them): the hills' centre-sampled cells sit on the
//! downsample's surface outside the sealed caverns, every coarse cell is the point sample of the
//! full detail at its test voxel, each column's top cell is grass, the tunnel and the chamber
//! are carved, the analytic rock bound changes no answer, and every cell of a tree's box is the downsample's, chunk by chunk, under both readings of the
//! half rule and both canopy arms, or under the sampled tree arm the envelope's point sample.

use std::collections::HashMap;

use flythrough::outdoor::{
    BARK, CAVE_DEPTH, CHAMBER_RADIUS, GRASS, LEAF_ROWS, OutdoorSource, TUNNEL_RADIUS,
};
use flythrough::trees::{FarCanopy, FarTrees, ForestSource, LEAF_FILL, Placement, TreeDensity};
use svet_world::{
    AIR, Chunk, ChunkCoord, ChunkExtent, ChunkMips, ClipChunk, ClipCoord, ClipFill, MaterialId,
    MipRule, WorldSource,
};

/// Worker threads for the generation: a few, since the quick tier runs tests side by side.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().min(6))
}

/// `f` over `items` on [`threads`] threads, the results in `items`' order.
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = threads();
    let f = &f;
    let mut parts: Vec<Vec<(usize, R)>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..n)
            .map(|t| {
                s.spawn(move || {
                    items
                        .iter()
                        .enumerate()
                        .skip(t)
                        .step_by(n)
                        .map(|(i, x)| (i, f(x)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut all: Vec<(usize, R)> = parts.drain(..).flatten().collect();
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

fn coarse(source: &impl WorldSource, at: ClipCoord, rule: MipRule) -> ClipChunk {
    let mut out = Chunk::default();
    match source.coarse_chunk(at, rule, &mut out) {
        ClipFill::Uniform(m) => ClipChunk::Uniform(m),
        ClipFill::Cells => ClipChunk::Cells(Box::new(out)),
        ClipFill::Unsupported => panic!("{at:?}: no coarse path"),
    }
}

/// The voxel heights of the columns `x0..x0 + nx`, `y0..y0 + ny`, x fastest.
fn heights(source: &OutdoorSource, [x0, y0]: [i32; 2], [nx, ny]: [usize; 2]) -> Vec<i32> {
    let rows: Vec<i32> = (0..ny as i32).collect();
    par_map(&rows, |&y| {
        (0..nx as i32)
            .map(|x| source.height(x0 + x, y0 + y))
            .collect::<Vec<_>>()
    })
    .concat()
}

/// One level's cells over a box of full chunks, x fastest; cell `[0, 0, 0]` is the box's
/// minimum corner.
struct Grid {
    dim: [usize; 3],
    cells: Vec<MaterialId>,
}

impl Grid {
    fn new(full: ChunkExtent, level: u8) -> Self {
        let per = 64 >> level;
        let dim = [0, 1, 2].map(|k| (full.max.0[k] - full.min.0[k]) as usize * per);
        Self {
            dim,
            cells: vec![AIR; dim[0] * dim[1] * dim[2]],
        }
    }

    /// The downsample: each full chunk's level-`level` mips in place, as
    /// `svet_world::downsample_clip` writes them.
    fn of_mips(full: ChunkExtent, level: u8, mips: &HashMap<ChunkCoord, ChunkMips>) -> Self {
        let mut grid = Self::new(full, level);
        let per = 64 >> level;
        for f in full.coords() {
            let o = [0, 1, 2].map(|k| (f.0[k] - full.min.0[k]) as usize * per);
            let m = &mips[&f];
            for z in 0..per {
                for y in 0..per {
                    for x in 0..per {
                        let c = [x, y, z].map(|v| v as i32);
                        grid.set(
                            [o[0] + x, o[1] + y, o[2] + z],
                            m.cell(usize::from(level), c),
                        );
                    }
                }
            }
        }
        grid
    }

    /// The coarse path's cells: `clips`, the clip chunks of `level` that cover `full`.
    fn of_clips(full: ChunkExtent, level: u8, clips: &[(ClipCoord, ClipChunk)]) -> Self {
        let mut grid = Self::new(full, level);
        let per = 64 >> level;
        let base = full.min.0.map(|v| i64::from(v) * per as i64);
        for (at, clip) in clips {
            let o = at.chunk.0.map(|v| i64::from(v) * 64);
            for z in 0..64 {
                for y in 0..64 {
                    for x in 0..64 {
                        let c = [x, y, z];
                        let g = [0, 1, 2].map(|k| o[k] + c[k] - base[k]);
                        if (0..3).all(|k| (0..grid.dim[k] as i64).contains(&g[k])) {
                            let g = g.map(|v| v as usize);
                            grid.set(g, clip.cell(c.map(|v| v as i32)));
                        }
                    }
                }
            }
        }
        grid
    }

    fn index(&self, c: [usize; 3]) -> usize {
        c[0] + self.dim[0] * (c[1] + self.dim[1] * c[2])
    }

    fn get(&self, c: [usize; 3]) -> MaterialId {
        self.cells[self.index(c)]
    }

    fn set(&mut self, c: [usize; 3], m: MaterialId) {
        let i = self.index(c);
        self.cells[i] = m;
    }

    /// Whether the cells within one of `c` (its 26-neighbourhood and itself, inside the grid)
    /// hold both solid and air.
    fn changes_near(&self, c: [usize; 3]) -> bool {
        let (mut solid, mut air) = (false, false);
        for dz in -1i64..=1 {
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let q = [dx, dy, dz];
                    let p: Option<Vec<usize>> = (0..3)
                        .map(|k| {
                            let v = c[k] as i64 + q[k];
                            (0..self.dim[k] as i64).contains(&v).then_some(v as usize)
                        })
                        .collect();
                    if let Some(p) = p {
                        if self.get([p[0], p[1], p[2]]) == AIR {
                            air = true;
                        } else {
                            solid = true;
                        }
                    }
                }
            }
        }
        solid && air
    }

    /// The face neighbours of `c` inside the grid.
    fn faces(&self, c: [usize; 3]) -> impl Iterator<Item = [usize; 3]> + '_ {
        (0..3).flat_map(move |k| {
            [-1i64, 1].into_iter().filter_map(move |d| {
                let v = c[k] as i64 + d;
                (0..self.dim[k] as i64).contains(&v).then(|| {
                    let mut p = c;
                    p[k] = v as usize;
                    p
                })
            })
        })
    }

    /// Whether solid cell `c` has an air face neighbour inside the grid.
    fn exposed(&self, c: [usize; 3]) -> bool {
        self.faces(c).any(|p| self.get(p) == AIR)
    }
}

/// The inclusive bounding box of the voxels `OutdoorSource::carved` holds: the tunnel's
/// capsule about its axis and the chamber's sphere.
fn carve_bounds(source: &OutdoorSource) -> [[i64; 3]; 2] {
    let [a, b] = source.tunnel();
    let c = source.chamber().0.map(i64::from);
    [
        [0, 1, 2].map(|k| (a[k].min(b[k]) - TUNNEL_RADIUS).min(c[k] - CHAMBER_RADIUS)),
        [0, 1, 2].map(|k| (a[k].max(b[k]) + TUNNEL_RADIUS).max(c[k] + CHAMBER_RADIUS)),
    ]
}

/// Bar 1's reading over a box of full chunks at one level (the downsample under `Half`).
#[derive(Debug, Default)]
struct Judged {
    /// Cells judged: every cell but the cavern-exempt ones and the downsample's exposed cells
    /// in the cavern zone.
    judged: usize,
    /// Judged cells whose occupancy differs.
    differ: usize,
    /// The downsample's judged exposed solid cells, and those whose material differs.
    exposed: usize,
    exposed_differ: usize,
    /// `exposed_differ` split three ways: the coarse cell air; the coarse cell solid under a
    /// solid coarse cell; the coarse cell its column's top solid cell (no solid coarse cell
    /// over it in the grid), counted by (coarse, downsample) material pair.
    exposed_differ_air: usize,
    exposed_differ_under: usize,
    exposed_differ_top: Vec<((MaterialId, MaterialId), usize)>,
    exempt: usize,
    /// Judged cells that differ farther than one cell from a solid-to-air change of the
    /// downsample: (grid cell, its minimum voxel, coarse, downsample, the depth of the cell's
    /// top voxel under its lowest column, its solid voxels in the full detail of its `e^3`),
    /// the first 16.
    far: Vec<Far>,
    far_count: usize,
    /// Bar 1d: cells whose test voxel is read against `material_at` (every cell but the
    /// caverns), and those whose test voxel is a cavern's.
    point_checked: usize,
    point_cavern: usize,
    /// Cells where the coarse occupancy and `material_at` of the test voxel disagree: (grid
    /// cell, test voxel, coarse, `material_at`), the first 16.
    point_fail: Vec<PointFail>,
    point_fail_count: usize,
}

/// A cell that is not the point sample of its test voxel ([`Judged::point_fail`]).
type PointFail = ([usize; 3], [i32; 3], MaterialId, MaterialId);

/// A judged cell farther than one cell from the downsample's surface ([`Judged::far`]).
type Far = ([usize; 3], [i64; 3], MaterialId, MaterialId, i64, usize);

impl Judged {
    fn shares(&self) -> String {
        format!(
            "{} of {} judged cells differ in occupancy ({:.4} %); {} of {} exposed cells differ \
             in material ({:.2} %): coarse air {}, solid under a solid coarse cell {}, the \
             coarse top cell {} by (coarse, downsample) {:?}; {} cavern-exempt cells; {} \
             farther than a cell; bar 1d: {} cells point-checked, {} cavern test voxels, {} \
             disagree",
            self.differ,
            self.judged,
            100.0 * self.differ as f64 / self.judged.max(1) as f64,
            self.exposed_differ,
            self.exposed,
            100.0 * self.exposed_differ as f64 / self.exposed.max(1) as f64,
            self.exposed_differ_air,
            self.exposed_differ_under,
            self.exposed_differ_top
                .iter()
                .map(|(_, n)| n)
                .sum::<usize>(),
            self.exposed_differ_top,
            self.exempt,
            self.far_count,
            self.point_checked,
            self.point_cavern,
            self.point_fail_count,
        )
    }

    /// Bar 1d's assertion: no cell disagrees with `material_at` of its test voxel.
    fn assert_point_sample(&self, what: &str) {
        assert!(
            self.point_fail.is_empty() && self.point_checked > 0,
            "{what}: {} cells (grid cell, test voxel, coarse, material_at) where the coarse \
             path is not the point sample: {:?}",
            self.point_fail_count,
            self.point_fail
        );
    }
}

/// Bar 1 over the full chunks `full` of `source`'s outdoor world at `level`, `mips` their
/// full-detail mips under `Half`. A cell is *cavern-exempt* when the coarse path has it solid,
/// the downsample has it air, its top voxel lies more than `CAVE_DEPTH` under the surface of
/// every column it covers, and none of its voxels is carved. The *cavern zone* is the cells
/// whose top voxel lies that deep with no carved voxel in the cell or a face neighbour; the
/// downsample's exposed cells there are left out of both shares. Every other cell is judged.
/// Bar 1d is read over every cell: the coarse cell is solid exactly when `material_at` of its
/// test voxel `lo + e / 2 - 1` (on each axis) is, a cavern's test voxel apart. `cols` are the
/// surface heights of every column of `full`'s footprint, x fastest.
fn judge(
    source: &OutdoorSource,
    full: ChunkExtent,
    level: u8,
    mips: &HashMap<ChunkCoord, ChunkMips>,
    cols: &[i32],
) -> Judged {
    let lo_clip = full.min.0.map(|v| v >> level);
    let hi_clip = full.max.0.map(|v| ((v - 1) >> level) + 1);
    let ats: Vec<ClipCoord> = ChunkExtent::new(lo_clip, hi_clip)
        .coords()
        .into_iter()
        .map(|c| ClipCoord::new(level, c))
        .collect();
    let clips: Vec<(ClipCoord, ClipChunk)> = ats
        .iter()
        .copied()
        .zip(par_map(&ats, |&at| coarse(source, at, MipRule::Half)))
        .collect();
    let got = Grid::of_clips(full, level, &clips);
    let want = Grid::of_mips(full, level, mips);
    let e = 1usize << level;
    let base = full.min.0.map(|v| i64::from(v) * 64);
    let ncol = [0, 1].map(|k| (full.max.0[k] - full.min.0[k]) as usize * 64);
    let [dx, dy, dz] = want.dim;
    // The lowest surface over each cell column.
    let mut low = vec![i32::MAX; dx * dy];
    for y in 0..ncol[1] {
        for x in 0..ncol[0] {
            let i = x / e + dx * (y / e);
            low[i] = low[i].min(cols[x + ncol[0] * y]);
        }
    }
    // Whether any voxel of a cell is carved, over the cells the carve's box meets.
    let [ca, cb] = carve_bounds(source);
    let ce = e as i64;
    let cell_lo = |c: [usize; 3]| [0, 1, 2].map(|k| base[k] + c[k] as i64 * ce);
    let meets = |c: [usize; 3]| {
        let l = cell_lo(c);
        (0..3).all(|k| l[k] <= cb[k] && ca[k] < l[k] + ce)
    };
    let zs: Vec<usize> = (0..dz).collect();
    let carved: Vec<bool> = par_map(&zs, |&z| {
        let mut row = vec![false; dx * dy];
        for y in 0..dy {
            for x in 0..dx {
                let c = [x, y, z];
                if !meets(c) {
                    continue;
                }
                let l = cell_lo(c);
                row[x + dx * y] = (0..e * e * e).any(|i| {
                    let v = [i % e, i / e % e, i / (e * e)];
                    source.carved([0, 1, 2].map(|k| (l[k] + v[k] as i64) as i32))
                });
            }
        }
        row
    })
    .concat();
    let depth = |c: [usize; 3]| {
        let top = base[2] + (c[2] as i64 + 1) * ce - 1;
        i64::from(low[c[0] + dx * c[1]]) - top
    };
    let deep = |c: [usize; 3]| depth(c) > i64::from(CAVE_DEPTH);
    let mut out = Judged::default();
    let mut top: HashMap<(MaterialId, MaterialId), usize> = HashMap::new();
    for z in 0..dz {
        for y in 0..dy {
            for x in 0..dx {
                let c = [x, y, z];
                let (g, w) = (got.get(c), want.get(c));
                let carved_here = carved[want.index(c)];
                if g != AIR && w == AIR && deep(c) && !carved_here {
                    out.exempt += 1;
                    continue;
                }
                let exposed = w != AIR && want.exposed(c);
                if exposed
                    && deep(c)
                    && !carved_here
                    && !want.faces(c).any(|p| carved[want.index(p)])
                {
                    continue;
                }
                out.judged += 1;
                if (g == AIR) != (w == AIR) {
                    out.differ += 1;
                    if !want.changes_near(c) {
                        out.far_count += 1;
                        if out.far.len() < 16 {
                            let l = cell_lo(c);
                            let solid = (0..e * e * e)
                                .filter(|&i| {
                                    let v = [i % e, i / e % e, i / (e * e)];
                                    let p = [0, 1, 2].map(|k| (l[k] + v[k] as i64) as i32);
                                    source.material(p) != AIR
                                })
                                .count();
                            out.far.push((c, l, g, w, depth(c), solid));
                        }
                    }
                }
                if exposed {
                    out.exposed += 1;
                    if g != w {
                        out.exposed_differ += 1;
                        let above = (z + 1 < dz).then(|| got.get([x, y, z + 1]));
                        if g == AIR {
                            out.exposed_differ_air += 1;
                        } else if above.is_some_and(|m| m != AIR) {
                            out.exposed_differ_under += 1;
                        } else {
                            *top.entry((g, w)).or_default() += 1;
                        }
                    }
                }
            }
        }
    }
    out.exposed_differ_top = top.into_iter().collect();
    out.exposed_differ_top.sort();
    // Bar 1d: each cell against `material_at` of its test voxel `lo + e / 2 - 1`, read over the
    // test voxel's own column, unless that voxel is a cavern's (more than `CAVE_DEPTH` under its
    // column and not carved). Only a cell whose box meets the carve's can hold a carved voxel.
    let half = ce / 2 - 1;
    let rows: Vec<(usize, usize, Vec<PointFail>)> = par_map(&zs, |&z| {
        let (mut checked, mut cavern, mut fails) = (0, 0, Vec::new());
        for y in 0..dy {
            for x in 0..dx {
                let c = [x, y, z];
                let t = cell_lo(c).map(|v| (v + half) as i32);
                let col = (i64::from(t[0]) - base[0]) as usize
                    + ncol[0] * (i64::from(t[1]) - base[1]) as usize;
                let h = cols[col];
                let carved_t = meets(c) && source.carved(t);
                if t[2] < h - CAVE_DEPTH && !carved_t {
                    cavern += 1;
                    continue;
                }
                checked += 1;
                let (g, m) = (got.get(c), source.material_at(t, h));
                if (g == AIR) != (m == AIR) {
                    fails.push((c, t, g, m));
                }
            }
        }
        (checked, cavern, fails)
    });
    for (checked, cavern, fails) in rows {
        out.point_checked += checked;
        out.point_cavern += cavern;
        out.point_fail_count += fails.len();
        let room = 16 - out.point_fail.len().min(16);
        out.point_fail.extend(fails.into_iter().take(room));
    }
    out
}

/// The full-detail mips under `Half` of `source`'s full chunks `full`.
fn half_mips(source: &OutdoorSource, full: ChunkExtent) -> HashMap<ChunkCoord, ChunkMips> {
    mips_of(source, &full.coords(), MipRule::Half)
}

/// Bar 1 over the level-1 clip chunks x `x0..x0 + n`, y `y0..y0 + n` of seed 1's hills and
/// as many in z as the surface over them needs: the judged shares, and the assertion.
fn bar_1(x0: i32, y0: i32, n: i32, z: Option<[i32; 2]>) {
    let source = OutdoorSource::new(1);
    let side = n as usize * 128;
    let cols = heights(&source, [x0 * 128, y0 * 128], [side, side]);
    let (lo, hi) = cols
        .iter()
        .fold((i32::MAX, i32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
    // Unless given, from the clip chunk holding the cell under the lowest surface to the one
    // over the highest.
    let [z0, z1] = z.unwrap_or([(lo - 2).div_euclid(128), (hi + 2).div_euclid(128) + 1]);
    assert!(
        lo.div_euclid(128) < hi.div_euclid(128)
            && z1 - z0 <= 4
            && z0 * 128 < lo - 1
            && z1 * 128 > hi + 1,
        "the surface {lo}..={hi} in clip chunks z {z0}..{z1}"
    );
    let full = ChunkExtent::new(
        [x0 * 2, y0 * 2, z0 * 2],
        [(x0 + n) * 2, (y0 + n) * 2, z1 * 2],
    );
    let mips = half_mips(&source, full);
    for level in 1..=3u8 {
        let j = judge(&source, full, level, &mips, &cols);
        println!(
            "level {level}, level-1 clip x {x0}..{}, y {y0}..{}, z {z0}..{z1}, surface \
             {lo}..={hi}: {}",
            x0 + n,
            y0 + n,
            j.shares()
        );
        j.assert_point_sample(&format!("level {level}"));
        if level == 1 {
            assert!(
                j.far.is_empty(),
                "judged cells (grid cell, minimum voxel, coarse, downsample, depth under the \
                 lowest column, solid voxels) farther than one cell from the downsample's \
                 surface: {:?}",
                j.far
            );
        }
    }
}

/// Bar 1 (gate form). Over a 4 x 4 block of level-1 clip chunks of the bare hills, clear of
/// the tunnel and the chamber, as many in z as the surface needs (at most 4) and crossing a
/// clip chunk's face in z, every judged cell where the coarse path's occupancy and the `Half`
/// downsample's differ lies within one cell (26-neighbourhood) of a solid-to-air change of
/// the downsample ([`judge`] names the cells left out), at level 1. Bar 1d at levels 1 to 3
/// over the same box: every coarse cell is the point sample of its test voxel, caverns apart.
/// Prints the judged shares at levels 1 to 3.
#[test]
fn coarse_cells_sit_within_a_cell_of_the_downsample() {
    bar_1(GATE_BLOCK[0], GATE_BLOCK[1], 4, None);
}

/// Bar 1 (wide form): the 8 x 8 x 4 block of level-1 clip chunks from `[8, 8, 2]` (voxels x
/// and y `[1024, 2048)`, z `[256, 768)`).
#[test]
#[ignore = "soak"]
fn coarse_cells_sit_within_a_cell_of_the_downsample_wide() {
    bar_1(8, 8, 8, Some([2, 6]));
}

/// The gate form's block, inside the wide form's: its surface crosses a clip chunk's face in z.
const GATE_BLOCK: [i32; 2] = [8, 8];

/// Bar 1b. Over every column of the wide form's footprint (voxels `[1024, 2048)` in x and y),
/// the surfaces of 4-adjacent columns differ by less than `CAVE_DEPTH`, so no cavern (more
/// than `CAVE_DEPTH` under its own column) has open air beside it. Prints the largest step.
#[test]
fn no_cavern_opens_to_the_surface() {
    let source = OutdoorSource::new(1);
    let n = 1024usize;
    let cols = heights(&source, [1024, 1024], [n + 1, n + 1]);
    let mut step = (0, [0usize; 2]);
    for y in 0..n {
        for x in 0..n {
            let h = cols[x + (n + 1) * y];
            for d in [cols[x + 1 + (n + 1) * y], cols[x + (n + 1) * (y + 1)]] {
                if (h - d).abs() > step.0 {
                    step = ((h - d).abs(), [x, y]);
                }
            }
        }
    }
    println!(
        "largest step between 4-adjacent columns: {} voxels, at column {:?}",
        step.0,
        [1024 + step.1[0], 1024 + step.1[1]]
    );
    assert!(step.0 < CAVE_DEPTH, "{step:?}");
}

/// Bar 1e. Over bar 1 gate form's footprint (voxels `[1024, 1536)` in x and y), the coarse path
/// alone at levels 1 to 3, over clip chunks in z from under the lowest surface to over the
/// highest: every cell column's top solid cell is `GRASS`. Prints, per level, the share of
/// cell columns whose top solid cell is another material.
#[test]
fn the_top_cell_of_every_column_is_grass() {
    let source = OutdoorSource::new(1);
    let v0 = GATE_BLOCK.map(|v| i64::from(v) * 128);
    let side = 512i64;
    let cols = heights(&source, [v0[0] as i32, v0[1] as i32], [side as usize; 2]);
    let (lo, hi) = cols
        .iter()
        .fold((i32::MAX, i32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
    let mut wrong = Vec::new();
    for level in 1..=3u8 {
        let e = 1i64 << level;
        let span = 64 * e;
        let z0 = (i64::from(lo) - 2 * e).div_euclid(span);
        let z1 = (i64::from(hi) + 2 * e).div_euclid(span) + 1;
        let n = side / span;
        let ats: Vec<ClipCoord> = ChunkExtent::new(
            [(v0[0] / span) as i32, (v0[1] / span) as i32, z0 as i32],
            [
                (v0[0] / span + n) as i32,
                (v0[1] / span + n) as i32,
                z1 as i32,
            ],
        )
        .coords()
        .into_iter()
        .map(|c| ClipCoord::new(level, c))
        .collect();
        let clips: HashMap<[i32; 3], ClipChunk> = ats
            .iter()
            .map(|at| at.chunk.0)
            .zip(par_map(&ats, |&at| coarse(&source, at, MipRule::Half)))
            .collect();
        let per = 64i64;
        let ncell = side / e;
        let zcells = (z1 - z0) * per;
        let cell = |c: [i64; 3]| {
            let g = [v0[0] / e + c[0], v0[1] / e + c[1], z0 * per + c[2]];
            let at = g.map(|v| v.div_euclid(per) as i32);
            clips[&at].cell(g.map(|v| v.rem_euclid(per) as i32))
        };
        let mut tops: HashMap<MaterialId, usize> = HashMap::new();
        for y in 0..ncell {
            for x in 0..ncell {
                assert_eq!(
                    cell([x, y, zcells - 1]),
                    AIR,
                    "level {level}: column {x}, {y}"
                );
                let top = (0..zcells)
                    .rev()
                    .map(|z| cell([x, y, z]))
                    .find(|&m| m != AIR)
                    .unwrap_or_else(|| panic!("level {level}: column {x}, {y} is air"));
                *tops.entry(top).or_default() += 1;
            }
        }
        let total = (ncell * ncell) as usize;
        let other = total - tops.get(&GRASS).copied().unwrap_or(0);
        let mut by: Vec<_> = tops.into_iter().collect();
        by.sort();
        println!(
            "level {level}: {other} of {total} cell columns topped by other than grass \
             ({:.2} %); top materials {by:?}",
            100.0 * other as f64 / total as f64
        );
        if other > 0 {
            wrong.push((level, other, total));
        }
    }
    assert!(
        wrong.is_empty(),
        "(level, columns not topped by grass, columns): {wrong:?}"
    );
}

/// Bar 1c. Over the level-1 clip chunks that cover the tunnel's and the chamber's box, at
/// levels 1 to 3: bar 1d (every coarse cell is the point sample of its test voxel, caverns
/// apart), and every coarse cell holding a voxel of the tunnel's axis is air. Prints the judged
/// shares and the cells that differ farther than a cell from the downsample's surface, each
/// with its solid voxel count in the full detail (not asserted: where the detail is thinner
/// than half a cell, as in the roof slot, the point sample keeps what the downsample drops).
#[test]
fn the_tunnel_is_carved_in_the_far_field() {
    let source = OutdoorSource::new(1);
    let [a, b] = carve_bounds(&source);
    let full = ChunkExtent::new(
        a.map(|v| (v.div_euclid(128) * 2) as i32),
        b.map(|v| ((v.div_euclid(128) + 1) * 2) as i32),
    );
    let fmin = full.min.0.map(|v| v * 64);
    let n = [0, 1].map(|k| (full.max.0[k] - full.min.0[k]) as usize * 64);
    let cols = heights(&source, [fmin[0], fmin[1]], n);
    let mips = half_mips(&source, full);
    // The axis, one voxel per step along x (its run, 600, is its longest component).
    let [m, c] = source.tunnel();
    let d = [0, 1, 2].map(|k| c[k] - m[k]);
    assert!(d[0] > d[1].abs() && d[0] > d[2].abs(), "{d:?}");
    let axis: Vec<[i64; 3]> = (0..=d[0])
        .map(|i| [0, 1, 2].map(|k| m[k] + d[k] * i / d[0]))
        .collect();
    for level in 1..=3u8 {
        let j = judge(&source, full, level, &mips, &cols);
        println!(
            "level {level}, full chunks {:?}..{:?}: {}",
            full.min.0,
            full.max.0,
            j.shares()
        );
        println!(
            "level {level}: cells farther than a cell (grid cell, minimum voxel, coarse, \
             downsample, depth under the lowest column, solid voxels of {}): {:?}",
            1 << (3 * level),
            j.far
        );
        j.assert_point_sample(&format!("level {level}"));
        let e = 1i64 << level;
        let mut clips: HashMap<ClipCoord, ClipChunk> = HashMap::new();
        let mut checked = 0;
        for p in &axis {
            let cell = p.map(|v| v.div_euclid(e));
            let at = ClipCoord::new(level, cell.map(|v| v.div_euclid(64) as i32));
            let clip = clips
                .entry(at)
                .or_insert_with(|| coarse(&source, at, MipRule::Half));
            let local = cell.map(|v| v.rem_euclid(64) as i32);
            assert_eq!(
                clip.cell(local),
                AIR,
                "level {level}: the cell holding axis voxel {p:?} is solid"
            );
            checked += 1;
        }
        assert_eq!(checked, axis.len());
    }
}

/// The rock bound. Over bar 1 wide form's footprint (voxels `[1024, 2048)` in x and y) and z
/// `[-1024, 1024)` (under the bound's depth to over the highest surface), at levels 1 to 3:
/// every clip chunk `OutdoorSource::rock_bound` takes is one the column scan alone
/// (`coarse_scan`) answers `Uniform(ROCK)`, and the coarse path answers it so; the bound takes
/// some at every level. Over every clip chunk of levels 1 to 3 meeting the carve's box (the
/// test's own `carve_bounds`) of seeds 1 to 64, the bound takes none, and some of them lie
/// deep enough that the carve alone keeps the bound off. Prints per level the clip chunks the
/// bound takes and the ones the scan alone answers rock, and the carve's clip chunks.
#[test]
fn the_rock_bound_changes_no_answer() {
    let source = OutdoorSource::new(1);
    let rock = ClipFill::Uniform(flythrough::cave::ROCK);
    let scan = |at: ClipCoord| source.coarse_scan(at, &mut Chunk::default());
    for level in 1..=3u8 {
        let span = 64i32 << level;
        let ats: Vec<ClipCoord> = ChunkExtent::new(
            [1024 / span, 1024 / span, -1024 / span],
            [2048 / span, 2048 / span, 1024 / span],
        )
        .coords()
        .into_iter()
        .map(|c| ClipCoord::new(level, c))
        .collect();
        let answers = par_map(&ats, |&at| {
            let bound = source.rock_bound(at);
            let full = source.coarse_chunk(at, MipRule::Half, &mut Chunk::default());
            (bound, scan(at), full)
        });
        let mut taken = 0;
        for (at, (bound, alone, full)) in ats.iter().zip(&answers) {
            if *bound {
                taken += 1;
                assert_eq!(*alone, rock, "level {level}: {at:?} the scan alone");
                assert_eq!(*full, rock, "level {level}: {at:?} the coarse path");
            }
        }
        let scan_rock = answers.iter().filter(|(_, a, _)| *a == rock).count();
        println!(
            "level {level}: {} clip chunks; the bound takes {taken}, the scan alone answers \
             rock for {scan_rock}",
            ats.len(),
        );
        assert!(taken > 0, "level {level}: the bound takes no clip chunk");
    }
    // The carve. Seed 1's chamber lies over the bound's depth, so seeds 1 to 64 are read: a
    // carve clip chunk deep enough for the bound by depth alone (the bound at the same depth
    // far from the carve in x and y takes it) must still not take it.
    let mut deep = [0usize; 3];
    let mut met = [0usize; 3];
    for seed in 1..=64 {
        let source = OutdoorSource::new(seed);
        let [a, b] = carve_bounds(&source);
        for level in 1..=3u8 {
            let s = 64i64 << level;
            let carve = ChunkExtent::new(
                a.map(|v| v.div_euclid(s) as i32),
                b.map(|v| (v.div_euclid(s) + 1) as i32),
            );
            for c in carve.coords() {
                let at = ClipCoord::new(level, c);
                assert!(
                    !source.rock_bound(at),
                    "seed {seed}, level {level}: {at:?} meets the carve's box and takes the bound"
                );
                let far = ClipCoord::new(level, [1 << 20, 1 << 20, c.0[2]]);
                met[usize::from(level - 1)] += 1;
                deep[usize::from(level - 1)] += usize::from(source.rock_bound(far));
            }
        }
    }
    println!(
        "seeds 1 to 64, levels 1 to 3: {met:?} clip chunks meet the carve's box, {deep:?} of \
         them deep enough for the bound by depth alone"
    );
    assert!(
        deep.iter().sum::<usize>() > 0,
        "no carve clip chunk lies deep enough for the bound: the carve's guard is not read"
    );
}

/// The full chunks' mips of `source` under `rule` over `extent`.
fn mips_of(
    source: &(impl WorldSource + Sync),
    full: &[ChunkCoord],
    rule: MipRule,
) -> HashMap<ChunkCoord, ChunkMips> {
    let built = par_map(full, |&c| {
        let mut chunk = Chunk::default();
        source.chunk(c, &mut chunk);
        ChunkMips::build_with(&chunk, rule)
    });
    full.iter().copied().zip(built).collect()
}

/// Bar 2 over one level-3 clip chunk of the forest at its default leaf fill (64 full chunks
/// on an edge), in the clip column `[cx, cy]` at the z holding the most whole trees (at least
/// 8): every cell that meets a tree's box equals the chunk-by-chunk downsample at levels 1 to
/// 3, under each of `rules` against that rule's downsample: under [`FarCanopy::Voxels`] the
/// downsample of the forest itself, under [`FarCanopy::Envelope`] that of the same forest at
/// fill 256 (every voxel of each canopy's sphere kept, through the prefabs). Every clip chunk
/// a tree's box meets is answered with cells. The reference mips are built only for the full
/// chunks a tree's box meets, the only ones holding a compared cell.
fn bar_2(cx: i32, cy: i32, rules: &[MipRule]) {
    let forest = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
    let solid = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, 256);
    let span = 512;
    let inside = |t: &Placement, cz: i32| {
        let [lo, hi] = t.bounds();
        let c = [cx, cy, cz];
        (0..3).all(|k| lo[k] >= c[k] * span && hi[k] < (c[k] + 1) * span)
    };
    let cz = (0..3)
        .max_by_key(|&cz| forest.placements().iter().filter(|t| inside(t, cz)).count())
        .unwrap();
    let whole = forest.placements().iter().filter(|t| inside(t, cz)).count();
    assert!(
        whole >= 8,
        "{whole} whole trees in level-3 clip chunk z {cz}"
    );
    let top = ClipCoord::new(3, [cx, cy, cz]);
    let full = top.full_chunks().coords();
    let fmin = top.full_chunks().min.0;
    // The trees whose boxes meet each full chunk.
    let trees: HashMap<ChunkCoord, Vec<[[i32; 3]; 2]>> = full
        .iter()
        .map(|&c| {
            let lo = c.min_voxel().0;
            let boxes = forest
                .placements()
                .iter()
                .map(Placement::bounds)
                .filter(|[a, b]| (0..3).all(|k| a[k] < lo[k] + 64 && lo[k] <= b[k]))
                .collect();
            (c, boxes)
        })
        .collect();
    // The reference mips are built for these alone: no other full chunk holds a compared cell.
    let treed: Vec<ChunkCoord> = full
        .iter()
        .copied()
        .filter(|c| !trees[c].is_empty())
        .collect();
    let mut compared = [0usize; 3];
    let mut leaf_cells = [[0usize; 3]; 2];
    for &rule in rules {
        for (a, canopy) in FarCanopy::ALL.into_iter().enumerate() {
            let source = forest
                .clone()
                .with_far_canopy(canopy)
                .with_far_trees(FarTrees::Exact);
            let want = match canopy {
                FarCanopy::Voxels => mips_of(&forest, &treed, rule),
                FarCanopy::Envelope => mips_of(&solid, &treed, rule),
            };
            for level in 1..=3u8 {
                let n = 1 << (3 - level);
                let ats: Vec<ClipCoord> = ChunkExtent::new(
                    [cx * n, cy * n, cz * n],
                    [(cx + 1) * n, (cy + 1) * n, (cz + 1) * n],
                )
                .coords()
                .into_iter()
                .map(|c| ClipCoord::new(level, c))
                .collect();
                let got = par_map(&ats, |&at| coarse(&source, at, rule));
                let ce = 1 << level;
                let per = 64 >> level;
                for (at, clip) in ats.iter().zip(&got) {
                    let ext = at.full_chunks();
                    for f in ext.coords() {
                        let boxes = &trees[&f];
                        if boxes.is_empty() {
                            continue;
                        }
                        assert!(
                            matches!(clip, ClipChunk::Cells(_)),
                            "{at:?} meets a tree's box and is one material"
                        );
                        let lo = f.min_voxel().0;
                        let sub = [0, 1, 2].map(|k| (f.0[k] - ext.min.0[k]) * per);
                        for i in 0..per * per * per {
                            let c = [i % per, i / per % per, i / (per * per)];
                            let v = [0, 1, 2].map(|k| lo[k] + c[k] * ce);
                            let meets = boxes
                                .iter()
                                .any(|[a, b]| (0..3).all(|k| a[k] < v[k] + ce && v[k] <= b[k]));
                            if !meets {
                                continue;
                            }
                            let g = clip.cell([0, 1, 2].map(|k| sub[k] + c[k]));
                            let w = want[&f].cell(usize::from(level), c);
                            assert_eq!(
                                g,
                                w,
                                "{rule:?} {canopy:?} level {level} cell {c:?} of full chunk \
                                 {f:?} ({:?} from the column's corner)",
                                [0, 1, 2].map(|k| f.0[k] - fmin[k])
                            );
                            if rule == MipRule::Half && a == 0 {
                                compared[usize::from(level) - 1] += 1;
                            }
                            if rule == MipRule::Half && LEAF_ROWS.contains(&g) {
                                leaf_cells[a][usize::from(level) - 1] += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "level-3 clip chunk {:?}: {whole} whole trees, {} trees meeting it; cells in tree boxes \
         at levels 1 to 3: {compared:?}; leaf cells under Half, envelope {:?}, voxels {:?}",
        top.chunk,
        forest
            .placements()
            .iter()
            .filter(|t| {
                let [a, b] = t.bounds();
                let lo = fmin.map(|v| v * 64);
                (0..3).all(|k| a[k] < lo[k] + span && lo[k] <= b[k])
            })
            .count(),
        leaf_cells[0],
        leaf_cells[1],
    );
    assert!(compared.iter().all(|&n| n > 0), "{compared:?}");
}

/// The default tree arm is [`FarTrees::Sampled`] (owner, 2026-11-27); bar 2 names
/// [`FarTrees::Exact`]. Under [`FarCanopy::Envelope`] and both rules, over the first 12
/// level-1 clip chunks of bar 2's gate column that a tree's box meets, a default
/// `ForestSource` answers exactly what [`FarTrees::Sampled`] answers, and
/// [`FarTrees::Exact`] answers its own cells: every cell meeting a tree's box equals the
/// downsample of the fill-256 forest's full chunk under the rule, and some such cell differs
/// from the default's.
#[test]
fn the_default_forest_answers_the_sampled_arm() {
    let forest = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
    let solid = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, 256);
    let sampled = forest.clone().with_far_trees(FarTrees::Sampled);
    let exact = forest.clone().with_far_trees(FarTrees::Exact);
    let boxes: Vec<[[i32; 3]; 2]> = forest.placements().iter().map(Placement::bounds).collect();
    let meets = |lo: [i32; 3], e: i32| {
        boxes
            .iter()
            .any(|[a, b]| (0..3).all(|k| a[k] < lo[k] + e && lo[k] <= b[k]))
    };
    // Level-1 clip chunks of the level-3 column [1, -3] (x [4, 8), y [-12, -8)), z over the
    // column's three level-3 chunks.
    let ats: Vec<ClipCoord> = ChunkExtent::new([4, -12, 0], [8, -8, 12])
        .coords()
        .into_iter()
        .map(|c| ClipCoord::new(1, c))
        .filter(|at| meets(at.min_voxel().map(|v| v as i32), at.span() as i32))
        .take(12)
        .collect();
    assert_eq!(ats.len(), 12, "{ats:?}");
    for rule in [MipRule::Half, MipRule::HalfVolume] {
        let differs = par_map(&ats, |&at| {
            let d = coarse(&forest, at, rule);
            assert_eq!(
                d,
                coarse(&sampled, at, rule),
                "{rule:?} {at:?}: the default"
            );
            let e = coarse(&exact, at, rule);
            let fulls = at.full_chunks().coords();
            let want = mips_of(&solid, &fulls, rule);
            let ext = at.full_chunks();
            let mut differs = 0usize;
            for f in fulls {
                let lo = f.min_voxel().0;
                let sub = [0, 1, 2].map(|k| (f.0[k] - ext.min.0[k]) * 32);
                for i in 0..32 * 32 * 32 {
                    let c = [i % 32, i / 32 % 32, i / 1024];
                    if !meets([0, 1, 2].map(|k| lo[k] + c[k] * 2), 2) {
                        continue;
                    }
                    let cell = [0, 1, 2].map(|k| sub[k] + c[k]);
                    assert_eq!(
                        e.cell(cell),
                        want[&f].cell(1, c),
                        "{rule:?} {at:?} cell {c:?} of {f:?}: the exact arm"
                    );
                    differs += usize::from(e.cell(cell) != d.cell(cell));
                }
            }
            differs
        });
        let differs: usize = differs.iter().sum();
        println!("{rule:?}: {differs} cells meeting a tree's box differ between the arms");
        assert!(
            differs > 0,
            "{rule:?}: the exact arm answers the default's cells"
        );
    }
}

/// Bar 2 (gate form): both rules' pairs over the level-3 clip chunk on the forest box's low-y
/// edge (voxels x `[512, 1024)`, y `[-1536, -1024)`, the box from -1216)
/// that holds the fewest trees it cuts among those with at least 8 whole.
#[test]
fn tree_cells_equal_the_downsample() {
    bar_2(1, -3, &[MipRule::Half, MipRule::HalfVolume]);
}

/// Bar 2 (wide form): both rules' pairs over the level-3 clip column at voxels `[512, 1024)`
/// in x and y, inside the forest's box and clear of the mouth.
#[test]
#[ignore = "soak"]
fn tree_cells_equal_the_downsample_wide() {
    bar_2(1, 1, &[MipRule::Half, MipRule::HalfVolume]);
}

/// Brief 2c's bar 2 over bar 2's gate clip column (level-3 `[1, -3]`, at the z holding the most
/// whole trees, as [`bar_2`] picks it), at levels 1 to 3 under [`FarTrees::Sampled`] and the
/// envelope: every cell whose test voxel (`lo + e / 2 - 1` on each axis) is `bark` or a leaf
/// row in the envelope forest's full detail holds that material, and every other cell equals
/// the hills' coarse cell. The envelope forest's full detail is the forest at fill 256 read
/// voxel by voxel ([`ForestSource::material`], through the prefabs, not the arm's own
/// envelope test). Every clip chunk a tree's box meets is answered with cells, the
/// `HalfVolume` answer equals the `Half` one (the arm reads no rule), and at every level some
/// cells take `bark`, some a leaf row, and some cells meeting a tree's box keep the hills'.
#[test]
fn sampled_tree_cells_are_the_point_sample() {
    let (cx, cy) = (1, -3);
    let forest = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
    assert_eq!(
        forest.far_trees(),
        FarTrees::Sampled,
        "the default arm is the sampled one"
    );
    assert_eq!(forest.far_canopy(), FarCanopy::Envelope);
    let solid = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, 256);
    let sampled = forest.clone().with_far_trees(FarTrees::Sampled);
    let hills = forest.base();
    let span = 512;
    let inside = |t: &Placement, cz: i32| {
        let [lo, hi] = t.bounds();
        let c = [cx, cy, cz];
        (0..3).all(|k| lo[k] >= c[k] * span && hi[k] < (c[k] + 1) * span)
    };
    let cz = (0..3)
        .max_by_key(|&cz| forest.placements().iter().filter(|t| inside(t, cz)).count())
        .unwrap();
    let boxes: Vec<[[i32; 3]; 2]> = forest.placements().iter().map(Placement::bounds).collect();
    let meets = |bs: &[[[i32; 3]; 2]], lo: [i32; 3], e: i32| {
        bs.iter()
            .any(|[a, b]| (0..3).all(|k| a[k] < lo[k] + e && lo[k] <= b[k]))
    };
    // Per level: cells taking bark, taking a leaf row, meeting a tree's box and keeping the
    // hills' cell, and differing from the hills' cell.
    let mut bark = [0usize; 3];
    let mut leaf = [0usize; 3];
    let mut kept = [0usize; 3];
    let mut changed = [0usize; 3];
    for level in 1..=3u8 {
        let n = 1 << (3 - level);
        let ats: Vec<ClipCoord> = ChunkExtent::new(
            [cx * n, cy * n, cz * n],
            [(cx + 1) * n, (cy + 1) * n, (cz + 1) * n],
        )
        .coords()
        .into_iter()
        .map(|c| ClipCoord::new(level, c))
        .collect();
        let ce = 1 << level;
        let counts = par_map(&ats, |&at| {
            let got = coarse(&sampled, at, MipRule::Half);
            assert_eq!(
                got,
                coarse(&sampled, at, MipRule::HalfVolume),
                "{at:?}: the sampled arm reads the rule"
            );
            let want = coarse(hills, at, MipRule::Half);
            let lo = at.min_voxel().map(|v| v as i32);
            // The boxes meeting this clip chunk: only inside one is the envelope forest's
            // voxel not the hills'.
            let near: Vec<[[i32; 3]; 2]> = boxes
                .iter()
                .copied()
                .filter(|b| meets(std::slice::from_ref(b), lo, at.span() as i32))
                .collect();
            assert!(
                near.is_empty() || matches!(got, ClipChunk::Cells(_)),
                "{at:?} meets a tree's box and is one material"
            );
            let mut c = [0usize; 4];
            for i in 0..64 * 64 * 64 {
                let cell = [i % 64, i / 64 % 64, i / (64 * 64)];
                let v = [0, 1, 2].map(|k| lo[k] + cell[k] * ce);
                let test = v.map(|x| x + ce / 2 - 1);
                let g = got.cell(cell);
                let h = want.cell(cell);
                let in_box = meets(&near, v, ce);
                let m = if in_box { solid.material(test) } else { AIR };
                if m == BARK || LEAF_ROWS.contains(&m) {
                    assert_eq!(
                        g, m,
                        "level {level} cell at {v:?}: the envelope holds {m} at its test voxel"
                    );
                    c[usize::from(m != BARK)] += 1;
                } else {
                    assert_eq!(
                        g, h,
                        "level {level} cell at {v:?}: not the hills' cell, the envelope holds \
                         {m} at its test voxel"
                    );
                    c[2] += usize::from(in_box);
                }
                c[3] += usize::from(g != h);
            }
            c
        });
        let k = usize::from(level - 1);
        for c in counts {
            bark[k] += c[0];
            leaf[k] += c[1];
            kept[k] += c[2];
            changed[k] += c[3];
        }
    }
    println!(
        "level-3 clip chunk [{cx}, {cy}, {cz}], levels 1 to 3: bark cells {bark:?}, leaf cells \
         {leaf:?}, cells meeting a tree's box keeping the hills' {kept:?}, cells not the hills' \
         {changed:?}"
    );
    for k in 0..3 {
        assert!(
            bark[k] > 0 && leaf[k] > 0 && kept[k] > 0 && changed[k] > 0,
            "level {}: a clause not read: bark {}, leaf {}, kept {}, changed {}",
            k + 1,
            bark[k],
            leaf[k],
            kept[k],
            changed[k]
        );
    }
}
