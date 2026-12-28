// The hit pass (ADR-0002, ADR-0004, ADR-0018), one invocation per pixel: the primary ray's
// walk and a hit record per pixel, no lighting; its outputs, the translucent walk and the
// entry point.
//
// Bindings, group 1 (the hit pass's outputs, the hit buffer):
//   0  storage texture  hit_pos_out    rgba32float: the hit's world position (voxels) and t;
//                                      (0, 0, 0, BIG) on a miss
//   1  storage texture  hit_info_out   rgba16uint: the shading normal as two
//                                      snorm16 octahedral coordinates (exact for the six axis
//                                      normals), the material id, and flags: bit 0 hit, bit 1
//                                      a miss the far haze takes (HIT_HAZE), bit 2
//                                      translucent layers in front,
//                                      bits 3..4 the entry face's axis plus one on world hits
//                                      (0: started inside rock), or upper 2 bits of the 12-bit
//                                      entity instance when HIT_ENTITY is set (ADR-0127); bit 5
//                                      an entity hit (HIT_ENTITY, entity.wgsl); bits 6..15 low
//                                      10 bits of its instance (or far-level/liquid flags on
//                                      world hits)
//   2  storage texture  layer_out      rgba16float: the translucent solid in front of the hit
//                                      (ADR-0047): its reflected light `R * face_light` before
//                                      exposure in rgb, the luminance of its transmittance in a
//                                      (FSR 2's reactive mask reads it); in the steps view the
//                                      primary ray's counters instead
//   3  storage, rw      liquid_rec_out per-pixel liquid record (`array<vec4<u32>>`, 16 B/px,
//                                      ADR-0029), written only when `LIGHTING2_LIQUID` is set
//   4  uniform          liquid_params  metric Gerstner wave parameters (`LiquidUniform`, ADR-0029)
//   5  storage texture  transmit_out   r32uint: the translucent solid's transmittance `T(L)` per
//                                      channel as rgb9e5 (`t9e5_pack`), 1 where none is in front
//   6  storage  glass_store            the store (`bake::Store`, temporal.wgsl's `store`), read
//                                      only: a translucent entry face's brick record
//   9  storage  glass_sky_e            `E_sky` per direction (ADR-0121), read only: live sky
//                                      irradiance reflected off exterior translucent panes
//  10  texture_2d<f32> water_wave_tex  toroidal `512 x 512` `Rg32Float` `(eta_m, v_z_m_s)`
//                                      shallow-water heightfield (ADR-0135)
//  11  texture_2d<f32> water_bathy_tex toroidal `512 x 512` `Rg32Float` `(z_surf_m, depth_H_m)`
//                                      bathymetry cache (ADR-0135)

@group(1) @binding(0) var hit_pos_out: texture_storage_2d<rgba32float, write>;

@group(1) @binding(1) var hit_info_out: texture_storage_2d<rgba16uint, write>;

@group(1) @binding(2) var layer_out: texture_storage_2d<rgba16float, write>;

@group(1) @binding(3) var<storage, read_write> liquid_rec_out: array<vec4<u32>>;

struct LiquidWave {
    dir_len_amp: vec4<f32>,
    q_k_w_pad: vec4<f32>,
};

struct LiquidUniform {
    time_s: f32,
    gravity_m_s2: f32,
    wave_count: u32,
    wave_active: u32,
    waves: array<LiquidWave, 8>,
    wave_origin_x: i32,
    wave_origin_y: i32,
    _wave_pad0: i32,
    _wave_pad1: i32,
};

@group(1) @binding(4) var<uniform> liquid_params: LiquidUniform;

@group(1) @binding(5) var transmit_out: texture_storage_2d<r32uint, write>;

@group(1) @binding(6) var<storage, read> glass_store: array<u32>;

@group(1) @binding(9) var<storage, read> glass_sky_e: array<vec4<f32>, 6>;

@group(1) @binding(10) var water_wave_tex: texture_2d<f32>;

@group(1) @binding(11) var water_bathy_tex: texture_2d<f32>;

// What direction `face` of the record at `rec` of the fading block at `block` fades from
// (store_read.wgsl's `store_link_rgb` over this binding): the same word of the block it
// replaced, or the chain's record in its head where that holds the direction.
fn glass_store_from(block: u32, rec: u32, face: u32) -> vec3<f32> {
    let old = glass_store[block + STORE_FADE_FROM];
    if (old != 0u) {
        return t9e5_unpack(glass_store[rec - block + old + face]);
    }
    let chain = block + STORE_FADE_CHAIN;
    if (((glass_store[chain + 6u] >> (16u + face)) & 1u) == 0u) {
        return vec3<f32>(0.0);
    }
    return t9e5_unpack(glass_store[chain + face]);
}

// Combined emissive irradiance and baked sky visibility read from `glass_store` (ADR-0121).
struct GlassStoreSample {
    value: vec4<f32>,
    sky: vec2<f32>,
};

fn glass_store_sky_from(block: u32, rec: u32, face: u32, vis_fade: bool) -> vec2<f32> {
    if (!vis_fade) {
        return vec2<f32>(0.0);
    }
    let old_block = glass_store[block + STORE_FADE_FROM];
    let old = select(block + STORE_FADE_CHAIN, rec - block + old_block, old_block != 0u);
    let a = glass_store[old + VIS_WORD + 1u];
    let b = glass_store[rec + VIS_WORD + 1u];
    if ((a & b & VIS_BAKED) == 0u || ((a | b) & SKY_STALE) != 0u) {
        return vec2<f32>(0.0);
    }
    let byte = (glass_store[old + VIS_WORD + face / 4u] >> (8u * (face % 4u))) & 255u;
    return vec2<f32>(f32(byte) / 255.0, 1.0);
}

// temporal.wgsl's `store_cell` and `store_sky_cell` over `glass_store`: cell `c`'s emissive
// value times emission scale in `value.xyz` (1 in `value.w`) and baked sky visibility in
// `sky.x` (1 in `sky.y`). Scalar right-shifts keep NVIDIA Vulkan codegen safe.
fn glass_store_cell(c: vec3<i32>, face: u32, shift: u32, want_sky: bool) -> GlassStoreSample {
    let per = 3u - shift;
    let b = vec3<i32>(c.x >> per, c.y >> per, c.z >> per);
    let origin = params.store_origin.xyz;
    let size = params.store_size.xyz;
    let w = vec3<i32>(b.x >> 3u, b.y >> 3u, b.z >> 3u) - origin;
    if (any(w < vec3<i32>(0)) || any(w >= size)) {
        return GlassStoreSample(vec4<f32>(0.0), vec2<f32>(0.0));
    }
    let word = glass_store[STORE_TABLE + u32(w.x + size.x * (w.y + size.y * w.z))];
    let block = word & TABLE_FIRST;
    if (block == 0u) {
        return GlassStoreSample(vec4<f32>(0.0), vec2<f32>(0.0));
    }
    let s = b & vec3<i32>(7);
    let dir = glass_store[block + u32(s.x + 8 * (s.y + 8 * s.z))];
    if (dir == 0u) {
        return GlassStoreSample(vec4<f32>(0.0), vec2<f32>(0.0));
    }
    let n = 1 << per;
    let l = c & vec3<i32>(n - 1);
    let sub = u32(l.x + n * (l.y + n * l.z));
    let cells = u32(n * n * n);
    let rec = block + (dir >> 11u) - BRICK_WORDS * cells + BRICK_WORDS * sub;
    let tail = glass_store[rec + 6u];
    if (((tail >> (16u + face)) & 1u) == 0u) {
        return GlassStoreSample(vec4<f32>(0.0), vec2<f32>(0.0));
    }
    var x = t9e5_unpack(glass_store[rec + face]);
    var sky_out = vec2<f32>(0.0);
    let has_sky = want_sky && (glass_store[rec + VIS_WORD + 1u] & VIS_BAKED) != 0u;
    if (has_sky) {
        let sb = (glass_store[rec + VIS_WORD + face / 4u] >> (8u * (face % 4u))) & 255u;
        sky_out = vec2<f32>(f32(sb) / 255.0, 1.0);
    }
    // The block's landing fade (ADR-0108): store_read.wgsl's `store_fade`, `store_rgb` and
    // `store_byte` over this binding.
    if ((word & TABLE_FADING) != 0u) {
        let fade_at = glass_store[block + STORE_FADE_AT];
        let shape = glass_store[block + STORE_FADE_SHAPE];
        let t = store_fade_weight(fade_at, shape);
        if (t < 1.0) {
            var was = glass_store_from(block, rec, face);
            let old = glass_store[block + STORE_FADE_FROM];
            var t2 = 1.0;
            if (old != 0u) {
                t2 = store_link_weight(glass_store[old + STORE_FADE_AT],
                    glass_store[old + STORE_FADE_SHAPE], fade_at);
                if (t2 < 1.0) {
                    was = mix(glass_store_from(old, rec - block + old, face), was, t2);
                }
            }
            x = mix(was, x, t);
            if (has_sky) {
                let was_sky = glass_store_sky_from(block, rec, face, (shape & STORE_FADE_VIS) != 0u);
                if (was_sky.y > 0.0) {
                    var sv = was_sky.x;
                    if (old != 0u && t2 < 1.0) {
                        let shape2 = glass_store[old + STORE_FADE_SHAPE];
                        let was2 = glass_store_sky_from(
                            old,
                            rec - block + old,
                            face,
                            (shape2 & STORE_FADE_VIS) != 0u,
                        );
                        if (was2.y > 0.0) {
                            sv = mix(was2.x, sv, t2);
                        }
                    }
                    sky_out.x = mix(sv, sky_out.x, t);
                }
            }
        }
    }
    if (has_sky) {
        sky_out.x = sky_out.x * sky_out.x;
    }
    return GlassStoreSample(vec4<f32>(x * emission_scale[tail & 0xFFFFu], 1.0), sky_out);
}

// temporal.wgsl's `store_brick_value_and_sky` over `glass_store`: face `face` of voxel `v`,
// bilinear over the 2 x 2 cells that have the direction, else 0 (`store_tap` always covers
// `v`'s own cell with strictly positive weight).
fn glass_store_value_and_sky(v: vec3<i32>, face: u32, want_sky: bool) -> GlassStoreSample {
    let shift = u32(params.store_origin.w);
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    var sky_sum = 0.0;
    var sky_w = 0.0;
    for (var i = 0; i < 4; i++) {
        let tap = store_tap(v, face, shift, i);
        let r = glass_store_cell(tap.cell, face, shift, want_sky);
        sum += r.value.xyz * (tap.w * r.value.w);
        weight += tap.w * r.value.w;
        sky_sum += r.sky.x * (tap.w * r.sky.y);
        sky_w += tap.w * r.sky.y;
    }
    if (weight > 0.0) {
        let sky_val = select(vec2<f32>(0.0), vec2<f32>(sky_sum / sky_w, 1.0), sky_w > 0.0);
        return GlassStoreSample(vec4<f32>(sum / weight, 1.0), sky_val);
    }
    return GlassStoreSample(vec4<f32>(0.0), vec2<f32>(0.0));
}

// What a translucent solid in front of a hit leaves to the composite (ADR-0047): the pixel is
// `reflected * exposure + transmit * behind`. Also records the first `LIQUID` entry found
// along the primary ray before `t_end` (ADR-0029).
struct Glass {
    // `R * face_light` before exposure (non-liquid panes ahead of any liquid).
    reflected: vec3<f32>,
    // `T(L)` per channel.
    transmit: vec3<f32>,
    // True only when `translucent_march` entered a non-liquid translucent voxel.
    entered: bool,
    // First `LIQUID` entry along the ray before `t_end`.
    liquid_hit: bool,
    liquid_t: f32,
    liquid_axis: i32,
    liquid_material: u32,
    liquid_v: vec3<i32>,
};

// Schlick's Fresnel of a dielectric at F0 0.04.
const GLASS_F0: f32 = 0.04;

// The reflected and rough-scattered share of the entry face of translucent voxel `v` (material
// `m`), entered at `o + d t` across `axis` (ADR-0047, ADR-0121): Schlick's `R` at the view
// angle times `(E_store + E_lights + E_sky) / PI`, plus an opacity-weighted albedo-tinted
// diffuse scatter of local/store light `(E_store + E_lights)` so stained glass stays readable
// under interior candles without glowing at midnight outdoors. Unlit (`lit` false, the albedo
// view) `face_light` is 1.
fn glass_reflected(
    o: vec3<f32>,
    d: vec3<f32>,
    t: f32,
    v: vec3<i32>,
    axis: i32,
    m: u32,
    lit: bool,
) -> vec3<f32> {
    let nf = select(vec3<f32>(0.0), vec3<f32>(-sign(d[axis])), axis_mask(axis));
    let c = 1.0 - min(abs(dot(normalize(d), nf)), 1.0);
    let c2 = c * c;
    let r = GLASS_F0 + (1.0 - GLASS_F0) * c2 * c2 * c;
    if (!lit) {
        return vec3<f32>(r);
    }
    let p = o + d * t;
    let face = store_face(axis, nf);
    let has_sky = sky_on();
    let gs = glass_store_value_and_sky(v, face, has_sky);
    var e_local = gs.value.xyz + lights_on_glass(p, nf);
    var e_sky = vec3<f32>(0.0);
    var e_sun_front = vec3<f32>(0.0);
    if (has_sky) {
        var sv = gs.sky.x;
        if (gs.sky.y <= 0.0) {
            let open = nf.z > -0.5 && above_column(p + nf * (f32(COLUMN_CELL) + 0.5));
            sv = select(0.0, select(0.5, 1.0, nf.z > 0.5), open);
        }
        e_sky = sv * sky_open_irradiance_in(glass_sky_e, face);
        if ((sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.02 && sv > 0.05) {
            let front_cos = dot(nf, sky.key_dir);
            if (front_cos > 0.0) {
                let q_sun = p + nf * (f32(COLUMN_CELL) + 0.5)
                    + sky.key_dir * (2.5 / glass_dm_per_voxel());
                if (above_column(q_sun)) {
                    let key_i = sky.key_e * transmittance(sky_altitude(p), sky.key_dir.z);
                    e_sun_front = key_i * front_cos;
                }
            }
        }
    }
    let spec = r * (e_local + e_sky + 0.35 * e_sun_front) * (1.0 / PI);
    let m_albedo = materials[m * 4u].xyz;
    let m_opacity = clamp(materials[m * 4u + 2u].z, 0.0, 1.0);
    // Diffuse/backscatter pigment reflectance on stained-glass faces (ADR-0121, Plan 0179 Phase 5):
    // local interior candlelight (`e_local`) plus exterior sky/sun irradiance (`e_sky + e_sun_front`)
    // so weathered pot-metal stained glass displays its jewel pigment tones and came patterns from
    // sunlit/skylit exteriors against dark cathedral interiors while staying dark at midnight.
    let scatter = (1.0 - r) * m_albedo * (
        (0.28 * m_opacity) * e_local
            + (0.20 + 0.34 * m_opacity) * e_sky
            + (0.12 + 0.20 * m_opacity) * e_sun_front
    ) * (1.0 / PI);
    // Backlit cathedral-glass forward sun scatter (Plan 0155 Phase 4b): when looking from inside
    // out through sunlit stained glass (`above_column` open on the far side of the pane and sun
    // behind the glass), diffuse sunlight adds warm directional glow toward the sun while
    // exterior panes looking into a dark church at dusk or cave panes receive zero.
    var backlit = vec3<f32>(0.0);
    if (has_sky && (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.02) {
        let back_cos = dot(-nf, sky.key_dir);
        if (back_cos > 0.0 && above_column(p - nf * (4.0 / glass_dm_per_voxel()))) {
            let fwd = max(dot(normalize(d), sky.key_dir), 0.0);
            let lobe = 0.18 + 0.82 * fwd * fwd * fwd;
            let key_i = sky.key_e * transmittance(sky_altitude(p), sky.key_dir.z);
            backlit = (1.0 - r) * m_opacity * m_albedo * key_i * (back_cos * lobe * 0.14 / PI);
        }
    }
    return spec + scatter + backlit;
}

// The translucent walk: along `o + d t` for `0 <= t < t_end` (the opaque hit's `t`, or BIG on
// a miss), the same DDA as `march` over `tlookup`'s cells. It sums the path length `L` through the
// translucent voxels it enters, up to `params.translucent_layers` voxels of length, and filters
// by it per voxel's row: `T *= glass_tint(albedo, opacity)^segment` (ADR-0121). The first
// translucent voxel's entry face reflects (`glass_reflected`); a ray that starts inside a
// translucent voxel has no entry face and reflects nothing.
fn translucent_march(o: vec3<f32>, d: vec3<f32>, t_end: f32, lit: bool, check_liquid: bool) -> Glass {
    var out = Glass(
        vec3<f32>(0.0),
        vec3<f32>(1.0),
        false,
        false,
        0.0,
        -1,
        0u,
        vec3<i32>(0),
    );
    let bmin_i = params.window_min * 64;
    let bmax_i = (params.window_min + params.window_size) * 64;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let entry = enter_window(o, d, inv);
    if (!entry.found) {
        return out;
    }
    reset_walk();
    var t = entry.t;
    var v = entry.v;
    var axis = entry.axis;
    let cap = glass_path_cap();
    let dm_per_vox = glass_dm_per_voxel();
    var len = 0.0;
    var entered = false;

    for (var step = 0u; step < MAX_STEPS; step++) {
        if (any(v < bmin_i) || any(v >= bmax_i) || t >= t_end) {
            return out;
        }
        let c = tlookup(v);
        let size = select(c.size, c.cell, c.size == 0);
        let exit = exit_cell(o, d, inv, v, size);
        if (c.size == 0) {
            if (check_liquid && is_liquid(c.material)) {
                out.liquid_hit = true;
                out.liquid_t = t;
                out.liquid_axis = axis;
                out.liquid_material = c.material;
                out.liquid_v = v;
                return out;
            }
            if (len < cap) {
                if (!entered) {
                    entered = true;
                    out.entered = true;
                    if (axis >= 0) {
                        out.reflected = glass_reflected(o, d, t, v, axis, c.material, lit);
                    }
                }
                let seg = max(min(min(exit.t, t_end) - t, cap - len), 0.0);
                var eff_seg = seg * dm_per_vox;
                if (lit) {
                    // Subtle per-decimetre mouth-blown antique glass density variation in shaded view
                    // (never in albedo view) so panes have jewel-like tonal depth; at `0.10 m`
                    // (`dm_per_vox == 1.0`) `hc == v` bit-for-bit (ADR-0131, Plan 0176 Phase 2).
                    let hc = select(vec3<i32>(floor(vec3<f32>(v) * dm_per_vox)), v, dm_per_vox == 1.0);
                    let hv = hash_u32(
                        bitcast<u32>(hc.x) ^ hash_u32(bitcast<u32>(hc.y) ^ hash_u32(bitcast<u32>(hc.z))),
                    );
                    eff_seg *= mix(0.84, 1.18, f32(hv >> 8u) / 16777216.0);
                }
                out.transmit *= pow(material_glass_tint(c.material), vec3<f32>(eff_seg));
                len += seg;
                if (len >= cap && !check_liquid) {
                    return out;
                }
            }
        }
        t = exit.t;
        axis = exit.axis;
        v = exit.v;
    }
    return out;
}

// Analytic normal of up to eight footprint-faded metric Gerstner waves plus the toroidal 2D
// shallow-water heightfield `nabla eta` (ADR-0029, ADR-0135) on a `+z` liquid surface at world
// voxel point `p_s`, ray distance `t_s` voxels, view ray `d` and material `m`.
const FAR_WATER_DEPTH_M: f32 = 6.0;
const HIT_WW_TEXEL_M: f32 = 0.15;
const HIT_WW_INV_2DX: f32 = 1.0 / 0.30;
const HIT_WW_NORMAL_GAIN: f32 = 1.55;
const HIT_WW_MAX_SLOPE: f32 = 0.46;

fn hit_ww_eta_at(g: vec2<i32>, origin: vec2<i32>, z_ref: f32, eta_fallback: f32) -> f32 {
    let rel = g - origin;
    let res_i = i32(WATER_WAVE_RES);
    if (rel.x <= 0 || rel.x >= res_i - 1 || rel.y <= 0 || rel.y >= res_i - 1) {
        return 0.0;
    }
    let uv = g & vec2<i32>(res_i - 1);
    let b = textureLoad(water_bathy_tex, uv, 0);
    if (b.y <= 0.0 || abs(b.x - z_ref) >= 0.35) {
        return eta_fallback;
    }
    return textureLoad(water_wave_tex, uv, 0).x;
}

fn hit_ww_grad_corner(c: vec2<i32>, origin: vec2<i32>, z_ref: f32) -> vec2<f32> {
    let mask = vec2<i32>(i32(WATER_WAVE_RES) - 1);
    let uv_c = c & mask;
    let b_c = textureLoad(water_bathy_tex, uv_c, 0);
    let eta_c = select(
        0.0,
        textureLoad(water_wave_tex, uv_c, 0).x,
        b_c.y > 0.0 && abs(b_c.x - z_ref) < 0.35,
    );
    let ex_p = hit_ww_eta_at(c + vec2<i32>(1, 0), origin, z_ref, eta_c);
    let ex_m = hit_ww_eta_at(c - vec2<i32>(1, 0), origin, z_ref, eta_c);
    let ey_p = hit_ww_eta_at(c + vec2<i32>(0, 1), origin, z_ref, eta_c);
    let ey_m = hit_ww_eta_at(c - vec2<i32>(0, 1), origin, z_ref, eta_c);
    return vec2<f32>(ex_p - ex_m, ey_p - ey_m) * HIT_WW_INV_2DX;
}

fn hit_ww_sample_grad(p_s: vec3<f32>, fade_lo: f32, fade_hi: f32) -> vec2<f32> {
    if (liquid_params.wave_active == 0u) {
        return vec2<f32>(0.0);
    }
    let foot_fade = smoothstep(fade_lo, fade_hi, 10.0 * HIT_WW_TEXEL_M);
    if (foot_fade <= 0.0) {
        return vec2<f32>(0.0);
    }
    let p_m = p_s * params.voxel_size;
    let origin = vec2<i32>(liquid_params.wave_origin_x, liquid_params.wave_origin_y);
    let res_f = f32(WATER_WAVE_RES);
    let half_span_m = 0.5 * res_f * HIT_WW_TEXEL_M;
    let center_m = (vec2<f32>(origin) + 0.5 * res_f) * HIT_WW_TEXEL_M;
    let rel_m = abs(p_m.xy - center_m);
    let max_rel_m = max(rel_m.x, rel_m.y);
    if (max_rel_m >= half_span_m - 2.0 * HIT_WW_TEXEL_M) {
        return vec2<f32>(0.0);
    }
    let edge_fade =
        1.0 - smoothstep(half_span_m - 4.0, half_span_m - 2.0 * HIT_WW_TEXEL_M, max_rel_m);
    let res_i = i32(WATER_WAVE_RES);
    let near_g = vec2<i32>(floor(p_m.xy / HIT_WW_TEXEL_M));
    let near_rel = near_g - origin;
    if (near_rel.x < 2 || near_rel.x >= res_i - 2 || near_rel.y < 2 || near_rel.y >= res_i - 2) {
        return vec2<f32>(0.0);
    }
    let near_b = textureLoad(water_bathy_tex, near_g & vec2<i32>(res_i - 1), 0);
    if (near_b.y <= 0.0 || abs(p_m.z - near_b.x) >= 0.35) {
        return vec2<f32>(0.0);
    }
    let g = p_m.xy / HIT_WW_TEXEL_M - vec2<f32>(0.5);
    let c0 = vec2<i32>(floor(g));
    let f = clamp(g - vec2<f32>(c0), vec2<f32>(0.0), vec2<f32>(1.0));
    let g00 = hit_ww_grad_corner(c0, origin, near_b.x);
    let g10 = hit_ww_grad_corner(c0 + vec2<i32>(1, 0), origin, near_b.x);
    let g01 = hit_ww_grad_corner(c0 + vec2<i32>(0, 1), origin, near_b.x);
    let g11 = hit_ww_grad_corner(c0 + vec2<i32>(1, 1), origin, near_b.x);
    let grad = mix(mix(g00, g10, f.x), mix(g01, g11, f.x), f.y)
        * (HIT_WW_NORMAL_GAIN * foot_fade * edge_fade);
    // Smooth Stokes slope saturation keeps bold splash crests below ~25 deg so reflected rays
    // stay well-behaved and never produce dark downward-facing cliff bands.
    let g2 = dot(grad, grad);
    let m2 = HIT_WW_MAX_SLOPE * HIT_WW_MAX_SLOPE;
    return grad * (HIT_WW_MAX_SLOPE * inverseSqrt(m2 + g2));
}

fn liquid_wave_normal(
    p_s: vec3<f32>,
    t_s: f32,
    d: vec3<f32>,
    m: u32,
    px: vec2<u32>,
) -> vec3<f32> {
    let ws = liquid_wave_scale(m);
    let n_waves = min(liquid_params.wave_count, 8u);
    if (ws <= 0.0 || (n_waves == 0u && liquid_params.wave_active == 0u)) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    let v = params.views[view_of(px)];
    let pixel_angle = (v.tan_up + v.tan_down) / max(f32(v.rect.w), 1.0);
    let footprint_m = max(t_s, 1e-3) * pixel_angle * params.voxel_size;
    let fade_lo = max(2.0 * footprint_m, 1e-6);
    let fade_hi = max(4.0 * footprint_m, 2e-6);
    let sw_grad = hit_ww_sample_grad(p_s, fade_lo, fade_hi) * ws;
    if (n_waves == 0u && all(sw_grad == vec2<f32>(0.0))) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    let p_m = p_s.xy * params.voxel_size;
    var tx = vec3<f32>(1.0, 0.0, sw_grad.x);
    var ty = vec3<f32>(0.0, 1.0, sw_grad.y);
    for (var i = 0u; i < n_waves; i++) {
        let w = liquid_params.waves[i];
        let dir = w.dir_len_amp.xy;
        let lambda = w.dir_len_amp.z;
        let amp = w.dir_len_amp.w * ws;
        let fade = smoothstep(fade_lo, fade_hi, lambda);
        let a_eff = amp * fade;
        if (a_eff <= 0.0) {
            continue;
        }
        let q = w.q_k_w_pad.x;
        let k = w.q_k_w_pad.y;
        let omega = w.q_k_w_pad.z;
        let ka = k * a_eff;
        let theta = k * dot(dir, p_m) - omega * liquid_params.time_s;
        let s = sin(theta);
        let c = cos(theta);
        let qka_s = q * ka * s;
        tx += vec3<f32>(-qka_s * dir.x * dir.x, -qka_s * dir.x * dir.y, ka * dir.x * c);
        ty += vec3<f32>(-qka_s * dir.x * dir.y, -qka_s * dir.y * dir.y, ka * dir.y * c);
    }
    var n = cross(tx, ty);
    n.z = max(n.z, 1e-4);
    n = normalize(n);
    // Keep steep grazing wave crests facing the view ray so Fresnel/Snell stay well-behaved.
    let nd = dot(-d, n);
    if (nd < 1e-3) {
        n = normalize(n - d * (1e-3 - nd));
    }
    return n;
}

// Cooperative 8x8 tile-frustum entity culler (Plan 0190 Phase 3): all 64 lanes cull the
// entity BVH leaves and per-part AABBs against the tile's 4-plane frustum pyramid in parallel,
// sort surviving parts front-to-back by their conservative `t_min`, and trace them in lockstep
// so `best.t` breaks early and warps share L1 reads across the same part. Tiles overflowing 128
// parts (or straddling split-screen views) fall back to scalar `entity_march` bit-identically.
const TILE_MAX_LEAVES: u32 = 128u;
const TILE_MAX_PARTS: u32 = 128u;

var<workgroup> wg_max_t_u: atomic<u32>;
var<workgroup> wg_leaf_count: atomic<u32>;
var<workgroup> wg_part_count: atomic<u32>;
var<workgroup> wg_overflow: atomic<u32>;
var<workgroup> wg_leaves: array<u32, 128>;
var<workgroup> wg_parts: array<u32, 128>;
var<workgroup> wg_part_leaf: array<u32, 128>;
var<workgroup> wg_part_tmin: array<f32, 128>;
var<workgroup> wg_sorted_k: array<u32, 128>;
var<workgroup> wg_sorted_leaf: array<u32, 128>;
var<workgroup> wg_sorted_t: array<f32, 128>;

// Safe unit vector for tile-frustum construction: returns `vec3(0.0)` when `v` is near zero
// (such as a degenerate zero-FOV view where adjacent corner rays coincide), so `tile_box_tmin`
// conservatively keeps the box instead of producing `NaN`.
fn safe_unit(v: vec3<f32>) -> vec3<f32> {
    let l2 = dot(v, v);
    return select(vec3<f32>(0.0), v * inverseSqrt(max(l2, 1.0e-20)), l2 > 1.0e-20);
}

// True when every in-bounds pixel in tile `[x0, x1] x [y0, y1]` resolves to `v0 = view_of((x0, y0))`
// and lies inside `v0`'s rectangle (so `pixel_ray` never subtracts below `rect.xy`): higher-priority
// views `i < v0` must be disjoint from the tile and `v0`'s rectangle must contain the whole tile.
fn tile_single_view(x0: u32, y0: u32, x1: u32, y1: u32, v0: u32) -> bool {
    let n = min(params.view_count, MAX_VIEWS);
    if (v0 >= n) {
        return false;
    }
    for (var i = 0u; i < v0; i++) {
        let r = params.views[i].rect;
        let disjoint = r.z == 0u || r.w == 0u
            || x1 < r.x || x0 >= r.x + r.z
            || y1 < r.y || y0 >= r.y + r.w;
        if (!disjoint) {
            return false;
        }
    }
    let rv = params.views[v0].rect;
    return rv.z > 0u && rv.w > 0u
        && x0 >= rv.x && x1 < rv.x + rv.z
        && y0 >= rv.y && y1 < rv.y + rv.w;
}

// Conservative test of world AABB `[lo, hi]` against an 8x8 tile frustum pyramid from origin `o`
// with inward unit plane normals `n0..n3`, unit center axis `fwd`, and `max_t`. Returns a
// mathematical lower bound `t_min >= 0.0` (including relative and absolute rounding slack for
// normalized ray dots and u16 AABB quantization) on any ray hit inside the tile, or `-1.0`
// when no ray in the tile can intersect `[lo, hi]` before `max_t`.
fn tile_box_tmin(
    o: vec3<f32>,
    fwd: vec3<f32>,
    n0: vec3<f32>,
    n1: vec3<f32>,
    n2: vec3<f32>,
    n3: vec3<f32>,
    lo: vec3<f32>,
    hi: vec3<f32>,
    max_t: f32,
) -> f32 {
    let a = lo - o;
    let b = hi - o;
    let p_max = select(a, b, fwd >= vec3<f32>(0.0));
    if (dot(fwd, p_max) < -1e-3) {
        return -1.0;
    }
    let p_min = select(b, a, fwd >= vec3<f32>(0.0));
    let raw_t = dot(fwd, p_min);
    let t_min = max(raw_t * (1.0 - 1.0e-5) - 1.0e-3, 0.0);
    if (t_min >= max_t) {
        return -1.0;
    }
    if (dot(n0, select(a, b, n0 >= vec3<f32>(0.0))) < -1e-3) { return -1.0; }
    if (dot(n1, select(a, b, n1 >= vec3<f32>(0.0))) < -1e-3) { return -1.0; }
    if (dot(n2, select(a, b, n2 >= vec3<f32>(0.0))) < -1e-3) { return -1.0; }
    if (dot(n3, select(a, b, n3 >= vec3<f32>(0.0))) < -1e-3) { return -1.0; }
    return t_min;
}

@compute @workgroup_size(8, 8, 1)
fn main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid_v: vec3<u32>,
    @builtin(workgroup_id) wgid: vec3<u32>,
) {
    // Uniform-control-flow read of `far` so llvmpipe shares its descriptor across lanes.
    if (far.levels > 5u) {
        return;
    }
    let in_bounds = gid.x < params.size.x && gid.y < params.size.y;
    let safe_xy = min(gid.xy, params.size - vec2<u32>(1u));
    let ray = pixel_ray(safe_xy);
    let o = ray.o;
    let d = ray.d;
    let cutaway = (params.flags & FLAG_CUTAWAY) != 0u;
    let view = view_mode();
    let liquid_on = (params.lighting2 & LIGHTING2_LIQUID) != 0u;
    let px = vec2<i32>(gid.xy);

    var ro = o;
    var rd = d;
    var h = Hit(false, vec3<i32>(0), -1, 0.0, 0u);
    var far_rec = FarRecord(vec4<f32>(0.0, 0.0, 0.0, BIG), vec4<u32>(0u), false);
    var haze = false;
    var e = EntityHit(false, BIG, 0u, vec3<f32>(0.0), 0u);
    var counts = vec3<u32>(0u);
    var primary_t_end = BIG;
    var glass = Glass(
        vec3<f32>(0.0),
        vec3<f32>(1.0),
        false,
        false,
        0.0,
        -1,
        0u,
        vec3<i32>(0),
    );
    var refracted = false;
    var submerged_start = false;
    var submerged_exit = false;
    var submerged_tir = false;
    var skip_march = !in_bounds;
    var sub_exit_t = 0.0;
    var sub_solid_span = 0.0;
    var liq_n = vec3<f32>(0.0, 0.0, 1.0);
    var translucent_seen = false;
    var world_t = BIG;

    // Early submerged start check (Plan 0034 Fix 1): test `o` at `t = 0` before running the
    // full-window opaque march so submerged rays looking up skip Pass 0's sky walk and TIR
    // rays skip the opaque march, light, temporal and filter passes completely (shaded
    // deterministically in `liquid.wgsl` with zero 1-spp temporal rejection noise).
    if (in_bounds && liquid_on && !COUNT_STEPS && view != VIEW_STEPS) {
        let inv0 = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
        let ent0 = enter_window(o, d, inv0);
        if (ent0.found && ent0.t == 0.0 && ent0.axis < 0) {
            reset_walk();
            let c0 = tlookup(ent0.v);
            if (c0.size == 0 && is_liquid(c0.material)) {
                submerged_start = true;
                glass.liquid_hit = true;
                glass.liquid_t = 0.0;
                glass.liquid_axis = -1;
                glass.liquid_material = c0.material;
                glass.liquid_v = ent0.v;
                let lex = liquid_exit(o, d, BIG);
                if (lex.found) {
                    let p_ex = o + d * lex.t;
                    if (lex.axis == 2 && d.z > 0.0) {
                        liq_n = -liquid_wave_normal(
                            p_ex,
                            lex.t,
                            -d,
                            glass.liquid_material,
                            gid.xy,
                        );
                    } else {
                        liq_n = select(
                            vec3<f32>(0.0),
                            vec3<f32>(-sign(d[lex.axis])),
                            axis_mask(lex.axis),
                        );
                    }
                    let eta = liquid_ior(glass.liquid_material);
                    let cos_i = clamp(dot(-d, liq_n), 0.0, 1.0);
                    let sin2_t = eta * eta * max(1.0 - cos_i * cos_i, 0.0);
                    sub_exit_t = lex.t;
                    submerged_exit = true;
                    if (sin2_t >= 1.0) {
                        // Total internal reflection: leave `hit_pos` as a miss and let
                        // `liquid.wgsl` trace the underwater reflection deterministically.
                        submerged_tir = true;
                        skip_march = true;
                    } else {
                        // Snell's window: refract out into air and march once in the loop.
                        let cos_t = sqrt(max(1.0 - sin2_t, 0.0));
                        rd = normalize(eta * d + (eta * cos_i - cos_t) * liq_n);
                        if (lex.axis == 2 && d.z > 0.0 && rd.z < 1e-4) {
                            rd = normalize(vec3<f32>(rd.xy, 1e-4));
                        }
                        ro = p_ex + rd * 1e-3;
                        refracted = true;
                    }
                } else {
                    sub_solid_span = lex.t;
                }
            }
        }
    }

    // Pass 0 world march (primary ray, or Snell-refracted exit ray when starting submerged).
    if (!skip_march) {
        walk_steps = 0u;
        loads = 0u;
        if (submerged_exit) {
            // Refracted Snell's window ray does not share the primary far-raster rays.
            near_limit = BIG;
        } else {
            far_begin();
        }
        h = march(ro, rd, BIG, cutaway);
        // Read before the normal modes' lookups touch the walk and the counters.
        translucent_seen = !submerged_start
            && walk.saw_translucent
            && (params.translucent_layers > 0u || liquid_on);
        let saw_absent = walk.first_absent_t < BIG;
        if (!submerged_exit) {
            let turned = !h.found || far_turns(o, h);
            if (turned) {
                far_rec = far_hit_record(px, o, d);
            } else if (saw_absent && far_on()) {
                // The near walk crossed an unmirrored level-0 chunk before hitting `h` (e.g.
                // an internal cross-section wall behind a missing chunk): adopt a closer
                // level-1/coarser parent-hold stand-in from the far raster pass when one sits
                // in front of `h` (Plan 0161 Phase 2).
                let hold_rec = far_hit_record(px, o, d);
                if (hold_rec.found && hold_rec.pos.w < h.t) {
                    far_rec = hold_rec;
                }
            }
            // The far haze (ADR-0116): a far hit (a near hit the dissolve turned among them)
            // or a miss under the horizon whose ray crosses an absent entry of the coarsest
            // level first is dropped and marked: the pixel is a miss.
            if ((turned || far_rec.found) && (far_rec.found || (!h.found && d.z < 0.0))) {
                haze = far_haze_walk(o, d, select(BIG, far_rec.pos.w, far_rec.found));
                far_rec.found = far_rec.found && !haze;
                h.found = h.found && !haze;
            }
            counts = vec3<u32>(
                min(walk_steps, 255u),
                min(counted_loads(), 255u),
                min(counted_pool_reads(), 255u),
            );
            // A near hit whose cell turned (`far_turns`) and whose pixel holds a far record
            // is that record: the entities and the translucent walk end at it.
            if (far_rec.found) {
                h.found = false;
            }
        } else {
            far_rec.found = false;
            haze = false;
        }
        world_t = select(select(BIG, far_rec.pos.w, far_rec.found), h.t, h.found);
    }

    // Pass 0 entities: cooperative 8x8 tile-frustum cull + front-to-back lockstep part trace
    // (Plan 0190 Phase 3). Compiled only on `ENTITIES = true` pipelines and runs in uniform
    // workgroup control flow across all 64 lanes.
    if (ENTITIES) {
        let num_leaves = entity_data[ENTITY_HEADER_WORD];
        let num_nodes = entity_data[ENTITY_HEADER_WORD + 1u];
        if (num_leaves != 0u && num_nodes != 0u) {
            let lid = lid_v.y * 8u + lid_v.x;
            let x0 = wgid.x * 8u;
            let y0 = wgid.y * 8u;
            let x1 = min(x0 + 7u, params.size.x - 1u);
            let y1 = min(y0 + 7u, params.size.y - 1u);
            let v0 = view_of(vec2<u32>(x0, y0));
            let tile_ok = x0 < x1 && y0 < y1 && tile_single_view(x0, y0, x1, y1, v0);
            if (tile_ok) {
                if (lid == 0u) {
                    atomicStore(&wg_max_t_u, 0u);
                    atomicStore(&wg_leaf_count, 0u);
                    atomicStore(&wg_part_count, 0u);
                    atomicStore(&wg_overflow, 0u);
                }
                workgroupBarrier();
                if (!skip_march && !submerged_exit && world_t > 0.0) {
                    atomicMax(&wg_max_t_u, bitcast<u32>(world_t));
                }
                workgroupBarrier();
                let tile_max_t = bitcast<f32>(atomicLoad(&wg_max_t_u));
                let r00 = pixel_ray(vec2<u32>(x0, y0));
                let tile_o = r00.o;
                let d00 = r00.d;
                let d10 = pixel_ray(vec2<u32>(x1, y0)).d;
                let d01 = pixel_ray(vec2<u32>(x0, y1)).d;
                let d11 = pixel_ray(vec2<u32>(x1, y1)).d;
                let tile_fwd = safe_unit(d00 + d10 + d01 + d11);
                var n0 = cross(d01, d00);
                if (dot(n0, tile_fwd) < 0.0) { n0 = -n0; }
                n0 = safe_unit(n0);
                var n1 = cross(d10, d11);
                if (dot(n1, tile_fwd) < 0.0) { n1 = -n1; }
                n1 = safe_unit(n1);
                var n2 = cross(d00, d10);
                if (dot(n2, tile_fwd) < 0.0) { n2 = -n2; }
                n2 = safe_unit(n2);
                var n3 = cross(d11, d01);
                if (dot(n3, tile_fwd) < 0.0) { n3 = -n3; }
                n3 = safe_unit(n3);

                if (tile_max_t > 0.0) {
                    let root_lo = vec3<f32>(entity_f(0u), entity_f(1u), entity_f(2u));
                    let root_hi = vec3<f32>(entity_f(3u), entity_f(4u), entity_f(5u));
                    if (tile_box_tmin(tile_o, tile_fwd, n0, n1, n2, n3, root_lo, root_hi, tile_max_t) >= 0.0) {
                        let has_ghosts = entity_data[ENTITY_HEADER_WORD + 4u] != 0u;
                        for (var ni = lid; ni < num_nodes; ni += 64u) {
                            let w = ni * ENTITY_NODE_WORDS;
                            let a = entity_data[w + 6u];
                            if ((a & ENTITY_LEAF_BIT) == 0u) {
                                continue;
                            }
                            let count = entity_data[w + 7u] & ~ENTITY_LEAF_MOVED;
                            if (count == 0u) {
                                continue;
                            }
                            let first = a & ~ENTITY_LEAF_BIT;
                            if (has_ghosts) {
                                let fb = ENTITY_INSTANCE_WORD + first * ENTITY_INSTANCE_WORDS;
                                if ((entity_data[fb + 26u] & ENTITY_GHOST) != 0u) {
                                    continue;
                                }
                            }
                            let lo = vec3<f32>(entity_f(w), entity_f(w + 1u), entity_f(w + 2u));
                            let hi = vec3<f32>(entity_f(w + 3u), entity_f(w + 4u), entity_f(w + 5u));
                            if (tile_box_tmin(tile_o, tile_fwd, n0, n1, n2, n3, lo, hi, tile_max_t) >= 0.0) {
                                let idx = atomicAdd(&wg_leaf_count, 1u);
                                if (idx < TILE_MAX_LEAVES) {
                                    wg_leaves[idx] = ni;
                                } else {
                                    atomicStore(&wg_overflow, 1u);
                                }
                            }
                        }
                    }
                }
                workgroupBarrier();
                let leaf_n = atomicLoad(&wg_leaf_count);
                var overflow = atomicLoad(&wg_overflow) != 0u;
                if (tile_max_t > 0.0 && !overflow && leaf_n > 0u) {
                    let group = lid >> 4u;
                    let sub = lid & 15u;
                    for (var bl = 0u; bl < leaf_n; bl += 4u) {
                        let li = bl + group;
                        if (li >= leaf_n) {
                            continue;
                        }
                        let ni = wg_leaves[li];
                        let w = ni * ENTITY_NODE_WORDS;
                        let first = entity_data[w + 6u] & ~ENTITY_LEAF_BIT;
                        let count = entity_data[w + 7u] & ~ENTITY_LEAF_MOVED;
                        let lo = vec3<f32>(entity_f(w), entity_f(w + 1u), entity_f(w + 2u));
                        let hi = vec3<f32>(entity_f(w + 3u), entity_f(w + 4u), entity_f(w + 5u));
                        let leaf_ext = (hi - lo) * (1.0 / 65535.0);
                        for (var pk = sub; pk < count; pk += 16u) {
                            let k = first + pk;
                            let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
                            if ((entity_data[base + 28u] & ENTITY_HIDDEN) != 0u) {
                                continue;
                            }
                            let ax = entity_data[base + 29u];
                            let ay = entity_data[base + 30u];
                            let az = entity_data[base + 31u];
                            let plo = lo + leaf_ext * vec3<f32>(
                                f32(ax & 0xFFFFu),
                                f32(ay & 0xFFFFu),
                                f32(az & 0xFFFFu),
                            );
                            let phi = lo + leaf_ext * vec3<f32>(
                                f32(ax >> 16u),
                                f32(ay >> 16u),
                                f32(az >> 16u),
                            );
                            let pt = tile_box_tmin(tile_o, tile_fwd, n0, n1, n2, n3, plo, phi, tile_max_t);
                            if (pt >= 0.0) {
                                let pi = atomicAdd(&wg_part_count, 1u);
                                if (pi < TILE_MAX_PARTS) {
                                    wg_parts[pi] = k;
                                    wg_part_leaf[pi] = ni;
                                    wg_part_tmin[pi] = pt;
                                } else {
                                    atomicStore(&wg_overflow, 1u);
                                }
                            }
                        }
                    }
                }
                workgroupBarrier();
                let part_n = atomicLoad(&wg_part_count);
                overflow = atomicLoad(&wg_overflow) != 0u;
                if (tile_max_t > 0.0 && !overflow && part_n > 1u) {
                    for (var i = lid; i < part_n; i += 64u) {
                        let ti = wg_part_tmin[i];
                        var rank = 0u;
                        for (var j = 0u; j < part_n; j++) {
                            let tj = wg_part_tmin[j];
                            if (tj < ti || (tj == ti && j < i)) {
                                rank += 1u;
                            }
                        }
                        wg_sorted_k[rank] = wg_parts[i];
                        wg_sorted_leaf[rank] = wg_part_leaf[i];
                        wg_sorted_t[rank] = ti;
                    }
                }
                workgroupBarrier();
                if (tile_max_t > 0.0 && !skip_march && !submerged_exit) {
                    if (overflow) {
                        e = entity_march(ro, rd, world_t);
                    } else if (part_n > 0u) {
                        let inv_d = select(vec3<f32>(BIG), 1.0 / rd, rd != vec3<f32>(0.0));
                        var best = EntityHit(false, world_t, 0u, vec3<f32>(0.0), 0u);
                        for (var pi = 0u; pi < part_n; pi++) {
                            let pt = select(wg_part_tmin[0], wg_sorted_t[pi], part_n > 1u);
                            if (pt >= best.t) {
                                break;
                            }
                            let k = select(wg_parts[0], wg_sorted_k[pi], part_n > 1u);
                            let lw = select(wg_part_leaf[0], wg_sorted_leaf[pi], part_n > 1u) * ENTITY_NODE_WORDS;
                            let lo = vec3<f32>(entity_f(lw), entity_f(lw + 1u), entity_f(lw + 2u));
                            let hi = vec3<f32>(entity_f(lw + 3u), entity_f(lw + 4u), entity_f(lw + 5u));
                            let leaf_ext = (hi - lo) * (1.0 / 65535.0);
                            let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
                            let ax = entity_data[base + 29u];
                            let ay = entity_data[base + 30u];
                            let az = entity_data[base + 31u];
                            let plo = lo + leaf_ext * vec3<f32>(
                                f32(ax & 0xFFFFu),
                                f32(ay & 0xFFFFu),
                                f32(az & 0xFFFFu),
                            );
                            let phi = lo + leaf_ext * vec3<f32>(
                                f32(ax >> 16u),
                                f32(ay >> 16u),
                                f32(az >> 16u),
                            );
                            if (!entity_hits_box(ro, inv_d, plo, phi, best.t)) {
                                continue;
                            }
                            let eh = entity_part(k, ro, rd, best.t);
                            if (eh.found && eh.t < best.t) {
                                best = eh;
                            }
                        }
                        e = best;
                    }
                }
            }
            if (!skip_march && (!tile_ok || submerged_exit)) {
                e = entity_march(ro, rd, world_t);
            }
        }
    }

    if (!in_bounds) {
        return;
    }

    if (!skip_march) {
        let t_end = select(world_t, e.t, e.found);
        primary_t_end = t_end;
        if (!submerged_start && !COUNT_STEPS && view != VIEW_STEPS && translucent_seen) {
            glass = translucent_march(o, d, t_end, view != VIEW_ALBEDO, liquid_on);
            if (glass.liquid_hit && glass.liquid_axis >= 0) {
                let p_s = o + d * glass.liquid_t;
                if (glass.liquid_axis == 2 && d.z < 0.0) {
                    liq_n = liquid_wave_normal(
                        p_s,
                        glass.liquid_t,
                        d,
                        glass.liquid_material,
                        gid.xy,
                    );
                } else {
                    liq_n = select(
                        vec3<f32>(0.0),
                        vec3<f32>(-sign(d[glass.liquid_axis])),
                        axis_mask(glass.liquid_axis),
                    );
                }
                let eta = 1.0 / liquid_ior(glass.liquid_material);
                let cos_i = clamp(dot(-d, liq_n), 0.0, 1.0);
                let sin2_t = eta * eta * max(1.0 - cos_i * cos_i, 0.0);
                let cos_t = sqrt(max(1.0 - sin2_t, 0.0));
                ro = p_s;
                rd = normalize(eta * d + (eta * cos_i - cos_t) * liq_n);
                if (glass.liquid_axis == 2 && d.z < 0.0 && rd.z > -1e-4) {
                    rd = normalize(vec3<f32>(rd.xy, -1e-4));
                }
                refracted = true;
                near_limit = BIG;
                // Pass 1: march the Snell-refracted ray to the underwater floor and entities.
                h = march(ro, rd, BIG, cutaway);
                far_rec.found = false;
                haze = false;
                let sub_world_t = select(BIG, h.t, h.found);
                e = entity_march(ro, rd, sub_world_t);
            }
        }
    }

    let t_hit = select(select(select(BIG, far_rec.pos.w, far_rec.found), h.t, h.found), e.t, e.found);
    let t_surf_off = select(glass.liquid_t, sub_exit_t, submerged_exit);
    var pos = vec4<f32>(0.0, 0.0, 0.0, BIG);
    var info = vec4<u32>(0u, 0u, 0u, select(0u, HIT_HAZE, haze));
    if (e.found) {
        pos = entity_pos(ro, rd, e);
        if (refracted) {
            pos.w = t_surf_off + e.t;
        }
        info = entity_info(e);
    } else if (far_rec.found) {
        pos = far_rec.pos;
        info = far_rec.info;
    } else if (h.found) {
        let v = params.views[view_of(gid.xy)];
        let n = window_term_normal(v, ro, rd, h);
        var flags = HIT_FOUND | (u32(h.axis + 1) << HIT_AXIS_SHIFT);
        if (refracted) {
            flags |= HIT_REFRACTED;
            if (!submerged_exit) {
                flags |= HIT_UNDER_LIQUID;
            }
        }
        pos = vec4<f32>(ro + rd * h.t, select(h.t, t_surf_off + h.t, refracted));
        info = vec4<u32>(octa16_encode(n), h.material, flags);
    }

    var layer = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var transmit = vec3<f32>(1.0);
    var lrec = vec4<u32>(0u);
    if (view == VIEW_STEPS) {
        // The primary ray's cost: its loop iterations, its storage loads and the pool loads
        // among them, each clamped at 255. No translucent walk in this view.
        layer = vec4<f32>(vec3<f32>(counts), 1.0);
    } else if (!COUNT_STEPS) {
        if (glass.liquid_hit) {
            let floor_found = (info.w & HIT_FOUND) != 0u;
            if (refracted && !submerged_exit) {
                let span = liquid_span(ro, rd, t_hit);
                lrec = pack_liquid_rec(
                    glass.liquid_t,
                    span,
                    liq_n,
                    glass.liquid_material,
                    LIQ_PRESENT | select(0u, LIQ_FLOOR_FOUND, floor_found),
                );
            } else if (submerged_exit) {
                lrec = pack_liquid_rec(
                    sub_exit_t,
                    sub_exit_t,
                    liq_n,
                    glass.liquid_material,
                    LIQ_PRESENT
                        | LIQ_SUBMERGED
                        | select(0u, LIQ_TIR, submerged_tir)
                        | select(0u, LIQ_FLOOR_FOUND, floor_found),
                );
            } else {
                let span = min(t_hit, sub_solid_span);
                if ((info.w & (HIT_FOUND | HIT_ENTITY)) == HIT_FOUND) {
                    info.w |= HIT_UNDER_LIQUID;
                }
                lrec = pack_liquid_rec(
                    0.0,
                    span,
                    -d,
                    glass.liquid_material,
                    LIQ_PRESENT
                        | LIQ_SUBMERGED
                        | select(0u, LIQ_FLOOR_FOUND, floor_found),
                );
            }
        } else if (liquid_on && !e.found && far_rec.found && is_liquid(far_rec.info.z)) {
            let m_far = far_rec.info.z;
            let n_far = liquid_wave_normal(far_rec.pos.xyz, far_rec.pos.w, d, m_far, gid.xy);
            let enc_far = octa16_encode(n_far);
            info.x = enc_far.x;
            info.y = enc_far.y;
            lrec = pack_liquid_rec(
                far_rec.pos.w,
                FAR_WATER_DEPTH_M / max(params.voxel_size, 1e-4),
                n_far,
                m_far,
                LIQ_PRESENT | LIQ_FAR_WATER,
            );
        }
        if (glass.entered) {
            info.w |= HIT_TRANSLUCENT;
            transmit = glass.transmit;
            layer = vec4<f32>(glass.reflected, luminance(glass.transmit));
        }
        let v_info = params.views[view_of(gid.xy)];
        let pixel_angle = (v_info.tan_up + v_info.tan_down) / max(f32(v_info.rect.w), 1.0);
        let gh = entity_ghost_march(o, d, primary_t_end, pixel_angle);
        if (gh.found) {
            let base_alpha = f32((gh.word >> 2u) & 63u) / 63.0;
            let g_alpha = select(base_alpha, max(base_alpha, 0.62), gh.wire);
            let g_tint = vec3<f32>(
                f32((gh.word >> 8u) & 255u),
                f32((gh.word >> 16u) & 255u),
                f32((gh.word >> 24u) & 255u),
            ) / 255.0;
            let mat_alb = materials[gh.material * 4u].xyz;
            let mat_em = materials[gh.material * 4u + 1u].xyz;
            let body_srgb = clamp(mix(mat_alb + mat_em, g_tint, 0.5), vec3<f32>(0.0), vec3<f32>(1.0));
            let wire_srgb = mix(g_tint, vec3<f32>(1.0), 0.55);
            let g_srgb = select(body_srgb, wire_srgb, gh.wire);
            var g_col = g_srgb;
            if (view != VIEW_ALBEDO) {
                let ex = max(exposure_now(), 0.05);
                g_col = (g_srgb * g_srgb) / ex;
            }
            layer = vec4<f32>(
                g_col * g_alpha + (1.0 - g_alpha) * layer.xyz,
                layer.w * (1.0 - g_alpha),
            );
            transmit = transmit * (1.0 - g_alpha);
            info.w |= HIT_TRANSLUCENT;
        }
    }
    textureStore(hit_pos_out, px, pos);
    textureStore(hit_info_out, px, info);
    textureStore(layer_out, px, layer);
    textureStore(transmit_out, px, vec4<u32>(t9e5_pack(transmit), 0u, 0u, 0u));
    if (liquid_on) {
        liquid_rec_out[gid.y * params.size.x + gid.x] = lrec;
    }
}

// A window hit's shading normal in face mode (ADR-0122): over the handoff's band
// (`term_handoff`) blends toward level 1's static prefiltered normal (`far_normal_read`),
// returning it directly at `b >= 1.0`; elsewhere the walk's `surface_normal`.
fn window_term_normal(v: View, o: vec3<f32>, d: vec3<f32>, h: Hit) -> vec3<f32> {
    if (h.axis < 0 || normal_mode() != NORMAL_FACE) {
        return surface_normal(v, o, d, h);
    }
    let nf = face_normal(d, h);
    let p = o + d * h.t;
    let b = term_handoff(h.t);
    if (b >= 1.0) {
        return far_normal_read(p, nf, d, 1u, h.t, 0.0);
    }
    var out = surface_normal(v, o, d, h);
    if (b > 0.0) {
        out = normalize(mix(out, far_normal_read(p, nf, d, 1u, h.t, 0.0), b));
    }
    return out;
}
