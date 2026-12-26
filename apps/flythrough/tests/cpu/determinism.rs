//! The cross-platform determinism vector (`nfr.md` §6): a fixed cave, a fixed op list, one
//! hash over the voxels and every result, and a second over the mips of the edited chunks.
//! CI runs it on Linux and Windows; the constants were blessed on Linux and a mismatch on
//! either arm is a defect in an integer path.

use flythrough::cave::{CaveSource, SHELL};
use flythrough::cave_materials;
use svet_world::hash::Fnv1a;
use svet_world::layout::{BRICK_VOXELS, Chunk};
use svet_world::lod::{ClipCoord, ClipFill};
use svet_world::*;

use flythrough::test_support::vectors;
use vectors::{hash_result, vector_ops};

fn extent() -> ChunkExtent {
    ChunkExtent::new([0, 0, 0], [4, 4, 4])
}

fn generate(seed: u64) -> World {
    World::generate(
        extent(),
        &CaveSource::new(seed, extent()),
        &cave_materials(),
    )
}

#[test]
fn determinism_vector() {
    let (mut writer, _residency) = generate(0x5EED_0001).into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut h = Fnv1a::default();
    h.write(&world.voxel_hash().to_le_bytes());
    let ops = vector_ops(&world);
    assert_eq!(ops.len(), 24);
    let mut results = Vec::new();
    for op in &ops {
        let r = writer.apply(op);
        hash_result(&mut h, &r);
        results.push(r);
    }
    h.write(&world.voxel_hash().to_le_bytes());

    // The vector exercises what it claims to.
    assert_eq!(
        results[16],
        Err(EditError::NotResident(ChunkCoord([4, 1, 1])))
    );
    assert_eq!(results.iter().filter(|r| r.is_err()).count(), 1);
    assert_eq!(world.material_at([1, 64, 64]), Some(SHELL));
    assert_eq!(world.material_at([2, 64, 64]), Some(AIR));
    assert_eq!(world.material_at([254, 200, 200]), Some(1));
    assert_eq!(world.material_at([255, 200, 200]), Some(SHELL));
    let changed = results
        .iter()
        .filter(|r| matches!(r, Ok(r) if !r.changed_from.is_empty()))
        .count();
    assert!(changed >= 18, "{changed} ops changed something");

    // Blessed on Linux x86_64. Never loosened to make another arm pass.
    assert_eq!(h.finish(), 0x2b6b_6a0d_1f9b_8d75);

    // The mips of every chunk of the edited world (`World::mips_hash`), the LOD-only tier's
    // contents. Blessed on Linux x86_64, asserted on every arm.
    let mips = world.mips_hash();
    println!("mips hash {mips:#018x}");
    assert_eq!(mips, 0x6cc1_4fda_4b7f_5188);
}

/// The vector's ops pushed to an op log (one per tick), the log's bytes.
fn vector_log(world: &World) -> OpLog {
    let mut log = OpLog::new();
    for (tick, op) in vector_ops(world).into_iter().enumerate() {
        log.push(tick as u64, op);
    }
    log
}

/// The vector through the log: encoded, decoded and replayed on a fresh world, the results
/// and voxels hash to the vector's constant, and the log's bytes hash to their own.
#[test]
fn determinism_vector_replays_from_its_log_bytes() {
    let (mut live_writer, _residency) = generate(0x5EED_0001).into_writer();
    let live = std::sync::Arc::clone(live_writer.world());
    let log = vector_log(&live);
    assert_eq!(log.len(), 24);
    let direct: Vec<_> = vector_ops(&live)
        .iter()
        .map(|op| live_writer.apply(op))
        .collect();

    let bytes = log.encode();
    let mut lh = Fnv1a::default();
    lh.write(&bytes);
    println!("op log bytes {} hash {:#018x}", bytes.len(), lh.finish());
    // Blessed on Linux x86_64, asserted on every arm.
    assert_eq!(lh.finish(), OP_LOG_HASH);

    let decoded = OpLog::decode(&bytes).unwrap();
    assert_eq!(decoded, log);
    let (mut writer, _residency) = generate(0x5EED_0001).into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut h = Fnv1a::default();
    h.write(&world.voxel_hash().to_le_bytes());
    let results: Vec<_> = writer
        .replay(&decoded, &PrefabRegistry::new())
        .into_iter()
        .map(|r| r.map(|r| r.edit_result()))
        .collect();
    assert_eq!(results.len(), 24);
    for r in &results {
        hash_result(&mut h, r);
    }
    h.write(&world.voxel_hash().to_le_bytes());
    assert_eq!(results, direct);
    assert_eq!(
        results[16],
        Err(EditError::NotResident(ChunkCoord([4, 1, 1])))
    );
    assert_eq!(h.finish(), 0x2b6b_6a0d_1f9b_8d75);
}

/// The FNV-1a 64 of the vector's encoded op log (ticks 0 to 23, seqs 0 to 23, 1446 bytes).
const OP_LOG_HASH: u64 = 0x5ac8_737d_db0f_ccec;

/// Bytes of one op entry, counted from the op's shape and mode rather than the encoder.
fn entry_len(op: &EditOp) -> usize {
    let mode = match op.mode {
        Mode::Carve => 0,
        Mode::Fill(_) => 2,
        Mode::Replace { .. } => 4,
    };
    let shape = match op.shape {
        Shape::Sphere { .. } => 4 * 8,
        Shape::Box_ { .. } => 6 * 8,
        Shape::Capsule { .. } => 7 * 8,
    };
    8 + 4 + 1 + 1 + mode + 1 + shape
}

#[test]
fn determinism_vector_log_file_round_trips() {
    let world = generate(0x5EED_0001);
    let file = LogFile {
        seed: 0x5EED_0001,
        source_version: 1,
        extent: extent(),
        ops: vector_log(&world),
        inputs: InputLog::new(),
        prefabs: PrefabRegistry::new(),
        materials: Vec::new(),
    };
    let mut bytes = Vec::new();
    file.write_to(&mut bytes).unwrap();
    let expected: usize = vector_ops(&world).iter().map(entry_len).sum();
    // The fixed header, then an empty prefab table's count and an empty material table's count.
    assert_eq!(bytes.len(), 60 + 4 + 4 + expected);
    assert_eq!(LogFile::read_from(&mut bytes.as_slice()), Ok(file));
}

#[test]
fn same_seed_same_bytes_and_seeds_differ() {
    let chunk = |seed, c: [i32; 3]| {
        let mut out = Chunk::default();
        CaveSource::new(seed, extent()).chunk(ChunkCoord(c), &mut out);
        out
    };
    let coords = [[0, 0, 0], [1, 2, 3], [2, 2, 2], [3, 0, 1]];
    for c in coords {
        assert_eq!(chunk(1, c), chunk(1, c));
    }
    assert!(coords.iter().any(|&c| chunk(1, c) != chunk(2, c)));
}

/// The unbounded cave is the bounded cave's noise without shell or extent: chunks away from
/// both caves' shells and spawn pockets are byte-identical, and each is a pure function of
/// the seed and coordinate.
#[test]
fn the_unbounded_cave_matches_the_bounded_one_in_the_interior() {
    let bounded = CaveSource::new(0x5EED_0001, ChunkExtent::new([0, 0, 0], [8, 8, 8]));
    let open = CaveSource::unbounded(0x5EED_0001);
    let chunk = |s: &CaveSource, c: [i32; 3]| {
        let mut out = Chunk::default();
        s.chunk(ChunkCoord(c), &mut out);
        out
    };
    for c in [[1, 1, 1], [2, 5, 1], [6, 6, 6]] {
        assert_eq!(chunk(&open, c), chunk(&bounded, c), "{c:?}");
        assert_eq!(chunk(&open, c), chunk(&open, c));
    }
    // Far outside any extent the unbounded cave still has rock and air, and no shell.
    let far = chunk(&open, [-300, 41, 7]);
    let mut seen = std::collections::BTreeSet::new();
    for b in far.bricks() {
        for i in 0..BRICK_VOXELS {
            seen.insert(b.get(i));
        }
    }
    assert!(seen.contains(&AIR) && !seen.contains(&SHELL), "{seen:?}");
}

/// The castle's vector: FNV-1a 64 over its encoded `.vox` bytes, and the voxel hash of the
/// 1100 chunks its box meets (x 2..=11, y -5..=5, z -2..=7) generated from the hall of seed 1
/// with the castle stamped over it, under the castle's table. Blessed on Linux.
#[test]
fn castle_vector() {
    use flythrough::castle;
    let file = castle::castle_vox();
    let bytes = svet_assets::encode(&file);
    let mut h = Fnv1a::default();
    h.write(&bytes);
    let vox = h.finish();
    let placements = castle::castle_prefabs(&file).expect("every index is mapped");
    drop(file);
    let source = flythrough::hall_castle_source(1, placements);
    let table = flythrough::castle_materials(&cave_materials());
    let world = World::generate(ChunkExtent::new([2, -5, -2], [12, 6, 8]), &source, &table);
    let voxels = world.voxel_hash();
    println!(
        "castle vector: vox 0x{vox:016x} ({} B), voxels 0x{voxels:016x}",
        bytes.len()
    );
    assert_eq!(vox, CASTLE_VOX_HASH);
    assert_eq!(voxels, CASTLE_VOXEL_HASH);
}

/// The castle on the hills of seed 1 (`--source outdoor --castle`, `castle::Site::hills`, the
/// crusader fortress): the voxel hash of each of the eight chunks around the outer gate's
/// threshold (x one west of it and
/// its own, y its own and one north, z one under it and its own), in extent order, generated
/// under `--source outdoor --castle`'s table from the castle's tiles that meet them, the tiles
/// built on 1 and on 4 threads to the same bytes and the same chunks. Blessed on Linux.
#[test]
fn castle_outdoor_vector() {
    use flythrough::castle;
    use flythrough::outdoor::OutdoorSource;
    let hills = OutdoorSource::new(1);
    let site = castle::Site::hills(|x, y| hills.height(x, y));
    let g = VoxelCoord(site.world([castle::OUTER[0], castle::GATE[1], 0]))
        .chunk()
        .0;
    let (min, max) = ([g[0] - 1, g[1], g[2] - 1], [g[0] + 1, g[1] + 2, g[2] + 1]);
    let extent = ChunkExtent::new(min, max);
    let coords = extent.coords();
    assert_eq!(coords.len(), 8);
    let table = flythrough::outdoor_castle_materials();
    let stone = castle::stone_row(&table).expect("the castle's rows");
    let build = |threads: usize| {
        let file = castle::fortress_vox_where(
            site.fortress,
            threads,
            site.tiles_meeting(min.map(|c| c * 64), max.map(|c| c * 64)),
        );
        let bytes = svet_assets::encode(&file);
        let placements =
            castle::castle_prefabs_on(&file, &site, stone).expect("every index is mapped");
        let world = World::generate(
            extent,
            &flythrough::castle_stamped(hills, &site, stone, placements),
            &table,
        );
        let hashes: Vec<u64> = coords
            .iter()
            .map(|&c| flythrough::chunks_hash(&world, &[c]).expect("every chunk is resident"))
            .collect();
        (bytes, hashes)
    };
    let (one, hashes) = build(1);
    let (four, again) = build(4);
    assert!(one == four, "the tiles' bytes depend on the thread count");
    assert_eq!(hashes, again);
    println!(
        "castle outdoor vector: origin {:?}, {hashes:#018x?}",
        site.origin
    );
    assert_eq!(hashes, CASTLE_OUTDOOR_HASHES);
}

/// The showcase's vector: [`flythrough::chunks_hash`] over all 1176 chunks of seed 1 in
/// extent order, generated under the showcase's table. Blessed on Linux, asserted on every
/// arm. Seed 2 gives another hash, and generating the chunks one by one through
/// `WorldSource::chunk` in reverse order (in runs over the threads) gives the same voxels.
#[test]
fn showcase_vector() {
    use flythrough::showcase::ShowcaseSource;
    let source = ShowcaseSource::new(1);
    let coords = source.extent().coords();
    assert_eq!(coords.len(), 1176);
    let table = flythrough::showcase_materials();
    let world = World::generate(source.extent(), &source, &table);
    let hash = flythrough::chunks_hash(&world, &coords).expect("every chunk is resident");
    println!("showcase vector: 0x{hash:016x}");
    assert_eq!(hash, SHOWCASE_HASH);
    let other = ShowcaseSource::new(2);
    let world2 = World::generate(other.extent(), &other, &table);
    assert_ne!(flythrough::chunks_hash(&world2, &coords), Some(hash));
    // Reverse extent order, in contiguous runs over the machine's threads.
    let reversed: Vec<ChunkCoord> = coords.iter().rev().copied().collect();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|s| {
        for run in reversed.chunks(reversed.len().div_ceil(threads)) {
            let (source, world) = (&source, &world);
            s.spawn(move || {
                for &c in run {
                    let mut one = Chunk::default();
                    source.chunk(c, &mut one);
                    let resident = world.store().get(c).expect("resident");
                    let resident = resident
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    assert!(
                        one.bricks() == resident.bricks(),
                        "chunk {:?} differs generated alone",
                        c.0
                    );
                }
            });
        }
    });
}

/// The outdoor source of seed 1 with its vines (`outdoor::vines::vined`, as the fly-through
/// streams it) over the 4 x 4 x 4 chunks around its mouth: its hash is pinned, and every chunk
/// generated alone on threads in reverse order is byte-identical.
#[test]
fn outdoor_vector() {
    use flythrough::outdoor::vines::vined;
    use flythrough::outdoor::{MOUTH, OutdoorSource};
    let hills = OutdoorSource::new(1);
    let top = hills.height(MOUTH[0], MOUTH[1]).div_euclid(CHUNK_EDGE);
    let source = vined(hills, 1);
    let (cx, cy) = (
        MOUTH[0].div_euclid(CHUNK_EDGE),
        MOUTH[1].div_euclid(CHUNK_EDGE),
    );
    let extent = ChunkExtent::new([cx - 2, cy - 2, top - 2], [cx + 2, cy + 2, top + 2]);
    let coords = extent.coords();
    assert_eq!(coords.len(), 64);
    let world = World::generate(extent, &source, &flythrough::outdoor_materials());
    let hash = flythrough::chunks_hash(&world, &coords).expect("every chunk is resident");
    println!("outdoor vector: 0x{hash:016x}");
    assert_eq!(hash, OUTDOOR_HASH);
    let reversed: Vec<ChunkCoord> = coords.iter().rev().copied().collect();
    std::thread::scope(|s| {
        for run in reversed.chunks(reversed.len().div_ceil(8)) {
            let (source, world) = (&source, &world);
            s.spawn(move || {
                for &c in run {
                    let mut one = Chunk::default();
                    source.chunk(c, &mut one);
                    let resident = world.store().get(c).expect("resident");
                    let resident = resident
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    assert!(
                        one.bricks() == resident.bricks(),
                        "chunk {:?} differs generated alone",
                        c.0
                    );
                }
            });
        }
    });
}

/// Plan 0032 Phase 8 bar 1: the outdoor source of seed 1 with `--trees forest` over the 4 x 4
/// x 4 chunks around the forest spawn's chunk: its hash is pinned, and every chunk generated
/// alone on 8 threads in reverse order is byte-identical.
#[test]
fn forest_vector() {
    use flythrough::outdoor::{OutdoorSource, Spawn};
    use flythrough::trees::{ForestSource, TreeDensity};
    let source = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest);
    let (eye, _) = source.base().spawn(Spawn::Forest);
    let c = eye.chunk().0;
    let extent = ChunkExtent::new(
        [c[0] - 2, c[1] - 2, c[2] - 2],
        [c[0] + 2, c[1] + 2, c[2] + 2],
    );
    let coords = extent.coords();
    assert_eq!(coords.len(), 64);
    let world = World::generate(extent, &source, &flythrough::outdoor_materials());
    // The block holds trees: bark and leaf voxels.
    let mut trees = [0u64; 2];
    for &c in &coords {
        let chunk = world.store().get(c).expect("resident");
        let chunk = chunk
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for b in chunk.bricks() {
            for i in 0..BRICK_VOXELS {
                match b.get(i) {
                    flythrough::outdoor::BARK => trees[0] += 1,
                    m if flythrough::outdoor::is_leaf(m) => trees[1] += 1,
                    _ => {}
                }
            }
        }
    }
    assert!(trees[0] > 0 && trees[1] > 0, "{trees:?}");
    let hash = flythrough::chunks_hash(&world, &coords).expect("every chunk is resident");
    println!(
        "forest vector: 0x{hash:016x}, {} bark and {} leaf voxels",
        trees[0], trees[1]
    );
    assert_eq!(hash, FOREST_HASH);
    let reversed: Vec<ChunkCoord> = coords.iter().rev().copied().collect();
    std::thread::scope(|s| {
        for run in reversed.chunks(reversed.len().div_ceil(8)) {
            let (source, world) = (&source, &world);
            s.spawn(move || {
                for &c in run {
                    let mut one = Chunk::default();
                    source.chunk(c, &mut one);
                    let resident = world.store().get(c).expect("resident");
                    let resident = resident
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    assert!(
                        one.bricks() == resident.bricks(),
                        "chunk {:?} differs generated alone",
                        c.0
                    );
                }
            });
        }
    });
}

/// Plan 0122 Phase 8 bar 1: `--woods biomes` at seed 1 with the region kinds' rows (their
/// densities, species mixes, ground lists and family remaps): the hash of each of the 2 x 2 x 1
/// near chunks over the ground at the `grove` and `edge` spawns, of the level-1 clip chunk
/// holding each spawn's ground, and the first giant item's prefab id. The constants were
/// blessed on Linux and re-pinned for the ground clump at roughness 0 (Plan 0115 Phase 4's
/// pick: the grove's level-1 clip chunk and the edge's second near chunk), and again for the
/// porous far copies (Plan 0142's pick: both level-1 clip chunks); a mismatch on either
/// CI arm is a defect in an integer path.
#[test]
fn biomes_vector() {
    use flythrough::outdoor::{OutdoorSource, Spawn};
    use flythrough::trees::{FAR_RULE, ForestSource, TreeDensity, Woods};
    use svet_world::decorate::chunk_hash;
    use svet_world::plant::Planting;
    let hills = OutdoorSource::new(1);
    let source = ForestSource::woods(hills, TreeDensity::Forest, Woods::Biomes, 4, Vec::new());
    let mut got = Vec::new();
    for spawn in [Spawn::Grove, Spawn::Edge] {
        let [x, y] = hills.region_spawn(spawn).expect("the spawn's column");
        let z = hills.height(x, y);
        let c = [x, y, z - 16].map(|v| v.div_euclid(CHUNK_EDGE));
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let mut chunk = Chunk::default();
            source.chunk(ChunkCoord([c[0] - 1 + dx, c[1] - 1 + dy, c[2]]), &mut chunk);
            got.push(chunk_hash(&chunk));
        }
        let span = 2 * CHUNK_EDGE;
        let at = ClipCoord::new(1, [x, y, z].map(|v| v.div_euclid(span)));
        let mut clip = Chunk::default();
        let fill = source.coarse_chunk(at, FAR_RULE, &mut clip);
        assert_eq!(fill, ClipFill::Cells, "{spawn:?}'s level-1 clip chunk");
        got.push(chunk_hash(&clip));
    }
    let giant = source
        .planted()
        .planting()
        .items()
        .iter()
        .find(|i| i.prefab.size()[2] >= 350)
        .expect("a giant in the table");
    got.push(giant.prefab.id());
    for h in &got {
        println!("0x{h:016x}");
    }
    assert_eq!(got, BIOMES_VECTOR);
}

/// Plan 0154 Phase 2: cross-seed determinism vector for `--source ruins` (`ruins::vegetated`
/// on `RuinsSource::standalone`, 256-cell test basin) across seeds 1 and 2: pins both
/// full-detail wall chunks and level-1..=3 clip chunks and verifies reverse/threaded order.
#[test]
fn ruins_vector() {
    use svet_world::decorate::chunk_hash;
    use svet_world::lod::MipRule;

    let mut seeds_out = Vec::new();
    for seed in [1u64, 2] {
        let mut base = ruins::RuinsSource::standalone(seed);
        base.canyon.cells = 256;
        let world = ruins::vegetated(base);
        let lake = base.canyon.first_lake().expect("seed has a lake");
        let c = [lake.center[0], lake.center[1] - 400, lake.level + 64]
            .map(|v| v.div_euclid(CHUNK_EDGE));
        let coords: Vec<ChunkCoord> = (0..2)
            .flat_map(|dy| (0..2).map(move |dx| ChunkCoord([c[0] + dx, c[1] + dy, c[2]])))
            .collect();
        let mut h = Fnv1a::default();
        let mut direct = Vec::with_capacity(coords.len());
        for &cc in &coords {
            let mut ch = Chunk::default();
            world.chunk(cc, &mut ch);
            let ch_hash = chunk_hash(&ch);
            h.write(&ch_hash.to_le_bytes());
            direct.push(ch_hash);
        }
        // Reverse order on separate threads must match.
        let threaded: Vec<u64> = std::thread::scope(|s| {
            let handles: Vec<_> = coords
                .iter()
                .rev()
                .map(|&cc| {
                    let world = &world;
                    s.spawn(move || {
                        let mut ch = Chunk::default();
                        world.chunk(cc, &mut ch);
                        chunk_hash(&ch)
                    })
                })
                .collect();
            handles
                .into_iter()
                .rev()
                .map(|j| j.join().unwrap())
                .collect()
        });
        assert_eq!(direct, threaded, "seed {seed}: thread order differs");

        for level in 1..=3u8 {
            let span = CHUNK_EDGE << level;
            let at = ClipCoord::new(
                level,
                [lake.center[0], lake.center[1] - 400, lake.level + 64].map(|v| v.div_euclid(span)),
            );
            let mut clip = Chunk::default();
            match world.coarse_chunk(at, MipRule::Half, &mut clip) {
                ClipFill::Uniform(m) => {
                    h.write(&[1u8]);
                    h.write(&m.to_le_bytes());
                }
                ClipFill::Cells => {
                    h.write(&[2u8]);
                    h.write(&chunk_hash(&clip).to_le_bytes());
                }
                ClipFill::Unsupported => panic!("{at:?}: unsupported"),
            }
        }
        seeds_out.push(h.finish());
    }
    println!(
        "ruins_vector: seed 1 = {:#018x}, seed 2 = {:#018x}",
        seeds_out[0], seeds_out[1]
    );
    assert_ne!(seeds_out[0], seeds_out[1], "seeds 1 and 2 must differ");
    assert_eq!(seeds_out, RUINS_VECTOR);
}

const RUINS_VECTOR: [u64; 2] = [0x78c9_312b_211d_3886, 0xeb29_ced1_0f4e_dd62];

const BIOMES_VECTOR: [u64; 11] = [
    0xd478_ccb9_ed51_ec3c,
    0x5eca_c323_afe7_3211,
    0xe57e_d514_076f_9345,
    0x9990_9f04_d236_f0b2,
    0x180f_f9a2_0c29_ff2b,
    0xcae6_b2af_78bb_d5fd,
    0xd503_c2aa_d4bd_85ee,
    0xed00_37d0_06ff_2ff6,
    0xed3a_a130_0615_aee8,
    0x7f05_3319_ef4c_eca4,
    0x55e1_7872_baa1_89df,
];

/// Grown-forest default (`Woods::Sizes`, Plan 0188 Phase 2 rework), blessed on Linux x86_64.
const FOREST_HASH: u64 = 0x0590_a6b2_f7e5_d71d;
/// Re-pinned for the vines' drift of 2 (Plan 0115 Phase 4's pick: "more drift").
const OUTDOOR_HASH: u64 = 0xe1bd_83aa_87fa_7f0d;
const SHOWCASE_HASH: u64 = 0x9e6b_3f6f_2bf0_17d3;
/// [`castle_vector`]'s hashes: the cave's castle carries the church's apse tracery, light well
/// and corona (Plan 0120) as the hills' does.
const CASTLE_VOX_HASH: u64 = 0x7bad_59b8_954a_1b65;
const CASTLE_VOXEL_HASH: u64 = 0x8ef5_2296_2412_5886;
/// [`castle_outdoor_vector`]'s chunks, in extent order: the outer gate's chunks hold the
/// ashlar, the ground course, the banked clear and the dressing (Plan 0120), re-pinned for
/// Plan 0159's 21 appended outdoor species leaf rows shifting castle material ids by +21.
const CASTLE_OUTDOOR_HASHES: [u64; 8] = [
    0x7133_d758_4aa8_2f4d,
    0x27d4_c667_278c_8f9e,
    0x1c03_4e3f_d89d_a710,
    0xf9b7_375f_0d87_5551,
    0xb104_376b_e1d6_bd17,
    0x9e87_0ffc_f850_8663,
    0xee7c_1e35_0730_6a28,
    0x3d58_26d9_f9a8_e503,
];
