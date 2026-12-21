//! The fades' books (ADR-0108): the light pass fades a landing by the fade words in its block's
//! head, in the shader's frame clock. The bake half keeps which chunks fade, when each kept
//! place is freed, and the counts of landings on a running fade.

use super::*;

/// The fades running by chunk (a reading, ADR-0108's counts): each link's last frame and the
/// bytes of the block it fades from, which a fade run by the light pass would keep in the pool
/// until then.
#[derive(Default)]
pub(in crate::bake) struct FadeLinks {
    links: BTreeMap<[i32; 3], Vec<(u64, u64)>>,
}

impl FadeLinks {
    /// A block lands on `c` at frame `now` and fades over `frames` from a block of `bytes` (0:
    /// from no block, a first landing). Returns the fades of `c` still running beneath it: a
    /// fade placed at frame `s` shows its target from frame `s + frames - 1` on.
    pub(in crate::bake) fn land(
        &mut self,
        c: [i32; 3],
        now: u64,
        frames: u32,
        bytes: u64,
    ) -> usize {
        let v = self.links.entry(c).or_default();
        let beneath = v.iter().filter(|&&(last, _)| last > now).count();
        v.push((now + u64::from(frames) - 1, bytes));
        beneath
    }

    /// `c`'s block was replaced with no fade.
    pub(in crate::bake) fn clear(&mut self, c: &[i32; 3]) {
        self.links.remove(c);
    }

    /// The from bytes held at frame `now`: a link's from block is kept one frame past the
    /// fade's last, the frame its place would be freed in. Drops the links freed before `now`
    /// and those of chunks `held` is false for.
    pub(in crate::bake) fn held(&mut self, now: u64, held: impl Fn(&[i32; 3]) -> bool) -> u64 {
        self.links.retain(|c, v| {
            v.retain(|&(last, _)| last + 1 >= now);
            !v.is_empty() && held(c)
        });
        self.links.values().flatten().map(|&(_, b)| b).sum()
    }
}

/// A fade the light pass runs (ADR-0108): the fading block's first word, its stamp (`FADE_AT`)
/// once the render half has reported it, its shape (`FADE_SHAPE`), whether it is a dig job's,
/// and its links (2: the block it fades from was fading when it landed).
struct ShaderFade {
    block: u64,
    at: Option<u32>,
    shape: u32,
    dig: bool,
    links: u8,
}

/// The bake half's book of the fades the light pass runs, by chunk: when each from place is
/// freed, in the shader's frame clock, which chunks a dig's ring 2 waits for, and which hold
/// a landing that would be a third link. Not the image: the light pass reads the block's own
/// fade words.
#[derive(Default)]
pub(in crate::bake) struct ShaderFades {
    by: BTreeMap<[i32; 3], ShaderFade>,
    /// The shader frame of the last step.
    last: Option<u32>,
    /// The step's shader frame is the last step's: no frame was shown between them (a
    /// pre-roll, a rig stepping the queue alone).
    stalled: bool,
}

impl ShaderFades {
    /// `c`'s block at `block` was put fading ([`Store::put_fading`]) with `shape`, on
    /// `links - 1` running fades.
    pub(in crate::bake) fn start(
        &mut self,
        c: [i32; 3],
        block: u64,
        (shape, dig, links): (u32, bool, u8),
    ) {
        let at = None;
        self.by.insert(
            c,
            ShaderFade {
                block,
                at,
                shape,
                dig,
                links,
            },
        );
    }

    /// The render half stamped `c`'s block at `first` with `word`: the book's fade of that
    /// block and the store's copy take it (a kept block's copy too). A stamp of a block the
    /// book holds no fade for (one replaced since, a fade a reset ended) is dropped.
    pub(in crate::bake) fn stamped(&mut self, store: &mut Store, (c, first, word): Stamped) {
        match self.by.get_mut(&c) {
            Some(f) if f.block == first => {
                f.at = Some(word);
                store.landed(c, first, word);
            }
            Some(_) => store.landed(c, first, word),
            None => {}
        }
    }

    /// The step at shader frame `now`: a fade whose stamp's frame is its frames behind `now`
    /// (the shader's own `d`, in wrapping `u32`: every frame up to the last showed the target)
    /// ends, its from places freed. A fade whose block is not the store's at its place was
    /// ended by the store. A frame behind the last step's (a rig's reset of the frame
    /// counter) ends every fade, each block's stamp written 0 as at any fade's end, so the
    /// counter climbing back through a stamp's frames fades nothing again.
    pub(in crate::bake) fn retire(&mut self, store: &mut Store, now: u32) {
        if self.last.is_some_and(|l| now.wrapping_sub(l) >= 1 << 31) {
            store.begin_unit();
            for c in store.stamped_chunks() {
                store.end_fade(c, true);
            }
            store.end_unit();
            self.by.clear();
        }
        self.stalled = self.last == Some(now);
        self.last = Some(now);
        self.by.retain(|c, f| {
            // A block that fades from another keeps that block's place; one over the chain
            // keeps none. A block the store put with no fade holds no shape.
            let fades = |w: &Vec<u32>| {
                w[FADE_SHAPE as usize] & 31 != 0
                    && (w[FADE_FROM as usize] == 0 || store.kept.contains_key(c))
            };
            let held = store.blocks.get(c).is_some_and(|b| b.0 == f.block)
                && store.words.get(c).is_some_and(fades);
            if !held {
                return false;
            }
            // The from places are freed a frame after the last that read them: the shader's
            // `d` at the fade's frames.
            let frames = f.shape & 31;
            let ended =
                f.at.is_some_and(|at| now.wrapping_sub(at.wrapping_sub(1)) >= frames);
            if ended {
                // The fade words and the table word's flag go with the places: a tap of a
                // block that faded once reads what one of a block that never did reads.
                store.end_fade(*c, true);
            }
            !ended
        });
    }

    /// `c`'s block was replaced or dropped outside a landing (a dig's provisional block).
    pub(in crate::bake) fn forget(&mut self, c: &[i32; 3]) {
        self.by.remove(c);
    }

    /// Whether `c`'s block runs a dig job's fade: ring 2 of a split chunk waits it out
    /// ([`BakeQueue::open_digs`]). A landing fade of another kind does not hold a dig.
    pub(in crate::bake) fn dig(&self, c: &[i32; 3]) -> bool {
        self.by.get(c).is_some_and(|f| f.dig)
    }

    /// Whether no frame was shown since the last step ([`ShaderFades::retire`]): a block
    /// landing now replaces what no frame showed, or what the next frame may as well not
    /// show, and is put with no fade; a landing that would wait for a fade's last frame, which
    /// no step reaches while the frame stands, does not wait.
    pub(in crate::bake) fn stalled(&self) -> bool {
        self.stalled
    }

    /// Whether the frame at shader frame `now` shows `c`'s block mixed with what it fades
    /// from: the fade's frames but its last, which shows the block itself (the kept place is
    /// freed a step later); a block whose list is not applied yet counts.
    pub(in crate::bake) fn shows(&self, c: &[i32; 3], now: u32) -> bool {
        self.by.get(c).is_some_and(|f| {
            f.at.is_none_or(|at| fade_weight(at, f.shape, now).is_some())
        })
    }

    /// The links of the fade `c`'s block at `block` runs: 0 for none, 1, or 2 (a landing on it
    /// would be a third).
    pub(in crate::bake) fn links(&self, c: &[i32; 3], block: u64) -> u8 {
        let f = self.by.get(c).filter(|f| f.block == block);
        f.map_or(0, |f| f.links)
    }

    /// The chunks whose fade runs on two links: a refinement or a key re-bake landing there
    /// waits for the fade's last frame ([`JobLoop::hold`]).
    pub(in crate::bake) fn full(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.by
            .iter()
            .filter(|(_, f)| f.links >= 2)
            .map(|(c, _)| *c)
    }

    /// The dig jobs' fades whose list the render half has not reported applied: the encode's
    /// dig hold counts its frames from the apply.
    pub(in crate::bake) fn digs_unapplied(&self) -> u64 {
        let digs = self.by.values().filter(|f| f.dig && f.at.is_none());
        digs.count() as u64
    }

    /// The fades running.
    pub(in crate::bake) fn len(&self) -> usize {
        self.by.len()
    }
}

/// What the light pass shows of `c`'s fading block in the frame before a block stamped at the
/// step's shader frame `now` plus one would land on it: the block's words, each record mixed
/// with the block it fades from (itself mixed with its own, a second link; a first block's
/// with the chain's record) at the weights the stamps give ([`link_weight`]). A block whose
/// list is not applied yet shows what it fades from. `None` with no block.
pub(in crate::bake) fn shown_now(
    store: &Store,
    c: &[i32; 3],
    now: u32,
    record: usize,
) -> Option<Vec<u32>> {
    let own = store.words.get(c)?;
    let kept = store.kept.get(c).map_or(&[][..], |k| k.as_slice());
    let landing = now.wrapping_add(1);
    // `block`'s words over what it fades from, as a block landing at `new` reads them.
    fn over(block: &[u32], rest: &[Kept], new: u32, record: usize) -> Vec<u32> {
        let (at, shape) = (block[FADE_AT as usize], block[FADE_SHAPE as usize]);
        let vis = shape & FADE_VIS != 0;
        // Not applied yet: nothing of the block is shown.
        let t = if at == 0 {
            Some(0.0)
        } else {
            link_weight(at, shape, new)
        };
        let Some(t) = t.filter(|_| shape & 31 != 0) else {
            return block.to_vec();
        };
        let from = match rest.split_first() {
            Some((k, rest)) if block[FADE_FROM as usize] != 0 => {
                // The from block's own fade stopped at this block's stamp.
                let stop = if at == 0 { new } else { at };
                over(&k.words, rest, stop, record)
            }
            _ if block[FADE_FROM as usize] == 0 => {
                let chain = &block[FADE_CHAIN as usize..BLOCK_HEAD_WORDS as usize];
                fallback_block(block, chain.try_into().expect("11 words"), record, vis)
            }
            _ => return block.to_vec(),
        };
        let mut shown = Vec::new();
        fade_mix(&mut shown, &from, block, t, record, vis);
        shown
    }
    Some(over(own, kept, landing, record))
}

impl BakeQueue {
    /// The step's holds: a refinement or a key re-bake that would land as a third link waits
    /// in the loop for its chunk's fade to end (ADR-0108); a dig's job never waits.
    pub(super) fn hold_third_links(&mut self) {
        self.lp.hold.clear();
        if !self.shader_fades.stalled() {
            let full = self.shader_fades.full();
            let full = full.filter(|c| !self.dig_open.contains_key(c));
            self.lp.hold.extend(full);
        }
    }

    /// A stamp the render half wrote outside a step (a stopped bake thread's lists, applied at
    /// the hand-back), into the book and the store's copy.
    pub(crate) fn stamped(&mut self, store: &mut Store, stamp: Stamped) {
        self.shader_fades.stamped(store, stamp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan 0131 Phase 2: what the light pass reads of a fading record (`shader_mix`, the
    /// reference of `store_read.wgsl`'s `store_rgb` and `store_byte`) against the reference
    /// mix of two blocks (`fade_mix`), at `k / 16` for `k` 1 to 16 over three block
    /// pairs: within one `rgb9e5` step a channel and one byte step a visibility; the target
    /// itself at `k = 16`, and at a shader frame behind the stamp (`d` wrapped).
    #[test]
    fn the_shader_mix_matches_fade_mix() {
        let record = record_words(BRICK_CELL);
        // One cell at the block's start: its directions, its sky bytes, its tint and its flags.
        let pair = |rgb: [f32; 3], bytes: u8, tint: Option<[f32; 3]>, sky: u32| {
            let mut b = vec![0u32; CHUNK_BRICKS + record];
            b[0] = ((CHUNK_BRICKS + record) as u32) << 11 | 1;
            let c = CHUNK_BRICKS;
            for f in 0..6 {
                b[c + f] = rgb9e5_pack(rgb.map(|v| v * (1.0 + f as f32 * 0.37)));
            }
            b[c + 6] = 0x3F << 16;
            let v = bytes.wrapping_mul(3);
            b[c + VIS_WORD] = u32::from_le_bytes([v, v / 2, v / 3, 255 - v]);
            b[c + VIS_WORD + 1] = sky | u32::from(v) | u32::from(v / 5) << 8;
            if let Some(t) = tint {
                b[c + TINT_WORD..c + TINT_WORD + 2].copy_from_slice(&tint_words([t; 6]));
            }
            b
        };
        let pairs = [
            // Both baked under a sky, fading from neutral to cobalt, the sky riding the fade.
            (
                pair([0.02, 0.5, 3.0], 10, None, VIS_BAKED),
                pair([7.5, 0.001, 0.25], 250, Some([0.14, 0.27, 1.0]), VIS_BAKED),
                true,
            ),
            // The from block holds a dig's stale sky: neither sky bytes nor tints mix.
            (
                pair(
                    [0.0, 0.0, 0.0],
                    200,
                    Some([1.0, 0.13, 0.14]),
                    VIS_BAKED | SKY_STALE,
                ),
                pair([120.0, 60.0, 30.0], 40, Some([0.14, 0.27, 1.0]), VIS_BAKED),
                true,
            ),
            // The sky off the fade: its bytes and tints are the target's.
            (
                pair([900.0, 0.3, 0.004], 1, Some([1.0, 0.13, 0.14]), VIS_BAKED),
                pair(
                    [0.0005, 0.0002, 0.0001],
                    128,
                    Some([0.14, 0.27, 1.0]),
                    VIS_BAKED,
                ),
                false,
            ),
        ];
        let (c, at) = (CHUNK_BRICKS, 1001u32);
        let byte = |r: &[u32], f: usize| (r[VIS_WORD + f / 4] >> (8 * (f % 4))) & 255;
        // What the pass reads at shader frame `frame`: the mix inside the fade, else the target.
        let read = |from: &[u32], to: &[u32], vis: bool, frame: u32| {
            let shape = FADE | if vis { FADE_VIS } else { 0 };
            match fade_weight(at, shape, frame) {
                Some(t) => (shader_mix(&from[c..], &to[c..], t, vis), Some(t)),
                None => (shader_mix(&to[c..], &to[c..], 1.0, vis), None),
            }
        };
        let mut shown = Vec::new();
        for (from, to, vis) in &pairs {
            for k in 1..=FADE {
                let ((rgb, bytes, tints), t) = read(from, to, *vis, at - 1 + (k - 1));
                assert_eq!(t, (k < FADE).then_some(k as f32 / FADE as f32), "frame {k}");
                // The reference: the mix, and at the last frame the target itself.
                if k < FADE {
                    fade_mix(&mut shown, from, to, k as f32 / FADE as f32, record, *vis);
                } else {
                    shown.clone_from(to);
                }
                for f in 0..6 {
                    let w = shown[c + f];
                    let (want, step) = (rgb9e5_unpack(w), 2f32.powi((w >> 27) as i32 - 24));
                    for ch in 0..3 {
                        let d = (rgb[f][ch] - want[ch]).abs();
                        assert!(d <= step, "frame {k} face {f}: {} {}", rgb[f][ch], want[ch]);
                        if k == FADE {
                            assert_eq!(rgb[f][ch], rgb9e5_unpack(to[c + f])[ch]);
                        }
                    }
                    let want = byte(&shown[c..], f) as f32;
                    let d = (bytes[f] - want).abs();
                    assert!(d <= 1.0, "frame {k} face {f}: {} {want}", bytes[f]);
                    if k == FADE {
                        assert_eq!(bytes[f], byte(&to[c..], f) as f32);
                    }
                    let want_t = record_sky_tint(&shown[c..], f);
                    for (ch, step) in [(0usize, 0.5 / 7.0), (1, 0.5 / 15.0), (2, 0.5 / 7.0)] {
                        assert!(
                            (tints[f][ch] - want_t[ch]).abs() <= step + 1e-5,
                            "frame {k} face {f} tint {ch}: {} {}",
                            tints[f][ch],
                            want_t[ch]
                        );
                    }
                }
            }
            // A frame set behind the stamp (a rig's reset): `d` wraps, the target.
            for frame in [at - 2, at - 3, 3, 0] {
                assert_eq!(read(from, to, *vis, frame).1, None, "frame {frame}");
            }
        }
        // The second pair's sky bytes and tints are the target's all the way.
        let (from, to, vis) = &pairs[1];
        let ((_, bytes, tints), _) = read(from, to, *vis, at + 3);
        for (f, b) in bytes.iter().enumerate() {
            assert_eq!(*b, byte(&to[c..], f) as f32);
            assert_eq!(tints[f], record_sky_tint(&to[c..], f));
        }
    }

    /// Ring 2 of a split chunk waits out a dig job's fade in the shader's frames: ring 1's
    /// block is stamped in the step at shader frame 10 (its word 11), the steps come at
    /// frames 11, 13 and 14, and the book names the chunk a dig's fade at 11 and 13 and not
    /// at 14, the frame `DIG_FADE` after the stamp's, where the kept place is freed too. A
    /// landing fade of another kind, running, holds no dig.
    #[test]
    fn ring_two_waits_out_a_dig_fade_whose_steps_are_skipped() {
        let record = record_words(BRICK_CELL);
        let c = [1, 2, 3];
        let block = || {
            let mut b = vec![0u32; BLOCK_HEAD_WORDS as usize + record];
            b[0] = (b.len() as u32) << 11 | 1;
            b
        };
        let words = block().len() as u64;
        let landed = |frames: u32, dig: bool| {
            let mut store = Store::new(1 << 20);
            store.start_queue(ChunkExtent::new([0, 0, 0], [4, 4, 4]), BRICK_CELL);
            let old = store.alloc(words).expect("a place");
            store.put(ChunkCoord(c), old, block());
            let new = store.alloc(words).expect("a place");
            let from = FadeFrom::Block {
                words: block(),
                linked: false,
            };
            store.put_fading(ChunkCoord(c), new, block(), frames, from);
            let mut fades = ShaderFades::default();
            fades.retire(&mut store, 10);
            fades.start(c, new, (frames, dig, 1));
            fades.stamped(&mut store, (c, new, 11));
            (store, fades, old)
        };
        let (mut store, mut fades, old) = landed(DIG_FADE, true);
        let mut opened = Vec::new();
        for now in [11u32, 13, 14] {
            fades.retire(&mut store, now);
            if !fades.dig(&c) {
                opened.push(now);
            }
        }
        assert_eq!(opened, [14], "ring 2 opened at {opened:?}");
        assert!(store.kept.is_empty(), "the kept place is freed with it");
        assert!(store.free.iter().any(|&(f, w)| f <= old && old < f + w));
        let (mut store, mut fades, _) = landed(FADE, false);
        fades.retire(&mut store, 11);
        assert_eq!(fades.len(), 1, "the landing's fade runs");
        assert!(!fades.dig(&c));
    }
}
