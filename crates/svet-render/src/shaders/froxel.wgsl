// World-meter camera-frustum 3D froxel scattering pass (`froxel_scatter`, ADR-0133, Plan 0180).
//
// Group 2 bindings (`froxel_u` at binding 3 is declared by `froxel_integrate.wgsl`):
//   3  uniform                         froxel_u            FroxelUniform (grid + 32 MediaVolumes)
//   4  uniform                         froxel_sky_e        E_sky (array<vec4<f32>, 6>)
//   5  texture_2d<f32>                 froxel_ms_lut       sky multiscatter LUT
//   6  texture_2d<f32>                 froxel_depth_in     (tile_max_t_m, prev_tile_max_t_m)
//   7  texture_3d<f32>                 scatter_prev_in     previous scatter_hist (rgba16float)
//   8  texture_storage_3d<rgba16float> scatter_out         current scatter_hist (rgba16float)
//
// Compiled after `common.wgsl`, `mirror.wgsl`, `lod_origin_camera.wgsl`, `walk.wgsl`,
// `sky_atmosphere.wgsl`, `sky.wgsl`, `froxel_integrate.wgsl` and `froxel_common.wgsl`. All
// scattered/emitted radiance stored in `scatter_hist` is pre-exposed (`* exposure_now()`,
// ADR-0033) and clamped to `[0, HDR_MAX]`.

@group(1) @binding(1) var cloud_bsm_in: texture_2d<f32>;
@group(2) @binding(4) var<uniform> froxel_sky_e: array<vec4<f32>, 6>;
@group(2) @binding(5) var froxel_ms_lut: texture_2d<f32>;
@group(2) @binding(6) var froxel_depth_in: texture_2d<f32>;
@group(2) @binding(7) var scatter_prev_in: texture_3d<f32>;
@group(2) @binding(8) var scatter_out: texture_storage_3d<rgba16float, write>;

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
// rejecting out-of-frustum reprojections, disoccluded slices behind `prev_tile_max_t_m`, local
// `D+0` edit-cone froxels (`min_edit_age == 0u`), and frames invalidated by sky/light/volume
// jumps (`tune_params.z == 0`).
fn froxel_temporal_blend(
    gid: vec3<u32>,
    grid: vec3<u32>,
    w_center: vec3<f32>,
    t0_m: f32,
    t1_m: f32,
    vox_m: f32,
    prev_self_t_m: f32,
    curr: vec4<f32>,
    anim_rate: f32,
    has_anim_env: bool,
    eff_still: f32,
    min_edit_age: u32,
) -> vec4<f32> {
    if (froxel_u.tune_params.z <= 0.5 || min_edit_age == 0u) {
        return curr;
    }
    let still = eff_still;
    let dz_m = max(t1_m - t0_m, 1e-3);
    let t_mid_m = 0.5 * (t0_m + t1_m);
    let en = exposure_now();
    let ep = max(exposure_state.previous, 1e-6);
    let same_ex = abs(en - ep) <= 1e-5 * max(en, 1.0);
    let ex_ratio = select(clamp(en / ep, 0.0, 64.0), 1.0, same_ex);

    if (still > 0.5) {
        if (t_mid_m > prev_self_t_m + 1.5 * dz_m) {
            return curr;
        }
        let prev_raw = froxel_prev_load(vec3<i32>(gid));
        var hist = prev_raw;
        if (!same_ex) {
            hist = vec4<f32>(
                clamp(prev_raw.xyz * ex_ratio, vec3<f32>(0.0), vec3<f32>(HDR_MAX)),
                prev_raw.w,
            );
        }
        if (still > 7.5) {
            let dt_s = max(froxel_u.env_params.y, 0.0);
            var w_drift = 0.0;
            if (anim_rate > 0.0) {
                let is_plume = anim_rate > 0.9 && anim_rate <= 3.0;
                let eff_rate = select(anim_rate, anim_rate * 3.5, is_plume);
                let cap = select(select(0.45, 0.65, anim_rate > 3.0), 0.10, is_plume);
                w_drift = clamp(dt_s * eff_rate, 0.0, cap);
            } else if (has_anim_env) {
                w_drift = clamp(dt_s * 0.25, 0.0, 0.35);
            }
            if (w_drift <= 0.0) {
                return hist;
            }
            return clamp(mix(hist, curr, w_drift), vec4<f32>(0.0), vec4<f32>(HDR_MAX));
        }
        let w_new = 1.0 / (still + 1.0);
        return clamp(mix(hist, curr, w_new), vec4<f32>(0.0), vec4<f32>(HDR_MAX));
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
    let is_plume = anim_rate > 0.9 && anim_rate <= 3.0;
    let hist_w = select(select(0.85, 0.90, is_plume), 0.55, anim_rate > 3.0);
    return clamp(mix(curr, hist, hist_w), vec4<f32>(0.0), vec4<f32>(HDR_MAX));
}

@compute @workgroup_size(4, 4, 4)
fn froxel_scatter(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (far.levels > 5u) {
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
    let cell_xy_m = t_center_m * (view0.tan_up + view0.tan_down) / max(f32(grid.y), 1.0);
    let froxel_cell_m = max(max(t1_m - t0_m, cell_xy_m), 0.05);
    let has_sky = sky_on();
    let sky_aerial_on = has_sky
        && (sky.flags & SKY_AERIAL) != 0u
        && (sky.flags & SKY_AERIAL_BRUTE) == 0u;
    let has_key = has_sky && (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.0;
    let lat_pad_vox = 0.5 * (cell_xy_m * inv_vox_m) + 1.5;
    let cone_pad_vox = 0.5 * (froxel_cell_m * inv_vox_m) + 1.5;
    let min_edit_age = froxel_edit_min_age(
        view0.origin,
        d,
        w_center,
        t0_m * inv_vox_m,
        t1_m * inv_vox_m,
        lat_pad_vox,
        cone_pad_vox,
        has_key,
    );
    let global_still = froxel_u.tune_params.w;
    let eff_still = select(0.0, min(global_still, f32(min_edit_age)), global_still > 0.5);

    let slice_end_m = min(t1_m, tile_max_t_m);
    let ign_frame = select(params.frame, froxel_u.edit_count.y, eff_still > 7.5);
    let jitter = select(0.5, froxel_ign(gid, ign_frame), (params.history & 4u) != 0u);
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
            0.0,
            false,
            eff_still,
            min_edit_age,
        );
        textureStore(scatter_out, vec3<i32>(gid), out_solid);
        return;
    }

    let w_m = w * vox_m;
    let w_center_m = w_center * vox_m;
    let time_s = froxel_u.env_params.x;
    let vol_count = min(froxel_u.grid_count.w, 32u);
    let outdoors = froxel_point_outdoors(w, inv_vox_m);

    // 1. Local game-writable `MediaVolume` density, scattering albedo, phase g and emission.
    var vol_sigma_t = 0.0;
    var vol_sigma_s = vec3<f32>(0.0);
    var vol_light_sigma_s = vec3<f32>(0.0);
    var vol_ambient_sigma_s = vec3<f32>(0.0);
    var vol_g_sum = 0.0;
    var vol_emission = vec3<f32>(0.0);
    var vol_sun_self_tau = 0.0;
    var vol_anim_rate = 0.0;
    for (var i = 0u; i < vol_count; i++) {
        let c_m = froxel_u.volumes[i].center_m;
        let he_m = froxel_u.volumes[i].half_extents_m;
        if (abs(w_m.z - c_m.z) >= he_m.z || he_m.z <= 0.0) {
            continue;
        }
        let vel_xy = abs(froxel_u.volumes[i].velocity_m_s.xy);
        if (any(abs(w_m.xy - c_m.xy) >= max(he_m.xy, vec2<f32>(0.05)) * 5.8 + vel_xy * 5.0)) {
            continue;
        }
        let vol = froxel_u.volumes[i];
        let is_thermal = (vol.flags & MEDIA_SHAPE_MASK) == MEDIA_SHAPE_PLUME
            && (vol.flags & MEDIA_THERMAL_BLACKBODY) != 0u;
        if (is_thermal) {
            if (vol.density <= 0.0 && all(vol.emission <= vec3<f32>(0.0))) {
                continue;
            }
            let ts = froxel_eval_thermal_plume(
                vol, w_m, time_s, vox_m, inv_vox_m, froxel_cell_m, has_key,
            );
            if (ts.sigma_t <= 0.0 && all(ts.emission <= vec3<f32>(0.0))) {
                continue;
            }
            if (vol.noise_amp > 0.0 && (any(vol.velocity_m_s != vec3<f32>(0.0)) || vol.therm_params.z > 0.0)) {
                vol_anim_rate = max(vol_anim_rate, 1.4);
            }
            let sig_s = vol.albedo * ts.sigma_t;
            vol_sigma_t += ts.sigma_t;
            vol_sigma_s += sig_s;
            vol_light_sigma_s += sig_s * ts.light_scale;
            vol_ambient_sigma_s += sig_s * 0.10;
            vol_g_sum += vol.phase_g * ts.sigma_t;
            vol_emission += ts.emission;
            vol_sun_self_tau += ts.sun_self_tau;
            continue;
        }
        if (vol.density <= 0.0 && all(vol.emission <= vec3<f32>(0.0))) {
            continue;
        }
        let env = froxel_volume_envelope(vol, w_m, time_s);
        if (env <= 0.0) {
            continue;
        }
        if (vol.noise_amp > 0.0 && any(vol.velocity_m_s != vec3<f32>(0.0))) {
            vol_anim_rate = max(vol_anim_rate, 0.8);
        }
        let sig_t = vol.density * env;
        let sig_s = vol.albedo * sig_t;
        vol_sigma_t += sig_t;
        vol_sigma_s += sig_s;
        vol_light_sigma_s += sig_s;
        vol_ambient_sigma_s += sig_s;
        vol_g_sum += vol.phase_g * sig_t;
        vol_emission += vol.emission * env;
        if (has_key && sig_t > 0.0) {
            vol_sun_self_tau += 0.35 * vol.density * froxel_volume_self_path_m(vol, w_m, sky.key_dir);
        }
    }

    // 2. Sky-driven near direct atmospheric scatter, drifting 3D indoor dust wisps (`!outdoors`),
    // and height-and-hollow outdoor valley fog (`outdoors && sky.mist.x > 0`), tinted by the
    // Rayleigh/Mie scattering balance (`tune_params.x` + `sky.haze`).
    var total_sigma_t = vol_sigma_t;
    var sky_direct_per_vis = vec3<f32>(0.0);
    var mist_ambient = vec3<f32>(0.0);
    var env_light_sigma_s = vec3<f32>(0.0);
    var env_light_g = 0.45;
    if (sky_aerial_on) {
        let h_m = sky_altitude(w);
        let eff_sky_haze = weather_effective_sky_haze(sky.haze);
        let rm_share = clamp(
            0.5 * froxel_u.tune_params.x
                + 0.30 / (1.0 + 0.06 * max(eff_sky_haze - 1.0, 0.0)),
            0.0,
            0.75,
        );
        let rayleigh_blue = vec3<f32>(0.74, 0.98, 1.42);
        let ambient_tint = mix(vec3<f32>(1.0), rayleigh_blue, rm_share);

        var mist_sig = 0.0;
        if (outdoors && sky.mist.x > 0.0) {
            let above_m = max(h_m - sky.mist.z, 0.0);
            let base_mist = sky.mist.x * exp(-above_m / sky.mist.y);
            if (base_mist > 1e-6) {
                let top_here = column_top_if_loaded(w);
                let relief = froxel_hollow_relief_m(w, top_here, vox_m, inv_vox_m);
                let enclosure_m = relief.x;
                let drop_m = relief.y;
                let hollow_ref_m = max(froxel_u.tune_params.y, 4.0);
                let hollow_t = clamp(enclosure_m / hollow_ref_m, 0.0, 1.6);
                let drain = 1.0 / (1.0 + 0.95 * clamp(drop_m / 8.0, 0.0, 1.2));
                var ground_hug = 1.0;
                if (enclosure_m > 1.5 && top_here != COLUMN_NONE_I) {
                    let agl_m = max((w.z - f32(top_here + 1)) * vox_m, 0.0);
                    ground_hug += 0.35 * exp(-agl_m / 5.0);
                }
                let undul = 0.86
                    + 0.28 * froxel_noise3((w_center_m - vec3<f32>(0.05, 0.03, 0.0) * time_s) / 9.5);
                let valley_mul = mix(
                    1.0,
                    (0.78 * drain + 1.65 * hollow_t) * ground_hug * undul,
                    clamp(froxel_u.env_params.w, 0.0, 2.0),
                );
                mist_sig = base_mist * valley_mul;
                total_sigma_t += mist_sig;
                mist_ambient = mist_sig * ambient_tint * (0.60 * froxel_sky_e[5].xyz * (1.0 / PI));
                env_light_sigma_s = mist_sig * ambient_tint;
                env_light_g = sky.mist.w;
            }
        }

        if (has_key) {
            let h_km = max(h_m, 0.0) * 0.001;
            let r_km = sky.bottom_radius + h_km;
            let p_planet = vec3<f32>(0.0, 0.0, r_km);
            var m = medium_at(h_km);
            m.extinction += (eff_sky_haze - 1.0) * sky.mie_extinction * exp(-h_km / sky.mie_scale_height);
            m.mie *= eff_sky_haze;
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
            let sun_tint = mix(ambient_tint, vec3<f32>(1.04, 1.00, 0.94), clamp(cos_sun, 0.0, 1.0) * 0.65);
            if (!outdoors) {
                let dust_phase = mix(1.0 / (4.0 * PI), froxel_hg_phase(cos_sun, 0.55), 0.70);
                let dust_elev = smoothstep(0.02, 0.22, sky.key_dir.z);
                let wisp = froxel_indoor_wisp(w_center_m, time_s);
                let dust_sigma = 0.0015 * max(froxel_u.env_params.z, 0.0) * dust_elev * wisp;
                sky_direct_per_vis += sky.key_e * sun_tr * sun_tint * (dust_phase * dust_sigma);
            } else if (mist_sig > 1e-6) {
                let mist_phase = froxel_hg_phase(cos_sun, sky.mist.w);
                let slant = exp(-mist_depth(max(h_m, sky.mist.z), sky.key_dir.z, MIST_FAR_M));
                sky_direct_per_vis += sky.key_e * sun_tr * sun_tint * (mist_phase * slant * mist_sig);
            }
        }
    }

    // 2b. Weather Koschmieder humidity haze (`ADR-0031`, `150 m` range floor at `haze = 1.0`).
    let w_haze_sig = weather_haze_sigma_m();
    if (outdoors && w_haze_sig > 0.0) {
        total_sigma_t += w_haze_sig;
        if (has_sky) {
            mist_ambient += w_haze_sig * (0.60 * froxel_sky_e[5].xyz * (1.0 / PI));
            if (has_key) {
                let h_m = sky_altitude(w);
                let cos_sun = dot(d, sky.key_dir);
                let sun_tr = transmittance(max(h_m, 0.0), sky.key_dir.z);
                let w_phase = froxel_hg_phase(cos_sun, 0.62);
                sky_direct_per_vis += sky.key_e * sun_tr * (w_phase * w_haze_sig * 0.28);
            }
        }
    }

    // Zero-density fast-skip: zero shadow walks in clear caves, closed unlit rooms and empty air.
    let has_vol_scatter = any(vol_sigma_s > vec3<f32>(0.0));
    let has_env_light_scatter = lights.count > 0u && any(env_light_sigma_s > vec3<f32>(0.0));
    let has_sky_scatter = any(sky_direct_per_vis > vec3<f32>(0.0));
    let has_mist_ambient = any(mist_ambient > vec3<f32>(0.0));
    if (total_sigma_t <= 0.0
        && !has_vol_scatter
        && !has_env_light_scatter
        && !has_sky_scatter
        && !has_mist_ambient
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
            0.0,
            false,
            eff_still,
            min_edit_age,
        );
        textureStore(scatter_out, vec3<i32>(gid), out_empty);
        return;
    }

    let has_anim_env = !has_vol_scatter
        && sky_aerial_on
        && has_key
        && !outdoors
        && froxel_u.env_params.z > 0.0;
    // Once 8 IGN strata have converged at rest (`eff_still > 7.5`) outside any decaying edit cone
    // or disocclusion, froxels without active convection (`w_drift == 0`) preserve `hist`
    // identically without re-marching shadows (`Plan 0218` Phase 2).
    if (froxel_u.tune_params.z > 0.5
        && min_edit_age > 0u
        && eff_still > 7.5
        && 0.5 * (t0_m + t1_m) <= depth_bounds.y + 1.5 * max(t1_m - t0_m, 1e-3)
        && (max(froxel_u.env_params.y, 0.0) <= 0.0 || (vol_anim_rate <= 0.0 && !has_anim_env))) {
        let out_rest = froxel_temporal_blend(
            gid,
            grid,
            w_center,
            t0_m,
            t1_m,
            vox_m,
            depth_bounds.y,
            vec4<f32>(0.0),
            0.0,
            false,
            eff_still,
            min_edit_age,
        );
        textureStore(scatter_out, vec3<i32>(gid), out_rest);
        return;
    }

    var s_abs = vol_emission + mist_ambient;
    if (has_vol_scatter && has_sky && outdoors) {
        s_abs += vol_ambient_sigma_s * (froxel_sky_e[5].xyz * (1.0 / PI));
    }

    // 3. Unified direct-ray loop (ray 0 = sun + stained-glass T(L) when active, rays 1..=count =
    // in-reach ADR-0044 analytic lights): one runtime-bounded `while` loop with a single
    // `froxel_shadow_march` call site keeps SPIR-V and LLVM/Vulkan driver builds small and fast.
    let g_vol = vol_g_sum / max(vol_sigma_t, 1e-6);
    let in_win = froxel_point_in_window(w);
    let scatter_peak = max(
        max(vol_light_sigma_s.x, max(vol_light_sigma_s.y, vol_light_sigma_s.z)),
        max(env_light_sigma_s.x, max(env_light_sigma_s.y, env_light_sigma_s.z)),
    );
    let slice_len_m = max(slice_end_m - t0_m, 0.05);
    let run_sun = has_key && (has_vol_scatter || has_sky_scatter);
    let run_lights = scatter_peak > 1e-6 && (has_vol_scatter || has_env_light_scatter);
    let total_rays = 1u + select(0u, lights.count, run_lights);
    let soft_core_vox = 0.22 * inv_vox_m;
    let soft_core2 = soft_core_vox * soft_core_vox;
    var ray_i = select(1u, 0u, run_sun);
    var sun_origin = w;
    var came_bridged = false;
    var came_p = vec3<f32>(0.0);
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

        var sun_exit_w = sun_origin;
        if (is_sun) {
            if (froxel_point_in_window(sun_origin)) {
                let t_exit = froxel_window_exit_t(sun_origin, ray_dir);
                if (outdoors && !came_bridged && froxel_sun_clears_window_mip5(sun_origin, ray_dir, t_exit)) {
                    sun_exit_w = sun_origin + ray_dir * t_exit;
                    need_walk = false;
                } else {
                    need_walk = true;
                }
            }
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
            let slice_contrib = atten * c_peak * scatter_peak * slice_len_m;
            if (slice_contrib <= 4e-4) {
                continue;
            }
            dist_vox = dist2 * inv_dist;
            if ((li.flags & LIGHT_SHADOWS) != 0u && dist_vox > 0.35 && in_win && slice_contrib > 2e-3) {
                need_walk = true;
                t_max = max(dist_vox - 0.25, 0.0);
                c_start = 8.0 * inv_vox_m;
                c_end = max(t_max - 0.35, 0.0);
                b_t = 16.0 * inv_vox_m;
            }
        }

        var blocked = false;
        if (need_walk) {
            let walk_o = select(w, sun_origin, is_sun);
            let hit = froxel_shadow_march(walk_o, ray_dir, t_max, c_start, c_end, b_t, is_sun);
            blocked = hit.found;
            // Thin lead-came bridging (Plan 0179 Phase 5): if a sun ray stops on a `<= 15 cm`
            // opaque lead came inside a glazed window brick (`TRANSLUCENT_BIT && !LIQUID_ONLY_BIT`),
            // step past the thin came and reuse the same `froxel_shadow_march` call site to verify
            // nothing outside (buttress, tower, eave) occludes the sun, then filter the window plane.
            if (blocked
                && is_sun
                && !came_bridged
                && params.translucent_layers > 0u
                && (walk.brick_entry & TRANSLUCENT_BIT) != 0u
                && (walk.brick_entry & LIQUID_ONLY_BIT) == 0u) {
                let p_hit = sun_origin + ray_dir * hit.t;
                let p_past = p_hit + ray_dir * (0.20 * inv_vox_m);
                if (!froxel_point_in_window(p_past)
                    || !mirror_solid_at(vec3<i32>(floor(p_past)))) {
                    came_bridged = true;
                    came_p = p_hit;
                    sun_origin = p_past;
                    ray_i -= 1u;
                    continue;
                }
            }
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
                let far_v = froxel_far_sun_vis(end_w, ray_dir, inv_vox_m);
                if (far_v <= 0.0) {
                    continue;
                }
                if ((saw_g || came_bridged) && params.translucent_layers > 0u) {
                    let parity = gid.x + gid.y + gid.z;
                    if (came_bridged) {
                        vis = froxel_filter_glass(
                            came_p,
                            ray_dir,
                            vec3<f32>(0.0),
                            false,
                            t_sample_m,
                            inv_vox_m,
                            parity,
                        ) * far_v;
                    } else {
                        let gt0 = translucent_transmit_dist(w, ray_dir, end0);
                        if (gt0.w >= 0.0) {
                            let p_glass = w + ray_dir * gt0.w;
                            vis = froxel_filter_glass(
                                p_glass,
                                ray_dir,
                                gt0.xyz,
                                true,
                                t_sample_m,
                                inv_vox_m,
                                parity,
                            ) * far_v;
                        } else {
                            vis = vec3<f32>(far_v);
                        }
                    }
                } else {
                    vis = vec3<f32>(far_v);
                }
            } else {
                let far_v = froxel_far_sun_vis(sun_exit_w, ray_dir, inv_vox_m);
                if (far_v <= 0.0) {
                    continue;
                }
                if (came_bridged && params.translucent_layers > 0u) {
                    vis = froxel_filter_glass(
                        came_p,
                        ray_dir,
                        vec3<f32>(0.0),
                        false,
                        t_sample_m,
                        inv_vox_m,
                        gid.x + gid.y + gid.z,
                    ) * far_v;
                } else {
                    vis = vec3<f32>(far_v);
                }
            }
            if (any(vis > vec3<f32>(0.0))) {
                if (clouds_bsm_active()) {
                    let p_frox_m = cloud_world_m_from_voxel(w, vox_m, clouds.bsm_right.w);
                    vis *= cloud_bsm_transmittance(cloud_bsm_in, p_frox_m);
                }
                if (has_sky_scatter) {
                    let peak = max(vis.x, max(vis.y, vis.z));
                    let trough = min(vis.x, min(vis.y, vis.z));
                    let chroma = clamp((peak - trough) / max(peak, 1e-4), 0.0, 1.0);
                    let glass_boost = 1.0 + 0.35 * chroma;
                    let shaft_vis = select(
                        mix(vec3<f32>(luminance(vis)), vis, 0.92) * glass_boost,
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
            if (any(vol_light_sigma_s > vec3<f32>(0.0))) {
                let self_tr = exp(-min(0.35 * vol_sigma_t * min(dist_vox * vox_m, 2.5), 6.0));
                s_abs += vol_light_sigma_s * e_light * (froxel_hg_phase(cos_l, g_vol) * self_tr);
            }
            if (has_env_light_scatter) {
                s_abs += env_light_sigma_s * e_light * froxel_hg_phase(cos_l, env_light_g);
            }
        }
    }

    let ex = exposure_now();
    let curr = vec4<f32>(
        clamp(s_abs * ex, vec3<f32>(0.0), vec3<f32>(HDR_MAX)),
        clamp(total_sigma_t, 0.0, HDR_MAX),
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
        vol_anim_rate,
        has_anim_env,
        eff_still,
        min_edit_age,
    );
    textureStore(scatter_out, vec3<i32>(gid), out_val);
}
