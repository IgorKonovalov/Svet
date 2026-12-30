//! The run's per-frame update: the frame, the stream step, the audio step and the draw.

use crate::app::{mark, ms_since};
use crate::audio::{MIC_VOICE, room_line, room_sent_line};
use crate::autopilot::Leg;
use crate::edits::voxel_of;
use crate::hud::menu::{self, Passed, all_keys};
use crate::hud::{self};
use crate::now;
use crate::path::{TesterAction, TesterInput, tester_action};
use crate::profiler::budget::{self, Budget, budget_scope};
use crate::profiler::scoped;
use crate::run::Run;
pub(crate) use crate::run::frame_prepare::tester_filter;
use crate::run::frame_prepare::wait_first_frame;
use crate::run::hud_feed::{SAMPLES, Samples, poll_frame_readbacks, print_moving_exposure};
use crate::run::hud_lines::bins_line;
use crate::run::loading::fade_loading;
#[cfg(feature = "flight-trace")]
use crate::run::slow_frames::Mark;
use std::time::Instant;
use svet_app::{Flow, Gpu, Input, KeyCode, MouseButton, PadButton};
use svet_audio::Command;
use svet_render::{PassTimer, wgpu};
use svet_runtime::streaming::{WorldStep, step_world};

impl Run {
    /// One frame of streaming: update, poll, apply events, sync and pressure step into the
    /// frame's `enc`, timed together.
    pub(crate) fn stream_step(&mut self, enc: &mut wgpu::CommandEncoder) -> Result<(), String> {
        let waits = self.far_waits();
        let reach = (self.args.top_span(), self.live_switch()[5]);
        let (Some(stream), Some(gfx)) = (self.stream.as_mut(), self.gfx.as_mut()) else {
            return Ok(());
        };
        let cam = voxel_of(self.fly.camera.position);
        let margin = super::far::VIEW_MARGIN_DEG;
        let view = super::far::swept_view(&self.fly.camera, &gfx.frame, margin, reach);
        let stepped = step_world(
            WorldStep {
                world: &self.world,
                streamer: &mut stream.streamer,
                residency: &mut stream.residency,
                mirror: &mut gfx.mirror,
                frame: Some(&mut gfx.frame),
                rule: Some(&mut stream.rule),
                deferrals: Some(&mut stream.deferrals),
            },
            cam,
            Some(view),
            enc,
        );
        let [update_ms, poll_ms, apply_ms, sync_ms] = stepped.stages_ms;
        budget::record(Budget::Sync, sync_ms);
        stream.stages_ms = stepped.stages_ms;
        let stages = &mut self.hud.run.cpu_stages;
        stages.update_ms = update_ms as f32;
        stages.poll_ms = poll_ms as f32;
        stages.events_ms = apply_ms as f32;
        stages.sync_ms = sync_ms as f32;
        #[cfg(feature = "flight-trace")]
        if let Some(p) = self.hud.run.slow.pending.as_mut() {
            [p.update, p.poll, p.events] = [update_ms, poll_ms, apply_ms];
            p.update_counts = stream.streamer.last_update();
            p.chunks = stepped.events.loaded.len() as u32;
            p.evicted = stepped.events.evicted.len() as u32;
            p.demoted = stepped.events.demoted.len() as u32;
            p.sync_from(sync_ms, stepped.sync.as_ref().ok());
        }
        crate::profiler::counters::stream(
            stepped.events.loaded.len(),
            stepped.events.evicted.len(),
        );
        self.hud.run.poll_ms.push(poll_ms);
        stream.tick_ms.push(ms_since(self.start));
        stream.cpu_ms.push(stepped.total_ms);
        for e in &stepped.events.errors {
            eprintln!("stream: {e:?}");
        }
        // A sync writes the nearest chunks that fit and defers the rest, which stay queued; an
        // empty sync (nothing fit) is an error that wrote nothing. The pressure rule below
        // lowers the radius until they fit.
        let tick = stream.streamer.ticks();
        let synced = stepped.sync;
        stream.last_sync = synced.ok();
        if let Some(s) = &stream.last_sync {
            stream.tally.note_sync(s);
            stream.sync_line.push(s);
            self.hud.run.sync.push(s);
            if let (Some(rec), Some(p), false) = (
                self.recorder.as_mut(),
                self.player.as_ref(),
                waits || self.queue.settling,
            ) {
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
        let (deferred, error) = match synced {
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
                (s.deferred_chunks, None)
            }
            Err(e) => (gfx.mirror.pending_chunks() as u64, Some(e)),
        };
        let m = &gfx.mirror;
        let (slots, records) = (stepped.terms.pool, stepped.terms.record);
        if stepped.first_deferral {
            let what = error.map_or_else(|| "deferred chunks".to_owned(), |e| e.to_string());
            eprintln!(
                "mirror: {deferred} chunks wait for space ({what}) at tick {tick} (pressure {:.4}, units {slots:.4}, records {records:.4}; {} spare slots, {} spare units, {} free pages, {} pages issued, r_full {})",
                stepped.pressure,
                m.spare_slots(),
                m.spare_units(),
                m.free_pages().len(),
                m.pages_issued(),
                stepped.prev_r_full.unwrap_or_else(|| stream.rule.r_full())
            );
        }
        if let Some(n) = stepped.ended_streak {
            println!("mirror: deferral streak of {n} syncs ended at tick {tick}");
        }
        if let Some(change) = stepped.radius_change {
            gfx.apply(|s| s.lod.r_full = change.r_full);
            stream.radius_changes += 1;
            println!(
                "radius: r_full {} -> {} at mirror pressure {:.3} after {:.0} ms (tick {tick})",
                change.prev_r_full,
                change.r_full,
                stepped.pressure,
                ms_since(self.start)
            );
        }
        stream.track(&stepped.events, &gfx.mirror);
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
        }
        self.sync_paged_props(&stepped.events);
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
        self.last_size = gpu.size;
        let t0 = now();
        self.hud.run.cpu_stages = svet_runtime::profiler::CpuStages::default();
        #[cfg(feature = "flight-trace")]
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
            if !self.args.headless && !self.embedded {
                let h = &mut self.hud;
                h.meter
                    .tick(f64::from(dt) * 1e3, h.run.wall_ms.newest_first());
            }
            let active_ms = self.hud.cpu_ms.max(self.hud.march_ms.unwrap_or(0.0));
            self.freeze_if_over_active(dt * 1e3, active_ms);
        }
        if self.frame == 0 {
            for _ in 0..self.args.bench {
                self.bench();
            }
        }
        if self.args.dig_at.contains(&self.frame) {
            self.dig();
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
            if let Some(take) = self.take.as_mut() {
                take.began.get_or_insert_with(now);
            }
            if self.args.still.take.is_some() && self.frame > 0 {
                self.settle_take_frame(gpu, self.frame);
                if self.failure.is_some() {
                    return Flow::Exit;
                }
            }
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
        let cam_still = self.prev_camera == Some(self.fly.camera);
        self.prev_camera = Some(self.fly.camera);
        if cam_still {
            self.still_frames = self.still_frames.saturating_add(1);
        } else {
            self.still_frames = 0;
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
            self.write_take_frame(gpu, drawn);
        }
        #[cfg(feature = "flight-trace")]
        self.hud.run.slow.mark(Mark::End);
        flow
    }

    /// Whether the shell should unlock and show the OS cursor (`Cursor::Free`) for pointer
    /// interaction with the Unified Asset Palette or Settings Drawer (ADR-0140).
    pub(crate) fn wants_free_cursor(&self) -> bool {
        !self.embedded && !self.args.tester && self.menu.is_open()
    }

    /// The frame's input step, before anything else reads the input: under `--tester` the
    /// tester's filter (`F1` its help panel), else the menu's step (`menu::step`, its
    /// activations run here); then `Esc` ends placement mode, else asks before it ends a run
    /// with no path player (a second `Esc` within `QUIT_ASK_MS`; under `--tester` the first),
    /// and `F2` (or the pad's
    /// `Select`) shows or hides the stats overlay. Gives what passes on to the rest of the
    /// frame, and `Flow::Exit` when `Esc` ended the run.
    pub(crate) fn key_step<'a>(&mut self, input: &'a Input) -> (Passed<'a>, Option<Flow>) {
        if self.embedded {
            // Embedded in `svet-editor` (ADR-0124): suppress the in-engine `Tab` menu, `F2`
            // bitmap stats overlay, and `Esc` quit prompt; keep `Esc` ending placement mode.
            self.menu.close();
            self.sync_ghost();
            if input.pressed(KeyCode::Escape)
                && (self.modes.walkers.belt.on
                    || self.modes.light_place.is_some()
                    || self.modes.lights.media.placing.is_some())
            {
                self.end_placement("placement off");
            }
            return (Passed::All(input), None);
        }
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
            let routed =
                menu::step_at_sized(&mut self.menu, input, &self.modes, &v, now, self.last_size);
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
                || self.modes.light_place.is_some()
                || self.modes.lights.media.placing.is_some()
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
        if esc
            && (self.modes.walkers.belt.on
                || self.modes.light_place.is_some()
                || self.modes.lights.media.placing.is_some())
        {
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

    /// Whether the persistent free-fly creative belt renders (strictly interactive non-headless,
    /// non-tester, non-embedded, non-`--take` sessions with `show_belt` enabled).
    pub(crate) fn show_free_fly_belt(&self) -> bool {
        self.modes.show_belt
            && !self.args.headless
            && !self.args.tester
            && !self.embedded
            && self.args.still.take.is_none()
    }

    /// Appends the nine-slot pixel-card belt to the overlay's rows for a `size` window at the
    /// HUD's glyph scale (`entities::belt::append_belt`): to the banner's rows when `banner`,
    /// else the stats'. Shown in interactive free-fly when `modes.show_belt` is on (`!headless
    /// && !tester && !embedded && !take`, Slate in `SCULPT`, Amber/Red when armed); hidden under
    /// `--headless`, `--tester`, `--take`, `embedded`, or when `show_belt` is off.
    pub(crate) fn belt_rows(
        &mut self,
        size: [u32; 2],
        banner: bool,
    ) -> Option<svet_render::hud::HudBox> {
        let armed = self.modes.show_belt
            && !self.args.tester
            && !self.embedded
            && (self.modes.walkers.belt.on
                || self.modes.light_place.is_some()
                || self.modes.lights.media.placing.is_some());
        if !self.show_free_fly_belt() && !armed {
            return None;
        }
        self.fill_belt();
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

    /// With the Asset Palette open, the belt appended under the palette (`Run::place_menu`'s
    /// rows in the HUD's `overlay` buffers) in Cyan `PaletteAssign` mode for a `size` window at
    /// the menu's glyph scale. Gives the belt's box; `None` on any other page or closed.
    pub(crate) fn chooser_belt(&mut self, size: [u32; 2]) -> Option<svet_render::hud::HudBox> {
        use crate::hud::menu::PageId;
        if self.args.tester || self.menu.page() != Some(PageId::Palette) {
            return None;
        }
        self.fill_belt();
        let panel = crate::hud::menu::Panel::of(size[0], size[1]);
        let hover = self.menu.palette.hover_slot;
        let h = &mut self.hud;
        let b = crate::entities::belt::append_belt_mode(
            &mut h.overlay,
            &mut h.overlay_colors,
            (panel.cols, panel.rows),
            &self.modes,
            crate::entities::belt::BeltVisualMode::PaletteAssign,
            hover,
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
                let step = if self.args.headless {
                    1.0 / 60.0
                } else {
                    dt.clamp(1.0 / 240.0, 0.1)
                };
                w.drain_wave_impulses(&mut self.modes.walkers.bodies.wave_impulses, step);
            }
            None => {
                let prev_scale = self.fly.speed_scale();
                self.fly
                    .update_with_qe(input, dt, !self.modes.walkers.belt.on);
                let new_scale = self.fly.speed_scale();
                if (new_scale - prev_scale).abs() > 1e-4 {
                    let base_mps = self.fly.speed_mps(false);
                    let boost_mps = self.fly.speed_mps(true);
                    let turbo_mps = self.fly.turbo_speed_mps();
                    if base_mps < 10.0 {
                        self.say(format!(
                            "fly speed {new_scale:.1}x ({base_mps:.1} m/s, {boost_mps:.0} Shift, {turbo_mps:.0} Shift+Ctrl)"
                        ));
                    } else {
                        self.say(format!(
                            "fly speed {new_scale:.1}x ({base_mps:.0} m/s, {boost_mps:.0} Shift, {turbo_mps:.0} Shift+Ctrl)"
                        ));
                    }
                }
            }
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
        // Feed live procedural storm audio and delayed thunder (`ADR-0134`, Plan 0182 Phase 3).
        let cam_vox = self.fly.camera.position.to_array();
        let (_, right, _) = self.fly.camera.basis();
        let right_len = right.x.hypot(right.y).max(1e-4);
        let right_xy = [right.x / right_len, right.y / right_len];
        let shelter = crate::audio::weather_shelter(&self.world, cam_vox);
        let wa = crate::audio::weather_audio_target(&self.modes, self.args.mode, shelter, right_xy);
        let _ = audio.output.send(Command::SetWeatherAudio(wa));
        let vs = audio.voxel_size;
        let cam_m = [cam_vox[0] * vs, cam_vox[1] * vs, cam_vox[2] * vs];
        for strike in self.modes.weather_modes.drain_pending_thunder() {
            let th = crate::audio::thunder_from_world(
                cam_m,
                right_xy,
                strike.pos_m,
                strike.strength,
                strike.seed,
            );
            let _ = audio.output.send(Command::TriggerThunder(th));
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
        self.seed_frame_zero_exposure(gpu);
        let t_encode = self.mark_prepare_end(t0);
        let far_waits = self.far_waits();
        let capturing = self.hud.profiler_capturing;
        let timer_mode = self.timer_mode(flying, hud, capturing);
        let prof_frame_idx = crate::profiler::current_frame_index(self.frame);
        let Some(gfx) = self.gfx.as_mut() else {
            return Flow::Exit;
        };
        let params = gfx.frame.params(&gfx.mirror, &self.fly.camera, &self.light);
        let timer = match (gfx.timer.as_ref(), timer_mode) {
            (Some(t), Some(whole)) => {
                t.set_whole_frame(whole);
                Some(t)
            }
            _ => None,
        };
        let hud_timer = gfx.hud_timer.as_ref().filter(|_| hud);
        gfx.frame.encode(&mut enc, &gfx.mirror, &params, timer);
        if let Some(t) = timer {
            t.resolve(&mut enc);
        }
        if gfx.frame.light().counts_store() {
            gfx.frame.light().copy_store_stats(&mut enc);
        }
        gfx.frame.advance();
        let (p, tgt) = (&gfx.presenter, gfx.frame.target());
        scoped!("present encode", p.encode(&mut enc, tgt, surface));
        if capturing {
            let tap = gfx.thumb_tap.get_or_insert_with(|| {
                svet_render::debug::ThumbnailTap::new(&gpu.device, &gpu.queue)
            });
            scoped!("thumb encode", tap.encode(&mut enc, tgt, prof_frame_idx));
        }
        // The overlay draws on every frame outside embedded editor mode (ADR-0124): the stats
        // HUD, or with it off the banner, whose live queue row always shows.
        if !self.embedded {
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
        let t_submit_end = submit_frame_encoder(&mut self.hud.run, gpu, enc, t_encode);
        fade_loading(&mut self.loading, gpu, surface);
        if self.args.headless {
            mark(format_args!("frame {}: submitted", self.frame));
        }
        let cpu_ms = ms_since(t0);
        if self.frame == 0 {
            wait_first_frame(gpu, self.start, self.recorder.as_mut());
        }
        if capturing && let Some(tap) = gfx.thumb_tap.as_mut() {
            tap.request_maps();
        }
        // Coalesce exposure, frame timer and HUD timer readbacks into one `device.poll`.
        let (exposure, pass_ms, was_whole, hud_ms) = scoped!(
            "frame readbacks",
            poll_frame_readbacks(
                &gfx.frame,
                timer,
                hud_timer,
                false,
                self.queue.stats.as_ref()
            )
        );
        if capturing && let Some(tap) = gfx.thumb_tap.as_mut() {
            let ring = &mut self.hud.thumb_ring;
            scoped!(
                "thumb drain",
                tap.collect_mapped(|idx, rgba| ring.push(idx, rgba))
            );
        }
        self.hud.exposure = exposure;
        self.modes.set_readout(self.hud.exposure);
        print_moving_exposure(
            &mut self.exposure_print,
            &self.modes,
            self.hud.exposure,
            ms_since(self.start),
        );
        let per_pass_ms = pass_ms.as_deref().filter(|_| !was_whole);
        budget::passes(per_pass_ms);
        let gpu_ms = pass_ms.as_ref().map(|p| p.iter().sum::<f64>());
        self.hud.run.push(cpu_ms, stream_ms, gpu_ms);
        self.queue.push_frame(self.frame, dt, cpu_ms);
        // A benchmark's frames count from its flight: none while it waits for the far field.
        if self.frame > 0
            && !far_waits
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
            if was_whole {
                self.hud.pass_ms = None;
            } else {
                self.hud.pass_ms.clone_from(&pass_ms);
            }
        }
        if hud_timer.is_none() {
            self.hud.hud_ms = None;
        } else if let Some(ms) = hud_ms {
            self.hud.hud_ms = Some(ms as f32);
        }
        if flying && let (Some(p), Some(ms)) = (self.pilot.as_mut(), gpu_ms) {
            p.gpu_ms.push(ms);
            if let Some(passes) = per_pass_ms {
                p.pass_ms.resize(passes.len(), Vec::new());
                for (v, &ms) in p.pass_ms.iter_mut().zip(passes) {
                    v.push(ms);
                }
            }
        }
        self.record_profiler_clock_sample(prof_frame_idx, dt, t0, t_submit_end, per_pass_ms);
        self.push_samples(cpu_ms, gpu_ms, per_pass_ms, hud_ms);
        self.frame += 1;
        #[cfg(feature = "flight-trace")]
        let flight_exit = self.flight_frame(dt) == Flow::Exit;
        #[cfg(not(feature = "flight-trace"))]
        let flight_exit = false;
        if self.args.frames.is_some_and(|n| self.frame >= n) || flight_exit {
            self.print_exit_readings(gpu);
            return Flow::Exit;
        }
        Flow::Continue
    }

    /// Selects the frame pass-timer mode for [`Self::draw`] (`Plan 0218` Phase 3):
    /// - `Some(false)`: full per-pass timestamp breakdown (`F2`/`F3` stats HUD open, active
    ///   `samples` window, `--autopilot` flight leg, active profiler capture or `--profiler-dump`,
    ///   or `svet-editor` requesting pass timings).
    /// - `Some(true)`: 2-timestamp whole-frame bracket around coalesced `record_passes_untimed`
    ///   (default standalone windowed `flythrough` glance banner and `--path` runs without HUD).
    /// - `None`: untimed coalesced `record_passes_untimed` (idle `svet-editor` with Timing HUD and
    ///   `Profiler` capture closed, `--tester`, and untimed `--headless` frames).
    pub(crate) fn timer_mode(&self, flying: bool, hud: bool, capturing: bool) -> Option<bool> {
        let need_per_pass = self.samples.is_some()
            || flying
            || hud
            || capturing
            || self.args.profiler_dump().is_some()
            || (self.embedded && self.hud.want_pass_timings);
        if need_per_pass {
            Some(false)
        } else if self.recorder.is_some()
            || (!self.embedded && !self.args.headless && !self.args.tester)
        {
            Some(true)
        } else {
            None
        }
    }

    /// Seeds `AutoExposure` before frame 0 on settled headless starts (`--settled-start` and
    /// `--take`) by encoding one off-record pass with `EX_RESET` and resetting temporal and
    /// upscaler history, so frame 0 renders adapted instead of `ExposureState::initial()`'s 1.0.
    fn seed_frame_zero_exposure(&mut self, gpu: &Gpu) {
        if self.frame != 0 || !self.args.still.settled {
            return;
        }
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        if !matches!(
            gfx.frame.settings().lighting.exposure,
            svet_render::exposure::Exposure::Auto(_)
        ) {
            return;
        }
        gfx.frame.reset_exposure();
        let params = gfx.frame.params(&gfx.mirror, &self.fly.camera, &self.light);
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        gfx.frame.encode(&mut enc, &gfx.mirror, &params, None);
        gpu.queue.submit([enc.finish()]);
        gfx.frame.reset_history();
        gfx.frame.reset_upscaler_history();
        gfx.frame.set_frame_index(0);
    }

    /// Marks the end of pre-encode preparation and records `prepare_ms` unconditionally into
    /// `self.hud.run.cpu_stages` (Plan 0186).
    fn mark_prepare_end(&mut self, t0: Instant) -> Instant {
        let t_encode = now();
        let pre_encode_ms = ((t_encode - t0).as_secs_f64() * 1e3) as f32;
        let stages = &mut self.hud.run.cpu_stages;
        let tracked = stages.stream_sync_ms() + stages.bake_queue_ms;
        stages.prepare_ms = (pre_encode_ms - tracked).max(0.0);
        t_encode
    }

    /// Pushes one lightweight clock/CPU-stage/GPU-pass sample into the pre-allocated 240-frame
    /// ring (`ClockRing`, ADR-0126, Plan 0186) with zero heap allocations, and records
    /// `FramePose` strictly while profiler capture is active (Plan 0193 Phase 2).
    fn record_profiler_clock_sample(
        &mut self,
        prof_frame_idx: u64,
        dt: f32,
        t0: Instant,
        t_submit_end: Instant,
        pass_ms: Option<&[f64]>,
    ) {
        let t_end = now();
        self.hud.run.cpu_stages.after_ms = ((t_end - t_submit_end).as_secs_f64() * 1e3) as f32;
        let main_ms = ((t_end - t0).as_secs_f64() * 1e3) as f32;
        let wall_ms = if self.frame > 0 { dt * 1e3 } else { main_ms };
        let cpu = self.hud.run.cpu_stages.with_waiting(wall_ms, main_ms);
        self.hud.run.cpu_stages = cpu;
        let gpu_ms = pass_ms
            .and_then(|p| <[f64; crate::profiler::gpu::PASSES]>::try_from(p).ok())
            .map(|a| a.map(|v| v as f32));
        let bake_ms = self
            .args
            .bake_thread()
            .then_some(self.queue.line_step_p50 as f32);
        let bake_gpu_ms = self
            .queue
            .stats
            .as_ref()
            .filter(|s| s.read_submits > 0)
            .map(|s| s.ms as f32);
        self.hud.profiler_ring.push(crate::profiler::ClockSample {
            index: prof_frame_idx,
            wall_ms,
            main_ms,
            bake_ms,
            cpu,
            gpu_ms,
            bake_gpu_ms,
        });
        if self.hud.profiler_capturing {
            let pose = self.current_frame_pose();
            self.hud.pose_ring.push(prof_frame_idx, pose);
        }
    }

    /// Whether camera, simulation tick, streamer and bake queue have settled so a host shell
    /// (such as `svet-editor`) may throttle redraws to a 1 Hz glance heartbeat.
    pub(crate) fn is_settled(&self) -> bool {
        const SETTLED_STILL_FRAMES: u32 = 32;
        if self.loading.is_some()
            || self.switch
            || self.retree
            || self.failure.is_some()
            || self.player.is_some()
            || self.pilot.is_some()
            || self.args.glide.is_some()
            || self.modes.pan.is_some()
            || self.still_frames < SETTLED_STILL_FRAMES
            || self.held.has_pending_steps()
        {
            return false;
        }
        if !self.held.paused()
            && (self.modes.clock.running
                || self.modes.pulse
                || self.modes.walkers.walking
                || self.modes.walkers.bodies.awake > 0
                || self.modes.walkers.bodies.rubble_active_frames > 0
                || !self.modes.walkers.placed.is_empty()
                || !self.modes.walkers.stamping.is_empty()
                || self.modes.lights.lights.iter().any(|l| l.flight.is_some())
                || self.structure_placed.is_some()
                || !self.staged_queue.is_empty()
                || self.staged_body_steps
                || !self.direct_seqs.is_empty())
        {
            return false;
        }
        let Some(gfx) = self.gfx.as_ref() else {
            return false;
        };
        if let Some(stream) = self.stream.as_ref() {
            let Some(st) = stream.stats else {
                return false;
            };
            if st.queued > 0 || st.in_flight > 0 || gfx.mirror.pending_chunks() > 0 {
                return false;
            }
            if self.far_placed && stream.streamer.config().residency.clip.is_some() {
                if st.queued_clip > 0 || st.clip_in_flight > 0 {
                    return false;
                }
                if let Some(f) = gfx.mirror.far_stats()
                    && f.pending > 0
                    && f.deferred_syncs < u64::from(svet_runtime::startup::FAR_STALL_SYNCS)
                {
                    return false;
                }
            }
        } else if gfx.mirror.pending_chunks() > 0 {
            return false;
        }
        if self.queue.step.draining() {
            return false;
        }
        if let Some(q) = gfx.frame.light().bake_queue() {
            let Some(st) = self.queue.stats else {
                return false;
            };
            if !bake_queue_idle(&q, &st) {
                return false;
            }
        }
        true
    }
}

/// Finishes and submits the frame's command encoder, recording `encode_ms` and `submit_ms`
/// unconditionally into `run_times.cpu_stages` (Plan 0186).
fn submit_frame_encoder(
    run_times: &mut crate::run::hud_state::RunTimes,
    gpu: &Gpu,
    enc: wgpu::CommandEncoder,
    t_encode: Instant,
) -> Instant {
    #[cfg(feature = "flight-trace")]
    {
        let _ = t_encode;
        scoped!("frame submit", run_times.slow.submit(&gpu.queue, enc));
        if let Some(p) = run_times.slow.pending {
            run_times.cpu_stages.encode_ms = p.encode as f32;
            run_times.cpu_stages.submit_ms = p.submit as f32;
        }
        now()
    }
    #[cfg(not(feature = "flight-trace"))]
    {
        let cmd = enc.finish();
        let t_submit = now();
        run_times.cpu_stages.encode_ms = ((t_submit - t_encode).as_secs_f64() * 1e3) as f32;
        scoped!("frame submit", gpu.queue.submit([cmd]));
        let t_after = now();
        run_times.cpu_stages.submit_ms = ((t_after - t_submit).as_secs_f64() * 1e3) as f32;
        t_after
    }
}

/// Whether the live bake queue has no pending, open, fading, dig, reach, key-rebake or
/// in-view-waiting work. Unlike [`svet_runtime::light::drain_idle`], this allows mid/far-band
/// chunks that hold their band's target coarse record (`st.coarse > 0`) once the candidate pool
/// and job loop are empty (`q.empty()` and `st.depth == 0`).
pub(crate) fn bake_queue_idle(
    q: &svet_render::bake::QueueRead<'_>,
    st: &svet_render::bake::QueueStats,
) -> bool {
    q.empty() && bake_queue_stats_idle(st)
}

/// Pure [`QueueStats`] half of [`bake_queue_idle`], split out for direct unit testing.
fn bake_queue_stats_idle(st: &svet_render::bake::QueueStats) -> bool {
    st.depth == 0
        && st.jobs == 0
        && st.fading == 0
        && st.digs == 0
        && st.reach == 0
        && st.keys == 0
        && st.drain_waiting == 0
}

#[cfg(test)]
mod idle_tests {
    use super::bake_queue_stats_idle;
    use svet_render::bake::QueueStats;

    /// Plan 0164 Phase 4b: settled mid/far-band chunks permanently keep `st.coarse > 0`
    /// (`count < near`) once they reach their band's target tier; `bake_queue_stats_idle`
    /// must treat that as idle while still rejecting any pending, open, fading, dig, reach,
    /// key-rebake or in-view-waiting work.
    #[test]
    fn bake_queue_stats_idle_allows_settled_coarse_and_blocks_active_work() {
        let settled_ruins = QueueStats {
            coarse: 317,
            baked: 317,
            ..QueueStats::default()
        };
        assert!(bake_queue_stats_idle(&settled_ruins));

        let active_cases = [
            (
                "depth",
                QueueStats {
                    depth: 1,
                    ..settled_ruins
                },
            ),
            (
                "jobs",
                QueueStats {
                    jobs: 1,
                    ..settled_ruins
                },
            ),
            (
                "fading",
                QueueStats {
                    fading: 1,
                    ..settled_ruins
                },
            ),
            (
                "digs",
                QueueStats {
                    digs: 1,
                    ..settled_ruins
                },
            ),
            (
                "reach",
                QueueStats {
                    reach: 1,
                    ..settled_ruins
                },
            ),
            (
                "keys",
                QueueStats {
                    keys: 1,
                    ..settled_ruins
                },
            ),
            (
                "drain_waiting",
                QueueStats {
                    drain_waiting: 1,
                    ..settled_ruins
                },
            ),
        ];
        for (name, st) in active_cases {
            assert!(
                !bake_queue_stats_idle(&st),
                "active {name} must prevent idle settle"
            );
        }
    }
}
