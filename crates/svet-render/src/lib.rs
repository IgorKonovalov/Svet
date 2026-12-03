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
//! `one_frame.png`.
//!
#![doc = concat!("```no_run\n", include_str!("../examples/one_frame.rs"), "```")]
#![deny(unreachable_pub, unnameable_types)]

pub mod bake;
mod camera;
mod colour;
mod device;
pub mod entities;
pub mod exposure;
mod field;
mod font8x8;
mod frame;
mod fsr2;
mod gpu_util;
mod gpu_world;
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
    pub use crate::frame::{CrackShares, MarchTimer};
    pub use crate::fsr2::Fsr2Stage;
    pub use crate::gpu_util::{compute_pipelines_created, pipeline_cache_data, set_pipeline_cache};
    pub use crate::gpu_world::readings::*;
    pub use crate::gpu_world::{BELT_CHUNK_BYTES, BinStats, slot_image_maker};
    pub use crate::probes::{ProbeRead, ProbeVolume};
    pub use crate::readback::{
        StepHistogram, f16_to_f32, read_buffer, read_float, read_r32i, read_rgba8, read_rgba16f,
        read_rgba16u, read_rgba32f,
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
    pub use crate::colour::{COLOUR_WGSL, colour_probe_source};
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
        shader_sources,
    };
    pub use crate::fsr2::{
        FSR2_ACCUMULATE_WGSL, FSR2_DEPTH_CLIP_WGSL, FSR2_INPUT_WGSL, FSR2_LOCK_WGSL,
        FSR2_LUMINANCE_PYRAMID_WGSL, FSR2_PASSES, FSR2_RCAS_WGSL, FSR2_RECONSTRUCT_WGSL,
        FSR2_TONE_WGSL, Fsr2, fsr2_source, jitter_offset, jitter_phases,
    };
    pub use crate::gpu_world::{
        ABSENT, BELT_KEEP_CHUNKS, BIN_COUNT, BINS, BITS_WORDS, CLASS_MASK, CLASS_SHIFT,
        CLASS_UNIFORM, CLASS_WIDE, COLUMN_CELL, COLUMN_CELLS, COLUMN_NONE, EMPTY_BIT, ENTRY_WORD,
        FULL_BIT, HEADER_BAND_BIT, HEADER_BAND_PREFIX_WORD, HEADER_BAND_WORD,
        HEADER_TRANSLUCENT_WORD, LIGHT_SAMPLE_BYTES, LOD_BIT, LOD_LEVEL_ENTRY, LightSample,
        MATERIAL_FLOATS, MATERIAL_MASK, PAGE_BYTES, PAGE_UNITS, PALETTE_ENTRIES, PLACEHOLDER_BYTES,
        RECORD_BYTES, RECORD_MASK, RECORD_WORDS, SLOT_BINS, ShardLayout, SyncClock, SyncPoint,
        TRANSLUCENT_BIT, UNIT_BYTES, UNIT_MASK, UNIT_WORDS, band_bin_of, bin_of, budget_for,
        class_code, exposed_emitters, layer_prefix, payload_units, slot_units, slots_per_page,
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
pub use device::{DeviceError, DevicePreference, headless_device};
pub use entities::{DisplayPose, EntityMirror, EntityUploadError, Mark, ModelHandle};
pub use frame::{
    EntityLight, FRAME_PASSES, Frame, Light, LightStore, LightStoreMut, MAX_LIGHTS, Params,
    PassTimer,
};
pub use gpu_world::{
    GpuWorld, GpuWorldConfig, GpuWorldError, ImageHook, ImageHookStats, MirrorBudget, MirrorWindow,
    Packing, SyncStats,
};
pub use hud::HudOverlay;
pub use light::LightSettings;
pub use present::Presenter;
pub use settings::{Profile, RenderSettings};
pub use threads::ThreadPlan;
pub use {glam, wgpu};

/// A limit the frame's shaders need past what the adapter offers.
#[derive(Clone, Debug)]
pub struct LimitsError {
    /// The `wgpu::Limits` field.
    pub limit: &'static str,
    /// The limit the shaders need.
    pub needed: u64,
    /// The limit the adapter offers.
    pub offered: u64,
    /// The request with the limit at what the shaders need: a device request with it fails
    /// in `wgpu` on the same limit.
    pub requested: Box<wgpu::Limits>,
}

impl std::fmt::Display for LimitsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the adapter offers {} {}, the frame's shaders need {}",
            self.offered, self.limit, self.needed
        )
    }
}

impl std::error::Error for LimitsError {}

/// Storage buffers one shader stage of the frame binds at most: four pool shards
/// (`gpu_world::MAX_SHARDS`), the seven other bindings (`OTHER_STORAGE_BUFFERS`) and the probe
/// passes' two (`probes::PROBE_STORAGE_BUFFERS`).
pub(crate) const STORAGE_BUFFERS_NEEDED: u32 =
    gpu_world::MAX_SHARDS + gpu_world::OTHER_STORAGE_BUFFERS + probes::PROBE_STORAGE_BUFFERS;

/// The bytes the store's pool binds by default ([`bake::DEFAULT_BAKE_POOL_BYTES`]): 256 MiB.
pub(crate) const STORE_BINDING_BYTES: u64 = bake::DEFAULT_BAKE_POOL_BYTES;

/// Limits to request from `adapter`: [`limits_within`] its offered limits.
pub fn limits_for(adapter: &wgpu::Adapter, pool_bytes: u64) -> Result<wgpu::Limits, LimitsError> {
    limits_within(&adapter.limits(), pool_bytes)
}

/// Limits to request from an adapter offering `offered`: the defaults, with the
/// storage-binding and buffer-size limits raised toward what a brick pool of `pool_bytes`
/// needs in one shard, and at least toward the store's pool at its default size (256 MiB),
/// and the storage buffers per stage raised to what the frame's shaders bind, each capped at
/// what is offered; a pool past the size cap spreads over the shards ([`ShardLayout`]).
/// `Err` names the storage-buffer count when the offer is below what the shaders bind.
pub fn limits_within(offered: &wgpu::Limits, pool_bytes: u64) -> Result<wgpu::Limits, LimitsError> {
    let mut l = wgpu::Limits::default();
    let needed = l
        .max_storage_buffers_per_shader_stage
        .max(STORAGE_BUFFERS_NEEDED);
    let want = pool_bytes.max(STORE_BINDING_BYTES);
    l.max_storage_buffer_binding_size = offered
        .max_storage_buffer_binding_size
        .min(want.max(l.max_storage_buffer_binding_size));
    l.max_buffer_size = offered.max_buffer_size.min(want.max(l.max_buffer_size));
    l.max_storage_buffers_per_shader_stage =
        needed.min(offered.max_storage_buffers_per_shader_stage);
    if offered.max_storage_buffers_per_shader_stage < STORAGE_BUFFERS_NEEDED {
        return Err(LimitsError {
            limit: "max_storage_buffers_per_shader_stage",
            needed: u64::from(STORAGE_BUFFERS_NEEDED),
            offered: u64::from(offered.max_storage_buffers_per_shader_stage),
            requested: Box::new(wgpu::Limits {
                max_storage_buffers_per_shader_stage: needed,
                ..l
            }),
        });
    }
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(storage_buffers: u32, binding: u64) -> wgpu::Limits {
        wgpu::Limits {
            max_storage_buffers_per_shader_stage: storage_buffers,
            max_storage_buffer_binding_size: binding,
            max_buffer_size: binding,
            ..wgpu::Limits::default()
        }
    }

    #[test]
    fn the_limits_are_capped_at_the_offer() {
        let l = limits_within(&offer(16, 1 << 30), 4 << 30).expect("16 storage buffers");
        assert_eq!(l.max_storage_buffers_per_shader_stage, 13);
        assert_eq!(l.max_storage_buffer_binding_size, 1 << 30);
        assert_eq!(l.max_buffer_size, 1 << 30);
        let l = limits_within(&offer(13, 1 << 30), 16 << 20).expect("13 storage buffers");
        assert_eq!(l.max_storage_buffers_per_shader_stage, 13);
        assert_eq!(l.max_storage_buffer_binding_size, STORE_BINDING_BYTES);
        let l = limits_within(&offer(13, 128 << 20), 16 << 20).expect("13 storage buffers");
        assert_eq!(l.max_storage_buffer_binding_size, 128 << 20);
    }

    #[test]
    fn an_offer_below_the_shaders_bindings_is_refused_by_name() {
        let e = limits_within(&offer(8, 1 << 30), 16 << 20).expect_err("8 storage buffers");
        assert_eq!(e.limit, "max_storage_buffers_per_shader_stage");
        assert_eq!((e.needed, e.offered), (13, 8));
        assert_eq!(e.requested.max_storage_buffers_per_shader_stage, 13);
        assert_eq!(
            e.to_string(),
            "the adapter offers 8 max_storage_buffers_per_shader_stage, the frame's shaders need 13"
        );
    }
}
