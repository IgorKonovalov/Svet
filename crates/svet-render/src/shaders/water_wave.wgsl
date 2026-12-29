// Toroidal 2D shallow-water heightfield and bathymetry cache (ADR-0135, Plan 0184 Phase 2):
//   - `water_bathy` scans resident `LIQUID` columns from the world mirror into a `512 x 512`
//     (`0.15 m` texel, `76.8 m x 76.8 m`) toroidal `Rg32Float` bathymetry cache `(z_surf_m, H_m)`
//     on initial liquid encode, toroidal scroll, streaming uploads or edit invalidations, clearing
//     wave state on newly scrolled-in or solidified cells while preserving active waves elsewhere.
//   - `water_wave_step` integrates the conservative variable-depth 2D linearized shallow-water
//     wave PDE (`d eta / dt = v_z + S`, `d v_z / dt = div(c^2 grad eta) - gamma v_z - kappa eta`)
//     with depth-shoaling phase speed `c = sqrt(g * clamp(H, H_min, 3.0))`, homogeneous Neumann
//     reflection (`flux = 0`) at solid shorelines/piers (`H <= 0`) and elevation steps, up to 64
//     `WaveImpulse` splash/wake sources, and a `4.0 m` absorbing outer border sponge.
//
// Bindings, group 2:
//   0  storage texture  ww_bathy_out  rg32float (write): `(z_surf_m, depth_H_m)` (`water_bathy`)
//   1  texture_2d<f32>  ww_state_in   rg32float: previous `(eta_m, v_z_m_s)`
//   2  storage texture  ww_state_out  rg32float (write): next `(eta_m, v_z_m_s)`
//   3  uniform          ww_uni        `WaterWaveUniform`: toroidal origins, substep dt, dirty
//                                     boxes and up to 64 `WaveImpulse`s
//   5  texture_2d<f32>  ww_bathy_in   rg32float: cached `(z_surf_m, depth_H_m)` (`water_wave_step`)

struct WwImpulse {
    pos_z_r: vec4<f32>,
    dv_vel_pad: vec4<f32>,
};

struct WaterWaveUniform {
    origins: vec4<i32>,
    step_params: vec4<f32>,
    counts: vec4<u32>,
    dirty_boxes: array<vec4<i32>, 16>,
    impulses: array<WwImpulse, 64>,
};

@group(2) @binding(0) var ww_bathy_out: texture_storage_2d<rg32float, write>;
@group(2) @binding(1) var ww_state_in: texture_2d<f32>;
@group(2) @binding(2) var ww_state_out: texture_storage_2d<rg32float, write>;
@group(2) @binding(3) var<uniform> ww_uni: WaterWaveUniform;
@group(2) @binding(5) var ww_bathy_in: texture_2d<f32>;

const WW_TEXEL_M: f32 = 0.15;
const WW_INV_DX2: f32 = 1.0 / (0.15 * 0.15);
const WW_H_MIN_M: f32 = 0.08;
const WW_H_MAX_M: f32 = 3.0;
const WW_SCAN_DEPTH_M: f32 = 4.0;
const WW_GAMMA: f32 = 0.26;
const WW_KAPPA: f32 = 0.10;
const WW_SPONGE_WIDTH_M: f32 = 4.0;
const WW_SPONGE_RATE_MAX: f32 = 46.0;
const WW_MAX_ETA_M: f32 = 0.45;
const WW_MAX_VZ_M_S: f32 = 5.5;
const WW_ELEV_GATE_M: f32 = 0.35;

// Fast-math-proof IEEE-754 finite guard: zeroes NaN and +-Inf via integer exponent mask.
fn ww_finite(x: f32) -> f32 {
    let finite = (bitcast<u32>(x) & 0x7F800000u) != 0x7F800000u;
    return select(0.0, x, finite);
}

fn ww_wrap(g_xy: vec2<i32>) -> vec2<i32> {
    return g_xy & vec2<i32>(i32(WATER_WAVE_RES) - 1);
}

fn ww_in_dirty_boxes(g_xy: vec2<i32>, box_count: u32) -> bool {
    let n = min(box_count, 16u);
    for (var i = 0u; i < n; i++) {
        let b = ww_uni.dirty_boxes[i];
        if (g_xy.x >= b.x && g_xy.x <= b.z && g_xy.y >= b.y && g_xy.y <= b.w) {
            return true;
        }
    }
    return false;
}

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

fn ww_sponge_rate(rel_xy: vec2<i32>) -> f32 {
    let last = i32(WATER_WAVE_RES) - 1;
    let d_tex = min(min(rel_xy.x, last - rel_xy.x), min(rel_xy.y, last - rel_xy.y));
    let edge_m = (f32(max(d_tex, 0)) + 0.5) * WW_TEXEL_M;
    if (edge_m >= WW_SPONGE_WIDTH_M) {
        return 0.0;
    }
    let u = clamp(1.0 - edge_m / WW_SPONGE_WIDTH_M, 0.0, 1.0);
    return WW_SPONGE_RATE_MAX * u * u;
}

// Conservative variable-depth face flux `0.5 * (c_c^2 + c_n^2) * (eta_n - eta_c)` across one
// cardinal neighbor `g_n`. Solid shorelines/piers (`H_n <= 0`) and distinct water elevations
// (`|z_n - z_c| >= 0.35 m`) enforce homogeneous Neumann zero-flux reflection (`0.0`).
fn ww_face_flux(
    g_n: vec2<i32>,
    origin: vec2<i32>,
    z_c: f32,
    c2_c: f32,
    eta_c: f32,
    g_acc: f32,
) -> f32 {
    let rel_n = g_n - origin;
    let res_i = i32(WATER_WAVE_RES);
    if (rel_n.x <= 0 || rel_n.x >= res_i - 1 || rel_n.y <= 0 || rel_n.y >= res_i - 1) {
        return c2_c * (0.0 - eta_c);
    }
    let uv_n = ww_wrap(g_n);
    let b_n = textureLoad(ww_bathy_in, uv_n, 0);
    if (b_n.y <= 0.0 || abs(b_n.x - z_c) >= WW_ELEV_GATE_M) {
        return 0.0;
    }
    let c2_n = g_acc * clamp(b_n.y, WW_H_MIN_M, WW_H_MAX_M);
    let eta_n = ww_finite(textureLoad(ww_state_in, uv_n, 0).x);
    return 0.5 * (c2_c + c2_n) * (eta_n - eta_c);
}

@compute @workgroup_size(8, 8, 1)
fn water_wave_step(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= WATER_WAVE_RES || gid.y >= WATER_WAVE_RES) {
        return;
    }
    let rel = vec2<i32>(gid.xy);
    let origin = ww_uni.origins.xy;
    let g_xy = origin + rel;
    let uv_c = ww_wrap(g_xy);
    let res_i = i32(WATER_WAVE_RES);
    // Outer 1-texel guard ring inside the 4.0 m sponge prevents any flux from crossing the
    // toroidal wrap seam between rel = 0 and rel = 511.
    if (rel.x <= 0 || rel.x >= res_i - 1 || rel.y <= 0 || rel.y >= res_i - 1) {
        textureStore(ww_state_out, uv_c, vec4<f32>(0.0));
        return;
    }
    let b_c = textureLoad(ww_bathy_in, uv_c, 0);
    let h_c = b_c.y;
    if (h_c <= 0.0) {
        textureStore(ww_state_out, uv_c, vec4<f32>(0.0));
        return;
    }
    let s_c = textureLoad(ww_state_in, uv_c, 0);
    var eta = ww_finite(s_c.x);
    var vz = ww_finite(s_c.y);

    let dt = ww_uni.step_params.x;
    let g_acc = max(ww_uni.step_params.y, 0.0);
    let c2_c = g_acc * clamp(h_c, WW_H_MIN_M, WW_H_MAX_M);
    let z_c = b_c.x;

    let fx_p = ww_face_flux(g_xy + vec2<i32>(1, 0), origin, z_c, c2_c, eta, g_acc);
    let fx_m = ww_face_flux(g_xy - vec2<i32>(1, 0), origin, z_c, c2_c, eta, g_acc);
    let fy_p = ww_face_flux(g_xy + vec2<i32>(0, 1), origin, z_c, c2_c, eta, g_acc);
    let fy_m = ww_face_flux(g_xy - vec2<i32>(0, 1), origin, z_c, c2_c, eta, g_acc);
    let div_c2_grad = (fx_p + fx_m + fy_p + fy_m) * WW_INV_DX2;

    if (dt > 0.0) {
        var src_eta_rate = 0.0;
        var src_vz_acc = 0.0;
        let p_xy_m = (vec2<f32>(g_xy) + vec2<f32>(0.5)) * WW_TEXEL_M;
        let n_imp = min(ww_uni.counts.z, MAX_WATER_IMPULSES);
        for (var i = 0u; i < n_imp; i++) {
            let imp = ww_uni.impulses[i];
            if (abs(z_c - imp.pos_z_r.z) > 0.75) {
                continue;
            }
            let r_raw = max(imp.pos_z_r.w, WW_TEXEL_M);
            let sigma = clamp(0.85 * r_raw, 0.40, 3.2);
            let d = p_xy_m - imp.pos_z_r.xy;
            let r2 = dot(d, d);
            let inv_s2 = 1.0 / (sigma * sigma);
            let u = 0.5 * r2 * inv_s2;
            if (u > 10.0) {
                continue;
            }
            let gauss = exp(-u);
            let inv_area = inv_s2 * (0.5 / PI);
            src_eta_rate += 1.30 * imp.dv_vel_pad.x * inv_area * gauss;
            let v_xy = imp.dv_vel_pad.yz;
            if (dot(v_xy, v_xy) > 1e-4) {
                let dipole = dot(d, v_xy) * inv_s2;
                src_vz_acc += 1.05 * min(r_raw, 1.5) * dipole * gauss;
            }
        }
        let sponge = ww_sponge_rate(rel);
        let damp_v = 1.0 / (1.0 + (WW_GAMMA + sponge) * dt);
        vz = (vz + dt * (div_c2_grad - WW_KAPPA * eta + src_vz_acc)) * damp_v;
        let damp_e = 1.0 / (1.0 + sponge * dt);
        eta = (eta + dt * (vz + src_eta_rate)) * damp_e;
    }

    eta = clamp(ww_finite(eta), -WW_MAX_ETA_M, WW_MAX_ETA_M);
    vz = clamp(ww_finite(vz), -WW_MAX_VZ_M_S, WW_MAX_VZ_M_S);
    textureStore(ww_state_out, uv_c, vec4<f32>(eta, vz, 0.0, 0.0));
}
