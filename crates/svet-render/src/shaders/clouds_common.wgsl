// Shared volumetric cloud uniform, flag helpers, planetary shell intersection, procedural
// weather/density/multi-scatter evaluation, `cloud_sky` hemisphere LUT lookup and analytic
// upper cirrus (`ADR-0030`, `Plan 0187`).
//
// Standalone module: declares only `@group(1) @binding(0) var<uniform> clouds: CloudUniform;`
// and pure helpers so both cloud producer passes (`cloud_noise`, `cloud_march`,
// `cloud_reconstruct`, `cloud_sky`, `cloud_bsm`) and consumer passes (`composite`, `liquid`,
// `sky_irradiance`, `sky_light`, `sky_aerial`, `froxel`, `fsr2/input`) can compose it without
// binding unused textures into consumer layouts.

struct CloudUniform {
    // [flags, quality (0..3), reserved (0), seed]
    info: vec4<u32>,
    // [coverage, density, base_m, thickness_m]
    shell: vec4<f32>,
    // [anvil_top_m, cirrus_coverage, cirrus_optical_depth, time_s]
    upper: vec4<f32>,
    // [wind_x_m_s, wind_y_m_s, detail_weight, march_steps]
    wind: vec4<f32>,
    // [quarter_w, quarter_h, frame_idx, history_valid (bit 0) | near_shell (bit 1)]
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

fn clouds_every_pixel() -> bool {
    return (clouds.info.x & CLOUD_FLAG_EVERY_PIXEL) != 0u;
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

// Dual-lobe HG phase with low-angle 180-deg sunset forward clamp and front-lit 0-deg
// multi-scatter backscatter compensation (ADR-0030, volumetric-cloud-multiple-scattering.md).
fn cloud_phase(cos_theta: f32, g_scale: f32) -> f32 {
    let g_fwd = 0.74 * g_scale;
    let g_back = -0.32 * g_scale;
    let p_fwd = min(cloud_hg(cos_theta, g_fwd), 0.72);
    let p_back = cloud_hg(cos_theta, g_back);
    let dual = mix(p_back, p_fwd, 0.62);
    // Sun behind camera (cos_theta -> -1): gentle backscatter floor compensates 3-octave
    // under-prediction without overpowering side-lit/backlit contrast.
    let front_w = smoothstep(0.15, -0.95, cos_theta);
    let iso_floor = 0.024 * (1.0 - 0.5 * g_scale);
    return dual + iso_floor + 0.048 * front_w;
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

// Effective cumulus top altitude in metres: stays at `base_m + thickness_m` in fair weather
// (`coverage <= 0.55`) to skip empty upper altitude, rising smoothly to `anvil_top_m` under
// heavy/stormy coverage (`0.55..0.95`).
fn cloud_effective_top_m() -> f32 {
    let fair_top = clouds.shell.z + clouds.shell.w;
    let anvil_w = smoothstep(0.55, 0.90, clouds.shell.x);
    return mix(fair_top, clouds.upper.x, anvil_w);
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
        let horizon_dip = -sqrt(max(2.0 * max(cam_alt_m, 0.0) * 0.001 / bottom_radius_km, 0.0));
        if (dz <= horizon_dip + 0.002) {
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

// Single-tap repeating nearest `textureLoad` on a power-of-two 3D texture at integer mip
// level `mip` (used by sun optical-depth integrals and the coarse `cloud_sky` hemisphere LUT).
fn cloud_sample_3d_nearest(tex: texture_3d<f32>, uvw: vec3<f32>, mip: i32) -> vec4<f32> {
    let dims = vec3<i32>(textureDimensions(tex, mip));
    let mask = vec3<u32>(dims - vec3<i32>(1));
    let b = vec3<u32>(vec3<i32>(floor(uvw * vec3<f32>(dims)))) & mask;
    return textureLoad(tex, vec3<i32>(i32(b.x), i32(b.y), i32(b.z)), mip);
}

// Repeating trilinear `textureLoad` on a power-of-two 3D texture at integer mip level `mip`.
fn cloud_sample_3d(tex: texture_3d<f32>, uvw: vec3<f32>, mip: i32) -> vec4<f32> {
    let dims = vec3<i32>(textureDimensions(tex, mip));
    let mask = vec3<u32>(dims - vec3<i32>(1));
    let p = uvw * vec3<f32>(dims) - 0.5;
    let i0 = vec3<i32>(floor(p));
    let f = p - floor(p);
    let b0 = vec3<u32>(i0) & mask;
    let b1 = (b0 + vec3<u32>(1u)) & mask;
    let c000 = textureLoad(tex, vec3<i32>(i32(b0.x), i32(b0.y), i32(b0.z)), mip);
    let c100 = textureLoad(tex, vec3<i32>(i32(b1.x), i32(b0.y), i32(b0.z)), mip);
    let c010 = textureLoad(tex, vec3<i32>(i32(b0.x), i32(b1.y), i32(b0.z)), mip);
    let c110 = textureLoad(tex, vec3<i32>(i32(b1.x), i32(b1.y), i32(b0.z)), mip);
    let c001 = textureLoad(tex, vec3<i32>(i32(b0.x), i32(b0.y), i32(b1.z)), mip);
    let c101 = textureLoad(tex, vec3<i32>(i32(b1.x), i32(b0.y), i32(b1.z)), mip);
    let c011 = textureLoad(tex, vec3<i32>(i32(b0.x), i32(b1.y), i32(b1.z)), mip);
    let c111 = textureLoad(tex, vec3<i32>(i32(b1.x), i32(b1.y), i32(b1.z)), mip);
    let x00 = mix(c000, c100, f.x);
    let x10 = mix(c010, c110, f.x);
    let x01 = mix(c001, c101, f.x);
    let x11 = mix(c011, c111, f.x);
    return mix(mix(x00, x10, f.y), mix(x01, x11, f.y), f.z);
}

// Repeating trilinear `textureLoad` on a power-of-two 3D texture at continuous mip level
// `mip_f` in `[0, 4]`, blending integer mips only when `fract(mip_f) > 0.01`.
fn cloud_sample_3d_lod(tex: texture_3d<f32>, uvw: vec3<f32>, mip_f: f32) -> vec4<f32> {
    let m = clamp(mip_f, 0.0, 4.0);
    let m0 = i32(floor(m));
    let f = m - f32(m0);
    let c0 = cloud_sample_3d(tex, uvw, m0);
    if (f <= 0.01 || m0 >= 4) {
        return c0;
    }
    let c1 = cloud_sample_3d(tex, uvw, m0 + 1);
    return mix(c0, c1, f);
}

// Returns `vec2(t_min_m, t_max_m)` across the 2x2 full-res pixels covered by quarter-res
// texel `qpx`, taking `min(primary_t, skirt_t)` per pixel so 4..20 km far-skirt peaks occlude
// clouds behind them while foreground clouds composite over lower slopes (`ADR-0142`).
// Sky misses (`hit_pos.w >= 1e20` and `skirt.a <= 0`) map to `1e9` metres.
fn cloud_quarter_hit_range_m(
    hit_pos: texture_2d<f32>,
    skirt_in: texture_2d<f32>,
    qpx: vec2<i32>,
    vox_m: f32,
) -> vec2<f32> {
    let full_dims = vec2<i32>(textureDimensions(hit_pos));
    let max_p = full_dims - vec2<i32>(1);
    let skirt_dims = vec2<i32>(textureDimensions(skirt_in));
    let skirt_on = skirt_dims.x > 1;
    let max_s = max(skirt_dims - vec2<i32>(1), vec2<i32>(0));
    let p0 = clamp(qpx * 2, vec2<i32>(0), max_p);
    let p1 = min(p0 + vec2<i32>(1, 0), max_p);
    let p2 = min(p0 + vec2<i32>(0, 1), max_p);
    let p3 = min(p0 + vec2<i32>(1, 1), max_p);
    let s = max(vox_m, 1e-4);
    let w0 = textureLoad(hit_pos, p0, 0).w;
    let w1 = textureLoad(hit_pos, p1, 0).w;
    let w2 = textureLoad(hit_pos, p2, 0).w;
    let w3 = textureLoad(hit_pos, p3, 0).w;
    var t0 = select(w0 * s, 1.0e9, w0 >= 1.0e20);
    var t1 = select(w1 * s, 1.0e9, w1 >= 1.0e20);
    var t2 = select(w2 * s, 1.0e9, w2 >= 1.0e20);
    var t3 = select(w3 * s, 1.0e9, w3 >= 1.0e20);
    if (skirt_on) {
        let sk0 = textureLoad(skirt_in, min(p0, max_s), 0).a;
        let sk1 = textureLoad(skirt_in, min(p1, max_s), 0).a;
        let sk2 = textureLoad(skirt_in, min(p2, max_s), 0).a;
        let sk3 = textureLoad(skirt_in, min(p3, max_s), 0).a;
        t0 = min(t0, select(1.0e9, sk0 * 1000.0, sk0 > 0.0));
        t1 = min(t1, select(1.0e9, sk1 * 1000.0, sk1 > 0.0));
        t2 = min(t2, select(1.0e9, sk2 * 1000.0, sk2 > 0.0));
        t3 = min(t3, select(1.0e9, sk3 * 1000.0, sk3 > 0.0));
    }
    return vec2<f32>(min(min(t0, t1), min(t2, t3)), max(max(t0, t1), max(t2, t3)));
}

// Whether a quarter-res 2x2 depth span `(t_min_m, t_max_m)` crosses a terrain/sky or large
// foreground/background depth discontinuity (forces `1x1` march + sharp reconstruct).
fn cloud_depth_is_edge(range_m: vec2<f32>) -> bool {
    let hi_sky = range_m.y >= 5.0e8;
    let lo_sky = range_m.x >= 5.0e8;
    if (hi_sky != lo_sky) {
        return true;
    }
    if (hi_sky) {
        return false;
    }
    return (range_m.y - range_m.x) > max(range_m.x * 0.25, 25.0);
}

// Clamped bilinear `textureLoad` on a 2D texture at normalized `uv` in `[0, 1]^2`.
fn cloud_sample_2d_clamped(tex: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let dims = vec2<i32>(textureDimensions(tex));
    let p = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(dims) - 0.5;
    let i0 = vec2<i32>(floor(p));
    let f = p - floor(p);
    let q00 = clamp(i0, vec2<i32>(0), dims - vec2<i32>(1));
    let q10 = clamp(i0 + vec2<i32>(1, 0), vec2<i32>(0), dims - vec2<i32>(1));
    let q01 = clamp(i0 + vec2<i32>(0, 1), vec2<i32>(0), dims - vec2<i32>(1));
    let q11 = clamp(i0 + vec2<i32>(1, 1), vec2<i32>(0), dims - vec2<i32>(1));
    let a = mix(textureLoad(tex, q00, 0), textureLoad(tex, q10, 0), f.x);
    let b = mix(textureLoad(tex, q01, 0), textureLoad(tex, q11, 0), f.x);
    return mix(a, b, f.y);
}

// Upper-hemisphere `cloud_sky` LUT parameterization (`192 x 64`): azimuth wraps X, `sqrt(dz)`
// concentrates resolution near the horizon where cloud banks and lake reflections sit.
fn cloud_sky_uv(d: vec3<f32>) -> vec2<f32> {
    var az = atan2(d.y, d.x);
    if (az < 0.0) {
        az += 2.0 * CLOUD_PI;
    }
    let u = az / (2.0 * CLOUD_PI);
    let v = sqrt(clamp(d.z, 0.0, 1.0));
    return vec2<f32>(u, v);
}

fn cloud_sky_dir(uv: vec2<f32>) -> vec3<f32> {
    let az = uv.x * (2.0 * CLOUD_PI);
    let dz = uv.y * uv.y;
    let horiz = sqrt(max(1.0 - dz * dz, 0.0));
    return vec3<f32>(cos(az) * horiz, sin(az) * horiz, dz);
}

// Bilinear tap of the `192 x 64` `cloud_sky` hemisphere LUT (wrapping X, clamped Y).
fn cloud_sky_sample(csky: texture_2d<f32>, d: vec3<f32>) -> vec4<f32> {
    if (d.z <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let uv = cloud_sky_uv(d);
    let dims = vec2<i32>(textureDimensions(csky));
    let p = uv * vec2<f32>(dims) - 0.5;
    let i0 = vec2<i32>(floor(p));
    let f = p - floor(p);
    let x0 = ((i0.x % dims.x) + dims.x) % dims.x;
    let x1 = (x0 + 1) % dims.x;
    let y0 = clamp(i0.y, 0, dims.y - 1);
    let y1 = clamp(i0.y + 1, 0, dims.y - 1);
    let a = mix(textureLoad(csky, vec2<i32>(x0, y0), 0), textureLoad(csky, vec2<i32>(x1, y0), 0), f.x);
    let b = mix(textureLoad(csky, vec2<i32>(x0, y1), 0), textureLoad(csky, vec2<i32>(x1, y1), 0), f.x);
    return mix(a, b, f.y);
}

// Procedural weather map at world-metre horizontal position `xy_m`:
// returns `vec2(local_coverage, archetype_type)` in `[0, 1]^2`.
fn cloud_weather(xy_m: vec2<f32>) -> vec2<f32> {
    let seed = clouds.info.w ^ 0x3C6Eu;
    let adv = xy_m - clouds.wind.xy * clouds.upper.w;
    let p0 = adv * 0.00014;
    let n_macro = 0.62 * cloud_value2d(p0, seed)
        + 0.38 * cloud_value2d(p0 * 2.17 + vec2<f32>(11.3, -5.7), seed ^ 29u);
    let n_cell = cloud_value2d(p0 * 4.35 + vec2<f32>(-4.2, 9.8), seed ^ 61u);
    let weather_n = clamp(0.72 * n_macro + 0.28 * n_cell, 0.0, 1.0);
    // Stretch bilinear value-noise range `[0.22..0.78]` cleanly to `[0..1]`.
    let w = clamp((weather_n - 0.22) / 0.56, 0.0, 1.0);

    // Map global coverage slider smoothly into local cloud mask (`0.45` -> ~45% puffy cover).
    let g_cov = clouds.shell.x;
    let thresh = clamp(1.0 - g_cov * 1.15, 0.0, 0.98);
    let local_cov = clamp((w - thresh) / max(1.0 - thresh, 0.22), 0.0, 1.0);
    let puff = smoothstep(0.0, 0.55, local_cov);
    // High coverage (>0.78) fills gaps smoothly into a solid overcast deck.
    let overcast_fill = smoothstep(0.75, 0.98, g_cov);
    let cov = mix(puff, max(puff, 0.72 + 0.28 * w), overcast_fill);

    // Storm-cell archetype (towering congestus / anvil) active only where coverage is high.
    let anvil_gate = smoothstep(0.55, 0.90, g_cov);
    var w_type = 0.0;
    if (anvil_gate > 0.0) {
        let storm_n = cloud_value2d(adv * 0.000095 + vec2<f32>(23.1, -17.4), seed ^ 107u);
        w_type = clamp(storm_n * anvil_gate, 0.0, 1.0);
    }
    return vec2<f32>(cov, w_type);
}

// Vertical cumulus / anvil height profile for normalized altitude `h` in `[0, 1]` and
// archetype `w_type` in `[0, 1]`.
fn cloud_height_profile(h: f32, w_type: f32, fair_frac: f32) -> f32 {
    if (h <= 0.0 || h >= 1.0) {
        return 0.0;
    }
    let bot = smoothstep(0.0, 0.14, h);
    let top_h = mix(fair_frac, 0.98, w_type);
    let top = 1.0 - smoothstep(top_h * 0.68, top_h, h);
    // Anvil canopy spread near the top of tall storm cells (`w_type > 0.5`).
    let anvil_shelf = w_type * smoothstep(0.68, 0.84, h) * (1.0 - smoothstep(0.88, 0.99, h));
    return clamp(bot * top + 0.45 * anvil_shelf, 0.0, 1.0);
}

// Evaluates smooth cumulus extinction coefficient (`m^-1`) at world-metre position `p_m`
// (`p_m.z` is altitude above sea level in metres) with continuous base-noise mip `mip_f` and
// Nyquist-scaled detail erosion weight `detail_scale` in `[0, 1]`.
fn cloud_density_lod(
    p_m: vec3<f32>,
    base_tex: texture_3d<f32>,
    detail_tex: texture_3d<f32>,
    mip_f: f32,
    detail_scale: f32,
    trilinear: bool,
) -> f32 {
    let base_m = clouds.shell.z;
    let eff_top_m = cloud_effective_top_m();
    let span_m = max(eff_top_m - base_m, 100.0);
    let h = (p_m.z - base_m) / span_m;
    if (h <= 0.0 || h >= 1.0) {
        return 0.0;
    }
    let weather = cloud_weather(p_m.xy);
    let cov = weather.x;
    if (cov <= 0.005) {
        return 0.0;
    }
    let fair_frac = clamp(clouds.shell.w / span_m, 0.2, 1.0);
    let h_prof = cloud_height_profile(h, weather.y, fair_frac);
    if (h_prof <= 0.005) {
        return 0.0;
    }

    // Wind advection + gentle upper shear tilt.
    let adv = vec3<f32>(
        p_m.x - clouds.wind.x * clouds.upper.w + h * 180.0,
        p_m.y - clouds.wind.y * clouds.upper.w,
        p_m.z - base_m,
    );
    let base_uvw = adv * vec3<f32>(0.00028, 0.00028, 0.00034);
    let shape_erode = mix(0.66, 0.18, cov);
    var bn: vec4<f32>;
    if (trilinear) {
        // Single-tap coarse-mip empty-air pre-check on expensive mip-0/1 lookups skips 8..16
        // trilinear `128^3` loads in clear gaps inside/near the cloud deck without clipping edges.
        if (mip_f < 1.5) {
            let coarse_mip = i32(mip_f) + 1;
            let cb = cloud_sample_3d_nearest(base_tex, base_uvw, coarse_mip);
            let c_fbm = 0.625 * cb.y + 0.25 * cb.z + 0.125 * cb.w;
            let c_shape = clamp(0.65 * cb.x + 0.35 * c_fbm, 0.0, 1.0) * h_prof;
            if (c_shape < shape_erode - 0.26) {
                return 0.0;
            }
        }
        bn = cloud_sample_3d_lod(base_tex, base_uvw, mip_f);
    } else {
        bn = cloud_sample_3d_nearest(base_tex, base_uvw, i32(mip_f));
    }
    let low_fbm = 0.625 * bn.y + 0.25 * bn.z + 0.125 * bn.w;
    let base_shape = clamp(0.65 * bn.x + 0.35 * low_fbm, 0.0, 1.0);
    let shape = base_shape * h_prof;
    var d = clamp((shape - shape_erode) / max(1.0 - shape_erode, 0.25), 0.0, 1.0) * cov;
    if (d <= 0.002) {
        return 0.0;
    }

    let det_w = clouds.wind.z * detail_scale;
    if (det_w > 0.01) {
        let det_uvw = adv * 0.00145 + vec3<f32>(0.0, 0.0, clouds.upper.w * 0.004);
        let dn = cloud_sample_3d(detail_tex, det_uvw, 0);
        let det_fbm = 0.625 * dn.x + 0.25 * dn.y + 0.125 * dn.z;
        // Billowy wisps at the base, crisp cauliflower erosion near the top.
        let det_mod = mix(det_fbm, 1.0 - det_fbm, clamp(h * 1.4, 0.0, 1.0));
        let erode = det_mod * 0.55 * det_w * (1.0 - d * 0.65);
        d = clamp((d - erode) / max(1.0 - erode, 0.25), 0.0, 1.0);
    }

    // Slight altitude density ramp: softer fluffy bases, denser sunlit upper cores.
    let alt_boost = mix(0.65, 1.15, smoothstep(0.0, 0.55, h));
    return d * clouds.shell.y * alt_boost;
}

// Coarse integer-mip cumulus extinction helper used by sun optical-depth integrals, `cloud_sky`
// hemisphere LUT and `cloud_bsm`.
fn cloud_density_at(
    p_m: vec3<f32>,
    base_tex: texture_3d<f32>,
    detail_tex: texture_3d<f32>,
    mip: i32,
    do_detail: bool,
) -> f32 {
    return cloud_density_lod(
        p_m,
        base_tex,
        detail_tex,
        f32(mip),
        select(0.0, 1.0, do_detail),
        do_detail,
    );
}

// 3-octave Wrenninge/Hillaire multi-scattering sun contribution from sun optical depth
// `tau_sun`, view-sun cosine `cos_theta`, and local height fraction `h_frac`. Bounded by
// physical Lambertian energy conservation (`<= 1 / pi`) so cloud bases sculpt naturally and
// overcast `E_sky` never exceeds direct sunlight.
fn cloud_multi_scatter(tau_sun: f32, cos_theta: f32, h_frac: f32) -> f32 {
    let front_w = smoothstep(0.15, -0.95, cos_theta);
    // Natural cloud-belly self-shadowing: deep undersides (`h_frac -> 0`, high `tau_sun`)
    // darken softly while sunlit tops and edges (`h_frac -> 1`) stay bright white.
    let base_shade = mix(0.28, 1.0, smoothstep(0.0, 0.55, h_frac));
    let deep_w = smoothstep(0.5, 4.0, tau_sun);
    let belly = mix(1.0, base_shade, deep_w);
    // Octave 0: single scatter; octaves 1 & 2: progressively wider phase & softer extinction.
    let ms0 = exp(-tau_sun) * cloud_phase(cos_theta, 1.0);
    let ms1 = 0.55 * exp(-tau_sun * 0.35) * cloud_phase(cos_theta, 0.50);
    let ms2 = 0.30 * exp(-tau_sun * 0.14) * cloud_phase(cos_theta, 0.16) * belly;
    // Shallow-depth front-lit diffuse bounce prevents flat grey drop at 0 deg azimuth.
    let front_bounce = 0.028 * front_w * exp(-tau_sun * 0.28) * mix(0.55, 1.0, h_frac);
    // Gentle powder darkening on backlit/side-lit edges (disabled when front-lit).
    let powder = mix(1.0, 0.68 + 0.32 * (1.0 - exp(-2.0 * tau_sun)), 0.32 * smoothstep(-0.20, 0.85, cos_theta));
    return ((ms0 + ms1) * mix(1.0, base_shade, 0.5 * deep_w) + ms2) * powder + front_bounce;
}

// Storm-front under-deck darkening tint for heavy anvil/squall bellies (`ADR-0134`, `Plan 0182`).
fn cloud_storm_belly_tint(h_frac: f32, tau_sun: f32, storm_weight: f32) -> vec3<f32> {
    if (storm_weight <= 0.001) {
        return vec3<f32>(1.0);
    }
    let belly = (1.0 - smoothstep(0.09, 0.62, h_frac)) * clamp(storm_weight, 0.0, 1.0);
    let heavy = belly * smoothstep(0.15, 2.2, tau_sun);
    return mix(vec3<f32>(1.0), vec3<f32>(0.42, 0.52, 0.68), heavy);
}

// Schneider's static world-space 3D charge-pocket multi-scatter glow (`+0 B` extra 3D volume;
// Horizon Forbidden West GDC 2022 slide 93, `ADR-0134`, `Plan 0182` Phase 2).
// Illuminates only the cloud pocket around `pocket_m` during return strokes, afterglow, and
// pure intra-cloud sheet lightning without washing out the rest of the sky.
fn cloud_lightning_pocket(
    p_m: vec3<f32>,
    rho: f32,
    h_frac: f32,
    pocket_m: vec3<f32>,
    discharge: vec4<f32>,
    charge: f32,
    light_scale: f32,
) -> vec3<f32> {
    if (charge <= 0.001) {
        return vec3<f32>(0.0);
    }
    let delta = p_m - pocket_m;
    let q = delta * vec3<f32>(0.0022, 0.0022, 0.0028);
    let nearby = dot(q, q);
    if (nearby > 11.5) {
        return vec3<f32>(0.0);
    }
    let age = max(0.0, discharge.w);
    let ret = discharge.x;
    let afterglow = discharge.z;
    let grain = cloud_value2d(delta.xy * 0.0024 + vec2<f32>(delta.z * 0.0017 + 0.53, 0.53), clouds.info.w ^ 0x71E3u);
    let depth = 0.22 + 0.78 * smoothstep(0.16, 0.74, grain);
    let arc = exp(-nearby * 4.8);
    let spread = exp(-nearby * (1.85 - 0.75 * smoothstep(0.0, 0.47, age)));
    let branch = q - vec3<f32>(0.72, -0.23, 0.30);
    let lobe = q + vec3<f32>(0.60, -0.09, -0.22);
    let reach = exp(-dot(branch, branch) * 3.4);
    let fork = exp(-dot(lobe, lobe) * 4.8);
    let scattered = (0.14 + 0.86 * clamp(rho * 28.0, 0.0, 1.0)) * depth;
    let energy = charge * (0.04 + 1.15 * spread + 3.6 * arc) + ret * (0.40 + 5.8 * arc) * spread;
    let flicker = (2.1 * fork + reach) * ret;
    let glow = vec3<f32>(0.36, 0.42, 1.0) * afterglow * (1.45 * spread + reach * 1.65 + fork * 0.82);
    let base_col = vec3<f32>(0.52, 0.62, 1.0) * (energy + flicker) + glow;
    return base_col * (scattered * (1.0 + 0.32 * h_frac) * light_scale);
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
    let horizon_fade = smoothstep(0.06, 0.22, d.z);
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

// Converts a voxel-space position `p_vox` into world-metre `(x_m, y_m, alt_m)` coordinates
// using `vox_m` (`params.voxel_size`) and `alt_offset_m` (`base_altitude_m - altitude_zero_z * vox_m`).
fn cloud_world_m_from_voxel(p_vox: vec3<f32>, vox_m: f32, alt_offset_m: f32) -> vec3<f32> {
    let s = max(vox_m, 1e-4);
    return vec3<f32>(p_vox.x * s, p_vox.y * s, p_vox.z * s + alt_offset_m);
}

// Altitude-aware Beer Shadow Map transmittance at world-metre position `p_world_m` against
// light-space frame `(origin, right, up)` (`ADR-0030`, `Plan 0187`). Receivers above
// `front_alt_m` receive `1.0`, receivers below the cloud base receive `total_T`, and points
// inside the cloud deck attenuate smoothly by Beer-Lambert optical depth.
fn cloud_bsm_transmittance_with(
    bsm: texture_2d<f32>,
    origin: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    p_world_m: vec3<f32>,
) -> f32 {
    let extent_m = origin.z;
    if (extent_m <= 1.0) {
        return 1.0;
    }
    let u_m = dot(p_world_m, right.xyz);
    let v_m = dot(p_world_m, up.xyz);
    let uv = (vec2<f32>(u_m, v_m) - origin.xy) / extent_m + 0.5;
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let border_w = smoothstep(0.0, 0.06, edge);
    if (border_w <= 0.0) {
        return 1.0;
    }
    let b = cloud_sample_2d_clamped(bsm, uv);
    let front_alt_m = b.x;
    let mean_ext = b.y;
    let opt_span_m = b.z;
    let total_t = clamp(b.w, 0.0, 1.0);
    if (total_t >= 0.999 || front_alt_m <= 0.0) {
        return 1.0;
    }
    let depth_m = front_alt_m - p_world_m.z;
    if (depth_m <= 0.0) {
        return 1.0;
    }
    var tr = total_t;
    if (depth_m < opt_span_m) {
        tr = max(exp(-depth_m * mean_ext), total_t);
    }
    return mix(1.0, tr, border_w);
}

fn cloud_bsm_transmittance(bsm: texture_2d<f32>, p_world_m: vec3<f32>) -> f32 {
    return cloud_bsm_transmittance_with(
        bsm,
        clouds.bsm_origin,
        clouds.bsm_right,
        clouds.bsm_up,
        p_world_m,
    );
}

fn cloud_bsm_transmittance_prev(bsm_prev: texture_2d<f32>, p_world_m: vec3<f32>) -> f32 {
    return cloud_bsm_transmittance_with(
        bsm_prev,
        clouds.bsm_prev_origin,
        clouds.bsm_prev_right,
        clouds.bsm_prev_up,
        p_world_m,
    );
}
