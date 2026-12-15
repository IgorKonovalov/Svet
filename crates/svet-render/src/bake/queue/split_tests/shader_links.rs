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

/// A box in chunk 1, 12 voxels from [`FAR`]'s side: `FAR` is in the dig's ring and the box
/// touches no brick of it, so its fading block stays (a touched chunk's provisional block ends
/// its fades at the edit) and its dig's job lands on what fades there.
const BESIDE_FAR: ([i32; 3], [i32; 3]) = ([112, 20, 4], [115, 23, 7]);

/// The pool's words of the place `first .. first + words` as the applied writes left them.
fn pool_block(rig: &Rig, (first, words): (u64, u64)) -> Vec<u32> {
    (0..words).map(|k| pool_word(rig, first + k)).collect()
}

/// The pool's words not free, and the words its books name: the header, every block, every
/// kept place and every job's place. Equal while each place is freed once.
fn pool_books(rig: &Rig) -> (u64, u64) {
    let (s, lp) = (&rig.store, &rig.queue.lp);
    let record = rig.queue.record_words();
    let pending = lp.pending.iter().map(|j| layout(&j.faces, record).1);
    let open = lp.open.iter().chain(&lp.withdrawn);
    let jobs: u64 = pending
        .chain(open.map(|j| layout(&j.faces, record).1))
        .sum();
    let kept: u64 = s.kept.values().flatten().map(|k| k.place.1).sum();
    let blocks: u64 = s.blocks.values().map(|b| b.1).sum();
    (
        s.capacity() / 4 - s.free_words(),
        s.head_words + blocks + kept + jobs,
    )
}

/// The cell records' offsets in `block`, in the directory's order.
fn cells(block: &[u32], record: usize) -> Vec<usize> {
    let dirs = block[..CHUNK_BRICKS].iter().filter(|d| **d != 0);
    dirs.flat_map(|&dir| {
        let run = (dir >> 11) as usize;
        (run - record..run).step_by(BRICK_WORDS)
    })
    .collect()
}

/// Plan 0131 Phase 4. A coarse first block fading from the chain (landed in the step at shader
/// frame `c`, stamped `c + 1`), its refinement 5 frames in (the step at `c + 5`, stamped
/// `c + 6`: two links), then a box beside the chunk in the message of `c + 6`. That step opens
/// the touched chunk's ring-1 job alone (`open_digs`), the step at `c + 7` opens this chunk's
/// dig job, and the step at `c + 8` reads it back: 3 frames after the refinement, the first
/// step a ring chunk's dig can land in.
///
/// The dig's job never waits (`fade_held` 0) and would be a third link, so its step writes,
/// in one unit (a list of its own under a cap of a block and a half), two blocks and no
/// third. At the refinement's place: a block with no fade word, whose every cell reads, within
/// one `rgb9e5` step a channel and one byte a visibility, what the reference of the light
/// pass's two links read there at shader frame `c + 7`, the last frame before the unit (the
/// first fade stopped at 5 sixteenths, the refinement 3 sixteenths over it). At the job's
/// place: the dig's block, fading from the refinement's place over [`DIG_FADE`] frames,
/// stamped `c + 9`, one link. In the unit's frame, `c + 8`, the reference of the dig's fade
/// reads that mix moved a quarter to the dig's block.
///
/// The coarse block's place is free from that step. The refinement's is kept through shader
/// frame `c + 11` and free from the step at `c + 12`, the dig's `FADE_AT - 1 + DIG_FADE`; the
/// pool's words not free are the books' at every step after, so neither is freed again.
#[test]
fn a_digs_job_on_two_links_fades_from_the_shown_mix() {
    let (mut rig, chain, before) = first_landing(BakeFade::Shader, true);
    land_first(&mut rig, before);
    let c = rig.queue.shader_frame;
    let coarse = rig.store.blocks[&FAR];
    rig.step();
    rig.half.hold = true;
    for _ in 0..3 {
        rig.step();
    }
    rig.half.hold = false;
    rig.step();
    let fine = rig.store.blocks[&FAR];
    assert_eq!(rig.queue.shader_frame, c + 5);
    assert_eq!(rig.queue.shader_fades.links(&FAR, fine.0), 2);
    assert_eq!(pool_word(&rig, fine.0 + FADE_AT), c + 6);

    rig.carve(BESIDE_FAR.0, BESIDE_FAR.1);
    rig.step();
    let open: Vec<[i32; 3]> = rig.queue.dig_open.keys().copied().collect();
    assert_eq!(open, [[1, 0, 0]], "the edit's step opens ring 1 alone");
    assert!(rig.queue.digs.contains_key(&FAR), "FAR's ring waits a step");
    rig.step();
    assert_eq!(rig.queue.shader_frame, c + 7);
    assert!(
        rig.queue.dig_open.contains_key(&FAR),
        "FAR's dig job is open"
    );
    // The ring's stale marks rewrote the block where it is: its fade and its links stand.
    assert_eq!(rig.store.blocks[&FAR], fine);
    assert_eq!(rig.store.kept_places(&FAR), [coarse]);
    assert_eq!(rig.queue.shader_fades.links(&FAR, fine.0), 2);
    assert_eq!(pool_word(&rig, fine.0 + FADE_AT), c + 6);
    assert_eq!(pool_word(&rig, coarse.0 + FADE_AT), c + 1);
    let s = rig.read().stats();
    assert_eq!((s.fade_flattened, s.fade_held), (0, 0));
    let record = rig.queue.record_words();
    let own = rig.store.words[&FAR].clone();
    let first = rig.store.kept[&FAR][0].words.clone();
    assert_eq!(
        (first[FADE_AT as usize], own[FADE_AT as usize]),
        (c + 1, c + 6)
    );
    let shown = two_links((&chain, &first, c + 1), (&own, c + 6), c + 7, record);
    let stood = flat(&two_links(
        (&chain, &first, c + 1),
        (&own, c + 6),
        c + 6,
        record,
    ));
    assert_ne!(flat(&shown), stood, "the two links move in that frame");

    // The dig's step, under a cap of a block and a half: two blocks in one unit are a list
    // of their own, two units would be two lists and the second would wait a frame.
    let bytes = fine.1 as usize * 4;
    let (mark, whole) = (rig.half.applied.len(), rig.half.lists.applied.whole);
    let refaded = s.landings[LANDED_REFADED];
    rig.half.lists.cap = Some(bytes * 3 / 2);
    rig.step();
    rig.half.lists.cap = None;
    rig.half.hold = true;
    assert_eq!(rig.queue.shader_frame, c + 8);
    let s = rig.read().stats();
    assert_eq!((s.fade_flattened, s.fade_held), (1, 0));
    assert_eq!(s.landings[LANDED_REFADED], refaded + 1);
    let dig = rig.store.blocks[&FAR];
    assert!(dig.0 != fine.0 && dig.0 != coarse.0, "at its job's place");
    let blocks: Vec<u64> = rig.half.applied[mark..]
        .iter()
        .filter(|w| w.bytes == bytes)
        .map(|w| w.offset / 4)
        .collect();
    assert_eq!(blocks, [fine.0, dig.0], "two block writes, no third");
    assert_eq!(rig.half.lists.applied.whole, whole + 1, "one unit");
    assert!(rig.half.lists.waiting.is_empty(), "applied in its step");

    // The refinement's place: what the two links showed, with no fade.
    let mix = pool_block(&rig, fine);
    let head = &mix[FADE_AT as usize..BLOCK_HEAD_WORDS as usize];
    assert_eq!(head, [0; 14], "no fade word");
    assert_eq!(mix[..CHUNK_BRICKS], own[..CHUNK_BRICKS], "one layout");
    let at = cells(&mix, record);
    assert_eq!(at.len(), shown.len());
    for (&cell, want) in at.iter().zip(&shown) {
        let got = flat(&[shader_plain(&mix[cell..])]);
        for (j, (g, w)) in got.iter().zip(flat(&[*want])).enumerate() {
            let step = if j < 18 {
                2f32.powi((mix[cell + j / 3] >> 27) as i32 - 24)
            } else {
                1.0
            };
            assert!((g - w).abs() <= step, "cell {cell} value {j}: {g} {w}");
        }
    }

    // The job's place: the dig's block, one link from that mix.
    let block = pool_block(&rig, dig);
    assert_eq!(block[FADE_FROM as usize], fine.0 as u32);
    assert_eq!(block[FADE_SHAPE as usize] & 31, DIG_FADE);
    assert_eq!(block[FADE_AT as usize], c + 9);
    assert_eq!(rig.store.words[&FAR][FADE_AT as usize], c + 9);
    assert_eq!(rig.queue.shader_fades.links(&FAR, dig.0), 1);
    assert_eq!(rig.store.kept_places(&FAR), [fine]);
    assert_eq!(
        rig.store.kept[&FAR][0].words, mix,
        "the kept copy is the mix"
    );
    let shape = block[FADE_SHAPE as usize];
    assert_eq!(fade_weight(c + 9, shape, c + 8), Some(0.25));
    let mut moved = 0;
    for (&cell, was) in at.iter().zip(&shown) {
        let (from, to) = (&mix[cell..], &block[cell..]);
        let got = shader_mix_over(shader_plain(from), from, to, 0.25, shape & FADE_VIS != 0);
        let target = shader_plain(to);
        for f in 0..6 {
            let step = 2f32.powi((from[f] >> 27).max(to[f] >> 27) as i32 - 24);
            for k in 0..3 {
                let (w, t) = (was.0[f][k], target.0[f][k]);
                let want = w + (t - w) * 0.25;
                let g = got.0[f][k];
                assert!((g - want).abs() <= step, "cell {cell} {f} {k}: {g} {want}");
                moved += usize::from(g != w);
            }
        }
    }
    assert!(moved > 0, "the dig's first frame moves a value");

    // The places: the coarse block's free at once, the refinement's at the dig's fade's end.
    assert!(is_free(&rig.store, coarse), "the coarse block's place");
    assert!(!is_free(&rig.store, fine) && !is_free(&rig.store, dig));
    let (held, named) = pool_books(&rig);
    assert_eq!(held, named, "at the dig's step");
    for d in 1..DIG_FADE {
        rig.step();
        assert_eq!(rig.queue.shader_frame, c + 8 + d);
        assert_eq!(rig.store.kept_places(&FAR), [fine], "kept at frame {d}");
        assert!(!is_free(&rig.store, fine));
        let (held, named) = pool_books(&rig);
        assert_eq!(held, named, "frame {d}");
    }
    for d in DIG_FADE..DIG_FADE + 2 * FADE {
        rig.step();
        assert!(!rig.store.kept.contains_key(&FAR), "freed at frame {d}");
        assert_eq!(rig.queue.shader_fades.links(&FAR, dig.0), 0);
        assert_eq!(rig.store.blocks[&FAR], dig);
        let (held, named) = pool_books(&rig);
        assert_eq!(held, named, "frame {d}");
    }
    assert_eq!(rig.queue.shader_frame, c + 8 + DIG_FADE + 2 * FADE - 1);
}

/// [`FAR`]'s refinement landed on its ended first fade in the step at shader frame `s` (a
/// refade stamped `s + 1`, one link from the coarse block's place), then three steps: the rig
/// at shader frame `s + 3`, every read-back held, with the coarse block's place, the
/// refinement's and `s`.
fn refade_three_on() -> (Rig, (u64, u64), (u64, u64), u32) {
    let (mut rig, _, before) = first_landing(BakeFade::Shader, true);
    land_first(&mut rig, before);
    rig.half.hold = true;
    for _ in 0..=FADE {
        rig.step();
    }
    assert_eq!(rig.queue.shader_fades.len(), 0, "the first fade ended");
    let coarse = rig.store.blocks[&FAR];
    rig.half.hold = false;
    rig.step();
    rig.half.hold = true;
    let s = rig.queue.shader_frame;
    let fine = rig.store.blocks[&FAR];
    assert_ne!(fine.0, coarse.0);
    assert_eq!(pool_word(&rig, fine.0 + FADE_AT), s + 1);
    for _ in 0..3 {
        rig.step();
    }
    assert_eq!(rig.queue.shader_frame, s + 3);
    assert_eq!(rig.store.kept_places(&FAR), [coarse]);
    assert_eq!(rig.queue.shader_fades.links(&FAR, fine.0), 1);
    (rig, coarse, fine, s)
}

/// One step whose message carries shader frame `frame`.
fn step_at(rig: &mut Rig, frame: u32) {
    rig.shader_ahead = frame.wrapping_sub(rig.half.frame as u32 + 1);
    rig.step();
    assert_eq!(rig.queue.shader_frame, frame);
}

/// Plan 0131 Phase 4 (the standing frame, ADR-0108). A refade stamped `s + 1` (its step at
/// shader frame `s`), three steps on, then five steps with the frame standing at `s + 3`.
///
/// With nothing landing: over the standing steps the block's 14 fade words, its kept place
/// and the book's one link are unchanged and no write is applied; with the frame moving again
/// the place it fades from is kept through shader frame `s + 15` and free from the step at
/// `s + 16`, `FADE_AT - 1 + 16`, as if no step had stood, and no write touches the block.
///
/// With a key re-bake read back during the standing steps: it is put at its job's place with
/// no fade word, the book holds nothing for the chunk, the refinement's place and the coarse
/// block's are free, and over the frames after (through the old stamp's last and past it) the
/// free list does not change and the pool's words not free are the books': each freed once.
#[test]
fn a_fade_running_into_a_standing_frame_keeps_its_clock() {
    let (mut rig, coarse, fine, s) = refade_three_on();
    let head = |rig: &Rig| pool_block(rig, (fine.0 + FADE_AT, BLOCK_HEAD_WORDS - FADE_AT));
    let before = head(&rig);
    assert_eq!(before[..3], [s + 1, before[1], coarse.0 as u32]);
    assert_eq!(before[1] & 31, FADE);
    let mark = rig.half.applied.len();
    for k in 0..5 {
        step_at(&mut rig, s + 3);
        assert_eq!(head(&rig), before, "standing step {k}");
        assert_eq!(rig.store.words[&FAR][FADE_AT as usize], s + 1);
        assert_eq!(rig.store.kept_places(&FAR), [coarse]);
        assert!(!is_free(&rig.store, coarse));
        assert_eq!(rig.queue.shader_fades.links(&FAR, fine.0), 1);
        assert_eq!(rig.queue.shader_fades.len(), 1);
    }
    assert_eq!(rig.half.applied.len(), mark, "no write while standing");
    for frame in s + 4..s + FADE {
        step_at(&mut rig, frame);
        assert_eq!(rig.store.kept_places(&FAR), [coarse], "frame {frame}");
        assert!(!is_free(&rig.store, coarse));
        assert_eq!(rig.queue.shader_fades.len(), 1);
    }
    step_at(&mut rig, s + FADE);
    assert!(rig.store.kept.is_empty(), "freed at FADE_AT - 1 + 16");
    assert!(is_free(&rig.store, coarse));
    assert_eq!(rig.queue.shader_fades.len(), 0);
    assert_eq!(rig.store.blocks[&FAR], fine);
    assert_eq!(head(&rig), before, "the block's fade words stay");
    let block = fine.0 * 4..(fine.0 + fine.1) * 4;
    let touched = |w: &Applied| w.offset < block.end && w.offset + w.bytes as u64 > block.start;
    assert!(!rig.half.applied[mark..].iter().any(touched));
    let (held, named) = pool_books(&rig);
    assert_eq!(held, named);

    // The sun turns as the frame starts to stand: the key re-bakes land in standing steps.
    let (mut rig, coarse, fine, s) = refade_three_on();
    rig.half.hold = false;
    rig.view.key = crate::bake::bake_key_of(KeyFar::Baked, sun(20.0));
    let refaded = rig.read().stats().landings[LANDED_REFADED];
    for _ in 0..5 {
        step_at(&mut rig, s + 3);
    }
    rig.half.hold = true;
    let st = rig.read().stats();
    assert_eq!(st.keys_baked, 3, "the three chunks' key re-bakes");
    assert_eq!(st.landings[LANDED_REFADED], refaded + 3);
    assert_eq!((st.fade_held, st.fade_flattened), (0, 0));
    let keyed = rig.store.blocks[&FAR];
    assert!(
        keyed.0 != fine.0 && keyed.0 != coarse.0,
        "at its job's place"
    );
    let head = pool_block(&rig, (keyed.0 + FADE_AT, BLOCK_HEAD_WORDS - FADE_AT));
    assert_eq!(head, [0; 14], "no fade word");
    assert_eq!(rig.store.words[&FAR][FADE_AT as usize], 0);
    assert!(!rig.queue.shader_fades.has(&FAR), "nothing in the book");
    assert_eq!(rig.queue.shader_fades.len(), 0);
    assert!(rig.store.kept.is_empty());
    assert!(is_free(&rig.store, fine), "the old block's place");
    assert!(is_free(&rig.store, coarse), "the kept place");
    let (held, named) = pool_books(&rig);
    assert_eq!(held, named, "after the landing");
    let (free, end) = (rig.store.free.clone(), rig.store.end_words);
    let mark = rig.half.applied.len();
    for frame in s + 4..s + 3 * FADE {
        step_at(&mut rig, frame);
        assert_eq!(rig.store.blocks[&FAR], keyed);
        assert_eq!(rig.queue.shader_fades.len(), 0);
        assert_eq!((&rig.store.free, rig.store.end_words), (&free, end));
        let (held, named) = pool_books(&rig);
        assert_eq!(held, named, "frame {frame}");
    }
    assert_eq!(rig.half.applied.len(), mark, "no write after it");
}
