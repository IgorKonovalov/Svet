//! The ruins' far-field coarse path (ADR-0028) against the exact `Half` downsample of their
//! full-detail generation (each full chunk's mips in place, as `svet_world::lod::downsample_clip`
//! writes them), over a box that holds the first lake, its cliffs and two ruins: the
//! centre-sampled cells sit on the downsample's surface, every coarse cell is the point sample
//! of the full detail at its test voxel, and the direct coarse halo is the coarse path's.

use std::collections::HashMap;

use ruins::canyon::{CanyonShape, RISER, Z_HIGH, Z_LOW, region_of};
use ruins::{MAX_HEIGHT, RuinsSource, Site};
use svet_world::{
    AIR, BRICK_EDGE, ChunkCoord, ChunkExtent, MaterialId, WorldSource, decorate::Halo,
    layout::Chunk, layout::brick_slot, layout::index_in_brick, lod::ChunkMips, lod::ClipChunk,
    lod::ClipCoord, lod::ClipFill, lod::MipRule,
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

fn coarse(source: &impl WorldSource, at: ClipCoord) -> ClipChunk {
    let mut out = Chunk::default();
    match source.coarse_chunk(at, MipRule::Half, &mut out) {
        ClipFill::Uniform(m) => ClipChunk::Uniform(m),
        ClipFill::Cells => ClipChunk::Cells(Box::new(out)),
        ClipFill::Unsupported => panic!("{at:?}: no coarse path"),
    }
}

/// The voxel at `p` of the generated chunks.
fn voxel(chunks: &HashMap<ChunkCoord, Chunk>, p: [i32; 3]) -> MaterialId {
    let c = ChunkCoord(p.map(|v| v.div_euclid(64)));
    let l = p.map(|v| v.rem_euclid(64));
    chunks[&c]
        .brick(brick_slot(l.map(|v| v / BRICK_EDGE)))
        .get(index_in_brick(l.map(|v| v % BRICK_EDGE)))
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

    /// The downsample: each full chunk's level-`level` mips in place.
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
        // Signed, so a box under z = 0 (the carved basin's floor) offsets as any other.
        let base = full.min.0.map(|v| i64::from(v) * per as i64);
        for (at, clip) in clips {
            let o = at.chunk.0.map(|v| i64::from(v) * 64);
            for z in 0..64 {
                for y in 0..64 {
                    for x in 0..64 {
                        let c = [x, y, z];
                        let g = [0, 1, 2].map(|k| (o[k] + c[k] as i64 - base[k]) as usize);
                        if (0..3).all(|k| g[k] < grid.dim[k]) {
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

    /// The cells within one of `c` (its 26-neighbourhood and itself) inside the grid.
    fn near(&self, c: [usize; 3]) -> impl Iterator<Item = [usize; 3]> + '_ {
        (0..27).filter_map(move |i| {
            let d = [i % 3, i / 3 % 3, i / 9].map(|v| v as i64 - 1);
            let p: Option<Vec<usize>> = (0..3)
                .map(|k| {
                    let v = c[k] as i64 + d[k];
                    (0..self.dim[k] as i64).contains(&v).then_some(v as usize)
                })
                .collect();
            p.map(|p| [p[0], p[1], p[2]])
        })
    }

    /// Whether the cells within one of `c` hold both solid and air.
    fn changes_near(&self, c: [usize; 3]) -> bool {
        let (mut solid, mut air) = (false, false);
        for p in self.near(c) {
            if self.get(p) == AIR {
                air = true;
            } else {
                solid = true;
            }
        }
        solid && air
    }

    /// Whether solid cell `c` has an air face neighbour inside the grid.
    fn exposed(&self, c: [usize; 3]) -> bool {
        (0..3).any(|k| {
            [-1i64, 1].into_iter().any(|d| {
                let v = c[k] as i64 + d;
                (0..self.dim[k] as i64).contains(&v) && {
                    let mut p = c;
                    p[k] = v as usize;
                    self.get(p) == AIR
                }
            })
        })
    }
}

/// The gate box in level-1 clip chunks: x `[9, 13)`, y `[8, 12)`, z `[4, 6)`, voxels x
/// `[1152, 1664)`, y `[1024, 1536)`, z `[512, 768)`. At seed 1 it holds the first lake's
/// surface (level 540), its terraced shores and two blocks of the region's ruins.
const GATE: ([i32; 3], [i32; 3]) = ([9, 8, 4], [13, 12, 6]);

/// `Eroded`'s gate box (strength 2): x `[7, 11)`, y `[9, 13)`, z `[2, 5)`, voxels x
/// `[896, 1408)`, y `[1152, 1664)`, z `[256, 640)`. At seed 1 it holds the west half of the
/// first lake's surface (level 300), its shores and the region's one structure, a wall on
/// ground 540.
const GATE_ERODED: ([i32; 3], [i32; 3]) = ([7, 9, 2], [11, 13, 5]);

/// `Carved`'s gate box (1 km a side): x `[9, 13)`, y `[8, 12)`, z `[-5, -3)`, voxels x
/// `[1152, 1664)`, y `[1024, 1536)`, z `[-640, -384)`: the first lake on the basin's floor,
/// its walls and the structures beside it.
const GATE_CARVED: ([i32; 3], [i32; 3]) = ([9, 8, -5], [13, 12, -3]);

/// One slab's or the whole grid's counts.
#[derive(Debug, Default)]
struct Tally {
    differ: usize,
    exempt: usize,
    far_count: usize,
    far: Vec<([usize; 3], MaterialId, MaterialId)>,
    exposed: usize,
    exposed_differ: usize,
    water_surface: usize,
    point_fail: usize,
}

/// What the box holds, the bar's witnesses: water cells on the downsample's surface, columns
/// beside a riser, ruin voxels.
#[derive(Debug, Default)]
struct Held {
    water_surface: usize,
    riser_pairs: usize,
    ruin_voxels: usize,
}

/// The 4-neighbour column pairs of the box from `vmin`, `vdim` voxels whose grounds lie on
/// different terraces (`ground / RISER` differs): for `Terraced`, whose grounds are multiples
/// of a riser, the pairs a riser or more apart; for `Eroded`, the columns a riser's slope
/// crosses a multiple.
fn riser_pairs(source: &RuinsSource, site: &Site, vmin: [i32; 3], vdim: [i32; 3]) -> usize {
    let mut n = 0;
    let rows: Vec<i32> = (0..vdim[1]).collect();
    let ground: Vec<i32> = par_map(&rows, |&y| {
        (0..vdim[0])
            .map(|x| site.column(&source.canyon, vmin[0] + x, vmin[1] + y).ground)
            .collect::<Vec<_>>()
    })
    .concat();
    let w = vdim[0] as usize;
    for y in 0..vdim[1] as usize - 1 {
        for x in 0..w - 1 {
            let g = ground[x + w * y];
            for q in [ground[x + 1 + w * y], ground[x + w * (y + 1)]] {
                n += usize::from(q.div_euclid(RISER) != g.div_euclid(RISER));
            }
        }
    }
    n
}

/// The structures' voxels inside the box from `vmin`, `vdim` voxels.
fn ruin_voxels(site: &Site, vmin: [i32; 3], vdim: [i32; 3]) -> usize {
    let mut n = 0;
    // Over each structure's box clipped to the generated box.
    for s in &site.structures {
        let (rlo, rhi) = s.flat_rect();
        let (lo, hi) = ([rlo[0], rlo[1], s.base + 1], [rhi[0], rhi[1], s.top() + 1]);
        let lo = [0, 1, 2].map(|k| lo[k].max(vmin[k]));
        let hi = [0, 1, 2].map(|k| hi[k].min(vmin[k] + vdim[k]));
        for z in lo[2]..hi[2] {
            for y in lo[1]..hi[1] {
                for x in lo[0]..hi[0] {
                    n += usize::from(s.solid(x, y, z));
                }
            }
        }
    }
    n
}

/// Whether column `(x, y)` lies in a structure's flattened margin: inside its
/// `Structure::flat_rect`, outside its footprint.
fn in_margin(site: &Site, x: i32, y: i32) -> bool {
    site.structures.iter().any(|s| {
        let inside = (0..2).all(|k| [x, y][k] >= s.min[k] && [x, y][k] < s.min[k] + s.size[k]);
        s.flattens(x, y) && !inside
    })
}

/// The bar over [`GATE`] at seed 1: at level 1, every cell where the coarse path's occupancy
/// and the `Half` downsample's differ lies within one cell (26-neighbourhood) of a solid-air
/// change of the downsample, except a cell whose test column lies in a structure's flattened
/// margin ([`in_margin`]: the 2-voxel trench between a higher terrace and a wall, a sub-cell
/// gap the downsample closes and the centre sample opens), which is counted and printed as
/// exempt. At levels 1 to 3 every coarse cell is the point sample of its test voxel
/// `lo + e / 2 - 1`. Prints, per level, the differing, far, exempt and exposed cells and the
/// share of exposed cells whose material differs; the box must hold the lake's surface, a
/// riser and ruin voxels. Every shape, each over its own [`gate`] box (`Carved` on a 1 km
/// basin, its far cells printed, not asserted, while its look is open); for `Eroded` the
/// level-1 count of far cells is printed, not asserted: its terraces turn a raw dip of a voxel or two
/// under a multiple of `RISER` on flat ground into a pit a riser's run deeper and a column or
/// two wide, a sub-cell trench the downsample closes and the centre sample opens.
#[test]
fn coarse_cells_sit_within_a_cell_of_the_downsample() {
    for (shape, gate) in [
        (CanyonShape::Terraced, GATE),
        (CanyonShape::ERODED, GATE_ERODED),
        (CanyonShape::Carved { cells: 512 }, GATE_CARVED),
    ] {
        let mut source = RuinsSource::standalone(1);
        source.canyon.shape = shape;
        within_a_cell(&source, gate, shape == CanyonShape::Terraced);
    }
}

/// [`coarse_cells_sit_within_a_cell_of_the_downsample`] on `source` over `gate`, the far
/// cells asserted when `bar`.
fn within_a_cell(source: &RuinsSource, gate: ([i32; 3], [i32; 3]), bar: bool) {
    let source = *source;
    let (lo, hi) = gate;
    println!("{:?}: gate {lo:?}..{hi:?}", source.canyon.shape);
    let full = ChunkExtent::new(lo.map(|v| v * 2), hi.map(|v| v * 2));
    let coords = full.coords();
    assert_eq!(
        coords.len(),
        [0, 1, 2]
            .map(|k| 2 * (hi[k] - lo[k]))
            .iter()
            .product::<i32>() as usize
    );
    let generated: Vec<(Chunk, ChunkMips)> = par_map(&coords, |&c| {
        let mut chunk = Chunk::default();
        source.chunk(c, &mut chunk);
        let mips = ChunkMips::build_with(&chunk, MipRule::Half);
        (chunk, mips)
    });
    let (chunks, mips): (HashMap<_, _>, HashMap<_, _>) = coords
        .iter()
        .zip(generated)
        .map(|(&c, (chunk, m))| ((c, chunk), (c, m)))
        .unzip();
    let vmin = full.min.0.map(|v| v * 64);
    let vdim = [0, 1, 2].map(|k| (full.max.0[k] - full.min.0[k]) * 64);

    // The witnesses: a riser between 4-neighbour columns, ruin voxels, the lake's surface.
    let mut held = Held::default();
    let mut sites = source.sites();
    let site = sites.site(vmin[0], vmin[1]).clone();
    assert_eq!(
        region_of(vmin[0] + vdim[0] - 1, vmin[1] + vdim[1] - 1),
        site.region,
        "the box lies in one region"
    );
    held.riser_pairs = riser_pairs(&source, &site, vmin, vdim);
    held.ruin_voxels = ruin_voxels(&site, vmin, vdim);
    let water = source.rows.water;

    for level in 1..=3u8 {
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
            .zip(par_map(&ats, |&at| coarse(&source, at)))
            .collect();
        let got = Grid::of_clips(full, level, &clips);
        let want = Grid::of_mips(full, level, &mips);
        let e = 1i32 << level;
        let [dx, dy, dz] = want.dim;
        let zs: Vec<usize> = (0..dz).collect();
        let slabs = par_map(&zs, |&z| {
            let mut t = Tally::default();
            for y in 0..dy {
                for x in 0..dx {
                    let c = [x, y, z];
                    let (g, w) = (got.get(c), want.get(c));
                    if (g == AIR) != (w == AIR) {
                        t.differ += 1;
                        let tc = [0, 1].map(|k| vmin[k] + c[k] as i32 * e + e / 2 - 1);
                        if !want.changes_near(c) && in_margin(&site, tc[0], tc[1]) {
                            t.exempt += 1;
                        } else if !want.changes_near(c) {
                            t.far_count += 1;
                            if t.far.len() < 16 {
                                t.far.push((c, g, w));
                            }
                        }
                    }
                    if w != AIR && want.exposed(c) {
                        t.exposed += 1;
                        t.exposed_differ += usize::from(g != w);
                        t.water_surface += usize::from(w == water);
                    }
                    // The point sample: the coarse cell is solid exactly when the voxel at
                    // its test voxel `lo + e / 2 - 1` is.
                    let p = [0, 1, 2].map(|k| vmin[k] + c[k] as i32 * e + e / 2 - 1);
                    t.point_fail += usize::from((g == AIR) != (voxel(&chunks, p) == AIR));
                }
            }
            t
        });
        let mut t = Tally::default();
        for s in slabs {
            t.differ += s.differ;
            t.exempt += s.exempt;
            t.far_count += s.far_count;
            t.exposed += s.exposed;
            t.exposed_differ += s.exposed_differ;
            t.water_surface += s.water_surface;
            t.point_fail += s.point_fail;
            let room = 16 - t.far.len().min(16);
            t.far.extend(s.far.into_iter().take(room));
        }
        let Tally {
            differ,
            exempt,
            far_count,
            far,
            exposed,
            exposed_differ,
            water_surface,
            point_fail,
        } = t;
        if level == 1 {
            held.water_surface = water_surface;
            if !bar && far_count > 0 {
                println!("level 1, a reading: the far cells {far:?}");
            }
        }
        println!(
            "level {level}: {} judged cells, {differ} differ in occupancy, {far_count} of them farther \
             than a cell from the downsample's surface and not exempt, {exempt} exempt (a \
             structure's flattened margin); {exposed_differ} of {exposed} exposed \
             cells differ in material ({:.2} %); {point_fail} point-sample failures",
            dx * dy * dz,
            100.0 * exposed_differ as f64 / exposed.max(1) as f64,
        );
        assert_eq!(
            point_fail, 0,
            "level {level}: a coarse cell is not its test voxel's"
        );
        if level == 1 && bar {
            assert!(
                far_count == 0,
                "{far_count} level 1 cells farther than one cell from the downsample's surface, \
                 the first (grid cell, coarse, downsample): {far:?}"
            );
        }
    }
    println!("{held:?}");
    assert!(
        held.water_surface > 0 && held.riser_pairs > 0 && held.ruin_voxels > 0,
        "the box holds the lake, a cliff and a ruin: {held:?}"
    );
}

/// `S` with the trait's default coarse halo: every clip chunk the box meets asked of the
/// coarse path and copied.
struct Default27<'a, S>(&'a S);

impl<S: WorldSource> WorldSource for Default27<'_, S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.0.chunk(coord, out);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.0.coarse_chunk(at, rule, out)
    }
}

/// The direct coarse halo against the trait default's, margin 2, at levels 1 to 3 over the
/// column of clip chunks at the first lake's centre, from deeper than the stone bound to over
/// the air bound: every cell equal, and a `Uniform` answer from either only when every cell is
/// that material. The structures of rings 0 to 3 stand within [`MAX_HEIGHT`].
#[test]
fn the_coarse_halo_is_the_coarse_path() {
    let source = RuinsSource::standalone(1);
    for ry in -3..=3 {
        for rx in -3..=3 {
            for s in &source.canyon.site([rx, ry]).structures {
                assert!(s.height <= MAX_HEIGHT, "{s:?}");
            }
        }
    }
    let lake = source.canyon.first_lake().expect("seed 1 has a lake");
    let mut ats = Vec::new();
    for level in 1..=3u8 {
        let span = 64 << level;
        let [x, y] = lake.center.map(|v| v.div_euclid(span));
        let z0 = (Z_LOW - 2 * span).div_euclid(span);
        let z1 = (Z_HIGH + MAX_HEIGHT + span).div_euclid(span);
        ats.extend((z0..=z1).map(|z| ClipCoord::new(level, [x, y, z])));
    }
    let results = par_map(&ats, |&at| {
        let mut direct = Halo::around(at.chunk, 2);
        let mut default = Halo::around(at.chunk, 2);
        let a = source.coarse_halo(at, MipRule::Half, &mut direct);
        let b = Default27(&source).coarse_halo(at, MipRule::Half, &mut default);
        (a, b, direct == default, direct)
    });
    let mut uniform = 0;
    for (at, (a, b, same, direct)) in ats.iter().zip(&results) {
        assert!(
            same,
            "{at:?}: the direct coarse halo differs from the default's"
        );
        if matches!(b, ClipFill::Uniform(_)) {
            assert_eq!(a, b, "{at:?}");
            uniform += 1;
        }
        if let ClipFill::Uniform(m) = a {
            let mut all = true;
            let min = direct.min().0;
            let size = direct.size();
            for i in 0..size.iter().product::<i32>() {
                let p = [i % size[0], i / size[0] % size[1], i / (size[0] * size[1])];
                let v = svet_world::VoxelCoord([0, 1, 2].map(|k| min[k] + p[k]));
                all &= direct.get(v) == *m;
            }
            assert!(all, "{at:?}: Uniform({m}) over cells of other materials");
        }
    }
    println!(
        "{} clip chunks at levels 1 to 3, {uniform} answered Uniform by the default",
        ats.len()
    );
    assert!(uniform >= 2, "the column reaches both bounds");
}
