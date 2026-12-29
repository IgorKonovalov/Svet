// Inline hierarchical bitmask DDA for the cosmetic near-camera `2.5 cm` (`4x`) sub-voxel
// vegetation ring with ray-shear directional gust wind and entity push-bending (`ADR-0129`,
// `Plan 0127`). Compiled into `HIT_MODULES` right before `hit.wgsl`.
//
// Bindings, group 1 (appended to `Marcher::layout`):
//  12  uniform        subvoxel       `SvWalkUniform`: directory origin, active mode, camera eye +
//                                    radius R, taper constants, slot stride, wind & push origin
//  13  storage, read  subvoxel_data  unified fixed-reservation sub-voxel buffer (`SUBVOXEL_DIR_BASE`
//                                    128x128x32 toroidal directory + `SUBVOXEL_POOL_BASE` pool, or
//                                    16-byte zero sentinel while `grass == Off`)
//  14  texture_2d     subvoxel_push  camera-centered `128 x 128` `Rg16Float` decaying entity push
//                                    vectors `(px, py)` in world voxels (`64 KiB`, or `1x1` zero)

struct SvWalkUniform {
    origin_mode: vec4<i32>,
    cam_radius: vec4<f32>,
    taper: vec4<f32>,
    pool_info: vec4<u32>,
    box_min: vec4<i32>,
    cam_brick: vec4<i32>,
    wind_params: vec4<f32>,
    wind_time: vec4<f32>,
    push_origin: vec4<f32>,
};

@group(1) @binding(12) var<uniform> subvoxel: SvWalkUniform;
@group(1) @binding(13) var<storage, read> subvoxel_data: array<u32>;
@group(1) @binding(14) var subvoxel_push: texture_2d<f32>;

struct SvHit {
    found: bool,
    t: f32,
    p: vec3<f32>,
    n: vec3<f32>,
    host_mat: u32,
    variant: u32,
    host_vox: vec3<i32>,
};

fn svw_dir_idx(b: vec3<i32>) -> u32 {
    let x = u32(b.x & 127);
    let y = u32(b.y & 127);
    let z = u32(b.z & 31);
    return x + 128u * (y + 128u * z);
}

fn svw_z_base_local(slot_base: u32, lx: u32, ly: u32) -> i32 {
    let col = lx + 8u * ly;
    let w = subvoxel_data[slot_base + 4u + (col >> 3u)];
    return i32((w >> ((col & 7u) * 4u)) & 15u) - 7;
}

fn svw_read_cell(payload_base: u32, c: vec3<u32>) -> u32 {
    let w_idx = c.y + 32u * c.z;
    let word = subvoxel_data[payload_base + w_idx];
    return (word >> c.x) & 1u;
}

fn svw_read_col_tag(payload_base: u32, cx: u32, cy: u32) -> u32 {
    let col_linear = cx + 32u * cy;
    let word = subvoxel_data[payload_base + 1024u + (col_linear >> 4u)];
    return (word >> ((col_linear & 15u) * 2u)) & 3u;
}

// Bilinear sample of the camera-centered `128 x 128` decaying entity push field (world voxels).
fn svw_sample_push(world_xy: vec2<f32>) -> vec2<f32> {
    if (subvoxel.wind_time.w <= 0.5) {
        return vec2<f32>(0.0);
    }
    let g = (world_xy - subvoxel.push_origin.xy) * subvoxel.push_origin.z - 0.5;
    let i0 = vec2<i32>(floor(g));
    if (i0.x < 0 || i0.y < 0 || i0.x >= 127 || i0.y >= 127) {
        return vec2<f32>(0.0);
    }
    let f = g - vec2<f32>(i0);
    let c00 = textureLoad(subvoxel_push, i0, 0).xy;
    let c10 = textureLoad(subvoxel_push, i0 + vec2<i32>(1, 0), 0).xy;
    let c01 = textureLoad(subvoxel_push, i0 + vec2<i32>(0, 1), 0).xy;
    let c11 = textureLoad(subvoxel_push, i0 + vec2<i32>(1, 1), 0).xy;
    return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

// Stateless world-space directional gust displacement at `flex = 1.0` (`h = 5.0` voxels), matching
// `settings/wind.rs::Wind::displacement_vox` and `fsr2/input.wgsl::sv_wind_disp`. Returns exact
// `vec2(0.0)` when `strength <= 0.0` (`ADR-0076` rule 1).
fn svw_wind_base(world_xy: vec2<f32>, time_s: f32) -> vec2<f32> {
    let strength = subvoxel.wind_params.z;
    if (strength <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = subvoxel.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let k = subvoxel.wind_params.w;
    let speed = subvoxel.wind_time.x;
    let pos_m = world_xy * params.voxel_size;
    let u = dot(pos_m, dir);
    let v = dot(pos_m, perp);
    let phase1 = k * (u - speed * time_s) + 0.55 * sin(0.65 * k * v);
    let gust1 = 0.5 + 0.5 * sin(phase1);
    let phase2 = 2.13 * k * (u - 1.25 * speed * time_s) + 1.37 * k * v + 1.7;
    let gust2 = 0.5 + 0.5 * sin(phase2);
    let gust = 0.28 + 0.52 * (gust1 * gust1) + 0.20 * gust2;
    let flutter = sin(2.4 * (pos_m.x * 1.3 + pos_m.y * 0.9) - (2.2 + 0.55 * speed) * time_s);
    let amp = min(strength * 0.18, 2.2);
    return dir * (amp * gust) + perp * (amp * 0.16 * flutter);
}

// Deterministic `5`-hue wildflower species in `0u..5u` matching `subvoxel/ring.rs::cpu_flower_species`.
fn svw_flower_species(sx: i32, sy: i32) -> u32 {
    let fx = sx >> 3u;
    let fy = sy >> 3u;
    let dx = fx >> 4u;
    let dy = fy >> 4u;
    let drift_h = hash_u32(
        bitcast<u32>(dx) * 0x9E3779B1u ^ bitcast<u32>(dy) * 0x85EBCA77u ^ 0x6A09E667u,
    );
    let cell_h = hash_u32(
        bitcast<u32>(fx) * 0x85EBCA77u ^ bitcast<u32>(fy) * 0xC2B2AE35u ^ 0xBB67AE85u,
    );
    if ((cell_h & 3u) == 0u) {
        return (cell_h >> 8u) % 5u;
    }
    return (drift_h >> 8u) % 5u;
}

// Resolves `rec.subvoxel` variant (`1u..=11u`) from column tag, cell height and neighbors.
fn svw_variant(payload_base: u32, b: vec3<i32>, c: vec3<u32>, h_vox: f32) -> u32 {
    let tag = svw_read_col_tag(payload_base, c.x, c.y);
    if (tag == 3u) {
        let below_air = c.z > 0u && svw_read_cell(payload_base, vec3<u32>(c.x, c.y, c.z - 1u)) == 0u;
        let above_air = c.z >= 31u || svw_read_cell(payload_base, vec3<u32>(c.x, c.y, c.z + 1u)) == 0u;
        let above2_air = c.z >= 30u || svw_read_cell(payload_base, vec3<u32>(c.x, c.y, c.z + 2u)) == 0u;
        if (below_air || (above_air && h_vox >= 2.25) || (above2_air && h_vox >= 2.75)) {
            let sx = b.x * 32 + i32(c.x);
            let sy = b.y * 32 + i32(c.y);
            let sp = svw_flower_species(sx, sy);
            if (sp == 0u && !below_air && above_air) {
                return 8u;
            }
            return 7u + sp;
        }
        return 6u;
    }
    if (h_vox < 1.1) {
        return 1u;
    }
    if (tag == 1u) {
        return 4u;
    }
    if (tag == 2u) {
        return 5u;
    }
    return select(3u, 2u, h_vox < 2.8);
}

fn svw_face_normal(d: vec3<f32>, axis: i32) -> vec3<f32> {
    if (axis < 0) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    return select(vec3<f32>(0.0), vec3<f32>(-sign(d[axis])), axis_mask(axis));
}

fn svw_macro_bit(macro_lo: u32, macro_hi: u32, mc: vec3<i32>) -> bool {
    if (any(mc < vec3<i32>(0)) || any(mc > vec3<i32>(3))) {
        return false;
    }
    let mb = u32(mc.x + 4 * (mc.y + 4 * mc.z));
    return select((macro_hi >> (mb - 32u)) & 1u, (macro_lo >> mb) & 1u, mb < 32u) != 0u;
}

struct SvCellSample {
    occ: u32,
    payload: u32,
    brick: vec3<i32>,
    cell: vec3<u32>,
};

// Samples rest sub-voxel `rc` relative to brick `b`, seamlessly crossing into a neighbor brick
// when wind or entity push bends a blade across a brick edge.
fn svw_sample_rest_cell(b: vec3<i32>, payload_base: u32, rc: vec3<i32>) -> SvCellSample {
    if (rc.z < 0 || rc.z >= 32) {
        return SvCellSample(0u, payload_base, b, vec3<u32>(0u));
    }
    if (rc.x >= 0 && rc.x < 32 && rc.y >= 0 && rc.y < 32) {
        let cu = vec3<u32>(rc);
        return SvCellSample(svw_read_cell(payload_base, cu), payload_base, b, cu);
    }
    let ox = select(select(0, 1, rc.x >= 32), -1, rc.x < 0);
    let oy = select(select(0, 1, rc.y >= 32), -1, rc.y < 0);
    let nb = b + vec3<i32>(ox, oy, 0);
    let orig = subvoxel.origin_mode.xyz;
    if (any(nb < orig) || any(nb >= orig + vec3<i32>(128, 128, 32))) {
        return SvCellSample(0u, payload_base, b, vec3<u32>(0u));
    }
    let entry = subvoxel_data[SUBVOXEL_DIR_BASE + svw_dir_idx(nb)];
    if (entry == 0u || entry == SUBVOXEL_DIR_EMPTY) {
        return SvCellSample(0u, payload_base, b, vec3<u32>(0u));
    }
    let n_payload = SUBVOXEL_POOL_BASE + (entry - 1u) * subvoxel.pool_info.x + SUBVOXEL_SLOT_HEADER_WORDS;
    let nc = vec3<u32>(u32(rc.x - ox * 32), u32(rc.y - oy * 32), u32(rc.z));
    return SvCellSample(svw_read_cell(n_payload, nc), n_payload, nb, nc);
}

// Walks one occupied `2.5 cm` (`4x`) sub-brick slot along `o + d * t` for `t in [t_enter, t_exit]`:
// middle `4^3` macro-occupancy DDA (`20 cm` cells) skips empty upper air, descending into
// `8^3` fine 1-bit cells only for set macro bits (dilated by wind/push lean direction when active).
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
    var miss = SvHit(false, BIG, vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), 0u, 0u, vec3<i32>(0));
    let slot_words = subvoxel.pool_info.x;
    let slot_base = SUBVOXEL_POOL_BASE + slot * slot_words;
    let macro_lo = subvoxel_data[slot_base + 0u];
    let macro_hi = subvoxel_data[slot_base + 1u];
    if ((macro_lo | macro_hi) == 0u) {
        return miss;
    }
    let host_mat = subvoxel_data[slot_base + 2u] & 0xFFFFu;
    let payload_base = slot_base + SUBVOXEL_SLOT_HEADER_WORDS;
    let b_org = vec3<f32>(b * 8);
    let up = d > vec3<f32>(0.0);
    let moving = d != vec3<f32>(0.0);
    let step_i = select(vec3<i32>(-1), vec3<i32>(1), up);

    let has_wind = subvoxel.wind_params.z > 0.0;
    let has_push = subvoxel.wind_time.w > 0.5;
    let dynamic_bend = has_wind || has_push;
    let w_base = select(vec2<f32>(0.0), svw_wind_base(b_org.xy + 4.0, subvoxel.wind_time.y), has_wind);
    let p_brick = select(vec2<f32>(0.0), svw_sample_push(b_org.xy + 4.0), has_push);
    let lean_sum = w_base + p_brick;
    let mx_back = select(select(0, -1, lean_sum.x > 0.12), 1, lean_sum.x < -0.12);
    let my_back = select(select(0, -1, lean_sum.y > 0.12), 1, lean_sum.y < -0.12);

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
        var has_m = svw_macro_bit(macro_lo, macro_hi, mc);
        if (!has_m && dynamic_bend) {
            has_m = svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(mx_back, 0, 0))
                || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, my_back, 0))
                || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(mx_back, my_back, 0))
                || (has_push && (
                    svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(-1, 0, 0))
                    || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(1, 0, 0))
                    || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, -1, 0))
                    || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, 1, 0))
                    || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, 0, 1))
                ));
        }

        if (has_m) {
            let f_lo = mc * 8;
            let f_hi = f_lo + vec3<i32>(7);
            let t_f_end = min(t_next_m, t_exit);
            let p_f0 = (o + d * t_m - b_org) * 4.0;
            var fc = clamp(vec3<i32>(floor(p_f0)), f_lo, f_hi);
            let f_bound = b_org + vec3<f32>(fc + select(vec3<i32>(0), vec3<i32>(1), up)) * 0.25;
            var t_max_f = select(vec3<f32>(BIG), (f_bound - o) * inv, moving);
            let t_delta_f = select(vec3<f32>(BIG), abs(0.25 * inv), moving);
            var t_f = t_m;
            var f_axis = m_axis;

            for (var f_step = 0; f_step < 24; f_step++) {
                if (t_f >= t_f_end || any(fc < f_lo) || any(fc > f_hi)) {
                    break;
                }
                let lx = u32(fc.x) >> 2u;
                let ly = u32(fc.y) >> 2u;
                var val = 0u;
                var src_payload = payload_base;
                var src_b = b;
                var src_c = vec3<u32>(fc);
                var zb = 0;
                var h_vox = 0.0;
                if (!dynamic_bend) {
                    val = svw_read_cell(payload_base, src_c);
                    if (val != 0u) {
                        zb = svw_z_base_local(slot_base, lx, ly);
                        h_vox = (f32(fc.z) + 0.5) * 0.25 - f32(zb);
                    }
                } else {
                    zb = svw_z_base_local(slot_base, lx, ly);
                    h_vox = (f32(fc.z) + 0.5) * 0.25 - f32(zb);
                    var rc = fc;
                    if (h_vox > 0.0) {
                        let h_norm = clamp(h_vox / 5.0, 0.0, 1.2);
                        let flex = h_norm * h_norm;
                        let p_xy = select(
                            vec2<f32>(0.0),
                            svw_sample_push(b_org.xy + vec2<f32>(f32(fc.x), f32(fc.y)) * 0.25),
                            has_push,
                        );
                        var disp = w_base * flex + p_xy * clamp(h_vox / 3.2, 0.0, 1.25);
                        let dlen = length(disp);
                        if (dlen > 1.85) {
                            disp *= 1.85 / dlen;
                        }
                        let droop = min(
                            0.12 * dot(disp, disp) + 0.40 * length(p_xy) * clamp(h_vox / 3.0, 0.0, 1.2),
                            1.5,
                        );
                        rc = vec3<i32>(
                            fc.x - i32(round(disp.x * 4.0)),
                            fc.y - i32(round(disp.y * 4.0)),
                            fc.z + i32(round(droop * 4.0)),
                        );
                    }
                    let samp = svw_sample_rest_cell(b, payload_base, rc);
                    val = samp.occ;
                    src_payload = samp.payload;
                    src_b = samp.brick;
                    src_c = samp.cell;
                }

                if (val != 0u) {
                    let dist_m = t_f * params.voxel_size;
                    if (dist_m < subvoxel.cam_radius.w) {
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
                            let out_var = svw_variant(src_payload, src_b, src_c, h_vox);
                            let host_vox = vec3<i32>(
                                b.x * 8 + i32(lx),
                                b.y * 8 + i32(ly),
                                b.z * 8 + zb - 1,
                            );
                            return SvHit(true, t_f, p_hit, n_hit, host_mat, out_var, host_vox);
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

// Primary-ray outer brick DDA over the toroidal `128 x 128 x 32` directory within `[0, min(t_limit, R)]`.
fn svw_march(o: vec3<f32>, d: vec3<f32>, t_limit: f32) -> SvHit {
    var miss = SvHit(false, BIG, vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), 0u, 0u, vec3<i32>(0));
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
    let dims = vec3<i32>(128, 128, 32);
    let bmin = vec3<f32>(orig * 8);
    let bmax = vec3<f32>((orig + dims) * 8);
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
    var b = clamp(vec3<i32>(floor(p0 * 0.125)), orig, orig + dims - vec3<i32>(1));
    let b_bound = vec3<f32>(b + select(vec3<i32>(0), vec3<i32>(1), up)) * 8.0;
    var t_max_b = select(vec3<f32>(BIG), (b_bound - o) * inv, moving);
    let t_delta_b = select(vec3<f32>(BIG), abs(8.0 * inv), moving);
    var t_b = t0;

    for (var step = 0; step < 128; step++) {
        if (t_b >= t1 || any(b < orig) || any(b >= orig + dims)) {
            break;
        }
        let bx = t_max_b.x <= t_max_b.y && t_max_b.x <= t_max_b.z;
        let by = !bx && t_max_b.y <= t_max_b.z;
        let t_next_b = select(select(t_max_b.z, t_max_b.y, by), t_max_b.x, bx);

        let entry = subvoxel_data[SUBVOXEL_DIR_BASE + svw_dir_idx(b)];
        if (entry != 0u && entry != SUBVOXEL_DIR_EMPTY) {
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
