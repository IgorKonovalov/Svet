// Post-FSR 2 instanced 3D oriented-box micro-rubble render pass (`ADR-0138`, `Plan 0196`
// Phase 2). Compiled after the prelude (`frame/compose.rs`).
//
// Draws live chips from the lazy GPU ring directly onto `Targets::output` (`Rgba8Unorm`) bound
// with a lazy output-sized `Depth16Unorm` z-buffer (reverse-Z, `Greater`), after `"fsr2 tone"`
// and before `"precip"` and `"exposure"`. Never touches `meter_tiles` (`0` exposure pumping).
//
// Bindings, group 0 (VERTEX_FRAGMENT):
//   0  uniform        rubble          `RubbleDrawUniform` (`rubble.rs`)
//   1  uniform        exposure_state  `ExposureState` (`exposure.rs`)
//   2  storage, read  chips           `array<Chip>` (`64 B` chip ring)
//   3  storage, read  materials       material rows (`GpuWorld::materials`)
//   4  storage, read  emission_scale  per-material emission scales (`Frame::state.emission_scale`)
//   5  storage, read  store           light store pool (`Frame::baked.pool`, `bake::Store`)
//   6  storage, read  chunk_table     near mirror chunk table (`GpuWorld::table`)
//   7  storage, read  chunk_records   near mirror chunk records (`GpuWorld::records`)
//   8..11 storage, r  brick_pool0..3  near mirror brick pool shards (`GpuWorld::pool_shard`)
//  12  texture_2d     hit_pos         internal-resolution hit positions (`Rgba32Float`, `t` in `.w`)
//  13  texture_2d     column_map      near column map (`R32Sint` top opaque voxel z)
//  14  uniform        sky_e           directional sky irradiance (`array<vec4<f32>, 6>`)

const RUBBLE_PI: f32 = 3.14159265358979;
const RUBBLE_COL_CELL: i32 = 2;
const RUBBLE_COL_CELLS: i32 = 32;
const RUBBLE_COL_NONE: i32 = -2147483647 - 1;
const RUBBLE_GROUND_BOUNCE: f32 = 0.35;

// Flag bits in `rubble.draw_info.x` are defined by the prelude (`RD_*`, `rubble.rs`).

struct Chip {
    pos: vec3<f32>,
    half: f32,
    vel: vec3<f32>,
    flags: u32,
    rot_q: vec4<f32>,
    ang_vel: vec3<f32>,
    mat_and_age: u32,
};

struct ExposureState {
    current: f32,
    previous: f32,
    adapted_log2: f32,
    metered_log2: f32,
    frame: u32,
    flags: u32,
    sky: f32,
};

struct RubbleDrawUniform {
    // [cam_origin_x, y, z (voxels), voxel_size_m]
    cam_origin: vec4<f32>,
    // [cam_right_x, y, z, tan_left]
    cam_right: vec4<f32>,
    // [cam_up_x, y, z, tan_right]
    cam_up: vec4<f32>,
    // [cam_fwd_x, y, z, tan_up]
    cam_fwd: vec4<f32>,
    // [tan_down, output_w, output_h, internal_w]
    cam_misc: vec4<f32>,
    // [internal_h, manual_exposure, near_z, max_dist]
    cam_misc2: vec4<f32>,
    // [key_dir_x, y, z, has_key]
    key_dir: vec4<f32>,
    // [key_e_r, g, b (surface-attenuated), sky_on]
    key_e: vec4<f32>,
    // [lamp_pos_x, y, z, lamp_intensity]
    lamp_pos: vec4<f32>,
    // [lamp_dir_x, y, z, lamp_cos_inner]
    lamp_dir: vec4<f32>,
    // [lamp_col_r, g, b, lamp_cos_outer]
    lamp_col: vec4<f32>,
    // [window_min_x, y, z, window_min_mod]
    window_min: vec4<i32>,
    // [window_size_x, y, z, units_per_shard]
    window_size: vec4<i32>,
    // [store_origin_x, y, z, store_shift]
    store_origin: vec4<i32>,
    // [store_size_x, y, z, shard_magic]
    store_size: vec4<i32>,
    // [flags, frame, populated, sun_steps]
    draw_info: vec4<u32>,
};

@group(0) @binding(0) var<uniform> rubble: RubbleDrawUniform;
@group(0) @binding(1) var<uniform> exposure_state: ExposureState;
@group(0) @binding(2) var<storage, read> chips: array<Chip>;
@group(0) @binding(3) var<storage, read> materials: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> emission_scale: array<f32>;
@group(0) @binding(5) var<storage, read> store: array<u32>;
@group(0) @binding(6) var<storage, read> chunk_table: array<u32>;
@group(0) @binding(7) var<storage, read> chunk_records: array<u32>;
@group(0) @binding(8) var<storage, read> brick_pool0: array<u32>;
@group(0) @binding(9) var<storage, read> brick_pool1: array<u32>;
@group(0) @binding(10) var<storage, read> brick_pool2: array<u32>;
@group(0) @binding(11) var<storage, read> brick_pool3: array<u32>;
@group(0) @binding(12) var hit_pos: texture_2d<f32>;
@group(0) @binding(13) var column_map: texture_2d<i32>;
@group(0) @binding(14) var<uniform> sky_e: array<vec4<f32>, 6>;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) lit_color: vec3<f32>,
};

fn rd_log_depth(zv: f32) -> f32 {
    let near_z = rubble.cam_misc2.z;
    let max_dist = rubble.cam_misc2.w;
    let z_clamped = clamp(zv, near_z, max_dist);
    return 1.0 - log2(z_clamped / near_z) / log2(max_dist / near_z);
}

fn rd_quat_rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

fn rd_collapsed() -> VOut {
    return VOut(
        vec4<f32>(2.0, 2.0, 2.0, 1.0),
        vec3<f32>(0.0),
    );
}

fn rd_face_basis(face: u32) -> mat3x3<f32> {
    switch face {
        case 0u: { return mat3x3<f32>(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 1u: { return mat3x3<f32>(vec3<f32>(-1.0, 0.0, 0.0), vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 2u: { return mat3x3<f32>(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(-1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 3u: { return mat3x3<f32>(vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 4u: { return mat3x3<f32>(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0)); }
        default: { return mat3x3<f32>(vec3<f32>(0.0, 0.0, -1.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, -1.0, 0.0)); }
    }
}

fn rd_quad_corner(corner_idx: u32) -> vec2<f32> {
    switch corner_idx {
        case 0u: { return vec2<f32>(-1.0, -1.0); }
        case 1u: { return vec2<f32>(1.0, -1.0); }
        case 2u: { return vec2<f32>(1.0, 1.0); }
        default: { return vec2<f32>(-1.0, 1.0); }
    }
}

fn rd_floor_div(a: vec3<i32>, b: i32) -> vec3<i32> {
    return a >> vec3<u32>(countTrailingZeros(u32(b)));
}

fn rd_wrap_rel3(rel: vec3<i32>, min_mod: vec3<i32>, size: vec3<i32>) -> vec3<i32> {
    let s = rel + min_mod;
    return select(s, s - size, s >= size);
}

fn rd_wrap_rel2(rel: vec2<i32>, min_mod: vec2<i32>, size: vec2<i32>) -> vec2<i32> {
    let s = rel + min_mod;
    return select(s, s - size, s >= size);
}

fn rd_window_min_mod() -> vec3<i32> {
    let m = u32(rubble.window_min.w);
    return vec3<i32>(i32(m & 1023u), i32((m >> 10u) & 1023u), i32((m >> 20u) & 1023u));
}

fn rd_shard_word(unit: u32, word: u32) -> u32 {
    let ups = u32(rubble.window_size.w);
    let magic = u32(rubble.store_size.w);
    let shard = ((unit >> 12u) * (magic & 0xFFFFu)) >> (magic >> 16u);
    let idx = (unit - shard * ups) * UNIT_WORDS + word;
    switch shard {
        case 0u: { return brick_pool0[idx]; }
        case 1u: { return brick_pool1[idx]; }
        case 2u: { return brick_pool2[idx]; }
        default: { return brick_pool3[idx]; }
    }
}

fn rd_solid_at(v: vec3<i32>) -> bool {
    let chunk = rd_floor_div(v, 64);
    let rel = chunk - rubble.window_min.xyz;
    let w = rubble.window_size.xyz;
    if (any(rel < vec3<i32>(0)) || any(rel >= w)) {
        return false;
    }
    let wr = rd_wrap_rel3(rel, rd_window_min_mod(), w);
    let t = chunk_table[u32(wr.x + w.x * (wr.y + w.y * wr.z))];
    if (t == ABSENT || (t & (EMPTY_BIT | LOD_BIT)) != 0u) {
        return false;
    }
    let local = v - chunk * 64;
    let b = rd_floor_div(local, 8);
    let entry = chunk_records[
        (t & RECORD_MASK) * RECORD_WORDS + ENTRY_WORD + u32(b.x + 8 * (b.y + 8 * b.z))
    ];
    if (entry == 0u) {
        return false;
    }
    if ((entry & FULL_BIT) == 0u) {
        return (entry & TRANSLUCENT_BIT) == 0u;
    }
    let unit = entry & UNIT_MASK;
    let l = vec3<u32>(local - b * 8);
    let i = l.x + 8u * (l.y + 8u * l.z);
    return ((rd_shard_word(unit, i >> 5u) >> (i & 31u)) & 1u) != 0u;
}

fn rd_column_top(p: vec3<f32>) -> i32 {
    let lo = rubble.window_min.xy * 64;
    let hi = (rubble.window_min.xy + rubble.window_size.xy) * 64 - vec2<i32>(1);
    let raw = vec2<i32>(floor(p.xy));
    if (any(raw < lo) || any(raw > hi)) {
        return RUBBLE_COL_NONE;
    }
    let c = vec2<i32>(raw.x >> 6u, raw.y >> 6u);
    let tile = rd_wrap_rel2(c - rubble.window_min.xy, rd_window_min_mod().xy, rubble.window_size.xy);
    let local = (raw - c * 64) / RUBBLE_COL_CELL;
    return textureLoad(column_map, tile * RUBBLE_COL_CELLS + local, 0).x;
}

// 3D voxel DDA toward the key light (dynamic step count in `rubble.draw_info.w`) with a
// conservative `column_map` open-sky check: on open sunlit courtyards where `origin` and far
// ray taps stay strictly above `column_top`, a 6-step local DDA suffices; near walls, roofs,
// or deep pits, the full 3D voxel DDA traces exact shadows.
fn rd_sun_visibility(origin: vec3<f32>, dir: vec3<f32>) -> f32 {
    if ((rubble.draw_info.x & RD_SHADOWS) == 0u) {
        return 1.0;
    }
    if (dir.z <= 0.001) {
        return 0.0;
    }
    let top0 = rd_column_top(origin);
    var open_sky = top0 == RUBBLE_COL_NONE || origin.z >= f32(top0);
    if (open_sky) {
        var check_offs = array<f32, 4>(4.0, 12.0, 28.0, 64.0);
        for (var k = 0u; k < 4u; k++) {
            let q = origin + dir * check_offs[k];
            let top = rd_column_top(q);
            if (top != RUBBLE_COL_NONE && q.z <= f32(top + 1)) {
                open_sky = false;
                break;
            }
        }
    }
    var v = vec3<i32>(floor(origin));
    let step_i = vec3<i32>(
        select(-1, 1, dir.x >= 0.0),
        select(-1, 1, dir.y >= 0.0),
        select(-1, 1, dir.z >= 0.0),
    );
    let inv = vec3<f32>(
        select(1.0e30, 1.0 / abs(dir.x), abs(dir.x) > 1e-6),
        select(1.0e30, 1.0 / abs(dir.y), abs(dir.y) > 1e-6),
        select(1.0e30, 1.0 / abs(dir.z), abs(dir.z) > 1e-6),
    );
    let next_b = vec3<f32>(v) + vec3<f32>(
        select(0.0, 1.0, dir.x >= 0.0),
        select(0.0, 1.0, dir.y >= 0.0),
        select(0.0, 1.0, dir.z >= 0.0),
    );
    var t_max = abs(next_b - origin) * inv;
    var t = 0.0;
    let max_steps = select(rubble.draw_info.w, min(rubble.draw_info.w, 4u), open_sky);
    let win_max_z = (rubble.window_min.z + rubble.window_size.z) * 64;

    for (var s = 0u; s < max_steps; s++) {
        if (v.z >= win_max_z) {
            return 1.0;
        }
        if (rd_solid_at(v)) {
            return 0.0;
        }
        if (t_max.x <= t_max.y && t_max.x <= t_max.z) {
            t = t_max.x;
            t_max.x += inv.x;
            v.x += step_i.x;
        } else if (t_max.y <= t_max.z) {
            t = t_max.y;
            t_max.y += inv.y;
            v.y += step_i.y;
        } else {
            t = t_max.z;
            t_max.z += inv.z;
            v.z += step_i.z;
        }
    }
    if (open_sky) {
        return 1.0;
    }
    var far_offs = array<f32, 4>(8.0, 20.0, 44.0, 96.0);
    for (var k = 0u; k < 4u; k++) {
        let q = origin + dir * (t + far_offs[k]);
        let top = rd_column_top(q);
        if (top != RUBBLE_COL_NONE && q.z <= f32(top + 1)) {
            return 0.0;
        }
    }
    return 1.0;
}

fn rd_rgb9e5_decode(w: u32) -> vec3<f32> {
    let m = vec3<u32>(w & 511u, (w >> 9u) & 511u, (w >> 18u) & 511u);
    return vec3<f32>(m) * ldexp(1.0, i32(w >> 27u) - 24);
}

fn rd_store_rec_at(p: vec3<f32>) -> u32 {
    let sz = rubble.store_size.xyz;
    if (sz.x <= 0 || sz.y <= 0 || sz.z <= 0) {
        return 0u;
    }
    let shift = u32(rubble.store_origin.w);
    let cell = vec3<i32>(floor(p)) >> vec3<u32>(shift);
    let per = 3u - shift;
    let b = cell >> vec3<u32>(per);
    let c = b >> vec3<u32>(3u);
    let w = c - rubble.store_origin.xyz;
    if (any(w < vec3<i32>(0)) || any(w >= sz)) {
        return 0u;
    }
    let word = store[STORE_TABLE + u32(w.x + sz.x * (w.y + sz.y * w.z))];
    let block = word & TABLE_FIRST;
    if (block == 0u) {
        return 0u;
    }
    let s = b & vec3<i32>(7);
    let dir = store[block + u32(s.x + 8 * (s.y + 8 * s.z))];
    if (dir == 0u) {
        return 0u;
    }
    let n = 1 << per;
    let l = cell & vec3<i32>(n - 1);
    let sub = u32(l.x + n * (l.y + n * l.z));
    let cells = u32(n * n * n);
    return block + (dir >> 11u) - BRICK_WORDS * cells + BRICK_WORDS * sub;
}

fn rd_sky_open_dir(dir: u32) -> vec3<f32> {
    if (dir == 4u) {
        return vec3<f32>(0.0);
    }
    var a = sky_e;
    return a[dir].xyz * select(2.0, 1.0, dir == 5u);
}

// Estimates cosine-weighted sky visibility from `column_map` cardinal horizon rings (`+-4`, `+-12`
// voxels) around `p` when no fresh `bake::Store` record is available (freshly carved pits or
// unbaked chunks). Loop count is bounded by `rubble.draw_info.w` so llvmpipe does not unroll
// `rd_column_top` into straight-line IR.
fn rd_column_sky_vis(p: vec3<f32>) -> f32 {
    let top_here = rd_column_top(p);
    let under_roof = top_here != RUBBLE_COL_NONE && p.z < f32(top_here);
    var dirs = array<vec2<f32>, 4>(
        vec2<f32>(1.0, 0.0),
        vec2<f32>(-1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );
    let n_dirs = min(rubble.draw_info.w, 4u);
    var vis_sum = 0.0;
    for (var d = 0u; d < n_dirs; d++) {
        var max_tan = 0.0;
        let q4 = vec3<f32>(p.xy + dirs[d] * 4.0, p.z);
        let t4 = rd_column_top(q4);
        if (t4 != RUBBLE_COL_NONE) {
            max_tan = max(max_tan, max(f32(t4 + 1) - p.z, 0.0) * 0.25);
        }
        let q12 = vec3<f32>(p.xy + dirs[d] * 12.0, p.z);
        let t12 = rd_column_top(q12);
        if (t12 != RUBBLE_COL_NONE) {
            max_tan = max(max_tan, max(f32(t12 + 1) - p.z, 0.0) * (1.0 / 12.0));
        }
        vis_sum += 1.0 / (1.0 + max_tan * max_tan);
    }
    let open_vis = vis_sum / f32(max(n_dirs, 1u));
    return select(open_vis, min(open_vis, 0.15) * 0.5 + 0.05, under_roof);
}

// Probes solid support/neighbor voxels around a chip for a `bake::Store` record: `bake::Store`
// only records exposed solid voxels, so air-cell lookups at `sample_p` miss at fine bands.
// Dynamic loop bound (`draw_info.w`) avoids LLVM unrolling `rd_store_rec_at` 7x.
fn rd_find_support_store(chip_pos: vec3<f32>, half: f32, sample_p: vec3<f32>, sky_on: bool) -> u32 {
    if (rubble.store_size.x <= 0 || rubble.store_size.y <= 0 || rubble.store_size.z <= 0) {
        return 0u;
    }
    let d = half + 0.55;
    var probes = array<vec3<f32>, 7>(
        chip_pos - vec3<f32>(0.0, 0.0, d),
        chip_pos - vec3<f32>(0.0, 0.0, d + 1.0),
        sample_p,
        chip_pos + vec3<f32>(d, 0.0, 0.0),
        chip_pos - vec3<f32>(d, 0.0, 0.0),
        chip_pos + vec3<f32>(0.0, d, 0.0),
        chip_pos - vec3<f32>(0.0, d, 0.0),
    );
    let n_probes = min(rubble.draw_info.w, 7u);
    var fallback = 0u;
    for (var i = 0u; i < n_probes; i++) {
        let rec = rd_store_rec_at(probes[i]);
        if (rec == 0u) {
            continue;
        }
        let mask = store[rec + 6u] >> 16u;
        if (mask == 0u) {
            continue;
        }
        if (fallback == 0u) {
            fallback = rec;
        }
        if (!sky_on) {
            return rec;
        }
        let vis_w = store[rec + VIS_WORD + 1u];
        if ((vis_w & VIS_BAKED) != 0u && (vis_w & SKY_STALE) == 0u) {
            return rec;
        }
    }
    return fallback;
}

fn rd_sky_and_store_irradiance(chip_pos: vec3<f32>, half: f32, p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let sky_on = rubble.key_e.w > 0.5;
    let wx = n.x * n.x;
    let wy = n.y * n.y;
    let wz = n.z * n.z;
    let fx = select(0u, 1u, n.x > 0.0);
    let fy = select(2u, 3u, n.y > 0.0);
    let fz = select(4u, 5u, n.z > 0.0);
    var a = sky_e;
    let mean_h = 0.25 * (a[0].xyz + a[1].xyz + a[2].xyz + a[3].xyz);
    let ez = select(RUBBLE_GROUND_BOUNCE * mean_h, a[5].xyz, n.z >= 0.0);
    let e_open = a[fx].xyz * wx + a[fy].xyz * wy + ez * wz;

    let rec = rd_find_support_store(chip_pos, half, p, sky_on);

    var emissive_gi = vec3<f32>(0.0);
    var have_store_sky = false;
    var sky_from_store = vec3<f32>(0.0);

    if (rec != 0u) {
        let tail = store[rec + 6u];
        let scale = emission_scale[tail & 0xFFFFu];
        let mask = tail >> 16u;
        let vis_w = store[rec + VIS_WORD + 1u];
        let vis_fresh = (vis_w & VIS_BAKED) != 0u && (vis_w & SKY_STALE) == 0u;
        var faces = array<u32, 3>(fx, fy, fz);
        var weights = array<f32, 3>(wx, wy, wz);
        var w_em = 0.0;
        var w_sky = 0.0;
        for (var k = 0u; k < 3u; k++) {
            let f = faces[k];
            let wk = weights[k];
            if (((mask >> f) & 1u) != 0u) {
                emissive_gi += rd_rgb9e5_decode(store[rec + f]) * (scale * wk);
                w_em += wk;
                if (sky_on && vis_fresh) {
                    let b = f32((store[rec + VIS_WORD + f / 4u] >> (8u * (f % 4u))) & 255u) / 255.0;
                    let v_lin = b * b;
                    sky_from_store += rd_sky_open_dir(f) * (v_lin * wk);
                    w_sky += wk;
                }
            }
        }
        if (w_em > 0.0) {
            emissive_gi /= w_em;
        } else {
            // Side/bottom chip faces resting on a floor whose only exposed face is `+Z` still
            // inherit the floor record's baked emissive GI.
            var em_all = vec3<f32>(0.0);
            var em_n = 0.0;
            for (var f = 0u; f < 6u; f++) {
                if (((mask >> f) & 1u) != 0u) {
                    em_all += rd_rgb9e5_decode(store[rec + f]) * scale;
                    em_n += 1.0;
                }
            }
            if (em_n > 0.0) {
                emissive_gi = em_all / em_n;
            }
        }
        if (w_sky > 0.15) {
            sky_from_store /= w_sky;
            have_store_sky = true;
        } else if (sky_on && vis_fresh) {
            // Inherit normalized baked sky visibility from the support voxel's exposed faces
            // (e.g., `+Z` pit floor) so vertical chip faces inside a dark pit stay dark too.
            var vis_all = 0.0;
            var vis_n = 0.0;
            for (var f = 0u; f < 6u; f++) {
                if (f != 4u && ((mask >> f) & 1u) != 0u) {
                    let b = f32((store[rec + VIS_WORD + f / 4u] >> (8u * (f % 4u))) & 255u) / 255.0;
                    let v_norm = min(b * b * select(2.0, 1.0, f == 5u), 1.0);
                    vis_all += v_norm;
                    vis_n += 1.0;
                }
            }
            if (vis_n > 0.0) {
                sky_from_store = e_open * (vis_all / vis_n);
                have_store_sky = true;
            }
        }
    }

    var sky_term = vec3<f32>(0.0);
    if (sky_on) {
        if (have_store_sky) {
            sky_term = sky_from_store;
        } else {
            let vis = rd_column_sky_vis(p);
            sky_term = e_open * vis;
        }
    }
    return emissive_gi + sky_term;
}

fn rd_lamp_irradiance(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    if ((rubble.draw_info.x & RD_LAMP_ON) == 0u || rubble.lamp_pos.w <= 0.0) {
        return vec3<f32>(0.0);
    }
    let to_l = rubble.lamp_pos.xyz - p;
    let d2 = max(dot(to_l, to_l), 1e-4);
    let l = to_l * inverseSqrt(d2);
    let ndl = max(dot(n, l), 0.0);
    if (ndl <= 0.0) {
        return vec3<f32>(0.0);
    }
    let cos_outer = rubble.lamp_col.w;
    let cone = select(
        smoothstep(cos_outer, rubble.lamp_dir.w, dot(-l, rubble.lamp_dir.xyz)),
        1.0,
        cos_outer <= -1.0,
    );
    return (RUBBLE_PI * rubble.lamp_pos.w * cone * ndl / d2) * rubble.lamp_col.xyz;
}

fn rd_exposure_now() -> f32 {
    if ((rubble.draw_info.x & RD_AUTO_EXPOSURE) != 0u) {
        return exposure_state.current;
    }
    return rubble.cam_misc2.y;
}

fn rd_aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn rd_display(x: vec3<f32>) -> vec3<f32> {
    var m = clamp(x, vec3<f32>(0.0), vec3<f32>(1.0));
    if ((rubble.draw_info.x & RD_IDENTITY_TONE) == 0u) {
        m = rd_aces(max(x, vec3<f32>(0.0)));
    }
    return pow(m, vec3<f32>(1.0 / 2.2));
}

fn rd_shade_face(
    chip_pos: vec3<f32>,
    half: f32,
    face_p: vec3<f32>,
    n: vec3<f32>,
    mat_id: u32,
) -> vec3<f32> {
    let sample_p = face_p + n * 0.15;
    let albedo = materials[mat_id * 4u].xyz;
    let emission = materials[mat_id * 4u + 1u].xyz * emission_scale[mat_id];

    var irr = rd_sky_and_store_irradiance(chip_pos, half, sample_p, n)
        + rd_lamp_irradiance(sample_p, n);
    if (rubble.key_dir.w > 0.5) {
        let ndl = max(dot(n, rubble.key_dir.xyz), 0.0);
        if (ndl > 0.0) {
            let sv = rd_sun_visibility(sample_p, rubble.key_dir.xyz);
            irr += rubble.key_e.xyz * (ndl * sv);
        }
    }

    let rad = (albedo * irr / RUBBLE_PI + emission) * rd_exposure_now();
    return rd_display(rad);
}

@vertex
fn vs_rubble(
    @builtin(vertex_index) vi: u32,
    @builtin(instance_index) ii: u32,
) -> VOut {
    if (ii >= rubble.draw_info.z) {
        return rd_collapsed();
    }
    let chip = chips[ii];
    if ((chip.flags & CHIP_ALIVE) == 0u) {
        return rd_collapsed();
    }

    let cam_o = rubble.cam_origin.xyz;
    let cam_r = rubble.cam_right.xyz;
    let cam_u = rubble.cam_up.xyz;
    let cam_f = rubble.cam_fwd.xyz;
    let tan_l = rubble.cam_right.w;
    let tan_r = rubble.cam_up.w;
    let tan_u = rubble.cam_fwd.w;
    let tan_d = rubble.cam_misc.x;
    let near_z = rubble.cam_misc2.z;
    let max_dist = rubble.cam_misc2.w;

    // Coarse bounding-sphere frustum cull: reject any chip touching or crossing `near_z`
    // uniformly across all 36 vertices so partial faces never collapse to rogue triangles.
    let rel_c = chip.pos - cam_o;
    let z_c = dot(rel_c, cam_f);
    let rad = chip.half * 1.7320508;
    if (z_c - rad <= near_z || z_c - rad > max_dist) {
        return rd_collapsed();
    }
    let x_c = dot(rel_c, cam_r);
    let y_c = dot(rel_c, cam_u);
    let z_pad = max(z_c, near_z);
    if (x_c + rad < -tan_l * z_pad || x_c - rad > tan_r * z_pad
        || y_c + rad < -tan_d * z_pad || y_c - rad > tan_u * z_pad) {
        return rd_collapsed();
    }

    // Coarse world-depth occlusion cull: skip lighting and rasterization for chips buried
    // behind solid walls or terrain (checking center + horizontal +/-1 internal texel to
    // stay conservative across foreground silhouette edges).
    let inv_lr = 2.0 / max(tan_l + tan_r, 1e-5);
    let inv_ud = 2.0 / max(tan_u + tan_d, 1e-5);
    let u_c = 0.5 * (((x_c + tan_l * z_c) * inv_lr) / z_c);
    let v_c = 1.0 - 0.5 * (((y_c + tan_d * z_c) * inv_ud) / z_c);
    let int_sz = vec2<f32>(rubble.cam_misc.w, rubble.cam_misc2.x);
    let int_max = vec2<i32>(int_sz) - vec2<i32>(1);
    let pc = clamp(vec2<i32>(vec2<f32>(u_c, v_c) * int_sz), vec2<i32>(0), int_max);
    let t0 = textureLoad(hit_pos, pc, 0).w;
    let t1 = textureLoad(hit_pos, clamp(pc + vec2<i32>(1, 0), vec2<i32>(0), int_max), 0).w;
    let t2 = textureLoad(hit_pos, clamp(pc - vec2<i32>(1, 0), vec2<i32>(0), int_max), 0).w;
    let t_occ = max(t0, max(t1, t2));
    if (t_occ > 0.0 && length(rel_c) - rad > t_occ + 1.5) {
        return rd_collapsed();
    }

    let face = vi / 4u;
    let corner_idx = vi % 4u;
    let corner = rd_quad_corner(corner_idx);
    let basis = rd_face_basis(face);
    let n_w = rd_quat_rotate(chip.rot_q, basis[0]);
    let u_w = rd_quat_rotate(chip.rot_q, basis[1]);
    let v_w = rd_quat_rotate(chip.rot_q, basis[2]);

    // Cull back-facing cube faces in world space (independent of projection handedness).
    let face_center = chip.pos + n_w * chip.half;
    if (dot(n_w, face_center - cam_o) >= 0.0) {
        return rd_collapsed();
    }

    let wp = face_center + (u_w * corner.x + v_w * corner.y) * chip.half;
    let rel = wp - cam_o;
    let zv = dot(rel, cam_f);
    if (zv <= near_z * 0.5) {
        return rd_collapsed();
    }
    let xv = dot(rel, cam_r);
    let yv = dot(rel, cam_u);
    let x_clip = (xv + tan_l * zv) * inv_lr - zv;
    let y_clip = (yv + tan_d * zv) * inv_ud - zv;
    // Logarithmic reverse-Z in `Depth16Unorm` gives uniform ~0.01% relative precision across
    // `[near_z, max_dist]` matching `fs_depth_seed`.
    let z_clip = rd_log_depth(zv) * zv;
    // Both triangles `(0, 1, 2)` and `(0, 2, 3)` share provoking vertex `0`, so only vertex `0`
    // evaluates lighting for `@interpolate(flat) lit_color` (6x fewer shading calls per chip).
    var lit = vec3<f32>(0.0);
    if (corner_idx == 0u) {
        lit = rd_shade_face(
            chip.pos,
            chip.half,
            face_center,
            normalize(n_w),
            chip.mat_and_age & 0xFFFFu,
        );
    }
    return VOut(
        vec4<f32>(x_clip, y_clip, z_clip, zv),
        lit,
    );
}

@vertex
fn vs_depth_seed(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[vi], 0.0, 1.0);
}

@fragment
fn fs_depth_seed(@builtin(position) clip: vec4<f32>) -> @builtin(frag_depth) f32 {
    // 2x2 conservative depth seed from internal-resolution `hit_pos[cur].w` so foreground
    // walls and pillars clip cleanly at RenderScale::Two without 2-pixel halos.
    let out_sz = vec2<f32>(rubble.cam_misc.y, rubble.cam_misc.z);
    let int_sz = vec2<f32>(rubble.cam_misc.w, rubble.cam_misc2.x);
    let int_max = vec2<i32>(int_sz) - vec2<i32>(1);
    let uv_int = clip.xy * (int_sz / max(out_sz, vec2<f32>(1.0)));
    let nearest_px = clamp(vec2<i32>(floor(uv_int)), vec2<i32>(0), int_max);
    let t_nearest = textureLoad(hit_pos, nearest_px, 0).w;

    let f_uv = uv_int - vec2<f32>(0.5);
    let i0 = vec2<i32>(floor(f_uv));
    let frac = clamp(f_uv - vec2<f32>(i0), vec2<f32>(0.0), vec2<f32>(1.0));
    let p00 = clamp(i0, vec2<i32>(0), int_max);
    let p10 = clamp(i0 + vec2<i32>(1, 0), vec2<i32>(0), int_max);
    let p01 = clamp(i0 + vec2<i32>(0, 1), vec2<i32>(0), int_max);
    let p11 = clamp(i0 + vec2<i32>(1, 1), vec2<i32>(0), int_max);
    let t00 = textureLoad(hit_pos, p00, 0).w;
    let t10 = textureLoad(hit_pos, p10, 0).w;
    let t01 = textureLoad(hit_pos, p01, 0).w;
    let t11 = textureLoad(hit_pos, p11, 0).w;
    let t_min = min(min(t00, t10), min(t01, t11));
    let t_max = max(max(t00, t10), max(t01, t11));

    var t_scene = mix(mix(t00, t10, frac.x), mix(t01, t11, frac.x), frac.y);
    if (t_max - t_min > 1.5) {
        t_scene = min(t_nearest, t_min);
    }
    if (t_scene <= 0.0 || t_scene >= rubble.cam_misc2.w) {
        return 0.0;
    }
    let u = clip.xy / max(out_sz, vec2<f32>(1.0));
    let sx = mix(-rubble.cam_right.w, rubble.cam_up.w, u.x);
    let sy = mix(rubble.cam_fwd.w, -rubble.cam_misc.x, u.y);
    let zv_scene = (t_scene + 0.02) * inverseSqrt(1.0 + sx * sx + sy * sy);
    return rd_log_depth(zv_scene);
}

@fragment
fn fs_rubble(in: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.lit_color, 1.0);
}
