//! The live queue (ADR-0046's scheduler), the fly-through's light, its records: stepped headless on
//! the software adapter as the window's frame steps it (the mirror synced, then
//! `svet_render::LightStoreMut::bake_queue_step` with no sample count, so each step is sized by its slice and waits on
//! nothing), its store read back against one-shot bakes of the same world.
//!
//! Every world here is a few hand-built boxes at test counts (64 samples a brick direction, a
//! coarse pass of 16); the rigs are `support::queue`'s.
//!
//! This binary reads the records and the step: the fades, the reach, eviction, digs and emitters, a
//! full pool, the step's stages and the flight's opening order.

use flythrough::test_support as support;

use support::queue::*;
use support::sync_now;
use svet_render::test_support::{FrameSetters, LightSetters};

use flythrough::cave::{ORE, ROCK};
use std::collections::{BTreeMap, BTreeSet};
use svet_render::MirrorWindow;
use svet_render::{BakeSettings, bake::QueueStats};
use svet_world::{AIR, ChunkCoord, Mode, World, WorldWriter};

/// The record words of `block` that hold a direction's value: each surface brick's six
/// direction words.
fn value_words(block: &[u32]) -> impl Iterator<Item = usize> + '_ {
    block[..512].iter().filter(|&&d| d != 0).flat_map(|&d| {
        let end = (d >> 11) as usize;
        end - svet_render::internals::BRICK_WORDS..end - svet_render::internals::BRICK_WORDS + 6
    })
}

/// The `rgb9e5` step of word `w`'s exponent.
fn step_of(w: u32) -> f32 {
    2f32.powi((w >> 27) as i32 - 24)
}

/// A fade the light pass runs, as [`record_fades`] saw it land: the chunk's block before the
/// landing, the pool's words at the place the new block's head names (what it fades from), the
/// pool's new block, the store's copy of it and the landing step's shader frame.
type Fade = (Vec<u32>, Vec<u32>, Vec<u32>, Vec<u32>, u32);

/// A landing's fade of `frames` frames in the light pass (ADR-0108), asserted on the pool's
/// fade words, not on a rendered frame: the pool holds the new block itself, written once;
/// the place its head names holds the old block's value words; the head's stamp is the
/// landing's shader frame plus one; and by the stamp and the shape (`fade_weight`, the
/// reference of the shader's test) the frame `k` after the landing's weighs the block at
/// `(k + 1) / frames` over the old one, a share of the change a frame, and the frame
/// `frames - 1` after it the block itself.
fn assert_fade(what: &str, (old, from, shown, to, landed): &Fade, frames: u32) {
    use svet_render::internals::{FADE_AT, FADE_SHAPE, fade_weight};
    assert_eq!(shown, to, "{what}: the pool holds the block");
    let (at, shape) = (shown[FADE_AT as usize], shown[FADE_SHAPE as usize]);
    assert_eq!(at, landed + 1, "{what}: stamped at the apply");
    assert_eq!(shape & 31, frames, "{what}: the fade's frames");
    for w in value_words(to) {
        assert_eq!(
            from[w], old[w],
            "{what}: word {w} of the block it fades from"
        );
    }
    for k in 0..frames - 1 {
        let want = (k + 1) as f32 / frames as f32;
        assert_eq!(
            fade_weight(at, shape, at - 1 + k),
            Some(want),
            "{what}: frame {k}"
        );
    }
    assert_eq!(
        fade_weight(at, shape, at - 1 + frames - 1),
        None,
        "{what}: ends at the block"
    );
}

/// Steps the queue until it is empty, a frame a step (a landing fades only where a frame was
/// shown since the step before it), recording each landing on `c` that keeps the block's
/// layout and fades: [`Fade`].
fn record_fades(q: &mut Q, c: [i32; 3]) -> Vec<Fade> {
    use svet_render::internals::{FADE_FROM, FADE_SHAPE};
    let mut fades = Vec::new();
    let mut target_before = q.target(c);
    for _ in 0..MAX_STEPS {
        q.frame.advance();
        q.step();
        let target = q.target(c);
        if target != target_before
            && let (Some(old), Some(t)) = (&target_before, &target)
            && old.len() == t.len()
            && old[..512] == t[..512]
            && t[FADE_SHAPE as usize] & 31 != 0
        {
            let shown = q.shown(c).expect("the pool's block");
            let at = shown[FADE_FROM as usize] as usize;
            assert_ne!(at, 0, "a block of the same layout fades from a block");
            let pool = svet_render::debug::read_store_pool(&q.frame);
            let from = pool[at..at + t.len()].to_vec();
            let landed = svet_render::debug::shader_frame(&q.frame);
            fades.push((old.clone(), from, shown, t.clone(), landed));
        }
        target_before = target;
        if q.q().empty() {
            break;
        }
    }
    assert!(q.q().empty(), "{:?}", q.q().stats());
    fades
}

/// The coarse block's refinement fades over `FADE` frames, and a dig's job (from the dig's
/// provisional block) over `DIG_FADE`: the light pass moves each record its share a frame from
/// the block kept in the pool, and ends at the new block.
#[test]
fn a_fade_moves_a_record_by_its_share_a_frame() {
    let (world, eye) = border_box();
    let Some(mut q) = rig(
        world,
        &Setup {
            coarse: COARSE,
            near: 0,
            ..Setup::at(eye)
        },
    ) else {
        return;
    };
    let refined = record_fades(&mut q, [1, 0, 0]);
    assert_eq!(refined.len(), 1, "chunk 1's coarse block is refined once");
    let (old, _, _, to, _) = &refined[0];
    assert!(
        value_words(to).any(|w| old[w] != to[w]),
        "the refinement changes a record"
    );
    assert_fade("the refinement", &refined[0], svet_render::internals::FADE);
    // A carve in the lit top of the box, inside chunk 1.
    q.edit(&box_op([70, 26, 37], [74, 30, 40], Mode::Carve));
    let dug = record_fades(&mut q, [1, 0, 0]);
    assert!(!dug.is_empty(), "the dig's job fades in");
    for (k, fade) in dug.iter().enumerate() {
        assert_fade(
            &format!("dig fade {k}"),
            fade,
            svet_render::internals::DIG_FADE,
        );
    }
}

/// One frame in the window's order: the queue's step, the encode at the same frame index (the
/// shader frame the step stamps a fade by), then the advance. The frame's display shot and the
/// step's stats.
fn frame_shot(q: &mut Q) -> (Vec<u8>, QueueStats) {
    let st = q.step();
    let light = svet_render::LightSettings::default();
    let params = q.frame.params(&q.gpu, &q.camera, &light);
    let mut enc = q.device.create_command_encoder(&Default::default());
    q.frame.encode(&mut enc, &q.gpu, &params, None);
    q.queue.submit([enc.finish()]);
    q.frame.advance();
    let shot = svet_render::debug::read_rgba8(&q.device, &q.queue, q.frame.target());
    (shot, st)
}

/// Plan 0131 Phase 2 (ADR-0108): the border box's coarse block refined in view, the frame
/// rendered each step in the window's order. The steps draw a fixed
/// count of samples, a 24th of chunk 1's refinement, so the refinement lands once the first
/// block's fade has ended and the image has stood still for `rules::MEAN_FRAMES` frames. Over
/// the 16 frames from the landing, every pixel the landing changes classes as `Fade` under
/// rule 3 (`support/rules.rs`), none as `Flash`, `Dip`, `Overshoot` or `Slow`, and each
/// channel of each pixel moves one way from its old value to its new: the light pass mixes
/// the old block and the new by the block's fade words, the pool written once (the pool's
/// block is the store's copy from the landing's step on). The image is still from the fade's
/// last frame. The rig shows the light under the identity tone map, the display byte `b` of a
/// light `(b / 255)^2.2`: decoded, no channel moves in one frame by more than a sixteenth of
/// its whole change (the mix is linear in the light), the 8-bit rounding of the four bytes read
/// the only tolerance.
#[test]
#[ignore = "sole: a refinement's landing fades in the light pass, the pool written once"]
fn a_refinement_fades_in_the_light_pass() {
    use support::rules::{F, MEAN_FRAMES, T_FADE, TraceClass, trace_classes};
    use svet_render::internals::{LANDED_FALLBACK, LANDED_REFADED};
    const C: [i32; 3] = [1, 0, 0];
    // The camera stands over chunk 0's end of the box and looks down chunk 1's top.
    let (world, _) = border_box();
    let eye = [58.5, 30.5, 48.5];
    let job = job_samples(world.world(), C, counts().brick_samples);
    let Some(mut q) = rig(
        world,
        &Setup {
            coarse: COARSE,
            near: 0,
            ..Setup::at(eye)
        },
    ) else {
        return;
    };
    // The identity tone map at an exposure that clamps no pixel of the box: the display byte
    // is the light's `pow(c, 1 / 2.2)`.
    let mut lighting = q.frame.lighting();
    lighting.tone_map = svet_render::settings::ToneMap::Identity;
    lighting.exposure = svet_render::exposure::Exposure::Manual(3.0);
    q.frame.set_lighting(lighting);
    q.samples = Some(job / 24);
    // The coarse block lands over the missing-light chain and fades from the chain's record,
    // in the shader's frames: every step is a frame, not encoded here.
    let mut st = q.step();
    let first = st.landings;
    for _ in 0..MAX_STEPS {
        if st.landings[LANDED_FALLBACK] > first[LANDED_FALLBACK] && st.fading == 0 {
            break;
        }
        q.frame.advance();
        st = q.step();
    }
    assert!(st.fading == 0 && q.target(C).is_some(), "the coarse block");
    assert_eq!(st.landings[LANDED_REFADED], first[LANDED_REFADED]);
    // Every frame's shot from here, and the frame the refinement lands in.
    let mut shots = Vec::new();
    let mut landing = None;
    while landing.is_none_or(|l| shots.len() < l + F + 16) {
        assert!(shots.len() < 80, "no refinement landed in 80 frames");
        let (shot, st) = frame_shot(&mut q);
        if landing.is_none() && st.landings[LANDED_REFADED] > first[LANDED_REFADED] {
            landing = Some(shots.len());
            assert_eq!(q.shown(C), q.target(C), "the pool holds the new block");
        }
        shots.push(shot);
    }
    let l = landing.expect("landed");
    let st = q.q().stats();
    assert_eq!(
        st.landings[LANDED_REFADED],
        first[LANDED_REFADED] + 1,
        "one refinement"
    );
    assert_eq!(q.shown(C), q.target(C), "the pool was written once");
    assert!(l >= MEAN_FRAMES, "the refinement lands at frame {l}");
    for k in l - MEAN_FRAMES..l - 1 {
        assert!(
            shots[k] == shots[k + 1],
            "still before the landing, frame {k}"
        );
    }
    // The fade's last frame, 15 after the landing's, shows the new block.
    for k in l + F - 1..shots.len() - 1 {
        assert!(shots[k] == shots[k + 1], "still from the fade's last frame");
    }
    let (old, new) = (&shots[l - 1], &shots[l + F - 1]);
    let pixels = old.len() / 4;
    let region: Vec<bool> = (0..pixels)
        .map(|i| old[i * 4..i * 4 + 3] != new[i * 4..i * 4 + 3])
        .collect();
    let changed = region.iter().filter(|r| **r).count();
    let far = (0..pixels)
        .filter(|&i| (0..3).any(|c| old[i * 4 + c].abs_diff(new[i * 4 + c]) >= 8))
        .count();
    println!(
        "landing at frame {l}: {changed} of {pixels} pixels change, {far} by 8 levels or more"
    );
    assert!(far >= 12, "{far} pixels change by 8 levels or more");
    let refs: Vec<&[u8]> = shots[l - MEAN_FRAMES..].iter().map(Vec::as_slice).collect();
    let classes = trace_classes(&refs, &region, T_FADE, F);
    let mut want = [0; 5];
    want[TraceClass::Fade.index()] = changed;
    assert_eq!(classes, want, "every changed pixel is one fade");
    // Each channel moves one way from the old value to the new, and in the decoded light by at
    // most a sixteenth of its whole change a frame. `light(b)` is the light byte `b` shows and
    // `half(b)` what half a level above it hides (the decode is convex, so the upper half is
    // the larger); the old and the new byte's rounding is divided with the share. 1e-5 is the
    // `f32` mix and `pow`.
    let light = |b: u8| (f64::from(b) / 255.0).powf(2.2);
    let half = |b: u8| ((f64::from(b) + 0.5) / 255.0).powf(2.2) - light(b);
    let mut most = 0.0f64;
    for k in l - 1..l + F - 1 {
        for i in (0..pixels).filter(|&i| region[i]) {
            for c in 0..3 {
                let at = i * 4 + c;
                let (a, b) = (shots[k][at], shots[k + 1][at]);
                assert!(
                    if new[at] >= old[at] { b >= a } else { b <= a },
                    "frame {} pixel {i} channel {c} turns back: {a} to {b}",
                    k + 1 - l
                );
                let (o, n) = (old[at], new[at]);
                let moved = (light(b) - light(a)).abs();
                let share = (light(n) - light(o)).abs() / F as f64;
                let bar = share + half(a) + half(b) + (half(o) + half(n)) / F as f64 + 1e-5;
                assert!(
                    moved <= bar,
                    "frame {} pixel {i} channel {c}: {a} to {b} of {o} to {n} moves {moved:.6} \
                     of light, over {bar:.6}",
                    k + 1 - l
                );
                most = most.max(moved / bar);
            }
        }
    }
    println!("the largest one-frame move of the decoded light: {most:.3} of its bar");
}

/// Plan 0131 Phase 6 (ADR-0076 rule 1). The border box from the refinement test's eye, the
/// frame rendered each step in the window's order until the queue is empty and no block
/// fades, then a fade's frames more. Every block's stamp reads 0 in the pool by then and
/// its table word carries no fading flag (a fade's end writes both, so a tap of a settled
/// block stops at the table word), and the 32 frames after that are bit-identical.
#[test]
fn a_still_camera_after_the_landings_renders_identical_frames() {
    use svet_render::internals::{FADE, FADE_AT};
    // `bake::record`'s chunk table: its first word and a word's fading flag.
    const TABLE_AT: usize = 16;
    const TABLE_FADING: u32 = 1 << 30;
    let (world, _) = border_box();
    let Some(mut q) = rig(
        world,
        &Setup {
            coarse: COARSE,
            near: 0,
            ..Setup::at([58.5, 30.5, 48.5])
        },
    ) else {
        return;
    };
    let mut lighting = q.frame.lighting();
    lighting.tone_map = svet_render::settings::ToneMap::Identity;
    lighting.exposure = svet_render::exposure::Exposure::Manual(3.0);
    q.frame.set_lighting(lighting);
    let mut ended = false;
    for _ in 0..MAX_STEPS {
        let (_, st) = frame_shot(&mut q);
        if q.q().empty() && st.fading == 0 {
            ended = true;
            break;
        }
    }
    assert!(ended, "the landings end: {:?}", q.q().stats());
    for _ in 0..FADE {
        frame_shot(&mut q);
    }
    for c in [[0, 0, 0], [1, 0, 0]] {
        let block = q.shown(c).expect("the chunk's block in the pool");
        assert_eq!(block[FADE_AT as usize], 0, "chunk {c:?}: the stamp");
    }
    let pool = svet_render::debug::read_store_pool(&q.frame);
    let size = [pool[8], pool[9], pool[10]].iter().product::<u32>() as usize;
    let table = &pool[TABLE_AT..TABLE_AT + size];
    assert!(table.iter().any(|&w| w != 0), "the table names blocks");
    assert!(
        table.iter().all(|&w| w & TABLE_FADING == 0),
        "no table word carries the fading flag: {table:?}"
    );
    assert!(
        q.q().stats().landings.iter().sum::<u64>() > 0,
        "blocks landed"
    );
    let (first, _) = frame_shot(&mut q);
    assert!(
        first.chunks(4).any(|p| p[..3] != [0, 0, 0]),
        "the frame shows the box"
    );
    for k in 1..32 {
        let (shot, st) = frame_shot(&mut q);
        assert_eq!(st.fading, 0, "frame {k}: nothing fades");
        assert!(shot == first, "frame {k} differs from the first");
    }
}

/// ADR-0053's arrival. Chunk 0 holds a small rock slab under an ore cube, chunk 1 a large rock
/// floor (at 4096 samples a brick direction, many submits' work), so chunk 0's block lands
/// first (asserted). Under `chain`, chunk 1's first block fades from the chain's value at its
/// landing, chunk 0's summary through its face neighbour: on the step it lands, every value word
/// of its records shows `fallback + (block - fallback) / FADE` within one `rgb9e5` step, not the
/// block's value. Under `black` that step shows the block itself. The
/// pool holds the block itself and the light pass shows the mix. Asserted on the pool's fade
/// words, not on a rendered frame: the block's head names no from block and carries that
/// chain value as its `FADE_CHAIN` record, its shape `FADE` frames, and its stamp, the
/// landing's shader frame plus one, puts the landing's frame at a weight of `1 / FADE` and
/// the frame `FADE - 1` later at the block (`fade_weight`, the reference of the shader's
/// test).
#[test]
fn a_first_block_fades_from_its_fallback() {
    use svet_render::internals::{
        BRICK_WORDS, FADE, FADE_AT, FADE_CHAIN, FADE_FROM, FADE_SHAPE, fade_weight,
    };
    use svet_render::{debug::LightSummaries, settings::MissingLight};
    let modes = [MissingLight::Chain, MissingLight::Black];
    for mode in modes {
        let (mut writer, _residency) = world_of([2, 1, 1], AIR).into_writer();
        fill(&mut writer, [16, 12, 16], [28, 16, 28], ROCK);
        fill(&mut writer, [20, 22, 20], [24, 26, 24], ORE);
        fill(&mut writer, [68, 12, 4], [124, 16, 60], ROCK);
        let Some(mut q) = rig(
            writer,
            &Setup {
                counts: BakeSettings {
                    brick_samples: 4096,
                    ..counts()
                },
                ..Setup::at([10.5, 30.5, 22.5])
            },
        ) else {
            return;
        };
        q.frame.light_mut().set_missing_light(mode);
        let mut landed = false;
        for _ in 0..MAX_STEPS {
            let before = q.target([0, 0, 0]);
            // A step a frame: a landing fades in the light pass only where a frame was shown
            // since the step before it.
            q.frame.advance();
            q.step();
            if q.target([1, 0, 0]).is_some() {
                assert!(
                    before.is_some(),
                    "{mode:?}: chunk 0's block lands before chunk 1's (the rig's premise)"
                );
                landed = true;
                break;
            }
        }
        assert!(landed, "{mode:?}: chunk 1's block lands");
        let to = q.target([1, 0, 0]).expect("chunk 1's target");
        let shown = q.shown([1, 0, 0]).expect("chunk 1's pool block");
        if mode == MissingLight::Black {
            assert_eq!(shown, to, "black: the first block is written directly");
            continue;
        }
        let a0 = *q
            .frame
            .light()
            .store()
            .light()
            .summary([0, 0, 0])
            .expect("chunk 0's summary");
        let mut only_a0 = LightSummaries::default();
        only_a0.set([0, 0, 0], Some(a0));
        let fallback = only_a0
            .chain([1, 0, 0], mode)
            .expect("the chain has chunk 0's value");
        // The pool's head holds the fade: the chain's record, no from block, `FADE` frames,
        // and a stamp that puts the landing's frame at `1 / FADE`.
        let head = |w: u64| shown[w as usize];
        let chain = &shown[FADE_CHAIN as usize..FADE_CHAIN as usize + BRICK_WORDS];
        assert_eq!(chain, &fallback[..], "the head's chain record");
        assert_eq!(head(FADE_FROM), 0, "no from block");
        assert_eq!(head(FADE_SHAPE) & 31, FADE);
        let (at, shape) = (head(FADE_AT), head(FADE_SHAPE));
        let landing = svet_render::debug::shader_frame(&q.frame);
        assert_eq!(at, landing + 1, "stamped at the apply");
        assert_eq!(fade_weight(at, shape, at - 1 + FADE - 2), Some(15.0 / 16.0));
        assert_eq!(fade_weight(at, shape, at - 1 + FADE - 1), None, "the block");
        let t = fade_weight(at, shape, at - 1).expect("the landing's frame fades");
        let (mut checked, mut differ, mut moved) = (0, 0, 0);
        for &d in &to[..512] {
            if d == 0 {
                continue;
            }
            let start = (d >> 11) as usize - BRICK_WORDS;
            for f in 0..6 {
                let w = start + f;
                let from = if fallback[6] >> (16 + f) & 1 != 0 {
                    svet_render::internals::rgb9e5_unpack(fallback[f])
                } else {
                    [0.0; 3]
                };
                let target = svet_render::internals::rgb9e5_unpack(to[w]);
                // What the frame shows: the light pass's mix of the head's chain record and
                // the pool's word at the landing frame's weight.
                assert_eq!(shown[w], to[w], "the pool holds the block");
                let c = svet_render::internals::rgb9e5_unpack(chain[f]);
                let c = if chain[6] >> (16 + f) & 1 != 0 {
                    c
                } else {
                    [0.0; 3]
                };
                let got = [0, 1, 2].map(|k| c[k] * (1.0 - t) + target[k] * t);
                let ulp = step_of(shown[w]);
                for k in 0..3 {
                    let want = from[k] + (target[k] - from[k]) / FADE as f32;
                    assert!(
                        (got[k] - want).abs() <= ulp * 1.0001 + want.abs() * 1e-6,
                        "word {w} channel {k}: {} against {want} (fallback {}, block {})",
                        got[k],
                        from[k],
                        target[k]
                    );
                }
                checked += 1;
                // A word whose fallback and block differ: the fade has not reached the block.
                if from != target {
                    differ += 1;
                    moved += usize::from(got != target);
                }
            }
        }
        assert!(checked > 100, "{checked} value words");
        assert!(
            differ > 20,
            "{differ} words whose fallback and block differ"
        );
        assert!(
            moved > differ / 2,
            "{moved} of {differ} differing words not yet at the block"
        );
    }
}

/// Chunk 0's wall faces an ore block in chunk 1 across their border. With the mirror taking one
/// chunk a sync, nearest the focus first, chunk 0 is mirrored and chunk 1 waits: chunk 0 is not
/// baked (its reach holds a chunk waiting to upload) and is held as blocked. Once chunk 1 is
/// mirrored, both bake, bit-identical to a one-shot bake with both present from the start, and
/// chunk 0's wall is lit.
#[test]
fn a_chunk_waits_for_its_reach() {
    let (mut writer, _residency) = world_of([2, 1, 1], AIR).into_writer();
    fill(&mut writer, [40, 8, 8], [48, 56, 56], ROCK);
    fill(&mut writer, [70, 28, 28], [74, 36, 36], ORE);
    let Some(mut q) = rig(
        writer,
        &Setup {
            sync_budget: 1,
            ..Setup::at([20.5, 32.5, 32.5])
        },
    ) else {
        return;
    };
    let (c0, c1) = (ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0]));
    assert!(
        q.gpu.is_mirrored(c0) && q.gpu.is_pending(c1),
        "one chunk a sync"
    );
    for _ in 0..40 {
        q.step_with(false);
    }
    assert!(q.gpu.is_pending(c1));
    assert_eq!(
        q.frame.light().store().block(c0),
        None,
        "chunk 0 waits for its reach"
    );
    assert_eq!(q.q().tracks(c0), ["blocked"]);
    let n = q.settle();
    println!("settled {n} steps after chunk 1 arrived");
    let got = q.blocks();
    assert_eq!(got.len(), 2);
    assert_eq!(got, q.fresh(), "against a one-shot bake with both present");
    let lit = value_words(&got[&c0.0])
        .filter(|&w| got[&c0.0][w] != 0)
        .count();
    assert!(lit > 0, "chunk 0's wall is lit by chunk 1's ore");
}

/// A 3 x 3 x 3 world at light radius 1, the camera in the centre chunk: the centre's rock wall
/// faces an ore block in chunk (2, 1, 1), which is LOD-only, as a streamer leaves a chunk past
/// its full radius (0 chunks here, so the centre's reach crosses it). Under `full` the centre
/// waits over 50 steps; under `partial` it bakes from its resident reach, flagged partial.
/// Loading the neighbour full re-queues it as a refinement: settled, its block equals a
/// one-shot bake of the whole rig, its wall is lit by the ore, and its flag is gone.
#[test]
fn a_partial_reach_chunk_bakes_and_is_rebaked_when_its_reach_arrives() {
    fn but_lod(c: ChunkCoord) -> bool {
        c != ChunkCoord([2, 1, 1])
    }
    fn every(_: ChunkCoord) -> bool {
        true
    }
    let scene = || {
        let (mut writer, _residency) = world_of([3, 3, 3], AIR).into_writer();
        fill(&mut writer, [104, 72, 72], [112, 120, 120], ROCK);
        fill(&mut writer, [134, 92, 92], [138, 100, 100], ORE);
        writer
    };
    let (center, lod) = (ChunkCoord([1, 1, 1]), ChunkCoord([2, 1, 1]));
    let writer = scene();
    support::make_lod(writer.world(), |c| c == lod);
    let Some(mut q) = rig(
        writer,
        &Setup {
            light_radius: 1,
            ..Setup::at([96.5, 96.5, 96.5])
        },
    ) else {
        return;
    };
    q.resident = Some(but_lod);
    q.full_radius = Some(0);
    assert!(q.gpu.is_lod(lod), "the neighbour is LOD-only");
    assert!(q.gpu.is_mirrored(center) && !q.gpu.is_lod(center));
    for _ in 0..50 {
        q.step();
    }
    assert_eq!(
        q.frame.light().store().block(center),
        None,
        "under full the centre waits for its reach"
    );
    assert_eq!(q.q().stats().partial_opened, 0);
    q.frame
        .light_mut()
        .set_bake_reach(svet_render::bake::ReachMode::Partial);
    let n = q.settle();
    println!("partial: settled in {n} steps, {:?}", q.q().stats());
    assert!(
        q.frame.light().store().block(center).is_some(),
        "under partial the centre bakes"
    );
    assert!(
        q.q().tracks(center).contains(&"partial"),
        "flagged partial: {:?}",
        q.q().tracks(center)
    );
    let requeued = q.q().stats().partial_requeued;
    // The neighbour arrives full.
    let full = scene()
        .world()
        .store()
        .remove(lod)
        .expect("the twin holds the chunk");
    let full = full.read().expect("the chunk's lock").clone();
    q.world.remove_lod(lod);
    q.world.store().insert(lod, full);
    q.resident = Some(every);
    q.step();
    assert!(
        q.gpu.is_mirrored(lod) && !q.gpu.is_lod(lod),
        "the neighbour is full"
    );
    assert!(
        q.q().stats().partial_requeued > requeued,
        "the arrival re-queues the centre: {:?}",
        q.q().stats()
    );
    let n = q.settle();
    println!("re-queued: settled in {n} steps, {:?}", q.q().stats());
    assert!(
        !q.q().tracks(center).contains(&"partial"),
        "its reach is whole: {:?}",
        q.q().tracks(center)
    );
    let got = q.blocks();
    let fresh = q.fresh();
    assert_eq!(
        got.get(&center.0),
        fresh.get(&center.0),
        "against a one-shot bake of the whole rig"
    );
    let block = &got[&center.0];
    let lit = value_words(block).filter(|&w| block[w] != 0).count();
    assert!(lit > 0, "the centre's wall is lit by the ore");
}

/// A window of 3 chunks following the focus over four chunks in a row (chunk 3 air): with the
/// focus at chunk 1 the queue bakes chunks 0 to 2. Moving the focus to chunk 2 drops chunk 0
/// from the mirror: its block is gone, no per-chunk set of the queue holds it, chunk 3 (air)
/// is known faceless, and once the queue is empty every pool word is a block's, the header's or
/// free, so chunk 0's place was not leaked. Moving back to chunk 1 drops chunk 3 the same way.
#[test]
fn an_evicted_chunk_frees_its_block_and_its_bookkeeping() {
    let (mut writer, _residency) = world_of([4, 1, 1], AIR).into_writer();
    for x in 0..3 {
        fill(
            &mut writer,
            [x * 64 + 16, 16, 16],
            [x * 64 + 48, 48, 48],
            ROCK,
        );
    }
    fill(&mut writer, [80, 28, 48], [90, 36, 50], ORE);
    let Some(mut q) = rig(
        writer,
        &Setup {
            window: Some(MirrorWindow::Follow { side: 3 }),
            ..Setup::at([96.5, 32.5, 32.5])
        },
    ) else {
        return;
    };
    let all: Vec<[i32; 3]> = (-1..5).map(|x| [x, 0, 0]).collect();
    let accounted = |q: &Q| {
        let store = q.frame.light().store();
        let used = store.stats(0, 0, 0).bytes / 4;
        assert_eq!(
            used + store.free_words(),
            store.capacity() / 4,
            "every pool word is the header's, a block's or free"
        );
    };
    q.settle();
    assert!(
        q.frame
            .light()
            .store()
            .block(ChunkCoord([0, 0, 0]))
            .is_some()
    );
    accounted(&q);
    q.camera.position.x = 160.5;
    q.step();
    let gone = ChunkCoord([0, 0, 0]);
    assert!(!q.gpu.is_mirrored(gone));
    assert_eq!(
        q.frame.light().store().block(gone),
        None,
        "the evicted block is dropped"
    );
    q.settle();
    assert_eq!(
        q.q().tracks(gone),
        Vec::<&str>::new(),
        "chunk 0 left behind"
    );
    assert_eq!(q.q().tracks(ChunkCoord([3, 0, 0])), ["faceless"]);
    q.assert_places_apart(&all);
    accounted(&q);
    q.camera.position.x = 96.5;
    q.settle();
    let gone = ChunkCoord([3, 0, 0]);
    assert!(!q.gpu.is_mirrored(gone));
    assert_eq!(
        q.q().tracks(gone),
        Vec::<&str>::new(),
        "chunk 3 left behind"
    );
    assert!(
        q.frame
            .light()
            .store()
            .block(ChunkCoord([0, 0, 0]))
            .is_some(),
        "chunk 0 baked again"
    );
    q.assert_places_apart(&all);
    accounted(&q);
}

// ---- Digs on the queue: rings 1 to 3 ----

/// A rock bar of two chunks with a tunnel along x: an ore block at its west end, a plug at
/// x 30..32, and the tunnel's far end past x 72. The camera sits in the tunnel west of the plug.
fn tunnel() -> (WorldWriter, [f32; 3]) {
    let (mut writer, _residency) = world_of([2, 1, 1], ROCK).into_writer();
    writer
        .apply(&box_op([8, 28, 28], [110, 34, 34], Mode::Carve))
        .expect("the tunnel");
    fill(&mut writer, [10, 30, 30], [12, 32, 32], ORE);
    fill(&mut writer, [30, 28, 28], [32, 34, 34], ROCK);
    (writer, [20.5, 31.5, 31.5])
}

/// The records of bricks at world brick x 9 and beyond (voxel x from 72): the tunnel's far end.
fn far_end(blocks: &BTreeMap<[i32; 3], Vec<u32>>) -> BTreeMap<([i32; 3], usize), Vec<u32>> {
    let mut out = BTreeMap::new();
    for (&c, block) in blocks {
        for (slot, &d) in block[..512].iter().enumerate() {
            let b = svet_world::layout::brick_of_slot(slot);
            if d == 0 || c[0] * 8 + b[0] < 9 {
                continue;
            }
            let end = (d >> 11) as usize;
            out.insert(
                (c, slot),
                block[end - svet_render::internals::BRICK_WORDS..end].to_vec(),
            );
        }
    }
    out
}

/// The tunnel's far end, dark behind the plug. A window carved in the plug (a lit brick
/// touched, so ring 3 re-bakes the chunks within the light radius): once the queue is empty
/// the far end's records equal a one-shot bake's of the opened world, and some are lit. The
/// plug put back: once the queue is empty they equal the first bake's again.
#[test]
fn a_break_through_reaches_the_far_wall() {
    let (world, eye) = tunnel();
    let Some(mut q) = rig(world, &Setup::at(eye)) else {
        return;
    };
    q.settle();
    let dark = far_end(&q.blocks());
    assert!(dark.len() >= 20, "{} far bricks", dark.len());
    assert_eq!(
        dark,
        far_end(&q.fresh()),
        "the first bake against a one-shot bake"
    );
    q.edit(&box_op([30, 30, 30], [32, 32, 32], Mode::Carve));
    let mut reach = 0;
    while !q.q().empty() {
        reach = reach.max(q.step().reach);
    }
    assert!(reach > 0, "the window opens ring 3");
    let open = far_end(&q.blocks());
    assert_eq!(
        open,
        far_end(&q.fresh()),
        "the far end against a one-shot bake"
    );
    let lit = open
        .values()
        .filter(|r| r[..6].iter().any(|&w| w != 0))
        .count();
    let lit_before = dark
        .values()
        .filter(|r| r[..6].iter().any(|&w| w != 0))
        .count();
    println!(
        "far bricks {}, lit {lit_before} before, {lit} through the window",
        open.len()
    );
    assert!(lit > lit_before, "the window lights the far end");
    q.edit(&box_op([30, 30, 30], [32, 32, 32], Mode::Fill(ROCK)));
    q.settle();
    assert_eq!(far_end(&q.blocks()), dark, "the plug put back");
}

/// A carve in the tunnel's dark far end, which no emitter reaches past the plug: the queue
/// re-bakes rings 1 and 2 and opens no ring-3 chunk, and its blocks equal a one-shot bake's.
#[test]
fn a_dark_carve_opens_no_reach() {
    let (world, eye) = tunnel();
    let Some(mut q) = rig(world, &Setup::at(eye)) else {
        return;
    };
    q.settle();
    let before = q.frame.light().store().block(ChunkCoord([1, 0, 0]));
    q.edit(&box_op([100, 30, 30], [104, 34, 37], Mode::Carve));
    let (mut digs, mut reach, mut baked) = (0, 0, BTreeSet::new());
    while !q.q().empty() {
        let st = q.step();
        digs = digs.max(st.digs);
        reach = reach.max(st.reach);
        baked.extend(q.q().jobs().into_iter().map(|c| c.0));
        assert!(baked.len() < 1000);
    }
    println!("digs {digs}, reach {reach}, jobs {baked:?}, chunk 1 at {before:?}");
    assert!(digs > 0, "the carve's rings re-bake");
    assert_eq!(reach, 0, "a dark carve opens no ring 3");
    assert_eq!(q.blocks(), q.fresh(), "against a one-shot bake");
}

/// A rock slab under one ore block, in one chunk. Once the queue is empty the slab's top is
/// lit; the ore carved away, once the queue is empty every record of the chunk reads 0.
#[test]
fn an_emitter_dug_away_darkens_what_it_lit() {
    let (mut writer, _residency) = world_of([1, 1, 1], AIR).into_writer();
    fill(&mut writer, [8, 8, 20], [40, 40, 21], ROCK);
    fill(&mut writer, [22, 22, 30], [24, 24, 32], ORE);
    let Some(mut q) = rig(writer, &Setup::at([30.5, 30.5, 50.5])) else {
        return;
    };
    q.settle();
    let block = &q.blocks()[&[0, 0, 0]];
    let lit = value_words(block).filter(|&w| block[w] != 0).count();
    // The slab's 16 bricks face the ore with their +z.
    assert!(lit >= 16, "{lit} lit directions");
    q.edit(&box_op([22, 22, 30], [24, 24, 32], Mode::Carve));
    q.settle();
    let block = &q.blocks()[&[0, 0, 0]];
    let still: Vec<usize> = value_words(block).filter(|&w| block[w] != 0).collect();
    assert!(still.is_empty(), "{} words still lit", still.len());
}

/// Four chunks in a row: rock blocks of 2 x 2 x 3 bricks in chunk 1, 3 x 3 x 3 in chunk 2 and
/// 2 x 2 x 2 in chunk 3, so chunk 1's block is a little larger than chunk 3's, and chunk 2's
/// grows when a carve opens its centre brick.
fn pool_world() -> WorldWriter {
    let (mut writer, _residency) = world_of([4, 1, 1], AIR).into_writer();
    fill(&mut writer, [80, 16, 16], [96, 32, 40], ROCK);
    fill(&mut writer, [136, 16, 16], [160, 40, 40], ROCK);
    fill(&mut writer, [208, 16, 16], [224, 32, 32], ROCK);
    writer
}

/// [`pool_world`] under a window of 3 chunks following the focus, the pool sized so that, with
/// the camera at chunk 2, chunks 2 (full count) and 3 (coarse) take places and chunk 1's block
/// does not fit. While the pool refuses chunk 1 the queue goes on: it refines chunk 3 (a place
/// of chunk 3's size fits), reads it back and fades it, and no step fails. A carve into chunk
/// 2's centre brick asks for a larger provisional block, which the pool refuses: chunk 2 keeps
/// its block where the chunk table points and its dig waits. No two chunks ever hold the same
/// pool word. The camera moved to chunk 1 drops chunk 3, whose freed place merges with the room
/// left: the dig re-bakes and chunk 1 bakes.
#[test]
fn a_full_pool_keeps_the_queue_alive() {
    let eye = [168.5, 28.5, 56.5];
    let setup = Setup {
        window: Some(MirrorWindow::Follow { side: 3 }),
        coarse: COARSE,
        near: 0,
        ..Setup::at(eye)
    };
    // The blocks' sizes, from a queue with room.
    let Some(mut probe) = rig(pool_world(), &setup) else {
        return;
    };
    let size = |q: &Q, x: i32| {
        q.frame
            .light()
            .store()
            .block(ChunkCoord([x, 0, 0]))
            .expect("a block")
            .1
    };
    probe.settle();
    let (w2, w3) = (size(&probe, 2), size(&probe, 3));
    probe.camera.position.x = 96.5;
    probe.settle();
    let w1 = size(&probe, 1);
    let head = probe.frame.light().store().stats(0, 0, 0).bytes / 4 - w1 - w2;
    println!("words: header {head}, chunk 1 {w1}, 2 {w2}, 3 {w3}");
    drop(probe);
    let spare = w3 + 4;
    assert!(
        w1 > spare && w1 <= spare + w3,
        "chunk 1's block fits only with chunk 3's place"
    );
    assert!(w2 >= w1, "chunk 2's place would hold chunk 1's block");
    let Some(mut q) = rig(
        pool_world(),
        &Setup {
            pool_bytes: (head + w2 + w3 + spare) * 4,
            ..setup
        },
    ) else {
        return;
    };
    let all: Vec<[i32; 3]> = (0..5).map(|x| [x, 0, 0]).collect();
    let (c1, c2, c3) = (
        ChunkCoord([1, 0, 0]),
        ChunkCoord([2, 0, 0]),
        ChunkCoord([3, 0, 0]),
    );
    let (mut faded, mut st) = (0, QueueStats::default());
    for _ in 0..200 {
        // A frame a step: a landing fades only where a frame was shown since the step before.
        q.frame.advance();
        st = q.step();
        q.assert_places_apart(&all);
        faded = faded.max(st.fading);
        if st.jobs == 0 && st.fading == 0 && !q.frame.light().store().is_coarse(c3) {
            break;
        }
    }
    println!(
        "refused {}, faded {faded}, baked {}",
        st.pool_full, st.baked
    );
    assert!(st.pool_full > 0, "the pool refuses chunk 1");
    assert_eq!(q.frame.light().store().block(c1), None);
    assert!(faded > 0, "chunk 3's refinement fades while chunk 1 waits");
    assert!(!q.frame.light().store().is_coarse(c3), "chunk 3 refined");
    assert_eq!(
        st.baked, 3,
        "chunk 2, chunk 3's coarse pass and its refinement"
    );
    let place = q.frame.light().store().block(c2);
    let refused = st.pool_full;
    q.edit(&box_op([146, 26, 30], [150, 30, 41], Mode::Carve));
    for _ in 0..20 {
        st = q.step();
        q.assert_places_apart(&all);
    }
    assert!(st.pool_full > refused, "the dig's larger block is refused");
    assert_eq!(st.digs, 1, "chunk 2's dig waits");
    assert_eq!(
        q.frame.light().store().block(c2),
        place,
        "chunk 2 keeps its block"
    );
    q.camera.position.x = 96.5;
    for _ in 0..200 {
        st = q.step();
        q.assert_places_apart(&all);
        if q.frame.light().store().block(c1).is_some() && st.jobs == 0 && st.digs == 0 {
            break;
        }
    }
    assert_eq!(q.frame.light().store().block(c3), None, "chunk 3 evicted");
    assert_eq!(st.digs, 0, "the dig re-baked once chunk 3's place was free");
    assert!(
        q.frame.light().store().block(c1).is_some(),
        "chunk 1 bakes once the dig's old place is free"
    );
}

/// 20 steps of the row with the coarse pass on from the start, timed from outside each
/// `bake_queue_step` call: each step's stages and opening flag, its own time, and the queue's
/// openings before and after.
fn staged_steps() -> Option<(Vec<(svet_render::debug::StepStages, f64)>, u64)> {
    let mut q = rig(
        row(&[0, 1, 2, 3, 4, 5]),
        &Setup {
            coarse: COARSE,
            ..Setup::at(ROW_EYE)
        },
    )?;
    let before = q.q().stats().openings;
    let mut steps = Vec::new();
    for _ in 0..20 {
        let st = q.step();
        steps.push((st.stages, q.last_step_ms));
    }
    let openings = q.q().stats().openings - before;
    Some((steps, openings))
}

/// A nanosecond in ms: `Instant`'s tick. A step's stages are laps of one clock from the step's
/// start to its last lap, and `total_ms` is that span, so the two differ by rounding only.
const TICK_MS: f64 = 1e-6;

/// Over 20 steps each step's stages sum to its own span (`total_ms`, the step's start to its
/// last lap) within a tick, and no stage reads negative. The call's time from outside is
/// printed, not compared.
#[test]
fn the_step_s_stages_sum_to_its_time() {
    let Some((steps, _)) = staged_steps() else {
        return;
    };
    let sum: f64 = steps.iter().map(|(s, _)| s.sum()).sum();
    let total: f64 = steps.iter().map(|(s, _)| s.total_ms).sum();
    let own: f64 = steps.iter().map(|(_, ms)| ms).sum();
    println!("stages {sum:.4} ms, span {total:.4} ms, own {own:.4} ms over 20 steps");
    for (s, _) in &steps {
        for (k, ms) in s.ms.iter().enumerate() {
            assert!(
                *ms >= 0.0,
                "{} reads {ms}",
                svet_render::debug::STEP_STAGES[k]
            );
        }
    }
    for (s, _) in &steps {
        assert!(
            (s.sum() - s.total_ms).abs() <= TICK_MS,
            "stages {} ms against the step's span {} ms",
            s.sum(),
            s.total_ms
        );
    }
}

/// Over 20 steps of which some open and some do not, the opening and other counts sum to 20
/// and match the steps whose opening ran (the queue's count of openings), and each side's
/// steps' stages sum to their spans within a tick (the call's time from outside printed).
#[test]
fn the_stages_split_by_opening() {
    let Some((steps, openings)) = staged_steps() else {
        return;
    };
    let (open, not): (Vec<_>, Vec<_>) = steps.iter().partition(|(s, _)| s.opened);
    println!(
        "{} opened, {} not, {openings} openings",
        open.len(),
        not.len()
    );
    assert!(
        !open.is_empty() && !not.is_empty(),
        "the rig has both kinds of step"
    );
    assert_eq!(open.len() + not.len(), 20);
    assert_eq!(open.len() as u64, openings);
    for (what, side) in [("opening", &open), ("other", &not)] {
        let sum: f64 = side.iter().map(|(s, _)| s.sum()).sum();
        let total: f64 = side.iter().map(|(s, _)| s.total_ms).sum();
        let own: f64 = side.iter().map(|(_, ms)| ms).sum();
        println!("{what}: stages {sum:.4} ms, span {total:.4} ms, own {own:.4} ms");
        assert!(
            (sum - total).abs() <= TICK_MS * side.len() as f64,
            "{what}: stages {sum} ms against the steps' span {total} ms"
        );
        assert!(
            side.iter().all(|(s, _)| s.opened == (what == "opening")),
            "{what}: the flag"
        );
    }
}

/// `n` chunks in a row along x, a rock block in each and an ore plate in chunk 2, mirrored one
/// chunk a sync nearest the camera (in chunk 2) first, `syncs` times: 7 syncs of 8, chunk 7
/// waits to upload and the chunks within the light radius of it (5 and 6) wait for their
/// reach.
fn row_n(n: i64, syncs: usize, setup: Setup) -> Option<Q> {
    let (mut writer, _residency) = world_of([n as i32, 1, 1], AIR).into_writer();
    for x in 0..n {
        fill(
            &mut writer,
            [x * 64 + 16, 16, 16],
            [x * 64 + 48, 48, 48],
            ROCK,
        );
    }
    fill(&mut writer, [140, 28, 48], [150, 36, 50], ORE);
    let mut q = rig(
        writer,
        &Setup {
            sync_budget: 1,
            ..setup
        },
    )?;
    for _ in 1..syncs {
        sync_now(&mut q.gpu, &q.world).expect("the mirror fits");
    }
    Some(q)
}

/// Mirrors one chunk: one sync at the rig's budget.
fn sync_one(q: &mut Q) {
    sync_now(&mut q.gpu, &q.world).expect("the mirror fits");
}

/// Nine chunks in a row, chunks 7 and 8 waiting to upload: once the queue has baked chunks 0
/// to 4 and checked 5 and 6, 100 further steps on a still mirror scan nothing, walk no reach
/// and score nothing. Evicting chunk 3 makes the next step scan exactly that chunk and free
/// its block, no other. Mirroring chunk 7 re-checks exactly the candidates within the light
/// radius and one of it, chunks 5, 6 and 7, each once: 5 bakes, 6 and 7 wait for chunk 8.
#[test]
fn a_still_step_scans_nothing() {
    let Some(mut q) = row_n(9, 7, Setup::at(ROW_EYE)) else {
        return;
    };
    let blocks = |q: &Q| -> Vec<i32> {
        (0..9)
            .filter(|&x| {
                q.frame
                    .light()
                    .store()
                    .block(ChunkCoord([x, 0, 0]))
                    .is_some()
            })
            .collect()
    };
    for _ in 0..300 {
        q.step_with(false);
    }
    let st = q.q().stats();
    assert_eq!((st.jobs, st.fading), (0, 0), "drained: {st:?}");
    assert_eq!(
        blocks(&q),
        [0, 1, 2, 3, 4],
        "chunks 5 and 6 wait for their reach"
    );
    for n in 0..100 {
        let st = q.step_with(false);
        assert_eq!(
            (st.scanned, st.reach_checks, st.rebuilt, st.visited),
            (0, 0, 0, 0),
            "still step {n}: {st:?}"
        );
    }
    q.gpu.apply_events(&svet_world::StreamEvents {
        evicted: vec![ChunkCoord([3, 0, 0])],
        ..Default::default()
    });
    let st = q.step_with(false);
    assert_eq!(st.scanned, 1, "the eviction's step scans its chunk");
    assert_eq!(
        blocks(&q),
        [0, 1, 2, 4],
        "chunk 3's block is freed, no other"
    );
    sync_one(&mut q);
    assert!(
        q.gpu.is_mirrored(ChunkCoord([7, 0, 0])),
        "chunk 7 is mirrored"
    );
    assert!(
        q.gpu.is_pending(ChunkCoord([8, 0, 0])),
        "chunk 8 still waits"
    );
    let mut checks = 0;
    for _ in 0..40 {
        checks += q.step_with(false).reach_checks;
    }
    assert_eq!(checks, 3, "chunks 5, 6 and 7 are checked again, once each");
    assert_eq!(blocks(&q), [0, 1, 2, 4, 5], "chunk 5 bakes");
}

/// The eight-chunk row with chunk 7 waiting to upload, at 1024 samples a brick direction and
/// the smallest slice: one job opens at a time, nearest first with the view's tie (2, 3, 1,
/// 4, 0), as the start commit opens them, and each candidate's reach is walked once over the
/// run (0 to 6).
///
/// What is counted is the candidates the order scores (`visited`), each once: the pool at the
/// first opening is chunks 0 to 6 in two order cells (0 to 3 and 4 to 7), and a walk scores a
/// cell's candidates when it first reaches the cell, so the still stretch, the mirror still
/// and jobs ending between openings, scores exactly 7 in all; a walk started again on the
/// still mirror would read more. No step changes the order's leads (`rebuilt` 0 throughout),
/// and the 40 still steps after score nothing. Mirroring chunk 7 adds it to the scanned cell
/// 4 to 7, so its arrival starts that cell's walk again once: the first step that scores
/// after it scores exactly chunks 5, 6 and 7. Chunk 7's upload drops the blocked marks of 5 and
/// 6, so the three open nearest first: 5, 6, 7.
#[test]
fn an_opening_without_a_mirror_event_rebuilds_nothing() {
    let Some(mut q) = row_n(
        8,
        7,
        Setup {
            slice: SMALLEST,
            counts: BakeSettings {
                brick_samples: 1024,
                ..counts()
            },
            ..Setup::at(ROW_EYE)
        },
    ) else {
        return;
    };
    let mut order: Vec<i32> = Vec::new();
    let (mut checks, mut openings, mut visited) = (0, 0, 0);
    let mut steps = 0;
    while !(q.q().jobs().is_empty() && order.len() == 5) {
        steps += 1;
        assert!(steps <= MAX_STEPS, "the five ready chunks bake");
        let before = q.q().stats().openings;
        let st = q.step_with(false);
        assert_eq!(st.rebuilt, 0, "still stretch step {steps}: {st:?}");
        checks += st.reach_checks;
        visited += st.visited;
        if st.openings > before {
            openings += 1;
        }
        for c in q.q().jobs() {
            if !order.contains(&c.0[0]) {
                order.push(c.0[0]);
            }
        }
    }
    for n in 0..40 {
        let st = q.step_with(false);
        assert_eq!(
            (st.rebuilt, st.visited),
            (0, 0),
            "still step {n} after the stretch: {st:?}"
        );
        checks += st.reach_checks;
    }
    println!("order {order:?}, {openings} openings, {visited} scored, {checks} reach walks");
    assert_eq!(order, [2, 3, 1, 4, 0]);
    assert!(openings >= 5, "one opening a job at least");
    assert_eq!(visited, 7, "chunks 0 to 6 each scored once");
    assert_eq!(checks, 7, "chunks 0 to 6 each walked once");
    sync_one(&mut q);
    let mut arrival = None;
    let mut after = 0;
    for n in 0..MAX_STEPS {
        let st = q.step_with(false);
        assert_eq!(st.rebuilt, 0, "step {n} after chunk 7's arrival: {st:?}");
        if arrival.is_none() && st.visited > 0 {
            arrival = Some(st.visited);
        }
        after += st.visited;
        for c in q.q().jobs() {
            if !order.contains(&c.0[0]) {
                order.push(c.0[0]);
            }
        }
        if q.q().empty() {
            break;
        }
    }
    println!("from chunk 7's arrival to the empty queue: {after} scored");
    assert_eq!(
        arrival,
        Some(3),
        "chunk 7's arrival scores chunks 5, 6 and 7 once"
    );
    // Chunk 7's upload is what refused 5 and 6 (their reach walk stopped at it): their marks
    // drop with it and the openings take the three nearest first.
    assert_eq!(order, [2, 3, 1, 4, 0, 5, 6, 7]);
}

/// The order of a flight: the six-chunk row, the coarse pass on, the near shell 1 and the
/// smallest slice, the camera flown along +x from chunk 0 six voxels a step for 60 steps,
/// then held until the queue is empty. Each job's chunk is recorded as it first appears in
/// the jobs (a refinement appears again), against the start commit's recording.
#[test]
fn a_flight_opens_in_the_start_commit_s_order() {
    let Some(mut q) = rig(
        row(&[0, 1, 2, 3, 4, 5]),
        &Setup {
            coarse: COARSE,
            near: 1,
            slice: SMALLEST,
            ..Setup::at([20.5, 32.5, 60.5])
        },
    ) else {
        return;
    };
    let mut seen: Vec<i32> = Vec::new();
    let mut prev: Vec<ChunkCoord> = Vec::new();
    for n in 0..MAX_STEPS {
        if n < 60 {
            q.camera.position.x += 6.0;
        }
        q.step();
        let jobs = q.q().jobs();
        for c in &jobs {
            if !prev.contains(c) {
                seen.push(c.0[0]);
            }
        }
        prev = jobs;
        if n >= 60 && q.q().empty() {
            break;
        }
    }
    println!("flight order {seen:?}");
    assert_eq!(seen, FLIGHT_ORDER);
}

/// [`a_flight_opens_in_the_start_commit_s_order`]'s recording at the start commit (4bc8100).
const FLIGHT_ORDER: [i32; 10] = [0, 1, 2, 3, 4, 5, 2, 3, 4, 5];

/// The samples of `c`'s job at `brick_samples` a brick direction: its listed bricks' distinct
/// directions times the count, as the queue sizes a job.
fn job_samples(world: &World, c: [i32; 3], brick_samples: u32) -> u64 {
    let classes = svet_render::internals::face_classes(&world.materials());
    let faces = svet_render::internals::list_world_chunk(world, ChunkCoord(c), &classes)
        .expect("the chunk is held");
    faces
        .bricks()
        .map(|(_, keys)| {
            let mut dirs = [false; 6];
            for k in keys {
                dirs[usize::from(k & 7)] = true;
            }
            dirs.iter().filter(|d| **d).count() as u64 * u64::from(brick_samples)
        })
        .sum()
}

/// A slab of `n` x `w` chunks, a 32^3 rock cube in each and an ore patch on chunk 0's.
fn rock_slab(n: i32, w: i32) -> WorldWriter {
    let (mut writer, _residency) = world_of([n, w, 1], AIR).into_writer();
    for x in 0..i64::from(n) {
        for y in 0..i64::from(w) {
            fill(
                &mut writer,
                [x * 64 + 16, y * 64 + 16, 16],
                [x * 64 + 48, y * 64 + 48, 48],
                ROCK,
            );
        }
    }
    fill(&mut writer, [24, 28, 48], [34, 36, 50], ORE);
    writer
}

/// A row of `n` chunks, a 32^3 rock cube in each and an ore patch on chunk 0's.
fn rock_row(n: i32) -> WorldWriter {
    rock_slab(n, 1)
}

/// Steps between two advances of [`a_starved_queue_recovers`]'s camera.
const ADVANCE_STEPS: usize = 5;

/// A slab of 24 x 5 chunks of rock cubes at 1024 samples a brick direction and a coarse pass of 64 (the
/// live queue's 4096 and 256 scaled down by the same 16), the smallest slice (a step draws the
/// cap's floor, 16 384 samples), `near` and the full-first radius 2. The camera starts in chunk
/// [0, 2, 0] looking +x and advances one chunk every [`ADVANCE_STEPS`] steps; the test asserts
/// that a full job is over two steps' samples, the five chunks entering the near shell at an
/// advance over the advance's at full and under half of it at coarse, and a coarse job under
/// one step's. Under `Some(2)`, after 10
/// advances the near shell holds more chunks with no block than after the first, the last
/// five advances open no coarse job and some opening is counted starved. Then, from that state
/// under `None` (the camera held still until the jobs the loop held at the switch end, since
/// the coarse jobs are planned behind them): the near shell's blank count falls then and at
/// every advance until 0 and stays 0 for the rest, every opening while a blank candidate waits pushes a coarse job, and no opening
/// is counted starved.
#[test]
fn a_starved_queue_recovers() {
    const CAP: u64 = 16_384;
    let Some(mut q) = rig(
        rock_slab(24, 5),
        &Setup {
            coarse: 64,
            near: 2,
            slice: SMALLEST,
            pool_bytes: 32 << 20,
            counts: BakeSettings {
                brick_samples: 1024,
                ..counts()
            },
            ..Setup::at([32.5, 160.5, 60.5])
        },
    ) else {
        return;
    };
    let full = job_samples(&q.world, [3, 0, 0], 1024);
    let coarse = job_samples(&q.world, [3, 0, 0], 64);
    let k = ADVANCE_STEPS as u64;
    println!("a job: full {full}, coarse {coarse} samples; a step {CAP}");
    assert!(full > 2 * CAP, "a full job outlasts two steps");
    assert!(coarse < CAP, "a coarse job fits a step");
    assert!(
        5 * full > k * CAP && 2 * 5 * coarse < k * CAP,
        "an advance's entering chunks outlast it at full and take under half of it at coarse"
    );
    let shell_blank = |q: &Q| {
        let cx = (q.camera.position.x / 64.0).floor() as i32;
        (cx - 2..=cx + 2)
            .filter(|x| (0..24).contains(x))
            .flat_map(|x| (0..5).map(move |y| ChunkCoord([x, y, 0])))
            .filter(|&c| q.frame.light().store().block(c).is_none())
            .count()
    };
    // A blank candidate: a chunk with no block and no job.
    let blank_waiting = |q: &Q| {
        let jobs = q.q().jobs();
        (0..24)
            .flat_map(|x| (0..5).map(move |y| ChunkCoord([x, y, 0])))
            .any(|c| q.frame.light().store().block(c).is_none() && !jobs.contains(&c))
    };
    let mut first = None;
    let mut coarse_late = 0;
    for a in 1..=10 {
        q.camera.position.x += 64.0;
        let before = q.q().stats().coarse_opened;
        for _ in 0..ADVANCE_STEPS {
            q.step_with(false);
        }
        if a > 5 {
            coarse_late += q.q().stats().coarse_opened - before;
        }
        let n = shell_blank(&q);
        println!("full-first 2, advance {a}: {n} blank in the shell");
        first.get_or_insert(n);
    }
    let starved = shell_blank(&q);
    let st = q.q().stats();
    assert!(
        starved > first.unwrap_or(0),
        "the shell's blank count grows"
    );
    assert_eq!(coarse_late, 0, "the last five advances open no coarse job");
    assert!(
        st.starved_openings > 0,
        "an opening is counted starved: {st:?}"
    );
    // The switch to `None`, the camera still until the jobs the loop held at the switch
    // (pushed under `Some(2)`, coarse jobs planned behind them) have ended.
    q.frame.light_mut().set_bake_full_first(None);
    let held = q.q().jobs();
    for n in 0.. {
        assert!(n < MAX_STEPS, "the jobs held at the switch end");
        if !q.q().jobs().iter().any(|c| held.contains(c)) {
            break;
        }
        q.step_with(false);
    }
    let after_switch = shell_blank(&q);
    println!("full-first off, the switch's jobs ended: {after_switch} blank in the shell");
    assert!(
        after_switch < starved,
        "the shell's blank count falls after the switch"
    );
    let (starved_before, mut last) = (st.starved_openings, after_switch);
    let mut zeros = 0;
    for a in 1..=10 {
        q.camera.position.x += 64.0;
        for s in 0..ADVANCE_STEPS {
            let waiting = blank_waiting(&q);
            let before = q.q().stats();
            let after = q.step_with(false);
            if waiting && after.openings > before.openings {
                assert!(
                    after.coarse_opened > before.coarse_opened,
                    "off, advance {a} step {s}: an opening with a blank candidate waiting pushes a coarse job: {after:?}"
                );
            }
        }
        let n = shell_blank(&q);
        println!("full-first off, advance {a}: {n} blank in the shell");
        if last > 0 {
            assert!(
                n < last,
                "off, advance {a}: the shell's blank count falls ({last} to {n})"
            );
        } else {
            assert_eq!(
                n, 0,
                "off, advance {a}: the shell stays without a blank chunk"
            );
        }
        zeros += usize::from(n == 0);
        last = n;
    }
    assert!(
        zeros >= 5,
        "the shell holds no blank chunk for the later advances"
    );
    assert_eq!(
        q.q().stats().starved_openings,
        starved_before,
        "no opening is starved under off"
    );
}

/// An eight-chunk row of rock cubes, the camera in chunk 2 looking +x and still, the coarse
/// pass on, `near` 2: the order in which the chunks take their first job is the same under the
/// full-first radius `Some(2)` and `None`; under `Some(2)` it, and which chunks' first block is
/// coarse (0 to 4 full, 5 to 7 coarse), equal the start commit's recording
/// ([`FULL_FIRST_ORDER`]); under `None` every first block is coarse.
#[test]
fn the_full_first_radius_leaves_the_order_alone() {
    let mut seen = Vec::new();
    for r in [Some(2), None] {
        let Some(mut q) = rig(
            rock_row(8),
            &Setup {
                coarse: COARSE,
                near: 2,
                slice: SMALLEST,
                ..Setup::at(ROW_EYE)
            },
        ) else {
            return;
        };
        q.frame.light_mut().set_bake_full_first(r);
        let mut order: Vec<i32> = Vec::new();
        let mut first_coarse: BTreeMap<i32, bool> = BTreeMap::new();
        for _ in 0..MAX_STEPS {
            q.step_with(false);
            for c in q.q().jobs() {
                if !order.contains(&c.0[0]) {
                    order.push(c.0[0]);
                }
            }
            for x in 0..8 {
                let c = ChunkCoord([x, 0, 0]);
                if q.frame.light().store().block(c).is_some() {
                    first_coarse
                        .entry(x)
                        .or_insert_with(|| q.frame.light().store().is_coarse(c));
                }
            }
            if first_coarse.len() == 8 {
                break;
            }
        }
        let coarse: Vec<bool> = first_coarse.values().copied().collect();
        println!("full-first {r:?}: order {order:?}, first block coarse {coarse:?}");
        seen.push((order, coarse));
    }
    assert_eq!(
        seen[0].0, seen[1].0,
        "the same order under Some(2) and None"
    );
    assert_eq!(
        (seen[0].0.as_slice(), seen[0].1.as_slice()),
        (FULL_FIRST_ORDER.0.as_slice(), FULL_FIRST_ORDER.1.as_slice()),
        "Some(2) against the start commit"
    );
    assert!(
        seen[1].1.iter().all(|&c| c),
        "every first block coarse under None"
    );
}

/// [`the_full_first_radius_leaves_the_order_alone`]'s recording at the start commit (4bc8100):
/// the order of first jobs and whether each chunk's first block was coarse.
const FULL_FIRST_ORDER: ([i32; 8], [bool; 8]) = (
    [2, 3, 1, 4, 0, 5, 6, 7],
    [false, false, false, false, false, true, true, true],
);

/// [`held_roof`]'s floor chunk, in the middle of the window.
const ROOF_FLOOR: [i32; 3] = [2, 2, 0];
/// The floor's top: rock under this `z` in every column.
const FLOOR_TOP: i32 = 16;

/// The chunks [`held_roof`] holds back: the layer at chunk `z` 3 over the floor chunk's reach
/// footprint (its nine chunk columns), above its reach at light radius 1.
fn roof_chunks() -> Vec<ChunkCoord> {
    (1..=3)
        .flat_map(|y| (1..=3).map(move |x| ChunkCoord([x, y, 3])))
        .collect()
}

/// Plan 0124 Phase 6b's rig: 5 x 5 x 6 chunks (`z` -1 to 4) at light radius 1, rock under
/// [`FLOOR_TOP`] everywhere, and with `roof` a slab of rock at voxel `z` 200..204 over the floor
/// chunk's nine footprint columns (voxels 64..256 in x and y), all of it in the
/// [`roof_chunks`]. Those chunks are taken out of the world and handed back, held as a streamer
/// holds a chunk it owes (residency on, the LOD radius 8, so their columns are not final until
/// they arrive). The sky is uniform, the camera in the floor chunk pitched up so the roof
/// chunks lie in the view cone, the column wait off (the default).
fn held_roof(roof: bool) -> Option<(Q, Vec<(ChunkCoord, svet_world::layout::Chunk)>)> {
    let over = |v: i32| (64..256).contains(&v);
    let f = move |p: [i32; 3]| {
        if p[2] < FLOOR_TOP || (roof && (200..204).contains(&p[2]) && over(p[0]) && over(p[1])) {
            ROCK
        } else {
            AIR
        }
    };
    let world = World::generate(
        svet_world::ChunkExtent::new([0, 0, -1], [5, 5, 5]),
        &svet_world::FnSource(f),
        &support::cave_table(),
    );
    let held: Vec<(ChunkCoord, svet_world::layout::Chunk)> = roof_chunks()
        .into_iter()
        .map(|c| {
            let chunk = world.store().remove(c).expect("the rig's roof chunk");
            let chunk = chunk.read().expect("the chunk's lock").clone();
            (c, chunk)
        })
        .collect();
    let setup = Setup {
        light_radius: 1,
        ..Setup::at([160.0, 160.0, 40.0])
    };
    let (writer, _residency) = world.into_writer();
    let mut q = rig(writer, &setup)?;
    q.resident = Some(|_| true);
    q.lod_radius = Some(8);
    q.full_radius = Some(8);
    q.camera.pitch = 1.2;
    q.frame.set_sky(Some(svet_render::sky::Sky {
        altitude_zero_z: FLOOR_TOP as f32,
        ..svet_render::sky::Sky::uniform(1.0)
    }));
    Some((q, held))
}

/// The floor chunk's stored sky visibility: the mean over its floor's `+z` faces (the store's
/// own block, ADR-0070's baked visibility).
fn floor_sky(q: &Q) -> f32 {
    let block = q.target(ROOF_FLOOR).expect("the floor's block");
    let (cells, _) = support::bake::sky_cells_of(&BTreeMap::from([(ROOF_FLOOR, block)]));
    let v: Vec<f32> = cells
        .iter()
        .filter(|((_, f), _)| *f == 5)
        .filter_map(|(_, v)| *v)
        .collect();
    assert!(!v.is_empty(), "the floor holds +z sky cells");
    v.iter().sum::<f32>() / v.len() as f32
}

/// Steps until the floor chunk holds its provisional block and no job of it is in the loop.
fn floor_provisional(q: &mut Q) {
    for _ in 0..MAX_STEPS {
        q.step();
        let t = q.q().tracks(ChunkCoord(ROOF_FLOOR));
        if q.target(ROOF_FLOOR).is_some()
            && t.contains(&"provisional")
            && !t.contains(&"job_coarse")
        {
            return;
        }
    }
    panic!("no provisional floor block: {:?}", q.q().stats());
}

/// Plan 0124 Phase 6b, done-when (3), and Phase 7's guard for a record baked under a false sky:
/// a provisional record is replaced when its column tops move. The floor chunk bakes while the
/// roof's chunks are held: its stored sky visibility is over 0.5 and its block provisional (the
/// leak, in the test). The roof arrives: the tops over the floor's footprint move, so its mark
/// is not cleared as unchanged (the cleared counter stays 0) and its catch-up is queued (the
/// catch-up counter rises), and its stored sky reads 0 (every sky ray of it ends under the
/// roof's column tops) no later than the first block of a roof chunk in the view cone lands.
/// Nothing ready competes with the catch-up here (the roof's chunks wait on their reach), so
/// this guards the replacement, not the catch-up's place in the order.
#[test]
fn a_roof_that_arrives_over_a_provisional_floor_replaces_its_sky_record() {
    let Some((mut q, held)) = held_roof(true) else {
        return;
    };
    floor_provisional(&mut q);
    let leak = floor_sky(&q);
    assert!(leak > 0.5, "the provisional floor's sky {leak}");
    let st0 = q.q().stats();
    assert_eq!(
        st0.provisional_cleared, 0,
        "no mark cleared before the release"
    );
    let eye = q.camera.position.to_array();
    let e = eye.map(|v| (v / 64.0).floor() as i32);
    let forward = q.camera.basis().0.to_array();
    let [w, h] = q.frame.output_size();
    let half = svet_render::internals::view_half_angle(q.camera.vfov, w as f32 / h as f32);
    let near = svet_render::settings::QueueSettings::DEFAULT_NEAR;
    let in_cone: Vec<[i32; 3]> = roof_chunks()
        .into_iter()
        .map(|c| c.0)
        .filter(|c| {
            let o = [0, 1, 2].map(|k| c[k] - e[k]);
            svet_render::internals::angle_term(o, forward, half, near) <= 0.0
        })
        .collect();
    assert!(!in_cone.is_empty(), "a roof chunk in the view cone");
    for (c, chunk) in held {
        q.world.store().insert(c, chunk);
    }
    for step in 1..=MAX_STEPS {
        q.step();
        let landed: Vec<[i32; 3]> = in_cone
            .iter()
            .copied()
            .filter(|c| q.target(*c).is_some())
            .collect();
        if landed.is_empty() {
            continue;
        }
        let sky = floor_sky(&q);
        println!(
            "the provisional floor's sky {leak:.4}; at step {step} after the release roof chunks {landed:?} of {in_cone:?} in the cone landed, the floor's sky {sky:.4}, its tracks {:?}; {:?}",
            q.q().tracks(ChunkCoord(ROOF_FLOOR)),
            q.q().stats()
        );
        assert_eq!(
            sky, 0.0,
            "the floor's stored sky when the first roof block in the cone lands"
        );
        let st = q.q().stats();
        assert!(
            st.provisional_requeued > st0.provisional_requeued,
            "the floor's catch-up queued: {} -> {}",
            st0.provisional_requeued,
            st.provisional_requeued
        );
        assert_eq!(
            st.provisional_cleared, 0,
            "no mark cleared across the release"
        );
        return;
    }
    panic!("no roof chunk in the cone landed: {:?}", q.q().stats());
}

/// Plan 0124 Phase 6b, done-when (3), the twin: air where the roof was. The released chunks move
/// no top over the floor's footprint, so the floor's mark clears with no job (the cleared
/// counter counts it, no catch-up is queued) and its block is bit for bit the one it held.
#[test]
fn air_that_arrives_over_a_provisional_floor_clears_its_mark_with_no_job() {
    let Some((mut q, held)) = held_roof(false) else {
        return;
    };
    floor_provisional(&mut q);
    let before = q.target(ROOF_FLOOR);
    let st0 = q.q().stats();
    for (c, chunk) in held {
        q.world.store().insert(c, chunk);
    }
    let mut cleared_at = None;
    for step in 1..=60 {
        q.step();
        let t = q.q().tracks(ChunkCoord(ROOF_FLOOR));
        assert!(
            !t.contains(&"job_coarse"),
            "no job of the floor, step {step}: {t:?}"
        );
        if cleared_at.is_none() && !t.contains(&"provisional") {
            cleared_at = Some(step);
        }
    }
    let st = q.q().stats();
    println!(
        "the floor's mark cleared at step {cleared_at:?} after the release; cleared {} -> {}, catch-ups {} -> {}",
        st0.provisional_cleared,
        st.provisional_cleared,
        st0.provisional_requeued,
        st.provisional_requeued
    );
    assert!(cleared_at.is_some(), "the floor's mark cleared: {st:?}");
    assert!(
        st.provisional_cleared > st0.provisional_cleared,
        "the cleared counter"
    );
    assert_eq!(
        st.provisional_requeued, st0.provisional_requeued,
        "no catch-up queued"
    );
    assert_eq!(
        q.target(ROOF_FLOOR),
        before,
        "the floor's block, bit for bit"
    );
}

/// Plan 0204 Phase 3 (ADR-0143): sweeping the camera across an active bake ring evicts
/// `Store::blocks`, CPU `Store::words`, `Shells` and `Sealed` outside `r_bake + hysteresis`
/// while coalescing every freed pool span back with `0` leaked words (`< 8 s` lavapipe).
#[test]
fn active_bake_ring_evicts_store_words_shells_and_sealed_with_zero_pool_leaks() {
    use svet_render::internals::{FacePrep, face_classes};
    use svet_world::stream::ChunkPrep;

    let writer = rock_slab(12, 1);
    let Some(mut q) = rig(
        writer,
        &Setup {
            coarse: COARSE,
            near: 0,
            slice: svet_render::bake::Slice::flat(10.0),
            ..Setup::at([32.5, 32.5, 60.5])
        },
    ) else {
        return;
    };
    q.frame
        .light_mut()
        .set_bake_queue(|bq| bq.override_active_bake_radius(Some(Some(3))));
    let prep = FacePrep::new(std::sync::Arc::new(face_classes(&q.world.materials())));
    let prepared: Vec<_> = (0..12)
        .filter_map(|x| {
            let c = ChunkCoord([x, 0, 0]);
            let ch = q.world.store().get(c)?;
            let guard = ch.read().unwrap();
            Some((c, prep.prepare(c, &guard)))
        })
        .collect();
    q.frame.light_mut().take_prepared(&prepared, &q.world);
    for _ in 0..24 {
        q.step();
        if q.q().empty() {
            break;
        }
    }
    assert!(
        q.frame
            .light()
            .store()
            .block(ChunkCoord([0, 0, 0]))
            .is_some(),
        "near chunk inside r_bake=3 is baked"
    );
    assert!(
        q.frame
            .light()
            .store()
            .block(ChunkCoord([10, 0, 0]))
            .is_none(),
        "far chunk outside r_bake=3 is not baked"
    );
    // Sweep camera to x = 11: chunks 0..5 leave r_evict = 5 (3 + 2 hysteresis) and must evict.
    q.camera.position.x = 11.0 * 64.0 + 32.5;
    for _ in 0..24 {
        q.step();
        if q.q().empty() {
            break;
        }
    }
    let store = q.frame.light().store();
    for x in 0..=4 {
        let c = ChunkCoord([x, 0, 0]);
        assert!(
            store.block(c).is_none() && store.block_words(c).is_none(),
            "chunk {x} outside r_evict must be evicted from Store::blocks and Store::words"
        );
    }
    let (shells_n, _) = q.q().shells();
    assert!(
        shells_n <= 8,
        "Shells outside active ring pruned: {shells_n}"
    );
    assert_eq!(q.q().stats().slotless_stops, 0);
    let used = store.stats(0, 0, 0).bytes / 4;
    assert_eq!(
        used + store.free_words() + q.q().job_words(),
        store.capacity() / 4,
        "0 leaked pool words after active-ring eviction"
    );
}
