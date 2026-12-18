//! The GPU mirror's tiers: a following window mirroring the streamed residency, LOD records
//! and demotions that free full slots, and the order promotions, demotions and digs upload in.

mod support;

use support::*;
use svet_world::lod::ChunkMips;
use svet_world::persist::PersistConfig;
use svet_world::stream::Residency;

use std::collections::HashSet;
use std::sync::Arc;
use svet_render::{
    GpuWorld, GpuWorldConfig, MirrorWindow,
    internals::{COLUMN_NONE, SyncPoint},
    wgpu,
};
use svet_render::{
    internals::ABSENT, internals::BINS, internals::FULL_BIT, internals::PAGE_BYTES,
    internals::PAGE_UNITS, internals::PLACEHOLDER_BYTES, internals::RECORD_BYTES,
    internals::UNIT_BYTES, internals::UNIT_MASK, internals::bin_of,
};
use svet_world::*;

/// Whether the slot at unit `u` is free: on its bin's free list, or in a free page.
fn is_free(gpu: &GpuWorld, u: u32) -> bool {
    let p = u / PAGE_UNITS;
    if gpu.free_pages().contains(&p) {
        return true;
    }
    svet_render::debug::bin_of_unit(gpu, u)
        .is_some_and(|k| svet_render::debug::free_slots(gpu, k).contains(&u))
}

/// The buffers a mirror reserved: its four shards and records.
fn reserved_buffers(gpu: &GpuWorld) -> Vec<wgpu::Buffer> {
    (0..4)
        .map(|k| gpu.pool_shard(k).clone())
        .chain([gpu.records().clone()])
        .collect()
}

/// The streamer's radius-2 scenario through a following window of side 7: after the move the
/// mirror holds the 42 resident chunks, each decoding to its CPU voxels, and the evicted
/// chunks' slots went to the free lists. The 64 MiB reservation is made once: its bytes are
/// the budget rounded down to whole pages and the window's 343 records, and no sync, eviction
/// or window move creates, copies or resizes a buffer.
#[test]
fn a_following_window_mirrors_the_streamed_residency() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (_, mut res) = World::new(&mixed_table()).into_writer();
    let world = std::sync::Arc::clone(res.world());
    let mut s = Streamer::new(
        Arc::new(Mixed),
        StreamConfig {
            residency: Residency {
                r_full: 2,
                r_lod: 2,
                hysteresis: 1,
                clip: None,
            },
            workers: 4,
            persist: PersistConfig::default(),
        },
    );
    let mut gpu = GpuWorld::with_config(&device, &queue, small(MirrorWindow::Follow { side: 7 }));
    // 343 records, then whole pages of what is left past the placeholders: 253 pages on one
    // shard (lavapipe's 2 097 152 units), the other three shards one-unit placeholders.
    assert_eq!(gpu.reserved_records(), 343);
    let pages = (SMALL_BUDGET - 343 * RECORD_BYTES - PLACEHOLDER_BYTES) / PAGE_BYTES;
    assert_eq!(pages, 253);
    assert_eq!(u64::from(gpu.reserved_units()), pages * 4096);
    let reserved = 343 * RECORD_BYTES + pages * PAGE_BYTES + 3 * UNIT_BYTES;
    assert_eq!(gpu.allocated_bytes(), reserved);
    assert!(SMALL_BUDGET - reserved < PAGE_BYTES + PLACEHOLDER_BYTES);
    let buffers = reserved_buffers(&gpu);

    let focus = VoxelCoord([0, 0, 0]);
    s.update(&[focus]);
    let ev = s.wait_idle(&mut res);
    gpu.apply_events(&ev);
    gpu.set_focus(focus);
    let st = gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!(gpu.allocated_bytes(), reserved);
    assert_pressure(&gpu);
    assert_eq!(st.chunks, 33);
    assert_eq!(gpu.mirrored_chunks(), 33);
    let first = world.store().coords();
    let rb = Readback::new(&device, &queue, &gpu);
    let mut old_units = HashSet::new();
    for &c in &first {
        old_units.extend(rb.assert_chunk(&gpu, &world, c));
    }

    let focus = VoxelCoord([192, 0, 0]);
    s.update(&[focus]);
    let ev = s.wait_idle(&mut res);
    assert_eq!(ev.evicted.len(), 22);
    let evicted_units: HashSet<u32> = ev
        .evicted
        .iter()
        .flat_map(|&c| (0..512).map(move |slot| (c, slot)))
        .filter_map(|(c, slot)| gpu.entry(c, slot))
        .filter(|e| e & FULL_BIT != 0)
        .map(|e| e & UNIT_MASK)
        .collect();
    assert!(!evicted_units.is_empty());
    let (live_before, allocated_before) = (gpu.mirror_bytes(), gpu.allocated_bytes());
    gpu.apply_events(&ev);
    // Eviction lowers the live accounting; the reservation stays.
    assert!(gpu.mirror_bytes() < live_before);
    assert_eq!(gpu.allocated_bytes(), allocated_before);
    assert_eq!(gpu.allocated_bytes(), reserved);
    assert_pressure(&gpu);
    // Eviction returns exactly the evicted chunks' slots: to their bins' free lists, or with
    // a page that emptied, to the free pages.
    for &u in &evicted_units {
        assert!(is_free(&gpu, u), "unit {u}");
    }
    assert_units_accounted(&gpu);

    gpu.set_focus(focus);
    let st = gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!(st.pending_chunks, 0);
    // The window moved by three chunks; nothing was created or resized.
    assert_eq!(gpu.allocated_bytes(), reserved);
    assert_eq!(reserved_buffers(&gpu), buffers);
    assert_pressure(&gpu);
    let resident = world.store().coords();
    assert_eq!(resident.len(), 42);
    assert_eq!(gpu.mirrored_chunks(), 42);
    for &c in &ev.evicted {
        assert!(!gpu.is_mirrored(c));
    }
    let rb = Readback::new(&device, &queue, &gpu);
    let mut live = HashSet::new();
    let mut units = 0u64;
    for &c in &resident {
        for u in rb.assert_chunk(&gpu, &world, c) {
            assert!(live.insert(u), "unit {u} held twice");
            assert!(!is_free(&gpu, u), "unit {u} is live and free");
            units += u64::from(BINS[svet_render::debug::bin_of_unit(&gpu, u).unwrap()]);
        }
    }
    assert_eq!(gpu.live_bricks(), full_bricks(&world, &resident));
    assert_eq!(live.len() as u32, gpu.live_bricks());
    assert_eq!(units, gpu.live_units());
    assert_units_accounted(&gpu);
    // The evicted chunks' table entries are gone: their wrapped indices now hold new chunks
    // or nothing.
    for &c in &ev.evicted {
        let t = svet_render::debug::table_index(&gpu, c) as usize;
        let holder = resident
            .iter()
            .find(|&&r| svet_render::debug::table_index(&gpu, r) as usize == t);
        match holder {
            Some(&r) => assert_eq!(Some(rb.table[t]), svet_render::debug::record_index(&gpu, r)),
            None => assert_eq!(rb.table[t], ABSENT),
        }
    }
    assert!(old_units.len() > 100);
}

/// A two-tier residency through the mirror: LOD records decode to the world's mips, and a
/// demoted chunk trades its full record for a LOD one, its slots going back to the pool.
#[test]
fn lod_records_decode_to_the_mips_and_demotion_frees_the_full_slots() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (_, mut res) = World::new(&mixed_table()).into_writer();
    let world = std::sync::Arc::clone(res.world());
    let mut s = Streamer::new(
        Arc::new(Mixed),
        StreamConfig {
            residency: Residency {
                r_full: 1,
                r_lod: 2,
                hysteresis: 0,
                clip: None,
            },
            workers: 4,
            persist: PersistConfig::default(),
        },
    );
    let mut gpu = GpuWorld::with_config(&device, &queue, small(MirrorWindow::Follow { side: 7 }));
    let mut step = |s: &mut Streamer, gpu: &mut GpuWorld, focus: VoxelCoord| {
        s.update(&[focus]);
        let ev = s.wait_idle(&mut res);
        gpu.apply_events(&ev);
        gpu.set_focus(focus);
        gpu.sync_now(&world, &device, &queue).unwrap();
        ev
    };
    step(&mut s, &mut gpu, VoxelCoord([0, 0, 0]));
    assert_eq!(world.lod_coords().len(), 26);
    let rb = Readback::new(&device, &queue, &gpu);
    for c in world.store().coords() {
        assert!(!gpu.is_lod(c));
        rb.assert_chunk(&gpu, &world, c);
    }
    let mut lod_slots = 0;
    for c in world.lod_coords() {
        assert!(gpu.is_lod(c));
        lod_slots += rb.assert_lod(&gpu, &world, c).len();
    }
    assert!(
        lod_slots > 26,
        "the ring holds Full mip-bricks: {lod_slots}"
    );

    let demoted = ChunkCoord([1, 0, 0]);
    let full_units: HashSet<u32> = (0..512)
        .filter_map(|slot| gpu.entry(demoted, slot))
        .filter(|e| e & FULL_BIT != 0)
        .map(|e| e & UNIT_MASK)
        .collect();
    assert!(!full_units.is_empty());

    let ev = step(&mut s, &mut gpu, VoxelCoord([-64, 0, 0]));
    assert!(ev.demoted.contains(&demoted));
    assert!(gpu.is_lod(demoted));
    let rb = Readback::new(&device, &queue, &gpu);
    let mut live = HashSet::new();
    for c in world.store().coords() {
        live.extend(rb.assert_chunk(&gpu, &world, c));
    }
    for c in world.lod_coords() {
        live.extend(rb.assert_lod(&gpu, &world, c));
    }
    assert_eq!(live.len() as u32, gpu.live_bricks());
    // Each slot the demoted chunk's full record held is free (alone or in a free page), or
    // reused by a live record; every unit handed out is accounted for.
    for &u in &full_units {
        assert!(is_free(&gpu, u) != live.contains(&u), "unit {u}");
    }
    assert!(full_units.iter().any(|&u| is_free(&gpu, u)));
    assert_units_accounted(&gpu);
    let lod_full = world.lod(demoted).unwrap().full_bricks();
    assert!(
        lod_full < full_units.len(),
        "{lod_full} mip-bricks for {} bricks",
        full_units.len()
    );
}

/// A demotion that frees its pages in the same sync fits a full pool: eight `Checker` chunks
/// fill a four-page reservation of 3-unit slots; demoting them and adding a farther LOD-only chunk fits, its mip-bricks taking
/// what the demotions free. A pool check that credited no tier change's frees would fail it
/// with `PoolTooLarge`.
#[test]
fn a_plain_demotion_fits_a_full_pool() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, chunks, mixed) = tier_world();
    for x in 0..8 {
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
    gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!(gpu.live_bricks(), 4096);
    assert_eq!(gpu.pages_issued(), 4);
    assert_eq!(gpu.reserved_units(), 4 * 4096);

    for x in 0..8 {
        let own = Arc::new(ChunkMips::build(&chunks[x as usize].read().unwrap()));
        to_lod(&world, x, &own);
    }
    world.insert_lod(ChunkCoord([8, 0, 0]), mixed[8].clone());
    let st = gpu
        .sync_now(&world, &device, &queue)
        .expect("the demotions free slots first");
    assert_eq!(st.chunks, 9);
    assert_eq!(gpu.live_bricks(), mixed[8].full_bricks() as u32);
    let rb = Readback::new(&device, &queue, &gpu);
    for x in 0..9 {
        rb.assert_lod(&gpu, &world, ChunkCoord([x, 0, 0]));
    }
}

/// A dug chunk goes first: on a four-page pool holding a `Floor` chunk at the focus (a page
/// of 2-unit slots) and four far `Checker` chunks (2048 3-unit slots, two pages, 682 spare),
/// five nearer chunks are promoted from LOD-only (their checkerboard mips take no slot) while
/// a fill at the focus gains `Full` bricks. The dug chunk uploads and reads back to its
/// edited voxels; the promotions that fit (682 spare and a fourth page of 1365: three of 512)
/// follow nearest first, and only chunks farther than every uploaded one are deferred.
#[test]
fn a_dug_chunk_uploads_ahead_of_farther_promotions() {
    let Some((device, queue)) = device() else {
        return;
    };
    let extent = ChunkExtent::new([0, 0, 0], [10, 1, 1]);
    let (mut writer, _residency) =
        World::generate(extent, &FloorAndChecker, &numbered_table(2)).into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut held = Vec::new();
    for x in 1..6 {
        let c = ChunkCoord([x, 0, 0]);
        let chunk = world.store().remove(c).unwrap();
        world.insert_lod(c, Arc::new(ChunkMips::build(&chunk.read().unwrap())));
        held.push((c, chunk));
    }
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: pages_budget(4, 10),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(extent))
        },
    );
    gpu.set_focus(VoxelCoord([1, 1, 1]));
    gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!(gpu.live_bricks(), 64 + 4 * 512);
    assert_eq!(gpu.pages_issued(), 3);

    let r = writer
        .apply(&EditOp::box_(
            center_of_voxel([0, 0, 8]),
            center_of_voxel([16, 8, 10]),
            Mode::Fill(1),
        ))
        .unwrap();
    assert_eq!(r.touched, [ChunkCoord([0, 0, 0])]);
    for (c, chunk) in held {
        world.remove_lod(c);
        world.store().write_lock().insert(c, chunk);
    }
    let st = gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!(st.chunks, 4);
    assert_eq!(st.deferred_chunks, 2);
    let rb = Readback::new(&device, &queue, &gpu);
    rb.assert_chunk(&gpu, &world, ChunkCoord([0, 0, 0]));
    assert_eq!(full_bricks(&world, &[ChunkCoord([0, 0, 0])]), 66);
    for x in 1..4 {
        rb.assert_chunk(&gpu, &world, ChunkCoord([x, 0, 0]));
    }
    for x in 4..6 {
        assert!(gpu.is_lod(ChunkCoord([x, 0, 0])), "x {x} deferred");
    }
}

/// A demotion is not blocked: the nearest selected chunk, a promotion of 512 bricks, does not
/// fit a two-page pool with 170 spare 3-unit slots; two farther demotions behind it do (they
/// need nothing), upload and read back to their mips, and free 1024 slots, so the promotion
/// uploads in the next sync.
#[test]
fn a_demotion_behind_a_deferred_chunk_still_uploads() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, chunks, _) = tier_world();
    let own: Vec<Arc<ChunkMips>> = chunks
        .iter()
        .map(|c| Arc::new(ChunkMips::build(&c.read().unwrap())))
        .collect();
    world.insert_lod(ChunkCoord([0, 0, 0]), own[0].clone());
    for x in 1..6 {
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
    gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!(gpu.live_bricks(), 5 * 512);
    assert_eq!(gpu.pages_issued(), 2);
    assert_eq!(gpu.bin_stats()[bin_of(3)].spare, 2 * 1365 - 5 * 512);

    world.remove_lod(ChunkCoord([0, 0, 0]));
    to_full(&world, 0, &chunks);
    for x in 4..6 {
        to_lod(&world, x, &own[x as usize]);
    }
    let st = gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!((st.chunks, st.deferred_chunks), (2, 1));
    assert!(gpu.is_lod(ChunkCoord([0, 0, 0])), "the promotion waits");
    let rb = Readback::new(&device, &queue, &gpu);
    for x in 4..6 {
        rb.assert_lod(&gpu, &world, ChunkCoord([x, 0, 0]));
    }
    let st = gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!((st.chunks, st.deferred_chunks), (1, 0));
    let rb = Readback::new(&device, &queue, &gpu);
    rb.assert_chunk(&gpu, &world, ChunkCoord([0, 0, 0]));
}

/// A LOD-only chunk that was full in between, unseen by the mirror, and came back LOD-only with
/// other mips is rewritten to them: chunk 0 is mirrored LOD-only with its own mips (a
/// checkerboard's, uniform), then made full and LOD-only again with `Mixed` mips (standing for
/// the mips of a chunk edited while full) before the next sync, which uploads that one chunk;
/// its record decodes to the new mips.
#[test]
fn a_chunk_full_in_between_comes_back_with_its_new_mips() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, chunks, mixed) = tier_world();
    let c = ChunkCoord([0, 0, 0]);
    let own = Arc::new(ChunkMips::build(&chunks[0].read().unwrap()));
    world.insert_lod(c, own);
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig::new(MirrorWindow::Fixed(world.extent())),
    );
    gpu.set_focus(VoxelCoord([1, 1, 1]));
    gpu.sync_now(&world, &device, &queue).unwrap();
    assert!(gpu.is_lod(c));
    assert_eq!(gpu.live_bricks(), 0, "a checkerboard's mips take no slot");

    world.remove_lod(c);
    to_full(&world, 0, &chunks);
    to_lod(&world, 0, &mixed[0]);
    let st = gpu.sync_now(&world, &device, &queue).unwrap();
    assert_eq!(st.chunks, 1);
    assert!(gpu.is_lod(c));
    assert_eq!(gpu.live_bricks(), mixed[0].full_bricks() as u32);
    let rb = Readback::new(&device, &queue, &gpu);
    rb.assert_lod(&gpu, &world, c);
}

/// A chunk edited while it waits with a kept size uploads its edited words: the floor of
/// [`a_sync_stops_at_its_time_budget`] under its budget of 8 uploads a sync; after the first
/// sync the farthest chunk (the unbudgeted order's last) gains a 3 x 3 x 2 block of the floor
/// material above the floor. The next sync sizes that chunk again and only it (55 kept), and
/// once drained the mirror's records and pool read back byte-identical to an unbudgeted sync
/// of a world edited the same way before its first sync.
#[test]
fn a_chunk_edited_while_deferred_uploads_its_edited_words() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = MaterialTable::new();
    t.push(Material::named("floor"));
    let extent = ChunkExtent::new([0, 0, 0], [8, 8, 1]);
    let fresh = || World::generate(extent, &Floor, &t);
    let step = std::time::Duration::from_micros(250);

    // The unbudgeted order's last chunk, from an unedited mirror.
    let probe_world = fresh();
    let mut probe = GpuWorld::with_config(&device, &queue, small(MirrorWindow::Fixed(extent)));
    probe.sync_now(&probe_world, &device, &queue).unwrap();
    let last = *probe_world
        .store()
        .coords()
        .iter()
        .max_by_key(|&&c| svet_render::debug::record_index(&probe, c))
        .unwrap();
    let edit = |w: &mut WorldWriter| {
        let v = last.min_voxel().0;
        let r = w
            .apply(&EditOp::box_(
                center_of_voxel([v[0] + 1, v[1] + 1, v[2] + 3]),
                center_of_voxel([v[0] + 4, v[1] + 4, v[2] + 5]),
                Mode::Fill(1),
            ))
            .unwrap();
        assert_eq!(r.changed_from, [(0, 18)]);
    };

    let mut whole_writer = fresh().into_writer().0;
    edit(&mut whole_writer);
    let whole_world = Arc::clone(whole_writer.world());
    let mut whole = GpuWorld::with_config(&device, &queue, small(MirrorWindow::Fixed(extent)));
    whole.sync_now(&whole_world, &device, &queue).unwrap();

    let mut split_writer = fresh().into_writer().0;
    let split_world = Arc::clone(split_writer.world());
    let mut split = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            sync_budget_time: Some(8 * step),
            ..small(MirrorWindow::Fixed(extent))
        },
    );
    split.set_sync_clock(stepping_clock(step, SyncPoint::Uploaded));
    let s = split.sync_now(&split_world, &device, &queue).unwrap();
    assert_eq!((s.chunks, s.sized_chunks, s.pending_chunks), (8, 64, 56));
    assert_eq!(
        svet_render::debug::record_index(&split, last),
        None,
        "the edited chunk is still deferred"
    );
    edit(&mut split_writer);
    let s = split.sync_now(&split_world, &device, &queue).unwrap();
    assert_eq!(
        (s.sized_chunks, s.kept_sizes),
        (1, 55),
        "only the edited chunk is sized again"
    );
    while split.pending_chunks() > 0 {
        split.sync_now(&split_world, &device, &queue).unwrap();
    }
    let coords = whole_world.store().coords();
    let order = |gpu: &GpuWorld| -> Vec<Option<u32>> {
        coords
            .iter()
            .map(|&c| svet_render::debug::record_index(gpu, c))
            .collect()
    };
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

/// A window move in x, in z and by a jump leaves the column map holding the window's sheets
/// only, and a column's lowest top changes only with a chunk the change list names: after
/// every sync of a streamed `Mixed` world (full and LOD-only chunks over five chunk layers in
/// z), no sheet lies outside the window, and a copy of the lowest tops kept as the bake's
/// shadow keeps it (refreshed for the named chunks' columns inside the window, pruned to the
/// window) equals `column_lowest` for every column of the window. A move of the window alone
/// in z, with nothing arriving or dropping, names no chunk and changes no column's lowest top.
#[test]
fn a_column_lowest_top_changes_only_with_a_named_chunk() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (_, mut res) = World::new(&mixed_table()).into_writer();
    let world = std::sync::Arc::clone(res.world());
    let mut s = Streamer::new(
        Arc::new(Mixed),
        StreamConfig {
            residency: Residency {
                r_full: 1,
                r_lod: 2,
                hysteresis: 0,
                clip: None,
            },
            workers: 4,
            persist: PersistConfig::default(),
        },
    );
    let mut gpu = GpuWorld::with_config(&device, &queue, small(MirrorWindow::Follow { side: 7 }));
    let columns = |w: ChunkExtent| {
        (w.min.0[1]..w.max.0[1]).flat_map(move |y| (w.min.0[0]..w.max.0[0]).map(move |x| [x, y]))
    };
    let inside =
        |w: ChunkExtent, k: [i32; 2]| (0..2).all(|a| k[a] >= w.min.0[a] && k[a] < w.max.0[a]);
    let mut kept: std::collections::HashMap<[i32; 2], i32> = Default::default();
    // The shadow's reading of one sync: the named chunks' columns (every column when the list
    // went untracked), then every column of the window read against the mirror.
    let read = |gpu: &GpuWorld, kept: &mut std::collections::HashMap<[i32; 2], i32>, at: &str| {
        let w = gpu.window();
        assert_eq!(
            svet_render::debug::column_sheets_outside_window(gpu),
            0,
            "{at}: sheets outside"
        );
        let named = gpu.take_changes();
        kept.retain(|k, _| inside(w, *k));
        match &named {
            None => {
                kept.clear();
                for k in columns(w) {
                    kept.insert(k, gpu.column_lowest(k[0], k[1]));
                }
            }
            Some(list) => {
                for c in list {
                    let k = [c.0[0], c.0[1]];
                    if inside(w, k) {
                        kept.insert(k, gpu.column_lowest(k[0], k[1]));
                    }
                }
            }
        }
        let mut some = 0;
        for k in columns(w) {
            let lowest = gpu.column_lowest(k[0], k[1]);
            some += usize::from(lowest != COLUMN_NONE);
            assert_eq!(
                kept.get(&k).copied().unwrap_or(COLUMN_NONE),
                lowest,
                "{at}: column {k:?}"
            );
        }
        (named, some)
    };
    let mut layers = HashSet::new();
    let mut lod = 0;
    for (focus, at) in [
        ([0, 0, 0], "first"),
        ([64, 0, 0], "x"),
        ([64, 0, 64], "z"),
        ([64 * 21, -64 * 9, 64 * 6], "jump"),
    ] {
        let focus = VoxelCoord(focus);
        s.update(&[focus]);
        let ev = s.wait_idle(&mut res);
        gpu.apply_events(&ev);
        gpu.set_focus(focus);
        let st = gpu.sync_now(&world, &device, &queue).unwrap();
        assert_eq!(st.pending_chunks, 0, "{at}");
        let (named, some) = read(&gpu, &mut kept, at);
        assert_eq!(
            named.is_none(),
            at == "first",
            "{at}: a tracked list after the first"
        );
        assert!(some > 0, "{at}: a column holds a top");
        layers.extend(gpu.full_chunks().map(|c| c.0[2]));
        lod += world.lod_coords().len();
        // The window alone moves a chunk up and back: every resident chunk stays inside it.
        let before: Vec<i32> = columns(gpu.window())
            .map(|k| gpu.column_lowest(k[0], k[1]))
            .collect();
        for dz in [64, 0] {
            gpu.set_focus(VoxelCoord([focus.0[0], focus.0[1], focus.0[2] + dz]));
            let st = gpu.sync_now(&world, &device, &queue).unwrap();
            assert_eq!(st.pending_chunks, 0, "{at} dz {dz}");
            let (named, _) = read(&gpu, &mut kept, &format!("{at} dz {dz}"));
            assert_eq!(named, Some(Vec::new()), "{at} dz {dz}: no chunk named");
            let after: Vec<i32> = columns(gpu.window())
                .map(|k| gpu.column_lowest(k[0], k[1]))
                .collect();
            assert_eq!(after, before, "{at} dz {dz}: the lowest tops");
        }
    }
    assert!(layers.len() >= 3, "full chunks over chunk z {layers:?}");
    assert!(lod > 0, "LOD-only chunks were held");
}

/// Every level-1 table entry of `gpu`'s window around its focus against `world`: a clip chunk
/// the world holds reads as it is (uniform air `EMPTY_BIT`, uniform solid `CLIP_UNIFORM_BIT`
/// with its material, `Cells` a record whose full bricks decode to the chunk's bricks, each
/// record named once), one it does not hold `ABSENT`. Returns the entries by kind.
fn assert_level_table(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    gpu: &GpuWorld,
    world: &World,
    min: [i32; 3],
    w: i32,
) -> [u32; 4] {
    use svet_render::internals::{
        CLIP_UNIFORM_BIT, EMPTY_BIT, ENTRY_WORD, RECORD_MASK, RECORD_WORDS,
    };
    let rb = Readback::new(device, queue, gpu);
    let base = svet_render::debug::clip_table_base(gpu) as usize;
    let mut kinds = [0u32; 4];
    let mut records = HashSet::new();
    for z in min[2]..min[2] + w {
        for y in min[1]..min[1] + w {
            for x in min[0]..min[0] + w {
                let at = lod::ClipCoord::new(1, [x, y, z]);
                let wr = [x, y, z].map(|c| c.rem_euclid(w));
                let e = rb.table[base + (wr[0] + w * (wr[1] + w * wr[2])) as usize];
                match world.clip(at).as_deref() {
                    None => {
                        assert_eq!(e, ABSENT, "{at:?}");
                        kinds[0] += 1;
                    }
                    Some(lod::ClipChunk::Uniform(m)) if *m == AIR => {
                        assert_eq!(e, EMPTY_BIT, "{at:?}");
                        kinds[1] += 1;
                    }
                    Some(lod::ClipChunk::Uniform(m)) => {
                        assert_eq!(e, CLIP_UNIFORM_BIT | u32::from(*m), "{at:?}");
                        kinds[2] += 1;
                    }
                    Some(lod::ClipChunk::Cells(ch)) => {
                        use svet_render::internals::{TRANSLUCENT_BIT, UNIT_WORDS};
                        assert_eq!(e & CLIP_UNIFORM_BIT, 0, "{at:?}");
                        let rec = e & RECORD_MASK;
                        assert!(records.insert(rec), "{at:?}: record {rec} twice");
                        let r = rec as usize * RECORD_WORDS + ENTRY_WORD;
                        let mats = world.materials();
                        let mut non_empty = 0;
                        for i in 0..svet_world::layout::CHUNK_BRICKS {
                            let b = rb.records[r + i];
                            let brick = ch.brick(i);
                            if b != 0 {
                                non_empty += 1;
                            }
                            if b & FULL_BIT != 0 {
                                // Every mixed clip brick sits in the 1-unit (`64 B`) mask bin.
                                let u = b & UNIT_MASK;
                                assert_eq!(
                                    svet_render::debug::bin_of_unit(gpu, u),
                                    Some(bin_of(1)),
                                    "{at:?} brick {i} must use 1-unit bin"
                                );
                                let w0 = u as usize * UNIT_WORDS;
                                for z in 0..8 {
                                    let got = u64::from(rb.pool[w0 + 2 * z])
                                        | u64::from(rb.pool[w0 + 2 * z + 1]) << 32;
                                    let mut want = 0u64;
                                    for y in 0..8 {
                                        for x in 0..8 {
                                            let m = brick.get(x + 8 * y + 64 * z);
                                            if m != AIR && !mats.is_translucent(m) {
                                                want |= 1u64 << (x + 8 * y);
                                            }
                                        }
                                    }
                                    assert_eq!(got, want, "{at:?} brick {i} z={z}");
                                }
                            } else {
                                // 0-unit sentinel: either all-empty (`0`) or all-opaque (`!= 0 && no TRANSLUCENT_BIT`).
                                let want_opaque = b != 0 && (b & TRANSLUCENT_BIT) == 0;
                                for z in 0..8 {
                                    for y in 0..8 {
                                        for x in 0..8 {
                                            let m = brick.get(x + 8 * y + 64 * z);
                                            let opaque = m != AIR && !mats.is_translucent(m);
                                            assert_eq!(
                                                opaque, want_opaque,
                                                "{at:?} brick {i} [{x},{y},{z}]"
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        assert!(
                            non_empty > 0 || e & EMPTY_BIT != 0,
                            "{at:?}: no non-empty brick"
                        );
                        kinds[3] += 1;
                    }
                }
            }
        }
    }
    kinds
}

/// Plan 0033 Phase 4 bar 2 (brief 4a): the plane with a box beside each focus, level 1
/// generated over a strip 60 level-1 chunks long: with the focus at the origin and then 20 level-1 chunks (2560 voxels)
/// in +x, every level-1 table entry of the window reads back as `World::clip` holds that clip
/// chunk, and the window moved: the entries that left were freed (the records held after the
/// move are the window's `Cells` chunks alone) and the ones that entered were written.
#[test]
fn the_level_tables_follow_the_focus() {
    use svet_world::lod::{MipRule, PlaneBoxSource};
    let Some((device, queue)) = device() else {
        return;
    };
    let table = mixed_table();
    let source = PlaneBoxSource::new(1)
        .with_box([100, -30, 0], [300, 60, 77], 1)
        .with_box([2660, -30, 0], [2860, 60, 77], 1);
    let world = World::generate(ChunkExtent::new([-1, -1, -1], [1, 1, 1]), &source, &table);
    world.generate_clip(
        1,
        ChunkExtent::new([-10, -6, -2], [50, 6, 2]),
        MipRule::Half,
        &source,
        4,
    );
    let r = 4;
    let w = 2 * r + 1;
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            clip_window: r,
            clip_records: 256,
            clip_quads: 1 << 18,
            ..small(MirrorWindow::Fixed(world.extent()))
        },
    );
    gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
    let mut readings = Vec::new();
    for x in [0, 20 * 128] {
        gpu.set_focus(VoxelCoord([x, 0, 20]));
        gpu.sync_now(&world, &device, &queue).expect("fits");
        let s = svet_render::debug::far_stats(&gpu).expect("the far field is set");
        assert_eq!(s.pending, 0);
        let min = [x / 128 - r, -r, -r];
        let kinds = assert_level_table(&device, &queue, &gpu, &world, min, w);
        assert_eq!(kinds.iter().sum::<u32>(), (w * w * w) as u32);
        assert_eq!(
            [s.air[0], s.solid[0], s.cells[0]],
            [kinds[1], kinds[2], kinds[3]]
        );
        assert!(kinds[3] > 0 && kinds[2] > 0 && kinds[1] > 0, "{kinds:?}");
        println!("focus x {x}: entries absent, air, solid, cells {kinds:?}; {s:?}");
        readings.push(s);
    }
    assert_eq!(readings[1].moves, [1, 0, 0]);
    assert!(readings[1].quads[0] > 0);
}

/// The far field's uploads stop once the sync's time budget is spent: with a clock that
/// spends the budget at every write, each sync uploads at most one clip chunk, and once
/// nothing is pending the level holds the table entries, the draws and the quads of a mirror
/// with no time budget, before and after a window's move. The uniform solid chunks' draws
/// come and go with their neighbours' entries, whatever the order of arrival, and none is
/// meshed (Plan 0139 Phase 2).
#[test]
fn the_far_fields_meshing_stops_at_the_syncs_time_budget() {
    use svet_world::lod::{MipRule, PlaneBoxSource};
    let Some((device, queue)) = device() else {
        return;
    };
    let table = mixed_table();
    let source = PlaneBoxSource::new(1)
        .with_box([100, -30, 0], [300, 60, 77], 1)
        .with_box([2660, -30, 0], [2860, 60, 77], 1);
    let world = World::generate(ChunkExtent::new([-1, -1, -1], [1, 1, 1]), &source, &table);
    world.generate_clip(
        1,
        ChunkExtent::new([-10, -6, -2], [50, 6, 2]),
        MipRule::Half,
        &source,
        4,
    );
    let r = 4;
    let w = 2 * r + 1;
    let step = std::time::Duration::from_millis(1);
    let cfg = |time| GpuWorldConfig {
        clip_window: r,
        clip_records: 256,
        clip_quads: 1 << 18,
        sync_budget_time: time,
        ..small(MirrorWindow::Fixed(world.extent()))
    };
    let mut whole = GpuWorld::with_config(&device, &queue, cfg(None));
    let mut split = GpuWorld::with_config(&device, &queue, cfg(Some(step)));
    split.set_sync_clock(stepping_clock(step, SyncPoint::Uploaded));
    for gpu in [&mut whole, &mut split] {
        gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
    }
    for x in [0, 20 * 128] {
        let focus = VoxelCoord([x, 0, 20]);
        whole.set_focus(focus);
        whole.sync_now(&world, &device, &queue).expect("fits");
        let want = svet_render::debug::far_stats(&whole).expect("the far field is set");
        assert_eq!(want.pending, 0);
        split.set_focus(focus);
        let mut last = svet_render::debug::far_stats(&split).expect("the far field is set");
        let mut syncs = 0;
        loop {
            split.sync_now(&world, &device, &queue).expect("fits");
            syncs += 1;
            let s = svet_render::debug::far_stats(&split).expect("the far field is set");
            assert!(
                s.uploaded - last.uploaded <= 1,
                "focus x {x}, sync {syncs}: {} uploaded in one sync",
                s.uploaded - last.uploaded
            );
            last = s;
            if last.pending == 0 {
                break;
            }
            assert!(syncs < 20_000, "focus x {x}: still pending {last:?}");
        }
        println!("focus x {x}: {syncs} syncs; {last:?}");
        assert!(
            want.solid[0] > 0 && want.quads[0] > 0,
            "focus x {x}: {want:?}"
        );
        let min = [x / 128 - r, -r, -r];
        let kinds = assert_level_table(&device, &queue, &split, &world, min, w);
        assert_eq!(kinds.iter().sum::<u32>(), (w * w * w) as u32);
        assert_eq!(
            (last.air, last.solid, last.cells, last.quads, last.moves),
            (want.air, want.solid, want.cells, want.quads, want.moves)
        );
        assert_eq!(last.pool_quads[0], want.pool_quads[0]);
    }
}

/// Plan 0139 Phase 2: a uniform solid clip chunk is never meshed. Three of them in a row
/// under the plane, the clip chunk over the middle one (`Cells`: a box stands in it) held out
/// of the mirror: no draw and no quad, with no mesh call. Released, the middle chunk gains its
/// draw, six quads, and its two neighbours none; the one mesh call of the step is the `Cells`
/// chunk's own (the world was generated in place, so no worker's mesh came with it). Held
/// again, the draw is gone and the pool holds no quad.
#[test]
fn a_uniform_solid_chunk_draws_six_fixed_quads_beside_cells() {
    use svet_world::lod::{ClipCoord, MipRule, PlaneBoxSource};
    let Some((device, queue)) = device() else {
        return;
    };
    let table = mixed_table();
    let source = PlaneBoxSource::new(1).with_box([10, 10, 0], [20, 20, 10], 1);
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &source, &table);
    world.generate_clip(
        1,
        ChunkExtent::new([-1, 0, -1], [2, 1, 0]),
        MipRule::Half,
        &source,
        2,
    );
    let over = ClipCoord::new(1, [0, 0, 0]);
    world.generate_clip(
        1,
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        MipRule::Half,
        &source,
        1,
    );
    assert!(matches!(
        world.clip(over).as_deref(),
        Some(lod::ClipChunk::Cells(_))
    ));
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            clip_window: 4,
            clip_records: 16,
            clip_quads: 1 << 12,
            ..small(MirrorWindow::Fixed(world.extent()))
        },
    );
    gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
    gpu.set_focus(VoxelCoord([0, 0, 20]));
    let step = |gpu: &mut GpuWorld, hold: bool| {
        svet_render::debug::hold_clip(gpu, over, hold);
        gpu.sync_now(&world, &device, &queue).expect("fits");
        gpu.sync_now(&world, &device, &queue).expect("fits");
        svet_render::debug::far_stats(gpu).expect("the far field is set")
    };
    let held = step(&mut gpu, true);
    assert_eq!((held.solid[0], held.cells[0], held.air[0]), (3, 0, 0));
    assert_eq!((held.free, held.uploaded, held.meshed), (3, 0, 0));
    assert_eq!((held.quads[0], held.pool_quads[0]), (0, 0), "no draw");
    let cells = svet_render::debug::far_clip_quads(&world, over).expect("resident") as u64;
    assert!(cells > 0);
    let shown = step(&mut gpu, false);
    assert_eq!((shown.solid[0], shown.cells[0]), (3, 1));
    assert_eq!(shown.quads[0], cells + 6, "the middle chunk's six quads");
    assert_eq!(shown.pool_quads[0], cells + 6);
    assert_eq!(
        shown.meshed, 1,
        "the `Cells` chunk's own mesh, none for a uniform one"
    );
    let again = step(&mut gpu, true);
    assert_eq!(
        (again.quads[0], again.pool_quads[0]),
        (0, 0),
        "the draw goes"
    );
    assert_eq!(again.meshed, 1);
}

/// Plan 0139 Phase 2: a uniform clip chunk of a translucent material shows its neighbour's
/// side as `Cells` and air do, and costs no mesh call. Three uniform solid chunks in a row
/// under the plane, the clip chunk over the middle one uniform glass and held out of the
/// mirror: no draw. Released, the middle chunk gains its six quads, the glass chunk draws
/// none, and `meshed` stays 0: the glass chunk's table entry (the uniform bit with the empty
/// bit) is what the solid one's draw reads. Held again, the draw is gone.
#[test]
fn a_uniform_solid_chunk_draws_six_fixed_quads_beside_translucent() {
    use svet_world::lod::{ClipCoord, MipRule, PlaneBoxSource};
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = mixed_table();
    let mut glass = Material::named("glass");
    glass.flags = MaterialFlags::TRANSLUCENT;
    let glass = table.push(glass);
    let source = PlaneBoxSource::new(1);
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &source, &table);
    world.generate_clip(
        1,
        ChunkExtent::new([-1, 0, -1], [2, 1, 0]),
        MipRule::Half,
        &source,
        2,
    );
    let over = ClipCoord::new(1, [0, 0, 0]);
    world.generate_clip(
        1,
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        MipRule::Half,
        &UniformSource(glass),
        1,
    );
    assert!(matches!(
        world.clip(over).as_deref(),
        Some(lod::ClipChunk::Uniform(m)) if *m == glass
    ));
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            clip_window: 4,
            clip_records: 16,
            clip_quads: 1 << 12,
            ..small(MirrorWindow::Fixed(world.extent()))
        },
    );
    gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
    gpu.set_focus(VoxelCoord([0, 0, 20]));
    let step = |gpu: &mut GpuWorld, hold: bool| {
        svet_render::debug::hold_clip(gpu, over, hold);
        gpu.sync_now(&world, &device, &queue).expect("fits");
        gpu.sync_now(&world, &device, &queue).expect("fits");
        svet_render::debug::far_stats(gpu).expect("the far field is set")
    };
    let held = step(&mut gpu, true);
    assert_eq!((held.solid[0], held.cells[0], held.air[0]), (3, 0, 0));
    assert_eq!((held.free, held.uploaded, held.meshed), (3, 0, 0));
    assert_eq!((held.quads[0], held.pool_quads[0]), (0, 0), "no draw");
    let shown = step(&mut gpu, false);
    // The stats count the glass chunk with the uniform ones: it has the uniform bit.
    assert_eq!((shown.solid[0], shown.cells[0], shown.air[0]), (4, 0, 0));
    assert_eq!(
        (shown.free, shown.uploaded),
        (3, 1),
        "the released one through the queue"
    );
    assert_eq!(
        (shown.quads[0], shown.pool_quads[0]),
        (6, 6),
        "the middle chunk's six quads, none for the glass or the row's ends"
    );
    assert_eq!(shown.meshed, 0, "no uniform chunk is meshed");
    assert_eq!(svet_render::debug::far_clip_quads(&world, over), Some(0));
    let again = step(&mut gpu, true);
    assert_eq!(
        (again.quads[0], again.pool_quads[0]),
        (0, 0),
        "the draw goes"
    );
    assert_eq!(again.meshed, 0);
}

/// Plan 0033 Phase 9's stutter, its scroll frames: a window's move dirties a row of column
/// tiles at once, each merged from its clip chunks' sheets and written with its sun term, which
/// one sync did whole. The tiles' writes stop once the far field's part of the sync has spent
/// the time budget: with a clock that spends it at every write, each sync writes at most one
/// tile, and once nothing is pending the level's tiles read back as a mirror's with no time
/// budget, before and after the move.
#[test]
fn the_far_fields_column_tiles_stop_at_the_syncs_time_budget() {
    use svet_world::lod::{MipRule, PlaneBoxSource};
    let Some((device, queue)) = device() else {
        return;
    };
    let table = mixed_table();
    let source = PlaneBoxSource::new(1)
        .with_box([100, -30, 0], [300, 60, 77], 1)
        .with_box([2660, -30, 0], [2860, 60, 77], 1);
    let world = World::generate(ChunkExtent::new([-1, -1, -1], [1, 1, 1]), &source, &table);
    world.generate_clip(
        1,
        ChunkExtent::new([-10, -6, -2], [50, 6, 2]),
        MipRule::Half,
        &source,
        4,
    );
    let r = 4;
    let step = std::time::Duration::from_millis(1);
    let cfg = |time| GpuWorldConfig {
        clip_window: r,
        clip_records: 256,
        clip_quads: 1 << 18,
        sync_budget_time: time,
        ..small(MirrorWindow::Fixed(world.extent()))
    };
    let mut whole = GpuWorld::with_config(&device, &queue, cfg(None));
    let mut split = GpuWorld::with_config(&device, &queue, cfg(Some(step)));
    split.set_sync_clock(stepping_clock(step, SyncPoint::Uploaded));
    for gpu in [&mut whole, &mut split] {
        gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
    }
    for x in [0, 20 * 128] {
        let focus = VoxelCoord([x, 0, 20]);
        whole.set_focus(focus);
        whole.sync_now(&world, &device, &queue).expect("fits");
        let want = svet_render::debug::far_stats(&whole).expect("the far field is set");
        assert_eq!(want.pending, 0);
        split.set_focus(focus);
        let mut last = svet_render::debug::far_stats(&split).expect("the far field is set");
        let (mut syncs, mut written) = (0, 0);
        loop {
            split.sync_now(&world, &device, &queue).expect("fits");
            syncs += 1;
            let s = svet_render::debug::far_stats(&split).expect("the far field is set");
            let n = s.columns_written - last.columns_written;
            assert!(
                n <= 1,
                "focus x {x}, sync {syncs}: {n} column tiles written in one sync"
            );
            written += n;
            last = s;
            if last.pending == 0 {
                break;
            }
            assert!(syncs < 20_000, "focus x {x}: still pending {last:?}");
        }
        println!("focus x {x}: {syncs} syncs, {written} column tiles written; {last:?}");
        assert!(written > 0, "focus x {x}: no column tile written");
        let tiles = svet_render::debug::far_column_texels(&split, 1);
        assert!(
            tiles.iter().any(|&t| t != COLUMN_NONE),
            "focus x {x}: no top"
        );
        assert_eq!(
            tiles,
            svet_render::debug::far_column_texels(&whole, 1),
            "focus x {x}: the column tiles"
        );
        assert_eq!(
            (last.air, last.solid, last.cells, last.quads),
            (want.air, want.solid, want.cells, want.quads)
        );
    }
}

/// Plan 0033 Phase 9's stutter: clip chunks the stream generates before the far field is set
/// (the start-up's near residency) keep their stream workers' meshes. The streamer generates
/// level 1 around the origin with `ChunkWork` as its hook, the mirror takes the events with no
/// far state, then `set_far` places the level: every `Cells` clip chunk it uploads is meshed on
/// a worker, none on the render thread.
#[test]
fn clip_chunks_streamed_before_the_far_field_keep_their_worker_meshes() {
    use svet_world::lod::{ClipResidency, MipRule, PlaneBoxSource};
    let Some((device, queue)) = device() else {
        return;
    };
    let table = mixed_table();
    let (_, mut res) = World::new(&table).into_writer();
    let world = Arc::clone(res.world());
    let source = PlaneBoxSource::new(1)
        .with_box([100, -30, 0], [300, 60, 77], 2)
        .with_box([-500, 200, -40], [-260, 420, 90], 1);
    let r_clip = 3;
    let mut s = Streamer::new(
        Arc::new(source),
        StreamConfig {
            residency: Residency {
                r_full: 1,
                r_lod: 1,
                hysteresis: 1,
                clip: Some(ClipResidency {
                    levels: 1,
                    r_clip,
                    hysteresis: 1,
                    rule: MipRule::Half,
                }),
            },
            workers: 4,
            persist: PersistConfig::default(),
        },
    );
    s.set_prep(Some(Arc::new(svet_render::bake::ChunkWork::new(&table))));
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            clip_window: r_clip + 1,
            clip_records: 256,
            clip_quads: 1 << 18,
            ..small(MirrorWindow::Follow { side: 5 })
        },
    );
    let focus = VoxelCoord([0, 0, 20]);
    s.update(&[focus]);
    let ev = s.wait_idle(&mut res);
    assert!(
        !ev.clip_prepared.is_empty(),
        "the workers meshed no clip chunk"
    );
    gpu.apply_events(&ev);
    gpu.set_focus(focus);
    gpu.sync_now(&world, &device, &queue).expect("fits");
    gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
    gpu.sync_now(&world, &device, &queue).expect("fits");
    let st = svet_render::debug::far_stats(&gpu).expect("the far field is set");
    assert_eq!(st.pending, 0);
    assert!(st.cells[0] > 0, "{st:?}");
    assert_eq!(st.worker_meshes, u64::from(st.cells[0]), "{st:?}");
}

/// Plan 0139 Phase 4: the upload order follows the view the stream's events carry
/// ([`StreamEvents::view`]). Two `Cells` clip chunks of the coarsest level are pending: A, 480
/// voxels from the focus chunk's centre and behind it, and B, 800 voxels ahead. A sync whose
/// byte budget stops it after one upload mirrors B and not A when the events' view looks
/// along +x (a cone of 30 degrees: B inside, A outside), and A and not B when they carry no
/// view (nearest first).
#[test]
fn the_mirror_uploads_what_the_events_view_holds_first() {
    use svet_world::lod::{ClipChunk, ClipCoord, MipRule, PlaneBoxSource};
    use svet_world::stream::StreamView;
    let Some((device, queue)) = device() else {
        return;
    };
    let table = mixed_table();
    let (a, b) = (ClipCoord::new(1, [-4, 0, 0]), ClipCoord::new(1, [6, 0, 0]));
    let source = PlaneBoxSource::new(1)
        .with_box([-480, 20, 10], [-420, 60, 40], 1)
        .with_box([800, 20, 10], [840, 60, 40], 1);
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &source, &table);
    for at in [a, b] {
        world.generate_clip(
            1,
            ChunkExtent::new(at.chunk.0, at.chunk.0.map(|c| c + 1)),
            MipRule::Half,
            &source,
            1,
        );
        assert!(
            matches!(world.clip(at).as_deref(), Some(ClipChunk::Cells(_))),
            "{at:?} is a Cells chunk"
        );
    }
    let view = StreamView::new([16384, 0, 0], 14189);
    let focus = VoxelCoord([32, 32, 32]);
    assert!(view.holds_clip(focus.chunk(), b) && !view.holds_clip(focus.chunk(), a));
    for (view, first, second) in [(Some(view), b, a), (None, a, b)] {
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                clip_window: 8,
                clip_records: 16,
                clip_quads: 1 << 16,
                sync_budget_bytes: 1,
                ..small(MirrorWindow::Fixed(world.extent()))
            },
        );
        gpu.set_focus(focus);
        // The near window first, so the far field's sync starts with no byte spent.
        for _ in 0..8 {
            gpu.sync_now(&world, &device, &queue).expect("fits");
        }
        assert_eq!(gpu.pending_chunks(), 0);
        gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
        gpu.apply_events(&StreamEvents {
            view,
            ..StreamEvents::default()
        });
        gpu.sync_now(&world, &device, &queue).expect("fits");
        let mirrored = |at| svet_render::debug::clip_mirrored(&gpu, at);
        assert!(
            mirrored(first) && !mirrored(second),
            "view {view:?}: {first:?} first, mirrored {} and {}",
            mirrored(first),
            mirrored(second)
        );
        gpu.sync_now(&world, &device, &queue).expect("fits");
        assert!(svet_render::debug::clip_mirrored(&gpu, second));
    }
}

/// Plan 0139 Phase 4: a uniform air clip chunk's entry is written outside the sync's time
/// budget. A row of 22 `Cells` clip chunks along x, the farthest layer of level 1's window;
/// one world holds them alone, the other every clip chunk of the window, 12 145 of them
/// uniform air and nearer the focus. Under a clock that spends a fifth of the time budget at
/// each upload, each sync of either mirror uploads the same count of `Cells` chunks, 5 until
/// the row is whole, and the first sync of the full window writes its 12 145 air entries.
#[test]
fn uniform_air_entries_take_none_of_a_syncs_time_budget() {
    use svet_world::lod::{MipRule, PlaneBoxSource};
    let Some((device, queue)) = device() else {
        return;
    };
    let table = mixed_table();
    let source = PlaneBoxSource::new(1).with_box([-1400, 20, 10], [1400, 60, 40], 1);
    let r = 11;
    let world_of = |extent: ChunkExtent| {
        let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &source, &table);
        world.generate_clip(1, extent, MipRule::Half, &source, 4);
        world
    };
    let row = world_of(ChunkExtent::new([-11, 0, 0], [11, 1, 1]));
    let window = world_of(ChunkExtent::new([-r, -r, 0], [r + 1, r + 1, 2 * r + 1]));
    let step = std::time::Duration::from_millis(1);
    let mirror = |world: &World| {
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                clip_window: r,
                clip_records: 64,
                clip_quads: 1 << 18,
                ..small(MirrorWindow::Fixed(world.extent()))
            },
        );
        gpu.set_focus(VoxelCoord([32, 32, r * 128 + 64]));
        gpu.sync_now(world, &device, &queue).expect("fits");
        assert_eq!(gpu.pending_chunks(), 0);
        gpu.set_sync_budget_time(Some(5 * step));
        gpu.set_sync_clock(stepping_clock(step, SyncPoint::Uploaded));
        gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
        gpu
    };
    let (mut bare, mut full) = (mirror(&row), mirror(&window));
    let stats = |gpu: &GpuWorld| svet_render::debug::far_stats(gpu).expect("the far field is set");
    let mut cells = Vec::new();
    for sync in 0..6 {
        bare.sync_now(&row, &device, &queue).expect("fits");
        full.sync_now(&window, &device, &queue).expect("fits");
        let (b, f) = (stats(&bare), stats(&full));
        assert_eq!(f.cells[0], b.cells[0], "sync {sync}: {f:?} against {b:?}");
        assert_eq!((b.air[0], b.free), (0, 0), "sync {sync}: {b:?}");
        assert_eq!((f.air[0], f.free), (12_145, 12_145), "sync {sync}: {f:?}");
        cells.push(f.cells[0]);
    }
    assert_eq!(cells, [5, 10, 15, 20, 22, 22]);
}

/// Plan 0145 Phase 5: every level column whose drawn clip chunk changed in a sync flushes its
/// column tile and resets its sun-term tile in that same sync, ahead of the time-budgeted
/// `dirty_columns` backlog. With lower solid clip chunks mirrored and `Computed`, two higher
/// `Cells` chunks in distinct non-first columns (`[1, 0]` and `[2, 0]`) upload in one sync
/// under `sync_budget_time = Some(2 * step)` alongside four earlier dirty columns from free
/// uniform air entries: at the end of that single sync both uploaded columns hold their new
/// higher tops (`debug::far_column_texels`) and `SunTileState::NeverComputed`
/// (`debug::sun_term_state`), while the four non-uploaded dirty columns remain pending for
/// later syncs.
#[test]
fn a_drawn_clip_chunks_column_flushes_in_the_same_sync_under_budget() {
    use svet_render::{
        Frame,
        debug::SunTileState,
        internals::COLUMN_CELLS,
        sky::{Body, Sky},
    };
    use svet_world::lod::{ClipChunk, ClipCoord, MipRule, PlaneBoxSource};
    let Some((device, queue)) = device() else {
        return;
    };
    let table = mixed_table();
    let source = PlaneBoxSource::new(1)
        .with_box([140, 20, 0], [220, 100, 77], 1)
        .with_box([270, 20, 0], [350, 100, 77], 1);
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &source, &table);
    let r = 3;
    let edge = 2 * r + 1;
    world.generate_clip(
        1,
        ChunkExtent::new([-r, -r, -1], [r + 1, r + 1, 1]),
        MipRule::Half,
        &source,
        4,
    );
    let (c1, c2) = (ClipCoord::new(1, [1, 0, 0]), ClipCoord::new(1, [2, 0, 0]));
    for at in [c1, c2] {
        assert!(
            matches!(world.clip(at).as_deref(), Some(ClipChunk::Cells(_))),
            "{at:?} is a Cells chunk"
        );
    }
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            clip_window: r,
            clip_records: 64,
            clip_quads: 1 << 18,
            ..small(MirrorWindow::Fixed(world.extent()))
        },
    );
    let focus = VoxelCoord([32, 32, 32]);
    gpu.set_focus(focus);
    gpu.set_far(1, [96.0, f32::MAX, f32::MAX, 1.0e9]);
    for at in [c1, c2] {
        svet_render::debug::hold_clip(&mut gpu, at, true);
    }
    gpu.sync_now(&world, &device, &queue)
        .expect("initial sync fits");
    let mut frame = Frame::new(&device, &queue, 16, 16);
    frame.set_sky(Some(Sky::new(
        Body::sun([0.2, -0.3, 0.93]),
        Body::moon([0.0, 0.0, -1.0]),
    )));
    frame.drain_sun_terms(&gpu, [32.0, 32.0, 100.0]);
    let texel_at = |gpu: &GpuWorld, x: [i32; 2]| {
        let texels = svet_render::debug::far_column_texels(gpu, 1);
        let side = (edge * COLUMN_CELLS) as usize;
        let col = x.map(|v| v.div_euclid(128));
        let local = x.map(|v| v.rem_euclid(128) / 4);
        let tx = (col[0].rem_euclid(edge) * COLUMN_CELLS + local[0]) as usize;
        let ty = (col[1].rem_euclid(edge) * COLUMN_CELLS + local[1]) as usize;
        texels[ty * side + tx]
    };
    let (p1, p2) = ([180, 60], [310, 60]);
    for p in [p1, p2] {
        let (st, top) = svet_render::debug::sun_term_state(&gpu, 1, p);
        assert_eq!(st, SunTileState::Computed, "before landing at {p:?}");
        assert!(top.is_some_and(|t| t < 0), "lower top at {p:?}: {top:?}");
        assert!(texel_at(&gpu, p) < 0, "lower texel at {p:?}");
    }

    // Add four lexicographically earlier dirty columns via free uniform air chunks at z = 1
    // (touching no solid chunk, so they enter `dirty_columns` without a draw).
    let backlog_extent = ChunkExtent::new([-r, -r, 1], [1, -r + 1, 2]);
    world.generate_clip(1, backlog_extent, MipRule::Half, &source, 4);
    let backlog: Vec<ClipCoord> = (-r..=0).map(|x| ClipCoord::new(1, [x, -r, 1])).collect();
    gpu.apply_events(&StreamEvents {
        clip_loaded: backlog.clone(),
        ..StreamEvents::default()
    });
    for at in [c1, c2] {
        svet_render::debug::hold_clip(&mut gpu, at, false);
    }
    let step = std::time::Duration::from_millis(1);
    gpu.set_sync_budget_time(Some(2 * step));
    gpu.set_sync_clock(stepping_clock(step, SyncPoint::Uploaded));
    gpu.sync_now(&world, &device, &queue)
        .expect("budgeted sync fits");

    for (at, p) in [(c1, p1), (c2, p2)] {
        assert!(
            svet_render::debug::clip_mirrored(&gpu, at),
            "{at:?} uploaded"
        );
        assert!(
            texel_at(&gpu, p) >= 70,
            "uploaded column at {p:?} kept old top {}",
            texel_at(&gpu, p)
        );
        let (st, top) = svet_render::debug::sun_term_state(&gpu, 1, p);
        assert_eq!(st, SunTileState::NeverComputed, "sun tile at {p:?}");
        assert!(top.is_some_and(|t| t >= 70), "sun top at {p:?}: {top:?}");
    }
    let st = svet_render::debug::far_stats(&gpu).expect("the far field is set");
    assert_eq!(
        st.pending,
        backlog.len() as u64,
        "non-uploaded dirty columns remain pending: {st:?}"
    );
    // The backlog drains over later syncs, one column per sync under the exhausted budget.
    for _ in 0..backlog.len() {
        gpu.sync_now(&world, &device, &queue)
            .expect("backlog sync fits");
    }
    assert_eq!(
        svet_render::debug::far_stats(&gpu).unwrap().pending,
        0,
        "backlog drained"
    );
}

/// Builds a clip template chunk containing solid multi-material `Brick::Full` bricks (`0..12`),
/// uniform opaque bricks (`12..20`), uniform translucent bricks (`20..25`), mixed opaque+air
/// (`25..32`) and opaque+translucent (`32..36`) `Brick::Full` bricks, and air (`36..512`).
/// Returns `(chunk, legacy_units)`.
fn mixed_clip_template(
    mats: &MaterialTable,
    glass_id: MaterialId,
) -> (svet_world::layout::Chunk, u64) {
    use svet_render::internals::slot_units;
    use svet_world::layout::{Brick, Chunk, index_in_brick};

    let mut legacy_units = 0u64;
    let mut chunk = Chunk::default();
    for slot in 0..512usize {
        let b = match slot {
            0..12 => Brick::from_fn(|l| 1 + (index_in_brick(l) % 4) as MaterialId),
            12..20 => Brick::Uniform(2),
            20..25 => Brick::Uniform(glass_id),
            25..32 => Brick::from_fn(|l| (index_in_brick(l) % 5) as MaterialId),
            32..36 => Brick::from_fn(|l| if l[2] < 4 { 1 } else { glass_id }),
            _ => Brick::Uniform(AIR),
        };
        if let Brick::Full(p) = &b {
            legacy_units += u64::from(BINS[bin_of(slot_units(p, |m| mats.is_translucent(m)))]);
        }
        chunk.set_brick(slot, b);
    }
    (chunk, legacy_units)
}

/// Plan 0151 Phase 3: `upload_clip_record` allocates 0 pool units for uniform bricks and solid
/// multi-material `Brick::Full` bricks (entry sentinel `1`), and exactly 1 unit (`64 B`) in
/// `bin_of(1)` for mixed-opacity bricks regardless of material count. `SyncStats::far_us`
/// measures `sync_far` separately from `alloc_us`, and `debug::far_pending` matches
/// `debug::far_stats().pending` in O(1).
#[test]
fn clip_records_use_1_unit_masks_and_0_unit_solid_sentinels_and_report_far_us() {
    use svet_render::internals::{FULL_BIT, TRANSLUCENT_BIT};
    use svet_world::lod::{ClipChunk, ClipCoord};

    let Some((device, queue)) = device() else {
        return;
    };
    let mut mats = MaterialTable::new();
    for name in ["rock", "ore", "slate", "basalt"] {
        mats.push(Material::named(name));
    }
    let mut glass = Material::named("glass");
    glass.flags = MaterialFlags::TRANSLUCENT;
    let glass_id = mats.push(glass);
    assert_eq!(glass_id, 5);

    let world = World::new(&mats);
    let (template, per_chunk_legacy) = mixed_clip_template(&mats, glass_id);
    let coords: Vec<ClipCoord> = (0..2)
        .flat_map(|x| (0..2).flat_map(move |y| (0..2).map(move |z| ClipCoord::new(1, [x, y, z]))))
        .collect();
    for &at in &coords {
        world.insert_clip(at, Arc::new(ClipChunk::Cells(Box::new(template.clone()))));
    }
    let expected_mixed = (11 * coords.len()) as u64;
    let legacy_units = per_chunk_legacy * coords.len() as u64;

    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            clip_window: 3,
            clip_records: 64,
            clip_quads: 1 << 18,
            ..small(MirrorWindow::Fixed(ChunkExtent::new([0, 0, 0], [1, 1, 1])))
        },
    );
    gpu.set_focus(VoxelCoord([64, 64, 64]));
    gpu.set_far(1, [64.0, f32::MAX, f32::MAX, 1.0e9]);

    let stats = gpu
        .sync_now(&world, &device, &queue)
        .expect("clip sync fits");
    assert_eq!(svet_render::debug::far_pending(&gpu), 0);
    assert_eq!(
        svet_render::debug::far_pending(&gpu),
        svet_render::debug::far_stats(&gpu).unwrap().pending
    );
    assert!(
        stats.far_us > 0,
        "sync_far records nonzero far_us separately from alloc_us: {stats:?}"
    );
    let stage_sum = stats.select_us
        + stats.size_us
        + stats.pack_us
        + stats.light_us
        + stats.copy_us
        + stats.alloc_us
        + stats.far_us;
    assert!(
        stats.span_us.abs_diff(stage_sum) < 8,
        "far_us is part of span_us: span={} sum={} stats={stats:?}",
        stats.span_us,
        stage_sum
    );

    let k1 = bin_of(1);
    assert_eq!(
        gpu.live_units(),
        expected_mixed,
        "only mixed bricks allocate 1 unit"
    );
    assert_eq!(u64::from(gpu.bin_stats()[k1].live), expected_mixed);
    for (k, b) in gpu.bin_stats().iter().enumerate() {
        if k != k1 {
            assert_eq!(
                b.live, 0,
                "bin {k} ({} units) has no clip allocations",
                b.units
            );
        }
    }
    assert!(
        gpu.live_units() * 2 <= legacy_units,
        "expected >= 50% clip-record unit drop: legacy={legacy_units}, new={}",
        gpu.live_units()
    );

    // Inspect the uploaded record of the first clip chunk directly.
    let rb = Readback::new(&device, &queue, &gpu);
    let base = svet_render::debug::clip_table_base(&gpu) as usize;
    let rec_entry = rb.table[base]; // chunk [0, 0, 0] wraps to 0
    assert_ne!(rec_entry, ABSENT);
    let rec_idx = (rec_entry & svet_render::internals::RECORD_MASK) as usize;
    let start = rec_idx * svet_render::internals::RECORD_WORDS;
    let entries = &rb.records[start + svet_render::internals::ENTRY_WORD
        ..start + svet_render::internals::ENTRY_WORD + 512];
    for (s, &e) in entries.iter().enumerate().take(12) {
        assert_eq!(
            e & FULL_BIT,
            0,
            "solid multi-material slot {s} is a 0-unit sentinel"
        );
        assert_eq!(
            e & TRANSLUCENT_BIT,
            0,
            "solid multi-material slot {s} is opaque"
        );
        assert_ne!(e, 0, "solid multi-material slot {s} is non-air");
    }
    for (s, &e) in entries.iter().enumerate().take(20).skip(12) {
        assert_eq!(e, 1, "uniform opaque slot {s} is sentinel 1");
    }
    for s in (20..25usize).chain(36..512usize) {
        assert_eq!(entries[s], 0, "empty/translucent slot {s} is sentinel 0");
    }
    for (s, &e) in entries.iter().enumerate().take(36).skip(25) {
        assert_ne!(e & FULL_BIT, 0, "mixed slot {s} points to a 1-unit mask");
        let u = e & UNIT_MASK;
        assert_eq!(
            svet_render::debug::bin_of_unit(&gpu, u),
            Some(k1),
            "mixed slot {s} lives in bin_of(1)"
        );
    }
}
