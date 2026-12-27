//! The outdoor and forest sources' far-field coarse path (ADR-0028) against the exact
//! downsample of their full-detail generation (each full chunk's mips in place, as
//! `svet_world::lod::downsample_clip` writes them): the hills' centre-sampled cells sit on the
//! downsample's surface outside the sealed caverns, every coarse cell is the point sample of the
//! full detail at its test voxel, each column's top cell is grass, the tunnel and the chamber
//! are carved, the analytic rock bound changes no answer, and the planted trees' far copies
//! (ADR-0091) sit within a cell of the downsample, which they leave as it is outside their boxes.

use std::collections::HashMap;

use flythrough::outdoor::{CAVE_DEPTH, CHAMBER_RADIUS, GRASS, OutdoorSource, TUNNEL_RADIUS};
use flythrough::trees::{CANOPY_RULE, FAR_RULE, ForestSource, TreeDensity, grown};
use svet_world::{
    AIR, ChunkCoord, ChunkExtent, MaterialId, WorldSource, layout::Chunk, lod::ChunkMips,
    lod::ClipChunk, lod::ClipCoord, lod::ClipFill, lod::MipRule, lod::write_mips, plant::Item,
    plant::Plant, plant::PlantedSource, plant::Planting,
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
    /// `svet_world::lod::downsample_clip` writes them.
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

/// The hills with an exact coarse path: [`svet_world::lod::downsample_clip`] of their full chunks
/// (built on [`threads`]), so a planted source over it is read against the downsample alone.
#[derive(Clone, Copy)]
struct Exact<'a>(&'a OutdoorSource);

impl WorldSource for Exact<'_> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.0.chunk(coord, out);
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        self.0.column(xy, z, out);
    }

    fn direct_column(&self) -> bool {
        self.0.direct_column()
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        *out = downsample(self.0, at, rule);
        ClipFill::Cells
    }
}

/// The downsample of `source`'s full chunks under clip chunk `at`.
fn downsample(source: &(impl WorldSource + Sync), at: ClipCoord, rule: MipRule) -> Chunk {
    let full = at.full_chunks().coords();
    let mips = mips_of(source, &full, rule);
    let mut out = Chunk::default();
    for c in full {
        write_mips(&mut out, at, c, &mips[&c]);
    }
    out
}

/// Every material a plant of `forest` writes: its items' prefabs' and drapes'.
fn plant_materials(forest: &ForestSource) -> Vec<MaterialId> {
    let mut ms = Vec::new();
    for item in forest.planted().planting().items() {
        let s = item.prefab.size().map(|v| v as i32);
        for z in 0..s[2] {
            for y in 0..s[1] {
                for x in 0..s[0] {
                    ms.extend(item.prefab.get([x, y, z]));
                }
            }
        }
        ms.extend(item.drape.as_ref().map(|d| d.material));
        ms.sort_unstable();
        ms.dedup();
    }
    ms.retain(|&m| m != AIR);
    ms
}

/// `inner`'s plants with each item's far copies built here from its own prefab, in its own
/// frame: under [`CANOPY_RULE`] (porous) for trees, bushes, tussocks, ferns and logs, and
/// under [`FAR_RULE`] (`MipRule::Half`) for cushions, boulders and fungi.
#[derive(Clone)]
struct Rebuilt<P> {
    inner: P,
    items: Vec<Item>,
}

impl<P: Planting> Rebuilt<P> {
    fn new(inner: P, seed: u64) -> Self {
        let mut half_ids: Vec<u64> = (0..grown::UNDERGROWTH_COUNT)
            .filter(|&slot| grown::undergrowth_uses_half_rule(slot))
            .map(|slot| grown::grow_undergrowth_slot(seed, slot).prefab.id())
            .collect();
        for v in 0..grown::GIANT_MUSHROOM_VARIANTS {
            half_ids.push(grown::grow_giant_mushroom(seed, v).prefab.id());
        }
        for v in 0..grown::TALL_MUSHROOM_VARIANTS {
            half_ids.push(grown::grow_tall_mushroom(seed, v).prefab.id());
        }
        let items = inner
            .items()
            .iter()
            .map(|i| {
                let rule = if half_ids.contains(&i.prefab.id()) {
                    FAR_RULE
                } else {
                    CANOPY_RULE
                };
                i.clone().with_far(rule)
            })
            .collect();
        Self { inner, items }
    }
}

impl<P: Planting> Planting for Rebuilt<P> {
    fn items(&self) -> &[Item] {
        &self.items
    }

    fn plants_near(&self, xy_min: [i32; 2], xy_max: [i32; 2], out: &mut Vec<Plant>) {
        self.inner.plants_near(xy_min, xy_max, out);
    }

    fn is_ground(&self, m: MaterialId) -> bool {
        self.inner.is_ground(m)
    }
}

/// Phase 5's bar over clip chunk `at` of `forest`, read in the copies' own frame (Plan 0142
/// Phase 5, done-when 9): every cell outside the plants' boxes grown by one cell equals the
/// downsample of the full detail under `Half`, and every cell of the coarse path equals the
/// coarse path of the same plants whose far copies are built here from each item's own prefab
/// ([`Rebuilt`]). A porous hole is hashed in the prefab's frame for a copy and in the world's
/// for a downsample, so the plants are not read against the world's downsample; the porous
/// rule's share is `svet-world`'s mip vectors' claim. A plant's box is its turned prefab's,
/// grown in x and y to its drape's reach and down by 64 voxels (the fill under a resting
/// item). Returns the plant cells of the rebuilt path (a material [`plant_materials`] names)
/// and the cells where the two paths differ.
fn far_copies_hold(forest: &ForestSource, at: ClipCoord) -> (usize, usize) {
    let hills = forest.base();
    let planting = forest.planted().planting();
    let got = coarse(
        &PlantedSource::new(Exact(hills), planting.clone()),
        at,
        MipRule::Half,
    );
    let rebuilt = Rebuilt::new(planting.clone(), hills.seed);
    let want = coarse(
        &PlantedSource::new(Exact(hills), rebuilt),
        at,
        MipRule::Half,
    );
    let down = ClipChunk::Cells(Box::new(downsample(forest, at, MipRule::Half)));
    let plant = plant_materials(forest);
    let e = at.cell_edge();
    let lo = at.min_voxel().map(|v| v as i32);
    let span = at.span() as i32;
    let items = planting.items();
    let boxes: Vec<[[i32; 3]; 2]> = forest
        .planted()
        .plants(
            [lo[0] - 64, lo[1] - 64],
            [lo[0] + span + 64, lo[1] + span + 64],
        )
        .iter()
        .map(|p| {
            let (_, mut blo, mut bhi) = forest.planted().placed(p);
            if let Some(d) = &items[p.item as usize].drape {
                let r = d.reach();
                for k in 0..2 {
                    blo[k] = blo[k].min(p.at.0[k] - r);
                    bhi[k] = bhi[k].max(p.at.0[k] + r);
                }
            }
            blo[2] -= 64;
            let cell = |v: i32| v.div_euclid(e);
            [blo.map(|v| cell(v) - 1), bhi.map(|v| cell(v) + 1)]
        })
        .collect();
    let base = at.chunk.0.map(|v| v * 64);
    let (mut outside, mut checked, mut off) = (0usize, 0usize, Vec::new());
    for z in 0..64 {
        for y in 0..64 {
            for x in 0..64 {
                let l = [x, y, z];
                let w = [0, 1, 2].map(|k| base[k] + l[k]);
                let (g, d) = (got.cell(l), want.cell(l));
                let inside = boxes
                    .iter()
                    .any(|[a, b]| (0..3).all(|k| a[k] <= w[k] && w[k] <= b[k]));
                if !inside {
                    outside += 1;
                    assert_eq!(
                        g,
                        down.cell(l),
                        "{at:?} cell {w:?}: outside every plant's box"
                    );
                }
                checked += usize::from(plant.contains(&d));
                if g != d {
                    off.push((w, d, g));
                }
            }
        }
    }
    println!(
        "{at:?}: {outside} cells outside the boxes equal the downsample; {checked} plant cells \
         of the copies' own path, {} cells off it",
        off.len()
    );
    if !off.is_empty() {
        println!(
            "{at:?}: cells off the copies' own path (cell, rebuilt, coarse): {:?}",
            &off[..off.len().min(12)]
        );
    }
    (checked, off.len())
}

/// The level-1 clip chunks of [`far_copies_hold`]'s read: 2 x 2 in the gate column of bar 2's
/// old form (voxels x `[640, 896)`, y `[-1152, -896)`), in z the surface's and the one over it;
/// and the level-3 clip chunk over them, at the surface's z.
fn far_bar_clips(hills: &OutdoorSource) -> Vec<ClipCoord> {
    let z1 = hills.height(768, -1024).div_euclid(128);
    let z3 = hills.height(768, -1024).div_euclid(512);
    let mut ats = Vec::new();
    for z in [z1, z1 + 1] {
        for y in [-9, -8] {
            for x in [5, 6] {
                ats.push(ClipCoord::new(1, [x, y, z]));
            }
        }
    }
    ats.push(ClipCoord::new(3, [1, -3, z3]));
    ats
}

/// Plan 0116 Phase 5 bar 1, read in the copies' own frame (Plan 0142 Phase 5, done-when 9):
/// the hills with grown trees, over [`far_bar_clips`]: every cell outside the plants' boxes
/// grown by a cell is the downsample's, and every cell of the coarse path is the rebuilt
/// copies' ([`far_copies_hold`]), with no cell off at either level. The count per level is
/// printed.
///
/// The 80-species 4-turn 3-level downsample sweep exceeds the 60 s CI gate budget (~115 s on
/// 4-core runners), so it runs in the soak tier (`docs/nfr.md` section 7).
#[test]
#[ignore = "soak"]
fn far_copies_match_the_downsample() {
    let hills = OutdoorSource::new(1);
    let grown = ForestSource::grown(hills, TreeDensity::Forest, threads(), Vec::new());
    let mut per_level = [(0usize, 0usize); 4];
    for at in far_bar_clips(&hills) {
        let (checked, far) = far_copies_hold(&grown, at);
        let l = &mut per_level[at.level as usize];
        l.0 += checked;
        l.1 += far;
    }
    for level in [1, 3] {
        let (checked, off) = per_level[level];
        println!("level {level}: {off} cells off the copies' own path, {checked} plant cells");
        assert!(
            checked > 500,
            "level {level}: {checked} plant cells checked"
        );
        assert_eq!(off, 0, "level {level}: cells off the copies' own path");
    }
}

/// The same bar under `--woods sizes` over a block holding the giant nearest the forest spawn
/// (anchored at `[-5, 1059]`, its base at 562): the 2 x 2 level-1 clip chunks about its trunk
/// at the base's z and the one over it, and the level-3 clip chunk holding its base.
#[test]
#[ignore = "soak"]
fn giant_far_copies_match_the_downsample() {
    use flythrough::trees::Woods;
    let hills = OutdoorSource::new(1);
    let sizes = ForestSource::woods(
        hills,
        TreeDensity::Forest,
        Woods::Sizes,
        threads(),
        Vec::new(),
    );
    let g: [i32; 3] = [-5, 1059, 562];
    let c1 = g.map(|v| v.div_euclid(128));
    let mut ats = Vec::new();
    for z in [c1[2], c1[2] + 1] {
        for y in [c1[1] - 1, c1[1]] {
            for x in [c1[0] - 1, c1[0]] {
                ats.push(ClipCoord::new(1, [x, y, z]));
            }
        }
    }
    ats.push(ClipCoord::new(3, g.map(|v| v.div_euclid(512))));
    let mut per_level = [(0usize, 0usize); 4];
    for at in ats {
        let (checked, far) = far_copies_hold(&sizes, at);
        let l = &mut per_level[at.level as usize];
        l.0 += checked;
        l.1 += far;
    }
    for level in [1, 3] {
        let (checked, off) = per_level[level];
        println!("level {level}: {off} cells off the copies' own path, {checked} plant cells");
        assert!(
            checked > 500,
            "level {level}: {checked} plant cells checked"
        );
        assert_eq!(off, 0, "level {level}: cells off the copies' own path");
    }
}

/// Plan 0160 Phase 2: `ClearedSource::{coarse_chunk, coarse_halo}` clears its banked air box
/// and writes its stone `fill` box across clip levels `1..=3` without calling `base.chunk`.
#[test]
fn cleared_source_coarse_clears_banked_air_and_writes_stone_fill() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use svet_world::{UniformSource, VoxelCoord, decorate::Halo};

    struct CountedUniform {
        mat: MaterialId,
        chunk_calls: AtomicUsize,
    }
    impl WorldSource for CountedUniform {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            self.chunk_calls.fetch_add(1, Ordering::Relaxed);
            UniformSource(self.mat).chunk(coord, out);
        }
        fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
            UniformSource(self.mat).coarse_chunk(at, rule, out)
        }
        fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
            UniformSource(self.mat).coarse_halo(at, rule, out)
        }
    }

    let rock = 3;
    let stone = 7;
    let src = flythrough::structures::ClearedSource {
        base: CountedUniform {
            mat: rock,
            chunk_calls: AtomicUsize::new(0),
        },
        lo: [100, 100, 200],
        hi: [500, 500, 400],
        fill: Some(([180, 180, 100], [420, 420, 199], stone)),
        bank: 100,
    };

    for level in 1..=3u8 {
        src.base.chunk_calls.store(0, Ordering::Relaxed);
        let e = 1i32 << level;
        let mut cache: HashMap<ClipCoord, ClipChunk> = HashMap::new();
        let mut sample = |w: [i32; 3]| -> MaterialId {
            let g = w.map(|v| v.div_euclid(e));
            let at = ClipCoord::new(level, g.map(|v| v.div_euclid(64)));
            let local = g.map(|v| v.rem_euclid(64));
            let clip = cache
                .entry(at)
                .or_insert_with(|| coarse(&src, at, MipRule::Half));
            clip.cell(local)
        };
        // Interior of clear box -> AIR.
        assert_eq!(sample([300, 300, 260]), AIR, "level {level}: clear");
        assert_eq!(sample([300, 300, 360]), AIR, "level {level}: clear");
        // Banked slope near x = 100 (`d = 12`, slope needs `h >= 100 - 12 = 88`):
        // below slope (`h = 20`) stays rock; above slope (`h = 96`) is cleared to AIR.
        assert_eq!(
            sample([112, 300, 220]),
            rock,
            "level {level}: below bank stays rock"
        );
        assert_eq!(
            sample([112, 300, 296]),
            AIR,
            "level {level}: above bank cleared"
        );
        // Stone fill box below clear box -> stone.
        assert_eq!(sample([300, 300, 150]), stone, "level {level}: fill");
        // Outside both boxes -> rock.
        assert_eq!(sample([20, 20, 260]), rock, "level {level}: outside");

        // `coarse_halo` matches `coarse_chunk` over a window crossing rock, stone fill and cleared air.
        let cmin = [176 / e - 2, 280 / e, 180 / e];
        let mut halo = Halo::with_box(VoxelCoord(cmin), [16, 8, 32]);
        let at = ClipCoord::new(level, cmin.map(|v| v.div_euclid(64)));
        let fill = src.coarse_halo(at, MipRule::Half, &mut halo);
        assert_eq!(fill, ClipFill::Cells, "level {level}: coarse_halo fill");
        for dz in 0..32 {
            for dy in 0..8 {
                for dx in 0..16 {
                    let g = [cmin[0] + dx, cmin[1] + dy, cmin[2] + dz];
                    let w = g.map(|v| v * e + e / 2);
                    assert_eq!(
                        halo.get(VoxelCoord(g)),
                        sample(w),
                        "level {level}: coarse_halo mismatch at cell {g:?}"
                    );
                }
            }
        }
        assert_eq!(
            src.base.chunk_calls.load(Ordering::Relaxed),
            0,
            "level {level}: ClearedSource coarse path calls base.chunk 0 times"
        );
    }
}

/// Plan 0160 Phase 2: `StampedSource::coarse_chunk` over the 66-placement castle fortress
/// calls `base.chunk` 0 times across clip levels 1..=3, preserves curtain wall, church roof
/// and lantern battlements with zero sky holes, and clears/fills the site cleanly.
#[test]
fn stamped_fortress_coarse_chunk_zero_base_chunks_and_intact_battlements() {
    use flythrough::castle;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use svet_world::decorate::Halo;

    struct CountedOutdoor {
        inner: OutdoorSource,
        chunk_calls: AtomicUsize,
    }
    impl WorldSource for CountedOutdoor {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            self.chunk_calls.fetch_add(1, Ordering::Relaxed);
            self.inner.chunk(coord, out);
        }
        fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
            self.inner.coarse_chunk(at, rule, out)
        }
        fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
            self.inner.coarse_halo(at, rule, out)
        }
    }

    let hills = OutdoorSource::new(1);
    let hill_site = castle::Site::hills(|x, y| hills.height(x, y));
    let site = castle::Site {
        fortress: castle::Fortress::Hall,
        ..hill_site
    };
    let table = flythrough::outdoor_castle_materials();
    let stone = castle::stone_row(&table).expect("castle stone row");
    let file = castle::castle_vox_on(threads());
    let (above, dungeon) = (
        castle::above_map_from(stone),
        castle::dungeon_map_on(&site, stone),
    );
    let raw = file.placements();
    let placements: Vec<_> = par_map(&raw, |p| {
        let m = &file.models[p.model];
        let corner = p.min_corner(p.rot.apply_size(m.size)).0;
        let map = if corner[2] < 0 { &dungeon } else { &above };
        let prefab = map.to_prefab(m).expect("every castle index mapped");
        (
            std::sync::Arc::new(prefab),
            svet_world::VoxelCoord(site.world(corner)),
            p.rot,
        )
    });
    drop(file);
    assert_eq!(
        placements.len(),
        66,
        "hall fortress placement count changed"
    );

    let source = flythrough::castle_stamped(
        CountedOutdoor {
            inner: hills,
            chunk_calls: AtomicUsize::new(0),
        },
        &site,
        stone,
        placements,
    );

    // Cache generated clip chunks per level so repeated cell lookups stay fast.
    for level in 1..=3u8 {
        source.base().base.chunk_calls.store(0, Ordering::Relaxed);
        let e = 1i32 << level;
        let mut cache: HashMap<ClipCoord, ClipChunk> = HashMap::new();
        let mut cell_at = |w: [i32; 3]| -> MaterialId {
            let g = w.map(|v| v.div_euclid(e));
            let at = ClipCoord::new(level, g.map(|v| v.div_euclid(64)));
            let local = g.map(|v| v.rem_euclid(64));
            let clip = cache
                .entry(at)
                .or_insert_with(|| coarse(&source, at, MipRule::Half));
            clip.cell(local)
        };

        // 1. Curtain wall along the west wall (u = 66, south of the gate) stays solid.
        let wall_u = 66;
        for dv in (100..220).step_by(e as usize) {
            let w = site.world([wall_u, dv, 60]);
            assert_ne!(
                cell_at(w),
                AIR,
                "level {level}: curtain wall hole at local ({wall_u}, {dv}, 60)"
            );
        }

        // 2. Church nave roof ridge along NAVE_LO[0]..NAVE_HI[0] at v = NAVE_CENTER[1] stays
        //    solid (zero sky holes above the nave vault).
        let ridge_v = castle::NAVE_CENTER[1];
        for u in (castle::NAVE_LO[0]..castle::NAVE_HI[0]).step_by(e as usize) {
            let has_roof = (180..360)
                .step_by(e as usize)
                .any(|z| cell_at(site.world([u, ridge_v, z])) != AIR);
            assert!(
                has_roof,
                "level {level}: church roof sky hole at local ({u}, {ridge_v})"
            );
        }

        // 3. Crossing lantern tower battlements (above w = 380) remain solid at every clip level.
        let mut lantern_solid = 0usize;
        for u in (330..370).step_by(e as usize) {
            for v in (280..320).step_by(e as usize) {
                for w in (380..445).step_by(e as usize) {
                    if cell_at(site.world([u, v, w])) != AIR {
                        lantern_solid += 1;
                    }
                }
            }
        }
        assert!(
            lantern_solid > 0,
            "level {level}: crossing lantern battlements vanished above w = 380"
        );

        assert_eq!(
            source.base().base.chunk_calls.load(Ordering::Relaxed),
            0,
            "level {level}: 66-placement fortress coarse_chunk must call base.chunk 0 times"
        );
    }
}

/// Plan 0183 Phase 3: `atoll::planted(AtollSource::standalone(1))` coarse clip levels `1..=3`
/// evaluate bathymetry and planted palm/coral `FarCopy` mips directly (`0` `chunk` calls), keep
/// the `+z` ocean/lagoon `water` surface on coarse cell `cz = 0` (`SEA_LEVEL_Z = 0`), and
/// preserve non-empty coconut palm crown mips over Motu 0 across levels `1..=3`.
#[test]
fn atoll_planted_far_field_waterline_and_palm_mips() {
    let base = atoll::AtollSource::standalone(1);
    let rows = base.rows;
    let motu_xy = base.atoll.unwarped_xy([
        (base.atoll.motus[0].a[0] + base.atoll.motus[0].b[0]) / 2,
        (base.atoll.motus[0].a[1] + base.atoll.motus[0].b[1]) / 2,
    ]);
    let world = atoll::planted(base);
    atoll::AtollSource::reset_chunk_calls();

    for level in 1..=3u8 {
        let e = 1i32 << level;
        let span = 64 * e;

        // 1. Pelagic 1 km horizon clip chunk at `cz = 0` holds `water` on local `z = 0` and `AIR`
        //    on local `z = 1..64`.
        let pelagic_at = ClipCoord::new(level, [(9_600i32).div_euclid(span), 0, 0]);
        let pelagic_clip = coarse(&world, pelagic_at, MipRule::Half);
        assert_eq!(
            pelagic_clip.cell([8, 8, 0]),
            rows.water,
            "level {level}: pelagic waterline cell cz=0 must hold water"
        );
        assert_eq!(
            pelagic_clip.cell([8, 8, 1]),
            AIR,
            "level {level}: cell cz=1 above SEA_LEVEL_Z must hold AIR"
        );

        // 2. Motu 0's clip column preserves coconut palm trunk/frond `FarCopy` cells across levels 1..=3.
        let mc = [motu_xy[0].div_euclid(span), motu_xy[1].div_euclid(span)];
        let mut palm_cells = 0usize;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for cz in 0..=1 {
                    let clip = coarse(
                        &world,
                        ClipCoord::new(level, [mc[0] + dx, mc[1] + dy, cz]),
                        MipRule::Half,
                    );
                    if let ClipChunk::Cells(ch) = clip {
                        for slot in 0..svet_world::layout::CHUNK_BRICKS {
                            let b = ch.brick(slot);
                            for idx in 0..svet_world::layout::BRICK_VOXELS {
                                let m = b.get(idx);
                                if m == rows.palm_bark
                                    || m == rows.frond_sun
                                    || m == rows.frond_shade
                                {
                                    palm_cells += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(
            palm_cells > 0,
            "level {level}: Motu 0 clip chunks must retain palm crown FarCopy cells"
        );
    }

    assert_eq!(
        atoll::AtollSource::chunk_calls(),
        0,
        "PlantedAtoll coarse_chunk across levels 1..=3 must call AtollSource::chunk 0 times"
    );
}

/// Plan 0166 Phase 1: `MountainForest` (Plan 0188 whorled conifers planted over
/// `terrain::MountainSource`) preserves far-field conifer canopy height continuity across clip
/// levels `1..=3`, matches bare terrain occupancy outside the timberline, and returns uniform
/// air/bedrock early-outs above peaks and below bedrock.
#[test]
fn mountain_forest_coarse_matches_full_and_keeps_conifer_canopy() {
    let (_, mats) = flythrough::mountain_materials();
    let base = terrain::MountainSource::new(1, mats);
    let forest = flythrough::MountainForest::new(base.clone(), TreeDensity::Forest);

    // 1. Air and deep-rock uniform early-outs at every clip level.
    for level in 1..=3u8 {
        let span = 64i32 << level;
        let sky = ClipCoord::new(level, [0, 0, 16_000 / span]);
        let deep = ClipCoord::new(level, [0, 0, -2]);
        assert_eq!(
            forest.coarse_chunk(sky, MipRule::Half, &mut Chunk::default()),
            ClipFill::Uniform(AIR),
            "level {level}: sky clip chunk must be uniform air"
        );
        assert_eq!(
            forest.coarse_chunk(deep, MipRule::Half, &mut Chunk::default()),
            ClipFill::Uniform(mats.bedrock),
            "level {level}: deep clip chunk must be uniform bedrock"
        );
    }

    // 2. Forested lower valley apron (x ~ 1800, y ~ 2000) carries grown conifer leaf/bark
    //    voxels in both full chunks and clip levels 1..=3 with matching canopy top heights.
    assert!(base.direct_column());
    let (apron_x, apron_y) = (base.valley_x(2_000) + 1_800, 2_000);
    let apron_z = base.height(apron_x, apron_y);
    let is_tree = |m: MaterialId| {
        flythrough::outdoor::is_leaf(m)
            || m == flythrough::outdoor::BARK
            || m == flythrough::outdoor::BARK_DARK
            || m == flythrough::outdoor::BARK_GRAY
            || m == flythrough::outdoor::BARK_RED
    };
    let mut full_tree_voxels = 0usize;
    let mut full_max_tree_z = i32::MIN;
    let c0 = [
        apron_x.div_euclid(64),
        apron_y.div_euclid(64),
        apron_z.div_euclid(64),
    ];
    for dz in 0..=3 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let cc = ChunkCoord([c0[0] + dx, c0[1] + dy, c0[2] + dz]);
                let lo = cc.min_voxel().0;
                let mut ch = Chunk::default();
                forest.chunk(cc, &mut ch);
                for (slot, b) in ch.bricks().iter().enumerate() {
                    let bc = svet_world::layout::brick_of_slot(slot);
                    for i in 0..512usize {
                        if is_tree(b.get(i)) {
                            full_tree_voxels += 1;
                            let wz = lo[2] + bc[2] * 8 + (i / 64) as i32;
                            full_max_tree_z = full_max_tree_z.max(wz);
                        }
                    }
                }
            }
        }
    }
    assert!(
        full_tree_voxels > 500 && full_max_tree_z > apron_z + 20,
        "expected grown whorled conifers on lower valley apron ({apron_x}, {apron_y}, z={apron_z}), \
         got {full_tree_voxels} voxels, max_z={full_max_tree_z}"
    );

    for level in 1..=3u8 {
        let e = 1i32 << level;
        let span = 64i32 * e;
        let cc = [
            apron_x.div_euclid(span),
            apron_y.div_euclid(span),
            apron_z.div_euclid(span),
        ];
        let mut far_tree_cells = 0usize;
        let mut far_max_tree_z = i32::MIN;
        for dz in 0..=1 {
            let at = ClipCoord::new(level, [cc[0], cc[1], cc[2] + dz]);
            let lo = at.min_voxel().map(|v| v as i32);
            let mut ch = Chunk::default();
            if forest.coarse_chunk(at, MipRule::Half, &mut ch) == ClipFill::Cells {
                for (slot, b) in ch.bricks().iter().enumerate() {
                    let bc = svet_world::layout::brick_of_slot(slot);
                    for i in 0..512usize {
                        if is_tree(b.get(i)) {
                            far_tree_cells += 1;
                            let wz = lo[2] + (bc[2] * 8 + (i / 64) as i32) * e;
                            far_max_tree_z = far_max_tree_z.max(wz);
                        }
                    }
                }
            }
        }
        println!(
            "mountain forest level {level}: {far_tree_cells} far conifer cells, max_z={far_max_tree_z} (full={full_max_tree_z})"
        );
        assert!(
            far_tree_cells > 0 && far_max_tree_z > apron_z + 16,
            "level {level}: far-field clip map must carry conifer canopy above terrain over forested valley apron"
        );
    }

    // 3. Above-timberline high alpine ridge chunks match bare `MountainSource` bit-for-bit in
    //    both full chunks and clip levels 1..=3 (zero stray trees above timberline).
    let (alpine_x, alpine_y) = (-4_600, 2_400);
    let alpine_z = base.height(alpine_x, alpine_y);
    assert!(
        alpine_z > terrain::MOUNTAIN_TIMBERLINE_MAX_Z + 400,
        "alpine probe z={alpine_z} must lie well above timberline"
    );
    let alpine_cc = ChunkCoord([
        alpine_x.div_euclid(64),
        alpine_y.div_euclid(64),
        alpine_z.div_euclid(64),
    ]);
    let (mut bare_full, mut forest_full) = (Chunk::default(), Chunk::default());
    base.chunk(alpine_cc, &mut bare_full);
    forest.chunk(alpine_cc, &mut forest_full);
    assert_eq!(
        bare_full.bricks(),
        forest_full.bricks(),
        "above-timberline full chunk must match bare MountainSource identically"
    );
    for level in 1..=3u8 {
        let span = 64i32 << level;
        let at = ClipCoord::new(
            level,
            [
                alpine_x.div_euclid(span),
                alpine_y.div_euclid(span),
                alpine_z.div_euclid(span),
            ],
        );
        let (mut bare_clip, mut forest_clip) = (Chunk::default(), Chunk::default());
        let bf = base.coarse_chunk(at, MipRule::Half, &mut bare_clip);
        let ff = forest.coarse_chunk(at, MipRule::Half, &mut forest_clip);
        assert_eq!(ff, bf, "level {level}: above-timberline ClipFill mismatch");
        if bf == ClipFill::Cells {
            assert_eq!(
                forest_clip.bricks(),
                bare_clip.bricks(),
                "level {level}: above-timberline coarse_chunk must match bare MountainSource"
            );
        }
    }
}
