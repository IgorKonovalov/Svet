//! The mirror oracle (ADR-0073): a mirror synced incrementally over a seeded schedule of
//! edits, focus moves, streamer polls and budgeted syncs holds, once drained, what a fresh
//! mirror of the same world holds after one unbudgeted sync. Compared per chunk of the
//! window: the table entry's presence, `LOD_BIT` and `EMPTY_BIT`, and per brick its record
//! bit, its entry and its slot's words, not the record index or slot addresses, which differ
//! by allocation history; then the column map's tiles. The baked light store is not compared.
//!
//! The schedule ([`svet_dst::stream_steps`]) streams the noise world of the harness's
//! scenarios with two workers at `r_full` 1 and `r_lod` 2 (no hysteresis) into a following
//! window of side 3, so the window holds full chunks and LOD-only ones; the workers pack
//! slot images (`Packing::Workers`, `ChunkWork`'s default), which an edit since drops. Each sync writes at most
//! [`SYNC_BYTES`] plus one chunk, and stops at [`SYNC_TIME`] on a clock that advances
//! [`CLOCK_STEP`] per chunk uploaded. The workers' timing is not seeded: which chunks have
//! loaded at a step differs between runs, and the oracle holds for every order.

mod support;

use support::*;
use svet_world::layout::Brick;
use svet_world::persist::PersistConfig;
use svet_world::stream::Residency;

use std::sync::Arc;
use std::time::Duration;
use svet_dst::stream_steps::{NoiseSource, Schedule, StreamStep, focus_voxel, table};
use svet_render::{
    GpuWorld, GpuWorldConfig, MirrorWindow,
    bake::ChunkWork,
    internals::{COLUMN_CELLS, SyncPoint},
    wgpu,
};
use svet_world::*;

/// The following window's side in chunks.
const SIDE: i32 = 3;
/// The schedule mirror's byte budget per sync: under one noisy chunk's bricks, so a sync
/// often leaves chunks pending.
const SYNC_BYTES: u64 = 256 << 10;
/// The schedule mirror's time budget per sync, on the fixed-step clock.
const SYNC_TIME: Duration = Duration::from_millis(3);
/// What the fixed-step clock advances per chunk uploaded.
const CLOCK_STEP: Duration = Duration::from_millis(1);
/// Syncs the drain may take before it is a failure.
const DRAIN_SYNCS: usize = 4096;

/// What one run did, for the readings log.
#[derive(Clone, Copy, Debug, Default)]
struct Reading {
    syncs: u64,
    /// Syncs that left a chunk pending: the budget carried work over.
    carried: u64,
    time_deferred: u64,
    chunks_written: u64,
    images_used: u64,
    images_edited: u64,
    edits_applied: u64,
    edits_refused: u64,
    /// Chunks of the window mirrored full and LOD-only, compared.
    full: u64,
    lod: u64,
    tiles: u64,
}

/// A brick written into a chunk through the store's write lock without `mark_dirty`: the
/// mirror's dirty-chunk set never learns of it.
#[derive(Clone, Copy, Debug)]
struct Plant {
    slot: usize,
}

/// Runs seed `seed`'s schedule of `steps` steps, drains it, plants `plant` in the focus
/// chunk, and compares the mirror with a fresh one; `Err` names the first difference.
fn run(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    seed: u64,
    steps: usize,
    plant: Option<Plant>,
) -> Result<Reading, String> {
    let schedule = Schedule::generate(seed, steps);
    let table = table();
    let world = World::new(&table);
    let mut streamer = Streamer::new(
        Arc::new(NoiseSource(schedule.world)),
        StreamConfig {
            residency: Residency {
                r_full: 1,
                r_lod: 2,
                hysteresis: 0,
                clip: None,
            },
            workers: 2,
            persist: PersistConfig::default(),
        },
    );
    streamer.set_prep(Some(Arc::new(ChunkWork::new(&table))));
    let mut gpu = GpuWorld::with_config(
        device,
        queue,
        GpuWorldConfig {
            sync_budget_bytes: SYNC_BYTES,
            sync_budget_time: Some(SYNC_TIME),
            ..small(MirrorWindow::Follow { side: SIDE })
        },
    );
    gpu.set_sync_clock(stepping_clock(CLOCK_STEP, SyncPoint::Uploaded));

    let mut r = Reading::default();
    let mut focus = ChunkCoord([0; 3]);
    streamer.update(&[focus_voxel(focus)]);
    gpu.set_focus(focus_voxel(focus));
    let sync = |gpu: &mut GpuWorld, r: &mut Reading, at: &str| {
        let st = gpu
            .sync_now(&world, device, queue)
            .map_err(|e| format!("seed {seed} {at}: sync failed: {e}"))?;
        r.syncs += 1;
        r.carried += u64::from(st.pending_chunks > 0);
        r.time_deferred += st.time_deferred_chunks;
        r.chunks_written += st.chunks;
        r.images_used += st.images_used;
        r.images_edited += st.images_edited;
        Ok::<_, String>(st)
    };
    let take = |gpu: &mut GpuWorld, ev: &StreamEvents, at: &str| {
        if !ev.errors.is_empty() {
            return Err(format!("seed {seed} {at}: stream errors {:?}", ev.errors));
        }
        gpu.apply_events(ev);
        Ok(())
    };
    for (i, step) in schedule.steps.iter().enumerate() {
        let at = format!("step {i} ({step})");
        match *step {
            StreamStep::Edit { .. } => {
                let op = step.edit_op(&world).expect("an edit step");
                match world.apply(&op) {
                    Ok(_) => r.edits_applied += 1,
                    Err(_) => r.edits_refused += 1,
                }
            }
            StreamStep::Focus(d) => {
                focus = ChunkCoord([0, 1, 2].map(|k| focus.0[k] + d[k]));
                streamer.update(&[focus_voxel(focus)]);
                gpu.set_focus(focus_voxel(focus));
            }
            StreamStep::Poll => take(&mut gpu, &streamer.poll(&world), &at)?,
            StreamStep::Settle => take(&mut gpu, &streamer.wait_idle(&world), &at)?,
            StreamStep::Sync => {
                sync(&mut gpu, &mut r, &at)?;
            }
        }
    }
    take(&mut gpu, &streamer.wait_idle(&world), "the drain")?;
    let mut drained = false;
    for _ in 0..DRAIN_SYNCS {
        if sync(&mut gpu, &mut r, "the drain")?.pending_chunks == 0 {
            drained = true;
            break;
        }
    }
    if !drained {
        return Err(format!(
            "seed {seed}: {} chunks pending after {DRAIN_SYNCS} drain syncs",
            gpu.pending_chunks()
        ));
    }

    if let Some(p) = plant {
        let store = world.store().write_lock();
        let chunk = store.get(focus).expect("the focus chunk is full");
        let mut chunk = chunk.write().expect("chunk lock");
        let m = if *chunk.brick(p.slot) == Brick::Uniform(3) {
            1
        } else {
            3
        };
        chunk.set_brick(p.slot, Brick::Uniform(m));
    }

    let mut oracle =
        GpuWorld::with_config(device, queue, small(MirrorWindow::Follow { side: SIDE }));
    oracle.set_focus(focus_voxel(focus));
    let st = oracle
        .sync_now(&world, device, queue)
        .map_err(|e| format!("seed {seed}: the oracle's sync failed: {e}"))?;
    assert_eq!(st.pending_chunks, 0, "an unbudgeted sync leaves nothing");
    compare(device, queue, &gpu, &oracle, &mut r).map_err(|e| format!("seed {seed}: {e}"))?;
    Ok(r)
}

/// The first difference between the schedule's mirror `a` and the fresh one `b`, chunk by
/// chunk of the window in coordinate order, then the column map's tiles.
fn compare(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    a: &GpuWorld,
    b: &GpuWorld,
    r: &mut Reading,
) -> Result<(), String> {
    let w = a.window();
    if w != b.window() {
        return Err(format!("windows {w:?} and {:?}", b.window()));
    }
    let (ra, rb) = (
        Readback::new(device, queue, a),
        Readback::new(device, queue, b),
    );
    for z in w.min.0[2]..w.max.0[2] {
        for y in w.min.0[1]..w.max.0[1] {
            for x in w.min.0[0]..w.max.0[0] {
                let c = ChunkCoord([x, y, z]);
                compare_chunk(c, ra.logical(a, c), rb.logical(b, c), r)?;
            }
        }
    }
    let (ta, tb) = (
        svet_render::debug::read_r32i(device, queue, a.column_map()),
        svet_render::debug::read_r32i(device, queue, b.column_map()),
    );
    let tiles = svet_render::debug::column_tiles(a);
    let width = (tiles[0] * COLUMN_CELLS) as usize;
    if let Some(i) = (0..ta.len().max(tb.len())).find(|&i| ta.get(i) != tb.get(i)) {
        let (tx, ty) = ((i % width) as i32, (i / width) as i32);
        let slot = [tx / COLUMN_CELLS, ty / COLUMN_CELLS];
        let column = [0, 1].map(|k| {
            (w.min.0[k]..w.max.0[k])
                .find(|c| c.rem_euclid(tiles[k]) == slot[k])
                .expect("every tile slot names a window column")
        });
        return Err(format!(
            "column ({}, {}) cell ({}, {}): the column map holds {:?}, a fresh upload {:?}",
            column[0],
            column[1],
            tx % COLUMN_CELLS,
            ty % COLUMN_CELLS,
            ta.get(i),
            tb.get(i)
        ));
    }
    r.tiles = (tiles[0] * tiles[1]) as u64;
    Ok(())
}

fn compare_chunk(
    c: ChunkCoord,
    a: Option<LogicalChunk>,
    b: Option<LogicalChunk>,
    r: &mut Reading,
) -> Result<(), String> {
    let (a, b) = match (a, b) {
        (None, None) => return Ok(()),
        (Some(a), Some(b)) => (a, b),
        (a, b) => {
            return Err(format!(
                "chunk {c:?}: mirrored {} in the schedule's mirror, {} in a fresh upload",
                a.is_some(),
                b.is_some()
            ));
        }
    };
    if a.lod != b.lod {
        return Err(format!(
            "chunk {c:?}: LOD {} in the schedule's mirror, {} in a fresh upload",
            a.lod, b.lod
        ));
    }
    for (i, (x, y)) in a.bricks.iter().zip(&b.bricks).enumerate() {
        if x == y {
            continue;
        }
        let word = (0..x.words.len().max(y.words.len()))
            .find(|&k| x.words.get(k) != y.words.get(k))
            .unwrap_or(0);
        return Err(format!(
            "chunk {c:?} brick {i}: bit {} / {}, word {word} {:#x?} / {:#x?} \
             (the schedule's mirror / a fresh upload)",
            x.bit,
            y.bit,
            x.words.get(word),
            y.words.get(word)
        ));
    }
    if a.empty != b.empty {
        return Err(format!(
            "chunk {c:?}: EMPTY_BIT {} in the schedule's mirror, {} in a fresh upload",
            a.empty, b.empty
        ));
    }
    if a.lod {
        r.lod += 1;
    } else {
        r.full += 1;
    }
    Ok(())
}

/// Runs seed `seed` at 64 steps and asserts the oracle holds, and that the run reached what
/// the oracle defends: an edit applied, syncs that carried chunks over, records from the
/// workers' images, full and LOD-only chunks in the window, the whole column map.
fn gate_seed(seed: u64) {
    let Some((device, queue)) = device() else {
        return;
    };
    let r = run(&device, &queue, seed, 64, None).unwrap_or_else(|e| panic!("{e}"));
    println!("seed {seed}: {r:?}");
    assert!(r.edits_applied > 0, "{r:?}");
    assert!(r.carried > 0, "{r:?}");
    assert!(r.images_used > 0, "{r:?}");
    assert_eq!(r.full, 7, "the full ball of r_full 1: {r:?}");
    assert_eq!(r.lod, 20, "the rest of the side-3 window: {r:?}");
    assert_eq!(r.tiles, 9, "{r:?}");
}

/// Plan 0089 Phase 6, seed 0 of 64 steps.
#[test]
fn the_mirror_after_a_schedule_is_a_fresh_upload_seed_0() {
    gate_seed(0);
}

/// Plan 0089 Phase 6, seed 1 of 64 steps.
#[test]
fn the_mirror_after_a_schedule_is_a_fresh_upload_seed_1() {
    gate_seed(1);
}

/// Plan 0089 Phase 6, seed 2 of 64 steps.
#[test]
fn the_mirror_after_a_schedule_is_a_fresh_upload_seed_2() {
    gate_seed(2);
}

/// Plan 0089 Phase 6: a brick written into the focus chunk through the store's write lock
/// without `mark_dirty` after the drain fails the oracle, naming that chunk and that brick.
#[test]
fn a_brick_written_without_mark_dirty_fails_naming_it() {
    let Some((device, queue)) = device() else {
        return;
    };
    let seed = 0;
    let slot = 300;
    let focus = Schedule::generate(seed, 64).focus_after(63);
    let e = run(&device, &queue, seed, 64, Some(Plant { slot }))
        .expect_err("the planted brick is not mirrored");
    let want = format!("chunk {focus:?} brick {slot}:");
    assert!(e.contains(&want), "{e}");
}

/// Plan 0089 Phase 6: 30 seeds of 256 steps.
#[test]
#[ignore = "soak"]
fn thirty_schedules_of_256_steps_mirror_as_fresh_uploads() {
    let Some((device, queue)) = device() else {
        return;
    };
    for seed in 100..130 {
        let r = run(&device, &queue, seed, 256, None).unwrap_or_else(|e| panic!("{e}"));
        println!("seed {seed}: {r:?}");
    }
}
