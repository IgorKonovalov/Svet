//! The render profile in a running fly-through (ADR-0055): the settings it runs with now, and
//! `F4` or the menu's `profile` entry cycling the profiles, applying each one's `Live` and `Settle` fields.

use super::Run;
use crate::settings_file::{Layer, field};
use svet_render::{Profile, RenderSettings, settings::UpscalerChoice};

/// Leaves overwritten by [`Run::apply_profile_fields`] when cycling profiles in a window.
const PROFILE_CYCLE_FIELDS: &[&str] = &[
    "look.translucent_layers",
    "lighting.lamp_bounce",
    "light_cap",
    "output_hint",
    "color.speckle",
    "color.drift",
    "color.drift_cell_m",
    "color.drift_octave",
    "color.ao_ramp",
    "color.grain",
    "color.grain_px",
    "color.grain_cells",
    "bloom_levels",
    "bloom_threshold",
    "bloom_knee",
    "bloom_strength",
    "aerial",
    "water_reflection",
    "clouds",
    "weather",
    "scale",
    "bake.slice",
    "bake.tiers",
];

impl Run {
    /// The render settings the run holds now: the flags' with the keys' changes (the
    /// lighting, the look, the upscaler, FSR 2 knobs, cutaway, and the bake queue settings).
    pub(crate) fn live_settings(&self) -> RenderSettings {
        self.live_settings_with(&self.modes)
    }

    /// [`Run::live_settings`] with the modes `m` in place of the run's.
    pub(crate) fn live_settings_with(&self, m: &crate::hud::Modes) -> RenderSettings {
        let mut s = self.args.render_settings();
        let (kind, scale) = self.args.upscaler_settings(m.upscaler.mode);
        s.lighting = m.lighting;
        s.look = m.look;
        s.look.cutaway = match m.cutaway {
            crate::fly::CutawayMode::On => true,
            crate::fly::CutawayMode::Off => false,
            crate::fly::CutawayMode::Auto => m.look.cutaway,
        };
        s.color = m.color;
        m.bloom.write_into(&mut s);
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
        s.upscaler = UpscalerChoice::of(&kind);
        s.scale = scale;
        s.fsr2.sharpness = m.upscaler.sharpen;
        s.fsr2.reactive_translucent = self.args.extra.reactive_translucent;
        s.fsr2.jitter_phases = self.args.look.jitter_phases;
        s.fsr2.dither = self.args.look.dither;
        s.light_cap = m.light_cap;
        s.bake.slice = self.args.bake.slice;
        s.bake.tiers = self.args.bake.tiers;
        s.bake.full_first = m.queue.full_first;
        s.bake.reach = m.queue.reach;
        s.missing_light = m.queue.missing_light;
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
        (self.args.look.volumetrics, self.modes.volumetrics) = (to.volumetrics, to.volumetrics);
        (self.args.look.clouds, self.modes.clouds) = (to.clouds, to.clouds);
        (self.args.look.weather, self.modes.weather) = (to.weather, to.weather);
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
        let to = RenderSettings::profile(next);
        self.args
            .settings_layers
            .set_profile(Layer::Window, Some(next));
        // Sync `Layer::Window` edits with the profile switch: clear window edits overwritten by
        // `apply_profile_fields`, and shadow any `Layer::File` override that differs from `next`
        // so `save_snapshot()` matches `live_settings()`.
        for &name in PROFILE_CYCLE_FIELDS {
            self.args.settings_layers.edits[Layer::Window as usize].remove(name);
            if let Some(file_val) = self.args.settings_layers.edits[Layer::File as usize].get(name)
                && let Some(row) = field(name)
            {
                let profile_val = (row.get)(&to);
                if *file_val != profile_val {
                    self.args.settings_layers.edits[Layer::Window as usize]
                        .insert(row.name, profile_val);
                }
            }
        }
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

    /// Applies reset lighting and look fields from `target` to `self.args` and `self.modes`.
    fn apply_reset_lighting_and_look(
        &mut self,
        base_args: &crate::cli::Args,
        target: &RenderSettings,
        now_ms: f64,
    ) {
        use crate::fly::CutawayMode;
        use crate::hud::Adaptation;
        use svet_render::exposure::{AutoExposure, Exposure};

        let flag_edits = &self.args.settings_layers.edits[Layer::Flag as usize];
        let keep_bake_pool = self.args.extra.bake_pool_bytes;
        match target.lighting.exposure {
            Exposure::Manual(e) => {
                self.args.light.exposure = Some(e);
                self.args.extra.auto_base = None;
                self.args.outdoor.auto = false;
            }
            Exposure::Auto(a) => {
                self.args.light.exposure = None;
                self.args.extra.auto_base = Some(a);
                self.args.light.adaptation = if a == AutoExposure::symmetric(1.5) {
                    Adaptation::Symmetric
                } else if a == AutoExposure::instant() {
                    Adaptation::Instant
                } else {
                    Adaptation::Eye
                };
                self.args.light.metering = a.metering;
                self.args.light.exposure_comp =
                    (a.compensation_ev != 0.0).then_some(a.compensation_ev);
                self.args.outdoor.auto =
                    base_args.outdoor.auto && !flag_edits.contains_key("lighting.exposure");
            }
        }
        self.args.light.adapt = None;
        self.args.outdoor.exposure_rate = None;
        self.args.outdoor.exposure_strength = None;
        self.args.extra.tone_map = target.lighting.tone_map;
        self.args.light.lamp = Some(target.lighting.lamp);
        self.args.light.filter = target.lighting.filter;
        self.args.extra.atrous_iterations = target.lighting.atrous_iterations;
        self.args.light.lamp_bounce = target.lighting.lamp_bounce;
        self.args.extra.probe_freeze = target.lighting.probe_freeze;
        self.args.extra.lamp_reach = target.lighting.lamp_reach;
        self.args.extra.probe_move_blend = target.lighting.probe_move_blend;
        self.args.light.light_floor = target.lighting.light_floor;
        self.args.outdoor.entity_sun_shadow = target.lighting.entity_sun_shadow;
        self.modes.lighting = svet_render::settings::Lighting {
            bake_pool_bytes: keep_bake_pool,
            ..target.lighting
        };
        self.modes
            .set_auto(self.args.light.adaptation, self.args.start_auto());

        self.args.look.preset.normal_mode = target.look.normal_mode;
        self.args.look.preset.far_normal = target.look.far_normal;
        self.args.look.view = target.look.view;
        self.args.look.translucent_layers = target.look.translucent_layers;
        self.args.look.cutaway = if target.look.cutaway {
            CutawayMode::On
        } else if flag_edits.contains_key("look.cutaway") {
            CutawayMode::Off
        } else {
            CutawayMode::Auto
        };
        self.modes.preset = self.args.look.preset;
        self.modes.cutaway = self.args.look.cutaway;
        self.modes.look = target.look;
        self.modes
            .show_look(&self.args.look.preset, target.look.far_normal, now_ms);
        self.modes.show_view(target.look.view, now_ms);
        self.args.set_color_layers(target.color);
        self.modes.color = target.color;
        self.args.look.bloom = crate::cli::settings::BloomArgs::of(target);
        self.modes.bloom = self.args.look.bloom;
        (self.args.look.aerial, self.modes.aerial) = (target.aerial, target.aerial);
        (self.args.look.water_reflection, self.modes.water_reflection) =
            (target.water_reflection, target.water_reflection);
        (self.args.look.water_foam, self.modes.water_foam) = (target.water_foam, target.water_foam);
        (self.args.look.water_caustics, self.modes.water_caustics) =
            (target.water_caustics, target.water_caustics);
        (self.args.look.volumetrics, self.modes.volumetrics) =
            (target.volumetrics, target.volumetrics);
        (self.args.look.clouds, self.modes.clouds) = (target.clouds, target.clouds);
        (self.args.look.weather, self.modes.weather) = (target.weather, target.weather);
        (self.args.look.grass, self.modes.grass) = (target.grass, target.grass);
        (self.args.look.foliage_detail, self.modes.foliage_detail) =
            (target.foliage_detail, target.foliage_detail);
        (self.args.look.wind, self.modes.wind) = (target.wind, target.wind);
        self.args.extra.lod_r_full =
            (target.lod.r_full != self.args.residency.r_full).then_some(target.lod.r_full);
    }

    /// Applies reset upscaler, FSR 2, bake queue, and `Gfx` fields from `target`.
    fn apply_reset_upscaler_and_bake(&mut self, target: &RenderSettings, now_ms: f64) {
        use crate::hud::UpscalerMode;

        let old_scale = self.args.look.internal_scale;
        let old_up = self.modes.upscaler.mode;
        let old_sharpen = self.args.look.sharpen;
        let old_jitter = self.args.look.jitter_phases;
        let old_dither = self.args.look.dither;
        let old_reactive = self.args.extra.reactive_translucent;
        let want_up = match target.upscaler {
            UpscalerChoice::Off => UpscalerMode::Off,
            UpscalerChoice::Fsr2 => UpscalerMode::Fsr2,
        };
        self.args.look.upscaler = Some(want_up);
        self.args.look.internal_scale = target.scale;
        self.modes.scale = target.scale.name();
        self.args.look.sharpen = target.fsr2.sharpness;
        self.args.extra.reactive_translucent = target.fsr2.reactive_translucent;
        self.args.look.jitter_phases = target.fsr2.jitter_phases;
        self.args.look.dither = target.fsr2.dither;
        self.modes.upscaler.sharpen = target.fsr2.sharpness;
        self.modes.upscaler.fsr2_knobs =
            crate::hud::fsr2_knob_words(target.fsr2.jitter_phases, target.fsr2.dither);
        if want_up != old_up || target.scale != old_scale {
            self.modes
                .upscaler
                .change(want_up, target.scale.name(), now_ms);
        }
        self.upscaler_changed |= want_up != old_up
            || target.scale != old_scale
            || target.fsr2.jitter_phases != old_jitter
            || target.fsr2.dither != old_dither
            || target.fsr2.reactive_translucent != old_reactive;
        self.sharpen_changed |= target.fsr2.sharpness != old_sharpen;

        self.args.light_cap = target.light_cap;
        self.modes.light_cap = target.light_cap;
        self.args.light.probe_spacing = target.probe_spacing;
        self.modes.set_probe_spacing(target.probe_spacing);
        self.args.bake.missing_light = target.missing_light;
        self.modes.queue.missing_light = target.missing_light;
        self.args.bake.slice = target.bake.slice;
        self.args.bake.coarse = target.bake.coarse_samples;
        self.args.bake.near = target.bake.near;
        self.args.bake.full_first = Some(target.bake.full_first);
        self.modes.queue.full_first = target.bake.full_first;
        self.args.bake.reach = target.bake.reach;
        self.modes.queue.reach = target.bake.reach;
        self.args.bake.dig_reach = target.bake.dig_reach;
        self.args.bake.tiers = target.bake.tiers;
        self.args.bake.thread = Some(target.bake_thread);
        self.args.extra.mark_colors = target.mark_colors;

        if let Some(g) = self.gfx.as_mut() {
            let (kind, scale) = self.args.upscaler_settings(self.modes.upscaler.mode);
            let streamed = self.stream.is_some();
            let lod_r_full = self.args.lod_r_full();
            let (light_cap, probe_spacing) = (self.args.light_cap, self.args.light.probe_spacing);
            let (missing_light, mark_colors) =
                (self.args.bake.missing_light, self.args.extra.mark_colors);
            let (lighting, look, color) = (self.modes.lighting, self.modes.look, self.modes.color);
            let (
                bloom,
                aerial,
                water_reflection,
                water_foam,
                water_caustics,
                clouds,
                weather,
                grass,
                foliage_detail,
                wind,
            ) = (
                self.modes.bloom,
                self.modes.aerial,
                self.modes.water_reflection,
                self.modes.water_foam,
                self.modes.water_caustics,
                self.modes.clouds,
                self.modes.weather,
                self.modes.grass,
                self.modes.foliage_detail,
                self.modes.wind,
            );
            let (bake, bake_thread) = (target.bake, target.bake_thread);
            g.apply(|s| {
                (s.lighting, s.look, s.color) = (lighting, look, color);
                if streamed {
                    s.lod.r_full = lod_r_full;
                }
                crate::run::set_upscaler(s, kind, scale);
                (s.light_cap, s.probe_spacing, s.missing_light) =
                    (light_cap, probe_spacing, missing_light);
                (s.bake, s.bake_thread, s.mark_colors) = (bake, bake_thread, mark_colors);
                bloom.write_into(s);
                (
                    s.aerial,
                    s.water_reflection,
                    s.water_foam,
                    s.water_caustics,
                    s.clouds,
                    s.weather,
                    s.grass,
                    s.foliage_detail,
                    s.wind,
                ) = (
                    aerial,
                    water_reflection,
                    water_foam,
                    water_caustics,
                    clouds,
                    weather,
                    grass,
                    foliage_detail,
                    wind,
                );
            });
        }
    }

    /// Clears file and in-window setting overrides, resolves the active profile plus
    /// source-settled defaults and active CLI `Layer::Flag` overrides, applies every `Live` and
    /// `Settle` leaf to `args`, `modes`, and `gfx`, and removes any saved `settings.toml` at the
    /// resolved config path (ADR-0058).
    pub(crate) fn settings_reset(&mut self) {
        self.args.settings_layers.reset();
        let next = self.args.settings_layers.effective_profile();
        let mut base_args = self.args.profile_base_for(next);
        if self.args.settings_layers.profile[Layer::Flag as usize].is_none()
            && next == Profile::Floor
        {
            base_args.output_hint = None;
        }
        let mut target = base_args.render_settings();
        for (&name, val) in &self.args.settings_layers.edits[Layer::Flag as usize] {
            if let Some(row) = field(name) {
                let _ = (row.set)(&mut target, val);
            }
        }
        let now_ms = crate::app::ms_since(self.start);
        let fixed_before = self.args.fixed_output();
        self.args.profile = next;
        self.args.output_hint = target.output_hint;
        self.upscaler_changed |= self.args.fixed_output() != fixed_before;
        self.apply_reset_lighting_and_look(&base_args, &target, now_ms);
        self.apply_reset_upscaler_and_bake(&target, now_ms);

        let live = self.live_settings();
        let pending = crate::cli::Args::restart_fields(&target, &live);
        self.modes.profile = self.args.profile_row(&live, &pending);
        self.hud.window.pending = pending.clone();
        self.hud.window.off_profile = None;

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
