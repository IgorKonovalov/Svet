// The sky's light at a hit (ADR-0027): the key light's directional sample, one shadow ray
// toward a point of its disc, and the sky rays' visibility, cosine-weighted about the shading
// normal (ADR-0070).
// Compiled into the light pass alone, after light.wgsl (the shadow walk and the sky ray the
// bake draws too), sky_atmosphere.wgsl and sky.wgsl; never into the bake or the probe passes.
//
// An absent chunk is air to the key light's ray: one that leaves the resident world or the
// window has reached the sun. A sky ray that ends without a hit (its cap, an absent chunk, the
// window's face) reached the sky iff it ended above its column's top (`sky_ray_open`).

// A key light's shadow ray runs until it leaves the window (or MAX_STEPS).
const KEY_RAY_LEN: f32 = 1.0e6;

@group(1) @binding(1) var cloud_bsm_in: texture_2d<f32>;

// Sub-brick ring uniform + storage buffer bound on `P_LIGHT` group 2 bindings 8 and 9 for
// `Profile::Rich` (`SV_MODE_DAPPLE`, bit 2 of `origin_mode.w`) near `4^3` macro-occupancy
// shadow dapple (`ADR-0129`, `ADR-0090`, `Plan 0174 Phase 3`).
struct SvShadowUniform {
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

@group(2) @binding(8) var<uniform> sv_shadow: SvShadowUniform;
@group(2) @binding(9) var<storage, read> sv_shadow_data: array<u32>;

const SV_SHADOW_CROWN_MID: u32 = 0xFFFFFFFEu;

fn sv_shadow_dir_idx(b: vec3<i32>) -> u32 {
    let x = u32(b.x & 127);
    let y = u32(b.y & 127);
    let z = u32(b.z & 31);
    return x + 128u * (y + 128u * z);
}

fn sv_shadow_macro_bit(macro_lo: u32, macro_hi: u32, mc: vec3<i32>) -> bool {
    if (any(mc < vec3<i32>(0)) || any(mc > vec3<i32>(3))) {
        return false;
    }
    let mb = u32(mc.x + 4 * (mc.y + 4 * mc.z));
    if (mb < 32u) {
        return ((macro_lo >> mb) & 1u) != 0u;
    }
    return ((macro_hi >> (mb - 32u)) & 1u) != 0u;
}

// Low-frequency coherent crown sway matching `subvoxel_walk.wgsl::svw_crown_bough_disp` so
// `Rich` dappled leaf shadows gently drift in sync with overhead swaying crowns (`0` at wind 0).
fn sv_shadow_crown_disp(world_xyz: vec3<f32>, time_s: f32) -> vec2<f32> {
    let strength = sv_shadow.wind_params.z;
    if (strength <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = sv_shadow.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let k = sv_shadow.wind_params.w * 0.55;
    let speed = sv_shadow.wind_time.x;
    let pos_m = world_xyz * params.voxel_size;
    let u = dot(pos_m.xy, dir);
    let v = dot(pos_m.xy, perp);
    let phase1 = k * (u - 0.68 * speed * time_s) + 0.45 * sin(0.5 * k * v) + 0.14 * pos_m.z;
    let gust1 = 0.5 + 0.5 * sin(phase1);
    let phase2 = 1.65 * k * (u - 0.92 * speed * time_s) + 0.85 * k * v + 1.1;
    let gust2 = 0.5 + 0.5 * sin(phase2);
    let sway = 0.25 + 0.55 * gust1 + 0.20 * gust2;
    let amp = min(strength * 0.095, 1.05);
    var disp = dir * (amp * sway);
    let dlen = length(disp);
    if (dlen > 1.25) {
        disp *= 1.25 / dlen;
    }
    return disp;
}

// `Profile::Rich` near-camera `4^3` macro-occupancy shadow dapple walk (`Plan 0174 Phase 3`).
// Uses explicit `if` guards (never `select` over storage reads) so `Floor`/`Portable` shadow
// rays (`(origin_mode.w & 4) == 0`) execute `0` reads of `sv_shadow_data` and `0` steps in
// `VIEW_STEPS`. Never touches the `32^3` fine occupancy bitmask.
fn sv_shadow_dapple(o: vec3<f32>, d: vec3<f32>, max_t: f32) -> f32 {
    if ((sv_shadow.origin_mode.w & 4) == 0) {
        return 1.0;
    }
    let vox_m = max(params.voxel_size, 1e-4);
    let r_fol = sv_shadow.taper.w;
    let r_vine = sv_shadow.push_origin.w;
    let r_dapple_m = max(r_fol, r_vine);
    if (r_dapple_m <= 0.0 || max_t <= 1.6) {
        return 1.0;
    }
    let reach_m = r_dapple_m + 12.0;
    let to_cam_m = (o - sv_shadow.cam_radius.xyz) * vox_m;
    if (dot(to_cam_m, to_cam_m) > reach_m * reach_m) {
        return 1.0;
    }
    let orig = sv_shadow.origin_mode.xyz;
    let dir_hi = orig + vec3<i32>(128, 128, 32);
    let r_in_b = i32(ceil(r_dapple_m / (8.0 * vox_m))) + 1;
    let b_lo = max(orig, sv_shadow.cam_brick.xyz - vec3<i32>(r_in_b));
    let b_hi = min(dir_hi, sv_shadow.cam_brick.xyz + vec3<i32>(r_in_b + 1));
    if (any(b_lo >= b_hi)) {
        return 1.0;
    }
    let bmin = vec3<f32>(b_lo * 8);
    let bmax = vec3<f32>(b_hi * 8);
    let moving = d != vec3<f32>(0.0);
    let inv = select(vec3<f32>(BIG), 1.0 / d, moving);
    let ta = (bmin - o) * inv;
    let tb = (bmax - o) * inv;
    let tmin = min(ta, tb);
    let tmax = max(ta, tb);
    let t0 = max(max(max(tmin.x, tmin.y), tmin.z), 1.6);
    let t1 = min(min(min(tmax.x, tmax.y), tmax.z), min(max_t, reach_m / vox_m));
    if (t1 <= t0) {
        return 1.0;
    }

    let up = d > vec3<f32>(0.0);
    let step_i = select(vec3<i32>(-1), vec3<i32>(1), up);
    let p0 = o + d * t0;
    var b = clamp(vec3<i32>(floor(p0 * 0.125)), b_lo, b_hi - vec3<i32>(1));
    let b_bound = vec3<f32>(b + select(vec3<i32>(0), vec3<i32>(1), up)) * 8.0;
    var t_max_b = select(vec3<f32>(BIG), (b_bound - o) * inv, moving);
    let t_delta_b = select(vec3<f32>(BIG), abs(8.0 * inv), moving);
    var t_b = t0;
    var tau = 0.0;
    let slot_words = sv_shadow.pool_info.x;
    let has_wind = sv_shadow.wind_params.z > 0.0;

    for (var step = 0; step < 24; step++) {
        if (t_b >= t1 || tau >= 2.4 || any(b < b_lo) || any(b >= b_hi)) {
            break;
        }
        let bx = t_max_b.x <= t_max_b.y && t_max_b.x <= t_max_b.z;
        let by = !bx && t_max_b.y <= t_max_b.z;
        let t_next_b = select(select(t_max_b.z, t_max_b.y, by), t_max_b.x, bx);
        let entry = sv_shadow_data[SUBVOXEL_DIR_BASE + sv_shadow_dir_idx(b)];
        if (COUNT_STEPS) {
            loads += 1u;
            walk_steps += 1u;
        }
        if (entry != 0u && entry < SV_SHADOW_CROWN_MID) {
            let slot_base = SUBVOXEL_POOL_BASE + (entry - 1u) * slot_words;
            let brick_meta = sv_shadow_data[slot_base + 3u];
            if (COUNT_STEPS) {
                loads += 0x10001u;
            }
            if ((brick_meta & 6u) != 0u) {
                let macro_lo = sv_shadow_data[slot_base + 0u];
                let macro_hi = sv_shadow_data[slot_base + 1u];
                if (COUNT_STEPS) {
                    loads += 0x20002u;
                }
                if ((macro_lo | macro_hi) != 0u) {
                    let b_org = vec3<f32>(b * 8);
                    let b_dist_m = length(b_org + 4.0 - sv_shadow.cam_radius.xyz) * vox_m;
                    var fade = 0.0;
                    if ((brick_meta & 2u) != 0u) {
                        fade = max(fade, clamp((r_fol - b_dist_m) * 0.25, 0.0, 1.0));
                    }
                    if ((brick_meta & 4u) != 0u) {
                        fade = max(fade, clamp((r_vine - b_dist_m) * 0.25, 0.0, 1.0));
                    }
                    if (fade > 0.01) {
                        var o_m = o;
                        if (has_wind) {
                            let w_off = sv_shadow_crown_disp(b_org + 4.0, sv_shadow.wind_time.y);
                            o_m = vec3<f32>(o.x - w_off.x, o.y - w_off.y, o.z);
                        }
                        let t_m_end = min(t_next_b, t1);
                        let p_m0 = (o_m + d * t_b - b_org) * 0.5;
                        var mc = clamp(vec3<i32>(floor(p_m0)), vec3<i32>(0), vec3<i32>(3));
                        let m_bound = b_org + vec3<f32>(mc + select(vec3<i32>(0), vec3<i32>(1), up)) * 2.0;
                        var t_max_m = select(vec3<f32>(BIG), (m_bound - o_m) * inv, moving);
                        let t_delta_m = select(vec3<f32>(BIG), abs(2.0 * inv), moving);
                        var t_m = t_b;
                        let cell_tau = 0.58 * fade;
                        for (var m_step = 0; m_step < 10; m_step++) {
                            if (t_m >= t_m_end || tau >= 2.4 || any(mc < vec3<i32>(0)) || any(mc > vec3<i32>(3))) {
                                break;
                            }
                            if (sv_shadow_macro_bit(macro_lo, macro_hi, mc)) {
                                tau += cell_tau;
                            }
                            let mx_m = t_max_m.x <= t_max_m.y && t_max_m.x <= t_max_m.z;
                            let my_m = !mx_m && t_max_m.y <= t_max_m.z;
                            let mmask = vec3<bool>(mx_m, my_m, !mx_m && !my_m);
                            t_m = select(select(t_max_m.z, t_max_m.y, my_m), t_max_m.x, mx_m);
                            mc += select(vec3<i32>(0), step_i, mmask);
                            t_max_m += select(vec3<f32>(0.0), t_delta_m, mmask);
                        }
                    }
                }
            }
        }
        let bmask = vec3<bool>(bx, by, !bx && !by);
        t_b = t_next_b;
        b += select(vec3<i32>(0), step_i, bmask);
        t_max_b += select(vec3<f32>(0.0), t_delta_b, bmask);
    }
    return exp(-tau);
}

// Distance in metres along a level-0 3D sun shadow ray beyond which non-translucent,
// non-absorbing Full bricks escalate to 8^3 coarse brick occupancy (ADR-0122, Plan 0156,
// Plan 0176): `3.2 m`, equal to `32.0` voxels at `0.10 m` and `64.0` voxels at `0.05 m`.
const SUN_3D_ESCALATE_M: f32 = 3.2;

fn sun_3d_escalate_t() -> f32 {
    return SUN_3D_ESCALATE_M / max(sky.voxel_size, 1e-4);
}

// Uniform clip-chunk table-entry flag is `CLIP_UNIFORM_BIT` from the prelude.

// Walk one resident clip level `k` (`1..=3`) along `o + d * t` from world distance `t_in`.
// Returns -1.0 on an opaque hit, else the world distance `t` where the ray leaves level `k`'s
// resident chunks (an ABSENT entry or the level window's boundary) so the caller escalates to
// `k + 1`. Scalar shifts throughout keep NVIDIA Vulkan codegen safe.
fn sun_walk_clip_level(
    o: vec3<f32>,
    d: vec3<f32>,
    inv: vec3<f32>,
    t_in: f32,
    k: u32,
) -> f32 {
    let w = far.window;
    if (w <= 0) {
        return t_in;
    }
    let cell_vox = f32(1u << k);
    let inv_cell = 1.0 / cell_vox;
    let ok = o * inv_cell;
    var tk = t_in * inv_cell;

    let lo_c = clip_min(k);
    let bmin_i = lo_c * 64;
    let bmax_i = (lo_c + vec3<i32>(w)) * 64;
    let level_base = far.table_base + (k - 1u) * u32(w * w * w);

    var v = voxel_at(ok + d * tk, d);
    if (any(v < bmin_i) || any(v >= bmax_i)) {
        return t_in;
    }

    var in_chunk = false;
    var cur_chunk = vec3<i32>(0);
    var cur_entry = ABSENT;
    var cur_base = 0u;
    var bits_word = ABSENT;
    var bits = vec2<u32>(0u);
    var in_brick = false;
    var cur_brick = vec3<i32>(0);
    var brick_entry = 0u;
    var brick_shard = 0u;
    var brick_base = 0u;
    var mask_word = ABSENT;
    var mask = vec4<u32>(0u);

    let max_steps = u32(w) * 16u + 64u;
    for (var step = 0u; step < max_steps; step++) {
        if (any(v < bmin_i) || any(v >= bmax_i)) {
            return tk * cell_vox;
        }
        let chunk = vec3<i32>(v.x >> 6u, v.y >> 6u, v.z >> 6u);
        if (!in_chunk || any(chunk != cur_chunk)) {
            in_chunk = true;
            cur_chunk = chunk;
            in_brick = false;
            bits_word = ABSENT;
            let wr = wrap_rel3(chunk - lo_c, clip_min_mod(k), vec3<i32>(w));
            cur_entry = chunk_table[level_base + u32(wr.x + w * (wr.y + w * wr.z))];
            cur_base = (cur_entry & RECORD_MASK) * RECORD_WORDS;
        }
        if (cur_entry == ABSENT) {
            return tk * cell_vox;
        }
        var size = 0;
        if ((cur_entry & CLIP_UNIFORM_BIT) != 0u) {
            if ((cur_entry & EMPTY_BIT) != 0u) {
                size = 64;
            } else {
                return -1.0;
            }
        } else if ((cur_entry & EMPTY_BIT) != 0u) {
            size = 64;
        } else {
            let lc = v - chunk * 64;
            let b = vec3<i32>(lc.x >> 3u, lc.y >> 3u, lc.z >> 3u);
            let gx = u32(b.x >> 1u);
            let gy = u32(b.y >> 1u);
            let gz = u32(b.z >> 1u);
            let bw = cur_base + 4u * gz + (gy >> 1u);
            if (bw != bits_word) {
                bits_word = bw;
                bits = vec2<u32>(chunk_records[bw], chunk_records[bw + 2u]);
            }
            let bm = 0x0303u << (2u * gx + 16u * (gy & 1u));
            if (((bits.x | bits.y) & bm) == 0u) {
                size = 16;
            } else {
                if (!in_brick || any(b != cur_brick)) {
                    in_brick = true;
                    cur_brick = b;
                    brick_entry = chunk_records[cur_base + ENTRY_WORD + u32(b.x + 8 * (b.y + 8 * b.z))];
                    if ((brick_entry & FULL_BIT) != 0u) {
                        let slot = shard_index(brick_entry & UNIT_MASK, 0u, params.units_per_shard);
                        brick_shard = slot.x;
                        brick_base = slot.y;
                    }
                }
                if (brick_entry == 0u) {
                    size = 8;
                } else if ((brick_entry & FULL_BIT) == 0u) {
                    return -1.0;
                } else {
                    let l = vec3<u32>(lc - b * 8);
                    let idx = l.x + 8u * (l.y + 8u * l.z);
                    let qx = l.x >> 2u;
                    let qy = l.y >> 2u;
                    let qz = l.z >> 2u;
                    let w_off = 8u * qz + qy;
                    let w4 = (brick_entry & UNIT_MASK) * UNIT_WORDS + w_off;
                    if (w4 != mask_word) {
                        mask_word = w4;
                        mask = brick_mask4(brick_shard, brick_base + w_off);
                    }
                    if (((mask.x | mask.y | mask.z | mask.w) & (0x0F0F0F0Fu << (4u * qx))) == 0u) {
                        size = 4;
                    } else {
                        let hx = l.x >> 1u;
                        let hy = l.y >> 1u;
                        let j = 2u * ((l.z >> 1u) & 1u);
                        if (((mask[j] | mask[j + 1u]) & (0x0303u << (2u * hx + 16u * (hy & 1u)))) == 0u) {
                            size = 2;
                        } else if ((mask[l.z & 3u] & (1u << (idx & 31u))) == 0u) {
                            size = 1;
                        } else {
                            return -1.0;
                        }
                    }
                }
            }
        }
        let ex = exit_cell(ok, d, inv, v, size);
        tk = ex.t;
        v = ex.v;
    }
    return tk * cell_vox;
}

// Stateless 1-ray center-of-disc 3D hierarchical sun visibility across level 0 (fine -> coarse
// 8^3 bricks past SUN_3D_ESCALATE_T, honouring `walk.saw_translucent` and STYLE_ABSORB) and
// resident 1-bit clip levels 1..=3 (ADR-0122, Plan 0156, ADR-0121). Returns `x < 0.0` where no
// key light falls on the face, `vec4(0.0)` in shadow, or RGB transmittance in `xyz` when lit
// with `w = 1.0` when translucent glass tinted the beam (`0.0` when untinted).
fn sun_visibility_3d(rec: HitRecord, ns: vec3<f32>) -> vec4<f32> {
    if (all(key_light_at(rec.p, rec.n) <= vec3<f32>(0.0))
        || (params.lighting & LIGHTING_HOOK_KEY_OFF) != 0u) {
        return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    if (rec.level > 0u && (params.lighting2 & LIGHTING2_HOOK_FAR_LIT) != 0u) {
        return vec4<f32>(1.0, 1.0, 1.0, 0.0);
    }
    let d = sky.key_dir;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let face_lit = dot(ns, d) > 0.0;
    let bias_dir = select(rec.n, ns, face_lit);
    var trans = 1.0;
    var t_world = 0.0;
    var start_level = rec.level;
    var o0 = vec3<f32>(0.0);
    var saw_t = false;
    var saw_g = false;
    var end0 = 0.0;

    if (rec.level == 0u) {
        o0 = sky_origin(rec.p, ns);
        if (!face_lit && !rec.entity && rec.axis >= 0) {
            o0 = shadow_origin(rec.p, ns) + rec.n * LIFT;
        }
        skip_origin_cell = any(ray_lift != vec3<f32>(0.0)) || !face_lit;
        absorb_on = (params.lighting & LIGHTING_SHADOW_STYLES) != 0u;
        absorb_tau = 0.0;
        sky_rule = true;
        brick_coarse_t = sun_3d_escalate_t();
        let hit0 = shadowed_styled(o0, d, KEY_RAY_LEN);
        brick_coarse_t = BIG;
        sky_rule = false;
        absorb_on = false;
        skip_origin_cell = false;
        if (hit0) {
            return vec4<f32>(0.0);
        }
        saw_t = walk.saw_translucent;
        saw_g = walk.saw_glass;
        end0 = max(dot(march_end - o0, d), 0.0);
        if (ENTITY_SHADOWS && (params.lighting2 & LIGHTING2_ENTITY_SUN) != 0u) {
            entity_first_hit = true;
            entity_skip_origin_solid = rec.entity;
            let e_hit = entity_march(o0, d, KEY_RAY_LEN).found;
            entity_skip_origin_solid = false;
            entity_first_hit = false;
            if (e_hit) {
                return vec4<f32>(0.0);
            }
        }
        trans = exp(-absorb_tau);
        t_world = end0;
        start_level = 1u;
    }

    for (var k = start_level; k <= far.levels; k++) {
        if (k == 0u) {
            continue;
        }
        let cell_vox = f32(1u << k);
        let bias = select(1.5 * cell_vox, max(1.0, cell_vox), face_lit);
        let o_k = rec.p + bias_dir * bias;
        let next_t = sun_walk_clip_level(o_k, d, inv, t_world, k);
        if (next_t < 0.0) {
            return vec4<f32>(0.0);
        }
        t_world = next_t;
    }
    var rgb = vec3<f32>(trans);
    var tinted = 0.0;
    if (rec.level == 0u && (sv_shadow.origin_mode.w & 4) != 0) {
        rgb *= sv_shadow_dapple(o0, d, end0);
    }
    if (rec.under_liquid && (params.lighting2 & LIGHTING2_LIQUID) != 0u && saw_t) {
        let p_liq = rec.p + ns * 1e-3;
        let liq_len = max(dot(march_end - p_liq, d), 0.0);
        let lt = liquid_shadow_transmit(p_liq, d, liq_len);
        rgb *= lt;
        if (any(lt < vec3<f32>(0.9999))) {
            tinted = 1.0;
        }
    }
    if (saw_g && params.translucent_layers > 0u) {
        let gt0 = translucent_transmit_dist(o0, d, end0);
        if (gt0.w >= 0.0 && any(gt0.xyz < vec3<f32>(0.9999))) {
            var gt = gt0.xyz;
            // Deterministic frosted cathedral-glass cross softening (Plan 0155 Phase 4c): only on
            // rays that crossed translucent stained glass (`0` cost on outdoor/non-glass pixels),
            // blend 4 fixed orthogonal tangent taps around `d` with zero per-pixel randomness so
            // wall/floor projections soften smoothly with zero RGB confetti grain.
            if (view_mode() != VIEW_STEPS) {
                let a_ref = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(d.x) > 0.9);
                let tx = normalize(cross(a_ref, d));
                let ty = cross(d, tx);
                let span = min(gt0.w + 6.0 / glass_dm_per_voxel(), end0);
                let spread = 0.024;
                var sum = gt0.xyz * 0.36;
                brick_coarse_t = sun_3d_escalate_t();
                for (var k = 0u; k < 4u; k++) {
                    let s = select(-spread, spread, (k & 1u) == 0u);
                    let off = select(ty * s, tx * s, k < 2u);
                    let dk = normalize(d + off);
                    if (!shadowed_walk(o0, dk, span, true)) {
                        let tap = select(
                            vec3<f32>(1.0),
                            translucent_transmit(o0, dk, span),
                            walk.saw_glass,
                        );
                        sum += 0.16 * tap;
                    }
                }
                brick_coarse_t = BIG;
                gt = sum;
            }
            rgb *= gt;
            tinted = 1.0;
        }
    }
    if (clouds_bsm_active()) {
        let p_m = cloud_world_m_from_voxel(rec.p, params.voxel_size, clouds.bsm_right.w);
        rgb *= cloud_bsm_transmittance(cloud_bsm_in, p_m);
    }
    return vec4<f32>(rgb, tinted);
}

// The key light's ray's origin offset at the light pass's pixel beyond its shadow origin:
// light.wgsl's `LIFT` voxels along the shading normal times the far normal's blend weight where
// that is over one half, else 0 (`set_ray_lift`). A nonzero lift also sets the walk's
// `skip_origin_cell`. The sky rays take `sky_ray_frame` instead.
var<private> ray_lift: vec3<f32> = vec3<f32>(0.0);

// Sets `ray_lift` for a world cube-face hit `rec` seen by view `v` in the face normal mode: its
// shading normal times LIFT and the far normal's weight, where the weight is over one half.
fn set_ray_lift(rec: HitRecord, v: View) {
    ray_lift = vec3<f32>(0.0);
    if (rec.entity || rec.subvoxel != 0u || rec.axis < 0 || normal_mode() != NORMAL_FACE
        || (params.lighting & LIGHTING_HOOK_NO_STAIR) != 0u) {
        return;
    }
    let w = far_normal_weight(v, rec.t);
    if (w > 0.5) {
        ray_lift = rec.n * (LIFT * w);
    }
}

// Where the key and sky rays of a hit at `p` with shadow normal `ns` start: its shadow origin,
// lifted by `ray_lift`.
fn sky_origin(p: vec3<f32>, ns: vec3<f32>) -> vec3<f32> {
    return shadow_origin(p, ns) + ray_lift;
}

// The random-number dimensions of the sky rays, two a ray, above the key light's.
const SKY_DIM: u32 = 1002u;

// A sky ray's length cap in metres (Plan 0176): `51.2 m`, equal to `512.0` voxels at `0.10 m`
// and `1024.0` voxels at `0.05 m`; a ray that reaches it reached the sky iff it ends above its
// column's top.
const SKY_RAY_M: f32 = 51.2;

fn sky_ray_voxels() -> f32 {
    return SKY_RAY_M / max(sky.voxel_size, 1e-4);
}

// The sky rays' normal (xyz) and lift (w) at hit `rec` with shadow normal `ns`, the bake's
// at every distance (light.wgsl's `sky_ray`): a world cube face at level 0 takes its voxel's
// 27-count gradient normal (`ns` where it vanishes) and LIFT, whatever the normal mode and the
// far normal's weight; a clip level's hit its clip normal (`rec.n`) and LIFT; an entity hit
// takes `rec.n` with downward `z` reflected above the horizon (`abs(rec.n.z)`) and no lift so
// downward soffits measure outdoor sky openness for ground-reflected ambient light instead of
// returning 0 unconditionally; non-face world hits and LIGHTING_HOOK_NO_STAIR take `rec.n` and
// no lift.
fn sky_ray_frame(rec: HitRecord, ns: vec3<f32>) -> vec4<f32> {
    if (rec.entity) {
        return vec4<f32>(vec3<f32>(rec.n.x, rec.n.y, abs(rec.n.z)), 0.0);
    }
    if (rec.axis < 0 || (params.lighting & LIGHTING_HOOK_NO_STAIR) != 0u) {
        return vec4<f32>(rec.n, 0.0);
    }
    if (rec.level > 0u) {
        return vec4<f32>(rec.n, LIFT);
    }
    let v_sky = select(store_voxel(rec.p, ns), subvoxel_host_voxel(rec.p), rec.subvoxel != 0u);
    let h = Hit(true, v_sky, rec.axis, rec.t, rec.material);
    return vec4<f32>(gradient27_normal(h, ns), LIFT);
}

// The sky ray's visibility at hit `rec`, shadow normal `ns`, lighting pixel `px` (ADR-0070):
// one cosine-weighted sky ray (`sky_ray`, about and lifted along `sky_ray_frame`'s normal,
// capped at SKY_RAY_VOXELS) weighed by its transmittance through SHADOW_ABSORB materials; a ray
// below the horizon counts as blocked (the ground there is unknown, and it is rock more often
// than lit sky). Its expectation is the visibility the bake stores at the same face, so the
// temporal pass colours it as the baked one: times the sky's irradiance above the horizon about
// the normal. 0 when `LIGHTING_HOOK_SKY_RAYS_OFF` is set.
fn sky_visibility_sample(rec: HitRecord, ns: vec3<f32>, px: vec2<u32>) -> f32 {
    if ((params.lighting & LIGHTING_HOOK_SKY_RAYS_OFF) != 0u) {
        return 0.0;
    }
    let fr = sky_ray_frame(rec, ns);
    skip_entity_sky = rec.entity && rec.n.z < 0.0;
    let open = sky_ray(
        rec.p,
        ns,
        fr.xyz,
        fr.w,
        rand(px, SKY_DIM),
        rand(px, SKY_DIM + 1u),
        sky_ray_voxels(),
        true,
        (params.lighting & LIGHTING_SHADOW_STYLES) != 0u,
        (params.lighting & LIGHTING_HOOK_SKY_END_IS_SKY) != 0u,
    );
    skip_entity_sky = false;
    return open;
}
