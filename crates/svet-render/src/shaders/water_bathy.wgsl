// Toroidal 2D shallow-water bathymetry scan (`water_bathy`), separated from `water_wave.wgsl`
// so `water_wave_step` compiles without `MIRROR_WGSL` or `WALK_WGSL` (ADR-0135, Plan 0218 Phase 4).
//
// Compiled after `common.wgsl`, `mirror.wgsl`, `lod_origin_camera.wgsl`, `walk.wgsl` and
// `water_wave.wgsl` (sharing `water_wave.wgsl`'s group-2 bindings and `WW_*` constants).

// Scans the near mirror column at global `0.15 m` texel `g_xy` from top to bottom for the
// highest uncapped `LIQUID` surface `(z_surf_m, depth_H_m)`. Columns holding solid terrain/rock
// return `(0.0, -1.0)` (reflective shore/obstacle boundary for both waves and surf foam);
// columns outside the resident mirror window or pure air return `(0.0, -2.0)` (still `H <= 0`
// for `water_wave_step`, but ignored by `liquid_surface_foam` so mirror edges never draw fake
// shoreline foam).
fn ww_scan_bathy(g_xy: vec2<i32>) -> vec2<f32> {
    let vox_m = max(params.voxel_size, 1e-4);
    let p_xy_vox = ((vec2<f32>(g_xy) + vec2<f32>(0.5)) * WW_TEXEL_M) / vox_m;
    let vx = i32(floor(p_xy_vox.x));
    let vy = i32(floor(p_xy_vox.y));
    let bmin = params.window_min * 64;
    let bmax = (params.window_min + params.window_size) * 64;
    if (vx < bmin.x || vx >= bmax.x || vy < bmin.y || vy >= bmax.y) {
        return vec2<f32>(0.0, -2.0);
    }
    reset_walk();
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    var vz = bmax.z - 1;
    for (var step = 0u; step < 512u; step++) {
        if (vz < bmin.z) {
            break;
        }
        let tc = tlookup(vec3<i32>(vx, vy, vz));
        if (tc.size > 0) {
            vz = (vz & (-tc.size)) - 1;
            continue;
        }
        if (!is_liquid(tc.material)) {
            vz -= max(tc.cell, 1);
            continue;
        }
        let z_top_vox = vz + 1;
        // A liquid voxel directly capped by an opaque solid ceiling (such as water under a
        // curtain pier piercing the surface) has no free air-water interface there.
        if (z_top_vox < bmax.z && solid_at(vec3<i32>(vx, vy, z_top_vox))) {
            let uniform_b = (walk.brick_entry & FULL_BIT) == 0u && skips;
            let step_sz = select(max(tc.cell, 1), 8 * max(tc.cell, 1), uniform_b);
            vz = (vz & (-step_sz)) - 1;
            continue;
        }
        let max_depth_vox = i32(ceil(WW_SCAN_DEPTH_M / vox_m)) + 1;
        let z_floor_limit = max(bmin.z, z_top_vox - max_depth_vox);
        var z_cur = vz;
        for (var dstep = 0u; dstep < 128u; dstep++) {
            if (z_cur < z_floor_limit) {
                break;
            }
            let dc = tlookup(vec3<i32>(vx, vy, z_cur));
            if (dc.size != 0 || !is_liquid(dc.material)) {
                break;
            }
            let uniform_b = (walk.brick_entry & FULL_BIT) == 0u && skips;
            if (uniform_b) {
                let bsz = 8 * max(dc.cell, 1);
                z_cur = (z_cur & (-bsz)) - 1;
            } else {
                z_cur -= max(dc.cell, 1);
            }
        }
        let z_bot_vox = max(z_cur + 1, z_floor_limit);
        let depth_m = f32(max(z_top_vox - z_bot_vox, 1)) * vox_m;
        return vec2<f32>(f32(z_top_vox) * vox_m, depth_m);
    }
    let solid_top = column_top_if_loaded(vec3<f32>(f32(vx) + 0.5, f32(vy) + 0.5, 0.0));
    if (solid_top != COLUMN_NONE_I) {
        return vec2<f32>(f32(solid_top + 1) * vox_m, -1.0);
    }
    return vec2<f32>(0.0, -2.0);
}

@compute @workgroup_size(8, 8, 1)
fn water_bathy(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= WATER_WAVE_RES || gid.y >= WATER_WAVE_RES) {
        return;
    }
    let rel = vec2<i32>(gid.xy);
    let origin = ww_uni.origins.xy;
    let prev_origin = ww_uni.origins.zw;
    let g_xy = origin + rel;
    let uv = ww_wrap(g_xy);
    let mode = ww_uni.counts.x;
    if (mode == 1u) {
        let bathy = ww_scan_bathy(g_xy);
        textureStore(ww_bathy_out, uv, vec4<f32>(bathy, 0.0, 0.0));
        textureStore(ww_state_out, uv, vec4<f32>(0.0));
        return;
    }
    let res_i = i32(WATER_WAVE_RES);
    let prev_rel = g_xy - prev_origin;
    let scrolled_in = prev_rel.x < 0 || prev_rel.x >= res_i || prev_rel.y < 0 || prev_rel.y >= res_i;
    let dirty = mode == 2u || scrolled_in || ww_in_dirty_boxes(g_xy, ww_uni.counts.y);
    let prev_state = textureLoad(ww_state_in, uv, 0);
    if (!dirty) {
        textureStore(ww_state_out, uv, prev_state);
        return;
    }
    let bathy = ww_scan_bathy(g_xy);
    textureStore(ww_bathy_out, uv, vec4<f32>(bathy, 0.0, 0.0));
    let keep = !scrolled_in && bathy.y > 0.0;
    let clean_prev = vec4<f32>(ww_finite(prev_state.x), ww_finite(prev_state.y), 0.0, 0.0);
    textureStore(ww_state_out, uv, select(vec4<f32>(0.0), clean_prev, keep));
}
