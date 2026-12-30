//! The store's writers exercised from inside the crate: they are `pub(crate)` without the
//! feature `test-support`, and this crate's doctests check that a caller outside cannot reach
//! them, so the tests that call them live here rather than under `tests/`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::sync::{Arc, Barrier, mpsc};

use crate::layout::{Brick, BrickCensus, Chunk, index_in_brick};
use crate::lod::{ChunkMips, ClipChunk, ClipCoord};
use crate::persist::PersistConfig;
use crate::stream::Residency;
use crate::*;

// The census.

/// Rows carry properties, so the table is built here: air, rock 1, ore 2, glass 3
/// (`TRANSLUCENT`), then 4..=20.
fn table() -> MaterialTable {
    let mut t = MaterialTable::new();
    assert_eq!(t.push(Material::named("rock")), 1);
    assert_eq!(t.push(Material::named("ore")), 2);
    let mut glass = Material::named("glass");
    glass.flags = MaterialFlags::TRANSLUCENT;
    assert_eq!(t.push(glass), 3);
    for i in 4..=20u16 {
        assert_eq!(t.push(Material::named(format!("m{i}"))), i);
    }
    t
}

/// Slot 0 `Uniform(rock)`, slot 1 `{air, rock}`, slot 2 `{rock, ore}`, slot 3 seventeen
/// materials (4 to 20, no air), slot 4 `{rock, glass}`, slot 5 `{air, glass}`; the rest air.
struct SixSlots;

impl WorldSource for SixSlots {
    fn chunk(&self, _: ChunkCoord, out: &mut Chunk) {
        let half = |a: MaterialId, b: MaterialId| Brick::from_fn(|l| if l[2] < 4 { a } else { b });
        out.set_brick(0, Brick::Uniform(1));
        out.set_brick(1, half(AIR, 1));
        out.set_brick(2, half(1, 2));
        out.set_brick(
            3,
            Brick::from_fn(|l| 4 + (index_in_brick(l) % 17) as MaterialId),
        );
        out.set_brick(4, half(1, 3));
        out.set_brick(5, half(AIR, 3));
    }
}

#[test]
fn mip_bricks_are_counted_apart_from_bricks() {
    let world = World::new(&table());
    let mut chunk = Chunk::default();
    SixSlots.chunk(ChunkCoord([0, 0, 0]), &mut chunk);
    world.insert_lod(ChunkCoord([0, 0, 0]), ChunkMips::build(&chunk).into());
    let c = world.brick_census();
    assert_eq!(c.bricks, BrickCensus::default());
    let m = c.mip_bricks;
    assert_eq!(m.slots, 75);
    assert_eq!(m.uniform + m.full(), 75);
    assert!(m.full() > 0);
}

/// `World::scans` counts one per `coords()` and `lod_coords()` call, and nothing for the
/// lookups `contains` and `get`, the length, an insert or a removal.
#[test]
fn scans_count_the_walks_and_not_the_lookups() {
    let world = World::new(&table());
    assert_eq!(world.scans(), 0);
    let (a, b) = (ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0]));
    world.store().insert(a, Chunk::default());
    let mut chunk = Chunk::default();
    SixSlots.chunk(b, &mut chunk);
    world.insert_lod(b, ChunkMips::build(&chunk).into());
    for _ in 0..5 {
        assert!(world.store().contains(a));
        let ha = world.store().get(a).unwrap();
        assert!(ha.ptr_eq(&world.store().get(a).unwrap()));
        assert_eq!(ha.strong_count(), 2);
        assert!(world.store().get(b).is_none());
        assert!(world.lod(b).is_some());
        assert_eq!(world.store().len(), 1);
    }
    assert_eq!(world.scans(), 0);
    assert_eq!(world.store().coords(), vec![a]);
    assert_eq!(world.scans(), 1);
    assert_eq!(world.lod_coords(), vec![b]);
    assert_eq!(world.scans(), 2);
    world.store().coords();
    world.lod_coords();
    world.lod_coords();
    assert_eq!(world.scans(), 5);
    world.store().remove(a);
    world.remove_lod(b);
    assert_eq!(world.scans(), 5);
}

// The clip chunks.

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

/// `World::clips_in_window` matches a filtered `World::clip_coords` across empty, sparse
/// (`entering > clips.len()`) and dense (`entering <= clips.len()`) worlds, single-axis and
/// diagonal window shifts, and level isolation, in exact ascending `ClipCoord` order.
#[test]
fn clips_in_window_matches_clip_coords_across_moves_and_exclusions() {
    let w = World::new(&MaterialTable::new());
    let empty_chunk = Arc::new(ClipChunk::Uniform(AIR));
    let reference = |world: &World, level: u8, min: [i32; 3], edge: i32, ex: Option<[i32; 3]>| {
        let in_box =
            |c: [i32; 3], lo: [i32; 3]| (0..3).all(|a| c[a] >= lo[a] && c[a] - lo[a] < edge);
        world
            .clip_coords()
            .into_iter()
            .filter(|at| {
                at.level == level
                    && in_box(at.chunk.0, min)
                    && !ex.is_some_and(|old| in_box(at.chunk.0, old))
            })
            .collect::<Vec<_>>()
    };

    assert!(w.clips_in_window(1, [0, 0, 0], 4, None).is_empty());
    assert!(w.clips_in_window(1, [0, 0, 0], 0, None).is_empty());

    // Sparse world: `entering > clips.len()` takes the map-scan branch.
    for (level, c) in [
        (1, [-2, 0, 1]),
        (1, [1, 2, 0]),
        (1, [2, 2, 2]),
        (2, [1, 2, 0]),
    ] {
        w.insert_clip(ClipCoord::new(level, c), Arc::clone(&empty_chunk));
    }
    for (min, edge, ex) in [
        ([-2, -2, -2], 5, None),
        ([-1, -1, -1], 5, Some([-2, -2, -2])),
        ([0, 0, 0], 4, Some([0, 0, 0])),
    ] {
        assert_eq!(
            w.clips_in_window(1, min, edge, ex),
            reference(&w, 1, min, edge, ex),
            "sparse min={min:?} edge={edge} ex={ex:?}"
        );
    }

    // Populate 600 clip chunks across levels 1 and 2 so both 1-axis shifts (`entering = 25`)
    // and whole-window probes (`entering = 125`) take the slab-probe branch (`entering <= len`).
    for x in -5..5i32 {
        for y in -5..5i32 {
            for z in -3..3i32 {
                if (x + y + z).rem_euclid(2) == 0 {
                    w.insert_clip(ClipCoord::new(1, [x, y, z]), Arc::clone(&empty_chunk));
                }
                if (x + y + z).rem_euclid(3) == 0 {
                    w.insert_clip(ClipCoord::new(2, [x, y, z]), Arc::clone(&empty_chunk));
                }
            }
        }
    }
    for level in [1u8, 2] {
        for (min, edge, ex) in [
            ([-2, -2, -2], 5, None),
            ([-1, -2, -2], 5, Some([-2, -2, -2])),
            ([-2, -1, -2], 5, Some([-2, -2, -2])),
            ([-2, -2, -1], 5, Some([-2, -2, -2])),
            ([-2, -2, -3], 5, Some([-2, -2, -2])),
            ([0, 1, -1], 5, Some([-1, -1, -2])),
            ([3, 3, 1], 5, Some([-2, -2, -2])),
            ([-2, -2, -2], 5, Some([-2, -2, -2])),
        ] {
            let got = w.clips_in_window(level, min, edge, ex);
            let want = reference(&w, level, min, edge, ex);
            assert_eq!(
                got, want,
                "dense level={level} min={min:?} edge={edge} ex={ex:?}"
            );
        }
    }
}

// The store's write lock against edits.

/// Rows 0 (air), 1..=5 (plain), with 4 flagged indestructible.
fn test_table() -> MaterialTable {
    let mut t = MaterialTable::new();
    for i in 1..=5u16 {
        let mut m = Material::named(format!("m{i}"));
        if i == 4 {
            m.flags = MaterialFlags::INDESTRUCTIBLE;
        }
        assert_eq!(t.push(m), i);
    }
    t
}

fn config(r_full: i32, r_lod: i32, hysteresis: i32, workers: usize) -> StreamConfig {
    StreamConfig {
        residency: Residency {
            r_full,
            r_lod,
            hysteresis,
            clip: None,
        },
        workers,
        persist: PersistConfig::default(),
    }
}

fn solid3_streamer(workers: usize) -> (Arc<World>, crate::Residency, Streamer) {
    let (_, res) = World::new(&test_table()).into_writer();
    (
        Arc::clone(res.world()),
        res,
        Streamer::new(Arc::new(UniformSource(3)), config(2, 2, 1, workers)),
    )
}

/// `apply` takes the store map's read lock: while another thread holds the write lock, an
/// op does not run. The holder evicts the op's chunk before releasing, so an op that checked
/// residency without waiting would have succeeded; one that waited is refused.
#[test]
fn apply_waits_for_the_store_write_lock() {
    let (world, mut res, mut s) = solid3_streamer(2);
    s.update(&[VoxelCoord([0, 0, 0])]);
    s.wait_idle(&mut res);
    let target = ChunkCoord([0, 0, 0]);

    let barrier = Arc::new(Barrier::new(2));
    let (started_tx, started_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let mut guard = world.store().write_lock();
    let editor = {
        let world = world.clone();
        let barrier = barrier.clone();
        // determinism: results independent of thread order, asserted by
        // src/store/tests.rs::apply_waits_for_the_store_write_lock
        std::thread::spawn(move || {
            barrier.wait();
            started_tx.send(()).unwrap();
            let r = world.apply(&EditOp::sphere(
                center_of_voxel([32, 32, 32]),
                3 * FIXED_ONE,
                Mode::Carve,
            ));
            done_tx.send(r).unwrap();
        })
    };
    barrier.wait();
    started_rx.recv().unwrap();
    // The editor is running and cannot finish while the guard lives.
    for _ in 0..10_000 {
        std::thread::yield_now();
        assert_eq!(done_rx.try_recv(), Err(TryRecvError::Empty));
    }
    assert!(guard.remove(target).is_some());
    drop(guard);

    let r = done_rx.recv().unwrap();
    editor.join().unwrap();
    assert_eq!(r, Err(EditError::NotResident(target)));
}

/// `apply` keeps the map read lock until its last write: a thread that takes the store's
/// write lock never sees an op half done. The main thread holds the op's second chunk, so the
/// op stalls after writing its first; were the map lock released before the writes, the
/// locker would get in there and find the first chunk carved while the op is still stalled.
#[test]
fn the_store_write_lock_never_sees_half_an_op() {
    let (world, mut res, mut s) = solid3_streamer(2);
    s.update(&[VoxelCoord([0, 0, 0])]);
    s.wait_idle(&mut res);
    let second = world.store().get(ChunkCoord([1, 0, 0])).unwrap();
    let held = second.write();
    let released = Arc::new(AtomicBool::new(false));

    let editor = {
        let world = world.clone();
        // determinism: results independent of thread order, asserted by
        // src/store/tests.rs::the_store_write_lock_never_sees_half_an_op
        std::thread::spawn(move || {
            world
                .apply(&EditOp::sphere(
                    center_of_voxel([64, 32, 32]),
                    4 * FIXED_ONE,
                    Mode::Carve,
                ))
                .unwrap()
        })
    };
    for _ in 0..10_000 {
        std::thread::yield_now();
    }
    let locker = {
        let (world, released) = (world.clone(), released.clone());
        // determinism: results independent of thread order, asserted by
        // src/store/tests.rs::the_store_write_lock_never_sees_half_an_op
        std::thread::spawn(move || {
            let map = world.store().write_lock();
            let chunk = map.get(ChunkCoord([0, 0, 0])).unwrap();
            let chunk = chunk.read().unwrap();
            let v = VoxelCoord([62, 32, 32]);
            let first = chunk.brick(v.brick_slot()).get(v.index_in_brick());
            (first, released.load(Ordering::SeqCst))
        })
    };
    for _ in 0..10_000 {
        std::thread::yield_now();
    }
    released.store(true, Ordering::SeqCst);
    drop(held);
    let r = editor.join().unwrap();
    assert_eq!(r.touched, [ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0])]);
    let (first, was_released) = locker.join().unwrap();
    assert!(
        first == 3 || was_released,
        "the locker saw the first chunk carved while the op was stalled on the second"
    );
}
