//! The frame's pass table: [`PASSES`] names each compute pass's modules, entry point,
//! pipeline-overridable constants, bind groups and lazy-build flag.

use super::*;

/// A bind group of a pass, at its index in [`PassSpec::groups`].
#[derive(Clone, Copy)]
pub(crate) enum Group {
    /// The world's group: the frame's parameters, the mirror and the lights.
    World,
    /// An index the pass does not bind.
    Empty,
    /// The pass's own bindings, numbered from 0.
    Own(&'static [Io]),
    /// The pass's own bindings at explicit binding numbers.
    OwnAt(&'static [(u32, Io)]),
    /// The layout of the pass at that index of [`PASSES`].
    SharedWith(usize),
    /// The probe volume's buffers and uniform.
    Probes,
    /// Cloud uniform + `cloud_frame` + `cloud_sky` (`@group(1)`, 2 sampled textures, ADR-0030).
    Clouds,
    /// Cloud uniform + `cloud_bsm` + `cloud_bsm_prev` (`@group(1)`, 2 sampled textures, ADR-0030).
    CloudsBsm,
    /// Cloud uniform only (`@group(1)`, 0 textures) for cloud producer passes.
    CloudsUniform,
}

/// One frame pass: its label, the WGSL modules its source joins in order, its entry point, its
/// pipeline-overridable constants, its bind groups from index 0, and whether its pipeline is
/// built on its first use rather than with the frame.
pub(crate) struct PassSpec {
    pub(crate) label: &'static str,
    pub(crate) modules: &'static [&'static str],
    pub(crate) entry: &'static str,
    pub(crate) constants: &'static [(&'static str, f64)],
    pub(crate) groups: &'static [Group],
    pub(crate) lazy: bool,
}

impl PassSpec {
    /// The pass's source: the precision prelude and its modules ([`compose_for`]).
    pub(crate) fn source_for(&self, shader_f16: bool) -> String {
        compose_for(self.modules, shader_f16)
    }

    /// The pass's source under `alias hf = f32;` ([`compose`]).
    #[cfg(test)]
    pub(crate) fn source(&self) -> String {
        self.source_for(false)
    }
}

const F16: Io = Io::Store(wgpu::TextureFormat::Rgba16Float);
const F16_3D: Io = Io::Store3d(wgpu::TextureFormat::Rgba16Float);
const RGBA8_3D: Io = Io::Store3d(wgpu::TextureFormat::Rgba8Unorm);
const R32: Io = Io::Store(wgpu::TextureFormat::R32Float);
const RG32: Io = Io::Store(wgpu::TextureFormat::Rg32Float);
const W: Group = Group::World;
const E: Group = Group::Empty;

pub(super) const P_TEMPORAL: usize = 0;
pub(super) const P_TEMPORAL_COUNTING: usize = 1;
pub(super) const P_LIGHT: usize = 2;
pub(super) const P_VARIANCE: usize = 3;
pub(super) const P_ATROUS: usize = 4;
pub(super) const P_COMPOSITE: usize = 5;
pub(super) const P_GATHER: usize = 6;
pub(super) const P_PROBE_TRACE: usize = 7;
pub(super) const P_PROBE_BLEND: usize = 8;
pub(super) const P_LIGHT_BARE: usize = 9;
pub(super) const P_LIGHT_STEPS: usize = 10;
pub(super) const P_LIGHT_ARMS: usize = 11;
pub(super) const P_LIGHT_BARE_ARMS: usize = 12;
pub(super) const P_SKY_AERIAL: usize = 13;
pub(super) const P_SKY_AERIAL_BRUTE: usize = 14;
pub(super) const P_LIQUID: usize = 15;
pub(super) const P_LIGHT_RICH: usize = 16;
pub(super) const P_LIGHT_RICH_BARE: usize = 17;
pub(super) const P_LIGHT_RICH_ARMS: usize = 18;
pub(super) const P_LIGHT_RICH_BARE_ARMS: usize = 19;
pub(super) const P_FROXEL_DEPTH: usize = 20;
pub(super) const P_FROXEL_SCATTER: usize = 21;
pub(super) const P_FROXEL_INTEGRATE: usize = 22;
pub(super) const P_WATER_BATHY: usize = 23;
pub(super) const P_WATER_WAVE: usize = 24;
pub(super) const P_CLOUD_NOISE_BASE: usize = 25;
pub(super) const P_CLOUD_NOISE_DETAIL: usize = 26;
pub(super) const P_CLOUD_NOISE_MIP: usize = 27;
pub(super) const P_CLOUD_SKY: usize = 28;
pub(super) const P_CLOUD_MARCH: usize = 29;
pub(super) const P_CLOUD_RECONSTRUCT: usize = 30;
pub(super) const P_CLOUD_BSM: usize = 31;
pub(super) const P_FALL_MAP_TRACE: usize = 32;
pub(super) const P_FALL_MAP_CLOSE: usize = 33;
pub(super) const P_FALL_MAP_SCATTER: usize = 34;
pub(super) const P_RUBBLE_STEP: usize = 35;
pub(super) const P_FAR_SKIRT: usize = 36;
pub(super) const P_SUBVOXEL_CLAMP: usize = 37;
pub(super) const P_SUBVOXEL_CLEAR: usize = 38;
pub(super) const P_SUBVOXEL_FILL: usize = 39;
pub(super) const P_TEMPORAL_FADING: usize = 40;

/// Temporal pass modules shared by steady-state (`P_TEMPORAL`, `STORE_FADING = false`), active
/// landing-fade (`P_TEMPORAL_FADING`, `STORE_FADING = true`) and counting (`P_TEMPORAL_COUNTING`)
/// pipelines (`temporal.wgsl`, ADR-0108, Plan 0110 Phase 1).
const TEMPORAL_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    HITREC_WGSL,
    EDITS_WGSL,
    SKY_ATMOSPHERE_WGSL,
    SKY_WGSL,
    PAIR_WGSL,
    KEY_HORIZON_WGSL,
    STORE_READ_WGSL,
    TEMPORAL_WGSL,
];

/// Toroidal sub-voxel vegetation fill & clear compute modules (`subvoxel_fill.wgsl`, ADR-0129).
const SUBVOXEL_FILL_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    crate::subvoxel::SUBVOXEL_FILL_WGSL,
];

/// Tier 3 GPU micro-rubble collision and floor-sleep compute modules (`rubble_step.wgsl`,
/// ADR-0138, Plan 0196 Phase 1).
const RUBBLE_STEP_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    crate::rubble::RUBBLE_STEP_WGSL,
];

/// Dirty-tile 0.2 m weather `FallMap` trace modules (`fall_map_trace.wgsl`, ADR-0031, Plan 0218
/// Phase 4).
const FALL_MAP_TRACE_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    WEATHER_WGSL,
    FALL_MAP_WGSL,
    FALL_MAP_TRACE_WGSL,
];

/// Walk-free `17 x 17` morphological closing and scatter modules (`fall_map.wgsl`, ADR-0031,
/// Plan 0218 Phase 4).
const FALL_MAP_UTIL_MODULES: &[&str] = &[COMMON_WGSL, FALL_MAP_WGSL];

/// Toroidal 2D shallow-water bathymetry scan modules (`water_bathy.wgsl`, ADR-0135, Plan 0218
/// Phase 4).
const WATER_BATHY_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    WATER_WAVE_WGSL,
    WATER_BATHY_WGSL,
];

/// Walk-free toroidal 2D shallow-water PDE step modules (`water_wave.wgsl`, ADR-0135, Plan 0218
/// Phase 4).
const WATER_WAVE_MODULES: &[&str] = &[COMMON_WGSL, WATER_WAVE_WGSL];

/// Walk-free modules composed by `froxel_depth` and `froxel_integrate` (ADR-0133).
const FROXEL_UTIL_MODULES: &[&str] = &[COMMON_WGSL, FROXEL_INTEGRATE_WGSL];

/// Modules composed by `froxel_scatter` (`froxel.wgsl`, ADR-0133).
const FROXEL_SCATTER_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    SKY_ATMOSPHERE_WGSL,
    SKY_WGSL,
    CLOUDS_COMMON_WGSL,
    WEATHER_WGSL,
    FROXEL_INTEGRATE_WGSL,
    FROXEL_COMMON_WGSL,
    FROXEL_WGSL,
];

/// The aerial-perspective passes' modules (`sky_aerial.wgsl`, ADR-0030, ADR-0133).
const SKY_AERIAL: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    SKY_ATMOSPHERE_WGSL,
    SKY_WGSL,
    CLOUDS_COMMON_WGSL,
    WEATHER_WGSL,
    SKY_AERIAL_WGSL,
];

/// The probe trace pass's modules (`probe_trace.wgsl`, ADR-0023, Plan 0218 Phase 4).
const PROBE_TRACE_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    HITREC_WGSL,
    ENTITY_WGSL,
    LIGHT_WGSL,
    LIGHT_TABLE_FRAME_WGSL,
    EMISSIVE_WGSL,
    WEATHER_WGSL,
    PROBE_GATHER_WGSL,
    PROBE_UPDATE_WGSL,
    PROBE_TRACE_WGSL,
];

/// Walk-free probe octahedral irradiance/visibility blend modules (`probe_update.wgsl`,
/// ADR-0023, Plan 0218 Phase 4).
const PROBE_BLEND_MODULES: &[&str] = &[
    COMMON_WGSL,
    HITREC_WGSL,
    PROBE_GATHER_WGSL,
    PROBE_UPDATE_WGSL,
];

/// The light pass's modules, in each of its variants: the sky's join it alone of the passes
/// that compile `light.wgsl`, so the bake and the probe passes take no sky term.
pub(super) const LIGHT_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    HITREC_WGSL,
    ENTITY_WGSL,
    LIGHT_WGSL,
    LIGHT_TABLE_FRAME_WGSL,
    EMISSIVE_WGSL,
    SKY_ATMOSPHERE_WGSL,
    SKY_WGSL,
    CLOUDS_COMMON_WGSL,
    SKY_LIGHT_WGSL,
    KEY_HORIZON_WGSL,
    SHADE_WGSL,
];

/// Every frame pass but the hit pass ([`Marcher`]) and the composite's FSR 2 variant
/// (`composite_hdr_compose`), indexed by the `P_*` constants.
pub(crate) const PASSES: [PassSpec; 41] = [
    // Steady-state temporal pass with `STORE_FADING` specialized false (Plan 0110 Phase 1) so
    // landing-fade double-taps fold out when `bake::Store` holds zero fading blocks.
    PassSpec {
        label: "temporal",
        modules: TEMPORAL_MODULES,
        entry: "temporal",
        constants: &[("STORE_FADING", 0.0)],
        groups: &[
            W,
            E,
            Group::Own(&[
                Io::Float,
                Io::Uint,
                Io::Float,
                Io::Uint,
                Io::Float,
                Io::Float,
                Io::Float,
                F16,
                F16,
                Io::Uniform,
                Io::ReadStorage,
                Io::Storage,
                Io::Float,
                Io::Float,
                F16,
                Io::ReadStorage,
                Io::Float,
                Io::Float,
                F16,
            ]),
        ],
        lazy: false,
    },
    // The temporal pass with `COUNT_STORE` on (and default `STORE_FADING = true`), built on the
    // first encode that counts ([`LightStoreMut::set_count_store`]).
    PassSpec {
        label: "temporal counting",
        modules: TEMPORAL_MODULES,
        entry: "temporal",
        constants: &[("COUNT_STORE", 1.0)],
        groups: &[W, E, Group::SharedWith(P_TEMPORAL)],
        lazy: true,
    },
    // The light pass (`shade`) that walks the entities, built by
    // [`Pipelines::prepare_entities`] or else on the first encode that runs it.
    PassSpec {
        label: "light",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("ENTITY_SHADOWS", 1.0)],
        groups: &[
            W,
            Group::CloudsBsm,
            Group::Own(&[
                Io::Float,
                Io::Uint,
                F16,
                F16,
                Io::ReadStorage,
                Io::Store(wgpu::TextureFormat::Rgba8Unorm),
                F16,
                Io::Uniform,
                Io::Uniform,
                Io::ReadStorage,
            ]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "variance",
        modules: &[
            COMMON_WGSL,
            HITREC_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            ATROUS_WGSL,
        ],
        entry: "variance",
        constants: &[],
        groups: &[
            W,
            E,
            Group::OwnAt(&[
                (0, Io::Float),
                (1, Io::Uint),
                (2, Io::Float),
                (3, Io::Float),
                (4, F16),
                (9, Io::Float),
                (10, Io::Float),
                (11, Io::Float),
                (12, Io::ReadStorage),
            ]),
        ],
        lazy: false,
    },
    PassSpec {
        label: "atrous",
        modules: &[
            COMMON_WGSL,
            HITREC_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            ATROUS_WGSL,
        ],
        entry: "atrous",
        constants: &[],
        groups: &[
            W,
            E,
            Group::OwnAt(&[
                (0, Io::Float),
                (1, Io::Uint),
                (2, Io::Float),
                (5, F16),
                (6, Io::Uniform),
                (7, Io::Float),
                (8, Io::Float),
                (10, Io::Float),
            ]),
        ],
        lazy: false,
    },
    PassSpec {
        label: "composite",
        modules: &[
            COMMON_WGSL,
            MIRROR_WGSL,
            LOD_ORIGIN_CAMERA_WGSL,
            HITREC_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            NIGHT_WGSL,
            crate::color::COLOR_WGSL,
            CLOUDS_COMMON_WGSL,
            WEATHER_WGSL,
            COMPOSITE_TARGET_LDR_WGSL,
            TONE_MAP_WGSL,
            COMPOSITE_WGSL,
        ],
        entry: "composite",
        constants: &[],
        groups: &[
            W,
            Group::Clouds,
            Group::Own(&[
                Io::Float,
                Io::Uint,
                Io::Float,
                Io::Float,
                Io::Store(wgpu::TextureFormat::Rgba8Unorm),
                Io::Float,
                Io::Float,
                Io::Float,
                Io::Storage,
                Io::Uint,
                Io::Float,
                Io::Float,
                Io::Float,
                Io::Uniform,
                Io::ReadStorage,
                Io::Float,
                Io::Float3d,
                Io::ReadStorage,
                Io::Float,
                Io::Float,
            ]),
        ],
        lazy: false,
    },
    PassSpec {
        label: "gather",
        modules: &[COMMON_WGSL, HITREC_WGSL, PROBE_GATHER_WGSL],
        entry: "gather",
        constants: &[],
        groups: &[W, E, Group::Own(&[Io::Float, Io::Uint, F16]), Group::Probes],
        lazy: true,
    },
    // The probe update's two dispatches (`probe_trace.wgsl` + `probe_update.wgsl`).
    PassSpec {
        label: "probe_trace",
        modules: PROBE_TRACE_MODULES,
        entry: "probe_trace",
        constants: &[],
        groups: &[W, E, E, Group::Probes],
        lazy: true,
    },
    PassSpec {
        label: "probe_blend",
        modules: PROBE_BLEND_MODULES,
        entry: "probe_blend",
        constants: &[],
        groups: &[W, E, E, Group::Probes],
        lazy: true,
    },
    // The light pass with `ENTITIES` false (`entity.wgsl`): the frame's light pass while no
    // entity part is drawn ([`Frame::light_pipeline`]), built on its first use or by
    // [`Pipelines::prepare_entities`].
    PassSpec {
        label: "light (no entities)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("ENTITIES", 0.0)],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    // The light pass with `COUNT_STEPS` and `WALK_ARMS` on, for the steps view, built on first use.
    PassSpec {
        label: "light counting",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("COUNT_STEPS", 1.0), ("WALK_ARMS", 1.0)],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    // The light pass with `WALK_ARMS` on (the absorbing step in `walk.wgsl`), built when picked.
    PassSpec {
        label: "light (arms)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("ENTITY_SHADOWS", 1.0), ("WALK_ARMS", 1.0)],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    PassSpec {
        label: "light (no entities, arms)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("ENTITIES", 0.0), ("WALK_ARMS", 1.0)],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    // The aerial-perspective volume, built while a sky is set and the aerial perspective on,
    // and its brute-force variant (`sky_aerial.wgsl`).
    PassSpec {
        label: "sky aerial",
        modules: SKY_AERIAL,
        entry: "sky_aerial",
        constants: &[],
        groups: &[
            W,
            Group::CloudsBsm,
            Group::Own(&[Io::Float, F16, Io::Float, Io::Uniform]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "sky aerial brute",
        modules: SKY_AERIAL,
        entry: "sky_aerial_brute",
        constants: &[],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_SKY_AERIAL)],
        lazy: true,
    },
    // Optical liquid shading pass (`liquid.wgsl`, ADR-0029, ADR-0146): lazy-built only on liquid worlds.
    PassSpec {
        label: "liquid",
        modules: &[
            COMMON_WGSL,
            MIRROR_WGSL,
            LOD_ORIGIN_CAMERA_WGSL,
            WALK_WGSL,
            HITREC_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            NIGHT_WGSL,
            CLOUDS_COMMON_WGSL,
            LIQUID_WAVES_WGSL,
            LIQUID_OPTICS_WGSL,
            LIQUID_WGSL,
        ],
        entry: "liquid",
        constants: &[],
        groups: &[
            W,
            Group::Clouds,
            Group::OwnAt(&[
                (0, Io::Float),
                (1, Io::Uint),
                (2, Io::ReadStorage),
                (3, Io::Float),
                (4, Io::Float),
                (5, Io::Float),
                (6, Io::Float),
                (7, Io::Float),
                (8, Io::Uniform),
                (9, F16),
                (10, F16),
                (11, Io::Uint),
                (12, Io::ReadStorage),
                (13, Io::UintArray),
                (14, Io::Float),
                (15, Io::Float),
                (16, Io::Float),
                (17, Io::ReadStorage),
                (18, Io::Uniform),
            ]),
        ],
        lazy: true,
    },
    // `Profile::Rich` light pass variants with `GLOSSY_REFLECT = true` (ADR-0128), lazy-built
    // only when `Profile::Rich` runs so `Floor` pipelines keep `march_material = false` and
    // zero reflection-march register pressure.
    PassSpec {
        label: "light (rich)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("ENTITY_SHADOWS", 1.0), ("GLOSSY_REFLECT", 1.0)],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    PassSpec {
        label: "light (rich, no entities)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("ENTITIES", 0.0), ("GLOSSY_REFLECT", 1.0)],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    PassSpec {
        label: "light (rich, arms)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[
            ("ENTITY_SHADOWS", 1.0),
            ("WALK_ARMS", 1.0),
            ("GLOSSY_REFLECT", 1.0),
        ],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    PassSpec {
        label: "light (rich, no entities, arms)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[
            ("ENTITIES", 0.0),
            ("WALK_ARMS", 1.0),
            ("GLOSSY_REFLECT", 1.0),
        ],
        groups: &[W, Group::CloudsBsm, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    // World-meter 3D froxel participating-media passes (`froxel_integrate.wgsl` + `froxel.wgsl`,
    // ADR-0133, Plan 0180).
    PassSpec {
        label: "froxel depth",
        modules: FROXEL_UTIL_MODULES,
        entry: "froxel_depth",
        constants: &[],
        groups: &[
            W,
            E,
            Group::OwnAt(&[(0, Io::Float), (1, Io::Float), (2, RG32), (3, Io::Uniform)]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "froxel scatter",
        modules: FROXEL_SCATTER_MODULES,
        entry: "froxel_scatter",
        constants: &[],
        groups: &[
            W,
            Group::CloudsBsm,
            Group::OwnAt(&[
                (3, Io::Uniform),
                (4, Io::Uniform),
                (5, Io::Float),
                (6, Io::Float),
                (7, Io::Float3d),
                (8, F16_3D),
            ]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "froxel integrate",
        modules: FROXEL_UTIL_MODULES,
        entry: "froxel_integrate",
        constants: &[],
        groups: &[
            W,
            E,
            Group::OwnAt(&[(3, Io::Uniform), (9, Io::Float3d), (10, F16_3D)]),
        ],
        lazy: true,
    },
    // Toroidal 2D shallow-water bathymetry refresh and PDE step (`water_bathy.wgsl` +
    // `water_wave.wgsl`, ADR-0135): lazy-built only on liquid worlds (`+0` startup pipelines on
    // dry worlds).
    PassSpec {
        label: "water bathy",
        modules: WATER_BATHY_MODULES,
        entry: "water_bathy",
        constants: &[],
        groups: &[
            W,
            E,
            Group::OwnAt(&[(0, RG32), (1, Io::Float), (2, RG32), (3, Io::Uniform)]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "water wave",
        modules: WATER_WAVE_MODULES,
        entry: "water_wave_step",
        constants: &[],
        groups: &[
            W,
            E,
            Group::OwnAt(&[(1, Io::Float), (2, RG32), (3, Io::Uniform), (5, Io::Float)]),
        ],
        lazy: true,
    },
    // One-time seeded 3D cloud noise generators and mip downsampler (`cloud_noise.wgsl`, ADR-0030).
    PassSpec {
        label: "cloud noise base",
        modules: &[CLOUDS_COMMON_WGSL, CLOUD_NOISE_WGSL],
        entry: "cloud_noise_base",
        constants: &[],
        groups: &[E, Group::CloudsUniform, Group::OwnAt(&[(0, RGBA8_3D)])],
        lazy: true,
    },
    PassSpec {
        label: "cloud noise detail",
        modules: &[CLOUDS_COMMON_WGSL, CLOUD_NOISE_WGSL],
        entry: "cloud_noise_detail",
        constants: &[],
        groups: &[
            E,
            Group::CloudsUniform,
            Group::SharedWith(P_CLOUD_NOISE_BASE),
        ],
        lazy: true,
    },
    PassSpec {
        label: "cloud noise mip",
        modules: &[CLOUDS_COMMON_WGSL, CLOUD_NOISE_WGSL],
        entry: "cloud_noise_mip",
        constants: &[],
        groups: &[
            E,
            Group::CloudsUniform,
            Group::OwnAt(&[(1, Io::Float3d), (2, RGBA8_3D)]),
        ],
        lazy: true,
    },
    // Low-res 192 x 64 upper-hemisphere cloud + cirrus LUT (`cloud_sky.wgsl`, ADR-0030, ADR-0134).
    PassSpec {
        label: "cloud sky",
        modules: &[
            COMMON_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            CLOUDS_COMMON_WGSL,
            WEATHER_WGSL,
            CLOUD_SKY_WGSL,
        ],
        entry: "cloud_sky",
        constants: &[],
        groups: &[
            W,
            Group::CloudsUniform,
            Group::Own(&[Io::Float3d, Io::Float3d, F16]),
        ],
        lazy: true,
    },
    // Quarter-res 2x2 amortised volumetric cumulus march (`cloud_march.wgsl`, ADR-0030, ADR-0134).
    PassSpec {
        label: "cloud march",
        modules: &[
            COMMON_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            CLOUDS_COMMON_WGSL,
            WEATHER_WGSL,
            CLOUD_MARCH_WGSL,
        ],
        entry: "cloud_march",
        constants: &[],
        groups: &[
            W,
            Group::CloudsUniform,
            Group::Own(&[
                Io::Float3d,
                Io::Float3d,
                Io::Uniform,
                F16,
                R32,
                Io::Float,
                Io::Float,
            ]),
        ],
        lazy: true,
    },
    // Quarter-res temporal cloud reconstruction (`cloud_reconstruct.wgsl`, ADR-0030).
    PassSpec {
        label: "cloud reconstruct",
        modules: &[
            COMMON_WGSL,
            HITREC_WGSL,
            CLOUDS_COMMON_WGSL,
            CLOUD_RECONSTRUCT_WGSL,
        ],
        entry: "cloud_reconstruct",
        constants: &[],
        groups: &[
            W,
            Group::CloudsUniform,
            Group::Own(&[
                Io::Float,
                Io::Float,
                Io::Float,
                Io::Float,
                F16,
                R32,
                Io::Float,
                Io::Float,
            ]),
        ],
        lazy: true,
    },
    // World-snapped 512 x 512 Beer Shadow Map (`cloud_bsm.wgsl`, ADR-0030).
    PassSpec {
        label: "cloud bsm",
        modules: &[
            COMMON_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            CLOUDS_COMMON_WGSL,
            CLOUD_BSM_WGSL,
        ],
        entry: "cloud_bsm",
        constants: &[],
        groups: &[W, Group::CloudsUniform, Group::SharedWith(P_CLOUD_SKY)],
        lazy: true,
    },
    // Dirty-tile 0.2 m weather FallMap trace, 17x17 closing and scatter (`fall_map_trace.wgsl`
    // + `fall_map.wgsl`, ADR-0031).
    PassSpec {
        label: "fall map trace",
        modules: FALL_MAP_TRACE_MODULES,
        entry: "fall_map_trace",
        constants: &[],
        groups: &[W, E, Group::OwnAt(&[(0, RG32), (1, Io::Uniform)])],
        lazy: true,
    },
    PassSpec {
        label: "fall map close",
        modules: FALL_MAP_UTIL_MODULES,
        entry: "fall_map_close",
        constants: &[],
        groups: &[
            W,
            E,
            Group::OwnAt(&[(1, Io::Uniform), (2, Io::Float), (3, Io::Storage)]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "fall map scatter",
        modules: FALL_MAP_UTIL_MODULES,
        entry: "fall_map_scatter",
        constants: &[],
        groups: &[
            W,
            E,
            Group::OwnAt(&[(0, RG32), (1, Io::Uniform), (4, Io::ReadStorage)]),
        ],
        lazy: true,
    },
    // Tier 3 GPU micro-rubble ballistic step, mirror bitmask bounce and sleep (`rubble_step.wgsl`,
    // ADR-0138): lazy-built only after the first non-empty `Frame::push_rubble`.
    PassSpec {
        label: "rubble step",
        modules: RUBBLE_STEP_MODULES,
        entry: "rubble_step",
        constants: &[],
        groups: &[W, E, Group::Own(&[Io::Uniform, Io::Storage])],
        lazy: true,
    },
    // Tier 2 toroidal 2.5D heightfield far skirt (`far_skirt.wgsl`, ADR-0142, Plan 0202).
    PassSpec {
        label: "far skirt",
        modules: &[
            COMMON_WGSL,
            HITREC_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            CLOUDS_COMMON_WGSL,
            WEATHER_WGSL,
            FAR_SKIRT_WGSL,
        ],
        entry: "far_skirt",
        constants: &[],
        groups: &[
            W,
            Group::CloudsBsm,
            Group::Own(&[
                Io::UintArray,
                Io::Uniform,
                Io::Float,
                Io::Uint,
                Io::Float,
                Io::Uniform,
                F16,
                Io::Uint,
            ]),
        ],
        lazy: true,
    },
    // Toroidal sub-voxel vegetation clamp, clear and fill passes (`subvoxel_fill.wgsl`, ADR-0129):
    // lazy-built only when `RenderSettings::grass != Grass::Off`.
    PassSpec {
        label: "subvoxel clamp",
        modules: SUBVOXEL_FILL_MODULES,
        entry: "subvoxel_clamp",
        constants: &[],
        groups: &[
            W,
            E,
            Group::Own(&[Io::Uniform, Io::Storage, Io::ReadStorage]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "subvoxel clear",
        modules: SUBVOXEL_FILL_MODULES,
        entry: "subvoxel_clear",
        constants: &[],
        groups: &[W, E, Group::SharedWith(P_SUBVOXEL_CLAMP)],
        lazy: true,
    },
    PassSpec {
        label: "subvoxel fill",
        modules: SUBVOXEL_FILL_MODULES,
        entry: "subvoxel_fill",
        constants: &[],
        groups: &[W, E, Group::SharedWith(P_SUBVOXEL_CLAMP)],
        lazy: true,
    },
    // Active-fade temporal pass (`STORE_FADING = true`, ADR-0108, Plan 0110 Phase 1): dispatched
    // while `bake::Store` holds at least one fading block, warmed by [`Frame::prepare_startup`]
    // or built lazily on first active fade.
    PassSpec {
        label: "temporal fading",
        modules: TEMPORAL_MODULES,
        entry: "temporal",
        constants: &[],
        groups: &[W, E, Group::SharedWith(P_TEMPORAL)],
        lazy: true,
    },
];
