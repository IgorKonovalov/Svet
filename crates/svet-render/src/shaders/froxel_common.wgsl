// Shared volumetric media geometry, noise, stained-glass filtering and thermal plume helpers
// composed ahead of `froxel.wgsl` (`froxel_scatter`, ADR-0133, Plan 0180).
//
// Reads group-0 world mirror bindings (`params`, `far`, `column_map`, `sky`) and
// `froxel_integrate.wgsl` (`MediaVolumeGpu`). Declares no additional bind-group resources.

const MEDIA_SHAPE_MASK: u32 = 3u;
const MEDIA_SHAPE_BOX: u32 = 0u;
const MEDIA_SHAPE_SPHERE: u32 = 1u;
const MEDIA_SHAPE_PLUME: u32 = 2u;
const MEDIA_NO_SELF_SHADOW: u32 = 4u;
const MEDIA_THERMAL_BLACKBODY: u32 = 8u;

fn froxel_view_dir(v: View, uv: vec2<f32>) -> vec3<f32> {
    let hv = (v.tan_up + v.tan_down) * 0.5;
    let cv = (v.tan_up - v.tan_down) * 0.5;
    let nx = uv.x * v.unit_scale - v.unit_offset;
    let ny = uv.y * 2.0 - 1.0;
    return normalize(v.fwd + v.right * (nx * hv * v.aspect) - v.up * (ny * hv - cv));
}

fn froxel_point_in_window(w: vec3<f32>) -> bool {
    let bmin = vec3<f32>(params.window_min * 64);
    let bmax = vec3<f32>((params.window_min + params.window_size) * 64);
    return all(w >= bmin) && all(w < bmax);
}

fn froxel_column_open(p: vec3<f32>) -> bool {
    if (froxel_point_in_window(p)) {
        return above_column(p);
    }
    if (far.levels == 0u) {
        return true;
    }
    let top = level_column_top(vec2<i32>(floor(p.xy)));
    return top == COLUMN_NONE_I || p.z >= f32(top) + 1.0;
}

// Maximum opaque voxel z from mip 5 of `column_map` (folded with `level_columns` mip 5 when
// `far.levels > 0u` so `r_lod`-clipped `L1+` roofs are never skipped as open sky) across
// `[p_min, p_max]` when the box lies wholly inside the near mirror window, or `2147483647`
// when it straddles the near or clip-level window border.
fn froxel_window_mip5_max(p_min: vec2<f32>, p_max: vec2<f32>) -> i32 {
    let q_min = vec2<i32>(floor(p_min));
    let q_max = vec2<i32>(floor(p_max));
    let lo = params.window_min.xy * 64;
    let hi = (params.window_min.xy + params.window_size.xy) * 64 - vec2<i32>(1);
    if (any(q_min < lo) || any(q_max > hi)) {
        return 2147483647;
    }
    let c_lo = vec2<i32>(q_min.x >> 6u, q_min.y >> 6u);
    let c_hi = vec2<i32>(q_max.x >> 6u, q_max.y >> 6u);
    let w = params.window_size.xy;
    let m = window_min_mod().xy;
    var mx = COLUMN_NONE_I;
    for (var cy = c_lo.y; cy <= c_hi.y; cy++) {
        for (var cx = c_lo.x; cx <= c_hi.x; cx++) {
            let tile = wrap_rel2(vec2<i32>(cx, cy) - params.window_min.xy, m, w);
            mx = max(mx, textureLoad(column_map, tile, 5).x);
        }
    }
    if (far.levels > 0u) {
        let far_mx = level_columns_mip5_max(q_min, q_max);
        if (far_mx == 2147483647) {
            return 2147483647;
        }
        mx = max(mx, far_mx);
    }
    return mx;
}

fn froxel_window_exit_t(w: vec3<f32>, d: vec3<f32>) -> f32 {
    let bmin = vec3<f32>(params.window_min * 64);
    let bmax = vec3<f32>((params.window_min + params.window_size) * 64);
    let tx = select((bmin.x - w.x) / min(d.x, -1e-6), (bmax.x - w.x) / max(d.x, 1e-6), d.x >= 0.0);
    let ty = select((bmin.y - w.y) / min(d.y, -1e-6), (bmax.y - w.y) / max(d.y, 1e-6), d.y >= 0.0);
    let tz = (bmax.z - w.z) / max(d.z, 1e-6);
    return max(min(tx, min(ty, tz)), 0.0);
}

// Exact mip-5 chunk-column ceiling test along `w + d * [0, t_exit]` (`d.z > 0`): returns `true`
// only when `w.z + d.z * t_a >= mx + 2` holds on every 64-voxel segment inside the near window.
fn froxel_sun_clears_window_mip5(w: vec3<f32>, d: vec3<f32>, t_exit: f32) -> bool {
    if (t_exit <= 0.0) {
        return true;
    }
    if (t_exit > 832.0) {
        return false;
    }
    let lo = params.window_min.xy;
    let sz = params.window_size.xy;
    let hi = lo + sz - vec2<i32>(1);
    let m = window_min_mod().xy;
    var t_a = 0.0;
    while (t_a < t_exit) {
        let t_b = min(t_a + 64.0, t_exit);
        let p0 = w.xy + d.xy * t_a;
        let p1 = w.xy + d.xy * t_b;
        let c_lo = clamp(vec2<i32>(floor(min(p0, p1))) >> vec2<u32>(6u), lo, hi);
        let c_hi = clamp(vec2<i32>(floor(max(p0, p1))) >> vec2<u32>(6u), lo, hi);
        let z_floor = w.z + d.z * t_a;
        for (var cy = c_lo.y; cy <= c_hi.y; cy++) {
            for (var cx = c_lo.x; cx <= c_hi.x; cx++) {
                let tile = wrap_rel2(vec2<i32>(cx, cy) - lo, m, sz);
                let mx = textureLoad(column_map, tile, 5).x;
                if (mx != COLUMN_NONE_I && z_floor < f32(mx) + 2.0) {
                    return false;
                }
            }
        }
        t_a = t_b;
    }
    return true;
}

// Whether world point `w` sits in outdoor air rather than inside a closed room or under a narrow
// interior roof opening (e.g. a 1.6 m lantern oculus): `w` is above its own column and at least
// 3 of its 4 cardinal 45-degree arms (`1.1 m` and `2.2 m`) clear surrounding roofs.
fn froxel_point_outdoors(w: vec3<f32>, inv_vox_m: f32) -> bool {
    let s2 = 2.2 * inv_vox_m;
    let mx5 = froxel_window_mip5_max(w.xy - vec2<f32>(s2), w.xy + vec2<f32>(s2));
    if (mx5 < 2147483647 && w.z >= f32(mx5) + 1.0) {
        return true;
    }
    if (!froxel_column_open(w)) {
        return false;
    }
    let s1 = 1.1 * inv_vox_m;
    var open = 0u;
    for (var i = 0u; i < 4u; i++) {
        let sgn = select(-1.0, 1.0, (i & 1u) == 0u);
        let dir2 = select(vec2<f32>(0.0, sgn), vec2<f32>(sgn, 0.0), i < 2u);
        if (froxel_column_open(w + vec3<f32>(dir2 * s1, s1))
            && froxel_column_open(w + vec3<f32>(dir2 * s2, s2))) {
            open += 1u;
            if (open >= 3u) {
                return true;
            }
        } else if (open + (3u - i) < 3u) {
            return false;
        }
    }
    return open >= 3u;
}

// Terrain-hollow enclosure and hilltop drainage relief in physical metres (`vec2(enclosure_m,
// drop_m)`): compares 4 cardinal taps at `+-16 m` in `column_map` / `level_columns` against
// `w.z` and the local ground column so cold-air valley fog pools in enclosed basins/canyons while
// draining off convex exposed hilltops at equal altitude.
fn froxel_hollow_relief_m(w: vec3<f32>, top_here: i32, vox_m: f32, inv_vox_m: f32) -> vec2<f32> {
    let r1 = 16.0 * inv_vox_m;
    let offs = array<vec2<f32>, 4>(
        vec2<f32>(r1, 0.0),
        vec2<f32>(-r1, 0.0),
        vec2<f32>(0.0, r1),
        vec2<f32>(0.0, -r1),
    );
    let floor_z = select(w.z, f32(top_here), top_here != COLUMN_NONE_I);
    var rise_sum_m = 0.0;
    var drop_sum_m = 0.0;
    var valid_n = 0.0;
    for (var i = 0; i < 4; i++) {
        let top = column_top_if_loaded(vec3<f32>(w.xy + offs[i], w.z));
        if (top != COLUMN_NONE_I) {
            let ridge_m = max((f32(top) + 1.0 - w.z) * vox_m, 0.0);
            let drop_m = max((floor_z - f32(top)) * vox_m, 0.0);
            rise_sum_m += min(ridge_m, 32.0);
            drop_sum_m += min(drop_m, 24.0);
            valid_n += 1.0;
        }
    }
    if (valid_n <= 0.0) {
        return vec2<f32>(0.0);
    }
    return vec2<f32>(rise_sum_m / valid_n, drop_sum_m / valid_n);
}

fn froxel_hg_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let k = max(1.0 + g2 - 2.0 * g * cos_theta, 1e-4);
    return (1.0 - g2) / (4.0 * PI * k * sqrt(k));
}

// Interleaved Gradient Noise (Jimenez 2014 / Krupitskas volumetric-fog) with 8-stratum uniform
// temporal depth offset in `[0, 1)`, forming an exact 8-point slice quadrature over frames 0..7.
fn froxel_ign(gid: vec3<u32>, frame: u32) -> f32 {
    let px = vec2<f32>(
        f32(gid.x) + f32(gid.z & 7u) * 5.588238,
        f32(gid.y) + f32((gid.z >> 3u) & 7u) * 5.588238,
    );
    let spatial = fract(52.9829189 * fract(0.06711056 * px.x + 0.00583715 * px.y));
    let f = (frame + gid.z * 3u) & 7u;
    let vdc = ((f & 1u) << 2u) | (f & 2u) | ((f >> 2u) & 1u);
    return fract(spatial + f32(vdc) * 0.125);
}

// NaN-safe ray-segment vs AABB `[bmin, bmax]` test over `t in [t_min, t_max]` (Plan 0218 Phase 2).
fn froxel_ray_hits_box(
    o: vec3<f32>,
    d: vec3<f32>,
    bmin: vec3<f32>,
    bmax: vec3<f32>,
    t_min: f32,
    t_max: f32,
) -> bool {
    var t0 = t_min;
    var t1 = t_max;
    for (var k = 0; k < 3; k++) {
        let dk = d[k];
        let ok = o[k];
        if (abs(dk) < 1e-6) {
            if (ok < bmin[k] || ok > bmax[k]) {
                return false;
            }
        } else {
            let inv_d = 1.0 / dk;
            let ta = (bmin[k] - ok) * inv_d;
            let tb = (bmax[k] - ok) * inv_d;
            t0 = max(t0, min(ta, tb));
            t1 = min(t1, max(ta, tb));
            if (t0 > t1) {
                return false;
            }
        }
    }
    return t0 <= t1;
}

// Minimum decay age (`0..7`, or `1000u` when unaffected) across active local edit boxes whose
// dilated AABB intersects this froxel's view-ray cell or its sun / shadow-casting light ray cone
// (Plan 0218 Phase 2).
fn froxel_edit_min_age(
    view_o: vec3<f32>,
    view_d: vec3<f32>,
    w_center: vec3<f32>,
    t0_vox: f32,
    t1_vox: f32,
    lat_pad_vox: f32,
    cone_pad_vox: f32,
    has_key: bool,
) -> u32 {
    let n = min(froxel_u.edit_count.x, 8u);
    if (n == 0u) {
        return 1000u;
    }
    let l_count = min(lights.count, MAX_LIGHTS);
    var min_age = 1000u;
    for (var i = 0u; i < n; i++) {
        let eb = froxel_u.edit_boxes[i];
        let age = u32(max(eb.min_age.w, 0.0));
        if (age >= min_age) {
            continue;
        }
        let bmin = eb.min_age.xyz;
        let bmax = eb.max_pad.xyz;
        if (froxel_ray_hits_box(
            view_o,
            view_d,
            bmin - vec3<f32>(lat_pad_vox),
            bmax + vec3<f32>(lat_pad_vox),
            t0_vox,
            t1_vox,
        )) {
            min_age = age;
            if (min_age == 0u) {
                return 0u;
            }
            continue;
        }
        let cmin = bmin - vec3<f32>(cone_pad_vox);
        let cmax = bmax + vec3<f32>(cone_pad_vox);
        if (has_key && froxel_ray_hits_box(w_center, sky.key_dir, cmin, cmax, 0.0, BIG)) {
            min_age = age;
            if (min_age == 0u) {
                return 0u;
            }
            continue;
        }
        for (var li_idx = 0u; li_idx < l_count; li_idx++) {
            let li = lights.l[li_idx];
            if ((li.flags & (LIGHT_ON | LIGHT_SHADOWS)) != (LIGHT_ON | LIGHT_SHADOWS)
                || li.intensity <= 0.0) {
                continue;
            }
            let to_l = li.pos - w_center;
            let d2 = dot(to_l, to_l);
            if (light_window(li, d2) <= 0.0) {
                continue;
            }
            let dist = sqrt(max(d2, 1e-6));
            if (froxel_ray_hits_box(w_center, to_l / dist, cmin, cmax, 0.0, dist)) {
                min_age = age;
                if (min_age == 0u) {
                    return 0u;
                }
                break;
            }
        }
    }
    return min_age;
}

// Smooth 3D value noise in `[0, 1]` for local `MediaVolume`, valley fog and indoor dust wisps.
fn froxel_hash3(p: vec3<i32>) -> f32 {
    let ux = u32(p.x) * 73856093u;
    let uy = u32(p.y) * 19349663u;
    let uz = u32(p.z) * 83492791u;
    return f32(hash_u32(ux ^ uy ^ uz) >> 8u) / 16777216.0;
}

fn froxel_noise3(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = froxel_hash3(i);
    let n100 = froxel_hash3(i + vec3<i32>(1, 0, 0));
    let n010 = froxel_hash3(i + vec3<i32>(0, 1, 0));
    let n110 = froxel_hash3(i + vec3<i32>(1, 1, 0));
    let n001 = froxel_hash3(i + vec3<i32>(0, 0, 1));
    let n101 = froxel_hash3(i + vec3<i32>(1, 0, 1));
    let n011 = froxel_hash3(i + vec3<i32>(0, 1, 1));
    let n111 = froxel_hash3(i + vec3<i32>(1, 1, 1));
    let nx00 = mix(n000, n100, u.x);
    let nx10 = mix(n010, n110, u.x);
    let nx01 = mix(n001, n101, u.x);
    let nx11 = mix(n011, n111, u.x);
    let nxy0 = mix(nx00, nx10, u.y);
    let nxy1 = mix(nx01, nx11, u.y);
    return mix(nxy0, nxy1, u.z);
}

fn froxel_fbm3(p: vec3<f32>) -> f32 {
    return 0.65 * froxel_noise3(p) + 0.35 * froxel_noise3(p * 2.07 + vec3<f32>(17.3, -9.1, 5.7));
}

// Slowly drifting 3D indoor dust wisps (`[0.45, 1.60]`, mean ~1.02) across 2.4 m and 0.85 m
// 3D convection octaves so 2..4 m cathedral sunbeams show silky air structure without blotches.
fn froxel_indoor_wisp(w_m: vec3<f32>, time_s: f32) -> f32 {
    let drift1 = vec3<f32>(0.045, -0.028, 0.022) * time_s;
    let drift2 = vec3<f32>(-0.026, 0.034, 0.038) * time_s;
    let n1 = froxel_fbm3((w_m - drift1) / 2.40);
    let n2 = froxel_noise3((w_m - drift2) / 0.85 + vec3<f32>(11.7, 5.3, -8.9));
    let wisp = clamp(0.72 * n1 + 0.28 * n2, 0.0, 1.0);
    return 0.45 + 1.15 * smoothstep(0.22, 0.78, wisp);
}

// Metric 8-tap column shadow check out to 1.22 km (~12,200 voxels at 0.10 m) along `d_sun`
// past `p`.
fn froxel_far_sun_vis(p: vec3<f32>, d_sun: vec3<f32>, inv_vox_m: f32) -> f32 {
    if (d_sun.z <= 0.0) {
        return 0.0;
    }
    let dists_m = array<f32, 8>(4.0, 14.0, 36.0, 80.0, 170.0, 350.0, 680.0, 1220.0);
    var vis = 1.0;
    for (var i = 0; i < 8; i++) {
        let q = p + d_sun * (dists_m[i] * inv_vox_m);
        let top = column_top_if_loaded(q);
        if (top != COLUMN_NONE_I) {
            let clearance = q.z - f32(top);
            if (clearance <= -0.5) {
                return 0.0;
            }
            vis = min(vis, clamp((clearance + 0.5) * 0.5, 0.0, 1.0));
        }
    }
    return vis;
}

// Single shared `march` call site (`march_material = false`) so SPIR-V and LLVM IR compile the
// voxel walk once without inlining bit-plane material decoding per step (Plan 0173 Phase 2).
fn froxel_shadow_march(
    o: vec3<f32>,
    d: vec3<f32>,
    t_max: f32,
    coarse_start: f32,
    coarse_end: f32,
    brick_t: f32,
    use_sky_rule: bool,
) -> Hit {
    march_material = false;
    coarse_span = vec2<f32>(coarse_start, coarse_end);
    brick_coarse_t = brick_t;
    sky_rule = use_sky_rule;
    let hit = march(o, d, t_max, false);
    sky_rule = false;
    brick_coarse_t = BIG;
    coarse_span = vec2<f32>(BIG, -BIG);
    march_material = true;
    return hit;
}

// Deterministic metric tangent-plane filter over a stained-glass window at `p_glass`
// (Plan 0179 Phase 5): integrates a 5-tap (center + 4-ring checkerboard-rotated cross)
// physical-metre footprint around the glass crossing point so high-frequency `5 cm`
// stained-glass quarries and `<= 15 cm` lead cames produce silky, continuous jewel-toned
// volumetric shafts instead of RGB froxel confetti, while keeping `0.10 m`/`0.05 m`
// invariance and sharp stone pier/mullion shadows at half the cost of an 8-ring filter.
fn froxel_filter_glass(
    p_glass: vec3<f32>,
    ray_dir: vec3<f32>,
    center_vis: vec3<f32>,
    has_center: bool,
    t_sample_m: f32,
    inv_vox_m: f32,
    parity: u32,
) -> vec3<f32> {
    let a_ref = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(ray_dir.x) > 0.9);
    let tx = normalize(cross(a_ref, ray_dir));
    let ty = cross(ray_dir, tx);
    let r_vox = clamp(0.24 + 0.012 * t_sample_m, 0.26, 0.58) * inv_vox_m;
    let ang0 = select(0.0, 0.25 * PI, (parity & 1u) != 0u);
    var sum = select(vec3<f32>(0.0), clamp(center_vis, vec3<f32>(0.0), vec3<f32>(1.0)) * 0.28, has_center);
    for (var k = 0u; k < 4u; k++) {
        let ang = ang0 + f32(k) * (0.5 * PI);
        let p_k = p_glass + (tx * cos(ang) + ty * sin(ang)) * r_vox;
        let back = r_vox * 1.35 + 0.25 * inv_vox_m;
        let gt_k = translucent_transmit_dist(p_k - ray_dir * back, ray_dir, 2.0 * back);
        if (gt_k.w >= 0.0) {
            sum += 0.18 * clamp(gt_k.xyz, vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }
    return clamp(sum, vec3<f32>(0.0), vec3<f32>(1.0));
}

// Analytic self-shadow distance (in metres) from `w_m` toward unit direction `l_dir` inside `vol`.
fn froxel_volume_self_path_m(vol: MediaVolumeGpu, w_m: vec3<f32>, l_dir: vec3<f32>) -> f32 {
    if ((vol.flags & MEDIA_NO_SELF_SHADOW) != 0u || vol.density <= 0.0) {
        return 0.0;
    }
    let rel = w_m - vol.center_m;
    let shape = vol.flags & MEDIA_SHAPE_MASK;
    if (shape == MEDIA_SHAPE_SPHERE) {
        let r = vol.half_extents_m.x;
        let b = dot(rel, l_dir);
        let c = dot(rel, rel) - r * r;
        let disc = b * b - c;
        if (disc <= 0.0) {
            return 0.0;
        }
        return max(-b + sqrt(disc), 0.0);
    }
    let inv = select(vec3<f32>(1e6), 1.0 / l_dir, abs(l_dir) > vec3<f32>(1e-6));
    let t1 = (-vol.half_extents_m - rel) * inv;
    let t2 = (vol.half_extents_m - rel) * inv;
    let tmax = max(t1, t2);
    return max(min(min(tmax.x, tmax.y), tmax.z), 0.0);
}

// Solid occupancy test at physical world coordinate `p_m` (metres; Plan 0181 Phase 1).
fn froxel_solid_at_m(p_m: vec3<f32>, inv_vox_m: f32) -> bool {
    let p = p_m * inv_vox_m;
    let v = vec3<i32>(floor(p));
    if (froxel_point_in_window(p)) { return mirror_solid_at(v); }
    return solid_at(v);
}

// Horizontally divergence-free curl swirl (`xy`) at the band-limited macro plume scale.
fn froxel_plume_curl(p: vec3<f32>) -> vec2<f32> {
    let eps = 0.25;
    let s0 = froxel_noise3(p);
    let sx = froxel_noise3(p + vec3<f32>(eps, 0.0, 0.0));
    let sy = froxel_noise3(p + vec3<f32>(0.0, eps, 0.0));
    return vec2<f32>(sy - s0, -(sx - s0)) * (1.0 / eps);
}

// Analytic smoke extinction (`m^-1`) of thermal plume `vol` at `q_m` for 3-tap self-extinction.
fn froxel_plume_smoke_at(vol: MediaVolumeGpu, q_m: vec3<f32>, buoyancy: f32) -> f32 {
    let base_z = vol.center_m.z - vol.half_extents_m.z;
    let height_m = max(2.0 * vol.half_extents_m.z, 0.1);
    let h_m = q_m.z - base_z;
    if (h_m <= 0.0 || h_m >= height_m) { return 0.0; }
    let h_norm = h_m / height_m;
    let drift_xy = vol.velocity_m_s.xy * (pow(max(h_m, 0.0), 1.25) / max(buoyancy, 0.8));
    let r_scale = 0.75 + 2.6 * pow(h_norm, 0.85);
    let r_n = length((q_m.xy - vol.center_m.xy - drift_xy) / max(vol.half_extents_m.xy * r_scale, vec2<f32>(0.05)));
    if (r_n >= 1.0) { return 0.0; }
    let has_flame = vol.therm_params.x > 900.0;
    let rise = select(smoothstep(0.0, 0.08, h_norm), smoothstep(0.08, 0.24, h_norm), has_flame);
    let s_str = select(1.0, mix(0.45, 1.0, clamp(vol.therm_params.y, 0.0, 1.0)), has_flame);
    return vol.density * rise * pow(1.0 - smoothstep(0.45, 1.0, h_norm), 1.25) * (1.0 - smoothstep(0.30, 1.0, r_n)) * s_str;
}

struct ThermalSample { sigma_t: f32, emission: vec3<f32>, sun_self_tau: f32, light_scale: f32 };

// Evaluates `SHAPE_PLUME | THERMAL_BLACKBODY` smoke at `w_m`: AABB cull, `solid_at` ceiling
// deflection, detached wind-drifting widening soot puffs (0 self-emission in the smoke column),
// 3-tap sun self-extinction, and vertical hearth point-light self-shadowing (`Plan 0181` Phase 5).
// Crisp 3-tier `5 cm` voxel flames and rising embers are rendered separately by `thermal_draw.wgsl`.
fn froxel_eval_thermal_plume(
    vol: MediaVolumeGpu, w_m: vec3<f32>, time_s: f32,
    vox_m: f32, inv_vox_m: f32, froxel_cell_m: f32, has_key: bool,
) -> ThermalSample {
    let zero = ThermalSample(0.0, vec3<f32>(0.0), 0.0, 0.0);
    let half_h = vol.half_extents_m.z;
    if (abs(w_m.z - vol.center_m.z) >= half_h || half_h <= 0.0) { return zero; }
    // Fast scalar XY AABB pre-cull before `pow` or `column_map` / brick lookups.
    let raw_xy = abs(w_m.xy - vol.center_m.xy);
    let loose_xy = max(vol.half_extents_m.xy, vec2<f32>(0.05)) * 5.8 + abs(vol.velocity_m_s.xy) * 5.0;
    if (any(raw_xy >= loose_xy)) { return zero; }

    let buoyancy = max(vol.therm_params.z, max(vol.velocity_m_s.z, 0.0));
    let base_z = vol.center_m.z - half_h;
    let height_m = 2.0 * half_h;
    let h_m = w_m.z - base_z;
    let h_norm = clamp(h_m / height_m, 0.0, 1.0);
    let drift_xy = vol.velocity_m_s.xy * (pow(max(h_m, 0.0), 1.25) / max(buoyancy, 0.8));
    let rel_d_xy = w_m.xy - vol.center_m.xy - drift_xy;
    let max_span_xy = max(vol.half_extents_m.xy, vec2<f32>(0.05)) * (3.9 + 1.8 * h_norm);
    if (any(abs(rel_d_xy) >= max_span_xy)) { return zero; }

    // Detect solid ceiling within 0.65 m directly above `w_m` so rising smoke deflects outward;
    // open sky columns (`froxel_column_open`) skip all 4 brick probes in one `column_map` fetch.
    var ceil_spread = 0.0;
    if (!froxel_column_open(w_m * inv_vox_m)) {
        let probe_z = array<f32, 4>(0.12, 0.28, 0.46, 0.65);
        for (var k = 0; k < 4; k++) {
            if (froxel_solid_at_m(w_m + vec3<f32>(0.0, 0.0, probe_z[k]), inv_vox_m)) {
                ceil_spread = 1.0 - probe_z[k] / 0.70;
                break;
            }
        }
    }

    let r_min = max(min(vol.half_extents_m.x, vol.half_extents_m.y), 0.05);
    let rel_d_l2 = dot(rel_d_xy, rel_d_xy);
    let r_dir_xy = select(vec2<f32>(0.0), rel_d_xy * inverseSqrt(max(rel_d_l2, 1e-6)), rel_d_l2 > 1e-6);
    let adv_vel = vec3<f32>(vol.velocity_m_s.xy + r_dir_xy * (buoyancy * 0.75 * ceil_spread), max(buoyancy, 0.4));
    let smoke_t = time_s * 0.55;
    let scale_m = max(vol.noise_scale_m, 0.22);
    // Band-limit macro and detail turbulence wavelengths against local froxel cell width (`dz_m`
    // and XY pitch) so IGN depth-slice jitter never aliases sub-froxel noise spikes (`Plan 0181`).
    let macro_scale_m = max(scale_m * (1.05 + 0.85 * h_norm), froxel_cell_m * 1.15);
    let p_macro = (w_m - adv_vel * smoke_t) / macro_scale_m;
    let curl = froxel_plume_curl(p_macro);
    let p_xy = rel_d_xy + curl * (r_min * (0.32 + 0.85 * h_norm) * vol.noise_amp);

    let peak_temp_k = vol.therm_params.x;
    let has_flame = peak_temp_k > 900.0;
    let smoke_ratio = clamp(vol.therm_params.y, 0.0, 1.0);
    let base_in = smoothstep(0.0, 0.06, h_norm);

    // Compact above the flame, widening 2.6-3.4x as it rises and deflecting under ceilings.
    let smoke_r_scale = (0.75 + 2.55 * pow(h_norm, 0.85)) * (1.0 + 1.35 * ceil_spread);
    let r_smoke = length(p_xy / max(vol.half_extents_m.xy * smoke_r_scale, vec2<f32>(0.05)));
    if (r_smoke >= 1.05) { return zero; }
    let smoke_rad = 1.0 - smoothstep(0.28, 1.02, r_smoke);

    // Thresholded band-limited multi-octave billow puffs: attenuate the fine octave as froxel
    // cell size approaches its wavelength so translucent smoke stays smooth without stipple grain.
    let detail_scale_m = max(scale_m * 0.52, 0.16);
    let detail_w = 1.0 - smoothstep(0.35, 0.95, froxel_cell_m / detail_scale_m);
    let n_macro = froxel_noise3(p_macro + vec3<f32>(3.1, -4.7, 1.9));
    var n_detail = 0.5;
    if (detail_w > 0.01) {
        n_detail = froxel_noise3((w_m - adv_vel * (smoke_t * 1.15)) / detail_scale_m + vec3<f32>(13.7, -5.3, 9.1));
    }
    let billow = smoothstep(0.22, 0.78, mix(n_macro, 0.60 * n_macro + 0.40 * n_detail, detail_w));
    let erode = mix(0.20, 0.56, smoothstep(0.18, 0.94, h_norm))
        + 0.30 * r_smoke * r_smoke
        - 0.14 * ceil_spread;
    let puff = smoothstep(erode, min(erode + 0.36, 0.98), billow);
    let noise_mod = mix(1.0, puff * 2.55, vol.noise_amp);

    let smoke_rise = select(base_in, smoothstep(0.08, 0.22, h_norm), has_flame);
    let top_fade = mix(1.0 - smoothstep(0.62, 1.0, h_norm), 1.0, ceil_spread * 0.80);
    let smoke_str = select(1.0, mix(0.45, 1.0, smoke_ratio), has_flame);
    let smoke_sig = vol.density * base_in * smoke_rise * top_fade * smoke_rad * noise_mod
        * smoke_str * (1.0 + 0.45 * ceil_spread);
    let em_out = vol.emission * (smoke_rad * base_in);
    if (smoke_sig <= 1e-4 && all(em_out <= vec3<f32>(0.0))) { return zero; }

    // Barrier check from just above the hearth to `w_m` (runs only for non-zero smoke froxels):
    // blocks smoke from leaking past solid ceilings and walls into closed adjacent rooms.
    let p0 = vec3<f32>(vol.center_m.x, vol.center_m.y, min(base_z + max(0.15, 1.5 * vox_m), w_m.z));
    let seg = w_m - p0;
    let seg_len = length(seg);
    if (seg_len > vox_m) {
        let steps = clamp(u32(ceil(seg_len / max(vox_m * 1.25, 0.12))), 1u, 36u);
        let inv_steps = 1.0 / f32(steps);
        for (var s = 1u; s <= steps; s++) {
            if (froxel_solid_at_m(p0 + seg * (f32(s) * inv_steps), inv_vox_m)) { return zero; }
        }
    }

    let self_shadow = (vol.flags & MEDIA_NO_SELF_SHADOW) == 0u;
    var sun_self_tau = 0.0;
    if (has_key && self_shadow && smoke_sig > 0.0) {
        let span = min(froxel_volume_self_path_m(vol, w_m, sky.key_dir), 3.0 * r_min * smoke_r_scale);
        let d0 = froxel_plume_smoke_at(vol, w_m + sky.key_dir * (span * 0.20), buoyancy);
        let d1 = froxel_plume_smoke_at(vol, w_m + sky.key_dir * (span * 0.52), buoyancy);
        let d2 = froxel_plume_smoke_at(vol, w_m + sky.key_dir * (span * 0.88), buoyancy);
        sun_self_tau = span * (d0 + d1 + d2) * (1.0 / 3.0);
    }
    // Strong vertical soot self-shadowing from hearth point lights so night smoke stays dark
    // translucent charcoal puffs rather than glowing into a white cone.
    let light_scale = select(0.18, mix(0.025, 0.004, smoothstep(0.10, 0.32, h_norm)), has_flame);
    return ThermalSample(smoke_sig, em_out, sun_self_tau, light_scale);
}
