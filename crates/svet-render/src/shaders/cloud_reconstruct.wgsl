// Quarter-res temporal reconstruction for the `2x2` amortised cumulus shell (`ADR-0030`,
// `Plan 0187`). Compiled after `common.wgsl` and `clouds_common.wgsl`.
// Reprojects non-marched sub-pixels using cloud front depth and wind velocity, clamps history
// to the freshly marched spatial neighborhood, and falls back to spatial neighbor fill on
// disocclusion or history invalidation (`0` `NaN`/`Inf`).
//
// Bindings, group 2:
//   0  texture_2d<f32>      march_color_in   this frame's freshly marched quarter-res colour + T
//   1  texture_2d<f32>      march_depth_in   this frame's freshly marched cloud depth (m)
//   2  texture_2d<f32>      hist_color_in    previous frame's reconstructed colour + T
//   3  texture_2d<f32>      hist_depth_in    previous frame's reconstructed depth (m)
//   4  storage texture 2d   out_color        current frame's reconstructed colour + T
//   5  storage texture 2d   out_depth        current frame's reconstructed depth (m)

@group(2) @binding(0) var march_color_in: texture_2d<f32>;
@group(2) @binding(1) var march_depth_in: texture_2d<f32>;
@group(2) @binding(2) var hist_color_in: texture_2d<f32>;
@group(2) @binding(3) var hist_depth_in: texture_2d<f32>;
@group(2) @binding(4) var out_color: texture_storage_2d<rgba16float, write>;
@group(2) @binding(5) var out_depth: texture_storage_2d<r32float, write>;

fn cloud_recon_offset(frame_idx: u32) -> vec2<u32> {
    let m = frame_idx & 3u;
    let x = select(0u, 1u, m == 1u || m == 2u);
    let y = select(0u, 1u, m == 1u || m == 3u);
    return vec2<u32>(x, y);
}

@compute @workgroup_size(8, 8, 1)
fn cloud_reconstruct(@builtin(global_invocation_id) gid: vec3<u32>) {
    let qw = clouds.grid.x;
    let qh = clouds.grid.y;
    if (gid.x >= qw || gid.y >= qh) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    if (!clouds_cumulus_active()) {
        textureStore(out_color, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        textureStore(out_depth, px, vec4<f32>(0.0));
        return;
    }

    let hist_valid = (clouds.grid.w & 1u) != 0u;
    let inside_shell = (clouds.grid.w & 2u) != 0u;
    let full_rate = inside_shell || !hist_valid || clouds_every_pixel();
    let off = cloud_recon_offset(clouds.grid.z);
    let is_fresh = full_rate || ((gid.x & 1u) == off.x && (gid.y & 1u) == off.y);

    if (is_fresh) {
        let fresh_c = textureLoad(march_color_in, px, 0);
        let fresh_d = textureLoad(march_depth_in, px, 0).x;
        textureStore(out_color, px, fresh_c);
        textureStore(out_depth, px, vec4<f32>(fresh_d, 0.0, 0.0, 0.0));
        return;
    }

    // Gather freshly marched neighbors in the surrounding 2x2 blocks for spatial fallback and
    // neighborhood clamping (eliminates disocclusion ghosts on fast camera turns).
    let max_q = vec2<i32>(i32(qw) - 1, i32(qh) - 1);
    let block_base = vec2<i32>(gid.xy & vec2<u32>(~1u)) + vec2<i32>(off);
    let c0 = clamp(block_base, vec2<i32>(0), max_q);
    var n_min = vec4<f32>(1e9);
    var n_max = vec4<f32>(-1e9);
    var fallback_c = textureLoad(march_color_in, c0, 0);
    var fallback_d = textureLoad(march_depth_in, c0, 0).x;
    var w_sum = 0.0;
    var c_sum = vec4<f32>(0.0);
    var d_sum = 0.0;

    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let nb = clamp(block_base + vec2<i32>(dx * 2, dy * 2), vec2<i32>(0), max_q);
            let sc = textureLoad(march_color_in, nb, 0);
            let sd = textureLoad(march_depth_in, nb, 0).x;
            n_min = min(n_min, sc);
            n_max = max(n_max, sc);
            let dist2 = f32((nb.x - px.x) * (nb.x - px.x) + (nb.y - px.y) * (nb.y - px.y));
            let w = 1.0 / (1.0 + dist2);
            c_sum += sc * w;
            d_sum += sd * w;
            w_sum += w;
        }
    }
    if (w_sum > 0.0) {
        fallback_c = c_sum / w_sum;
        fallback_d = d_sum / w_sum;
    }

    // Reproject world cloud point (or far sky direction when depth == 0) through `prev_views[0]`.
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(f32(qw), f32(qh));
    let full_xy = clamp(uv * vec2<f32>(params.size), vec2<f32>(0.0), vec2<f32>(params.size) - 0.5);
    let ray = pixel_ray_offset(vec2<u32>(full_xy), fract(full_xy) - 0.5);
    let prev_v = params.prev_views[0];
    let vox_m = max(params.voxel_size, 1e-4);
    let reproj_dist_vox = select(1.0e5, fallback_d / vox_m, fallback_d > 10.0);
    let p_world = ray.o + ray.d * reproj_dist_vox;
    let q_prev = reproject_centered(prev_v, params.views[0].jitter, p_world);
    let prev_uv = q_prev / vec2<f32>(params.size);

    let in_bounds = q_prev.x >= 0.0
        && prev_uv.x >= 0.0 && prev_uv.x <= 1.0
        && prev_uv.y >= 0.0 && prev_uv.y <= 1.0;

    var out_c = fallback_c;
    var out_d = fallback_d;
    if (in_bounds) {
        let h_c = cloud_sample_2d_clamped(hist_color_in, prev_uv);
        let h_d = cloud_sample_2d_clamped(hist_depth_in, prev_uv).x;
        // Pad clamp box slightly so sub-pixel edges stay crisp without over-blurring.
        let pad = max((n_max - n_min) * 0.15, vec4<f32>(0.02));
        out_c = clamp(h_c, max(n_min - pad, vec4<f32>(0.0)), n_max + pad);
        out_d = select(fallback_d, h_d, h_d > 0.0);
    }

    out_c = vec4<f32>(
        clamp(out_c.rgb, vec3<f32>(0.0), vec3<f32>(65504.0)),
        clamp(out_c.a, 0.0, 1.0),
    );
    textureStore(out_color, px, out_c);
    textureStore(out_depth, px, vec4<f32>(max(out_d, 0.0), 0.0, 0.0, 0.0));
}
