//! The GPU mirror's budgets: a world past the reservation fails untouched, the pressure follows
//! whichever of the units and the records runs out, a sync short of pages defers whole chunks,
//! and a sync stops at its time budget keeping what it sized.

mod support;

use support::*;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ChunkMips, MIP_LEVELS};

use std::sync::Arc;
use svet_render::{GpuWorld, GpuWorldConfig, MirrorWindow, internals::SyncPoint, wgpu};
use svet_render::{
    internals::FULL_BIT, internals::PAGE_BYTES, internals::PLACEHOLDER_BYTES,
    internals::RECORD_MASK, internals::RECORD_WORDS, internals::bin_of,
};
use svet_world::packed::PackedClass;
use svet_world::*;

/// The same 36 chunks under a budget of four pages and their records, on uncapped shards:
/// the budget is the limit; the first sync uploads 10 chunks, and the next, with nothing
/// freed, writes nothing.
#[test]
fn a_world_past_the_budget_fails_and_leaves_the_mirror_untouched() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [4, 3, 3]),
        &Checker,
        &numbered_table(2),
    );
    let budget = pages_budget(4, 36);
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: budget,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    assert!(gpu.shard_layout().capacity() > 4 * 4096);
    assert_eq!(gpu.reserved_units(), 4 * 4096);
    assert_eq!(gpu.reserved_records(), 36);
    assert!(gpu.allocated_bytes() <= budget);
    assert_eq!(gpu.allocated_bytes(), gpu.shard_layout().reserved_bytes());
    partial_then_empty(
        &mut gpu,
        &world,
        10,
        26,
        svet_render::GpuWorldError::PoolTooLarge {
            needed: 5 * PAGE_BYTES,
            limit: 4 * PAGE_BYTES,
        },
    );

    // Exactly the reservation: 8 chunks of 512 `Full` bricks take 4096 slots, three pages of
    // 1365 and one slot of a fourth.
    let fits = World::generate(
        ChunkExtent::new([0, 0, 0], [4, 2, 1]),
        &Checker,
        &numbered_table(2),
    );
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: pages_budget(4, 8),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(fits.extent()))
        },
    );
    let st = sync_now(&mut gpu, &fits).unwrap();
    assert_eq!(st.bricks, 4096);
    assert_eq!(gpu.pool_units(), gpu.reserved_units());
    assert_eq!(gpu.bin_stats()[bin_of(3)].spare, 4 * 1365 - 4096);
}

/// Pressure on units: a fixed window whose `Full` bricks fill more than 0.9 of a six-page
/// reservation, with records far from full.
#[test]
fn pressure_follows_the_units_when_they_run_out() {
    let Some((device, queue)) = device() else {
        return;
    };
    // 15 chunks of 512 `Full` bricks of 3 units: 23 040 of 24 576 units.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [5, 3, 1]),
        &Checker,
        &numbered_table(2),
    );
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: pages_budget(6, 40),
            record_chunks: Some(40),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    assert_eq!(
        (gpu.reserved_units(), gpu.reserved_records()),
        (6 * 4096, 40)
    );
    sync_now(&mut gpu, &world).unwrap();
    let (units, records) = pressure_terms(&gpu);
    assert_eq!(units, 23_040.0 / 24_576.0);
    assert!(units > 0.9 && records < 0.5, "{units} {records}");
    assert_pressure(&gpu);
    assert!((f64::from(gpu.pressure()) - units).abs() < 1e-6);
}

/// Pressure on records: uniform chunks take no slot, and 37 of 40 records read past 0.9
/// with units at 0. A mirror given `record_chunks` reserves exactly that many, and its
/// reservation is still the budget rounded down.
#[test]
fn pressure_follows_the_records_when_they_run_out() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = MaterialTable::new();
    let rock = t.push(Material::named("rock"));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [37, 1, 1]),
        &UniformSource(rock),
        &t,
    );
    let budget = pages_budget(1, 40);
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: budget,
            record_chunks: Some(40),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    assert_eq!(gpu.reserved_records(), 40);
    assert_eq!(gpu.allocated_bytes(), gpu.shard_layout().reserved_bytes());
    assert!(gpu.allocated_bytes() <= budget);
    assert!(budget - gpu.allocated_bytes() < PAGE_BYTES + PLACEHOLDER_BYTES);
    sync_now(&mut gpu, &world).unwrap();
    let (units, records) = pressure_terms(&gpu);
    assert_eq!(units, 0.0);
    assert_eq!(records, 37.0 / 40.0);
    assert!(records > 0.9);
    assert!((f64::from(gpu.pressure()) - records).abs() < 1e-6);
}

/// A selection whose net need exceeds the reservation writes what fits net of its frees: ten
/// `Checker` chunks on four pages of 3-unit slots (340 spare), one of them demoted (freeing
/// 512) while two new full chunks need 1024. The demotion and the nearer new chunk upload, the
/// farther waits; the next sync, its nearest chunk alone not fitting and no demotion behind
/// it, is empty and writes nothing.
#[test]
fn a_selection_past_the_reservation_net_of_its_frees_still_fails_untouched() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, chunks, _) = tier_world();
    for x in 0..10 {
        to_full(&world, x, &chunks);
    }
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: pages_budget(4, 12),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    gpu.set_focus(VoxelCoord([1, 1, 1]));
    sync_now(&mut gpu, &world).unwrap();
    assert_eq!(gpu.bin_stats()[bin_of(3)].spare, 4 * 1365 - 5120);
    let own = Arc::new(ChunkMips::build(&chunks[0].read().unwrap()));
    to_lod(&world, 0, &own);
    for x in 10..12 {
        to_full(&world, x, &chunks);
    }
    let st = sync_now(&mut gpu, &world).unwrap();
    assert_eq!(
        (st.chunks, st.deferred_chunks, st.pending_chunks),
        (2, 1, 1)
    );
    assert!(gpu.is_lod(ChunkCoord([0, 0, 0])));
    assert!(gpu.is_mirrored(ChunkCoord([10, 0, 0])));
    assert!(!gpu.is_mirrored(ChunkCoord([11, 0, 0])));
    assert_eq!(gpu.live_bricks(), 5120);
    let (bytes, mirrored, live) = (
        svet_render::debug::bytes_written(&gpu),
        gpu.mirrored_chunks(),
        gpu.live_units(),
    );
    let err = sync_now(&mut gpu, &world).unwrap_err();
    assert_eq!(
        err,
        svet_render::GpuWorldError::PoolTooLarge {
            needed: 5 * PAGE_BYTES,
            limit: 4 * PAGE_BYTES,
        }
    );
    assert_eq!(svet_render::debug::bytes_written(&gpu), bytes);
    assert_eq!(gpu.mirrored_chunks(), mirrored);
    assert_eq!(gpu.live_units(), live);
    assert_eq!(gpu.pending_chunks(), 1);
}

/// Record words and table entry the GPU holds for `coord`.
fn record_and_entry(rb: &Readback, gpu: &GpuWorld, coord: ChunkCoord) -> (Vec<u32>, u32) {
    let t = rb.table[svet_render::debug::table_index(gpu, coord) as usize];
    let rec = (t & RECORD_MASK) as usize;
    (rb.records[rec * RECORD_WORDS..][..RECORD_WORDS].to_vec(), t)
}

/// Five materials in turn, `1 + (x + 2 y + 3 z) % 5`: every brick four planes, 6 units, 682
/// slots a page.
struct Five;

impl WorldSource for Five {
    fn chunk(&self, _: ChunkCoord, out: &mut Chunk) {
        for slot in 0..CHUNK_BRICKS {
            out.set_brick(
                slot,
                Brick::from_fn(|l| 1 + ((l[0] + 2 * l[1] + 3 * l[2]) % 5) as u16),
            );
        }
    }
}

/// One page short: eight LOD-only chunks (their `Mixed` mips in 2- and 3-unit pages) are
/// promoted, nearest first, to `Five` chunks onto a reservation of those pages and four more.
/// Five chunks' 2560 bricks of 6 units take the four pages (682 a page); the sixth would need a
/// fifth. The sync returns `Ok`: the five nearest read back to their voxels, the other three
/// are deferred and pending, and nothing of theirs was written (their LOD records and table
/// entries read back as before, still decoding to their mips; they wait whole, as the feed
/// named their inserts). After three demotions free their slots, the next sync uploads them.
#[test]
fn one_page_short_uploads_the_nearest_and_defers_the_rest_untouched() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, checker, mixed) = tier_world();
    let five = World::generate(world.extent(), &Five, &numbered_table(5));
    let chunks: Vec<SharedChunk> = (0..12)
        .map(|x| five.store().remove(ChunkCoord([x, 0, 0])).unwrap())
        .collect();
    for x in 0..8 {
        world.insert_lod(ChunkCoord([x, 0, 0]), mixed[x as usize].clone());
    }
    let mip_pages = pages_taken(&device, &queue, &world);
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: pages_budget(u64::from(mip_pages) + 4, 12),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    gpu.set_focus(VoxelCoord([1, 1, 1]));
    sync_now(&mut gpu, &world).unwrap();
    assert_eq!(gpu.pages_issued(), mip_pages);
    let mips_before = gpu.live_bricks();
    let rb = Readback::new(&device, &queue, &gpu);
    let before: Vec<_> = (5..8)
        .map(|x| record_and_entry(&rb, &gpu, ChunkCoord([x, 0, 0])))
        .collect();

    for x in 0..8 {
        world.remove_lod(ChunkCoord([x, 0, 0]));
        to_full(&world, x, &chunks);
    }
    let st = sync_now(&mut gpu, &world).unwrap();
    assert_eq!(st.chunks, 5);
    assert_eq!(st.deferred_chunks, 3);
    assert_eq!(st.pending_chunks, 3);
    assert_eq!(gpu.bin_stats()[bin_of(6)].live, 5 * 512);
    let freed: u32 = (0..5).map(|x| mixed[x].full_bricks() as u32).sum();
    assert_eq!(gpu.live_bricks(), mips_before - freed + 5 * 512);
    let rb = Readback::new(&device, &queue, &gpu);
    for x in 0..5 {
        rb.assert_chunk(&gpu, &world, ChunkCoord([x, 0, 0]));
    }
    for (i, x) in (5..8).enumerate() {
        let c = ChunkCoord([x, 0, 0]);
        assert!(gpu.is_lod(c), "{c:?} keeps its LOD record");
        assert_eq!(record_and_entry(&rb, &gpu, c), before[i], "{c:?}");
        // The world holds it full now; its record still decodes to the mips it was built from.
        let lod_world = World::new(&mixed_table());
        lod_world.insert_lod(c, mixed[x as usize].clone());
        rb.assert_lod(&gpu, &lod_world, c);
        assert_eq!(
            svet_render::debug::queued_bricks(&gpu, c),
            [u64::MAX; 8],
            "{c:?}"
        );
    }

    // Demote the three nearest (to a checkerboard's uniform mips): their slots free.
    for x in 0..3 {
        let own = Arc::new(ChunkMips::build(&checker[x as usize].read().unwrap()));
        to_lod(&world, x, &own);
    }
    let st = sync_now(&mut gpu, &world).unwrap();
    assert_eq!(st.deferred_chunks, 0);
    assert_eq!(st.pending_chunks, 0);
    let rb = Readback::new(&device, &queue, &gpu);
    for x in 3..8 {
        rb.assert_chunk(&gpu, &world, ChunkCoord([x, 0, 0]));
    }
    for x in 0..3 {
        rb.assert_lod(&gpu, &world, ChunkCoord([x, 0, 0]));
    }
}

/// A chunk whose bricks move bins past the pool is deferred whole: on a two-page pool (a page
/// of 2-unit slots holding a `Floor` chunk, a page of 3-unit slots holding two `Checker`
/// chunks), two new materials above the floor turn the floor's 64 bricks into 4-unit bricks,
/// for which no page is left. The sync is empty; the floor chunk's record and table entry
/// read back as before and still decode to the voxels it had, and it waits with the bricks the
/// fills changed.
#[test]
fn a_chunk_whose_bricks_move_past_the_pool_is_deferred_whole() {
    let Some((device, queue)) = device() else {
        return;
    };
    let extent = ChunkExtent::new([0, 0, 0], [3, 1, 1]);
    let (mut writer, _residency) =
        World::generate(extent, &FloorAndChecker, &numbered_table(3)).into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: pages_budget(2, 3),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(extent))
        },
    );
    let c = ChunkCoord([0, 0, 0]);
    gpu.set_focus(VoxelCoord([1, 1, 1]));
    sync_now(&mut gpu, &world).unwrap();
    assert_eq!(gpu.pages_issued(), 2);
    let live = gpu.live_units();
    assert_eq!(live, 64 * 2 + 1024 * 3);
    let snapshot = |gpu: &GpuWorld| {
        let rb = Readback::new(&device, &queue, gpu);
        let voxels: Vec<Vec<u16>> = (0..CHUNK_BRICKS)
            .filter_map(|i| gpu.entry(c, i).filter(|e| e & FULL_BIT != 0))
            .map(|e| rb.voxels(e))
            .collect();
        (record_and_entry(&rb, gpu, c), voxels)
    };
    let before = snapshot(&gpu);

    for (m, z) in [(2, 4), (3, 5)] {
        let r = writer
            .apply(&EditOp::box_(
                center_of_voxel([0, 0, z]),
                center_of_voxel([64, 64, z + 1]),
                Mode::Fill(m),
            ))
            .unwrap();
        assert_eq!(r.changed_from, [(0, 64 * 64)]);
    }
    let written = svet_render::debug::bytes_written(&gpu);
    let err = sync_now(&mut gpu, &world).unwrap_err();
    assert_eq!(
        svet_render::debug::bytes_written(&gpu),
        written,
        "an empty sync writes nothing"
    );
    assert_eq!(
        err,
        svet_render::GpuWorldError::PoolTooLarge {
            needed: 3 * PAGE_BYTES,
            limit: 2 * PAGE_BYTES,
        }
    );
    assert_eq!(snapshot(&gpu), before);
    assert_eq!(gpu.pending_chunks(), 1);
    assert_eq!(gpu.live_units(), live);
    // The fills wrote voxel layers z 4 and 5: the bricks of brick layer 0, slots 0..64.
    assert_eq!(
        svet_render::debug::queued_bricks(&gpu, c),
        [u64::MAX, 0, 0, 0, 0, 0, 0, 0],
        "the deferred chunk waits with the bricks the fills changed"
    );
}

/// A page the sync allocates into is not credited free by a later demotion's frees. Two pages
/// of 3-unit slots: x = 0 LOD-only with uniform mips, x = 1..4 full (1536 bricks; page 1 holds
/// 171 of x = 3's, its cursor short of the page end). One sync promotes x = 0 to a chunk of 64
/// two-material bricks (onto page 1's cursor), demotes x = 3 (freeing its slots, page 1's 171
/// among them) and adds a LOD-only x = 4 whose `Mixed` mips need a page of 2-unit slots. The
/// bin took spare slots first, so the demotion's frees are credited as slots, not as an
/// emptied page 1: x = 4 is deferred whole, and the sync is `Ok`.
#[test]
fn a_page_the_sync_allocated_into_is_not_credited_free() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, chunks, mixed) = tier_world();
    let own: Vec<Arc<ChunkMips>> = chunks
        .iter()
        .map(|c| Arc::new(ChunkMips::build(&c.read().unwrap())))
        .collect();
    world.insert_lod(ChunkCoord([0, 0, 0]), own[0].clone());
    for x in 1..4 {
        to_full(&world, x, &chunks);
    }
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: pages_budget(2, 12),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    gpu.set_focus(VoxelCoord([1, 1, 1]));
    sync_now(&mut gpu, &world).unwrap();
    assert_eq!(gpu.live_bricks(), 3 * 512);
    assert_eq!(gpu.pages_issued(), 2);

    // Material 1 below z = 2 and 2 at z = 2: 64 two-material bricks.
    struct TwoLayer;
    impl WorldSource for TwoLayer {
        fn chunk(&self, _: ChunkCoord, out: &mut Chunk) {
            for slot in 0..CHUNK_BRICKS {
                let b = brick_of_slot(slot);
                out.set_brick(
                    slot,
                    Brick::from_fn(|l| match b[2] * BRICK_EDGE + l[2] {
                        0 | 1 => 1,
                        2 => 2,
                        _ => AIR,
                    }),
                );
            }
        }
    }
    let two = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &TwoLayer,
        &numbered_table(2),
    );
    world.remove_lod(ChunkCoord([0, 0, 0]));
    world.store().write_lock().insert(
        ChunkCoord([0, 0, 0]),
        two.store().remove(ChunkCoord([0, 0, 0])).unwrap(),
    );
    to_lod(&world, 3, &own[3]);
    world.insert_lod(ChunkCoord([4, 0, 0]), mixed[4].clone());
    let small_mips = (1..=MIP_LEVELS)
        .flat_map(|n| mixed[4].level(n))
        .filter(|b| b.class() == Some(PackedClass::Mask))
        .count();
    assert!(small_mips > 0, "x = 4's mips need 2-unit slots");
    let st = sync_now(&mut gpu, &world).expect("x = 4 waits; the rest uploads");
    assert_eq!((st.chunks, st.deferred_chunks), (2, 1));
    assert!(!gpu.is_mirrored(ChunkCoord([4, 0, 0])));
    assert_eq!(gpu.pending_chunks(), 1);
    assert_eq!(gpu.live_bricks(), 2 * 512 + 64);
    let rb = Readback::new(&device, &queue, &gpu);
    rb.assert_chunk(&gpu, &world, ChunkCoord([0, 0, 0]));
    rb.assert_lod(&gpu, &world, ChunkCoord([3, 0, 0]));
}

/// The 64 chunks of an 8 x 8 x 1 floor, each holding 64 `Full` bricks, mirrored under a time
/// budget of 8 steps of a clock that advances one step per uploaded chunk: the first sync sizes
/// all 64, uploads exactly 8 and leaves 56 pending as `time_deferred_chunks`; the second sizes
/// none (56 kept sizes) and uploads the 9th to the 16th of the unbudgeted sync's order (its
/// record indices 8 to 15). With the budget unset the same world uploads all 64 in one sync.
/// Once the budgeted mirror has drained in 8 syncs, every chunk has the same record index in
/// both, and the pool shards and the records read back byte-identical: the slot words do not
/// depend on how the uploads were split.
#[test]
fn a_sync_stops_at_its_time_budget() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = MaterialTable::new();
    t.push(Material::named("floor"));
    let extent = ChunkExtent::new([0, 0, 0], [8, 8, 1]);
    let fresh = || World::generate(extent, &Floor, &t);
    let step = std::time::Duration::from_micros(250);

    let whole_world = fresh();
    let mut whole = GpuWorld::with_config(&device, &queue, small(MirrorWindow::Fixed(extent)));
    let s = sync_now(&mut whole, &whole_world).unwrap();
    assert_eq!(s.chunks, 64);
    assert_eq!(s.time_deferred_chunks, 0);
    assert_eq!(s.pending_chunks, 0);
    let coords = whole_world.store().coords();
    assert_eq!(coords.len(), 64);
    let order = |gpu: &GpuWorld| -> Vec<Option<u32>> {
        coords
            .iter()
            .map(|&c| svet_render::debug::record_index(gpu, c))
            .collect()
    };
    let whole_order = order(&whole);
    let first_n = |n: u32| -> Vec<bool> {
        whole_order
            .iter()
            .map(|r| r.expect("mirrored") < n)
            .collect()
    };

    let split_world = fresh();
    let mut split = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            sync_budget_time: Some(8 * step),
            ..small(MirrorWindow::Fixed(extent))
        },
    );
    split.set_sync_clock(stepping_clock(step, SyncPoint::Uploaded));
    let s = sync_now(&mut split, &split_world).unwrap();
    assert_eq!(s.chunks, 8, "8 chunks in 8 steps");
    assert_eq!(s.time_deferred_chunks, 56);
    assert_eq!(s.deferred_chunks, 0, "none deferred for space");
    assert_eq!(s.pending_chunks, 56);
    assert_eq!((s.sized_chunks, s.kept_sizes), (64, 0));
    let held: Vec<bool> = order(&split).iter().map(Option::is_some).collect();
    assert_eq!(
        held,
        first_n(8),
        "the nearest 8, as the whole sync ordered them"
    );
    let s = sync_now(&mut split, &split_world).unwrap();
    assert_eq!(s.chunks, 8);
    assert_eq!(s.time_deferred_chunks, 48);
    assert_eq!(
        (s.sized_chunks, s.kept_sizes),
        (0, 56),
        "the deferred chunks are not sized again"
    );
    let held: Vec<bool> = order(&split).iter().map(Option::is_some).collect();
    assert_eq!(held, first_n(16), "the second sync starts with the 9th");
    let mut syncs = 2;
    while split.pending_chunks() > 0 {
        sync_now(&mut split, &split_world).unwrap();
        syncs += 1;
    }
    assert_eq!(syncs, 8);
    assert_eq!(order(&split), whole_order);
    let read = |b: &wgpu::Buffer| svet_render::debug::read_buffer(&device, &queue, b, 0, b.size());
    for k in 0..4 {
        assert!(
            read(split.pool_shard(k)) == read(whole.pool_shard(k)),
            "pool shard {k} differs"
        );
    }
    assert!(read(split.records()) == read(whole.records()));
}

/// The floor of [`a_sync_stops_at_its_time_budget`] under the same budget of 8 steps, with a
/// clock that advances one step per chunk selection sizes and holds while chunks upload: the
/// first sync sizes 8 chunks, stops sizing once the 8th spends the budget, writes the first
/// of them (a sync writes at least one chunk) and leaves the 7 others sized and pending
/// (`time_deferred_chunks`), the 56 unsized behind them. Every later sync takes the kept
/// sizes without sizing them again and sizes at most 8 new chunks, so the 64 chunks are sized
/// 64 times over the whole drain; the sync after the last sizing writes the 56 left. The
/// mirror's records and pool read back byte-identical to the unbudgeted sync's.
#[test]
fn a_sync_spent_while_sizing_keeps_what_it_sized() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = MaterialTable::new();
    t.push(Material::named("floor"));
    let extent = ChunkExtent::new([0, 0, 0], [8, 8, 1]);
    let fresh = || World::generate(extent, &Floor, &t);
    let step = std::time::Duration::from_micros(250);

    let whole_world = fresh();
    let mut whole = GpuWorld::with_config(&device, &queue, small(MirrorWindow::Fixed(extent)));
    let s = sync_now(&mut whole, &whole_world).unwrap();
    assert_eq!((s.chunks, s.sized_chunks, s.kept_sizes), (64, 64, 0));
    let coords = whole_world.store().coords();
    let order = |gpu: &GpuWorld| -> Vec<Option<u32>> {
        coords
            .iter()
            .map(|&c| svet_render::debug::record_index(gpu, c))
            .collect()
    };

    let split_world = fresh();
    let mut split = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            sync_budget_time: Some(8 * step),
            ..small(MirrorWindow::Fixed(extent))
        },
    );
    split.set_sync_clock(stepping_clock(step, SyncPoint::Sized));
    let s = sync_now(&mut split, &split_world).unwrap();
    assert_eq!(s.sized_chunks, 8, "sizing stops once the budget is spent");
    assert_eq!(s.kept_sizes, 0);
    assert_eq!(s.chunks, 1, "the first sized chunk is written");
    assert_eq!(s.time_deferred_chunks, 7, "the rest of what was sized");
    assert_eq!(s.deferred_chunks, 0);
    assert_eq!(s.pending_chunks, 63);
    let s = sync_now(&mut split, &split_world).unwrap();
    assert_eq!(
        (s.sized_chunks, s.kept_sizes),
        (8, 7),
        "the 7 left are not sized again"
    );
    assert_eq!((s.chunks, s.time_deferred_chunks), (1, 14));
    let mut sized = 16;
    let mut syncs = 2;
    let mut last = s;
    while split.pending_chunks() > 0 {
        last = sync_now(&mut split, &split_world).unwrap();
        assert!(last.sized_chunks <= 8);
        sized += last.sized_chunks;
        syncs += 1;
    }
    assert_eq!(sized, 64, "each chunk sized once over the drain");
    assert_eq!(syncs, 9);
    assert_eq!(
        (last.sized_chunks, last.kept_sizes, last.chunks),
        (0, 56, 56)
    );
    assert_eq!(order(&split), order(&whole));
    let read = |b: &wgpu::Buffer| svet_render::debug::read_buffer(&device, &queue, b, 0, b.size());
    for k in 0..4 {
        assert!(
            read(split.pool_shard(k)) == read(whole.pool_shard(k)),
            "pool shard {k} differs"
        );
    }
    assert!(read(split.records()) == read(whole.records()));
}

/// The first sync of a 4 x 4 x 4 chunk world of [`Mixed`] bricks: its stages
/// (`select_us` to `far_us`, on the mirror's stage clock) sum to the clock's own span
/// (`span_us`, its first read to its last) within a tick, the microsecond each of the seven
/// stages is truncated to (at most the span, less than 7 us under it), so every stage the sync
/// ran is in one of them; `light_us` is its
/// two parts' sum, and `packed_bricks` is the world's `Full` brick count (each packed once on
/// the render thread). The wall around the call is printed, not compared.
#[test]
fn the_sync_stages_sum_to_its_wall() {
    let Some((device, queue)) = device() else {
        return;
    };
    let extent = ChunkExtent::new([0, 0, 0], [4, 4, 4]);
    let world = World::generate(extent, &Mixed, &mixed_table());
    let coords = world.store().coords();
    assert_eq!(coords.len(), 64);
    let full = full_bricks(&world, &coords);
    assert!(full > 1000, "the world holds {full} Full bricks");
    let mut gpu = GpuWorld::with_config(&device, &queue, small(MirrorWindow::Fixed(extent)));
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    #[allow(
        clippy::disallowed_methods,
        reason = "the test prints the sync's wall beside its stage clock"
    )]
    let (s, wall_us) = {
        let t = std::time::Instant::now();
        let s = gpu.sync(&world, &mut enc).unwrap();
        (s, t.elapsed().as_micros() as u64)
    };
    queue.submit([enc.finish()]);
    assert_eq!(s.chunks, 64);
    let stages = [
        s.select_us,
        s.size_us,
        s.light_us,
        s.copy_us,
        s.alloc_us,
        s.far_us,
    ];
    let sum: u64 = stages.iter().sum();
    println!(
        "wall {wall_us} us, span {} us, stages {stages:?}, sum {sum} us",
        s.span_us
    );
    assert!(
        sum <= s.span_us && s.span_us - sum < 8,
        "stages {stages:?} sum to {sum} us against the stage clock's span of {} us",
        s.span_us
    );
    assert!(s.size_us > 0 && s.copy_us > 0 && s.alloc_us > 0);
    assert_eq!(s.light_place_us + s.light_note_us, s.light_us);
    assert_eq!(s.packed_bricks, u64::from(full));
    assert_eq!(s.bricks, u64::from(full));
}

/// One [`Checker`] brick at slot 0 of each chunk, air elsewhere.
struct OneFull;

impl WorldSource for OneFull {
    fn chunk(&self, _: ChunkCoord, out: &mut Chunk) {
        out.set_brick(0, Brick::from_fn(|l| 1 + ((l[0] + l[1] + l[2]) % 2) as u16));
    }
}

/// The stage clock reads per chunk and per pass, never per brick: the first syncs of two
/// 2 x 2 x 2 chunk worlds, one of 512 `Full` bricks a chunk ([`Checker`]) and one of a single
/// `Full` brick a chunk ([`OneFull`]), read the clock the same number of times.
#[test]
fn the_stage_clock_reads_per_chunk_not_per_brick() {
    let Some((device, queue)) = device() else {
        return;
    };
    fn first<S: WorldSource + Sync>(
        src: &S,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> svet_render::SyncStats {
        let extent = ChunkExtent::new([0, 0, 0], [2, 2, 2]);
        let world = World::generate(extent, src, &numbered_table(2));
        let mut gpu = GpuWorld::with_config(device, queue, small(MirrorWindow::Fixed(extent)));
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let s = gpu.sync(&world, &mut enc).unwrap();
        queue.submit([enc.finish()]);
        s
    }
    let all = first(&Checker, &device, &queue);
    let one = first(&OneFull, &device, &queue);
    println!(
        "clock reads: every brick Full {}, one a chunk {}",
        all.clock_reads, one.clock_reads
    );
    assert_eq!((all.chunks, one.chunks), (8, 8));
    assert_eq!((all.packed_bricks, one.packed_bricks), (8 * 512, 8));
    assert!(all.clock_reads > 0);
    assert_eq!(all.clock_reads, one.clock_reads);
}

/// The light buffer's bytes up to its high-water mark, `light_chunks()` in coordinate order
/// and the live sample count after the first sync of a 4 x 4 x 4 chunk world of [`Mixed`]
/// bricks whose material 2 emits, folded into one FNV-1a hash. Every record emits, so every
/// brick written fills the emitter rescan set; the order the set is visited in is the order
/// of each chunk's samples in the buffer.
fn first_sync_light_hash(device: &wgpu::Device, queue: &wgpu::Queue) -> (u64, u64, usize) {
    let mut t = MaterialTable::new();
    t.push(Material::named("one"));
    let mut lamp = Material::named("two");
    lamp.emission = [1.0, 0.8, 0.5];
    t.push(lamp);
    let extent = ChunkExtent::new([0, 0, 0], [4, 4, 4]);
    let (writer, _residency) = World::generate(extent, &Mixed, &t).into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut gpu = GpuWorld::with_config(device, queue, small(MirrorWindow::Fixed(extent)));
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let s = gpu.sync(&world, &mut enc).unwrap();
    queue.submit([enc.finish()]);
    assert_eq!(s.chunks, 64);
    assert!(s.rescan_inserts > s.bricks, "{} inserts", s.rescan_inserts);
    let sample_bytes = svet_render::internals::LIGHT_SAMPLE_BYTES as usize;
    let span = u64::from(svet_render::debug::light_span(&gpu))
        * svet_render::internals::LIGHT_SAMPLE_BYTES;
    let bytes = svet_render::debug::read_buffer(device, queue, gpu.light_buffer(), 0, span);
    let mut by_start: Vec<_> = gpu.light_chunks().collect();
    by_start.sort_by_key(|c| c.1);
    // Quarter-step binning leaves zero-filled padding between each chunk's `[start..start+len)`
    // slice and the next chunk's start; verify every padding byte is zero and hash the packed
    // per-chunk sample bytes + unbinned offsets so the original `FIRST_SYNC_LIGHT_HASH` still
    // defends emitter scan order bit-for-bit.
    let mut cursor = 0usize;
    let mut packed_starts = std::collections::HashMap::new();
    let mut packed_off = 0u32;
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mut eat = |b: &[u8]| {
        for &x in b {
            h = (h ^ u64::from(x)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for &(c, start, len, _) in &by_start {
        let lo = start as usize * sample_bytes;
        let hi = (start + len) as usize * sample_bytes;
        assert!(lo >= cursor, "overlapping light ranges");
        assert!(
            bytes[cursor..lo].iter().all(|&b| b == 0),
            "non-zero padding before {c:?}"
        );
        eat(&bytes[lo..hi]);
        packed_starts.insert(c, packed_off);
        packed_off += len;
        cursor = hi;
    }
    assert!(
        bytes[cursor..].iter().all(|&b| b == 0),
        "non-zero trailing padding"
    );
    let mut chunks = by_start;
    chunks.sort_by_key(|c| c.0.0);
    for (c, _, len, power) in &chunks {
        let start = packed_starts[c];
        for v in c.0 {
            eat(&v.to_le_bytes());
        }
        eat(&start.to_le_bytes());
        eat(&len.to_le_bytes());
        eat(&power.to_bits().to_le_bytes());
    }
    eat(&gpu.light_samples().to_le_bytes());
    (h, gpu.light_samples(), chunks.len())
}

/// The first sync's light bytes ([`first_sync_light_hash`]) are pinned: the hash was read
/// with the emitter rescan set as a `BTreeSet<usize>` (20 391 samples in 3 chunks on
/// lavapipe) and holds with the dense set.
#[test]
fn the_first_sync_lights_are_pinned() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (h, samples, chunks) = first_sync_light_hash(&device, &queue);
    println!("light hash {h:#018x}, {samples} samples in {chunks} chunks");
    assert!(samples > 0 && chunks > 0);
    assert_eq!(h, FIRST_SYNC_LIGHT_HASH, "{h:#018x}");
}

const FIRST_SYNC_LIGHT_HASH: u64 = 0x5f03_1da4_af1f_6c46;

/// A scripted flight over two copies of a 6 x 2 x 6 chunk world of [`Mixed`] bricks whose
/// material 2 emits, light radius 1 and a sample budget of 6000 a sync (chunks wait for it):
/// one mirror's light walks skip when nothing changed, the other's walk at every sync
/// (`debug::force_light_walks`). The flight: the first uploads, idle syncs, focus steps,
/// a carve through a lit chunk, a held radius of 2 and back, and the focus home, with idle
/// syncs after each change for the waiting chunks to be written. After every
/// sync both give the same light buffer bytes, `light_chunks()`, `light_oldest_wait` and
/// light samples, and `lights_ready_near` equals its uncached walk for every chunk of the
/// world at reaches 1 and 2; the skipping mirror skips at least 20 of the flight's syncs.
#[test]
fn the_light_walks_skip_only_what_did_not_change() {
    let Some((device, queue)) = device() else {
        return;
    };
    let table = || {
        let mut t = MaterialTable::new();
        t.push(Material::named("one"));
        let mut lamp = Material::named("two");
        lamp.emission = [1.0, 0.8, 0.5];
        t.push(lamp);
        t
    };
    let extent = ChunkExtent::new([0, 0, 0], [6, 2, 6]);
    let mut writers = [
        World::generate(extent, &Mixed, &table()).into_writer().0,
        World::generate(extent, &Mixed, &table()).into_writer().0,
    ];
    let mut mirrors = [false, true].map(|force| {
        let mut g = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                light_radius: 1,
                light_sync_samples: 6000,
                ..small(MirrorWindow::Fixed(extent))
            },
        );
        svet_render::debug::force_light_walks(&mut g, force);
        g
    });
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Idle,
        Focus([i32; 3]),
        Carve([i32; 3]),
        Hold(i32),
    }
    use Step::*;
    let idle = |n: usize| vec![Idle; n];
    let mut script = idle(10);
    for (change, n) in [
        (Focus([2, 0, 2]), 8),
        (Focus([3, 1, 3]), 8),
        (Carve([3, 1, 3]), 6),
        (Hold(2), 30),
        (Hold(0), 6),
        (Focus([0, 0, 0]), 10),
    ] {
        script.push(change);
        script.extend(idle(n));
    }
    let mut waited = 0;
    for (k, step) in script.iter().enumerate() {
        let mut stats = Vec::new();
        for (gpu, writer) in mirrors.iter_mut().zip(&mut writers) {
            let world = Arc::clone(writer.world());
            match *step {
                Idle => {}
                Focus(c) => gpu.set_focus(VoxelCoord(c.map(|v| v * 64 + 32))),
                Carve(c) => {
                    let lo = c.map(|v| v * 64 + 8);
                    writer
                        .apply(&EditOp::box_(
                            center_of_voxel(lo),
                            center_of_voxel(lo.map(|v| v + 40)),
                            Mode::Carve,
                        ))
                        .unwrap();
                }
                Hold(r) => gpu.hold_lights(r),
            }
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            let s = gpu.sync(&world, &mut enc).unwrap();
            queue.submit([enc.finish()]);
            stats.push(s);
        }
        let [a, b] = &mirrors;
        let at = format!("step {k} ({step:?})");
        assert_eq!(
            stats[0].light_oldest_wait, stats[1].light_oldest_wait,
            "{at}"
        );
        waited = waited.max(stats[0].light_oldest_wait);
        assert_eq!(a.light_samples(), b.light_samples(), "{at}");
        assert_eq!(
            svet_render::debug::light_span(a),
            svet_render::debug::light_span(b),
            "{at}"
        );
        let chunks = |g: &GpuWorld| {
            let mut v: Vec<_> = g
                .light_chunks()
                .map(|(c, s, n, p)| (c.0, s, n, p.to_bits()))
                .collect();
            v.sort();
            v
        };
        assert_eq!(chunks(a), chunks(b), "{at}");
        let span = u64::from(svet_render::debug::light_span(a))
            * svet_render::internals::LIGHT_SAMPLE_BYTES;
        if span > 0 {
            let read = |g: &GpuWorld| {
                svet_render::debug::read_buffer(&device, &queue, g.light_buffer(), 0, span)
            };
            assert!(read(a) == read(b), "{at}: the light buffers differ");
        }
        for x in 0..6 {
            for y in 0..2 {
                for z in 0..6 {
                    let c = ChunkCoord([x, y, z]);
                    for r in [1, 2] {
                        assert_eq!(
                            a.lights_ready_near(c, r),
                            svet_render::debug::lights_ready_near_uncached(a, c, r),
                            "{at}: {c:?} at {r}"
                        );
                        assert_eq!(a.lights_ready_near(c, r), b.lights_ready_near(c, r), "{at}");
                    }
                }
            }
        }
    }
    let [a, b] = &mirrors;
    println!(
        "walks: skipping {}, forced {}; longest wait {waited}",
        svet_render::debug::light_walks(a),
        svet_render::debug::light_walks(b)
    );
    assert!(waited > 0, "no chunk waited for the sample budget");
    assert_eq!(svet_render::debug::light_walks(b), script.len() as u64);
    assert!(svet_render::debug::light_walks(a) + 20 <= svet_render::debug::light_walks(b));
}

/// A 4 x 1 x 4 chunk world of [`Mixed`] bricks whose material 2 emits, every chunk inside a
/// light radius of 6 and capped at 256 samples, synced with the focus at chunk (0, 0, 0) and
/// then at (3, 0, 3), the sample budget unbounded. With a light-sample buffer of 2^16 samples
/// (room for every chunk) neither sync evicts or refuses, all 16 fresh emitting records are
/// counted, and every chunk is written once. With a buffer of half the samples the first
/// read, the first sync refuses the far chunks and the second, nearer to them, evicts the
/// ranges by the old focus: `light_evicted` above 0 and `light_victim_steps` at least
/// `light_evicted` (each eviction reads the victims' index).
#[test]
fn the_light_counters_follow_a_full_buffer() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = MaterialTable::new();
    t.push(Material::named("one"));
    let mut lamp = Material::named("two");
    lamp.emission = [1.0, 0.8, 0.5];
    t.push(lamp);
    let extent = ChunkExtent::new([0, 0, 0], [4, 1, 4]);
    let world = World::generate(extent, &Mixed, &t);
    let flight = |samples: u32| {
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                light_samples: samples,
                light_chunk_cap: 256,
                light_radius: 6,
                light_sync_samples: u32::MAX,
                ..small(MirrorWindow::Fixed(extent))
            },
        );
        let mut stats = Vec::new();
        for c in [[0, 0, 0], [3, 0, 3]] {
            gpu.set_focus(VoxelCoord(c.map(|v| v * 64 + 32)));
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            stats.push(gpu.sync(&world, &mut enc).unwrap());
            queue.submit([enc.finish()]);
        }
        (stats, gpu.light_samples())
    };
    let (full, all) = flight(1 << 16);
    for (k, s) in full.iter().enumerate() {
        println!(
            "full sync {k}: bricks {} emitter {} fresh {} written {} samples {} evicted {} refused {} steps {}/{} free {}",
            s.light_bricks,
            s.light_emitter_bricks,
            s.light_fresh_records,
            s.light_chunks_written,
            s.light_samples,
            s.light_evicted,
            s.light_refused,
            s.light_fit_steps,
            s.light_victim_steps,
            s.light_free_ranges
        );
        assert_eq!((s.light_evicted, s.light_refused), (0, 0), "sync {k}");
    }
    assert_eq!(full[0].light_fresh_records, 16);
    assert_eq!(full[0].light_chunks_written, 16);
    assert_eq!(full[1].light_chunks_written, 0);
    assert!(full[0].light_emitter_bricks > 0);
    assert!(full[0].light_emitter_bricks <= full[0].light_bricks);
    assert_eq!(full[0].light_samples, all);
    let (half, _) = flight((all / 2) as u32);
    for (k, s) in half.iter().enumerate() {
        println!(
            "half sync {k}: written {} samples {} evicted {} refused {} steps {}/{} free {}",
            s.light_chunks_written,
            s.light_samples,
            s.light_evicted,
            s.light_refused,
            s.light_fit_steps,
            s.light_victim_steps,
            s.light_free_ranges
        );
    }
    assert!(half[0].light_refused > 0);
    let evicted: u64 = half.iter().map(|s| s.light_evicted).sum();
    let steps: u64 = half.iter().map(|s| s.light_victim_steps).sum();
    assert!(evicted > 0, "no eviction with half the samples");
    assert!(steps >= evicted, "{steps} steps for {evicted} evictions");
}

/// Plan 0111 Phase 6a'': a 10 x 2 x 10 chunk world of [`Mixed`] bricks whose material 2 emits,
/// the window following the focus (a cube of 4 chunks), light radius 1 and 6000 samples a sync
/// (chunks wait for it). The flight: the first uploads, the focus a chunk in x, then in z, a
/// jump clear of the window and back, a carve through a lit chunk and a carve of a whole one
/// (its lists emptied), a held radius of 2 and back, with idle syncs after each change. After
/// every sync a [`LightNotesProbe`] fed the mirror's light change list answers
/// `emitters_near` and `lights_ready_near` for every chunk of the window and one chunk around
/// it, at reaches 1 and 2, as a shadow fed the whole light notes does and as the mirror does;
/// only the first sync reads the whole, and at least 20 send a delta naming a chunk.
#[test]
fn the_light_notes_delta_reads_as_the_whole() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = MaterialTable::new();
    t.push(Material::named("one"));
    let mut lamp = Material::named("two");
    lamp.emission = [1.0, 0.8, 0.5];
    t.push(lamp);
    let (mut writer, _residency) =
        World::generate(ChunkExtent::new([0, 0, 0], [10, 2, 10]), &Mixed, &t).into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            light_radius: 1,
            light_sync_samples: 6000,
            ..small(MirrorWindow::Follow { side: 4 })
        },
    );
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Idle,
        Focus([i32; 3]),
        Carve([i32; 3], i32),
        Hold(i32),
    }
    use Step::*;
    let mut script = vec![Focus([2, 0, 2])];
    script.extend([Idle; 8]);
    for (change, n) in [
        (Focus([3, 0, 2]), 6),
        (Focus([3, 0, 3]), 6),
        (Carve([3, 0, 3], 40), 4),
        (Carve([2, 1, 3], 64), 4),
        (Focus([7, 1, 7]), 8),
        (Hold(2), 10),
        (Hold(0), 4),
        (Focus([2, 0, 2]), 8),
    ] {
        script.push(change);
        script.extend(std::iter::repeat_n(Idle, n));
    }
    let mut probe = svet_render::debug::LightNotesProbe::new();
    let (mut wholes, mut deltas) = (0, 0);
    for (k, step) in script.iter().enumerate() {
        match *step {
            Idle => {}
            Focus(c) => gpu.set_focus(VoxelCoord(c.map(|v| v * 64 + 32))),
            Carve(c, edge) => {
                let lo = c.map(|v| v * 64 + if edge < 64 { 8 } else { 0 });
                writer
                    .apply(&EditOp::box_(
                        center_of_voxel(lo),
                        center_of_voxel(lo.map(|v| v + edge - 1)),
                        Mode::Carve,
                    ))
                    .unwrap();
            }
            Hold(r) => gpu.hold_lights(r),
        }
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        gpu.sync(&world, &mut enc).unwrap();
        queue.submit([enc.finish()]);
        match probe.take(&mut gpu) {
            None => wholes += 1,
            Some(n) => deltas += usize::from(n > 0),
        }
        let w = gpu.window();
        let around = ChunkExtent::new(w.min.0.map(|v| v - 1), w.max.0.map(|v| v + 1));
        let bad = probe.mismatches(&gpu, around, &[1, 2]);
        assert!(
            bad.is_empty(),
            "step {k} ({step:?}): {} of {}: {:?}",
            bad.len(),
            probe.len(),
            &bad[..bad.len().min(6)]
        );
    }
    println!(
        "{} syncs, {wholes} whole, {deltas} deltas naming a chunk, {} chunks with lights at the end",
        script.len(),
        probe.len()
    );
    assert_eq!(wholes, 1, "only the first sync reads the whole");
    assert!(deltas >= 20, "{deltas} deltas");
    assert!(!probe.is_empty());
}

/// Plan 0204 Phase 1 (ADR-0143): sweeping focus 120 steps at 30 chunks/step (`96 m/s` at 5 cm)
/// immediately prunes 100% of out-of-window `pending` chunks (`pending_chunks <=
/// chunks_in_ball(r_lod + h)`), keeps `removals_lost == 0`, and skips `W^3` empty-slab lookups
/// (`entering_looked_up == 0`) when the mirror window encloses streamed residency; on a
/// pre-populated world whose extent exceeds the window, resident-store intersection still
/// discovers entering chunks cleanly.
#[test]
fn a_120_step_30_chunk_sweep_prunes_pending_immediately_with_zero_removals_lost() {
    use svet_render::{ImageHook, Packing, bake::ChunkWork};
    use svet_world::persist::PersistConfig;
    use svet_world::stream::{Residency, chunks_in_ball};

    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    table.push(Material::named("floor"));
    let (r_full, r_lod, h) = (2, 3, 1);
    let side = 2 * (r_lod + h) + 1;
    let ball_cap = chunks_in_ball(r_lod + h);

    // Pre-build a mixed chunk template (8 Full bricks + uniform air) so 120 lockstep steps of
    // 123 chunks (33 Full + 90 LOD) stay well under 5 s in debug lavapipe while exercising
    // worker SlotImages, LOD mips, RingPending, and immediate out-of-window pending pruning.
    struct FastMixed(Chunk);
    impl WorldSource for FastMixed {
        fn chunk(&self, _: ChunkCoord, out: &mut Chunk) {
            *out = self.0.clone();
        }
    }
    let mut tmpl = Chunk::uniform(AIR);
    let slab = Brick::from_fn(|l| u16::from(l[2] < 3));
    for slot in 0..8 {
        tmpl.set_brick(slot, slab.clone());
    }

    let (_writer, mut res) = World::new(&table).into_writer();
    let world = Arc::clone(res.world());
    let hook = ImageHook::new(&table, Packing::Workers, ImageHook::DEFAULT_IMAGE_CAP_BYTES);
    let mut streamer = Streamer::new(
        Arc::new(FastMixed(tmpl)),
        StreamConfig {
            residency: Residency {
                r_full,
                r_lod,
                hysteresis: h,
                clip: None,
            },
            workers: 2,
            persist: PersistConfig::default(),
        },
    );
    streamer.set_lockstep(true);
    streamer.set_prep(Some(Arc::new(ChunkWork::with_images(&table, hook))));

    let cfg = GpuWorldConfig {
        sync_budget_bytes: 2 << 20,
        sync_budget_time: Some(std::time::Duration::from_millis(6)),
        ..small(MirrorWindow::Follow { side })
    };
    let mut gpu_events = GpuWorld::with_config(&device, &queue, cfg);
    let mut gpu_feed = GpuWorld::with_config(&device, &queue, cfg);

    let mut max_pending_events = 0u64;
    let mut max_pending_feed = 0u64;
    let mut total_removals_lost = 0u64;
    let mut total_entering = 0u64;

    for step in 0..120i32 {
        let focus = VoxelCoord([step * 30 * CHUNK_EDGE, 0, 0]);
        streamer.update(&[focus]);
        let ev = streamer.poll(&mut res);
        gpu_events.apply_events(&ev);
        gpu_events.set_focus(focus);
        gpu_feed.set_focus(focus);

        let st_ev = sync_now(&mut gpu_events, &world).unwrap();
        let st_fd = sync_now(&mut gpu_feed, &world).unwrap();

        max_pending_events = max_pending_events.max(st_ev.pending_chunks);
        max_pending_feed = max_pending_feed.max(st_fd.pending_chunks);
        total_removals_lost += st_ev.removals_lost + st_fd.removals_lost;
        total_entering += st_ev.entering_looked_up + st_fd.entering_looked_up;

        assert!(
            st_ev.pending_chunks <= ball_cap,
            "step {step}: events mirror pending {} > {ball_cap}",
            st_ev.pending_chunks
        );
        assert!(
            st_fd.pending_chunks <= ball_cap,
            "step {step}: feed mirror pending {} > {ball_cap}",
            st_fd.pending_chunks
        );
        // Zero out-of-window pending chunks remain after sync.
        let prev_chunk = ChunkCoord([(step - 1) * 30, 0, 0]);
        if step > 0 {
            assert!(
                !gpu_events.is_pending(prev_chunk) && !gpu_feed.is_pending(prev_chunk),
                "step {step}: previous focus chunk {prev_chunk:?} pruned immediately"
            );
        }
    }
    println!(
        "120-step 30-chunk sweep: max_pending(events={max_pending_events}, feed={max_pending_feed}, cap={ball_cap}), removals_lost={total_removals_lost}, entering={total_entering}"
    );
    assert_eq!(total_removals_lost, 0, "removals_lost must be 0");
    assert_eq!(
        total_entering, 0,
        "O(1) entering no-op when mirror window encloses streamed residency"
    );

    // Pre-populated world wider than the follow window: moving the window discovers resident
    // chunks via `outside_resident` intersection without calling `World::scans`.
    let extent = ChunkExtent::new([0, 0, 0], [8, 2, 2]);
    let pre = World::generate(extent, &Floor, &table);
    let scans_before = pre.scans();
    let mut pre_gpu =
        GpuWorld::with_config(&device, &queue, small(MirrorWindow::Follow { side: 3 }));
    pre_gpu.set_focus(VoxelCoord([64, 0, 0]));
    let st0 = sync_now(&mut pre_gpu, &pre).unwrap();
    assert_eq!(st0.pending_chunks, 0);
    assert!(pre_gpu.is_mirrored(ChunkCoord([1, 0, 0])));
    assert!(!pre_gpu.is_mirrored(ChunkCoord([5, 0, 0])));
    pre_gpu.set_focus(VoxelCoord([5 * 64, 0, 0]));
    let st1 = sync_now(&mut pre_gpu, &pre).unwrap();
    assert_eq!(st1.pending_chunks, 0);
    assert!(
        st1.entering_looked_up > 0,
        "pre-populated entering chunks discovered"
    );
    assert!(pre_gpu.is_mirrored(ChunkCoord([5, 0, 0])));
    assert!(!pre_gpu.is_mirrored(ChunkCoord([1, 0, 0])));
    assert_eq!(
        pre.scans(),
        scans_before,
        "resident intersection performs 0 world scans"
    );
}

/// Plan 0204 Phase 1 (ADR-0143): `select` enforces `sync_budget_time` across all three arms
/// (`SlotImage`, `kept_sizes`, and unsized), stopping after the first chunk when the budget is
/// already spent so `time_deferred_chunks == 0`.
#[test]
fn sync_budget_time_is_honored_across_slot_image_and_kept_sizes_arms() {
    use svet_render::{ImageHook, Packing, bake::ChunkWork};
    use svet_world::persist::PersistConfig;
    use svet_world::stream::Residency;

    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = MaterialTable::new();
    t.push(Material::named("floor"));

    // Arm 1: `SlotImage` arm (`Packing::Workers`) with an already-spent time budget
    // (`Duration::ZERO`): `select` selects 1 chunk and breaks immediately (`time_deferred_chunks == 0`).
    let (_writer, mut res) = World::new(&t).into_writer();
    let world = Arc::clone(res.world());
    let hook = ImageHook::new(&t, Packing::Workers, ImageHook::DEFAULT_IMAGE_CAP_BYTES);
    let mut streamer = Streamer::new(
        Arc::new(Floor),
        StreamConfig {
            residency: Residency {
                r_full: 2,
                r_lod: 2,
                hysteresis: 0,
                clip: None,
            },
            workers: 2,
            persist: PersistConfig::default(),
        },
    );
    streamer.set_lockstep(true);
    streamer.set_prep(Some(Arc::new(ChunkWork::with_images(&t, hook))));
    streamer.update(&[VoxelCoord([0, 0, 0])]);
    let ev = streamer.poll(&mut res);
    assert_eq!(ev.prepared.len(), 33);

    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            sync_budget_bytes: 2 << 20,
            sync_budget_time: Some(std::time::Duration::ZERO),
            ..small(MirrorWindow::Follow { side: 5 })
        },
    );
    gpu.apply_events(&ev);
    gpu.set_focus(VoxelCoord([0, 0, 0]));
    let st = sync_now(&mut gpu, &world).unwrap();
    assert_eq!(
        st.chunks, 1,
        "SlotImage arm stops after 1 chunk when time spent"
    );
    assert_eq!(st.images_used, 1);
    assert_eq!(
        st.time_deferred_chunks, 0,
        "SlotImage arm must not over-select past sync_budget_time"
    );
    assert_eq!(st.pending_chunks, 32);

    // Arm 2: `kept_sizes` arm (`Packing::Inline`): first populate kept sizes for 64 chunks,
    // then sync with `Duration::ZERO` so `kept_sizes` sees `out_of_time` immediately and
    // selects 1 chunk with `time_deferred_chunks == 0`.
    let extent = ChunkExtent::new([0, 0, 0], [8, 8, 1]);
    let floor_world = World::generate(extent, &Floor, &t);
    let step = std::time::Duration::from_micros(250);
    let mut kept_gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            sync_budget_bytes: 2 << 20,
            sync_budget_time: Some(8 * step),
            ..small(MirrorWindow::Fixed(extent))
        },
    );
    kept_gpu.set_sync_clock(stepping_clock(step, SyncPoint::Uploaded));
    let first = sync_now(&mut kept_gpu, &floor_world).unwrap();
    assert_eq!((first.chunks, first.pending_chunks), (8, 56));

    // Now the remaining 56 chunks have `kept_sizes`. Set budget to 0: `select` must stop
    // after 1 kept-size chunk with `time_deferred_chunks == 0`.
    kept_gpu.set_sync_budget_time(Some(std::time::Duration::ZERO));
    let second = sync_now(&mut kept_gpu, &floor_world).unwrap();
    assert_eq!(
        second.chunks, 1,
        "kept_sizes arm stops after 1 chunk when time spent"
    );
    assert_eq!(second.kept_sizes, 1);
    assert_eq!(
        second.time_deferred_chunks, 0,
        "kept_sizes arm must not over-select past sync_budget_time"
    );
    assert_eq!(second.pending_chunks, 55);
}

/// Phase 1 reading benchmark (Plan 0204, ADR-0143): 30 chunks/s streaming sync sweep in a
/// `69^3` (`328,509`-cell) following mirror window over a liquid-capable world with worker
/// `SlotImage`s, measuring `mirror sync: select` (`select_us`) p50/p99 and `mirror sync: alloc`
/// (`alloc_us`) p50/p99 across 120 frames (advancing 1 chunk every 2 frames = 30 chunks/s at 60 Hz).
mod reading {
    use super::*;
    use svet_render::{ImageHook, Packing, bake::ChunkWork};
    use svet_world::persist::PersistConfig;
    use svet_world::stream::Residency;

    struct FastMixedTemplates {
        templates: [Chunk; 16],
    }

    impl FastMixedTemplates {
        fn new() -> Self {
            let templates = std::array::from_fn(|t| {
                let mut ch = Chunk::uniform(AIR);
                let has_water = t == 0;
                for slot in 0..CHUNK_BRICKS {
                    let b = brick_of_slot(slot);
                    if b[2] < 4 {
                        let h = hash::hash3(0x0204 ^ t as u64, b);
                        let brick = match h % 6 {
                            0 => Brick::Uniform(AIR),
                            1 => Brick::Uniform(1),
                            2 => Brick::from_fn(|l| {
                                if has_water && slot == 12 && l[2] == 3 {
                                    5
                                } else if (l[0] + l[1] + l[2]) % 2 == 0 {
                                    1
                                } else {
                                    AIR
                                }
                            }),
                            3 => Brick::from_fn(|l| 1 + ((l[0] + 2 * l[1] + l[2]) % 2) as u16),
                            4 => Brick::from_fn(|l| 1 + ((l[0] + 2 * l[1] + 3 * l[2]) % 4) as u16),
                            _ => Brick::from_fn(|l| 1 + ((l[0] + 3 * l[1] + 5 * l[2]) % 6) as u16),
                        };
                        ch.set_brick(slot, brick);
                    }
                }
                ch
            });
            Self { templates }
        }
    }

    impl WorldSource for FastMixedTemplates {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            let idx = ((coord.0[0].wrapping_mul(31)
                ^ coord.0[1].wrapping_mul(17)
                ^ coord.0[2].wrapping_mul(13))
                & 15) as usize;
            *out = self.templates[idx].clone();
        }
    }

    fn percentile(sorted: &[u64], pct: f64) -> u64 {
        if sorted.is_empty() {
            return 0;
        }
        let idx = ((sorted.len() - 1) as f64 * pct).round() as usize;
        sorted[idx.min(sorted.len() - 1)]
    }

    #[test]
    #[ignore = "reading"]
    fn streaming_sync_30_chunks_per_s() {
        let Some((device, queue)) =
            svet_render::test_support::any_device(512 << 20, wgpu::Features::empty())
        else {
            return;
        };
        let mut table = MaterialTable::new();
        for i in 1..=4 {
            table.push(Material::named(format!("rock_{i}")));
        }
        let water_id = table.push(Material::liquid("water", LiquidOptics::default()));
        assert_eq!(water_id, 5);

        let (r_full, r_lod, h) = (8, 10, 2);
        let side = 69; // 69^3 = 328,509 mirror window (r_full = 32 notre-dame geometry)
        let (_writer, mut res) = World::new(&table).into_writer();
        let world = Arc::clone(res.world());
        let hook = ImageHook::new(&table, Packing::Workers, 256 << 20);
        let mut streamer = Streamer::new(
            Arc::new(FastMixedTemplates::new()),
            StreamConfig {
                residency: Residency {
                    r_full,
                    r_lod,
                    hysteresis: h,
                    clip: None,
                },
                workers: 4,
                persist: PersistConfig::default(),
            },
        );
        streamer.set_lockstep(true);
        streamer.set_prep(Some(Arc::new(ChunkWork::with_images(&table, hook.clone()))));
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                budget_bytes: 512 << 20,
                record_chunks: Some(svet_world::stream::chunks_in_ball(r_lod + h) + 512),
                sync_budget_bytes: 2 << 20,
                sync_budget_time: Some(std::time::Duration::from_millis(6)),
                ..GpuWorldConfig::new(MirrorWindow::Follow { side })
            },
        );

        // Warm up initial ball around origin and drain initial pending queue so pool pages are
        // populated and ImageHook starts clean before the measured 30 chunks/s flight.
        let origin = VoxelCoord([0, 0, 0]);
        streamer.update(&[origin]);
        let ev = streamer.poll(&mut res);
        gpu.apply_events(&ev);
        gpu.set_focus(origin);
        let mut warmup_syncs = 0;
        while sync_now(&mut gpu, &world).unwrap().pending_chunks > 0 {
            warmup_syncs += 1;
            if warmup_syncs > 200 {
                break;
            }
        }

        // Measure 120 frames at 60 Hz advancing 1 chunk every 2 frames (= 30 chunks/s).
        let mut select_us = Vec::with_capacity(120);
        let mut alloc_us = Vec::with_capacity(120);
        let mut span_us = Vec::with_capacity(120);
        let mut alloc_per_chunk_us = Vec::with_capacity(120);
        let mut total_chunks = 0u64;
        let mut total_images = 0u64;
        let mut total_writes = 0u64;
        let mut total_belt = 0u64;
        let mut total_visited = 0u64;
        let mut total_pulled = 0u64;
        let mut total_lock_us = 0u64;
        let mut total_copy_us = 0u64;
        let mut max_pending = 0u64;
        let mut removals_lost = 0u64;
        let mut time_deferred = 0u64;

        for frame in 0..120i32 {
            let cx = frame / 2 + 1;
            let focus = VoxelCoord([cx * CHUNK_EDGE, 0, 0]);
            streamer.update(&[focus]);
            let ev = streamer.poll(&mut res);
            gpu.apply_events(&ev);
            gpu.set_focus(focus);
            let st = sync_now(&mut gpu, &world).unwrap();
            select_us.push(st.select_us);
            alloc_us.push(st.alloc_us);
            span_us.push(st.span_us);
            if let Some(per_chunk) = st.alloc_us.checked_div(st.chunks) {
                alloc_per_chunk_us.push(per_chunk);
            }
            total_chunks += st.chunks;
            total_images += st.images_used;
            total_writes += st.writes;
            total_belt += st.belt_copies;
            total_visited += st.chunks_visited;
            total_pulled += st.pulled_changes;
            total_lock_us += st.lock_us;
            total_copy_us += st.copy_us;
            max_pending = max_pending.max(st.pending_chunks);
            removals_lost += st.removals_lost;
            time_deferred += st.time_deferred_chunks;
        }

        select_us.sort_unstable();
        alloc_us.sort_unstable();
        span_us.sort_unstable();
        alloc_per_chunk_us.sort_unstable();
        println!(
            "reading_30cps: frames=120 chunks={total_chunks} images={total_images} writes={total_writes} belt={total_belt} visited={total_visited} pulled={total_pulled} lock_us={total_lock_us} copy_us={total_copy_us} max_pending={max_pending} removals_lost={removals_lost} time_deferred={time_deferred} select_p50_us={} select_p99_us={} select_max_us={} alloc_p50_us={} alloc_p99_us={} span_p50_us={} span_p99_us={} alloc_per_chunk_p50_us={}",
            percentile(&select_us, 0.50),
            percentile(&select_us, 0.99),
            select_us.last().copied().unwrap_or(0),
            percentile(&alloc_us, 0.50),
            percentile(&alloc_us, 0.99),
            percentile(&span_us, 0.50),
            percentile(&span_us, 0.99),
            percentile(&alloc_per_chunk_us, 0.50),
        );
    }
}
