// Post-FSR 2 stateless instanced precipitation and surface contacts (`ADR-0031`, `Plan 0036`
// Phase 3 / Phase 5). Compiled after the prelude (`frame/compose.rs`). Zero vertex or particle
// buffers: draws rain streaks (Atlas 9..15 m/s speeds, 15 ms shutter stretch, sub-pixel width
// compensation), fluttering snowflakes (0.68..1.65 m/s with smooth distance/sub-pixel falloff),
// and world-hashed rain contacts (upward splash jets on open non-snow solid ground and
// shoreline-checked concentric ripple rings strictly on `MaterialFlags::LIQUID` voxels) onto
// `Targets::output` (`Rgba8Unorm`). Snowflakes settle silently into `snow_cover` with zero
// ground-contact flashes.
//
// Bindings, group 0 (VERTEX_FRAGMENT):
//   0  uniform        precip         `PrecipUniform` (`precip.rs`)
//   1  texture_2d     fall_map       active `1024 x 1024` `Rg32Float` FallMap (`.r` z_top_m)
//   2  texture_2d     hit_pos        internal-resolution hit positions (`Rgba32Float`, `t` in `.w`)
//   3  texture_2d     liquid_mul     optical liquid transmittance (`Rgba16Float`, surface `t_s` in `.a`)
//   4  storage, read  chunk_table    near mirror chunk table (`GpuWorld::table`)
//   5  storage, read  chunk_records  near mirror chunk records (`GpuWorld::records`)
//   6  storage, read  materials      material rows (`GpuWorld::materials`)
//   7..10 storage, r  brick_pool0..3 near mirror brick pool shards (`GpuWorld::pool_shard`)

const PRECIP_PI: f32 = 3.14159265;
const PRECIP_BIG: f32 = 1.0e30;
const PRECIP_VOID_Z: f32 = -1.0e8;
const PRECIP_CONTACT_CELL_M: f32 = 0.65;

// Flags in `precip.mirror_info.w` (`precip.rs`).
const PF_LIQUID_ACTIVE: u32 = 1u;
const PF_IDENTITY_TONE: u32 = 2u;
const PF_FALL_MAP: u32 = 4u;

// Particle kind codes passed from vertex to fragment stage.
const KIND_RAIN: u32 = 0u;
const KIND_SNOW: u32 = 1u;
const KIND_SPLASH: u32 = 2u;
const KIND_RING: u32 = 3u;
const KIND_SPORE: u32 = 4u;

struct PrecipUniform {
    cam_origin: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    cam_fwd: vec4<f32>,
    cam_misc: vec4<f32>,
    cam_misc2: vec4<f32>,
    weather_rates: vec4<f32>,
    wind_advect: vec4<f32>,
    fall_origin: vec4<f32>,
    fall_slant: vec4<f32>,
    sky_lit: vec4<f32>,
    counts: vec4<u32>,
    zone_counts: vec4<u32>,
    window_min: vec4<i32>,
    window_size: vec4<i32>,
    mirror_info: vec4<u32>,
};

struct WeatherZoneGpu {
    min_ceil: vec4<f32>,
    max_inten: vec4<f32>,
    wind_kind: vec4<f32>,
};

struct WeatherUniform {
    info: vec4<u32>,
    precip: vec4<f32>,
    moisture: vec4<f32>,
    wind_wash: vec4<f32>,
    flash: vec4<f32>,
    fall_origin: vec4<f32>,
    fall_slant: vec4<f32>,
    precip_params: vec4<f32>,
    storm_axis: vec4<f32>,
    storm_timing: vec4<f32>,
    curtain_bow: vec4<f32>,
    discharge: vec4<f32>,
    impact_pos: vec4<f32>,
    pocket_pos: vec4<f32>,
    zone_info: vec4<u32>,
    zones: array<WeatherZoneGpu, MAX_WEATHER_ZONES>,
};

@group(0) @binding(0) var<uniform> precip: PrecipUniform;
@group(0) @binding(1) var fall_map: texture_2d<f32>;
@group(0) @binding(2) var hit_pos: texture_2d<f32>;
@group(0) @binding(3) var liquid_mul: texture_2d<f32>;
@group(0) @binding(4) var<storage, read> chunk_table: array<u32>;
@group(0) @binding(5) var<storage, read> chunk_records: array<u32>;
@group(0) @binding(6) var<storage, read> materials: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> brick_pool0: array<u32>;
@group(0) @binding(8) var<storage, read> brick_pool1: array<u32>;
@group(0) @binding(9) var<storage, read> brick_pool2: array<u32>;
@group(0) @binding(10) var<storage, read> brick_pool3: array<u32>;
@group(0) @binding(11) var<uniform> weather_z: WeatherUniform;

// Returns `vec2(intensity, ceiling_z_m)` if `p_m` sits inside an active subterranean zone of
// `want_kind` (`0 = Drip`, `1 = Snow`, `2 = Spores`), else `vec2(0.0)`.
fn precip_in_zone_kind(p_m: vec3<f32>, want_kind: f32) -> vec2<f32> {
    let count = min(weather_z.zone_info.x, MAX_WEATHER_ZONES);
    if (count == 0u) {
        return vec2<f32>(0.0);
    }
    var best_ceil = 1.0e30;
    var best_inten = 0.0;
    for (var i = 0u; i < count; i++) {
        let z = weather_z.zones[i];
        if (z.wind_kind.w < 0.5 || abs(z.wind_kind.z - want_kind) > 0.25) {
            continue;
        }
        let lo = z.min_ceil.xyz;
        let hi = z.max_inten.xyz;
        let ceil_z = min(z.min_ceil.w, hi.z);
        if (p_m.x >= lo.x && p_m.x <= hi.x
            && p_m.y >= lo.y && p_m.y <= hi.y
            && p_m.z >= lo.z && p_m.z <= ceil_z) {
            if (ceil_z < best_ceil) {
                best_ceil = ceil_z;
                best_inten = z.max_inten.w;
            }
        }
    }
    return vec2<f32>(best_inten, best_ceil);
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world_m: vec3<f32>,
    @location(2) @interpolate(flat) alpha_age: vec2<f32>,
    @location(3) @interpolate(flat) kind_seed: vec2<u32>,
};

fn p_hash(x_in: u32) -> u32 {
    var x = x_in;
    x = (x ^ (x >> 16u)) * 0x7FEB352Du;
    x = (x ^ (x >> 15u)) * 0x846CA68Bu;
    return x ^ (x >> 16u);
}

fn p_rand(seed: u32) -> f32 {
    return f32(p_hash(seed) >> 8u) * (1.0 / 16777216.0);
}

fn p_floor_div(a: vec3<i32>, b: i32) -> vec3<i32> {
    return a >> vec3<u32>(countTrailingZeros(u32(b)));
}

fn p_wrap_rel3(rel: vec3<i32>, min_mod: vec3<i32>, size: vec3<i32>) -> vec3<i32> {
    let s = rel + min_mod;
    return select(s, s - size, s >= size);
}

fn p_window_min_mod() -> vec3<i32> {
    let m = u32(precip.window_min.w);
    return vec3<i32>(i32(m & 1023u), i32((m >> 10u) & 1023u), i32((m >> 20u) & 1023u));
}

fn p_shard_word(unit: u32, word: u32) -> u32 {
    let ups = u32(precip.window_size.w);
    let magic = precip.mirror_info.x;
    let shard = ((unit >> 12u) * (magic & 0xFFFFu)) >> (magic >> 16u);
    let idx = (unit - shard * ups) * UNIT_WORDS + word;
    switch shard {
        case 0u: { return brick_pool0[idx]; }
        case 1u: { return brick_pool1[idx]; }
        case 2u: { return brick_pool2[idx]; }
        default: { return brick_pool3[idx]; }
    }
}

fn p_class_planes(cls: u32) -> u32 {
    return select(cls - 1u, 4u, cls == 4u);
}

fn p_payload_units(entry: u32) -> u32 {
    let cls = (entry >> CLASS_SHIFT) & 7u;
    return select(p_class_planes(cls), 16u, cls == CLASS_WIDE);
}

fn p_material_is_liquid(m: u32) -> bool {
    if (m == 0u) {
        return false;
    }
    let flags = bitcast<u32>(materials[m * 4u + 1u].w);
    return (flags & MATERIAL_LIQUID) != 0u;
}

// Stateless exact `MaterialFlags::LIQUID` voxel query against the near mirror (`ADR-0002`,
// `ADR-0029`, `ADR-0031`). Rejects dry stone/soil/air in two reads.
fn precip_is_liquid_voxel(v: vec3<i32>) -> bool {
    let chunk = p_floor_div(v, 64);
    let rel = chunk - precip.window_min.xyz;
    let w = precip.window_size.xyz;
    if (any(rel < vec3<i32>(0)) || any(rel >= w)) {
        return false;
    }
    let wr = p_wrap_rel3(rel, p_window_min_mod(), w);
    let t = chunk_table[u32(wr.x + w.x * (wr.y + w.y * wr.z))];
    if (t == ABSENT || (t & (EMPTY_BIT | LOD_BIT)) != 0u) {
        return false;
    }
    let local = v - chunk * 64;
    let b = p_floor_div(local, 8);
    let entry = chunk_records[
        (t & RECORD_MASK) * RECORD_WORDS + ENTRY_WORD + u32(b.x + 8 * (b.y + 8 * b.z))
    ];
    if (entry == 0u || (entry & TRANSLUCENT_BIT) == 0u) {
        return false;
    }
    if ((entry & FULL_BIT) == 0u) {
        return p_material_is_liquid(entry & MATERIAL_MASK);
    }
    let unit = entry & UNIT_MASK;
    let l = vec3<u32>(local - b * 8);
    let i = l.x + 8u * (l.y + 8u * l.z);
    let cls = (entry >> CLASS_SHIFT) & 7u;
    if (cls == CLASS_WIDE) {
        let pair = p_shard_word(unit, PAYLOAD_WORD + (i >> 1u));
        let m = select(pair & 0xFFFFu, pair >> 16u, (i & 1u) != 0u);
        return p_material_is_liquid(m);
    }
    let t_word = p_shard_word(unit, PAYLOAD_WORD + UNIT_WORDS * p_payload_units(entry) + (i >> 5u));
    if (((t_word >> (i & 31u)) & 1u) == 0u) {
        return false;
    }
    if ((entry & LIQUID_ONLY_BIT) != 0u) {
        return true;
    }
    let planes = p_class_planes(cls);
    var pidx = 0u;
    for (var pl = 0u; pl < planes; pl++) {
        let pw = p_shard_word(unit, PAYLOAD_WORD + pl * UNIT_WORDS + (i >> 5u));
        pidx |= ((pw >> (i & 31u)) & 1u) << pl;
    }
    let hpair = p_shard_word(unit, HEADER_WORD + (pidx >> 1u));
    let m = select(hpair & 0xFFFFu, hpair >> 16u, (pidx & 1u) != 0u);
    return p_material_is_liquid(m);
}

// Nearest `FallMap` `.r` height in metres at projected XY `u_xy_m`, or `-1e9` outside span.
fn precip_fall_z(u_xy_m: vec2<f32>) -> f32 {
    if ((precip.mirror_info.w & PF_FALL_MAP) == 0u) {
        return -1.0e9;
    }
    let cell_m = precip.fall_origin.z;
    let res = precip.fall_origin.w;
    let rel = (u_xy_m - precip.fall_origin.xy) / cell_m;
    if (any(rel < vec2<f32>(0.5)) || any(rel >= vec2<f32>(res - 0.5))) {
        return -1.0e9;
    }
    let g = vec2<i32>(floor(u_xy_m / cell_m));
    let tc = vec2<i32>(g.x & 1023, g.y & 1023);
    return textureLoad(fall_map, tc, 0).r;
}

// Projects world point `p_m` (metres) to `(ndc_x, ndc_y, z_view_m)`. `z_view_m <= 0` is behind.
fn project_world_m(p_m: vec3<f32>) -> vec3<f32> {
    let vox_m = precip.cam_origin.w;
    let rel_m = p_m - precip.cam_origin.xyz * vox_m;
    let z_m = dot(rel_m, precip.cam_fwd.xyz);
    if (z_m <= 0.08) {
        return vec3<f32>(2.0, 2.0, -1.0);
    }
    let tan_l = precip.cam_right.w;
    let tan_r = precip.cam_up.w;
    let tan_u = precip.cam_fwd.w;
    let tan_d = precip.cam_misc.x;
    let xv = dot(rel_m, precip.cam_right.xyz) / z_m;
    let yv = dot(rel_m, precip.cam_up.xyz) / z_m;
    let ndc_x = 2.0 * (xv + tan_l) / max(tan_l + tan_r, 1e-5) - 1.0;
    let ndc_y = 2.0 * (yv + tan_d) / max(tan_u + tan_d, 1e-5) - 1.0;
    return vec3<f32>(ndc_x, ndc_y, z_m);
}

fn collapsed_out() -> VOut {
    return VOut(
        vec4<f32>(2.0, 2.0, 2.0, 1.0),
        vec2<f32>(0.0),
        vec3<f32>(0.0),
        vec2<f32>(0.0),
        vec2<u32>(0u),
    );
}

// Quad corner in `[-1, 1]^2` for triangle-list vertex index `vi in 0..6`.
fn quad_corner(vi: u32) -> vec2<f32> {
    switch vi {
        case 0u: { return vec2<f32>(-1.0, -1.0); }
        case 1u: { return vec2<f32>(1.0, -1.0); }
        case 2u: { return vec2<f32>(1.0, 1.0); }
        case 3u: { return vec2<f32>(-1.0, -1.0); }
        case 4u: { return vec2<f32>(1.0, 1.0); }
        default: { return vec2<f32>(-1.0, 1.0); }
    }
}

fn emit_rain(ii: u32, corner: vec2<f32>) -> VOut {
    let seed = precip.counts.w ^ (ii * 0x9E3779B9u + 0x13579BDFu);
    let h0 = p_rand(seed);
    let h1 = p_rand(seed + 1u);
    let h2 = p_rand(seed + 2u);
    let h3 = p_rand(seed + 3u);
    let near_box = (ii & 1u) == 0u;
    let box_sz = select(vec3<f32>(36.0, 36.0, 22.0), vec3<f32>(16.0, 16.0, 14.0), near_box);
    let cam_m = precip.cam_origin.xyz * precip.cam_origin.w;
    let box_min = cam_m - 0.5 * box_sz;

    // Atlas raindrop terminal velocity (9..15 m/s) and wind drag (0.49..0.75).
    let v_fall = mix(9.0, 15.0, h3);
    let drag = mix(0.75, 0.49, h3);
    let wind = precip.wind_advect.xy;
    let adv = precip.wind_advect.zw;
    let time_s = precip.cam_misc2.z;
    let vel = vec3<f32>(wind.x * drag, wind.y * drag, -v_fall);
    let offset = vec3<f32>(adv.x * drag, adv.y * drag, -v_fall * time_s);
    let base = vec3<f32>(h0, h1, h2) * box_sz;
    var p_head = box_min + fract((base + offset - box_min) / box_sz) * box_sz;
    if (precip.zone_counts.y != 0u) {
        let z_drip = precip_in_zone_kind(p_head, 0.0);
        if (z_drip.x <= 0.0) {
            return collapsed_out();
        }
    }
    let p_tail = p_head - vel * 0.015;

    // Shelter culling against slanted `FallMap` `.r` (`ADR-0031`).
    let slant = precip.fall_slant.xy;
    let z_head = precip_fall_z(p_head.xy + slant * p_head.z);
    let z_tail = precip_fall_z(p_tail.xy + slant * p_tail.z);
    let head_under = z_head > PRECIP_VOID_Z && p_head.z < z_head + 0.04;
    let tail_under = z_tail > PRECIP_VOID_Z && p_tail.z < z_tail + 0.04;
    if (head_under && tail_under) {
        return collapsed_out();
    }
    if (head_under && !tail_under) {
        // Clamp head up to the surface so streaks stop cleanly at roofs and ground.
        let dz = max(p_tail.z - p_head.z, 1e-4);
        let frac = clamp((p_tail.z - (z_head + 0.04)) / dz, 0.0, 1.0);
        p_head = mix(p_tail, p_head, frac);
    }

    let prj_h = project_world_m(p_head);
    let prj_t = project_world_m(p_tail);
    if (prj_h.z <= 0.15 || prj_t.z <= 0.15) {
        return collapsed_out();
    }
    let out_sz = precip.cam_misc.yz;
    let px_h = (prj_h.xy * 0.5 + 0.5) * out_sz;
    let px_t = (prj_t.xy * 0.5 + 0.5) * out_sz;
    var sdir = px_h - px_t;
    let slen = length(sdir);
    if (slen < 1e-3) {
        sdir = vec2<f32>(0.0, -1.0);
    } else {
        sdir = sdir / slen;
    }
    let perp = vec2<f32>(-sdir.y, sdir.x);

    // Sub-pixel optical width compensation: clamp to >= 2 px and scale alpha by (D / w)^0.74.
    let drop_d_m = mix(0.0022, 0.0048, h3);
    let tan_v = precip.cam_fwd.w + precip.cam_misc.x;
    let px_per_m = out_sz.y / max(prj_h.z * tan_v, 1e-4);
    let raw_px = drop_d_m * px_per_m;
    let width_px = max(raw_px, 2.0);
    let energy = pow(clamp(raw_px / width_px, 0.06, 1.0), 0.74);
    let dist_fade = 1.0 - smoothstep(14.0, 32.0, prj_h.z);
    let alpha = clamp(0.42 * energy * dist_fade * (0.45 + 0.55 * precip.weather_rates.x), 0.0, 0.85);
    if (alpha < 0.01) {
        return collapsed_out();
    }

    let u_along = corner.y * 0.5 + 0.5;
    let px_pos = mix(px_t, px_h, u_along) + perp * (corner.x * 0.5 * width_px);
    let ndc = (px_pos / out_sz) * 2.0 - 1.0;
    let world_m = mix(p_tail, p_head, u_along);
    return VOut(
        vec4<f32>(ndc, 0.0, 1.0),
        vec2<f32>(corner.x, corner.y),
        world_m,
        vec2<f32>(alpha, u_along),
        vec2<u32>(KIND_RAIN, seed),
    );
}

fn emit_snow(ii: u32, corner: vec2<f32>) -> VOut {
    let seed = precip.counts.w ^ (ii * 0x85EBCA6Bu + 0x2468ACE0u);
    let h0 = p_rand(seed);
    let h1 = p_rand(seed + 1u);
    let h2 = p_rand(seed + 2u);
    let h3 = p_rand(seed + 3u);
    let h4 = p_rand(seed + 4u);
    let near_box = (ii & 1u) == 0u;
    let box_sz = select(vec3<f32>(32.0, 32.0, 18.0), vec3<f32>(16.0, 16.0, 14.0), near_box);
    let cam_m = precip.cam_origin.xyz * precip.cam_origin.w;
    let box_min = cam_m - 0.5 * box_sz;

    // Snowflake terminal velocity (0.68..1.65 m/s), wind drag (0.77..0.99), sinusoidal flutter.
    let v_fall = mix(0.68, 1.65, h3);
    let drag = mix(0.99, 0.77, h3);
    let adv = precip.wind_advect.zw;
    let time_s = precip.cam_misc2.z;
    let phi = time_s * (1.8 + 1.4 * h4) + h0 * (2.0 * PRECIP_PI);
    let flutter = vec3<f32>(0.17 * cos(phi), 0.13 * sin(1.31 * phi), 0.0);
    let offset = vec3<f32>(adv.x * drag, adv.y * drag, -v_fall * time_s) + flutter;
    let base = vec3<f32>(h0, h1, h2) * box_sz;
    let p_m = box_min + fract((base + offset - box_min) / box_sz) * box_sz;
    if (precip.zone_counts.z != 0u) {
        let z_snow = precip_in_zone_kind(p_m, 1.0);
        if (z_snow.x <= 0.0) {
            return collapsed_out();
        }
    }

    let slant = precip.fall_slant.xy;
    let z_top = precip_fall_z(p_m.xy + slant * p_m.z);
    if (z_top > PRECIP_VOID_Z && p_m.z < z_top + 0.05) {
        return collapsed_out();
    }
    let prj = project_world_m(p_m);
    if (prj.z <= 0.25) {
        return collapsed_out();
    }
    let out_sz = precip.cam_misc.yz;
    let flake_d_m = mix(0.012, 0.026, h3);
    let tan_v = precip.cam_fwd.w + precip.cam_misc.x;
    let px_per_m = out_sz.y / max(prj.z * tan_v, 1e-4);
    let raw_px = flake_d_m * px_per_m;
    let size_px = clamp(raw_px, 2.0, 9.0);
    let energy = pow(clamp(raw_px / size_px, 0.05, 1.0), 1.35);
    let near_fade = smoothstep(0.25, 0.9, prj.z);
    let dist_fade = 1.0 - smoothstep(6.0, 22.0, prj.z);
    let alpha = clamp(
        0.62 * energy * near_fade * dist_fade * (0.45 + 0.55 * precip.weather_rates.y),
        0.0,
        0.72,
    );
    if (alpha < 0.01) {
        return collapsed_out();
    }
    let px_center = (prj.xy * 0.5 + 0.5) * out_sz;
    let px_pos = px_center + corner * (0.5 * size_px);
    let ndc = (px_pos / out_sz) * 2.0 - 1.0;
    return VOut(
        vec4<f32>(ndc, 0.0, 1.0),
        corner,
        p_m,
        vec2<f32>(alpha, 0.5),
        vec2<u32>(KIND_SNOW, seed),
    );
}

// 8-point circumscribed octagon shoreline clearance test (`ADR-0031`): returns true iff every
// octagon vertex at `r_oct = r_max / cos(pi/8) + 0.5 * vox_m` shares `FallMap` elevation and
// holds a `MaterialFlags::LIQUID` voxel so ripple rings never overhang dry banks.
fn liquid_octagon_clear(p_xy_m: vec2<f32>, z_top_m: f32, v_z: i32, r_max_m: f32) -> bool {
    let vox_m = precip.cam_origin.w;
    let slant = precip.fall_slant.xy;
    let r_oct = r_max_m * 1.082392 + 0.5 * vox_m;
    for (var k = 0u; k < 8u; k++) {
        let ang = (f32(k) + 0.5) * (PRECIP_PI * 0.25);
        let q_xy = p_xy_m + vec2<f32>(cos(ang), sin(ang)) * r_oct;
        let zk = precip_fall_z(q_xy + slant * z_top_m);
        if (zk <= PRECIP_VOID_Z || abs(zk - z_top_m) > 0.04) {
            return false;
        }
        let vk = vec3<i32>(i32(floor(q_xy.x / vox_m)), i32(floor(q_xy.y / vox_m)), v_z);
        if (!precip_is_liquid_voxel(vk)) {
            return false;
        }
    }
    return true;
}

fn emit_contact(ci: u32, corner: vec2<f32>) -> VOut {
    let edge = precip.mirror_info.z;
    if (edge == 0u || (precip.mirror_info.w & PF_FALL_MAP) == 0u) {
        return collapsed_out();
    }
    let gx = i32(ci % edge) - i32(edge / 2u);
    let gy = i32(ci / edge) - i32(edge / 2u);
    let cam_m = precip.cam_origin.xyz * precip.cam_origin.w;
    let slant = precip.fall_slant.xy;
    let cam_u = cam_m.xy + slant * cam_m.z;
    let base_cell = vec2<i32>(floor(cam_u / PRECIP_CONTACT_CELL_M));
    let cell = base_cell + vec2<i32>(gx, gy);

    let cell_seed = precip.counts.w
        ^ p_hash(bitcast<u32>(cell.x) ^ p_hash(bitcast<u32>(cell.y) + 0x517CC1B7u));
    let rain = precip.weather_rates.x;
    if (rain <= 0.0) {
        return collapsed_out();
    }
    let snow = precip.weather_rates.y;
    let snow_cover = precip.weather_rates.w;
    let time_s = precip.cam_misc2.z;

    let phase0 = p_rand(cell_seed + 1u);
    let rate_j = p_rand(cell_seed + 2u);
    let variant = p_rand(cell_seed + 3u);

    // Cycle life per world cell; surface-specific duty cycles & impact windows applied below.
    let base_rate = mix(2.0, 3.8, rate_j);
    let cyc = time_s * base_rate + phase0;
    let gen = bitcast<u32>(i32(floor(cyc)));
    let age = fract(cyc);
    let g_seed = cell_seed ^ p_hash(gen * 0x27D4EB2Du + 17u);

    let jx = 0.12 + 0.76 * p_rand(g_seed + 5u);
    let jy = 0.12 + 0.76 * p_rand(g_seed + 6u);
    let u_xy = (vec2<f32>(cell) + vec2<f32>(jx, jy)) * PRECIP_CONTACT_CELL_M;
    let z_top_m = precip_fall_z(u_xy);
    if (z_top_m <= PRECIP_VOID_Z) {
        return collapsed_out();
    }
    let p_hit = vec3<f32>(u_xy.x - slant.x * z_top_m, u_xy.y - slant.y * z_top_m, z_top_m);
    if (precip.zone_counts.y != 0u) {
        let z_drip = precip_in_zone_kind(p_hit + vec3<f32>(0.0, 0.0, 0.05), 0.0);
        if (z_drip.x <= 0.0) {
            return collapsed_out();
        }
    }
    let dist_m = length(p_hit - cam_m);
    if (dist_m < 0.35 || dist_m > 26.0) {
        return collapsed_out();
    }

    let vox_m = precip.cam_origin.w;
    let v_c = vec3<i32>(
        i32(floor(p_hit.x / vox_m)),
        i32(floor(p_hit.y / vox_m)),
        i32(floor((z_top_m - 0.5 * vox_m) / vox_m)),
    );
    let is_liq = precip_is_liquid_voxel(v_c);

    // 1. Concentric ripple ring strictly on `MaterialFlags::LIQUID` with 8-point octagon check
    //    and natural `~35 %` cell duty cycle + varied max radius.
    if (is_liq) {
        if (rain <= 0.0 || (precip.mirror_info.w & PF_LIQUID_ACTIVE) == 0u) {
            return collapsed_out();
        }
        if (p_rand(g_seed + 4u) > clamp(rain * 0.36, 0.0, 0.38)) {
            return collapsed_out();
        }
        let r_max = mix(0.14, 0.36, p_rand(g_seed + 7u));
        if (!liquid_octagon_clear(p_hit.xy, z_top_m, v_c.z, r_max)) {
            return collapsed_out();
        }
        let r_cur = r_max * sqrt(max(age, 0.02));
        let world_p = vec3<f32>(
            p_hit.x + corner.x * r_cur,
            p_hit.y + corner.y * r_cur,
            z_top_m + 0.015,
        );
        let prj = project_world_m(world_p);
        if (prj.z <= 0.15) {
            return collapsed_out();
        }
        let a_var = mix(0.42, 0.68, variant);
        let alpha = (1.0 - age) * smoothstep(0.0, 0.08, age) * (1.0 - smoothstep(14.0, 24.0, dist_m)) * a_var;
        return VOut(
            vec4<f32>(prj.xy, 0.0, 1.0),
            corner,
            world_p,
            vec2<f32>(alpha, age),
            vec2<u32>(KIND_RING, g_seed),
        );
    }

    // 2. Snow-covered ground settles precipitation silently (`0` popping ground flashes).
    let is_snow_ground = snow_cover > 0.35 || (snow > 0.0 && snow_cover > 0.15);
    if (is_snow_ground) {
        return collapsed_out();
    }

    // 3. Sparse, organic micro-droplet ground splash on open non-snow solid ground:
    //    modulated by 2D low-frequency world-XY rain-sheet patchiness (`~16–28 %` active cells),
    //    firing only during the brief impact window `age < 0.24`, fading out cleanly by `9 m`.
    if (rain <= 0.0 || dist_m > 9.5 || age >= 0.24) {
        return collapsed_out();
    }
    let px = p_hit.xy * 0.21;
    let patch_n = 0.5
        + 0.5
            * sin(px.x + 0.65 * sin(px.y * 1.37 + time_s * 0.14))
            * cos(px.y * 0.91 - 0.55 * cos(px.x * 1.13 - time_s * 0.11));
    let spawn_prob = clamp(rain * mix(0.16, 0.28, patch_n), 0.0, 0.28);
    if (p_rand(g_seed + 4u) > spawn_prob) {
        return collapsed_out();
    }
    let s_age = age / 0.24;
    let sz_r = p_rand(g_seed + 7u);
    let jet_h = mix(0.018, 0.045, sz_r) * (4.0 * s_age * (1.0 - s_age));
    let jet_w = mix(0.016, 0.038, p_rand(g_seed + 8u)) * (0.42 + 0.58 * s_age);
    if (jet_h < 0.004) {
        return collapsed_out();
    }
    let drift = precip.wind_advect.xy * (0.004 * s_age);
    let to_cam_xy = vec2<f32>(cam_m.x - p_hit.x, cam_m.y - p_hit.y);
    let len_xy = max(length(to_cam_xy), 1e-4);
    let side = vec3<f32>(-to_cam_xy.y / len_xy, to_cam_xy.x / len_xy, 0.0);
    let v_up = corner.y * 0.5 + 0.5;
    let tilt = (p_rand(g_seed + 9u) - 0.5) * 0.018 * v_up;
    let world_p = vec3<f32>(p_hit.x + drift.x, p_hit.y + drift.y, z_top_m + 0.004)
        + side * (corner.x * jet_w + tilt)
        + vec3<f32>(0.0, 0.0, v_up * jet_h);
    let prj = project_world_m(world_p);
    if (prj.z <= 0.15) {
        return collapsed_out();
    }
    let a_jit = mix(0.14, 0.26, p_rand(g_seed + 10u));
    let alpha = (1.0 - s_age) * smoothstep(0.0, 0.14, s_age) * (1.0 - smoothstep(4.5, 9.0, dist_m)) * a_jit;
    return VOut(
        vec4<f32>(prj.xy, 0.0, 1.0),
        vec2<f32>(corner.x, v_up),
        world_p,
        vec2<f32>(alpha, s_age),
        vec2<u32>(KIND_SPLASH, g_seed),
    );
}

fn emit_spore(ii: u32, corner: vec2<f32>) -> VOut {
    let seed = precip.counts.w ^ (ii * 0x27D4EB2Du + 0x517CC1B7u);
    let h0 = p_rand(seed);
    let h1 = p_rand(seed + 1u);
    let h2 = p_rand(seed + 2u);
    let h3 = p_rand(seed + 3u);
    let h4 = p_rand(seed + 4u);
    let box_sz = vec3<f32>(28.0, 28.0, 20.0);
    let cam_m = precip.cam_origin.xyz * precip.cam_origin.w;
    let box_min = cam_m - 0.5 * box_sz;
    let time_s = precip.cam_misc2.z;
    let phi = time_s * (0.7 + 0.8 * h4) + h0 * (2.0 * PRECIP_PI);
    let drift = vec3<f32>(
        0.35 * cos(phi) + precip.wind_advect.x * 0.15 * time_s,
        0.35 * sin(phi * 1.17) + precip.wind_advect.y * 0.15 * time_s,
        0.22 * sin(phi * 0.65) + (0.08 + 0.12 * h3) * time_s,
    );
    let base = vec3<f32>(h0, h1, h2) * box_sz;
    let p_m = box_min + fract((base + drift - box_min) / box_sz) * box_sz;
    let z_sp = precip_in_zone_kind(p_m, 2.0);
    if (z_sp.x <= 0.0) {
        return collapsed_out();
    }
    let prj = project_world_m(p_m);
    if (prj.z <= 0.30) {
        return collapsed_out();
    }
    let out_sz = precip.cam_misc.yz;
    let mote_d_m = mix(0.032, 0.068, h3);
    let tan_v = precip.cam_fwd.w + precip.cam_misc.x;
    let px_per_m = out_sz.y / max(prj.z * tan_v, 1e-4);
    let size_px = clamp(mote_d_m * px_per_m, 2.5, 11.0);
    let pulse = 0.60 + 0.40 * sin(time_s * (1.8 + 1.6 * h4) + h1 * (2.0 * PRECIP_PI));
    let near_fade = smoothstep(0.30, 1.0, prj.z);
    let dist_fade = 1.0 - smoothstep(10.0, 26.0, prj.z);
    let alpha = clamp(0.88 * pulse * near_fade * dist_fade * z_sp.x, 0.0, 0.92);
    if (alpha < 0.01) {
        return collapsed_out();
    }
    let px_center = (prj.xy * 0.5 + 0.5) * out_sz;
    let px_pos = px_center + corner * (0.5 * size_px);
    let ndc = (px_pos / out_sz) * 2.0 - 1.0;
    return VOut(
        vec4<f32>(ndc, 0.0, 1.0),
        corner,
        p_m,
        vec2<f32>(alpha, pulse),
        vec2<u32>(KIND_SPORE, seed),
    );
}

@vertex
fn vs_precip(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let corner = quad_corner(vi);
    let rain_n = precip.counts.x;
    let snow_n = precip.counts.y;
    let contact_n = precip.counts.z;
    if (ii < rain_n) {
        return emit_rain(ii, corner);
    }
    if (ii < rain_n + snow_n) {
        return emit_snow(ii - rain_n, corner);
    }
    if (ii < rain_n + snow_n + contact_n) {
        return emit_contact(ii - rain_n - snow_n, corner);
    }
    return emit_spore(ii - rain_n - snow_n - contact_n, corner);
}

fn precip_display(x: vec3<f32>) -> vec3<f32> {
    var m = clamp(x, vec3<f32>(0.0), vec3<f32>(1.0));
    if ((precip.mirror_info.w & PF_IDENTITY_TONE) == 0u) {
        m = clamp(
            (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
    }
    return pow(m, vec3<f32>(1.0 / 2.2));
}

@fragment
fn fs_precip(in: VOut) -> @location(0) vec4<f32> {
    let kind = in.kind_seed.x;
    let alpha_base = in.alpha_age.x;
    if (alpha_base <= 0.004) {
        discard;
    }

    // Occlusion test against internal hit_pos and liquid surface depth.
    let out_sz = max(precip.cam_misc.yz, vec2<f32>(1.0));
    let in_sz = vec2<f32>(precip.cam_misc.w, precip.cam_misc2.x);
    let in_max = vec2<i32>(max(i32(in_sz.x) - 1, 0), max(i32(in_sz.y) - 1, 0));
    let in_px = clamp(vec2<i32>(floor(in.pos.xy * in_sz / out_sz)), vec2<i32>(0), in_max);

    let vox_m = precip.cam_origin.w;
    let t_solid = textureLoad(hit_pos, in_px, 0).w;
    var t_liq = -1.0;
    if ((precip.mirror_info.w & PF_LIQUID_ACTIVE) != 0u) {
        t_liq = textureLoad(liquid_mul, in_px, 0).a;
    }
    let t_scene_m = min(t_solid, select(PRECIP_BIG, t_liq, t_liq >= 0.0)) * vox_m;
    let cam_m = precip.cam_origin.xyz * vox_m;
    let t_part_m = length(in.world_m - cam_m);

    if (kind == KIND_RAIN || kind == KIND_SNOW || kind == KIND_SPORE) {
        if (t_part_m >= t_scene_m - 0.05) {
            discard;
        }
    } else {
        if (t_part_m > t_scene_m + 0.25) {
            discard;
        }
        if (kind == KIND_RING && t_liq < 0.0) {
            discard;
        }
    }

    var shape = 0.0;
    var tint = vec3<f32>(0.85, 0.90, 0.96);
    if (kind == KIND_RAIN) {
        let across = exp(-in.uv.x * in.uv.x * 5.0);
        let along = smoothstep(-1.0, -0.25, in.uv.y) * smoothstep(1.0, 0.35, in.uv.y);
        shape = across * along;
        tint = vec3<f32>(0.82, 0.88, 0.95);
    } else if (kind == KIND_SNOW) {
        let r2 = dot(in.uv, in.uv);
        if (r2 > 1.0) {
            discard;
        }
        let soft = 1.0 - r2;
        shape = exp(-r2 * 2.4) * soft * soft;
        tint = vec3<f32>(0.92, 0.94, 0.98);
    } else if (kind == KIND_SPLASH) {
        // Asymmetric micro-droplet spray (`uv.x in [-1, 1]`, `uv.y in [0, 1]`): soft impact mist
        // plus 3 seed-varied micro-droplets arcing asymmetrically instead of uniform `\|/` forks.
        let s = in.kind_seed.y;
        let h = in.uv.y;
        let x = in.uv.x;
        let sh = sqrt(max(h, 0.02));
        let b0_x = (p_rand(s + 11u) - 0.5) * 0.42 + (p_rand(s + 12u) - 0.5) * 0.36 * h;
        let b0_h = mix(0.42, 0.88, p_rand(s + 13u));
        let b1_x = -mix(0.20, 0.76, p_rand(s + 14u)) * sh;
        let b1_h = mix(0.28, 0.76, p_rand(s + 15u));
        let b2_x = mix(0.18, 0.78, p_rand(s + 16u)) * sh;
        let b2_h = mix(0.24, 0.72, p_rand(s + 17u));
        let d0 = vec2<f32>((x - b0_x) * 4.4, (h - b0_h * 0.72) * 2.9);
        let d1 = vec2<f32>((x - b1_x) * 5.0, (h - b1_h * 0.66) * 3.4);
        let d2 = vec2<f32>((x - b2_x) * 5.0, (h - b2_h * 0.66) * 3.4);
        let base_mist = exp(-(x * x * 3.0 + h * h * 8.0)) * 0.50;
        let beads = exp(-dot(d0, d0)) * 0.85
            + exp(-dot(d1, d1)) * 0.68
            + exp(-dot(d2, d2)) * 0.62;
        shape = clamp(base_mist + beads, 0.0, 1.0)
            * smoothstep(0.0, 0.12, h)
            * (1.0 - smoothstep(0.76, 1.0, h));
        tint = vec3<f32>(0.84, 0.88, 0.94);
    } else if (kind == KIND_SPORE) {
        let r2 = dot(in.uv, in.uv);
        if (r2 > 1.0) {
            discard;
        }
        let soft = 1.0 - r2;
        shape = exp(-r2 * 2.8) * soft;
        let a = clamp(alpha_base * shape, 0.0, 1.0);
        if (a <= 0.004) {
            discard;
        }
        // Soft bioluminescent cyan-emerald glow independent of outdoor sky radiance.
        let glow = vec3<f32>(0.34, 0.92, 0.74) * (0.85 + 0.55 * in.alpha_age.y);
        return vec4<f32>(precip_display(glow), a);
    } else {
        // Concentric expanding damped ripple ring (`uv in [-1, 1]^2`).
        let r = length(in.uv);
        if (r > 1.0) {
            discard;
        }
        let d0 = (r - 0.78) * 11.0;
        let d1 = (r - 0.48) * 13.0;
        let ring0 = exp(-d0 * d0);
        let ring1 = 0.55 * exp(-d1 * d1);
        shape = clamp(ring0 + ring1, 0.0, 1.0);
        tint = vec3<f32>(0.86, 0.92, 0.98);
    }

    let a = clamp(alpha_base * shape, 0.0, 1.0);
    if (a <= 0.004) {
        discard;
    }
    let lit = precip.sky_lit.xyz * tint * precip.cam_misc2.y;
    let col = precip_display(lit);
    return vec4<f32>(col, a);
}
