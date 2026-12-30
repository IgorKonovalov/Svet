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
        .map(|c| (c, world.store().get(c).unwrap().read().clone()))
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

/// Exact B-tree reference model of ADR-0106's `ChangeFeed` specification, verifying the
/// monotonic `VecDeque<(u64, ChunkCoord)>` ring and `changes_into` to the unit.
#[derive(Default)]
struct RefFeed {
    generation: u64,
    caps: FeedCaps,
    order: BTreeMap<u64, ChunkCoord>,
    slots: HashMap<ChunkCoord, (u64, u64, ChunkState)>,
    gone: BTreeSet<u64>,
    trimmed: u64,
    ring: std::collections::VecDeque<(u64, ChunkCoord, [u64; 8])>,
}

#[derive(Clone, Copy, Default)]
struct RefCursor {
    generation: u64,
    lost_upto: u64,
}

impl RefFeed {
    fn with_caps(caps: FeedCaps) -> Self {
        Self {
            caps,
            ..Self::default()
        }
    }

    fn bump(&mut self, c: ChunkCoord, state: ChunkState) -> &mut (u64, u64, ChunkState) {
        self.generation += 1;
        let g = self.generation;
        let slot = self.slots.entry(c).or_insert((0, g, state));
        if slot.0 != 0 {
            self.order.remove(&slot.0);
        }
        if slot.2 == ChunkState::Gone {
            self.gone.remove(&slot.0);
        }
        slot.0 = g;
        slot.2 = state;
        self.order.insert(g, c);
        slot
    }

    fn resident(&mut self, c: ChunkCoord, state: ChunkState) {
        let slot = self.bump(c, state);
        slot.1 = slot.0;
    }

    fn edited(&mut self, c: ChunkCoord, bricks: [u64; 8]) {
        let g = self.bump(c, ChunkState::Full).0;
        self.ring.push_back((g, c, bricks));
        while self.ring.len() > self.caps.ring {
            if let Some((eg, ec, _)) = self.ring.pop_front()
                && let Some(s) = self.slots.get_mut(&ec)
            {
                s.1 = s.1.max(eg);
            }
        }
    }

    fn gone(&mut self, c: ChunkCoord) {
        if !self.slots.get(&c).is_some_and(|s| s.2 != ChunkState::Gone) {
            return;
        }
        let g = self.bump(c, ChunkState::Gone).0;
        self.gone.insert(g);
        while self.gone.len() > self.caps.gone {
            if let Some(tg) = self.gone.pop_first() {
                if let Some(tc) = self.order.remove(&tg) {
                    self.slots.remove(&tc);
                }
                self.trimmed = tg;
            }
        }
    }

    fn pull(&self, cursor: &mut RefCursor, max: usize) -> Changes {
        let from = cursor.generation;
        let mut out = Changes::default();
        if from == 0 {
            cursor.lost_upto = self.trimmed;
        } else if from < self.trimmed && cursor.lost_upto < self.trimmed {
            cursor.lost_upto = self.trimmed;
            out.removals_lost = true;
        }
        let mut unions: HashMap<ChunkCoord, usize> = HashMap::new();
        for (&g, &c) in self.order.range(from + 1..).take(max) {
            let &(_, whole_after, state) = &self.slots[&c];
            let whole = state != ChunkState::Full || whole_after > from;
            if !whole {
                unions.insert(c, out.entries.len());
            }
            out.entries.push(svet_world::layout::Change {
                chunk: c,
                state,
                bricks: if whole {
                    Bricks::WholeChunk
                } else {
                    Bricks::Union([0; 8])
                },
            });
            cursor.generation = g;
        }
        if !unions.is_empty() {
            let start = self.ring.partition_point(|&(eg, _, _)| eg <= from);
            for &(_, ec, eb) in self.ring.range(start..) {
                if let Some(&i) = unions.get(&ec)
                    && let Bricks::Union(u) = &mut out.entries[i].bricks
                {
                    for (w, b) in u.iter_mut().zip(eb) {
                        *w |= b;
                    }
                }
            }
        }
        out.more = self.order.range(cursor.generation + 1..).next().is_some();
        out
    }

    fn unread(&self, cursor: &RefCursor) -> usize {
        self.order.range(cursor.generation + 1..).count()
    }
}

#[test]
fn cursor_equivalence_matches_reference_model_to_the_unit() {
    let caps = FeedCaps { gone: 10, ring: 12 };
    let (mut writer, _residency) = World::new(&test_table()).with_feed_caps(caps).into_writer();
    let world = Arc::clone(writer.world());
    let mut reference = RefFeed::with_caps(caps);
    let mut live_full: Vec<ChunkCoord> = Vec::new();
    let mut live_lod: Vec<ChunkCoord> = Vec::new();

    let mut fast = (ChangeCursor::new(), RefCursor::default());
    let mut medium = (ChangeCursor::new(), RefCursor::default());
    let mut slow = (ChangeCursor::new(), RefCursor::default());
    let mut scratch = Changes::default();
    let mut rng = SplitMix64(0x0216_FEED_0002);

    for step in 0..320usize {
        let action = rng.range(0, 9);
        match action {
            // Batch Full + Lod residency inserts.
            0..=2 => {
                let n = rng.range(1, 6) as usize;
                let mut ops = Vec::with_capacity(n);
                for _ in 0..n {
                    let c = ChunkCoord([
                        rng.range(-4, 4) as i32,
                        rng.range(-4, 4) as i32,
                        rng.range(-2, 2) as i32,
                    ]);
                    let state = if rng.range(0, 3) == 0 {
                        ChunkState::Lod
                    } else {
                        ChunkState::Full
                    };
                    ops.push((c, state));
                }
                world.bench_apply_residency(&ops, 3);
                for (c, state) in ops {
                    live_full.retain(|&x| x != c);
                    live_lod.retain(|&x| x != c);
                    if state == ChunkState::Full {
                        live_full.push(c);
                    } else {
                        live_lod.push(c);
                    }
                    reference.resident(c, state);
                }
            }
            // Batch removals pushing past `caps.gone` (`removals_lost` / FullRescan overflow).
            3..=4 => {
                let n = rng.range(1, 8) as usize;
                let mut ops = Vec::new();
                for _ in 0..n {
                    if !live_full.is_empty() && (live_lod.is_empty() || rng.range(0, 1) == 0) {
                        let idx = rng.range(0, live_full.len() as i64 - 1) as usize;
                        let c = live_full.swap_remove(idx);
                        ops.push((c, ChunkState::Gone));
                    } else if !live_lod.is_empty() {
                        let idx = rng.range(0, live_lod.len() as i64 - 1) as usize;
                        let c = live_lod.swap_remove(idx);
                        ops.push((c, ChunkState::Gone));
                    }
                }
                world.bench_apply_residency(&ops, 3);
                for (c, _) in ops {
                    reference.gone(c);
                }
            }
            // Coalesced single-chunk and multi-chunk brick edits (carve / fill).
            _ => {
                if let Some(&c) = live_full.first() {
                    let burst = if step.is_multiple_of(40) {
                        90
                    } else {
                        rng.range(1, 4) as usize
                    };
                    for b in 0..burst {
                        let base = c.min_voxel().0;
                        let at = [
                            base[0] + 4 + ((b as i32 * 7) % 56),
                            base[1] + 4 + ((b as i32 * 11) % 56),
                            base[2] + 4 + ((b as i32 * 13) % 56),
                        ];
                        let mode = if (step + b).is_multiple_of(2) {
                            Mode::Carve
                        } else {
                            Mode::Fill(2)
                        };
                        let before = world.store().get(c).unwrap().read().clone();
                        let res = writer
                            .apply(&EditOp::sphere(center_of_voxel(at), 2 * FIXED_ONE, mode))
                            .unwrap();
                        if res.touched.contains(&c) {
                            let after = world.store().get(c).unwrap().read().clone();
                            let mask = differing(&before, &after);
                            assert_ne!(mask, [0; 8]);
                            reference.edited(c, mask);
                        }
                    }
                }
            }
        }

        // Stats and unread counts match to the unit at every step.
        let st = world.feed_stats();
        assert_eq!(st.entries, reference.order.len(), "step {step}: entries");
        assert_eq!(st.gone, reference.gone.len(), "step {step}: gone");
        assert_eq!(st.ring, reference.ring.len(), "step {step}: ring");
        assert_eq!(
            world.unread(&fast.0),
            reference.unread(&fast.1),
            "step {step}: fast unread"
        );
        assert_eq!(
            world.unread(&medium.0),
            reference.unread(&medium.1),
            "step {step}: medium unread"
        );
        assert_eq!(
            world.unread(&slow.0),
            reference.unread(&slow.1),
            "step {step}: slow unread"
        );

        // Fresh cursor Equivalence at every step.
        let (mut fresh_w, mut fresh_r) = (ChangeCursor::new(), RefCursor::default());
        loop {
            world.changes_into(&mut fresh_w, 7, &mut scratch);
            let want = reference.pull(&mut fresh_r, 7);
            assert_eq!(scratch, want, "step {step}: fresh cursor");
            assert_eq!(fresh_w.generation(), fresh_r.generation);
            if !want.more {
                break;
            }
        }

        // Fast incremental cursor (`max = 3` every step).
        world.changes_into(&mut fast.0, 3, &mut scratch);
        let want_fast = reference.pull(&mut fast.1, 3);
        assert_eq!(scratch, want_fast, "step {step}: fast cursor");
        assert_eq!(fast.0.generation(), fast.1.generation);

        // Medium incremental cursor (`max = 9` every 4 steps).
        if step.is_multiple_of(4) {
            let got_med = world.changes(&mut medium.0, 9);
            let want_med = reference.pull(&mut medium.1, 9);
            assert_eq!(got_med, want_med, "step {step}: medium cursor");
            assert_eq!(medium.0.generation(), medium.1.generation);
        }

        // Slow cursor (`max = 64` every 25 steps, repeatedly hitting `removals_lost` + `WholeChunk`).
        if step % 25 == 24 {
            world.changes_into(&mut slow.0, 64, &mut scratch);
            let want_slow = reference.pull(&mut slow.1, 64);
            assert_eq!(scratch, want_slow, "step {step}: slow cursor");
            assert_eq!(slow.0.generation(), slow.1.generation);
        }
    }
}

#[test]
fn single_chunk_edit_spam_compacts_monotonic_ring_bounded_to_max_tracked() {
    let caps = FeedCaps { gone: 32, ring: 64 };
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(3),
        &test_table(),
    )
    .with_feed_caps(caps)
    .into_writer();
    let world = Arc::clone(writer.world());
    let mut cur = ChangeCursor::new();
    drain(&world, &mut cur);

    for i in 0..4_000i32 {
        let mode = if i % 2 == 0 {
            Mode::Carve
        } else {
            Mode::Fill(3)
        };
        let v = [8 + (i % 48), 8 + ((i / 48) % 48), 16];
        let r = writer
            .apply(&EditOp::sphere(center_of_voxel(v), FIXED_ONE, mode))
            .unwrap();
        assert_eq!(r.touched, [ChunkCoord([0, 0, 0])]);
    }

    let st = world.feed_stats();
    assert_eq!(st.entries, 1);
    assert_eq!(st.ring, 64);
    assert!(
        st.bytes <= 32 * 1024,
        "monotonic ring must compact stale duplicates in place: {st:?}"
    );
    let pulled = drain(&world, &mut cur);
    assert_eq!(pulled.entries.len(), 1);
    assert_eq!(pulled.entries[0].chunk, ChunkCoord([0, 0, 0]));
    assert_eq!(pulled.entries[0].bricks, Bricks::WholeChunk);
}

#[test]
fn concurrent_reader_and_writer_threads_converge_to_exact_world_state() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let caps = FeedCaps { gone: 16, ring: 24 };
    let (mut writer, mut res) = resident_writer(World::new(&test_table()).with_feed_caps(caps));
    let world = Arc::clone(writer.world());
    let mut s = streamer(2, 3);
    s.update(&[far(0)]);
    s.wait_idle(&mut res);

    let done = Arc::new(AtomicBool::new(false));
    std::thread::scope(|scope| {
        let reader = |max_pull: usize| {
            let world = Arc::clone(&world);
            let done = Arc::clone(&done);
            scope.spawn(move || {
                let mut cursor = ChangeCursor::new();
                let mut out = Changes::default();
                let mut shadow: BTreeSet<ChunkCoord> = BTreeSet::new();
                let mut prev_gen = 0u64;
                let step_once = |world: &World,
                                 cursor: &mut ChangeCursor,
                                 out: &mut Changes,
                                 shadow: &mut BTreeSet<ChunkCoord>,
                                 prev_gen: &mut u64| {
                    world.changes_into(cursor, max_pull, out);
                    assert!(cursor.generation() >= *prev_gen);
                    *prev_gen = cursor.generation();
                    if out.removals_lost {
                        shadow.retain(|&c| world.store().contains(c) || world.lod(c).is_some());
                    }
                    for e in &out.entries {
                        match e.state {
                            ChunkState::Full | ChunkState::Lod => {
                                shadow.insert(e.chunk);
                            }
                            ChunkState::Gone => {
                                shadow.remove(&e.chunk);
                            }
                        }
                    }
                };
                while !done.load(Ordering::Acquire) {
                    step_once(&world, &mut cursor, &mut out, &mut shadow, &mut prev_gen);
                }
                loop {
                    step_once(&world, &mut cursor, &mut out, &mut shadow, &mut prev_gen);
                    if !out.more {
                        break;
                    }
                }
                // Reconcile any transient in-flight demotion (`Full` in feed until mips land)
                // once streaming has settled.
                shadow.retain(|&c| world.store().contains(c) || world.lod(c).is_some());
                shadow
            })
        };

        let r_small = reader(5);
        let r_large = reader(64);

        let edit_done = Arc::clone(&done);
        let editor = scope.spawn(move || {
            let mut rng = SplitMix64(0x0216_ED17);
            let mut applied = 0usize;
            while !edit_done.load(Ordering::Acquire) {
                let c = [
                    rng.range(-64, 320) as i32,
                    rng.range(-32, 32) as i32,
                    rng.range(-32, 32) as i32,
                ];
                let mode = if applied.is_multiple_of(2) {
                    Mode::Carve
                } else {
                    Mode::Fill(2)
                };
                if writer
                    .apply(&EditOp::sphere(center_of_voxel(c), 3 * FIXED_ONE, mode))
                    .is_ok()
                {
                    applied += 1;
                }
            }
            applied
        });

        for x in (0..=18).chain((0..18).rev()) {
            s.update(&[far(x)]);
            s.wait_idle(&mut res);
        }
        done.store(true, Ordering::Release);
        let _applied = editor.join().unwrap();
        let got_small = r_small.join().unwrap();
        let got_large = r_large.join().unwrap();
        let actual: BTreeSet<ChunkCoord> = world
            .store()
            .coords()
            .into_iter()
            .chain(world.lod_coords())
            .collect();
        assert_eq!(got_small, actual);
        assert_eq!(got_large, actual);
    });
}

#[test]
fn batch_commit_of_1600_chunks_locks_feed_at_most_twice_and_pull_into_allocates_zero() {
    let (mut writer, _residency) = World::new(&test_table()).into_writer();
    let world = Arc::clone(writer.world());

    let batch_1600: Vec<(ChunkCoord, ChunkState)> = (0..1_600i32)
        .map(|i| {
            (
                ChunkCoord([i % 16, (i / 16) % 10, i / 160]),
                ChunkState::Full,
            )
        })
        .collect();
    let locks_before = world.feed_lock_count();
    world.bench_apply_residency(&batch_1600, 3);
    let insert_locks = world.feed_lock_count() - locks_before;
    assert!(
        insert_locks <= 2,
        "1,600-chunk residency insert batch acquired Mutex<Feed> {insert_locks} times (want <= 2)"
    );

    // Warm up `Changes` and `Feed::union_scratch` capacities across both residency + multi-brick edits.
    let mut cursor = ChangeCursor::new();
    let mut out = Changes::default();
    world.changes_into(&mut cursor, 2048, &mut out);
    assert_eq!(out.entries.len(), 1_600);

    for i in 0..32i32 {
        let base = batch_1600[i as usize].0.min_voxel().0;
        writer
            .apply(&EditOp::sphere(
                center_of_voxel([base[0] + 16, base[1] + 16, base[2] + 16]),
                3 * FIXED_ONE,
                Mode::Carve,
            ))
            .unwrap();
    }
    world.changes_into(&mut cursor, 2048, &mut out);
    assert_eq!(out.entries.len(), 32);

    // Steady-state multi-chunk edit pull must perform zero heap allocations (`0` HashMap / Vec allocs).
    for i in 0..16i32 {
        let base = batch_1600[i as usize].0.min_voxel().0;
        let res = writer
            .apply(&EditOp::sphere(
                center_of_voxel([base[0] + 16, base[1] + 16, base[2] + 16]),
                2 * FIXED_ONE,
                Mode::Fill(2),
            ))
            .unwrap();
        assert!(!res.touched.is_empty());
    }
    let alloc_before = crate::thread_allocs();
    world.changes_into(&mut cursor, 2048, &mut out);
    let alloc_delta = crate::thread_allocs().since(alloc_before);
    assert_eq!(out.entries.len(), 16);
    assert_eq!(
        alloc_delta.alloc_count, 0,
        "warmed changes_into allocated heap memory: {alloc_delta:?}"
    );

    // 1,600-chunk eviction batch also acquires `Mutex<Feed>` at most twice (`<= 2` vs `1,600` before),
    // and steady-state 1,600-entry residency pull performs 0 heap allocations.
    let evict_1600: Vec<(ChunkCoord, ChunkState)> = batch_1600
        .iter()
        .map(|&(c, _)| (c, ChunkState::Gone))
        .collect();
    let locks_before_evict = world.feed_lock_count();
    world.bench_apply_residency(&evict_1600, 3);
    let evict_locks = world.feed_lock_count() - locks_before_evict;
    assert!(
        evict_locks <= 2,
        "1,600-chunk eviction batch acquired Mutex<Feed> {evict_locks} times (want <= 2)"
    );

    let alloc_before_evict_pull = crate::thread_allocs();
    world.changes_into(&mut cursor, 2048, &mut out);
    let alloc_evict_pull = crate::thread_allocs().since(alloc_before_evict_pull);
    assert_eq!(out.entries.len(), 1_600);
    assert_eq!(
        alloc_evict_pull.alloc_count, 0,
        "warmed 1,600-entry residency changes_into allocated heap memory: {alloc_evict_pull:?}"
    );
}
