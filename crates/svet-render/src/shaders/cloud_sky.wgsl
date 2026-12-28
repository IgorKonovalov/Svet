// Low-res `192 x 64` upper-hemisphere cloud + cirrus LUT (`ADR-0030`, `Plan 0187`).
// Compiled after `common.wgsl`, `sky_atmosphere.wgsl`, `sky.wgsl` and `clouds_common.wgsl`.
// Feeds both `sky_irradiance.wgsl` (`E_sky` ambient shift under cloud cover) and `liquid.wgsl`
// (lake cloud reflections at one bilinear tap).
//
// Bindings, group 2:
//   0  texture_3d<f32>      csky_base_noise    128^3 mipped Perlin-Worley/Worley base volume
//   1  texture_3d<f32>      csky_detail_noise  32^3 mipped Worley detail volume
//   2  storage texture 2d   csky_out           192 x 64 rgba16float: cloud+cirrus radiance + T

@group(2) @binding(0) var csky_base_noise: texture_3d<f32>;
@group(2) @binding(1) var csky_detail_noise: texture_3d<f32>;
@group(2) @binding(2) var csky_out: texture_storage_2d<rgba16float, write>;

// 3-step coarse sun optical depth for hemisphere LUT lighting (`~1.7 km` reach into deck).
fn cloud_sky_sun_tau(p_m: vec3<f32>, key_dir: vec3<f32>, base_m: f32, top_m: f32) -> f32 {
    if (key_dir.z <= -0.02) {
        return 10.0;
    }
    var tau = 0.0;
    var ds = 200.0;
    var dist = 0.0;
    for (var s = 0u; s < 3u; s++) {
        dist += ds * 0.5;
        let q = p_m + key_dir * dist;
        if (q.z > top_m || q.z < base_m) {
            break;
        }
        tau += cloud_density_at(q, csky_base_noise, csky_detail_noise, 2, false) * ds;
        dist += ds * 0.5;
        ds *= 2.2;
    }
    return tau;
}

@compute @workgroup_size(8, 8, 1)
fn cloud_sky(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(csky_out);
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    if (!clouds_active() || !sky_on()) {
        textureStore(csky_out, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
    let d = cloud_sky_dir(uv);
    let vox_m = max(params.voxel_size, 1e-4);
    let cam_xy_m = params.views[0].origin.xy * vox_m;
    let cam_alt_m = sky.camera_alt * 1000.0;
    let has_key = (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > -0.02;
    let key_dir = sky.key_dir;
    let amb_top = sky_radiance(vec3<f32>(0.0, 0.0, 1.0));
    let amb_bot = sky_radiance(normalize(vec3<f32>(d.x, d.y, 0.08))) * 0.55;

    // 1. Upper cirrus layer (9-11 km), evaluated behind cumulus.
    var l_total = vec3<f32>(0.0);
    var tr_total = 1.0;
    if (clouds_cirrus_active() && (sky.flags & SKY_UNIFORM) == 0u) {
        let key_cir = select(
            vec3<f32>(0.0),
            sky.key_e * transmittance(CIRRUS_ALT_M, max(key_dir.z, 0.02)),
            has_key,
        );
        let cir = cloud_cirrus_eval(
            cam_xy_m,
            cam_alt_m,
            d,
            key_dir,
            key_cir,
            amb_top * 0.85,
            sky.bottom_radius,
        );
        l_total = cir.rgb;
        tr_total = cir.a;
    }

    // 2. Coarse 10-step cumulus shell march composited in front of cirrus.
    if (clouds_cumulus_active()) {
        let base_m = clouds.shell.z;
        let top_m = cloud_effective_top_m();
        let bounds = cloud_shell_bounds_m(cam_alt_m, d.z, base_m, top_m, sky.bottom_radius);
        if (bounds.y > bounds.x) {
            let t_start = max(bounds.x, 0.0);
            let t_end = min(bounds.y, t_start + 38000.0);
            let n_steps = 10u;
            let dt_m = max(t_end - t_start, 1.0) / f32(n_steps);
            let span_m = max(top_m - base_m, 100.0);
            let mid_alt_m = 0.5 * (base_m + top_m);
            let key_l = select(
                vec3<f32>(0.0),
                sky.key_e * transmittance(mid_alt_m, max(key_dir.z, 0.02)),
                has_key,
            );
            let cos_sun = dot(d, key_dir);
            let r_cam_km = sky.bottom_radius + max(cam_alt_m, 0.0) * 0.001;

            var l_cum = vec3<f32>(0.0);
            var tr_cum = 1.0;
            for (var i = 0u; i < n_steps; i++) {
                let t_m = t_start + (f32(i) + 0.5) * dt_m;
                let t_km = t_m * 0.001;
                let alt_m = (length(vec3<f32>(d.x * t_km, d.y * t_km, r_cam_km + d.z * t_km)) - sky.bottom_radius) * 1000.0;
                let p_m = vec3<f32>(cam_xy_m + d.xy * t_m, alt_m);
                let sigma = cloud_density_at(p_m, csky_base_noise, csky_detail_noise, 2, false);
                if (sigma > 1e-5) {
                    let h_frac = clamp((alt_m - base_m) / span_m, 0.0, 1.0);
                    let step_tr = exp(-sigma * dt_m);
                    let tau_sun = select(10.0, cloud_sky_sun_tau(p_m, key_dir, base_m, top_m), has_key);
                    let ms = select(0.0, cloud_multi_scatter(tau_sun, cos_sun, h_frac), has_key);
                    let amb_vis = mix(0.42, 1.0, h_frac) * exp(-sigma * 18.0);
                    let amb_l = mix(amb_bot, amb_top, h_frac) * amb_vis;
                    var s_in = key_l * (ms * 1.15) + amb_l;
                    if (weather_storm_front_active()) {
                        s_in *= cloud_storm_belly_tint(h_frac, tau_sun, weather.storm_timing.y);
                    }
                    let step_l = s_in * 0.96 * (1.0 - step_tr);
                    l_cum += tr_cum * step_l;
                    tr_cum *= step_tr;
                    if (tr_cum < 0.02) {
                        tr_cum = 0.0;
                        break;
                    }
                }
            }
            l_total = l_cum + tr_cum * l_total;
            tr_total *= tr_cum;
        }
    }

    if (weather_storm_front_active() && (sky.flags & SKY_UNIFORM) == 0u) {
        let base_m = select(1500.0, clouds.shell.z, clouds_active());
        let key_curt = select(
            vec3<f32>(0.0),
            sky.key_e * transmittance(max(cam_alt_m, 100.0), max(key_dir.z, 0.04)),
            has_key,
        );
        let hz_l = sky_radiance(normalize(vec3<f32>(d.x, d.y, max(d.z, 0.02))));
        let curt = weather_rain_curtain(
            vec3<f32>(cam_xy_m, cam_alt_m),
            cam_alt_m,
            d,
            3350.0,
            base_m,
            key_dir,
            key_curt,
            hz_l,
        );
        l_total = l_total * curt.a + curt.rgb;
        tr_total *= curt.a;
    }

    textureStore(
        csky_out,
        px,
        vec4<f32>(clamp(l_total, vec3<f32>(0.0), vec3<f32>(65504.0)), clamp(tr_total, 0.0, 1.0)),
    );
}
