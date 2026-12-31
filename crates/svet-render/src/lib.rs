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
//! ([`headless_device`]) with the enclosed floor profile ([`RenderSettings::enclosed`]) and
//! written to `one_frame.png` beside the example's binary.
//!
#![doc = concat!("```no_run\n", include_str!("../examples/one_frame.rs"), "```")]
#![deny(unreachable_pub, unnameable_types)]

pub mod bake;
mod cache;
mod camera;
mod clouds;
mod color;
mod device;
pub mod entities;
pub mod exposure;
mod fall_map;
mod far_mesh;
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
mod lightning;
pub mod loading;
mod media;
mod night;
mod precip;
mod present;
mod probes;
mod readback;
mod rubble;
pub mod settings;
pub mod sky;
mod subvoxel;
#[cfg(feature = "test-support")]
pub mod test_support;
pub mod threads;
mod weather;

/// Readings: the readbacks of a texture or buffer, the march's step histogram and timer, the
/// bake queue step's stages and regimes, and the light summaries a getter returns. For tools
/// and tests that measure the renderer; the API it reads may change with what is measured.
pub mod debug {
    pub use crate::bake::held::{HeldBase, HeldPart, RadianceFrom};
    pub use crate::bake::queue::LightNotesProbe;
    pub use crate::bake::record::BRICK_CELL;
    pub use crate::bake::stages::{Regime, STEP_STAGES, StepStages, StepTally};
    pub use crate::bake::summary::{LightSummaries, ParentTable};
    pub use crate::fall_map::{
        FALL_CELL_M, FALL_MAP_BYTES, FALL_MAP_RES, FALL_SCRATCH_BYTES, FALL_SPAN_M, FALL_TILE_SIZE,
        FALL_TILE_SPAN_M, FALL_TILES_EDGE, FallMapStats, quantize_fall_slant,
    };
    pub use crate::frame::input_views;
    pub use crate::frame::readings::*;
    pub use crate::gpu_util::{
        compute_pipelines_created, pipeline_cache_data, pipelines_finished,
        render_pipelines_created, shader_modules_created,
    };
    pub use crate::gpu_world::readings::*;
    pub use crate::gpu_world::sun_term::{SunTermCauses, SunTileState};
    pub use crate::gpu_world::{BELT_CHUNK_BYTES, BinStats, slot_image_maker};
    pub use crate::probes::{ProbeRead, ProbeVolume};
    pub use crate::readback::{
        StepHistogram, THUMB_BYTES, THUMB_HEIGHT, THUMB_RING_SLOTS, THUMB_WIDTH, ThumbnailTap,
        read_buffer, read_float, read_r32i, read_rgba8, read_rgba16f, read_rgba16u, read_rgba32f,
        read_texels4, try_read_buffer, try_read_rgba8,
    };
    pub use crate::rubble::{
        CHIP_ALIVE, CHIP_SLEEPING, RUBBLE_CAPACITY_FULL, RUBBLE_CAPACITY_PORTABLE, RubbleChip,
    };
    pub use crate::subvoxel::SubvoxelStats;
}

/// Not API, and no semver promise: the GPU contract (the mirror's record and slot layout, the
/// bake's record and view constants and its record flags), the WGSL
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
    pub use crate::bake::queue::{DIG_FADE, FADE, LANDED_FALLBACK, LANDED_REFADED};
    pub use crate::bake::record::{
        BRICK_WORDS, FADE_AT, FADE_CHAIN, FADE_FROM, FADE_SHAPE, SUMMARY_AT, fade_weight,
        record_dig_visibility, record_sky_stale, record_sky_tint, record_sky_tint_baked,
        record_tier, record_visibility, rgb9e5_unpack, tone_level,
    };
    pub use crate::color::color_probe_source;
    pub use crate::device::headless_limits;
    pub use crate::entities::alloc::RangeAlloc;
    pub use crate::entities::instances::EntityInstances;
    pub use crate::entities::pool::{PoolUpload, VolumePool};
    pub use crate::exposure::contract::STATE_HELD;
    pub use crate::font8x8::{FONT, glyph};
    pub use crate::frame::{
        Bloom, ShaderSource, far_raster_pipeline, haze_walk, media_probe_source, shader_sources,
        shader_sources_for,
    };
    pub use crate::fsr2::{FSR2_PASSES, Fsr2, jitter_phases};
    pub use crate::gpu_world::{
        ABSENT, BELT_KEEP_CHUNKS, BIN_COUNT, BINS, BITS_WORDS, CLASS_MASK, CLASS_SHIFT, CLASS_WIDE,
        CLIP_UNIFORM_BIT, COLUMN_CELL, COLUMN_CELLS, COLUMN_NONE, EMPTY_BIT, ENTRY_WORD, FULL_BIT,
        HEADER_TRANSLUCENT_WORD, LIGHT_SAMPLE_BYTES, LOD_BIT, LOD_LEVEL_ENTRY, LightSample,
        MATERIAL_FLOATS, PAGE_BYTES, PAGE_UNITS, PLACEHOLDER_BYTES, RECORD_BYTES, RECORD_MASK,
        RECORD_WORDS, ShardLayout, SyncClock, SyncPoint, TRANSLUCENT_BIT, UNIT_BYTES, UNIT_MASK,
        UNIT_WORDS, bin_of, budget_for, class_code, exposed_emitters, payload_units, slot_units,
        slots_per_page,
    };
    pub use crate::media::{froxel_slice, froxel_z_m};
    pub use crate::probes::{MAX_AGE, ProbeUniform, TestProbe, WINDOW_FRAMES};
    pub use crate::subvoxel::{SUBVOXEL_DIR_EMPTY, SUBVOXEL_FREE_STACK_LEN};

    /// Reads back the sub-voxel allocator header, free-stack and directory words for pool audits.
    pub fn subvoxel_pool_audit(
        frame: &crate::Frame,
    ) -> (crate::subvoxel::SubvoxelStats, Vec<u32>, Vec<u32>) {
        frame.subvoxel_pool_audit()
    }

    /// Seeds `sv_buf.free_top`, runs `subvoxel_clamp`, and returns the resulting `free_top`.
    pub fn subvoxel_run_clamp(
        frame: &crate::Frame,
        world: &crate::GpuWorld,
        seed_free_top: i32,
    ) -> i32 {
        frame.subvoxel_run_clamp(world, seed_free_top)
    }

    /// Returns `(links_walk, links_mirror)` for compute pass `label` in `frame::PASSES`
    /// (Plan 0218 Phase 4).
    pub fn pass_links_walk_and_mirror(label: &str) -> (bool, bool) {
        let spec = crate::frame::PASSES
            .iter()
            .find(|p| p.label == label)
            .unwrap_or_else(|| panic!("unknown frame pass `{label}`"));
        (
            spec.modules.contains(&crate::frame::WALK_WGSL),
            spec.modules.contains(&crate::frame::MIRROR_WGSL),
        )
    }

    /// Compiles all 9 `LIGHT_MODULES` specialization variants on `frame` and returns the number
    /// of light variants built (Plan 0218 Phase 4).
    pub fn build_all_light_variants(frame: &crate::Frame) -> usize {
        frame.build_all_light_variants()
    }

    /// Builds one render pass's pipeline as the renderer builds it (its layout, targets and
    /// depth state), for a pipeline-creation reading outside the frame.
    pub fn render_pipeline(device: &wgpu::Device, label: &str) -> wgpu::RenderPipeline {
        match label {
            "far raster" => far_raster_pipeline(device),
            "lightning" => crate::lightning::lightning_pipeline(device),
            "precip" => crate::precip::precip_pipeline(device),
            "rubble draw" => crate::rubble::rubble_draw_pipeline(device),
            "thermal draw" => crate::frame::thermal::thermal_draw_pipeline(device),
            other => panic!(
                "{other}: unknown render pass label; wire its builder in internals::render_pipeline"
            ),
        }
    }

    /// The light pass, compiled after the walk's modules and before `emissive.wgsl`.
    pub const LIGHT_WGSL: &str = include_str!("shaders/light.wgsl");
    /// The visibility pair's functions, compiled before `temporal.wgsl`.
    pub const PAIR_WGSL: &str = include_str!("shaders/pair.wgsl");
    /// The key light's column horizon (the march over the column map, read at the hit), composed
    /// into the temporal and the light passes.
    pub const KEY_HORIZON_WGSL: &str = include_str!("shaders/key_horizon.wgsl");
    /// The temporal pass's reads of the light store, compiled before `temporal.wgsl`.
    pub const STORE_READ_WGSL: &str = include_str!("shaders/store_read.wgsl");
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
}

pub use bake::{BakeError, BakeSettings};
pub use cache::{CacheStatus, ColdReason, ShaderCache};
pub use camera::{Camera, View};
pub use clouds::{CloudQuality, Clouds};
pub use device::{
    DeviceError, DeviceFault, DeviceHealth, DevicePreference, LimitsError, headless_device,
};
pub use entities::{DisplayPose, EntityMirror, EntityUploadError, Mark, ModelHandle};
pub use frame::{
    FRAME_PASSES, Frame, FrameInput, FrameWarmup, Light, LightStore, LightStoreMut, LiquidParams,
    MAX_LIGHTS, MAX_WATER_IMPULSES, ModuleOverrides, PassTimer, RasterDrawn, Reloaded,
    SHADER_MODULES, ShaderError, SunTermRun, WATER_WAVE_RES, WATER_WAVE_TEXEL_M, Wave, WaveImpulse,
};
pub use gpu_world::{
    FarStats, GpuWorld, GpuWorldConfig, GpuWorldError, ImageHook, ImageHookStats, MirrorBudget,
    MirrorWindow, Packing, SyncStats,
};
pub use hud::HudOverlay;
pub use light::LightSettings;
pub use media::{MAX_MEDIA_VOLUMES, MediaVolume, VolumetricQuality};
pub use night::{
    BodyLook, MAX_SKY_BODIES, MoonMap, MoonMapError, Night, NightTint, SkyBodiesFull, SkyBody,
    Star, StarBand, StarCatalog, StarParams, Tail, TailAxis, celestial_to_world,
    moon_phase_illuminance, phase_angle,
};
pub use present::Presenter;
pub use rubble::GpuRubbleSpawn;
pub use settings::{Profile, RenderSettings};
pub use threads::ThreadPlan;
pub use weather::{
    DirectedStrike, MAX_WEATHER_ZONES, StormFront, StormSample, SurfaceMoisture, Weather,
    WeatherCycle, WeatherEvent, WeatherQuality, WeatherState, WeatherZone, WeatherZoneKind,
};
pub use {glam, wgpu};
