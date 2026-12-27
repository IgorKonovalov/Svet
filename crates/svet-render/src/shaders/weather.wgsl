// Shared cosmetic weather uniform and shading helpers (ADR-0031, Plan 0036).
//
// Bindings, group 0 (beside `common.wgsl`'s):
//  26  uniform  weather  WeatherUniform (`weather.rs`)
//
// Compiled after `common.wgsl` by `composite`, `froxel_scatter`, `sky_aerial`,
// and (Phases 2-3) `probe_update`, `fsr2/input` and `fall_map`.

struct WeatherUniform {
    // [flags, quality (0..3), seed_lo, tick_lo]
    info: vec4<u32>,
    // [rain, snow, cloud_coverage, haze]
    precip: vec4<f32>,
    // [wetness, leaf_water, puddles, snow_cover]
    moisture: vec4<f32>,
    // [wind_x_m_s, wind_y_m_s, aerosol_washout, time_s]
    wind_wash: vec4<f32>,
    // [flash_r, flash_g, flash_b, flash_prev_luma]
    flash: vec4<f32>,
    // [fall_origin_x_m, fall_origin_y_m, cell_m (0.2), map_res (1024.0)]
    fall_origin: vec4<f32>,
    // [slant_x, slant_y, ceiling_z_m, inv_span_m]
    fall_slant: vec4<f32>,
    // [particle_scale, flash_now_luma, wind_advect_x_m, wind_advect_y_m]
    precip_params: vec4<f32>,
};

@group(0) @binding(26) var<uniform> weather: WeatherUniform;

// Snow blanket linear albedo (`Plan 0036` Phase 1 Done when: `[0.90, 0.90, 0.92]`).
const WEATHER_SNOW_ALBEDO: vec3<f32> = vec3<f32>(0.90, 0.90, 0.92);
// Koschmieder 2% contrast extinction at `150 m` (`3.912023 / 150.0 m^-1`).
const WEATHER_HAZE_SIGMA_MAX: f32 = 0.026080153;
// Wet-deposition background aerosol scrub fraction at `aerosol_washout = 1.0`.
const WEATHER_AEROSOL_SCRUB: f32 = 0.65;

fn weather_active() -> bool {
    return (weather.info.x & WEATHER_FLAG_ACTIVE) != 0u;
}

fn weather_fall_map_active() -> bool {
    return (weather.info.x & WEATHER_FLAG_FALL_MAP) != 0u;
}

// Whether material `m` is a foliage-styled row (`SHADOW_AS_BRICK | SHADOW_ABSORB | SMOOTH_NORMAL`).
fn weather_is_foliage(m: u32) -> bool {
    return (u32(emission_scale[2u * EMISSION_ROWS + m]) & 7u) != 0u;
}

// Whether hit material `m` is excluded from surface wetness/snow cover (`LIQUID`, `TRANSLUCENT`,
// emissive, entity or under-liquid hits).
fn weather_surface_excluded(m: u32, is_entity: bool, under_liquid: bool) -> bool {
    if (is_entity || under_liquid) {
        return true;
    }
    let flags = bitcast<u32>(materials[m * 4u + 1u].w);
    if ((flags & (MATERIAL_LIQUID | MATERIAL_TRANSLUCENT)) != 0u) {
        return true;
    }
    return any(emission_of(m) > vec3<f32>(0.0));
}

// Effective background atmospheric Mie haze (`sky.haze`) after rain `aerosol_washout` wet
// deposition; returns `base_haze` bit-identically when weather is inactive or washout is 0.
fn weather_effective_sky_haze(base_haze: f32) -> f32 {
    if (!weather_active()) {
        return base_haze;
    }
    let wash = clamp(weather.wind_wash.z, 0.0, 1.0);
    if (wash <= 0.0) {
        return base_haze;
    }
    return max(base_haze * (1.0 - WEATHER_AEROSOL_SCRUB * wash), 0.35);
}

// Koschmieder humidity haze extinction in `m^-1` (`0.026080153` at `haze = 1.0, washout = 0.0`,
// corresponding to `150 m` visual range), gently cleared by post-rain `aerosol_washout`.
fn weather_haze_sigma_m() -> f32 {
    if (!weather_active()) {
        return 0.0;
    }
    let h = clamp(weather.precip.w, 0.0, 1.0);
    if (h <= 0.0) {
        return 0.0;
    }
    let wash = clamp(weather.wind_wash.z, 0.0, 1.0);
    let eff = h * (1.0 - 0.55 * wash);
    return WEATHER_HAZE_SIGMA_MAX * eff;
}

// Applies Lagarde roughness-weighted wetness (porosity = roughness; `leaf_water` on foliage-styled
// rows, `wetness` on rock/soil) and `snow_cover` onto exposed surface albedo.
fn weather_shade_albedo(
    base_albedo: vec3<f32>,
    m: u32,
    n: vec3<f32>,
    is_entity: bool,
    under_liquid: bool,
    sky_open: f32,
) -> vec3<f32> {
    if (!weather_active() || sky_open <= 0.0) {
        return base_albedo;
    }
    if (weather_surface_excluded(m, is_entity, under_liquid)) {
        return base_albedo;
    }
    let porosity = material_roughness(m);
    let w = select(weather.moisture.x, weather.moisture.y, weather_is_foliage(m)) * sky_open;
    var out = base_albedo * (1.0 - 0.45 * clamp(w, 0.0, 1.0) * porosity);
    let sc = clamp(weather.moisture.w, 0.0, 1.0);
    if (sc > 0.0) {
        let up = smoothstep(0.35, 0.70, n.z);
        let snow_w = clamp(sc * up * sky_open, 0.0, 1.0);
        out = mix(out, WEATHER_SNOW_ALBEDO, snow_w);
    }
    return out;
}
