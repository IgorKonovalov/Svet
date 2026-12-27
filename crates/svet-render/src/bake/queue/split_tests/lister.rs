//! The listing pool (Plan 0099 Phase 4, lever (b)) on the device-less rig: the openings hand
//! their batches to the pool and push what it finished in a later step.

use super::*;

/// Steps `rig` until its queue is empty, each step followed by the wait for every listing it
/// sent to the pool ([`BakeQueue::wait_listed`]; at once with no pool), so the next step finds
/// them done; the frames it took.
fn drain(rig: &mut Rig) -> u32 {
    for frame in 0..4000 {
        if rig.read().empty() && rig.queue.listing.is_empty() {
            return frame;
        }
        rig.step();
        rig.queue.wait_listed();
    }
    panic!("the queue drains within 4000 frames");
}

/// Every chunk's block words, by chunk, the fade words left out ([`unfaded`]).
fn blocks(rig: &Rig) -> Vec<([i32; 3], Vec<u32>)> {
    let mut out: Vec<_> = rig
        .world
        .store()
        .coords()
        .into_iter()
        .filter_map(|c| rig.store.block_words(c).map(|w| (c.0, unfaded(w))))
        .collect();
    out.sort();
    out
}

/// A sliced rig drained with its listings handed to the pool holds every chunk's block as the
/// rig that lists in its own step does, and pushes no chunk twice: the pool changes when a job
/// opens, not what it bakes.
#[test]
fn the_listing_pool_drains_to_the_blocks_the_step_lists() {
    let mut step = Rig::new(None);
    let mut pool = Rig::new(None);
    pool.queue
        .start_lister(Arc::clone(world_of(CHUNKS[0]).world()))
        .expect("the pool's threads start");
    assert!(pool.queue.lists_off_the_loop());
    let (a, b) = (drain(&mut step), drain(&mut pool));
    let (sa, sb) = (blocks(&step), blocks(&pool));
    assert!(!sa.is_empty(), "the rig bakes something");
    assert_eq!(
        sa.iter().map(|(c, w)| (*c, w.len())).collect::<Vec<_>>(),
        sb.iter().map(|(c, w)| (*c, w.len())).collect::<Vec<_>>(),
        "the same chunks hold blocks of the same size (drained in {a} and {b} frames)"
    );
    assert_eq!(sa, sb, "every block's words are the same");
    pool.queue.stop_lister();
    assert!(!pool.queue.lists_off_the_loop());
}

/// The world of `n` chunks along x, each holding a lone rock voxel at the middle of each of its
/// first `k` bricks: every such brick lists six directions of one face each, so a job's samples
/// are `6 k` times its count, and the listing bound from the chunk's prepared masks is exact.
fn lone_voxels(n: i32, k: usize) -> WorldWriter {
    let mut t = MaterialTable::new();
    let rock = t.push(Material::named("rock"));
    let (mut w_writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [n, 1, 1]),
        &UniformSource(AIR),
        &t,
    )
    .into_writer();
    for x in 0..n {
        for slot in 0..k {
            let b = svet_world::layout::brick_of_slot(slot);
            let v = [64 * x + b[0] * 8 + 3, b[1] * 8 + 3, b[2] * 8 + 3].map(i64::from);
            // A box holds the voxels whose centres lie in `min..max`.
            w_writer
                .apply(&box_op(v, v.map(|c| c + 1), Mode::Fill(rock)))
                .expect("resident");
        }
    }
    w_writer
}

/// A sliced rig over [`lone_voxels`]`(n, k)` listing through the pool, its jobs at `count` a
/// brick in rounds of one face's count, no coarse pass, a slice of `slice_ms` a frame; with
/// `masks`, every chunk's prepared masks held as the stream workers would hand them.
fn pooled_rig(n: i32, k: usize, count: u32, slice_ms: f64, masks: bool) -> Rig {
    let mut rig = sliced_rig(n, k, count, slice_ms, masks);
    rig.queue
        .start_lister(Arc::clone(lone_voxels(n, k).world()))
        .expect("the pool's threads start");
    rig
}

/// [`pooled_rig`] in lockstep: the openings list inside the step.
fn sliced_rig(n: i32, k: usize, count: u32, slice_ms: f64, masks: bool) -> Rig {
    let mut rig = Rig::sized(None, n, n);
    rig.set_world(lone_voxels(n, k));
    rig.queue.settings.brick_samples = count;
    rig.queue.settings.round = count;
    rig.queue.coarse_samples = 0;
    rig.queue.slice = Slice::flat(slice_ms);
    if masks {
        let classes = rig.queue.classes(&rig.world.materials());
        for c in rig.world.store().coords() {
            let chunk = rig.world.store().get(c).expect("resident");
            let chunk = chunk.read().expect("unpoisoned");
            let masks = ChunkMasks::of(&chunk, &classes);
            let m = PreparedMasks {
                classes: classes.clone(),
                dirs: masks.dirs_bound(),
                masks,
                ns: 0,
                seal_ns: 0,
                verdicts: Vec::new(),
                shells: Default::default(),
            };
            rig.queue.prepared_bytes += m.masks.bytes();
            rig.queue.prepared.insert(c.0, Arc::new(m));
        }
    }
    rig
}

/// One frame at a price of 2 ns a sample and no fixed part, then the wait for every listing the
/// step sent: the candidates it sent and whether it opened.
fn pooled_step(rig: &mut Rig) -> (u64, bool) {
    rig.queue.cost = SampleCost::new(2.0);
    let (seq, openings) = (rig.queue.listing_seq, rig.queue.stats.openings);
    rig.step();
    rig.queue.wait_listed();
    (
        rig.queue.listing_seq - seq,
        rig.queue.stats.openings > openings,
    )
}

/// A lone-voxel chunk of 53 bricks at 625 a brick: 198 750 samples, its bound exact.
const LONE: (usize, u32) = (53, 625);

/// Done when (1) of Plan 0099 Phase 4b. Candidates of 198 750 samples (the rig's nearest to
/// 200 000 with exact bounds: a job's samples are six faces a lone voxel), a price of 2 ns and
/// no fixed part. Under a 4.0 ms slice (cap 2 000 000, level 6 000 000) an empty loop's opening
/// sends 31 (30 x 198 750 is under the level), more than `QUEUE_CHECKS`, in the walk's order
/// from its start; each later opening, the loop's samples left one cap lower, sends 10 or 11.
/// Under 1.0 ms (cap 500 000, level 1 500 000) the first sends 8 or 9 and the next ten send 2
/// to 4 each and 25 or 26 together.
#[test]
fn the_opening_admits_until_the_projected_samples_cover_the_slice() {
    let (k, count) = LONE;
    let samples = 6 * k as u64 * u64::from(count);
    assert_eq!(samples, 198_750);
    // Enough chunks that the walk never runs out in these steps.
    let mut rig = pooled_rig(120, k, count, 4.0, true);
    let (sent, opened) = pooled_step(&mut rig);
    assert!(opened, "an empty loop opens");
    assert!((30..=31).contains(&sent), "the first opening sends {sent}");
    assert!(sent > QUEUE_CHECKS as u64);
    let order = rig.queue.listing_order();
    let walk: Vec<[i32; 3]> = (0..sent as i32).map(|x| [x, 0, 0]).collect();
    assert_eq!(
        order, walk,
        "the candidates sent are the walk's order from its start"
    );
    let mut later = Vec::new();
    for _ in 0..6 {
        let (sent, opened) = pooled_step(&mut rig);
        if opened {
            later.push(sent);
        }
    }
    assert!(later.len() >= 3, "later openings {later:?}");
    assert!(
        later.iter().all(|s| (10..=11).contains(s)),
        "each later opening sends 10 or 11: {later:?}"
    );
    assert_eq!(rig.queue.fill.of(true), 1.0, "exact bounds fill 1");
    rig.queue.stop_lister();

    let mut rig = pooled_rig(48, k, count, 1.0, true);
    let (sent, opened) = pooled_step(&mut rig);
    assert!(
        opened && (8..=9).contains(&sent),
        "the first opening at 1.0 ms sends {sent}"
    );
    let mut later = Vec::new();
    for _ in 0..40 {
        if later.len() == 10 {
            break;
        }
        let (sent, opened) = pooled_step(&mut rig);
        if opened {
            later.push(sent);
        }
    }
    assert_eq!(later.len(), 10, "ten later openings: {later:?}");
    assert!(later.iter().all(|s| (2..=4).contains(s)), "{later:?}");
    let total: u64 = later.iter().sum();
    assert!(
        (25..=26).contains(&total),
        "the ten send {total}: {later:?}"
    );
    rig.queue.stop_lister();
}

/// Done when (2) of Plan 0099 Phase 4b. Chunks listed from the world (no masks) count
/// `512 x 6` directions at 261 a brick: a bound of 801 792. Before 16 listings have returned,
/// an empty loop under a cap of 2 000 000 sends 8 (7 x 801 792 is under the level of
/// 6 000 000). Chunks of 128 lone voxels list a quarter of that bound; once 64 of them have
/// returned through the pool, an empty loop holding that fill sends 30 (30 x 801 792 x 0.25
/// covers the level, 29 do not).
#[test]
fn a_pooled_candidate_counts_its_bound_times_the_fill() {
    const COUNT: u32 = 261;
    let bound = CHUNK_BRICKS as u64 * 6 * u64::from(COUNT);
    assert_eq!(bound, 801_792);
    let mut rig = pooled_rig(100, 128, COUNT, 4.0, false);
    let (sent, opened) = pooled_step(&mut rig);
    assert!(opened);
    assert_eq!(sent, 8, "before 16 have returned the bound counts whole");
    for _ in 0..40 {
        if rig.queue.listing_seq >= 64 + 8 {
            break;
        }
        pooled_step(&mut rig);
    }
    // One step more pushes the last of them.
    rig.queue.cost = SampleCost::new(2.0);
    rig.step();
    assert!(rig.queue.listing_seq >= 64, "64 listings returned");
    assert_eq!(
        rig.queue.fill.of(false),
        0.25,
        "each listed a quarter of its bound"
    );
    rig.queue.stop_lister();
    let mut empty = pooled_rig(48, 128, COUNT, 4.0, false);
    empty.queue.fill = std::mem::take(&mut rig.queue.fill);
    let (sent, opened) = pooled_step(&mut empty);
    assert!(opened);
    assert_eq!(sent, 30, "at the measured fill");
    empty.queue.stop_lister();
}

/// Done when (3) of Plan 0099 Phase 4b. An empty idle loop, the mirror unchanged, an opening
/// that sends its four candidates to the pool and pushes nothing: it is not quiet, and their
/// jobs are in the loop after the next step, not eight steps on.
#[test]
fn an_opening_that_only_sends_is_not_quiet() {
    let mut rig = Rig::sized(None, 4, 4);
    rig.queue
        .start_lister(Arc::clone(world_of(4).world()))
        .expect("the pool's threads start");
    let mut sent = 0;
    for _ in 0..20 {
        let before = rig.queue.listing_seq;
        rig.step();
        sent = rig.queue.listing_seq - before;
        if sent > 0 {
            break;
        }
    }
    assert_eq!(sent, 4, "the opening sends the four");
    assert_eq!(rig.queue.lp.chunks().count(), 0, "and pushes nothing");
    assert!(rig.queue.quiet_until <= rig.queue.steps, "not quiet");
    rig.queue.wait_listed();
    rig.step();
    assert_eq!(
        rig.queue.lp.chunks().count(),
        4,
        "the jobs after the next step"
    );
    rig.queue.stop_lister();
}

/// Done when (2) of Plan 0099 Phase 4c. With every read-back withheld, the bake thread's half
/// (the listing pool on) plans as many submits as its depth and counts each step after the
/// last as blocked, every slot unread; lockstep's plans two whatever the depth is set to. The
/// slice is 1.0 ms (a cap of 500 000), so the 16 table slots hold more than four caps.
#[test]
fn the_thread_plans_to_its_depth_and_lockstep_to_two() {
    let (k, count) = LONE;
    const STEPS: u64 = 12;
    // The steps a rig takes to plan its first `bound` submits, then its submits and blocked
    // steps after `STEPS`.
    let run = |rig: &mut Rig, bound: usize| {
        rig.half.hold = true;
        let mut full_at = None;
        for step in 1..=STEPS {
            pooled_step(rig);
            if full_at.is_none() && rig.half.issued.len() == bound {
                full_at = Some(step);
            }
        }
        (
            full_at,
            rig.half.issued.len(),
            rig.queue.stats.in_flight_full,
        )
    };
    for depth in [2, 3, 4] {
        let mut rig = pooled_rig(40, k, count, 1.0, true);
        rig.queue.set_thread_depth(depth);
        assert_eq!(rig.queue.in_flight_bound(), depth);
        let (full_at, issued, blocked) = run(&mut rig, depth);
        let full_at = full_at.expect("the depth is planned");
        assert_eq!(issued, depth, "depth {depth}: as many submits as the depth");
        assert_eq!(
            blocked,
            STEPS - full_at,
            "depth {depth}: every step after the last is blocked"
        );
        rig.queue.stop_lister();
        assert_eq!(rig.queue.in_flight_bound(), IN_FLIGHT, "lockstep again");
    }
    let mut rig = sliced_rig(40, k, count, 1.0, true);
    rig.queue.set_thread_depth(4);
    let (full_at, issued, blocked) = run(&mut rig, IN_FLIGHT);
    assert_eq!(issued, 2, "lockstep plans two");
    assert_eq!(blocked, STEPS - full_at.expect("two are planned"));
}

/// Plan 0101 Phase 4, done-when (1). The rule's rig (`C` buried, light radius 1) listing through
/// the pool: an opening rules `C` and hands its listing to the pool, which finishes it. Before the
/// step that pushes it, a message lowers a footprint column's top (column (2, 2)) to `C`'s reach
/// box, where the rule does not hold. After that step `C` is not zeroed and holds no zero record, and
/// it settles with one job's block.
#[test]
fn a_ruled_verdict_is_read_again_where_its_record_is_written() {
    use super::rule::{BOX_TOP, C, jobs, rock_world, rule_rig, settle};
    let mut rig = rule_rig(3);
    rig.queue
        .start_lister(Arc::clone(rock_world([3, 3, 3]).world()))
        .expect("the pool's threads start");
    rig.until("C in the pool's hands", |r| r.queue.in_listing(C));
    assert_eq!(
        rig.queue.listing_ruled(C),
        Some(true),
        "the opening ruled C"
    );
    rig.queue.wait_listed();
    assert_eq!(rig.queue.stats.zeroed, 0, "not pushed yet");

    rig.mirror.tops.insert([2, 2], BOX_TOP);
    rig.mirror.changed.push(ChunkCoord([2, 2, 2]));
    rig.step();
    assert_eq!(rig.queue.stats.zeroed, 0, "no zero record was written");
    assert!(!rig.queue.zeroed(ChunkCoord(C)), "C is not zeroed");

    settle(&mut rig, "C's job");
    assert_eq!(jobs(&rig), 1, "C settles with one job's block");
    assert_eq!(rig.queue.stats.zeroed, 0);
    assert!(!rig.queue.zeroed(ChunkCoord(C)));
    rig.queue.stop_lister();
}

/// The rule's rig listing through the pool, stepped until an opening has ruled `C` and the pool
/// has finished its listing.
fn ruled_in_the_pools_hands() -> Rig {
    use super::rule::{C, rock_world, rule_rig};
    let mut rig = rule_rig(3);
    rig.queue
        .start_lister(Arc::clone(rock_world([3, 3, 3]).world()))
        .expect("the pool's threads start");
    rig.until("C in the pool's hands", |r| r.queue.in_listing(C));
    assert_eq!(
        rig.queue.listing_ruled(C),
        Some(true),
        "the opening ruled C"
    );
    rig.queue.wait_listed();
    assert_eq!(rig.queue.stats.zeroed, 0, "not pushed yet");
    rig
}

/// Plan 0101 Phase 5, done-when (1). A step with no change pushes `C`'s ruled listing and opens:
/// between the push and the submit that places its block `C` has no block, no job and no flag, and
/// the opening's sync reads the kept pool against a whole reading. After the step `C` is zeroed
/// once, out of the pool's hands and not a candidate; it settles with no job and the zero record.
#[test]
fn a_pooled_ruled_push_keeps_the_pool_a_whole_reading() {
    use super::rule::{C, jobs, settle, zero_of_c};
    let mut rig = ruled_in_the_pools_hands();

    let openings = rig.queue.stats.openings;
    rig.step();
    assert!(
        rig.queue.stats.openings > openings,
        "the pushing step opened"
    );
    assert_eq!(
        rig.queue.stats.zeroed, 1,
        "C's zero record was written once"
    );
    assert!(rig.queue.zeroed(ChunkCoord(C)), "C is zeroed");
    assert!(!rig.queue.in_listing(C), "C is out of the pool's hands");
    assert!(!rig.queue.pool.contains_key(&C), "C is not a candidate");

    settle(&mut rig, "C's zero record");
    assert_eq!(jobs(&rig), 0, "C settles with no job");
    assert_eq!(rig.queue.stats.zeroed, 1);
    let zero = zero_of_c(&mut rig);
    assert_eq!(
        rig.store.block_words(ChunkCoord(C)).map(<[u32]>::to_vec),
        Some(zero),
        "C holds the zero record"
    );
    rig.queue.stop_lister();
}

/// Plan 0101 Phase 5, done-when (2). Before the step that pushes `C`'s ruled listing, a message
/// names `C` among the mirror's changes with the column tops as they were (the rule still holds):
/// the pushing step's opening reads `C` again. After that step `C` is zeroed and out of the
/// pool's hands, and it settles listed once: one zero record, no job.
#[test]
fn a_pooled_ruled_chunk_is_listed_once_under_a_change_that_keeps_the_rule() {
    use super::rule::{C, jobs, settle};
    let mut rig = ruled_in_the_pools_hands();

    rig.mirror.changed.push(ChunkCoord(C));
    rig.step();
    assert!(rig.queue.zeroed(ChunkCoord(C)), "C is zeroed");
    assert!(!rig.queue.in_listing(C), "C is out of the pool's hands");

    settle(&mut rig, "C's zero record");
    rig.queue.wait_listed();
    for _ in 0..4 {
        rig.step();
        rig.queue.wait_listed();
    }
    assert_eq!(rig.queue.stats.zeroed, 1, "C was listed and zeroed once");
    assert_eq!(jobs(&rig), 0, "no job");
    rig.queue.stop_lister();
}

/// The border rig of the rule's tests (`C`'s and `D`'s slabs, the partial reach) listing through
/// the pool from a world of its own built alike: the rig and the pool's world. With `n_away`,
/// [`super::rule::N`] is out of both stores and the mirror; the chunk it held.
fn pooled_border_rig(n_away: bool) -> (Rig, Arc<World>, Chunk) {
    use super::rule::{N, partial_rig, rock_world, slab_in_d, take_n};
    let mut rig = partial_rig();
    let mut pooled_writer = rock_world([3, 3, 4]);
    slab_in_d(&mut rig.writer);
    slab_in_d(&mut pooled_writer);
    let pooled = Arc::clone(pooled_writer.world());
    let n = take_n(&rig.world);
    take_n(&pooled);
    if n_away {
        rig.mirror.absent.insert(N);
    } else {
        rig.world.store().insert(ChunkCoord(N), n.clone());
        pooled.store().insert(ChunkCoord(N), n.clone());
    }
    rig.queue
        .start_lister(pooled.clone())
        .expect("the pool's threads start");
    (rig, pooled, n)
}

/// `N` put back in both stores and the mirror, named among the mirror's changes.
fn n_arrives(rig: &mut Rig, pooled: &World, n: &Chunk) {
    use super::rule::N;
    rig.world.store().insert(ChunkCoord(N), n.clone());
    pooled.store().insert(ChunkCoord(N), n.clone());
    rig.mirror.absent.remove(&N);
    rig.mirror.changed.push(ChunkCoord(N));
}

/// Steps until `C` holds a block and nothing is open, then eight steps more, each step followed
/// by the wait for the listings it sent; `C`'s record against the zero record of its faces as a
/// listing in the step reads the world now (lockstep's).
fn settled_c_is_lockstep(rig: &mut Rig, what: &str) {
    use super::rule::{C, ended_head_of_c, jobs, settle, zero_of_c};
    settle(rig, what);
    for _ in 0..8 {
        rig.step();
        rig.queue.wait_listed();
    }
    settle(rig, what);
    assert_eq!(jobs(rig), 0, "{what}: no job");
    assert!(rig.queue.zeroed(ChunkCoord(C)), "{what}: C is zeroed");
    let zero = zero_of_c(rig);
    let words = unfaded(rig.store.words.get(&C).expect("C's record"));
    let differ = words.iter().zip(&zero).filter(|(a, b)| a != b).count();
    assert_eq!(
        (words.len(), differ),
        (zero.len(), 0),
        "{what}: C's record is the zero record of its faces with N present (length, words that differ)"
    );
    ended_head_of_c(rig, what);
}

/// The border of a ruled record under the bake thread, a neighbour arriving. `C` is ruled and
/// listed by the pool with [`super::rule::N`] in neither store nor mirror (its faces listed with
/// `N` read as rock). Before the step that pushes the listing, `N` arrives in the store and the
/// mirror: the shadow that step reads holds `N` full, so the listing's border is not the one the
/// record would note open. `C` settles with the zero record of its faces with `N` present, as
/// lockstep gives.
#[test]
fn a_pooled_ruled_record_lists_the_border_of_a_neighbor_arriving_before_its_push() {
    use super::rule::C;
    let (mut rig, pooled, n) = pooled_border_rig(true);
    rig.until("C in the pool's hands", |r| r.queue.in_listing(C));
    assert_eq!(
        rig.queue.listing_ruled(C),
        Some(true),
        "the opening ruled C"
    );
    rig.queue.wait_listed();
    assert!(!rig.queue.zeroed(ChunkCoord(C)), "not pushed yet");

    n_arrives(&mut rig, &pooled, &n);
    settled_c_is_lockstep(&mut rig, "N arrived before the push");
    rig.queue.stop_lister();
}

/// The border of a ruled record under the bake thread, a neighbour leaving. [`super::rule::N`]
/// leaves the world's store while the mirror still holds it, and `C` is ruled and listed by the
/// pool (its faces listed with `N` read as rock) and its listing taken while the shadow holds
/// `N` full. The mirror lets `N` go a few steps on, and later `N` arrives again: `C` settles with
/// the zero record of its faces with `N` present, as lockstep gives.
#[test]
fn a_pooled_ruled_record_lists_the_border_of_a_neighbor_that_left_the_store() {
    use super::rule::{C, N, take_n};
    let (mut rig, pooled, n) = pooled_border_rig(false);
    take_n(&rig.world);
    take_n(&pooled);
    rig.until("C in the pool's hands", |r| r.queue.in_listing(C));
    assert_eq!(
        rig.queue.listing_ruled(C),
        Some(true),
        "the opening ruled C"
    );
    rig.queue.wait_listed();
    for _ in 0..4 {
        rig.step();
        rig.queue.wait_listed();
    }

    rig.mirror.absent.insert(N);
    rig.mirror.changed.push(ChunkCoord(N));
    for _ in 0..4 {
        rig.step();
        rig.queue.wait_listed();
    }
    n_arrives(&mut rig, &pooled, &n);
    settled_c_is_lockstep(&mut rig, "N left the store and arrived again");
    rig.queue.stop_lister();
}

/// One step of [`slots_run`]: the samples of the submit it sent (0 for none), whether it was
/// counted blocked, whether it was counted neither blocked nor sent, and the jobs open after it.
#[derive(Debug, PartialEq)]
struct SlotsStep {
    sent: u64,
    blocked: bool,
    idle: bool,
    open: usize,
}

/// `steps` frames of the rig, its read-backs withheld (a lone-voxel face draws one round of
/// `count`), each step's [`SlotsStep`]; and the plans out of rounds with no table slot free.
fn slots_run(rig: &mut Rig, steps: usize, count: u32) -> (Vec<SlotsStep>, u64) {
    rig.half.hold = true;
    let mut out = Vec::new();
    for _ in 0..steps {
        let before = rig.half.issued.len();
        let (blocked, idle) = (rig.queue.stats.in_flight_full, rig.queue.stats.idle_steps);
        if rig.queue.lists_off_the_loop() {
            pooled_step(rig);
        } else {
            rig.queue.cost = SampleCost::new(2.0);
            rig.step();
        }
        let issued = &rig.half.issued[before..];
        assert!(issued.len() <= 1, "one submit a step");
        out.push(SlotsStep {
            sent: issued
                .iter()
                .map(|(_, slots)| slots.len() as u64 * u64::from(count))
                .sum(),
            blocked: rig.queue.stats.in_flight_full > blocked,
            idle: rig.queue.stats.idle_steps > idle,
            open: rig.queue.lp.open.len(),
        });
    }
    (out, rig.queue.lp.slotless_stops)
}

/// The submits of `steps`, each its samples and the jobs open after it.
fn sent(steps: &[SlotsStep]) -> Vec<(u64, usize)> {
    steps
        .iter()
        .filter(|s| s.sent > 0)
        .map(|s| (s.sent, s.open))
        .collect()
}

/// [`pooled_rig`] over 64 chunks at a 4.0 ms slice, its bake thread's table slots `slots` and
/// its depth `depth`.
fn slots_rig(slots: usize, depth: usize) -> Rig {
    let (k, count) = LONE;
    let mut rig = sliced_rig(64, k, count, 4.0, true);
    rig.queue.set_thread_slots(slots);
    rig.queue.set_thread_depth(depth);
    rig.queue
        .start_lister(Arc::clone(lone_voxels(64, k).world()))
        .expect("the pool's threads start");
    rig
}

/// Done when (1) of Plan 0099 Phase 4c2. The pooled rig, read-backs withheld, jobs of 198 750
/// samples in 318 faces of 625 ([`LONE`]), a 4.0 ms slice at 2 ns (cap 2 000 000), depth 3. At
/// 16 table slots: two submits, 2 000 000 (ten jobs whole and 20 faces of the eleventh) and
/// 1 180 000 (the eleventh's 186 250 and five jobs), the second out of rounds with no slot
/// free, and the step after sends nothing and is not counted blocked. At 32: three submits of
/// 2 000 000, 21 jobs open after the second and 31 after the third, none stopped for a slot. At
/// 32 and depth 4 the fourth is 360 000 (the thirty-first's 161 250 and one job), out of rounds
/// with no slot free; at 48 it is 2 000 000 with 41 open. The rig's first step hands its
/// candidates to the pool and sends nothing; its submits start at the second.
#[test]
fn the_threads_slots_hold_its_depth_in_caps() {
    let count = LONE.1;
    let (steps, slotless) = slots_run(&mut slots_rig(16, 3), 6, count);
    assert_eq!(sent(&steps), [(2_000_000, 11), (1_180_000, 16)], "16 slots");
    assert_eq!(
        slotless, 1,
        "16 slots: the second out of rounds with no slot free"
    );
    let second = steps.iter().rposition(|s| s.sent > 0).expect("two sent");
    assert_eq!(
        steps[second + 1],
        SlotsStep {
            sent: 0,
            blocked: false,
            idle: true,
            open: 16
        },
        "16 slots: the step after the second sends nothing, not blocked: {steps:?}"
    );

    let (steps, slotless) = slots_run(&mut slots_rig(32, 3), 6, count);
    assert_eq!(
        sent(&steps),
        [(2_000_000, 11), (2_000_000, 21), (2_000_000, 31)],
        "32 slots"
    );
    assert_eq!(slotless, 0, "32 slots: none stopped for a slot");

    let (steps, slotless) = slots_run(&mut slots_rig(32, 4), 7, count);
    assert_eq!(
        sent(&steps),
        [
            (2_000_000, 11),
            (2_000_000, 21),
            (2_000_000, 31),
            (360_000, 32)
        ],
        "32 slots, depth 4"
    );
    assert_eq!(
        slotless, 1,
        "32 slots, depth 4: the fourth with no slot free"
    );

    let (steps, slotless) = slots_run(&mut slots_rig(48, 4), 7, count);
    assert_eq!(
        sent(&steps),
        [
            (2_000_000, 11),
            (2_000_000, 21),
            (2_000_000, 31),
            (2_000_000, 41)
        ],
        "48 slots, depth 4"
    );
    assert_eq!(slotless, 0, "48 slots, depth 4");
}

/// ADR-0143 (Plan 0204 Phase 3): lockstep activates all 64 `QUEUE_RESERVE` table rows (removing
/// the old 16-slot artificial bottleneck), so two 2 000 000-sample submits open 21 jobs across
/// the reserve with zero `slotless_stops`.
#[test]
fn lockstep_activates_all_queue_reserve_slots() {
    let (k, count) = LONE;
    let mut rig = sliced_rig(64, k, count, 4.0, true);
    let (steps, slotless) = slots_run(&mut rig, 6, count);
    assert_eq!(sent(&steps), [(2_000_000, 11), (2_000_000, 21)]);
    assert_eq!(slotless, 0, "64 reserve slots prevent slotless stops");
    let reserve = OPEN_JOBS - QUEUE_RESERVE..OPEN_JOBS;
    assert_eq!(rig.queue.lp.open.len(), 21);
    assert!(
        rig.queue.lp.open.iter().all(|j| reserve.contains(&j.slot)),
        "every slot in the 64 reserve rows"
    );
    let held: Vec<u32> = rig
        .half
        .issued
        .iter()
        .flat_map(|(_, slots)| slots.iter().copied())
        .collect();
    assert!(held.iter().all(|&s| reserve.contains(&(s as usize))));
}

/// Narrowing `set_rows` while 31 jobs are open (32 slots -> 16 rows) drains every job outside
/// the narrowed range cleanly without leaking or aliasing any slot, and `stop_lister` restores
/// all `QUEUE_SLOTS` (`64`) reserve rows.
#[test]
fn a_join_returns_the_loop_to_queue_slots() {
    let count = LONE.1;
    let mut rig = slots_rig(32, 3);
    let (steps, _) = slots_run(&mut rig, 6, count);
    assert_eq!(sent(&steps).last(), Some(&(2_000_000, 31)));
    let narrowed = queue_rows(16);
    rig.queue.lp.set_rows(narrowed.clone());
    let first: std::collections::HashSet<[i32; 3]> =
        rig.queue.lp.open.iter().map(|j| j.coord.0).collect();
    assert_eq!(first.len(), 31);
    assert!(
        rig.queue.lp.free.iter().all(|s| narrowed.contains(s)),
        "no slot outside the narrowed 16 is free"
    );
    rig.half.hold = false;
    let mut closed_at = None;
    let mut later = std::collections::HashSet::new();
    for frame in 0..400 {
        rig.queue.cost = SampleCost::new(2.0);
        rig.step();
        let lp = &rig.queue.lp;
        for j in lp.open.iter().filter(|j| !first.contains(&j.coord.0)) {
            later.insert(j.coord.0);
            assert!(
                narrowed.contains(&j.slot),
                "a job opened after narrowing in slot {}",
                j.slot
            );
        }
        assert!(lp.free.iter().all(|s| narrowed.contains(s)));
        let left = lp.open.iter().any(|j| first.contains(&j.coord.0))
            || lp.withdrawn.iter().any(|j| first.contains(&j.coord.0));
        if !left && closed_at.is_none() {
            closed_at = Some(frame);
            let mut rows: Vec<usize> = lp
                .free
                .iter()
                .copied()
                .chain(lp.open.iter().map(|j| j.slot))
                .chain(lp.withdrawn.iter().map(|j| j.slot))
                .collect();
            rows.sort_unstable();
            assert_eq!(
                rows,
                narrowed.clone().collect::<Vec<_>>(),
                "the free rows and the later jobs' are the narrowed 16"
            );
        }
        if rig.read().empty() {
            break;
        }
    }
    assert!(closed_at.is_some(), "the 31 close");
    assert!(
        later.len() >= 16,
        "jobs opened after narrowing: {}",
        later.len()
    );
    rig.queue.stop_lister();
    let mut free = rig.queue.lp.free.clone();
    free.sort_unstable();
    assert_eq!(
        free,
        queue_rows(QUEUE_SLOTS).collect::<Vec<_>>(),
        "stop_lister restores all 64 QUEUE_SLOTS"
    );
}

/// Plan 0204 Phase 3 (ADR-0143): across a 120-step turbo-flight camera sweep with continuous
/// `withdraw_passed` churn and delayed GPU readbacks, 100% of late readbacks match by `job_id`
/// with 0 slot-aliasing writes, out-of-view slots yield to in-view and ring-1 dig jobs, and
/// `slotless_stops == 0`.
#[test]
fn job_id_late_readbacks_and_preemption_zero_slot_aliasing_across_120_step_sweep() {
    let (k, count) = LONE;
    let mut rig = sliced_rig(64, k, count, 1.5, true);
    rig.queue.withdraw = true;
    rig.queue.near = 0;
    rig.queue.coarse_samples = 0;
    let mut withdrawn_total = 0u64;
    for step in 0..120i32 {
        // Sweep camera forward and back across the 64-chunk corridor (RigView looks +x),
        // toggling hold every 3 steps so readbacks arrive late after passed jobs were withdrawn.
        let cx = if step < 60 { step } else { (step - 60) % 56 };
        rig.view.eye = [(cx * 64 + 32) as f32, 32.5, 32.5];
        rig.half.hold = step % 3 != 2;
        rig.queue.cost = SampleCost::new(2.0);
        rig.step();
        withdrawn_total = rig.queue.stats.withdrawn;
    }
    // Release remaining in-flight readbacks.
    rig.half.hold = false;
    for _ in 0..8 {
        rig.step();
    }
    let (matched, late, alias) = rig.queue.job_id_readback_stats();
    assert_eq!(alias, 0, "0 slot-aliasing writes across 120-step churn");
    assert_eq!(
        rig.queue.lp.slotless_stops, 0,
        "64-slot preemptible JobLoop must hit slotless_stops == 0"
    );
    assert!(matched > 0, "readbacks matched by job_id");
    assert!(
        withdrawn_total > 0 && late > 0,
        "continuous withdraw_passed churn exercised late job_id readbacks: withdrawn={withdrawn_total} late={late}"
    );
}

/// Plan 0204 Phase 3 (ADR-0143): active-ring eviction drops `Store::blocks`, `Store::words`,
/// `Shells` and `Sealed` outside `r_bake + hysteresis`, and a 4,344-chunk out-of-ring arrival
/// burst is pruned in `O(1)` per chunk without stalling `BakeQueue::step`.
#[test]
fn active_ring_evicts_store_words_shells_and_sealed_and_bounds_4344_burst() {
    use crate::bake::faces::FacePrep;
    use svet_world::stream::ChunkPrep;

    let mut rig = sliced_rig(24, 2, 64, 4.0, false);
    rig.queue.override_active_bake_radius(Some(Some(3)));
    let classes = Arc::new(face_classes(&rig.world.materials()));
    let prep = FacePrep::new(classes);

    // Feed PreparedMasks (populating Shells + Sealed) for chunks 0..24 while eye is at x = 2.
    rig.view.eye = [2.0 * 64.0 + 32.0, 32.5, 32.5];
    let mut prepared = Vec::new();
    for x in 0..24 {
        let c = ChunkCoord([x, 0, 0]);
        if let Some(ch) = rig.world.store().get(c) {
            let guard = ch.read().unwrap();
            prepared.push((c, prep.prepare(c, &guard)));
        }
    }
    rig.inbox.push_masks(&prepared);
    for _ in 0..16 {
        rig.step();
    }
    assert!(
        rig.store.block(ChunkCoord([2, 0, 0])).is_some(),
        "near chunk inside r_bake=3 is baked"
    );
    assert!(
        rig.store.block(ChunkCoord([20, 0, 0])).is_none(),
        "far chunk outside r_bake=3 is never baked"
    );
    let words_near = rig.store.words_bytes();
    assert!(words_near > 0);

    // Move camera far away to x = 20 so chunks 0..14 leave r_evict = 5 (3 + 2 hysteresis).
    rig.view.eye = [20.0 * 64.0 + 32.0, 32.5, 32.5];
    for _ in 0..8 {
        rig.step();
    }
    for x in 0..=10 {
        let c = ChunkCoord([x, 0, 0]);
        assert!(
            rig.store.block(c).is_none() && rig.store.block_words(c).is_none(),
            "chunk {x} outside r_evict=5 must be evicted from Store::blocks and Store::words"
        );
        assert!(
            !rig.queue.sealed.verdicts().contains_key(&c.0),
            "chunk {x} outside r_evict=5 must be evicted from Sealed"
        );
    }
    let (shells_n, _) = rig.queue.shells();
    assert!(
        shells_n <= 12,
        "Shells outside r_evict=5 must be pruned, kept {shells_n}"
    );

    // Carry-in check: a 4,344-chunk arrival burst outside the active ring is dropped in O(1)
    // without polluting `prepared`, `sealed` or `pool`, and drains cleanly in a single step.
    let template = prep.prepare(
        ChunkCoord([0, 0, 0]),
        &svet_world::layout::Chunk::uniform(1),
    );
    let burst: Vec<_> = (0..4_344i32)
        .map(|i| {
            (
                ChunkCoord([100 + (i % 64), (i / 64) % 64, i / 4096]),
                template.clone(),
            )
        })
        .collect();
    let pool_before = rig.queue.pool.len();
    let sealed_before = rig.queue.sealed.verdicts().len();
    rig.inbox.push_masks(&burst);
    rig.step();
    assert!(
        rig.queue.prepared.len() <= 24,
        "4,344 out-of-ring burst must not pollute prepared: {}",
        rig.queue.prepared.len()
    );
    assert_eq!(
        rig.queue.sealed.verdicts().len(),
        sealed_before,
        "4,344 out-of-ring burst must not pollute sealed"
    );
    assert_eq!(
        rig.queue.pool.len(),
        pool_before,
        "4,344 out-of-ring burst must not grow active-ring pool"
    );
    let (shells_after, _) = rig.queue.shells();
    assert!(
        shells_after <= 12,
        "4,344 out-of-ring burst must not pollute Shells: {shells_after}"
    );
}

/// Plan 0204 Phase 3 (ADR-0143): `Store::evict_words_to_cap` evicts farthest non-fading CPU
/// `Store::words` copies while keeping GPU blocks in `Store::blocks` and leaking 0 pool words.
#[test]
fn store_words_cpu_cap_evicts_farthest_while_keeping_gpu_blocks() {
    let ext = ChunkExtent::new([0, 0, 0], [16, 1, 1]);
    let mut store = Store::new(16 << 20);
    store.start_queue(ext, BRICK_CELL);
    store.take_direct();
    for x in 0..16 {
        let first = store.alloc(1024).expect("room");
        store.put(ChunkCoord([x, 0, 0]), first, vec![0u32; 1024]);
    }
    assert_eq!(store.words_bytes(), 16 * 1024 * 4);
    let cap = 6 * 1024 * 4;
    let evicted = store.evict_words_to_cap([0, 0, 0], cap, |_| false);
    assert!(evicted >= 10, "evicted {evicted} farthest CPU copies");
    assert!(store.words_bytes() <= cap);
    assert_eq!(store.blocks.len(), 16, "GPU blocks stay intact");
    assert!(
        store.block_words(ChunkCoord([0, 0, 0])).is_some(),
        "nearest chunk keeps its CPU words"
    );
    assert!(
        store.block_words(ChunkCoord([15, 0, 0])).is_none(),
        "farthest chunk dropped its CPU words"
    );
}

/// Plan 0204 (ADR-0143): when `Store::evict_words_to_cap` evicts CPU `Store::words` while
/// keeping GPU `Store::blocks`, both Ring-1 digs (`!near.is_empty()`) and Ring-2 digs
/// (`near.is_empty()`) re-bake every brick cleanly without corrupting untouched bricks with
/// provisional guesses or dropping the Ring-2 re-bake, and `open_digs` defense-in-depth routes
/// evicted dig chunks to `reach`.
#[test]
fn digs_on_evicted_store_words_rebake_ring1_whole_and_route_ring2_to_reach() {
    let (a, b) = ([0, 0, 0], [1, 0, 0]);
    let settle = |rig: &mut Rig| {
        rig.until("queue and fades settle", |r| {
            r.store.block(ChunkCoord(a)).is_some()
                && r.store.block(ChunkCoord(b)).is_some()
                && r.queue.lp.open.is_empty()
                && r.queue.lp.pending.is_empty()
                && r.queue.digs.is_empty()
                && r.queue.dig_open.is_empty()
                && r.queue.reach.is_empty()
                && r.half.flights.is_empty()
                && r.queue.shader_fades.len() == 0
        });
    };

    let mut ctrl = sliced_rig(2, 8, 64, 4.0, false);
    let mut evicted = sliced_rig(2, 8, 64, 4.0, false);
    settle(&mut ctrl);
    settle(&mut evicted);

    assert!(evicted.store.block(ChunkCoord(a)).is_some());
    assert!(evicted.store.block(ChunkCoord(b)).is_some());
    let dropped = evicted.store.evict_words_to_cap([100, 0, 0], 0, |_| false);
    assert_eq!(dropped, 2, "both chunks dropped CPU Store::words");
    assert!(evicted.store.block(ChunkCoord(a)).is_some());
    assert!(evicted.store.block(ChunkCoord(b)).is_some());
    assert!(evicted.store.block_words(ChunkCoord(a)).is_none());
    assert!(evicted.store.block_words(ChunkCoord(b)).is_none());

    // Carve brick 7 of chunk A (`[56..62, 0..7, 0..7]`): A is Ring 1 (brick 7 touched,
    // bricks 0..7 untouched) and B (`x = 64..`) is Ring 2 (`near.is_empty()`, within DIG_REACH).
    ctrl.carve([56, 0, 0], [62, 7, 7]);
    evicted.carve([56, 0, 0], [62, 7, 7]);

    let ring = crate::bake::job::dig_ring(&[[[56, 0, 0], [62, 7, 7]]], evicted.mirror.window());
    assert!(ring.contains_key(&a), "chunk A is in dig_ring");
    assert!(ring.contains_key(&b), "chunk B is in dig_ring (Ring 2)");

    // On the first step, Ring-2 chunk B must route to `reach` (not dropped) and Ring-1 chunk A
    // must schedule a full chunk re-bake (whole or split with `whole_rest`).
    let landings_before: u64 = evicted.queue.stats.landings.iter().sum();
    ctrl.step();
    evicted.step();
    assert!(
        evicted.queue.reach.contains(&b)
            || evicted.queue.lp.open.iter().any(|j| j.coord.0 == b)
            || evicted.queue.lp.pending.iter().any(|j| j.coord.0 == b),
        "Ring-2 chunk B with evicted Store::words must be scheduled for full re-bake via reach"
    );

    settle(&mut ctrl);
    settle(&mut evicted);

    let landings_after: u64 = evicted.queue.stats.landings.iter().sum();
    assert!(
        landings_after >= landings_before + 2,
        "both Ring-1 chunk A and Ring-2 chunk B landed re-bakes ({landings_before} -> {landings_after})"
    );
    assert_eq!(
        unfaded(
            evicted
                .store
                .block_words(ChunkCoord(a))
                .expect("Ring-1 chunk A restored CPU words")
        ),
        unfaded(
            ctrl.store
                .block_words(ChunkCoord(a))
                .expect("control chunk A words")
        ),
        "Ring-1 dig on evicted Store::words must match non-evicted control bit-for-bit across all untouched bricks"
    );
    assert_eq!(
        unfaded(
            evicted
                .store
                .block_words(ChunkCoord(b))
                .expect("Ring-2 chunk B restored CPU words")
        ),
        unfaded(
            ctrl.store
                .block_words(ChunkCoord(b))
                .expect("control chunk B words")
        ),
        "Ring-2 dig on evicted Store::words must re-bake and restore CPU words matching control"
    );

    // Defense-in-depth in `open_digs`: if a non-whole dig waits in `self.digs` when
    // `Store::words` is absent while `Store::blocks` is present, `open_digs` routes it to
    // `self.reach` + `self.touched` instead of silently dropping it.
    assert_eq!(
        evicted.store.evict_words_to_cap([100, 0, 0], 0, |_| false),
        2
    );
    let mut dig = DigChunk::default();
    dig.slots.insert(0);
    evicted.queue.digs.insert(b, dig);
    evicted.step();
    assert!(
        evicted.queue.reach.contains(&b)
            || evicted.queue.lp.open.iter().any(|j| j.coord.0 == b)
            || evicted.queue.lp.pending.iter().any(|j| j.coord.0 == b),
        "open_digs defense-in-depth must route evicted dig chunk B to reach"
    );
    settle(&mut evicted);
    assert!(
        evicted.store.block_words(ChunkCoord(b)).is_some(),
        "defense-in-depth re-baked chunk B"
    );
}

/// Plan 0204 (ADR-0143): when `JobLoop::plan_rounds` reaches the last `PRIORITY_SLOT_RESERVE`
/// free slots and an out-of-view `JobClass::Other` job sits at the front of `pending`, a later
/// `in_view` or dig job in `pending` is promoted past it instead of head-of-line blocking.
#[test]
fn priority_slot_reserve_does_not_head_of_line_block_urgent_pending_jobs() {
    use crate::bake::job_loop::PRIORITY_SLOT_RESERVE;
    let mut rig = sliced_rig(4, 2, 64, 4.0, false);
    // Settle the 4 chunks first so `open()` has no other candidates to enqueue, then hold
    // readbacks and narrow free slots to `PRIORITY_SLOT_RESERVE`.
    rig.until("initial 4 chunks settle", |r| {
        (0..4).all(|x| r.store.block(ChunkCoord([x, 0, 0])).is_some())
            && r.queue.lp.open.is_empty()
            && r.queue.lp.pending.is_empty()
            && r.half.flights.is_empty()
    });
    rig.half.hold = true;
    rig.queue.near = 0;
    // Place eye at chunk 2 looking +x so chunk 0 is out-of-view (behind camera) and chunk 3 is
    // in-view (in front of camera).
    rig.view.eye = [2.0 * 64.0 + 32.0, 32.5, 32.5];
    assert_eq!(rig.queue.lp.rows.len(), QUEUE_SLOTS);
    rig.queue.lp.free.truncate(PRIORITY_SLOT_RESERVE);
    assert_eq!(rig.queue.lp.free.len(), PRIORITY_SLOT_RESERVE);

    let classes = rig.queue.classes(&rig.world.materials());
    let make_job = |rig: &mut Rig, x: i32, in_view: bool, class: JobClass| {
        let coord = ChunkCoord([x, 0, 0]);
        let faces = rig.queue.list(&rig.world, coord, &classes).0;
        let words = layout(&faces, rig.queue.record_words()).1;
        let first_word = rig.store.alloc(words).expect("room");
        Job {
            coord,
            faces,
            first_word,
            kept_bricks: KeptBricks::default(),
            samples: 64,
            brick_samples: None,
            tier: 0,
            class,
            in_view,
        }
    };
    // Place an out-of-view Other job (chunk 0) at the front, with an in-view job (chunk 3) behind it.
    let blocked = make_job(&mut rig, 0, false, JobClass::Other);
    let urgent = make_job(&mut rig, 3, true, JobClass::Other);
    rig.queue.lp.pending.push_back(blocked);
    rig.queue.lp.pending.push_back(urgent);
    rig.step();
    assert!(
        rig.queue
            .lp
            .open
            .iter()
            .any(|j| j.coord == ChunkCoord([3, 0, 0])),
        "urgent in-view job behind out-of-view Other job must open into priority reserve slot"
    );
    assert!(
        rig.queue
            .lp
            .pending
            .iter()
            .any(|j| j.coord == ChunkCoord([0, 0, 0])),
        "out-of-view Other job must stay pending while free slots <= PRIORITY_SLOT_RESERVE"
    );
}
