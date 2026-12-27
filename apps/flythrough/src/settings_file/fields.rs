//! App-side 1:1 field table over `svet_render::RenderSettings::FIELDS` (ADR-0058).
//!
//! Every leaf in `RenderSettings::FIELDS` has one [`FieldRow`] here with its apply class, TOML
//! value kind, optional CLI flag and menu label, metric distance annotator, and validating
//! getters/setters. Both `--settings` and `inspect::tree` read this single table.

use super::{chunks_to_meters, far_limit_m, voxels_to_meters};
use crate::cli::{parse_far_normal, parse_residency};
use std::str::FromStr;
use svet_render::{
    CloudQuality, Profile, RenderSettings, VolumetricQuality, WeatherQuality,
    bake::{ReachMode, Slice},
    exposure::{AutoExposure, Exposure, Metering},
    settings::{
        ApplyClass, DRIFT_CELL_RANGE_M, EntitySunShadow, GRAIN_CELLS_RANGE, MAX_BLOOM_LEVELS,
        MissingLight, NormalMode, RenderScale, ToneMap, UpscalerChoice, ViewMode, WaterReflection,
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

// --- Shared parsing / formatting helpers ---

fn expect_bool(v: &toml::Value) -> Result<bool, String> {
    v.as_bool()
        .ok_or_else(|| format!("expected boolean, got {}", toml_type(v)))
}

fn expect_int(v: &toml::Value, min: i64, max: i64) -> Result<i64, String> {
    let n = v
        .as_integer()
        .ok_or_else(|| format!("expected integer in {min}..={max}, got {}", toml_type(v)))?;
    if !(min..=max).contains(&n) {
        return Err(format!("value {n} out of range {min}..={max}"));
    }
    Ok(n)
}

fn parse_int_str(s: &str, min: i64, max: i64) -> Result<i64, String> {
    let n: i64 = s
        .trim()
        .parse()
        .map_err(|_| format!("expected integer in {min}..={max}, got {s:?}"))?;
    if !(min..=max).contains(&n) {
        return Err(format!("value {n} out of range {min}..={max}"));
    }
    Ok(n)
}

fn expect_float(v: &toml::Value, min: f64, max: f64) -> Result<f32, String> {
    let f = v
        .as_float()
        .or_else(|| v.as_integer().map(|n| n as f64))
        .ok_or_else(|| format!("expected number in {min}..={max}, got {}", toml_type(v)))?;
    if !f.is_finite() || !(min..=max).contains(&f) {
        return Err(format!("value {f} out of range {min}..={max}"));
    }
    Ok(f as f32)
}

fn parse_float_str(s: &str, min: f64, max: f64) -> Result<f32, String> {
    let f: f64 = s
        .trim()
        .parse()
        .map_err(|_| format!("expected number in {min}..={max}, got {s:?}"))?;
    if !f.is_finite() || !(min..=max).contains(&f) {
        return Err(format!("value {f} out of range {min}..={max}"));
    }
    Ok(f as f32)
}

fn expect_str<'a>(v: &'a toml::Value, expected: &str) -> Result<&'a str, String> {
    v.as_str()
        .ok_or_else(|| format!("expected {expected}, got {}", toml_type(v)))
}

fn toml_type(v: &toml::Value) -> &'static str {
    match v {
        toml::Value::String(_) => "string",
        toml::Value::Integer(_) => "integer",
        toml::Value::Float(_) => "float",
        toml::Value::Boolean(_) => "boolean",
        toml::Value::Datetime(_) => "datetime",
        toml::Value::Array(_) => "array",
        toml::Value::Table(_) => "table",
    }
}

fn parse_bool_str(s: &str) -> Result<bool, String> {
    match s.trim() {
        "true" | "on" => Ok(true),
        "false" | "off" => Ok(false),
        other => Err(format!("expected true/false (or on/off), got {other:?}")),
    }
}

fn fmt_f32(v: f32) -> String {
    if v == 0.0 {
        "0".to_owned()
    } else {
        format!("{v}")
    }
}

fn format_exposure(e: Exposure) -> String {
    match e {
        Exposure::Manual(v) => fmt_f32(v),
        Exposure::Auto(a) if a == AutoExposure::eye() => "auto".to_owned(),
        Exposure::Auto(a) if a == AutoExposure::symmetric(1.5) => "auto:symmetric".to_owned(),
        Exposure::Auto(a) if a == AutoExposure::instant() => "auto:instant".to_owned(),
        Exposure::Auto(a) => format!(
            "auto:key={},comp={},min={},max={},tau={},{},{},{},metering={},rate={},strength={}",
            a.key,
            a.compensation_ev,
            a.min,
            a.max,
            a.tau_light,
            a.tau_cone,
            a.tau_rod,
            a.cone_floor,
            a.metering.name(),
            a.rate_ev_s,
            a.strength,
        ),
    }
}

fn parse_exposure_val(s: &str) -> Result<Exposure, String> {
    let t = s.trim();
    match t {
        "auto" | "auto:eye" => return Ok(Exposure::Auto(AutoExposure::eye())),
        "auto:symmetric" => return Ok(Exposure::Auto(AutoExposure::symmetric(1.5))),
        "auto:instant" => return Ok(Exposure::Auto(AutoExposure::instant())),
        _ => {}
    }
    if let Some(rest) = t.strip_prefix("auto:") {
        if rest.is_empty() {
            return Err(format!("empty auto exposure specification {t:?}"));
        }
        let mut a = AutoExposure::eye();
        let mut parts = rest.split(',');
        while let Some(part) = parts.next() {
            let Some((k, v)) = part.split_once('=') else {
                return Err(format!("invalid auto exposure token {part:?} in {t:?}"));
            };
            match k {
                "key" => a.key = parse_float_str(v, 1e-4, 1e4)?,
                "comp" => a.compensation_ev = parse_float_str(v, -16.0, 16.0)?,
                "min" => a.min = parse_float_str(v, 1e-6, 1e4)?,
                "max" => a.max = parse_float_str(v, 1e-6, 1e6)?,
                "rate" => a.rate_ev_s = parse_float_str(v, 0.0, 1e4)?,
                "strength" => a.strength = parse_float_str(v, 0.0, 1.0)?,
                "metering" => {
                    a.metering = match v {
                        "center" => Metering::default(),
                        "average" => Metering::Average,
                        _ => return Err(format!("metering takes center or average, not {v:?}")),
                    };
                }
                "tau" => {
                    let n1 = parts
                        .next()
                        .ok_or_else(|| format!("auto exposure tau needs 4 numbers, got {t:?}"))?;
                    let n2 = parts
                        .next()
                        .ok_or_else(|| format!("auto exposure tau needs 4 numbers, got {t:?}"))?;
                    let n3 = parts
                        .next()
                        .ok_or_else(|| format!("auto exposure tau needs 4 numbers, got {t:?}"))?;
                    a.tau_light = parse_float_str(v, 0.0, 1e4)?;
                    a.tau_cone = parse_float_str(n1, 0.0, 1e4)?;
                    a.tau_rod = parse_float_str(n2, 0.0, 1e4)?;
                    a.cone_floor = parse_float_str(n3, 0.0, 1e4)?;
                }
                _ => return Err(format!("unknown auto exposure field {k:?}")),
            }
        }
        return Ok(Exposure::Auto(a));
    }
    Ok(Exposure::Manual(parse_float_str(t, 1e-6, 1e6)?))
}

fn parse_exposure_toml(v: &toml::Value) -> Result<Exposure, String> {
    if let Some(s) = v.as_str() {
        return parse_exposure_val(s);
    }
    if let Some(f) = v.as_float().or_else(|| v.as_integer().map(|n| n as f64)) {
        if !f.is_finite() || !(1e-6..=1e6).contains(&f) {
            return Err(format!("manual exposure {f} out of range 1e-6..=1e6"));
        }
        return Ok(Exposure::Manual(f as f32));
    }
    Err(format!(
        "expected \"auto\" or positive number, got {}",
        toml_type(v)
    ))
}

fn tone_map_name(t: ToneMap) -> &'static str {
    match t {
        ToneMap::Aces => "aces",
        ToneMap::Identity => "identity",
    }
}

fn tone_map_from(s: &str) -> Option<ToneMap> {
    match s {
        "aces" => Some(ToneMap::Aces),
        "identity" => Some(ToneMap::Identity),
        _ => None,
    }
}

fn upscaler_name(u: UpscalerChoice) -> &'static str {
    match u {
        UpscalerChoice::Off => "off",
        UpscalerChoice::Fsr2 => "fsr2",
    }
}

fn upscaler_from(s: &str) -> Option<UpscalerChoice> {
    match s {
        "off" => Some(UpscalerChoice::Off),
        "fsr2" => Some(UpscalerChoice::Fsr2),
        _ => None,
    }
}

fn format_far_normal(f: [f32; 2]) -> String {
    if f[1] <= f[0] {
        "off".to_owned()
    } else {
        format!("{},{}", fmt_f32(f[0]), fmt_f32(f[1]))
    }
}

fn parse_far_normal_val(s: &str) -> Result<[f32; 2], String> {
    if s.trim() == "off" {
        Ok([0.0, 0.0])
    } else {
        parse_far_normal(s.trim())
    }
}

fn format_pair(p: [f32; 2]) -> String {
    format!("{},{}", fmt_f32(p[0]), fmt_f32(p[1]))
}

fn parse_grain_px(s: &str) -> Result<[f32; 2], String> {
    let err = || format!("expected LO,HI with 0 <= LO <= HI, got {s:?}");
    let (lo, hi) = s.trim().split_once(',').ok_or_else(err)?;
    let (lo, hi): (f32, f32) = (
        lo.trim().parse().map_err(|_| err())?,
        hi.trim().parse().map_err(|_| err())?,
    );
    if lo >= 0.0 && lo <= hi && hi.is_finite() {
        Ok([lo, hi])
    } else {
        Err(err())
    }
}

fn format_opt_int<T: ToString>(v: Option<T>, none: &str) -> String {
    v.map_or_else(|| none.to_owned(), |n| n.to_string())
}

fn parse_opt_int_str(s: &str, min: i64, max: i64) -> Result<Option<i64>, String> {
    let t = s.trim();
    if matches!(t, "off" | "none" | "auto") {
        Ok(None)
    } else {
        Ok(Some(parse_int_str(t, min, max)?))
    }
}

fn parse_opt_int_toml(v: &toml::Value, min: i64, max: i64) -> Result<Option<i64>, String> {
    if let Some(s) = v.as_str() {
        return parse_opt_int_str(s, min, max);
    }
    if v.is_integer() {
        return Ok(Some(expect_int(v, min, max)?));
    }
    Err(format!(
        "expected \"off\"/\"none\" or integer in {min}..={max}, got {}",
        toml_type(v)
    ))
}

fn format_tiers(t: [u32; 3]) -> String {
    format!("{},{},{}", t[0], t[1], t[2])
}

fn parse_tiers(s: &str) -> Result<[u32; 3], String> {
    let parts: Vec<u32> = s
        .trim()
        .split(',')
        .map(|p| p.trim().parse::<u32>().map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    match parts[..] {
        [a, b, c] if [a, b, c].iter().all(|x| (16..=65536).contains(x)) => Ok([a, b, c]),
        _ => Err("expected NEAR,MID,FAR, each 16..=65536".to_owned()),
    }
}

fn format_sync_time(d: Option<std::time::Duration>) -> String {
    d.map_or_else(
        || "0".to_owned(),
        |dur| (dur.as_millis() as u64).to_string(),
    )
}

fn parse_sync_time_str(s: &str) -> Result<Option<std::time::Duration>, String> {
    let t = s.trim();
    if matches!(t, "0" | "off" | "none") {
        return Ok(None);
    }
    let ms = parse_int_str(t, 0, 60_000)? as u64;
    Ok((ms > 0).then(|| std::time::Duration::from_millis(ms)))
}

fn parse_sync_time_toml(v: &toml::Value) -> Result<Option<std::time::Duration>, String> {
    if let Some(s) = v.as_str() {
        return parse_sync_time_str(s);
    }
    if v.is_integer() {
        let ms = expect_int(v, 0, 60_000)? as u64;
        return Ok((ms > 0).then(|| std::time::Duration::from_millis(ms)));
    }
    Err(format!(
        "expected milliseconds 0..=60000 or \"off\", got {}",
        toml_type(v)
    ))
}

fn format_residency(r: svet_world::stream::Residency) -> String {
    if r.hysteresis == 1 {
        format!("{},{}", r.r_full, r.r_lod)
    } else {
        format!("{},{},{}", r.r_full, r.r_lod, r.hysteresis)
    }
}

fn parse_residency_val(s: &str) -> Result<svet_world::stream::Residency, String> {
    let parts: Vec<&str> = s.trim().split(',').collect();
    if parts.len() == 2 {
        return parse_residency(s.trim());
    }
    if parts.len() == 3 {
        let r_full = parse_int_str(parts[0], 1, 128)? as i32;
        let r_lod = parse_int_str(parts[1], i64::from(r_full), 256)? as i32;
        let hysteresis = parse_int_str(parts[2], 0, 16)? as i32;
        return Ok(svet_world::stream::Residency {
            r_full,
            r_lod,
            hysteresis,
            clip: None,
        });
    }
    Err(format!(
        "expected R_FULL,R_LOD (or R_FULL,R_LOD,HYSTERESIS), got {s:?}"
    ))
}

fn format_output_hint(h: Option<[u32; 2]>) -> String {
    h.map_or_else(|| "none".to_owned(), |[w, h]| format!("{w}x{h}"))
}

fn parse_output_hint(s: &str) -> Result<Option<[u32; 2]>, String> {
    let t = s.trim();
    if matches!(t, "none" | "window" | "off") {
        return Ok(None);
    }
    let (w, h) = t
        .split_once('x')
        .ok_or_else(|| format!("expected WxH or \"none\", got {s:?}"))?;
    Ok(Some([
        parse_int_str(w, 64, 16384)? as u32,
        parse_int_str(h, 64, 16384)? as u32,
    ]))
}

fn format_mark_colors(c: [[f32; 3]; 2]) -> String {
    format!(
        "{},{},{};{},{},{}",
        fmt_f32(c[0][0]),
        fmt_f32(c[0][1]),
        fmt_f32(c[0][2]),
        fmt_f32(c[1][0]),
        fmt_f32(c[1][1]),
        fmt_f32(c[1][2]),
    )
}

fn parse_mark_colors(s: &str) -> Result<[[f32; 3]; 2], String> {
    let err = || format!("expected r0,g0,b0;r1,g1,b1 in 0..=1, got {s:?}");
    let (a, b) = s.trim().split_once(';').ok_or_else(err)?;
    let triple = |part: &str| -> Result<[f32; 3], String> {
        let xs: Vec<f32> = part
            .split(',')
            .map(|x| parse_float_str(x, 0.0, 1.0))
            .collect::<Result<_, _>>()?;
        match xs[..] {
            [r, g, b] => Ok([r, g, b]),
            _ => Err(err()),
        }
    };
    Ok([triple(a)?, triple(b)?])
}

// --- Metric distance formatters ---

fn m_lamp_reach(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(voxels_to_meters(s.lighting.lamp_reach, vs))
}
fn m_drift_cell(s: &RenderSettings, _: Profile, _: f32) -> Option<String> {
    Some(format!("{} m", s.color.drift_cell_m.round() as i64))
}
fn m_lod_r_full(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(format!("{} m full", chunks_to_meters(s.lod.r_full, vs)))
}
fn m_probe_spacing(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(voxels_to_meters(s.probe_spacing as f32, vs))
}
fn m_bake_near(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(format!("{} m", chunks_to_meters(s.bake.near, vs)))
}
fn m_bake_full_first(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    s.bake
        .full_first
        .map(|r| format!("{} m", chunks_to_meters(r, vs)))
}
fn m_light_radius(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(format!("{} m", chunks_to_meters(s.build.light_radius, vs)))
}
fn m_residency(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    let r = s.build.residency;
    Some(format!(
        "{} m full, {} m lod",
        chunks_to_meters(r.r_full, vs),
        chunks_to_meters(r.r_lod, vs)
    ))
}
fn m_far_draw(s: &RenderSettings, p: Profile, vs: f32) -> Option<String> {
    let limit = far_limit_m(s.build.residency.r_full, p, vs);
    Some(if s.build.far_draw {
        format!("{limit} m far limit")
    } else {
        format!("off, {limit} m far limit")
    })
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
        &["off", "sky", "coarse", "full"],
        WaterReflection::name,
        WaterReflection::from_name,
        water_reflection
    )
    .with_flag("--water-reflection")
    .with_menu("water reflection"),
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
