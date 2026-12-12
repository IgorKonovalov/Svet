//! Renderer: syncs a GPU mirror of the world's bricks and ray-marches it in compute shaders
//! through `wgpu` (ADR-0001). Shaders are WGSL under `src/shaders/`. Nothing here branches
//! on the graphics backend.
//!
//! [`GpuWorld`] mirrors a `svet_world::World` into the ADR-0002 buffers; [`Frame`] draws it
//! and [`Presenter`] puts the result on a surface; [`HudOverlay`] draws text over it.
//!
//! # Render a frame
//!
//! The `one_frame` example, whole (`cargo run -p svet-render --example one_frame`): a closed
//! rock room lit by a glowing panel, rendered headless on the software adapter
//! ([`headless_device`]) with the floor profile ([`RenderSettings::profile`]) and written to
//! `one_frame.png` beside the example's binary.
//!
#![doc = concat!("```no_run\n", include_str!("../examples/one_frame.rs"), "```")]
#![deny(unreachable_pub, unnameable_types)]

pub mod bake;
mod camera;
mod color;
mod device;
pub mod entities;
pub mod exposure;
mod far_mesh;
mod field;
mod font8x8;
mod frame;
mod fsr2;
mod gpu_util;
mod gpu_world;
#[cfg(test)]
mod horizon;
pub mod hud;
#[cfg(test)]
mod layout_tests;
mod light;
pub mod loading;
mod present;
mod probes;
mod readback;
pub mod settings;
pub mod sky;
#[cfg(feature = "test-support")]
pub mod test_support;
pub mod threads;

/// Readings: the readbacks of a texture or buffer, the march's step histogram and timer, the
/// bake queue step's stages and regimes, and the light summaries a getter returns. For tools
/// and tests that measure the renderer; the API it reads may change with what is measured.
pub mod debug {
    pub use crate::bake::held::{HeldBase, HeldPart, RadianceFrom};
    pub use crate::bake::queue::LightNotesProbe;
    pub use crate::bake::record::BRICK_CELL;
    pub use crate::bake::stages::{Regime, STEP_STAGES, StepStages, StepTally, WRITE_KINDS};
    pub use crate::bake::summary::{LightSummaries, ParentTable};
    pub use crate::frame::readings::*;
    pub use crate::frame::{CrackShares, MarchTimer, input_views};
    pub use crate::fsr2::Fsr2Stage;
    pub use crate::gpu_util::{compute_pipelines_created, pipeline_cache_data, set_pipeline_cache};
    pub use crate::gpu_world::readings::*;
    pub use crate::gpu_world::sun_term::SunTermCauses;
    pub use crate::gpu_world::{BELT_CHUNK_BYTES, BinStats, slot_image_maker};
    pub use crate::probes::{ProbeRead, ProbeVolume};
    pub use crate::readback::{
        StepHistogram, f16_to_f32, read_buffer, read_float, read_r32i, read_rgba8, read_rgba16f,
        read_rgba16u, read_rgba32f, read_rgba32u_mip, read_texels4,
    };
}

/// Not API, and no semver promise: the GPU contract (the mirror's record and slot layout, the
/// bake's record and view constants and its record flags, the field's band units), the WGSL
/// sources, the GPU objects the frame holds, and pure functions the white-box tests assert
/// against.
#[doc(hidden)]
pub mod internals {
    pub use crate::bake::faces::{ChunkFaces, FacePrep, face_classes, list_world_chunk};
    pub use crate::bake::job::dig_ring;
    pub use crate::bake::order::{
        QUEUE_VIEW_MARGIN_DEG, angle_term, in_near_shell, view_half_angle, view_half_angles,
    };
    pub use crate::bake::pipeline::BAKE_ROUND;
    pub use crate::bake::queue::{
        DIG_FADE, FADE, LANDED_BARE, LANDED_FALLBACK, LANDED_REFADED, LANDED_UNFADED,
        LANDING_DIRECTIONS, LANDING_KEY, LANDING_KEY_FLAG, LANDING_RECORDS, LANDING_TAIL,
        LANDING_VIS, LANDING_VIS_FLAG,
    };
    pub use crate::bake::record::{
        BRICK_WORDS, KEY_BAKE_RAYS, KEY_SUN_AT, LANDED_AT, SKY_BAKE_RAYS, STORE_COARSE_READS,
        SUMMARY_AT, record_dig_visibility, record_key_visibility, record_sky_stale, record_tier,
        record_visibility, rgb9e5_unpack, tone_level, unpack_direction,
    };
    pub use crate::color::{COLOR_WGSL, color_probe_source};
    pub use crate::device::headless_limits;
    pub use crate::entities::alloc::RangeAlloc;
    pub use crate::entities::instances::EntityInstances;
    pub use crate::entities::pool::{PoolUpload, VolumePool};
    pub use crate::exposure::contract::{EXPOSURE_WGSL, METER_LOG2_LIMIT, STATE_HELD};
    pub use crate::field::{
        BAND_CUBES_BIT, CRISP_COUNT_BIT, MAX_BAND_UNITS, SMOOTH_COUNT_BIT, band_index,
        band_slot_units,
    };
    pub use crate::font8x8::{FONT, glyph};
    pub use crate::frame::{
        BLOOM_WGSL, Bloom, CHANGE_ABS, CHANGE_REL, ShaderSource, composite_hdr_source,
        far_raster_pipeline, media_probe_source, shader_sources,
    };
    pub use crate::fsr2::{
        FSR2_ACCUMULATE_WGSL, FSR2_DEPTH_CLIP_WGSL, FSR2_INPUT_WGSL, FSR2_LOCK_WGSL,
        FSR2_LUMINANCE_PYRAMID_WGSL, FSR2_PASSES, FSR2_RCAS_WGSL, FSR2_RECONSTRUCT_WGSL,
        FSR2_TONE_WGSL, Fsr2, fsr2_source, jitter_offset, jitter_phases,
    };
    pub use crate::gpu_world::{
        ABSENT, BELT_KEEP_CHUNKS, BIN_COUNT, BINS, BITS_WORDS, CLASS_MASK, CLASS_SHIFT,
        CLASS_UNIFORM, CLASS_WIDE, CLIP_UNIFORM_BIT, COLUMN_CELL, COLUMN_CELLS, COLUMN_NONE,
        EMPTY_BIT, ENTRY_WORD, FULL_BIT, HEADER_BAND_BIT, HEADER_BAND_PREFIX_WORD,
        HEADER_BAND_WORD, HEADER_TRANSLUCENT_WORD, LIGHT_SAMPLE_BYTES, LOD_BIT, LOD_LEVEL_ENTRY,
        LightSample, MATERIAL_FLOATS, MATERIAL_MASK, PAGE_BYTES, PAGE_UNITS, PALETTE_ENTRIES,
        PLACEHOLDER_BYTES, RECORD_BYTES, RECORD_MASK, RECORD_WORDS, SLOT_BINS, ShardLayout,
        SyncClock, SyncPoint, TRANSLUCENT_BIT, UNIT_BYTES, UNIT_MASK, UNIT_WORDS, band_bin_of,
        bin_of, budget_for, class_code, exposed_emitters, layer_prefix, payload_units, slot_units,
        slots_per_page,
    };
    pub use crate::loading::contract::LOADING_WGSL;
    pub use crate::probes::{MAX_AGE, ProbeUniform, SLICES, TestProbe, WINDOW_FRAMES};

    /// The hit pass's modules (`common`, `mirror`, `walk`, `hitrec`, `field_walk`, `hit`), which
    /// compile after the prelude of the constants Rust defines. [`shader_sources`] lists every
    /// pass composed as its pipeline composes it.
    pub const MARCH_WGSL: &str = concat!(
        include_str!("shaders/common.wgsl"),
        include_str!("shaders/mirror.wgsl"),
        include_str!("shaders/walk.wgsl"),
        include_str!("shaders/hitrec.wgsl"),
        include_str!("shaders/field_walk.wgsl"),
        include_str!("shaders/hit.wgsl"),
    );
    /// The light pass, compiled after the walk's modules and before `emissive.wgsl`.
    pub const LIGHT_WGSL: &str = include_str!("shaders/light.wgsl");
    /// The gradient pass, compiled after the light pass's modules.
    pub const GRADIENT_WGSL: &str = include_str!("shaders/gradient.wgsl");
    /// The visibility pair's functions, compiled before `temporal.wgsl`.
    pub const PAIR_WGSL: &str = include_str!("shaders/pair.wgsl");
    /// The key light's column horizon (the march over the column map, read at the hit), composed
    /// into the temporal and the light passes.
    pub const KEY_HORIZON_WGSL: &str = include_str!("shaders/key_horizon.wgsl");
    /// The temporal pass, compiled after the modules its pass names.
    pub const TEMPORAL_WGSL: &str = include_str!("shaders/temporal.wgsl");
    /// The variance estimate and the a-trous filter, compiled after the modules its pass names.
    pub const ATROUS_WGSL: &str = include_str!("shaders/atrous.wgsl");
    /// The composite pass, compiled after the modules its pass names.
    pub const COMPOSITE_WGSL: &str = include_str!("shaders/composite.wgsl");
    /// The probe volume's reads and the gather pass, compiled after the modules its pass names.
    pub const PROBE_GATHER_WGSL: &str = include_str!("shaders/probe_gather.wgsl");
    /// The probe update's trace and blend, compiled after the modules its pass names
    /// ([`shader_sources`]).
    pub const PROBE_UPDATE_WGSL: &str = include_str!("shaders/probe_update.wgsl");
    /// The field pass (`field.rs`), compiled after the prelude and `mirror.wgsl`
    /// ([`shader_sources`] lists it composed).
    pub const FIELD_WGSL: &str = include_str!("shaders/field.wgsl");
}

pub use bake::{BakeError, BakeSettings};
pub use camera::{Camera, View};
pub use device::{DeviceError, DevicePreference, LimitsError, headless_device};
pub use entities::{DisplayPose, EntityMirror, EntityUploadError, Mark, ModelHandle};
pub use frame::{
    EntityLight, FRAME_PASSES, Frame, FrameInput, Light, LightStore, LightStoreMut, MAX_LIGHTS,
    ModuleOverrides, PassTimer, RasterDrawn, Reloaded, SHADER_MODULES, ShaderError, SunTermRun,
};
pub use gpu_world::{
    FarStats, GpuWorld, GpuWorldConfig, GpuWorldError, ImageHook, ImageHookStats, MirrorBudget,
    MirrorWindow, Packing, SyncStats,
};
pub use hud::HudOverlay;
pub use light::LightSettings;
pub use present::Presenter;
pub use settings::{Profile, RenderSettings};
pub use threads::ThreadPlan;
pub use {glam, wgpu};
