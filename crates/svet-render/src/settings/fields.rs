//! [`RenderSettings`]'s field types, re-exported into `settings`, and the defaults the settings
//! structs' `Default` gives, as associated constants by name.

pub use crate::bake::summary::MissingLight;
pub use crate::color::{
    ColorLayers, DRIFT_CELL_M, DRIFT_CELL_RANGE_M, DRIFT_OCTAVE_CELL_M, GRAIN_CELLS_RANGE,
    MaterialColor,
};
pub use crate::frame::{
    DigEstimate, DigHold, FarFootprint, FarSunStep, HistoryKill, KeyCover, KeyFar, KeyFarMix,
    LightHooks, LightWeights, Lighting, LightingResolution, LodSettings, LookSettings,
    MAX_BLOOM_LEVELS, MAX_SKY_HISTORY, MAX_SKY_RAYS, NoRecordHold, NoRecordSky, NormalMode,
    Penumbra, RenderScale, SHADOW_ABSORB, SHADOW_AS_BRICK, SHADOW_SIGMA_SHIFT, ShadowWalk,
    SkyNormal, StoreRead, SurfaceTuning, ToneMap, ViewMode, YoungFilter, shadow_absorb,
};
pub use crate::fsr2::{Fsr2Settings, UpscalerKind};

use super::{BuildSettings, QueueSettings, RenderSettings};

/// The defaults its `Default` gives, by name.
impl QueueSettings {
    /// Milliseconds a frame the live queue's slice grows by while a dig's bricks wait (ADR-0046's
    /// edit cap, by time on the slice's own ns a sample).
    pub const DEFAULT_BAKE_EDIT_MS: f64 = crate::bake::DEFAULT_BAKE_EDIT_MS;
    /// A brick direction's samples in the live queue's coarse pass by default (`--coarse`).
    pub const DEFAULT_COARSE_SAMPLES: u32 = crate::bake::DEFAULT_COARSE_SAMPLES;
    /// The floor profile's drain: 1.5 ms a frame while in-view work waits (the floor budget's own
    /// slice: a longer slice landed the forest's view sooner but at a slower frame, Plan 0096
    /// Phase 9's sweep), 1.0 once landed.
    pub const DEFAULT_DRAIN: crate::bake::Drain = crate::bake::DEFAULT_DRAIN;
    /// Chunks (Chebyshev) around the camera's whose first pass is the full count, not the coarse one
    /// (`--near`).
    pub const DEFAULT_NEAR: i32 = crate::bake::DEFAULT_NEAR;
    /// The live queue's ring-1 stretch ([`crate::bake::BakeQueue::ring1_stretch`]): 1.5, a dig's ring 1
    /// planned whole in a submit up to one and a half times the priced cap (the owner's pick, Plan
    /// 0099 question 7 (f), on the slow adapter's drained readings of Phase 2e); 1.0 is the cap
    /// alone. A setting takes 1.0 to 2.0 ([`crate::bake::RING1_STRETCH_RANGE`]).
    pub const DEFAULT_RING1_STRETCH: f64 = crate::bake::DEFAULT_RING1_STRETCH;
    /// The live queue's sample tiers a brick direction, near, mid and far ([`crate::bake::BakeQueue::tiers`]).
    pub const DEFAULT_TIERS: [u32; 3] = crate::bake::DEFAULT_TIERS;
}

/// The defaults its `Default` gives, by name.
impl BuildSettings {
    /// The pool's bytes by default.
    pub const DEFAULT_ENTITY_POOL_BYTES: u64 = crate::entities::DEFAULT_ENTITY_POOL_BYTES;
}

/// The defaults its `Default` gives, by name.
impl RenderSettings {
    /// The exposed luminance the knee is centred on ([`crate::RenderSettings::bloom_threshold`]).
    pub const DEFAULT_BLOOM_THRESHOLD: f32 = crate::frame::DEFAULT_BLOOM_THRESHOLD;
    /// The knee's half width ([`crate::RenderSettings::bloom_knee`]).
    pub const DEFAULT_BLOOM_KNEE: f32 = crate::frame::DEFAULT_BLOOM_KNEE;
    /// The halo's share of the thresholded energy ([`crate::RenderSettings::bloom_strength`]).
    pub const DEFAULT_BLOOM_STRENGTH: f32 = crate::frame::DEFAULT_BLOOM_STRENGTH;
    /// The spacing between probes in voxels, by default (1.6 m at 10 cm voxels).
    pub const DEFAULT_PROBE_SPACING: u32 = crate::probes::DEFAULT_PROBE_SPACING;
}

/// The defaults its `Default` gives, by name.
impl LookSettings {
    /// The far normal's band every profile holds, in pixels a voxel (ADR-0082: window W1's pick, a
    /// part of the calm light by default).
    pub const DEFAULT_FAR_NORMAL: [f32; 2] = crate::settings::DEFAULT_FAR_NORMAL;
}

/// The defaults its `Default` gives, by name.
impl Lighting {
    /// [`Lighting::key_history`] by default (Plan 0086 Phase 24b: the canopy's residual at rest is
    /// the key light's disc sample variance).
    pub const DEFAULT_KEY_HISTORY: u32 = crate::frame::DEFAULT_KEY_HISTORY;
    /// [`Lighting::probe_freeze`] by default: where a running mean's noise, `1 / n`, roughly
    /// equals hysteresis 0.97's steady noise, `0.03 / 1.97`.
    pub const DEFAULT_PROBE_FREEZE: u32 = crate::frame::DEFAULT_PROBE_FREEZE;
    /// [`Lighting::sky_history`] by default (Plan 0086's readings log, Phase 1: the rim's relative
    /// spread at the hit rates read there).
    pub const DEFAULT_SKY_HISTORY: u32 = crate::frame::DEFAULT_SKY_HISTORY;
    /// [`Lighting::sky_rays`] by default.
    pub const DEFAULT_SKY_RAYS: u32 = crate::frame::DEFAULT_SKY_RAYS;
    /// A probe's blend while the lamp moves, by default ([`crate::settings::Lighting::probe_move_blend`]): the
    /// lowest flicker of the flight of 0.5, 0.8 and 0.9 (`flicker_readings`), against the slowest
    /// follow of a lamp step (`lamp_step_readings`).
    pub const DEFAULT_H_MOVE: f32 = crate::probes::DEFAULT_H_MOVE;
}
