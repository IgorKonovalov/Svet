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
