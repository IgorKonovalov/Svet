//! Plan 0132 Phase 3: two mirrors on one streamed world, each reading the world's change feed
//! through its own cursor (ADR-0106). One syncs every frame and one every other frame, across
//! a fill and a focus move that loads and evicts; each, once its pulls leave nothing unread
//! and its pending set is empty, holds per chunk of its window what a fresh mirror holds after
//! one unbudgeted sync (the oracle's comparison, `support/oracle.rs`). The first takes the
//! stream's events (its slot images and its evictions at once); the second takes none, so it
//! learns of every load, demotion and eviction from the feed alone.
//!
//! The world streams the noise source of the harness's scenarios with two workers at `r_full`
//! 1 and `r_lod` 2 (no hysteresis) into a following window of side [`SIDE`]. Both mirrors pull
//! at most [`PULL_MAX`] entries a sync and write at most [`SYNC_BYTES`] plus one chunk, so the
//! pulls, the re-key after the move and the entering chunks' lookup each run over several
//! syncs. The workers' timing is not seeded: which chunks have loaded at a frame differs
//! between runs, and the comparison holds for every order.

mod support;

use support::*;
use svet_world::persist::PersistConfig;
use svet_world::stream::Residency;

use std::sync::Arc;
use svet_dst::stream_steps::{NoiseSource, Schedule, focus_voxel, table};
use svet_render::{GpuWorld, GpuWorldConfig, MirrorWindow, SyncStats, bake::ChunkWork};
use svet_world::*;

/// The following window's side in chunks.
const SIDE: i32 = 5;
/// Each mirror's pull limit: under the resident set, so a first read takes several syncs.
const PULL_MAX: usize = 8;
/// Each mirror's byte budget per sync: under one noisy chunk's bricks.
const SYNC_BYTES: u64 = 256 << 10;
/// Frames before the fill, before the focus move, and in all.
const FILL_AT: usize = 12;
const MOVE_AT: usize = 24;
const FRAMES: usize = 48;
/// The focus move, in chunks: past `r_lod` 2, so every chunk of the first ball leaves.
const MOVE: [i32; 3] = [4, 0, 0];
/// Syncs a drain may take before it is a failure.
const DRAIN_SYNCS: usize = 4096;

/// What one mirror's syncs read.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    syncs: u64,
    pulled: u64,
    /// Syncs whose pull left entries unread: the pull limit carried them over.
    carried: u64,
    entering: u64,
    chunks: u64,
}

impl Seen {
    fn note(&mut self, st: &SyncStats) {
        self.syncs += 1;
        self.pulled += st.pulled_changes;
        self.carried += u64::from(st.unread_changes > 0);
        self.entering += st.entering_looked_up;
        self.chunks += st.chunks;
    }
}

fn sync(gpu: &mut GpuWorld, world: &World, seen: &mut Seen, at: &str) -> SyncStats {
    let st = sync_now(gpu, world).unwrap_or_else(|e| panic!("{at}: sync failed: {e}"));
    seen.note(&st);
    st
}

/// Syncs `gpu` until a sync leaves nothing unread and nothing pending.
fn drain(gpu: &mut GpuWorld, world: &World, seen: &mut Seen) {
    for _ in 0..DRAIN_SYNCS {
        let st = sync(gpu, world, seen, "the drain");
        if st.unread_changes == 0 && st.pending_chunks == 0 {
            assert_eq!(
                svet_render::debug::feed_backlog(gpu, world),
                (0, 0, 0),
                "nothing left to read"
            );
            return;
        }
    }
    panic!(
        "{} chunks pending, {:?} left to read after {DRAIN_SYNCS} drain syncs",
        gpu.pending_chunks(),
        svet_render::debug::feed_backlog(gpu, world)
    );
}

#[test]
fn two_mirrors_on_one_world_each_drain_to_a_fresh_upload() {
    let Some((device, queue)) = device() else {
        return;
    };
    let table = table();
    let (mut writer, mut res) = World::new(&table).into_writer();
    let world = Arc::clone(writer.world());
    let mut streamer = Streamer::new(
        Arc::new(NoiseSource(Schedule::generate(7, 1).world)),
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
    let cfg = GpuWorldConfig {
        sync_budget_bytes: SYNC_BYTES,
        pull_max: PULL_MAX,
        ..small(MirrorWindow::Follow { side: SIDE })
    };
    let mut views = [
        GpuWorld::with_config(&device, &queue, cfg),
        GpuWorld::with_config(&device, &queue, cfg),
    ];
    let mut seen = [Seen::default(); 2];
    let mut focus = ChunkCoord([0; 3]);
    let (mut loaded_after_move, mut evicted) = (0, 0);
    let mut touched = Vec::new();
    for frame in 0..FRAMES {
        if frame == MOVE_AT {
            focus = ChunkCoord([0, 1, 2].map(|k| focus.0[k] + MOVE[k]));
        }
        streamer.update(&[focus_voxel(focus)]);
        // The fill waits for its chunks: the frame before it settles the streamer.
        let ev = if frame + 1 == FILL_AT {
            streamer.wait_idle(&mut res)
        } else {
            streamer.poll(&mut res)
        };
        assert!(ev.errors.is_empty(), "frame {frame}: {:?}", ev.errors);
        evicted += ev.evicted.len();
        if frame >= MOVE_AT {
            loaded_after_move += ev.loaded.len();
        }
        if frame == FILL_AT {
            let op = EditOp::sphere(center_of_voxel([64, 32, 32]), 20 * FIXED_ONE, Mode::Fill(1));
            touched = writer
                .apply(&op)
                .expect("the fill's chunks are resident")
                .touched;
        }
        for (k, gpu) in views.iter_mut().enumerate() {
            if k == 0 {
                gpu.apply_events(&ev);
            }
            gpu.set_focus(focus_voxel(focus));
            if k == 0 || frame % 2 == 0 {
                sync(gpu, &world, &mut seen[k], &format!("frame {frame}"));
            }
        }
    }
    let ev = streamer.wait_idle(&mut res);
    assert!(ev.errors.is_empty(), "the settle: {:?}", ev.errors);
    evicted += ev.evicted.len();
    loaded_after_move += ev.loaded.len();
    views[0].apply_events(&ev);
    for (k, gpu) in views.iter_mut().enumerate() {
        drain(gpu, &world, &mut seen[k]);
    }

    let mut oracle =
        GpuWorld::with_config(&device, &queue, small(MirrorWindow::Follow { side: SIDE }));
    oracle.set_focus(focus_voxel(focus));
    let st = sync_now(&mut oracle, &world).expect("the oracle's sync");
    assert_eq!((st.pending_chunks, st.unread_changes), (0, 0));
    for (k, gpu) in views.iter().enumerate() {
        let n = compare_mirrors(&device, &queue, gpu, &oracle)
            .unwrap_or_else(|e| panic!("view {k} (synced every {} frame): {e}", k + 1));
        println!("view {k}: {:?}, compared {n:?}", seen[k]);
        assert!(
            n.full > 0 && n.lod > 0,
            "view {k}: full and LOD-only chunks compared: {n:?}"
        );
        assert!(seen[k].carried > 0, "view {k}: no pull was carried over");
        // ADR-0143: `SIDE = 5` completely encloses `r_lod = 2, h = 0` streamed residency, so
        // `FeedReader::outside_resident` is an O(1) no-op and all streamed arrivals enter via
        // the change feed / events.
        assert_eq!(
            seen[k].entering, 0,
            "view {k}: enclosing window skips O(W^3) entering lookups"
        );
    }
    assert!(seen[1].syncs < seen[0].syncs, "{seen:?}");
    assert!(!touched.is_empty(), "the fill changed no chunk");
    assert!(evicted > 0, "the move evicted nothing");
    assert!(loaded_after_move > 0, "the move loaded nothing");
    println!("touched {touched:?}, evicted {evicted}, loaded after the move {loaded_after_move}");
}

/// Companion narrow-window case (ADR-0143): when the mirror window (`SIDE = 3`) is narrower
/// than the streamed residency ball (`r_lod = 2, h = 0`, diameter `5`), moving the focus into
/// already-resident chunks outside the old window triggers `FeedReader::outside_resident`
/// (`entering > 0`) and still drains byte-identically to a fresh oracle mirror.
#[test]
fn narrow_window_move_looks_up_entering_resident_chunks() {
    let Some((device, queue)) = device() else {
        return;
    };
    const NARROW_SIDE: i32 = 3;
    let table = table();
    let (writer, mut res) = World::new(&table).into_writer();
    let world = Arc::clone(writer.world());
    let mut streamer = Streamer::new(
        Arc::new(NoiseSource(Schedule::generate(7, 1).world)),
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
    let focus0 = ChunkCoord([0; 3]);
    streamer.update(&[focus_voxel(focus0)]);
    let ev0 = streamer.wait_idle(&mut res);
    assert!(ev0.errors.is_empty());

    let cfg = GpuWorldConfig {
        sync_budget_bytes: SYNC_BYTES,
        pull_max: PULL_MAX,
        ..small(MirrorWindow::Follow { side: NARROW_SIDE })
    };
    let mut views = [
        GpuWorld::with_config(&device, &queue, cfg),
        GpuWorld::with_config(&device, &queue, cfg),
    ];
    let mut seen = [Seen::default(); 2];
    views[0].apply_events(&ev0);
    for (k, gpu) in views.iter_mut().enumerate() {
        gpu.set_focus(focus_voxel(focus0));
        drain(gpu, &world, &mut seen[k]);
    }

    // Shift focus by +1 in x inside the already-settled `r_lod = 2` ball so chunks at x = +2
    // were resident before the move and outside the old `SIDE = 3` (`-1..=1`) window.
    let focus1 = ChunkCoord([1, 0, 0]);
    for (k, gpu) in views.iter_mut().enumerate() {
        seen[k].entering = 0;
        gpu.set_focus(focus_voxel(focus1));
        drain(gpu, &world, &mut seen[k]);
    }

    let mut oracle = GpuWorld::with_config(
        &device,
        &queue,
        small(MirrorWindow::Follow { side: NARROW_SIDE }),
    );
    oracle.set_focus(focus_voxel(focus1));
    let st = sync_now(&mut oracle, &world).expect("narrow oracle sync");
    assert_eq!((st.pending_chunks, st.unread_changes), (0, 0));
    for (k, gpu) in views.iter().enumerate() {
        let n = compare_mirrors(&device, &queue, gpu, &oracle)
            .unwrap_or_else(|e| panic!("narrow view {k}: {e}"));
        assert!(n.full > 0 && n.lod > 0, "narrow view {k}: {n:?}");
        assert!(
            seen[k].entering > 0,
            "narrow view {k}: entering resident chunks must be discovered via outside_resident"
        );
    }
}
