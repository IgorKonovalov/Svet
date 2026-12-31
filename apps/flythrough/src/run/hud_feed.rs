//! What the run feeds the stats HUD and the banner: the samples, the rows and the lines.

pub(crate) use super::hud_notes::*;
pub(crate) use super::hud_state::*;
use crate::app::ms_since;
use crate::audio::room_line;
use crate::edits::voxel_of;
use crate::hud::{self, WorldSample};
use crate::now;
use crate::run::Run;
use crate::run::hud_lines::look_line;
use crate::setup::GfxSample;
use crate::{LookPreset, percentile};
use std::fmt::Write as _;
use svet_app::Gpu;
use svet_render::{FRAME_PASSES, hud::HudBox};

impl Run {
    /// The far field's HUD row while it streams: the streamer's clip chunks per level against
    /// a level's ball, the clip chunks in view the mirror does not hold yet (each level drawn:
    /// its ball under the fill order's view, `svet_runtime::startup::far_ground`) once the
    /// far field is placed, the mirror's far bytes live and the overlay.
    fn far_sample(&self) -> Option<hud::FarSample> {
        let stream = self.stream.as_ref()?;
        let clip = stream.streamer.config().residency.clip?;
        let st = stream.stats.unwrap_or_else(|| stream.streamer.stats());
        let far = self.gfx.as_ref().and_then(|g| g.mirror.far_stats());
        let live = far.as_ref().map_or(0, far_live_bytes);
        let waiting = self.gfx.as_ref().filter(|_| self.far_placed).map(|g| {
            let camera = &self.fly.camera;
            let view =
                super::far::stream_view(camera, g.frame.output_size(), super::far::VIEW_MARGIN_DEG);
            let focus = crate::edits::voxel_of(camera.position);
            (1..=self.live_levels().min(clip.levels))
                .flat_map(|k| {
                    svet_runtime::startup::far_ground(k, clip.radius_for(k), focus, &view)
                })
                .filter(|&at| !g.mirror.clip_mirrored(at))
                .count() as u32
        });
        Some(hud::FarSample {
            levels: clip.levels,
            resident: st.resident_clip.map(|n| n as u32),
            ball: std::array::from_fn(|i| {
                svet_world::stream::chunks_in_ball(clip.radius_for((i + 1) as u8)) as u32
            }),
            waiting,
            live_bytes: live,
            overlay: (st.overlay_entries as u32, st.overlay_bytes),
        })
    }

    /// Samples the world's counts for the HUD: `World::stats`, and `Streamer::stats` for the
    /// LOD-only chunks while streaming, timed together; then the process's RSS.
    pub(crate) fn sample_world(&mut self) {
        let t = now();
        let s = self.world.stats();
        let lod = self
            .stream
            .as_ref()
            .map(|st| st.stats.unwrap_or_else(|| st.streamer.stats()).resident_lod as u32);
        // The world keeps no brick-array pool: no spare arrays to count.
        self.hud.world = WorldSample::from_stats(&s, lod, 0, ms_since(t) as f32);
        self.hud.world.far = self.far_sample();
        self.hud.rss_bytes = hud::rss_bytes(self.hud.page_bytes);
    }

    /// Takes the store's counters as last read back (a frame or two old, without waiting) and,
    /// with the lamp's bounce on, counts the probe volume's live probes for the HUD: a blocking
    /// read, paid at the world sample's cadence.
    pub(crate) fn sample_probes(&mut self, gpu: &Gpu) {
        if let Some((stats, _)) = self
            .gfx
            .as_ref()
            .and_then(|g| g.frame.light().try_store_stats())
        {
            self.hud.store = Some(stats);
        }
        self.hud.live_probes = self.gfx.as_ref().and_then(|g| {
            g.frame.settings().lighting.lamp_bounce.then(|| {
                let probes = g.frame.probes();
                let states = probes.read_states(&gpu.device, &gpu.queue);
                let origin = probes.origin_for(self.fly.camera.position.to_array());
                probes.live_count(&states, origin)
            })
        });
    }

    /// Refreshes the HUD's values in place for this frame, from the O(1) sources, the GPU
    /// side's values `g` and the last world sample; the last edit is already there.
    pub(crate) fn refresh_hud_stats(&mut self, g: Option<GfxSample>) {
        let (mirror_bytes, pool_live, pool_free) =
            g.map_or((0, 0, 0), |g| (g.mirror_bytes, g.pool_live, g.pool_free));
        let pressure = g.map(|g| hud::Pressure {
            pressure: g.pressure,
            terms: g.terms,
            budget_bytes: g.budget_bytes,
            r_full: self
                .stream
                .as_ref()
                .map(|s| [s.rule.r_full(), s.rule.max()]),
        });
        // The lighting row is rewritten in place, its vector and strings reused.
        match (g, self.hud.pass_ms.as_ref()) {
            (Some(g), Some(passes)) => {
                let row = self.hud.stats.lighting.get_or_insert_with(Default::default);
                row.passes.clear();
                row.passes.extend(
                    FRAME_PASSES
                        .iter()
                        .zip(passes)
                        .map(|(&n, &ms)| (n, ms as f32)),
                );
                row.light_samples = g.light_samples;
                row.live_probes = self
                    .hud
                    .live_probes
                    .filter(|_| self.modes.lighting.lamp_bounce);
                row.store = self.hud.store;
                row.missing_light = self.args.bake.missing_light.name();
                row.store_note.clear();
                write_queue_note(&mut row.store_note, self.queue.stats);
                row.modes.clear();
                self.modes.write_line(&mut row.modes);
                row.sizes = g.sizes;
            }
            _ => self.hud.stats.lighting = None,
        }
        let dt_ms = self
            .hud
            .frames
            .samples()
            .last()
            .map_or(0.0, |s| f64::from(s) * 1e3);
        let s = &mut self.hud.stats;
        if let Some(l) = &s.lighting {
            s.rank.push(&l.passes, dt_ms);
        }
        let pos = self.fly.camera.position;
        let mode = if self.walk.is_some() {
            hud::Mode::Walk
        } else {
            hud::Mode::Fly
        };
        let h = &mut self.hud;
        let (sync, sync_ms) = h.sync;
        let s = &mut h.stats;
        s.fps = h.frames.fps();
        s.frame_ms = h.frames.frame_ms();
        s.cpu_ms = h.cpu_ms;
        s.over = Some(crate::profiler::budget::window());
        s.allocs = crate::profiler::alloc::last();
        s.pace = Some(self.args.pace.word());
        s.march_ms = h.march_ms;
        s.hud_ms = h.hud_ms;
        s.upload_bytes = sync.bytes;
        s.upload_ms = sync_ms as f32;
        s.upload_chunks = sync.chunks as u32;
        s.mirror_bytes = mirror_bytes;
        s.pool_live = pool_live;
        s.pool_free = pool_free;
        s.pressure = pressure;
        s.world = WorldSample {
            age_frames: h.cadence.age(),
            ..h.world
        };
        s.rss_bytes = h.rss_bytes;
        s.steps = h.steps;
        s.camera = pos.to_array();
        s.cutaway = self.modes.look.cutaway.then_some(self.modes.cutaway.name());
        s.chunk = voxel_of(pos).chunk().0;
        s.mode = mode;
        s.profile.clone_from(&self.modes.profile);
        s.format_us = h.format_us;
        self.modes
            .fill_exposure_row(s.exposure.get_or_insert_with(Default::default));
        s.sky = sky_row(&self.modes, h.pass_ms.as_deref());
        let args = &self.args;
        let words = h
            .queue_words
            .get((args.queue_order(), args.bake.queue_withdraw), || {
                args.queue_words()
            });
        let queue = s.queue.get_or_insert_with(String::new);
        queue.clear();
        hud::write_queue_row(
            queue,
            &self.queue.stats.unwrap_or_default(),
            self.queue.line_rate,
            [
                self.queue.line_step_p50,
                self.queue.line_split_p50[0],
                self.queue.line_split_p50[1],
            ],
        );
        let _ = write!(queue, "; pre-roll {}", args.pre_roll().name());
        queue.push_str(if args.bake_thread() {
            "; bake thread on"
        } else {
            "; bake thread off"
        });
        queue.push_str("; ");
        queue.push_str(words);
        match args.full_first() {
            Some(r) => {
                let _ = write!(queue, "; full first {r}");
            }
            None => queue.push_str("; full first off"),
        }
        write_reach_note(
            queue,
            args.bake.reach,
            self.queue.stats.map_or(0, |st| st.partial),
        );
        let _ = write!(queue, "; slice {}", args.bake.slice);
        s.modes.clear();
        self.modes.write_rows(&mut s.modes);
        let look = &self.modes.look;
        let far = h
            .far_normal_words
            .get((look.normal_mode, look.far_normal), || {
                LookPreset::far_normal_words(look.normal_mode, look.far_normal)
            });
        let aliasing = s.aliasing.get_or_insert_with(String::new);
        aliasing.clear();
        hud::write_aliasing_row(aliasing, &self.modes.upscaler, far, self.modes.pan.as_ref());
    }

    /// The CPU half of [`Run::update_hud`]: refreshes the values (with the GPU side's `g`),
    /// formats the rows and the strip, and puts the banner's rows under them in yellow.
    /// Allocates nothing once the buffers have grown to the rows' size.
    pub(crate) fn fill_hud(&mut self, g: Option<GfxSample>) {
        self.refresh_hud_stats(g);
        self.forget_pose_once_moved();
        self.write_banner();
        let h = &mut self.hud;
        h.format_rows();
        // The banner goes under the page's rows, hiding none of them.
        let from = h.colors.len();
        for line in h.banner.lines() {
            h.text.push_str(line);
            h.text.push('\n');
        }
        self.banner_colors_from(from);
    }

    /// The model viewer's first build and its reload once a second, at `now_ms` by the frame
    /// loop's clock: the words it gives are printed and shown in the banner. An error also
    /// stays on screen until a reload builds ([`crate::viewer::Viewer::error`]).
    pub(crate) fn poll_viewer(&mut self, now_ms: f64) {
        if let Some(words) = self
            .modes
            .walkers
            .poll_viewer(now_ms / 1000.0, &self.world.materials())
        {
            println!("{words}");
            self.modes.show_lights(words, now_ms);
        }
        crate::structures::refresh_icons(&mut self.modes, &self.world.materials());
    }

    /// Drops `--pose`'s banner row once the camera has left the pose.
    pub(crate) fn forget_pose_once_moved(&mut self) {
        if self
            .pose
            .as_ref()
            .is_some_and(|(_, at)| self.fly.camera != *at)
        {
            self.pose = None;
        }
    }

    /// The open menu's rows into the HUD's reused text and colour buffers, the formatting
    /// timed into `format_us`.
    pub(crate) fn write_menu(&mut self) {
        let t = now();
        let v = self.run_view();
        let at_ms = ms_since(self.start);
        let notice = self
            .notice
            .as_ref()
            .filter(|(_, at)| at_ms - at < hud::BANNER_MS)
            .map(|(l, _)| l.as_str());
        self.menu.write_with(
            &self.modes,
            &v,
            notice,
            &mut self.hud.text,
            &mut self.hud.colors,
            &mut self.hud.paint,
        );
        self.hud.format_us = ((now() - t).as_secs_f64() * 1e6) as u32;
    }

    /// The page `write_menu` wrote, placed in a `size` window's panel with the readout
    /// (`fps 59.9  frame 16.7 ms p99 18.2`: the frame window's fps, median and p99) on the
    /// window's top row, into the HUD's reused `overlay` buffers; its formatting is added to
    /// `format_us`; the page's spans and tiles moved with it. Gives the backdrop's box.
    pub(crate) fn place_menu(&mut self, size: [u32; 2]) -> HudBox {
        let t = now();
        let h = &mut self.hud;
        h.readout.clear();
        h.frames.write_readout(&mut h.readout);
        let (panel, backdrop) = if self.menu.is_drawer() {
            let panel = crate::hud::menu::Panel::drawer(size[0], size[1]);
            let backdrop = crate::hud::menu::place_drawer(
                &h.text,
                &h.colors,
                panel,
                &h.readout,
                &mut h.overlay,
                &mut h.overlay_colors,
            );
            (panel, backdrop)
        } else {
            let panel = crate::hud::menu::Panel::of(size[0], size[1]);
            let backdrop = crate::hud::menu::place(
                &h.text,
                &h.colors,
                panel,
                &h.readout,
                &mut h.overlay,
                &mut h.overlay_colors,
            );
            (panel, backdrop)
        };
        for (b, _) in &mut h.paint.fills {
            b.col += panel.col as u32;
            b.row += panel.row as u32;
        }
        for border in &mut h.paint.borders {
            border.box_.col += panel.col as u32;
            border.box_.row += panel.row as u32;
        }
        for (b, _) in &mut h.paint.spans {
            b.col += panel.col as u32;
            b.row += panel.row as u32;
        }
        for tile in &mut h.paint.tiles {
            tile.col += panel.col as u32;
            tile.row += panel.row as u32;
        }
        h.format_us += ((now() - t).as_secs_f64() * 1e6) as u32;
        backdrop
    }

    /// The banner at the frame loop's clock: `--pose`'s row until the camera first moves, the
    /// scene's row while it shows (for `hud::BANNER_MS` after it was last shown), over the
    /// lighting modes' banner and the upscaler's, whichever show.
    ///
    /// Written into the HUD's reused `banner` buffer, row by row; the live queue's row always
    /// shows, so the banner is never empty.
    pub(crate) fn write_banner(&mut self) {
        let mut out = std::mem::take(&mut self.hud.banner);
        let mut words = std::mem::take(&mut self.hud.queue_words);
        let args = &self.args;
        let w = words.get((args.queue_order(), args.bake.queue_withdraw), || {
            args.queue_words()
        });
        out.clear();
        self.compose_overlay(&mut out, w);
        self.hud.queue_words = words;
        self.hud.banner = out;
    }

    /// [`Run::write_banner`]'s rows as a new string.
    #[cfg(test)]
    pub(crate) fn banner(&self) -> Option<String> {
        let mut out = String::new();
        self.compose_banner(&mut out, &self.args.queue_words());
        Some(out)
    }

    /// Appends the banner's rows to `out`, the live queue's order and withdrawal in `words`.
    /// With the stats HUD hidden the model viewer's standing error is its first row, drawn in
    /// red (`hud_lines::banner_color`); with the HUD shown the viewer's own row carries it.
    pub(crate) fn compose_banner(&self, out: &mut String, words: &str) {
        let now = ms_since(self.start);
        if let Some(w) = &self.shaders {
            for row in w.band() {
                hud::start_row(out);
                out.push_str(&row);
            }
            if let Some(row) = w.banner_row(now / 1000.0) {
                hud::start_row(out);
                out.push_str(row);
            }
        }
        if !self.hud.visible
            && let Some(v) = self.modes.walkers.viewer()
            && v.error.is_some()
        {
            hud::start_row(out);
            v.write_row(out);
        }
        if let Some(p) = &self.player {
            hud::write_path_row(out, p, self.args.tester, self.far_wait_s());
            if self.args.tester {
                // The tester's one frame row (the stats HUD stays out of reach, ADR-0054):
                // the wall frame window's fps, median and p99, once a frame is recorded.
                if self.hud.frames.frames_total() > 0 {
                    hud::start_row(out);
                    self.hud.frames.write_readout(out);
                }
                if self.help {
                    hud::write_help_panel(out, p, self.modes.lighting.lamp);
                }
                return;
            }
        }
        if let Some((pose, _)) = &self.pose {
            out.push_str(pose);
        }
        if self
            .quit_asked
            .is_some_and(|at| now - at < super::QUIT_ASK_MS)
        {
            hud::start_row(out);
            out.push_str(super::QUIT_ASK_WORDS);
        }
        write_pace_banner(self.args.pace, now, out);
        hud::start_row(out);
        write_queue_banner_row(out, &self.args, words);
        if self.stream.is_some() {
            hud::start_row(out);
            let _ = write!(out, "mirror pack {}", self.modes.mirror_pack.name());
        }
        if let Some(far) = &self.modes.far {
            hud::start_row(out);
            far.write(out);
        }
        if let Some(secs) = self.args.bake.pre_roll_drain {
            crate::run::queue::write_drain_banner(
                out,
                self.queue.step.drain(),
                self.queue.stats.as_ref(),
                secs,
                now,
            );
        }
        if now < hud::BANNER_MS {
            hud::start_row(out);
            out.push_str(KEYS_BANNER);
        }
        if let Some((scene, _)) = self
            .scene
            .as_ref()
            .filter(|(_, at)| now - at < hud::BANNER_MS)
        {
            hud::start_row(out);
            out.push_str(scene);
        }
        self.modes.write_banner(now, out);
        self.modes.upscaler.write_banner(now, out);
        if let Some(p) = &self.modes.pan {
            p.write_banner(now, out);
        }
    }

    /// Formats this frame's rows and strip into the overlay, timing the formatting, over the
    /// page's backdrop; the belt under them in interactive free-fly or placement mode
    /// ([`Run::belt_rows`]).
    pub(crate) fn update_hud(&mut self, gpu: &Gpu) {
        let window = (!self.args.headless).then_some(gpu.size);
        let boxes = self.layout_stats(
            self.gfx.as_ref().map(|g| GfxSample::of(g, window)),
            gpu.size,
        );
        let h = &mut self.hud;
        let Some(gfx) = self.gfx.as_mut() else { return };
        gfx.hud
            .set_lines_painted(&h.text, &h.colors, h.paint.with(&boxes[..1]));
        gfx.hud.set_samples(&h.strip, hud::CEILING_MS);
        gfx.hud.set_pick(h.pick);
    }

    /// The stats overlay's rows for a `size` window ([`Run::fill_hud`]) and its backdrops:
    /// the page's ([`page_backdrop`]), then the belt's in placement mode, else the page's
    /// again. Without the belt the HUD's paint holds no span or tile.
    pub(crate) fn layout_stats(&mut self, g: Option<GfxSample>, size: [u32; 2]) -> [HudBox; 2] {
        self.fill_hud(g);
        let page = page_backdrop(&self.hud.text);
        match self.belt_rows(size, false) {
            Some(belt) => [page, belt],
            None => {
                self.hud.paint.clear();
                [page; 2]
            }
        }
    }

    /// Prints the frame line over `samples`.
    pub(crate) fn report(&mut self, samples: Samples) {
        let Samples {
            mut cpu_ms,
            mut gpu_ms,
            mut pass_ms,
            mut hud_ms,
        } = samples;
        let Some(gfx) = &self.gfx else { return };
        let [w, h] = [gfx.frame.target().width(), gfx.frame.target().height()];
        let [iw, ih] = gfx.frame.internal_size();
        let gpu_line = if gpu_ms.is_empty() {
            "n/a (no TIMESTAMP_QUERY)".to_owned()
        } else {
            let passes: Vec<String> = FRAME_PASSES
                .iter()
                .zip(pass_ms.iter_mut())
                .map(|(name, ms)| format!("{name} {:.3}", percentile(ms, 50.0)))
                .collect();
            format!(
                "{:.3} ms ({} ms)",
                percentile(&mut gpu_ms, 50.0),
                passes.join(", ")
            )
        };
        let hud = if hud_ms.is_empty() {
            String::new()
        } else {
            format!(", gpu hud {:.4} ms", percentile(&mut hud_ms, 50.0))
        };
        println!(
            "frame ({w}x{h} from {iw}x{ih}, median of {}, {}): cpu {:.3} ms, gpu frame {gpu_line}{hud}; frame targets {} B; full bricks {}, mirror {} B live, {} B allocated",
            cpu_ms.len(),
            look_line(&self.modes.look, &self.modes.preset),
            percentile(&mut cpu_ms, 50.0),
            gfx.frame.frame_bytes(),
            self.world.stats().full_bricks,
            gfx.mirror.mirror_bytes(),
            gfx.mirror.allocated_bytes()
        );
        if let Some(audio) = &self.audio {
            println!(
                "audio: {} voices, callback max {:.3} ms over the last second, {} active taps, \
                 last acoustics update {:.3} ms",
                audio.voices.len(),
                audio.callback_max_ms,
                audio.acoustics.active_taps(),
                audio.update_ms
            );
            println!("{}", audio.mix.line());
            if let Some(mic) = &audio.mic {
                println!(
                    "mic: {}, {} frames dropped",
                    mic.input.device(),
                    mic.input.dropped_frames()
                );
            }
        }
        let room = self
            .audio
            .as_ref()
            .and_then(|a| a.acoustics.room())
            .or_else(|| self.room_probe.as_ref().and_then(|p| p.acoustics.room()));
        if let Some(r) = room {
            println!("{}", room_line(&r));
        }
        if let Some(p) = &self.room_probe {
            println!("{}", p.mix.line());
        }
        if let Some(c) = &self.coarse {
            println!("{}", c.query_line());
        }
    }
}

/// The sky's HUD row while a sky is set and the passes were timed: the sky passes' GPU time
/// summed, the light pass's, the exposure and the body [`svet_render::sky::Sky::key_light`]
/// names; `None` otherwise.
fn sky_row(modes: &crate::hud::Modes, pass_ms: Option<&[f64]>) -> Option<hud::SkyRow> {
    let passes = pass_ms.filter(|_| modes.sky)?;
    let ms = |pred: &dyn Fn(&str) -> bool| -> f32 {
        FRAME_PASSES
            .iter()
            .zip(passes)
            .filter(|(n, _)| pred(n))
            .map(|(_, &v)| v as f32)
            .sum()
    };
    let body = match modes.clock.sky(crate::outdoor::BASE_Z as f32).key_light() {
        Some((svet_render::sky::KeyBody::Sun, _)) => "sun",
        Some((svet_render::sky::KeyBody::Moon, _)) => "moon",
        None => "none",
    };
    Some(hud::SkyRow {
        sky_ms: ms(&|n| n.starts_with("sky ")),
        light_ms: ms(&|n| n == "light"),
        ev: modes.exposure_ev(),
        body,
    })
}

/// Coalesces exposure, frame-timer and HUD-timer readbacks behind one non-blocking `device.poll`
/// (Plan 0151 Phase 5). When `exact` is true, waits for the frame timer's newest set instead.
/// Returns `(exposure, pass_ms, was_whole_frame, hud_ms)` so 2-timestamp whole-frame sets feed
/// total `gpu_ms` without misattributing total frame duration to `FRAME_PASSES[0]`.
pub(crate) fn poll_frame_readbacks(
    frame: &svet_render::Frame,
    timer: Option<&svet_render::PassTimer>,
    hud_timer: Option<&svet_render::PassTimer>,
    exact: bool,
    queue: Option<&svet_render::bake::QueueStats>,
) -> (
    Option<svet_render::exposure::ExposureReadout>,
    Option<Vec<f64>>,
    bool,
    Option<f64>,
) {
    let (exposure, pass_ms, age, hud_ms) =
        svet_render::PassTimer::poll_readbacks(frame, timer, hud_timer, exact);
    let was_whole = pass_ms.is_some() && timer.is_some_and(|t| t.copy_was_whole_frame(age));
    crate::profiler::gpu::hand_over(crate::profiler::gpu::HandOver {
        resolved: timer.is_some_and(|t| !t.whole_frame()),
        set: pass_ms
            .as_deref()
            .filter(|_| !was_whole)
            .map(|ms| (ms, age)),
        bake: queue.map(|s| (s.steps, s.read_submits, s.ms)),
    });
    (exposure, pass_ms, was_whole, hud_ms)
}

/// The backdrop under a stats page's `text` (its rows and the banner's under them): from the
/// top-left cell, as many rows as the text and one cell wider than its widest row.
pub(crate) fn page_backdrop(text: &str) -> HudBox {
    let (rows, widest) = text
        .lines()
        .fold((0u32, 0u32), |(n, w), l| (n + 1, w.max(l.len() as u32)));
    HudBox {
        col: 0,
        row: 0,
        cols: if rows == 0 { 0 } else { widest + 1 },
        rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::hud::{self, HudStats};

    use crate::test_support::counting;

    /// A shown HUD allocates nothing per frame once its buffers have grown: 100 frames of
    /// recording a frame time, refreshing the values a frame changes, and formatting the
    /// rows and the strip, with a last edit held; frames 2 to 100 allocate 0 bytes. The
    /// overlay's half (rows and samples written, the pass encoded) is
    /// `svet-render`'s `the_overlay_allocates_nothing_after_its_first_frame`.
    #[test]
    fn a_shown_hud_allocates_nothing_after_its_first_frame() {
        let mut hud = Hud::new(true);
        hud.stats = HudStats::fixed();
        hud.stats.pad = Some(hud::PadRow {
            name: "PS5 Controller".to_owned(),
            power: Some(hud::PadPower::Charging(5)),
        });
        let mut per_frame = Vec::with_capacity(100);
        for frame in 0..100u32 {
            let before = counting::bytes();
            hud.frames.record(0.016 + frame as f32 * 1e-5);
            hud.stats.fps = hud.frames.fps();
            hud.stats.frame_ms = hud.frames.frame_ms();
            hud.stats.format_us = hud.format_us;
            hud.format_rows();
            per_frame.push(counting::bytes() - before);
        }
        assert!(per_frame[0] > 0, "the first frame grows the buffers");
        assert_eq!(per_frame[1..], [0; 99]);
        // The `perf` page of the fixed stats: fps and frame, cpu, gpu march, format.
        assert_eq!(hud.text.lines().count(), 4, "{}", hud.text);
        assert_eq!(hud.strip.len(), 100);
    }

    /// The `frames:` line names `poll`'s p50, p99 and max beside `update + poll + sync` once a
    /// streaming frame pushed one, and leaves it out of a run that streams nothing.
    #[test]
    fn the_frames_line_names_poll_only_when_streaming() {
        let mut t = RunTimes::default();
        t.push(4.0, Some(2.0), None);
        let line = t.line().expect("a frame was pushed");
        assert!(
            line.contains("update + poll + sync p50 2.000 ms, p99 2.000 ms, max 2.000 ms; march"),
            "{line}"
        );
        assert!(!line.contains("(poll"), "{line}");
        for ms in 1..=100 {
            t.poll_ms.push(f64::from(ms) / 10.0);
        }
        let line = t.line().expect("a frame was pushed");
        assert!(
            line.contains(
                "update + poll + sync p50 2.000 ms, p99 2.000 ms, max 2.000 ms (poll p50 5.000 ms, p99 9.900 ms, max 10.000 ms); march"
            ),
            "{line}"
        );
    }
}
