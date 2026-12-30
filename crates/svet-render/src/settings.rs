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
    /// [`crate::frame::MAX_LIGHTS`]; `Live`.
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
    /// starts at `Off` (`0 B` froxel targets and `0` froxel dispatches) until
    /// [`crate::Frame::apply_settings`] enables a tier.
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
    /// Cosmetic near-camera sub-voxel canopy leaf fringes, hanging vines and `Rich` shadow
    /// dapple (`ADR-0129`, `Plan 0174`); `Live`.
    pub foliage_detail: FoliageDetail,
    /// Stateless directional gust wind for cosmetic vegetation (`ADR-0129`, `Plan 0127`); `Live`.
    pub wind: Wind,
}

impl Default for RenderSettings {
    /// [`Profile::Floor`]'s settings.
    fn default() -> Self {
        Self::profile(Profile::Floor)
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
        ("foliage_detail", Live),
        ("wind.direction_deg", Live),
        ("wind.strength", Live),
        ("wind.gust_scale_m", Live),
        ("wind.gust_speed", Live),
    ];
}

mod fields;
mod foliage;
mod grass;
mod picks;
mod profiles;
pub(crate) use self::profiles::DEFAULT_FAR_NORMAL;
#[cfg(test)]
use self::profiles::debug_leaves;
pub use self::profiles::*;
#[cfg(any(test, feature = "test-support"))]
mod test_values;
#[cfg(test)]
mod tests;
mod wind;
