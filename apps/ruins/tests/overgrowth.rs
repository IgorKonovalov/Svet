//! The overgrowth's bars: the decorated canyon in any chunk order, the moss on exactly the open
//! tops its field marks, the rules on the far field's every level, and the source's direct
//! halo equal to the trait's default.

use std::collections::HashMap;

use ruins::canyon::CanyonShape;
use ruins::overgrowth::{Moss, SKY};
use ruins::{RuinsSource, overgrown};
use svet_world::decorate::order_check;
use svet_world::{
    AIR, BRICK_EDGE, ChunkCoord, ChunkExtent, MaterialId, VoxelCoord, WorldSource, decorate::Halo,
    layout::Chunk, layout::brick_slot, layout::index_in_brick, lod::CLIP_LEVELS, lod::ClipCoord,
    lod::ClipFill, lod::MipRule,
};

/// Worker threads for the generation: a few, since the quick tier runs tests side by side.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().min(4))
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

fn generate(
    source: &(impl WorldSource + Sync),
    coords: &[ChunkCoord],
) -> HashMap<ChunkCoord, Chunk> {
    let chunks = par_map(coords, |&c| {
        let mut out = Chunk::default();
        source.chunk(c, &mut out);
        out
    });
    coords.iter().copied().zip(chunks).collect()
}

/// The voxel at `p` of the generated chunks.
fn voxel(chunks: &HashMap<ChunkCoord, Chunk>, p: [i32; 3]) -> MaterialId {
    let c = ChunkCoord(p.map(|v| v.div_euclid(64)));
    let l = p.map(|v| v.rem_euclid(64));
    chunks[&c]
        .brick(brick_slot(l.map(|v| v / BRICK_EDGE)))
        .get(index_in_brick(l.map(|v| v % BRICK_EDGE)))
}

/// The 4 x 4 x 2 chunks the bars run over, at seed 1: x `[1216, 1472)`, y `[1024, 1280)`,
/// z `[512, 640)`, inside the far field's gate box (`tests/far_field.rs`). It holds terraced
/// tops, cliffs and the lower storeys of a ruin block, so every rule writes in it.
const EXTENT: ([i32; 3], [i32; 3]) = ([19, 16, 8], [23, 20, 10]);

fn extent() -> ChunkExtent {
    ChunkExtent::new(EXTENT.0, EXTENT.1)
}

/// `Eroded`'s extent (strength 2): x `[960, 1216)`, y `[1408, 1664)`, z `[512, 640)`, around
/// region (0, 0)'s one structure there, a wall on ground 540.
const EXTENT_ERODED: ([i32; 3], [i32; 3]) = ([15, 22, 8], [19, 26, 10]);

/// `Carved`'s extent (256 cells a side): x `[1152, 1408)`, y `[832, 1088)`, z `[-384, -256)`,
/// beside the first lake, where every rule writes.
const EXTENT_CARVED: ([i32; 3], [i32; 3]) = ([18, 13, -6], [22, 17, -4]);

/// What the decoration wrote over `inner`, by kind: moss on ground, moss in air (spill),
/// stain, foliage.
fn tally(
    rows: &ruins::Rows,
    inner: &HashMap<ChunkCoord, Chunk>,
    outer: &HashMap<ChunkCoord, Chunk>,
) -> [usize; 4] {
    let mut n = [0; 4];
    for (c, o) in outer {
        for (a, b) in inner[c].bricks().iter().zip(o.bricks()) {
            for i in 0..512 {
                let (p, q) = (a.get(i), b.get(i));
                if q == rows.moss {
                    n[usize::from(p == AIR)] += 1;
                } else if q == rows.stain {
                    n[2] += 1;
                } else if q == rows.foliage {
                    n[3] += 1;
                }
            }
        }
    }
    n
}

#[test]
fn the_overgrowth_is_the_same_in_any_order() {
    for (shape, extent) in [
        (CanyonShape::Terraced, extent()),
        (
            CanyonShape::ERODED,
            ChunkExtent::new(EXTENT_ERODED.0, EXTENT_ERODED.1),
        ),
        (
            CanyonShape::Carved { cells: 256 },
            ChunkExtent::new(EXTENT_CARVED.0, EXTENT_CARVED.1),
        ),
    ] {
        let mut source = RuinsSource::standalone(1);
        source.canyon.shape = shape;
        in_any_order(source, extent);
    }
}

/// The decorated `source` passes `order_check` over `extent` on 4 threads, and every rule
/// wrote in it.
fn in_any_order(source: RuinsSource, extent: ChunkExtent) {
    let deco = overgrown(source);
    // Moss reads 1 down and 6 up and across, the tufts reach back 6 x 6 x 3, stain reads its
    // sides and 10 up and anchors nothing (ADR-0100's worked boxes).
    assert_eq!(
        deco.inner_box(ChunkCoord([0, 0, 0])),
        (VoxelCoord([-7, -7, -4]), [78, 78, 84])
    );
    assert_eq!(
        deco.second_input_box(ChunkCoord([0, 0, 0])),
        Some((VoxelCoord([-1, -1, 0]), [66, 66, 74]))
    );
    assert_eq!(order_check(extent, &deco, 4), Ok(()));
    // Every rule wrote in the extent, so the check judged each of them.
    let coords = extent.coords();
    let [moss, spill, stain, foliage] = tally(
        &source.rows,
        &generate(&source, &coords),
        &generate(&deco, &coords),
    );
    println!(
        "{:?}: moss {moss}, spill {spill}, stain {stain}, foliage {foliage}",
        source.canyon.shape
    );
    assert!(moss > 0 && spill > 0 && stain > 0 && foliage > 0);
}

#[test]
fn the_moss_follows_the_field() {
    let source = RuinsSource::standalone(1);
    let rows = source.rows;
    let rule = Moss::new(source.seed(), rows);
    let deco = overgrown(source);
    let ext = extent();
    let coords = ext.coords();
    // The inner chunks one layer higher too, for the sky over the extent's top voxels.
    let above = ChunkExtent::new(ext.min.0, [ext.max.0[0], ext.max.0[1], ext.max.0[2] + 1]);
    let inner = generate(&source, &above.coords());
    let outer = generate(&deco, &coords);
    let lo = ext.min.0.map(|c| c * 64);
    let hi = ext.max.0.map(|c| c * 64);
    let (mut tops, mut marked, mut wrong) = (0usize, 0usize, Vec::new());
    for z in lo[2]..hi[2] {
        for y in lo[1]..hi[1] {
            for x in lo[0]..hi[0] {
                let p = [x, y, z];
                let m = voxel(&inner, p);
                if m != rows.stone && m != rows.sand {
                    continue;
                }
                let open = (1..=i32::from(SKY)).all(|k| voxel(&inner, [x, y, z + k]) == AIR);
                if !open {
                    continue;
                }
                tops += 1;
                let field = rule.field(p) > ruins::overgrowth::THRESHOLD;
                marked += usize::from(field);
                let mossed = voxel(&outer, p) == rows.moss;
                if mossed != field {
                    wrong.push((p, mossed));
                }
            }
        }
    }
    println!(
        "open tops {tops}, over the threshold {marked}, differing {}",
        wrong.len()
    );
    assert!(marked > 0 && marked < tops, "the field splits the tops");
    assert!(
        wrong.is_empty(),
        "tops where the moss is not the field: {:?}",
        &wrong[..wrong.len().min(8)]
    );
}

#[test]
fn the_rules_answer_every_far_level() {
    let source = RuinsSource::standalone(1);
    let rows = source.rows;
    let deco = overgrown(source);
    let lo = EXTENT.0.map(|c| c * 64);
    let hi = EXTENT.1.map(|c| c * 64);
    for level in 1..=CLIP_LEVELS {
        let span = 64 << level;
        let ats: Vec<ClipCoord> = ChunkExtent::new(
            lo.map(|v| v.div_euclid(span)),
            hi.map(|v| (v - 1).div_euclid(span) + 1),
        )
        .coords()
        .into_iter()
        .map(|c| ClipCoord::new(level, c.0))
        .collect();
        let counts = par_map(&ats, |&at| {
            let mut out = Chunk::default();
            match deco.coarse_chunk(at, MipRule::Half, &mut out) {
                ClipFill::Unsupported => panic!("{at:?}: no coarse answer"),
                ClipFill::Uniform(m) => [usize::from(m == rows.moss) * 262_144, 0],
                ClipFill::Cells => out.bricks().iter().fold([0, 0], |[m, s], b| {
                    let n = |id| (0..512).filter(|&i| b.get(i) == id).count();
                    [m + n(rows.moss), s + n(rows.stain)]
                }),
            }
        });
        let [moss, stain] = counts.iter().fold([0, 0], |[a, b], c| [a + c[0], b + c[1]]);
        println!(
            "level {level}: {} clip chunks, moss cells {moss}, stain cells {stain}",
            ats.len()
        );
        assert!(
            moss > 0,
            "level {level}: the moss rule ran on the coarse grid"
        );
    }
}

/// `S` with the trait's default halo: every chunk the box meets generated and copied.
struct Default27<'a, S>(&'a S);

impl<S: WorldSource> WorldSource for Default27<'_, S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.0.chunk(coord, out);
    }
}

#[test]
fn the_direct_halo_is_the_default() {
    let source = RuinsSource::standalone(1);
    let deco = overgrown(source);
    // A ruin block's lower storeys, a cliff, a chunk on a region's edge and one at a corner
    // of four regions (`canyon::REGION` is 40 chunks).
    let at = [
        [20, 16, 9],
        [19, 18, 9],
        [40, 18, 8],
        [40, 40, 9],
        [39, 39, 9],
    ];
    let differ = par_map(&at, |&c| {
        let coord = ChunkCoord(c);
        let (min, size) = deco.inner_box(coord);
        [Halo::around(coord, 1), Halo::with_box(min, size)].map(|mut direct| {
            let mut slow = direct.clone();
            source.halo(&mut direct);
            Default27(&source).halo(&mut slow);
            // Whether the box holds more than one material, so the comparison judges a surface.
            let (lo, size) = (direct.min().0, direct.size());
            let first = direct.get(direct.min());
            let mixed = (0..size[2]).any(|z| {
                (0..size[1]).any(|y| {
                    (0..size[0])
                        .any(|x| direct.get(VoxelCoord([lo[0] + x, lo[1] + y, lo[2] + z])) != first)
                })
            });
            (direct != slow, mixed)
        })
    });
    for (c, d) in at.iter().zip(&differ) {
        for (b, (differs, mixed)) in ["margin 1", "the inner box"].iter().zip(d) {
            assert!(!differs, "chunk {c:?}, {b}: the direct halo differs");
            assert!(mixed, "chunk {c:?}, {b}: the box is one material");
        }
    }
}

/// The overgrowth's presence pre-test (the moss's and the stain's `skips`) changes no voxel:
/// over the bars' extent, every chunk hashes the same with it and without it.
#[test]
fn the_pretest_changes_no_moss() {
    let source = RuinsSource::standalone(1);
    let coords = extent().coords();
    let hash = |s: &ruins::Overgrown| {
        par_map(&coords, |&c| {
            let mut chunk = Chunk::default();
            s.chunk(c, &mut chunk);
            svet_world::decorate::chunk_hash(&chunk)
        })
    };
    let with = hash(&overgrown(source));
    let without = hash(&overgrown(source).without_pretest());
    assert_eq!(with.len(), 32);
    assert_eq!(with, without);
}

/// Readings run by hand: `--run-ignored only -E 'test(=reading::<name>)'`.
mod reading {
    use super::*;

    /// Per chunk of the far-field gate box at seed 1, the decorated voxels by kind.
    #[test]
    #[ignore = "a reading: where the overgrowth lands"]
    fn survey() {
        let source = RuinsSource::standalone(1);
        let rows = source.rows;
        let deco = overgrown(source);
        let coords = ChunkExtent::new([18, 16, 8], [26, 24, 12]).coords();
        let inner = generate(&source, &coords);
        let outer = generate(&deco, &coords);
        for c in &coords {
            let (mut moss, mut spill, mut stain, mut tuft) = (0, 0, 0, 0);
            let a = inner[c].bricks();
            let b = outer[c].bricks();
            for (x, y) in a.iter().zip(b) {
                for i in 0..512 {
                    let (p, q) = (x.get(i), y.get(i));
                    if q == rows.moss {
                        if p == AIR {
                            spill += 1;
                        } else {
                            moss += 1;
                        }
                    } else if q == rows.stain {
                        stain += 1;
                    } else if q == rows.foliage {
                        tuft += 1;
                    }
                }
            }
            if moss + spill + stain + tuft > 0 {
                println!(
                    "{:?}: moss {moss} spill {spill} stain {stain} tuft {tuft}",
                    c.0
                );
            }
        }
    }
}
