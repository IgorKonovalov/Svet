//! A refade in the light pass (ADR-0108): one block write at the job's
//! place with fade words in its head, the old block's place kept until the fade ends in the
//! shader's frame clock, a reset of that clock, and a chunk leaving mid-fade.

use super::*;

const FAR: [i32; 3] = [2, 0, 0];

/// The rig's shader frames run this far ahead of its messages' frames.
const AHEAD: u32 = 1000;

/// A coarse block landed on [`FAR`] and its fade over the missing-light chain ended, its
/// refinement's read-back held: the next step with `rig.half.hold` false lands the refinement
/// on no running fade. Returns the coarse block's place.
fn refinement_held() -> (Rig, (u64, u64)) {
    let mut rig = Rig::sized(None, 3, 2);
    rig.queue.coarse_samples = 16;
    rig.shader_ahead = AHEAD;
    rig.half.pool = Some(Vec::new());
    rig.until("chunks 0 and 1 settle", |r| {
        r.read().empty() && r.queue.shader_fades.len() == 0
    });
    rig.mirror.held = 3;
    rig.mirror.changed.push(ChunkCoord(FAR));
    let landings = |r: &Rig| r.read().stats().landings;
    let before = landings(&rig);
    rig.until("the coarse block lands", |r| landings(r) != before);
    assert_eq!(landings(&rig)[LANDED_FALLBACK], before[LANDED_FALLBACK] + 1);
    assert!(rig.store.is_coarse(ChunkCoord(FAR)));
    rig.half.hold = true;
    for _ in 0..=FADE {
        rig.step();
    }
    assert_eq!(
        rig.queue.shader_fades.len(),
        0,
        "the first block's fade ended"
    );
    assert_eq!(landings(&rig)[LANDED_REFADED], before[LANDED_REFADED]);
    let old = rig.store.blocks[&FAR];
    (rig, old)
}

/// Whether no word of `first .. first + words` is held: inside a freed place or past the end.
pub(super) fn is_free(store: &Store, (first, words): (u64, u64)) -> bool {
    first >= store.end_words
        || store
            .free
            .iter()
            .any(|&(f, w)| f <= first && first + words <= f + w)
}

/// The pool's word `at` as the applied writes left it.
pub(super) fn pool_word(rig: &Rig, at: u64) -> u32 {
    let p = rig.half.pool.as_ref().expect("the rig keeps the pool");
    let at = at as usize * 4;
    u32::from_le_bytes(p[at..at + 4].try_into().expect("4 bytes"))
}

/// Plan 0131 Phase 2. A coarse block's refinement, over the 16 frames from its landing: one
/// write of the block's length, at its job's place, one table word carrying `TABLE_FADING`,
/// and nothing more (no summary's or parent's write: the block's summary is in its words and
/// the rig's parents do not move). The shader frame runs 1 000 ahead of the message's: the
/// block's stamp is the landing step's shader frame plus one, the old place is kept through
/// shader frame `FADE_AT - 1 + 15` and free from the step at `FADE_AT - 1 + 16`, which no
/// count of the message's frame reaches. That step, the first after the fade's last frame,
/// writes the block's stamp and shape 0 (two words, one write) and its table word without
/// the flag, and nothing else: a tap of a block whose fade ended stops at the table word, as
/// at a block that never faded.
#[test]
fn a_refade_is_one_block_write() {
    let (mut rig, old) = refinement_held();
    let bytes = old.1 as usize * 4;
    rig.half.hold = false;
    let mark = rig.half.applied.len();
    rig.step();
    let landed = rig.queue.shader_frame;
    assert_eq!(landed, rig.queue.frame as u32 + AHEAD);
    assert!(!rig.store.is_coarse(ChunkCoord(FAR)), "the refinement");
    let new = rig.store.blocks[&FAR];
    assert_eq!(new.1, old.1, "one layout");
    assert_ne!(new.0, old.0, "at its job's place");
    let w = &rig.store.words[&FAR];
    assert_eq!(w[FADE_AT as usize], landed + 1, "the stamp, reported");
    assert_eq!(pool_word(&rig, new.0 + FADE_AT), landed + 1);
    assert_eq!(pool_word(&rig, new.0 + FADE_SHAPE), FADE);
    assert_eq!(pool_word(&rig, new.0 + FADE_FROM), old.0 as u32);
    assert_eq!(rig.store.kept_places(&FAR), [old]);
    for d in 1..FADE {
        assert!(!is_free(&rig.store, old), "the old place at frame {d}");
        rig.step();
        assert_eq!(rig.queue.shader_frame, landed + d);
    }
    // The 16 frames from the landing: `landed` to `landed + 15`.
    let writes = &rig.half.applied[mark..];
    let blocks: Vec<u64> = writes
        .iter()
        .filter(|w| w.bytes == bytes)
        .map(|w| w.offset / 4)
        .collect();
    let rest: Vec<(usize, usize)> = writes
        .iter()
        .filter(|w| w.bytes != bytes && w.kind != W_SUMMARY)
        .map(|w| (w.kind, w.bytes))
        .collect();
    assert_eq!(blocks, [new.0], "one block write");
    assert_eq!(rest, [(W_TABLE, 4)], "and its table word");
    assert_eq!(writes.len(), 2, "and nothing more: no summary's write");
    let table = rig.store.table_word(ChunkCoord(FAR));
    assert_eq!(pool_word(&rig, table), new.0 as u32 | TABLE_FADING);
    assert_eq!(rig.store.kept_places(&FAR), [old], "kept at frame 15");
    assert!(!is_free(&rig.store, old));
    assert_eq!(pool_word(&rig, new.0 + FADE_AT), landed + 1, "at frame 15");
    let last = rig.half.applied.len();
    rig.step();
    assert_eq!(rig.queue.shader_frame, landed + FADE);
    assert!(rig.store.kept.is_empty(), "freed at FADE_AT - 1 + 16");
    assert!(is_free(&rig.store, old));
    assert_eq!(rig.queue.shader_fades.len(), 0);
    // The fade's end: the stamp and the shape read 0 in the pool and the copy.
    let end: Vec<(u64, usize, usize)> = rig.half.applied[last..]
        .iter()
        .map(|w| (w.offset, w.bytes, w.kind))
        .collect();
    assert_eq!(
        end,
        [((new.0 + FADE_AT) * 4, 8, W_POOL), (table * 4, 4, W_TABLE)],
        "the head's two words and the table word"
    );
    assert_eq!(pool_word(&rig, table), new.0 as u32, "no flag");
    for w in [FADE_AT, FADE_SHAPE] {
        assert_eq!(pool_word(&rig, new.0 + w), 0, "word {w}");
        assert_eq!(rig.store.words[&FAR][w as usize], 0, "the copy's word {w}");
    }
    assert_eq!(pool_word(&rig, new.0 + FADE_FROM), old.0 as u32);
    let at = rig.half.applied.len();
    rig.step();
    assert_eq!(rig.half.applied.len(), at, "no write after the end");
}

/// Plan 0131 Phase 2. A refade stamped at shader frame 100 (its word 101), then a message at
/// shader frame 3, behind it: that step writes two words, 0, at the block's `FADE_AT` and
/// `FADE_SHAPE`, its table word without `TABLE_FADING`, and nothing else; the from place is
/// free and the book holds no fade; the steps after it, the counter climbing back through the
/// stamp's frames, free nothing again. No other block is written: a fade that ended wrote
/// its own stamp 0 then.
#[test]
fn a_shader_frame_reset_ends_the_running_fades() {
    let (mut rig, old) = refinement_held();
    rig.half.hold = false;
    rig.shader_ahead = 100u32.wrapping_sub(rig.half.frame as u32 + 1);
    rig.step();
    assert_eq!(rig.queue.shader_frame, 100);
    let new = rig.store.blocks[&FAR];
    assert_eq!(pool_word(&rig, new.0 + FADE_AT), 101);
    rig.step();
    assert_eq!(rig.store.kept_places(&FAR), [old], "running at frame 101");

    rig.shader_ahead = 3u32.wrapping_sub(rig.half.frame as u32 + 1);
    let mark = rig.half.applied.len();
    rig.step();
    assert_eq!(rig.queue.shader_frame, 3);
    let writes: Vec<(u64, usize)> = rig.half.applied[mark..]
        .iter()
        .map(|w| (w.offset, w.bytes))
        .collect();
    let table = rig.store.table_word(ChunkCoord(FAR));
    assert_eq!(
        writes,
        [((new.0 + FADE_AT) * 4, 8), (table * 4, 4)],
        "the stamp and the shape, the table word"
    );
    assert_eq!(pool_word(&rig, table), new.0 as u32, "no flag");
    let cleared = writes.len();
    for w in [FADE_AT, FADE_SHAPE] {
        assert_eq!(pool_word(&rig, new.0 + w), 0, "word {w}");
        assert_eq!(rig.store.words[&FAR][w as usize], 0, "the copy's word {w}");
    }
    assert!(rig.store.kept.is_empty());
    assert!(is_free(&rig.store, old), "the from place is free");
    assert_eq!(rig.queue.shader_fades.len(), 0);
    assert_eq!(rig.store.blocks[&FAR], new, "the block stays");

    // Through the old stamp's frames again (100 to 115) and past them.
    let (free, end) = (rig.store.free.clone(), rig.store.end_words);
    rig.shader_ahead = 98u32.wrapping_sub(rig.half.frame as u32 + 1);
    for _ in 0..20 {
        rig.step();
    }
    assert_eq!(rig.queue.shader_frame, 117);
    assert_eq!(rig.half.applied.len(), mark + cleared, "no write since");
    assert_eq!((rig.store.free.clone(), rig.store.end_words), (free, end));
}

/// Plan 0131 Phase 2. A chunk that leaves the mirror 2 frames into its refade: its block's
/// place and the place it fades from are both free, and the book holds no fade.
#[test]
fn a_chunk_leaving_mid_fade_frees_both_places() {
    let (mut rig, old) = refinement_held();
    rig.half.hold = false;
    rig.step();
    let new = rig.store.blocks[&FAR];
    rig.step();
    assert_eq!(rig.store.kept_places(&FAR), [old]);
    assert!(!is_free(&rig.store, old) && !is_free(&rig.store, new));
    assert_eq!(rig.queue.shader_fades.len(), 1);

    rig.mirror.held = 2;
    rig.mirror.changed.push(ChunkCoord(FAR));
    rig.step();
    assert!(!rig.store.blocks.contains_key(&FAR), "the block went");
    assert!(rig.store.kept.is_empty());
    assert!(is_free(&rig.store, old), "the from place");
    assert!(is_free(&rig.store, new), "the block's place");
    // The pool holds chunks 0 and 1 alone: what is not free is the header and their blocks.
    let held: u64 = rig.store.blocks.values().map(|b| b.1).sum();
    assert_eq!(
        rig.store.capacity() / 4 - rig.store.free_words(),
        rig.store.head_words + held
    );
    // The book drops the fade at the next step: the store ended it with the block.
    let (free, end) = (rig.store.free.clone(), rig.store.end_words);
    for _ in 0..2 * FADE {
        rig.step();
        assert_eq!(rig.queue.shader_fades.len(), 0);
    }
    assert_eq!((rig.store.free.clone(), rig.store.end_words), (free, end));
}
