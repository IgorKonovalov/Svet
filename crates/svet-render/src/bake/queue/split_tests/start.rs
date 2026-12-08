//! What the start's pre-roll counts as a near chunk holding its light, on the rule's provisional
//! rig: `C` bakes once under a column not final (its block provisional, at the full count), the
//! waiting chunk arrives, and `C` is owed one catch-up when a top over its reach footprint moved
//! (ADR-0070's amendment, ADR-0103's of 2026-12-04). The pre-roll counts `C` held while the
//! catch-up is due and while its job is in the loop ([`QueueRead::held_for_start`]);
//! [`QueueRead::settled`] reads it busy through both, for its other callers. With no top moved
//! the mark clears with no job. A due catch-up in view opens ahead of the first bakes.

use super::rule::{BOX_TOP, C, WAITING, in_job, jobs, provisional_rig, settle};
use super::*;
use crate::bake::{PreRoll, PreRollConfig, PreRollState};

/// A pre-roll whose one near chunk is `C`, with a coarse pass.
fn pre_roll() -> PreRoll {
    PreRoll::new(PreRollConfig {
        near: vec![ChunkCoord(C)],
        coarse: 16,
        box_ms: 5000.0,
        cap_ms: 120_000.0,
        samples: 1,
    })
}

/// The pre-roll's state after one step at which `held` of its one near chunk hold their light.
fn after_a_step(held: bool) -> PreRollState {
    pre_roll().decide(
        10.0,
        usize::from(held),
        (1, 1),
        || vec![ChunkCoord([0, 0, 0])],
        |_| 0,
    )
}

/// A column of `C`'s reach footprint (`C`'s x minus 1): its top moves in [`provisional_c`].
const SIDE: [i32; 2] = [0, 1];

/// `C`'s provisional block at the full count, the waiting chunk arrived: the rig after it. With
/// `moved`, the top of [`SIDE`] (a column of `C`'s reach footprint, buried) rises with it, a
/// chunk of the column noted.
fn provisional_c(moved: bool) -> Rig {
    let mut rig = provisional_rig();
    // The column's top in `C`'s reach box: the rule does not answer `C`, so its catch-up is a job.
    rig.mirror.tops.insert([1, 1], BOX_TOP);
    settle(&mut rig, "C's provisional block");
    assert_eq!(jobs(&rig), 1, "C's first bake is a job");
    assert!(rig.queue.provisional.contains(&C), "flagged provisional");
    assert!(
        rig.store.blocks.contains_key(&C) && !rig.queue.lesser(&rig.store, C),
        "C holds its block at the full count"
    );
    let r = rig.read();
    assert!(r.settled(ChunkCoord(C), false) && r.held_for_start(ChunkCoord(C), false));
    rig.mirror.absent.remove(&WAITING);
    rig.mirror.changed.push(ChunkCoord(WAITING));
    if moved {
        rig.mirror.tops.insert(SIDE, rig.mirror.lowest + 64);
        rig.mirror.changed.push(ChunkCoord([SIDE[0], SIDE[1], 4]));
    }
    rig
}

/// What the three reads give for `C`: `settled`, and `held_for_start` from the books and from
/// the bake thread's snapshot of them.
fn reads(rig: &Rig) -> (bool, bool, bool) {
    let c = ChunkCoord(C);
    let books = Books::full(&rig.queue, &rig.store, 0, rig.view.eye);
    let snapshot = QueueRead {
        src: ReadSource::Books(&books),
        inbox: &rig.inbox,
    };
    assert_eq!(
        snapshot.settled(c, false),
        rig.read().settled(c, false),
        "the snapshot's settled"
    );
    (
        rig.read().settled(c, false),
        rig.read().held_for_start(c, false),
        snapshot.held_for_start(c, false),
    )
}

/// Plan 0109 Phase 2d, done-when (a) and (c). `C`'s columns turn final with a top moved: its
/// catch-up is due and not yet in a job. The camera stands three chunks past `C` along its view
/// (`C` behind it, out of the near shell), so the catch-up waits behind the first bakes; one in
/// view opens at the step it turns due ([`a_due_catch_up_in_view_opens_ahead_of_the_first_bakes`]).
/// The pre-roll counts `C` held and leaves its near stage at that step; `settled` reads it busy
/// as before. On the base the pre-roll counted through `settled`, so it read 0 of 1 and stayed
/// in the near stage (`Near { settled: 0, of: 1 }`).
#[test]
fn a_due_catch_up_does_not_hold_the_start() {
    let mut rig = provisional_c(true);
    rig.view.eye = [C[0] + 3, C[1], C[2]].map(|v| v as f32 * 64.0 + 32.0);
    rig.until("C's catch-up due", |r| {
        r.queue.provisional_due.contains(&C) || in_job(r)
    });
    assert!(
        rig.queue.provisional_due.contains(&C) && !in_job(&rig),
        "due, not yet in a job"
    );
    assert_eq!(
        reads(&rig),
        (false, true, true),
        "(settled, held for the start, the snapshot's)"
    );
    assert_eq!(
        after_a_step(false),
        PreRollState::Near {
            settled: 0,
            of: 1,
            reach_owed: 0,
            reach_of: 0
        }
    );
    assert_eq!(
        after_a_step(rig.read().held_for_start(ChunkCoord(C), false)),
        PreRollState::Coarse { passed: 0, of: 1 },
        "the pre-roll leaves its near stage"
    );
}

/// Plan 0109 Phase 2d, done-when (b) and (c). `C`'s catch-up job is in the loop, its block still
/// the provisional one: the pre-roll counts `C` held and leaves its near stage; `settled` reads
/// it busy as before. On the base it read 0 of 1 and stayed in the near stage.
#[test]
fn a_catch_up_in_a_job_does_not_hold_the_start() {
    let mut rig = provisional_c(true);
    rig.until("C's catch-up in a job", in_job);
    assert!(
        rig.queue.provisional.contains(&C) && !rig.queue.provisional_due.contains(&C),
        "the provisional block held, its catch-up out of the due set"
    );
    assert_eq!(jobs(&rig), 1, "the catch-up not yet placed");
    assert_eq!(
        reads(&rig),
        (false, true, true),
        "(settled, held for the start, the snapshot's)"
    );
    assert_eq!(
        after_a_step(rig.read().held_for_start(ChunkCoord(C), false)),
        PreRollState::Coarse { passed: 0, of: 1 },
        "the pre-roll leaves its near stage"
    );
}

/// Plan 0124 Phase 6b, done-when (1). `C`'s columns turn final with no top over its reach
/// footprint moved since its job's check (the waiting chunk is air): its mark clears with no
/// job, the cleared counter reads 1 and the catch-ups 0, and its block keeps its words. On the
/// base the catch-up was due and re-baked `C`: two jobs, one catch-up, nothing cleared.
#[test]
fn a_catch_up_with_no_top_moved_clears_the_mark_with_no_job() {
    let mut rig = provisional_c(false);
    let block = rig
        .store
        .words
        .get(&C)
        .cloned()
        .expect("C's provisional block");
    rig.until("C's mark cleared", |r| !r.queue.provisional.contains(&C));
    for _ in 0..30 {
        rig.step();
        assert!(!in_job(&rig), "no job once the columns are final");
    }
    let st = rig.queue.stats;
    assert_eq!(
        (st.provisional_cleared, st.provisional_requeued),
        (1, 0),
        "(cleared, catch-ups)"
    );
    assert_eq!(jobs(&rig), 1, "C's first bake alone");
    assert!(!rig.queue.provisional_due.contains(&C));
    assert_eq!(
        rig.store.words.get(&C),
        Some(&block),
        "C's block is the same words"
    );
}

/// Plan 0124 Phase 6b, done-when (1), its twin. The same with one top over `C`'s reach footprint
/// raised first ([`SIDE`]): the catch-up is due as on the base, nothing cleared.
#[test]
fn a_catch_up_with_a_top_raised_is_due() {
    let mut rig = provisional_c(true);
    rig.until("C's catch-up due or in a job", |r| {
        r.queue.provisional_due.contains(&C) || in_job(r)
    });
    let st = rig.queue.stats;
    assert_eq!(
        (st.provisional_requeued, st.provisional_cleared),
        (1, 0),
        "(catch-ups, cleared)"
    );
}

/// [`order_rig`]'s catch-up chunk: a slab, its reach whole from the start.
const CU: [i32; 3] = [3, 1, 1];
/// The first bake: a slab one chunk nearer the eye than [`CU`], in `CU`'s reach.
const F: [i32; 3] = [2, 1, 1];
/// `F`'s reach's chunk held back (outside `CU`'s reach): `F` waits for it.
const G: [i32; 3] = [1, 1, 1];
/// The top chunk of `CU`'s column held back (above its reach): `CU` bakes provisional.
const W: [i32; 3] = [3, 1, 4];

/// Five by three by five chunks, the light radius 1, slabs of rock in [`F`] and [`CU`] alone, no
/// top over a reach box (the rule answers nothing), the eye in chunk `[0, 1, 1]` (looking along
/// +x), the near shell 2. `CU` bakes provisional while [`W`] is held back; `F` waits for [`G`].
/// Then `W` and `G` arrive in one message with `CU`'s column's top moved: `CU`'s catch-up is due
/// and `F`'s first bake ready at the same opening. Returns the rig before that message.
fn order_rig() -> Rig {
    let mut rig = Rig::sized(None, 5, 5);
    let mut t = MaterialTable::new();
    let rock = t.push(Material::named("rock"));
    let (mut w, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [5, 3, 5]),
        &UniformSource(AIR),
        &t,
    )
    .into_writer();
    for c in [F, CU] {
        let min = c.map(|v| i64::from(v) * 64);
        let max = [min[0] + 63, min[1] + 63, min[2] + i64::from(SLAB_TOP) - 1];
        w.apply(&box_op(min, max, Mode::Fill(rock)))
            .expect("resident");
    }
    rig.set_world(w);
    rig.mirror.dims = [3, 5];
    rig.mirror.lr = 1;
    rig.mirror.lowest = BOX_TOP;
    rig.store = Store::new(64 << 20);
    rig.store
        .start_queue(rig.mirror.window(), rig.queue.settings.cell);
    let _ = rig.store.take_direct();
    rig.queue.near = 2;
    rig.view.eye = [32.0, 96.0, 96.0];
    rig.view.streamed = true;
    rig.view.sky = BAKE_SKY_ON;
    rig.view.lod_radius = Some(8);
    rig.mirror.absent.insert(W);
    rig.mirror.absent.insert(G);
    rig.until("CU's provisional block", |r| {
        r.store.block(ChunkCoord(CU)).is_some()
            && r.queue.lp.open.is_empty()
            && r.queue.lp.pending.is_empty()
            && r.half.flights.is_empty()
            && r.queue.fades.is_empty()
    });
    assert!(
        rig.queue.provisional.contains(&CU),
        "CU flagged provisional"
    );
    assert!(rig.store.block(ChunkCoord(F)).is_none(), "F waits for G");
    for c in [W, G] {
        rig.mirror.absent.remove(&c);
        rig.mirror.changed.push(ChunkCoord(c));
    }
    rig.mirror.tops.insert([CU[0], CU[1]], BOX_TOP - 1);
    rig
}

/// The first of `CU` and `F` to take a job when the arrivals' message runs under `forward`, and
/// the jobs of that step.
fn first_opened(forward: [f32; 3]) -> ([i32; 3], Vec<ChunkCoord>) {
    let mut rig = order_rig();
    for _ in 0..20 {
        let mut msg = rig.message();
        msg.view.forward = forward;
        rig.run(msg);
        let jobs = rig.queue.jobs();
        if let Some(c) = jobs.iter().find(|j| j.0 == CU || j.0 == F) {
            assert!(
                rig.queue.stats.provisional_requeued >= 1,
                "CU's catch-up due"
            );
            return (c.0, jobs);
        }
    }
    panic!("neither CU nor F opened within 20 steps");
}

/// Plan 0124 Phase 6b, done-when (2). A due catch-up in the view cone (`CU`) and a first bake in
/// the cone one chunk nearer the eye (`F`), both ready at one opening: the catch-up's job opens
/// first. Turned away (`CU` out of the cone and the near shell, `F` in the near shell), the
/// catch-up opens behind the first bake, as on the base, where `F` led in both.
#[test]
fn a_due_catch_up_in_view_opens_ahead_of_the_first_bakes() {
    let (first, jobs) = first_opened([1.0, 0.0, 0.0]);
    assert_eq!(first, CU, "the catch-up in the cone first: {jobs:?}");
    let (first, jobs) = first_opened([-1.0, 0.0, 0.0]);
    assert_eq!(first, F, "the catch-up out of view behind: {jobs:?}");
}
