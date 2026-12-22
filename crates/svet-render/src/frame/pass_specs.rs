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
    /// The pass's source: the prelude and its modules ([`compose`]).
    pub(crate) fn source(&self) -> String {
        compose(self.modules)
    }
}

const F16: Io = Io::Store(wgpu::TextureFormat::Rgba16Float);
const W: Group = Group::World;
const E: Group = Group::Empty;

pub(super) const P_TEMPORAL: usize = 0;
pub(super) const P_TEMPORAL_COUNTING: usize = 1;
pub(super) const P_LIGHT: usize = 2;
pub(super) const P_GRADIENT: usize = 3;
pub(super) const P_VARIANCE: usize = 4;
pub(super) const P_ATROUS: usize = 5;
pub(super) const P_COMPOSITE: usize = 6;
pub(super) const P_GATHER: usize = 7;
pub(super) const P_PROBE_TRACE: usize = 8;
pub(super) const P_PROBE_BLEND: usize = 9;
pub(super) const P_LIGHT_BARE: usize = 10;
pub(super) const P_LIGHT_STEPS: usize = 11;
pub(super) const P_LIGHT_ARMS: usize = 12;
pub(super) const P_LIGHT_BARE_ARMS: usize = 13;
pub(super) const P_SKY_AERIAL: usize = 14;
pub(super) const P_SKY_AERIAL_BRUTE: usize = 15;
pub(super) const P_SUN_HALF: usize = 16;
pub(super) const P_SUN_HALF_BARE: usize = 17;
pub(super) const P_SUN_HALF_ARMS: usize = 18;
pub(super) const P_SUN_HALF_BARE_ARMS: usize = 19;
pub(super) const P_SKY_SHAFT_PORTABLE: usize = 20;
pub(super) const P_SKY_SHAFT_FLOOR: usize = 21;
pub(super) const P_SKY_SHAFT_RICH: usize = 22;
pub(super) const P_LIQUID: usize = 23;

/// The aerial-perspective and near volumetric shaft passes' modules (`sky_aerial.wgsl`,
/// Plan 0155 Phase 3).
const SKY_AERIAL: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    SKY_ATMOSPHERE_WGSL,
    SKY_WGSL,
    SKY_AERIAL_WGSL,
];

/// The probe update's modules: its trace and blend share one source.
const PROBE_UPDATE: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    HITREC_WGSL,
    ENTITY_WGSL,
    LIGHT_WGSL,
    LIGHT_TABLE_FRAME_WGSL,
    EMISSIVE_WGSL,
    PROBE_GATHER_WGSL,
    PROBE_UPDATE_WGSL,
];

/// The light pass's modules, in each of its variants: the sky's join it alone of the passes
/// that compile `light.wgsl`, so the bake, the probe and the gradient passes take no sky term.
const LIGHT_MODULES: &[&str] = &[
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
    SKY_LIGHT_WGSL,
    KEY_HORIZON_WGSL,
    SHADE_WGSL,
];

/// Portable half-resolution 3D sun visibility pass's modules (`sun_half.wgsl`, ADR-0122).
const SUN_HALF_MODULES: &[&str] = &[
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
    SKY_LIGHT_WGSL,
    SUN_HALF_WGSL,
];

/// Every frame pass but the hit pass ([`Marcher`]) and the composite's FSR 2 variant
/// ([`composite_hdr_source`]), indexed by the `P_*` constants.
pub(crate) const PASSES: [PassSpec; 24] = [
    PassSpec {
        label: "temporal",
        modules: &[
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
        ],
        entry: "temporal",
        constants: &[],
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
                Io::Float,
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
    // The temporal pass with `COUNT_STORE` on, built on the first encode that counts
    // ([`LightStoreMut::set_count_store`]).
    PassSpec {
        label: "temporal counting",
        modules: &[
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
        ],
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
            E,
            Group::Own(&[
                Io::Float,
                Io::Uint,
                F16,
                F16,
                Io::ReadStorage,
                Io::Store(wgpu::TextureFormat::Rgba8Unorm),
                Io::Float,
            ]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "gradient",
        modules: &[
            COMMON_WGSL,
            MIRROR_WGSL,
            LOD_ORIGIN_CAMERA_WGSL,
            WALK_WGSL,
            HITREC_WGSL,
            ENTITY_WGSL,
            LIGHT_WGSL,
            LIGHT_TABLE_FRAME_WGSL,
            EMISSIVE_WGSL,
            GRADIENT_WGSL,
        ],
        entry: "gradient",
        constants: &[("ENTITY_SHADOWS", 1.0)],
        groups: &[W, E, E, Group::Own(&[Io::Float, Io::Uint, Io::Float, F16])],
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
            WALK_WGSL,
            HITREC_WGSL,
            SKY_ATMOSPHERE_WGSL,
            SKY_WGSL,
            NIGHT_WGSL,
            crate::color::COLOR_WGSL,
            COMPOSITE_TARGET_LDR_WGSL,
            COMPOSITE_WGSL,
        ],
        entry: "composite",
        constants: &[],
        groups: &[
            W,
            E,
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
                Io::Float,
                Io::ReadStorage,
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
    // The probe update's two dispatches (`probe_update.wgsl`).
    PassSpec {
        label: "probe_trace",
        modules: PROBE_UPDATE,
        entry: "probe_trace",
        constants: &[],
        groups: &[W, E, E, Group::Probes],
        lazy: true,
    },
    PassSpec {
        label: "probe_blend",
        modules: PROBE_UPDATE,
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
        groups: &[W, E, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    // The light pass with `COUNT_STEPS` and `WALK_ARMS` on, for the steps view, built on first use.
    PassSpec {
        label: "light counting",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("COUNT_STEPS", 1.0), ("WALK_ARMS", 1.0)],
        groups: &[W, E, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    // The light pass with `WALK_ARMS` on (the absorbing step in `walk.wgsl`), built when picked.
    PassSpec {
        label: "light (arms)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("ENTITY_SHADOWS", 1.0), ("WALK_ARMS", 1.0)],
        groups: &[W, E, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    PassSpec {
        label: "light (no entities, arms)",
        modules: LIGHT_MODULES,
        entry: "shade",
        constants: &[("ENTITIES", 0.0), ("WALK_ARMS", 1.0)],
        groups: &[W, E, Group::SharedWith(P_LIGHT)],
        lazy: true,
    },
    // The aerial-perspective volume, built while a sky is set and the aerial perspective on,
    // and its brute-force variant (`sky_aerial.wgsl`).
    PassSpec {
        label: "sky aerial",
        modules: SKY_AERIAL,
        entry: "sky_aerial",
        constants: &[],
        groups: &[W, E, Group::Own(&[Io::Float, F16, Io::Float])],
        lazy: true,
    },
    PassSpec {
        label: "sky aerial brute",
        modules: SKY_AERIAL,
        entry: "sky_aerial_brute",
        constants: &[],
        groups: &[W, E, Group::SharedWith(P_SKY_AERIAL)],
        lazy: true,
    },
    // Portable half-res 3D sun visibility pass (`sun_half.wgsl`, ADR-0122), lazy-built only
    // when `Profile::Portable` runs.
    PassSpec {
        label: "sun half",
        modules: SUN_HALF_MODULES,
        entry: "sun_half",
        constants: &[("ENTITY_SHADOWS", 1.0)],
        groups: &[
            W,
            E,
            Group::Own(&[
                Io::Float,
                Io::Uint,
                Io::Store(wgpu::TextureFormat::Rgba8Unorm),
            ]),
        ],
        lazy: true,
    },
    PassSpec {
        label: "sun half (no entities)",
        modules: SUN_HALF_MODULES,
        entry: "sun_half",
        constants: &[("ENTITIES", 0.0)],
        groups: &[W, E, Group::SharedWith(P_SUN_HALF)],
        lazy: true,
    },
    PassSpec {
        label: "sun half (arms)",
        modules: SUN_HALF_MODULES,
        entry: "sun_half",
        constants: &[("ENTITY_SHADOWS", 1.0), ("WALK_ARMS", 1.0)],
        groups: &[W, E, Group::SharedWith(P_SUN_HALF)],
        lazy: true,
    },
    PassSpec {
        label: "sun half (no entities, arms)",
        modules: SUN_HALF_MODULES,
        entry: "sun_half",
        constants: &[("ENTITIES", 0.0), ("WALK_ARMS", 1.0)],
        groups: &[W, E, Group::SharedWith(P_SUN_HALF)],
        lazy: true,
    },
    // Quarter-res near 3D-shadowed volumetric shafts (`sky_shaft` in sky_aerial.wgsl,
    // Plan 0155 Phase 3), stepped per profile with zero permanent settings knobs.
    PassSpec {
        label: "sky shaft (portable)",
        modules: SKY_AERIAL,
        entry: "sky_shaft",
        constants: &[("SHAFT_STEPS", 6.0)],
        groups: &[W, E, Group::SharedWith(P_SKY_AERIAL)],
        lazy: true,
    },
    PassSpec {
        label: "sky shaft (floor)",
        modules: SKY_AERIAL,
        entry: "sky_shaft",
        constants: &[("SHAFT_STEPS", 10.0)],
        groups: &[W, E, Group::SharedWith(P_SKY_AERIAL)],
        lazy: true,
    },
    PassSpec {
        label: "sky shaft (rich)",
        modules: SKY_AERIAL,
        entry: "sky_shaft",
        constants: &[("SHAFT_STEPS", 18.0)],
        groups: &[W, E, Group::SharedWith(P_SKY_AERIAL)],
        lazy: true,
    },
    // Optical liquid shading pass (`liquid.wgsl`, ADR-0029): lazy-built only on liquid worlds.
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
            LIQUID_WGSL,
        ],
        entry: "liquid",
        constants: &[],
        groups: &[
            W,
            E,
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
                (17, Io::ReadStorage),
            ]),
        ],
        lazy: true,
    },
];
