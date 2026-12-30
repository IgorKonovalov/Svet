// Optical liquid shading helpers: chunk tint sampling, dielectric Fresnel, footprint-spread
// celestial glint, horizon sky visibility, closed-form upper-column in-scatter, cloud BSM
// sampling, coarse key visibility and reflection-hit shading (ADR-0029, ADR-0146).
// Composed before `liquid.wgsl`, which declares the group 1/2 resource bindings and entry point.

// Bilinearly samples the wrapped 4-corner chunk water tint (`[r, g, b, clarity]` in `[0, 1]`)
// at world voxel XY `p_xy` inside the centered `water_tints` table (covering up to `256 x 256`
// chunk columns = 1.64 km across the far-field clipmap), clamping smoothly to the outer border
// past `+-819 m` so pelagic oceans and distant rivers carry their outer tint seamlessly into
// `L4..L5` and `far_skirt.wgsl` without a square tint cutoff.
fn sample_water_tint(p_xy: vec2<f32>) -> vec4<f32> {
    let g = p_xy / 64.0;
    let dims = vec2<i32>(textureDimensions(water_tints));
    if (any(dims <= vec2<i32>(0))) {
        return vec4<f32>(1.0);
    }
    let tmin = params.window_min.xy + (params.window_size.xy / 2) - (dims / 2);
    let tmax = tmin + dims - vec2<i32>(1);
    let gc = clamp(g, vec2<f32>(tmin), vec2<f32>(tmax) + vec2<f32>(0.9999));
    let c = clamp(vec2<i32>(floor(gc)), tmin, tmax);
    let wr = ((c % dims) + dims) % dims;
    let packed = textureLoad(water_tints, wr, 0);
    let c00 = unpack4x8unorm(packed.x);
    let c10 = unpack4x8unorm(packed.y);
    let c01 = unpack4x8unorm(packed.z);
    let c11 = unpack4x8unorm(packed.w);
    let f = clamp(gc - vec2<f32>(c), vec2<f32>(0.0), vec2<f32>(1.0));
    return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

// Exact unpolarized dielectric Fresnel reflectance from medium `eta_i` into `eta_t` at
// incident cosine `cos_i_in` (returns 1.0 under total internal reflection).
fn liquid_fresnel(cos_i_in: f32, eta_i: f32, eta_t: f32) -> f32 {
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

// Pre-exposed filtered irradiance at pixel `q` (same assembly as `composite.wgsl`).
fn liquid_floor_irradiance(q: vec2<i32>, rec: HitRecord, ex: f32) -> vec3<f32> {
    let v = textureLoad(irradiance_in, q, 0);
    var e = v.xyz;
    if ((params.lighting & LIGHTING_FILTER_OFF) != 0u || v.w < 0.0) {
        e += textureLoad(direct_acc_in, q, 0).xyz;
        e += sky_pair_term_for(sky_e, textureLoad(pair_in, q, 0).x, textureLoad(vis_in, q, 0).a, rec.n, rec.entity)
            * light_ramp_far(rec);
    }
    if ((params.lighting & LIGHTING_INDIRECT) != 0u) {
        e += textureLoad(indirect_in, q, 0).xyz * ex;
    }
    return max(e, vec3<f32>(0.0));
}

// Energy-conserving footprint-spread reflection of one celestial disc (`l`, `e`, `radius`) on a
// wave surface: matches `disc_of` when `wave_scale == 0`, and widens into a smooth normalized
// Gaussian lobe of angular width `sigma` when waves are present to prevent 1-px sparkle under
// FSR 2 (ADR-0029).
fn liquid_body_glint(
    r_dir: vec3<f32>,
    l: vec3<f32>,
    e: vec3<f32>,
    radius: f32,
    alt_m: f32,
    pix: f32,
    sigma_wave: f32,
) -> vec3<f32> {
    if (all(e <= vec3<f32>(0.0)) || dot(r_dir, l) <= 0.0 || l.z <= -0.02) {
        return vec3<f32>(0.0);
    }
    if (sigma_wave <= 1e-4) {
        return disc_of(r_dir, l, e, radius, alt_m, pix);
    }
    let sigma = max(radius, max(pix, sigma_wave));
    let a = asin(min(length(cross(r_dir, l)), 1.0));
    let u = a / sigma;
    if (u >= 4.5) {
        return vec3<f32>(0.0);
    }
    let norm = 1.0 / max(2.0 * PI * sigma * sigma, 1e-10);
    let horizon = smoothstep(-0.02, 0.04, l.z);
    return e * transmittance(alt_m, max(l.z, 0.0)) * (exp(-0.5 * u * u) * norm * horizon);
}

// Unified world-space horizon sky visibility at water surface point `p_s` (Plan 0166, Plan 0201):
// evaluates overhead cover plus 8-azimuth, 4-ring column-horizon occlusion across both the
// near `column_map` and far `level_columns` (`L1..L5`) identically for near, deep unfloored,
// and far-field water so steep canyons and alpine valleys have zero ring discontinuity.
fn liquid_surface_sky_vis(p_s: vec3<f32>) -> f32 {
    if ((params.lighting & LIGHTING_HOOK_SKY_END_IS_SKY) != 0u) {
        return 1.0;
    }
    let q = p_s + vec3<f32>(0.0, 0.0, f32(COLUMN_CELL) + 0.5);
    if (!above_column(q)) {
        return 0.0;
    }
    let rings = array<f32, 4>(96.0, 480.0, 2200.0, 11000.0);
    var vis_sum = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let phi = f32(k) * (0.25 * PI);
        let u = vec2<f32>(cos(phi), sin(phi));
        var tan_h = 0.0;
        for (var r = 0u; r < 4u; r++) {
            let d = rings[r];
            let top = column_top_if_loaded(vec3<f32>(p_s.xy + u * d, p_s.z));
            if (top != COLUMN_NONE_I) {
                tan_h = max(tan_h, (f32(top) + 1.0 - q.z) / d);
            }
        }
        vis_sum += 1.0 / (1.0 + tan_h * tan_h);
    }
    return clamp(vis_sum * 0.125, 0.0, 1.0);
}

// Exact closed-form upper-column single-scattering path integral over refracted path `l_m`
// at cosine `cos_t` (Plan 0166): integrates `exp(-(sigma_t + kappa_d * cos_t) * s)` over
// `[0, l_m]` for diffuse sky (`mu = 0.7`) and direct sun (`mu = max(key_dir.z, 0.15)`).
fn liquid_inscatter(
    albedo_tint: vec3<f32>, sigma_a_eff: vec3<f32>, sigma_s: f32, sigma_t: vec3<f32>,
    e_surf_sky: vec3<f32>, e_surf_sun: vec3<f32>, l_m: f32, cos_t: f32,
) -> vec3<f32> {
    if (sigma_s <= 0.0 || l_m <= 0.0) { return vec3<f32>(0.0); }
    let s_sky = sigma_t + sigma_a_eff * (cos_t / 0.7);
    let i_sky = (vec3<f32>(1.0) - exp(-s_sky * l_m)) / max(s_sky, vec3<f32>(1e-6));
    var out = (sigma_s * albedo_tint) * (e_surf_sky * (1.0 / PI)) * i_sky;
    if (any(e_surf_sun > vec3<f32>(0.0)) && sky.key_dir.z > 0.0) {
        let s_sun = sigma_t + sigma_a_eff * (cos_t / max(sky.key_dir.z, 0.15));
        let i_sun = (vec3<f32>(1.0) - exp(-s_sun * l_m)) / max(s_sun, vec3<f32>(1e-6));
        out += (sigma_s * albedo_tint) * (e_surf_sun * (1.0 / PI)) * i_sun;
    }
    return out;
}

// World-space cloud Beer Shadow Map transmittance at voxel coordinate `p` (ADR-0030, ADR-0146).
fn liquid_cloud_bsm(p: vec3<f32>) -> f32 {
    if (!clouds_bsm_active()) { return 1.0; }
    return cloud_bsm_transmittance(
        cloud_bsm_in,
        cloud_world_m_from_voxel(p, params.voxel_size, clouds.bsm_right.w),
    );
}

// Fast column-gated key light visibility for `CoarseTrace` (`Floor`/`High`) reflections:
// zero extra 3D shadow march, checking local column clearance and exponential horizon taps out
// to ~3.8 km toward `sky.key_dir` via `column_top_if_loaded` (covering clip levels 1..=5 so
// 4 km mountain ridges shadow distant water reflections and `LIQ_FAR_WATER` accurately).
fn liquid_key_vis_coarse(p_r: vec3<f32>, n_r: vec3<f32>, level_r: u32) -> f32 {
    let l = sky.key_dir;
    if (l.z <= 0.0) {
        return 0.0;
    }
    let lift = max(f32(COLUMN_CELL) + 0.5, f32(1u << level_r) + 0.5);
    let q0 = p_r + n_r * lift;
    if (!above_column(q0)) {
        return 0.0;
    }
    let dists = array<f32, 14>(
        16.0, 48.0, 112.0, 240.0, 500.0, 960.0, 1700.0,
        2800.0, 4400.0, 6800.0, 10200.0, 15000.0, 23000.0, 38000.0,
    );
    for (var i = 0; i < 14; i++) {
        let q = q0 + l * dists[i];
        let top = column_top_if_loaded(q);
        if (top != COLUMN_NONE_I && f32(top) + 1.0 > q.z) {
            return 0.0;
        }
    }
    return liquid_cloud_bsm(p_r);
}

// Smooth near-to-`L1` nadir bed blend weight across `far_turns` (ADR-0146): ramps `0 -> 1`
// before `far_turns` begins dissolving near pixels into `LIQ_FAR_WATER` so `-90 deg` nadir
// views over shallow lakes hold zero circular brightness step across `switch_t[0]`.
fn liquid_nadir_far_blend(t_bed: f32) -> f32 {
    if (far.levels == 0u) {
        return 0.0;
    }
    let s = select(far.switch_t0.x, params.far_seam.x, params.far_seam.x > 0.0);
    if (s <= 0.0) {
        return 0.0;
    }
    let band = max(params.far_seam.y, 0.0);
    let end_t = max(s - band, 0.0);
    let ramp = max(band, max(0.15 * s, 16.0));
    let start_t = max(end_t - ramp, 0.0);
    if (t_bed <= start_t) {
        return 0.0;
    }
    return smoothstep(start_t, max(end_t, start_t + 1.0), t_bed);
}

// Single-cell baked emissive irradiance, sky visibility and chromatic sky tint read from
// `liquid_store` (`bake::Store`) for a reflection hit voxel `v` and face `face`, honouring
// `TABLE_FADING` (ADR-0108), `SKY_STALE`, and `TINT_WORD` (ADR-0131). Scalar right-shifts keep
// NVIDIA codegen safe.
struct LiquidStoreSample {
    emissive: vec3<f32>,
    sky_vis: f32,
    sky_tint: vec3<f32>,
    has_sky: bool,
};

fn liquid_store_from(block: u32, rec: u32, face: u32) -> vec3<f32> {
    let old = liquid_store[block + STORE_FADE_FROM];
    if (old != 0u) {
        return t9e5_unpack(liquid_store[rec - block + old + face]);
    }
    let chain = block + STORE_FADE_CHAIN;
    if (((liquid_store[chain + 6u] >> (16u + face)) & 1u) == 0u) {
        return vec3<f32>(0.0);
    }
    return t9e5_unpack(liquid_store[chain + face]);
}

fn liquid_store_sky_from(block: u32, rec: u32, face: u32, vis_fade: bool) -> vec2<f32> {
    if (!vis_fade) {
        return vec2<f32>(0.0);
    }
    let old_block = liquid_store[block + STORE_FADE_FROM];
    let old = select(block + STORE_FADE_CHAIN, rec - block + old_block, old_block != 0u);
    let a = liquid_store[old + VIS_WORD + 1u];
    let b = liquid_store[rec + VIS_WORD + 1u];
    if ((a & b & VIS_BAKED) == 0u || ((a | b) & SKY_STALE) != 0u) {
        return vec2<f32>(0.0);
    }
    let byte = (liquid_store[old + VIS_WORD + face / 4u] >> (8u * (face % 4u))) & 255u;
    return vec2<f32>(f32(byte) / 255.0, 1.0);
}

fn liquid_decode_tint(rec: u32, face: u32) -> vec3<f32> {
    let hi = liquid_store[rec + TINT_WORD + 1u];
    if ((hi & SKY_TINT_BAKED) == 0u) {
        return vec3<f32>(1.0);
    }
    let w = select(liquid_store[rec + TINT_WORD], hi, face >= 3u);
    let shift = 10u * (face % 3u);
    let p = (w >> shift) & 0x3FFu;
    return vec3<f32>(
        f32(p & 7u) / 7.0,
        f32((p >> 3u) & 15u) / 15.0,
        f32((p >> 7u) & 7u) / 7.0,
    );
}

fn liquid_store_tint_from(block: u32, rec: u32, face: u32, vis_fade: bool) -> vec4<f32> {
    if (!vis_fade) {
        return vec4<f32>(0.0);
    }
    let old_block = liquid_store[block + STORE_FADE_FROM];
    let old = select(block + STORE_FADE_CHAIN, rec - block + old_block, old_block != 0u);
    let a = liquid_store[old + VIS_WORD + 1u];
    let b = liquid_store[rec + VIS_WORD + 1u];
    if ((a & b & VIS_BAKED) == 0u || ((a | b) & SKY_STALE) != 0u) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(liquid_decode_tint(old, face), 1.0);
}

// Shades a world reflection hit at `(p_r, n_r, axis_r, mat_r, level_r)` using `bake::Store`,
// `sky_e`, emission and pre-evaluated key visibility `kv`. When `sub_depth_m > 0.0` (an
// underwater TIR/Snell internal reflection hit), sky and key irradiance arriving at the
// submerged surface are attenuated by `sigma_a_eff` through the vertical water column above
// `p_r`, leaving `emission_of(mat_r)` unattenuated by incoming light.
fn liquid_shade_hit(
    p_r: vec3<f32>,
    n_r: vec3<f32>,
    axis_r: i32,
    mat_r: u32,
    level_r: u32,
    kv: f32,
    sigma_a_eff: vec3<f32>,
    sub_depth_m: f32,
) -> vec3<f32> {
    let alb = materials[mat_r * 4u].xyz;
    let em = emission_of(mat_r);
    var e_tot = vec3<f32>(0.0);
    let has_sky = sky_on();
    var sky_vis = 0.0;
    var sky_tint = vec3<f32>(1.0);
    var got_sky = false;
    if (level_r == 0u && axis_r >= 0) {
        let v = store_voxel(p_r, n_r);
        let face = store_face(axis_r, n_r);
        let st = liquid_store_sample(v, face, has_sky);
        e_tot += st.emissive;
        sky_vis = st.sky_vis;
        sky_tint = st.sky_tint;
        got_sky = st.has_sky;
    }
    if (has_sky) {
        if (!got_sky) {
            if (level_r == 0u) {
                let lift_n = select(n_r, vec3<f32>(0.0, 0.0, 1.0), sub_depth_m > 0.0 && n_r.z >= -0.5);
                let open = n_r.z > -0.5 && above_column(p_r + lift_n * (f32(COLUMN_CELL) + 0.5));
                let open_vis = select(select(0.5, 1.0, n_r.z > 0.5), 0.9, sub_depth_m > 0.0);
                sky_vis = select(0.0, open_vis, open);
            } else {
                sky_vis = clamp(0.5 * (1.0 + n_r.z), 0.0, 1.0);
            }
        } else if (sub_depth_m > 0.0 && n_r.z >= -0.5 && n_r.z < 0.5) {
            if (above_column(p_r + vec3<f32>(0.0, 0.0, f32(COLUMN_CELL) + 1.0))) {
                sky_vis = max(sky_vis, 0.85);
            }
        }
        // Underwater downwelling light refracts into the 48.6-deg Snell cone and scatters
        // volumetrically, softening 10 cm voxel terrace risers so TIR lakebed reflections stay
        // free of stair-step moire while preserving shadows and ceilings (`n_r.z < -0.5`).
        let n_shade = select(
            n_r,
            normalize(mix(n_r, vec3<f32>(0.0, 0.0, 1.0), 0.85)),
            sub_depth_m > 0.0 && n_r.z >= -0.5,
        );
        var sky_tr = 1.0;
        var key_tr = vec3<f32>(1.0);
        if (sub_depth_m > 0.0) {
            sky_tr = luminance(exp(-sigma_a_eff * (sub_depth_m / 0.7)));
            key_tr = exp(-sigma_a_eff * (sub_depth_m / max(sky.key_dir.z, 0.15)));
        }
        e_tot += (sky_vis * sky_tr) * sky_tint * sky_open_by_normal_in(sky_e, n_shade);
        if ((sky.flags & SKY_KEY) != 0u && kv > 0.0) {
            e_tot += key_light_at(p_r, n_shade) * (kv * key_tr);
        }
    }
    return alb * (e_tot * (1.0 / PI)) + em;
}

// Deterministic 2D integer cell hash in `[0, 1)^2` for stateless lacy Voronoi foam (ADR-0146).
fn liquid_hash22(c: vec2<i32>) -> vec2<f32> {
    let ux = bitcast<u32>(c.x);
    let uy = bitcast<u32>(c.y);
    let h1 = hash_u32(ux ^ hash_u32(uy * 0x9E3779B1u + 0x85EBCA6Bu));
    let h2 = hash_u32(h1 ^ 0xC2B2AE35u);
    return vec2<f32>(f32(h1 >> 8u), f32(h2 >> 8u)) * (1.0 / 16777216.0);
}

// 3x3 Voronoi cell edge distance `(f1, f2 - f1)` for crisp interconnected lacy foam webs.
fn liquid_voronoi_edge(p: vec2<f32>) -> vec2<f32> {
    let base = vec2<i32>(floor(p));
    let frac = p - vec2<f32>(base);
    var f1 = 8.0;
    var f2 = 8.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let off = vec2<i32>(dx, dy);
            let jitter = liquid_hash22(base + off);
            let diff = vec2<f32>(off) + jitter - frac;
            let d2 = dot(diff, diff);
            if (d2 < f1) {
                f2 = f1;
                f1 = d2;
            } else if (d2 < f2) {
                f2 = d2;
            }
        }
    }
    let d1 = sqrt(f1);
    return vec2<f32>(d1, sqrt(f2) - d1);
}

// Two-octave Nyquist-filtered lacy foam web in `[0, 1]` (ADR-0146): filters smoothly to its
// spatial mean as `footprint_m` exceeds cell scale so frozen views hold zero FSR 2 shimmer.
fn liquid_lacy_foam(p_m: vec2<f32>, footprint_m: f32, advect_m: vec2<f32>) -> f32 {
    const CELL1_M: f32 = 0.65;
    const CELL2_M: f32 = 0.28;
    const MEAN_LACE: f32 = 0.42;
    let q = p_m - advect_m;
    let fade1 = smoothstep(2.0 * footprint_m, 4.0 * footprint_m, CELL1_M);
    var web1 = MEAN_LACE;
    if (fade1 > 0.0) {
        let v1 = liquid_voronoi_edge(q / CELL1_M);
        let raw1 = 1.0 - smoothstep(0.03, 0.26, v1.y);
        web1 = mix(MEAN_LACE, raw1, fade1);
    }
    let fade2 = smoothstep(2.0 * footprint_m, 4.0 * footprint_m, CELL2_M);
    var web2 = MEAN_LACE;
    if (fade2 > 0.0) {
        let v2 = liquid_voronoi_edge((q + vec2<f32>(3.7, -2.1)) / CELL2_M);
        let raw2 = 1.0 - smoothstep(0.02, 0.22, v2.y);
        web2 = mix(MEAN_LACE, raw2, fade2);
    }
    return clamp(0.65 * web1 + 0.35 * web2, 0.0, 1.0);
}

// Stateless coastal surf foam, storm whitecap and aerated turquoise scatter result (ADR-0146).
struct LiquidSurfaceFoam {
    cov: f32,
    aerate: f32,
};

// Evaluates open-ocean storm whitecaps (Gerstner crest convergence + shallow-water wakes) and
// `water_bathy_tex`-driven shallow-reef / sea-stack wraparound surf foam + aerated turquoise
// scatter. Returns `(0, 0)` immediately when `liquid_params.foam_scale <= 0.0`.
fn liquid_surface_foam(
    p_s: vec3<f32>,
    t_s: f32,
    d: vec3<f32>,
    m: u32,
    px: vec2<u32>,
) -> LiquidSurfaceFoam {
    let scale = liquid_params.foam_scale;
    if (scale <= 0.0) {
        return LiquidSurfaceFoam(0.0, 0.0);
    }
    let v = params.views[view_of(px)];
    let pixel_angle = (v.tan_up + v.tan_down) / max(f32(v.rect.w), 1.0);
    let grazing = max(abs(d.z), 0.06);
    let footprint_m = (max(t_s, 1e-3) * pixel_angle * params.voxel_size) / grazing;
    let p_m = p_s * params.voxel_size;
    let ws = liquid_wave_scale(m);
    let n_waves = min(liquid_params.wave_count, 8u);

    // 1. Storm crest whitecaps from Gerstner horizontal convergence `sum(Q * k * A_mod * sin)`.
    // Uses a gentler footprint fade than shading normals so distant storm swell crests retain
    // their whitecaps without sub-pixel sparkle (`wc_base` stays 0 at calm `<= 3 m/s` wind and
    // breaks boldly across `>= 10 m/s` storm crests).
    var fold = 0.0;
    var advect_m = vec2<f32>(0.0);
    if (ws > 0.0 && n_waves > 0u) {
        advect_m = liquid_params.waves[0].dir_len_amp.xy * (0.35 * liquid_params.time_s);
        let wc_lo = max(0.5 * footprint_m, 1e-6);
        let wc_hi = max(2.0 * footprint_m, 2e-6);
        for (var i = 0u; i < n_waves; i++) {
            let w = liquid_params.waves[i];
            let dir = w.dir_len_amp.xy;
            let lambda = w.dir_len_amp.z;
            let amp = w.dir_len_amp.w * ws;
            let a_eff = amp * smoothstep(wc_lo, wc_hi, lambda);
            if (a_eff <= 0.0) {
                continue;
            }
            let q = w.q_k_w_pad.x;
            let k = w.q_k_w_pad.y;
            let omega = w.q_k_w_pad.z;
            let grp = liquid_wave_group(dir, k, omega, p_m.xy, liquid_params.time_s, i);
            let theta = k * dot(dir, p_m.xy) - omega * liquid_params.time_s;
            fold += q * k * (a_eff * grp.env) * sin(theta);
        }
    }

    // 2. Toroidal `water_bathy_tex` shallow reef + sea-stack wraparound surf & wake crests.
    var shore_raw = 0.0;
    var edge_fade = 0.0;
    if (liquid_params.wave_active != 0u) {
        let origin = vec2<i32>(liquid_params.wave_origin_x, liquid_params.wave_origin_y);
        let res_i = i32(WATER_WAVE_RES);
        let res_f = f32(WATER_WAVE_RES);
        let half_span_m = 0.5 * res_f * HIT_WW_TEXEL_M;
        let center_m = (vec2<f32>(origin) + 0.5 * res_f) * HIT_WW_TEXEL_M;
        let rel_m = abs(p_m.xy - center_m);
        let max_rel_m = max(rel_m.x, rel_m.y);
        if (max_rel_m < half_span_m - 2.0 * HIT_WW_TEXEL_M) {
            edge_fade = 1.0 - smoothstep(
                half_span_m - 4.0,
                half_span_m - 2.0 * HIT_WW_TEXEL_M,
                max_rel_m,
            );
            let g0 = vec2<i32>(floor(p_m.xy / HIT_WW_TEXEL_M));
            let rel0 = g0 - origin;
            if (rel0.x >= 9 && rel0.x < res_i - 9 && rel0.y >= 9 && rel0.y < res_i - 9) {
                let mask = vec2<i32>(res_i - 1);
                let b0 = textureLoad(water_bathy_tex, g0 & mask, 0);
                if (b0.y > 0.0 && abs(p_m.z - b0.x) < 0.35) {
                    // Splash / wake crest boost from sharp local shallow-water wave peaks.
                    let ww = textureLoad(water_wave_tex, g0 & mask, 0);
                    fold += (max(ww.x - 0.06, 0.0) * 0.65 + max(abs(ww.y) - 0.35, 0.0) * 0.06)
                        * edge_fade;
                    let shallow = 1.0 - smoothstep(0.05, 0.35, b0.y);
                    // 8-direction x 2-radius (`0.45 m` and `1.15 m`) sea-stack / shore proximity.
                    let dirs = array<vec2<i32>, 8>(
                        vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1),
                        vec2<i32>(1, 1), vec2<i32>(-1, 1), vec2<i32>(1, -1), vec2<i32>(-1, -1),
                    );
                    var near_hits = 0.0;
                    var far_hits = 0.0;
                    for (var idx = 0u; idx < 16u; idx++) {
                        let di = dirs[idx & 7u];
                        let is_far = idx >= 8u;
                        let rad = select(3, 8, is_far);
                        let step_xy = select(di * rad, (di * (rad * 7)) / 10, (idx & 7u) >= 4u);
                        let bn = textureLoad(water_bathy_tex, (g0 + step_xy) & mask, 0);
                        // Count only real emergent solid terrain/rock (`bn.y == -1.0` with top at
                        // or above the waterline) or a water-level step, never out-of-window /
                        // unloaded air (`bn.y <= -1.5`) or submerged far beds.
                        if ((bn.y <= 0.0 && bn.y > -1.5 && bn.x >= b0.x - 0.15)
                            || (bn.y > 0.0 && abs(bn.x - b0.x) >= 0.35))
                        {
                            near_hits += select(1.0, 0.0, is_far);
                            far_hits += select(0.0, 1.0, is_far);
                        }
                    }
                    let prox = clamp(near_hits * 0.42 + far_hits * 0.24, 0.0, 1.0);
                    shore_raw = max(prox, shallow * 0.80) * edge_fade;
                }
            }
        }
    }

    let wc_base = smoothstep(0.08, 0.21, fold);
    if (wc_base <= 0.0 && shore_raw <= 0.02) {
        return LiquidSurfaceFoam(0.0, 0.0);
    }
    let lace = liquid_lacy_foam(p_m.xy, footprint_m, advect_m);
    let wc_foam = wc_base * smoothstep(0.08, 0.62, 0.45 + 0.65 * lace);
    let surge = 0.76 + 0.24 * sin(
        liquid_params.time_s * 1.8 - (1.0 - shore_raw) * 4.5 + p_m.x * 0.35 + p_m.y * 0.29,
    );
    let shore_foam = smoothstep(0.12, 0.72, shore_raw * surge * (0.58 + 0.65 * lace));
    let cov = clamp(max(wc_foam, shore_foam) * scale, 0.0, 0.94);
    let aerate = clamp(smoothstep(0.05, 0.55, shore_raw) * (1.0 - 0.55 * cov) * scale, 0.0, 1.0);
    return LiquidSurfaceFoam(cov, aerate);
}

// Gentle-slope dry-shore wet-sand beach swash output written via `liquid_add`/`liquid_mul`
// (`+0` `composite` bindings, ADR-0146).
struct LiquidDrySwash {
    applied: bool,
    add_rgb: vec3<f32>,
    mul_rgb: vec3<f32>,
    surf_t: f32,
};

// Evaluates wave-phased swash foam and receding wet-sand darkening on dry world surfaces
// inside the `76.8 m` `water_bathy_tex` ring that face gently upward (`rec.n.z >= 0.906`,
// `< 25 deg`, strictly masking off vertical walls and risers) and sit `0.0..=0.30 m` above
// adjacent `depth_H_m > 0` water.
fn liquid_dry_shore_swash(px: vec2<i32>, gid_xy: vec2<u32>) -> LiquidDrySwash {
    var none = LiquidDrySwash(false, vec3<f32>(0.0), vec3<f32>(1.0), -1.0);
    let raw_pos = textureLoad(hit_pos_in, px, 0);
    if (raw_pos.w >= BIG * 0.5) {
        return none;
    }
    let p_m = raw_pos.xyz * params.voxel_size;
    let origin = vec2<i32>(liquid_params.wave_origin_x, liquid_params.wave_origin_y);
    let res_i = i32(WATER_WAVE_RES);
    let res_f = f32(WATER_WAVE_RES);
    let half_span_m = 0.5 * res_f * HIT_WW_TEXEL_M;
    let center_m = (vec2<f32>(origin) + 0.5 * res_f) * HIT_WW_TEXEL_M;
    let rel_m = abs(p_m.xy - center_m);
    let max_rel_m = max(rel_m.x, rel_m.y);
    if (max_rel_m >= half_span_m - 2.0 * HIT_WW_TEXEL_M) {
        return none;
    }
    let rec = unpack_hit(raw_pos, textureLoad(hit_info_in, px, 0));
    if (!rec.found || rec.entity || rec.under_liquid || rec.n.z < 0.906) {
        return none;
    }
    let g0 = vec2<i32>(floor(p_m.xy / HIT_WW_TEXEL_M));
    let rel0 = g0 - origin;
    if (rel0.x < 13 || rel0.x >= res_i - 13 || rel0.y < 13 || rel0.y >= res_i - 13) {
        return none;
    }
    let mask = vec2<i32>(res_i - 1);
    let dirs = array<vec2<i32>, 8>(
        vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1),
        vec2<i32>(1, 1), vec2<i32>(-1, 1), vec2<i32>(1, -1), vec2<i32>(-1, -1),
    );
    var found_water = false;
    var best_z_surf = 0.0;
    var best_r = 99;
    for (var idx = 0u; idx < 24u; idx++) {
        let di = dirs[idx & 7u];
        let ring = idx >> 3u;
        let rad = select(select(3, 7, ring == 1u), 12, ring == 2u);
        if (rad > best_r) {
            break;
        }
        let step_xy = select(di * rad, (di * (rad * 7)) / 10, (idx & 7u) >= 4u);
        let bn = textureLoad(water_bathy_tex, (g0 + step_xy) & mask, 0);
        if (bn.y > 0.0) {
            let dz = p_m.z - bn.x;
            if (dz >= -0.02 && dz <= 0.30) {
                found_water = true;
                best_z_surf = bn.x;
                best_r = rad;
            }
        }
    }
    if (!found_water) {
        return none;
    }
    let dz_m = max(p_m.z - best_z_surf, 0.0);
    let edge_fade = 1.0 - smoothstep(
        half_span_m - 4.0,
        half_span_m - 2.0 * HIT_WW_TEXEL_M,
        max_rel_m,
    );
    let scale = liquid_params.foam_scale;
    let omega_s = select(
        1.6,
        clamp(liquid_params.waves[0].q_k_w_pad.z * 0.55, 0.9, 2.8),
        liquid_params.wave_count > 0u,
    );
    let swash_phase = liquid_params.time_s * omega_s + 0.25 * sin(p_m.x * 0.23 + p_m.y * 0.19);
    let swash_cycle = 0.5 + 0.5 * sin(swash_phase);
    let runup_m = 0.04 + 0.25 * swash_cycle;
    let wet_mask = (1.0 - smoothstep(0.20, 0.30, dz_m)) * edge_fade * clamp(scale, 0.0, 1.0);

    let v = params.views[view_of(gid_xy)];
    let pixel_angle = (v.tan_up + v.tan_down) / max(f32(v.rect.w), 1.0);
    let footprint_m = max(rec.t, 1e-3) * pixel_angle * params.voxel_size;
    let advect_m = select(
        vec2<f32>(0.0),
        liquid_params.waves[0].dir_len_amp.xy * (0.25 * liquid_params.time_s),
        liquid_params.wave_count > 0u,
    );
    let lace = liquid_lacy_foam(p_m.xy, footprint_m, advect_m);
    var foam_cov = 0.0;
    if (dz_m <= runup_m + 0.06) {
        let u = (runup_m - dz_m) / 0.075;
        let front = exp(-(u * u));
        let sheet = (1.0 - smoothstep(runup_m - 0.05, runup_m + 0.02, dz_m)) * (0.58 + 0.42 * lace);
        foam_cov = clamp((0.55 * front + 0.82 * sheet) * edge_fade * scale, 0.0, 0.92);
    }
    if (foam_cov <= 1e-4 && wet_mask <= 1e-4) {
        return none;
    }
    let ex = exposure_now();
    let e_shore = liquid_floor_irradiance(px, rec, ex);
    let c_foam = vec3<f32>(0.88, 0.92, 0.94) * (e_shore * (1.0 / PI));
    var wet_spec = vec3<f32>(0.0);
    if (sky_on() && wet_mask > 0.0) {
        let ray = pixel_ray(gid_xy);
        let r_dir = normalize(reflect(ray.d, rec.n));
        let f_wet = liquid_fresnel(clamp(dot(-ray.d, rec.n), 0.0, 1.0), 1.0, 1.333);
        wet_spec = (0.18 * wet_mask * (1.0 - foam_cov) * f_wet) * sky_radiance(r_dir) * ex;
    }
    let add_rgb = foam_cov * c_foam + wet_spec;
    let mul_rgb = vec3<f32>((1.0 - foam_cov) * mix(1.0, 0.52, wet_mask));
    return LiquidDrySwash(true, add_rgb, mul_rgb, min(rec.t, 65504.0));
}

// Analytic wave-surface Jacobian focusing intensity at water-entry plane coordinate `q_m`
// (ADR-0146): combines active Gerstner waves with Nyquist-filtered crossed capillary ripples
// so sunlit shallow beds form sharp interconnected caustic webs that filter smoothly to `1.0`
// at distance (`footprint_m >> lambda`) for zero FSR 2 shimmer.
fn liquid_caustic_focus(
    q_m: vec2<f32>,
    depth_m: f32,
    footprint_m: f32,
    ws: f32,
    time_s: f32,
    rich_layer: bool,
) -> f32 {
    let nyq_lo = max(1.5 * footprint_m, 1e-6);
    let nyq_hi = max(3.5 * footprint_m, 2e-6);
    var hxx = 0.0;
    var hxy = 0.0;
    var hyy = 0.0;

    let n_waves = min(liquid_params.wave_count, 4u);
    for (var i = 0u; i < n_waves; i++) {
        let w = liquid_params.waves[i];
        let dir = w.dir_len_amp.xy;
        let lambda = w.dir_len_amp.z;
        let amp = w.dir_len_amp.w * ws;
        let fade = smoothstep(nyq_lo, nyq_hi, lambda);
        if (amp <= 0.0 || fade <= 0.0) {
            continue;
        }
        let k = w.q_k_w_pad.y;
        let omega = w.q_k_w_pad.z;
        let theta = k * dot(dir, q_m) - omega * time_s;
        let curv = -clamp(k * k * amp * fade, 0.0, 1.2) * sin(theta);
        hxx += curv * dir.x * dir.x;
        hxy += curv * dir.x * dir.y;
        hyy += curv * dir.y * dir.y;
    }

    // Crossed capillary ripple spectrum (3 primary waves on Floor, +2 fine waves on Rich):
    // produces crisp shallow-lagoon caustic webs even under light winds while staying
    // strictly Nyquist-filtered to `H = 0 -> focus = 1.0` at distance.
    let cap_scale = clamp(ws, 0.0, 2.0);
    let cap_count = select(3u, 5u, rich_layer);
    let cap_dirs = array<vec2<f32>, 5>(
        vec2<f32>(0.860, 0.510),
        vec2<f32>(-0.415, 0.910),
        vec2<f32>(0.285, -0.959),
        vec2<f32>(-0.924, -0.383),
        vec2<f32>(0.682, -0.731),
    );
    let cap_lambdas = array<f32, 5>(1.35, 0.88, 0.62, 0.44, 0.34);
    let cap_curvs = array<f32, 5>(0.78, 0.86, 0.72, 0.48, 0.42);
    for (var j = 0u; j < cap_count; j++) {
        let lambda = cap_lambdas[j];
        let fade = smoothstep(nyq_lo, nyq_hi, lambda);
        if (fade <= 0.0) {
            continue;
        }
        let dir = cap_dirs[j];
        let k = (2.0 * PI) / lambda;
        let omega = sqrt(9.81 * k);
        let theta = k * dot(dir, q_m) - omega * time_s + f32(j) * 1.37;
        let curv = -(cap_curvs[j] * cap_scale * fade) * sin(theta);
        hxx += curv * dir.x * dir.x;
        hxy += curv * dir.x * dir.y;
        hyy += curv * dir.y * dir.y;
    }

    let c_focus = clamp(depth_m, 0.25, 3.2) * 0.42;
    let jac = (1.0 - c_focus * hxx) * (1.0 - c_focus * hyy) - (c_focus * hxy) * (c_focus * hxy);
    return clamp(1.24 / max(abs(jac) + 0.24, 0.24), 0.40, 3.0);
}

// Profile-tiered seabed caustic RGB multiplier (`1.0` outside sunlit shallow beds):
// `Floor` evaluates 1-layer monochrome focusing; `Rich` (`WATER_REFL_FULL`) evaluates
// 2-layer RGB-dispersed chromatic caustics. Collapses cleanly to `vec3(1.0)` under solid or
// `cloud_bsm` shadow (`kv_bed <= 0.35`) or when `liquid_params.caustics_scale <= 0.0`.
fn liquid_seabed_caustics(
    p_bed_m: vec3<f32>,
    depth_m: f32,
    t_s_m: f32,
    footprint_m: f32,
    ior: f32,
    ws: f32,
    kv_bed: f32,
    is_rich: bool,
) -> vec3<f32> {
    let scale = liquid_params.caustics_scale;
    if (scale <= 0.0 || ws <= 0.0 || depth_m <= 0.04 || depth_m >= 10.0 || t_s_m >= 64.0
        || sky.key_dir.z <= 0.02) {
        return vec3<f32>(1.0);
    }
    let sun_sharp = smoothstep(0.35, 0.75, kv_bed);
    if (sun_sharp <= 0.0) {
        return vec3<f32>(1.0);
    }
    let depth_env = smoothstep(0.05, 0.35, depth_m) * (1.0 - smoothstep(4.5, 10.0, depth_m));
    let dist_env = 1.0 - smoothstep(44.0, 64.0, t_s_m);
    let strength = sun_sharp * depth_env * dist_env * scale;
    if (strength <= 1e-4) {
        return vec3<f32>(1.0);
    }
    let sin2_air = max(1.0 - sky.key_dir.z * sky.key_dir.z, 0.0);
    let cos_w = sqrt(max(ior * ior - sin2_air, 0.25));
    let sun_horiz = sky.key_dir.xy / cos_w;
    let p_entry_m = p_bed_m.xy + sun_horiz * depth_m;

    let n_ch = select(1u, 3u, is_rich);
    let raw_disp = sky.key_dir.xy + vec2<f32>(0.35, 0.25);
    let disp_dir = select(vec2<f32>(0.8, 0.6), normalize(raw_disp), dot(raw_disp, raw_disp) > 1e-4);
    let disp_step = disp_dir * (0.055 * clamp(depth_m, 0.3, 2.5));
    var rgb = vec3<f32>(1.0);
    for (var ch = 0u; ch < n_ch; ch++) {
        let sgn = select(0.0, f32(i32(ch) - 1), is_rich);
        let f = liquid_caustic_focus(
            p_entry_m + disp_step * sgn,
            depth_m,
            footprint_m,
            ws,
            liquid_params.time_s,
            is_rich,
        );
        let val = max(1.0 + (f - 1.0) * strength, 0.25);
        if (!is_rich) {
            return vec3<f32>(val);
        }
        rgb = vec3<f32>(
            select(rgb.x, val, ch == 0u),
            select(rgb.y, val, ch == 1u),
            select(rgb.z, val, ch == 2u),
        );
    }
    return rgb;
}

// Broad gravity-wave sunbeam convergence factor at overhead water-entry coordinate `q_m`
// for submerged volumetric sun shafts (ADR-0146): creates distinct diagonal light curtains
// modulated by surface wave crests and troughs without high-frequency tap aliasing.
fn liquid_shaft_beam(q_m: vec2<f32>, time_s: f32, ws: f32) -> f32 {
    let w_scale = clamp(ws, 0.0, 2.0);
    var slope_conv = 0.0;
    let dirs = array<vec2<f32>, 3>(
        vec2<f32>(0.88, 0.47),
        vec2<f32>(-0.36, 0.93),
        vec2<f32>(0.41, -0.91),
    );
    let lambdas = array<f32, 3>(3.6, 2.4, 1.7);
    let weights = array<f32, 3>(0.55, 0.45, 0.35);
    for (var i = 0u; i < 3u; i++) {
        let k = (2.0 * PI) / lambdas[i];
        let omega = sqrt(9.81 * k);
        let phase = k * dot(dirs[i], q_m) - omega * time_s + f32(i) * 1.1;
        slope_conv += weights[i] * w_scale * sin(phase);
    }
    let b = max(slope_conv - 0.22, 0.0);
    return min(b * b, 1.5);
}

// Submerged-only stratified wave-slope volumetric sun shafts (`4` taps `Floor`, `6` taps
// `Rich`, ADR-0146): never called on above-water pixels (`0.00 ms` above-water cost).
fn liquid_submerged_shafts(
    ray_o: vec3<f32>,
    d: vec3<f32>,
    shaft_len_m: f32,
    z_surf_m: f32,
    p_s: vec3<f32>,
    ior: f32,
    ws: f32,
    albedo_tint: vec3<f32>,
    sigma_a_eff: vec3<f32>,
    sigma_s: f32,
    sigma_t: vec3<f32>,
    ex: f32,
    is_rich: bool,
) -> vec3<f32> {
    let scale = liquid_params.caustics_scale;
    if (scale <= 0.0 || ws <= 0.0 || shaft_len_m <= 0.05 || !sky_on()
        || (sky.flags & SKY_KEY) == 0u || sky.key_dir.z <= 0.02
        || (params.lighting & LIGHTING_HOOK_KEY_OFF) != 0u) {
        return vec3<f32>(0.0);
    }
    let bsm = liquid_cloud_bsm(p_s);
    if (bsm <= 0.01) {
        return vec3<f32>(0.0);
    }
    let sin2_air = max(1.0 - sky.key_dir.z * sky.key_dir.z, 0.0);
    let cos_w = sqrt(max(ior * ior - sin2_air, 0.25));
    let sun_horiz = sky.key_dir.xy / cos_w;
    let sun_w = normalize(vec3<f32>(sky.key_dir.xy, cos_w));
    let cos_theta = clamp(dot(d, sun_w), -1.0, 1.0);
    const G_SHAFT: f32 = 0.68;
    let denom = max(1.0 + G_SHAFT * G_SHAFT - 2.0 * G_SHAFT * cos_theta, 0.06);
    let phase = (1.0 - G_SHAFT * G_SHAFT) / (4.0 * PI * denom * sqrt(denom));

    let seg_m = min(shaft_len_m, 24.0);
    let n_taps = select(4u, 6u, is_rich);
    let ds = seg_m / f32(n_taps);
    let o_m = ray_o * params.voxel_size;
    let mu_sun = max(sky.key_dir.z, 0.15);
    let inv_vs = 1.0 / max(params.voxel_size, 1e-4);
    var acc = vec3<f32>(0.0);
    for (var t = 0u; t < n_taps; t++) {
        let s_m = (f32(t) + 0.5) * ds;
        let p_tap_m = o_m + d * s_m;
        let depth_tap_m = max(z_surf_m - p_tap_m.z, 0.05);
        let p_entry_m = p_tap_m.xy + sun_horiz * depth_tap_m;
        let p_entry_vox = vec3<f32>(p_entry_m.x * inv_vs, p_entry_m.y * inv_vs, z_surf_m * inv_vs + 1.0);
        if (!above_column(p_entry_vox)) {
            continue;
        }
        let beam = liquid_shaft_beam(p_entry_m, liquid_params.time_s, ws);
        let tr_sun = exp(-sigma_a_eff * (depth_tap_m / mu_sun));
        let tr_view = exp(-sigma_t * s_m);
        acc += (beam * ds) * tr_sun * tr_view;
    }
    let e_sun = key_light_at(p_s, vec3<f32>(0.0, 0.0, 1.0)) * (bsm * ex);
    let scatter = clamp(sigma_s, 0.015, 0.12)
        * clamp(albedo_tint, vec3<f32>(0.15, 0.35, 0.42), vec3<f32>(0.25, 0.50, 0.58));
    return scatter * e_sun * (phase * 0.85 * scale) * acc;
}
