//! The WGSL modules the passes are composed from, the prelude of constants Rust defines, and
//! the one list of every composed source ([`shader_sources`]).
//!
//! A pass's source is [`prelude`] then the modules it uses, joined by newlines: `common.wgsl`
//! (the views, `Params`, group 0, the pixel helpers), `mirror.wgsl` (the mirror's decode),
//! `walk.wgsl` (the voxel walk), `hitrec.wgsl` (the hit record and the store's taps),
//! `entity.wgsl` (the entity walk), `hit.wgsl` (the hit pass alone), `emissive.wgsl` (the emissive
//! estimator, after `light.wgsl`), `sky_light.wgsl` and `shade.wgsl` (the light pass's sky
//! terms and its entry, after the sky's modules) and `edits.wgsl` (the edit boxes). A module's identifiers are
//! global to every pass that joins it, so a clash is a naga error, which
//! [`shader_sources`]'s validation finds headless.

use std::fmt::Write as _;

use super::sky::AERIAL_XY;
use super::thermal::{TD_AUTO_EXPOSURE, TD_IDENTITY_TONE};
use super::*;
use crate::bake::{
    BRICK_WORDS, DIG_HELD_SHIFT, SKY_STALE, SKY_TINT_BAKED, STORE_FLAGS, STORE_TABLE, TABLE_COARSE,
    TABLE_FADING, TABLE_FIRST, TINT_WORD, VIS_BAKED, VIS_WORD,
};
use crate::clouds::{
    CLOUD_FLAG_ACTIVE, CLOUD_FLAG_BSM, CLOUD_FLAG_CIRRUS, CLOUD_FLAG_CUMULUS,
    CLOUD_FLAG_EVERY_PIXEL, CLOUD_FLAG_SKY_LUT,
};
use crate::color::COLOR_WORDS;
use crate::entities::ENTITY_STACK;
use crate::exposure::STATE_HELD;
use crate::gpu_world::{
    ABSENT, CLASS_SHIFT, CLASS_WIDE, CLIP_UNIFORM_BIT, EMPTY_BIT, ENTRY_WORD, FULL_BIT,
    HEADER_TRANSLUCENT_WORD, LIQUID_ONLY_BIT, LOD_BIT, MATERIAL_MASK, RECORD_MASK, RECORD_WORDS,
    TRANSLUCENT_BIT, UNIT_MASK, UNIT_WORDS,
};
use crate::night::{
    BODY_HAS_TAIL, BODY_LIT, BODY_TAIL_AWAY_FROM_SUN, MAX_SKY_BODIES, NIGHT_BODIES_BASE,
    NIGHT_CELLS, NIGHT_CUBE_RES, NIGHT_MOON_DISC, NIGHT_MOON_LIT, NIGHT_OFFSETS_BASE, NIGHT_ON,
    NIGHT_STARS_BASE, NIGHT_TINT_ON,
};
use crate::probes::{MOVED_BIT, TOUCHED_BIT};
use crate::rubble::{
    CHIP_ALIVE, CHIP_SLEEPING, RD_AUTO_EXPOSURE, RD_IDENTITY_TONE, RD_LAMP_ON, RD_SHADOWS,
    RUBBLE_MAX_WAKE_BOXES,
};
use crate::sky::{SKY_AERIAL, SKY_AERIAL_BRUTE, SKY_KEY, SKY_MULTISCATTER, SKY_ON, SKY_UNIFORM};
use crate::subvoxel::{
    SUBVOXEL_DIR_BASE, SUBVOXEL_DIR_EMPTY, SUBVOXEL_FREE_STACK_LEN, SUBVOXEL_MAX_BLADE_VOX,
    SUBVOXEL_POOL_BASE, SUBVOXEL_SLOT_HEADER_WORDS,
};
use crate::weather::{
    MAX_WEATHER_ZONES, WEATHER_FLAG_ACTIVE, WEATHER_FLAG_FALL_MAP, WEATHER_FLAG_FLASH,
    WEATHER_FLAG_POCKET, WEATHER_FLAG_PRECIP, WEATHER_FLAG_STORM_FRONT, WEATHER_FLAG_ZONES,
};
use svet_world::MaterialFlags;

pub(crate) const COMMON_WGSL: &str = include_str!("../shaders/common.wgsl");
pub(crate) const TONE_MAP_WGSL: &str = include_str!("../shaders/tone_map.wgsl");
pub(crate) const MIRROR_WGSL: &str = include_str!("../shaders/mirror.wgsl");
pub(crate) const LOD_ORIGIN_CAMERA_WGSL: &str = include_str!("../shaders/lod_origin_camera.wgsl");
pub(crate) const LIGHT_TABLE_FRAME_WGSL: &str = include_str!("../shaders/light_table_frame.wgsl");
pub(crate) const COMPOSITE_TARGET_LDR_WGSL: &str =
    include_str!("../shaders/composite_target_ldr.wgsl");
pub(crate) const COMPOSITE_TARGET_HDR_WGSL: &str =
    include_str!("../shaders/composite_target_hdr.wgsl");
pub(crate) const FAR_RASTER_WGSL: &str = include_str!("../shaders/far_raster.wgsl");
pub(crate) const WALK_WGSL: &str = include_str!("../shaders/walk.wgsl");
pub(crate) const HITREC_WGSL: &str = include_str!("../shaders/hitrec.wgsl");
pub(crate) const HIT_WGSL: &str = include_str!("../shaders/hit.wgsl");
pub(crate) const LIQUID_WAVES_WGSL: &str = include_str!("../shaders/liquid_waves.wgsl");
pub(crate) const LIQUID_OPTICS_WGSL: &str = include_str!("../shaders/liquid_optics.wgsl");
pub(crate) const LIQUID_WGSL: &str = include_str!("../shaders/liquid.wgsl");
pub(crate) const WATER_WAVE_WGSL: &str = include_str!("../shaders/water_wave.wgsl");
pub(crate) const FAR_FIELD_WGSL: &str = include_str!("../shaders/far_field.wgsl");
pub(crate) const SUN_TERM_WGSL: &str = include_str!("../shaders/sun_term.wgsl");
pub(crate) const EMISSIVE_WGSL: &str = include_str!("../shaders/emissive.wgsl");
pub(crate) const EDITS_WGSL: &str = include_str!("../shaders/edits.wgsl");
pub(crate) const ENTITY_WGSL: &str = include_str!("../shaders/entity.wgsl");
pub(crate) const SKY_LIGHT_WGSL: &str = include_str!("../shaders/sky_light.wgsl");
pub(crate) const SHADE_WGSL: &str = include_str!("../shaders/shade.wgsl");

/// The hit pass's modules: static prefiltered far normals (`sun_term.wgsl`) and the far field's
/// raster adopt (`far_field.wgsl`), all bindings in group 0.
pub(crate) const HIT_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    HITREC_WGSL,
    ENTITY_WGSL,
    SKY_ATMOSPHERE_WGSL,
    SKY_WGSL,
    SUN_TERM_WGSL,
    FAR_FIELD_WGSL,
    LIQUID_WAVES_WGSL,
    crate::subvoxel::SUBVOXEL_WALK_WGSL,
    HIT_WGSL,
];

/// The constants the shaders share with Rust, by their WGSL names, every one a `u32`. Each is
/// written into [`prelude`] from its Rust definition, so no shader spells one as a literal.
/// The slot words are words of a slot from its first unit: the opaque line is unit 0, the
/// header unit 1 and the payload from unit 2.
pub(crate) const PRELUDE: &[(&str, u32)] = &[
    // The mirror's layout (`gpu_world`).
    ("ABSENT", ABSENT),
    ("FULL_BIT", FULL_BIT),
    ("LOD_BIT", LOD_BIT),
    ("EMPTY_BIT", EMPTY_BIT),
    ("RECORD_MASK", RECORD_MASK),
    ("TRANSLUCENT_BIT", TRANSLUCENT_BIT),
    ("LIQUID_ONLY_BIT", LIQUID_ONLY_BIT),
    ("CLIP_UNIFORM_BIT", CLIP_UNIFORM_BIT),
    ("MATERIAL_MASK", MATERIAL_MASK),
    ("UNIT_MASK", UNIT_MASK),
    ("CLASS_SHIFT", CLASS_SHIFT),
    ("CLASS_WIDE", CLASS_WIDE),
    ("UNIT_WORDS", UNIT_WORDS as u32),
    ("RECORD_WORDS", RECORD_WORDS as u32),
    ("ENTRY_WORD", ENTRY_WORD as u32),
    ("HEADER_WORD", UNIT_WORDS as u32),
    ("HEADER_TRANSLUCENT_WORD", HEADER_TRANSLUCENT_WORD as u32),
    ("PAYLOAD_WORD", 2 * UNIT_WORDS as u32),
    ("MATERIAL_TRANSLUCENT", MaterialFlags::TRANSLUCENT.0),
    ("MATERIAL_LIQUID", MaterialFlags::LIQUID.0),
    // `Params.flags` and `Params.lighting` (`frame/settings.rs`).
    ("MAX_VIEWS", MAX_VIEWS as u32),
    ("MAX_EDITS", MAX_EDITS as u32),
    ("FLAG_SHADOWS", FLAG_SHADOWS),
    ("FLAG_MASKS", FLAG_MASKS),
    ("NORMAL_SHIFT", NORMAL_SHIFT),
    ("VIEW_SHIFT", VIEW_SHIFT),
    ("FLAG_SKIPS", FLAG_SKIPS),
    ("FLAG_CUTAWAY", FLAG_CUTAWAY),
    ("FLAG_FAR_LEVELS", FLAG_FAR_LEVELS),
    ("FLAG_ANY_MARKS", FLAG_ANY_MARKS),
    ("FLAG_COLOR_SPECKLE", FLAG_COLOR_SPECKLE),
    ("FLAG_COLOR_DRIFT", FLAG_COLOR_DRIFT),
    ("FLAG_COLOR_RAMP", FLAG_COLOR_RAMP),
    ("FLAG_COLOR_GRAIN", FLAG_COLOR_GRAIN),
    ("FLAG_COLOR_DRIFT_OCTAVE", FLAG_COLOR_DRIFT_OCTAVE),
    ("COLOR_WORDS", COLOR_WORDS as u32),
    ("LIGHTING_LAMP", LIGHTING_LAMP),
    ("LIGHTING_DIRECT", LIGHTING_DIRECT),
    ("LIGHTING_FILTER_OFF", LIGHTING_FILTER_OFF),
    ("LIGHTING_IDENTITY_TONE_MAP", LIGHTING_IDENTITY_TONE_MAP),
    ("LIGHTING_EMISSION_CHANGED", LIGHTING_EMISSION_CHANGED),
    ("LIGHTING_LIGHTS_CHANGED", LIGHTING_LIGHTS_CHANGED),
    ("LIGHTING_SKY_CHANGED", LIGHTING_SKY_CHANGED),
    ("LIGHTING_INDIRECT", LIGHTING_INDIRECT),
    ("LIGHTING_AUTO_EXPOSURE", LIGHTING_AUTO_EXPOSURE),
    ("LIGHTING_HOOK_KEY_OFF", LIGHTING_HOOK_KEY_OFF),
    ("LIGHTING2_ENTITY_SUN", LIGHTING2_ENTITY_SUN),
    ("LIGHTING2_LIQUID", LIGHTING2_LIQUID),
    ("LIGHTING2_FROXEL", LIGHTING2_FROXEL),
    ("LIGHTING2_FROXEL_SKY_MISS", LIGHTING2_FROXEL_SKY_MISS),
    ("LIGHTING2_WATER_REFL_SHIFT", LIGHTING2_WATER_REFL_SHIFT),
    ("WATER_REFL_SKY", WATER_REFL_SKY),
    ("WATER_REFL_COARSE", WATER_REFL_COARSE),
    ("WATER_REFL_FULL", WATER_REFL_FULL),
    ("LIGHTING2_HOOK_FAR_NORMAL_UP", LIGHTING2_HOOK_FAR_NORMAL_UP),
    ("LIGHTING2_HOOK_FAR_LIT", LIGHTING2_HOOK_FAR_LIT),
    ("LIGHTING2_HOOK_FAR_MATERIAL", LIGHTING2_HOOK_FAR_MATERIAL),
    ("LIGHTING2_HOOK_FAR_WINDOW_UP", LIGHTING2_HOOK_FAR_WINDOW_UP),
    ("HORIZON_AZIMUTHS", HORIZON_AZIMUTHS),
    ("LIGHTING_HOOK_ANY_HISTORY", LIGHTING_HOOK_ANY_HISTORY),
    ("LIGHTING_SHADOW_STYLES", LIGHTING_SHADOW_STYLES),
    ("LIGHTING_HOOK_NO_STAIR", LIGHTING_HOOK_NO_STAIR),
    ("LIGHTING_HOOK_SKY_RAY_ALWAYS", LIGHTING_HOOK_SKY_RAY_ALWAYS),
    ("LIGHTING_HOOK_NO_CLAMP", LIGHTING_HOOK_NO_CLAMP),
    ("LIGHTING_HOOK_SKY_RAYS_OFF", LIGHTING_HOOK_SKY_RAYS_OFF),
    ("LIGHTING_HOOK_SKY_END_IS_SKY", LIGHTING_HOOK_SKY_END_IS_SKY),
    ("LIGHTING_HOOK_KEY_NO_JITTER", LIGHTING_HOOK_KEY_NO_JITTER),
    ("LIGHTING_HOOK_COLUMN_PRIOR", LIGHTING_HOOK_COLUMN_PRIOR),
    ("LIGHTING_HOOK_NO_FADE", LIGHTING_HOOK_NO_FADE),
    ("LIGHTING_HOOK_POOL", LIGHTING_HOOK_POOL),
    ("LIGHTING_HOOK_SEED_STALE_F", LIGHTING_HOOK_SEED_STALE_F),
    ("SKY_HISTORY", SKY_HISTORY),
    // The list of lights (`frame/lights.rs`).
    ("MAX_LIGHTS", MAX_LIGHTS as u32),
    ("LIGHT_ON", Light::ON),
    ("LIGHT_SHADOWS", Light::SHADOWS),
    ("LIGHT_BOUNCE", Light::BOUNCE),
    // The entity mirror (`entities`).
    (
        "ENTITY_HEADER_WORD",
        crate::entities::TREE_HEADER_WORD as u32,
    ),
    ("ENTITY_NODE_WORDS", crate::entities::NODE_WORDS as u32),
    ("ENTITY_STACK", ENTITY_STACK as u32),
    ("ENTITY_LEAF_BIT", crate::entities::LEAF_BIT),
    ("ENTITY_LEAF_MOVED", crate::entities::LEAF_MOVED),
    (
        "ENTITY_INSTANCE_WORD",
        crate::entities::INSTANCE_WORD as u32,
    ),
    (
        "ENTITY_INSTANCE_WORDS",
        crate::entities::INSTANCE_WORDS as u32,
    ),
    ("ENTITY_MOVED", crate::entities::INSTANCE_MOVED),
    ("ENTITY_GHOST", crate::entities::INSTANCE_GHOST),
    ("ENTITY_HIDDEN", crate::entities::INSTANCE_HIDDEN),
    (
        "ENTITY_VARIANT_SHIFT",
        crate::entities::INSTANCE_VARIANT_SHIFT,
    ),
    (
        "ENTITY_VARIANT_MASK",
        crate::entities::INSTANCE_VARIANT_MASK,
    ),
    ("ENTITY_PALETTE_WORDS", crate::entities::PALETTE as u32),
    // The store (`bake`).
    ("STORE_FLAGS", STORE_FLAGS as u32),
    ("STORE_TABLE", STORE_TABLE as u32),
    ("BRICK_WORDS", BRICK_WORDS as u32),
    ("TABLE_COARSE", TABLE_COARSE),
    ("TABLE_FADING", TABLE_FADING),
    ("TABLE_FIRST", TABLE_FIRST),
    ("VIS_WORD", VIS_WORD as u32),
    ("VIS_BAKED", VIS_BAKED),
    ("SKY_STALE", SKY_STALE),
    ("DIG_HELD_SHIFT", DIG_HELD_SHIFT),
    ("TINT_WORD", TINT_WORD as u32),
    ("SKY_TINT_BAKED", SKY_TINT_BAKED),
    // The probe slots' flags (`probes`).
    ("TOUCHED_BIT", TOUCHED_BIT),
    ("MOVED_BIT", MOVED_BIT),
    // The exposure pass's modes and state flags (`exposure`).
    ("EX_AUTO", EX_AUTO),
    ("EX_METER", EX_METER),
    ("EX_RESET", EX_RESET),
    ("STATE_HELD", STATE_HELD),
    // The sky (`sky.rs`, `frame/sky.rs`): the uniform's flags and the LUTs' sizes.
    ("SKY_ON", SKY_ON),
    ("SKY_UNIFORM", SKY_UNIFORM),
    ("SKY_MULTISCATTER", SKY_MULTISCATTER),
    ("SKY_KEY", SKY_KEY),
    ("SKY_AERIAL", SKY_AERIAL),
    ("SKY_AERIAL_BRUTE", SKY_AERIAL_BRUTE),
    ("SKY_TRANSMITTANCE_W", super::sky::TRANSMITTANCE_SIZE[0]),
    ("SKY_TRANSMITTANCE_H", super::sky::TRANSMITTANCE_SIZE[1]),
    ("SKY_MULTISCATTER_W", super::sky::MULTISCATTER_SIZE[0]),
    ("SKY_MULTISCATTER_H", super::sky::MULTISCATTER_SIZE[1]),
    ("SKY_VIEW_W", super::sky::SKY_VIEW_SIZE[0]),
    ("SKY_VIEW_H", super::sky::SKY_VIEW_SIZE[1]),
    ("AERIAL_XY", AERIAL_XY),
    // Night sky (`night.rs`, ADR-0032).
    ("MAX_SKY_BODIES", MAX_SKY_BODIES as u32),
    ("NIGHT_CUBE_RES", NIGHT_CUBE_RES),
    ("NIGHT_CELLS", NIGHT_CELLS),
    ("NIGHT_BODIES_BASE", NIGHT_BODIES_BASE),
    ("NIGHT_OFFSETS_BASE", NIGHT_OFFSETS_BASE),
    ("NIGHT_STARS_BASE", NIGHT_STARS_BASE),
    ("NIGHT_ON", NIGHT_ON),
    ("NIGHT_MOON_LIT", NIGHT_MOON_LIT),
    ("NIGHT_TINT_ON", NIGHT_TINT_ON),
    ("NIGHT_MOON_DISC", NIGHT_MOON_DISC),
    ("BODY_LIT", BODY_LIT),
    ("BODY_HAS_TAIL", BODY_HAS_TAIL),
    ("BODY_TAIL_AWAY_FROM_SUN", BODY_TAIL_AWAY_FROM_SUN),
    // Toroidal shallow-water heightfield (`water_wave.rs`, ADR-0135).
    ("WATER_WAVE_RES", WATER_WAVE_RES),
    ("MAX_WATER_IMPULSES", MAX_WATER_IMPULSES as u32),
    // Volumetric clouds (`clouds.rs`, ADR-0030).
    ("CLOUD_FLAG_ACTIVE", CLOUD_FLAG_ACTIVE),
    ("CLOUD_FLAG_CUMULUS", CLOUD_FLAG_CUMULUS),
    ("CLOUD_FLAG_CIRRUS", CLOUD_FLAG_CIRRUS),
    ("CLOUD_FLAG_BSM", CLOUD_FLAG_BSM),
    ("CLOUD_FLAG_SKY_LUT", CLOUD_FLAG_SKY_LUT),
    ("CLOUD_FLAG_EVERY_PIXEL", CLOUD_FLAG_EVERY_PIXEL),
    // Cosmetic weather (`weather.rs`, ADR-0031, ADR-0134).
    ("WEATHER_FLAG_ACTIVE", WEATHER_FLAG_ACTIVE),
    ("WEATHER_FLAG_FALL_MAP", WEATHER_FLAG_FALL_MAP),
    ("WEATHER_FLAG_FLASH", WEATHER_FLAG_FLASH),
    ("WEATHER_FLAG_PRECIP", WEATHER_FLAG_PRECIP),
    ("WEATHER_FLAG_STORM_FRONT", WEATHER_FLAG_STORM_FRONT),
    ("WEATHER_FLAG_POCKET", WEATHER_FLAG_POCKET),
    ("WEATHER_FLAG_ZONES", WEATHER_FLAG_ZONES),
    ("MAX_WEATHER_ZONES", MAX_WEATHER_ZONES as u32),
    // Tier 3 GPU micro-rubble (`rubble.rs`, ADR-0138).
    ("CHIP_ALIVE", CHIP_ALIVE),
    ("CHIP_SLEEPING", CHIP_SLEEPING),
    ("RUBBLE_MAX_WAKE_BOXES", RUBBLE_MAX_WAKE_BOXES as u32),
    ("RD_AUTO_EXPOSURE", RD_AUTO_EXPOSURE),
    ("RD_IDENTITY_TONE", RD_IDENTITY_TONE),
    ("RD_LAMP_ON", RD_LAMP_ON),
    ("RD_SHADOWS", RD_SHADOWS),
    // Post-FSR 2 stateless thermal flame/ember cubes (`frame/thermal.rs`, ADR-0133).
    ("TD_AUTO_EXPOSURE", TD_AUTO_EXPOSURE),
    ("TD_IDENTITY_TONE", TD_IDENTITY_TONE),
    // Toroidal sub-voxel vegetation ring (`subvoxel`, ADR-0129).
    ("SUBVOXEL_DIR_BASE", SUBVOXEL_DIR_BASE),
    ("SUBVOXEL_DIR_EMPTY", SUBVOXEL_DIR_EMPTY),
    ("SUBVOXEL_POOL_BASE", SUBVOXEL_POOL_BASE),
    ("SUBVOXEL_SLOT_HEADER_WORDS", SUBVOXEL_SLOT_HEADER_WORDS),
    ("SUBVOXEL_FREE_STACK_LEN", SUBVOXEL_FREE_STACK_LEN),
    ("SUBVOXEL_MAX_BLADE_VOX", SUBVOXEL_MAX_BLADE_VOX),
];

/// Precision header emitted at the top of every composed WGSL source (ADR-0088).
/// WGSL `enable` directives must precede all module declarations.
pub(crate) fn hf_header(shader_f16: bool) -> &'static str {
    if shader_f16 {
        "enable f16;\nalias hf = f16;\nalias hf2 = vec2<f16>;\nalias hf3 = vec3<f16>;\nalias hf4 = vec4<f16>;\n"
    } else {
        "alias hf = f32;\nalias hf2 = vec2<f32>;\nalias hf3 = vec3<f32>;\nalias hf4 = vec4<f32>;\n"
    }
}

/// Whether `device` enables `wgpu::Features::SHADER_F16` (ADR-0088).
pub(crate) fn device_has_f16(device: &wgpu::Device) -> bool {
    device.features().contains(wgpu::Features::SHADER_F16)
}

/// [`PRELUDE`] as WGSL with the [`hf_header`] precision aliases, one `const` a line.
pub(crate) fn prelude_for(shader_f16: bool) -> String {
    let mut s = String::from(hf_header(shader_f16));
    s.push_str("// The constants Rust defines (frame/compose.rs).\n");
    for (name, value) in PRELUDE {
        let _ = writeln!(s, "const {name}: u32 = {value}u;");
    }
    s
}

/// [`PRELUDE`] as WGSL (`alias hf = f32;`).
#[cfg(test)]
pub(crate) fn prelude() -> String {
    prelude_for(false)
}

/// A pass's source: [`prelude_for`] then `modules`, joined by newlines.
pub(crate) fn compose_for(modules: &[&str], shader_f16: bool) -> String {
    join_with_header(prelude_for(shader_f16), modules, &NO_OVERRIDES).source
}

/// A pass's source: [`prelude`] then `modules`, joined by newlines.
pub(crate) fn compose(modules: &[&str]) -> String {
    compose_for(modules, false)
}

/// A module's text read from disk, keyed by its file name under `src/shaders/`
/// (`composite.wgsl`, `fsr2/tone.wgsl`): the input of [`crate::Frame::reload_shaders`].
pub type ModuleOverrides = std::collections::BTreeMap<String, String>;

/// No module overridden: every source composes its built-in modules.
pub(crate) static NO_OVERRIDES: ModuleOverrides = ModuleOverrides::new();

/// Every WGSL module a composed pipeline's source joins, by its file name under `src/shaders/`,
/// with its built-in text: the frame's and the hit pass's, the sky's, the bake's, the far sun
/// term's, the far raster's, FSR 2's and the exposure's. A module is matched to its name by its
/// text, so `compose_over` can take a module's override by name. The HUD's, the present
/// pass's, the loading screen's and the bloom's sources join no module and are not listed.
pub const SHADER_MODULES: &[(&str, &str)] = &[
    ("common.wgsl", include_str!("../shaders/common.wgsl")),
    ("tone_map.wgsl", include_str!("../shaders/tone_map.wgsl")),
    ("mirror.wgsl", include_str!("../shaders/mirror.wgsl")),
    (
        "lod_origin_camera.wgsl",
        include_str!("../shaders/lod_origin_camera.wgsl"),
    ),
    (
        "light_table_frame.wgsl",
        include_str!("../shaders/light_table_frame.wgsl"),
    ),
    (
        "composite_target_ldr.wgsl",
        include_str!("../shaders/composite_target_ldr.wgsl"),
    ),
    (
        "composite_target_hdr.wgsl",
        include_str!("../shaders/composite_target_hdr.wgsl"),
    ),
    ("walk.wgsl", include_str!("../shaders/walk.wgsl")),
    ("hitrec.wgsl", include_str!("../shaders/hitrec.wgsl")),
    ("entity.wgsl", include_str!("../shaders/entity.wgsl")),
    ("sun_term.wgsl", include_str!("../shaders/sun_term.wgsl")),
    ("far_field.wgsl", include_str!("../shaders/far_field.wgsl")),
    (
        "far_raster.wgsl",
        include_str!("../shaders/far_raster.wgsl"),
    ),
    ("far_skirt.wgsl", include_str!("../shaders/far_skirt.wgsl")),
    ("hit.wgsl", include_str!("../shaders/hit.wgsl")),
    (
        "liquid_waves.wgsl",
        include_str!("../shaders/liquid_waves.wgsl"),
    ),
    (
        "liquid_optics.wgsl",
        include_str!("../shaders/liquid_optics.wgsl"),
    ),
    ("liquid.wgsl", include_str!("../shaders/liquid.wgsl")),
    (
        "water_wave.wgsl",
        include_str!("../shaders/water_wave.wgsl"),
    ),
    ("light.wgsl", include_str!("../shaders/light.wgsl")),
    ("emissive.wgsl", include_str!("../shaders/emissive.wgsl")),
    ("edits.wgsl", include_str!("../shaders/edits.wgsl")),
    ("pair.wgsl", include_str!("../shaders/pair.wgsl")),
    (
        "key_horizon.wgsl",
        include_str!("../shaders/key_horizon.wgsl"),
    ),
    (
        "store_read.wgsl",
        include_str!("../shaders/store_read.wgsl"),
    ),
    ("temporal.wgsl", include_str!("../shaders/temporal.wgsl")),
    ("atrous.wgsl", include_str!("../shaders/atrous.wgsl")),
    ("color.wgsl", include_str!("../shaders/color.wgsl")),
    ("composite.wgsl", include_str!("../shaders/composite.wgsl")),
    (
        "probe_gather.wgsl",
        include_str!("../shaders/probe_gather.wgsl"),
    ),
    (
        "probe_update.wgsl",
        include_str!("../shaders/probe_update.wgsl"),
    ),
    ("sky_light.wgsl", include_str!("../shaders/sky_light.wgsl")),
    ("shade.wgsl", include_str!("../shaders/shade.wgsl")),
    (
        "sky_atmosphere.wgsl",
        include_str!("../shaders/sky_atmosphere.wgsl"),
    ),
    ("sky.wgsl", include_str!("../shaders/sky.wgsl")),
    ("night.wgsl", include_str!("../shaders/night.wgsl")),
    (
        "sky_transmittance.wgsl",
        include_str!("../shaders/sky_transmittance.wgsl"),
    ),
    (
        "sky_multiscatter.wgsl",
        include_str!("../shaders/sky_multiscatter.wgsl"),
    ),
    ("sky_view.wgsl", include_str!("../shaders/sky_view.wgsl")),
    (
        "sky_irradiance.wgsl",
        include_str!("../shaders/sky_irradiance.wgsl"),
    ),
    (
        "sky_aerial.wgsl",
        include_str!("../shaders/sky_aerial.wgsl"),
    ),
    (
        "froxel_integrate.wgsl",
        include_str!("../shaders/froxel_integrate.wgsl"),
    ),
    ("froxel.wgsl", include_str!("../shaders/froxel.wgsl")),
    (
        "thermal_draw.wgsl",
        include_str!("../shaders/thermal_draw.wgsl"),
    ),
    (
        "clouds_common.wgsl",
        include_str!("../shaders/clouds_common.wgsl"),
    ),
    (
        "cloud_noise.wgsl",
        include_str!("../shaders/cloud_noise.wgsl"),
    ),
    (
        "cloud_march.wgsl",
        include_str!("../shaders/cloud_march.wgsl"),
    ),
    (
        "cloud_reconstruct.wgsl",
        include_str!("../shaders/cloud_reconstruct.wgsl"),
    ),
    ("cloud_sky.wgsl", include_str!("../shaders/cloud_sky.wgsl")),
    ("cloud_bsm.wgsl", include_str!("../shaders/cloud_bsm.wgsl")),
    ("weather.wgsl", include_str!("../shaders/weather.wgsl")),
    ("fall_map.wgsl", include_str!("../shaders/fall_map.wgsl")),
    ("lightning.wgsl", include_str!("../shaders/lightning.wgsl")),
    ("precip.wgsl", include_str!("../shaders/precip.wgsl")),
    (
        "rubble_step.wgsl",
        include_str!("../shaders/rubble_step.wgsl"),
    ),
    (
        "rubble_draw.wgsl",
        include_str!("../shaders/rubble_draw.wgsl"),
    ),
    (
        "subvoxel_fill.wgsl",
        include_str!("../shaders/subvoxel_fill.wgsl"),
    ),
    (
        "subvoxel_walk.wgsl",
        include_str!("../shaders/subvoxel_walk.wgsl"),
    ),
    ("bake.wgsl", include_str!("../shaders/bake.wgsl")),
    ("far_sun.wgsl", include_str!("../shaders/far_sun.wgsl")),
    ("exposure.wgsl", include_str!("../shaders/exposure.wgsl")),
    (
        "fsr2/common.wgsl",
        include_str!("../shaders/fsr2/common.wgsl"),
    ),
    (
        "fsr2/input.wgsl",
        include_str!("../shaders/fsr2/input.wgsl"),
    ),
    ("fsr2/tone.wgsl", include_str!("../shaders/fsr2/tone.wgsl")),
    (
        "fsr2/luminance_pyramid.wgsl",
        include_str!("../shaders/fsr2/luminance_pyramid.wgsl"),
    ),
    (
        "fsr2/motion.wgsl",
        include_str!("../shaders/fsr2/motion.wgsl"),
    ),
    (
        "fsr2/reconstruct_previous_depth.wgsl",
        include_str!("../shaders/fsr2/reconstruct_previous_depth.wgsl"),
    ),
    (
        "fsr2/depth_clip.wgsl",
        include_str!("../shaders/fsr2/depth_clip.wgsl"),
    ),
    ("fsr2/lock.wgsl", include_str!("../shaders/fsr2/lock.wgsl")),
    (
        "fsr2/accumulate.wgsl",
        include_str!("../shaders/fsr2/accumulate.wgsl"),
    ),
    ("fsr2/rcas.wgsl", include_str!("../shaders/fsr2/rcas.wgsl")),
];

/// The file name of the module whose built-in text is `text` ([`SHADER_MODULES`]).
pub(crate) fn module_name(text: &str) -> Option<&'static str> {
    SHADER_MODULES
        .iter()
        .find(|(_, t)| *t == text)
        .map(|(n, _)| *n)
}

/// Whether `overrides` holds a module of `modules`.
pub(crate) fn touches(modules: &[&str], overrides: &ModuleOverrides) -> bool {
    !overrides.is_empty()
        && modules
            .iter()
            .any(|m| module_name(m).is_some_and(|n| overrides.contains_key(n)))
}

/// Whether `modules` joins any file named in `changed`.
pub(crate) fn joins(modules: &[&str], changed: &[&'static str]) -> bool {
    modules
        .iter()
        .any(|m| module_name(m).is_some_and(|n| changed.contains(&n)))
}

/// A pass's source composed under overrides ([`compose_over`]) and the line each module
/// starts at in it.
pub(crate) struct Composed {
    pub(crate) source: String,
    /// Each module's first line of `source` (from 1) and its file name, `None` for a text
    /// [`SHADER_MODULES`] does not list.
    starts: Vec<(usize, Option<&'static str>)>,
}

impl Composed {
    /// The module and its own line (from 1) at line `line` of the source; `None` in the
    /// prelude/header or in a module the table does not list.
    pub(crate) fn locate(&self, line: usize) -> Option<(&'static str, usize)> {
        let &(start, name) = self.starts.iter().rev().find(|(s, _)| *s <= line)?;
        Some((name?, line - start + 1))
    }
}

/// [`compose_for`] taking each module [`SHADER_MODULES`] names from `overrides` where it holds
/// one, the built-in text otherwise.
pub(crate) fn compose_over_for(
    modules: &[&str],
    overrides: &ModuleOverrides,
    shader_f16: bool,
) -> Composed {
    join_with_header(prelude_for(shader_f16), modules, overrides)
}

/// [`compose`] taking each module [`SHADER_MODULES`] names from `overrides` where it holds one,
/// the built-in text otherwise.
#[cfg(test)]
pub(crate) fn compose_over(modules: &[&str], overrides: &ModuleOverrides) -> Composed {
    compose_over_for(modules, overrides, false)
}

/// Joins `header` and `modules` by newlines, taking each module [`SHADER_MODULES`] names from
/// `overrides` where it holds one and recording every module's starting line for [`Composed::locate`].
pub(crate) fn join_with_header(
    mut s: String,
    modules: &[&str],
    overrides: &ModuleOverrides,
) -> Composed {
    let mut starts = Vec::with_capacity(modules.len());
    let (mut lines, mut counted) = (0, 0);
    for m in modules {
        s.push('\n');
        lines += s[counted..].matches('\n').count();
        counted = s.len();
        let name = module_name(m);
        let text = name
            .and_then(|n| overrides.get(n))
            .map_or(*m, String::as_str);
        starts.push((lines + 1, name));
        s.push_str(text);
    }
    Composed { source: s, starts }
}

/// wgpu's `message` for pass `label` built from `composed`, read as a header, a blank line and
/// the message. The header's first line is `file:line: <naga's headline>`: the first span naga
/// drew (`┌─ <path>:<line>:<col>`) mapped to the module's file and own line (rewritten so in the
/// message too), and the headline the last line before the span, after its `error: `. Its
/// second line names the pass. With no span, or a span in the prelude, the first line is
/// `<label>: <the message's last line>`.
pub(crate) fn locate_message(composed: &Composed, label: &str, message: &str) -> String {
    const SPAN: &str = "┌─ ";
    let span = message.find(SPAN).and_then(|i| {
        let at = i + SPAN.len();
        let token = message[at..].split_whitespace().next()?;
        let mut parts = token.rsplitn(3, ':');
        let (col, line) = (parts.next()?, parts.next()?.parse::<usize>().ok()?);
        let (file, own) = composed.locate(line)?;
        Some((i, at..at + token.len(), file, own, col.to_string()))
    });
    let last = |text: &str| {
        let l = text
            .lines()
            .map(str::trim)
            .rfind(|l| !l.is_empty())
            .unwrap_or("");
        l.rsplit_once("error: ").map_or(l, |(_, h)| h).to_string()
    };
    match span {
        Some((i, range, file, own, col)) => {
            let headline = last(&message[..i]);
            let mut m = message.to_string();
            m.replace_range(range, &format!("{file}:{own}:{col}"));
            format!("{file}:{own}: {headline}\nin pass {label}\n\n{}", m.trim())
        }
        None => {
            let before = message.find(SPAN).map_or(message, |i| &message[..i]);
            format!("{label}: {}\n\n{}", last(before), message.trim())
        }
    }
}

/// One pipeline's source as the renderer composes it.
pub struct ShaderSource {
    /// The pipeline's label.
    pub label: &'static str,
    /// The composed WGSL.
    pub source: String,
    /// The entry point: the compute entry, or the fragment entry of the far raster pass.
    pub entry: &'static str,
}

/// Every composed source the renderer compiles (`alias hf = f32;` when `shader_f16` is false,
/// `enable f16; alias hf = f16;` when true, ADR-0088): the hit pass, each of `PASSES`, the
/// composite's FSR 2 variant, FSR 2's passes (the accumulate pass in both its variants), the
/// bloom's four entry points, the bake and the exposure pass, each composed as its pipeline
/// composes it; last, the far raster and overlay render sources. The HUD's, the loading
/// screen's and the present pass's render sources join no module and are not listed.
pub fn shader_sources_for(shader_f16: bool) -> Vec<ShaderSource> {
    let s = |label, source, entry| ShaderSource {
        label,
        source,
        entry,
    };
    let mut out = vec![s("hit", compose_for(HIT_MODULES, shader_f16), "main")];
    out.extend(
        PASSES
            .iter()
            .map(|p| s(p.label, p.source_for(shader_f16), p.entry)),
    );
    out.push(s(
        "composite hdr",
        composite_hdr_compose_for(shader_f16),
        "composite",
    ));
    out.extend(
        SKY_PASSES
            .iter()
            .map(|(label, modules, entry)| s(label, compose_for(modules, shader_f16), entry)),
    );
    out.extend(
        crate::fsr2::FSR2_PIPES
            .iter()
            .map(|p| s(p.label, p.composed_for(shader_f16), p.entry)),
    );
    out.push(s(
        "fsr2 accumulate (LDR)",
        crate::fsr2::fsr2_source_for(crate::fsr2::FSR2_ACCUMULATE_WGSL, false, shader_f16),
        "accumulate",
    ));
    let bloom = bloom_source_for(shader_f16);
    for entry in ["bloom_threshold", "bloom_down", "bloom_up", "bloom_add"] {
        out.push(s(entry, bloom.clone(), entry));
    }
    out.push(s(
        "bake",
        crate::bake::bake_source_for(shader_f16),
        "bake_round",
    ));
    out.push(s(
        "far sun",
        super::far_sun::far_sun_source_for(shader_f16),
        "far_sun",
    ));
    out.push(s(
        "far sun mips",
        super::far_sun::far_sun_source_for(shader_f16),
        "far_sun_mips",
    ));
    out.push(s(
        "exposure",
        crate::exposure::exposure_source_for(shader_f16),
        "exposure",
    ));
    out.push(s(
        "far raster",
        super::far_field::raster_source_for(shader_f16),
        "fs",
    ));
    out.push(s(
        "lightning",
        crate::lightning::lightning_source_for(shader_f16),
        "fs_lightning",
    ));
    out.push(s(
        "precip",
        crate::precip::precip_source_for(shader_f16),
        "fs_precip",
    ));
    out.push(s(
        "rubble draw",
        crate::rubble::rubble_draw_source_for(shader_f16),
        "fs_rubble",
    ));
    out.push(s(
        "thermal draw",
        super::thermal::thermal_draw_source_for(shader_f16),
        "fs_thermal",
    ));
    out
}

/// Every composed source the renderer compiles under `alias hf = f32;`.
pub fn shader_sources() -> Vec<ShaderSource> {
    shader_sources_for(false)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use super::*;

    /// Every `.wgsl` file under `src/shaders/`, by its path from there, and its text.
    fn shader_files() -> BTreeMap<String, String> {
        fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
            for e in std::fs::read_dir(dir).expect("shaders dir reads") {
                let p = e.expect("dir entry").path();
                if p.is_dir() {
                    walk(&p, root, out);
                } else if p.extension().is_some_and(|x| x == "wgsl") {
                    let rel = p.strip_prefix(root).expect("under root");
                    let text = std::fs::read_to_string(&p).expect("shader reads");
                    out.insert(rel.to_string_lossy().replace('\\', "/"), text);
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shaders");
        let mut out = BTreeMap::new();
        walk(&root, &root, &mut out);
        out
    }

    /// The functions defined in `text` that are not entry points (no stage attribute on the
    /// line before or on their own line).
    fn helper_fns(text: &str) -> Vec<String> {
        let lines: Vec<&str> = text.lines().collect();
        let mut out = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let Some(rest) = l.strip_prefix("fn ") else {
                continue;
            };
            let stage = |s: &str| {
                s.contains("@compute") || s.contains("@vertex") || s.contains("@fragment")
            };
            if i > 0 && stage(lines[i - 1]) {
                continue;
            }
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            out.push(name);
        }
        out
    }

    fn count(source: &str, needle: &str) -> usize {
        source.lines().filter(|l| l.starts_with(needle)).count()
    }

    /// Every composed source parses and validates under naga for both `alias hf = f32;`
    /// (`Capabilities::default()`) and `enable f16; alias hf = f16;` (`SHADER_FLOAT16`, ADR-0088).
    #[test]
    fn every_composed_source_validates() {
        let mut failed = Vec::new();
        for (shader_f16, caps) in [
            (false, wgpu::naga::valid::Capabilities::default()),
            (true, wgpu::naga::valid::Capabilities::SHADER_FLOAT16),
        ] {
            let tag = if shader_f16 { "f16" } else { "f32" };
            for ShaderSource { label, source, .. } in shader_sources_for(shader_f16) {
                let module = match wgpu::naga::front::wgsl::parse_str(&source) {
                    Ok(m) => m,
                    Err(e) => {
                        failed.push(format!("{label} [{tag}]: {}", e.emit_to_string(&source)));
                        continue;
                    }
                };
                if let Err(e) = wgpu::naga::valid::Validator::new(
                    wgpu::naga::valid::ValidationFlags::all(),
                    caps,
                )
                .validate(&module)
                {
                    failed.push(format!("{label} [{tag}]: {e:?}"));
                }
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    /// [`SHADER_MODULES`] lists every file under `src/shaders/` but the four standalone sources
    /// that join no module, each text as the file holds it, and every module a composed source
    /// joins by its text.
    #[test]
    fn the_module_table_lists_every_composed_file() {
        let files = shader_files();
        let listed: BTreeMap<String, String> = SHADER_MODULES
            .iter()
            .map(|(n, t)| ((*n).to_string(), (*t).to_string()))
            .collect();
        let mut expected = files.clone();
        for alone in ["hud.wgsl", "present.wgsl", "loading.wgsl", "bloom.wgsl"] {
            assert!(expected.remove(alone).is_some(), "{alone} is a file");
        }
        assert_eq!(listed, expected);
        for spec in &PASSES {
            for m in spec.modules {
                assert!(
                    module_name(m).is_some(),
                    "{} joins an unlisted module",
                    spec.label
                );
            }
        }
        assert!(HIT_MODULES.iter().all(|m| module_name(m).is_some()));
        assert!(
            COMPOSITE_HDR_MODULES
                .iter()
                .all(|m| module_name(m).is_some())
        );
        for (label, modules, _) in &SKY_PASSES {
            assert!(
                modules.iter().all(|m| module_name(m).is_some()),
                "{label} joins an unlisted module"
            );
        }
        for spec in &crate::fsr2::FSR2_PIPES {
            assert!(
                spec.modules.iter().all(|m| module_name(m).is_some()),
                "{} joins an unlisted module",
                spec.label
            );
        }
        assert!(
            super::far_sun::FAR_SUN_MODULES
                .iter()
                .all(|m| module_name(m).is_some())
        );
    }

    /// An override replaces its module by name, [`Composed::locate`] maps a line of the
    /// composed source back to the module's own line, and with no override the source is
    /// [`compose`]'s.
    #[test]
    fn an_override_composes_in_place_and_its_lines_locate() {
        let spec = &PASSES[super::super::pass_specs::P_COMPOSITE];
        assert_eq!(
            compose_over(spec.modules, &NO_OVERRIDES).source,
            spec.source()
        );
        let text = "fn a() {}\nfn b() {}\n".to_string();
        let o = ModuleOverrides::from([("composite.wgsl".to_string(), text.clone())]);
        let c = compose_over(spec.modules, &o);
        assert!(c.source.ends_with(&text));
        assert!(!c.source.contains(COMPOSITE_WGSL));
        let line = c.source.lines().count();
        assert_eq!(c.locate(line), Some(("composite.wgsl", 2)));
        assert_eq!(c.locate(1), None, "the prelude");
        let m = locate_message(&c, "composite", "error\n   ┌─ wgsl:7:3\n");
        assert_eq!(
            m, "composite: error\n\nerror\n   ┌─ wgsl:7:3",
            "a span in the prelude"
        );
        let m = locate_message(&c, "composite", &format!("error\n   ┌─ wgsl:{line}:3\n"));
        assert_eq!(
            m,
            "composite.wgsl:2: error\nin pass composite\n\nerror\n   ┌─ composite.wgsl:2:3"
        );
    }

    /// [`Composed::locate`] maps lines of `walk.wgsl` past `WALK_ARMS` to their exact 1-based
    /// line numbers with zero arm-offset drift (Plan 0152 Phase 4).
    #[test]
    fn walk_lines_past_arms_locate_without_drift() {
        let spec = &PASSES[super::super::pass_specs::P_LIGHT];
        let c = compose_over(spec.modules, &NO_OVERRIDES);
        let needle = "march_end = o + d * t;";
        let own = WALK_WGSL
            .lines()
            .position(|l| l.contains(needle))
            .expect("needle in walk.wgsl")
            + 1;
        let composed_line = c
            .source
            .lines()
            .position(|l| l.contains(needle))
            .expect("needle in composed light source")
            + 1;
        assert_eq!(c.locate(composed_line), Some(("walk.wgsl", own)));
        let last_own = WALK_WGSL.lines().count();
        let walk_start = composed_line - (own - 1);
        assert_eq!(
            c.locate(walk_start + last_own - 1),
            Some(("walk.wgsl", last_own))
        );
    }

    #[test]
    fn the_present_source_holds_no_walk() {
        assert_eq!(
            count(crate::present::PRESENT_WGSL, "fn descend("),
            0,
            "present holds the walk"
        );
    }

    #[test]
    fn the_emissive_estimator_is_defined_once() {
        let files = shader_files();
        for needle in ["fn draw_candidates(", "struct Reservoir {"] {
            let homes: Vec<&String> = files
                .iter()
                .filter(|(_, t)| count(t, needle) > 0)
                .map(|(p, _)| p)
                .collect();
            assert_eq!(
                homes,
                ["emissive.wgsl"],
                "`{needle}` is defined only in emissive.wgsl"
            );
        }
        let light = PASSES
            .iter()
            .find(|p| p.label == "light")
            .expect("a light pass")
            .source();
        for (label, source) in [("light", light), ("bake", crate::bake::bake_source())] {
            for needle in ["fn draw_candidates(", "struct Reservoir {"] {
                assert_eq!(count(&source, needle), 1, "{label} holds `{needle}` once");
            }
        }
    }

    #[test]
    fn no_wgsl_function_is_defined_in_two_shader_files() {
        let mut homes: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (path, text) in shader_files() {
            for name in helper_fns(&text) {
                homes.entry(name).or_default().push(path.clone());
            }
        }
        let twice: Vec<(String, Vec<String>)> =
            homes.into_iter().filter(|(_, h)| h.len() > 1).collect();
        let expected = vec![
            (
                "light_table_at".to_string(),
                vec![
                    "bake.wgsl".to_string(),
                    "light_table_frame.wgsl".to_string(),
                ],
            ),
            (
                "lod_origin_chunk".to_string(),
                vec![
                    "bake.wgsl".to_string(),
                    "lod_origin_camera.wgsl".to_string(),
                ],
            ),
        ];
        assert_eq!(
            twice, expected,
            "only the mutually-exclusive bake/frame adapter hooks may share a function name"
        );
    }

    #[test]
    fn no_constant_rust_defines_is_a_wgsl_literal() {
        for (path, text) in shader_files() {
            for (name, _) in PRELUDE {
                let decl = format!("const {name}:");
                assert!(
                    !text.lines().any(|l| l.trim_start().starts_with(&decl)),
                    "{path} writes {name} as a literal; the prelude defines it"
                );
            }
        }
        let names: std::collections::BTreeSet<_> = PRELUDE.iter().map(|(n, _)| n).collect();
        assert_eq!(names.len(), PRELUDE.len(), "each prelude name once");
    }

    /// The walk's `floor_div` (`mirror.wgsl`) is an arithmetic shift by log2 of the divisor and
    /// `exit_cell`'s cell corner (`walk.wgsl`) a mask; for `v` in -4096..=4096 at every cell
    /// edge the walk uses (1 to 128) both equal `div_euclid` and the float floor division they
    /// replace (`floor(f32(v) / f32(size))`, times `size` for the corner).
    #[test]
    fn the_shift_and_mask_forms_equal_the_floor_division() {
        assert!(MIRROR_WGSL.contains("return a >> vec3<u32>(countTrailingZeros(u32(b)));"));
        assert!(WALK_WGSL.contains("let cell_min = v & vec3<i32>(-size);"));
        for size in [1i32, 2, 4, 8, 16, 32, 64, 128] {
            for v in -4096i32..=4096 {
                let shift = v >> size.trailing_zeros();
                let mask = v & -size;
                let float = (v as f32 / size as f32).floor() as i32;
                assert_eq!(shift, v.div_euclid(size), "{v} / {size}");
                assert_eq!(shift, float, "{v} / {size}");
                assert_eq!(mask, float * size, "{v} at {size}");
            }
        }
    }

    #[test]
    fn the_prelude_holds_the_rust_values() {
        let p = prelude();
        assert!(p.contains("const FULL_BIT: u32 = 2147483648u;"));
        assert!(p.contains("const HEADER_TRANSLUCENT_WORD: u32 = 8u;"));
        assert!(p.contains("const MAX_EDITS: u32 = 64u;"));
        assert!(p.contains("const PAYLOAD_WORD: u32 = 32u;"));
        assert!(p.contains("const MATERIAL_TRANSLUCENT: u32 = 2u;"));
    }

    /// The light pass's default pipelines leave `WALK_ARMS` false (the absorbing step folds out at
    /// pipeline creation, Plan 0152 Phase 4), while the arms variants and steps view override
    /// `WALK_ARMS` to true; `walk.wgsl` carries no `arms:begin`/`arms:end` markers.
    #[test]
    fn the_default_light_pipelines_compile_no_arm() {
        use super::super::pass_specs::{
            P_LIGHT, P_LIGHT_ARMS, P_LIGHT_BARE, P_LIGHT_BARE_ARMS, P_LIGHT_STEPS,
        };
        assert!(WALK_WGSL.contains("override WALK_ARMS: bool = false;"));
        assert!(!WALK_WGSL.contains("arms:begin") && !WALK_WGSL.contains("arms:end"));
        let absorb = "absorb_tau += 0.001";
        for p in [P_LIGHT, P_LIGHT_BARE] {
            assert!(
                !PASSES[p].constants.iter().any(|(k, _)| *k == "WALK_ARMS"),
                "{} enables WALK_ARMS",
                PASSES[p].label
            );
        }
        for p in [P_LIGHT_ARMS, P_LIGHT_BARE_ARMS, P_LIGHT_STEPS] {
            let src = PASSES[p].source();
            assert!(src.contains(absorb), "{} lacks {absorb}", PASSES[p].label);
            assert!(
                PASSES[p].constants.contains(&("WALK_ARMS", 1.0)),
                "{} lacks WALK_ARMS = 1.0",
                PASSES[p].label
            );
        }
        let bake = crate::bake::bake_source();
        assert!(bake.contains(absorb), "the bake lacks the absorbing step");
    }

    /// The temporal passes link neither `walk.wgsl` (`var<private> walk: Walk`) nor `entity.wgsl`
    /// (Plan 0143 Phase 3), and steady-state `P_TEMPORAL` specializes `STORE_FADING = 0.0` while
    /// `P_TEMPORAL_FADING` and `P_TEMPORAL_COUNTING` keep `STORE_FADING` enabled (Plan 0110 Phase 1).
    #[test]
    fn temporal_links_neither_walk_nor_entity() {
        use super::super::pass_specs::{P_TEMPORAL, P_TEMPORAL_COUNTING, P_TEMPORAL_FADING};
        assert!(TEMPORAL_WGSL.contains("override STORE_FADING: bool = true;"));
        assert!(
            PASSES[P_TEMPORAL]
                .constants
                .contains(&("STORE_FADING", 0.0))
        );
        for p in [P_TEMPORAL_FADING, P_TEMPORAL_COUNTING] {
            assert!(
                !PASSES[p]
                    .constants
                    .iter()
                    .any(|(k, _)| *k == "STORE_FADING"),
                "{} must leave STORE_FADING true",
                PASSES[p].label
            );
        }
        for p in [P_TEMPORAL, P_TEMPORAL_FADING, P_TEMPORAL_COUNTING] {
            assert!(
                !PASSES[p].modules.contains(&WALK_WGSL),
                "{} links WALK_WGSL",
                PASSES[p].label
            );
            assert!(
                !PASSES[p].modules.contains(&ENTITY_WGSL),
                "{} links ENTITY_WGSL",
                PASSES[p].label
            );
            let src = PASSES[p].source();
            assert!(
                !src.contains("var<private> walk: Walk"),
                "{} compiles private Walk state",
                PASSES[p].label
            );
        }
    }

    /// Plan 0190 Phase 2: `composite`, `composite hdr`, and `far_sun` link no `WALK_WGSL`
    /// (`var<private> walk: Walk`), and `fsr2 input` links no `ENTITY_WGSL` or `SKY*`.
    #[test]
    fn composite_far_sun_and_fsr2_input_drop_dead_modules() {
        use super::super::far_sun::FAR_SUN_MODULES;
        use super::super::pass_specs::P_COMPOSITE;
        use super::super::upscale::COMPOSITE_HDR_MODULES;
        assert!(!PASSES[P_COMPOSITE].modules.contains(&WALK_WGSL));
        assert!(!COMPOSITE_HDR_MODULES.contains(&WALK_WGSL));
        assert!(!FAR_SUN_MODULES.contains(&WALK_WGSL));
        let fsr_in = &crate::fsr2::FSR2_PIPES[0];
        assert_eq!(fsr_in.label, "fsr2 input");
        assert!(!fsr_in.modules.contains(&ENTITY_WGSL));
        assert!(!fsr_in.modules.contains(&SKY_ATMOSPHERE_WGSL));
        assert!(!fsr_in.modules.contains(&SKY_WGSL));
    }
}
