//! App-side 1:1 field table over `svet_render::RenderSettings::FIELDS` (ADR-0058).
//!
//! Every leaf in `RenderSettings::FIELDS` has one [`FieldRow`] here with its apply class, TOML
//! value kind, optional CLI flag and menu label, metric distance annotator, and validating
//! getters/setters. Both `--settings` and `inspect::tree` read this single table.

use super::helpers::*;
use std::str::FromStr;
use svet_render::{
    CloudQuality, Profile, RenderSettings, VolumetricQuality, WeatherQuality,
    bake::{ReachMode, Slice},
    exposure::Exposure,
    settings::{
        ApplyClass, DRIFT_CELL_RANGE_M, EntitySunShadow, FoliageDetail, GRAIN_CELLS_RANGE, Grass,
        MAX_BLOOM_LEVELS, MissingLight, NormalMode, RenderScale, ViewMode, WaterReflection,
    },
};

const U32_MAX: i64 = u32::MAX as i64;
const MAX_BLOOM: i64 = MAX_BLOOM_LEVELS as i64;
const MAX_LIGHTS: i64 = svet_render::MAX_LIGHTS as i64;
const MAX_COARSE: i64 = svet_render::bake::QUEUE_BRICK_SAMPLES as i64;
/// Probe age ceiling matching Lighting::probe_freeze clamp (1..=127).
const MAX_PROBE_FREEZE: i64 = 127;
const DRIFT_MIN: f64 = DRIFT_CELL_RANGE_M[0] as f64;
const DRIFT_MAX: f64 = DRIFT_CELL_RANGE_M[1] as f64;
const GRAIN_MIN: i64 = GRAIN_CELLS_RANGE[0] as i64;
const GRAIN_MAX: i64 = GRAIN_CELLS_RANGE[1] as i64;

/// Value kind of one [`FieldRow`] for TOML validation and inspector widget metadata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldKind {
    Bool,
    Int { min: i64, max: i64 },
    Float { min: f64, max: f64 },
    Choice(&'static [&'static str]),
    Text { syntax: &'static str },
}

/// Optional metric distance formatter for a [`FieldRow`].
pub type MetersFn = fn(&RenderSettings, Profile, f32) -> Option<String>;

/// One row of the app-side table over [`RenderSettings::FIELDS`].
pub struct FieldRow {
    /// Exact dotted leaf name matching [`RenderSettings::FIELDS`].
    pub name: &'static str,
    /// When a change takes effect, matching [`RenderSettings::FIELDS`].
    pub apply: ApplyClass,
    /// Value kind and bounds.
    pub kind: FieldKind,
    /// Primary CLI flag that edits this leaf, if any.
    pub flag: Option<&'static str>,
    /// Menu / `inspect::tree` entry label that edits this leaf, if any.
    pub menu_label: Option<&'static str>,
    /// Formats the leaf's current value as its canonical string syntax.
    pub get: fn(&RenderSettings) -> String,
    /// Parses and validates a string value into `s`.
    pub set: fn(&mut RenderSettings, &str) -> Result<(), String>,
    /// Converts the leaf's current value to a typed [`toml::Value`].
    pub to_toml: fn(&RenderSettings) -> toml::Value,
    /// Parses and validates a [`toml::Value`] into `s`.
    pub from_toml: fn(&mut RenderSettings, &toml::Value) -> Result<(), String>,
    /// Optional metric distance annotation at `(settings, profile, voxel_size)`.
    pub meters: Option<MetersFn>,
}

impl FieldRow {
    /// Splits `name` into optional nested TOML table under `[render]` and leaf key.
    pub fn toml_path(&self) -> (Option<&'static str>, &'static str) {
        match self.name.split_once('.') {
            Some((table, key)) => (Some(table), key),
            None => (None, self.name),
        }
    }

    /// Metric distance annotation for `self` at `(s, profile, voxel_size)`, if applicable.
    pub fn meters_text(
        &self,
        s: &RenderSettings,
        profile: Profile,
        voxel_size: f32,
    ) -> Option<String> {
        self.meters.and_then(|f| f(s, profile, voxel_size))
    }

    const fn with_flag(mut self, flag: &'static str) -> Self {
        self.flag = Some(flag);
        self
    }

    const fn with_menu(mut self, label: &'static str) -> Self {
        self.menu_label = Some(label);
        self
    }

    const fn with_meters(mut self, f: MetersFn) -> Self {
        self.meters = Some(f);
        self
    }
}

/// Looks up a row by its exact `RenderSettings::FIELDS` leaf name.
pub fn field(name: &str) -> Option<&'static FieldRow> {
    FIELDS.iter().find(|r| r.name == name)
}

/// Looks up the first row bound to CLI `flag` (e.g. `"--bloom"`).
pub fn field_by_flag(flag: &str) -> Option<&'static FieldRow> {
    FIELDS.iter().find(|r| r.flag == Some(flag))
}

/// Looks up the first row bound to menu / `inspect::tree` entry `label` (e.g. `"lamp"`).
pub fn field_by_menu_label(label: &str) -> Option<&'static FieldRow> {
    FIELDS.iter().find(|r| r.menu_label == Some(label))
}

// --- Compact row builders ---

macro_rules! bool_row {
    ($name:literal, $apply:ident, $($f:ident).+) => {
        FieldRow {
            name: $name,
            apply: ApplyClass::$apply,
            kind: FieldKind::Bool,
            flag: None,
            menu_label: None,
            get: |s| s.$($f).+.to_string(),
            set: |s, v| { s.$($f).+ = parse_bool_str(v)?; Ok(()) },
            to_toml: |s| toml::Value::Boolean(s.$($f).+),
            from_toml: |s, v| { s.$($f).+ = expect_bool(v)?; Ok(()) },
            meters: None,
        }
    };
}

macro_rules! int_row {
    ($name:literal, $apply:ident, $ty:ty, $min:expr, $max:expr, $($f:ident).+) => {
        FieldRow {
            name: $name,
            apply: ApplyClass::$apply,
            kind: FieldKind::Int { min: $min, max: $max },
            flag: None,
            menu_label: None,
            get: |s| s.$($f).+.to_string(),
            set: |s, v| { s.$($f).+ = parse_int_str(v, $min, $max)? as $ty; Ok(()) },
            to_toml: |s| toml::Value::Integer(s.$($f).+ as i64),
            from_toml: |s, v| { s.$($f).+ = expect_int(v, $min, $max)? as $ty; Ok(()) },
            meters: None,
        }
    };
}

macro_rules! float_row {
    ($name:literal, $apply:ident, $min:expr, $max:expr, $($f:ident).+) => {
        FieldRow {
            name: $name,
            apply: ApplyClass::$apply,
            kind: FieldKind::Float { min: $min, max: $max },
            flag: None,
            menu_label: None,
            get: |s| fmt_f32(s.$($f).+),
            set: |s, v| { s.$($f).+ = parse_float_str(v, $min, $max)?; Ok(()) },
            to_toml: |s| toml::Value::Float(f64::from(s.$($f).+)),
            from_toml: |s, v| { s.$($f).+ = expect_float(v, $min, $max)?; Ok(()) },
            meters: None,
        }
    };
}

macro_rules! choice_row {
    ($name:literal, $apply:ident, $choices:expr, $to:expr, $from:expr, $($f:ident).+) => {
        FieldRow {
            name: $name,
            apply: ApplyClass::$apply,
            kind: FieldKind::Choice($choices),
            flag: None,
            menu_label: None,
            get: |s| ($to)(s.$($f).+).to_owned(),
            set: |s, v| {
                s.$($f).+ = ($from)(v.trim())
                    .ok_or_else(|| format!("expected one of {}, got {v:?}", $choices.join(", ")))?;
                Ok(())
            },
            to_toml: |s| toml::Value::String(($to)(s.$($f).+).to_owned()),
            from_toml: |s, v| {
                let raw = expect_str(v, &$choices.join("|"))?;
                s.$($f).+ = ($from)(raw).ok_or_else(|| {
                    format!("expected one of {}, got {raw:?}", $choices.join(", "))
                })?;
                Ok(())
            },
            meters: None,
        }
    };
}

macro_rules! opt_int_row {
    ($name:literal, $apply:ident, $ty:ty, $none:literal, $syntax:literal, $min:expr, $max:expr, $($f:ident).+) => {
        FieldRow {
            name: $name,
            apply: ApplyClass::$apply,
            kind: FieldKind::Text { syntax: $syntax },
            flag: None,
            menu_label: None,
            get: |s| format_opt_int(s.$($f).+, $none),
            set: |s, v| {
                s.$($f).+ = parse_opt_int_str(v, $min, $max)?.map(|n| n as $ty);
                Ok(())
            },
            to_toml: |s| match s.$($f).+ {
                None => toml::Value::String($none.to_owned()),
                Some(n) => toml::Value::Integer(n as i64),
            },
            from_toml: |s, v| {
                s.$($f).+ = parse_opt_int_toml(v, $min, $max)?.map(|n| n as $ty);
                Ok(())
            },
            meters: None,
        }
    };
}

macro_rules! text_row {
    ($name:literal, $apply:ident, $syntax:literal, $fmt:expr, $parse:expr, $($f:ident).+) => {
        FieldRow {
            name: $name,
            apply: ApplyClass::$apply,
            kind: FieldKind::Text { syntax: $syntax },
            flag: None,
            menu_label: None,
            get: |s| ($fmt)(s.$($f).+),
            set: |s, v| { s.$($f).+ = ($parse)(v)?; Ok(()) },
            to_toml: |s| toml::Value::String(($fmt)(s.$($f).+)),
            from_toml: |s, v| { s.$($f).+ = ($parse)(expect_str(v, $syntax)?)?; Ok(()) },
            meters: None,
        }
    };
}

/// All 62 `RenderSettings::FIELDS` leaves in exact order (checked 1:1 by CPU unit tests).
pub static FIELDS: &[FieldRow] = &[
    FieldRow {
        name: "lighting.exposure",
        apply: ApplyClass::Live,
        kind: FieldKind::Text { syntax: "auto|E" },
        flag: Some("--exposure"),
        menu_label: Some("exposure"),
        get: |s| format_exposure(s.lighting.exposure),
        set: |s, v| {
            s.lighting.exposure = parse_exposure_val(v)?;
            Ok(())
        },
        to_toml: |s| match s.lighting.exposure {
            Exposure::Manual(v) => toml::Value::Float(f64::from(v)),
            Exposure::Auto(_) => toml::Value::String(format_exposure(s.lighting.exposure)),
        },
        from_toml: |s, v| {
            s.lighting.exposure = parse_exposure_toml(v)?;
            Ok(())
        },
        meters: None,
    },
    choice_row!(
        "lighting.tone_map",
        Live,
        &["aces", "identity"],
        tone_map_name,
        tone_map_from,
        lighting.tone_map
    ),
    bool_row!("lighting.lamp", Live, lighting.lamp)
        .with_flag("--lamp")
        .with_menu("lamp"),
    bool_row!("lighting.filter", Live, lighting.filter)
        .with_flag("--filter")
        .with_menu("filter"),
    int_row!(
        "lighting.atrous_iterations",
        Live,
        u32,
        1,
        4,
        lighting.atrous_iterations
    )
    .with_menu("filter iterations"),
    bool_row!("lighting.lamp_bounce", Live, lighting.lamp_bounce)
        .with_flag("--lamp-bounce")
        .with_menu("lamp bounce"),
    int_row!(
        "lighting.probe_freeze",
        Live,
        u32,
        1,
        MAX_PROBE_FREEZE,
        lighting.probe_freeze
    ),
    float_row!(
        "lighting.lamp_reach",
        Live,
        0.0,
        4096.0,
        lighting.lamp_reach
    )
    .with_meters(m_lamp_reach),
    float_row!(
        "lighting.probe_move_blend",
        Live,
        0.0,
        1.0,
        lighting.probe_move_blend
    ),
    int_row!(
        "lighting.bake_pool_bytes",
        Rebuild,
        u64,
        1,
        i64::MAX,
        lighting.bake_pool_bytes
    ),
    float_row!(
        "lighting.light_floor",
        Live,
        0.0,
        1.0e6,
        lighting.light_floor
    )
    .with_flag("--light-floor"),
    choice_row!(
        "lighting.entity_sun_shadow",
        Live,
        &["off", "hard"],
        EntitySunShadow::name,
        EntitySunShadow::from_name,
        lighting.entity_sun_shadow
    )
    .with_flag("--entity-sun-shadow")
    .with_menu("entity sun shadow"),
    choice_row!(
        "look.normal_mode",
        Live,
        &["face", "gradient27"],
        NormalMode::name,
        NormalMode::from_name,
        look.normal_mode
    )
    .with_flag("--look")
    .with_menu("look"),
    choice_row!(
        "look.view",
        Settle,
        &["shaded", "normals", "hitmask", "steps", "albedo"],
        ViewMode::name,
        ViewMode::from_name,
        look.view
    )
    .with_flag("--view")
    .with_menu("view"),
    int_row!(
        "look.translucent_layers",
        Live,
        u32,
        0,
        64,
        look.translucent_layers
    )
    .with_flag("--translucent-layers"),
    bool_row!("look.cutaway", Live, look.cutaway)
        .with_flag("--cutaway")
        .with_menu("cutaway"),
    text_row!(
        "look.far_normal",
        Live,
        "off|LO,HI",
        format_far_normal,
        parse_far_normal_val,
        look.far_normal
    )
    .with_flag("--far-normal")
    .with_menu("far normal"),
    bool_row!("color.speckle", Live, color.speckle).with_flag("--color-speckle"),
    bool_row!("color.drift", Live, color.drift).with_flag("--color-drift"),
    float_row!(
        "color.drift_cell_m",
        Live,
        DRIFT_MIN,
        DRIFT_MAX,
        color.drift_cell_m
    )
    .with_flag("--color-drift-cell")
    .with_meters(m_drift_cell),
    bool_row!("color.drift_octave", Live, color.drift_octave)
        .with_flag("--color-drift-octave")
        .with_menu("drift octave"),
    bool_row!("color.ao_ramp", Live, color.ao_ramp).with_flag("--color-ramp"),
    bool_row!("color.grain", Live, color.grain)
        .with_flag("--color-grain")
        .with_menu("voxel grain"),
    text_row!(
        "color.grain_px",
        Live,
        "LO,HI",
        format_pair,
        parse_grain_px,
        color.grain_px
    )
    .with_flag("--color-grain-px"),
    int_row!(
        "color.grain_cells",
        Live,
        u32,
        GRAIN_MIN,
        GRAIN_MAX,
        color.grain_cells
    )
    .with_flag("--color-grain-cells"),
    int_row!("lod.r_full", Live, i32, 1, 128, lod.r_full).with_meters(m_lod_r_full),
    choice_row!(
        "scale",
        Settle,
        &["1", "1.5", "2"],
        RenderScale::name,
        RenderScale::from_name,
        scale
    )
    .with_flag("--internal-scale")
    .with_menu("render scale"),
    choice_row!(
        "upscaler",
        Settle,
        &["off", "fsr2"],
        upscaler_name,
        upscaler_from,
        upscaler
    )
    .with_flag("--upscaler")
    .with_menu("upscaler"),
    float_row!("fsr2.sharpness", Live, 0.0, 1.0, fsr2.sharpness)
        .with_flag("--sharpen")
        .with_menu("sharpen"),
    float_row!(
        "fsr2.reactive_translucent",
        Live,
        0.0,
        10.0,
        fsr2.reactive_translucent
    ),
    opt_int_row!(
        "fsr2.jitter_phases",
        Live,
        u32,
        "off",
        "off|1..1024",
        1,
        1024,
        fsr2.jitter_phases
    )
    .with_flag("--jitter-phases")
    .with_menu("jitter phases"),
    bool_row!("fsr2.dither", Live, fsr2.dither).with_flag("--dither"),
    int_row!("light_cap", Live, u32, 1, MAX_LIGHTS, light_cap),
    int_row!("probe_spacing", Live, u32, 4, 64, probe_spacing)
        .with_flag("--probe-spacing")
        .with_meters(m_probe_spacing),
    choice_row!(
        "missing_light",
        Live,
        &["black", "neighbor", "parent", "chain"],
        MissingLight::name,
        MissingLight::from_name,
        missing_light
    )
    .with_menu("missing light"),
    text_row!(
        "bake.slice",
        Live,
        "WAITING,LANDED,DIG",
        |v: Slice| v.to_string(),
        |s: &str| Slice::from_str(s.trim()).map_err(|e| e.to_string()),
        bake.slice
    )
    .with_flag("--bake-slice"),
    int_row!(
        "bake.coarse_samples",
        Live,
        u32,
        0,
        MAX_COARSE,
        bake.coarse_samples
    )
    .with_flag("--coarse"),
    int_row!("bake.near", Live, i32, 0, 8, bake.near)
        .with_flag("--near")
        .with_meters(m_bake_near),
    opt_int_row!(
        "bake.full_first",
        Live,
        i32,
        "off",
        "off|0..8",
        0,
        8,
        bake.full_first
    )
    .with_flag("--full-first")
    .with_menu("full-first")
    .with_meters(m_bake_full_first),
    choice_row!(
        "bake.reach",
        Live,
        &["full", "partial"],
        ReachMode::name,
        ReachMode::from_name,
        bake.reach
    )
    .with_flag("--reach")
    .with_menu("reach"),
    bool_row!("bake.dig_reach", Live, bake.dig_reach),
    text_row!(
        "bake.tiers",
        Live,
        "NEAR,MID,FAR",
        format_tiers,
        parse_tiers,
        bake.tiers
    )
    .with_flag("--bake-tiers"),
    bool_row!("bake_thread", Live, bake_thread).with_flag("--bake-thread"),
    int_row!(
        "build.mirror_budget_bytes",
        Rebuild,
        u64,
        1,
        i64::MAX,
        build.mirror_budget_bytes
    )
    .with_flag("--mirror-budget"),
    opt_int_row!(
        "build.record_chunks",
        Rebuild,
        u64,
        "none",
        "none|N",
        1,
        i64::MAX,
        build.record_chunks
    ),
    int_row!(
        "build.light_samples",
        Rebuild,
        u32,
        1,
        U32_MAX,
        build.light_samples
    ),
    int_row!(
        "build.light_chunk_cap",
        Rebuild,
        u32,
        1,
        U32_MAX,
        build.light_chunk_cap
    ),
    int_row!(
        "build.light_radius",
        Rebuild,
        i32,
        0,
        64,
        build.light_radius
    )
    .with_flag("--light-radius")
    .with_meters(m_light_radius),
    int_row!(
        "build.light_sync_samples",
        Rebuild,
        u32,
        1,
        U32_MAX,
        build.light_sync_samples
    ),
    int_row!(
        "build.sync_budget_bytes",
        Rebuild,
        u64,
        1,
        i64::MAX,
        build.sync_budget_bytes
    ),
    FieldRow {
        name: "build.sync_budget_time",
        apply: ApplyClass::Rebuild,
        kind: FieldKind::Text { syntax: "0|MS" },
        flag: Some("--sync-ms"),
        menu_label: None,
        get: |s| format_sync_time(s.build.sync_budget_time),
        set: |s, v| {
            s.build.sync_budget_time = parse_sync_time_str(v)?;
            Ok(())
        },
        to_toml: |s| {
            toml::Value::Integer(s.build.sync_budget_time.map_or(0, |d| d.as_millis() as i64))
        },
        from_toml: |s, v| {
            s.build.sync_budget_time = parse_sync_time_toml(v)?;
            Ok(())
        },
        meters: None,
    },
    text_row!(
        "build.residency",
        Rebuild,
        "R_FULL,R_LOD",
        format_residency,
        parse_residency_val,
        build.residency
    )
    .with_flag("--residency")
    .with_meters(m_residency),
    opt_int_row!(
        "build.workers",
        Rebuild,
        usize,
        "auto",
        "auto|1..256",
        1,
        256,
        build.workers
    )
    .with_flag("--workers"),
    bool_row!("build.far_draw", Rebuild, build.far_draw)
        .with_flag("--far-field")
        .with_menu("far field")
        .with_meters(m_far_draw),
    text_row!(
        "output_hint",
        Rebuild,
        "none|WxH",
        format_output_hint,
        parse_output_hint,
        output_hint
    )
    .with_flag("--render"),
    text_row!(
        "mark_colors",
        Live,
        "r0,g0,b0;r1,g1,b1",
        format_mark_colors,
        parse_mark_colors,
        mark_colors
    ),
    int_row!("bloom_levels", Live, u32, 0, MAX_BLOOM, bloom_levels)
        .with_flag("--bloom")
        .with_menu("bloom"),
    float_row!("bloom_threshold", Live, 0.1, 16.0, bloom_threshold).with_flag("--bloom-threshold"),
    float_row!("bloom_knee", Live, 0.0, 4.0, bloom_knee).with_flag("--bloom-knee"),
    float_row!("bloom_strength", Live, 0.0, 1.0, bloom_strength).with_flag("--bloom-strength"),
    bool_row!("aerial", Live, aerial)
        .with_flag("--aerial")
        .with_menu("aerial"),
    choice_row!(
        "water_reflection",
        Live,
        &["sky", "coarse", "full"],
        WaterReflection::name,
        WaterReflection::from_name,
        water_reflection
    )
    .with_flag("--water-reflection")
    .with_menu("water reflection"),
    float_row!("water_foam", Live, 0.0, 2.0, water_foam)
        .with_flag("--water-foam")
        .with_menu("water foam"),
    float_row!("water_caustics", Live, 0.0, 2.0, water_caustics)
        .with_flag("--water-caustics")
        .with_menu("water caustics"),
    choice_row!(
        "volumetrics",
        Settle,
        &["off", "low", "medium", "high"],
        VolumetricQuality::name,
        VolumetricQuality::from_name,
        volumetrics
    )
    .with_flag("--volumetrics")
    .with_menu("volumetrics"),
    choice_row!(
        "clouds",
        Live,
        &["off", "low", "medium", "high"],
        CloudQuality::name,
        CloudQuality::from_name,
        clouds
    )
    .with_flag("--clouds")
    .with_menu("clouds"),
    choice_row!(
        "weather",
        Live,
        &["off", "low", "medium", "high"],
        WeatherQuality::name,
        WeatherQuality::from_name,
        weather
    )
    .with_flag("--weather")
    .with_menu("weather"),
    choice_row!(
        "grass",
        Live,
        &["off", "on"],
        Grass::name,
        Grass::from_name,
        grass
    )
    .with_flag("--grass")
    .with_menu("grass"),
    choice_row!(
        "foliage_detail",
        Live,
        &["off", "vines", "rich-vines", "fringes", "rich-dapple"],
        FoliageDetail::name,
        FoliageDetail::from_name,
        foliage_detail
    )
    .with_flag("--foliage-detail")
    .with_menu("foliage detail"),
    float_row!("wind.direction_deg", Live, 0.0, 360.0, wind.direction_deg),
    float_row!("wind.strength", Live, 0.0, 12.0, wind.strength)
        .with_flag("--wind")
        .with_menu("grass wind"),
    float_row!("wind.gust_scale_m", Live, 4.0, 64.0, wind.gust_scale_m),
    float_row!("wind.gust_speed", Live, 0.0, 20.0, wind.gust_speed),
];

#[cfg(test)]
mod tests {
    use super::{FieldKind, MAX_PROBE_FREEZE, field};
    use svet_render::RenderSettings;

    #[test]
    fn probe_freeze_ceiling_matches_render_clamp() {
        assert_eq!(MAX_PROBE_FREEZE as u32, svet_render::internals::MAX_AGE);

        let mut s = RenderSettings::default();
        s.lighting.probe_freeze = u32::MAX;
        assert_eq!(
            s.lighting
                .probe_freeze
                .clamp(1, svet_render::internals::MAX_AGE),
            MAX_PROBE_FREEZE as u32,
        );

        let row = field("lighting.probe_freeze").expect("lighting.probe_freeze row");
        assert_eq!(
            row.kind,
            FieldKind::Int {
                min: 1,
                max: MAX_PROBE_FREEZE,
            }
        );
        (row.set)(&mut s, &MAX_PROBE_FREEZE.to_string()).expect("max probe_freeze accepted");
        assert_eq!(s.lighting.probe_freeze, MAX_PROBE_FREEZE as u32);
        assert!((row.set)(&mut s, &(MAX_PROBE_FREEZE + 1).to_string()).is_err());
    }
}
