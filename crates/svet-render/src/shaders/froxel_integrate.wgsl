// Walk-free depth-bounds and front-to-back Beer-Lambert integration passes for the world-meter
// 3D froxel participating-media pipeline (ADR-0133, Plan 0180).
//
// Joined alone after `common.wgsl` by `froxel_depth` and `froxel_integrate` (so neither pass
// compiles `walk.wgsl` or `sky_atmosphere.wgsl`), and joined ahead of `froxel.wgsl` by
// `froxel_scatter`.
//
// 1. `froxel_depth` (@workgroup_size(8, 8, 1) over W x H):
//    Group 2:
//      0  texture_2d<f32>                 froxel_hit_pos      current hit_pos (rgba32float)
//      1  texture_2d<f32>                 froxel_prev_hit_pos previous hit_pos (rgba32float)
//      2  texture_storage_2d<rg32float>   froxel_depth_out    (tile_max_t_m, prev_tile_max_t_m)
//      3  uniform                         froxel_u            FroxelUniform
//
// 2. `froxel_integrate` (@workgroup_size(8, 8, 1) over W x H):
//    Group 2:
//      3  uniform                         froxel_u            FroxelUniform
//      9  texture_3d<f32>                 scatter_in          current scatter_hist (rgba16float)
//     10  texture_storage_3d<rgba16float> froxel_acc_out      integrated (L_pre_exposed, T)

struct MediaVolumeGpu {
    center_m: vec3<f32>,
    density: f32,
    half_extents_m: vec3<f32>,
    phase_g: f32,
    albedo: vec3<f32>,
    falloff_m: f32,
    emission: vec3<f32>,
    noise_amp: f32,
    velocity_m_s: vec3<f32>,
    noise_scale_m: f32,
    therm_params: vec3<f32>,
    flags: u32,
};

struct FroxelEditBoxGpu {
    // xyz = inclusive lower voxel corner, w = local decay age in frames (0..7).
    min_age: vec4<f32>,
    // xyz = exclusive upper voxel corner (max + 1), w = 0.
    max_pad: vec4<f32>,
};

struct FroxelUniform {
    // xyz = (W, H, D), w = active MediaVolume count (0..=32).
    grid_count: vec4<u32>,
    // (near_m = 0.5, far_m = 96.0, log_ratio = ln(far / near), inv_log_ratio).
    slice_params: vec4<f32>,
    // (time_s, dt_s, dust_scale, valley_scale).
    env_params: vec4<f32>,
    // (rayleigh_mie_mix, hollow_depth_m, history_valid, still_frames).
    tune_params: vec4<f32>,
    volumes: array<MediaVolumeGpu, 32>,
    // x = active edit boxes (0..=8), y = frozen IGN rest frame index.
    edit_count: vec4<u32>,
    edit_boxes: array<FroxelEditBoxGpu, 8>,
};

// `froxel_depth` group-2 bindings.
@group(2) @binding(0) var froxel_hit_pos: texture_2d<f32>;
@group(2) @binding(1) var froxel_prev_hit_pos: texture_2d<f32>;
@group(2) @binding(2) var froxel_depth_out: texture_storage_2d<rg32float, write>;
@group(2) @binding(3) var<uniform> froxel_u: FroxelUniform;

// `froxel_integrate` group-2 bindings.
@group(2) @binding(9) var scatter_in: texture_3d<f32>;
@group(2) @binding(10) var froxel_acc_out: texture_storage_3d<rgba16float, write>;

fn froxel_voxel_m() -> f32 {
    return select(0.10, params.voxel_size, params.voxel_size > 0.0);
}

fn froxel_z_at(slice: f32, depth_slices: u32) -> f32 {
    let inv_d = 1.0 / f32(max(depth_slices, 1u));
    return froxel_u.slice_params.x * exp((slice * inv_d) * froxel_u.slice_params.z);
}

fn froxel_slice_at(dist_m: f32, depth_slices: u32) -> f32 {
    let near_m = max(froxel_u.slice_params.x, 1e-4);
    return log(max(dist_m, near_m) / near_m) * froxel_u.slice_params.w * f32(max(depth_slices, 1u));
}

fn froxel_center_pixel(gx: u32, gy: u32, grid_xy: vec2<u32>) -> vec2<i32> {
    let v = params.views[0];
    let uv = (vec2<f32>(f32(gx), f32(gy)) + 0.5) / vec2<f32>(max(grid_xy, vec2<u32>(1u)));
    let px = vec2<f32>(v.rect.xy) + uv * vec2<f32>(v.rect.zw) - v.jitter;
    return clamp(
        vec2<i32>(floor(px)),
        vec2<i32>(0),
        vec2<i32>(params.size) - vec2<i32>(1),
    );
}

@compute @workgroup_size(8, 8, 1)
fn froxel_depth(@builtin(global_invocation_id) gid: vec3<u32>) {
    let grid_xy = froxel_u.grid_count.xy;
    if (any(gid.xy >= grid_xy)) {
        return;
    }
    let vox_m = froxel_voxel_m();
    let far_m = froxel_u.slice_params.y;
    let v = params.views[0];
    let x0 = i32(v.rect.x + (gid.x * v.rect.z) / grid_xy.x) - 1;
    let x1 = max(
        i32(v.rect.x + ((gid.x + 1u) * v.rect.z + grid_xy.x - 1u) / grid_xy.x) + 1,
        x0 + 1,
    );
    let y0 = i32(v.rect.y + (gid.y * v.rect.w) / grid_xy.y) - 1;
    let y1 = max(
        i32(v.rect.y + ((gid.y + 1u) * v.rect.w + grid_xy.y - 1u) / grid_xy.y) + 1,
        y0 + 1,
    );
    let sx = max((x1 - x0) / 12, 1);
    let sy = max((y1 - y0) / 12, 1);
    let hi = vec2<i32>(params.size) - vec2<i32>(1);
    let raw_cap = far_m / vox_m;
    let center_px = froxel_center_pixel(gid.x, gid.y, grid_xy);
    let raw_center = textureLoad(froxel_hit_pos, center_px, 0).w;
    var max_raw = select(raw_cap, min(raw_center, raw_cap), raw_center < BIG);
    let raw_prev = textureLoad(froxel_prev_hit_pos, center_px, 0).w;
    var prev_raw = select(raw_cap, min(raw_prev, raw_cap), raw_prev < BIG);
    for (var py = y0; py < y1; py += sy) {
        if (max_raw >= raw_cap && prev_raw >= raw_cap) {
            break;
        }
        let cy = clamp(py, 0, hi.y);
        for (var px = x0; px < x1; px += sx) {
            let q = vec2<i32>(clamp(px, 0, hi.x), cy);
            let raw_t = textureLoad(froxel_hit_pos, q, 0).w;
            max_raw = max(max_raw, select(raw_cap, min(raw_t, raw_cap), raw_t < BIG));
            let raw_p = textureLoad(froxel_prev_hit_pos, q, 0).w;
            prev_raw = max(prev_raw, select(raw_cap, min(raw_p, raw_cap), raw_p < BIG));
            if (max_raw >= raw_cap && prev_raw >= raw_cap) {
                break;
            }
        }
    }
    let max_t_m = min(max_raw * vox_m, far_m);
    let prev_t_m = min(prev_raw * vox_m, far_m);
    textureStore(
        froxel_depth_out,
        vec2<i32>(gid.xy),
        vec4<f32>(max_t_m, prev_t_m, 0.0, 0.0),
    );
}

@compute @workgroup_size(8, 8, 1)
fn froxel_integrate(@builtin(global_invocation_id) gid: vec3<u32>) {
    let grid = froxel_u.grid_count.xyz;
    if (any(gid.xy >= grid.xy)) {
        return;
    }
    var acc_l = vec3<f32>(0.0);
    var acc_t = 1.0;
    var t0_m = froxel_z_at(0.0, grid.z);
    for (var z = 0u; z < grid.z; z++) {
        let t1_m = froxel_z_at(f32(z + 1u), grid.z);
        let dz = max(t1_m - t0_m, 0.0);
        t0_m = t1_m;
        let sc = textureLoad(scatter_in, vec3<i32>(i32(gid.x), i32(gid.y), i32(z)), 0);
        let s_rgb = clamp(sc.xyz, vec3<f32>(0.0), vec3<f32>(HDR_MAX));
        let sigma_t = max(sc.w, 0.0);
        let tau = sigma_t * dz;
        // NaN-safe analytical Beer-Lambert slice integral (ADR-0076): avoids 0.0 / 0.0 when
        // sigma_t == 0 while still integrating pure emission or additive dust motes over dz.
        var eff_len = dz * (1.0 - 0.5 * tau);
        if (tau >= 1e-4) {
            eff_len = (1.0 - exp(-tau)) / max(sigma_t, 1e-6);
        }
        acc_l = clamp(acc_l + acc_t * s_rgb * eff_len, vec3<f32>(0.0), vec3<f32>(HDR_MAX));
        acc_t = clamp(acc_t * exp(-tau), 0.0, 1.0);
        textureStore(
            froxel_acc_out,
            vec3<i32>(i32(gid.x), i32(gid.y), i32(z)),
            vec4<f32>(acc_l, acc_t),
        );
    }
}
