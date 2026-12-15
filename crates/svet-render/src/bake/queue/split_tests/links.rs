//! The landings on a running fade, counted by the fades running beneath them
//! ([`QueueStats::fade_links`]), and the bytes of the blocks they fade from.

use super::keys_sun as sun;
use super::*;
use crate::settings::KeyFar;

const FAR: [i32; 3] = [2, 0, 0];

/// Plan 0131 Phase 1: a coarse block landing over the missing-light chain, its refinement 3
/// frames later and a key re-bake 2 frames after that count one landing with one fade running
/// beneath it and one with two; the from bytes held are the refined block's, then with the
/// key re-bake's twice that. Chunks 0 and 1 settle and their fades end before chunk 2 arrives
/// beyond the full-first shell, so their own key re-bakes land on no running fade.
#[test]
fn landings_on_a_running_fade_are_counted_by_depth() {
    let mut rig = Rig::sized(None, 3, 2);
    rig.queue.coarse_samples = 16;
    rig.view.sky = crate::bake::job::BAKE_SKY_ON;
    rig.view.key = crate::bake::bake_key_of(KeyFar::Baked, sun(10.0));
    rig.until("chunks 0 and 1 settle", |r| {
        r.read().empty() && r.queue.fades.is_empty()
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

    // The sun turns 10 degrees after the refinement's frame: the three blocks' key re-bakes
    // land 2 frames after it, chunk 2's on its refinement's fade over its first block's.
    rig.view.key = crate::bake::bake_key_of(KeyFar::Baked, sun(20.0));
    rig.step();
    assert_eq!(rig.read().stats().keys_baked, 0);
    rig.step();
    assert_eq!(rig.queue.frame, coarse_at + 5);
    let s = rig.read().stats();
    assert_eq!(s.keys_baked, 3);
    assert_eq!(
        s.fade_links,
        [[1, 0], [1, 0], [0, 0]],
        "the key re-bake on two links"
    );
    // Chunks 0 and 1 fade from their blocks too, on no running fade.
    let near: u64 = [[0, 0, 0], [1, 0, 0]]
        .iter()
        .map(|c| 4 * rig.store.words[c].len() as u64)
        .sum();
    assert_eq!(s.from_bytes_max, 2 * bytes + near);

    // The refinement's from block is held through frame 3 + FADE, the key re-bakes' through
    // 5 + FADE.
    let held = |r: &mut Rig| r.queue.fade_links.held(r.queue.frame, |_| true);
    while rig.queue.frame < coarse_at + 3 + u64::from(FADE) {
        rig.step();
    }
    assert_eq!(held(&mut rig), 2 * bytes + near);
    rig.step();
    assert_eq!(held(&mut rig), bytes + near);
    rig.step();
    assert_eq!(held(&mut rig), bytes + near);
    rig.step();
    assert_eq!(held(&mut rig), 0);
    assert_eq!(rig.read().stats().fade_links, [[1, 0], [1, 0], [0, 0]]);
}
