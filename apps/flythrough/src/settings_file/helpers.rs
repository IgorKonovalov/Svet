//! Parsing, formatting and metric distance helpers for [`super::fields::FIELDS`].

use super::{chunks_to_meters, far_limit_m, voxels_to_meters};
use crate::cli::{parse_far_normal, parse_residency};
use svet_render::{
    Profile, RenderSettings,
    exposure::{AutoExposure, Exposure, Metering},
    settings::{ToneMap, UpscalerChoice},
};

pub(super) fn expect_bool(v: &toml::Value) -> Result<bool, String> {
    v.as_bool()
        .ok_or_else(|| format!("expected boolean, got {}", toml_type(v)))
}

pub(super) fn expect_int(v: &toml::Value, min: i64, max: i64) -> Result<i64, String> {
    let n = v
        .as_integer()
        .ok_or_else(|| format!("expected integer in {min}..={max}, got {}", toml_type(v)))?;
    if !(min..=max).contains(&n) {
        return Err(format!("value {n} out of range {min}..={max}"));
    }
    Ok(n)
}

pub(super) fn parse_int_str(s: &str, min: i64, max: i64) -> Result<i64, String> {
    let n: i64 = s
        .trim()
        .parse()
        .map_err(|_| format!("expected integer in {min}..={max}, got {s:?}"))?;
    if !(min..=max).contains(&n) {
        return Err(format!("value {n} out of range {min}..={max}"));
    }
    Ok(n)
}

pub(super) fn expect_float(v: &toml::Value, min: f64, max: f64) -> Result<f32, String> {
    let f = v
        .as_float()
        .or_else(|| v.as_integer().map(|n| n as f64))
        .ok_or_else(|| format!("expected number in {min}..={max}, got {}", toml_type(v)))?;
    if !f.is_finite() || !(min..=max).contains(&f) {
        return Err(format!("value {f} out of range {min}..={max}"));
    }
    Ok(f as f32)
}

pub(super) fn parse_float_str(s: &str, min: f64, max: f64) -> Result<f32, String> {
    let f: f64 = s
        .trim()
        .parse()
        .map_err(|_| format!("expected number in {min}..={max}, got {s:?}"))?;
    if !f.is_finite() || !(min..=max).contains(&f) {
        return Err(format!("value {f} out of range {min}..={max}"));
    }
    Ok(f as f32)
}

pub(super) fn expect_str<'a>(v: &'a toml::Value, expected: &str) -> Result<&'a str, String> {
    v.as_str()
        .ok_or_else(|| format!("expected {expected}, got {}", toml_type(v)))
}

pub(super) fn toml_type(v: &toml::Value) -> &'static str {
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

pub(super) fn parse_bool_str(s: &str) -> Result<bool, String> {
    match s.trim() {
        "true" | "on" => Ok(true),
        "false" | "off" => Ok(false),
        other => Err(format!("expected true/false (or on/off), got {other:?}")),
    }
}

pub(super) fn fmt_f32(v: f32) -> String {
    if v == 0.0 {
        "0".to_owned()
    } else {
        format!("{v}")
    }
}

pub(super) fn format_exposure(e: Exposure) -> String {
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

pub(super) fn parse_exposure_val(s: &str) -> Result<Exposure, String> {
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

pub(super) fn parse_exposure_toml(v: &toml::Value) -> Result<Exposure, String> {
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

pub(super) fn tone_map_name(t: ToneMap) -> &'static str {
    match t {
        ToneMap::Aces => "aces",
        ToneMap::Identity => "identity",
    }
}

pub(super) fn tone_map_from(s: &str) -> Option<ToneMap> {
    match s {
        "aces" => Some(ToneMap::Aces),
        "identity" => Some(ToneMap::Identity),
        _ => None,
    }
}

pub(super) fn upscaler_name(u: UpscalerChoice) -> &'static str {
    match u {
        UpscalerChoice::Off => "off",
        UpscalerChoice::Fsr2 => "fsr2",
    }
}

pub(super) fn upscaler_from(s: &str) -> Option<UpscalerChoice> {
    match s {
        "off" => Some(UpscalerChoice::Off),
        "fsr2" => Some(UpscalerChoice::Fsr2),
        _ => None,
    }
}

pub(super) fn format_far_normal(f: [f32; 2]) -> String {
    if f[1] <= f[0] {
        "off".to_owned()
    } else {
        format!("{},{}", fmt_f32(f[0]), fmt_f32(f[1]))
    }
}

pub(super) fn parse_far_normal_val(s: &str) -> Result<[f32; 2], String> {
    if s.trim() == "off" {
        Ok([0.0, 0.0])
    } else {
        parse_far_normal(s.trim())
    }
}

pub(super) fn format_pair(p: [f32; 2]) -> String {
    format!("{},{}", fmt_f32(p[0]), fmt_f32(p[1]))
}

pub(super) fn parse_grain_px(s: &str) -> Result<[f32; 2], String> {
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

pub(super) fn format_opt_int<T: ToString>(v: Option<T>, none: &str) -> String {
    v.map_or_else(|| none.to_owned(), |n| n.to_string())
}

pub(super) fn parse_opt_int_str(s: &str, min: i64, max: i64) -> Result<Option<i64>, String> {
    let t = s.trim();
    if matches!(t, "off" | "none" | "auto") {
        Ok(None)
    } else {
        Ok(Some(parse_int_str(t, min, max)?))
    }
}

pub(super) fn parse_opt_int_toml(
    v: &toml::Value,
    min: i64,
    max: i64,
) -> Result<Option<i64>, String> {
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

pub(super) fn format_tiers(t: [u32; 3]) -> String {
    format!("{},{},{}", t[0], t[1], t[2])
}

pub(super) fn parse_tiers(s: &str) -> Result<[u32; 3], String> {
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

pub(super) fn format_sync_time(d: Option<std::time::Duration>) -> String {
    d.map_or_else(
        || "0".to_owned(),
        |dur| (dur.as_millis() as u64).to_string(),
    )
}

pub(super) fn parse_sync_time_str(s: &str) -> Result<Option<std::time::Duration>, String> {
    let t = s.trim();
    if matches!(t, "0" | "off" | "none") {
        return Ok(None);
    }
    let ms = parse_int_str(t, 0, 60_000)? as u64;
    Ok((ms > 0).then(|| std::time::Duration::from_millis(ms)))
}

pub(super) fn parse_sync_time_toml(v: &toml::Value) -> Result<Option<std::time::Duration>, String> {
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

pub(super) fn format_residency(r: svet_world::stream::Residency) -> String {
    if r.hysteresis == 1 {
        format!("{},{}", r.r_full, r.r_lod)
    } else {
        format!("{},{},{}", r.r_full, r.r_lod, r.hysteresis)
    }
}

pub(super) fn parse_residency_val(s: &str) -> Result<svet_world::stream::Residency, String> {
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

pub(super) fn format_output_hint(h: Option<[u32; 2]>) -> String {
    h.map_or_else(|| "none".to_owned(), |[w, h]| format!("{w}x{h}"))
}

pub(super) fn parse_output_hint(s: &str) -> Result<Option<[u32; 2]>, String> {
    let t = s.trim();
    if matches!(t, "none" | "window" | "off") {
        Ok(None)
    } else {
        let (w, h) = t
            .split_once('x')
            .ok_or_else(|| format!("expected WxH or \"none\", got {s:?}"))?;
        Ok(Some([
            parse_int_str(w, 64, 16384)? as u32,
            parse_int_str(h, 64, 16384)? as u32,
        ]))
    }
}

pub(super) fn format_mark_colors(c: [[f32; 3]; 2]) -> String {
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

pub(super) fn parse_mark_colors(s: &str) -> Result<[[f32; 3]; 2], String> {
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

pub(super) fn m_lamp_reach(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(voxels_to_meters(s.lighting.lamp_reach, vs))
}
pub(super) fn m_drift_cell(s: &RenderSettings, _: Profile, _: f32) -> Option<String> {
    Some(format!("{} m", s.color.drift_cell_m.round() as i64))
}
pub(super) fn m_lod_r_full(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(format!("{} m full", chunks_to_meters(s.lod.r_full, vs)))
}
pub(super) fn m_probe_spacing(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(voxels_to_meters(s.probe_spacing as f32, vs))
}
pub(super) fn m_bake_near(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(format!("{} m", chunks_to_meters(s.bake.near, vs)))
}
pub(super) fn m_bake_full_first(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    s.bake
        .full_first
        .map(|r| format!("{} m", chunks_to_meters(r, vs)))
}
pub(super) fn m_light_radius(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    Some(format!("{} m", chunks_to_meters(s.build.light_radius, vs)))
}
pub(super) fn m_residency(s: &RenderSettings, _: Profile, vs: f32) -> Option<String> {
    let r = s.build.residency;
    Some(format!(
        "{} m full, {} m lod",
        chunks_to_meters(r.r_full, vs),
        chunks_to_meters(r.r_lod, vs)
    ))
}
pub(super) fn m_far_draw(s: &RenderSettings, p: Profile, vs: f32) -> Option<String> {
    let limit = far_limit_m(s.build.residency.r_full, p, vs);
    Some(if s.build.far_draw {
        format!("{limit} m far limit")
    } else {
        format!("off, {limit} m far limit")
    })
}
