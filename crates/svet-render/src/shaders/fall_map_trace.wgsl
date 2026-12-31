// Dirty-tile 0.2 m weather FallMap downward slanted trace (`fall_map_trace`), separated from
// `fall_map.wgsl` so `fall_map_close` and `fall_map_scatter` compile without `MIRROR_WGSL` or
// `WALK_WGSL` (`ADR-0031`, `Plan 0036` Phase 2, `Plan 0218` Phase 4).
//
// Compiled after `common.wgsl`, `mirror.wgsl`, `lod_origin_camera.wgsl`, `walk.wgsl`,
// `weather.wgsl` and `fall_map.wgsl`. Runs with `sentinel` bound at `@group(0) @binding(23)`
// so the target `Rg32Float` map in `@group(2)` never aliases group 0.

// Earliest translucent or liquid voxel hit along `o + d * t` for `0 <= t < t_end`, so lakes
// stop precipitation at the water surface and stained-glass roofs shelter interiors.
fn fall_translucent_t(o: vec3<f32>, d: vec3<f32>, t_end: f32) -> f32 {
    if (t_end <= 0.0) {
        return t_end;
    }
    let bmin_i = params.window_min * 64;
    let bmax_i = (params.window_min + params.window_size) * 64;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let entry = enter_window(o, d, inv);
    if (!entry.found) {
        return t_end;
    }
    reset_walk();
    var t = entry.t;
    var v = entry.v;
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    for (var step = 0u; step < MAX_STEPS; step++) {
        if (any(v < bmin_i) || any(v >= bmax_i) || t >= t_end) {
            return t_end;
        }
        let c = tlookup(v);
        if (c.size == 0) {
            return t;
        }
        let size = select(c.cell, c.size, skips);
        let exit = exit_cell(o, d, inv, v, size);
        t = exit.t;
        v = exit.v;
    }
    return t_end;
}

// Far clip-level fallback height in metres when the near mirror window had no hit.
fn fall_far_z_m(u_xy_m: vec2<f32>, slant: vec2<f32>, z_ceil_m: f32, vox_m: f32) -> f32 {
    if (far.levels == 0u || far.window <= 0) {
        return FALL_VOID_Z;
    }
    if (abs(slant.x) < 1e-4 && abs(slant.y) < 1e-4) {
        let top = level_column_top(vec2<i32>(floor(u_xy_m / vox_m)));
        return select(FALL_VOID_Z, (f32(top) + 1.0) * vox_m, top != COLUMN_NONE_I);
    }
    let z_lo_m = z_ceil_m - 320.0;
    let steps = 64;
    let dz = (z_ceil_m - z_lo_m) / f32(steps);
    var prev_z = z_ceil_m;
    for (var i = 1; i <= steps; i++) {
        let z_m = z_ceil_m - f32(i) * dz;
        let xy_m = u_xy_m - slant * z_m;
        let top = level_column_top(vec2<i32>(floor(xy_m / vox_m)));
        if (top != COLUMN_NONE_I) {
            let h_m = (f32(top) + 1.0) * vox_m;
            if (z_m <= h_m) {
                var hi = prev_z;
                var lo = z_m;
                for (var b = 0; b < 5; b++) {
                    let mid = 0.5 * (hi + lo);
                    let m_xy = u_xy_m - slant * mid;
                    let mt = level_column_top(vec2<i32>(floor(m_xy / vox_m)));
                    let mh = select(FALL_VOID_Z, (f32(mt) + 1.0) * vox_m, mt != COLUMN_NONE_I);
                    if (mid <= mh) {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                return 0.5 * (hi + lo);
            }
        }
        prev_z = z_m;
    }
    return FALL_VOID_Z;
}

// Pass 1: downward slanted trace through `GpuWorld` (opaque + translucent/liquid) and far clip
// levels, writing `(z_top_m, z_top_m)` into the dirty tiles of `fall_out`.
// Dispatch: `[tile_count, 4, 4]` with `@workgroup_size(8, 8, 1)`.
@compute @workgroup_size(8, 8, 1)
fn fall_map_trace(
    @builtin(workgroup_id) wid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let slot = wid.x;
    if (i32(slot) >= fall_tiles.header.z) {
        return;
    }
    let tile = fall_tile_coord(slot);
    let lx = i32(wid.y * 8u + lid.x);
    let ly = i32(wid.z * 8u + lid.y);
    let gx = tile.x * FALL_TILE_EDGE + lx;
    let gy = tile.y * FALL_TILE_EDGE + ly;
    let tc = vec2<i32>(gx & FALL_RES_MASK, gy & FALL_RES_MASK);

    let cell_m = fall_tiles.params.w;
    let slant = fall_tiles.params.xy;
    let z_ceil_m = fall_tiles.params.z;
    let vox_m = select(0.10, params.voxel_size, params.voxel_size > 0.0);

    let u_xy_m = (vec2<f32>(f32(gx), f32(gy)) + 0.5) * cell_m;
    let zone_ceil = weather_zone_trace_ceiling(u_xy_m, slant);
    let in_zone = zone_ceil.y > 0.5;
    let trace_ceil_m = select(z_ceil_m, zone_ceil.x - 0.05, in_zone);
    let d = normalize(vec3<f32>(slant.x, slant.y, -1.0));
    let o = vec3<f32>((u_xy_m - slant * trace_ceil_m) / vox_m, trace_ceil_m / vox_m);

    march_material = false;
    let h = march(o, d, BIG, false);
    var t_hit = select(BIG, h.t, h.found);
    if (walk.saw_translucent) {
        t_hit = min(t_hit, fall_translucent_t(o, d, t_hit));
    }
    var z_top_m = FALL_VOID_Z;
    if (t_hit < BIG) {
        z_top_m = (o.z + d.z * t_hit) * vox_m;
    } else if (!in_zone) {
        z_top_m = fall_far_z_m(u_xy_m, slant, trace_ceil_m, vox_m);
    }
    textureStore(fall_out, tc, vec4<f32>(z_top_m, z_top_m, 0.0, 0.0));
}
