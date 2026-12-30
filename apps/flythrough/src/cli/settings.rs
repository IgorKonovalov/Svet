//! The render settings the fly-through runs with (ADR-0055): `--settings` prints them, one
//! line per field.

use super::Args;
use super::flags::Parsing;
use super::table::{Flag, Section};
use svet_render::{
    Profile, RenderSettings,
    settings::{BuildSettings, MAX_BLOOM_LEVELS, QueueSettings, UpscalerChoice, UpscalerKind},
};

/// The sections `--help` lists after the audio's: the loading screen's, then the settings'.
pub(super) fn late_sections() -> Vec<Section<Parsing>> {
    let mut s = Vec::from(super::loading::sections());
    s.extend(sections());
    s.extend(crate::inspect::sections());
    s
}

/// The settings rows.
fn sections() -> Vec<Section<Parsing>> {
    vec![Section {
        title: "Render settings",
        flags: vec![
            Flag::switch(
                &["--settings"],
                "print every render setting the flags give, one line per field (name, apply \
                 class, value), and exit",
                |p: &mut Parsing| p.args.settings = true,
            ),
            Flag::value(
                &["--profile"],
                "floor|portable|performance|high|rich",
                "the render profile (svet_render::Profile) every other flag edits; F4 (or \
                 the menu's profile entry) cycles it, applying its live and settle fields [floor]",
                |p: &mut Parsing, v| {
                    p.args.profile = v.named(Profile::from_name, PROFILE_NAMES)?;
                    Ok(())
                },
            ),
            Flag::value(
                &["--bake-tiers"],
                "NEAR,MID,FAR",
                "the live queue's samples a brick direction by a chunk's band on screen (the \
                 far-normal band at the output's focal length), each 16 to 65536 [the profile's: \
                 4096,1024,256 at floor]",
                |p: &mut Parsing, v| {
                    let n: Vec<u32> = v
                        .string()
                        .split(',')
                        .map(|t| t.parse::<u32>().map_err(|e| e.to_string()))
                        .collect::<Result<_, _>>()?;
                    match n[..] {
                        [a, b, c] if [a, b, c].iter().all(|x| (16..=65536).contains(x)) => {
                            p.args.bake.tiers = [a, b, c];
                            Ok(())
                        }
                        _ => Err("--bake-tiers takes NEAR,MID,FAR, each 16 to 65536".into()),
                    }
                },
            ),
            Flag::value(
                &["--bloom"],
                "off|3|5|N",
                "the bloom's level count (ADR-0096): the glow above the knee blurred over N \
                 halvings and added before the tone map, under FSR 2 alone; 3 the floor form, 5 \
                 the rich one, N 1 to 5; the menu's bloom entry cycles off, 3, 5 [the \
                 profile's: 3, 0 at portable, 5 at rich]",
                |p: &mut Parsing, v| {
                    p.args.look.bloom.levels = match v.text {
                        "off" => 0,
                        _ => {
                            v.parse_if(|n: &u32| (1..=MAX_BLOOM_LEVELS).contains(n), BLOOM_TAKES)?
                        }
                    };
                    Ok(())
                },
            ),
            Flag::value(
                &["--bloom-threshold"],
                "Y",
                "the exposed luminance the bloom's soft knee is centred on, 0.1 to 16 [1]",
                |p: &mut Parsing, v| {
                    p.args.look.bloom.threshold =
                        v.parse_if(|y: &f32| (0.1..=16.0).contains(y), "0.1 to 16")?;
                    Ok(())
                },
            ),
            Flag::value(
                &["--bloom-knee"],
                "K",
                "the bloom knee's half width in exposed luminance, 0 to 4: nothing below \
                 threshold - K, all above threshold + K, a quadratic between [0.5]",
                |p: &mut Parsing, v| {
                    p.args.look.bloom.knee =
                        v.parse_if(|k: &f32| (0.0..=4.0).contains(k), "0 to 4")?;
                    Ok(())
                },
            ),
            Flag::value(
                &["--bloom-strength"],
                "S",
                "the share of the thresholded energy the bloom's halo adds back, 0 to 1 [0.08]",
                |p: &mut Parsing, v| {
                    p.args.look.bloom.strength =
                        v.parse_if(|s: &f32| (0.0..=1.0).contains(s), "0 to 1")?;
                    Ok(())
                },
            ),
            Flag::value(
                &["--volumetrics"],
                "off|low|medium|high",
                "the 3D froxel participating-media volume's quality tier (ADR-0133): off \
                 (disabled), low (96x54x48, portable), medium (128x72x64, floor/high), high \
                 (192x108x64, rich); the menu's volumetrics entry cycles the tiers [the \
                 profile's: medium, low at portable, high at rich]",
                |p: &mut Parsing, v| {
                    p.args.look.volumetrics = v.named(
                        svet_render::VolumetricQuality::from_name,
                        "off, low, medium or high",
                    )?;
                    p.args.look.volumetrics_given = true;
                    Ok(())
                },
            ),
        ],
    }]
}

/// What `--bloom` takes, with the range in it.
const BLOOM_TAKES: &str = "off or a level count 1 to 5 (3 the floor form, 5 the rich)";

/// The bloom's four render settings as the flags and the menu hold them (ADR-0096):
/// `--bloom`, `--bloom-threshold`, `--bloom-knee` and `--bloom-strength`, the profile's by
/// default; the menu's `bloom` entry cycles the level count ([`BloomArgs::next_levels`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BloomArgs {
    /// `RenderSettings::bloom_levels`: 0 off, 1 to 5 the chain's depth.
    pub levels: u32,
    /// `RenderSettings::bloom_threshold`.
    pub threshold: f32,
    /// `RenderSettings::bloom_knee`.
    pub knee: f32,
    /// `RenderSettings::bloom_strength`.
    pub strength: f32,
}

impl BloomArgs {
    /// The four fields of `s`.
    pub fn of(s: &RenderSettings) -> Self {
        Self {
            levels: s.bloom_levels,
            threshold: s.bloom_threshold,
            knee: s.bloom_knee,
            strength: s.bloom_strength,
        }
    }

    /// Writes the four fields into `s`.
    pub fn write_into(self, s: &mut RenderSettings) {
        s.bloom_levels = self.levels;
        s.bloom_threshold = self.threshold;
        s.bloom_knee = self.knee;
        s.bloom_strength = self.strength;
    }

    /// The menu entry's next level count: off, 3, 5, off; a count between steps to the next
    /// form above it.
    pub fn next_levels(levels: u32) -> u32 {
        match levels {
            0..=2 => 3,
            3 | 4 => 5,
            _ => 0,
        }
    }

    /// Appends the mode row's words: `bloom: off`, `bloom: 3`, and after the count each of
    /// the threshold, knee and strength that differs from the library's default
    /// (`bloom: 5, threshold 1.5, strength 0.12`). Written in place: the HUD allocates
    /// nothing after its first frame.
    pub fn write_words(self, out: &mut String) {
        use std::fmt::Write;
        if self.levels == 0 {
            out.push_str("bloom: off");
        } else {
            let _ = write!(out, "bloom: {}", self.levels);
        }
        for (name, v, d) in [
            (
                "threshold",
                self.threshold,
                svet_render::RenderSettings::DEFAULT_BLOOM_THRESHOLD,
            ),
            (
                "knee",
                self.knee,
                svet_render::RenderSettings::DEFAULT_BLOOM_KNEE,
            ),
            (
                "strength",
                self.strength,
                svet_render::RenderSettings::DEFAULT_BLOOM_STRENGTH,
            ),
        ] {
            if v != d {
                let _ = write!(out, ", {name} {v}");
            }
        }
    }

    /// The mode row's words as a string ([`BloomArgs::write_words`]).
    pub fn words(self) -> String {
        let mut out = String::new();
        self.write_words(&mut out);
        out
    }
}

/// The window's first size, and a headless target's, with no `--render` and no profile hint.
const DEFAULT_SURFACE: [u32; 2] = [1280, 720];

/// The names `--profile` takes.
const PROFILE_NAMES: &str = "floor, portable, performance, high or rich";

/// The profile `argv` names with `--profile NAME`, the last one given; `None` without one.
/// The parser seeds the other flags' defaults from it before it reads them.
pub(super) fn profile_in(argv: &[String]) -> Result<Option<Profile>, String> {
    let mut found = None;
    for (i, a) in argv.iter().enumerate() {
        if a == "--profile" {
            let name = argv.get(i + 1).map_or("", String::as_str);
            found = Some(
                Profile::from_name(name)
                    .ok_or_else(|| format!("--profile takes {PROFILE_NAMES}, not {name}"))?,
            );
        }
    }
    Ok(found)
}

/// The `Rebuild`-class fields the fly-through sets itself whatever the profile
/// ([`super::Args::render_settings`]: `build.record_chunks` sized to the residency,
/// `build.sync_budget_time` from `--sync-ms`, `build.far_draw` by the source's coarse path,
/// `output_hint` applied by the profile's cycle), so a profile that differs in them waits for
/// no restart.
pub(crate) const FLYTHROUGH_REBUILD_FIELDS: [&str; 4] = [
    "build.record_chunks",
    "build.sync_budget_time",
    "build.far_draw",
    "output_hint",
];

impl Args {
    /// Sets every flag's default that `p` gives a value of its own: the translucent layers,
    /// the lamp's bounce, the internal scale, the residency, the bake slice, the light cap,
    /// the colour's layers (`Args::set_color_layers`) and the output hint, and at internal
    /// scale 1 the upscaler (the fly-through's own default there is `off`). The mirror budget of a streamed run follows the profile too
    /// (`Args::stream_mirror_budget`).
    pub(crate) fn seed_profile(&mut self, p: Profile) {
        let s = RenderSettings::profile(p);
        self.profile = p;
        self.look.translucent_layers = s.look.translucent_layers;
        self.light.lamp_bounce = s.lighting.lamp_bounce;
        self.look.internal_scale = s.scale;
        self.look.upscaler =
            (s.scale == svet_render::settings::RenderScale::One).then_some(match s.upscaler {
                UpscalerChoice::Off => crate::hud::UpscalerMode::Off,
                UpscalerChoice::Fsr2 => crate::hud::UpscalerMode::Fsr2,
            });
        self.residency = s.build.residency;
        self.bake.slice = s.bake.slice;
        self.bake.tiers = s.bake.tiers;
        self.light_cap = s.light_cap;
        self.set_color_layers(s.color);
        self.look.bloom = BloomArgs::of(&s);
        self.look.aerial = s.aerial;
        self.look.water_reflection = s.water_reflection;
        self.look.water_foam = s.water_foam;
        self.look.water_caustics = s.water_caustics;
        self.look.volumetrics = s.volumetrics;
        self.look.clouds = s.clouds;
        self.look.weather = s.weather;
        self.look.grass = s.grass;
        self.look.foliage_detail = s.foliage_detail;
        self.look.wind = s.wind;
        self.output_hint = s.output_hint;
        self.outdoor.entity_sun_shadow = s.lighting.entity_sun_shadow;
        self.extra = super::ExtraSettings {
            auto_base: None,
            tone_map: s.lighting.tone_map,
            atrous_iterations: s.lighting.atrous_iterations,
            probe_freeze: s.lighting.probe_freeze,
            lamp_reach: s.lighting.lamp_reach,
            probe_move_blend: s.lighting.probe_move_blend,
            bake_pool_bytes: s.lighting.bake_pool_bytes,
            lod_r_full: None,
            reactive_translucent: s.fsr2.reactive_translucent,
            record_chunks: None,
            light_samples: s.build.light_samples,
            light_chunk_cap: s.build.light_chunk_cap,
            light_sync_samples: s.build.light_sync_samples,
            sync_budget_bytes: crate::streaming::SYNC_BUDGET_MIB << 20,
            mark_colors: s.mark_colors,
        };
    }

    /// Seeds `Args` from `resolved` for every leaf named in `edits` (all 62 `RenderSettings::FIELDS`
    /// leaves, applied under CLI flags for `Layer::File` or above CLI flags for `Layer::Window`).
    pub(crate) fn apply_file_settings(
        &mut self,
        s: &RenderSettings,
        edits: &std::collections::BTreeMap<&'static str, String>,
        given: &mut super::flags::Given,
    ) {
        use crate::fly::CutawayMode;
        use crate::hud::{Adaptation, UpscalerMode};
        use svet_render::exposure::{AutoExposure, Exposure};
        for &name in edits.keys() {
            match name {
                "lighting.exposure" => {
                    given.exposure = true;
                    match s.lighting.exposure {
                        Exposure::Manual(e) => {
                            self.light.exposure = Some(e);
                            self.extra.auto_base = None;
                        }
                        Exposure::Auto(a) => {
                            self.light.exposure = None;
                            self.extra.auto_base = Some(a);
                            self.light.adaptation = if a == AutoExposure::symmetric(1.5) {
                                Adaptation::Symmetric
                            } else if a == AutoExposure::instant() {
                                Adaptation::Instant
                            } else {
                                Adaptation::Eye
                            };
                            self.light.metering = a.metering;
                            self.light.exposure_comp =
                                (a.compensation_ev != 0.0).then_some(a.compensation_ev);
                        }
                    }
                }
                "lighting.tone_map" => self.extra.tone_map = s.lighting.tone_map,
                "lighting.lamp" => self.light.lamp = Some(s.lighting.lamp),
                "lighting.filter" => self.light.filter = s.lighting.filter,
                "lighting.atrous_iterations" => {
                    self.extra.atrous_iterations = s.lighting.atrous_iterations;
                }
                "lighting.lamp_bounce" => self.light.lamp_bounce = s.lighting.lamp_bounce,
                "lighting.probe_freeze" => self.extra.probe_freeze = s.lighting.probe_freeze,
                "lighting.lamp_reach" => self.extra.lamp_reach = s.lighting.lamp_reach,
                "lighting.probe_move_blend" => {
                    self.extra.probe_move_blend = s.lighting.probe_move_blend;
                }
                "lighting.bake_pool_bytes" => {
                    self.extra.bake_pool_bytes = s.lighting.bake_pool_bytes;
                }
                "lighting.light_floor" => self.light.light_floor = s.lighting.light_floor,
                "lighting.entity_sun_shadow" => {
                    self.outdoor.entity_sun_shadow = s.lighting.entity_sun_shadow;
                }
                "look.normal_mode" => self.look.preset.normal_mode = s.look.normal_mode,
                "look.view" => self.look.view = s.look.view,
                "look.translucent_layers" => {
                    self.look.translucent_layers = s.look.translucent_layers;
                }
                "look.cutaway" => {
                    self.look.cutaway = if s.look.cutaway {
                        CutawayMode::On
                    } else {
                        CutawayMode::Off
                    };
                }
                "look.far_normal" => given.far_normal = Some(s.look.far_normal),
                "color.speckle" => self.look.color.layers.speckle = s.color.speckle,
                "color.drift" => self.look.color.layers.drift = s.color.drift,
                "color.drift_cell_m" => self.look.color.layers.drift_cell_m = s.color.drift_cell_m,
                "color.drift_octave" => self.look.color.layers.drift_octave = s.color.drift_octave,
                "color.ao_ramp" => self.look.color.layers.ao_ramp = s.color.ao_ramp,
                "color.grain" => self.look.color.layers.grain = s.color.grain,
                "color.grain_px" => self.look.color.layers.grain_px = s.color.grain_px,
                "color.grain_cells" => self.look.color.layers.grain_cells = s.color.grain_cells,
                "lod.r_full" => self.extra.lod_r_full = Some(s.lod.r_full),
                "scale" => self.look.internal_scale = s.scale,
                "upscaler" => {
                    self.look.upscaler = Some(match s.upscaler {
                        UpscalerChoice::Off => UpscalerMode::Off,
                        UpscalerChoice::Fsr2 => UpscalerMode::Fsr2,
                    });
                }
                "fsr2.sharpness" => self.look.sharpen = s.fsr2.sharpness,
                "fsr2.reactive_translucent" => {
                    self.extra.reactive_translucent = s.fsr2.reactive_translucent;
                }
                "fsr2.jitter_phases" => self.look.jitter_phases = s.fsr2.jitter_phases,
                "fsr2.dither" => self.look.dither = s.fsr2.dither,
                "light_cap" => self.light_cap = s.light_cap,
                "probe_spacing" => self.light.probe_spacing = s.probe_spacing,
                "missing_light" => self.bake.missing_light = s.missing_light,
                "bake.slice" => self.bake.slice = s.bake.slice,
                "bake.coarse_samples" => self.bake.coarse = s.bake.coarse_samples,
                "bake.near" => self.bake.near = s.bake.near,
                "bake.full_first" => self.bake.full_first = Some(s.bake.full_first),
                "bake.reach" => self.bake.reach = s.bake.reach,
                "bake.dig_reach" => self.bake.dig_reach = s.bake.dig_reach,
                "bake.tiers" => self.bake.tiers = s.bake.tiers,
                "bake_thread" => self.bake.thread = Some(s.bake_thread),
                "build.mirror_budget_bytes" => {
                    self.mirror_budget = Some(s.build.mirror_budget_bytes);
                }
                "build.record_chunks" => self.extra.record_chunks = Some(s.build.record_chunks),
                "build.light_samples" => self.extra.light_samples = s.build.light_samples,
                "build.light_chunk_cap" => self.extra.light_chunk_cap = s.build.light_chunk_cap,
                "build.light_radius" => self.light.radius = Some(s.build.light_radius),
                "build.light_sync_samples" => {
                    self.extra.light_sync_samples = s.build.light_sync_samples;
                }
                "build.sync_budget_bytes" => {
                    self.extra.sync_budget_bytes = s.build.sync_budget_bytes;
                }
                "build.sync_budget_time" => self.sync_time = s.build.sync_budget_time,
                "build.residency" => {
                    self.residency = s.build.residency;
                    given.residency = true;
                }
                "build.workers" => self.workers = s.build.workers,
                "build.far_draw" => given.far_field = Some(s.build.far_draw),
                "output_hint" => self.output_hint = s.output_hint,
                "mark_colors" => self.extra.mark_colors = s.mark_colors,
                "bloom_levels" => self.look.bloom.levels = s.bloom_levels,
                "bloom_threshold" => self.look.bloom.threshold = s.bloom_threshold,
                "bloom_knee" => self.look.bloom.knee = s.bloom_knee,
                "bloom_strength" => self.look.bloom.strength = s.bloom_strength,
                "aerial" => self.look.aerial = s.aerial,
                "water_reflection" => self.look.water_reflection = s.water_reflection,
                "water_foam" => {
                    self.look.water_foam = s.water_foam;
                    given.water_foam = true;
                }
                "water_caustics" => self.look.water_caustics = s.water_caustics,
                "volumetrics" => self.look.volumetrics = s.volumetrics,
                "clouds" => self.look.clouds = s.clouds,
                "weather" => self.look.weather = s.weather,
                "grass" => self.look.grass = s.grass,
                "foliage_detail" => self.look.foliage_detail = s.foliage_detail,
                "wind.direction_deg" => self.look.wind.direction_deg = s.wind.direction_deg,
                "wind.strength" => self.look.wind.strength = s.wind.strength,
                "wind.gust_scale_m" => self.look.wind.gust_scale_m = s.wind.gust_scale_m,
                "wind.gust_speed" => self.look.wind.gust_speed = s.wind.gust_speed,
                _ => {}
            }
        }
    }

    /// `--render WxH`'s size; none without the flag or under `--render window`.
    pub(crate) fn render_fixed(&self) -> Option<[u32; 2]> {
        match self.render {
            Some(super::RenderSize::Fixed(s)) => Some(s),
            _ => None,
        }
    }

    /// The output size a window does not change, the window scaling the frame to it:
    /// `--render WxH`'s; none under `--render window`; without the flag the portable
    /// profile's hint (it renders at 720p in a window too, so the slow adapter draws the
    /// pixels its frame line names), none for the other profiles (they draw at the window's).
    pub(crate) fn fixed_output(&self) -> Option<[u32; 2]> {
        match self.render {
            Some(super::RenderSize::Fixed(s)) => Some(s),
            Some(super::RenderSize::Window) => None,
            None => self
                .output_hint
                .filter(|_| self.profile == Profile::Portable),
        }
    }

    /// The frame's output size on a surface (a window, or a headless target) of `surface`.
    pub(crate) fn output_size(&self, surface: [u32; 2]) -> [u32; 2] {
        self.fixed_output().unwrap_or(surface)
    }

    /// The size the window opens at, or the headless target's: `--render WxH`'s, else the
    /// profile's hint, else 1280 x 720.
    pub(crate) fn surface_size(&self) -> [u32; 2] {
        self.render_fixed()
            .or(self.output_hint)
            .unwrap_or(DEFAULT_SURFACE)
    }

    /// The streamed mirror's budget unless `--mirror-budget` is given: the profile's.
    pub(crate) fn stream_mirror_budget(&self) -> u64 {
        RenderSettings::profile(self.profile)
            .build
            .mirror_budget_bytes
    }

    /// The fields the flags edited on top of the profile: those whose value differs from the
    /// profile's as the fly-through reads it (`--profile NAME` and no other flag).
    pub(crate) fn profile_edits(&self, now: &RenderSettings) -> Vec<&'static str> {
        self.profile_base().render_settings().changed_fields(now)
    }

    /// The arguments `profile` alone gives this run (`--profile NAME`, its source and session,
    /// no other flag): what [`Self::profile_edits`] counts against and what `settings reset`
    /// restores before re-applying CLI `Layer::Flag` overrides.
    pub(crate) fn profile_base_for(&self, profile: Profile) -> super::Args {
        let mut base = super::Args::defaults();
        base.seed_profile(profile);
        // The bake thread's mode unset is the session's (a window's or a headless run's), not
        // an edit.
        base.headless = self.headless;
        // The source's start values (the cave's ceiling and bound, an open sky's exposure
        // range, the showcase shot's exposure and light radius) are not edits, nor the far
        // field the profile draws where the source has a coarse path.
        base.mode = self.mode;
        base.shot = self.shot;
        base.ruins_shot = self.ruins_shot;
        base.beach_shot = self.beach_shot;
        base.mountain_shot = self.mountain_shot;
        base.notre_dame_shot = self.notre_dame_shot;
        base.specimens_shot = self.specimens_shot;
        base.nepal_shot = self.nepal_shot;
        (base.castle, base.vox_op) = (self.castle, self.vox_op);
        base.vox.clone_from(&self.vox);
        base.settle_source(false, false, false, false);
        base.far_draw = RenderSettings::profile(profile).build.far_draw && base.coarse_path();
        base
    }

    /// The arguments the profile alone gives this run (`--profile NAME`, its source and
    /// session, no other flag): what [`Self::profile_edits`] counts against, and the modes a
    /// notice names the profile's value from.
    pub(crate) fn profile_base(&self) -> super::Args {
        let mut base = self.profile_base_for(self.profile);
        // The hint is the profile's only under an explicit `--profile`; not an edit.
        base.output_hint = self.output_hint;
        base
    }

    /// The fields edited off the profile (`now` against [`Self::profile_edits`]'s base), but
    /// those `pending` a restart: the profile row's `+N` and the window's badge.
    pub(crate) fn off_profile(&self, now: &RenderSettings, pending: &[&str]) -> usize {
        self.profile_edits(now)
            .iter()
            .filter(|f| !pending.contains(f))
            .count()
    }

    /// The fields of `to` a running fly-through cannot take from the profile it cycled to
    /// against its settings `now`: those that differ, of the `Rebuild` class, but for
    /// [`FLYTHROUGH_REBUILD_FIELDS`]. A `Live` or `Settle` field that differs (a key's toggle,
    /// the lamp) is the run's own and waits for nothing.
    pub(crate) fn restart_fields(to: &RenderSettings, now: &RenderSettings) -> Vec<&'static str> {
        to.changed_fields(now)
            .into_iter()
            .filter(|f| {
                RenderSettings::class_of(f) == Some(svet_render::settings::ApplyClass::Rebuild)
                    && !FLYTHROUGH_REBUILD_FIELDS.contains(f)
            })
            .collect()
    }

    /// The HUD's profile row: `profile: portable`, or `profile: portable +2` with two fields
    /// edited, and `, restart for: build.residency` while the fields `pending` wait for a
    /// restart (they are not counted as edits).
    pub(crate) fn profile_row(&self, now: &RenderSettings, pending: &[&str]) -> String {
        let mut row = format!("profile: {}", self.profile.name());
        let n = self.off_profile(now, pending);
        if n > 0 {
            row.push_str(&format!(" +{n}"));
        }
        if !pending.is_empty() {
            row.push_str(&format!(", restart for: {}", pending.join(", ")));
        }
        row
    }

    /// The render settings the flags give, the scene's own values aside: a level's mirror
    /// budget follows its content, and its LOD rule and records its extent. With no flag they
    /// are the floor's but for the fly-through's own `build.record_chunks` (sized to the
    /// residency), `build.sync_budget_time` (`--sync-ms`, 6 ms) and `output_hint` (none: a
    /// window's size, or 1280 x 720 headless).
    pub fn render_settings(&self) -> RenderSettings {
        let (kind, scale) = self.upscaler_settings(self.start_upscaler());
        let fsr2 = match self.upscaler_settings(crate::hud::UpscalerMode::Fsr2).0 {
            UpscalerKind::Fsr2(s) => s,
            _ => unreachable!("the FSR 2 mode runs FSR 2"),
        };
        let b = &self.bake;
        let mut s = RenderSettings {
            lighting: self.start_lighting(),
            look: self.start_look(),
            color: self.color_layers(),
            lod: svet_render::settings::LodSettings {
                r_full: self.lod_r_full(),
            },
            scale,
            upscaler: UpscalerChoice::of(&kind),
            fsr2,
            light_cap: self.light_cap,
            probe_spacing: self.light.probe_spacing,
            missing_light: b.missing_light,
            bake: QueueSettings {
                slice: b.slice,
                coarse_samples: b.coarse,
                near: b.near,
                full_first: self.full_first(),
                reach: b.reach,
                dig_reach: b.dig_reach,
                tiers: b.tiers,
            },
            bake_thread: self.bake_thread(),
            build: BuildSettings {
                mirror_budget_bytes: self
                    .mirror_budget
                    .unwrap_or_else(|| self.stream_mirror_budget()),
                record_chunks: self
                    .extra
                    .record_chunks
                    .unwrap_or_else(|| Some(crate::stream_record_chunks(self.residency))),
                light_samples: self.extra.light_samples,
                light_chunk_cap: self.extra.light_chunk_cap,
                light_radius: self.light.radius(),
                light_sync_samples: self.extra.light_sync_samples,
                sync_budget_bytes: self.extra.sync_budget_bytes,
                sync_budget_time: self.sync_time,
                residency: self.residency,
                workers: self.workers,
                far_draw: self.far_draw,
            },
            output_hint: self.render_fixed().or(self.output_hint),
            mark_colors: self.extra.mark_colors,
            bloom_levels: self.look.bloom.levels,
            bloom_threshold: self.look.bloom.threshold,
            bloom_knee: self.look.bloom.knee,
            bloom_strength: self.look.bloom.strength,
            aerial: self.look.aerial,
            water_reflection: self.look.water_reflection,
            water_foam: self.look.water_foam,
            water_caustics: self.look.water_caustics,
            volumetrics: self.look.volumetrics,
            clouds: self.look.clouds,
            weather: self.look.weather,
            grass: self.look.grass,
            foliage_detail: self.look.foliage_detail,
            wind: self.look.wind,
        };
        self.settings_layers.apply_file_under_flags(&mut s);
        s
    }
}

/// Full `--settings` output for `args`: config path header followed by the 62 layered rows.
pub fn settings_text(args: &Args) -> String {
    let mut out = format!(
        "# config: {} (profile: {} [{}])\n",
        args.config_target.label(),
        args.settings_layers.effective_profile().name(),
        args.settings_layers.profile_source().name(),
    );
    out.push_str(&settings_lines_with(
        &args.render_settings(),
        &args.settings_layers,
        args.voxel_size(),
    ));
    out
}

/// `--settings`' text: one line per field of `s`, its name, its apply class, its `[source]`
/// layer tag, its value, and optional metric `[metres]` annotation (ADR-0058, Plan 0073).
pub fn settings_lines(s: &RenderSettings) -> String {
    settings_lines_with(
        s,
        &crate::settings_file::Layers::default(),
        svet_world::World::DEFAULT_VOXEL_SIZE,
    )
}

/// `--settings`' text driven from [`crate::settings_file::FIELDS`], printing `[source]` from
/// `layers` and metric `[metres]` annotations at `voxel_size`.
pub fn settings_lines_with(
    s: &RenderSettings,
    layers: &crate::settings_file::Layers,
    voxel_size: f32,
) -> String {
    let width = crate::settings_file::FIELDS
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(0);
    let profile = layers.effective_profile();
    crate::settings_file::FIELDS
        .iter()
        .zip(s.table())
        .map(|(row, (_, class, value))| {
            let src = format!("[{}]", layers.source_of(row.name).name());
            match row.meters_text(s, profile, voxel_size) {
                Some(m) => format!(
                    "{:<width$}  {:7}  {:9}  {value}  [{m}]\n",
                    row.name,
                    class.name(),
                    src
                ),
                None => format!(
                    "{:<width$}  {:7}  {:9}  {value}\n",
                    row.name,
                    class.name(),
                    src
                ),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_args_from;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().copied().map(String::from).collect()
    }

    /// `--settings` prints one line per field: its name, its class, `[source]` and its value.
    #[test]
    fn the_settings_flag_prints_a_line_per_field() {
        let a = parse_args_from(argv(&["--settings"])).expect("--settings parses");
        assert!(a.settings);
        let text = settings_lines(&a.render_settings());
        assert_eq!(text.lines().count(), RenderSettings::FIELDS.len());
        for (line, (name, class)) in text.lines().zip(RenderSettings::FIELDS) {
            let words: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(
                (words[0], words[1], words[2]),
                (*name, class.name(), "[profile]"),
                "{line}"
            );
            assert!(words.len() > 3, "{line} has no value");
        }
    }

    /// The fly-through's own values over a profile's: the records sized to the residency,
    /// the key light's penumbra ([`crate::DEFAULT_PENUMBRA`]), the bake thread on (a window's
    /// default; every profile's is off), the streamed mirror's sync at 6 ms a frame (ADR-0089;
    /// every profile's is none) and no output hint without `--profile`.
    fn fly_through(p: Profile, hint: bool) -> RenderSettings {
        let mut s = RenderSettings::profile(p);
        s.lighting.lamp = false;
        s.bake_thread = true;
        s.build.sync_budget_time = Some(std::time::Duration::from_millis(6));
        s.build.record_chunks = Some(crate::stream_record_chunks(s.build.residency));
        // The cave has no coarse path: no far field whatever the profile.
        s.build.far_draw = false;
        // Shore surf/swash foam defaults to 1.0 only on open sea (`--source beach`), 0.0 elsewhere.
        s.water_foam = 0.0;
        if !hint {
            s.output_hint = None;
        }
        s
    }

    /// With no flag the fly-through runs the floor (the library's default) but for its own
    /// records, output hint and headlamp (off); `--profile floor` takes the floor's hint too.
    #[test]
    fn no_flags_give_the_floor() {
        assert_eq!(
            RenderSettings::default(),
            RenderSettings::profile(Profile::Floor)
        );
        let none = parse_args_from(argv(&[])).expect("no flags parse");
        assert_eq!(none.render_settings(), fly_through(Profile::Floor, false));
        assert_eq!(
            none.profile_row(&none.render_settings(), &[]),
            "profile: floor"
        );
        let floor = parse_args_from(argv(&["--profile", "floor"])).expect("--profile parses");
        assert_eq!(floor.render_settings(), fly_through(Profile::Floor, true));
    }

    /// `--profile portable --translucent-layers 4` is the portable profile with 4 layers, one
    /// field edited; the flags after a profile edit it whatever their order.
    #[test]
    fn a_flag_edits_the_profile_on_top() {
        for argv_ in [
            &["--profile", "portable", "--translucent-layers", "4"][..],
            &["--translucent-layers", "4", "--profile", "portable"][..],
        ] {
            let a = parse_args_from(argv(argv_)).expect("parses");
            let mut want = fly_through(Profile::Portable, true);
            want.look.translucent_layers = 4;
            assert_eq!(a.render_settings(), want);
            assert_eq!(
                a.profile_row(&a.render_settings(), &[]),
                "profile: portable +1"
            );
        }
        let perf = parse_args_from(argv(&["--profile", "performance"])).expect("parses");
        assert_eq!(
            perf.render_settings(),
            fly_through(Profile::Performance, true)
        );
        let high = parse_args_from(argv(&["--profile", "high"])).expect("parses");
        assert_eq!(high.render_settings(), fly_through(Profile::High, true));
        assert_eq!(
            high.profile_row(&high.render_settings(), &[]),
            "profile: high"
        );
        let rich = parse_args_from(argv(&["--profile", "rich"])).expect("parses");
        assert_eq!(rich.render_settings(), fly_through(Profile::Rich, true));
        assert_eq!(
            rich.profile_row(&rich.render_settings(), &[]),
            "profile: rich"
        );
        let Err(e) = parse_args_from(argv(&["--profile", "fast"])) else {
            panic!("--profile fast parsed");
        };
        assert!(
            e.contains("floor, portable, performance, high or rich"),
            "{e}"
        );
    }

    /// `--settings --profile P` prints each profile's picks (`RenderSettings::PROFILE_PICKS`,
    /// the readings log's Phase 5 table), and the floor's value in every other field but the
    /// fly-through's own records.
    #[test]
    fn the_settings_flag_prints_each_profiles_picks() {
        let floor = settings_lines(&fly_through(Profile::Floor, true));
        for (i, p) in Profile::ALL.into_iter().enumerate() {
            let a = parse_args_from(argv(&["--settings", "--profile", p.name()])).expect("parses");
            let text = settings_lines(&a.render_settings());
            for (line, floor_line) in text.lines().zip(floor.lines()) {
                let name = line.split_whitespace().next().expect("a name");
                let after_src = line
                    .split_once(']')
                    .map(|(_, rest)| rest.trim())
                    .unwrap_or("");
                let value = match after_src.rsplit_once("  [") {
                    Some((v, _)) => Some(v.trim()),
                    None => Some(after_src),
                };
                match RenderSettings::PROFILE_PICKS
                    .iter()
                    .find(|(n, _)| *n == name)
                {
                    // The fly-through draws the far field where its source has a coarse path;
                    // the cave has none.
                    Some(_) if name == "build.far_draw" => assert_eq!(value, Some("false")),
                    Some((_, picks)) => assert_eq!(value, Some(picks[i]), "{} {line}", p.name()),
                    // The fly-through sizes its records to the profile's residency.
                    None if name == "build.record_chunks" => {}
                    None => assert_eq!(line, floor_line, "{} differs from the floor", p.name()),
                }
            }
        }
    }

    /// The look row reads `bloom: 3` by default (the floor's form); the menu's `bloom` entry
    /// cycles off, 3, 5, so from `--bloom off` two flips read `bloom: 5`; `--bloom 7` is
    /// refused with the range in the message; a knob off its default is named after the count.
    #[test]
    fn the_bloom_row_follows_the_flag_and_the_menu() {
        use crate::hud::HudRow;
        let look = |a: &[&str]| {
            let a = parse_args_from(argv(a)).expect("parses");
            a.start_modes(0.0)
        };
        let row = look(&[]).row(HudRow::Look);
        assert!(row.contains(", bloom: 3"), "{row}");
        let mut m = look(&["--bloom", "off"]);
        assert!(m.row(HudRow::Look).contains(", bloom: off"));
        let entry = crate::toggles::TOGGLES
            .iter()
            .find(|t| t.name == "bloom")
            .expect("the bloom entry");
        let mut seen = Vec::new();
        for _ in 0..3 {
            (entry.flip)(&mut m, 0.0);
            seen.push(m.row(HudRow::Look));
        }
        assert!(seen[0].contains(", bloom: 3"), "{}", seen[0]);
        assert!(seen[1].contains(", bloom: 5"), "{}", seen[1]);
        assert!(seen[2].contains(", bloom: off"), "{}", seen[2]);
        assert_eq!((entry.get)(&m), "bloom: off");
        let Err(e) = parse_args_from(argv(&["--bloom", "7"])) else {
            panic!("--bloom 7 parsed");
        };
        assert!(e.contains("1 to 5"), "{e}");
        let a =
            parse_args_from(argv(&["--bloom", "4", "--bloom-strength", "0.12"])).expect("parses");
        let s = a.render_settings();
        assert_eq!((s.bloom_levels, s.bloom_strength), (4, 0.12));
        assert!(
            a.start_modes(0.0)
                .row(HudRow::Look)
                .contains(", bloom: 4, strength 0.12")
        );
        let rich = parse_args_from(argv(&["--profile", "rich"])).expect("parses");
        assert_eq!(rich.look.bloom.levels, 5);
    }

    /// `--volumetrics` follows the profile (`medium` on floor/high/performance, `low` on
    /// portable, `high` on rich), overrides any profile regardless of flag order, cycles in the
    /// Look menu, and shows its active tier in the window notice.
    #[test]
    fn the_volumetrics_flag_follows_the_profile_and_shows_in_the_window_notice() {
        use crate::hud::HudRow;
        use crate::test_support::{bare_run, carved_rock};
        use svet_render::VolumetricQuality;

        let floor = parse_args_from(argv(&[])).expect("parses");
        assert_eq!(
            floor.render_settings().volumetrics,
            VolumetricQuality::Medium
        );
        let portable = parse_args_from(argv(&["--profile", "portable"])).expect("parses");
        assert_eq!(
            portable.render_settings().volumetrics,
            VolumetricQuality::Low
        );
        let rich = parse_args_from(argv(&["--profile", "rich"])).expect("parses");
        assert_eq!(rich.render_settings().volumetrics, VolumetricQuality::High);

        for tier in VolumetricQuality::ALL {
            let args = parse_args_from(argv(&["--volumetrics", tier.name()])).expect("parses");
            assert_eq!(args.render_settings().volumetrics, tier);
            let mut run = bare_run(carved_rock());
            run.modes = args.start_modes(0.0);
            run.args = args;
            run.start = crate::now();
            run.write_banner();
            let want = format!(", volumetrics {}", tier.name());
            assert!(
                run.hud.banner.contains(&want),
                "window notice missing `{want}`: {}",
                run.hud.banner
            );
        }

        let mut modes = floor.start_modes(0.0);
        let entry = crate::toggles::TOGGLES
            .iter()
            .find(|t| t.name == "volumetrics")
            .expect("the volumetrics entry");
        (entry.flip)(&mut modes, 0.0);
        assert_eq!(modes.volumetrics, VolumetricQuality::High);
        assert!(modes.row(HudRow::Look).contains(", volumetrics high"));
        assert!(parse_args_from(argv(&["--volumetrics", "ultra"])).is_err());
    }

    /// In a window the portable profile renders at its hint, 1280 x 720, and the window
    /// scales it; the other profiles, and no profile, at the window's size; `--render WxH`
    /// fixes the output under any profile and `--render window` gives the portable profile
    /// the window's size. The window opens at the fixed size or the hint.
    #[test]
    fn the_output_follows_the_window_but_for_portable_and_render_overrides_both_ways() {
        let window = [2530, 1378];
        let out = |a: &[&str]| {
            let a = parse_args_from(argv(a)).expect("parses");
            (a.output_size(window), a.surface_size())
        };
        assert_eq!(out(&[]), (window, [1280, 720]), "no profile");
        for p in Profile::ALL {
            let hint = RenderSettings::profile(p).output_hint;
            let (output, surface) = out(&["--profile", p.name()]);
            let want = if p == Profile::Portable {
                [1280, 720]
            } else {
                window
            };
            assert_eq!(output, want, "{}", p.name());
            assert_eq!(surface, hint.unwrap_or([1280, 720]), "{}", p.name());
            assert_eq!(
                out(&["--profile", p.name(), "--render", "800x600"]),
                ([800, 600], [800, 600]),
                "{} with --render 800x600",
                p.name()
            );
            assert_eq!(
                out(&["--render", "window", "--profile", p.name()]).0,
                window,
                "{} with --render window",
                p.name()
            );
        }
        assert!(parse_args_from(argv(&["--render", "wide"])).is_err());
    }

    /// A plain start of every source, under every profile, each shot of the sources with
    /// shots, in a window and headless, edits no field: the window shows no badge until a flag
    /// or a key moves one off the profile.
    #[test]
    fn a_plain_start_of_any_source_is_on_the_profile() {
        let shots = |m: crate::cli::RunMode| -> Vec<&'static str> {
            match m {
                crate::cli::RunMode::Showcase => crate::showcase::SHOTS.map(|s| s.name).to_vec(),
                crate::cli::RunMode::Ruins => ruins::SHOT_NAMES.to_vec(),
                crate::cli::RunMode::Beach => atoll::SHOT_NAMES.to_vec(),
                crate::cli::RunMode::Mountains => terrain::MOUNTAIN_SHOT_NAMES.to_vec(),
                crate::cli::RunMode::NotreDame => ::notre_dame::SHOT_NAMES.to_vec(),
                crate::cli::RunMode::Specimens => flora::SHOT_NAMES.to_vec(),
                crate::cli::RunMode::Nepal => nepal::SHOT_NAMES.to_vec(),
                _ => vec![],
            }
        };
        for m in crate::cli::SOURCES {
            let src = m.source_name().expect("a source has a name");
            let mut runs: Vec<Vec<&str>> = vec![vec!["--source", src]];
            runs.extend(
                shots(m)
                    .into_iter()
                    .map(|s| vec!["--source", src, "--shot", s]),
            );
            for run in runs {
                for profile in std::iter::once(None).chain(Profile::ALL.map(Some)) {
                    for headless in [false, true] {
                        let mut v = run.clone();
                        if let Some(p) = profile {
                            v.extend(["--profile", p.name()]);
                        }
                        if headless {
                            v.push("--headless");
                        }
                        let a = parse_args_from(argv(&v)).expect("parses");
                        let now = a.render_settings();
                        assert_eq!(a.profile_edits(&now), Vec::<&str>::new(), "{v:?}");
                        assert_eq!(a.off_profile(&now, &[]), 0, "{v:?}");
                    }
                }
            }
        }
    }
}
