// Shared cosmetic weather uniform, FallMap lookup and shading helpers (ADR-0031, Plan 0036).
//
// Bindings, group 0 (beside `common.wgsl`'s):
//  23  texture_2d<f32>  fall_map  1024^2 Rg32Float (`.r` z_top_m, `.g` 17x17 close_z_m), or
//                                 1x1 sentinel when clear / inside `fall_map.wgsl`
//  26  uniform          weather   WeatherUniform (`weather.rs`)
//
// Compiled after `common.wgsl` by `composite`, `froxel_scatter`, `sky_aerial`,
// `probe_update`, `fsr2/input`, `fall_map` and (Phase 3) `precip`.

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

@group(0) @binding(23) var fall_map: texture_2d<f32>;
@group(0) @binding(26) var<uniform> weather: WeatherUniform;

// Snow blanket linear albedo (`Plan 0036` Phase 1 Done when: `[0.90, 0.90, 0.92]`).
const WEATHER_SNOW_ALBEDO: vec3<f32> = vec3<f32>(0.90, 0.90, 0.92);
// Koschmieder 2% contrast extinction at `150 m` (`3.912023 / 150.0 m^-1`).
const WEATHER_HAZE_SIGMA_MAX: f32 = 0.026080153;
// Wet-deposition background aerosol scrub fraction at `aerosol_washout = 1.0`.
const WEATHER_AEROSOL_SCRUB: f32 = 0.65;
// Refractive index of water (`ADR-0029`, `F_0 = 0.0204`).
const WEATHER_WATER_IOR: f32 = 1.333;
// `cos(63 deg)`: cliffs steeper than 63 deg shed snow (`ADR-0031`).
const WEATHER_SNOW_CLIFF_COS: f32 = 0.4539905;

fn weather_active() -> bool {
    return (weather.info.x & WEATHER_FLAG_ACTIVE) != 0u;
}

fn weather_fall_map_active() -> bool {
    return (weather.info.x & WEATHER_FLAG_FALL_MAP) != 0u;
}

fn weather_voxel_size_m() -> f32 {
    return select(0.10, params.voxel_size, params.voxel_size > 0.0);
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

// Samples the `0.2 m` slanted `FallMap` with a `2 x 2` bilinear tap and `0.25 m` normal bias
// (`ADR-0031`). Returns `(sky_open, z_top_m, basin_depth_m)`. Outside the `204.8 m` active
// span (or when `FallMap` is inactive), falls back to `(1.0, p_m.z, 0.0)`.
fn weather_fall_sample(p_vox: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let vox_m = weather_voxel_size_m();
    let p_m = p_vox * vox_m;
    if (!weather_fall_map_active()) {
        return vec3<f32>(1.0, p_m.z, 0.0);
    }
    let up_lift = select(0.0, 0.15 * (1.0 - abs(n.z)), n.z >= -0.1);
    let q_m = p_m + n * 0.25 + vec3<f32>(0.0, 0.0, up_lift);
    let slant = weather.fall_slant.xy;
    let u_xy = q_m.xy + slant * q_m.z;
    let origin_m = weather.fall_origin.xy;
    let cell_m = weather.fall_origin.z;
    let res = weather.fall_origin.w;
    let rel_tex = (u_xy - origin_m) / cell_m;
    if (any(rel_tex < vec2<f32>(1.0)) || any(rel_tex >= vec2<f32>(res - 1.0))) {
        return vec3<f32>(1.0, p_m.z, 0.0);
    }
    let g_tex = u_xy / cell_m - 0.5;
    let base = vec2<i32>(floor(g_tex));
    let f = g_tex - vec2<f32>(base);
    var open_acc = 0.0;
    var z_acc = 0.0;
    var depth_acc = 0.0;
    for (var dy = 0; dy < 2; dy++) {
        let wy = select(1.0 - f.y, f.y, dy == 1);
        for (var dx = 0; dx < 2; dx++) {
            let wx = select(1.0 - f.x, f.x, dx == 1);
            let w = wx * wy;
            let tc = vec2<i32>((base.x + dx) & 1023, (base.y + dy) & 1023);
            let tap = textureLoad(fall_map, tc, 0).rg;
            let valid = tap.r > -1.0e8;
            let open_k = select(1.0, smoothstep(-0.12, 0.06, q_m.z - tap.r), valid);
            let z_k = select(p_m.z, tap.r, valid);
            let depth_k = select(0.0, max(tap.g - tap.r, 0.0), valid);
            open_acc += w * open_k;
            z_acc += w * z_k;
            depth_acc += w * depth_k;
        }
    }
    return vec3<f32>(clamp(open_acc, 0.0, 1.0), z_acc, depth_acc);
}

// Smooth `0.5 m` world-space value noise in `[0, 1]` for organic snow breakup (`ADR-0031`).
fn weather_hash2(p: vec2<i32>) -> f32 {
    let u = bitcast<vec2<u32>>(p);
    let h = hash_u32(u.x ^ hash_u32(u.y + 0x9E3779B9u));
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

fn weather_value_noise_2d(p_m: vec2<f32>) -> f32 {
    let g = p_m * 2.0;
    let i = vec2<i32>(floor(g));
    let f = g - vec2<f32>(i);
    let u = f * f * (3.0 - 2.0 * f);
    let a = weather_hash2(i);
    let b = weather_hash2(i + vec2<i32>(1, 0));
    let c = weather_hash2(i + vec2<i32>(0, 1));
    let d = weather_hash2(i + vec2<i32>(1, 1));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Slope- and noise-gated snow cover weight in `[0, 1]` using the `27`-count voxel gradient
// normal `n_slope`: blankets `15`-deg voxel stairs smoothly while leaving `>= 63`-deg cliffs
// (`70`-deg test cliffs have `n_g.z ~ 0.316`) bare.
fn weather_snow_weight(p_vox: vec3<f32>, n_slope: vec3<f32>, snow_open: f32) -> f32 {
    let sc = clamp(weather.moisture.w, 0.0, 1.0);
    if (sc <= 0.0 || snow_open <= 0.0) {
        return 0.0;
    }
    let p_m = p_vox * weather_voxel_size_m();
    let n_off = (weather_value_noise_2d(p_m.xy) - 0.5) * 0.14;
    let slope_w = smoothstep(WEATHER_SNOW_CLIFF_COS, 0.72, n_slope.z + n_off);
    return clamp(sc * slope_w * snow_open, 0.0, 1.0);
}

// Exact unpolarized dielectric Fresnel reflectance (`ADR-0029` equations, `eta_t = 1.333` for
// standing water puddles, `F_0 = 0.0204`).
fn weather_dielectric_fresnel(cos_i_in: f32, eta_i: f32, eta_t: f32) -> f32 {
    let cos_i = clamp(cos_i_in, 0.0, 1.0);
    let sin2_i = max(1.0 - cos_i * cos_i, 0.0);
    let eta = eta_i / max(eta_t, 1e-4);
    let sin2_t = eta * eta * sin2_i;
    if (sin2_t >= 1.0) {
        return 1.0;
    }
    let cos_t = sqrt(max(1.0 - sin2_t, 0.0));
    let r_par = (eta_t * cos_i - eta_i * cos_t) / max(eta_t * cos_i + eta_i * cos_t, 1e-7);
    let r_perp = (eta_i * cos_i - eta_t * cos_t) / max(eta_i * cos_i + eta_t * cos_t, 1e-7);
    return clamp(0.5 * (r_par * r_par + r_perp * r_perp), 0.0, 1.0);
}

// Closed-basin standing-puddle coverage weight in `[0, 1]`: requires near-horizontal rock/soil
// (`n.z > 0.9`), exposed `sky_open`, `close_z - z_top` above basin threshold (`>= 0.03 m`),
// and active wetness (`wetness > 0.55` or lingering `puddles` reservoir), suppressed under snow.
fn weather_puddle_mask(
    m: u32,
    n: vec3<f32>,
    is_entity: bool,
    under_liquid: bool,
    sky_open: f32,
    basin_depth_m: f32,
    snow_w: f32,
) -> f32 {
    if (!weather_active() || !weather_fall_map_active() || sky_open <= 0.0) {
        return 0.0;
    }
    if (weather_surface_excluded(m, is_entity, under_liquid) || weather_is_foliage(m)) {
        return 0.0;
    }
    let w_puddle = max(weather.moisture.z, smoothstep(0.55, 0.90, weather.moisture.x));
    if (w_puddle <= 0.0) {
        return 0.0;
    }
    let depth_w = smoothstep(0.03, 0.08, basin_depth_m);
    let flat_w = smoothstep(0.90, 0.96, n.z);
    let no_snow = 1.0 - smoothstep(0.20, 0.65, snow_w);
    return clamp(w_puddle * depth_w * flat_w * sky_open * no_snow, 0.0, 1.0);
}

// Analytic concentric rain-ripple normal perturbation on standing puddles when `rain > 0`.
fn weather_puddle_normal(p_xy_m: vec2<f32>, time_s: f32, rain: f32) -> vec3<f32> {
    if (rain <= 0.001) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    let cell = vec2<i32>(floor(p_xy_m * 1.25));
    let local = fract(p_xy_m * 1.25);
    var grad = vec2<f32>(0.0);
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let c = cell + vec2<i32>(dx, dy);
            let h0 = weather_hash2(c);
            let h1 = weather_hash2(c + vec2<i32>(19, 47));
            let h2 = weather_hash2(c + vec2<i32>(73, 13));
            let center = vec2<f32>(f32(dx) + 0.15 + 0.70 * h0, f32(dy) + 0.15 + 0.70 * h1);
            let dv = local - center;
            let r = length(dv);
            let phase = fract(time_s * (1.1 + 0.6 * h2) + h0);
            let ring_r = phase * 0.65;
            let dr = r - ring_r;
            let env = exp(-dr * dr * 55.0) * (1.0 - phase) * smoothstep(0.0, 0.08, phase);
            let wave = sin(dr * 36.0) * env;
            if (r > 1e-4) {
                grad += (dv / r) * wave;
            }
        }
    }
    let amp = 0.075 * clamp(rain, 0.0, 1.0);
    return normalize(vec3<f32>(-grad.x * amp, -grad.y * amp, 1.0));
}

// Applies Lagarde roughness-weighted wetness (porosity = roughness; `leaf_water` on foliage-styled
// rows, `wetness` on rock/soil), standing-puddle diffuse darkening (`0.30`), and slope-gated
// `snow_cover` onto exposed surface albedo.
fn weather_shade_albedo(
    base_albedo: vec3<f32>,
    m: u32,
    p_vox: vec3<f32>,
    n_slope: vec3<f32>,
    is_entity: bool,
    under_liquid: bool,
    sky_open: f32,
    snow_open: f32,
    puddle_mask: f32,
) -> vec3<f32> {
    if (!weather_active() || (sky_open <= 0.0 && snow_open <= 0.0)) {
        return base_albedo;
    }
    if (weather_surface_excluded(m, is_entity, under_liquid)) {
        return base_albedo;
    }
    let porosity = material_roughness(m);
    let w = select(weather.moisture.x, weather.moisture.y, weather_is_foliage(m)) * sky_open;
    var out = base_albedo * (1.0 - 0.45 * clamp(w, 0.0, 1.0) * porosity);
    if (puddle_mask > 0.0) {
        out = mix(out, base_albedo * 0.30, puddle_mask);
    }
    let snow_w = weather_snow_weight(p_vox, n_slope, snow_open);
    if (snow_w > 0.0) {
        out = mix(out, WEATHER_SNOW_ALBEDO, snow_w);
    }
    return out;
}
