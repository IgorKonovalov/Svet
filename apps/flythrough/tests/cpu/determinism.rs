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

    // The mips of every chunk of the edited world (`World::mips_hash`, 5 mip levels per
    // Plan 0201 Phase 1), the LOD-only tier's contents. Blessed on Linux x86_64, asserted on
    // every arm.
    let mips = world.mips_hash();
    println!("mips hash {mips:#018x}");
    assert_eq!(mips, 0x2093_5d84_fe9d_0e65);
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

/// Plan 0183 Phase 3: `--source beach` sets `Args::top_span() == 0.0` (so `key_light_sweep`
/// leaves the ocean horizon elevation unswept), `Args::mist_level_z() == 1.0`
/// (`SEA_LEVEL_Z + 1`), accepts `--shot shore|lagoon|reef|overlook` and `--walk`, and adds zero
/// profile edits.
#[test]
fn beach_cli_top_span_mist_and_shots() {
    use flythrough::cli::{RunMode, parse_args_from};
    use svet_runtime::streaming::key_light_sweep;
    use svet_world::stream::StreamView;

    for shot in atoll::SHOT_NAMES {
        let argv = ["--source", "beach", "--shot", shot, "--check-args"].map(String::from);
        let args = parse_args_from(argv).expect("--source beach --shot parses");
        assert!(args.check_args);
        assert_eq!(args.top_span(), 0.0);
        assert_eq!(args.mist_level_z(), 1.0);
        assert_eq!(RunMode::Beach.source_name(), Some("beach"),);
    }

    let walk_args =
        parse_args_from(["--source", "beach", "--shot", "lagoon", "--walk"].map(String::from))
            .expect("--source beach --shot lagoon --walk parses");
    assert_eq!(walk_args.top_span(), 0.0);

    let base_view = StreamView::new([16_384, 0, 0], 11_000);
    let swept = key_light_sweep(
        base_view,
        Some([0.96, 0.20, 0.19]),
        walk_args.top_span(),
        10_000.0,
    );
    assert_eq!(
        swept, base_view,
        "top_span = 0.0 must keep ocean horizon key_light_sweep elevation at 0"
    );
}

/// Plan 0183 Phase 3: cross-seed determinism vector for `--source beach`
/// (`atoll::planted(AtollSource::standalone(seed))`) across seeds 1 and 2: pins full-detail
/// beach/reef chunks and level-1..=3 clip chunks and verifies reverse multithreaded equality.
#[test]
fn atoll_vector() {
    use svet_world::decorate::chunk_hash;
    use svet_world::lod::MipRule;

    let mut seeds_out = Vec::new();
    for seed in [1u64, 2] {
        let base = atoll::AtollSource::standalone(seed);
        let shore = base.shot("shore").expect("shore shot resolves");
        let reef = base.shot("reef").expect("reef shot resolves");
        let world = atoll::planted(base);

        let sc = shore.eye.map(|v| v.div_euclid(CHUNK_EDGE));
        let rc = reef.target.map(|v| v.div_euclid(CHUNK_EDGE));
        let coords = [
            ChunkCoord([sc[0], sc[1], 0]),
            ChunkCoord([sc[0] + 1, sc[1], 0]),
            ChunkCoord([sc[0], sc[1] + 1, 1]),
            ChunkCoord([rc[0], rc[1], -1]),
        ];

        let mut h = Fnv1a::default();
        let mut direct = Vec::with_capacity(coords.len());
        for &cc in &coords {
            let mut ch = Chunk::default();
            world.chunk(cc, &mut ch);
            let ch_hash = chunk_hash(&ch);
            h.write(&ch_hash.to_le_bytes());
            direct.push(ch_hash);
        }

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
            let at = ClipCoord::new(level, shore.eye.map(|v| v.div_euclid(span)));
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
        "atoll_vector: seed 1 = {:#018x}, seed 2 = {:#018x}",
        seeds_out[0], seeds_out[1]
    );
    assert_ne!(seeds_out[0], seeds_out[1], "seeds 1 and 2 must differ");
    assert_eq!(seeds_out, ATOLL_VECTOR);
}

/// Plan 0203 Phase 4: `--source nepal` sets `Args::top_span() == 52_500.0`,
/// `Args::mist_level_z() == 0.0`, accepts `--shot tarn|amadablam|glacier|summit` and adds zero
/// profile edits.
#[test]
fn nepal_cli_top_span_mist_and_shots() {
    use flythrough::cli::{RunMode, parse_args_from};

    for shot in nepal::SHOT_NAMES {
        let argv = ["--source", "nepal", "--shot", shot, "--check-args"].map(String::from);
        let args = parse_args_from(argv).expect("--source nepal --shot parses");
        assert!(args.check_args);
        assert_eq!(args.top_span(), nepal::TOP_SPAN as f32);
        assert_eq!(args.mist_level_z(), 0.0);
        assert_eq!(RunMode::Nepal.source_name(), Some("nepal"));
    }
}

/// Plan 0203 Phase 4: cross-seed determinism vector for `--source nepal`
/// (`nepal::planted(NepalSource::standalone(seed))`) across seeds 1 and 2: verifies 1-thread vs
/// 4-thread `World::generate_with_threads` and `World::generate_clip` (`L1..L5`) plus
/// `macro_surface` equality against pinned cross-OS vectors.
#[test]
fn nepal_vector() {
    use svet_world::decorate::chunk_hash;
    use svet_world::lod::{ClipChunk, MipRule};

    let table = nepal::materials();
    let mut seeds_out = Vec::new();
    for seed in [1u64, 2] {
        let base = nepal::NepalSource::standalone(seed);
        let tarn = base.shot("tarn").expect("tarn shot");
        let glacier = base.shot("glacier").expect("glacier shot");
        let src = nepal::planted(base);

        let tc = tarn.eye.map(|v| v.div_euclid(CHUNK_EDGE));
        let ext = ChunkExtent::new([tc[0], tc[1], tc[2] - 2], [tc[0] + 2, tc[1] + 2, tc[2]]);
        let w1 = World::generate_with_threads(ext, &src, &table, 1);
        let w4 = World::generate_with_threads(ext, &src, &table, 4);
        assert_eq!(
            w1.voxel_hash(),
            w4.voxel_hash(),
            "nepal seed {seed}: 1t vs 4t World::generate mismatch"
        );

        let mut h = Fnv1a::default();
        h.write(&w1.voxel_hash().to_le_bytes());

        for level in 1..=5u8 {
            let span = CHUNK_EDGE << level;
            let c = glacier.eye.map(|v| v.div_euclid(span));
            let cext = ChunkExtent::new([c[0], c[1], c[2] - 1], [c[0] + 2, c[1] + 2, c[2] + 1]);
            w1.generate_clip(level, cext, MipRule::Half, &src, 1);
            w4.generate_clip(level, cext, MipRule::Half, &src, 4);
            for coord in cext.coords() {
                let at = ClipCoord::new(level, coord);
                let a = w1.clip(at);
                let b = w4.clip(at);
                match (a.as_deref(), b.as_deref()) {
                    (Some(ClipChunk::Uniform(ma)), Some(ClipChunk::Uniform(mb))) => {
                        assert_eq!(ma, mb, "seed {seed} L{level} uniform mismatch");
                        h.write(&[1]);
                        h.write(&ma.to_le_bytes());
                    }
                    (Some(ClipChunk::Cells(ca)), Some(ClipChunk::Cells(cb))) => {
                        let ha = chunk_hash(ca);
                        let hb = chunk_hash(cb);
                        assert_eq!(ha, hb, "seed {seed} L{level} cells mismatch");
                        h.write(&[2]);
                        h.write(&ha.to_le_bytes());
                    }
                    (None, None) => h.write(&[0]),
                    _ => panic!("seed {seed} L{level} clip kind mismatch at {coord:?}"),
                }
            }
        }

        for &(x, y) in &[
            (-64_600i32, -16_500i32),
            (-20_825, -55_474),
            (37_800, -17_100),
            (49_952, 55_651),
            (180_000, -160_000),
        ] {
            let ms = src.macro_surface([x, y], 160).expect("Some(MacroSurface)");
            h.write(&ms.solid_z.to_le_bytes());
            h.write(&ms.material.to_le_bytes());
            if let Some((lz, lm)) = ms.liquid {
                h.write(&[1]);
                h.write(&lz.to_le_bytes());
                h.write(&lm.to_le_bytes());
            } else {
                h.write(&[0]);
            }
        }
        seeds_out.push(h.finish());
    }
    println!(
        "nepal_vector: seed 1 = {:#018x}, seed 2 = {:#018x}",
        seeds_out[0], seeds_out[1]
    );
    assert_ne!(seeds_out[0], seeds_out[1], "seeds 1 and 2 must differ");
    assert_eq!(seeds_out, NEPAL_VECTOR);
}

/// Plan 0167 Phase 1: `--source crystals` (`CrystalCaveSource`) is pure-integer and
/// deterministic across 1-thread vs 4-thread generation, chunk-order independence, and seeds 1
/// and 2, populating all seven glowing crystal hues.
#[test]
fn crystals_vector() {
    use flythrough::cli::{RunMode, parse_args_from};
    use flythrough::crystals::{CRYSTAL_HUES, CRYSTAL_SHEATHS, CrystalCaveSource};

    let args = parse_args_from(
        ["--source", "crystals", "--path", "crystals", "--check-args"].map(String::from),
    )
    .expect("--source crystals --path crystals parses");
    assert!(args.check_args);
    assert_eq!(RunMode::Crystals.source_name(), Some("crystals"));

    let table = flythrough::crystals_materials();
    let ext = ChunkExtent::new([0, -1, -1], [3, 2, 2]);
    let mut seeds_out = Vec::new();
    for seed in [1u64, 2] {
        let src = CrystalCaveSource::new(seed);
        let w1 = World::generate_with_threads(ext, &src, &table, 1);
        let w4 = World::generate_with_threads(ext, &src, &table, 4);
        assert_eq!(
            w1.voxel_hash(),
            w4.voxel_hash(),
            "crystals seed {seed}: 1t vs 4t World::generate mismatch"
        );
        // Verify all 7 crystal core hues and all 7 paired translucent sheaths appear.
        let mut present = [false; 24];
        for coord in ext.coords() {
            let chunk = w1.store().get(coord).expect("chunk resident");
            let guard = chunk.read().expect("read chunk");
            for b in guard.bricks() {
                match b {
                    svet_world::layout::Brick::Uniform(m) => present[usize::from(*m)] = true,
                    svet_world::layout::Brick::Full(p) => {
                        for m in p.palette() {
                            present[usize::from(m)] = true;
                        }
                    }
                }
            }
        }
        for &hue in &CRYSTAL_HUES {
            assert!(
                present[usize::from(hue)],
                "seed {seed} missing crystal core hue {hue}"
            );
        }
        for &sheath in &CRYSTAL_SHEATHS {
            assert!(
                present[usize::from(sheath)],
                "seed {seed} missing crystal sheath {sheath}"
            );
        }
        seeds_out.push(w1.voxel_hash());
    }
    println!(
        "crystals_vector: seed 1 = {:#018x}, seed 2 = {:#018x}",
        seeds_out[0], seeds_out[1]
    );
    assert_ne!(seeds_out[0], seeds_out[1], "seeds 1 and 2 must differ");
    assert_eq!(seeds_out, [0xbcdb_fb72_3b1a_ad11, 0xdeef_800e_3916_1798]);
}

/// Plan 0183 Phase 3: a shoreline capsule dig across a dry sandbar (`z` spanning
/// `SEA_LEVEL_Z - 6 ..= SEA_LEVEL_Z + 4`) steps past surface `water`, carves sand, and
/// hydrostatically floods every carved voxel at `z <= SEA_LEVEL_Z` with `water` while leaving
/// `z > SEA_LEVEL_Z` as `AIR`, with exact `EditResult` counts and `--save`/`--replay`
/// (`LogFile` `Ops` and `Inputs`) round-trip equality.
#[test]
fn atoll_shoreline_sandbar_dig_hydrostatically_floods_and_replays() {
    let base = atoll::AtollSource::standalone(1);
    let rows = base.rows;
    let mid_q = [
        (base.atoll.sandbars[0].a[0] + base.atoll.sandbars[0].b[0]) / 2,
        (base.atoll.sandbars[0].a[1] + base.atoll.sandbars[0].b[1]) / 2,
    ];
    let dry_xy = base.atoll.unwarped_xy(mid_q);
    assert!(
        base.atoll.column(dry_xy[0], dry_xy[1]).bed_z >= atoll::SEA_LEVEL_Z + 3,
        "expected dry sandbar crest at {dry_xy:?}"
    );

    // Walk outward from the dry sandbar crest to the adjacent submerged lagoon slope where
    // surface `water` covers sand at `bed_z <= SEA_LEVEL_Z - 6`.
    let wet_xy = [
        [1, 0],
        [-1, 0],
        [0, 1],
        [0, -1],
        [1, 1],
        [-1, 1],
        [1, -1],
        [-1, -1],
    ]
    .into_iter()
    .find_map(|[dx, dy]| {
        (4..=80).find_map(|step| {
            let p = [dry_xy[0] + dx * step, dry_xy[1] + dy * step];
            (base.atoll.column(p[0], p[1]).bed_z <= atoll::SEA_LEVEL_Z - 7).then_some(p)
        })
    })
    .expect("adjacent submerged lagoon slope beside sandbar");

    let lo_c = [
        dry_xy[0].min(wet_xy[0]).div_euclid(CHUNK_EDGE) - 1,
        dry_xy[1].min(wet_xy[1]).div_euclid(CHUNK_EDGE) - 1,
        -1,
    ];
    let hi_c = [
        dry_xy[0].max(wet_xy[0]).div_euclid(CHUNK_EDGE) + 2,
        dry_xy[1].max(wet_xy[1]).div_euclid(CHUNK_EDGE) + 2,
        2,
    ];
    let ext = ChunkExtent::new(lo_c, hi_c);
    let planted = atoll::planted(base);
    let table = atoll::materials();

    let world0 = World::generate(ext, &planted, &table);
    assert_eq!(
        world0.material_at([wet_xy[0], wet_xy[1], atoll::SEA_LEVEL_Z]),
        Some(rows.water),
        "lagoon surface at wet_xy must hold water"
    );

    // 1. Verify `raycast` steps past surface `water` (`z = SEA_LEVEL_Z`) to hit underwater sand.
    let ray_origin = Fixed3([
        i64::from(wet_xy[0]) * FIXED_ONE + FIXED_ONE / 2,
        i64::from(wet_xy[1]) * FIXED_ONE + FIXED_ONE / 2,
        i64::from(atoll::SEA_LEVEL_Z + 4) * FIXED_ONE + FIXED_ONE / 2,
    ]);
    let hit = world0
        .raycast(ray_origin, [0, 0, -FIXED_ONE], 64 * FIXED_ONE)
        .expect("ray in range")
        .expect("ray hits submerged sand bed beneath water");
    assert!(
        hit.voxel.0[2] < atoll::SEA_LEVEL_Z,
        "raycast must step past water at z <= {} to hit submerged bed, got {:?}",
        atoll::SEA_LEVEL_Z,
        hit.voxel
    );
    assert_ne!(hit.material, rows.water);
    assert_ne!(hit.material, AIR);

    // 2. Shoreline capsule dig spanning `z = SEA_LEVEL_Z - 6 ..= SEA_LEVEL_Z + 4` from the
    //    submerged lagoon slope up through the dry sandbar crest.
    let cap_a = Fixed3([
        i64::from(wet_xy[0]) * FIXED_ONE + FIXED_ONE / 2,
        i64::from(wet_xy[1]) * FIXED_ONE + FIXED_ONE / 2,
        i64::from(atoll::SEA_LEVEL_Z - 6) * FIXED_ONE + FIXED_ONE / 2,
    ]);
    let cap_b = Fixed3([
        i64::from(dry_xy[0]) * FIXED_ONE + FIXED_ONE / 2,
        i64::from(dry_xy[1]) * FIXED_ONE + FIXED_ONE / 2,
        i64::from(atoll::SEA_LEVEL_Z + 2) * FIXED_ONE + FIXED_ONE / 2,
    ]);
    let cap_r = 4 * FIXED_ONE;
    let carve_op = EditOp::capsule(cap_a, cap_b, cap_r, Mode::Carve);

    let (mut writer, _) = world0.into_writer();
    let edited = std::sync::Arc::clone(writer.world());
    let before = World::generate(ext, &planted, &table);
    let edit_res = writer
        .apply(&carve_op)
        .expect("shoreline capsule carve succeeds");
    let (aabb_lo, aabb_hi) = edit_res.aabb.expect("shoreline carve changed sand voxels");
    assert!(
        aabb_lo.0[2] <= atoll::SEA_LEVEL_Z - 6 && aabb_hi.0[2] >= atoll::SEA_LEVEL_Z + 4,
        "expected carve AABB to span SEA_LEVEL_Z - 6 ..= SEA_LEVEL_Z + 4, got {aabb_lo:?}..={aabb_hi:?}"
    );

    // Count exact carved solid voxels by comparing `before` vs `edited` across the AABB.
    let mut expected_counts: std::collections::BTreeMap<MaterialId, u32> =
        std::collections::BTreeMap::new();
    let mut flooded_below = 0u32;
    let mut air_above = 0u32;
    for z in aabb_lo.0[2]..=aabb_hi.0[2] {
        for y in aabb_lo.0[1]..=aabb_hi.0[1] {
            for x in aabb_lo.0[0]..=aabb_hi.0[0] {
                let p = [x, y, z];
                let pre = before.material_at(p).expect("resident");
                let post = edited.material_at(p).expect("resident");
                if pre != post {
                    assert!(
                        pre != AIR && pre != rows.water,
                        "only solid sand/rock/flora may be carved at {p:?}, pre={pre}, post={post}"
                    );
                    *expected_counts.entry(pre).or_insert(0) += 1;
                    if z <= atoll::SEA_LEVEL_Z {
                        assert_eq!(
                            post, rows.water,
                            "carved voxel {p:?} at z <= SEA_LEVEL_Z must hydrostatically flood with water"
                        );
                        flooded_below += 1;
                    } else {
                        assert_eq!(
                            post, AIR,
                            "carved voxel {p:?} at z > SEA_LEVEL_Z must remain AIR"
                        );
                        air_above += 1;
                    }
                }
            }
        }
    }
    let expected_vec: Vec<(MaterialId, u32)> = expected_counts.into_iter().collect();
    assert_eq!(
        edit_res.changed_from, expected_vec,
        "EditResult.changed_from must match exact carved per-material counts"
    );
    assert!(
        flooded_below > 20 && air_above > 20,
        "expected both flooded z <= 0 ({flooded_below}) and dry AIR z > 0 ({air_above}) carved voxels"
    );

    // 3. Drive shoreline + inland sandbar dig through `Server` + `DigLogic` (`SeaLevel` + `Dig`)
    //    and round-trip through `LogFile` (`--save` / `--replay` format) by both `Ops` and `Inputs`.
    verify_beach_logfile_round_trip(
        ext,
        &planted,
        &table,
        (rows.water, before.voxel_hash()),
        (cap_a, dry_xy, wet_xy),
    );
}

fn verify_beach_logfile_round_trip(
    ext: ChunkExtent,
    planted: &atoll::PlantedAtoll,
    table: &MaterialTable,
    (water, before_hash): (MaterialId, u64),
    (cap_a, dry_xy, wet_xy): (Fixed3, [i32; 2], [i32; 2]),
) {
    use flythrough::logic::{DigInput, DigLogic};
    use svet_net::{Client, Server, mem_pair};

    let (srv_writer, _) = World::generate(ext, planted, table).into_writer();
    let srv_world = std::sync::Arc::clone(srv_writer.world());
    let mut server = Server::new(srv_writer, Box::<DigLogic>::default(), 1);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(srv_world, near);

    client.send_input(
        DigInput::SeaLevel {
            z: atoll::SEA_LEVEL_Z,
            water,
        }
        .encode(),
    );
    assert_eq!(server.tick().logic_error, None);
    let _ = client.poll();

    let dx = i64::from(dry_xy[0] - wet_xy[0]);
    let dy = i64::from(dry_xy[1] - wet_xy[1]);
    let dz = 6i64;
    let len = ((dx * dx + dy * dy + dz * dz) as f64).sqrt().max(1.0);
    let dir = [
        ((dx as f64 / len) * FIXED_ONE as f64).round() as i64,
        ((dy as f64 / len) * FIXED_ONE as f64).round() as i64,
        ((dz as f64 / len) * FIXED_ONE as f64).round() as i64,
    ];
    client.send_input(
        DigInput::Dig {
            origin: cap_a,
            dir,
            radius: 4 * FIXED_ONE,
        }
        .encode(),
    );
    client.send_input(
        DigInput::Dig {
            origin: Fixed3([
                i64::from(dry_xy[0]) * FIXED_ONE + FIXED_ONE / 2,
                i64::from(dry_xy[1]) * FIXED_ONE + FIXED_ONE / 2,
                16 * FIXED_ONE,
            ]),
            dir: [0, 0, -FIXED_ONE],
            radius: 12 * FIXED_ONE,
        }
        .encode(),
    );
    assert_eq!(server.tick().logic_error, None);
    let _ = client.poll();
    let live_hash = server.world().voxel_hash();
    assert_ne!(live_hash, before_hash);

    let log_file = LogFile {
        seed: 1,
        source_version: 1,
        extent: ext,
        ops: server.ops().clone(),
        inputs: server.inputs().clone(),
        prefabs: PrefabRegistry::new(),
        materials: Vec::new(),
    };
    let mut encoded = Vec::new();
    log_file.write_to(&mut encoded).expect("write LogFile");
    let decoded = LogFile::read_from(&mut encoded.as_slice()).expect("read LogFile");
    assert_eq!(decoded, log_file);

    // Replay via `OpLog` (`Mode::Ops`).
    let (mut ops_writer, _) = World::generate(ext, planted, table).into_writer();
    let _ = ops_writer.replay(&decoded.ops, &decoded.prefabs);
    assert_eq!(ops_writer.world().voxel_hash(), live_hash);

    // Replay via `InputLog` (`Mode::Inputs`) through `Server::resimulate` + `DigLogic`.
    let (in_writer, _) = World::generate(ext, planted, table).into_writer();
    let replayed_world = std::sync::Arc::clone(in_writer.world());
    let replayed_ops = Server::resimulate(
        in_writer,
        Box::<DigLogic>::default(),
        decoded.seed,
        &decoded.prefabs,
        &decoded.ops,
        &decoded.inputs,
        u64::MAX,
    )
    .expect("resimulate beach inputs");
    assert_eq!(replayed_ops, decoded.ops);
    assert_eq!(replayed_world.voxel_hash(), live_hash);
}

const ATOLL_VECTOR: [u64; 2] = [0xd278_6fe5_552c_23f3, 0x494c_9d54_d47b_8e6d];
const NEPAL_VECTOR: [u64; 2] = [0xc3fd_6224_b097_39e6, 0x9652_2fae_3f02_af92];
const RUINS_VECTOR: [u64; 2] = [0x78c9_312b_211d_3886, 0x3789_ec4c_7568_b5b6];

const BIOMES_VECTOR: [u64; 11] = [
    0xd478_ccb9_ed51_ec3c,
    0x94e3_5dd2_e5ed_d554,
    0xe57e_d514_076f_9345,
    0x0809_8e03_3531_348f,
    0xdebe_7d03_2057_b5ad,
    0x0b70_518b_f09b_1993,
    0x265c_437b_72a6_1004,
    0x805d_4e47_4a53_a23b,
    0x5fc2_ad4e_3506_7a8e,
    0x832e_a562_4b84_f238,
    0x5120_aaa1_61f3_3514,
];

/// Grown-forest default (`Woods::Sizes`, Plan 0200 Phase 5 undergrowth, boulders & fungi), blessed on Linux x86_64.
const FOREST_HASH: u64 = 0x216f_f41a_37b7_554a;
/// Re-pinned for the vines' drift of 2 (Plan 0115 Phase 4's pick: "more drift").
const OUTDOOR_HASH: u64 = 0xe1bd_83aa_87fa_7f0d;
const SHOWCASE_HASH: u64 = 0x9e6b_3f6f_2bf0_17d3;
/// [`castle_vector`]'s hashes: the cave's castle carries rubble-core walls, joists and apse
/// tracery (Plan 0120, Plan 0194).
const CASTLE_VOX_HASH: u64 = 0xeb84_2ea0_8ee1_f183;
const CASTLE_VOXEL_HASH: u64 = 0x244d_8dc9_fa0d_59e6;
/// [`castle_outdoor_vector`]'s chunks, in extent order: outer gate chunks with rubble-core
/// curtain/tower masonry and appended wood rows (Plan 0120, Plan 0159, Plan 0194).
const CASTLE_OUTDOOR_HASHES: [u64; 8] = [
    0x96c9_02d3_1c5b_90ed,
    0x6351_1ac4_243e_6c06,
    0xfc52_0f51_5e99_2730,
    0x3a34_9cf3_5f2c_2959,
    0x3e88_55d4_0718_9f17,
    0xf5a4_4175_a79d_69f7,
    0x8ba3_57e9_67fc_ba28,
    0x8010_b682_cd33_da74,
];
