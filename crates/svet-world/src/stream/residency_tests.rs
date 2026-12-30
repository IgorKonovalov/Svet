//! Unit tests for Plan 0151 Phase 1: `commit_residency` lock scoping and delta-fed full
//! residency tracking with zero `Arc<HashSet>` CoW clones.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::coords::{ChunkCoord, VoxelCoord};
use crate::material::{AIR, Material, MaterialTable};
use crate::prefab::{Prefab, Rot};
use crate::source::FnSource;

fn test_table() -> MaterialTable {
    let mut t = MaterialTable::new();
    t.push(Material::named("rock"));
    t
}

fn terrain_source() -> Arc<FnSource<impl Fn([i32; 3]) -> crate::material::MaterialId>> {
    Arc::new(FnSource(|[_, _, z]: [i32; 3]| if z < 4 { 1 } else { AIR }))
}

fn apply_delta(set: &mut HashSet<ChunkCoord>, delta: FullResidencyDelta) {
    match delta {
        FullResidencyDelta::Empty => {}
        FullResidencyDelta::Delta {
            loaded_full,
            left_full,
        } => {
            for c in loaded_full {
                set.insert(c);
            }
            for c in left_full {
                set.remove(&c);
            }
        }
        FullResidencyDelta::Whole(coords) => {
            set.clear();
            set.extend(coords);
        }
    }
}

/// `commit_residency` holds `world.store.write_lock()` only for store `HashMap` insert/remove/take
/// and pending-stamp application; every `set_resident` / `unset_resident` call runs with
/// `world.store.chunks` unlocked, and `LodOnly`-only evictions never take the store write lock.
#[test]
fn commit_residency_updates_plan_outside_store_write_lock() {
    let table = test_table();
    let (mut writer, mut res) = World::new(&table).into_writer();
    let world = Arc::clone(writer.world());

    // Queue a pending stamp on chunk [0, 0, 0] before streaming makes it resident.
    let stamp = Prefab::from_fn([4, 4, 4], |_| Some(1));
    let _stamp_res = writer
        .stamp(&stamp, VoxelCoord([10, 10, 10]), Rot::default())
        .expect("stamp queues pending placement");
    assert_eq!(world.store().pending_placements(), 1);

    let cfg = StreamConfig {
        residency: Residency {
            r_full: 1,
            r_lod: 2,
            hysteresis: 0,
            clip: None,
        },
        workers: 2,
        persist: Default::default(),
    };
    let mut streamer = Streamer::new(terrain_source(), cfg);
    let mutates = Arc::new(AtomicUsize::new(0));
    let blits = Arc::new(AtomicUsize::new(0));
    {
        let w = Arc::clone(&world);
        let m = Arc::clone(&mutates);
        streamer.plan.on_residency_mutate = Some(Arc::new(move || {
            assert!(
                w.store.chunks.try_read().is_ok(),
                "world.store.write_lock() must not be held during set_resident/unset_resident"
            );
            m.fetch_add(1, Ordering::Relaxed);
        }));
    }
    {
        let w = Arc::clone(&world);
        let b = Arc::clone(&blits);
        streamer.plan.on_pending_blit = Some(Arc::new(move || {
            assert!(
                w.store.chunks.try_read().is_ok(),
                "world.store.write_lock() must not be held during pending placement blitting"
            );
            b.fetch_add(1, Ordering::Relaxed);
        }));
    }

    let initial_ptr = Arc::as_ptr(&streamer.plan.full) as usize;
    assert_eq!(streamer.full_chunks_strong_count(), 1);

    // Load full + LOD chunks and apply pending stamp before write_lock.
    streamer.update(&[VoxelCoord([0, 0, 0])]);
    let _ = streamer.wait_idle(&mut res);
    assert_eq!(world.store().placement_writes(), 1);
    assert_eq!(
        blits.load(Ordering::Relaxed),
        1,
        "pending placement must blit before world.store.write_lock()"
    );
    assert_eq!(world.material_at(VoxelCoord([10, 10, 10])), Some(1));
    assert_eq!(world.store().len(), streamer.stats().resident_full);
    assert_eq!(streamer.full_chunks_strong_count(), 1);
    assert_eq!(
        Arc::as_ptr(&streamer.plan.full) as usize,
        initial_ptr,
        "no HashSet CoW clone while strong_count == 1"
    );

    // Move focus to trigger full demotions, full evictions and LOD evictions.
    streamer.update(&[VoxelCoord([128, 0, 0])]);
    let _ = streamer.wait_idle(&mut res);
    assert_eq!(world.store().len(), streamer.stats().resident_full);
    assert_eq!(streamer.full_chunks_strong_count(), 1);
    assert_eq!(Arc::as_ptr(&streamer.plan.full) as usize, initial_ptr);

    // Directly test a LodOnly-only eviction while holding a read lock on `world.store.chunks`:
    // `commit_residency` must skip `world.store.write_lock()` completely.
    let lod_coord = ChunkCoord([99, 99, 99]);
    let mips = Arc::new(ChunkMips::build(&Chunk::uniform(AIR)));
    world.insert_lod(lod_coord, mips);
    streamer.plan.set_resident(lod_coord, Tier::LodOnly);
    streamer.plan.recheck_later(vec![lod_coord]);
    {
        let _store_read = world.store.chunks.read().expect("read lock");
        let commit::ResidencyCommitted {
            evict: evicted,
            demoting,
            placed,
            ..
        } = streamer.commit_residency(&world, Vec::new(), Vec::new(), Vec::new(), Vec::new());
        assert!(
            evicted
                .iter()
                .any(|&(c, t)| c == lod_coord && t == Tier::LodOnly)
        );
        assert!(demoting.is_empty());
        assert!(placed.is_empty());
    }
    assert_eq!(streamer.tier(lod_coord), None);
    assert!(mutates.load(Ordering::Relaxed) > 0);
}

/// `full_residency_delta` reproduces the exact `Tier::Full` set across loads, promotions,
/// demotions and evictions without bumping `Arc::strong_count` or cloning `plan.full`.
#[test]
fn full_residency_delta_tracks_loads_demotions_evictions_and_zero_cow() {
    let table = test_table();
    let (_writer, mut res) = World::new(&table).into_writer();
    let cfg = StreamConfig {
        residency: Residency {
            r_full: 1,
            r_lod: 2,
            hysteresis: 0,
            clip: None,
        },
        workers: 2,
        persist: Default::default(),
    };
    let mut streamer = Streamer::new(terrain_source(), cfg);
    let initial_ptr = Arc::as_ptr(&streamer.plan.full) as usize;
    let mut cursor = FullResidencyCursor::default();
    let mut mirror = HashSet::new();

    for focus in [
        VoxelCoord([0, 0, 0]),
        VoxelCoord([64, 0, 0]),
        VoxelCoord([128, 0, 0]),
        VoxelCoord([64, 0, 0]),
        VoxelCoord([512, 0, 0]),
    ] {
        streamer.update(&[focus]);
        let _ = streamer.wait_idle(&mut res);
        let delta = streamer.full_residency_delta(&mut cursor);
        apply_delta(&mut mirror, delta);
        assert_eq!(streamer.full_chunks_strong_count(), 1);
        assert_eq!(
            Arc::as_ptr(&streamer.plan.full) as usize,
            initial_ptr,
            "full_residency_delta must never trigger an Arc CoW clone"
        );
        assert_eq!(
            mirror, *streamer.plan.full,
            "delta-tracked full set must match plan.full at {focus:?}"
        );
        // Pulling again with no intervening changes yields `Empty`.
        assert_eq!(
            streamer.full_residency_delta(&mut cursor),
            FullResidencyDelta::Empty
        );
    }

    // A fresh cursor attaching to an already-populated streamer gets `Whole` matching `plan.full`.
    let mut late_cursor = FullResidencyCursor::default();
    let whole = streamer.full_residency_delta(&mut late_cursor);
    assert!(matches!(whole, FullResidencyDelta::Whole(_)));
    let mut late_set = HashSet::new();
    apply_delta(&mut late_set, whole);
    assert_eq!(late_set, *streamer.plan.full);
    assert_eq!(streamer.full_chunks_strong_count(), 1);
    assert_eq!(Arc::as_ptr(&streamer.plan.full) as usize, initial_ptr);
}
