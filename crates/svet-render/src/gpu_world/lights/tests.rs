//! The light placement's tests: the indexes and the write walk's stop against the scan and
//! the walk of every wanted chunk.

use super::*;

/// One run of the recorded sequence on [`Ranges`], by the index or (`linear`) by the walk
/// and the scan: per step the placed ranges, the free ranges and the high-water mark, the
/// buffer's words (each placed sample holds its chunk's tag, a released one 0), and the
/// placements and evictions.
fn replay(linear: bool) -> (Vec<String>, Vec<u32>, u64, u64) {
    const SAMPLES: u32 = 24_000;
    let mut r = Ranges::new(SAMPLES);
    r.linear = linear;
    let mut words = vec![0u32; SAMPLES as usize];
    let mut st = SyncStats::default();
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut rand = move |m: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % m
    };
    let tag = |c: ChunkCoord| ((c.0[0] + 64) as u32) << 16 | ((c.0[2] + 64) as u32) << 4 | 1;
    let mut log = Vec::new();
    let (mut placed, mut evictions) = (0u64, 0u64);
    for step in 0..2_600u64 {
        let focus = ChunkCoord([(step / 40) as i32, 0, 0]);
        let c = ChunkCoord([
            focus.0[0] + rand(13) as i32 - 6,
            rand(3) as i32 - 1,
            rand(13) as i32 - 6,
        ]);
        if rand(10) == 0 {
            // A dropped chunk: forgotten now, freed at the next sync.
            if let Some(rel) = r.forget(c) {
                words[rel.start as usize..(rel.start + rel.cap) as usize].fill(0);
                r.free_range((rel.start, rel.cap));
            }
            continue;
        }
        if let Some(rel) = r.release(c) {
            words[rel.start as usize..(rel.start + rel.cap) as usize].fill(0);
        }
        let n = 1 + rand(400) as u32;
        let mut evicted = Vec::new();
        let at = r.place(c, n, c.distance2(focus), focus, &mut evicted, &mut st);
        for (_, rel) in &evicted {
            words[rel.start as usize..(rel.start + rel.cap) as usize].fill(0);
        }
        evictions += evicted.len() as u64;
        if let PlaceOutcome::Placed(s) = at {
            words[s as usize..(s + n) as usize].fill(tag(c));
            placed += 1;
        }
        let mut held: Vec<_> = r.placed_ranges().collect();
        held.sort_unstable_by_key(|&(c, _)| c.0);
        log.push(format!(
            "{step}: {at:?} evicted {evicted:?} held {held:?} free {:?} high {}",
            r.free_ranges(),
            r.high()
        ));
    }
    (log, words, placed, evictions)
}

/// Plan 0096 Phase 7 bar 1: a recorded sequence of placements, releases and drops with a
/// moving focus (2 600 steps, at least 2 000 placements and 300 evictions) gives the same
/// ranges, free ranges and buffer words at every step through the first-fit index and the
/// victims' index as through the walk of every free range and the scan of every placed
/// chunk.
#[test]
fn the_indexed_placement_writes_the_same_bytes_as_the_scan() {
    let (walk, walk_words, placed, evictions) = replay(true);
    let (index, index_words, ..) = replay(false);
    println!("{placed} placements, {evictions} evictions");
    assert!(
        placed >= 2_000 && evictions >= 300,
        "{placed} placed, {evictions} evicted"
    );
    for (a, b) in walk.iter().zip(&index) {
        assert_eq!(a, b);
    }
    assert_eq!(walk.len(), index.len());
    assert_eq!(walk_words, index_words);

    // The refusing phase (Plan 0096 Phase 7b): write walks over a buffer of about a tenth
    // of the demand, through the indexes and the stop at the first refusal against the
    // scan and the walk of every wanted chunk.
    let full = refusing_replay(true, true);
    let ended = refusing_replay(false, false);
    println!(
        "refusing: {} placed, {} refused ({} without a place call), {} evicted, {} rewrites \
         after a refusal, {} / {} place calls, demand {} in {} samples",
        ended.placed,
        ended.refused,
        ended.skipped,
        ended.evictions,
        ended.rewrites_after_refusal,
        ended.places,
        full.places,
        ended.demand,
        REFUSING_SAMPLES,
    );
    assert!(
        ended.refused > ended.placed && ended.evictions > 0,
        "{} refused, {} placed, {} evicted",
        ended.refused,
        ended.placed,
        ended.evictions
    );
    assert!(ended.demand >= 8 * u64::from(REFUSING_SAMPLES));
    assert!(ended.rewrites_after_refusal > 0 && ended.skipped > 0);
    assert!(ended.places < full.places);
    assert_eq!(full.skipped, 0);
    assert_eq!(full.refused, ended.refused);
    for (a, b) in full.log.iter().zip(&ended.log) {
        assert_eq!(a, b);
    }
    assert_eq!(full.log.len(), ended.log.len());
    assert_eq!(full.words, ended.words);
}

/// [`WriteWalk`] over [`Ranges`] and a word per sample, as a sync's walk runs on the
/// mirror: each chunk's thinned count in `lists` (0 for empty lists), the dirty and waiting
/// sets, and the place calls and refusals counted. With `full` every count fits, so the walk
/// tries every wanted chunk (the reference).
struct Mock {
    r: Ranges,
    lists: HashMap<ChunkCoord, u32>,
    dirty: HashSet<ChunkCoord>,
    wait: HashSet<ChunkCoord>,
    words: Vec<u32>,
    focus: ChunkCoord,
    st: SyncStats,
    full: bool,
    places: u64,
    placed: u64,
    refused: u64,
    skipped: u64,
    evictions: u64,
    refused_this_walk: bool,
    rewrites_after_refusal: u64,
    /// The churn counts' bookkeeping, fed as `write_chunk_lights` feeds it, and the syncs.
    churn: Churn,
    sync: u64,
}

fn tag(c: ChunkCoord) -> u32 {
    ((c.0[0] + 64) as u32) << 16 | ((c.0[1] + 64) as u32) << 8 | ((c.0[2] + 64) as u32) << 1 | 1
}

impl Mock {
    fn new(samples: u32, linear: bool, full: bool) -> Self {
        let mut r = Ranges::new(samples);
        r.linear = linear;
        Self {
            r,
            lists: HashMap::new(),
            dirty: HashSet::new(),
            wait: HashSet::new(),
            words: vec![0; samples as usize],
            focus: ChunkCoord([0; 3]),
            st: SyncStats::default(),
            full,
            places: 0,
            placed: 0,
            refused: 0,
            skipped: 0,
            evictions: 0,
            refused_this_walk: false,
            rewrites_after_refusal: 0,
            churn: Churn::default(),
            sync: 0,
        }
    }

    fn release(&mut self, c: ChunkCoord) -> bool {
        let Some(rel) = self.r.release(c) else {
            return false;
        };
        self.words[rel.start as usize..(rel.start + rel.cap) as usize].fill(0);
        true
    }

    /// One sync's walks, as `place_lights` runs them: ranges beyond `radius + 1` released,
    /// then the write walk over the chunks within `radius` that hold no range or are dirty.
    fn sync(&mut self, radius: i64, budget: u64) {
        self.sync += 1;
        let f = self.focus;
        let mut far: Vec<ChunkCoord> = self
            .r
            .placed_coords()
            .filter(|c| c.distance2(f) > (radius + 1) * (radius + 1))
            .collect();
        far.sort_unstable_by_key(|c| c.0);
        for c in far {
            self.release(c);
        }
        let mut wanted: Vec<Wanted> = self
            .lists
            .iter()
            .filter(|(c, _)| c.distance2(f) <= radius * radius)
            .map(|(c, &n)| (*c, n, self.r.get(*c).is_some()))
            .filter(|&(c, _, placed)| !placed || self.dirty.contains(&c))
            .map(|(c, n, placed)| Wanted {
                d2: c.distance2(f),
                coord: c,
                placed,
                n,
            })
            .collect();
        wanted.sort_unstable_by_key(|w| (w.d2, w.coord.0));
        self.refused_this_walk = false;
        write_walk(&wanted, budget, self);
        self.churn.end_sync(self.sync, &self.r, &mut self.st);
    }

    /// The placed ranges, free ranges, high-water mark, waiting and dirty chunks, the
    /// refusals and a hash of the words.
    fn state(&self) -> String {
        let mut held: Vec<_> = self.r.placed_ranges().collect();
        held.sort_unstable_by_key(|&(c, _)| c.0);
        let mut wait: Vec<_> = self.wait.iter().map(|c| c.0).collect();
        wait.sort_unstable();
        let mut dirty: Vec<_> = self.dirty.iter().map(|c| c.0).collect();
        dirty.sort_unstable();
        let hash = self.words.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &w| {
            (h ^ u64::from(w)).wrapping_mul(0x100_0000_01B3)
        });
        format!(
            "held {held:?} free {:?} high {} wait {wait:?} dirty {dirty:?} refused {} \
             words {hash:x}",
            self.r.free_ranges(),
            self.r.high(),
            self.refused,
        )
    }
}

impl WriteWalk for Mock {
    fn write(&mut self, coord: ChunkCoord, d2: i64) -> WriteOutcome {
        let rewrite = self.release(coord);
        let Some(&n) = self.lists.get(&coord) else {
            return WriteOutcome::Wrote(0);
        };
        if n == 0 {
            self.lists.remove(&coord);
            return WriteOutcome::Wrote(0);
        }
        if rewrite && self.refused_this_walk {
            self.rewrites_after_refusal += 1;
        }
        self.places += 1;
        let mut evicted = Vec::new();
        let at = self
            .r
            .place(coord, n, d2, self.focus, &mut evicted, &mut self.st);
        for (v, rel) in evicted {
            self.words[rel.start as usize..(rel.start + rel.cap) as usize].fill(0);
            self.wait.insert(v);
            self.evictions += 1;
            self.churn.evicted(v, self.sync);
        }
        let s = match at {
            PlaceOutcome::Placed(s) => s,
            PlaceOutcome::Refused { any_far } => {
                self.refused += 1;
                self.refused_this_walk = true;
                self.churn.refused(n, &self.r, &mut self.st);
                return WriteOutcome::Refused { any_far };
            }
        };
        self.words[s as usize..(s + n) as usize].fill(tag(coord));
        self.placed += 1;
        self.churn.written(coord, self.sync, rewrite, &mut self.st);
        WriteOutcome::Wrote(u64::from(n))
    }

    fn fits(&self, n: u32) -> bool {
        self.full || self.r.fits(n)
    }

    fn refuse(&mut self, _: ChunkCoord, n: u32) {
        self.refused += 1;
        self.skipped += 1;
        self.churn.refused(n, &self.r, &mut self.st);
    }

    fn wait(&mut self, coord: ChunkCoord) {
        self.wait.insert(coord);
    }

    fn walked(&mut self, coord: ChunkCoord) {
        self.dirty.remove(&coord);
        self.wait.remove(&coord);
    }
}

/// The refusing phase's buffer: about a tenth of the demand within the walk's radius.
const REFUSING_SAMPLES: u32 = 1_600;

/// What [`refusing_replay`] returns: the per-sync states, the final words and the counts.
struct Refusing {
    log: Vec<String>,
    words: Vec<u32>,
    places: u64,
    placed: u64,
    refused: u64,
    skipped: u64,
    evictions: u64,
    rewrites_after_refusal: u64,
    demand: u64,
}

/// 600 syncs over a field of chunks (a thinned count of 1 to 400 each, one in 32 with
/// empty lists) with the focus moving a chunk every 4 syncs, the walk's radius 3, a budget
/// of 3 000 samples a sync: before each sync, 3 placed chunks and 1 other chunk get new
/// counts and are marked dirty.
fn refusing_replay(linear: bool, full: bool) -> Refusing {
    let mut m = Mock::new(REFUSING_SAMPLES, linear, full);
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut rand = move |k: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % k
    };
    let count = |rand: &mut dyn FnMut(u64) -> u64| {
        if rand(32) == 0 {
            0
        } else {
            1 + rand(400) as u32
        }
    };
    for x in -4..160 {
        for y in -1..=1 {
            for z in -4..=4 {
                let n = count(&mut rand);
                m.lists.insert(ChunkCoord([x, y, z]), n);
            }
        }
    }
    let demand: u64 = m
        .lists
        .iter()
        .filter(|(c, _)| c.distance2(ChunkCoord([0; 3])) <= 9)
        .map(|(_, &n)| u64::from(n))
        .sum();
    let mut log = Vec::new();
    for step in 0..600 {
        m.focus = ChunkCoord([step / 4, 0, 0]);
        let mut held: Vec<ChunkCoord> = m.r.placed_coords().collect();
        held.sort_unstable_by_key(|c| c.0);
        for _ in 0..3 {
            if held.is_empty() {
                break;
            }
            let c = held[rand(held.len() as u64) as usize];
            let n = count(&mut rand);
            m.lists.insert(c, n);
            m.dirty.insert(c);
        }
        let c = ChunkCoord([
            m.focus.0[0] + rand(7) as i32 - 3,
            rand(3) as i32 - 1,
            rand(7) as i32 - 3,
        ]);
        let n = count(&mut rand);
        m.lists.insert(c, n);
        m.dirty.insert(c);
        m.sync(3, 3_000);
        log.push(format!("{step}: {}", m.state()));
    }
    Refusing {
        log,
        words: m.words,
        places: m.places,
        placed: m.placed,
        refused: m.refused,
        skipped: m.skipped,
        evictions: m.evictions,
        rewrites_after_refusal: m.rewrites_after_refusal,
        demand,
    }
}

/// Places `n` samples of `c` on the mock's buffer outside a walk.
fn preplace(m: &mut Mock, c: ChunkCoord, n: u32) {
    m.lists.insert(c, n);
    let mut evicted = Vec::new();
    let at =
        m.r.place(c, n, c.distance2(m.focus), m.focus, &mut evicted, &mut m.st);
    assert!(matches!(at, PlaceOutcome::Placed(_)) && evicted.is_empty());
}

/// One walk (radius 12) on a full buffer of 1 120 samples (5 x `bin_len(200)`) with no free run:
/// five placed chunks of 200 samples each between 11 and 13 chunks out, ten wanted chunks of 200
/// at 1 to 10 chunks along +z (with `dirty`, the fifth far chunk's place taken by a placed chunk
/// at the fifth wanted chunk's distance, ordered after it, rewritten at `dirty` samples).
/// With `u6_small` the sixth wanted chunk takes 100 samples (`bin_len(100) = 112`).
fn full_buffer_walk(full: bool, dirty: Option<u32>, u6_small: bool) -> (u64, u64, u64, String) {
    let mut m = Mock::new(1_120, false, full);
    let far = [[0, 0, 11], [1, 0, 11], [0, 0, 12], [1, 0, 12], [0, 1, 12]].map(ChunkCoord);
    let d = ChunkCoord([5, 0, 0]);
    for (i, c) in far.iter().enumerate() {
        // With a dirty chunk, it takes the last far chunk's place.
        if dirty.is_some() && i == 4 {
            preplace(&mut m, d, 200);
        } else {
            preplace(&mut m, *c, 200);
        }
    }
    assert!(!m.r.fits(1));
    for i in 1..=10 {
        let n = if u6_small && i == 6 { 100 } else { 200 };
        m.lists.insert(ChunkCoord([0, 0, i]), n);
    }
    if let Some(n) = dirty {
        m.lists.insert(d, n);
        m.dirty.insert(d);
    }
    m.sync(12, u64::MAX);
    let state = m.state();
    (m.places, m.refused, m.skipped, state)
}

/// Plan 0096 Phase 7b bar 2: on a full buffer with no free run, a walk of N = 10 wanted
/// chunks whose first K fit (each by evicting a far chunk) calls `place` K + 1 times and
/// counts N - K refused; a dirty placed chunk after the refusal is rewritten (one more call)
/// and the walk places again only a chunk that the run its rewrite left holds. Each walk's end
/// state equals the walk of every wanted chunk.
#[test]
fn a_refused_walk_ends_at_the_first_refusal_it_cannot_undo() {
    let (places, refused, skipped, state) = full_buffer_walk(false, None, false);
    let (all, all_refused, _, all_state) = full_buffer_walk(true, None, false);
    // K = 5: five far chunks to evict.
    assert_eq!((places, refused, skipped), (5 + 1, 10 - 5, 10 - 5 - 1));
    assert_eq!((all, all_refused), (10, 5));
    assert_eq!(state, all_state);

    // A dirty placed chunk at the fifth's distance, rewritten at its size: K = 4 (four far
    // chunks), the fifth refused, the rewrite fits back in its own range and leaves no run,
    // so the sixth to tenth are refused without a place call.
    let (places, refused, skipped, state) = full_buffer_walk(false, Some(200), false);
    let (all, _, _, all_state) = full_buffer_walk(true, Some(200), false);
    assert_eq!((places, refused, skipped), (4 + 1 + 1, 10 - 4, 10 - 4 - 1));
    assert_eq!(all, 11);
    assert_eq!(state, all_state);

    // Rewritten at 100 samples: its release leaves a run of 100, so the walk places again
    // the sixth (100 samples), which fits it; the seventh to tenth (200) are refused without a
    // place call.
    let (places, refused, skipped, state) = full_buffer_walk(false, Some(100), true);
    let (all, _, _, all_state) = full_buffer_walk(true, Some(100), true);
    assert_eq!((places, refused, skipped), (4 + 1 + 1 + 1, 10 - 4 - 1, 4));
    assert_eq!(all, 11);
    assert_eq!(state, all_state);
}

/// `light_replaced` on a buffer of 100 samples: chunk A (60 samples, `d2` 9) placed at sync 1,
/// chunk B (60, `d2` 4) placed at sync 2 evicts it, B released at sync 3; A written again at
/// sync `again`. The written A's counts (replaced, rewritten, first).
fn written_again_at(again: u64) -> (u64, u64, u64) {
    let mut r = Ranges::new(100);
    let mut churn = Churn::default();
    let mut st = SyncStats::default();
    let focus = ChunkCoord([0; 3]);
    let (a, b) = (ChunkCoord([3, 0, 0]), ChunkCoord([2, 0, 0]));
    let mut evicted = Vec::new();
    assert_eq!(
        r.place(a, 60, 9, focus, &mut evicted, &mut st),
        PlaceOutcome::Placed(0)
    );
    churn.written(a, 1, false, &mut st);
    churn.end_sync(1, &r, &mut st);
    assert_eq!(
        r.place(b, 60, 4, focus, &mut evicted, &mut st),
        PlaceOutcome::Placed(0)
    );
    assert_eq!(
        evicted,
        [(
            a,
            Released {
                start: 0,
                len: 60,
                cap: 64
            }
        )]
    );
    churn.evicted(a, 2);
    churn.written(b, 2, false, &mut st);
    churn.end_sync(2, &r, &mut st);
    assert_eq!(
        r.release(b),
        Some(Released {
            start: 0,
            len: 60,
            cap: 64
        })
    );
    for sync in 3..again {
        churn.end_sync(sync, &r, &mut st);
    }
    let mut st = SyncStats::default();
    assert!(matches!(
        r.place(a, 60, 9, focus, &mut evicted, &mut st),
        PlaceOutcome::Placed(_)
    ));
    churn.written(a, again, false, &mut st);
    (st.light_replaced, st.light_rewritten, st.light_first)
}

/// Plan 0117 Phase 4a: a chunk written within `CHURN_SYNCS` (8) of its eviction counts
/// replaced, one written after the window counts first, and the window forgets the eviction.
#[test]
fn a_chunk_written_soon_after_its_eviction_counts_replaced() {
    assert_eq!(churn::CHURN_SYNCS, 8);
    assert_eq!(written_again_at(3), (1, 0, 0));
    assert_eq!(written_again_at(11), (0, 0, 1));
    let mut c = Churn::default();
    c.evicted(ChunkCoord([1, 0, 0]), 2);
    c.end_sync(9, &Ranges::new(10), &mut SyncStats::default());
    assert_eq!(c.len(), 1, "7 syncs after its eviction");
    c.end_sync(10, &Ranges::new(10), &mut SyncStats::default());
    assert_eq!(c.len(), 0, "8 syncs after");
}

/// Plan 0117 Phase 4a: over 2 000 seeded syncs (a chunk arriving and one marked dirty each
/// sync, one released every 5 syncs, the focus moving a chunk every 100 syncs: 20 moves) on a
/// buffer under pressure, every sync's first + rewritten + replaced equals the chunks it wrote,
/// and the free samples equal the sum of the free ranges' lengths.
#[test]
fn the_churn_counts_split_every_written_chunk() {
    let mut m = Mock::new(REFUSING_SAMPLES, false, false);
    let mut seed = 0x5851_F42D_4C95_7F2Du64;
    let mut rand = move |k: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % k
    };
    let near = |f: ChunkCoord, rand: &mut dyn FnMut(u64) -> u64| {
        ChunkCoord([
            f.0[0] + rand(9) as i32 - 4,
            rand(3) as i32 - 1,
            rand(9) as i32 - 4,
        ])
    };
    let (mut moves, mut total) = (0, [0u64; 4]);
    for step in 0..2_000u64 {
        let focus = ChunkCoord([(step / 100) as i32 + 1, 0, 0]);
        moves += u64::from(focus != m.focus);
        m.focus = focus;
        let c = near(focus, &mut rand);
        m.lists.insert(c, 1 + rand(300) as u32);
        let held: Vec<ChunkCoord> = {
            let mut h: Vec<_> = m.r.placed_coords().collect();
            h.sort_unstable_by_key(|c| c.0);
            h
        };
        if !held.is_empty() {
            let c = held[rand(held.len() as u64) as usize];
            m.lists.insert(c, 1 + rand(300) as u32);
            m.dirty.insert(c);
            if step % 5 == 0 {
                let c = held[rand(held.len() as u64) as usize];
                m.lists.remove(&c);
                m.dirty.remove(&c);
                m.release(c);
            }
        }
        m.st = SyncStats::default();
        let placed = m.placed;
        m.sync(4, 2_000);
        let st = &m.st;
        let written = st.light_first + st.light_rewritten + st.light_replaced;
        assert_eq!(written, m.placed - placed, "sync {step}");
        let free: u64 = m.r.free_ranges().iter().map(|&(_, l)| u64::from(l)).sum();
        assert_eq!(
            (st.light_free_samples, m.r.free_samples()),
            (free, free),
            "sync {step}"
        );
        let longest = m.r.free_ranges().iter().map(|&(_, l)| l).max().unwrap_or(0);
        assert_eq!(st.light_longest_free, u64::from(longest), "sync {step}");
        for (t, x) in total.iter_mut().zip([
            st.light_first,
            st.light_rewritten,
            st.light_replaced,
            st.light_refused_free,
        ]) {
            *t += x;
        }
    }
    assert_eq!(moves, 20, "the first sync moves the focus off the origin");
    assert!(
        total.iter().all(|&t| t > 0),
        "every count is reached: {total:?}"
    );
}

/// Farthest-first eviction loop oracle on a copy of `Ranges`: while no free run holds `cap`,
/// releases the farthest placed chunk beyond `d2`.
fn farthest_first(
    mut r: Ranges,
    n: u32,
    d2: i64,
    focus: ChunkCoord,
) -> (Option<u32>, Vec<ChunkCoord>) {
    let cap = ranges::bin_len(n, u32::MAX);
    let (mut steps, mut victims) = (0, Vec::new());
    loop {
        if let Some(start) = r.alloc(cap, &mut steps) {
            return (Some(start), victims);
        }
        let Some(v) = r
            .placed_coords()
            .map(|c| (c.distance2(focus), c.0, c))
            .filter(|&(d, _, _)| d > d2)
            .max()
            .map(|(_, _, c)| c)
        else {
            return (None, victims);
        };
        r.release(v);
        victims.push(v);
    }
}

/// Plan 0117 Phase 4b (1): the farthest chunk holds 12 samples between two placed ranges, the
/// second farthest 40 beside a free run of 32; a writer of 64 nearer than both. The farthest-
/// first loop releases both (the 12 frees no run of 64; the 40 merged with the 32 frees 72);
/// the 1D window releases only the 40, the 12 stays placed, the writer at the freed run's start.
#[test]
fn the_victim_is_the_one_whose_release_makes_the_fit() {
    let focus = ChunkCoord([0; 3]);
    let mut r = Ranges::new(208);
    let mut st = SyncStats::default();
    let mut evicted = Vec::new();
    let (p1, far12, p2, gap, s40, p3) = (
        ChunkCoord([1, 0, 0]),
        ChunkCoord([10, 0, 0]),
        ChunkCoord([0, 1, 0]),
        ChunkCoord([2, 2, 2]),
        ChunkCoord([7, 1, 0]),
        ChunkCoord([0, 0, 1]),
    );
    for (c, n, at) in [
        (p1, 20, 0),
        (far12, 12, 20),
        (p2, 24, 32),
        (gap, 32, 56),
        (s40, 40, 88),
        (p3, 80, 128),
    ] {
        assert_eq!(
            r.place(c, n, c.distance2(focus), focus, &mut evicted, &mut st),
            PlaceOutcome::Placed(at)
        );
    }
    assert!(evicted.is_empty());
    assert_eq!(
        r.release(gap),
        Some(Released {
            start: 56,
            len: 32,
            cap: 32
        })
    );
    assert_eq!(r.high(), 208);
    let writer = ChunkCoord([2, 0, 0]);
    assert_eq!(
        farthest_first(r.clone(), 64, 4, focus),
        (Some(56), vec![far12, s40])
    );
    assert_eq!(
        r.place(writer, 64, 4, focus, &mut evicted, &mut st),
        PlaceOutcome::Placed(56)
    );
    assert_eq!(
        evicted,
        [(
            s40,
            Released {
                start: 88,
                len: 40,
                cap: 40
            }
        )]
    );
    assert_eq!(r.get(far12), Some((20, 12)));
    assert_eq!(r.get(writer), Some((56, 64)));
    assert_eq!(r.free_ranges(), [(120, 8)]);
}

/// Plan 0117 Phase 4b (2): 2 000 seeded placements and releases on a 4 096-sample buffer,
/// lengths 1 to 64, the writers at random distances. Each placement succeeds exactly when the
/// farthest-first loop does on a copy, with at most as many victims, every one farther than the
/// writer; after each step no two placed ranges overlap and the free samples, the placed caps
/// and the headroom sum to 4 096.
#[test]
fn the_scanned_victim_places_as_the_farthest_first_loop_with_no_more_victims() {
    const SAMPLES: u32 = 4_096;
    let focus = ChunkCoord([0; 3]);
    let mut r = Ranges::new(SAMPLES);
    let mut st = SyncStats::default();
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut rand = move |m: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % m
    };
    let (mut placements, mut fewer, mut refused, mut evictions) = (0u32, 0u32, 0u32, 0u64);
    for step in 0..2_000u32 {
        let c = ChunkCoord([
            rand(41) as i32 - 20,
            rand(41) as i32 - 20,
            rand(41) as i32 - 20,
        ]);
        if r.get(c).is_some() || rand(4) == 0 {
            r.release(c);
        } else {
            let n = 1 + rand(64) as u32;
            let d2 = c.distance2(focus);
            let (want, oracle) = farthest_first(r.clone(), n, d2, focus);
            let mut evicted = Vec::new();
            let at = r.place(c, n, d2, focus, &mut evicted, &mut st);
            assert_eq!(
                matches!(at, PlaceOutcome::Placed(_)),
                want.is_some(),
                "step {step}"
            );
            assert!(evicted.len() <= oracle.len(), "step {step}");
            assert!(
                evicted.iter().all(|(v, _)| v.distance2(focus) > d2),
                "step {step}"
            );
            placements += 1;
            fewer += u32::from(evicted.len() < oracle.len());
            refused += u32::from(!matches!(at, PlaceOutcome::Placed(_)));
            evictions += evicted.len() as u64;
        }
        let mut held: Vec<(u32, u32)> =
            r.placed_ranges().map(|(_, (s, _, cap))| (s, cap)).collect();
        held.sort_unstable();
        assert!(
            held.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0),
            "step {step}"
        );
        let live_caps: u64 = held.iter().map(|&(_, cap)| u64::from(cap)).sum();
        assert_eq!(
            r.free_samples() + live_caps + u64::from(SAMPLES - r.high()),
            u64::from(SAMPLES),
            "step {step}"
        );
    }
    println!(
        "{placements} placements, {evictions} evictions, {fewer} with fewer victims, {refused} refused"
    );
    assert!(placements > 1_000 && evictions > 100 && fewer > 0 && refused > 0);
}

/// Plan 0151 Phase 4: clean `ChunkLights` caches `(Box<[LightSample]>, total, power)`, matches
/// `thin_samples` bit-identically, reuses the exact allocation on repeat reads, and invalidates
/// on brick mutation or clear.
#[test]
fn chunk_lights_caches_samples_total_and_power() {
    let emit_lum = [0.0f32, 2.5, 7.25];
    let make = |mat: u32, faces: u32, i: i32| LightSample {
        voxel: [i, i + 1, i + 2],
        material_faces: mat | (faces << 16),
    };
    let mut cl = ChunkLights::default();
    let b0: Vec<LightSample> = (0..10).map(|i| make(1, 0b00_0011, i)).collect();
    let b5: Vec<LightSample> = (10..25).map(|i| make(2, 0b11_1111, i)).collect();
    cl.set_brick(0, b0.clone());
    cl.set_brick(5, b5.clone());
    assert_eq!(cl.total, 25);

    let all: Vec<LightSample> = [b0.as_slice(), b5.as_slice()].concat();
    let expected_power: f32 = all
        .iter()
        .map(|s| emit_lum[usize::from(s.material())] * s.faces().count_ones() as f32)
        .sum();
    let expected_thinned = thin_samples(all, 10);

    let (ptr1, power1, len1) = {
        let (s, p) = cl.samples(10, &emit_lum);
        assert_eq!(s, expected_thinned.as_slice());
        assert_eq!(p.to_bits(), expected_power.to_bits());
        (s.as_ptr(), p, s.len())
    };
    // Second read returns the exact same cached buffer without rebuilding.
    let (s2, p2) = cl.samples(10, &emit_lum);
    assert_eq!(s2.as_ptr(), ptr1);
    assert_eq!(s2.len(), len1);
    assert_eq!(p2.to_bits(), power1.to_bits());

    // Mutating a brick updates `total` and invalidates the cache.
    cl.set_brick(0, vec![make(2, 0b00_0001, 99)]);
    assert_eq!(cl.total, 16);
    let (s3, _) = cl.samples(10, &emit_lum);
    assert_eq!(s3[0], make(2, 0b00_0001, 99));

    assert!(cl.clear_bricks());
    assert_eq!(cl.total, 0);
    assert!(!cl.clear_bricks());
}

/// A forgotten-but-not-yet-freed span acts as a non-evictable barrier in `Ranges`:
/// `find_eviction_window` never assumes a forgotten gap will coalesce with adjacent victims or
/// allow `high` to drop into headroom, so `place` either chooses another valid window or refuses
/// cleanly without panicking.
#[test]
fn forgotten_span_cannot_be_coalesced_across_by_eviction_window() {
    let focus = ChunkCoord([0; 3]);
    let mut r = Ranges::new(256);
    let mut st = SyncStats::default();
    let mut ev = Vec::new();
    let a = ChunkCoord([10, 0, 0]);
    let b = ChunkCoord([11, 0, 0]);
    let c = ChunkCoord([12, 0, 0]);
    let d = ChunkCoord([13, 0, 0]);
    assert_eq!(
        r.place(a, 64, 100, focus, &mut ev, &mut st),
        PlaceOutcome::Placed(0)
    );
    assert_eq!(
        r.place(b, 64, 121, focus, &mut ev, &mut st),
        PlaceOutcome::Placed(64)
    );
    assert_eq!(
        r.place(c, 64, 144, focus, &mut ev, &mut st),
        PlaceOutcome::Placed(128)
    );
    assert_eq!(
        r.place(d, 32, 169, focus, &mut ev, &mut st),
        PlaceOutcome::Placed(192)
    );
    assert_eq!(r.high(), 224);

    // Forget `b` ([64..128)) and `d` ([192..224)) without calling `free_range` yet.
    // `b` splits `a` and `c`, and `d` pins `high` at 224 (blocking headroom [224..256)).
    let rb = r.forget(b).unwrap();
    let rd = r.forget(d).unwrap();
    assert_eq!(r.pending_free_ranges(), [(64, 64), (192, 32)]);

    // Placing 128 samples cannot coalesce across `b` or lower `high` past `d`, so it must refuse.
    let incoming = ChunkCoord([1, 0, 0]);
    assert_eq!(
        r.place(incoming, 128, 1, focus, &mut ev, &mut st),
        PlaceOutcome::Refused { any_far: true }
    );
    assert!(ev.is_empty());

    // Placing 96 samples also refuses because neither `[0..64)` nor `[128..192)` holds 96.
    assert_eq!(
        r.place(incoming, 96, 1, focus, &mut ev, &mut st),
        PlaceOutcome::Refused { any_far: true }
    );
    assert!(ev.is_empty());

    // Once `d` is freed, `c` ([128..192)) + headroom ([192..256)) gives 128 samples cleanly.
    r.free_range((rd.start, rd.cap));
    assert_eq!(r.high(), 192);
    assert_eq!(
        r.place(incoming, 128, 1, focus, &mut ev, &mut st),
        PlaceOutcome::Placed(128)
    );
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].0, c);

    // Freeing `b` returns [64..128) cleanly and preserves the exact partition.
    r.free_range((rb.start, rb.cap));
    assert_eq!(r.pending_free_ranges(), []);
    assert_eq!(r.free_ranges(), [(64, 64)]);
    assert_eq!(r.high(), 256);
}

/// Checks that `r`'s placed ranges, pending-free ranges, free ranges and headroom form a
/// strictly disjoint exact partition of `[0..samples)` with no adjacent free runs and no free
/// run touching `high`.
fn assert_ranges_partition(r: &Ranges, samples: u32, step: usize) {
    let mut occupied: Vec<(u32, u32)> = r
        .placed_ranges()
        .map(|(_, (s, _, cap))| (s, cap))
        .filter(|&(_, cap)| cap > 0)
        .chain(r.pending_free_ranges())
        .collect();
    occupied.sort_unstable();
    let free = r.free_ranges();
    assert!(
        free.windows(2).all(|w| w[0].0 + w[0].1 < w[1].0),
        "step {step}: adjacent or overlapping free runs: {free:?}"
    );
    if let Some(&(s, l)) = free.last() {
        assert!(
            s + l < r.high(),
            "step {step}: free run touches high ({}): {free:?}",
            r.high()
        );
    }
    let mut all: Vec<(u32, u32)> = occupied.into_iter().chain(free.iter().copied()).collect();
    all.sort_unstable();
    let mut cursor = 0u32;
    for (s, l) in all {
        assert_eq!(s, cursor, "step {step}: gap or overlap before ({s}, {l})");
        cursor = s + l;
    }
    assert_eq!(
        cursor,
        r.high(),
        "step {step}: partition does not end at high"
    );
    assert!(r.high() <= samples, "step {step}: high exceeds samples");
    let free_sum: u64 = free.iter().map(|&(_, l)| u64::from(l)).sum();
    assert_eq!(
        r.free_samples(),
        free_sum,
        "step {step}: free_samples mismatch"
    );
}

/// 10 000-step deterministic property test interleaving `forget`, `place` (while forgotten
/// ranges remain unfreed), deferred `free_range` in mixed orders, and `release`: indexed and
/// linear scans match at every step, zero panics occur, and the buffer partition invariant holds.
#[test]
fn place_with_pending_forgotten_spans_never_panics_and_matches_linear_scan() {
    const SAMPLES: u32 = 4_096;
    let mut idx = Ranges::new(SAMPLES);
    let mut lin = Ranges::new(SAMPLES);
    lin.linear = true;
    let mut pending: Vec<(u32, u32)> = Vec::new();
    let mut st_idx = SyncStats::default();
    let mut st_lin = SyncStats::default();
    let mut seed = 0xCAFE_BABE_1234_5678u64;
    let mut rand = move |m: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % m
    };
    let mut placed_while_pending = 0u64;
    let mut evicted_while_pending = 0u64;
    let mut refused_while_pending = 0u64;

    for step in 0..10_000usize {
        let focus = ChunkCoord([(step / 50) as i32, 0, 0]);
        let action = rand(100);
        if action < 20 && !pending.is_empty() {
            // Drain one or all pending-free spans in random order.
            if rand(4) == 0 {
                for r in pending.drain(..) {
                    idx.free_range(r);
                    lin.free_range(r);
                }
            } else {
                let k = rand(pending.len() as u64) as usize;
                let r = pending.swap_remove(k);
                idx.free_range(r);
                lin.free_range(r);
            }
        } else if action < 42 {
            // Forget an existing placed chunk without freeing its span yet.
            let mut coords: Vec<ChunkCoord> = idx.placed_coords().collect();
            if !coords.is_empty() {
                coords.sort_unstable_by_key(|c| c.0);
                let c = coords[rand(coords.len() as u64) as usize];
                let ri = idx.forget(c);
                let rl = lin.forget(c);
                assert_eq!(ri, rl, "step {step}");
                if let Some(rel) = ri {
                    pending.push((rel.start, rel.cap));
                }
            }
        } else if action < 55 {
            // Release a placed chunk immediately.
            let mut coords: Vec<ChunkCoord> = idx.placed_coords().collect();
            if !coords.is_empty() {
                coords.sort_unstable_by_key(|c| c.0);
                let c = coords[rand(coords.len() as u64) as usize];
                assert_eq!(idx.release(c), lin.release(c), "step {step}");
            }
        } else {
            // Place a chunk (including large chunks that force multi-victim 1D windows).
            let c = ChunkCoord([
                focus.0[0] + rand(15) as i32 - 7,
                rand(3) as i32 - 1,
                rand(15) as i32 - 7,
            ]);
            if idx.get(c).is_some() {
                assert_eq!(idx.release(c), lin.release(c), "step {step}");
            }
            let n = if rand(5) == 0 {
                256 + rand(1_024) as u32
            } else {
                16 + rand(256) as u32
            };
            let d2 = c.distance2(focus);
            let mut ev_idx = Vec::new();
            let mut ev_lin = Vec::new();
            let oi = idx.place(c, n, d2, focus, &mut ev_idx, &mut st_idx);
            let ol = lin.place(c, n, d2, focus, &mut ev_lin, &mut st_lin);
            assert_eq!(oi, ol, "step {step}");
            assert_eq!(ev_idx, ev_lin, "step {step}");
            if !pending.is_empty() {
                match oi {
                    PlaceOutcome::Placed(_) => {
                        placed_while_pending += 1;
                        evicted_while_pending += ev_idx.len() as u64;
                    }
                    PlaceOutcome::Refused { .. } => refused_while_pending += 1,
                }
            }
        }

        assert_ranges_partition(&idx, SAMPLES, step);
        assert_eq!(idx.high(), lin.high(), "step {step}");
        assert_eq!(idx.free_ranges(), lin.free_ranges(), "step {step}");
        assert_eq!(
            idx.pending_free_ranges(),
            lin.pending_free_ranges(),
            "step {step}"
        );
    }

    for r in pending.drain(..) {
        idx.free_range(r);
        lin.free_range(r);
    }
    assert_ranges_partition(&idx, SAMPLES, 10_000);
    assert!(idx.pending_free_ranges().is_empty());
    assert!(
        placed_while_pending > 500 && evicted_while_pending > 100 && refused_while_pending > 50,
        "placed={placed_while_pending} evicted={evicted_while_pending} refused={refused_while_pending}"
    );
}
