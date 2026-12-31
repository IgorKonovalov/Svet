//! Frame preparation, settings application, exit readings, sample collection and material
//! hot-reload for [`Run`].

use crate::app::ms_since;
use crate::edits::voxel_of;
use crate::hud::menu::{self, all_keys, keep};
use crate::hud::{self};
use crate::now;
use crate::path::{TesterInput, tester_action};
use crate::percentile;
use crate::profiler::budget::{self, Budget, budget_scope};
use crate::profiler::scoped;
use crate::run::Run;
use crate::run::hud_feed::{Overlay, SAMPLES, Samples};
use crate::run::hud_lines::{
    belt_line, key_ray_steps, key_steps_line, shadow_steps_line, steps_line,
};
use crate::run::keys::{ORE_PULSE_MEAN, ore_pulse};
#[cfg(feature = "flight-trace")]
use crate::run::slow_frames::Mark;
use crate::setup::GfxSample;
use std::time::Instant;
use svet_app::{Flow, Gpu, Input};
use svet_render::debug::StepHistogram;
use svet_render::{HudOverlay, settings::ViewMode, wgpu};

impl Run {
    /// The frame's work before the encode: the tick, the glide, the mirror's sync (streamed or
    /// bounded) recorded into a new encoder, the live queue's step, the autopilot's sample, the
    /// HUD's samples and rows (or the banner alone), and the lamp's scripted presses. Gives the
    /// encoder, the sync's CPU time and whether the stats HUD shows; a failed sync gives the
    /// `Flow` that `mirror_failed` ends the session with.
    pub(super) fn prepare_frame(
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
        // The sync's copies are recorded first, so the march reads them in the
        // same submission.
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut stream_ms = None;
        if self.stream.is_some() {
            if let Err(e) = self.stream_step(&mut enc) {
                return Err(self.mirror_failed(e));
            }
            stream_ms = self.stream.as_ref().and_then(|s| s.cpu_ms.back().copied());
        } else if let Some(gfx) = self.gfx.as_mut() {
            // The light radius follows the camera on the bounded level too.
            gfx.mirror.set_focus(voxel_of(self.fly.camera.position));
            let t = now();
            match gfx.mirror.sync(&self.world, &mut enc) {
                Ok(s) => {
                    let ms = ms_since(t);
                    budget::record(Budget::Sync, ms);
                    self.hud.run.cpu_stages.sync_ms = ms as f32;
                    #[cfg(feature = "flight-trace")]
                    if let Some(p) = self.hud.run.slow.pending.as_mut() {
                        p.sync_from(ms, Some(&s));
                    }
                    self.hud.sync = (s, ms);
                    stream_ms = Some(ms);
                }
                Err(e) => return Err(self.mirror_failed(e)),
            }
        }
        let t_bake = now();
        #[cfg(feature = "flight-trace")]
        let enc = budget_scope!(Budget::Step, self.step_bake_queue_timed(gpu, enc));
        #[cfg(not(feature = "flight-trace"))]
        let enc = budget_scope!(Budget::Step, self.step_bake_queue(gpu, enc));
        self.hud.run.cpu_stages.bake_queue_ms = ms_since(t_bake) as f32;
        let placed = self.modes.walkers.placed.len();
        crate::profiler::counters::frame(&self.hud.sync.0, self.queue.stats.as_ref(), placed);
        self.pilot_sample();
        let overlay = Overlay::of(self.args.tester, self.menu.is_open(), self.hud.visible);
        let hud = !self.embedded && overlay == Overlay::Stats;
        let hud_due = self.hud.cadence.due(hud);
        if hud_due {
            self.sample_world();
            self.sample_probes(gpu);
        }
        // The steps row reads the last frame's target back before this frame's march
        // overwrites it: a blocking copy, paid only with the HUD and that view both on,
        // and throttled to the HUD stats cadence so `F9` does not stall every frame.
        if !hud || self.modes.look.view != ViewMode::Steps {
            self.hud.steps = None;
        } else if hud_due && let Some(gfx) = &self.gfx {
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
        self.hud.window.cols = (gpu.size[0] / (8 * crate::run::hud_feed::HUD_SCALE)) as usize;
        if !self.embedded {
            // The menu draws at its panel's glyph scale; the stats and the banner at the HUD's.
            let scale = match overlay {
                Overlay::Menu => menu::panel_scale(gpu.size[0], gpu.size[1]),
                Overlay::Stats | Overlay::Banner => crate::run::hud_feed::HUD_SCALE,
            };
            if let Some(gfx) = self.gfx.as_mut() {
                gfx.hud.set_scale(scale);
                gfx.hud
                    .set_drag_sprite(self.menu.drag_sprite(&self.modes, scale));
                for (i, rgba) in self.modes.walkers.icons.uploads() {
                    gfx.hud.set_tile(i, &rgba);
                }
            }
            match overlay {
                Overlay::Stats => self.update_hud(gpu),
                Overlay::Menu => {
                    self.write_menu();
                    let backdrop = self.place_menu(gpu.size);
                    let self_painted =
                        self.chooser_belt(gpu.size).is_some() || self.menu.is_drawer();
                    if let Some(gfx) = self.gfx.as_mut() {
                        let h = &self.hud;
                        let backdrops = if self_painted {
                            &[][..]
                        } else {
                            std::slice::from_ref(&backdrop)
                        };
                        let paint = h.paint.with(backdrops);
                        gfx.hud
                            .set_lines_painted(&h.overlay, &h.overlay_colors, paint);
                        gfx.hud.set_samples(&[], 0.0);
                    }
                }
                // With the stats HUD off the overlay draws the mode banner (and free-fly belt).
                Overlay::Banner => {
                    self.write_banner();
                    // The stats' colours are free with the HUD off: the banner's go there.
                    self.banner_colors_from(0);
                    let belt = self.belt_rows(gpu.size, true);
                    if let Some(gfx) = self.gfx.as_mut() {
                        let (text, colors) = (&self.hud.banner, &self.hud.colors);
                        match belt {
                            Some(_) => {
                                let paint = self.hud.paint.with(&[]);
                                gfx.hud.set_lines_painted(text, colors, paint)
                            }
                            None => gfx.hud.set_lines(text, colors),
                        }
                        gfx.hud.set_samples(&[], 0.0);
                    }
                }
            }
            self.set_meter(gpu);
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
            let kinds = crate::setup::ore_kinds(&self.args, &self.world.materials());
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

    /// Syncs rigid-body visuals, water impulses, and Tier 3 micro-rubble bursts from `net.bodies`
    /// and flushes queued impulses/spawns into `gfx.frame`. Returns `false` when `gfx` is absent.
    fn sync_bodies_and_rubble(&mut self, step: f32) -> bool {
        let mut talus_stamps = Vec::new();
        if let Some(net) = &self.net {
            let mirror_synced = self
                .gfx
                .as_ref()
                .is_some_and(|g| g.mirror.pending_chunks() == 0);
            let mut bw = net
                .bodies
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.modes.walkers.bodies.sync_from(&bw, mirror_synced);
            let vs = self.world.voxel_size();
            for imp in bw.drain_water_impulses() {
                let wave = crate::entities::bodies::water_impulse_to_wave(
                    &imp,
                    vs,
                    crate::fly::TICK_HZ,
                    step,
                );
                self.modes.walkers.bodies.push_wave_impulse(wave);
            }
            let bursts = bw.drain_rubble_bursts();
            if !bursts.is_empty() {
                let mats = self.world.materials();
                for burst in &bursts {
                    let (talus, spawns) = crate::rubble::split_rubble_burst_with_talus(
                        &self.world,
                        burst,
                        &mats,
                        crate::fly::TICK_HZ,
                        crate::rubble::RUBBLE_FRAME_CAP,
                        crate::rubble::TalusBudget {
                            frac: crate::rubble::BURST_TALUS_FRAC,
                            max_voxels: crate::rubble::BURST_TALUS_MAX_VOXELS,
                        },
                    );
                    if let Some(t) = talus {
                        talus_stamps.push(t);
                    }
                    self.modes.walkers.bodies.push_rubble_spawns(spawns);
                }
            }
        }
        for (origin, prefab) in talus_stamps {
            self.submit_talus_stamp(origin, prefab);
        }
        let Some(gfx) = self.gfx.as_mut() else {
            self.modes.walkers.bodies.wave_impulses.clear();
            self.modes.walkers.bodies.rubble_spawns.clear();
            return false;
        };
        if !self.modes.walkers.bodies.wave_impulses.is_empty() {
            gfx.frame
                .push_wave_impulses(&self.modes.walkers.bodies.wave_impulses);
            self.modes.walkers.bodies.wave_impulses.clear();
        }
        let rubble_batch = self.modes.walkers.bodies.take_rubble_spawns();
        if !rubble_batch.is_empty() {
            gfx.frame.push_rubble(&rubble_batch);
        } else if !self.held.paused() {
            self.modes.walkers.bodies.step_rubble_active();
        }
        true
    }

    /// Samples user/editor-placed media volumes (`modes.lights.media`) followed by the active
    /// scene's thermal emitters (castle braziers/torches or cave thermal vent), prioritized by
    /// distance to the camera (`svet_runtime::media`, Plan 0181 Phases 2 & 3).
    fn sample_scene_thermal(&self, max_lights: usize) -> svet_runtime::media::SampledMedia {
        let vs = self.modes.voxel_size;
        let t_s = self.modes.clock.elapsed_s as f32;
        let (mut volumes, mut lights) = self.modes.lights.media.sample_all(t_s, vs);
        let castle = self
            .args
            .castle
            .then(|| crate::setup::castle_site(&self.args));
        let emitters = crate::lights::scene_thermal_emitters(self.args.mode, castle.as_ref(), vs);
        if !emitters.is_empty() {
            let cam_m = self.fly.camera.position.to_array().map(|c| c * vs);
            let rem_vol = svet_render::MAX_MEDIA_VOLUMES.saturating_sub(volumes.len());
            let rem_lights = max_lights.saturating_sub(lights.len());
            let sampled = svet_runtime::media::sample_prioritized(
                &emitters, t_s, cam_m, vs, rem_vol, rem_lights,
            );
            volumes.extend(sampled.volumes);
            lights.extend(sampled.lights);
        }
        volumes.truncate(svet_render::MAX_MEDIA_VOLUMES);
        lights.truncate(max_lights);
        svet_runtime::media::SampledMedia { volumes, lights }
    }

    /// Collects the frame's analytic point/spot lights: scene lights, Notre-Dame's fixed-slot
    /// chandelier clusters, coupled thermal emitter lights, any preview emitter light, and
    /// entity eye lights in free slots.
    fn frame_lights(&self, thermal_lights: &[svet_render::Light]) -> Vec<svet_render::Light> {
        let cap = crate::lights::TestLights::cap(self.modes.lighting.lamp);
        let mut lights = self.modes.lights.list();
        if self.args.mode == crate::cli::RunMode::NotreDame {
            let free = cap.saturating_sub(lights.len());
            let sun_z = if self.modes.sky {
                self.modes
                    .clock
                    .sky(crate::outdoor::BASE_Z as f32)
                    .sun
                    .direction[2]
            } else {
                -1.0
            };
            lights.extend(
                crate::notre_dame::interior_lights(sun_z)
                    .into_iter()
                    .take(free),
            );
        }
        let free = cap.saturating_sub(lights.len());
        lights.extend(thermal_lights.iter().copied().take(free));
        if let Some(preview_light) = self.light_preview_point()
            && lights.len() < cap
        {
            lights.push(preview_light);
        }
        // The walkers' eye lights take the list's free slots, newest walkers last.
        let free = cap.saturating_sub(lights.len());
        lights.extend(self.modes.walkers.eye_lights().into_iter().take(free));
        lights
    }

    /// The frame's settings ahead of its `params`: an upscaler or sharpening change, the
    /// lighting modes, the exposure's step, the look, the store's read count,
    /// the missing light and the ore's emission pulse; then marks the encode's start for the
    /// `slow frame:` block.
    pub(super) fn configure_frame(&mut self, gpu: &Gpu, dt: f32, hud: bool) {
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
        let light_cap = crate::lights::TestLights::cap(self.modes.lighting.lamp);
        let thermal = self.sample_scene_thermal(light_cap);
        let lights = self.frame_lights(&thermal.lights);
        if !self.sync_bodies_and_rubble(step) {
            return;
        }
        // Streamed `GpuWorld::sync` slices the change feed (`pull_changes`), so while
        // `unread_changes > 0` a stamped chunk may not have entered `mirror` pending yet.
        let unread = self.hud.sync.0.unread_changes > 0;
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        self.modes
            .walkers
            .retire_synced_stamps(|c| unread || gfx.mirror.is_pending(c));
        gfx.frame.set_lights(&lights);
        crate::profiler::counter(crate::profiler::counters::LIGHTS, lights.len() as f64);
        gfx.apply(|s| s.light_cap = self.args.light_cap);
        self.modes.walkers.ghost_color = Some(svet_render::entities::MARK_COLORS[0]);
        let fed = scoped!(
            "entities: feed",
            crate::entities::feed(
                &mut self.modes.walkers,
                &self.world,
                self.fly.camera.position.to_array(),
                &mut gfx.frame,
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
        gfx.frame.set_dt(step);
        // The testbed's clock moves by the loop's step (none while held); the engine holds none.
        let period = self.tick_step.period_us();
        let clock_dt = self.held.clock_s(step, period);
        let cam_vox = self.fly.camera.position.to_array();
        self.modes.clock.advance(clock_dt);
        self.modes.cloud_modes.advance(clock_dt);
        self.modes
            .weather_modes
            .step_at(clock_dt, cam_vox, self.modes.voxel_size);
        let castle_stone = self
            .args
            .castle
            .then(|| crate::castle::stone_row(&self.world.materials()))
            .flatten();
        super::tables::set_sky_and_styles(
            &self.modes,
            self.args.mode,
            castle_stone,
            self.args.profile,
            cam_vox,
            &mut gfx.frame,
            &mut gfx.tables,
        );
        super::tables::set_media(
            &self.modes,
            self.args.mode,
            cam_vox,
            &thermal.volumes,
            &mut gfx.frame,
        );
        self.apply_live_frame_settings(hud);
        // The frame's preparation ends here; the encode starts.
        #[cfg(feature = "flight-trace")]
        self.hud.run.slow.mark(Mark::Encode);
    }

    fn apply_live_frame_settings(&mut self, hud: bool) {
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        if self.args.mode == crate::cli::RunMode::NotreDame {
            let sun_z = if self.modes.sky {
                self.modes
                    .clock
                    .sky(crate::outdoor::BASE_Z as f32)
                    .sun
                    .direction[2]
            } else {
                -1.0
            };
            if self.modes.sky {
                gfx.frame
                    .set_night_tint(crate::notre_dame::night_tint(sun_z));
            }
            crate::notre_dame::apply_architectural_emission_scales(
                &mut gfx.frame,
                &self.world.materials(),
                sun_z,
            );
        }
        // The bloom's four `Live` fields are the menu's and a profile cycle's.
        let (m, b) = (&self.modes, self.modes.bloom);
        let streamed = self.stream.is_some();
        let lod_r_full = self.args.lod_r_full();
        let probe_spacing = self.args.light.probe_spacing;
        gfx.apply(|s| {
            (s.look, s.color) = (m.look, m.color);
            if streamed {
                s.lod.r_full = lod_r_full;
            }
            s.probe_spacing = probe_spacing;
            (s.bloom_levels, s.bloom_threshold) = (b.levels, b.threshold);
            (s.bloom_knee, s.bloom_strength) = (b.knee, b.strength);
            s.aerial = m.aerial;
            s.water_reflection = m.water_reflection;
            s.water_foam = m.water_foam;
            s.water_caustics = m.water_caustics;
            s.volumetrics = m.volumetrics;
            s.clouds = m.clouds;
            s.weather = m.weather;
            s.grass = m.grass;
            s.foliage_detail = m.foliage_detail;
            s.wind = m.wind;
        });
        // The temporal pass counts the store's reads only for a reader of them: the HUD's
        // store row and `--pre-roll-drain`'s closing line.
        gfx.frame
            .light_mut()
            .set_count_store(hud || self.queue.step.draining());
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
    }

    /// `--frames`' readings at the exit: the walk's foot, the coarse grid, the steps
    /// view's line, the mirror's belt, the lamp toggle's windows and the stats HUD's rows; then
    /// `--still` and `--mode-text`'s files.
    pub(super) fn print_exit_readings(&mut self, gpu: &Gpu) {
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
            println!("{}", shadow_steps_line(&shadow));
            let key = svet_render::debug::read_rgba16f(
                &gpu.device,
                &gpu.queue,
                svet_render::debug::direct(&gfx.frame),
            );
            println!("{}", key_steps_line(&key));
        }
        if let Some(gfx) = &self.gfx {
            println!("mirror: {}", belt_line(&gfx.mirror));
            if let Some(tap) = &gfx.thumb_tap {
                let gpu_ms = tap
                    .last_gpu_ms()
                    .map_or_else(|| "n/a".to_owned(), |v| format!("{v:.4} ms"));
                println!(
                    "profiler thumb: blits {}, mapped {}, dropped {}, blocking {}, gpu:thumb {gpu_ms}, ring {} frames ({} B)",
                    tap.blits_recorded(),
                    tap.mapped_frames(),
                    tap.dropped_frames(),
                    tap.blocking_reads(),
                    self.hud.thumb_ring.len(),
                    self.hud.thumb_ring.pixel_bytes()
                );
            }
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
    pub(super) fn push_samples(
        &mut self,
        cpu_ms: f64,
        gpu_ms: Option<f64>,
        pass_ms: Option<&[f64]>,
        hud_ms: Option<f64>,
    ) {
        if let Some(s) = self.file_samples(cpu_ms, gpu_ms, pass_ms, hud_ms) {
            self.report(s);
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

    /// The material file's reload once a second (`crate::materials`): a rewrite goes to the
    /// mirror's rows, and every resident chunk holding a row whose emission moved is re-baked
    /// (its box handed to the frame as an edit's is). The words are printed and shown in the
    /// banner.
    pub(crate) fn poll_materials(&mut self) {
        let now_ms = ms_since(self.start);
        let Some(w) = self.materials.as_mut() else {
            return;
        };
        let Some(r) = w.poll(now_ms / 1000.0, &self.world.materials()) else {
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

/// Waits for the GPU to finish the first frame, which counts from then: prints when, from the
/// session's `start`, and sets the `recorder`'s load time from its device-ready time.
pub(super) fn wait_first_frame(
    gpu: &Gpu,
    start: Instant,
    recorder: Option<&mut crate::report::Recorder>,
) {
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    println!("first frame after {:.0} ms", ms_since(start));
    // The report's load time: device ready to the first world frame.
    if let Some(rec) = recorder {
        rec.load_ms = rec.device_ms.map(|at| ms_since(start) - at);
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
