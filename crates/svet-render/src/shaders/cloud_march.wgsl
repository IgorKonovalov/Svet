// Quarter-res temporally amortised volumetric cumulus shell raymarch (`ADR-0030`, `Plan 0187`).
// Compiled after `common.wgsl`, `sky_atmosphere.wgsl`, `sky.wgsl` and `clouds_common.wgsl`.
// Uniform `2x2` checker amortisation across `Low`/`Medium`/`High` (`ADR-0136`; zero `4x4`
// `Portable` branch), upgrading automatically to `1x1` when the camera is inside the cloud
// shell, when temporal history is invalid, or when `CLOUD_FLAG_EVERY_PIXEL` is set.
//
// Bindings, group 2:
//   0  texture_3d<f32>      base_noise_in    128^3 mipped Perlin-Worley/Worley base volume
//   1  texture_3d<f32>      detail_noise_in  32^3 mipped Worley detail erosion volume
//   2  uniform              cloud_sky_e      `E_sky` per direction (`array<vec4<f32>, 6>`)
//   3  storage texture 2d   march_color_out  rgba16float: un-exposed cloud radiance + T
//   4  storage texture 2d   march_depth_out  r32float: transmittance-weighted cloud depth (m)

@group(2) @binding(0) var base_noise_in: texture_3d<f32>;
@group(2) @binding(1) var detail_noise_in: texture_3d<f32>;
@group(2) @binding(2) var<uniform> cloud_sky_e: array<vec4<f32>, 6>;
@group(2) @binding(3) var march_color_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(4) var march_depth_out: texture_storage_2d<r32float, write>;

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

    let cam_alt_m = sky.camera_alt * 1000.0;
    let base_m = clouds.shell.z;
    let top_m = cloud_effective_top_m();
    let inside_shell = cam_alt_m >= base_m && cam_alt_m <= top_m;
    let hist_valid = (clouds.grid.w & 1u) != 0u;
    let full_rate = inside_shell || !hist_valid || clouds_every_pixel();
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

    // Clamp extreme grazing horizon paths to 44 km (`ADR-0030`).
    let t_start = max(bounds.x, 0.0);
    let t_end = min(bounds.y, t_start + 44000.0);
    let path_m = max(t_end - t_start, 1.0);
    let n_steps = clamp(u32(clouds.wind.w), 16u, 64u);
    let dt_m = path_m / f32(n_steps);

    // Deterministic blue-noise jitter (zero wall clock, repeatable per pixel and frame).
    let bn_px = vec2<i32>(i32((gid.x + clouds.grid.z * 17u) & 127u), i32((gid.y + clouds.grid.z * 31u) & 127u));
    let jitter = select(textureLoad(blue_noise, bn_px, 0).x, 0.5, clouds_every_pixel());

    let vox_m = max(params.voxel_size, 1e-4);
    let cam_xy_m = ray.o.xy * vox_m;
    let has_key = (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > -0.02;
    let key_dir = sky.key_dir;
    let cos_sun = dot(d, key_dir);
    let mid_alt_m = 0.5 * (base_m + top_m);
    let key_l = select(
        vec3<f32>(0.0),
        sky.key_e * transmittance(mid_alt_m, max(key_dir.z, 0.02)),
        has_key,
    );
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

    for (var i = 0u; i < n_steps; i++) {
        let t_m = t_start + (f32(i) + jitter) * dt_m;
        let t_km = t_m * 0.001;
        // Exact curved-earth altitude above surface at distance `t_m`.
        let alt_m = (length(vec3<f32>(d.x * t_km, d.y * t_km, r_cam_km + d.z * t_km)) - sky.bottom_radius) * 1000.0;
        let p_m = vec3<f32>(cam_xy_m + d.xy * t_m, alt_m);
        let sigma = cloud_density_at(p_m, base_noise_in, detail_noise_in, 0, true);
        if (sigma > 1e-5) {
            let h_frac = clamp((alt_m - base_m) / span_m, 0.0, 1.0);
            let step_tr = exp(-sigma * dt_m);
            let tau_sun = select(12.0, cloud_sun_optical_depth(p_m, key_dir, base_m, top_m), has_key);
            let ms = select(0.0, cloud_multi_scatter(tau_sun, cos_sun, h_frac), has_key);
            // Energy-conserving sky ambient modulated by height & cloud interior depth.
            let amb_vis = mix(0.42, 1.0, h_frac) * exp(-sigma * 18.0);
            let amb_l = mix(amb_bot, amb_top, h_frac) * amb_vis;
            let s_in = key_l * (ms * 1.15) + amb_l;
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

    // Transmittance-weighted aerial haze toward distant horizons so clouds dissolve softly.
    let mean_t_m = select(t_start, depth_num / max(depth_den, 1e-5), depth_den > 1e-5);
    let alpha = 1.0 - tr;
    if (alpha > 1e-4) {
        let haze_fade = exp(-mean_t_m * 0.000032);
        let aerial_mix = (1.0 - haze_fade) * smoothstep(0.30, 0.02, d.z);
        l_acc = mix(l_acc, horizon_l * alpha, aerial_mix * 0.85);
    }

    l_acc = clamp(l_acc, vec3<f32>(0.0), vec3<f32>(65504.0));
    textureStore(march_color_out, px, vec4<f32>(l_acc, clamp(tr, 0.0, 1.0)));
    textureStore(march_depth_out, px, vec4<f32>(select(0.0, mean_t_m, alpha > 1e-4), 0.0, 0.0, 0.0));
}
