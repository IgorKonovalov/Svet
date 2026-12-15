//! A fade's clock (ADR-0083): a fade moves by the frames elapsed since its block was placed, read
//! from the frame number a step runs at, not by the steps it was given. In lockstep a step runs
//! every frame and the two agree; a bake step that comes late takes one larger move.

use super::*;

impl Fade {
    /// Moves the fade to frame `now`: the frames shown since its placement at `start`, the
    /// placement's own frame counting as the first, at most `frames`. Never moves back. Returns
    /// whether it has ended (its target shown).
    pub(super) fn advance(&mut self, now: u64) -> bool {
        let elapsed = now.saturating_sub(self.start).saturating_add(1);
        let at = u32::try_from(elapsed).unwrap_or(u32::MAX).min(self.frames);
        self.frame = self.frame.max(at);
        self.frame >= self.frames
    }
}

/// Whether `c`'s block runs a dig's fade ([`Fade::dig`]): ring 2 of a split chunk waits it out
/// ([`BakeQueue::open_digs`]). A landing fade of another kind does not hold a dig.
pub(super) fn dig_fading(fades: &BTreeMap<[i32; 3], Fade>, c: &[i32; 3]) -> bool {
    fades.get(c).is_some_and(|f| f.dig)
}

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
/// once the render half has reported it, its frames, and whether it is a dig job's.
struct ShaderFade {
    block: u64,
    at: Option<u32>,
    frames: u32,
    dig: bool,
}

/// The bake half's book of the fades the light pass runs, by chunk: when each from place is
/// freed, in the shader's frame clock, and which chunks a dig's ring 2 waits for. Not the
/// image: the light pass reads the block's own fade words.
#[derive(Default)]
pub(in crate::bake) struct ShaderFades {
    by: BTreeMap<[i32; 3], ShaderFade>,
    /// The shader frame of the last step.
    last: Option<u32>,
}

impl ShaderFades {
    /// `c`'s block at `block` was put fading ([`Store::put_fading`]) over `frames`.
    pub(in crate::bake) fn start(&mut self, c: [i32; 3], block: u64, frames: u32, dig: bool) {
        let at = None;
        self.by.insert(
            c,
            ShaderFade {
                block,
                at,
                frames,
                dig,
            },
        );
    }

    /// The render half stamped `c`'s block at `first` with `word`: the book's fade of that
    /// block and the store's copy take it. A stamp of a block the book holds no fade for (one
    /// replaced since, a fade a reset ended) is dropped.
    pub(in crate::bake) fn stamped(&mut self, store: &mut Store, (c, first, word): Stamped) {
        if let Some(f) = self.by.get_mut(&c).filter(|f| f.block == first) {
            f.at = Some(word);
            store.landed(c, first, word);
        }
    }

    /// The step at shader frame `now`: a fade whose stamp's frame is `frames` behind `now`
    /// (the shader's own `d`, in wrapping `u32`: every frame up to the last showed the target)
    /// ends, its from place freed. A fade whose block is not the store's at its place was
    /// ended by the store. A frame behind the last step's (a rig's reset of the frame
    /// counter) ends every fade: each block's stamp is written 0, a block's whose fade ended
    /// before too, so the counter climbing back through a stamp's frames fades nothing again.
    pub(in crate::bake) fn retire(&mut self, store: &mut Store, now: u32) {
        if self.last.is_some_and(|l| now.wrapping_sub(l) >= 1 << 31) {
            store.begin_unit();
            for c in store.stamped_chunks() {
                store.end_fade(c, true);
            }
            store.end_unit();
            self.by.clear();
        }
        self.last = Some(now);
        self.by.retain(|c, f| {
            let held =
                store.blocks.get(c).is_some_and(|b| b.0 == f.block) && store.kept.contains_key(c);
            let ended =
                f.at.is_some_and(|at| now.wrapping_sub(at.wrapping_sub(1)) >= f.frames);
            if held && ended {
                store.end_fade(*c, false);
            }
            held && !ended
        });
    }

    /// `c`'s block was replaced or dropped outside a landing (a dig's provisional block).
    pub(in crate::bake) fn forget(&mut self, c: &[i32; 3]) {
        self.by.remove(c);
    }

    /// Whether `c`'s block runs a dig job's fade (as [`dig_fading`]).
    pub(in crate::bake) fn dig(&self, c: &[i32; 3]) -> bool {
        self.by.get(c).is_some_and(|f| f.dig)
    }

    /// Whether `c`'s block fades in the light pass.
    pub(in crate::bake) fn has(&self, c: &[i32; 3]) -> bool {
        self.by.contains_key(c)
    }

    /// The fades running.
    pub(in crate::bake) fn len(&self) -> usize {
        self.by.len()
    }
}

impl BakeQueue {
    /// A stamp the render half wrote outside a step (a stopped bake thread's lists, applied at
    /// the hand-back), into the book and the store's copy.
    pub(crate) fn stamped(&mut self, store: &mut Store, stamp: Stamped) {
        self.shader_fades.stamped(store, stamp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One brick's record at the block's start (`dir` points past it), its cells' key words
    /// baked with bytes `v`.
    fn block(v: u8) -> Vec<u32> {
        let record = record_words(BRICK_CELL);
        let mut b = vec![0u32; CHUNK_BRICKS + record];
        b[0] = ((CHUNK_BRICKS + record) as u32) << 11 | 1;
        for cell in (CHUNK_BRICKS..CHUNK_BRICKS + record).step_by(BRICK_WORDS) {
            let k = cell + KEY_WORD;
            b[k] = u32::from_le_bytes([v; 4]);
            b[k + 1] = KEY_BAKED | u32::from(v) | u32::from(v) << 8;
        }
        b
    }

    fn fade(start: u64, frames: u32, from: Vec<u32>, dig: bool) -> Fade {
        Fade {
            first: 0,
            from,
            start,
            frame: 0,
            frames,
            vis: false,
            dig,
        }
    }

    /// Done when (4) of Plan 0099 Phase 2: a 16-frame fade whose bake steps arrive at frames 1,
    /// 2, 5, 9 and 16: every shown word lies between its old and new value, never moves back,
    /// moves at most the elapsed frames' share of the change plus one unit of rounding, and
    /// equals the new value at frame 16.
    #[test]
    fn a_fade_is_monotone_when_steps_are_skipped() {
        let record = record_words(BRICK_CELL);
        let (old, new) = (10u8, 250u8);
        let (from, to) = (block(old), block(new));
        // Placed in the step at frame 1, whose fades stage shows its first frame: before it the
        // pool showed `from`, the fade's frame 0.
        let mut f = fade(1, FADE, from.clone(), false);
        let key = CHUNK_BRICKS + KEY_WORD;
        let byte = |w: u32| (w & 255) as i32;
        let mut last = i32::from(old);
        let mut last_frame = 0u64;
        let mut shown = Vec::new();
        for now in [1u64, 2, 5, 9, 16] {
            f.advance(now);
            let t = f.frame as f32 / f.frames as f32;
            fade_mix(&mut shown, &f.from, &to, t, record, f.vis);
            let v = byte(shown[key]);
            assert!(
                (i32::from(old)..=i32::from(new)).contains(&v),
                "frame {now}: {v} outside {old}..={new}"
            );
            assert!(v >= last, "frame {now}: moved back from {last} to {v}");
            // The elapsed frames' share of the change, plus one unit of rounding.
            let share =
                (i32::from(new) - i32::from(old)) * (now - last_frame) as i32 / FADE as i32 + 1;
            assert!(
                v - last <= share,
                "frame {now}: moved {} over {} frames, more than {share}",
                v - last,
                now - last_frame
            );
            last = v;
            last_frame = now;
        }
        assert_eq!(f.frame, f.frames);
        assert_eq!(shown, to, "the target at frame 16");
    }

    /// Plan 0131 Phase 2: what the light pass reads of a fading record (`shader_mix`, the
    /// reference of `store_read.wgsl`'s `store_rgb` and `store_byte`) against the block the
    /// bake half's fade writes (`fade_mix`), at `k / 16` for `k` 1 to 16 over three block
    /// pairs: within one `rgb9e5` step a channel and one byte step a visibility; the target
    /// itself at `k = 16`, and at a shader frame behind the stamp (`d` wrapped).
    #[test]
    fn the_shader_mix_matches_fade_mix() {
        let record = record_words(BRICK_CELL);
        // One cell at the block's start: its directions, its key and sky bytes and their flags.
        let pair = |rgb: [f32; 3], bytes: u8, key: u32, sky: u32| {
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
            b[c + KEY_WORD] = u32::from_le_bytes([bytes, 255 - bytes, bytes / 2, 7]);
            b[c + KEY_WORD + 1] = key | u32::from(bytes) | u32::from(255 - bytes) << 8;
            b
        };
        let pairs = [
            // Both baked under a key and a sky, the sky riding the fade.
            (
                pair([0.02, 0.5, 3.0], 10, KEY_BAKED, VIS_BAKED),
                pair([7.5, 0.001, 0.25], 250, KEY_BAKED, VIS_BAKED),
                true,
            ),
            // The from block holds no key and a dig's stale sky: neither byte set mixes.
            (
                pair([0.0, 0.0, 0.0], 200, 0, VIS_BAKED | SKY_STALE),
                pair([120.0, 60.0, 30.0], 40, KEY_BAKED, VIS_BAKED),
                true,
            ),
            // The sky off the fade: its bytes are the target's.
            (
                pair([900.0, 0.3, 0.004], 1, KEY_BAKED, VIS_BAKED),
                pair([0.0005, 0.0002, 0.0001], 128, KEY_BAKED, VIS_BAKED),
                false,
            ),
        ];
        let (c, at) = (CHUNK_BRICKS, 1001u32);
        let byte = |r: &[u32], word: usize, f: usize| (r[word + f / 4] >> (8 * (f % 4))) & 255;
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
                let ((rgb, bytes), t) = read(from, to, *vis, at - 1 + (k - 1));
                assert_eq!(t, (k < FADE).then_some(k as f32 / FADE as f32), "frame {k}");
                // The fades stage writes the mix, and at the last frame the target itself
                // (`advance_fades`).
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
                    for (i, word) in [KEY_WORD, VIS_WORD].into_iter().enumerate() {
                        let want = byte(&shown[c..], word, f) as f32;
                        let d = (bytes[i][f] - want).abs();
                        assert!(d <= 1.0, "frame {k} face {f}: {} {want}", bytes[i][f]);
                        if k == FADE {
                            assert_eq!(bytes[i][f], byte(&to[c..], word, f) as f32);
                        }
                    }
                }
            }
            // A frame set behind the stamp (a rig's reset): `d` wraps, the target.
            for frame in [at - 2, at - 3, 3, 0] {
                assert_eq!(read(from, to, *vis, frame).1, None, "frame {frame}");
            }
        }
        // The second pair's key and sky bytes are the target's all the way.
        let (from, to, vis) = &pairs[1];
        let ((_, bytes), _) = read(from, to, *vis, at + 3);
        for (row, word) in [(bytes[0], KEY_WORD), (bytes[1], VIS_WORD)] {
            for (f, b) in row.iter().enumerate() {
                assert_eq!(*b, byte(&to[c..], word, f) as f32);
            }
        }
    }

    /// Done when (8) of Plan 0099 Phase 2: ring 1 of a split chunk placed at frame 10, bake
    /// steps at frames 11, 13 and 14: ring 2 opens at neither 11 nor 13 and opens at 14 (the
    /// openings run before the step's fades stage, which drops an ended fade). A chunk under a
    /// 16-frame landing fade opens its dig's bricks in the first step.
    #[test]
    fn ring_two_waits_out_a_dig_fade_whose_steps_are_skipped() {
        let c = [1, 2, 3];
        let mut fades = BTreeMap::new();
        // Placed at frame 10, whose fades stage shows its first frame.
        let mut f = fade(10, DIG_FADE, block(0), true);
        f.advance(10);
        fades.insert(c, f);
        let mut opened = Vec::new();
        for now in [11u64, 13, 14] {
            // The opening, then the fades stage.
            if !dig_fading(&fades, &c) {
                opened.push(now);
            }
            if fades.get_mut(&c).is_some_and(|f| f.advance(now)) {
                fades.remove(&c);
            }
        }
        assert_eq!(opened.first(), Some(&14), "ring 2 opened at {opened:?}");
        // A landing fade, not a dig's: no wait.
        let mut fades = BTreeMap::new();
        fades.insert(c, fade(0, FADE, block(0), false));
        assert!(!dig_fading(&fades, &c));
    }
}
