// Quarter-res temporally amortised volumetric cumulus shell raymarch (`ADR-0030`, `Plan 0187`).
// Compiled after `common.wgsl`, `sky_atmosphere.wgsl`, `sky.wgsl` and `clouds_common.wgsl`.
// Uniform `2x2` checker amortisation across `Low`/`Medium`/`High` (`ADR-0136`; zero `4x4`
// `Portable` branch), upgrading automatically to `1x1` on terrain/sky depth discontinuities,
// when temporal history is invalid, or when `CLOUD_FLAG_EVERY_PIXEL` is set. Depth-clipped
// against primary `hit_pos_in` for true 3D fly-through clouds around and above terrain, with
// near-concentrated progressive step spacing, bounded near-shell step lengths, 2-step sun
// optical-depth reuse and Nyquist detail-erosion LOD to prevent low-cloud horizon shimmer.
//
// Bindings, group 2:
//   0  texture_3d<f32>      base_noise_in    128^3 mipped Perlin-Worley/Worley base volume
//   1  texture_3d<f32>      detail_noise_in  32^3 mipped Worley detail erosion volume
//   2  uniform              cloud_sky_e      `E_sky` per direction (`array<vec4<f32>, 6>`)
//   3  storage texture 2d   march_color_out  rgba16float: un-exposed cloud radiance + T
//   4  storage texture 2d   march_depth_out  r32float: transmittance-weighted cloud depth (m)
//   5  texture_2d<f32>      hit_pos_in       primary hit buffer (`w = t` in voxels, `BIG` miss)
//   6  texture_2d<f32>      skirt_in         Tier 2 far skirt (`a = t_km`, `0` on miss/sentinel)

@group(2) @binding(0) var base_noise_in: texture_3d<f32>;
@group(2) @binding(1) var detail_noise_in: texture_3d<f32>;
@group(2) @binding(2) var<uniform> cloud_sky_e: array<vec4<f32>, 6>;
@group(2) @binding(3) var march_color_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(4) var march_depth_out: texture_storage_2d<r32float, write>;
@group(2) @binding(5) var hit_pos_in: texture_2d<f32>;
@group(2) @binding(6) var skirt_in: texture_2d<f32>;

// Near-concentrated monotonic step warp `u in [0, 1] -> [0, 1]`: uniform (`w = 0`) for short
// paths and progressively denser near `t_start` (`w -> 0.90`) for long low-cloud horizon spans.
fn cloud_step_warp(u: f32, w: f32) -> f32 {
    let u2 = u * u;
    return (1.0 - w) * u + w * (0.55 * u2 + 0.45 * u2 * u);
}

// 2x2 Bayer/checker sub-pixel offset for `frame_idx % 4`: (0,0), (1,1), (1,0), (0,1).
fn cloud_checker_offset(frame_idx: u32) -> vec2<u32> {
    let m = frame_idx & 3u;
    let x = select(0u, 1u, m == 1u || m == 2u);
    let y = select(0u, 1u, m == 1u || m == 3u);
    return vec2<u32>(x, y);
}

// 5-step exponential sun optical depth march inside the cumulus shell from `p_m`.
fn cloud_sun_optical_depth(p_m: vec3<f32>, key_dir: vec3<f32>, base_m: f32, top_m: f32) -> f32 {
    if (key_dir.z <= -0.02) {
        return 12.0;
    }
    var tau = 0.0;
    var ds = 65.0;
    var dist = 0.0;
    for (var s = 0u; s < 5u; s++) {
        dist += ds * 0.5;
        let q = p_m + key_dir * dist;
        if (q.z > top_m || q.z < base_m) {
            break;
        }
        let d = cloud_density_at(q, base_noise_in, detail_noise_in, 1, false);
        tau += d * ds;
        if (tau > 10.0) {
            break;
        }
        dist += ds * 0.5;
        ds *= 1.85;
    }
    return tau;
}

@compute @workgroup_size(8, 8, 1)
fn cloud_march(@builtin(global_invocation_id) gid: vec3<u32>) {
    let qw = clouds.grid.x;
    let qh = clouds.grid.y;
    if (gid.x >= qw || gid.y >= qh) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    if (!clouds_cumulus_active() || !sky_on()) {
        textureStore(march_color_out, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        textureStore(march_depth_out, px, vec4<f32>(0.0));
        return;
    }

    let vox_m = max(params.voxel_size, 1e-4);
    let hit_range = cloud_quarter_hit_range_m(hit_pos_in, skirt_in, px, vox_m);
    let t_hit_m = hit_range.y;
    let depth_edge = cloud_depth_is_edge(hit_range);

    let cam_alt_m = sky.camera_alt * 1000.0;
    let base_m = clouds.shell.z;
    let top_m = cloud_effective_top_m();
    let near_shell = (clouds.grid.w & 2u) != 0u;
    let hist_valid = (clouds.grid.w & 1u) != 0u;
    let full_rate = depth_edge || !hist_valid || clouds_every_pixel();
    if (!full_rate) {
        let off = cloud_checker_offset(clouds.grid.z);
        if ((gid.x & 1u) != off.x || (gid.y & 1u) != off.y) {
            return;
        }
    }

    // Ray through the quarter-res texel centre in view 0.
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(f32(qw), f32(qh));
    let full_xy = clamp(uv * vec2<f32>(params.size), vec2<f32>(0.0), vec2<f32>(params.size) - 0.5);
    let ray = pixel_ray_offset(vec2<u32>(full_xy), fract(full_xy) - 0.5);
    let d = ray.d;

    let bounds = cloud_shell_bounds_m(cam_alt_m, d.z, base_m, top_m, sky.bottom_radius);
    if (bounds.y <= bounds.x) {
        textureStore(march_color_out, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        textureStore(march_depth_out, px, vec4<f32>(0.0));
        return;
    }

    // Depth-clip the shell exit against primary terrain `t_hit_m` and cap grazing horizon paths
    // to 30 km so low clouds stay well-sampled and dissolve smoothly into aerial haze.
    let t_start = max(bounds.x, 0.0);
    let t_cap = min(bounds.y, t_start + 30000.0);
    let t_end = min(t_cap, t_hit_m);
    if (t_end <= t_start + 0.5) {
        textureStore(march_color_out, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        textureStore(march_depth_out, px, vec4<f32>(0.0));
        return;
    }
    let path_m = max(t_end - t_start, 1.0);
    let max_steps = clamp(u32(clouds.wind.w), 16u, 64u);
    let min_step_m = select(12.0, 22.0, near_shell);
    let n_steps = clamp(u32(ceil(path_m / min_step_m)), 4u, max_steps);
    let inv_n = 1.0 / f32(n_steps);
    let max_warp = select(0.90, 0.55, near_shell);
    let warp_w = clamp((path_m - 2000.0) / 12000.0, 0.0, max_warp);
    let avg_dt_m = path_m * inv_n;

    // Spatially stable blue-noise dither with a bounded 4-phase sub-step offset damped to 0 at
    // long horizon steps so low clouds never boil at rest (`Plan 0187 Phase 5`).
    let bn_spatial = textureLoad(blue_noise, vec2<i32>(i32(gid.x & 127u), i32(gid.y & 127u)), 0).x;
    let phase_4 = f32((clouds.grid.z >> 2u) & 3u) * 0.25;
    let temporal_dither = 0.25 * (1.0 - smoothstep(60.0, 200.0, avg_dt_m));
    let jitter = select(fract(bn_spatial + phase_4 * temporal_dither), 0.5, clouds_every_pixel());

    let cam_xy_m = ray.o.xy * vox_m;
    let has_key = (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > -0.02;
    let key_dir = sky.key_dir;
    let cos_sun = dot(d, key_dir);
    let mid_alt_m = 0.5 * (base_m + top_m);
    var key_l = vec3<f32>(0.0);
    if (has_key) {
        key_l = sky.key_e * transmittance(mid_alt_m, max(key_dir.z, 0.02));
    }
    // Sky-view ambient: zenith sky on cloud tops, softer horizon/ground bounce on cloud bases.
    let amb_top = max(sky_radiance(vec3<f32>(0.0, 0.0, 1.0)), cloud_sky_e[5].xyz * (0.25 / CLOUD_PI));
    let amb_bot = max(sky_radiance(normalize(vec3<f32>(d.x, d.y, 0.08))), amb_top * 0.45) * 0.55;
    let horizon_l = sky_radiance(normalize(vec3<f32>(d.x, d.y, max(d.z, 0.01))));

    var l_acc = vec3<f32>(0.0);
    var tr = 1.0;
    var depth_num = 0.0;
    var depth_den = 0.0;
    let span_m = max(top_m - base_m, 100.0);
    let r_cam_km = sky.bottom_radius + max(cam_alt_m, 0.0) * 0.001;
    let far_fade_start = t_start + 24000.0;
    let far_fade_end = t_start + 30000.0;
    var dense_steps = 0u;
    var cached_tau_sun = 12.0;
    var cached_seg_tau = -1.0;

    for (var i = 0u; i < n_steps; i++) {
        let s0 = cloud_step_warp(f32(i) * inv_n, warp_w);
        let s1 = cloud_step_warp(f32(i + 1u) * inv_n, warp_w);
        let t0_step = t_start + path_m * s0;
        let t1_step = t_start + path_m * s1;
        let dt_m = max(t1_step - t0_step, 1.0);
        let t_m = t0_step + jitter * dt_m;
        let t_km = t_m * 0.001;
        // Exact curved-earth altitude above surface at distance `t_m`.
        let alt_m = (length(vec3<f32>(d.x * t_km, d.y * t_km, r_cam_km + d.z * t_km)) - sky.bottom_radius) * 1000.0;
        let p_m = vec3<f32>(cam_xy_m + d.xy * t_m, alt_m);
        // Nyquist LOD: fade `32^3` detail erosion to 0 before `dt_m` aliases detail cells and
        // raise base-noise mip proportionally to step length and angular pixel footprint.
        let det_dt_fade = 1.0 - smoothstep(45.0, 130.0, dt_m);
        let det_dist_fade = 1.0 - smoothstep(2500.0, 9000.0, t_m);
        let detail_scale = det_dt_fade * det_dist_fade;
        let foot_m = max(dt_m * 0.65, t_m * 0.0035);
        let mip_f = clamp(log2(max(foot_m / 28.0, 1.0)), 0.0, 4.0);
        let far_w = 1.0 - smoothstep(far_fade_start, far_fade_end, t_m);
        let sigma = cloud_density_lod(p_m, base_noise_in, detail_noise_in, mip_f, detail_scale, true) * far_w;
        if (sigma > 1e-5) {
            let h_frac = clamp((alt_m - base_m) / span_m, 0.0, 1.0);
            let seg_tau = sigma * dt_m;
            let step_tr = exp(-seg_tau);
            // Reuse `tau_sun` on odd dense steps when step spacing is well within the sun-march
            // correlation length (`dt_m < 120 m`) and local optical depth changed gently.
            let need_sun = has_key && (
                (dense_steps & 1u) == 0u
                || dt_m >= 120.0
                || cached_seg_tau < 0.0
                || abs(seg_tau - cached_seg_tau) > max(cached_seg_tau * 0.35, 0.25)
            );
            if (need_sun) {
                cached_tau_sun = cloud_sun_optical_depth(p_m, key_dir, base_m, top_m);
                cached_seg_tau = seg_tau;
            }
            dense_steps += 1u;
            var tau_sun = 12.0;
            var ms = 0.0;
            if (has_key) {
                tau_sun = cached_tau_sun;
                ms = cloud_multi_scatter(tau_sun, cos_sun, h_frac);
            }
            // Energy-conserving sky ambient modulated by height & cloud interior depth.
            let amb_vis = mix(0.42, 1.0, h_frac) * exp(-sigma * 18.0);
            let amb_l = mix(amb_bot, amb_top, h_frac) * amb_vis;
            var s_in = key_l * (ms * 1.15) + amb_l;
            if (weather_storm_front_active()) {
                s_in *= cloud_storm_belly_tint(h_frac, tau_sun, weather.storm_timing.y);
            }
            if (weather_lightning_pocket_active()) {
                let pocket_scale = max(
                    max(max(sky.key_e.x, sky.key_e.y), sky.key_e.z) * 0.58,
                    max(max(amb_top.x, amb_top.y), amb_top.z) * 9.0 + 6.8,
                );
                s_in += cloud_lightning_pocket(
                    p_m,
                    sigma,
                    h_frac,
                    weather.pocket_pos.xyz,
                    weather.discharge,
                    weather.impact_pos.w,
                    pocket_scale,
                );
            }
            // Analytical segment integral `S * (1 - exp(-sigma dt)) / sigma` -> `S * (1 - step_tr)`
            // with cloud albedo ~0.96.
            let step_l = s_in * 0.96 * (1.0 - step_tr);
            let w_depth = tr * (1.0 - step_tr);
            depth_num += t_m * w_depth;
            depth_den += w_depth;
            l_acc += tr * step_l;
            tr *= step_tr;
            if (tr < 0.015) {
                tr = 0.0;
                break;
            }
        }
    }

    // Transmittance-weighted aerial haze toward distant horizons so clouds dissolve softly
    // (gated off on steep downward rays over terrain below the cloud deck).
    let mean_t_m = select(t_start, depth_num / max(depth_den, 1e-5), depth_den > 1e-5);
    let alpha = 1.0 - tr;
    if (alpha > 1e-4) {
        let haze_fade = exp(-mean_t_m * 0.000032);
        let up_gate = smoothstep(-0.08, 0.01, d.z);
        let aerial_mix = (1.0 - haze_fade) * smoothstep(0.30, 0.02, d.z) * up_gate;
        l_acc = mix(l_acc, horizon_l * alpha, aerial_mix * 0.85);
    }

    l_acc = clamp(l_acc, vec3<f32>(0.0), vec3<f32>(65504.0));
    textureStore(march_color_out, px, vec4<f32>(l_acc, clamp(tr, 0.0, 1.0)));
    textureStore(march_depth_out, px, vec4<f32>(select(0.0, mean_t_m, alpha > 1e-4), 0.0, 0.0, 0.0));
}
