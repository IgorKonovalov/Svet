// World-meter camera-frustum 3D froxel scattering pass (`froxel_scatter`, ADR-0133, Plan 0180).
//
// Group 2 bindings (`froxel_u` at binding 3 is declared by `froxel_integrate.wgsl`):
//   3  uniform                         froxel_u            FroxelUniform (grid + 32 MediaVolumes)
//   4  uniform                         froxel_sky_e        E_sky (array<vec4<f32>, 6>)
//   5  texture_2d<f32>                 froxel_ms_lut       sky multiscatter LUT
//   6  texture_2d<f32>                 froxel_depth_in     (tile_max_t_m, prev_center_t_m)
//   7  texture_3d<f32>                 scatter_prev_in     previous scatter_hist (rgba16float)
//   8  texture_storage_3d<rgba16float> scatter_out         current scatter_hist (rgba16float)
//
// Compiled after `common.wgsl`, `mirror.wgsl`, `lod_origin_camera.wgsl`, `walk.wgsl`,
// `sky_atmosphere.wgsl`, `sky.wgsl` and `froxel_integrate.wgsl`. All scattered/emitted radiance
// stored in `scatter_hist` is pre-exposed (`* exposure_now()`, ADR-0033) and clamped to
// `[0, HDR_MAX]`.

@group(2) @binding(4) var<uniform> froxel_sky_e: array<vec4<f32>, 6>;
@group(2) @binding(5) var froxel_ms_lut: texture_2d<f32>;
@group(2) @binding(6) var froxel_depth_in: texture_2d<f32>;
@group(2) @binding(7) var scatter_prev_in: texture_3d<f32>;
@group(2) @binding(8) var scatter_out: texture_storage_3d<rgba16float, write>;

const MEDIA_SHAPE_MASK: u32 = 3u;
const MEDIA_SHAPE_BOX: u32 = 0u;
const MEDIA_SHAPE_SPHERE: u32 = 1u;
const MEDIA_SHAPE_PLUME: u32 = 2u;
const MEDIA_NO_SELF_SHADOW: u32 = 4u;

fn froxel_view_dir(v: View, uv: vec2<f32>) -> vec3<f32> {
    let hv = (v.tan_up + v.tan_down) * 0.5;
    let cv = (v.tan_up - v.tan_down) * 0.5;
    let nx = uv.x * v.unit_scale - v.unit_offset;
    let ny = uv.y * 2.0 - 1.0;
    return normalize(v.fwd + v.right * (nx * hv * v.aspect) - v.up * (ny * hv - cv));
}

fn froxel_point_in_window(w: vec3<f32>) -> bool {
    let bmin = vec3<f32>(params.window_min * 64);
    let bmax = vec3<f32>((params.window_min + params.window_size) * 64);
    return all(w >= bmin) && all(w < bmax);
}

fn froxel_point_outdoors(w: vec3<f32>) -> bool {
    if (froxel_point_in_window(w)) {
        return above_column(w);
    }
    if (far.levels == 0u) {
        return true;
    }
    let top = level_column_top(vec2<i32>(floor(w.xy)));
    return top == COLUMN_NONE_I || w.z >= f32(top) + 1.0;
}

fn froxel_hg_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let k = max(1.0 + g2 - 2.0 * g * cos_theta, 1e-4);
    return (1.0 - g2) / (4.0 * PI * k * sqrt(k));
}

// Interleaved Gradient Noise (Jimenez 2014 / Krupitskas volumetric-fog) with 8-stratum uniform
// temporal depth offset in `[0, 1)`, forming an exact 8-point slice quadrature over frames 0..7.
fn froxel_ign(gid: vec3<u32>, frame: u32) -> f32 {
    let px = vec2<f32>(
        f32(gid.x) + f32(gid.z & 7u) * 5.588238,
        f32(gid.y) + f32((gid.z >> 3u) & 7u) * 5.588238,
    );
    let spatial = fract(52.9829189 * fract(0.06711056 * px.x + 0.00583715 * px.y));
    return fract(spatial + f32(frame & 7u) * 0.125);
}

// Smooth 3D value noise in `[0, 1]` for local `MediaVolume` turbulence.
fn froxel_hash3(p: vec3<i32>) -> f32 {
    let ux = u32(p.x) * 73856093u;
    let uy = u32(p.y) * 19349663u;
    let uz = u32(p.z) * 83492791u;
    return f32(hash_u32(ux ^ uy ^ uz) >> 8u) / 16777216.0;
}

fn froxel_noise3(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = froxel_hash3(i);
    let n100 = froxel_hash3(i + vec3<i32>(1, 0, 0));
    let n010 = froxel_hash3(i + vec3<i32>(0, 1, 0));
    let n110 = froxel_hash3(i + vec3<i32>(1, 1, 0));
    let n001 = froxel_hash3(i + vec3<i32>(0, 0, 1));
    let n101 = froxel_hash3(i + vec3<i32>(1, 0, 1));
    let n011 = froxel_hash3(i + vec3<i32>(0, 1, 1));
    let n111 = froxel_hash3(i + vec3<i32>(1, 1, 1));
    let nx00 = mix(n000, n100, u.x);
    let nx10 = mix(n010, n110, u.x);
    let nx01 = mix(n001, n101, u.x);
    let nx11 = mix(n011, n111, u.x);
    let nxy0 = mix(nx00, nx10, u.y);
    let nxy1 = mix(nx01, nx11, u.y);
    return mix(nxy0, nxy1, u.z);
}

fn froxel_fbm3(p: vec3<f32>) -> f32 {
    return 0.65 * froxel_noise3(p) + 0.35 * froxel_noise3(p * 2.07 + vec3<f32>(17.3, -9.1, 5.7));
}

// Metric 8-tap column shadow check out to 1.2 km along `d_sun` past `p` (voxels).
fn froxel_far_sun_vis(p: vec3<f32>, d_sun: vec3<f32>, inv_vox_m: f32) -> f32 {
    if (d_sun.z <= 0.0) {
        return 0.0;
    }
    let dists_m = array<f32, 8>(3.2, 9.6, 22.4, 48.0, 102.4, 220.0, 520.0, 1200.0);
    for (var i = 0; i < 8; i++) {
        let q = p + d_sun * (dists_m[i] * inv_vox_m);
        let top = column_top_if_loaded(q);
        if (top != COLUMN_NONE_I && f32(top) + 1.0 > q.z) {
            return 0.0;
        }
    }
    return 1.0;
}

// Single shared `march` call site (`march_material = false`) so SPIR-V and LLVM IR compile the
// voxel walk once without inlining bit-plane material decoding per step (Plan 0173 Phase 2).
fn froxel_shadow_march(
    o: vec3<f32>,
    d: vec3<f32>,
    t_max: f32,
    coarse_start: f32,
    coarse_end: f32,
    brick_t: f32,
    use_sky_rule: bool,
) -> bool {
    march_material = false;
    coarse_span = vec2<f32>(coarse_start, coarse_end);
    brick_coarse_t = brick_t;
    sky_rule = use_sky_rule;
    let hit = march(o, d, t_max, false).found;
    sky_rule = false;
    brick_coarse_t = BIG;
    coarse_span = vec2<f32>(BIG, -BIG);
    march_material = true;
    return hit;
}

// Analytic self-shadow distance (in metres) from `w_m` toward unit direction `l_dir` inside `vol`.
fn froxel_volume_self_path_m(vol: MediaVolumeGpu, w_m: vec3<f32>, l_dir: vec3<f32>) -> f32 {
    if ((vol.flags & MEDIA_NO_SELF_SHADOW) != 0u || vol.density <= 0.0) {
        return 0.0;
    }
    let rel = w_m - vol.center_m;
    let shape = vol.flags & MEDIA_SHAPE_MASK;
    if (shape == MEDIA_SHAPE_SPHERE) {
        let r = vol.half_extents_m.x;
        let b = dot(rel, l_dir);
        let c = dot(rel, rel) - r * r;
        let disc = b * b - c;
        if (disc <= 0.0) {
            return 0.0;
        }
        return max(-b + sqrt(disc), 0.0);
    }
    let inv = select(vec3<f32>(1e6), 1.0 / l_dir, abs(l_dir) > vec3<f32>(1e-6));
    let t1 = (-vol.half_extents_m - rel) * inv;
    let t2 = (vol.half_extents_m - rel) * inv;
    let tmax = max(t1, t2);
    return max(min(min(tmax.x, tmax.y), tmax.z), 0.0);
}

// Evaluates envelope in `[0, 1]` of `vol` at physical position `w_m`.
fn froxel_volume_envelope(vol: MediaVolumeGpu, w_m: vec3<f32>, time_s: f32) -> f32 {
    let rel = w_m - vol.center_m;
    let falloff = max(vol.falloff_m, 1e-3);
    let shape = vol.flags & MEDIA_SHAPE_MASK;
    var env = 0.0;
    if (shape == MEDIA_SHAPE_SPHERE) {
        let r = vol.half_extents_m.x;
        let d2 = dot(rel, rel);
        if (d2 >= r * r || r <= 0.0) {
            return 0.0;
        }
        env = smoothstep(0.0, min(falloff, r), r - sqrt(d2));
    } else if (shape == MEDIA_SHAPE_PLUME) {
        let h = vol.half_extents_m.z;
        if (abs(rel.z) >= h || h <= 0.0) {
            return 0.0;
        }
        let r_xy = length(rel.xy / max(vol.half_extents_m.xy, vec2<f32>(1e-3)));
        if (r_xy >= 1.0) {
            return 0.0;
        }
        let rad_m = (1.0 - r_xy) * min(vol.half_extents_m.x, vol.half_extents_m.y);
        env = smoothstep(0.0, falloff, min(rad_m, h - abs(rel.z)));
    } else {
        let q = vol.half_extents_m - abs(rel);
        let min_q = min(q.x, min(q.y, q.z));
        if (min_q <= 0.0) {
            return 0.0;
        }
        let max_f = min(
            falloff,
            min(vol.half_extents_m.x, min(vol.half_extents_m.y, vol.half_extents_m.z)),
        );
        env = smoothstep(0.0, max(max_f, 1e-4), min_q);
    }
    if (env > 0.0 && vol.noise_amp > 0.0 && vol.noise_scale_m > 0.0) {
        let pn = (w_m - vol.velocity_m_s * time_s) / max(vol.noise_scale_m, 0.05);
        let n = froxel_fbm3(pn);
        env *= clamp(mix(1.0, 0.35 + 1.15 * n, vol.noise_amp), 0.0, 1.5);
    }
    return env;
}

// Sanitized `[0, HDR_MAX]` fetch from `scatter_prev_in` (`ADR-0076` NaN/Inf history guard).
fn froxel_prev_load(c: vec3<i32>) -> vec4<f32> {
    let raw = textureLoad(scatter_prev_in, c, 0);
    let rx = select(0.0, raw.x, raw.x >= 0.0);
    let ry = select(0.0, raw.y, raw.y >= 0.0);
    let rz = select(0.0, raw.z, raw.z >= 0.0);
    let rw = select(0.0, raw.w, raw.w >= 0.0);
    return clamp(vec4<f32>(rx, ry, rz, rw), vec4<f32>(0.0), vec4<f32>(HDR_MAX));
}

// Trilinear sample of `scatter_prev_in` at `prev_uv` in `[0, 1]^2` and continuous slice `prev_s`
// in `[0, D]`.
fn froxel_sample_prev(prev_uv: vec2<f32>, prev_s: f32, grid: vec3<u32>) -> vec4<f32> {
    let p = vec3<f32>(
        prev_uv.x * f32(grid.x) - 0.5,
        prev_uv.y * f32(grid.y) - 0.5,
        prev_s - 0.5,
    );
    let base = vec3<i32>(floor(p));
    let f = p - vec3<f32>(base);
    let hi = vec3<i32>(grid) - vec3<i32>(1);
    var acc = vec4<f32>(0.0);
    for (var dz = 0; dz < 2; dz++) {
        let wz = select(1.0 - f.z, f.z, dz == 1);
        for (var dy = 0; dy < 2; dy++) {
            let wy = select(1.0 - f.y, f.y, dy == 1);
            for (var dx = 0; dx < 2; dx++) {
                let wx = select(1.0 - f.x, f.x, dx == 1);
                let q = clamp(base + vec3<i32>(dx, dy, dz), vec3<i32>(0), hi);
                acc += (wx * wy * wz) * froxel_prev_load(q);
            }
        }
    }
    return acc;
}

// Blends current pre-exposed scatter `curr` with `scatter_prev_in` via `params.prev_views[0]`,
// rejecting out-of-frustum reprojections, disoccluded slices behind `prev_center_t_m`, and
// frames invalidated by sky/light/volume/edit jumps (`tune_params.z == 0`).
fn froxel_temporal_blend(
    gid: vec3<u32>,
    grid: vec3<u32>,
    w_center: vec3<f32>,
    t0_m: f32,
    t1_m: f32,
    vox_m: f32,
    prev_self_t_m: f32,
    curr: vec4<f32>,
) -> vec4<f32> {
    if (froxel_u.tune_params.z <= 0.5) {
        return curr;
    }
    let still = froxel_u.tune_params.w;
    let dz_m = max(t1_m - t0_m, 1e-3);
    let t_mid_m = 0.5 * (t0_m + t1_m);
    let ex_ratio = clamp(exposure_ratio(), 0.0, 64.0);

    if (still > 0.5) {
        if (t_mid_m > prev_self_t_m + 1.5 * dz_m) {
            return curr;
        }
        var hist = froxel_prev_load(vec3<i32>(gid));
        hist = vec4<f32>(
            clamp(hist.xyz * ex_ratio, vec3<f32>(0.0), vec3<f32>(HDR_MAX)),
            hist.w,
        );
        var w_new = 1.0 / (still + 1.0);
        var sample_c = curr;
        if (still > 7.5) {
            w_new = 0.008;
            // Clamp single-stratum depth-jitter outliers on converged static views below 0.5 f16
            // ULP after blending (`0.008 * 0.05 < 2^-11`) while letting smooth 3D wisp drift pass.
            let lo = hist * vec4<f32>(0.95, 0.95, 0.95, 0.95);
            let hi = hist * vec4<f32>(1.05, 1.05, 1.05, 1.05) + vec4<f32>(1e-5);
            sample_c = clamp(curr, lo, hi);
        }
        return clamp(mix(hist, sample_c, w_new), vec4<f32>(0.0), vec4<f32>(HDR_MAX));
    }

    let pv = params.prev_views[0];
    let p_rel = w_center - pv.origin;
    let pz = dot(p_rel, pv.fwd);
    if (pz <= 1e-4) {
        return curr;
    }
    let px_tan = dot(p_rel, pv.right) / pz;
    let py_tan = dot(p_rel, pv.up) / pz;
    let pu = (px_tan + pv.tan_left) / max(pv.tan_left + pv.tan_right, 1e-6);
    let pw = (pv.tan_up - py_tan) / max(pv.tan_up + pv.tan_down, 1e-6);
    if (pu < 0.0 || pu > 1.0 || pw < 0.0 || pw > 1.0) {
        return curr;
    }
    let prev_dist_m = length(p_rel) * vox_m;
    let prev_s = froxel_slice_at(prev_dist_m, grid.z);
    if (prev_s < 0.0 || prev_s > f32(grid.z)) {
        return curr;
    }
    let prev_xy = clamp(
        vec2<i32>(floor(vec2<f32>(pu, pw) * vec2<f32>(grid.xy))),
        vec2<i32>(0),
        vec2<i32>(grid.xy) - vec2<i32>(1),
    );
    let prev_surface_m = textureLoad(froxel_depth_in, prev_xy, 0).y;
    if (prev_dist_m > prev_surface_m + 1.5 * dz_m) {
        return curr;
    }
    var hist = froxel_sample_prev(vec2<f32>(pu, pw), prev_s, grid);
    hist = vec4<f32>(
        clamp(hist.xyz * ex_ratio, vec3<f32>(0.0), vec3<f32>(HDR_MAX)),
        hist.w,
    );
    return clamp(mix(curr, hist, 0.85), vec4<f32>(0.0), vec4<f32>(HDR_MAX));
}

@compute @workgroup_size(4, 4, 4)
fn froxel_scatter(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (far.levels > 3u) {
        return;
    }
    let grid = froxel_u.grid_count.xyz;
    if (any(gid >= grid)) {
        return;
    }
    let vox_m = froxel_voxel_m();
    let inv_vox_m = 1.0 / vox_m;
    let s0 = f32(gid.z);
    let s1 = f32(gid.z + 1u);
    let t0_m = froxel_z_at(s0, grid.z);
    let t1_m = froxel_z_at(s1, grid.z);
    let depth_bounds = textureLoad(froxel_depth_in, vec2<i32>(gid.xy), 0).xy;
    let tile_max_t_m = depth_bounds.x;
    if (t0_m >= tile_max_t_m) {
        textureStore(scatter_out, vec3<i32>(gid), vec4<f32>(0.0));
        return;
    }

    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(grid.xy);
    let view0 = params.views[0];
    let d = froxel_view_dir(view0, uv);
    let t_center_m = froxel_z_at(s0 + 0.5, grid.z);
    let w_center = view0.origin + d * (t_center_m * inv_vox_m);

    let slice_end_m = min(t1_m, tile_max_t_m);
    let jitter = select(0.5, froxel_ign(gid, params.frame), (params.history & 4u) != 0u);
    let t_sample_m = t0_m + jitter * max(slice_end_m - t0_m - 1e-3, 0.0);
    let w = view0.origin + d * (t_sample_m * inv_vox_m);
    if (froxel_point_in_window(w) && mirror_solid_at(vec3<i32>(floor(w)))) {
        let out_solid = froxel_temporal_blend(
            gid,
            grid,
            w_center,
            t0_m,
            t1_m,
            vox_m,
            depth_bounds.y,
            vec4<f32>(0.0),
        );
        textureStore(scatter_out, vec3<i32>(gid), out_solid);
        return;
    }

    let w_m = w * vox_m;
    let time_s = froxel_u.env_params.x;
    let vol_count = min(froxel_u.grid_count.w, 32u);
    let outdoors = froxel_point_outdoors(w);
    let has_sky = sky_on();
    let sky_aerial_on = has_sky
        && (sky.flags & SKY_AERIAL) != 0u
        && (sky.flags & SKY_AERIAL_BRUTE) == 0u;
    let has_key = has_sky && (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.0;

    // 1. Local game-writable `MediaVolume` density, scattering albedo, phase g and emission.
    var vol_sigma_t = 0.0;
    var vol_sigma_s = vec3<f32>(0.0);
    var vol_g_sum = 0.0;
    var vol_emission = vec3<f32>(0.0);
    var vol_sun_self_tau = 0.0;
    for (var i = 0u; i < vol_count; i++) {
        let vol = froxel_u.volumes[i];
        if (vol.density <= 0.0 && all(vol.emission <= vec3<f32>(0.0))) {
            continue;
        }
        let env = froxel_volume_envelope(vol, w_m, time_s);
        if (env <= 0.0) {
            continue;
        }
        let sig_t = vol.density * env;
        vol_sigma_t += sig_t;
        vol_sigma_s += vol.albedo * sig_t;
        vol_g_sum += vol.phase_g * sig_t;
        vol_emission += vol.emission * env;
        if (has_key && sig_t > 0.0) {
            vol_sun_self_tau += 0.35 * vol.density * froxel_volume_self_path_m(vol, w_m, sky.key_dir);
        }
    }

    // 2. Sky-driven near direct atmospheric scatter, indoor sunbeam dust and near mist sun term,
    // plus ambient air medium available to scatter ADR-0044 analytic lights.
    var sky_direct_per_vis = vec3<f32>(0.0);
    var env_light_sigma_s = vec3<f32>(0.0);
    var env_light_g = 0.45;
    if (sky_aerial_on) {
        let h_m = sky_altitude(w);
        if (!outdoors) {
            env_light_sigma_s = vec3<f32>(0.0020 * max(froxel_u.env_params.z, 0.0));
            env_light_g = 0.45;
        } else if (sky.mist.x > 0.0) {
            let above_m = max(h_m - sky.mist.z, 0.0);
            let mist_sig = sky.mist.x * exp(-above_m / sky.mist.y);
            env_light_sigma_s = vec3<f32>(mist_sig);
            env_light_g = sky.mist.w;
        }
        if (has_key) {
            let h_km = max(h_m, 0.0) * 0.001;
            let r_km = sky.bottom_radius + h_km;
            let p_planet = vec3<f32>(0.0, 0.0, r_km);
            var m = medium_at(h_km);
            m.extinction += (sky.haze - 1.0) * sky.mie_extinction * exp(-h_km / sky.mie_scale_height);
            m.mie *= sky.haze;
            // `medium_at` and `body_scatter_split` return scatter per km; `* 0.001` converts to m^-1.
            let ks = body_scatter_split(
                sky_transmittance_lut,
                froxel_ms_lut,
                p_planet,
                r_km,
                d,
                sky.key_dir,
                sky.key_e,
                m,
            );
            sky_direct_per_vis += ks.direct * 0.001;

            let cos_sun = dot(d, sky.key_dir);
            let sun_tr = transmittance(max(h_m, 0.0), sky.key_dir.z);
            if (!outdoors) {
                let dust_phase = mix(1.0 / (4.0 * PI), froxel_hg_phase(cos_sun, 0.55), 0.70);
                let dust_elev = smoothstep(0.02, 0.22, sky.key_dir.z);
                let dust_sigma = 0.0014 * max(froxel_u.env_params.z, 0.0) * dust_elev;
                sky_direct_per_vis += sky.key_e * sun_tr * (dust_phase * dust_sigma);
            } else if (sky.mist.x > 0.0) {
                let above_m = max(h_m - sky.mist.z, 0.0);
                let mist_sig = sky.mist.x * exp(-above_m / sky.mist.y);
                if (mist_sig > 1e-6) {
                    let mist_phase = froxel_hg_phase(cos_sun, sky.mist.w);
                    let slant = exp(-mist_depth(max(h_m, sky.mist.z), sky.key_dir.z, MIST_FAR_M));
                    sky_direct_per_vis += sky.key_e * sun_tr * (mist_phase * slant * mist_sig);
                }
            }
        }
    }

    // Zero-density fast-skip: zero shadow walks in clear caves and unlit empty air.
    let has_vol_scatter = any(vol_sigma_s > vec3<f32>(0.0));
    let has_env_light_scatter = lights.count > 0u && any(env_light_sigma_s > vec3<f32>(0.0));
    let has_sky_scatter = any(sky_direct_per_vis > vec3<f32>(0.0));
    if (vol_sigma_t <= 0.0
        && !has_vol_scatter
        && !has_env_light_scatter
        && !has_sky_scatter
        && all(vol_emission <= vec3<f32>(0.0))) {
        let out_empty = froxel_temporal_blend(
            gid,
            grid,
            w_center,
            t0_m,
            t1_m,
            vox_m,
            depth_bounds.y,
            vec4<f32>(0.0),
        );
        textureStore(scatter_out, vec3<i32>(gid), out_empty);
        return;
    }

    var s_abs = vol_emission;
    if (has_vol_scatter && has_sky && outdoors) {
        s_abs += vol_sigma_s * (froxel_sky_e[5].xyz / PI);
    }

    // 3. Unified direct-ray loop (ray 0 = sun + stained-glass T(L) when active, rays 1..=count =
    // in-reach ADR-0044 analytic lights): one runtime-bounded `while` loop with a single
    // `froxel_shadow_march` call site keeps SPIR-V and LLVM/Vulkan driver builds small and fast.
    let g_vol = vol_g_sum / max(vol_sigma_t, 1e-6);
    let in_win = froxel_point_in_window(w);
    let run_sun = has_key && (has_vol_scatter || has_sky_scatter);
    let run_lights = has_vol_scatter || has_env_light_scatter;
    let total_rays = 1u + select(0u, lights.count, run_lights);
    let soft_core_vox = 0.22 * inv_vox_m;
    let soft_core2 = soft_core_vox * soft_core_vox;
    var ray_i = select(1u, 0u, run_sun);
    while (ray_i < total_rays) {
        let is_sun = ray_i == 0u;
        let li_idx = ray_i - 1u;
        ray_i += 1u;

        var ray_dir = sky.key_dir;
        var t_max = BIG;
        var c_start = 16.0 * inv_vox_m;
        var c_end = BIG;
        var b_t = 24.0 * inv_vox_m;
        var need_walk = false;
        var atten = 0.0;
        var li_color = vec3<f32>(0.0);
        var dist_vox = 0.0;

        if (is_sun) {
            need_walk = in_win;
        } else {
            if (li_idx >= MAX_LIGHTS) {
                break;
            }
            let li = lights.l[li_idx];
            if ((li.flags & LIGHT_ON) == 0u || li.intensity <= 0.0) {
                continue;
            }
            let to_l = li.pos - w;
            let dist2 = dot(to_l, to_l);
            let win = light_window(li, dist2);
            if (win <= 0.0) {
                continue;
            }
            let inv_dist = inverseSqrt(max(dist2, 1e-6));
            ray_dir = to_l * inv_dist;
            let cone = light_cone(li, ray_dir);
            if (cone <= 0.0) {
                continue;
            }
            var lamp_fade = 1.0;
            if (lights.lamp != 0u && li_idx == 0u) {
                lamp_fade = smoothstep(0.55, 2.0, t_sample_m);
                if (lamp_fade <= 0.0) {
                    continue;
                }
            }
            atten = (PI * li.intensity * cone * win * lamp_fade) / (dist2 + soft_core2);
            li_color = li.color;
            let c_peak = max(li_color.x, max(li_color.y, li_color.z));
            if (atten * c_peak <= 1e-5) {
                continue;
            }
            dist_vox = dist2 * inv_dist;
            if ((li.flags & LIGHT_SHADOWS) != 0u && dist_vox > 0.35 && in_win) {
                need_walk = true;
                t_max = max(dist_vox - 0.25, 0.0);
                c_start = 8.0 * inv_vox_m;
                c_end = max(t_max - 0.35, 0.0);
                b_t = 16.0 * inv_vox_m;
            }
        }

        var blocked = false;
        if (need_walk) {
            blocked = froxel_shadow_march(w, ray_dir, t_max, c_start, c_end, b_t, is_sun);
        }

        if (is_sun) {
            if (blocked) {
                continue;
            }
            var vis = vec3<f32>(1.0);
            if (need_walk) {
                let saw_g = walk.saw_glass;
                let end_w = march_end;
                let end0 = max(dot(end_w - w, ray_dir), 0.0);
                if (froxel_far_sun_vis(end_w, ray_dir, inv_vox_m) <= 0.0) {
                    continue;
                }
                if (saw_g && params.translucent_layers > 0u) {
                    vis = clamp(
                        translucent_transmit(w, ray_dir, end0),
                        vec3<f32>(0.0),
                        vec3<f32>(1.0),
                    );
                }
            } else if (froxel_far_sun_vis(w, ray_dir, inv_vox_m) <= 0.0) {
                continue;
            }
            if (any(vis > vec3<f32>(0.0))) {
                if (has_sky_scatter) {
                    let peak = max(vis.x, max(vis.y, vis.z));
                    let trough = min(vis.x, min(vis.y, vis.z));
                    let chroma = clamp((peak - trough) / max(peak, 1e-4), 0.0, 1.0);
                    let glass_boost = 1.0 + 0.35 * chroma;
                    let shaft_vis = select(
                        mix(vec3<f32>(luminance(vis)), vis, 0.80) * glass_boost,
                        vis,
                        outdoors,
                    );
                    s_abs += sky_direct_per_vis * shaft_vis;
                }
                if (has_vol_scatter) {
                    let ph = froxel_hg_phase(dot(d, ray_dir), g_vol);
                    let h_m = max(sky_altitude(w), 0.0);
                    let self_tr = exp(-min(vol_sun_self_tau, 8.0));
                    s_abs += vol_sigma_s * sky.key_e * transmittance(h_m, ray_dir.z) * vis * (ph * self_tr);
                }
            }
        } else if (!blocked) {
            let cos_l = dot(d, ray_dir);
            let e_light = li_color * atten;
            if (has_vol_scatter) {
                let self_tr = exp(-min(0.35 * vol_sigma_t * min(dist_vox * vox_m, 2.5), 6.0));
                s_abs += vol_sigma_s * e_light * (froxel_hg_phase(cos_l, g_vol) * self_tr);
            }
            if (has_env_light_scatter) {
                s_abs += env_light_sigma_s * e_light * froxel_hg_phase(cos_l, env_light_g);
            }
        }
    }

    let ex = exposure_now();
    let curr = vec4<f32>(
        clamp(s_abs * ex, vec3<f32>(0.0), vec3<f32>(HDR_MAX)),
        clamp(vol_sigma_t, 0.0, HDR_MAX),
    );
    let out_val = froxel_temporal_blend(
        gid,
        grid,
        w_center,
        t0_m,
        t1_m,
        vox_m,
        depth_bounds.y,
        curr,
    );
    textureStore(scatter_out, vec3<i32>(gid), out_val);
}
