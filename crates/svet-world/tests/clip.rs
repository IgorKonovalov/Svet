//! The far field's world half (ADR-0028): the two readings of the half rule against the
//! any-solid rule, the exposed layer, the source's coarse path and the world's clip chunks.

use std::sync::Arc;
use svet_world::layout::Chunk;
use svet_world::lod::{
    CLIP_LEVELS, ChunkMips, ClipCensus, ClipChunk, ClipCoord, ClipFill, MipRule, PlaneBoxSource,
    downsample_clip,
};

use svet_world::*;

const RULES: [MipRule; 3] = [MipRule::AnySolid, MipRule::Half, MipRule::HalfVolume];

/// Every cell of level `n` of a chunk's mips with its coordinate.
fn cells(n: usize) -> impl Iterator<Item = [i32; 3]> {
    let e = 64 >> n;
    (0..e * e * e).map(move |i| [i % e, i / e % e, i / (e * e)])
}

fn chunk_of(source: &impl WorldSource, c: [i32; 3]) -> Chunk {
    let mut out = Chunk::default();
    source.chunk(ChunkCoord(c), &mut out);
    out
}

/// The plane with two boxes whose faces lie on multiples of 8 voxels, so every cell boundary
/// of levels 1 to 3 is aligned with every surface.
fn aligned_source() -> PlaneBoxSource {
    PlaneBoxSource::new(3)
        .with_box([40, -24, 0], [136, 56, 80], 5)
        .with_box([96, 0, 64], [160, 32, 96], 7)
}

/// Level by level, by volume and any-solid agree where every cell is wholly one material: on
/// full chunks' mips (a plane at local z = 24 and the boxed source's chunks), and on the clip
/// chunks the boxed source's coarse path gives at levels 1 to 3, where every cell holds the
/// material of its voxels.
#[test]
fn half_rule_matches_on_aligned_planes() {
    let plane24 = FnSource(|v: [i32; 3]| if v[2] < 24 { 3 } else { AIR });
    let boxed = aligned_source();
    let mut chunks = vec![chunk_of(&plane24, [0, 0, 0])];
    for c in [[0, -1, 0], [0, 0, 0], [1, 0, 0], [2, 0, 1], [0, 0, -1]] {
        chunks.push(chunk_of(&boxed, c));
    }
    for (i, chunk) in chunks.iter().enumerate() {
        let any = ChunkMips::build_with(chunk, MipRule::AnySolid);
        assert_eq!(any, ChunkMips::build(chunk), "chunk {i}: build is AnySolid");
        assert_eq!(
            any,
            ChunkMips::build_with(chunk, MipRule::Half),
            "chunk {i}"
        );
        assert_eq!(
            any,
            ChunkMips::build_with(chunk, MipRule::HalfVolume),
            "chunk {i}"
        );
    }
    let plane_mips = ChunkMips::build_with(&chunks[0], MipRule::Half);
    for n in 1..=3 {
        for c in cells(n) {
            let want = if c[2] < 24 >> n { 3 } else { AIR };
            assert_eq!(plane_mips.cell(n, c), want, "level {n} cell {c:?}");
        }
    }

    let extent = ChunkExtent::new([-1, -1, -1], [1, 1, 1]);
    let worlds = RULES.map(|rule| {
        let w = World::new(&MaterialTable::new());
        for level in 1..=CLIP_LEVELS {
            assert_eq!(w.generate_clip(level, extent, rule, &boxed, 4), 8);
        }
        w
    });
    let coords = worlds[0].clip_coords();
    assert_eq!(coords.len(), 24);
    let mut kinds = [0usize; 2];
    for &at in &coords {
        let a = worlds[0].clip(at).unwrap();
        for w in &worlds[1..] {
            assert_eq!(w.clip(at).as_deref(), Some(&*a), "{at:?}");
        }
        let lo = at.min_voxel();
        let e = at.cell_edge();
        match &*a {
            ClipChunk::Uniform(m) => {
                kinds[0] += 1;
                let want = if lo[2] < 0 { 3 } else { AIR };
                assert_eq!(*m, want, "{at:?}");
            }
            ClipChunk::Cells(_) => {
                kinds[1] += 1;
                for c in cells(0) {
                    let v = [0, 1, 2].map(|k| (lo[k] + i64::from(c[k] * e)) as i32);
                    assert_eq!(a.cell(c), boxed.material(v), "{at:?} cell {c:?}");
                }
            }
        }
    }
    // At each level the boxes meet the clip chunks (0, -1, 0) and (0, 0, 0) above the plane
    // and no other: 2 a level with cells.
    assert_eq!(kinds, [18, 6]);
}

/// A chunk of air above local z = 32, material 9 in the layer z = 31 and material 2 below:
/// every cell of the top solid layer of levels 1 to 3 holds 9 under both readings of the
/// half rule, where the any-solid majority ties four 9 children against four 2 children to
/// the lower id.
#[test]
fn half_rule_keeps_the_exposed_layer() {
    let src = FnSource(|v: [i32; 3]| match v[2] {
        32.. => AIR,
        31 => 9,
        _ => 2,
    });
    let chunk = chunk_of(&src, [0, 0, 0]);
    for rule in [MipRule::Half, MipRule::HalfVolume] {
        let mips = ChunkMips::build_with(&chunk, rule);
        for n in 1..=3 {
            let top = (32 >> n) - 1;
            for c in cells(n) {
                let want = match c[2] {
                    z if z > top => AIR,
                    z if z == top => 9,
                    _ => 2,
                };
                assert_eq!(mips.cell(n, c), want, "{rule:?} level {n} cell {c:?}");
            }
        }
    }
    let any = ChunkMips::build_with(&chunk, MipRule::AnySolid);
    for n in 1..=3 {
        assert_eq!(any.cell(n, [0, 0, (32 >> n) - 1]), 2, "AnySolid level {n}");
    }
}

/// Bar 5b. Exposure is read inside the chunk: a chunk solid throughout has no exposed voxel,
/// and its top layer (local z = 63), whose only air would lie across the chunk's top face,
/// takes the plain majority, ties to the lower id. Material 9 over 2: every cell of levels 1
/// to 3 is 2 under both readings. Material 2 over 9: the top layer's cells are 2 at levels 1
/// to 3 under `Half` (4 against 4 at every level), and under `HalfVolume` 2 at level 1 (4
/// against 4) and 9 at levels 2 and 3 (16 against 48, 64 against 448); every other cell is 9.
#[test]
fn a_top_layer_on_the_chunk_face_takes_the_plain_majority() {
    let layered = |top: MaterialId, below: MaterialId| {
        chunk_of(
            &FnSource(move |v: [i32; 3]| if v[2] == 63 { top } else { below }),
            [0, 0, 0],
        )
    };
    let nine_over_two = layered(9, 2);
    for rule in [MipRule::Half, MipRule::HalfVolume] {
        let mips = ChunkMips::build_with(&nine_over_two, rule);
        for n in 1..=3 {
            for c in cells(n) {
                assert_eq!(
                    mips.cell(n, c),
                    2,
                    "9 over 2, {rule:?} level {n} cell {c:?}"
                );
            }
        }
    }
    let two_over_nine = layered(2, 9);
    for (rule, top) in [(MipRule::Half, [2, 2, 2]), (MipRule::HalfVolume, [2, 9, 9])] {
        let mips = ChunkMips::build_with(&two_over_nine, rule);
        for n in 1..=3 {
            let top_z = (64 >> n) - 1;
            for c in cells(n) {
                let want = if c[2] == top_z { top[n - 1] } else { 9 };
                assert_eq!(
                    mips.cell(n, c),
                    want,
                    "2 over 9, {rule:?} level {n} cell {c:?}"
                );
            }
        }
    }
}

/// The boxed source's coarse path, with its shortcuts, equals the reduction of its full
/// detail under each rule, for boxes off every cell boundary and cut by the plane.
#[test]
fn the_plane_box_coarse_path_is_the_downsample() {
    let s = PlaneBoxSource::new(3)
        .with_box([3, -13, -5], [77, 50, 21], 5)
        .with_box([60, 40, 9], [131, 45, 140], 7);
    let mut checked = 0;
    for rule in RULES {
        for level in 1..=CLIP_LEVELS {
            for c in [[0, 0, 0], [0, -1, 0], [0, 0, -1], [0, -1, -1], [-1, 0, 0]] {
                let at = ClipCoord::new(level, c);
                let mut coarse = Chunk::default();
                let fill = s.coarse_chunk(at, rule, &mut coarse);
                let mut reference = Chunk::default();
                downsample_clip(at, rule, &s, &mut reference);
                let got = match fill {
                    ClipFill::Cells => ClipChunk::Cells(Box::new(coarse)),
                    ClipFill::Uniform(m) => ClipChunk::Uniform(m),
                    ClipFill::Unsupported => panic!("{at:?} unsupported"),
                };
                let reference = ClipChunk::Cells(Box::new(reference));
                for cell in cells(0) {
                    assert_eq!(
                        got.cell(cell),
                        reference.cell(cell),
                        "{rule:?} {at:?} {cell:?}"
                    );
                }
                checked += usize::from(matches!(fill, ClipFill::Cells));
            }
        }
    }
    // [-1, 0, 0] meets no box at any level; the other four meet one at every level.
    assert_eq!(checked, 3 * 3 * 4);
}

/// The cells a rule gives differ from another rule's where a cell is partly filled: one
/// voxel per level-1 cell is air to Half and HalfVolume and solid to AnySolid.
#[test]
fn the_rules_differ_on_a_sparse_cell() {
    let src = FnSource(|v: [i32; 3]| if v.iter().all(|c| c % 2 == 0) { 4 } else { AIR });
    let chunk = chunk_of(&src, [0, 0, 0]);
    let any = ChunkMips::build_with(&chunk, MipRule::AnySolid);
    for rule in [MipRule::Half, MipRule::HalfVolume] {
        let mips = ChunkMips::build_with(&chunk, rule);
        for n in 1..=3 {
            for c in cells(n) {
                assert_eq!(any.cell(n, c), 4);
                assert_eq!(mips.cell(n, c), AIR, "{rule:?} level {n} cell {c:?}");
            }
        }
    }
}

/// The two readings part on a partly filled level-2 cell (4 voxels on an edge, 8 level-1
/// children): by volume it keeps at least 32 of its 64 voxels, level by level at least 4 of
/// its children, each a level-1 cell with at least 4 of its 8 voxels.
#[test]
fn the_readings_count_differently() {
    let level2 = |src: &dyn Fn([i32; 3]) -> bool| {
        let c = chunk_of(
            &FnSource(|v: [i32; 3]| if src(v) { 6 } else { AIR }),
            [0, 0, 0],
        );
        [MipRule::Half, MipRule::HalfVolume]
            .map(|r| ChunkMips::build_with(&c, r).cell(2, [0, 0, 0]))
    };
    // A slab 2 voxels thick: 32 of 64 voxels, and its 4 lower children full.
    assert_eq!(level2(&|v| v[2] < 2), [6, 6]);
    // The slab less one voxel: 31 of 64 by volume, air; the child missing it keeps 7 of 8,
    // so level by level 4 children still hold.
    assert_eq!(level2(&|v| v[2] < 2 && v != [0, 0, 0]), [6, AIR]);
    // Three full children and five holding 3 voxels each: 24 + 15 = 39 of 64 by volume,
    // solid; level by level 3 of 8 children, air.
    let full = [[0, 0, 0], [1, 0, 0], [0, 1, 0]];
    let three = |v: [i32; 3]| {
        let (child, l) = (v.map(|c| c >> 1), v.map(|c| c & 1));
        full.contains(&child) || full.contains(&l)
    };
    assert_eq!(level2(&|v| v.iter().all(|&c| c < 4) && three(v)), [AIR, 6]);
}

/// `UniformSource` answers one material; a source with no coarse path answers `Unsupported`
/// and `generate_clip` inserts nothing for it.
#[test]
fn the_coarse_path_answers() {
    let at = ClipCoord::new(2, [5, -3, 1]);
    let mut out = Chunk::default();
    assert_eq!(
        UniformSource(4).coarse_chunk(at, MipRule::Half, &mut out),
        ClipFill::Uniform(4)
    );
    let plain = FnSource(|_: [i32; 3]| 4);
    assert_eq!(
        plain.coarse_chunk(at, MipRule::Half, &mut out),
        ClipFill::Unsupported
    );
    let w = World::new(&MaterialTable::new());
    let extent = ChunkExtent::new([0, 0, 0], [2, 2, 2]);
    assert_eq!(w.generate_clip(1, extent, MipRule::Half, &plain, 3), 0);
    assert!(w.clip_coords().is_empty());
    assert_eq!(
        w.generate_clip(3, extent, MipRule::Half, &UniformSource(4), 3),
        8
    );
    assert_eq!(
        w.clip(ClipCoord::new(3, [1, 1, 1])).as_deref(),
        Some(&ClipChunk::Uniform(4))
    );
    assert_eq!(w.clip(ClipCoord::new(2, [1, 1, 1])), None);
}

/// The world's clip chunks: inserted, listed level first in chunk order, removed; a clip
/// chunk's place in the full-chunk grid.
#[test]
fn the_world_holds_clip_chunks() {
    let w = World::new(&MaterialTable::new());
    for (level, c) in [
        (2, [0, 0, 0]),
        (1, [3, 0, 0]),
        (1, [-1, 5, 0]),
        (3, [-2, 0, 0]),
    ] {
        w.insert_clip(ClipCoord::new(level, c), Arc::new(ClipChunk::Uniform(AIR)));
    }
    let got: Vec<_> = w
        .clip_coords()
        .iter()
        .map(|a| (a.level, a.chunk.0))
        .collect();
    assert_eq!(
        got,
        [
            (1, [-1, 5, 0]),
            (1, [3, 0, 0]),
            (2, [0, 0, 0]),
            (3, [-2, 0, 0])
        ]
    );
    assert!(w.remove_clip(ClipCoord::new(1, [3, 0, 0])).is_some());
    assert!(w.remove_clip(ClipCoord::new(1, [3, 0, 0])).is_none());
    assert_eq!(w.clip_coords().len(), 3);
    // Clip chunks are not full chunks: the store and the LOD mips do not see them.
    assert!(w.store().is_empty());
    assert!(w.lod_coords().is_empty());

    let at = ClipCoord::of_chunk(3, ChunkCoord([-1, 8, 15]));
    assert_eq!(at, ClipCoord::new(3, [-1, 1, 1]));
    assert_eq!(at.span(), 512);
    assert_eq!(at.cell_edge(), 8);
    assert_eq!(at.min_voxel(), [-512, 512, 512]);
    assert_eq!(at.full_chunks(), ChunkExtent::new([-8, 8, 8], [0, 16, 16]));
}

/// `generate_clip` gives the same clip chunks on 1 and 7 threads.
#[test]
fn generate_clip_does_not_depend_on_the_thread_count() {
    let s = aligned_source();
    let extent = ChunkExtent::new([-1, -2, -1], [2, 1, 1]);
    let a = World::new(&MaterialTable::new());
    let b = World::new(&MaterialTable::new());
    assert_eq!(a.generate_clip(1, extent, MipRule::HalfVolume, &s, 1), 18);
    assert_eq!(b.generate_clip(1, extent, MipRule::HalfVolume, &s, 7), 18);
    assert_eq!(a.clip_coords(), b.clip_coords());
    for at in a.clip_coords() {
        assert_eq!(a.clip(at), b.clip(at), "{at:?}");
    }
}

/// The clip census counts a level's clip chunks by kind and the bricks of the `Cells` ones:
/// over level-1 clip chunks `[-1, 1)^3` of a plane with two 8 x 16 x 16 boxes at the origin,
/// the four under the plane are rock, three of the four over it air, and the one the boxes
/// meet holds cells, its brick 0 two materials (cells x 0 to 3 of 5, 4 to 7 of 6) and the
/// other 511 bricks air.
#[test]
fn the_clip_census_counts_kinds_and_bricks() {
    let s = PlaneBoxSource::new(3)
        .with_box([0, 0, 0], [8, 16, 16], 5)
        .with_box([8, 0, 0], [16, 16, 16], 6);
    let w = World::new(&MaterialTable::new());
    let extent = ChunkExtent::new([-1, -1, -1], [1, 1, 1]);
    assert_eq!(w.generate_clip(1, extent, MipRule::Half, &s, 2), 8);
    let [l1, l2, l3] = w.clip_census();
    assert_eq!((l1.uniform_air, l1.uniform_solid, l1.cells), (3, 4, 1));
    assert_eq!(l1.chunks(), 8);
    assert_eq!(l1.bricks.slots, 512);
    assert_eq!(l1.bricks.uniform, 511);
    assert_eq!(l1.bricks.full_by_materials, [0, 1, 0, 0, 0, 0]);
    assert_eq!(l2, ClipCensus::default());
    assert_eq!(l3, ClipCensus::default());
    let mut both = l1;
    both.merge(&l1);
    assert_eq!((both.cells, both.bricks.slots), (2, 1024));
}

#[test]
#[should_panic(expected = "clip level 4")]
fn a_clip_level_past_the_mips_panics() {
    ClipCoord::new(4, [0, 0, 0]);
}

/// The solid cells of each level 1 to 3 of `chunk`'s mips under `rule`, after asserting every
/// one holds `m`.
fn solid_cells(chunk: &Chunk, rule: MipRule, m: MaterialId) -> [usize; 3] {
    let mips = ChunkMips::build_with(chunk, rule);
    [1, 2, 3].map(|n| {
        cells(n)
            .filter(|&c| {
                let got = mips.cell(n, c);
                assert!(
                    got == AIR || got == m,
                    "{rule:?} level {n} cell {c:?}: {got}"
                );
                got != AIR
            })
            .count()
    })
}

/// A canopy block and a trunk in a chunk of air, counted cell by cell under both readings of
/// the half rule: a 24-voxel block aligned to the 2-voxel cells, the same block one voxel off,
/// and a radius-2 trunk 32 voxels tall. The expected counts are worked per axis (a cell's
/// solid children or voxels are the product of its axes' counts; a cell keeps at 4 of 8
/// children level by level, or half its `8^k` voxels by volume).
#[test]
fn half_rule_canopy_block_and_trunk() {
    const LEAF: MaterialId = 8;
    const BARK: MaterialId = 7;
    let block = |lo: i32| {
        FnSource(move |v: [i32; 3]| {
            if v.iter().all(|&c| (lo..lo + 24).contains(&c)) {
                LEAF
            } else {
                AIR
            }
        })
    };
    let aligned = chunk_of(&block(8), [0, 0, 0]);
    let shifted = chunk_of(&block(9), [0, 0, 0]);
    let trunk = chunk_of(
        &FnSource(|v: [i32; 3]| {
            let (dx, dy) = (v[0] - 32, v[1] - 32);
            if dx * dx + dy * dy <= 4 && (0..32).contains(&v[2]) {
                BARK
            } else {
                AIR
            }
        }),
        [0, 0, 0],
    );
    for rule in [MipRule::Half, MipRule::HalfVolume] {
        assert_eq!(
            solid_cells(&aligned, rule, LEAF),
            [1728, 216, 27],
            "{rule:?}"
        );
        assert_eq!(solid_cells(&trunk, rule, BARK), [48, 0, 0], "{rule:?}");
    }
    // 11^3 + 3 x 2 x 11^2 at level 1 under both; then 125 + 75 + 15 + 1 + 75 and 27 + 3 x 2 x 2
    // level by level, 5^3 + 3 x 25 + 3 x 5 and 3^3 by volume.
    assert_eq!(solid_cells(&shifted, MipRule::Half, LEAF), [2057, 291, 39]);
    assert_eq!(
        solid_cells(&shifted, MipRule::HalfVolume, LEAF),
        [2057, 215, 27]
    );
}
