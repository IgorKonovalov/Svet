// Inline hierarchical bitmask DDA for the cosmetic near-camera sub-voxel vegetation ring
// (`ADR-0129`, `Plan 0127 Phase 1`). Compiled into `HIT_MODULES` right before `hit.wgsl`.
//
// Bindings, group 1 (appended to `Marcher::layout`):
//  12  uniform        subvoxel       `SvWalkUniform`: directory origin, grain mode, camera eye +
//                                    radius R, taper constants, slot stride
//  13  storage, read  subvoxel_data  unified fixed-reservation sub-voxel buffer (`SV_DIR_BASE`
//                                    64^3 toroidal directory + `SV_POOL_BASE` 24 MiB pool, or
//                                    16-byte zero sentinel while `grass == Off`)

struct SvWalkUniform {
    origin_mode: vec4<i32>,
    cam_radius: vec4<f32>,
    taper: vec4<f32>,
    pool_info: vec4<u32>,
    box_min: vec4<i32>,
    cam_brick: vec4<i32>,
};

@group(1) @binding(12) var<uniform> subvoxel: SvWalkUniform;
@group(1) @binding(13) var<storage, read> subvoxel_data: array<u32>;

struct SvHit {
    found: bool,
    t: f32,
    p: vec3<f32>,
    n: vec3<f32>,
    host_mat: u32,
    variant: u32,
};

fn svw_dir_idx(b: vec3<i32>) -> u32 {
    let x = u32(b.x & 63);
    let y = u32(b.y & 63);
    let z = u32(b.z & 63);
    return x + 64u * (y + 64u * z);
}

fn svw_z_base_local(slot_base: u32, lx: u32, ly: u32) -> i32 {
    let col = lx + 8u * ly;
    let w = subvoxel_data[slot_base + 4u + (col >> 3u)];
    return i32((w >> ((col & 7u) * 4u)) & 15u) - 7;
}

fn svw_read_cell(payload_base: u32, c: vec3<u32>, is_4x: bool) -> u32 {
    if (is_4x) {
        let w_idx = c.y + 32u * c.z;
        let word = subvoxel_data[payload_base + w_idx];
        return (word >> c.x) & 1u;
    }
    let w_idx = c.y + 16u * c.z;
    let word = subvoxel_data[payload_base + w_idx];
    return (word >> (2u * c.x)) & 3u;
}

fn svw_face_normal(d: vec3<f32>, axis: i32) -> vec3<f32> {
    if (axis < 0) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    let fn_v = select(vec3<f32>(0.0), vec3<f32>(-sign(d[axis])), axis_mask(axis));
    // Bias blade shading normal upward so thin vertical stalks catch warm sky & sun hemisphere
    // lighting cleanly while keeping directional 3D relief between sunlit and shaded sides.
    return normalize(mix(fn_v, vec3<f32>(0.0, 0.0, 1.0), 0.68));
}

// Walks one occupied sub-brick slot along `o + d * t` for `t in [t_enter, t_exit]`:
// middle `4^3` macro-occupancy DDA (`20 cm` cells) skips empty upper air, descending into
// `4^3` (`5 cm`) or `8^3` (`2.5 cm`) fine 2-bit cells only for set macro bits.
fn svw_march_brick(
    slot: u32,
    b: vec3<i32>,
    o: vec3<f32>,
    d: vec3<f32>,
    inv: vec3<f32>,
    t_enter: f32,
    t_exit: f32,
    enter_axis: i32,
) -> SvHit {
    var miss = SvHit(false, BIG, vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), 0u, 0u);
    let slot_words = subvoxel.pool_info.x;
    let slot_base = SUBVOXEL_POOL_BASE + slot * slot_words;
    let macro_lo = subvoxel_data[slot_base + 0u];
    let macro_hi = subvoxel_data[slot_base + 1u];
    if ((macro_lo | macro_hi) == 0u) {
        return miss;
    }
    let host_mat = subvoxel_data[slot_base + 2u] & 0xFFFFu;
    let payload_base = slot_base + SUBVOXEL_SLOT_HEADER_WORDS;
    let is_4x = subvoxel.origin_mode.w == 2;
    let spm = select(4, 8, is_4x);
    let sub_edge = select(0.5, 0.25, is_4x);
    let shift_s = select(1u, 2u, is_4x);
    let b_org = vec3<f32>(b * 8);
    let up = d > vec3<f32>(0.0);
    let moving = d != vec3<f32>(0.0);
    let step_i = select(vec3<i32>(-1), vec3<i32>(1), up);

    // Middle DDA: `4 x 4 x 4` macro-blocks of edge `2.0` world voxels.
    let p_m0 = (o + d * t_enter - b_org) * 0.5;
    var mc = clamp(vec3<i32>(floor(p_m0)), vec3<i32>(0), vec3<i32>(3));
    let m_bound = b_org + vec3<f32>(mc + select(vec3<i32>(0), vec3<i32>(1), up)) * 2.0;
    var t_max_m = select(vec3<f32>(BIG), (m_bound - o) * inv, moving);
    let t_delta_m = select(vec3<f32>(BIG), abs(2.0 * inv), moving);
    var t_m = t_enter;
    var m_axis = enter_axis;

    for (var m_step = 0; m_step < 12; m_step++) {
        if (t_m >= t_exit || any(mc < vec3<i32>(0)) || any(mc > vec3<i32>(3))) {
            break;
        }
        let mx_m = t_max_m.x <= t_max_m.y && t_max_m.x <= t_max_m.z;
        let my_m = !mx_m && t_max_m.y <= t_max_m.z;
        let t_next_m = select(select(t_max_m.z, t_max_m.y, my_m), t_max_m.x, mx_m);
        let mb = u32(mc.x + 4 * (mc.y + 4 * mc.z));
        let has_m = select((macro_hi >> (mb - 32u)) & 1u, (macro_lo >> mb) & 1u, mb < 32u) != 0u;

        if (has_m) {
            let f_lo = mc * spm;
            let f_hi = f_lo + vec3<i32>(spm - 1);
            let t_f_end = min(t_next_m, t_exit);
            let p_f0 = (o + d * t_m - b_org) / sub_edge;
            var fc = clamp(vec3<i32>(floor(p_f0)), f_lo, f_hi);
            let f_bound = b_org + vec3<f32>(fc + select(vec3<i32>(0), vec3<i32>(1), up)) * sub_edge;
            var t_max_f = select(vec3<f32>(BIG), (f_bound - o) * inv, moving);
            let t_delta_f = select(vec3<f32>(BIG), abs(sub_edge * inv), moving);
            var t_f = t_m;
            var f_axis = m_axis;
            let max_f_steps = select(12, 24, is_4x);

            for (var f_step = 0; f_step < max_f_steps; f_step++) {
                if (t_f >= t_f_end || any(fc < f_lo) || any(fc > f_hi)) {
                    break;
                }
                let val = svw_read_cell(payload_base, vec3<u32>(fc), is_4x);
                if (val != 0u) {
                    let dist_m = t_f * params.voxel_size;
                    if (dist_m < subvoxel.cam_radius.w) {
                        let zb = svw_z_base_local(
                            slot_base,
                            u32(fc.x) >> shift_s,
                            u32(fc.y) >> shift_s,
                        );
                        let h_vox = (f32(fc.z) + 0.5) * sub_edge - f32(zb);
                        var keep = true;
                        if (dist_m > subvoxel.taper.x) {
                            let taper = clamp(
                                (subvoxel.cam_radius.w - dist_m) * subvoxel.taper.y,
                                0.0,
                                1.0,
                            );
                            keep = h_vox <= subvoxel.taper.z * taper;
                        }
                        if (keep) {
                            let p_hit = o + d * t_f;
                            let n_hit = svw_face_normal(d, f_axis);
                            let out_var = select(
                                val,
                                select(select(3u, 2u, h_vox < 2.2), 1u, h_vox < 1.0),
                                is_4x,
                            );
                            return SvHit(true, t_f, p_hit, n_hit, host_mat, out_var);
                        }
                    }
                }
                let fx = t_max_f.x <= t_max_f.y && t_max_f.x <= t_max_f.z;
                let fy = !fx && t_max_f.y <= t_max_f.z;
                let fmask = vec3<bool>(fx, fy, !fx && !fy);
                t_f = select(select(t_max_f.z, t_max_f.y, fy), t_max_f.x, fx);
                f_axis = select(select(2, 1, fy), 0, fx);
                fc += select(vec3<i32>(0), step_i, fmask);
                t_max_f += select(vec3<f32>(0.0), t_delta_f, fmask);
            }
        }

        let mmask = vec3<bool>(mx_m, my_m, !mx_m && !my_m);
        t_m = t_next_m;
        m_axis = select(select(2, 1, my_m), 0, mx_m);
        mc += select(vec3<i32>(0), step_i, mmask);
        t_max_m += select(vec3<f32>(0.0), t_delta_m, mmask);
    }
    return miss;
}

// Primary-ray outer brick DDA over the toroidal `64^3` directory within `[0, min(t_limit, R)]`.
fn svw_march(o: vec3<f32>, d: vec3<f32>, t_limit: f32) -> SvHit {
    var miss = SvHit(false, BIG, vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), 0u, 0u);
    if (subvoxel.origin_mode.w == 0) {
        return miss;
    }
    let vox_m = max(params.voxel_size, 1e-4);
    let r_vox = subvoxel.cam_radius.w / vox_m;
    let t_cap = min(t_limit, r_vox);
    if (t_cap <= 0.0) {
        return miss;
    }

    let orig = subvoxel.origin_mode.xyz;
    let bmin = vec3<f32>(orig * 8);
    let bmax = vec3<f32>((orig + vec3<i32>(64)) * 8);
    let moving = d != vec3<f32>(0.0);
    let inv = select(vec3<f32>(BIG), 1.0 / d, moving);
    let ta = (bmin - o) * inv;
    let tb = (bmax - o) * inv;
    let tmin = min(ta, tb);
    let tmax = max(ta, tb);
    let t0 = max(max(max(tmin.x, tmin.y), tmin.z), 0.0);
    let t1 = min(min(min(tmax.x, tmax.y), tmax.z), t_cap);
    if (t1 <= t0) {
        return miss;
    }

    let up = d > vec3<f32>(0.0);
    let step_i = select(vec3<i32>(-1), vec3<i32>(1), up);
    var b_axis = -1;
    if (t0 > 0.0) {
        b_axis = select(select(2, 1, tmin.y == t0), 0, tmin.x == t0);
    }
    let p0 = o + d * t0;
    var b = clamp(vec3<i32>(floor(p0 * 0.125)), orig, orig + vec3<i32>(63));
    let b_bound = vec3<f32>(b + select(vec3<i32>(0), vec3<i32>(1), up)) * 8.0;
    var t_max_b = select(vec3<f32>(BIG), (b_bound - o) * inv, moving);
    let t_delta_b = select(vec3<f32>(BIG), abs(8.0 * inv), moving);
    var t_b = t0;

    for (var step = 0; step < 96; step++) {
        if (t_b >= t1 || any(b < orig) || any(b >= orig + vec3<i32>(64))) {
            break;
        }
        let bx = t_max_b.x <= t_max_b.y && t_max_b.x <= t_max_b.z;
        let by = !bx && t_max_b.y <= t_max_b.z;
        let t_next_b = select(select(t_max_b.z, t_max_b.y, by), t_max_b.x, bx);

        let entry = subvoxel_data[SUBVOXEL_DIR_BASE + svw_dir_idx(b)];
        if (entry != 0u) {
            let h = svw_march_brick(entry - 1u, b, o, d, inv, t_b, min(t_next_b, t1), b_axis);
            if (h.found) {
                return h;
            }
        }

        let bmask = vec3<bool>(bx, by, !bx && !by);
        t_b = t_next_b;
        b_axis = select(select(2, 1, by), 0, bx);
        b += select(vec3<i32>(0), step_i, bmask);
        t_max_b += select(vec3<f32>(0.0), t_delta_b, bmask);
    }
    return miss;
}
