//! The landings on a running fade, counted by the fades running beneath them
//! ([`QueueStats::fade_links`]), and the bytes of the blocks they fade from.

use super::*;

const FAR: [i32; 3] = [2, 0, 0];

/// Plan 0131 Phase 1, on the light pass's fade (ADR-0108): a coarse block landing over the
/// missing-light chain and its refinement 3 frames later count one landing with one fade
/// running beneath it. A whole re-bake 2 frames after that would be a third link: chunk 2's
/// waits for the refinement's last frame and lands the step after it, 16 frames after the
/// refinement, on no running fade, while chunks 0 and 1 (settled, their fades ended before
/// chunk 2 arrived beyond the full-first shell) take theirs at once. The from bytes held are
/// the refined block's, then with the re-bakes' the near blocks' and chunk 2's again. A
/// landing with two fades beneath it is a dig's job's alone
/// (`a_digs_job_on_two_links_fades_from_the_shown_mix`).
#[test]
fn landings_on_a_running_fade_are_counted_by_depth() {
    let mut rig = Rig::sized(None, 3, 2);
    rig.queue.coarse_samples = 16;
    rig.view.sky = crate::bake::job::BAKE_SKY_ON;
    rig.until("chunks 0 and 1 settle", |r| {
        r.read().empty() && r.queue.shader_fades.len() == 0
    });
    for _ in 0..=FADE {
        rig.step();
    }
    assert_eq!(rig.read().stats().fade_links, [[0; 2]; 3]);
    assert_eq!(rig.queue.fade_links.held(rig.queue.frame, |_| true), 0);

    rig.mirror.held = 3;
    rig.mirror.changed.push(ChunkCoord(FAR));
    let landings = |r: &Rig| r.read().stats().landings;
    let before = landings(&rig);
    rig.until("the coarse block lands", |r| landings(r) != before);
    let coarse_at = rig.queue.frame;
    let l = landings(&rig);
    assert_eq!(
        l[LANDED_FALLBACK],
        before[LANDED_FALLBACK] + 1,
        "over the chain"
    );
    assert!(rig.store.is_coarse(ChunkCoord(FAR)));
    let bytes = 4 * rig.store.words[&FAR].len() as u64;

    // The refinement's read-back held one frame: it lands 3 frames after the coarse block.
    rig.step();
    rig.half.hold = true;
    rig.step();
    rig.half.hold = false;
    assert_eq!(landings(&rig), l, "nothing landed while held");
    rig.step();
    assert_eq!(rig.queue.frame, coarse_at + 3);
    assert_eq!(landings(&rig)[LANDED_REFADED], l[LANDED_REFADED] + 1);
    assert!(!rig.store.is_coarse(ChunkCoord(FAR)));
    let s = rig.read().stats();
    assert_eq!(s.fade_links, [[1, 0], [0, 0], [0, 0]], "the refinement");
    assert_eq!(s.from_bytes_max, bytes);

    // Queue whole re-bakes of all three chunks after the refinement's frame: chunks 0 and 1's
    // land 2 frames after it; chunk 2's, a third link, is held.
    let refaded_before = rig.read().stats().landings[LANDED_REFADED];
    for c in [[0, 0, 0], [1, 0, 0], FAR] {
        rig.queue.reach.insert(c);
        rig.queue.touched.insert(c);
    }
    rig.queue.counted_idle = false;
    rig.queue.quiet_until = rig.queue.steps;
    rig.step();
    assert_eq!(rig.read().stats().landings[LANDED_REFADED], refaded_before);
    rig.step();
    assert_eq!(rig.queue.frame, coarse_at + 5);
    let s = rig.read().stats();
    assert_eq!(s.landings[LANDED_REFADED] - refaded_before, 2);
    assert_eq!(s.fade_held, 1, "chunk 2's re-bake waits");
    assert_eq!(s.fade_links, [[1, 0], [0, 0], [0, 0]]);
    // Chunks 0 and 1 fade from their blocks, on no running fade.
    let near: u64 = [[0, 0, 0], [1, 0, 0]]
        .iter()
        .map(|c| 4 * rig.store.words[c].len() as u64)
        .sum();
    assert_eq!(s.from_bytes_max, bytes + near);

    // The refinement's last frame is 3 + FADE - 1: the held re-bake lands the step after
    // it, on no running fade, and the refinement's from block is counted through that step.
    let held = |r: &mut Rig| r.queue.fade_links.held(r.queue.frame, |_| true);
    while rig.queue.frame < coarse_at + 2 + u64::from(FADE) {
        rig.step();
    }
    assert_eq!(
        rig.read().stats().landings[LANDED_REFADED] - refaded_before,
        2,
        "held at the last frame"
    );
    rig.step();
    assert_eq!(rig.queue.frame, coarse_at + 3 + u64::from(FADE));
    let s = rig.read().stats();
    assert_eq!(
        s.landings[LANDED_REFADED] - refaded_before,
        3,
        "landed the step after it"
    );
    assert_eq!(s.fade_links, [[1, 0], [0, 0], [0, 0]], "on no running fade");
    assert_eq!(held(&mut rig), 2 * bytes + near);
    rig.step();
    assert_eq!(held(&mut rig), bytes + near, "the refinement's from block");
    rig.step();
    rig.step();
    assert_eq!(held(&mut rig), bytes, "the near re-bakes' from blocks");
    while rig.queue.frame < coarse_at + 3 + 2 * u64::from(FADE) {
        rig.step();
    }
    assert_eq!(held(&mut rig), bytes);
    rig.step();
    assert_eq!(held(&mut rig), 0);
    assert_eq!(rig.read().stats().fade_links, [[1, 0], [0, 0], [0, 0]]);
}
