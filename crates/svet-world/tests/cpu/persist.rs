//! Edited-chunk persistence: an evicted edited chunk comes back byte-identical, from RAM or
//! from a spill file, and no `Ok` edit is lost to a racing eviction.

use crate::support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use svet_world::fixed::FIXED_HALF;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, index_in_brick};
use svet_world::persist::{
    PersistConfig, SpillError, SpillIo, decode_spill, encode_spill, tmp_path, write_durable,
};
use svet_world::stream::Residency;

use support::*;
use svet_world::*;

const ORIGIN: ChunkCoord = ChunkCoord([0, 0, 0]);

fn config(persist: PersistConfig, workers: usize) -> StreamConfig {
    StreamConfig {
        residency: Residency {
            r_full: 1,
            r_lod: 1,
            hysteresis: 1,
            clip: None,
        },
        workers,
        persist,
    }
}

/// A fresh directory under the system temp dir, named from the test and the process.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> Self {
        let p = std::env::temp_dir().join(format!("svet-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn files(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        v.sort();
        v
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn at_chunk(c: [i32; 3]) -> VoxelCoord {
    VoxelCoord(c.map(|v| v * CHUNK_EDGE))
}

/// The 7 chunks of a radius-1 residency around `[0, 0, 0]` on a solid material-3 world, with
/// the radius-10 carve at voxel `[32, 32, 32]` applied. Returns the post-carve hash of
/// `[0, 0, 0]`.
fn carve_at_origin(
    writer: &mut WorldWriter,
    res: &mut svet_world::Residency,
    s: &mut Streamer,
) -> u64 {
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(res);
    let world = Arc::clone(writer.world());
    assert_eq!(world.store().coords(), ball([0, 0, 0], 1));
    let r = writer
        .apply(&EditOp::sphere(
            center_of_voxel([32, 32, 32]),
            10 * FIXED_ONE,
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(r.changed_from, [(3, 4169)]);
    assert_eq!(r.touched, [ORIGIN]);
    chunks_hash(&world, &[ORIGIN])
}

/// Moves the focus to chunk `[10, 0, 0]` and checks that all 7 chunks were evicted.
fn move_away(res: &mut svet_world::Residency, s: &mut Streamer) -> StreamEvents {
    s.update(&[at_chunk([10, 0, 0])]);
    let ev = s.wait_idle(res);
    let mut evicted = ev.evicted.clone();
    evicted.sort_unstable();
    assert_eq!(evicted, ball([0, 0, 0], 1));
    ev
}

#[test]
fn an_evicted_edited_chunk_comes_back_from_ram() {
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(
        Arc::new(UniformSource(3)),
        config(PersistConfig::default(), 2),
    );
    let carved = carve_at_origin(&mut writer, &mut res, &mut s);

    move_away(&mut res, &mut s);
    let st = s.stats();
    assert_eq!(st.persisted_ram_chunks, 1);
    assert!(s.is_persisted(ORIGIN));
    for c in ball([0, 0, 0], 1).into_iter().filter(|&c| c != ORIGIN) {
        assert!(!s.is_persisted(c), "{c:?} was not edited");
    }

    let generated = s.stats().generated_chunks;
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);
    let st = s.stats();
    assert_eq!(st.restored_chunks, 1);
    assert_eq!(st.generated_chunks - generated, 6);
    assert_eq!(st.persisted_ram_chunks, 0);
    assert_eq!(chunks_hash(&world, &[ORIGIN]), carved);
    assert_eq!(world.material_at([32, 32, 32]), Some(AIR));
    assert_eq!(world.material_at([32, 32, 43]), Some(3));
}

#[test]
fn past_the_cap_an_edited_chunk_spills_to_one_file_and_comes_back() {
    let dir = TempDir::new("spill-roundtrip");
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let persist = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(dir.0.clone()),
        world_key: 1,
    };
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(persist, 2));
    let carved = carve_at_origin(&mut writer, &mut res, &mut s);

    move_away(&mut res, &mut s);
    assert_eq!(dir.files().len(), 1);
    let st = s.stats();
    assert_eq!(st.persisted_ram_bytes, 0);
    assert_eq!(st.persisted_ram_chunks, 0);
    assert_eq!(st.spilled_chunks, 1);
    assert!(!st.persist_over_cap);

    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.errors.is_empty(), "{:?}", ev.errors);
    assert!(dir.files().is_empty());
    assert_eq!(s.stats().spilled_chunks, 0);
    assert_eq!(chunks_hash(&world, &[ORIGIN]), carved);
}

#[test]
fn without_a_spill_dir_the_chunk_stays_in_ram_over_the_cap() {
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let persist = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: None,
        world_key: 1,
    };
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(persist, 2));
    carve_at_origin(&mut writer, &mut res, &mut s);
    move_away(&mut res, &mut s);
    let st = s.stats();
    assert_eq!(st.persisted_ram_chunks, 1);
    assert!(st.persisted_ram_bytes > 0);
    assert!(st.persist_over_cap);
}

#[test]
fn a_spill_file_round_trips_byte_exactly_and_checks_its_key() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    writer
        .apply(&EditOp::sphere(
            center_of_voxel([32, 32, 32]),
            10 * FIXED_ONE,
            Mode::Carve,
        ))
        .unwrap();
    let chunk = world.store().get(ORIGIN).unwrap();
    let chunk = chunk.read().unwrap();
    let bytes = encode_spill(ORIGIN, &chunk, 1);
    let (coord, back) = decode_spill(&bytes, 1).unwrap();
    assert_eq!(coord, ORIGIN);
    assert_eq!(back.bricks(), chunk.bricks());
    assert!(back.is_edited());
    assert_eq!(encode_spill(coord, &back, 1), bytes);

    assert_eq!(
        decode_spill(&bytes, 2).err(),
        Some(SpillError::WorldMismatch)
    );
}

#[test]
fn a_corrupt_spill_file_is_reported_and_its_chunk_stays_out() {
    let dir = TempDir::new("spill-corrupt");
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let persist = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(dir.0.clone()),
        world_key: 1,
    };
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(persist, 2));
    carve_at_origin(&mut writer, &mut res, &mut s);
    move_away(&mut res, &mut s);

    let files = dir.files();
    assert_eq!(files.len(), 1);
    let mut bytes = std::fs::read(&files[0]).unwrap();
    // Header is 32 bytes and the trailer 8: the middle byte is brick payload.
    let i = bytes.len() / 2;
    assert!(i > 32 && i < bytes.len() - 8);
    bytes[i] ^= 0x40;
    std::fs::write(&files[0], &bytes).unwrap();

    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert_eq!(
        ev.errors,
        [StreamError::Spill {
            coord: ORIGIN,
            kind: SpillError::Corrupt
        }]
    );
    assert!(!world.store().contains(ORIGIN));
    let others: Vec<ChunkCoord> = ball([0, 0, 0], 1)
        .into_iter()
        .filter(|&c| c != ORIGIN)
        .collect();
    assert_eq!(world.store().coords(), others);
    // The file is left for the caller; nothing regenerated over it.
    assert_eq!(dir.files(), files);
}

/// One thread carves while another moves the focus back and forth; at the end the 7 chunks
/// around `[0, 0, 0]` equal a bounded world with exactly the `Ok` ops applied in issue order.
#[test]
fn no_ok_edit_is_lost_to_a_racing_eviction() {
    const OPS: usize = 2000;
    const ROUND: usize = 100;
    let mut rng = SplitMix64(0xACE0_0002);
    let ops: Vec<EditOp> = (0..OPS)
        .map(|_| {
            let v = [rng.range(-64, 191), rng.range(0, 63), rng.range(0, 63)];
            EditOp::sphere(
                Fixed3(v.map(|c| c * FIXED_ONE + FIXED_HALF)),
                2 * FIXED_ONE,
                Mode::Carve,
            )
        })
        .collect();

    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(
        Arc::new(UniformSource(3)),
        config(PersistConfig::default(), 4),
    );
    let done_ops = Arc::new(AtomicUsize::new(0));
    let finished = Arc::new(AtomicBool::new(false));
    let barrier = Arc::new(Barrier::new(2));

    let editor = {
        let (done_ops, finished, barrier) = (done_ops.clone(), finished.clone(), barrier.clone());
        let ops = ops.clone();
        std::thread::spawn(move || {
            let mut ok = Vec::new();
            for round in ops.chunks(ROUND) {
                barrier.wait();
                for op in round {
                    if writer.apply(op).is_ok() {
                        ok.push(*op);
                    }
                    done_ops.fetch_add(1, Ordering::SeqCst);
                }
                barrier.wait();
            }
            finished.store(true, Ordering::SeqCst);
            ok
        })
    };

    // Each round starts settled at one focus. Once half the round's ops have run, the focus
    // moves to the other end and the rest of the round races the evictions and loads.
    let foci = [at_chunk([0, 0, 0]), at_chunk([4, 0, 0])];
    for r in 0..OPS / ROUND {
        s.update(&[foci[r % 2]]);
        s.wait_idle(&mut res);
        barrier.wait();
        let half = r * ROUND + ROUND / 2;
        while done_ops.load(Ordering::SeqCst) < half {
            std::thread::yield_now();
        }
        s.update(&[foci[(r + 1) % 2]]);
        while done_ops.load(Ordering::SeqCst) < (r + 1) * ROUND {
            s.poll(&mut res);
            std::thread::yield_now();
        }
        barrier.wait();
    }
    let ok = editor.join().unwrap();
    assert!(finished.load(Ordering::SeqCst));
    s.update(&[foci[0]]);
    s.wait_idle(&mut res);

    let seven = ball([0, 0, 0], 1);
    assert_eq!(world.store().coords(), seven);
    // Even rounds run their first half at focus [0, 0, 0]; odd rounds their first half at
    // [4, 0, 0], where every op is refused.
    assert!(ok.len() >= 10 * ROUND / 4, "{} ops succeeded", ok.len());
    assert!(ok.len() < OPS, "every op succeeded");

    let (mut reference_writer, _residency) = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 2, 2]),
        &UniformSource(3),
        &test_table(),
    )
    .into_writer();
    let reference = std::sync::Arc::clone(reference_writer.world());
    for op in &ok {
        reference_writer.apply(op).unwrap();
    }
    assert_eq!(chunks_hash(&world, &seven), chunks_hash(&reference, &seven));
}

/// Rewrites the FNV-1a trailer of spill bytes after a patch.
fn reseal(bytes: &mut [u8]) {
    let n = bytes.len() - 8;
    let mut h = hash::Fnv1a::default();
    h.write(&bytes[..n]);
    bytes[n..].copy_from_slice(&h.finish().to_le_bytes());
}

/// Layers z 0..4 of `a`, the rest `b`.
fn halves(a: MaterialId, b: MaterialId) -> Brick {
    Brick::from_fn(|l| if l[2] < 4 { a } else { b })
}

/// A chunk of 512 two-material `Full` bricks (air and rock, the mask-only class) spills to
/// 32 B of header, 512 x 73 B (a tag and 72 B of class words) and an 8 B trailer: 37 416 B,
/// against 524 840 B (512 x 1025 B of raw ids) under version 1.
#[test]
fn a_two_material_chunk_spills_to_73_bytes_a_brick() {
    let mut chunk = Chunk::default();
    for slot in 0..CHUNK_BRICKS {
        chunk.set_brick(slot, halves(3, AIR));
    }
    let bytes = encode_spill(ORIGIN, &chunk, 7);
    assert_eq!(bytes.len(), 37_416);
    assert_eq!(32 + 512 * (1 + 2 * 512) + 8, 524_840);
    let (_, back) = decode_spill(&bytes, 7).unwrap();
    assert_eq!(back.bricks(), chunk.bricks());
}

/// Every class round-trips: `Uniform`, one material, two, three, sixteen and twenty.
#[test]
fn every_class_round_trips_through_a_spill_file() {
    let mut chunk = Chunk::default();
    let bricks = [
        Brick::Uniform(3),
        halves(AIR, 3),
        halves(2, 3),
        Brick::from_fn(|l| (index_in_brick(l) % 3) as MaterialId + 1),
        Brick::from_fn(|l| (index_in_brick(l) % 17) as MaterialId),
        Brick::from_fn(|l| (index_in_brick(l) % 20) as MaterialId + 1),
    ];
    for (slot, b) in bricks.iter().enumerate() {
        chunk.set_brick(slot, b.clone());
    }
    let classes: Vec<_> = bricks.iter().map(Brick::class).collect();
    use svet_world::packed::PackedClass::*;
    assert_eq!(
        classes,
        [
            None,
            Some(Mask),
            Some(Plane1),
            Some(Plane2),
            Some(Plane4),
            Some(Wide)
        ]
    );
    let bytes = encode_spill(ORIGIN, &chunk, 1);
    let (_, back) = decode_spill(&bytes, 1).unwrap();
    assert_eq!(back.bricks(), chunk.bricks());
}

/// A version-1 file reports `Version`; a palette out of order, or a plane bit under a clear
/// mask bit, reports `Corrupt`.
#[test]
fn old_versions_and_non_canonical_boxes_are_refused() {
    let mut chunk = Chunk::default();
    chunk.set_brick(0, halves(2, 3));
    let good = encode_spill(ORIGIN, &chunk, 1);
    // Slot 0's tag at byte 32 (2: Plane1), its 17 words from byte 33: mask 0..8, plane
    // 8..16, the palette in word 16.
    assert_eq!(good[32], 2);
    let word = |w: usize| 33 + 8 * w;

    let mut v1 = good.clone();
    v1[8..12].copy_from_slice(&1u32.to_le_bytes());
    reseal(&mut v1);
    assert_eq!(decode_spill(&v1, 1).err(), Some(SpillError::Version));

    let mut order = good.clone();
    let pal = word(16);
    let (a, b) = (
        order[pal..pal + 2].to_vec(),
        order[pal + 2..pal + 4].to_vec(),
    );
    order[pal..pal + 2].copy_from_slice(&b);
    order[pal + 2..pal + 4].copy_from_slice(&a);
    reseal(&mut order);
    assert_eq!(decode_spill(&order, 1).err(), Some(SpillError::Corrupt));

    // Every voxel is solid in this brick; make layer 7 air in the mask but leave its plane
    // bits set.
    let mut stray = good.clone();
    stray[word(7)..word(8)].copy_from_slice(&0u64.to_le_bytes());
    reseal(&mut stray);
    assert_eq!(decode_spill(&stray, 1).err(), Some(SpillError::Corrupt));

    assert!(decode_spill(&good, 1).is_ok());
}

/// Plan 0083 Phase 5 done-when 2: the origin chunk edited (the carve), evicted and spilled, then
/// covered by a stamp, reloads holding both the carve and the stamp's voxels, written once by
/// the placement; edited again over the stamp's voxels, evicted and spilled again, it reloads
/// with that edit and no second write of the stamp.
#[test]
fn a_spilled_chunk_reloads_with_the_placements_it_missed() {
    let dir = TempDir::new("spill-placement");
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let persist = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(dir.0.clone()),
        world_key: 7,
    };
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(persist, 2));
    carve_at_origin(&mut writer, &mut res, &mut s);
    move_away(&mut res, &mut s);
    assert_eq!(s.stats().spilled_chunks, 1);

    // An 8-voxel slab of material 5 across the carve's top, in the spilled chunk only.
    let slab = Prefab::new([8, 8, 2], vec![5; 128], None);
    let r = writer.stamp(&slab, [28, 28, 40], Rot::IDENTITY).unwrap();
    assert!(r.touched.is_empty() && r.changed_from.is_empty());
    assert_eq!(world.store().pending_placements(), 1);

    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.errors.is_empty(), "{:?}", ev.errors);
    assert_eq!(s.stats().restored_chunks, 1);
    assert_eq!(world.store().pending_placements(), 0);
    assert_eq!(world.store().placement_writes(), 1, "written once");
    assert_eq!(world.material_at([32, 32, 32]), Some(AIR), "the carve kept");
    assert_eq!(
        world.material_at([30, 30, 41]),
        Some(5),
        "the stamp written"
    );
    assert_eq!(
        world.material_at([30, 30, 39]),
        Some(AIR),
        "below the slab, carved"
    );

    // Carve through the slab, spill, reload: the carve stands, the stamp is not written again.
    writer
        .apply(&EditOp::sphere(
            center_of_voxel([30, 30, 41]),
            2 * FIXED_ONE,
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(world.material_at([30, 30, 41]), Some(AIR));
    let tally_before = world.store().placement_writes();
    move_away(&mut res, &mut s);
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);
    assert_eq!(
        world.store().placement_writes(),
        tally_before,
        "no second write"
    );
    assert_eq!(
        world.material_at([30, 30, 41]),
        Some(AIR),
        "the later carve kept"
    );
    assert_eq!(world.material_at([28, 28, 40]), Some(5));
}

/// The durable write leaves the file and no `.tmp` beside it, and replaces an older file whole.
#[test]
fn a_durable_write_leaves_no_temporary_file() {
    let dir = TempDir::new("durable-write");
    let path = dir.0.join("save.bin");
    write_durable(&path, b"first, longer contents").unwrap();
    write_durable(&path, b"second").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"second");
    assert_eq!(dir.files(), std::slice::from_ref(&path));
    assert_eq!(tmp_path(&path), dir.0.join("save.bin.tmp"));
}

/// A spill through the caller's file operations: the write lands there, not in the
/// directory, and a read it refuses is reported for its chunk, which stays out.
#[test]
fn the_spill_goes_through_the_callers_io() {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemIo {
        files: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
        refuse_reads: AtomicBool,
    }
    impl SpillIo for MemIo {
        fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), SpillError> {
            self.files
                .lock()
                .unwrap()
                .insert(path.to_owned(), bytes.to_vec());
            Ok(())
        }
        fn read(&self, path: &Path) -> Result<Vec<u8>, SpillError> {
            if self.refuse_reads.load(Ordering::SeqCst) {
                return Err(SpillError::Io);
            }
            self.files
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .ok_or(SpillError::Io)
        }
        fn remove(&self, path: &Path) {
            self.files.lock().unwrap().remove(path);
        }
    }

    let dir = TempDir::new("spill-io");
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let persist = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(dir.0.clone()),
        world_key: 1,
    };
    let io = Arc::new(MemIo::default());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(persist, 2));
    s.set_spill_io(io.clone());
    carve_at_origin(&mut writer, &mut res, &mut s);
    move_away(&mut res, &mut s);
    assert!(dir.files().is_empty());
    assert_eq!(io.files.lock().unwrap().len(), 1);

    io.refuse_reads.store(true, Ordering::SeqCst);
    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert_eq!(
        ev.errors,
        [StreamError::Spill {
            coord: ORIGIN,
            kind: SpillError::Io
        }]
    );
    assert!(!world.store().contains(ORIGIN));
    assert_eq!(io.files.lock().unwrap().len(), 1);
}

#[derive(Default)]
struct RaceMemIo(std::sync::Mutex<std::collections::BTreeMap<PathBuf, Vec<u8>>>);

impl SpillIo for RaceMemIo {
    fn write(&self, path: &std::path::Path, bytes: &[u8]) -> Result<(), SpillError> {
        self.0
            .lock()
            .unwrap()
            .insert(path.to_owned(), bytes.to_vec());
        Ok(())
    }
    fn read(&self, path: &std::path::Path) -> Result<Vec<u8>, SpillError> {
        self.0
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or(SpillError::Io)
    }
    fn remove(&self, path: &std::path::Path) {
        self.0.lock().unwrap().remove(path);
    }
}

type CursorEntry = (ChunkCoord, u8, [u64; 8]);

fn drain_cursor_into(
    world: &World,
    cursor: &mut svet_world::layout::ChangeCursor,
    mirror: &mut std::collections::BTreeMap<ChunkCoord, Chunk>,
    log: &mut Vec<CursorEntry>,
) {
    use svet_world::layout::{Bricks, Change, ChunkState};
    loop {
        let batch = world.changes(cursor, 256);
        for Change {
            chunk: coord,
            state,
            bricks,
        } in batch.entries
        {
            match state {
                ChunkState::Full => {
                    let Some(c) = world.store().get(coord) else {
                        continue;
                    };
                    let c = c.read().unwrap();
                    match bricks {
                        Bricks::WholeChunk => {
                            mirror.insert(coord, c.clone());
                            log.push((coord, 1, [u64::MAX; 8]));
                        }
                        Bricks::Union(mask) => {
                            let entry = mirror.entry(coord).or_default();
                            for slot in 0..CHUNK_BRICKS {
                                if (mask[slot / 64] >> (slot % 64)) & 1 != 0 {
                                    entry.set_brick(slot, c.brick(slot).clone());
                                }
                            }
                            log.push((coord, 2, mask));
                        }
                    }
                }
                ChunkState::Lod | ChunkState::Gone => {
                    mirror.remove(&coord);
                    log.push((coord, 0, [0; 8]));
                }
            }
        }
        if !batch.more {
            break;
        }
    }
}

fn run_seeded_three_way(seed: u64) -> (u64, Vec<CursorEntry>) {
    let mut rng = SplitMix64(seed);
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let persist = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(PathBuf::from("mem-spill")),
        world_key: 42,
    };
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(persist, 1));
    s.set_spill_io(Arc::new(RaceMemIo::default()));
    s.set_lockstep(true);

    let mut cursor = svet_world::layout::ChangeCursor::new();
    let mut mirror = std::collections::BTreeMap::new();
    let mut log = Vec::new();
    let foci = [
        at_chunk([0, 0, 0]),
        at_chunk([4, 0, 0]),
        at_chunk([0, 4, 0]),
    ];
    let prefab = Prefab::uniform([6, 6, 6], 5);

    for step in 0..48 {
        if step % 6 == 0 {
            let focus = foci[(rng.next_u64() as usize) % foci.len()];
            s.update(&[focus]);
            let ev = s.wait_idle(&mut res);
            assert!(ev.errors.is_empty(), "step {step}: {:?}", ev.errors);
        }
        let resident = world.store().coords();
        if !resident.is_empty() {
            let c = resident[(rng.next_u64() as usize) % resident.len()];
            let base = c.min_voxel().0;
            let p = [0, 1, 2].map(|k| base[k] + (rng.range(8, 54) as i32));
            if step % 5 == 0 {
                writer.stamp(&prefab, p, Rot::IDENTITY).unwrap();
            } else {
                let mode = if step % 2 == 0 {
                    Mode::Carve
                } else {
                    Mode::Fill(4)
                };
                writer
                    .apply(&EditOp::sphere(center_of_voxel(p), 4 * FIXED_ONE, mode))
                    .unwrap();
            }
        }
        drain_cursor_into(&world, &mut cursor, &mut mirror, &mut log);
        assert_eq!(mirror.len(), world.store().coords().len(), "step {step}");
        for coord in world.store().coords() {
            let live = world.store().get(coord).unwrap();
            assert_eq!(
                mirror[&coord].bricks(),
                live.read().unwrap().bricks(),
                "step {step} chunk {coord:?}"
            );
        }
    }

    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.errors.is_empty(), "{:?}", ev.errors);
    drain_cursor_into(&world, &mut cursor, &mut mirror, &mut log);
    assert!(s.stats().restored_chunks > 0, "expected spill reloads");
    let coords = world.store().coords();
    (chunks_hash(&world, &coords), log)
}

/// Plan 0148 Phase 1: a seeded 3-way test driving `WorldWriter` edits, `Streamer`
/// eviction/spill/reload and `ChangeCursor` drainage reproduces identical final chunk hashes
/// and cursor sequences across runs, and a concurrent 3-thread pass keeps the cursor mirror
/// consistent with the live world.
#[test]
fn seeded_three_way_writer_streamer_spill_and_cursor_reproduces_identically() {
    let (hash_a, log_a) = run_seeded_three_way(0x0148_0001);
    let (hash_b, log_b) = run_seeded_three_way(0x0148_0001);
    assert_eq!(hash_a, hash_b, "final chunk hashes must match across runs");
    assert_eq!(log_a, log_b, "cursor sequences must match across runs");
    assert!(!log_a.is_empty());

    // Concurrent 3-thread race: WorldWriter edits, Streamer evict/spill/reload, ChangeCursor drain.
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let persist = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(PathBuf::from("mem-spill-mt")),
        world_key: 99,
    };
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(persist, 2));
    s.set_spill_io(Arc::new(RaceMemIo::default()));
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);

    let done = Arc::new(AtomicBool::new(false));
    let start = Arc::new(Barrier::new(3));
    let after_stream = Arc::new(Barrier::new(2));

    let w_done = Arc::clone(&done);
    let w_start = Arc::clone(&start);
    let w_after_stream = Arc::clone(&after_stream);
    let writer_thread = std::thread::spawn(move || {
        let mut rng = SplitMix64(0x0148_0002);
        let mut ok_edits = 0usize;
        w_start.wait();
        for _ in 0..80 {
            let p = [0, 1, 2].map(|_| rng.range(10, 50) as i32);
            if writer
                .apply(&EditOp::sphere(
                    center_of_voxel(p),
                    3 * FIXED_ONE,
                    Mode::Carve,
                ))
                .is_ok()
            {
                ok_edits += 1;
            }
        }
        // Wait for the streamer's final reload of `[0, 0, 0]` so at least one edit lands even if
        // the OS scheduled all 80 race attempts while `[0, 0, 0]` was spilled.
        w_after_stream.wait();
        if ok_edits == 0 {
            let p = [0, 1, 2].map(|_| rng.range(10, 50) as i32);
            writer
                .apply(&EditOp::sphere(
                    center_of_voxel(p),
                    3 * FIXED_ONE,
                    Mode::Carve,
                ))
                .expect("chunk [0, 0, 0] is resident after reload");
            ok_edits += 1;
        }
        w_done.store(true, Ordering::Release);
        ok_edits
    });

    let c_done = Arc::clone(&done);
    let c_start = Arc::clone(&start);
    let c_world = Arc::clone(&world);
    let cursor_thread = std::thread::spawn(move || {
        let mut cursor = svet_world::layout::ChangeCursor::new();
        let mut mirror = std::collections::BTreeMap::new();
        let mut sink = Vec::new();
        c_start.wait();
        while !c_done.load(Ordering::Acquire) {
            drain_cursor_into(&c_world, &mut cursor, &mut mirror, &mut sink);
        }
        (cursor, mirror)
    });

    start.wait();
    for i in 0..24 {
        let reload = i % 2 == 1;
        let focus = if reload {
            at_chunk([0, 0, 0])
        } else {
            at_chunk([4, 0, 0])
        };
        s.update(&[focus]);
        let ev = if reload {
            // Let `[0, 0, 0]` finish reloading so live edits can land before the next spill.
            s.wait_idle(&mut res)
        } else {
            s.poll(&mut res)
        };
        assert!(ev.errors.is_empty(), "{:?}", ev.errors);
    }
    after_stream.wait();
    let ok_edits = writer_thread.join().unwrap();
    assert!(ok_edits > 0);
    let (mut cursor, mut mirror) = cursor_thread.join().unwrap();

    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.errors.is_empty(), "{:?}", ev.errors);
    let mut sink = Vec::new();
    drain_cursor_into(&world, &mut cursor, &mut mirror, &mut sink);
    assert_eq!(mirror.len(), world.store().coords().len());
    for coord in world.store().coords() {
        let live = world.store().get(coord).unwrap();
        assert_eq!(mirror[&coord].bricks(), live.read().unwrap().bricks());
    }
}
