// `gpu_outdoor`'s flicker strips (Plan 0086, the owner's ask of 2026-11-18), included by
// `gpu_outdoor.rs` (kept apart for the file-size cap).

mod flicker {
    /// Plan 0086 Phase 24a bar 2 (ADR-0076 rule 4's form): a dig changes nothing outside its
    /// reach. `reading::dig_split`'s rig (the hills of seed 1 at noon, the spawn's view 30 degrees
    /// down, the fly-through's defaults, FSR 2 from 640 x 360 to 960 x 540, the live queue drained;
    /// `SVET_SPLIT_TIME` another hour), the 1 m dig about 35 voxels ahead: over every frame pair
    /// from the one ending at the dig's frame N to N + 16, the share of display pixels outside
    /// the box dilated by 64 voxels whose largest channel changes by over 4 levels is at most
    /// the larger of 0.5 % and 1.5 times the still pairs' largest share over the same band
    /// (restated by Plan 0094 Phase 7a: a still image at 17:00 reads about 1 % there by
    /// itself; the still pairs printed);
    /// at N the lighting pixels outside the dilated box that cast the sky ray are no more than
    /// at N - 1 and those of age 0 no more than the most of the 8 still frames before, the
    /// history word's flags (its low 16 bits) as at N - 1 with the upscaler's (bit 1) set and the
    /// light history's (bit 0) as the setting's (bit 2: `Lighting::light_history_far`, on in the
    /// fly-through's defaults, so a valid history sets it), the word's still count (bits 16 and
    /// up, the frames since the view last changed) one over N - 1's, so the dig restarts
    /// neither, neither change bit raised and the restarts unchanged. The share
    /// inside the dilated box is printed (Phase 21's bars hold there).
    #[test]
    #[ignore = "soak"]
    fn a_dig_changes_nothing_outside_its_reach() {
        let Some(rows) = reading::dig_split() else {
            return;
        };
        let b = reading::SPLIT_BEFORE;
        let (still, after) = rows.split_at(b);
        let n = &after[0];
        let worst = after
            .iter()
            .map(|r| r.share_out)
            .fold(0.0f64, f64::max);
        let still_max = still
            .iter()
            .skip(1)
            .map(|r| r.share_out)
            .fold(0.0f64, f64::max);
        println!(
            "dig: outside the reach at most {worst:.3} % over 4 (the still pairs' max {still_max:.3} %); inside at N {:.3} %",
            n.share_in
        );
        let line = f64::max(0.5, 1.5 * still_max);
        assert!(
            worst <= line,
            "outside the reach: {worst:.3} % over 4 levels, the line {line:.3} %"
        );
        assert!(
            n.cast_out <= still[b - 1].cast_out,
            "sky rays cast outside the reach: {} at N, {} at N - 1",
            n.cast_out,
            still[b - 1].cast_out
        );
        let age0 = still.iter().map(|r| r.age0_out).max().unwrap_or(0);
        assert!(n.age0_out <= age0, "age 0 outside: {} at N, at most {age0} still", n.age0_out);
        // `Params::history`: flags in the low 16 bits, the still frames' count above them.
        let (flags, count) = (|h: u32| h & 0xFFFF, |h: u32| h >> 16);
        let before = still[b - 1].history;
        assert_eq!(flags(n.history), flags(before), "the history flags at N and N - 1");
        assert_eq!(
            count(n.history),
            count(before) + 1,
            "the still count at N against N - 1's"
        );
        assert_eq!(n.history & 0b10, 0b10, "the upscaler's history bit at N");
        assert_eq!(
            n.history & 1,
            n.history >> 2 & 1,
            "the light history's bit at N against the setting's"
        );
        assert!(!n.flags_changed, "no change bit at N");
        assert_eq!(n.restarts, still[b - 1].restarts, "no restart at N");
    }

    /// Plan 0098 Phase 17: a fresh hole holds its value until its light lands, and the light
    /// lands within a few frames. `dig_line::hold::claims`' runs (the owner's pose at window
    /// 98d: the forest's spawn at `--sun 10,180`, looking steeply down; the fly-through's frame
    /// and queue flags), sequence A (three digs down one ray, the third with the second in
    /// flight) and B (five digs about the view's centre eight frames apart, a sixth into the
    /// first) on the waiting queue (600 frames in: lavapipe's rig never drains, 161 chunks in
    /// view waiting), and A at the queue's start for the reference landing. No arm is the
    /// baseline: every display pixel is read against its own luma before its dig group
    /// (`before`) and in the group's last frame (`after`), the groups taken at ring 1's
    /// landing (a dig made by the one ahead's ring-1 landing joins its group), so `after` is
    /// the frame before the next group's dig (B: the frame before the next dig; the owner's
    /// pick, 2026-11-24, over the queue's landing of every job). With L the frame a dig's
    /// ring 1 lands: L is at most the dig's frame plus 8 for every dig, and no later than the
    /// reference's plus 1; from each dig's frame to L + `DIG_FADE` the hole's share over 32
    /// levels above the larger of `before` and `after`, and its share over 32 below the
    /// smaller, are each at most 2 %, and its share above over 8 and over 16 levels at most
    /// A 0.10 and 0.05 %, B 0.40 and 0.15 %; after that until the next dig, the same at 4 levels; the
    /// ring's at 4 levels in every frame; dots at most the settled frame's plus 1 point; the
    /// ring and the frame within 1 level of N - 1 until the first landing; and from each
    /// group's landing no step away from its settled mean over 1 level; and the bars of
    /// `dig_line::hold::bar_misses` (each dig's ring at D+0 and D+1, the ring's worst frame,
    /// the hole's black over 32 levels before the landing). `SVET_DIG`'s arm
    /// (`support::defects::dig_spec`) replaces the defaults'. Every
    /// run steps in the stepper's device-wait mode, so a landing is a count of frames, not the
    /// device's pace.
    #[test]
    #[ignore = "soak"]
    fn a_fresh_hole_holds_its_value_until_its_light_lands() {
        use super::dig_line::hold::claims;
        let (_, arm, _) = super::support::defects::dig_spec(("above", "default", 0));
        let Some(reference) = claims("A", false, &arm, true) else {
            return;
        };
        let reference = reference.land[0].expect("the reference dig lands");
        for seq in ["A", "B"] {
            let c = claims(seq, true, &arm, true).expect("the adapter");
            println!(
                "{}hole {seq} {arm}: ring 1 lands D+{:?} (reference D+{reference}); before the landing white {:.2} % black {:.2} % (32 levels), after white {:.2} % black {:.2} %, ring white {:.2} % black {:.2} %, dots {:.2} % (settled {:.2} %), shift {:.2}, away {:+.2}",
                c.text, c.land, c.before[0], c.before[1], c.after[0], c.after[1], c.ring[0], c.ring[1], c.dots[0], c.dots[1], c.shift, c.away
            );
            for (k, l) in c.land.iter().enumerate() {
                let l = l.unwrap_or_else(|| panic!("{seq} dig {} never lands", k + 1));
                assert!(l <= 8 && l <= reference + 1, "{seq} dig {}: ring 1 lands D+{l} (reference D+{reference})", k + 1);
            }
            assert!(c.before[0] <= 2.0, "{seq}: the hole whitens before its light lands: {:.2} %", c.before[0]);
            assert!(c.before[1] <= 2.0, "{seq}: the hole blackens before its light lands: {:.2} %", c.before[1]);
            // The white share at 8 and 16 levels: the black shares stay printed (the dark start
            // is the accepted look). The bars are Plan 0105 Phase 7a's reading of this test on
            // lavapipe, A 0.07 and 0.01 %, B 0.32 and 0.11 %; session 6's own mechanism was
            // never read on these sequences on lavapipe.
            let white_bar = if seq == "A" { [0.10, 0.05] } else { [0.40, 0.15] };
            for (k, l) in [8, 16].into_iter().enumerate() {
                assert!(
                    c.white[k] <= white_bar[k],
                    "{seq}: the hole whitens over {l} levels before its light lands: {:.2} % against {:.2} %",
                    c.white[k],
                    white_bar[k]
                );
            }
            // Plan 0105 Phase 7b3b's bars, every miss named (`dig_line::hold::bar_misses`).
            let misses = super::dig_line::hold::bar_misses(seq, &c);
            assert!(misses.is_empty(), "{}", misses.join("; "));
            assert!(c.after[0] <= 2.0 && c.after[1] <= 2.0, "{seq}: not settled after the fade: {:?}", c.after);
            assert!(c.ring[0] <= 2.0 && c.ring[1] <= 2.0, "{seq}: the ring: {:?}", c.ring);
            assert!(c.dots[0] <= c.dots[1] + 1.0, "{seq}: dots {:.2} % against {:.2} % + 1", c.dots[0], c.dots[1]);
            assert!(c.shift <= 1.0, "{seq}: the ring or the frame shifts before the landing: {:.2}", c.shift);
            assert!(c.away <= 1.0, "{seq}: the landing is not one fade: {:+.2}", c.away);
        }
    }

    pub(super) mod reading {
        use svet_render::test_support::{FrameSetters, LightSetters};
        use super::super::support;
        use support::defects::{Shot, Stepper, dig_ahead, grid_of, queue_step};
        use support::terms::Rig;
        use svet_render::Camera;

        /// The strips' internal size; FSR 2 at 1.5 takes it to [`OUT`].
        pub(in super::super) const INTERNAL: [u32; 2] = [640, 360];
        pub(in super::super) const OUT: [u32; 2] = [960, 540];
        /// The display levels a pixel's largest channel must change by between consecutive
        /// frames to count.
        const OVER: [u8; 2] = [4, 8];

        /// [`flicker_dig_split`]'s rig and split: its rows, `None` without an adapter.
        pub(in super::super) fn dig_split() -> Option<Vec<SplitRow>> {
            let (mut rig, cam) = support::terms::hills_rig()?;
            let cam = pitched(&cam, -30.0);
            let mut s = strip_frame(&mut rig, split_sky(), &cam);
            let arm = std::env::var("SVET_OUTDOOR_ARM").unwrap_or_else(|_| "no-pool".into());
            s.frame.light_mut().set_light_hooks(svet_render::settings::LightHooks {
                pool: !arm.ends_with("no-pool"),
                seed_stale_f: arm.starts_with("seed-f"),
                ..Default::default()
            });
            println!("split: arm {arm}");
            // Drained before the dig, so the split reads one state on any binary.
            let mut n = 0;
            while n < 30_000 && !s.frame.light().bake_queue().is_some_and(|q| q.empty()) {
                queue_step(&mut rig, &mut s.frame, &cam);
                s.run(&rig, &cam);
                n += 1;
            }
            println!(
                "split: drained {} after {n} more frames",
                s.frame.light().bake_queue().is_some_and(|q| q.empty())
            );
            settle(&mut rig, &mut s, &cam, 240);
            Some(split_frames(&mut rig, &mut s, &cam, "dig", &mut queue_step))
        }

        /// Frames read after the dig's jobs have landed and their fades ended.
        pub(in super::super) const DIG_TAIL: usize = 24;

        /// The arm's tokens over the fly-through's defaults (the picks of ADR-0082):
        /// `calm` (the picks named: key far column, key far mix step, the band 4..8, the
        /// disc), then one put back each: `baked` (key far baked), `blend` (key far mix
        /// blend), `band` (the band 2..6), `approach` (the approach penumbra); `pin` the
        /// exposure manual at its settled value from the settle's end.
        pub(in super::super) fn dig_arm(f: &mut svet_render::Frame, arm: &str) -> bool {
            let mut l = f.lighting();
            let mut look = f.look();
            let mut pin = false;
            for t in arm.split(',') {
                match t {
                    "default" => {}
                    "calm" => {
                        l.key_far = svet_render::settings::KeyFar::Column;
                        l.key_far_mix = svet_render::settings::KeyFarMix::Step;
                        l.penumbra = svet_render::settings::Penumbra::Disc;
                        look.far_normal = [4.0, 8.0];
                    }
                    "baked" => l.key_far = svet_render::settings::KeyFar::Baked,
                    "blend" => l.key_far_mix = svet_render::settings::KeyFarMix::Blend,
                    "band" => look.far_normal = [2.0, 6.0],
                    "approach" => l.penumbra = svet_render::settings::Penumbra::Approach,
                    "pin" => pin = true,
                    // The dig timeline's: the bake's candidates at 0 (`dig_line::line_run`).
                    "cand0" => {}
                    other => panic!("unknown dig arm token {other}"),
                }
            }
            f.set_lighting(l);
            f.set_look(look);
            pin
        }

        /// The pitch of the dig from above (degrees, up positive): the owner's pose at W3
        /// (`1b-dig2-during.png`: the forest's spawn, looking steeply down at open ground).
        pub(in super::super) const ABOVE_PITCH: f32 = -65.0;

        /// The split's sky (noon).
        fn split_sky() -> svet_render::sky::Sky {
            noon()
        }

        /// Frames [`flicker_dig_split`] reads after the dig's.
        const SPLIT_AFTER: usize = 16;
        /// Frames it reads before the dig, the last N - 1.
        pub(in super::super) const SPLIT_BEFORE: usize = 8;

        /// One frame of the split: its read-backs and counters.
        struct SplitFrame {
            shot: Shot,
            history: u32,
            lighting: u32,
            restarts: u64,
            sky_changed: bool,
            lights_changed: bool,
            store_chunks: u64,
            store_coarse: u64,
            window: Option<svet_world::ChunkExtent>,
            q: svet_render::bake::QueueStats,
            /// Per lighting pixel: the stored part's, the direct part's and the filter's output
            /// luminance, the pair's sky mean and the stored flag (the moments' w).
            parts: Vec<[f32; 5]>,
        }

        /// A frame's queue step (and, on a streamed rig, the stream's poll and the mirror's
        /// sync before it).
        type Tick<'a> = dyn FnMut(&mut Rig, &mut svet_render::Frame, &Camera) -> svet_render::bake::QueueStats + 'a;

        fn split_frame(rig: &mut Rig, s: &mut Stepper, cam: &Camera, tick: &mut Tick<'_>) -> SplitFrame {
            let q = tick(rig, &mut s.frame, cam);
            let shot = s.step(rig, cam);
            let f = &s.frame;
            let (history, lighting) = svet_render::debug::last_encoded_flags(f);
            let st = f.light().store().stats(0, 0, 0);
            let parts = {
                use svet_render::debug::read_rgba16f;
                let (d, q) = (&rig.device, &rig.queue);
                let lum = |p: &[f32; 4]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
                let acc = read_rgba16f(d, q, svet_render::debug::accumulated(f));
                let dir = read_rgba16f(d, q, svet_render::debug::direct_accumulated(f));
                let fil = read_rgba16f(d, q, svet_render::debug::filtered(f));
                let pair = read_rgba16f(d, q, svet_render::debug::visibility_pair(f));
                let mom = read_rgba16f(d, q, svet_render::debug::moments(f));
                (0..acc.len())
                    .map(|i| [lum(&acc[i]), lum(&dir[i]), lum(&fil[i]), pair[i][0], mom[i][3]])
                    .collect()
            };
            SplitFrame {
                parts,
                shot,
                history,
                lighting,
                restarts: svet_render::debug::history_restarts(f),
                sky_changed: svet_render::debug::sky_changed(f),
                lights_changed: svet_render::debug::lights_changed(f),
                store_chunks: st.chunks,
                store_coarse: st.coarse_chunks,
                window: f.light().store().piece(),
                q,
            }
        }

        /// The split's frames on `rig` from a settled `s`: N - 1, the dig, N .. N + SPLIT_AFTER;
        /// the table printed and written, its rows returned.
        #[allow(
            clippy::too_many_lines,
            reason = "a reading's table: the counters, the shares and the parts per frame"
        )]
        fn split_frames(
            rig: &mut Rig,
            s: &mut Stepper,
            cam: &Camera,
            scene: &str,
            tick: &mut Tick<'_>,
        ) -> Vec<SplitRow> {
            let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../live/flicker")
                .join(scene)
                .join("current/split");
            std::fs::create_dir_all(&dir).expect("the split's directory");
            let mut frames: Vec<SplitFrame> = (0..SPLIT_BEFORE).map(|_| split_frame(rig, s, cam, tick)).collect();
            let (min, max) = dig_ahead(rig, &mut s.frame, cam);
            let (lo, hi) = (min.map(|v| v - 64), max.map(|v| v + 64));
            for _ in 0..=SPLIT_AFTER {
                frames.push(split_frame(rig, s, cam, tick));
            }
            let inside = |h: &[f32; 4]| {
                h[3] < 1e30
                    && (0..3).all(|k| {
                        let v = h[k].floor() as i64;
                        (lo[k]..=hi[k]).contains(&v)
                    })
            };
            let n = (OUT[0] * OUT[1]) as usize;
            let gw_of = |sh: &Shot| {
                ((sh.hits.len() as f64 * f64::from(INTERNAL[0]) / f64::from(INTERNAL[1]))
                    .sqrt()
                    .round() as usize)
                    .max(1)
            };
            let mut out = String::new();
            let mut worst = 0.0f64;
            let mut rows = Vec::with_capacity(frames.len());
            for (k, fr) in frames.iter().enumerate() {
                let label = if k < SPLIT_BEFORE {
                    format!("N-{}", SPLIT_BEFORE - k)
                } else {
                    format!("N+{}", k - SPLIT_BEFORE)
                };
                let sh = &fr.shot;
                let (mut cast_in, mut cast_out, mut a0_in, mut a0_out, mut g_in) =
                    (0u32, 0u32, 0u32, 0u32, 0u32);
                for (g, h) in sh.hits.iter().enumerate() {
                    let i = inside(h);
                    g_in += u32::from(i);
                    let c = u32::from(sh.cast[g]);
                    let a = u32::from(h[3] < 1e30 && sh.age[g] < 0.5);
                    if i {
                        cast_in += c;
                        a0_in += a;
                    } else {
                        cast_out += c;
                        a0_out += a;
                    }
                }
                let mut pair = String::new();
                let (mut share_in, mut share_out) = (0.0, 0.0);
                if k > 0 {
                    let a = &frames[k - 1].shot;
                    let gw = gw_of(sh);
                    let (mut over_in, mut over_out, mut px_in) = (0u64, 0u64, 0u64);
                    for i in 0..n {
                        let g = grid_of(i, OUT[0] as usize, OUT[1] as usize, gw, sh.hits.len());
                        let is_in = inside(&sh.hits[g]) || inside(&a.hits[g]);
                        px_in += u64::from(is_in);
                        let d = (0..3)
                            .map(|j| a.display[i * 4 + j].abs_diff(sh.display[i * 4 + j]))
                            .max()
                            .unwrap_or(0);
                        if d > OVER[0] {
                            if is_in {
                                over_in += 1;
                            } else {
                                over_out += 1;
                            }
                        }
                    }
                    let px_out = n as u64 - px_in;
                    share_out = 100.0 * over_out as f64 / px_out.max(1) as f64;
                    share_in = 100.0 * over_in as f64 / px_in.max(1) as f64;
                    if k >= SPLIT_BEFORE {
                        worst = worst.max(share_out);
                    }
                    pair = format!(
                        "; over 4 inside {share_in:.3} % of {px_in}, outside {share_out:.3} % of {px_out}"
                    );
                }
                rows.push(SplitRow {
                    share_in,
                    share_out,
                    cast_out,
                    age0_out: a0_out,
                    history: fr.history,
                    flags_changed: fr.sky_changed || fr.lights_changed,
                    restarts: fr.restarts,
                });
                let ms = |name: &str| {
                    svet_render::FRAME_PASSES
                        .iter()
                        .position(|&p| p == name)
                        .and_then(|i| sh.passes.get(i).copied())
                        .unwrap_or(f64::NAN)
                };
                pair.push_str(&format!(
                    "; ms light {:.3} temporal {:.3} atrous {:.3} step {:.3}; step samples {} dig bricks {}",
                    ms("light"),
                    ms("temporal"),
                    ms("atrous"),
                    fr.q.stages.total_ms,
                    fr.q.samples,
                    fr.q.dig_bricks
                ));
                let line = format!(
                    "split {scene} {label}: history bits {:#04b}, lighting {:#010x} (sky changed {}, lights changed {}), restarts {}; \
                     store chunks {} coarse {} window {:?}; queue digs {} digs baked {} whole {} depth {}; \
                     lighting px inside {g_in}: cast in {cast_in} out {cast_out}, age 0 in {a0_in} out {a0_out}; \
                     missing {} chained {} black {}{pair}",
                    fr.history,
                    fr.lighting,
                    fr.sky_changed,
                    fr.lights_changed,
                    fr.restarts,
                    fr.store_chunks,
                    fr.store_coarse,
                    fr.window.map(|w| (w.min.0, w.size())),
                    fr.q.digs,
                    fr.q.digs_baked,
                    fr.q.digs_whole,
                    fr.q.depth,
                    sh.missing,
                    sh.chained,
                    sh.black,
                );
                println!("{line}");
                out.push_str(&line);
                out.push('\n');
                if (SPLIT_BEFORE - 1..SPLIT_BEFORE + 3).contains(&k) {
                    // The parts' means over the lighting pixels inside that cast at the dig's
                    // frame N, at this frame.
                    let n_sh = &frames[SPLIT_BEFORE].shot;
                    let mut sum = [0.0f64; 5];
                    let mut cnt = 0u64;
                    for (g, p) in fr.parts.iter().enumerate() {
                        if g < n_sh.cast.len() && n_sh.cast[g] && inside(&n_sh.hits[g]) {
                            cnt += 1;
                            for j in 0..5 {
                                sum[j] += f64::from(p[j]);
                            }
                        }
                    }
                    let m = sum.map(|v| v / cnt.max(1) as f64);
                    let line = format!(
                        "split {scene} {label} parts over N's cast pixels ({cnt}): stored {:.4} direct {:.4} filtered {:.4} pair x {:.4} stored flag {:.3}",
                        m[0], m[1], m[2], m[3], m[4]
                    );
                    println!("{line}");
                    out.push_str(&line);
                    out.push('\n');
                }
                if (SPLIT_BEFORE - 1..SPLIT_BEFORE + 3).contains(&k) {
                    support::write_png(
                        &dir.join(format!("frame-{label}.png")),
                        &sh.display,
                        OUT[0],
                        OUT[1],
                    );
                }
            }
            let line = format!(
                "split {scene}: the largest outside share over 4 over the pairs from N - 1 to N on {worst:.3} %; adapter {}",
                rig.adapter
            );
            println!("{line}");
            out.push_str(&line);
            std::fs::write(dir.join("split.txt"), out).expect("the split's table");
            rows
        }

        /// One frame of [`split_frames`]: frames N - [`SPLIT_BEFORE`] to N - 1, then N to N +
        /// [`SPLIT_AFTER`]; the shares (percent of the display pixels over 4 levels against the
        /// frame before; 0 at the first) inside and outside the box dilated by 64 voxels, and the
        /// frame's counters.
        pub(in super::super) struct SplitRow {
            pub share_in: f64,
            pub share_out: f64,
            /// Lighting pixels outside the dilated box that cast the sky ray, and whose
            /// history's age is 0.
            pub cast_out: u32,
            pub age0_out: u32,
            pub history: u32,
            /// The sky or the lights' change bit.
            pub flags_changed: bool,
            pub restarts: u64,
        }

        fn noon() -> svet_render::sky::Sky {
            flythrough::daylight::Clock::default().sky(flythrough::outdoor::BASE_Z as f32)
        }

        /// `cam` with its heading kept and its pitch set to `deg` (up positive).
        pub(in super::super) fn pitched(cam: &Camera, deg: f32) -> Camera {
            let p = cam.position.to_array();
            let f = cam.basis().0.to_array();
            let h = (f[0] * f[0] + f[1] * f[1]).sqrt().max(1e-6);
            let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
            let d = [f[0] / h * c, f[1] / h * c, s];
            flythrough::camera_looking_at(p, [p[0] + d[0], p[1] + d[1], p[2] + d[2]])
        }

        /// The fly-through's frame at its defaults on `rig` (the look, voxel leaves, the lamp
        /// off, the outdoor auto exposure, FSR 2 at 1.5, the live queue at
        /// the fly-through's settings), `sky` set, the queue stepped until it drains (at most
        /// 30 000 frames).
        fn strip_frame(rig: &mut Rig, sky: svet_render::sky::Sky, cam: &Camera) -> Stepper {
            strip_frame_with(rig, sky, cam, None, false)
        }

        /// [`strip_frame`], the exposure pinned at `pin` (`Exposure::Manual`) from the first
        /// frame where given, the key light off with `key_off`.
        fn strip_frame_with(
            rig: &mut Rig,
            sky: svet_render::sky::Sky,
            cam: &Camera,
            pin: Option<f32>,
            key_off: bool,
        ) -> Stepper {
            let f = flicker_frame(rig, sky, pin, key_off);
            let mut s = Stepper::new(rig, f);
            let mut n = 0;
            while n < 30_000 && !s.frame.light().bake_queue().is_some_and(|q| q.empty()) {
                queue_step(rig, &mut s.frame, cam);
                s.run(rig, cam);
                n += 1;
            }
            println!(
                "adapter {}, the queue drained {} after {n} frames",
                rig.adapter,
                s.frame.light().bake_queue().is_some_and(|q| q.empty())
            );
            s
        }

        /// The strips' frame: [`strip_frame_with`]'s settings, the live queue started, no
        /// frame stepped.
        fn flicker_frame(
            rig: &Rig,
            sky: svet_render::sky::Sky,
            pin: Option<f32>,
            key_off: bool,
        ) -> svet_render::Frame {
            flicker_frame_with(rig, sky, pin, key_off, flythrough::LeafShadow::Voxel)
        }

        /// [`flicker_frame`] with the leaves' shadow `leaf`.
        fn flicker_frame_with(
            rig: &Rig,
            sky: svet_render::sky::Sky,
            pin: Option<f32>,
            key_off: bool,
            leaf: flythrough::LeafShadow,
        ) -> svet_render::Frame {
            flicker_frame_at(rig, sky, pin, key_off, leaf, [INTERNAL, OUT])
        }

        /// [`flicker_frame_with`] at the internal and output sizes `sizes`.
        pub(in super::super) fn flicker_frame_at(
            rig: &Rig,
            sky: svet_render::sky::Sky,
            pin: Option<f32>,
            key_off: bool,
            leaf: flythrough::LeafShadow,
            sizes: [[u32; 2]; 2],
        ) -> svet_render::Frame {
            let mut f = svet_render::Frame::with_sizes(&rig.device, &rig.queue, sizes[0], sizes[1]);
            f.set_upscaler_kind(
                svet_render::settings::UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings::default()),
            );
            f.light_mut().set_count_store(true);
            f.set_look(svet_render::settings::LookSettings {
                far_normal: flythrough::LookPreset::DEFAULT.far_normal,
                ..svet_render::settings::LookSettings::default()
            });
            f.set_material_styles(
                &flythrough::outdoor_styles(leaf),
            );
            f.set_lighting(svet_render::settings::Lighting {
                lamp: false,
                exposure: svet_render::exposure::Exposure::Auto(svet_render::exposure::AutoExposure {
                    min: flythrough::cli::OUTDOOR_MIN,
                    ..svet_render::exposure::AutoExposure::default()
                }),
                ..flythrough::default_lighting()
            });
            if let Some(e) = pin {
                f.set_lighting(svet_render::settings::Lighting {
                    exposure: svet_render::exposure::Exposure::Manual(e),
                    ..f.lighting()
                });
            }
            if key_off {
                f.light_mut().set_light_hooks(svet_render::settings::LightHooks {
                    key_off: true,
                    ..Default::default()
                });
            }
            f.set_sky(Some(sky));
            f.set_dt(1.0 / 60.0);
            f.light_mut().start_bake_queue(
                &rig.gpu,
                svet_render::bake::queue_settings(),
                svet_render::bake::Slice::DEFAULT,
            );
            f.light_mut().set_bake_coarse(8, 2);
            f
        }

        pub(in super::super) fn settle(rig: &mut Rig, s: &mut Stepper, cam: &Camera, frames: u32) {
            for _ in 0..frames {
                queue_step(rig, &mut s.frame, cam);
                s.run(rig, cam);
            }
        }

    }
}
