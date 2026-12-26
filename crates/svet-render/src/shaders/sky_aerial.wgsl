// The aerial-perspective volume and near volumetric shaft passes (ADR-0030, Hillaire 2020
// section 5.5, Plan 0155 Phase 3).
// - `sky_aerial` fills the 32x32x32 volume (`aerial_at` in sky.wgsl reads it): ambient
//   multiple-scatter gated against closed roofs (`above_column`), transmittance `tv` over the
//   full 0..32 km range, and shadowed direct key scatter beyond `SHAFT_MAX_VOX` (so near
//   direct scatter is not double-counted with `sky_shaft`).
// - `sky_shaft` marches a quarter-res near volumetric target over `0 .. min(t_hit, SHAFT_MAX_VOX)`
//   with 3D sun shadow + `TRANSLUCENT` stained-glass RGB tint, stopping sunlit Mie glow through
//   solid walls and closed roofs while forming coloured volumetric shafts through openings.
// - `sky_aerial_brute` (SKY_AERIAL_BRUTE) integrates the full shadowed ray per internal pixel.
// Compiled after the prelude, `common.wgsl`, `mirror.wgsl`, `lod_origin_camera.wgsl`,
// `walk.wgsl`, `sky_atmosphere.wgsl` and `sky.wgsl`.
//
// Bindings, group 2:
//   0  texture_2d<f32>  aerial_ms_lut   the multiple-scattering LUT
//   1  storage texture  aerial_out      rgba16float: the volume's atlas, the quarter-res shaft
//                                       target (rgb * view_scale * SHAFT_PACK_SCALE, a = t_end),
//                                       or the per-pixel brute-force term
//   2  texture_2d<f32>  aerial_hit_pos  the hit pass's rgba32float position + t

@group(2) @binding(0) var aerial_ms_lut: texture_2d<f32>;
@group(2) @binding(1) var aerial_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(2) var aerial_hit_pos: texture_2d<f32>;

// Ray-march steps for `sky_shaft`: overridden per profile in pass_specs.rs (6 Portable,
// 10 Floor, 18 Rich; +0 knobs).
override SHAFT_STEPS: u32 = 10u;

// The scaled in-scattered light and the transmittance per channel of a march so far.
struct AerialSum {
    l: vec3<f32>,
    tv: vec3<f32>,
};

fn point_in_window(w: vec3<f32>) -> bool {
    let bmin = vec3<f32>(params.window_min * 64);
    let bmax = vec3<f32>((params.window_min + params.window_size) * 64);
    return all(w >= bmin) && all(w < bmax);
}

// Fast 17-tap column shadow check along `d_sun` out to ~1.18 km beyond `p`, checking both the
// near mirror column map and far clip levels without clamping past loaded bounds so narrow
// alpine spires and kilometre ridges shadow the entire valley air volume cleanly (Plan 0166).
fn far_sun_vis_column(p: vec3<f32>, d_sun: vec3<f32>) -> f32 {
    if (d_sun.z <= 0.0) {
        return 0.0;
    }
    let dists = array<f32, 17>(
        32.0, 80.0, 160.0, 280.0, 440.0, 660.0, 940.0, 1300.0, 1760.0,
        2320.0, 3000.0, 3840.0, 4880.0, 6160.0, 7760.0, 9680.0, 11800.0,
    );
    for (var i = 0; i < 17; i++) {
        let q = p + d_sun * dists[i];
        let top = column_top_if_loaded(q);
        if (top != COLUMN_NONE_I && f32(top) + 1.0 > q.z) {
            return 0.0;
        }
    }
    return 1.0;
}

// Whether world point `w` lies in outdoor air (above its column top) rather than under a
// closed roof. Points outside the near mirror window with no far clip levels are open air.
fn aerial_point_outdoors(w: vec3<f32>) -> bool {
    if (point_in_window(w)) {
        return above_column(w);
    }
    if (far.levels == 0u) {
        return true;
    }
    let top = level_column_top(vec2<i32>(floor(w.xy)));
    return top == COLUMN_NONE_I || w.z >= f32(top) + 1.0;
}

// RGB sun visibility at world voxel `w` along `d_sun`: runs a bounded coarse 3D voxel walk
// inside the near mirror window (honouring `TRANSLUCENT` glass RGB tint via `tlookup` when
// `walk.saw_translucent` is set), followed by `far_sun_vis_column` for distant terrain.
fn aerial_sun_vis(w: vec3<f32>, d_sun: vec3<f32>) -> vec3<f32> {
    if ((sky.flags & SKY_KEY) == 0u) {
        return vec3<f32>(1.0);
    }
    if (d_sun.z <= 0.0) {
        return vec3<f32>(0.0);
    }
    if (point_in_window(w)) {
        march_material = false;
        coarse_span = vec2<f32>(0.0, BIG);
        brick_coarse_t = 8.0;
        sky_rule = true;
        let hit0 = march(w, d_sun, BIG, false).found;
        sky_rule = false;
        brick_coarse_t = BIG;
        coarse_span = vec2<f32>(BIG, -BIG);
        march_material = true;
        if (hit0) {
            return vec3<f32>(0.0);
        }
        let saw_t = walk.saw_translucent;
        let end_w = march_end;
        let end0 = max(dot(end_w - w, d_sun), 0.0);
        if (far_sun_vis_column(end_w, d_sun) <= 0.0) {
            return vec3<f32>(0.0);
        }
        if (saw_t && params.translucent_layers > 0u) {
            return translucent_transmit(w, d_sun, end0);
        }
        return vec3<f32>(1.0);
    }
    return vec3<f32>(far_sun_vis_column(w, d_sun));
}

// One step of the march from camera `eye` (radius `r` km) along `d`, from `s0` to `s1` km.
// When `include_near_direct` is false (the 32x32x32 volume paired with `sky_shaft`), direct
// single-scatter inside `SHAFT_MAX_VOX` is omitted so `sky_shaft` supplies it without double
// counting.
fn aerial_step(
    acc: ptr<function, AerialSum>,
    eye: vec3<f32>,
    r: f32,
    d: vec3<f32>,
    froxel_uv: vec2<f32>,
    s0: f32,
    s1: f32,
    include_near_direct: bool,
) {
    let dt = s1 - s0;
    let s_mid = 0.5 * (s0 + s1);
    let p = vec3<f32>(0.0, 0.0, r) + d * s_mid;
    let rs = length(p);
    let h = rs - sky.bottom_radius;
    var m = medium_at(h);
    m.extinction += (sky.haze - 1.0) * sky.mie_extinction * exp(-max(h, 0.0) / sky.mie_scale_height);
    m.mie *= sky.haze;

    let inv_vox = 1000.0 / max(sky.voxel_size, 1e-4);
    var w = eye + d * (s_mid * inv_vox);
    // In the depth-independent froxel volume (`!include_near_direct`), a downward ray can pass
    // into solid ground past the foreground terrain hit; lift underground solid samples to the
    // surface air above their column so surface hits interpolating toward that slice keep valid
    // outdoor haze, while indoor air cavities (`!solid_at`) stay unlifted and shadowed.
    if (!include_near_direct && point_in_window(w) && solid_at(vec3<i32>(floor(w)))) {
        let top = column_top(w);
        if (top != COLUMN_NONE_I) {
            w.z = f32(top) + 1.5;
        }
    }
    let shaft_km = SHAFT_MAX_M * 0.001;
    var sun_s = BodyScatter(vec3<f32>(0.0), vec3<f32>(0.0));
    if (any(sky.sun_e > vec3<f32>(0.0))) {
        sun_s = body_scatter_split(sky_transmittance_lut, aerial_ms_lut, p, rs, d, sky.sun_dir, sky.sun_e, m);
    }
    var moon_s = BodyScatter(vec3<f32>(0.0), vec3<f32>(0.0));
    if (any(sky.moon_e > vec3<f32>(0.0))) {
        moon_s = body_scatter_split(sky_transmittance_lut, aerial_ms_lut, p, rs, d, sky.moon_dir, sky.moon_e, m);
    }

    var direct_share = 1.0;
    if (!include_near_direct && (sky.flags & SKY_KEY) != 0u) {
        direct_share = clamp((s1 - shaft_km) / max(dt, 1e-6), 0.0, 1.0);
    }
    let outdoors = select(0.0, 1.0, aerial_point_outdoors(w));
    var direct_vis = vec3<f32>(0.0);
    if (direct_share > 0.0) {
        // The 32x32x32 froxel volume (`!include_near_direct`) only carries direct scatter beyond
        // `SHAFT_MAX_M` (64 m), where column + far terrain checks shadow mountains and roofs at
        // zero 3D-walk cost; near 3D walls and stained glass are handled by `sky_shaft`.
        if (include_near_direct) {
            direct_vis = aerial_sun_vis(w, sky.key_dir) * direct_share;
        } else if ((sky.flags & SKY_KEY) == 0u) {
            direct_vis = vec3<f32>(direct_share);
        } else if (outdoors > 0.0) {
            // In the coarse 32x32 froxel volume near the forward-scattering Mie lobe around the
            // sun (`dot(d, key_dir) > 0.7`), average a 2x2 sub-froxel quad so sharp alpine
            // silhouettes do not quantize into 34 px horizontal glare bars across peak tips.
            if (dot(d, sky.key_dir) > 0.7) {
                let q_step = 0.25 / f32(AERIAL_XY);
                var vsum = 0.0;
                for (var sy = -1; sy <= 1; sy += 2) {
                    for (var sx = -1; sx <= 1; sx += 2) {
                        let sd = aerial_dir(clamp(
                            froxel_uv + vec2<f32>(f32(sx), f32(sy)) * q_step,
                            vec2<f32>(0.0),
                            vec2<f32>(1.0),
                        ));
                        let sw = eye + sd * (s_mid * inv_vox);
                        if (aerial_point_outdoors(sw)) {
                            vsum += far_sun_vis_column(sw, sky.key_dir);
                        }
                    }
                }
                direct_vis = vec3<f32>(0.25 * vsum * direct_share);
            } else {
                direct_vis = vec3<f32>(far_sun_vis_column(w, sky.key_dir) * direct_share);
            }
        }
    }
    let s = ((sun_s.direct + moon_s.direct) * direct_vis
        + (sun_s.ambient + moon_s.ambient) * outdoors) * sky.view_scale;
    let ext = max(m.extinction, vec3<f32>(1e-9));
    (*acc).l += (*acc).tv * s * one_minus_exp(m.extinction * dt) / ext;
    (*acc).tv *= exp(-m.extinction * dt);
}

fn aerial_texel(acc: AerialSum) -> vec4<f32> {
    return vec4<f32>(acc.l, (acc.tv.x + acc.tv.y + acc.tv.z) / 3.0);
}

// The camera's radius in km.
fn aerial_r() -> f32 {
    return sky.bottom_radius + max(sky.camera_alt, 0.0);
}

@compute @workgroup_size(8, 8, 1)
fn sky_aerial(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (far.levels > 3u || any(gid.xy >= vec2<u32>(AERIAL_XY))) {
        return;
    }
    let eye = params.views[0].origin;
    let uv = (vec2<f32>(gid.xy) + 0.5) / f32(AERIAL_XY);
    let d = aerial_dir(uv);
    var acc = AerialSum(vec3<f32>(0.0), vec3<f32>(1.0));
    var s0 = 0.0;
    for (var k = 1u; k <= AERIAL_XY; k++) {
        let x = f32(k) / f32(AERIAL_XY);
        let s1 = AERIAL_DEPTH_KM * x * x;
        aerial_step(&acc, eye, aerial_r(), d, uv, s0, s1, false);
        s0 = s1;
        textureStore(aerial_out, vec2<i32>(gid.xy + vec2<u32>((k - 1u) * AERIAL_XY, 0u)), aerial_texel(acc));
    }
}

@compute @workgroup_size(8, 8, 1)
fn sky_shaft(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (far.levels > 3u) {
        return;
    }
    let dim = vec2<u32>(textureDimensions(aerial_out));
    if (any(gid.xy >= dim)) {
        return;
    }
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dim);
    let px_i = clamp(
        vec2<i32>(floor(uv * vec2<f32>(params.size))),
        vec2<i32>(0),
        vec2<i32>(params.size) - vec2<i32>(1),
    );
    let pos = textureLoad(aerial_hit_pos, px_i, 0);
    let ray = pixel_ray_offset(vec2<u32>(px_i), vec2<f32>(0.0));
    let d = ray.d;
    let t_end = min(pos.w, shaft_max_vox());
    if ((sky.flags & SKY_KEY) == 0u || (pos.w >= BIG && d.z >= 0.0) || t_end <= 1e-3) {
        textureStore(aerial_out, vec2<i32>(gid.xy), vec4<f32>(0.0, 0.0, 0.0, t_end));
        return;
    }
    let n = max(SHAFT_STEPS, 1u);
    // Static 2x2 ordered depth dither (Plan 0155 Phase 4c): period-2 quarter-res offsets are
    // cancelled exactly by `composite.wgsl::shaft_at`'s separable 3x3 box-bilinear upsample,
    // eliminating 4x4 Bayer plaid and temporal shimmer.
    let bx = gid.x & 1u;
    let by = gid.y & 1u;
    let bayer = (f32(((bx ^ by) << 1u) | by) + 0.5) / 4.0;
    let step_vox = t_end / f32(n);
    let step_m = step_vox * sky.voxel_size;
    let dt_km = step_m * 0.001;
    let r0 = aerial_r();
    // Over the 0..64 m shaft range altitude varies by < 0.064 km (well under the 1.2 km Mie
    // scale height), so evaluate atmospheric medium and key scatter once at the segment midpoint.
    let mid_km = 0.5 * t_end * sky.voxel_size * 0.001;
    let p_mid = vec3<f32>(0.0, 0.0, r0) + d * mid_km;
    let rs_mid = length(p_mid);
    let h_mid = rs_mid - sky.bottom_radius;
    var m = medium_at(h_mid);
    m.extinction += (sky.haze - 1.0) * sky.mie_extinction * exp(-max(h_mid, 0.0) / sky.mie_scale_height);
    m.mie *= sky.haze;
    let ks = body_scatter_split(sky_transmittance_lut, aerial_ms_lut, p_mid, rs_mid, d, sky.key_dir, sky.key_e, m);
    let ext = max(m.extinction, vec3<f32>(1e-9));
    let step_scatter = ks.direct * sky.view_scale * one_minus_exp(m.extinction * dt_km) / ext;
    // Indoor dust-mote volumetric shaft scatter (Plan 0155 Phases 4b & 4c): applied ONLY at
    // roofed indoor points (`!aerial_point_outdoors(w)`) where a real 3D sunbeam enters through
    // an opening or stained-glass window (`vis > 0`), kept delicate so shafts read as luminous
    // light in air rather than thick smoke.
    let cos_t = dot(d, sky.key_dir);
    let g_dust = 0.55;
    let k_dust = 1.0 + g_dust * g_dust - 2.0 * g_dust * cos_t;
    let hg_dust = (1.0 - g_dust * g_dust) / (4.0 * PI * k_dust * sqrt(k_dust));
    let dust_phase = mix(1.0 / (4.0 * PI), hg_dust, 0.70);
    let dust_elev = smoothstep(0.02, 0.22, sky.key_dir.z);
    let indoor_scatter = sky.key_e * transmittance(max(h_mid, 0.0) * 1000.0, sky.key_dir.z)
        * dust_phase * (0.0010 * dust_elev * step_m) * sky.view_scale;
    // Near ground-mist direct sun scatter (0..SHAFT_MAX_M): integrated with the same 3D
    // `aerial_sun_vis` walk as near haze so low sunset mist never blooms through shadowed walls.
    let has_mist = sky.mist.x > 0.0;
    var mist_sun_base = vec3<f32>(0.0);
    if (has_mist) {
        let gm = sky.mist.w;
        let km = 1.0 + gm * gm - 2.0 * gm * cos_t;
        let mist_phase = (1.0 - gm * gm) / (4.0 * PI * km * sqrt(km));
        mist_sun_base = sky.key_e * transmittance(max(h_mid, 0.0) * 1000.0, sky.key_dir.z)
            * mist_phase * sky.view_scale;
    }
    let step_tv = exp(-m.extinction * dt_km);
    var acc_l = vec3<f32>(0.0);
    var tv = vec3<f32>(1.0);
    var mist_tv = 1.0;
    for (var i = 0u; i < n; i++) {
        let t_vox = (f32(i) + bayer) * step_vox;
        let w = ray.o + d * t_vox;
        let out_w = aerial_point_outdoors(w);
        var d_tau = 0.0;
        var step_mist_tv = 1.0;
        var h_w = 0.0;
        if (has_mist && out_w) {
            h_w = sky_altitude(w);
            let above_m = max(h_w - sky.mist.z, 0.0);
            d_tau = sky.mist.x * exp(-above_m / sky.mist.y) * step_m;
            step_mist_tv = exp(-d_tau);
        }
        let vis = aerial_sun_vis(w, sky.key_dir);
        if (any(vis > vec3<f32>(0.0))) {
            let peak = max(vis.x, max(vis.y, vis.z));
            let trough = min(vis.x, min(vis.y, vis.z));
            let chroma = clamp((peak - trough) / max(peak, 1e-4), 0.0, 1.0);
            let glass_boost = 1.0 + 0.35 * chroma;
            let shaft_vis = select(
                mix(vec3<f32>(luminance(vis)), vis, 0.70) * glass_boost,
                vis,
                out_w,
            );
            let local_s = select(step_scatter + indoor_scatter, step_scatter, out_w);
            acc_l += tv * mist_tv * local_s * shaft_vis;
            if (has_mist && out_w && d_tau > 0.0) {
                let slant = exp(-mist_depth(max(h_w, sky.mist.z), sky.key_dir.z, MIST_FAR_M));
                let one_m = select(1.0 - step_mist_tv, d_tau * (1.0 - 0.5 * d_tau), d_tau < 0.01);
                acc_l += tv * mist_tv * one_m * mist_sun_base * slant * vis;
            }
        }
        tv *= step_tv;
        mist_tv *= step_mist_tv;
    }
    let packed = clamp(acc_l * SHAFT_PACK_SCALE, vec3<f32>(0.0), vec3<f32>(HDR_MAX));
    textureStore(aerial_out, vec2<i32>(gid.xy), vec4<f32>(packed, t_end));
}

@compute @workgroup_size(8, 8, 1)
fn sky_aerial_brute(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (far.levels > 3u || any(gid.xy >= params.size)) {
        return;
    }
    let pos = textureLoad(aerial_hit_pos, vec2<i32>(gid.xy), 0);
    let t_km = select(0.0, pos.w * sky.voxel_size / 1000.0, pos.w < BIG);
    let ray = pixel_ray(gid.xy);
    var acc = AerialSum(vec3<f32>(0.0), vec3<f32>(1.0));
    var s0 = 0.0;
    for (var k = 1u; k <= 64u; k++) {
        let x = f32(k) / 64.0;
        let s1 = t_km * x * x;
        aerial_step(&acc, ray.o, aerial_r(), ray.d, vec2<f32>(0.5), s0, s1, true);
        s0 = s1;
    }
    textureStore(aerial_out, vec2<i32>(gid.xy), aerial_texel(acc));
}
