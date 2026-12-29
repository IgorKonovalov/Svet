//! The render settings (ADR-0055): one plain struct holding every setting of the frame and the
//! mirror by value, the apply class of each of its fields ([`RenderSettings::FIELDS`]), and
//! what applying a value changed ([`SettingsChange`]). [`crate::Frame::settings`] reads a
//! frame's settings back and [`crate::Frame::apply_settings`] applies them through the frame's
//! setters.

//!
//! The module holds [`RenderSettings`]'s field types too: the lighting, the look, the colour
//! layers, the upscaler, the shadows and the bake's knobs. [`RenderSettings`] and [`Profile`]
//! are also at the crate's root.

pub use self::fields::*;

use crate::bake::ReachMode;
use crate::frame::MAX_LIGHTS;
use crate::gpu_world::GpuWorldConfig;

/// When a changed field takes effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ApplyClass {
    /// From the next frame, with no visible change but the setting's own.
    Live,
    /// From the next frame, with the temporal history restarted: the image settles again.
    Settle,
    /// The caller recreates the mirror, the streamer or the frame;
    /// [`crate::Frame::apply_settings`] reports the field and leaves it.
    Rebuild,
}

impl ApplyClass {
    /// The lower-case name `--settings` prints.
    pub fn name(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Settle => "settle",
            Self::Rebuild => "rebuild",
        }
    }
}

/// Which upscaler a frame runs, without its tuning ([`RenderSettings::fsr2`] carries that).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpscalerChoice {
    /// No upscaler: the frame renders at its output size and the composite's image is the
    /// frame's ([`RenderSettings::scale`] applies as 1).
    #[default]
    Off,
    /// FSR 2.
    Fsr2,
}

impl UpscalerChoice {
    /// The [`UpscalerKind`] this choice runs with `fsr2`'s tuning.
    pub fn kind(self, fsr2: Fsr2Settings) -> UpscalerKind {
        match self {
            Self::Off => UpscalerKind::Off,
            Self::Fsr2 => UpscalerKind::Fsr2(fsr2),
        }
    }

    /// The choice `kind` makes.
    pub fn of(kind: &UpscalerKind) -> Self {
        match kind {
            UpscalerKind::Off => Self::Off,
            UpscalerKind::Fsr2(_) => Self::Fsr2,
        }
    }
}

/// The live queue's knobs ([`crate::bake::BakeQueue`]); each is `Live`. A frame keeps them while no
/// queue runs and hands them to the queue [`crate::LightStoreMut::start_bake_queue`] starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueueSettings {
    /// The slice a frame ([`crate::bake::Slice`], ADR-0080 rule 3): while a chunk in view
    /// waits, once none does, and the extra while a dig waits.
    pub slice: crate::bake::Slice,
    /// Samples a brick direction of the coarse pass, 0 for none.
    pub coarse_samples: u32,
    /// The chunks (Chebyshev) around the camera's past which a chunk's first block takes the
    /// coarse pass.
    pub near: i32,
    /// The full-first radius.
    pub full_first: Option<i32>,
    /// The reach mode.
    pub reach: ReachMode,
    /// Whether a dig that touched lit bricks re-bakes the chunks within the light radius.
    pub dig_reach: bool,
    /// The sample tiers a brick direction by band, near, mid and far (ADR-0080).
    pub tiers: [u32; 3],
}

impl Default for QueueSettings {
    /// The live queue's own defaults ([`crate::bake::BakeQueue::new`]).
    fn default() -> Self {
        Self {
            slice: crate::bake::DEFAULT_SLICE,
            coarse_samples: crate::bake::DEFAULT_COARSE_SAMPLES,
            near: crate::bake::DEFAULT_NEAR,
            full_first: Some(crate::bake::DEFAULT_NEAR),
            reach: ReachMode::default(),
            dig_reach: true,
            tiers: crate::bake::DEFAULT_TIERS,
        }
    }
}

/// The `Rebuild` group: what the mirror, the streamer or the entity pool is created with. A
/// frame applies none of it; the caller recreates what a change needs and then tells the frame
/// ([`crate::Frame::built_with`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuildSettings {
    /// The mirror's VRAM reservation ([`GpuWorldConfig::budget_bytes`]).
    pub mirror_budget_bytes: u64,
    /// Chunk records the mirror reserves ([`GpuWorldConfig::record_chunks`]).
    pub record_chunks: Option<u64>,
    /// Light samples the mirror's light-sample buffer holds ([`GpuWorldConfig::light_samples`]).
    pub light_samples: u32,
    /// Most light samples one chunk keeps ([`GpuWorldConfig::light_chunk_cap`]).
    pub light_chunk_cap: u32,
    /// Chunks around the focus whose emitters light the frame ([`GpuWorldConfig::light_radius`]).
    pub light_radius: i32,
    /// Light samples one sync writes ([`GpuWorldConfig::light_sync_samples`]).
    pub light_sync_samples: u32,
    /// Bytes a sync writes ([`GpuWorldConfig::sync_budget_bytes`]).
    pub sync_budget_bytes: u64,
    /// Time a sync spends ([`GpuWorldConfig::sync_budget_time`];
    /// [`crate::GpuWorld::set_sync_budget_time`]).
    pub sync_budget_time: Option<std::time::Duration>,
    /// The streamer's radii, for the caller's `svet_world::StreamConfig`.
    pub residency: svet_world::stream::Residency,
    /// The streamer's generation workers; `None` for the caller's own count.
    pub workers: Option<usize>,
    /// Whether the far field is drawn ([`crate::Frame::set_far_field`]).
    pub far_draw: bool,
}

impl Default for BuildSettings {
    /// [`GpuWorldConfig::new`]'s mirror, the default entity pool, residency 16/24/1.
    fn default() -> Self {
        let m = GpuWorldConfig::default();
        Self {
            mirror_budget_bytes: m.budget_bytes,
            record_chunks: m.record_chunks,
            light_samples: m.light_samples,
            light_chunk_cap: m.light_chunk_cap,
            light_radius: m.light_radius,
            light_sync_samples: m.light_sync_samples,
            sync_budget_bytes: m.sync_budget_bytes,
            sync_budget_time: m.sync_budget_time,
            far_draw: false,
            residency: svet_world::stream::Residency {
                r_full: 16,
                r_lod: 24,
                hysteresis: 1,
                clip: None,
            },
            workers: None,
        }
    }
}

impl From<&BuildSettings> for GpuWorldConfig {
    /// The mirror's configuration these settings build: their budgets, records and light
    /// samples over [`GpuWorldConfig::default`]'s window and shard cap. A caller sets
    /// `window` after (`GpuWorldConfig { window, ..GpuWorldConfig::from(&build) }`).
    fn from(build: &BuildSettings) -> Self {
        GpuWorldConfig {
            sync_budget_bytes: build.sync_budget_bytes,
            sync_budget_time: build.sync_budget_time,
            budget_bytes: build.mirror_budget_bytes,
            record_chunks: build.record_chunks,
            light_samples: build.light_samples,
            light_chunk_cap: build.light_chunk_cap,
            light_radius: build.light_radius,
            light_sync_samples: build.light_sync_samples,
            ..GpuWorldConfig::default()
        }
    }
}

/// Every setting of the frame and the mirror, by value (ADR-0055). [`RenderSettings::FIELDS`]
/// names each leaf and its [`ApplyClass`].
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSettings {
    /// The lighting; `Live`, but for
    /// [`Lighting::bake_pool_bytes`], which is `Rebuild` (the store is allocated once).
    pub lighting: Lighting,
    /// The surface look; `Live`, but for the view, which is
    /// `Settle` (it drops the upscaler's history).
    pub look: LookSettings,
    /// The colour layers drawn over the materials' albedo (ADR-0090); `Live`. The rows they read are a per-material input
    /// ([`crate::Frame::set_material_colors`]), not a setting.
    pub color: crate::settings::ColorLayers,
    /// The LOD rule; `Live`.
    pub lod: LodSettings,
    /// The output size over the internal size ([`crate::Frame::set_sizes`]); `Settle`. It
    /// applies under FSR 2 alone: with [`UpscalerChoice::Off`] the frame renders at its output
    /// size, so the scale applies as 1 and reads back as 1 ([`RenderSettings::clamped`]).
    pub scale: RenderScale,
    /// The upscaler; `Settle`.
    pub upscaler: UpscalerChoice,
    /// FSR 2's knobs (`UpscalerKind::Fsr2`); `Live` (a change of them keeps the history).
    pub fsr2: Fsr2Settings,
    /// Slots of the list of lights the frame shades, the headlamp's included, 1 to
    /// [`MAX_LIGHTS`]; `Live`.
    pub light_cap: u32,
    /// Voxels between the probe volume's probes; `Live`.
    pub probe_spacing: u32,
    /// What a cube face with no brick value reads;
    /// `Live`.
    pub missing_light: MissingLight,
    /// The live queue's knobs; `Live`.
    pub bake: QueueSettings,
    /// Whether the live queue's sliced steps run on the bake thread, off being lockstep
    /// (ADR-0083); `Live`, off in every profile.
    pub bake_thread: bool,
    /// The mirror's, the streamer's and the entity pool's creation values; `Rebuild`.
    pub build: BuildSettings,
    /// The output size the profile is stated at. The engine never applies it: the consumer
    /// picks its output (a headless one may take the hint, a windowed one its window's size).
    /// A profile's frame line and its sample tiers (the bands read the output's focal length,
    /// ADR-0080 rule 2) hold at the hint; a consumer that draws the Portable profile at a
    /// larger output gets neither. The fly-through holds Portable at its hint in a window and
    /// scales the frame up. `Rebuild`.
    pub output_hint: Option<[u32; 2]>,
    /// The colours a consumer marks entities with, the first and the second
    /// (ADR-0074); `Live`, the same in every profile.
    pub mark_colors: [[f32; 3]; 2],
    /// The bloom chain's level count, 0 (off) to [`crate::settings::MAX_BLOOM_LEVELS`]: its form, 3 the
    /// floor's and 5 the rich one (ADR-0096, ADR-0090);
    /// `Live`.
    pub bloom_levels: u32,
    /// The exposed luminance the bloom's soft knee is centred on; `Live`.
    pub bloom_threshold: f32,
    /// The knee's half width; `Live`.
    pub bloom_knee: f32,
    /// The halo's share of the thresholded energy;
    /// `Live`.
    pub bloom_strength: f32,
    /// The aerial perspective (ADR-0030): a hit's light through the air between it and the
    /// camera, read from a volume of the atmosphere built each frame, and the sky's media
    /// ([`crate::sky::Sky::haze`], [`crate::sky::Sky::mist`]) applied; `Live`. Every profile
    /// turns it on; a [`crate::Frame`] starts with it off, so a frame renders as without it.
    pub aerial: bool,
    /// How optical liquid surfaces compute their Fresnel reflection (ADR-0029); `Live`.
    /// `Portable` uses `Sky`, `Floor`/`Performance`/`High` use `CoarseTrace`, and `Rich` uses
    /// `FullTrace`.
    pub water_reflection: WaterReflection,
    /// Coastal surf foam, storm whitecaps and gentle-slope wet-sand swash intensity multiplier
    /// (`0.0..=2.0`, default `1.0`, ADR-0146); `Live`.
    pub water_foam: f32,
    /// Seabed wave-Jacobian caustics and submerged volumetric sun-shaft intensity multiplier
    /// (`0.0..=2.0`, default `1.0`, ADR-0146); `Live`.
    pub water_caustics: f32,
    /// Quality tier of the 3D froxel participating-media pipeline (ADR-0133); `Settle`.
    /// `Portable` uses `Low` (`96 x 54 x 48`), `Floor`/`Performance`/`High` use `Medium`
    /// (`128 x 72 x 64`), and `Rich` uses `High` (`192 x 108 x 64`). A bare [`crate::Frame`]
    /// starts at `Medium` with lazy `0 B` target allocation until sky aerial perspective or
    /// local media is active.
    pub volumetrics: VolumetricQuality,
    /// Quality tier of the volumetric cloud pipeline (ADR-0030, ADR-0136); `Live`.
    /// `Portable` uses `Low`, `Floor`/`Performance`/`High` use `Medium`, and `Rich` uses `High`.
    pub clouds: CloudQuality,
    /// Quality tier of cosmetic weather (`FallMap` refresh budget and precipitation density,
    /// ADR-0031); `Live`. `Portable` uses `Low`, `Floor`/`Performance`/`High` use `Medium`, and
    /// `Rich` uses `High`.
    pub weather: WeatherQuality,
    /// Cosmetic near-camera sub-voxel meadow grass (`ADR-0129`, `Plan 0127`); `Live`.
    pub grass: Grass,
    /// Stateless directional gust wind for cosmetic vegetation (`ADR-0129`, `Plan 0127`); `Live`.
    pub wind: Wind,
}

impl Default for RenderSettings {
    /// [`Profile::Floor`]'s settings.
    fn default() -> Self {
        Self::profile(Profile::Floor)
    }
}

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
            mark_colors: crate::entities::MARK_COLORS,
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
                s
            }
        }
    }
}

use ApplyClass::{Live, Rebuild, Settle};

impl RenderSettings {
    /// Each setting's name, a leaf of the struct (an enum, an `Option` or an array counts as
    /// one), and its apply class.
    pub const FIELDS: &'static [(&'static str, ApplyClass)] = &[
        ("lighting.exposure", Live),
        ("lighting.tone_map", Live),
        ("lighting.lamp", Live),
        ("lighting.filter", Live),
        ("lighting.atrous_iterations", Live),
        ("lighting.lamp_bounce", Live),
        ("lighting.probe_freeze", Live),
        ("lighting.lamp_reach", Live),
        ("lighting.probe_move_blend", Live),
        ("lighting.bake_pool_bytes", Rebuild),
        ("lighting.light_floor", Live),
        ("lighting.entity_sun_shadow", Live),
        ("look.normal_mode", Live),
        ("look.view", Settle),
        ("look.translucent_layers", Live),
        ("look.cutaway", Live),
        ("look.far_normal", Live),
        ("color.speckle", Live),
        ("color.drift", Live),
        ("color.drift_cell_m", Live),
        ("color.drift_octave", Live),
        ("color.ao_ramp", Live),
        ("color.grain", Live),
        ("color.grain_px", Live),
        ("color.grain_cells", Live),
        ("lod.r_full", Live),
        ("scale", Settle),
        ("upscaler", Settle),
        ("fsr2.sharpness", Live),
        ("fsr2.reactive_translucent", Live),
        ("fsr2.jitter_phases", Live),
        ("fsr2.dither", Live),
        ("light_cap", Live),
        ("probe_spacing", Live),
        ("missing_light", Live),
        ("bake.slice", Live),
        ("bake.coarse_samples", Live),
        ("bake.near", Live),
        ("bake.full_first", Live),
        ("bake.reach", Live),
        ("bake.dig_reach", Live),
        ("bake.tiers", Live),
        ("bake_thread", Live),
        ("build.mirror_budget_bytes", Rebuild),
        ("build.record_chunks", Rebuild),
        ("build.light_samples", Rebuild),
        ("build.light_chunk_cap", Rebuild),
        ("build.light_radius", Rebuild),
        ("build.light_sync_samples", Rebuild),
        ("build.sync_budget_bytes", Rebuild),
        ("build.sync_budget_time", Rebuild),
        ("build.residency", Rebuild),
        ("build.workers", Rebuild),
        ("build.far_draw", Rebuild),
        ("output_hint", Rebuild),
        ("mark_colors", Live),
        ("bloom_levels", Live),
        ("bloom_threshold", Live),
        ("bloom_knee", Live),
        ("bloom_strength", Live),
        ("aerial", Live),
        ("water_reflection", Live),
        ("water_foam", Live),
        ("water_caustics", Live),
        ("volumetrics", Settle),
        ("clouds", Live),
        ("weather", Live),
        ("grass", Live),
        ("wind.direction_deg", Live),
        ("wind.strength", Live),
        ("wind.gust_scale_m", Live),
        ("wind.gust_speed", Live),
    ];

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
        ("set_mark_colors", &["mark_colors"]),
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

    /// `self` with field `name` given a value other than its own, the others as they are: the
    /// test value of each row of [`RenderSettings::FIELDS`], for the tests that prove each
    /// field's class. `None` for no field.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_test_value(&self, name: &str) -> Option<Self> {
        let mut s = self.clone();
        if let Some(field) = name.strip_prefix("lighting.") {
            return lighting_test_value(&mut s.lighting, field).then_some(s);
        }
        if let Some(field) = name.strip_prefix("look.") {
            return look_test_value(&mut s.look, field).then_some(s);
        }
        match name {
            "color.speckle" => flip(&mut s.color.speckle),
            "color.drift" => flip(&mut s.color.drift),
            "color.drift_cell_m" => s.color.drift_cell_m += 8.0,
            "color.drift_octave" => flip(&mut s.color.drift_octave),
            "color.ao_ramp" => flip(&mut s.color.ao_ramp),
            "color.grain" => flip(&mut s.color.grain),
            "color.grain_px" => s.color.grain_px = s.color.grain_px.map(|v| v + 4.0),
            "color.grain_cells" => s.color.grain_cells += 1,
            "lod.r_full" => s.lod.r_full += 1,
            "scale" => other(&mut s.scale, RenderScale::OneHalf, RenderScale::Two),
            "upscaler" => other(&mut s.upscaler, UpscalerChoice::Fsr2, UpscalerChoice::Off),
            "fsr2.sharpness" => {
                s.fsr2.sharpness = if s.fsr2.sharpness == 0.25 { 0.5 } else { 0.25 }
            }
            "fsr2.reactive_translucent" => s.fsr2.reactive_translucent /= 2.0,
            "fsr2.jitter_phases" => {
                s.fsr2.jitter_phases = if s.fsr2.jitter_phases.is_some() {
                    None
                } else {
                    Some(16)
                }
            }
            "fsr2.dither" => flip(&mut s.fsr2.dither),
            "light_cap" => s.light_cap = if s.light_cap == 4 { 16 } else { 4 },
            "probe_spacing" => s.probe_spacing = if s.probe_spacing == 8 { 16 } else { 8 },
            "missing_light" => other(
                &mut s.missing_light,
                MissingLight::Chain,
                MissingLight::Black,
            ),
            "bake.slice" => s.bake.slice.waiting_ms += 1.0,
            "bake.coarse_samples" => s.bake.coarse_samples = s.bake.coarse_samples / 2 + 1,
            "bake.near" => s.bake.near += 1,
            "bake.full_first" => {
                s.bake.full_first = if s.bake.full_first.is_some() {
                    None
                } else {
                    Some(2)
                }
            }
            "bake.reach" => other(&mut s.bake.reach, ReachMode::Full, ReachMode::Partial),
            "bake.dig_reach" => flip(&mut s.bake.dig_reach),
            "bake.tiers" => s.bake.tiers[1] /= 2,
            "build.mirror_budget_bytes" => s.build.mirror_budget_bytes /= 2,
            "build.record_chunks" => {
                s.build.record_chunks = if s.build.record_chunks.is_some() {
                    None
                } else {
                    Some(64)
                }
            }
            "build.light_samples" => s.build.light_samples /= 2,
            "build.light_chunk_cap" => s.build.light_chunk_cap /= 2,
            "build.light_radius" => s.build.light_radius += 1,
            "build.light_sync_samples" => s.build.light_sync_samples /= 2,
            "build.sync_budget_bytes" => s.build.sync_budget_bytes /= 2,
            "build.sync_budget_time" => {
                s.build.sync_budget_time = if s.build.sync_budget_time.is_some() {
                    None
                } else {
                    Some(std::time::Duration::from_millis(2))
                }
            }
            "build.residency" => s.build.residency.r_full -= 1,
            "build.workers" => {
                s.build.workers = if s.build.workers.is_some() {
                    None
                } else {
                    Some(2)
                }
            }
            "build.far_draw" => flip(&mut s.build.far_draw),
            "output_hint" => {
                s.output_hint = if s.output_hint.is_some() {
                    None
                } else {
                    Some([1280, 720])
                }
            }
            "mark_colors" => s.mark_colors.swap(0, 1),
            "bloom_levels" => s.bloom_levels = if s.bloom_levels == 3 { 5 } else { 3 },
            "bloom_threshold" => s.bloom_threshold += 0.5,
            "bloom_knee" => s.bloom_knee /= 2.0,
            "bloom_strength" => s.bloom_strength *= 2.0,
            "bake_thread" => flip(&mut s.bake_thread),
            "aerial" => flip(&mut s.aerial),
            "water_reflection" => other(
                &mut s.water_reflection,
                WaterReflection::CoarseTrace,
                WaterReflection::Sky,
            ),
            "water_foam" => s.water_foam = if s.water_foam == 0.0 { 1.0 } else { 0.0 },
            "water_caustics" => s.water_caustics = if s.water_caustics == 0.0 { 1.0 } else { 0.0 },
            "volumetrics" => other(
                &mut s.volumetrics,
                VolumetricQuality::Medium,
                VolumetricQuality::Off,
            ),
            "clouds" => other(&mut s.clouds, CloudQuality::Medium, CloudQuality::Off),
            "weather" => other(&mut s.weather, WeatherQuality::Medium, WeatherQuality::Off),
            "grass" => other(&mut s.grass, Grass::On, Grass::Off),
            "wind.direction_deg" => other(&mut s.wind.direction_deg, 35.0, 120.0),
            "wind.strength" => other(&mut s.wind.strength, 3.0, 8.0),
            "wind.gust_scale_m" => other(&mut s.wind.gust_scale_m, 14.0, 24.0),
            "wind.gust_speed" => other(&mut s.wind.gust_speed, 3.5, 7.0),
            _ => return None,
        }
        Some(s)
    }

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

#[cfg(any(test, feature = "test-support"))]
/// Gives `v` the value of `a` and `b` it does not hold.
fn other<T: PartialEq + Copy>(v: &mut T, a: T, b: T) {
    *v = if *v == a { b } else { a };
}

#[cfg(any(test, feature = "test-support"))]
fn flip(b: &mut bool) {
    *b = !*b;
}

#[cfg(any(test, feature = "test-support"))]
/// [`RenderSettings::with_test_value`] for the look's field `name`; false for no field.
fn look_test_value(l: &mut LookSettings, name: &str) -> bool {
    use crate::frame::{NormalMode, ViewMode};
    match name {
        "normal_mode" => other(&mut l.normal_mode, NormalMode::Face, NormalMode::Gradient27),
        "view" => other(&mut l.view, ViewMode::Shaded, ViewMode::Normals),
        "translucent_layers" => {
            l.translucent_layers = if l.translucent_layers == 2 { 4 } else { 2 }
        }
        "cutaway" => flip(&mut l.cutaway),
        "far_normal" => other(&mut l.far_normal, [0.0; 2], DEFAULT_FAR_NORMAL),
        _ => return false,
    }
    true
}

#[cfg(any(test, feature = "test-support"))]
/// [`RenderSettings::with_test_value`] for the lighting's field `name`; false for no field.
fn lighting_test_value(l: &mut Lighting, name: &str) -> bool {
    use crate::exposure::Exposure;
    use crate::frame::ToneMap;
    match name {
        "exposure" => {
            l.exposure = match l.exposure {
                Exposure::Manual(e) => Exposure::Manual(e * 2.0),
                Exposure::Auto(_) => Exposure::Manual(1.0),
            }
        }
        "tone_map" => other(&mut l.tone_map, ToneMap::Aces, ToneMap::Identity),
        "lamp" => flip(&mut l.lamp),
        "entity_sun_shadow" => other(
            &mut l.entity_sun_shadow,
            crate::frame::EntitySunShadow::Off,
            crate::frame::EntitySunShadow::Hard,
        ),
        "filter" => flip(&mut l.filter),
        "atrous_iterations" => l.atrous_iterations = if l.atrous_iterations == 2 { 4 } else { 2 },
        "lamp_bounce" => flip(&mut l.lamp_bounce),
        "probe_freeze" => l.probe_freeze += 1,
        "lamp_reach" => l.lamp_reach *= 2.0,
        "probe_move_blend" => l.probe_move_blend /= 2.0,
        "bake_pool_bytes" => l.bake_pool_bytes *= 2,
        "light_floor" => l.light_floor *= 2.0,
        _ => return false,
    }
    true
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

mod fields;
mod grass;
mod picks;
#[cfg(test)]
mod tests;
mod wind;
