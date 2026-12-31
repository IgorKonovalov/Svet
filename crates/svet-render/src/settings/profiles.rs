//! Named quality profiles ([`Profile`]), setter tables, diffing and [`SettingsChange`]
//! extracted from `settings.rs` (ADR-0055).

use crate::frame::MAX_LIGHTS;

use super::*;

/// A named quality profile (ADR-0055): a starting value of [`RenderSettings`] the consumer
/// picks and may edit. The engine never picks one by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// The floor class at 1080p output (`docs/nfr.md` section 1): the fly-through's look.
    #[default]
    Floor,
    /// The portable class at 720p output: fewer translucent layers and lights, no lamp
    /// bounce, a smaller residency and a halved bake slice.
    Portable,
    /// A fast machine past 60 fps: the floor at internal scale 2.
    Performance,
    /// A capable GPU at 1080p output: the floor with FSR 2 at internal scale 1. Not for the
    /// slow adapter (`docs/nfr.md` section 1).
    High,
    /// The rich forms of the look features (ADR-0090) over the floor, held to its own budget on
    /// the RTX 3080 Laptop (`docs/nfr.md` section 2): the floor's values except in
    /// [`RenderSettings::RICH_FIELDS`].
    Rich,
}

crate::frame::named_enum!(Profile {
    Floor => "floor",
    Portable => "portable",
    Performance => "performance",
    High => "high",
    Rich => "rich",
});

/// The far normal's band every profile holds, in pixels a voxel (ADR-0082: window W1's pick, a
/// part of the calm light by default).
pub(crate) const DEFAULT_FAR_NORMAL: [f32; 2] = [4.0, 8.0];

/// Bytes the fly-through's streamed mirror reserves for the floor's residency of 16 chunks
/// full ([`crate::gpu_world::DEFAULT_BUDGET_BYTES`]).
const FLOOR_MIRROR_BYTES: u64 = crate::gpu_world::DEFAULT_BUDGET_BYTES;

impl RenderSettings {
    /// `p`'s settings. Every profile keeps the floor's image-stability choices (the far
    /// normal, the shadow walk, the filter, the temporal and FSR 2's settings).
    ///
    /// | field | Floor | Portable | Performance | High | Rich |
    /// |---|---|---|---|---|---|
    /// | `output_hint` | 1920 x 1080 | 1280 x 720 | none | 1920 x 1080 | 1920 x 1080 |
    /// | `scale` | 2 | 2 | 2 | 1 | 2 |
    /// | `upscaler` | FSR 2 | FSR 2 | FSR 2 | FSR 2 | FSR 2 |
    /// | `look.translucent_layers` | 4 | 2 | 4 | 4 | 4 |
    /// | `light_cap` | 16 | 4 | 16 | 16 | 16 |
    /// | `lighting.lamp_bounce` | on | off | on | on | on |
    /// | `build.residency` | 16, 24, 1 | 12, 18, 1 | 16, 24, 1 | 16, 24, 1 | 16, 24, 1 |
    /// | `build.far_draw` | on | on | on | on | on |
    /// | `lod.r_full` | 16 | 12 | 16 | 16 | 16 |
    /// | `build.mirror_budget_bytes` | 3 GiB | 3 GiB x (12 / 16)^3 | 3 GiB | 3 GiB | 3 GiB |
    /// | `bake.slice` | 1.5, 1.0, 3.0 ms | 6.0, 1.0, 3.0 ms | 1.5, 1.0, 3.0 ms | 1.5, 1.0, 3.0 ms | 1.5, 1.0, 3.0 ms |
    /// | `bake.tiers` | 4096, 1024, 256 | 1024, 256, 256 | 4096, 1024, 256 | 4096, 1024, 256 | 4096, 1024, 256 |
    /// | `color.ao_ramp` | off | off | off | off | on |
    /// | `bloom_levels` | 3 | 0 | 3 | 3 | 5 |
    ///
    /// Every profile draws the colour's floor form, the speckle and the drift over cells of
    /// [`crate::settings::DRIFT_CELL_M`] (ADR-0090; the owner's picks of Plan 0112 Phase 5): the layers
    /// draw only on the materials a consumer gives a colour row
    /// ([`crate::Frame::set_material_colors`]), so with none set the image is the albedo's.
    pub fn profile(p: Profile) -> Self {
        let floor = Self {
            lighting: Lighting::default(),
            look: LookSettings {
                far_normal: DEFAULT_FAR_NORMAL,
                ..LookSettings::default()
            },
            color: crate::settings::ColorLayers {
                speckle: true,
                drift: true,
                ..crate::settings::ColorLayers::default()
            },
            lod: LodSettings::default(),
            scale: RenderScale::Two,
            upscaler: UpscalerChoice::Fsr2,
            fsr2: Fsr2Settings {
                sharpness: 0.5,
                ..Fsr2Settings::default()
            },
            light_cap: MAX_LIGHTS as u32,
            probe_spacing: crate::probes::DEFAULT_PROBE_SPACING,
            missing_light: MissingLight::default(),
            bake: QueueSettings::default(),
            bake_thread: false,
            build: BuildSettings {
                mirror_budget_bytes: FLOOR_MIRROR_BYTES,
                sync_budget_bytes: 2 << 20,
                // The far field in every profile (ADR-0095); the caller sizes its levels
                // (two at Portable in the fly-through) and draws it where its source has a
                // coarse path.
                far_draw: true,
                ..BuildSettings::default()
            },
            output_hint: Some([1920, 1080]),
            bloom_levels: 3,
            bloom_threshold: crate::frame::DEFAULT_BLOOM_THRESHOLD,
            bloom_knee: crate::frame::DEFAULT_BLOOM_KNEE,
            bloom_strength: crate::frame::DEFAULT_BLOOM_STRENGTH,
            aerial: true,
            water_reflection: WaterReflection::CoarseTrace,
            water_foam: 1.0,
            water_caustics: 1.0,
            volumetrics: VolumetricQuality::Medium,
            clouds: CloudQuality::Medium,
            weather: WeatherQuality::Medium,
            grass: Grass::On,
            foliage_detail: FoliageDetail::Vines,
            wind: Wind::default(),
        };
        match p {
            Profile::Floor => floor,
            Profile::Portable => {
                let residency = svet_world::stream::Residency {
                    r_full: 12,
                    r_lod: 18,
                    hysteresis: 1,
                    clip: None,
                };
                let mut s = floor;
                s.output_hint = Some([1280, 720]);
                s.bloom_levels = 0;
                s.water_reflection = WaterReflection::Sky;
                s.volumetrics = VolumetricQuality::Low;
                s.clouds = CloudQuality::Low;
                s.weather = WeatherQuality::Low;
                s.grass = Grass::Off;
                s.foliage_detail = FoliageDetail::Off;
                s.look.translucent_layers = 2;
                s.light_cap = 4;
                s.lighting.lamp_bounce = false;
                s.build.residency = residency;
                s.lod.r_full = residency.r_full;
                s.build.mirror_budget_bytes = FLOOR_MIRROR_BYTES / 64 * 27;
                s.bake.tiers = [1024, 256, 256];
                s.bake.slice = crate::bake::Slice {
                    waiting_ms: 6.0,
                    ..crate::bake::DEFAULT_SLICE
                };
                s
            }
            Profile::Performance => Self {
                scale: RenderScale::Two,
                output_hint: None,
                foliage_detail: FoliageDetail::Off,
                ..floor
            },
            Profile::High => Self {
                scale: RenderScale::One,
                ..floor
            },
            Profile::Rich => {
                let mut s = floor;
                s.color.ao_ramp = true;
                s.bloom_levels = 5;
                s.water_reflection = WaterReflection::FullTrace;
                s.volumetrics = VolumetricQuality::High;
                s.clouds = CloudQuality::High;
                s.weather = WeatherQuality::High;
                s.foliage_detail = FoliageDetail::RichVines;
                s
            }
        }
    }

    /// Disables sky-dependent outdoor surface passes (`aerial`, `grass`, `foliage_detail` and
    /// `build.far_draw`) for enclosed sky-less scenes while keeping every other setting
    /// (including `volumetrics` for local [`crate::MediaVolume`] emitters) unchanged.
    pub fn without_sky(mut self) -> Self {
        self.aerial = false;
        self.grass = Grass::Off;
        self.foliage_detail = FoliageDetail::Off;
        self.build.far_draw = false;
        self
    }

    /// `p`'s settings configured for an enclosed sky-less scene (`Self::profile(p).without_sky()`).
    pub fn enclosed(p: Profile) -> Self {
        Self::profile(p).without_sky()
    }

    /// Each `set_*` of the crate (public or behind [`crate::Frame::apply_settings`]) that sets a field, and the fields it sets: a name, or a
    /// group's prefix ending in a dot.
    pub const SETTERS: &'static [(&'static str, &'static [&'static str])] = &[
        ("set_lighting", &["lighting."]),
        ("set_look", &["look."]),
        ("set_color", &["color."]),
        ("set_lod", &["lod."]),
        ("set_upscaler_kind", &["upscaler", "fsr2."]),
        ("set_light_cap", &["light_cap"]),
        ("set_probe_spacing", &["probe_spacing"]),
        ("set_missing_light", &["missing_light"]),
        ("set_bake_slice", &["bake.slice"]),
        (
            "set_bake_coarse",
            &["bake.coarse_samples", "bake.near", "bake.full_first"],
        ),
        ("set_bake_full_first", &["bake.full_first"]),
        ("set_bake_reach", &["bake.reach"]),
        ("set_bake_dig_reach", &["bake.dig_reach"]),
        ("set_bake_tiers", &["bake.tiers"]),
        ("set_bake_thread", &["bake_thread"]),
        ("set_far_field", &["build.far_draw"]),
        ("set_sync_budget_time", &["build.sync_budget_time"]),
        ("set_bloom_levels", &["bloom_levels"]),
        ("set_bloom_threshold", &["bloom_threshold"]),
        ("set_bloom_knee", &["bloom_knee"]),
        ("set_bloom_strength", &["bloom_strength"]),
        ("set_aerial", &["aerial"]),
        ("set_water_reflection", &["water_reflection"]),
        ("set_water_foam", &["water_foam"]),
        ("set_water_caustics", &["water_caustics"]),
        ("set_volumetrics", &["volumetrics"]),
        ("set_clouds_quality", &["clouds"]),
        ("set_weather_quality", &["weather"]),
        ("set_grass", &["grass"]),
        ("set_foliage_detail", &["foliage_detail"]),
        (
            "set_wind",
            &[
                "wind.direction_deg",
                "wind.strength",
                "wind.gust_scale_m",
                "wind.gust_speed",
            ],
        ),
    ];

    /// Each `pub fn set_*` of the crate that is not a setting, and why.
    pub const NOT_SETTINGS: &'static [(&'static str, &'static str)] = &[
        ("set_dt", "a per-frame input: the frame's step in seconds"),
        (
            "set_drag_sprite",
            "a per-frame HUD input: optional pixel-positioned floating atlas tile (ADR-0140)",
        ),
        (
            "set_packing",
            "where the mirror's new records are packed (ImageHook's switch, ADR-0056): the \
             mirror's bytes are the same under either, so the image does not depend on it",
        ),
        (
            "set_bake_queue",
            "the route a caller's write to the live queue's books takes (a rig's order or rule \
             switch); the bake knobs that are settings have setters of their own",
        ),
        (
            "set_apply_cap",
            "a reading's knob: the bytes a frame applies of the bake thread's write lists, read \
             against the bake's production (Plan 0111 Phase 6e'); lockstep applies every list \
             the frame it is made",
        ),
        (
            "set_pipeline_cache",
            "a test hook: the pipeline cache the test devices build through",
        ),
        (
            "set_sky",
            "a per-frame input: the game's sky, its bodies moved by the game's clock",
        ),
        (
            "set_night",
            "a per-frame input: night-sky celestial frame, twinkle clock, Milky Way and moon look (ADR-0032)",
        ),
        (
            "set_star_catalog",
            "a per-world data input: the consumer's cube-binned star catalogue (ADR-0032)",
        ),
        (
            "set_sky_bodies",
            "a per-frame input: consumer-supplied sky bodies (planets, comets, meteors; ADR-0032)",
        ),
        (
            "set_night_tint",
            "a per-frame input: luminance-preserving Purkinje scotopic night tint (ADR-0032)",
        ),
        (
            "set_moon_map",
            "a per-world data input: mipmapped orthographic lunar albedo-height map (ADR-0148)",
        ),
        (
            "set_liquid",
            "a per-frame input: the metric Gerstner wave field driven by the app clock (ADR-0029)",
        ),
        (
            "set_media",
            "a per-frame input: bounded local participating-media emitters (ADR-0133)",
        ),
        (
            "set_clouds",
            "a per-frame input: volumetric cloud and cirrus parameters (ADR-0030)",
        ),
        (
            "set_weather",
            "a per-frame input: cosmetic client weather state (ADR-0031)",
        ),
        (
            "set_weather_zones",
            "a per-frame input: bounded subterranean WeatherZone micro-climates (ADR-0134)",
        ),
        (
            "set_grass_materials",
            "a per-world input: host MaterialIds that sprout cosmetic sub-voxel grass (ADR-0129)",
        ),
        (
            "set_foliage_materials",
            "a per-world input: host MaterialIds for sub-voxel canopy fringes and hanging vines (ADR-0129, Plan 0174)",
        ),
        (
            "set_grass_ring_radius_m",
            "debug tuning hook: outer sub-voxel ring radius in metres (ADR-0129, Plan 0127)",
        ),
        (
            "set_target",
            "Weather's own method: sets the target meteorological state",
        ),
        (
            "set_state_immediate",
            "Weather's own method: snaps instantaneous meteorological state",
        ),
        (
            "set_moisture",
            "Weather's own method: sets multi-rate surface moisture reservoirs",
        ),
        (
            "set_cycle",
            "Weather's own method: configures the autonomous weather cycle",
        ),
        (
            "set_storm_front",
            "Weather's own method: attaches or clears a moving Z-up StormFront (ADR-0134)",
        ),
        (
            "set_front_observer_xy_m",
            "Weather's own method: sets horizontal Z-up observer coordinates sampled by StormFront",
        ),
        (
            "set_rainbow",
            "Weather's own method: sets antisolar primary rainbow intensity floor",
        ),
        (
            "set_tick",
            "Weather's own method: seeks integer simulation tick for deterministic StormFront replay",
        ),
        (
            "set_whole_frame",
            "PassTimer's own method: toggles 2-timestamp whole-frame timing vs per-pass breakdown (Plan 0218 Phase 3)",
        ),
        (
            "set_clouds_every_pixel",
            "a test hook (svet_render::debug): forces 1x1 primary cloud marching",
        ),
        (
            "set_entity_mirror",
            "swaps the frame's entity mirror; pool sizing is an EntityMirror::new creation argument",
        ),
        (
            "set_forced_level",
            "a test hook (svet_render::debug): walks every LOD-only chunk at one mip level",
        ),
        (
            "set_probe_axis",
            "a test hook (svet_render::debug): fixes the probe volume's side instead of following lamp_reach",
        ),
        (
            "set_metering",
            "a test hook: how the exposure pass weights the meter under a manual exposure; auto exposure uses AutoExposure::metering",
        ),
        (
            "set_sky_multiscatter",
            "a test hook: the sky-view LUT without its multiple-scattering term",
        ),
        (
            "set_aerial_brute_force",
            "a test hook: the aerial term integrated per pixel, the volume's reference",
        ),
        (
            "set_far_levels_view",
            "a debug view: the far field's hits tinted by their level, the window's `levels` \
             view of the far field's menu cycle",
        ),
        (
            "set_far_raster_all_faces",
            "a test hook: the far raster draws every direction of a chunk, the control of the \
             facing draws' equality test",
        ),
        (
            "set_far_seam",
            "a reading and test hook: the far field's dissolve widths, the band and the ramp, \
             against their constants",
        ),
        (
            "set_frame_index",
            "a per-frame input: the frame index the noise seeds with",
        ),
        (
            "set_focus",
            "a per-frame input: the mirror's focus, the camera's chunk",
        ),
        (
            "set_far",
            "a per-frame input: the far field's levels and the live switch distances",
        ),
        (
            "set_lights",
            "a per-frame input: the consumer's list of lights",
        ),
        (
            "set_entities",
            "a per-frame input: the entities drawn, on the frame and the entity mirror",
        ),
        (
            "set_marks",
            "a per-frame input: the entities marked, on the entity mirror",
        ),
        (
            "set_ghosts",
            "a per-frame input: semi-transparent placement ghosts, on the entity mirror",
        ),
        (
            "set_variants",
            "a per-frame input: each entity's active variant index, on the entity mirror",
        ),
        (
            "set_entity_displays",
            "a per-frame input: the entities drawn by display poses, on the frame and the entity mirror",
        ),
        (
            "set_emission_scale",
            "a per-frame input: an emitter's current scale (the world's look, not the renderer's)",
        ),
        (
            "set_emission_scales",
            "a per-frame input: as set_emission_scale, with the probes' scale",
        ),
        (
            "set_sizes",
            "the consumer's output size (its window); the scale field sets the internal size through it",
        ),
        (
            "set_composite_capture",
            "a test and tool hook: copies the composite's image",
        ),
        (
            "set_count_store",
            "a reading hook: counts the store's reads for the HUD and readings",
        ),
        (
            "set_material_styles",
            "a per-material input: the consumer's render-side style of each material (SHADOW_AS_BRICK, SHADOW_ABSORB, SMOOTH_NORMAL)",
        ),
        (
            "set_material_colors",
            "a per-material input: the consumer's colour row of each material (crate::color); \
             the layers drawn are the colour field's",
        ),
        (
            "set_light_hooks",
            "a reading hook: takes the key light or the history's material and normal tests out",
        ),
        (
            "set_bypass",
            "a test hook on Fsr2: skips its passes at equal sizes",
        ),
        (
            "set_debug",
            "a test hook on Fsr2: writes its history weight",
        ),
        (
            "set_bloom_karis",
            "a test hook: the bloom's threshold pass without its Karis average",
        ),
        (
            "set_tone_input",
            "a test hook: an image copied over the tone pass's input",
        ),
        (
            "set_debug_stages",
            "a reading hook on Fsr2: writes its accumulate stage code for the weight",
        ),
        (
            "set_sync_clock",
            "a test hook on GpuWorld: the clock its time budget reads",
        ),
        (
            "set_reach_mode",
            "BakeQueue's own method, which crate::LightStoreMut::set_bake_reach calls",
        ),
        (
            "set_origin",
            "ProbeVolume's own method, a test hook: pins the volume's origin",
        ),
        (
            "set_updates",
            "ProbeVolume's own method, a test hook: the probe passes' switches",
        ),
        ("set_text", "HudOverlay's own method: the overlay's text"),
        ("set_lines", "HudOverlay's own method: the overlay's lines"),
        (
            "set_scale",
            "HudOverlay's own method: the overlay's glyph scale",
        ),
        (
            "set_lines_over",
            "HudOverlay's own method: the overlay's lines over a dimmed box",
        ),
        (
            "set_tile",
            "HudOverlay's own method: an image tile of the overlay",
        ),
        (
            "set_lines_painted",
            "HudOverlay's own method: the overlay's lines, spans and tiles",
        ),
        (
            "set_rows",
            "HudOverlay's own method: the overlay's coloured rows",
        ),
        (
            "set_samples",
            "HudOverlay's own method: the overlay's graph samples",
        ),
        (
            "set_pick",
            "HudOverlay's own method: the graph's picked sample",
        ),
    ];

    /// `self` as a frame applies it: under [`UpscalerChoice::Off`] the scale is 1 (the frame
    /// renders at its output size), the other fields as they are.
    pub fn clamped(&self) -> Self {
        let mut s = self.clone();
        if s.upscaler == UpscalerChoice::Off {
            s.scale = RenderScale::One;
        }
        s.water_foam = if s.water_foam.is_finite() {
            s.water_foam.clamp(0.0, 2.0)
        } else {
            1.0
        };
        s.water_caustics = if s.water_caustics.is_finite() {
            s.water_caustics.clamp(0.0, 2.0)
        } else {
            1.0
        };
        s.wind = s.wind.clamped();
        s
    }

    /// The class of the field `name` names, `None` for no field.
    pub fn class_of(name: &str) -> Option<ApplyClass> {
        Self::FIELDS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|&(_, c)| c)
    }

    /// One row per [`RenderSettings::FIELDS`] entry, in its order: the field's name, its class
    /// and its value as `Debug` prints it on one line.
    pub fn table(&self) -> Vec<(&'static str, ApplyClass, String)> {
        let values = self.values();
        Self::FIELDS
            .iter()
            .map(|&(name, class)| {
                let v = values
                    .iter()
                    .find(|(n, _)| n == name)
                    .map_or_else(String::new, |(_, v)| v.clone());
                (name, class, v)
            })
            .collect()
    }

    /// The fields whose values differ between `self` and `other`, in
    /// [`RenderSettings::FIELDS`]' order.
    pub fn changed_fields(&self, other: &Self) -> Vec<&'static str> {
        let (a, b) = (self.values(), other.values());
        Self::FIELDS
            .iter()
            .map(|&(name, _)| name)
            .filter(|name| {
                let find = |vs: &[(String, String)]| {
                    vs.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
                };
                find(&a) != find(&b)
            })
            .collect()
    }

    /// Each field's value: the leaves of the pretty `Debug` text, stopped at the
    /// [`RenderSettings::FIELDS`] names.
    fn values(&self) -> Vec<(String, String)> {
        let names: Vec<&str> = Self::FIELDS.iter().map(|&(n, _)| n).collect();
        debug_leaves(&format!("{self:#?}"), &names)
    }
}

/// The leaves of a pretty (`{:#?}`) `Debug` text with their values on one line: every `name:
/// value` line, its name dotted under the structs that hold it. A value that opens a struct
/// (`Name {`) is descended into unless its dotted name is in `stops`; one that opens a tuple, an
/// `Option` or an array (`(`, `[`) is a leaf whose value runs to the matching close.
pub(crate) fn debug_leaves(text: &str, stops: &[&str]) -> Vec<(String, String)> {
    let mut path: Vec<String> = Vec::new();
    let mut leaves: Vec<(String, String)> = Vec::new();
    // Open brackets of the leaf whose value spans lines, and the struct depth of the open
    // lines descended into.
    let mut open = 0i32;
    for line in text.lines() {
        let t = line.trim();
        let delta = t.chars().fold(0i32, |d, c| match c {
            '{' | '(' | '[' => d + 1,
            '}' | ')' | ']' => d - 1,
            _ => d,
        });
        if open > 0 {
            let v = &mut leaves.last_mut().expect("an open leaf").1;
            v.push(' ');
            v.push_str(t);
            open += delta;
            continue;
        }
        let Some((name, value)) = t.split_once(": ") else {
            if t.starts_with('}') {
                path.pop();
            }
            continue;
        };
        let full = if path.is_empty() {
            name.to_string()
        } else {
            format!("{}.{name}", path.join("."))
        };
        if value.ends_with('{') && !stops.contains(&full.as_str()) {
            path.push(name.to_string());
            continue;
        }
        leaves.push((full, value.to_string()));
        open = delta.max(0);
    }
    for (_, v) in &mut leaves {
        let tidy = v
            .replace("( ", "(")
            .replace("[ ", "[")
            .replace(", )", ")")
            .replace(", ]", "]")
            .replace(", }", " }");
        *v = tidy.trim_end_matches(',').to_string();
    }
    leaves
}

/// What [`crate::Frame::apply_settings`] did with each changed field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsChange {
    /// `Live` fields applied.
    pub live: Vec<&'static str>,
    /// `Settle` fields applied: the history restarted.
    pub settled: Vec<&'static str>,
    /// `Rebuild` fields left: the caller recreates what they need, then calls
    /// [`crate::Frame::built_with`].
    pub rebuild: Vec<&'static str>,
}

impl SettingsChange {
    /// Whether no field changed.
    pub fn is_empty(&self) -> bool {
        self.live.is_empty() && self.settled.is_empty() && self.rebuild.is_empty()
    }
}
