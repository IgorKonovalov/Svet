//! The outdoor and forest sources' far-field coarse path (ADR-0028) against the exact
//! downsample of their full-detail generation (`svet_world::downsample_clip`): the hills'
//! centre-sampled cells sit on the downsample's surface, and every cell of a tree's box is the
//! downsample's, chunk by chunk, under both readings of the half rule and both canopy arms.

use std::collections::HashMap;

use flythrough::outdoor::{LEAF_ROWS, OutdoorSource};
use flythrough::trees::{FarCanopy, ForestSource, LEAF_FILL, Placement, TreeDensity};
use svet_world::{
    AIR, Chunk, ChunkCoord, ChunkExtent, ChunkMips, ClipChunk, ClipCoord, ClipFill, MaterialId,
    MipRule, WorldSource, downsample_clip,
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

fn reference(source: &impl WorldSource, at: ClipCoord, rule: MipRule) -> ClipChunk {
    let mut out = Chunk::default();
    downsample_clip(at, rule, source, &mut out);
    ClipChunk::Cells(Box::new(out))
}

/// A dense grid of level cells over a box of clip chunks, x fastest.
struct Grid {
    dim: [usize; 3],
    cells: Vec<MaterialId>,
}

impl Grid {
    /// The cells of the clip chunks `chunks` (in `extent`'s grid at one level).
    fn of(extent: ChunkExtent, chunks: &[ClipChunk]) -> Self {
        let n = [0, 1, 2].map(|k| (extent.max.0[k] - extent.min.0[k]) as usize);
        let dim = n.map(|v| v * 64);
        let mut cells = vec![AIR; dim[0] * dim[1] * dim[2]];
        for (at, chunk) in extent.coords().into_iter().zip(chunks) {
            let o = [0, 1, 2].map(|k| (at.0[k] - extent.min.0[k]) as usize * 64);
            for z in 0..64 {
                for y in 0..64 {
                    for x in 0..64 {
                        let i = (o[0] + x) + dim[0] * ((o[1] + y) + dim[1] * (o[2] + z));
                        cells[i] = chunk.cell([x as i32, y as i32, z as i32]);
                    }
                }
            }
        }
        Self { dim, cells }
    }

    fn get(&self, c: [usize; 3]) -> MaterialId {
        self.cells[c[0] + self.dim[0] * (c[1] + self.dim[1] * c[2])]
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

    /// Whether solid cell `c` has an air face neighbour inside the grid.
    fn exposed(&self, c: [usize; 3]) -> bool {
        (0..3).any(|k| {
            [-1i64, 1].into_iter().any(|d| {
                let v = c[k] as i64 + d;
                if !(0..self.dim[k] as i64).contains(&v) {
                    return false;
                }
                let mut p = c;
                p[k] = v as usize;
                self.get(p) == AIR
            })
        })
    }
}

/// Bar 1. Over an 8 x 8 x 4 box of level-1 clip chunks of the bare hills (2048 full chunks,
/// clear of the tunnel and the chamber), every cell where the coarse path's occupancy and the
/// `Half` downsample's differ lies within one cell (26-neighbourhood) of a cell where the
/// downsample changes between solid and air. Prints the share of cells that differ and the
/// share of the downsample's exposed solid cells whose material differs.
#[test]
fn coarse_cells_sit_within_a_cell_of_the_downsample() {
    let source = OutdoorSource::new(1);
    let (x0, y0) = (8, 8);
    let (mut lo, mut hi) = (i32::MAX, i32::MIN);
    for y in (y0 * 128..(y0 + 8) * 128).step_by(4) {
        for x in (x0 * 128..(x0 + 8) * 128).step_by(4) {
            let h = source.height(x, y);
            (lo, hi) = (lo.min(h), hi.max(h));
        }
    }
    let z0 = lo.div_euclid(128) - 1;
    assert!(
        (z0 + 4) * 128 > hi + 4,
        "the surface {lo}..={hi} does not fit in clip chunks z {z0}..{}",
        z0 + 4
    );
    let extent = ChunkExtent::new([x0, y0, z0], [x0 + 8, y0 + 8, z0 + 4]);
    let ats: Vec<ClipCoord> = extent
        .coords()
        .into_iter()
        .map(|c| ClipCoord::new(1, c))
        .collect();
    let pairs = par_map(&ats, |&at| {
        (
            coarse(&source, at, MipRule::Half),
            reference(&source, at, MipRule::Half),
        )
    });
    let (got, want): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
    let (got, want) = (Grid::of(extent, &got), Grid::of(extent, &want));
    let [dx, dy, dz] = want.dim;
    let (mut differ, mut far, mut exposed, mut exposed_differ) = (0usize, Vec::new(), 0usize, 0);
    for z in 0..dz {
        for y in 0..dy {
            for x in 0..dx {
                let c = [x, y, z];
                let (g, w) = (got.get(c), want.get(c));
                if (g == AIR) != (w == AIR) {
                    differ += 1;
                    if !want.changes_near(c) && far.len() < 16 {
                        far.push((c, g, w));
                    }
                }
                if w != AIR && want.exposed(c) {
                    exposed += 1;
                    if g != w {
                        exposed_differ += 1;
                    }
                }
            }
        }
    }
    let total = dx * dy * dz;
    println!(
        "level 1, surface {lo}..={hi}, clip z {z0}..{}: {differ} of {total} cells differ in \
         occupancy ({:.4} %); {exposed_differ} of {exposed} exposed cells differ in material \
         ({:.2} %)",
        z0 + 4,
        100.0 * differ as f64 / total as f64,
        100.0 * exposed_differ as f64 / exposed.max(1) as f64
    );
    assert!(
        far.is_empty(),
        "cells (grid cell, coarse, downsample) farther than one cell from the downsample's \
         surface: {far:?}"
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

/// Bar 2. Over one level-3 clip chunk of the forest at its default leaf fill (64 full chunks
/// on an edge, holding at least 8 whole trees), every cell that meets a tree's box equals the
/// chunk-by-chunk downsample at levels 1 to 3, under `Half` against the `Half` downsample and
/// under `HalfVolume` against its own: under [`FarCanopy::Voxels`] the downsample of the forest
/// itself, under [`FarCanopy::Envelope`] that of the same forest at fill 256 (every voxel of
/// each canopy's sphere kept, through the prefabs). Every clip chunk a tree's box meets is
/// answered with cells.
#[test]
fn tree_cells_equal_the_downsample() {
    let forest = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
    let solid = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, 256);
    // The level-3 clip column over voxels [512, 1024)^2 in xy, inside the forest's box and
    // clear of the mouth; its z is the one holding the most whole trees.
    let (cx, cy) = (1, 1);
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
    let mut compared = [0usize; 3];
    let mut leaf_cells = [[0usize; 3]; 2];
    for rule in [MipRule::Half, MipRule::HalfVolume] {
        for (a, canopy) in FarCanopy::ALL.into_iter().enumerate() {
            let source = forest.clone().with_far_canopy(canopy);
            let want = match canopy {
                FarCanopy::Voxels => mips_of(&forest, &full, rule),
                FarCanopy::Envelope => mips_of(&solid, &full, rule),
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
