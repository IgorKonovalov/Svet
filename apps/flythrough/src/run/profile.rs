//! The render profile in a running fly-through (ADR-0055): the settings it runs with now, and
//! `F4` or the menu's `profile` entry cycling the profiles, applying each one's `Live` and `Settle` fields.

use super::Run;
use svet_render::{Profile, RenderSettings, settings::UpscalerChoice};

impl Run {
    /// The render settings the run holds now: the flags' with the keys' changes (the
    /// lighting, the look, the upscaler and the bake slice).
    pub(crate) fn live_settings(&self) -> RenderSettings {
        self.live_settings_with(&self.modes)
    }

    /// [`Run::live_settings`] with the modes `m` in place of the run's.
    pub(crate) fn live_settings_with(&self, m: &crate::hud::Modes) -> RenderSettings {
        let mut s = self.args.render_settings();
        let (kind, scale) = self.args.upscaler_settings(m.upscaler.mode);
        s.lighting = m.lighting;
        s.look = m.look;
        s.color = m.color;
        m.bloom.write_into(&mut s);
        s.aerial = m.aerial;
        s.water_reflection = m.water_reflection;
        s.upscaler = UpscalerChoice::of(&kind);
        s.scale = scale;
        s.bake.slice = self.args.bake.slice;
        s.bake.tiers = self.args.bake.tiers;
        s
    }

    /// Applies the live and settle fields of `next` to `self`, updating the profile row and
    /// returning any `Rebuild` fields that wait for a restart.
    fn apply_profile_fields(&mut self, next: Profile) -> Vec<&'static str> {
        let mut to = RenderSettings::profile(next);
        // A profile does not set the bake thread's mode: the session keeps its own.
        to.bake_thread = self.args.bake_thread();
        let fixed = self.args.fixed_output();
        self.args.profile = next;
        self.args.look.translucent_layers = to.look.translucent_layers;
        self.modes.look.translucent_layers = to.look.translucent_layers;
        self.args.light.lamp_bounce = to.lighting.lamp_bounce;
        self.modes.lighting.lamp_bounce = to.lighting.lamp_bounce;
        self.args.light_cap = to.light_cap;
        self.modes.light_cap = to.light_cap;
        self.args.output_hint = to.output_hint;
        // The colour's rich form (ADR-0090), the AO ramp: on into the rich profile, off out;
        // the rest of the layers the profile's too (the grain off in every profile).
        self.args.set_color_layers(to.color);
        self.modes.color = to.color;
        // The bloom's form (ADR-0090): 3 levels, 5 into the rich profile, none at portable.
        self.args.look.bloom = crate::cli::settings::BloomArgs::of(&to);
        self.modes.bloom = self.args.look.bloom;
        (self.args.look.aerial, self.modes.aerial) = (to.aerial, to.aerial);
        (self.args.look.water_reflection, self.modes.water_reflection) =
            (to.water_reflection, to.water_reflection);
        // The portable profile's output is its hint in a window too: a change resizes the
        // frame with the upscaler's rebuild.
        self.upscaler_changed |= self.args.fixed_output() != fixed;
        if self.args.look.internal_scale != to.scale {
            self.args.look.internal_scale = to.scale;
            self.modes.scale = to.scale.name();
            if self.modes.upscaler.mode != crate::hud::UpscalerMode::Off {
                self.upscaler_changed = true;
            }
        }
        self.args.bake.slice = to.bake.slice;
        self.args.bake.tiers = to.bake.tiers;
        if let Some(g) = self.gfx.as_mut() {
            let k = to.bake;
            g.apply(|s| (s.bake.slice, s.bake.tiers) = (k.slice, k.tiers));
        }
        let live = self.live_settings();
        let pending = crate::cli::Args::restart_fields(&to, &live);
        self.modes.profile = self.args.profile_row(&live, &pending);
        self.hud.window.pending = pending.clone();
        self.hud.window.off_profile = None;
        pending
    }

    /// Cycles to the next profile: its translucent layers, lamp bounce, light cap, internal
    /// scale, bake slice and colour layers apply from the next frame; the `Rebuild` fields it
    /// still differs in (its residency, its mirror budget and the LOD radius that follows the
    /// residency; not those the fly-through sets itself, [`crate::cli::Args::restart_fields`])
    /// wait for a restart with `--profile`, and the profile row names them.
    pub(crate) fn cycle_profile(&mut self) {
        let i = Profile::ALL
            .iter()
            .position(|&p| p == self.args.profile)
            .unwrap_or(0);
        let next = Profile::ALL[(i + 1) % Profile::ALL.len()];
        self.args
            .settings_layers
            .set_profile(crate::settings_file::Layer::Window, Some(next));
        self.apply_profile_fields(next);
        self.say(self.modes.profile.clone());
    }

    /// Atomically saves the effective profile and file/window deltas (omitting CLI flags) to the
    /// resolved `settings.toml` path (ADR-0058, Plan 0073 Phase 2).
    pub(crate) fn settings_save(&mut self) {
        let Some(path) = self
            .args
            .config_target
            .save_path()
            .map(std::path::Path::to_path_buf)
        else {
            self.say("settings save: config file disabled");
            return;
        };
        match crate::settings_file::save_atomic(&path, &self.args.settings_layers) {
            Ok(n) => self.say(format!(
                "settings saved: {} ({n} override{})",
                path.display(),
                if n == 1 { "" } else { "s" }
            )),
            Err(e) => self.say(format!("settings save failed: {e}")),
        }
    }

    /// Clears file and in-window setting overrides, reapplies the active profile's live/settle
    /// fields, and removes any saved `settings.toml` at the resolved config path (ADR-0058).
    pub(crate) fn settings_reset(&mut self) {
        self.args.settings_layers.reset();
        let next = self.args.settings_layers.effective_profile();
        let pending = self.apply_profile_fields(next);
        let removed = match self
            .args
            .config_target
            .save_path()
            .map(std::path::Path::to_path_buf)
        {
            Some(path) => match crate::settings_file::reset_file(&path) {
                Ok(true) => format!(", removed {}", path.display()),
                Ok(false) => String::new(),
                Err(e) => {
                    self.say(format!("settings reset failed: {e}"));
                    return;
                }
            },
            None => String::new(),
        };
        let restart = if pending.is_empty() {
            String::new()
        } else {
            format!(" (restart for: {})", pending.join(", "))
        };
        self.say(format!(
            "settings reset: profile {}{removed}{restart}",
            next.name()
        ));
    }

    /// The debug page's `render scale`: the upscaler's internal scale steps 1.5, 1, 2 and back
    /// (FSR 2 at 1 is its antialiasing at native), applied from the next frame as a profile's
    /// scale is; the upscaler banner names it.
    pub(crate) fn cycle_scale(&mut self) {
        use svet_render::settings::RenderScale;
        let next = match self.args.look.internal_scale {
            RenderScale::OneHalf => RenderScale::One,
            RenderScale::One => RenderScale::Two,
            RenderScale::Two => RenderScale::OneHalf,
        };
        self.args.look.internal_scale = next;
        let _ = self.args.settings_layers.set_edit(
            crate::settings_file::Layer::Window,
            "scale",
            next.name(),
        );
        self.modes.scale = next.name();
        if self.modes.upscaler.mode != crate::hud::UpscalerMode::Off {
            self.upscaler_changed = true;
            let mode = self.modes.upscaler.mode;
            self.modes
                .upscaler
                .change(mode, next.name(), crate::app::ms_since(self.start));
        }
        self.say(format!("render scale {}", next.name()));
    }

    /// The debug page's `jitter phases`: FSR 2's jitter phase count steps between the
    /// engine's default (`Fsr2Settings::default`'s 8) and 32, applied from the next frame; the
    /// upscaler banner names a count that is set.
    pub(crate) fn cycle_jitter_phases(&mut self) {
        let next = match self.args.look.jitter_phases {
            None => Some(32),
            Some(_) => None,
        };
        self.args.look.jitter_phases = next;
        let _ = self.args.settings_layers.set_edit(
            crate::settings_file::Layer::Window,
            "fsr2.jitter_phases",
            next.map_or_else(|| "off".to_owned(), |n| n.to_string()),
        );
        self.modes.upscaler.fsr2_knobs = crate::hud::fsr2_knob_words(next, self.args.look.dither);
        if self.modes.upscaler.mode == crate::hud::UpscalerMode::Fsr2 {
            self.upscaler_changed = true;
            let (mode, scale) = (self.modes.upscaler.mode, self.modes.upscaler.scale);
            self.modes
                .upscaler
                .change(mode, scale, crate::app::ms_since(self.start));
        }
        self.say(format!(
            "jitter phases {}",
            next.map_or("8".to_owned(), |n| n.to_string())
        ));
    }
}
