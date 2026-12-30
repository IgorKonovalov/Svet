//! The far field's world half (ADR-0028): the half rule against the any-solid rule, the exposed layer, the source's coarse path and the world's clip chunks.

use svet_world::layout::Chunk;
use svet_world::lod::{
    CLIP_LEVELS, ChunkMips, ClipCensus, ClipChunk, ClipCoord, ClipFill, MipRule, PlaneBoxSource,
    downsample_clip,
};

use svet_world::*;

const RULES: [MipRule; 2] = [MipRule::AnySolid, MipRule::Half];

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

/// The plane with two boxes whose faces lie on multiples of 32 voxels, so every cell boundary
/// of levels 1 to 5 is aligned with every surface.
fn aligned_source() -> PlaneBoxSource {
    PlaneBoxSource::new(3)
        .with_box([32, -32, 0], [128, 64, 96], 5)
        .with_box([96, 0, 64], [160, 32, 96], 7)
}

/// The half rule and any-solid agree where every cell is wholly one material: on
/// full chunks' mips (a plane at local z = 32 and the boxed source's chunks), and on the clip
/// chunks the boxed source's coarse path gives at levels 1 to 5, where every cell holds the
/// material of its voxels.
#[test]
fn half_rule_matches_on_aligned_planes() {
    let plane32 = FnSource(|v: [i32; 3]| if v[2] < 32 { 3 } else { AIR });
    let boxed = aligned_source();
    let mut chunks = vec![chunk_of(&plane32, [0, 0, 0])];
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
    }
    let plane_mips = ChunkMips::build_with(&chunks[0], MipRule::Half);
    for n in 1..=usize::from(CLIP_LEVELS) {
        for c in cells(n) {
            let want = if c[2] < 32 >> n { 3 } else { AIR };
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
    assert_eq!(coords.len(), usize::from(CLIP_LEVELS) * 8);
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
            ClipChunk::Uploaded { .. } => unreachable!("unreleased generate_clip fixture"),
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
    assert_eq!(kinds, [30, 10]);
}

/// A chunk of air above local z = 32, material 9 in the layer z = 31 and material 2 below:
/// every cell of the top solid layer of levels 1 to 3 holds 9 under the half rule, where the any-solid majority ties four 9 children against four 2 children to
/// the lower id.
#[test]
fn half_rule_keeps_the_exposed_layer() {
    let src = FnSource(|v: [i32; 3]| match v[2] {
        32.. => AIR,
        31 => 9,
        _ => 2,
    });
    let chunk = chunk_of(&src, [0, 0, 0]);
    let mips = ChunkMips::build_with(&chunk, MipRule::Half);
    for n in 1..=3 {
        let top = (32 >> n) - 1;
        for c in cells(n) {
            let want = match c[2] {
                z if z > top => AIR,
                z if z == top => 9,
                _ => 2,
            };
            assert_eq!(mips.cell(n, c), want, "level {n} cell {c:?}");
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
/// to 3 is 2. Material 2 over 9: the top layer's cells are 2 at levels 1 to 3 (4 against 4 at
/// every level); every other cell is 9.
#[test]
fn a_top_layer_on_the_chunk_face_takes_the_plain_majority() {
    let layered = |top: MaterialId, below: MaterialId| {
        chunk_of(
            &FnSource(move |v: [i32; 3]| if v[2] == 63 { top } else { below }),
            [0, 0, 0],
        )
    };
    let nine_over_two = layered(9, 2);
    let mips = ChunkMips::build_with(&nine_over_two, MipRule::Half);
    for n in 1..=3 {
        for c in cells(n) {
            assert_eq!(mips.cell(n, c), 2, "9 over 2, level {n} cell {c:?}");
        }
    }
    let two_over_nine = layered(2, 9);
    let mips = ChunkMips::build_with(&two_over_nine, MipRule::Half);
    for n in 1..=3 {
        let top_z = (64 >> n) - 1;
        for c in cells(n) {
            let want = if c[2] == top_z { 2 } else { 9 };
            assert_eq!(mips.cell(n, c), want, "2 over 9, level {n} cell {c:?}");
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
    assert_eq!(checked, 2 * usize::from(CLIP_LEVELS) * 4);
}

/// The cells a rule gives differ from another rule's where a cell is partly filled: one
/// voxel per level-1 cell is air to Half and solid to AnySolid.
#[test]
fn the_rules_differ_on_a_sparse_cell() {
    let src = FnSource(|v: [i32; 3]| if v.iter().all(|c| c % 2 == 0) { 4 } else { AIR });
    let chunk = chunk_of(&src, [0, 0, 0]);
    let any = ChunkMips::build_with(&chunk, MipRule::AnySolid);
    let mips = ChunkMips::build_with(&chunk, MipRule::Half);
    for n in 1..=3 {
        for c in cells(n) {
            assert_eq!(any.cell(n, c), 4);
            assert_eq!(mips.cell(n, c), AIR, "level {n} cell {c:?}");
        }
    }
}

/// The half rule counts a partly filled level-2 cell (4 voxels on an edge, 8 level-1 children)
/// level by level: solid with at least 4 of its children, each a level-1 cell with at least 4
/// of its 8 voxels, whatever its voxel count.
#[test]
fn the_half_rule_counts_children_not_voxels() {
    let level2 = |src: &dyn Fn([i32; 3]) -> bool| {
        let c = chunk_of(
            &FnSource(|v: [i32; 3]| if src(v) { 6 } else { AIR }),
            [0, 0, 0],
        );
        ChunkMips::build_with(&c, MipRule::Half).cell(2, [0, 0, 0])
    };
    // A slab 2 voxels thick: 32 of 64 voxels, and its 4 lower children full.
    assert_eq!(level2(&|v| v[2] < 2), 6);
    // The slab less one voxel: 31 of 64 voxels; the child missing it keeps 7 of 8, so 4
    // children still hold.
    assert_eq!(level2(&|v| v[2] < 2 && v != [0, 0, 0]), 6);
    // Three full children and five holding 3 voxels each: 24 + 15 = 39 of 64 voxels, but 3 of
    // 8 children, air.
    let full = [[0, 0, 0], [1, 0, 0], [0, 1, 0]];
    let three = |v: [i32; 3]| {
        let (child, l) = (v.map(|c| c >> 1), v.map(|c| c & 1));
        full.contains(&child) || full.contains(&l)
    };
    assert_eq!(level2(&|v| v.iter().all(|&c| c < 4) && three(v)), AIR);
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

/// `generate_clip` gives the same clip chunks on 1 and 7 threads.
#[test]
fn generate_clip_does_not_depend_on_the_thread_count() {
    let s = aligned_source();
    let extent = ChunkExtent::new([-1, -2, -1], [2, 1, 1]);
    let a = World::new(&MaterialTable::new());
    let b = World::new(&MaterialTable::new());
    assert_eq!(a.generate_clip(1, extent, MipRule::Half, &s, 1), 18);
    assert_eq!(b.generate_clip(1, extent, MipRule::Half, &s, 7), 18);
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
    let [l1, l2, l3, l4, l5] = w.clip_census();
    assert_eq!((l1.uniform_air, l1.uniform_solid, l1.cells), (3, 4, 1));
    assert_eq!(l1.chunks(), 8);
    assert_eq!(l1.bricks.slots, 512);
    assert_eq!(l1.bricks.uniform, 511);
    assert_eq!(l1.bricks.full_by_materials, [0, 1, 0, 0, 0, 0]);
    assert_eq!(l2, ClipCensus::default());
    assert_eq!(l3, ClipCensus::default());
    assert_eq!(l4, ClipCensus::default());
    assert_eq!(l5, ClipCensus::default());
    let mut both = l1;
    both.merge(&l1);
    assert_eq!((both.cells, both.bricks.slots), (2, 1024));
}

#[test]
#[should_panic(expected = "clip level 6")]
fn a_clip_level_past_the_mips_panics() {
    ClipCoord::new(6, [0, 0, 0]);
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

/// A canopy block and a trunk in a chunk of air, counted cell by cell under the half rule: a
/// 24-voxel block aligned to the 2-voxel cells, the same block one voxel off, and a radius-2
/// trunk 32 voxels tall. The expected counts are worked per axis (a cell's solid children are
/// the product of its axes' counts; a cell keeps at 4 of 8 children).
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
    assert_eq!(solid_cells(&aligned, MipRule::Half, LEAF), [1728, 216, 27]);
    assert_eq!(solid_cells(&trunk, MipRule::Half, BARK), [48, 0, 0]);
    // 11^3 + 3 x 2 x 11^2 at level 1; then 125 + 75 + 15 + 1 + 75 and 27 + 3 x 2 x 2.
    assert_eq!(solid_cells(&shifted, MipRule::Half, LEAF), [2057, 291, 39]);
}

/// The cells a level of `cells` holds that are not air.
fn solid(cells: &[MaterialId]) -> usize {
    cells.iter().filter(|&&m| m != AIR).count()
}

/// The porous rule (ADR-0114) keeps a full cell and drops an empty one: a 16³ cube of one
/// material reduces to 512, 64 and 8 solid cells of that material; an empty one to none.
#[test]
fn the_porous_rule_keeps_a_solid_cube_and_an_empty_one() {
    let full = lod::cube_levels(&[7; 16 * 16 * 16], 16, MipRule::Porous);
    assert_eq!(full.each_ref().map(|l| solid(l)), [512, 64, 8]);
    assert!(full.iter().flatten().all(|&m| m == 7));
    let empty = lod::cube_levels(&[AIR; 16 * 16 * 16], 16, MipRule::Porous);
    assert_eq!(empty.each_ref().map(|l| solid(l)), [0, 0, 0]);
}

/// A 32³ cube kept at 96 of 256 by a hash with its own salt, the cube the porous rule's
/// vector reduces (`mip_vectors.rs`).
fn porous_sample() -> Vec<MaterialId> {
    (0..32 * 32 * 32)
        .map(|i| {
            let p = [i % 32, i / 32 % 32, i / 1024];
            if svet_world::hash::hash3(0x5A17, p) % 256 < 96 {
                4
            } else {
                AIR
            }
        })
        .collect()
}

/// The porous rule keeps the share of solid to air: of the sample's cells, level 1 holds
/// 1376 to 1696 (1536 expected), level 2 135 to 249 (192), level 3 4 to 44 (24), five
/// standard deviations each side. The counts print for the vector.
#[test]
fn the_porous_rule_keeps_the_share() {
    let levels = lod::cube_levels(&porous_sample(), 32, MipRule::Porous);
    let n = levels.each_ref().map(|l| solid(l));
    println!("porous counts {n:?}");
    assert!((1376..=1696).contains(&n[0]), "{n:?}");
    assert!((135..=249).contains(&n[1]), "{n:?}");
    assert!((4..=44).contains(&n[2]), "{n:?}");
}

/// Plan 0201 Phase 1: `ChunkMips` reduces `64^3` chunks across levels `1..=5` (`32^3..2^3`
/// cells), `ClipChunk::patch` writes disjoint `4^3` (L4) and `2^3` (L5) sub-brick regions
/// byte-identically to `downsample_clip`, and `FarCopy::build` + `StampedSource` populate all
/// 5 coarse levels.
#[test]
fn five_level_mips_sub_brick_patch_far_copy_and_stamped_source() {
    use svet_world::plant::FarCopy;

    // 1. ChunkMips reduces a 64^3 chunk across levels 1..=5 (`32^3..2^3`).
    let s = PlaneBoxSource::new(3)
        .with_box([0, 0, 0], [32, 32, 32], 5)
        .with_box([32, 0, 0], [64, 64, 64], 6);
    let mut full_ch = Chunk::default();
    s.chunk(ChunkCoord([0, 0, 0]), &mut full_ch);
    for rule in [MipRule::AnySolid, MipRule::Half, MipRule::Porous] {
        let mips = ChunkMips::build_with(&full_ch, rule);
        for level in 1..=5usize {
            let expected_bricks = lod::MIP_BRICKS[level - 1];
            assert_eq!(
                mips.level(level).len(),
                expected_bricks,
                "{rule:?} level {level}"
            );
            let edge = CHUNK_EDGE >> level;
            let mut non_air = 0usize;
            for z in 0..edge {
                for y in 0..edge {
                    for x in 0..edge {
                        if mips.cell(level, [x, y, z]) != AIR {
                            non_air += 1;
                        }
                    }
                }
            }
            assert!(
                non_air > 0,
                "{rule:?} level {level} should have solid cells"
            );
        }
        // Uniform chunks collapse cleanly at L4 and L5 too.
        let uni = ChunkMips::build_with(&Chunk::uniform(7), rule);
        for level in 1..=5usize {
            let edge = CHUNK_EDGE >> level;
            assert_eq!(uni.cell(level, [0, 0, 0]), 7);
            assert_eq!(uni.cell(level, [edge - 1, edge - 1, edge - 1]), 7);
        }
    }

    // 2. Disjoint sub-brick `ClipChunk::patch` at L4 (`4^3`) and L5 (`2^3`) matches
    //    `PlaneBoxSource::coarse_chunk` (exact `downsample_clip` over full chunks) byte-for-byte.
    let box_src = PlaneBoxSource::new(2)
        .with_box([0, 0, 0], [64, 64, 48], 5)
        .with_box([64, 0, 0], [128, 64, 32], 6)
        .with_box([0, 64, 0], [64, 128, 64], 7)
        .with_box([128, 128, 0], [192, 192, 48], 8);
    let patched_fulls = [
        ChunkCoord([0, 0, 0]),
        ChunkCoord([1, 0, 0]),
        ChunkCoord([0, 1, 0]),
        ChunkCoord([2, 2, 0]),
    ];
    for level in [4u8, 5u8] {
        let at = ClipCoord::new(level, [0, 0, 0]);
        let mut expected = Chunk::default();
        assert_eq!(
            box_src.coarse_chunk(at, MipRule::Half, &mut expected),
            ClipFill::Cells
        );
        let mut patched = ClipChunk::Uniform(AIR);
        for full in patched_fulls {
            let mut ch = Chunk::default();
            box_src.chunk(full, &mut ch);
            let mips = ChunkMips::build_with(&ch, MipRule::Half);
            patched.patch(at, full, &mips);
        }
        let ClipChunk::Cells(got) = patched else {
            panic!("patched L{level} clip chunk must be Cells");
        };
        assert_eq!(
            *got, expected,
            "L{level} disjoint sub-brick ClipChunk::patch must equal coarse_chunk/downsample_clip"
        );
    }

    // 3. `FarCopy::build` populates all 5 levels on a 64^3 solid prefab under `Porous` and `Half`.
    let big = Prefab::from_fn([48, 48, 64], |[x, y, z]| {
        if (x as i32 - 24).abs() <= 16 && (y as i32 - 24).abs() <= 16 && z < 60 {
            Some(9)
        } else {
            None
        }
    });
    for rule in [MipRule::Half, MipRule::Porous] {
        let copies = FarCopy::build(&big, [24, 24, 0], rule);
        for (i, c) in copies.iter().enumerate() {
            assert!(
                c.is_some(),
                "FarCopy::build({rule:?}) missing level {}",
                i + 1
            );
        }
    }

    // 4. `StampedSource` populates all 5 coarse levels cleanly.
    let stamped = StampedSource::new(
        PlaneBoxSource::new(1),
        vec![(
            std::sync::Arc::new(big),
            VoxelCoord([0, 0, 0]),
            Rot::IDENTITY,
        )],
    );
    for level in 1..=CLIP_LEVELS {
        let at = ClipCoord::new(level, [0, 0, 0]);
        let mut out = Chunk::default();
        assert_eq!(
            stamped.coarse_chunk(at, MipRule::Half, &mut out),
            ClipFill::Cells,
            "StampedSource level {level} must produce Cells"
        );
        let clip = ClipChunk::Cells(Box::new(out));
        let core = [24 >> level, 24 >> level, 16 >> level];
        assert_eq!(
            clip.cell(core),
            9,
            "StampedSource level {level} cell {core:?} must hold stamped material"
        );
    }
}

/// Plan 0202 Phase 1: `WorldSource::macro_surface` defaults to `None` on bounded/uniform sources
/// (`UniformSource`, `FnSource`), forwards through `StampedSource`, `PlantedSource` and
/// `DecoratedSource`, and attaches cleanly to `World` via `Streamer::poll`.
#[test]
fn macro_surface_defaults_to_none_and_forwards_through_wrappers() {
    use svet_world::decorate::{DecoratedSource, Decoration, Neighborhood};
    use svet_world::plant::{Item, Plant, PlantedSource, Planting};

    assert_eq!(UniformSource(1).macro_surface([0, 0], 160), None);
    let fn_src = FnSource(|v: [i32; 3]| if v[2] < 0 { 1 } else { AIR });
    assert_eq!(fn_src.macro_surface([0, 0], 160), None);

    #[derive(Clone, Copy)]
    struct MacroRidge;
    impl WorldSource for MacroRidge {
        fn chunk(&self, _coord: ChunkCoord, _out: &mut Chunk) {}
        fn macro_surface(&self, xy: [i32; 2], _cell_voxels: i32) -> Option<MacroSurface> {
            let z = 120 + (xy[0] / 32) - (xy[1] / 64);
            let liquid = (z < 100).then_some((100, 9));
            Some(MacroSurface {
                solid_z: z,
                material: 3,
                liquid,
            })
        }
    }

    struct EmptyPlanting;
    impl Planting for EmptyPlanting {
        fn items(&self) -> &[Item] {
            &[]
        }
        fn plants_near(&self, _xy_min: [i32; 2], _xy_max: [i32; 2], _out: &mut Vec<Plant>) {}
    }

    struct IdentityDeco;
    impl Decoration for IdentityDeco {
        const REACH: u8 = 1;
        const ANCHORS: bool = false;
        fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
            n.material()
        }
    }

    let stamped = StampedSource::new(MacroRidge, Vec::new());
    let planted = PlantedSource::new(stamped, EmptyPlanting);
    let decorated = DecoratedSource::new(planted, IdentityDeco, 7);

    for xy in [[0, 0], [320, -640], [-1024, 2048]] {
        let want = MacroRidge.macro_surface(xy, 160);
        assert!(want.is_some());
        assert_eq!(decorated.macro_surface(xy, 160), want);
    }

    // Streamer attaches `macro_surface` to `World` on poll.
    let mut table = MaterialTable::new();
    table.push(Material::named("rock"));
    let world = World::new(&table);
    let (_writer, mut residency) = world.into_writer();
    assert_eq!(residency.world().macro_surface([0, 0], 160), None);
    let cfg = StreamConfig {
        residency: stream::Residency {
            r_full: 1,
            r_lod: 1,
            hysteresis: 0,
            clip: None,
        },
        workers: 1,
        persist: persist::PersistConfig::default(),
    };
    let mut streamer = Streamer::new(std::sync::Arc::new(decorated), cfg);
    let _ = streamer.poll(&mut residency);
    assert_eq!(
        residency.world().macro_surface([-1024, 2048], 160),
        MacroRidge.macro_surface([-1024, 2048], 160)
    );
    assert!(residency.world().macro_surface_epoch() >= 1);
}

fn terraced_hills_source() -> PlaneBoxSource {
    let mut s = PlaneBoxSource::new(3);
    for ix in -1..=1i32 {
        for iy in -1..=1i32 {
            let h = 16 + ((ix * 13 + iy * 7).rem_euclid(5)) * 20;
            let lo = [ix * 96 - 32, iy * 96 - 32, 0];
            let hi = [lo[0] + 72, lo[1] + 72, h];
            let mat = 4 + ((ix + iy).rem_euclid(3) as MaterialId);
            s = s.with_box(lo, hi, mat);
        }
    }
    s
}

#[test]
fn release_clean_clips_compacts_unedited_cells_by_over_85_percent_and_guards_edit_races() {
    use svet_world::lod::ClipResidency;

    let mut table = MaterialTable::new();
    for name in ["a", "b", "rock", "m4", "m5", "m6"] {
        table.push(Material::named(name));
    }
    let source = std::sync::Arc::new(terraced_hills_source());
    let cfg = StreamConfig {
        residency: stream::Residency {
            r_full: 1,
            r_lod: 1,
            hysteresis: 1,
            clip: Some(ClipResidency {
                levels: CLIP_LEVELS,
                r_clip: 2,
                r_clip_inner: Some(2),
                hysteresis: 1,
                rule: MipRule::Half,
            }),
        },
        workers: 2,
        persist: persist::PersistConfig::default(),
    };
    let (_writer, mut residency) = World::new(&table).into_writer();
    let world = std::sync::Arc::clone(residency.world());
    let mut streamer = Streamer::new(std::sync::Arc::clone(&source), cfg.clone());
    streamer.update(&[VoxelCoord([32, 32, 32])]);
    streamer.wait_idle(&mut residency);

    let cells_before = world.clip_cells_count();
    let heap_before = world.clips_heap_bytes();
    assert!(
        cells_before >= 12,
        "mixed terrain fixture must produce many Cells clips, got {cells_before}"
    );

    let uploaded_all: Vec<(ClipCoord, u64)> = world
        .clip_coords()
        .into_iter()
        .filter_map(|at| world.clip_with_generation(at).map(|(_, g)| (at, g)))
        .collect();

    // Clean release compacts 100% of unedited `ClipChunk::Cells` and cuts heap bytes by >= 85%.
    let released = world.release_clean_clips(&uploaded_all);
    assert_eq!(released, cells_before);
    assert_eq!(world.clip_cells_count(), 0);
    let heap_after = world.clips_heap_bytes();
    assert!(
        heap_after * 100 <= heap_before * 15,
        "World::clips heap bytes must drop by >= 85%: before={heap_before} after={heap_after}"
    );
    let census = world.clip_census();
    let total_uploaded: u64 = census.iter().map(|c| c.uploaded).sum();
    let total_cells: u64 = census.iter().map(|c| c.cells).sum();
    assert_eq!(total_uploaded, cells_before as u64);
    assert_eq!(total_cells, 0);

    // Race guard: snapshot `(at, pre_edit_gen)` on a settled world, then apply `WorldWriter::apply`
    // + `Streamer::note_edits` before overlay workers run and before `release_clean_clips` fires.
    let (mut race_writer, mut race_res) = World::new(&table).into_writer();
    let race_world = std::sync::Arc::clone(race_writer.world());
    let mut race_streamer = Streamer::new(std::sync::Arc::clone(&source), cfg);
    race_streamer.update(&[VoxelCoord([32, 32, 32])]);
    race_streamer.wait_idle(&mut race_res);
    let race_chunk = ChunkCoord([0, 0, 0]);
    let race_l1 = ClipCoord::of_chunk(1, race_chunk);
    assert!(matches!(
        race_world.clip(race_l1).unwrap().as_ref(),
        ClipChunk::Cells(_)
    ));
    let stale_uploaded: Vec<(ClipCoord, u64)> = race_world
        .clip_coords()
        .into_iter()
        .filter_map(|at| race_world.clip_with_generation(at).map(|(_, g)| (at, g)))
        .collect();

    let carved = race_writer
        .apply(&EditOp::sphere(
            Fixed3::voxels([24, 24, 16]),
            6 * FIXED_ONE,
            Mode::Carve,
        ))
        .expect("carve succeeds");
    assert!(carved.touched.contains(&race_chunk));
    // `note_edits` marks covering L1..L5 clips dirty immediately before workers run.
    race_streamer.note_edits(&race_world, &carved.touched);
    let _ = race_world.release_clean_clips(&stale_uploaded);
    for level in 1..=CLIP_LEVELS {
        let cov = ClipCoord::of_chunk(level, race_chunk);
        assert!(
            !matches!(
                race_world.clip(cov).unwrap().as_ref(),
                ClipChunk::Uploaded { .. }
            ),
            "stale pre-edit generation must never compact edit-touched {cov:?}"
        );
    }
}

#[test]
fn carve_and_stamp_on_compacted_l1_to_l5_clips_match_uncompacted_control_bit_for_bit() {
    use svet_world::lod::ClipResidency;

    let mut table = MaterialTable::new();
    for name in ["a", "b", "rock", "m4", "m5", "m6"] {
        table.push(Material::named(name));
    }
    let source = std::sync::Arc::new(terraced_hills_source());
    let make_arm = || {
        let (writer, mut residency) = World::new(&table).into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let cfg = StreamConfig {
            residency: stream::Residency {
                r_full: 2,
                r_lod: 2,
                hysteresis: 1,
                clip: Some(ClipResidency {
                    levels: CLIP_LEVELS,
                    r_clip: 2,
                    r_clip_inner: Some(2),
                    hysteresis: 1,
                    rule: MipRule::Half,
                }),
            },
            workers: 2,
            persist: persist::PersistConfig::default(),
        };
        let mut streamer = Streamer::new(std::sync::Arc::clone(&source), cfg);
        streamer.update(&[VoxelCoord([32, 32, 32])]);
        streamer.wait_idle(&mut residency);
        (writer, residency, world, streamer)
    };

    let (mut w_comp, mut r_comp, world_comp, mut s_comp) = make_arm();
    let (mut w_ctrl, mut r_ctrl, world_ctrl, mut s_ctrl) = make_arm();

    let to_release: Vec<(ClipCoord, u64)> = world_comp
        .clip_coords()
        .into_iter()
        .filter_map(|at| world_comp.clip_with_generation(at).map(|(_, g)| (at, g)))
        .collect();
    assert!(world_comp.release_clean_clips(&to_release) > 0);
    assert_eq!(world_comp.clip_cells_count(), 0);
    assert!(world_ctrl.clip_cells_count() > 0);

    // Apply both a carve and a prefab stamp inside `[0, 0, 0]`, touching covering L1..L5 clips.
    let pillar = Prefab::uniform([12, 12, 12], 6);

    for (writer, streamer, residency, world) in [
        (&mut w_comp, &mut s_comp, &mut r_comp, &world_comp),
        (&mut w_ctrl, &mut s_ctrl, &mut r_ctrl, &world_ctrl),
    ] {
        let e1 = writer
            .apply(&EditOp::sphere(
                Fixed3::voxels([20, 20, 12]),
                10 * FIXED_ONE,
                Mode::Carve,
            ))
            .unwrap();
        streamer.note_edits(world, &e1.touched);
        let e2 = writer.stamp(&pillar, [36, 36, 20], Rot::IDENTITY).unwrap();
        streamer.note_edits(world, &e2.touched);
        streamer.wait_idle(residency);
    }

    let mut dirty_coords = std::collections::BTreeSet::new();
    for level in 1..=CLIP_LEVELS {
        dirty_coords.insert(ClipCoord::of_chunk(level, ChunkCoord([0, 0, 0])));
    }
    for &at in &dirty_coords {
        let got = world_comp.clip(at).expect("patched clip resident");
        let want = world_ctrl.clip(at).expect("control clip resident");
        assert!(
            matches!(got.as_ref(), ClipChunk::Cells(_)),
            "{at:?} must hold regenerated+patched Cells"
        );
        assert_eq!(
            got, want,
            "{at:?}: regenerated+patched clip differs from uncompacted control"
        );
    }
    // Every unedited coordinate remains compacted (`0` extra `Cells` retained).
    assert_eq!(world_comp.clip_cells_count(), dirty_coords.len());
}
