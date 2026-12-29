// Post-FSR 2 stateless instanced 3D voxel flames and rising ember/spark cubes (`ADR-0133`,
// `Plan 0181` Phase 5). Compiled after the prelude (`frame/compose.rs`).
//
// Draws crisp 3-tier animated `5 cm` voxel flames + base glowing char embers and seeded rising
// `2–3.5 cm` ember/spark cubes for active `SHAPE_PLUME | THERMAL_BLACKBODY` emitters directly
// onto `Targets::output` (`Rgba8Unorm`) bound with the shared lazy `Depth16Unorm` z-buffer
// (reverse-Z, `Greater`), after `"fsr2 tone"` and before `"exposure"`. Never touches
// `meter_tiles` (`0` auto-exposure pumping) and allocates `+0 B` vertex/particle buffers.
//
// Bindings, group 0 (VERTEX_FRAGMENT):
//   0  uniform        thermal         `ThermalDrawUniform` (`frame/thermal.rs`)
//   1  uniform        exposure_state  `ExposureState` (`exposure.rs`)
//   2  storage, read  chunk_table     near mirror chunk table (`GpuWorld::table`)
//   3  storage, read  chunk_records   near mirror chunk records (`GpuWorld::records`)
//   4..7 storage, r   brick_pool0..3  near mirror brick pool shards (`GpuWorld::pool_shard`)
//   8  texture_2d     hit_pos         internal-resolution hit positions (`Rgba32Float`, `t` in `.w`)

const TD_TAU: f32 = 6.28318530718;
// Flag bits in `thermal.draw_info.x` are defined by the prelude (`TD_*`, `frame/thermal.rs`).

const TD_FLAME_NX: u32 = 7u;
const TD_FLAME_NY: u32 = 7u;
const TD_FLAME_NZ: u32 = 14u;
const TD_FLAME_CELLS: u32 = 686u;
const TD_SPARKS_PER_EMITTER: u32 = 64u;
const TD_INSTANCES_PER_EMITTER: u32 = 750u;

struct ExposureState {
    current: f32,
    previous: f32,
    adapted_log2: f32,
    metered_log2: f32,
    frame: u32,
    flags: u32,
    sky: f32,
};

struct ThermalEmitterGpu {
    // [base_x_m, base_y_m, base_z_m, radius_m]
    base_r: vec4<f32>,
    // [height_m, peak_temp_k, smoke_ratio, buoyancy_m_s]
    params: vec4<f32>,
    // [wind_x_m_s, wind_y_m_s, noise_amp, seed_bits]
    wind_seed: vec4<f32>,
};

struct ThermalDrawUniform {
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
    // [time_s, 0.0, 0.0, 0.0]
    time_info: vec4<f32>,
    // [window_min_x, y, z, window_min_mod]
    window_min: vec4<i32>,
    // [window_size_x, y, z, units_per_shard]
    window_size: vec4<i32>,
    // [flags, emitter_count, shard_magic, frame]
    draw_info: vec4<u32>,
    emitters: array<ThermalEmitterGpu, 32>,
};

@group(0) @binding(0) var<uniform> thermal: ThermalDrawUniform;
@group(0) @binding(1) var<uniform> exposure_state: ExposureState;
@group(0) @binding(2) var<storage, read> chunk_table: array<u32>;
@group(0) @binding(3) var<storage, read> chunk_records: array<u32>;
@group(0) @binding(4) var<storage, read> brick_pool0: array<u32>;
@group(0) @binding(5) var<storage, read> brick_pool1: array<u32>;
@group(0) @binding(6) var<storage, read> brick_pool2: array<u32>;
@group(0) @binding(7) var<storage, read> brick_pool3: array<u32>;
@group(0) @binding(8) var hit_pos: texture_2d<f32>;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) lit_color: vec3<f32>,
};

fn td_collapsed() -> VOut {
    return VOut(vec4<f32>(2.0, 2.0, 2.0, 1.0), vec3<f32>(0.0));
}

fn td_hash(x_in: u32) -> u32 {
    var x = x_in;
    x = (x ^ (x >> 16u)) * 0x7FEB352Du;
    x = (x ^ (x >> 15u)) * 0x846CA68Bu;
    return x ^ (x >> 16u);
}

fn td_rand(seed: u32) -> f32 {
    return f32(td_hash(seed) >> 8u) * (1.0 / 16777216.0);
}

fn td_hash3(p: vec3<i32>) -> f32 {
    let ux = u32(p.x) * 73856093u;
    let uy = u32(p.y) * 19349663u;
    let uz = u32(p.z) * 83492791u;
    return f32(td_hash(ux ^ uy ^ uz) >> 8u) * (1.0 / 16777216.0);
}

fn td_noise3(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * (3.0 - 2.0 * f);
    let nx00 = mix(td_hash3(i), td_hash3(i + vec3<i32>(1, 0, 0)), u.x);
    let nx10 = mix(td_hash3(i + vec3<i32>(0, 1, 0)), td_hash3(i + vec3<i32>(1, 1, 0)), u.x);
    let nx01 = mix(td_hash3(i + vec3<i32>(0, 0, 1)), td_hash3(i + vec3<i32>(1, 0, 1)), u.x);
    let nx11 = mix(td_hash3(i + vec3<i32>(0, 1, 1)), td_hash3(i + vec3<i32>(1, 1, 1)), u.x);
    return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

fn td_log_depth(zv: f32) -> f32 {
    let near_z = thermal.cam_misc2.z;
    let max_dist = thermal.cam_misc2.w;
    let z_clamped = clamp(zv, near_z, max_dist);
    return 1.0 - log2(z_clamped / near_z) / log2(max_dist / near_z);
}

fn td_floor_div(a: vec3<i32>, b: i32) -> vec3<i32> {
    return a >> vec3<u32>(countTrailingZeros(u32(b)));
}

fn td_wrap_rel3(rel: vec3<i32>, min_mod: vec3<i32>, size: vec3<i32>) -> vec3<i32> {
    let s = rel + min_mod;
    return select(s, s - size, s >= size);
}

fn td_window_min_mod() -> vec3<i32> {
    let m = u32(thermal.window_min.w);
    return vec3<i32>(i32(m & 1023u), i32((m >> 10u) & 1023u), i32((m >> 20u) & 1023u));
}

fn td_shard_word(unit: u32, word: u32) -> u32 {
    let ups = u32(thermal.window_size.w);
    let magic = thermal.draw_info.z;
    let shard = ((unit >> 12u) * (magic & 0xFFFFu)) >> (magic >> 16u);
    let idx = (unit - shard * ups) * UNIT_WORDS + word;
    switch shard {
        case 0u: { return brick_pool0[idx]; }
        case 1u: { return brick_pool1[idx]; }
        case 2u: { return brick_pool2[idx]; }
        default: { return brick_pool3[idx]; }
    }
}

fn td_solid_at(v: vec3<i32>) -> bool {
    let chunk = td_floor_div(v, 64);
    let rel = chunk - thermal.window_min.xyz;
    let w = thermal.window_size.xyz;
    if (any(rel < vec3<i32>(0)) || any(rel >= w)) {
        return false;
    }
    let wr = td_wrap_rel3(rel, td_window_min_mod(), w);
    let t = chunk_table[u32(wr.x + w.x * (wr.y + w.y * wr.z))];
    if (t == ABSENT || (t & (EMPTY_BIT | LOD_BIT)) != 0u) {
        return false;
    }
    let local = v - chunk * 64;
    let b = td_floor_div(local, 8);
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
    return ((td_shard_word(unit, i >> 5u) >> (i & 31u)) & 1u) != 0u;
}

fn td_solid_at_m(p_m: vec3<f32>, inv_vox_m: f32) -> bool {
    return td_solid_at(vec3<i32>(floor(p_m * inv_vox_m)));
}

// Blocks any flame cube or rising ember that lies inside solid geometry or across a solid
// ceiling/wall barrier from the emitter hearth (`ADR-0133`, `Plan 0181` Phase 5).
fn td_blocked_from_hearth(base_m: vec3<f32>, p_m: vec3<f32>, vox_m: f32, inv_vox_m: f32) -> bool {
    if (td_solid_at_m(p_m, inv_vox_m)) {
        return true;
    }
    let p0 = vec3<f32>(base_m.x, base_m.y, min(base_m.z + max(0.15, 1.5 * vox_m), p_m.z));
    let seg = p_m - p0;
    let seg_len = length(seg);
    if (seg_len <= vox_m * 0.5) {
        return false;
    }
    let steps = clamp(u32(ceil(seg_len / max(vox_m * 1.4, 0.14))), 1u, 36u);
    let inv_steps = 1.0 / f32(steps);
    for (var s = 1u; s <= steps; s++) {
        if (td_solid_at_m(p0 + seg * (f32(s) * inv_steps), inv_vox_m)) {
            return true;
        }
    }
    return false;
}

fn td_face_basis(face: u32) -> mat3x3<f32> {
    switch face {
        case 0u: { return mat3x3<f32>(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 1u: { return mat3x3<f32>(vec3<f32>(-1.0, 0.0, 0.0), vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 2u: { return mat3x3<f32>(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(-1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 3u: { return mat3x3<f32>(vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 4u: { return mat3x3<f32>(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0)); }
        default: { return mat3x3<f32>(vec3<f32>(0.0, 0.0, -1.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, -1.0, 0.0)); }
    }
}

fn td_tri_corner(tri_v: u32) -> vec2<f32> {
    switch tri_v {
        case 0u: { return vec2<f32>(-1.0, -1.0); }
        case 1u: { return vec2<f32>(1.0, -1.0); }
        case 2u: { return vec2<f32>(1.0, 1.0); }
        case 3u: { return vec2<f32>(-1.0, -1.0); }
        case 4u: { return vec2<f32>(1.0, 1.0); }
        default: { return vec2<f32>(-1.0, 1.0); }
    }
}

fn td_face_shade(face: u32) -> f32 {
    // Subtle per-axis contrast (+-10%) so touching 5 cm glowing voxel cubes read crisply in 3D
    // without introducing dark horizontal mortar bands.
    switch face {
        case 4u: { return 1.09; } // +Z top
        case 0u: { return 1.03; } // +X
        case 2u: { return 0.98; } // +Y
        case 1u: { return 0.92; } // -X
        case 3u: { return 0.89; } // -Y
        default: { return 0.85; } // -Z bottom
    }
}

fn td_exposure_now() -> f32 {
    if ((thermal.draw_info.x & TD_AUTO_EXPOSURE) != 0u) {
        return exposure_state.current;
    }
    return thermal.cam_misc2.y;
}

fn td_aces(x: vec3<f32>) -> vec3<f32> {
    return clamp(
        (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
}

fn td_display(rad: vec3<f32>) -> vec3<f32> {
    let ex = td_exposure_now();
    let is_identity = (thermal.draw_info.x & TD_IDENTITY_TONE) != 0u;
    if (is_identity) {
        return pow(clamp(rad * ex, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
    }
    // Tight exposure compression preserves saturated crimson outer tongues, golden mid-body, and
    // incandescent white-yellow cores across both night (20:30) and sunlit morning (08:00).
    let ex_eff = clamp(ex / (1.0 + 1.45 * ex) + 0.06, 0.08, 0.24);
    return pow(td_aces(max(rad * ex_eff, vec3<f32>(0.0))), vec3<f32>(1.0 / 2.2));
}

// Rational 3-wavelength Planck chromaticity in linear sRGB (`R = 1.0`) for `temp_k` in `[900, 4500]`.
fn td_blackbody_chroma(temp_k: f32) -> vec3<f32> {
    let t = clamp(temp_k, 900.0, 4500.0);
    let spec = vec3<f32>(8.6185, 19.8696, 54.1926)
        / max(exp(vec3<f32>(22135.0, 26160.0, 31973.0) / t) - vec3<f32>(1.0), vec3<f32>(1e-4));
    return clamp(spec / max(spec.x, 1e-8), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Evaluates a 3-tier `5 cm` flame voxel or glowing base ember cube.
// Returns `vec4(radiance_rgb, half_size_m)`; `w <= 0.0` collapses the instance.
fn td_eval_flame_cell(
    em: ThermalEmitterGpu,
    local_i: u32,
    time_s: f32,
    seed: u32,
    vox_m: f32,
    inv_vox_m: f32,
    out_center: ptr<function, vec3<f32>>,
) -> vec4<f32> {
    let ix = i32(local_i % TD_FLAME_NX) - i32(TD_FLAME_NX / 2u);
    let iy = i32((local_i / TD_FLAME_NX) % TD_FLAME_NY) - i32(TD_FLAME_NY / 2u);
    let iz = i32(local_i / (TD_FLAME_NX * TD_FLAME_NY));

    let radius_m = em.base_r.w;
    let height_m = em.params.x;
    let peak_temp_k = em.params.y;
    let buoyancy = max(em.params.w, 0.8);
    let noise_amp = max(em.wind_seed.z, 0.25);
    let wind_xy = em.wind_seed.xy;

    // Exact 1:1:1 cubic `5 cm` voxel lattice for braziers/torches (`radius_m <= 0.45 m`), scaling
    // gently only for large editor-placed bonfires so flush touching cubes never show Z-gaps.
    let cell_m = clamp(select(0.05, radius_m * 0.125, radius_m > 0.45), 0.045, 0.12);
    let max_nz = min(f32(TD_FLAME_NZ), max(height_m * 0.32 / cell_m, 7.0));
    let base_m = em.base_r.xyz;

    let h_f = (f32(iz) + 0.5) / max_nz;
    if (h_f > 1.05) {
        return vec4<f32>(0.0);
    }
    let offset_xy = vec2<f32>(f32(ix), f32(iy)) * cell_m;
    let z_off_m = (f32(iz) + 0.5) * cell_m;
    let p_m = base_m + vec3<f32>(offset_xy.x, offset_xy.y, z_off_m);
    *out_center = p_m;

    let bowl_r = clamp(radius_m * 0.56, 0.11, 0.52);

    // Seeded 3D space offset keeps every brazier's flames uniquely shaped and out of phase.
    let seed_off = vec3<f32>(
        td_rand(seed + 3u) * 37.0,
        td_rand(seed + 7u) * 37.0,
        td_rand(seed + 11u) * 37.0,
    );
    let cell_hash = td_rand(
        seed ^ (u32(ix + 16) * 73856093u) ^ (u32(iy + 16) * 19349663u) ^ (u32(iz) * 83492791u),
    );
    let temp_scale = clamp(peak_temp_k / 2950.0, 0.45, 1.45);

    // Base glowing ember / charcoal bed right at `iz == 0` nestled cleanly inside the hearth bowl.
    if (iz == 0) {
        let r_base = length(offset_xy) / max(bowl_r, 0.08);
        if (r_base > 0.92) {
            return vec4<f32>(0.0);
        }
        let pulse = 0.55 + 0.45 * sin(time_s * (1.2 + 0.9 * cell_hash) + cell_hash * TD_TAU);
        let ember_k = mix(1280.0, 2050.0, pulse * (1.0 - 0.30 * r_base)) * temp_scale;
        if (td_blocked_from_hearth(base_m, p_m, vox_m, inv_vox_m)) {
            return vec4<f32>(0.0);
        }
        let rad = td_blackbody_chroma(ember_k) * mix(2.4, 7.2, pulse);
        return vec4<f32>(rad, cell_m * 0.505);
    }

    // Calm continuous upward-advecting multi-octave field (~2.8x slower than Phase 5 to eliminate
    // cellular shimmering) with asymmetric curl sway so flames lick smoothly in multi-tongued shapes.
    let adv_speed = buoyancy * 0.55;
    let sway_t = time_s * 1.35 + td_rand(seed + 19u) * TD_TAU;
    let swirl_n = vec2<f32>(
        td_noise3(vec3<f32>(p_m.z * 3.2 - time_s * 1.2, seed_off.x, seed_off.y)) - 0.5,
        td_noise3(vec3<f32>(seed_off.y, p_m.z * 3.2 - time_s * 1.1, seed_off.z)) - 0.5,
    );
    let lean_xy = wind_xy * (z_off_m * 0.30)
        + swirl_n * (bowl_r * (0.20 + 0.95 * h_f) * noise_amp)
        + vec2<f32>(cos(sway_t + h_f * 3.5), sin(sway_t * 1.23 + h_f * 3.1)) * (bowl_r * 0.16 * h_f);
    let rel_xy = offset_xy - lean_xy;
    let r_norm = length(rel_xy) / max(bowl_r, 0.08);
    if (r_norm > 1.45) {
        return vec4<f32>(0.0);
    }

    let q0 = (p_m - vec3<f32>(wind_xy * 0.45, adv_speed) * time_s) / max(cell_m * 3.6, 0.17) + seed_off;
    let q1 = (p_m - vec3<f32>(wind_xy * 0.70, adv_speed * 1.30) * time_s) / max(cell_m * 1.85, 0.09)
        + seed_off * 1.7 + vec3<f32>(11.3, -7.9, 5.1);
    let n_lo = td_noise3(q0);
    let n_hi = td_noise3(q1);
    let turb = smoothstep(0.20, 0.80, 0.52 * n_lo + 0.48 * n_hi);

    // Angular lobe modulation creates 2-3 asymmetric licking flame tongues of varying heights.
    let ang = atan2(rel_xy.y, rel_xy.x);
    let lobe = 0.5 + 0.5 * sin(ang * 2.0 + time_s * 1.55 + td_rand(seed + 23u) * TD_TAU + h_f * 2.6);
    let tongue_h = mix(0.42, 1.05, 0.62 * turb + 0.38 * lobe);
    let crown_r = mix(1.02, 0.24, pow(clamp(h_f / max(tongue_h, 0.25), 0.0, 1.0), 0.75))
        * mix(0.48, 1.42, turb);
    let radial = 1.0 - r_norm / max(crown_r, 0.10);
    let h_term = 1.0 - smoothstep(0.10, tongue_h, h_f);
    var heat = radial * 0.56 + h_term * 0.52 + (turb - 0.48) * 0.52 * noise_amp;

    // Detached licking flame tip voxels hovering briefly above the main tongues.
    let wisp_zone = h_f > 0.48 && h_f < 1.02 && r_norm < 0.72;
    if (wisp_zone && n_hi > 0.74 && n_lo > 0.50) {
        heat = max(heat, 0.30 + (n_hi - 0.74) * 1.5);
    }

    if (heat < 0.28) {
        return vec4<f32>(0.0);
    }
    if (td_blocked_from_hearth(base_m, p_m, vox_m, inv_vox_m)) {
        return vec4<f32>(0.0);
    }

    // Archreon 3-tier flame quantization:
    //   Tier 3 (inner incandescent core):  blazing white-yellow (~3400 K)
    //   Tier 2 (mid flame body):           vivid golden-orange (~2180 K)
    //   Tier 1 (outer tongues & tips):     deep fiery crimson-red (~1380 K)
    var tier_k = 1380.0;
    var power = 3.6;
    if ((heat >= 0.72 && h_f < 0.52) || (r_norm < 0.42 && h_f < 0.34 && heat > 0.54)) {
        tier_k = 3420.0 + (cell_hash - 0.5) * 240.0;
        power = 42.0;
    } else if (heat >= 0.48 && h_f < 0.76) {
        tier_k = 2180.0 + (cell_hash - 0.5) * 220.0;
        power = 12.0;
    } else {
        tier_k = 1380.0 + (cell_hash - 0.5) * 180.0;
        power = 3.6;
    }
    let rad = td_blackbody_chroma(tier_k * temp_scale) * power;
    return vec4<f32>(rad, cell_m * 0.505);
}

// Evaluates one deterministic rising `2–3.5 cm` ember / spark / ash cube.
// Returns `vec4(radiance_rgb, half_size_m)`; `w <= 0.0` collapses the instance.
fn td_eval_spark(
    em: ThermalEmitterGpu,
    spark_id: u32,
    time_s: f32,
    emitter_seed: u32,
    vox_m: f32,
    inv_vox_m: f32,
    out_center: ptr<function, vec3<f32>>,
    out_spin: ptr<function, f32>,
) -> vec4<f32> {
    let s_seed = td_hash(emitter_seed ^ (spark_id * 0x9E3779B9u + 0x517CC1B7u));
    let life = mix(2.40, 5.40, td_rand(s_seed + 1u));
    let phase = td_rand(s_seed + 2u);
    let cyc = time_s / life + phase;
    let gen = u32(max(floor(cyc), 0.0));
    let u = fract(cyc);
    if (u < 0.03 || u > 0.96) {
        return vec4<f32>(0.0);
    }

    let g_seed = s_seed ^ td_hash(gen * 0x27D4EB2Du + 19u);
    let r0 = sqrt(td_rand(g_seed + 3u)) * clamp(em.base_r.w * 0.60, 0.08, 0.45);
    let ang0 = td_rand(g_seed + 4u) * TD_TAU;
    let z0 = 0.10 + td_rand(g_seed + 5u) * 0.35;
    let speed_mul = mix(0.60, 1.38, td_rand(g_seed + 6u));
    let fan_mul = mix(0.35, 1.95, td_rand(g_seed + 7u));
    let swirl_freq = mix(2.4, 5.6, td_rand(g_seed + 8u));
    let swirl_phase = td_rand(g_seed + 9u) * TD_TAU;
    let size_r = td_rand(g_seed + 10u);

    let buoyancy = max(em.params.w, 0.9);
    let max_rise = clamp(em.params.x * 1.05, 1.6, 4.8);
    let rise_m = min(z0 + u * buoyancy * life * 0.48 * speed_mul, max_rise);
    let radial_dir = vec2<f32>(cos(ang0), sin(ang0));
    let wind_drift = em.wind_seed.xy * (u * life * mix(0.45, 0.90, td_rand(g_seed + 11u)));
    let fan_xy = radial_dir * (r0 + pow(u, 1.15) * clamp(em.base_r.w * 1.45, 0.25, 1.1) * fan_mul);
    let swirl_a = u * swirl_freq + swirl_phase;
    let swirl_xy = vec2<f32>(cos(swirl_a), sin(swirl_a * 1.23)) * (0.04 + 0.24 * u);

    let base_m = em.base_r.xyz;
    let p_m = base_m + vec3<f32>(fan_xy.x + wind_drift.x + swirl_xy.x, fan_xy.y + wind_drift.y + swirl_xy.y, rise_m);
    *out_center = p_m;
    *out_spin = swirl_a * 1.5;

    if (td_blocked_from_hearth(base_m, p_m, vox_m, inv_vox_m)) {
        return vec4<f32>(0.0);
    }

    // Physical cooling along lifetime `u`: hot yellow-white sparks -> orange embers -> dim red
    // cinders -> vanishing charcoal specks.
    let temp_scale = clamp(em.params.y / 2950.0, 0.5, 1.4);
    let twinkle = 0.78 + 0.22 * sin(time_s * 5.5 + swirl_phase * 3.0);
    let birth = smoothstep(0.03, 0.10, u);
    let death = 1.0 - smoothstep(0.76, 0.96, u);
    let cool_k = mix(2750.0, 980.0, pow(u, 0.78)) * temp_scale;
    let power = mix(24.0, 0.45, pow(u, 0.65)) * twinkle * birth * death;
    var rad = td_blackbody_chroma(cool_k) * power;
    if (u > 0.80) {
        // Cool dying cinder into dark charcoal ash before disappearing.
        let ash = smoothstep(0.80, 0.95, u);
        rad = mix(rad, vec3<f32>(0.06, 0.03, 0.02), ash);
    }
    let half_m = mix(0.0065, 0.0115, size_r) * (0.55 + 0.45 * death);
    return vec4<f32>(rad, half_m);
}

@vertex
fn vs_thermal(
    @builtin(vertex_index) vi: u32,
    @builtin(instance_index) ii: u32,
) -> VOut {
    let em_idx = ii / TD_INSTANCES_PER_EMITTER;
    if (em_idx >= thermal.draw_info.y) {
        return td_collapsed();
    }
    let em = thermal.emitters[em_idx];
    let vox_m = thermal.cam_origin.w;
    let inv_vox_m = 1.0 / max(vox_m, 1e-4);
    let cam_o = thermal.cam_origin.xyz;
    let cam_r = thermal.cam_right.xyz;
    let cam_u = thermal.cam_up.xyz;
    let cam_f = thermal.cam_fwd.xyz;
    let tan_l = thermal.cam_right.w;
    let tan_r = thermal.cam_up.w;
    let tan_u = thermal.cam_fwd.w;
    let tan_d = thermal.cam_misc.x;
    let near_z = thermal.cam_misc2.z;
    let max_dist = thermal.cam_misc2.w;

    // Emitter-level distance cull before noise evaluation.
    let em_mid_vox = (em.base_r.xyz + vec3<f32>(0.0, 0.0, em.params.x * 0.45)) * inv_vox_m;
    let rel_em = em_mid_vox - cam_o;
    let z_em = dot(rel_em, cam_f);
    let em_bound = max(em.params.x, em.base_r.w * 2.5) * inv_vox_m + 10.0;
    if (z_em + em_bound <= near_z || z_em - em_bound > max_dist) {
        return td_collapsed();
    }

    let local_i = ii % TD_INSTANCES_PER_EMITTER;
    let time_s = thermal.time_info.x;
    let seed = bitcast<u32>(em.wind_seed.w);
    let face = vi / 6u;
    let tri_v = vi % 6u;
    let corner = td_tri_corner(tri_v);
    let basis = td_face_basis(face);

    var center_m = vec3<f32>(0.0);
    var spin = 0.0;
    var eval = vec4<f32>(0.0);
    let is_spark = local_i >= TD_FLAME_CELLS;
    if (!is_spark) {
        // Early exact per-cube back-face and coarse radial/height cull before 3D noise and
        // `td_blocked_from_hearth` brick-map walks (skips >75% of flame vertices immediately).
        let ix = i32(local_i % TD_FLAME_NX) - i32(TD_FLAME_NX / 2u);
        let iy = i32((local_i / TD_FLAME_NX) % TD_FLAME_NY) - i32(TD_FLAME_NY / 2u);
        let iz = i32(local_i / (TD_FLAME_NX * TD_FLAME_NY));
        let radius_m = em.base_r.w;
        let cell_m = clamp(select(0.05, radius_m * 0.125, radius_m > 0.45), 0.045, 0.12);
        let max_nz = min(f32(TD_FLAME_NZ), max(em.params.x * 0.32 / cell_m, 7.0));
        if ((f32(iz) + 0.5) / max_nz > 1.05) {
            return td_collapsed();
        }
        let off_xy = vec2<f32>(f32(ix), f32(iy)) * cell_m;
        let z_off_m = (f32(iz) + 0.5) * cell_m;
        let bowl_r = clamp(radius_m * 0.56, 0.11, 0.52);
        if (length(off_xy) > bowl_r * 1.95 + length(em.wind_seed.xy) * (z_off_m * 0.35)) {
            return td_collapsed();
        }
        let est_c_vox = (em.base_r.xyz + vec3<f32>(off_xy.x, off_xy.y, z_off_m)) * inv_vox_m;
        if (dot(basis[0], est_c_vox + basis[0] * (cell_m * 0.505 * inv_vox_m) - cam_o) >= 0.0) {
            return td_collapsed();
        }
        eval = td_eval_flame_cell(em, local_i, time_s, seed, vox_m, inv_vox_m, &center_m);
    } else {
        eval = td_eval_spark(
            em,
            local_i - TD_FLAME_CELLS,
            time_s,
            seed,
            vox_m,
            inv_vox_m,
            &center_m,
            &spin,
        );
    }
    if (eval.w <= 0.0) {
        return td_collapsed();
    }

    let center_vox = center_m * inv_vox_m;
    let rel_c = center_vox - cam_o;
    let z_c = dot(rel_c, cam_f);
    var half_vox = eval.w * inv_vox_m;
    if (is_spark) {
        // Keep distant sparks as delicate ~1.2 px starry pinpoints without sub-pixel vanish.
        half_vox = max(half_vox, z_c * 0.00085);
    }
    let rad_vox = half_vox * 1.7320508;
    if (z_c - rad_vox <= near_z || z_c - rad_vox > max_dist) {
        return td_collapsed();
    }
    let x_c = dot(rel_c, cam_r);
    let y_c = dot(rel_c, cam_u);
    let z_pad = max(z_c, near_z);
    if (x_c + rad_vox < -tan_l * z_pad || x_c - rad_vox > tan_r * z_pad
        || y_c + rad_vox < -tan_d * z_pad || y_c - rad_vox > tan_u * z_pad) {
        return td_collapsed();
    }

    var n_w = basis[0];
    var u_w = basis[1];
    var v_w = basis[2];
    if (is_spark) {
        let cs = cos(spin);
        let sn = sin(spin);
        let rot = mat3x3<f32>(
            vec3<f32>(cs, sn, 0.0),
            vec3<f32>(-sn, cs, 0.0),
            vec3<f32>(0.0, 0.0, 1.0),
        );
        n_w = rot * n_w;
        u_w = rot * u_w;
        v_w = rot * v_w;
    }

    let face_center = center_vox + n_w * half_vox;
    if (dot(n_w, face_center - cam_o) >= 0.0) {
        return td_collapsed();
    }

    let wp = face_center + (u_w * corner.x + v_w * corner.y) * half_vox;
    let rel = wp - cam_o;
    let zv = dot(rel, cam_f);
    if (zv <= near_z * 0.5) {
        return td_collapsed();
    }
    let inv_lr = 2.0 / max(tan_l + tan_r, 1e-5);
    let inv_ud = 2.0 / max(tan_u + tan_d, 1e-5);
    let x_clip = (dot(rel, cam_r) + tan_l * zv) * inv_lr - zv;
    let y_clip = (dot(rel, cam_u) + tan_d * zv) * inv_ud - zv;
    let z_clip = td_log_depth(zv) * zv;

    let lit = td_display(eval.xyz * td_face_shade(face));
    return VOut(vec4<f32>(x_clip, y_clip, z_clip, zv), lit);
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
    let out_sz = vec2<f32>(thermal.cam_misc.y, thermal.cam_misc.z);
    let int_sz = vec2<f32>(thermal.cam_misc.w, thermal.cam_misc2.x);
    let int_max = vec2<i32>(int_sz) - vec2<i32>(1);
    let uv_int = clip.xy * (int_sz / max(out_sz, vec2<f32>(1.0)));
    let nearest_px = clamp(vec2<i32>(floor(uv_int)), vec2<i32>(0), int_max);
    let t_nearest = textureLoad(hit_pos, nearest_px, 0).w;

    let f_uv = uv_int - vec2<f32>(0.5);
    let i0 = vec2<i32>(floor(f_uv));
    let frac = clamp(f_uv - vec2<f32>(i0), vec2<f32>(0.0), vec2<f32>(1.0));
    let t00 = textureLoad(hit_pos, clamp(i0, vec2<i32>(0), int_max), 0).w;
    let t10 = textureLoad(hit_pos, clamp(i0 + vec2<i32>(1, 0), vec2<i32>(0), int_max), 0).w;
    let t01 = textureLoad(hit_pos, clamp(i0 + vec2<i32>(0, 1), vec2<i32>(0), int_max), 0).w;
    let t11 = textureLoad(hit_pos, clamp(i0 + vec2<i32>(1, 1), vec2<i32>(0), int_max), 0).w;
    let t_min = min(min(t00, t10), min(t01, t11));
    let t_max = max(max(t00, t10), max(t01, t11));

    var t_scene = mix(mix(t00, t10, frac.x), mix(t01, t11, frac.x), frac.y);
    if (t_max - t_min > 1.5) {
        t_scene = min(t_nearest, t_min);
    }
    if (t_scene <= 0.0 || t_scene >= thermal.cam_misc2.w) {
        return 0.0;
    }
    let u = clip.xy / max(out_sz, vec2<f32>(1.0));
    let sx = mix(-thermal.cam_right.w, thermal.cam_up.w, u.x);
    let sy = mix(thermal.cam_fwd.w, -thermal.cam_misc.x, u.y);
    let zv_scene = (t_scene + 0.02) * inverseSqrt(1.0 + sx * sx + sy * sy);
    return td_log_depth(zv_scene);
}

@fragment
fn fs_thermal(in: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.lit_color, 1.0);
}
