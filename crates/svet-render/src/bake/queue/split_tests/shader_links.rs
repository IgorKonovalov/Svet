//! A first landing, a landing on a running fade and the parents in the light pass's fade
//! (ADR-0108, [`BakeFade::Shader`] and [`BakeFade::ShaderParents`]): a first block is one
//! write carrying the chain's record, a landing on a running fade keeps two places, a third
//! link waits for the running fade's last frame, and the parents' arm rewrites the parent
//! records alone.

use super::keys_sun as sun;
use super::shader_fade::{is_free, pool_word};
use super::*;
use crate::settings::KeyFar;

const FAR: [i32; 3] = [2, 0, 0];

/// Chunks 0 and 1 settled under `fade`, every fade ended, then chunk [`FAR`] added: the rig
/// just before the step that lands its coarse first block, with the chain's record for it and
/// the landings counted so far.
fn first_landing(fade: BakeFade, lit: bool) -> (Rig, [u32; BRICK_WORDS], [u64; 4]) {
    let mut rig = Rig::sized(None, 3, 2);
    rig.queue.coarse_samples = 16;
    rig.queue.bake_fade = fade;
    rig.half.pool = Some(Vec::new());
    rig.half.glow = true;
    if lit {
        rig.view.sky = crate::bake::job::BAKE_SKY_ON;
        rig.view.key = crate::bake::bake_key_of(KeyFar::Baked, sun(10.0));
    }
    rig.until("chunks 0 and 1 settle", |r| {
        r.read().empty() && r.queue.fades.is_empty() && r.queue.shader_fades.len() == 0
    });
    for _ in 0..=FADE {
        rig.step();
    }
    rig.mirror.held = 3;
    rig.mirror.changed.push(ChunkCoord(FAR));
    let chain = rig.store.light.chain(FAR, rig.store.missing);
    let before = rig.read().stats().landings;
    (rig, chain.expect("chunk 1's summary answers"), before)
}

/// Steps until [`FAR`]'s first block lands over the chain, the refinement's read-back held
/// from then on. Returns the applied writes' count before the landing's step.
fn land_first(rig: &mut Rig, before: [u64; 4]) -> usize {
    let landings = |r: &Rig| r.read().stats().landings;
    let mut mark = rig.half.applied.len();
    for _ in 0..400 {
        if landings(rig) != before {
            break;
        }
        mark = rig.half.applied.len();
        rig.step();
    }
    assert_eq!(landings(rig)[LANDED_FALLBACK], before[LANDED_FALLBACK] + 1);
    assert!(rig.store.is_coarse(ChunkCoord(FAR)));
    mark
}

/// Plan 0131 Phase 3. A first block over the missing-light chain under `shader`: one write of
/// the block's length, whose `FADE_CHAIN` is the chain's record read before the block's
/// summary joined it, with no from block, `FADE` frames and the stamp of the landing's shader
/// frame; no other write of the block over the fade's 16 frames, and the book holds no fade
/// after them.
#[test]
fn a_first_landing_is_one_block_write() {
    let (mut rig, chain, before) = first_landing(BakeFade::Shader, false);
    let mark = land_first(&mut rig, before);
    rig.half.hold = true;
    let landed = rig.queue.shader_frame;
    let (first, words) = rig.store.blocks[&FAR];
    let head: Vec<u32> = (0..BRICK_WORDS as u64)
        .map(|k| pool_word(&rig, first + FADE_CHAIN + k))
        .collect();
    assert_eq!(head, chain, "the chain's record before the block joined it");
    assert_ne!(
        rig.store.light.chain(FAR, rig.store.missing),
        Some(chain),
        "the chain reads the block's own summary now"
    );
    assert_eq!(pool_word(&rig, first + FADE_FROM), 0);
    assert_eq!(pool_word(&rig, first + FADE_SHAPE) & 31, FADE);
    assert_eq!(pool_word(&rig, first + FADE_AT), landed + 1);
    assert_eq!(rig.store.words[&FAR][FADE_AT as usize], landed + 1);
    assert!(rig.store.kept.is_empty(), "no place is kept for the chain");
    assert!(rig.queue.fades.is_empty(), "the bake half fades nothing");
    assert_eq!(rig.queue.shader_fades.len(), 1);
    for _ in 1..FADE {
        rig.step();
    }
    assert_eq!(rig.queue.shader_frame, landed + FADE - 1);
    assert_eq!(rig.queue.shader_fades.len(), 1, "running at its last frame");
    let blocks: Vec<u64> = rig.half.applied[mark..]
        .iter()
        .filter(|w| w.bytes == words as usize * 4)
        .map(|w| w.offset / 4)
        .collect();
    assert_eq!(blocks, [first], "one block write");
    rig.step();
    assert_eq!(rig.queue.shader_fades.len(), 0);
    assert_eq!(rig.store.blocks[&FAR], (first, words));
}

/// Plan 0131 Phase 3. Over a first landing's 16 frames, under `shader-parents`: the one block
/// write, then each frame at most two parent records of 44 bytes and no other write, the
/// parents moving in more than one frame and ending at the block's summary; under `shader`
/// the landing's step writes the parents at the target and no frame after it writes anything.
#[test]
fn the_parents_arm_rewrites_the_parent_records_alone() {
    let mut ends = Vec::new();
    for fade in [BakeFade::ShaderParents, BakeFade::Shader] {
        let (mut rig, _, before) = first_landing(fade, false);
        let mark = land_first(&mut rig, before);
        rig.half.hold = true;
        let (first, words) = rig.store.blocks[&FAR];
        let landing = &rig.half.applied[mark..];
        let blocks = landing.iter().filter(|w| w.bytes == words as usize * 4);
        assert_eq!(blocks.count(), 1, "{fade:?}: the block");
        let parents = landing.iter().filter(|w| w.kind == W_SUMMARY).count();
        assert!((1..=2).contains(&parents), "{fade:?}: {parents} parents");
        let mut moved = 0;
        for d in 1..=FADE {
            let at = rig.half.applied.len();
            rig.step();
            let writes: Vec<(usize, usize)> = rig.half.applied[at..]
                .iter()
                .map(|w| (w.kind, w.bytes))
                .collect();
            if fade == BakeFade::Shader {
                assert!(writes.is_empty(), "frame {d}: {writes:?}");
                continue;
            }
            assert!(writes.len() <= 2, "frame {d}: {writes:?}");
            assert!(
                writes.iter().all(|w| *w == (W_SUMMARY, 4 * BRICK_WORDS)),
                "frame {d}: {writes:?}"
            );
            moved += usize::from(!writes.is_empty());
        }
        if fade == BakeFade::ShaderParents {
            assert!(moved >= 8, "the parents moved in {moved} frames");
        }
        assert_eq!(rig.queue.shader_fades.len(), 0, "{fade:?}: the fade ended");
        let at = rig.half.applied.len();
        rig.step();
        assert_eq!(
            rig.half.applied.len(),
            at,
            "{fade:?}: nothing after the fade"
        );
        // The chain's copy of the summary is the block's own in both arms, and the pool's
        // block was written once.
        let own = &rig.store.words[&FAR][SUMMARY_AT as usize..][..BRICK_WORDS];
        let mut summary = *rig.store.light.summary(FAR).expect("FAR's summary");
        // The block's sun stamp rides the summary's first key word in the block alone.
        summary[KEY_WORD] = own[KEY_WORD];
        assert_eq!(&summary[..7], &own[..7], "{fade:?}: the summary's values");
        ends.push((first, rig.store.light.summary(FAR).copied()));
    }
    assert_eq!(ends[0].1, ends[1].1, "both arms end at one summary");
}

/// What the light pass reads of every cell record of `fine`, a block stamped `at` that landed
/// on `coarse`, a first block stamped `first_at` fading from `chain`, at shader frame `frame`:
/// the reference of `store_read.wgsl`'s two links.
fn two_links(
    (chain, coarse, first_at): (&[u32; BRICK_WORDS], &[u32], u32),
    (fine, at): (&[u32], u32),
    frame: u32,
    record: usize,
) -> Vec<ShaderRead> {
    let shape = |b: &[u32]| b[FADE_SHAPE as usize];
    let vis = |b: &[u32]| shape(b) & FADE_VIS != 0;
    let fallback = fallback_block(coarse, chain, record, vis(coarse));
    let stop = link_weight(first_at, shape(coarse), at);
    let t = fade_weight(at, shape(fine), frame);
    let mut out = Vec::new();
    for &dir in fine[..CHUNK_BRICKS].iter().filter(|d| **d != 0) {
        let run = (dir >> 11) as usize;
        for c in (run - record..run).step_by(BRICK_WORDS) {
            let from = match stop {
                Some(s) => shader_mix(&fallback[c..], &coarse[c..], s, vis(coarse)),
                None => shader_plain(&coarse[c..]),
            };
            out.push(match t {
                Some(t) => shader_mix_over(from, &coarse[c..], &fine[c..], t, vis(fine)),
                None => shader_plain(&fine[c..]),
            });
        }
    }
    out
}

/// Every value of `reads`, flat.
fn flat(reads: &[ShaderRead]) -> Vec<f32> {
    let cell = |r: &ShaderRead| {
        let rgb = r.0.iter().flatten().copied();
        rgb.chain(r.1.iter().flatten().copied()).collect::<Vec<_>>()
    };
    reads.iter().flat_map(cell).collect()
}

/// The values of [`a_landing_on_a_running_fade_starts_from_what_is_shown`], by the reference
/// of the shader's read over the rig's own blocks: [`FAR`]'s first block of shape `shape`
/// stamped at `coarse_at + 1` over `chain`, its refinement at `coarse_at + 6`.
fn assert_starts_from_shown(rig: &Rig, chain: &[u32; BRICK_WORDS], coarse_at: u32, shape: u32) {
    let record = rig.queue.record_words();
    let first = rig.store.kept[&FAR][0].words.clone();
    let own = rig.store.words[&FAR].clone();
    assert_eq!(
        first[FADE_AT as usize],
        coarse_at + 1,
        "the kept copy's stamp"
    );
    let links = |frame: u32| {
        let under = (chain, first.as_slice(), coarse_at + 1);
        flat(&two_links(
            under,
            (own.as_slice(), coarse_at + 6),
            frame,
            record,
        ))
    };
    // Where the refinement starts: the first fade, alone, at the frame before the landing.
    let mut alone = own.clone();
    alone[FADE_AT as usize] = 0;
    let under = (chain, first.as_slice(), coarse_at + 1);
    let fallback = fallback_block(&first, chain, record, shape & FADE_VIS != 0);
    let from: Vec<f32> = {
        let mut out = Vec::new();
        for &dir in first[..CHUNK_BRICKS].iter().filter(|d| **d != 0) {
            let run = (dir >> 11) as usize;
            for c in (run - record..run).step_by(BRICK_WORDS) {
                let vis = shape & FADE_VIS != 0;
                out.push(shader_mix(&fallback[c..], &first[c..], 5.0 / 16.0, vis));
            }
        }
        flat(&out)
    };
    // What the bake half's fade would show there, and what a dig's job would fade from.
    let mut cpu = Vec::new();
    fade_mix(
        &mut cpu,
        &fallback,
        &first,
        5.0 / 16.0,
        record,
        shape & FADE_VIS != 0,
    );
    let dig = super::super::fade_clock::shown_now(&rig.store, &FAR, coarse_at + 5, record);
    let dig = dig.expect("FAR's block");
    let target = links(coarse_at + 6 + 15);
    let mut prev = from.clone();
    let mut differ = 0;
    for k in 1..=FADE {
        let now = links(coarse_at + 5 + k - 1);
        for (i, (&a, &b)) in prev.iter().zip(&now).enumerate() {
            let (f, t) = (from[i], target[i]);
            assert!(
                if t >= f { b >= a } else { b <= a },
                "frame {k} value {i} turns back: {a} to {b} of {f} to {t}"
            );
            let share = (t - f).abs() / FADE as f32;
            assert!(
                (b - a).abs() <= share * 1.001 + f.abs().max(t.abs()) * 1e-6,
                "frame {k} value {i}: {a} to {b}, a share {share}"
            );
        }
        differ += usize::from(k == 1 && now != from);
        prev = now;
    }
    assert_eq!(differ, 1, "the refinement changes a value");
    assert_eq!(prev, target, "the 16th frame shows the refinement");
    assert_eq!(
        target,
        flat(&two_links(under, (alone.as_slice(), 0), 0, record))
    );
    // The from value against the blocks the bake half makes: one rgb9e5 step, one byte.
    let mut i = 0;
    for &dir in first[..CHUNK_BRICKS].iter().filter(|d| **d != 0) {
        let run = (dir >> 11) as usize;
        for c in (run - record..run).step_by(BRICK_WORDS) {
            for block in [&cpu, &dig] {
                let want = flat(&[shader_plain(&block[c..])]);
                for (j, w) in want.iter().enumerate() {
                    let step = if j < 18 {
                        2f32.powi((block[c + j / 3] >> 27) as i32 - 24)
                    } else {
                        1.0
                    };
                    let got = from[i + j];
                    assert!((got - w).abs() <= step, "cell {c} value {j}: {got} {w}");
                }
            }
            i += 30;
        }
    }
    assert_eq!(i, from.len());
}

/// Plan 0131 Phase 3 (the amendment of 2026-12-15). A coarse first block fading from the
/// chain, its refinement landing 5 frames in, a key re-bake arriving 2 frames after that.
///
/// The refinement is a second link: its from block, the first block, is kept where it is with
/// the chain's record in its head, and the book stands at two links. By the reference of the
/// light pass's read, in the frame before its landing the refinement's from value is the
/// first fade's value at that frame (5 sixteenths of the way, within one `rgb9e5` step and
/// one byte of the block the bake half's fade would show, and of what a dig's job landing
/// there would be given to fade from, `shown_now`); over its 16 frames every value moves one
/// way, by at most a sixteenth of its change a frame, and ends at the refinement's own.
///
/// The key re-bake would be a third link and waits, counted once, while chunks 0 and 1 take
/// theirs; it lands in the step at the refinement's `FADE_AT + 15`, the fade ended and the
/// first block's place freed, as a one-link refade from the refinement's block.
#[test]
fn a_landing_on_a_running_fade_starts_from_what_is_shown() {
    let (mut rig, chain, before) = first_landing(BakeFade::Shader, true);
    land_first(&mut rig, before);
    let coarse_at = rig.queue.shader_frame;
    let coarse = rig.store.blocks[&FAR];
    let l = rig.read().stats().landings;
    // The refinement's read-back held 3 frames: it lands 5 frames after the coarse block.
    rig.step();
    rig.half.hold = true;
    for _ in 0..3 {
        rig.step();
    }
    rig.half.hold = false;
    assert_eq!(rig.read().stats().landings, l, "nothing landed while held");
    rig.step();
    assert_eq!(rig.queue.shader_frame, coarse_at + 5);
    assert_eq!(
        rig.read().stats().landings[LANDED_REFADED],
        l[LANDED_REFADED] + 1
    );
    let fine = rig.store.blocks[&FAR];
    assert_ne!(fine.0, coarse.0);
    assert_eq!(
        rig.store.kept_places(&FAR),
        [coarse],
        "the first block is kept"
    );
    assert_eq!(rig.queue.shader_fades.links(&FAR, fine.0), 2);
    assert_eq!(pool_word(&rig, fine.0 + FADE_FROM), coarse.0 as u32);
    assert_eq!(pool_word(&rig, fine.0 + FADE_AT), coarse_at + 6);
    // The first block's own fade words stand in the pool: the light pass stops its fade at
    // the refinement's stamp, 5 sixteenths of the way.
    assert_eq!(pool_word(&rig, coarse.0 + FADE_AT), coarse_at + 1);
    assert_eq!(pool_word(&rig, coarse.0 + FADE_FROM), 0);
    assert_eq!(pool_word(&rig, coarse.0 + FADE_CHAIN), chain[0]);
    let shape = pool_word(&rig, coarse.0 + FADE_SHAPE);
    assert_eq!(
        link_weight(coarse_at + 1, shape, coarse_at + 6),
        Some(5.0 / 16.0)
    );
    assert_eq!(
        fade_weight(coarse_at + 1, shape, coarse_at + 4),
        Some(5.0 / 16.0)
    );

    assert_starts_from_shown(&rig, &chain, coarse_at, shape);

    // The sun turns: the three key re-bakes are read back 2 frames after the refinement.
    rig.view.key = crate::bake::bake_key_of(KeyFar::Baked, sun(20.0));
    rig.step();
    assert_eq!(rig.read().stats().keys_baked, 0);
    rig.step();
    assert_eq!(rig.queue.shader_frame, coarse_at + 7);
    let s = rig.read().stats();
    assert_eq!(s.keys_baked, 2, "chunks 0 and 1; FAR's waits");
    assert_eq!(s.fade_held, 1);
    assert_eq!(rig.store.blocks[&FAR], fine);
    // Held through the refinement's last frame, shader frame FADE_AT - 1 + 15.
    while rig.queue.shader_frame < coarse_at + 5 + FADE - 1 {
        rig.step();
        assert_eq!(
            rig.read().stats().keys_baked,
            2,
            "{}",
            rig.queue.shader_frame
        );
        assert_eq!(rig.store.kept_places(&FAR), [coarse]);
        assert!(!is_free(&rig.store, coarse));
    }
    rig.step();
    assert_eq!(rig.queue.shader_frame, coarse_at + 6 + 15, "FADE_AT + 15");
    let s = rig.read().stats();
    assert_eq!(s.keys_baked, 3, "the held key re-bake lands");
    assert_eq!((s.fade_held, s.fade_flattened), (1, 0), "counted once");
    let keyed = rig.store.blocks[&FAR];
    assert_ne!(keyed.0, fine.0);
    assert_eq!(
        rig.store.kept_places(&FAR),
        [fine],
        "one link, from the refinement"
    );
    assert_eq!(rig.queue.shader_fades.links(&FAR, keyed.0), 1);
    assert_eq!(pool_word(&rig, keyed.0 + FADE_FROM), fine.0 as u32);
    assert_eq!(pool_word(&rig, keyed.0 + FADE_AT), coarse_at + 6 + 16);
    assert!(
        is_free(&rig.store, coarse),
        "the first block's place is free"
    );
}

/// Plan 0131 Phase 3. With the shader's frame standing still from step to step (a pre-roll:
/// the queue stepped, no frame shown), a first block and its refinement are put with no fade:
/// no fade words, no stamp, no place kept, nothing in the book, and nothing waits.
#[test]
fn a_landing_with_the_frame_standing_is_put_with_no_fade() {
    let (mut rig, _, before) = first_landing(BakeFade::Shader, false);
    let stand = |rig: &mut Rig| {
        rig.shader_ahead = 500u32.wrapping_sub(rig.half.frame as u32 + 1);
        rig.step();
        assert_eq!(rig.queue.shader_frame, 500);
    };
    stand(&mut rig);
    let landings = |r: &Rig| r.read().stats().landings;
    for _ in 0..400 {
        if landings(&rig) != before {
            break;
        }
        stand(&mut rig);
    }
    assert_eq!(landings(&rig)[LANDED_FALLBACK], before[LANDED_FALLBACK] + 1);
    let coarse = rig.store.blocks[&FAR];
    for w in [FADE_AT, FADE_SHAPE, FADE_FROM, FADE_CHAIN] {
        assert_eq!(pool_word(&rig, coarse.0 + w), 0, "word {w}");
    }
    assert_eq!(rig.queue.shader_fades.len(), 0);
    let l = landings(&rig);
    for _ in 0..400 {
        if landings(&rig) != l {
            break;
        }
        stand(&mut rig);
    }
    assert_eq!(landings(&rig)[LANDED_REFADED], l[LANDED_REFADED] + 1);
    let fine = rig.store.blocks[&FAR];
    assert!(!rig.store.is_coarse(ChunkCoord(FAR)));
    for w in [FADE_AT, FADE_SHAPE, FADE_FROM] {
        assert_eq!(pool_word(&rig, fine.0 + w), 0, "word {w}");
    }
    assert!(rig.store.kept.is_empty());
    assert!(fine.0 == coarse.0 || is_free(&rig.store, coarse));
    assert_eq!(rig.queue.shader_fades.len(), 0);
    assert_eq!(rig.read().stats().fade_held, 0);
}
