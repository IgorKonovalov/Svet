//! Per-field alternate test values for [`RenderSettings::FIELDS`] (ADR-0055).

use crate::bake::ReachMode;

use super::{
    CloudQuality, DEFAULT_FAR_NORMAL, FoliageDetail, Grass, Lighting, LookSettings, MissingLight,
    RenderScale, RenderSettings, UpscalerChoice, VolumetricQuality, WaterReflection,
    WeatherQuality,
};

impl RenderSettings {
    /// `self` with field `name` given a value other than its own, the others as they are: the
    /// test value of each row of [`RenderSettings::FIELDS`], for the tests that prove each
    /// field's class. `None` for no field.
    pub fn with_test_value(&self, name: &str) -> Option<Self> {
        let mut s = self.clone();
        if let Some(field) = name.strip_prefix("lighting.") {
            return lighting_test_value(&mut s.lighting, field).then_some(s);
        }
        if let Some(field) = name.strip_prefix("look.") {
            return look_test_value(&mut s.look, field).then_some(s);
        }
        match name {
            "color.speckle" => flip(&mut s.color.speckle),
            "color.drift" => flip(&mut s.color.drift),
            "color.drift_cell_m" => s.color.drift_cell_m += 8.0,
            "color.drift_octave" => flip(&mut s.color.drift_octave),
            "color.ao_ramp" => flip(&mut s.color.ao_ramp),
            "color.grain" => flip(&mut s.color.grain),
            "color.grain_px" => s.color.grain_px = s.color.grain_px.map(|v| v + 4.0),
            "color.grain_cells" => s.color.grain_cells += 1,
            "lod.r_full" => s.lod.r_full += 1,
            "scale" => other(&mut s.scale, RenderScale::OneHalf, RenderScale::Two),
            "upscaler" => other(&mut s.upscaler, UpscalerChoice::Fsr2, UpscalerChoice::Off),
            "fsr2.sharpness" => {
                s.fsr2.sharpness = if s.fsr2.sharpness == 0.25 { 0.5 } else { 0.25 }
            }
            "fsr2.reactive_translucent" => s.fsr2.reactive_translucent /= 2.0,
            "fsr2.jitter_phases" => {
                s.fsr2.jitter_phases = if s.fsr2.jitter_phases.is_some() {
                    None
                } else {
                    Some(16)
                }
            }
            "fsr2.dither" => flip(&mut s.fsr2.dither),
            "light_cap" => s.light_cap = if s.light_cap == 4 { 16 } else { 4 },
            "probe_spacing" => s.probe_spacing = if s.probe_spacing == 8 { 16 } else { 8 },
            "missing_light" => other(
                &mut s.missing_light,
                MissingLight::Chain,
                MissingLight::Black,
            ),
            "bake.slice" => s.bake.slice.waiting_ms += 1.0,
            "bake.coarse_samples" => s.bake.coarse_samples = s.bake.coarse_samples / 2 + 1,
            "bake.near" => s.bake.near += 1,
            "bake.full_first" => {
                s.bake.full_first = if s.bake.full_first.is_some() {
                    None
                } else {
                    Some(2)
                }
            }
            "bake.reach" => other(&mut s.bake.reach, ReachMode::Full, ReachMode::Partial),
            "bake.dig_reach" => flip(&mut s.bake.dig_reach),
            "bake.tiers" => s.bake.tiers[1] /= 2,
            "build.mirror_budget_bytes" => s.build.mirror_budget_bytes /= 2,
            "build.record_chunks" => {
                s.build.record_chunks = if s.build.record_chunks.is_some() {
                    None
                } else {
                    Some(64)
                }
            }
            "build.light_samples" => s.build.light_samples /= 2,
            "build.light_chunk_cap" => s.build.light_chunk_cap /= 2,
            "build.light_radius" => s.build.light_radius += 1,
            "build.light_sync_samples" => s.build.light_sync_samples /= 2,
            "build.sync_budget_bytes" => s.build.sync_budget_bytes /= 2,
            "build.sync_budget_time" => {
                s.build.sync_budget_time = if s.build.sync_budget_time.is_some() {
                    None
                } else {
                    Some(std::time::Duration::from_millis(2))
                }
            }
            "build.residency" => s.build.residency.r_full -= 1,
            "build.workers" => {
                s.build.workers = if s.build.workers.is_some() {
                    None
                } else {
                    Some(2)
                }
            }
            "build.far_draw" => flip(&mut s.build.far_draw),
            "output_hint" => {
                s.output_hint = if s.output_hint.is_some() {
                    None
                } else {
                    Some([1280, 720])
                }
            }
            "mark_colors" => s.mark_colors.swap(0, 1),
            "bloom_levels" => s.bloom_levels = if s.bloom_levels == 3 { 5 } else { 3 },
            "bloom_threshold" => s.bloom_threshold += 0.5,
            "bloom_knee" => s.bloom_knee /= 2.0,
            "bloom_strength" => s.bloom_strength *= 2.0,
            "bake_thread" => flip(&mut s.bake_thread),
            "aerial" => flip(&mut s.aerial),
            "water_reflection" => other(
                &mut s.water_reflection,
                WaterReflection::CoarseTrace,
                WaterReflection::Sky,
            ),
            "water_foam" => s.water_foam = if s.water_foam == 0.0 { 1.0 } else { 0.0 },
            "water_caustics" => s.water_caustics = if s.water_caustics == 0.0 { 1.0 } else { 0.0 },
            "volumetrics" => other(
                &mut s.volumetrics,
                VolumetricQuality::Medium,
                VolumetricQuality::Off,
            ),
            "clouds" => other(&mut s.clouds, CloudQuality::Medium, CloudQuality::Off),
            "weather" => other(&mut s.weather, WeatherQuality::Medium, WeatherQuality::Off),
            "grass" => other(&mut s.grass, Grass::On, Grass::Off),
            "foliage_detail" => other(
                &mut s.foliage_detail,
                FoliageDetail::Fringes,
                FoliageDetail::Off,
            ),
            "wind.direction_deg" => other(&mut s.wind.direction_deg, 35.0, 120.0),
            "wind.strength" => other(&mut s.wind.strength, 3.0, 8.0),
            "wind.gust_scale_m" => other(&mut s.wind.gust_scale_m, 14.0, 24.0),
            "wind.gust_speed" => other(&mut s.wind.gust_speed, 3.5, 7.0),
            _ => return None,
        }
        Some(s)
    }
}

/// Gives `v` the value of `a` and `b` it does not hold.
fn other<T: PartialEq + Copy>(v: &mut T, a: T, b: T) {
    *v = if *v == a { b } else { a };
}

fn flip(b: &mut bool) {
    *b = !*b;
}

/// [`RenderSettings::with_test_value`] for the look's field `name`; false for no field.
fn look_test_value(l: &mut LookSettings, name: &str) -> bool {
    use crate::frame::{NormalMode, ViewMode};
    match name {
        "normal_mode" => other(&mut l.normal_mode, NormalMode::Face, NormalMode::Gradient27),
        "view" => other(&mut l.view, ViewMode::Shaded, ViewMode::Normals),
        "translucent_layers" => {
            l.translucent_layers = if l.translucent_layers == 2 { 4 } else { 2 }
        }
        "cutaway" => flip(&mut l.cutaway),
        "far_normal" => other(&mut l.far_normal, [0.0; 2], DEFAULT_FAR_NORMAL),
        _ => return false,
    }
    true
}

/// [`RenderSettings::with_test_value`] for the lighting's field `name`; false for no field.
fn lighting_test_value(l: &mut Lighting, name: &str) -> bool {
    use crate::exposure::Exposure;
    use crate::frame::ToneMap;
    match name {
        "exposure" => {
            l.exposure = match l.exposure {
                Exposure::Manual(e) => Exposure::Manual(e * 2.0),
                Exposure::Auto(_) => Exposure::Manual(1.0),
            }
        }
        "tone_map" => other(&mut l.tone_map, ToneMap::Aces, ToneMap::Identity),
        "lamp" => flip(&mut l.lamp),
        "entity_sun_shadow" => other(
            &mut l.entity_sun_shadow,
            crate::frame::EntitySunShadow::Off,
            crate::frame::EntitySunShadow::Hard,
        ),
        "filter" => flip(&mut l.filter),
        "atrous_iterations" => l.atrous_iterations = if l.atrous_iterations == 2 { 4 } else { 2 },
        "lamp_bounce" => flip(&mut l.lamp_bounce),
        "probe_freeze" => l.probe_freeze += 1,
        "lamp_reach" => l.lamp_reach *= 2.0,
        "probe_move_blend" => l.probe_move_blend /= 2.0,
        "bake_pool_bytes" => l.bake_pool_bytes *= 2,
        "light_floor" => l.light_floor *= 2.0,
        _ => return false,
    }
    true
}
