//! The change feed (ADR-0106): two cursors read the same edits at their own pace, an edit's
//! brick union equals the bricks whose voxels changed, residency changes coalesce to one entry
//! per chunk, an overwritten ring span reads whole, a late cursor reaches the head in bounded
//! pulls, and the `Gone` cap bounds the unread entries and reports what it trimmed.

use crate::support;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use svet_world::layout::{
    BRICK_VOXELS, Bricks, CHUNK_BRICKS, ChangeCursor, Changes, Chunk, ChunkState, FeedCaps,
};
use svet_world::persist::PersistConfig;
use svet_world::stream::Residency;

use support::*;
use svet_world::*;

/// The pull limit of these tests unless one says otherwise: the mirror's default (ADR-0106).
const MAX: usize = 2048;

/// Every pull from `cursor` until the feed reports no `more`, concatenated.
fn drain(world: &World, cursor: &mut ChangeCursor) -> Changes {
    let mut all = Changes::default();
    loop {
        let c = world.changes(cursor, MAX);
        assert!(c.entries.len() <= MAX);
        all.entries.extend(c.entries);
        all.removals_lost |= c.removals_lost;
        if !c.more {
            return all;
        }
    }
}

/// Every resident chunk of `world`, copied.
fn snapshot(world: &World) -> BTreeMap<ChunkCoord, Chunk> {
    world
        .store()
        .coords()
        .into_iter()
        .map(|c| (c, world.store().get(c).unwrap().read().unwrap().clone()))
        .collect()
}

/// The slots whose voxels differ between `a` and `b`, as a brick mask.
fn differing(a: &Chunk, b: &Chunk) -> [u64; 8] {
    let mut m = [0u64; 8];
    for s in 0..CHUNK_BRICKS {
        if (0..BRICK_VOXELS).any(|i| a.brick(s).get(i) != b.brick(s).get(i)) {
            m[s / 64] |= 1 << (s % 64);
        }
    }
    m
}

/// Per chunk whose voxels differ between `before` and `world`, the differing bricks.
fn diff(before: &BTreeMap<ChunkCoord, Chunk>, world: &World) -> BTreeMap<ChunkCoord, [u64; 8]> {
    snapshot(world)
        .into_iter()
        .filter_map(|(c, after)| {
            let m = differing(&before[&c], &after);
            (m != [0; 8]).then_some((c, m))
        })
        .collect()
}

/// A pull's entries as chunk to brick union; every one must be a `Full` union.
fn unions(c: &Changes) -> BTreeMap<ChunkCoord, [u64; 8]> {
    let mut out = BTreeMap::new();
    for e in &c.entries {
        assert_eq!(e.state, ChunkState::Full, "{e:?}");
        let Bricks::Union(m) = e.bricks else {
            panic!("{e:?} reads whole");
        };
        assert!(out.insert(e.chunk, m).is_none(), "{:?} twice", e.chunk);
    }
    out
}

fn carve(writer: &mut WorldWriter, at: [i32; 3], r: i64) -> EditResult {
    writer
        .apply(&EditOp::sphere(
            center_of_voxel(at),
            r * FIXED_ONE,
            Mode::Carve,
        ))
        .unwrap()
}

fn touched(r: &EditResult) -> BTreeSet<ChunkCoord> {
    r.touched.iter().copied().collect()
}

#[test]
fn two_cursors_read_the_carves_each_at_its_own_pace() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let (mut a, mut b) = (ChangeCursor::new(), ChangeCursor::new());
    assert_eq!(drain(&world, &mut a).entries.len(), 64);
    assert_eq!(drain(&world, &mut b).entries.len(), 64);
    let before = snapshot(&world);

    let first = carve(&mut writer, [0, 0, 0], 10);
    assert_eq!(first.touched.len(), 8);
    let a1 = unions(&drain(&world, &mut a));
    let after1 = snapshot(&world);
    assert_eq!(a1.keys().copied().collect::<BTreeSet<_>>(), touched(&first));
    assert_eq!(a1, diff(&before, &world));

    let second = carve(&mut writer, [70, 20, -30], 6);
    let a2 = unions(&drain(&world, &mut a));
    assert_eq!(
        a2.keys().copied().collect::<BTreeSet<_>>(),
        touched(&second)
    );
    assert_eq!(a2, diff(&after1, &world));

    // `b` pulls once, after both: each chunk once, the union of both carves' bricks.
    let b1 = unions(&drain(&world, &mut b));
    let both: BTreeSet<_> = touched(&first).union(&touched(&second)).copied().collect();
    assert_eq!(b1.keys().copied().collect::<BTreeSet<_>>(), both);
    assert_eq!(b1, diff(&before, &world));
}

#[test]
fn ten_edits_of_one_chunk_between_pulls_are_one_entry() {
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut cur = ChangeCursor::new();
    drain(&world, &mut cur);
    let before = snapshot(&world);
    for i in 0..10 {
        let r = carve(&mut writer, [8 + 4 * i, 30, 30], 1);
        assert_eq!(r.touched, vec![ChunkCoord([0, 0, 0])]);
    }
    let pulled = unions(&drain(&world, &mut cur));
    assert_eq!(pulled.len(), 1);
    assert_eq!(pulled, diff(&before, &world));
}

#[test]
fn an_overwritten_ring_span_reads_whole_and_the_rest_as_unions() {
    let (mut writer, _residency) = solid3_world()
        .with_feed_caps(FeedCaps {
            ring: 4,
            ..FeedCaps::DEFAULT
        })
        .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut cur = ChangeCursor::new();
    drain(&world, &mut cur);
    let before = snapshot(&world);
    let chunks: Vec<ChunkCoord> = (0..6).map(|i| ChunkCoord([i % 2, i / 2 - 1, 0])).collect();
    for c in &chunks {
        let at = c.min_voxel().0.map(|v| v + 32);
        assert_eq!(carve(&mut writer, at, 5).touched, vec![*c]);
    }
    assert_eq!(world.feed_stats().ring, 4);
    let pulled = drain(&world, &mut cur);
    let want = diff(&before, &world);
    assert_eq!(pulled.entries.len(), 6);
    for (i, e) in pulled.entries.iter().enumerate() {
        assert_eq!(e.chunk, chunks[i], "generation order");
        assert_eq!(e.state, ChunkState::Full);
        if i < 2 {
            assert_eq!(
                e.bricks,
                Bricks::WholeChunk,
                "{:?}: the ring overwrote it",
                e.chunk
            );
        } else {
            assert_eq!(e.bricks, Bricks::Union(want[&e.chunk]), "{:?}", e.chunk);
        }
    }
}

#[test]
fn a_new_cursor_reaches_the_head_of_5000_chunks_in_three_pulls() {
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [50, 10, 10]),
        &UniformSource(AIR),
        &test_table(),
    );
    let mut cur = ChangeCursor::new();
    let mut seen = BTreeSet::new();
    let mut sizes = Vec::new();
    loop {
        let c = world.changes(&mut cur, MAX);
        assert!(c.entries.len() <= MAX);
        assert!(!c.removals_lost);
        sizes.push((c.entries.len(), c.more));
        for e in &c.entries {
            assert_eq!((e.state, e.bricks), (ChunkState::Full, Bricks::WholeChunk));
            assert!(seen.insert(e.chunk));
        }
        if !c.more {
            break;
        }
    }
    assert_eq!(sizes, vec![(2048, true), (2048, true), (904, false)]);
    assert_eq!(seen.len(), 5000);
    assert_eq!(world.unread(&cur), 0);
    assert!(world.changes(&mut cur, MAX).entries.is_empty());
}

fn streamer(r_full: i32, r_lod: i32) -> Streamer {
    Streamer::new(
        Arc::new(UniformSource(3)),
        StreamConfig {
            residency: Residency {
                r_full,
                r_lod,
                hysteresis: 1,
                clip: None,
            },
            workers: 2,
            persist: PersistConfig::default(),
        },
    )
}

/// A chunk voxel `x` chunks along +x from the origin.
fn far(x: i32) -> VoxelCoord {
    VoxelCoord([x * CHUNK_EDGE, 0, 0])
}

#[test]
fn a_chunk_loaded_and_evicted_between_pulls_is_one_gone_entry() {
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = streamer(2, 2);
    let mut cur = ChangeCursor::new();
    s.update(&[far(0)]);
    s.wait_idle(&mut res);
    let home: BTreeSet<_> = drain(&world, &mut cur)
        .entries
        .iter()
        .map(|e| e.chunk)
        .collect();
    assert_eq!(home, ball([0, 0, 0], 4).into_iter().collect());

    // Out to 100 chunks and on to 200 before the next pull.
    s.update(&[far(100)]);
    s.wait_idle(&mut res);
    let passed: BTreeSet<_> = world.store().coords().into_iter().collect();
    assert_eq!(passed, ball([100, 0, 0], 4).into_iter().collect());
    s.update(&[far(200)]);
    s.wait_idle(&mut res);

    let pulled = drain(&world, &mut cur);
    let mut by_chunk: HashMap<ChunkCoord, Vec<ChunkState>> = HashMap::new();
    for e in &pulled.entries {
        by_chunk.entry(e.chunk).or_default().push(e.state);
    }
    for c in passed.iter().chain(&home) {
        assert_eq!(by_chunk[c], vec![ChunkState::Gone], "{c:?}");
    }
    for c in ball([200, 0, 0], 4) {
        assert_eq!(by_chunk[&c], vec![ChunkState::Full], "{c:?}");
    }
    assert_eq!(by_chunk.len(), passed.len() + home.len() + 33);
}

#[test]
fn the_gone_cap_bounds_the_unread_entries_and_reports_its_trims() {
    const CAP: usize = 64;
    let (mut writer, mut res) =
        resident_writer(World::new(&test_table()).with_feed_caps(FeedCaps {
            gone: CAP,
            ..FeedCaps::DEFAULT
        }));
    let world = std::sync::Arc::clone(writer.world());
    let mut s = streamer(1, 3);
    let (mut fast, mut slow) = (ChangeCursor::new(), ChangeCursor::new());
    let mut rng = SplitMix64(0x0132_FEED);
    let mut at = [0i32; 3];
    s.update(&[VoxelCoord(at.map(|c| c * CHUNK_EDGE))]);
    s.wait_idle(&mut res);
    drain(&world, &mut slow);
    let mut evicted = 0;
    for step in 0..40 {
        for a in &mut at {
            *a += rng.range(-3, 3) as i32;
        }
        let focus = VoxelCoord(at.map(|c| c * CHUNK_EDGE + 32));
        s.update(&[focus]);
        let ev = s.wait_idle(&mut res);
        evicted += ev.evicted.len();
        if rng.range(0, 1) == 1 {
            let r = carve(&mut writer, focus.0, 4);
            assert_eq!(r.touched, vec![focus.chunk()]);
        }
        let resident = world.store().len() + world.lod_coords().len();
        assert_eq!(s.stats().in_flight, 0);
        let unread = world.unread(&slow);
        assert!(
            unread <= resident + CAP,
            "step {step}: {unread} unread over {resident} resident + {CAP}"
        );
        let st = world.feed_stats();
        assert!(
            st.gone <= CAP && st.entries <= resident + CAP,
            "step {step}: {st:?}"
        );
        drain(&world, &mut fast);
    }
    assert!(evicted > CAP, "{evicted} evictions pass the cap");

    let first = world.changes(&mut slow, MAX);
    assert!(
        first.removals_lost,
        "the paused cursor missed trimmed removals"
    );
    let rest = drain(&world, &mut slow);
    assert!(!rest.removals_lost, "reported once");
    assert_eq!(world.unread(&slow), 0);
}
