// Shared volumetric cloud uniform, flag helpers, planetary shell intersection and analytic
// upper cirrus evaluation (`ADR-0030`, `Plan 0187`).
//
// Standalone module: declares only `@group(1) @binding(0) var<uniform> clouds: CloudUniform;`
// and pure helpers so both cloud producer passes (`cloud_noise`, `cloud_march`,
// `cloud_reconstruct`, `cloud_sky`, `cloud_bsm`) and consumer passes (`composite`, `liquid`,
// `sky_irradiance`, `sky_light`, `sky_aerial`, `froxel`, `fsr2/input`) can compose it without
// binding unused textures into consumer layouts.

struct CloudUniform {
    // [flags, quality (0..3), style (0=Smooth, 1=Voxel), seed]
    info: vec4<u32>,
    // [coverage, density, base_m, thickness_m]
    shell: vec4<f32>,
    // [anvil_top_m, cirrus_coverage, cirrus_optical_depth, time_s]
    upper: vec4<f32>,
    // [wind_x_m_s, wind_y_m_s, detail_weight, march_steps]
    wind: vec4<f32>,
    // [quarter_w, quarter_h, frame_idx, history_valid (bit 0)]
    grid: vec4<u32>,
    // Current BSM frame: [origin_x_m, origin_y_m, extent_m, bsm_res]
    bsm_origin: vec4<f32>,
    // Current BSM right basis: [right.xyz, altitude_ref_m]
    bsm_right: vec4<f32>,
    // Current BSM up basis: [up.xyz, key_z]
    bsm_up: vec4<f32>,
    // Current BSM light dir: [dir.xyz, top_m]
    bsm_dir: vec4<f32>,
    // Previous BSM frame: [origin_x_m, origin_y_m, extent_m, prev_valid]
    bsm_prev_origin: vec4<f32>,
    // Previous BSM right basis: [right.xyz, altitude_ref_m]
    bsm_prev_right: vec4<f32>,
    // Previous BSM up basis: [up.xyz, 0.0]
    bsm_prev_up: vec4<f32>,
};

@group(1) @binding(0) var<uniform> clouds: CloudUniform;

const CLOUD_PI: f32 = 3.14159265358979;
const CIRRUS_ALT_M: f32 = 10000.0;

fn clouds_active() -> bool {
    return (clouds.info.x & CLOUD_FLAG_ACTIVE) != 0u;
}

fn clouds_cumulus_active() -> bool {
    return (clouds.info.x & CLOUD_FLAG_CUMULUS) != 0u;
}

fn clouds_cirrus_active() -> bool {
    return (clouds.info.x & CLOUD_FLAG_CIRRUS) != 0u;
}

fn clouds_bsm_active() -> bool {
    return (clouds.info.x & CLOUD_FLAG_BSM) != 0u;
}

fn clouds_sky_lut_active() -> bool {
    return (clouds.info.x & CLOUD_FLAG_SKY_LUT) != 0u;
}

// Fast integer hash (PCG finalizer), bit-identical across backends.
fn cloud_pcg(v_in: u32) -> u32 {
    let state = v_in * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn cloud_hash2_f(p: vec2<i32>, seed: u32) -> f32 {
    let h = cloud_pcg(bitcast<u32>(p.x) ^ cloud_pcg(bitcast<u32>(p.y) ^ cloud_pcg(seed)));
    return f32(h & 0x00FFFFFFu) * (1.0 / 16777216.0);
}

fn cloud_value2d(p: vec2<f32>, seed: u32) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = cloud_hash2_f(i, seed);
    let b = cloud_hash2_f(i + vec2<i32>(1, 0), seed);
    let c = cloud_hash2_f(i + vec2<i32>(0, 1), seed);
    let d = cloud_hash2_f(i + vec2<i32>(1, 1), seed);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Henyey-Greenstein phase function normalized to 1 / (4 pi).
fn cloud_hg(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 1e-4);
    return (1.0 - g2) / (4.0 * CLOUD_PI * denom * sqrt(denom));
}

// Distance in km along a ray from planetary radius `r_km` at zenith cosine `mu` to a sphere of
// radius `target_km` (positive near or far root). Returns -1.0 when the ray misses.
fn cloud_sphere_hit_km(r_km: f32, mu: f32, target_km: f32, take_far: bool) -> f32 {
    let disc = r_km * r_km * (mu * mu - 1.0) + target_km * target_km;
    if (disc < 0.0) {
        return -1.0;
    }
    let s = sqrt(disc);
    if (take_far) {
        return -r_km * mu + s;
    }
    return -r_km * mu - s;
}

// Ray entry and exit distances `(t_enter_m, t_exit_m)` in metres through the planetary shell
// `[alt_lo_m, alt_hi_m]` for a camera at `cam_alt_m` metres looking along zenith cosine `dz`.
// Returns `vec2(-1.0)` when the ray does not cross the shell.
fn cloud_shell_bounds_m(
    cam_alt_m: f32,
    dz: f32,
    alt_lo_m: f32,
    alt_hi_m: f32,
    bottom_radius_km: f32,
) -> vec2<f32> {
    let r = bottom_radius_km + max(cam_alt_m, 0.0) * 0.001;
    let r_lo = bottom_radius_km + alt_lo_m * 0.001;
    let r_hi = bottom_radius_km + alt_hi_m * 0.001;
    if (cam_alt_m < alt_lo_m) {
        if (dz <= -0.02) {
            return vec2<f32>(-1.0);
        }
        let t0 = cloud_sphere_hit_km(r, dz, r_lo, true);
        let t1 = cloud_sphere_hit_km(r, dz, r_hi, true);
        if (t0 < 0.0 || t1 <= t0) {
            return vec2<f32>(-1.0);
        }
        return vec2<f32>(t0 * 1000.0, t1 * 1000.0);
    }
    if (cam_alt_m > alt_hi_m) {
        let t_in = cloud_sphere_hit_km(r, dz, r_hi, false);
        let t_out = cloud_sphere_hit_km(r, dz, r_hi, true);
        if (t_in < 0.0 || t_out <= t_in) {
            return vec2<f32>(-1.0);
        }
        let t_bot = cloud_sphere_hit_km(r, dz, r_lo, false);
        let t1 = select(t_out, min(t_out, t_bot), t_bot > t_in);
        return vec2<f32>(t_in * 1000.0, t1 * 1000.0);
    }
    // Camera is inside the shell `[alt_lo_m, alt_hi_m]`.
    let t_hi = cloud_sphere_hit_km(r, dz, r_hi, true);
    let t_lo = cloud_sphere_hit_km(r, dz, r_lo, false);
    let t1 = select(t_hi, min(t_hi, t_lo), t_lo > 0.0);
    if (t1 <= 0.0) {
        return vec2<f32>(-1.0);
    }
    return vec2<f32>(0.0, t1 * 1000.0);
}

// Analytic upper-troposphere cirrus sheet (`9-11 km`, centred at `CIRRUS_ALT_M`): wispy
// domain-warped mares'-tails streaks advected by upper-level wind. Returns
// `vec4(inscatter_rgb, transmittance)` in un-exposed linear sky radiance units.
fn cloud_cirrus_eval(
    cam_xy_m: vec2<f32>,
    cam_alt_m: f32,
    d: vec3<f32>,
    key_dir: vec3<f32>,
    key_l: vec3<f32>,
    amb_l: vec3<f32>,
    bottom_radius_km: f32,
) -> vec4<f32> {
    let cov = clouds.upper.y;
    let opt_d = clouds.upper.z;
    if (cov <= 0.0 || opt_d <= 0.0 || d.z <= 0.005) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let r = bottom_radius_km + max(cam_alt_m, 0.0) * 0.001;
    let r_cir = bottom_radius_km + CIRRUS_ALT_M * 0.001;
    let t_km = cloud_sphere_hit_km(r, d.z, r_cir, true);
    if (t_km <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let wind_xy = clouds.wind.xy;
    let wind_len = length(wind_xy);
    let shear_dir = select(vec2<f32>(0.92, 0.39), wind_xy / max(wind_len, 1e-4), wind_len > 1e-3);
    let shear_perp = vec2<f32>(-shear_dir.y, shear_dir.x);
    let p_m = cam_xy_m + d.xy * (t_km * 1000.0) - wind_xy * (clouds.upper.w * 1.4);
    let seed = clouds.info.w ^ 0x51A7u;

    // Large-scale patch envelope so cirrus forms distinct wispy bands across the sky.
    let macro_uv = p_m * 0.000085;
    let patch_n = 0.62 * cloud_value2d(macro_uv, seed)
        + 0.38 * cloud_value2d(macro_uv * 2.1 + vec2<f32>(13.7, -7.3), seed ^ 19u);

    // Anisotropic sheared coordinates for mares'-tails streaks + curved domain warp.
    let aligned = vec2<f32>(dot(p_m, shear_dir), dot(p_m, shear_perp));
    let warp_uv = aligned * vec2<f32>(0.00011, 0.00028);
    let w1 = cloud_value2d(warp_uv, seed ^ 37u) - 0.5;
    let w2 = cloud_value2d(warp_uv * 2.3 + vec2<f32>(5.1, 11.9), seed ^ 71u) - 0.5;
    let streak_uv = aligned * vec2<f32>(0.00009, 0.00046) + vec2<f32>(w1 * 1.4, w2 * 2.2);

    let f1 = cloud_value2d(streak_uv, seed ^ 103u);
    let f2 = cloud_value2d(streak_uv * 2.15 + vec2<f32>(3.4, -8.2), seed ^ 149u);
    let f3 = cloud_value2d(streak_uv * 4.6 + vec2<f32>(-9.1, 4.7), seed ^ 197u);
    let wisps = 0.52 * f1 + 0.32 * f2 + 0.16 * f3;

    // Combine macro patch with wispy filaments; threshold smoothly with coverage.
    let field = clamp(patch_n * 0.48 + wisps * 0.68, 0.0, 1.0);
    let lo = clamp(1.0 - cov * 0.92, 0.02, 0.96);
    let hi = clamp(lo + 0.36, lo + 0.08, 1.0);
    let horizon_fade = smoothstep(0.005, 0.10, d.z);
    let density = smoothstep(lo, hi, field) * horizon_fade;
    if (density <= 1e-4) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let inv_airmass = 1.0 / max(d.z, 0.16);
    let tau = min(density * opt_d * inv_airmass, 3.5);
    let tr = exp(-tau);

    // Ice-crystal phase: gentle forward peak clamped to avoid 180-deg sunset blow-out, plus
    // bright isotropic scatter floor so front-lit and zenith cirrus streaks stay luminous.
    let cos_sun = dot(d, key_dir);
    let hg_fwd = min(cloud_hg(cos_sun, 0.62), 0.72);
    let phase = mix(1.0 / (4.0 * CLOUD_PI), hg_fwd, 0.58) + 0.11;
    // Slight atmospheric attenuation of high-altitude cirrus toward the distant horizon.
    let dist_fade = exp(-t_km * 0.0045);
    let scatter = (key_l * phase * 3.2 + amb_l * 0.32) * (1.0 - tr) * dist_fade;
    return vec4<f32>(max(scatter, vec3<f32>(0.0)), tr);
}
