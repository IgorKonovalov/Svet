// Shared cosmetic weather uniform, FallMap lookup and shading helpers (ADR-0031, Plan 0036).
//
// Bindings, group 0 (beside `common.wgsl`'s):
//  23  texture_2d<f32>  fall_map  1024^2 Rg32Float (`.r` z_top_m, `.g` 17x17 close_z_m), or
//                                 1x1 sentinel when clear / inside `fall_map.wgsl`
//  26  uniform          weather   WeatherUniform (`weather.rs`)
//
// Compiled after `common.wgsl` by `composite`, `froxel_scatter`, `sky_aerial`,
// `probe_update`, `fsr2/input`, `fall_map`, `cloud_sky`, `cloud_march` and `precip`.

struct WeatherZoneGpu {
    // [aabb_min.x, aabb_min.y, aabb_min.z, ceiling_z_m]
    min_ceil: vec4<f32>,
    // [aabb_max.x, aabb_max.y, aabb_max.z, intensity]
    max_inten: vec4<f32>,
    // [wind_x, wind_y, kind_code (0=Drip,1=Snow,2=Spores,3=Arcs), active]
    wind_kind: vec4<f32>,
};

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
    // [axis_x, axis_y, origin_x_m, origin_y_m] (ADR-0134 Z-up storm front)
    storm_axis: vec4<f32>,
    // [phase, weight, twist, scale] (ADR-0134 Z-up storm front)
    storm_timing: vec4<f32>,
    // [curtain_weight, bow_weight, gust, cloud_travel_m] (ADR-0134)
    curtain_bow: vec4<f32>,
    // [return_stroke, impact, afterglow, age_s] (ADR-0134 5-stage discharge)
    discharge: vec4<f32>,
    // [impact_x_m, impact_y_m, impact_z_m, charge] (ADR-0134 contact + pocket excitation)
    impact_pos: vec4<f32>,
    // [pocket_x_m, pocket_y_m, pocket_alt_m, pocket_scale] (ADR-0134 Schneider pocket)
    pocket_pos: vec4<f32>,
    // [zone_count, 0, 0, 0] (ADR-0134 subterranean weather zones)
    zone_info: vec4<u32>,
    // Up to MAX_WEATHER_ZONES (16) subterranean micro-climate volumes.
    zones: array<WeatherZoneGpu, MAX_WEATHER_ZONES>,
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

fn weather_storm_front_active() -> bool {
    return (weather.info.x & WEATHER_FLAG_STORM_FRONT) != 0u;
}

fn weather_lightning_pocket_active() -> bool {
    return (weather.info.x & WEATHER_FLAG_POCKET) != 0u;
}

fn weather_zones_active() -> bool {
    return (weather.info.x & WEATHER_FLAG_ZONES) != 0u && weather.zone_info.x > 0u;
}

// Resolves the active subterranean `WeatherZone` enclosing world-metre `p_m`, picking the
// lowest `ceiling_z_m` deterministically when zones overlap (`ADR-0134`).
// Returns `vec4(kind_code, intensity, ceiling_z_m, found_0_or_1)`.
fn weather_zone_at(p_m: vec3<f32>) -> vec4<f32> {
    if (!weather_zones_active()) {
        return vec4<f32>(0.0);
    }
    let count = min(weather.zone_info.x, MAX_WEATHER_ZONES);
    var best_ceil = 1.0e30;
    var out = vec4<f32>(0.0);
    for (var i = 0u; i < count; i++) {
        let z = weather.zones[i];
        if (z.wind_kind.w < 0.5) {
            continue;
        }
        let lo = z.min_ceil.xyz;
        let hi = z.max_inten.xyz;
        let ceil_z = min(z.min_ceil.w, hi.z);
        if (p_m.x >= lo.x && p_m.x <= hi.x
            && p_m.y >= lo.y && p_m.y <= hi.y
            && p_m.z >= lo.z && p_m.z <= ceil_z) {
            if (ceil_z < best_ceil) {
                best_ceil = ceil_z;
                out = vec4<f32>(z.wind_kind.z, z.max_inten.w, ceil_z, 1.0);
            }
        }
    }
    return out;
}

// Returns true when world-metre `p_m` sits inside any active subterranean `Arcs` zone AABB.
fn weather_in_arcs_zone(p_m: vec3<f32>) -> bool {
    if (!weather_zones_active()) {
        return false;
    }
    let count = min(weather.zone_info.x, MAX_WEATHER_ZONES);
    for (var i = 0u; i < count; i++) {
        let z = weather.zones[i];
        if (z.wind_kind.w < 0.5 || abs(z.wind_kind.z - 3.0) > 0.25) {
            continue;
        }
        let lo = z.min_ceil.xyz;
        let hi = z.max_inten.xyz;
        let ceil_z = min(z.min_ceil.w, hi.z);
        if (p_m.x >= lo.x && p_m.x <= hi.x
            && p_m.y >= lo.y && p_m.y <= hi.y
            && p_m.z >= lo.z && p_m.z <= ceil_z) {
            return true;
        }
    }
    return false;
}

// Returns `vec2(ceiling_z_m, found_0_or_1)` for `fall_map.wgsl` when the wind-slanted ray at
// `u_xy_m` enters any active `Drip` or `Snow` subterranean `WeatherZone` ceiling footprint
// (`p_xy = u_xy_m - slant * ceil_z`, picking lowest `ceiling_z_m`).
fn weather_zone_trace_ceiling(u_xy_m: vec2<f32>, slant: vec2<f32>) -> vec2<f32> {
    if (!weather_zones_active()) {
        return vec2<f32>(0.0, 0.0);
    }
    let count = min(weather.zone_info.x, MAX_WEATHER_ZONES);
    var best_ceil = 1.0e30;
    var found = 0.0;
    for (var i = 0u; i < count; i++) {
        let z = weather.zones[i];
        if (z.wind_kind.w < 0.5) {
            continue;
        }
        let kind = z.wind_kind.z;
        // Only Drip (0) and Snow (1) trace FallMap from ceiling_z_m.
        if (kind > 1.5) {
            continue;
        }
        let ceil_z = min(z.min_ceil.w, z.max_inten.z);
        let p_xy = u_xy_m - slant * ceil_z;
        if (p_xy.x >= z.min_ceil.x && p_xy.x <= z.max_inten.x
            && p_xy.y >= z.min_ceil.y && p_xy.y <= z.max_inten.y) {
            if (ceil_z < best_ceil) {
                best_ceil = ceil_z;
                found = 1.0;
            }
        }
    }
    return vec2<f32>(best_ceil, found);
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
// (`70`-deg test cliffs have `n_g.z ~ 0.316`) bare. Includes subterranean `Snow` `WeatherZone`s.
fn weather_snow_weight(p_vox: vec3<f32>, n_slope: vec3<f32>, snow_open: f32) -> f32 {
    let p_m = p_vox * weather_voxel_size_m();
    var sc = clamp(weather.moisture.w, 0.0, 1.0);
    if (weather_zones_active()) {
        let z = weather_zone_at(p_m);
        if (z.w > 0.5 && abs(z.x - 1.0) < 0.25) {
            sc = max(sc, clamp(z.y, 0.0, 1.0));
        }
    }
    if (sc <= 0.0 || snow_open <= 0.0) {
        return 0.0;
    }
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
// and active wetness (`wetness > 0.55`, lingering `puddles`, or `Drip` `WeatherZone`),
// suppressed under snow.
fn weather_puddle_mask(
    m: u32,
    p_vox: vec3<f32>,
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
    var w_puddle = max(weather.moisture.z, smoothstep(0.55, 0.90, weather.moisture.x));
    if (weather_zones_active()) {
        let z = weather_zone_at(p_vox * weather_voxel_size_m());
        if (z.w > 0.5 && z.x < 0.5) {
            w_puddle = max(w_puddle, smoothstep(0.20, 0.70, z.y));
        }
    }
    if (w_puddle <= 0.0) {
        return 0.0;
    }
    let depth_w = smoothstep(0.03, 0.08, basin_depth_m);
    let flat_w = smoothstep(0.90, 0.96, n.z);
    let no_snow = 1.0 - smoothstep(0.20, 0.65, snow_w);
    return clamp(w_puddle * depth_w * flat_w * sky_open * no_snow, 0.0, 1.0);
}

// Evaluates one rotated, generation-hashed rain-ripple layer on standing puddles using a single
// flat 9-tap loop (1 loop node in Metal's inlined call graph).
fn weather_puddle_layer(
    p_rot: vec2<f32>,
    time_s: f32,
    rain: f32,
    duty: f32,
    rate_lo: f32,
    rate_hi: f32,
    ring_max: f32,
    wave_k: f32,
    band_k: f32,
    seed_off: vec2<i32>,
) -> vec2<f32> {
    let cell = vec2<i32>(floor(p_rot));
    let local = fract(p_rot);
    var grad = vec2<f32>(0.0);
    let gate = clamp(rain * 1.15, 0.0, 1.0) * duty;
    for (var k = 0; k < 9; k++) {
        let dx = (k % 3) - 1;
        let dy = (k / 3) - 1;
        let c = cell + vec2<i32>(dx, dy);
        let h_phase = weather_hash2(c + seed_off);
        let h_rate = weather_hash2(c + seed_off + vec2<i32>(73, 13));
        let rate = mix(rate_lo, rate_hi, h_rate);
        let cyc = time_s * rate + h_phase;
        let gen = i32(floor(cyc));
        let phase = fract(cyc);
        let gc = c + seed_off + vec2<i32>(gen * 37, gen * 91);
        let h_on = weather_hash2(gc + vec2<i32>(11, 29));
        if (h_on > gate) {
            continue;
        }
        let h0 = weather_hash2(gc + vec2<i32>(5, 17));
        let h1 = weather_hash2(gc + vec2<i32>(19, 47));
        let h_amp = weather_hash2(gc + vec2<i32>(61, 83));
        let center = vec2<f32>(f32(dx) + 0.14 + 0.72 * h0, f32(dy) + 0.14 + 0.72 * h1);
        let dv = local - center;
        let r = length(dv);
        let ring_r = phase * ring_max * (0.75 + 0.25 * h_amp);
        let dr = r - ring_r;
        let env = exp(-dr * dr * band_k)
            * (1.0 - phase) * (1.0 - phase)
            * smoothstep(0.0, 0.08, phase)
            * (0.55 + 0.45 * h_amp);
        let wave = sin(dr * wave_k) * env;
        if (r > 1e-4) {
            grad += (dv / r) * wave;
        }
    }
    return grad;
}

// Analytic multi-scale rain-ripple normal perturbation on standing puddles when `rain > 0`:
// combines fine `~20 cm` lively raindrop dimples with sparse `~45 cm` occasional heavy-drop
// rings on two incommensurate rotated grids so puddles never show tiled bullseye patterns.
fn weather_puddle_normal(p_xy_m: vec2<f32>, time_s: f32, rain: f32) -> vec3<f32> {
    if (rain <= 0.001) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    // Layer 1: fine ~20 cm lively raindrop dimples (4.9 m^-1, rotated +22.5 deg).
    let r1 = vec2<f32>(
        0.92388 * p_xy_m.x - 0.38268 * p_xy_m.y,
        0.38268 * p_xy_m.x + 0.92388 * p_xy_m.y,
    ) * 4.9;
    let g1_rot = weather_puddle_layer(
        r1, time_s, rain, 0.46, 1.8, 2.9, 0.50, 26.0, 38.0, vec2<i32>(0, 0),
    );
    let g1 = vec2<f32>(
        0.92388 * g1_rot.x + 0.38268 * g1_rot.y,
        -0.38268 * g1_rot.x + 0.92388 * g1_rot.y,
    );

    // Layer 2: sparse ~45 cm occasional heavy-drop rings (2.2 m^-1, rotated -55 deg, ~30 % duty).
    let r2 = vec2<f32>(
        0.57358 * p_xy_m.x + 0.81915 * p_xy_m.y,
        -0.81915 * p_xy_m.x + 0.57358 * p_xy_m.y,
    ) * 2.2;
    let g2_rot = weather_puddle_layer(
        r2, time_s, rain, 0.30, 0.95, 1.55, 0.54, 22.0, 32.0, vec2<i32>(131, 257),
    );
    let g2 = vec2<f32>(
        0.57358 * g2_rot.x - 0.81915 * g2_rot.y,
        0.81915 * g2_rot.x + 0.57358 * g2_rot.y,
    );

    let grad = g1 * 0.62 + g2 * 0.78;
    let amp = 0.062 * clamp(rain, 0.0, 1.0);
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
    var w_base = select(weather.moisture.x, weather.moisture.y, weather_is_foliage(m));
    if (weather_zones_active()) {
        let z = weather_zone_at(p_vox * weather_voxel_size_m());
        if (z.w > 0.5 && z.x < 0.5) {
            w_base = max(w_base, clamp(z.y, 0.0, 1.0));
        }
    }
    let w = w_base * sky_open;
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

// Z-up storm-front cell evaluation mirroring `StormFront::sample` (`ADR-0134`, `Plan 0182`).
// Returns `vec2(local_phase, cross_coord)` at horizontal world-metre position `xy_m`.
fn weather_storm_cell(xy_m: vec2<f32>) -> vec2<f32> {
    let rel = (xy_m - weather.storm_axis.zw) * weather.storm_timing.w;
    let axis = weather.storm_axis.xy;
    let cross_axis = vec2<f32>(-axis.y, axis.x);
    let side = dot(rel, cross_axis);
    let along = dot(rel, axis);
    let twist = weather.storm_timing.z;
    let local_phase = weather.storm_timing.x - along
        + 0.61 * sin(side * 0.68 + twist)
        + 0.24 * sin(side * 2.08 - twist);
    return vec2<f32>(local_phase, side);
}

// Local undulating storm-front precipitation core in `[0, 1]` at horizontal `xy_m`.
fn weather_storm_rain(xy_m: vec2<f32>) -> f32 {
    let age = weather_storm_cell(xy_m).x;
    return clamp(smoothstep(9.0, 11.8, age) - smoothstep(18.1, 22.4, age), 0.0, 1.0);
}

// Pre-rain outflow gust and squall horizontal bend fraction at `xy_m` (`ADR-0129` hook).
fn weather_storm_bend(xy_m: vec2<f32>) -> vec2<f32> {
    if (!weather_storm_front_active() || weather.storm_timing.y <= 0.0) {
        return vec2<f32>(0.0);
    }
    let cell = weather_storm_cell(xy_m);
    let t = cell.x;
    let side = cell.y;
    let twist = weather.storm_timing.z;
    let pre_gust = smoothstep(3.1, 5.0, t) - smoothstep(5.6, 7.45, t);
    let blast = smoothstep(8.35, 10.7, t) - smoothstep(19.5, 23.0, t);
    let curl = sin(t * 2.38 + side * 1.41 + twist) + 0.46 * sin(t * 4.8 - side * 3.1);
    let shove = (0.125 * pre_gust + blast * (0.122 + 0.045 * curl)) * weather.storm_timing.y;
    let axis = weather.storm_axis.xy;
    let cross_axis = vec2<f32>(-axis.y, axis.x);
    return shove * (axis + cross_axis * (0.37 * sin(t * 1.51 - side * 2.2 + twist)));
}

// 6-tap Beer-Lambert distant rain curtain beneath storm cells (`64..3350 m`, wind-slanted in
// Z-up; `ADR-0134`, `Plan 0182` Phase 1). Returns `vec4(inscatter_l, transmittance)` in
// un-exposed linear sky radiance units (`(0, 0, 0, 1)` when inactive or occluded `< 64 m`).
fn weather_rain_curtain(
    cam_m: vec3<f32>,
    cam_alt_m: f32,
    d: vec3<f32>,
    t_scene_m: f32,
    base_m: f32,
    key_dir: vec3<f32>,
    key_l: vec3<f32>,
    hz_l: vec3<f32>,
) -> vec4<f32> {
    let curtain_w = weather.curtain_bow.x;
    if (!weather_storm_front_active() || curtain_w <= 0.001 || cam_alt_m >= base_m) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let t_cloud = select(3350.0, (base_m - cam_alt_m) / max(d.z, 1e-4), d.z > 0.001);
    let t_ground = select(3350.0, max(cam_alt_m, 10.0) / max(-d.z, 1e-4), d.z < -0.001);
    let reach = min(3350.0, min(t_scene_m, min(t_cloud, t_ground)));
    if (reach <= 64.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let stride = (reach - 64.0) / 6.0;
    let sweep_xy = weather.wind_wash.xy * 25.0;
    let inv_base = 1.0 / max(base_m, 100.0);
    var thickness = 0.0;
    var edge_acc = 0.0;
    var far_acc = 0.0;
    for (var j = 0u; j < 6u; j++) {
        let dist = 64.0 + (f32(j) + 0.5) * stride;
        let alt = cam_alt_m + d.z * dist;
        let fallen = clamp((base_m - alt) * inv_base, 0.0, 1.0);
        let foot_xy = cam_m.xy + d.xy * dist - sweep_xy * (1.0 - fallen);
        let water = weather_storm_rain(foot_xy);
        if (water > 0.001) {
            let fade = smoothstep(64.0, 220.0, dist) * (1.0 - smoothstep(2400.0, 3350.0, dist));
            let wisp_p = foot_xy * 0.0045 + vec2<f32>(0.0, fallen * 0.35);
            let wisp = 0.45 + 0.55 * weather_value_noise_2d(wisp_p);
            let evap = smoothstep(0.05, 0.40, water + 0.30 - 0.35 * fallen);
            let slice = water * evap * wisp * fade;
            thickness += slice;
            edge_acc += slice * (1.0 - water);
            far_acc += slice * smoothstep(250.0, 1700.0, dist);
        }
    }
    if (thickness <= 1e-5) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let tau = curtain_w * thickness * stride * 0.00125;
    let tr = exp(-tau);
    let edge_frac = edge_acc / thickness;
    let far_frac = far_acc / thickness;
    var mist_l = hz_l * (vec3<f32>(0.24, 0.28, 0.35) + 0.18 * far_frac + 0.16 * edge_frac);
    let mu = max(dot(d, key_dir), 0.0);
    let daylight = smoothstep(0.0, 0.35, key_dir.z);
    let silver = pow(mu, 14.0) * daylight * (1.0 - 0.65 * smoothstep(0.05, 0.35, d.z));
    mist_l += key_l * (0.045 * silver * (0.65 + 0.35 * edge_frac)) * vec3<f32>(0.27, 0.24, 0.18);
    return vec4<f32>(mist_l * (1.0 - tr), tr);
}

// Antisolar primary rainbow (`~40.2..42.2 deg` RGB dispersion + Alexander's inner band;
// `ADR-0134`, `Plan 0182` Phase 1). Returns additive un-exposed linear radiance (`0` unless
// `sun_cos < -0.69`, sun is above horizon, and geometry sits behind foreground rock).
fn weather_rainbow(
    cam_m: vec3<f32>,
    d: vec3<f32>,
    t_scene_m: f32,
    solid_hit: bool,
    key_dir: vec3<f32>,
    key_l: vec3<f32>,
) -> vec3<f32> {
    let bow = weather.curtain_bow.y;
    if (!weather_active() || bow <= 0.001 || key_dir.z <= 0.01) {
        return vec3<f32>(0.0);
    }
    let sun_cos = dot(d, key_dir);
    if (sun_cos >= -0.69) {
        return vec3<f32>(0.0);
    }
    // Strictly behind foreground rock: opaque hits closer than 250 m take 0 rainbow.
    let depth_gate = select(1.0, smoothstep(250.0, 900.0, t_scene_m), solid_hit);
    if (depth_gate <= 0.0) {
        return vec3<f32>(0.0);
    }
    let elev_gate = smoothstep(-0.02, 0.06, d.z);
    if (elev_gate <= 0.0) {
        return vec3<f32>(0.0);
    }
    let theta = acos(clamp(-sun_cos, 0.0, 1.0));
    let channel = (vec3<f32>(0.736, 0.719, 0.701) - vec3<f32>(theta)) * 69.0;
    let spectrum = exp(-(channel * channel));
    let inner = 1.0 - smoothstep(0.684, 0.734, theta);
    let drop_xy = cam_m.xy + d.xy * 900.0;
    let col_noise = 0.65 + 0.35 * weather_value_noise_2d(drop_xy * 0.0015);
    let sun_gate = smoothstep(0.01, 0.12, key_dir.z);
    let visible = bow * depth_gate * elev_gate * sun_gate * col_noise;
    return key_l * (0.065 * visible)
        * (spectrum * vec3<f32>(0.42, 0.32, 0.36) + vec3<f32>(0.045, 0.045, 0.050) * inner);
}
