//! The overgrowth's bars: the decorated canyon in any chunk order, the moss on exactly the open
//! tops its field marks, the rules on the far field's every level, and the source's direct
//! halo equal to the trait's default.

use std::collections::HashMap;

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

/// The demo source of seed 1 on a test's basin, 256 cells (512 m) a side.
fn source() -> RuinsSource {
    let mut s = RuinsSource::standalone(1);
    s.canyon.cells = 256;
    s
}

/// The 4 x 4 x 2 chunks the bars run over, at seed 1: x `[1152, 1408)`, y `[832, 1088)`, z
/// `[-640, -512)`, beside the first lake on the basin's floor, where every rule writes.
const EXTENT: ([i32; 3], [i32; 3]) = ([18, 13, -10], [22, 17, -8]);

fn extent() -> ChunkExtent {
    ChunkExtent::new(EXTENT.0, EXTENT.1)
}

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
    // The decorated source passes `order_check` over the extent on 4 threads, and every rule
    // wrote in it.
    let (source, extent) = (source(), extent());
    let deco = overgrown(source);
    // Moss reads 1 down and 6 up and across; stain reads its sides and 10 up, a vine's box
    // 1 down and beside and 6 across; one table of tufts (7 x 7 x 4) and strands (up to
    // 7 x 7 x 10) makes both passes' anchors reach back 6 x 6 x 9 (ADR-0100's worked boxes).
    assert_eq!(
        deco.inner_box(ChunkCoord([0, 0, 0])),
        (VoxelCoord([-8, -8, -11]), [84, 84, 91])
    );
    assert_eq!(
        deco.second_input_box(ChunkCoord([0, 0, 0])),
        Some((VoxelCoord([-7, -7, -10]), [77, 77, 84]))
    );
    assert_eq!(order_check(extent, &deco, 4), Ok(()));
    // Every rule wrote in the extent, so the check judged each of them.
    let coords = extent.coords();
    let [moss, spill, stain, foliage] = tally(
        &source.rows,
        &generate(&source, &coords),
        &generate(&deco, &coords),
    );
    println!("moss {moss}, spill {spill}, stain {stain}, foliage {foliage}");
    assert!(moss > 0 && spill > 0 && stain > 0 && foliage > 0);
}

#[test]
fn the_moss_follows_the_field() {
    let source = source();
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
                if !rows.is_rock(m) && m != rows.sand {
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountHalos {
        inner: RuinsSource,
        halos: AtomicUsize,
    }
    impl WorldSource for CountHalos {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            self.inner.chunk(coord, out);
        }
        fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
            self.inner.coarse_chunk(at, rule, out)
        }
        fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
            self.halos.fetch_add(1, Ordering::Relaxed);
            self.inner.coarse_halo(at, rule, out)
        }
    }

    let source = source();
    let rows = source.rows;
    let deco = ruins::overgrowth::overgrown_over(
        CountHalos {
            inner: source,
            halos: AtomicUsize::new(0),
        },
        source.seed(),
        rows,
    );
    let lo = EXTENT.0.map(|c| c * 64);
    let hi = EXTENT.1.map(|c| c * 64);
    for level in 1..=CLIP_LEVELS {
        deco.inner().halos.store(0, Ordering::Relaxed);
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
            let fill = deco.coarse_chunk(at, MipRule::Half, &mut out);
            if level > 3 {
                let mut raw = Chunk::default();
                let raw_fill = source.coarse_chunk(at, MipRule::Half, &mut raw);
                assert_eq!(fill, raw_fill, "{at:?}: L4..L5 delegates fill to inner");
                assert_eq!(out, raw, "{at:?}: L4..L5 delegates cells to inner");
            }
            match fill {
                ClipFill::Unsupported => panic!("{at:?}: no coarse answer"),
                ClipFill::Uniform(m) => [usize::from(m == rows.moss) * 262_144, 0],
                ClipFill::Cells => out.bricks().iter().fold([0, 0], |[m, s], b| {
                    let n = |id| (0..512).filter(|&i| b.get(i) == id).count();
                    [m + n(rows.moss), s + n(rows.stain)]
                }),
            }
        });
        let [moss, stain] = counts.iter().fold([0, 0], |[a, b], c| [a + c[0], b + c[1]]);
        let halos = deco.inner().halos.load(Ordering::Relaxed);
        println!(
            "level {level}: {} clip chunks, moss cells {moss}, stain cells {stain}, halos {halos}",
            ats.len()
        );
        if level <= 3 {
            assert!(
                moss > 0,
                "level {level}: the moss rule ran on the coarse grid"
            );
        } else {
            assert_eq!(
                moss, 0,
                "level {level}: Moss skipped above MAX_COARSE_LEVEL"
            );
            assert_eq!(
                stain, 0,
                "level {level}: Stain skipped above MAX_COARSE_LEVEL"
            );
            assert_eq!(halos, 0, "level {level}: 0 Moss/Stain Halo allocations");
        }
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
    let source = source();
    let deco = overgrown(source);
    // A ruin block's lower storeys, a wall of the basin beside the lake, a chunk on a region's
    // edge and two at a corner of four regions (`canyon::REGION` is 40 chunks); each column's
    // chunk the one its centre's surface crosses.
    let ruin = (0..2)
        .flat_map(|y| (0..2).map(move |x| [x, y]))
        .find_map(|r| source.canyon.site(r).structures.first().copied())
        .expect("a structure near the origin");
    let surface = |x: i32, y: i32| {
        let mut sites = source.sites();
        [x, y, sites.top(x * 64 + 32, y * 64 + 32).div_euclid(64)]
    };
    let at = [
        [0, 1, 2].map(|k| {
            let c = [
                ruin.min[0] + ruin.size[0] / 2,
                ruin.min[1] + ruin.size[1] / 2,
                ruin.base + 4,
            ];
            c[k].div_euclid(64)
        }),
        surface(20, 15),
        surface(40, 18),
        surface(40, 40),
        surface(39, 39),
    ];
    println!("chunks {at:?}");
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
    let source = source();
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

/// `Moss` and `Stain` `SITE_OFFSETS`: with sites enabled (default) vs `without_sites()`, every
/// chunk produces identical voxels, decidings, and anchored tufts/vines while cutting
/// `anchor_calls` to holding surface/hanging sites.
#[test]
fn the_sites_change_no_tuft_or_vine() {
    let source = source();
    let coords = extent().coords();
    let with_sites = overgrown(source);
    let without_sites = overgrown(source).without_sites();
    let results = par_map(&coords, |&c| {
        let (min, size) = with_sites.inner_box(c);
        let mut halo = Halo::with_box(min, size);
        source.halo(&mut halo);
        let mut a = Chunk::default();
        let mut b = Chunk::default();
        let ka = with_sites.chunk_from_halo(c, &halo, &mut a);
        let kb = without_sites.chunk_from_halo(c, &halo, &mut b);
        (
            c.0,
            svet_world::decorate::chunk_hash(&a),
            svet_world::decorate::chunk_hash(&b),
            ka,
            kb,
        )
    });
    let mut moss_sites = 0u64;
    let mut moss_calls_with = 0u64;
    let mut moss_calls_without = 0u64;
    let mut moss_anchors = 0u64;
    let mut stain_sites = 0u64;
    let mut stain_calls_with = 0u64;
    let mut stain_calls_without = 0u64;
    let mut stain_anchors = 0u64;
    for (c, ha, hb, ka, kb) in results {
        assert_eq!(ha, hb, "chunk {c:?}: sites changed chunk voxels");
        assert_eq!(ka.changed, kb.changed, "chunk {c:?}: changed count differs");
        for pass in 0..2 {
            assert_eq!(
                ka.passes[pass].decides, kb.passes[pass].decides,
                "chunk {c:?} pass {pass}: decides differ"
            );
            assert_eq!(
                ka.passes[pass].changed, kb.passes[pass].changed,
                "chunk {c:?} pass {pass}: pass changed differs"
            );
            assert_eq!(
                ka.passes[pass].anchors, kb.passes[pass].anchors,
                "chunk {c:?} pass {pass}: anchor count differs"
            );
        }
        moss_sites += ka.passes[0].sites;
        moss_calls_with += ka.passes[0].anchor_calls;
        moss_calls_without += kb.passes[0].anchor_calls;
        moss_anchors += ka.passes[0].anchors;
        stain_sites += ka.passes[1].sites;
        stain_calls_with += ka.passes[1].anchor_calls;
        stain_calls_without += kb.passes[1].anchor_calls;
        stain_anchors += ka.passes[1].anchors;
    }
    assert!(moss_anchors > 0, "extent anchors tufts");
    assert!(stain_anchors > 0, "extent anchors vines");
    assert!(moss_sites > 0 && stain_sites > 0);
    assert!(
        moss_calls_with <= moss_sites,
        "Moss calls anchors only at holding sites: {moss_calls_with} vs {moss_sites}"
    );
    assert!(
        moss_calls_with * 100 < moss_calls_without,
        "Moss sites cut anchor_calls >100x: {moss_calls_with} vs {moss_calls_without}"
    );
    assert!(
        stain_calls_with <= stain_sites * 8,
        "Stain calls anchors only from holding hanging sites: {stain_calls_with} vs {stain_sites}"
    );
    assert!(
        stain_calls_with * 10 < stain_calls_without,
        "Stain sites cut anchor_calls >10x: {stain_calls_with} vs {stain_calls_without}"
    );
}
