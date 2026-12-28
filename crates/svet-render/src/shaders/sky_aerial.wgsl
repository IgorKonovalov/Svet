// The 32x32x32 aerial-perspective volume and per-pixel brute-force hook (ADR-0030, ADR-0133,
// Hillaire 2020 section 5.5).
// - `sky_aerial` fills the 32x32x32 volume (`aerial_at` in sky.wgsl reads it): ambient
//   multiple-scatter gated against closed roofs (`above_column`), transmittance `tv` over the
//   full 0..32 km range, and shadowed direct key scatter plus shadowed far ground mist beyond
//   `FROXEL_FAR_KM` (`0.096 km` = `96 m`) when `LIGHTING2_FROXEL` is active (or over `0..32 km`
//   when `VolumetricQuality::Off`). Column shadow visibility is multi-sampled across each
//   `1/32` cell's angular footprint out to `4.1 km` (`41,000` voxels at `0.10 m`, covering
//   clip levels `L1..L5` per ADR-0142) across `column_map` and `level_columns` so distant
//   canyon walls and mountains never hop across `32 x 32` texel blocks under camera rotation.
// - `sky_aerial_brute` (SKY_AERIAL_BRUTE) integrates the full shadowed ray per internal pixel.
// Compiled after the prelude, `common.wgsl`, `mirror.wgsl`, `lod_origin_camera.wgsl`,
// `walk.wgsl`, `sky_atmosphere.wgsl` and `sky.wgsl`.
//
// Bindings, group 2:
//   0  texture_2d<f32>  aerial_ms_lut   the multiple-scattering LUT
//   1  storage texture  aerial_out      rgba16float: the volume's atlas, or the per-pixel
//                                       brute-force term
//   2  texture_2d<f32>  aerial_hit_pos  the hit pass's rgba32float position + t
//   3  uniform          aerial_sky_e    `E_sky` per direction (`array<vec4<f32>, 6>`)

@group(1) @binding(1) var cloud_bsm_in: texture_2d<f32>;
@group(2) @binding(0) var aerial_ms_lut: texture_2d<f32>;
@group(2) @binding(1) var aerial_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(2) var aerial_hit_pos: texture_2d<f32>;
@group(2) @binding(3) var<uniform> aerial_sky_e: array<vec4<f32>, 6>;

const FROXEL_FAR_KM: f32 = 0.096;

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

fn column_clearance_vis(q: vec3<f32>) -> f32 {
    let top = column_top_if_loaded(q);
    if (top == COLUMN_NONE_I) {
        return 1.0;
    }
    let clearance = q.z - f32(top);
    if (clearance <= -0.5) {
        return 0.0;
    }
    return clamp((clearance + 0.5) * 0.5, 0.0, 1.0);
}

// Metric 12-interval stratified column shadow check out to 4.1 km (41,000 voxels at 0.10 m)
// along `d_sun` beyond `p` (covering near mirror and all 5 far clip levels without clamping
// past loaded bounds, Plan 0166 / Plan 0180 / Plan 0201), using a runtime-opaque trip count so
// SPIR-V / Mesa NIR / llvmpipe do not unroll nested `column_top_if_loaded` loops into massive
// IR blocks.
fn far_sun_vis_with_wall(
    p: vec3<f32>,
    d_sun: vec3<f32>,
    jitter: f32,
    has_wall_tap: bool,
    t_wall_vox: f32,
) -> f32 {
    if (d_sun.z <= 0.0) {
        return 0.0;
    }
    let inv_vox_m = 1.0 / max(sky.voxel_size, 1e-4);
    let edges_m = array<f32, 13>(
        1.5, 5.0, 12.0, 26.0, 52.0, 96.0, 175.0, 310.0, 540.0, 920.0, 1550.0, 2550.0, 4100.0,
    );
    let total_steps = select(0, 13, sky.voxel_size > 0.0);
    var step = select(1, 0, has_wall_tap);
    var vis = 1.0;
    while (step < total_steps) {
        var t_vox = t_wall_vox;
        if (step > 0) {
            let i = step - 1;
            t_vox = mix(edges_m[i], edges_m[i + 1], jitter) * inv_vox_m;
        }
        step += 1;
        vis = min(vis, column_clearance_vis(p + d_sun * t_vox));
        if (vis <= 0.0) {
            return 0.0;
        }
    }
    return vis;
}

fn far_sun_vis_column(p: vec3<f32>, d_sun: vec3<f32>) -> f32 {
    return far_sun_vis_with_wall(p, d_sun, 0.5, false, 0.0);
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

// Lifts underground solid samples in the depth-independent `32^3` volume to surface air above
// their column while keeping roofed indoor cavities unlifted.
fn lift_aerial_ground(w_in: vec3<f32>) -> vec3<f32> {
    var w = w_in;
    if (point_in_window(w) && solid_at(vec3<i32>(floor(w)))) {
        let top = column_top(w);
        if (top != COLUMN_NONE_I) {
            w.z = f32(top) + 1.5;
        }
    }
    return w;
}

// Computes the maximum hit distance in km across cell `gid_xy`'s 2.3-texel bilinear footprint
// once per cell outside the 32-slice depth loop.
fn aerial_cell_max_hit_km(gid_xy: vec2<u32>) -> f32 {
    let inv_n = 1.0 / f32(AERIAL_XY);
    let vox_km = max(sky.voxel_size, 1e-4) * 0.001;
    let size_f = vec2<f32>(params.size);
    let max_px = max(vec2<i32>(params.size) - vec2<i32>(1), vec2<i32>(0));
    let base_xy = vec2<f32>(gid_xy);
    let n_sub = select(0u, 16u, sky.voxel_size > 0.0);
    var max_km = 0.0;
    var p_idx = 0u;
    while (p_idx < n_sub) {
        let ix = p_idx & 3u;
        let iy = p_idx >> 2u;
        p_idx += 1u;
        let rx = (f32(ix * 4u + iy) + 0.5) * (1.0 / 16.0);
        let ry = (f32(iy * 4u + (ix ^ 2u)) + 0.5) * (1.0 / 16.0);
        let uv = clamp(
            (base_xy + vec2<f32>(0.5 + (rx - 0.5) * 2.3, 0.5 + (ry - 0.5) * 2.3)) * inv_n,
            vec2<f32>(0.0),
            vec2<f32>(1.0),
        );
        let hit_px = clamp(vec2<i32>(uv * size_f), vec2<i32>(0), max_px);
        let hw = textureLoad(aerial_hit_pos, hit_px, 0).w;
        max_km = max(max_km, select(AERIAL_DEPTH_KM, hw * vox_km, hw < BIG));
    }
    return max_km;
}

// Tent-filtered sub-cell multi-sample of `(outdoors, far_sun_vis_column)` across cell `gid_xy`'s
// 2.3-texel bilinear footprint and depth interval `[s0, s1]` km: full 16-rooks across
// `[31.25 m, 1.15 km]` where canyon cliff edges and 30..150 m walls sit, 4-rooks across
// `[1.15 km, 1.55 km]`, and 1 center tap beyond `1.55 km` where `L3..L5` ridges span multiple
// volume cells (skipping unloaded sun walks past `far_limit` moving away from the clipmap).
fn aerial_cell_vis(
    eye: vec3<f32>,
    center_d: vec3<f32>,
    gid_xy: vec2<u32>,
    slice_k: u32,
    s0: f32,
    s1: f32,
    d_sun: vec3<f32>,
    need_sun: bool,
    cell_max_hit_km: f32,
) -> vec2<f32> {
    let inv_n = 1.0 / f32(AERIAL_XY);
    let inv_vox = 1000.0 / max(sky.voxel_size, 1e-4);
    let vox_km = max(sky.voxel_size, 1e-4) * 0.001;
    if (s0 >= 1.55 && !(need_sun && s0 < 2.60 && dot(center_d, d_sun) > 0.7)) {
        let w_far = eye + center_d * (0.5 * (s0 + s1) * inv_vox);
        let far_lim = far_limit_t();
        let rel_xy = w_far.xy - eye.xy;
        if (far_lim > 0.0 && max(abs(rel_xy.x), abs(rel_xy.y)) > far_lim + 256.0
            && dot(rel_xy, d_sun.xy) >= 0.0) {
            return vec2<f32>(1.0, select(0.0, 1.0, need_sun));
        }
        if (!aerial_point_outdoors(w_far)) {
            return vec2<f32>(0.0);
        }
        let sv = select(0.0, far_sun_vis_column(w_far, d_sun), need_sun);
        return vec2<f32>(1.0, sv);
    }
    let size_f = vec2<f32>(params.size);
    let max_px = max(vec2<i32>(params.size) - vec2<i32>(1), vec2<i32>(0));
    let base_xy = vec2<f32>(gid_xy);
    let want_16 = need_sun && s1 > FROXEL_FAR_KM && s0 < 1.15;
    let raw_n = select(4u, 16u, want_16);
    let n_sub = select(0u, raw_n, sky.voxel_size > 0.0);
    let use_hit_clamp = need_sun && s1 > FROXEL_FAR_KM;
    var out_sum = 0.0;
    var sun_sum = 0.0;
    var w_sum = 0.0;
    var idx = 0u;
    while (idx < n_sub) {
        var rx = 0.5;
        var ry = 0.5;
        var ix = 0u;
        var iy = 0u;
        if (raw_n == 16u) {
            ix = idx & 3u;
            iy = idx >> 2u;
            rx = (f32(ix * 4u + iy) + 0.5) * (1.0 / 16.0);
            ry = (f32(iy * 4u + (ix ^ 2u)) + 0.5) * (1.0 / 16.0);
        } else {
            ix = idx & 1u;
            iy = idx >> 1u;
            rx = (f32(ix * 2u + iy) + 0.5) * 0.25;
            ry = (f32(iy * 2u + (ix ^ 1u)) + 0.5) * 0.25;
        }
        idx += 1u;
        let ox = (rx - 0.5) * 2.3;
        let oy = (ry - 0.5) * 2.3;
        let wt = max(1.15 - abs(ox), 0.05) * max(1.15 - abs(oy), 0.05);
        let sub_uv = clamp(
            (base_xy + vec2<f32>(0.5 + ox, 0.5 + oy)) * inv_n,
            vec2<f32>(0.0),
            vec2<f32>(1.0),
        );
        let sub_d = aerial_dir(sub_uv);
        var hit_w = BIG;
        var s_lo = s0;
        var s_hi = s1;
        if (use_hit_clamp) {
            let hit_px = clamp(vec2<i32>(sub_uv * size_f), vec2<i32>(0), max_px);
            hit_w = textureLoad(aerial_hit_pos, hit_px, 0).w;
            let hit_km = hit_w * vox_km;
            if (cell_max_hit_km < s1) {
                s_hi = max(cell_max_hit_km - 0.001, 0.0);
                s_lo = min(s0, s_hi);
            }
            if (hit_w < BIG && s_lo < hit_km && hit_km < s_hi) {
                s_hi = max(hit_km - 0.001, s_lo);
            }
        }
        let s_rank = (ix * 7u + iy * 3u + slice_k * 5u) & 15u;
        let s_jitter = (f32(s_rank) + 0.5) * (1.0 / 16.0);
        let s_sub = mix(s_lo, s_hi, s_jitter);
        let s_sub_vox = s_sub * inv_vox;
        let w_sub = lift_aerial_ground(eye + sub_d * s_sub_vox);
        let is_out = aerial_point_outdoors(w_sub);
        if (is_out) {
            out_sum += wt;
            if (need_sun) {
                let max_hit_vox = cell_max_hit_km * inv_vox;
                let wall_vox = select(max_hit_vox, hit_w, hit_w < BIG && s_sub_vox < hit_w);
                let len2_xy = dot(sub_d.xy, sub_d.xy);
                let denom_xy = dot(d_sun.xy, sub_d.xy);
                let has_wall = wall_vox < BIG * 0.5 && s_sub_vox < wall_vox && denom_xy > 0.15 * len2_xy;
                let t_hit_col = ((wall_vox - s_sub_vox + 0.5) * len2_xy) / max(denom_xy, 1e-4);
                let tap_j = (f32((ix * 3u + iy * 11u + slice_k * 7u) & 15u) + 0.5) * (1.0 / 16.0);
                sun_sum += wt * far_sun_vis_with_wall(w_sub, d_sun, tap_j, has_wall, t_hit_col);
            }
        }
        w_sum += wt;
    }
    let inv_w = 1.0 / max(w_sum, 1e-6);
    return vec2<f32>(out_sum * inv_w, sun_sum * inv_w);
}

// RGB sun visibility at world voxel `w` along `d_sun` for `sky_aerial_brute`: runs a bounded
// coarse 3D voxel walk inside the near mirror window followed by `far_sun_vis_column`.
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
        let far_v = far_sun_vis_column(end_w, d_sun);
        if (far_v <= 0.0) {
            return vec3<f32>(0.0);
        }
        if (saw_t && params.translucent_layers > 0u) {
            return translucent_transmit(w, d_sun, end0) * far_v;
        }
        return vec3<f32>(far_v);
    }
    return vec3<f32>(far_sun_vis_column(w, d_sun));
}

// One step of the march from camera `eye` (radius `r` km) along `d`, from `s0` to `s1` km.
// When `include_near_direct` is false and `LIGHTING2_FROXEL` is set, direct scatter and ground
// mist inside `FROXEL_FAR_KM` (`96 m`) are omitted so the 3D froxel volume supplies them
// without double counting.
fn aerial_step(
    acc: ptr<function, AerialSum>,
    eye: vec3<f32>,
    gid_xy: vec2<u32>,
    slice_k: u32,
    r: f32,
    d: vec3<f32>,
    s0: f32,
    s1: f32,
    include_near_direct: bool,
    cell_max_hit_km: f32,
) {
    let dt = s1 - s0;
    if (dt <= 0.0) {
        return;
    }
    let s_mid = 0.5 * (s0 + s1);
    let p = vec3<f32>(0.0, 0.0, r) + d * s_mid;
    let rs = length(p);
    let h = rs - sky.bottom_radius;
    let eff_sky_haze = weather_effective_sky_haze(sky.haze);
    var m = medium_at(h);
    m.extinction += (eff_sky_haze - 1.0) * sky.mie_extinction * exp(-max(h, 0.0) / sky.mie_scale_height);
    m.mie *= eff_sky_haze;

    var sun_s = BodyScatter(vec3<f32>(0.0), vec3<f32>(0.0));
    if (any(sky.sun_e > vec3<f32>(0.0))) {
        sun_s = body_scatter_split(sky_transmittance_lut, aerial_ms_lut, p, rs, d, sky.sun_dir, sky.sun_e, m);
    }
    var moon_s = BodyScatter(vec3<f32>(0.0), vec3<f32>(0.0));
    if (any(sky.moon_e > vec3<f32>(0.0))) {
        moon_s = body_scatter_split(sky_transmittance_lut, aerial_ms_lut, p, rs, d, sky.moon_dir, sky.moon_e, m);
    }

    let froxel_on = !include_near_direct && (params.lighting2 & LIGHTING2_FROXEL) != 0u;
    var far_share = 1.0;
    if (froxel_on) {
        far_share = clamp((s1 - FROXEL_FAR_KM) / max(dt, 1e-6), 0.0, 1.0);
    }
    var direct_share = 1.0;
    if (froxel_on && (sky.flags & SKY_KEY) != 0u) {
        direct_share = far_share;
    }

    let has_key = (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.0;
    var outdoors = 0.0;
    var direct_vis = vec3<f32>(0.0);
    if (include_near_direct) {
        let inv_vox = 1000.0 / max(sky.voxel_size, 1e-4);
        let w = eye + d * (s_mid * inv_vox);
        outdoors = select(0.0, 1.0, aerial_point_outdoors(w));
        direct_vis = aerial_sun_vis(w, sky.key_dir) * direct_share;
    } else {
        let need_sun = has_key && (direct_share > 0.0 || (sky.mist.x > 0.0 && far_share > 0.0));
        let cv = aerial_cell_vis(eye, d, gid_xy, slice_k, s0, s1, sky.key_dir, need_sun, cell_max_hit_km);
        outdoors = cv.x;
        if ((sky.flags & SKY_KEY) == 0u) {
            direct_vis = vec3<f32>(direct_share * outdoors);
        } else {
            direct_vis = vec3<f32>(cv.y * direct_share);
        }
    }

    if (clouds_bsm_active() && has_key && any(direct_vis > vec3<f32>(0.0))) {
        let inv_vox = 1000.0 / max(sky.voxel_size, 1e-4);
        let w_mid = eye + d * (s_mid * inv_vox);
        let p_mid_m = cloud_world_m_from_voxel(w_mid, sky.voxel_size, clouds.bsm_right.w);
        direct_vis *= cloud_bsm_transmittance(cloud_bsm_in, p_mid_m);
    }

    var total_ext = m.extinction;
    var total_s = ((sun_s.direct + moon_s.direct) * direct_vis
        + (sun_s.ambient + moon_s.ambient) * outdoors) * sky.view_scale;

    // Shadowed far ground mist (`> 96 m` when `froxel_on`, `> 0 m` when volumetrics are off):
    // integrates both Rayleigh/Mie-tinted sky ambient (`E_sky(+z) / PI`) and column-shadowed
    // direct sun scatter into `aerial_out`, retiring unshadowed screen-space mist wall bloom.
    if (!include_near_direct && sky.mist.x > 0.0 && far_share > 0.0 && outdoors > 0.0) {
        let h_m = h * 1000.0;
        let above_m = max(h_m - sky.mist.z, 0.0);
        let mist_sig_km = (sky.mist.x * 1000.0) * exp(-above_m / sky.mist.y) * far_share * outdoors;
        if (mist_sig_km > 1e-6) {
            total_ext += vec3<f32>(mist_sig_km);
            let rm_share = clamp(
                0.125 + 0.30 / (1.0 + 0.06 * max(eff_sky_haze - 1.0, 0.0)),
                0.0,
                0.75,
            );
            let ambient_tint = mix(vec3<f32>(1.0), vec3<f32>(0.74, 0.98, 1.42), rm_share);
            var mist_l = ambient_tint * (0.60 * aerial_sky_e[5].xyz * (1.0 / PI));
            if (has_key && any(direct_vis > vec3<f32>(0.0))) {
                let cos_sun = dot(d, sky.key_dir);
                let gm = sky.mist.w;
                let km = max(1.0 + gm * gm - 2.0 * gm * cos_sun, 1e-4);
                let phase_m = (1.0 - gm * gm) / (4.0 * PI * km * sqrt(km));
                let slant = exp(-mist_depth(max(h_m, sky.mist.z), sky.key_dir.z, MIST_FAR_M));
                let sun_tint = mix(
                    ambient_tint,
                    vec3<f32>(1.04, 1.00, 0.94),
                    clamp(cos_sun, 0.0, 1.0) * 0.65,
                );
                let vis_unscaled = direct_vis / max(direct_share, 1e-6);
                mist_l += sky.key_e * transmittance(max(h_m, 0.0), sky.key_dir.z) * sun_tint
                    * (slant * phase_m) * vis_unscaled;
            }
            total_s += mist_sig_km * mist_l * sky.view_scale;
        }
    }

    let ext = max(total_ext, vec3<f32>(1e-9));
    (*acc).l += (*acc).tv * total_s * one_minus_exp(total_ext * dt) / ext;
    (*acc).tv *= exp(-total_ext * dt);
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
    if (far.levels > 5u || any(gid.xy >= vec2<u32>(AERIAL_XY))) {
        return;
    }
    let eye = params.views[0].origin;
    let d = aerial_dir((vec2<f32>(gid.xy) + 0.5) / f32(AERIAL_XY));
    let cell_max_hit_km = aerial_cell_max_hit_km(gid.xy);
    var acc = AerialSum(vec3<f32>(0.0), vec3<f32>(1.0));
    var s0 = 0.0;
    for (var k = 1u; k <= AERIAL_XY; k++) {
        let x = f32(k) / f32(AERIAL_XY);
        let s1 = AERIAL_DEPTH_KM * x * x;
        aerial_step(&acc, eye, gid.xy, k, aerial_r(), d, s0, s1, false, cell_max_hit_km);
        s0 = s1;
        textureStore(aerial_out, vec2<i32>(gid.xy + vec2<u32>((k - 1u) * AERIAL_XY, 0u)), aerial_texel(acc));
    }
}

@compute @workgroup_size(8, 8, 1)
fn sky_aerial_brute(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (far.levels > 5u || any(gid.xy >= params.size)) {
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
        aerial_step(&acc, ray.o, vec2<u32>(0u), k, aerial_r(), ray.d, s0, s1, true, 0.0);
        s0 = s1;
    }
    textureStore(aerial_out, vec2<i32>(gid.xy), aerial_texel(acc));
}
