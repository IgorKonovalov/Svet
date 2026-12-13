//! The run's per-frame update: the frame, the stream step, the audio step and the draw.

use crate::app::{mark, ms_since};
use crate::audio::{MIC_VOICE, room_line, room_sent_line};
use crate::autopilot::Leg;
use crate::edits::voxel_of;
use crate::hud::menu::{self, Passed, all_keys, keep};
use crate::hud::{self};
use crate::now;
use crate::path::{TesterAction, TesterInput, tester_action};
use crate::percentile;
use crate::profiler::budget::{self, Budget, budget_scope};
use crate::profiler::scoped;
use crate::run::Run;
use crate::run::fade::{FADE_DIGS, FADE_END, FadeSample, fade_lamp, fade_report};
use crate::run::hud_feed::Overlay;
use crate::run::hud_feed::{SAMPLES, Samples, crack_shares, print_moving_exposure, read_passes};
use crate::run::hud_lines::{
    band_census_line, belt_line, bins_line, field_line, key_ray_steps, key_steps_line,
    probe_passes_ms, shadow_steps_line, steps_line, window_line,
};
use crate::run::keys::{ORE_PULSE_MEAN, ore_pulse};
use crate::run::loading::fade_loading;
use crate::run::slow_frames::Mark;
use crate::setup::GfxSample;
use std::time::Instant;
use svet_app::{Flow, Gpu, Input, KeyCode, MouseButton, PadButton};
use svet_audio::Command;
use svet_render::debug::StepHistogram;
use svet_render::{HudOverlay, PassTimer, debug::MarchTimer, settings::ViewMode, wgpu};
use svet_runtime::streaming::PressureTerms;

impl Run {
    /// One frame of streaming: update, poll, apply events and sync into the frame's `enc`,
    /// timed together.
    pub(crate) fn stream_step(&mut self, enc: &mut wgpu::CommandEncoder) -> Result<(), String> {
        let (Some(stream), Some(gfx)) = (self.stream.as_mut(), self.gfx.as_mut()) else {
            return Ok(());
        };
        let cam = voxel_of(self.fly.camera.position);
        let view = super::far::stream_view(&self.fly.camera, gfx.frame.output_size());
        stream.streamer.set_view(Some(view));
        let t = now();
        scoped!("stream: request chunks", stream.streamer.update(&[cam]));
        let update_ms = ms_since(t);
        let tp = now();
        let ev = scoped!("stream: take arrivals", stream.poll());
        let poll_ms = ms_since(tp);
        let ta = now();
        gfx.mirror.apply_events(&ev);
        gfx.frame
            .light_mut()
            .take_prepared(&ev.prepared, &self.world);
        gfx.mirror.set_focus(cam);
        let apply_ms = ms_since(ta);
        let ts = now();
        let synced = gfx.mirror.sync(&self.world, enc);
        let sync_ms = ms_since(ts);
        budget::record(Budget::Sync, sync_ms);
        let cpu = ms_since(t);
        stream.stages_ms = [update_ms, poll_ms, apply_ms, sync_ms];
        if let Some(p) = self.hud.run.slow.pending.as_mut() {
            [p.update, p.poll, p.events] = [update_ms, poll_ms, apply_ms];
            p.update_counts = stream.streamer.last_update();
            p.chunks = ev.loaded.len() as u32;
            p.evicted = ev.evicted.len() as u32;
            p.demoted = ev.demoted.len() as u32;
            p.sync_from(sync_ms, synced.as_ref().ok());
        }
        crate::profiler::counters::stream(ev.loaded.len(), ev.evicted.len());
        self.hud.run.poll_ms.push(poll_ms);
        stream.tick_ms.push(ms_since(self.start));
        stream.cpu_ms.push(cpu);
        for e in &ev.errors {
            eprintln!("stream: {e:?}");
        }
        // A sync writes the nearest chunks that fit and defers the rest, which stay queued; an
        // empty sync (nothing fit) is an error that wrote nothing. The pressure rule below
        // lowers the radius until they fit.
        let tick = stream.streamer.ticks();
        stream.last_sync = synced.ok();
        if let Some(s) = &stream.last_sync {
            stream.tally.note_sync(s);
            stream.sync_line.push(s);
            self.hud.run.sync.push(s);
            if let (Some(rec), Some(p)) = (self.recorder.as_mut(), self.player.as_ref()) {
                rec.push_sync(p.clock_s, s);
            }
        }
        // The `sync:` line: the syncs' stages since the last, once a second of wall time in a
        // window or once every 60 frames headless, as the queue's lines.
        let t_ms = ms_since(self.start);
        let due = if self.args.headless {
            self.frame >= stream.sync_line_frame + 60
        } else {
            t_ms - stream.sync_line_ms >= 1000.0
        };
        if due {
            if let Some(line) = stream.sync_line.line() {
                println!("sync: at {:.1} s, frame {}, {line}", t_ms / 1e3, self.frame);
            }
            stream.sync_line.clear();
            stream.sync_line_ms = t_ms;
            stream.sync_line_frame = self.frame;
        }
        let (deferred, empty, error) = match synced {
            Ok(s) => {
                self.hud.sync = (s, sync_ms);
                stream.light_ms = s.light_us as f64 / 1e3;
                stream.light_evicted = s.light_evicted;
                stream.light_refused = s.light_refused;
                // The oldest wait in syncs, one sync per tick, as the time since that tick.
                let n = stream.tick_ms.len();
                let w = s.light_oldest_wait as usize;
                stream.light_wait_ms = if w > 0 && w < n {
                    stream.tick_ms[n - 1] - stream.tick_ms[n - 1 - w]
                } else {
                    0.0
                };
                (s.deferred_chunks, false, None)
            }
            Err(e) => (gfx.mirror.pending_chunks() as u64, true, Some(e)),
        };
        let m = &gfx.mirror;
        let terms = PressureTerms::of(m);
        let (slots, records) = (terms.pool, terms.record);
        if (deferred > 0 || empty) && stream.deferrals.syncs == 0 {
            let what = error.map_or_else(|| "deferred chunks".to_owned(), |e| e.to_string());
            eprintln!(
                "mirror: {deferred} chunks wait for space ({what}) at tick {tick} (pressure {:.4}, units {slots:.4}, records {records:.4}; {} spare slots, {} spare units, {} free pages, {} pages issued, r_full {})",
                m.pressure(),
                m.spare_slots(),
                m.spare_units(),
                m.free_pages().len(),
                m.pages_issued(),
                stream.rule.r_full()
            );
        }
        let ended =
            stream
                .deferrals
                .note(deferred, empty, [f64::from(m.pressure()), slots, records]);
        if let Some(n) = ended {
            println!("mirror: deferral streak of {n} syncs ended at tick {tick}");
        }
        let pressure = gfx.mirror.pressure();
        if let Some(r_full) = stream.rule.step(terms) {
            let r = stream.streamer.config().residency;
            let (r_full, r_lod) = pressure_radii(r, r_full);
            stream.streamer.set_radii(r_full, r_lod);
            gfx.apply(|s| (s.lod.r_full, s.lod.forced_level) = (r_full, None));
            stream.radius_changes += 1;
            println!(
                "radius: r_full {} -> {r_full} at mirror pressure {pressure:.3} after {:.0} ms (tick {tick})",
                r.r_full,
                ms_since(self.start)
            );
        }
        stream.track(&ev, &gfx.mirror);
        let st = stream.streamer.stats();
        stream.stats = Some(st);
        if let Some(k) = stream.tally.fill_due(ms_since(self.start)) {
            let mirrored = gfx.mirror.full_chunks().count() as u64;
            stream.tally.fill[k] = Some([st.resident_full as u64, mirrored]);
        }
        if !stream.full_residency
            && st.in_flight == 0
            && st.queued == 0
            && gfx.mirror.pending_chunks() == 0
        {
            stream.full_residency = true;
            println!(
                "full residency after {:.0} ms: {} full, {} LOD-only chunks, mirror {} B live, {} B allocated, pressure {:.3}, r_full {}",
                ms_since(self.start),
                st.resident_full,
                st.resident_lod,
                gfx.mirror.mirror_bytes(),
                gfx.mirror.allocated_bytes(),
                gfx.mirror.pressure(),
                stream.rule.r_full()
            );
            println!("{}", bins_line(&gfx.mirror));
            if gfx.mirror.field_surface() {
                println!("{}", field_line(&gfx.mirror));
            }
            if self.args.look.band_census {
                println!("{}", band_census_line(&self.world, &gfx.mirror));
            }
        }
        Ok(())
    }

    pub(crate) fn frame(
        &mut self,
        gpu: &Gpu,
        input: &Input,
        dt: f32,
        surface: &wgpu::TextureView,
    ) -> Flow {
        // The profiler's frame closes here: the previous frame's scopes are all finished, and
        // so is its allocation count, closed first so the collector files it on that frame.
        crate::profiler::alloc::frame();
        profiling::finish_frame!();
        budget_scope!(Budget::Frame);
        crate::profiler::tracy::frame(f64::from(dt) * 1e3, || {
            (self.args.profile, self.live_settings())
        });
        if self.is_loading() {
            return self.loading_frame(gpu, input, surface);
        }
        let t0 = now();
        self.next_slow_frame(dt, t0);
        let (pass, exit) = self.key_step(input);
        if let Some(flow) = exit {
            return flow;
        }
        let input = pass.input();
        self.inspect_step(dt);
        // The first frame's delta spans startup, not a frame.
        if self.frame > 0 {
            self.hud.frames.record(dt);
            self.hud.run.wall_ms.push(f64::from(dt) * 1e3);
            if !self.args.headless {
                let h = &mut self.hud;
                h.meter
                    .tick(f64::from(dt) * 1e3, h.run.wall_ms.newest_first());
            }
            self.freeze_if_over(dt * 1e3);
        }
        if self.frame == 0 {
            for _ in 0..self.args.bench {
                self.bench();
            }
        }
        if self.args.light.fade_reading && self.frame < FADE_DIGS {
            self.dig();
        }
        if self.args.dig_at.contains(&self.frame) {
            self.dig();
        }
        if self.args.bench_at.contains(&self.frame) {
            self.bench();
        }
        self.switch |= self.args.switch_at.contains(&self.frame);
        if self.args.profiler_freeze_at == Some(self.frame) {
            self.freeze_with(crate::profiler::freeze::freeze());
            if let Some(f) = self.hud.frozen.as_mut() {
                f.pick_tallest();
            }
        }
        let driven = match self.path_step(input, dt) {
            Some(Flow::Exit) => return Flow::Exit,
            Some(Flow::Continue) => true,
            None => false,
        };
        if driven {
            self.modes
                .cutaway
                .update(&mut self.modes.look, &self.world, self.fly.camera.position);
        } else if self.pilot.is_some() {
            if self.pilot_step() == Flow::Exit {
                return Flow::Exit;
            }
        } else {
            // `--pre-roll-drain` holds the camera; the keys and the menu still act.
            let held = self.draining().then_some(self.fly.camera);
            self.flight_step(input, dt);
            if let Some(camera) = held {
                self.fly.camera = camera;
            }
        }
        scoped!("audio feed", self.audio_step());
        if let Some(n) = self.args.frames
            && self.frame + SAMPLES as u32 == n
        {
            self.samples = Some(Samples::default());
        }
        if self.frame == 0 {
            self.write_start_text();
        }
        let drawn = self.frame;
        self.far_live_step();
        let flow = self.draw(gpu, surface, t0, dt);
        if drawn == 0
            && let Some(s) = self.stream.as_mut()
        {
            s.mark_first_frame(ms_since(self.start));
        }
        if self.frame > drawn {
            self.write_still_at(gpu, drawn);
            #[cfg(feature = "far-read")]
            self.far_read_step(gpu, drawn);
        }
        self.hud.run.slow.mark(Mark::End);
        flow
    }

    /// The frame's input step, before anything else reads the input: under `--tester` the
    /// tester's filter (`F1` its help panel), else the menu's step (`menu::step`, its
    /// activations run here); then `Esc` ends placement mode, else asks before it ends a run
    /// with no path player (a second `Esc` within `QUIT_ASK_MS`; under `--tester` the first),
    /// and `F2` (or the pad's
    /// `Select`) shows or hides the stats overlay. Gives what passes on to the rest of the
    /// frame, and `Flow::Exit` when `Esc` ended the run.
    pub(crate) fn key_step<'a>(&mut self, input: &'a Input) -> (Passed<'a>, Option<Flow>) {
        let pass = if self.args.tester {
            if input.pressed(KeyCode::F1)
                && tester_action(TesterInput::Key(KeyCode::F1)) == Some(TesterAction::Help)
            {
                self.help = !self.help;
            }
            Passed::Filtered(Box::new(tester_filter(input)))
        } else {
            let v = self.run_view();
            let now = ms_since(self.start);
            let routed = menu::step_at(&mut self.menu, input, &self.modes, &v, now);
            for a in routed.acts {
                self.menu_act(a);
            }
            self.sync_ghost();
            routed.pass
        };
        let i = pass.input();
        // `Esc` with the menu closed ends placement mode first, then the run; a path run ends
        // through its player, so its report can say how. Outside `--tester` the run ends on a
        // second `Esc` within `QUIT_ASK_MS` of the first, which shows `QUIT_ASK_WORDS`; any
        // other key, a click, a pad button, the menu or placement mode drops the question.
        let now = ms_since(self.start);
        let esc = i.pressed(KeyCode::Escape);
        if self.quit_asked.is_some_and(|at| {
            now - at >= super::QUIT_ASK_MS
                || self.menu.is_open()
                || self.modes.walkers.belt.on
                || all_keys()
                    .into_iter()
                    .any(|k| k != KeyCode::Escape && input.pressed(k))
                || [MouseButton::Left, MouseButton::Right, MouseButton::Middle]
                    .into_iter()
                    .any(|b| input.clicked(b))
                || PadButton::ALL.into_iter().any(|b| input.pad_pressed(b))
        }) {
            self.quit_asked = None;
        }
        if esc && self.modes.walkers.belt.on {
            self.end_placement("placement off");
        } else if esc && self.player.is_none() {
            if self.args.tester || self.quit_asked.is_some() {
                return (pass, Some(Flow::Exit));
            }
            println!("{}", super::QUIT_ASK_WORDS);
            self.quit_asked = Some(now);
        }
        if !self.args.tester && (i.pressed(KeyCode::F2) || i.pad_pressed(PadButton::Select)) {
            self.cycle_page();
        }
        (pass, None)
    }

    /// In placement mode, the belt appended to the overlay's rows for a `size` window at the
    /// HUD's glyph scale (`entities::belt::append_belt`): to the banner's rows when `banner`,
    /// else the stats'. Gives the belt's backdrop box; `None`, and the rows untouched, out of
    /// the mode.
    pub(crate) fn belt_rows(
        &mut self,
        size: [u32; 2],
        banner: bool,
    ) -> Option<svet_render::hud::HudBox> {
        if !self.modes.walkers.belt.on {
            return None;
        }
        let cell = (8 * crate::run::hud_feed::HUD_SCALE) as usize;
        let grid = (size[0] as usize / cell, size[1] as usize / cell);
        let h = &mut self.hud;
        let text = if banner { &mut h.banner } else { &mut h.text };
        h.paint.clear();
        let b = crate::entities::belt::append_belt(
            text,
            &mut h.colors,
            grid,
            &self.modes,
            ms_since(self.start),
            hud::BANNER_MS,
            &mut h.paint,
        );
        Some(b)
    }

    /// With the chooser open, the belt appended under the menu's panel (`Run::place_menu`'s
    /// rows in the HUD's `overlay` buffers) for a `size` window at the menu's glyph scale, its
    /// frame on the selected slot, its tiles after the chooser's. Gives the belt's backdrop
    /// box; `None`, and the rows untouched, on any other page or closed.
    pub(crate) fn chooser_belt(&mut self, size: [u32; 2]) -> Option<svet_render::hud::HudBox> {
        use crate::hud::menu::PageId;
        if self.args.tester
            || !matches!(
                self.menu.page(),
                Some(PageId::Entities | PageId::Structures)
            )
        {
            return None;
        }
        self.fill_belt();
        let panel = crate::hud::menu::Panel::of(size[0], size[1]);
        let h = &mut self.hud;
        let b = crate::entities::belt::append_belt(
            &mut h.overlay,
            &mut h.overlay_colors,
            (panel.cols, panel.rows),
            &self.modes,
            ms_since(self.start),
            hud::BANNER_MS,
            &mut h.paint,
        );
        Some(b)
    }

    /// Interactive flight's frame: the walk or the flight from `input`, the pan, the keys
    /// ([`Run::handle_input`]) and the cutaway. Under `--tester` `input` is already the
    /// tester's filter's, so only its keys reach the keys' step.
    pub(crate) fn flight_step(&mut self, input: &Input, dt: f32) {
        match self.walk.as_mut() {
            Some(w) => {
                for line in w.update(&self.world, input, &mut self.fly.camera, dt) {
                    println!("{line}");
                }
            }
            None => self.fly.update(input, dt),
        }
        if let Some(p) = &self.modes.pan {
            self.fly.camera.yaw += p.yaw(dt);
        }
        self.handle_input(input);
        self.modes
            .cutaway
            .update(&mut self.modes.look, &self.world, self.fly.camera.position);
    }

    /// Sends the camera to the mixer as its listener and probes the voices' occlusion.
    pub(crate) fn audio_step(&mut self) {
        let listener = crate::listener(&self.fly.camera);
        let Some(audio) = self.audio.as_mut() else {
            if let Some(p) = self.room_probe.as_mut() {
                let mut completed = false;
                p.acoustics
                    .update(&self.world, &p.table, &listener, &[], &mut |cmd| {
                        completed |= matches!(cmd, Command::SetRoom(_))
                    });
                if completed && let Some(r) = p.acoustics.room() {
                    println!("{}", room_line(&r));
                    if p.mix.take_room(r.mean_free_path_m) {
                        println!("{}", p.mix.line());
                    }
                }
            }
            return;
        };
        // A full channel drops this frame's listener; the next frame sends a fresh one.
        let _ = audio.output.set_listener(listener);
        let errors = audio.output.stream_errors();
        if errors > audio.stream_errors {
            println!("audio: {errors} stream errors so far (an underrun is heard as a click)");
            audio.stream_errors = errors;
        }
        if ms_since(audio.stats_at) >= 1000.0 {
            let s = audio.output.take_stats();
            audio.callback_max_ms = s.busy_max_ms;
            audio.stats_at = now();
            if audio.debug {
                println!(
                    "audio-debug: {} callbacks of {}..{} frames, busy max {:.3} ms, gap max {:.2} ms, {} late, peak {:.3}, {} clipped, kink max {:.2e}, {} voices",
                    s.callbacks,
                    s.frames_min,
                    s.frames_max,
                    s.busy_max_ms,
                    s.gap_max_ms,
                    s.late,
                    s.peak,
                    s.clipped,
                    s.kink_max,
                    audio.voices.len()
                );
            }
        }
        for id in audio.output.finished() {
            audio.voices.retain(|(v, _)| *v != id);
        }
        if let Some(mic) = audio.mic.as_mut() {
            // The microphone's voice stands at the listener.
            let _ = audio.output.set_position(MIC_VOICE, listener.position);
            if let Some(v) = audio.voices.iter_mut().find(|(v, _)| *v == MIC_VOICE) {
                v.1 = listener.position;
            }
            let period = mic.input.period_frames();
            if !mic.period_printed && period > 0 {
                println!(
                    "mic: period {period} frames ({:.1} ms)",
                    period as f32 * 1e3 / svet_audio::RATE as f32
                );
                mic.period_printed = true;
            }
            let errors = mic.input.stream_errors();
            if errors > mic.stream_errors {
                println!("mic: {errors} stream errors so far");
                mic.stream_errors = errors;
            }
        }
        let output = &audio.output;
        let t = now();
        let mut completed = false;
        let mut sent_mfp = None;
        let debug = audio.debug;
        let discarded = audio.acoustics.discarded_fans();
        audio.acoustics.update(
            &self.world,
            &audio.table,
            &listener,
            &audio.voices,
            // A full channel drops these targets; the voice is probed again within 500 ms.
            &mut |cmd| {
                if let Command::SetRoom(r) = &cmd {
                    completed = true;
                    sent_mfp = Some(r.mean_free_path_m);
                    if debug {
                        println!("{}", room_sent_line(r));
                    }
                }
                let _ = output.send(cmd);
            },
        );
        audio.update_ms = ms_since(t);
        if let Some(mfp) = sent_mfp
            && audio.mix.take_room(mfp)
        {
            println!("{}", audio.mix.line());
        }
        let now_discarded = audio.acoustics.discarded_fans();
        if debug {
            if now_discarded > discarded && audio.discarded_run == 0 {
                println!("room: fan discarded, the listener is inside a solid");
            }
            if now_discarded > discarded {
                audio.discarded_run += now_discarded - discarded;
            } else if audio.discarded_run > 0 {
                println!(
                    "room: out of the solid after {} discarded fans",
                    audio.discarded_run
                );
                audio.discarded_run = 0;
            }
        }
        if completed
            && (audio.room_line || audio.debug)
            && let Some(r) = audio.acoustics.room()
        {
            println!("{}", room_line(&r));
        }
    }

    pub(crate) fn draw(
        &mut self,
        gpu: &Gpu,
        surface: &wgpu::TextureView,
        t0: Instant,
        dt: f32,
    ) -> Flow {
        let (mut enc, stream_ms, hud) = match self.prepare_frame(gpu, dt) {
            Ok(v) => v,
            Err(flow) => return flow,
        };
        let flying = self
            .pilot
            .as_ref()
            .is_some_and(|p| matches!(p.leg, Leg::Out | Leg::Back));
        if self.gfx.is_none() {
            return Flow::Exit;
        }
        self.configure_frame(gpu, dt, hud);
        let Some(gfx) = self.gfx.as_mut() else {
            return Flow::Exit;
        };
        let params = gfx.frame.params(&gfx.mirror, &self.fly.camera, &self.light);
        // The glance row's `gpu` reads the pass timer on every frame outside `--tester`.
        let timer = gfx.timer.as_ref().filter(|_| {
            !self.args.tester
                || self.samples.is_some()
                || flying
                || hud
                || self.recorder.is_some()
                || self.args.light.lamp_toggle.is_some()
                || self.args.light.fade_reading
        });
        let hud_timer = gfx.hud_timer.as_ref().filter(|_| hud);
        // Under the autopilot's flight the field pass is timed: its GPU time when it has band
        // slots to fill, and the render thread's CPU time recording it.
        let field_timer = gfx.field_timer.as_ref().filter(|_| flying);
        let t_field = now();
        let field_items = gfx
            .mirror
            .update_field_timed(&mut enc, field_timer.map(MarchTimer::writes));
        let field_cpu_ms = ms_since(t_field);
        // Read on every flying frame: a resolve finishes a frame or two after it was recorded.
        let field_reader = field_timer;
        let field_timer = field_timer.filter(|_| field_items > 0);
        if let Some(t) = field_timer {
            t.resolve(&mut enc);
        }
        gfx.frame.encode(&mut enc, &gfx.mirror, &params, timer);
        if let Some(t) = timer {
            t.resolve(&mut enc);
        }
        gfx.frame.light().copy_store_stats(&mut enc);
        gfx.frame.advance();
        let (p, tgt) = (&gfx.presenter, gfx.frame.target());
        scoped!("present encode", p.encode(&mut enc, tgt, surface));
        // The overlay draws on every frame: the stats HUD, or with it off the banner, whose
        // live queue row always shows.
        {
            let [w, h] = gpu.size;
            gfx.hud.encode_timed(
                &mut enc,
                surface,
                w,
                h,
                hud_timer.map(PassTimer::render_writes),
            );
            if let Some(t) = hud_timer {
                t.resolve(&mut enc);
            }
            if let Some(m) = &gfx.meter {
                m.encode(&mut enc, surface, w, h);
            }
        }
        scoped!("frame submit", self.hud.run.slow.submit(&gpu.queue, enc));
        fade_loading(&mut self.loading, gpu, surface);
        if self.args.headless {
            mark(format_args!("frame {}: submitted", self.frame));
        }
        let cpu_ms = ms_since(t0);
        self.hud.exposure = gfx.frame.exposure_readout();
        self.modes.set_readout(self.hud.exposure);
        print_moving_exposure(
            &mut self.exposure_print,
            &self.modes,
            self.hud.exposure,
            ms_since(self.start),
        );

        if self.frame == 0 {
            wait_first_frame(gpu, self.start, self.recorder.as_mut());
        }
        // The timers hand over their newest finished set without waiting (a frame or two old),
        // `None` on a frame with nothing new. `--lamp-toggle` and `--fade-reading` file each set
        // under the frame that drew it, so they wait for this frame's.
        let exact = self.args.light.lamp_toggle.is_some() || self.args.light.fade_reading;
        let pass_ms = read_passes(timer, exact, self.queue.stats.as_ref());
        budget::passes(pass_ms.as_deref());
        let gpu_ms = pass_ms.as_ref().map(|p| p.iter().sum::<f64>());
        let field_gpu_ms = field_reader.and_then(|t| t.try_read_ms());
        let hud_ms = hud_timer.and_then(|t| t.try_read_ms());
        self.hud.run.push(cpu_ms, stream_ms, gpu_ms);
        self.queue.push_frame(self.frame, dt, cpu_ms);
        if self.frame > 0
            && let (Some(rec), Some(p)) = (self.recorder.as_mut(), self.player.as_ref())
        {
            rec.push(p.clock_s, f64::from(dt) * 1e3, cpu_ms, gpu_ms);
        }
        self.hud.cpu_ms = cpu_ms as f32;
        // The HUD keeps the last set read until a newer one finishes, and shows none once its
        // timer is off.
        if timer.is_none() {
            self.hud.march_ms = None;
            self.hud.pass_ms = None;
        } else if pass_ms.is_some() {
            self.hud.march_ms = gpu_ms.map(|v| v as f32);
            self.hud.pass_ms.clone_from(&pass_ms);
        }
        if self.args.light.lamp_toggle.is_some()
            && let Some(p) = &pass_ms
        {
            let window = usize::from(svet_render::debug::probe_light_window(&gfx.frame));
            self.window_ms[window].push(probe_passes_ms(p));
        }
        if self.args.light.fade_reading && self.frame >= FADE_DIGS {
            self.fade
                .push(FadeSample::read(gpu, &gfx.frame, gpu_ms.unwrap_or(0.0)));
        }
        if hud_timer.is_none() {
            self.hud.hud_ms = None;
        } else if let Some(ms) = hud_ms {
            self.hud.hud_ms = Some(ms as f32);
        }
        if flying && let (Some(p), Some(ms)) = (self.pilot.as_mut(), gpu_ms) {
            p.gpu_ms.push(ms);
            if let Some(passes) = &pass_ms {
                p.pass_ms.resize(passes.len(), Vec::new());
                for (v, &ms) in p.pass_ms.iter_mut().zip(passes) {
                    v.push(ms);
                }
            }
        }
        if flying
            && gfx.mirror.field_surface()
            && let Some(p) = self.pilot.as_mut()
        {
            p.field.push(field_items, field_cpu_ms, field_gpu_ms);
        }
        self.push_samples(gpu, cpu_ms, gpu_ms, pass_ms.as_deref(), hud_ms);
        self.frame += 1;
        if self.args.light.fade_reading && self.frame >= FADE_END {
            for line in fade_report(&self.fade) {
                println!("{line}");
            }
            return Flow::Exit;
        }
        if self.args.frames.is_some_and(|n| self.frame >= n) || self.flight_frame(dt) == Flow::Exit
        {
            self.print_exit_readings(gpu);
            return Flow::Exit;
        }
        Flow::Continue
    }

    /// The frame's work before the encode: the tick, the glide, the mirror's sync (streamed or
    /// bounded) recorded into a new encoder, the live queue's step, the autopilot's sample, the
    /// HUD's samples and rows (or the banner alone), and the lamp's scripted presses. Gives the
    /// encoder, the sync's CPU time and whether the stats HUD shows; a failed sync gives the
    /// `Flow` that `mirror_failed` ends the session with.
    fn prepare_frame(
        &mut self,
        gpu: &Gpu,
        dt: f32,
    ) -> Result<(wgpu::CommandEncoder, Option<f64>, bool), Flow> {
        scoped!("fixed tick", self.tick(gpu, dt));
        if let Some(v) = self.args.glide {
            let step = if self.args.headless {
                1.0 / 60.0
            } else {
                dt.clamp(0.0, 0.1)
            };
            let (forward, _, _) = self.fly.camera.basis();
            self.fly.camera.position += forward * (v * step);
        }
        // The sync's copies are recorded first, so the field pass and the march read
        // them in the same submission.
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut stream_ms = None;
        if self.stream.is_some() {
            if let Err(e) = self.stream_step(&mut enc) {
                return Err(self.mirror_failed(e));
            }
            stream_ms = self.stream.as_ref().and_then(|s| s.cpu_ms.last().copied());
        } else if let Some(gfx) = self.gfx.as_mut() {
            // The light radius follows the camera on the bounded level too.
            gfx.mirror.set_focus(voxel_of(self.fly.camera.position));
            let t = now();
            match gfx.mirror.sync(&self.world, &mut enc) {
                Ok(s) => {
                    let ms = ms_since(t);
                    budget::record(Budget::Sync, ms);
                    if let Some(p) = self.hud.run.slow.pending.as_mut() {
                        p.sync_from(ms, Some(&s));
                    }
                    self.hud.sync = (s, ms);
                    stream_ms = Some(ms);
                }
                Err(e) => return Err(self.mirror_failed(e)),
            }
        }
        let enc = budget_scope!(Budget::Step, self.step_bake_queue_timed(gpu, enc));
        let placed = self.modes.walkers.placed.len();
        crate::profiler::counters::frame(&self.hud.sync.0, self.queue.stats.as_ref(), placed);
        self.pilot_sample();
        let overlay = Overlay::of(self.args.tester, self.menu.is_open(), self.hud.visible);
        let hud = overlay == Overlay::Stats;
        if self.hud.cadence.due(hud) {
            self.sample_world();
            self.sample_probes(gpu);
        }
        // The steps row reads the last frame's target back before this frame's march
        // overwrites it: a blocking copy, paid only with the HUD and that view both on.
        self.hud.steps = None;
        if hud
            && self.modes.look.view == ViewMode::Steps
            && let Some(gfx) = &self.gfx
        {
            let px = svet_render::debug::read_rgba8(&gpu.device, &gpu.queue, gfx.frame.target());
            let width = gfx.frame.target().width() as usize;
            let h = StepHistogram::from_rgba8(&px, width);
            let key = svet_render::debug::read_rgba16f(
                &gpu.device,
                &gpu.queue,
                svet_render::debug::direct(&gfx.frame),
            );
            self.hud.steps = Some(hud::StepsSample {
                key: key_ray_steps(&key).map(|(_, [mean, p99, _, _])| [mean as f32, p99 as f32]),
                ..hud::StepsSample::from_histogram(&h)
            });
        }
        self.hud.cracks = None;
        if hud
            && self.modes.look.view == ViewMode::Cracks
            && let Some(gfx) = &self.gfx
        {
            self.hud.cracks = Some(crack_shares(gpu, &gfx.frame));
        }
        self.hud.window.cols = (gpu.size[0] / (8 * crate::run::hud_feed::HUD_SCALE)) as usize;
        // The menu draws at its panel's glyph scale; the stats and the banner at the HUD's.
        let scale = match overlay {
            Overlay::Menu => menu::panel_scale(gpu.size[0], gpu.size[1]),
            Overlay::Stats | Overlay::Banner => crate::run::hud_feed::HUD_SCALE,
        };
        if let Some(gfx) = self.gfx.as_mut() {
            gfx.hud.set_scale(scale);
            for (i, rgba) in self.modes.walkers.icons.uploads() {
                gfx.hud.set_tile(i, &rgba);
            }
        }
        match overlay {
            Overlay::Stats => self.update_hud(gpu),
            Overlay::Menu => {
                self.write_menu();
                let backdrop = self.place_menu(gpu.size);
                let belt = self.chooser_belt(gpu.size);
                if let Some(gfx) = self.gfx.as_mut() {
                    let h = &self.hud;
                    let boxes = [backdrop, belt.unwrap_or(backdrop)];
                    let paint = h.paint.with(&boxes);
                    gfx.hud
                        .set_lines_painted(&h.overlay, &h.overlay_colors, paint);
                    gfx.hud.set_samples(&[], 0.0);
                }
            }
            // With the stats HUD off the overlay draws the mode banner alone while it shows.
            Overlay::Banner => {
                self.write_banner();
                // The stats' colours are free with the HUD off: the banner's go there.
                self.banner_colors_from(0);
                let belt = self.belt_rows(gpu.size, true);
                if let Some(gfx) = self.gfx.as_mut() {
                    let (text, colors) = (&self.hud.banner, &self.hud.colors);
                    match belt {
                        Some(b) => {
                            let paint = self.hud.paint.with(std::slice::from_ref(&b));
                            gfx.hud.set_lines_painted(text, colors, paint)
                        }
                        None => gfx.hud.set_lines(text, colors),
                    }
                    gfx.hud.set_samples(&[], 0.0);
                }
            }
        }
        self.set_meter(gpu);
        if let Some(n) = self.args.light.lamp_toggle
            && self.frame > 0
            && self.frame.is_multiple_of(n)
        {
            self.modes.press(hud::ModeKey::Lamp, ms_since(self.start));
        }
        if self.args.light.fade_reading && self.modes.lighting.lamp != fade_lamp(self.frame) {
            self.modes.press(hud::ModeKey::Lamp, ms_since(self.start));
        }
        Ok((enc, stream_ms, hud))
    }

    /// The corner meter's words into its own overlay at its corner, the overlay made on the
    /// first frame with words; nothing before then, so nothing in a headless run.
    fn set_meter(&mut self, gpu: &Gpu) {
        use crate::hud::fps_meter::{METER_SCALE, origin};
        let words = self.hud.meter.words();
        let Some(gfx) = self.gfx.as_mut().filter(|_| !words.is_empty()) else {
            return;
        };
        let m = gfx.meter.get_or_insert_with(|| {
            let f = gpu.surface_format;
            HudOverlay::new(&gpu.device, &gpu.queue, f, METER_SCALE)
        });
        let [x, y] = origin(gpu.size);
        m.set_origin(x, y);
        m.set_lines(words, &[]);
    }

    /// `--beacon-lights N`: builds the beacon scan once the world's table names the three
    /// ore kinds, and steps it at the camera (a new chunk or a dug peak scans again).
    fn step_beacons(&mut self) {
        let n = usize::from(self.args.light.beacon_lights);
        if n == 0 {
            return;
        }
        if self.modes.lights.beacons.is_none() {
            let kinds = crate::setup::ore_kinds(&self.args, self.world.materials());
            let mut b = crate::beacons::Beacons::new(self.args.seed, kinds, n);
            if let Some(b) = b.as_mut() {
                b.intensity = self.args.light.beacon_intensity;
            }
            self.modes.lights.beacons = b;
        }
        let eye = self.fly.camera.position.to_array();
        if let Some(b) = self.modes.lights.beacons.as_mut() {
            scoped!("beacons: step", b.update(&self.world, eye));
        }
    }

    /// The frame's settings ahead of its `params`: an upscaler or sharpening change, the
    /// lighting modes, the exposure's step, the resolution, the look, the store's read count,
    /// the missing light and the ore's emission pulse; then marks the encode's start for the
    /// `slow frame:` block.
    fn configure_frame(&mut self, gpu: &Gpu, dt: f32, hud: bool) {
        // Headless frames step the exposure and the lights by exactly 1/60 s; the window by
        // its measured interval, at most 0.1 s, so a hitch adapts by no more than that.
        let step = if self.args.headless {
            1.0 / 60.0
        } else {
            dt.clamp(0.0, 0.1)
        };
        let (fwd, _, up) = self.fly.camera.basis();
        self.modes.lights.step(
            step,
            self.fly.camera.position.to_array(),
            fwd.to_array(),
            up.to_array(),
        );
        self.poll_viewer(ms_since(self.start));
        self.poll_materials();
        self.poll_shaders();
        self.aim_entities();
        // The walkers walk before their eye lights are read, so a light rides with its head.
        scoped!("walkers: step", self.modes.walkers.step(step));
        scoped!(
            "walkers: move",
            self.modes.walkers.tick_movers(step, &self.world)
        );
        self.step_beacons();
        let mut lights = self.modes.lights.list();
        // The walkers' eye lights take the list's free slots, newest walkers last.
        let free =
            crate::lights::TestLights::cap(self.modes.lighting.lamp).saturating_sub(lights.len());
        lights.extend(self.modes.walkers.eye_lights().into_iter().take(free));
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        gfx.frame.set_lights(&lights);
        crate::profiler::counter(crate::profiler::counters::LIGHTS, lights.len() as f64);
        gfx.apply(|s| s.light_cap = self.args.light_cap);
        let fed = scoped!(
            "entities: feed",
            crate::entities::feed(
                &mut self.modes.walkers,
                &self.world,
                self.fly.camera.position.to_array(),
                &mut gfx.frame,
                &gpu.queue,
            )
        );
        if let Some(words) = fed {
            println!("{words}");
            self.modes.show_lights(words, ms_since(self.start));
        }
        if std::mem::take(&mut self.upscaler_changed) {
            let (kind, scale) = self.args.upscaler_settings(self.modes.upscaler.mode);
            let output = self.args.output_size(gpu.size);
            gfx.apply(|s| crate::run::set_upscaler(s, kind, scale));
            gfx.frame.set_sizes(scale.internal(output), output);
        }
        // The sharpening is FSR 2's: it reaches the frame through FSR 2's settings.
        if std::mem::take(&mut self.sharpen_changed)
            && self.modes.upscaler.mode == hud::UpscalerMode::Fsr2
        {
            let (kind, _) = self.args.upscaler_settings(self.modes.upscaler.mode);
            gfx.apply(|s| crate::run::set_upscaler(s, kind, s.scale));
        }
        gfx.apply(|s| s.lighting = self.modes.lighting);
        gfx.frame.light_mut().set_light_hooks(self.modes.diag.hooks);
        gfx.frame.set_dt(step);
        // The testbed's clock moves by the loop's step (none while held); the engine holds none.
        let period = self.tick_step.period_us();
        self.modes.clock.advance(self.held.clock_s(step, period));
        super::tables::set_sky_and_styles(
            &self.modes,
            self.args.mode.is_outdoor(),
            &mut gfx.frame,
            &mut gfx.tables,
        );
        // The bloom's four `Live` fields are the menu's and a profile cycle's.
        let (m, b) = (&self.modes, self.modes.bloom);
        gfx.apply(|s| {
            (s.lighting_resolution, s.look, s.color) = (m.resolution, m.look, m.color);
            (s.bloom_levels, s.bloom_threshold) = (b.levels, b.threshold);
            (s.bloom_knee, s.bloom_strength) = (b.knee, b.strength);
            s.aerial = m.aerial;
        });
        // The temporal pass counts the store's reads only for a reader of them: the HUD's
        // store row, `--read-missing`, `--dump-black` and `--pre-roll-drain`'s closing line.
        gfx.frame.light_mut().set_count_store(
            hud || self.args.bake.read_missing
                || self.args.outdoor.dump_black
                || self.queue.step.draining(),
        );
        gfx.apply(|s| s.missing_light = self.args.bake.missing_light);
        let scale = if self.modes.pulse {
            ore_pulse(ms_since(self.start))
        } else {
            1.0
        };
        // The probes see the pulse at its average, so it opens no light-change window; the
        // pixels' light keeps its full swing. The ore's dim and beacon rows pulse with it.
        for id in self.pulse_ids {
            gfx.frame.set_emission_scales(id, scale, ORE_PULSE_MEAN);
        }
        // The frame's preparation ends here; the encode starts.
        self.hud.run.slow.mark(Mark::Encode);
    }

    /// `--frames`' readings at the exit: the walk's foot, the coarse grid, the cracks or steps
    /// view's line, the mirror's belt, the lamp toggle's windows and the stats HUD's rows; then
    /// `--still` and `--mode-text`'s files.
    fn print_exit_readings(&mut self, gpu: &Gpu) {
        if let Some(w) = &self.walk {
            println!(
                "walk: foot at {:?} (fixed), {}",
                w.state.foot.0,
                if w.state.grounded {
                    "grounded"
                } else {
                    "airborne"
                }
            );
        }
        if self.coarse.is_some() {
            println!("{}", self.coarse_line());
        }
        if self.modes.look.view == ViewMode::Cracks
            && let Some(gfx) = &self.gfx
        {
            println!("{}", hud::cracks_row(&crack_shares(gpu, &gfx.frame)));
        }
        if self.modes.look.view == ViewMode::Steps
            && let Some(gfx) = &self.gfx
        {
            let px = svet_render::debug::read_rgba8(&gpu.device, &gpu.queue, gfx.frame.target());
            let width = gfx.frame.target().width() as usize;
            println!("{}", steps_line(&StepHistogram::from_rgba8(&px, width)));
            let shadow = svet_render::debug::read_rgba16f(
                &gpu.device,
                &gpu.queue,
                svet_render::debug::irradiance(&gfx.frame),
            );
            println!(
                "{}",
                shadow_steps_line(&shadow, gfx.frame.settings().lighting.shadow_walk)
            );
            let key = svet_render::debug::read_rgba16f(
                &gpu.device,
                &gpu.queue,
                svet_render::debug::direct(&gfx.frame),
            );
            let walk = gfx.frame.settings().lighting.shadow_walk;
            println!("{}", key_steps_line(&key, walk));
        }
        if let Some(gfx) = &self.gfx {
            println!("mirror: {}", belt_line(&gfx.mirror));
        }
        if let Some(n) = self.args.light.lamp_toggle {
            println!("{}", window_line(n, &self.window_ms));
        }
        self.sample_world();
        self.sample_probes(gpu);
        let window = (!self.args.headless).then_some(gpu.size);
        self.refresh_hud_stats(self.gfx.as_ref().map(|g| GfxSample::of(g, window)));
        let mut stats = self.hud.stats.clone();
        stats.world.age_frames = 0;
        println!("hud:\n{stats}");
        self.write_still(gpu);
    }

    /// Files this frame's times into the readings' samples (`Enter`), when they are being
    /// taken, and prints their report once they hold `SAMPLES` frames.
    fn push_samples(
        &mut self,
        gpu: &Gpu,
        cpu_ms: f64,
        gpu_ms: Option<f64>,
        pass_ms: Option<&[f64]>,
        hud_ms: Option<f64>,
    ) {
        if let Some(s) = self.file_samples(cpu_ms, gpu_ms, pass_ms, hud_ms) {
            self.report(gpu, s);
        }
    }

    /// Files one frame's times into the readings' samples; once they hold `SAMPLES` frames,
    /// takes them, sets the notice to `frame: cpu X ms, gpu Y ms (median of 30)` (`gpu n/a`
    /// with no GPU times) and gives them for the full line.
    pub(crate) fn file_samples(
        &mut self,
        cpu_ms: f64,
        gpu_ms: Option<f64>,
        pass_ms: Option<&[f64]>,
        hud_ms: Option<f64>,
    ) -> Option<Samples> {
        if let Some(s) = self.samples.as_mut() {
            s.cpu_ms.push(cpu_ms);
            if let Some(ms) = gpu_ms {
                s.gpu_ms.push(ms);
            }
            if let Some(p) = pass_ms {
                s.pass_ms.resize(p.len(), Vec::new());
                for (v, &ms) in s.pass_ms.iter_mut().zip(p) {
                    v.push(ms);
                }
            }
            if let Some(ms) = hud_ms {
                s.hud_ms.push(ms);
            }
            if s.cpu_ms.len() == SAMPLES {
                let s = self.samples.take().unwrap_or_default();
                let cpu = percentile(&mut s.cpu_ms.clone(), 50.0);
                let gpu = if s.gpu_ms.is_empty() {
                    "n/a".to_owned()
                } else {
                    format!("{:.3} ms", percentile(&mut s.gpu_ms.clone(), 50.0))
                };
                let line = format!("frame: cpu {cpu:.3} ms, gpu {gpu} (median of {SAMPLES})");
                self.notice = Some((line, ms_since(self.start)));
                return Some(s);
            }
        }
        None
    }
}

/// Waits for the GPU to finish the first frame, which counts from then: prints when, from the
/// session's `start`, and sets the `recorder`'s load time from its device-ready time.
fn wait_first_frame(gpu: &Gpu, start: Instant, recorder: Option<&mut crate::report::Recorder>) {
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    println!("first frame after {:.0} ms", ms_since(start));
    // The report's load time: device ready to the first world frame.
    if let Some(rec) = recorder {
        rec.load_ms = rec.device_ms.map(|at| ms_since(start) - at);
    }
}

impl Run {
    /// The material file's reload once a second (`crate::materials`): a rewrite goes to the
    /// mirror's rows, and every resident chunk holding a row whose emission moved is re-baked
    /// (its box handed to the frame as an edit's is). The words are printed and shown in the
    /// banner.
    pub(crate) fn poll_materials(&mut self) {
        let now_ms = ms_since(self.start);
        let Some(w) = self.materials.as_mut() else {
            return;
        };
        let Some(r) = w.poll(now_ms / 1000.0, self.world.materials()) else {
            return;
        };
        let mut words = r.words();
        if let (
            crate::materials::Reload::Rewrite {
                table, emission, ..
            },
            Some(gfx),
        ) = (&r, self.gfx.as_mut())
        {
            gfx.mirror.rewrite_materials(table);
            if !emission.is_empty() {
                let chunks = crate::materials::chunks_holding(&self.world, emission);
                for c in &chunks {
                    let min = c.min_voxel().0;
                    gfx.frame.invalidate(min, min.map(|v| v + 63));
                }
                words = format!("{words}, {} chunks re-baking", chunks.len());
            }
        }
        println!("{words}");
        self.modes.show_lights(words, now_ms);
    }
}

/// `input` with only what `--tester` keeps (`path::tester_action`): the movement keys and
/// pad buttons, the look, the left click, `F1`, `T` and `Esc`. Nothing else reaches the run.
pub(crate) fn tester_filter(input: &Input) -> Input {
    keep(input, &all_keys(), |i| match i {
        menu::RouteInput::Key(k) => tester_action(TesterInput::Key(k)).is_some(),
        menu::RouteInput::Pad(b) => tester_action(TesterInput::Pad(b)).is_some(),
        menu::RouteInput::Click(b) => tester_action(TesterInput::Click(b)).is_some(),
        menu::RouteInput::MouseLook | menu::RouteInput::Stick => {
            tester_action(TesterInput::MouseLook).is_some()
        }
        menu::RouteInput::Wheel | menu::RouteInput::Trigger => false,
    })
}

/// The radii a pressure step to `r_full` sets on a streamer at `r`: under the far field the
/// LOD-only ring stays empty (`r_lod` is `r_full`: level 1 starts there), else `r`'s `r_lod`.
pub(crate) fn pressure_radii(r: svet_world::stream::Residency, r_full: i32) -> (i32, i32) {
    let r_lod = if r.clip.is_some() { r_full } else { r.r_lod };
    (r_full, r_lod)
}
