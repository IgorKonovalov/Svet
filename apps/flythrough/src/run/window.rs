//! The run's side of the window's default screen (`crate::hud::notice`, ADR-0093): the
//! glance row fed from the HUD's clocks, the one-row notice naming only what changed, the
//! badge's count of the fields off the profile, and `F2`'s page cycle. Under `--tester` the
//! banner stays the tester's ([`Run::compose_banner`]); `--mode-text`, stdout and `run.json`
//! keep the whole banner and every row.

use super::Run;
use crate::app::ms_since;
use crate::hud::notice::{self, write_glance};
use crate::hud::pages::Page;
use crate::hud::{self, BANNER_MS, start_row};
use crate::toggles::{TOGGLES, Toggle};
use svet_render::hud::HudColor;

impl Run {
    /// The overlay's banner rows into `out` (cleared by the caller): the tester's banner under
    /// `--tester`, else the default screen ([`Run::compose_window`]), the glance row fed one
    /// frame first and the badge counted again after a change.
    pub(crate) fn compose_overlay(&mut self, out: &mut String, words: &str) {
        if self.args.tester {
            self.hud.window.glance_row = None;
            return self.compose_banner(out, words);
        }
        let h = &mut self.hud;
        let frame_ms = h.frames.samples().last().map(|s| f64::from(s) * 1e3);
        let bake = self.args.bake_thread().then_some(self.queue.line_step_p50);
        let figures = [
            frame_ms,
            (h.frames.frames_total() > 0).then_some(f64::from(h.cpu_ms)),
            bake,
            h.march_ms.map(f64::from),
        ];
        h.window.glance.push(figures);
        if self.hud.window.off_profile.is_none() {
            let live = self.live_settings();
            let n = self.args.off_profile(&live, &self.hud.window.pending);
            self.hud.window.off_profile = Some(n);
        }
        self.hud.window.glance_row = self.compose_window(out);
    }

    /// The default screen's rows: the glance row with the badge at its right end (none while
    /// the profiler's page draws its own glance above), the shader and viewer errors, a path
    /// run's mode row, the pose until the camera moves, the quit question, the pre-roll's drain, then one notice:
    /// the newest of the last change, the scene and the start's `profile floor, source cave`,
    /// for [`BANNER_MS`]. Gives the glance row's index and colour.
    pub(crate) fn compose_window(&self, out: &mut String) -> Option<(usize, HudColor)> {
        let now = ms_since(self.start);
        let h = &self.hud;
        let profiler_drawn =
            h.visible && h.window.page == Page::Perf && (h.frozen.is_some() || h.profiler_page);
        let mut glance = None;
        if !profiler_drawn {
            start_row(out);
            let from = out.len();
            let color = write_glance(h.window.glance.figures(), 1, out);
            let off = h.window.off_profile.unwrap_or(0);
            notice::place_badge(out, from, off, self.diag_on(), h.window.cols);
            glance = Some((out[..from].lines().count(), color));
        }
        if let Some(w) = &self.shaders {
            for row in w.band() {
                start_row(out);
                out.push_str(&row);
            }
            if let Some(row) = w.banner_row(now / 1000.0) {
                start_row(out);
                out.push_str(row);
            }
        }
        // The model viewer's standing error, red: the modes block is on no page.
        if let Some(v) = self.modes.walkers.viewer()
            && v.error.is_some()
        {
            start_row(out);
            v.write_row(out);
        }
        if let Some(p) = &self.player {
            hud::write_path_row(out, p, false, self.far_wait_s());
        }
        if let Some((pose, _)) = &self.pose {
            start_row(out);
            out.push_str(pose.trim_start_matches('\n'));
        }
        if self
            .quit_asked
            .is_some_and(|at| now - at < super::QUIT_ASK_MS)
        {
            start_row(out);
            out.push_str(super::QUIT_ASK_WORDS);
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
        fn fresh(n: &Option<(String, f64)>, now: f64) -> Option<(&str, f64)> {
            n.as_ref()
                .filter(|(_, at)| now - at < BANNER_MS)
                .map(|(t, at)| (t.as_str(), *at))
        }
        let newest = [fresh(&self.notice, now), fresh(&self.scene, now)]
            .into_iter()
            .flatten()
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match newest {
            Some((text, _)) => {
                start_row(out);
                out.push_str(text);
            }
            None if now < BANNER_MS => {
                start_row(out);
                self.write_start_notice(out);
            }
            None => {}
        }
        glance
    }

    /// The start's notice: `profile floor, source cave  Tab menu, F1 keys`.
    fn write_start_notice(&self, out: &mut String) {
        out.push_str("profile ");
        out.push_str(self.args.profile.name());
        if let Some(source) = self.args.mode.source_name() {
            out.push_str(", source ");
            out.push_str(source);
        }
        if self.args.look.volumetrics_given {
            out.push_str(", volumetrics ");
            out.push_str(self.modes.volumetrics.name());
        }
        if self.args.look.clouds_given {
            out.push_str(", clouds ");
            out.push_str(self.modes.clouds.name());
        }
        if self.args.look.weather_given {
            out.push_str(", weather ");
            if self.modes.weather_modes.preset != crate::hud::weather::WeatherPreset::Clear {
                out.push_str(self.modes.weather_modes.preset.name());
            } else {
                out.push_str(self.modes.weather.name());
            }
        }
        if self.args.look.grass_given || self.modes.grass != svet_render::settings::Grass::default()
        {
            out.push_str(", grass ");
            out.push_str(self.modes.grass.name());
        }
        if self.args.look.foliage_detail_given
            || self.modes.foliage_detail != svet_render::settings::FoliageDetail::default()
        {
            out.push_str(", foliage detail ");
            out.push_str(self.modes.foliage_detail.name());
        }
        if self.args.look.wind_given || self.modes.wind != svet_render::settings::Wind::default() {
            out.push_str(", ");
            out.push_str(&crate::hud::grass::format_wind_label(self.modes.wind));
        }
        out.push_str("  ");
        out.push_str(super::hud_feed::KEYS_BANNER);
    }

    /// Whether a debug hook is on (the light passes' reading hooks, the frozen queue): the
    /// badge's `diag`.
    pub(crate) fn diag_on(&self) -> bool {
        let d = &self.modes.diag;
        d.hooks != svet_render::settings::LightHooks::default() || d.queue_frozen
    }

    /// The banner's row colours into the HUD's colours (from `from` on, the rows before it
    /// kept): [`super::hud_lines::banner_color`] per row, the glance row in its own.
    pub(crate) fn banner_colors_from(&mut self, from: usize) {
        let h = &mut self.hud;
        h.colors.truncate(from);
        h.colors
            .extend(h.banner.lines().map(super::hud_lines::banner_color));
        if let Some((row, color)) = h.window.glance_row
            && let Some(c) = h.colors.get_mut(from + row)
        {
            *c = color;
        }
    }

    /// The notice for the toggle `t` just changed: its words, or `<label>: <value>` with the
    /// profile's value while off it when the toggle writes a profile field
    /// ([`notice::change_words`]).
    pub(crate) fn change_notice(&self, t: &Toggle) -> String {
        let words = (t.get)(&self.modes);
        let profile = self.writes_profile_field(t).then(|| {
            let base = self.args.profile_base().start_modes(0.0);
            (t.get)(&base)
        });
        notice::change_words(t.name, &words, profile.as_deref())
    }

    /// Whether moving `t` (a flip, or a step either way) changes a render settings field.
    fn writes_profile_field(&self, t: &Toggle) -> bool {
        let live = self.live_settings();
        let moved = |f: &dyn Fn(&mut hud::Modes)| {
            let mut m = self.modes.clone();
            f(&mut m);
            !self.live_settings_with(&m).changed_fields(&live).is_empty()
        };
        match t.number {
            Some(n) => moved(&|m| (n.step)(m, 1)) || moved(&|m| (n.step)(m, -1)),
            None => moved(&|m| (t.flip)(m, 0.0)),
        }
    }

    /// Shows the change of the entry `label` in the notice row from now, unprinted: the
    /// toggle's [`Run::change_notice`], else `text`.
    pub(crate) fn show_change(&mut self, label: &str, text: String) {
        let text = match TOGGLES.iter().find(|t| t.name == label) {
            Some(t) => self.change_notice(t),
            None => text,
        };
        self.notice = Some((text, ms_since(self.start)));
    }

    /// `F2`: the next page of the cycle (`off`, `place`, `perf`, `light`, `memory`, `off`).
    pub(crate) fn cycle_page(&mut self) {
        let shown = self.hud.visible.then_some(self.hud.window.page);
        match notice::next_page(shown) {
            Some(p) => self.show_page(p),
            None => self.hud.visible = false,
        }
    }

    /// The stats overlay on, showing `page`.
    pub(crate) fn show_page(&mut self, page: Page) {
        self.hud.visible = true;
        self.hud.window.page = page;
    }

    /// The readings page's `<page> page` entry: shows `page`, or turns the overlay off when it
    /// shows already.
    pub(crate) fn pick_page(&mut self, page: Page) {
        if self.hud.visible && self.hud.window.page == page {
            self.hud.visible = false;
            self.say(format!("{} page off", page.name()));
        } else {
            self.show_page(page);
            self.say(format!("{} page on", page.name()));
        }
    }

    /// The stats overlay's page as the readings entries read it: `None` while off.
    pub(crate) fn shown_page(&self) -> Option<Page> {
        self.hud.visible.then_some(self.hud.window.page)
    }
}
